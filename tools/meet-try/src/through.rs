//! MN2's live check: a meeting joined through Cera's own path, as a window will join it: `cera_core::meeting::Meetings`
//! opening the link with `cera_meet::live::MeetHost` (the fork of the account's session, Meet's core on it, the link's
//! password proved), the lobby's Join, the meeting run by `cera_meet::meeting::run` on `cera_call::Room`, a chat line
//! sent and the others' read, then Leave. The test pattern and tone go to the room through the host's media sink, as
//! a window's camera and microphone will. Every state change is printed, the meeting's words as the core has them,
//! with the names and chat of the lab's own meeting (never a link or password).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cera_call::{OutgoingVideo, Room, RoomEvent, RoomStats};
use cera_core::core::OpenAccount;
use cera_core::meet::Link;
use cera_core::meeting::{Act, Meetings, Phase, State};
use cera_meet::Requests;
use cera_meet::live::{Joining, MeetHost, RoomCalls};
use tokio::sync::mpsc;

use crate::call::Media;

/// What the check saw, for the report.
#[derive(Debug, Default)]
pub struct Seen {
    pub stats: Option<RoomStats>,
    pub timeline: Vec<String>,
}

/// Sends `media` on `room` once its publisher is connected, until the room ends; keeps the room's counts at its end.
async fn send(room: Arc<Room>, mut events: mpsc::UnboundedReceiver<RoomEvent>, media: Media, seen: Arc<Mutex<Seen>>, started: Instant) {
    let note = |line: String| seen.lock().expect("seen").timeline.push(format!("+{} ms room: {line}", started.elapsed().as_millis()));
    let mut audio_tick = tokio::time::interval(Duration::from_millis(20));
    let mut video_tick = tokio::time::interval(Duration::from_millis(1000 / 15));
    let mut sending = false;
    let (mut audio_at, mut video_at) = (0usize, 0usize);
    let mut force_keyframe = false;
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(RoomEvent::Connection { subscriber, state }) => {
                    note(format!("{} {state:?}", if subscriber { "subscriber" } else { "publisher" }));
                    if !subscriber && state == cera_call::engine::LinkState::Connected {
                        sending = true;
                    }
                }
                Some(RoomEvent::TrackStarted { audio, .. }) => note(format!("a remote {} track", if audio { "audio" } else { "video" })),
                Some(RoomEvent::Published { source, .. }) => note(format!("published {source:?}")),
                Some(RoomEvent::Left { reason, .. }) => {
                    note(format!("left: {reason}"));
                    break;
                }
                Some(_) => {}
                None => break,
            },
            _ = audio_tick.tick(), if sending && !media.audio.is_empty() => {
                room.send_audio(&media.audio[audio_at % media.audio.len()]).await;
                audio_at += 1;
            }
            _ = video_tick.tick(), if sending && !media.video.is_empty() => {
                force_keyframe |= room.keyframe_wanted();
                let frame = &media.video[video_at % media.video.len()];
                let keyframe = frame.first().is_some_and(|byte| byte & 1 == 0);
                video_at += 1;
                if force_keyframe && !keyframe {
                    continue;
                }
                force_keyframe = false;
                room.send_video(OutgoingVideo { data: frame, keyframe, size: Some(media.video_size), codec: cera_call::codecs::VideoCodec::Vp8 }).await;
            }
        }
    }
    room.ended().await;
    seen.lock().expect("seen").stats = Some(room.stats());
}

/// A line for the timeline of what changed between two states: the phase, who is there, the chat.
fn changes(before: &State, now: &State) -> Vec<String> {
    let mut lines = Vec::new();
    if before.phase != now.phase {
        lines.push(format!("phase {:?}", now.phase));
    }
    if before.title != now.title {
        lines.push(format!("title {:?}", now.title));
    }
    let who = |state: &State| state.people.iter().map(|person| format!("{}{}{}", person.name.as_deref().unwrap_or("(unnamed)"), if person.me { " (me)" } else { "" }, if person.host { " (host)" } else { "" })).collect::<Vec<_>>();
    if who(before) != who(now) {
        lines.push(format!("people {:?}", who(now)));
    }
    for line in now.chat.iter().skip(before.chat.len()) {
        lines.push(format!("chat from {}: {:?} ({:?})", if line.mine.is_some() { "me".to_owned() } else { now.name_of(&line.from).unwrap_or("someone").to_owned() }, line.text, line.mine));
    }
    if before.asking != now.asking {
        lines.push(format!("asking {}", now.asking.len()));
    }
    lines
}

/// Joins the meeting `link` as `name` through Cera's path, stays `seconds` once in, says `say` after a while, and leaves.
/// `stop` is asked each second (the try's own wire limit); the meeting's own count stops it by itself.
pub async fn run(
    open: Arc<OpenAccount>,
    user_id: &str,
    link: &str,
    name: &str,
    media: Media,
    seconds: u64,
    say: &str,
    stores: PathBuf,
    stop: impl Fn() -> Option<String>,
) -> Result<(Seen, Option<Requests>, State), String> {
    let started = Instant::now();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let media = Arc::new(Mutex::new(Some(media)));
    let sink_seen = Arc::clone(&seen);
    let sink: cera_meet::live::MediaSink = Arc::new(move |room, events| {
        if let Some(media) = media.lock().expect("media").take() {
            tokio::spawn(send(room, events, media, Arc::clone(&sink_seen), started));
        }
    });
    let joining_name = name.to_owned();
    let accounts: cera_meet::live::Accounts =
        Arc::new(move |_account: &str| Some(Joining { open: Arc::clone(&open), name: joining_name.clone() }));
    let host = Arc::new(MeetHost::new(stores, accounts, RoomCalls { media: Some(sink), ..Default::default() }, tokio::runtime::Handle::current()));
    let meetings = Meetings::new(Some(Arc::clone(&host) as Arc<dyn cera_core::meeting::Host>));
    let link = Link::read(link).ok_or("the link file holds no Meet link")?;
    let key = meetings.open(user_id, link).map_err(|why| why.words().to_owned())?;
    let mut state = meetings.watch(&key).ok_or("the meeting is not there")?;
    let mut before = State::clone(&state.borrow_and_update());
    let note = |line: String| seen.lock().expect("seen").timeline.push(format!("+{} ms meeting: {line}", started.elapsed().as_millis()));
    note(format!("phase {:?}", before.phase));
    let mut joined_at: Option<Instant> = None;
    let mut said = false;
    let mut left = false;
    let mut second = tokio::time::interval(Duration::from_secs(1));
    let limit = Instant::now() + Duration::from_secs(seconds + 90);
    loop {
        tokio::select! {
            changed = state.changed() => {
                if changed.is_err() {
                    break;
                }
                let now = State::clone(&state.borrow_and_update());
                for line in changes(&before, &now) {
                    println!("{line}");
                    note(line);
                }
                if before.phase != Phase::Lobby && now.phase == Phase::Lobby {
                    meetings.act(&key, Act::Join { name: name.to_owned(), microphone: true, camera: true });
                }
                if now.phase == Phase::In && joined_at.is_none() {
                    joined_at = Some(Instant::now());
                }
                let ended = now.ended();
                before = now;
                if ended {
                    break;
                }
            }
            _ = second.tick() => {
                if let Some(why) = stop() && !left {
                    note(format!("stopped: {why}"));
                    meetings.act(&key, Act::Leave);
                    left = true;
                }
                if let Some(at) = joined_at {
                    if !said && at.elapsed() >= Duration::from_secs(seconds / 2) {
                        meetings.act(&key, Act::Say(say.to_owned()));
                        said = true;
                    }
                    if !left && at.elapsed() >= Duration::from_secs(seconds) {
                        meetings.act(&key, Act::Leave);
                        left = true;
                    }
                }
                if Instant::now() > limit && !left {
                    note("the check ran too long; leaving".into());
                    meetings.act(&key, Act::Leave);
                    left = true;
                }
            }
        }
    }
    // The room's counts come once its task has seen it end.
    for _ in 0..50 {
        if seen.lock().expect("seen").stats.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let requests = host.last_requests();
    let seen = std::mem::take(&mut *seen.lock().expect("seen"));
    Ok((seen, requests, before))
}
