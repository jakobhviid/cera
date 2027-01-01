//! Proton Meet in the Mac's core process (ARCHITECTURE.md, "Proton Meet natively", the Mac's media path): the
//! meetings opened here by Meet's host (`cera_meet::live::MeetHost`) on a fork of the account's session, as GNOME's
//! process opens them, and their media between the room and the Mac's devices, which are Swift's
//! ([`CallDevices`], `mac/Core/Meet/`). Cera Mail's Meet window draws the meeting's rows and pictures over the wire.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use cera_core::meeting::Meetings;
use cera_core::remote::Served;
use tokio::sync::watch;

/// The Mac's microphone, speakers and camera for a meeting, in the core process's Swift: the system's default devices
/// (choosing them is MN6's). Each call returns at once; the devices run on their own threads.
#[uniffi::export(with_foreign)]
pub trait CallDevices: Send + Sync {
    /// A meeting's media started: the microphone and speakers run from now, feeding and fed by `feed` (10 ms at a
    /// time, 48 kHz mono).
    fn start(&self, feed: Arc<CallFeed>);
    /// The person's camera on or off in the meeting: the camera runs only while on, feeding [`CallFeed::camera`].
    fn camera(&self, on: bool);
    /// The meeting ended: every device stops.
    fn stop(&self);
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
}

struct Devices(Arc<dyn CallDevices>);

impl cera_meet::media::Devices for Devices {
    fn start(&self, feed: Arc<cera_meet::media::Feed>) {
        self.0.start(Arc::new(CallFeed(feed)));
    }

    fn camera(&self, on: bool) {
        self.0.camera(on);
    }

    fn stop(&self) {
        self.0.stop();
    }
}

/// Where the meetings find the accounts the core serves, once the core process has started its service.
pub(crate) type Accounts = Arc<Mutex<Option<watch::Receiver<Arc<Vec<Served>>>>>>;

/// The meetings of the core process: opened by Meet's host, their stores under `cache`'s `meet/` (each under a key
/// of its own, removed when it ends), for the accounts `accounts` will hold, their media on `devices`. In a build of
/// one's own, `CERA_MEET_TEST_SOURCES` takes a tone and colour bars for the microphone and camera, for a check on the
/// lab's VMs, which have neither.
pub(crate) fn meetings(cache: &Path, devices: Arc<dyn CallDevices>, accounts: Accounts, runtime: tokio::runtime::Handle) -> Meetings {
    let test = cfg!(debug_assertions) && std::env::var_os("CERA_MEET_TEST_SOURCES").is_some();
    let made = Arc::new(OnceLock::new());
    let sink = cera_meet::media::sink(Arc::new(Devices(devices)), Arc::clone(&made), runtime.clone(), test);
    let calls = cera_meet::live::RoomCalls { media: Some(sink) };
    let find: cera_meet::live::Accounts = Arc::new(move |user_id: &str| {
        let served = accounts.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|watched| Arc::clone(&watched.borrow()))?;
        let one = served.iter().find(|served| served.account.user_id == user_id)?;
        Some(cera_meet::live::Joining { open: Arc::clone(one.open.as_ref()?), name: cera_core::sign_in_page::shown_name(&one.account) })
    });
    let host = cera_meet::live::MeetHost::new(cache.join("meet"), find, calls, runtime);
    let meetings = Meetings::new(Some(Arc::new(host)));
    let _ = made.set(meetings.clone());
    meetings
}
