//! Insert ▸ Free Times… (DESIGN.md, "Moving between the windows", 6): the core's week (`cera_core::free_times`) as a
//! grid of half hours, the person's busy times shaded, the past not markable. A click or Space marks a cell, a drag
//! marks (or clears) every cell it passes; Insert puts the core's words at the caret.

use std::cell::Cell as Flag;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::free_times::{self, Cell, Week};
use gtk::glib;

/// The grid's look: a cell small and flat, busy shaded, marked in the accent colour, the past left blank.
pub const STYLE: &str = "
.free-times-cell { min-width: 56px; min-height: 14px; padding: 0; border-radius: 0; background: alpha(currentColor, 0.04); }
.free-times-cell.busy { background: alpha(currentColor, 0.18); }
.free-times-cell:checked { background: @accent_bg_color; }
.free-times-cell:disabled { background: none; box-shadow: inset 0 -1px alpha(currentColor, 0.06); }
";

/// Shows the week over `parent`; `insert` gets the words once the person chooses Insert.
pub fn show(parent: &impl IsA<gtk::Widget>, week: Week, insert: impl Fn(String) + 'static) {
    let clock = crate::clock::time_words;
    let dialog = adw::Dialog::builder().title("Free Times").content_width(560).build();
    let header = adw::HeaderBar::builder().show_end_title_buttons(false).show_start_title_buttons(false).build();
    let cancel = gtk::Button::with_label("Cancel");
    let done = gtk::Button::builder().label("Insert").sensitive(false).build();
    done.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&done);

    let grid = gtk::Grid::builder().column_spacing(2).row_spacing(1).margin_start(12).margin_end(12).margin_top(6).margin_bottom(12).build();
    for (day, date) in week.days.iter().enumerate() {
        let head = gtk::Label::new(Some(&date.strftime("%a %-d").to_string()));
        head.add_css_class("caption-heading");
        grid.attach(&head, day as i32 + 1, 0, 1, 1);
    }
    for cell in (0..free_times::CELLS).step_by(2) {
        let hour = gtk::Label::builder().label(clock(free_times::cell_start(cell))).xalign(1.0).valign(gtk::Align::Start).build();
        hour.add_css_class("caption");
        hour.add_css_class("dim-label");
        grid.attach(&hour, 0, cell as i32 + 1, 1, 2);
    }
    let buttons: Rc<Vec<Vec<gtk::ToggleButton>>> = Rc::new(
        week.cells
            .iter()
            .enumerate()
            .map(|(day, cells)| {
                cells
                    .iter()
                    .enumerate()
                    .map(|(cell, state)| {
                        let button = gtk::ToggleButton::builder().hexpand(true).build();
                        button.add_css_class("free-times-cell");
                        match state {
                            Cell::Busy => button.add_css_class("busy"),
                            Cell::Past => button.set_sensitive(false),
                            Cell::Free => {}
                        }
                        let said = free_times::cell_said(&week, day, cell, false, &clock);
                        button.set_tooltip_text(Some(&said));
                        button.update_property(&[gtk::accessible::Property::Label(&said)]);
                        grid.attach(&button, day as i32 + 1, cell as i32 + 1, 1, 1);
                        button
                    })
                    .collect()
            })
            .collect(),
    );
    let week = Rc::new(week);
    let marked = {
        let buttons = buttons.clone();
        move || buttons.iter().map(|day| day.iter().map(gtk::ToggleButton::is_active).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    for (day, column) in buttons.iter().enumerate() {
        for (cell, button) in column.iter().enumerate() {
            let (week, done, marked) = (week.clone(), done.clone(), marked.clone());
            button.connect_toggled(move |button| {
                let said = free_times::cell_said(&week, day, cell, button.is_active(), &clock);
                button.update_property(&[gtk::accessible::Property::Label(&said)]);
                done.set_sensitive(!free_times::slots(&week, &marked()).is_empty());
            });
        }
    }

    // A drag marks every cell it passes as the first one became.
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let marking = Rc::new(Flag::new(None::<bool>));
    let at = {
        let grid = grid.clone();
        move |x: f64, y: f64| -> Option<gtk::ToggleButton> {
            let mut found = grid.pick(x, y, gtk::PickFlags::DEFAULT)?;
            loop {
                if let Some(button) = found.downcast_ref::<gtk::ToggleButton>() {
                    return button.is_sensitive().then(|| button.clone());
                }
                found = found.parent()?;
            }
        }
    };
    {
        let (marking, at) = (marking.clone(), at.clone());
        drag.connect_drag_begin(move |gesture, x, y| {
            let Some(button) = at(x, y) else {
                marking.set(None);
                return;
            };
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let on = !button.is_active();
            marking.set(Some(on));
            button.set_active(on);
            button.grab_focus();
        });
    }
    {
        let marking = marking.clone();
        drag.connect_drag_update(move |gesture, dx, dy| {
            let (Some(on), Some((x, y))) = (marking.get(), gesture.start_point()) else { return };
            if let Some(button) = at(x + dx, y + dy) {
                button.set_active(on);
            }
        });
    }
    drag.connect_drag_end(move |_, _, _| marking.set(None));
    grid.add_controller(drag);

    let zone_words = gtk::Label::builder()
        .label(format!("Shaded: busy in your calendars. Times in {}.", cera_core::calendar_window::city_of(week.zone.iana_name().unwrap_or("UTC"))))
        .wrap(true)
        .xalign(0.0)
        .margin_start(12)
        .margin_end(12)
        .build();
    zone_words.add_css_class("dim-label");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.append(&zone_words);
    content.append(&grid);
    let scrolled = gtk::ScrolledWindow::builder().child(&content).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&scrolled));
    dialog.set_child(Some(&view));

    cancel.connect_clicked(glib::clone!(#[weak] dialog, move |_| {
        dialog.close();
    }));
    done.connect_clicked(glib::clone!(#[weak] dialog, move |_| {
        if let Some(words) = free_times::words(&free_times::slots(&week, &marked()), &week.zone, &clock) {
            insert(words);
        }
        dialog.close();
    }));
    dialog.present(Some(parent));
}
