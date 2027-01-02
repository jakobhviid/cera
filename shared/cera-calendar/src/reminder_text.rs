//! A reminder as iCalendar keeps it, a `VTODO` (RFC 5545, 3.6.2): how a store that keeps iCalendar (Evolution Data Server's task
//! lists did, on GNOME until D-0130) holds them, read into [`Reminder`] and written back with what the window changed. The rules of what a change means are
//! [`crate::reminders`]'; this is only the text, so the adapter that carries it over D-Bus decides nothing.
//!
//! - **Read:** `SUMMARY`, `DUE` (else `DTSTART`: a date with no time is a day's reminder; a time with `TZID` in that
//!   zone, with `Z` in UTC, floating in the computer's zone), done by `STATUS:COMPLETED` or a `COMPLETED` time,
//!   `PRIORITY`, `DESCRIPTION`, `URL`, and `RRULE` (a plain daily, weekly, monthly or yearly rule, else Custom).
//!   iCalendar has no flag, and Cera keeps none: an `X-CERA-FLAGGED` an earlier Cera wrote is neither read nor written
//!   and stays in the text as it was (D-0110).
//! - **Written:** the reminder's text with those properties put in place of the old, everything else kept as it was
//!   (alarms, categories, the person's own properties); a time in UTC, so no zone need be defined beside it; a rule
//!   written only where the person chose another, so a Custom rule is never lost; `SEQUENCE` one more and
//!   `LAST-MODIFIED` and `DTSTAMP` now, as Evolution writes a change.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use crate::reminders::{Due, Priority, Reminder, Repeat};

/// One property line, unfolded: its name (upper case), its parameters as written, and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    name: String,
    params: String,
    value: String,
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        if !raw.is_empty() {
            lines.push(raw.to_owned());
        }
    }
    lines
}

fn parse(line: &str) -> Line {
    // The value begins at the first colon outside a quoted parameter.
    let mut quoted = false;
    let mut colon = line.len();
    for (at, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                colon = at;
                break;
            }
            _ => {}
        }
    }
    let (head, value) = (&line[..colon], line.get(colon + 1..).unwrap_or(""));
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Line { name: name.to_ascii_uppercase(), params: params.to_owned(), value: value.to_owned() }
}

fn param<'a>(line: &'a Line, name: &str) -> Option<&'a str> {
    line.params.split(';').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim_matches('"'))
    })
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            match characters.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(character);
        }
    }
    out
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace('\n', "\\n")
}

/// A zone by its `TZID`: an IANA name, or one with a prefix as libical writes them
/// (`/freeassociation.sourceforge.net/Europe/Copenhagen`), tried from its last parts.
fn zone_named(tzid: &str) -> Option<TimeZone> {
    if let Ok(zone) = TimeZone::get(tzid) {
        return Some(zone);
    }
    let parts: Vec<&str> = tzid.split('/').filter(|part| !part.is_empty()).collect();
    (1..parts.len()).find_map(|from| TimeZone::get(&parts[from..].join("/")).ok())
}

fn due_of(line: &Line, local: &TimeZone) -> Option<Due> {
    let value = line.value.trim();
    let date_only = param(line, "VALUE").is_some_and(|kind| kind.eq_ignore_ascii_case("DATE")) || value.len() == 8;
    if date_only {
        return Date::strptime("%Y%m%d", value.get(..8)?).ok().map(Due::Day);
    }
    if let Some(utc) = value.strip_suffix('Z').or_else(|| value.strip_suffix('z')) {
        let time = DateTime::strptime("%Y%m%dT%H%M%S", utc).ok()?;
        return time.to_zoned(TimeZone::UTC).ok().map(|at| Due::Timed(at.with_time_zone(local.clone())));
    }
    let time = DateTime::strptime("%Y%m%dT%H%M%S", value).ok()?;
    let zone = param(line, "TZID").and_then(zone_named).unwrap_or_else(|| local.clone());
    time.to_zoned(zone).ok().map(Due::Timed)
}

fn repeat_of(rule: &str) -> Repeat {
    let mut frequency = None;
    for part in rule.split(';') {
        let Some((key, value)) = part.split_once('=') else { continue };
        match key.to_ascii_uppercase().as_str() {
            "FREQ" => frequency = Some(value.to_ascii_uppercase()),
            "INTERVAL" if value.trim() == "1" => {}
            "WKST" => {}
            // An interval, a count, an end, chosen days: a rule of its own.
            _ => return Repeat::Custom,
        }
    }
    match frequency.as_deref() {
        Some("DAILY") => Repeat::Daily,
        Some("WEEKLY") => Repeat::Weekly,
        Some("MONTHLY") => Repeat::Monthly,
        Some("YEARLY") => Repeat::Yearly,
        _ => Repeat::Custom,
    }
}

fn rule_of(repeat: Repeat) -> Option<&'static str> {
    match repeat {
        Repeat::Daily => Some("FREQ=DAILY"),
        Repeat::Weekly => Some("FREQ=WEEKLY"),
        Repeat::Monthly => Some("FREQ=MONTHLY"),
        Repeat::Yearly => Some("FREQ=YEARLY"),
        Repeat::Never | Repeat::Custom => None,
    }
}

/// The lines of the first `VTODO` in `text` (a bare component, or within a `VCALENDAR`), its own only (not an
/// alarm's within it); none where it holds none.
fn todo_lines(text: &str) -> Option<Vec<Line>> {
    let mut depth = 0;
    let mut todo = None;
    let mut lines = Vec::new();
    for line in unfold(text).iter().map(|line| parse(line)) {
        let vtodo = line.value.trim().eq_ignore_ascii_case("VTODO");
        match line.name.as_str() {
            "BEGIN" => {
                depth += 1;
                if vtodo && todo.is_none() {
                    todo = Some(depth);
                }
            }
            "END" => {
                if vtodo && todo == Some(depth) {
                    return Some(lines);
                }
                depth -= 1;
            }
            _ if todo == Some(depth) => lines.push(line),
            _ => {}
        }
    }
    todo.map(|_| lines)
}

/// A reminder read from the `VTODO` text `text`, with its UID: `list` and `id` as the adapter names them, floating
/// times in `local`. None where the text holds no todo.
#[must_use]
pub fn read(text: &str, list: &str, local: &TimeZone) -> Option<(String, Reminder)> {
    let lines = todo_lines(text)?;
    let first = |name: &str| lines.iter().find(|line| line.name == name);
    let uid = first("UID").map(|line| line.value.trim().to_owned()).unwrap_or_default();
    let due = first("DUE").or_else(|| first("DTSTART")).and_then(|line| due_of(line, local));
    let status_done = first("STATUS").is_some_and(|line| line.value.trim().eq_ignore_ascii_case("COMPLETED"));
    let reminder = Reminder {
        id: uid.clone(),
        list: list.to_owned(),
        title: first("SUMMARY").map(|line| unescape(&line.value)).unwrap_or_default(),
        due,
        done: status_done || first("COMPLETED").is_some(),
        priority: first("PRIORITY").and_then(|line| line.value.trim().parse().ok()).map(Priority::of).unwrap_or_default(),
        notes: first("DESCRIPTION").map(|line| unescape(&line.value)).unwrap_or_default(),
        url: first("URL").map(|line| line.value.trim().to_owned()).unwrap_or_default(),
        repeat: first("RRULE").map_or(Repeat::Never, |line| repeat_of(&line.value)),
    };
    Some((uid, reminder))
}

fn stamp(at: Timestamp) -> String {
    at.strftime("%Y%m%dT%H%M%SZ").to_string()
}

fn due_line(name: &str, due: &Due) -> String {
    match due {
        Due::Day(date) => format!("{name};VALUE=DATE:{}", date.strftime("%Y%m%d")),
        Due::Timed(at) => format!("{name}:{}", stamp(at.timestamp())),
    }
}

/// Folds a line at 75 octets, as RFC 5545, 3.1 asks, never inside a character.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for character in line.chars() {
        let width = character.len_utf8();
        if count + width > 75 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(character);
        count += width;
    }
    out
}

/// The properties of `reminder` Cera writes, in the order Evolution writes them, for a todo that was `before`.
fn managed(reminder: &Reminder, before: Option<&Reminder>, now: Timestamp) -> Vec<String> {
    let mut lines = vec![format!("SUMMARY:{}", escape(reminder.title.trim()))];
    if let Some(due) = &reminder.due {
        lines.push(due_line("DUE", due));
    }
    if reminder.done {
        lines.push("STATUS:COMPLETED".to_owned());
        lines.push("PERCENT-COMPLETE:100".to_owned());
        let was_done = before.is_some_and(|before| before.done);
        // A completion kept keeps its time (written back by `write` from the old text); a new one is now.
        if !was_done {
            lines.push(format!("COMPLETED:{}", stamp(now)));
        }
    } else {
        lines.push("STATUS:NEEDS-ACTION".to_owned());
        lines.push("PERCENT-COMPLETE:0".to_owned());
    }
    if reminder.priority != Priority::None {
        lines.push(format!("PRIORITY:{}", reminder.priority.number()));
    }
    if !reminder.notes.trim().is_empty() {
        lines.push(format!("DESCRIPTION:{}", escape(&reminder.notes)));
    }
    if !reminder.url.trim().is_empty() {
        lines.push(format!("URL:{}", reminder.url.trim()));
    }
    lines
}

/// The names of the properties [`managed`] writes, which a write takes out of the old text first.
const MANAGED: [&str; 9] = ["SUMMARY", "DUE", "STATUS", "PERCENT-COMPLETE", "COMPLETED", "PRIORITY", "DESCRIPTION", "URL", "DTSTAMP"];

/// The todo `text` (as the store gave it) with `reminder`'s fields written in, everything else kept: `before` is the
/// reminder as read from `text`. A `DTSTART` after the new date goes (a todo's start may not come after its date,
/// RFC 5545, 3.8.2.3); a rule is written only where `reminder.repeat` differs from `before`'s, so Custom keeps its own.
#[must_use]
pub fn write(text: &str, reminder: &Reminder, before: &Reminder, now: Timestamp) -> String {
    let lines = unfold(text);
    let mut out = Vec::with_capacity(lines.len() + 4);
    let mut depth = 0;
    let mut todo = None;
    let mut written = false;
    for raw in &lines {
        let line = parse(raw);
        let vtodo = line.value.trim().eq_ignore_ascii_case("VTODO");
        match line.name.as_str() {
            "BEGIN" => {
                depth += 1;
                out.push(raw.clone());
                if vtodo && todo.is_none() && !written {
                    todo = Some(depth);
                    out.extend(managed(reminder, Some(before), now));
                }
                continue;
            }
            "END" => {
                if vtodo && todo == Some(depth) {
                    if reminder.repeat != before.repeat
                        && let Some(rule) = rule_of(reminder.repeat)
                    {
                        out.push(format!("RRULE:{rule}"));
                    }
                    out.push(format!("DTSTAMP:{}", stamp(now)));
                    out.push(format!("LAST-MODIFIED:{}", stamp(now)));
                    todo = None;
                    written = true;
                }
                depth -= 1;
                out.push(raw.clone());
                continue;
            }
            _ => {}
        }
        if todo == Some(depth) {
            if MANAGED.contains(&line.name.as_str()) || line.name == "LAST-MODIFIED" {
                // A completion kept keeps its time.
                if line.name == "COMPLETED" && reminder.done && before.done {
                    out.push(raw.clone());
                }
                continue;
            }
            if line.name == "RRULE" && reminder.repeat != before.repeat {
                continue;
            }
            if line.name == "SEQUENCE" {
                let sequence: u32 = line.value.trim().parse().unwrap_or(0);
                out.push(format!("SEQUENCE:{}", sequence + 1));
                continue;
            }
            if line.name == "DTSTART" {
                let starts_after = match (due_of(&line, &TimeZone::UTC), &reminder.due) {
                    (Some(start), Some(due)) => due_key(&start) > due_key(due),
                    _ => false,
                };
                if starts_after {
                    continue;
                }
            }
        }
        out.push(raw.clone());
    }
    out.iter().map(|line| fold(line)).collect::<Vec<_>>().join("\r\n")
}

fn due_key(due: &Due) -> (Date, i64) {
    match due {
        Due::Day(date) => (*date, -1),
        Due::Timed(at) => (at.with_time_zone(TimeZone::UTC).date(), at.timestamp().as_second()),
    }
}

/// A new todo's text (a bare `VTODO`, as EDS's `CreateObjects` takes one) for `reminder`, under the UID `uid`.
#[must_use]
pub fn new_text(reminder: &Reminder, uid: &str, now: Timestamp) -> String {
    let mut lines = vec!["BEGIN:VTODO".to_owned(), format!("UID:{uid}"), format!("DTSTAMP:{}", stamp(now)), format!("CREATED:{}", stamp(now))];
    lines.push(format!("LAST-MODIFIED:{}", stamp(now)));
    lines.push("SEQUENCE:0".to_owned());
    lines.extend(managed(reminder, None, now));
    if let Some(rule) = rule_of(reminder.repeat) {
        lines.push(format!("RRULE:{rule}"));
    }
    lines.push("END:VTODO".to_owned());
    lines.iter().map(|line| fold(line)).collect::<Vec<_>>().join("\r\n")
}

/// A reminder's time in the computer's zone, as a new todo's `Zoned` is made from a date and time chosen.
#[must_use]
pub fn zoned(date: Date, hour: i8, minute: i8, zone: &TimeZone) -> Option<Zoned> {
    date.at(hour, minute, 0, 0).to_zoned(zone.clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "BEGIN:VTODO\r\nUID:abc@example\r\nDTSTAMP:20270101T100000Z\r\nSUMMARY:Call Anna\\, then Bo\r\nDUE;TZID=/freeassociation.sourceforge.net/Europe/Copenhagen:20270102T140000\r\nPRIORITY:5\r\nDESCRIPTION:Line one\\nline two\r\nCATEGORIES:Home\r\nSEQUENCE:2\r\nRRULE:FREQ=WEEKLY;INTERVAL=2\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Alarm\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VTODO";

    fn now() -> Timestamp {
        "2027-01-01T12:00:00Z".parse().expect("a time")
    }

    #[test]
    fn a_todo_is_read_with_its_zone_priority_notes_and_rule() {
        let (uid, reminder) = read(TEXT, "list", &TimeZone::UTC).expect("a todo");
        assert_eq!(uid, "abc@example");
        assert_eq!(reminder.title, "Call Anna, then Bo");
        let copenhagen = TimeZone::get("Europe/Copenhagen").expect("a zone");
        assert_eq!(reminder.due, Some(Due::Timed(jiff::civil::date(2027, 1, 2).at(14, 0, 0, 0).to_zoned(copenhagen).expect("a time"))));
        assert_eq!((reminder.priority, reminder.notes.as_str(), reminder.repeat), (Priority::Medium, "Line one\nline two", Repeat::Custom), "the alarm's DESCRIPTION is not the todo's");
        assert!(!reminder.done);
    }

    #[test]
    fn a_date_a_utc_time_and_done_are_read() {
        let day = read("BEGIN:VTODO\nUID:1\nSUMMARY:Bins\nDUE;VALUE=DATE:20270105\nSTATUS:COMPLETED\nRRULE:FREQ=WEEKLY\nEND:VTODO", "l", &TimeZone::UTC).expect("a todo").1;
        assert_eq!((day.due, day.done, day.repeat), (Some(Due::Day(jiff::civil::date(2027, 1, 5))), true, Repeat::Weekly));
        let utc = read("BEGIN:VCALENDAR\nBEGIN:VTODO\nUID:2\nDTSTART:20270105T080000Z\nEND:VTODO\nEND:VCALENDAR", "l", &TimeZone::UTC).expect("a todo").1;
        assert!(matches!(utc.due, Some(Due::Timed(_))), "DTSTART where there is no DUE");
        assert!(read("BEGIN:VTODO\nUID:3\nSUMMARY:Someday\nEND:VTODO", "l", &TimeZone::UTC).expect("a todo").1.due.is_none());
        assert!(read("BEGIN:VEVENT\nUID:4\nEND:VEVENT", "l", &TimeZone::UTC).is_none());
    }

    #[test]
    fn a_write_puts_the_fields_in_and_keeps_everything_else() {
        let (_, before) = read(TEXT, "list", &TimeZone::UTC).expect("a todo");
        let after = Reminder { title: "Call Anna".into(), done: true, priority: Priority::High, due: Some(Due::Day(jiff::civil::date(2027, 1, 3))), ..before.clone() };
        let text = write(TEXT, &after, &before, now());
        let (_, read_back) = read(&text, "list", &TimeZone::UTC).expect("a todo");
        assert_eq!(read_back, after, "what was written reads back");
        assert!(text.contains("CATEGORIES:Home") && text.contains("TRIGGER:-PT15M") && text.contains("DESCRIPTION:Alarm"), "the rest kept: {text}");
        assert!(text.contains("RRULE:FREQ=WEEKLY;INTERVAL=2"), "a Custom rule is kept as it was");
        assert!(text.contains("SEQUENCE:3") && text.contains("COMPLETED:20270101T120000Z") && text.contains("LAST-MODIFIED:20270101T120000Z"));
        assert_eq!(text.matches("DTSTAMP").count(), 1);
    }

    /// A flag an earlier Cera wrote is left in the person's list as it was, never read and never written (D-0110).
    #[test]
    fn a_flag_written_before_is_left_untouched() {
        let flagged = TEXT.replace("END:VTODO", "X-CERA-FLAGGED:TRUE\r\nEND:VTODO");
        let (_, before) = read(&flagged, "list", &TimeZone::UTC).expect("a todo");
        let after = Reminder { done: true, ..before.clone() };
        assert!(write(&flagged, &after, &before, now()).contains("X-CERA-FLAGGED:TRUE"), "kept as it was");
    }

    #[test]
    fn a_rule_chosen_is_written_in_place_of_the_old_and_never_is_none() {
        let (_, before) = read(TEXT, "list", &TimeZone::UTC).expect("a todo");
        let daily = write(TEXT, &Reminder { repeat: Repeat::Daily, ..before.clone() }, &before, now());
        assert!(daily.contains("RRULE:FREQ=DAILY") && !daily.contains("INTERVAL=2"));
        let never = write(TEXT, &Reminder { repeat: Repeat::Never, ..before.clone() }, &before, now());
        assert!(!never.contains("RRULE"));
    }

    #[test]
    fn a_start_after_the_new_date_goes() {
        let text = "BEGIN:VTODO\nUID:5\nDTSTART;VALUE=DATE:20270110\nDUE;VALUE=DATE:20270112\nEND:VTODO";
        let (_, before) = read(text, "l", &TimeZone::UTC).expect("a todo");
        let earlier = write(text, &Reminder { due: Some(Due::Day(jiff::civil::date(2027, 1, 4))), ..before.clone() }, &before, now());
        assert!(!earlier.contains("DTSTART"), "{earlier}");
        let later = write(text, &Reminder { due: Some(Due::Day(jiff::civil::date(2027, 1, 14))), ..before.clone() }, &before, now());
        assert!(later.contains("DTSTART;VALUE=DATE:20270110"));
    }

    #[test]
    fn a_new_todo_reads_back_as_it_was_made() {
        let reminder = Reminder {
            id: "new".into(),
            list: "l".into(),
            title: "Water the plants; all of them".into(),
            due: Some(Due::Timed(jiff::civil::date(2027, 1, 2).at(9, 0, 0, 0).to_zoned(TimeZone::UTC).expect("a time"))),
            repeat: Repeat::Weekly,
            notes: "A very long note that goes on and on so that its line must be folded at seventy-five octets as asked".into(),
            ..Reminder::default()
        };
        let text = new_text(&reminder, "new", now());
        assert!(text.lines().all(|line| line.len() <= 76), "folded");
        let (uid, read_back) = read(&text, "l", &TimeZone::UTC).expect("a todo");
        assert_eq!((uid.as_str(), read_back), ("new", reminder));
    }
}
