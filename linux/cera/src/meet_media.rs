//! A meeting's microphone, speakers, camera and screen share on GNOME (the feature `meet`), through GStreamer as Vox
//! Nubis's call window has them (PipeWire or PulseAudio underneath), on the meeting's room (`cera_call::Room`), which
//! seals every frame before it goes and opens every frame that comes. Each device is the system's default or the one the
//! person chose (`crate::meet_devices`; the meeting's state says which, and a device chosen, plugged in or taken out
//! starts that device again), and the camera and the share run only while the state says they are on:
//! - the microphone: 48 kHz mono in 10 ms frames, cleaned by RNNoise and made Opus (`cera_call::audio`), sent while
//!   not muted (the room sends nothing muted);
//! - the speakers: each remote voice's Opus packets decoded (`PlaybackStream`) and mixed every 10 ms;
//! - the camera, only while the person's camera is on (its light off otherwise): I420 at 640 by 360, VP8 by libvpx,
//!   a keyframe first and whenever the room says a receiver asked for one; its picture shown on the person's own tile;
//! - the screen, while the person shares it: the ScreenCast portal's stream (`crate::meet_screen`) scaled to 1280 by 720
//!   at 10 frames a second, VP8 by libvpx, sent by the room as a video track of its own; a small picture of it on the
//!   person's own screen tile;
//! - the others' cameras and screens: each remote video track's opened frames (`ReceivedFrame`) decoded by libvpx
//!   (`cera_call::video::FrameDecoder`: from a keyframe, and after a loss from the next), shown on their tiles.
//!
//! Nothing here asks Proton or anyone: the room's one WebSocket and its connections carry it all.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cera_call::audio::{CapturePipeline, FRAME, PlaybackStream, RnNoise, SAMPLE_RATE};
use cera_call::codecs::VideoCodec;
use cera_call::video::{EncoderSettings, FrameDecoder, I420Frame, VpxEncoder};
use cera_call::{OutgoingVideo, Room, RoomEvent, Source};
use cera_core::meeting::{Act, Meetings, Share, State};
use cera_wire::meeting::{DeviceKind, ShareReport, Trouble};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gtk::{gdk, glib};
use tokio::sync::mpsc;

use crate::meet_devices::{self, Origin};
use crate::meet_screen::{self, ScreenShare};

/// The camera's size and pace, as the room announces it (`RoomOptions::default`).
const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const FPS: u32 = 15;

/// How long a screen share may wait for its track to be up before it is given up as failed.
const SHARE_PATIENCE: Duration = Duration::from_secs(20);

/// A picture for a tile: whose ("me" for the person's own camera, `screen/<id>` for a screen), and its RGB.
struct Shown {
    id: String,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl Shown {
    fn gone(id: impl Into<String>) -> Self {
        Self { id: id.into(), width: 0, height: 0, rgb: Vec::new() }
    }
}

/// What the meeting's room hands the window (`cera_meet::live::RoomCalls`' media sink): taken to the main loop, where
/// the media start.
pub fn sink() -> cera_meet::live::MediaSink {
    let (to_main, from_room) = async_channel::unbounded::<(Arc<Room>, mpsc::UnboundedReceiver<RoomEvent>)>();
    glib::spawn_future_local(async move {
        while let Ok((room, events)) = from_room.recv().await {
            start(room, events);
        }
    });
    Arc::new(move |room, events| {
        let _ = to_main.send_blocking((room, events));
    })
}

/// A pipeline that stops when it is dropped, with what it needs kept alive beside it: the bus watch that tells the
/// meeting of its errors, the portal's remote a camera reads from.
struct Live {
    pipeline: gst::Pipeline,
    _watch: Option<gst::bus::BusWatchGuard>,
    _remote: Option<OwnedFd>,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// One device's running pipeline, and what it was started for: the device and whether the computer had any, so a
/// failed start is tried again when the person chooses another or one is plugged in, and not at every change.
struct Slot {
    started_for: Option<(bool, Option<String>, bool)>,
    live: Option<Live>,
}

impl Slot {
    fn new() -> Self {
        Self { started_for: None, live: None }
    }
}

/// A screen being shared: its pipeline, and the portal's stream behind it.
struct Sharing {
    _live: Live,
    _share: ScreenShare,
    preview: String,
}

/// What the meeting's state asks of the media now.
#[derive(Clone, PartialEq)]
struct Want {
    microphone: (Option<String>, bool),
    speakers: (Option<String>, bool),
    camera: (bool, Option<String>, bool),
    share: Share,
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

/// The meeting's media, on the main loop: what runs, and what it needs to run.
struct Media {
    room: Arc<Room>,
    runtime: tokio::runtime::Handle,
    pictures: async_channel::Sender<Shown>,
    meetings: Meetings,
    key: String,
    /// The speakers' source now, where the mixer pushes; none between two devices.
    speaker_in: Arc<Mutex<Option<gst_app::AppSrc>>>,
    stopped: Arc<AtomicBool>,
    microphone: RefCell<Slot>,
    speakers: RefCell<Slot>,
    camera: RefCell<Slot>,
    sharing: RefCell<Option<Sharing>>,
    /// The ScreenCast portal's chooser is open, or its stream starting.
    choosing: RefCell<bool>,
}

/// Starts the meeting's media on `room`, following its `events` until it ends.
fn start(room: Arc<Room>, events: mpsc::UnboundedReceiver<RoomEvent>) {
    let runtime = crate::tasks::runtime().handle().clone();
    let streams: Arc<Mutex<HashMap<String, PlaybackStream>>> = Arc::default();
    let speaker_in: Arc<Mutex<Option<gst_app::AppSrc>>> = Arc::default();
    let stopped = Arc::new(AtomicBool::new(false));
    mix(&runtime, Arc::clone(&speaker_in), Arc::clone(&streams), Arc::clone(&stopped));
    let (pictures, shown) = async_channel::unbounded::<Shown>();
    glib::spawn_future_local(async move {
        while let Ok(picture) = shown.recv().await {
            let Some(window) = crate::meet_window::current() else { continue };
            if picture.rgb.is_empty() {
                window.forget_picture(&picture.id);
                continue;
            }
            let bytes = glib::Bytes::from_owned(picture.rgb);
            let texture = gdk::MemoryTexture::new(picture.width as i32, picture.height as i32, gdk::MemoryFormat::R8g8b8, &bytes, picture.width as usize * 3);
            window.show_picture(&picture.id, texture.upcast());
        }
    });
    let (over, done) = async_channel::bounded::<()>(1);
    let meetings = crate::meeting::meetings();
    if let Some(key) = meetings.open_keys().first().cloned()
        && let Some(state) = meetings.watch(&key)
    {
        let media = Rc::new(Media {
            room: Arc::clone(&room),
            runtime: runtime.clone(),
            pictures: pictures.clone(),
            meetings,
            key,
            speaker_in,
            stopped: Arc::clone(&stopped),
            microphone: RefCell::new(Slot::new()),
            speakers: RefCell::new(Slot::new()),
            camera: RefCell::new(Slot::new()),
            sharing: RefCell::new(None),
            choosing: RefCell::new(false),
        });
        glib::spawn_future_local(follow(media, state, done));
    }
    runtime.spawn(async move {
        heard(events, streams, pictures).await;
        stopped.store(true, Ordering::Relaxed);
        over.close();
    });
}

/// The media follow the meeting's state: each device started, and started again when the person chooses another or one
/// comes or goes, the camera while it is on, the screen while it is shared; all stopped as it ends.
async fn follow(media: Rc<Media>, mut state: tokio::sync::watch::Receiver<Arc<State>>, done: async_channel::Receiver<()>) {
    loop {
        let want = Want::of(&state.borrow_and_update());
        if want.ended || media.stopped.load(Ordering::Relaxed) {
            media.stop();
            return;
        }
        media.follow(&want).await;
        let changed = Box::pin(state.changed());
        let over = Box::pin(done.recv());
        match futures::future::select(changed, over).await {
            futures::future::Either::Left((Ok(()), _)) => {}
            _ => {
                media.stop();
                return;
            }
        }
    }
}

impl Media {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.microphone.borrow_mut().live = None;
        self.speakers.borrow_mut().live = None;
        self.camera.borrow_mut().live = None;
        self.speaker_in.lock().unwrap_or_else(PoisonError::into_inner).take();
        if self.sharing.borrow_mut().take().is_some() {
            self.room.stop_screen();
        }
    }

    fn trouble(&self, kind: DeviceKind, trouble: Option<Trouble>) {
        self.meetings.act(&self.key, Act::Trouble { kind, trouble });
    }

    async fn follow(self: &Rc<Self>, want: &Want) {
        self.follow_microphone(want);
        self.follow_speakers(want);
        self.follow_camera(want).await;
        self.follow_share(want);
    }

    fn follow_microphone(&self, want: &Want) {
        let for_ = (true, want.microphone.0.clone(), want.microphone.1);
        let mut slot = self.microphone.borrow_mut();
        if slot.started_for.as_ref() == Some(&for_) {
            return;
        }
        slot.started_for = Some(for_);
        slot.live = None;
        match microphone(meet_devices::source(DeviceKind::Microphone, want.microphone.0.as_deref()), &self.room, &self.runtime) {
            Ok(pipeline) => {
                let watch = meet_devices::tell_trouble(&pipeline, &self.meetings, &self.key, DeviceKind::Microphone);
                slot.live = Some(Live { pipeline, _watch: watch, _remote: None });
                self.trouble(DeviceKind::Microphone, None);
            }
            Err(why) => {
                tracing::warn!("the microphone did not start: {why}");
                self.trouble(DeviceKind::Microphone, Some(Trouble::Failed));
            }
        }
    }

    fn follow_speakers(&self, want: &Want) {
        let for_ = (true, want.speakers.0.clone(), want.speakers.1);
        let mut slot = self.speakers.borrow_mut();
        if slot.started_for.as_ref() == Some(&for_) {
            return;
        }
        slot.started_for = Some(for_);
        slot.live = None;
        self.speaker_in.lock().unwrap_or_else(PoisonError::into_inner).take();
        match speakers(meet_devices::source(DeviceKind::Speakers, want.speakers.0.as_deref())) {
            Ok((pipeline, source)) => {
                let watch = meet_devices::tell_trouble(&pipeline, &self.meetings, &self.key, DeviceKind::Speakers);
                *self.speaker_in.lock().unwrap_or_else(PoisonError::into_inner) = Some(source);
                slot.live = Some(Live { pipeline, _watch: watch, _remote: None });
                self.trouble(DeviceKind::Speakers, None);
            }
            Err(why) => {
                tracing::warn!("the speakers did not start: {why}");
                self.trouble(DeviceKind::Speakers, Some(Trouble::Failed));
            }
        }
    }

    /// The camera runs only while the person's camera is on in the meeting (its light off otherwise).
    async fn follow_camera(&self, want: &Want) {
        let for_ = want.camera.clone();
        if self.camera.borrow().started_for.as_ref().map(|(on, id, any)| (*on, id.clone(), *any)) == Some(for_.clone()) {
            return;
        }
        {
            let mut slot = self.camera.borrow_mut();
            slot.started_for = Some(for_.clone());
            if slot.live.take().is_some() {
                let _ = self.pictures.try_send(Shown::gone("me"));
            }
        }
        let (on, chosen, _) = for_;
        if !on {
            self.trouble(DeviceKind::Camera, None);
            return;
        }
        let started = self.start_camera(chosen.as_deref()).await;
        match started {
            Ok(live) => {
                // Only if the person did not turn it off or choose again while the portal's question was open.
                let mut slot = self.camera.borrow_mut();
                if slot.started_for.as_ref() == Some(&want.camera) {
                    slot.live = Some(live);
                    drop(slot);
                    self.trouble(DeviceKind::Camera, None);
                }
            }
            Err(trouble) => {
                tracing::warn!("the camera did not start: {trouble:?}");
                self.trouble(DeviceKind::Camera, Some(trouble));
            }
        }
    }

    async fn start_camera(&self, chosen: Option<&str>) -> Result<Live, Trouble> {
        let (origin, remote) = if cera_linux::portal::sandboxed() && !meet_devices::test_sources() {
            // In a Flatpak the Camera portal asks the person, the first time, and hands over what the camera sees.
            let remote = self.runtime.spawn(meet_devices::camera_portal()).await.map_err(|_| Trouble::Failed)??;
            // The cameras the portal holds are known now: told to the meeting, which words the picker from them.
            meet_devices::report(&self.meetings, &self.key);
            let element = meet_devices::portal_camera(&remote, chosen).map_err(|why| {
                tracing::warn!("the camera's portal stream did not open: {why}");
                Trouble::Failed
            })?;
            (Origin::Element(element), Some(remote))
        } else {
            (meet_devices::source(DeviceKind::Camera, chosen), None)
        };
        let pipeline = camera(origin, &self.room, &self.runtime, &self.pictures).map_err(|why| {
            tracing::warn!("the camera did not start: {why}");
            Trouble::Failed
        })?;
        let watch = meet_devices::tell_trouble(&pipeline, &self.meetings, &self.key, DeviceKind::Camera);
        Ok(Live { pipeline, _watch: watch, _remote: remote })
    }

    /// The screen is asked for through the portal when the state says so, and stopped when it says it is over.
    fn follow_share(self: &Rc<Self>, want: &Want) {
        match want.share {
            Share::Choosing => {
                if *self.choosing.borrow() || self.sharing.borrow().is_some() {
                    return;
                }
                *self.choosing.borrow_mut() = true;
                let media = Rc::clone(self);
                let me = want.me.clone();
                glib::spawn_future_local(async move {
                    let chosen = media.runtime.spawn(meet_screen::choose()).await.unwrap_or(Err(Trouble::Failed));
                    *media.choosing.borrow_mut() = false;
                    media.chose(chosen, me);
                });
            }
            Share::On | Share::Off => {
                if want.share == Share::Off
                    && let Some(sharing) = self.sharing.borrow_mut().take()
                {
                    let _ = self.pictures.try_send(Shown::gone(sharing.preview.clone()));
                    self.room.stop_screen();
                }
            }
        }
    }

    /// What the portal answered: the share starts, or the meeting is told why not.
    fn chose(self: &Rc<Self>, chosen: Result<Option<ScreenShare>, Trouble>, me: Option<String>) {
        let still_wanted = self.meetings.watch(&self.key).is_some_and(|state| state.borrow().share == Share::Choosing);
        let report = |report| {
            self.meetings.act(&self.key, Act::Shared(report));
        };
        let mut share = match chosen {
            Ok(Some(share)) => share,
            Ok(None) => return report(ShareReport::Cancelled),
            Err(Trouble::Refused) => return report(ShareReport::Refused),
            Err(_) => return report(ShareReport::Failed),
        };
        if !still_wanted {
            // The person stopped it while the chooser was open: nothing is shared.
            return;
        }
        let preview = format!("screen/{}", me.as_deref().unwrap_or("me"));
        match screen(&share, &self.room, &self.runtime, &self.pictures, &self.meetings, &self.key, &preview) {
            Ok(pipeline) => {
                if let Some(closed) = share.take_closed() {
                    let (meetings, key) = (self.meetings.clone(), self.key.clone());
                    self.runtime.spawn(async move {
                        if closed.await.is_ok() {
                            meetings.act(&key, Act::Shared(ShareReport::Ended));
                        }
                    });
                }
                *self.sharing.borrow_mut() = Some(Sharing { _live: Live { pipeline, _watch: None, _remote: None }, _share: share, preview });
            }
            Err(why) => {
                tracing::warn!("the screen share did not start: {why}");
                report(ShareReport::Failed);
            }
        }
    }
}

/// The microphone: GStreamer's frames cut into 10 ms, made Opus and sent by the room.
fn microphone(origin: Origin, room: &Arc<Room>, runtime: &tokio::runtime::Handle) -> Result<gst::Pipeline, String> {
    let pipeline = meet_devices::pipeline(
        origin,
        &format!("audioconvert ! audioresample ! audio/x-raw,format=F32LE,rate={SAMPLE_RATE},channels=1,layout=interleaved ! appsink name=out sync=false max-buffers=20 drop=true"),
        true,
    )?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    let (frames, mut taken) = mpsc::unbounded_channel::<Vec<f32>>();
    let pending = Mutex::new(Vec::<f32>::with_capacity(FRAME * 2));
    out.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                let mut pending = pending.lock().unwrap_or_else(PoisonError::into_inner);
                pending.extend(map.as_slice().as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)));
                while pending.len() >= FRAME {
                    let frame: Vec<f32> = pending.drain(..FRAME).collect();
                    if frames.send(frame).is_err() {
                        return Err(gst::FlowError::Eos);
                    }
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let room = Arc::clone(room);
    runtime.spawn(async move {
        let Ok(mut capture) = CapturePipeline::new(Box::new(RnNoise::default())) else { return };
        while let Some(frame) = taken.recv().await {
            if let Ok(Some(encoded)) = capture.push(&frame) {
                room.send_audio(&encoded.packet).await;
            }
        }
    });
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// The speakers: 10 ms frames pushed, played as they come.
fn speakers(origin: Origin) -> Result<(gst::Pipeline, gst_app::AppSrc), String> {
    let pipeline = meet_devices::pipeline(
        origin,
        &format!("appsrc name=in is-live=true do-timestamp=true format=time caps=audio/x-raw,format=F32LE,rate={SAMPLE_RATE},channels=1,layout=interleaved ! audioconvert ! audioresample"),
        false,
    )?;
    let source = pipeline.by_name("in").and_then(|source| source.downcast::<gst_app::AppSrc>().ok()).ok_or("no source")?;
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok((pipeline, source))
}

/// Every 10 ms, each voice's next frame mixed and played; nothing when no one speaks. The speakers' source may change
/// under it, as the person chooses other speakers.
fn mix(runtime: &tokio::runtime::Handle, source: Arc<Mutex<Option<gst_app::AppSrc>>>, streams: Arc<Mutex<HashMap<String, PlaybackStream>>>, stopped: Arc<AtomicBool>) {
    runtime.spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(10));
        loop {
            ticker.tick().await;
            if stopped.load(Ordering::Relaxed) {
                return;
            }
            let mixed = {
                let mut streams = streams.lock().unwrap_or_else(PoisonError::into_inner);
                let mut mixed: Option<Vec<f32>> = None;
                for stream in streams.values_mut() {
                    if let Some(frame) = stream.pop() {
                        let sum = mixed.get_or_insert_with(|| vec![0.0; FRAME]);
                        for (into, sample) in sum.iter_mut().zip(frame) {
                            *into += sample;
                        }
                    }
                }
                mixed
            };
            let Some(mixed) = mixed else { continue };
            let bytes: Vec<u8> = mixed.iter().flat_map(|sample| sample.clamp(-1.0, 1.0).to_le_bytes()).collect();
            if let Some(source) = source.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                let _ = source.push_buffer(gst::Buffer::from_slice(bytes));
            }
        }
    });
}

/// The camera: I420 frames made VP8 and sent by the room, and each shown on the person's own tile.
fn camera(origin: Origin, room: &Arc<Room>, runtime: &tokio::runtime::Handle, pictures: &async_channel::Sender<Shown>) -> Result<gst::Pipeline, String> {
    let pipeline = meet_devices::pipeline(
        origin,
        &format!("videoconvert ! videoscale ! videorate ! video/x-raw,format=I420,width={WIDTH},height={HEIGHT},framerate={FPS}/1,pixel-aspect-ratio=1/1 ! appsink name=out sync=false max-buffers=2 drop=true"),
        true,
    )?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    let (frames, mut taken) = mpsc::channel::<I420Frame>(2);
    out.set_callbacks(i420_callbacks(WIDTH, HEIGHT, frames));
    let (room, pictures) = (Arc::clone(room), pictures.clone());
    runtime.spawn(async move {
        let settings = EncoderSettings { width: WIDTH, height: HEIGHT, bitrate_kbps: 600, fps: FPS };
        let Ok(mut encoder) = VpxEncoder::new(VideoCodec::Vp8, &settings) else { return };
        let mut first = true;
        while let Some(frame) = taken.recv().await {
            let keyframe = std::mem::take(&mut first) || room.keyframe_wanted();
            if let Ok(encoded) = encoder.encode(&frame, keyframe) {
                for one in encoded {
                    let size = Some((WIDTH as u16, HEIGHT as u16));
                    room.send_video(OutgoingVideo { data: &one.data, keyframe: one.keyframe, size }).await;
                }
            }
            let _ = pictures.try_send(Shown { id: "me".to_owned(), width: frame.width, height: frame.height, rgb: rgb(&frame) });
        }
    });
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// An appsink's callbacks that hand I420 frames of `width` by `height` on, dropping when the encoder is behind.
fn i420_callbacks(width: u32, height: u32, frames: mpsc::Sender<I420Frame>) -> gst_app::AppSinkCallbacks {
    gst_app::AppSinkCallbacks::builder()
        .new_sample(move |sink| {
            let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
            let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
            let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
            let wanted = I420Frame::byte_len(width, height);
            if let Some(data) = map.as_slice().get(..wanted)
                && let Ok(frame) = I420Frame::new(width, height, data.to_vec())
            {
                let _ = frames.try_send(frame);
            }
            Ok(gst::FlowSuccess::Ok)
        })
        .build()
}

/// The screen share: the portal's stream scaled into 1280 by 720 (borders where the screen is another shape), made VP8
/// and sent by the room as its own track. The first frame, and one whenever a receiver asks, is a keyframe; the
/// meeting is told the share started with the first frame that went, and that it failed if none did in time. A small
/// picture of it goes to the person's own screen tile.
fn screen(
    share: &ScreenShare,
    room: &Arc<Room>,
    runtime: &tokio::runtime::Handle,
    pictures: &async_channel::Sender<Shown>,
    meetings: &Meetings,
    key: &str,
    preview: &str,
) -> Result<gst::Pipeline, String> {
    gst::init().map_err(|error| error.to_string())?;
    let (width, height, fps) = (meet_screen::WIDTH, meet_screen::HEIGHT, meet_screen::FPS);
    let description = format!(
        "{} ! videorate ! videoconvert ! videoscale add-borders=true ! video/x-raw,format=I420,width={width},height={height},pixel-aspect-ratio=1/1,framerate={fps}/1 ! appsink name=out sync=false max-buffers=2 drop=true",
        share.source()
    );
    let pipeline = gst::parse::launch(&description).map_err(|error| error.to_string())?.downcast::<gst::Pipeline>().map_err(|_| "not a pipeline".to_owned())?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    let (frames, mut taken) = mpsc::channel::<I420Frame>(2);
    out.set_callbacks(i420_callbacks(width, height, frames));
    let (room, pictures, meetings, key, preview) = (Arc::clone(room), pictures.clone(), meetings.clone(), key.to_owned(), preview.to_owned());
    runtime.spawn(async move {
        let begun = Instant::now();
        while !room.start_screen((width, height)) {
            if begun.elapsed() > SHARE_PATIENCE {
                meetings.act(&key, Act::Shared(ShareReport::Failed));
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let settings = EncoderSettings { width, height, bitrate_kbps: 1500, fps };
        let Ok(mut encoder) = VpxEncoder::new(VideoCodec::Vp8, &settings) else {
            meetings.act(&key, Act::Shared(ShareReport::Failed));
            return;
        };
        let (mut first, mut told, mut count) = (true, false, 0u32);
        while let Some(frame) = taken.recv().await {
            let keyframe = first || room.screen_keyframe_wanted();
            if let Ok(encoded) = encoder.encode(&frame, keyframe) {
                for one in encoded {
                    let size = Some((width as u16, height as u16));
                    if room.send_screen(OutgoingVideo { data: &one.data, keyframe: one.keyframe, size }).await {
                        // A keyframe went: the receivers can start from it.
                        first = false;
                        if !told {
                            told = true;
                            meetings.act(&key, Act::Shared(ShareReport::Started));
                        }
                    }
                }
            }
            if !told && begun.elapsed() > SHARE_PATIENCE {
                meetings.act(&key, Act::Shared(ShareReport::Failed));
                return;
            }
            count += 1;
            if count % 3 == 0 {
                let small = halve(&frame);
                let _ = pictures.try_send(Shown { id: preview.clone(), width: small.width, height: small.height, rgb: rgb(&small) });
            }
        }
    });
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// A picture at half its size in each direction, by taking every other pixel: the share's preview, cheap to make.
fn halve(frame: &I420Frame) -> I420Frame {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let (luma, chroma_width, chroma_height) = (width * height, width / 2, height / 2);
    let chroma = chroma_width * chroma_height;
    let mut out = Vec::with_capacity(luma / 4 + chroma / 2);
    let plane = |data: &[u8], plane_width: usize, plane_height: usize, out: &mut Vec<u8>| {
        for row in (0..plane_height - plane_height % 2).step_by(2) {
            for column in (0..plane_width - plane_width % 2).step_by(2) {
                out.push(data[row * plane_width + column]);
            }
        }
    };
    let (y_plane, rest) = frame.data.split_at(luma);
    let (u_plane, v_plane) = rest.split_at(chroma);
    plane(y_plane, width, height, &mut out);
    plane(u_plane, chroma_width, chroma_height, &mut out);
    plane(v_plane, chroma_width, chroma_height, &mut out);
    I420Frame::new((width / 2) as u32, (height / 2) as u32, out).unwrap_or_else(|_| frame.clone())
}

/// What the room tells, followed until it ends: voices into their streams, cameras and screens decoded onto their
/// tiles, who is who (a track names its participant by LiveKit's ID, a tile by their identity; a screen's tile is
/// `screen/<identity>`).
async fn heard(mut events: mpsc::UnboundedReceiver<RoomEvent>, streams: Arc<Mutex<HashMap<String, PlaybackStream>>>, pictures: async_channel::Sender<Shown>) {
    let mut identities: HashMap<String, String> = HashMap::new();
    let mut screens: HashSet<String> = HashSet::new();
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
                let _ = pictures.send(Shown::gone(format!("screen/{identity}"))).await;
                let _ = pictures.send(Shown::gone(identity)).await;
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
                if decoders.get(&key).is_none_or(|decoder| decoder.codec() != frame.codec)
                    && let Ok(decoder) = FrameDecoder::new(frame.codec)
                {
                    decoders.insert(key.clone(), decoder);
                }
                let Some(decoder) = decoders.get_mut(&key) else { continue };
                let id = tile(&identities, &screens, &track.participant, &track.track);
                for picture in decoder.push(&frame) {
                    let _ = pictures.try_send(Shown { id: id.clone(), width: picture.width, height: picture.height, rgb: rgb(&picture) });
                }
            }
            RoomEvent::TrackEnded { track } => {
                let key = format!("{}|{}", track.participant, track.track);
                streams.lock().unwrap_or_else(PoisonError::into_inner).remove(&key);
                if decoders.remove(&key).is_some() {
                    let id = tile(&identities, &screens, &track.participant, &track.track);
                    screens.remove(&track.track);
                    let _ = pictures.send(Shown::gone(id)).await;
                }
            }
            RoomEvent::Left { .. } => break,
            _ => {}
        }
    }
}

/// An I420 picture as packed RGB (BT.601, limited range, as cameras and libvpx write it).
fn rgb(frame: &I420Frame) -> Vec<u8> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let (luma, chroma) = (width * height, (width / 2) * (height / 2));
    let (y_plane, rest) = frame.data.split_at(luma);
    let (u_plane, v_plane) = rest.split_at(chroma);
    let mut out = Vec::with_capacity(luma * 3);
    for row in 0..height {
        for column in 0..width {
            let y = f32::from(y_plane[row * width + column]) - 16.0;
            let at = (row / 2) * (width / 2) + column / 2;
            let (u, v) = (f32::from(u_plane[at]) - 128.0, f32::from(v_plane[at]) - 128.0);
            let c = 1.164 * y;
            out.push((c + 1.596 * v).clamp(0.0, 255.0) as u8);
            out.push((c - 0.392 * u - 0.813 * v).clamp(0.0, 255.0) as u8);
            out.push((c + 2.017 * u).clamp(0.0, 255.0) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_stays_grey_and_colour_bars_keep_their_colours() {
        let grey = I420Frame::new(2, 2, vec![126, 126, 126, 126, 128, 128]).expect("a frame");
        let pixels = rgb(&grey);
        assert_eq!(pixels.len(), 12);
        assert!(pixels.iter().all(|&value| (125..=130).contains(&value)), "{pixels:?}");
        let bars = I420Frame::colour_bars(64, 16, 0);
        let pixels = rgb(&bars);
        assert_eq!(pixels.len(), 64 * 16 * 3);
    }
}
