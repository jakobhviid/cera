//! Proton Meet in the Mac's core process (ARCHITECTURE.md, "Proton Meet natively", the Mac's media path): the
//! meetings opened here by Meet's host (`cera_meet::live::MeetHost`) on a fork of the account's session, as GNOME's
//! process opens them, and their media between the room and the Mac's devices, which are Swift's
//! ([`CallDevices`], `mac/Core/Meet/`). Cera Mail's Meet window draws the meeting's rows and pictures over the wire.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use cera_call::audio::{EchoCancellation, Processing};
use cera_core::meeting::{Choices, Meetings, Remember};
use cera_core::preferences::Preferences;
use cera_core::remote::Served;
use cera_wire::meeting::{DeviceKind, Found, ShareReport, Trouble};
use tokio::sync::watch;

/// The Mac's microphone, speakers, camera and screen for a meeting, in the core process's Swift. The choice of each is
/// the core's (the meeting's state, kept per account): Swift lists what it finds, runs what it is told to and tells what
/// goes wrong. Each call returns at once; the devices run on their own threads.
#[uniffi::export(with_foreign)]
pub trait CallDevices: Send + Sync {
    /// A meeting opened (its lobby read): list the devices of each kind, tell `watch` of them now and whenever one comes
    /// or goes, and of what goes wrong with one.
    fn watch(&self, watch: Arc<CallWatch>);
    /// The meeting ended: stop listing.
    fn unwatch(&self);
    /// A meeting's media started: the microphone and speakers run from now, feeding and fed by `feed` (10 ms at a
    /// time, 48 kHz mono), on the devices last told; with macOS's voice processing on the microphone (the system's
    /// echo cancellation) where `voice_processing` says, Settings' Echo Cancellation as the call starts.
    fn start(&self, feed: Arc<CallFeed>, voice_processing: bool);
    /// The microphone to use: the device with this ID (as listed), or the system's default (no ID, or the device is
    /// gone). Told before `start`, and again whenever it changes.
    fn microphone(&self, id: Option<String>);
    /// The speakers to use, as the microphone.
    fn speakers(&self, id: Option<String>);
    /// The person's camera on or off in the meeting, and which one (none: the system's default): the camera runs only
    /// while on, feeding [`CallFeed::camera`].
    fn camera(&self, on: bool, id: Option<String>);
    /// The person's screen share: on opens the system's picker, and frames go to [`CallFeed::screen`] once something is
    /// chosen; what came of it is told through [`CallWatch::shared`]. Off ends it (and is told when nothing is shared).
    fn share(&self, on: bool);
    /// The meeting ended: every device stops.
    fn stop(&self);
}

/// A kind of device, as Swift lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CallKind {
    Microphone,
    Camera,
    Speakers,
}

impl From<CallKind> for DeviceKind {
    fn from(kind: CallKind) -> Self {
        match kind {
            CallKind::Microphone => Self::Microphone,
            CallKind::Camera => Self::Camera,
            CallKind::Speakers => Self::Speakers,
        }
    }
}

/// A device Swift found: the ID it knows it by (the system's, kept for the person) and its name.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CallFound {
    pub id: String,
    pub name: String,
}

/// Why a device could not be used, as Swift knows it; the core words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CallTrouble {
    /// macOS did not allow Cera to use it (the person said no).
    Refused,
    /// There is none.
    Missing,
    /// It did not start, or stopped.
    Failed,
}

impl From<CallTrouble> for Trouble {
    fn from(trouble: CallTrouble) -> Self {
        match trouble {
            CallTrouble::Refused => Self::Refused,
            CallTrouble::Missing => Self::Missing,
            CallTrouble::Failed => Self::Failed,
        }
    }
}

/// What came of a screen share, as Swift knows it (that frames are going out is the core's to see).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CallShare {
    /// The share ended from outside (the system's Stop, the shared window closing).
    Ended,
    /// The person closed the picker without choosing.
    Cancelled,
    /// macOS did not allow it.
    Refused,
    /// It could not be made.
    Failed,
}

impl From<CallShare> for ShareReport {
    fn from(report: CallShare) -> Self {
        match report {
            CallShare::Ended => Self::Ended,
            CallShare::Cancelled => Self::Cancelled,
            CallShare::Refused => Self::Refused,
            CallShare::Failed => Self::Failed,
        }
    }
}

/// What Swift tells a meeting of its devices and screen share (`cera_meet::media::Watch`).
#[derive(uniffi::Object)]
pub struct CallWatch(Arc<cera_meet::media::Watch>);

#[uniffi::export]
impl CallWatch {
    /// The devices of `kind` the computer has now, in any order (the core orders and words them).
    pub fn found(&self, kind: CallKind, devices: Vec<CallFound>) {
        self.0.found(kind.into(), devices.into_iter().map(|device| Found { id: device.id, name: device.name }).collect());
    }

    /// What is wrong with the device of `kind` in use, or none once it works.
    pub fn trouble(&self, kind: CallKind, trouble: Option<CallTrouble>) {
        self.0.trouble(kind.into(), trouble.map(Into::into));
    }

    /// What came of the share the picker was opened for, or of the share that was going.
    pub fn shared(&self, report: CallShare) {
        self.0.shared(report.into());
    }
}

/// What the Mac's devices hand a meeting and take from it (`cera_meet::media::Feed`).
#[derive(uniffi::Object)]
pub struct CallFeed(Arc<cera_meet::media::Feed>);

#[uniffi::export]
impl CallFeed {
    /// The microphone's samples, 48 kHz mono, any number at a time.
    pub fn microphone(&self, samples: Vec<f32>) {
        self.0.microphone(&samples);
    }

    /// The next 10 ms for the speakers, 48 kHz mono, every voice mixed; empty when no one speaks.
    pub fn speakers(&self) -> Vec<f32> {
        self.0.speakers()
    }

    /// One camera frame, I420 of `width` by `height` (640 by 360, as the room announces it).
    pub fn camera(&self, width: u32, height: u32, i420: Vec<u8>) {
        self.0.camera(width, height, i420);
    }

    /// One frame of the shared screen, I420 of `width` by `height`, at most 1280 by 720 (the core puts it into that,
    /// with borders where the screen is another shape).
    pub fn screen(&self, width: u32, height: u32, i420: Vec<u8>) {
        self.0.screen(width, height, i420);
    }
}

/// Swift's devices, and the settings' file the microphone's processing is read from as a call starts.
struct Devices(Arc<dyn CallDevices>, PathBuf);

impl cera_meet::media::Devices for Devices {
    fn watch(&self, watch: Arc<cera_meet::media::Watch>) {
        // A lobby is read: a call may follow, so the probe of VideoToolbox's coders starts (once per process).
        crate::video::start_probe();
        self.0.watch(Arc::new(CallWatch(watch)));
    }

    fn unwatch(&self) {
        self.0.unwatch();
    }

    fn start(&self, feed: Arc<cera_meet::media::Feed>) {
        let voice_processing = Preferences::load(&self.1).meet_echo_cancellation;
        self.0.start(Arc::new(CallFeed(feed)), voice_processing);
    }

    fn microphone(&self, id: Option<String>) {
        self.0.microphone(id);
    }

    fn speakers(&self, id: Option<String>) {
        self.0.speakers(id);
    }

    fn camera(&self, on: bool, id: Option<String>) {
        self.0.camera(on, id);
    }

    fn share(&self, on: bool) {
        self.0.share(on);
    }

    fn stop(&self) {
        self.0.stop();
    }

    /// VideoToolbox's encoders and decoders, as the probe found them (waited for if it is still running).
    fn video(&self) -> cera_meet::media::VideoCodecs {
        crate::video::codecs()
    }

    /// Settings' Echo Cancellation and Noise Suppression as the call starts.
    fn processing(&self) -> Processing {
        processing(&Preferences::load(&self.1))
    }
}

/// The microphone's processing from Cera's settings: the echo cancelled by macOS's voice processing where Echo
/// Cancellation is on (the audio engine's, [`CallDevices::start`]), RNNoise where Noise Suppression is.
pub(crate) fn processing(settings: &Preferences) -> Processing {
    let echo_cancellation = if settings.meet_echo_cancellation { EchoCancellation::Platform } else { EchoCancellation::Off };
    Processing { echo_cancellation, noise_suppression: settings.meet_noise_suppression }
}

/// What each account chose of its microphone, camera and speakers, kept in the settings' file (`meetDevices`) as GNOME
/// keeps them: read as a meeting opens, written as the person chooses.
struct KeptChoices(PathBuf);

impl Remember for KeptChoices {
    fn chosen(&self, account: &str) -> Choices {
        Preferences::load(&self.0).meet_devices.get(account).cloned().unwrap_or_default()
    }

    fn keep(&self, account: &str, choices: &Choices) {
        let mut preferences = Preferences::load(&self.0);
        if *choices == Choices::default() {
            preferences.meet_devices.remove(account);
        } else {
            preferences.meet_devices.insert(account.to_owned(), choices.clone());
        }
        if let Err(error) = preferences.save(&self.0) {
            tracing::warn!(%error, "the devices chosen for a meeting were not kept");
        }
    }
}

/// Where the meetings find the accounts the core serves, once the core process has started its service.
pub(crate) type Accounts = Arc<Mutex<Option<watch::Receiver<Arc<Vec<Served>>>>>>;

/// The meetings of the core process: opened by Meet's host, their stores under `cache`'s `meet/` (each under a key
/// of its own, removed when it ends), for the accounts `accounts` will hold, their media on `devices`. In a build of
/// one's own, `CERA_MEET_TEST_SOURCES` takes a tone and colour bars for the microphone and camera, for a check on the
/// lab's VMs, which have neither.
pub(crate) fn meetings(cache: &Path, settings: &Path, devices: Arc<dyn CallDevices>, accounts: Accounts, runtime: tokio::runtime::Handle) -> Meetings {
    let devices: Arc<dyn cera_meet::media::Devices> = Arc::new(Devices(devices, settings.to_path_buf()));
    let test = cfg!(debug_assertions) && std::env::var_os("CERA_MEET_TEST_SOURCES").is_some();
    let made = Arc::new(OnceLock::new());
    let sink = cera_meet::media::sink(Arc::clone(&devices), Arc::clone(&made), runtime.clone(), test);
    // The codecs a call publishes and takes, from VideoToolbox's coders as the probe found them (`crate::video`).
    let codecs: cera_meet::media::Codecs = Arc::new(crate::video::codecs);
    let calls = cera_meet::live::RoomCalls { media: Some(sink), codecs: Some(codecs) };
    let find: cera_meet::live::Accounts = Arc::new(move |user_id: &str| {
        let served = accounts.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|watched| Arc::clone(&watched.borrow()))?;
        let one = served.iter().find(|served| served.account.user_id == user_id)?;
        Some(cera_meet::live::Joining { open: Arc::clone(one.open.as_ref()?), name: cera_core::sign_in_page::shown_name(&one.account) })
    });
    let host = cera_meet::live::MeetHost::new(cache.join("meet"), find, calls, runtime.clone());
    let host = cera_meet::media::following(Arc::new(host), devices, runtime);
    let meetings = Meetings::new(Some(host)).remembering(Arc::new(KeptChoices(settings.to_path_buf())));
    let _ = made.set(meetings.clone());
    meetings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings' two switches as the Mac's call takes them: macOS's voice processing for the echo, RNNoise for noise.
    #[test]
    fn the_switches_choose_the_microphones_processing() {
        let on = Preferences::default();
        assert_eq!(processing(&on), Processing { echo_cancellation: EchoCancellation::Platform, noise_suppression: true });
        let off = Preferences { meet_echo_cancellation: false, meet_noise_suppression: false, ..Preferences::default() };
        assert_eq!(processing(&off), Processing { echo_cancellation: EchoCancellation::Off, noise_suppression: false });
    }
}
