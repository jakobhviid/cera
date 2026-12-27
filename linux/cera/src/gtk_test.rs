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
