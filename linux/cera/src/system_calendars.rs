//! Calendars into Proton from the system's calendars, in the background (DESIGN.md, "Calendars from the system";
//! `cera_core::system_calendars`, `cera_linux::eds_calendars`): the core's runner over Evolution Data Server's
//! calendars, the one the Mac's core process runs over EventKit. It syncs each account's chosen calendars one after
//! another on the core's runtime, never on the window's thread, so a first run of thousands of events is minutes of
//! steady requests with its progress in Preferences and the windows free. What is GNOME's here is when a run starts: a
//! while after the accounts open ([`FIRST_AFTER`]), then as the calendar changes (EDS's view signals, followed by the core:
//! `cera_core::system_changes`), a timed run every quarter of an hour ([`EVERY`]) only for a source that cannot be
//! followed, and at once when the person chooses a calendar or answers a question in Preferences; never while the request guard has stopped
//! anything, nor on a metered connection, unless the person asked. Two runs never overlap (one asked for meanwhile
//! runs after), and a quit part way leaves Proton and the record consistent: the next start goes on.
//!
//! Preferences listens for the runner's state changes (its `told` channel, carried to the window's thread).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use cera_core::calendar::from_system::Take;
use cera_core::core::OpenAccount;
use cera_core::system_calendars::Runner;
use cera_linux::eds_calendars::EdsCalendars;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::model::Model;
use crate::tasks;

pub use cera_core::system_calendars::{EVERY, FIRST_AFTER, State};

/// Evolution Data Server's calendars.
pub fn eds() -> &'static Arc<EdsCalendars> {
    static EDS: OnceLock<Arc<EdsCalendars>> = OnceLock::new();
    EDS.get_or_init(|| Arc::new(EdsCalendars::new()))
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
    runner().state(user_id, source)
}

/// Whether a run is under way: quitting then says so.
pub fn running() -> bool {
    runner().running()
}

/// Starts the runs for `model`'s accounts: the first after [`FIRST_AFTER`], then every [`EVERY`] for the calendars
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

/// Hears the system's changes of the calendars chosen in `accounts`, and runs each when it changes, in place of the
/// timed run where EDS can say them; called whenever the accounts open or close.
pub fn follow(accounts: Vec<Arc<OpenAccount>>) {
    tasks::runtime().spawn(async move { runner().follow(accounts).await });
}

/// A run the person did not ask for: not while the request guard has stopped anything, nor on a metered connection.
/// The first covers every chosen calendar (what changed while Cera was not running); the later ones those whose changes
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

/// The person said yes to the deletions waiting in `open`'s system calendar `source`: they go at the next run, which
/// starts now.
pub fn allow_deletions(open: &Arc<OpenAccount>, source: &str) {
    let _in_runtime = tasks::runtime().enter();
    runner().allow_deletions(open, source);
}

/// The person took `take` for the conflict of the series `series` of `open`'s system calendar `source`: kept, then a
/// run.
pub fn resolve(open: &Arc<OpenAccount>, source: &str, series: &str, take: Take) {
    let (open, source, series) = (Arc::clone(open), source.to_owned(), series.to_owned());
    tasks::run(async move { runner().resolve(&open, &source, &series, take).await }, |result| {
        if let Err(error) = result {
            tracing::warn!(%error, "a conflict's choice could not be kept");
        }
    });
}

/// Chooses `open`'s system calendar `source` (named `name`) into its calendar `into`, or no longer, then runs; a
/// calendar no longer chosen forgets its state.
pub fn choose(open: &Arc<OpenAccount>, source: &str, name: &str, into: Option<String>) {
    let (open, source, name) = (Arc::clone(open), source.to_owned(), name.to_owned());
    tasks::run(async move { runner().choose(&open, &source, &name, into.as_deref()).await }, |result| {
        if let Err(error) = result {
            tracing::warn!(%error, "a system calendar's choice could not be kept");
        }
    });
}
