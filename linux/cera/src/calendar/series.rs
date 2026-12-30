//! Which occurrences of a repeating event a change is for, asked in a small popover on the event rather than an alert
//! over the window (DESIGN.md, "Repeating events"; the flow's review A, step 5, wireframe 4): its heading says the
//! change ("Move “Standup”"), its rows the choices the core offers (`cera_core::calendar::series_question`), the
//! narrowest first, chosen, with "Return" at its end. Return or a click takes a row; Escape puts the event back; a
//! click elsewhere takes what the grid already shows (Only This Event for a move), or nothing for a deletion. The grid
//! stays live and nothing is dimmed; once it closes the focus is back on the event.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_core::calendar::{Occurrences, SeriesQuestion};
use gtk::{gdk, glib};

use super::CalendarWindow;

/// Asks `question` on `at` (the event dropped, the button pressed), else on the ghost of a change dropped, else on the
/// event `key` in the grid, else over the grid; `then` hears the choice, `elsewhere` where the popover was left by a
/// click elsewhere, none for Escape.
pub fn ask(window: &CalendarWindow, question: SeriesQuestion, at: Option<gtk::Widget>, key: Option<&str>, elsewhere: Option<Occurrences>, then: impl FnOnce(Option<Occurrences>) + 'static) {
    let anchor = at
        .filter(gtk::Widget::is_mapped)
        .or_else(|| super::drag::ghost().filter(|ghost| ghost.is_mapped()).map(|ghost| ghost.upcast()))
        .or_else(|| key.and_then(|key| window.inner_button(key)).filter(gtk::Widget::is_mapped));
    let popover = gtk::Popover::builder().autohide(true).position(gtk::PositionType::Bottom).css_classes(["cera-series"]).build();
    match &anchor {
        Some(anchor) => popover.set_parent(anchor),
        None => {
            let host: gtk::Widget = window.host().clone().upcast();
            popover.set_parent(&host);
            let (width, height) = (host.width(), host.height());
            popover.set_pointing_to(Some(&gdk::Rectangle::new(width / 2, height / 3, 1, 1)));
        }
    }
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).width_request(240).build();
    content.append(&gtk::Label::builder().label(format!("{}:", question.heading)).xalign(0.0).margin_start(6).css_classes(["heading"]).build());
    let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).build();
    rows.update_property(&[gtk::accessible::Property::Label(&question.heading)]);
    let choices: Vec<Occurrences> = question.choices.iter().map(|(which, _)| *which).collect();
    for (at, (_, words)) in question.choices.iter().enumerate() {
        let line = gtk::Box::builder().spacing(12).build();
        line.append(&gtk::Label::builder().label(*words).xalign(0.0).hexpand(true).build());
        if at == 0 {
            line.append(&gtk::Label::builder().label("Return").css_classes(["dimmed", "caption"]).build());
        }
        rows.append(&gtk::ListBoxRow::builder().child(&line).build());
    }
    content.append(&rows);
    popover.set_child(Some(&content));
    // What was decided: a row, or Escape (none); nothing yet is a click elsewhere.
    let decided: Rc<Cell<Option<Option<Occurrences>>>> = Rc::default();
    {
        let (decided, popover) = (Rc::clone(&decided), popover.downgrade());
        rows.connect_row_activated(move |_, row| {
            decided.set(Some(usize::try_from(row.index()).ok().and_then(|at| choices.get(at).copied())));
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
        });
    }
    let escape = gtk::EventControllerKey::new();
    escape.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let decided = Rc::clone(&decided);
        escape.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                decided.set(Some(None));
            }
            glib::Propagation::Proceed
        });
    }
    popover.add_controller(escape);
    let then = RefCell::new(Some(then));
    let (window, key) = (window.clone(), key.map(str::to_owned));
    popover.connect_closed(move |_| {
        let chosen = decided.get().unwrap_or(elsewhere);
        if let Some(then) = then.borrow_mut().take() {
            // After the popover has gone, so what the choice opens (a toast, another change) is not under it; the
            // focus back on the event, rather than wherever GTK puts it once its anchor (a ghost) has gone.
            let (window, key) = (window.clone(), key.clone());
            glib::idle_add_local_once(move || {
                then(chosen);
                if let Some(tile) = key.and_then(|key| window.inner_button(&key)).filter(gtk::Widget::is_mapped) {
                    tile.grab_focus();
                }
            });
        }
    });
    crate::popovers::unparent_when_closed(&popover);
    popover.popup();
    if let Some(first) = rows.row_at_index(0) {
        rows.select_row(Some(&first));
        first.grab_focus();
    }
}
