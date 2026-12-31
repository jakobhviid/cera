//! **Typed times as Go To's rows** (docs/design/typed-times.md, "The rows"; ARCHITECTURE.md, "Commands, Go To and
//! typed times"): what a field that takes a time is for ([`Purpose`]), the words of its rows, and [`rows`], which turns
//! the readings of `cera_calendar::typed` into rows the person can tell Enter by.
//!
//! **The test** every row is held to (DESIGN.md, "What Go To is for, and its rules"): from what is on the screen, can
//! the person tell exactly what Enter will do, without remembering anything done earlier in the list? So a row says
//! the whole moment ("Snooze Until Fri 1 January, 14:00"), its second line how far off it is ("In 2 days"); a reading
//! that is one of Proton's times is Proton's row with Proton's words; a row carries its moment, so Return does what it
//! shows and the text is not read again; a time read that cannot be done is one dimmed row saying why, and only where
//! no reading can be done; text read as nothing gives no row, only a dim line saying so.
//!
//! The words are the core's, in the app's language, so GNOME and the Mac say the same; the clock is written as the
//! desktop writes it (the caller's `clock`). Nothing here asks Proton, the store or the clock.

use cera_calendar::typed::{self, Field, How, Read, Reading, Unread};
use jiff::Zoned;
use jiff::civil::{Date, Time, Weekday};

use crate::composer::window::schedule_words;
use crate::extras::{EXPIRY_LEAST, EXPIRY_MOST};
use crate::goto::{Note, Row, RowKind};
use crate::sending::SCHEDULE_AHEAD;

/// How far ahead Proton's web client lets a message be scheduled: 90 days.
pub const SCHEDULE_MOST: u64 = 90 * 24 * 60 * 60;

/// What a field that takes a time is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Snooze,
    ScheduleSend,
    Expiration,
}

impl Purpose {
    /// The verb its rows begin with: "Snooze Until Fri 1 January, 14:00".
    pub fn verb(self) -> &'static str {
        match self {
            Self::Snooze => "Snooze Until",
            Self::ScheduleSend => "Schedule Send",
            Self::Expiration => "Expires",
        }
    }

    /// The start of its rows' IDs, before `:at:` and the Unix second.
    pub fn key(self) -> &'static str {
        match self {
            Self::Snooze => "snooze",
            Self::ScheduleSend => "schedule",
            Self::Expiration => "expire",
        }
    }

    /// The hour where the text says none, as Proton's own times are: 09:00 for Snooze, 08:00 for Schedule Send.
    pub fn hour(self) -> Time {
        match self {
            Self::ScheduleSend => Time::constant(8, 0, 0, 0),
            Self::Snooze | Self::Expiration => Time::constant(9, 0, 0, 0),
        }
    }

    /// How soon a time may be, in seconds from now: Proton's web client's two minutes for Snooze and Schedule Send
    /// ([`SCHEDULE_AHEAD`]), the SDK's 15 minutes for Expiration ([`EXPIRY_LEAST`]).
    pub fn earliest(self) -> u64 {
        match self {
            Self::Snooze | Self::ScheduleSend => SCHEDULE_AHEAD,
            Self::Expiration => EXPIRY_LEAST,
        }
    }

    /// [`Purpose::earliest`] in minutes, as the reader takes it.
    pub fn soonest(self) -> i64 {
        i64::try_from(self.earliest() / 60).unwrap_or(2)
    }

    /// How late a time may be, in seconds from now: Proton's web client's 90 days for Schedule Send, the SDK's 28 for
    /// Expiration, none for Snooze.
    pub fn latest(self) -> Option<u64> {
        match self {
            Self::Snooze => None,
            Self::ScheduleSend => Some(SCHEDULE_MOST),
            Self::Expiration => Some(EXPIRY_MOST),
        }
    }

    /// The heading of the Custom… dialog.
    pub fn heading(self) -> &'static str {
        match self {
            Self::Snooze => "Snooze Until",
            Self::ScheduleSend => "Schedule Send",
            Self::Expiration => "Expires At",
        }
    }

    /// The Custom… dialog's button.
    pub fn accept(self) -> &'static str {
        match self {
            Self::Snooze => "Snooze",
            Self::ScheduleSend => "Schedule",
            Self::Expiration => "Set",
        }
    }

    /// The word the wire names the Custom… dialog by (`ComposerRequest::Pick`).
    pub fn wire(self) -> &'static str {
        match self {
            Self::Snooze => "snooze",
            Self::ScheduleSend => "schedule",
            Self::Expiration => "expiry",
        }
    }

    /// The purpose the wire's `word` names (a composer's: Schedule Send and Expiration).
    pub fn of_wire(word: &str) -> Option<Self> {
        [Self::Snooze, Self::ScheduleSend, Self::Expiration].into_iter().find(|purpose| purpose.wire() == word)
    }

    /// What the time `at` means, said under the dialog before it is accepted (Go To's rule 8): "Sends Monday 28
    /// December at 08:00", "Expires ...", "Snoozes until ...".
    pub fn said(self, at: u64, now: &Zoned, clock: &dyn Fn(&Zoned) -> String) -> String {
        let when = schedule_words(at, now, clock);
        match self {
            Self::Snooze => format!("Snoozes until {when}"),
            Self::ScheduleSend => format!("Sends {when}"),
            Self::Expiration => format!("Expires {when}"),
        }
    }

    /// Why a time too soon is refused, in the dialog's words.
    pub fn too_soon_words(self) -> &'static str {
        match self {
            Self::Snooze | Self::ScheduleSend => "Choose a time at least two minutes from now",
            Self::Expiration => "Choose a time at least 15 minutes from now",
        }
    }

    /// Why a time too late is refused, in the dialog's words; empty where there is no limit.
    pub fn too_late_words(self) -> &'static str {
        match self {
            Self::Snooze => "",
            Self::ScheduleSend => "Proton schedules a message at most 90 days ahead",
            Self::Expiration => "Proton keeps an expiring message at most 28 days",
        }
    }

    /// Whether `at` may be accepted `now` (Unix seconds), or why not.
    pub fn check(self, at: u64, now: u64) -> Result<(), &'static str> {
        if at < now + self.earliest() {
            return Err(self.too_soon_words());
        }
        if self.latest().is_some_and(|latest| at > now + latest) {
            return Err(self.too_late_words());
        }
        Ok(())
    }

    /// The time the dialog begins at: for Expiration a time already chosen far enough ahead, else a day from now; for
    /// Schedule Send and Snooze the time given, else a day from now.
    pub fn suggested(self, chosen: Option<u64>, now: u64) -> u64 {
        match (self, chosen) {
            (Self::Expiration, Some(at)) if at > now + EXPIRY_LEAST => at,
            (Self::Expiration, _) => now + 86400,
            (_, Some(at)) => at,
            (_, None) => now + 86400,
        }
    }

    /// What the reader needs for this field at `now`, written as `writing` says.
    pub fn how<'a>(self, now: &'a Zoned, writing: Writing) -> How<'a> {
        How {
            now,
            twelve_hour: writing.twelve_hour,
            day_first: writing.day_first,
            week_start: writing.week_start,
            field: Field::Time,
            hour: self.hour(),
            soonest: self.soonest(),
        }
    }

    /// `text` read for this field.
    pub fn read(self, text: &str, now: &Zoned, writing: Writing) -> Read {
        typed::read(text, &self.how(now, writing))
    }

    /// Why a time past the latest cannot be done, as a row's note.
    fn too_late(self) -> String {
        match self {
            Self::Snooze => String::new(),
            Self::ScheduleSend => "Proton schedules a message at most 90 days ahead".to_owned(),
            Self::Expiration => "Proton keeps an expiring message at most 28 days".to_owned(),
        }
    }

    /// Why a time too soon cannot be done: "less than two minutes from now".
    fn too_soon(self) -> String {
        match self.soonest() {
            2 => "less than two minutes from now".to_owned(),
            minutes => format!("less than {minutes} minutes from now"),
        }
    }
}

/// How the person writes times, from one place in each window (GNOME: `clock::twelve_hour`, the locale's date order,
/// the account's first day of the week).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writing {
    pub twelve_hour: bool,
    pub day_first: bool,
    pub week_start: Weekday,
}

impl Default for Writing {
    fn default() -> Self {
        Writing { twelve_hour: false, day_first: true, week_start: Weekday::Monday }
    }
}

/// Whether the plan has custom times, for the accounts a field acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Custom {
    /// Every account's plan has them.
    All,
    /// None of them has (one account, or none of several).
    None,
    /// These accounts' plans have none, of several selected: named in the dimmed row, each in its tint.
    Missing(Vec<String>),
}

impl Custom {
    pub fn all(&self) -> bool {
        matches!(self, Self::All)
    }

    /// The note of a time read that only a paid plan can have.
    fn note(&self) -> Note {
        match self {
            Self::Missing(names) if !names.is_empty() => {
                let words = match names.as_slice() {
                    [one] => format!("{one} has no custom times"),
                    [first @ .., last] => format!("{} and {last} have no custom times", first.join(", ")),
                    [] => unreachable!("not empty"),
                };
                Note { words, accounts: names.clone(), held: true }
            }
            _ => Note { words: "Needs a paid Proton plan".to_owned(), accounts: Vec::new(), held: true },
        }
    }
}

/// One of Proton's own times, as the field offers it: its row's ID, its words and its moment (Unix seconds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    pub id: String,
    pub title: String,
    pub at: u64,
}

/// What text typed in a field shows: the rows read from it, and where there are none, the dim line under the field
/// (no row, and it takes no Return).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    pub rows: Vec<Row>,
    pub line: Option<String>,
}

/// "Fri 1 January, 14:00", the year shown where it was typed or the day is more than eleven months off ("Sat 1
/// January 2028, 09:00"); the clock as the desktop writes it.
pub fn date_line(at: &Zoned, now: &Zoned, year: bool, clock: &dyn Fn(Time) -> String) -> String {
    let far = now.date().checked_add(jiff::Span::new().months(11)).is_ok_and(|far| at.date() > far);
    let day = if year || far { at.strftime("%a %-d %B %Y") } else { at.strftime("%a %-d %B") };
    format!("{day}, {}", clock(at.time()))
}

/// How far off `at` is, in whole days of the calendar, never rounded: "Today, in 2 hours", "Today, in 1 hour 30
/// minutes", "Tomorrow", "In 5 days".
pub fn distance_line(at: &Zoned, now: &Zoned) -> String {
    let days = days_between(now.date(), at.date());
    match days {
        0 => {
            let minutes = (at.timestamp().as_second() - now.timestamp().as_second()).max(0) / 60;
            format!("Today, in {}", length_words(minutes))
        }
        1 => "Tomorrow".to_owned(),
        days => format!("In {days} days"),
    }
}

fn days_between(from: Date, to: Date) -> i64 {
    from.until(to).map(|span| i64::from(span.get_days())).unwrap_or(0)
}

/// "2 hours", "1 hour 30 minutes", "5 minutes".
fn length_words(minutes: i64) -> String {
    let unit = |count: i64, one: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {one}s") };
    match (minutes / 60, minutes % 60) {
        (0, minutes) => unit(minutes, "minute"),
        (hours, 0) => unit(hours, "hour"),
        (hours, minutes) => format!("{} {}", unit(hours, "hour"), unit(minutes, "minute")),
    }
}

/// The dim line for text that gives no row: why, where it can be said.
pub fn unread_line(unread: Unread) -> String {
    match unread {
        Unread::Nothing => "Not read as a time. Try “fri 14”, “2 hours” or “3/1 9:00”.".to_owned(),
        Unread::NotADate { day, month } => {
            let name = jiff::civil::date(2000, month.clamp(1, 12), 1).strftime("%B").to_string();
            format!("{day} {name} is not a date.")
        }
        Unread::Mismatch { date } => format!("{} is a {}.", date.strftime("%-d %B %Y"), date.strftime("%A")),
    }
}

/// The ID of a typed row: the purpose's key, `at`, and the Unix second (`snooze:at:1798808400`).
pub fn typed_id(purpose: Purpose, at: u64) -> String {
    format!("{}:at:{at}", purpose.key())
}

/// The moment a typed row carries, from its ID.
pub fn typed_at(purpose: Purpose, id: &str) -> Option<u64> {
    id.strip_prefix(purpose.key())?.strip_prefix(":at:")?.parse().ok()
}

/// Why a reading cannot be done now, where it cannot.
fn cannot(purpose: Purpose, reading: &Reading, now: &Zoned) -> Option<String> {
    let at = reading.at.timestamp();
    if at <= now.timestamp() {
        return Some("has passed".to_owned());
    }
    if at.as_second() - now.timestamp().as_second() < purpose.soonest() * 60 {
        return Some(purpose.too_soon());
    }
    if let Some(latest) = purpose.latest()
        && u64::try_from(at.as_second() - now.timestamp().as_second()).is_ok_and(|ahead| ahead > latest)
    {
        return Some(purpose.too_late());
    }
    None
}

/// A typed reading's row: the verb and the moment, how far off under it (a week typed named first: "Week 2 · In 12
/// days").
fn typed_row(purpose: Purpose, reading: &Reading, now: &Zoned, clock: &dyn Fn(Time) -> String) -> Row {
    let at = u64::try_from(reading.at.timestamp().as_second()).unwrap_or(0);
    let distance = distance_line(&reading.at, now);
    let detail = match reading.week {
        Some(number) => format!("Week {number} · {distance}"),
        None => distance,
    };
    Row::new(typed_id(purpose, at), RowKind::Command, format!("{} {}", purpose.verb(), date_line(&reading.at, now, reading.year, clock))).detail(Some(detail))
}

/// The rows read from `text` for `purpose`: a reading that is one of Proton's times (`own`) is Proton's row; another is
/// a row of its own where the plan has custom times (`custom`), else left out; one that cannot be done is left out.
/// Where no reading can be done, the first alone, dimmed and saying why. Four at most, one per moment; for text read as
/// nothing, no row and the dim line.
pub fn rows(purpose: Purpose, text: &str, now: &Zoned, writing: Writing, own: &[Own], custom: &Custom, clock: &dyn Fn(Time) -> String) -> Typed {
    let read = purpose.read(text, now, writing);
    let Some(first) = read.readings.first() else {
        return Typed { rows: Vec::new(), line: read.unread.map(unread_line) };
    };
    let mut rows: Vec<Row> = Vec::new();
    for reading in &read.readings {
        let at = u64::try_from(reading.at.timestamp().as_second()).unwrap_or(0);
        let row = match own.iter().find(|own| own.at == at) {
            Some(own) => own_row(own, now, clock),
            None if cannot(purpose, reading, now).is_some() || !custom.all() => continue,
            None => typed_row(purpose, reading, now, clock),
        };
        if !rows.iter().any(|known| known.id == row.id) {
            rows.push(row);
        }
    }
    if rows.is_empty() {
        let why = match cannot(purpose, first, now) {
            Some(words) => Note { words, accounts: Vec::new(), held: true },
            None => custom.note(),
        };
        let mut row = typed_row(purpose, first, now, clock);
        row.detail = None;
        rows.push(row.note(Some(why)));
    }
    rows.truncate(typed::MOST);
    Typed { rows, line: None }
}

/// One of Proton's times as its row: Proton's words, the moment under them.
pub fn own_row(own: &Own, now: &Zoned, clock: &dyn Fn(Time) -> String) -> Row {
    let at = jiff::Timestamp::from_second(i64::try_from(own.at).unwrap_or(0)).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(now.time_zone().clone());
    Row::new(own.id.clone(), RowKind::Command, own.title.clone()).detail(Some(date_line(&at, now, false, clock)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    fn now() -> Zoned {
        date(2026, 12, 30).at(15, 0, 0, 0).to_zoned(TimeZone::get("Europe/Copenhagen").expect("a zone")).expect("a time")
    }

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn at(text: &str) -> Zoned {
        format!("{text}[Europe/Copenhagen]").parse().expect("a moment")
    }

    /// "Fri 1 January, 14:00", the year where typed or more than eleven months off; the distance in whole days.
    #[test]
    fn the_lines_say_the_whole_moment() {
        let now = now();
        assert_eq!(date_line(&at("2027-01-01T14:00:00+01:00"), &now, false, &clock), "Fri 1 January, 14:00");
        assert_eq!(date_line(&at("2027-01-01T14:00:00+01:00"), &now, true, &clock), "Fri 1 January 2027, 14:00");
        assert_eq!(date_line(&at("2028-01-01T09:00:00+01:00"), &now, false, &clock), "Sat 1 January 2028, 09:00");
        assert_eq!(date_line(&at("2027-11-29T09:00:00+01:00"), &now, false, &clock), "Mon 29 November, 09:00", "eleven months on");
        assert_eq!(distance_line(&at("2026-12-30T17:00:00+01:00"), &now), "Today, in 2 hours");
        assert_eq!(distance_line(&at("2026-12-30T16:30:00+01:00"), &now), "Today, in 1 hour 30 minutes");
        assert_eq!(distance_line(&at("2026-12-30T20:15:00+01:00"), &now), "Today, in 5 hours 15 minutes");
        assert_eq!(distance_line(&at("2026-12-31T02:30:00+01:00"), &now), "Tomorrow", "whole days, never rounded");
        assert_eq!(distance_line(&at("2027-04-03T09:00:00+02:00"), &now), "In 94 days");
        assert_eq!(unread_line(Unread::NotADate { day: 31, month: 2 }), "31 February is not a date.");
        assert_eq!(unread_line(Unread::Mismatch { date: date(2027, 1, 1) }), "1 January 2027 is a Friday.");
        assert_eq!(unread_line(Unread::Nothing), "Not read as a time. Try “fri 14”, “2 hours” or “3/1 9:00”.");
    }

    /// What a row says can be typed: its date line, read back, is its moment.
    #[test]
    fn what_a_row_says_can_be_typed() {
        let now = now();
        for text in ["fri 14", "2 hours", "3/4", "2027-01-01 14:00", "week 2", "half past 2", "tonight", "2028-01-01", "next friday"] {
            let read = Purpose::Snooze.read(text, &now, Writing::default());
            for reading in &read.readings {
                let line = date_line(&reading.at, &now, reading.year, &clock);
                let again = Purpose::Snooze.read(&line, &now, Writing::default());
                assert_eq!(again.readings.first().map(|again| &again.at), Some(&reading.at), "{text:?} said {line:?}");
            }
        }
    }

    #[test]
    fn the_limits_are_the_fields() {
        assert_eq!((Purpose::Snooze.soonest(), Purpose::ScheduleSend.soonest(), Purpose::Expiration.soonest()), (2, 2, 15));
        assert_eq!(
            (Purpose::Snooze.latest(), Purpose::ScheduleSend.latest(), Purpose::Expiration.latest()),
            (None, Some(90 * 86_400), Some(28 * 86_400))
        );
        let now = now();
        let expire = rows(Purpose::Expiration, "30 dage", &now, Writing::default(), &[], &Custom::All, &clock);
        assert_eq!(expire.rows[0].note.as_ref().map(|note| note.words.as_str()), Some("Proton keeps an expiring message at most 28 days"));
        let soon = rows(Purpose::Expiration, "10 min", &now, Writing::default(), &[], &Custom::All, &clock);
        assert_eq!(soon.rows[0].note.as_ref().map(|note| note.words.as_str()), Some("less than 15 minutes from now"));
        let fine = rows(Purpose::Expiration, "3 dage", &now, Writing::default(), &[], &Custom::All, &clock);
        assert_eq!(fine.rows[0].title, "Expires Sat 2 January, 09:00");
        assert_eq!(typed_at(Purpose::Snooze, &typed_id(Purpose::Snooze, 42)), Some(42));
        assert_eq!(typed_at(Purpose::Expiration, "snooze:at:42"), None);
    }

    /// The Custom… dialogs keep Proton's limits: two minutes ahead for Snooze and Schedule Send, 15 for Expiration,
    /// Schedule Send at most 90 days ahead (as Proton's web client), Expiration 28 days, Snooze no limit.
    #[test]
    fn the_time_dialogs_keep_protons_limits() {
        let day = 86_400;
        assert_eq!(Purpose::ScheduleSend.check(100 + 60, 100), Err("Choose a time at least two minutes from now"));
        assert_eq!(Purpose::ScheduleSend.check(100 + 120, 100), Ok(()));
        assert_eq!(Purpose::ScheduleSend.check(100 + 90 * day, 100), Ok(()), "the 90th day is allowed");
        assert_eq!(Purpose::ScheduleSend.check(100 + 90 * day + 1, 100), Err("Proton schedules a message at most 90 days ahead"));
        assert_eq!(Purpose::Snooze.check(100 + 119, 100), Err("Choose a time at least two minutes from now"));
        assert_eq!(Purpose::Snooze.check(100 + 400 * day, 100), Ok(()), "a snooze has no latest");
        assert_eq!(Purpose::Expiration.check(100 + 29 * day, 100), Err("Proton keeps an expiring message at most 28 days"));
        assert_eq!(Purpose::Expiration.check(100 + 600, 100), Err("Choose a time at least 15 minutes from now"));
        assert_eq!(Purpose::Expiration.suggested(None, 100), 100 + day);
        assert_eq!(Purpose::ScheduleSend.suggested(Some(5000), 100), 5000);
        assert_eq!(Purpose::Expiration.said(1_798_441_200, &now(), &|at| at.strftime("%H:%M").to_string()), "Expires Monday 28 December at 08:00");
        assert_eq!(Purpose::of_wire("expiry"), Some(Purpose::Expiration));
        assert_eq!(Purpose::of_wire("schedule"), Some(Purpose::ScheduleSend));
        assert_eq!(Purpose::of_wire("other"), None);
    }

    /// A typed time past Schedule Send's 90 days is one dimmed row saying why, and one within them is a row.
    #[test]
    fn schedule_send_is_held_to_ninety_days() {
        let now = now();
        let far = rows(Purpose::ScheduleSend, "2027-06-01 10:00", &now, Writing::default(), &[], &Custom::All, &clock);
        assert_eq!(far.rows.len(), 1);
        assert_eq!(far.rows[0].note.as_ref().map(|note| note.words.as_str()), Some("Proton schedules a message at most 90 days ahead"));
        let near = rows(Purpose::ScheduleSend, "2027-02-01 10:00", &now, Writing::default(), &[], &Custom::All, &clock);
        assert_eq!(near.rows[0].title, "Schedule Send Mon 1 February 2027, 10:00");
        assert!(near.rows[0].note.is_none());
    }
}
