//! Making, changing and deleting contacts in the Contacts window (DESIGN.md, "The Contacts window"): Edit and New
//! Contact turn the card into the form (`form.rs`) and Save writes it through the core, which signs and encrypts
//! Proton's cards and keeps the store current at once, so the list shows the change as it is made; Delete asks first,
//! for one contact or every one selected; the card's groups are joined and left on a plan that has them. A change
//! is taken back with Ctrl+Z and the toast's Undo where Proton's cards allow (an edit, a new contact, a group): a
//! deleted contact is not (it asked first), as Delete Forever in Mail. A change that cannot be sent says why in words
//! (`why`), keeps what was typed, and offers Try Again; Undo is offered for ten minutes (`UNDO_LIFE`), and a contact
//! changed elsewhere since is asked about first (R9 and R10 of the Contacts robustness review).

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::actions::Waited;
use cera_core::contacts::{ContactFields, UndoStanding};
use cera_core::mail::MailError;
use cera_core::problem::Problem;
use gtk::{gio, glib};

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
    /// A new contact's form filled from a signature (Add to Contacts… on a message): the line saying so.
    pub from_signature: Option<String>,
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
    /// A contact made, with the fields it was made with.
    Made { user_id: String, id: u64, fields: Box<ContactFields> },
    /// A contact's addresses put in the group (`joined`) or taken out of it.
    Group { user_id: String, id: u64, group: String, addresses: Vec<String>, joined: bool },
    /// Contacts made from a file, by Proton's IDs, which a refresh of Proton's numbering does not change.
    Imported { user_id: String, remote: Vec<String> },
    /// Several contacts' addresses put in a group at once (Add to Group… for several, a drop on a group): these, each with
    /// its contact, which taking it back takes out again in one request.
    Joined { user_id: String, group: String, addresses: Vec<(u64, String)> },
}

impl Undo {
    pub(super) fn contact(&self) -> (&str, u64) {
        match self {
            Self::Edit { user_id, id, .. } | Self::Made { user_id, id, .. } | Self::Group { user_id, id, .. } => (user_id, *id),
            // Not one contact's: no contact is numbered 0.
            Self::Imported { user_id, .. } | Self::Joined { user_id, .. } => (user_id, 0),
        }
    }

    /// The contact it is for, numbered anew.
    fn moved(&mut self, to: u64) {
        match self {
            Self::Edit { id, .. } | Self::Made { id, .. } | Self::Group { id, .. } => *id = to,
            Self::Imported { .. } | Self::Joined { .. } => {}
        }
    }
}

/// A change Ctrl+Z can take back, and when it was made.
#[derive(Clone, Debug)]
pub struct Kept {
    pub undo: Undo,
    pub at: Instant,
}

/// How many changes Ctrl+Z goes back through.
const KEPT: usize = 10;
/// How long a change can be taken back: a day later, Ctrl+Z would write over what has changed since without the
/// person remembering what it was (as Mail's, in its review, R12).
pub const UNDO_LIFE: Duration = Duration::from_secs(600);
/// How long a change waits for Proton before it is said to be slow (the store has it already).
const PROTON_WAITS: Duration = Duration::from_secs(60);
/// What a deletion made offline says: the SDK's queue holds it and sends it once the account is back online.
const WAITING_OFFLINE: &str = "Proton will have it when Cera is back online";
/// What a deletion Proton has not answered in time says: it is queued, and sent as soon as Proton can be reached.
const WAITING_SLOW: &str = "Proton will have it as soon as it can be reached";

/// What is left to take back at `now`: the changes within [`UNDO_LIFE`], of accounts `open` still has.
fn fresh(undos: &mut Vec<Kept>, now: Instant, open: impl Fn(&str) -> bool) {
    undos.retain(|kept| now.saturating_duration_since(kept.at) < UNDO_LIFE && open(kept.undo.contact().0));
}

/// Why a change could not be sent, in words: never the SDK's own "No connection".
pub(super) fn why(error: &MailError) -> String {
    match error {
        MailError::Proton(Problem::Offline) => "Cera is offline".to_owned(),
        MailError::Proton(Problem::Stopped(_)) => "Cera stopped asking Proton for a while".to_owned(),
        other => crate::sending::words(other),
    }
}

/// Whether trying again as it is may help: Proton out of reach, busy or slowing Cera down, or Cera's request guard
/// having stopped the kind for a while.
pub(super) fn retry_helps(error: &MailError) -> bool {
    cera_core::calendar::out_of_reach(error)
}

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
    pub(crate) fn is_editing(&self) -> bool {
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
        set("undo", !editing && !typing && self.has_undo());
        // Save is off for a form whose contact was deleted elsewhere or whose account went: the button follows the action.
        let can_save = inner.editing.borrow().as_ref().is_some_and(|editing| editing.elsewhere != Elsewhere::Deleted && self.account_lost(editing).is_none());
        set("save-contact", editing && can_save);
        set("cancel-edit", editing);
        self.update_transfer_commands();
        self.update_group_commands();
        self.update_duplicates_banner();
    }

    /// Edit Contact: the card of the contact shown, as a form.
    pub(super) fn begin_edit(&self) {
        self.begin_edit_adding(None);
    }

    /// Edit Contact, with `address` (Add to Existing Contact…) added to the emails as a row the person did not type: the
    /// form is changed from the card as it stands, so Save is on, and the row is where the keyboard goes.
    pub(super) fn begin_edit_adding(&self, address: Option<&str>) {
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        let (Some(entry), Some(card)) = (self.selected_entry(), self.editable_card()) else { return };
        let Some(account) = inner.held.borrow().iter().find(|held| held.account.user_id == entry.user_id).map(|held| label(&held.account)) else { return };
        inner.form.set_accounts(&[(entry.user_id.clone(), account)], 0);
        let web = match (&card.picture, self.shown_read().and_then(|read| read.picture)) {
            (Some(cera_core::contacts::ContactPicture::Remote(url)), Some(bytes)) => Some((url.clone(), bytes)),
            _ => None,
        };
        inner.form.set_web_picture(web);
        inner.form.fill(&ContactFields::from(card));
        inner.form.elsewhere(None);
        inner.editing.replace(Some(Editing { id: Some(entry.id), user_id: entry.user_id, ..Editing::default() }));
        let added = address.map(|address| inner.form.add_email(address));
        self.enter_editing("Edit Contact");
        if let Some(row) = added {
            row.grab_focus();
        }
    }

    /// New Contact: an empty form, or one with `name` and `address` (Add to Contacts…), in the account chosen: with
    /// two accounts the person is asked, the first choice the account of the group shown, else of the card shown.
    /// `found` is what the person's signature said, from the message Add to Contacts… was chosen on: its fields are
    /// filled in too, and a line above them says where they came from, to be checked before saving.
    pub(super) fn begin_new(&self, prefill: Option<(&str, &str)>, account: Option<&str>, found: Option<&ContactFields>) {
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
        // The name a message gave ("Prof. Jane Doe, PhD") in its parts, which a new contact is saved with.
        let mut fields = ContactFields {
            name: name.to_owned(),
            name_parts: cera_core::contacts::NameParts::split(name),
            emails: if address.is_empty() { Vec::new() } else { vec![address.to_owned()] },
            ..ContactFields::default()
        };
        if let Some(found) = found {
            if fields.name.trim().is_empty() {
                fields.name.clone_from(&found.name);
                fields.name_parts = cera_core::contacts::NameParts::split(&found.name);
            }
            fields.phones.clone_from(&found.phones);
            fields.addresses.clone_from(&found.addresses);
            fields.titles.clone_from(&found.titles);
            fields.organizations.clone_from(&found.organizations);
            fields.websites.clone_from(&found.websites);
        }
        inner.form.fill(&fields);
        inner.form.set_pasting(true);
        inner.form.set_accounts(&accounts, first);
        // Said above the fields by `tell_elsewhere` as the form shows.
        let from_signature = found.map(|_| signature_words(&fields.name, address));
        inner.editing.replace(Some(Editing { id: None, user_id, from_signature, ..Editing::default() }));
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
        // A restart for an update waits for the editor to close.
        crate::restart::changed();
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
                let groups = super::extras_of(&open, id).await;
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
                        Undo::Made { user_id: user_id.clone(), id, fields: Box::new(saved) }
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
                    // What was typed stays; the line above the form says why, and Save is Try Again.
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
                        let said = format!("The contact could not be saved: {}", why(&error));
                        this.inner().form.say(Some(&said));
                        if retry_helps(&error) {
                            let again = this.clone();
                            this.toast_retry(&said, move || again.save_contact());
                        } else {
                            this.toast(&said);
                        }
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
            Elsewhere::Nothing => editing.from_signature.clone().map(|line| form::Elsewhere { line, buttons: Vec::new() }),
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
        for undo in inner.undos.borrow_mut().iter_mut().filter(|undo| undo.undo.contact() == (user_id, from)) {
            undo.undo.moved(to);
        }
    }

    /// The contact was deleted elsewhere: what Ctrl+Z would take back of it is gone with it, and a form open for it
    /// says so and offers Save as New Contact or Discard.
    pub(super) fn contact_deleted(&self, user_id: &str, id: u64) {
        let inner = self.inner();
        inner.undos.borrow_mut().retain(|undo| undo.undo.contact() != (user_id, id));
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
        inner.undos.borrow_mut().retain(|kept| {
            let (user, id) = kept.undo.contact();
            !entries.iter().any(|entry| entry.user_id == user && entry.id == id)
        });
        let (this, done, again) = (self.clone(), done.to_owned(), entries.to_vec());
        tasks::run(
            async move {
                let mut pending = Vec::new();
                let mut failed = None;
                for (open, ids) in by_account {
                    match open.delete_contacts(&ids).await {
                        Ok(queued) => pending.push((open.offline(), queued)),
                        Err(error) => failed = Some(error),
                    }
                }
                (pending, failed)
            },
            move |(pending, failed)| {
                let offline = pending.iter().any(|(offline, _)| *offline);
                match failed {
                    Some(error) => {
                        let (retry, said) = (this.clone(), format!("The contacts could not be deleted: {}", why(&error)));
                        let (entries, done) = (again.clone(), done.clone());
                        this.toast_retry(&said, move || retry.delete(&entries, &done));
                    }
                    None if offline => this.toast(&format!("{done} here; {WAITING_OFFLINE}")),
                    None => this.toast(&done),
                }
                this.update_commands();
                // The store has the change: the list shows it now.
                this.read();
                let (again, done) = (this.clone(), done.clone());
                tasks::run(
                    async move {
                        let mut waiting = false;
                        let mut failed = None;
                        for (offline, queued) in pending {
                            // Offline, the SDK's queue holds the deletion and sends it once the account is back:
                            // nothing to wait for here, and the toast above has said so.
                            if offline {
                                continue;
                            }
                            match queued.done_or_waiting(PROTON_WAITS).await {
                                Ok(Waited::Done) => {}
                                Ok(Waited::Waiting) => waiting = true,
                                Err(error) => failed = Some(why(&error)),
                            }
                        }
                        (waiting, failed)
                    },
                    move |(waiting, failed)| {
                        if let Some(problem) = failed {
                            // The SDK puts the contacts back in the store when Proton refuses.
                            again.toast(&format!("Proton did not delete the contacts: {problem}"));
                            again.read();
                        } else if waiting {
                            again.toast(&format!("{done} here; {WAITING_SLOW}"));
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
            Err(error) => {
                let said = format!("The group could not be changed: {}", why(&error));
                if retry_helps(&error) {
                    let retry = this.clone();
                    this.toast_retry(&said, move || retry.set_group(&asked, member));
                } else {
                    this.toast(&said);
                }
            }
        });
    }

    /// A toast that says why a change failed, with Try Again.
    pub(super) fn toast_retry(&self, text: &str, retry: impl Fn() + 'static) {
        let toast = adw::Toast::builder().title(text).button_label("Try Again").timeout(10).priority(adw::ToastPriority::High).build();
        toast.connect_button_clicked(move |_| retry());
        self.inner().toasts.add_toast(toast);
    }

    pub(super) fn push_undo(&self, undo: Undo) {
        let inner = self.inner();
        if let Some(toast) = inner.undo_toast.take() {
            toast.dismiss();
        }
        self.forget_stale_undos();
        let mut undos = inner.undos.borrow_mut();
        undos.push(Kept { undo, at: Instant::now() });
        let over = undos.len().saturating_sub(KEPT);
        undos.drain(..over);
        drop(undos);
        // Ctrl+Z is dimmed again when the change is too old to take back.
        let this = self.clone();
        glib::timeout_add_local_once(UNDO_LIFE + Duration::from_secs(1), move || {
            this.forget_stale_undos();
            this.update_commands();
        });
        self.update_commands();
    }

    /// Forgets the changes too old to take back, and those of an account no longer open.
    pub(super) fn forget_stale_undos(&self) {
        let open: Vec<String> = self.inner().model.borrow().as_ref().map(|model| model.open_accounts().into_iter().map(|(account, _)| account.user_id).collect()).unwrap_or_default();
        fresh(&mut self.inner().undos.borrow_mut(), Instant::now(), |user| open.iter().any(|open| open == user));
    }

    /// Whether Ctrl+Z has a change to take back.
    pub(super) fn has_undo(&self) -> bool {
        self.forget_stale_undos();
        !self.inner().undos.borrow().is_empty()
    }

    /// A toast with Undo, which takes back the last change as Ctrl+Z does.
    pub(super) fn toast_with_undo(&self, text: &str) {
        let toast = adw::Toast::builder().title(text).button_label("Undo").action_name("win.undo").priority(adw::ToastPriority::High).build();
        self.inner().toasts.add_toast(toast.clone());
        self.inner().undo_toast.replace(Some(toast));
    }

    /// Ctrl+Z: takes back the last change, if the contact is still as it left it; else asks first.
    pub(super) fn undo(&self) {
        let inner = self.inner();
        if let Some(toast) = inner.undo_toast.take() {
            toast.dismiss();
        }
        self.forget_stale_undos();
        let Some(last) = inner.undos.borrow_mut().pop() else {
            self.update_commands();
            self.toast("Nothing to undo: a change can be taken back for ten minutes");
            return;
        };
        self.update_commands();
        let (user_id, _) = last.undo.contact();
        let Some(open) = self.open_of(user_id) else {
            self.toast("That change was made in an account that is no longer open, so it cannot be undone");
            return;
        };
        if let Undo::Made { user_id, id, .. } = &last.undo
            && inner.followed.borrow().as_ref().is_some_and(|followed| followed.user_id == *user_id && followed.id == *id)
        {
            // Taking back a contact made deletes it here, which is not a deletion elsewhere.
            inner.followed.replace(None);
        }
        // What the store holds of the contact now, asking Proton nothing: a field set elsewhere since is not written over
        // without asking.
        let (this, checked) = (self.clone(), last.clone());
        tasks::run(
            async move {
                match &checked.undo {
                    Undo::Edit { id, before, after, .. } => open.standing(*id, after, before).await.unwrap_or(UndoStanding::AsLeft),
                    Undo::Made { id, fields, .. } => open.standing(*id, fields, &ContactFields::default()).await.unwrap_or(UndoStanding::AsLeft),
                    Undo::Group { .. } | Undo::Imported { .. } | Undo::Joined { .. } => UndoStanding::AsLeft,
                }
            },
            move |standing| match standing {
                UndoStanding::AsLeft => this.take_back(last),
                UndoStanding::Gone => {
                    this.toast("That contact was deleted on another device, so there is nothing to undo");
                    this.read();
                }
                UndoStanding::Changed => this.ask_to_undo(last),
            },
        );
    }

    /// "Changed on another device since. Undo anyway?": taking the change back would write over what was set elsewhere.
    fn ask_to_undo(&self, last: Kept) {
        let made = matches!(last.undo, Undo::Made { .. });
        let body = if made {
            "The contact was edited on another device after it was made. Undoing deletes it, with those edits."
        } else {
            "A detail this change set was changed on another device since. Undoing writes the old one back over it."
        };
        let dialog = adw::AlertDialog::new(Some("Changed on another device since. Undo anyway?"), Some(body));
        dialog.add_responses(&[("cancel", "_Cancel"), ("undo", "_Undo Anyway")]);
        dialog.set_response_appearance("undo", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let this = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "undo" {
                this.take_back(last.clone());
            } else {
                // Left as it was: Ctrl+Z still has it, for as long as it is good for.
                this.inner().undos.borrow_mut().push(last.clone());
                this.update_commands();
            }
        });
        dialog.present(Some(&self.inner().window));
    }

    /// Does the undo: writes the card as it was, deletes the contact made, or puts the group back.
    fn take_back(&self, last: Kept) {
        let Some(open) = self.open_of(last.undo.contact().0) else { return };
        let (this, kept) = (self.clone(), last.clone());
        tasks::run(
            async move {
                match last.undo {
                    Undo::Edit { id, before, after, .. } => open.update_contact(id, &after, &before).await.map(|()| Waited::Done),
                    Undo::Made { id, .. } => {
                        let queued = open.delete_contacts(&[id]).await?;
                        // Offline the SDK's queue holds it, and sends it when the account is back.
                        if open.offline() { Ok(Waited::Waiting) } else { queued.done_or_waiting(PROTON_WAITS).await }
                    }
                    Undo::Group { id, group, addresses, joined, .. } => {
                        open.set_contact_group(id, &group, &addresses, !joined).await.map(|()| Waited::Done)
                    }
                    Undo::Joined { group, addresses, .. } => open.remove_addresses_from_group(&addresses, &group).await.map(|_| Waited::Done),
                    Undo::Imported { remote, .. } => {
                        // By Proton's IDs, so a refresh that numbered the contacts anew deletes the ones made, no others.
                        let mut ids = Vec::new();
                        for remote in &remote {
                            ids.extend(open.contact_local_id(remote).await);
                        }
                        if ids.is_empty() {
                            return Ok(Waited::Done);
                        }
                        let queued = open.delete_contacts(&ids).await?;
                        if open.offline() { Ok(Waited::Waiting) } else { queued.done_or_waiting(PROTON_WAITS).await }
                    }
                }
            },
            move |done| {
                match done {
                    Ok(Waited::Done) => this.toast("Change undone"),
                    Ok(Waited::Waiting) => this.toast(&format!("Change undone here; {WAITING_OFFLINE}")),
                    Err(error) => {
                        let said = format!("The change could not be undone: {}", why(&error));
                        if retry_helps(&error) {
                            // Kept, so Try Again (and Ctrl+Z) takes it back as soon as it can be.
                            this.inner().undos.borrow_mut().push(kept);
                            this.update_commands();
                            let retry = this.clone();
                            this.toast_retry(&said, move || retry.undo());
                        } else {
                            this.toast(&said);
                        }
                    }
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

/// The line above a new contact's fields filled from a signature: where they came from, and that nothing is saved yet.
fn signature_words(name: &str, address: &str) -> String {
    let whose = if name.trim().is_empty() { address } else { name.trim() };
    format!("Filled in from the signature in {whose}\u{2019}s message. Check each field before saving.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(user: &str, id: u64, at: Instant) -> Kept {
        Kept { undo: Undo::Made { user_id: user.to_owned(), id, fields: Box::default() }, at }
    }

    /// A form filled from a signature says whose message it came from, and that it is to be checked.
    #[test]
    fn a_form_from_a_signature_says_so() {
        assert_eq!(super::signature_words("Anna Berg", "anna@acme.example"), "Filled in from the signature in Anna Berg\u{2019}s message. Check each field before saving.");
        assert_eq!(super::signature_words(" ", "anna@acme.example"), "Filled in from the signature in anna@acme.example\u{2019}s message. Check each field before saving.");
    }

    /// A change is good for ten minutes and for as long as its account is open; the others stay in their order.
    #[test]
    fn a_change_is_forgotten_after_ten_minutes_and_with_its_account() {
        let start = Instant::now();
        let mut undos = vec![kept("a", 1, start), kept("b", 2, start + Duration::from_secs(300)), kept("a", 3, start + Duration::from_secs(590))];
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let ids = |undos: &[Kept]| undos.iter().map(|kept| kept.undo.contact().1).collect::<Vec<_>>();
        fresh(&mut undos, at(599), |_| true);
        assert_eq!(ids(&undos), [1, 2, 3], "all within ten minutes");
        fresh(&mut undos, at(601), |_| true);
        assert_eq!(ids(&undos), [2, 3], "the first is over ten minutes old");
        fresh(&mut undos, at(601), |user| user == "b");
        assert_eq!(ids(&undos), [2], "an account that is not open takes its changes with it");
        fresh(&mut undos, at(901), |_| true);
        assert!(undos.is_empty(), "nothing is good for long");
    }

    /// What could not be sent is said in words, offline most of all.
    #[test]
    fn a_change_that_cannot_be_sent_says_why_in_words() {
        assert_eq!(why(&MailError::Proton(Problem::Offline)), "Cera is offline");
        assert_eq!(why(&MailError::Timeout(Duration::from_secs(60))), "Proton did not answer in time");
        assert_eq!(why(&MailError::Proton(Problem::Unavailable)), "Proton is not answering as it should");
        assert!(retry_helps(&MailError::Proton(Problem::Offline)), "Try Again offline");
        assert!(retry_helps(&MailError::Timeout(Duration::from_secs(1))));
        assert!(!retry_helps(&MailError::Proton(Problem::Refused { code: 2501, message: "Contact does not exist".to_owned() })), "a refusal asked again is refused again");
        assert!(why(&MailError::Proton(Problem::Refused { code: 2501, message: "Contact does not exist".to_owned() })).contains("Contact does not exist"));
    }
}

