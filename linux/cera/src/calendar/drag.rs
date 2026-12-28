//! Dragging in the grid (DESIGN.md, "Making and changing events"; `docs/design/drag-and-drop.md`, 5): across empty
//! time to make an event, an event to move it (across days and times, between the hours and the all-day row, to
//! another day in Month), its top or bottom edge to change its start or end, Ctrl held as it drops to copy it, onto a
//! calendar in the sidebar to move it there (copy it into another account), out of the window to give its `.ics`
//! (`drag_out`). Cera's own gesture on
//! the view's lasting holder, not a system drag: one `GtkGestureDrag`, which takes a press on an event that can be
//! changed or on empty ground and leaves the rest (a day's number, "3 more", an event that cannot be changed, whose
//! click opens its popover as before). A press that does not move is a click: on an event its popover, on empty time
//! the time chosen, twice there an hour's event (in Month or the all-day row an all-day one).
//!
//! While it moves, a ghost in the event's colour shows where it goes and its time ("14:15 to 15:15"); the hours scroll
//! near their edge; held a second at the grid's side, over ‹ › or over a day of the mini month, it springs to the next
//! period or that day, and goes on there. Escape cancels it. What each place means in time is the core's
//! (`cera_calendar::editing`): snapped to a quarter of an hour.

use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_calendar::editing;
use cera_calendar::recurrence::When as Times;
use cera_calendar::view::{View, event_of, start_of};
use cera_core::drag::{Modifier, Outcome};
use gtk::{gdk, glib, graphene};
use jiff::civil::Date;

use super::views::{AreaKind, EDGE, Hit, title_of, when_text};
use super::{CalendarWindow, Item, drag_out, edit, style};

/// The start of the widget name of a calendar's row in the sidebar, before its account and calendar ("user/calendar"),
/// for a drop on it to find.
pub const CALENDAR_ROW: &str = "cera-calendar:";

/// How long a drag held over a place that springs waits (GNOME has no setting; DESIGN.md's fixed second).
const SPRING: Duration = crate::drag::SPRING;
/// How near the grid's side a drag springs to the next period.
const SIDE: f64 = 16.0;

/// What a press began.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// An event, moved (or copied).
    Move,
    /// An event's bottom edge, its end changed.
    Resize,
    /// An event's top edge, its start changed.
    ResizeStart,
    /// Empty ground: a new event's time, or a click.
    Create,
}

/// Where a held drag springs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spring {
    Period(bool),
    Day(Date),
    /// A view's toggle in the header: Day, Week, Month or Year.
    View(View),
}

/// A drag going on.
pub struct Drag {
    kind: Kind,
    /// The press, in the holder's coordinates.
    from: (f64, f64),
    grabbed: Hit,
    item: Option<Item>,
    widget: Option<gtk::Widget>,
    /// Past the threshold: a drag, no longer a click.
    moving: bool,
    current: Option<Hit>,
    cancelled: bool,
    spring: Option<(Spring, glib::SourceId)>,
    /// The calendar row it is over, by account and calendar, and the row, lit; with why a drop there is refused.
    onto: Option<Onto>,
    /// The event's `.ics`, read once it moves, for a drag out of the window.
    ics: drag_out::Ics,
    /// The gesture, and how far it has moved, so a key pressed or let go while the pointer rests redraws the drop.
    gesture: gtk::GestureDrag,
    offset: (f64, f64),
}

/// A calendar row an event is held over.
struct Onto {
    user_id: String,
    calendar_id: String,
    row: gtk::Widget,
    refused: Option<String>,
    /// What the drop would do or why not, as the row's tooltip says it.
    words: String,
}

thread_local! {
    /// The last click on empty ground, for a double click: when, and where.
    static LAST_CLICK: std::cell::Cell<Option<(Instant, Hit)>> = const { std::cell::Cell::new(None) };
    /// The ghost shown.
    static GHOST: std::cell::RefCell<Option<gtk::Label>> = const { std::cell::RefCell::new(None) };
}

/// Puts the drag's gesture on the window's holder, and Escape to cancel it.
pub fn attach(window: &CalendarWindow) {
    let gesture = gtk::GestureDrag::builder().button(gdk::BUTTON_PRIMARY).propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let window = window.clone();
        gesture.connect_drag_begin(move |gesture, x, y| begin(&window, gesture, x, y));
    }
    {
        let window = window.clone();
        gesture.connect_drag_update(move |gesture, dx, dy| update(&window, gesture, dx, dy));
    }
    {
        let window = window.clone();
        gesture.connect_drag_end(move |gesture, dx, dy| end(&window, gesture, dx, dy));
    }
    {
        let window = window.clone();
        gesture.connect_cancel(move |_, _| finish(&window));
    }
    window.host().add_controller(gesture);

    // The pointer over an event's top or bottom edge shows it can be pulled.
    let motion = gtk::EventControllerMotion::new();
    {
        let window = window.clone();
        motion.connect_motion(move |_, x, y| {
            let edge = window.drag_state().borrow().is_none() && over_edge(&window, x, y);
            window.host().set_cursor_from_name(edge.then_some("ns-resize"));
        });
    }
    window.host().add_controller(motion);

    let escape = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let window = window.clone();
        escape.connect_key_released(move |_, key, _, _| {
            if matches!(key, gdk::Key::Control_L | gdk::Key::Control_R | gdk::Key::Shift_L | gdk::Key::Shift_R) {
                let window = window.clone();
                glib::idle_add_local_once(move || redraw(&window));
            }
        });
    }
    {
        let window = window.clone();
        escape.connect_key_pressed(move |_, key, _, _| {
            if matches!(key, gdk::Key::Control_L | gdk::Key::Control_R | gdk::Key::Shift_L | gdk::Key::Shift_R) {
                let window = window.clone();
                glib::idle_add_local_once(move || redraw(&window));
                return glib::Propagation::Proceed;
            }
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            let mut state = window.drag_state().borrow_mut();
            match state.as_mut() {
                Some(drag) if drag.moving && !drag.cancelled => {
                    drag.cancelled = true;
                    drop(state);
                    clear_ghost(&window);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    window.window().add_controller(escape);
    spring_for_other_windows(window);
    take_text(window);
}

/// Text from another app dropped on the grid (`docs/design/drag-and-drop.md`, 7): read as quick entry reads it. Where it
/// names a day or time, quick entry opens with it typed, showing what it reads as before anything is made; where it does
/// not, a new event at the drop's time is started with the text as its title, as a double click starts one. Nothing is
/// made until the person says so.
fn take_text(window: &CalendarWindow) {
    let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    target.connect_accept(|_, drop| {
        drop.drag().is_none()
            && !drop.formats().contains_type(gdk::FileList::static_type())
            && (drop.formats().contain_mime_type("text/plain;charset=utf-8") || drop.formats().contain_mime_type("text/plain"))
    });
    let this = window.clone();
    target.connect_drop(move |_, value, x, y| {
        let window = &this;
        let Ok(text) = value.get::<String>() else { return false };
        let Some(line) = text.lines().map(str::trim).find(|line| !line.is_empty()) else { return false };
        let host: gtk::Widget = window.host().clone().upcast();
        let hit = window.shown_view().as_ref().and_then(|view| view.hit(&host, x, y));
        let Some(when) = hit.and_then(|hit| super::with_mail::dropped_when(hit, &window.zone_of())) else { return false };
        match super::quick::read(window, line) {
            Some(made) if made.reading.reads_when => super::quick::open_with(window, line),
            _ => edit::new_event_titled(window, when, line),
        }
        window.announce(&format!("New event from the text: {line}"));
        true
    });
    window.host().add_controller(target);
}

/// Whether a drag from another window of Cera is on that the grid can take (contacts from the Contacts window), which
/// springs over the places the grid's own gesture springs over.
fn held_from_elsewhere() -> bool {
    crate::contacts::dragged().is_some()
}

/// Contacts dragged in from the Contacts window spring over ‹ ›, the view control and the mini month's days after a
/// second, as an event dragged in the grid does (`docs/design/drag-and-drop.md`, rule 4), so a contact can be carried to
/// another week before it is dropped.
fn spring_for_other_windows(window: &CalendarWindow) {
    let (previous, next) = window.arrows();
    for (button, forward) in [(previous, false), (next, true)] {
        let window = window.clone();
        crate::drag::spring_at(button, |_, _| held_from_elsewhere().then_some(()), move |()| window.go_to_date(window.period().step(forward)));
    }
    {
        let find = window.clone();
        let window = window.clone();
        let group: gtk::Widget = window.inner().toggle.clone().upcast();
        crate::drag::spring_at(
            &group.clone(),
            move |x, y| {
                let picked = group.pick(x, y, gtk::PickFlags::DEFAULT)?;
                find.view_at(&picked).filter(|view| held_from_elsewhere() && *view != find.view())
            },
            move |view| window.set_view(view),
        );
    }
    let sidebar = window.inner().sidebar.clone();
    for button in sidebar.day_buttons() {
        let window = window.clone();
        let widget = button.clone();
        let sidebar = sidebar.clone();
        crate::drag::spring_at(&button, |_, _| held_from_elsewhere().then_some(()), move |()| {
            if let Some(date) = sidebar.date_at(&widget) {
                window.go_to_date(date);
            }
        });
    }
}

/// Which edge of `widget`, an event of the hours, the point (the `host`'s) is on: its bottom, or its top where the event
/// is tall enough for both to be held.
fn edge_of(host: &gtk::Widget, widget: &gtk::Widget, x: f64, y: f64) -> Option<Kind> {
    let point = host.compute_point(widget, &graphene::Point::new(x as f32, y as f32))?;
    let (y, height) = (f64::from(point.y()), f64::from(widget.height()));
    if y >= height - EDGE {
        Some(Kind::Resize)
    } else if y <= EDGE && height >= 4.0 * EDGE {
        Some(Kind::ResizeStart)
    } else {
        None
    }
}

/// Whether the point (the holder's) is on the top or bottom edge of an event of the hours that can be changed.
fn over_edge(window: &CalendarWindow, x: f64, y: f64) -> bool {
    let view = window.shown_view();
    let Some(view) = view.as_ref() else { return false };
    let host: &gtk::Widget = window.host().upcast_ref();
    let Some(picked) = host.pick(x, y, gtk::PickFlags::DEFAULT) else { return false };
    let Some((key, widget)) = view.event_at(&picked) else { return false };
    if !matches!(view.hit(host, x, y), Some(Hit::Time(_))) || window.item(&key).is_none_or(|item| edit::editable(&item).is_err()) {
        return false;
    }
    edge_of(host, &widget, x, y).is_some()
}

fn begin(window: &CalendarWindow, gesture: &gtk::GestureDrag, x: f64, y: f64) {
    let started = {
        let view = window.shown_view();
        let Some(view) = view.as_ref() else {
            gesture.set_state(gtk::EventSequenceState::Denied);
            return;
        };
        let host: &gtk::Widget = window.host().upcast_ref();
        let picked = host.pick(x, y, gtk::PickFlags::DEFAULT);
        let hit = view.hit(host, x, y);
        match (picked.as_ref().and_then(|picked| view.event_at(picked)), hit) {
            (Some((key, widget)), Some(hit)) => match window.item(&key) {
                Some(item) if edit::editable(&item).is_ok() => {
                    let edge = if matches!(hit, Hit::Time(_)) { edge_of(host, &widget, x, y) } else { None };
                    Some(Drag {
                        kind: edge.unwrap_or(Kind::Move),
                        from: (x, y),
                        grabbed: hit,
                        item: Some(item),
                        widget: Some(widget),
                        moving: false,
                        current: None,
                        cancelled: false,
                        spring: None,
                        onto: None,
                        ics: Default::default(),
                        gesture: gesture.clone(),
                        offset: (0.0, 0.0),
                    })
                }
                // One that cannot be changed is left to its own click, which opens its popover.
                _ => None,
            },
            (None, Some(hit)) if picked.as_ref().is_some_and(|picked| view.is_ground(picked)) => Some(Drag {
                kind: Kind::Create,
                from: (x, y),
                grabbed: hit,
                item: None,
                widget: None,
                moving: false,
                current: None,
                cancelled: false,
                spring: None,
                onto: None,
                ics: Default::default(),
                gesture: gesture.clone(),
                offset: (0.0, 0.0),
            }),
            _ => None,
        }
    };
    match started {
        Some(drag) => {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            window.drag_state().replace(Some(drag));
        }
        None => {
            gesture.set_state(gtk::EventSequenceState::Denied);
        }
    }
}

fn update(window: &CalendarWindow, gesture: &gtk::GestureDrag, dx: f64, dy: f64) {
    let threshold = f64::from(gtk::Settings::default().map_or(8, |settings| settings.gtk_dnd_drag_threshold()));
    let (x, y, kind) = {
        let mut state = window.drag_state().borrow_mut();
        let Some(drag) = state.as_mut() else { return };
        if drag.cancelled {
            return;
        }
        if !drag.moving && dx.hypot(dy) < threshold {
            return;
        }
        drag.offset = (dx, dy);
        if !drag.moving {
            drag.moving = true;
            if let Some(widget) = &drag.widget {
                widget.add_css_class("cera-dragging");
            }
            if drag.kind == Kind::Move
                && let Some(item) = &drag.item
            {
                read_ics(window, item, &drag.ics);
            }
        }
        (drag.from.0 + dx, drag.from.1 + dy, drag.kind)
    };
    let host: gtk::Widget = window.host().clone().upcast();
    if kind == Kind::Move {
        if outside(window, &host, x, y) {
            out_of_window(window, gesture, (dx, dy));
            return;
        }
        if over_calendar(window, &host, x, y, crate::drag::modifier(gesture, None)) {
            springs(window, &host, x, y);
            return;
        }
    }
    let hit = window.shown_view().as_ref().and_then(|view| {
        if kind != Kind::Create || matches!(view.hit(&host, x, y), Some(Hit::Time(_))) {
            view.scroll_near_edge(&host, y);
        }
        view.hit(&host, x, y)
    });
    // A moved event held off the grid (over a button it springs, or the toolbar) lands nowhere: let go there it stays.
    if let Some(drag) = window.drag_state().borrow_mut().as_mut() {
        match hit {
            Some(hit) => drag.current = Some(hit),
            None if kind == Kind::Move => drag.current = None,
            None => {}
        }
    }
    show_drag(window, crate::drag::modifier(gesture, None) == Modifier::Copy);
    springs(window, &host, x, y);
}

/// A key pressed or let go while the pointer rests (Ctrl to copy, Shift to move): the drop drawn again with it, as
/// moving the pointer would.
fn redraw(window: &CalendarWindow) {
    let again = window.drag_state().borrow().as_ref().filter(|drag| drag.moving && !drag.cancelled).map(|drag| (drag.gesture.clone(), drag.offset));
    if let Some((gesture, (dx, dy))) = again {
        update(window, &gesture, dx, dy);
    }
}

/// The times the drag would give now, and the area they show in.
fn planned(window: &CalendarWindow) -> Option<(Times, AreaKind)> {
    let state = window.drag_state().borrow();
    let drag = state.as_ref()?;
    let current = drag.current?;
    let zone = window.zone_of();
    let day_of = |hit: &Hit| hit.date();
    let area = |hit: &Hit| match hit {
        Hit::Time(_) => AreaKind::Time,
        Hit::Day(kind, _) => *kind,
    };
    let times = match (drag.kind, drag.item.as_ref()) {
        (Kind::Create, _) => match (drag.grabbed, current) {
            (Hit::Time(from), Hit::Time(to)) => {
                let (start, end) = editing::swept(from, to);
                editing::timed(start, end, &zone).ok()?
            }
            (from, to) => {
                let (first, last) = editing::days_swept(day_of(&from), day_of(&to));
                Times::AllDay { first, last }
            }
        },
        (Kind::Resize, Some(item)) => {
            let Hit::Time(to) = current else { return None };
            editing::ending_at(&item.occurrence.occurrence.when, editing::resized(item.laid.start, to), &zone).ok()?
        }
        (Kind::ResizeStart, Some(item)) => {
            let Hit::Time(to) = current else { return None };
            editing::starting_only(&item.occurrence.occurrence.when, editing::resized_start(item.laid.end, to), &zone).ok()?
        }
        (Kind::Move, Some(item)) => moved(item, drag.grabbed, current, &zone)?,
        _ => return None,
    };
    let shown_in = match (&times, area(&current)) {
        (Times::AllDay { .. }, AreaKind::Time) => AreaKind::AllDay,
        (_, kind) => kind,
    };
    Some((times, shown_in))
}

/// Where an event grabbed at `grabbed` goes held at `at`: in the hours by the time between, keeping its length; onto
/// the all-day row a timed event becomes all day there, and an all-day one dropped in the hours an hour's event; in
/// Month and the all-day row by the days between.
fn moved(item: &Item, grabbed: Hit, at: Hit, zone: &jiff::tz::TimeZone) -> Option<Times> {
    let when = &item.occurrence.occurrence.when;
    let all_day = matches!(when, Times::AllDay { .. });
    let days = |from: Date, to: Date| i64::from((to - from).get_days());
    match (grabbed, at) {
        (Hit::Time(from), Hit::Time(to)) if !all_day => {
            let (start, _) = editing::moved(item.laid.start, item.laid.end, from, to);
            editing::starting_at(when, start, zone).ok()
        }
        (_, Hit::Time(to)) if all_day => {
            let start = editing::snap_down(to);
            editing::timed(start, start + editing::DEFAULT_LENGTH, zone).ok()
        }
        (Hit::Time(from), Hit::Time(to)) => editing::starting_at(when, editing::snap(item.laid.start + to - from), zone).ok(),
        (_, Hit::Day(AreaKind::AllDay, day)) if !all_day && !item.laid.all_part_day => Some(Times::AllDay { first: day, last: day }),
        (from, Hit::Day(_, day)) => editing::by_days(when, days(from.date(), day), zone).ok(),
        (Hit::Day(_, from), Hit::Time(to)) => editing::by_days(when, days(from, editing::civil(to).date()), zone).ok(),
    }
}

/// Shows the ghost where the drag would put the event, with its time, and Ctrl's copy.
fn show_drag(window: &CalendarWindow, copy: bool) {
    forget_landing();
    let Some((times, area)) = planned(window) else {
        clear_ghost(window);
        return;
    };
    let (title, colour) = {
        let state = window.drag_state().borrow();
        let item = state.as_ref().and_then(|drag| drag.item.clone());
        match item {
            Some(item) => (title_of(&item), item.calendar.color.clone()),
            None => ("New Event".to_owned(), new_colour(window)),
        }
    };
    let zone = window.zone_of();
    let laid = event_of(&times, &zone);
    let mut words = format!("{title}\n{}", when_text(&times, &zone));
    if copy {
        words = format!("{words}\nCopy");
    }
    place_ghost(window, area, laid.start, laid.end.max(laid.start + if area == AreaKind::Time { editing::SNAP } else { 0 }), &words, &colour);
}

/// The colour of the calendar a new event goes to, for its ghost.
fn new_colour(window: &CalendarWindow) -> String {
    window
        .accounts()
        .into_iter()
        .flat_map(|calendars| {
            let user = calendars.account.user_id.clone();
            calendars.calendars.into_iter().filter(move |calendar| calendar.writable).map(move |calendar| (user.clone(), calendar))
        })
        .find(|(user, calendar)| window.is_shown(user, calendar))
        .map_or_else(|| "#273EB2".to_owned(), |(_, calendar)| calendar.color)
}

/// Shows `item`'s event at `when` without a drag: the keys' move, waiting to go.
pub fn show_ghost(window: &CalendarWindow, item: &Item, when: &Times) {
    forget_landing();
    let zone = window.zone_of();
    let laid = event_of(when, &zone);
    let area = if laid.all_day || laid.all_part_day { if window.period().view == cera_calendar::view::View::Month { AreaKind::Month } else { AreaKind::AllDay } } else if window.period().view == cera_calendar::view::View::Month { AreaKind::Month } else { AreaKind::Time };
    let words = format!("{}\n{}", title_of(item), when_text(when, &zone));
    place_ghost(window, area, laid.start, laid.end.max(laid.start + editing::SNAP), &words, &item.calendar.color);
}

fn place_ghost(window: &CalendarWindow, area: AreaKind, start: i64, end: i64, words: &str, colour: &str) {
    let label = GHOST.with(|ghost| ghost.borrow_mut().get_or_insert_with(|| ghost_label(window)).clone());
    if label.parent().is_none() {
        window.ghost_layer().put(&label, 0.0, 0.0);
    }
    if !place_label(window, &label, area, start, end, words, colour) {
        clear_ghost(window);
    }
}

/// A label with the ghost's look, in the ghost layer: the drag's ghost, and a new event's placeholder.
pub fn ghost_label(window: &CalendarWindow) -> gtk::Label {
    let label = gtk::Label::builder().xalign(0.0).yalign(0.0).wrap(true).css_classes(["cera-event", "cera-ghost"]).build();
    label.set_overflow(gtk::Overflow::Hidden);
    window.ghost_layer().put(&label, 0.0, 0.0);
    label
}

/// Puts `label` (made by [`ghost_label`]) over `start` to `end` of `area`, saying `words` in `colour`'s calendar's
/// colour; hidden, and false, where the view does not show those times.
pub fn place_label(window: &CalendarWindow, label: &gtk::Label, area: AreaKind, start: i64, end: i64, words: &str, colour: &str) -> bool {
    let host: gtk::Widget = window.host().clone().upcast();
    let rect = window.shown_view().as_ref().and_then(|view| view.rect(&host, area, start, end));
    let Some(rect) = rect else {
        label.set_visible(false);
        return false;
    };
    for class in label.css_classes() {
        if class.starts_with("cera-cal-") {
            label.remove_css_class(&class);
        }
    }
    label.add_css_class(&style::class(colour));
    label.set_label(words);
    label.set_size_request(rect.width() as i32, rect.height() as i32);
    window.ghost_layer().move_(label, f64::from(rect.x()), f64::from(rect.y()));
    label.set_visible(true);
    true
}

/// Where `when` shows in the view: its area, and its times (the views' minutes, never shorter than a quarter of an hour
/// in the hours).
pub fn area_of(window: &CalendarWindow, when: &Times) -> (AreaKind, i64, i64) {
    let laid = event_of(when, &window.zone_of());
    let month = window.period().view == cera_calendar::view::View::Month;
    let area = if month {
        AreaKind::Month
    } else if laid.all_day || laid.all_part_day {
        AreaKind::AllDay
    } else {
        AreaKind::Time
    };
    (area, laid.start, laid.end.max(laid.start + if area == AreaKind::Time { editing::SNAP } else { 0 }))
}

/// Shows a new event's ghost over `when` and holds it until the event shows there ([`landed`]): a placeholder just
/// named, made at Proton, which stays in the grid until the store has it.
pub fn show_made(window: &CalendarWindow, when: &Times, title: &str, colour: &str) {
    forget_landing();
    let (area, start, end) = area_of(window, when);
    place_ghost(window, area, start, end, &format!("{title}\n{}", when_text(when, &window.zone_of())), colour);
    hold_ghost(window, None, when);
}

/// A change dropped or nudged and on its way: its ghost stays where the event goes until a drawing shows it there, so
/// the event never vanishes or jumps back between the drop and the change's read.
struct Landing {
    period: cera_calendar::view::Period,
    /// The event moved or resized; none for one made (a new event, a copy), which any event at the times shows.
    event_id: Option<String>,
    start: i64,
    end: i64,
    number: u64,
}

thread_local! {
    static LANDING: std::cell::RefCell<Option<Landing>> = const { std::cell::RefCell::new(None) };
    static LANDINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How long a ghost waits at most for its change to show.
const LANDING_WAIT: Duration = Duration::from_secs(3);

/// Holds the ghost until the event shows at `when` ([`landed`]), the change will not show ([`release_ghost`]), or
/// [`LANDING_WAIT`] has passed.
pub fn hold_ghost(window: &CalendarWindow, event_id: Option<String>, when: &Times) {
    let laid = event_of(when, &window.zone_of());
    let number = LANDINGS.with(|count| {
        count.set(count.get() + 1);
        count.get()
    });
    LANDING.with(|landing| landing.replace(Some(Landing { period: window.period(), event_id, start: laid.start, end: laid.end, number })));
    let window = window.clone();
    glib::timeout_add_local_once(LANDING_WAIT, move || {
        if LANDING.with(|landing| landing.borrow().as_ref().is_some_and(|landing| landing.number == number)) {
            release_ghost(&window);
        }
    });
}

/// The change will not show (refused, cancelled, not possible): its ghost goes.
pub fn release_ghost(window: &CalendarWindow) {
    if LANDING.with(|landing| landing.borrow_mut().take()).is_some() {
        clear_ghost(window);
    }
}

/// After a drawing: the ghost held for a change goes once `items` show the event at its new times, or another period
/// is drawn.
pub fn landed(window: &CalendarWindow, period: &cera_calendar::view::Period, items: &[Item]) {
    let shown = LANDING.with(|landing| {
        landing.borrow().as_ref().is_some_and(|landing| {
            landing.period != *period
                || items.iter().any(|item| {
                    item.laid.start == landing.start && item.laid.end == landing.end && landing.event_id.as_ref().is_none_or(|id| *id == item.occurrence.event_id)
                })
        })
    });
    if shown {
        release_ghost(window);
    }
}

/// A new drag or nudge shows its own ghost: one held for an earlier change is the new one's now.
fn forget_landing() {
    LANDING.with(|landing| landing.replace(None));
}

/// Takes the ghost away.
pub fn clear_ghost(window: &CalendarWindow) {
    GHOST.with(|ghost| {
        if let Some(label) = ghost.borrow_mut().take()
            && label.parent().is_some()
        {
            window.ghost_layer().remove(&label);
        }
    });
}

/// Springs, after a second held there: at the grid's side to the next or previous period, over ‹ › likewise, over a
/// day of the mini month to that day.
fn springs(window: &CalendarWindow, host: &gtk::Widget, x: f64, y: f64) {
    let target = spring_at(window, host, x, y);
    let mut state = window.drag_state().borrow_mut();
    let Some(drag) = state.as_mut() else { return };
    if drag.spring.as_ref().map(|(spring, _)| *spring) == target {
        return;
    }
    if let Some((_, timer)) = drag.spring.take() {
        timer.remove();
    }
    let Some(target) = target else { return };
    let this = window.clone();
    let timer = glib::timeout_add_local_once(SPRING, move || {
        if let Some(drag) = this.drag_state().borrow_mut().as_mut() {
            drag.spring = None;
        }
        match target {
            Spring::Period(forward) => this.go_to_date(this.period().step(forward)),
            Spring::Day(date) => this.go_to_date(date),
            Spring::View(view) => this.set_view(view),
        }
    });
    drag.spring = Some((target, timer));
}

fn spring_at(window: &CalendarWindow, host: &gtk::Widget, x: f64, y: f64) -> Option<Spring> {
    // The grid's own side, not what lies beyond it: held over the sidebar (a calendar's row) the grid stays where it is.
    let along = y >= 0.0 && y <= f64::from(host.height());
    if (0.0..SIDE).contains(&x) && along {
        return Some(Spring::Period(false));
    }
    if x > f64::from(host.width()) - SIDE && x <= f64::from(host.width()) && along {
        return Some(Spring::Period(true));
    }
    let root: gtk::Widget = window.window().clone().upcast();
    let point = host.compute_point(&root, &graphene::Point::new(x as f32, y as f32))?;
    let picked = root.pick(f64::from(point.x()), f64::from(point.y()), gtk::PickFlags::DEFAULT)?;
    let (previous, next) = window.arrows();
    if picked == *previous.upcast_ref::<gtk::Widget>() || picked.is_ancestor(previous) {
        return Some(Spring::Period(false));
    }
    if picked == *next.upcast_ref::<gtk::Widget>() || picked.is_ancestor(next) {
        return Some(Spring::Period(true));
    }
    if let Some(view) = window.view_at(&picked) {
        return (view != window.view()).then_some(Spring::View(view));
    }
    window.sidebar_date_at(&picked).map(Spring::Day)
}

/// The view whose toggle in `group` `widget` is or is inside. The group draws each toggle as a button of its own among
/// separators, in order, so the button `widget` is in, counted among the group's buttons, names the toggle under the
/// pointer.
fn view_of(group: &adw::ToggleGroup, widget: &gtk::Widget) -> Option<View> {
    let group_widget: &gtk::Widget = group.upcast_ref();
    let mut at = Some(widget.clone());
    let button = loop {
        let current = at?;
        if current.parent().as_ref() == Some(group_widget) {
            break current;
        }
        at = current.parent();
    };
    let mut buttons = Vec::new();
    let mut child = group_widget.first_child();
    while let Some(each) = child {
        child = each.next_sibling();
        if each.is::<gtk::ToggleButton>() {
            buttons.push(each);
        }
    }
    let index = buttons.iter().position(|each| *each == button)?;
    match group.toggle(u32::try_from(index).ok()?)?.name().as_str() {
        "day" => Some(View::Day),
        "week" => Some(View::Week),
        "month" => Some(View::Month),
        "year" => Some(View::Year),
        _ => None,
    }
}

impl CalendarWindow {
    /// The view whose toggle in the header `widget` is or is inside, for a drag springing there.
    pub(super) fn view_at(&self, widget: &gtk::Widget) -> Option<View> {
        view_of(&self.inner().toggle, widget)
    }

    /// Says `words` to a screen reader, as a toast says them on the screen.
    pub fn announce(&self, words: &str) {
        crate::drag::announce(self.window(), words);
    }
}

fn end(window: &CalendarWindow, gesture: &gtk::GestureDrag, _dx: f64, _dy: f64) {
    let modifier = crate::drag::modifier(gesture, None);
    let copy = modifier == Modifier::Copy;
    let planned_now = planned(window);
    let Some(mut drag) = window.drag_state().borrow_mut().take() else { return };
    if let Some((_, timer)) = drag.spring.take() {
        timer.remove();
    }
    if let Some(widget) = &drag.widget {
        widget.remove_css_class("cera-dragging");
    }
    if let Some(onto) = drag.onto.take() {
        unlight(&onto);
        clear_ghost(window);
        if !drag.cancelled
            && let Some(item) = &drag.item
        {
            match onto.refused {
                Some(why) => window.toast(&why),
                None => edit::onto_calendar(window, item, &onto.user_id, &onto.calendar_id, modifier),
            }
        }
        return;
    }
    if drag.cancelled || !drag.moving {
        clear_ghost(window);
        if !drag.cancelled {
            clicked(window, &drag);
        }
        return;
    }
    let Some((times, _)) = planned_now else {
        clear_ghost(window);
        return;
    };
    // The ghost stays where the event goes until the change shows it there (`hold_ghost`).
    match (drag.kind, drag.item) {
        // A new event is a placeholder of its own on this computer (`placeholder`), its popover waiting for a title.
        (Kind::Create, _) => {
            clear_ghost(window);
            edit::new_event(window, times);
        }
        (Kind::Move, Some(item)) if times != item.occurrence.occurrence.when || copy => {
            hold_ghost(window, (!copy).then(|| item.occurrence.event_id.clone()), &times);
            // Said to a screen reader as the drop lands, as the toast says it on the screen.
            let at = when_text(&times, &window.zone_of()).replace('\n', ", ");
            window.announce(&format!("{} {} to {at}", title_of(&item), if copy { "copied" } else { "moved" }));
            edit::retime(window, &item, times, copy);
        }
        (Kind::Resize, Some(item)) if times != item.occurrence.occurrence.when => {
            hold_ghost(window, Some(item.occurrence.event_id.clone()), &times);
            let said = format!("Changed the end of “{}”", title_of(&item));
            window.announce(&said);
            edit::change(window, &item, "Resize", said, false, move |fields| fields.when = times.into());
        }
        (Kind::ResizeStart, Some(item)) if times != item.occurrence.occurrence.when => {
            hold_ghost(window, Some(item.occurrence.event_id.clone()), &times);
            let said = format!("Changed the start of “{}”", title_of(&item));
            window.announce(&said);
            edit::change(window, &item, "Resize", said, false, move |fields| fields.when = times.into());
        }
        _ => clear_ghost(window),
    }
}

/// A press that did not move: on an event its popover; on empty time the time chosen there (an hour, in Month or the
/// all-day row the day) and the grid focused, twice in a row an event made there.
fn clicked(window: &CalendarWindow, drag: &Drag) {
    if let (Some(item), Some(widget)) = (&drag.item, &drag.widget) {
        widget.grab_focus();
        window.open_item(item, widget);
        return;
    }
    let hit = drag.grabbed;
    let double = gtk::Settings::default().map_or(400, |settings| settings.gtk_double_click_time());
    let twice = LAST_CLICK.with(|last| {
        let before = last.replace(Some((Instant::now(), hit)));
        before.is_some_and(|(at, was)| at.elapsed() < Duration::from_millis(u64::try_from(double).unwrap_or(400)) && same_place(was, hit))
    });
    let zone = window.zone_of();
    let slot = match hit {
        Hit::Time(at) => editing::hour_at(at),
        Hit::Day(_, day) => (start_of(day), start_of(day)),
    };
    window.set_slot(Some(slot));
    window.select(None);
    if let Some(view) = window.shown_view().as_ref() {
        view.focus_grid();
    }
    if twice {
        LAST_CLICK.with(|last| last.set(None));
        let when = match hit {
            Hit::Time(_) => editing::timed(slot.0, slot.1, &zone).ok(),
            Hit::Day(_, day) => Some(Times::AllDay { first: day, last: day }),
        };
        if let Some(when) = when {
            edit::new_event(window, when);
        }
    }
}

/// Two clicks in the same place: the same quarter of an hour, or the same day.
fn same_place(first: Hit, second: Hit) -> bool {
    match (first, second) {
        (Hit::Time(first), Hit::Time(second)) => editing::snap_down(first) == editing::snap_down(second),
        (Hit::Day(_, first), Hit::Day(_, second)) => first == second,
        _ => false,
    }
}

/// The drag is over or cancelled: nothing it showed stays.
fn finish(window: &CalendarWindow) {
    if let Some(drag) = window.drag_state().borrow_mut().take() {
        if let Some((_, timer)) = drag.spring {
            timer.remove();
        }
        if let Some(onto) = &drag.onto {
            unlight(onto);
        }
        if let Some(widget) = &drag.widget {
            widget.remove_css_class("cera-dragging");
        }
    }
    clear_ghost(window);
}

/// Reads `item`'s event as an `.ics` into `ics`, from the store, for a drag out of the window to give.
fn read_ics(window: &CalendarWindow, item: &Item, ics: &drag_out::Ics) {
    let Some(open) = edit::account(window, &item.user_id) else { return };
    let (target, ics) = (edit::target(item), std::rc::Rc::clone(ics));
    crate::tasks::run(async move { open.event_ics(&target).await }, move |read| {
        if let Ok(text) = read {
            ics.replace(Some(text));
        }
    });
}

/// Whether the point (the holder's) is outside the window.
fn outside(window: &CalendarWindow, host: &gtk::Widget, x: f64, y: f64) -> bool {
    let root: gtk::Widget = window.window().clone().upcast();
    host.compute_point(&root, &graphene::Point::new(x as f32, y as f32))
        .is_some_and(|point| !root.contains(f64::from(point.x()), f64::from(point.y())))
}

/// The event held over a calendar's row in the sidebar: the row lit (or marked refused), the words of what the drop does or
/// why not (the core's) in its tooltip and for a screen reader, true; false where the point is over no calendar.
fn over_calendar(window: &CalendarWindow, host: &gtk::Widget, x: f64, y: f64, modifier: Modifier) -> bool {
    let at = calendar_at(window, host, x, y);
    let mut state = window.drag_state().borrow_mut();
    let Some(drag) = state.as_mut() else { return false };
    let same = match (&drag.onto, &at) {
        (Some(onto), Some((row, user_id, calendar_id))) => onto.row == *row && onto.user_id == *user_id && onto.calendar_id == *calendar_id,
        (None, None) => true,
        _ => false,
    };
    let Some(item) = drag.item.clone() else { return false };
    if !same && let Some(onto) = drag.onto.take() {
        unlight(&onto);
    }
    let (row, user_id, calendar_id) = match (&drag.onto, at) {
        (Some(onto), _) if same => (onto.row.clone(), onto.user_id.clone(), onto.calendar_id.clone()),
        (_, Some(found)) => found,
        _ => return false,
    };
    drop(state);
    // The modifier may change while the pointer rests on the row (Ctrl to copy, Shift refused across accounts).
    let outcome = edit::onto_outcome(window, &item, &user_id, &calendar_id, modifier);
    let (words, refused) = match outcome {
        Outcome::Do(_, words) => (words, None),
        Outcome::Refused(why) => (why.clone(), Some(why)),
    };
    let mut state = window.drag_state().borrow_mut();
    let Some(drag) = state.as_mut() else { return false };
    let changed = drag.onto.as_ref().is_none_or(|onto| onto.words != words);
    row.remove_css_class("cera-drop-target");
    row.remove_css_class("cera-drop-refused");
    row.add_css_class(if refused.is_some() { "cera-drop-refused" } else { "cera-drop-target" });
    drag.onto = Some(Onto { user_id, calendar_id, row: row.clone(), refused, words: words.clone() });
    drop(state);
    clear_ghost(window);
    if changed {
        row.set_tooltip_text(Some(&words));
        row.trigger_tooltip_query();
        window.announce(&words);
    }
    true
}

/// The calendar row under the point (the holder's), with its account and calendar.
fn calendar_at(window: &CalendarWindow, host: &gtk::Widget, x: f64, y: f64) -> Option<(gtk::Widget, String, String)> {
    let root: gtk::Widget = window.window().clone().upcast();
    let point = host.compute_point(&root, &graphene::Point::new(x as f32, y as f32))?;
    let mut picked = root.pick(f64::from(point.x()), f64::from(point.y()), gtk::PickFlags::DEFAULT);
    while let Some(widget) = picked {
        if let Some(key) = widget.widget_name().strip_prefix(CALENDAR_ROW)
            && let Some((user_id, calendar_id)) = key.split_once('/')
        {
            return Some((widget.clone(), user_id.to_owned(), calendar_id.to_owned()));
        }
        picked = widget.parent();
    }
    None
}

/// The row's light taken away, and its own tooltip back.
fn unlight(onto: &Onto) {
    onto.row.remove_css_class("cera-drop-target");
    onto.row.remove_css_class("cera-drop-refused");
    onto.row.set_tooltip_text(Some(super::sidebar::ROW_TOOLTIP));
}

/// The event dragged past the window's edge: Cera's own drag ends and a system one carries it on, giving its `.ics`
/// and its words to where it is dropped (`drag_out`).
fn out_of_window(window: &CalendarWindow, gesture: &gtk::GestureDrag, offset: (f64, f64)) {
    let Some(mut drag) = window.drag_state().borrow_mut().take() else { return };
    if let Some((_, timer)) = drag.spring.take() {
        timer.remove();
    }
    if let Some(onto) = drag.onto.take() {
        unlight(&onto);
    }
    if let Some(widget) = &drag.widget {
        widget.remove_css_class("cera-dragging");
    }
    clear_ghost(window);
    let (Some(item), Some(device)) = (drag.item, gesture.device()) else { return };
    let zone = window.zone_of();
    let when = when_text(&item.occurrence.occurrence.when, &zone).replace('\n', ", ");
    let words = cera_calendar::quick::drag_text(
        &title_of(&item),
        &item.occurrence.occurrence.when,
        item.occurrence.location.as_deref(),
        &zone,
        &super::views::clock,
    );
    let icon = gtk::Label::builder()
        .label(format!("{}\n{when}", title_of(&item)))
        .xalign(0.0)
        .css_classes(["cera-event", "cera-ghost", style::class(&item.calendar.color).as_str()])
        .build();
    let title = title_of(&item);
    // Cera's own type goes with it, so a composer of Cera's takes the event as its details and its `.ics`; anything else
    // gets the file and the text.
    crate::drag::hold(crate::drag::What::Event(crate::drag::Event { title: title.clone(), words: words.clone(), ics: std::rc::Rc::clone(&drag.ics) }));
    let content = crate::drag::provider(Some(drag_out::EventContent::new(drag.ics, words, &title).upcast()));
    let began = drag_out::begin(window.window(), &device, &content, offset, icon.upcast_ref());
    gesture.reset();
    if !began {
        crate::drag::release();
        window.toast("The event could not be dragged out");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every part of the view control belongs to the toggle it is drawn in, so a drag over a label or an icon springs to
    /// that view, and the four views are all found.
    #[test]
    fn a_drag_over_the_view_control_finds_its_view() {
        crate::gtk_test::run("calendar_view_control_finds_its_view", || {
            let group = adw::ToggleGroup::new();
            for (name, label) in [("day", "Day"), ("week", "Week"), ("month", "Month"), ("year", "Year")] {
                group.add(adw::Toggle::builder().name(name).label(label).build());
            }
            let window = gtk::Window::new();
            window.set_child(Some(&group));
            fn leaves(widget: &gtk::Widget, found: &mut Vec<gtk::Widget>) {
                let mut child = widget.first_child();
                if child.is_none() {
                    found.push(widget.clone());
                }
                while let Some(each) = child {
                    leaves(&each, found);
                    child = each.next_sibling();
                }
            }
            let mut found = Vec::new();
            leaves(group.upcast_ref(), &mut found);
            // The separators between the buttons are no view's.
            found.retain(|leaf| !leaf.is::<gtk::Separator>());
            assert_eq!(found.len(), 4);
            let views: Vec<Option<View>> = found.iter().map(|leaf| view_of(&group, leaf)).collect();
            assert!(views.iter().all(Option::is_some), "a part of the control found no view: {views:?}");
            for view in [View::Day, View::Week, View::Month, View::Year] {
                assert!(views.contains(&Some(view)), "{view:?} is under no part of the control: {views:?}");
            }
            let outside = gtk::Label::new(None);
            assert_eq!(view_of(&group, outside.upcast_ref()), None);
        });
    }
}
