//! An event dragged out of the Calendar window (`docs/design/drag-and-drop.md`, 8): to Files or another app, its
//! `.ics` as a file, and as plain text "Design review, Friday 2 January 14:00 to 15:00, Room 4". The grid's own gesture
//! becomes a system drag once the pointer leaves the window. What it gives is written only when the receiving app
//! asks for it: the file is put in the runtime folder (through the file transfer portal in a Flatpak) when a drop
//! asks for a file, never before; the event's iCalendar text was read from the store as the drag began, which asks
//! Proton nothing for an event on screen (`OpenAccount::event_ics`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib};

/// The event's iCalendar text once read, shared between the drag and what it gives.
pub type Ics = Rc<RefCell<Option<String>>>;

mod imp {
    use std::future::Future;
    use std::pin::Pin;

    use super::*;

    #[derive(Default)]
    pub struct EventContent {
        pub ics: RefCell<Ics>,
        pub words: RefCell<String>,
        pub name: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for EventContent {
        const NAME: &'static str = "CeraEventContent";
        type Type = super::EventContent;
        type ParentType = gdk::ContentProvider;
    }

    impl ObjectImpl for EventContent {}

    impl ContentProviderImpl for EventContent {
        fn formats(&self) -> gdk::ContentFormats {
            gdk::ContentFormatsBuilder::new()
                .add_type(gdk::FileList::static_type())
                .add_mime_type("text/calendar")
                .add_mime_type("text/plain;charset=utf-8")
                .add_mime_type("text/plain")
                .build()
        }

        fn value(&self, type_: glib::Type) -> Result<glib::Value, glib::Error> {
            if type_ != gdk::FileList::static_type() {
                return self.parent_value(type_);
            }
            let ics = self.ics.borrow().borrow().clone().ok_or_else(not_ready)?;
            let path = staged(&self.name.borrow(), &ics).map_err(|problem| glib::Error::new(gio::IOErrorEnum::Failed, &problem.to_string()))?;
            Ok(gdk::FileList::from_array(&[gio::File::for_path(path)]).to_value())
        }

        fn write_mime_type_future(
            &self,
            mime_type: &str,
            stream: &gio::OutputStream,
            io_priority: glib::Priority,
        ) -> Pin<Box<dyn Future<Output = Result<(), glib::Error>> + 'static>> {
            let bytes = match mime_type {
                "text/calendar" => self.ics.borrow().borrow().clone().ok_or_else(not_ready),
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
        glib::Error::new(gio::IOErrorEnum::NotInitialized, "The event is still being read")
    }
}

glib::wrapper! {
    pub struct EventContent(ObjectSubclass<imp::EventContent>) @extends gdk::ContentProvider;
}

impl EventContent {
    /// What an event dragged out gives: `ics` once read, `words` as its plain text, the file named by `title`.
    pub fn new(ics: Ics, words: String, title: &str) -> Self {
        let content: Self = glib::Object::new();
        content.imp().ics.replace(ics);
        content.imp().words.replace(words);
        content.imp().name.replace(file_name(title));
        content
    }
}

/// "Design review.ics": the title, with what a file name cannot hold taken out.
pub fn file_name(title: &str) -> String {
    let clean: String = title.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.');
    let clean: String = clean.chars().take(120).collect();
    format!("{}.ics", if clean.is_empty() { "Event" } else { clean.as_str() })
}

/// Writes `ics` as `name` in the runtime folder's drag folder, where only the last event dragged out stays: a drop
/// reads the file after it is given, so it is kept until the next drag. A composer in Cera attaches it from there.
pub fn staged(name: &str, ics: &str) -> std::io::Result<PathBuf> {
    let folder = glib::user_runtime_dir().join("cera").join("drag");
    if folder.exists() {
        for entry in std::fs::read_dir(&folder)?.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    std::fs::write(&path, ics)?;
    Ok(path)
}

thread_local! {
    /// The system drag going on, held until it ends.
    static OUT: RefCell<Option<gdk::Drag>> = const { RefCell::new(None) };
}

/// Begins the system drag of an event from `native` with `device`, `offset` from where the press was, showing `icon`.
/// False where the window cannot begin one (no surface yet).
pub fn begin(native: &impl IsA<gtk::Native>, device: &gdk::Device, content: &gdk::ContentProvider, offset: (f64, f64), icon: &gtk::Widget) -> bool {
    let Some(surface) = native.surface() else { return false };
    let Some(drag) = gdk::Drag::begin(&surface, device, content, gdk::DragAction::COPY, offset.0, offset.1) else { return false };
    gtk::DragIcon::for_drag(&drag).set_child(Some(icon));
    drag.connect_dnd_finished(|_| forget());
    drag.connect_cancel(|_, _| forget());
    OUT.with(|out| out.replace(Some(drag)));
    true
}

fn forget() {
    OUT.with(|out| out.replace(None));
    crate::drag::release();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_by_the_title() {
        assert_eq!(file_name("Design review"), "Design review.ics");
        assert_eq!(file_name("a/b\\c"), "a b c.ics");
        assert_eq!(file_name("  ..hidden"), "hidden.ics");
        assert_eq!(file_name(""), "Event.ics");
    }

    #[test]
    fn what_a_drop_asks_for_is_given() {
        crate::gtk_test::run("what_a_drop_asks_for_is_given", || {
            let ics: Ics = Rc::new(RefCell::new(None));
            let content = EventContent::new(Rc::clone(&ics), "Design review, Friday 2 January 14:00 to 15:00".to_owned(), "Design review");
            let formats = content.formats();
            assert!(formats.contains_type(gdk::FileList::static_type()) && formats.contain_mime_type("text/calendar"));
            assert!(content.value(gdk::FileList::static_type()).is_err(), "no file before the event is read");
            ics.replace(Some("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_owned()));
            let list = content.value(gdk::FileList::static_type()).expect("a file").get::<gdk::FileList>().expect("a list");
            let path = list.files()[0].path().expect("a path");
            assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("Design review.ics"));
            assert_eq!(std::fs::read_to_string(&path).expect("written"), "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n");
            let _ = std::fs::remove_file(path);
        });
    }
}
