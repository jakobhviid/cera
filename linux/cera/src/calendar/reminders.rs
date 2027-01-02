//! This computer's reminders in the Calendar window (DESIGN.md, "Reminders"; D-0082): Evolution Data Server's task
//! lists (`cera_linux::eds_tasks`) under the core's rules (`cera_core::reminders`, `cera_calendar::reminders`), which
//! decide which show, their order, their words, what the ring, a drop and each field do, and what Undo takes back.
//! Here is only GNOME's drawing of them: the sidebar's row, the pill with its ring among the events, its popover, its
//! drag, New Reminder, and the toasts.
//!
//! Nothing here asks Proton anything: the core's reminders hold no account.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use adw::prelude::*;
use cera_calendar::layout::{self, Minutes};
use cera_calendar::reminders::{self as rules, Due, Priority, Repeat};
use cera_core::reminders::{Edit, New, Pane, Reminders, Said, Shown};
use cera_linux::eds_tasks::EdsTasks;
use gtk::glib;
use jiff::Zoned;
use jiff::civil::Date;

use super::views::{AreaKind, Hit, clock};
use super::{CalendarWindow, drag, edit, fields, style, when};
use crate::tasks;

/// The core's reminders over EDS, whether they show kept in Cera's settings (this process keeps the file).
pub fn core() -> &'static Arc<Reminders> {
    static CORE: OnceLock<Arc<Reminders>> = OnceLock::new();
    CORE.get_or_init(|| {
        let reminders = Reminders::new(Arc::new(EdsTasks::new()), None);
        reminders.hold(crate::settings::get().show_reminders);
        reminders
    })
}

thread_local! {
    /// The reminders the period shown holds, as last read.
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
    /// The days last read, so a read that comes back after the period moved on is dropped.
    static ASKED: Cell<Option<(Date, Date)>> = const { Cell::new(None) };
    /// The window follows the core's rings.
    static FOLLOWING: Cell<bool> = const { Cell::new(false) };
}

fn now(window: &CalendarWindow) -> Zoned {
    jiff::Timestamp::now().to_zoned(window.zone_of())
}

/// The reminders the days `first..=last` show, as last read.
pub fn shown_in(first: Date, last: Date, window: &CalendarWindow) -> Vec<Shown> {
    let zone = window.zone_of();
    SHOWN.with_borrow(|shown| shown.iter().filter(|each| rules::shows(&each.reminder, first, last, &zone)).cloned().collect())
}

/// Where a reminder is laid out among the events: at its time as [`rules::PILL_MINUTES`] long, or in the all-day row.
pub fn laid(shown: &Shown, window: &CalendarWindow) -> layout::Event {
    let zone = window.zone_of();
    let due = shown.reminder.due.clone().unwrap_or_else(|| Due::Day(now(window).date()));
    cera_calendar::view::event_of(&due.when(), &zone)
}

/// Reads the reminders of the period shown: none while off or refused. The view is drawn again only where they
/// changed.
pub fn read(window: &CalendarWindow) {
    follow(window);
    let period = window.period();
    let (first, last) = (period.first, period.last());
    ASKED.with(|asked| asked.set(Some((first, last))));
    let (reminders, zone, window) = (Arc::clone(core()), window.zone_of(), window.clone());
    tasks::run(async move { reminders.read(first, last, &zone).await }, move |read| {
        if ASKED.with(Cell::get) != Some((first, last)) {
            return;
        }
        if SHOWN.with_borrow(|shown| *shown != read) {
            SHOWN.with(|shown| shown.replace(read));
            window.redraw();
        }
    });
}

/// Follows the core's rings (a change made, the setting, the store): the sidebar's row and the reminders read again.
fn follow(window: &CalendarWindow) {
    if FOLLOWING.with(|following| following.replace(true)) {
        return;
    }
    let mut rings = core().rings();
    let weak = window.downgrade();
    glib::spawn_future_local(async move {
        while rings.changed().await.is_ok() {
            let Some(window) = CalendarWindow::upgrade(&weak) else { break };
            sidebar(&window);
            read(&window);
        }
        FOLLOWING.with(|following| following.set(false));
    });
    sidebar(window);
}

/// The sidebar's group for this computer: its heading, and the row that turns Scheduled Reminders on and off, saying
/// under its name why none show where the system refuses them.
pub fn sidebar(window: &CalendarWindow) {
    let reminders = Arc::clone(core());
    let window = window.clone();
    tasks::run(async move { reminders.row().await }, move |row| {
        let column = window.inner().sidebar.reminders().clone();
        while let Some(child) = column.first_child() {
            column.remove(&child);
        }
        for shown in cera_core::calendar_window::reminder_rows(&row) {
            match shown.kind.as_str() {
                "heading" => {
                    let label = gtk::Label::builder().label(&shown.name).xalign(0.0).css_classes(["heading"]).margin_start(12).margin_top(12).build();
                    column.append(&label);
                }
                "reminders" => column.append(&toggle_row(&window, (&shown.name, &shown.spoken), shown.shown, shown.colour.as_deref())),
                _ => {
                    let label = gtk::Label::builder()
                        .label(&shown.name)
                        .xalign(0.0)
                        .wrap(true)
                        .css_classes(["caption", "dimmed"])
                        .margin_start(12)
                        .margin_end(12)
                        .build();
                    column.append(&label);
                }
            }
        }
    });
}

/// The Scheduled Reminders row: its check in Reminders' colour and its name, as a calendar's row is drawn.
fn toggle_row(window: &CalendarWindow, (name, spoken): (&str, &str), on: bool, colour: Option<&str>) -> gtk::ListBox {
    let check = gtk::CheckButton::builder().active(on).can_focus(false).can_target(false).build();
    check.add_css_class(&style::class(colour.unwrap_or(cera_core::reminders::DEFAULT_COLOUR)));
    let words = name;
    let name = gtk::Label::builder().label(words).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let line = gtk::Box::builder().spacing(8).build();
    line.append(&check);
    line.append(&name);
    let row = gtk::ListBoxRow::builder().child(&line).activatable(true).build();
    row.update_property(&[gtk::accessible::Property::Label(spoken)]);
    row.update_state(&[gtk::accessible::State::Checked(if on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False })]);
    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).selection_mode(gtk::SelectionMode::None).build();
    {
        // A click or Enter on the row (the list's, as a row's own `activate` is the keyboard's alone).
        let window = window.clone();
        list.connect_row_activated(move |_, _| turn(&window, !on));
    }
    list.update_property(&[gtk::accessible::Property::Label(words)]);
    list.append(&row);
    list
}

/// Turns Scheduled Reminders on or off, kept in Cera's settings; on asks EDS nothing first, since EDS asks nothing.
pub fn turn(window: &CalendarWindow, on: bool) {
    crate::settings::change(|kept| kept.show_reminders = on);
    let (reminders, window) = (Arc::clone(core()), window.clone());
    tasks::run(async move { reminders.turn(on).await }, move |turned| {
        if let Err(problem) = turned {
            window.toast(&problem);
        }
    });
}

/// The minute's tick: read again, since another app (Evolution, Endeavour, a sync) may have changed them.
pub fn tick(window: &CalendarWindow) {
    if core().on() {
        read(window);
    }
}

/// Says what a change did in a toast, with Undo where the reminders have something to take back.
fn say(window: &CalendarWindow, said: Result<Said, String>) {
    match said {
        Ok(said) if said.words.is_empty() => {}
        Ok(said) => {
            let toast = adw::Toast::builder().title(&said.words);
            let toast = if said.undo { toast.button_label("Undo").action_name("win.undo") } else { toast };
            window.add_toast(toast.build());
            window.announce(&said.words);
        }
        Err(problem) => {
            window.toast(&problem);
            window.announce(&problem);
        }
    }
}

/// The ring: completed at once, or taken back, with Undo.
pub fn ring(window: &CalendarWindow, id: &str) {
    let (reminders, zone, id, window) = (Arc::clone(core()), window.zone_of(), id.to_owned(), window.clone());
    tasks::run(async move { reminders.ring(&id, &zone, &clock).await }, move |said| say(&window, said));
}

/// Whether Ctrl+Z takes back a change to a reminder: the reminders' last change came after the events' last.
pub fn undo_is_theirs(window: &CalendarWindow) -> bool {
    let theirs = core().last_change();
    let events = window.undo_stack().borrow_mut().last_made();
    match (theirs, events) {
        (Some(theirs), Some(events)) => theirs > events,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Ctrl+Z on a change to a reminder; `then` once done (the next change waiting).
pub fn undo(window: &CalendarWindow, then: impl FnOnce() + 'static) {
    let (reminders, window) = (Arc::clone(core()), window.clone());
    tasks::run(async move { reminders.undo().await }, move |undone| {
        match undone {
            Some(Ok(said)) => {
                window.toast(&said.words);
                window.announce(&said.words);
            }
            Some(Err(problem)) => window.toast(&problem),
            None => window.toast(cera_core::calendar_edits::NOTHING_TO_UNDO),
        }
        then();
    });
}

/// New Reminder (the main menu, Go To): made at once at the time chosen in the grid, else the next whole hour, in the
/// first list that takes new ones, its popover opened with its title to type.
pub fn new_reminder(window: &CalendarWindow) {
    new_with(window, rules::UNTITLED, None);
}

/// A new reminder titled `title` due `due` (none: the time chosen, else the next whole hour), its popover opened.
pub fn new_with(window: &CalendarWindow, title: &str, due: Option<Due>) {
    let zone = window.zone_of();
    let chosen = due.or_else(|| match edit::chosen_time(window) {
        Some(cera_calendar::quick::Chosen::Slot { start, .. }) => Some(Due::Timed(start)),
        Some(cera_calendar::quick::Chosen::Day(day)) => Some(Due::Day(day)),
        _ => None,
    });
    let due = rules::new_due(chosen, &now(window));
    let new = New { title: title.to_owned(), due, list: None };
    let (reminders, window) = (Arc::clone(core()), window.clone());
    tasks::run(
        async move {
            if !reminders.on() {
                reminders.turn(true).await?;
            }
            reminders.make(new, &zone, &clock).await
        },
        move |made| match made {
            Ok((id, said)) => {
                if !crate::settings::get().show_reminders {
                    crate::settings::change(|kept| kept.show_reminders = true);
                }
                say(&window, Ok(said));
                let anchor: gtk::Widget = window.host().clone().upcast();
                open(&window, &id, &anchor, true);
            }
            Err(problem) => say(&window, Err(problem)),
        },
    );
}

/// A reminder (D-0082): a rounded pill in its list's colour with a ring at its start, which completes it; done, the
/// ring is filled, the title struck through and the pill dimmed. One step above the colours' styles, whose edge it
/// takes away.
const STYLE: &str = "
.cera-event.cera-reminder.pill { border-radius: 999px; border-left-width: 0; padding: 0 6px 0 3px; }
.cera-event.cera-reminder.pill.done { opacity: 0.55; }
.cera-event.cera-reminder.pill.done .cera-event-title { text-decoration: line-through; }
.cera-reminder-title { padding: 0; min-height: 0; background: none; box-shadow: none; }
.cera-reminder-title:hover { background: none; }
button.cera-ring { min-width: 10px; min-height: 10px; padding: 0; border-radius: 999px; border: 1.5px solid currentColor; background: none; box-shadow: none; }
button.cera-ring:hover { background-color: alpha(currentColor, 0.2); }
button.cera-ring.done { background-color: currentColor; }
";

fn install_style() {
    thread_local! {
        static DONE: Cell<bool> = const { Cell::new(false) };
    }
    if DONE.with(|done| done.replace(true)) {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
}

/// A reminder as a pill among the events (DESIGN.md, "Reminders"): its ring, which completes it, and its title, with
/// its time before it where it has one and the repeat's mark after it; its list's colour, dimmed once done. A click on
/// the title opens its popover; a drag moves it.
pub fn pill(window: &CalendarWindow, shown: &Shown, area: AreaKind) -> gtk::Widget {
    install_style();
    let reminder = &shown.reminder;
    let zone = window.zone_of();
    let now = now(window);
    let words = rules::ring_words(reminder.done);
    let ring = gtk::Button::builder().css_classes(["cera-ring"]).valign(gtk::Align::Center).can_focus(false).tooltip_text(words).build();
    ring.update_property(&[gtk::accessible::Property::Label(words)]);
    let title = rules::pill_title(reminder);
    let time = reminder.due.as_ref().and_then(|due| rules::time_words(due, &zone, &clock));
    let label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).width_chars(1).hexpand(true).css_classes(["cera-event-title"]).build();
    let overdue = rules::overdue(reminder, &now);
    match &time {
        // An overdue one's time in red, as Reminders shows it (Adwaita's error colour for the style shown).
        Some(time) if overdue => {
            let red = if adw::StyleManager::default().is_dark() { "#ff7b63" } else { "#c01c28" };
            label.set_markup(&format!("<span weight=\"normal\" foreground=\"{red}\">{}</span> {}", glib::markup_escape_text(time), glib::markup_escape_text(&title)));
        }
        Some(time) => label.set_markup(&format!("<span weight=\"normal\" alpha=\"75%\">{}</span> {}", glib::markup_escape_text(time), glib::markup_escape_text(&title))),
        None => label.set_label(&title),
    }
    let title_button = gtk::Button::builder().child(&label).css_classes(["flat", "cera-reminder-title"]).hexpand(true).build();
    title_button.update_property(&[gtk::accessible::Property::Label(&rules::spoken(reminder, &shown.list, &now, &clock))]);
    let pill = gtk::Box::builder().spacing(4).overflow(gtk::Overflow::Hidden).build();
    for class in ["cera-event", "cera-reminder", "pill"] {
        pill.add_css_class(class);
    }
    pill.add_css_class(&style::class(&shown.colour));
    pill.append(&ring);
    pill.append(&title_button);
    if reminder.repeat != Repeat::Never {
        let repeat = gtk::Image::builder().icon_name("media-playlist-repeat-symbolic").pixel_size(12).css_classes(["dimmed"]).build();
        repeat.set_accessible_role(gtk::AccessibleRole::Presentation);
        pill.append(&repeat);
    }
    if reminder.done {
        pill.add_css_class("done");
        ring.add_css_class("done");
    }
    if overdue {
        pill.add_css_class("overdue");
    }
    if !shown.writable {
        pill.add_css_class("read-only");
        ring.set_sensitive(false);
    }
    {
        let (window, id) = (window.clone(), reminder.id.clone());
        ring.connect_clicked(move |_| self::ring(&window, &id));
    }
    {
        // On the title's button, as an event's card hangs off its button.
        let (window, id) = (window.clone(), reminder.id.clone());
        title_button.connect_clicked(move |button| open(&window, &id, button.upcast_ref(), false));
    }
    if shown.writable {
        dragged(window, &pill, shown, area);
    }
    pill.upcast()
}

/// A drag of the pill moves the reminder: onto the hours at the time its top is dropped at (a quarter of an hour),
/// onto the all-day row to that day with no time, onto a day of Month to that day at its time. A ghost shows where it
/// goes meanwhile; Escape is not needed, as a drop back where it was changes nothing.
fn dragged(window: &CalendarWindow, pill: &gtk::Box, shown: &Shown, area: AreaKind) {
    let gesture = gtk::GestureDrag::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    // Where in the pill it was taken, and its ghost once moving.
    let state: Rc<RefCell<(f64, f64, Option<gtk::Label>)>> = Rc::new(RefCell::new((0.0, 0.0, None)));
    {
        let state = Rc::clone(&state);
        gesture.connect_drag_begin(move |_, x, y| {
            *state.borrow_mut() = (x, y, None);
        });
    }
    {
        let (state, window, weak, shown) = (Rc::clone(&state), window.clone(), pill.downgrade(), shown.clone());
        gesture.connect_drag_update(move |gesture, dx, dy| {
            let Some(pill) = weak.upgrade() else { return };
            let mut held = state.borrow_mut();
            if held.2.is_none() {
                if dx.hypot(dy) < 6.0 {
                    return;
                }
                gesture.set_state(gtk::EventSequenceState::Claimed);
                held.2 = Some(drag::ghost_label(&window));
            }
            let (x, y) = (held.0, held.1);
            let Some(label) = held.2.clone() else { return };
            drop(held);
            match target(&window, &pill, area, (x, y), (dx, dy)) {
                Some(hit) => {
                    let (kind, start, end) = ghost_place(&hit);
                    drag::place_label(&window, &label, kind, start, end, &rules::pill_title(&shown.reminder), &shown.colour);
                }
                None => label.set_visible(false),
            }
        });
    }
    {
        let (window, weak, shown) = (window.clone(), pill.downgrade(), shown.clone());
        gesture.connect_drag_end(move |_, dx, dy| {
            let (x, y, ghost) = std::mem::take(&mut *state.borrow_mut());
            let Some(ghost) = ghost else { return };
            if ghost.parent().is_some() {
                window.ghost_layer().remove(&ghost);
            }
            let Some(pill) = weak.upgrade() else { return };
            let Some(hit) = target(&window, &pill, area, (x, y), (dx, dy)) else { return };
            let Some(drop) = drop_of(&hit, &shown, &window) else { return };
            let (reminders, zone, id, window) = (Arc::clone(core()), window.zone_of(), shown.reminder.id.clone(), window.clone());
            tasks::run(async move { reminders.dropped(&id, &drop, &zone, &clock).await }, move |said| say(&window, said));
        });
    }
    pill.add_controller(gesture);
}

/// What the pill, taken at `at` and moved by `by`, is over: in the hours its top, elsewhere the pointer.
fn target(window: &CalendarWindow, pill: &gtk::Box, area: AreaKind, at: (f64, f64), by: (f64, f64)) -> Option<Hit> {
    let host: gtk::Widget = window.host().clone().upcast();
    let top = if area == AreaKind::Time { at.1 - 1.0 } else { 0.0 };
    let point = pill.compute_point(&host, &gtk::graphene::Point::new((at.0 + by.0) as f32, (at.1 + by.1 - top) as f32))?;
    let view = window.shown_view();
    view.as_ref()?.hit(&host, f64::from(point.x()), f64::from(point.y()))
}

/// A time in the hours, to the nearest quarter of an hour.
fn quarter(at: Minutes) -> Minutes {
    (at + 7).div_euclid(15) * 15
}

/// What dropping the reminder on `hit` does (`rules::Drop`).
fn drop_of(hit: &Hit, shown: &Shown, window: &CalendarWindow) -> Option<rules::Drop> {
    let zone = window.zone_of();
    match hit {
        Hit::Time(at) => cera_calendar::editing::zoned(quarter(*at), &zone).ok().map(rules::Drop::At),
        Hit::Day(AreaKind::Month, date) => match &shown.reminder.due {
            Some(due @ Due::Timed(_)) => Some(rules::Drop::By { days: (*date - due.date(&zone)).get_days().into(), minutes: 0 }),
            _ => Some(rules::Drop::Day(*date)),
        },
        Hit::Day(_, date) => Some(rules::Drop::Day(*date)),
    }
}

/// Where the ghost goes for `hit`: its area and its times (the views' minutes).
fn ghost_place(hit: &Hit) -> (AreaKind, Minutes, Minutes) {
    match hit {
        Hit::Time(at) => {
            let at = quarter(*at);
            (AreaKind::Time, at, at + rules::PILL_MINUTES)
        }
        Hit::Day(kind, date) => {
            let start = cera_calendar::view::start_of(*date);
            (*kind, start, start)
        }
    }
}

/// The reminder's popover (DESIGN.md, "Reminders"): its title, date, At a Time and time, list, priority, flag, repeat,
/// URL and notes, each written as it changes with Undo; the ring, Show in Evolution where it is there, and Delete. Its
/// fields and words are the core's (`Pane`); `fresh` selects the title to type over, for one just made.
pub fn open(window: &CalendarWindow, id: &str, at: &gtk::Widget, fresh: bool) {
    let Some(pane) = core().pane(id, &now(window), &clock) else {
        window.toast(cera_core::reminders::GONE);
        return;
    };
    let popover = gtk::Popover::builder().css_classes(["cera-reminder-popover"]).build();
    popover.set_parent(at);
    // Beside what it is for, on the side with room (a popover with no room either way above or below is closed by GTK
    // as it opens); over the grid's left for one opened from the window (New Reminder).
    let root: &gtk::Widget = window.window().upcast_ref();
    if at == window.host().upcast_ref::<gtk::Widget>() {
        popover.set_position(gtk::PositionType::Right);
        popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(60, at.height() / 4, 48, 48)));
    } else {
        let left = at.compute_point(root, &gtk::graphene::Point::new(0.0, 0.0)).map_or(0.0, |point| point.x());
        let side = if f64::from(left) + f64::from(at.width()) / 2.0 < f64::from(root.width()) / 2.0 { gtk::PositionType::Right } else { gtk::PositionType::Left };
        popover.set_position(side);
    }
    crate::popovers::unparent_when_closed(&popover);
    window.set_editing(true);
    window.card_opened();
    let content = content(window, &pane, &popover, fresh);
    popover.set_child(Some(&content));
    popover.update_property(&[gtk::accessible::Property::Label(&pane.spoken)]);
    {
        let window = window.clone();
        popover.connect_closed(move |_| {
            window.card_closed();
            window.set_editing(false);
        });
    }
    popover.popup();
}

/// Sends a field's change to the core, saying it with Undo.
fn send(window: &CalendarWindow, id: &str, edit: Edit) {
    let (reminders, zone, id, window) = (Arc::clone(core()), window.zone_of(), id.to_owned(), window.clone());
    tasks::run(async move { reminders.edit(&id, edit, &zone).await }, move |said| say(&window, said));
}

fn label(words: &str) -> gtk::Label {
    gtk::Label::builder().label(words).xalign(1.0).css_classes(["dimmed"]).build()
}

fn strings(choices: &[cera_core::reminders::Choice]) -> gtk::StringList {
    gtk::StringList::new(&choices.iter().map(|choice| choice.words.as_str()).collect::<Vec<_>>())
}

/// Calls `then` with an entry's text when it is activated or loses the focus, once for each change.
fn on_done(entry: &gtk::Entry, then: impl Fn(String) + 'static) {
    let kept = Rc::new(RefCell::new(entry.text().to_string()));
    let then = Rc::new(then);
    let done = {
        let (kept, then) = (Rc::clone(&kept), Rc::clone(&then));
        move |entry: &gtk::Entry| {
            let text = entry.text().to_string();
            if *kept.borrow() != text {
                kept.replace(text.clone());
                then(text);
            }
        }
    };
    {
        let done = done.clone();
        entry.connect_activate(move |entry| done(entry));
    }
    let focus = gtk::EventControllerFocus::new();
    let weak = entry.downgrade();
    focus.connect_leave(move |_| {
        if let Some(entry) = weak.upgrade() {
            done(&entry);
        }
    });
    entry.add_controller(focus);
}

fn content(window: &CalendarWindow, pane: &Pane, popover: &gtk::Popover, fresh: bool) -> gtk::Box {
    let labels = |index: usize| pane.labels.get(index).map_or("", String::as_str);
    let id = pane.id.clone();
    let grid = gtk::Grid::builder().row_spacing(8).column_spacing(12).build();
    let mut row = 0;
    let mut put = |words: &str, field: &gtk::Widget| {
        grid.attach(&label(words), 0, row, 1, 1);
        field.set_hexpand(true);
        grid.attach(field, 1, row, 1, 1);
        row += 1;
    };

    let title = gtk::Entry::builder().text(&pane.title).placeholder_text(pane.placeholder).activates_default(false).build();
    title.update_property(&[gtk::accessible::Property::Label(labels(0))]);
    {
        let (window, id) = (window.clone(), id.clone());
        on_done(&title, move |text| send(&window, &id, Edit::Title(text)));
    }
    put(labels(0), title.upcast_ref());

    let date = Date::strptime("%Y-%m-%d", &pane.date).unwrap_or_else(|_| now(window).date());
    let date_button = {
        let (window, id) = (window.clone(), id.clone());
        when::date_button(move |day| send(&window, &id, Edit::Date(day)))
    };
    when::show_date(&date_button, date);
    date_button.update_property(&[gtk::accessible::Property::Label(labels(1))]);
    put(labels(1), date_button.upcast_ref());

    let timed = gtk::Switch::builder().active(pane.time.is_some()).halign(gtk::Align::Start).valign(gtk::Align::Center).tooltip_text(labels(3)).build();
    timed.update_property(&[gtk::accessible::Property::Label(labels(3))]);
    let time = gtk::Entry::builder().text(pane.time_words.as_deref().unwrap_or("")).sensitive(pane.time.is_some()).width_chars(8).build();
    time.update_property(&[gtk::accessible::Property::Label(labels(2))]);
    {
        let (window, id) = (window.clone(), id.clone());
        on_done(&time, move |text| {
            if let Some(at) = cera_calendar::editing::parse_clock(&text) {
                send(&window, &id, Edit::Time(Some(at)));
            }
        });
    }
    {
        let (window, id, entry) = (window.clone(), id.clone(), time.clone());
        timed.connect_active_notify(move |switch| {
            entry.set_sensitive(switch.is_active());
            let at = switch.is_active().then(|| cera_calendar::editing::parse_clock(&entry.text()).unwrap_or(rules::AT_A_TIME));
            if let Some(at) = at {
                entry.set_text(&clock(at));
            }
            send(&window, &id, Edit::Time(at));
        });
    }
    // At a Time's switch, then the time where it is on.
    let time_row = gtk::Box::builder().spacing(8).build();
    time_row.append(&timed);
    time_row.append(&time);
    put(labels(2), time_row.upcast_ref());

    let lists: Rc<Vec<fields::Choice>> = Rc::new(
        pane.lists
            .iter()
            .map(|choice| (choice.key.clone(), choice.words.clone(), choice.colour.clone().unwrap_or_else(|| cera_core::reminders::DEFAULT_COLOUR.to_owned())))
            .collect(),
    );
    let list = fields::calendar_picker(&lists, &pane.list);
    list.update_property(&[gtk::accessible::Property::Label(labels(4))]);
    {
        let (window, id, lists) = (window.clone(), id.clone(), Rc::clone(&lists));
        list.connect_selected_notify(move |list| {
            if let Some((key, _, _)) = lists.get(list.selected() as usize) {
                send(&window, &id, Edit::List(key.clone()));
            }
        });
    }
    put(labels(4), list.upcast_ref());

    let priority = gtk::DropDown::builder().model(&strings(&pane.priorities)).build();
    priority.set_selected(pane.priorities.iter().position(|choice| choice.key == pane.priority).unwrap_or(0) as u32);
    priority.update_property(&[gtk::accessible::Property::Label(labels(7))]);
    {
        let (window, id, keys) = (window.clone(), id.clone(), pane.priorities.iter().map(|choice| choice.key.clone()).collect::<Vec<_>>());
        priority.connect_selected_notify(move |priority| {
            if let Some(chosen) = keys.get(priority.selected() as usize).and_then(|key| Priority::from_key(key)) {
                send(&window, &id, Edit::Priority(chosen));
            }
        });
    }
    put(labels(7), priority.upcast_ref());

    if pane.flaggable {
        let flagged = gtk::Switch::builder().active(pane.flagged).halign(gtk::Align::Start).valign(gtk::Align::Center).build();
        flagged.update_property(&[gtk::accessible::Property::Label(labels(8))]);
        let (window, id) = (window.clone(), id.clone());
        flagged.connect_active_notify(move |switch| send(&window, &id, Edit::Flagged(switch.is_active())));
        put(labels(8), flagged.upcast_ref());
    }

    let repeat = gtk::DropDown::builder().model(&strings(&pane.repeats)).build();
    repeat.set_selected(pane.repeats.iter().position(|choice| choice.key == pane.repeat).unwrap_or(0) as u32);
    repeat.update_property(&[gtk::accessible::Property::Label(labels(9))]);
    {
        let (window, id, keys) = (window.clone(), id.clone(), pane.repeats.iter().map(|choice| choice.key.clone()).collect::<Vec<_>>());
        repeat.connect_selected_notify(move |repeat| {
            if let Some(chosen) = keys.get(repeat.selected() as usize).and_then(|key| Repeat::from_key(key)) {
                send(&window, &id, Edit::Repeat(chosen));
            }
        });
    }
    put(labels(9), repeat.upcast_ref());

    let url = gtk::Entry::builder().text(&pane.url).input_purpose(gtk::InputPurpose::Url).build();
    url.update_property(&[gtk::accessible::Property::Label(labels(6))]);
    {
        let (window, id) = (window.clone(), id.clone());
        on_done(&url, move |text| send(&window, &id, Edit::Url(text)));
    }
    put(labels(6), url.upcast_ref());

    let (notes_field, notes) = fields::notes(&pane.notes);
    {
        // Written once the notes lose the focus, or the popover closes with them changed.
        let (window, id, kept) = (window.clone(), id.clone(), Rc::new(RefCell::new(pane.notes.clone())));
        let written = move |notes: &gtk::TextView| {
            let buffer = notes.buffer();
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string();
            if *kept.borrow() != text {
                kept.replace(text.clone());
                send(&window, &id, Edit::Notes(text));
            }
        };
        let focus = gtk::EventControllerFocus::new();
        {
            let (written, weak) = (written.clone(), notes.downgrade());
            focus.connect_leave(move |_| {
                if let Some(notes) = weak.upgrade() {
                    written(&notes);
                }
            });
        }
        notes.add_controller(focus);
        let weak = notes.downgrade();
        popover.connect_closed(move |_| {
            if let Some(notes) = weak.upgrade() {
                written(&notes);
            }
        });
    }
    put(labels(5), notes_field.upcast_ref());

    // The ring's words, Show in Evolution and Delete, in a row at the foot.
    let buttons = gtk::Box::builder().spacing(8).margin_top(4).build();
    let ring_button = gtk::Button::builder().label(labels(11)).build();
    {
        let (window, id, popover) = (window.clone(), id.clone(), popover.clone());
        ring_button.connect_clicked(move |_| {
            popover.popdown();
            ring(&window, &id);
        });
    }
    buttons.append(&ring_button);
    if let Some(show_in) = &pane.show_in {
        let show = gtk::Button::builder().label(show_in).build();
        let (id, window) = (id.clone(), window.clone());
        show.connect_clicked(move |_| {
            let (reminders, id, window) = (Arc::clone(core()), id.clone(), window.clone());
            tasks::run(async move { reminders.show(&id).await }, move |shown| {
                if let Err(problem) = shown {
                    window.toast(&problem);
                }
            });
        });
        buttons.append(&show);
    }
    let spacer = gtk::Box::builder().hexpand(true).build();
    buttons.append(&spacer);
    let delete = gtk::Button::builder().label(labels(10)).css_classes(["destructive-action"]).build();
    {
        let (window, id, popover) = (window.clone(), id.clone(), popover.clone());
        delete.connect_clicked(move |_| {
            popover.popdown();
            let (reminders, id, window) = (Arc::clone(core()), id.clone(), window.clone());
            tasks::run(async move { reminders.delete(&id).await }, move |said| say(&window, said));
        });
    }
    buttons.append(&delete);

    if pane.read_only {
        for field in [title.upcast_ref::<gtk::Widget>(), date_button.upcast_ref(), timed.upcast_ref(), time.upcast_ref(), list.upcast_ref(), priority.upcast_ref(), repeat.upcast_ref(), url.upcast_ref()] {
            field.set_sensitive(false);
        }
        notes.set_editable(false);
        ring_button.set_sensitive(false);
        delete.set_sensitive(false);
    }

    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).width_request(340).build();
    content.append(&grid);
    content.append(&buttons);
    if fresh {
        let title = title.clone();
        glib::idle_add_local_once(move || {
            title.grab_focus();
            title.select_region(0, -1);
        });
    }
    content
}

#[cfg(test)]
mod tests {
    use super::quarter;

    #[test]
    fn a_drop_in_the_hours_takes_the_nearest_quarter() {
        assert_eq!(quarter(7), 0);
        assert_eq!(quarter(8), 15);
        assert_eq!(quarter(600 + 52), 645);
        assert_eq!(quarter(600 + 53), 660);
    }
}
