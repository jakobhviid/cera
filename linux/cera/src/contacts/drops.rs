//! What can be dropped on the Contacts window and pasted into it (`docs/design/drag-and-drop.md`, 9): `.vcf` files on
//! the list are imported (`import.rs`), text on the list or the clipboard makes a New Contact with its pasted-text field
//! filled in (`cera_core::contacts::parse_pasted`), a picture on a card is cropped and becomes its photo (`photo.rs`),
//! on an open form it becomes the form's photo. A drop only begins what the menu items do: it asks the person before it
//! makes anything, and it asks Proton for nothing.

use adw::prelude::*;
use cera_core::contacts::{ContactFields, ContactPicture};
use gtk::{gdk, gio, glib};

use super::edit::{Undo, retry_helps, why};
use super::{ContactsWindow, photo};
use crate::tasks;

/// Whether `file` is a picture by its name, which is all a drop can tell before it is read.
fn is_picture(file: &gio::File) -> bool {
    const KINDS: [&str; 10] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "avif"];
    file.basename().and_then(|name| name.extension().map(|extension| KINDS.contains(&extension.to_string_lossy().to_ascii_lowercase().as_str()))).unwrap_or(false)
}

impl ContactsWindow {
    /// The drop targets: the list takes `.vcf` files and text, the card takes a picture.
    pub(super) fn add_drops(&self) {
        let inner = self.inner();
        let list = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        list.set_types(&[gdk::FileList::static_type(), String::static_type()]);
        let this = self.clone();
        // The list's own contacts dragged back onto it are not text to make a contact from.
        list.connect_accept(|_, drop| super::dragged().is_none() && (drop.formats().contains_type(gdk::FileList::static_type()) || drop.formats().contain_mime_type("text/plain;charset=utf-8") || drop.formats().contain_mime_type("text/plain")));
        list.connect_drop(move |_, value, _, _| {
            if this.is_editing() || this.inner().model.borrow().is_none() || super::dragged().is_some() {
                return false;
            }
            if let Ok(files) = value.get::<gdk::FileList>() {
                return this.dropped_files(files.files());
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

        let card = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let this = self.clone();
        card.connect_drop(move |_, value, _, _| {
            let Ok(files) = value.get::<gdk::FileList>() else { return false };
            let Some(file) = files.files().into_iter().find(is_picture) else { return false };
            this.photo_from_file(file)
        });
        inner.card_page.add_controller(card);
    }

    /// New Contact with `text` in its pasted-text field, which fills the fields.
    pub(super) fn new_contact_from_text(&self, text: &str) {
        self.begin_new(None, None);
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
