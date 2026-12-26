//! The repeating rules Proton's apps make and keep, ported from the web calendar (`getIsRruleSupported` in
//! `packages/calendar/recurrence/rrule.ts`, for a person's own events): daily, weekly, monthly or yearly, within
//! Proton's limits. Proton's server refuses others, and an event with one would not edit in the web calendar.

use mail_ical::{ByDay, Freq, Recur, Sign};

/// The most occurrences a rule may count (`FREQUENCY_COUNT_MAX`).
pub const COUNT_MAX: u32 = 50 - 1;

/// The last day a rule may end on (`MAXIMUM_DATE`), as an iCal date.
const LAST_DAY: &str = "20371231";

/// Whether Proton's apps make and keep `rule`, given as its RRULE value (`until` as written there).
#[must_use]
pub fn supported(rule: &Recur, until: Option<&str>) -> bool {
    let interval = rule.interval.unwrap_or(1);
    let interval_max = match rule.freq {
        Freq::Daily | Freq::Monthly => 1000 - 1,
        Freq::Weekly => 5000 - 1,
        Freq::Yearly => 100 - 1,
        Freq::Secondly | Freq::Minutely | Freq::Hourly => return false,
    };
    // `getHasUnsupportedProperties`: the parts each frequency may have.
    let always_unsupported = !rule.by_second.is_empty() || !rule.by_minute.is_empty() || !rule.by_hour.is_empty() || !rule.by_week_no.is_empty();
    let unsupported = always_unsupported
        || match rule.freq {
            Freq::Daily => !rule.by_day.is_empty() || !rule.by_month_day.is_empty() || !rule.by_month.is_empty() || !rule.by_set_pos.is_empty(),
            Freq::Weekly => !rule.by_month_day.is_empty() || !rule.by_month.is_empty() || !rule.by_set_pos.is_empty(),
            Freq::Monthly => !rule.by_month.is_empty(),
            _ => !rule.by_day.is_empty() || !rule.by_set_pos.is_empty(),
        };
    if unsupported || interval > interval_max || rule.count.is_some_and(|count| count > COUNT_MAX) {
        return false;
    }
    if until.is_some_and(after_the_last_day) {
        return false;
    }
    match rule.freq {
        Freq::Monthly => {
            if rule.by_day.len() > 1 || rule.by_set_pos.len() > 1 || rule.by_month_day.len() > 1 {
                return false;
            }
            // `getDayAndSetpos`: `2MO` is a day and its place, as `MO` with `BYSETPOS=2` is.
            let (day, place) = match rule.by_day.first() {
                Some(ByDay::Fixed(place, _)) => (true, Some(i32::from(place.get()))),
                Some(ByDay::Every(_)) => (true, rule.by_set_pos.first().map(signed)),
                None => (false, rule.by_set_pos.first().map(signed)),
            };
            match (day, place) {
                (true, Some(place)) => [-1, 1, 2, 3, 4].contains(&place) && rule.by_month_day.is_empty(),
                (false, None) => true,
                _ => false,
            }
        }
        Freq::Yearly => {
            if rule.by_month_day.len() > 1 || rule.by_month.len() > 1 || rule.by_year_day.len() > 1 {
                return false;
            }
            rule.by_month_day.is_empty() || !rule.by_month.is_empty()
        }
        _ => true,
    }
}

fn signed(place: &mail_ical::Signed<mail_ical::DayOrdinal>) -> i32 {
    let value = i32::from(place.value.as_num());
    if place.sign == Sign::Neg { -value } else { value }
}

/// Whether an UNTIL (`20380101`, `20371231T120000Z`) is after the start of the last day.
fn after_the_last_day(until: &str) -> bool {
    let (day, time) = until.split_once('T').unwrap_or((until, ""));
    day > LAST_DAY || (day == LAST_DAY && time.trim_end_matches('Z').bytes().any(|digit| digit != b'0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: &str) -> (Recur, Option<String>) {
        let ics = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:r\r\nDTSTAMP:20260101T000000Z\r\n\
             DTSTART:20260101T000000Z\r\nRRULE:{value}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let rule = mail_ical::VCalendar::from_bytes(ics.as_bytes()).expect("a calendar").cal.events.remove(0).rrule.expect("a rule").value;
        let until = value.split(';').find_map(|part| part.strip_prefix("UNTIL=")).map(str::to_owned);
        (rule, until)
    }

    fn ok(value: &str) -> bool {
        let (rule, until) = read(value);
        supported(&rule, until.as_deref())
    }

    #[test]
    fn the_rules_proton_keeps_pass() {
        for value in [
            "FREQ=DAILY",
            "FREQ=WEEKLY;BYDAY=MO,WE,FR",
            "FREQ=WEEKLY;INTERVAL=2;COUNT=10",
            "FREQ=MONTHLY;BYMONTHDAY=15",
            "FREQ=MONTHLY;BYDAY=2TU",
            "FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1",
            "FREQ=YEARLY",
            "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=1",
            "FREQ=DAILY;UNTIL=20371231",
            "FREQ=DAILY;COUNT=49",
        ] {
            assert!(ok(value), "{value}");
        }
    }

    #[test]
    fn the_rules_proton_refuses_do_not() {
        for value in [
            "FREQ=HOURLY",
            "FREQ=MINUTELY;COUNT=5",
            "FREQ=DAILY;COUNT=50",
            "FREQ=DAILY;BYHOUR=9,17",
            "FREQ=DAILY;BYDAY=MO",
            "FREQ=YEARLY;INTERVAL=100",
            "FREQ=MONTHLY;BYDAY=MO",
            "FREQ=MONTHLY;BYDAY=5MO",
            "FREQ=MONTHLY;BYMONTHDAY=1,15",
            "FREQ=YEARLY;BYMONTHDAY=1",
            "FREQ=DAILY;UNTIL=20380101",
            "FREQ=DAILY;UNTIL=20371231T120000Z",
        ] {
            assert!(!ok(value), "{value}");
        }
    }
}
