//! The grid's views, drawn from the core's layout (`cera_calendar::view`): Day and Week (the days' heads, the all-day
//! row, the time grid with overlapping events side by side or one over another and the now-line in the accent colour, scrolled to the
//! working day), Month (each day's events and its "3 more"), Year (`year`) and Agenda (a list of days). Every event is a button in
//! its calendar's colour with its title and time, so it is read by a screen reader and reached by Tab in reading
//! order; Return or a click opens its popover. The grid itself takes the focus too, an empty time chosen in it by a
//! click or the arrows, Return making an event there; where the pointer is in a grid is [`Built::hit`]'s, for the
//! drags (`drag`), and week numbers stand at the start of each week in Month where Proton's setting has them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use adw::prelude::*;
use cera_calendar::recurrence::When;
use cera_calendar::layout::{MINUTES_PER_DAY, Minutes, day_of};
use cera_calendar::view::{ALL_DAY_ROWS, MonthSizes, Period, Strip, View, agenda, day_number, lay_out_days, lay_out_month, start_of};
use gtk::{gdk, glib, graphene};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use super::canvas::Canvas;
use super::{CalendarWindow, Item, style};

/// How tall the viewport of the hours was when last laid out, which a grid made anew sizes itself by until its own
/// viewport has a size, and the point (pixels from the viewport's top) a zoom keeps where it is, when one was given.
const FIRST_VIEWPORT: f64 = 600.0;
/// The hours' column.
const GUTTER: i32 = 60;
/// A bar's height in the all-day row and the month.
const BAR: i32 = 22;
/// How near the hours' foot a pointer is held for a dragged end to go on past midnight.
const FOOT: f64 = 10.0;
/// A month day's number above its events.
const DAY_HEAD: i32 = 26;
/// A timed event's dot row in Month, with its gap: a multiple of 8 and 24 (a bar with its gap) a multiple of it, so the
/// room a week has is counted in steps of 8 and a week is drawn again only when a step changes.
const DOT: i32 = 16;
/// The step the month's room is counted in.
const ROOM_STEP: i32 = 8;
/// The secondary time zone's column of hours, before the main one's.
const SECOND_RULER: i32 = 68;
/// Month's column of week numbers.
const WEEK_COLUMN: i32 = 28;
/// How near an event's bottom edge a press takes the edge, to change its end.
pub const EDGE: f64 = 6.0;

thread_local! {
    /// The hours' viewport as last laid out (`fit`).
    static VIEWPORT: Cell<f64> = const { Cell::new(FIRST_VIEWPORT) };
    /// Where in the viewport the zoom now asked for keeps its hour, set by the wheel and the pinch (`zoom_around`).
    static ZOOM_ANCHOR: Cell<Option<f64>> = const { Cell::new(None) };
    /// What a month week has under its day's number for events, in steps of [`ROOM_STEP`], as its last size gave.
    static MONTH_ROOM: Cell<i32> = const { Cell::new(88) };
}

/// The kinds of place in a grid a pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaKind {
    /// Day and Week's hours.
    Time,
    /// Day and Week's all-day row.
    AllDay,
    /// Month's days.
    Month,
}

/// Where in a grid a point is: a minute of the hours, or a day of the all-day row or Month.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Time(Minutes),
    Day(AreaKind, Date),
}

impl Hit {
    /// The day it is on.
    pub fn date(&self) -> Date {
        match self {
            Hit::Time(at) => cera_calendar::editing::civil(*at).date(),
            Hit::Day(_, date) => *date,
        }
    }
}

/// One of a view's grids, as a point in it is read.
struct Area {
    kind: AreaKind,
    canvas: Canvas,
    period: Period,
    /// Where its days start (the hours' column, Month's week numbers).
    left: i32,
}

/// A view as drawn: its widget, each occurrence's widget by key, the time grid's scroll and what ticks.
pub struct Built {
    pub widget: gtk::Widget,
    pub buttons: HashMap<String, gtk::Widget>,
    /// An event's later blocks (one continued past midnight, a bar in Month's next week), by key: drag targets as its
    /// first is, while `buttons` keeps its first for the focus.
    continued: Vec<(String, gtk::Widget)>,
    pub scroll: Option<gtk::Adjustment>,
    ticking: Vec<Canvas>,
    areas: Vec<Area>,
    /// The scrolled time grid, which a drag near its edge scrolls.
    scrolled: Option<gtk::ScrolledWindow>,
    /// The period drawn.
    period: Period,
    /// The view's parts, kept for its next drawing while the kind of view stays.
    parts: Parts,
    /// The events' buttons by what each shows, for the next drawing to use again.
    made: Made,
    /// The events drawn that have not ended (Day, Week and Month draw an ended one quieter).
    ending: Vec<cera_calendar::layout::Event>,
}

/// A view's parts that outlive one drawing: drawn again, a view keeps its page, its scroll and its focus and changes
/// only what is in them, so a read that changes nothing, or one event, paints nothing else.
enum Parts {
    Days(DaysParts),
    Month(MonthParts),
    Agenda(ListParts),
    Year(ListParts),
}

/// Day and Week's: the days' heads, the all-day row and the scrolled hours.
struct DaysParts {
    page: gtk::Box,
    head: Canvas,
    all_day: Canvas,
    grid: Canvas,
    scrolled: gtk::ScrolledWindow,
}

/// Month's: the weekdays' names and the weeks.
struct MonthParts {
    page: gtk::Box,
    names: Canvas,
    grid: Canvas,
}

/// Agenda's and Year's: a scrolled list whose content is drawn anew.
struct ListParts {
    scrolled: gtk::ScrolledWindow,
    clamp: adw::Clamp,
    /// The agenda's heading for today, while the month shown holds it.
    today: RefCell<Option<gtk::Widget>>,
    /// Whether the agenda's earlier days are unfolded (kept while the same month is drawn again).
    earlier_open: std::rc::Rc<Cell<bool>>,
}

impl ListParts {
    fn new(maximum: i32) -> Self {
        let clamp = adw::Clamp::builder().maximum_size(maximum).build();
        let scrolled = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build();
        Self { scrolled, clamp, today: RefCell::new(None), earlier_open: std::rc::Rc::new(Cell::new(false)) }
    }

    /// Puts the scroll back at `value` once the list drawn anew has its height again: replacing the list's content
    /// leaves the scroll at the top, and a list drawn again in place (a poll's answer) is to stay where it was read.
    fn restore(&self, value: f64) {
        if value <= 0.0 {
            return;
        }
        let adjustment = self.scrolled.vadjustment();
        self.scrolled.set_opacity(0.0);
        let waited = Cell::new(0u32);
        self.scrolled.add_tick_callback(move |scrolled, _| {
            waited.set(waited.get() + 1);
            let ready = adjustment.page_size() > 0.0 && adjustment.upper() >= value + adjustment.page_size();
            if !ready && waited.get() < 30 {
                return glib::ControlFlow::Continue;
            }
            adjustment.set_value(value.min((adjustment.upper() - adjustment.page_size()).max(0.0)));
            scrolled.set_opacity(1.0);
            glib::ControlFlow::Break
        });
    }

    /// Scrolls to `target` (less `above`) once the list has its size, unseen until then, so it is never painted
    /// anywhere else first: a tick comes before the frame's layout, so the first frame has no size to scroll in.
    fn scroll_to(&self, target: Option<gtk::Widget>, above: f64) {
        let adjustment = self.scrolled.vadjustment();
        let Some(target) = target else {
            adjustment.set_value(0.0);
            return;
        };
        self.scrolled.set_opacity(0.0);
        let clamp = self.clamp.clone();
        self.scrolled.add_tick_callback(move |scrolled, _| {
            if adjustment.page_size() <= 0.0 {
                return glib::ControlFlow::Continue;
            }
            if adjustment.upper() > adjustment.page_size()
                && let Some(point) = target.compute_point(&clamp, &graphene::Point::new(0.0, 0.0))
            {
                adjustment.set_value((f64::from(point.y()) - above).clamp(0.0, adjustment.upper() - adjustment.page_size()));
            }
            scrolled.set_opacity(1.0);
            glib::ControlFlow::Break
        });
    }
}

/// The events' buttons by what each shows (`look`), several for an event drawn in several places.
type Made = HashMap<String, Vec<gtk::Button>>;

/// The buttons a drawing makes: those of the last drawing that show the same taken again, the rest made.
struct Makes {
    before: Made,
    now: Made,
}

impl Makes {
    /// An event's button in `area`: one line (`compact`, the time before the title with `timed_prefix`), or its title
    /// wrapped over `title_lines` lines and its time under it; drawn quieter once `past`.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, window: &CalendarWindow, item: &Item, area: AreaKind, compact: bool, timed_prefix: bool, title_lines: i32, past: bool) -> gtk::Button {
        let look = look(window, item, area, compact, timed_prefix, title_lines);
        let button = self.before.get_mut(&look).and_then(Vec::pop).unwrap_or_else(|| event_button(window, item, compact, timed_prefix, title_lines));
        if past {
            button.add_css_class("past");
        } else {
            button.remove_css_class("past");
        }
        self.now.entry(look).or_default().push(button.clone());
        button
    }
}

impl Makes {
    /// An event's dot row in Month (a timed event: the calendar's dot, its start and its title, no fill), `ended` once
    /// the event is over: its dot is a ring then and its words are not faded.
    fn dot_row(&mut self, window: &CalendarWindow, item: &Item, ended: bool) -> gtk::Button {
        let look = format!("dot\u{1f}{}", look(window, item, AreaKind::Month, true, true, 0));
        let button = self.before.get_mut(&look).and_then(Vec::pop).unwrap_or_else(|| dot_row_button(window, item));
        if ended {
            button.add_css_class("ended");
        } else {
            button.remove_css_class("ended");
        }
        self.now.entry(look).or_default().push(button.clone());
        button
    }
}

/// Everything an event's button shows and holds, so a button is used again only for an event that looks the same.
fn look(window: &CalendarWindow, item: &Item, area: AreaKind, compact: bool, timed_prefix: bool, title_lines: i32) -> String {
    let zone = window.zone_of();
    format!(
        "{}\u{1f}{area:?} {compact} {timed_prefix} {title_lines} {:?}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{} {}\u{1f}{}",
        item.key(),
        crate::settings::get().colours,
        spoken(item, &zone),
        when_text(&item.occurrence.occurrence.when, &zone),
        style::class(&item.calendar.color),
        item.laid.start,
        item.laid.end,
        super::edit::editable(item).is_ok(),
    )
}

impl Built {
    /// Paints the time grid again, nothing laid out anew (its busy times changed).
    pub fn paint_again(&self) {
        for canvas in &self.ticking {
            canvas.queue_draw();
        }
    }

    /// The period drawn.
    pub fn period(&self) -> Period {
        self.period
    }

    /// Whether an event drawn as still to end has ended by now, in `zone`: the view is to be drawn again.
    pub fn has_one_ended(&self, zone: &TimeZone) -> bool {
        let now = now_minutes(zone);
        self.ending.iter().any(|event| cera_calendar::view::has_ended(event, now))
    }

    /// Whether today is in what the view shows: the Agenda's heading for it in sight in the list (its month holds it
    /// and it has been scrolled to); Day, Week, Month and Year show their whole period, so they hold today when the
    /// period does (`Period::contains`, asked by the caller).
    pub fn today_in_sight(&self) -> bool {
        match &self.parts {
            Parts::Agenda(parts) => {
                let adjustment = parts.scrolled.vadjustment();
                let (Some(heading), page) = (parts.today.borrow().clone(), adjustment.page_size()) else { return false };
                // Before the list has its size nothing says it is out of sight.
                if page <= 0.0 || heading.height() <= 0 {
                    return true;
                }
                // Where the heading is in the list, against what the scroll shows of it.
                heading.compute_point(&parts.clamp, &graphene::Point::new(0.0, 0.0)).is_some_and(|point| {
                    let (top, height) = (f64::from(point.y()), f64::from(heading.height()));
                    top < adjustment.value() + page && top + height > adjustment.value()
                })
            }
            _ => true,
        }
    }

    /// Scrolls the agenda to today's heading, at the top; false where the view is no agenda or has none.
    pub fn scroll_to_today(&self) -> bool {
        let Parts::Agenda(parts) = &self.parts else { return false };
        let Some(heading) = parts.today.borrow().clone() else { return false };
        let adjustment = parts.scrolled.vadjustment();
        let Some(point) = heading.compute_point(&parts.clamp, &graphene::Point::new(0.0, 0.0)) else { return false };
        adjustment.set_value(f64::from(point.y()).clamp(0.0, (adjustment.upper() - adjustment.page_size()).max(0.0)));
        true
    }

    /// The minute changed: the now-line moves; or the empty time chosen did.
    pub fn tick(&self) {
        for canvas in &self.ticking {
            canvas.queue_draw();
        }
    }

    /// Tells the grids' screen reader description of the empty time chosen, or that none is.
    pub fn describe_slot(&self, slot: Option<(Minutes, Minutes)>) {
        for area in self.areas.iter().filter(|area| area.kind != AreaKind::AllDay) {
            let words = slot.map(|slot| slot_words(slot, area.kind == AreaKind::Month));
            describe_chosen(&area.canvas, words.as_deref());
        }
    }

    /// Gives the grid the focus, where the empty time chosen is worked by the keys; false where the view has no grid
    /// (Agenda and Year are lists, which take the focus as they have it).
    pub fn focus_grid(&self) -> bool {
        match self.areas.iter().find(|area| area.kind != AreaKind::AllDay) {
            Some(area) => area.canvas.grab_focus(),
            None => false,
        }
    }

    /// What `point` (in `host`'s coordinates) is over: a minute of the hours, or a day; none outside the grids.
    pub fn hit(&self, host: &gtk::Widget, x: f64, y: f64) -> Option<Hit> {
        self.areas.iter().find_map(|area| {
            let point = host.compute_point(&area.canvas, &graphene::Point::new(x as f32, y as f32))?;
            let (width, height) = (area.canvas.width(), area.canvas.height());
            let (px, py) = (f64::from(point.x()), f64::from(point.y()));
            if px < f64::from(area.left) || py < 0.0 || px >= f64::from(width) || py >= f64::from(height) {
                return None;
            }
            // The hours scroll under the header: a point further above or below what shows than the edge scrolls for
            // (`scroll_near_edge`) is over something else (the toolbar), not over the hours behind it.
            if area.kind == AreaKind::Time
                && let Some(scrolled) = &self.scrolled
                && let Some(inside) = host.compute_point(scrolled, &graphene::Point::new(x as f32, y as f32))
                && (f64::from(inside.y()) < -48.0 || f64::from(inside.y()) > f64::from(scrolled.height()) + 48.0)
            {
                return None;
            }
            let columns = if area.kind == AreaKind::Month { 7 } else { area.period.days };
            let day = day_width(width - area.left + GUTTER, columns);
            let column = (((px - f64::from(area.left)) / day).floor() as i64).clamp(0, columns - 1);
            match area.kind {
                AreaKind::Time => {
                    let minutes = (py / f64::from(height.max(1)) * MINUTES_PER_DAY as f64) as i64;
                    Some(Hit::Time(start_of(area.period.day(column)) + minutes.clamp(0, MINUTES_PER_DAY - 1)))
                }
                AreaKind::AllDay => Some(Hit::Day(AreaKind::AllDay, area.period.day(column))),
                AreaKind::Month => {
                    let week_height = f64::from(height) / area.period.weeks().max(1) as f64;
                    let week = ((py / week_height).floor() as i64).clamp(0, area.period.weeks() - 1);
                    Some(Hit::Day(AreaKind::Month, area.period.day(week * 7 + column)))
                }
            }
        })
    }

    /// The day whose column the pointer is held in at the hours' foot, as the minutes at its start: the hours scrolled to
    /// their foot and the pointer in the last [`FOOT`] pixels of them or below. A dragged end held there goes on into the
    /// next day (`drag`); the pointer cannot go below a window that fills the screen, so the foot itself is the place.
    pub fn at_foot(&self, host: &gtk::Widget, x: f64, y: f64) -> Option<Minutes> {
        let area = self.areas.iter().find(|area| area.kind == AreaKind::Time)?;
        let scrolled = self.scrolled.as_ref()?;
        let adjustment = scrolled.vadjustment();
        if adjustment.value() < adjustment.upper() - adjustment.page_size() - 1.0 {
            return None;
        }
        let bottom = scrolled.compute_point(host, &graphene::Point::new(0.0, scrolled.height() as f32))?;
        if y < f64::from(bottom.y()) - FOOT {
            return None;
        }
        let point = host.compute_point(&area.canvas, &graphene::Point::new(x as f32, y as f32))?;
        let (width, px) = (area.canvas.width(), f64::from(point.x()));
        if px < f64::from(area.left) || px >= f64::from(width) {
            return None;
        }
        let day = day_width(width - area.left + GUTTER, area.period.days);
        let column = (((px - f64::from(area.left)) / day).floor() as i64).clamp(0, area.period.days - 1);
        Some(start_of(area.period.day(column)))
    }

    /// Where a time from `start` to `end` (the views' minutes) is drawn in the grid of `kind`, in `host`'s
    /// coordinates: in the hours its first day's part; in a row of days its days; in Month its first day. None where
    /// the view does not show it.
    pub fn rect(&self, host: &gtk::Widget, kind: AreaKind, start: Minutes, end: Minutes) -> Option<graphene::Rect> {
        let area = self.areas.iter().find(|area| area.kind == kind)?;
        let (width, height) = (area.canvas.width(), area.canvas.height());
        let columns = if kind == AreaKind::Month { 7 } else { area.period.days };
        let day = day_width(width - area.left + GUTTER, columns);
        let first = day_number(area.period.first);
        let index = day_of(start) - first;
        if index < 0 || index >= area.period.days {
            return None;
        }
        let (x, y, w, h) = match kind {
            AreaKind::Time => {
                let top = start - start_of(area.period.day(index));
                let bottom = (end.min(start_of(area.period.day(index)) + MINUTES_PER_DAY) - start_of(area.period.day(index))).max(top + 15);
                let hour = f64::from(height) / 24.0;
                let y = top as f64 / 60.0 * hour;
                (f64::from(area.left) + index as f64 * day, y, day, (bottom - top) as f64 / 60.0 * hour)
            }
            AreaKind::AllDay => {
                let last = (day_of(end) - first).clamp(index, area.period.days - 1);
                (f64::from(area.left) + index as f64 * day, 3.0, (last - index + 1) as f64 * day, f64::from(BAR))
            }
            AreaKind::Month => {
                let week_height = f64::from(height) / area.period.weeks().max(1) as f64;
                let (week, weekday) = (index / 7, index % 7);
                (f64::from(area.left) + weekday as f64 * day, week as f64 * week_height + f64::from(DAY_HEAD), day, f64::from(BAR))
            }
        };
        let origin = area.canvas.compute_point(host, &graphene::Point::new(x as f32, y as f32))?;
        Some(graphene::Rect::new(origin.x() + 1.0, origin.y() + 1.0, (w as f32 - 3.0).max(4.0), (h as f32 - 2.0).max(10.0)))
    }

    /// The occurrence whose widget `picked` is, or is inside: its key and widget.
    pub fn event_at(&self, picked: &gtk::Widget) -> Option<(String, gtk::Widget)> {
        let mut at = Some(picked.clone());
        while let Some(widget) = at {
            if let Some((key, _)) = self.buttons.iter().find(|(_, button)| **button == widget) {
                return Some((key.clone(), widget));
            }
            if let Some((key, _)) = self.continued.iter().find(|(_, block)| *block == widget) {
                return Some((key.clone(), widget));
            }
            at = widget.parent();
        }
        None
    }

    /// Whether `widget` is an event's later block (continued past midnight, or Month's bar in a later week), not its
    /// first: its top is the day's, not the event's start.
    pub fn is_continued(&self, widget: &gtk::Widget) -> bool {
        self.continued.iter().any(|(_, block)| block == widget)
    }

    /// Whether `picked` is a grid's own empty ground, not a widget on it (a day's number, "3 more").
    pub fn is_ground(&self, picked: &gtk::Widget) -> bool {
        self.areas.iter().any(|area| *area.canvas.upcast_ref::<gtk::Widget>() == *picked)
    }

    /// Gives the hours' grid its new height for the zoom, the hour `anchor` pixels down the viewport (the viewport's
    /// centre with none) kept where it is.
    pub fn zoom(&self, anchor: Option<f64>) {
        let (Some(scrolled), Parts::Days(parts)) = (&self.scrolled, &self.parts) else { return };
        let centre = f64::from(scrolled.height()) / 2.0;
        fit(scrolled, &parts.grid, hours_in_view(), Some(anchor.unwrap_or(centre)));
    }

    /// Brings the minutes `start` to `end` of their day into sight in the hours, where they are out of it.
    pub fn reveal(&self, start: Minutes, end: Minutes) {
        let Some(scrolled) = &self.scrolled else { return };
        let Some(grid) = self.areas.iter().find(|area| area.kind == AreaKind::Time) else { return };
        let hour = f64::from(grid.canvas.height()) / 24.0;
        let day = start_of(cera_calendar::editing::civil(start).date());
        let (top, bottom) = ((start - day) as f64 / 60.0 * hour, (end.min(day + MINUTES_PER_DAY) - day) as f64 / 60.0 * hour);
        let adjustment = scrolled.vadjustment();
        let (value, page) = (adjustment.value(), adjustment.page_size());
        if top < value {
            adjustment.set_value((top - hour / 2.0).max(0.0));
        } else if bottom > value + page {
            adjustment.set_value((bottom - page + hour / 2.0).min(adjustment.upper() - page));
        }
    }

    /// Scrolls the hours a step when `y` (in `host`'s coordinates) nears their top or bottom: a drag held there.
    pub fn scroll_near_edge(&self, host: &gtk::Widget, y: f64) {
        let Some(scrolled) = &self.scrolled else { return };
        let Some(top) = scrolled.compute_point(host, &graphene::Point::new(0.0, 0.0)) else { return };
        let (top, bottom) = (f64::from(top.y()), f64::from(top.y()) + f64::from(scrolled.height()));
        let adjustment = scrolled.vadjustment();
        let step = 12.0;
        if y < top + 24.0 && y >= top - 48.0 {
            adjustment.set_value((adjustment.value() - step).max(0.0));
        } else if y > bottom - 24.0 && y <= bottom + 48.0 {
            adjustment.set_value((adjustment.value() + step).min(adjustment.upper() - adjustment.page_size()));
        }
    }
}

/// A time of day as the desktop's clock shows it: "14:05", or "2:05 PM".
pub fn clock(time: Time) -> String {
    let pattern = if crate::clock::twelve_hour() { "%-I:%M %p" } else { "%H:%M" };
    time.strftime(pattern).to_string()
}

/// When an occurrence is, in `zone`: "10:00 to 11:00", "All Day", "Thu 24 Dec to Sat 26 Dec", "Mon 28 Dec, 22:00 to
/// Tue 29 Dec, 01:00".
pub fn when_text(when: &When, zone: &TimeZone) -> String {
    cera_core::calendar::found::when_text(when, zone, &clock, super::date_names())
}

/// Whether two zones are the same as Proton names them (`Etc/UTC`, a system's with none chosen, is Proton's UTC).
pub fn same_zone(first: &TimeZone, second: &TimeZone) -> bool {
    cera_core::calendar_pane::same_zone(first, second)
}

/// The day an occurrence starts on, in `zone`.
pub fn first_day(when: &When, zone: &TimeZone) -> Date {
    cera_core::calendar::found::first_day(when, zone)
}

/// What a screen reader says for an event: "Lunch, 12:30 to 13:30, Work, invitation not answered" (the core's words,
/// `calendar_window::event_spoken`, the Mac's too).
fn spoken(item: &Item, zone: &TimeZone) -> String {
    cera_core::calendar_window::event_spoken(&item.occurrence, &item.calendar.name, zone, &clock, super::date_names())
}

/// Gives an event's button what a screen reader says for it, and the same as its tooltip.
fn name_event(button: &gtk::Button, item: &Item, zone: &TimeZone) {
    let spoken = spoken(item, zone);
    button.set_tooltip_text(Some(&spoken));
    button.update_property(&[gtk::accessible::Property::Label(&spoken)]);
}

pub fn title_of(item: &Item) -> String {
    let title = item.occurrence.summary.trim();
    if title.is_empty() { "(No Title)".to_owned() } else { title.to_owned() }
}

/// The words of a tile that holds one line: "Standup · 09:30" (the time after the title in the hours), or "09:30 Standup"
/// (before it in Month). The title keeps the label's weight; the time is light and smaller, and dimmed in Soft only.
fn one_line_markup(title: &str, time: &str, before: bool, how: cera_core::preferences::Colours) -> String {
    let alpha = if how == cera_core::preferences::Colours::Soft { "80%" } else { "100%" };
    let (title, time) = (gtk::glib::markup_escape_text(title), gtk::glib::markup_escape_text(time));
    let light = |words: String| format!("<span weight=\"normal\" size=\"smaller\" alpha=\"{alpha}\">{words}</span>");
    if before { format!("{} {title}", light(time.to_string())) } else { format!("{title} {}", light(format!("\u{b7} {time}"))) }
}

/// An invitation still waiting for the person's answer: a cancelled one waits for none (it says it is cancelled).
fn unanswered(item: &Item) -> bool {
    cera_core::calendar_window::unanswered(&item.occurrence)
}

/// An event's button: its title, and its time unless `compact` puts the time with the title on one line; not compact,
/// the title wraps by word over `title_lines` lines (by character for a word longer than the tile), the time under it.
fn event_button(window: &CalendarWindow, item: &Item, compact: bool, timed_prefix: bool, title_lines: i32) -> gtk::Button {
    let zone = window.zone_of();
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Start).build();
    let line = gtk::Box::builder().spacing(4).build();
    if let Some(mark) = super::marks::mark(item, Some(12)) {
        line.append(&mark);
    }
    if let Some(mark) = super::booking::mark(item, Some(12)) {
        line.append(&mark);
    }
    let title = title_of(item);
    let title_label = gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .width_chars(1)
        .css_classes(["cera-event-title"])
        .build();
    // A tile of one line carries its start in the same label, after the title or (in Month) before it, so the ellipsis
    // takes the time first and the title is what stays; the time is dimmed and light, never fainter in Vivid, whose
    // fill the time must still read on (DESIGN.md, "The event on the grid").
    let one_line_time = (compact && (timed_prefix || !(item.laid.all_day || item.laid.all_part_day)))
        .then(|| match &item.occurrence.occurrence.when {
            When::Timed { start, .. } => Some(clock(start.with_time_zone(zone.clone()).time())),
            When::AllDay { .. } => None,
        })
        .flatten();
    // Maybe's mark ("?" before the time, before the title where no time shows), with its paler fill (`style`).
    let maybe = cera_core::calendar_window::maybe(&item.occurrence);
    let marked = |words: &str| if maybe { cera_calendar::invitee::maybe_time(words) } else { words.to_owned() };
    let time_shown = !compact || one_line_time.is_some();
    let title = if maybe && !time_shown { marked(&title) } else { title };
    match one_line_time {
        Some(time) => title_label.set_markup(&one_line_markup(&title, &marked(&time), timed_prefix, crate::settings::get().colours)),
        None => title_label.set_label(&title),
    }
    // The calendar review's finding 2: a tile with room for more than one line wraps its title over them.
    if !compact && title_lines > 1 {
        title_label.set_wrap(true);
        title_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        title_label.set_lines(title_lines);
    }
    line.append(&title_label);
    content.append(&line);
    if !compact {
        let time = gtk::Label::builder()
            .label(marked(&when_text(&item.occurrence.occurrence.when, &zone)))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(1)
            .css_classes(["cera-event-time"])
            .build();
        content.append(&time);
    }
    let button = gtk::Button::builder().child(&content).overflow(gtk::Overflow::Hidden).build();
    button.add_css_class("cera-event");
    button.add_css_class(&style::class(&item.calendar.color));
    if unanswered(item) {
        button.add_css_class("invited");
    }
    if item.occurrence.cancelled {
        button.add_css_class("cancelled");
    }
    if item.declined() {
        button.add_css_class("declined");
    }
    if maybe {
        button.add_css_class("maybe");
    }
    if item.occurrence.sending {
        button.add_css_class("sending");
    }
    name_event(&button, item, &zone);
    wire(window, item, &button);
    button
}

/// What every event's button does: a read-only mark, the selection the focus makes, the arrows, the menu, a click.
fn wire(window: &CalendarWindow, item: &Item, button: &gtk::Button) {
    if super::edit::editable(item).is_err() {
        button.add_css_class("read-only");
    }
    let focus = gtk::EventControllerFocus::new();
    {
        let (window, key, laid) = (window.clone(), item.key(), item.laid);
        focus.connect_enter(move |_| {
            window.select(Some(key.clone()));
            if let Some(view) = window.shown_view().as_ref() {
                view.reveal(laid.start, laid.end.max(laid.start + 15));
            }
        });
    }
    button.add_controller(focus);
    // The arrows go on over the grid from an event (DESIGN.md, "Moving between the areas"): events are no Tab stops.
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (window, key, item) = (window.clone(), item.key(), item.clone());
        keys.connect_key_pressed(move |_, pressed, _, state| {
            let item = window.item(&key).unwrap_or_else(|| item.clone());
            super::edit::event_key(&window, &item, pressed, state)
        });
        button.add_controller(keys);
    }
    // Its right click, the Menu key and Shift+F10.
    super::event_menu::attach(window, button, item);
    // The event as the window holds it now: a button is used again while the event looks the same.
    let (window, key, item) = (window.clone(), item.key(), item.clone());
    button.connect_clicked(move |button| {
        let item = window.item(&key).unwrap_or_else(|| item.clone());
        window.open_item(&item, button.upcast_ref());
    });
}

/// A timed event in Month as a dot row (the calendar review's finding 5): the calendar's dot, its start light and
/// small, its title semibold, no fill; an unanswered invitation's dot a hatched ring, a declined event's title struck
/// through (`style`). Words are never faded.
fn dot_row_button(window: &CalendarWindow, item: &Item) -> gtk::Button {
    let zone = window.zone_of();
    let line = gtk::Box::builder().spacing(5).valign(gtk::Align::Center).build();
    let dot = gtk::Box::builder().valign(gtk::Align::Center).css_classes(["cera-row-dot"]).build();
    dot.set_accessible_role(gtk::AccessibleRole::Presentation);
    line.append(&dot);
    if let Some(mark) = super::marks::mark(item, Some(12)) {
        line.append(&mark);
    }
    if let Some(mark) = super::booking::mark(item, Some(12)) {
        line.append(&mark);
    }
    let title = title_of(item);
    let title_label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).width_chars(1).hexpand(true).css_classes(["cera-event-title"]).build();
    let maybe = cera_core::calendar_window::maybe(&item.occurrence);
    match &item.occurrence.occurrence.when {
        When::Timed { start, .. } => {
            let time = clock(start.with_time_zone(zone.clone()).time());
            let time = if maybe { cera_calendar::invitee::maybe_time(&time) } else { time };
            title_label.set_markup(&one_line_markup(&title, &time, true, cera_core::preferences::Colours::Soft));
        }
        When::AllDay { .. } if maybe => title_label.set_label(&cera_calendar::invitee::maybe_time(&title)),
        When::AllDay { .. } => title_label.set_label(&title),
    }
    line.append(&title_label);
    let button = gtk::Button::builder().child(&line).overflow(gtk::Overflow::Hidden).build();
    for class in ["cera-event", "dotted"] {
        button.add_css_class(class);
    }
    button.add_css_class(&style::class(&item.calendar.color));
    if unanswered(item) {
        button.add_css_class("invited");
    }
    if item.occurrence.cancelled {
        button.add_css_class("cancelled");
    }
    if item.declined() {
        button.add_css_class("declined");
    }
    if maybe {
        button.add_css_class("maybe");
    }
    if item.occurrence.sending {
        button.add_css_class("sending");
    }
    name_event(&button, item, &zone);
    wire(window, item, &button);
    button
}

/// The heights of a tile's title line and time line in `widget`'s font: the title at 0.9em and the time at 0.8em of
/// it (`style::STYLE`), each a line of the font's height.
fn line_heights(widget: &gtk::Widget) -> (f64, f64) {
    let metrics = widget.pango_context().metrics(None, None);
    let line = f64::from(metrics.height()) / f64::from(gtk::pango::SCALE);
    (line * 0.9, line * 0.8)
}

/// The lines of title a tile of `minutes` holds when an hour is `hour` pixels tall (`cera_core::calendar_zoom::tile_lines`):
/// 0 for the one line with its start.
fn tile_lines(minutes: i64, hour: f64, title_line: f64, time_line: f64) -> i32 {
    let height = f64::from(cera_core::calendar_zoom::event_height(minutes, hour));
    match cera_core::calendar_zoom::tile_lines(height, title_line, time_line) {
        cera_core::calendar_zoom::TileLines::One => 0,
        cera_core::calendar_zoom::TileLines::Wrapped { title } => i32::try_from(title).unwrap_or(i32::MAX),
    }
}

/// The minute it is now in `zone`, as the views' minutes.
fn now_minutes(zone: &TimeZone) -> Minutes {
    cera_calendar::view::minutes_of(jiff::Timestamp::now().to_zoned(zone.clone()).datetime())
}

/// The events of `items` drawn as still to end at `now`, for the minute's check ([`Built::has_one_ended`]).
fn still_to_end(items: &[Item], now: Minutes) -> Vec<cera_calendar::layout::Event> {
    items.iter().map(|item| item.laid).filter(|event| !cera_calendar::view::has_ended(event, now)).collect()
}

/// Makes `canvas` a grid the keys work: focusable, its empty time chosen with the arrows (`edit::slot_key`).
fn keyed(window: &CalendarWindow, canvas: &Canvas, kind: AreaKind) {
    canvas.set_focusable(true);
    let keys = gtk::EventControllerKey::new();
    let window = window.clone();
    keys.connect_key_pressed(move |_, key, _, state| super::edit::slot_key(&window, kind, key, state));
    canvas.add_controller(keys);
}

/// Outlines the empty time chosen, where it is on `period`'s day `index` from `top` to `bottom` minutes of the day
/// (`rect` gives its place).
fn outline(snapshot: &gtk::Snapshot, rect: graphene::Rect) {
    let accent = adw::StyleManager::default().accent_color_rgba();
    let fill = gdk::RGBA::new(accent.red(), accent.green(), accent.blue(), 0.12);
    let rounded = gtk::gsk::RoundedRect::from_rect(rect, 6.0);
    snapshot.push_rounded_clip(&rounded);
    snapshot.append_color(&fill, &rect);
    snapshot.pop();
    snapshot.append_border(&rounded, &[2.0; 4], &[accent; 4]);
}

/// Draws `period` with `items` (those touching it), in `before`'s parts where it was the same kind of view, its
/// buttons used again where they show the same; `keep` the time grid's scroll for a grid made anew.
pub fn build(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, keep: Option<f64>, before: Option<Built>) -> Built {
    let (parts, made, period_before) = match before {
        Some(before) => (Some(before.parts), before.made, Some(before.period)),
        None => (None, Made::new(), None),
    };
    let mut makes = Makes { before: made, now: Made::new() };
    let same_period = period_before == Some(*period);
    match period.view {
        View::Day | View::Week => days(window, period, items, today, keep, parts, &mut makes),
        View::Month => month(window, period, items, today, parts, &mut makes),
        View::Agenda => agenda_view(window, period, items, today, parts, same_period),
        View::Year => year_view(window, period, items, today, parts, same_period),
    }
}

/// Year's twelve months (`year`), this month in sight when the year is first shown.
fn year_view(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, parts: Option<Parts>, same_period: bool) -> Built {
    let (parts, kept) = match parts {
        Some(Parts::Year(parts)) => (parts, same_period),
        _ => (ListParts::new(1100), false),
    };
    let (content, this_month) = super::year::content(window, period, items, today);
    let place = parts.scrolled.vadjustment().value();
    parts.clamp.set_child(Some(&content));
    if kept {
        parts.restore(place);
    } else {
        parts.scroll_to(this_month, 12.0);
    }
    Built {
        widget: parts.scrolled.clone().upcast(),
        buttons: HashMap::new(),
        continued: Vec::new(),
        scroll: None,
        ticking: Vec::new(),
        areas: Vec::new(),
        scrolled: None,
        period: *period,
        parts: Parts::Year(parts),
        made: Made::new(),
        ending: Vec::new(),
    }
}

/// Sets the hours' scroll to `value` before the grid's first layout, so its first frame is painted there: the
/// adjustment is given the hours' range now, and the viewport's layout only narrows it to the page. Set on a tick or
/// on the adjustment's `changed`, the value comes after the child is placed (the viewport holds the adjustment's
/// signals until then), and the first frame is painted at midnight.
fn scroll_from_the_first_frame(adjustment: &gtk::Adjustment, value: f64, height: i32) {
    adjustment.configure(value, 0.0, f64::from(height), adjustment.step_increment(), adjustment.page_increment(), 0.0);
}

/// The hours in view now, as the settings keep them.
fn hours_in_view() -> i32 {
    crate::settings::get().calendar_hours
}

/// Sizes the hours' grid so `hours_in_view` hours fill the viewport (the whole day's 24 never leave a blank band under
/// 24:00, and a window too small for the day scrolls), and keeps the scroll on the same hour: the one `anchor` pixels
/// down the viewport, or the one at its top. Called when the viewport's size or the zoom changes; a grid made anew is
/// hidden until its viewport has a size, so it is never painted at the guess it was made with.
fn fit(scrolled: &gtk::ScrolledWindow, grid: &Canvas, hours: i32, anchor: Option<f64>) {
    let adjustment = scrolled.vadjustment();
    let page = adjustment.page_size();
    if page <= 0.0 {
        return;
    }
    VIEWPORT.with(|viewport| viewport.set(page));
    let new = f64::from(cera_core::calendar_zoom::grid_height(page, hours));
    let old = f64::from(grid.requested_height());
    if (new - old).abs() >= 1.0 {
        grid.set_height(new as i32);
        let value = match anchor {
            Some(anchor) => cera_core::calendar_zoom::anchored_scroll(old, new, adjustment.value(), anchor.clamp(0.0, page), page),
            None => cera_core::calendar_zoom::resized_scroll(old, new, adjustment.value(), page),
        };
        // The range first, so the value is not clamped to the old one before the viewport's layout gives the new.
        adjustment.configure(value, 0.0, new, adjustment.step_increment(), adjustment.page_increment(), page);
    }
    scrolled.set_opacity(1.0);
}

/// Where the zoom now being made keeps its hour: the wheel's or pinch's point in the viewport, none for the keys.
pub fn zoom_anchor() -> Option<f64> {
    ZOOM_ANCHOR.with(Cell::get)
}

/// Zooms the hours with `step` (`cera_core::calendar_zoom::zoom_in` or `zoom_out`), keeping the hour `anchor` pixels
/// down the viewport where it is (the view's centre with none).
fn zoom_around(window: &CalendarWindow, step: fn(i32) -> i32, anchor: Option<f64>) {
    ZOOM_ANCHOR.with(|kept| kept.set(anchor));
    window.zoom_hours(step);
    ZOOM_ANCHOR.with(|kept| kept.set(None));
}

/// The wheel with Ctrl held and a touchpad pinch zoom the hours around the pointer; the wheel without Ctrl scrolls.
fn attach_zoom(window: &CalendarWindow, scrolled: &gtk::ScrolledWindow) {
    // Where the pointer last was in the viewport, for the wheel.
    let pointer = std::rc::Rc::new(Cell::new(None::<f64>));
    let motion = gtk::EventControllerMotion::new();
    motion.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let moving = pointer.clone();
        motion.connect_motion(move |_, _, y| moving.set(Some(y)));
        let leaving = pointer.clone();
        motion.connect_leave(move |_| leaving.set(None));
    }
    scrolled.add_controller(motion);
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
    // A touchpad sends many small steps for one swipe: counted until they make a notch.
    let travelled = std::rc::Rc::new(Cell::new(0.0_f64));
    {
        let window = window.clone();
        wheel.connect_scroll(move |controller, _, dy| {
            if !controller.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                travelled.set(0.0);
                return glib::Propagation::Proceed;
            }
            travelled.set(travelled.get() + dy);
            let notch = travelled.get();
            if notch <= -1.0 {
                travelled.set(0.0);
                zoom_around(&window, cera_core::calendar_zoom::zoom_in, pointer.get());
            } else if notch >= 1.0 {
                travelled.set(0.0);
                zoom_around(&window, cera_core::calendar_zoom::zoom_out, pointer.get());
            }
            glib::Propagation::Stop
        });
    }
    scrolled.add_controller(wheel);
    let pinch = gtk::GestureZoom::new();
    pinch.set_propagation_phase(gtk::PropagationPhase::Capture);
    // The scale counted from the last step, so one long pinch can take several.
    let base = std::rc::Rc::new(Cell::new(1.0_f64));
    {
        let starting = base.clone();
        pinch.connect_begin(move |_, _| starting.set(1.0));
        let window = window.clone();
        pinch.connect_scale_changed(move |gesture, scale| {
            let relative = scale / base.get();
            let now = hours_in_view();
            let (next, _) = cera_core::calendar_zoom::pinched(now, relative);
            if next != now {
                base.set(scale);
                let step: fn(i32) -> i32 =
                    if next < now { cera_core::calendar_zoom::zoom_in } else { cera_core::calendar_zoom::zoom_out };
                zoom_around(&window, step, gesture.bounding_box_center().map(|(_, y)| y));
            }
        });
    }
    scrolled.add_controller(pinch);
}

impl DaysParts {
    /// The parts, with nothing in them: the hours' grid worked by the keys, scrolled without following the focus.
    fn new(window: &CalendarWindow) -> Self {
        let head = Canvas::default();
        head.set_height(40);
        head.update_property(&[gtk::accessible::Property::Label("Days")]);
        let all_day = Canvas::default();
        all_day.update_property(&[gtk::accessible::Property::Label("All-day events")]);
        let grid = Canvas::default();
        grid.set_height(cera_core::calendar_zoom::grid_height(VIEWPORT.with(Cell::get), hours_in_view()));
        keyed(window, &grid, AreaKind::Time);
        {
            let focus = gtk::EventControllerFocus::new();
            let canvas = grid.clone();
            focus.connect_enter(move |_| canvas.queue_draw());
            let canvas = grid.clone();
            focus.connect_leave(move |_| canvas.queue_draw());
            grid.add_controller(focus);
        }
        grid.update_property(&[gtk::accessible::Property::Label("Events by the hour; the arrows choose a time, Return makes an event")]);
        // The grid takes the focus for the empty time chosen, which must not scroll it to its top: the hours keep
        // their place, and what takes the focus is brought into sight on its own (`reveal`).
        let viewport = gtk::Viewport::builder().scroll_to_focus(false).child(&grid).build();
        let scrolled = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&viewport).build();
        // Hidden until its viewport has a size to fit the hours to (`fit`).
        scrolled.set_opacity(0.0);
        {
            let (weak_scrolled, weak_grid) = (scrolled.downgrade(), grid.downgrade());
            scrolled.vadjustment().connect_page_size_notify(move |_| {
                let (weak_scrolled, weak_grid) = (weak_scrolled.clone(), weak_grid.clone());
                glib::idle_add_local_once(move || {
                    if let (Some(scrolled), Some(grid)) = (weak_scrolled.upgrade(), weak_grid.upgrade()) {
                        fit(&scrolled, &grid, hours_in_view(), None);
                    }
                });
            });
        }
        attach_zoom(window, &scrolled);
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        page.append(&head);
        page.append(&all_day);
        page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        page.append(&scrolled);
        Self { page, head, all_day, grid, scrolled }
    }
}

impl MonthParts {
    fn new(window: &CalendarWindow) -> Self {
        let names = Canvas::default();
        names.set_height(24);
        names.update_property(&[gtk::accessible::Property::Label("Days of the week")]);
        let grid = Canvas::default();
        grid.set_vexpand(true);
        keyed(window, &grid, AreaKind::Month);
        {
            let focus = gtk::EventControllerFocus::new();
            let canvas = grid.clone();
            focus.connect_enter(move |_| canvas.queue_draw());
            let canvas = grid.clone();
            focus.connect_leave(move |_| canvas.queue_draw());
            grid.add_controller(focus);
        }
        grid.update_property(&[gtk::accessible::Property::Label("Events by the day; the arrows choose a day, Return makes an all-day event")]);
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        page.append(&names);
        page.append(&grid);
        Self { page, names, grid }
    }
}

/// A zone's city as the head names it: "America/New_York" as "New York".
fn city_of(zone: &str) -> String {
    cera_core::calendar_window::city_of(zone)
}

fn line_colour(widget: &gtk::Widget, alpha: f32) -> gdk::RGBA {
    let colour = widget.color();
    gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), alpha)
}

fn day_width(width: i32, days: i64) -> f64 {
    f64::from((width - GUTTER).max(1)) / days.max(1) as f64
}

/// A day's head: "Mon 28", a button that shows the day.
fn day_head(window: &CalendarWindow, date: Date, today: Date) -> gtk::Button {
    let button = day_head_button(date, today);
    let window = window.clone();
    button.connect_clicked(move |_| window.show_day(date));
    button
}

/// A day's head as drawn and named: the weekday small and dim and the date's number large ("Wed" and "30"), "Wednesday 30
/// December, today" said; today's number sits in the accent's circle, as Month's does.
fn day_head_button(date: Date, today: Date) -> gtk::Button {
    let content = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    content.append(&gtk::Label::builder().label(date.strftime("%a").to_string()).css_classes(["cera-day-name"]).build());
    content.append(&gtk::Label::builder().label(date.day().to_string()).css_classes(["cera-day-figure"]).build());
    let button = gtk::Button::builder().child(&content).css_classes(["flat", "cera-day-head"]).build();
    if date == today {
        button.add_css_class("today");
    }
    button.set_tooltip_text(Some(&cera_core::calendar_window::show_day_words(date, super::date_names())));
    say(&button, &day_name(date, today));
    button
}

/// Gives a button drawn with a short label what a screen reader says instead: a button with a label is named by it (GTK
/// relates the two), so the relation goes and the name given is said.
fn say(button: &gtk::Button, words: &str) {
    button.reset_relation(gtk::AccessibleRelation::LabelledBy);
    button.update_property(&[gtk::accessible::Property::Label(words)]);
}

/// What a screen reader says for a day's head or number: its whole name, and "today" on today.
fn day_name(date: Date, today: Date) -> String {
    cera_core::calendar_window::day_spoken(date, today, super::date_names())
}

/// What a screen reader says for a count of events that do not fit, drawn "+3" or "3 more".
fn more_name(date: Date, count: usize) -> String {
    cera_core::calendar_window::more_spoken(date, count, super::date_names())
}

/// What a screen reader is told of the empty time chosen (as the arrows announce it): in Month a day, else a day and
/// its times, "Monday 28 December, 10:00 to 10:30".
pub fn slot_words(slot: (Minutes, Minutes), month: bool) -> String {
    cera_core::calendar_edits::slot_words(slot, month, &clock)
}

/// Gives a grid the empty time chosen as its description, which a screen reader says after its name as the focus
/// enters it; none chosen, the description goes.
fn describe_chosen(canvas: &Canvas, words: Option<&str>) {
    match words {
        Some(words) => canvas.update_property(&[gtk::accessible::Property::Description(&cera_core::calendar_edits::chosen_said(words))]),
        None => canvas.reset_property(gtk::AccessibleProperty::Description),
    }
}

/// Keeps an event's widget: its first in `buttons` (the focus's), a later one (a block continued past midnight, a bar
/// in a later week) in `continued`, so a drag takes it too.
fn keep_button(buttons: &mut HashMap<String, gtk::Widget>, continued: &mut Vec<(String, gtk::Widget)>, key: String, button: gtk::Widget) {
    match buttons.entry(key) {
        std::collections::hash_map::Entry::Vacant(first) => {
            first.insert(button);
        }
        std::collections::hash_map::Entry::Occupied(first) => continued.push((first.key().clone(), button)),
    }
}

fn days(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, keep: Option<f64>, parts: Option<Parts>, makes: &mut Makes) -> Built {
    let (parts, made_anew) = match parts {
        Some(Parts::Days(parts)) => (parts, false),
        _ => (DaysParts::new(window), true),
    };
    // This computer's reminders, laid out after the events among them (D-0082): an index past `items` is one of them.
    let reminders = super::reminders::shown_in(period.first, period.last(), window);
    let mut events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| item.laid).collect();
    events.extend(reminders.iter().map(|shown| super::reminders::laid(shown, window)));
    // How tall an hour is drawn now: the layout counts a short event as tall as its tile, and a tile's lines follow it.
    let hour_now = f64::from(parts.grid.requested_height()) / 24.0;
    let laid = lay_out_days(&events, period, cera_core::calendar_zoom::least_minutes(hour_now));
    let now = now_minutes(&window.zone_of());
    let mut buttons = HashMap::new();
    let mut continued = Vec::new();
    let days = period.days;
    // The secondary time zone's ruler, where Proton's setting shows one, makes the hours' column wider.
    let secondary = window.secondary_zone();
    let gutter = GUTTER + if secondary.is_some() { SECOND_RULER } else { 0 };
    let hours = crate::settings::get();
    let (day_starts, day_ends) = (i32::from(hours.day_starts), i32::from(hours.day_ends));

    // The days' heads, and over the hours' column the zones' names where there are two.
    let head = parts.head.clone();
    let mut heads: Vec<gtk::Widget> = (0..days).map(|index| day_head(window, period.day(index), today).upcast()).collect();
    if let Some((name, _)) = &secondary {
        for zone in [name.clone(), window.zone_of().iana_name().unwrap_or("").to_owned()] {
            let label = gtk::Label::builder().label(city_of(&zone)).css_classes(["caption", "dimmed"]).ellipsize(gtk::pango::EllipsizeMode::End).xalign(1.0).tooltip_text(&zone).build();
            heads.push(label.upcast());
        }
    }
    head.set_children(
        heads,
        Box::new(move |width, height| {
            let day = day_width(width - gutter + GUTTER, days);
            let mut places: Vec<(i32, i32, i32, i32)> =
                (0..days).map(|index| (gutter + (index as f64 * day) as i32, 2, day as i32, height - 4)).collect();
            if gutter > GUTTER {
                places.push((0, 0, SECOND_RULER - 4, height));
                places.push((SECOND_RULER, 0, GUTTER - 8, height));
            }
            places
        }),
    );

    // The all-day row.
    let all_day = parts.all_day.clone();
    let rows = i32::try_from(laid.all_day.rows.max(1)).unwrap_or(1);
    all_day.set_height(rows * (BAR + 2) + 6);
    let mut bars: Vec<gtk::Widget> = Vec::new();
    let mut places: Vec<(i64, i64, i32)> = Vec::new();
    let caption = gtk::Label::builder().label("All Day").css_classes(["caption", "dimmed"]).xalign(1.0).yalign(0.5).build();
    bars.push(caption.upcast());
    places.push((-1, -1, 0));
    for strip in &laid.all_day.strips {
        match strip {
            Strip::Bar { event, row, first, end } if *event >= items.len() => {
                bars.push(super::reminders::pill(window, &reminders[*event - items.len()], AreaKind::AllDay));
                places.push((*first as i64, *end as i64, i32::try_from(*row).unwrap_or(0)));
            }
            Strip::Bar { event, row, first, end } => {
                let item = &items[*event];
                let button = makes.button(window, item, AreaKind::AllDay, true, false, 1, cera_calendar::view::has_ended(&item.laid, now));
                buttons.insert(items[*event].key(), button.clone().upcast());
                bars.push(button.upcast());
                places.push((*first as i64, *end as i64, i32::try_from(*row).unwrap_or(0)));
            }
            // A busy day's all-day events past the rows shown: their count, which opens the day.
            Strip::More { day, count } => {
                bars.push(more_button(window, period.day(*day as i64), *count, &format!("{count} more")).upcast());
                places.push((*day as i64, *day as i64 + 1, i32::try_from(ALL_DAY_ROWS).unwrap_or(3)));
            }
        }
    }
    all_day.set_children(
        bars,
        Box::new(move |width, height| {
            let day = day_width(width - gutter + GUTTER, days);
            places
                .iter()
                .map(|(first, end, row)| {
                    if *first < 0 {
                        return (0, 0, gutter - 8, height);
                    }
                    let x = gutter + (*first as f64 * day) as i32 + 1;
                    let w = ((*end - *first) as f64 * day) as i32 - 3;
                    (x, 3 + row * (BAR + 2), w, BAR)
                })
                .collect()
        }),
    );

    // The time grid.
    let grid = parts.grid.clone();
    let mut blocks: Vec<gtk::Widget> = Vec::new();
    let mut spots: Vec<(usize, i64, i64, f64, f64)> = Vec::new();
    let (title_line, time_line) = line_heights(parts.grid.upcast_ref());
    let mut lengths: Vec<i64> = Vec::new();
    for block in &laid.blocks {
        if let Some(shown) = block.event.checked_sub(items.len()).and_then(|index| reminders.get(index)) {
            blocks.push(super::reminders::pill(window, shown, AreaKind::Time));
            spots.push((block.day, block.start, block.end, block.left, block.width));
            continue;
        }
        let item = &items[block.event];
        // The words fill the tile above the first event drawn over it.
        let open = block.covered_from.map_or(block.end, |from| from.min(block.end)) - block.start;
        let lines = tile_lines(open, hour_now, title_line, time_line);
        lengths.push(open);
        let button = makes.button(window, item, AreaKind::Time, lines == 0, false, lines, cera_calendar::view::has_ended(&item.laid, now));
        // One drawn over an earlier event is set off from it by an edge of the ground's colour.
        if block.depth > 0 {
            button.add_css_class("over");
        } else {
            button.remove_css_class("over");
        }
        keep_button(&mut buttons, &mut continued, item.key(), button.clone().upcast());
        blocks.push(button.upcast());
        spots.push((block.day, block.start, block.end, block.left, block.width));
    }
    // A busy hour's events past the columns shown: their count in the last column, which opens the day.
    for more in &laid.more {
        blocks.push(more_button(window, period.day(more.day as i64), more.count, &format!("+{}", more.count)).upcast());
        spots.push((more.day, more.start, more.end, more.left, more.width));
    }
    grid.set_children(
        blocks,
        Box::new(move |width, height| {
            let day = day_width(width - gutter + GUTTER, days);
            let hour = f64::from(height) / 24.0;
            spots
                .iter()
                .map(|(at, start, end, left, share)| {
                    let x = gutter as f64 + *at as f64 * day + left * day;
                    let y = (*start as f64 / 60.0 * hour) as i32;
                    ((x as i32) + 1, y + 1, ((share * day) as i32 - 3).max(1), cera_core::calendar_zoom::event_height(*end - *start, hour))
                })
                .collect()
        }),
    );
    // The events' lines and the layout follow the hour's height: drawn again where a resize or a zoom changes an
    // event's lines or the minutes the shortest tile takes.
    {
        let (weak, drawn) = (window.downgrade(), std::rc::Rc::new(Cell::new(hour_now)));
        parts.grid.on_resized(move |_, height| {
            let now = f64::from(height) / 24.0;
            let before = drawn.replace(now);
            let least = cera_core::calendar_zoom::least_minutes;
            let changed = least(before) != least(now)
                || lengths.iter().any(|minutes| tile_lines(*minutes, before, title_line, time_line) != tile_lines(*minutes, now, title_line, time_line));
            if changed && let Some(window) = CalendarWindow::upgrade(&weak) {
                window.redraw();
            }
        });
    }
    let zone = window.zone_of();
    let now_zone = zone.clone();
    let today_index = (0..days).find(|index| period.day(*index) == today);
    let slot = window.slot();
    let first_minute = start_of(period.first);
    let first_day = period.first;
    let secondary_zone = secondary.map(|(_, zone)| zone);
    // The busy times of the people being invited, behind the events, never taking a column (DESIGN.md, "Busy Times"):
    // read as each frame is drawn, so they come while a card holds the grid's drawing (`busy::tell`).
    let (busy_of, busy_period) = (window.downgrade(), *period);
    grid.set_draw(Box::new(move |widget, snapshot, width, height| {
        let line = line_colour(widget, 0.12);
        let text = line_colour(widget, 0.6);
        let day = day_width(width - gutter + GUTTER, days);
        // The hours outside the day the person keeps are tinted.
        let outside = line_colour(widget, 0.05);
        let hour = height as f32 / 24.0;
        let (early, late) = (day_starts as f32 * hour, day_ends as f32 * hour);
        snapshot.append_color(&outside, &graphene::Rect::new(gutter as f32, 0.0, (width - gutter) as f32, early));
        snapshot.append_color(&outside, &graphene::Rect::new(gutter as f32, late, (width - gutter) as f32, height as f32 - late));
        // Today's column is tinted in Week; in Day, the one column, a tint would say nothing.
        if let Some(index) = today_index.filter(|_| days > 1) {
            let tint = adw::StyleManager::default().accent_color_rgba();
            let tint = gdk::RGBA::new(tint.red(), tint.green(), tint.blue(), 0.05);
            snapshot.append_color(&tint, &graphene::Rect::new(gutter as f32 + (index as f64 * day) as f32, 0.0, day as f32, height as f32));
        }
        // Each busy time a light block across the day in its person's colour, with an edge of the colour at its start,
        // one edge's width further in for each person, so two people busy at once show both.
        let busy = CalendarWindow::upgrade(&busy_of).map(|window| super::busy::blocks(&window, &busy_period)).unwrap_or_default();
        for block in &busy {
            let Ok(colour) = gdk::RGBA::parse(&block.colour) else { continue };
            let (index, lane) = (block.day, block.lane);
            let x = gutter as f32 + (index as f64 * day) as f32;
            let (top, bottom) = (block.start as f32 / 60.0 * hour, block.end as f32 / 60.0 * hour);
            let light = gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), 0.16);
            snapshot.append_color(&light, &graphene::Rect::new(x + 1.0, top, day as f32 - 2.0, (bottom - top).max(2.0)));
            let edge = gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), 0.85);
            snapshot.append_color(&edge, &graphene::Rect::new(x + 1.0 + lane as f32 * 3.0, top, 3.0, (bottom - top).max(2.0)));
        }
        for hour_number in 0..24 {
            let y = hour_number as f32 * hour;
            snapshot.append_color(&line, &graphene::Rect::new(gutter as f32, y, (width - gutter) as f32, 1.0));
            if hour_number > 0 {
                let label = clock(Time::constant(hour_number as i8, 0, 0, 0));
                let layout = widget.create_pango_layout(Some(&label));
                let font = gtk::pango::FontDescription::from_string("9");
                layout.set_font_description(Some(&font));
                let (w, h) = layout.pixel_size();
                snapshot.save();
                snapshot.translate(&graphene::Point::new((gutter - 8 - w) as f32, y - h as f32 / 2.0));
                snapshot.append_layout(&layout, &text);
                snapshot.restore();
                // The same hour in the secondary zone, in the column before.
                if let Some(other) = &secondary_zone
                    && let Ok(here) = first_day.at(hour_number as i8, 0, 0, 0).to_zoned(zone.clone())
                {
                    let label = clock(here.with_time_zone(other.clone()).time());
                    let layout = widget.create_pango_layout(Some(&label));
                    layout.set_font_description(Some(&font));
                    let (w, h) = layout.pixel_size();
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new((SECOND_RULER - 8 - w) as f32, y - h as f32 / 2.0));
                    snapshot.append_layout(&layout, &text);
                    snapshot.restore();
                }
            }
        }
        for index in 0..=days {
            let x = gutter as f32 + (index as f64 * day) as f32;
            snapshot.append_color(&line, &graphene::Rect::new(x, 0.0, 1.0, height as f32));
        }
        // The empty time chosen, while the grid has the focus.
        if let Some((start, end)) = slot.get().filter(|_| widget.has_focus()) {
            let index = day_of(start) - day_of(first_minute);
            if (0..days).contains(&index) {
                let top = (start - start_of(cera_calendar::editing::civil(start).date())) as f32 / 60.0 * hour;
                let length = (end - start).max(15) as f32 / 60.0 * hour;
                let x = gutter as f32 + (index as f64 * day) as f32;
                outline(snapshot, graphene::Rect::new(x + 2.0, top + 1.0, day as f32 - 4.0, length - 2.0));
            }
        }
    }));
    // The now-line is drawn over the events, so an event in progress does not hide it (as Google's and Apple's do).
    {
        let zone = now_zone;
        grid.set_draw_over(Box::new(move |_, snapshot, width, height| {
            let Some(index) = today_index else { return };
            let day = day_width(width - gutter + GUTTER, days);
            let hour = height as f32 / 24.0;
            let now = jiff::Timestamp::now().to_zoned(zone.clone());
            let minutes = i32::from(now.hour()) * 60 + i32::from(now.minute());
            let y = minutes as f32 / 60.0 * hour;
            let accent = adw::StyleManager::default().accent_color_rgba();
            let x = gutter as f32 + (index as f64 * day) as f32;
            snapshot.append_color(&accent, &graphene::Rect::new(x, y - 1.0, day as f32, 2.0));
            let dot = gtk::gsk::RoundedRect::from_rect(graphene::Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0);
            snapshot.push_rounded_clip(&dot);
            snapshot.append_color(&accent, &graphene::Rect::new(x - 4.0, y - 4.0, 8.0, 8.0));
            snapshot.pop();
        }));
    }
    let adjustment = parts.scrolled.vadjustment();
    // A grid made anew opens at the working day, or an hour before now when later, or where it was when the same
    // period is drawn again; one kept keeps its hours from one period to the next, as GNOME Calendar does.
    if made_anew {
        let start = match keep {
            Some(value) if value >= 0.0 => value,
            _ => {
                let now = jiff::Timestamp::now().to_zoned(window.zone_of());
                let hour = cera_core::calendar_zoom::opening_hour(today_index.map(|_| i32::from(now.hour())), day_starts);
                cera_core::calendar_zoom::opening_scroll(hour, f64::from(parts.grid.requested_height()))
            }
        };
        scroll_from_the_first_frame(&adjustment, start, parts.grid.requested_height());
    }
    let areas = vec![
        Area { kind: AreaKind::Time, canvas: grid.clone(), period: *period, left: gutter },
        Area { kind: AreaKind::AllDay, canvas: all_day, period: *period, left: gutter },
    ];
    Built {
        widget: parts.page.clone().upcast(),
        buttons,
        continued,
        scroll: Some(adjustment),
        ticking: vec![grid],
        areas,
        scrolled: Some(parts.scrolled.clone()),
        period: *period,
        parts: Parts::Days(parts),
        made: std::mem::take(&mut makes.now),
        ending: still_to_end(items, now),
    }
}

/// Where a child of Month's grid goes in its week.
enum Spot {
    /// A day's number, and the week's number before the days.
    Number,
    WeekNumber,
    /// A bar's row under the numbers.
    Bar(i32),
    /// A dot row (or a count) this many pixels under the numbers.
    Dot(i32),
}

fn month(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, parts: Option<Parts>, makes: &mut Makes) -> Built {
    let parts = match parts {
        Some(Parts::Month(parts)) => parts,
        _ => MonthParts::new(window),
    };
    // This computer's reminders after the events, as in Day and Week.
    let reminders = super::reminders::shown_in(period.first, period.last(), window);
    let mut events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| item.laid).collect();
    events.extend(reminders.iter().map(|shown| super::reminders::laid(shown, window)));
    let now = now_minutes(&window.zone_of());
    let room = MONTH_ROOM.with(Cell::get);
    let weeks_laid = lay_out_month(&events, period, MonthSizes { room: f64::from(room), bar: f64::from(BAR + 2), dot: f64::from(DOT) });
    let weeks = period.weeks();
    let mut buttons = HashMap::new();
    let mut continued = Vec::new();
    // The week numbers' column, where Proton's setting has them.
    let left = if window.week_numbers() { WEEK_COLUMN } else { 0 };

    // The weekdays' names.
    let names = parts.names.clone();
    let labels: Vec<gtk::Widget> = (0..7)
        .map(|index| gtk::Label::builder().label(period.day(index).strftime("%a").to_string()).css_classes(["caption", "dimmed"]).build().upcast())
        .collect();
    names.set_children(
        labels,
        Box::new(move |width, height| {
            let day = f64::from(width - left) / 7.0;
            (0..7).map(|index| (left + (f64::from(index) * day) as i32, 0, day as i32, height)).collect()
        }),
    );

    let grid = parts.grid.clone();
    let mut children: Vec<gtk::Widget> = Vec::new();
    // Each child's week, first day, end day (exclusive) and where in the week.
    let mut spots: Vec<(i64, i64, i64, Spot)> = Vec::new();
    let month_number = period.anchor.month();
    for index in 0..period.days {
        let date = period.day(index);
        let number = gtk::Button::builder().label(date.day().to_string()).css_classes(["flat", "cera-day-number"]).halign(gtk::Align::Start).build();
        if date == today {
            number.add_css_class("today");
        }
        if date.month() != month_number {
            number.add_css_class("dimmed");
        }
        number.set_tooltip_text(Some(&cera_core::calendar_window::show_day_words(date, super::date_names())));
        say(&number, &day_name(date, today));
        let window = window.clone();
        number.connect_clicked(move |_| window.show_day(date));
        children.push(number.upcast());
        spots.push((index / 7, index % 7, index % 7 + 1, Spot::Number));
    }
    for (week, laid) in weeks_laid.iter().enumerate() {
        let week = week as i64;
        // The bars of all-day and several-day events, then each day's dot rows of timed events below them.
        for strip in &laid.bars.strips {
            match strip {
                Strip::Bar { event, row, first, end } if *event >= items.len() => {
                    children.push(super::reminders::pill(window, &reminders[*event - items.len()], AreaKind::Month));
                    spots.push((week, *first as i64, *end as i64, Spot::Bar(i32::try_from(*row).unwrap_or(0))));
                }
                Strip::Bar { event, row, first, end } => {
                    let item = &items[*event];
                    let button = makes.button(window, item, AreaKind::Month, true, true, 1, cera_calendar::view::has_ended(&item.laid, now));
                    keep_button(&mut buttons, &mut continued, item.key(), button.clone().upcast());
                    children.push(button.upcast());
                    spots.push((week, *first as i64, *end as i64, Spot::Bar(i32::try_from(*row).unwrap_or(0))));
                }
                Strip::More { day, count } => {
                    let date = period.day(week * 7 + *day as i64);
                    children.push(more_button(window, date, *count, &format!("{count} more")).upcast());
                    // The row after the day's last bar.
                    let row = (laid.days[*day].top / f64::from(BAR + 2)).round() as i32 - 1;
                    spots.push((week, *day as i64, *day as i64 + 1, Spot::Bar(row.max(0))));
                }
            }
        }
        for (day, dots) in laid.days.iter().enumerate() {
            let top = dots.top as i32;
            for (at, event) in dots.shown.iter().enumerate() {
                if let Some(shown) = event.checked_sub(items.len()).and_then(|index| reminders.get(index)) {
                    children.push(super::reminders::pill(window, shown, AreaKind::Month));
                    spots.push((week, day as i64, day as i64 + 1, Spot::Dot(top + at as i32 * DOT)));
                    continue;
                }
                let item = &items[*event];
                let button = makes.dot_row(window, item, cera_calendar::view::has_ended(&item.laid, now));
                keep_button(&mut buttons, &mut continued, item.key(), button.clone().upcast());
                children.push(button.upcast());
                spots.push((week, day as i64, day as i64 + 1, Spot::Dot(top + at as i32 * DOT)));
            }
            if dots.more > 0 {
                let date = period.day(week * 7 + day as i64);
                children.push(more_button(window, date, dots.more, &format!("{} more", dots.more)).upcast());
                spots.push((week, day as i64, day as i64 + 1, Spot::Dot(top + dots.shown.len() as i32 * DOT)));
            }
        }
    }
    // Each week's number at its start, in the column before its days (a week's first day, -1 days in).
    if left > 0 {
        for week in 0..weeks {
            let number = cera_calendar::editing::week_number(period.day(week * 7), 7);
            let label = gtk::Label::builder().label(number.to_string()).css_classes(["caption", "dimmed", "cera-week-number"]).yalign(0.0).build();
            label.update_property(&[gtk::accessible::Property::Label(&format!("Week {number}"))]);
            children.push(label.upcast());
            spots.push((week, -1, 0, Spot::WeekNumber));
        }
    }
    grid.set_children(
        children,
        Box::new(move |width, height| {
            let day = f64::from(width - left) / 7.0;
            let week_height = f64::from(height) / weeks.max(1) as f64;
            spots
                .iter()
                .map(|(week, first, end, spot)| {
                    let top = (*week as f64 * week_height) as i32;
                    let x = left + (*first as f64 * day) as i32;
                    let w = ((*end - *first) as f64 * day) as i32;
                    match spot {
                        Spot::WeekNumber => (0, top + 6, left, DAY_HEAD - 4),
                        Spot::Number => (x + 2, top + 2, w.min(40), DAY_HEAD - 4),
                        Spot::Bar(row) => (x + 2, top + DAY_HEAD + row * (BAR + 2), w - 4, BAR),
                        Spot::Dot(down) => (x + 2, top + DAY_HEAD + down, w - 4, DOT - 1),
                    }
                })
                .collect()
        }),
    );
    let today_index = (0..period.days).find(|index| period.day(*index) == today);
    let slot = window.slot();
    let first_day = day_number(period.first);
    grid.set_draw(Box::new(move |widget, snapshot, width, height| {
        let line = line_colour(widget, 0.12);
        let day = f64::from(width - left) / 7.0;
        let week_height = f64::from(height) / weeks.max(1) as f64;
        snapshot.save();
        snapshot.translate(&graphene::Point::new(left as f32, 0.0));
        if let Some(index) = today_index {
            let tint = adw::StyleManager::default().accent_color_rgba();
            let tint = gdk::RGBA::new(tint.red(), tint.green(), tint.blue(), 0.06);
            let (week, weekday) = (index / 7, index % 7);
            snapshot.append_color(
                &tint,
                &graphene::Rect::new((weekday as f64 * day) as f32, (week as f64 * week_height) as f32, day as f32, week_height as f32),
            );
        }
        for week in 0..=weeks {
            snapshot.append_color(&line, &graphene::Rect::new(0.0, (week as f64 * week_height) as f32, width as f32, 1.0));
        }
        for index in 0..=7 {
            snapshot.append_color(&line, &graphene::Rect::new((f64::from(index) * day) as f32, 0.0, 1.0, height as f32));
        }
        // The day chosen, while the grid has the focus.
        if let Some((start, _)) = slot.get().filter(|_| widget.has_focus()) {
            let index = day_of(start) - first_day;
            if (0..weeks * 7).contains(&index) {
                let (week, weekday) = (index / 7, index % 7);
                let rect = graphene::Rect::new((weekday as f64 * day) as f32 + 2.0, (week as f64 * week_height) as f32 + 2.0, day as f32 - 4.0, week_height as f32 - 4.0);
                outline(snapshot, rect);
            }
        }
        snapshot.restore();
    }));
    // The room a week has for events follows the window's height: drawn again when that changes by a step, in place.
    {
        let window = window.clone();
        grid.on_resized(move |_, height| {
            let week_height = height / i32::try_from(weeks.max(1)).unwrap_or(1);
            let room = ((week_height - DAY_HEAD).max(0) / ROOM_STEP * ROOM_STEP).max(ROOM_STEP);
            if MONTH_ROOM.with(|rooms| rooms.replace(room)) != room {
                window.redraw();
            }
        });
    }
    let areas = vec![Area { kind: AreaKind::Month, canvas: grid.clone(), period: *period, left }];
    Built {
        widget: parts.page.clone().upcast(),
        buttons,
        continued,
        scroll: None,
        ticking: vec![grid],
        areas,
        scrolled: None,
        period: *period,
        parts: Parts::Month(parts),
        made: std::mem::take(&mut makes.now),
        ending: still_to_end(items, now),
    }
}

/// An event as a row of a list (the agenda, the search's finds): its title, its time and place, its calendar's dot, a
/// clock while a change to it waits to be sent. With `calendar` named, its calendar's name ends the subtitle. The
/// caller says what choosing it does.
pub fn event_row(item: &Item, zone: &TimeZone, calendar: bool) -> adw::ActionRow {
    let subtitle = cera_core::calendar_window::event_line(&item.occurrence, calendar.then_some(item.calendar.name.as_str()), zone, &clock, super::date_names());
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(&title_of(item))).subtitle(glib::markup_escape_text(&subtitle)).activatable(true).build();
    let dot = gtk::Box::builder().valign(gtk::Align::Center).css_classes(["cera-dot"]).build();
    dot.add_css_class(&style::class(&item.calendar.color));
    row.add_prefix(&dot);
    if let Some(mark) = super::marks::mark(item, None) {
        row.add_suffix(&mark);
    }
    if let Some(mark) = super::booking::mark(item, None) {
        row.add_suffix(&mark);
    }
    row.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(&spoken(item, zone))]);
    row
}

/// The agenda, its list drawn anew in the kept scroll: opened with today's heading at the top (the days before it
/// folded into one row above, "Earlier this month: 3 days", which a press unfolds), the place kept while the same
/// month is drawn again (the calendar review's finding 7).
fn agenda_view(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, parts: Option<Parts>, same_period: bool) -> Built {
    let (parts, kept) = match parts {
        Some(Parts::Agenda(parts)) => (parts, same_period),
        _ => {
            // Today's button follows what the scroll shows: dimmed only while today's heading is in sight.
            let parts = ListParts::new(720);
            let weak = window.downgrade();
            parts.scrolled.vadjustment().connect_value_changed(move |_| {
                if let Some(window) = CalendarWindow::upgrade(&weak) {
                    window.follow_today();
                }
            });
            (parts, false)
        }
    };
    if !kept {
        parts.earlier_open.set(false);
    }
    let events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| item.laid).collect();
    let split = cera_calendar::view::agenda_from(agenda(&events, period, today), today);
    let zone = window.zone_of();
    let mut buttons = HashMap::new();
    let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(12).margin_end(12).margin_bottom(24).build();
    let mut today_heading: Option<gtk::Widget> = None;
    let mut day_rows = |into: &gtk::Box, days: Vec<(Date, Vec<usize>)>| {
        for (date, found) in days {
            let heading = if date == today {
                "Today".to_owned()
            } else if Some(date) == today.tomorrow().ok() {
                "Tomorrow".to_owned()
            } else {
                date.strftime("%A %-d %B").to_string()
            };
            let label = gtk::Label::builder().label(&heading).xalign(0.0).css_classes(["cera-agenda-day"]).build();
            if date == today {
                label.add_css_class("today");
                today_heading = Some(label.clone().upcast());
            } else if date < today {
                // A day gone by: its heading in the secondary dim (its titles keep their full strength).
                label.add_css_class("past");
            }
            label.update_property(&[gtk::accessible::Property::Label(&date.strftime("%A %-d %B").to_string())]);
            into.append(&label);
            let rows = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
            if found.is_empty() {
                rows.append(&adw::ActionRow::builder().title("No Events").css_classes(["dimmed"]).build());
            }
            for at in found {
                let item = &items[at];
                let row = event_row(item, &zone, false);
                super::event_menu::attach(window, &row, item);
                let (window, item) = (window.clone(), item.clone());
                row.connect_activated(move |row| window.open_item(&item, row.upcast_ref()));
                buttons.entry(items[at].key()).or_insert_with(|| row.clone().upcast());
                rows.append(&row);
            }
            into.append(&rows);
        }
    };
    let earlier_days = split.earlier.len();
    if earlier_days > 0 {
        // The earlier days, folded: one row says how many, and a press unfolds them where they are.
        let earlier = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(parts.earlier_open.get()).build();
        day_rows(&earlier, split.earlier);
        let row = gtk::Button::builder().label(cera_calendar::view::earlier_words(earlier_days)).css_classes(["flat", "cera-agenda-earlier"]).visible(!parts.earlier_open.get()).build();
        row.set_tooltip_text(Some("Show the earlier days of this month"));
        list.append(&row);
        list.append(&earlier);
        day_rows(&list, split.from);
        parts.today.replace(today_heading.clone());
        {
            let (scrolled, clamp, heading, shown, open) = (parts.scrolled.clone(), parts.clamp.clone(), today_heading.clone(), earlier.clone(), parts.earlier_open.clone());
            row.connect_clicked(move |row| {
                open.set(true);
                // Unfolded, the days above push today's heading down: the scroll follows, so what is read stays put.
                let at = |heading: &Option<gtk::Widget>| heading.as_ref().and_then(|heading| heading.compute_point(&clamp, &graphene::Point::new(0.0, 0.0))).map_or(0.0, |point| f64::from(point.y()));
                let before = at(&heading);
                row.set_visible(false);
                shown.set_visible(true);
                let (adjustment, clamp, heading) = (scrolled.vadjustment(), clamp.clone(), heading.clone());
                scrolled.add_tick_callback(move |_, _| {
                    let after = heading.as_ref().and_then(|heading| heading.compute_point(&clamp, &graphene::Point::new(0.0, 0.0))).map_or(before, |point| f64::from(point.y()));
                    if (after - before).abs() < 1.0 {
                        return glib::ControlFlow::Continue;
                    }
                    adjustment.set_value(adjustment.value() + after - before);
                    glib::ControlFlow::Break
                });
            });
        }
    } else {
        day_rows(&list, split.from);
        parts.today.replace(today_heading.clone());
    }
    let place = parts.scrolled.vadjustment().value();
    parts.clamp.set_child(Some(&list));
    if kept {
        parts.restore(place);
    } else {
        parts.scroll_to(today_heading, 0.0);
    }
    Built {
        widget: parts.scrolled.clone().upcast(),
        buttons,
        continued: Vec::new(),
        scroll: None,
        ticking: Vec::new(),
        areas: Vec::new(),
        scrolled: None,
        period: *period,
        parts: Parts::Agenda(parts),
        made: Made::new(),
        ending: Vec::new(),
    }
}

/// A count of events that do not fit, which opens their day in Day: the all-day row's "2 more", the grid's "+3".
fn more_button(window: &CalendarWindow, date: Date, count: usize, label: &str) -> gtk::Button {
    let more = more_button_drawn(date, count, label);
    let window = window.clone();
    more.connect_clicked(move |_| window.show_day(date));
    more
}

/// A count's button as drawn and named.
fn more_button_drawn(date: Date, count: usize, label: &str) -> gtk::Button {
    let more = gtk::Button::builder().label(label).css_classes(["flat", "cera-more"]).build();
    more.set_tooltip_text(Some(&cera_core::calendar_window::show_day_words(date, super::date_names())));
    say(&more, &more_name(date, count));
    more
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gtk_test::accessible_text;
    use gtk::AccessibleProperty::{Description, Label};

    fn invitation(start: jiff::Zoned, end: jiff::Zoned) -> Item {
        let when = When::Timed { start, end };
        Item {
            user_id: "u".into(),
            calendar: cera_core::calendar::CalendarInfo {
                id: "c".into(),
                name: "Work".into(),
                color: "#273EB2".into(),
                kind: cera_core::calendar::CalendarKind::Mine,
                email: "me@proton.me".into(),
                owner: "me@proton.me".into(),
                shown_at_proton: true,
                member_id: "m".into(),
                description: String::new(),
                writable: true,
                disabled: false,
            },
            whose: None,
            occurrence: cera_core::calendar::EventOccurrence {
                calendar_id: "c".into(),
                uid: None,
                event_id: "e".into(),
                summary: "Design review".into(),
                location: None,
                description: None,
                recurring: false,
                changed_occurrence: false,
                cancelled: false,
                occurrence: cera_calendar::recurrence::Occurrence { moment: cera_calendar::recurrence::Moment::Day(jiff::civil::date(2026, 12, 28)), when: when.clone() },
                organizer: None,
                attendees: Vec::new(),
                invited: Some(cera_core::calendar::Invited { answer: None }),
                link: None,
                conference: false,
                waiting: false,
                sending: false,
                created: 0,
                refused: None,
                booked: None,
            },
            laid: cera_calendar::view::event_of(&when, &TimeZone::UTC),
        }
    }

    /// The hours' grid is as tall as the hours asked for need, keeps the hour at the anchor where it is, and with the
    /// whole day shown ends exactly at the viewport's foot.
    #[test]
    fn the_grid_takes_the_height_the_hours_need_and_keeps_the_anchored_hour() {
        crate::gtk_test::run("the_grid_takes_the_height_the_hours_need_and_keeps_the_anchored_hour", || {
            let (scrolled, grid) = (gtk::ScrolledWindow::new(), Canvas::default());
            grid.set_height(1000);
            scrolled.set_opacity(0.0);
            let adjustment = scrolled.vadjustment();
            adjustment.configure(500.0, 0.0, 1000.0, 10.0, 100.0, 600.0);
            let hour_at = |value: f64, anchor: f64, height: f64| (value + anchor) / height * 24.0;
            let before = hour_at(adjustment.value(), 300.0, 1000.0);
            fit(&scrolled, &grid, 6, Some(300.0));
            assert_eq!(grid.requested_height(), 2400, "six hours in 600 pixels");
            assert!((hour_at(adjustment.value(), 300.0, 2400.0) - before).abs() < 0.01, "the hour at the anchor stays");
            assert_eq!(adjustment.upper(), 2400.0);
            assert_eq!(scrolled.opacity(), 1.0, "shown once it is fitted");
            fit(&scrolled, &grid, 24, None);
            assert_eq!(grid.requested_height(), 600, "the whole day fills the view exactly");
            assert_eq!(adjustment.value(), 0.0, "nothing to scroll, no blank band");
            adjustment.configure(0.0, 0.0, 900.0, 10.0, 100.0, 900.0);
            fit(&scrolled, &grid, 24, None);
            assert_eq!(grid.requested_height(), 900, "a taller window stretches the day with it");
        });
    }

    /// A tile's lines are measured in the grid's font: a title line taller than a time line, and a tall tile's title
    /// wrapped over more than one line, a short one on one line with its start.
    #[test]
    fn a_tiles_lines_follow_its_height_in_the_grids_font() {
        crate::gtk_test::run("a_tiles_lines_follow_its_height_in_the_grids_font", || {
            let canvas = Canvas::default();
            let (title, time) = line_heights(canvas.upcast_ref());
            assert!(title > time && time > 0.0, "{title} {time}");
            assert_eq!(tile_lines(15, 48.0, title, time), 0, "a quarter hour: one line");
            assert!(tile_lines(90, 60.0, title, time) > 1, "an hour and a half at 60 pixels an hour wraps its title");
        });
    }

    /// The grids are groups, which a screen reader names as the focus enters them, not generic widgets it passes over.
    #[test]
    fn the_grids_are_named_groups() {
        crate::gtk_test::run("the_grids_are_named_groups", || {
            let canvas = Canvas::default();
            assert!(gtk::test_accessible_has_role(&canvas, gtk::AccessibleRole::Group));
            canvas.update_property(&[gtk::accessible::Property::Label("Events by the hour")]);
            accessible_text(&canvas, Label, "Events by the hour").expect("the grid's name");
        });
    }

    /// The empty time the arrows chose is said after the grid's name, and goes when none is chosen.
    #[test]
    fn the_time_chosen_is_the_grids_description() {
        crate::gtk_test::run("the_time_chosen_is_the_grids_description", || {
            let day = jiff::civil::date(2026, 12, 28);
            let slot = (start_of(day) + 10 * 60, start_of(day) + 10 * 60 + 30);
            let words = slot_words(slot, false);
            assert_eq!(words, format!("Monday 28 December, {} to {}", clock(Time::constant(10, 0, 0, 0)), clock(Time::constant(10, 30, 0, 0))));
            assert_eq!(slot_words(slot, true), "Monday 28 December", "in Month a day");
            let canvas = Canvas::default();
            describe_chosen(&canvas, Some(&words));
            accessible_text(&canvas, Description, &format!("Chosen: {words}")).expect("the time chosen");
            describe_chosen(&canvas, None);
            assert!(!gtk::test_accessible_has_property(&canvas, Description), "none chosen, none said");
        });
    }

    /// A day's head and Month's day number say the whole day, and "today"; a count of events past the room says what
    /// it counts, not "+3".
    #[test]
    fn days_and_counts_say_their_whole_names() {
        crate::gtk_test::run("days_and_counts_say_their_whole_names", || {
            let (day, today) = (jiff::civil::date(2026, 12, 28), jiff::civil::date(2026, 12, 29));
            let head = day_head_button(day, today);
            assert!(gtk::test_accessible_has_role(&head, gtk::AccessibleRole::Button));
            accessible_text(&head, Label, "Monday 28 December").expect("a day's head");
            assert!(!gtk::test_accessible_has_relation(&head, gtk::AccessibleRelation::LabelledBy), "named by its words, not its label");
            accessible_text(&day_head_button(today, today), Label, "Tuesday 29 December, today").expect("today's head");
            let more = more_button_drawn(day, 3, "+3");
            accessible_text(&more, Label, "3 more events on Monday 28 December").expect("a count");
            accessible_text(&more_button_drawn(day, 1, "1 more"), Label, "1 more event on Monday 28 December").expect("one");
        });
    }

    /// A tile of one line has its time in its own words: after the title in the hours, before it in Month, light and
    /// smaller, dimmed in Soft and never in Vivid, and a title's markup characters are said as written.
    #[test]
    fn a_one_line_tile_carries_its_time_in_its_words() {
        use cera_core::preferences::Colours::{Soft, Vivid};
        let soft = one_line_markup("Standup", "09:30", false, Soft);
        assert!(soft.starts_with("Standup <span ") && soft.contains("alpha=\"80%\"") && soft.ends_with("\u{b7} 09:30</span>"), "{soft}");
        let vivid = one_line_markup("Standup", "09:30", false, Vivid);
        assert!(vivid.contains("alpha=\"100%\""), "the time is never faded on the colour's fill: {vivid}");
        let month = one_line_markup("Standup", "09:30", true, Soft);
        assert!(month.starts_with("<span ") && month.ends_with("</span> Standup"), "{month}");
        let said = one_line_markup("Q&A <b>", "9:30 AM", false, Soft);
        assert!(said.starts_with("Q&amp;A &lt;b&gt; "), "{said}");
        crate::gtk_test::run("a_one_line_tile_carries_its_time_in_its_words", || {
            let label = gtk::Label::new(None);
            label.set_markup(&one_line_markup("Q&A <b>", "9:30 AM", false, Soft));
            assert_eq!(label.text(), "Q&A <b> \u{b7} 9:30 AM");
        });
    }

    /// A day's head says the weekday small and the number large, and is still named by its whole day.
    #[test]
    fn a_days_head_has_a_name_and_a_figure() {
        crate::gtk_test::run("a_days_head_has_a_name_and_a_figure", || {
            let (day, today) = (jiff::civil::date(2026, 12, 29), jiff::civil::date(2026, 12, 29));
            let head = day_head_button(day, today);
            assert!(head.has_css_class("today"));
            let content = head.child().and_then(|child| child.downcast::<gtk::Box>().ok()).expect("a box of two labels");
            let labels: Vec<gtk::Label> = std::iter::successors(content.first_child(), |child| child.next_sibling()).filter_map(|child| child.downcast().ok()).collect();
            assert_eq!(labels.iter().map(|label| label.text().to_string()).collect::<Vec<_>>(), ["Tue", "29"]);
            assert!(labels[0].has_css_class("cera-day-name") && labels[1].has_css_class("cera-day-figure"));
            assert!(!day_head_button(day, day.tomorrow().expect("a day")).has_css_class("today"));
        });
    }

    /// An event's button says its title, time, calendar and state, as its tooltip shows them.
    #[test]
    fn an_event_says_its_title_time_calendar_and_state() {
        crate::gtk_test::run("an_event_says_its_title_time_calendar_and_state", || {
            let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
            let start = jiff::civil::date(2026, 12, 28).at(14, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let end = jiff::civil::date(2026, 12, 28).at(15, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let item = invitation(start, end);
            let said = spoken(&item, &zone);
            assert!(said.starts_with("Design review, "), "{said}");
            assert!(said.ends_with(", Work, invitation not answered"), "{said}");
            let button = gtk::Button::new();
            name_event(&button, &item, &zone);
            accessible_text(&button, Label, &said).expect("the event's name");
            assert_eq!(button.tooltip_text().as_deref(), Some(said.as_str()));
        });
    }

    /// Maybe is marked on the tile by more than its colour: "?" before its time, the `maybe` class's paler fill, and
    /// "you said maybe" to a screen reader; a Yes has none of them.
    #[test]
    fn maybe_is_marked_with_a_question_mark() {
        crate::gtk_test::run("maybe_is_marked_with_a_question_mark", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.views.maybe").build();
            let _ = app.register(gtk::gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            let zone = window.zone_of();
            let start = jiff::civil::date(2026, 12, 28).at(14, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let end = jiff::civil::date(2026, 12, 28).at(15, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let mut item = invitation(start, end);
            item.occurrence.invited = Some(cera_core::calendar::Invited { answer: Some(cera_core::invitations::Answer::Maybe) });
            let words = |button: &gtk::Button| {
                let mut found = Vec::new();
                let mut stack = vec![button.clone().upcast::<gtk::Widget>()];
                while let Some(widget) = stack.pop() {
                    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                        found.push(label.text().to_string());
                    }
                    let mut child = widget.first_child();
                    while let Some(each) = child {
                        child = each.next_sibling();
                        stack.push(each);
                    }
                }
                found
            };
            let tile = event_button(&window, &item, false, false, 1);
            assert!(tile.has_css_class("maybe"));
            assert!(words(&tile).iter().any(|words| words.starts_with("? ")), "{:?}", words(&tile));
            assert!(spoken(&item, &zone).ends_with("you said maybe"));
            let row = dot_row_button(&window, &item);
            assert!(row.has_css_class("maybe") && words(&row).iter().any(|words| words.starts_with("? ")), "{:?}", words(&row));
            item.occurrence.invited = Some(cera_core::calendar::Invited { answer: Some(cera_core::invitations::Answer::Yes) });
            let tile = event_button(&window, &item, false, false, 1);
            assert!(!tile.has_css_class("maybe") && words(&tile).iter().all(|words| !words.starts_with("? ")));
            window.window().close();
        });
    }

    /// A cancelled invitation is not "not answered": its row and its name say it was cancelled (B's D8).
    #[test]
    fn a_cancelled_invitation_is_not_waiting_for_an_answer() {
        crate::gtk_test::run("a_cancelled_invitation_is_not_waiting_for_an_answer", || {
            let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
            let start = jiff::civil::date(2026, 12, 28).at(14, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let end = jiff::civil::date(2026, 12, 28).at(15, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let mut item = invitation(start, end);
            assert!(event_row(&item, &zone, false).subtitle().unwrap_or_default().contains("Invitation, not answered"));
            item.occurrence.cancelled = true;
            let subtitle = event_row(&item, &zone, false).subtitle().unwrap_or_default().to_string();
            assert!(subtitle.ends_with("Cancelled") && !subtitle.contains("not answered"), "{subtitle}");
            let said = spoken(&item, &zone);
            assert!(said.ends_with("cancelled") && !said.contains("not answered"), "{said}");
        });
    }
}
