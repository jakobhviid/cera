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

/// An account's fill marked running in [`FILLING`], unmarked on every way out: when the fill ends, fails, panics or is
/// cancelled, its task's continuation is dropped on this thread with this in it, so a fill that panicked never holds
/// back that account's fills until Cera restarts.
struct Filling(String);

impl Filling {
    /// Marks `user_id`'s fill running; none while one runs.
    fn take(user_id: &str) -> Option<Self> {
        FILLING.with_borrow_mut(|filling| filling.insert(user_id.to_owned())).then(|| Self(user_id.to_owned()))
    }
}

impl Drop for Filling {
    fn drop(&mut self) {
        FILLING.with_borrow_mut(|filling| filling.remove(&self.0));
    }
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
        let Some(running) = Filling::take(&account.user_id) else { continue };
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
                drop(running);
                if icons > 0 {
                    crate::pictures::refresh();
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An account's fill is marked running while its mark lives, one at a time, and unmarked however the mark goes
    /// (the fill's end, or its continuation dropped unrun when the fill panicked).
    #[test]
    fn a_fill_is_unmarked_on_every_way_out() {
        let running = Filling::take("a").expect("none ran");
        assert!(Filling::take("a").is_none(), "one at a time");
        let other = Filling::take("b").expect("another account's own");
        drop(running);
        assert!(Filling::take("a").is_some(), "unmarked when its mark went");
        // A continuation that never runs (its task panicked) drops what it held: the mark with it.
        let held = Filling::take("c").expect("none ran");
        let then = move |_: usize| drop(held);
        drop(then);
        assert!(Filling::take("c").is_some(), "unmarked with the continuation unrun");
        drop(other);
    }
}
