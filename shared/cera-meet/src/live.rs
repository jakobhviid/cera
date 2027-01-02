//! The meeting's runner on the real things (feature `meet`): Proton's Meet core on a fork of the account's session
//! ([`MeetCore`] for [`Live`]), Cera's call engine's LiveKit room ([`Calls`] for [`RoomCalls`]), and what opens a
//! meeting from a Meet link ([`MeetHost`], the core's `meeting::Host`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use cera_call::{DataOut, Room, RoomEvent, RoomOptions, Source};
use cera_core::core::OpenAccount;
use cera_core::meet::Link;
use cera_core::meeting::{Act, Control, Ending, Host, Meetings, Phase, State};
use cera_wire::meeting::Device;
use proton_meet_core::chat::ChatIncomingEvent;
use proton_meet_core::domain::room::JoinRequestChange;
use proton_meet_core::domain::user::models::meet_link_info::MeetInfo;
use proton_meet_core::infra::storage::StoreKey;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::meeting::{self, Call, CallEvent, CallOptions, Calls, CoreEvent, Incoming, MeetCore, Named, Opened, Peer, Start};
use crate::{Identity, Limits, Meet, Requests};

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Meet's core for one meeting, on the fork `selector` names.
pub struct Live {
    meet: Meet,
    selector: SecretString,
    user_id: String,
    /// What the link's password opened last, for the join.
    info: Mutex<Option<MeetInfo>>,
}

impl Live {
    pub fn new(meet: Meet, selector: SecretString, user_id: &str) -> Self {
        Self { meet, selector, user_id: user_id.to_owned(), info: Mutex::new(None) }
    }

    fn info(&self) -> Result<MeetInfo, String> {
        self.info.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or_else(|| "the meeting's link was not opened".to_owned())
    }
}

#[async_trait::async_trait]
impl MeetCore for Live {
    async fn start(&self) -> Result<(), String> {
        self.meet.take_fork(self.selector.expose_secret()).await.map_err(said)?;
        self.meet.app().fetch_user_state(self.user_id.clone(), true).await.map(drop).map_err(said)
    }

    async fn authenticate(&self, link: &str, password: &str, name: &str) -> Result<Opened, String> {
        let info = self.meet.app().authenticate_meeting_link(link.to_owned(), password.to_owned(), name.to_owned()).await.map_err(said)?;
        let opened = Opened {
            title: info.meet_name.clone(),
            locked: info.is_locked,
            waiting_room: info.has_waiting_room,
            host: info.manage_waiting_room == 1,
            url: info.websocket_url.clone(),
            token: SecretString::from(info.access_token.clone()),
        };
        *self.info.lock().unwrap_or_else(PoisonError::into_inner) = Some(info);
        Ok(opened)
    }

    async fn join(&self, _link: &str, password: &str, waiting: bool) -> Result<(), String> {
        let info = self.info()?;
        self.meet.app().join_meeting_from_info2(&info, password.to_owned(), None, waiting).await.map_err(said)
    }

    async fn ask_to_join(&self, link: &str, password: &str) -> Result<(), String> {
        let app = self.meet.app();
        app.prepare_mls_session_for_waiting_room(link.to_owned(), password.to_owned()).await.map_err(said)?;
        let key = app.get_meeting_display_name_session_key().await.map_err(said)?;
        app.create_join_request(link.to_owned(), key.into()).await.map_err(said)?;
        app.wait_for_waiting_room_welcome(link.to_owned()).await.map_err(said)
    }

    async fn cancel_asking(&self, link: &str) {
        if let Err(why) = self.meet.app().cancel_waiting_room_join_request(link.to_owned()).await {
            tracing::info!(%why, "the request to come in was not taken back");
        }
    }

    async fn group_key(&self) -> Result<(String, u64), String> {
        self.meet.app().get_group_key().await.map_err(said)
    }

    async fn participants(&self, link: &str) -> Result<Vec<Named>, String> {
        let listed = self.meet.app().get_participants(link.to_owned()).await.map_err(said)?;
        Ok(listed
            .into_iter()
            .map(|participant| Named { id: participant.participant_uuid, name: participant.display_name.filter(|name| !name.is_empty()), host: participant.is_host == Some(1) })
            .collect())
    }

    async fn seal_chat(&self, text: &str) -> Result<Vec<u8>, String> {
        self.meet.app().encrypt_message(text).await.map_err(said)
    }

    async fn open_chat(&self, payload: Vec<u8>) -> Result<Option<Incoming>, String> {
        match self.meet.app().decode_chat(payload).await.map_err(said)? {
            ChatIncomingEvent::Message { id, sender, received_at_ms, text, .. } => Ok(Some(Incoming { id: id.to_hex(), sender: sender.0, text, at_ms: received_at_ms })),
            ChatIncomingEvent::Reaction { .. } | ChatIncomingEvent::Unsupported { .. } => Ok(None),
        }
    }

    async fn admit(&self, link: &str, request: &str) -> Result<(), String> {
        self.meet.app().admit_waiting_room_join_request(link.to_owned(), request.to_owned()).await.map_err(said)
    }

    async fn deny(&self, link: &str, request: &str, participant: &str) -> Result<(), String> {
        self.meet.app().reject_waiting_room_join_request(link.to_owned(), request.to_owned(), participant.to_owned()).await.map_err(said)
    }

    async fn leave(&self) -> Result<(), String> {
        self.meet.app().leave_meeting().await.map_err(said)
    }

    async fn end(&self) -> Result<(), String> {
        self.meet.end_fork().await.map_err(said)
    }

    async fn follow(&self) -> mpsc::UnboundedReceiver<CoreEvent> {
        let (events, followed) = mpsc::unbounded_channel();
        let app = self.meet.app();
        let epochs = events.clone();
        app.set_mls_group_update_handler(move |_room, _reason| {
            let _ = epochs.send(CoreEvent::Epoch);
            Box::pin(async {})
        })
        .await;
        let asking = events.clone();
        // A request is told by its kind (`JoinRequestChange`), never by its name.
        app.set_join_request_handler(move |change, request, participant, _expires| {
            let _ = asking.send(CoreEvent::Asking { added: change == JoinRequestChange::Added, request, participant });
            Box::pin(async {})
        })
        .await;
        app.set_join_decision_handler(move |_request, admitted| {
            let _ = events.send(CoreEvent::Decision { admitted });
            Box::pin(async {})
        })
        .await;
        followed
    }

    fn stopped(&self) -> Option<String> {
        self.meet.requests().stopped()
    }
}

/// Where a meeting's media go: the room, to send this person's camera and microphone on, and the others' tracks and
/// frames as the room opens them (the window's, MN4). None drops them.
pub type MediaSink = Arc<dyn Fn(Arc<Room>, mpsc::UnboundedReceiver<RoomEvent>) + Send + Sync>;

/// Joins a meeting's call on `cera_call::Room`.
#[derive(Clone, Default)]
pub struct RoomCalls {
    pub media: Option<MediaSink>,
    /// What the platform encodes and decodes video with, asked as each call connects, for the codecs it publishes and
    /// takes (`crate::media::VideoCodecs::plan`); VP8 and libvpx's VP9 alone where none, or where the media are not
    /// built.
    #[cfg(feature = "media")]
    pub codecs: Option<crate::media::Codecs>,
}

struct RoomCall(Arc<Room>);

impl RoomCalls {
    /// The room's codecs from the platform's: the probe may still be running as the first call connects, so it is
    /// waited for off the runtime's threads.
    #[cfg(feature = "media")]
    async fn options(&self) -> RoomOptions {
        let video = match self.codecs.clone() {
            Some(codecs) => tokio::task::spawn_blocking(move || codecs()).await.unwrap_or_default(),
            None => crate::media::VideoCodecs::default(),
        };
        let plan = video.plan();
        tracing::info!(primary = %plan.primary, backup = ?plan.backup, receive = ?plan.receive, "the call's codecs");
        RoomOptions { video_codec: plan.primary, backup_codec: plan.backup, receive_codecs: plan.receive, ..RoomOptions::default() }
    }

    #[cfg(not(feature = "media"))]
    async fn options(&self) -> RoomOptions {
        RoomOptions::default()
    }
}

fn source(device: Device) -> Source {
    match device {
        Device::Microphone => Source::Microphone,
        Device::Camera => Source::Camera,
    }
}

fn peer(participant: &cera_call::Participant) -> Peer {
    let on = |wanted: Source| participant.tracks.iter().any(|track| track.source == wanted && !track.muted);
    Peer { sid: participant.sid.clone(), identity: participant.identity.clone(), microphone: on(Source::Microphone), camera: on(Source::Camera), screen: on(Source::ScreenShare) }
}

#[async_trait::async_trait]
impl Call for RoomCall {
    async fn set_group_key(&self, key: String, epoch: u64) -> Result<(), String> {
        self.0.set_group_key(key, epoch).await.map_err(said)
    }

    fn send_data(&self, payload: Vec<u8>) {
        // Meet's chat goes on the reliable channel, with no topic, to everyone (`useChatMessage.ts`).
        self.0.send_data(DataOut { payload, topic: None, reliable: true, destination_identities: Vec::new() });
    }

    fn set_muted(&self, device: Device, muted: bool) {
        self.0.set_muted(source(device), muted);
    }

    fn leave(&self) {
        self.0.leave();
    }
}

#[async_trait::async_trait]
impl Calls for RoomCalls {
    async fn connect(
        &self,
        url: &str,
        token: &SecretString,
        options: CallOptions,
        key: Option<(String, u64)>,
    ) -> Result<(Arc<dyn Call>, mpsc::UnboundedReceiver<CallEvent>), String> {
        let room_options = self.options().await;
        let (room, mut events) = Room::connect(url, token.expose_secret(), room_options).await.map_err(said)?;
        let room = Arc::new(room);
        room.set_muted(Source::Microphone, !options.microphone);
        room.set_muted(Source::Camera, !options.camera);
        // The key before the media: a frame with no key is not sent (nothing goes unsealed), so the sink starts after.
        if let Some((key, epoch)) = key
            && let Err(why) = room.set_group_key(key, epoch).await
        {
            tracing::warn!(%why, "the meeting's first key did not reach the call");
        }
        let (heard_tx, heard) = mpsc::unbounded_channel();
        let (media_tx, media) = mpsc::unbounded_channel();
        if let Some(sink) = &self.media {
            sink(Arc::clone(&room), media);
        } else {
            drop(media);
        }
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let told = match &event {
                    RoomEvent::Joined { me, others, .. } => Some(CallEvent::Joined { me: peer(me), others: others.iter().map(peer).collect() }),
                    RoomEvent::Participant(participant) => Some(CallEvent::Peer(peer(participant))),
                    RoomEvent::ParticipantLeft { identity, .. } => Some(CallEvent::PeerLeft { identity: identity.clone() }),
                    RoomEvent::Data(data) => Some(CallEvent::Data { from: data.from_identity.clone(), topic: data.topic.clone(), payload: data.payload.clone() }),
                    RoomEvent::Speakers(speakers) => Some(CallEvent::Speakers(speakers.iter().map(|speaker| (speaker.sid.clone(), speaker.active)).collect())),
                    RoomEvent::MutedByServer { source: Source::Microphone, muted } => Some(CallEvent::MutedByServer { device: Device::Microphone, muted: *muted }),
                    RoomEvent::MutedByServer { source: Source::Camera, muted } => Some(CallEvent::MutedByServer { device: Device::Camera, muted: *muted }),
                    RoomEvent::Left { reason, .. } => Some(CallEvent::Left { reason: reason.clone() }),
                    _ => None,
                };
                match told {
                    Some(told) => {
                        let left = matches!(told, CallEvent::Left { .. });
                        let _ = heard_tx.send(told);
                        // The window hears the end and who is there too.
                        if left || matches!(event, RoomEvent::Joined { .. } | RoomEvent::Participant(_) | RoomEvent::ParticipantLeft { .. }) {
                            let _ = media_tx.send(event);
                        }
                    }
                    None => {
                        let _ = media_tx.send(event);
                    }
                }
            }
        });
        Ok((Arc::new(RoomCall(room)) as Arc<dyn Call>, heard))
    }
}

/// An account a meeting may be joined with: open, and the name its lobby starts with.
pub struct Joining {
    pub open: Arc<OpenAccount>,
    pub name: String,
}

/// What finds an open account by its key (Proton's user ID).
pub type Accounts = Arc<dyn Fn(&str) -> Option<Joining> + Send + Sync>;

/// Opens meetings from Meet links (the core's `meeting::Host`): for each, a fork of the account's session (one
/// request), Meet's core on it in a store of its own under a key of its own (removed when the meeting ends), and the
/// meeting run to its end.
pub struct MeetHost {
    stores: PathBuf,
    accounts: Accounts,
    calls: RoomCalls,
    runtime: tokio::runtime::Handle,
    /// The last meeting's request count, for the lab's report (`tools/meet-try`) and a log.
    last: Arc<Mutex<Option<Requests>>>,
}

impl MeetHost {
    /// Meetings whose cores keep their stores under `stores`, for the accounts `accounts` finds, their media to
    /// `calls`' sink, run on `runtime`. Cera's core must be open first (it starts SQLite once).
    pub fn new(stores: PathBuf, accounts: Accounts, calls: RoomCalls, runtime: tokio::runtime::Handle) -> Self {
        Self { stores, accounts, calls, runtime, last: Arc::default() }
    }

    /// The request count of the meeting opened last: every request its Meet core asked, refused or not.
    pub fn last_requests(&self) -> Option<Requests> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// A meeting's acts, handed to its runner.
struct Acts(mpsc::UnboundedSender<Act>);

impl Control for Acts {
    fn act(&self, act: Act) {
        let _ = self.0.send(act);
    }
}

/// An empty folder for a meeting's store. One left by an app that was killed or crashed mid-meeting is removed first:
/// its key was random and is gone, and SQLCipher opening it under this meeting's fails ("out of memory" was what the
/// core reported, on the lab's VM: every second open after a kill, MN6), where a fresh folder opens.
fn fresh_store(stores: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(stores) {
        Ok(()) => {}
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => {}
        Err(why) => return Err(why),
    }
    std::fs::create_dir_all(stores)
}

impl Host for MeetHost {
    fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
        let (acts, taken) = mpsc::unbounded_channel();
        let joining = (self.accounts)(account);
        let name = joining.as_ref().map(|joining| joining.name.clone()).unwrap_or_default();
        let (key, publisher) = meetings.add(link.clone(), State::opening(account, &name), Arc::new(Acts(acts)));
        let fail = |publisher: &cera_core::meeting::Publisher, why: String| publisher.update(|state| state.phase = Phase::Ended(Ending::Failed(why)));
        let (Some(joining), Some(link_name), Some(password)) = (joining, link.name().map(str::to_owned), link.password().map(str::to_owned)) else {
            fail(&publisher, cera_core::meeting::words::NO_ACCOUNT.to_owned());
            return key;
        };
        let stores = self.stores.join(&key);
        let (calls, account, last) = (self.calls.clone(), account.to_owned(), Arc::clone(&self.last));
        self.runtime.spawn(async move {
            let fork = match joining.open.meet_fork().await {
                Ok(fork) => fork,
                Err(why) => return fail(&publisher, cera_core::sending::flights::words(&why)),
            };
            let mut key = [0u8; 32];
            if getrandom::fill(&mut key).is_err() || fresh_store(&stores).is_err() {
                return fail(&publisher, "Cera could not make the meeting's store".to_owned());
            }
            let requests = Requests::new(Limits::MEETING);
            *last.lock().unwrap_or_else(PoisonError::into_inner) = Some(requests.clone());
            let passphrase = Zeroizing::new(fork.passphrase.expose_secret().to_owned());
            let meet = match Meet::open(&Identity::cera(), &stores, StoreKey::new(key), &account, passphrase, requests).await {
                Ok(meet) => meet,
                Err(why) => {
                    // The fork was made and never taken: it lapses unused.
                    let _ = std::fs::remove_dir_all(&stores);
                    return fail(&publisher, why.to_string());
                }
            };
            let core: Arc<dyn MeetCore> = Arc::new(Live::new(meet, fork.selector, &account));
            meeting::run(core, Arc::new(calls), publisher, taken, Start { link: link_name, password: SecretString::from(password), name: joining.name }).await;
            let _ = std::fs::remove_dir_all(&stores);
        });
        key
    }
}

#[cfg(test)]
mod tests {
    use proton_meet_core::infra::dto::access_token::AccessTokenRequest;

    /// A store left by an app that was killed in a meeting is gone before the next meeting's is made.
    #[test]
    fn a_store_left_by_a_killed_app_is_removed_before_the_next_is_made() {
        let root = tempfile::tempdir().expect("a folder");
        let stores = root.path().join("meeting-1");
        super::fresh_store(&stores).expect("made where there was none");
        std::fs::write(stores.join("store.db"), b"sealed under a key that is gone").expect("a leftover");
        super::fresh_store(&stores).expect("made where one was left");
        assert!(stores.is_dir());
        assert_eq!(std::fs::read_dir(&stores).expect("readable").count(), 0, "the leftover is gone");
    }

    /// Proton's web client asks for the call's token with the sealed name alone (`requestAccessToken`), and Cera's copy
    /// of Meet's core, patch `meet/0007`, does the same: no clear `DisplayName` goes beside `EncryptedDisplayName`.
    #[test]
    fn the_calls_token_is_asked_for_with_the_sealed_name_alone() {
        let body = serde_json::to_value(AccessTokenRequest { encrypted_display_name: "sealed".to_owned() }).expect("json");
        assert_eq!(body, serde_json::json!({ "EncryptedDisplayName": "sealed" }));
    }
}
