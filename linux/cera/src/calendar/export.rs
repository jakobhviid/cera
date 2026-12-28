//! Export…: a calendar as an `.ics` file, as the web calendar's Export calendar does (DESIGN.md, "Import and export, a
//! basic"): it starts at once, says how far it has come in the web calendar's words, and then offers the file to save
//! through the file chooser (the portal in the Flatpak). The core reads and decrypts (`cera_core::calendar`, Export).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use adw::prelude::*;
use cera_core::calendar::{CalendarKind, ExportProgress, Exported};
use gtk::{gio, glib};

use super::{CalendarWindow, edit};
use crate::tasks;

/// Opens Export… for the calendar `calendar_id` of the account `user_id`, one of the person's own or shared with them.
pub fn show(window: &CalendarWindow, user_id: &str, calendar_id: &str) {
    let Some(open) = edit::account(window, user_id) else { return };
    let Some(calendar) = window
        .accounts()
        .into_iter()
        .find(|calendars| calendars.account.user_id == user_id)
        .and_then(|calendars| calendars.calendars.into_iter().find(|calendar| calendar.id == calendar_id))
    else {
        return;
    };
    if !matches!(calendar.kind, CalendarKind::Mine | CalendarKind::Shared) {
        window.toast("Proton keeps a subscription's and a holiday calendar's events; they are not exported");
        return;
    }
    let progress = Arc::new(ExportProgress::default());
    let bar = gtk::ProgressBar::builder().show_text(false).build();
    let dialog = adw::AlertDialog::new(Some("Export calendar"), Some("Loading events"));
    dialog.set_extra_child(Some(&bar));
    dialog.add_responses(&[("cancel", "_Cancel"), ("save", "_Save ICS File…")]);
    dialog.set_response_enabled("save", false);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("cancel");
    let finished: Rc<Cell<bool>> = Rc::default();
    // Where it has come, four times a second while it runs.
    {
        let (weak, progress, bar, finished) = (dialog.downgrade(), Arc::clone(&progress), bar.clone(), Rc::clone(&finished));
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let Some(dialog) = weak.upgrade() else { return glib::ControlFlow::Break };
            if finished.get() {
                return glib::ControlFlow::Break;
            }
            dialog.set_body(&progress.words());
            let (done, total) = (progress.done.load(Ordering::Relaxed), progress.total.load(Ordering::Relaxed));
            if total > 0 {
                #[allow(clippy::cast_precision_loss, reason = "a fraction for a bar")]
                bar.set_fraction(done as f64 / total as f64);
            } else {
                bar.pulse();
            }
            glib::ControlFlow::Continue
        });
    }
    let made: Rc<std::cell::RefCell<Option<Exported>>> = Rc::default();
    {
        let (weak, made, finished, window) = (dialog.downgrade(), Rc::clone(&made), Rc::clone(&finished), window.clone());
        let (reader, id, progress) = (Arc::clone(&open), calendar.id.clone(), Arc::clone(&progress));
        tasks::run(async move { reader.export_calendar(&id, progress).await }, move |result| {
            finished.set(true);
            let Some(dialog) = weak.upgrade() else { return };
            match result {
                Ok(exported) => {
                    bar.set_fraction(1.0);
                    let mut body = format!("{}\n{}", exported.counted(), exported.summary());
                    if !exported.failed.is_empty() {
                        body.push_str("\n\nDetails about events that couldn't be exported:");
                        for failure in exported.failed.iter().take(10) {
                            body.push('\n');
                            body.push_str(failure);
                        }
                        if exported.failed.len() > 10 {
                            body.push_str(&format!("\nand {} more", exported.failed.len() - 10));
                        }
                    }
                    dialog.set_body(&body);
                    dialog.set_response_enabled("save", true);
                    dialog.set_response_label("cancel", "_Close");
                    made.replace(Some(exported));
                }
                Err(problem) if problem.to_string().contains(cera_core::calendar::EXPORT_CANCELLED) => {}
                Err(problem) => {
                    window.toast(&format!("The calendar was not exported: {problem}"));
                    dialog.set_body("The internet connection was interrupted, causing the export process to fail. Please try again.");
                }
            }
        });
    }
    let window_ = window.clone();
    dialog.connect_response(None, move |_, response| {
        if response == "save"
            && let Some(exported) = made.borrow().clone()
        {
            save(&window_, exported);
        }
        if !finished.get() {
            // Stops the reading between two groups of events: nothing more is asked of Proton.
            progress.cancelled.store(true, Ordering::Relaxed);
        }
    });
    dialog.present(Some(window.window()));
}

/// The file chooser, named as the web calendar names the file, then the file written.
fn save(window: &CalendarWindow, exported: Exported) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Calendars (.ics)"));
    filter.add_suffix("ics");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title("Save ICS File")
        .accept_label("Save")
        .initial_name(&exported.file_name)
        .filters(&filters)
        .modal(true)
        .build();
    let (window, parent) = (window.clone(), window.window().clone());
    dialog.save(Some(&parent), gio::Cancellable::NONE, move |chosen| {
        let file = match chosen {
            Ok(file) => file,
            Err(error) => {
                if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                    window.toast(&format!("The file chooser did not open: {}", error.message()));
                }
                return;
            }
        };
        let told = window.clone();
        file.replace_contents_async(
            exported.ics.into_bytes(),
            None,
            false,
            gio::FileCreateFlags::REPLACE_DESTINATION,
            gio::Cancellable::NONE,
            move |written| match written {
                Ok(_) => told.toast("Calendar exported"),
                Err((_, error)) => told.toast(&format!("The file was not saved: {}", error.message())),
            },
        );
    });
}
