//! Contacts into Proton from the system's address books, in the background (DESIGN.md, "Contacts from the system";
//! `cera_core::system_contacts`, `cera_linux::eds_contacts`): the core's runner over Evolution Data Server's address
//! books, the one the Mac's core process runs over its own. It syncs each account's chosen books one after another on
//! the core's runtime, never on the window's thread, with the core's state and words. What is GNOME's here is when a
//! run starts: a while after the accounts open ([`FIRST_AFTER`]), then every quarter of an hour ([`EVERY`]), and at
//! once when the person chooses a book or answers a question in Preferences; never while the request guard has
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
    EDS.get_or_init(|| Arc::new(EdsContacts::new()))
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

/// Starts the runs for `model`'s accounts: the first after [`FIRST_AFTER`], then every [`EVERY`].
pub fn start(model: &Rc<Model>) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let weak = Rc::downgrade(model);
    glib::timeout_add_local_once(FIRST_AFTER, move || {
        let Some(model) = weak.upgrade() else { return };
        background_run(&model);
        let weak = Rc::downgrade(&model);
        glib::timeout_add_local(EVERY, move || {
            let Some(model) = weak.upgrade() else { return glib::ControlFlow::Break };
            background_run(&model);
            glib::ControlFlow::Continue
        });
    });
}

/// A run the person did not ask for: not while the request guard has stopped anything, nor on a metered connection.
fn background_run(model: &Model) {
    if !model.core.guard().stops_made().is_empty() || gio::NetworkMonitor::default().is_network_metered() {
        return;
    }
    run(model.open_accounts().into_iter().map(|(_, open)| open).collect());
}

/// Runs every chosen book of `accounts`, one after another, in the background; asked for while one runs, it runs again
/// after.
pub fn run(accounts: Vec<Arc<OpenAccount>>) {
    // The runner spawns its task on the runtime it is called in.
    let _in_runtime = tasks::runtime().enter();
    runner().run(accounts);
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
