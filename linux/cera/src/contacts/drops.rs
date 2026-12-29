//! What can be dropped on the Contacts window and pasted into it (`docs/design/drag-and-drop.md`, 9): `.vcf` files on
//! the list are imported (`import.rs`), text on the list or the clipboard makes a New Contact with its pasted-text field
//! filled in (`cera_core::contacts::parse_pasted`), a picture on a card is cropped and becomes its photo (`photo.rs`),
//! on an open form it becomes the form's photo. A drop only begins what the menu items do: it asks the person before it
//! makes anything, and it asks Proton for nothing. Files that cannot be taken are refused in words while they hover
//! (`crate::drag::take_files`, the core's `files_on_contacts` and `files_on_card`).
//!
//! The sidebar's rows take Cera's own contact drags (`docs/design/drag-and-drop.md`, 6): onto a group of their own
//! account they join it; onto another account's heading or group they are copied there as new contacts, never moved,
//! the originals untouched (`OpenAccount::copy_contacts_to`), joining the group when a group is the target. What a
//! drop means and its words are the core's (`cera_core::drag::cards_onto`); here it is drawn on the drag's card and
//! announced.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::contacts::{ContactFields, ContactPicture, Entry, why_stopped};
use cera_core::drag::{CardsOnto, Carry, Origin, Outcome, cards_copied_words, cards_onto};
use gtk::{gdk, gio, glib};

use super::edit::{Undo, retry_helps, why};
use super::{ContactsWindow, photo};
use crate::model::label;
use crate::tasks;

/// Whether `file` is a picture by its name, which is all a drop can tell before it is read.
fn is_picture(file: &gio::File) -> bool {
    const KINDS: [&str; 10] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "avif"];
    file.basename().and_then(|name| name.extension().map(|extension| KINDS.contains(&extension.to_string_lossy().to_ascii_lowercase().as_str()))).unwrap_or(false)
}

impl ContactsWindow {
    /// The drop targets: the list takes `.vcf` files and text, the card takes a picture or a key.
    pub(super) fn add_drops(&self) {
        let inner = self.inner();
        // Text: a New Contact with it. Cera's own contacts dragged back onto the list are not text to make one from.
        let list = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
        list.connect_accept(|_, drop| {
            super::dragged().is_none() && !drop.formats().contains_type(gdk::FileList::static_type()) && (drop.formats().contain_mime_type("text/plain;charset=utf-8") || drop.formats().contain_mime_type("text/plain"))
        });
        let this = self.clone();
        list.connect_drop(move |_, value, _, _| {
            if this.is_editing() || this.inner().model.borrow().is_none() || super::dragged().is_some() {
                return false;
            }
            match value.get::<String>() {
                Ok(text) if !text.trim().is_empty() => {
                    this.new_contact_from_text(&text);
                    true
                }
                _ => false,
            }
        });
        inner.list_page.add_controller(list);
        // Files: `.vcf` imports (asking the account); anything else says what it could be instead, while it hovers.
        let hint = crate::drag::Hint::new(&inner.list_page);
        let this = self.clone();
        crate::drag::take_files(&inner.list_page, &hint, |names| cera_core::drag::files_on_contacts(names, None), move |files| {
            !this.is_editing() && this.inner().model.borrow().is_some() && super::dragged().is_none() && this.dropped_files(files)
        });

        let hint = crate::drag::Hint::new(&inner.card_page);
        let this = self.clone();
        crate::drag::take_files(&inner.card_page, &hint, cera_core::drag::files_on_card, move |files| {
            let Some(file) = files.into_iter().find(is_picture) else { return false };
            this.photo_from_file(file)
        });
    }

    /// A sidebar row of `user_id`'s account, a group of it (its ID and name) or the account's heading, takes contacts
    /// dragged from the list (joined or copied, as the core says) and `.vcf` files (imported into that account, and
    /// added to the group).
    pub(super) fn account_row_drops(&self, row: &gtk::ListBoxRow, user_id: &str, group: Option<(String, String)>) {
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        target.connect_accept(|_, drop| drop.drag().is_some() && super::dragged().is_some());
        let over = {
            let (this, user_id, group) = (self.clone(), user_id.to_owned(), group.clone());
            Rc::new(move |target: &gtk::DropTarget| -> gdk::DragAction {
                let outcome = this.cards_outcome(&user_id, group.as_ref().map(|(_, name)| name.as_str()), crate::drag::modifier(target, target.current_drop().as_ref()));
                match outcome {
                    Some(Outcome::Do(_, words)) => {
                        crate::drag::say(Some(&words), false);
                        gdk::DragAction::COPY
                    }
                    Some(Outcome::Refused(why)) => {
                        crate::drag::say(Some(&why), true);
                        gdk::DragAction::empty()
                    }
                    None => gdk::DragAction::empty(),
                }
            })
        };
        {
            let over = Rc::clone(&over);
            target.connect_enter(move |target, _, _| over(target));
        }
        {
            let over = Rc::clone(&over);
            target.connect_motion(move |target, _, _| over(target));
        }
        target.connect_leave(|_| crate::drag::say(None, false));
        let (this, owner, group_here) = (self.clone(), user_id.to_owned(), group.clone());
        target.connect_drop(move |target, _, _, _| {
            let Some(dragged) = super::dragged() else { return false };
            let modifier = crate::drag::modifier(target, target.current_drop().as_ref());
            let Some(Outcome::Do(carry, _)) = this.cards_outcome(&owner, group_here.as_ref().map(|(_, name)| name.as_str()), modifier) else { return false };
            let entries: Vec<Entry> = dragged.keys.iter().filter_map(|key| this.entry(key)).collect();
            if entries.is_empty() {
                return false;
            }
            match (carry, &group_here) {
                (Carry::Join, Some((id, name))) => this.add_to_group(entries, id.clone(), name.clone()),
                (Carry::CopyAcross, _) => this.copy_cards(entries, &owner, group_here.clone()),
                _ => return false,
            }
            true
        });
        row.add_controller(target);

        // `.vcf` files dropped on the row: imported into this account, a group's added to it.
        let (paid, owner) = (self.inner().held.borrow().iter().any(|held| held.account.user_id == user_id && held.paid), user_id.to_owned());
        let hint = crate::drag::Hint::new(row);
        let (this, group_files) = (self.clone(), group);
        let plan = group_files.as_ref().map(|_| paid);
        crate::drag::take_files(row, &hint, move |names| cera_core::drag::files_on_contacts(names, plan), move |files| {
            !this.is_editing() && super::dragged().is_none() && this.dropped_files_into(files, &owner, group_files.clone())
        });
    }

    /// What dropping the contacts dragged on `user_id`'s heading or its group named `group` does, if a drag of contacts
    /// is under way.
    fn cards_outcome(&self, user_id: &str, group: Option<&str>, modifier: cera_core::drag::Modifier) -> Option<Outcome> {
        let dragged = super::dragged()?;
        let held = self.inner().held.borrow();
        let here = held.iter().find(|held| held.account.user_id == user_id)?;
        let origin = match dragged.user_id.as_deref() {
            Some(from) if from == user_id => Origin::Same,
            Some(_) => Origin::Other,
            None => Origin::Mixed,
        };
        let onto = CardsOnto { account: label(&here.account), group: group.map(|name| (name.to_owned(), here.paid)) };
        Some(cards_onto(dragged.keys.len(), origin, &onto, modifier))
    }

    /// Copies `entries` (all of one account) into `user_id`'s account as new contacts, joining `group` there (its ID and
    /// name) when one is given; the originals untouched. Undo deletes the copies (Proton keeps them like any contact).
    fn copy_cards(&self, entries: Vec<Entry>, user_id: &str, group: Option<(String, String)>) {
        let Some(from) = entries.first().map(|entry| entry.user_id.clone()) else { return };
        let (Some(source), Some(into)) = (self.open_of(&from), self.open_of(user_id)) else {
            self.toast("That account is no longer open, so nothing was copied");
            return;
        };
        let account = self.inner().held.borrow().iter().find(|held| held.account.user_id == user_id).map(|held| label(&held.account)).unwrap_or_default();
        let first = entries.first().map(|entry| entry.title(self.inner().style.get())).unwrap_or_default();
        let ids: Vec<u64> = entries.iter().map(|entry| entry.id).collect();
        let (this, owner, count) = (self.clone(), user_id.to_owned(), entries.len());
        let waiting = adw::Toast::builder().title(if count == 1 { "Copying the contact…" } else { "Copying the contacts…" }).timeout(0).build();
        self.inner().toasts.add_toast(waiting.clone());
        let group_id = group.as_ref().map(|(id, _)| id.clone());
        let into_for_ids = Arc::clone(&into);
        tasks::run(
            async move {
                let copied = source.copy_contacts_to(&ids, &into).await?;
                let joined = match (&group_id, copied.made.is_empty()) {
                    (Some(group), false) => into.add_contacts_to_group(&copied.made, group).await.map(|_| ()),
                    _ => Ok(()),
                };
                let mut remote = Vec::new();
                for id in &copied.made {
                    remote.extend(into_for_ids.contact_remote_id(*id).await);
                }
                Ok::<_, cera_core::mail::MailError>((copied, joined, remote))
            },
            move |done| {
                waiting.dismiss();
                match done {
                    Err(error) => this.toast(&format!("The contacts could not be copied: {}", why(&error))),
                    Ok((copied, joined, remote)) => {
                        let made = copied.made.len();
                        let name = group.as_ref().map(|(_, name)| name.as_str());
                        if made > 0 {
                            this.push_undo(Undo::Imported { user_id: owner.clone(), remote });
                            let said = cards_copied_words(made, &first, &account, name.filter(|_| joined.is_ok()));
                            this.toast_with_undo(&said);
                            crate::drag::announce(this.window(), &said);
                        }
                        let mut left: Vec<String> = copied.left_out.iter().map(|(name, why)| format!("“{name}”: {why}")).collect();
                        left.extend(copied.failed.iter().map(|skipped| format!("“{}”: {}", skipped.name, skipped.why)));
                        if let Some(error) = copied.stopped.as_ref() {
                            this.toast(&format!("{} copied; stopped: {}", cera_core::drag::cards_words(made), why_stopped(error)));
                        } else if made == 0 {
                            let said = if left.is_empty() { "Nothing was copied".to_owned() } else { format!("Nothing was copied: {}", left.join("; ")) };
                            this.toast(&said);
                            crate::drag::announce(this.window(), &said);
                        } else if !left.is_empty() {
                            this.toast(&format!("Not copied: {}", left.join("; ")));
                        }
                        if let (Err(error), Some(name)) = (joined, name) {
                            this.toast(&format!("The copies could not be added to “{name}”: {}", why(&error)));
                        }
                        this.read();
                    }
                }
            },
        );
    }

    /// New Contact with `text` in its pasted-text field, which fills the fields.
    pub(super) fn new_contact_from_text(&self, text: &str) {
        self.begin_new(None, None, None);
        if self.is_editing() {
            self.inner().form.paste_text(text);
        }
    }

    /// New Contact from Clipboard: the clipboard's text, if it has some.
    pub(super) fn new_contact_from_clipboard(&self) {
        let Some(display) = gdk::Display::default() else { return };
        let this = self.clone();
        glib::spawn_future_local(async move {
            match display.clipboard().read_text_future().await {
                Ok(Some(text)) if !text.trim().is_empty() => this.new_contact_from_text(&text),
                _ => this.toast("The clipboard has no text to make a contact from"),
            }
        });
    }

    /// A picture dropped: for the open form, its photo; for the card shown, its photo, saved at once. False when nothing
    /// here can take it.
    fn photo_from_file(&self, file: gio::File) -> bool {
        let inner = self.inner();
        let parent = inner.window.clone().upcast::<gtk::Widget>();
        if self.is_editing() {
            let this = self.clone();
            photo::from_file(&parent, file, std::rc::Rc::new(move |picture| this.inner().form.set_picture(Some(picture))));
            return true;
        }
        if self.editable_card().is_none() {
            return false;
        }
        let this = self.clone();
        let key = inner.selected.borrow().clone();
        photo::from_file(
            &parent,
            file,
            std::rc::Rc::new(move |picture| {
                // The card may be another by the time the person has cropped: only the one the photo was dropped on.
                if *this.inner().selected.borrow() == key {
                    this.save_photo(picture);
                }
            }),
        );
        true
    }

    /// Saves `picture` as the photo of the card shown, as an edit that Undo takes back.
    fn save_photo(&self, picture: ContactPicture) {
        let (Some(entry), Some(card)) = (self.selected_entry(), self.editable_card()) else { return };
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let shown = ContactFields::from(card.clone());
        let fields = ContactFields { picture: Some(picture), ..shown.clone() };
        let (this, kept) = (self.clone(), (entry.user_id.clone(), entry.id, shown.clone(), fields.clone()));
        tasks::run(async move { open.update_contact(entry.id, &shown, &fields).await }, move |saved| match saved {
            Ok(()) => {
                let (user_id, id, before, after) = kept;
                this.push_undo(Undo::Edit { user_id, id, before: Box::new(before), after: Box::new(after) });
                this.toast_with_undo("Photo changed");
                this.read();
            }
            Err(error) => {
                let said = format!("The photo could not be saved: {}", why(&error));
                if retry_helps(&error) {
                    let (again, picture) = (this.clone(), kept.3.picture.clone());
                    this.toast_retry(&said, move || {
                        if let Some(picture) = picture.clone() {
                            again.save_photo(picture);
                        }
                    });
                } else {
                    this.toast(&said);
                }
            }
        });
    }

    /// The commands of this file as the window stands: import and the clipboard need an account and no open form;
    /// export needs contacts; share needs one card shown.
    pub(super) fn update_transfer_commands(&self) {
        let inner = self.inner();
        let free = !self.is_editing() && inner.model.borrow().is_some();
        let set = |name: &str, on: bool| {
            if let Some(action) = inner.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        set("import-contacts", free);
        set("new-contact-from-clipboard", free);
        set("export-contacts", free && !inner.entries.borrow().is_empty());
        set("share-contact", free && self.can_share());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_known_by_its_name() {
        assert!(is_picture(&gio::File::for_path("/tmp/Anna.JPG")));
        assert!(is_picture(&gio::File::for_path("/tmp/a.webp")));
        assert!(!is_picture(&gio::File::for_path("/tmp/a.vcf")));
        assert!(!is_picture(&gio::File::for_path("/tmp/a.asc")));
    }
}
