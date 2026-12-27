//! Making, changing and deleting contacts in the Contacts window (DESIGN.md, "The Contacts window"): Edit and New
//! Contact turn the card into the form (`form.rs`) and Save writes it through the core, which signs and encrypts
//! Proton's cards and keeps the store current at once, so the list shows the change as it is made; Delete asks first,
//! for one contact or every one selected; the card's groups are joined and left on a plan that has them. A change
//! is taken back with Ctrl+Z and the toast's Undo where Proton's cards allow (an edit, a new contact, a group): a
//! deleted contact is not (it asked first), as Delete Forever in Mail.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::contacts::ContactFields;
use gtk::gio;

use super::{ContactsWindow, Pending, form};
use crate::model::label;
use crate::tasks;

/// What the form in the card is for.
#[derive(Clone, Debug, Default)]
pub struct Editing {
    /// The contact changed, or none for a new one.
    pub id: Option<u64>,
    pub user_id: String,
    /// What has happened to the contact on another device since the form was filled.
    pub elsewhere: Elsewhere,
    /// Save is writing: what the store rings for then is the save's own.
    pub saving: bool,
}

/// What has happened to the contact under an open form on another device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Elsewhere {
    #[default]
    Nothing,
    /// Changed: what the person changed here is kept, and a save takes the rest from the new version
    /// (`ContactFields` `merged`, in the core).
    Changed,
    /// Deleted: nothing is ever written into it; the person saves what they typed as a new contact, or discards it.
    Deleted,
}

/// A change Ctrl+Z takes back.
#[derive(Clone, Debug)]
pub enum Undo {
    /// A contact changed from `before` to `after`.
    Edit { user_id: String, id: u64, before: Box<ContactFields>, after: Box<ContactFields> },
    /// A contact made.
    Made { user_id: String, id: u64 },
    /// A contact's addresses put in the group (`joined`) or taken out of it.
    Group { user_id: String, id: u64, group: String, addresses: Vec<String>, joined: bool },
}

impl Undo {
    pub(super) fn contact(&self) -> (&str, u64) {
        match self {
            Self::Edit { user_id, id, .. } | Self::Made { user_id, id } | Self::Group { user_id, id, .. } => (user_id, *id),
        }
    }

    /// The contact it is for, numbered anew.
    fn moved(&mut self, to: u64) {
        match self {
            Self::Edit { id, .. } | Self::Made { id, .. } | Self::Group { id, .. } => *id = to,
        }
    }
}

/// How many changes Ctrl+Z goes back through.
const KEPT: usize = 10;
/// How long a change waits for Proton before it is said to be slow (the store has it already).
const PROTON_WAITS: Duration = Duration::from_secs(60);

/// The header bars' buttons that editing turns around.
pub struct Buttons {
    pub new: gtk::Button,
    pub edit: gtk::Button,
    pub cancel: gtk::Button,
    pub save: gtk::Button,
    pub menu: gtk::MenuButton,
    pub header: adw::HeaderBar,
}

impl Buttons {
    pub fn new() -> Self {
        let new = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .action_name("win.new-contact")
            .tooltip_text(crate::tooltips::contacts("new-contact", "New Contact"))
            .build();
        new.update_property(&[gtk::accessible::Property::Label("New Contact")]);
        let edit = gtk::Button::builder().label("Edit").action_name("win.edit-contact").tooltip_text(crate::tooltips::contacts("edit-contact", "Edit Contact")).build();
        let cancel = gtk::Button::builder().label("Cancel").action_name("win.cancel-edit").visible(false).tooltip_text("Cancel (Escape)").build();
        let save = gtk::Button::builder().label("Save").action_name("win.save-contact").visible(false).css_classes(["suggested-action"]).tooltip_text("Save (Ctrl+S)").build();
        let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Contact Menu").build();
        Self { new, edit, cancel, save, menu, header: adw::HeaderBar::new() }
    }
}

impl ContactsWindow {
    pub(super) fn is_editing(&self) -> bool {
        self.inner().editing.borrow().is_some()
    }

    /// The actions the commands table names, enabled as the window stands: a contact is made, changed or deleted
    /// when none is being edited, Edit once the card is read, Delete for what is selected, Undo when something can be
    /// taken back and no text field wants Ctrl+Z.
    pub(super) fn update_commands(&self) {
        let inner = self.inner();
        let editing = self.is_editing();
        let one = inner.selected.borrow().is_some();
        let typing = inner.search.has_focus() || inner.search.focus_child().is_some();
        let set = |name: &str, on: bool| {
            if let Some(action) = inner.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        set("new-contact", !editing && inner.model.borrow().is_some());
        set("edit-contact", !editing && one && self.editable_card().is_some());
        set("delete-contacts", !editing && !inner.chosen.borrow().is_empty());
        set("undo", !editing && !typing && !inner.undos.borrow().is_empty());
        set("save-contact", editing);
        set("cancel-edit", editing);
    }

    /// Edit Contact: the card of the contact shown, as a form.
    pub(super) fn begin_edit(&self) {
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        let (Some(entry), Some(card)) = (self.selected_entry(), self.editable_card()) else { return };
        let Some(account) = inner.held.borrow().iter().find(|held| held.account.user_id == entry.user_id).map(|held| label(&held.account)) else { return };
        inner.form.set_accounts(&[(entry.user_id.clone(), account)], 0);
        inner.form.fill(&ContactFields::from(card));
        inner.form.elsewhere(None);
        inner.editing.replace(Some(Editing { id: Some(entry.id), user_id: entry.user_id, ..Editing::default() }));
        self.enter_editing("Edit Contact");
    }

    /// New Contact: an empty form, or one with `name` and `address` (Add to Contacts…), in the account chosen: with
    /// two accounts the person is asked, the first choice the account of the group shown, else of the card shown.
    pub(super) fn begin_new(&self, prefill: Option<(&str, &str)>, account: Option<&str>) {
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        let held = inner.held.borrow();
        if held.is_empty() {
            return;
        }
        let accounts: Vec<(String, String)> = held.iter().map(|held| (held.account.user_id.clone(), label(&held.account))).collect();
        // The account asked for (the one a message came to), else the group shown's, else the card shown's.
        let preferred = account.map(str::to_owned).or_else(|| match &*inner.filter.borrow() {
            super::Filter::Group { user_id, .. } => Some(user_id.clone()),
            super::Filter::All => self.selected_entry().map(|entry| entry.user_id),
        });
        let first = preferred.and_then(|user| held.iter().position(|held| held.account.user_id == user)).unwrap_or(0);
        let user_id = held[first].account.user_id.clone();
        drop(held);
        let (name, address) = prefill.unwrap_or_default();
        let fields = ContactFields {
            name: name.to_owned(),
            emails: if address.is_empty() { Vec::new() } else { vec![address.to_owned()] },
            ..ContactFields::default()
        };
        inner.form.fill(&fields);
        inner.form.elsewhere(None);
        inner.form.set_accounts(&accounts, first);
        inner.editing.replace(Some(Editing { id: None, user_id, ..Editing::default() }));
        self.enter_editing("New Contact");
    }

    /// The card's page shows the form, with Cancel and Save in the header and the list out of reach until it is done.
    fn enter_editing(&self, title: &str) {
        let inner = self.inner();
        inner.card.show_form(inner.form.widget());
        inner.card_page.set_title(title);
        inner.buttons.header.set_show_title(true);
        inner.buttons.edit.set_visible(false);
        inner.buttons.menu.set_visible(false);
        inner.buttons.cancel.set_visible(true);
        inner.buttons.save.set_visible(true);
        inner.list_page.set_sensitive(false);
        inner.nav.set_show_content(true);
        self.update_commands();
        self.form_changed(false);
        inner.form.focus_name();
    }

    /// The form changed (`touched`: by the person, so what is wrong with it is said): Save is for fields that are
    /// right, and for an existing contact, changed.
    pub(super) fn form_changed(&self, touched: bool) {
        let inner = self.inner();
        let Some(editing) = inner.editing.borrow().clone() else { return };
        self.tell_elsewhere(&editing);
        // Its account signed out under it: what was typed stays, and nothing can be saved.
        if let Some(lost) = self.account_lost(&editing) {
            inner.form.say(Some(&lost));
            inner.buttons.save.set_sensitive(false);
            return;
        }
        // Its contact was deleted elsewhere: nothing is written into it (the form's buttons are the way on).
        if editing.elsewhere == Elsewhere::Deleted {
            inner.buttons.save.set_sensitive(false);
            return;
        }
        match inner.form.fields() {
            Ok(_) => {
                inner.form.say(None);
                inner.buttons.save.set_sensitive(editing.id.is_none() || inner.form.is_changed());
            }
            Err(problem) => {
                inner.form.say(touched.then_some(problem.as_str()));
                inner.buttons.save.set_sensitive(false);
            }
        }
    }

    /// The account the form saves into: the contact's own for an edit, else the one chosen, by key.
    fn form_account(&self, editing: &Editing) -> Option<String> {
        match editing.id {
            Some(_) => Some(editing.user_id.clone()),
            None => self.inner().form.account().map(|(user_id, _)| user_id),
        }
    }

    /// Why the form cannot save when its account is no longer open, in words.
    fn account_lost(&self, editing: &Editing) -> Option<String> {
        let inner = self.inner();
        let user_id = self.form_account(editing)?;
        if self.open_of(&user_id).is_some() {
            return None;
        }
        let label = inner.form.account().map(|(_, label)| label).unwrap_or_default();
        Some(match editing.id {
            Some(_) => format!("{label} was signed out, so this change cannot be saved"),
            None => format!("{label} was signed out, so the contact cannot be made there; choose another account, or Cancel"),
        })
    }

    /// The form closed, saved or not: the card is back.
    pub(super) fn leave_editing(&self) {
        let inner = self.inner();
        inner.editing.replace(None);
        inner.form.elsewhere(None);
        inner.card_page.set_title("Contact");
        inner.buttons.header.set_show_title(false);
        inner.buttons.edit.set_visible(true);
        inner.buttons.menu.set_visible(true);
        inner.buttons.cancel.set_visible(false);
        inner.buttons.save.set_visible(false);
        inner.form.widget().set_sensitive(true);
        inner.list_page.set_sensitive(true);
        self.update_commands();
        match (self.selected_entry(), self.shown_read()) {
            (Some(entry), Some(read)) => self.show_card(&entry, Some(&read)),
            (Some(entry), None) => self.read_card_of(&entry, super::Fetch::Now),
            _ => self.show_chosen(),
        }
        inner.view.grab_focus();
    }

    /// Save: a new contact is made in the account chosen, a changed one is written against Proton's fresh copy.
    pub(super) fn save_contact(&self) {
        let inner = self.inner();
        let Some(editing) = inner.editing.borrow().clone() else { return };
        if editing.elsewhere == Elsewhere::Deleted || editing.saving {
            return;
        }
        if let Some(lost) = self.account_lost(&editing) {
            inner.form.say(Some(&lost));
            inner.buttons.save.set_sensitive(false);
            return;
        }
        let fields = match inner.form.fields() {
            Ok(fields) => fields,
            Err(problem) => {
                inner.form.say(Some(&problem));
                return;
            }
        };
        let shown = inner.form.shown();
        if editing.id.is_some() && fields == shown {
            self.leave_editing();
            return;
        }
        let Some(user_id) = self.form_account(&editing) else { return };
        let Some(open) = self.open_of(&user_id) else { return };
        inner.form.widget().set_sensitive(false);
        inner.buttons.save.set_sensitive(false);
        if let Some(editing) = inner.editing.borrow_mut().as_mut() {
            editing.saving = true;
        }
        let (this, saved) = (self.clone(), fields.clone());
        tasks::run(
            async move {
                let (id, before) = match editing.id {
                    Some(id) => open.update_contact(id, &shown, &fields).await.map(|()| (id, shown))?,
                    None => open.create_contact(&fields).await.map(|id| (id, ContactFields::default()))?,
                };
                // The store has the card as saved (the core keeps it current at once): read it now, so the card is
                // drawn with the saved values as the form closes, not the old ones until the next read.
                let card = open.stored_contact(id).await.ok().flatten();
                let groups = super::groups_view(&open, id).await;
                Ok::<_, cera_core::mail::MailError>((id, before, card.map(|card| (card, groups))))
            },
            move |done| match done {
                Ok((id, before, read)) => {
                    let made = editing.id.is_none();
                    let key = format!("{user_id}/{id}");
                    if made {
                        // A contact made from a form whose contact was deleted elsewhere: the new one is shown, not that page.
                        this.inner().gone.replace(None);
                    }
                    let undo = if made {
                        Undo::Made { user_id: user_id.clone(), id }
                    } else {
                        Undo::Edit { user_id: user_id.clone(), id, before: Box::new(before), after: Box::new(saved) }
                    };
                    // Drawn for the contact shown; a contact made is selected by the read below, which finds its card.
                    if let Some((card, groups)) = read.filter(|_| this.inner().selected.borrow().as_deref() == Some(key.as_str())) {
                        this.inner().read_card.replace(Some((key.clone(), card)));
                        this.inner().card_groups.replace(groups);
                    }
                    this.leave_editing();
                    this.push_undo(undo);
                    // What was changed on another device and kept, said: the card drawn is the merged result.
                    let text = match (made, editing.elsewhere) {
                        (true, _) => "Contact added",
                        (false, Elsewhere::Changed) => "Contact saved with the changes made on another device kept",
                        (false, _) => "Contact saved",
                    };
                    this.toast_with_undo(text);
                    if made {
                        this.inner().pending.replace(Some(Pending::Key(key)));
                    }
                    this.read();
                }
                Err(error) => {
                    this.inner().form.widget().set_sensitive(true);
                    if let Some(editing) = this.inner().editing.borrow_mut().as_mut() {
                        editing.saving = false;
                        // Deleted elsewhere before the store heard of it: Proton or the store says the contact is not there.
                        if cera_core::contacts::is_gone(&error) && editing.id.is_some() {
                            editing.elsewhere = Elsewhere::Deleted;
                        }
                    }
                    this.form_changed(true);
                    if !cera_core::contacts::is_gone(&error) {
                        this.toast(&format!("The contact could not be saved: {error}"));
                    }
                }
            },
        );
    }

    /// The line above the form for what happened to its contact elsewhere, with what the person may do about it.
    fn tell_elsewhere(&self, editing: &Editing) {
        let inner = self.inner();
        let name = inner.form.shown().name;
        let name = if name.trim().is_empty() { "This contact".to_owned() } else { format!("“{}”", name.trim()) };
        let notice = match editing.elsewhere {
            Elsewhere::Nothing => None,
            Elsewhere::Changed => Some(form::Elsewhere {
                line: format!("{name} was changed on another device. What you change here is kept; what you leave alone is taken from the new version when you save."),
                buttons: Vec::new(),
            }),
            Elsewhere::Deleted => {
                let (new, discard) = (self.clone(), self.clone());
                Some(form::Elsewhere {
                    line: format!("{name} was deleted on another device. What you typed is kept here, and nothing more is written to it."),
                    buttons: vec![("Save as New Contact", Rc::new(move || new.save_as_new())), ("Discard", Rc::new(move || discard.cancel_edit()))],
                })
            }
        };
        inner.form.elsewhere(notice.as_ref());
    }

    /// Save as New Contact, for a form whose contact was deleted elsewhere: what was typed is made as a new contact in
    /// the same account, and the deleted one is left alone.
    pub(super) fn save_as_new(&self) {
        let inner = self.inner();
        {
            let mut editing = inner.editing.borrow_mut();
            let Some(editing) = editing.as_mut().filter(|editing| editing.elsewhere == Elsewhere::Deleted) else { return };
            editing.id = None;
            editing.elsewhere = Elsewhere::Nothing;
        }
        inner.card_page.set_title("New Contact");
        inner.form.elsewhere(None);
        self.save_contact();
    }

    /// The store rang while the form is open for `entry`: `card` is the contact as the store has it now. If that is not
    /// what the form was filled from, the contact changed on another device, and the form says so; the person's own
    /// change is kept and a save takes the rest from the new version (the core's three-way merge).
    pub(super) fn changed_elsewhere(&self, entry: &cera_core::contacts::Entry, card: &cera_core::contacts::CardRead) {
        let inner = self.inner();
        let changed = {
            let editing = inner.editing.borrow();
            let Some(editing) = editing.as_ref().filter(|editing| editing.id == Some(entry.id) && editing.user_id == entry.user_id) else { return };
            // The save's own writes ring the store too; a card that is not whole is not one to compare.
            if editing.saving || editing.elsewhere == Elsewhere::Deleted || !card.is_complete() {
                return;
            }
            ContactFields::from(card.card.clone()) != inner.form.shown()
        };
        let now = if changed { Elsewhere::Changed } else { Elsewhere::Nothing };
        let editing = inner.editing.borrow_mut().as_mut().map(|editing| {
            editing.elsewhere = now;
            editing.clone()
        });
        if let Some(editing) = editing {
            self.tell_elsewhere(&editing);
        }
    }

    /// The contact of the form and of what Ctrl+Z would take back was numbered anew by Proton's refresh.
    pub(super) fn contact_renumbered(&self, user_id: &str, from: u64, to: u64) {
        let inner = self.inner();
        if let Some(editing) = inner.editing.borrow_mut().as_mut().filter(|editing| editing.user_id == user_id && editing.id == Some(from)) {
            editing.id = Some(to);
        }
        for undo in inner.undos.borrow_mut().iter_mut().filter(|undo| undo.contact() == (user_id, from)) {
            undo.moved(to);
        }
    }

    /// The contact was deleted elsewhere: what Ctrl+Z would take back of it is gone with it, and a form open for it
    /// says so and offers Save as New Contact or Discard.
    pub(super) fn contact_deleted(&self, user_id: &str, id: u64) {
        let inner = self.inner();
        inner.undos.borrow_mut().retain(|undo| undo.contact() != (user_id, id));
        let hit = match inner.editing.borrow_mut().as_mut() {
            Some(editing) if editing.user_id == user_id && editing.id == Some(id) => {
                editing.elsewhere = Elsewhere::Deleted;
                Some(editing.clone())
            }
            _ => None,
        };
        if let Some(editing) = hit {
            self.tell_elsewhere(&editing);
            inner.buttons.save.set_sensitive(false);
        }
        self.update_commands();
    }

    /// Cancel: the form is left as it was; nothing is written.
    pub(super) fn cancel_edit(&self) {
        if self.is_editing() {
            self.leave_editing();
        }
    }

    /// Delete…: asks, then deletes every contact selected, at once in the store and then at Proton.
    pub(super) fn delete_chosen(&self) {
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        let entries: Vec<_> = inner.chosen.borrow().iter().filter_map(|key| self.entry(key)).collect();
        if entries.is_empty() {
            return;
        }
        let style = inner.style.get();
        let (heading, body, done) = match entries.as_slice() {
            [one] => {
                let name = one.title(style);
                (format!("Delete “{name}”?"), "The contact is removed from your Proton account. This cannot be undone.".to_owned(), format!("“{name}” deleted"))
            }
            many => (
                format!("Delete {} Contacts?", many.len()),
                "The contacts are removed from your Proton account. This cannot be undone.".to_owned(),
                format!("{} contacts deleted", many.len()),
            ),
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let this = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "delete" {
                this.delete(&entries, &done);
            }
        });
        dialog.present(Some(&inner.window));
    }

    fn delete(&self, entries: &[cera_core::contacts::Entry], done: &str) {
        let inner = self.inner();
        let mut by_account: Vec<(Arc<cera_core::core::OpenAccount>, Vec<u64>)> = Vec::new();
        for entry in entries {
            let Some(open) = self.open_of(&entry.user_id) else { continue };
            match by_account.iter_mut().find(|(kept, _)| Arc::ptr_eq(kept, &open)) {
                Some((_, ids)) => ids.push(entry.id),
                None => by_account.push((open, vec![entry.id])),
            }
        }
        // The window deletes these itself: they are not "deleted elsewhere" when the store no longer has them.
        if inner.followed.borrow().as_ref().is_some_and(|followed| entries.iter().any(|entry| entry.key() == followed.key())) {
            inner.followed.replace(None);
        }
        // What Ctrl+Z would take back of these contacts is gone with them.
        inner.undos.borrow_mut().retain(|undo| {
            let (user, id) = undo.contact();
            !entries.iter().any(|entry| entry.user_id == user && entry.id == id)
        });
        let (this, done) = (self.clone(), done.to_owned());
        tasks::run(
            async move {
                let mut pending = Vec::new();
                let mut failed = None;
                for (open, ids) in by_account {
                    match open.delete_contacts(&ids).await {
                        Ok(queued) => pending.push(queued),
                        Err(error) => failed = Some(error.to_string()),
                    }
                }
                (pending, failed)
            },
            move |(pending, failed)| {
                match failed {
                    Some(problem) => this.toast(&format!("The contacts could not be deleted: {problem}")),
                    None => this.toast(&done),
                }
                this.update_commands();
                // The store has the change: the list shows it now.
                this.read();
                let again = this.clone();
                tasks::run(
                    async move {
                        let mut failed = None;
                        for queued in pending {
                            if let Err(error) = queued.done(PROTON_WAITS).await {
                                failed = Some(error.to_string());
                            }
                        }
                        failed
                    },
                    move |failed| {
                        if let Some(problem) = failed {
                            // The SDK puts the contacts back in the store when Proton refuses.
                            again.toast(&format!("Proton did not delete the contacts: {problem}"));
                            again.read();
                        }
                    },
                );
            },
        );
    }

    /// Puts the contact shown in the group, or takes it out, in all its addresses.
    pub(super) fn set_group(&self, group: &str, member: bool) {
        let inner = self.inner();
        let (Some(entry), Some(card)) = (self.selected_entry(), self.shown_card()) else { return };
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let name = inner.card_groups.borrow().all.iter().find(|candidate| candidate.id == group).map(|found| found.name.clone()).unwrap_or_default();
        let (this, asked, addresses) = (self.clone(), group.to_owned(), card.emails.clone());
        let work = (open, entry.id, asked.clone(), addresses.clone());
        tasks::run(async move { work.0.set_contact_group(work.1, &work.2, &work.3, member).await }, move |done| match done {
            Ok(()) => {
                this.push_undo(Undo::Group { user_id: entry.user_id.clone(), id: entry.id, group: asked, addresses, joined: member });
                this.toast_with_undo(&if member { format!("Added to “{name}”") } else { format!("Removed from “{name}”") });
                this.read();
            }
            Err(error) => this.toast(&format!("The group could not be changed: {error}")),
        });
    }

    fn push_undo(&self, undo: Undo) {
        let inner = self.inner();
        if let Some(toast) = inner.undo_toast.take() {
            toast.dismiss();
        }
        let mut undos = inner.undos.borrow_mut();
        undos.push(undo);
        let over = undos.len().saturating_sub(KEPT);
        undos.drain(..over);
        drop(undos);
        self.update_commands();
    }

    /// A toast with Undo, which takes back the last change as Ctrl+Z does.
    fn toast_with_undo(&self, text: &str) {
        let toast = adw::Toast::builder().title(text).button_label("Undo").action_name("win.undo").priority(adw::ToastPriority::High).build();
        self.inner().toasts.add_toast(toast.clone());
        self.inner().undo_toast.replace(Some(toast));
    }

    /// Ctrl+Z: takes back the last change.
    pub(super) fn undo(&self) {
        let inner = self.inner();
        if let Some(toast) = inner.undo_toast.take() {
            toast.dismiss();
        }
        let Some(last) = inner.undos.borrow_mut().pop() else { return };
        self.update_commands();
        let (user_id, _) = last.contact();
        let Some(open) = self.open_of(user_id) else { return };
        if let Undo::Made { user_id, id } = &last
            && inner.followed.borrow().as_ref().is_some_and(|followed| followed.user_id == *user_id && followed.id == *id)
        {
            // Taking back a contact made deletes it here, which is not a deletion elsewhere.
            inner.followed.replace(None);
        }
        let this = self.clone();
        tasks::run(
            async move {
                match last {
                    Undo::Edit { id, before, after, .. } => open.update_contact(id, &after, &before).await,
                    Undo::Made { id, .. } => match open.delete_contacts(&[id]).await {
                        Ok(queued) => queued.done(PROTON_WAITS).await,
                        Err(error) => Err(error),
                    },
                    Undo::Group { id, group, addresses, joined, .. } => open.set_contact_group(id, &group, &addresses, !joined).await,
                }
            },
            move |done| {
                match done {
                    Ok(()) => this.toast("Change undone"),
                    Err(error) => this.toast(&format!("The change could not be undone: {error}")),
                }
                this.read();
            },
        );
    }

    /// The keys of the card being edited: Ctrl+S and Ctrl+Return save, Escape cancels (`docs/shortcuts.md`).
    pub(super) fn add_form_keys(&self) {
        let inner = self.inner();
        let keys = gtk::ShortcutController::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        for key in ["<Control>s", "<Control>Return", "<Control>KP_Enter"] {
            keys.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(gtk::NamedAction::new("win.save-contact"))));
        }
        let escape = gtk::ShortcutController::new();
        escape.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string("Escape"), Some(gtk::NamedAction::new("win.cancel-edit"))));
        inner.form.widget().add_controller(keys);
        inner.form.widget().add_controller(escape);
        let this = self.clone();
        inner.form.on_change(move || this.form_changed(true));
    }
}
