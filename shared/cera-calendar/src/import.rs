//! Import…: an `.ics` file read as the web calendar's import reads it (WebClients, GPL-3.0,
//! `packages/calendar/import/import.ts`, `ImportFileError.ts`, `packages/calendar/icsSurgery/vevent.ts`, `valarm.ts`,
//! `ics.ts`, `errors/icsSurgeryErrorTypes.ts`, `errors/icsErrorMessageHelpers.ts`, `packages/calendar/alarms/trigger.ts`,
//! `packages/calendar/recurrence/rrule.ts`, `packages/shared/lib/date/timezone.ts`): the file's checks, each event cut
//! down to what Proton keeps (its UID, stamp and sequence, title, place and notes, its times in a zone Proton keeps, its
//! exceptions, its rule within Proton's limits, and its reminders when the file publishes), and every part that cannot
//! be imported named in the web calendar's words. Nothing here asks Proton anything; `cera-core` seals and sends what
//! it gives.
//!
//! Where Cera reads differently, and why: Proton's iCal reader (`mail_ical`) reads the file, not ical.js, so the web
//! calendar's repairs are made only where that reader needs them (a file without its calendar's lines, dates written
//! with dashes or colons); a UID made for an event without one is a hash of the event as Cera writes it, which cannot be
//! the web calendar's; an alarm with an AUDIO action is dropped by the reader, where the web calendar shows it; and an
//! event's COLOR, which only a paid plan keeps, is not read.

use std::sync::OnceLock;

use jiff::civil;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use mail_ical::{
    AnyForm, Date, DateOrDt, DateTime, Description, DtEnd, DtStamp, DtStart, DurationAmount, ExDate, Freq, Location, RRule,
    RecurrenceId, Sequence, Sign, Summary, Text, Time, Trigger, TriggerEdge, TzId, Uid, UtcOrLocalForm, VAlarm, VCalendar,
    VEvent,
};

use crate::zones::proton_zone;

/// The largest file the web calendar imports (`MAX_IMPORT_FILE_SIZE`), and its words for it.
pub const MOST_BYTES: usize = 10 * 1024 * 1024;
const MOST_BYTES_TEXT: &str = "10 MB";
/// The most components a file may hold (`MAX_IMPORT_EVENTS`).
pub const MOST_EVENTS: usize = 15000;
/// The most reminders an event keeps (`MAX_NOTIFICATIONS`).
pub const MOST_REMINDERS: usize = 10;
/// Proton's limits on an event's words, counted as the web calendar counts (UTF-16 units) (`MAX_CHARS_API`).
pub const MOST_UID: usize = 191;
pub const MOST_TITLE: usize = 255;
pub const MOST_NOTES: usize = 3000;
pub const MOST_PLACE: usize = 255;

/// The web calendar's text before a file is chosen (`AttachingModalContent`).
pub const ABOUT: &str = "You can import events in iCal format (ICS file). The file should have a maximum size of 10 MB and have up to 15,000 events. If your file is bigger, please split it into smaller files.";

/// Why a file cannot be imported at all (`IMPORT_ERROR_TYPE`), in the web calendar's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    NotIcs(String),
    Empty(String),
    TooBig(String),
    NotACalendar(String),
    InvalidMethod(String),
    NoEvents(String),
    TooManyEvents(String),
    Corrupted(String),
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let named = |name: &str| format!("\"{}\"", truncate(name, 100));
        match self {
            Self::NotIcs(name) => {
                write!(f, "An error occurred uploading your file {}. Only ICS file formats are allowed.", named(name))
            }
            Self::Empty(name) => write!(f, "Your file {} is empty.", named(name)),
            Self::TooBig(name) => {
                write!(f, "An error occurred uploading your file {}. Maximum file size is {MOST_BYTES_TEXT}.", named(name))
            }
            Self::NotACalendar(name) => write!(f, "Your file {} is not a calendar.", named(name)),
            Self::InvalidMethod(name) => write!(f, "Your file {} has an invalid method and cannot be imported.", named(name)),
            Self::NoEvents(name) => write!(f, "Your file {} has no events to be imported.", named(name)),
            Self::TooManyEvents(name) => write!(f, "Your file {} contains more than {MOST_EVENTS} events.", named(name)),
            Self::Corrupted(name) => {
                write!(f, "An error occurred reading your file {}. Incorrect file format.", named(name))
            }
        }
    }
}

impl std::error::Error for FileError {}

/// Why one part of a file is not imported (`ICS_SURGERY_ERROR_TYPE`, and the import's own).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartError {
    WrongFormat,
    NonGregorian,
    Todo,
    Journal,
    FreeBusy,
    CustomZone,
    UnexpectedFloatingTime,
    AllDayInconsistency,
    StartMissing,
    StartMalformed,
    StartOutOfBounds,
    EndMalformed,
    EndOutOfBounds,
    CalendarZoneUnsupported,
    ZoneUnsupported,
    RuleMalformed,
    RuleUnsupported,
    SingleEditUnsupported,
    Validation,
    Encryption,
    ParentMissing,
    /// Proton's answer, or the reader's.
    External(String),
}

impl PartError {
    /// The web calendar's words (`getErrorMessage`, `icsImportErrorMessage`).
    pub fn message(&self) -> &str {
        match self {
            Self::WrongFormat => "Component with wrong format",
            Self::NonGregorian => "Only the Gregorian calendar scale is allowed",
            Self::Todo => "To-do entry",
            Self::Journal => "Journal entry",
            Self::FreeBusy => "Free-busy time information",
            Self::CustomZone => "Custom time zone",
            Self::UnexpectedFloatingTime => "Floating times not supported",
            Self::AllDayInconsistency => "Malformed all-day event",
            Self::StartMissing => "Missing start time",
            Self::StartMalformed => "Malformed start time",
            Self::StartOutOfBounds => "Start time out of bounds",
            Self::EndMalformed => "Malformed end time",
            Self::EndOutOfBounds => "End time out of bounds",
            Self::CalendarZoneUnsupported => "Calendar time zone not supported",
            Self::ZoneUnsupported => "Time zone not supported",
            Self::RuleMalformed => "Malformed recurring event",
            Self::RuleUnsupported => "Recurring rule not supported",
            Self::SingleEditUnsupported => "Edited event not supported",
            // The web calendar's message for it is empty.
            Self::Validation => "",
            Self::Encryption => "Encryption failed",
            Self::ParentMissing => "Original recurring event could not be found",
            Self::External(message) => message,
        }
    }
}

/// What kind of part an error names, as the web calendar says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Event,
    Calendar,
    TimeZone,
    /// A to-do, a journal entry or free-busy time.
    Element,
    /// A part the reader could not read.
    Unreadable,
    Unknown,
}

/// One part of a file that is not imported, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub kind: PartKind,
    /// Its UID, else its title, else its start (`getComponentIdentifier`).
    pub id: String,
    pub error: PartError,
}

impl Problem {
    /// The web calendar's row for it (`ErrorDetails`): "Event Lunch: Recurring rule not supported".
    pub fn text(&self) -> String {
        let kind = match self.kind {
            PartKind::Event => "Event",
            PartKind::Calendar => "Calendar",
            PartKind::TimeZone => "Time zone",
            PartKind::Element => "Element",
            PartKind::Unreadable => "Bad format. Component cannot be read.",
            PartKind::Unknown => "Unknown",
        };
        format!("{kind} {}: {}", truncate_middle(&self.id, 43), self.error.message())
    }
}

/// What the file says it is for (`METHOD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Events to keep (`PUBLISH`, or no METHOD).
    Publish,
    /// Answers to invitations (`REPLY`, `COUNTER`, `REFRESH`).
    Answers,
    /// Invitations (`REQUEST`, `CANCEL`, `ADD`, `DECLINECOUNTER`).
    Invitations,
}

/// One event ready to be sealed and sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub event: VEvent,
    /// Its reminders as Proton takes them (by email, and the trigger), when the file publishes; `None` for an
    /// invitation's, which take the calendar's default reminders.
    pub reminders: Option<Vec<(bool, String)>>,
    pub all_day: bool,
    /// Its row's name, should Proton refuse it.
    pub id: String,
}

/// A file read and cut down to what Proton keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub method: Method,
    /// The events without a RECURRENCE-ID, sent first.
    pub events: Vec<Ready>,
    /// The changed occurrences, sent after the events they change.
    pub edits: Vec<Ready>,
    /// The repeating events that have no occurrence: counted as imported, as the web calendar counts them.
    pub hidden: usize,
    /// Each part that is not imported.
    pub problems: Vec<Problem>,
}

impl Prepared {
    /// The events to import, as the web calendar counts them (`totalToImport`).
    pub fn to_import(&self) -> usize {
        self.events.len() + self.edits.len() + self.hidden
    }

    /// The events that are not imported (`discarded`).
    pub fn discarded(&self) -> usize {
        self.problems.iter().filter(|problem| problem.kind == PartKind::Event).count()
    }

    /// The web calendar's question for a file of invitations (`ImportInvitationModalContent`): its title and words.
    pub fn invitation_question(&self) -> Option<(&'static str, String)> {
        let many = self.to_import() != 1;
        let first = match self.method {
            Method::Publish => return None,
            Method::Answers if many => "This file contains invitation responses:",
            Method::Answers => "This file contains an invitation response:",
            Method::Invitations if many => "This file contains event invitations:",
            Method::Invitations => "This file contains an event invitation:",
        };
        let title = if self.to_import() + self.problems.len() == 1 { "Import as simple event?" } else { "Import as simple events?" };
        Some((
            title,
            format!(
                "{first} Imported invitations appear in Proton Calendar as simple events without organizer and participant details. To get event updates and see participants, ask organizers to invite you using your Proton email address."
            ),
        ))
    }

    /// The web calendar's partial import step (`PartialImportModalContent`): its title, and the line over the rows.
    pub fn partial_question(&self) -> Option<(&'static str, String)> {
        if self.problems.is_empty() {
            return None;
        }
        let title = if self.to_import() == 0 { "Import failed" } else { "Continue with partial import?" };
        let discarded = self.discarded();
        let total = self.to_import() + discarded;
        let line = if discarded == total {
            "No event can be imported. Expand for details.".to_owned()
        } else if discarded == 0 {
            "Part of your calendar content is not supported and will not be imported.".to_owned()
        } else if total == 1 {
            format!("{discarded} out of {total} event will not be imported. Expand for details.")
        } else {
            format!("{discarded} out of {total} events will not be imported. Expand for details.")
        };
        Some((title, line))
    }
}

/// The words the web calendar says once an import is done (`ImportSummaryModalContent`): the message, whether it is
/// a success, and the count ("3/4 events encrypted and added to your calendar") when anything was added.
pub fn summary(imported: usize, total: usize) -> (String, bool, Option<String>) {
    let noun = if total == 1 { "event" } else { "events" };
    let counted = format!("{imported}/{total} {noun} encrypted and added to your calendar");
    if imported == total {
        let message = if total == 1 {
            "Event successfully imported. The imported event will now appear in your calendar."
        } else {
            "Events successfully imported. The imported events will now appear in your calendar."
        };
        (message.to_owned(), true, Some(counted))
    } else if imported > 0 {
        let (one, many) = if total == 1 { ("event", "event") } else { ("events", "events") };
        (
            format!(
                "An error occurred while encrypting and adding your {one}. {imported} out of {total} {many} successfully imported."
            ),
            false,
            Some(counted),
        )
    } else {
        ("An error occurred while encrypting and adding your events. No event could be imported.".to_owned(), false, None)
    }
}

/// Reads `bytes`, the file `name`, as the web calendar's import reads it. `primary_zone` is the person's zone at Proton
/// (their calendar settings' `PrimaryTimezone`), for times written without one; `now` stamps an event without a stamp.
///
/// # Errors
/// Why the file cannot be imported at all, in the web calendar's words.
pub fn prepare(name: &str, bytes: &[u8], primary_zone: &str, now: Timestamp) -> Result<Prepared, FileError> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase());
    if extension.as_deref() != Some("ics") {
        return Err(FileError::NotIcs(name.to_owned()));
    }
    if bytes.len() > MOST_BYTES {
        return Err(FileError::TooBig(name.to_owned()));
    }
    let text = String::from_utf8_lossy(bytes);
    if text.trim().is_empty() {
        return Err(FileError::Empty(name.to_owned()));
    }
    let text = repaired(&text);
    let scan = scan(&text);
    if !scan.calendar {
        return Err(FileError::NotACalendar(name.to_owned()));
    }
    let method = match scan.method.as_deref().map(|method| method.trim().to_lowercase()) {
        None => Method::Publish,
        Some(method) => match method.as_str() {
            "publish" => Method::Publish,
            "reply" | "counter" | "refresh" => Method::Answers,
            "request" | "cancel" | "add" | "declinecounter" => Method::Invitations,
            _ => return Err(FileError::InvalidMethod(name.to_owned())),
        },
    };
    if scan.parts.is_empty() {
        return Err(FileError::NoEvents(name.to_owned()));
    }
    if scan.parts.len() > MOST_EVENTS {
        return Err(FileError::TooManyEvents(name.to_owned()));
    }
    let mut prepared = Prepared { method, events: Vec::new(), edits: Vec::new(), hidden: 0, problems: Vec::new() };
    if scan.calscale.as_deref().is_some_and(|scale| !scale.trim().eq_ignore_ascii_case("gregorian")) {
        prepared.problems.push(Problem { kind: PartKind::Calendar, id: String::new(), error: PartError::NonGregorian });
        return Ok(prepared);
    }
    let parsed = VCalendar::from_bytes(text.as_bytes()).map_err(|_| FileError::Corrupted(name.to_owned()))?;
    let calendar = parsed.cal;

    let zones: Vec<&Scanned> = scan.parts.iter().filter(|part| part.name == "VTIMEZONE").collect();
    let guess = match zones.as_slice() {
        [only] => only.tzid.as_deref().and_then(supported_zone),
        _ => None,
    }
    .unwrap_or_else(|| primary_zone.to_owned());
    let calendar_zone = scan.x_wr_timezone.as_deref().filter(|zone| !zone.trim().is_empty());
    let zones = Zones {
        given: calendar_zone.is_some(),
        calendar: calendar_zone.and_then(|zone| supported_zone(zone.trim())),
        guess,
    };

    let scanned_events: Vec<&Scanned> = scan.parts.iter().filter(|part| part.name == "VEVENT").collect();
    let aligned = scanned_events.len() == calendar.events.len();
    for part in scan.parts.iter().filter(|part| part.name != "VEVENT") {
        let (kind, error) = match part.name.as_str() {
            "VTODO" => (PartKind::Element, PartError::Todo),
            "VJOURNAL" => (PartKind::Element, PartError::Journal),
            "VFREEBUSY" => (PartKind::Element, PartError::FreeBusy),
            "VTIMEZONE" if part.tzid.as_deref().and_then(supported_zone).is_some() => continue,
            "VTIMEZONE" => (PartKind::TimeZone, PartError::CustomZone),
            _ => (PartKind::Unknown, PartError::WrongFormat),
        };
        let id = if part.name == "VTIMEZONE" { part.tzid.clone().unwrap_or_default() } else { part.id() };
        prepared.problems.push(Problem { kind, id, error });
    }
    if !aligned {
        // The reader left out events it could not read: each is named as the web calendar names a part it cannot.
        for _ in calendar.events.len()..scanned_events.len() {
            prepared.problems.push(Problem {
                kind: PartKind::Unreadable,
                id: String::new(),
                error: PartError::External("The event could not be read".to_owned()),
            });
        }
    }
    for (index, event) in calendar.events.into_iter().enumerate() {
        let scanned = if aligned { scanned_events.get(index).copied() } else { None };
        let id = scanned.map_or_else(|| identifier(&event), Scanned::id);
        match supported_event(event, scanned, method, &zones, now) {
            Ok(Some(ready)) => {
                let ready = Ready { id, ..ready };
                if ready.event.recurrence_id.is_some() { prepared.edits.push(ready) } else { prepared.events.push(ready) }
            }
            Ok(None) => prepared.hidden += 1,
            Err(error) => prepared.problems.push(Problem { kind: PartKind::Event, id, error }),
        }
    }
    if prepared.to_import() == 0 && prepared.problems.is_empty() {
        return Err(FileError::NoEvents(name.to_owned()));
    }
    Ok(prepared)
}

/// Links a changed occurrence's RECURRENCE-ID to the start of the event it changes (`getLinkedDateTimeProperty`),
/// once that event is known: in its zone, or its day for an all-day one.
///
/// # Errors
/// The web calendar's reason when the two cannot be linked.
pub fn link_edit(edit: &mut VEvent, parent: &VEvent) -> Result<(), PartError> {
    if parent.rrule.is_none() {
        return Err(PartError::SingleEditUnsupported);
    }
    let start = parent.dtstart.as_ref().map(|start| &start.value).ok_or(PartError::Validation)?;
    let id = edit.recurrence_id.as_ref().map(|id| id.value.clone()).ok_or(PartError::Validation)?;
    edit.recurrence_id = Some(RecurrenceId { value: linked(&id, start)? });
    Ok(())
}

/// The zones a file's times are read in.
struct Zones {
    /// Whether the file names a zone for the calendar (`X-WR-TIMEZONE`).
    given: bool,
    /// That zone, if Proton keeps it.
    calendar: Option<String>,
    /// The zone for a time written without one: the file's one time zone, else the person's (`guessTzid`).
    guess: String,
}

/// What the scan of a file found at its top level.
#[derive(Default)]
struct Scan {
    calendar: bool,
    method: Option<String>,
    calscale: Option<String>,
    x_wr_timezone: Option<String>,
    parts: Vec<Scanned>,
}

/// One component of a file, as written.
#[derive(Default)]
struct Scanned {
    name: String,
    uid: Option<String>,
    summary: Option<String>,
    dtstart: Option<String>,
    tzid: Option<String>,
    /// The properties it names, upper case, so a value the reader refused can be told from one never written.
    names: Vec<String>,
}

impl Scanned {
    /// `getComponentIdentifier`: the original UID, else the title, else the start, else the web calendar's words.
    fn id(&self) -> String {
        if let Some(uid) = self.uid.as_deref().map(original_uid).filter(|uid| !uid.is_empty()) {
            return uid;
        }
        if let Some(summary) = self.summary.as_deref().filter(|summary| !summary.is_empty()) {
            return truncate(&unescaped(summary), 50);
        }
        if let Some(start) = self.dtstart.as_deref().and_then(start_text) {
            return start;
        }
        "No UID, title or start time".to_owned()
    }

    fn has(&self, property: &str) -> bool {
        self.names.iter().any(|name| name == property)
    }
}

/// An event's identifier when the scan cannot say which it is.
fn identifier(event: &VEvent) -> String {
    let scanned = Scanned {
        uid: event.uid.as_ref().map(|uid| uid.value.as_str().to_owned()),
        summary: event.summary.as_ref().map(|summary| summary.value.as_str().to_owned()),
        ..Scanned::default()
    };
    scanned.id()
}

/// The UID Proton's apps had before they hashed it (`getOriginalUID`).
fn original_uid(uid: &str) -> String {
    if let Some(rest) = uid.strip_prefix("original-uid-")
        && let Some((original, _)) = rest.rsplit_once("-sha1-uid-")
    {
        return original.to_owned();
    }
    if uid.starts_with("sha1-uid-") {
        return String::new();
    }
    uid.to_owned()
}

/// A start as the web calendar writes it in an error's row: "Dec 28, 2026", or with its time in UTC.
fn start_text(value: &str) -> Option<String> {
    let value = value.trim();
    let date = civil::Date::strptime("%Y%m%d", value.get(..8)?).ok()?;
    let Some(time) = value.get(9..15) else { return Some(date.strftime("%b %-d, %Y").to_string()) };
    let time = civil::Time::strptime("%H%M%S", time).ok()?;
    Some(date.to_datetime(time).strftime("%b %-d, %Y, %-I:%M:%S %p").to_string())
}

/// An iCalendar TEXT value unescaped, for showing.
fn unescaped(value: &str) -> String {
    value.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

/// The file's lines with folding undone.
fn unfolded(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(rest) = line.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
        } else {
            lines.push(line.to_owned());
        }
    }
    lines
}

/// A line's property name, upper case, and its value.
fn split_line(line: &str) -> (String, &str) {
    let name_end = line.find([';', ':']).unwrap_or(line.len());
    let name = line[..name_end].trim().to_uppercase();
    (name, value_of(line))
}

/// A line's value: after the first colon outside a quoted parameter.
fn value_of(line: &str) -> &str {
    let mut quoted = false;
    for (index, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ':' if !quoted => return &line[index + 1..],
            _ => {}
        }
    }
    ""
}


/// What a file holds at its top level, read line by line.
fn scan(text: &str) -> Scan {
    let mut scan = Scan::default();
    let mut depth = 0usize;
    let mut current: Option<Scanned> = None;
    for line in unfolded(text) {
        let (name, value) = split_line(&line);
        match name.as_str() {
            "BEGIN" => {
                let component = value.trim().to_uppercase();
                depth += 1;
                if depth == 1 && component == "VCALENDAR" {
                    scan.calendar = true;
                } else if depth == 2 {
                    current = Some(Scanned { name: component, ..Scanned::default() });
                }
            }
            "END" => {
                if depth == 2
                    && let Some(part) = current.take()
                {
                    scan.parts.push(part);
                }
                depth = depth.saturating_sub(1);
            }
            _ if depth == 1 => match name.as_str() {
                "METHOD" => scan.method = Some(value.to_owned()),
                "CALSCALE" => scan.calscale = Some(value.to_owned()),
                "X-WR-TIMEZONE" => scan.x_wr_timezone = Some(value.to_owned()),
                _ => {}
            },
            _ if depth == 2 => {
                if let Some(part) = current.as_mut() {
                    match name.as_str() {
                        "UID" => part.uid = Some(value.to_owned()),
                        "SUMMARY" => part.summary = Some(value.trim().to_owned()),
                        "DTSTART" => part.dtstart = Some(value.to_owned()),
                        "TZID" => part.tzid = Some(value.trim().to_owned()),
                        _ => {}
                    }
                    part.names.push(name);
                }
            }
            _ => {}
        }
    }
    scan
}

/// The file with the repairs the web calendar makes when ical.js cannot read it (`parseWithRecovery`), where Proton's
/// reader needs them too: the calendar's own lines added when missing (`reformatEnclosing`, and the PRODID and
/// VERSION ical.js does without), and dates written with dashes or colons made iCalendar's (`reformatDateTimes`).
/// And one of Cera's: a reminder's `TRIGGER;VALUE=DURATION` (the default, which Thunderbird always writes) loses its
/// parameter, as Proton's reader drops a trigger that has it ([`duration_unmarked`]).
fn repaired(text: &str) -> String {
    let lines = unfolded(text);
    let first = lines.iter().position(|line| !line.trim().is_empty());
    let opened = first.is_some_and(|first| lines[first].trim().eq_ignore_ascii_case("BEGIN:VCALENDAR"));
    let closed = lines.iter().rev().find(|line| !line.trim().is_empty()).is_some_and(|line| line.trim().eq_ignore_ascii_case("END:VCALENDAR"));
    // PRODID and VERSION go at once after BEGIN:VCALENDAR, and are taken out again below when the calendar has its own.
    let ours = ["PRODID:-//Cera//import//EN".to_owned(), "VERSION:2.0".to_owned()];
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 4);
    if !opened {
        out.push("BEGIN:VCALENDAR".to_owned());
        out.extend(ours.iter().cloned());
    }
    let mut depth = 0usize;
    let mut has_prodid = false;
    let mut has_version = false;
    for line in lines {
        let (name, value) = split_line(&line);
        match name.as_str() {
            "BEGIN" => depth += 1,
            "END" => depth = depth.saturating_sub(1),
            "PRODID" if depth == 1 => has_prodid = true,
            "VERSION" if depth == 1 => has_version = true,
            _ => {}
        }
        let begins_calendar = name == "BEGIN" && depth == 1 && value.trim().eq_ignore_ascii_case("VCALENDAR");
        out.push(duration_unmarked(reformatted_date(&line, &name), &name));
        if begins_calendar {
            out.extend(ours.iter().cloned());
        }
    }
    if !closed {
        out.push("END:VCALENDAR".to_owned());
    }
    for (own, added) in [(has_prodid, &ours[0]), (has_version, &ours[1])] {
        if own && let Some(index) = out.iter().position(|line| line == added) {
            out.remove(index);
        }
    }
    let mut joined = out.join("\r\n");
    joined.push_str("\r\n");
    joined
}

/// `reformatDateTimes` for one line: a start, end, stamp or changed occurrence written `2026-12-28T10:00:00` is made
/// `20261228T100000`, and a date alone marked as one.
/// A `TRIGGER` line less its `VALUE=DURATION`, which says what a trigger is when it says nothing: Proton's reader
/// (`ical`'s `Trigger`) takes a parameter on a trigger to mean a date and drops the reminder, so a Thunderbird event's
/// reminders would be lost (ARCHITECTURE.md, "Using the SDK").
fn duration_unmarked(line: String, name: &str) -> String {
    if name != "TRIGGER" {
        return line;
    }
    let value = value_of(&line);
    let head = &line[..line.len() - value.len()];
    let head = head.strip_suffix(':').unwrap_or(head);
    let mut parts = head.split(';');
    let property = parts.next().unwrap_or_default();
    let kept: Vec<&str> = parts.filter(|part| !part.trim().eq_ignore_ascii_case("VALUE=DURATION")).collect();
    let mut out = property.to_owned();
    for part in kept {
        out.push(';');
        out.push_str(part);
    }
    out.push(':');
    out.push_str(value);
    out
}

fn reformatted_date(line: &str, name: &str) -> String {
    if !matches!(name, "DTSTART" | "DTEND" | "DTSTAMP" | "LAST-MODIFIED" | "CREATED" | "RECURRENCE-ID") {
        return line.to_owned();
    }
    let value = value_of(line);
    let parameters = &line[..line.len() - value.len()];
    let parameters = parameters.strip_suffix(':').unwrap_or(parameters);
    let trimmed = value.trim();
    let zulu = trimmed.ends_with(['Z', 'z']);
    let bare = trimmed.trim_end_matches(['Z', 'z']);
    let (day, time) = match bare.split_once(['T', 't']) {
        Some((day, time)) => (day, Some(time)),
        None => (bare, None),
    };
    let day: String = day.chars().filter(|character| *character != '-').collect();
    let mut fixed = day.clone();
    if let Some(time) = time {
        let mut digits: String = time.chars().filter(char::is_ascii_digit).collect();
        digits.truncate(6);
        while digits.len() < 6 {
            digits.push('0');
        }
        fixed = format!("{day}T{digits}");
    }
    if zulu {
        fixed.push('Z');
    }
    let mut parameters = parameters.to_owned();
    if time.is_none() && fixed.len() == 8 && !parameters.to_uppercase().contains("VALUE=DATE") {
        parameters.push_str(";VALUE=DATE");
    }
    format!("{parameters}:{fixed}")
}

/// `getSupportedTimezone`: the zone Proton keeps for a TZID as files write them: an IANA name (as Proton keeps it),
/// a Windows or Outlook name ("W. Europe Standard Time", "(UTC+01:00) Amsterdam, Berlin"), or a name that holds one
/// Proton keeps ("/mozilla.org/20050126_1/Europe/Paris").
pub fn supported_zone(tzid: &str) -> Option<String> {
    if let Ok(zone) = TimeZone::get(tzid)
        && let Some(name) = zone.iana_name()
    {
        return Some(proton_zone(name).to_owned());
    }
    let stripped = without_offset(tzid);
    let normalized = stripped.to_lowercase().replace('.', "");
    let numbered = normalized.trim_end_matches(|character: char| character.is_ascii_digit());
    let numbered = if numbered.len() < normalized.len() && numbered.ends_with(char::is_whitespace) {
        Some(numbered.trim_end())
    } else {
        None
    };
    if let Some(zone) = crate::zones::named_zone(&normalized).or_else(|| numbered.and_then(crate::zones::named_zone)) {
        return Some(zone.to_owned());
    }
    let lower = stripped.to_lowercase();
    static OFFERED: OnceLock<Vec<String>> = OnceLock::new();
    OFFERED.get_or_init(crate::zones::offered).iter().find(|zone| lower.contains(&zone.to_lowercase())).cloned()
}

/// A TZID without the offset Outlook writes around it: `(UTC+01:00) Amsterdam` or `Amsterdam (GMT+1)`.
fn without_offset(tzid: &str) -> &str {
    let lower = tzid.to_lowercase();
    if (lower.starts_with("(utc") || lower.starts_with("(gmt"))
        && let Some(end) = tzid.find(") ")
    {
        return &tzid[end + 2..];
    }
    for marker in [" (utc", " (gmt"] {
        if let Some(start) = lower.find(marker)
            && tzid.ends_with(')')
        {
            return &tzid[..start];
        }
    }
    tzid
}

/// The first and last moments Proton keeps an event at (`MINIMUM_DATE_UTC`, `MAXIMUM_DATE_UTC`).
fn in_bounds(at: Timestamp) -> bool {
    let first = Timestamp::UNIX_EPOCH;
    let last = civil::date(2037, 12, 31).to_zoned(TimeZone::UTC).map(|day| day.timestamp()).unwrap_or(Timestamp::MAX);
    at >= first && at <= last
}

/// The moment a start or end is at: a date at midnight UTC, as the web calendar compares them.
fn instant(value: &DateOrDt) -> Option<Timestamp> {
    match value {
        DateOrDt::Date(date) => civil::Date::from(*date).to_zoned(TimeZone::UTC).ok().map(|at| at.timestamp()),
        DateOrDt::DateTime(at) => zoned(at).map(|at| at.timestamp()),
    }
}

fn zoned(at: &DateTime) -> Option<Zoned> {
    let wall = civil::DateTime::from_parts(at.date.into(), at.time.into());
    match &at.form {
        AnyForm::Utc | AnyForm::Local => wall.to_zoned(TimeZone::UTC).ok(),
        AnyForm::Tz(tzid) => TimeZone::get(&tzid.value).ok().and_then(|zone| wall.to_zoned(zone).ok()),
    }
}

/// A moment's wall time in `zone`, written in it (UTC for a zone whose name says UTC, `getDateTimeProperty`).
fn written_in(at: Timestamp, zone: &str) -> Option<DateTime> {
    if zone.to_lowercase().contains("utc") {
        let wall = at.to_zoned(TimeZone::UTC).datetime();
        return Some(DateTime { date: wall.date().into(), time: wall.time().into(), form: AnyForm::Utc });
    }
    let wall = at.to_zoned(TimeZone::get(zone).ok()?).datetime();
    Some(DateTime { date: wall.date().into(), time: wall.time().into(), form: AnyForm::Tz(TzId::from(zone.to_owned())) })
}

/// A wall time kept and named by `zone` (UTC for a zone whose name says UTC).
fn named(date: Date, time: Time, zone: &str) -> DateTime {
    if zone.to_lowercase().contains("utc") {
        return DateTime { date, time, form: AnyForm::Utc };
    }
    DateTime { date, time, form: AnyForm::Tz(TzId::from(zone.to_owned())) }
}

/// `getSupportedDateOrDateTimeProperty`: a date stays one; a UTC time of an event that does not repeat is written in
/// the calendar's zone when the file names one Proton keeps (Google's exports); a time with no zone is read in the
/// calendar's zone, or the guessed one when the file names none; a zone is the one Proton keeps for it.
fn supported_time(value: &DateOrDt, repeating: bool, zones: &Zones) -> Result<DateOrDt, PartError> {
    let DateOrDt::DateTime(at) = value else { return Ok(value.clone()) };
    let written = match &at.form {
        AnyForm::Utc => match (&zones.calendar, repeating) {
            (Some(zone), false) => {
                let moment = instant(value).ok_or(PartError::Validation)?;
                written_in(moment, zone).ok_or(PartError::ZoneUnsupported)?
            }
            _ => at.clone(),
        },
        AnyForm::Local => {
            let zone = match (&zones.calendar, zones.given) {
                (Some(zone), _) => zone.clone(),
                (None, false) => zones.guess.clone(),
                (None, true) => return Err(PartError::CalendarZoneUnsupported),
            };
            named(at.date, at.time, &zone)
        }
        AnyForm::Tz(tzid) => {
            let zone = supported_zone(&tzid.value).ok_or(PartError::ZoneUnsupported)?;
            named(at.date, at.time, &zone)
        }
    };
    Ok(DateOrDt::DateTime(written))
}

/// `getLinkedDateTimeProperty`: `value` written as `start` is, the same moment in its zone, or its day for an all-day
/// start.
fn linked(value: &DateOrDt, start: &DateOrDt) -> Result<DateOrDt, PartError> {
    match (value, start) {
        (DateOrDt::Date(date), DateOrDt::Date(_)) => Ok(DateOrDt::Date(*date)),
        (DateOrDt::DateTime(at), DateOrDt::Date(_)) => Ok(DateOrDt::Date(at.date)),
        (DateOrDt::Date(_), DateOrDt::DateTime(_)) => Err(PartError::AllDayInconsistency),
        (DateOrDt::DateTime(at), DateOrDt::DateTime(start)) => {
            if at.form == start.form {
                return Ok(value.clone());
            }
            let moment = instant(value).ok_or(PartError::UnexpectedFloatingTime)?;
            let zone = match &start.form {
                AnyForm::Utc => "UTC".to_owned(),
                AnyForm::Tz(tzid) => tzid.value.clone(),
                AnyForm::Local => return Err(PartError::UnexpectedFloatingTime),
            };
            written_in(moment, &zone).map(DateOrDt::DateTime).ok_or(PartError::Validation)
        }
    }
}

/// Text cut to Proton's limit, as the web calendar cuts it (`truncate`): `most` UTF-16 units, the last an ellipsis.
fn truncate(text: &str, most: usize) -> String {
    if text.encode_utf16().count() <= most {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut units = 0;
    for character in text.chars() {
        if units + character.len_utf16() > most - 1 {
            break;
        }
        units += character.len_utf16();
        out.push(character);
    }
    out.push('…');
    out
}

/// `truncateMore`: text cut in its middle to `most` characters.
fn truncate_middle(text: &str, most: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= most {
        return text.to_owned();
    }
    let visible = most - 1;
    let start = visible.div_ceil(2);
    let end = visible - start;
    let mut out: String = characters[..start].iter().collect();
    out.push('…');
    out.extend(&characters[characters.len() - end..]);
    out
}

/// The last `most` UTF-16 units of a UID (`getSupportedUID`), which keeps its end.
fn last_units(text: &str, most: usize) -> String {
    let mut units = 0;
    let mut start = text.len();
    for (index, character) in text.char_indices().rev() {
        if units + character.len_utf16() > most {
            break;
        }
        units += character.len_utf16();
        start = index;
    }
    text[start..].to_owned()
}

/// A title, place or notes trimmed and cut to Proton's limit; none when empty.
fn kept_text(text: Option<&Text>, most: usize) -> Option<Text> {
    let text = text?.as_str().trim();
    (!text.is_empty()).then(|| Text::new(truncate(text, most)))
}

/// The hash UID the web calendar gives an event without one, or one from an invitation (`generateVeventHashUID`).
fn hash_uid(event: &VEvent, original: Option<&str>) -> String {
    use sha1::Digest as _;
    let written = match VCalendar::new("-//Cera//import//EN").with_event(event.clone()).validate() {
        mail_ical::ValidatedVCalendar::Clean(calendar) => calendar.to_string(),
        mail_ical::ValidatedVCalendar::Dirty(calendar) => calendar.to_string(),
    };
    let digest = sha1::Sha1::digest(written.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    match original.filter(|original| !original.is_empty()) {
        Some(original) => format!("original-uid-{}-sha1-uid-{hex}", last_units(original, 128)),
        None => format!("sha1-uid-{hex}"),
    }
}

/// `getSupportedEvent` as the import calls it: the event cut down to what Proton keeps, `None` for a repeating event
/// with no occurrence, or why it cannot be imported.
fn supported_event(
    event: VEvent,
    scanned: Option<&Scanned>,
    method: Method,
    zones: &Zones,
    now: Timestamp,
) -> Result<Option<Ready>, PartError> {
    let written = |property: &str| scanned.is_some_and(|scanned| scanned.has(property));
    let Some(start) = event.dtstart.as_ref().map(|start| start.value.clone()) else {
        return Err(if written("DTSTART") { PartError::StartMalformed } else { PartError::StartMissing });
    };
    if event.rrule.is_none() && written("RRULE") {
        return Err(PartError::RuleUnsupported);
    }
    if event.dtend.is_none() && event.duration.is_none() && written("DTEND") {
        return Err(PartError::EndMalformed);
    }
    if event.recurrence_id.is_none() && written("RECURRENCE-ID") {
        return Err(PartError::Validation);
    }
    let original_uid = event.uid.as_ref().map(|uid| uid.value.as_str().to_owned()).filter(|uid| !uid.is_empty());
    let hashed = original_uid.is_none() || method != Method::Publish;
    let uid = if hashed { hash_uid(&event, original_uid.as_deref()) } else { original_uid.clone().unwrap_or_default() };
    let repeating = event.rrule.is_some() || event.recurrence_id.is_some();

    let mut out = VEvent::new(Uid::from(last_units(&uid, MOST_UID)), stamp(event.dtstamp.as_ref(), now));
    let sequence = event.sequence.map_or(0, |sequence| sequence.value) % (1 << 31);
    out.sequence = Some(Sequence::from(sequence));
    out.summary = kept_text(event.summary.as_ref().map(|summary| &summary.value), MOST_TITLE).map(Summary::from);
    out.description =
        kept_text(event.description.as_ref().map(|description| &description.value), MOST_NOTES).map(Description::from);
    out.location = kept_text(event.location.as_ref().map(|location| &location.value), MOST_PLACE).map(Location::from);

    let start = supported_time(&start, repeating, zones)?;
    let start_at = instant(&start).ok_or(PartError::StartMalformed)?;
    if !in_bounds(start_at) {
        return Err(PartError::StartOutOfBounds);
    }
    let all_day = matches!(start, DateOrDt::Date(_));
    out.dtstart = Some(DtStart::from(start.clone()));

    let end = match (&event.dtend, &event.duration) {
        (Some(end), _) => {
            let written_end = end.value.clone();
            let end = supported_time(&written_end, repeating, zones)?;
            let end_at = instant(&end).ok_or(PartError::EndMalformed)?;
            // An all-day end is the day after: a day is taken off before it is compared, unless it is the start.
            let compared = if matches!(written_end, DateOrDt::Date(_)) && end_at != start_at {
                end_at.checked_sub(jiff::SignedDuration::from_hours(24)).map_err(|_| PartError::EndMalformed)?
            } else {
                end_at
            };
            (compared > start_at).then_some(end)
        }
        (None, Some(duration)) => end_from_duration(&start, start_at, duration)?,
        (None, None) => None,
    };
    if let Some(end) = &end {
        if !instant(end).is_some_and(in_bounds) {
            return Err(PartError::EndOutOfBounds);
        }
        if matches!(end, DateOrDt::Date(_)) != all_day {
            return Err(PartError::AllDayInconsistency);
        }
    }
    out.dtend = end.map(DtEnd::from);

    if !event.exdates.is_empty() && event.rrule.is_none() {
        return Err(PartError::RuleMalformed);
    }
    let mut exceptions = Vec::new();
    for exdate in &event.exdates {
        let values: Vec<DateOrDt> = match exdate {
            ExDate::Dates(dates) => dates.iter().map(|date| DateOrDt::Date(*date)).collect(),
            ExDate::DateTimes(form, times) => times
                .iter()
                .map(|(date, time)| DateOrDt::DateTime(DateTime { date: *date, time: *time, form: form.clone() }))
                .collect(),
        };
        for value in values {
            exceptions.push(linked(&supported_time(&value, true, zones)?, &start)?);
        }
    }
    out.exdates = exdates(&exceptions);

    // A changed occurrence given a new UID is an event of its own.
    if let Some(id) = &event.recurrence_id
        && !hashed
    {
        if event.rrule.is_some() {
            return Err(PartError::SingleEditUnsupported);
        }
        out.recurrence_id = Some(RecurrenceId { value: supported_time(&id.value, true, zones)? });
    }

    if let Some(rule) = &event.rrule {
        let mut rule = rule.clone();
        let until = rule.value.until.map(|until| supported_until(until, &start, start_at, &zones.guess)).transpose()?;
        let (until, until_text) = until.unzip();
        rule.value.until = until;
        if !crate::rules::supported(&rule.value, until_text.as_deref()) {
            return Err(PartError::RuleUnsupported);
        }
        if (!rule.value.by_year_day.is_empty() && rule.value.freq != Freq::Yearly)
            || (rule.value.until.is_some() && rule.value.count.is_some())
        {
            return Err(PartError::RuleMalformed);
        }
        // `getHasConsistentRrule`: the rule's first occurrence is the start.
        let mut bare = rule.value.clone();
        bare.count = None;
        bare.until = None;
        let first = VEvent { dtstart: out.dtstart.clone(), rrule: Some(RRule { value: bare }), ..VEvent::default() }
            .occurrences()
            .ok()
            .and_then(|mut occurrences| occurrences.next());
        if first.as_ref().map(Zoned::timestamp) != Some(start_at) && !(all_day && first.is_some_and(|first| first.date() == day_of(start_at))) {
            return Err(PartError::RuleMalformed);
        }
        out.rrule = Some(rule);
        if !has_occurrences(&out, &exceptions) {
            return Ok(None);
        }
    }

    let reminders = (method == Method::Publish).then(|| reminders(&event.alarms, start_at, all_day));
    Ok(Some(Ready { event: out, reminders, all_day, id: String::new() }))
}

fn day_of(at: Timestamp) -> civil::Date {
    at.to_zoned(TimeZone::UTC).date()
}

/// `withSupportedDtstamp`: the stamp in UTC, now when it has none or names a zone Proton does not keep.
fn stamp(stamp: Option<&DtStamp>, now: Timestamp) -> DtStamp {
    let now = || DateTime::try_from(now.to_zoned(TimeZone::UTC)).unwrap_or(DateTime { date: Date::new_unchecked(1970, 1, 1), time: Time::new_unchecked(0, 0, 0), form: AnyForm::Utc });
    let Some(stamp) = stamp else { return DtStamp::from(now()) };
    let at = stamp.value.clone();
    let utc = match &at.form {
        AnyForm::Utc | AnyForm::Local => at,
        AnyForm::Tz(tzid) => match supported_zone(&tzid.value).and_then(|zone| {
            let wall = civil::DateTime::from_parts(at.date.into(), at.time.into());
            wall.to_zoned(TimeZone::get(&zone).ok()?).ok()
        }) {
            Some(zoned) => DateTime::try_from(zoned.with_time_zone(TimeZone::UTC)).unwrap_or_else(|_| now()),
            None => now(),
        },
    };
    DtStamp::from(DateTime { form: AnyForm::Utc, ..utc })
}

/// `getDtendPropertyFromDuration`: an end from a DURATION, none when it ends as it starts (or a day after, all day).
fn end_from_duration(start: &DateOrDt, start_at: Timestamp, duration: &mail_ical::Duration) -> Result<Option<DateOrDt>, PartError> {
    let span = crate::recurrence::span_of(duration);
    let relative = jiff::SpanRelativeTo::days_are_24_hours();
    let seconds = span.total((jiff::Unit::Second, relative)).map_err(|_| PartError::EndMalformed)?;
    match start {
        DateOrDt::Date(date) => {
            if seconds <= 86_400.0 {
                return Ok(None);
            }
            let midnight = civil::Date::from(*date).to_datetime(civil::Time::midnight());
            let end = midnight.checked_add(span).map_err(|_| PartError::EndMalformed)?;
            let day = if end.time() == civil::Time::midnight() { end.date() } else { end.date().tomorrow().map_err(|_| PartError::EndMalformed)? };
            Ok(Some(DateOrDt::Date(day.into())))
        }
        DateOrDt::DateTime(at) => {
            if seconds <= 0.0 {
                return Ok(None);
            }
            let zone = match &at.form {
                AnyForm::Tz(tzid) => tzid.value.clone(),
                _ => "UTC".to_owned(),
            };
            let tz = TimeZone::get(&zone).map_err(|_| PartError::ZoneUnsupported)?;
            let end = start_at.to_zoned(tz).checked_add(span).map_err(|_| PartError::EndMalformed)?;
            written_in(end.timestamp(), &zone).map(|end| Some(DateOrDt::DateTime(end))).ok_or(PartError::EndMalformed)
        }
    }
}

/// `getSupportedUntil`: an all-day event's UNTIL as a date, a timed one's as the end of its day in the event's zone in
/// UTC, never before the start. Gives it with its text as an RRULE writes it.
fn supported_until(
    until: DateOrDt<UtcOrLocalForm>,
    start: &DateOrDt,
    start_at: Timestamp,
    guess: &str,
) -> Result<(DateOrDt<UtcOrLocalForm>, String), PartError> {
    let (date, time, utc) = match until {
        DateOrDt::Date(date) => (date, Time::new_unchecked(0, 0, 0), false),
        DateOrDt::DateTime(at) => (at.date, at.time, at.form == UtcOrLocalForm::Utc),
    };
    let fields = civil::DateTime::from_parts(date.into(), time.into());
    match start {
        DateOrDt::Date(first) => {
            let day = if utc {
                let zone = TimeZone::get(guess).unwrap_or(TimeZone::UTC);
                fields.to_zoned(TimeZone::UTC).map_err(|_| PartError::RuleMalformed)?.with_time_zone(zone).date()
            } else {
                fields.date()
            };
            let day = day.max(civil::Date::from(*first));
            Ok((DateOrDt::Date(day.into()), day.strftime("%Y%m%d").to_string()))
        }
        DateOrDt::DateTime(at) => {
            let zone = match &at.form {
                AnyForm::Tz(tzid) => TimeZone::get(&tzid.value).unwrap_or(TimeZone::UTC),
                _ => TimeZone::UTC,
            };
            let moment = fields.to_zoned(TimeZone::UTC).map_err(|_| PartError::RuleMalformed)?.timestamp().max(start_at);
            let day = moment.to_zoned(zone.clone()).date();
            let end = day.at(23, 59, 59, 0).to_zoned(zone).map_err(|_| PartError::RuleMalformed)?.with_time_zone(TimeZone::UTC);
            let written = mail_ical::DateTime { date: end.date().into(), time: end.time().into(), form: UtcOrLocalForm::Utc };
            Ok((DateOrDt::DateTime(written), end.strftime("%Y%m%dT%H%M%SZ").to_string()))
        }
    }
}

/// The exceptions as EXDATE lines, one value to a line as the web calendar writes them (`vcalParse.ts` forces an
/// `EXDATE` list into one property per value): Proton refuses a line of several date-times ("Invalid event data
/// (Date-time must be localized)", seen on 2026-12-29), though RFC 5545 allows it.
fn exdates(exceptions: &[DateOrDt]) -> Vec<ExDate> {
    exceptions
        .iter()
        .map(|value| match value {
            DateOrDt::Date(date) => ExDate::Dates(vec![*date]),
            DateOrDt::DateTime(at) => ExDate::DateTimes(at.form.clone(), vec![(at.date, at.time)]),
        })
        .collect()
}

/// `getHasOccurrences`: whether a repeating event has an occurrence its exceptions leave.
fn has_occurrences(event: &VEvent, exceptions: &[DateOrDt]) -> bool {
    let excluded: Vec<Timestamp> = exceptions.iter().filter_map(instant).collect();
    let Ok(occurrences) = event.occurrences() else { return false };
    // A rule Proton keeps counts at most 49, or ends by 2038: the first left is found long before this.
    occurrences.take(100_000).any(|occurrence| {
        let at = match event.dtstart.as_ref().map(|start| &start.value) {
            Some(DateOrDt::Date(_)) => occurrence.date().to_zoned(TimeZone::UTC).map(|at| at.timestamp()).unwrap_or(occurrence.timestamp()),
            _ => occurrence.timestamp(),
        };
        !excluded.contains(&at)
    })
}

/// A trigger as weeks, days, hours and minutes, and whether it is before the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lapse {
    before: bool,
    weeks: u64,
    days: u64,
    hours: u64,
    minutes: u64,
}

impl Lapse {
    fn total_minutes(self) -> u64 {
        ((self.weeks * 7 + self.days) * 24 + self.hours) * 60 + self.minutes
    }

    /// `normalizeRelativeTrigger`.
    fn normalized(self, all_day: bool) -> Self {
        if all_day {
            let midnight = self.hours == 0 && self.minutes == 0;
            let keep_weeks = if !self.before || midnight { self.days == 0 } else { self.days == 6 };
            return if keep_weeks { self } else { Self { weeks: 0, days: self.days + 7 * self.weeks, ..self } };
        }
        if [self.weeks, self.days, self.hours, self.minutes].iter().filter(|part| **part != 0).count() <= 1 {
            return self;
        }
        let empty = Self { before: self.before, weeks: 0, days: 0, hours: 0, minutes: 0 };
        let minutes = self.total_minutes();
        if !minutes.is_multiple_of(60) {
            return Self { minutes, ..empty };
        }
        let hours = minutes / 60;
        if !hours.is_multiple_of(24) {
            return Self { hours, ..empty };
        }
        let days = hours / 24;
        if !days.is_multiple_of(7) {
            return Self { days, ..empty };
        }
        Self { weeks: days / 7, ..empty }
    }

    /// The trigger as ical.js writes a duration (`toTriggerString`).
    fn text(self) -> String {
        if self.total_minutes() == 0 {
            return "PT0S".to_owned();
        }
        let mut out = String::from(if self.before { "-P" } else { "P" });
        if self.weeks != 0 {
            out.push_str(&format!("{}W", self.weeks));
        }
        if self.days != 0 {
            out.push_str(&format!("{}D", self.days));
        }
        if self.hours != 0 || self.minutes != 0 {
            out.push('T');
            if self.hours != 0 {
                out.push_str(&format!("{}H", self.hours));
            }
            if self.minutes != 0 {
                out.push_str(&format!("{}M", self.minutes));
            }
        }
        out
    }
}

/// `getSupportedAlarms`: the event's reminders Proton keeps (by email, and the trigger), the first ten, without
/// repeats: one after the event's end, after its start, or beyond Proton's limits is dropped.
fn reminders(alarms: &[VAlarm], start_at: Timestamp, all_day: bool) -> Vec<(bool, String)> {
    let mut kept: Vec<(bool, Lapse)> = Vec::new();
    for alarm in alarms {
        let by_email = matches!(alarm, VAlarm::Email(_));
        let lapse = match alarm.trigger() {
            Trigger::Relative(TriggerEdge::End, _) => continue,
            Trigger::Relative(TriggerEdge::Start, duration) => {
                let (weeks, days, hours, minutes) = match duration.amount {
                    DurationAmount::Week(week) => (week.weeks, 0, 0, 0),
                    DurationAmount::Date(date) => (0, date.days, date.time.hours, date.time.minutes),
                    DurationAmount::Time(time) => (0, 0, time.hours, time.minutes),
                };
                let before = duration.sign == Sign::Neg;
                Lapse { before, weeks: weeks.into(), days: days.into(), hours: hours.into(), minutes: minutes.into() }
            }
            Trigger::Absolute(at) => {
                let wall = civil::DateTime::from_parts(at.date.into(), at.time.into());
                let Ok(at) = wall.to_zoned(TimeZone::UTC) else { continue };
                let minutes = (start_at.as_second() - at.timestamp().as_second()) / 60;
                let lapse = minutes.unsigned_abs();
                Lapse {
                    before: minutes >= 0,
                    weeks: lapse / (7 * 24 * 60),
                    days: lapse % (7 * 24 * 60) / (24 * 60),
                    hours: lapse % (24 * 60) / 60,
                    minutes: lapse % 60,
                }
            }
        };
        let lapse = lapse.normalized(all_day);
        let after = !lapse.before && if all_day { lapse.weeks * 7 + lapse.days >= 1 } else { lapse.total_minutes() != 0 };
        if after || lapse.minutes > 9999 || lapse.hours > 999 || lapse.days > 6999 || lapse.weeks > 999 {
            continue;
        }
        kept.push((by_email, lapse));
    }
    kept.truncate(MOST_REMINDERS);
    let mut out: Vec<(bool, String)> = Vec::new();
    let mut seen: Vec<(bool, bool, u64)> = Vec::new();
    for (by_email, lapse) in kept {
        let key = (by_email, lapse.before || lapse.total_minutes() == 0, lapse.total_minutes());
        if !seen.contains(&key) {
            seen.push(key);
            out.push((by_email, lapse.text()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Timestamp {
        "2026-12-28T10:00:00Z".parse().expect("a moment")
    }

    fn file(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\n{body}END:VCALENDAR\r\n")
    }

    fn read(body: &str) -> Prepared {
        prepare("work.ics", file(body).as_bytes(), "Europe/Copenhagen", now()).expect("read")
    }

    fn line(ready: &Ready, property: &str) -> Option<String> {
        let written = match VCalendar::new("-//t//EN").with_event(ready.event.clone()).validate() {
            mail_ical::ValidatedVCalendar::Clean(calendar) => calendar.to_string(),
            mail_ical::ValidatedVCalendar::Dirty(calendar) => calendar.to_string(),
        };
        written.lines().find(|line| line.starts_with(property)).map(str::to_owned)
    }

    #[test]
    fn a_file_is_refused_in_the_web_calendars_words() {
        assert_eq!(
            prepare("work.txt", b"x", "UTC", now()).unwrap_err().to_string(),
            "An error occurred uploading your file \"work.txt\". Only ICS file formats are allowed."
        );
        assert_eq!(prepare("work.ics", b"  ", "UTC", now()).unwrap_err(), FileError::Empty("work.ics".to_owned()));
        let big = vec![b'a'; MOST_BYTES + 1];
        assert!(matches!(prepare("work.ics", &big, "UTC", now()), Err(FileError::TooBig(_))));
        assert!(matches!(prepare("a.ics", file("METHOD:FOO\r\nBEGIN:VEVENT\r\nEND:VEVENT\r\n").as_bytes(), "UTC", now()), Err(FileError::InvalidMethod(_))));
        assert!(matches!(prepare("a.ics", file("").as_bytes(), "UTC", now()), Err(FileError::NoEvents(_))));
    }

    #[test]
    fn a_trigger_marked_as_a_duration_keeps_its_reminder() {
        // As Thunderbird writes every reminder; Proton's reader alone would drop it.
        let prepared = read(
            "BEGIN:VEVENT\r\nUID:tb@x\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T100000Z\r\nDTEND:20261229T110000Z\r\n\
             SUMMARY:Planning\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER;VALUE=DURATION:-PT15M\r\nEND:VALARM\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER;RELATED=START;value=duration:-P1D\r\nEND:VALARM\r\nEND:VEVENT\r\n",
        );
        assert_eq!(prepared.events[0].reminders, Some(vec![(false, "-PT15M".to_owned()), (false, "-P1D".to_owned())]));
        assert_eq!(duration_unmarked("TRIGGER;VALUE=DATE-TIME:20261229T090000Z".to_owned(), "TRIGGER"), "TRIGGER;VALUE=DATE-TIME:20261229T090000Z");
    }

    #[test]
    fn an_event_keeps_only_what_proton_keeps() {
        let prepared = read(
            "BEGIN:VEVENT\r\nUID:one@x\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=Europe/Berlin:20261229T100000\r\n\
             DTEND;TZID=Europe/Berlin:20261229T110000\r\nSUMMARY:  Lunch  \r\nATTENDEE:mailto:a@x\r\nSTATUS:TENTATIVE\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER:-PT1H30M\r\nEND:VALARM\r\nEND:VEVENT\r\n",
        );
        assert_eq!(prepared.events.len(), 1);
        let ready = &prepared.events[0];
        assert_eq!(ready.event.summary.as_ref().map(|summary| summary.value.as_str()), Some("Lunch"));
        assert!(ready.event.attendees.is_empty() && ready.event.status.is_none());
        assert_eq!(ready.event.sequence, Some(Sequence::from(0)));
        assert_eq!(line(ready, "DTSTART").as_deref(), Some("DTSTART;TZID=Europe/Berlin:20261229T100000"));
        assert_eq!(ready.reminders, Some(vec![(false, "-PT90M".to_owned())]), "one unit for a timed event");
    }

    #[test]
    fn times_are_read_in_the_zones_the_web_calendar_reads_them() {
        // Floating, with no calendar zone: the person's zone.
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T100000\r\nEND:VEVENT\r\n");
        assert_eq!(line(&prepared.events[0], "DTSTART").as_deref(), Some("DTSTART;TZID=Europe/Copenhagen:20261229T100000"));
        // UTC in a file that names its zone (Google's): written in that zone.
        let prepared = read("X-WR-TIMEZONE:America/New_York\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T150000Z\r\nEND:VEVENT\r\n");
        assert_eq!(line(&prepared.events[0], "DTSTART").as_deref(), Some("DTSTART;TZID=America/New_York:20261229T100000"));
        // A Windows name.
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=W. Europe Standard Time:20261229T100000\r\nEND:VEVENT\r\n");
        assert!(line(&prepared.events[0], "DTSTART").is_some_and(|line| line.contains("TZID=Europe/")), "{prepared:?}");
        // A zone no one keeps.
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=Mars/Olympus:20261229T100000\r\nEND:VEVENT\r\n");
        assert_eq!(prepared.problems[0].text(), "Event a: Time zone not supported");
    }

    #[test]
    fn an_all_day_end_a_day_later_is_left_out() {
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;VALUE=DATE:20261229\r\nDTEND;VALUE=DATE:20261230\r\nEND:VEVENT\r\n");
        assert!(prepared.events[0].all_day && prepared.events[0].event.dtend.is_none());
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;VALUE=DATE:20261229\r\nDTEND;VALUE=DATE:20261231\r\nEND:VEVENT\r\n");
        assert!(prepared.events[0].event.dtend.is_some());
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T100000Z\r\nDURATION:PT45M\r\nEND:VEVENT\r\n");
        assert_eq!(line(&prepared.events[0], "DTEND").as_deref(), Some("DTEND:20261229T104500Z"));
    }

    #[test]
    fn parts_that_are_not_events_are_named() {
        let prepared = read(
            "BEGIN:VTODO\r\nUID:todo-1\r\nEND:VTODO\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nSUMMARY:No start\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:b\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T100000Z\r\nRRULE:FREQ=HOURLY\r\nEND:VEVENT\r\n",
        );
        let rows: Vec<String> = prepared.problems.iter().map(Problem::text).collect();
        assert_eq!(rows, ["Element todo-1: To-do entry", "Event a: Missing start time", "Event b: Recurring rule not supported"]);
        assert_eq!(prepared.partial_question(), Some(("Import failed", "No event can be imported. Expand for details.".to_owned())));
    }

    #[test]
    fn an_invitation_is_asked_about_and_takes_a_new_uid() {
        let prepared = read("METHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T100000Z\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n");
        let (title, words) = prepared.invitation_question().expect("asked");
        assert_eq!(title, "Import as simple event?");
        assert!(words.starts_with("This file contains an event invitation: Imported invitations appear"));
        let uid = prepared.events[0].event.uid.as_ref().map(|uid| uid.value.as_str().to_owned()).unwrap_or_default();
        assert!(uid.starts_with("original-uid-a-sha1-uid-"), "{uid}");
        assert_eq!(prepared.events[0].reminders, None, "the calendar's own reminders, not the file's");
    }

    #[test]
    fn a_rule_with_no_occurrence_is_counted_not_sent() {
        let prepared = read("BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261229T100000Z\r\nRRULE:FREQ=DAILY;COUNT=1\r\nEXDATE:20261229T100000Z\r\nEND:VEVENT\r\n");
        assert_eq!((prepared.events.len(), prepared.hidden, prepared.to_import()), (0, 1, 1));
    }

    #[test]
    fn each_exception_is_a_line_of_its_own_as_the_web_calendar_writes_it() {
        let prepared = read(
            "BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20270111T080000Z\r\nRRULE:FREQ=WEEKLY;COUNT=8\r\n\
             EXDATE:20270125T080000Z,20270201T080000Z\r\nEXDATE:20270208T080000Z\r\nEND:VEVENT\r\n",
        );
        assert_eq!(prepared.events[0].event.exdates.len(), 3);
        assert!(prepared.events[0].event.exdates.iter().all(|exdate| match exdate {
            ExDate::Dates(dates) => dates.len() == 1,
            ExDate::DateTimes(_, times) => times.len() == 1,
        }));
    }

    #[test]
    fn a_changed_occurrence_waits_for_its_series() {
        let prepared = read(
            "BEGIN:VEVENT\r\nUID:s\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=Europe/Paris:20261229T100000\r\nRRULE:FREQ=DAILY;COUNT=5\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:s\r\nDTSTAMP:20261201T000000Z\r\nRECURRENCE-ID:20261230T090000Z\r\nDTSTART:20261230T120000Z\r\nEND:VEVENT\r\n",
        );
        assert_eq!((prepared.events.len(), prepared.edits.len()), (1, 1));
        let mut edit = prepared.edits[0].event.clone();
        link_edit(&mut edit, &prepared.events[0].event).expect("linked");
        let ready = Ready { event: edit, ..prepared.edits[0].clone() };
        assert_eq!(line(&ready, "RECURRENCE-ID").as_deref(), Some("RECURRENCE-ID;TZID=Europe/Paris:20261230T100000"));
    }

    #[test]
    fn a_file_without_its_calendar_lines_is_read() {
        let text = "BEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:2026-12-01T00:00:00Z\r\nDTSTART:2026-12-29\r\nEND:VEVENT\r\n";
        let prepared = prepare("a.ics", text.as_bytes(), "UTC", now()).expect("read");
        assert!(prepared.events[0].all_day);
    }

    #[test]
    fn words_are_cut_as_the_web_calendar_cuts_them() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate_middle("abcdefghij", 5), "ab…ij");
        assert_eq!(last_units("abcdef", 3), "def");
        assert_eq!(summary(3, 4).0, "An error occurred while encrypting and adding your events. 3 out of 4 events successfully imported.");
        assert_eq!(summary(1, 1).2.as_deref(), Some("1/1 event encrypted and added to your calendar"));
    }

    #[test]
    fn outlooks_zone_names_are_read() {
        assert_eq!(supported_zone("Europe/Copenhagen").as_deref(), Some("Europe/Copenhagen"));
        assert_eq!(supported_zone("Etc/UTC").as_deref(), Some("UTC"));
        assert!(supported_zone("(UTC+01:00) Amsterdam, Berlin, Bern, Rome, Stockholm, Vienna").is_some());
        assert_eq!(supported_zone("/mozilla.org/20050126_1/Europe/Paris").as_deref(), Some("Europe/Paris"));
        assert_eq!(supported_zone("Mars/Olympus"), None);
    }
}
