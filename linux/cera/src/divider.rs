//! The divider between the Mail list and the reading pane (DESIGN.md, "Layout"): `AdwNavigationSplitView` has no
//! handle of its own, so a thin one lies over the list's trailing edge and sets the list's width by pinning the split
//! view's minimum and maximum sidebar width to it. The width is the person's (380 until dragged, 320 to 560, never so
//! wide that the pane keeps under 420), kept in Cera's settings across runs, one for the window. It is not a
//! fraction: the window growing or shrinking changes the reading pane alone.
//!
//! A drag, Left and Right (16, with Shift 64) and a double click (back to 380) move it; it is a separator to a screen
//! reader, with its value. It is hidden while the split view is folded to one pane.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::preferences::{LIST_WIDTH, MAX_LIST_WIDTH, MIN_LIST_WIDTH, list_width_in};
use gtk::gdk;

/// How wide the handle's hit area is, over the 1 pixel separator.
const HIT: i32 = 6;
/// One press of an arrow moves it this far, and with Shift this far.
const STEP: i32 = 16;
const BIG_STEP: i32 = 64;

struct State {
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
        let width = list_width_in(chosen, self.split.width());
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
            gtk::accessible::Property::ValueMin(f64::from(MIN_LIST_WIDTH)),
            gtk::accessible::Property::ValueMax(f64::from(MAX_LIST_WIDTH)),
        ]);
    }

    /// Moves it to `chosen` and keeps that as the choice.
    fn set(&self, chosen: i32) {
        let chosen = chosen.clamp(i32::from(MIN_LIST_WIDTH), i32::from(MAX_LIST_WIDTH));
        self.chosen.set(chosen);
        self.apply(chosen);
        crate::settings::change(|kept| kept.list_width = chosen as u16);
    }
}

/// The split view with its handle over the list's trailing edge; put this where the split view was.
pub fn install(split: &adw::NavigationSplitView) -> gtk::Overlay {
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

    let chosen = i32::from(crate::settings::get().list_width);
    let state = Rc::new(State { split: split.clone(), handle: handle.clone(), chosen: Cell::new(chosen), shown: Cell::new(chosen) });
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
                state.set(i32::from(LIST_WIDTH));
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
