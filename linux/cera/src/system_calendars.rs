//! Calendars into Proton from the system's calendars, in the background (DESIGN.md, "Calendars from the system";
//! `cera_core::calendar::from_system`, `cera_linux::eds_calendars`): each account's chosen calendars read from
//! Evolution Data Server and synced, one after another on the core's runtime, never on the window's thread, so a first
//! run of thousands of events is minutes of steady requests with its progress in Preferences and the windows free. A
//! run starts a while after the accounts open, then every quarter of an hour, and at once when the person chooses a
//! calendar or answers a question in Preferences; two runs never overlap (one asked for meanwhile runs after). Not
//! while the request guard has stopped anything, nor on a metered connection, unless the person asked. A quit part way
//! leaves Proton and the record consistent, and the next start goes on.
//!
//! What each calendar's last run said, its progress and what it holds back are kept here for Preferences, which
//! listens.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use cera_core::calendar::from_system::{Conflict, SYNC_GAP, Synced, Take};
use cera_core::core::OpenAccount;
use cera_linux::eds_calendars::EdsCalendars;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::model::Model;
use crate::tasks;

/// The first run, after the accounts open and the contacts' first run.
pub const FIRST_AFTER: Duration = Duration::from_secs(55);
/// The time between two runs.
pub const EVERY: Duration = Duration::from_secs(15 * 60);

/// What Preferences shows of one account's calendar.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// Requests done of those the run means to make, while it runs.
    pub running: Option<(usize, usize)>,
    /// The last run's line, and what it holds back.
    pub line: Option<String>,
    pub conflicts: Vec<Conflict>,
    /// Events whose deletions wait for the person: the system's UIDs, names and how many deletions each.
    pub held: Vec<(String, String, usize)>,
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

/// An account's calendar: its user ID and the system calendar's ID. Every account is a key.
type Key = (String, String);

fn states() -> &'static Mutex<HashMap<Key, State>> {
    static STATES: OnceLock<Mutex<HashMap<Key, State>>> = OnceLock::new();
    STATES.get_or_init(Mutex::default)
}

/// The series whose deletions the person said yes to, by account and calendar.
fn allowed() -> &'static Mutex<HashMap<Key, BTreeSet<String>>> {
    static ALLOWED: OnceLock<Mutex<HashMap<Key, BTreeSet<String>>>> = OnceLock::new();
    ALLOWED.get_or_init(Mutex::default)
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);

/// Evolution Data Server's calendars.
pub fn eds() -> &'static EdsCalendars {
    static EDS: OnceLock<EdsCalendars> = OnceLock::new();
    EDS.get_or_init(EdsCalendars::new)
}

thread_local! {
    /// Preferences, listening while it shows the group.
    static LISTENER: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Has `listener` called on the window's thread whenever a calendar's state changes; none stops it.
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

/// The state of `user_id`'s system calendar `source`.
pub fn state(user_id: &str, source: &str) -> State {
    states().lock().map(|states| states.get(&(user_id.to_owned(), source.to_owned())).cloned().unwrap_or_default()).unwrap_or_default()
}

fn set_state(user_id: &str, source: &str, change: impl FnOnce(&mut State)) {
    if let Ok(mut states) = states().lock() {
        change(states.entry((user_id.to_owned(), source.to_owned())).or_default());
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

/// Runs every chosen calendar of `accounts`, one after another, in the background; asked for while one runs, it runs
/// again after.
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
                // Held for one calendar at a time, so signing the account out waits for that calendar alone.
                let Some(open) = account.upgrade() else { continue };
                let chosen = match open.calendars_from_system().await {
                    Ok(chosen) => chosen,
                    Err(error) => {
                        tracing::warn!(%error, "the chosen system calendars could not be read");
                        continue;
                    }
                };
                drop(open);
                for calendar in chosen {
                    let Some(open) = account.upgrade() else { break };
                    sync_one(&open, &calendar.id).await;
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

async fn sync_one(open: &Arc<OpenAccount>, source: &str) {
    let user_id = open.user_id.clone();
    set_state(&user_id, source, |state| state.running = Some((0, 0)));
    let read = eds().events(source).await;
    let key = (user_id.clone(), source.to_owned());
    let yes = allowed().lock().ok().and_then(|allowed| allowed.get(&key).cloned()).unwrap_or_default();
    let progress = {
        let (user_id, source) = (user_id.clone(), source.to_owned());
        move |done, total| set_state(&user_id, &source, |state| state.running = Some((done, total)))
    };
    match open.sync_calendar_from_system(source, read, &yes, SYNC_GAP, progress).await {
        Ok(synced) => {
            tracing::info!(
                made = synced.made,
                changed = synced.changed,
                deleted = synced.deleted,
                unchanged = synced.unchanged,
                asked = synced.asked,
                conflicts = synced.conflicts.len(),
                held = synced.held.len(),
                skipped = synced.skipped.len(),
                stopped = ?synced.stopped,
                "a system calendar synced into Proton"
            );
            if synced.held.is_empty()
                && let Ok(mut allowed) = allowed().lock()
            {
                allowed.remove(&key);
            }
            set_state(&user_id, source, |state| *state = State::from(&synced));
        }
        Err(error) => {
            tracing::warn!(%error, "a system calendar could not be synced into Proton");
            set_state(&user_id, source, |state| {
                state.running = None;
                state.line = Some(format!("Not synced: {error}"));
            });
        }
    }
}

/// The person said yes to the deletions of the series `series` of `open`'s system calendar `source`: they go at the
/// next run, which starts now.
pub fn allow_deletions(open: &Arc<OpenAccount>, source: &str, series: BTreeSet<String>) {
    if let Ok(mut allowed) = allowed().lock() {
        allowed.entry((open.user_id.clone(), source.to_owned())).or_default().extend(series);
    }
    run(vec![Arc::clone(open)]);
}

/// The person took `take` for `conflict` of `open`'s system calendar `source`: kept, then a run.
pub fn resolve(open: &Arc<OpenAccount>, source: &str, conflict: Conflict, take: Take) {
    let (open, source) = (Arc::clone(open), source.to_owned());
    tasks::run(
        {
            let (open, source) = (Arc::clone(&open), source.clone());
            async move { open.resolve_calendar_from_system(&source, &conflict, take).await }
        },
        move |result| match result {
            Ok(()) => run(vec![open]),
            Err(error) => tracing::warn!(%error, "a conflict's choice could not be kept"),
        },
    );
}

/// Chooses `open`'s system calendar `source` (named `name`) into its calendar `into`, or no longer, then runs; a
/// calendar no longer chosen forgets its state.
pub fn choose(open: &Arc<OpenAccount>, source: &str, name: &str, into: Option<String>) {
    let (task_open, source, name) = (Arc::clone(open), source.to_owned(), name.to_owned());
    let user_id = open.user_id.clone();
    let open = Arc::clone(open);
    let on = into.is_some();
    tasks::run(
        {
            let source = source.clone();
            async move { task_open.choose_calendar_from_system(&source, &name, into.as_deref()).await }
        },
        move |result| match result {
            Ok(()) if on => run(vec![open]),
            Ok(()) => {
                if let Ok(mut states) = states().lock() {
                    states.remove(&(user_id, source));
                }
                changed();
            }
            Err(error) => tracing::warn!(%error, "a system calendar's choice could not be kept"),
        },
    );
}
