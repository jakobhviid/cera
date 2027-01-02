//! The try's media, on Cera's call engine as Meet's layer will drive it (`cera_call::Room`): the room joined with the
//! token's URL, each MLS epoch's key put in as the core gives it, a test pattern and a tone sent sealed, every frame
//! of the others opened, and the room left. What the room counted, and what it said, is the report.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use cera_call::{OutgoingVideo, Room, RoomEvent, RoomOptions, RoomStats};
use tokio::sync::mpsc;

/// What the try sends, encoded beforehand.
pub struct Media {
    pub audio: Vec<Vec<u8>>,
    pub video: Vec<Vec<u8>>,
    pub video_size: (u16, u16),
}

/// What the room did, for the report.
#[derive(Debug, Default)]
pub struct Report {
    pub stats: RoomStats,
    pub others_at_join: usize,
    pub participants_seen: BTreeSet<String>,
    pub tracks_seen: usize,
    /// The frames opened of each remote video track, by the track's ID, and the size of the last picture's frame data.
    pub video_frames: BTreeMap<String, usize>,
    pub epochs: Vec<u64>,
    /// How the room ended.
    pub left: String,
    /// Each event of note, with its time since the room was joined.
    pub timeline: Vec<String>,
}

/// Joins the room, sends `media` for `seconds` once the publisher is connected, opens what arrives, and leaves.
/// `stop` is asked each second: when it says so, the room is left at once.
pub async fn run(
    url: &str,
    token: &str,
    mut keys: mpsc::UnboundedReceiver<(String, u64)>,
    media: Media,
    seconds: u64,
    stop: impl Fn() -> Option<String>,
) -> Result<Report, String> {
    let (room, mut events) = Room::connect(url, token, RoomOptions::default()).await.map_err(|why| why.to_string())?;
    let mut report = Report::default();
    let started = Instant::now();
    let note = |report: &mut Report, line: String| report.timeline.push(format!("+{} ms {line}", started.elapsed().as_millis()));
    let mut audio_tick = tokio::time::interval(Duration::from_millis(20));
    let mut video_tick = tokio::time::interval(Duration::from_millis(1000 / 15));
    let mut second = tokio::time::interval(Duration::from_secs(1));
    let mut sending_since: Option<Instant> = None;
    let (mut audio_at, mut video_at) = (0usize, 0usize);
    let mut force_keyframe = false;

    loop {
        tokio::select! {
            Some((group_key, epoch)) = keys.recv() => {
                room.set_group_key(group_key, epoch).await.map_err(|why| why.to_string())?;
                report.epochs.push(epoch);
                note(&mut report, format!("frame key of epoch {epoch} in"));
            }
            event = events.recv() => match event {
                Some(RoomEvent::Joined { others, .. }) => {
                    report.others_at_join = others.len();
                    report.participants_seen.extend(others.into_iter().map(|other| other.sid));
                    note(&mut report, "joined".into());
                }
                Some(RoomEvent::Participant(participant)) => {
                    if report.participants_seen.insert(participant.sid.clone()) {
                        note(&mut report, format!("a participant came, {} tracks", participant.tracks.len()));
                    }
                    // Which tracks, by source (a screen share is a second video track).
                    let sources: Vec<String> = participant.tracks.iter().map(|track| format!("{:?} {}", track.source, track.sid)).collect();
                    let line = format!("{} has tracks: {}", participant.identity.chars().take(8).collect::<String>(), sources.join(", "));
                    if report.timeline.last() != Some(&line) && !report.timeline.iter().any(|seen| seen.ends_with(&line)) {
                        note(&mut report, line);
                    }
                }
                Some(RoomEvent::Video { track, .. }) => {
                    *report.video_frames.entry(track.track).or_default() += 1;
                }
                Some(RoomEvent::ParticipantLeft { .. }) => note(&mut report, "a participant left".into()),
                Some(RoomEvent::Published { source, .. }) => note(&mut report, format!("published {source:?}")),
                Some(RoomEvent::Connection { subscriber, state }) => {
                    note(&mut report, format!("{} {state:?}", if subscriber { "subscriber" } else { "publisher" }));
                    if !subscriber && state == cera_call::engine::LinkState::Connected && sending_since.is_none() {
                        sending_since = Some(Instant::now());
                    }
                }
                Some(RoomEvent::TrackStarted { audio, .. }) => {
                    report.tracks_seen += 1;
                    note(&mut report, format!("a remote {} track", if audio { "audio" } else { "video" }));
                }
                Some(RoomEvent::TrackEnded { .. }) => note(&mut report, "a remote track ended".into()),
                Some(RoomEvent::MutedByServer { source, muted }) => note(&mut report, format!("LiveKit muted {source:?}: {muted}")),
                Some(RoomEvent::Left { reason, .. }) => {
                    report.left = reason;
                    break;
                }
                Some(_) => {}
                None => break,
            },
            _ = audio_tick.tick(), if sending_since.is_some() && !media.audio.is_empty() => {
                room.send_audio(&media.audio[audio_at % media.audio.len()]).await;
                audio_at += 1;
            }
            _ = video_tick.tick(), if sending_since.is_some() && !media.video.is_empty() => {
                // The clip loops; a keyframe asked for is the next one of the clip.
                force_keyframe |= room.keyframe_wanted();
                let frame = &media.video[video_at % media.video.len()];
                let keyframe = frame.first().is_some_and(|byte| byte & 1 == 0);
                if force_keyframe && !keyframe {
                    video_at += 1;
                    continue;
                }
                force_keyframe = false;
                room.send_video(OutgoingVideo { data: frame, keyframe, size: Some(media.video_size), codec: cera_call::codecs::VideoCodec::Vp8 }).await;
                video_at += 1;
            }
            _ = second.tick() => {
                if let Some(why) = stop() {
                    note(&mut report, format!("stopped: {why}"));
                    room.leave();
                }
                if sending_since.is_some_and(|since| since.elapsed() >= Duration::from_secs(seconds)) {
                    room.leave();
                }
            }
        }
    }
    room.ended().await;
    report.stats = room.stats();
    Ok(report)
}
