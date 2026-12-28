//! The divider between a window's list and the pane beside it, Mail's list and reading pane and Contacts' list and
//! card (DESIGN.md, "Layout"): `AdwNavigationSplitView` has no handle of its own, so a thin one lies over the list's
//! trailing edge and sets the list's width by pinning the split view's minimum and maximum sidebar width to it. The
//! width is the person's (the window kind's own until dragged, within its column's limits, never so wide that the pane
//! keeps under its least: `cera_core::windows::Column`), kept in `windows.json` across runs, one for each window. It
//! is not a fraction: the window growing or shrinking changes the pane alone.
//!
//! A drag, Left and Right (16, with Shift 64) and a double click (back to 380) move it; it is a separator to a screen
//! reader, with its value. It is hidden while the split view is folded to one pane.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::windows::{Column, Kind};
use gtk::gdk;

/// How wide the handle's hit area is, over the 1 pixel separator.
const HIT: i32 = 6;
/// One press of an arrow moves it this far, and with Shift this far.
const STEP: i32 = 16;
const BIG_STEP: i32 = 64;

struct State {
    kind: Kind,
    column: Column,
    split: adw::NavigationSplitView,
    handle: gtk::Box,
    /// What the person chose, kept in the settings.
    chosen: Cell<i32>,
    /// What the list is now: the choice, within what the window allows.
    shown: Cell<i32>,
}

impl State {
    /// Pins the list to `chosen` within what the window leaves it, and tells a screen reader.
    fn apply(&self, chosen: i32) {
        let width = self.column.width_in(chosen, self.split.width());
        self.shown.set(width);
        let (min, max) = (f64::from(width), f64::from(width));
        // Growing: the maximum first, so the minimum is never above it.
        if min > self.split.max_sidebar_width() {
            self.split.set_max_sidebar_width(max);
            self.split.set_min_sidebar_width(min);
        } else {
            self.split.set_min_sidebar_width(min);
            self.split.set_max_sidebar_width(max);
        }
        self.handle.update_property(&[
            gtk::accessible::Property::ValueNow(f64::from(width)),
            gtk::accessible::Property::ValueMin(f64::from(self.column.min)),
            gtk::accessible::Property::ValueMax(f64::from(self.column.max)),
        ]);
    }

    /// Moves it to `chosen` and keeps that as the choice.
    fn set(&self, chosen: i32) {
        let chosen = chosen.clamp(i32::from(self.column.min), i32::from(self.column.max));
        self.chosen.set(chosen);
        self.apply(chosen);
        crate::window_state::keep_list_width(self.kind, chosen as u16);
    }
}

/// The split view with its handle over the list's trailing edge; put this where the split view was.
///
/// `kind`'s window must be one with a list column (`Kind::column`): Mail and Contacts.
pub fn install(split: &adw::NavigationSplitView, kind: Kind) -> gtk::Overlay {
    let column = kind.column().expect("a window with a list column");
    let handle = gtk::Box::builder()
        .width_request(HIT)
        .focusable(true)
        .vexpand(true)
        .accessible_role(gtk::AccessibleRole::Separator)
        .orientation(gtk::Orientation::Vertical)
        .build();
    handle.add_css_class("cera-divider");
    handle.set_cursor(gdk::Cursor::from_name("col-resize", None).as_ref());
    handle.update_property(&[gtk::accessible::Property::Label("List Width")]);
    handle.set_tooltip_text(Some("Drag to change the list's width; double-click to reset"));
    split.set_sidebar_width_unit(adw::LengthUnit::Px);

    let chosen = i32::from(crate::window_state::get().list_width(kind).unwrap_or(column.default));
    let state = Rc::new(State { kind, column, split: split.clone(), handle: handle.clone(), chosen: Cell::new(chosen), shown: Cell::new(chosen) });
    state.apply(chosen);

    let overlay = gtk::Overlay::builder().child(split).build();
    overlay.add_overlay(&handle);
    overlay.set_measure_overlay(&handle, false);
    {
        // Over the list's trailing edge, wherever the split view has put it.
        let split = split.clone();
        overlay.connect_get_child_position(move |overlay, widget| {
            if !widget.has_css_class("cera-divider") {
                return None;
            }
            let bounds = split.sidebar()?.compute_bounds(overlay)?;
            let edge = (bounds.x() + bounds.width()).round() as i32;
            Some(gdk::Rectangle::new(edge - HIT / 2, 0, HIT, overlay.height()))
        });
    }
    // The handle has no place while the split view shows one pane at a time.
    {
        handle.set_visible(!split.is_collapsed());
        let handle = handle.clone();
        split.connect_collapsed_notify(move |split| handle.set_visible(!split.is_collapsed()));
    }
    // A window growing or shrinking changes what the choice may be; the choice itself stays.
    {
        let (state, last) = (Rc::clone(&state), Cell::new(-1));
        split.add_tick_callback(move |split, _| {
            if split.width() != last.replace(split.width()) {
                state.apply(state.chosen.get());
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    // Dragging.
    let drag = gtk::GestureDrag::new();
    // The pointer is measured in the split view's own coordinates: a gesture's offset is in the handle's, and the
    // handle moves with the edge, so the list would follow half as far as the pointer went.
    let start = Rc::new(Cell::new((chosen, 0.0)));
    let pointer_x = |state: &State, gesture: &gtk::GestureDrag| -> f64 {
        let at = gesture.point(None::<&gdk::EventSequence>).map_or(0.0, |(x, _)| x);
        state.handle.compute_point(&state.split, &gtk::graphene::Point::new(at as f32, 0.0)).map_or(at, |point| f64::from(point.x()))
    };
    {
        let (state, start) = (Rc::clone(&state), Rc::clone(&start));
        drag.connect_drag_begin(move |gesture, _, _| {
            start.set((state.shown.get(), pointer_x(&state, gesture)));
            state.handle.add_css_class("dragging");
        });
    }
    {
        let (state, start) = (Rc::clone(&state), Rc::clone(&start));
        drag.connect_drag_update(move |gesture, _, _| {
            let rtl = state.handle.direction() == gtk::TextDirection::Rtl;
            let (width, from) = start.get();
            let dx = pointer_x(&state, gesture) - from;
            let moved = if rtl { -dx } else { dx };
            state.apply(width + moved.round() as i32);
        });
    }
    {
        let state = Rc::clone(&state);
        drag.connect_drag_end(move |_, _, _| {
            state.handle.remove_css_class("dragging");
            // What the drag ended on is the choice, within the limits the window gave it.
            state.set(state.shown.get());
        });
    }
    handle.add_controller(drag);
    // Double click: back to the default.
    let click = gtk::GestureClick::new();
    {
        let state = Rc::clone(&state);
        click.connect_pressed(move |gesture, presses, _, _| {
            if presses == 2 {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                state.set(i32::from(state.column.default));
            }
        });
    }
    handle.add_controller(click);
    // Keys, with the handle focused.
    let keys = gtk::EventControllerKey::new();
    {
        let state = Rc::clone(&state);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let step = if modifiers.contains(gdk::ModifierType::SHIFT_MASK) { BIG_STEP } else { STEP };
            let rtl = state.handle.direction() == gtk::TextDirection::Rtl;
            let direction = match key {
                gdk::Key::Left => -1,
                gdk::Key::Right => 1,
                _ => return gtk::glib::Propagation::Proceed,
            };
            state.set(state.shown.get() + direction * if rtl { -step } else { step });
            gtk::glib::Propagation::Stop
        });
    }
    handle.add_controller(keys);
    overlay
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A width is kept per window within its column's limits, whatever is asked of the divider, and a window with no
    /// room for it shows the least; the choice itself stays for when there is room.
    #[test]
    fn a_width_is_kept_per_window_within_its_columns_limits() {
        crate::gtk_test::run("a_width_is_kept_per_window_within_its_columns_limits", || {
            let (contacts, mail) = (Kind::Contacts.column().unwrap(), Kind::Mail.column().unwrap());
            let split = adw::NavigationSplitView::new();
            let framed = install(&split, Kind::Contacts);
            assert_eq!(split.min_sidebar_width(), f64::from(contacts.min), "no room yet: the least");
            drop(framed);

            let state = State { kind: Kind::Contacts, column: contacts, split: split.clone(), handle: gtk::Box::new(gtk::Orientation::Vertical, 0), chosen: Cell::new(0), shown: Cell::new(0) };
            state.set(5000);
            assert_eq!(crate::window_state::get().list_width(Kind::Contacts), Some(contacts.max), "dragged too far: the most");
            assert_eq!(state.chosen.get(), i32::from(contacts.max), "the choice is the most, though a small window shows less");
            state.set(10);
            assert_eq!(crate::window_state::get().list_width(Kind::Contacts), Some(contacts.min));
            state.set(400);
            assert_eq!(crate::window_state::get().list_width(Kind::Contacts), Some(400));
            assert_eq!(crate::window_state::get().list_width(Kind::Mail), Some(mail.default), "Mail's own is not moved");
        });
    }
}
