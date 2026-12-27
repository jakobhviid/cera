//! When an event happens: its occurrences in a range of time (ARCHITECTURE.md, "Calendar").
//!
//! The rule itself (RRULE) is expanded by the SDK's iCal crate, as Proton's apps do. Around it sit the rules of
//! Proton's web calendar (WebClients, `packages/calendar/recurrence/recurring.ts`, GPL-3.0): EXDATE, COUNT=0, how
//! long each occurrence lasts and in which zone it ends, and which occurrences touch a range. Two choices differ
//! from the web calendar, both where it gives a wrong answer and Cera gives the one RFC 5545 asks for:
//!
//! - EXDATE and RECURRENCE-ID are matched by the moment they name, not by their wall time with the zone dropped. The
//!   two agree whenever the zones do, which is every event Proton writes.
//! - A floating time (no zone, no `Z`) is read in a zone the caller gives, the person's own, rather than as UTC.

use std::collections::HashSet;

use jiff::civil::Date as CivilDate;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp, Zoned};
use mail_ical::{AnyForm, DateOrDt, DateTime, Duration, DurationAmount, ExDate, Recur, RecurIterator, Sign, VEvent};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecurrenceError {
    #[error("the event has no start")]
    NoStart,
    #[error("the event's times cannot be read: {0}")]
    Times(String),
    #[error("the event's rule cannot be followed: {0}")]
    Rule(String),
}

/// The moment an occurrence starts by its rule, the one EXDATE and RECURRENCE-ID name. An all-day event's
/// occurrences are days in no zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Moment {
    Day(CivilDate),
    At(Timestamp),
}

/// When one occurrence happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// From the first day to the last, both included, the same days in every zone.
    AllDay { first: CivilDate, last: CivilDate },
    /// The start in the start's zone, the end in the end's. A view shows both in its own zone.
    Timed { start: Zoned, end: Zoned },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub moment: Moment,
    pub when: When,
}

/// How long each occurrence lasts.
#[derive(Clone, Debug)]
enum Length {
    /// Days after the first, so 0 for a one-day event.
    Days(i64),
    /// The end's wall time is the start's plus this, read in the start's zone, then shown in the end's (both have
    /// a zone, as the web calendar does it). An hour-long meeting stays an hour on the clock across a change to
    /// summer time.
    OnTheClock { length: SignedDuration, end_zone: TimeZone },
    /// The end is this long after the start (the start or end is UTC or floating).
    Elapsed { length: SignedDuration, end_zone: TimeZone },
}

/// An event's occurrences. Made once per event and asked for ranges as the views move.
#[derive(Clone, Debug)]
pub struct Recurrence {
    start: DateOrDt,
    rule: Recur,
    length: Length,
    /// The zone the rule's times are read in: the start's, or "unknown" for a floating start.
    rule_zone: TimeZone,
    /// For a floating start, the zone its times are placed in.
    floating: Option<TimeZone>,
    first_moment: Moment,
    excluded: HashSet<Moment>,
}

/// The days back from a range's start that fast-forwarding starts at, beyond the event's length: a day for the
/// widest gap between zones, and one for a change to summer time.
const FAST_FORWARD_MARGIN_DAYS: i64 = 2;

impl Recurrence {
    /// `floating` is the zone floating times are read in, the person's own.
    pub fn new(event: &VEvent, floating: &TimeZone) -> Result<Self, RecurrenceError> {
        let start = event.dtstart.as_ref().ok_or(RecurrenceError::NoStart)?.value.clone();
        // An event without a rule happens once, as `VEvent::occurrences()` does it.
        let rule = event.rrule.as_ref().map_or_else(|| Recur::new(mail_ical::Freq::Daily).with_count(1), |rule| rule.value.clone());
        let rule_zone = zoned(&start)?.time_zone().clone();
        let floating = is_floating(&start).then(|| floating.clone());
        let length = match &start {
            DateOrDt::Date(first) => Length::Days(all_day_length((*first).into(), event)?),
            DateOrDt::DateTime(_) => timed_length(&start, event, floating.as_ref())?,
        };
        let first_moment = moment_of(&start, floating.as_ref())?;
        let mut excluded = HashSet::new();
        for exdate in &event.exdates {
            // An all-day series takes each EXDATE's day as written, a date-time's too (Exchange writes those), as the
            // web calendar links them to the start (`getLinkedDateTimeProperty`).
            match (&start, exdate) {
                (DateOrDt::Date(_), ExDate::DateTimes(_, times)) => {
                    excluded.extend(times.iter().map(|(date, _)| Moment::Day((*date).into())));
                }
                _ => excluded.extend(exdate_moments(exdate, floating.as_ref())?),
            }
        }
        Ok(Self { start, rule, length, rule_zone, floating, first_moment, excluded })
    }

    /// Leaves out the occurrence an override names (an event of the same UID with a RECURRENCE-ID), which is shown
    /// as an event of its own.
    pub fn exclude(&mut self, moment: Moment) {
        self.excluded.insert(moment);
    }

    /// The moment an override's RECURRENCE-ID names, to pass to [`Self::exclude`] on the series it belongs to.
    pub fn overridden_moment(event: &VEvent, floating: &TimeZone) -> Result<Option<Moment>, RecurrenceError> {
        let Some(id) = &event.recurrence_id else { return Ok(None) };
        moment_of(&id.value, is_floating(&id.value).then_some(floating)).map(Some)
    }

    /// The occurrences touching the range from `from` to `to`, both included: those that start by `to` and end at
    /// `from` or later. For all-day events the range is the days it covers in its own zone.
    pub fn between(&self, from: &Zoned, to: &Zoned) -> Result<Vec<Occurrence>, RecurrenceError> {
        let mut found = Vec::new();
        for start in self.fast_forwarded(from)? {
            let occurrence = self.occurrence(&start)?;
            if starts_after(&occurrence.when, to) {
                break;
            }
            if self.excluded.contains(&occurrence.moment) || ends_before(&occurrence.when, from) {
                continue;
            }
            found.push(occurrence);
        }
        Ok(found)
    }

    /// The first `count` occurrences, at most. Two tell whether a series has one occurrence left.
    pub fn first(&self, count: usize) -> Result<Vec<Occurrence>, RecurrenceError> {
        let mut found = Vec::new();
        if count == 0 {
            return Ok(found);
        }
        for start in self.walk_from_the_start()? {
            let occurrence = self.occurrence(&start)?;
            if self.excluded.contains(&occurrence.moment) {
                continue;
            }
            found.push(occurrence);
            if found.len() == count {
                break;
            }
        }
        Ok(found)
    }

    /// Which occurrence of the series this is, counting from 1 and counting the excluded ones, as COUNT does.
    /// Changing "this and the following" of a series with a COUNT needs it. Walks from the start, so it costs as
    /// many steps as the number.
    pub fn number_of(&self, moment: Moment) -> Result<Option<u32>, RecurrenceError> {
        let mut number = 0u32;
        for start in self.walk_from_the_start()? {
            number = number.saturating_add(1);
            let this = self.moment(&start)?;
            if this == moment {
                return Ok(Some(number));
            }
            if this > moment {
                break;
            }
        }
        Ok(None)
    }

    /// Whether `moment` is the series' first occurrence by its rule.
    pub fn is_first(&self, moment: Moment) -> bool {
        moment == self.first_moment
    }

    /// Whether an EXDATE, or an override passed to [`Self::exclude`], leaves out the occurrence at `moment`.
    pub fn excludes(&self, moment: Moment) -> bool {
        self.excluded.contains(&moment)
    }

    /// The occurrence starting at `moment` by the rule, unless the series has none there or leaves it out.
    pub fn occurrence_at(&self, moment: Moment) -> Result<Option<Occurrence>, RecurrenceError> {
        if self.excludes(moment) {
            return Ok(None);
        }
        let from = match moment {
            Moment::Day(day) => day.to_zoned(TimeZone::UTC).map_err(times)?,
            Moment::At(at) => at.to_zoned(TimeZone::UTC),
        };
        for start in self.fast_forwarded(&from)? {
            let this = self.moment(&start)?;
            if this == moment {
                return self.occurrence(&start).map(Some);
            }
            if this > moment {
                break;
            }
        }
        Ok(None)
    }

    fn walk_from_the_start(&self) -> Result<Starts, RecurrenceError> {
        let rule = RecurIterator::new(&self.rule, self.start.clone())
            .map_err(|error| RecurrenceError::Rule(error.to_string()))?;
        // DTSTART is always the first occurrence (RFC 5545, 3.8.5.3), as in ICAL.js, which Proton's web calendar
        // uses, unless COUNT=0 or UNTIL is before it. The SDK gives it first only when the rule matches some
        // later time, so a rule that never matches (the 30th of February) or matches only past UNTIL would give
        // nothing.
        let start = zoned(&self.start)?;
        let until = self.rule.until.map(Zoned::try_from).transpose().map_err(times)?;
        let counts = self.rule.count != Some(0) && until.is_none_or(|until| start <= until);
        Ok(Starts { rule, start: counts.then_some(start) })
    }

    /// The rule's starts from shortly before `from`, skipping what cannot reach the range. The SDK's
    /// fast-forwarding stops counting, so a rule with COUNT is walked from its start: it is finite anyway.
    fn fast_forwarded(&self, from: &Zoned) -> Result<Starts, RecurrenceError> {
        let mut starts = self.walk_from_the_start()?;
        if self.rule.count.is_some() {
            return Ok(starts);
        }
        let since = match &self.length {
            Length::Days(days) => {
                let day = from.date().checked_sub(Span::new().days(days + FAST_FORWARD_MARGIN_DAYS));
                let Ok(day) = day else { return Ok(starts) };
                day.to_zoned(TimeZone::UTC)
            }
            Length::OnTheClock { length, .. } | Length::Elapsed { length, .. } => {
                let back = length.checked_add(SignedDuration::from_hours(24 * FAST_FORWARD_MARGIN_DAYS));
                let Some(since) = back.and_then(|back| from.timestamp().checked_sub(back).ok()) else {
                    return Ok(starts);
                };
                match &self.floating {
                    Some(zone) => since.to_zoned(zone.clone()).datetime().to_zoned(self.rule_zone.clone()),
                    None => Ok(since.to_zoned(self.rule_zone.clone())),
                }
            }
        };
        let Ok(since) = since else { return Ok(starts) };
        // Fast-forwarding also stops the rule's first start from always coming first, so it is only done past it.
        if since > zoned(&self.start)? {
            starts.rule.set_since(since);
            starts.start = None;
        }
        Ok(starts)
    }

    /// A start the rule gave, placed in its zone: a floating one in the person's.
    fn placed(&self, start: &Zoned) -> Result<Zoned, RecurrenceError> {
        match &self.floating {
            Some(zone) => start.datetime().to_zoned(zone.clone()).map_err(times),
            None => Ok(start.clone()),
        }
    }

    fn moment(&self, start: &Zoned) -> Result<Moment, RecurrenceError> {
        Ok(match self.length {
            Length::Days(_) => Moment::Day(start.date()),
            _ => Moment::At(self.placed(start)?.timestamp()),
        })
    }

    fn occurrence(&self, start: &Zoned) -> Result<Occurrence, RecurrenceError> {
        let when = match &self.length {
            Length::Days(days) => {
                let first = start.date();
                When::AllDay { first, last: first.checked_add(Span::new().days(*days)).map_err(times)? }
            }
            Length::OnTheClock { length, end_zone } => {
                let start = self.placed(start)?;
                let end = start.datetime().checked_add(*length).map_err(times)?;
                let end = end.to_zoned(start.time_zone().clone()).map_err(times)?.with_time_zone(end_zone.clone());
                When::Timed { start, end }
            }
            Length::Elapsed { length, end_zone } => {
                let start = self.placed(start)?;
                let end = start.timestamp().checked_add(*length).map_err(times)?.to_zoned(end_zone.clone());
                When::Timed { start, end }
            }
        };
        let moment = match &when {
            When::AllDay { first, .. } => Moment::Day(*first),
            When::Timed { start, .. } => Moment::At(start.timestamp()),
        };
        Ok(Occurrence { moment, when })
    }
}

/// The starts the rule gives, from the SDK, and DTSTART should it give none.
struct Starts {
    rule: RecurIterator,
    start: Option<Zoned>,
}

impl Iterator for Starts {
    type Item = Zoned;

    fn next(&mut self) -> Option<Zoned> {
        match self.rule.next() {
            Some(next) => {
                self.start = None;
                Some(next)
            }
            None => self.start.take(),
        }
    }
}

fn times(error: impl std::fmt::Display) -> RecurrenceError {
    RecurrenceError::Times(error.to_string())
}

fn zoned(value: &DateOrDt) -> Result<Zoned, RecurrenceError> {
    Zoned::try_from(value.clone()).map_err(times)
}

fn is_floating(value: &DateOrDt) -> bool {
    matches!(value, DateOrDt::DateTime(DateTime { form: AnyForm::Local, .. }))
}

/// A time with a zone: a floating one read in `floating`.
fn placed(value: &DateOrDt, floating: Option<&TimeZone>) -> Result<Zoned, RecurrenceError> {
    let time = zoned(value)?;
    match (is_floating(value), floating) {
        (true, Some(zone)) => time.datetime().to_zoned(zone.clone()).map_err(times),
        _ => Ok(time),
    }
}

fn moment_of(value: &DateOrDt, floating: Option<&TimeZone>) -> Result<Moment, RecurrenceError> {
    Ok(match value {
        DateOrDt::Date(day) => Moment::Day((*day).into()),
        DateOrDt::DateTime(_) => Moment::At(placed(value, floating)?.timestamp()),
    })
}

fn exdate_moments(exdate: &ExDate, floating: Option<&TimeZone>) -> Result<Vec<Moment>, RecurrenceError> {
    match exdate {
        ExDate::Dates(days) => Ok(days.iter().map(|day| Moment::Day((*day).into())).collect()),
        ExDate::DateTimes(form, times) => times
            .iter()
            .map(|(date, time)| {
                let value = DateOrDt::DateTime(DateTime { date: *date, time: *time, form: form.clone() });
                // A floating EXDATE is read where a floating start is.
                let zone = floating.cloned().unwrap_or(TimeZone::UTC);
                moment_of(&value, Some(&zone))
            })
            .collect(),
    }
}

/// Days after the first an all-day event lasts. DTEND is the day after the last; without it, DURATION counts
/// whole days, and without either the event is one day (RFC 5545, 3.6.1).
fn all_day_length(first: CivilDate, event: &VEvent) -> Result<i64, RecurrenceError> {
    let end = match (&event.dtend, &event.duration) {
        (Some(end), _) => match &end.value {
            DateOrDt::Date(day) => (*day).into(),
            DateOrDt::DateTime(time) => CivilDate::from(time.date),
        },
        (None, Some(duration)) => first.checked_add(Span::new().days(whole_days(duration))).map_err(times)?,
        (None, None) => first.tomorrow().map_err(times)?,
    };
    let last = end.yesterday().map_err(times)?;
    Ok(days_between(first, last).max(0))
}

fn days_between(first: CivilDate, last: CivilDate) -> i64 {
    first.duration_until(last).as_hours() / 24
}

fn whole_days(duration: &Duration) -> i64 {
    let days = match duration.amount {
        DurationAmount::Week(week) => i64::from(week.weeks) * 7,
        DurationAmount::Date(date) => i64::from(date.days),
        DurationAmount::Time(_) => 0,
    };
    if matches!(duration.sign, Sign::Neg) { -days } else { days }
}

/// A DURATION as a span of time.
pub fn span_of(duration: &Duration) -> Span {
    let (weeks, days, hours, minutes, seconds) = match duration.amount {
        DurationAmount::Week(week) => (week.weeks, 0, 0, 0, 0),
        DurationAmount::Date(date) => (0, date.days, date.time.hours, date.time.minutes, date.time.seconds),
        DurationAmount::Time(time) => (0, 0, time.hours, time.minutes, time.seconds),
    };
    let span = Span::new()
        .weeks(i64::from(weeks))
        .days(i64::from(days))
        .hours(i64::from(hours))
        .minutes(i64::from(minutes))
        .seconds(i64::from(seconds));
    if matches!(duration.sign, Sign::Neg) { span.negate() } else { span }
}

/// How long a timed event lasts, never less than nothing, and where it ends.
fn timed_length(start: &DateOrDt, event: &VEvent, floating: Option<&TimeZone>) -> Result<Length, RecurrenceError> {
    let start_time = placed(start, floating)?;
    let (end_time, end_has_zone) = match (&event.dtend, &event.duration) {
        (Some(end), _) => (placed(&end.value, floating)?, end.value.tzid().is_some()),
        // Without DTEND the end is in the start's zone, as the web calendar makes it.
        (None, Some(duration)) => (start_time.checked_add(span_of(duration)).map_err(times)?, true),
        (None, None) => (start_time.clone(), true),
    };
    let length = end_time.timestamp().duration_since(start_time.timestamp()).max(SignedDuration::ZERO);
    let end_zone = end_time.time_zone().clone();
    Ok(if start.tzid().is_some() && end_has_zone {
        Length::OnTheClock { length, end_zone }
    } else {
        Length::Elapsed { length, end_zone }
    })
}

fn starts_after(when: &When, to: &Zoned) -> bool {
    match when {
        When::AllDay { first, .. } => *first > to.date(),
        When::Timed { start, .. } => start.timestamp() > to.timestamp(),
    }
}

fn ends_before(when: &When, from: &Zoned) -> bool {
    match when {
        When::AllDay { last, .. } => *last < from.date(),
        When::Timed { end, .. } => end.timestamp() < from.timestamp(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil;
    use mail_ical::VCalendar;

    // The web calendar's cases (WebClients, packages/calendar/tests/recurring.spec.js), its expected strings kept
    // but for milliseconds. All-day occurrences print as midnight of their first and last day, as it prints them.

    fn event(lines: &str) -> VEvent {
        let ics = format!(
            "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:test\nBEGIN:VEVENT\nUID:1\nDTSTAMP:20200101T000000Z\n{}\nEND:VEVENT\nEND:VCALENDAR\n",
            lines.trim()
        );
        let parsed = VCalendar::from_str(&ics).unwrap();
        let errors: Vec<_> = parsed.msgs.iter().filter(|msg| msg.kind.is_error()).collect();
        assert!(errors.is_empty(), "{errors:?}");
        parsed.cal.events.into_iter().next().unwrap()
    }

    fn series(lines: &str) -> Recurrence {
        Recurrence::new(&event(lines), &TimeZone::UTC).unwrap()
    }

    fn utc(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Zoned {
        civil::date(year, month, day).at(hour, minute, 0, 0).to_zoned(TimeZone::UTC).unwrap()
    }

    fn simple(occurrences: &[Occurrence]) -> Vec<String> {
        occurrences
            .iter()
            .map(|occurrence| match &occurrence.when {
                When::AllDay { first, last } => format!("{first}T00:00:00Z - {last}T00:00:00Z"),
                When::Timed { start, end } => format!("{} - {}", start.timestamp(), end.timestamp()),
            })
            .collect()
    }

    fn numbered(series: &Recurrence, occurrences: &[Occurrence]) -> Vec<String> {
        simple(occurrences)
            .into_iter()
            .zip(occurrences)
            .map(|(line, occurrence)| format!("{line} | {}", series.number_of(occurrence.moment).unwrap().unwrap()))
            .collect()
    }

    fn full(series: &Recurrence, occurrences: &[Occurrence]) -> Vec<String> {
        occurrences
            .iter()
            .map(|occurrence| {
                let When::Timed { start, end } = &occurrence.when else { panic!("timed") };
                let number = series.number_of(occurrence.moment).unwrap().unwrap();
                format!(
                    "{} - {} | {} - {} | {number}",
                    start.datetime(),
                    end.datetime(),
                    start.timestamp(),
                    end.timestamp()
                )
            })
            .collect()
    }

    const DAILY_IN_ZURICH: &str = "
DTSTART;TZID=Europe/Zurich:20190130T023000
DTEND;TZID=Europe/Zurich:20190130T033000
RRULE:FREQ=DAILY";

    /// An invitation's rule may carry BYHOUR and BYMINUTE (Proton keeps them there), up to an occurrence each minute.
    /// The web calendar shows every one, uncapped, and so does Cera: a month of them is read whole, years after the start.
    #[test]
    fn an_occurrence_each_minute_for_a_month() {
        let hours = (0..24).map(|hour| hour.to_string()).collect::<Vec<_>>().join(",");
        let minutes = (0..60).map(|minute| minute.to_string()).collect::<Vec<_>>().join(",");
        let each_minute = series(&format!(
            "
DTSTART;TZID=Europe/Zurich:20190130T000000
DTEND;TZID=Europe/Zurich:20190130T000100
RRULE:FREQ=DAILY;BYHOUR={hours};BYMINUTE={minutes}"
        ));
        // About two thirds of a second on the maintainer's machine (2026-12-26), debug or release.
        let found = each_minute.between(&utc(2026, 2, 1, 0, 0), &utc(2026, 2, 28, 23, 59)).unwrap();
        assert_eq!(found.len(), 28 * 24 * 60 + 1, "the minute before the range ends at its start");
    }

    #[test]
    fn nothing_outside_the_range() {
        let found = series(DAILY_IN_ZURICH).between(&utc(2018, 4, 1, 0, 0), &utc(2018, 4, 2, 0, 0)).unwrap();
        assert_eq!(found, []);
    }

    #[test]
    fn the_first_occurrences_in_a_range() {
        let daily = series(DAILY_IN_ZURICH);
        let found = daily.between(&utc(2018, 2, 1, 0, 0), &utc(2019, 2, 3, 0, 0)).unwrap();
        assert_eq!(
            numbered(&daily, &found),
            [
                "2019-01-30T01:30:00Z - 2019-01-30T02:30:00Z | 1",
                "2019-01-31T01:30:00Z - 2019-01-31T02:30:00Z | 2",
                "2019-02-01T01:30:00Z - 2019-02-01T02:30:00Z | 3",
                "2019-02-02T01:30:00Z - 2019-02-02T02:30:00Z | 4",
            ]
        );
    }

    #[test]
    fn occurrences_in_a_later_range() {
        let daily = series(DAILY_IN_ZURICH);
        let found = daily.between(&utc(2019, 3, 1, 0, 0), &utc(2019, 3, 3, 0, 0)).unwrap();
        assert_eq!(
            numbered(&daily, &found),
            ["2019-03-01T01:30:00Z - 2019-03-01T02:30:00Z | 31", "2019-03-02T01:30:00Z - 2019-03-02T02:30:00Z | 32"]
        );
    }

    #[test]
    fn occurrences_across_the_end_of_summer_time() {
        let daily = series(DAILY_IN_ZURICH);
        let found = daily.between(&utc(2019, 10, 26, 0, 0), &utc(2019, 10, 29, 0, 0)).unwrap();
        assert_eq!(
            full(&daily, &found),
            [
                "2019-10-26T02:30:00 - 2019-10-26T03:30:00 | 2019-10-26T00:30:00Z - 2019-10-26T01:30:00Z | 270",
                "2019-10-27T02:30:00 - 2019-10-27T03:30:00 | 2019-10-27T01:30:00Z - 2019-10-27T02:30:00Z | 271",
                "2019-10-28T02:30:00 - 2019-10-28T03:30:00 | 2019-10-28T01:30:00Z - 2019-10-28T02:30:00Z | 272",
            ]
        );
    }

    #[test]
    fn occurrences_years_ahead() {
        let daily = series(DAILY_IN_ZURICH);
        let found = daily.between(&utc(2031, 3, 1, 0, 0), &utc(2031, 3, 3, 0, 0)).unwrap();
        assert_eq!(
            numbered(&daily, &found),
            [
                "2031-03-01T01:30:00Z - 2031-03-01T02:30:00Z | 4414",
                "2031-03-02T01:30:00Z - 2031-03-02T02:30:00Z | 4415",
            ]
        );
    }

    #[test]
    fn all_day_occurrences_with_a_count() {
        let found = series(
            "
DTSTART;VALUE=DATE:20200129
DTEND;VALUE=DATE:20200130
RRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH,FR,SA;COUNT=3",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2020, 3, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-01-29T00:00:00Z - 2020-01-29T00:00:00Z",
                "2020-01-30T00:00:00Z - 2020-01-30T00:00:00Z",
                "2020-01-31T00:00:00Z - 2020-01-31T00:00:00Z",
            ]
        );
    }

    #[test]
    fn no_occurrences_for_a_count_of_zero() {
        let none = series(
            "
DTSTART;VALUE=DATE:20200129
DTEND;VALUE=DATE:20200130
RRULE:FREQ=DAILY;COUNT=0",
        );
        assert_eq!(none.between(&utc(2020, 1, 1, 0, 0), &utc(2020, 3, 1, 0, 0)).unwrap(), []);
        assert_eq!(none.first(1).unwrap(), []);
    }

    #[test]
    fn a_range_of_one_moment_picks_the_occurrence_at_it() {
        let found = series(
            "
DTSTART:20200129T113000Z
DTEND:20200129T123000Z
RRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH,FR,SA;COUNT=3",
        )
        .between(&utc(2020, 1, 29, 11, 30), &utc(2020, 1, 29, 11, 30))
        .unwrap();
        assert_eq!(simple(&found), ["2020-01-29T11:30:00Z - 2020-01-29T12:30:00Z"]);
    }

    #[test]
    fn all_day_until_a_day() {
        let found = series(
            "
DTSTART;VALUE=DATE:20200129
DTEND;VALUE=DATE:20200130
RRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH,FR,SA;UNTIL=20200131",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2020, 3, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-01-29T00:00:00Z - 2020-01-29T00:00:00Z",
                "2020-01-30T00:00:00Z - 2020-01-30T00:00:00Z",
                "2020-01-31T00:00:00Z - 2020-01-31T00:00:00Z",
            ]
        );
    }

    #[test]
    fn until_a_moment_in_utc() {
        let found = series(
            "
DTSTART:20200129T130000Z
DTEND:20200129T133000Z
RRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH,FR,SA;UNTIL=20200131T235959Z",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2020, 3, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-01-29T13:00:00Z - 2020-01-29T13:30:00Z",
                "2020-01-30T13:00:00Z - 2020-01-30T13:30:00Z",
                "2020-01-31T13:00:00Z - 2020-01-31T13:30:00Z",
            ]
        );
    }

    #[test]
    fn until_a_moment_with_the_start_and_end_in_other_zones() {
        let found = series(
            "
DTSTART;TZID=Pacific/Pago_Pago:20200129T000000
DTEND;TZID=Europe/Zurich:20200129T133000
RRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH,FR,SA;UNTIL=20200201T105959Z",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2020, 3, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-01-29T11:00:00Z - 2020-01-29T12:30:00Z",
                "2020-01-30T11:00:00Z - 2020-01-30T12:30:00Z",
                "2020-01-31T11:00:00Z - 2020-01-31T12:30:00Z",
            ]
        );
    }

    #[test]
    fn a_weekly_event_starting_on_a_sunday() {
        let found = series(
            "
RRULE:FREQ=WEEKLY;COUNT=4;BYDAY=SA,SU
DTSTART;VALUE=DATE:20200126
DTEND;VALUE=DATE:20200127",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2021, 3, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-01-26T00:00:00Z - 2020-01-26T00:00:00Z",
                "2020-02-01T00:00:00Z - 2020-02-01T00:00:00Z",
                "2020-02-02T00:00:00Z - 2020-02-02T00:00:00Z",
                "2020-02-08T00:00:00Z - 2020-02-08T00:00:00Z",
            ]
        );
    }

    #[test]
    fn exdates_in_a_zone_on_separate_lines() {
        let with_exdates = series(
            "
RRULE:FREQ=DAILY;COUNT=6
DTSTART;TZID=Europe/Zurich:20200309T043000
DTEND;TZID=Europe/Zurich:20200309T063000
EXDATE;TZID=Europe/Zurich:20200311T043000
EXDATE;TZID=Europe/Zurich:20200313T043000",
        );
        let found = with_exdates.between(&utc(2020, 1, 1, 0, 0), &utc(2021, 5, 1, 0, 0)).unwrap();
        assert_eq!(
            numbered(&with_exdates, &found),
            [
                "2020-03-09T03:30:00Z - 2020-03-09T05:30:00Z | 1",
                "2020-03-10T03:30:00Z - 2020-03-10T05:30:00Z | 2",
                "2020-03-12T03:30:00Z - 2020-03-12T05:30:00Z | 4",
                "2020-03-14T03:30:00Z - 2020-03-14T05:30:00Z | 6",
            ]
        );
    }

    #[test]
    fn an_occurrence_is_found_by_its_moment() {
        let weekly = series(
            "
RRULE:FREQ=WEEKLY
DTSTART;TZID=Europe/Zurich:20200309T043000
DTEND;TZID=Europe/Zurich:20200309T063000
EXDATE;TZID=Europe/Zurich:20200316T043000",
        );
        let third = Moment::At(utc(2020, 3, 23, 3, 30).timestamp());
        let found = weekly.occurrence_at(third).unwrap().expect("the third");
        assert_eq!(simple(&[found]), ["2020-03-23T03:30:00Z - 2020-03-23T05:30:00Z"]);
        let second = Moment::At(utc(2020, 3, 16, 3, 30).timestamp());
        assert!(weekly.excludes(second));
        assert_eq!(weekly.occurrence_at(second).unwrap(), None, "left out");
        assert_eq!(weekly.occurrence_at(Moment::At(utc(2020, 3, 23, 4, 30).timestamp())).unwrap(), None, "not by the rule");
        let years_on = Moment::At(utc(2031, 3, 24, 3, 30).timestamp());
        assert!(weekly.occurrence_at(years_on).unwrap().is_some(), "far ahead, fast-forwarded");
    }

    #[test]
    fn all_day_exdates() {
        let found = series(
            "
RRULE:FREQ=DAILY;COUNT=6
DTSTART;VALUE=DATE:20200201
DTEND;VALUE=DATE:20200202
EXDATE;VALUE=DATE:20200201
EXDATE;VALUE=DATE:20200202
EXDATE;VALUE=DATE:20200203",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2021, 5, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-02-04T00:00:00Z - 2020-02-04T00:00:00Z",
                "2020-02-05T00:00:00Z - 2020-02-05T00:00:00Z",
                "2020-02-06T00:00:00Z - 2020-02-06T00:00:00Z",
            ]
        );
    }

    #[test]
    fn an_event_without_a_rule_happens_once() {
        let once = series(
            "
DTSTART:20200201T030000Z
DTEND:20200201T040000Z",
        );
        let found = once.between(&utc(2020, 1, 1, 0, 0), &utc(2021, 5, 1, 0, 0)).unwrap();
        assert_eq!(simple(&found), ["2020-02-01T03:00:00Z - 2020-02-01T04:00:00Z"]);
        assert_eq!(once.first(0).unwrap().len(), 0);
        assert_eq!(once.first(1).unwrap().len(), 1);
        assert_eq!(once.first(2).unwrap().len(), 1);
    }

    #[test]
    fn the_first_occurrences() {
        let six = series(
            "
DTSTART:20200201T030000Z
DTEND:20200201T040000Z
RRULE:FREQ=DAILY;COUNT=6",
        );
        let first = six.first(3).unwrap();
        assert_eq!(
            numbered(&six, &first),
            [
                "2020-02-01T03:00:00Z - 2020-02-01T04:00:00Z | 1",
                "2020-02-02T03:00:00Z - 2020-02-02T04:00:00Z | 2",
                "2020-02-03T03:00:00Z - 2020-02-03T04:00:00Z | 3",
            ]
        );
        assert!(six.is_first(first[0].moment));
        assert!(!six.is_first(first[1].moment));
    }

    /// Exchange's EXDATE for an all-day series: date-times in its zone, with bare dates among them (the SDK's
    /// `multiple-exdates` case). Each names the day it is on.
    #[test]
    fn an_all_day_series_excludes_the_days_of_date_times() {
        let fridays = series(
            "
DTSTART;VALUE=DATE:20201204
DTEND;VALUE=DATE:20201205
RRULE:FREQ=WEEKLY;UNTIL=20210201T000000Z;BYDAY=FR
EXDATE;TZID=Europe/Zurich:20201225T143000,20210101,20210115T143000",
        );
        let found = fridays.between(&utc(2020, 12, 1, 0, 0), &utc(2021, 2, 1, 0, 0)).unwrap();
        let days: Vec<String> = found.iter().map(|occurrence| format!("{:?}", occurrence.moment)).collect();
        assert_eq!(days, ["Day(2020-12-04)", "Day(2020-12-11)", "Day(2020-12-18)", "Day(2021-01-08)", "Day(2021-01-22)", "Day(2021-01-29)"]);
    }

    #[test]
    fn utc_exdates() {
        let found = series(
            "
RRULE:FREQ=DAILY;COUNT=6
DTSTART:20200201T030000Z
DTEND:20200201T040000Z
EXDATE:20200202T030000Z
EXDATE:20200203T030000Z
EXDATE:20200204T030000Z",
        )
        .between(&utc(2020, 1, 1, 0, 0), &utc(2021, 5, 1, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2020-02-01T03:00:00Z - 2020-02-01T04:00:00Z",
                "2020-02-05T03:00:00Z - 2020-02-05T04:00:00Z",
                "2020-02-06T03:00:00Z - 2020-02-06T04:00:00Z",
            ]
        );
    }

    #[test]
    fn an_end_in_another_zone() {
        let two = series(
            "
RRULE:FREQ=DAILY;COUNT=2;INTERVAL=60
DTSTART;TZID=Europe/Zurich:20200901T080000
DTEND:20200901T060000Z",
        );
        let found = two.between(&utc(2020, 1, 1, 0, 0), &utc(2021, 5, 1, 0, 0)).unwrap();
        assert_eq!(
            full(&two, &found),
            [
                "2020-09-01T08:00:00 - 2020-09-01T06:00:00 | 2020-09-01T06:00:00Z - 2020-09-01T06:00:00Z | 1",
                "2020-10-31T08:00:00 - 2020-10-31T07:00:00 | 2020-10-31T07:00:00Z - 2020-10-31T07:00:00Z | 2",
            ]
        );
    }

    // Beyond the web calendar's cases.

    #[test]
    fn an_override_leaves_out_the_occurrence_it_replaces() {
        let parent = event(
            "
DTSTART;TZID=Europe/Copenhagen:20261201T100000
DTEND;TZID=Europe/Copenhagen:20261201T110000
RRULE:FREQ=DAILY;COUNT=3",
        );
        let moved = event(
            "
RECURRENCE-ID;TZID=Europe/Copenhagen:20261202T100000
DTSTART;TZID=Europe/Copenhagen:20261202T150000
DTEND;TZID=Europe/Copenhagen:20261202T160000",
        );
        let mut daily = Recurrence::new(&parent, &TimeZone::UTC).unwrap();
        let moment = Recurrence::overridden_moment(&moved, &TimeZone::UTC).unwrap().unwrap();
        daily.exclude(moment);
        let found = daily.between(&utc(2026, 12, 1, 0, 0), &utc(2026, 12, 4, 0, 0)).unwrap();
        assert_eq!(
            simple(&found),
            ["2026-12-01T09:00:00Z - 2026-12-01T10:00:00Z", "2026-12-03T09:00:00Z - 2026-12-03T10:00:00Z"]
        );
        // The override itself is an event of one occurrence, at its new time.
        let override_alone = Recurrence::new(&moved, &TimeZone::UTC).unwrap();
        assert_eq!(simple(&override_alone.first(2).unwrap()), ["2026-12-02T14:00:00Z - 2026-12-02T15:00:00Z"]);
        assert_eq!(Recurrence::overridden_moment(&parent, &TimeZone::UTC).unwrap(), None);
    }

    #[test]
    fn an_exdate_matches_by_moment_in_another_zone() {
        // 10:00 in Copenhagen is 09:00 UTC in winter; the web calendar would compare 10:00 with 09:00.
        let found = series(
            "
DTSTART;TZID=Europe/Copenhagen:20261201T100000
DTEND;TZID=Europe/Copenhagen:20261201T110000
RRULE:FREQ=DAILY;COUNT=3
EXDATE:20261202T090000Z",
        )
        .between(&utc(2026, 12, 1, 0, 0), &utc(2026, 12, 4, 0, 0))
        .unwrap();
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn floating_times_are_read_in_the_persons_zone() {
        let copenhagen = TimeZone::get("Europe/Copenhagen").unwrap();
        let floating = event(
            "
DTSTART:20261201T100000
DTEND:20261201T113000
RRULE:FREQ=DAILY;COUNT=2
EXDATE:20261202T100000",
        );
        let daily = Recurrence::new(&floating, &copenhagen).unwrap();
        let found = daily.between(&utc(2026, 11, 1, 0, 0), &utc(2027, 1, 1, 0, 0)).unwrap();
        assert_eq!(simple(&found), ["2026-12-01T09:00:00Z - 2026-12-01T10:30:00Z"]);
    }

    #[test]
    fn a_duration_instead_of_an_end() {
        let timed = series(
            "
DTSTART;TZID=Europe/Copenhagen:20261201T100000
DURATION:PT1H30M",
        );
        assert_eq!(simple(&timed.first(1).unwrap()), ["2026-12-01T09:00:00Z - 2026-12-01T10:30:00Z"]);
        let days = series(
            "
DTSTART;VALUE=DATE:20261201
DURATION:P3D",
        );
        assert_eq!(simple(&days.first(1).unwrap()), ["2026-12-01T00:00:00Z - 2026-12-03T00:00:00Z"]);
        let neither = series("DTSTART;VALUE=DATE:20261201");
        assert_eq!(simple(&neither.first(1).unwrap()), ["2026-12-01T00:00:00Z - 2026-12-01T00:00:00Z"]);
    }

    #[test]
    fn an_end_before_the_start_lasts_nothing() {
        let backwards = series(
            "
DTSTART:20261201T100000Z
DTEND:20261201T090000Z",
        );
        assert_eq!(simple(&backwards.first(1).unwrap()), ["2026-12-01T10:00:00Z - 2026-12-01T10:00:00Z"]);
    }

    #[test]
    fn an_occurrence_that_started_before_the_range_still_touches_it() {
        let week_long = series(
            "
DTSTART;VALUE=DATE:20261201
DTEND;VALUE=DATE:20261208
RRULE:FREQ=MONTHLY",
        );
        let found = week_long.between(&utc(2027, 3, 5, 0, 0), &utc(2027, 3, 6, 0, 0)).unwrap();
        assert_eq!(simple(&found), ["2027-03-01T00:00:00Z - 2027-03-07T00:00:00Z"]);
        let overnight = series(
            "
DTSTART;TZID=Europe/Copenhagen:20261201T220000
DTEND;TZID=Europe/Copenhagen:20261202T060000
RRULE:FREQ=WEEKLY",
        );
        let found = overnight.between(&utc(2027, 3, 3, 3, 0), &utc(2027, 3, 3, 4, 0)).unwrap();
        assert_eq!(simple(&found), ["2027-03-02T21:00:00Z - 2027-03-03T05:00:00Z"]);
    }

    #[test]
    fn a_rule_without_a_start_or_with_no_interval_is_an_error() {
        assert_eq!(Recurrence::new(&event("SUMMARY:x"), &TimeZone::UTC).unwrap_err(), RecurrenceError::NoStart);
        let zero = series(
            "
DTSTART:20261201T100000Z
RRULE:FREQ=DAILY;INTERVAL=0",
        );
        assert!(matches!(zero.first(1), Err(RecurrenceError::Rule(_))));
    }

    #[test]
    fn a_rule_that_never_matches_does_not_hang() {
        // February has no 30th. The answer is the start alone, and it must come back.
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let never = series(
                "
DTSTART;VALUE=DATE:20260130
RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30",
            );
            let found = never.between(&utc(2026, 1, 1, 0, 0), &utc(2030, 1, 1, 0, 0)).map(|found| found.len());
            done.send(found).unwrap();
        });
        let found = wait.recv_timeout(std::time::Duration::from_secs(10)).expect("expansion came back");
        assert_eq!(found, Ok(1));
    }

    #[test]
    fn the_start_counts_even_when_the_rule_never_reaches_until() {
        // A Tuesday start, a rule of Mondays, and UNTIL before the first Monday.
        let start_only = series(
            "
DTSTART:20261201T100000Z
DTEND:20261201T110000Z
RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20261205T000000Z",
        );
        assert_eq!(simple(&start_only.first(5).unwrap()), ["2026-12-01T10:00:00Z - 2026-12-01T11:00:00Z"]);
        // UNTIL before the start leaves nothing.
        let nothing = series(
            "
DTSTART:20261201T100000Z
RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20261130T000000Z",
        );
        assert_eq!(nothing.first(5).unwrap(), []);
    }

    // Fast-forwarding must give what walking from the start gives, for any range.
    #[test]
    fn fast_forwarding_agrees_with_walking_walk_from_the_start() {
        let rules = [
            "FREQ=DAILY",
            "FREQ=DAILY;INTERVAL=3",
            "FREQ=WEEKLY;BYDAY=MO,WE,FR",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU",
            "FREQ=MONTHLY;BYDAY=-1FR",
            "FREQ=MONTHLY;BYMONTHDAY=31",
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
        ];
        let starts = [
            "DTSTART;TZID=Europe/Copenhagen:20250330T023000\nDTEND;TZID=Europe/Copenhagen:20250330T033000",
            "DTSTART:20250105T230000Z\nDTEND:20250106T013000Z",
            "DTSTART;VALUE=DATE:20250131\nDTEND;VALUE=DATE:20250203",
            "DTSTART;TZID=America/New_York:20250309T013000\nDTEND;TZID=Asia/Tokyo:20250309T180000",
        ];
        let mut seed: u64 = 7;
        let mut next = |bound: i64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as i64).rem_euclid(bound)
        };
        for rule in rules {
            for start in starts {
                let lines = format!("{start}\nRRULE:{rule}");
                // Walked from its start by first(), to an end past every range below.
                let until = if start.contains("VALUE=DATE") { "20300101" } else { "20300101T000000Z" };
                let walked = series(&format!("{lines};UNTIL={until}"));
                let fast = series(&lines);
                for _ in 0..20 {
                    let from = utc(2025, 1, 1, 0, 0)
                        .checked_add(SignedDuration::from_mins(next(4 * 365 * 24 * 60)))
                        .unwrap();
                    let to = from.checked_add(SignedDuration::from_mins(next(45 * 24 * 60))).unwrap();
                    let expected: Vec<_> = walked
                        .first(10_000)
                        .unwrap()
                        .into_iter()
                        .filter(|occurrence| {
                            !starts_after(&occurrence.when, &to) && !ends_before(&occurrence.when, &from)
                        })
                        .collect();
                    assert_eq!(fast.between(&from, &to).unwrap(), expected, "{lines} from {from} to {to}");
                }
            }
        }
    }

    #[test]
    fn weekly_events_keep_wall_time_and_length_across_dst() {
        let check = |start: &str, end: &str, expected: &[civil::Date]| {
            let weekly = series(&format!(
                "DTSTART;TZID=Europe/Copenhagen:{start}\nDTEND;TZID=Europe/Copenhagen:{end}\nRRULE:FREQ=WEEKLY;COUNT=3"
            ));
            let found = weekly.between(&utc(2026, 1, 1, 0, 0), &utc(2027, 1, 1, 0, 0)).unwrap();
            assert_eq!(found.len(), 3);
            for (occurrence, day) in found.iter().zip(expected) {
                let When::Timed { start, end } = &occurrence.when else { panic!("timed") };
                assert_eq!(start.date(), *day);
                assert_eq!(start.time().hour(), 9);
                assert_eq!(end.time().hour(), 10);
                assert_eq!(end.timestamp().duration_since(start.timestamp()), SignedDuration::from_hours(1));
            }
        };
        check(
            "20260322T090000",
            "20260322T100000",
            &[civil::date(2026, 3, 22), civil::date(2026, 3, 29), civil::date(2026, 4, 5)],
        );
        check(
            "20261018T090000",
            "20261018T100000",
            &[civil::date(2026, 10, 18), civil::date(2026, 10, 25), civil::date(2026, 11, 1)],
        );
    }

    #[test]
    /// A local time the spring-forward change skips is moved forward and counted, as Proton's web calendar does
    /// (WebClients `packages/shared/lib/date/timezone.ts`, `convertZonedDateTimeToUTC` with `moveInvalidForward`, 313
    /// to 315; the rule expanded on the wall time, `packages/calendar/recurrence/recurring.ts` 165 to 169), not
    /// dropped as RFC 5545 3.3.10 says: the same event then shows at the same time on every device.
    fn a_skipped_local_time_moves_forward_and_counts_as_the_web_calendar() {
        let daily = series(
            "
DTSTART;TZID=Europe/Copenhagen:20260328T023000
DTEND;TZID=Europe/Copenhagen:20260328T033000
RRULE:FREQ=DAILY;COUNT=3",
        );
        let found = daily.first(5).unwrap();
        let starts: Vec<_> = found
            .iter()
            .map(|occurrence| match &occurrence.when {
                When::Timed { start, .. } => start.timestamp(),
                _ => panic!("timed"),
            })
            .collect();
        assert_eq!(
            starts,
            [
                utc(2026, 3, 28, 1, 30).timestamp(),
                // 02:30 does not exist on the 29th: 03:30 summer time, still counted.
                utc(2026, 3, 29, 1, 30).timestamp(),
                utc(2026, 3, 30, 0, 30).timestamp(),
            ]
        );
    }

    #[test]
    /// A local time the fall-back change repeats is the later of the two, as Proton's web calendar takes it
    /// (`convertZonedDateTimeToUTC` with `moveAmbiguousForward`, `timezone.ts` 311 and 312, "the latest of the two"),
    /// not the first as RFC 5545 3.3.5 says.
    fn a_repeated_local_time_is_the_later_as_the_web_calendar() {
        let daily = series(
            "
DTSTART;TZID=Europe/Copenhagen:20261024T023000
DTEND;TZID=Europe/Copenhagen:20261024T033000
RRULE:FREQ=DAILY;COUNT=3",
        );
        let found = daily.first(3).unwrap();
        let starts: Vec<_> = found
            .iter()
            .map(|occurrence| match &occurrence.when {
                When::Timed { start, .. } => start.timestamp(),
                _ => panic!("timed"),
            })
            .collect();
        assert_eq!(
            starts,
            [
                utc(2026, 10, 24, 0, 30).timestamp(),
                // 02:30 happens twice on the 25th: the later, in winter time.
                utc(2026, 10, 25, 1, 30).timestamp(),
                utc(2026, 10, 26, 1, 30).timestamp(),
            ]
        );
    }

    #[test]
    fn monthly_31st_skips_short_months() {
        let found = series(
            "
DTSTART;VALUE=DATE:20240131
DTEND;VALUE=DATE:20240201
RRULE:FREQ=MONTHLY;BYMONTHDAY=31;COUNT=4",
        )
        .first(4)
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2024-01-31T00:00:00Z - 2024-01-31T00:00:00Z",
                "2024-03-31T00:00:00Z - 2024-03-31T00:00:00Z",
                "2024-05-31T00:00:00Z - 2024-05-31T00:00:00Z",
                "2024-07-31T00:00:00Z - 2024-07-31T00:00:00Z",
            ]
        );
    }

    #[test]
    fn yearly_29_february_only_comes_in_leap_years() {
        let found = series(
            "
DTSTART;VALUE=DATE:20240229
DTEND;VALUE=DATE:20240301
RRULE:FREQ=YEARLY;COUNT=3",
        )
        .first(3)
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2024-02-29T00:00:00Z - 2024-02-29T00:00:00Z",
                "2028-02-29T00:00:00Z - 2028-02-29T00:00:00Z",
                "2032-02-29T00:00:00Z - 2032-02-29T00:00:00Z",
            ]
        );
    }

    #[test]
    fn an_exdate_uses_up_a_count() {
        let daily = series(
            "
DTSTART:20260101T090000Z
DTEND:20260101T100000Z
RRULE:FREQ=DAILY;COUNT=5
EXDATE:20260103T090000Z",
        );
        let found = daily.first(5).unwrap();
        assert_eq!(found.len(), 4);
        assert_eq!(
            numbered(&daily, &found),
            [
                "2026-01-01T09:00:00Z - 2026-01-01T10:00:00Z | 1",
                "2026-01-02T09:00:00Z - 2026-01-02T10:00:00Z | 2",
                "2026-01-04T09:00:00Z - 2026-01-04T10:00:00Z | 4",
                "2026-01-05T09:00:00Z - 2026-01-05T10:00:00Z | 5",
            ]
        );
    }

    #[test]
    fn until_dates_and_exact_date_times_are_inclusive() {
        let all_day = series(
            "
DTSTART;VALUE=DATE:20260101
DTEND;VALUE=DATE:20260102
RRULE:FREQ=DAILY;UNTIL=20260103",
        );
        assert_eq!(
            simple(&all_day.first(5).unwrap()),
            [
                "2026-01-01T00:00:00Z - 2026-01-01T00:00:00Z",
                "2026-01-02T00:00:00Z - 2026-01-02T00:00:00Z",
                "2026-01-03T00:00:00Z - 2026-01-03T00:00:00Z",
            ]
        );
        let exact = series(
            "
DTSTART:20260101T090000Z
DTEND:20260101T100000Z
RRULE:FREQ=DAILY;UNTIL=20260103T090000Z",
        );
        assert_eq!(
            simple(&exact.first(5).unwrap()),
            [
                "2026-01-01T09:00:00Z - 2026-01-01T10:00:00Z",
                "2026-01-02T09:00:00Z - 2026-01-02T10:00:00Z",
                "2026-01-03T09:00:00Z - 2026-01-03T10:00:00Z",
            ]
        );
        let before = series(
            "
DTSTART:20260101T090000Z
DTEND:20260101T100000Z
RRULE:FREQ=DAILY;UNTIL=20260103T085959Z",
        );
        assert_eq!(
            simple(&before.first(5).unwrap()),
            [
                "2026-01-01T09:00:00Z - 2026-01-01T10:00:00Z",
                "2026-01-02T09:00:00Z - 2026-01-02T10:00:00Z",
            ]
        );
    }

    #[test]
    fn an_override_moved_out_of_the_range_stays_out() {
        let parent = event(
            "
DTSTART;TZID=Europe/Copenhagen:20261201T100000
DTEND;TZID=Europe/Copenhagen:20261201T110000
RRULE:FREQ=DAILY;COUNT=3",
        );
        let moved = event(
            "
RECURRENCE-ID;TZID=Europe/Copenhagen:20261202T100000
DTSTART;TZID=Europe/Copenhagen:20261205T150000
DTEND;TZID=Europe/Copenhagen:20261205T160000",
        );
        let mut daily = Recurrence::new(&parent, &TimeZone::UTC).unwrap();
        let moment = Recurrence::overridden_moment(&moved, &TimeZone::UTC).unwrap().unwrap();
        daily.exclude(moment);
        let found = daily.between(&utc(2026, 12, 1, 0, 0), &utc(2026, 12, 4, 0, 0)).unwrap();
        assert_eq!(
            simple(&found),
            ["2026-12-01T09:00:00Z - 2026-12-01T10:00:00Z", "2026-12-03T09:00:00Z - 2026-12-03T10:00:00Z"]
        );
        let alone = Recurrence::new(&moved, &TimeZone::UTC).unwrap();
        assert_eq!(simple(&alone.first(2).unwrap()), ["2026-12-05T14:00:00Z - 2026-12-05T15:00:00Z"]);
        assert!(alone.between(&utc(2026, 12, 1, 0, 0), &utc(2026, 12, 4, 0, 0)).unwrap().is_empty());
    }

    #[test]
    fn an_override_moved_into_the_range_is_listed() {
        let parent = event(
            "
DTSTART;TZID=Europe/Copenhagen:20261201T100000
DTEND;TZID=Europe/Copenhagen:20261201T110000
RRULE:FREQ=DAILY;COUNT=5",
        );
        let moved = event(
            "
RECURRENCE-ID;TZID=Europe/Copenhagen:20261205T100000
DTSTART;TZID=Europe/Copenhagen:20261203T150000
DTEND;TZID=Europe/Copenhagen:20261203T160000",
        );
        let mut daily = Recurrence::new(&parent, &TimeZone::UTC).unwrap();
        let moment = Recurrence::overridden_moment(&moved, &TimeZone::UTC).unwrap().unwrap();
        daily.exclude(moment);
        let found = daily.between(&utc(2026, 12, 1, 0, 0), &utc(2026, 12, 6, 0, 0)).unwrap();
        assert_eq!(
            simple(&found),
            [
                "2026-12-01T09:00:00Z - 2026-12-01T10:00:00Z",
                "2026-12-02T09:00:00Z - 2026-12-02T10:00:00Z",
                "2026-12-03T09:00:00Z - 2026-12-03T10:00:00Z",
                "2026-12-04T09:00:00Z - 2026-12-04T10:00:00Z",
            ]
        );
        let alone = Recurrence::new(&moved, &TimeZone::UTC).unwrap();
        assert_eq!(simple(&alone.first(2).unwrap()), ["2026-12-03T14:00:00Z - 2026-12-03T15:00:00Z"]);
        assert_eq!(alone.between(&utc(2026, 12, 1, 0, 0), &utc(2026, 12, 6, 0, 0)).unwrap().len(), 1);
    }

    #[test]
    fn all_day_weekly_events_keep_dates_across_dst() {
        let found = series(
            "
DTSTART;VALUE=DATE:20261019
DTEND;VALUE=DATE:20261020
RRULE:FREQ=WEEKLY;COUNT=3",
        )
        .between(&utc(2026, 10, 1, 0, 0), &utc(2026, 11, 10, 0, 0))
        .unwrap();
        assert_eq!(
            simple(&found),
            [
                "2026-10-19T00:00:00Z - 2026-10-19T00:00:00Z",
                "2026-10-26T00:00:00Z - 2026-10-26T00:00:00Z",
                "2026-11-02T00:00:00Z - 2026-11-02T00:00:00Z",
            ]
        );
    }

    #[test]
    fn a_range_starting_inside_an_occurrence_includes_it() {
        let found = series(
            "
DTSTART:20260101T090000Z
DTEND:20260101T100000Z
RRULE:FREQ=DAILY;COUNT=1",
        )
        .between(&utc(2026, 1, 1, 9, 30), &utc(2026, 1, 1, 10, 0))
        .unwrap();
        assert_eq!(simple(&found), ["2026-01-01T09:00:00Z - 2026-01-01T10:00:00Z"]);
    }
}
