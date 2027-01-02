//! "Only in Work" (DESIGN.md, "Accounts", "The Contacts window looks like one account while copies are on"): while
//! Work holds copies of Private's contacts, the contacts Work has of its own (not brought in yet, or added in its web
//! interface) are listed apart in the sidebar, each with a way into the main account: **Bring In** moves the contacts
//! selected into Private (matched by address, copied back to Work as copies), **Delete…** removes them from Work after
//! a backup. Both are the bond's own acts (`cera_core::contacts::bond::move_to_main`, `delete_outside`), the ones the
//! Sync page makes for what was added outside Cera; the words are the core's (`bond::say`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::contacts::bond::{self, Options, say};

use super::{ContactsWindow, Filter, label};
use crate::{settings, tasks};

/// What the bar's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    BringIn,
    Delete,
}

/// What the bar tells when a button is pressed.
type Asked = Rc<RefCell<Option<Rc<dyn Fn(Act)>>>>;

/// The line and the two buttons above the list of "Only in Work".
pub(super) struct Bar {
    root: gtk::Box,
    note: gtk::Label,
    bring: gtk::Button,
    delete: gtk::Button,
    asked: Asked,
}

impl Bar {
    pub(super) fn new() -> Self {
        let note = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).css_classes(["caption", "dimmed"]).build();
        let bring = gtk::Button::builder().label(say::BRING_IN).valign(gtk::Align::Center).build();
        let delete = gtk::Button::builder().label("Delete…").valign(gtk::Align::Center).css_classes([crate::deleting::CLASS]).build();
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).margin_bottom(6).margin_start(12).margin_end(12).visible(false).build();
        let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        buttons.append(&bring);
        buttons.append(&delete);
        root.append(&note);
        root.append(&buttons);
        let asked: Asked = Rc::default();
        for (button, act) in [(&bring, Act::BringIn), (&delete, Act::Delete)] {
            let asked = Rc::clone(&asked);
            button.connect_clicked(move |_| {
                let listener = asked.borrow().clone();
                if let Some(listener) = listener {
                    listener(act);
                }
            });
        }
        Self { root, note, bring, delete, asked }
    }

    pub(super) fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub(super) fn connect(&self, listener: impl Fn(Act) + 'static) {
        self.asked.replace(Some(Rc::new(listener)));
    }

    /// Shown with `note` while "Only in Work" is the list, its buttons for the contacts selected; hidden with none.
    pub(super) fn show(&self, note: Option<&str>, selected: usize) {
        self.root.set_visible(note.is_some());
        if let Some(note) = note {
            self.note.set_label(note);
        }
        self.bring.set_sensitive(selected > 0);
        self.delete.set_sensitive(selected > 0);
    }

    #[cfg(test)]
    fn state(&self) -> (bool, bool, bool) {
        (self.root.is_visible(), self.bring.is_sensitive(), self.delete.is_sensitive())
    }
}

impl ContactsWindow {
    /// The accounts a new contact or an import is made in, by user ID and label: every account, but while copies are on
    /// those that hold no copies of another's, so the main account's is the one address book and nobody is asked.
    pub(super) fn makes_in(&self) -> Vec<(String, String)> {
        self.inner().held.borrow().iter().filter(|held| held.follows.is_none()).map(|held| (held.account.user_id.clone(), label(&held.account))).collect()
    }

    /// The follower whose own contacts the list shows and its main account, with their labels, while "Only in Work" is the
    /// list: `(follower, its label, main, its label)`.
    fn only_in_accounts(&self) -> Option<(Arc<cera_core::core::OpenAccount>, String, Arc<cera_core::core::OpenAccount>, String)> {
        let inner = self.inner();
        let Filter::Only { user_id } = &*inner.filter.borrow() else { return None };
        let held = inner.held.borrow();
        let follower = held.iter().find(|held| held.account.user_id == *user_id)?;
        let main = held.iter().find(|held| Some(&held.account.user_id) == follower.follows.as_ref())?;
        Some((Arc::clone(&follower.open), label(&follower.account), Arc::clone(&main.open), label(&main.account)))
    }

    /// The bar above the list, as the filter and the selection stand.
    pub(super) fn update_only_in(&self) {
        let inner = self.inner();
        let shown = self.only_in_accounts().map(|(_, follower, _, main)| say::only_in_note(&main, &follower));
        // Only the contacts of the list count: a card chosen in another list is not one to bring in.
        let selected = self.only_in_chosen().len();
        inner.only_in.show(shown.as_deref(), selected);
    }

    /// The contacts selected in "Only in Work", by their IDs in the follower's store.
    fn only_in_chosen(&self) -> Vec<u64> {
        let inner = self.inner();
        let Filter::Only { user_id } = &*inner.filter.borrow() else { return Vec::new() };
        let keys = inner.chosen.borrow().clone();
        keys.iter().filter_map(|key| self.entry(key)).filter(|entry| entry.user_id == *user_id).map(|entry| entry.id).collect()
    }

    pub(super) fn only_in_act(&self, act: Act) {
        let Some((follower, follower_label, main, main_label)) = self.only_in_accounts() else { return };
        let ids = self.only_in_chosen();
        if ids.is_empty() {
            return;
        }
        match act {
            Act::BringIn => {
                let options = Options::from_preferences(&settings::get());
                let this = self.clone();
                tasks::run(async move { bond::move_to_main(&main, &follower, &ids, &options).await.map_err(|error| error.to_string()) }, move |done| {
                    match done {
                        Ok(ran) => {
                            // The runner copies what was brought in back to the follower as copies.
                            crate::contacts_area::bond_changed();
                            this.toast(&say::moved(&main_label, &ran));
                        }
                        Err(problem) => this.toast(&format!("{}: {problem}", say::NOT_MOVED)),
                    }
                });
            }
            Act::Delete => {
                let dialog = adw::AlertDialog::builder().heading(say::delete_heading(&follower_label, ids.len())).body(say::DELETE_BODY_HERE).build();
                dialog.add_response("cancel", "Cancel");
                dialog.add_response("delete", "Delete");
                dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
                dialog.set_close_response("cancel");
                let this = self.clone();
                dialog.connect_response(Some("delete"), move |_, _| {
                    let (follower, ids, this) = (Arc::clone(&follower), ids.clone(), this.clone());
                    tasks::run(async move { bond::delete_outside(&follower, say::DELETE_WHY, &ids).await.map_err(|error| error.to_string()) }, move |done| match done {
                        Ok(ran) => this.toast(&say::deleted(&ran)),
                        Err(problem) => this.toast(&format!("{}: {problem}", say::NOT_DELETED)),
                    });
                });
                dialog.present(Some(self.window()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar is there only while "Only in Work" is the list, and its buttons wait for a contact selected.
    #[test]
    fn the_bar_shows_only_in_only_in_and_its_buttons_wait_for_a_selection() {
        crate::gtk_test::run("the_bar_shows_only_in_only_in_and_its_buttons_wait_for_a_selection", || {
            let bar = Bar::new();
            assert!(!bar.state().0, "hidden until \"Only in Work\" is the list");
            bar.show(Some(&say::only_in_note("Private", "Work")), 0);
            assert_eq!(bar.state(), (true, false, false), "nothing selected: nothing to bring in");
            bar.show(Some("x"), 2);
            assert_eq!(bar.state(), (true, true, true));
            bar.show(None, 2);
            assert!(!bar.state().0, "another list: no bar");
        });
    }
}
