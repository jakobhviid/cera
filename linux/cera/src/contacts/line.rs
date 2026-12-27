//! Whether Proton can be reached, said in the Contacts window (DESIGN.md, "The Contacts window", Offline): the list and
//! the cards the store holds are shown as they are, so offline there is nothing to fail, only a change to refuse in
//! words; one banner says so, and goes when the SDK's network monitor has the account back. The check asks Proton
//! nothing (`OpenAccount::offline`).

use std::time::Duration;

use gtk::glib;

use super::ContactsWindow;

/// How often the window looks, asking nothing, whether the account is offline.
const LOOK: u32 = 3;

/// The banner's words: the contacts shown are what this computer holds, and a change needs the line.
pub(super) const OFFLINE: &str = "Offline: showing what this computer has. Contacts can be edited once Cera is back online.";

/// The banner under the list's header, hidden until the account is offline.
pub(super) fn banner() -> adw::Banner {
    adw::Banner::builder().title(OFFLINE).revealed(false).build()
}

impl ContactsWindow {
    /// Looks every few seconds, asking Proton nothing, whether an account is offline, and says so once in one banner.
    pub(super) fn watch_line(&self) {
        let inner = self.inner();
        if inner.line_check.borrow().is_some() {
            return;
        }
        self.look_at_line();
        let weak = std::rc::Rc::downgrade(&self.0);
        let check = glib::timeout_add_seconds_local(LOOK, move || {
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            ContactsWindow(inner).look_at_line();
            glib::ControlFlow::Continue
        });
        inner.line_check.replace(Some(check));
    }

    pub(super) fn stop_watching_line(&self) {
        if let Some(check) = self.inner().line_check.take() {
            check.remove();
        }
    }

    fn look_at_line(&self) {
        let offline = self.inner().model.borrow().as_ref().is_some_and(|model| model.open_accounts().iter().any(|(_, open)| open.offline()));
        self.say_line(offline);
    }

    /// Says whether the line is out (`offline`), in the banner. Back online, a card shown without its details because
    /// they could not be fetched is asked for once: the person's own use of the contact.
    pub(super) fn say_line(&self, offline: bool) {
        let inner = self.inner();
        let was = inner.was_offline.replace(offline);
        inner.line_banner.set_revealed(offline);
        if was && !offline && self.shown_read().is_some_and(|read| read.worth_retrying()) && !self.is_editing() {
            // A moment, for the SDK's own first requests after the line is back.
            let this = self.clone();
            glib::timeout_add_local_once(Duration::from_secs(1), move || this.try_again());
        }
    }
}

#[cfg(test)]
mod tests {
    use adw::prelude::*;
    use gtk::gio;

    use super::*;
    use crate::contacts::edit::{Kept, Undo};

    fn window(id: &str) -> ContactsWindow {
        let app = adw::Application::builder().application_id(id).build();
        let _ = app.register(gio::Cancellable::NONE);
        ContactsWindow::new(&app)
    }

    /// Offline is said in one banner, however often it is looked at, and the banner goes when the account is back.
    #[test]
    fn offline_is_one_banner_that_goes_when_the_account_is_back() {
        crate::gtk_test::run("offline_is_one_banner_that_goes_when_the_account_is_back", || {
            let window = window("dk.hviid.cera.test.contacts.line");
            let banner = window.inner().line_banner.clone();
            assert!(!banner.is_revealed(), "online, nothing said");
            window.say_line(true);
            window.say_line(true);
            assert!(banner.is_revealed());
            assert_eq!(banner.title().as_str(), OFFLINE);
            assert!(OFFLINE.starts_with("Offline: showing what this computer has"), "in words");
            window.say_line(false);
            assert!(!banner.is_revealed(), "back online, the banner goes");
        });
    }

    /// A change of an account that is not open is not offered to Ctrl+Z, and the action is dimmed.
    #[test]
    fn an_undo_of_an_account_that_is_not_open_is_not_offered() {
        crate::gtk_test::run("an_undo_of_an_account_that_is_not_open_is_not_offered", || {
            let window = window("dk.hviid.cera.test.contacts.undo");
            window.inner().undos.borrow_mut().push(Kept {
                undo: Undo::Made { user_id: "gone".to_owned(), id: 1, fields: Box::default() },
                at: std::time::Instant::now(),
            });
            assert!(!window.has_undo(), "no account is open");
            assert!(window.inner().undos.borrow().is_empty(), "forgotten");
        });
    }
}
