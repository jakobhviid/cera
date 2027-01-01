//! **Go To's events**, from every window and on both platforms (DESIGN.md, "What Go To is for, and its rules", rule 3:
//! one row per event, its next occurrence, or its last when all are past, with its time and calendar). What is
//! searched is gathered before the list opens (rule 7): the weeks around today ([`BACK_DAYS`] back, [`AHEAD_DAYS`]
//! ahead) in every shown calendar, read again at most once a minute ([`Paced`]), so the next opening finds them, as
//! people are. Read from the store alone where `held` ([`read`]: Go To from anywhere, the Mac's core process), so a
//! key pressed anywhere never asks Proton; else as the Calendar window reads, Proton asked only for weeks not kept.
//!
//! Which occurrence an event shows ([`Kept::keep`]) and its words ([`when_words`]) are here too, so GNOME's windows
//! and the Mac's apps cannot disagree.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use cera_calendar::layout::Minutes;
use cera_calendar::recurrence::When;
use cera_calendar::view::DateNames;
use jiff::ToSpan as _;
use jiff::Zoned;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use super::shown::Shown;
use super::{CalendarInfo, EventOccurrence};
use crate::core::OpenAccount;

/// How far back and ahead Go To's events are read.
pub const BACK_DAYS: i64 = 28;
pub const AHEAD_DAYS: i64 = 84;
/// The read is done again at most this often.
pub const AGAIN: Duration = Duration::from_secs(60);

/// The span Go To's events are read over, from `today` in `zone`: [`BACK_DAYS`] back and [`AHEAD_DAYS`] ahead.
pub fn span(today: Date, zone: &TimeZone) -> Option<(Zoned, Zoned)> {
    let from = today.checked_sub(BACK_DAYS.days()).unwrap_or(today).to_zoned(zone.clone()).ok()?;
    let to = today.checked_add(AHEAD_DAYS.days()).unwrap_or(today).to_zoned(zone.clone()).ok()?;
    Some((from, to))
}

/// A read done at most once every [`AGAIN`].
#[derive(Debug, Default)]
pub struct Paced {
    at: Mutex<Option<Instant>>,
}

impl Paced {
    /// Whether a read is due now; if so, it counts as done from now.
    pub fn due(&self) -> bool {
        let mut at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        if at.is_some_and(|at| at.elapsed() < AGAIN) {
            return false;
        }
        *at = Some(Instant::now());
        true
    }
}

/// One account's events from `from` to `to` in its calendars `shown` shows, each with its calendar, the ones the
/// person declined left out: from the store alone where `held`, else as the Calendar window reads (Proton asked only
/// for weeks not kept). Nothing where the calendars cannot be read.
pub async fn read(open: &OpenAccount, user_id: &str, shown: &Shown, from: &Zoned, to: &Zoned, held: bool) -> Vec<(CalendarInfo, EventOccurrence)> {
    let found = if held {
        open.held_events(from, to).await.map(|(calendars, found)| {
            let visible: Vec<CalendarInfo> = calendars.into_iter().filter(|calendar| shown.is_shown(user_id, calendar)).collect();
            (visible, found)
        })
    } else {
        match open.calendars().await {
            Ok(calendars) => {
                let visible: Vec<CalendarInfo> = calendars.into_iter().filter(|calendar| shown.is_shown(user_id, calendar)).collect();
                if visible.is_empty() {
                    return Vec::new();
                }
                open.period(&visible, from, to).await.map(|found| (visible, found))
            }
            Err(problem) => Err(problem),
        }
    };
    let Ok((visible, found)) = found else { return Vec::new() };
    found
        .into_iter()
        .filter(|occurrence| !occurrence.invited.is_some_and(|invited| invited.answer == Some(crate::invitations::Answer::No)))
        .filter_map(|occurrence| Some((visible.iter().find(|calendar| calendar.id == occurrence.calendar_id)?.clone(), occurrence)))
        .collect()
}

/// An event's key, the same for every occurrence: its account, calendar and ID.
pub fn event_key(user_id: &str, occurrence: &EventOccurrence) -> String {
    format!("{user_id}/{}/{}", occurrence.calendar_id, occurrence.event_id)
}

/// The events found, one occurrence each, by the event's key.
#[derive(Clone, Debug)]
pub struct Kept<T> {
    found: HashMap<String, (Minutes, Minutes, T)>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self { found: HashMap::new() }
    }
}

impl<T: Clone> Kept<T> {
    /// Keeps `value`, an occurrence from `start` to `end` (the layout's minutes) of the event `key`, where it shows
    /// instead of the one kept: the next to come, or the last, when all are past (`now`).
    pub fn keep(&mut self, key: String, (start, end): (Minutes, Minutes), value: T, now: Minutes) {
        match self.found.get(&key) {
            Some((kept_start, kept_end, _)) if !cera_calendar::view::shows_instead((*kept_start, *kept_end), (start, end), now) => {}
            _ => {
                self.found.insert(key, (start, end, value));
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&T> {
        self.found.get(key).map(|(_, _, value)| value)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.found.get_mut(key).map(|(_, _, value)| value)
    }

    /// Every event found, soonest first, by its key.
    pub fn soonest_first(&self) -> Vec<(String, T)> {
        let mut found: Vec<(String, Minutes, T)> = self.found.iter().map(|(key, (start, _, value))| (key.clone(), *start, value.clone())).collect();
        found.sort_by(|left, right| left.1.cmp(&right.1).then_with(|| left.0.cmp(&right.0)));
        found.into_iter().map(|(key, _, value)| (key, value)).collect()
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.found.values().map(|(_, _, value)| value)
    }

    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }
}

/// A day, short, in the names of the person's language (`names`): "Mon 28 Dec".
pub fn short_day(date: Date, names: &DateNames) -> String {
    names.short_day(date, false)
}

/// The day an occurrence starts on, in `zone`.
pub fn first_day(when: &When, zone: &TimeZone) -> Date {
    match when {
        When::AllDay { first, .. } => *first,
        When::Timed { start, .. } => start.with_time_zone(zone.clone()).date(),
    }
}

/// When an occurrence is, in `zone`, its times written by `clock` ("14:05", "2:05 PM"): "10:00 to 11:00", "All Day",
/// "Thu 24 Dec to Sat 26 Dec", "Mon 28 Dec, 22:00 to Tue 29 Dec, 01:00".
pub fn when_text(when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> String {
    match when {
        When::AllDay { first, last } if first == last => "All Day".to_owned(),
        When::AllDay { first, last } => format!("{} to {}", short_day(*first, names), short_day(*last, names)),
        When::Timed { start, end } => {
            let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone()));
            if start.date() == end.date() || (end.time() == Time::midnight() && end.date() == start.date().tomorrow().unwrap_or(end.date())) {
                format!("{} to {}", clock(start.time()), clock(end.time()))
            } else {
                format!("{}, {} to {}, {}", short_day(start.date(), names), clock(start.time()), short_day(end.date(), names), clock(end.time()))
            }
        }
    }
}

/// An event's time on its Go To row: its day and time ("Fri 8 Jan, 12:30 to 13:30"), "Fri 8 Jan, all day", or the
/// days an event over several takes.
pub fn when_words(when: &When, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> String {
    let day = first_day(when, zone);
    let said = when_text(when, zone, clock, names);
    let short = short_day(day, names);
    match when {
        When::AllDay { first, last } if first == last => format!("{short}, all day"),
        _ if said.contains(&short) => said,
        _ => format!("{short}, {said}"),
    }
}

/// An event's calendar on its Go To row, with its account's label when several are open: "Work · Jane".
pub fn calendar_words(calendar: &str, whose: Option<&str>) -> String {
    match whose {
        Some(whose) => format!("{calendar} · {whose}"),
        None => calendar.to_owned(),
    }
}

/// An event's title as it shows: "(No Title)" for none.
pub fn title_words(summary: &str) -> String {
    let title = summary.trim();
    if title.is_empty() { "(No Title)".to_owned() } else { title.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    #[test]
    fn the_span_is_four_weeks_back_and_twelve_ahead() {
        let zone = TimeZone::UTC;
        let (from, to) = span(jiff::civil::date(2026, 12, 30), &zone).expect("a span");
        assert_eq!(from.date(), jiff::civil::date(2026, 12, 2));
        assert_eq!(to.date(), jiff::civil::date(2027, 3, 24));
    }

    #[test]
    fn a_read_is_paced_to_once_a_minute() {
        let paced = Paced::default();
        assert!(paced.due(), "the first is due");
        assert!(!paced.due(), "a second at once is not");
    }

    #[test]
    fn the_next_occurrence_shows_else_the_last() {
        let mut kept = Kept::default();
        let now = 1000;
        kept.keep("e".into(), (500, 600), "past", now);
        kept.keep("e".into(), (2000, 2100), "later", now);
        kept.keep("e".into(), (1500, 1600), "next", now);
        assert_eq!(kept.get("e"), Some(&"next"));
        kept.keep("e".into(), (700, 800), "a later past one", now);
        assert_eq!(kept.get("e"), Some(&"next"), "one to come stays over a past one");
        let mut past = Kept::default();
        past.keep("p".into(), (100, 200), "first", now);
        past.keep("p".into(), (300, 400), "last", now);
        assert_eq!(past.get("p"), Some(&"last"));
        kept.keep("f".into(), (1200, 1300), "sooner", now);
        let order: Vec<String> = kept.soonest_first().into_iter().map(|(key, _)| key).collect();
        assert_eq!(order, ["f", "e"]);
    }

    #[test]
    fn an_events_row_says_its_day_and_time() {
        let zone = TimeZone::UTC;
        let day = jiff::civil::date(2027, 1, 8);
        let at = |hour: i8| day.at(hour, 30, 0, 0).to_zoned(zone.clone()).expect("a time").timestamp();
        let lunch = When::Timed { start: at(12).to_zoned(zone.clone()), end: at(13).to_zoned(zone.clone()) };
        assert_eq!(when_words(&lunch, &zone, &clock, &DateNames::default()), "Fri 8 Jan, 12:30 to 13:30");
        let all = When::AllDay { first: day, last: day };
        assert_eq!(when_words(&all, &zone, &clock, &DateNames::default()), "Fri 8 Jan, all day");
        let trip = When::AllDay { first: day, last: jiff::civil::date(2027, 1, 10) };
        assert_eq!(when_words(&trip, &zone, &clock, &DateNames::default()), "Fri 8 Jan to Sun 10 Jan");
        assert_eq!(calendar_words("Work", Some("Jane")), "Work · Jane");
        assert_eq!(title_words("  "), "(No Title)");
    }
}
