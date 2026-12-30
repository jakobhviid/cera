//! The content index's fill on GNOME (docs/design/caching.md, "Content search (step 5)"; `cera_core::content_search`):
//! what holds it back here, and when it starts. The core paces it, one request at a time across every account, and
//! asks before each request whether it may go: never on a metered connection or with Power Saver on, never once the
//! request guard has stopped anything, and only while a Cera window is open (with none, Run in Background, it waits).
//! Each account's fill starts a while after the core opens, beside the contacts' cards, and again when what held it
//! back lifts; an account with content search off has nothing to start.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::model::Model;
use crate::tasks;

/// How long after the core opens the fills start: the core's start-up order (`running`).
pub const START_AFTER: Duration = cera_core::running::FILL_AFTER;

/// How often whether a window is open is looked at.
const LOOK_EVERY: Duration = cera_core::running::IN_USE_LOOK_EVERY;

thread_local! {
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

/// Sets what holds the fills back, and starts them after [`START_AFTER`]; once a process.
pub fn start(model: &Rc<Model>) {
    if STARTED.replace(true) {
        return;
    }
    let network = gio::NetworkMonitor::default();
    let power = gio::PowerProfileMonitor::get_default();
    let metered = Arc::new(AtomicBool::new(network.is_network_metered()));
    let saver = Arc::new(AtomicBool::new(power.is_power_saver_enabled()));
    {
        let (metered, saver) = (Arc::clone(&metered), Arc::clone(&saver));
        let held = move || metered.load(Ordering::SeqCst) || saver.load(Ordering::SeqCst);
        model.core.content_pace().set_held_back(Arc::new(held), Arc::clone(model.core.guard()));
    }
    {
        let weak = Rc::downgrade(model);
        network.connect_network_changed(move |network, available| {
            metered.store(network.is_network_metered(), Ordering::SeqCst);
            // Back online or off a metered connection: a fill that stopped goes on from its checkpoint.
            if available && let Some(model) = weak.upgrade() {
                fill(&model);
            }
        });
    }
    {
        let weak = Rc::downgrade(model);
        power.connect_power_saver_enabled_notify(move |power| {
            saver.store(power.is_power_saver_enabled(), Ordering::SeqCst);
            if let Some(model) = weak.upgrade() {
                fill(&model);
            }
        });
        // The monitor lives as long as the process, for its signal.
        std::mem::forget(power);
    }
    {
        let core = Arc::clone(&model.core);
        let look = move || {
            let open = gio::Application::default()
                .and_downcast::<gtk::Application>()
                .is_some_and(|app| app.windows().iter().any(|window| window.is_visible()));
            core.content_pace().set_in_use(open);
            glib::ControlFlow::Continue
        };
        look();
        glib::timeout_add_local(LOOK_EVERY, look);
    }
    let weak = Rc::downgrade(model);
    glib::timeout_add_local_once(START_AFTER, move || {
        if let Some(model) = weak.upgrade() {
            fill(&model);
        }
    });
}

/// Starts each open account's fill that is on and not done, unless held back now; a running one runs on. Asks
/// Proton nothing itself: the fill's own requests wait for the pace.
pub fn fill(model: &Model) {
    if !STARTED.get() || !model.core.guard().stops_made().is_empty() || gio::NetworkMonitor::default().is_network_metered() {
        return;
    }
    let accounts = model.open_accounts().into_iter().map(|(_, open)| open).collect();
    // What holds the fill back was looked at above, as it begins.
    let held_back: cera_core::running::fills::HeldBack = Arc::new(|| false);
    tasks::runtime().spawn(cera_core::running::fills::content_search(accounts, Arc::clone(model.core.guard()), held_back));
}
