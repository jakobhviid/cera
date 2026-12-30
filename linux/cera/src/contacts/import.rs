//! Importing contacts from `.vcf` files (DESIGN.md, "The Contacts window", vCard import and export): Import Contacts…
//! (Ctrl+O) through the file chooser, or `.vcf` files dropped on the list, or handed to the app by the desktop
//! (`import_from_files`). The files are read, the person is told how many contacts there are (and which cards cannot
//! be made one) and in which account they will be made, and only then are they made, ten to a request with a pause
//! between two requests, a progress shown and a Stop that ends it after the request under way
//! (`OpenAccount::import_contacts`, ARCHITECTURE.md, "Contacts"). Taken back as a whole by Undo.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use cera_core::contacts::{IMPORT_BATCH, IMPORT_GAP, ImportCard, MAX_IMPORT_FILE, Skipped, read_vcards, why_stopped};
use gtk::{gio, glib};

use super::edit::{Undo, retry_helps, why};
use super::{ContactsWindow, Filter};
use crate::model::label;
use crate::tasks;

/// The contacts in one or more files, and what could not be read.
#[derive(Default)]
struct Read {
    cards: Vec<ImportCard>,
    /// Cards that cannot be made contacts, and files that cannot be read, in words.
    left: Vec<String>,
}

/// "1 contact" or "12 contacts".
fn contacts(count: usize) -> String {
    plural(count, "contact")
}

/// "1 card" or "12 cards".
fn plural(count: usize, word: &str) -> String {
    if count == 1 { format!("1 {word}") } else { format!("{count} {word}s") }
}

/// The lines for what could not be imported: each “name”: why, the first few, then how many more.
fn lines(left: &[String]) -> String {
    const SHOWN: usize = 8;
    let mut text = left.iter().take(SHOWN).cloned().collect::<Vec<_>>().join("\n");
    if left.len() > SHOWN {
        text.push_str(&format!("\nand {} more", left.len() - SHOWN));
    }
    text
}

/// The line for a card that cannot be imported, with its file when several were chosen.
fn card_line(skipped: &Skipped, file: Option<&str>) -> String {
    let who = if skipped.name.is_empty() { format!("Card {}", skipped.position) } else { format!("“{}”", skipped.name) };
    match file {
        Some(file) => format!("{who} in {file}: {}", skipped.why),
        None => format!("{who}: {}", skipped.why),
    }
}

/// Reads the files: each one's cards, and in words what is wrong with a file or a card.
async fn read_files(files: &[gio::File]) -> Read {
    let mut read = Read::default();
    let several = files.len() > 1;
    for file in files {
        let name = file.basename().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "the file".to_owned());
        let size = file.query_info_future("standard::size", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await.map(|info| info.size()).unwrap_or(0);
        if usize::try_from(size).unwrap_or(0) > MAX_IMPORT_FILE {
            read.left.push(format!("{name}: the file is larger than 10 MB: split it into smaller files"));
            continue;
        }
        let bytes = match file.load_bytes_future().await {
            Ok((bytes, _)) => bytes,
            Err(error) => {
                read.left.push(format!("{name}: it could not be read: {}", error.message()));
                continue;
            }
        };
        match read_vcards(&bytes) {
            Ok(found) => {
                read.left.extend(found.skipped.iter().map(|skipped| card_line(skipped, several.then_some(name.as_str()))));
                read.cards.extend(found.cards);
            }
            Err(why) => read.left.push(format!("{name}: {why}")),
        }
    }
    read
}

/// A dialog with a heading and a body and one way out.
fn tell(parent: &impl IsA<gtk::Widget>, heading: &str, body: &str) {
    let dialog = adw::AlertDialog::builder().heading(heading).body(body).build();
    dialog.add_response("ok", "OK");
    dialog.present(Some(parent));
}

/// The group a `.vcf` dropped on it is imported into: the contacts made join it (`ContactsWindow::dropped_files_into`).
#[derive(Clone)]
struct IntoGroup {
    user_id: String,
    id: String,
    name: String,
}

thread_local! {
    /// The account and group the import under way was dropped on, until it ends or is cancelled.
    static INTO: std::cell::RefCell<Option<(String, Option<IntoGroup>)>> = const { std::cell::RefCell::new(None) };
}

impl ContactsWindow {
    /// Import Contacts… (Ctrl+O): the file chooser for `.vcf` files, then [`ContactsWindow::import_files`].
    pub(super) fn import_dialog(&self) {
        if self.is_editing() || self.inner().held.borrow().is_empty() {
            return;
        }
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("vCard files (.vcf)"));
        filter.add_suffix("vcf");
        filter.add_mime_type("text/vcard");
        filter.add_mime_type("text/x-vcard");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Import Contacts").accept_label("Import").filters(&filters).modal(true).build();
        let this = self.clone();
        dialog.open_multiple(Some(self.window()), gio::Cancellable::NONE, move |chosen| match chosen {
            Ok(list) => {
                let files: Vec<gio::File> = (0..list.n_items()).filter_map(|at| list.item(at).and_downcast::<gio::File>()).collect();
                this.import_files(files);
            }
            Err(error) => {
                if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                    this.toast(&format!("The file chooser did not open: {}", error.message()));
                }
            }
        });
    }

    /// Imports the contacts of `files`: reads them, says how many there are and where they will be made, and makes them
    /// on the person's word.
    pub fn import_files(&self, files: Vec<gio::File>) {
        let inner = self.inner();
        if files.is_empty() || self.is_editing() {
            return;
        }
        if inner.held.borrow().is_empty() {
            self.toast("There is no account open to import contacts into");
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let read = read_files(&files).await;
            this.confirm_import(read);
        });
    }

    /// The account a new contact is made in by default: the one chosen in Save Contacts In, when it is open; else the
    /// group shown's, else the card shown's, else the first (`cera_core::save_in::default_index`).
    fn default_account(&self) -> usize {
        let inner = self.inner();
        let hint = match &*inner.filter.borrow() {
            Filter::Group { user_id, .. } => Some(user_id.clone()),
            Filter::All => self.selected_entry().map(|entry| entry.user_id),
        };
        let save_in = crate::settings::get().save_contacts_in;
        cera_core::save_in::default_index(inner.held.borrow().iter().map(|held| held.account.user_id.as_str()), save_in.as_deref(), hint.as_deref())
    }

    /// Asks before anything is made: how many contacts, in which account, and what cannot be made one.
    fn confirm_import(&self, read: Read) {
        let inner = self.inner();
        if read.cards.is_empty() {
            let body = if read.left.is_empty() { "There are no contacts in what was chosen.".to_owned() } else { lines(&read.left) };
            tell(self.window(), "Nothing to Import", &body);
            return;
        }
        let accounts: Vec<(String, String)> = inner.held.borrow().iter().map(|held| (held.account.user_id.clone(), label(&held.account))).collect();
        let names: Vec<String> = read.cards.iter().take(3).map(|card| format!("“{}”", card.name)).collect();
        let more = read.cards.len().saturating_sub(names.len());
        let mut body = if more > 0 { format!("{} and {more} more will be added.", names.join(", ")) } else { format!("{} will be added.", names.join(", ")) };
        let batches = read.cards.len().div_ceil(IMPORT_BATCH);
        if batches > 3 {
            let seconds = (batches - 1) as u64 * IMPORT_GAP.as_secs();
            body.push_str(&format!(" Cera adds ten at a time, which takes about {}, to be gentle with Proton.", if seconds >= 90 { format!("{} minutes", seconds.div_ceil(60)) } else { format!("{seconds} seconds") }));
        }
        if !read.left.is_empty() {
            body.push_str(&format!("\n\n{} cannot be imported:\n{}", plural(read.left.len(), "card"), lines(&read.left)));
        }
        let fixed = INTO.with(|into| into.borrow().clone());
        let heading = match fixed.as_ref().and_then(|(_, group)| group.as_ref()) {
            Some(group) => format!("Import {} to “{}”?", contacts(read.cards.len()), group.name),
            None => format!("Import {}?", contacts(read.cards.len())),
        };
        let dialog = adw::AlertDialog::builder().heading(heading).body(body).build();
        dialog.add_responses(&[("cancel", "_Cancel"), ("import", "_Import")]);
        dialog.set_response_appearance("import", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("import"));
        dialog.set_close_response("cancel");
        let combo = adw::ComboRow::builder().title("Add To").model(&gtk::StringList::new(&accounts.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>())).build();
        let chosen = fixed.as_ref().and_then(|(user, _)| accounts.iter().position(|(account, _)| account == user)).unwrap_or_else(|| self.default_account());
        combo.set_selected(u32::try_from(chosen).unwrap_or(0));
        if accounts.len() > 1 && fixed.is_none() {
            let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
            list.append(&combo);
            dialog.set_extra_child(Some(&list));
        }
        let (this, cards) = (self.clone(), read.cards);
        dialog.connect_response(None, move |_, response| {
            if response != "import" {
                INTO.with(|into| into.replace(None));
                return;
            }
            // By key, not by a place in a list of accounts that may have changed.
            let Some((user_id, _)) = accounts.get(combo.selected() as usize).cloned() else { return };
            this.run_import(&user_id, cards.clone(), 0);
        });
        dialog.present(Some(self.window()));
    }

    /// Makes `cards` in the account `user_id`: with a progress and a Stop when it takes more than one request. `before`
    /// are the contacts a first try already made, which the report counts.
    fn run_import(&self, user_id: &str, cards: Vec<ImportCard>, earlier: usize) {
        let Some(open) = self.open_of(user_id) else {
            self.toast("That account is no longer open, so nothing was imported");
            return;
        };
        let total = cards.len();
        let progress = (total > IMPORT_BATCH).then(|| {
            let bar = gtk::ProgressBar::builder().show_text(false).build();
            let dialog = adw::AlertDialog::builder().heading("Importing Contacts").body(format!("0 of {total}")).extra_child(&bar).build();
            dialog.add_response("stop", "_Stop");
            dialog.set_close_response("stop");
            dialog.present(Some(self.window()));
            (dialog, bar)
        });
        let stop = Arc::new(AtomicBool::new(false));
        if let Some((dialog, _)) = &progress {
            let stop = Arc::clone(&stop);
            dialog.connect_response(None, move |_, _| stop.store(true, Ordering::Relaxed));
        }
        let (tx, rx) = async_channel::unbounded::<(usize, usize)>();
        if let Some((dialog, bar)) = progress.clone() {
            glib::spawn_future_local(async move {
                while let Ok((done, of)) = rx.recv().await {
                    dialog.set_body(&format!("{done} of {of}"));
                    bar.set_fraction(done as f64 / of.max(1) as f64);
                }
            });
        }
        let (this, user, rest) = (self.clone(), user_id.to_owned(), cards.clone());
        let stopper = Arc::clone(&stop);
        tasks::run(
            async move {
                let imported = open
                    .import_contacts(&cards, IMPORT_GAP, |done, of| {
                        let _ = tx.try_send((done, of));
                        !stopper.load(Ordering::Relaxed)
                    })
                    .await;
                // Proton's own IDs, which Undo finds the contacts by.
                let mut remote = Vec::new();
                for id in &imported.made {
                    remote.extend(open.contact_remote_id(*id).await);
                }
                (imported, remote)
            },
            move |(imported, remote)| {
                if let Some((dialog, _)) = progress {
                    dialog.force_close();
                }
                this.finish_import(&user, rest, imported, remote, earlier, stop.load(Ordering::Relaxed));
            },
        );
    }

    /// Says what the import did: the contacts made (taken back by Undo), the cards Proton refused, and where it stopped
    /// if it could not go on, with Try Again.
    fn finish_import(&self, user_id: &str, cards: Vec<ImportCard>, imported: cera_core::contacts::Imported, remote: Vec<String>, earlier_made: usize, stopped_by_person: bool) {
        let made = imported.made.len();
        if made > 0 {
            self.push_undo(Undo::Imported { user_id: user_id.to_owned(), remote });
        }
        // Dropped on a group: what was made joins it, in one request; taking the import back deletes them all.
        let group = INTO.with(|into| into.borrow().as_ref().and_then(|(_, group)| group.clone())).filter(|group| group.user_id == user_id);
        if imported.stopped.as_ref().is_none_or(|error| !retry_helps(error)) {
            INTO.with(|into| into.replace(None));
        }
        if let (Some(group), true, Some(open)) = (group, made > 0, self.open_of(user_id)) {
            let (this, ids) = (self.clone(), imported.made.clone());
            tasks::run(async move { open.add_contacts_to_group(&ids, &group.id).await.map(|_| group.name) }, move |done| match done {
                Ok(name) => {
                    let said = format!("Added to “{name}”");
                    this.toast(&said);
                    crate::drag::announce(this.window(), &said);
                    this.read();
                }
                Err(error) => this.toast(&format!("The contacts were made but could not be added to the group: {}", why(&error))),
            });
        }
        let refused: Vec<String> = imported.failed.iter().map(|skipped| card_line(skipped, None)).collect();
        let said = match (made, imported.stopped.as_ref()) {
            (0, None) if refused.is_empty() => "Nothing was imported".to_owned(),
            (0, None) => "No contacts were imported".to_owned(),
            (made, None) if stopped_by_person && imported.next < cards.len() => format!("{} imported; stopped at your request", contacts(made + earlier_made)),
            (made, None) => format!("{} imported", contacts(made + earlier_made)),
            (made, Some(error)) => format!("{} imported; stopped: {}", contacts(made + earlier_made), why(error)),
        };
        if made > 0 {
            self.toast_with_undo(&said);
        } else if let Some(error) = imported.stopped.as_ref().filter(|error| retry_helps(error)) {
            let this = self.clone();
            let (user, rest) = (user_id.to_owned(), cards[imported.next..].to_vec());
            self.toast_retry(&format!("Nothing was imported: {}", why_stopped(error)), move || this.run_import(&user, rest.clone(), earlier_made));
        } else {
            self.toast(&said);
        }
        if made > 0
            && let Some(error) = imported.stopped.as_ref().filter(|error| retry_helps(error))
        {
            // Some were made: the rest are offered once the person has seen that.
            let this = self.clone();
            let (user, rest) = (user_id.to_owned(), cards[imported.next..].to_vec());
            let tried = made + earlier_made;
            let dialog = adw::AlertDialog::builder()
                .heading("The Import Stopped")
                .body(format!("{} of {} were made. {}. The rest can be tried again.", tried, tried + rest.len(), why_stopped(error)))
                .build();
            dialog.add_responses(&[("later", "_Not Now"), ("again", "Try _Again")]);
            dialog.set_response_appearance("again", adw::ResponseAppearance::Suggested);
            dialog.set_close_response("later");
            dialog.connect_response(None, move |_, response| {
                if response == "again" {
                    this.run_import(&user, rest.clone(), tried);
                }
            });
            dialog.present(Some(self.window()));
        } else if !refused.is_empty() {
            tell(self.window(), &format!("{} Not Imported", plural(refused.len(), "Card")), &format!("Proton did not take:\n{}", lines(&refused)));
        }
        self.read();
    }

    /// `.vcf` files dropped on the list.
    pub(super) fn dropped_files(&self, files: Vec<gio::File>) -> bool {
        let vcards: Vec<gio::File> = files.into_iter().filter(is_vcard).collect();
        if vcards.is_empty() {
            return false;
        }
        INTO.with(|into| into.replace(None));
        self.import_files(vcards);
        true
    }

    /// `.vcf` files dropped on `user_id`'s heading or on one of its groups (its ID and name): imported into that
    /// account, with no question of which, and a group's added to it; the count is still asked first.
    pub(super) fn dropped_files_into(&self, files: Vec<gio::File>, user_id: &str, group: Option<(String, String)>) -> bool {
        let vcards: Vec<gio::File> = files.into_iter().filter(is_vcard).collect();
        if vcards.is_empty() {
            return false;
        }
        let group = group.map(|(id, name)| IntoGroup { user_id: user_id.to_owned(), id, name });
        INTO.with(|into| into.replace(Some((user_id.to_owned(), group))));
        self.import_files(vcards);
        true
    }
}

/// Whether `file` is a vCard by its name.
fn is_vcard(file: &gio::File) -> bool {
    file.basename().and_then(|name| name.extension().map(|extension| extension.eq_ignore_ascii_case("vcf"))).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_lines_are_said_in_words() {
        assert_eq!(contacts(1), "1 contact");
        assert_eq!(contacts(12), "12 contacts");
        let left: Vec<String> = (1..=10).map(|n| format!("Card {n}: no name")).collect();
        let said = lines(&left);
        assert!(said.starts_with("Card 1: no name") && said.ends_with("and 2 more"), "{said}");
        assert_eq!(lines(&left[..2]), "Card 1: no name\nCard 2: no name");
        let skipped = Skipped { position: 3, name: "Old".to_owned(), why: "vCard 2.1 is not supported".to_owned() };
        assert_eq!(card_line(&skipped, None), "“Old”: vCard 2.1 is not supported");
        assert_eq!(card_line(&Skipped { name: String::new(), ..skipped }, Some("a.vcf")), "Card 3 in a.vcf: vCard 2.1 is not supported");
    }

    #[test]
    fn a_vcard_is_known_by_its_name() {
        assert!(is_vcard(&gio::File::for_path("/tmp/Anna.vcf")));
        assert!(is_vcard(&gio::File::for_path("/tmp/ANNA.VCF")));
        assert!(!is_vcard(&gio::File::for_path("/tmp/anna.png")));
    }
}
