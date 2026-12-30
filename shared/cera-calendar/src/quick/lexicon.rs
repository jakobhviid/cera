//! **The words both readers share** (ARCHITECTURE.md, "Commands, Go To and typed times"): the new event's sentence
//! ([`super::read`]) and the typed time ([`crate::typed`]). One vocabulary, two grammars: the sentence finds these
//! parts inside a line with a title and stays careful, the typed time reads a whole text and is generous. Folding,
//! the names of the days and the months, clocks, days of the month, years, the units of a length, and the rules that
//! turn a day as said into a date ([`date_of_day`]); moved out of the sentence reader with no change in what it reads.

use jiff::ToSpan as _;
use jiff::Zoned;
use jiff::civil::{Date, Time, Weekday};

/// Lower case, without the accents and the Danish letters, as the days' and months' names are written below.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'æ' => out.push_str("ae"),
            'ø' | 'ö' | 'ó' | 'ò' => out.push('o'),
            'å' | 'ä' | 'á' | 'à' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ï' => out.push('i'),
            'ú' | 'ü' => out.push('u'),
            'ç' => out.push('c'),
            '’' | '‘' => out.push('\''),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn int(text: &str) -> Option<u32> {
    if !text.is_empty() && text.len() <= 4 && text.bytes().all(|byte| byte.is_ascii_digit()) { text.parse().ok() } else { None }
}

// ---------------------------------------------------------------------------------------------------------------
// Clocks

/// A time of day as written: its am or pm where it has one, and whether it was a bare number.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    pub(crate) hour: i8,
    pub(crate) minute: i8,
    pub(crate) pm: Option<bool>,
    pub(crate) bare: bool,
}

impl Clock {
    /// The time, a bare hour read as the clock says (see the module's rules).
    pub(crate) fn time(self, twelve_hour: bool) -> Time {
        let hour = match self.pm {
            Some(pm) => self.hour % 12 + if pm { 12 } else { 0 },
            None if self.bare && twelve_hour && (1..=6).contains(&self.hour) => self.hour + 12,
            None => self.hour,
        };
        Time::constant(hour, self.minute, 0, 0)
    }
}

/// A Danish day part that only changes a bare hour when a time follows it.
#[derive(Clone, Copy)]
pub(crate) enum DayPart {
    Morning,
    Afternoon,
    Evening,
}

impl DayPart {
    pub(crate) fn clock(self, clock: Clock) -> Clock {
        if !clock.bare || clock.pm.is_some() {
            return clock;
        }
        match (self, clock.hour) {
            (DayPart::Afternoon, 1..=6) | (DayPart::Evening, 1..=11) => Clock { pm: Some(true), ..clock },
            (DayPart::Morning, 1..=11) => Clock { pm: Some(false), ..clock },
            _ => clock,
        }
    }
}

/// "am", "pm", "a.m.", "p.m." as a word of its own, or at the end of a word: the word without it, and which it is.
pub(crate) fn split_meridiem(low: &str) -> (&str, Option<bool>) {
    for (suffix, pm) in [("a.m.", false), ("p.m.", true), ("a.m", false), ("p.m", true), ("am", false), ("pm", true)] {
        if let Some(rest) = low.strip_suffix(suffix) {
            return (rest, Some(pm));
        }
    }
    (low, None)
}

pub(crate) fn meridiem_word(low: &str) -> Option<bool> {
    match split_meridiem(low) {
        ("", pm) => pm,
        _ => None,
    }
}

/// A clock written with a colon, a dot or an am or pm, or "noon" and "midnight": not a bare number.
pub(crate) fn clock_word(low: &str) -> Option<Clock> {
    match low {
        "noon" | "midday" => return Some(Clock { hour: 12, minute: 0, pm: None, bare: false }),
        "midnight" => return Some(Clock { hour: 0, minute: 0, pm: None, bare: false }),
        _ => {}
    }
    let (digits, pm) = split_meridiem(low);
    let (hour, minute) = match digits.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (int(hour)?, int(minute)?),
        Some(_) => return None,
        None if pm.is_some() => (int(digits)?, 0),
        None => return None,
    };
    let valid = match pm {
        Some(_) => (1..=12).contains(&hour),
        None => hour < 24,
    };
    if !valid || minute >= 60 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, reason = "an hour and a minute, checked above")]
    Some(Clock { hour: hour as i8, minute: minute as i8, pm, bare: false })
}

/// "9", "09", "12": an hour with nothing else.
pub(crate) fn bare_clock(low: &str) -> Option<Clock> {
    if low.len() > 2 {
        return None;
    }
    let hour = int(low)?;
    #[allow(clippy::cast_possible_truncation, reason = "an hour, checked below")]
    (hour < 24).then_some(Clock { hour: hour as i8, minute: 0, pm: None, bare: true })
}

// ---------------------------------------------------------------------------------------------------------------
// Days

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Day {
    /// Days from today.
    Relative(i64),
    /// A weekday, "next" the one in the next week.
    Weekday(Weekday, bool),
    Date { day: i8, month: i8, year: Option<i16> },
    /// From one date to another, both days whole: "3-5 March".
    Span { day: i8, month: i8, year: Option<i16>, last_day: i8, last_month: i8 },
    /// Today, in the evening.
    Tonight,
    /// A date that does not exist.
    Impossible,
}

pub(crate) const WEEKDAYS: &[(&str, Weekday, bool)] = &[
    ("monday", Weekday::Monday, false),
    ("mon", Weekday::Monday, true),
    ("tuesday", Weekday::Tuesday, false),
    ("tue", Weekday::Tuesday, true),
    ("tues", Weekday::Tuesday, true),
    ("wednesday", Weekday::Wednesday, false),
    ("wed", Weekday::Wednesday, true),
    ("thursday", Weekday::Thursday, false),
    ("thu", Weekday::Thursday, true),
    ("thur", Weekday::Thursday, true),
    ("thurs", Weekday::Thursday, true),
    ("friday", Weekday::Friday, false),
    ("fri", Weekday::Friday, true),
    ("saturday", Weekday::Saturday, false),
    ("sat", Weekday::Saturday, true),
    ("sunday", Weekday::Sunday, false),
    ("sun", Weekday::Sunday, true),
    ("mandag", Weekday::Monday, false),
    ("tirsdag", Weekday::Tuesday, false),
    ("tirs", Weekday::Tuesday, true),
    ("onsdag", Weekday::Wednesday, false),
    ("ons", Weekday::Wednesday, true),
    ("torsdag", Weekday::Thursday, false),
    ("tors", Weekday::Thursday, true),
    ("fredag", Weekday::Friday, false),
    ("fre", Weekday::Friday, true),
    ("lordag", Weekday::Saturday, false),
    ("loerdag", Weekday::Saturday, false),
    ("lor", Weekday::Saturday, true),
    ("sondag", Weekday::Sunday, false),
    ("soendag", Weekday::Sunday, false),
    ("son", Weekday::Sunday, true),
];

pub(crate) const MONTHS: &[(&str, i8)] = &[
    ("january", 1),
    ("jan", 1),
    ("januar", 1),
    ("february", 2),
    ("feb", 2),
    ("februar", 2),
    ("march", 3),
    ("mar", 3),
    ("marts", 3),
    ("april", 4),
    ("apr", 4),
    ("may", 5),
    ("maj", 5),
    ("june", 6),
    ("jun", 6),
    ("juni", 6),
    ("july", 7),
    ("jul", 7),
    ("juli", 7),
    ("august", 8),
    ("aug", 8),
    ("september", 9),
    ("sep", 9),
    ("sept", 9),
    ("october", 10),
    ("oct", 10),
    ("oktober", 10),
    ("okt", 10),
    ("november", 11),
    ("nov", 11),
    ("december", 12),
    ("dec", 12),
];

pub(crate) fn weekday_word(low: &str) -> Option<(Weekday, bool)> {
    let low = low.strip_suffix('.').unwrap_or(low);
    WEEKDAYS.iter().find(|(name, ..)| *name == low).map(|(_, weekday, abbreviated)| (*weekday, *abbreviated))
}

pub(crate) fn month_word(low: &str) -> Option<i8> {
    let low = low.strip_suffix('.').unwrap_or(low);
    MONTHS.iter().find(|(name, _)| *name == low).map(|(_, month)| *month)
}

/// The days in `month`, 29 for February (a year with no 29th is checked where the year is known).
pub(crate) fn month_length(month: i8) -> i8 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// "3", "3.", "3rd", "1st", "22nd", "4th": a day of the month.
pub(crate) fn ordinal(low: &str) -> Option<i8> {
    let digits = low.strip_suffix('.').or_else(|| ["st", "nd", "rd", "th"].iter().find_map(|suffix| low.strip_suffix(suffix))).unwrap_or(low);
    let day = int(digits).filter(|_| digits.len() <= 2)?;
    #[allow(clippy::cast_possible_truncation, reason = "at most two digits")]
    (1..=31).contains(&day).then_some(day as i8)
}

/// A year in the 2000s, four digits.
pub(crate) fn year_word(low: &str) -> Option<i16> {
    let year = int(low).filter(|_| low.len() == 4)?;
    #[allow(clippy::cast_possible_truncation, reason = "four digits")]
    (2000..=2099).contains(&year).then_some(year as i16)
}

/// A year written with two digits or four, as the 2000s.
pub(crate) fn short_year(text: &str) -> Option<i16> {
    match text.len() {
        2 => int(text).map(|year| 2000 + year as i16),
        4 => year_word(text),
        _ => None,
    }
}

/// A date made of a day, a month and maybe a year; one that does not exist (31 February) is [`Day::Impossible`].
pub(crate) fn date_of(day: i8, month: i8, year: Option<i16>) -> Day {
    let exists = (1..=12).contains(&month)
        && day >= 1
        && day <= month_length(month)
        && year.is_none_or(|year| Date::new(year, month, day).is_ok());
    if exists { Day::Date { day, month, year } } else { Day::Impossible }
}

/// A range of dates, the last given by its day and month and found from the first; none where the last is before the
/// first in the same month ("5-3 March"), and [`Day::Impossible`] where either does not exist.
pub(crate) fn span_of(day: i8, month: i8, year: Option<i16>, last_day: i8, last_month: i8) -> Option<Day> {
    if matches!(date_of(day, month, year), Day::Impossible) || matches!(date_of(last_day, last_month, None), Day::Impossible) {
        return Some(Day::Impossible);
    }
    if last_month == month && last_day <= day {
        return None;
    }
    Some(Day::Span { day, month, year, last_day, last_month })
}

/// The last day of a range beginning on `first`: this year's, or the next's where it would come before `first`.
pub(crate) fn span_last(first: Date, last_day: i8, last_month: i8) -> Option<Date> {
    let this = Date::new(first.year(), last_month, last_day).ok();
    match this {
        Some(last) if last > first => Some(last),
        _ => Date::new(first.year() + 1, last_month, last_day).ok(),
    }
}

/// A weekday after "every" or "on": "tuesday", "tue" (not where `plural_only`), "tuesdays", "tirsdage".
pub(crate) fn weekday_plural(low: &str, plural_only: bool) -> Option<Weekday> {
    for suffix in ["s", "e"] {
        if let Some((day, false)) = low.strip_suffix(suffix).and_then(weekday_word) {
            return Some(day);
        }
    }
    if plural_only { None } else { weekday_word(low).map(|(day, _)| day) }
}

pub(crate) const DAY_MINUTES: i64 = 1_440;

/// The minutes in a unit a reminder or a start from now is said in.
pub(crate) fn unit_minutes(low: &str) -> Option<f64> {
    match low {
        "week" | "weeks" | "uge" | "uger" | "w" => Some(7.0 * 1_440.0),
        _ => match unit_of(low)? {
            Unit::Minute => Some(1.0),
            Unit::Hour => Some(60.0),
            Unit::Day => Some(1_440.0),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Length {
    Minutes(i64),
    Days(i64),
}

/// A unit of length: minutes, hours or days.
#[derive(Clone, Copy)]
pub(crate) enum Unit {
    Minute,
    Hour,
    Day,
}

impl Unit {
    pub(crate) fn times(self, count: f64) -> Option<Length> {
        let minutes = match self {
            Unit::Minute => count,
            Unit::Hour => count * 60.0,
            Unit::Day => return (count >= 1.0 && count.fract() == 0.0 && count <= 366.0).then_some(Length::Days(count as i64)),
        };
        #[allow(clippy::cast_possible_truncation, reason = "bounded below")]
        (1.0..=14.0 * 1_440.0).contains(&minutes).then(|| Length::Minutes(minutes.round() as i64))
    }
}

pub(crate) fn unit_of(low: &str) -> Option<Unit> {
    match low {
        "min" | "mins" | "minute" | "minutes" | "minut" | "minutter" | "m" => Some(Unit::Minute),
        "h" | "hr" | "hrs" | "hour" | "hours" | "time" | "timer" | "t" => Some(Unit::Hour),
        "day" | "days" | "dag" | "dage" => Some(Unit::Day),
        _ => None,
    }
}

/// "2h", "90m", "90min", "1h30": a length in one word.
pub(crate) fn compact_length(low: &str) -> Option<Length> {
    let split = low.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')?;
    let (count, rest) = low.split_at(split);
    let count: f64 = count.replace(',', ".").parse().ok()?;
    // "1h30"
    if let Some((unit, minutes)) = rest.split_once(|c: char| c.is_ascii_digit()).map(|(unit, _)| (unit, &rest[unit.len()..]))
        && matches!(unit_of(unit), Some(Unit::Hour))
        && let Some(minutes) = int(minutes)
        && minutes < 60
    {
        return Unit::Hour.times(count).and_then(|length| match length {
            Length::Minutes(hours) => Some(Length::Minutes(hours + i64::from(minutes))),
            Length::Days(_) => None,
        });
    }
    unit_of(rest)?.times(count)
}

/// `day` as a date, today's and the clock's helping a bare weekday or a date with no year to the next one that has
/// not passed (the module's rules in [`super`]); `week_start` begins the week "next friday" is in.
pub(crate) fn date_of_day(day: &Day, start: Option<Time>, now: &Zoned, week_start: Weekday) -> Option<Date> {
    let today = now.date();
    match *day {
        Day::Relative(days) => today.checked_add(days.days()).ok(),
        Day::Weekday(weekday, next) => {
            let from = if next {
                let since = i64::from(today.weekday().since(week_start));
                today.checked_add((7 - since).days()).ok()?
            } else {
                today
            };
            let ahead = i64::from(from.weekday().until(weekday));
            let date = from.checked_add(ahead.days()).ok()?;
            // A time that has passed today means the same day next week.
            let passed = !next && date == today && start.is_some_and(|start| start <= now.time());
            if passed { date.checked_add(7.days()).ok() } else { Some(date) }
        }
        Day::Date { day, month, year: Some(year) } => Date::new(year, month, day).ok(),
        Day::Date { day, month, year: None } => (0..=8).find_map(|ahead| {
            let date = Date::new(today.year().checked_add(ahead)?, month, day).ok()?;
            (date >= today).then_some(date)
        }),
        Day::Span { day, month, year, .. } => date_of_day(&Day::Date { day, month, year }, None, now, week_start),
        Day::Tonight => Some(today),
        Day::Impossible => None,
    }
}
