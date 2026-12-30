//! Pictures from Gravatar and Libravatar on GNOME (`cera_core::avatars`): Preferences' switch turns the core's on or
//! off, and this runs each account's fill, its own step: after the first looks, then every [`EVERY`], and at once when
//! turned on. Never on a metered connection, nor while one runs. Once a fill kept a picture, or the switch went off,
//! the avatars shown are drawn again in place (`crate::pictures::refresh`).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::{gio, glib};
use gtk::prelude::*;

use crate::model::Model;
use crate::tasks;

/// How often the fill looks again for new senders: the core's (`running::PICTURES_EVERY`).
pub const EVERY: Duration = cera_core::running::PICTURES_EVERY;

thread_local! {
    static MODEL: RefCell<Weak<Model>> = const { RefCell::new(Weak::new()) };
    static FILLING: Cell<bool> = const { Cell::new(false) };
}

/// Turns the core's pictures on as Preferences says, and starts the fills.
pub fn start(model: &Rc<Model>) {
    // The website icons' fill starts with it: the other kind of sender picture fetched by a step of its own.
    crate::site_icons::start(model);
    MODEL.with_borrow_mut(|kept| *kept = Rc::downgrade(model));
    model.core.avatars().set_on(crate::settings::get().sender_avatars);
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

/// Preferences' switch: on asks now; off stops asking, removes what was fetched and draws the avatars again.
pub fn settings_changed(before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
    if before.sender_avatars == after.sender_avatars {
        return;
    }
    let Some(model) = MODEL.with_borrow(Weak::upgrade) else { return };
    let (avatars, on) = (std::sync::Arc::clone(model.core.avatars()), after.sender_avatars);
    tasks::run(async move { tokio::task::spawn_blocking(move || avatars.set_on(on)).await }, move |_| {
        if on {
            if let Some(model) = MODEL.with_borrow(Weak::upgrade) {
                fill(&model);
            }
        } else {
            crate::pictures::refresh();
        }
    });
}

/// The fill marked running, unmarked on every way out: its task's continuation is dropped on this thread with this in it
/// whether the fill ends, fails or panics, so a panic never stops the fills until Cera restarts.
struct Filling;

impl Filling {
    /// Marks the fill running; none while one runs.
    fn take() -> Option<Self> {
        (!FILLING.replace(true)).then_some(Self)
    }
}

impl Drop for Filling {
    fn drop(&mut self) {
        FILLING.set(false);
    }
}

/// Each open account's fill, one after another, unless off, on a metered connection, or one is running.
pub fn fill(model: &Model) {
    if !model.core.avatars().on() || FILLING.get() || gio::NetworkMonitor::default().is_network_metered() {
        return;
    }
    let Some(running) = Filling::take() else { return };
    let accounts = model.open_accounts();
    tasks::run(
        async move {
            let mut pictures = 0;
            for (_, open) in accounts {
                match open.fill_sender_avatars(cera_core::avatars::GAP).await {
                    Ok(filled) => pictures += filled.pictures,
                    Err(error) => tracing::info!(%error, "an account's senders could not be read for their pictures"),
                }
            }
            pictures
        },
        move |pictures| {
            drop(running);
            if pictures > 0 {
                crate::pictures::refresh();
            }
        },
    );
}
