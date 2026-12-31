//! A LiveKit room as Meet's clients join it (docs/design/meet-native-spike.md, "LiveKit's signalling"): the
//! signalling WebSocket (`/rtc`, a publisher and a subscriber connection), Vox Nubis's engine for both connections,
//! one audio and one video track sent encrypted, and every frame received opened with the epoch's key.
//!
//! The signalling is written here on `livekit-protocol`'s messages, not with `livekit-signaling`, which asks LiveKit
//! Cloud for its regions and Proton's server for `rtc/validate` on its own: here the WebSocket is the one request.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use livekit_protocol as proto;
use prost::Message as _;
use proto::signal_request::Message as Request;
use proto::signal_response::Message as Response;
use rtc::rtp::packetizer::Depacketizer as _;
use talk_api::signaling::{Candidate, IceServer};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite;
use vox_call::codecs::VideoCodec;
use vox_call::controller::PeerKey;
use vox_call::engine::{LinkConfig, LinkEvent, LinkState, PeerLink};

use crate::frames::{self, FrameKey, Kind, Opened};

/// The epochs' frame keys: the one to send with, and every one received frames may use.
#[derive(Default)]
pub struct Keys {
    ring: RwLock<Vec<FrameKey>>,
    current: RwLock<Option<u8>>,
}

impl Keys {
    /// Puts an epoch's key in, and sends with it from now on.
    pub fn install(&self, key: FrameKey) {
        let index = key.index();
        if let (Ok(mut ring), Ok(mut current)) = (self.ring.write(), self.current.write()) {
            ring.retain(|known| known.index() != index);
            ring.push(key);
            *current = Some(index);
        }
    }
}

/// What the room did, for the report.
#[derive(Debug, Default)]
pub struct Stats {
    pub joined: bool,
    pub others_at_join: usize,
    pub publisher_connected: bool,
    pub subscriber_connected: bool,
    pub tracks_published: usize,
    pub audio_sent: usize,
    pub video_sent: usize,
    pub audio_opened: usize,
    pub video_opened: usize,
    pub failed_to_open: usize,
    pub other_key: usize,
    pub server_frames: usize,
    pub participants_seen: usize,
    pub left_cleanly: bool,
    pub notes: Vec<String>,
    /// Each signalling message and connection state, with its time since the socket opened.
    pub timeline: Vec<String>,
}

/// What the try sends.
pub struct Media {
    pub audio: Vec<Vec<u8>>,
    pub video: Vec<Vec<u8>>,
}

const PUBLISHER: &str = "publisher";
const SUBSCRIBER: &str = "subscriber";
/// Not Talk's `video` room type, so Vox's engine opens no Talk status channel on LiveKit's connections.
const ROOM_TYPE: &str = "livekit";
/// The track IDs Vox's engine gives its tracks (`vox-nubis-<kind>`), which LiveKit knows a track by (its `cid`).
const AUDIO_CID: &str = "vox-nubis-audio";
const VIDEO_CID: &str = "vox-nubis-video";

fn key(session: &str) -> PeerKey {
    PeerKey { session: session.to_owned(), room_type: ROOM_TYPE.to_owned() }
}

fn request(message: Request) -> tungstenite::Message {
    tungstenite::Message::Binary(proto::SignalRequest { message: Some(message) }.encode_to_vec().into())
}

/// The address the signalling dials: the token's URL, `/rtc`, and the token.
fn address(url: &str, token: &str) -> String {
    let base = url.trim_end_matches('/');
    format!("{base}/rtc?access_token={token}&auto_subscribe=1&sdk=rust&version=0.1.0&protocol=16&adaptive_stream=0")
}

/// Writes one session description to `MEET_TRY_SDP_DIR`, when set, for looking at a negotiation that failed.
fn keep_sdp(name: &str, sdp: &str) {
    if let Some(dir) = std::env::var_os("MEET_TRY_SDP_DIR") {
        let _ = std::fs::write(std::path::Path::new(&dir).join(name), sdp);
    }
}

fn candidate_json(candidate: &Candidate) -> String {
    serde_json::json!({ "candidate": candidate.candidate, "sdpMid": candidate.sdp_mid, "sdpMLineIndex": candidate.sdp_mline_index }).to_string()
}

/// One received video track's frame being put together.
#[derive(Default)]
struct Assembling {
    timestamp: Option<u32>,
    frame: Vec<u8>,
    broken: bool,
}

/// Joins the room at `url` with `token`, sends `media` for `seconds` once connected, opens what arrives, and
/// leaves. `stop` is asked each second: when it says so, the room is left at once.
pub async fn run(url: &str, token: &str, keys: Arc<Keys>, media: Media, seconds: u64, stop: impl Fn() -> Option<String>) -> Result<Stats, String> {
    let mut stats = Stats::default();
    let (mut socket, _) = tokio_tungstenite::connect_async(address(url, token)).await.map_err(|why| format!("LiveKit's signalling did not open: {}", crate::redact(&why.to_string())))?;

    let (events_tx, mut events) = mpsc::unbounded_channel::<LinkEvent>();
    let (media_tx, mut incoming) = mpsc::unbounded_channel::<LinkEvent>();
    let mut config = LinkConfig::default();
    let mut publisher: Option<PeerLink> = None;
    let mut subscriber: Option<PeerLink> = None;
    let mut published: HashMap<String, bool> = HashMap::new();
    let mut offered = false;
    let mut pending: HashMap<&'static str, Vec<Candidate>> = HashMap::new();
    let mut remote_set: HashMap<&'static str, bool> = HashMap::new();
    let mut sif_trailer: Vec<u8> = Vec::new();
    let mut assembling: HashMap<u32, Assembling> = HashMap::new();
    let mut ping = tokio::time::interval(Duration::from_secs(10));
    let mut audio_tick = tokio::time::interval(Duration::from_millis(20));
    let mut video_tick = tokio::time::interval(Duration::from_millis(1000 / 15));
    let mut second = tokio::time::interval(Duration::from_secs(1));
    let mut sending_since: Option<Instant> = None;
    let started = Instant::now();
    let (mut audio_at, mut video_at, mut counter) = (0usize, 0usize, 0u64);
    let mut prefix = [0u8; 4];
    getrandom::fill(&mut prefix).map_err(|why| why.to_string())?;

    let outcome: Result<(), String> = loop {
        tokio::select! {
            message = socket.next() => {
                let message = match message {
                    Some(Ok(message)) => message,
                    Some(Err(why)) => break Err(format!("LiveKit's signalling failed: {why}")),
                    None => break Err("LiveKit closed the signalling".to_owned()),
                };
                let tungstenite::Message::Binary(bytes) = message else { continue };
                let Ok(response) = proto::SignalResponse::decode(bytes.as_ref()) else { continue };
                if let Some(message) = &response.message {
                    let name = format!("{message:?}").split(['(', ' ']).next().unwrap_or("").to_owned();
                    let detail = match message {
                        Response::Join(join) => format!(" subscriber_primary={} fast_publish={} ice_servers={} protocol_server={}", join.subscriber_primary, join.fast_publish, join.ice_servers.len(), join.server_info.as_ref().map(|info| info.protocol).unwrap_or(0)),
                        Response::Trickle(trickle) => format!(" target={}", trickle.target),
                        Response::Leave(leave) => format!(" reason={} action={}", leave.reason, leave.action),
                        _ => String::new(),
                    };
                    if name != "PongResp" && name != "Pong" {
                        stats.timeline.push(format!("+{} ms <- {name}{detail}", started.elapsed().as_millis()));
                    }
                }
                match response.message {
                    Some(Response::Join(join)) => {
                        stats.joined = true;
                        stats.others_at_join = join.other_participants.len();
                        stats.participants_seen = join.other_participants.len();
                        sif_trailer = join.sif_trailer.clone();
                        if join.ping_interval > 0 {
                            ping = tokio::time::interval(Duration::from_secs(join.ping_interval as u64));
                        }
                        config.ice_servers = join.ice_servers.iter().map(|server| IceServer {
                            urls: server.urls.clone(),
                            username: (!server.username.is_empty()).then(|| server.username.clone()),
                            credential: (!server.credential.is_empty()).then(|| server.credential.clone()),
                        }).collect();
                        let link = PeerLink::new(key(PUBLISHER), &config, true, true, &[VideoCodec::Vp8], events_tx.clone(), media_tx.clone()).await.map_err(|why| why.to_string())?;
                        publisher = Some(link);
                        for (cid, name, kind, source) in [
                            (AUDIO_CID, "microphone", proto::TrackType::Audio, proto::TrackSource::Microphone),
                            (VIDEO_CID, "camera", proto::TrackType::Video, proto::TrackSource::Camera),
                        ] {
                            let add = proto::AddTrackRequest {
                                cid: cid.to_owned(),
                                name: name.to_owned(),
                                r#type: kind as i32,
                                source: source as i32,
                                width: if kind == proto::TrackType::Video { 640 } else { 0 },
                                height: if kind == proto::TrackType::Video { 360 } else { 0 },
                                disable_red: true,
                                encryption: proto::encryption::Type::Gcm as i32,
                                ..Default::default()
                            };
                            published.insert(cid.to_owned(), false);
                            let _ = socket.send(request(Request::AddTrack(add))).await;
                        }
                    }
                    Some(Response::TrackPublished(track)) => {
                        published.insert(track.cid.clone(), true);
                        stats.tracks_published += 1;
                        if !offered && published.values().all(|done| *done) && let Some(link) = &publisher {
                            let sdp = link.create_offer().await.map_err(|why| why.to_string())?;
                            keep_sdp("publisher-offer.sdp", &sdp);
                            let _ = socket.send(request(Request::Offer(proto::SessionDescription { r#type: "offer".into(), sdp, ..Default::default() }))).await;
                            offered = true;
                        }
                    }
                    Some(Response::Answer(answer)) => {
                        keep_sdp("publisher-answer.sdp", &answer.sdp);
                        if let Some(link) = &publisher {
                            link.apply_answer(&answer.sdp).await.map_err(|why| why.to_string())?;
                            remote_set.insert(PUBLISHER, true);
                            for candidate in pending.remove(PUBLISHER).unwrap_or_default() {
                                let _ = link.add_candidate(&candidate).await;
                            }
                        }
                    }
                    Some(Response::Offer(offer)) => {
                        if subscriber.is_none() {
                            subscriber = Some(PeerLink::new(key(SUBSCRIBER), &config, false, false, &[VideoCodec::Vp8], events_tx.clone(), media_tx.clone()).await.map_err(|why| why.to_string())?);
                        }
                        keep_sdp("subscriber-offer.sdp", &offer.sdp);
                        if let Some(link) = &subscriber {
                            // LiveKit's server (ICE-lite) offers `actpass` and completes DTLS only as its server, with
                            // the client answering `active` as browsers do; webrtc-rs answers `passive`, and the
                            // subscriber then never connects (LiveKit leaves the client, ConnectionTimeout). Read as
                            // `passive`, the offer makes the engine the DTLS client.
                            let offered = offer.sdp.replace("a=setup:actpass", "a=setup:passive");
                            let sdp = link.accept_offer(&offered).await.map_err(|why| why.to_string())?;
                            keep_sdp("subscriber-answer.sdp", &sdp);
                            let _ = socket.send(request(Request::Answer(proto::SessionDescription { r#type: "answer".into(), sdp, id: offer.id, ..Default::default() }))).await;
                            remote_set.insert(SUBSCRIBER, true);
                            for candidate in pending.remove(SUBSCRIBER).unwrap_or_default() {
                                let _ = link.add_candidate(&candidate).await;
                            }
                        }
                    }
                    Some(Response::Trickle(trickle)) => {
                        let Ok(candidate) = serde_json::from_str::<Candidate>(&trickle.candidate_init) else { continue };
                        let (target, link) = if trickle.target == proto::SignalTarget::Subscriber as i32 { (SUBSCRIBER, &subscriber) } else { (PUBLISHER, &publisher) };
                        match link {
                            Some(link) if remote_set.get(target).copied().unwrap_or(false) => { let _ = link.add_candidate(&candidate).await; }
                            _ => pending.entry(target).or_default().push(candidate),
                        }
                    }
                    Some(Response::Update(update)) => {
                        stats.participants_seen = stats.participants_seen.max(update.participants.len());
                    }
                    Some(Response::Leave(leave)) => {
                        break Err(format!("LiveKit asked the client to leave (reason {})", leave.reason));
                    }
                    _ => {}
                }
            }
            Some(event) = events.recv() => match event {
                LinkEvent::Candidate { key, candidate, .. } => {
                    let target = if key.session == SUBSCRIBER { proto::SignalTarget::Subscriber } else { proto::SignalTarget::Publisher };
                    let trickle = proto::TrickleRequest { candidate_init: candidate_json(&candidate), target: target as i32, r#final: false };
                    let _ = socket.send(request(Request::Trickle(trickle))).await;
                }
                LinkEvent::State { key, state, .. } => {
                    stats.timeline.push(format!("+{} ms {} {:?}", started.elapsed().as_millis(), key.session, state));
                    let connected = matches!(state, LinkState::Connected);
                    if key.session == PUBLISHER {
                        stats.publisher_connected |= connected;
                        if connected && sending_since.is_none() { sending_since = Some(Instant::now()); }
                    } else {
                        stats.subscriber_connected |= connected;
                        if connected && let Some(link) = &subscriber { link.request_keyframe().await; }
                    }
                    if matches!(state, LinkState::Failed) {
                        stats.notes.push(format!("the {} connection failed", key.session));
                    }
                }
                _ => {}
            },
            Some(event) = incoming.recv() => {
                let keys = keys.ring.read().map_err(|_| "the keys are poisoned".to_owned())?;
                match event {
                    LinkEvent::Audio { payload, .. } => count(&mut stats, frames::open(&keys, Kind::Audio, &payload, &sif_trailer), true),
                    LinkEvent::Video { packet, codec, .. } => {
                        if codec != Some(VideoCodec::Vp8) { continue; }
                        let track = assembling.entry(packet.header.ssrc).or_default();
                        if track.timestamp != Some(packet.header.timestamp) {
                            *track = Assembling { timestamp: Some(packet.header.timestamp), ..Default::default() };
                        }
                        let mut depacketizer = rtc::rtp::codec::vp8::Vp8Packet::default();
                        match depacketizer.depacketize(&packet.payload) {
                            Ok(part) => track.frame.extend_from_slice(&part),
                            Err(_) => track.broken = true,
                        }
                        if packet.header.marker {
                            let frame = std::mem::take(&mut track.frame);
                            if !std::mem::take(&mut track.broken) && !frame.is_empty() {
                                count(&mut stats, frames::open(&keys, Kind::Vp8, &frame, &sif_trailer), false);
                            }
                            track.timestamp = None;
                        }
                    }
                    _ => {}
                }
            }
            _ = audio_tick.tick(), if sending_since.is_some() && !media.audio.is_empty() => {
                let Some(sealed) = seal(&keys, Kind::Audio, &media.audio[audio_at % media.audio.len()], prefix, &mut counter)? else { continue };
                audio_at += 1;
                if let Some(link) = &publisher && link.send_audio(&sealed).await.is_ok() { stats.audio_sent += 1; }
            }
            _ = video_tick.tick(), if sending_since.is_some() && !media.video.is_empty() => {
                let Some(sealed) = seal(&keys, Kind::Vp8, &media.video[video_at % media.video.len()], prefix, &mut counter)? else { continue };
                video_at += 1;
                if let Some(link) = &publisher && link.send_video(VideoCodec::Vp8, &sealed).await.map(|sent| sent > 0).unwrap_or(false) { stats.video_sent += 1; }
            }
            _ = ping.tick() => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as i64).unwrap_or(0);
                let _ = socket.send(request(Request::PingReq(proto::Ping { timestamp: now, rtt: 0 }))).await;
            }
            _ = second.tick() => {
                if let Some(why) = stop() { break Err(format!("stopped: {why}")); }
                if let Some(since) = sending_since && since.elapsed() >= Duration::from_secs(seconds) { break Ok(()); }
                if sending_since.is_none() && started.elapsed() >= Duration::from_secs(45) { break Err("the publisher never connected in 45 s".to_owned()); }
            }
        }
    };

    // Leaving, whatever happened: LiveKit's leave, then both connections and the socket closed.
    let leave = proto::LeaveRequest { can_reconnect: false, reason: proto::DisconnectReason::ClientInitiated as i32, ..Default::default() };
    stats.left_cleanly = socket.send(request(Request::Leave(leave))).await.is_ok();
    for link in [publisher, subscriber].into_iter().flatten() {
        link.close().await;
    }
    let _ = socket.close(None).await;
    if let Err(why) = outcome {
        stats.notes.push(why);
    }
    Ok(stats)
}

/// Seals one frame with the current key and a fresh IV (a random prefix and a counter); none before a key is in.
fn seal(keys: &Keys, kind: Kind, frame: &[u8], prefix: [u8; 4], counter: &mut u64) -> Result<Option<Bytes>, String> {
    let current = keys.current.read().map_err(|_| "the keys are poisoned".to_owned())?;
    let ring = keys.ring.read().map_err(|_| "the keys are poisoned".to_owned())?;
    let Some(key) = current.and_then(|index| ring.iter().find(|key| key.index() == index)) else { return Ok(None) };
    *counter += 1;
    let mut iv = [0u8; 12];
    iv[..4].copy_from_slice(&prefix);
    iv[4..].copy_from_slice(&counter.to_be_bytes());
    key.seal(kind, frame, iv).map(|sealed| Some(Bytes::from(sealed)))
}

fn count(stats: &mut Stats, opened: Result<Opened, String>, audio: bool) {
    match opened {
        Ok(Opened::Frame(_)) if audio => stats.audio_opened += 1,
        Ok(Opened::Frame(_)) => stats.video_opened += 1,
        Ok(Opened::OtherKey(_)) => stats.other_key += 1,
        Ok(Opened::ServerFrame) => stats.server_frames += 1,
        Err(_) => stats.failed_to_open += 1,
    }
}
