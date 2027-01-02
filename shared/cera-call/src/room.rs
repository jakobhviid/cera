//! A LiveKit room as Proton Meet's clients join it (docs/design/meet-native-spike.md, "LiveKit's signalling"; MN1's
//! `tools/meet-try/src/livekit.rs`, made the engine's): the interface Meet's layer drives.
//!
//! - **In:** the meeting's frame keys, one per MLS epoch ([`Room::set_group_key`]); this client's encoded audio and
//!   video ([`Room::send_audio`], [`Room::send_video`]), sealed here before the payloader and never sent unsealed;
//!   LiveKit's data packets ([`Room::send_data`]); muting ([`Room::set_muted`]); leaving ([`Room::leave`]).
//! - **Out:** [`RoomEvent`]s: who is in the room and what they publish, each remote track's frames opened (Opus
//!   packets, and video frames rebuilt and opened by [`crate::assemble`]), data packets, speakers, the connections'
//!   states, and the end.
//!
//! **One WebSocket, nothing else asked of anyone** (AGENTS.md, "Never more requests than the person's own use"): the
//! signalling is LiveKit's protobuf (`livekit-protocol`) over one WebSocket to the URL and token Meet's API gave,
//! `/rtc`, written here rather than taken from LiveKit's `livekit-signaling` crate, which asks LiveKit Cloud for its
//! regions and the server for `rtc/validate` by itself. A dropped socket ends the room ([`RoomEvent::Left`]): nothing
//! reconnects by itself, so no loop can ask again and again; joining again is the caller's choice.
//!
//! **The connections:** a publisher, which this client offers (its tracks, announced first with `AddTrackRequest`,
//! and its data channels `_reliable` and `_lossy`), and a subscriber, which LiveKit offers and renegotiates as
//! tracks come and go, carrying every remote track; each remote track is told by the IDs LiveKit gives its stream
//! (`<participant>|<track>`). LiveKit's media server is ICE-lite and completes DTLS only as the server, so the engine
//! answers its offers as the DTLS client ([`RoomOptions::answering_dtls_role`]; MN1's try edited the offer instead).
//!
//! **Codecs** (ARCHITECTURE.md, "Proton Meet natively", the codecs): the camera and the screen go in one primary codec
//! each ([`RoomOptions::video_codec`]: VP8, VP9 or H.264, never AV1, which LiveKit's encryption refuses), announced with
//! LiveKit's backup codec, VP8 ([`RoomOptions::backup_codec`]), as the track's second simulcast codec. When a subscriber
//! cannot take the primary, LiveKit asks for the backup (`SubscribedQualityUpdate`): the room then publishes it as a
//! lane of its own beside the primary (an `AddTrackRequest` naming the track's ID, a second sender on the publisher), and
//! says which codecs each source should now be encoded in ([`Room::codecs_wanted`]), so the caller encodes the backup
//! too, and stops the primary where LiveKit has moved everyone to the backup. Livekit-client 2.25 publishes no backup
//! under encryption; the server makes none of that difference.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use livekit_protocol as proto;
use prost::Message as _;
use proto::signal_request::Message as Request;
use proto::signal_response::Message as Response;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite;

use crate::assemble::{Assembled, Assembler, ReceivedFrame};
use crate::codecs::{FrameInfo, VideoCodec};
use crate::engine::{Candidate, DataChannelSpec, DtlsRole, EngineError, IceServer, LinkConfig, LinkEvent, LinkState, PeerKey, PeerLink, TrackNames};
use crate::frames::{FrameKey, Ivs, Kind, KeyError, KeyRing, OpenError, Opened};

const PUBLISHER: &str = "publisher";
const SUBSCRIBER: &str = "subscriber";
const ROOM_TYPE: &str = "livekit";
const RELIABLE: &str = "_reliable";
const LOSSY: &str = "_lossy";
/// LiveKit's signalling protocol as MN1's try spoke it to Proton's server (a publisher and a subscriber connection).
const PROTOCOL: u32 = 16;
/// The names this client's tracks go by: LiveKit matches a published track to its `AddTrackRequest` by its ID.
const STREAM: &str = "cera";
const AUDIO_CID: &str = "cera-microphone";
const VIDEO_CID: &str = "cera-camera";
const SCREEN_CID: &str = "cera-screen";
/// The backup codec's lanes: the camera's and the screen's.
const VIDEO_BACKUP_CID: &str = "cera-camera-backup";
const SCREEN_BACKUP_CID: &str = "cera-screen-backup";
/// The least time between two keyframe requests for one track.
const KEYFRAME_ASK: Duration = Duration::from_secs(1);
/// How long the publisher may take to connect before the room gives up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, thiserror::Error)]
pub enum RoomError {
    /// The WebSocket did not open (its address is never in the message: the token is in it).
    #[error("LiveKit's signalling did not open: {0}")]
    Connect(String),
    #[error("not a LiveKit address")]
    Address,
    #[error("no certificates to check LiveKit's server with")]
    NoCertificates,
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error(transparent)]
    Key(#[from] KeyError),
    #[error("the frame key could not be made")]
    KeyTask,
}

/// What a track carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Microphone,
    Camera,
    ScreenShare,
    ScreenShareAudio,
    Unknown,
}

impl Source {
    fn from_proto(value: i32) -> Self {
        match proto::TrackSource::try_from(value) {
            Ok(proto::TrackSource::Microphone) => Source::Microphone,
            Ok(proto::TrackSource::Camera) => Source::Camera,
            Ok(proto::TrackSource::ScreenShare) => Source::ScreenShare,
            Ok(proto::TrackSource::ScreenShareAudio) => Source::ScreenShareAudio,
            _ => Source::Unknown,
        }
    }
}

/// How the room is joined.
#[derive(Clone, Debug)]
pub struct RoomOptions {
    pub publish_audio: bool,
    pub publish_video: bool,
    /// The codec this client's video goes in: VP8 (Meet's default), VP9 or H.264. AV1 is not sealed (LiveKit's
    /// encryption refuses it).
    pub video_codec: VideoCodec,
    /// LiveKit's backup codec, announced with each video track and published when a subscriber asks for it: VP8,
    /// where the primary is another.
    pub backup_codec: Option<VideoCodec>,
    /// The codecs this client takes on the subscriber connection, best first (what it decodes; never AV1).
    pub receive_codecs: Vec<VideoCodec>,
    /// The camera's size, as announced.
    pub video_size: (u32, u32),
    /// Only relayed candidates (through LiveKit's TURN).
    pub relay_only: bool,
    /// The DTLS role the engine answers LiveKit's subscriber offers with: the client, which LiveKit's ICE-lite media
    /// server needs.
    pub answering_dtls_role: DtlsRole,
}

impl Default for RoomOptions {
    fn default() -> Self {
        Self {
            publish_audio: true,
            publish_video: true,
            video_codec: VideoCodec::Vp8,
            backup_codec: None,
            receive_codecs: vec![VideoCodec::Vp8, VideoCodec::Vp9],
            video_size: (640, 360),
            relay_only: false,
            answering_dtls_role: DtlsRole::Client,
        }
    }
}

/// A remote track, by LiveKit's IDs: its participant's and its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackRef {
    pub participant: String,
    pub track: String,
}

impl TrackRef {
    /// From the IDs the subscriber's description gives a track, as LiveKit's web client reads them: the stream is
    /// `<participant>|<track>`, and the track's own ID stands in where the stream's second half is not a track's.
    fn from_ids(stream_id: &str, track_id: &str) -> Self {
        match stream_id.split_once('|') {
            Some((participant, rest)) => {
                let track = if rest.starts_with("TR") { rest } else { track_id };
                Self { participant: participant.to_owned(), track: track.to_owned() }
            }
            None => Self { participant: stream_id.to_owned(), track: track_id.to_owned() },
        }
    }
}

/// A track a participant publishes.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackInfo {
    pub sid: String,
    pub name: String,
    pub source: Source,
    pub audio: bool,
    pub muted: bool,
    pub width: u32,
    pub height: u32,
    pub mime_type: String,
    /// Sealed with LiveKit's frame encryption (`encryption: GCM`).
    pub encrypted: bool,
}

/// Someone in the room, as LiveKit says.
#[derive(Clone, Debug, PartialEq)]
pub struct Participant {
    pub sid: String,
    pub identity: String,
    /// The name LiveKit was given; Meet's are sealed, for Meet's layer to open.
    pub name: String,
    pub metadata: String,
    pub attributes: HashMap<String, String>,
    pub tracks: Vec<TrackInfo>,
}

impl Participant {
    fn from_proto(info: &proto::ParticipantInfo) -> Self {
        let tracks = info
            .tracks
            .iter()
            .map(|track| TrackInfo {
                sid: track.sid.clone(),
                name: track.name.clone(),
                source: Source::from_proto(track.source),
                audio: track.r#type == proto::TrackType::Audio as i32,
                muted: track.muted,
                width: track.width,
                height: track.height,
                mime_type: track.mime_type.clone(),
                encrypted: track.encryption == proto::encryption::Type::Gcm as i32,
            })
            .collect();
        Self {
            sid: info.sid.clone(),
            identity: info.identity.clone(),
            name: info.name.clone(),
            metadata: info.metadata.clone(),
            attributes: info.attributes.clone(),
            tracks,
        }
    }
}

/// Someone speaking, as LiveKit's media server hears it.
#[derive(Clone, Debug, PartialEq)]
pub struct Speaker {
    pub sid: String,
    pub level: f32,
    pub active: bool,
}

/// A data packet received (LiveKit's `UserPacket`; Meet's chat is sealed in it by Meet's core).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataIn {
    pub from_identity: String,
    pub from_sid: String,
    pub topic: Option<String>,
    pub payload: Vec<u8>,
    pub reliable: bool,
}

/// A data packet to send: to everyone, or to the participants named by identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataOut {
    pub payload: Vec<u8>,
    pub topic: Option<String>,
    pub reliable: bool,
    pub destination_identities: Vec<String>,
}

/// An encoded video frame of this client's, and what its encoder said of it.
#[derive(Clone, Copy, Debug)]
pub struct OutgoingVideo<'a> {
    pub data: &'a [u8],
    pub keyframe: bool,
    pub size: Option<(u16, u16)>,
    /// Its codec: the room's primary (on the track's own sender) or its backup (on the backup's lane, once
    /// published).
    pub codec: VideoCodec,
}

/// What the room did, counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomStats {
    /// WebSockets opened: one a room.
    pub websockets: u32,
    pub audio_sent: u64,
    pub video_sent: u64,
    /// Frames not sent because no key was in yet (nothing goes unsealed).
    pub unsealed_dropped: u64,
    pub audio_opened: u64,
    pub video_opened: u64,
    /// Video frames the builder lost (a packet missing): never opened.
    pub frames_lost: u64,
    /// Frames under a key index not held (yet): a sender ahead in a key change.
    pub no_key: u64,
    /// Frames the key of their index did not open.
    pub failed: u64,
    /// Frames whose trailer was not LiveKit's.
    pub malformed: u64,
    pub server_frames: u64,
    pub keyframes_asked: u64,
    pub data_sent: u64,
    pub data_received: u64,
}

impl RoomStats {
    fn not_opened(&mut self, why: OpenError) {
        match why {
            OpenError::NoKey(_) => self.no_key += 1,
            OpenError::Failed(_) => self.failed += 1,
            OpenError::Short | OpenError::IvLength(_) => self.malformed += 1,
        }
    }
}

/// What the room tells.
#[derive(Clone, Debug)]
pub enum RoomEvent {
    /// In the room: this client as LiveKit knows it, and who else is there.
    Joined { room: String, me: Participant, others: Vec<Participant> },
    /// Someone joined, or what is known of them changed (their tracks, name, mute).
    Participant(Participant),
    ParticipantLeft { sid: String, identity: String },
    /// One of this client's tracks is published, with the ID LiveKit gave it.
    Published { source: Source, sid: String },
    /// The publisher's or the subscriber's connection changed.
    Connection { subscriber: bool, state: LinkState },
    TrackStarted { track: TrackRef, audio: bool },
    TrackEnded { track: TrackRef },
    /// An Opus packet of a remote track, opened.
    Audio { track: TrackRef, sequence: u16, payload: Bytes },
    /// A video frame of a remote track, rebuilt and opened, for a decoder.
    Video { track: TrackRef, frame: ReceivedFrame },
    Data(DataIn),
    Speakers(Vec<Speaker>),
    /// LiveKit muted or unmuted one of this client's tracks.
    MutedByServer { source: Source, muted: bool },
    /// The codecs one of this client's video sources should be encoded in changed (LiveKit asked for the backup, or
    /// moved every subscriber to it): as [`Room::codecs_wanted`] says from now.
    Codecs { source: Source, codecs: Vec<VideoCodec> },
    /// The room is over for this client: left, sent away, or the signalling lost. Always the last event.
    Left { reason: String, can_reconnect: bool },
}

enum Command {
    Leave,
    Data(DataOut),
    Mute { source: Source, muted: bool },
    Keyframe(u64),
    /// Publishes a screen share's track, at this size (as announced).
    StartScreen { width: u32, height: u32 },
    /// Takes the screen share's track down.
    StopScreen,
}

/// What the room's tasks and its caller share.
struct Shared {
    keys: KeyRing,
    options: RoomOptions,
    /// The publisher, once connected: this client's media go on it.
    publisher: RwLock<Option<Arc<PeerLink>>>,
    sif_trailer: RwLock<Vec<u8>>,
    muted: Mutex<HashMap<Source, bool>>,
    ivs: Mutex<Ivs>,
    stats: Mutex<RoomStats>,
    /// The screen share's track is published and on the publisher: its frames may go.
    screen: std::sync::atomic::AtomicBool,
    /// The codecs each video source is encoded in now ([`Room::codecs_wanted`]); the primary alone where not said.
    wanted: Mutex<HashMap<Source, Vec<VideoCodec>>>,
    /// The primary and backup codecs: the options', or VP8 alone where LiveKit's join does not enable the primary.
    publishing: RwLock<(VideoCodec, Option<VideoCodec>)>,
}

impl Shared {
    fn count(&self, count: impl FnOnce(&mut RoomStats)) {
        if let Ok(mut stats) = self.stats.lock() {
            count(&mut stats);
        }
    }

    fn publisher(&self) -> Option<Arc<PeerLink>> {
        self.publisher.read().ok().and_then(|link| link.clone())
    }

    fn muted(&self, source: Source) -> bool {
        self.muted.lock().ok().and_then(|muted| muted.get(&source).copied()).unwrap_or(false)
    }

    /// The primary codec and the backup.
    fn publishing(&self) -> (VideoCodec, Option<VideoCodec>) {
        self.publishing.read().map(|publishing| *publishing).unwrap_or((VideoCodec::Vp8, None))
    }

    fn codecs_wanted(&self, source: Source) -> Vec<VideoCodec> {
        self.wanted.lock().ok().and_then(|wanted| wanted.get(&source).cloned()).unwrap_or_else(|| vec![self.publishing().0])
    }

    /// The lane a source's frames of `codec` go on: none for the primary (the track's own sender), the backup's lane
    /// for the backup; `None` for a codec the room does not send.
    fn lane(&self, source: Source, codec: VideoCodec) -> Option<Option<&'static str>> {
        let (primary, backup) = self.publishing();
        if codec == primary {
            return Some(match source {
                Source::ScreenShare => Some(SCREEN_CID),
                _ => None,
            });
        }
        (Some(codec) == backup).then_some(Some(match source {
            Source::ScreenShare => SCREEN_BACKUP_CID,
            _ => VIDEO_BACKUP_CID,
        }))
    }
}

/// The codecs a `SubscribedQualityUpdate` asks a track to be sent in: each with any quality enabled, in the room's order
/// (primary, backup). Where it enables nothing at all (no one watching, or an update that says nothing of codecs), the
/// primary alone: a source is never stopped on LiveKit's word that no one watches, since a newcomer's first picture
/// would then wait for the next update.
fn wanted_codecs(update: &proto::SubscribedQualityUpdate, primary: VideoCodec, backup: Option<VideoCodec>) -> Vec<VideoCodec> {
    let enabled = |codec: VideoCodec| {
        update.subscribed_codecs.iter().any(|subscribed| {
            VideoCodec::from_token(subscribed.codec.trim_start_matches("video/")) == Some(codec) && subscribed.qualities.iter().any(|quality| quality.enabled)
        })
    };
    let wanted: Vec<VideoCodec> = std::iter::once(primary).chain(backup).filter(|codec| enabled(*codec)).collect();
    if wanted.is_empty() { vec![primary] } else { wanted }
}

/// A video track's simulcast codecs as announced: the primary, with the track's own ID, and the backup with none (it
/// is published later, on its own lane, if a subscriber asks for it), as LiveKit's web client announces them.
fn simulcast_codecs(cid: &str, primary: VideoCodec, backup: Option<VideoCodec>) -> Vec<proto::SimulcastCodec> {
    let mut codecs = vec![proto::SimulcastCodec { codec: primary.token().to_owned(), cid: cid.to_owned(), ..Default::default() }];
    codecs.extend(backup.map(|backup| proto::SimulcastCodec { codec: backup.token().to_owned(), cid: String::new(), ..Default::default() }));
    codecs
}

/// A video track's one layer, as LiveKit's web client describes a track sent without simulcast: its size, at high
/// quality. LiveKit maps what its subscribers ask for onto the track's layers, so a track announced with none is told
/// every codec's qualities as off (seen against Meet's LiveKit, W27P1), and a backup asked for would read as unwatched.
fn one_layer(width: u32, height: u32) -> Vec<proto::VideoLayer> {
    vec![proto::VideoLayer { quality: proto::VideoQuality::High as i32, width, height, ..Default::default() }]
}

/// A LiveKit room joined. Dropping it leaves the room.
pub struct Room {
    commands: mpsc::UnboundedSender<Command>,
    shared: Arc<Shared>,
    driver: Mutex<Option<JoinHandle<()>>>,
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The address the signalling dials: the token's URL (an `https` one read as `wss`), `/rtc`, and the token.
pub fn address(url: &str, token: &str) -> Result<String, RoomError> {
    let base = url.trim().trim_end_matches('/');
    let base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if base.starts_with("wss://") || base.starts_with("ws://") {
        base.to_owned()
    } else {
        return Err(RoomError::Address);
    };
    Ok(format!(
        "{base}/rtc?access_token={token}&auto_subscribe=1&sdk=rust&version={}&protocol={PROTOCOL}&adaptive_stream=0",
        env!("CARGO_PKG_VERSION")
    ))
}

/// Takes the token out of any text that may quote the address.
fn redact(text: &str) -> String {
    match text.split_once("access_token=") {
        Some((before, after)) => {
            let rest = after.split_once('&').map_or("", |(_, rest)| rest);
            format!("{before}access_token=…&{rest}")
        }
        None => text.to_owned(),
    }
}

/// TLS for the WebSocket on Cera's provider, aws-lc-rs, named here: with Meet's core in the build rustls has two
/// providers, and a client made without naming one panics (ARCHITECTURE.md, "Using the SDK").
fn tls() -> Result<Arc<rustls::ClientConfig>, RoomError> {
    let mut roots = rustls::RootCertStore::empty();
    for certificate in rustls_native_certs::load_native_certs().certs {
        let _ = roots.add(certificate);
    }
    if roots.is_empty() {
        return Err(RoomError::NoCertificates);
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|why| RoomError::Connect(why.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

async fn open_socket(address: &str) -> Result<Socket, RoomError> {
    let connector = if address.starts_with("wss://") { Some(tokio_tungstenite::Connector::Rustls(tls()?)) } else { None };
    let (socket, _) = tokio_tungstenite::connect_async_tls_with_config(address, None, false, connector)
        .await
        .map_err(|why| RoomError::Connect(redact(&why.to_string())))?;
    Ok(socket)
}

impl Room {
    /// Joins the room at `url` with `token` (Meet's API gives both, `access-tokens`): opens the signalling and
    /// starts the room's tasks. [`RoomEvent::Joined`] follows, or [`RoomEvent::Left`].
    pub async fn connect(url: &str, token: &str, options: RoomOptions) -> Result<(Room, mpsc::UnboundedReceiver<RoomEvent>), RoomError> {
        if crate::assemble::kind(options.video_codec).is_none() {
            return Err(RoomError::Engine(EngineError::WebRtc(format!("{} is not sent sealed", options.video_codec))));
        }
        let mut options = options;
        options.backup_codec = options.backup_codec.filter(|backup| *backup != options.video_codec && crate::assemble::kind(*backup).is_some());
        options.receive_codecs.retain(|codec| crate::assemble::kind(*codec).is_some());
        if options.receive_codecs.is_empty() {
            options.receive_codecs.push(VideoCodec::Vp8);
        }
        let socket = open_socket(&address(url, token)?).await?;
        let shared = Arc::new(Shared {
            keys: KeyRing::new(),
            publisher: RwLock::new(None),
            sif_trailer: RwLock::new(Vec::new()),
            muted: Mutex::new(HashMap::new()),
            ivs: Mutex::new(Ivs::new()),
            stats: Mutex::new(RoomStats { websockets: 1, ..Default::default() }),
            screen: std::sync::atomic::AtomicBool::new(false),
            wanted: Mutex::new(HashMap::new()),
            publishing: RwLock::new((options.video_codec, options.backup_codec)),
            options,
        });
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let (events, events_rx) = mpsc::unbounded_channel();
        let driver = tokio::spawn(drive(socket, shared.clone(), commands_rx, commands.clone(), events));
        Ok((Room { commands, shared, driver: Mutex::new(Some(driver)) }, events_rx))
    }

    /// The meeting's frame keys: [`Room::set_group_key`] puts each epoch's in.
    pub fn keys(&self) -> &KeyRing {
        &self.shared.keys
    }

    /// Puts in the frame key of `epoch` from Meet's group key (base64, as `App::get_group_key` gives it), derived on a
    /// blocking thread (PBKDF2's hundred thousand rounds), and seals with it from now on; earlier epochs' keys stay
    /// for opening.
    pub async fn set_group_key(&self, group_key: String, epoch: u64) -> Result<(), RoomError> {
        let group_key = zeroize::Zeroizing::new(group_key);
        let key = tokio::task::spawn_blocking(move || FrameKey::derive(&group_key, epoch)).await.map_err(|_| RoomError::KeyTask)??;
        self.shared.keys.install(key);
        Ok(())
    }

    fn seal(&self, kind: Kind, frame: &[u8]) -> Option<Vec<u8>> {
        let mut ivs = self.shared.ivs.lock().ok()?;
        let sealed = self.shared.keys.seal(kind, frame, &mut ivs);
        if sealed.is_none() {
            self.shared.count(|stats| stats.unsealed_dropped += 1);
        }
        sealed
    }

    /// Sends one Opus packet (20 ms) of the microphone, sealed; false where it did not go (not connected yet, no
    /// key yet, muted, or not published).
    pub async fn send_audio(&self, opus: &[u8]) -> bool {
        if !self.shared.options.publish_audio || self.shared.muted(Source::Microphone) {
            return false;
        }
        let Some(link) = self.shared.publisher() else { return false };
        let Some(sealed) = self.seal(Kind::Audio, opus) else { return false };
        let sent = link.send_audio(&sealed).await.is_ok();
        if sent {
            self.shared.count(|stats| stats.audio_sent += 1);
        }
        sent
    }

    /// Sends one encoded frame of the camera, sealed: in [`RoomOptions::video_codec`] on the track's own sender, or in
    /// the backup codec on its lane once LiveKit asked for it; false where it did not go.
    pub async fn send_video(&self, frame: OutgoingVideo<'_>) -> bool {
        if !self.shared.options.publish_video || self.shared.muted(Source::Camera) {
            return false;
        }
        self.send_frame(Source::Camera, frame).await
    }

    async fn send_frame(&self, source: Source, frame: OutgoingVideo<'_>) -> bool {
        let codec = frame.codec;
        let Some(lane) = self.shared.lane(source, codec) else { return false };
        let Some(kind) = crate::assemble::kind(codec) else { return false };
        let Some(link) = self.shared.publisher() else { return false };
        let Some(sealed) = self.seal(kind, frame.data) else { return false };
        let info = FrameInfo { keyframe: frame.keyframe, size: frame.size };
        let sent = match lane {
            None => link.send_video_frame(codec, &sealed, Some(info)).await,
            Some(lane) => link.send_lane_frame(lane, codec, &sealed, Some(info)).await,
        };
        let sent = sent.is_ok_and(|packets| packets > 0);
        if sent {
            self.shared.count(|stats| stats.video_sent += 1);
        }
        sent
    }

    /// The codecs a video source should be encoded in now, primary first: the primary alone, until LiveKit asks for
    /// the backup too, or moves every subscriber to it ([`RoomEvent::Codecs`] tells each change).
    pub fn codecs_wanted(&self, source: Source) -> Vec<VideoCodec> {
        self.shared.codecs_wanted(source)
    }

    /// What the receivers of a source's video in `codec` said since the last call: keyframes asked, the bit rate they
    /// take, their losses.
    pub fn video_feedback(&self, source: Source, codec: VideoCodec) -> crate::engine::VideoFeedback {
        let Some(link) = self.shared.publisher() else { return Default::default() };
        match self.shared.lane(source, codec) {
            Some(None) => link.take_video_feedback(),
            Some(Some(lane)) => link.take_lane_feedback(lane),
            None => Default::default(),
        }
    }

    /// Starts publishing a screen share of `size` (width, height), a second video track beside the camera's, in the
    /// room's codec: LiveKit is asked to take the track, and the publisher is offered again with it. Frames go with
    /// [`Room::send_screen`] once [`RoomEvent::Published`] says `Source::ScreenShare` is on its way; false where the
    /// room is not connected yet.
    pub fn start_screen(&self, size: (u32, u32)) -> bool {
        if self.shared.publisher().is_none() {
            return false;
        }
        let _ = self.commands.send(Command::StartScreen { width: size.0, height: size.1 });
        true
    }

    /// Stops the screen share: the track comes down and the publisher is offered again without it.
    pub fn stop_screen(&self) {
        self.shared.screen.store(false, std::sync::atomic::Ordering::Relaxed);
        let _ = self.commands.send(Command::StopScreen);
    }

    /// Sends one encoded frame of the screen share, sealed as the camera's are, in the primary or the backup codec;
    /// false where it did not go (the track is not up yet, no key yet).
    pub async fn send_screen(&self, frame: OutgoingVideo<'_>) -> bool {
        if !self.shared.screen.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        self.send_frame(Source::ScreenShare, frame).await
    }

    /// Whether the receivers of the screen share in the primary codec asked for a keyframe since the last call.
    pub fn screen_keyframe_wanted(&self) -> bool {
        self.video_feedback(Source::ScreenShare, self.shared.publishing().0).keyframe
    }

    /// Whether the receivers of this client's camera in the primary codec asked for a keyframe since the last call.
    pub fn keyframe_wanted(&self) -> bool {
        self.video_feedback(Source::Camera, self.shared.publishing().0).keyframe
    }

    /// Sends a data packet on the publisher's `_reliable` or `_lossy` channel; it waits there until the channel is
    /// open.
    pub fn send_data(&self, data: DataOut) {
        let _ = self.commands.send(Command::Data(data));
    }

    /// Mutes or unmutes this client's microphone or camera: LiveKit is told, and nothing of it is sent while muted.
    pub fn set_muted(&self, source: Source, muted: bool) {
        if let Ok(mut known) = self.shared.muted.lock() {
            known.insert(source, muted);
        }
        let _ = self.commands.send(Command::Mute { source, muted });
    }

    /// Leaves the room: LiveKit is told, the connections closed; [`RoomEvent::Left`] follows.
    pub fn leave(&self) {
        let _ = self.commands.send(Command::Leave);
    }

    /// Waits until the room has ended (left, or lost).
    pub async fn ended(&self) {
        let driver = self.driver.lock().ok().and_then(|mut driver| driver.take());
        if let Some(driver) = driver {
            let _ = driver.await;
        }
    }

    pub fn stats(&self) -> RoomStats {
        self.shared.stats.lock().map(|stats| stats.clone()).unwrap_or_default()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Leave);
    }
}

fn request(message: Request) -> tungstenite::Message {
    tungstenite::Message::Binary(proto::SignalRequest { message: Some(message) }.encode_to_vec().into())
}

fn candidate_json(candidate: &Candidate) -> String {
    serde_json::json!({ "candidate": candidate.candidate, "sdpMid": candidate.sdp_mid, "sdpMLineIndex": candidate.sdp_mline_index }).to_string()
}

fn link_config(shared: &Shared, ice_servers: Vec<IceServer>) -> LinkConfig {
    LinkConfig {
        ice_servers,
        relay_only: shared.options.relay_only,
        answering_dtls_role: shared.options.answering_dtls_role,
        data_channels: vec![
            DataChannelSpec { label: RELIABLE.into(), ordered: true, max_retransmits: None },
            DataChannelSpec { label: LOSSY.into(), ordered: false, max_retransmits: Some(0) },
        ],
        track_names: TrackNames { stream: Some(STREAM.into()), audio: Some(AUDIO_CID.into()), video: Some(VIDEO_CID.into()) },
        no_receivers: true,
        // The camera offers its primary codec first and the backup after it, as a browser offers every codec with the
        // chosen one first: the camera's sender sends the primary, and the backup is negotiated from the first offer on,
        // which a backup lane added later needs (webrtc-rs keeps only the codecs negotiated). The backup goes on a lane of
        // its own, as LiveKit publishes it.
        camera_codecs: Some({
            let (primary, backup) = shared.publishing();
            std::iter::once(primary).chain(backup).collect()
        }),
    }
}

/// One connection's negotiation: candidates that came before its remote description wait for it.
#[derive(Default)]
struct Negotiation {
    link: Option<Arc<PeerLink>>,
    remote_set: bool,
    pending: Vec<Candidate>,
}

impl Negotiation {
    async fn candidate(&mut self, candidate: Candidate) {
        match &self.link {
            Some(link) if self.remote_set => {
                let _ = link.add_candidate(&candidate).await;
            }
            _ => self.pending.push(candidate),
        }
    }

    async fn remote_set(&mut self) {
        self.remote_set = true;
        if let Some(link) = &self.link {
            for candidate in std::mem::take(&mut self.pending) {
                let _ = link.add_candidate(&candidate).await;
            }
        }
    }
}

/// The room's signalling: the socket, the commands, the links' negotiation; until the room ends.
async fn drive(
    mut socket: Socket,
    shared: Arc<Shared>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    commands_tx: mpsc::UnboundedSender<Command>,
    events: mpsc::UnboundedSender<RoomEvent>,
) {
    let (link_tx, mut link_events) = mpsc::unbounded_channel::<LinkEvent>();
    let (media_tx, media_rx) = mpsc::unbounded_channel::<LinkEvent>();
    let media = tokio::spawn(receive_media(media_rx, shared.clone(), events.clone(), commands_tx));
    let mut publisher = Negotiation::default();
    let mut subscriber = Negotiation::default();
    let mut config = LinkConfig::default();
    let mut me: Option<Participant> = None;
    // This client's tracks: the cid each was announced by, its source, and LiveKit's ID once published.
    let mut tracks: Vec<(&'static str, Source, Option<String>)> = Vec::new();
    // The backup codec's lanes published so far, and the screen share's size as announced.
    let mut backups: Vec<&'static str> = Vec::new();
    let mut screen_size = (0u32, 0u32);
    let mut offered = false;
    // The publisher is offered again when its tracks change (the screen share's): one offer at a time, the next after
    // LiveKit's answer to the last.
    let mut awaiting_answer = false;
    let mut wants_offer = false;
    let mut ping = tokio::time::interval(Duration::from_secs(10));
    let mut ping_timeout = Duration::from_secs(30);
    let mut last_pong = Instant::now();
    let mut second = tokio::time::interval(Duration::from_secs(1));
    let started = Instant::now();
    let mut publisher_connected = false;

    let (reason, can_reconnect, we_left) = 'signalling: loop {
        tokio::select! {
            message = socket.next() => {
                let message = match message {
                    Some(Ok(message)) => message,
                    Some(Err(why)) => break (format!("LiveKit's signalling failed: {}", redact(&why.to_string())), true, false),
                    None => break ("LiveKit closed the signalling".to_owned(), true, false),
                };
                let tungstenite::Message::Binary(bytes) = message else { continue };
                let Ok(response) = proto::SignalResponse::decode(bytes.as_ref()) else { continue };
                match response.message {
                    Some(Response::Join(join)) => {
                        if let Ok(mut trailer) = shared.sif_trailer.write() {
                            *trailer = join.sif_trailer.clone();
                        }
                        if join.ping_interval > 0 {
                            ping = tokio::time::interval(Duration::from_secs(join.ping_interval as u64));
                        }
                        if join.ping_timeout > 0 {
                            ping_timeout = Duration::from_secs(join.ping_timeout as u64);
                        }
                        let ice_servers = join.ice_servers.iter().map(|server| IceServer {
                            urls: server.urls.clone(),
                            username: (!server.username.is_empty()).then(|| server.username.clone()),
                            credential: (!server.credential.is_empty()).then(|| server.credential.clone()),
                        }).collect();
                        config = link_config(&shared, ice_servers);
                        let own = join.participant.as_ref().map(Participant::from_proto);
                        me = own.clone();
                        let others = join.other_participants.iter().map(Participant::from_proto).collect();
                        let room = join.room.as_ref().map(|room| room.name.clone()).unwrap_or_default();
                        let _ = events.send(RoomEvent::Joined { room, me: own.unwrap_or_else(|| Participant::from_proto(&Default::default())), others });
                        let (audio, video) = (shared.options.publish_audio, shared.options.publish_video);
                        // What LiveKit's server takes from this client (its `enabled_publish_codecs`, empty where it
                        // says nothing): a primary it does not take falls back to VP8, as it would fall back itself.
                        let enabled: Vec<&str> = join.enabled_publish_codecs.iter().map(|codec| codec.mime.as_str()).collect();
                        let takes = |codec: VideoCodec| enabled.is_empty() || enabled.iter().any(|mime| mime.eq_ignore_ascii_case(codec.mime_type()));
                        let (mut primary, mut backup) = shared.publishing();
                        if !takes(primary) {
                            tracing::info!(primary = %primary, "LiveKit does not take the primary codec: VP8");
                            (primary, backup) = (VideoCodec::Vp8, None);
                            if let Ok(mut publishing) = shared.publishing.write() {
                                *publishing = (primary, backup);
                            }
                            let _ = events.send(RoomEvent::Codecs { source: Source::Camera, codecs: vec![primary] });
                        }
                        config = link_config(&shared, config.ice_servers.clone());
                        tracing::info!(primary = %primary, backup = ?backup, enabled = ?enabled, "publishing video");
                        let codecs: Vec<VideoCodec> = std::iter::once(primary).chain(backup).collect();
                        let link = match PeerLink::new(PeerKey::new(PUBLISHER, ROOM_TYPE), &config, audio, video, &codecs, link_tx.clone(), media_tx.clone()).await {
                            Ok(link) => Arc::new(link),
                            Err(why) => break (why.to_string(), false, true),
                        };
                        publisher.link = Some(link);
                        let (width, height) = shared.options.video_size;
                        for (wanted, cid, name, kind, source) in [
                            (audio, AUDIO_CID, "microphone", proto::TrackType::Audio, Source::Microphone),
                            (video, VIDEO_CID, "camera", proto::TrackType::Video, Source::Camera),
                        ] {
                            if !wanted {
                                continue;
                            }
                            let add = proto::AddTrackRequest {
                                cid: cid.to_owned(),
                                name: name.to_owned(),
                                r#type: kind as i32,
                                source: if source == Source::Microphone { proto::TrackSource::Microphone } else { proto::TrackSource::Camera } as i32,
                                width: if kind == proto::TrackType::Video { width } else { 0 },
                                height: if kind == proto::TrackType::Video { height } else { 0 },
                                disable_red: true,
                                encryption: proto::encryption::Type::Gcm as i32,
                                simulcast_codecs: if kind == proto::TrackType::Video { simulcast_codecs(cid, primary, backup) } else { Vec::new() },
                                layers: if kind == proto::TrackType::Video { one_layer(width, height) } else { Vec::new() },
                                ..Default::default()
                            };
                            tracks.push((cid, source, None));
                            let _ = socket.send(request(Request::AddTrack(add))).await;
                        }
                    }
                    Some(Response::TrackPublished(published)) => {
                        let sid = published.track.as_ref().map(|track| track.sid.clone()).unwrap_or_default();
                        if let Some(entry) = tracks.iter_mut().find(|(cid, _, _)| *cid == published.cid) {
                            entry.2 = Some(sid.clone());
                            let source = entry.1;
                            let _ = events.send(RoomEvent::Published { source, sid });
                            // The screen share's track goes on the publisher, which is offered again with it.
                            if source == Source::ScreenShare {
                                if let Some(link) = &publisher.link {
                                    let (primary, backup) = shared.publishing();
                                    let codecs: Vec<VideoCodec> = std::iter::once(primary).chain(backup).collect();
                                    if let Err(why) = link.add_lane(SCREEN_CID, &codecs).await {
                                        break (why.to_string(), false, true);
                                    }
                                    wants_offer = true;
                                }
                            }
                        }
                    }
                    Some(Response::Answer(answer)) => {
                        if let Some(link) = &publisher.link {
                            if let Err(why) = link.apply_answer(&answer.sdp).await {
                                break (why.to_string(), false, true);
                            }
                            publisher.remote_set().await;
                            awaiting_answer = false;
                            // Frames of the screen go once the track it is in is answered.
                            shared.screen.store(tracks.iter().any(|(_, source, sid)| *source == Source::ScreenShare && sid.is_some()), std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                    Some(Response::Offer(offer)) => {
                        if subscriber.link.is_none() {
                            let codecs = shared.options.receive_codecs.clone();
                            match PeerLink::new(PeerKey::new(SUBSCRIBER, ROOM_TYPE), &config, false, false, &codecs, link_tx.clone(), media_tx.clone()).await {
                                Ok(link) => subscriber.link = Some(Arc::new(link)),
                                Err(why) => break (why.to_string(), false, true),
                            }
                        }
                        if let Some(link) = &subscriber.link {
                            match link.accept_offer(&offer.sdp).await {
                                Ok(sdp) => {
                                    let answer = proto::SessionDescription { r#type: "answer".into(), sdp, id: offer.id, ..Default::default() };
                                    let _ = socket.send(request(Request::Answer(answer))).await;
                                }
                                Err(why) => break (why.to_string(), false, true),
                            }
                            subscriber.remote_set().await;
                        }
                    }
                    Some(Response::Trickle(trickle)) => {
                        let Ok(candidate) = serde_json::from_str::<Candidate>(&trickle.candidate_init) else { continue };
                        if trickle.target == proto::SignalTarget::Subscriber as i32 {
                            subscriber.candidate(candidate).await;
                        } else {
                            publisher.candidate(candidate).await;
                        }
                    }
                    Some(Response::Update(update)) => {
                        let own = me.as_ref().map(|me| me.sid.clone()).unwrap_or_default();
                        for info in update.participants.iter().filter(|info| info.sid != own) {
                            let event = if info.state == proto::participant_info::State::Disconnected as i32 {
                                RoomEvent::ParticipantLeft { sid: info.sid.clone(), identity: info.identity.clone() }
                            } else {
                                RoomEvent::Participant(Participant::from_proto(info))
                            };
                            let _ = events.send(event);
                        }
                    }
                    Some(Response::Mute(mute)) => {
                        if let Some((_, source, _)) = tracks.iter().find(|(_, _, sid)| sid.as_deref() == Some(mute.sid.as_str())) {
                            if let Ok(mut known) = shared.muted.lock() {
                                known.insert(*source, mute.muted);
                            }
                            let _ = events.send(RoomEvent::MutedByServer { source: *source, muted: mute.muted });
                        }
                    }
                    Some(Response::SubscribedQualityUpdate(update)) => {
                        tracing::debug!(
                            track = %update.track_sid,
                            codecs = ?update.subscribed_codecs.iter().map(|codec| (codec.codec.as_str(), codec.qualities.iter().filter(|quality| quality.enabled).count())).collect::<Vec<_>>(),
                            "LiveKit's subscribed qualities"
                        );
                        let Some((_, source, Some(sid))) = tracks.iter().find(|(_, _, sid)| sid.as_deref() == Some(update.track_sid.as_str())).cloned() else { continue };
                        let (primary, backup) = shared.publishing();
                        let codecs = wanted_codecs(&update, primary, backup);
                        // The backup asked for the first time: its lane published beside the track, as LiveKit's web
                        // client publishes an additional codec (the track's ID, the lane's own client ID).
                        if let Some(backup) = backup.filter(|backup| codecs.contains(backup)) {
                            let lane = if source == Source::ScreenShare { SCREEN_BACKUP_CID } else { VIDEO_BACKUP_CID };
                            if !backups.contains(&lane) {
                                if let Some(link) = &publisher.link {
                                    backups.push(lane);
                                    let (width, height) = if source == Source::ScreenShare { screen_size } else { shared.options.video_size };
                                    let add = proto::AddTrackRequest {
                                        cid: lane.to_owned(),
                                        sid: sid.clone(),
                                        r#type: proto::TrackType::Video as i32,
                                        source: if source == Source::ScreenShare { proto::TrackSource::ScreenShare } else { proto::TrackSource::Camera } as i32,
                                        width,
                                        height,
                                        encryption: proto::encryption::Type::Gcm as i32,
                                        simulcast_codecs: vec![proto::SimulcastCodec { codec: backup.token().to_owned(), cid: lane.to_owned(), ..Default::default() }],
                                        layers: one_layer(width, height),
                                        ..Default::default()
                                    };
                                    let _ = socket.send(request(Request::AddTrack(add))).await;
                                    if let Err(why) = link.add_lane(lane, &[backup]).await {
                                        break (why.to_string(), false, true);
                                    }
                                    wants_offer = true;
                                }
                            }
                        }
                        let changed = shared.wanted.lock().ok().map(|mut wanted| wanted.insert(source, codecs.clone()) != Some(codecs.clone())).unwrap_or(false);
                        if changed {
                            tracing::info!(?source, codecs = ?codecs, "LiveKit asked for these codecs");
                            let _ = events.send(RoomEvent::Codecs { source, codecs });
                        }
                    }
                    Some(Response::SpeakersChanged(changed)) => {
                        let speakers = changed.speakers.iter().map(|speaker| Speaker { sid: speaker.sid.clone(), level: speaker.level, active: speaker.active }).collect();
                        let _ = events.send(RoomEvent::Speakers(speakers));
                    }
                    Some(Response::Leave(leave)) => {
                        let reason = proto::DisconnectReason::try_from(leave.reason).map(|reason| reason.as_str_name().to_owned()).unwrap_or_else(|_| leave.reason.to_string());
                        break (format!("LiveKit ended the session ({reason})"), leave.can_reconnect, false);
                    }
                    Some(Response::Pong(_)) | Some(Response::PongResp(_)) => last_pong = Instant::now(),
                    // A newer token, for a resume Cera does not make: a dropped socket ends the room.
                    Some(Response::RefreshToken(_)) => {}
                    _ => {}
                }
                if wants_offer && !awaiting_answer && offered {
                    if let Some(link) = &publisher.link {
                        wants_offer = false;
                        awaiting_answer = true;
                        match link.create_offer().await {
                            Ok(sdp) => {
                                let offer = proto::SessionDescription { r#type: "offer".into(), sdp, ..Default::default() };
                                let _ = socket.send(request(Request::Offer(offer))).await;
                            }
                            Err(why) => break (why.to_string(), false, true),
                        }
                    }
                }
                if !offered && publisher.link.is_some() && tracks.iter().all(|(_, _, sid)| sid.is_some()) {
                    offered = true;
                    awaiting_answer = true;
                    if let Some(link) = &publisher.link {
                        match link.create_offer().await {
                            Ok(sdp) => {
                                let offer = proto::SessionDescription { r#type: "offer".into(), sdp, ..Default::default() };
                                let _ = socket.send(request(Request::Offer(offer))).await;
                            }
                            Err(why) => break (why.to_string(), false, true),
                        }
                    }
                }
            }
            Some(event) = link_events.recv() => match event {
                LinkEvent::Candidate { key, candidate, .. } => {
                    let target = if key.session == SUBSCRIBER { proto::SignalTarget::Subscriber } else { proto::SignalTarget::Publisher };
                    let trickle = proto::TrickleRequest { candidate_init: candidate_json(&candidate), target: target as i32, r#final: false };
                    let _ = socket.send(request(Request::Trickle(trickle))).await;
                }
                LinkEvent::State { key, state, .. } => {
                    let subscriber_link = key.session == SUBSCRIBER;
                    if !subscriber_link && state == LinkState::Connected && !publisher_connected {
                        publisher_connected = true;
                        if let Ok(mut shared_link) = shared.publisher.write() {
                            *shared_link = publisher.link.clone();
                        }
                    }
                    let _ = events.send(RoomEvent::Connection { subscriber: subscriber_link, state });
                    if state == LinkState::Failed {
                        break (format!("the {} connection failed", key.session), true, true);
                    }
                }
                LinkEvent::Data { label, data, text: false, .. } => {
                    let Ok(packet) = proto::DataPacket::decode(data.as_ref()) else { continue };
                    if let Some(data) = data_in(packet, &label) {
                        shared.count(|stats| stats.data_received += 1);
                        let _ = events.send(RoomEvent::Data(data));
                    }
                }
                _ => {}
            },
            Some(command) = commands.recv() => match command {
                Command::Leave => break ("left".to_owned(), false, true),
                Command::Data(out) => {
                    let Some(link) = &publisher.link else { continue };
                    let identity = me.as_ref().map(|me| me.identity.clone()).unwrap_or_default();
                    let reliable = out.reliable;
                    let packet = data_out(out, identity);
                    let label = if reliable { RELIABLE } else { LOSSY };
                    if link.send_data(label, Bytes::from(packet.encode_to_vec()), false).await {
                        shared.count(|stats| stats.data_sent += 1);
                    }
                }
                Command::Mute { source, muted } => {
                    if let Some((_, _, Some(sid))) = tracks.iter().find(|(_, known, _)| *known == source) {
                        let _ = socket.send(request(Request::Mute(proto::MuteTrackRequest { sid: sid.clone(), muted }))).await;
                    }
                }
                Command::StartScreen { width, height } => {
                    if tracks.iter().any(|(_, source, _)| *source == Source::ScreenShare) {
                        continue;
                    }
                    screen_size = (width, height);
                    tracks.push((SCREEN_CID, Source::ScreenShare, None));
                    let add = proto::AddTrackRequest {
                        cid: SCREEN_CID.to_owned(),
                        name: "screen_share".to_owned(),
                        r#type: proto::TrackType::Video as i32,
                        source: proto::TrackSource::ScreenShare as i32,
                        width,
                        height,
                        disable_red: true,
                        encryption: proto::encryption::Type::Gcm as i32,
                        simulcast_codecs: {
                            let (primary, backup) = shared.publishing();
                            simulcast_codecs(SCREEN_CID, primary, backup)
                        },
                        layers: one_layer(width, height),
                        ..Default::default()
                    };
                    let _ = socket.send(request(Request::AddTrack(add))).await;
                }
                Command::StopScreen => {
                    let had = tracks.iter().any(|(_, source, _)| *source == Source::ScreenShare);
                    tracks.retain(|(_, source, _)| *source != Source::ScreenShare);
                    if let Some(link) = &publisher.link {
                        if had {
                            // The share's lane, and its backup's where LiveKit had asked for it.
                            backups.retain(|lane| *lane != SCREEN_BACKUP_CID);
                            if let Ok(mut wanted) = shared.wanted.lock() {
                                wanted.remove(&Source::ScreenShare);
                            }
                            for lane in [SCREEN_CID, SCREEN_BACKUP_CID] {
                                if let Err(why) = link.remove_lane(lane).await {
                                    break 'signalling (why.to_string(), false, true);
                                }
                            }
                            wants_offer = true;
                        }
                        if wants_offer && !awaiting_answer {
                            wants_offer = false;
                            awaiting_answer = true;
                            match link.create_offer().await {
                                Ok(sdp) => {
                                    let offer = proto::SessionDescription { r#type: "offer".into(), sdp, ..Default::default() };
                                    let _ = socket.send(request(Request::Offer(offer))).await;
                                }
                                Err(why) => break (why.to_string(), false, true),
                            }
                        }
                    }
                }
                Command::Keyframe(track) => {
                    if let Some(link) = &subscriber.link {
                        link.request_keyframe_of(Some(track)).await;
                        shared.count(|stats| stats.keyframes_asked += 1);
                    }
                }
            },
            _ = ping.tick() => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as i64).unwrap_or(0);
                let _ = socket.send(request(Request::PingReq(proto::Ping { timestamp: now, rtt: 0 }))).await;
            }
            _ = second.tick() => {
                if last_pong.elapsed() > ping_timeout + Duration::from_secs(10) && started.elapsed() > ping_timeout {
                    break ("LiveKit's signalling stopped answering".to_owned(), true, false);
                }
                if !publisher_connected && started.elapsed() > CONNECT_TIMEOUT {
                    break ("the publisher connection did not connect".to_owned(), true, true);
                }
            }
        }
    };

    // Leaving, whatever ended it: LiveKit told (when this side ends it), the connections and the socket closed.
    if we_left {
        let leave = proto::LeaveRequest { can_reconnect: false, reason: proto::DisconnectReason::ClientInitiated as i32, ..Default::default() };
        let _ = socket.send(request(Request::Leave(leave))).await;
    }
    if let Ok(mut shared_link) = shared.publisher.write() {
        *shared_link = None;
    }
    for link in [publisher.link.take(), subscriber.link.take()].into_iter().flatten() {
        link.close().await;
    }
    let _ = socket.close(None).await;
    drop(link_tx);
    drop(media_tx);
    media.abort();
    let _ = events.send(RoomEvent::Left { reason, can_reconnect });
}

/// A data packet read: LiveKit's user packets alone (Meet's chat and reactions); the sender from the packet, or from
/// the user packet where an older server put it there.
#[allow(deprecated)]
fn data_in(packet: proto::DataPacket, label: &str) -> Option<DataIn> {
    let Some(proto::data_packet::Value::User(user)) = packet.value else { return None };
    let from_identity = if packet.participant_identity.is_empty() { user.participant_identity } else { packet.participant_identity };
    let from_sid = if packet.participant_sid.is_empty() { user.participant_sid } else { packet.participant_sid };
    let reliable = label != LOSSY;
    Some(DataIn { from_identity, from_sid, topic: user.topic, payload: user.payload, reliable })
}

/// A data packet to send, written as LiveKit's web client writes one: the sender, the kind and the destinations on
/// the packet, and on the user packet too, where older servers read them.
#[allow(deprecated)]
fn data_out(out: DataOut, identity: String) -> proto::DataPacket {
    let kind = if out.reliable { proto::data_packet::Kind::Reliable } else { proto::data_packet::Kind::Lossy };
    let user = proto::UserPacket {
        participant_identity: identity.clone(),
        payload: out.payload,
        destination_identities: out.destination_identities.clone(),
        topic: out.topic,
        ..Default::default()
    };
    proto::DataPacket {
        kind: kind as i32,
        participant_identity: identity,
        destination_identities: out.destination_identities,
        value: Some(proto::data_packet::Value::User(user)),
        ..Default::default()
    }
}

/// The remote tracks' media: each track told by its IDs, its frames opened (and video rebuilt first), losses and
/// frames that did not open counted, and a keyframe asked of the sender where a decoder will want one.
async fn receive_media(
    mut media: mpsc::UnboundedReceiver<LinkEvent>,
    shared: Arc<Shared>,
    events: mpsc::UnboundedSender<RoomEvent>,
    commands: mpsc::UnboundedSender<Command>,
) {
    let mut tracks: HashMap<u64, TrackRef> = HashMap::new();
    let mut assemblers: HashMap<u64, Assembler> = HashMap::new();
    // Each video track's last keyframe request, and whether a keyframe has come since it began.
    let mut asked: HashMap<u64, Instant> = HashMap::new();
    let mut keyframe_seen: HashMap<u64, bool> = HashMap::new();
    let sif = || shared.sif_trailer.read().map(|trailer| trailer.clone()).unwrap_or_default();
    let ask = |track: u64, asked: &mut HashMap<u64, Instant>| {
        if asked.get(&track).is_none_or(|last| last.elapsed() >= KEYFRAME_ASK) {
            asked.insert(track, Instant::now());
            let _ = commands.send(Command::Keyframe(track));
        }
    };
    while let Some(event) = media.recv().await {
        match event {
            LinkEvent::Track { track, audio, stream_id, track_id, .. } => {
                let reference = TrackRef::from_ids(&stream_id, &track_id);
                tracks.insert(track, reference.clone());
                let _ = events.send(RoomEvent::TrackStarted { track: reference, audio });
            }
            LinkEvent::TrackEnded { track, .. } => {
                assemblers.remove(&track);
                asked.remove(&track);
                keyframe_seen.remove(&track);
                if let Some(reference) = tracks.remove(&track) {
                    let _ = events.send(RoomEvent::TrackEnded { track: reference });
                }
            }
            LinkEvent::Audio { track, sequence, payload, .. } => {
                let Some(reference) = tracks.get(&track) else { continue };
                match shared.keys.open(Kind::Audio, &payload, &sif()) {
                    Ok(Opened::Frame(opened)) => {
                        shared.count(|stats| stats.audio_opened += 1);
                        let _ = events.send(RoomEvent::Audio { track: reference.clone(), sequence, payload: Bytes::from(opened) });
                    }
                    Ok(Opened::ServerFrame) => shared.count(|stats| stats.server_frames += 1),
                    Err(why) => shared.count(|stats| stats.not_opened(why)),
                }
            }
            LinkEvent::Video { track, codec: Some(codec), packet, .. } => {
                let Some(reference) = tracks.get(&track) else { continue };
                if assemblers.get(&track).is_none_or(|assembler| assembler.codec() != codec) {
                    let Some(assembler) = Assembler::new(codec) else { continue };
                    assemblers.insert(track, assembler);
                }
                let Some(assembler) = assemblers.get_mut(&track) else { continue };
                for assembled in assembler.push(*packet, &shared.keys, &sif()) {
                    match assembled {
                        Assembled::Frame(frame) => {
                            let seen = keyframe_seen.entry(track).or_insert(false);
                            *seen |= frame.keyframe;
                            if frame.after_loss {
                                shared.count(|stats| stats.frames_lost += 1);
                            }
                            if (frame.after_loss || !*seen) && !frame.keyframe {
                                ask(track, &mut asked);
                            }
                            shared.count(|stats| stats.video_opened += 1);
                            let _ = events.send(RoomEvent::Video { track: reference.clone(), frame });
                        }
                        Assembled::ServerFrame => shared.count(|stats| stats.server_frames += 1),
                        Assembled::NotOpened(why) => {
                            shared.count(|stats| stats.not_opened(why));
                            ask(track, &mut asked);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_carries_the_token_and_the_protocol() {
        let address = address("https://livekit.example/", "TOKEN").expect("an address");
        assert!(address.starts_with("wss://livekit.example/rtc?access_token=TOKEN&auto_subscribe=1&sdk=rust&version="));
        assert!(address.ends_with("&protocol=16&adaptive_stream=0"));
        assert!(super::address("ws://127.0.0.1:7880", "t").expect("an address").starts_with("ws://127.0.0.1:7880/rtc?"));
        assert!(matches!(super::address("ftp://x", "t"), Err(RoomError::Address)));
        let redacted = redact(&address);
        assert!(!redacted.contains("TOKEN"), "{redacted}");
        assert!(redacted.contains("auto_subscribe=1"));
    }

    #[test]
    fn a_remote_track_is_known_by_its_stream_and_track_ids() {
        assert_eq!(TrackRef::from_ids("PA_one|TR_two", "TR_two"), TrackRef { participant: "PA_one".into(), track: "TR_two".into() });
        // Firefox's way, which LiveKit's web client reads too: the stream's second half is the track.
        assert_eq!(TrackRef::from_ids("PA_one|TR_two", "{local id}"), TrackRef { participant: "PA_one".into(), track: "TR_two".into() });
        assert_eq!(TrackRef::from_ids("PA_one|stream", "TR_three"), TrackRef { participant: "PA_one".into(), track: "TR_three".into() });
        assert_eq!(TrackRef::from_ids("lonely", "TR_x"), TrackRef { participant: "lonely".into(), track: "TR_x".into() });
    }
}
