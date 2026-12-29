//! Contacts into Proton from the system's address books, in the background (DESIGN.md, "Contacts from the system";
//! `cera_core::contacts::sync`, `cera_linux::eds_contacts`): each account's chosen books read from Evolution Data
//! Server and synced, one book after another on the core's runtime, never on the window's thread. A run starts a while
//! after the accounts open, then every quarter of an hour, and at once when the person chooses a book or answers a
//! question in Preferences; two runs never overlap (one asked for meanwhile runs after). Not while the request guard
//! has stopped anything, nor on a metered connection, unless the person asked. A quit part way leaves Proton and the
//! record consistent, and the next start goes on.
//!
//! What each book's last run said, its progress and what it holds back are kept here for Preferences, which listens.

use std::cell::RefCell;
use std::rc::Rc;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use cera_core::contacts::{Conflict, SYNC_GAP, Synced, Take};
use cera_core::core::OpenAccount;
use cera_linux::eds_contacts::EdsContacts;
use adw::prelude::*;
use gtk::gio;
use gtk::glib;

use crate::model::Model;
use crate::tasks;

/// The first run, after the accounts open and the first looks are made.
pub const FIRST_AFTER: Duration = Duration::from_secs(40);
/// The time between two runs.
pub const EVERY: Duration = Duration::from_secs(15 * 60);

/// What Preferences shows of one account's book.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// Requests done of those the run means to make, while it runs.
    pub running: Option<(usize, usize)>,
    /// The last run's line, and what it holds back.
    pub line: Option<String>,
    pub conflicts: Vec<Conflict>,
    /// Deletions waiting for the person: the system's IDs and names.
    pub held: Vec<(String, String)>,
    pub skipped: Vec<(String, String)>,
    pub backup: Option<PathBuf>,
}

impl State {
    fn from(synced: &Synced) -> Self {
        Self {
            running: None,
            line: Some(synced.line()),
            conflicts: synced.conflicts.clone(),
            held: synced.held.clone(),
            skipped: synced.skipped.clone(),
            backup: synced.backup.clone(),
        }
    }
}

/// An account's book: its user ID and the book's ID. Every account is a key.
type Key = (String, String);

/// Each account's books' states.
fn states() -> &'static Mutex<HashMap<Key, State>> {
    static STATES: OnceLock<Mutex<HashMap<Key, State>>> = OnceLock::new();
    STATES.get_or_init(Mutex::default)
}

/// The deletions the person said yes to, by account and book.
fn allowed() -> &'static Mutex<HashMap<Key, BTreeSet<String>>> {
    static ALLOWED: OnceLock<Mutex<HashMap<Key, BTreeSet<String>>>> = OnceLock::new();
    ALLOWED.get_or_init(Mutex::default)
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);

/// Evolution Data Server's address books.
pub fn eds() -> &'static EdsContacts {
    static EDS: OnceLock<EdsContacts> = OnceLock::new();
    EDS.get_or_init(EdsContacts::new)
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
    states().lock().map(|states| states.get(&(user_id.to_owned(), book.to_owned())).cloned().unwrap_or_default()).unwrap_or_default()
}

fn set_state(user_id: &str, book: &str, change: impl FnOnce(&mut State)) {
    if let Ok(mut states) = states().lock() {
        change(states.entry((user_id.to_owned(), book.to_owned())).or_default());
    }
    changed();
}

/// Whether a run is under way: quitting then says so.
pub fn running() -> bool {
    RUNNING.load(Ordering::SeqCst)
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
    if RUNNING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    let weak: Vec<std::sync::Weak<OpenAccount>> = accounts.iter().map(Arc::downgrade).collect();
    drop(accounts);
    tasks::runtime().spawn(async move {
        loop {
            for account in &weak {
                // Held for one book at a time, so signing the account out waits for that book alone.
                let Some(open) = account.upgrade() else { continue };
                let books = match open.system_books().await {
                    Ok(books) => books,
                    Err(error) => {
                        tracing::warn!(%error, "the chosen address books could not be read");
                        continue;
                    }
                };
                drop(open);
                for book in books {
                    let Some(open) = account.upgrade() else { break };
                    sync_one(&open, &book.id).await;
                }
            }
            if !AGAIN.swap(false, Ordering::SeqCst) {
                break;
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        changed();
    });
}

async fn sync_one(open: &Arc<OpenAccount>, book: &str) {
    let user_id = open.user_id.clone();
    set_state(&user_id, book, |state| state.running = Some((0, 0)));
    let read = eds().cards(book).await;
    let key = (user_id.clone(), book.to_owned());
    let yes = allowed().lock().ok().and_then(|allowed| allowed.get(&key).cloned()).unwrap_or_default();
    let progress = {
        let (user_id, book) = (user_id.clone(), book.to_owned());
        move |done, total| set_state(&user_id, &book, |state| state.running = Some((done, total)))
    };
    match open.sync_from_system(book, read, &yes, SYNC_GAP, progress).await {
        Ok(synced) => {
            tracing::info!(
                made = synced.made,
                changed = synced.changed,
                deleted = synced.deleted,
                unchanged = synced.unchanged,
                asked = synced.asked,
                conflicts = synced.conflicts.len(),
                held = synced.held.len(),
                stopped = ?synced.stopped,
                "an address book synced into Proton"
            );
            if synced.held.is_empty()
                && let Ok(mut allowed) = allowed().lock()
            {
                allowed.remove(&key);
            }
            set_state(&user_id, book, |state| *state = State::from(&synced));
        }
        Err(error) => {
            tracing::warn!(%error, "an address book could not be synced into Proton");
            set_state(&user_id, book, |state| {
                state.running = None;
                state.line = Some(format!("Not synced: {error}"));
            });
        }
    }
}

/// The person said yes to the deletions `uids` of `open`'s book `book`: they go at the next run, which starts now.
pub fn allow_deletions(open: &Arc<OpenAccount>, book: &str, uids: BTreeSet<String>) {
    if let Ok(mut allowed) = allowed().lock() {
        allowed.entry((open.user_id.clone(), book.to_owned())).or_default().extend(uids);
    }
    run(vec![Arc::clone(open)]);
}

/// The person took `take` for `conflict` of `open`'s book `book`: kept, then a run.
pub fn resolve(open: &Arc<OpenAccount>, book: &str, conflict: Conflict, take: Take) {
    let (open, book) = (Arc::clone(open), book.to_owned());
    tasks::run(
        {
            let (open, book) = (Arc::clone(&open), book.clone());
            async move { open.resolve_system_conflict(&book, &conflict, take).await }
        },
        move |result| match result {
            Ok(()) => run(vec![open]),
            Err(error) => tracing::warn!(%error, "a conflict's choice could not be kept"),
        },
    );
}

/// Chooses `open`'s book `book` (named `name`) or no longer, then runs; a book no longer chosen forgets its state.
pub fn choose(open: &Arc<OpenAccount>, book: &str, name: &str, on: bool, then: impl FnOnce() + 'static) {
    let (task_open, book, name) = (Arc::clone(open), book.to_owned(), name.to_owned());
    let user_id = open.user_id.clone();
    let open = Arc::clone(open);
    tasks::run(
        {
            let book = book.clone();
            async move { task_open.choose_system_book(&book, &name, on).await }
        },
        move |result| {
            match result {
                Ok(()) if on => run(vec![open]),
                Ok(()) => {
                    if let Ok(mut states) = states().lock() {
                        states.remove(&(user_id, book));
                    }
                    changed();
                }
                Err(error) => tracing::warn!(%error, "an address book's choice could not be kept"),
            }
            then();
        },
    );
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
