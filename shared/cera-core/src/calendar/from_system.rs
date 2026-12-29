//! Calendars into Proton from the system's own (ROADMAP.md, 6H; ARCHITECTURE.md, "Calendars in from the system";
//! DESIGN.md, "Calendars from the system"; the rules for recurring events, `docs/design/system-calendars.md`): one way,
//! the system's calendar the truth for what it holds, opt-in per calendar, into one calendar of one account. The
//! platform reads the calendar (Evolution Data Server on GNOME, `cera_linux::eds_calendars`) and hands its events here
//! as iCalendar text; this decides what Proton is asked, and asks it.
//!
//! **A series is the unit** (rule 1): everything of one system UID, the series and its changed occurrences, is one
//! series in Proton under one mark, the UID `cera-system-<calendar>-<event>` (two tags of SHA-256 that say nothing of
//! either). Its parts are made and changed by the import's request (`importing::Sender`, `PUT events/sync` with
//! `IsImport`, ten to a request, the series before their changed occurrences, `Overwrite` so Proton puts a part in place
//! of the one with its UID: a run stopped before its record is put in place of on the next run, never made twice), and
//! deleted ten to a request. Only events with the calendar's mark are read, changed or deleted.
//!
//! **What was last in step** is the record in the account's own store (`cera_calendars_from_system`): per series a key
//! of the system's series as last written and, per part, its Proton ID, a key of what was written and Proton's
//! `ModifyTime`. A run compares, asking Proton nothing, and asks only for what changed.
//!
//! **The guards**, each rule of the design note: an empty or unreadable calendar stops the run; a change made in
//! Proton to any part of a series is a conflict for the series (rules 2 and 8); a series changed on the system is sent
//! whole, one occurrence changed alone (rules 3 and 4); an occurrence deleted becomes an `EXDATE` and counts as a
//! deletion (rule 5); more than [`LARGE_DELETION`] at once wait for the person; whatever is replaced or deleted is
//! backed up first, an `.ics` of the series as Proton had it in `system-calendars/backups` (rule 6); "this and
//! following" is Proton's own split (rule 7); what Proton cannot hold is named (rule 10); with the record lost only
//! adds (rule 11); a part that cannot be read holds its series back (rule 12).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cera_calendar::import::{self as reading, Ready};
use cera_calendar::recurrence::{Moment, Recurrence};
use jiff::tz::TimeZone;
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent};
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_ical as ical;
use mail_stash::params;
use mail_stash::stash::{StashError, Tether};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::edit::{folded, ics};
use super::exporting::{alarms, vevent_with};
use super::importing::{AT_ONCE, ImportProgress, PAUSE, Sender};
use super::{Keys, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// Deletions a run makes without asking (a series, or one occurrence): more at once wait for the person.
pub const LARGE_DELETION: usize = 5;

/// The time between two of a sync's requests, as the import's.
pub const SYNC_GAP: Duration = PAUSE;

/// The start of every UID the sync gives an event in Proton.
pub const MARK: &str = "cera-system-";

/// The folder, in Cera's data folder, where the backups of what goes are written.
pub const BACKUPS: &str = "system-calendars/backups";

/// A calendar of this computer's the person chose to sync into a calendar of the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenCalendar {
    /// The system's ID of the calendar (EDS's source UID).
    pub id: String,
    /// Its name as last seen, for Preferences to say while the system is not there.
    pub name: String,
    /// The Proton calendar it syncs into.
    pub calendar_id: String,
    /// When a run last finished, in seconds since 1970.
    pub synced_at: Option<i64>,
    /// How many of its events (a series counting once) are in step in Proton.
    pub in_step: usize,
}

/// Why a series is held back as a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    /// A part changed, made or deleted in Proton since the sync wrote it (or, with the record lost, different there).
    EditedInProton,
    /// Deleted in Proton, still in the system's calendar.
    DeletedInProton,
    /// Deleted in the system's calendar, changed in Proton since.
    DeletedInSystem,
}

impl ConflictKind {
    /// What a window says of it.
    pub fn words(self) -> &'static str {
        match self {
            Self::EditedInProton => "Changed in Proton since it was copied",
            Self::DeletedInProton => "Deleted in Proton, still in this calendar",
            Self::DeletedInSystem => "Deleted from this calendar, changed in Proton since",
        }
    }
}

/// A series the sync holds back until the person chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The system's UID of the series.
    pub series: String,
    pub name: String,
    pub kind: ConflictKind,
    /// The parts that differ, in words ("the series", "the occurrence of 5 January 2027").
    pub parts: Vec<String>,
    /// The key of the system's series now (empty when it is gone from the system).
    system_key: String,
    /// Proton's parts now.
    proton: Vec<PartKept>,
    /// Whether it repeats: an event that does not is never named "the series".
    repeats: bool,
}

impl Conflict {
    /// What happened and to which parts: "Changed in Proton since it was copied: the occurrence of 5 January 2027".
    pub fn words(&self) -> String {
        if self.parts.is_empty() || (!self.repeats && self.parts.iter().all(|part| part == "the series")) {
            return self.kind.words().to_owned();
        }
        format!("{}: {}", self.kind.words(), self.parts.join(", "))
    }
}

/// Which side a conflict takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The system's: the next run writes it to Proton (or deletes Proton's copy, backed up first).
    System,
    /// Proton's: kept as it is; the system's series is written again only once it changes there.
    Proton,
}

/// Why a run stopped before it was through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The calendar is not chosen for the account.
    NotChosen,
    /// The calendar shows no events: nothing in Proton was deleted.
    Empty,
    /// The calendar could not be read (the system's store not there, the calendar removed), in words.
    Unreadable(String),
    /// The Proton calendar it syncs into is gone, or may no longer be written to.
    NoCalendar,
    /// Proton could not be asked (offline, the request guard, a refusal), in words.
    Proton(String),
}

impl Stop {
    pub fn words(&self) -> String {
        match self {
            Self::NotChosen => "This calendar is not synced into this account".to_owned(),
            Self::Empty => "The calendar shows no events, so nothing was changed in Proton".to_owned(),
            Self::Unreadable(why) => format!("The calendar could not be read: {why}"),
            Self::NoCalendar => "The Proton calendar it syncs into is gone or read-only, so nothing was changed".to_owned(),
            Self::Proton(why) => format!("Stopped: {why}. The rest is synced next time"),
        }
    }
}

/// What a run did, and what it holds back.
#[derive(Debug, Default)]
pub struct Synced {
    /// Events made (a series counting once).
    pub made: usize,
    pub changed: usize,
    /// Deletions: whole events and single occurrences.
    pub deleted: usize,
    /// Events in step already, nothing asked for them.
    pub unchanged: usize,
    /// Events not copied, or not in full, by name, with why.
    pub skipped: Vec<(String, String)>,
    pub conflicts: Vec<Conflict>,
    /// Events whose deletions wait for the person (more than [`LARGE_DELETION`] at once): the system's UIDs, names
    /// and how many deletions each.
    pub held: Vec<(String, String, usize)>,
    pub stopped: Option<Stop>,
    /// The backup written of what was replaced or deleted.
    pub backup: Option<PathBuf>,
    /// Requests made of Proton.
    pub asked: usize,
}

impl Synced {
    /// One line for Preferences: what was done, or why not.
    pub fn line(&self) -> String {
        if let Some(stop) = &self.stopped {
            return stop.words();
        }
        let count = |n: usize| if n == 1 { "1 event".to_owned() } else { format!("{n} events") };
        let mut parts = Vec::new();
        if self.made > 0 {
            parts.push(format!("{} added", count(self.made)));
        }
        if self.changed > 0 {
            parts.push(format!("{} changed", count(self.changed)));
        }
        if self.deleted > 0 {
            parts.push(if self.deleted == 1 { "1 deletion".to_owned() } else { format!("{} deletions", self.deleted) });
        }
        // Not "in step" while something waits for the person.
        let waiting = self.held_deletions();
        if waiting > 0 {
            parts.push(if waiting == 1 { "1 deletion waits for you".to_owned() } else { format!("{waiting} deletions wait for you") });
        }
        if !self.conflicts.is_empty() {
            parts.push(if self.conflicts.len() == 1 { "1 to choose".to_owned() } else { format!("{} to choose", self.conflicts.len()) });
        }
        if parts.is_empty() { format!("In step: {}", count(self.unchanged)) } else { parts.join(", ") }
    }

    /// How many deletions wait for the person.
    pub fn held_deletions(&self) -> usize {
        self.held.iter().map(|(_, _, count)| count).sum()
    }
}

/// A tag of `text` that says nothing of it: the first 16 hex digits of its SHA-256.
fn tag(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))[..16].to_owned()
}

/// The start of the UIDs in Proton of the system calendar `source`'s events.
fn source_mark(source: &str) -> String {
    format!("{MARK}{}-", tag(source))
}

/// The UID in Proton of the system series `uid` of the calendar `source`. A series split off another, Proton's way
/// (`<uid>_R<date>`, which Google's and CalDAV's calendars write too, and Cera writes for a split it makes, rule 7),
/// keeps the mark of the series it was split from with the same suffix, as the web calendar's `getFutureRecurrenceUID`.
pub fn proton_uid(source: &str, uid: &str) -> String {
    match split_suffix(uid) {
        Some((base, offset)) => format!("{}{}_{offset}", source_mark(source), tag(base)),
        None => format!("{}{}", source_mark(source), tag(uid)),
    }
}

/// `uid`'s series and Proton's split suffix (`R20270111` or `R20270111T090000`), when it ends with one.
fn split_suffix(uid: &str) -> Option<(&str, &str)> {
    let at = uid.rfind("_R")?;
    let (base, offset) = (&uid[..at], &uid[at + 1..]);
    let digits = &offset[1..];
    let is_date = |text: &str| text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_digit());
    let ok = match digits.split_once('T') {
        Some((date, time)) => is_date(date) && time.len() == 6 && time.bytes().all(|byte| byte.is_ascii_digit()),
        None => is_date(digits),
    };
    (ok && !base.is_empty()).then_some((base, offset))
}

// ---------------------------------------------------------------------------------------------------------------
// The system's events, as text.

/// One VEVENT of the system's: its property lines unfolded, and its alarms, each its lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Component {
    lines: Vec<String>,
    alarms: Vec<Vec<String>>,
}

/// A property line's name, upper case.
fn name_of(line: &str) -> String {
    line.split([';', ':']).next().unwrap_or_default().trim().to_ascii_uppercase()
}

/// Where a property line's value starts: after the first colon outside a quoted parameter.
fn value_start(line: &str) -> Option<usize> {
    let mut quoted = false;
    for (at, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some(at),
            _ => {}
        }
    }
    None
}

fn value_of(line: &str) -> &str {
    value_start(line).map_or("", |at| &line[at + 1..])
}

/// A property line's parameters, as written (`TZID=Europe/Paris`), without its name and value.
fn params_of(line: &str) -> Vec<String> {
    let head = value_start(line).map_or(line, |at| &line[..at]);
    head.split(';').skip(1).map(str::to_owned).collect()
}

impl Component {
    fn get(&self, name: &str) -> Option<&str> {
        self.lines.iter().find(|line| name_of(line) == name).map(String::as_str)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.get(name).map(|line| value_of(line).trim())
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    fn uid(&self) -> Option<&str> {
        self.value("UID").filter(|uid| !uid.is_empty())
    }

    fn set(&mut self, name: &str, line: String) {
        match self.lines.iter().position(|each| name_of(each) == name) {
            Some(at) => self.lines[at] = line,
            None => self.lines.push(line),
        }
    }

    fn remove(&mut self, name: &str) {
        self.lines.retain(|line| name_of(line) != name);
    }

    fn summary(&self) -> String {
        self.value("SUMMARY").map(|text| text.replace("\\,", ",").replace("\\;", ";").replace("\\n", " ")).unwrap_or_default()
    }

    /// The component as a VEVENT, folded.
    fn text(&self) -> String {
        let mut out = String::from("BEGIN:VEVENT\r\n");
        for line in &self.lines {
            out.push_str(&folded(line));
        }
        for alarm in &self.alarms {
            out.push_str("BEGIN:VALARM\r\n");
            for line in alarm {
                out.push_str(&folded(line));
            }
            out.push_str("END:VALARM\r\n");
        }
        out.push_str("END:VEVENT\r\n");
        out
    }
}

/// The VEVENTs among `texts`, each an iCalendar text as the system gives it (one VEVENT, or a calendar of several),
/// with libical's old zone prefixes taken off (`/freeassociation.sourceforge.net/Europe/Paris`).
fn components_of(texts: &[String]) -> Vec<Component> {
    let mut found = Vec::new();
    for text in texts {
        let text = text.replace("/freeassociation.sourceforge.net/Tzfile/", "").replace("/freeassociation.sourceforge.net/", "");
        let mut lines: Vec<String> = Vec::new();
        for raw in text.split('\n') {
            let raw = raw.strip_suffix('\r').unwrap_or(raw);
            if (raw.starts_with(' ') || raw.starts_with('\t')) && !lines.is_empty() {
                if let Some(last) = lines.last_mut() {
                    last.push_str(&raw[1..]);
                }
            } else if !raw.trim().is_empty() {
                lines.push(raw.to_owned());
            }
        }
        let mut current: Option<Component> = None;
        let mut alarm: Option<Vec<String>> = None;
        let mut other = 0usize;
        for line in lines {
            let upper = line.trim().to_ascii_uppercase();
            if other > 0 {
                if upper.starts_with("BEGIN:") {
                    other += 1;
                } else if upper.starts_with("END:") {
                    other -= 1;
                }
                continue;
            }
            match upper.as_str() {
                "BEGIN:VEVENT" => current = Some(Component::default()),
                "END:VEVENT" => found.extend(current.take()),
                "BEGIN:VALARM" if current.is_some() => alarm = Some(Vec::new()),
                "END:VALARM" => {
                    if let (Some(component), Some(done)) = (current.as_mut(), alarm.take()) {
                        component.alarms.push(done);
                    }
                }
                _ if upper.starts_with("BEGIN:") && current.is_some() => other = 1,
                _ => {
                    if let Some(lines) = alarm.as_mut() {
                        lines.push(line);
                    } else if let Some(component) = current.as_mut() {
                        component.lines.push(line);
                    }
                }
            }
        }
    }
    found
}

/// What says nothing of an event itself, left out of its key.
fn uncounted(name: &str) -> bool {
    matches!(name, "DTSTAMP" | "LAST-MODIFIED" | "CREATED" | "SEQUENCE") || name.starts_with("X-EVOLUTION-") || name.starts_with("X-LIC-")
}

/// A key of a system series as it is written (rule 9): every component's lines but the uncounted, sorted, so a new zone
/// database or the computer's zone changing is never taken for a change.
fn system_key(components: &[Component]) -> String {
    let mut each: Vec<String> = components
        .iter()
        .map(|component| {
            let mut lines: Vec<&str> = component.lines.iter().map(String::as_str).filter(|line| !uncounted(&name_of(line))).collect();
            lines.sort_unstable();
            let mut alarms: Vec<String> = component.alarms.iter().map(|alarm| {
                let mut lines = alarm.clone();
                lines.sort();
                lines.join("\n")
            }).collect();
            alarms.sort();
            format!("{}\n{}", lines.join("\n"), alarms.join("\n--\n"))
        })
        .collect();
    each.sort();
    hex::encode(Sha256::digest(each.join("\n==\n").as_bytes()))
}

/// One series of the system's, ready to be read as the import reads a file: its components under their UID.
#[derive(Clone, Debug)]
struct SystemSeries {
    uid: String,
    components: Vec<Component>,
    /// The key of the series as the system wrote it.
    key: String,
    /// What it holds that Proton cannot, said under "Events not copied" (rule 10).
    notes: Vec<String>,
    /// Why it cannot be copied at all, if it cannot.
    refused: Option<String>,
}

/// The system's events in series (rule 1): by UID, a changed occurrence cancelled made the series' `EXDATE` (rule 5),
/// a change to "this and following" made Proton's split (rule 7), and a changed occurrence with no series an event of
/// its own (rule 10).
fn series_of(components: Vec<Component>, floating: &TimeZone) -> (Vec<SystemSeries>, Vec<(String, String)>) {
    let mut by_uid: BTreeMap<String, Vec<Component>> = BTreeMap::new();
    let mut unnamed = Vec::new();
    for component in components {
        match component.uid().map(str::to_owned) {
            Some(uid) => by_uid.entry(uid).or_default().push(component),
            None => unnamed.push((component.summary(), "it has no UID, so it cannot be known again".to_owned())),
        }
    }
    let mut out = Vec::new();
    for (uid, components) in by_uid {
        let key = system_key(&components);
        let (masters, mut edits): (Vec<Component>, Vec<Component>) = components.into_iter().partition(|component| !component.has("RECURRENCE-ID"));
        let Some(mut master) = masters.into_iter().next() else {
            // Occurrences with no series: each an event of its own, under its UID and RECURRENCE-ID.
            for mut edit in edits {
                if edit.value("STATUS").is_some_and(|status| status.eq_ignore_ascii_case("CANCELLED")) {
                    continue;
                }
                let id = edit.value("RECURRENCE-ID").unwrap_or_default().to_owned();
                let own = format!("{uid}#{id}");
                edit.remove("RECURRENCE-ID");
                edit.set("UID", format!("UID:{own}"));
                let key = system_key(std::slice::from_ref(&edit));
                out.push(SystemSeries { uid: own, components: vec![edit], key, notes: Vec::new(), refused: None });
            }
            continue;
        };
        let mut notes = Vec::new();
        if master.has("RDATE") || edits.iter().any(|edit| edit.has("RDATE")) {
            notes.push("copied without its extra dates (RDATE), which Proton does not keep".to_owned());
        }
        // A cancelled occurrence is the occurrence deleted: an EXDATE on the series, as the web calendar deletes one.
        let (cancelled, kept): (Vec<Component>, Vec<Component>) =
            edits.into_iter().partition(|edit| edit.value("STATUS").is_some_and(|status| status.eq_ignore_ascii_case("CANCELLED")));
        edits = kept;
        for edit in cancelled {
            if let Some(line) = edit.get("RECURRENCE-ID") {
                let params: Vec<String> = params_of(line).into_iter().filter(|param| !param.to_ascii_uppercase().starts_with("RANGE=")).collect();
                let head = if params.is_empty() { "EXDATE".to_owned() } else { format!("EXDATE;{}", params.join(";")) };
                master.lines.push(format!("{head}:{}", value_of(line).trim()));
            }
        }
        let (ranged, single): (Vec<Component>, Vec<Component>) = edits.into_iter().partition(|edit| {
            edit.get("RECURRENCE-ID").is_some_and(|line| params_of(line).iter().any(|param| param.eq_ignore_ascii_case("RANGE=THISANDFUTURE")))
        });
        let mut pieces = vec![(uid.clone(), master, single)];
        let mut refused = None;
        let mut ranged = ranged;
        ranged.sort_by_key(|edit| moment_of_component(edit, floating));
        for edit in ranged {
            let Some((last_uid, last, last_edits)) = pieces.pop() else { break };
            match split(&last_uid, last, last_edits, edit, floating) {
                Ok((old, new)) => {
                    pieces.extend(old);
                    pieces.push(new);
                }
                Err((why, last_uid, last, last_edits)) => {
                    refused = Some(why);
                    pieces.push((last_uid, last, last_edits));
                    break;
                }
            }
        }
        for (piece_uid, master, edits) in pieces {
            let mut components = vec![master];
            components.extend(edits);
            let key = if piece_uid == uid { key.clone() } else { format!("{key}-{piece_uid}") };
            out.push(SystemSeries { uid: piece_uid, components, key, notes: notes.clone(), refused: refused.clone() });
        }
    }
    (out, unnamed)
}

/// A component's RECURRENCE-ID as a moment, for ordering.
fn moment_of_component(component: &Component, floating: &TimeZone) -> Option<Moment> {
    let event = parsed(&without_range(component))?;
    Recurrence::overridden_moment(&event, floating).ok().flatten()
}

/// `component` with its RECURRENCE-ID's RANGE taken off.
fn without_range(component: &Component) -> Component {
    let mut out = component.clone();
    if let Some(at) = out.lines.iter().position(|line| name_of(line) == "RECURRENCE-ID") {
        let line = &out.lines[at];
        let params: Vec<String> = params_of(line).into_iter().filter(|param| !param.to_ascii_uppercase().starts_with("RANGE=")).collect();
        let head = if params.is_empty() { "RECURRENCE-ID".to_owned() } else { format!("RECURRENCE-ID;{}", params.join(";")) };
        out.lines[at] = format!("{head}:{}", value_of(line).trim());
    }
    out
}

/// One component read by Proton's iCal reader.
fn parsed(component: &Component) -> Option<ical::VEvent> {
    let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cera//EN\r\n{}END:VCALENDAR\r\n", component.text());
    ical::VCalendar::from_str(&text).ok()?.cal.events.into_iter().next()
}

type Piece = (String, Component, Vec<Component>);

/// Proton's own split of the series `master` at the change `edit` to it and the following occurrences (rule 7): the
/// series ended before it (or gone, split at its first), and a new series from it under the old UID with Proton's
/// suffix, the following changed occurrences and exceptions with it.
#[allow(clippy::type_complexity)]
fn split(uid: &str, mut master: Component, edits: Vec<Component>, edit: Component, floating: &TimeZone) -> Result<(Option<Piece>, Piece), (String, String, Component, Vec<Component>)> {
    let refuse = |why: &str, master: Component, edits: Vec<Component>| Err((why.to_owned(), uid.to_owned(), master, edits));
    let Some(rule_line) = master.get("RRULE").map(str::to_owned) else {
        return refuse("a change to this and following occurrences of an event that does not repeat", master, edits);
    };
    let bare = without_range(&edit);
    let (Some(series), Some(change)) = (parsed(&master), parsed(&bare)) else {
        return refuse("a change to this and following occurrences that cannot be read", master, edits);
    };
    let Ok(Some(moment)) = Recurrence::overridden_moment(&change, floating) else {
        return refuse("a change to this and following occurrences that cannot be read", master, edits);
    };
    let Ok(recurrence) = Recurrence::new(&series, floating) else {
        return refuse("a rule that cannot be followed", master, edits);
    };
    let Ok(Some(number)) = recurrence.number_of(moment) else {
        return refuse("a change to this and following occurrences that names no occurrence", master, edits);
    };
    let rule = value_of(&rule_line).trim().to_owned();
    let parts: Vec<&str> = rule.split(';').filter(|part| !part.is_empty()).collect();
    let count = parts.iter().find_map(|part| part.strip_prefix("COUNT=")).and_then(|count| count.parse::<u32>().ok());
    let others: Vec<&str> = parts.iter().copied().filter(|part| !part.starts_with("COUNT=") && !part.starts_with("UNTIL=")).collect();
    // The old series ends before the change.
    let ended = match count {
        Some(_) if number <= 1 => None,
        Some(_) => Some(format!("RRULE:{};COUNT={}", others.join(";"), number - 1)),
        None if number <= 1 => None,
        None => {
            // The end of the day before, in the series' zone, as the web calendar ends a series (`getSafeRruleUntil`).
            let zone = master
                .get("DTSTART")
                .and_then(|line| params_of(line).into_iter().find_map(|param| param.strip_prefix("TZID=").map(|zone| zone.trim_matches('"').to_owned())))
                .and_then(|zone| TimeZone::get(&zone).ok())
                .unwrap_or_else(|| floating.clone());
            let until = match moment {
                Moment::Day(day) => day.yesterday().map(|day| day.strftime("%Y%m%d").to_string()).ok(),
                Moment::At(at) => at
                    .to_zoned(zone.clone())
                    .date()
                    .yesterday()
                    .ok()
                    .and_then(|day| day.at(23, 59, 59, 0).to_zoned(zone).ok())
                    .map(|at| at.timestamp().strftime("%Y%m%dT%H%M%SZ").to_string()),
            };
            let Some(until) = until else { return refuse("a change to this and following occurrences that cannot be read", master, edits) };
            Some(format!("RRULE:{};UNTIL={until}", others.join(";")))
        }
    };
    let after = |component: &Component| moment_of_component(component, floating).is_some_and(|at| at >= moment);
    let (later, earlier): (Vec<Component>, Vec<Component>) = edits.into_iter().partition(after);
    // The new series: the change, its own rule or the series' with the count left.
    let offset = {
        let written = value_of(bare.get("RECURRENCE-ID").unwrap_or_default()).trim();
        let digits: String = written.chars().filter(|character| character.is_ascii_digit() || *character == 'T').collect();
        format!("R{}", digits.trim_end_matches('T'))
    };
    let new_uid = format!("{}_{offset}", split_suffix(uid).map_or(uid, |(base, _)| base));
    let mut new = bare;
    new.remove("RECURRENCE-ID");
    new.set("UID", format!("UID:{new_uid}"));
    if !new.has("RRULE") {
        let rule = match count {
            Some(count) => format!("RRULE:{};COUNT={}", others.join(";"), count.saturating_sub(number - 1).max(1)),
            None => rule_line.clone(),
        };
        new.lines.push(rule);
    }
    // The series' exceptions from the change on go with the new one.
    for line in master.lines.iter().filter(|line| name_of(line) == "EXDATE") {
        let mut probe = Component::default();
        probe.lines.push(format!("RECURRENCE-ID{}:{}", params_of(line).iter().map(|param| format!(";{param}")).collect::<String>(), value_of(line).trim()));
        probe.lines.push(format!("UID:{new_uid}"));
        probe.lines.push(master.get("DTSTART").unwrap_or("DTSTART:19700101T000000Z").to_owned());
        if after(&probe) {
            new.lines.push(line.clone());
        }
    }
    let later: Vec<Component> = later
        .into_iter()
        .map(|mut edit| {
            edit.set("UID", format!("UID:{new_uid}"));
            edit
        })
        .collect();
    let old = ended.map(|rule| {
        master.set("RRULE", rule);
        (uid.to_owned(), master, earlier)
    });
    Ok((old, (new_uid, new, later)))
}

// ---------------------------------------------------------------------------------------------------------------
// A series made ready for Proton.

/// One part of a series ready to send: the series itself (`part` empty) or a changed occurrence (its moment).
#[derive(Clone, Debug)]
struct ReadyPart {
    part: String,
    ready: Ready,
    notifications: Value,
    key: String,
}

/// A part's name in the record: empty for the series, else its occurrence's moment.
fn part_name(moment: Option<Moment>) -> String {
    match moment {
        None => String::new(),
        Some(Moment::Day(day)) => format!("D{}", day.strftime("%Y%m%d")),
        Some(Moment::At(at)) => format!("T{}", at.as_second()),
    }
}

/// A part in words, for a conflict.
fn part_words(part: &str, floating: &TimeZone) -> String {
    if part.is_empty() {
        return "the series".to_owned();
    }
    let day = if let Some(day) = part.strip_prefix('D') {
        jiff::civil::Date::strptime("%Y%m%d", day).ok()
    } else {
        part.strip_prefix('T').and_then(|at| at.parse::<i64>().ok()).and_then(|at| jiff::Timestamp::from_second(at).ok()).map(|at| at.to_zoned(floating.clone()).date())
    };
    match day {
        Some(day) => format!("the occurrence of {}", day.strftime("%-d %B %Y")),
        None => "an occurrence".to_owned(),
    }
}

/// The notifications Proton takes for a ready event's reminders.
fn notifications_of(ready: &Ready) -> Value {
    ready.reminders.iter().flatten().map(|(by_email, trigger)| json!({ "Type": u8::from(!by_email), "Trigger": trigger })).collect()
}

/// A key of what Proton keeps of a part: its fields as the import keeps them, written by Proton's iCal writer, less its
/// stamp and sequence, with its reminders, so a part read back from Proton's parts has the key of what was sent.
fn part_key(event: &ical::VEvent, notifications: &Value) -> String {
    let mut kept = ical::VEvent::new(event.uid.clone().unwrap_or_else(|| ical::Uid::from(String::new())), ical::DtStamp::from(ical::DateTime {
        date: ical::Date::new_unchecked(1970, 1, 1),
        time: ical::Time::new_unchecked(0, 0, 0),
        form: ical::AnyForm::Utc,
    }));
    kept.dtstart = event.dtstart.clone();
    kept.dtend = event.dtend.clone();
    kept.rrule = event.rrule.clone();
    kept.exdates = event.exdates.clone();
    kept.recurrence_id = event.recurrence_id.clone();
    kept.summary = event.summary.clone();
    kept.description = event.description.clone();
    kept.location = event.location.clone();
    let text = unfolded(&ics(kept));
    let mut lines: Vec<&str> = text
        .iter()
        .map(String::as_str)
        .filter(|line| {
            let name = name_of(line);
            !matches!(name.as_str(), "DTSTAMP" | "SEQUENCE" | "PRODID" | "VERSION" | "BEGIN" | "END" | "CALSCALE" | "METHOD")
        })
        .collect();
    lines.sort_unstable();
    let mut reminders: Vec<String> = notifications
        .as_array()
        .into_iter()
        .flatten()
        .map(|each| format!("{}:{}", each["Type"].as_u64().unwrap_or_default(), each["Trigger"].as_str().unwrap_or_default()))
        .collect();
    reminders.sort();
    hex::encode(Sha256::digest(format!("{}\n--\n{}", lines.join("\n"), reminders.join("\n")).as_bytes()))
}

/// `text` with its folded lines joined again.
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

/// The EXDATE values of a part as written, to count the occurrences a change deletes (rule 5).
fn exdates_of(event: &ical::VEvent) -> BTreeSet<String> {
    let kept = ical::VEvent { exdates: event.exdates.clone(), ..Default::default() };
    unfolded(&ics(kept))
        .iter()
        .filter(|line| name_of(line) == "EXDATE")
        .flat_map(|line| {
            let params = params_of(line).join(";");
            value_of(line).split(',').map(move |value| format!("{params}:{}", value.trim())).collect::<Vec<_>>()
        })
        .collect()
}

/// A series read as the import reads a file, under its mark: its parts, the series first, or why it cannot be copied.
struct PreparedSeries {
    name: String,
    parts: Vec<ReadyPart>,
    /// What Proton could not keep but the series was copied without (rule 10, addition a).
    notes: Vec<String>,
}

fn prepare(source: &str, series: &SystemSeries, zone: &str, floating: &TimeZone) -> Result<PreparedSeries, String> {
    if let Some(why) = &series.refused {
        return Err(why.clone());
    }
    let uid = proton_uid(source, &series.uid);
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cera//system calendar//EN\r\n");
    for component in &series.components {
        let mut component = component.clone();
        component.set("UID", format!("UID:{uid}"));
        text.push_str(&component.text());
    }
    text.push_str("END:VCALENDAR\r\n");
    let file = reading::prepare("system.ics", text.as_bytes(), zone, jiff::Timestamp::now()).map_err(|error| error.to_string())?;
    if let Some(problem) = file.problems.first() {
        return Err(problem.error.message().to_owned());
    }
    if file.hidden > 0 {
        return Err("its rule leaves it no occurrence".to_owned());
    }
    let [master] = file.events.as_slice() else {
        return Err("it has no event to copy".to_owned());
    };
    let name = series.components.first().map(Component::summary).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| "(no title)".to_owned());
    let mut notes = series.notes.clone();
    // Reminders Proton cannot keep (after the start, from the end, too many, too far, a sound): said, not dropped.
    let written: usize = series.components.iter().map(|component| component.alarms.len()).sum();
    let kept: usize = file.events.iter().chain(&file.edits).map(|ready| ready.reminders.as_ref().map_or(0, Vec::len)).sum();
    if written > kept {
        let left = written - kept;
        notes.push(if left == 1 { "1 reminder Proton cannot keep was left out".to_owned() } else { format!("{left} reminders Proton cannot keep were left out") });
    }
    let master = master.clone();
    let mut parts = vec![ReadyPart { part: String::new(), notifications: notifications_of(&master), key: part_key(&master.event, &notifications_of(&master)), ready: master.clone() }];
    let mut seen = BTreeSet::new();
    for mut edit in file.edits {
        reading::link_edit(&mut edit.event, &master.event).map_err(|error| error.message().to_owned())?;
        let moment = Recurrence::overridden_moment(&edit.event, floating).map_err(|error| error.to_string())?;
        let part = part_name(moment);
        if !seen.insert(part.clone()) {
            continue;
        }
        let notifications = notifications_of(&edit);
        parts.push(ReadyPart { part, key: part_key(&edit.event, &notifications), notifications, ready: edit });
    }
    Ok(PreparedSeries { name, parts, notes })
}

// ---------------------------------------------------------------------------------------------------------------
// The record.

/// One part of a series in step: its name, its Proton ID, the key of what was written and Proton's `ModifyTime`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PartKept {
    part: String,
    id: String,
    key: String,
    modified: i64,
}

/// One series of the record.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    series: String,
    name: String,
    /// The key of the system's series as last written (or decided on).
    system_key: String,
    /// Its parts in Proton; none for a series left out of Proton by the person's choice.
    parts: Vec<PartKept>,
    /// Why Proton refused the series, if it did.
    refused: Option<String>,
}

/// Proton's events under the calendar's mark, as the store keeps them, by UID.
type Marked = HashMap<String, Vec<store::UidRow>>;

/// What Proton has now of a series the record holds.
struct ProtonNow {
    parts: Vec<PartKept>,
    /// The parts changed, made or deleted there, in record names.
    changed: Vec<String>,
    /// Whether every part the record had is gone and none was made.
    all_gone: bool,
}

/// A write of one part.
struct Write {
    series: String,
    part: ReadyPart,
}

/// What the run means to do with one series.
struct SeriesPlan {
    kept: Kept,
    /// The key of the system's series now, noted once every part is written.
    system_key: String,
    writes: Vec<ReadyPart>,
    deletes: Vec<PartKept>,
    /// Deletions it makes: the series, an occurrence, an exception added.
    deletions: usize,
    /// Whether Proton's copy is replaced or loses a part, so is backed up first.
    backup: bool,
    is_new: bool,
    /// Whether the whole series goes.
    whole: bool,
}

/// The keys and bootstrap a run decrypts with, unlocked once when first needed.
struct Opened<P: PGPProviderSync> {
    bootstrap: CalendarBootstrap,
    keys: Arc<Keys<P>>,
}

impl OpenAccount {
    /// The calendars chosen to sync into this account: the store only.
    pub async fn calendars_from_system(&self) -> Result<Vec<ChosenCalendar>, MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let rows: Vec<(String, String, String, Option<i64>)> = tether
            .do_query("SELECT source, name, calendar_id, synced_at FROM cera_calendars_from_system_chosen ORDER BY name", Vec::new(), |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(id), Ok(name), Ok(calendar), Ok(at)) = (row.get(0), row.get(1), row.get(2), row.get(3)) {
                        found.push((id, name, calendar, at));
                    }
                }
                found
            })
            .await
            .map_err(sdk)?;
        let mut chosen = Vec::new();
        for (id, name, calendar_id, synced_at) in rows {
            let in_step: usize = tether
                .query_value("SELECT COUNT(*) FROM cera_calendars_from_system WHERE source = ? AND parts != '[]'", params![id.clone()])
                .await
                .map_err(sdk)?;
            chosen.push(ChosenCalendar { id, name, calendar_id, synced_at, in_step });
        }
        Ok(chosen)
    }

    /// Chooses the system calendar `id` (named `name`) to sync into the account's calendar `into`, or no longer
    /// (`None`). A calendar no longer chosen, or chosen into another calendar, has its record forgotten; its copies stay
    /// in Proton as the account's own events, and a later choice into the same calendar knows them again by their mark.
    pub async fn choose_calendar_from_system(&self, id: &str, name: &str, into: Option<&str>) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let (id, name, into) = (id.to_owned(), name.to_owned(), into.map(str::to_owned));
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                match &into {
                    Some(calendar) => {
                        tx.execute(
                            "DELETE FROM cera_calendars_from_system WHERE source = ? AND source IN \
                             (SELECT source FROM cera_calendars_from_system_chosen WHERE source = ? AND calendar_id != ?)",
                            params![id.clone(), id.clone(), calendar.clone()],
                        )
                        .await?;
                        tx.execute(
                            "INSERT INTO cera_calendars_from_system_chosen (source, name, calendar_id) VALUES (?, ?, ?) \
                             ON CONFLICT (source) DO UPDATE SET name = excluded.name, calendar_id = excluded.calendar_id",
                            params![id.clone(), name.clone(), calendar.clone()],
                        )
                        .await?;
                    }
                    None => {
                        tx.execute("DELETE FROM cera_calendars_from_system_chosen WHERE source = ?", params![id.clone()]).await?;
                        tx.execute("DELETE FROM cera_calendars_from_system WHERE source = ?", params![id.clone()]).await?;
                    }
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    /// Syncs the system calendar `source` into Proton from `read`, its events as the platform read them (iCalendar
    /// text, one VEVENT or several each) or why it could not: as the top of this file says. `allowed` are the system
    /// UIDs of series whose deletions the person said yes to. `gap` is the time between two requests; `progress(done,
    /// total)` is called after each request. A run stopped part way leaves Proton and the record consistent, and the
    /// next run goes on from there.
    pub async fn sync_calendar_from_system(
        &self,
        source: &str,
        read: Result<Vec<String>, String>,
        allowed: &BTreeSet<String>,
        gap: Duration,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Synced, MailError> {
        let mut synced = Synced::default();
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let Some(calendar_id) = tether
            .query_value_opt::<String>("SELECT calendar_id AS value FROM cera_calendars_from_system_chosen WHERE source = ?", params![source.to_owned()])
            .await
            .map_err(sdk)?
        else {
            synced.stopped = Some(Stop::NotChosen);
            return Ok(synced);
        };
        let texts = match read {
            Ok(texts) => texts,
            Err(why) => {
                synced.stopped = Some(Stop::Unreadable(why));
                return Ok(synced);
            }
        };
        let components = components_of(&texts);
        // An empty source never empties Proton.
        if components.is_empty() {
            synced.stopped = Some(Stop::Empty);
            return Ok(synced);
        }
        let calendars = match self.calendars().await {
            Ok(calendars) => calendars,
            Err(error) => {
                synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                return Ok(synced);
            }
        };
        let Some(calendar) = calendars.into_iter().find(|calendar| calendar.id == calendar_id && calendar.writable) else {
            synced.stopped = Some(Stop::NoCalendar);
            return Ok(synced);
        };
        let zone = TimeZone::system().iana_name().map(str::to_owned).unwrap_or_else(|| "UTC".to_owned());
        let floating = TimeZone::get(&zone).unwrap_or(TimeZone::UTC);
        let (all, unnamed) = series_of(components, &floating);
        synced.skipped.extend(unnamed);

        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let mut opened: Option<Opened<_>> = None;
        let plans = match self.calendar_plan(&pgp, source, &calendar_id, &all, &zone, &floating, &mut opened, &mut synced).await {
            Ok(plans) => plans,
            Err(error) => {
                synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                return Ok(synced);
            }
        };
        let (mut plans, noted): (Vec<SeriesPlan>, Vec<SeriesPlan>) = plans.into_iter().partition(|plan| !plan.writes.is_empty() || !plan.deletes.is_empty());
        let (forgotten, noted): (Vec<SeriesPlan>, Vec<SeriesPlan>) = noted.into_iter().partition(|plan| plan.whole);
        let forgotten: Vec<String> = forgotten.into_iter().map(|plan| plan.kept.series).collect();
        self.note_calendar(source, &noted.into_iter().map(|plan| plan.kept).collect::<Vec<_>>(), &forgotten).await?;

        // More than a few deletions wait for the person; those they said yes to go.
        let deletions: usize = plans.iter().map(|plan| plan.deletions).sum();
        if deletions > LARGE_DELETION {
            let (go, wait): (Vec<SeriesPlan>, Vec<SeriesPlan>) =
                plans.into_iter().partition(|plan| plan.deletions == 0 || allowed.contains(&plan.kept.series));
            synced.held = wait.into_iter().map(|plan| (plan.kept.series, plan.kept.name, plan.deletions)).collect();
            plans = go;
        }
        let masters: usize = plans.iter().map(|plan| plan.writes.iter().filter(|write| write.part.is_empty()).count()).sum();
        let edits: usize = plans.iter().map(|plan| plan.writes.iter().filter(|write| !write.part.is_empty()).count()).sum();
        let deletes: usize = plans.iter().map(|plan| plan.deletes.len()).sum();
        let total = masters.div_ceil(AT_ONCE) + edits.div_ceil(AT_ONCE) + deletes.div_ceil(AT_ONCE);
        if total == 0 {
            self.calendar_synced(source).await?;
            return Ok(synced);
        }
        if let Err(error) = self.needs_the_line() {
            synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
            return Ok(synced);
        }
        let opened = match opened {
            Some(opened) => opened,
            None => match self.unlocked(&pgp, &calendar_id).await.map(|(bootstrap, keys)| Opened { bootstrap, keys }) {
                Ok(opened) => opened,
                Err(error) => {
                    synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                    return Ok(synced);
                }
            },
        };

        // Whatever is replaced or deleted is backed up first; a series that cannot be is left as it is.
        let backed: Vec<&SeriesPlan> = plans.iter().filter(|plan| plan.backup).collect();
        if !backed.is_empty() {
            let mut text = String::new();
            let mut failed: BTreeSet<String> = BTreeSet::new();
            for plan in &backed {
                match self.backup_text(&pgp, &calendar_id, &calendar.email, &opened, &plan.kept.parts, &mut synced).await {
                    Ok(events) => text.push_str(&events),
                    Err(why) => {
                        synced.skipped.push((plan.kept.name.clone(), format!("not changed, as it could not be backed up first: {why}")));
                        failed.insert(plan.kept.series.clone());
                    }
                }
            }
            plans.retain(|plan| !failed.contains(&plan.kept.series));
            if plans.iter().any(|plan| plan.backup) {
                let file = format!(
                    "BEGIN:VCALENDAR\r\n{}VERSION:2.0\r\nMETHOD:PUBLISH\r\nCALSCALE:GREGORIAN\r\n{}{text}END:VCALENDAR\r\n",
                    folded(&format!("PRODID:-//Cera//cera-core {}//EN", crate::product::VERSION)),
                    folded(&format!("X-WR-CALNAME:{}", calendar.name)),
                );
                let name = self.calendar_source_name(source).await;
                match write_backup(&self.paths().data, &name, &file) {
                    Ok(path) => synced.backup = Some(path),
                    Err(error) => {
                        synced.skipped.push((String::new(), format!("nothing was replaced or deleted, as the backup could not be written: {error}")));
                        plans.retain(|plan| !plan.backup);
                    }
                }
            }
        }

        let mut done = 0;
        let mut state: HashMap<String, SeriesPlan> = plans.into_iter().map(|plan| (plan.kept.series.clone(), plan)).collect();
        let mut opened = Some(opened);
        let mut pause = gap;
        let import = ImportProgress::default();
        // The series first, then their changed occurrences, as the import sends them.
        for masters_only in [true, false] {
            let mut writes: Vec<Write> = Vec::new();
            for plan in state.values() {
                if plan.kept.refused.is_some() && !masters_only {
                    continue;
                }
                for part in plan.writes.iter().filter(|write| write.part.is_empty() == masters_only) {
                    writes.push(Write { series: plan.kept.series.clone(), part: part.clone() });
                }
            }
            writes.sort_by(|a, b| (&a.series, &a.part.part).cmp(&(&b.series, &b.part.part)));
            for chunk in writes.chunks(AT_ONCE) {
                // Each batch under the account's edit lock, held through its request, never for the run.
                let held = self.edit_lock().lock().await;
                self.held_back(&pgp, &calendar_id, source, chunk.iter().map(|write| write.series.as_str()), &mut state, &mut opened, &floating, &mut synced).await;
                let chunk: Vec<&Write> = chunk.iter().filter(|write| state.contains_key(&write.series)).collect();
                if chunk.is_empty() {
                    drop(held);
                    done += 1;
                    progress(done, total);
                    continue;
                }
                let Some(keys) = opened.as_ref() else { return Ok(synced) };
                let events: Vec<(Ready, Value)> = chunk
                    .iter()
                    .enumerate()
                    .map(|(at, write)| (Ready { id: at.to_string(), ..write.part.ready.clone() }, write.part.notifications.clone()))
                    .collect();
                synced.asked += 1;
                let mut failed = Vec::new();
                let mut sender = Sender { account: self, calendar_id: &calendar_id, bootstrap: &keys.bootstrap, pause, progress: &import };
                let sent = sender.send(&pgp, &keys.keys, events, &mut failed).await;
                pause = sender.pause;
                let answers = match sent {
                    Ok(answers) => answers,
                    Err(error) => {
                        synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                        return Ok(synced);
                    }
                };
                let mut touched = BTreeSet::new();
                for (ready, answer) in answers {
                    let Some(write) = ready.id.parse::<usize>().ok().and_then(|at| chunk.get(at)) else { continue };
                    let Some(plan) = state.get_mut(&write.series) else { continue };
                    touched.insert(write.series.clone());
                    match answer {
                        Ok(event) => {
                            // Put in place of the part it replaces: one Proton now keeps under a new ID is gone.
                            if let Some(old) = plan.kept.parts.iter().find(|each| each.part == write.part.part)
                                && event["ID"].as_str().is_some_and(|id| id != old.id)
                            {
                                store::forget_event(&mut self.context().user_stash().connection(), &calendar_id, &old.id).await?;
                            }
                            let kept = PartKept {
                                part: write.part.part.clone(),
                                id: event["ID"].as_str().unwrap_or_default().to_owned(),
                                key: write.part.key.clone(),
                                modified: event["ModifyTime"].as_i64().unwrap_or(-1),
                            };
                            plan.kept.parts.retain(|each| each.part != kept.part);
                            plan.kept.parts.push(kept);
                        }
                        Err(why) => {
                            synced.skipped.push((plan.kept.name.clone(), format!("Proton refused it: {why}")));
                            plan.kept.refused = Some(why);
                            // Its other parts wait for the system's series to change again.
                            plan.writes.clear();
                            plan.deletes.clear();
                        }
                    }
                    let refused = plan.kept.refused.is_some();
                    plan.writes.retain(|each| each.part != write.part.part || refused);
                }
                drop(held);
                self.note_touched(source, &mut state, &touched, &mut synced).await?;
                done += 1;
                progress(done, total);
            }
        }
        // Then what goes.
        let mut going: Vec<(String, PartKept)> = state.values().flat_map(|plan| plan.deletes.iter().map(|part| (plan.kept.series.clone(), part.clone()))).collect();
        going.sort_by(|a, b| (&a.0, &a.1.part).cmp(&(&b.0, &b.1.part)));
        for chunk in going.chunks(AT_ONCE) {
            if synced.asked > 0 {
                tokio::time::sleep(gap).await;
            }
            let held = self.edit_lock().lock().await;
            self.held_back(&pgp, &calendar_id, source, chunk.iter().map(|(series, _)| series.as_str()), &mut state, &mut opened, &floating, &mut synced).await;
            let chunk: Vec<&(String, PartKept)> = chunk.iter().filter(|(series, _)| state.contains_key(series)).collect();
            if chunk.is_empty() {
                drop(held);
                done += 1;
                progress(done, total);
                continue;
            }
            let Some(keys) = opened.as_ref() else { return Ok(synced) };
            let items: Vec<Value> = chunk.iter().map(|(_, part)| json!({ "ID": part.id, "DeletionReason": 0 })).collect();
            synced.asked += 1;
            let answer = match self.sync_answer(&calendar_id, &keys.bootstrap, items).await {
                Ok(answer) => answer,
                Err(error) => {
                    synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                    return Ok(synced);
                }
            };
            let mut touched = BTreeSet::new();
            let mut tether = self.context().user_stash().connection();
            for (at, (series, part)) in chunk.iter().enumerate() {
                let response = answer["Responses"].as_array().and_then(|all| all.iter().find(|each| each["Index"].as_u64() == Some(at as u64))).map(|each| &each["Response"]);
                // Proton names none it took in its answer (`tests/contract/calendar-sync-delete.json`), only those it did
                // not; gone already (with the series it belonged to, or elsewhere) is gone.
                let code = response.map_or(1000, |response| response["Code"].as_u64().unwrap_or_default());
                if code == 1000 || code == 2501 || code == 2061 {
                    store::forget_event(&mut tether, &calendar_id, &part.id).await?;
                    if let Some(plan) = state.get_mut(series) {
                        plan.kept.parts.retain(|each| each.id != part.id);
                        plan.deletes.retain(|each| each.id != part.id);
                        touched.insert(series.clone());
                    }
                } else if let Some(plan) = state.get_mut(series) {
                    let why = response.and_then(|response| response["Error"].as_str()).unwrap_or("Proton did not delete it").to_owned();
                    synced.skipped.push((plan.kept.name.clone(), format!("not deleted: {why}")));
                    plan.deletes.retain(|each| each.id != part.id);
                    plan.writes.clear();
                }
            }
            drop(held);
            self.note_touched(source, &mut state, &touched, &mut synced).await?;
            done += 1;
            progress(done, total);
        }
        // Each series whose writes were all taken is in step with the system's now.
        let finished: Vec<Kept> = state
            .values()
            .filter(|plan| plan.writes.is_empty() && plan.deletes.is_empty())
            .map(|plan| Kept { system_key: plan.system_key.clone(), ..plan.kept.clone() })
            .collect();
        let gone: Vec<String> = state.values().filter(|plan| plan.whole && plan.kept.parts.is_empty()).map(|plan| plan.kept.series.clone()).collect();
        let finished: Vec<Kept> = finished.into_iter().filter(|kept| !gone.contains(&kept.series)).collect();
        self.note_calendar(source, &finished, &gone).await?;
        self.calendar_synced(source).await?;
        Ok(synced)
    }

    /// Notes the series `touched` as their parts now are, counting each the first time it is finished.
    /// The series of a batch about to go, `series`, read again from the store (no request unless one changed and the
    /// store has it by its times alone): one whose copy in Proton changed since the run planned, in the window or by
    /// another app, is a conflict as one found when planning (rule 2), taken out of `state` with nothing sent for it;
    /// one that cannot be read is left as it is (rule 12). Called under the account's edit lock, held through the
    /// batch's request, so no edit comes between this and the write.
    #[allow(clippy::too_many_arguments)]
    async fn held_back<'a, P: PGPProviderSync>(
        &self,
        pgp: &P,
        calendar_id: &str,
        source: &str,
        series: impl Iterator<Item = &'a str>,
        state: &mut HashMap<String, SeriesPlan>,
        opened: &mut Option<Opened<P>>,
        floating: &TimeZone,
        synced: &mut Synced,
    ) {
        let series: BTreeSet<String> = series.map(str::to_owned).collect();
        for series in series {
            let Some(plan) = state.get_mut(&series) else { continue };
            match self.as_planned(pgp, calendar_id, source, plan, opened, floating, synced).await {
                Ok(None) => {}
                Ok(Some(conflict)) => {
                    synced.conflicts.push(conflict);
                    state.remove(&series);
                }
                Err(why) => {
                    synced.skipped.push((plan.kept.name.clone(), why));
                    state.remove(&series);
                }
            }
        }
    }

    /// Whether `plan`'s copy in Proton is as the run planned from, by the store: `None` when it is (its parts' times
    /// brought up to date when only those moved), else the conflict it is now.
    #[allow(clippy::too_many_arguments)]
    async fn as_planned<P: PGPProviderSync>(
        &self,
        pgp: &P,
        calendar_id: &str,
        source: &str,
        plan: &mut SeriesPlan,
        opened: &mut Option<Opened<P>>,
        floating: &TimeZone,
        synced: &mut Synced,
    ) -> Result<Option<Conflict>, String>
    {
        let mut tether = self.context().user_stash().connection();
        let uid = proton_uid(source, &plan.kept.series);
        let mut rows = store::uid_rows_of(&mut tether, calendar_id, &uid).await.map_err(|error| error.to_string())?;
        for part in &plan.kept.parts {
            if rows.iter().any(|row| row.id == part.id) {
                continue;
            }
            // Kept before the store indexed UIDs.
            if let Some(raw) = store::kept_event(&mut tether, calendar_id, &part.id).await.map_err(|error| error.to_string())? {
                let modified = raw["ModifyTime"].as_i64().unwrap_or(-1);
                rows.push(store::UidRow { id: part.id.clone(), uid: uid.clone(), modified, raw: Some(raw.to_string()) });
            }
        }
        if quiet(&plan.kept, &rows) {
            return Ok(None);
        }
        let whole = store::whole_state(&mut tether, calendar_id).await.map_err(|error| error.to_string())?.is_some_and(|state| state.whole);
        let now = self.proton_now(pgp, calendar_id, &plan.kept, &rows, whole, opened, floating, synced).await?;
        if now.changed.is_empty() {
            plan.kept.parts = now.parts;
            return Ok(None);
        }
        let kind = if plan.whole {
            ConflictKind::DeletedInSystem
        } else if now.all_gone {
            ConflictKind::DeletedInProton
        } else {
            ConflictKind::EditedInProton
        };
        let repeats = plan.kept.parts.iter().any(|part| !part.part.is_empty())
            || plan.writes.iter().any(|write| write.ready.event.rrule.is_some())
            || rows.iter().any(|row| row.raw.as_deref().and_then(|raw| serde_json::from_str::<Value>(raw).ok()).is_some_and(|raw| raw["RRule"].is_string()));
        Ok(Some(Conflict {
            series: plan.kept.series.clone(),
            name: plan.kept.name.clone(),
            kind,
            parts: now.changed.iter().map(|part| part_words(part, floating)).collect(),
            system_key: plan.system_key.clone(),
            proton: now.parts,
            repeats,
        }))
    }

    async fn note_touched(&self, source: &str, state: &mut HashMap<String, SeriesPlan>, touched: &BTreeSet<String>, synced: &mut Synced) -> Result<(), MailError> {
        let mut kept = Vec::new();
        let mut gone = Vec::new();
        for series in touched {
            let Some(plan) = state.get_mut(series) else { continue };
            let finished = plan.writes.is_empty() && plan.deletes.is_empty();
            if finished && plan.whole {
                synced.deleted += plan.deletions;
                gone.push(series.clone());
                continue;
            }
            if finished && plan.kept.refused.is_none() {
                if plan.is_new {
                    synced.made += 1;
                } else {
                    synced.changed += 1;
                }
                synced.deleted += plan.deletions;
                kept.push(Kept { system_key: plan.system_key.clone(), ..plan.kept.clone() });
            } else if plan.kept.refused.is_some() {
                // Asked again only once the system's series changes.
                kept.push(Kept { system_key: plan.system_key.clone(), ..plan.kept.clone() });
            } else {
                kept.push(plan.kept.clone());
            }
        }
        self.note_calendar(source, &kept, &gone).await
    }

    /// Takes `take` for the conflict `conflict` of the system calendar `source`: kept in the record, for the next run to
    /// act on.
    pub async fn resolve_calendar_from_system(&self, source: &str, conflict: &Conflict, take: Take) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let held = calendar_record(&tether, source).await?.remove(&conflict.series);
        let base = held.unwrap_or_else(|| Kept { series: conflict.series.clone(), name: conflict.name.clone(), system_key: String::new(), parts: Vec::new(), refused: None });
        let kept = match (conflict.kind, take) {
            // The system's: Proton's parts as they are now are what the next run writes over (or deletes).
            (ConflictKind::EditedInProton | ConflictKind::DeletedInSystem, Take::System) => Kept { parts: conflict.proton.clone(), system_key: String::new(), refused: None, ..base },
            // Proton's: in step as Proton has it, until the system's series changes.
            (ConflictKind::EditedInProton, Take::Proton) => Kept { parts: conflict.proton.clone(), system_key: conflict.system_key.clone(), refused: None, ..base },
            // Made again by the next run.
            (ConflictKind::DeletedInProton, Take::System) => Kept { parts: Vec::new(), system_key: String::new(), refused: None, ..base },
            // Left out of Proton until the system's series changes.
            (ConflictKind::DeletedInProton, Take::Proton) => Kept { parts: Vec::new(), system_key: conflict.system_key.clone(), refused: None, ..base },
            // Proton's own from now on, never touched again.
            (ConflictKind::DeletedInSystem, Take::Proton) => return self.note_calendar(source, &[], std::slice::from_ref(&conflict.series)).await,
        };
        self.note_calendar(source, &[kept], &[]).await
    }

    /// What the run means to do with each series, decided from the system's series, the record and the store; Proton is
    /// asked only for an event of the mark the store holds by its times alone, or no longer, as opening it would.
    #[allow(clippy::too_many_arguments)]
    async fn calendar_plan<P: PGPProviderSync>(
        &self,
        pgp: &P,
        source: &str,
        calendar_id: &str,
        all: &[SystemSeries],
        zone: &str,
        floating: &TimeZone,
        opened: &mut Option<Opened<P>>,
        synced: &mut Synced,
    ) -> Result<Vec<SeriesPlan>, MailError>
    {
        let mut tether = self.context().user_stash().connection();
        let mut record = calendar_record(&tether, source).await?;
        let mut marked: Marked = HashMap::new();
        for row in store::uid_rows(&mut tether, calendar_id, &source_mark(source)).await? {
            marked.entry(row.uid.clone()).or_default().push(row);
        }
        let whole = store::whole_state(&mut tether, calendar_id).await?.is_some_and(|state| state.whole);
        let mut plans = Vec::new();
        let mut present: BTreeSet<&str> = BTreeSet::new();
        for series in all {
            present.insert(series.uid.as_str());
            let held = record.remove(&series.uid);
            let rows = marked.remove(&proton_uid(source, &series.uid)).unwrap_or_default();
            let name_now = series.components.first().map(Component::summary).unwrap_or_default();
            // Refused before and unchanged since: named again, not asked again.
            if let Some(held) = &held
                && let Some(why) = &held.refused
                && held.system_key == series.key
            {
                synced.skipped.push((held.name.clone(), format!("Proton refused it: {why}")));
                continue;
            }
            // Left out of Proton by the person's choice, until it changes.
            if let Some(held) = &held
                && held.parts.is_empty()
                && held.system_key == series.key
                && rows.is_empty()
            {
                synced.unchanged += 1;
                continue;
            }
            // Unchanged on the system and in Proton: nothing to read.
            if let Some(held) = &held
                && held.system_key == series.key
                && quiet(held, &rows)
            {
                synced.unchanged += 1;
                continue;
            }
            let prepared = match prepare(source, series, zone, floating) {
                Ok(prepared) => prepared,
                Err(why) => {
                    // Not copied; what Proton has of it stays as it is (rule 12).
                    let name = held.as_ref().map(|held| held.name.clone()).filter(|name| !name.is_empty()).unwrap_or(name_now);
                    synced.skipped.push((if name.is_empty() { "(no title)".to_owned() } else { name }, why));
                    continue;
                }
            };
            for note in &prepared.notes {
                synced.skipped.push((prepared.name.clone(), note.clone()));
            }
            match held {
                // New: nothing of it in Proton.
                None if rows.is_empty() => plans.push(SeriesPlan {
                    kept: Kept { series: series.uid.clone(), name: prepared.name.clone(), system_key: String::new(), parts: Vec::new(), refused: None },
                    system_key: series.key.clone(),
                    writes: prepared.parts,
                    deletes: Vec::new(),
                    deletions: 0,
                    backup: false,
                    is_new: true,
                    whole: false,
                }),
                // Found again with no record: noted if it is as the system has it, else a conflict (rule 11).
                None => {
                    let proton = match self.read_parts(pgp, calendar_id, &rows, opened, floating, synced).await {
                        Ok(proton) => proton,
                        Err(why) => {
                            synced.skipped.push((prepared.name.clone(), why));
                            continue;
                        }
                    };
                    let theirs: BTreeSet<(&str, &str)> = proton.iter().map(|part| (part.part.as_str(), part.key.as_str())).collect();
                    let ours: BTreeSet<(&str, &str)> = prepared.parts.iter().map(|part| (part.part.as_str(), part.key.as_str())).collect();
                    if theirs == ours {
                        synced.unchanged += 1;
                        plans.push(noted(series, &prepared.name, proton));
                    } else {
                        let parts = differing(&proton, &prepared.parts, floating);
                        synced.conflicts.push(Conflict {
                            series: series.uid.clone(),
                            name: prepared.name.clone(),
                            kind: ConflictKind::EditedInProton,
                            parts,
                            system_key: series.key.clone(),
                            proton,
                            repeats: series.components.iter().any(|component| component.has("RRULE")),
                        });
                    }
                }
                Some(held) => {
                    let now = match self.proton_now(pgp, calendar_id, &held, &rows, whole, opened, floating, synced).await {
                        Ok(now) => now,
                        Err(why) => {
                            synced.skipped.push((held.name.clone(), why));
                            continue;
                        }
                    };
                    if !now.changed.is_empty() {
                        let kind = if now.all_gone { ConflictKind::DeletedInProton } else { ConflictKind::EditedInProton };
                        synced.conflicts.push(Conflict {
                            series: series.uid.clone(),
                            name: prepared.name.clone(),
                            kind,
                            parts: now.changed.iter().map(|part| part_words(part, floating)).collect(),
                            system_key: series.key.clone(),
                            proton: now.parts,
                            repeats: series.components.iter().any(|component| component.has("RRULE")),
                        });
                        continue;
                    }
                    let held = Kept { parts: now.parts, name: prepared.name.clone(), ..held };
                    if held.system_key == series.key && held.refused.is_none() {
                        synced.unchanged += 1;
                        plans.push(SeriesPlan { system_key: series.key.clone(), ..noted_plan(held) });
                        continue;
                    }
                    plans.push(self.changed_plan(pgp, calendar_id, series, prepared, held, opened, synced).await?);
                }
            }
        }
        // What the record holds that the system no longer has: deleted there.
        for (uid, held) in record {
            if present.contains(uid.as_str()) {
                continue;
            }
            let rows = marked.remove(&proton_uid(source, &uid)).unwrap_or_default();
            if held.parts.is_empty() && rows.is_empty() {
                plans.push(SeriesPlan { whole: true, ..noted_plan(held) });
                continue;
            }
            let now = match self.proton_now(pgp, calendar_id, &held, &rows, whole, opened, floating, synced).await {
                Ok(now) => now,
                Err(why) => {
                    synced.skipped.push((held.name.clone(), why));
                    continue;
                }
            };
            if now.all_gone && now.parts.is_empty() {
                plans.push(SeriesPlan { whole: true, kept: Kept { parts: Vec::new(), ..held.clone() }, ..noted_plan(held) });
                continue;
            }
            if !now.changed.is_empty() {
                synced.conflicts.push(Conflict {
                    series: uid.clone(),
                    name: held.name.clone(),
                    kind: ConflictKind::DeletedInSystem,
                    parts: now.changed.iter().map(|part| part_words(part, floating)).collect(),
                    system_key: String::new(),
                    repeats: now.parts.len() > 1,
                    proton: now.parts,
                });
                continue;
            }
            let deletes = now.parts.clone();
            plans.push(SeriesPlan {
                kept: Kept { parts: now.parts, ..held },
                system_key: String::new(),
                writes: Vec::new(),
                deletes,
                deletions: 1,
                backup: true,
                is_new: false,
                whole: true,
            });
        }
        Ok(plans)
    }

    /// The plan for a series the system changed, Proton not: the series whole when it changed, else the occurrences that
    /// changed (rules 3 to 5).
    #[allow(clippy::too_many_arguments)]
    async fn changed_plan<P: PGPProviderSync>(
        &self,
        pgp: &P,
        calendar_id: &str,
        series: &SystemSeries,
        prepared: PreparedSeries,
        held: Kept,
        opened: &mut Option<Opened<P>>,
        synced: &mut Synced,
    ) -> Result<SeriesPlan, MailError>
    {
        let old: HashMap<&str, &PartKept> = held.parts.iter().map(|part| (part.part.as_str(), part)).collect();
        let master_changed = prepared.parts.first().is_none_or(|master| old.get("").is_none_or(|kept| kept.key != master.key));
        let writes: Vec<ReadyPart> = if master_changed {
            prepared.parts.clone()
        } else {
            prepared.parts.iter().filter(|part| old.get(part.part.as_str()).is_none_or(|kept| kept.key != part.key)).cloned().collect()
        };
        let ours: BTreeSet<&str> = prepared.parts.iter().map(|part| part.part.as_str()).collect();
        let deletes: Vec<PartKept> = held.parts.iter().filter(|part| !ours.contains(part.part.as_str())).cloned().collect();
        let mut deletions = deletes.len();
        // Exceptions added to the series: occurrences deleted (rule 5).
        if master_changed
            && let (Some(master), Some(kept)) = (prepared.parts.first(), old.get(""))
        {
            match self.decrypted_part(pgp, calendar_id, &kept.id, opened, synced).await {
                Ok((event, _)) => {
                    let before = exdates_of(&event);
                    deletions += exdates_of(&master.ready.event).difference(&before).count();
                }
                Err(why) => tracing::warn!(%why, "a series' exceptions in Proton could not be read; its new ones are not counted"),
            }
        }
        let replaces = writes.iter().any(|write| old.contains_key(write.part.as_str()));
        let is_new = held.parts.is_empty();
        Ok(SeriesPlan {
            kept: Kept { name: prepared.name, refused: None, ..held },
            system_key: series.key.clone(),
            backup: replaces || !deletes.is_empty(),
            writes,
            deletes,
            deletions,
            is_new,
            whole: false,
        })
    }

    /// What Proton has now of `held`'s parts, by the store: a part whose `ModifyTime` moved is read and its key
    /// compared; one the store lacks is asked for when the store is not known whole; one of the mark the record lacks
    /// was made in Proton. Gives why not when a part cannot be read (rule 12).
    #[allow(clippy::too_many_arguments)]
    async fn proton_now<P: PGPProviderSync>(
        &self,
        pgp: &P,
        calendar_id: &str,
        held: &Kept,
        rows: &[store::UidRow],
        whole: bool,
        opened: &mut Option<Opened<P>>,
        floating: &TimeZone,
        synced: &mut Synced,
    ) -> Result<ProtonNow, String>
    {
        let by_id: HashMap<&str, &store::UidRow> = rows.iter().map(|row| (row.id.as_str(), row)).collect();
        let mut now = ProtonNow { parts: Vec::new(), changed: Vec::new(), all_gone: !held.parts.is_empty() };
        for part in &held.parts {
            match by_id.get(part.id.as_str()) {
                Some(row) if row.modified == part.modified && part.modified >= 0 => {
                    now.all_gone = false;
                    now.parts.push(part.clone());
                }
                Some(_) => {
                    now.all_gone = false;
                    let (event, notifications) = self.decrypted_part(pgp, calendar_id, &part.id, opened, synced).await?;
                    let key = part_key(&event, &notifications);
                    let modified = by_id.get(part.id.as_str()).map_or(part.modified, |row| row.modified);
                    if key != part.key {
                        now.changed.push(part.part.clone());
                    }
                    now.parts.push(PartKept { key, modified, ..part.clone() });
                }
                None if whole => now.changed.push(part.part.clone()),
                None => match self.fetched(calendar_id, &part.id, synced).await {
                    Ok(Some(_)) => {
                        now.all_gone = false;
                        let (event, notifications) = self.decrypted_part(pgp, calendar_id, &part.id, opened, synced).await?;
                        let key = part_key(&event, &notifications);
                        if key != part.key {
                            now.changed.push(part.part.clone());
                        }
                        let modified = store::kept_event(&mut self.context().user_stash().connection(), calendar_id, &part.id)
                            .await
                            .ok()
                            .flatten()
                            .and_then(|raw| raw["ModifyTime"].as_i64())
                            .unwrap_or(part.modified);
                        now.parts.push(PartKept { key, modified, ..part.clone() });
                    }
                    Ok(None) => now.changed.push(part.part.clone()),
                    Err(why) => return Err(why),
                },
            }
        }
        // Parts of the mark the record does not know: made in Proton (an occurrence changed there).
        let known: BTreeSet<&str> = held.parts.iter().map(|part| part.id.as_str()).collect();
        let made: Vec<store::UidRow> = rows.iter().filter(|row| !known.contains(row.id.as_str())).map(|row| store::UidRow { id: row.id.clone(), uid: row.uid.clone(), modified: row.modified, raw: row.raw.clone() }).collect();
        if !made.is_empty() {
            now.all_gone = false;
            for part in self.read_parts(pgp, calendar_id, &made, opened, floating, synced).await? {
                now.changed.push(part.part.clone());
                now.parts.push(part);
            }
        }
        Ok(now)
    }

    /// Proton's parts `rows`, read whole (fetched first where the store has their times alone).
    #[allow(clippy::too_many_arguments)]
    async fn read_parts<P: PGPProviderSync>(
        &self,
        pgp: &P,
        calendar_id: &str,
        rows: &[store::UidRow],
        opened: &mut Option<Opened<P>>,
        floating: &TimeZone,
        synced: &mut Synced,
    ) -> Result<Vec<PartKept>, String>
    {
        let mut parts = Vec::new();
        for row in rows {
            let (event, notifications) = self.decrypted_part(pgp, calendar_id, &row.id, opened, synced).await?;
            let moment = Recurrence::overridden_moment(&event, floating).map_err(|error| error.to_string())?;
            let modified = store::kept_event(&mut self.context().user_stash().connection(), calendar_id, &row.id)
                .await
                .ok()
                .flatten()
                .and_then(|raw| raw["ModifyTime"].as_i64())
                .unwrap_or(row.modified);
            parts.push(PartKept { part: part_name(moment), id: row.id.clone(), key: part_key(&event, &notifications), modified });
        }
        Ok(parts)
    }

    /// The event `event_id` whole from the store, fetched and kept first if the store has its times alone or nothing
    /// of it; `None` when Proton no longer has it.
    async fn fetched(&self, calendar_id: &str, event_id: &str, synced: &mut Synced) -> Result<Option<Value>, String> {
        let mut tether = self.context().user_stash().connection();
        if let Some(kept) = store::kept_event(&mut tether, calendar_id, event_id).await.map_err(|error| error.to_string())? {
            return Ok(Some(kept));
        }
        synced.asked += 1;
        match self.calendar_get(&format!("/calendar/v1/{calendar_id}/events/{event_id}")).await {
            Ok(answer) => {
                let event = answer.get("Event").cloned().unwrap_or(Value::Null);
                if event.is_null() {
                    return Ok(None);
                }
                store::keep_event(&mut tether, calendar_id, &event).await.map_err(|error| error.to_string())?;
                Ok(Some(event))
            }
            Err(MailError::Proton(Problem::Refused { code, .. })) if code == 2501 || code == 2061 => Ok(None),
            Err(error) if error.to_string().contains("404") => Ok(None),
            Err(error) => Err(format!("its event in Proton cannot be read: {error}")),
        }
    }

    /// The event `event_id` decrypted, with its notifications.
    async fn decrypted_part<P: PGPProviderSync>(
        &self,
        pgp: &P,
        calendar_id: &str,
        event_id: &str,
        opened: &mut Option<Opened<P>>,
        synced: &mut Synced,
    ) -> Result<(ical::VEvent, Value), String>
    {
        let raw = self.fetched(calendar_id, event_id, synced).await?.ok_or_else(|| "its event is gone from Proton".to_owned())?;
        if opened.is_none() {
            let (bootstrap, keys) = self.unlocked(pgp, calendar_id).await.map_err(|error| error.to_string())?;
            *opened = Some(Opened { bootstrap, keys });
        }
        let Some(opened) = opened.as_ref() else { return Err("the calendar's keys could not be opened".to_owned()) };
        let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(|error| error.to_string())?;
        let vevent = opened.keys.decrypt(self, pgp, &opened.bootstrap, &event).await.map_err(|error| format!("its event in Proton cannot be read: {error}"))?;
        let notifications: Value = raw["Notifications"]
            .as_array()
            .map(|all| all.iter().map(|each| json!({ "Type": each["Type"], "Trigger": each["Trigger"] })).collect())
            .unwrap_or_else(|| json!([]));
        Ok((vevent, notifications))
    }

    /// The VEVENTs of `parts` as Proton has them, for a backup, with their reminders as the export writes them.
    async fn backup_text<P: PGPProviderSync>(&self, pgp: &P, calendar_id: &str, email: &str, opened: &Opened<P>, parts: &[PartKept], synced: &mut Synced) -> Result<String, String> {
        let mut text = String::new();
        for part in parts {
            let raw = self.fetched(calendar_id, &part.id, synced).await?.ok_or_else(|| "its event is gone from Proton".to_owned())?;
            let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(|error| error.to_string())?;
            let vevent = opened.keys.decrypt(self, pgp, &opened.bootstrap, &event).await.map_err(|error| error.to_string())?;
            let title = vevent.summary.as_ref().map(|summary| summary.value.as_str().to_owned()).unwrap_or_default();
            let reminders = raw["Notifications"].as_array().cloned().unwrap_or_default();
            let one = vevent_with(&ics(vevent), &alarms(&reminders, &title, email)).ok_or_else(|| "its event cannot be written".to_owned())?;
            text.push_str(&one);
        }
        Ok(text)
    }

    async fn calendar_source_name(&self, source: &str) -> String {
        let tether = self.context().user_stash().connection();
        tether
            .query_value_opt::<String>("SELECT name AS value FROM cera_calendars_from_system_chosen WHERE source = ?", params![source.to_owned()])
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "Calendar".to_owned())
    }

    /// Notes `kept` in the calendar's record and forgets `forgotten`, in one write.
    async fn note_calendar(&self, source: &str, kept: &[Kept], forgotten: &[String]) -> Result<(), MailError> {
        if kept.is_empty() && forgotten.is_empty() {
            return Ok(());
        }
        let mut tether = self.context().user_stash().connection();
        let rows: Vec<(String, String, String, String, Option<String>)> = kept
            .iter()
            .map(|row| {
                let mut parts = row.parts.clone();
                parts.sort_by(|a, b| a.part.cmp(&b.part));
                (row.series.clone(), row.name.clone(), row.system_key.clone(), serde_json::to_string(&parts).unwrap_or_else(|_| "[]".to_owned()), row.refused.clone())
            })
            .collect();
        let (source, forgotten) = (source.to_owned(), forgotten.to_vec());
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for (series, name, system_key, parts, refused) in &rows {
                    tx.execute(
                        "INSERT INTO cera_calendars_from_system (source, series, name, system_key, parts, refused) VALUES (?, ?, ?, ?, ?, ?) \
                         ON CONFLICT (source, series) DO UPDATE SET name = excluded.name, system_key = excluded.system_key, \
                         parts = excluded.parts, refused = excluded.refused",
                        params![source.clone(), series.clone(), name.clone(), system_key.clone(), parts.clone(), refused.clone()],
                    )
                    .await?;
                }
                for series in &forgotten {
                    tx.execute("DELETE FROM cera_calendars_from_system WHERE source = ? AND series = ?", params![source.clone(), series.clone()]).await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    async fn calendar_synced(&self, source: &str) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        let (source, now) = (source.to_owned(), jiff::Timestamp::now().as_second());
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                tx.execute("UPDATE cera_calendars_from_system_chosen SET synced_at = ? WHERE source = ?", params![now, source.clone()]).await?;
                Ok(())
            })
            .await
            .map_err(sdk)
    }
}

/// Whether the store shows Proton's copy of `held` as it was written: each part's `ModifyTime` the same, and no part
/// of the mark the record lacks.
fn quiet(held: &Kept, rows: &[store::UidRow]) -> bool {
    rows.len() == held.parts.len()
        && held.parts.iter().all(|part| part.modified >= 0 && rows.iter().any(|row| row.id == part.id && row.modified == part.modified))
}

/// A series to note as it is, with nothing to send.
fn noted_plan(kept: Kept) -> SeriesPlan {
    SeriesPlan { system_key: kept.system_key.clone(), kept, writes: Vec::new(), deletes: Vec::new(), deletions: 0, backup: false, is_new: false, whole: false }
}

/// A series found again in Proton as the system has it, noted with no request.
fn noted(series: &SystemSeries, name: &str, proton: Vec<PartKept>) -> SeriesPlan {
    noted_plan(Kept { series: series.uid.clone(), name: name.to_owned(), system_key: series.key.clone(), parts: proton, refused: None })
}

/// The parts that differ between Proton's and the system's, in words.
fn differing(proton: &[PartKept], ours: &[ReadyPart], floating: &TimeZone) -> Vec<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for part in proton {
        if !ours.iter().any(|our| our.part == part.part && our.key == part.key) {
            names.insert(part.part.clone());
        }
    }
    for our in ours {
        if !proton.iter().any(|part| part.part == our.part && part.key == our.key) {
            names.insert(our.part.clone());
        }
    }
    names.iter().map(|part| part_words(part, floating)).collect()
}

/// Makes the sync's tables in the account's store, if they are not there yet: they are encrypted with the mail, and go
/// with the account.
async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendars_from_system_chosen (source TEXT PRIMARY KEY, name TEXT NOT NULL, \
                 calendar_id TEXT NOT NULL, synced_at INTEGER)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendars_from_system (source TEXT NOT NULL, series TEXT NOT NULL, name TEXT NOT NULL, \
                 system_key TEXT NOT NULL, parts TEXT NOT NULL, refused TEXT, PRIMARY KEY (source, series))",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The calendar's record, by the system's UIDs.
async fn calendar_record(tether: &Tether, source: &str) -> Result<HashMap<String, Kept>, MailError> {
    tether
        .do_query(
            "SELECT series, name, system_key, parts, refused FROM cera_calendars_from_system WHERE source = ?",
            params![source.to_owned()],
            |mut rows| {
                let mut found = HashMap::new();
                while let Ok(Some(row)) = rows.next() {
                    let read = || -> Result<Kept, mail_stash::rusqlite::Error> {
                        let parts: String = row.get(3)?;
                        Ok(Kept {
                            series: row.get(0)?,
                            name: row.get(1)?,
                            system_key: row.get(2)?,
                            parts: serde_json::from_str(&parts).unwrap_or_default(),
                            refused: row.get(4)?,
                        })
                    };
                    if let Ok(kept) = read() {
                        found.insert(kept.series.clone(), kept);
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Writes `text`, a backup of events about to be replaced or deleted in Proton, into `data`'s [`BACKUPS`], named for
/// the calendar and the time (UTC), readable by the person alone; gives its path.
fn write_backup(data: &Path, calendar: &str, text: &str) -> std::io::Result<PathBuf> {
    use std::io::Write as _;
    let folder = data.join(BACKUPS);
    std::fs::create_dir_all(&folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
    }
    let clean: String = calendar.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.').trim_start();
    let clean = if clean.is_empty() { "Calendar" } else { clean };
    let when = jiff::Timestamp::now().strftime("%Y-%m-%d %H.%M.%S");
    let mut path = folder.join(format!("{clean} {when}.ics"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{clean} {when} {n}.ics"));
        n += 1;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: &str) -> Vec<String> {
        vec![format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{lines}END:VCALENDAR\r\n")]
    }

    #[test]
    fn a_uid_in_proton_is_marked_says_nothing_of_the_system_s_and_keeps_a_split() {
        let uid = proton_uid("calendar-one", "lunch@example.org");
        assert!(uid.starts_with(MARK), "{uid}");
        assert!(!uid.contains("lunch") && !uid.contains("calendar-one"), "{uid}");
        assert_eq!(uid, proton_uid("calendar-one", "lunch@example.org"), "the same each run");
        assert_ne!(uid, proton_uid("calendar-two", "lunch@example.org"), "each calendar its own");
        let split = proton_uid("calendar-one", "lunch@example.org_R20270118T090000");
        assert_eq!(split, format!("{uid}_R20270118T090000"), "a split keeps its series' mark");
        assert_eq!(proton_uid("calendar-one", "lunch_R2027").len(), uid.len(), "not a split's suffix");
    }

    #[test]
    fn a_run_is_in_step_only_when_nothing_waits() {
        let quiet = Synced { unchanged: 4, ..Default::default() };
        assert_eq!(quiet.line(), "In step: 4 events");
        let waiting = Synced { unchanged: 1, held: vec![("a".to_owned(), "A".to_owned(), 6)], ..Default::default() };
        assert_eq!(waiting.line(), "6 deletions wait for you");
        let done = Synced { made: 1, deleted: 2, ..Default::default() };
        assert_eq!(done.line(), "1 event added, 2 deletions");
    }

    #[test]
    fn a_split_suffix_is_a_date_or_a_date_and_time() {
        assert_eq!(split_suffix("a_R20270118"), Some(("a", "R20270118")));
        assert_eq!(split_suffix("a_R20270118T090000"), Some(("a", "R20270118T090000")));
        assert_eq!(split_suffix("a_R2027011"), None);
        assert_eq!(split_suffix("_R20270118"), None);
        assert_eq!(split_suffix("a_Rose"), None);
        assert_eq!(split_suffix("plain"), None);
    }

    #[test]
    fn the_system_s_events_are_read_unfolded_with_their_alarms_and_without_old_zone_prefixes() {
        let found = components_of(&texts(
            "BEGIN:VTIMEZONE\r\nTZID:Europe/Copenhagen\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
             BEGIN:VEVENT\r\nUID:one\r\nSUMMARY:A long\r\n  title\r\nDTSTART;TZID=/freeassociation.sourceforge.net/Europe/Copenhagen:20270111T090000\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:two\r\nDTSTART;VALUE=DATE:20270112\r\nEND:VEVENT\r\n",
        ));
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].value("SUMMARY"), Some("A long title"));
        assert_eq!(found[0].get("DTSTART"), Some("DTSTART;TZID=Europe/Copenhagen:20270111T090000"));
        assert_eq!(found[0].alarms, vec![vec!["ACTION:DISPLAY".to_owned(), "TRIGGER:-PT15M".to_owned()]]);
        assert!(!found[0].lines.iter().any(|line| line.starts_with("TZID") || line.starts_with("BEGIN")), "{found:?}");
        assert_eq!(found[1].uid(), Some("two"));
    }

    #[test]
    fn a_series_key_ignores_what_says_nothing_of_the_event() {
        let one = components_of(&texts("BEGIN:VEVENT\r\nUID:one\r\nSUMMARY:Lunch\r\nDTSTAMP:20270101T000000Z\r\nSEQUENCE:1\r\nEND:VEVENT\r\n"));
        let restamped = components_of(&texts(
            "BEGIN:VEVENT\r\nDTSTAMP:20270301T000000Z\r\nSEQUENCE:4\r\nX-EVOLUTION-CALDAV-ETAG:abc\r\nSUMMARY:Lunch\r\nUID:one\r\nEND:VEVENT\r\n",
        ));
        let renamed = components_of(&texts("BEGIN:VEVENT\r\nUID:one\r\nSUMMARY:Dinner\r\nEND:VEVENT\r\n"));
        assert_eq!(system_key(&one), system_key(&restamped));
        assert_ne!(system_key(&one), system_key(&renamed));
    }

    #[test]
    fn a_part_is_named_by_its_occurrence_and_said_by_its_day() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let day = jiff::civil::date(2027, 1, 18);
        assert_eq!(part_name(None), "");
        assert_eq!(part_name(Some(Moment::Day(day))), "D20270118");
        assert_eq!(part_words("", &zone), "the series");
        assert_eq!(part_words("D20270118", &zone), "the occurrence of 18 January 2027");
        let at = day.at(9, 0, 0, 0).to_zoned(zone.clone()).expect("a time").timestamp();
        assert_eq!(part_words(&part_name(Some(Moment::At(at))), &zone), "the occurrence of 18 January 2027");
    }

    #[test]
    fn a_backup_is_named_for_its_calendar_and_kept_from_others() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = write_backup(folder.path(), "../Work: Team/Plans", "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").expect("written");
        let second = write_backup(folder.path(), "../Work: Team/Plans", "again").expect("written");
        assert_ne!(first, second, "never written over");
        assert_eq!(first.parent(), Some(folder.path().join(BACKUPS).as_path()));
        let name = first.file_name().and_then(|name| name.to_str()).expect("a name");
        assert!(name.starts_with("Work  Team Plans ") && name.ends_with(".ics"), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&first).expect("there").permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(folder.path().join(BACKUPS)).expect("there").permissions().mode() & 0o777, 0o700);
        }
    }
}

