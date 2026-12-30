//! The event's card following its event on the grid (DESIGN.md, "Changes show at once"). The grid is drawn again while
//! a card is open, as the card's changes and Proton's answers come back, so a change made in the card moves its tile at
//! once. The card therefore hangs off a small anchor in the ghost layer, over the event's tile, and the anchor goes to
//! the tile showing the event after each drawing and scroll. A bottom sheet and the event's pane follow it too, with no
//! popover to move: the tile stays outlined as the one they show. A change the card holds (the time of an event that
//! repeats or has invitees, asked about as the card closes) shows on the grid where it puts the event, dashed, as held,
//! until the card closes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::recurrence::When;
use gtk::glib;

use super::views::when_text;
use super::{CalendarWindow, Item, drag};

/// How many frames the anchor waits at most for a tile drawn anew to be laid out.
const LAYOUT_FRAMES: u32 = 10;

/// A card following its event.
struct Following {
    /// The event, the same for each of its occurrences.
    event_key: String,
    /// Where the tile followed starts (the views' minutes), to tell an occurrence of a series from the others.
    start: Cell<i64>,
    anchor: gtk::Box,
    /// The tile showing the event now, outlined as the one the card is for.
    tile: RefCell<Option<gtk::Widget>>,
    /// The time the card holds, the event's title and its calendar's colour; and the tile showing it on the grid.
    held: RefCell<Option<(When, String, String)>>,
    ghost: RefCell<Option<gtk::Label>>,
    scroll: RefCell<Option<(gtk::Adjustment, glib::SignalHandlerId)>>,
    popover: glib::WeakRef<gtk::Popover>,
    /// A card (a popover or a sheet) rather than the pane: the grid leaves the focus in it.
    card: bool,
}

thread_local! {
    static FOLLOWING: RefCell<Option<Rc<Following>>> = const { RefCell::new(None) };
}

/// An anchor over `at`, the tile of `item` the card opens on, which the card hangs off and which follows the event from
/// now until [`stop`]; `popover` is the card, presented again where the anchor goes (none for a sheet or the pane);
/// `card`: a popover or a sheet, not the pane.
pub fn start(window: &CalendarWindow, item: &Item, at: &gtk::Widget, popover: Option<&gtk::Popover>, card: bool) -> gtk::Widget {
    stop(window);
    let anchor = gtk::Box::builder().can_target(false).build();
    window.ghost_layer().put(&anchor, 0.0, 0.0);
    if let Some(bounds) = at.compute_bounds(window.ghost_layer()) {
        anchor.set_size_request(bounds.width() as i32, bounds.height() as i32);
        window.ghost_layer().move_(&anchor, f64::from(bounds.x()), f64::from(bounds.y()));
    }
    at.add_css_class("carded");
    let following = Rc::new(Following {
        event_key: item.event_key(),
        start: Cell::new(item.laid.start),
        anchor: anchor.clone(),
        tile: RefCell::new(Some(at.clone())),
        held: RefCell::default(),
        ghost: RefCell::default(),
        scroll: RefCell::default(),
        popover: popover.map_or_else(glib::WeakRef::new, ObjectExt::downgrade),
        card,
    });
    FOLLOWING.with(|kept| kept.replace(Some(Rc::clone(&following))));
    watch_scroll(window, &following);
    anchor.upcast()
}

/// The card closed: the anchor, the held time's tile and the outline go. Gives the tile showing the event now, for
/// the focus to go back to.
pub fn stop(window: &CalendarWindow) -> Option<gtk::Widget> {
    let following = FOLLOWING.with(|kept| kept.borrow_mut().take())?;
    if let Some((adjustment, handler)) = following.scroll.borrow_mut().take() {
        adjustment.disconnect(handler);
    }
    if let Some(ghost) = following.ghost.borrow_mut().take()
        && ghost.parent().is_some()
    {
        window.ghost_layer().remove(&ghost);
    }
    let tile = following.tile.borrow_mut().take();
    if let Some(tile) = &tile {
        tile.remove_css_class("carded");
    }
    // The card goes from the anchor once it has closed, then the anchor.
    let (window, anchor, popover) = (window.clone(), following.anchor.clone(), following.popover.clone());
    glib::idle_add_local_once(move || {
        if let Some(popover) = popover.upgrade()
            && popover.parent().is_some()
        {
            popover.unparent();
        }
        if anchor.parent().is_some() {
            window.ghost_layer().remove(&anchor);
        }
    });
    tile
}

/// Whether a card follows its event now: the grid is drawn while it is open, but leaves the focus in it.
pub fn card_open() -> bool {
    FOLLOWING.with(|kept| kept.borrow().as_ref().is_some_and(|following| following.card))
}

/// After a drawing: the anchor to the tile showing the event (the occurrence nearest the one followed), the held time's
/// tile where it goes.
pub fn follow(window: &CalendarWindow) {
    let Some(following) = FOLLOWING.with(|kept| kept.borrow().clone()) else { return };
    place(window, &following);
    watch_scroll(window, &following);
}

/// The card holds `when` for its event titled `title` in `colour`'s calendar (none once nothing is held): shown on the
/// grid where it puts the event, dashed, until the card closes or lets it go.
pub fn hold(window: &CalendarWindow, held: Option<(When, String, String)>) {
    let Some(following) = FOLLOWING.with(|kept| kept.borrow().clone()) else { return };
    following.held.replace(held);
    place_held(window, &following);
}

fn place(window: &CalendarWindow, following: &Rc<Following>) {
    let items = window.items_snapshot();
    let nearest = items
        .iter()
        .filter(|item| item.event_key() == following.event_key)
        .min_by_key(|item| (item.laid.start - following.start.get()).abs());
    if let Some(item) = nearest
        && let Some(tile) = window.inner_button(&item.key())
    {
        following.start.set(item.laid.start);
        window.select(Some(item.key()));
        if let Some(before) = following.tile.replace(Some(tile.clone()))
            && before != tile
        {
            before.remove_css_class("carded");
        }
        tile.add_css_class("carded");
        anchor_on(window, following, &tile);
    }
    place_held(window, following);
}

/// Moves the anchor over `tile` once it is laid out (a tile drawn anew has no place until its first frame), and the
/// card with it.
fn anchor_on(window: &CalendarWindow, following: &Rc<Following>, tile: &gtk::Widget) {
    let (window, following, frames) = (window.clone(), Rc::clone(following), Cell::new(0));
    tile.add_tick_callback(move |tile, _| {
        frames.set(frames.get() + 1);
        let bounds = tile.is_mapped().then(|| tile.compute_bounds(window.ghost_layer())).flatten().filter(|bounds| bounds.width() > 0.0);
        let Some(bounds) = bounds else {
            return if frames.get() < LAYOUT_FRAMES { glib::ControlFlow::Continue } else { glib::ControlFlow::Break };
        };
        let anchor = &following.anchor;
        // Where the tile has not moved, nothing moves: the card stays still under the pointer.
        let moved = anchor.compute_bounds(window.ghost_layer()).is_none_or(|now| now != bounds);
        if anchor.parent().is_some() && moved {
            anchor.set_size_request(bounds.width() as i32, bounds.height() as i32);
            window.ghost_layer().move_(anchor, f64::from(bounds.x()), f64::from(bounds.y()));
            if let Some(popover) = following.popover.upgrade()
                && popover.is_visible()
            {
                popover.present();
            }
        }
        glib::ControlFlow::Break
    });
}

/// The held time's tile, in the ghost layer: where the change the card holds puts the event, "Not sent yet".
fn place_held(window: &CalendarWindow, following: &Following) {
    let held = following.held.borrow().clone();
    let Some((when, title, colour)) = held else {
        if let Some(ghost) = following.ghost.borrow_mut().take()
            && ghost.parent().is_some()
        {
            window.ghost_layer().remove(&ghost);
        }
        return;
    };
    let ghost = following.ghost.borrow_mut().get_or_insert_with(|| {
        let label = gtk::Label::builder().xalign(0.0).yalign(0.0).wrap(true).css_classes(["cera-event", "cera-ghost", "held"]).build();
        label.set_overflow(gtk::Overflow::Hidden);
        window.ghost_layer().put(&label, 0.0, 0.0);
        label
    }).clone();
    let (area, start, end) = drag::area_of(window, &when);
    let words = format!("{title}\nNot sent yet · {}", when_text(&when, &window.zone_of()));
    drag::place_label(window, &ghost, area, start, end, &words, &colour);
}

/// Follows the grid's scroll, which moves the tiles under the anchor.
fn watch_scroll(window: &CalendarWindow, following: &Rc<Following>) {
    let adjustment = window.shown_view().as_ref().and_then(|view| view.scroll.clone());
    let same = match (&*following.scroll.borrow(), &adjustment) {
        (Some((kept, _)), Some(now)) => kept == now,
        (None, None) => true,
        _ => false,
    };
    if same {
        return;
    }
    if let Some((kept, handler)) = following.scroll.borrow_mut().take() {
        kept.disconnect(handler);
    }
    if let Some(adjustment) = adjustment {
        let (window, weak) = (window.clone(), Rc::downgrade(following));
        let handler = adjustment.connect_value_changed(move |_| {
            if let Some(following) = weak.upgrade() {
                place(&window, &following);
            }
        });
        following.scroll.replace(Some((adjustment, handler)));
    }
}
