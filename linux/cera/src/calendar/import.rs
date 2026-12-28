//! Import…: an `.ics` file's events added to a calendar the person may write to, as the web calendar's Import events
//! does (DESIGN.md, "Import and export, a basic"): the file chosen through the file chooser (the portal in the
//! Flatpak), how many events it holds said before anything is added, the web calendar's question for a file of
//! invitations and for one with parts that cannot be imported, its progress, and its summary, each in its words. The
//! core reads the file and sends the events (`cera_core::calendar`, Import).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use adw::prelude::*;
use cera_core::calendar::{CalendarInfo, IMPORT_ABOUT, ImportFile, ImportProgress};
use cera_core::core::OpenAccount;
use gtk::{gdk, gio, glib};

use super::CalendarWindow;
use crate::tasks;

/// A calendar a file can go to, with its account.
#[derive(Clone)]
struct Target {
    open: Arc<OpenAccount>,
    user_id: String,
    calendar: CalendarInfo,
}

/// The file chosen and read for the calendar chosen.
struct Chosen {
    name: String,
    bytes: glib::Bytes,
    /// The account it was read for (times without a zone are read in that account's zone).
    read_for: String,
    file: ImportFile,
}

/// Opens Import… for the calendar `calendar_id` of the account `user_id`, or with no calendar chosen yet (the main
/// menu's, a drop on the grid) for the first the person may write to, and with `file` read at once when one was
/// dropped. Only calendars the person may write to are offered, as the web calendar offers them; the others' events
/// are Proton's to keep.
pub fn show(window: &CalendarWindow, user_id: &str, calendar_id: Option<&str>, file: Option<gio::File>) {
    let several = window.accounts().len() > 1;
    let targets: Vec<Target> = window
        .accounts()
        .into_iter()
        .flat_map(|calendars| {
            let (open, user_id) = (calendars.open, calendars.account.user_id);
            calendars
                .calendars
                .into_iter()
                .filter(|calendar| calendar.writable)
                .map(move |calendar| Target { open: Arc::clone(&open), user_id: user_id.clone(), calendar })
        })
        .collect();
    if targets.is_empty() {
        window.toast("You need to have an active personal calendar to import your events from ICS.");
        return;
    }
    let first = calendar_id
        .and_then(|id| targets.iter().position(|target| target.user_id == user_id && target.calendar.id == id))
        .unwrap_or(0);
    let targets = Rc::new(targets);
    let chosen: Rc<RefCell<Option<Chosen>>> = Rc::default();

    let dialog = adw::AlertDialog::new(Some("Import events"), Some(IMPORT_ABOUT));
    let fields = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let file_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let choose = gtk::Button::with_mnemonic("_Choose File…");
    let file_label = gtk::Label::builder().label("No file chosen").ellipsize(gtk::pango::EllipsizeMode::Middle).xalign(0.0).hexpand(true).build();
    file_label.add_css_class("dim-label");
    file_row.append(&choose);
    file_row.append(&file_label);
    fields.append(&file_row);
    let names: Vec<String> = targets
        .iter()
        .map(|target| if several { format!("{} ({})", target.calendar.name, target.calendar.email) } else { target.calendar.name.clone() })
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let calendars = gtk::DropDown::from_strings(&names);
    calendars.set_selected(u32::try_from(first).unwrap_or(0));
    if targets.len() > 1 {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::with_mnemonic("_Import to:");
        label.set_mnemonic_widget(Some(&calendars));
        row.append(&label);
        calendars.set_hexpand(true);
        row.append(&calendars);
        fields.append(&row);
    }
    dialog.set_extra_child(Some(&fields));
    dialog.add_responses(&[("cancel", "_Cancel"), ("import", "_Import")]);
    dialog.set_response_enabled("import", false);
    dialog.set_response_appearance("import", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("import"));
    dialog.set_close_response("cancel");

    // Reads the chosen file for the chosen calendar's account, and says what it holds.
    let read: Rc<dyn Fn(String, glib::Bytes)> = {
        let (weak, targets, chosen, calendars, file_label) = (dialog.downgrade(), Rc::clone(&targets), Rc::clone(&chosen), calendars.clone(), file_label.clone());
        Rc::new(move |name: String, bytes: glib::Bytes| {
            let Some(target) = targets.get(calendars.selected() as usize).cloned() else { return };
            let (weak, chosen, file_label) = (weak.clone(), Rc::clone(&chosen), file_label.clone());
            let (reader, read_name, read_bytes) = (Arc::clone(&target.open), name.clone(), bytes.to_vec());
            file_label.set_label(&name);
            tasks::run(async move { reader.read_import(&read_name, &read_bytes).await }, move |result| {
                let Some(dialog) = weak.upgrade() else { return };
                match result {
                    Ok(Ok(file)) => {
                        dialog.set_body(&holds(&name, &file));
                        dialog.set_response_enabled("import", true);
                        chosen.replace(Some(Chosen { name, bytes, read_for: target.user_id, file }));
                    }
                    // As the web calendar: the reason in place of the text, and the file let go.
                    Ok(Err(refused)) => {
                        dialog.set_body(&refused.to_string());
                        dialog.set_response_enabled("import", false);
                        file_label.set_label("No file chosen");
                        chosen.replace(None);
                    }
                    Err(problem) => {
                        dialog.set_body(&format!("The file could not be read: {problem}"));
                        dialog.set_response_enabled("import", false);
                        chosen.replace(None);
                    }
                }
            });
        })
    };
    {
        let (read, weak) = (Rc::clone(&read), dialog.downgrade());
        choose.connect_clicked(move |button| {
            let Some(dialog) = weak.upgrade() else { return };
            pick(button, &dialog, Rc::clone(&read));
        });
    }
    {
        // Another account reads times without a zone in its own zone: the file is read again for it.
        let (read, chosen, targets) = (Rc::clone(&read), Rc::clone(&chosen), Rc::clone(&targets));
        calendars.connect_selected_notify(move |calendars| {
            let Some(target) = targets.get(calendars.selected() as usize) else { return };
            let again = chosen.borrow().as_ref().filter(|chosen| chosen.read_for != target.user_id).map(|chosen| (chosen.name.clone(), chosen.bytes.clone()));
            if let Some((name, bytes)) = again {
                read(name, bytes);
            }
        });
    }
    if let Some(file) = file {
        load(file, &dialog, Rc::clone(&read));
    }
    let window_ = window.clone();
    dialog.connect_response(None, move |_, response| {
        if response != "import" {
            return;
        }
        let Some(target) = targets.get(calendars.selected() as usize).cloned() else { return };
        if let Some(chosen) = chosen.take() {
            invitations(&window_, target, chosen);
        }
    });
    dialog.present(Some(window.window()));
}

/// The file chooser, for `.ics` files; the file chosen is read.
fn pick(button: &gtk::Button, dialog: &adw::AlertDialog, read: Rc<dyn Fn(String, glib::Bytes)>) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Calendars (.ics)"));
    filter.add_suffix("ics");
    filter.add_mime_type("text/calendar");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let chooser = gtk::FileDialog::builder().title("Choose an ICS File").accept_label("Choose").filters(&filters).modal(true).build();
    let parent = button.root().and_downcast::<gtk::Window>();
    let weak = dialog.downgrade();
    chooser.open(parent.as_ref(), gio::Cancellable::NONE, move |picked| {
        let (Ok(file), Some(dialog)) = (picked, weak.upgrade()) else { return };
        load(file, &dialog, Rc::clone(&read));
    });
}

/// The file's bytes, then read.
fn load(file: gio::File, dialog: &adw::AlertDialog, read: Rc<dyn Fn(String, glib::Bytes)>) {
    let name = file.basename().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let weak = dialog.downgrade();
    file.load_bytes_async(gio::Cancellable::NONE, move |loaded| match loaded {
        Ok((bytes, _)) => read(name, bytes),
        Err(error) => {
            if let Some(dialog) = weak.upgrade() {
                dialog.set_body(&format!("An error occurred reading your file \"{name}\". {}", error.message()));
            }
        }
    });
}

/// Takes an `.ics` dropped onto `widget`, the grid (`key` empty: Import… asks the calendar, the drop point ignored as
/// events keep their times) or a calendar row the person may write to (`key` naming it: imported there, the count
/// first), as `docs/design/drag-and-drop.md` has it. Cera's own drag (an event's `.ics` dragged out) is not taken
/// back. Other files are refused with the reason: Proton's events carry no attachments.
pub(super) fn take_drops(widget: &impl IsA<gtk::Widget>, key: String) {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    target.connect_accept(|_, drop| drop.drag().is_none() && drop.formats().contains_type(gdk::FileList::static_type()));
    target.connect_drop(move |target, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else { return false };
        let ics = files.files().into_iter().find(|file| {
            file.basename().is_some_and(|name| name.to_string_lossy().to_lowercase().ends_with(".ics"))
        });
        let uri = ics.as_ref().map(|file| file.uri().to_string()).unwrap_or_default();
        if let Some(widget) = target.widget() {
            let _ = WidgetExt::activate_action(&widget, "win.import-file", Some(&(key.clone(), uri).to_variant()));
        }
        ics.is_some()
    });
    widget.add_controller(target);
}

/// What a file read holds, before anything is added (DESIGN.md: "shows how many events it holds").
fn holds(name: &str, file: &ImportFile) -> String {
    let count = file.to_import();
    let events = if count == 1 { "1 event".to_owned() } else { format!("{count} events") };
    let mut words = format!("\u{201c}{name}\u{201d} holds {events} to import.");
    let discarded = file.discarded();
    if discarded > 0 {
        words.push_str(&format!(" {discarded} more cannot be imported."));
    }
    words
}

/// A file of invitations or answers to them first asks whether to import them as simple events, as the web calendar
/// asks.
fn invitations(window: &CalendarWindow, target: Target, chosen: Chosen) {
    let Some((title, words)) = chosen.file.invitation_question() else {
        partial(window, target, chosen);
        return;
    };
    let dialog = adw::AlertDialog::new(Some(title), Some(&words));
    dialog.add_responses(&[("cancel", "_Cancel"), ("import", "_Import")]);
    dialog.set_response_appearance("import", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("cancel");
    let chosen = RefCell::new(Some(chosen));
    let window_ = window.clone();
    dialog.connect_response(None, move |_, response| {
        if response == "import"
            && let Some(chosen) = chosen.take()
        {
            partial(&window_, target.clone(), chosen);
        }
    });
    dialog.present(Some(window.window()));
}

/// A file with parts that cannot be imported says so, with each named, before the rest is imported.
fn partial(window: &CalendarWindow, target: Target, chosen: Chosen) {
    let Some((title, line)) = chosen.file.partial_question() else {
        import(window, target, chosen.file);
        return;
    };
    let body = format!(
        "This file contains some data that we cannot import:\n\u{201c}{}\u{201d}\n\nProton Calendar currently does not support certain event types, details and formats.",
        chosen.name
    );
    let dialog = adw::AlertDialog::new(Some(title), Some(&body));
    let rows: Vec<String> = chosen.file.problems.iter().map(cera_calendar::import::Problem::text).collect();
    dialog.set_extra_child(Some(&details("_Details", Some(&line), &rows)));
    dialog.add_response("cancel", "_Cancel");
    let any = chosen.file.to_import() > 0;
    if any {
        dialog.add_response("continue", "C_ontinue Import");
        dialog.set_response_appearance("continue", adw::ResponseAppearance::Suggested);
    }
    dialog.set_close_response("cancel");
    let file = RefCell::new(Some(chosen.file));
    let window_ = window.clone();
    dialog.connect_response(None, move |_, response| {
        if response == "continue"
            && let Some(file) = file.take()
        {
            import(&window_, target.clone(), file);
        }
    });
    dialog.present(Some(window.window()));
}

/// The rows of what is not imported behind an expander titled `title`, with the web calendar's line about them above
/// it (a wrapped title of an expander is drawn cut while it is closed).
fn details(title: &str, line: Option<&str>, rows: &[String]) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    if let Some(line) = line {
        column.append(&gtk::Label::builder().label(line).wrap(true).xalign(0.0).build());
    }
    let label = gtk::Label::builder().label(rows.join("\n")).wrap(true).selectable(true).xalign(0.0).yalign(0.0).build();
    let scrolled = gtk::ScrolledWindow::builder().child(&label).min_content_height(60).max_content_height(220).propagate_natural_height(true).build();
    column.append(&gtk::Expander::builder().label(title).use_underline(true).child(&scrolled).build());
    column
}

/// The events sent, with their progress, then the web calendar's summary.
fn import(window: &CalendarWindow, target: Target, file: ImportFile) {
    let progress = Arc::new(ImportProgress::default());
    progress.total.store(file.to_import(), Ordering::Relaxed);
    let bar = gtk::ProgressBar::builder().show_text(false).build();
    let dialog = adw::AlertDialog::new(Some("Import events"), Some("Please don't close the window before the importing process is finished."));
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let counted = gtk::Label::builder().label(progress.words()).wrap(true).xalign(0.0).build();
    column.append(&counted);
    column.append(&bar);
    dialog.set_extra_child(Some(&column));
    dialog.add_response("cancel", "_Cancel");
    dialog.set_close_response("cancel");
    let finished: Rc<std::cell::Cell<bool>> = Rc::default();
    {
        let (weak, progress, bar, counted, finished) = (dialog.downgrade(), Arc::clone(&progress), bar.clone(), counted.clone(), Rc::clone(&finished));
        glib::timeout_add_local(Duration::from_millis(250), move || {
            if weak.upgrade().is_none() || finished.get() {
                return glib::ControlFlow::Break;
            }
            counted.set_label(&progress.words());
            let (done, total) = (progress.imported.load(Ordering::Relaxed), progress.total.load(Ordering::Relaxed));
            if total > 0 {
                #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                bar.set_fraction(done as f64 / total as f64);
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let (weak, finished, window_, column) = (dialog.downgrade(), Rc::clone(&finished), window.clone(), column.clone());
        let (sender, id, progress) = (Arc::clone(&target.open), target.calendar.id.clone(), Arc::clone(&progress));
        tasks::run(async move { sender.import_events(&id, file, progress).await }, move |result| {
            finished.set(true);
            let Some(dialog) = weak.upgrade() else { return };
            dialog.set_response_label("cancel", "_Close");
            match result {
                Ok(imported) => {
                    let (message, _, count) = imported.summary();
                    dialog.set_body(&message);
                    while let Some(child) = column.first_child() {
                        column.remove(&child);
                    }
                    if let Some(count) = count {
                        column.append(&gtk::Label::builder().label(count).wrap(true).xalign(0.0).build());
                    }
                    if !imported.failed.is_empty() {
                        column.append(&details("Click for details", None, &imported.failed));
                    }
                }
                Err(problem) => {
                    window_.toast(&format!("The events were not imported: {problem}"));
                    dialog.set_body("An unexpected error occurred. Import must be restarted.");
                }
            }
        });
    }
    dialog.connect_response(None, move |_, _| {
        if !finished.get() {
            // Nothing more is sent; the events Proton has taken stay, as in the web calendar.
            progress.cancelled.store(true, Ordering::Relaxed);
        }
    });
    dialog.present(Some(window.window()));
}
