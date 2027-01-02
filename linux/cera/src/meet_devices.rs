//! The microphones, cameras and speakers a meeting may use on GNOME (the feature `meet`; ARCHITECTURE.md, "Proton Meet
//! natively"): what GStreamer's device monitor lists of each, told to the meeting's core as it changes (a headset
//! plugged in while the lobby is open), so the core can order and word the pickers, keep the person's choice and tell
//! the window; and the GStreamer element of the device the person chose, for the media ([`crate::meet_media`], GNOME's side of
//! `cera_meet::media::Devices`).
//!
//! The ways taken from Vox Nubis's `vox_linux::media` (MIT, the maintainer's own; `shared/cera-call/NOTICE.md`):
//! a microphone or speakers PipeWire lists are opened through the sound server by their node's name
//! (`pulsesrc`/`pulsesink`), since two `pipewiresrc` in one process share one PipeWire connection and one starting
//! while the other negotiates deadlocks GStreamer's PipeWire plugin, so `pipewiresrc` stays the camera's alone; a
//! speaker's monitor is no microphone; in a Flatpak the cameras are those the Camera portal hands over.
//!
//! In a build of one's own with `CERA_MEET_TEST_SOURCES` set, the microphones and cameras are GStreamer's test tones
//! and patterns (two of each, to choose between), for a check on the lab's VMs, which have neither.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use cera_meet::media::Watch;
use cera_wire::meeting::{DeviceKind, Found, Trouble};
use gstreamer as gst;
use gstreamer::prelude::*;
use gtk::glib;

/// How often what the computer lists is read again, besides the device monitor's own messages.
const RESCAN_SECONDS: u32 = 5;

/// Whether the test tones and patterns stand for the microphone and camera.
pub fn test_sources() -> bool {
    cfg!(debug_assertions) && std::env::var_os("CERA_MEET_TEST_SOURCES").is_some()
}

/// Where a device's sound or pictures come from: a GStreamer description (the system's default, a test source) or
/// the element of a device chosen.
pub enum Origin {
    Description(String),
    Element(gst::Element),
}

/// A device as listed: what the core is told of it, and how to open it.
#[derive(Clone)]
struct Listed {
    found: Found,
    how: How,
}

#[derive(Clone)]
enum How {
    /// A test source's description.
    Test(&'static str),
    /// A device of GStreamer's, with its node's name where the sound server knows it.
    Device(gst::Device, Option<String>),
}

thread_local! {
    /// What each kind listed last, on the main loop, for [`source`].
    static LISTED: RefCell<HashMap<DeviceKind, Vec<Listed>>> = RefCell::default();
    /// The cameras the Camera portal's remote held when the camera last turned on, in a Flatpak.
    static PORTAL_CAMERAS: RefCell<Vec<gst::Device>> = const { RefCell::new(Vec::new()) };
}

fn class(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Microphone => "Audio/Source",
        DeviceKind::Speakers => "Audio/Sink",
        DeviceKind::Camera => "Video/Source",
    }
}

fn text(device: &gst::Device, key: &str) -> Option<String> {
    device.properties().and_then(|properties| properties.get::<String>(key).ok()).filter(|value| !value.trim().is_empty())
}

/// A speaker's monitor records what is played; it is no microphone (GNOME's Settings offers none).
fn is_monitor(device: &gst::Device) -> bool {
    text(device, "device.class").is_some_and(|class| class == "monitor")
}

/// The ID a device is known by: stable across runs, the kind's own. The sound server's node name, else a device
/// path, else its name.
fn identify(kind: DeviceKind, device: &gst::Device) -> (String, Option<String>) {
    let node = text(device, "node.name");
    let unique = node
        .clone()
        .or_else(|| ["device.name", "api.v4l2.path", "device.path", "object.path", "api.libcamera.path", "object.serial"].into_iter().find_map(|key| text(device, key)))
        .unwrap_or_else(|| device.display_name().to_string());
    (format!("{}:{unique}", kind_key(kind)), node)
}

fn kind_key(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Microphone => "microphone",
        DeviceKind::Camera => "camera",
        DeviceKind::Speakers => "speakers",
    }
}

/// The devices of `kind` now.
fn list(kind: DeviceKind) -> Vec<Listed> {
    if test_sources() {
        match kind {
            DeviceKind::Microphone => {
                return vec![
                    Listed { found: Found { id: "test:440".to_owned(), name: "Test Tone 440 Hz".to_owned() }, how: How::Test("audiotestsrc is-live=true wave=sine freq=440 volume=0.2") },
                    Listed { found: Found { id: "test:880".to_owned(), name: "Test Tone 880 Hz".to_owned() }, how: How::Test("audiotestsrc is-live=true wave=sine freq=880 volume=0.2") },
                ];
            }
            DeviceKind::Camera => {
                return vec![
                    Listed { found: Found { id: "test:ball".to_owned(), name: "Test Ball".to_owned() }, how: How::Test("videotestsrc is-live=true pattern=ball") },
                    Listed { found: Found { id: "test:snow".to_owned(), name: "Test Snow".to_owned() }, how: How::Test("videotestsrc is-live=true pattern=snow") },
                ];
            }
            DeviceKind::Speakers => {}
        }
    }
    let devices: Vec<gst::Device> = if kind == DeviceKind::Camera && cera_linux::portal::sandboxed() {
        PORTAL_CAMERAS.with_borrow(Clone::clone)
    } else {
        let monitor = gst::DeviceMonitor::new();
        monitor.add_filter(Some(class(kind)), None);
        if monitor.start().is_err() {
            return Vec::new();
        }
        let devices = monitor.devices().into_iter().collect();
        monitor.stop();
        devices
    };
    let mut listed: Vec<Listed> = Vec::new();
    for device in devices.into_iter().filter(|device| kind != DeviceKind::Microphone || !is_monitor(device)) {
        let (id, node) = identify(kind, &device);
        // PipeWire lists a camera beside V4L2's view of it where both providers run: one is offered.
        if listed.iter().any(|known| known.found.id == id) {
            continue;
        }
        let name = device.display_name().to_string();
        listed.push(Listed { found: Found { id, name }, how: How::Device(device, node) });
    }
    listed
}

/// What each kind lists now, told to the meeting through `watch` (the core takes a list that did not change for no
/// change), and kept for [`source`].
pub fn report(watch: &Watch) {
    for kind in [DeviceKind::Microphone, DeviceKind::Camera, DeviceKind::Speakers] {
        // In a Flatpak the cameras are known only once the portal was asked (as the camera turns on): until then there
        // is nothing to say of them, neither that there are none.
        if kind == DeviceKind::Camera && cera_linux::portal::sandboxed() && !test_sources() && PORTAL_CAMERAS.with_borrow(Vec::is_empty) {
            continue;
        }
        let listed = list(kind);
        let found: Vec<Found> = listed.iter().map(|listed| listed.found.clone()).collect();
        LISTED.with_borrow_mut(|all| all.insert(kind, listed));
        watch.found(kind, found);
    }
}

/// The devices being followed: GStreamer's device monitor, its bus watch and the rescan's timer, until [`Watching::stop`].
pub struct Watching {
    monitor: gst::DeviceMonitor,
    started: bool,
    guard: Option<gst::bus::BusWatchGuard>,
    rescan: Option<glib::SourceId>,
}

impl Watching {
    /// Stops following: no list is told after it.
    pub fn stop(self) {
        if let Some(rescan) = self.rescan {
            rescan.remove();
        }
        if self.started {
            self.monitor.stop();
        }
        drop(self.guard);
    }
}

/// Follows the devices of the meeting `watch` is for until the returned [`Watching`] is stopped: told now, and again
/// whenever one comes or goes. On the main loop.
pub fn watch(watch: Arc<Watch>) -> Option<Watching> {
    if gst::init().is_err() {
        return None;
    }
    report(&watch);
    // Test sources never change; the real devices are followed by GStreamer's device monitor, its messages coalesced.
    let monitor = gst::DeviceMonitor::new();
    for kind in [DeviceKind::Microphone, DeviceKind::Camera, DeviceKind::Speakers] {
        monitor.add_filter(Some(class(kind)), None);
    }
    let pending = Rc::new(Cell::new(false));
    let guard = monitor.bus().add_watch_local({
        let (watch, pending) = (Arc::clone(&watch), Rc::clone(&pending));
        move |_, message| {
            if matches!(message.view(), gst::MessageView::DeviceAdded(_) | gst::MessageView::DeviceRemoved(_)) {
                tracing::info!("a device came or went: {:?}", message.type_());
            }
            if matches!(message.view(), gst::MessageView::DeviceAdded(_) | gst::MessageView::DeviceRemoved(_)) && !pending.replace(true) {
                let (watch, pending) = (Arc::clone(&watch), Rc::clone(&pending));
                glib::timeout_add_local_once(Duration::from_millis(300), move || {
                    pending.set(false);
                    report(&watch);
                });
            }
            glib::ControlFlow::Continue
        }
    });
    if let Err(why) = &guard {
        tracing::warn!("the device monitor's bus is not watched: {why}");
    }
    // PipeWire's device provider does not always say when a node comes or goes (a source made while the monitor ran was
    // never told, on the lab's VM), so what the computer lists is read again every few seconds as well while the meeting
    // lasts; the core takes a list that did not change for no change. Nothing here asks Proton anything.
    let rescan = (!test_sources()).then(|| {
        let watch = Arc::clone(&watch);
        glib::timeout_add_seconds_local(RESCAN_SECONDS, move || {
            report(&watch);
            glib::ControlFlow::Continue
        })
    });
    let started = !test_sources() && monitor.start().is_ok();
    tracing::info!("the device monitor {}", if started { "runs" } else { "did not start" });
    Some(Watching { monitor, started, guard: guard.ok(), rescan })
}

/// The source of the device `chosen` (its ID), or the system's default where none is chosen or it is gone.
pub fn source(kind: DeviceKind, chosen: Option<&str>) -> Origin {
    let found = chosen.and_then(|chosen| LISTED.with_borrow(|all| all.get(&kind).and_then(|listed| listed.iter().find(|listed| listed.found.id == chosen).cloned())));
    match (found.map(|found| found.how), kind) {
        (Some(How::Test(description)), _) => Origin::Description(description.to_owned()),
        (Some(How::Device(device, node)), kind) => {
            // A microphone or speakers PipeWire lists go through the sound server by their node's name.
            let through_sound_server = match kind {
                DeviceKind::Microphone => Some("pulsesrc"),
                DeviceKind::Speakers => Some("pulsesink"),
                DeviceKind::Camera => None,
            };
            if let (Some(node), Some(factory)) = (node, through_sound_server)
                && let Ok(element) = gst::ElementFactory::make(factory).property("device", &node).build()
            {
                return Origin::Element(element);
            }
            match device.create_element(None) {
                Ok(element) => Origin::Element(element),
                Err(_) => default(kind),
            }
        }
        (None, _) => default(kind),
    }
}

/// The system's default of `kind`: GStreamer's `auto` elements, or the first test source.
fn default(kind: DeviceKind) -> Origin {
    if test_sources() {
        match kind {
            DeviceKind::Microphone => return Origin::Description("audiotestsrc is-live=true wave=sine freq=440 volume=0.2".to_owned()),
            DeviceKind::Camera => return Origin::Description("videotestsrc is-live=true pattern=ball".to_owned()),
            DeviceKind::Speakers => {}
        }
    }
    Origin::Description(
        match kind {
            DeviceKind::Microphone => "autoaudiosrc",
            DeviceKind::Camera => "autovideosrc",
            DeviceKind::Speakers => "autoaudiosink",
        }
        .to_owned(),
    )
}

/// A pipeline of `origin` and `rest`: the origin first (a source), or last (a sink).
pub fn pipeline(origin: Origin, rest: &str, source_first: bool) -> Result<gst::Pipeline, String> {
    gst::init().map_err(|error| error.to_string())?;
    match origin {
        Origin::Description(description) => {
            let text = if source_first { format!("{description} ! {rest}") } else { format!("{rest} ! {description}") };
            gst::parse::launch(&text).map_err(|error| error.to_string())?.downcast::<gst::Pipeline>().map_err(|_| "not a pipeline".to_owned())
        }
        Origin::Element(element) => {
            let pipeline = gst::Pipeline::new();
            let bin = gst::parse::bin_from_description(rest, true).map_err(|error| error.to_string())?;
            pipeline.add_many([&element, bin.upcast_ref()]).map_err(|error| error.to_string())?;
            if source_first { element.link(&bin) } else { bin.link(&element) }.map_err(|error| error.to_string())?;
            Ok(pipeline)
        }
    }
}

/// Follows a running pipeline's bus: an error (a device unplugged, taken, refused) is told to the meeting as the
/// kind's trouble, once. The watch lasts as long as the guard it returns.
pub fn tell_trouble(pipeline: &gst::Pipeline, watch: &Arc<Watch>, kind: DeviceKind) -> Option<gst::bus::BusWatchGuard> {
    let bus = pipeline.bus()?;
    let (watch, told) = (Arc::clone(watch), Cell::new(false));
    bus.add_watch_local(move |_, message| {
        if let gst::MessageView::Error(error) = message.view() {
            tracing::warn!("the {} stopped: {}", kind_key(kind), error.error());
            if !told.replace(true) {
                watch.trouble(kind, Some(Trouble::Failed));
            }
        }
        glib::ControlFlow::Continue
    })
    .ok()
}

/// Asks the Camera portal for the cameras, as a sandbox must: GNOME asks the person the first time and keeps the
/// answer (Settings, Apps). Gives the PipeWire remote that holds them, and lists them for [`source`] on one of its
/// own. Called as the camera turns on, so the question comes when the person asked for the camera.
pub async fn camera_portal() -> Result<OwnedFd, Trouble> {
    use ashpd::desktop::camera::Camera;
    crate::meet_screen::introduce().await;
    let portal = Camera::new().await.map_err(|_| Trouble::Failed)?;
    if !portal.is_present().await.unwrap_or(true) {
        return Err(Trouble::Missing);
    }
    let request = portal.request_access(Default::default()).await.map_err(|_| Trouble::Failed)?;
    match request.response() {
        Ok(()) => {}
        Err(ashpd::Error::Response(_)) => return Err(Trouble::Refused),
        Err(_) => return Err(Trouble::Failed),
    }
    let remote = portal.open_pipe_wire_remote(Default::default()).await.map_err(|_| Trouble::Failed)?;
    // Listed on another remote: a device provider stopping on the one a running `pipewiresrc` uses crashes the process
    // (Vox Nubis's notes, PipeWire 1.6).
    if let Ok(listing) = portal.open_pipe_wire_remote(Default::default()).await {
        let cameras = list_cameras(&listing);
        PORTAL_CAMERAS.with_borrow_mut(|kept| *kept = cameras);
    }
    Ok(remote)
}

/// The cameras on a remote of the portal's, with a PipeWire device provider of their own started and stopped on it.
fn list_cameras(remote: &OwnedFd) -> Vec<gst::Device> {
    use std::os::fd::AsRawFd;
    let Some(factory) = gst::DeviceProviderFactory::find("pipewiredeviceprovider").and_then(|factory| factory.load().ok()) else { return Vec::new() };
    let Ok(provider) = gst::glib::Object::with_type(factory.device_provider_type()).downcast::<gst::DeviceProvider>() else { return Vec::new() };
    if !provider.has_property("fd") {
        return Vec::new();
    }
    provider.set_property("fd", remote.as_raw_fd());
    if provider.start().is_err() {
        return Vec::new();
    }
    let cameras = provider.devices().into_iter().filter(|device| device.has_classes("Video/Source")).collect();
    provider.stop();
    cameras
}

/// A camera's element on the portal's remote: the chosen device's, else PipeWire's default there.
pub fn portal_camera(remote: &OwnedFd, chosen: Option<&str>) -> Result<gst::Element, String> {
    use std::os::fd::AsRawFd;
    let device = chosen.and_then(|chosen| PORTAL_CAMERAS.with_borrow(|cameras| cameras.iter().find(|device| identify(DeviceKind::Camera, device).0 == chosen).cloned()));
    let element = match device.and_then(|device| device.create_element(None).ok()) {
        Some(element) => element,
        None => gst::ElementFactory::make("pipewiresrc").build().map_err(|error| error.to_string())?,
    };
    element.set_property("fd", remote.as_raw_fd());
    Ok(element)
}
