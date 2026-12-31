//! What the Calendar window shows of a period, worked out in the core so both platforms draw the same (ARCHITECTURE.md,
//! "Calendar"; DESIGN.md, "The Calendar window"): the days a view covers and its title, moving by a period, the mini
//! month's six weeks, and the events of a period laid out: the time grid's blocks side by side or one over another, the all-day row's and
//! each month week's bars with their "3 more", the agenda's days, which days have events, and the year's twelve
//! months with how busy each day is.
//!
//! The windows give the occurrences in the person's zone ([`event_of`]) and draw the rectangles they are given; the
//! layout itself is [`crate::layout`], ported from Proton's web calendar.

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ToSpan as _};

use crate::layout::{self, Event, MINUTES_PER_DAY, Minutes, RowItem};
use crate::recurrence::When;

/// The views of the grid. Agenda is the narrow window's list of days, in place of Week, Month and Year (GNOME
/// Calendar's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum View {
    Day,
    #[default]
    Week,
    Month,
    /// The year's twelve mini months, each day shaded by how many events it holds.
    Year,
    Agenda,
}

impl View {
    /// Its name as it is kept (`cera_core::windows`).
    pub fn name(self) -> &'static str {
        match self {
            View::Day => "day",
            View::Week => "week",
            View::Month => "month",
            View::Year => "year",
            View::Agenda => "agenda",
        }
    }

    /// The view a kept name stands for; none for a name from a newer Cera.
    pub fn from_name(name: &str) -> Option<View> {
        [View::Day, View::Week, View::Month, View::Year, View::Agenda].into_iter().find(|view| view.name() == name)
    }
}

/// Days since 1970-01-01.
pub fn day_number(date: Date) -> i64 {
    i64::from(date.since(Date::constant(1970, 1, 1)).map_or(0, |span| span.get_days()))
}

fn date_of(day: i64) -> Date {
    Date::constant(1970, 1, 1).checked_add(day.days()).unwrap_or(Date::constant(1970, 1, 1))
}

/// A wall-clock time as the layout's minutes.
pub fn minutes_of(at: DateTime) -> Minutes {
    day_number(at.date()) * MINUTES_PER_DAY + i64::from(at.hour()) * 60 + i64::from(at.minute())
}

/// The minute a day starts at.
pub fn start_of(date: Date) -> Minutes {
    day_number(date) * MINUTES_PER_DAY
}

/// An occurrence as the layout sees it, its times shown in `zone`: all-day days as they are written, the same in every
/// zone; a timed event of 24 hours or more goes in the all-day row, as the web calendar shows it.
pub fn event_of(when: &When, zone: &TimeZone) -> Event {
    match when {
        When::AllDay { first, last } => {
            Event { start: start_of(*first), end: start_of(*last.max(first)), all_day: true, all_part_day: false }
        }
        When::Timed { start, end } => {
            let shown_start = minutes_of(start.with_time_zone(zone.clone()).datetime());
            let shown_end = minutes_of(end.with_time_zone(zone.clone()).datetime()).max(shown_start);
            let length = end.timestamp().duration_since(start.timestamp());
            Event { start: shown_start, end: shown_end, all_day: false, all_part_day: length >= SignedDuration::from_hours(24) }
        }
    }
}

/// The first day of the week holding `date`, for weeks starting on `first`.
pub fn week_start(date: Date, first: Weekday) -> Date {
    let back = (i64::from(date.weekday().to_monday_zero_offset()) - i64::from(first.to_monday_zero_offset())).rem_euclid(7);
    date.checked_sub(back.days()).unwrap_or(date)
}

/// The days a view shows: from `first`, `days` of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    pub view: View,
    /// The day it is about: the day shown, a day of the week or month shown.
    pub anchor: Date,
    pub first: Date,
    pub days: i64,
}

impl Period {
    /// The period of `view` holding `anchor`, weeks starting on `week_start`, a week of `week_days` days (7, or 5 for
    /// the working week, Monday to Friday). A month shows its whole weeks; the agenda the month's days; a year its days from 1 January.
    pub fn new(view: View, anchor: Date, week_start_on: Weekday, week_days: i64) -> Self {
        let (first, days) = match view {
            View::Day => (anchor, 1),
            // The working week is Monday to Friday whatever day weeks start on; a Saturday or Sunday is in the week
            // that ends with it.
            View::Week if week_days == 5 => (week_start(anchor, Weekday::Monday), 5),
            View::Week => (week_start(anchor, week_start_on), week_days.clamp(1, 7)),
            View::Month => {
                let first_of_month = anchor.first_of_month();
                let first = week_start(first_of_month, week_start_on);
                let shown = day_number(first_of_month) - day_number(first) + i64::from(anchor.days_in_month());
                (first, (shown + 6) / 7 * 7)
            }
            View::Agenda => (anchor.first_of_month(), i64::from(anchor.days_in_month())),
            View::Year => (Date::constant(anchor.year(), 1, 1), i64::from(anchor.days_in_year())),
        };
        Self { view, anchor, first, days }
    }

    /// The last day shown.
    pub fn last(&self) -> Date {
        date_of(day_number(self.first) + self.days - 1)
    }

    /// The day `index` days into the period.
    pub fn day(&self, index: i64) -> Date {
        date_of(day_number(self.first) + index)
    }

    pub fn contains(&self, date: Date) -> bool {
        self.first <= date && date <= self.last()
    }

    /// How many weeks a month shows.
    pub fn weeks(&self) -> i64 {
        (self.days + 6) / 7
    }

    /// The day the next or the previous period is about: a day, a week, a month or a year on (the day of the month
    /// kept where the next month has it).
    pub fn step(&self, forward: bool) -> Date {
        let sign = if forward { 1 } else { -1 };
        let moved = match self.view {
            View::Day => self.anchor.checked_add(sign.days()),
            View::Week => self.anchor.checked_add((7 * sign).days()),
            View::Month | View::Agenda => self.anchor.checked_add(sign.months()),
            View::Year => self.anchor.checked_add(sign.years()),
        };
        moved.unwrap_or(self.anchor)
    }

    /// Its short title, as the header shows it, in the locale's names (`names`): "Sun 27 Dec", "21 to 27 Dec", "28 Nov
    /// to 4 Dec", "Week 52, 21 to 27 Dec" with `week_numbers`, "December 2026", "2026". A day or week in another year
    /// than `today`'s names its year ("4 to 10 Jan 2027"), one across two years its last ("28 Dec to 3 Jan 2027"); a
    /// month always does. Short so the header's other controls keep their place; [`Self::title`] is the long one.
    pub fn short_title(&self, today: Date, week_numbers: bool, names: &DateNames) -> String {
        let month = |date: Date| names.short_months[month_index(date)].as_str();
        let year = |date: Date| if date.year() == today.year() { String::new() } else { format!(" {}", date.year()) };
        match self.view {
            View::Day => {
                let weekday = &names.short_weekdays[usize::from(self.anchor.weekday().to_monday_zero_offset().unsigned_abs())];
                format!("{weekday} {} {}{}", self.anchor.day(), month(self.anchor), year(self.anchor))
            }
            View::Week => {
                let (first, last) = (self.first, self.last());
                let days = if first.year() != last.year() {
                    format!("{} {} to {} {} {}", first.day(), month(first), last.day(), month(last), last.year())
                } else if first.month() != last.month() {
                    format!("{} {} to {} {}{}", first.day(), month(first), last.day(), month(last), year(last))
                } else {
                    format!("{} to {} {}{}", first.day(), last.day(), month(last), year(last))
                };
                if week_numbers {
                    format!("Week {}, {days}", crate::editing::week_number(self.first, self.days))
                } else {
                    days
                }
            }
            View::Month | View::Agenda => format!("{} {}", names.months[month_index(self.anchor)], self.anchor.year()),
            View::Year => self.anchor.year().to_string(),
        }
    }

    /// The header's title in steps, the longest first, each a shorter way to say the same, for the header to take the
    /// longest that fits (never an ellipsis): "Tuesday 29 December", then "Tue 29 Dec"; "Week 53 · 28 Dec to 3 Jan", then
    /// "28 Dec to 3 Jan", then "Week 53"; "December 2026", then "Dec 2026"; "2026". A year is named where it is not
    /// `today`'s (the last one across two years); `week_numbers` off leaves no week number.
    pub fn title_steps(&self, today: Date, week_numbers: bool, names: &DateNames) -> Vec<String> {
        let month = |date: Date| names.short_months[month_index(date)].as_str();
        let full = |date: Date| names.months[month_index(date)].as_str();
        let weekday = |date: Date| names.short_weekdays[usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())].clone();
        let year = |date: Date| if date.year() == today.year() { String::new() } else { format!(" {}", date.year()) };
        let mut steps = Vec::new();
        match self.view {
            View::Day => {
                let day = self.anchor;
                steps.push(format!("{} {} {}{}", names.weekday(day), day.day(), full(day), year(day)));
                steps.push(format!("{} {} {}{}", weekday(day), day.day(), month(day), year(day)));
            }
            View::Week => {
                let (first, last) = (self.first, self.last());
                let days = if first.year() != last.year() {
                    format!("{} {} to {} {} {}", first.day(), month(first), last.day(), month(last), last.year())
                } else if first.month() != last.month() {
                    format!("{} {} to {} {}{}", first.day(), month(first), last.day(), month(last), year(last))
                } else {
                    format!("{} to {} {}{}", first.day(), last.day(), month(last), year(last))
                };
                if week_numbers {
                    let number = crate::editing::week_number(self.first, self.days);
                    steps.push(format!("Week {number} · {days}"));
                    steps.push(days);
                    steps.push(format!("Week {number}"));
                } else {
                    steps.push(days);
                }
            }
            View::Month | View::Agenda => {
                steps.push(format!("{} {}", full(self.anchor), self.anchor.year()));
                steps.push(format!("{} {}", month(self.anchor), self.anchor.year()));
            }
            View::Year => steps.push(self.anchor.year().to_string()),
        }
        steps.dedup();
        steps
    }

    /// Its title, as the header shows it: "Sunday 27 December 2026", "Week 52, December 2026" (or with
    /// `week_numbers` off "December 2026"), "December 2026", "2026". A week over two months names both; its number is the
    /// web calendar's ([`crate::editing::week_number`]).
    pub fn title(&self, week_numbers: bool, names: &DateNames) -> String {
        match self.view {
            View::Day => names.day_in_full(self.anchor, true),
            View::Week => {
                let (first, last) = (self.first, self.last());
                let number = crate::editing::week_number(self.first, self.days);
                let (first_month, last_month) = (names.month(first), names.month(last));
                let months = if (first.year(), first.month()) == (last.year(), last.month()) {
                    format!("{first_month} {}", first.year())
                } else if first.year() == last.year() {
                    format!("{first_month} and {last_month} {}", last.year())
                } else {
                    format!("{first_month} {} and {last_month} {}", first.year(), last.year())
                };
                if week_numbers { format!("Week {number}, {months}") } else { months }
            }
            View::Month | View::Agenda => format!("{} {}", names.month(self.anchor), self.anchor.year()),
            View::Year => self.anchor.year().to_string(),
        }
    }
}

/// The month and weekday names a title is written with, in the person's locale: the platform gives them (GNOME from
/// the C library's `LC_TIME`, the Mac from its date formatter), English by default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateNames {
    /// January first.
    pub months: [String; 12],
    pub short_months: [String; 12],
    /// Monday first.
    pub short_weekdays: [String; 7],
    /// Monday first, in full.
    pub weekdays: [String; 7],
}

impl DateNames {
    /// The month's name in full, January 0 (`month` is a date's month, 1 to 12).
    #[must_use]
    pub fn month(&self, date: Date) -> &str {
        &self.months[month_index(date)]
    }

    /// The weekday's name in full.
    #[must_use]
    pub fn weekday(&self, date: Date) -> &str {
        &self.weekdays[usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())]
    }

    /// The weekday's name in full, for a weekday with no date.
    #[must_use]
    pub fn weekday_name(&self, day: Weekday) -> &str {
        &self.weekdays[usize::from(day.to_monday_zero_offset().unsigned_abs())]
    }

    /// The day short, "Mon 28 Dec", and with its year ("Mon 28 Dec 2026") when `year`.
    #[must_use]
    pub fn short_day(&self, date: Date, year: bool) -> String {
        let weekday = &self.short_weekdays[usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())];
        let base = format!("{weekday} {} {}", date.day(), self.short_months[month_index(date)]);
        if year { format!("{base} {}", date.year()) } else { base }
    }

    /// The day with its weekday, "Monday 28 December", and its year ("Monday 28 December 2026") when `year`.
    #[must_use]
    pub fn day_in_full(&self, date: Date, year: bool) -> String {
        let base = format!("{} {} {}", self.weekday(date), date.day(), self.month(date));
        if year { format!("{base} {}", date.year()) } else { base }
    }
}

impl Default for DateNames {
    fn default() -> Self {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        let months = names(&["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]);
        let short_months = names(&["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]);
        let short_weekdays = names(&["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]);
        let weekdays = names(&["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]);
        Self {
            weekdays: weekdays.try_into().unwrap_or_default(),
            months: months.try_into().unwrap_or_default(),
            short_months: short_months.try_into().unwrap_or_default(),
            short_weekdays: short_weekdays.try_into().unwrap_or_default(),
        }
    }
}

/// A date's month as an index into [`DateNames`]' months, January 0.
fn month_index(date: Date) -> usize {
    usize::from(date.month().unsigned_abs()) - 1
}

/// The mini month's six weeks for the month holding `date`: always six, so it keeps its size.
pub fn mini_month(date: Date, week_start_on: Weekday) -> Period {
    let first = week_start(date.first_of_month(), week_start_on);
    Period { view: View::Month, anchor: date, first, days: 42 }
}

/// The year's twelve months, January first, each as the Month view lays it out (its whole weeks, so a month shows
/// four to six rows), for the year `year` holds.
pub fn year_months(year: &Period, week_start_on: Weekday) -> Vec<Period> {
    (1..=12)
        .map(|month| Period::new(View::Month, Date::constant(year.anchor.year(), month, 1), week_start_on, 7))
        .collect()
}

/// For each day of `period`, how many events touch it: the year's shading ([`heat`]).
pub fn day_counts(events: &[Event], period: &Period) -> Vec<usize> {
    let mut counts = vec![0; usize::try_from(period.days).unwrap_or(0)];
    let (first, last) = (day_number(period.first), day_number(period.last()));
    for event in events {
        let begins = layout::day_of(event.start);
        // An event ending at midnight is not on the day it ends (`touches`).
        let ends = if event.all_day || event.end <= event.start { layout::day_of(event.end) } else { layout::day_of(event.end - 1) };
        for day in begins.max(first)..=ends.min(last) {
            if touches(event, date_of(day)) {
                counts[(day - first) as usize] += 1;
            }
        }
    }
    counts
}

/// How strongly a day with `count` events is shaded in the year: 0 for none, then 1 (one event), 2 (two or three) and
/// 3 (four or more). The same on both platforms.
pub fn heat(count: usize) -> u8 {
    match count {
        0 => 0,
        1 => 1,
        2 | 3 => 2,
        _ => 3,
    }
}

/// The events in the order Proton's web calendar lays them out ([`layout::sort_events`]), as their places in `events`.
pub fn ordered(events: &[Event]) -> Vec<usize> {
    let mut sorted: Vec<(Event, usize)> = events.iter().copied().zip(0..).collect();
    layout::sort_by(&mut sorted, |(event, _)| *event);
    sorted.into_iter().map(|(_, index)| index).collect()
}

/// One event in the time grid of a day: its minutes into the day, its part of the day's width, and how deep it sits
/// over other events ([`layout::stack`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    /// Its place in the events given.
    pub event: usize,
    /// The day's place in the period.
    pub day: usize,
    pub start: Minutes,
    pub end: Minutes,
    /// Its left edge and width, as fractions of the day's width.
    pub left: f64,
    pub width: f64,
    /// 0 on the ground; more when drawn over an earlier event, set off from it by an edge of the ground's colour.
    pub depth: usize,
    /// Where the first event drawn over it starts, in minutes into the day: its title wraps only above that.
    pub covered_from: Option<Minutes>,
}

/// The events a day of the time grid shows side by side at most, in Week: a busier hour shows three and "+N" in the
/// fourth, which opens the day (Day shows them all).
pub const GRID_COLUMNS: usize = 4;

/// The rows the all-day row shows at most; the rest of a day's are its "N more", which opens the day.
pub const ALL_DAY_ROWS: usize = 3;

/// Events of a day in the time grid that do not fit its columns ([`GRID_COLUMNS`]): `count` of them, over the minutes
/// `start..end`, in the last column of those side by side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridMore {
    /// The day's place in the period.
    pub day: usize,
    pub start: Minutes,
    pub end: Minutes,
    pub count: usize,
    /// Its left edge and width, as fractions of the day's width.
    pub left: f64,
    pub width: f64,
    pub depth: usize,
}

/// One thing in a row of days: an event's bar over some days, or a day's "3 more".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strip {
    /// The event at `event` in row `row`, over the days `first..end` of the row.
    Bar { event: usize, row: usize, first: usize, end: usize },
    /// `count` events of the day that do not fit.
    More { day: usize, count: usize },
}

/// A row of days laid out: what to draw in reading order, and how many rows its events take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub strips: Vec<Strip>,
    pub rows: usize,
}

/// Day and Week laid out: the all-day row (every event that lasts all day or 24 hours or more, in at most
/// [`ALL_DAY_ROWS`] rows and a row of "N more") and the time grid's blocks, in reading order: events that start
/// together side by side (in Week at most [`GRID_COLUMNS`] of them, the rest in `more`), a later one over an earlier
/// one ([`layout::stack`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DaysLayout {
    pub all_day: Row,
    pub blocks: Vec<Block>,
    pub more: Vec<GridMore>,
}

fn over_days(event: &Event) -> bool {
    event.all_day || event.all_part_day
}

/// Lays out a row of days from `first` (`days` of them) holding `events` (in [`ordered`]'s order, as their places),
/// in at most `visible` rows.
fn row_of(events: &[Event], order: &[usize], first: Date, days: i64, visible: usize) -> Row {
    let row_events: Vec<Event> = order.iter().map(|at| events[*at]).collect();
    let spans = layout::split_day_events_in_row(&row_events, start_of(first), start_of(date_of(day_number(first) + days - 1)));
    let laid = layout::lay_out_day_row(&spans, visible);
    let index = |at: i64| usize::try_from(at).unwrap_or(0);
    let strips = laid
        .items
        .into_iter()
        .map(|item| match item {
            RowItem::Event { span, row, start, end } => {
                Strip::Bar { event: order[spans[span].index], row, first: index(start), end: index(end) }
            }
            RowItem::More { day, count } => Strip::More { day: index(day), count },
        })
        .collect();
    Row { strips, rows: laid.rows_needed }
}

/// The Day or Week view of `period` with `events`, the time grid drawn so its shortest tile takes `least` minutes
/// (`cera_core::calendar_zoom::least_minutes` at the zoom shown; [`layout::MIN_DURATION`] when not known): an event
/// counts as tall as it is drawn.
pub fn lay_out_days(events: &[Event], period: &Period, least: Minutes) -> DaysLayout {
    let order = ordered(events);
    let (long, short): (Vec<usize>, Vec<usize>) = order.iter().partition(|at| over_days(&events[**at]));
    let mut all_day = row_of(events, &long, period.first, period.days, ALL_DAY_ROWS);
    // The rows shown, and one for the "N more" (or the one event shown in its place).
    all_day.rows = all_day.rows.min(ALL_DAY_ROWS + 1);
    let grid: Vec<Event> = short.iter().map(|at| events[*at]).collect();
    let first = day_number(period.first);
    let per_day = layout::split_time_grid_per_day(&grid, start_of(period.first), start_of(period.last()));
    let mut blocks = Vec::new();
    let mut more = Vec::new();
    // Day has the room for every column; Week's days do not.
    let max = if period.days > 1 { GRID_COLUMNS } else { usize::MAX };
    for (day, spans) in per_day {
        let day = usize::try_from(day - first).unwrap_or(0);
        let times: Vec<(i64, i64)> = spans.iter().map(|span| (span.start, span.end)).collect();
        let stacked = layout::stack(&times, least, max);
        for (span, tile) in spans.iter().zip(stacked.tiles) {
            let Some(tile) = tile else { continue };
            blocks.push(Block {
                event: short[span.index],
                day,
                start: span.start,
                end: span.end,
                left: tile.left,
                width: tile.width,
                depth: tile.depth,
                covered_from: tile.covered_from,
            });
        }
        more.extend(stacked.hidden.into_iter().map(|hidden| GridMore {
            day,
            start: hidden.start,
            end: hidden.end,
            count: hidden.count,
            left: hidden.left,
            width: hidden.width,
            depth: hidden.depth,
        }));
    }
    DaysLayout { all_day, blocks, more }
}

/// Whether `event` has ended at `now` (an all-day event once its last day is over): drawn quieter in Day, Week and
/// Month (DESIGN.md, "The event on the grid"; the calendar review's finding 3).
pub fn has_ended(event: &Event, now: Minutes) -> bool {
    if event.all_day {
        return layout::day_of(event.end) < layout::day_of(now);
    }
    event.end <= now
}

/// The Month view of `period`, week by week, every event a bar, each week in at most `visible` rows with the rest
/// counted in its days' "3 more" (the bars of [`lay_out_month`], which also lays out the timed events as dot rows).
pub fn lay_out_weeks(events: &[Event], period: &Period, visible: usize) -> Vec<Row> {
    let order = ordered(events);
    (0..period.weeks()).map(|week| row_of(events, &order, period.day(week * 7), 7, visible)).collect()
}

/// The room Month's weeks have for events, in the platform's own unit (points or pixels): what is under a day's number
/// in a week, the height of a bar's row and of a dot row (each with its gap).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonthSizes {
    pub room: f64,
    pub bar: f64,
    pub dot: f64,
}

/// One day of a Month week below its bars: where its dot rows begin, the timed events shown there in order, and how
/// many more there are than fit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DayDots {
    /// Under the day's number, in [`MonthSizes`]' unit: the day's own bars (and its "N more" of bars) come before.
    pub top: f64,
    /// The timed events shown, as their places in the events given, by start.
    pub shown: Vec<usize>,
    /// How many more timed events the day has (a "3 more" that opens the day; it takes the last row).
    pub more: usize,
}

/// A Month week: the bars of all-day and several-day events (a "N more" of its own where they overflow) and, per day,
/// the timed events as dot rows below them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonthWeek {
    pub bars: Row,
    pub days: Vec<DayDots>,
}

/// The Month view of `period`, week by week (the calendar review's finding 5): an all-day or several-day event is a
/// bar across its days, at most as many rows as leave one dot row under them, the overflow counted in the day's "3
/// more"; a timed event is a **dot row** in its day below its bars, about twice as many to a day as bars, the ones that
/// do not fit counted in the day's last row (or all of them, where not one row fits). `sizes` is what a week has.
pub fn lay_out_month(events: &[Event], period: &Period, sizes: MonthSizes) -> Vec<MonthWeek> {
    let order = ordered(events);
    let (long, short): (Vec<usize>, Vec<usize>) = order.iter().partition(|at| over_days(&events[**at]));
    // Rows of bars that leave one dot row (and one row for the "N more").
    let bar_rows = (((sizes.room - sizes.dot) / sizes.bar).floor().max(1.0) as usize).max(1);
    (0..period.weeks())
        .map(|week| {
            let first = period.day(week * 7);
            let needed = row_of(events, &long, first, 7, usize::MAX / 2).rows;
            // The bars' rows, and when they overflow one row less, for their "N more".
            let visible = if needed <= bar_rows { needed } else { bar_rows.saturating_sub(1).max(1) };
            let mut bars = row_of(events, &long, first, 7, visible);
            let mut used = [0usize; 7];
            for strip in &mut bars.strips {
                match strip {
                    Strip::Bar { row, first, end, .. } => {
                        *row = (*row).min(visible);
                        for day in used.iter_mut().take(*end).skip(*first) {
                            *day = (*day).max(*row + 1);
                        }
                    }
                    Strip::More { day, .. } => used[*day] = used[*day].max(visible + 1),
                }
            }
            let days = (0..7)
                .map(|day| {
                    let date = period.day(week * 7 + day as i64);
                    let found: Vec<usize> = short.iter().copied().filter(|at| touches(&events[*at], date)).collect();
                    let top = used[day] as f64 * sizes.bar;
                    let fit = ((sizes.room - top) / sizes.dot).floor().max(0.0) as usize;
                    let (shown, more) = if found.len() <= fit {
                        (found, 0)
                    } else {
                        let keep = fit.saturating_sub(1);
                        (found[..keep].to_vec(), found.len() - keep)
                    };
                    DayDots { top, shown, more }
                })
                .collect();
            MonthWeek { bars, days }
        })
        .collect()
}

/// Whether `event` touches `date`: an all-day event on its days, a timed one from its start's day to its end's (one
/// ending at midnight not on the day it ends).
fn touches(event: &Event, date: Date) -> bool {
    let (day, start) = (day_number(date), start_of(date));
    if event.all_day {
        return layout::day_of(event.start) <= day && day <= layout::day_of(event.end);
    }
    event.start < start + MINUTES_PER_DAY && (event.end > start || (event.start == event.end && layout::day_of(event.start) == day))
}

/// The agenda: each day of `period` with events, its events in order (all-day first, then by start), and `today`
/// always, so the list says where now is.
pub fn agenda(events: &[Event], period: &Period, today: Date) -> Vec<(Date, Vec<usize>)> {
    let order = ordered(events);
    (0..period.days)
        .map(|index| period.day(index))
        .filter_map(|date| {
            let mut found: Vec<usize> = order.iter().copied().filter(|at| touches(&events[*at], date)).collect();
            found.sort_by_key(|at| !events[*at].all_day);
            (!found.is_empty() || date == today).then_some((date, found))
        })
        .collect()
}

/// The agenda as the narrow window shows it (the calendar review's finding 7): when the month holds `today`, the days
/// before it are set apart as `earlier`, folded into one row ([`earlier_words`]), and the list opens with today's
/// heading at its top; a month that does not hold today has no earlier days and opens at its first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgendaFrom {
    pub earlier: Vec<(Date, Vec<usize>)>,
    pub from: Vec<(Date, Vec<usize>)>,
}

/// `days` (from [`agenda`]) split at `today`: those before it, and today with those after.
pub fn agenda_from(days: Vec<(Date, Vec<usize>)>, today: Date) -> AgendaFrom {
    let (earlier, from): (Vec<_>, Vec<_>) = if days.iter().any(|(date, _)| *date == today) {
        days.into_iter().partition(|(date, _)| *date < today)
    } else {
        (Vec::new(), days)
    };
    AgendaFrom { earlier, from }
}

/// The row that folds the agenda's earlier days: "Earlier this month: 3 days".
pub fn earlier_words(days: usize) -> String {
    format!("Earlier this month: {days} {}", if days == 1 { "day" } else { "days" })
}

/// For each day of `period`, whether an event touches it: the mini month's dots.
pub fn busy_days(events: &[Event], period: &Period) -> Vec<bool> {
    (0..period.days).map(|index| period.day(index)).map(|date| events.iter().any(|event| touches(event, date))).collect()
}

/// Which of two occurrences of an event to show where one stands for it (Go To's row): one not yet over before one
/// that is, the earlier of two to come, the later of two past. Each is its start and end; `now` the minute it is.
pub fn shows_instead(kept: (Minutes, Minutes), new: (Minutes, Minutes), now: Minutes) -> bool {
    match (kept.1 >= now, new.1 >= now) {
        (true, true) => new.0 < kept.0,
        (false, true) => true,
        (true, false) => false,
        (false, false) => new.0 > kept.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn timed(day: Date, from: (i8, i8), to: (i8, i8)) -> Event {
        Event {
            start: minutes_of(day.at(from.0, from.1, 0, 0)),
            end: minutes_of(day.at(to.0, to.1, 0, 0)),
            all_day: false,
            all_part_day: false,
        }
    }

    fn whole(first: Date, last: Date) -> Event {
        Event { start: start_of(first), end: start_of(last), all_day: true, all_part_day: false }
    }

    /// The header's title shortens in steps, never to an ellipsis (maintainer, 2026-12-29).
    #[test]
    fn the_title_shortens_in_steps() {
        let names = DateNames::default();
        let today = date(2026, 12, 29);
        let week = Period::new(View::Week, date(2026, 12, 29), Weekday::Monday, 7);
        assert_eq!(week.title_steps(today, true, &names), ["Week 53 · 28 Dec to 3 Jan 2027", "28 Dec to 3 Jan 2027", "Week 53"]);
        assert_eq!(week.title_steps(today, false, &names), ["28 Dec to 3 Jan 2027"]);
        let inside = Period::new(View::Week, date(2026, 12, 8), Weekday::Monday, 7);
        assert_eq!(inside.title_steps(today, true, &names), ["Week 50 · 7 to 13 Dec", "7 to 13 Dec", "Week 50"]);
        let day = Period::new(View::Day, today, Weekday::Monday, 7);
        assert_eq!(day.title_steps(today, true, &names), ["Tuesday 29 December", "Tue 29 Dec"]);
        let month = Period::new(View::Month, today, Weekday::Monday, 7);
        assert_eq!(month.title_steps(today, true, &names), ["December 2026", "Dec 2026"]);
        assert_eq!(Period::new(View::Year, today, Weekday::Monday, 7).title_steps(today, true, &names), ["2026"]);
    }

    /// The header's short title: a week as its days and month ("5 to 11 Dec"), across months both, across years its last
    /// year, another year than today's named; in the locale's names where the platform gives them.
    #[test]
    fn short_titles_name_the_days_in_the_locales_months() {
        let names = DateNames::default();
        let today = date(2026, 12, 9);
        let week = |day: Date, numbers: bool| Period::new(View::Week, day, Weekday::Monday, 7).short_title(today, numbers, &names);
        assert_eq!(week(date(2026, 12, 9), false), "7 to 13 Dec");
        assert_eq!(week(date(2026, 12, 9), true), "Week 50, 7 to 13 Dec");
        assert_eq!(week(date(2026, 12, 1), false), "30 Nov to 6 Dec", "across two months");
        assert_eq!(week(date(2026, 12, 30), true), "Week 53, 28 Dec to 3 Jan 2027", "across two years, the last named");
        assert_eq!(week(date(2026, 12, 30), false), "28 Dec to 3 Jan 2027", "across two years without a number");
        assert_eq!(week(date(2027, 1, 6), false), "4 to 10 Jan 2027", "another year than today's");
        let working = Period::new(View::Week, date(2026, 12, 9), Weekday::Monday, 5).short_title(today, false, &names);
        assert_eq!(working, "7 to 11 Dec", "five days");
        let sunday = Period::new(View::Week, date(2026, 12, 9), Weekday::Sunday, 7);
        assert_eq!(sunday.short_title(today, false, &names), "6 to 12 Dec", "a week from Sunday");
        assert_eq!(sunday.short_title(today, true, &names), "Week 50, 6 to 12 Dec", "a numbered week from Sunday");

        let day = |day: Date| Period::new(View::Day, day, Weekday::Monday, 7).short_title(today, true, &names);
        assert_eq!(day(today), "Wed 9 Dec", "today");
        assert_eq!(day(date(2026, 12, 27)), "Sun 27 Dec", "another day");
        assert_eq!(day(date(2027, 1, 4)), "Mon 4 Jan 2027");
        assert_eq!(Period::new(View::Month, today, Weekday::Monday, 7).short_title(today, true, &names), "December 2026");
        let month = Period::new(View::Month, date(2027, 1, 4), Weekday::Monday, 7);
        assert_eq!(month.short_title(today, true, &names), "January 2027", "a month always names its year");
        assert_eq!(Period::new(View::Agenda, today, Weekday::Monday, 7).short_title(today, false, &names), "December 2026");
        assert_eq!(Period::new(View::Year, today, Weekday::Monday, 7).short_title(today, false, &names), "2026");

        // Danish, as the C library's `da_DK` names them.
        let mut danish = DateNames::default();
        danish.months[0] = "januar".to_owned();
        danish.months[11] = "december".to_owned();
        danish.short_months[0] = "jan".to_owned();
        danish.short_months[10] = "nov".to_owned();
        danish.short_months[11] = "dec".to_owned();
        danish.short_weekdays[0] = "man".to_owned();
        danish.short_weekdays[2] = "ons".to_owned();
        danish.short_weekdays[6] = "søn".to_owned();
        let week = |day: Date, numbers: bool| {
            Period::new(View::Week, day, Weekday::Monday, 7).short_title(today, numbers, &danish)
        };
        assert_eq!(week(date(2026, 12, 9), false), "7 to 13 dec");
        assert_eq!(week(date(2026, 12, 9), true), "Week 50, 7 to 13 dec");
        assert_eq!(week(date(2026, 12, 1), false), "30 nov to 6 dec", "across two months");
        assert_eq!(week(date(2026, 12, 30), true), "Week 53, 28 dec to 3 jan 2027", "across two years");
        assert_eq!(week(date(2026, 12, 30), false), "28 dec to 3 jan 2027", "across two years without a number");
        assert_eq!(week(date(2027, 1, 6), false), "4 to 10 jan 2027", "another year than today's");
        let working = Period::new(View::Week, date(2026, 12, 9), Weekday::Monday, 5);
        assert_eq!(working.short_title(today, false, &danish), "7 to 11 dec", "five days");
        let sunday = Period::new(View::Week, date(2026, 12, 9), Weekday::Sunday, 7);
        assert_eq!(sunday.short_title(today, false, &danish), "6 to 12 dec", "a week from Sunday");
        assert_eq!(sunday.short_title(today, true, &danish), "Week 50, 6 to 12 dec");

        let day = |day: Date| Period::new(View::Day, day, Weekday::Monday, 7).short_title(today, true, &danish);
        assert_eq!(day(today), "ons 9 dec", "today");
        assert_eq!(day(date(2026, 12, 27)), "søn 27 dec", "another day");
        assert_eq!(day(date(2027, 1, 4)), "man 4 jan 2027");
        assert_eq!(Period::new(View::Month, today, Weekday::Monday, 7).short_title(today, false, &danish), "december 2026");
        assert_eq!(
            Period::new(View::Month, date(2027, 1, 4), Weekday::Monday, 7).short_title(today, false, &danish),
            "januar 2027",
            "a month always names its year"
        );
        assert_eq!(Period::new(View::Agenda, today, Weekday::Monday, 7).short_title(today, false, &danish), "december 2026");
    }

    #[test]
    fn the_long_title_and_the_full_names_are_written_in_the_locales_words() {
        let mut danish = DateNames::default();
        danish.months[0] = "januar".to_owned();
        danish.months[11] = "december".to_owned();
        danish.weekdays[6] = "søndag".to_owned();
        danish.weekdays[0] = "mandag".to_owned();
        let week = |day: Date| Period::new(View::Week, day, Weekday::Monday, 7);
        assert_eq!(week(date(2026, 12, 27)).title(true, &danish), "Week 52, december 2026");
        assert_eq!(week(date(2026, 12, 30)).title(false, &danish), "december 2026 and januar 2027", "a week over two years");
        assert_eq!(Period::new(View::Day, date(2026, 12, 27), Weekday::Monday, 7).title(true, &danish), "søndag 27 december 2026");
        assert_eq!(Period::new(View::Month, date(2027, 1, 4), Weekday::Monday, 7).title(true, &danish), "januar 2027");
        let steps = Period::new(View::Day, date(2026, 12, 28), Weekday::Monday, 7).title_steps(date(2026, 12, 9), true, &danish);
        assert_eq!(steps[0], "mandag 28 december", "the longest step's weekday is in full, in the locale's word");
        assert_eq!(danish.day_in_full(date(2026, 12, 28), false), "mandag 28 december");
        assert_eq!(danish.day_in_full(date(2027, 1, 3), true), "søndag 3 januar 2027");
        assert_eq!(danish.day_in_full(date(2026, 12, 29), false), "Tuesday 29 december", "a weekday the platform did not name stays English");
    }

    #[test]
    fn periods_cover_their_days_and_step() {
        let sunday = date(2026, 12, 27);
        let week = Period::new(View::Week, sunday, Weekday::Monday, 7);
        assert_eq!((week.first, week.last()), (date(2026, 12, 21), sunday));
        assert_eq!(week.title(true, &DateNames::default()), "Week 52, December 2026");
        assert_eq!(week.title(false, &DateNames::default()), "December 2026", "no number with week numbers off");
        assert_eq!(Period::new(View::Week, sunday, Weekday::Sunday, 7).first, sunday, "a week from Sunday");
        let working = Period::new(View::Week, sunday, Weekday::Monday, 5);
        assert_eq!(working.last(), date(2026, 12, 25));
        let next = Period::new(View::Week, week.step(true), Weekday::Monday, 7);
        assert_eq!(next.first, date(2026, 12, 28));
        assert_eq!(next.title(true, &DateNames::default()), "Week 53, December 2026 and January 2027");

        let month = Period::new(View::Month, sunday, Weekday::Monday, 7);
        assert_eq!((month.first, month.last(), month.weeks()), (date(2026, 11, 30), date(2027, 1, 3), 5));
        assert_eq!(month.title(true, &DateNames::default()), "December 2026");
        assert_eq!(Period::new(View::Month, date(2026, 1, 31), Weekday::Monday, 7).step(true), date(2026, 2, 28));
        let day = Period::new(View::Day, sunday, Weekday::Monday, 7);
        assert_eq!(day.title(true, &DateNames::default()), "Sunday 27 December 2026");
        assert_eq!(day.step(false), date(2026, 12, 26));
        let agenda = Period::new(View::Agenda, sunday, Weekday::Monday, 7);
        assert_eq!((agenda.first, agenda.days), (date(2026, 12, 1), 31));
        let mini = mini_month(sunday, Weekday::Monday);
        assert_eq!((mini.first, mini.days), (date(2026, 11, 30), 42));
    }

    #[test]
    fn a_year_covers_its_days_and_steps_by_a_year() {
        let year = Period::new(View::Year, date(2028, 6, 15), Weekday::Monday, 7);
        assert_eq!((year.first, year.last(), year.days), (date(2028, 1, 1), date(2028, 12, 31), 366), "a leap year");
        assert_eq!(year.title(true, &DateNames::default()), "2028");
        assert_eq!(year.step(true), date(2029, 6, 15));
        assert_eq!(Period::new(View::Year, date(2028, 2, 29), Weekday::Monday, 7).step(true), date(2029, 2, 28));
        assert_eq!(Period::new(View::Year, date(2027, 1, 1), Weekday::Monday, 7).days, 365);
        let months = year_months(&year, Weekday::Monday);
        assert_eq!(months.len(), 12);
        assert_eq!(months[1].first, date(2028, 1, 31), "February 2028 starts in the week of Monday 31 January");
        assert_eq!(months[1].anchor, date(2028, 2, 1));
        assert!(months.iter().all(|month| (4..=6).contains(&month.weeks())));
    }

    #[test]
    fn the_year_counts_events_by_day_and_shades_them() {
        let year = Period::new(View::Year, date(2027, 3, 5), Weekday::Monday, 7);
        let events = [
            timed(date(2027, 3, 5), (9, 0), (10, 0)),
            timed(date(2027, 3, 5), (11, 0), (12, 0)),
            whole(date(2027, 3, 5), date(2027, 3, 6)),
            Event { start: minutes_of(date(2027, 3, 7).at(22, 0, 0, 0)), end: start_of(date(2027, 3, 8)), all_day: false, all_part_day: false },
            timed(date(2026, 12, 31), (23, 0), (23, 30)),
            whole(date(2027, 12, 31), date(2028, 1, 2)),
        ];
        let counts = day_counts(&events, &year);
        let on = |day: Date| counts[(day_number(day) - day_number(year.first)) as usize];
        assert_eq!((on(date(2027, 3, 5)), on(date(2027, 3, 6))), (3, 1), "an all-day event on each of its days");
        assert_eq!((on(date(2027, 3, 7)), on(date(2027, 3, 8))), (1, 0), "not on the day it ends at midnight");
        assert_eq!(on(date(2027, 1, 1)), 0, "the year before is not counted");
        assert_eq!(on(date(2027, 12, 31)), 1, "a long event is counted as far as the year goes");
        assert_eq!(counts.iter().sum::<usize>(), 6);
        assert_eq!([0, 1, 2, 3, 4, 40].map(heat), [0, 1, 2, 2, 3, 3]);
    }

    #[test]
    fn an_occurrence_is_shown_in_the_persons_zone() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let start = date(2026, 12, 28).at(9, 0, 0, 0).in_tz("UTC").expect("a time");
        let end = date(2026, 12, 28).at(10, 30, 0, 0).in_tz("UTC").expect("a time");
        let event = event_of(&When::Timed { start, end }, &zone);
        assert_eq!(event, timed(date(2026, 12, 28), (10, 0), (11, 30)));
        let long_start = date(2026, 12, 28).at(12, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time");
        let long = event_of(&When::Timed { end: long_start.checked_add(25.hours()).expect("later"), start: long_start }, &zone);
        assert!(long.all_part_day, "a day or more goes in the all-day row");
        let days = event_of(&When::AllDay { first: date(2026, 12, 24), last: date(2026, 12, 26) }, &zone);
        assert_eq!(days, whole(date(2026, 12, 24), date(2026, 12, 26)));
    }

    #[test]
    fn a_week_lays_overlapping_events_side_by_side_and_long_ones_in_the_all_day_row() {
        let period = Period::new(View::Week, date(2026, 12, 28), Weekday::Monday, 7);
        let monday = date(2026, 12, 28);
        let events = [
            timed(monday, (10, 0), (11, 0)),
            whole(date(2026, 12, 29), date(2026, 12, 30)),
            timed(monday, (10, 20), (12, 0)),
            timed(date(2026, 12, 31), (23, 0), (23, 30)),
        ];
        let laid = lay_out_days(&events, &period, layout::MIN_DURATION);
        assert_eq!(laid.all_day.strips, [Strip::Bar { event: 1, row: 0, first: 1, end: 3 }]);
        assert_eq!(laid.all_day.rows, 1);
        let block = |event: usize| laid.blocks.iter().find(|block| block.event == event).copied().expect("laid out");
        assert_eq!((block(0).day, block(0).left, block(0).width, block(0).depth), (0, 0.0, 0.5, 0));
        assert_eq!((block(2).left, block(2).width, block(2).start, block(2).end), (0.5, 0.5, 10 * 60 + 20, 12 * 60));
        assert_eq!((block(3).day, block(3).left, block(3).width), (3, 0.0, 1.0));
    }

    /// The calendar review's Wednesday (wireframe 1): events that start together side by side, one starting half an
    /// hour or more later over the first, indented by a third, the first keeping the day's width; and the shortest
    /// tile counted as tall as it is drawn.
    #[test]
    fn a_later_event_sits_over_an_earlier_one_and_short_ones_count_as_drawn() {
        let wednesday = date(2026, 12, 30);
        let period = Period::new(View::Week, date(2026, 12, 28), Weekday::Monday, 7);
        let events = [
            timed(wednesday, (9, 30), (9, 45)),
            timed(wednesday, (10, 0), (11, 30)),
            timed(wednesday, (10, 15), (10, 45)),
            timed(wednesday, (12, 0), (13, 0)),
            timed(wednesday, (14, 0), (17, 0)),
            timed(wednesday, (15, 30), (16, 0)),
            timed(wednesday, (15, 30), (16, 0)),
        ];
        let tiles = |least| {
            let laid = lay_out_days(&events, &period, least);
            // In thousandths of the day's width.
            let thousandths = |fraction: f64| (fraction * 1000.0).round() as i64;
            let mut found: Vec<(usize, i64, i64, usize)> =
                laid.blocks.iter().map(|block| (block.event, thousandths(block.left), thousandths(block.width), block.depth)).collect();
            found.sort_by_key(|(event, ..)| *event);
            found
        };
        // A 15-minute stand-up drawn as 15 minutes: alone; the review and the sync side by side; the two 1:1s over
        // Deep work, sharing the rest of its width.
        assert_eq!(
            tiles(15),
            [(0, 0, 1000, 0), (1, 0, 500, 0), (2, 500, 500, 0), (3, 0, 1000, 0), (4, 0, 1000, 0), (5, 333, 333, 1), (6, 667, 333, 1)]
        );
        // Drawn 40 minutes tall (most of the day shown), the stand-up reaches the review's title: they go side by side
        // rather than one covering the other.
        let drawn = tiles(40);
        assert_eq!(drawn[0], (0, 0, 500, 0));
        assert_eq!(drawn[1], (1, 500, 500, 0));
        assert_eq!(drawn[2], (2, 0, 500, 0), "the sync takes the column the stand-up has left");
    }

    #[test]
    fn a_busy_week_caps_its_all_day_row_and_its_columns_and_a_day_shows_all() {
        let monday = date(2026, 12, 28);
        let week = Period::new(View::Week, monday, Weekday::Monday, 7);
        // Five all-day events on Monday: three rows, and "2 more" in the fourth.
        let days: Vec<Event> = (0..5).map(|_| whole(monday, monday)).collect();
        let laid = lay_out_days(&days, &week, layout::MIN_DURATION);
        assert_eq!(laid.all_day.rows, ALL_DAY_ROWS + 1);
        assert_eq!(laid.all_day.strips.iter().filter(|strip| matches!(strip, Strip::Bar { .. })).count(), 3);
        assert!(laid.all_day.strips.contains(&Strip::More { day: 0, count: 2 }));
        // Six events at once on Monday: three columns of four, and "+3" in the last over the hours of the three it
        // counts (the shortest, as the longest go first).
        let busy: Vec<Event> = (0..6).map(|at| timed(monday, (10, 0), (11, i8::try_from(at).unwrap_or(0) * 5))).collect();
        let laid = lay_out_days(&busy, &week, layout::MIN_DURATION);
        assert_eq!(laid.blocks.len(), 3);
        assert!(laid.blocks.iter().all(|block| block.width == 0.25 && block.left < 0.75));
        assert_eq!(laid.more, [GridMore { day: 0, start: 10 * 60, end: 11 * 60 + 10, count: 3, left: 0.75, width: 0.25, depth: 0 }]);
        // Four at once fit as they are; Day shows six side by side.
        let laid = lay_out_days(&busy[..4], &week, layout::MIN_DURATION);
        assert_eq!((laid.blocks.len(), laid.more.len()), (4, 0));
        let day = Period::new(View::Day, monday, Weekday::Monday, 7);
        let laid = lay_out_days(&busy, &day, layout::MIN_DURATION);
        assert_eq!((laid.blocks.len(), laid.more.len()), (6, 0));
        assert!(laid.blocks.iter().all(|block| (block.width - 1.0 / 6.0).abs() < 1e-9));
    }

    /// An event has ended at its end; an all-day one once its last day is over.
    #[test]
    fn an_event_has_ended_at_its_end_and_a_day_at_its_midnight() {
        let monday = date(2026, 12, 28);
        let meeting = timed(monday, (10, 0), (11, 0));
        assert!(!has_ended(&meeting, minutes_of(monday.at(10, 59, 0, 0))));
        assert!(has_ended(&meeting, minutes_of(monday.at(11, 0, 0, 0))));
        let days = whole(monday, date(2026, 12, 29));
        assert!(!has_ended(&days, minutes_of(date(2026, 12, 29).at(23, 59, 0, 0))));
        assert!(has_ended(&days, start_of(date(2026, 12, 30))));
    }

    #[test]
    fn a_month_counts_what_does_not_fit() {
        let period = Period::new(View::Month, date(2026, 12, 1), Weekday::Monday, 7);
        let tuesday = date(2026, 12, 1);
        let events: Vec<Event> = (0..5).map(|hour| timed(tuesday, (8 + hour, 0), (8 + hour, 30))).collect();
        let weeks = lay_out_weeks(&events, &period, 2);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0].rows, 5);
        assert_eq!(
            weeks[0].strips,
            [
                Strip::Bar { event: 0, row: 0, first: 1, end: 2 },
                Strip::Bar { event: 1, row: 1, first: 1, end: 2 },
                Strip::More { day: 1, count: 3 },
            ]
        );
        assert!(weeks[1].strips.is_empty());
    }

    #[test]
    fn the_agenda_lists_days_with_events_and_today() {
        let period = Period::new(View::Agenda, date(2026, 12, 1), Weekday::Monday, 7);
        let events = [
            timed(date(2026, 12, 3), (9, 0), (10, 0)),
            whole(date(2026, 12, 3), date(2026, 12, 4)),
            timed(date(2026, 12, 4), (23, 0), (23, 59)),
        ];
        let days = agenda(&events, &period, date(2026, 12, 27));
        assert_eq!(
            days,
            [(date(2026, 12, 3), vec![1, 0]), (date(2026, 12, 4), vec![1, 2]), (date(2026, 12, 27), vec![])]
        );
        let busy = busy_days(&events, &period);
        assert_eq!(busy.iter().filter(|busy| **busy).count(), 2);
        assert!(busy[2] && busy[3]);
    }

    #[test]
    fn the_occurrence_shown_is_the_next_else_the_last() {
        let now = 1_000;
        assert!(shows_instead((2_000, 2_060), (1_500, 1_560), now), "the sooner to come");
        assert!(!shows_instead((1_500, 1_560), (2_000, 2_060), now));
        assert!(shows_instead((500, 560), (2_000, 2_060), now), "one to come before one past");
        assert!(shows_instead((500, 560), (800, 860), now), "the later of two past");
        assert!(!shows_instead((990, 1_030), (500, 560), now), "one going on is not over");
    }

    #[test]
    fn an_event_to_midnight_is_not_on_the_next_day() {
        let event = Event { start: minutes_of(date(2026, 12, 3).at(22, 0, 0, 0)), end: start_of(date(2026, 12, 4)), all_day: false, all_part_day: false };
        assert!(touches(&event, date(2026, 12, 3)));
        assert!(!touches(&event, date(2026, 12, 4)));
    }

    fn zoned(day: Date, hour: i8, minute: i8) -> jiff::Zoned {
        day.at(hour, minute, 0, 0).in_tz("Europe/Copenhagen").expect("a local time")
    }

    #[test]
    fn a_working_week_is_monday_to_friday() {
        let week = |anchor: Date, first: Weekday| {
            let period = Period::new(View::Week, anchor, first, 5);
            (period.first, period.last(), period.days)
        };
        // Whatever day weeks start on.
        assert_eq!(week(date(2026, 12, 31), Weekday::Sunday), (date(2026, 12, 28), date(2027, 1, 1), 5));
        assert_eq!(week(date(2026, 12, 28), Weekday::Saturday), (date(2026, 12, 28), date(2027, 1, 1), 5));
        // Saturday and Sunday belong to the week that ends with them.
        assert_eq!(week(date(2026, 12, 26), Weekday::Monday).0, date(2026, 12, 21));
        assert_eq!(week(date(2026, 12, 27), Weekday::Sunday).0, date(2026, 12, 21));
        assert_eq!(Period::new(View::Week, date(2026, 12, 31), Weekday::Sunday, 7).days, 7);
    }

    #[test]
    fn week_start_and_mini_month_cover_calendar_edges() {
        let thursday = date(2026, 12, 31);
        let friday = date(2027, 1, 1);
        assert_eq!(week_start(thursday, Weekday::Monday), date(2026, 12, 28));
        assert_eq!(week_start(thursday, Weekday::Sunday), date(2026, 12, 27));
        assert_eq!(week_start(friday, Weekday::Monday), date(2026, 12, 28));
        assert_eq!(week_start(friday, Weekday::Sunday), date(2026, 12, 27));

        let monday = Period::new(View::Week, thursday, Weekday::Monday, 7);
        let sunday = Period::new(View::Week, friday, Weekday::Sunday, 7);
        assert_eq!((monday.first, monday.last()), (date(2026, 12, 28), date(2027, 1, 3)));
        assert!(monday.contains(monday.first) && monday.contains(monday.last()));
        assert!(!monday.contains(date(2026, 12, 27)) && !monday.contains(date(2027, 1, 4)));
        assert_eq!((sunday.first, sunday.last()), (date(2026, 12, 27), date(2027, 1, 2)));

        let first = mini_month(date(2026, 12, 1), Weekday::Monday);
        assert_eq!((first.first, first.last(), first.days), (date(2026, 11, 30), date(2027, 1, 10), 42));
        let last = mini_month(thursday, Weekday::Sunday);
        assert_eq!((last.first, last.last(), last.days), (date(2026, 11, 29), date(2027, 1, 9), 42));
        let year = mini_month(friday, Weekday::Monday);
        assert_eq!((year.first, year.last(), year.days), (date(2026, 12, 28), date(2027, 2, 7), 42));
        let year_sunday = mini_month(friday, Weekday::Sunday);
        assert_eq!(
            (year_sunday.first, year_sunday.last(), year_sunday.days),
            (date(2026, 12, 27), date(2027, 2, 6), 42)
        );
    }

    #[test]
    fn week_titles_use_iso_numbers_at_year_edges() {
        let week53 = Period::new(View::Week, date(2026, 12, 28), Weekday::Monday, 7);
        assert_eq!(week53.title(true, &DateNames::default()), "Week 53, December 2026 and January 2027");
        assert_eq!(week53.title(false, &DateNames::default()), "December 2026 and January 2027");
        let week1 = Period::new(View::Week, date(2027, 1, 4), Weekday::Monday, 7);
        assert_eq!(week1.title(true, &DateNames::default()), "Week 1, January 2027");

        let sunday53 = Period::new(View::Week, date(2026, 12, 27), Weekday::Sunday, 7);
        assert_eq!(sunday53.title(true, &DateNames::default()), "Week 53, December 2026 and January 2027");
        let sunday1 = Period::new(View::Week, date(2027, 1, 3), Weekday::Sunday, 7);
        assert_eq!(sunday1.title(true, &DateNames::default()), "Week 1, January 2027");
        let sunday_alone = Period::new(View::Week, date(2027, 1, 3), Weekday::Sunday, 1);
        assert_eq!(sunday_alone.title(true, &DateNames::default()), "Week 53, January 2027");
    }

    #[test]
    fn summer_time_events_use_wall_clock_minutes() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        for (day, hours) in [(date(2027, 3, 28), 1), (date(2027, 10, 31), 3)] {
            let start = zoned(day, 1, 30);
            let end = zoned(day, 3, 30);
            assert_eq!(end.timestamp().duration_since(start.timestamp()), SignedDuration::from_hours(hours));
            let event = event_of(&When::Timed { start, end }, &zone);
            assert_eq!(event, timed(day, (1, 30), (3, 30)));
            assert!(!event.all_part_day);
            assert_eq!(event.start, minutes_of(day.at(1, 30, 0, 0)));
            assert_eq!(event.end, minutes_of(day.at(3, 30, 0, 0)));
            assert_eq!(minutes_of(day.at(0, 0, 0, 0)), start_of(day));

            let period = Period::new(View::Day, day, Weekday::Monday, 7);
            assert_eq!((period.first, period.last(), period.days), (day, day, 1));
            assert_eq!(start_of(period.first), start_of(day));
        }
    }

    /// A time written in the hour the clocks skip (02:30 on the spring-forward day) is the moment an hour later, as
    /// jiff and the web calendar read it, and an event ending at midnight is drawn to the bottom of its own day only.
    #[test]
    fn a_skipped_hour_moves_on_and_an_event_to_midnight_stays_on_its_day() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let day = date(2027, 3, 28);
        let skipped = zoned(day, 2, 30);
        assert_eq!(skipped.datetime(), day.at(3, 30, 0, 0));
        let event = event_of(&When::Timed { start: skipped, end: zoned(day, 4, 0) }, &zone);
        assert_eq!(event, timed(day, (3, 30), (4, 0)));
        let empty = event_of(&When::Timed { start: zoned(day, 2, 30), end: zoned(day, 3, 30) }, &zone);
        assert_eq!((empty.start, empty.end), (minutes_of(day.at(3, 30, 0, 0)), minutes_of(day.at(3, 30, 0, 0))));
        let period = Period::new(View::Day, day, Weekday::Monday, 7);
        let laid = lay_out_days(&[empty], &period, layout::MIN_DURATION);
        assert_eq!(laid.blocks.len(), 1, "a moment still shows");
        assert!(laid.blocks[0].end > laid.blocks[0].start, "and has some height");

        let monday = date(2026, 12, 28);
        let to_midnight = event_of(&When::Timed { start: zoned(monday, 22, 0), end: zoned(date(2026, 12, 29), 0, 0) }, &zone);
        assert!(!to_midnight.all_part_day);
        let week = Period::new(View::Week, monday, Weekday::Monday, 7);
        let laid = lay_out_days(&[to_midnight], &week, layout::MIN_DURATION);
        assert!(laid.all_day.strips.is_empty(), "not in the all-day row");
        let days: Vec<(usize, Minutes, Minutes)> = laid.blocks.iter().map(|block| (block.day, block.start, block.end)).collect();
        assert_eq!(days, [(0, 22 * 60, MINUTES_PER_DAY)]);
        assert_eq!(day_counts(&[to_midnight], &week)[..2], [1, 0]);
    }

    #[test]
    fn steps_cross_month_and_year_ends() {
        let day = |anchor| Period::new(View::Day, anchor, Weekday::Monday, 7);
        let week = |anchor| Period::new(View::Week, anchor, Weekday::Monday, 7);
        let month = |anchor| Period::new(View::Month, anchor, Weekday::Monday, 7);
        assert_eq!(day(date(2026, 1, 31)).step(true), date(2026, 2, 1));
        assert_eq!(day(date(2026, 1, 31)).step(false), date(2026, 1, 30));
        assert_eq!(day(date(2026, 12, 31)).step(true), date(2027, 1, 1));
        assert_eq!(week(date(2026, 1, 31)).step(true), date(2026, 2, 7));
        assert_eq!(week(date(2026, 12, 31)).step(false), date(2026, 12, 24));
        assert_eq!(month(date(2026, 1, 31)).step(true), date(2026, 2, 28));
        assert_eq!(month(date(2026, 1, 31)).step(false), date(2025, 12, 31));
        assert_eq!(month(date(2026, 12, 31)).step(true), date(2027, 1, 31));
        assert_eq!(month(date(2026, 12, 31)).step(false), date(2026, 11, 30));
        assert_eq!(month(date(2028, 1, 31)).step(true), date(2028, 2, 29));
        assert_eq!(month(date(2028, 2, 29)).step(false), date(2028, 1, 29));
        assert_eq!(day(date(2028, 2, 29)).step(true), date(2028, 3, 1));
        assert_eq!(week(date(2028, 2, 29)).step(true), date(2028, 3, 7));
    }

    #[test]
    fn week_rows_split_long_events_and_count_overflow() {
        let period = Period::new(View::Month, date(2026, 12, 1), Weekday::Monday, 7);
        let mut events = vec![whole(date(2026, 12, 6), date(2026, 12, 13))];
        events.extend((0..4).map(|hour| timed(date(2026, 12, 7), (8 + hour, 0), (8 + hour, 30))));
        let weeks = lay_out_weeks(&events, &period, 2);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0].strips, [Strip::Bar { event: 0, row: 0, first: 6, end: 7 }]);
        assert!(weeks[1].strips.contains(&Strip::Bar { event: 0, row: 0, first: 0, end: 7 }));
        assert!(weeks[1].strips.contains(&Strip::More { day: 0, count: 3 }));
        assert_eq!(weeks[1].rows, 5);
    }

    #[test]
    fn agenda_includes_both_days_of_an_overnight_event() {
        let period = Period::new(View::Agenda, date(2026, 12, 1), Weekday::Monday, 7);
        let event = Event {
            start: minutes_of(date(2026, 12, 3).at(23, 0, 0, 0)),
            end: minutes_of(date(2026, 12, 4).at(1, 0, 0, 0)),
            all_day: false,
            all_part_day: false,
        };
        let days = agenda(&[event], &period, date(2026, 12, 27));
        assert_eq!(
            days,
            [(date(2026, 12, 3), vec![0]), (date(2026, 12, 4), vec![0]), (date(2026, 12, 27), vec![])]
        );
    }

    #[test]
    fn shows_instead_handles_equal_and_boundary_occurrences() {
        let now = 1_000;
        assert!(!shows_instead((1_000, 1_060), (1_000, 1_060), now), "equal upcoming starts keep the kept row");
        assert!(!shows_instead((500, 560), (500, 560), now), "equal past starts keep the kept row");
        assert!(!shows_instead((2_000, 2_060), (500, 560), now), "an upcoming row beats a past one");
        assert!(shows_instead((500, 560), (2_000, 2_060), now), "an upcoming row replaces a past one");
        assert!(!shows_instead((900, 1_000), (500, 560), now), "an end at now is not over");
        assert!(shows_instead((500, 560), (900, 1_000), now), "the new row ends at now and replaces a past row");
    }

    fn sizes(room: f64) -> MonthSizes {
        MonthSizes { room, bar: 24.0, dot: 16.0 }
    }

    /// Month: a timed event is a dot row in its day, below the day's bars; an all-day or several-day event stays a bar
    /// (the calendar review's finding 5).
    #[test]
    fn a_month_draws_timed_events_as_dot_rows_below_the_bars() {
        let period = Period::new(View::Month, date(2026, 12, 1), Weekday::Monday, 7);
        let monday = date(2026, 12, 7);
        let mut events = vec![whole(date(2026, 12, 8), date(2026, 12, 9))];
        events.extend((0..3).map(|hour| timed(monday, (8 + hour, 0), (8 + hour, 30))));
        events.push(timed(date(2026, 12, 8), (9, 0), (10, 0)));
        let weeks = lay_out_month(&events, &period, sizes(100.0));
        let week = &weeks[1];
        assert_eq!(week.bars.strips, [Strip::Bar { event: 0, row: 0, first: 1, end: 3 }], "the several-day event is a bar");
        assert_eq!(week.days[0], DayDots { top: 0.0, shown: vec![1, 2, 3], more: 0 }, "a day with no bar starts its dots at the top");
        assert_eq!(week.days[1], DayDots { top: 24.0, shown: vec![4], more: 0 }, "a day under a bar starts below it");
        assert_eq!(week.days[2].top, 24.0);
        assert!(week.days[3].shown.is_empty() && week.days[3].more == 0);
    }

    /// What does not fit is counted in the day's last row; where not one row fits, all are counted; about twice as many
    /// dot rows fit a day as bars would.
    #[test]
    fn dot_rows_that_do_not_fit_are_counted_in_the_last_row() {
        let period = Period::new(View::Month, date(2026, 12, 1), Weekday::Monday, 7);
        let monday = date(2026, 12, 7);
        let events: Vec<Event> = (0..8).map(|hour| timed(monday, (8 + hour, 0), (8 + hour, 30))).collect();
        let day = |room: f64| lay_out_month(&events, &period, sizes(room))[1].days[0].clone();
        assert_eq!(day(160.0), DayDots { top: 0.0, shown: (0..8).collect(), more: 0 }, "ten rows fit eight");
        assert_eq!(day(100.0), DayDots { top: 0.0, shown: (0..5).collect(), more: 3 }, "six rows: five and a count");
        assert_eq!(day(10.0), DayDots { top: 0.0, shown: vec![], more: 8 }, "no row fits: all are counted");
        // As bars of 24, the same room would have shown four (three and a count).
        assert!(day(100.0).shown.len() > 4 - 1);
    }

    /// Bars overflow into their own "N more", always leaving a dot row; a lone bar left over takes its place.
    #[test]
    fn bars_leave_a_dot_row_and_count_their_overflow() {
        let period = Period::new(View::Month, date(2026, 12, 1), Weekday::Monday, 7);
        let monday = date(2026, 12, 7);
        let mut events: Vec<Event> = (0..6).map(|_| whole(monday, monday)).collect();
        events.push(timed(monday, (9, 0), (10, 0)));
        let week = &lay_out_month(&events, &period, sizes(100.0))[1];
        // 100 / 24 leaves room for three bar rows with one dot row: two bars and a "N more".
        assert_eq!(week.bars.strips.iter().filter(|strip| matches!(strip, Strip::Bar { .. })).count(), 2);
        assert!(week.bars.strips.contains(&Strip::More { day: 0, count: 4 }), "{:?}", week.bars.strips);
        assert_eq!(week.days[0].top, 72.0, "the dots start under the bars and their count");
        assert_eq!(week.days[0].shown, [6]);
    }

    /// The agenda opens at today: the days before it are folded into one row ("Earlier this month: 3 days"), a month
    /// without today shows all its days from the first.
    #[test]
    fn the_agenda_folds_the_days_before_today() {
        let period = Period::new(View::Agenda, date(2026, 12, 1), Weekday::Monday, 7);
        let events = [
            timed(date(2026, 12, 25), (9, 0), (10, 0)),
            timed(date(2026, 12, 26), (9, 0), (10, 0)),
            timed(date(2026, 12, 29), (9, 0), (10, 0)),
            timed(date(2026, 12, 31), (9, 0), (10, 0)),
        ];
        let today = date(2026, 12, 30);
        let split = agenda_from(agenda(&events, &period, today), today);
        assert_eq!(split.earlier.iter().map(|(date, _)| *date).collect::<Vec<_>>(), [date(2026, 12, 25), date(2026, 12, 26), date(2026, 12, 29)]);
        assert_eq!(split.from.iter().map(|(date, _)| *date).collect::<Vec<_>>(), [today, date(2026, 12, 31)], "today stays, empty or not");
        assert_eq!(earlier_words(split.earlier.len()), "Earlier this month: 3 days");
        assert_eq!(earlier_words(1), "Earlier this month: 1 day");
        let other = agenda_from(agenda(&events, &period, date(2027, 2, 3)), date(2027, 2, 3));
        assert!(other.earlier.is_empty() && other.from.len() == 4, "a month without today is all its days");
    }
}
