//! A thread for the tests that need GTK. GTK may only be used from the thread it was initialised on, and the test
//! harness runs each test on a thread of its own, so the tests that need widgets run on this one, one after another.
//! With no display (the gate's toolbox) they are skipped; they run where there is one (`GDK_BACKEND=broadway`, the VM's
//! session).

use std::sync::{Mutex, OnceLock, mpsc};

type Job = Box<dyn FnOnce() + Send>;

static THREAD: OnceLock<Option<Mutex<mpsc::Sender<Job>>>> = OnceLock::new();

/// Runs `test` on the GTK thread and gives its panic back, or says that it was skipped for want of a display.
pub fn run(name: &str, test: impl FnOnce() + Send + 'static) {
    let thread = THREAD.get_or_init(|| {
        let (jobs, work) = mpsc::channel::<Job>();
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || {
            let up = gtk::init().is_ok() && adw::init().is_ok();
            let _ = ready.send(up);
            if up {
                for job in work {
                    job();
                }
            }
        });
        started.recv().unwrap_or(false).then(|| Mutex::new(jobs))
    });
    let Some(thread) = thread else {
        eprintln!("no display: {name} skipped");
        return;
    };
    let (done, finished) = mpsc::channel();
    let job: Job = Box::new(move || {
        let _ = done.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(test)));
    });
    thread.lock().expect("the GTK thread's queue").send(job).expect("the GTK thread");
    if let Err(panic) = finished.recv().expect("the GTK thread answered") {
        std::panic::resume_unwind(panic);
    }
}

/// Whether `accessible`'s string property (its label, its description) is `expected`, as GTK's own accessibility tests
/// read it: GTK has no getter for a property set, only this check, which says what it found instead.
#[cfg(test)]
pub fn accessible_text(accessible: &impl gtk::prelude::IsA<gtk::Accessible>, property: gtk::AccessibleProperty, expected: &str) -> Result<(), String> {
    use gtk::glib::translate::{IntoGlib, ToGlibPtr};
    let expected = std::ffi::CString::new(expected).map_err(|error| error.to_string())?;
    // SAFETY: the accessible is alive for the call, the property takes a string, and GTK gives back a string of its
    // own (or none on a match), freed here.
    unsafe {
        let found = gtk::ffi::gtk_test_accessible_check_property(accessible.as_ref().to_glib_none().0, property.into_glib(), expected.as_ptr());
        if found.is_null() {
            return Ok(());
        }
        let said = std::ffi::CStr::from_ptr(found).to_string_lossy().into_owned();
        gtk::glib::ffi::g_free(found.cast());
        Err(said)
    }
}

/// Turns the system's animations on or off for a test, and back to what they were when the guard goes (a test that left
/// them off would change how the toasts and revealers of the tests after it behave).
#[cfg(test)]
pub struct Animations(bool);

#[cfg(test)]
impl Animations {
    pub fn set(on: bool) -> Self {
        let settings = gtk::Settings::default().expect("the display's settings");
        let was = settings.is_gtk_enable_animations();
        settings.set_gtk_enable_animations(on);
        Self(was)
    }
}

#[cfg(test)]
impl Drop for Animations {
    fn drop(&mut self) {
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_enable_animations(self.0);
        }
    }
}

/// Presses `key` on `widget`: its key controllers hear it as the toolkit would hand it over (the capture ones first,
/// as a window's are), and true says one of them took it. No display's input is used, so a test needs no focus on the
/// screen, only the widgets.
#[cfg(test)]
pub fn press(widget: &impl gtk::prelude::IsA<gtk::Widget>, key: gtk::gdk::Key, state: gtk::gdk::ModifierType) -> bool {
    use gtk::glib::translate::IntoGlib;
    use gtk::prelude::*;
    let controllers = widget.observe_controllers();
    let mut keys: Vec<gtk::EventControllerKey> = (0..controllers.n_items()).filter_map(|at| controllers.item(at).and_downcast::<gtk::EventControllerKey>()).collect();
    keys.sort_by_key(|keys| keys.propagation_phase() != gtk::PropagationPhase::Capture);
    keys.iter().any(|controller| controller.emit_by_name::<bool>("key-pressed", &[&key.into_glib(), &0u32, &state]))
}

/// Runs the main loop for `time`, so a window shown is mapped and laid out.
#[cfg(test)]
pub fn spin(time: std::time::Duration) {
    let context = gtk::glib::MainContext::default();
    let until = std::time::Instant::now() + time;
    while std::time::Instant::now() < until {
        context.iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
