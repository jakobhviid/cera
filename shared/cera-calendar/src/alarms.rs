//! Reminders (ARCHITECTURE.md, "Calendar"). Proton's server works out when each reminder fires: a calendar's
//! alarms (`calendar/v1/{id}/alarms`, and the alarm changes in its events) carry the moment (`Occurrence`) and the
//! VALARM trigger it came from. The core does not compute them from the events itself. What it does need, as
//! Proton's web calendar does (WebClients, `packages/calendar/alarms.ts`, GPL-3.0), is the start of the occurrence
//! a reminder is for, to say "in 15 minutes" and to open it: a recurring event's DTSTART is its first occurrence,
//! not this one.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AlarmError {
    #[error("not a trigger: {0:?}")]
    Trigger(String),
}

/// One reminder, as Proton's server gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    pub id: String,
    pub calendar_id: String,
    pub event_id: String,
    /// When it fires.
    pub fires_at: Timestamp,
    /// The VALARM trigger it came from, such as `-PT15M`.
    pub trigger: String,
}

/// How late a reminder may still be posted, as the web calendar allows: one missed by more, while asleep or not
/// running, is dropped rather than posted late (PRINCIPLES.md, 2).
pub const LATE_BY_AT_MOST: SignedDuration = SignedDuration::from_mins(1);

impl Alarm {
    /// The start of the occurrence this reminder is for. `zone` is the person's: across a change to summer time
    /// between the reminder and the event, the trigger is kept on the clock, as the web calendar does it.
    pub fn event_start(&self, zone: &TimeZone) -> Result<Timestamp, AlarmError> {
        let lead = trigger_length(&self.trigger)?;
        let event = self.fires_at.checked_sub(lead).map_err(|_| AlarmError::Trigger(self.trigger.clone()))?;
        let shift = zone.to_offset(event).duration_since(zone.to_offset(self.fires_at));
        event.checked_sub(shift).map_err(|_| AlarmError::Trigger(self.trigger.clone()))
    }
}

/// The reminders to post or schedule from `now` up to `horizon` ahead, soonest first: on the Mac the next 24
/// hours go to the system ahead of time. Those missed by more than [`LATE_BY_AT_MOST`] are left out.
pub fn upcoming(alarms: &[Alarm], now: Timestamp, horizon: SignedDuration) -> Vec<&Alarm> {
    let earliest = now.checked_sub(LATE_BY_AT_MOST).unwrap_or(now);
    let latest = now.checked_add(horizon).unwrap_or(Timestamp::MAX);
    let mut due: Vec<&Alarm> =
        alarms.iter().filter(|alarm| alarm.fires_at >= earliest && alarm.fires_at <= latest).collect();
    due.sort_by(|first, second| first.fires_at.cmp(&second.fires_at).then_with(|| first.id.cmp(&second.id)));
    due
}

/// A trigger's duration (RFC 5545, 3.3.6): negative before the event, positive after. Weeks and days count as
/// exact 7 and 1 days, as the web calendar counts them; the summer-time correction is
/// [`Alarm::event_start`]'s. Proton's server sends these, so a malformed one is an error, never a panic.
pub fn trigger_length(trigger: &str) -> Result<SignedDuration, AlarmError> {
    let invalid = || AlarmError::Trigger(trigger.to_owned());
    let (negative, rest) = match trigger.as_bytes().first() {
        Some(b'-') => (true, &trigger[1..]),
        Some(b'+') => (false, &trigger[1..]),
        _ => (false, trigger),
    };
    let rest = rest.strip_prefix('P').ok_or_else(invalid)?;
    let mut seconds: i64 = 0;
    let mut in_time = false;
    let mut any = false;
    let mut any_time = false;
    let mut number: Option<i64> = None;
    for character in rest.chars() {
        if let Some(digit) = character.to_digit(10) {
            let so_far = number.unwrap_or(0);
            number = Some(so_far.checked_mul(10).and_then(|n| n.checked_add(i64::from(digit))).ok_or_else(invalid)?);
            continue;
        }
        let unit: i64 = match (character, in_time) {
            ('T', false) if number.is_none() => {
                in_time = true;
                continue;
            }
            ('W', false) => 7 * 24 * 3600,
            ('D', false) => 24 * 3600,
            ('H', true) => 3600,
            ('M', true) => 60,
            ('S', true) => 1,
            _ => return Err(invalid()),
        };
        let amount = number.take().ok_or_else(invalid)?;
        seconds = amount.checked_mul(unit).and_then(|part| seconds.checked_add(part)).ok_or_else(invalid)?;
        any = true;
        any_time |= in_time;
    }
    if number.is_some() || !any || (in_time && !any_time) {
        return Err(invalid());
    }
    Ok(SignedDuration::from_secs(if negative { -seconds } else { seconds }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn alarm(id: &str, fires_at: &str, trigger: &str) -> Alarm {
        Alarm {
            id: id.into(),
            calendar_id: "calendar".into(),
            event_id: "event".into(),
            fires_at: at(fires_at),
            trigger: trigger.into(),
        }
    }

    fn copenhagen() -> TimeZone {
        TimeZone::get("Europe/Copenhagen").unwrap()
    }

    #[test]
    fn reads_triggers() {
        let minutes = |m: i64| Ok(SignedDuration::from_mins(m));
        assert_eq!(trigger_length("-PT15M"), minutes(-15));
        assert_eq!(trigger_length("PT0S"), minutes(0));
        assert_eq!(trigger_length("+PT1H30M"), minutes(90));
        assert_eq!(trigger_length("-P1D"), minutes(-24 * 60));
        assert_eq!(trigger_length("-P2W"), minutes(-14 * 24 * 60));
        // An all-day event's "the day before at 9:00": 15 hours before its midnight.
        assert_eq!(trigger_length("-PT15H"), minutes(-15 * 60));
        assert_eq!(trigger_length("-P1DT2H3M4S"), Ok(SignedDuration::from_secs(-(26 * 3600 + 3 * 60 + 4))));
    }

    #[test]
    fn refuses_what_is_not_a_trigger() {
        for text in ["", "-", "P", "PT", "15M", "-PT15", "PT15D", "P15H", "PTT1H", "-PT15M ", "P1DT", "-PT99999999999999999999M"] {
            assert_eq!(trigger_length(text), Err(AlarmError::Trigger(text.into())), "{text:?}");
        }
    }

    #[test]
    fn finds_the_start_of_the_occurrence() {
        let fifteen_before = alarm("1", "2026-12-01T08:45:00Z", "-PT15M");
        assert_eq!(fifteen_before.event_start(&copenhagen()), Ok(at("2026-12-01T09:00:00Z")));
        let after_start = alarm("2", "2026-12-01T09:05:00Z", "PT5M");
        assert_eq!(after_start.event_start(&copenhagen()), Ok(at("2026-12-01T09:00:00Z")));
    }

    #[test]
    fn keeps_the_trigger_on_the_clock_across_summer_time() {
        // A week before 10:00 on 1 April in Copenhagen: 10:00 on 25 March, still winter time (09:00 UTC). The
        // event is at 10:00 summer time, 08:00 UTC, not a plain week after the reminder.
        let week_before = alarm("1", "2026-03-25T09:00:00Z", "-P1W");
        assert_eq!(week_before.event_start(&copenhagen()), Ok(at("2026-04-01T08:00:00Z")));
        // And back: a week before 10:00 on 28 October, summer time then, winter time at the event.
        let into_winter = alarm("2", "2026-10-21T08:00:00Z", "-P1W");
        assert_eq!(into_winter.event_start(&copenhagen()), Ok(at("2026-10-28T09:00:00Z")));
        // Nothing to correct in UTC.
        assert_eq!(week_before.event_start(&TimeZone::UTC), Ok(at("2026-04-01T09:00:00Z")));
    }

    #[test]
    fn a_malformed_trigger_is_an_error() {
        let broken = alarm("1", "2026-12-01T08:45:00Z", "soon");
        assert_eq!(broken.event_start(&copenhagen()), Err(AlarmError::Trigger("soon".into())));
    }

    #[test]
    fn lists_what_is_due_soonest_first() {
        let now = at("2026-12-01T12:00:00Z");
        let alarms = [
            alarm("later", "2026-12-02T11:00:00Z", "-PT15M"),
            alarm("missed", "2026-12-01T11:58:00Z", "-PT15M"),
            alarm("just-missed", "2026-12-01T11:59:30Z", "-PT15M"),
            alarm("tomorrow-too-far", "2026-12-02T12:00:01Z", "-PT15M"),
            alarm("soon", "2026-12-01T12:10:00Z", "-PT15M"),
            alarm("at-the-horizon", "2026-12-02T12:00:00Z", "-PT15M"),
        ];
        let due: Vec<&str> =
            upcoming(&alarms, now, SignedDuration::from_hours(24)).iter().map(|alarm| alarm.id.as_str()).collect();
        assert_eq!(due, ["just-missed", "soon", "later", "at-the-horizon"]);
    }
}
