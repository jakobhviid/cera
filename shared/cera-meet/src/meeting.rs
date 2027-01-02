//! A meeting run from its lobby to its end (ROADMAP.md, "Proton Meet inside Cera", MN2): the link's password proved,
//! the lobby, the join (the meeting's encryption group, then its call), the people and chat, a waiting room's requests,
//! and the end, always with the session's fork ended. It keeps the meeting's state in the core (`cera_core::meeting`)
//! and drives two things it reaches through traits, so it builds and is tested with neither linked:
//! - [`MeetCore`]: Proton's Meet core on the fork of the account's session (`crate::Meet` with the feature `meet`);
//! - [`Calls`] and [`Call`]: the meeting's LiveKit room (`cera_call::Room` with the feature `meet`).
//!
//! **What it asks of Proton** (`tests/budget.rs`, measured against MN1's live try, docs/design/meet-native-spike.md):
//! opening is the fork taken and the user read ([`MeetCore::start`], 3 requests) and the link's password proved with
//! the call's token ([`MeetCore::authenticate`], 4); joining is the meeting's encryption group ([`MeetCore::join`], 4
//! and its socket); in the meeting, only the names of people who come in ([`MeetCore::participants`], one request for
//! everyone who came while none was on its way, never polled), and what the host does to the waiting room; leaving is
//! the group left over its socket and the fork ended (1). Nothing is asked again by itself: a lost call ends the
//! meeting, and joining again is the person's act.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use cera_core::meeting::{Act, Asking, Ending, Line, Person, Phase, Publisher, Sent};
use cera_wire::meeting::Device;
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::mpsc;

/// What the link's password opened: the meeting as its lobby shows it, and the call's address and token.
#[derive(Clone)]
pub struct Opened {
    pub title: String,
    pub locked: bool,
    pub waiting_room: bool,
    /// This session holds the meeting's waiting room (its host).
    pub host: bool,
    pub url: String,
    pub token: SecretString,
}

/// A chat message opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub id: String,
    /// The sender as the meeting's encryption group knows them: their participant ID.
    pub sender: String,
    pub text: String,
    pub at_ms: u64,
}

/// Someone the meeting's list names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: Option<String>,
    pub host: bool,
}

/// What Meet's core says by itself while the meeting runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoreEvent {
    /// The meeting's encryption group moved to a new epoch: its key goes to the call.
    Epoch,
    /// Someone asked to come in from the waiting room (`added`), or their request went.
    Asking { added: bool, request: String, participant: String },
    /// The host's answer to this person's own request to come in.
    Decision { admitted: bool },
}

/// Proton's Meet core, as the meeting drives it. Every request it sends is counted (`crate::Requests`) and refused
/// past its limits; [`MeetCore::stopped`] says why once it is.
#[async_trait::async_trait]
pub trait MeetCore: Send + Sync {
    /// Takes the fork of the account's session and reads the user: `GET auth/v4/sessions/forks/{selector}`, `GET
    /// core/v4/users`, `GET core/v4/addresses`.
    async fn start(&self) -> Result<(), String>;
    /// Proves the link's password and gets the call's token, as `name`: `GET …/links/{link}/info`, `POST …/auth`,
    /// `GET …/links/{link}`, `POST …/access-tokens`.
    async fn authenticate(&self, link: &str, password: &str, name: &str) -> Result<Opened, String>;
    /// Joins the meeting's encryption group: `POST v1/session`, `GET .well-known/cks`, `GET` and `POST v1/groupInfo`,
    /// the group's socket `v1/ws`. `waiting` after the host let this person in.
    async fn join(&self, link: &str, password: &str, waiting: bool) -> Result<(), String>;
    /// Asks to come in from the waiting room and waits for the host's answer (the core's own wait, with its limit).
    async fn ask_to_join(&self, link: &str, password: &str) -> Result<(), String>;
    /// Takes back a request to come in.
    async fn cancel_asking(&self, link: &str);
    /// The group's key and epoch now, for the call's frames. Asks nothing.
    async fn group_key(&self) -> Result<(String, u64), String>;
    /// Who is in the meeting, their names opened with the meeting's key: `GET …/links/{link}/participants`.
    async fn participants(&self, link: &str) -> Result<Vec<Named>, String>;
    /// A chat message sealed for the group, as Meet's web client sends it (its envelope). Asks nothing.
    async fn seal_chat(&self, text: &str) -> Result<Vec<u8>, String>;
    /// A data packet opened: a chat message, or none for what is not one. Asks nothing.
    async fn open_chat(&self, payload: Vec<u8>) -> Result<Option<Incoming>, String>;
    /// Lets someone in from the waiting room, or turns them away (the host's).
    async fn admit(&self, link: &str, request: &str) -> Result<(), String>;
    async fn deny(&self, link: &str, request: &str, participant: &str) -> Result<(), String>;
    /// Leaves the group, over its socket.
    async fn leave(&self) -> Result<(), String>;
    /// Ends the fork, `DELETE core/v4/auth?Child=1`: counted, never refused, since it ends a session.
    async fn end(&self) -> Result<(), String>;
    /// What the core says by itself, from now on.
    async fn follow(&self) -> mpsc::UnboundedReceiver<CoreEvent>;
    /// Why Meet's requests stopped, once they have.
    fn stopped(&self) -> Option<String>;
}

/// How the call is joined: this person's microphone and camera as chosen in the lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallOptions {
    pub microphone: bool,
    pub camera: bool,
}

/// Someone in the call, as LiveKit says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub sid: String,
    /// Their participant ID in the meeting.
    pub identity: String,
    /// Publishing a microphone or camera, unmuted.
    pub microphone: bool,
    pub camera: bool,
    /// Publishing a screen share.
    pub screen: bool,
}

/// What the call says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallEvent {
    Joined { me: Peer, others: Vec<Peer> },
    Peer(Peer),
    PeerLeft { identity: String },
    /// A data packet: Meet's chat, its reactions, a raised hand.
    Data { from: String, topic: Option<String>, payload: Vec<u8> },
    /// Who is speaking, by their call ID.
    Speakers(Vec<(String, bool)>),
    MutedByServer { device: Device, muted: bool },
    /// The call is over for this person, LiveKit's reason (`CLIENT_INITIATED`, `PARTICIPANT_REMOVED`, …).
    Left { reason: String },
}

/// The meeting's call (`cera_call::Room`).
#[async_trait::async_trait]
pub trait Call: Send + Sync {
    async fn set_group_key(&self, key: String, epoch: u64) -> Result<(), String>;
    fn send_data(&self, payload: Vec<u8>);
    fn set_muted(&self, device: Device, muted: bool);
    fn leave(&self);
}

/// What joins a meeting's call.
#[async_trait::async_trait]
pub trait Calls: Send + Sync {
    /// Joins the call at `url` with `token`: one WebSocket. `key` is the meeting's group key and epoch as it joined,
    /// put in before any media goes, so no frame waits for it.
    async fn connect(
        &self,
        url: &str,
        token: &SecretString,
        options: CallOptions,
        key: Option<(String, u64)>,
    ) -> Result<(Arc<dyn Call>, mpsc::UnboundedReceiver<CallEvent>), String>;
}

/// The meeting to run: its link's name and password, and the name the lobby starts with.
pub struct Start {
    pub link: String,
    pub password: SecretString,
    pub name: String,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// How a call that ended by itself ended, from LiveKit's reason.
fn call_ending(reason: &str) -> Ending {
    match reason {
        "CLIENT_INITIATED" => Ending::Left,
        "PARTICIPANT_REMOVED" => Ending::Removed,
        "ROOM_DELETED" | "ROOM_CLOSED" => Ending::HostEnded,
        _ => Ending::Lost,
    }
}

/// The meeting's runner: the core, the call, the state's publisher.
struct Runner {
    core: Arc<dyn MeetCore>,
    publisher: Publisher,
    link: String,
    password: SecretString,
}

impl Runner {
    /// How a failed step ends the meeting: stopped where the requests stopped, else the core's words.
    fn failed(&self, why: String) -> Ending {
        if self.core.stopped().is_some() { Ending::Stopped } else { Ending::Failed(why) }
    }

    /// Ends the meeting: the call left, the group left, the fork ended, whatever came before.
    async fn end(&self, call: Option<&Arc<dyn Call>>, joined: bool, ending: Ending) {
        if let Some(call) = call {
            call.leave();
        }
        if joined && let Err(why) = self.core.leave().await {
            tracing::info!(%why, "leaving the meeting's group failed");
        }
        if let Err(why) = self.core.end().await {
            tracing::warn!(%why, "the meeting's session fork was not ended");
        }
        self.publisher.update(|state| {
            state.phase = Phase::Ended(ending);
            state.asking.clear();
        });
    }
}

/// Runs a meeting: from opening to its end, its state kept through `publisher`, the person's acts taken from `acts`.
/// Every way out ends the session's fork.
pub async fn run(core: Arc<dyn MeetCore>, calls: Arc<dyn Calls>, publisher: Publisher, mut acts: mpsc::UnboundedReceiver<Act>, start: Start) {
    let runner = Runner { core, publisher, link: start.link, password: start.password };
    let core = Arc::clone(&runner.core);
    if let Err(why) = core.start().await {
        let ending = runner.failed(why);
        runner.end(None, false, ending).await;
        return;
    }
    let name = start.name;
    let mut opened = match core.authenticate(&runner.link, runner.password.expose_secret(), &name).await {
        Ok(opened) => opened,
        Err(why) => {
            let ending = runner.failed(why);
            runner.end(None, false, ending).await;
            return;
        }
    };
    runner.publisher.update(|state| {
        state.phase = Phase::Lobby;
        state.title = Some(opened.title.clone());
        state.locked = opened.locked;
        state.waiting_room = opened.waiting_room;
        state.host = opened.host;
    });

    // The lobby: Join or Leave.
    let options = loop {
        match acts.recv().await {
            Some(Act::Join { name: chosen, microphone, camera }) => {
                let chosen = if chosen.trim().is_empty() { name.clone() } else { chosen.trim().to_owned() };
                runner.publisher.update(|state| {
                    state.phase = Phase::Joining;
                    state.name = chosen.clone();
                    state.microphone = microphone;
                    state.camera = camera;
                });
                // The name is sealed into the call's token: another name asks for the token again.
                if chosen != name {
                    match core.authenticate(&runner.link, runner.password.expose_secret(), &chosen).await {
                        Ok(again) => opened = again,
                        Err(why) => {
                            let ending = runner.failed(why);
                            runner.end(None, false, ending).await;
                            return;
                        }
                    }
                }
                break CallOptions { microphone, camera };
            }
            Some(Act::Leave) | None => {
                runner.end(None, false, Ending::Left).await;
                return;
            }
            Some(_) => {}
        }
    };

    let mut events = core.follow().await;
    let held = opened.waiting_room && !opened.host;
    if held {
        runner.publisher.update(|state| state.phase = Phase::Waiting);
        let asked = tokio::select! {
            asked = core.ask_to_join(&runner.link, runner.password.expose_secret()) => asked,
            () = left(&mut acts) => {
                core.cancel_asking(&runner.link).await;
                runner.end(None, false, Ending::Left).await;
                return;
            }
            () = turned_away(&mut events) => Err(String::new()),
        };
        if let Err(why) = asked {
            let ending = if runner.core.stopped().is_some() { Ending::Stopped } else if why.is_empty() { Ending::NotAdmitted } else { Ending::Failed(why) };
            core.cancel_asking(&runner.link).await;
            runner.end(None, false, ending).await;
            return;
        }
        runner.publisher.update(|state| state.phase = Phase::Joining);
    }
    if let Err(why) = core.join(&runner.link, runner.password.expose_secret(), held).await {
        let ending = runner.failed(why);
        runner.end(None, true, ending).await;
        return;
    }
    let key = core.group_key().await.map_err(|why| tracing::warn!(%why, "the meeting's first key could not be read")).ok();
    let (call, mut heard) = match calls.connect(&opened.url, &opened.token, options, key).await {
        Ok(connected) => connected,
        Err(why) => {
            runner.end(None, true, Ending::Failed(why)).await;
            return;
        }
    };
    runner.publisher.update(|state| state.phase = Phase::In);
    let ending = in_meeting(&runner, &call, &mut acts, &mut events, &mut heard).await;
    runner.end(Some(&call), true, ending).await;
}

/// Waits for the person's Leave in the waiting room (other acts mean nothing there); a closed channel is a Leave.
async fn left(acts: &mut mpsc::UnboundedReceiver<Act>) {
    loop {
        match acts.recv().await {
            Some(Act::Leave) | None => return,
            Some(_) => {}
        }
    }
}

/// Waits for the host's No to this person's request to come in; never returns where the core says nothing.
async fn turned_away(events: &mut mpsc::UnboundedReceiver<CoreEvent>) {
    loop {
        match events.recv().await {
            Some(CoreEvent::Decision { admitted: false }) => return,
            Some(_) => {}
            None => std::future::pending::<()>().await,
        }
    }
}

/// Meet's web client's chat envelope (WebClients, `useChatMessage.ts`, `sendMessageLegacy`), which its receivers read
/// with Meet's new chat on or off: the sealed bytes as a string of Latin-1 characters, the ID the sender's own.
pub fn chat_envelope(identity: &str, sealed: &[u8], at_ms: u64) -> Vec<u8> {
    let message: String = sealed.iter().map(|&byte| char::from(byte)).collect();
    serde_json::json!({ "messageType": "chat", "id": format!("{identity}-{at_ms}"), "message": message, "timestamp": at_ms, "type": "message" })
        .to_string()
        .into_bytes()
}

/// The names asked of the meeting's list: one request on its way at most, and one more after it where someone came
/// meanwhile and the list just read did not name them (Meet's web client asks after each arrival,
/// `useParticipantNameMap.ts`), never polled.
#[derive(Default)]
struct Names {
    asking: bool,
    again: bool,
}

/// In the meeting, until it ends: the person's acts, the core's events and the call's.
async fn in_meeting(
    runner: &Runner,
    call: &Arc<dyn Call>,
    acts: &mut mpsc::UnboundedReceiver<Act>,
    events: &mut mpsc::UnboundedReceiver<CoreEvent>,
    heard: &mut mpsc::UnboundedReceiver<CallEvent>,
) -> Ending {
    let core = &runner.core;
    let publisher = &runner.publisher;
    let mut me: Option<String> = None;
    let mut sids: HashMap<String, String> = HashMap::new();
    let mut names = Names::default();
    let (named_tx, mut named) = mpsc::unbounded_channel::<Result<Vec<Named>, String>>();
    let ask_names = |names: &mut Names| {
        if names.asking {
            names.again = true;
            return;
        }
        names.asking = true;
        let (core, link, named_tx) = (Arc::clone(core), runner.link.clone(), named_tx.clone());
        tokio::spawn(async move {
            let _ = named_tx.send(core.participants(&link).await);
        });
    };
    let mut events_open = true;
    loop {
        tokio::select! {
            act = acts.recv() => match act {
                Some(Act::Leave) | None => return Ending::Left,
                Some(Act::Join { .. }) => {}
                Some(Act::Admit(request)) => {
                    if let Err(why) = core.admit(&runner.link, &request).await {
                        tracing::info!(%why, "admitting someone failed");
                    }
                    publisher.update(|state| state.asking.retain(|asking| asking.request != request));
                }
                Some(Act::Deny(request)) => {
                    let participant = publisher.get().asking.iter().find(|asking| asking.request == request).map(|asking| asking.participant.clone());
                    if let Some(participant) = participant {
                        if let Err(why) = core.deny(&runner.link, &request, &participant).await {
                            tracing::info!(%why, "turning someone away failed");
                        }
                        publisher.update(|state| state.asking.retain(|asking| asking.request != request));
                    }
                }
                Some(Act::Say(text)) => {
                    let text = text.trim().to_owned();
                    if text.is_empty() {
                        continue;
                    }
                    let at_ms = now_ms();
                    let id = format!("{}-{at_ms}", me.as_deref().unwrap_or("me"));
                    let sent = match (&me, core.seal_chat(&text).await) {
                        (Some(identity), Ok(sealed)) => {
                            call.send_data(chat_envelope(identity, &sealed, at_ms));
                            Sent::Sent
                        }
                        (_, Err(why)) => {
                            tracing::info!(%why, "a chat message could not be sealed");
                            Sent::Failed
                        }
                        (None, Ok(_)) => Sent::Failed,
                    };
                    let from = me.clone().unwrap_or_default();
                    publisher.update(|state| state.chat.push(Line { id, from, text, at_ms, mine: Some(sent) }));
                }
                Some(Act::Mute { device, muted }) => {
                    call.set_muted(device, muted);
                    publisher.update(|state| match device {
                        Device::Microphone => state.microphone = !muted,
                        Device::Camera => state.camera = !muted,
                    });
                }
                // Devices and the screen share change the meeting's state alone (`Meetings::act`), and the window's
                // media follow it: none comes here.
                Some(_) => {}
            },
            event = events.recv(), if events_open => match event {
                None => events_open = false,
                Some(CoreEvent::Epoch) => match core.group_key().await {
                    Ok((key, epoch)) => {
                        if let Err(why) = call.set_group_key(key, epoch).await {
                            tracing::warn!(%why, "a new epoch's key did not reach the call");
                        }
                    }
                    Err(why) => tracing::warn!(%why, "a new epoch's key could not be read"),
                },
                Some(CoreEvent::Asking { added, request, participant }) => {
                    let unnamed = added;
                    publisher.update(|state| {
                        state.asking.retain(|asking| asking.request != request);
                        if added {
                            state.asking.push(Asking { request: request.clone(), participant: participant.clone(), name: None });
                        }
                    });
                    if unnamed {
                        ask_names(&mut names);
                    }
                }
                Some(CoreEvent::Decision { .. }) => {}
            },
            event = heard.recv() => match event {
                None => return Ending::Lost,
                Some(CallEvent::Left { reason }) => return call_ending(&reason),
                Some(CallEvent::Joined { me: own, others }) => {
                    me = Some(own.identity.clone());
                    let unnamed = !others.is_empty();
                    for peer in std::iter::once(&own).chain(&others) {
                        sids.insert(peer.sid.clone(), peer.identity.clone());
                    }
                    publisher.update(|state| {
                        upsert(&mut state.people, &own, true);
                        // This person's own name is the one they joined with; the list need not be asked for it.
                        let name = state.name.clone();
                        if let Some(person) = state.people.iter_mut().find(|person| person.me && person.name.is_none()) {
                            person.name = Some(name);
                        }
                        for peer in &others {
                            upsert(&mut state.people, peer, false);
                        }
                    });
                    if unnamed {
                        ask_names(&mut names);
                    }
                }
                Some(CallEvent::Peer(peer)) => {
                    sids.insert(peer.sid.clone(), peer.identity.clone());
                    let known = publisher.get().people.iter().any(|person| person.id == peer.identity && person.name.is_some());
                    publisher.update(|state| upsert(&mut state.people, &peer, false));
                    if !known {
                        ask_names(&mut names);
                    }
                }
                Some(CallEvent::PeerLeft { identity }) => {
                    sids.retain(|_, known| *known != identity);
                    publisher.update(|state| state.people.retain(|person| person.id != identity));
                }
                Some(CallEvent::Speakers(speakers)) => {
                    let speaking: Vec<&String> = speakers.iter().filter(|(_, active)| *active).filter_map(|(sid, _)| sids.get(sid)).collect();
                    publisher.update(|state| {
                        for person in &mut state.people {
                            person.speaking = speaking.contains(&&person.id);
                        }
                    });
                }
                Some(CallEvent::MutedByServer { device, muted }) => publisher.update(|state| match device {
                    Device::Microphone => state.microphone = !muted,
                    Device::Camera => state.camera = !muted,
                }),
                Some(CallEvent::Data { from, topic, payload }) => {
                    // Meet's chat goes with no topic; reactions, hands and the whiteboard with theirs.
                    if topic.is_some() {
                        continue;
                    }
                    match core.open_chat(payload).await {
                        // A message is the sender's only when the call and the encryption group say the same person.
                        Ok(Some(incoming)) if incoming.sender == from => {
                            publisher.update(|state| {
                                if !state.chat.iter().any(|line| line.id == incoming.id) {
                                    state.chat.push(Line { id: incoming.id, from: incoming.sender, text: incoming.text, at_ms: incoming.at_ms, mine: None });
                                }
                            });
                        }
                        Ok(Some(_)) => tracing::info!("a chat message's sender is not who sent its packet; dropped"),
                        Ok(None) => {}
                        Err(why) => tracing::info!(%why, "a data packet could not be opened"),
                    }
                }
            },
            Some(listed) = named.recv() => {
                names.asking = false;
                match listed {
                    Ok(listed) => publisher.update(|state| {
                        for named in &listed {
                            if let Some(person) = state.people.iter_mut().find(|person| person.id == named.id) {
                                person.name = named.name.clone().or(person.name.take());
                                person.host = named.host;
                            }
                            if let Some(asking) = state.asking.iter_mut().find(|asking| asking.participant == named.id) {
                                asking.name = named.name.clone().or(asking.name.take());
                            }
                        }
                    }),
                    Err(why) => tracing::info!(%why, "the meeting's names could not be read"),
                }
                if core.stopped().is_some() {
                    return Ending::Stopped;
                }
                // Asked again only where someone who came meanwhile is still not named by the list just read.
                let state = publisher.get();
                let unnamed = state.people.iter().any(|person| !person.me && person.name.is_none()) || state.asking.iter().any(|asking| asking.name.is_none());
                if std::mem::take(&mut names.again) && unnamed {
                    ask_names(&mut names);
                }
            }
        }
        if core.stopped().is_some() {
            return Ending::Stopped;
        }
    }
}

/// Puts `peer` among `people`, keeping the name and host already known.
fn upsert(people: &mut Vec<Person>, peer: &Peer, me: bool) {
    match people.iter_mut().find(|person| person.id == peer.identity) {
        Some(person) => {
            person.microphone = peer.microphone;
            person.camera = peer.camera;
            person.screen = peer.screen;
            person.me |= me;
        }
        None => people.push(Person {
            id: peer.identity.clone(),
            name: None,
            me,
            host: false,
            microphone: peer.microphone,
            camera: peer.camera,
            speaking: false,
            screen: peer.screen,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_envelope_is_the_web_clients() {
        let envelope = chat_envelope("p1", &[0x00, 0xab, 0xff], 1234);
        let read: serde_json::Value = serde_json::from_slice(&envelope).expect("json");
        assert_eq!(read["type"], "message");
        assert_eq!(read["messageType"], "chat");
        assert_eq!(read["id"], "p1-1234");
        assert_eq!(read["timestamp"], 1234);
        let bytes: Vec<u8> = read["message"].as_str().expect("text").chars().map(|c| u8::try_from(u32::from(c)).expect("Latin-1")).collect();
        assert_eq!(bytes, [0x00, 0xab, 0xff]);
    }

    #[test]
    fn a_call_ended_by_itself_is_told_by_its_reason() {
        assert_eq!(call_ending("PARTICIPANT_REMOVED"), Ending::Removed);
        assert_eq!(call_ending("ROOM_DELETED"), Ending::HostEnded);
        assert_eq!(call_ending("CLIENT_INITIATED"), Ending::Left);
        assert_eq!(call_ending("SIGNAL_CLOSE"), Ending::Lost);
    }
}
