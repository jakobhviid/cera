//! The card's Encryption section, on the window's side: an address's keys and Proton's settings for it changed
//! (ContactEmailSettingsModal in Proton's web app), and Import Key…. The card is read again from the store after.

use adw::prelude::*;
use cera_core::contacts::{EncryptionChange, MAX_KEY_FILE};
use gtk::gio;

use super::ContactsWindow;
use super::edit::{retry_helps, why};

impl ContactsWindow {
    /// Changes the encryption of `address` on the contact shown, then reads the card again.
    pub(super) fn change_encryption(&self, address: &str, change: EncryptionChange) {
        let Some(entry) = self.selected_entry() else { return };
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let (this, address) = (self.clone(), address.to_owned());
        let asked = (address.clone(), change.clone());
        let id = entry.id;
        crate::tasks::run(async move { open.change_encryption(id, &address, &change).await }, move |done| match done {
            Ok(()) => {
                this.toast(said(&asked.1));
                this.read();
            }
            Err(error) => {
                // A switch flipped stays as it was drawn: draw the section again from the card.
                this.inner().card.forget("Encryption");
                this.read();
                let said = format!("Proton did not take the change: {}", why(&error));
                if retry_helps(&error) {
                    let retry = this.clone();
                    this.toast_retry(&said, move || retry.change_encryption(&asked.0, asked.1.clone()));
                } else {
                    this.toast(&said);
                }
            }
        });
    }

    /// Import Key…: the file chooser (the portal's in a Flatpak), then the key pinned for `address`.
    pub(super) fn import_key(&self, address: &str) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("OpenPGP Keys"));
        for pattern in ["*.asc", "*.gpg", "*.pgp", "*.key"] {
            filter.add_pattern(pattern);
        }
        filter.add_mime_type("application/pgp-keys");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Import Key").accept_label("Import").filters(&filters).modal(true).build();
        let (this, address) = (self.clone(), address.to_owned());
        dialog.open(Some(self.window()), gio::Cancellable::NONE, move |chosen| match chosen {
            Ok(file) => this.pin_key_file(&address, &file),
            Err(error) => {
                if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                    this.toast(&format!("The file chooser did not open: {}", error.message()));
                }
            }
        });
    }

    /// Reads the key in `file` (no larger than a key can be) and pins it for `address`.
    pub(super) fn pin_key_file(&self, address: &str, file: &gio::File) {
        let size = file.query_info("standard::size", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).map(|info| info.size()).unwrap_or(0);
        if usize::try_from(size).unwrap_or(usize::MAX) > MAX_KEY_FILE {
            self.toast("Invalid public key file");
            return;
        }
        match file.load_contents(gio::Cancellable::NONE) {
            Ok((bytes, _)) => self.change_encryption(address, EncryptionChange::PinKey(bytes.to_vec())),
            Err(error) => self.toast(&format!("The file could not be read: {}", error.message())),
        }
    }
}

/// What the toast says once Proton took a change.
fn said(change: &EncryptionChange) -> &'static str {
    match change {
        EncryptionChange::PinKey(_) => "Key pinned: messages to this address are encrypted to it",
        EncryptionChange::RemoveKey(_) => "Key removed",
        EncryptionChange::Encrypt(true) => "Messages to this address are encrypted",
        EncryptionChange::Encrypt(false) => "Messages to this address are not encrypted",
        EncryptionChange::Sign(true) => "Messages to this address are signed",
        EncryptionChange::Sign(false) => "Messages to this address are not signed",
        EncryptionChange::Scheme(_) => "PGP scheme changed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::contacts::Scheme;

    #[test]
    fn each_change_says_what_it_did() {
        assert!(said(&EncryptionChange::PinKey(Vec::new())).starts_with("Key pinned"));
        assert_eq!(said(&EncryptionChange::Scheme(Scheme::Inline)), "PGP scheme changed");
        assert_ne!(said(&EncryptionChange::Sign(true)), said(&EncryptionChange::Sign(false)));
    }
}
