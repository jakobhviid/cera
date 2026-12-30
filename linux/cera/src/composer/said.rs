//! What a composer says as it closes, when the Mail window that would say it is not showing (Cera in the background,
//! a composer begun from the top bar or by `cera --new-message`): a toast in a hidden window is never seen, so a
//! notification says it, with the same button, as `crate::sending` does for a message on its way. While the Mail
//! window shows, the composer's toast says it, in the window itself.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use cera_core::composer::window::{self, DISCARD_UNDO};
use cera_core::sending::flights;
use gtk::prelude::*;
use gtk::{gio, glib};

/// How long a "Draft saved" notification stays, as long as a toast's default.
const SAVED_SHOWN: Duration = Duration::from_secs(8);

thread_local! {
    /// The Undos a "Draft discarded" notification offers, by key, until the hold on the discard ends.
    static UNDOS: RefCell<HashMap<u64, Box<dyn FnOnce()>>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

fn app() -> Option<gio::Application> {
    gio::Application::default()
}

fn saved_id(user_id: &str, id: u64) -> String {
    format!("cera-draft-saved-{user_id}-{id}")
}

/// "Draft saved" with Open (the app's `open-draft`, which opens the draft in a composer, and the Mail window if it is
/// not open), taken away once a toast's time has passed.
pub(super) fn draft_saved(user_id: &str, id: u64, subject: &str) {
    let Some(app) = app() else { return };
    let target = flights::draft_target(user_id, id);
    let notification = gio::Notification::new(window::DRAFT_SAVED);
    if !subject.trim().is_empty() {
        notification.set_body(Some(subject));
    }
    notification.add_button_with_target_value("Open", "app.open-draft", Some(&target.to_variant()));
    notification.set_default_action_and_target_value("app.open-draft", Some(&target.to_variant()));
    let name = saved_id(user_id, id);
    app.send_notification(Some(&name), &notification);
    glib::timeout_add_local_once(SAVED_SHOWN, move || {
        if let Some(app) = gio::Application::default() {
            app.withdraw_notification(&name);
        }
    });
}

/// "Draft discarded" with Undo (the app's `undo-discard`), for as long as the discard is held; `undo` opens the draft
/// again, `gone` lets the discard go ahead, at the end of the hold.
pub(super) fn draft_discarded(undo: impl FnOnce() + 'static, gone: impl FnOnce() + 'static) {
    let Some(app) = app() else {
        gone();
        return;
    };
    let key = NEXT.with(|next| next.replace(next.get() + 1));
    UNDOS.with_borrow_mut(|undos| undos.insert(key, Box::new(undo)));
    let name = format!("cera-draft-discarded-{key}");
    let notification = gio::Notification::new(window::DISCARDED);
    notification.add_button_with_target_value("Undo", "app.undo-discard", Some(&key.to_variant()));
    app.send_notification(Some(&name), &notification);
    glib::timeout_add_local_once(DISCARD_UNDO, move || {
        UNDOS.with_borrow_mut(|undos| undos.remove(&key));
        if let Some(app) = gio::Application::default() {
            app.withdraw_notification(&name);
        }
        gone();
    });
}

/// Undo on a "Draft discarded" notification: the draft opens again, if the hold is still on.
pub fn undo_discard(key: u64) {
    if let Some(undo) = UNDOS.with_borrow_mut(|undos| undos.remove(&key)) {
        undo();
    }
    if let Some(app) = app() {
        app.withdraw_notification(&format!("cera-draft-discarded-{key}"));
    }
}

/// A discard Proton refused, said in a notification.
pub(super) fn not_discarded(words: &str) {
    if let Some(app) = app() {
        let notification = gio::Notification::new(words);
        app.send_notification(None, &notification);
    }
}
