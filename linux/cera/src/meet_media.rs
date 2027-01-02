//! GNOME's devices for a meeting (the feature `meet`): the microphone, speakers, camera and screen share, through
//! GStreamer as Vox Nubis's call window has them (PipeWire or PulseAudio underneath) and the portals, given to
//! `cera_meet::media` as its [`Devices`], the same loop the Mac's core process runs on its own (ARCHITECTURE.md,
//! "Proton Meet natively"). What is done between the devices and the room is `cera_meet::media`'s: the microphone's
//! 10 ms frames through AEC3 and RNNoise (each as Preferences says, [`processing`]) and Opus, the voices decoded and
//! mixed, the camera and the screen encoded on the probe's encoders ([`crate::meet_video`], the GPU's where they work,
//! else libvpx's VP8), every remote track decoded to a picture, and which device each kind uses, followed from the
//! meeting's state. This module only lists what GNOME has ([`crate::meet_devices`]), runs what it is told and tells
//! what goes wrong:
//! - the microphone: `pulsesrc` of the chosen device's node, else the system's default, 48 kHz mono, its samples given
//!   to [`Feed::microphone`];
//! - the speakers: [`Feed::speakers`]'s next 10 ms pushed to the chosen speakers every 10 ms;
//! - the camera, only while the person's camera is on (its light off otherwise): I420 at 640 by 360 at 15 frames a
//!   second given to [`Feed::camera`]; in a Flatpak the Camera portal's remote, asked when the camera turns on;
//! - the screen, when the person shares it: the ScreenCast portal's chooser (`crate::meet_screen`), then its PipeWire
//!   stream scaled into 1280 by 720 at 10 frames a second with borders, given to [`Feed::screen`]; the portal's Closed
//!   signal is the share ended from outside;
//! - the pictures: the core's ([`cera_core::meeting::Pictures`], NV12 of each tile's latest), made into a texture for
//!   the meeting's window ([`show_pictures`]).
//!
//! Every call of [`Devices`] returns at once and the devices live on GTK's main loop, where GStreamer's bus watches,
//! the portals' answers and the window are; each call is passed there in its order. A device that fails while running
//! (an unplugged camera, a refused sound server) is told as its `Trouble`, once, and started again only when the choice
//! or the list changes. In a build of one's own, `CERA_MEET_TEST_SOURCES` makes GStreamer's test tones and patterns the
//! devices (`crate::meet_devices`). Nothing here asks Proton or anyone: the room's one WebSocket carries it all.

use std::cell::RefCell;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_call::audio::{EchoCancellation, FRAME, Processing, SAMPLE_RATE};
use cera_call::video::I420Frame;
use cera_core::meeting::{Meetings, Picture};
use cera_meet::media::{Devices, Feed, HEIGHT, FPS, WIDTH, Watch};
use cera_wire::meeting::{DeviceKind, ShareReport, Trouble};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gtk::{gdk, glib};

use crate::meet_devices::{self, Origin, Watching};
use crate::meet_screen::{self, ScreenShare};

/// GNOME's devices, for `cera_meet::media::sink` and `following`.
pub fn devices(runtime: tokio::runtime::Handle) -> Arc<dyn Devices> {
    Arc::new(Gnome(Arc::new(Shared {
        runtime,
        watch: Mutex::default(),
        feed: Mutex::default(),
        microphone: Mutex::default(),
        speakers: Mutex::default(),
        speaker_in: Arc::default(),
        stopped: Arc::new(AtomicBool::new(true)),
        share_wanted: AtomicBool::new(false),
    })))
}

/// What is known on every thread: what the media were told, and what they need to run.
struct Shared {
    runtime: tokio::runtime::Handle,
    /// What tells the meeting of the devices and the share, from the lobby on.
    watch: Mutex<Option<Arc<Watch>>>,
    /// What takes the microphone's and camera's frames, while the media run.
    feed: Mutex<Option<Arc<Feed>>>,
    /// The devices asked for: none is the system's default.
    microphone: Mutex<Option<String>>,
    speakers: Mutex<Option<String>>,
    /// The speakers' source now, where the mixer pushes; none between two devices.
    speaker_in: Arc<Mutex<Option<gst_app::AppSrc>>>,
    stopped: Arc<AtomicBool>,
    /// The person's screen share is on (the chooser open, or its stream running).
    share_wanted: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn trouble(&self, kind: DeviceKind, trouble: Option<Trouble>) {
        if let Some(watch) = locked(&self.watch).as_ref() {
            watch.trouble(kind, trouble);
        }
    }

    fn shared(&self, report: ShareReport) {
        if let Some(watch) = locked(&self.watch).as_ref() {
            watch.shared(report);
        }
    }
}

struct Gnome(Arc<Shared>);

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

/// A screen being shared: its pipeline, and the portal's stream behind it.
struct Sharing {
    _live: Live,
    _share: ScreenShare,
}

/// What runs, on the main loop.
#[derive(Default)]
struct Local {
    watching: Option<Watching>,
    microphone: Option<Live>,
    speakers: Option<Live>,
    camera: Option<Live>,
    /// Counts each change of the camera, so a start the portal's question kept waiting is dropped if the person has
    /// turned it off or chosen again meanwhile.
    camera_change: u64,
    sharing: Option<Sharing>,
    /// The ScreenCast portal's chooser is open, or its stream starting.
    choosing: bool,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::default();
}

/// Passes `then` to the main loop, in the order it was asked.
fn on_main(then: impl FnOnce() + Send + 'static) {
    glib::MainContext::default().invoke(then);
}

impl Devices for Gnome {
    fn watch(&self, watch: Arc<Watch>) {
        let shared = Arc::clone(&self.0);
        *locked(&shared.watch) = Some(Arc::clone(&watch));
        on_main(move || {
            let watching = meet_devices::watch(watch);
            if let Some(old) = LOCAL.with_borrow_mut(|local| std::mem::replace(&mut local.watching, watching)) {
                old.stop();
            }
        });
    }

    fn unwatch(&self) {
        on_main(|| {
            if let Some(watching) = LOCAL.with_borrow_mut(|local| local.watching.take()) {
                watching.stop();
            }
        });
    }

    fn start(&self, feed: Arc<Feed>) {
        let shared = Arc::clone(&self.0);
        *locked(&shared.feed) = Some(Arc::clone(&feed));
        shared.stopped.store(false, Ordering::Relaxed);
        mix(&shared, feed);
        on_main(move || {
            start_microphone(&shared);
            start_speakers(&shared);
        });
    }

    fn microphone(&self, id: Option<String>) {
        let shared = Arc::clone(&self.0);
        *locked(&shared.microphone) = id;
        on_main(move || start_microphone(&shared));
    }

    fn speakers(&self, id: Option<String>) {
        let shared = Arc::clone(&self.0);
        *locked(&shared.speakers) = id;
        on_main(move || start_speakers(&shared));
    }

    fn camera(&self, on: bool, id: Option<String>) {
        let shared = Arc::clone(&self.0);
        on_main(move || {
            let change = LOCAL.with_borrow_mut(|local| {
                local.camera = None;
                local.camera_change += 1;
                local.camera_change
            });
            if !on {
                shared.trouble(DeviceKind::Camera, None);
                return;
            }
            glib::spawn_future_local(start_camera(shared, id, change));
        });
    }

    fn share(&self, on: bool) {
        let shared = Arc::clone(&self.0);
        shared.share_wanted.store(on, Ordering::Relaxed);
        on_main(move || {
            if on {
                choose_screen(&shared);
            } else {
                // Dropped: the pipeline stops and the portal's session ends.
                let sharing = LOCAL.with_borrow_mut(|local| local.sharing.take());
                drop(sharing);
            }
        });
    }

    fn stop(&self) {
        let shared = Arc::clone(&self.0);
        shared.stopped.store(true, Ordering::Relaxed);
        shared.share_wanted.store(false, Ordering::Relaxed);
        locked(&shared.feed).take();
        on_main(move || {
            let (microphone, speakers, camera, sharing) = LOCAL.with_borrow_mut(|local| {
                local.camera_change += 1;
                (local.microphone.take(), local.speakers.take(), local.camera.take(), local.sharing.take())
            });
            locked(&shared.speaker_in).take();
            drop((microphone, speakers, camera, sharing));
        });
    }

    /// The probe's encoders and decoders (`crate::meet_video`), waited for if it is still running.
    fn video(&self) -> cera_meet::media::VideoCodecs {
        crate::meet_video::probe().codecs()
    }

    /// Preferences' Echo Cancellation and Noise Suppression as the call starts: AEC3 and RNNoise, each where on.
    fn processing(&self) -> Processing {
        processing(&crate::settings::on_disk())
    }
}

/// The microphone's processing from Cera's settings: AEC3 where Echo Cancellation is on, RNNoise where Noise
/// Suppression is (Vox Nubis's `call_window::processing`).
pub fn processing(settings: &cera_core::preferences::Preferences) -> Processing {
    let echo_cancellation = if settings.meet_echo_cancellation { EchoCancellation::Aec3 } else { EchoCancellation::Off };
    Processing { echo_cancellation, noise_suppression: settings.meet_noise_suppression }
}

/// The microphone, started again (or for the first time) for what is asked now; its trouble told once.
fn start_microphone(shared: &Arc<Shared>) {
    let Some(feed) = locked(&shared.feed).clone() else { return };
    let id = locked(&shared.microphone).clone();
    LOCAL.with_borrow_mut(|local| local.microphone = None);
    match microphone(meet_devices::source(DeviceKind::Microphone, id.as_deref()), feed) {
        Ok(pipeline) => {
            let watch = locked(&shared.watch).clone().and_then(|watch| meet_devices::tell_trouble(&pipeline, &watch, DeviceKind::Microphone));
            LOCAL.with_borrow_mut(|local| local.microphone = Some(Live { pipeline, _watch: watch, _remote: None }));
            shared.trouble(DeviceKind::Microphone, None);
        }
        Err(why) => {
            tracing::warn!("the microphone did not start: {why}");
            shared.trouble(DeviceKind::Microphone, Some(Trouble::Failed));
        }
    }
}

/// The speakers, as the microphone.
fn start_speakers(shared: &Arc<Shared>) {
    if locked(&shared.feed).is_none() {
        return;
    }
    let id = locked(&shared.speakers).clone();
    LOCAL.with_borrow_mut(|local| local.speakers = None);
    locked(&shared.speaker_in).take();
    match speakers(meet_devices::source(DeviceKind::Speakers, id.as_deref())) {
        Ok((pipeline, source)) => {
            let watch = locked(&shared.watch).clone().and_then(|watch| meet_devices::tell_trouble(&pipeline, &watch, DeviceKind::Speakers));
            *locked(&shared.speaker_in) = Some(source);
            LOCAL.with_borrow_mut(|local| local.speakers = Some(Live { pipeline, _watch: watch, _remote: None }));
            shared.trouble(DeviceKind::Speakers, None);
        }
        Err(why) => {
            tracing::warn!("the speakers did not start: {why}");
            shared.trouble(DeviceKind::Speakers, Some(Trouble::Failed));
        }
    }
}

/// The camera, which runs only while the person's camera is on in the meeting. `change` says which turn of it this is.
async fn start_camera(shared: Arc<Shared>, chosen: Option<String>, change: u64) {
    let started = camera_live(&shared, chosen.as_deref()).await;
    match started {
        Ok(live) => {
            // Only if the person did not turn it off or choose again while the portal's question was open.
            let kept = LOCAL.with_borrow_mut(|local| {
                let wanted = local.camera_change == change && !shared.stopped.load(Ordering::Relaxed);
                if wanted {
                    local.camera = Some(live);
                }
                wanted
            });
            if kept {
                shared.trouble(DeviceKind::Camera, None);
            }
        }
        Err(trouble) => {
            tracing::warn!("the camera did not start: {trouble:?}");
            if LOCAL.with_borrow(|local| local.camera_change == change) {
                shared.trouble(DeviceKind::Camera, Some(trouble));
            }
        }
    }
}

async fn camera_live(shared: &Arc<Shared>, chosen: Option<&str>) -> Result<Live, Trouble> {
    let feed = locked(&shared.feed).clone().ok_or(Trouble::Failed)?;
    let watch = locked(&shared.watch).clone();
    let (origin, remote) = if cera_linux::portal::sandboxed() && !meet_devices::test_sources() {
        // In a Flatpak the Camera portal asks the person, the first time, and hands over what the camera sees.
        let remote = shared.runtime.spawn(meet_devices::camera_portal()).await.map_err(|_| Trouble::Failed)??;
        // The cameras the portal holds are known now: told to the meeting, which words the picker from them.
        if let Some(watch) = &watch {
            meet_devices::report(watch);
        }
        let element = meet_devices::portal_camera(&remote, chosen).map_err(|why| {
            tracing::warn!("the camera's portal stream did not open: {why}");
            Trouble::Failed
        })?;
        (Origin::Element(element), Some(remote))
    } else {
        (meet_devices::source(DeviceKind::Camera, chosen), None)
    };
    let pipeline = camera(origin, feed).map_err(|why| {
        tracing::warn!("the camera did not start: {why}");
        Trouble::Failed
    })?;
    let watch = watch.and_then(|watch| meet_devices::tell_trouble(&pipeline, &watch, DeviceKind::Camera));
    Ok(Live { pipeline, _watch: watch, _remote: remote })
}

/// The screen is asked for through the portal's chooser; what it answers starts the share or tells the meeting why not.
fn choose_screen(shared: &Arc<Shared>) {
    let already = LOCAL.with_borrow_mut(|local| {
        let already = local.choosing || local.sharing.is_some();
        local.choosing = true;
        already
    });
    if already {
        // `choosing` is the chooser's; a share already running is left as it is.
        LOCAL.with_borrow_mut(|local| local.choosing = local.choosing && !local.sharing.is_some());
        return;
    }
    let shared = Arc::clone(shared);
    glib::spawn_future_local(async move {
        let chosen = shared.runtime.spawn(meet_screen::choose()).await.unwrap_or(Err(Trouble::Failed));
        LOCAL.with_borrow_mut(|local| local.choosing = false);
        chose(&shared, chosen);
    });
}

/// What the portal answered: the share starts, or the meeting is told why not.
fn chose(shared: &Arc<Shared>, chosen: Result<Option<ScreenShare>, Trouble>) {
    let mut share = match chosen {
        Ok(Some(share)) => share,
        Ok(None) => return shared.shared(ShareReport::Cancelled),
        Err(Trouble::Refused) => return shared.shared(ShareReport::Refused),
        Err(_) => return shared.shared(ShareReport::Failed),
    };
    // The person stopped it while the chooser was open: nothing is shared.
    let feed = locked(&shared.feed).clone();
    let Some(feed) = feed.filter(|_| shared.share_wanted.load(Ordering::Relaxed)) else { return };
    match screen(&share, feed) {
        Ok(pipeline) => {
            if let Some(closed) = share.take_closed() {
                let shared = Arc::clone(shared);
                shared.runtime.clone().spawn(async move {
                    if closed.await.is_ok() {
                        shared.shared(ShareReport::Ended);
                    }
                });
            }
            LOCAL.with_borrow_mut(|local| local.sharing = Some(Sharing { _live: Live { pipeline, _watch: None, _remote: None }, _share: share }));
        }
        Err(why) => {
            tracing::warn!("the screen share did not start: {why}");
            shared.shared(ShareReport::Failed);
        }
    }
}

/// The microphone: GStreamer's samples, 48 kHz mono, given to the feed.
fn microphone(origin: Origin, feed: Arc<Feed>) -> Result<gst::Pipeline, String> {
    let pipeline = meet_devices::pipeline(
        origin,
        &format!("audioconvert ! audioresample ! audio/x-raw,format=F32LE,rate={SAMPLE_RATE},channels=1,layout=interleaved ! appsink name=out sync=false max-buffers=20 drop=true"),
        true,
    )?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    out.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                let samples: Vec<f32> = map.as_slice().as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
                feed.microphone(&samples);
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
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

/// Every 10 ms, the feed's next mixed frame pushed to the speakers; nothing when no one speaks. The speakers' source
/// may change under it, as the person chooses other speakers.
fn mix(shared: &Arc<Shared>, feed: Arc<Feed>) {
    let (source, stopped) = (Arc::clone(&shared.speaker_in), Arc::clone(&shared.stopped));
    shared.runtime.spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(10));
        loop {
            ticker.tick().await;
            if stopped.load(Ordering::Relaxed) {
                return;
            }
            let mixed = feed.speakers();
            if mixed.is_empty() {
                continue;
            }
            debug_assert_eq!(mixed.len(), FRAME);
            let bytes: Vec<u8> = mixed.iter().flat_map(|sample| sample.to_le_bytes()).collect();
            if let Some(source) = locked(&source).as_ref() {
                let _ = source.push_buffer(gst::Buffer::from_slice(bytes));
            }
        }
    });
}

/// The camera: I420 frames at 640 by 360, 15 a second, given to the feed.
fn camera(origin: Origin, feed: Arc<Feed>) -> Result<gst::Pipeline, String> {
    let pipeline = meet_devices::pipeline(
        origin,
        &format!("videoconvert ! videoscale ! videorate ! video/x-raw,format=I420,width={WIDTH},height={HEIGHT},framerate={FPS}/1,pixel-aspect-ratio=1/1 ! appsink name=out sync=false max-buffers=2 drop=true"),
        true,
    )?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    out.set_callbacks(i420_callbacks(WIDTH, HEIGHT, move |width, height, data| feed.camera(width, height, data)));
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// An appsink's callbacks that hand I420 frames of `width` by `height` on.
fn i420_callbacks(width: u32, height: u32, give: impl Fn(u32, u32, Vec<u8>) + Send + 'static) -> gst_app::AppSinkCallbacks {
    gst_app::AppSinkCallbacks::builder()
        .new_sample(move |sink| {
            let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
            let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
            let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
            if let Some(data) = map.as_slice().get(..I420Frame::byte_len(width, height)) {
                give(width, height, data.to_vec());
            }
            Ok(gst::FlowSuccess::Ok)
        })
        .build()
}

/// The screen share: the portal's stream scaled into 1280 by 720 (borders where the screen is another shape), given to
/// the feed. What is done with each frame, and telling the meeting the share started or failed, is `cera_meet::media`'s.
fn screen(share: &ScreenShare, feed: Arc<Feed>) -> Result<gst::Pipeline, String> {
    gst::init().map_err(|error| error.to_string())?;
    let (width, height, fps) = (meet_screen::WIDTH, meet_screen::HEIGHT, meet_screen::FPS);
    let description = format!(
        "{} ! videorate ! videoconvert ! videoscale add-borders=true ! video/x-raw,format=I420,width={width},height={height},pixel-aspect-ratio=1/1,framerate={fps}/1 ! appsink name=out sync=false max-buffers=2 drop=true",
        share.source()
    );
    let pipeline = gst::parse::launch(&description).map_err(|error| error.to_string())?.downcast::<gst::Pipeline>().map_err(|_| "not a pipeline".to_owned())?;
    let out = pipeline.by_name("out").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no sink")?;
    out.set_callbacks(i420_callbacks(width, height, move |width, height, data| feed.screen(width, height, data)));
    pipeline.set_state(gst::State::Playing).map_err(|error| error.to_string())?;
    Ok(pipeline)
}

/// A picture for a tile: whose ("me" for the person's own camera, `screen/<id>` for a screen), and its RGB.
struct Shown {
    id: String,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

/// Shows the pictures of the meeting `key` in its window, the core's ([`Meetings::pictures`]: each tile's latest, as
/// the media put it) made into textures on the main loop, until the meeting ends.
pub fn show_pictures(meetings: &Meetings, key: &str) {
    let Some(mut state) = meetings.watch(key) else { return };
    let mut following = meetings.pictures().follow();
    let (pictures, shown) = async_channel::unbounded::<Shown>();
    let key_owned = key.to_owned();
    glib::spawn_future_local(async move {
        while let Ok(picture) = shown.recv().await {
            let Some(window) = crate::meet_window::window_of(&key_owned) else { continue };
            if picture.rgb.is_empty() {
                window.forget_picture(&picture.id);
                continue;
            }
            let bytes = glib::Bytes::from_owned(picture.rgb);
            let texture = gdk::MemoryTexture::new(picture.width as i32, picture.height as i32, gdk::MemoryFormat::R8g8b8, &bytes, picture.width as usize * 3);
            window.show_picture(&picture.id, texture.upcast());
        }
    });
    crate::tasks::runtime().spawn(async move {
        loop {
            let handed = tokio::select! {
                handed = following.next() => handed,
                // The meeting ended (or its state is gone): the window keeps what it shows.
                () = until_ended(&mut state) => return,
            };
            for (id, picture) in handed {
                let shown = match picture {
                    Some(picture) => Shown { id, width: picture.width, height: picture.height, rgb: rgb(&picture) },
                    None => Shown { id, width: 0, height: 0, rgb: Vec::new() },
                };
                if pictures.send(shown).await.is_err() {
                    return;
                }
            }
        }
    });
}

/// Resolves once the meeting's state says it ended, or is gone.
async fn until_ended(state: &mut tokio::sync::watch::Receiver<Arc<cera_core::meeting::State>>) {
    loop {
        let ended = state.borrow_and_update().ended();
        if ended || state.changed().await.is_err() {
            return;
        }
    }
}

/// An NV12 picture as packed RGB (BT.601, limited range, as cameras and libvpx write it).
fn rgb(picture: &Picture) -> Vec<u8> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let (luma, chroma) = picture.nv12.split_at(width * height);
    let mut out = Vec::with_capacity(width * height * 3);
    for row in 0..height {
        for column in 0..width {
            let y = f32::from(luma[row * width + column]) - 16.0;
            let at = (row / 2) * width + (column / 2) * 2;
            let (u, v) = (f32::from(chroma[at]) - 128.0, f32::from(chroma[at + 1]) - 128.0);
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
        // Two by two pixels: four luma values and one (U, V) pair.
        let grey = Picture { width: 2, height: 2, nv12: Arc::new(vec![126, 126, 126, 126, 128, 128]) };
        let pixels = rgb(&grey);
        assert_eq!(pixels.len(), 12);
        assert!(pixels.iter().all(|&value| (125..=130).contains(&value)), "{pixels:?}");
        let bars = cera_meet::media::picture(&I420Frame::colour_bars(64, 16, 0));
        let pixels = rgb(&bars);
        assert_eq!(pixels.len(), 64 * 16 * 3);
        // Red is strongest in the bar that is red: the left-most bars are white, then yellow, cyan, green.
        assert!(pixels[0] > 200 && pixels[1] > 200 && pixels[2] > 200, "the first bar is white: {:?}", &pixels[..3]);
    }
}
