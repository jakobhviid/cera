//! Repeat's Custom… (DESIGN.md, "Making and changing events": the full form's Repeat with Custom…), as Proton's web
//! calendar's custom frequency form models it (WebClients, GPL-3.0: `propertiesToFrequencyModel.tsx`,
//! `modelToFrequencyProperties.ts`, `getFrequencyModelChange.ts`, `packages/calendar/recurrence/rrule.ts`): every so
//! many days, weeks (on some weekdays), months (on the start's date, its weekday's place in the month, or its last
//! such weekday) or years; ending never, after so many times, or on a day. Within Proton's limits (`rules`), so a rule
//! made here is one Proton keeps and the web calendar edits.
//!
//! A rule beyond what the form models (several month days, say) is read as none, and the form keeps it as it is.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::ToSpan as _;

use crate::rules::COUNT_MAX;

/// How often, as the form's first choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    pub const ALL: [Frequency; 4] = [Frequency::Daily, Frequency::Weekly, Frequency::Monthly, Frequency::Yearly];

    /// The most a rule may skip at this frequency (`FREQUENCY_INTERVALS_MAX`).
    pub fn interval_max(self) -> u32 {
        match self {
            Frequency::Daily | Frequency::Monthly => 1000 - 1,
            Frequency::Weekly => 5000 - 1,
            Frequency::Yearly => 100 - 1,
        }
    }

    /// Its unit, as the form's interval says it: "day" or "days".
    pub fn unit(self, count: u32) -> &'static str {
        match (self, count == 1) {
            (Frequency::Daily, true) => "day",
            (Frequency::Daily, false) => "days",
            (Frequency::Weekly, true) => "week",
            (Frequency::Weekly, false) => "weeks",
            (Frequency::Monthly, true) => "month",
            (Frequency::Monthly, false) => "months",
            (Frequency::Yearly, true) => "year",
            (Frequency::Yearly, false) => "years",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Frequency::Daily => "DAILY",
            Frequency::Weekly => "WEEKLY",
            Frequency::Monthly => "MONTHLY",
            Frequency::Yearly => "YEARLY",
        }
    }
}

/// Which day of the month a monthly rule falls on, from its start (`MONTHLY_TYPE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonthlyOn {
    /// The start's date: "on day 15".
    Date,
    /// The start's weekday, its place in the month: "on the second Tuesday".
    Weekday,
    /// The start's weekday, the last in the month: "on the last Friday".
    LastWeekday,
}

/// When a rule ends (`END_TYPE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    Never,
    /// After so many occurrences, at most [`COUNT_MAX`].
    After(u32),
    /// On this day, its last occurrence that day at the latest.
    On(Date),
}

/// A custom rule as the form edits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custom {
    pub frequency: Frequency,
    /// Every so many, from 1.
    pub interval: u32,
    /// The weekdays of a weekly rule, the start's always among them.
    pub days: Vec<Weekday>,
    pub monthly: MonthlyOn,
    pub ends: Ends,
}

/// The last day a rule may end on (`MAXIMUM_DATE`).
pub const LAST_DAY: Date = Date::constant(2037, 12, 31);

/// Monday first, as RRULE names them.
const DAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "MO"),
    (Weekday::Tuesday, "TU"),
    (Weekday::Wednesday, "WE"),
    (Weekday::Thursday, "TH"),
    (Weekday::Friday, "FR"),
    (Weekday::Saturday, "SA"),
    (Weekday::Sunday, "SU"),
];

fn day_name(day: Weekday) -> &'static str {
    DAYS.iter().find(|(weekday, _)| *weekday == day).map_or("MO", |(_, name)| name)
}

fn day_of(name: &str) -> Option<Weekday> {
    DAYS.iter().find(|(_, short)| *short == name).map(|(day, _)| *day)
}

/// The place of `date`'s weekday in its month, from the start (`getPositiveSetpos`): 1 to 5.
pub fn place_in_month(date: Date) -> i8 {
    (date.day() - 1) / 7 + 1
}

/// Whether `date`'s weekday is the last such in its month (`getNegativeSetpos` is -1).
pub fn last_in_month(date: Date) -> bool {
    date.checked_add(7.days()).is_ok_and(|week_on| week_on.month() != date.month())
}

impl Custom {
    /// The form's start for an event starting on `start` with no custom rule yet: every week on its weekday, as the
    /// web calendar opens it, ending never.
    pub fn new(start: Date) -> Self {
        Self { frequency: Frequency::Weekly, interval: 1, days: vec![start.weekday()], monthly: MonthlyOn::Date, ends: Ends::Never }
    }

    /// `rule` (an RRULE's value) as the form edits it, for an event starting on `start` in `zone`; none for a rule
    /// beyond the form, which a form keeps as it is.
    pub fn from_rule(rule: &str, start: Date, zone: &TimeZone) -> Option<Self> {
        let mut custom = Self::new(start);
        let (mut by_day, mut by_set_pos, mut count, mut until) = (None, None, None, None);
        let (mut by_month_day, mut by_month) = (false, false);
        let mut frequency = None;
        for part in rule.trim().split(';').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=')?;
            match name {
                "FREQ" => frequency = Some(*Frequency::ALL.iter().find(|frequency| frequency.name() == value)?),
                "INTERVAL" => custom.interval = value.parse().ok().filter(|interval| *interval >= 1)?,
                "BYDAY" => by_day = Some(value.to_owned()),
                "BYSETPOS" => by_set_pos = Some(value.parse::<i8>().ok()?),
                "COUNT" => count = Some(value.parse::<u32>().ok()?),
                "UNTIL" => until = Some(until_day(value, zone)?),
                "WKST" => {}
                // A month's day or a year's month is the start's, as the web calendar writes none.
                "BYMONTHDAY" if value.parse::<i8>().ok() == Some(start.day()) => by_month_day = true,
                "BYMONTH" if value.parse::<i8>().ok() == Some(start.month()) => by_month = true,
                _ => return None,
            }
        }
        custom.frequency = frequency?;
        // The start supplies these parts where the web calendar writes them. Elsewhere they are beyond the form.
        let unsupported_date_part = match custom.frequency {
            Frequency::Daily | Frequency::Weekly => by_month || by_month_day,
            Frequency::Monthly => by_month || (by_month_day && by_day.is_some()),
            Frequency::Yearly => by_month_day && !by_month,
        };
        if unsupported_date_part || (by_set_pos.is_some() && custom.frequency != Frequency::Monthly) {
            return None;
        }
        if custom.interval > custom.frequency.interval_max() {
            return None;
        }
        custom.ends = match (count, until) {
            (Some(count), None) if (1..=COUNT_MAX).contains(&count) => Ends::After(count),
            (None, Some(day)) if day <= LAST_DAY => Ends::On(day),
            (None, None) => Ends::Never,
            _ => return None,
        };
        match (custom.frequency, by_day) {
            (Frequency::Weekly, Some(days)) => {
                let mut read: Vec<Weekday> = days.split(',').map(day_of).collect::<Option<_>>()?;
                if !read.contains(&start.weekday()) {
                    read.push(start.weekday());
                }
                custom.days = sorted(read);
            }
            (Frequency::Monthly, Some(day)) => {
                // `2TU`, or `TU` with BYSETPOS=2, the start's weekday and its place.
                let (place, name) = match day.find(|letter: char| letter.is_ascii_alphabetic()) {
                    Some(0) => (by_set_pos?, day.as_str()),
                    Some(_) if by_set_pos.is_some() => return None,
                    Some(at) => (day[..at].parse::<i8>().ok()?, &day[at..]),
                    None => return None,
                };
                if day_of(name)? != start.weekday() {
                    return None;
                }
                custom.monthly = match place {
                    -1 if last_in_month(start) => MonthlyOn::LastWeekday,
                    place if place == place_in_month(start) && place <= 4 => MonthlyOn::Weekday,
                    _ => return None,
                };
            }
            (_, Some(_)) => return None,
            (_, None) if by_set_pos.is_some() => return None,
            (_, None) => {}
        }
        Some(custom)
    }

    /// The RRULE value for an event starting on `start` (all day or in `zone`), as the web calendar writes it: the
    /// frequency, an interval above 1, a weekly rule's days where there are several, a monthly rule's weekday and its
    /// place, a COUNT, or an UNTIL at the end of its day in the start's zone, in UTC (an all-day event's a date).
    pub fn rule(&self, start: Date, all_day: bool, zone: &TimeZone) -> String {
        let mut parts = vec![format!("FREQ={}", self.frequency.name())];
        let interval = self.interval.clamp(1, self.frequency.interval_max());
        if interval > 1 {
            parts.push(format!("INTERVAL={interval}"));
        }
        match self.frequency {
            Frequency::Weekly => {
                let mut days = self.days.clone();
                if !days.contains(&start.weekday()) {
                    days.push(start.weekday());
                }
                let days = sorted(days);
                if days.len() > 1 {
                    parts.push(format!("BYDAY={}", days.iter().map(|day| day_name(*day)).collect::<Vec<_>>().join(",")));
                }
            }
            Frequency::Monthly => match self.monthly {
                MonthlyOn::Date => {}
                // A fifth weekday is the last, as the web calendar makes it (`getFrequencyModelChange`).
                MonthlyOn::Weekday if place_in_month(start) <= 4 => {
                    parts.push(format!("BYDAY={}", day_name(start.weekday())));
                    parts.push(format!("BYSETPOS={}", place_in_month(start)));
                }
                MonthlyOn::Weekday | MonthlyOn::LastWeekday => {
                    parts.push(format!("BYDAY={}", day_name(start.weekday())));
                    parts.push("BYSETPOS=-1".to_owned());
                }
            },
            Frequency::Daily | Frequency::Yearly => {}
        }
        match self.ends {
            Ends::Never => {}
            Ends::After(count) => parts.push(format!("COUNT={}", count.clamp(1, COUNT_MAX))),
            Ends::On(day) => {
                let day = day.max(start).min(LAST_DAY);
                if all_day {
                    parts.push(format!("UNTIL={}", day.strftime("%Y%m%d")));
                } else {
                    // `getUntilProperty`: the end of that day in the start's zone, in UTC.
                    let end = day.at(23, 59, 59, 0).to_zoned(zone.clone()).map(|end| end.with_time_zone(TimeZone::UTC));
                    match end {
                        Ok(end) => parts.push(format!("UNTIL={}", end.strftime("%Y%m%dT%H%M%SZ"))),
                        Err(_) => parts.push(format!("UNTIL={}T235959Z", day.strftime("%Y%m%d"))),
                    }
                }
            }
        }
        parts.join(";")
    }

    /// The rule once the event's start moves from `from` to `to` (`getFrequencyModelChange`): a weekly rule's start
    /// day moved with it (kept where the new day is chosen already), a monthly rule's last weekday kept only where
    /// the new start is the last, and an end before the new start moved to it.
    pub fn moved(&self, from: Date, to: Date) -> Self {
        let mut moved = self.clone();
        let (old, new) = (from.weekday(), to.weekday());
        if !moved.days.contains(&new) {
            moved.days = sorted(moved.days.iter().map(|day| if *day == old { new } else { *day }).collect());
        }
        if !moved.days.contains(&new) {
            moved.days.push(new);
            moved.days = sorted(moved.days);
        }
        moved.monthly = match moved.monthly {
            MonthlyOn::LastWeekday if !last_in_month(to) => MonthlyOn::Weekday,
            MonthlyOn::Weekday if place_in_month(to) == 5 => MonthlyOn::LastWeekday,
            other => other,
        };
        if let Ends::On(day) = moved.ends
            && day < to
        {
            moved.ends = Ends::On(to);
        }
        moved
    }

    /// The rule in words for an event starting on `start`: "Every 2 weeks on Monday and Wednesday, 10 times",
    /// "Every month on the last Friday, until 31 March 2027". Every Weekday is Monday to Friday here; [`Custom::words_in`]
    /// says it for a week that starts on another day.
    pub fn words(&self, start: Date) -> String {
        self.words_in(start, Weekday::Monday)
    }

    /// [`Custom::words`] for a week starting on `week_start`, whose Every Weekday is its first five days.
    pub fn words_in(&self, start: Date, week_start: Weekday) -> String {
        let interval = self.interval.max(1);
        let mut every = if interval == 1 { format!("Every {}", self.frequency.unit(1)) } else { format!("Every {interval} {}", self.frequency.unit(interval)) };
        // The week's working days every week is what Repeat calls Every Weekday: said so ("Every weekday, 5 times"), not
        // as five days listed.
        let weekdays = self.frequency == Frequency::Weekly && interval == 1 && {
            let mut days = self.days.clone();
            if !days.contains(&start.weekday()) {
                days.push(start.weekday());
            }
            sorted(days) == sorted(working_days(week_start).to_vec())
        };
        if weekdays {
            every = "Every weekday".to_owned();
        }
        let on = match self.frequency {
            Frequency::Weekly if weekdays => String::new(),
            Frequency::Daily => String::new(),
            Frequency::Weekly => {
                let mut days = self.days.clone();
                if !days.contains(&start.weekday()) {
                    days.push(start.weekday());
                }
                format!(" on {}", listed(&sorted(days).iter().map(|day| weekday_name(*day).to_owned()).collect::<Vec<_>>()))
            }
            Frequency::Monthly => match self.monthly {
                MonthlyOn::Date => format!(" on day {}", start.day()),
                MonthlyOn::Weekday if place_in_month(start) <= 4 => format!(" on the {} {}", ordinal(place_in_month(start)), weekday_name(start.weekday())),
                MonthlyOn::Weekday | MonthlyOn::LastWeekday => format!(" on the last {}", weekday_name(start.weekday())),
            },
            Frequency::Yearly => format!(" on {}", start.strftime("%-d %B")),
        };
        let ends = match self.ends {
            Ends::Never => String::new(),
            Ends::After(1) => ", once".to_owned(),
            Ends::After(count) => format!(", {count} times"),
            Ends::On(day) => format!(", until {}", day.strftime("%-d %B %Y")),
        };
        format!("{every}{on}{ends}")
    }
}

/// What Repeat says for an event that does not repeat (Proton's own words, as the web calendar's `FrequencyInput.tsx`).
pub const DOES_NOT_REPEAT: &str = "Does Not Repeat";

/// The days "Every Weekday" is for a week starting on `week_start`: its first five days, as the web calendar takes
/// them (`FrequencyInput.tsx`, from the week's start): Monday to Friday for a week starting on Monday, Sunday to
/// Thursday for one starting on Sunday, Saturday to Wednesday for one starting on Saturday (decided by the orchestrator,
/// 2026-12-30, as Proton's).
pub fn working_days(week_start: Weekday) -> [Weekday; 5] {
    let mut days = [week_start; 5];
    for (at, day) in days.iter_mut().enumerate() {
        *day = week_start.wrapping_add(at as i64);
    }
    days
}

/// Repeat's named choices for an event starting on a day, as the web calendar's menu offers them (WebClients,
/// `FrequencyInput.tsx`, `useMonthlyOptions.tsx`): each says the case it is for ("Every Week on Wednesday", "Every
/// Month on Day 30"), so a name changes as the start moves, and one that does not apply to the start is not offered
/// (a weekday rule for a Saturday, "the fifth Tuesday"). Anything else is Custom…. "Every Weekday" is the week's
/// first five days ([`working_days`]); the functions without a week's start take Monday's (the sentence's reading).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Daily,
    Weekdays,
    Weekly,
    Monthly(MonthlyOn),
    Yearly,
}

impl Preset {
    /// The choices offered for an event starting on `start`, in the web calendar's order, for a week from Monday.
    pub fn offered(start: Date) -> Vec<Preset> {
        Self::offered_in(start, Weekday::Monday)
    }

    /// The choices offered for an event starting on `start` in a week starting on `week_start`.
    pub fn offered_in(start: Date, week_start: Weekday) -> Vec<Preset> {
        let mut presets = vec![Preset::Daily];
        if working_days(week_start).contains(&start.weekday()) {
            presets.push(Preset::Weekdays);
        }
        presets.push(Preset::Weekly);
        presets.push(Preset::Monthly(MonthlyOn::Date));
        // No "the fifth Tuesday", and "the last" only where the start is the last such day.
        if place_in_month(start) <= 4 {
            presets.push(Preset::Monthly(MonthlyOn::Weekday));
        }
        if last_in_month(start) {
            presets.push(Preset::Monthly(MonthlyOn::LastWeekday));
        }
        presets.push(Preset::Yearly);
        presets
    }

    /// Its words in the menu, for an event starting on `start`, in a week from Monday.
    pub fn title(self, start: Date) -> String {
        self.title_in(start, Weekday::Monday)
    }

    /// Its words in the menu, for an event starting on `start` in a week starting on `week_start`: "Every Weekday
    /// (Sunday to Thursday)" for a week from Sunday.
    pub fn title_in(self, start: Date, week_start: Weekday) -> String {
        match self {
            Preset::Daily => "Every Day".to_owned(),
            Preset::Weekdays => {
                let days = working_days(week_start);
                format!("Every Weekday ({} to {})", weekday_name(days[0]), weekday_name(days[4]))
            }
            Preset::Weekly => format!("Every Week on {}", weekday_name(start.weekday())),
            Preset::Monthly(MonthlyOn::Date) => format!("Every Month on Day {}", start.day()),
            Preset::Monthly(MonthlyOn::Weekday) => {
                let place = ordinal(place_in_month(start));
                format!("Every Month on the {}{} {}", place[..1].to_uppercase(), &place[1..], weekday_name(start.weekday()))
            }
            Preset::Monthly(MonthlyOn::LastWeekday) => format!("Every Month on the Last {}", weekday_name(start.weekday())),
            Preset::Yearly => "Every Year".to_owned(),
        }
    }

    /// The rule it makes for an event starting on `start`, as the form edits one, in a week from Monday.
    pub fn custom(self, start: Date) -> Custom {
        self.custom_in(start, Weekday::Monday)
    }

    /// The rule it makes for an event starting on `start` in a week starting on `week_start`.
    pub fn custom_in(self, start: Date, week_start: Weekday) -> Custom {
        let new = Custom::new(start);
        match self {
            Preset::Daily => Custom { frequency: Frequency::Daily, ..new },
            Preset::Weekdays => Custom { days: sorted(working_days(week_start).to_vec()), ..new },
            Preset::Weekly => new,
            Preset::Monthly(on) => Custom { frequency: Frequency::Monthly, monthly: on, ..new },
            Preset::Yearly => Custom { frequency: Frequency::Yearly, ..new },
        }
    }

    /// The choice a rule is for an event starting on `start`: every one, no interval, no end, and the start's own
    /// case. None where it is a Custom rule. Every Weekday is Monday to Friday here.
    pub fn of(custom: &Custom, start: Date) -> Option<Preset> {
        Self::of_in(custom, start, Weekday::Monday)
    }

    /// [`Preset::of`] in a week starting on `week_start`.
    pub fn of_in(custom: &Custom, start: Date, week_start: Weekday) -> Option<Preset> {
        if custom.interval != 1 || custom.ends != Ends::Never {
            return None;
        }
        match custom.frequency {
            Frequency::Daily => Some(Preset::Daily),
            Frequency::Yearly => Some(Preset::Yearly),
            Frequency::Weekly => {
                let mut days = custom.days.clone();
                if !days.contains(&start.weekday()) {
                    days.push(start.weekday());
                }
                let days = sorted(days);
                if days == [start.weekday()] {
                    Some(Preset::Weekly)
                } else if days == sorted(working_days(week_start).to_vec()) {
                    Some(Preset::Weekdays)
                } else {
                    None
                }
            }
            Frequency::Monthly => Self::offered_in(start, week_start).into_iter().find(|preset| *preset == Preset::Monthly(custom.monthly)),
        }
    }
}

/// The day an UNTIL ends on, in the start's zone (`getUntilDate`): a date as it is, a time in UTC read there.
fn until_day(value: &str, zone: &TimeZone) -> Option<Date> {
    let (day, time) = value.split_once('T').unwrap_or((value, ""));
    let date = Date::strptime("%Y%m%d", day).ok()?;
    if time.is_empty() {
        return Some(date);
    }
    let time = time.trim_end_matches('Z');
    let at = jiff::civil::Time::strptime("%H%M%S", time).ok()?;
    let zoned = date.to_datetime(at).to_zoned(TimeZone::UTC).ok()?;
    Some(zoned.with_time_zone(zone.clone()).date())
}

fn sorted(mut days: Vec<Weekday>) -> Vec<Weekday> {
    days.sort_by_key(|day| day.to_monday_zero_offset());
    days.dedup();
    days
}

/// A weekday's name, as the form's words say it.
pub fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

/// "first" to "fourth".
pub fn ordinal(place: i8) -> &'static str {
    match place {
        1 => "first",
        2 => "second",
        3 => "third",
        _ => "fourth",
    }
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recurrence::{Moment, Recurrence};
    use jiff::civil::date;
    use mail_ical::VCalendar;

    fn copenhagen() -> TimeZone {
        TimeZone::get("Europe/Copenhagen").expect("a zone")
    }

    fn all_day_occurrences(custom: &Custom, start: Date) -> Vec<Date> {
        let zone = TimeZone::UTC;
        let rule = custom.rule(start, true, &zone);
        let end = start.tomorrow().expect("the next day");
        let ics = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:r\r\nDTSTAMP:20260101T000000Z\r\n\
             DTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{}\r\nRRULE:{rule}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            start.strftime("%Y%m%d"),
            end.strftime("%Y%m%d")
        );
        let event = VCalendar::from_bytes(ics.as_bytes()).expect("a calendar").cal.events.remove(0);
        Recurrence::new(&event, &zone)
            .expect("a recurrence")
            .first(10)
            .expect("occurrences")
            .into_iter()
            .map(|occurrence| match occurrence.moment {
                Moment::Day(day) => day,
                Moment::At(_) => panic!("an all-day occurrence"),
            })
            .collect()
    }

    #[test]
    fn a_custom_rule_is_written_as_the_web_calendar_writes_it() {
        let monday = date(2027, 2, 1);
        let zone = copenhagen();
        let mut custom = Custom::new(monday);
        assert_eq!(custom.rule(monday, false, &zone), "FREQ=WEEKLY", "one day, the start's, is not written");
        custom.interval = 2;
        custom.days = vec![Weekday::Wednesday, Weekday::Monday];
        assert_eq!(custom.rule(monday, false, &zone), "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE");
        assert_eq!(custom.words(monday), "Every 2 weeks on Monday and Wednesday");
        custom.days = vec![Weekday::Friday];
        assert_eq!(custom.rule(monday, false, &zone), "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR", "the start's day is always one");

        // Monday to Friday is said as Repeat names it, with its end, not as five days listed.
        let working = Custom { days: vec![Weekday::Friday, Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday], ends: Ends::After(5), ..Custom::new(monday) };
        assert_eq!(working.words(monday), "Every weekday, 5 times");
        assert_eq!(Custom { ends: Ends::Never, ..working.clone() }.words(monday), "Every weekday");
        assert_eq!(Custom { interval: 2, ..working.clone() }.words(monday), "Every 2 weeks on Monday, Tuesday, Wednesday, Thursday and Friday, 5 times", "every other week is not Every Weekday");
        assert_eq!(Custom { days: vec![Weekday::Monday, Weekday::Wednesday], ..working }.words(monday), "Every week on Monday and Wednesday, 5 times");

        let tuesday = date(2027, 2, 9); // The second Tuesday.
        let monthly = Custom { frequency: Frequency::Monthly, monthly: MonthlyOn::Weekday, ends: Ends::After(10), ..Custom::new(tuesday) };
        assert_eq!(monthly.rule(tuesday, false, &zone), "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2;COUNT=10");
        assert_eq!(monthly.words(tuesday), "Every month on the second Tuesday, 10 times");
        let last = date(2027, 2, 26); // The last Friday.
        let monthly = Custom { frequency: Frequency::Monthly, monthly: MonthlyOn::LastWeekday, ends: Ends::On(date(2027, 3, 31)), ..Custom::new(last) };
        assert_eq!(monthly.rule(last, false, &zone), "FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1;UNTIL=20270331T215959Z", "the day's end in Copenhagen, in UTC");
        assert_eq!(monthly.rule(last, true, &zone), "FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1;UNTIL=20270331", "an all-day event's a date");
        assert_eq!(monthly.words(last), "Every month on the last Friday, until 31 March 2027");

        let daily = Custom { frequency: Frequency::Daily, interval: 3, ..Custom::new(monday) };
        assert_eq!((daily.rule(monday, false, &zone), daily.words(monday)), ("FREQ=DAILY;INTERVAL=3".to_owned(), "Every 3 days".to_owned()));
        let yearly = Custom { frequency: Frequency::Yearly, ends: Ends::After(COUNT_MAX + 10), ..Custom::new(monday) };
        assert_eq!(yearly.rule(monday, false, &zone), "FREQ=YEARLY;COUNT=49", "Proton's most");
        assert_eq!(Custom { ends: Ends::On(date(2040, 1, 1)), ..Custom::new(monday) }.rule(monday, true, &zone), "FREQ=WEEKLY;UNTIL=20371231");
    }

    #[test]
    fn a_rule_is_read_back_and_one_beyond_the_form_is_not() {
        let zone = copenhagen();
        let monday = date(2027, 2, 1);
        for (rule, start) in [
            ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE", monday),
            ("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2;COUNT=10", date(2027, 2, 9)),
            ("FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1;UNTIL=20270331T215959Z", date(2027, 2, 26)),
            ("FREQ=DAILY;INTERVAL=3", monday),
            ("FREQ=YEARLY;UNTIL=20300201", monday),
        ] {
            let read = Custom::from_rule(rule, start, &zone).unwrap_or_else(|| panic!("{rule} read"));
            let all_day = !rule.contains("T21");
            assert_eq!(read.rule(start, all_day, &zone), rule, "{rule} written back as it was");
        }
        let read = Custom::from_rule("FREQ=MONTHLY;BYDAY=2TU", date(2027, 2, 9), &zone).expect("read");
        assert_eq!(read.monthly, MonthlyOn::Weekday, "a day with its place");
        assert_eq!(Custom::from_rule("FREQ=WEEKLY;BYDAY=WE", monday, &zone).expect("read").days, [Weekday::Monday, Weekday::Wednesday], "the start's day added");
        for beyond in ["FREQ=MONTHLY;BYMONTHDAY=1,15", "FREQ=HOURLY", "FREQ=DAILY;BYDAY=MO", "FREQ=WEEKLY;COUNT=60", "FREQ=MONTHLY;BYDAY=WE;BYSETPOS=2"] {
            assert_eq!(Custom::from_rule(beyond, date(2027, 2, 9), &zone), None, "{beyond}");
        }
    }

    #[test]
    fn a_start_moved_takes_the_rule_with_it() {
        let monday = date(2027, 2, 1);
        let weekly = Custom::new(monday);
        assert_eq!(weekly.moved(monday, date(2027, 2, 3)).days, [Weekday::Wednesday], "one day moves with the start");
        let two = Custom { days: vec![Weekday::Monday, Weekday::Thursday], ..Custom::new(monday) };
        assert_eq!(two.moved(monday, date(2027, 2, 4)).days, [Weekday::Monday, Weekday::Thursday], "a day chosen already stays");
        assert_eq!(two.moved(monday, date(2027, 2, 2)).days, [Weekday::Tuesday, Weekday::Thursday]);
        let last = Custom { frequency: Frequency::Monthly, monthly: MonthlyOn::LastWeekday, ..Custom::new(date(2027, 2, 26)) };
        assert_eq!(last.moved(date(2027, 2, 26), date(2027, 2, 19)).monthly, MonthlyOn::Weekday, "no longer the last");
        let fifth = Custom { frequency: Frequency::Monthly, monthly: MonthlyOn::Weekday, ..Custom::new(date(2027, 3, 1)) };
        assert_eq!(fifth.moved(date(2027, 3, 1), date(2027, 3, 29)).monthly, MonthlyOn::LastWeekday, "the fifth is the last");
        let ending = Custom { ends: Ends::On(date(2027, 2, 10)), ..Custom::new(monday) };
        assert_eq!(ending.moved(monday, date(2027, 3, 1)).ends, Ends::On(date(2027, 3, 1)));
    }

    #[test]
    fn every_rule_written_is_one_proton_keeps() {
        let zone = copenhagen();
        let start = date(2027, 2, 26);
        for frequency in Frequency::ALL {
            for monthly in [MonthlyOn::Date, MonthlyOn::Weekday, MonthlyOn::LastWeekday] {
                for ends in [Ends::Never, Ends::After(5), Ends::On(date(2027, 12, 1))] {
                    let custom = Custom { frequency, interval: frequency.interval_max() + 5, days: vec![Weekday::Monday, Weekday::Friday], monthly, ends };
                    let rule = custom.rule(start, false, &zone);
                    let ics = format!(
                        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:r\r\nDTSTAMP:20260101T000000Z\r\n\
                         DTSTART:20270226T090000Z\r\nRRULE:{rule}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
                    );
                    let read = mail_ical::VCalendar::from_bytes(ics.as_bytes()).expect("a calendar").cal.events.remove(0).rrule.expect("a rule").value;
                    let until = rule.split(';').find_map(|part| part.strip_prefix("UNTIL="));
                    assert!(crate::rules::supported(&read, until), "{rule}");
                }
            }
        }
    }

    #[test]
    fn every_custom_choice_survives_a_rule_round_trip() {
        let zone = copenhagen();
        let monday = date(2027, 2, 1);
        let tuesday = date(2027, 2, 9);
        let last_friday = date(2027, 2, 26);
        let leap = date(2024, 2, 29);
        let thirty_first = date(2024, 1, 31);
        let cases = [
            (
                Custom { frequency: Frequency::Daily, interval: 3, ends: Ends::After(5), ..Custom::new(monday) },
                monday,
                false,
                "FREQ=DAILY;INTERVAL=3;COUNT=5",
            ),
            (
                Custom {
                    frequency: Frequency::Weekly,
                    interval: 2,
                    days: vec![Weekday::Monday, Weekday::Wednesday, Weekday::Friday],
                    ..Custom::new(monday)
                },
                monday,
                false,
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR",
            ),
            (
                Custom { frequency: Frequency::Monthly, interval: 2, monthly: MonthlyOn::Date, ..Custom::new(thirty_first) },
                thirty_first,
                true,
                "FREQ=MONTHLY;INTERVAL=2",
            ),
            (
                Custom { frequency: Frequency::Monthly, monthly: MonthlyOn::Weekday, ends: Ends::After(10), ..Custom::new(tuesday) },
                tuesday,
                false,
                "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2;COUNT=10",
            ),
            (
                Custom {
                    frequency: Frequency::Monthly,
                    monthly: MonthlyOn::LastWeekday,
                    ends: Ends::On(date(2027, 3, 31)),
                    ..Custom::new(last_friday)
                },
                last_friday,
                true,
                "FREQ=MONTHLY;BYDAY=FR;BYSETPOS=-1;UNTIL=20270331",
            ),
            (
                Custom { frequency: Frequency::Yearly, ends: Ends::After(3), ..Custom::new(leap) },
                leap,
                true,
                "FREQ=YEARLY;COUNT=3",
            ),
            (
                Custom { frequency: Frequency::Daily, ends: Ends::On(date(2027, 2, 10)), ..Custom::new(monday) },
                monday,
                false,
                "FREQ=DAILY;UNTIL=20270210T225959Z",
            ),
        ];
        for (custom, start, all_day, expected) in cases {
            let rule = custom.rule(start, all_day, &zone);
            assert_eq!(rule, expected);
            let read = Custom::from_rule(&rule, start, &zone).unwrap_or_else(|| panic!("{rule} read"));
            assert_eq!(read, custom, "{rule} read to the same choice");
            assert_eq!(read.rule(start, all_day, &zone), rule, "{rule} stable");
        }

        let explicit_date = Custom::from_rule("FREQ=MONTHLY;BYMONTHDAY=31", thirty_first, &zone).expect("the start's date");
        assert_eq!(explicit_date.monthly, MonthlyOn::Date);
        assert_eq!(explicit_date.rule(thirty_first, true, &zone), "FREQ=MONTHLY");
        let explicit_leap = Custom::from_rule("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29", leap, &zone).expect("the leap day");
        assert_eq!(explicit_leap.frequency, Frequency::Yearly);
        assert_eq!(explicit_leap.rule(leap, true, &zone), "FREQ=YEARLY");
    }

    #[test]
    fn web_fixture_rules_read_back_to_the_same_custom_choice() {
        let zone = TimeZone::UTC;
        // Exact RRULE values from WebClients packages/calendar/tests/vcal.spec.ts:76, 106, 143, 150, 166 and 173.
        // RRULE part order is insignificant; these are Cera's canonical orders.
        for (rule, start, all_day, canonical) in [
            ("FREQ=DAILY;COUNT=10;INTERVAL=3", date(2019, 7, 19), false, "FREQ=DAILY;INTERVAL=3;COUNT=10"),
            (
                "FREQ=WEEKLY;COUNT=10;INTERVAL=3;BYDAY=WE,TH",
                date(2019, 7, 19),
                false,
                "FREQ=WEEKLY;INTERVAL=3;BYDAY=WE,TH,FR;COUNT=10",
            ),
            (
                "FREQ=MONTHLY;COUNT=4;BYSETPOS=2;BYDAY=TU",
                date(2019, 7, 9),
                false,
                "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2;COUNT=4",
            ),
            (
                "FREQ=MONTHLY;BYSETPOS=-1;BYDAY=MO;UNTIL=20200130",
                date(2020, 1, 27),
                true,
                "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=-1;UNTIL=20200130",
            ),
            (
                "FREQ=YEARLY;COUNT=4;BYMONTH=7;BYMONTHDAY=25",
                date(2019, 7, 25),
                false,
                "FREQ=YEARLY;COUNT=4",
            ),
            (
                "FREQ=YEARLY;INTERVAL=2;UNTIL=20200130",
                date(2019, 7, 19),
                true,
                "FREQ=YEARLY;INTERVAL=2;UNTIL=20200130",
            ),
        ] {
            let custom = Custom::from_rule(rule, start, &zone).unwrap_or_else(|| panic!("{rule} read"));
            let written = custom.rule(start, all_day, &zone);
            assert_eq!(written, canonical);
            let reread = Custom::from_rule(&written, start, &zone).expect("the canonical rule");
            assert_eq!(reread, custom, "{rule}");
        }
    }

    #[test]
    fn short_months_and_leap_days_keep_their_calendar_meaning() {
        let zone = TimeZone::UTC;
        let thirty_first = date(2024, 1, 31);
        let monthly = Custom { frequency: Frequency::Monthly, ends: Ends::After(4), ..Custom::new(thirty_first) };
        assert_eq!(monthly.rule(thirty_first, true, &zone), "FREQ=MONTHLY;COUNT=4");
        assert_eq!(
            all_day_occurrences(&monthly, thirty_first),
            [date(2024, 1, 31), date(2024, 3, 31), date(2024, 5, 31), date(2024, 7, 31)],
            "February and April have no 31st"
        );

        let leap = date(2024, 2, 29);
        let yearly = Custom { frequency: Frequency::Yearly, ends: Ends::After(3), ..Custom::new(leap) };
        assert_eq!(yearly.rule(leap, true, &zone), "FREQ=YEARLY;COUNT=3");
        assert_eq!(
            all_day_occurrences(&yearly, leap),
            [date(2024, 2, 29), date(2028, 2, 29), date(2032, 2, 29)],
            "only leap years have a 29th of February"
        );
    }

    #[test]
    fn rules_outside_custom_are_not_mangled() {
        let zone = copenhagen();
        let tuesday = date(2027, 2, 9);
        // The first group is from WebClients packages/calendar/tests/rrule/rrule.spec.js:355 to 358 and 383 to 390.
        // The others combine supported and unsupported parts, which must not be silently dropped either.
        let mut accepted = Vec::new();
        for (rule, start) in [
            ("FREQ=DAILY;BYHOUR=9,11;BYMINUTE=30", tuesday),
            ("FREQ=WEEKLY;BYMONTH=1,2,3;BYHOUR=9", tuesday),
            ("FREQ=MONTHLY;BYMONTHDAY=8,9,10,-1", tuesday),
            ("FREQ=YEARLY;BYWEEKNO=50;BYMONTH=12", tuesday),
            ("FREQ=MONTHLY;BYDAY=1SU,2MO", date(2027, 2, 7)),
            ("FREQ=MONTHLY;BYDAY=-2WE", date(2027, 2, 10)),
            ("FREQ=MONTHLY;BYDAY=5TH", date(2027, 4, 29)),
            ("FREQ=MONTHLY;BYDAY=FR", date(2027, 2, 26)),
            ("FREQ=MONTHLY;BYDAY=FR;BYSETPOS=5", date(2027, 4, 30)),
            ("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=-2", tuesday),
            ("FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=10,13,14", tuesday),
            ("FREQ=MONTHLY;INTERVAL=1;BYSETPOS=1;BYDAY=SU,MO,TU,WE,TH,FR,SA", date(2027, 2, 7)),
            ("FREQ=DAILY;BYSETPOS=1", tuesday),
            ("FREQ=WEEKLY;BYSETPOS=1", date(2027, 2, 1)),
            ("FREQ=WEEKLY;BYDAY=MO;BYSETPOS=1", date(2027, 2, 1)),
            ("FREQ=WEEKLY;BYMONTHDAY=1", date(2027, 2, 1)),
            ("FREQ=WEEKLY;BYMONTH=2", date(2027, 2, 1)),
            ("FREQ=DAILY;BYMONTH=2", tuesday),
            ("FREQ=DAILY;BYMONTHDAY=9", tuesday),
            ("FREQ=YEARLY;BYMONTHDAY=29", date(2024, 2, 29)),
            ("FREQ=MONTHLY;BYMONTH=2;BYDAY=TU;BYSETPOS=2", tuesday),
            ("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2;BYMONTHDAY=9", tuesday),
            ("FREQ=MONTHLY;BYDAY=2TU;BYSETPOS=3", tuesday),
        ] {
            if Custom::from_rule(rule, start, &zone).is_some() {
                accepted.push(rule);
            }
        }
        assert!(accepted.is_empty(), "rules outside Custom were read: {accepted:?}");
    }

    #[test]
    fn week_start_is_accepted_without_inventing_a_custom_choice() {
        let zone = copenhagen();
        let monday = date(2027, 2, 1);
        let plain = Custom::from_rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE", monday, &zone).expect("the weekly rule");
        for week_start in ["MO", "SU"] {
            let rule = format!("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST={week_start}");
            let read = Custom::from_rule(&rule, monday, &zone).expect("WKST is accepted");
            assert_eq!(read, plain, "{week_start} does not change the Custom choice");
            assert_eq!(read.rule(monday, false, &zone), "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE");
        }
    }

    fn titles(start: Date) -> Vec<String> {
        Preset::offered(start).into_iter().map(|preset| preset.title(start)).collect()
    }

    /// Repeat's choices name the case, as the web calendar's menu does, and follow the start (WebClients,
    /// `FrequencyInput.tsx`): a weekday rule only for a weekday, "the last" only for a last such day, never "the fifth".
    #[test]
    fn repeat_offers_the_web_calendars_named_choices_for_the_start() {
        // The last Wednesday of 2026 (30 December) is also the fifth: the fifth is not offered, the last is.
        assert_eq!(
            titles(date(2026, 12, 30)),
            [
                "Every Day",
                "Every Weekday (Monday to Friday)",
                "Every Week on Wednesday",
                "Every Month on Day 30",
                "Every Month on the Last Wednesday",
                "Every Year"
            ]
        );
        // The second Tuesday (9 February 2027): its place, not the last.
        assert_eq!(
            titles(date(2027, 2, 9)),
            ["Every Day", "Every Weekday (Monday to Friday)", "Every Week on Tuesday", "Every Month on Day 9", "Every Month on the Second Tuesday", "Every Year"]
        );
        // The fourth and last Friday (26 February 2027): both.
        assert!(titles(date(2027, 2, 26)).ends_with(&["Every Month on the Fourth Friday".to_owned(), "Every Month on the Last Friday".to_owned(), "Every Year".to_owned()]));
        // A Saturday has no weekday rule.
        let saturday = titles(date(2027, 2, 6));
        assert!(!saturday.iter().any(|title| title.contains("Weekday")), "{saturday:?}");
        assert_eq!(saturday[1], "Every Week on Saturday");
    }

    /// Every Weekday follows the week's start, as Proton's does: its first five days (decided by the orchestrator,
    /// 2026-12-30). A week from Sunday offers it for Sunday to Thursday, names them, writes them and reads them back; a
    /// Friday there has none.
    #[test]
    fn every_weekday_follows_the_weeks_start() {
        let zone = copenhagen();
        assert_eq!(working_days(Weekday::Monday), [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday]);
        assert_eq!(working_days(Weekday::Sunday), [Weekday::Sunday, Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday]);
        assert_eq!(working_days(Weekday::Saturday)[4], Weekday::Wednesday);
        let sunday = date(2027, 1, 3);
        let offered = Preset::offered_in(sunday, Weekday::Sunday);
        assert!(offered.contains(&Preset::Weekdays), "a Sunday is a weekday of a week from Sunday");
        assert_eq!(Preset::Weekdays.title_in(sunday, Weekday::Sunday), "Every Weekday (Sunday to Thursday)");
        assert!(!Preset::offered(sunday).contains(&Preset::Weekdays), "and not of a week from Monday");
        let friday = date(2027, 1, 8);
        assert!(!Preset::offered_in(friday, Weekday::Sunday).contains(&Preset::Weekdays), "a Friday is not, from Sunday");
        let custom = Preset::Weekdays.custom_in(sunday, Weekday::Sunday);
        let rule = custom.rule(sunday, false, &zone);
        assert_eq!(rule, "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,SU");
        let read = Custom::from_rule(&rule, sunday, &zone).expect("read back");
        assert_eq!(Preset::of_in(&read, sunday, Weekday::Sunday), Some(Preset::Weekdays));
        assert_eq!(Preset::of(&read, sunday), None, "from Monday it is Custom");
        assert_eq!(read.words_in(sunday, Weekday::Sunday), "Every weekday");
        assert_eq!(read.words(sunday), "Every week on Monday, Tuesday, Wednesday, Thursday and Sunday");
    }

    /// Each choice writes the rule the web calendar writes for it and is read back as itself; a rule with an
    /// interval, an end or other days is Custom.
    #[test]
    fn a_choice_writes_the_web_calendars_rule_and_is_read_back() {
        let zone = copenhagen();
        for start in [date(2026, 12, 30), date(2027, 2, 9), date(2027, 2, 26), date(2027, 2, 6)] {
            for preset in Preset::offered(start) {
                let custom = preset.custom(start);
                let rule = custom.rule(start, false, &zone);
                let read = Custom::from_rule(&rule, start, &zone).expect("a rule the form reads");
                assert_eq!(Preset::of(&read, start), Some(preset), "{rule} on {start}");
            }
        }
        let wednesday = date(2026, 12, 30);
        let rule = |preset: Preset| preset.custom(wednesday).rule(wednesday, false, &zone);
        assert_eq!(rule(Preset::Daily), "FREQ=DAILY");
        assert_eq!(rule(Preset::Weekdays), "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
        assert_eq!(rule(Preset::Weekly), "FREQ=WEEKLY");
        assert_eq!(rule(Preset::Monthly(MonthlyOn::Date)), "FREQ=MONTHLY");
        assert_eq!(rule(Preset::Monthly(MonthlyOn::LastWeekday)), "FREQ=MONTHLY;BYDAY=WE;BYSETPOS=-1");
        assert_eq!(rule(Preset::Yearly), "FREQ=YEARLY");

        let of = |rule: &str, start: Date| Custom::from_rule(rule, start, &zone).and_then(|custom| Preset::of(&custom, start));
        assert_eq!(of("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;WKST=MO", wednesday), Some(Preset::Weekdays));
        assert_eq!(of("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", date(2027, 2, 6)), None, "a Saturday start makes it six days");
        assert_eq!(of("FREQ=WEEKLY;INTERVAL=2", wednesday), None);
        assert_eq!(of("FREQ=WEEKLY;COUNT=4", wednesday), None);
        assert_eq!(of("FREQ=WEEKLY;BYDAY=MO,WE", wednesday), None);
        assert_eq!(of("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2", date(2027, 2, 9)), Some(Preset::Monthly(MonthlyOn::Weekday)));
    }

    /// A start moved to a day the choice does not fit makes the rule Custom, as the web calendar's does
    /// (`getFrequencyModelChange`): the weekday rule moved to a Saturday has six days.
    #[test]
    fn a_choice_moved_with_its_start_keeps_the_rule_it_was() {
        let (wednesday, saturday) = (date(2026, 12, 30), date(2027, 1, 2));
        let moved = Preset::Weekdays.custom(wednesday).moved(wednesday, saturday);
        assert_eq!(Preset::of(&moved, saturday), None);
        assert!(moved.days.contains(&Weekday::Saturday) && moved.days.contains(&Weekday::Monday));
        let weekly = Preset::Weekly.custom(wednesday).moved(wednesday, saturday);
        assert_eq!(Preset::of(&weekly, saturday), Some(Preset::Weekly), "its title now names Saturday");
    }
}
