//! The words of an event's card (DESIGN.md, "The event line"): what each line of the read-first popover says, the
//! same on every platform. When reads as one sentence on two lines ("Wednesday 30 December", "10:00 to 11:00 · 1 hour
//! · every Wednesday"), the year only where it is not this one; an event's length as people say it; the invitees'
//! answers counted ("2 going · 1 maybe · 2 not answered").

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::recurrence::When;
use crate::view::DateNames;

/// Minutes in a day.
const DAY: i64 = 1_440;

/// A day as the card reads it: "Wednesday 30 December", with its year only where it is not `today`'s, in the names of
/// the person's language (`names`, which the platform gives).
pub fn long_day(date: Date, today: Date, names: &DateNames) -> String {
    names.day_in_full(date, date.year() != today.year())
}

/// A day as a date button says it, short: "Wed 30 Dec", with its year only where it is not `today`'s ("Fri 1 Jan
/// 2027"); and in full for a screen reader, the same way (the overhaul review's V10: dates written one way, the year
/// only where it says something).
pub fn short_day(date: Date, today: Date, names: &DateNames) -> (String, String) {
    let year = date.year() != today.year();
    (names.short_day(date, year), names.day_in_full(date, year))
}

/// An invitee's name as the card's people line says it: "Bo Lund (optional)" for one optional rather than
/// required (decided by the orchestrator, 2026-12-30).
pub fn invitee_name(name: &str, optional: bool) -> String {
    if optional { format!("{name} (optional)") } else { name.to_owned() }
}

/// An event's length in words: "30 minutes", "1 hour", "1.5 hours", "1 hour 15 minutes", "1 day 2 hours", as the
/// event form's length says it spelled out.
pub fn length(minutes: i64) -> String {
    let minutes = minutes.max(0);
    let (days, rest) = (minutes / DAY, minutes % DAY);
    let (hours, mins) = (rest / 60, rest % 60);
    let unit = |count: i64, one: &str, many: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {many}") };
    if days == 0 && mins == 30 && hours > 0 {
        return format!("{hours}.5 hours");
    }
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(unit(days, "day", "days"));
    }
    if hours > 0 {
        parts.push(unit(hours, "hour", "hours"));
    }
    if mins > 0 || parts.is_empty() {
        parts.push(unit(mins, "minute", "minutes"));
    }
    parts.join(" ")
}

/// When an occurrence is, in `zone`, as the card's two lines: the day (or days), then the times and the length. A
/// timed event within one day: ("Wednesday 30 December", "10:00 to 11:00 · 1 hour"); over midnight: ("Wednesday 30
/// December, 22:00", "to Thursday 31 December, 01:00 · 3 hours"); a whole day: ("Wednesday 30 December", "All day");
/// several: ("Wednesday 30 December to Friday 1 January", "All day · 3 days"). `clock` writes a time of day as the
/// desktop's clock does, `names` the days' and months' in the person's language.
pub fn when_lines(when: &When, zone: &TimeZone, today: Date, clock: impl Fn(Time) -> String, names: &DateNames) -> (String, String) {
    let long_day = |date: Date, today: Date| long_day(date, today, names);
    match when {
        When::AllDay { first, last } if first == last => (long_day(*first, today), "All day".to_owned()),
        When::AllDay { first, last } => {
            let days = (*last - *first).get_days() + 1;
            (format!("{} to {}", long_day(*first, today), long_day(*last, today)), format!("All day · {days} days"))
        }
        When::Timed { start, end } => {
            let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone()));
            let minutes = (end.timestamp().as_second() - start.timestamp().as_second()) / 60;
            // An end at midnight is the end of the start's day, not the next day's start.
            let same_day = start.date() == end.date() || (end.time() == Time::midnight() && start.date().tomorrow().ok() == Some(end.date()));
            if same_day {
                (long_day(start.date(), today), format!("{} to {} · {}", clock(start.time()), clock(end.time()), length(minutes)))
            } else {
                (
                    format!("{}, {}", long_day(start.date(), today), clock(start.time())),
                    format!("to {}, {} · {}", long_day(end.date(), today), clock(end.time()), length(minutes)),
                )
            }
        }
    }
}

/// The repeat as the When line ends with it: a rule's words with a small first letter ("every week on Wednesday"),
/// or "repeats" where the words are not known yet or the rule is beyond them.
pub fn repeat_tail(words: Option<&str>) -> String {
    match words.map(str::trim).filter(|words| !words.is_empty()) {
        Some(words) => {
            let mut letters = words.chars();
            letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
        }
        None => "repeats".to_owned(),
    }
}

/// The invitees' answers counted, for the line under their names: "2 going · 1 maybe · 1 not going · 2 not
/// answered", each part only where it counts any.
pub fn answers_counted(going: usize, maybe: usize, not_going: usize, not_answered: usize) -> String {
    [(going, "going"), (maybe, "maybe"), (not_going, "not going"), (not_answered, "not answered")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, words)| format!("{count} {words}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn at(day: Date, hour: i8, minute: i8) -> jiff::Zoned {
        day.at(hour, minute, 0, 0).to_zoned(TimeZone::get("Europe/Copenhagen").expect("a zone")).expect("a time")
    }

    #[test]
    fn a_length_is_said_as_people_say_it() {
        assert_eq!(length(30), "30 minutes");
        assert_eq!(length(60), "1 hour");
        assert_eq!(length(90), "1.5 hours");
        assert_eq!(length(75), "1 hour 15 minutes");
        assert_eq!(length(1), "1 minute");
        assert_eq!(length(0), "0 minutes");
        assert_eq!(length(DAY + 120), "1 day 2 hours");
    }

    /// The When line reads as one sentence: the day first, then the times and the length; the year only where it is
    /// not this one; over midnight the end's day is said.
    #[test]
    fn when_reads_as_one_sentence() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let today = date(2026, 12, 29);
        let wednesday = date(2026, 12, 30);
        let timed = When::Timed { start: at(wednesday, 10, 0), end: at(wednesday, 11, 0) };
        assert_eq!(when_lines(&timed, &zone, today, clock, &DateNames::default()), ("Wednesday 30 December".to_owned(), "10:00 to 11:00 · 1 hour".to_owned()));
        let to_midnight = When::Timed { start: at(wednesday, 22, 0), end: at(date(2026, 12, 31), 0, 0) };
        assert_eq!(when_lines(&to_midnight, &zone, today, clock, &DateNames::default()).1, "22:00 to 00:00 · 2 hours", "an end at midnight is the same day's");
        let over = When::Timed { start: at(wednesday, 22, 0), end: at(date(2026, 12, 31), 1, 0) };
        assert_eq!(
            when_lines(&over, &zone, today, clock, &DateNames::default()),
            ("Wednesday 30 December, 22:00".to_owned(), "to Thursday 31 December, 01:00 · 3 hours".to_owned())
        );
        let next_year = When::AllDay { first: date(2027, 1, 1), last: date(2027, 1, 1) };
        assert_eq!(when_lines(&next_year, &zone, today, clock, &DateNames::default()), ("Friday 1 January 2027".to_owned(), "All day".to_owned()));
        let days = When::AllDay { first: wednesday, last: date(2026, 12, 31) };
        assert_eq!(when_lines(&days, &zone, today, clock, &DateNames::default()), ("Wednesday 30 December to Thursday 31 December".to_owned(), "All day · 2 days".to_owned()));
    }

    #[test]
    fn the_repeat_and_the_answers_end_their_lines() {
        assert_eq!(repeat_tail(Some("Every week on Wednesday")), "every week on Wednesday");
        assert_eq!(repeat_tail(None), "repeats");
        assert_eq!(repeat_tail(Some(" ")), "repeats");
        assert_eq!(answers_counted(2, 1, 0, 2), "2 going · 1 maybe · 2 not answered");
        assert_eq!(answers_counted(0, 0, 0, 0), "");
    }

    /// A date button says the day short, its year only where it is not this one; an optional invitee is said so.
    #[test]
    fn a_date_button_leaves_this_year_out() {
        let today = date(2026, 12, 30);
        assert_eq!(short_day(date(2026, 12, 31), today, &DateNames::default()), ("Thu 31 Dec".to_owned(), "Thursday 31 December".to_owned()));
        assert_eq!(short_day(date(2027, 1, 1), today, &DateNames::default()), ("Fri 1 Jan 2027".to_owned(), "Friday 1 January 2027".to_owned()));
        // In another language: the names are the platform's, never the library's English.
        let danish = DateNames {
            months: ["januar", "februar", "marts", "april", "maj", "juni", "juli", "august", "september", "oktober", "november", "december"].map(str::to_owned),
            short_months: ["jan", "feb", "mar", "apr", "maj", "jun", "jul", "aug", "sep", "okt", "nov", "dec"].map(str::to_owned),
            short_weekdays: ["man", "tir", "ons", "tor", "fre", "lør", "søn"].map(str::to_owned),
            weekdays: ["mandag", "tirsdag", "onsdag", "torsdag", "fredag", "lørdag", "søndag"].map(str::to_owned),
        };
        assert_eq!(short_day(date(2027, 1, 1), today, &danish), ("fre 1 jan 2027".to_owned(), "fredag 1 januar 2027".to_owned()));
        assert_eq!(long_day(date(2026, 12, 31), today, &danish), "torsdag 31 december");
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let timed = When::Timed { start: at(date(2026, 12, 30), 10, 0), end: at(date(2026, 12, 30), 11, 0) };
        assert_eq!(when_lines(&timed, &zone, today, clock, &danish).0, "onsdag 30 december");
        assert_eq!(invitee_name("Bo Lund", true), "Bo Lund (optional)");
        assert_eq!(invitee_name("Bo Lund", false), "Bo Lund");
    }
}
