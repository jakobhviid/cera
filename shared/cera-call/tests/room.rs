//! A LiveKit room against a fake LiveKit on loopback: its signalling over a WebSocket, and the engine's own links
//! standing in for the media server's two connections (no Proton, no network beyond this machine).
//!
//! What it holds: one WebSocket and nothing else; the subscriber's ICE-lite offer answered as the DTLS client; this client's
//! tracks announced, published and sent sealed; every remote track carried by the one subscriber connection, told by
//! its participant and track IDs, its frames opened; data packets both ways; a key change with no frame failing to
//! open; a server-injected frame dropped; muting told; leaving told.

#![cfg(feature = "engine")]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use cera_call::assemble::{Assembled, Assembler};
use cera_call::audio::{CapturePipeline, Passthrough, Tone};
use cera_call::codecs::VideoCodec;
use cera_call::engine::{Candidate, DataChannelSpec, LinkConfig, LinkEvent, LinkState, PeerKey, PeerLink, TrackNames};
use cera_call::frames::{FrameKey, Ivs, Kind, KeyRing, Opened};
use cera_call::{DataOut, OutgoingVideo, Room, RoomEvent, RoomOptions, Source, TrackRef};
use futures_util::{SinkExt as _, StreamExt as _};
use livekit_protocol as proto;
use prost::Message as _;
use proto::signal_request::Message as Request;
use proto::signal_response::Message as Response;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite;

const EPOCH_1: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
const EPOCH_2: &str = "BAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
const SIF: &[u8] = b"LKSIF";

/// A synthetic VP8 frame: a keyframe's tag first, then bytes that say which frame it is; three packets' worth.
fn vp8_frame(index: u32) -> Vec<u8> {
    let tag = if index.is_multiple_of(30) { 0x10 } else { 0x11 };
    let mark = index.to_be_bytes();
    std::iter::once(tag).chain((0..2600).map(|at| mark[at % 4] ^ (at as u8))).collect()
}

fn frame_index(frame: &[u8]) -> Option<u32> {
    let index = u32::from_be_bytes([*frame.get(1)?, frame.get(2)? ^ 1, frame.get(3)? ^ 2, frame.get(4)? ^ 3]);
    (vp8_frame(index) == frame).then_some(index)
}

fn response(message: Response) -> tungstenite::Message {
    tungstenite::Message::Binary(proto::SignalResponse { message: Some(message) }.encode_to_vec().into())
}

fn participant(sid: &str, identity: &str) -> proto::ParticipantInfo {
    proto::ParticipantInfo { sid: sid.into(), identity: identity.into(), name: identity.into(), ..Default::default() }
}

/// What the test asks of the fake while it runs.
enum Control {
    /// Seal with epoch 2's key from now on.
    Rotate,
    /// Ask for the camera's backup codec and move every subscriber to it, as LiveKit does for a subscriber that cannot
    /// take the primary (`SubscribedQualityUpdate`).
    AskBackup,
    /// Send a data packet to the client.
    Data(Vec<u8>),
}

/// What the fake saw.
#[derive(Debug, Default)]
struct Seen {
    connections: usize,
    path: String,
    requests: Vec<String>,
    subscriber_answer: String,
    audio_opened: usize,
    video_opened: Vec<u32>,
    /// The screen share's frames opened, and how many times its track began and ended on the publisher.
    screen_opened: Vec<u32>,
    screen_begun: usize,
    screen_ended: usize,
    /// The camera's backup lane's frames opened, and the codec each of the camera's own frames came in.
    backup_opened: Vec<u32>,
    camera_codecs: Vec<VideoCodec>,
    /// The camera's announcement, and the backup's.
    camera_add: Option<proto::AddTrackRequest>,
    backup_add: Option<proto::AddTrackRequest>,
    offers: usize,
    not_opened: usize,
    data: Vec<proto::DataPacket>,
    mutes: Vec<(String, bool)>,
    left: bool,
}

fn json(candidate: &Candidate) -> String {
    serde_json::json!({ "candidate": candidate.candidate, "sdpMid": candidate.sdp_mid, "sdpMLineIndex": candidate.sdp_mline_index }).to_string()
}

/// The fake: one WebSocket, the Join, the client's publisher answered, a subscriber offered carrying one remote
/// participant's microphone and camera, media both ways sealed, until the client leaves.
#[allow(clippy::result_large_err)]
async fn fake_livekit(listener: tokio::net::TcpListener, mut control: mpsc::UnboundedReceiver<Control>, seen: Arc<Mutex<Seen>>) {
    let (stream, _) = listener.accept().await.expect("a connection");
    let path = Arc::new(Mutex::new(String::new()));
    let kept = path.clone();
    let mut socket = tokio_tungstenite::accept_hdr_async(stream, move |request: &tungstenite::handshake::server::Request, answer| {
        *kept.lock().unwrap() = request.uri().to_string();
        Ok(answer)
    })
    .await
    .expect("a WebSocket");
    {
        let mut seen = seen.lock().unwrap();
        seen.connections += 1;
        seen.path = path.lock().unwrap().clone();
    }
    let keys = KeyRing::new();
    keys.install(FrameKey::derive(EPOCH_1, 1).unwrap());
    let mut ivs = Ivs::new();

    let join = proto::JoinResponse {
        room: Some(proto::Room { name: "fake room".into(), ..Default::default() }),
        participant: Some(participant("PA_me", "me")),
        other_participants: vec![participant("PA_web", "web")],
        subscriber_primary: true,
        ping_interval: 1,
        ping_timeout: 15,
        sif_trailer: SIF.to_vec(),
        ..Default::default()
    };
    socket.send(response(Response::Join(join))).await.unwrap();

    let (events_tx, mut events) = mpsc::unbounded_channel();
    let (media_tx, mut media) = mpsc::unbounded_channel();
    // The subscriber connection, offered by the fake: the remote participant's two tracks, and a reliable channel.
    let subscriber_config = LinkConfig {
        data_channels: vec![DataChannelSpec { label: "_reliable".into(), ordered: true, max_retransmits: None }],
        track_names: TrackNames { stream: Some("PA_web|stream".into()), audio: Some("TR_webmic".into()), video: Some("TR_webcam".into()) },
        ..Default::default()
    };
    let subscriber = PeerLink::new(PeerKey::new("subscriber", "fake"), &subscriber_config, true, true, &[VideoCodec::Vp8], events_tx.clone(), media_tx.clone()).await.unwrap();
    // Marked ICE-lite, as LiveKit's media server marks its offers: webrtc-rs's own choice would then answer as the
    // DTLS server, which LiveKit's never connects to.
    let offer = subscriber.create_offer().await.unwrap().replacen("t=0 0\r\n", "t=0 0\r\na=ice-lite\r\n", 1);
    assert!(offer.contains("a=ice-lite"));
    socket.send(response(Response::Offer(proto::SessionDescription { r#type: "offer".into(), sdp: offer, id: 1, ..Default::default() }))).await.unwrap();
    // The publisher connection, answered by the fake.
    let publisher_config = LinkConfig {
        data_channels: vec![
            DataChannelSpec { label: "_reliable".into(), ordered: true, max_retransmits: None },
            DataChannelSpec { label: "_lossy".into(), ordered: false, max_retransmits: Some(0) },
        ],
        no_receivers: true,
        ..Default::default()
    };
    let publisher = PeerLink::new(PeerKey::new("publisher", "fake"), &publisher_config, false, false, &[VideoCodec::Vp8, VideoCodec::Vp9], events_tx.clone(), media_tx.clone()).await.unwrap();
    let mut remote_set: HashMap<&str, bool> = HashMap::new();
    let mut pending: HashMap<&str, Vec<Candidate>> = HashMap::new();
    let mut subscriber_connected = false;
    let mut assemblers: HashMap<u64, Assembler> = HashMap::new();
    let mut screens: Vec<u64> = Vec::new();
    let mut backups: Vec<u64> = Vec::new();
    let mut capture = CapturePipeline::new(Box::new(Passthrough)).unwrap();
    let mut tone = Tone::new(330.0, 0.4);
    let mut audio_tick = tokio::time::interval(Duration::from_millis(10));
    let mut video_tick = tokio::time::interval(Duration::from_millis(66));
    let mut video_index = 0u32;
    let deadline = tokio::time::sleep(Duration::from_secs(60));
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            message = socket.next() => {
                let Some(Ok(tungstenite::Message::Binary(bytes))) = message else { break };
                let Ok(request) = proto::SignalRequest::decode(bytes.as_ref()) else { continue };
                let Some(message) = request.message else { continue };
                let name = format!("{message:?}").split(['(', ' ']).next().unwrap_or("").to_owned();
                if name != "PingReq" {
                    seen.lock().unwrap().requests.push(name);
                }
                match message {
                    Request::AddTrack(add) => {
                        if add.cid == "cera-camera" {
                            seen.lock().unwrap().camera_add = Some(add.clone());
                        }
                        if !add.sid.is_empty() {
                            // An additional codec for a published track: LiveKit answers with the track as it is.
                            seen.lock().unwrap().backup_add = Some(add.clone());
                            let track = proto::TrackInfo { sid: add.sid.clone(), r#type: add.r#type, source: add.source, ..Default::default() };
                            socket.send(response(Response::TrackPublished(proto::TrackPublishedResponse { cid: add.cid, track: Some(track) }))).await.unwrap();
                            continue;
                        }
                        let sid = if add.cid.contains("microphone") { "TR_mic" } else if add.cid.contains("screen") { "TR_screen" } else { "TR_cam" };
                        let track = proto::TrackInfo { sid: sid.into(), name: add.name, r#type: add.r#type, source: add.source, encryption: add.encryption, ..Default::default() };
                        socket.send(response(Response::TrackPublished(proto::TrackPublishedResponse { cid: add.cid, track: Some(track) }))).await.unwrap();
                    }
                    Request::Offer(offer) => {
                        seen.lock().unwrap().offers += 1;
                        let answer = publisher.accept_offer(&offer.sdp).await.unwrap();
                        socket.send(response(Response::Answer(proto::SessionDescription { r#type: "answer".into(), sdp: answer, ..Default::default() }))).await.unwrap();
                        remote_set.insert("publisher", true);
                        for candidate in pending.remove("publisher").unwrap_or_default() {
                            publisher.add_candidate(&candidate).await.unwrap();
                        }
                    }
                    Request::Answer(answer) => {
                        seen.lock().unwrap().subscriber_answer = answer.sdp.clone();
                        subscriber.apply_answer(&answer.sdp).await.unwrap();
                        remote_set.insert("subscriber", true);
                        for candidate in pending.remove("subscriber").unwrap_or_default() {
                            subscriber.add_candidate(&candidate).await.unwrap();
                        }
                    }
                    Request::Trickle(trickle) => {
                        let candidate: Candidate = serde_json::from_str(&trickle.candidate_init).unwrap();
                        let (target, link) = if trickle.target == proto::SignalTarget::Subscriber as i32 { ("subscriber", &subscriber) } else { ("publisher", &publisher) };
                        if remote_set.get(target).copied().unwrap_or(false) {
                            link.add_candidate(&candidate).await.unwrap();
                        } else {
                            pending.entry(target).or_default().push(candidate);
                        }
                    }
                    Request::PingReq(ping) => {
                        socket.send(response(Response::PongResp(proto::Pong { last_ping_timestamp: ping.timestamp, timestamp: 0 }))).await.unwrap();
                    }
                    Request::Mute(mute) => seen.lock().unwrap().mutes.push((mute.sid, mute.muted)),
                    Request::Leave(_) => {
                        seen.lock().unwrap().left = true;
                        break;
                    }
                    _ => {}
                }
            }
            Some(event) = events.recv() => match event {
                LinkEvent::Candidate { key, candidate, .. } => {
                    let target = if key.session == "subscriber" { proto::SignalTarget::Subscriber } else { proto::SignalTarget::Publisher };
                    let trickle = proto::TrickleRequest { candidate_init: json(&candidate), target: target as i32, r#final: false };
                    socket.send(response(Response::Trickle(trickle))).await.unwrap();
                }
                LinkEvent::State { key, state: LinkState::Connected, .. } if key.session == "subscriber" => subscriber_connected = true,
                LinkEvent::Data { data, .. } => {
                    if let Ok(packet) = proto::DataPacket::decode(data.as_ref()) {
                        seen.lock().unwrap().data.push(packet);
                    }
                }
                _ => {}
            },
            Some(event) = media.recv() => match event {
                LinkEvent::Audio { payload, .. } => {
                    let mut seen = seen.lock().unwrap();
                    match keys.open(Kind::Audio, &payload, b"") {
                        Ok(Opened::Frame(_)) => seen.audio_opened += 1,
                        _ => seen.not_opened += 1,
                    }
                }
                LinkEvent::Track { track, track_id, .. } => {
                    if track_id == "cera-screen" {
                        screens.push(track);
                        seen.lock().unwrap().screen_begun += 1;
                    }
                    if track_id == "cera-camera-backup" {
                        backups.push(track);
                    }
                }
                LinkEvent::TrackEnded { track, .. } => {
                    if screens.contains(&track) {
                        seen.lock().unwrap().screen_ended += 1;
                    }
                }
                LinkEvent::Video { track, packet, codec, .. } => {
                    let codec = codec.unwrap_or(VideoCodec::Vp8);
                    let assembler = assemblers.entry(track).or_insert_with(|| Assembler::new(codec).unwrap());
                    for assembled in assembler.push(*packet, &keys, b"") {
                        let mut seen = seen.lock().unwrap();
                        match assembled {
                            Assembled::Frame(frame) => match frame_index(&frame.data) {
                                Some(index) if screens.contains(&track) => seen.screen_opened.push(index),
                                Some(index) if backups.contains(&track) => seen.backup_opened.push(index),
                                Some(index) => {
                                    seen.camera_codecs.push(frame.codec);
                                    seen.video_opened.push(index)
                                }
                                None => seen.not_opened += 1,
                            },
                            _ => seen.not_opened += 1,
                        }
                    }
                }
                _ => {}
            },
            Some(control) = control.recv() => match control {
                Control::Rotate => keys.install(FrameKey::derive(EPOCH_2, 2).unwrap()),
                Control::AskBackup => {
                    let quality = |enabled: bool| vec![proto::SubscribedQuality { quality: proto::VideoQuality::High as i32, enabled }];
                    let update = proto::SubscribedQualityUpdate {
                        track_sid: "TR_cam".into(),
                        subscribed_codecs: vec![
                            proto::SubscribedCodec { codec: "vp9".into(), qualities: quality(false) },
                            proto::SubscribedCodec { codec: "vp8".into(), qualities: quality(true) },
                        ],
                        ..Default::default()
                    };
                    socket.send(response(Response::SubscribedQualityUpdate(update))).await.unwrap();
                }
                Control::Data(payload) => {
                    let user = proto::UserPacket { payload, topic: Some("chat".into()), ..Default::default() };
                    let packet = proto::DataPacket { participant_identity: "web".into(), participant_sid: "PA_web".into(), value: Some(proto::data_packet::Value::User(user)), ..Default::default() };
                    subscriber.send_data("_reliable", Bytes::from(packet.encode_to_vec()), false).await;
                }
            },
            _ = audio_tick.tick(), if subscriber_connected => {
                if let Some(encoded) = capture.push(&tone.next_frame()).unwrap() {
                    if let Some(sealed) = keys.seal(Kind::Audio, &encoded.packet, &mut ivs) {
                        subscriber.send_audio(&sealed).await.unwrap();
                    }
                }
            }
            _ = video_tick.tick(), if subscriber_connected => {
                let frame = vp8_frame(video_index);
                video_index += 1;
                if let Some(sealed) = keys.seal(Kind::Vp8, &frame, &mut ivs) {
                    subscriber.send_video(VideoCodec::Vp8, &sealed).await.unwrap();
                }
                if video_index == 5 {
                    // A frame the media server injects: the client drops it unopened.
                    let mut injected = vec![0x11, 1, 2, 3];
                    injected.extend_from_slice(SIF);
                    subscriber.send_video(VideoCodec::Vp8, &injected).await.unwrap();
                }
            }
            _ = &mut deadline => break,
        }
    }
    subscriber.close().await;
    publisher.close().await;
}

#[tokio::test]
async fn a_room_joins_publishes_receives_and_leaves() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (control, control_rx) = mpsc::unbounded_channel();
    let fake = tokio::spawn(fake_livekit(listener, control_rx, seen.clone()));

    let (room, mut events) = Room::connect(&url, "the-token", RoomOptions::default()).await.expect("connected");
    let mut capture = CapturePipeline::new(Box::new(Passthrough)).unwrap();
    let mut tone = Tone::new(440.0, 0.5);
    let mut ticker = tokio::time::interval(Duration::from_millis(10));
    let (mut joined, mut published, mut publisher_connected, mut subscriber_connected) = (None, Vec::new(), false, false);
    let mut started = Vec::new();
    let (mut audio_in, mut video_in, mut data_in) = (Vec::new(), Vec::new(), Vec::new());
    let (mut sent_video, mut tick) = (0u32, 0u32);
    let (mut rotated_at, mut asked_data, mut muted) = (None::<u32>, false, false);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
    let mut left = None;

    while tokio::time::Instant::now() < deadline && left.is_none() {
        tokio::select! {
            Some(event) = events.recv() => match event {
                RoomEvent::Joined { room: name, me, others } => {
                    room.set_group_key(EPOCH_1.to_owned(), 1).await.unwrap();
                    joined = Some((name, me.identity, others.into_iter().map(|other| other.identity).collect::<Vec<_>>()));
                }
                RoomEvent::Published { source, sid } => published.push((source, sid)),
                RoomEvent::Connection { subscriber, state: LinkState::Connected } => {
                    if subscriber { subscriber_connected = true } else { publisher_connected = true }
                }
                RoomEvent::TrackStarted { track, audio } => started.push((track, audio)),
                RoomEvent::Audio { track, payload, .. } => audio_in.push((track, payload)),
                RoomEvent::Video { track, frame } => video_in.push((track, frame)),
                RoomEvent::Data(data) => data_in.push(data),
                RoomEvent::Left { reason, .. } => left = Some(reason),
                _ => {}
            },
            _ = ticker.tick() => {
                tick += 1;
                if publisher_connected {
                    if let Some(encoded) = capture.push(&tone.next_frame()).unwrap() {
                        room.send_audio(&encoded.packet).await;
                    }
                    if tick % 7 == 0 {
                        let frame = vp8_frame(sent_video);
                        if room.send_video(OutgoingVideo { data: &frame, keyframe: frame[0] & 1 == 0, size: Some((640, 360)), codec: VideoCodec::Vp8 }).await {
                            sent_video += 1;
                        }
                    }
                }
                if subscriber_connected && !asked_data && video_in.len() >= 5 {
                    asked_data = true;
                    room.send_data(DataOut { payload: b"hello from Cera".to_vec(), topic: Some("chat".into()), reliable: true, destination_identities: vec![] });
                    control.send(Control::Data(b"hello from the web".to_vec())).unwrap();
                }
                // A key change: the fake moves first, Cera's side a moment later, as two members of a group
                // processing the same commit do.
                if rotated_at.is_none() && video_in.len() >= 20 && sent_video >= 20 {
                    control.send(Control::Rotate).unwrap();
                    rotated_at = Some(tick);
                }
                if rotated_at.is_some_and(|at| tick == at + 15) {
                    room.set_group_key(EPOCH_2.to_owned(), 2).await.unwrap();
                }
                // Leaving waits for what the checks below count, on both sides, as well as for the ticks: under load
                // the ticker fires its missed ticks at once, so 150 of them can pass in far less than a second and a
                // half, and what was sent can still be on its way to the fake.
                let opened = {
                    let seen = seen.lock().unwrap();
                    seen.audio_opened >= 100 && seen.video_opened.len() >= 25
                };
                let enough = video_in.len() >= 45 && audio_in.len() >= 120 && sent_video >= 40 && opened;
                if rotated_at.is_some_and(|at| tick > at + 150) && enough && !muted {
                    muted = true;
                    room.set_muted(Source::Microphone, true);
                }
                if muted && rotated_at.is_some_and(|at| tick > at + 170) {
                    room.leave();
                }
            }
        }
    }
    room.ended().await;
    let stats = room.stats();
    let _ = tokio::time::timeout(Duration::from_secs(10), fake).await;
    let seen = seen.lock().unwrap();

    assert_eq!(left.as_deref(), Some("left"), "the room ended by leaving");
    assert_eq!(joined, Some(("fake room".to_owned(), "me".to_owned(), vec!["web".to_owned()])));
    assert_eq!(seen.connections, 1);
    assert!(seen.path.starts_with("/rtc?access_token=the-token&auto_subscribe=1"), "{}", seen.path);
    assert_eq!(stats.websockets, 1, "one WebSocket, and nothing else asked");
    assert!(seen.subscriber_answer.contains("a=setup:active"), "the subscriber answered as the DTLS client");
    assert_eq!(seen.requests.iter().filter(|name| *name == "AddTrack").count(), 2);
    published.sort_by_key(|(_, sid)| sid.clone());
    assert_eq!(published, vec![(Source::Camera, "TR_cam".to_owned()), (Source::Microphone, "TR_mic".to_owned())]);

    // The remote tracks, on the one subscriber connection, told by their participant and their own IDs.
    let mic = TrackRef { participant: "PA_web".into(), track: "TR_webmic".into() };
    let cam = TrackRef { participant: "PA_web".into(), track: "TR_webcam".into() };
    assert!(started.contains(&(mic.clone(), true)) && started.contains(&(cam.clone(), false)), "{started:?}");
    assert!(audio_in.len() >= 100 && audio_in.iter().all(|(track, _)| *track == mic), "{} audio packets", audio_in.len());
    assert!(video_in.len() >= 40, "{} video frames", video_in.len());
    for (track, frame) in &video_in {
        assert_eq!(*track, cam);
        assert!(frame_index(&frame.data).is_some(), "a frame came back as it was sent");
    }
    assert_eq!(stats.server_frames, 1, "the injected frame was dropped");
    assert_eq!(stats.failed, 0, "no frame failed to open, across the key change: {stats:?}");
    assert_eq!(stats.malformed, 0);

    // This client's media, opened by the fake under both epochs' keys.
    assert!(seen.audio_opened >= 100, "{seen:?}");
    assert!(seen.video_opened.len() >= 25, "{} of {sent_video} frames", seen.video_opened.len());
    assert!(seen.video_opened.windows(2).all(|pair| pair[0] < pair[1]), "in order");
    assert_eq!(seen.not_opened, 0, "every frame the fake got opened: {seen:?}");

    // Data both ways.
    assert_eq!(data_in.len(), 1);
    assert_eq!((data_in[0].from_identity.as_str(), data_in[0].topic.as_deref(), data_in[0].payload.as_slice()), ("web", Some("chat"), &b"hello from the web"[..]));
    let packet = seen.data.first().expect("the client's data packet");
    match &packet.value {
        Some(proto::data_packet::Value::User(user)) => {
            assert_eq!(user.payload, b"hello from Cera");
            assert_eq!(user.topic.as_deref(), Some("chat"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(packet.participant_identity, "me");

    assert_eq!(seen.mutes, vec![("TR_mic".to_owned(), true)]);
    assert!(seen.left, "LiveKit was told");
}

/// A room that LiveKit ends: the room tells why and stops, and sends nothing more.
#[tokio::test]
async fn a_room_livekit_ends_says_so() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let join = proto::JoinResponse { participant: Some(participant("PA_me", "me")), subscriber_primary: true, ..Default::default() };
        socket.send(response(Response::Join(join))).await.unwrap();
        let leave = proto::LeaveRequest { reason: proto::DisconnectReason::RoomDeleted as i32, can_reconnect: false, ..Default::default() };
        socket.send(response(Response::Leave(leave))).await.unwrap();
        let mut after = 0;
        while let Ok(Some(Ok(message))) = tokio::time::timeout(Duration::from_secs(3), socket.next()).await {
            if let tungstenite::Message::Binary(bytes) = message {
                if let Ok(proto::SignalRequest { message: Some(message) }) = proto::SignalRequest::decode(bytes.as_ref()) {
                    if !matches!(message, Request::AddTrack(_) | Request::PingReq(_)) {
                        after += 1;
                    }
                }
            }
        }
        after
    });
    let options = RoomOptions { publish_video: false, ..Default::default() };
    let (room, mut events) = Room::connect(&url, "t", options).await.expect("connected");
    let mut reason = None;
    while let Ok(Some(event)) = tokio::time::timeout(Duration::from_secs(10), events.recv()).await {
        if let RoomEvent::Left { reason: why, can_reconnect } = event {
            assert!(!can_reconnect);
            reason = Some(why);
            break;
        }
    }
    room.ended().await;
    assert_eq!(reason.as_deref(), Some("LiveKit ended the session (ROOM_DELETED)"));
    assert!(!room.send_audio(&[1, 2, 3]).await, "nothing goes after the end");
    assert_eq!(server.await.unwrap(), 0, "no leave or anything else sent back to a server that ended it");
}

/// A screen share: a second video track on the publisher, asked of LiveKit, offered to it and sent sealed beside the
/// camera's, then taken down and offered again without it; what the fake opens of each track is told apart.
#[tokio::test]
async fn a_room_shares_a_screen_as_a_second_track_and_stops() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (_control, control_rx) = mpsc::unbounded_channel();
    let fake = tokio::spawn(fake_livekit(listener, control_rx, seen.clone()));

    let (room, mut events) = Room::connect(&url, "the-token", RoomOptions::default()).await.expect("connected");
    let mut ticker = tokio::time::interval(Duration::from_millis(33));
    let (mut publisher_connected, mut published) = (false, Vec::new());
    let (mut sent_camera, mut sent_screen, mut tick) = (0u32, 0u32, 0u32);
    let (mut started_at, mut stopped_at) = (None::<u32>, None::<u32>);
    // The screen shared a second time, after the first stop: the track goes up again.
    let (mut again_at, mut again_sent) = (None::<u32>, 0u32);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
    let mut left = None;
    while tokio::time::Instant::now() < deadline && left.is_none() {
        tokio::select! {
            Some(event) = events.recv() => match event {
                RoomEvent::Joined { .. } => room.set_group_key(EPOCH_1.to_owned(), 1).await.unwrap(),
                RoomEvent::Published { source, sid } => published.push((source, sid)),
                RoomEvent::Connection { subscriber: false, state: LinkState::Connected } => publisher_connected = true,
                RoomEvent::Left { reason, .. } => left = Some(reason),
                _ => {}
            },
            _ = ticker.tick() => {
                tick += 1;
                if !publisher_connected {
                    continue;
                }
                let frame = vp8_frame(sent_camera);
                if tick % 2 == 0 && room.send_video(OutgoingVideo { data: &frame, keyframe: frame[0] & 1 == 0, size: Some((640, 360)), codec: VideoCodec::Vp8 }).await {
                    sent_camera += 1;
                }
                if started_at.is_none() && sent_camera >= 5 {
                    assert!(room.start_screen((1280, 720)));
                    started_at = Some(tick);
                }
                if started_at.is_some() && stopped_at.is_none() {
                    let frame = vp8_frame(1000 + sent_screen);
                    if room.send_screen(OutgoingVideo { data: &frame, keyframe: frame[0] & 1 == 0, size: Some((1280, 720)), codec: VideoCodec::Vp8 }).await {
                        sent_screen += 1;
                    }
                    let opened = seen.lock().unwrap().screen_opened.len();
                    if opened >= 15 {
                        room.stop_screen();
                        stopped_at = Some(tick);
                    }
                }
                // After the stop the camera goes on, and the screen is shared again.
                if again_at.is_none() && stopped_at.is_some_and(|at| tick > at + 30) && seen.lock().unwrap().offers >= 3 {
                    assert!(room.start_screen((1280, 720)));
                    again_at = Some(tick);
                }
                if let Some(at) = again_at {
                    let frame = vp8_frame(2000 + again_sent);
                    if room.send_screen(OutgoingVideo { data: &frame, keyframe: frame[0] & 1 == 0, size: Some((1280, 720)), codec: VideoCodec::Vp8 }).await {
                        again_sent += 1;
                    }
                    // Its frames are not counted: the far side here is the engine's own link, which reuses the first
                    // share's transceiver and, under load, does not always route the new stream; a second share is
                    // checked against LiveKit itself (docs/design/meet-native-spike.md, "MN6").
                    if tick > at + 60 && seen.lock().unwrap().offers >= 4 {
                        room.leave();
                    }
                }
            }
        }
    }
    room.ended().await;
    let _ = tokio::time::timeout(Duration::from_secs(10), fake).await;
    let seen = seen.lock().unwrap();
    assert_eq!(left.as_deref(), Some("left"), "{seen:?} started {started_at:?} stopped {stopped_at:?} again {again_at:?} sent {sent_camera}/{sent_screen}/{again_sent} tick {tick}");
    assert_eq!(seen.requests.iter().filter(|name| *name == "AddTrack").count(), 4, "the microphone, the camera and the screen twice: {:?}", seen.requests);
    assert!(published.contains(&(Source::ScreenShare, "TR_screen".to_owned())), "{published:?}");
    assert_eq!(seen.offers, 4, "the first offer, with the screen, without it, and with it again");
    // The second share reuses the first's transceiver (as a browser's does), so the far side may see one track begin.
    assert!(seen.screen_begun >= 1, "the screen's track reached the publisher");
    assert!(seen.screen_opened.iter().filter(|&&index| index < 2000).count() >= 15, "{} screen frames opened", seen.screen_opened.len());
    assert!(seen.screen_opened.iter().all(|&index| index >= 1000), "the screen's frames never came as the camera's");
    assert!(again_sent > 0, "the second share's track was up and took frames");
    assert!(seen.video_opened.iter().all(|&index| !(1000..2000).contains(&index)), "the camera never came as the first share (the second's frames may land anywhere)");
    assert!(!seen.video_opened.is_empty());
    assert_eq!(seen.not_opened, 0, "every frame opened: {seen:?}");
    assert!(seen.left);
}

/// The backup codec: the camera in VP9 announced with VP8 behind it; LiveKit asks for VP8 and moves everyone to it (a
/// subscriber that cannot take VP9), and the room publishes the backup's lane on the track's ID, says the camera is
/// now wanted in VP8 alone, and its VP8 frames reach the far side on that lane.
#[tokio::test]
async fn a_room_publishes_the_backup_codec_when_livekit_asks() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (control, control_rx) = mpsc::unbounded_channel();
    let fake = tokio::spawn(fake_livekit(listener, control_rx, seen.clone()));

    let options = RoomOptions { video_codec: VideoCodec::Vp9, backup_codec: Some(VideoCodec::Vp8), ..RoomOptions::default() };
    let (room, mut events) = Room::connect(&url, "the-token", options).await.expect("connected");
    assert_eq!(room.codecs_wanted(Source::Camera), vec![VideoCodec::Vp9], "the primary alone at first");
    let mut ticker = tokio::time::interval(Duration::from_millis(33));
    let (mut publisher_connected, mut sent, mut asked, mut told) = (false, 0u32, false, None);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
    let mut left = None;
    while tokio::time::Instant::now() < deadline && left.is_none() {
        tokio::select! {
            Some(event) = events.recv() => match event {
                RoomEvent::Joined { .. } => room.set_group_key(EPOCH_1.to_owned(), 1).await.unwrap(),
                RoomEvent::Connection { subscriber: false, state: LinkState::Connected } => publisher_connected = true,
                RoomEvent::Codecs { source, codecs } => told = Some((source, codecs)),
                RoomEvent::Left { reason, .. } => left = Some(reason),
                _ => {}
            },
            _ = ticker.tick() => {
                if !publisher_connected {
                    continue;
                }
                for codec in room.codecs_wanted(Source::Camera) {
                    let frame = vp8_frame(if codec == VideoCodec::Vp8 { 5000 + sent } else { sent });
                    if room.send_video(OutgoingVideo { data: &frame, keyframe: frame[0] & 1 == 0, size: Some((640, 360)), codec }).await {
                        sent += 1;
                    }
                }
                if !asked && seen.lock().unwrap().video_opened.len() >= 10 {
                    asked = true;
                    control.send(Control::AskBackup).unwrap();
                }
                if seen.lock().unwrap().backup_opened.len() >= 10 {
                    room.leave();
                }
            }
        }
    }
    room.ended().await;
    let _ = tokio::time::timeout(Duration::from_secs(10), fake).await;
    let seen = seen.lock().unwrap();
    assert_eq!(left.as_deref(), Some("left"), "{seen:?}");
    let camera = seen.camera_add.clone().expect("the camera announced");
    let announced: Vec<(String, String)> = camera.simulcast_codecs.iter().map(|codec| (codec.codec.clone(), codec.cid.clone())).collect();
    assert_eq!(announced, [("vp9".to_owned(), "cera-camera".to_owned()), ("vp8".to_owned(), String::new())], "VP9 with VP8 behind it");
    let layers: Vec<(i32, u32, u32)> = camera.layers.iter().map(|layer| (layer.quality, layer.width, layer.height)).collect();
    assert_eq!(layers, [(proto::VideoQuality::High as i32, camera.width, camera.height)], "one layer at the track's size, which LiveKit maps its subscribers onto");
    let backup = seen.backup_add.clone().expect("the backup asked of LiveKit");
    assert_eq!(backup.layers.len(), 1, "the backup's lane has its layer too");
    assert_eq!((backup.sid.as_str(), backup.cid.as_str()), ("TR_cam", "cera-camera-backup"));
    assert_eq!(backup.simulcast_codecs.iter().map(|codec| codec.codec.as_str()).collect::<Vec<_>>(), ["vp8"]);
    assert_eq!(told, Some((Source::Camera, vec![VideoCodec::Vp8])), "everyone moved to VP8: the primary stops");
    assert!(seen.camera_codecs.iter().all(|codec| *codec == VideoCodec::Vp9), "the camera's own sender carries VP9 alone");
    assert!(seen.backup_opened.len() >= 10 && seen.backup_opened.iter().all(|index| *index >= 5000), "{:?}", seen.backup_opened);
    assert_eq!(seen.offers, 2, "the first offer, and the one with the backup's lane");
    assert_eq!(seen.not_opened, 0, "{seen:?}");
}
