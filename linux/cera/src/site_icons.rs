//! Website icons on GNOME (`cera_core::site_icons`): Preferences' switch, Website Icons, turns the core's on or off,
//! and this runs each account's fill, its own step: after the first looks, then every [`EVERY`], and at once when
//! turned on. Never on a metered connection, offline, nor while one runs: never when a message shows, arrives or is
//! opened. Once a fill kept an icon, or the switch went off, the avatars shown are drawn again in place
//! (`crate::pictures::refresh`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib};

use crate::model::Model;
use crate::tasks;

/// How often the fill looks again for new domains: it asks only for what is not kept.
pub const EVERY: Duration = Duration::from_secs(20 * 60);

thread_local! {
    static MODEL: RefCell<Weak<Model>> = const { RefCell::new(Weak::new()) };
    /// The accounts whose fill is running.
    static FILLING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Turns the core's icons on or off as Preferences says, and starts the fills.
pub fn start(model: &Rc<Model>) {
    MODEL.with_borrow_mut(|kept| *kept = Rc::downgrade(model));
    model.core.site_icons().set_on(crate::settings::get().website_icons);
    let weak = Rc::downgrade(model);
    glib::timeout_add_local_once(crate::contacts::FILL_AFTER, move || {
        if let Some(model) = weak.upgrade() {
            fill(&model);
        }
    });
    let weak = Rc::downgrade(model);
    glib::timeout_add_local(EVERY, move || match weak.upgrade() {
        Some(model) => {
            fill(&model);
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
}

/// Preferences' switch: on asks now; off stops asking, removes what was kept and draws the avatars again.
pub fn settings_changed(before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
    if before.website_icons == after.website_icons {
        return;
    }
    let Some(model) = MODEL.with_borrow(Weak::upgrade) else { return };
    let (icons, on) = (std::sync::Arc::clone(model.core.site_icons()), after.website_icons);
    tasks::run(async move { tokio::task::spawn_blocking(move || icons.set_on(on)).await }, move |_| {
        if on {
            if let Some(model) = MODEL.with_borrow(Weak::upgrade) {
                fill(&model);
            }
        } else {
            crate::pictures::refresh();
        }
    });
}

/// Each open account's fill, its own task: one that fails or is slow (an account offline, a site that hangs) holds
/// back no other's, and the core's one lock keeps their requests one at a time. Nothing when off, offline or on a
/// metered connection; an account's next fill waits for its running one.
pub fn fill(model: &Model) {
    let network = gio::NetworkMonitor::default();
    if !model.core.site_icons().on() || network.is_network_metered() || !network.is_network_available() {
        return;
    }
    for (account, open) in model.open_accounts() {
        let user_id = account.user_id;
        if !FILLING.with_borrow_mut(|filling| filling.insert(user_id.clone())) {
            continue;
        }
        tasks::run(
            async move {
                match open.fill_website_icons(cera_core::site_icons::GAP).await {
                    Ok(filled) => {
                        tracing::info!(searched = filled.searched, icons = filled.icons, "website icons filled");
                        filled.icons
                    }
                    Err(error) => {
                        tracing::info!(%error, "an account's senders could not be read for their website icons");
                        0
                    }
                }
            },
            move |icons| {
                FILLING.with_borrow_mut(|filling| filling.remove(&user_id));
                if icons > 0 {
                    crate::pictures::refresh();
                }
            },
        );
    }
}
