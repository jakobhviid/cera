//! A meeting's media between a platform's devices and the meeting's room (`cera_call::Room`, which seals every frame
//! before it goes and opens every frame that comes), the same on every platform whose devices hand it raw samples and
//! frames: the Mac's core process and GNOME's app (ARCHITECTURE.md, "Proton Meet natively", GNOME's window and the
//! Mac's media path). The devices
//! are the platform's ([`Devices`]); what is done between them and the room is here:
//! - the microphone: 48 kHz mono, cut into 10 ms frames, cleaned as the platform says ([`Devices::processing`]: on
//!   GNOME AEC3, fed what the speakers play, then RNNoise, each switched in Preferences) and made Opus
//!   (`cera_call::audio`), sent while not muted (the room sends nothing muted);
//! - the speakers: each remote voice's Opus packets decoded (`PlaybackStream`) and mixed, 10 ms at a time, as the
//!   devices ask ([`Feed::speakers`]), each 10 ms also handed to the echo canceller;
//! - the camera, only while the person's camera is on (the devices told to start and stop it): I420 at 640 by 360, in
//!   each codec the room wants it in now (`Room::codecs_wanted`: the primary, and VP8 once LiveKit asks for its
//!   backup), each on the best encoder the platform has (`VideoSource` on [`Devices::video`]'s encoders: the GPU's,
//!   else libvpx), a keyframe first and whenever a receiver asks;
//! - the screen, while the person shares it (the devices asked for the system's picker and handing frames on): each
//!   frame put into 1280 by 720 with borders where the screen is another shape, at about 1500 kbit/s and 10 frames a
//!   second as Proton's web client sends a share, in the camera's codecs, a video track of its own
//!   (`Room::send_screen`), the last frame sent again while the screen is still so a newcomer gets a keyframe;
//! - the pictures: the person's own camera and each remote video track's opened frames (a camera's, or a screen's on
//!   the tile `screen/<identity>`) decoded on the platform's best decoder (`cera_call::video::FrameDecoder`: the GPU's,
//!   else libvpx or the platform's software decoder), put as NV12 of at most 640 by 360 in the meetings'
//!   [`Pictures`], each tile's latest, for a window in another process to draw.
//!
//! Which device each kind uses is the meeting's state (`cera_core::meeting::Gear`: what the person chose while it is
//! still there, else the system's default), followed here and told to the platform's [`Devices`]; what the platform
//! finds, and what goes wrong with a device or the share, it tells back through [`Watch`], and the core words it.
//!
//! GNOME's devices are GStreamer's and the portals' (`linux/cera/src/meet_media.rs`), run on GTK's main loop; the Mac's
//! are AVFoundation's (the bridge's `CallDevices`). Nothing here asks Proton or anyone: the room's one WebSocket and its
//! connections carry it all.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cera_call::audio::{CapturePipeline, EchoCancellation, FRAME, PlaybackStream, Processing, Tone};
use cera_call::codecs::{MeetCodecs, VideoCodec};
use cera_call::video::sender::{LinkWant, VideoSource};
use cera_call::video::{DecoderFactory, EncoderFactory, FrameDecoder, I420Frame};
use cera_call::{OutgoingVideo, Room, RoomEvent, Source};
use cera_core::meeting::{Act, Host, Meetings, OWN_TILE, Phase, Picture, Pictures, Share, State};
use cera_core::meet::Link;
use cera_wire::meeting::{DeviceKind, Found, ShareReport, Trouble};
use tokio::sync::{mpsc, watch};

use crate::live::MediaSink;

/// The camera's size and pace, as the room announces it (`RoomOptions::default`).
pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 360;
pub const FPS: u32 = 15;

/// What a shared screen is sent at: Meet's own share is 16:9 without simulcast, here at 720p and 10 frames a second, the
/// screen's shape kept by borders.
pub const SCREEN_WIDTH: u32 = 1280;
pub const SCREEN_HEIGHT: u32 = 720;
pub const SCREEN_FPS: u32 = 10;

/// How long a screen share may wait for its track to be up before it is given up as failed.
const SHARE_PATIENCE: Duration = Duration::from_secs(20);

/// A screen that shows nothing new is sent again this often, so a receiver that came in or lost a packet gets a
/// keyframe soon (the system's screen capture sends a picture only when something changed).
const SCREEN_REPEAT: Duration = Duration::from_millis(500);

/// The widest picture put for a window: wider ones are halved until they are not.
const WIDEST: u32 = 640;

/// The most the camera and the screen are sent at, kbit/s (the screen's text needs more).
const CAMERA_KBPS: u32 = 600;
const SCREEN_KBPS: u32 = 1500;

/// What a platform encodes and decodes video with beside libvpx (its probe's result: GNOME's GStreamer elements, the
/// Mac's VideoToolbox), each codec with its best rung; none where it has nothing of its own.
#[derive(Clone, Debug, Default)]
pub struct VideoCodecs {
    pub encoders: Option<EncoderFactory>,
    pub decoders: Option<DecoderFactory>,
}

impl VideoCodecs {
    /// The call's codecs from them (`MeetCodecs`: the first hardware codec Proton's clients take, else VP8; VP8 as the
    /// backup; what is decoded), `CERA_VIDEO_CODECS` forcing the primary for checks.
    pub fn plan(&self) -> MeetCodecs {
        let encoders = cera_call::video::encodable(self.encoders.as_ref());
        let decoders = cera_call::video::decodable(self.decoders.as_ref());
        MeetCodecs::choose(&encoders, &decoders, cera_call::codecs::meet_codecs_from_env().as_deref())
    }
}

/// What makes a platform's [`VideoCodecs`] when a call starts (its probe, waited for if it is still running).
pub type Codecs = Arc<dyn Fn() -> VideoCodecs + Send + Sync>;

/// A platform's microphone, speakers, camera and screen. Each call returns at once; the devices run on their own threads.
pub trait Devices: Send + Sync {
    /// A meeting opened (its lobby is read): list the devices of each kind and tell `watch` now and whenever one comes
    /// or goes, and what goes wrong with one.
    fn watch(&self, watch: Arc<Watch>);
    /// The meeting ended: stop listing.
    fn unwatch(&self);
    /// A meeting's media started: the microphone and speakers run from now, feeding and fed by `feed`.
    fn start(&self, feed: Arc<Feed>);
    /// The microphone to use: the device with this ID, or the system's default (no ID, or the device is gone). Said
    /// before `start` with what the meeting holds, and again whenever it changes.
    fn microphone(&self, id: Option<String>);
    /// The speakers to use, as for the microphone.
    fn speakers(&self, id: Option<String>);
    /// The person's camera on or off in the meeting, and which one: the camera runs only while on, feeding
    /// [`Feed::camera`]; again when the device changes.
    fn camera(&self, on: bool, id: Option<String>);
    /// The person's screen share: on opens the system's own picker, and frames go to [`Feed::screen`] once something is
    /// chosen (what came of it is told through [`Watch::shared`]); off ends it.
    fn share(&self, on: bool);
    /// The meeting ended: every device stops.
    fn stop(&self);
    /// What the platform encodes and decodes video with ([`VideoCodecs`]), asked as a call's media start; none beside
    /// libvpx where not said.
    fn video(&self) -> VideoCodecs {
        VideoCodecs::default()
    }
    /// How the microphone is cleaned, asked as a call's media start: RNNoise, the platform cancelling the echo below
    /// the app, where not said (the Mac's voice processing).
    fn processing(&self) -> Processing {
        Processing { echo_cancellation: EchoCancellation::Platform, noise_suppression: true }
    }
}

/// What a platform tells of a meeting's devices and screen share: the core takes each and words it
/// (`cera_core::meeting::Act`).
pub struct Watch {
    meetings: Meetings,
    key: String,
}

impl Watch {
    /// The devices of `kind` the computer has now.
    pub fn found(&self, kind: DeviceKind, found: Vec<Found>) {
        self.meetings.act(&self.key, Act::Devices { kind, found });
    }

    /// What is wrong with the device of `kind` in use, or none once it works.
    pub fn trouble(&self, kind: DeviceKind, trouble: Option<Trouble>) {
        self.meetings.act(&self.key, Act::Trouble { kind, trouble });
    }

    /// What came of the screen share the platform was asked for: the picker closed, refused, failed, or the system
    /// ended the share. ([`ShareReport::Started`] is this module's, once a frame has gone.)
    pub fn shared(&self, report: ShareReport) {
        self.meetings.act(&self.key, Act::Shared(report));
    }
}

/// Meetings opened by `host`, each with its devices followed by `devices` from the moment its lobby is read (the
/// pickers of the lobby need them before any media run) until it ends.
pub fn following(host: Arc<dyn Host>, devices: Arc<dyn Devices>, runtime: tokio::runtime::Handle) -> Arc<dyn Host> {
    Arc::new(Following { host, devices, runtime })
}

struct Following {
    host: Arc<dyn Host>,
    devices: Arc<dyn Devices>,
    runtime: tokio::runtime::Handle,
}

impl Host for Following {
    fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
        let key = self.host.open(meetings, account, link);
        if let Some(mut state) = meetings.watch(&key) {
            let (devices, watch) = (Arc::clone(&self.devices), Arc::new(Watch { meetings: meetings.clone(), key: key.clone() }));
            self.runtime.spawn(async move {
                // The devices are followed once the lobby is read: what lists them must not run while the meeting's
                // store is being opened.
                loop {
                    let (opening, ended) = {
                        let now = state.borrow_and_update();
                        (now.phase == Phase::Opening, now.ended())
                    };
                    if ended {
                        return;
                    }
                    if !opening {
                        break;
                    }
                    if state.changed().await.is_err() {
                        return;
                    }
                }
                devices.watch(watch);
                loop {
                    if state.borrow_and_update().ended() || state.changed().await.is_err() {
                        break;
                    }
                }
                devices.unwatch();
            });
        }
        key
    }
}

/// What the devices hand the meeting and take from it.
pub struct Feed {
    microphone: mpsc::UnboundedSender<Vec<f32>>,
    /// What the speakers play, 10 ms at a time, for the echo canceller (three seconds' room; where the microphone's
    /// task is that far behind, what is newer is dropped).
    far_end: mpsc::Sender<Vec<f32>>,
    pending: Mutex<Vec<f32>>,
    streams: Arc<Mutex<HashMap<String, PlaybackStream>>>,
    camera: mpsc::Sender<I420Frame>,
    screen: mpsc::Sender<I420Frame>,
    /// Test sources feed the meeting (a build of one's own on a machine with no microphone or camera): what the
    /// devices capture is not taken.
    test: bool,
}

impl Feed {
    /// The microphone's samples, 48 kHz mono, any number at a time.
    pub fn microphone(&self, samples: &[f32]) {
        if !self.test {
            self.take_microphone(samples);
        }
    }

    fn take_microphone(&self, samples: &[f32]) {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        pending.extend_from_slice(samples);
        while pending.len() >= FRAME {
            let frame: Vec<f32> = pending.drain(..FRAME).collect();
            let _ = self.microphone.send(frame);
        }
    }

    /// The next 10 ms for the speakers, 48 kHz mono, every voice mixed; empty when no one speaks.
    pub fn speakers(&self) -> Vec<f32> {
        let mut streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mixed: Option<Vec<f32>> = None;
        for stream in streams.values_mut() {
            if let Some(frame) = stream.pop() {
                let sum = mixed.get_or_insert_with(|| vec![0.0; FRAME]);
                for (into, sample) in sum.iter_mut().zip(frame) {
                    *into += sample;
                }
            }
        }
        let mixed = mixed.map(|mut mixed| {
            for sample in &mut mixed {
                *sample = sample.clamp(-1.0, 1.0);
            }
            mixed
        });
        // The echo canceller hears every 10 ms the speakers play, silence too, so its timing holds.
        let _ = self.far_end.try_send(mixed.clone().unwrap_or_else(|| vec![0.0; FRAME]));
        mixed.unwrap_or_default()
    }

    /// One camera frame, I420 of `width` by `height` ([`WIDTH`] by [`HEIGHT`] is what the room announces); dropped
    /// while the encoder is busy with the last two.
    pub fn camera(&self, width: u32, height: u32, i420: Vec<u8>) {
        if self.test {
            return;
        }
        match I420Frame::new(width, height, i420) {
            Ok(frame) => {
                let _ = self.camera.try_send(frame);
            }
            Err(error) => tracing::debug!(%error, "a camera frame of the wrong size was dropped"),
        }
    }

    /// One frame of the shared screen, I420 of `width` by `height`, any size up to [`SCREEN_WIDTH`] by
    /// [`SCREEN_HEIGHT`] (put into that with borders); dropped while the encoder is busy with the last two, and
    /// where no share was asked for.
    pub fn screen(&self, width: u32, height: u32, i420: Vec<u8>) {
        match I420Frame::new(width, height, i420) {
            Ok(frame) => {
                let _ = self.screen.try_send(frame);
            }
            Err(error) => tracing::debug!(%error, "a screen frame of the wrong size was dropped"),
        }
    }
}

/// The room's media sink (`live::RoomCalls::media`) on `devices`: each meeting's media started when its call connects
/// and stopped when it ends, the camera following the person's choice in `meetings`, the pictures put in
/// `meetings.pictures()`. With `test`, a tone and colour bars take the microphone's and camera's place.
/// `meetings` is given once made, since what makes them (the host) is made with this sink.
pub fn sink(devices: Arc<dyn Devices>, meetings: Arc<std::sync::OnceLock<Meetings>>, runtime: tokio::runtime::Handle, test: bool) -> MediaSink {
    Arc::new(move |room, events| {
        let Some(meetings) = meetings.get().cloned() else {
            tracing::warn!("a meeting's call connected before its meetings were made: no media");
            return;
        };
        start(room, events, Arc::clone(&devices), meetings, &runtime, test);
    })
}

fn start(room: Arc<Room>, events: mpsc::UnboundedReceiver<RoomEvent>, devices: Arc<dyn Devices>, meetings: Meetings, runtime: &tokio::runtime::Handle, test: bool) {
    let pictures = meetings.pictures().clone();
    let (microphone, heard_microphone) = mpsc::unbounded_channel();
    let (far_end, far_end_heard) = mpsc::channel(300);
    let (camera, frames) = mpsc::channel(2);
    let (screen, screen_frames) = mpsc::channel(2);
    let feed = Arc::new(Feed { microphone, far_end, pending: Mutex::default(), streams: Arc::default(), camera, screen, test });
    let (video, processing) = (devices.video(), devices.processing());
    runtime.spawn(send_microphone(Arc::clone(&room), heard_microphone, far_end_heard, processing));
    runtime.spawn(send_camera(Arc::clone(&room), frames, pictures.clone(), video.encoders.clone()));
    let (camera_tx, camera_on) = watch::channel(false);
    let (sharing_tx, sharing) = watch::channel(None);
    let key = meetings.open_keys().first().cloned();
    let mut state = key.as_deref().and_then(|key| meetings.watch(key));
    let mut follower = Follower { devices: Arc::clone(&devices), room: Arc::clone(&room), pictures: pictures.clone(), test, applied: Applied::default(), camera_on: camera_tx, sharing: sharing_tx };
    // The devices are told what the meeting holds before they start, so the engine opens on the right ones.
    if let Some(state) = state.as_mut() {
        follower.audio(&Want::of(&state.borrow_and_update()));
    }
    if test {
        runtime.spawn(test_sources(Arc::clone(&feed), camera_on, sharing.clone()));
    }
    devices.start(Arc::clone(&feed));
    if let (Some(key), Some(state)) = (key, state) {
        runtime.spawn(send_screen(Arc::clone(&room), screen_frames, sharing, pictures.clone(), meetings.clone(), key, video.encoders.clone()));
        runtime.spawn(follower.follow(state));
    }
    let streams = Arc::clone(&feed.streams);
    let decoders = video.decoders.clone();
    let counted = Arc::clone(&room);
    runtime.spawn(async move {
        heard(events, streams, pictures.clone(), decoders).await;
        tracing::info!(stats = ?counted.stats(), "the call's media ended");
        devices.stop();
        pictures.clear();
        drop(feed);
    });
}

/// What the meeting's state asks of the media now.
#[derive(Clone, Debug, PartialEq)]
struct Want {
    /// Each kind: the device in use (none is the system's default) and whether the computer has any.
    microphone: (Option<String>, bool),
    speakers: (Option<String>, bool),
    camera: (bool, Option<String>, bool),
    share: Share,
    /// The person's own ID in the meeting, for their share's preview tile.
    me: Option<String>,
    ended: bool,
}

impl Want {
    fn of(state: &State) -> Self {
        let kind = |gear: &cera_core::meeting::Gear| (gear.using().map(|found| found.id.clone()), gear.found.as_ref().is_some_and(|found| !found.is_empty()));
        let (microphone, speakers, camera) = (kind(&state.devices.microphone), kind(&state.devices.speakers), kind(&state.devices.camera));
        Self {
            microphone,
            speakers,
            camera: (state.camera, camera.0, camera.1),
            share: state.share,
            me: state.people.iter().find(|person| person.me).map(|person| person.id.clone()),
            ended: state.ended(),
        }
    }
}

/// What the devices were last told.
#[derive(Default)]
struct Applied {
    microphone: Option<(Option<String>, bool)>,
    speakers: Option<(Option<String>, bool)>,
    camera: Option<(bool, Option<String>, bool)>,
}

/// Follows the meeting's state and tells the devices: the microphone and speakers as the person chooses, or as one
/// comes or goes; the camera while it is on; the screen while it is shared.
struct Follower {
    devices: Arc<dyn Devices>,
    room: Arc<Room>,
    pictures: Pictures,
    test: bool,
    applied: Applied,
    /// The camera's switch, for the test sources.
    camera_on: watch::Sender<bool>,
    /// The share's preview tile while the person shares, none otherwise; what the screen's sender follows.
    sharing: watch::Sender<Option<String>>,
}

impl Follower {
    /// The microphone and speakers: a change of device, or of whether the computer has any, is told again.
    fn audio(&mut self, want: &Want) {
        if self.applied.microphone.as_ref() != Some(&want.microphone) {
            self.applied.microphone = Some(want.microphone.clone());
            self.devices.microphone(want.microphone.0.clone());
        }
        if self.applied.speakers.as_ref() != Some(&want.speakers) {
            self.applied.speakers = Some(want.speakers.clone());
            self.devices.speakers(want.speakers.0.clone());
        }
    }

    fn rest(&mut self, want: &Want) {
        if self.applied.camera.as_ref() != Some(&want.camera) {
            self.applied.camera = Some(want.camera.clone());
            let (on, id, _) = want.camera.clone();
            if !on {
                self.pictures.put(OWN_TILE, None);
            }
            if !self.test {
                self.devices.camera(on, id);
            }
            self.camera_on.send_replace(on);
        }
        match want.share {
            Share::Choosing | Share::On => {
                if self.sharing.borrow().is_none() {
                    self.sharing.send_replace(Some(format!("screen/{}", want.me.as_deref().unwrap_or("me"))));
                    if !self.test {
                        self.devices.share(true);
                    }
                }
            }
            Share::Off => {
                let preview = self.sharing.send_replace(None);
                if let Some(preview) = preview {
                    if !self.test {
                        self.devices.share(false);
                    }
                    self.room.stop_screen();
                    self.pictures.put(&preview, None);
                }
            }
        }
    }

    /// Until the meeting ends or the room is left.
    async fn follow(mut self, mut state: watch::Receiver<Arc<State>>) {
        loop {
            let want = Want::of(&state.borrow_and_update());
            if want.ended {
                if self.sharing.borrow().is_some() {
                    self.room.stop_screen();
                }
                return;
            }
            self.audio(&want);
            self.rest(&want);
            if state.changed().await.is_err() {
                return;
            }
        }
    }
}

/// The microphone's 10 ms frames cleaned as `processing` says (the echo canceller fed what the speakers played) and
/// made Opus, sent by the room.
async fn send_microphone(room: Arc<Room>, mut frames: mpsc::UnboundedReceiver<Vec<f32>>, mut far_end: mpsc::Receiver<Vec<f32>>, processing: Processing) {
    let mut capture = match CapturePipeline::new(cera_call::audio::processor_for(processing)) {
        Ok(capture) => capture,
        Err(error) => {
            tracing::warn!(%error, "the microphone's encoder did not start");
            return;
        }
    };
    tracing::info!(chain = %capture.processor_description(), cancels_echo = capture.cancels_echo(), asked = ?processing, "the microphone's processing");
    while let Some(frame) = frames.recv().await {
        while let Ok(played) = far_end.try_recv() {
            capture.far_end(&played);
        }
        if let Ok(Some(encoded)) = capture.push(&frame) {
            room.send_audio(&encoded.packet).await;
        }
    }
}

/// What a video source's frames did, for the log: each codec's first frame that went, and a codec whose frames stopped
/// going (the room took none of [`STUCK`] in a row: not negotiated, not connected, or refused), each said once.
#[derive(Default)]
struct Going {
    went: HashSet<VideoCodec>,
    not: HashMap<VideoCodec, u32>,
}

/// Frames of one codec in a row the room did not send before the log says so.
const STUCK: u32 = 30;

impl Going {
    fn tell(&mut self, kind: Source, codec: VideoCodec, sent: bool) {
        if sent {
            self.not.remove(&codec);
            if self.went.insert(codec) {
                tracing::info!(source = ?kind, codec = %codec, "a codec's first frame went");
            }
        } else {
            let not = self.not.entry(codec).or_default();
            *not += 1;
            if *not == STUCK {
                tracing::warn!(source = ?kind, codec = %codec, frames = STUCK, "a codec's frames do not go");
            }
        }
    }
}

/// One video source's frame, encoded in each codec the room wants it in now, each sent; whether any went.
async fn encode_and_send(room: &Room, source: &mut VideoSource, going: &mut Going, kind: Source, frame: &I420Frame) -> bool {
    let codecs = room.codecs_wanted(kind);
    let wants: Vec<LinkWant> = codecs
        .iter()
        .enumerate()
        .map(|(lane, codec)| LinkWant { link: lane as u64, codec: *codec, feedback: room.video_feedback(kind, *codec), can_switch: false })
        .collect();
    let encoded = source.push(frame, &wants, Instant::now());
    for (codec, name, hardware) in &encoded.made {
        tracing::info!(source = ?kind, codec = %codec, encoder = %name, hardware, "an encoder made");
    }
    for (codec, error) in &encoded.errors {
        tracing::warn!(source = ?kind, codec = %codec, %error, "an encoder failed; the next rung takes over");
    }
    let size = u16::try_from(frame.width).ok().zip(u16::try_from(frame.height).ok());
    let mut sent = false;
    for (codec, frames) in encoded.frames {
        for one in frames {
            let video = OutgoingVideo { data: &one.data, keyframe: one.keyframe, size, codec };
            let went = match kind {
                Source::ScreenShare => room.send_screen(video).await,
                _ => room.send_video(video).await,
            };
            going.tell(kind, codec, went);
            sent |= went;
        }
    }
    sent
}

/// The camera's frames encoded in the room's codecs and sent, each put as the person's own picture.
async fn send_camera(room: Arc<Room>, mut frames: mpsc::Receiver<I420Frame>, pictures: Pictures, encoders: Option<EncoderFactory>) {
    let mut source = VideoSource::with_fps(CAMERA_KBPS, FPS, encoders);
    let mut going = Going::default();
    while let Some(frame) = frames.recv().await {
        encode_and_send(&room, &mut source, &mut going, Source::Camera, &frame).await;
        pictures.put(OWN_TILE, Some(picture(&frame)));
    }
}

/// A tone for the microphone every 10 ms, colour bars for the camera while it is on and for the screen while it is
/// shared, for a check on a machine with no microphone or camera and no one to answer the system's picker (the lab's
/// VMs); ends with the feed.
async fn test_sources(feed: Arc<Feed>, camera: watch::Receiver<bool>, sharing: watch::Receiver<Option<String>>) {
    let mut tone = Tone::new(440.0, 0.2);
    let mut ticker = tokio::time::interval(Duration::from_millis(10));
    let mut index = 0u32;
    loop {
        ticker.tick().await;
        // The meeting ended: its camera's follower has gone.
        if camera.has_changed().is_err() {
            return;
        }
        feed.take_microphone(&tone.next_frame());
        index += 1;
        // A frame each 70 ms or so, 15 a second.
        if *camera.borrow() && index.is_multiple_of(7) {
            let _ = feed.camera.try_send(I420Frame::colour_bars(WIDTH, HEIGHT, index / 7));
        }
        // A screen frame each 100 ms.
        if sharing.borrow().is_some() && index.is_multiple_of(10) {
            let _ = feed.screen.try_send(I420Frame::colour_bars(SCREEN_WIDTH, SCREEN_HEIGHT, index / 10));
        }
    }
}

/// The screen's frames, while the person shares it, made VP8 and sent by the room as a video track of its own. The
/// first frame, and one whenever a receiver asks, is a keyframe; the meeting is told the share started with the first
/// frame that went, and that it failed if none did in time (counted from the first frame, since the system's picker may
/// stay open as long as the person likes). A small picture of it goes to the person's own screen tile.
async fn send_screen(room: Arc<Room>, mut frames: mpsc::Receiver<I420Frame>, mut sharing: watch::Receiver<Option<String>>, pictures: Pictures, meetings: Meetings, key: String, encoders: Option<EncoderFactory>) {
    loop {
        let Some(preview) = sharing.borrow_and_update().clone() else {
            if sharing.changed().await.is_err() {
                return;
            }
            continue;
        };
        // What was captured before is stale.
        while frames.try_recv().is_ok() {}
        if share(&room, &mut frames, &mut sharing, &pictures, &meetings, &key, &preview, encoders.clone()).await.is_none() {
            return;
        }
    }
}

/// One share, from the asking to its end: none where the meeting is over.
#[allow(clippy::too_many_arguments)]
async fn share(
    room: &Room,
    frames: &mut mpsc::Receiver<I420Frame>,
    sharing: &mut watch::Receiver<Option<String>>,
    pictures: &Pictures,
    meetings: &Meetings,
    key: &str,
    preview: &str,
    encoders: Option<EncoderFactory>,
) -> Option<()> {
    let fail = || {
        meetings.act(key, Act::Shared(ShareReport::Failed));
    };
    // The first frame: the person chose something in the system's picker.
    let mut last = tokio::select! {
        frame = frames.recv() => frame?,
        changed = sharing.changed() => {
            changed.ok()?;
            return Some(());
        }
    };
    let begun = Instant::now();
    while !room.start_screen((SCREEN_WIDTH, SCREEN_HEIGHT)) {
        if begun.elapsed() > SHARE_PATIENCE {
            fail();
            return Some(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    // A new source each share: its first frame in each codec is a keyframe.
    let mut source = VideoSource::with_fps(SCREEN_KBPS, SCREEN_FPS, encoders);
    let (mut told, mut count) = (false, 0u32);
    let mut going = Going::default();
    loop {
        let framed = letterbox(&last, SCREEN_WIDTH, SCREEN_HEIGHT);
        // A frame went (the first of each codec a keyframe): the receivers can start from it.
        if encode_and_send(room, &mut source, &mut going, Source::ScreenShare, &framed).await && !told {
            told = true;
            meetings.act(key, Act::Shared(ShareReport::Started));
        }
        if !told && begun.elapsed() > SHARE_PATIENCE {
            fail();
            return Some(());
        }
        count += 1;
        if count.is_multiple_of(3) {
            pictures.put(preview, Some(picture(&framed)));
        }
        tokio::select! {
            frame = tokio::time::timeout(SCREEN_REPEAT, frames.recv()) => match frame {
                Ok(Some(frame)) => last = frame,
                Ok(None) => return None,
                // Nothing changed on the screen: the last frame again.
                Err(_) => {}
            },
            changed = sharing.changed() => {
                changed.ok()?;
                return Some(());
            }
        }
    }
}

/// `frame` put into `width` by `height`: its shape kept, scaled down (by the nearest pixel) only where it is larger,
/// black borders around it where it is another shape, its sides even.
pub fn letterbox(frame: &I420Frame, width: u32, height: u32) -> I420Frame {
    if (frame.width, frame.height) == (width, height) {
        return frame.clone();
    }
    let (source_width, source_height) = (frame.width as usize, frame.height as usize);
    let scale = (f64::from(width) / source_width as f64).min(f64::from(height) / source_height as f64).min(1.0);
    let inner_width = (((source_width as f64 * scale) as usize) & !1).clamp(2, width as usize);
    let inner_height = (((source_height as f64 * scale) as usize) & !1).clamp(2, height as usize);
    let (left, top) = (((width as usize - inner_width) / 2) & !1, ((height as usize - inner_height) / 2) & !1);
    let (out_width, out_height) = (width as usize, height as usize);
    // Black in limited-range YUV.
    let mut y = vec![16u8; out_width * out_height];
    let mut u = vec![128u8; (out_width / 2) * (out_height / 2)];
    let mut v = u.clone();
    let (y_in, rest) = frame.data.split_at(source_width * source_height);
    let (u_in, v_in) = rest.split_at((source_width / 2) * (source_height / 2));
    let source_of = |at: usize, inner: usize, source: usize| (at * source / inner).min(source - 1);
    for row in 0..inner_height {
        let from = source_of(row, inner_height, source_height);
        for column in 0..inner_width {
            y[(top + row) * out_width + left + column] = y_in[from * source_width + source_of(column, inner_width, source_width)];
        }
    }
    let (chroma_source_width, chroma_source_height) = (source_width / 2, source_height / 2);
    for row in 0..inner_height / 2 {
        let from = source_of(row, inner_height / 2, chroma_source_height);
        for column in 0..inner_width / 2 {
            let at = (top / 2 + row) * (out_width / 2) + left / 2 + column;
            let source_at = from * chroma_source_width + source_of(column, inner_width / 2, chroma_source_width);
            u[at] = u_in[source_at];
            v[at] = v_in[source_at];
        }
    }
    let mut data = y;
    data.extend_from_slice(&u);
    data.extend_from_slice(&v);
    I420Frame { width, height, data }
}

/// What the room tells, followed until it ends: voices into their streams, cameras and screens decoded into their tiles'
/// pictures, who is who (a track names its participant by LiveKit's ID, a tile by their identity; a screen's tile is
/// `screen/<identity>`).
async fn heard(mut events: mpsc::UnboundedReceiver<RoomEvent>, streams: Arc<Mutex<HashMap<String, PlaybackStream>>>, pictures: Pictures, decoders: Option<DecoderFactory>) {
    let mut identities: HashMap<String, String> = HashMap::new();
    let mut screens: HashSet<String> = HashSet::new();
    let factory = decoders;
    let mut decoders: HashMap<String, FrameDecoder> = HashMap::new();
    let tile = |identities: &HashMap<String, String>, screens: &HashSet<String>, participant: &str, track: &str| {
        let id = identities.get(participant).cloned().unwrap_or_else(|| participant.to_owned());
        if screens.contains(track) { format!("screen/{id}") } else { id }
    };
    while let Some(event) = events.recv().await {
        match event {
            RoomEvent::Joined { others, .. } => {
                for other in others {
                    for track in other.tracks.iter().filter(|track| track.source == Source::ScreenShare) {
                        screens.insert(track.sid.clone());
                    }
                    identities.insert(other.sid, other.identity);
                }
            }
            RoomEvent::Participant(participant) => {
                for track in participant.tracks.iter().filter(|track| track.source == Source::ScreenShare) {
                    screens.insert(track.sid.clone());
                }
                identities.insert(participant.sid, participant.identity);
            }
            RoomEvent::ParticipantLeft { sid, identity } => {
                identities.remove(&sid);
                pictures.put(&format!("screen/{identity}"), None);
                pictures.put(&identity, None);
            }
            RoomEvent::Audio { track, sequence, payload } => {
                let key = format!("{}|{}", track.participant, track.track);
                let mut streams = streams.lock().unwrap_or_else(PoisonError::into_inner);
                if !streams.contains_key(&key)
                    && let Ok(stream) = PlaybackStream::new()
                {
                    streams.insert(key.clone(), stream);
                }
                if let Some(stream) = streams.get_mut(&key) {
                    let _ = stream.push(sequence, &payload);
                }
            }
            RoomEvent::Video { track, frame } => {
                let key = format!("{}|{}", track.participant, track.track);
                if decoders.get(&key).is_none_or(|decoder| decoder.codec() != frame.codec) {
                    match FrameDecoder::with_factory(frame.codec, factory.as_ref()) {
                        Ok(decoder) => {
                            let (name, hardware) = decoder.decoder();
                            tracing::info!(track = %key, codec = %frame.codec, decoder = name, hardware, "a track's decoder made");
                            decoders.insert(key.clone(), decoder);
                        }
                        Err(error) => tracing::warn!(track = %key, %error, "a track's video cannot be decoded here"),
                    }
                }
                let Some(decoder) = decoders.get_mut(&key) else { continue };
                let id = tile(&identities, &screens, &track.participant, &track.track);
                if let Some(last) = decoder.push(&frame).last() {
                    pictures.put(&id, Some(picture(last)));
                }
            }
            RoomEvent::TrackEnded { track } => {
                let key = format!("{}|{}", track.participant, track.track);
                streams.lock().unwrap_or_else(PoisonError::into_inner).remove(&key);
                if decoders.remove(&key).is_some() {
                    let id = tile(&identities, &screens, &track.participant, &track.track);
                    screens.remove(&track.track);
                    pictures.put(&id, None);
                }
            }
            RoomEvent::Left { .. } => break,
            _ => {}
        }
    }
}

/// An I420 frame as a window's picture: NV12, halved (each two by two pixels averaged) until it is at most
/// [`WIDEST`] wide, its sides made even.
pub fn picture(frame: &I420Frame) -> Picture {
    let (mut width, mut height) = (frame.width as usize, frame.height as usize);
    let (y_plane, rest) = frame.data.split_at(width * height);
    let (u_plane, v_plane) = rest.split_at((width / 2) * (height / 2));
    let (mut y, mut u, mut v) = (y_plane.to_vec(), u_plane.to_vec(), v_plane.to_vec());
    while width as u32 > WIDEST && width >= 4 && height >= 4 {
        y = halve(&y, width, height);
        u = halve(&u, width / 2, height / 2);
        v = halve(&v, width / 2, height / 2);
        width /= 2;
        height /= 2;
    }
    // Even sides: an odd last row or column of luma is left out.
    let (even_width, even_height) = (width & !1, height & !1);
    let mut nv12 = Vec::with_capacity(even_width * even_height * 3 / 2);
    for row in 0..even_height {
        nv12.extend_from_slice(&y[row * width..row * width + even_width]);
    }
    let chroma_width = width / 2;
    for row in 0..even_height / 2 {
        for column in 0..even_width / 2 {
            nv12.push(u[row * chroma_width + column]);
            nv12.push(v[row * chroma_width + column]);
        }
    }
    Picture { width: even_width as u32, height: even_height as u32, nv12: Arc::new(nv12) }
}

/// A plane of `width` by `height` at half each way, each two by two averaged.
fn halve(plane: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (half_width, half_height) = (width / 2, height / 2);
    let mut out = Vec::with_capacity(half_width * half_height);
    for row in 0..half_height {
        for column in 0..half_width {
            let at = |r: usize, c: usize| u16::from(plane[r * width + c]);
            let sum = at(row * 2, column * 2) + at(row * 2, column * 2 + 1) + at(row * 2 + 1, column * 2) + at(row * 2 + 1, column * 2 + 1);
            out.push(((sum + 2) / 4) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_nv12_of_the_frame_at_most_640_wide() {
        let small = I420Frame::new(2, 2, vec![10, 20, 30, 40, 100, 200]).expect("a frame");
        let made = picture(&small);
        assert_eq!((made.width, made.height), (2, 2));
        assert_eq!(*made.nv12, vec![10, 20, 30, 40, 100, 200], "luma, then the chroma interleaved");
        let wide = I420Frame::colour_bars(1280, 720, 0);
        let made = picture(&wide);
        assert_eq!((made.width, made.height), (640, 360));
        assert_eq!(made.nv12.len(), 640 * 360 * 3 / 2);
        let bars = picture(&I420Frame::colour_bars(WIDTH, HEIGHT, 0));
        assert_eq!((bars.width, bars.height), (WIDTH, HEIGHT), "the camera's own size is kept");
    }

    #[test]
    fn a_screen_is_put_into_1280_by_720_with_borders_and_its_shape_kept() {
        // Already the size: kept as it is.
        let same = I420Frame::colour_bars(SCREEN_WIDTH, SCREEN_HEIGHT, 0);
        assert_eq!(letterbox(&same, SCREEN_WIDTH, SCREEN_HEIGHT), same);
        // A square screen: black bars left and right, the picture's centre in the middle.
        let square = I420Frame::new(4, 4, vec![100; 16 + 8]).expect("a frame");
        let boxed = letterbox(&square, 16, 8);
        assert_eq!((boxed.width, boxed.height), (16, 8));
        assert_eq!(boxed.data.len(), 16 * 8 * 3 / 2);
        let luma = |row: usize, column: usize| boxed.data[row * 16 + column];
        assert_eq!((luma(0, 0), luma(0, 15)), (16, 16), "borders are black");
        assert_eq!((luma(4, 7), luma(4, 8)), (100, 100), "the screen is in the middle");
        // A screen larger than the frame is scaled down, not cut.
        let wide = I420Frame::colour_bars(2560, 720, 0);
        let boxed = letterbox(&wide, SCREEN_WIDTH, SCREEN_HEIGHT);
        assert_eq!((boxed.width, boxed.height), (SCREEN_WIDTH, SCREEN_HEIGHT));
        assert_eq!(boxed.data[0], 16, "a border above it");
        assert!(boxed.data[(SCREEN_HEIGHT as usize / 2) * SCREEN_WIDTH as usize + 10] > 16, "and the screen's picture across the middle");
    }

    #[test]
    fn the_media_want_what_the_state_says_a_vanished_device_falling_back_to_the_default() {
        let mut state = State::opening("user", "Jane");
        state.devices.microphone.found = Some(vec![Found { id: "m2".to_owned(), name: "USB Headset".to_owned() }]);
        state.devices.microphone.chosen = Some("m2".to_owned());
        assert_eq!(Want::of(&state).microphone, (Some("m2".to_owned()), true));
        state.devices.microphone.found = Some(vec![Found { id: "m1".to_owned(), name: "Built-in".to_owned() }]);
        assert_eq!(Want::of(&state).microphone, (None, true), "the headset is gone: the system's default, the choice kept");
        assert_eq!(state.devices.microphone.chosen.as_deref(), Some("m2"));
        state.devices.speakers.found = None;
        assert_eq!(Want::of(&state).speakers, (None, false), "an app that never listed them says nothing");
    }

    /// A platform that records what it is asked.
    #[derive(Default)]
    struct Recording {
        told: Mutex<Vec<String>>,
        watch: Mutex<Option<Arc<Watch>>>,
    }

    impl Devices for Recording {
        fn watch(&self, watch: Arc<Watch>) {
            self.told.lock().unwrap().push("watch".to_owned());
            *self.watch.lock().unwrap() = Some(watch);
        }
        fn unwatch(&self) {
            self.told.lock().unwrap().push("unwatch".to_owned());
        }
        fn start(&self, _feed: Arc<Feed>) {}
        fn microphone(&self, _id: Option<String>) {}
        fn speakers(&self, _id: Option<String>) {}
        fn camera(&self, _on: bool, _id: Option<String>) {}
        fn share(&self, _on: bool) {}
        fn stop(&self) {}
    }

    struct Runs;
    impl cera_core::meeting::Control for Runs {
        fn act(&self, _act: Act) {}
    }

    struct Opens(Mutex<Option<cera_core::meeting::Publisher>>);
    impl Host for Opens {
        fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
            let (key, publisher) = meetings.add(link, State::opening(account, "Jane"), Arc::new(Runs));
            *self.0.lock().unwrap() = Some(publisher);
            key
        }
    }

    #[tokio::test]
    async fn the_devices_are_followed_from_the_lobby_to_the_end_and_what_they_tell_is_the_meetings() {
        let platform = Arc::new(Recording::default());
        let opens = Arc::new(Opens(Mutex::default()));
        let host = following(Arc::clone(&opens) as Arc<dyn Host>, Arc::clone(&platform) as Arc<dyn Devices>, tokio::runtime::Handle::current());
        let meetings = Meetings::new(Some(host));
        let link = Link::read("https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1").expect("a link");
        let key = meetings.open("user", link).expect("opened");
        let publisher = opens.0.lock().unwrap().take().expect("registered");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(platform.told.lock().unwrap().is_empty(), "nothing is listed while the meeting is being opened");
        publisher.update(|state| state.phase = Phase::Lobby);
        let watch = loop {
            if let Some(watch) = platform.watch.lock().unwrap().clone() {
                break watch;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        watch.found(DeviceKind::Microphone, vec![Found { id: "m1".to_owned(), name: "Built-in Microphone".to_owned() }]);
        watch.trouble(DeviceKind::Camera, Some(Trouble::Missing));
        let state = meetings.watch(&key).expect("followed");
        assert_eq!(state.borrow().devices.microphone.found.as_ref().map(Vec::len), Some(1), "what the platform found is the meeting's");
        assert_eq!(state.borrow().devices.camera.trouble, Some(Trouble::Missing));
        publisher.update(|state| state.phase = Phase::Ended(cera_core::meeting::Ending::Left));
        loop {
            if platform.told.lock().unwrap().len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(*platform.told.lock().unwrap(), vec!["watch".to_owned(), "unwatch".to_owned()]);
    }

    #[test]
    fn halving_averages_each_square() {
        assert_eq!(halve(&[0, 4, 8, 12], 2, 2), vec![6]);
        assert_eq!(halve(&[1, 1, 3, 3, 1, 1, 3, 3], 4, 2), vec![1, 3]);
    }
}
