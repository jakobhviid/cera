//! Contacts into Proton from the system's address books, in the background (DESIGN.md, "Contacts from the system";
//! `cera_core::system_contacts`, `cera_linux::eds_contacts`): the core's runner over Evolution Data Server's address
//! books, the one the Mac's core process runs over its own. It syncs each account's chosen books one after another on
//! the core's runtime, never on the window's thread, with the core's state and words. What is GNOME's here is when a
//! run starts: a while after the accounts open ([`FIRST_AFTER`]), then as the book changes (EDS's view signals, followed by the core: `cera_core::system_changes`), a timed
//! run every quarter of an hour ([`EVERY`]) only for a source that cannot be followed, and at once when the person
//! chooses a book or answers a question in Preferences; never while the request guard has
//! stopped anything, nor on a metered connection, unless the person asked. Two runs never overlap (one asked for
//! meanwhile runs after), and a quit part way leaves Proton and the record consistent: the next start goes on.
//!
//! Preferences listens for the runner's state changes (its `told` channel, carried to the window's thread).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use adw::prelude::*;
use cera_core::contacts::Take;
use cera_core::core::OpenAccount;
use cera_core::system_contacts::Runner;
use cera_linux::eds_contacts::EdsContacts;
use gtk::gio;
use gtk::glib;

use crate::model::Model;
use crate::tasks;

pub use cera_core::system_contacts::{EVERY, FIRST_AFTER, State};

/// Evolution Data Server's address books.
pub fn eds() -> &'static Arc<EdsContacts> {
    static EDS: OnceLock<Arc<EdsContacts>> = OnceLock::new();
    // A local book's pictures are files; GdkPixbuf makes each a photo, shrunk as the web app's is.
    EDS.get_or_init(|| Arc::new(EdsContacts::with_photos(Arc::new(photo_of_file))))
}

/// The photo a picture file makes of a contact: the largest square of it, shrunk to at most 180 pixels, as a JPEG, or none
/// for a file that is too large, not a picture or not one Cera can read.
fn photo_of_file(path: &std::path::Path) -> Option<Vec<u8>> {
    use cera_core::contacts::{Crop, PHOTO_MAX_SOURCE};
    if std::fs::metadata(path).ok()?.len() > PHOTO_MAX_SOURCE {
        return None;
    }
    let pixbuf = crate::contacts::photo::load(&std::fs::read(path).ok()?).ok()?;
    let crop = Crop::centred(u32::try_from(pixbuf.width()).ok()?, u32::try_from(pixbuf.height()).ok()?);
    match crate::contacts::photo::render(&pixbuf, crop).ok()? {
        cera_core::contacts::ContactPicture::Data { data, .. } => Some(data),
        _ => None,
    }
}

/// The core's runner over them, whose changes Preferences is told of.
fn runner() -> &'static Arc<Runner> {
    static RUNNER: OnceLock<Arc<Runner>> = OnceLock::new();
    RUNNER.get_or_init(|| {
        let runner = Runner::new(Arc::clone(eds()) as Arc<_>);
        let mut told = runner.told();
        tasks::runtime().spawn(async move {
            while told.changed().await.is_ok() {
                changed();
            }
        });
        runner
    })
}

thread_local! {
    /// Preferences, listening while it shows the group.
    static LISTENER: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Has `listener` called on the window's thread whenever a book's state changes; none stops it.
pub fn listen(listener: Option<Box<dyn Fn()>>) {
    LISTENER.with_borrow_mut(|held| *held = listener);
}

fn changed() {
    glib::MainContext::default().invoke(|| {
        LISTENER.with_borrow(|listener| {
            if let Some(listener) = listener {
                listener();
            }
        });
    });
}

/// The state of `user_id`'s book `book`.
pub fn state(user_id: &str, book: &str) -> State {
    runner().state(user_id, book)
}

/// Whether a run is under way: quitting then says so.
pub fn running() -> bool {
    runner().running()
}

/// Starts the runs for `model`'s accounts: the first after [`FIRST_AFTER`], then every [`EVERY`] for the books
/// whose changes are not heard (`follow`); those that are run when they change.
pub fn start(model: &Rc<Model>) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    // A run the system's changes ask for waits where a timed one does not start.
    let guard = Arc::clone(model.core.guard());
    runner().allow_background(move || guard.stops_made().is_empty() && !gio::NetworkMonitor::default().is_network_metered());
    let weak = Rc::downgrade(model);
    glib::timeout_add_local_once(FIRST_AFTER, move || {
        let Some(model) = weak.upgrade() else { return };
        background_run(&model, true);
        let weak = Rc::downgrade(&model);
        glib::timeout_add_local(EVERY, move || {
            let Some(model) = weak.upgrade() else { return glib::ControlFlow::Break };
            background_run(&model, false);
            glib::ControlFlow::Continue
        });
    });
}

/// Hears the system's changes of the books chosen in `accounts`, and runs each when it changes, in place of the
/// timed run where EDS can say them; called whenever the accounts open or close.
pub fn follow(accounts: Vec<Arc<OpenAccount>>) {
    tasks::runtime().spawn(async move { runner().follow(accounts).await });
}

/// A run the person did not ask for: not while the request guard has stopped anything, nor on a metered connection.
/// The first covers every chosen book (what changed while Cera was not running); the later ones those whose changes
/// are not heard.
fn background_run(model: &Model, first: bool) {
    if !model.core.guard().stops_made().is_empty() || gio::NetworkMonitor::default().is_network_metered() {
        return;
    }
    let accounts = model.open_accounts().into_iter().map(|(_, open)| open).collect();
    // The runner spawns its task on the runtime it is called in.
    let _in_runtime = tasks::runtime().enter();
    if first {
        runner().run(accounts);
    } else {
        runner().run_unfollowed(accounts);
    }
}

/// The person said yes to the deletions waiting in `open`'s book `book`: they go at the next run, which starts now.
pub fn allow_deletions(open: &Arc<OpenAccount>, book: &str) {
    let _in_runtime = tasks::runtime().enter();
    runner().allow_deletions(open, book);
}

/// The person took `take` for the conflict of the system's contact `uid` in `open`'s book `book`: kept, then a run.
pub fn resolve(open: &Arc<OpenAccount>, book: &str, uid: &str, take: Take) {
    let (open, book, uid) = (Arc::clone(open), book.to_owned(), uid.to_owned());
    tasks::run(async move { runner().resolve(&open, &book, &uid, take).await }, |result| {
        if let Err(error) = result {
            tracing::warn!(%error, "a conflict's choice could not be kept");
        }
    });
}

/// Chooses `open`'s book `book` (named `name`) or no longer, then runs; a book no longer chosen forgets its state.
pub fn choose(open: &Arc<OpenAccount>, book: &str, name: &str, on: bool, then: impl FnOnce() + 'static) {
    let (open, book, name) = (Arc::clone(open), book.to_owned(), name.to_owned());
    tasks::run(async move { runner().choose(&open, &book, &name, on).await }, move |result| {
        if let Err(error) = result {
            tracing::warn!(%error, "an address book's choice could not be kept");
        }
        then();
    });
}

/// Asks before quitting while a run is under way (of the contacts or the calendars from the system), on `window`: quits at
/// once when none is.
pub fn quit_asking(app: &adw::Application) {
    let window = app.active_window();
    let calendars = crate::system_calendars::running();
    let (true, Some(window)) = (running() || calendars, window) else {
        app.quit();
        return;
    };
    let (title, words) = if calendars && !running() {
        ("Quit While Syncing Calendars?", "Cera is still syncing calendars from this computer into Proton. The rest is synced at the next start.")
    } else {
        ("Quit While Syncing Contacts?", "Cera is still syncing contacts from this computer into Proton. The rest is synced at the next start.")
    };
    let dialog = adw::AlertDialog::new(Some(title), Some(words));
    dialog.add_responses(&[("cancel", "_Cancel"), ("quit", "_Quit")]);
    dialog.set_close_response("cancel");
    let app = app.clone();
    dialog.connect_response(Some("quit"), move |_, _| app.quit());
    dialog.present(Some(&window));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gdk_pixbuf::{Colorspace, Pixbuf};

    /// A book's picture kept as a file is made a photo: the largest square of it, at most 180 pixels a side, a JPEG;
    /// a file that is not a picture, or is gone, makes none.
    #[test]
    fn a_picture_file_makes_a_photo_of_at_most_180_pixels_and_anything_else_none() {
        let folder = tempfile::tempdir().expect("a folder");
        let pixbuf = Pixbuf::new(Colorspace::Rgb, false, 8, 1200, 800).expect("a pixbuf");
        pixbuf.fill(0x3584_e4ff);
        let file = folder.path().join("ada.png");
        std::fs::write(&file, pixbuf.save_to_bufferv("png", &[]).expect("a PNG")).expect("written");
        let photo = photo_of_file(&file).expect("a photo");
        assert!(photo.starts_with(&[0xFF, 0xD8, 0xFF]), "a JPEG");
        let made = crate::contacts::photo::load(&photo).expect("read back");
        assert_eq!((made.width(), made.height()), (180, 180));
        let text = folder.path().join("note.txt");
        std::fs::write(&text, "not a picture").expect("written");
        assert_eq!(photo_of_file(&text), None);
        assert_eq!(photo_of_file(&folder.path().join("gone.jpg")), None);
    }
}
