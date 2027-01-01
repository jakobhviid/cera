//! Events as a calendar store that speaks no iCalendar holds them (EventKit on the Mac; docs/design/system-calendars.md,
//! "On the Mac"): each event as fields, a repeating one as its rules, and its changed occurrences each by the moment
//! the rule gave it. The platform reads and writes these records; every choice of how an event is said in them, and
//! back in iCalendar, is made here, so both directions of the Mac's system calendars (`calendar::mirror`,
//! `calendar::from_system`) are the core's:
//!
//! - **Out** ([`written_of`]): the mirror's VEVENTs, one per Proton event, grouped by UID into what the store writes
//!   at once: a series with its rule, its deleted occurrences ([`Written::exceptions`]) and its changed occurrences, or
//!   one event alone (a changed occurrence whose series is not there is written as an event of its own).
//! - **In** ([`texts_of`]): the store's events read over [`window`], back into iCalendar text for
//!   `sync_calendar_from_system`, as Evolution Data Server would give them. A store such as EventKit keeps no trace of
//!   a deleted occurrence; it only no longer lists it. So an occurrence the rule gives inside the window that the store
//!   neither lists nor holds changed is written as an `EXDATE`.
//!
//! Times: a timed event is an instant with its zone (IANA, as Proton names it) or none for a floating time, read in
//! the computer's own zone; an all-day event is its days, said to the store as the computer's midnight of its first
//! day and the last second of its last (EventKit's own form).

use std::collections::{BTreeMap, BTreeSet};

use cera_calendar::recurrence::{Moment, Recurrence, When};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, Zoned};
use mail_ical as ical;

use super::edit::folded;

/// An event's or occurrence's own fields, as the store holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub title: String,
    pub location: String,
    pub notes: String,
    /// Seconds since 1970. An all-day event's are the computer's midnight of its first day and the last second of its
    /// last day.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// The zone a timed event's times are kept in, as IANA names it; none for a floating time or an all-day event.
    pub zone: Option<String>,
    /// Shown as free time (`TRANSP:TRANSPARENT`).
    pub free: bool,
    /// Reminders, as seconds from the start (before it is negative).
    pub alarms: Vec<i64>,
}

/// How often a rule repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// A day of the week in a rule: `weekday` 1 for Sunday to 7 for Saturday (EventKit's numbering), `week` the week of
/// the month or year it is in (negative from the end), 0 for every week.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekDay {
    pub weekday: u8,
    pub week: i32,
}

/// A repeating rule, in the terms EventKit's `EKRecurrenceRule` has, which are RFC 5545's less the hours, minutes and
/// seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub frequency: Frequency,
    pub interval: u32,
    pub count: Option<u32>,
    /// The last moment an occurrence may start, seconds since 1970.
    pub until: Option<i64>,
    pub days_of_week: Vec<WeekDay>,
    pub days_of_month: Vec<i32>,
    pub months: Vec<i32>,
    pub weeks_of_year: Vec<i32>,
    pub days_of_year: Vec<i32>,
    pub set_positions: Vec<i32>,
    /// The week's first day (1 Sunday to 7 Saturday), 0 where the rule does not say.
    pub first_weekday: u8,
}

/// A changed occurrence: the moment the rule gave it (seconds since 1970; an all-day one's the computer's midnight of
/// its day), and its fields now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub original: i64,
    pub fields: Fields,
}

/// What the store writes for one series or one event, at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub fields: Fields,
    pub rule: Option<Rule>,
    /// The occurrences the rule gives that are not there, by the moment it gives them.
    pub exceptions: Vec<i64>,
    pub changed: Vec<Occurrence>,
}

/// One group of the mirror's events: what is written, and which Proton events it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub uid: String,
    pub written: Written,
    /// Each Proton event's ID, and the moment of the occurrence it is where it is a changed occurrence of the series.
    pub parts: Vec<(String, Option<i64>)>,
}

/// An event the mirror could not say in the store's terms, and why (logged, and left out of the copy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unwritten {
    pub id: String,
    pub why: String,
}

/// One event as the store read it: a series with what it lists of its occurrences inside the window, or an event
/// alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    /// The store's ID of it (EventKit's `calendarItemIdentifier`).
    pub id: String,
    /// The event's UID (EventKit's `calendarItemExternalIdentifier`), one for a series and its changed occurrences.
    pub uid: String,
    /// The series' own fields (its first start), or the event's.
    pub fields: Fields,
    pub rules: Vec<Rule>,
    /// The occurrences the store listed inside the window, by the moment the rule gave each.
    pub listed: BTreeSet<i64>,
    pub changed: Vec<Occurrence>,
}

/// The first moment the reading of a store covers: 1 January 2000. It never moves, so what is read from the past is
/// the same on every run; an event wholly before it is not read.
pub const WINDOW_FROM: i64 = 946_684_800;

/// How far ahead the reading of a store covers: ten years from now. It only grows, so an occurrence deleted beyond it
/// reaches Proton once it comes within ten years.
pub const YEARS_AHEAD: i64 = 10;

/// The longest span a store is asked about at once (EventKit shortens a longer one to four years).
pub const SPAN: i64 = 3 * 365 * 86_400;

/// The window a store's calendar is read over, at `now`, in spans of at most [`SPAN`].
pub fn window(now: i64) -> Vec<(i64, i64)> {
    let to = now + YEARS_AHEAD * 366 * 86_400;
    let mut spans = Vec::new();
    let mut from = WINDOW_FROM;
    while from < to {
        let end = (from + SPAN).min(to);
        spans.push((from, end));
        from = end;
    }
    spans
}

fn zone_of(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap_or(TimeZone::UTC)
}

fn stamp(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The computer's midnight of `day`.
fn midnight(day: Date, local: &TimeZone) -> i64 {
    day.to_zoned(local.clone()).map_or(0, |zoned| zoned.timestamp().as_second())
}

/// The day of an all-day moment, read in the computer's zone.
fn day_of(seconds: i64, local: &TimeZone) -> Date {
    stamp(seconds).to_zoned(local.clone()).date()
}

// ---------------------------------------------------------------------------------------------------------------
// Out: the mirror's VEVENTs as records.

/// A value of a date or date-time property, read: `params` as written before the colon.
fn moment_of_value(params: &[String], value: &str, local: &TimeZone) -> Option<Moment> {
    let value = value.trim();
    let is_date = params.iter().any(|param| param.eq_ignore_ascii_case("VALUE=DATE")) || value.len() == 8;
    if is_date {
        let date = parse_date(value)?;
        return Some(Moment::Day(date));
    }
    let (civil, utc) = match value.strip_suffix('Z') {
        Some(rest) => (parse_datetime(rest)?, true),
        None => (parse_datetime(value)?, false),
    };
    let zone = if utc {
        TimeZone::UTC
    } else {
        match params.iter().find_map(|param| param.strip_prefix("TZID=").or_else(|| param.strip_prefix("tzid="))) {
            Some(name) => TimeZone::get(cera_calendar::zones::proton_zone(name.trim_matches('"'))).ok()?,
            None => local.clone(),
        }
    };
    Some(Moment::At(civil.to_zoned(zone).ok()?.timestamp()))
}

fn parse_date(value: &str) -> Option<Date> {
    let digits = value.get(..8)?;
    let year: i16 = digits.get(0..4)?.parse().ok()?;
    let month: i8 = digits.get(4..6)?.parse().ok()?;
    let day: i8 = digits.get(6..8)?.parse().ok()?;
    Date::new(year, month, day).ok()
}

fn parse_datetime(value: &str) -> Option<DateTime> {
    let (date, time) = value.split_once(['T', 't'])?;
    let date = parse_date(date)?;
    let hour: i8 = time.get(0..2)?.parse().ok()?;
    let minute: i8 = time.get(2..4)?.parse().ok()?;
    let second: i8 = time.get(4..6)?.parse().ok()?;
    Some(date.at(hour, minute, second.min(59), 0))
}

/// One property line unfolded: its name (upper case), parameters and value.
fn property(line: &str) -> Option<(String, Vec<String>, String)> {
    let (head, value) = split_value(line)?;
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    Some((name, parts.map(str::to_owned).collect(), value.to_owned()))
}

/// A content line's head and value, split at the first colon outside quotes.
fn split_value(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (at, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some((&line[..at], &line[at + 1..])),
            _ => {}
        }
    }
    None
}

fn unfolded(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if (raw.starts_with(' ') || raw.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&raw[1..]);
            }
        } else if !raw.is_empty() {
            lines.push(raw.to_owned());
        }
    }
    lines
}

fn unescaped(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// One VEVENT of the mirror's, read: its UID, the occurrence it changes, its fields, and its rule and exceptions.
struct OutEvent {
    uid: String,
    recurrence: Option<Moment>,
    fields: Fields,
    rule: Option<Result<Rule, String>>,
    exceptions: Vec<Moment>,
}

fn out_event(text: &str, local: &TimeZone) -> Result<OutEvent, String> {
    let lines = unfolded(text);
    let mut body: Vec<String> = Vec::new();
    let (mut uid, mut title, mut location, mut notes, mut free) = (String::new(), String::new(), String::new(), String::new(), false);
    let mut rule = None;
    let mut exceptions = Vec::new();
    let mut recurrence_line = None;
    let mut depth = 0usize;
    for line in &lines {
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("BEGIN:") && upper != "BEGIN:VEVENT" {
            depth += 1;
        }
        if depth > 0 {
            if upper.starts_with("END:") {
                depth -= 1;
            }
            continue;
        }
        let Some((name, params, value)) = property(line) else { continue };
        match name.as_str() {
            "UID" => uid = value.trim().to_owned(),
            "SUMMARY" => title = unescaped(&value),
            "LOCATION" => location = unescaped(&value),
            "DESCRIPTION" => notes = unescaped(&value),
            "TRANSP" => free = value.trim().eq_ignore_ascii_case("TRANSPARENT"),
            "RRULE" => rule = Some(rule_of(&value, local)),
            "EXDATE" => {
                for each in value.split(',') {
                    exceptions.extend(moment_of_value(&params, each, local));
                }
                continue;
            }
            "RECURRENCE-ID" => recurrence_line = Some((params.clone(), value.clone())),
            _ => {}
        }
        // The start and end are read by the calendar's own reader, without the rule and its exceptions.
        if !matches!(name.as_str(), "RRULE" | "EXDATE" | "RDATE" | "RECURRENCE-ID") {
            body.push(line.clone());
        }
    }
    let recurrence = match recurrence_line {
        Some((params, value)) => Some(moment_of_value(&params, &value, local).ok_or("its occurrence cannot be read")?),
        None => None,
    };
    let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cera//EN\r\n{}\r\nEND:VCALENDAR\r\n", body.join("\r\n"));
    let event = ical::VCalendar::from_str(&text).ok().and_then(|parsed| parsed.cal.events.into_iter().next()).ok_or("it cannot be read")?;
    let zone = event.dtstart.as_ref().and_then(|start| time_zone_name(&start.value));
    let first = Recurrence::new(&event, local).map_err(|error| error.to_string())?.first(1).map_err(|error| error.to_string())?;
    let when = first.into_iter().next().ok_or("it has no time")?.when;
    let (start, end, all_day) = match when {
        When::AllDay { first, last } => (midnight(first, local), midnight(last, local) + 86_399, true),
        When::Timed { start, end } => (start.timestamp().as_second(), end.timestamp().as_second(), false),
    };
    let fields = Fields { title, location, notes, start, end, all_day, zone: if all_day { None } else { zone }, free, alarms: Vec::new() };
    Ok(OutEvent { uid, recurrence, fields, rule, exceptions })
}

/// The IANA name of a date-time's zone, none when it is floating.
fn time_zone_name(value: &ical::DateOrDt) -> Option<String> {
    match value {
        ical::DateOrDt::DateTime(ical::DateTime { form: ical::AnyForm::Local, .. }) | ical::DateOrDt::Date(_) => None,
        _ => Zoned::try_from(value.clone()).ok()?.time_zone().iana_name().map(str::to_owned),
    }
}

fn moment_seconds(moment: Moment, local: &TimeZone) -> i64 {
    match moment {
        Moment::Day(day) => midnight(day, local),
        Moment::At(at) => at.as_second(),
    }
}

/// A rule's text (`FREQ=WEEKLY;BYDAY=MO`) in the store's terms, or why it cannot be said there.
fn rule_of(value: &str, local: &TimeZone) -> Result<Rule, String> {
    let mut rule = Rule {
        frequency: Frequency::Daily,
        interval: 1,
        count: None,
        until: None,
        days_of_week: Vec::new(),
        days_of_month: Vec::new(),
        months: Vec::new(),
        weeks_of_year: Vec::new(),
        days_of_year: Vec::new(),
        set_positions: Vec::new(),
        first_weekday: 0,
    };
    let numbers = |list: &str| -> Result<Vec<i32>, String> {
        list.split(',').map(|each| each.trim().parse::<i32>().map_err(|_| format!("the rule's {list} cannot be read"))).collect()
    };
    let mut frequency = None;
    for part in value.trim().split(';').filter(|part| !part.is_empty()) {
        let (key, list) = part.split_once('=').ok_or("the rule cannot be read")?;
        match key.to_ascii_uppercase().as_str() {
            "FREQ" => {
                frequency = Some(match list.to_ascii_uppercase().as_str() {
                    "DAILY" => Frequency::Daily,
                    "WEEKLY" => Frequency::Weekly,
                    "MONTHLY" => Frequency::Monthly,
                    "YEARLY" => Frequency::Yearly,
                    other => return Err(format!("a rule that repeats {} cannot be kept here", other.to_ascii_lowercase())),
                });
            }
            "INTERVAL" => rule.interval = list.parse().map_err(|_| "the rule's interval cannot be read")?,
            "COUNT" => rule.count = Some(list.parse().map_err(|_| "the rule's count cannot be read")?),
            "UNTIL" => {
                let moment = moment_of_value(&[], list, local).ok_or("the rule's end cannot be read")?;
                rule.until = Some(match moment {
                    // The whole last day.
                    Moment::Day(day) => midnight(day, local) + 86_399,
                    Moment::At(at) => at.as_second(),
                });
            }
            "BYDAY" => {
                for day in list.split(',') {
                    let day = day.trim();
                    let split = day.len().checked_sub(2).ok_or("the rule's days cannot be read")?;
                    let (week, name) = day.split_at(split);
                    let weekday = match name.to_ascii_uppercase().as_str() {
                        "SU" => 1,
                        "MO" => 2,
                        "TU" => 3,
                        "WE" => 4,
                        "TH" => 5,
                        "FR" => 6,
                        "SA" => 7,
                        _ => return Err("the rule's days cannot be read".to_owned()),
                    };
                    let week = if week.is_empty() { 0 } else { week.trim_start_matches('+').parse().map_err(|_| "the rule's days cannot be read")? };
                    rule.days_of_week.push(WeekDay { weekday, week });
                }
            }
            "BYMONTHDAY" => rule.days_of_month = numbers(list)?,
            "BYMONTH" => rule.months = numbers(list)?,
            "BYWEEKNO" => rule.weeks_of_year = numbers(list)?,
            "BYYEARDAY" => rule.days_of_year = numbers(list)?,
            "BYSETPOS" => rule.set_positions = numbers(list)?,
            "WKST" => {
                rule.first_weekday = match list.to_ascii_uppercase().as_str() {
                    "SU" => 1,
                    "MO" => 2,
                    "TU" => 3,
                    "WE" => 4,
                    "TH" => 5,
                    "FR" => 6,
                    "SA" => 7,
                    _ => 0,
                }
            }
            "BYHOUR" | "BYMINUTE" | "BYSECOND" => return Err("a rule by the hour or minute cannot be kept here".to_owned()),
            _ => {}
        }
    }
    rule.frequency = frequency.ok_or("the rule says not how often")?;
    Ok(rule)
}

/// A uid's events: its series (with the Proton event's ID), and its changed occurrences or lone events.
type Parts = (Option<(String, OutEvent)>, Vec<(String, OutEvent)>);

/// The mirror's VEVENTs (each Proton event's ID and text) as what the store writes: each series with its rule, its
/// exceptions and its changed occurrences; each event alone; a changed occurrence whose series is not among them as an
/// event of its own. What cannot be said in the store's terms is given back with why: a series whose rule cannot is
/// written as its first occurrence alone, and said.
pub fn written_of(events: &[(String, String)], local: &TimeZone) -> (Vec<Group>, Vec<Unwritten>) {
    let mut unwritten = Vec::new();
    let mut by_uid: BTreeMap<String, Parts> = BTreeMap::new();
    for (id, text) in events {
        match out_event(text, local) {
            Ok(event) => {
                let uid = if event.uid.is_empty() { id.clone() } else { event.uid.clone() };
                let entry = by_uid.entry(uid).or_default();
                if event.recurrence.is_some() {
                    entry.1.push((id.clone(), event));
                } else {
                    entry.0 = Some((id.clone(), event));
                }
            }
            Err(why) => unwritten.push(Unwritten { id: id.clone(), why: why.to_owned() }),
        }
    }
    let mut groups = Vec::new();
    for (uid, (series, occurrences)) in by_uid {
        match series {
            Some((id, series)) => {
                let rule = match series.rule {
                    None => None,
                    Some(Ok(rule)) => Some(rule),
                    Some(Err(why)) => {
                        unwritten.push(Unwritten { id: id.clone(), why: format!("{why}: only its first occurrence is shown") });
                        None
                    }
                };
                let repeats = rule.is_some();
                let mut parts = vec![(id, None)];
                let mut changed = Vec::new();
                for (part, occurrence) in occurrences {
                    let original = occurrence.recurrence.map(|moment| moment_seconds(moment, local)).unwrap_or_default();
                    if repeats {
                        parts.push((part, Some(original)));
                        changed.push(Occurrence { original, fields: occurrence.fields });
                    } else {
                        // No rule to hang it on: an event of its own.
                        groups.push(Group {
                            uid: uid.clone(),
                            written: Written { fields: occurrence.fields, rule: None, exceptions: Vec::new(), changed: Vec::new() },
                            parts: vec![(part, None)],
                        });
                    }
                }
                let exceptions = if repeats { series.exceptions.iter().map(|moment| moment_seconds(*moment, local)).collect() } else { Vec::new() };
                groups.push(Group { uid, written: Written { fields: series.fields, rule, exceptions, changed }, parts });
            }
            None => {
                for (part, occurrence) in occurrences {
                    groups.push(Group {
                        uid: uid.clone(),
                        written: Written { fields: occurrence.fields, rule: None, exceptions: Vec::new(), changed: Vec::new() },
                        parts: vec![(part, None)],
                    });
                }
            }
        }
    }
    (groups, unwritten)
}

// ---------------------------------------------------------------------------------------------------------------
// In: the store's events as iCalendar text.

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace('\n', "\\n")
}

/// A date or date-time property as written: an all-day moment as its day, a timed one in its zone's wall time with
/// its TZID, or floating in the computer's.
fn time_line(name: &str, seconds: i64, all_day: bool, zone: Option<&str>, local: &TimeZone) -> String {
    if all_day {
        return format!("{name};VALUE=DATE:{}", day_of(seconds, local).strftime("%Y%m%d"));
    }
    match zone {
        Some(zone) => format!("{name};TZID={zone}:{}", stamp(seconds).to_zoned(zone_of(zone)).strftime("%Y%m%dT%H%M%S")),
        None => format!("{name}:{}", stamp(seconds).to_zoned(local.clone()).strftime("%Y%m%dT%H%M%S")),
    }
}

fn weekday_name(weekday: u8) -> &'static str {
    match weekday {
        1 => "SU",
        2 => "MO",
        3 => "TU",
        4 => "WE",
        5 => "TH",
        6 => "FR",
        _ => "SA",
    }
}

/// A rule as an RRULE's value.
fn rrule(rule: &Rule, all_day: bool, local: &TimeZone) -> String {
    let joined = |list: &[i32]| list.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
    let mut parts = vec![format!(
        "FREQ={}",
        match rule.frequency {
            Frequency::Daily => "DAILY",
            Frequency::Weekly => "WEEKLY",
            Frequency::Monthly => "MONTHLY",
            Frequency::Yearly => "YEARLY",
        }
    )];
    if rule.interval > 1 {
        parts.push(format!("INTERVAL={}", rule.interval));
    }
    if let Some(count) = rule.count {
        parts.push(format!("COUNT={count}"));
    }
    if let Some(until) = rule.until {
        parts.push(if all_day {
            format!("UNTIL={}", day_of(until, local).strftime("%Y%m%d"))
        } else {
            format!("UNTIL={}", stamp(until).to_zoned(TimeZone::UTC).strftime("%Y%m%dT%H%M%SZ"))
        });
    }
    if !rule.days_of_week.is_empty() {
        let days: Vec<String> = rule
            .days_of_week
            .iter()
            .map(|day| if day.week == 0 { weekday_name(day.weekday).to_owned() } else { format!("{}{}", day.week, weekday_name(day.weekday)) })
            .collect();
        parts.push(format!("BYDAY={}", days.join(",")));
    }
    for (key, list) in [
        ("BYMONTHDAY", &rule.days_of_month),
        ("BYMONTH", &rule.months),
        ("BYWEEKNO", &rule.weeks_of_year),
        ("BYYEARDAY", &rule.days_of_year),
        ("BYSETPOS", &rule.set_positions),
    ] {
        if !list.is_empty() {
            parts.push(format!("{key}={}", joined(list)));
        }
    }
    if rule.first_weekday != 0 {
        parts.push(format!("WKST={}", weekday_name(rule.first_weekday)));
    }
    parts.join(";")
}

/// A reminder's offset as a TRIGGER's value (`-PT15M`).
fn trigger(offset: i64) -> String {
    let sign = if offset < 0 { "-" } else { "" };
    let mut left = offset.unsigned_abs();
    if left == 0 {
        return "PT0S".to_owned();
    }
    let mut out = format!("{sign}P");
    let days = left / 86_400;
    left %= 86_400;
    if days > 0 && days.is_multiple_of(7) && left == 0 {
        return format!("{sign}P{}W", days / 7);
    }
    if days > 0 {
        out.push_str(&format!("{days}D"));
    }
    if left > 0 {
        out.push('T');
        let (hours, minutes, seconds) = (left / 3600, left % 3600 / 60, left % 60);
        if hours > 0 {
            out.push_str(&format!("{hours}H"));
        }
        if minutes > 0 {
            out.push_str(&format!("{minutes}M"));
        }
        if seconds > 0 {
            out.push_str(&format!("{seconds}S"));
        }
    }
    out
}

/// One VEVENT's lines: `recurrence` the occurrence it changes, `series` the series it belongs to (for the zone its
/// RECURRENCE-ID is written in).
fn vevent(uid: &str, fields: &Fields, rule: Option<&Rule>, exceptions: &[i64], recurrence: Option<(i64, &Fields)>, local: &TimeZone) -> String {
    let mut lines = vec!["BEGIN:VEVENT".to_owned(), format!("UID:{uid}")];
    lines.push(time_line("DTSTART", fields.start, fields.all_day, fields.zone.as_deref(), local));
    if fields.all_day {
        // The day after the last, as iCalendar ends an all-day event.
        let last = day_of(fields.end.max(fields.start), local);
        let after = last.checked_add(Span::new().days(1)).unwrap_or(last);
        lines.push(format!("DTEND;VALUE=DATE:{}", after.strftime("%Y%m%d")));
    } else {
        lines.push(time_line("DTEND", fields.end.max(fields.start), false, fields.zone.as_deref(), local));
    }
    if let Some((original, series)) = recurrence {
        lines.push(time_line("RECURRENCE-ID", original, series.all_day, series.zone.as_deref(), local));
    }
    if !fields.title.is_empty() {
        lines.push(format!("SUMMARY:{}", escaped(&fields.title)));
    }
    if !fields.location.is_empty() {
        lines.push(format!("LOCATION:{}", escaped(&fields.location)));
    }
    if !fields.notes.is_empty() {
        lines.push(format!("DESCRIPTION:{}", escaped(&fields.notes)));
    }
    if fields.free {
        lines.push("TRANSP:TRANSPARENT".to_owned());
    }
    if let Some(rule) = rule {
        lines.push(format!("RRULE:{}", rrule(rule, fields.all_day, local)));
        for exception in exceptions {
            lines.push(time_line("EXDATE", *exception, fields.all_day, fields.zone.as_deref(), local));
        }
    }
    let mut out: String = lines.iter().map(|line| folded(line)).collect();
    for alarm in &fields.alarms {
        out.push_str("BEGIN:VALARM\r\n");
        out.push_str(&folded(&format!("TRIGGER:{}", trigger(*alarm))));
        out.push_str("ACTION:DISPLAY\r\n");
        out.push_str(&folded(&format!("DESCRIPTION:{}", escaped(if fields.title.is_empty() { "Reminder" } else { &fields.title }))));
        out.push_str("END:VALARM\r\n");
    }
    out.push_str("END:VEVENT\r\n");
    out
}

/// The moment the rule gives an occurrence at `seconds`, as the series says its occurrences.
fn moment_at(seconds: i64, all_day: bool, local: &TimeZone) -> Moment {
    if all_day { Moment::Day(day_of(seconds, local)) } else { Moment::At(stamp(seconds)) }
}

/// The occurrences of `read`'s rule inside the window (`from` to `to`) that the store neither lists nor holds changed:
/// those deleted there. An occurrence near either end of the window is never counted, so the edges' own rounding
/// makes none.
fn deleted(read: &Read, series_text: &str, from: i64, to: i64, local: &TimeZone) -> Result<Vec<i64>, String> {
    let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cera//EN\r\n{series_text}END:VCALENDAR\r\n");
    let event = ical::VCalendar::from_str(&text).ok().and_then(|parsed| parsed.cal.events.into_iter().next()).ok_or("its rule cannot be read")?;
    let recurrence = Recurrence::new(&event, local).map_err(|error| error.to_string())?;
    let (inner_from, inner_to) = (from + 86_400 * 2, to - 86_400 * 2);
    let zoned = |seconds: i64| stamp(seconds).to_zoned(TimeZone::UTC);
    let mut there: BTreeSet<Moment> = read.listed.iter().map(|at| moment_at(*at, read.fields.all_day, local)).collect();
    there.extend(read.changed.iter().map(|changed| moment_at(changed.original, read.fields.all_day, local)));
    let mut gone = Vec::new();
    for occurrence in recurrence.between(&zoned(inner_from), &zoned(inner_to)).map_err(|error| error.to_string())? {
        let seconds = moment_seconds(occurrence.moment, local);
        if seconds < inner_from || seconds > inner_to {
            continue;
        }
        if !there.contains(&occurrence.moment) {
            gone.push(seconds);
        }
    }
    Ok(gone)
}

/// The store's events, read over the window from `from` to `to`, as iCalendar texts: each series with its rule, its
/// occurrences deleted there as `EXDATE`s and its changed occurrences after it, each event alone. A series whose
/// deleted occurrences cannot be found is given with none, and said in `unread`, so it is never taken for one with
/// none deleted where the caller cares (the sync holds such a series back).
pub fn texts_of(reads: &[Read], from: i64, to: i64, local: &TimeZone) -> (Vec<String>, Vec<(String, String)>) {
    let mut texts = Vec::new();
    let mut unread = Vec::new();
    for read in reads {
        let rule = read.rules.first();
        let mut text = vevent(&read.uid, &read.fields, rule, &[], None, local);
        if rule.is_some() {
            match deleted(read, &text, from, to, local) {
                Ok(gone) if gone.is_empty() => {}
                Ok(gone) => text = vevent(&read.uid, &read.fields, rule, &gone, None, local),
                Err(why) => {
                    unread.push((read.uid.clone(), why));
                    continue;
                }
            }
            for changed in &read.changed {
                text.push_str(&vevent(&read.uid, &changed.fields, None, &[], Some((changed.original, &read.fields)), local));
            }
        }
        texts.push(text);
    }
    (texts, unread)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn berlin() -> TimeZone {
        TimeZone::get("Europe/Berlin").expect("a zone")
    }

    fn at(text: &str, zone: &TimeZone) -> i64 {
        parse_datetime(text).expect("a time").to_zoned(zone.clone()).expect("placed").timestamp().as_second()
    }

    const SERIES: &str = "BEGIN:VEVENT\r\nUID:weekly@proton.me\r\nDTSTAMP:20270101T000000Z\r\nDTSTART;TZID=Europe/Berlin:20270104T090000\r\n\
        DTEND;TZID=Europe/Berlin:20270104T100000\r\nSUMMARY:Stand-up\\, daily\r\nLOCATION:Room 1\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=8\r\n\
        EXDATE;TZID=Europe/Berlin:20270111T090000\r\nEND:VEVENT\r\n";

    const MOVED: &str = "BEGIN:VEVENT\r\nUID:weekly@proton.me\r\nDTSTAMP:20270101T000000Z\r\nRECURRENCE-ID;TZID=Europe/Berlin:20270106T090000\r\n\
        DTSTART;TZID=Europe/Berlin:20270106T140000\r\nDTEND;TZID=Europe/Berlin:20270106T150000\r\nSUMMARY:Stand-up (moved)\r\nEND:VEVENT\r\n";

    #[test]
    fn a_series_is_written_with_its_rule_exceptions_and_moved_occurrence() {
        let local = berlin();
        let (groups, unwritten) = written_of(&[("s".into(), SERIES.into()), ("o".into(), MOVED.into())], &local);
        assert!(unwritten.is_empty(), "{unwritten:?}");
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group.parts, vec![("s".to_owned(), None), ("o".to_owned(), Some(at("20270106T090000", &local)))]);
        let written = &group.written;
        assert_eq!(written.fields.title, "Stand-up, daily");
        assert_eq!(written.fields.location, "Room 1");
        assert_eq!((written.fields.start, written.fields.end), (at("20270104T090000", &local), at("20270104T100000", &local)));
        assert_eq!(written.fields.zone.as_deref(), Some("Europe/Berlin"));
        let rule = written.rule.as_ref().expect("a rule");
        assert_eq!((rule.frequency, rule.count), (Frequency::Weekly, Some(8)));
        assert_eq!(rule.days_of_week, vec![WeekDay { weekday: 2, week: 0 }, WeekDay { weekday: 4, week: 0 }]);
        assert_eq!(written.exceptions, vec![at("20270111T090000", &local)]);
        assert_eq!(written.changed.len(), 1);
        assert_eq!(written.changed[0].fields.start, at("20270106T140000", &local));
    }

    #[test]
    fn an_occurrence_without_its_series_is_an_event_of_its_own() {
        let local = berlin();
        let (groups, _) = written_of(&[("o".into(), MOVED.into())], &local);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].written.rule.is_none());
        assert_eq!(groups[0].parts, vec![("o".to_owned(), None)]);
    }

    #[test]
    fn an_all_day_event_is_its_days() {
        let local = berlin();
        let text = "BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20270101T000000Z\r\nDTSTART;VALUE=DATE:20270105\r\nDTEND;VALUE=DATE:20270107\r\nSUMMARY:Trip\r\nEND:VEVENT\r\n";
        let (groups, _) = written_of(&[("a".into(), text.into())], &local);
        let fields = &groups[0].written.fields;
        assert!(fields.all_day);
        assert_eq!(fields.zone, None);
        assert_eq!(fields.start, at("20270105T000000", &local));
        assert_eq!(fields.end, at("20270106T235959", &local), "the last second of the last day");
    }

    #[test]
    fn a_rule_by_the_hour_is_said_and_its_first_occurrence_kept() {
        let local = berlin();
        let text = SERIES.replace("RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=8", "RRULE:FREQ=DAILY;BYHOUR=9,17");
        let (groups, unwritten) = written_of(&[("s".into(), text)], &local);
        assert!(groups[0].written.rule.is_none());
        assert_eq!(unwritten.len(), 1);
        assert!(unwritten[0].why.starts_with("a rule by the hour"), "{}", unwritten[0].why);
    }

    fn read_series(listed: &[&str], local: &TimeZone) -> Read {
        Read {
            id: "item".into(),
            uid: "weekly".into(),
            fields: Fields {
                title: "Stand-up".into(),
                start: at("20270104T090000", local),
                end: at("20270104T100000", local),
                zone: Some("Europe/Berlin".into()),
                alarms: vec![-900],
                ..Fields::default()
            },
            rules: vec![Rule {
                frequency: Frequency::Weekly,
                interval: 1,
                count: Some(4),
                until: None,
                days_of_week: vec![WeekDay { weekday: 2, week: 0 }],
                days_of_month: vec![],
                months: vec![],
                weeks_of_year: vec![],
                days_of_year: vec![],
                set_positions: vec![],
                first_weekday: 0,
            }],
            listed: listed.iter().map(|each| at(each, local)).collect(),
            changed: Vec::new(),
        }
    }

    #[test]
    fn an_occurrence_the_store_no_longer_lists_is_an_exdate() {
        let local = berlin();
        let (from, to) = (WINDOW_FROM, at("20370101T000000", &local));
        // The second Monday deleted, the third moved to the afternoon.
        let mut read = read_series(&["20270104T090000", "20270118T090000", "20270125T090000"], &local);
        read.changed.push(Occurrence {
            original: at("20270118T090000", &local),
            fields: Fields { title: "Stand-up (late)".into(), start: at("20270118T150000", &local), end: at("20270118T160000", &local), zone: Some("Europe/Berlin".into()), ..Fields::default() },
        });
        let (texts, unread) = texts_of(&[read], from, to, &local);
        assert!(unread.is_empty());
        assert_eq!(texts.len(), 1);
        let text = &texts[0];
        assert!(text.contains("DTSTART;TZID=Europe/Berlin:20270104T090000\r\n"), "{text}");
        assert!(text.contains("RRULE:FREQ=WEEKLY;COUNT=4;BYDAY=MO\r\n"), "{text}");
        assert!(text.contains("EXDATE;TZID=Europe/Berlin:20270111T090000\r\n"), "{text}");
        assert_eq!(text.matches("EXDATE").count(), 1, "{text}");
        assert!(text.contains("RECURRENCE-ID;TZID=Europe/Berlin:20270118T090000\r\n"), "{text}");
        assert!(text.contains("TRIGGER:-PT15M\r\n"), "{text}");
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 2);
    }

    #[test]
    fn what_is_written_out_reads_back_the_same() {
        let local = berlin();
        let read = read_series(&["20270104T090000", "20270111T090000", "20270118T090000", "20270125T090000"], &local);
        let (texts, _) = texts_of(std::slice::from_ref(&read), WINDOW_FROM, at("20370101T000000", &local), &local);
        let (groups, unwritten) = written_of(&[("x".into(), texts[0].clone())], &local);
        assert!(unwritten.is_empty());
        let written = &groups[0].written;
        assert_eq!((written.fields.start, written.fields.end, written.fields.title.as_str()), (read.fields.start, read.fields.end, "Stand-up"));
        assert_eq!(written.rule.as_ref(), read.rules.first());
        assert!(written.exceptions.is_empty());
    }

    #[test]
    fn an_all_day_event_reads_as_its_days() {
        let local = berlin();
        let read = Read {
            id: "i".into(),
            uid: "trip".into(),
            fields: Fields { title: "Trip".into(), start: at("20270105T000000", &local), end: at("20270106T235959", &local), all_day: true, ..Fields::default() },
            rules: vec![],
            listed: BTreeSet::new(),
            changed: vec![],
        };
        let (texts, _) = texts_of(&[read], WINDOW_FROM, at("20370101T000000", &local), &local);
        assert!(texts[0].contains("DTSTART;VALUE=DATE:20270105\r\nDTEND;VALUE=DATE:20270107\r\n"), "{}", texts[0]);
    }

    #[test]
    fn the_window_starts_where_it_always_does_and_comes_in_spans() {
        let now = 1_798_761_600; // 2027
        let spans = window(now);
        assert_eq!(spans[0].0, WINDOW_FROM);
        assert!(spans.iter().all(|(from, to)| to - from <= SPAN));
        assert!(spans.windows(2).all(|pair| pair[0].1 == pair[1].0));
        assert!(spans.last().expect("a span").1 >= now + 10 * 365 * 86_400);
    }

    #[test]
    fn triggers_are_said_as_durations() {
        assert_eq!(trigger(-900), "-PT15M");
        assert_eq!(trigger(-86_400), "-P1D");
        assert_eq!(trigger(-7 * 86_400), "-P1W");
        assert_eq!(trigger(-90_000), "-P1DT1H");
        assert_eq!(trigger(0), "PT0S");
    }
}
