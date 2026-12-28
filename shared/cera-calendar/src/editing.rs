//! What making and changing an event means in time, worked out in the core so both platforms do the same (DESIGN.md,
//! "Making and changing events"; `docs/design/drag-and-drop.md`, 5): the time a drag across empty time makes, a
//! double click's hour, where a moved or resized event goes, all snapped to a quarter of an hour; an occurrence's
//! times moved to a new start, by whole days, or given a new end, each end keeping its own zone; a time of day as
//! typed; Proton's choices for repeating and for reminders; a week's number.
//!
//! Repeating follows the web calendar's form (WebClients, `modelToFrequencyProperties.ts`) and week numbers its grid
//! (`DayGrid.tsx`).
//!
//! Times are the views' minutes ([`Minutes`]): wall-clock minutes in the zone shown, which [`crate::view::event_of`]
//! gives the views, so a pointer's place in a grid reads as the same minutes the layout drew it at.

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{ToSpan as _, Zoned};

use crate::layout::{MINUTES_PER_DAY, Minutes, day_of};
use crate::recurrence::When;
use crate::view::{day_number, minutes_of};

/// What times snap to as they are dragged: a quarter of an hour, as Calendar.app and the web calendar snap.
pub const SNAP: Minutes = 15;

/// How long an event made with a double click (or Return on an empty slot) lasts.
pub const DEFAULT_LENGTH: Minutes = 60;

/// The quarter `at` falls in.
pub fn snap_down(at: Minutes) -> Minutes {
    at.div_euclid(SNAP) * SNAP
}

/// The quarter that ends at or after `at`.
pub fn snap_up(at: Minutes) -> Minutes {
    -snap_down(-at)
}

/// The quarter nearest `at`.
pub fn snap(at: Minutes) -> Minutes {
    snap_down(at + SNAP / 2)
}

/// A drag across empty time from `from` to `to`, either way: every quarter both touch, at least one.
pub fn swept(from: Minutes, to: Minutes) -> (Minutes, Minutes) {
    let start = snap_down(from.min(to));
    (start, snap_up(from.max(to)).max(start + SNAP))
}

/// A double click at `at`: an hour from the quarter it falls in.
pub fn hour_at(at: Minutes) -> (Minutes, Minutes) {
    let start = snap_down(at);
    (start, start + DEFAULT_LENGTH)
}

/// An event from `start` to `end`, grabbed at `grabbed` and now held at `pointer`: it starts as far on as the
/// pointer moved, at the nearest quarter, and keeps its length.
pub fn moved(start: Minutes, end: Minutes, grabbed: Minutes, pointer: Minutes) -> (Minutes, Minutes) {
    let new_start = snap(start + pointer - grabbed);
    (new_start, new_start + (end - start))
}

/// An event starting at `start` whose end is dragged to `pointer`: the nearest quarter, a quarter after the start at
/// the least.
pub fn resized(start: Minutes, pointer: Minutes) -> Minutes {
    snap(pointer).max(start + SNAP)
}

/// An event ending at `end` whose top edge is dragged to `pointer`: the nearest quarter, a quarter before the end at
/// the latest.
pub fn resized_start(end: Minutes, pointer: Minutes) -> Minutes {
    snap(pointer).min(end - SNAP)
}

/// A drag across days (the all-day row, Month): from the earlier day to the later.
pub fn days_swept(from: Date, to: Date) -> (Date, Date) {
    (from.min(to), from.max(to))
}

/// The views' minutes as a wall-clock time.
pub fn civil(at: Minutes) -> DateTime {
    let day = Date::constant(1970, 1, 1).checked_add(day_of(at).days()).unwrap_or(Date::constant(1970, 1, 1));
    let minute = at.rem_euclid(MINUTES_PER_DAY);
    #[allow(clippy::cast_possible_truncation, reason = "a minute of the day is below 1440")]
    day.at((minute / 60) as i8, (minute % 60) as i8, 0, 0)
}

/// The views' minutes as a time in `zone` (a time a change to summer time skips is read as the web calendar reads
/// it, after the gap).
pub fn zoned(at: Minutes, zone: &TimeZone) -> Result<Zoned, jiff::Error> {
    civil(at).to_zoned(zone.clone())
}

/// A timed event from `start` to `end` in `zone`, the views' minutes.
pub fn timed(start: Minutes, end: Minutes, zone: &TimeZone) -> Result<When, jiff::Error> {
    Ok(When::Timed { start: zoned(start, zone)?, end: zoned(end.max(start), zone)? })
}

/// `when` moved to start at `start` (the views' minutes in `zone`), as long as it was: a timed one in its own zones,
/// an all-day one by the days between its first day and `start`'s.
pub fn starting_at(when: &When, start: Minutes, zone: &TimeZone) -> Result<When, jiff::Error> {
    match when {
        When::AllDay { first, last } => {
            let days = day_of(start) - day_number(*first);
            Ok(When::AllDay { first: first.checked_add(days.days())?, last: last.checked_add(days.days())? })
        }
        When::Timed { start: was, end } => {
            let length = end.timestamp().duration_since(was.timestamp());
            let new_start = zoned(start, zone)?.with_time_zone(was.time_zone().clone());
            let new_end = new_start.timestamp().checked_add(length)?.to_zoned(end.time_zone().clone());
            Ok(When::Timed { start: new_start, end: new_end })
        }
    }
}

/// `when` moved by `days` whole days at the same time of day in `zone` (Month's drag, a day by the keys).
pub fn by_days(when: &When, days: i64, zone: &TimeZone) -> Result<When, jiff::Error> {
    match when {
        When::AllDay { .. } => starting_at(when, start_minutes(when, zone) + days * MINUTES_PER_DAY, zone),
        When::Timed { start, .. } => {
            let here = start.with_time_zone(zone.clone()).datetime();
            starting_at(when, minutes_of(here.checked_add(days.days())?), zone)
        }
    }
}

/// `when` moved by `minutes` on the clock in `zone` (the keys' 15 minutes).
pub fn by_minutes(when: &When, minutes: Minutes, zone: &TimeZone) -> Result<When, jiff::Error> {
    starting_at(when, start_minutes(when, zone) + minutes, zone)
}

/// `when` ending at `end` (the views' minutes in `zone`), its end's own zone kept; an all-day one on `end`'s day.
pub fn ending_at(when: &When, end: Minutes, zone: &TimeZone) -> Result<When, jiff::Error> {
    match when {
        When::AllDay { first, .. } => {
            let last = Date::constant(1970, 1, 1).checked_add(day_of(end).days())?;
            Ok(When::AllDay { first: *first, last: last.max(*first) })
        }
        When::Timed { start, end: was } => {
            let new_end = zoned(end, zone)?.with_time_zone(was.time_zone().clone());
            let new_end = if new_end.timestamp() < start.timestamp() { start.with_time_zone(was.time_zone().clone()) } else { new_end };
            Ok(When::Timed { start: start.clone(), end: new_end })
        }
    }
}

/// `when` starting at `start` (the views' minutes in `zone`), its end where it was: the top edge dragged. Each end
/// keeps its own zone; an all-day one starts on `start`'s day, its last day at the latest.
pub fn starting_only(when: &When, start: Minutes, zone: &TimeZone) -> Result<When, jiff::Error> {
    match when {
        When::AllDay { last, .. } => {
            let first = Date::constant(1970, 1, 1).checked_add(day_of(start).days())?;
            Ok(When::AllDay { first: first.min(*last), last: *last })
        }
        When::Timed { start: was, end } => {
            let new_start = zoned(start, zone)?.with_time_zone(was.time_zone().clone());
            let new_start = if new_start.timestamp() > end.timestamp() { end.with_time_zone(was.time_zone().clone()) } else { new_start };
            Ok(When::Timed { start: new_start, end: end.clone() })
        }
    }
}

/// Where `when` starts, as the views' minutes in `zone`.
pub fn start_minutes(when: &When, zone: &TimeZone) -> Minutes {
    match when {
        When::AllDay { first, .. } => day_number(*first) * MINUTES_PER_DAY,
        When::Timed { start, .. } => minutes_of(start.with_time_zone(zone.clone()).datetime()),
    }
}

/// A time of day as a person types it: "14:30", "14.30", "1430", "9", "9:05", "2:30 pm", "2pm", "12 am".
pub fn parse_clock(text: &str) -> Option<Time> {
    let lower = text.trim().to_lowercase();
    let (digits, meridiem) = match lower.strip_suffix("am").or_else(|| lower.strip_suffix("a.m.")) {
        Some(rest) => (rest.trim().to_owned(), Some(false)),
        None => match lower.strip_suffix("pm").or_else(|| lower.strip_suffix("p.m.")) {
            Some(rest) => (rest.trim().to_owned(), Some(true)),
            None => (lower.clone(), None),
        },
    };
    let (hour, minute): (i64, i64) = match digits.split_once([':', '.']) {
        Some((hour, minute)) if !minute.is_empty() && minute.len() <= 2 => (hour.trim().parse().ok()?, minute.trim().parse().ok()?),
        Some(_) => return None,
        None if digits.len() >= 3 && digits.len() <= 4 && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
            let (hour, minute) = digits.split_at(digits.len() - 2);
            (hour.parse().ok()?, minute.parse().ok()?)
        }
        None => (digits.parse().ok()?, 0),
    };
    let hour = match meridiem {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(false) => hour % 12,
        Some(true) => hour % 12 + 12,
        None => hour,
    };
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, reason = "checked to be within a day above")]
    Some(Time::constant(hour as i8, minute as i8, 0, 0))
}

/// How an event repeats, as Proton's web calendar offers it (`modelToFrequencyProperties`): never, every day, week,
/// month or year, or a rule of its own, which a change keeps as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repeat {
    Never,
    Daily,
    Weekly,
    Monthly,
    Yearly,
    /// Any other rule, as its RRULE value.
    Custom(String),
}

impl Repeat {
    /// The choices a form offers, in the web calendar's order (a custom rule is added where the event has one).
    pub const CHOICES: [Repeat; 5] = [Repeat::Never, Repeat::Daily, Repeat::Weekly, Repeat::Monthly, Repeat::Yearly];

    /// The choice an event's rule (its RRULE value) is.
    pub fn of(rule: Option<&str>) -> Repeat {
        let Some(rule) = rule.map(str::trim).filter(|rule| !rule.is_empty()) else { return Repeat::Never };
        let mut frequency = None;
        for part in rule.split(';') {
            match part.split_once('=') {
                Some(("FREQ", value)) => frequency = Some(value),
                // The web calendar writes no interval of 1 and Proton keeps the week's start as it likes.
                Some(("INTERVAL", "1") | ("WKST", _)) => {}
                _ => return Repeat::Custom(rule.to_owned()),
            }
        }
        match frequency {
            Some("DAILY") => Repeat::Daily,
            Some("WEEKLY") => Repeat::Weekly,
            Some("MONTHLY") => Repeat::Monthly,
            Some("YEARLY") => Repeat::Yearly,
            _ => Repeat::Custom(rule.to_owned()),
        }
    }

    /// Its RRULE value, as the web calendar writes it: the frequency alone, the day or date coming from the start.
    pub fn rule(&self) -> Option<String> {
        match self {
            Repeat::Never => None,
            Repeat::Daily => Some("FREQ=DAILY".to_owned()),
            Repeat::Weekly => Some("FREQ=WEEKLY".to_owned()),
            Repeat::Monthly => Some("FREQ=MONTHLY".to_owned()),
            Repeat::Yearly => Some("FREQ=YEARLY".to_owned()),
            Repeat::Custom(rule) => Some(rule.clone()),
        }
    }

    /// Its words in a form.
    pub fn title(&self) -> &'static str {
        match self {
            Repeat::Never => "Never",
            Repeat::Daily => "Every Day",
            Repeat::Weekly => "Every Week",
            Repeat::Monthly => "Every Month",
            Repeat::Yearly => "Every Year",
            Repeat::Custom(_) => "Custom",
        }
    }
}

/// The reminders a form offers for a timed event, in minutes before its start: at the start, minutes, hours, a day,
/// two days and a week before. Proton keeps any number of minutes, hours, days or weeks (the web calendar types
/// them); one an event has otherwise is offered beside these.
pub const TIMED_REMINDERS: [i64; 10] = [0, 5, 10, 15, 30, 60, 120, 1_440, 2_880, 10_080];

/// The reminders a form offers for an all-day event, in minutes before its midnight: on the day at 9:00, and the day,
/// two days and a week before at 9:00.
pub const ALL_DAY_REMINDERS: [i64; 4] = [-540, 900, 2_340, 9_540];

/// A reminder's words: "At the start", "10 minutes before", "1 hour before", "On the day at 09:00", "1 day before at
/// 09:00". `clock` writes a time of day as the desktop's clock does.
pub fn reminder_words(minutes_before: i64, all_day: bool, clock: impl Fn(Time) -> String) -> String {
    let unit = |count: i64, one: &str, many: &str| if count == 1 { format!("1 {one}") } else { format!("{count} {many}") };
    if all_day {
        // Before midnight, so the day before at the time it leaves; after it, that day.
        let days = minutes_before.div_euclid(MINUTES_PER_DAY) + 1;
        let left = (MINUTES_PER_DAY - minutes_before.rem_euclid(MINUTES_PER_DAY)).rem_euclid(MINUTES_PER_DAY);
        let (days, left) = if minutes_before <= 0 { (0, -minutes_before) } else { (days, left) };
        #[allow(clippy::cast_possible_truncation, reason = "a minute of the day is below 1440")]
        let at = clock(Time::constant((left / 60 % 24) as i8, (left % 60) as i8, 0, 0));
        return match days {
            0 => format!("On the day at {at}"),
            7 => format!("1 week before at {at}"),
            days => format!("{} before at {at}", unit(days, "day", "days")),
        };
    }
    match minutes_before {
        0 => "At the start".to_owned(),
        before if before < 0 => format!("{} after the start", unit(-before, "minute", "minutes")),
        before if before % 10_080 == 0 => format!("{} before", unit(before / 10_080, "week", "weeks")),
        before if before % 1_440 == 0 => format!("{} before", unit(before / 1_440, "day", "days")),
        before if before % 60 == 0 => format!("{} before", unit(before / 60, "hour", "hours")),
        before => format!("{} before", unit(before, "minute", "minutes")),
    }
}

/// The number of the week a row of `days` days from `first` shows, as the web calendar numbers it: the ISO week of
/// its Monday, else of its middle day.
pub fn week_number(first: Date, days: i64) -> i8 {
    let day = (0..days.max(1))
        .filter_map(|index| first.checked_add(index.days()).ok())
        .find(|date| date.weekday() == Weekday::Monday)
        .unwrap_or_else(|| first.checked_add((days.max(1) / 2).days()).unwrap_or(first));
    day.iso_week_date().week()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::start_of;
    use jiff::civil::date;

    fn at(day: Date, hour: i8, minute: i8) -> Minutes {
        minutes_of(day.at(hour, minute, 0, 0))
    }

    #[test]
    fn drags_snap_to_quarters() {
        let monday = date(2027, 2, 1);
        assert_eq!(swept(at(monday, 10, 7), at(monday, 11, 20)), (at(monday, 10, 0), at(monday, 11, 30)));
        assert_eq!(swept(at(monday, 11, 20), at(monday, 10, 7)), (at(monday, 10, 0), at(monday, 11, 30)), "dragged upwards");
        assert_eq!(swept(at(monday, 10, 7), at(monday, 10, 7)), (at(monday, 10, 0), at(monday, 10, 15)), "a quarter at least");
        assert_eq!(hour_at(at(monday, 14, 50)), (at(monday, 14, 45), at(monday, 15, 45)));
        // Grabbed at 10:20, an event of 10:10 to 11:10 held at 13:02 starts at the quarter nearest 12:52.
        assert_eq!(moved(at(monday, 10, 10), at(monday, 11, 10), at(monday, 10, 20), at(monday, 13, 2)), (at(monday, 12, 45), at(monday, 13, 45)));
        // Across days: the grid's minutes run on through the week.
        let tuesday = date(2027, 2, 2);
        assert_eq!(moved(at(monday, 9, 0), at(monday, 10, 0), at(monday, 9, 30), at(tuesday, 14, 30)).0, at(tuesday, 14, 0));
        assert_eq!(resized(at(monday, 9, 0), at(monday, 9, 2)), at(monday, 9, 15), "a quarter at the least");
        assert_eq!(resized(at(monday, 9, 0), at(monday, 11, 8)), at(monday, 11, 15));
        assert_eq!(days_swept(tuesday, monday), (monday, tuesday));
        assert_eq!(resized_start(at(monday, 11, 0), at(monday, 9, 8)), at(monday, 9, 15), "the top edge snaps too");
        assert_eq!(resized_start(at(monday, 11, 0), at(monday, 11, 40)), at(monday, 10, 45), "a quarter before the end at the latest");
        assert_eq!(snap_down(-1), -15);
        assert_eq!(snap_up(16), 30);
    }

    #[test]
    fn the_top_edge_moves_the_start_alone() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let tokyo = TimeZone::get("Asia/Tokyo").expect("a zone");
        let start = date(2027, 2, 1).at(10, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
        let end = date(2027, 2, 1).at(12, 0, 0, 0).to_zoned(zone.clone()).expect("a time").with_time_zone(tokyo.clone());
        let when = When::Timed { start, end: end.clone() };
        let When::Timed { start: earlier, end: kept } = starting_only(&when, at(date(2027, 2, 1), 8, 30), &zone).expect("moved") else { panic!("timed") };
        assert_eq!((earlier.with_time_zone(zone.clone()).datetime(), kept), (date(2027, 2, 1).at(8, 30, 0, 0), end), "the end and its zone stay");
        let days = When::AllDay { first: date(2027, 2, 3), last: date(2027, 2, 5) };
        assert_eq!(starting_only(&days, at(date(2027, 2, 1), 0, 0), &zone).expect("moved"), When::AllDay { first: date(2027, 2, 1), last: date(2027, 2, 5) });
        assert_eq!(starting_only(&days, at(date(2027, 2, 9), 0, 0), &zone).expect("moved"), When::AllDay { first: date(2027, 2, 5), last: date(2027, 2, 5) });
    }

    #[test]
    fn a_moved_occurrence_keeps_its_length_and_zones() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let tokyo = TimeZone::get("Asia/Tokyo").expect("a zone");
        // 10:00 to 11:30 in Copenhagen, written in Tokyo's zone.
        let start = date(2027, 2, 1).at(10, 0, 0, 0).to_zoned(zone.clone()).expect("a time").with_time_zone(tokyo.clone());
        let end = start.checked_add(90.minutes()).expect("later");
        let when = When::Timed { start, end };
        let moved = starting_at(&when, at(date(2027, 2, 3), 14, 15), &zone).expect("moved");
        let When::Timed { start, end } = &moved else { panic!("timed") };
        assert_eq!(start.time_zone(), &tokyo, "its own zone stays");
        assert_eq!(start.with_time_zone(zone.clone()).datetime(), date(2027, 2, 3).at(14, 15, 0, 0));
        assert_eq!(end.timestamp().duration_since(start.timestamp()), jiff::SignedDuration::from_mins(90));
        let next_day = by_days(&moved, 1, &zone).expect("a day on");
        assert_eq!(start_minutes(&next_day, &zone), at(date(2027, 2, 4), 14, 15));
        assert_eq!(start_minutes(&by_minutes(&moved, -15, &zone).expect("earlier"), &zone), at(date(2027, 2, 3), 14, 0));
        let longer = ending_at(&moved, at(date(2027, 2, 3), 17, 0), &zone).expect("longer");
        let When::Timed { end: longer_end, .. } = &longer else { panic!("timed") };
        assert_eq!(longer_end.with_time_zone(zone.clone()).time(), Time::constant(17, 0, 0, 0));
        assert_eq!(longer_end.time_zone(), &tokyo);

        // Across the change to summer time a day's move keeps the time on the clock.
        let before = timed(at(date(2027, 3, 27), 10, 0), at(date(2027, 3, 27), 11, 0), &zone).expect("timed");
        let after = by_days(&before, 1, &zone).expect("a day on");
        assert_eq!(start_minutes(&after, &zone), at(date(2027, 3, 28), 10, 0));

        let days = When::AllDay { first: date(2027, 2, 1), last: date(2027, 2, 2) };
        assert_eq!(by_days(&days, 3, &zone).expect("moved"), When::AllDay { first: date(2027, 2, 4), last: date(2027, 2, 5) });
        assert_eq!(starting_at(&days, start_of(date(2027, 1, 30)), &zone).expect("moved"), When::AllDay { first: date(2027, 1, 30), last: date(2027, 1, 31) });
        assert_eq!(ending_at(&days, start_of(date(2027, 1, 20)), &zone).expect("kept"), When::AllDay { first: date(2027, 2, 1), last: date(2027, 2, 1) }, "never before its first day");
    }

    #[test]
    fn a_time_of_day_is_read_as_typed() {
        let time = |hour, minute| Some(Time::constant(hour, minute, 0, 0));
        assert_eq!(parse_clock("14:30"), time(14, 30));
        assert_eq!(parse_clock(" 9.05 "), time(9, 5));
        assert_eq!(parse_clock("1430"), time(14, 30));
        assert_eq!(parse_clock("930"), time(9, 30));
        assert_eq!(parse_clock("9"), time(9, 0));
        assert_eq!(parse_clock("2:30 PM"), time(14, 30));
        assert_eq!(parse_clock("2pm"), time(14, 0));
        assert_eq!(parse_clock("12 am"), time(0, 0));
        assert_eq!(parse_clock("12pm"), time(12, 0));
        for wrong in ["", "25:00", "10:75", "noon", "13pm", "10:", "1:234"] {
            assert_eq!(parse_clock(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn repeating_is_protons_choices_and_a_rule_of_its_own_is_kept() {
        assert_eq!(Repeat::of(None), Repeat::Never);
        assert_eq!(Repeat::of(Some("FREQ=WEEKLY")), Repeat::Weekly);
        assert_eq!(Repeat::of(Some("FREQ=DAILY;INTERVAL=1")), Repeat::Daily);
        let custom = Repeat::of(Some("FREQ=WEEKLY;BYDAY=MO,WE"));
        assert_eq!(custom, Repeat::Custom("FREQ=WEEKLY;BYDAY=MO,WE".to_owned()));
        assert_eq!(custom.rule().as_deref(), Some("FREQ=WEEKLY;BYDAY=MO,WE"), "kept as it was");
        assert_eq!(Repeat::Monthly.rule().as_deref(), Some("FREQ=MONTHLY"));
        assert_eq!(Repeat::Never.rule(), None);
        assert_eq!(Repeat::of(Some("FREQ=YEARLY;COUNT=3")).title(), "Custom");
    }

    #[test]
    fn reminders_say_when_they_come() {
        let clock = |time: Time| time.strftime("%H:%M").to_string();
        assert_eq!(reminder_words(0, false, clock), "At the start");
        assert_eq!(reminder_words(10, false, clock), "10 minutes before");
        assert_eq!(reminder_words(60, false, clock), "1 hour before");
        assert_eq!(reminder_words(2_880, false, clock), "2 days before");
        assert_eq!(reminder_words(10_080, false, clock), "1 week before");
        assert_eq!(reminder_words(-540, true, clock), "On the day at 09:00");
        assert_eq!(reminder_words(900, true, clock), "1 day before at 09:00");
        assert_eq!(reminder_words(2_340, true, clock), "2 days before at 09:00");
        assert_eq!(reminder_words(9_540, true, clock), "1 week before at 09:00");
    }

    #[test]
    fn a_week_is_numbered_by_its_monday() {
        assert_eq!(week_number(date(2026, 12, 28), 7), 53);
        assert_eq!(week_number(date(2027, 1, 3), 7), 1, "a week from Sunday, its Monday the 4th");
        assert_eq!(week_number(date(2027, 1, 2), 1), 53, "a Saturday alone, by itself");
    }
}
