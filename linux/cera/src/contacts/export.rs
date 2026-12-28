//! Exporting contacts as `.vcf` files and dragging them out (DESIGN.md, "The Contacts window", vCard import and
//! export; `docs/design/drag-and-drop.md`, 4 and 9): **Export…** writes the contacts selected, or all of them when none
//! is, as one file through the file chooser (the portal's in a Flatpak); a **drag** from the list carries the same as a
//! `.vcf` file and as text, written only when the receiving app asks for it, from the cards the store holds, so
//! dragging asks Proton nothing (`export_stored_contacts`). The cards of an export that lacks some on this computer are
//! fetched first, a few at a time (`export_contacts`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::contacts::{Entry, Exported, Style, export_file_name};
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib};

use super::ContactsWindow;
use crate::tasks;

/// The vCard text once read, shared between the drag and what it gives.
type Text = Rc<RefCell<Option<String>>>;

mod imp {
    use std::future::Future;
    use std::pin::Pin;

    use super::*;

    #[derive(Default)]
    pub struct ContactContent {
        pub vcf: RefCell<Text>,
        pub words: RefCell<String>,
        pub name: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ContactContent {
        const NAME: &'static str = "CeraContactContent";
        type Type = super::ContactContent;
        type ParentType = gdk::ContentProvider;
    }

    impl ObjectImpl for ContactContent {}

    impl ContentProviderImpl for ContactContent {
        fn formats(&self) -> gdk::ContentFormats {
            gdk::ContentFormatsBuilder::new()
                .add_type(gdk::FileList::static_type())
                .add_mime_type("text/vcard")
                .add_mime_type("text/plain;charset=utf-8")
                .add_mime_type("text/plain")
                .build()
        }

        fn value(&self, type_: glib::Type) -> Result<glib::Value, glib::Error> {
            if type_ != gdk::FileList::static_type() {
                return self.parent_value(type_);
            }
            let vcf = self.vcf.borrow().borrow().clone().ok_or_else(not_ready)?;
            let path = staged(&self.name.borrow(), &vcf).map_err(|problem| glib::Error::new(gio::IOErrorEnum::Failed, &problem.to_string()))?;
            Ok(gdk::FileList::from_array(&[gio::File::for_path(path)]).to_value())
        }

        fn write_mime_type_future(
            &self,
            mime_type: &str,
            stream: &gio::OutputStream,
            io_priority: glib::Priority,
        ) -> Pin<Box<dyn Future<Output = Result<(), glib::Error>> + 'static>> {
            let bytes = match mime_type {
                "text/vcard" => self.vcf.borrow().borrow().clone().ok_or_else(not_ready),
                plain if plain.starts_with("text/plain") => Ok(self.words.borrow().clone()),
                _ => return self.parent_write_mime_type_future(mime_type, stream, io_priority),
            };
            let stream = stream.clone();
            Box::pin(async move {
                let bytes = bytes?.into_bytes();
                stream.write_all_future(bytes, io_priority).await.map(|_| ()).map_err(|(_, problem)| problem)
            })
        }
    }

    fn not_ready() -> glib::Error {
        glib::Error::new(gio::IOErrorEnum::NotInitialized, "The contacts are still being read")
    }
}

glib::wrapper! {
    pub struct ContactContent(ObjectSubclass<imp::ContactContent>) @extends gdk::ContentProvider;
}

impl ContactContent {
    /// What contacts dragged out give: `vcf` once read, `words` as plain text ("Anna Berg <anna@example.com>" a line each),
    /// the file named `name`.
    fn new(vcf: Text, words: String, name: String) -> Self {
        let content: Self = glib::Object::new();
        content.imp().vcf.replace(vcf);
        content.imp().words.replace(words);
        content.imp().name.replace(name);
        content
    }
}

/// Writes `vcf` as `name` in the runtime folder's drag folder, where only the last thing dragged out stays: a drop reads
/// the file after it is given, so it is kept until the next drag.
fn staged(name: &str, vcf: &str) -> std::io::Result<PathBuf> {
    let folder = glib::user_runtime_dir().join("cera").join("drag");
    if folder.exists() {
        for entry in std::fs::read_dir(&folder)?.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    std::fs::write(&path, vcf)?;
    Ok(path)
}

/// Today as the web app dates a file.
fn today() -> jiff::civil::Date {
    let now = glib::DateTime::now_local().ok();
    now.and_then(|now| jiff::civil::Date::new(i16::try_from(now.year()).ok()?, i8::try_from(now.month()).ok()?, i8::try_from(now.day_of_month()).ok()?).ok())
        .unwrap_or_default()
}

/// A line naming a contact for plain text: "Anna Berg <anna@example.com>".
fn line(entry: &Entry) -> String {
    let name = entry.title(Style::FirstLast);
    match entry.emails.first() {
        Some(address) if name.is_empty() => address.clone(),
        Some(address) => format!("{name} <{address}>"),
        None => name,
    }
}

/// The ids of `entries` by account, in the accounts' first-seen order.
fn by_account(entries: &[Entry]) -> Vec<(String, Vec<u64>)> {
    let mut accounts: Vec<(String, Vec<u64>)> = Vec::new();
    for entry in entries {
        match accounts.iter_mut().find(|(user, _)| *user == entry.user_id) {
            Some((_, ids)) => ids.push(entry.id),
            None => accounts.push((entry.user_id.clone(), vec![entry.id])),
        }
    }
    accounts
}

impl ContactsWindow {
    /// The contacts an export or a drag acts on: those selected, else, for an export, every contact there is.
    pub(super) fn entries_chosen(&self) -> Vec<Entry> {
        let inner = self.inner();
        let keys = inner.chosen.borrow().clone();
        keys.iter().filter_map(|key| self.entry(key)).collect()
    }

    /// Export…: the selected contacts as one `.vcf` through the file chooser, every contact when none is selected.
    pub(super) fn export_chosen(&self) {
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        let mut entries = self.entries_chosen();
        if entries.is_empty() {
            entries = inner.entries.borrow().to_vec();
        }
        if entries.is_empty() {
            self.toast("There are no contacts to export");
            return;
        }
        let names: Vec<String> = entries.iter().map(|entry| entry.title(Style::FirstLast)).collect();
        let named: Vec<&str> = names.iter().map(String::as_str).collect();
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("vCard files (.vcf)"));
        filter.add_suffix("vcf");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Export Contacts")
            .accept_label("Export")
            .initial_name(export_file_name(&named, today()))
            .filters(&filters)
            .modal(true)
            .build();
        let this = self.clone();
        dialog.save(Some(self.window()), gio::Cancellable::NONE, move |chosen| match chosen {
            Ok(file) => this.write_export(entries, file),
            Err(error) => {
                if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                    this.toast(&format!("The file chooser did not open: {}", error.message()));
                }
            }
        });
    }

    /// Reads the cards of `entries` and writes them to `file`, saying what was done.
    fn write_export(&self, entries: Vec<Entry>, file: gio::File) {
        let accounts: Vec<_> = by_account(&entries).into_iter().filter_map(|(user, ids)| Some((self.open_of(&user)?, ids))).collect();
        if accounts.is_empty() {
            self.toast("The account is no longer open, so nothing was exported");
            return;
        }
        let waiting = adw::Toast::builder().title("Exporting contacts…").timeout(0).build();
        self.inner().toasts.add_toast(waiting.clone());
        let this = self.clone();
        tasks::run(
            async move {
                let mut all = Exported::default();
                for (open, ids) in accounts {
                    let one = open.export_contacts(&ids).await?;
                    all.text.push_str(&one.text);
                    all.count += one.count;
                    all.asked += one.asked;
                    all.left_out.extend(one.left_out);
                }
                Ok::<_, cera_core::mail::MailError>(all)
            },
            move |exported| {
                waiting.dismiss();
                match exported {
                    Err(error) => {
                        this.toast(&format!("The contacts could not be exported: {}", super::edit::why(&error)));
                    }
                    Ok(exported) if exported.count == 0 => this.left_out_dialog("Nothing Was Exported", &exported),
                    Ok(exported) => {
                        let name = file.basename().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        let count = exported.count;
                        let this = this.clone();
                        glib::spawn_future_local(async move {
                            let written = file.replace_contents_future(exported.text.clone().into_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION).await;
                            match written {
                                Ok(_) => {
                                    this.toast(&format!("{} exported to {name}", if count == 1 { "1 contact".to_owned() } else { format!("{count} contacts") }));
                                    if !exported.left_out.is_empty() {
                                        this.left_out_dialog("Some Contacts Were Left Out", &exported);
                                    }
                                }
                                Err((_, error)) => this.toast(&format!("The file was not written: {}", error.message())),
                            }
                        });
                    }
                }
            },
        );
    }

    /// Says which contacts an export left out, and why.
    fn left_out_dialog(&self, heading: &str, exported: &Exported) {
        let list: Vec<String> = exported.left_out.iter().take(8).map(|(name, why)| format!("“{name}”: {why}")).collect();
        let more = exported.left_out.len().saturating_sub(list.len());
        let mut body = list.join("\n");
        if more > 0 {
            body.push_str(&format!("\nand {more} more"));
        }
        let dialog = adw::AlertDialog::builder().heading(heading).body(body).build();
        dialog.add_response("ok", "OK");
        dialog.present(Some(self.window()));
    }

    /// A list row as the start of a drag: the contacts selected (this one when it is not among them) as a `.vcf` file
    /// and as text, for the desktop's file manager, a composer, another app.
    pub(super) fn row_drag(&self, row: &gtk::Box) {
        let source = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
        let (this, weak) = (self.clone(), row.downgrade());
        source.connect_prepare(move |_, _, _| {
            let row = weak.upgrade()?;
            this.drag_content(&row.widget_name())
        });
        let (this, weak) = (self.clone(), row.downgrade());
        source.connect_drag_begin(move |source, drag| {
            // The card Cera's windows draw for a drag (the first name, the count, and the line a target says its word on);
            // the row's own picture where nothing is held.
            let held = super::dragged();
            let entries: Vec<Entry> = held.iter().flat_map(|held| held.keys.iter().filter_map(|key| this.entry(key))).collect();
            if let Some(first) = entries.first() {
                let count = entries.len();
                crate::drag::Icon::show(drag, &first.title(Style::FirstLast), (count > 1).then(|| count.to_string()).as_deref());
            } else if let Some(row) = weak.upgrade() {
                let icon = gtk::WidgetPaintable::new(Some(&row));
                source.set_icon(Some(&icon), 0, 0);
            }
        });
        source.connect_drag_end(|_, _, _| {
            super::set_dragged(None);
            crate::drag::release();
        });
        row.add_controller(source);
    }

    /// What dragging the contact `key` gives; read from the cards the store holds, nothing asked of Proton.
    fn drag_content(&self, key: &str) -> Option<gdk::ContentProvider> {
        if self.is_editing() {
            return None;
        }
        let inner = self.inner();
        let mut entries = if inner.chosen.borrow().iter().any(|chosen| chosen == key) { self.entries_chosen() } else { vec![self.entry(key)?] };
        if entries.is_empty() {
            entries = vec![self.entry(key)?];
        }
        let words = entries.iter().map(line).collect::<Vec<_>>().join("\n");
        crate::drag::hold(crate::drag::What::Cards);
        let accounts_of: Vec<&str> = entries.iter().map(|entry| entry.user_id.as_str()).collect();
        super::set_dragged(Some(super::Dragged {
            user_id: accounts_of.first().filter(|first| accounts_of.iter().all(|user| user == *first)).map(|first| (*first).to_owned()),
            keys: entries.iter().map(Entry::key).collect(),
            people: entries.iter().filter_map(|entry| Some((entry.title(Style::FirstLast), entry.emails.first()?.clone()))).collect(),
        }));
        let names: Vec<String> = entries.iter().map(|entry| entry.title(Style::FirstLast)).collect();
        let named: Vec<&str> = names.iter().map(String::as_str).collect();
        let name = export_file_name(&named, today());
        let accounts: Vec<_> = by_account(&entries).into_iter().filter_map(|(user, ids)| Some((self.open_of(&user)?, ids))).collect();
        let vcf: Text = Rc::new(RefCell::new(None));
        let ready = Rc::clone(&vcf);
        tasks::run(
            async move {
                let mut text = String::new();
                for (open, ids) in accounts {
                    if let Ok(one) = open.export_stored_contacts(&ids).await {
                        text.push_str(&one.text);
                    }
                }
                text
            },
            move |text| {
                if !text.is_empty() {
                    ready.replace(Some(text));
                }
            },
        );
        Some(ContactContent::new(vcf, words, name).upcast())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(user: &str, id: u64, name: &str, emails: &[&str]) -> Entry {
        Entry { user_id: user.to_owned(), id, name: name.to_owned(), emails: emails.iter().map(|&email| email.to_owned()).collect(), whose: None }
    }

    #[test]
    fn contacts_are_named_for_plain_text_and_grouped_by_account() {
        assert_eq!(line(&entry("a", 1, "Anna Berg", &["anna@example.com", "b@example.com"])), "Anna Berg <anna@example.com>");
        assert_eq!(line(&entry("a", 2, "Bob", &[])), "Bob");
        let entries = [entry("a", 1, "A", &[]), entry("b", 1, "B", &[]), entry("a", 2, "C", &[])];
        assert_eq!(by_account(&entries), [("a".to_owned(), vec![1, 2]), ("b".to_owned(), vec![1])]);
    }

    #[test]
    fn what_a_drop_asks_for_is_given() {
        crate::gtk_test::run("contacts_what_a_drop_asks_for_is_given", || {
            let vcf: Text = Rc::new(RefCell::new(None));
            let content = ContactContent::new(Rc::clone(&vcf), "Anna Berg <anna@example.com>".to_owned(), "Anna Berg-2026-12-28.vcf".to_owned());
            let formats = content.formats();
            assert!(formats.contains_type(gdk::FileList::static_type()) && formats.contain_mime_type("text/vcard"));
            assert!(content.value(gdk::FileList::static_type()).is_err(), "no file before the cards are read");
            vcf.replace(Some("BEGIN:VCARD\r\nEND:VCARD\r\n".to_owned()));
            let list = content.value(gdk::FileList::static_type()).expect("a file").get::<gdk::FileList>().expect("a list");
            let path = list.files()[0].path().expect("a path");
            assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("Anna Berg-2026-12-28.vcf"));
            assert_eq!(std::fs::read_to_string(&path).expect("written"), "BEGIN:VCARD\r\nEND:VCARD\r\n");
            let _ = std::fs::remove_file(path);
        });
    }
}
