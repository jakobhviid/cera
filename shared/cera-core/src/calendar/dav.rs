//! The calendars of the local DAV server (`crate::dav`; ARCHITECTURE.md, "The local CalDAV and CardDAV server").
//!
//! **One item per UID**: a series and its changed occurrences are one calendar object, as RFC 4791 has them, read
//! together from the store and written back as the window would change each.
//!
//! **Reading asks Proton nothing**: the events are the store's (the calendars filled whole by default), decrypted with
//! the keys the store keeps, as the system's calendar reads them (`mirror`). An event the store holds by its times
//! alone (changed elsewhere, its parts on their way) keeps its last ETag until it is whole again.
//!
//! **Writing is the window's own**: an event made, changed or deleted through `create_event`, `update_event`,
//! `delete_occurrences`, `update_occurrences`, `restore_occurrence` and `delete_event`, each one request as the web
//! calendar's, paced and guarded as every request of Cera's. What Proton cannot keep is refused with why, never left
//! out in silence: guests (Cera mails them; another app's change would not), extra dates (RDATE), a to-do, a category,
//! an attachment, a reminder Proton does not keep. What only a client keeps for itself (its stamps, its own `X-`
//! properties, free or busy) is not kept. An event with guests, or an invitation, is read-only to other apps.
//!
//! **Reminders** are the event's own, as VALARMs; an event with the calendar's default reminders shows none (Cera
//! rings them), and stays with the defaults while a client writes none.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use cera_calendar::import::{self as reading, Method, Ready};
use cera_calendar::recurrence::Moment;
use jiff::Zoned;
use mail_calendar_api_v1::CalendarEvent;
use mail_ical as ical;
use mail_stash::params;
use mail_stash::stash::{StashError, Tether};
use serde_json::{Value, json};

use super::edit::{self, EventFields, Occurrences, Reminder};
use super::{CalendarInfo, exporting, store};
use crate::core::OpenAccount;
use crate::dav::state::Current;
use crate::dav::xml::CALDAV;
use crate::dav::{Body, Condition, DavError, Written};
use crate::mail::{MailError, sdk};

/// One event of an item as the store keeps it: its ID, and Proton's event when the store holds it whole.
struct Member {
    id: String,
    start: i64,
    end: i64,
    raw: Option<Value>,
}

impl Member {
    /// Whether the event has guests or is an invitation, as Proton's own fields say (no decryption): its attendees'
    /// tokens or their parts. Deleting one would mail its guests (a cancellation, or a reply declining), so a client
    /// may only read it.
    fn has_guests(&self) -> bool {
        let listed = |field: &str| self.raw.as_ref().and_then(|raw| raw.get(field)).and_then(Value::as_array).is_some_and(|all| !all.is_empty());
        listed("Attendees") || listed("AttendeesEvents")
    }
}

/// The refusal of a write or a deletion of an event with guests: Cera's windows change it, and mail its guests.
fn guests_refusal() -> DavError {
    DavError::refused(crate::dav::xml::DAV, "need-privileges", "An event with guests, or an invitation, is changed or deleted in Cera, which mails its guests")
}

fn uid_of(raw: &Value, id: &str) -> String {
    raw["UID"].as_str().filter(|uid| !uid.is_empty()).unwrap_or(id).to_owned()
}

fn is_edit(raw: &Value) -> bool {
    !raw["RecurrenceID"].is_null()
}

/// The ETag of an item from its events as Proton gave them.
fn etag_of(members: &[Member]) -> Option<String> {
    let mut text = String::new();
    for member in members {
        let raw = member.raw.as_ref()?;
        text.push_str(&member.id);
        text.push('\n');
        text.push_str(&raw.to_string());
        text.push('\n');
    }
    Some(format!("\"{}\"", crate::dav::tag("event", &text)))
}

/// The table of which UID each event kept was last seen with, so an event the store holds by its times alone (no
/// UID) is known as its item's.
async fn key_table(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_dav_event_keys (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, key TEXT NOT NULL, \
                 PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn known_keys(tether: &mut Tether, calendar_id: &str) -> Result<HashMap<String, String>, MailError> {
    key_table(tether).await?;
    tether
        .do_query("SELECT event_id, key FROM cera_dav_event_keys WHERE calendar_id = ?", params![calendar_id.to_owned()], |mut rows| {
            let mut found = HashMap::new();
            while let Ok(Some(row)) = rows.next() {
                if let (Ok(id), Ok(key)) = (row.get::<_, String>(0), row.get::<_, String>(1)) {
                    found.insert(id, key);
                }
            }
            found
        })
        .await
        .map_err(sdk)
}

async fn keep_keys(tether: &mut Tether, calendar_id: &str, keys: Vec<(String, String)>, forgotten: Vec<String>) -> Result<(), MailError> {
    if keys.is_empty() && forgotten.is_empty() {
        return Ok(());
    }
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for id in forgotten {
                tx.execute("DELETE FROM cera_dav_event_keys WHERE calendar_id = ? AND event_id = ?", params![calendar.clone(), id]).await?;
            }
            for (id, key) in keys {
                tx.execute(
                    "INSERT INTO cera_dav_event_keys (calendar_id, event_id, key) VALUES (?, ?, ?) \
                     ON CONFLICT (calendar_id, event_id) DO UPDATE SET key = excluded.key",
                    params![calendar.clone(), id, key],
                )
                .await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The most changed occurrences a write makes or changes (a new series' changed occurrences, or a series' occurrences
/// left out, taken back or changed): each is a request of its own.
const MOST_EDITS_MADE: usize = 10;

/// A refusal of what an iCalendar object asks.
fn refused(why: impl Into<String>) -> DavError {
    DavError::refused(CALDAV, "valid-calendar-object-resource", why)
}

/// What a client's iCalendar object is, read and checked: its UID, its event and its changed occurrences, as Proton
/// keeps them (`cera_calendar::import`, the web calendar's reading).
#[derive(Debug)]
pub(crate) struct Incoming {
    pub uid: String,
    pub master: Option<Ready>,
    pub edits: Vec<Ready>,
}

/// The lengths of the words Proton keeps, in UTF-16 units as the web calendar counts them.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn unescaped(value: &str) -> String {
    value.replace("\\n", "\n").replace("\\N", "\n").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

/// The lines of an iCalendar text with folding undone.
fn unfolded(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ if line.is_empty() => {}
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

/// A property line's name in capitals, its parameters and its value.
fn split_line(line: &str) -> (String, &str, &str) {
    let mut quoted = false;
    let mut head_end = line.len();
    for (at, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                head_end = at;
                break;
            }
            _ => {}
        }
    }
    let head = &line[..head_end];
    let value = line.get(head_end + 1..).unwrap_or_default();
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    (name.to_ascii_uppercase(), params, value)
}

/// What the scan found that the reading must keep: reminders written, to be counted against those kept.
#[derive(Default)]
struct Scanned {
    alarms: usize,
}

/// Checks the object's parts and properties before it is read: anything Proton does not keep that the person would
/// lose is refused, by name.
fn scan(text: &str) -> Result<Scanned, DavError> {
    let mut stack: Vec<String> = Vec::new();
    let mut scanned = Scanned::default();
    let mut calendars = 0;
    for line in unfolded(text) {
        let (name, params, value) = split_line(&line);
        match name.as_str() {
            "BEGIN" => {
                let component = value.trim().to_ascii_uppercase();
                let inside = stack.last().map(String::as_str);
                match (inside, component.as_str()) {
                    (None, "VCALENDAR") => calendars += 1,
                    (Some("VCALENDAR"), "VEVENT" | "VTIMEZONE") | (Some("VEVENT"), "VALARM") | (Some("VTIMEZONE"), "STANDARD" | "DAYLIGHT") => {}
                    (Some("VCALENDAR"), "VTODO" | "VJOURNAL" | "VFREEBUSY" | "VAVAILABILITY") => {
                        return Err(DavError::refused(CALDAV, "supported-calendar-component", "Proton's calendars keep events only, not to-dos or journal entries"));
                    }
                    (_, other) => return Err(refused(format!("Proton does not keep a {other} here"))),
                }
                if component == "VALARM" {
                    scanned.alarms += 1;
                }
                stack.push(component);
            }
            "END" => {
                stack.pop();
            }
            _ => {
                let upper_value = value.trim().to_ascii_uppercase();
                match stack.last().map(String::as_str) {
                    Some("VCALENDAR") => {
                        if name == "METHOD" {
                            return Err(refused("A calendar object has no METHOD; invitations are answered in Cera"));
                        }
                    }
                    Some("VEVENT") => event_property(&name, params, value, &upper_value)?,
                    Some("VALARM") => match name.as_str() {
                        "ACTION" if !matches!(upper_value.as_str(), "DISPLAY" | "AUDIO" | "EMAIL") => {
                            return Err(refused(format!("Proton does not keep a reminder that does {upper_value}")));
                        }
                        "REPEAT" | "DURATION" => return Err(refused("Proton does not keep a reminder that repeats")),
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
    }
    if calendars != 1 || !stack.is_empty() {
        return Err(refused("The object is not one whole VCALENDAR"));
    }
    Ok(scanned)
}

/// Checks one of an event's properties.
fn event_property(name: &str, params: &str, value: &str, upper_value: &str) -> Result<(), DavError> {
    let words = |limit: usize, what: &str| {
        if units(unescaped(value).trim()) > limit { Err(refused(format!("The {what} is longer than Proton keeps ({limit} characters)"))) } else { Ok(()) }
    };
    match name {
        "UID" => {
            if units(value.trim()) > reading::MOST_UID {
                return Err(refused(format!("The UID is longer than Proton keeps ({} characters)", reading::MOST_UID)));
            }
            Ok(())
        }
        "SUMMARY" => words(reading::MOST_TITLE, "title"),
        "LOCATION" => words(reading::MOST_PLACE, "location"),
        "DESCRIPTION" => words(reading::MOST_NOTES, "description"),
        "DTSTART" | "DTEND" | "DURATION" | "RRULE" | "EXDATE" | "RECURRENCE-ID" => {
            if name == "RECURRENCE-ID" && params.to_ascii_uppercase().contains("RANGE=") {
                return Err(refused("Proton does not keep a change to this and following occurrences in one object"));
            }
            Ok(())
        }
        // What a client keeps for itself, or says of every event.
        "DTSTAMP" | "CREATED" | "LAST-MODIFIED" | "SEQUENCE" | "TRANSP" => Ok(()),
        "STATUS" if upper_value == "CONFIRMED" => Ok(()),
        "CLASS" if upper_value == "PUBLIC" => Ok(()),
        "PRIORITY" if upper_value == "0" => Ok(()),
        "ATTENDEE" | "ORGANIZER" => Err(refused("Guests are invited in Cera, which mails them; another app's event cannot have guests")),
        "RDATE" => Err(refused("Proton does not keep extra dates outside an event's rule (RDATE)")),
        "STATUS" => Err(refused(format!("Proton does not keep an event that is {upper_value}"))),
        "CLASS" => Err(refused("Proton does not keep an event's class; every event is private to the calendar's people")),
        _ if name.starts_with("X-") => Ok(()),
        other => Err(refused(format!("Proton does not keep an event's {other}"))),
    }
}

/// `text` read as Proton keeps it, or refused with why.
pub(crate) fn incoming(text: &str) -> Result<Incoming, DavError> {
    let scanned = scan(text)?;
    let zone = jiff::tz::TimeZone::system().iana_name().map_or_else(|| "UTC".to_owned(), str::to_owned);
    let prepared = reading::prepare("item.ics", text.as_bytes(), &zone, jiff::Timestamp::now()).map_err(|error| refused(error.to_string()))?;
    if prepared.method != Method::Publish {
        return Err(refused("Invitations are answered in Cera"));
    }
    if let Some(problem) = prepared.problems.first() {
        return Err(refused(problem.text()));
    }
    if prepared.hidden > 0 {
        return Err(refused("The event's rule leaves it no occurrence"));
    }
    let kept: usize = prepared.events.iter().chain(&prepared.edits).map(|ready| ready.reminders.as_ref().map_or(0, Vec::len)).sum();
    if kept < scanned.alarms {
        return Err(refused("A reminder is one Proton does not keep: after the start, from the end, a duplicate, or more than ten"));
    }
    let mut events = prepared.events;
    if events.len() > 1 {
        return Err(refused("One object holds one event and its changed occurrences"));
    }
    let master = events.pop();
    let uid = |ready: &Ready| ready.event.uid.as_ref().map(|uid| uid.value.as_str().to_owned()).unwrap_or_default();
    let key = master.as_ref().map(uid).or_else(|| prepared.edits.first().map(uid)).ok_or_else(|| refused("The object holds no event"))?;
    if key.is_empty() || prepared.edits.iter().any(|edit| uid(edit) != key) {
        return Err(refused("Every event of one object has the same UID"));
    }
    let mut seen = BTreeSet::new();
    for edit in &prepared.edits {
        let Some(moment) = edit.event.recurrence_id.as_ref().and_then(|id| moment_of(&id.value)) else { return Err(refused("A changed occurrence names no occurrence")) };
        if !seen.insert(moment_key(moment)) {
            return Err(refused("One occurrence is changed twice"));
        }
    }
    Ok(Incoming { uid: key, master, edits: prepared.edits })
}

fn moment_of(value: &ical::DateOrDt) -> Option<Moment> {
    match value {
        ical::DateOrDt::Date(date) => Some(Moment::Day(jiff::civil::Date::from(*date))),
        at @ ical::DateOrDt::DateTime(_) => Zoned::try_from(at.clone()).ok().map(|at| Moment::At(at.timestamp())),
    }
}

/// A moment as a key that orders and compares.
fn moment_key(moment: Moment) -> String {
    match moment {
        Moment::Day(day) => format!("d{day}"),
        Moment::At(at) => format!("t{}", at.as_second()),
    }
}

fn exdate_moments(event: &ical::VEvent) -> BTreeMap<String, Moment> {
    let mut found = BTreeMap::new();
    for exdate in &event.exdates {
        let values: Vec<ical::DateOrDt> = match exdate {
            ical::ExDate::Dates(dates) => dates.iter().map(|date| ical::DateOrDt::Date(*date)).collect(),
            ical::ExDate::DateTimes(form, times) => {
                times.iter().map(|(date, time)| ical::DateOrDt::DateTime(ical::DateTime { date: *date, time: *time, form: form.clone() })).collect()
            }
        };
        for moment in values.iter().filter_map(moment_of) {
            found.insert(moment_key(moment), moment);
        }
    }
    found
}

fn text(value: Option<&ical::Text>) -> String {
    value.map(|text| text.as_str().to_owned()).unwrap_or_default()
}

/// The reminders a client wrote, as Proton keeps them.
fn reminders_of(ready: &Ready) -> Vec<Reminder> {
    ready
        .reminders
        .iter()
        .flatten()
        .filter_map(|(by_email, trigger)| Reminder::from_json(&json!({ "Type": u8::from(!*by_email), "Trigger": trigger })))
        .collect()
}

/// An event as the store has it, opened: what the window would show and what a GET showed.
struct Opened {
    id: String,
    fields: EventFields,
    vevent: ical::VEvent,
    raw: Value,
}

/// What a client's `ready` says, as the window's fields; against `old`, what it was, each field the client left as a
/// GET showed it keeps the event's own (its conference, its default reminders).
fn fields_from(ready: &Ready, old: Option<&Opened>) -> Result<EventFields, DavError> {
    let event = &ready.event;
    let title = text(event.summary.as_ref().map(|summary| &summary.value));
    let location = text(event.location.as_ref().map(|location| &location.value));
    let description = text(event.description.as_ref().map(|description| &description.value));
    let when = edit::when(event).map_err(|error| refused(error.to_string()))?;
    let repeat = if event.recurrence_id.is_some() { None } else { event.rrule.clone().map(edit::rule_text) };
    let reminders = reminders_of(ready);
    let Some(old) = old else {
        return Ok(EventFields {
            title,
            location,
            description,
            when,
            repeat,
            reminders: Some(reminders),
            attendees: Vec::new(),
            conference: None,
        });
    };
    let shown = |value: Option<&ical::Text>| text(value);
    let kept = &old.fields;
    let shown_reminders = kept.reminders.clone().unwrap_or_default();
    let description = if description == shown(old.vevent.description.as_ref().map(|description| &description.value)) {
        kept.description.clone()
    } else if kept.conference.is_some() {
        cera_calendar::conference::without_details(&description).trim().to_owned()
    } else {
        description
    };
    Ok(EventFields {
        title: if title == shown(old.vevent.summary.as_ref().map(|summary| &summary.value)) { kept.title.clone() } else { title },
        location: if location == shown(old.vevent.location.as_ref().map(|location| &location.value)) { kept.location.clone() } else { location },
        description,
        when: if when == kept.when { kept.when.clone() } else { when },
        repeat: if repeat == kept.repeat { kept.repeat.clone() } else { repeat },
        reminders: if reminders == shown_reminders { kept.reminders.clone() } else { Some(reminders) },
        attendees: kept.attendees.clone(),
        // Another app cannot add or take away a video conference: Proton deletes a Proton Meet meeting taken off.
        conference: kept.conference.clone(),
    })
}

impl OpenAccount {
    /// The item `key` read fresh from Proton, in one request, and kept in the store as Proton has it now: an event
    /// changed or deleted elsewhere since the store last heard.
    async fn dav_fresh(&self, calendar_id: &str, key: &str) -> Result<(), DavError> {
        let now = self.chain_raw(calendar_id, key).await?;
        let kept: BTreeSet<String> = now.iter().filter_map(|raw| raw["ID"].as_str().map(str::to_owned)).collect();
        let mut tether = self.context().user_stash().connection();
        for raw in &now {
            store::keep_event(&mut tether, calendar_id, raw).await?;
        }
        let before = self.dav_members(calendar_id).await?.remove(key).unwrap_or_default();
        for member in before.iter().filter(|member| !kept.contains(&member.id)) {
            store::forget_event(&mut tether, calendar_id, &member.id).await?;
        }
        Ok(())
    }

    /// Whether any of `members` has guests or an organizer, read from the events themselves (the store's, no
    /// request): an invitation names its organizer though Proton may list no attendee of it.
    async fn dav_guests(&self, calendar_id: &str, members: &[Member]) -> Result<bool, DavError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let Some((bootstrap, keys)) = self.unlocked_kept(&pgp, calendar_id).await? else {
            return Err(DavError::Unavailable("The calendar has not been read on this computer yet".to_owned()));
        };
        for member in members {
            let Some(raw) = &member.raw else { continue };
            let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(|_| DavError::Internal("an event could not be read".to_owned()))?;
            let vevent = keys.decrypt(self, &pgp, &bootstrap, &event).await?;
            if !vevent.attendees.is_empty() || vevent.organizer.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The events of `calendar_id` the store keeps, by UID, with the store's times. No request.
    async fn dav_members(&self, calendar_id: &str) -> Result<BTreeMap<String, Vec<Member>>, MailError> {
        let mut tether = self.context().user_stash().connection();
        let rows = store::kept_rows(&mut tether, calendar_id).await?;
        let known = known_keys(&mut tether, calendar_id).await?;
        let mut groups: BTreeMap<String, Vec<Member>> = BTreeMap::new();
        let mut learned = Vec::new();
        let ids: BTreeSet<String> = rows.iter().map(|row| row.id.clone()).collect();
        for row in rows {
            let raw = row.raw.as_deref().and_then(|raw| serde_json::from_str::<Value>(raw).ok());
            let key = match &raw {
                Some(raw) => {
                    let key = uid_of(raw, &row.id);
                    if known.get(&row.id) != Some(&key) {
                        learned.push((row.id.clone(), key.clone()));
                    }
                    key
                }
                // By its times alone: its item is the one it was last seen in, or none yet.
                None => match known.get(&row.id) {
                    Some(key) => key.clone(),
                    None => continue,
                },
            };
            groups.entry(key).or_default().push(Member { id: row.id, start: row.start, end: row.end, raw });
        }
        let forgotten: Vec<String> = known.keys().filter(|id| !ids.contains(*id)).cloned().collect();
        keep_keys(&mut tether, calendar_id, learned, forgotten).await?;
        for members in groups.values_mut() {
            // The series first, then its changed occurrences in order of their IDs.
            members.sort_by_key(|member| (member.raw.as_ref().is_some_and(is_edit), member.id.clone()));
        }
        Ok(groups)
    }

    /// The items of `calendar_id` now, for a listing: their ETags and spans. No request.
    pub(crate) async fn dav_events(&self, calendar_id: &str) -> Result<BTreeMap<String, Current>, MailError> {
        let groups = self.dav_members(calendar_id).await?;
        Ok(groups
            .into_iter()
            .map(|(key, members)| {
                let start = members.iter().map(|member| member.start).min();
                let end = members.iter().map(|member| member.end).max();
                let span = start.zip(end);
                (key, Current { etag: etag_of(&members), span, read_only: members.iter().any(Member::has_guests) })
            })
            .collect())
    }

    /// The items `keys` of `calendar`, each its iCalendar text or why not. No request.
    pub(crate) async fn dav_read_events(&self, calendar: &CalendarInfo, keys: &[String]) -> Result<Vec<Result<Body, DavError>>, MailError> {
        let mut groups = self.dav_members(&calendar.id).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let unlocked = self.unlocked_kept(&pgp, &calendar.id).await?;
        let mut out = Vec::new();
        for key in keys {
            let Some(members) = groups.remove(key) else {
                out.push(Err(DavError::NotFound));
                continue;
            };
            let Some(etag) = etag_of(&members) else {
                out.push(Err(DavError::Unavailable("The event is still on its way from Proton".to_owned())));
                continue;
            };
            let Some((bootstrap, keys)) = &unlocked else {
                out.push(Err(DavError::Unavailable("The calendar has not been read on this computer yet".to_owned())));
                continue;
            };
            let mut data = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
            data.push_str(&edit::folded(&format!("PRODID:-//Cera//cera-core {}//EN", crate::product::VERSION)));
            data.push_str("CALSCALE:GREGORIAN\r\n");
            let mut whole = true;
            for member in &members {
                let Some(raw) = &member.raw else { continue };
                let Ok(event) = serde_json::from_value::<CalendarEvent>(raw.clone()) else {
                    whole = false;
                    break;
                };
                let mut vevent = match keys.decrypt(self, &pgp, bootstrap, &event).await {
                    Ok(vevent) => vevent,
                    Err(error) => {
                        tracing::warn!(%error, "an event for another app did not decrypt");
                        whole = false;
                        break;
                    }
                };
                vevent.alarms.clear();
                let title = text(vevent.summary.as_ref().map(|summary| &summary.value));
                let reminders: Vec<Value> = raw["Notifications"].as_array().cloned().unwrap_or_default();
                let Some(text) = exporting::vevent_with(&edit::ics(vevent), &exporting::alarms(&reminders, &title, &calendar.email)) else {
                    whole = false;
                    break;
                };
                data.push_str(&text);
            }
            data.push_str("END:VCALENDAR\r\n");
            out.push(if whole { Ok(Body { etag, content_type: "text/calendar; charset=utf-8", data }) } else { Err(DavError::Internal("an event did not decrypt".to_owned())) });
        }
        Ok(out)
    }

    /// The events of the item `key`, opened from the store: the series (if kept) and its changed occurrences.
    async fn dav_opened(&self, calendar_id: &str, key: &str) -> Result<(Option<Opened>, Vec<(Moment, Opened)>), DavError> {
        let mut groups = self.dav_members(calendar_id).await?;
        let members = groups.remove(key).ok_or(DavError::NotFound)?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) =
            self.unlocked_kept(&pgp, calendar_id).await?.ok_or_else(|| DavError::Unavailable("The calendar has not been read on this computer yet".to_owned()))?;
        let mut master = None;
        let mut edits = Vec::new();
        for member in members {
            let raw = member.raw.ok_or_else(|| DavError::Unavailable("The event is still on its way from Proton".to_owned()))?;
            let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(|error| DavError::Internal(error.to_string()))?;
            let (vevent, texts) = keys.decrypt_parts(self, &pgp, &bootstrap, &event).await?;
            let fields = edit::fields_of(&vevent, &raw, &texts)?;
            let has_guests = !vevent.attendees.is_empty() || vevent.organizer.is_some() || raw["Attendees"].as_array().is_some_and(|all| !all.is_empty());
            if has_guests {
                return Err(guests_refusal());
            }
            let opened = Opened { id: member.id, fields, vevent, raw };
            match opened.vevent.recurrence_id.as_ref().and_then(|id| moment_of(&id.value)) {
                Some(moment) if is_edit(&opened.raw) => edits.push((moment, opened)),
                _ => master = Some(opened),
            }
        }
        Ok((master, edits))
    }

    /// Writes a client's object `incoming` as the item `key` (none for a new one), if `condition` holds; gives what it
    /// did. Each change is the window's own, one request as the web calendar's.
    pub(crate) async fn dav_write_event(&self, calendar: &CalendarInfo, incoming: Incoming, condition: &Condition) -> Result<Written, DavError> {
        let mut current = self.dav_events(&calendar.id).await?;
        if current.get(&incoming.uid).is_some_and(|now| now.read_only) {
            return Err(guests_refusal());
        }
        if condition.if_match.is_some() && current.contains_key(&incoming.uid) {
            // Checked against Proton's copy: a change another device made that the store has not brought yet is not
            // written over (as Contacts' editor reads the card fresh). Only when the client asks for it.
            if !condition.holds(current.get(&incoming.uid).and_then(|now| now.etag.as_deref())) {
                return Err(DavError::PreconditionFailed);
            }
            self.dav_fresh(&calendar.id, &incoming.uid).await?;
            current = self.dav_events(&calendar.id).await?;
            if current.get(&incoming.uid).is_some_and(|now| now.read_only) {
                return Err(guests_refusal());
            }
        }
        let etag = match current.get(&incoming.uid) {
            Some(Current { etag: None, .. }) => return Err(DavError::Unavailable("The event is still on its way from Proton".to_owned())),
            Some(Current { etag: Some(etag), .. }) => Some(etag.clone()),
            None => None,
        };
        if !condition.holds(etag.as_deref()) {
            return Err(DavError::PreconditionFailed);
        }
        if etag.is_none() {
            self.dav_create(&calendar.id, incoming).await?;
            return Ok(Written::Created);
        }
        self.dav_update(&calendar.id, incoming).await?;
        Ok(Written::Replaced)
    }

    async fn dav_create(&self, calendar_id: &str, incoming: Incoming) -> Result<(), DavError> {
        let master = incoming.master.ok_or_else(|| refused("A changed occurrence cannot be made without its event"))?;
        if incoming.edits.len() > MOST_EDITS_MADE {
            return Err(refused(format!("A new series is made with {MOST_EDITS_MADE} changed occurrences at most; make it, then change the others")));
        }
        let fields = fields_from(&master, None)?;
        // Its EXDATEs in the event made, one request as the web calendar's import, never one each.
        let id = self.create_event_with(calendar_id, &fields, Some(&incoming.uid), &master.event.exdates).await?;
        for edit in &incoming.edits {
            let Some(moment) = edit.event.recurrence_id.as_ref().and_then(|id| moment_of(&id.value)) else { continue };
            self.update_occurrences(calendar_id, &id, moment, Occurrences::This, &fields_from(edit, None)?).await?;
        }
        Ok(())
    }

    async fn dav_update(&self, calendar_id: &str, incoming: Incoming) -> Result<(), DavError> {
        let (old_master, old_edits) = self.dav_opened(calendar_id, &incoming.uid).await?;
        let (Some(old), Some(new)) = (old_master, incoming.master.as_ref()) else {
            return Err(refused("The object must hold the event itself, as it was read"));
        };
        let fields = fields_from(new, Some(&old))?;
        let moved = fields.when != old.fields.when || fields.repeat != old.fields.repeat;
        let old_exdates = exdate_moments(&old.vevent);
        let new_exdates = exdate_moments(&new.event);
        let new_edits: BTreeMap<String, (Moment, &Ready)> = incoming
            .edits
            .iter()
            .filter_map(|edit| edit.event.recurrence_id.as_ref().and_then(|id| moment_of(&id.value)).map(|moment| (moment_key(moment), (moment, edit))))
            .collect();
        let old_edits: BTreeMap<String, (Moment, Opened)> = old_edits.into_iter().map(|(moment, opened)| (moment_key(moment), (moment, opened))).collect();
        if moved && (!new_edits.is_empty() || new_exdates != old_exdates && !new_exdates.is_empty()) {
            return Err(refused("A series given a new time or rule loses its changed occurrences: change the series alone, then its occurrences"));
        }
        // Each occurrence left out, taken back or changed is a request of its own: a few to a write.
        let steps = new_exdates.keys().filter(|key| !old_exdates.contains_key(*key)).count()
            + old_exdates.keys().filter(|key| !new_exdates.contains_key(*key)).count()
            + new_edits.len()
            + old_edits.keys().filter(|key| !new_edits.contains_key(*key)).count();
        if steps > MOST_EDITS_MADE {
            return Err(refused(format!("{MOST_EDITS_MADE} occurrences at most are changed in one write")));
        }
        if fields != old.fields {
            self.update_event(calendar_id, &old.id, &fields).await?;
        }
        if moved {
            return Ok(());
        }
        for (key, moment) in &new_exdates {
            if !old_exdates.contains_key(key) {
                self.delete_occurrences(calendar_id, &old.id, *moment, Occurrences::This).await?;
            }
        }
        for (key, moment) in &old_exdates {
            if !new_exdates.contains_key(key) {
                self.restore_occurrence(calendar_id, &incoming.uid, *moment, None).await?;
            }
        }
        for (key, (moment, edit)) in &new_edits {
            if new_exdates.contains_key(key) {
                return Err(refused("An occurrence left out of the series cannot be changed too"));
            }
            match old_edits.get(key) {
                Some((_, opened)) => {
                    let changed = fields_from(edit, Some(opened))?;
                    if changed != opened.fields {
                        self.update_event(calendar_id, &opened.id, &changed).await?;
                    }
                }
                None => {
                    self.update_occurrences(calendar_id, &old.id, *moment, Occurrences::This, &fields_from(edit, Some(&old))?).await?;
                }
            }
        }
        // A changed occurrence the client took out goes back to what the series says (one left out went with its EXDATE).
        for (key, (_, opened)) in &old_edits {
            if !new_edits.contains_key(key) && !new_exdates.contains_key(key) {
                self.delete_event(calendar_id, &opened.id).await?;
            }
        }
        Ok(())
    }

    /// Deletes the item `key` of `calendar_id`, if `condition` holds: the series with its changed occurrences, as the
    /// window deletes all of a series.
    pub(crate) async fn dav_remove_event(&self, calendar_id: &str, key: &str, condition: &Condition) -> Result<(), DavError> {
        let mut groups = self.dav_members(calendar_id).await?;
        let mut members = groups.remove(key).ok_or(DavError::NotFound)?;
        // Deleting one with guests would mail them (`before_delete`): never from another app.
        if members.iter().any(Member::has_guests) || self.dav_guests(calendar_id, &members).await? {
            return Err(guests_refusal());
        }
        let Some(etag) = etag_of(&members) else { return Err(DavError::Unavailable("The event is still on its way from Proton".to_owned())) };
        if !condition.holds(Some(&etag)) {
            return Err(DavError::PreconditionFailed);
        }
        if condition.if_match.is_some() {
            self.dav_fresh(calendar_id, key).await?;
            members = self.dav_members(calendar_id).await?.remove(key).ok_or(DavError::NotFound)?;
            if members.iter().any(Member::has_guests) || self.dav_guests(calendar_id, &members).await? {
                return Err(guests_refusal());
            }
            if !condition.holds(etag_of(&members).as_deref()) {
                return Err(DavError::PreconditionFailed);
            }
        }
        let master = members.iter().find(|member| member.raw.as_ref().is_some_and(|raw| !is_edit(raw)));
        match master {
            Some(master) => self.delete_event(calendar_id, &master.id).await?,
            None => {
                for member in &members {
                    self.delete_event(calendar_id, &member.id).await?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(event: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Mozilla.org/NONSGML Mozilla Calendar V1.1//EN\r\n{event}END:VCALENDAR\r\n")
    }

    /// As Thunderbird writes a new event, with its time zone and its own properties.
    const THUNDERBIRD: &str = "BEGIN:VTIMEZONE\r\nTZID:Europe/Copenhagen\r\nX-LIC-LOCATION:Europe/Copenhagen\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:+0200\r\n\
        TZOFFSETTO:+0100\r\nTZNAME:CET\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
        BEGIN:VEVENT\r\nCREATED:20261228T090000Z\r\nLAST-MODIFIED:20261228T090000Z\r\nDTSTAMP:20261228T090000Z\r\nUID:b1c2-thunderbird\r\n\
        SUMMARY:Planning\r\nDTSTART;TZID=Europe/Copenhagen:20261230T100000\r\nDTEND;TZID=Europe/Copenhagen:20261230T110000\r\n\
        TRANSP:OPAQUE\r\nX-MOZ-GENERATION:1\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;VALUE=DURATION:-PT15M\r\nDESCRIPTION:Planning\r\n\
        X-MOZ-LASTACK:20261228T090000Z\r\nEND:VALARM\r\nEND:VEVENT\r\n";

    #[test]
    fn a_clients_event_is_read_as_proton_keeps_it() {
        let read = incoming(&object(THUNDERBIRD)).expect("read");
        assert_eq!(read.uid, "b1c2-thunderbird");
        let master = read.master.expect("the event");
        let fields = fields_from(&master, None).expect("fields");
        assert_eq!(fields.title, "Planning");
        assert_eq!(fields.reminders, Some(vec![Reminder { minutes_before: 15, by_email: false }]));
        let start = jiff::civil::date(2026, 12, 30).at(10, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time");
        let end = jiff::civil::date(2026, 12, 30).at(11, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time");
        assert_eq!(fields.when, edit::When::Timed { start, end });
        assert!(read.edits.is_empty());
    }

    #[test]
    fn what_proton_cannot_keep_is_refused_by_name() {
        let with = |line: &str| object(&THUNDERBIRD.replace("TRANSP:OPAQUE\r\n", &format!("TRANSP:OPAQUE\r\n{line}\r\n")));
        let why = |text: String| match incoming(&text) {
            Err(DavError::Forbidden { why, .. }) => why,
            other => panic!("not refused: {other:?}"),
        };
        assert!(why(with("ATTENDEE;CN=Anna:mailto:anna@example.com")).contains("Guests"));
        assert!(why(with("CATEGORIES:Work")).contains("CATEGORIES"));
        assert!(why(with("RDATE:20270105T100000Z")).contains("RDATE"));
        assert!(why(with("STATUS:TENTATIVE")).contains("TENTATIVE"));
        assert!(why(with(&format!("SUMMARY:{}", "x".repeat(300)))).contains("title"));
        let todo = object("BEGIN:VTODO\r\nUID:t\r\nSUMMARY:Do\r\nEND:VTODO\r\n");
        assert!(matches!(incoming(&todo), Err(DavError::Forbidden { condition: Some((CALDAV, "supported-calendar-component")), .. })));
        let after = THUNDERBIRD.replace("TRIGGER;VALUE=DURATION:-PT15M", "TRIGGER;RELATED=END:PT5M");
        assert!(why(object(&after)).contains("reminder"));
        let method = object(THUNDERBIRD).replace("VERSION:2.0\r\n", "VERSION:2.0\r\nMETHOD:REQUEST\r\n");
        assert!(why(method).contains("METHOD"));
        // A client's own properties and the stamps are not the person's: kept out, not refused.
        assert!(incoming(&with("X-APPLE-TRAVEL-ADVISORY-BEHAVIOR:AUTOMATIC")).is_ok());
        assert!(incoming(&with("CLASS:PUBLIC")).is_ok());
    }

    /// As DAVx5 writes a weekly series with one occurrence moved and one left out.
    #[test]
    fn a_series_with_its_changed_occurrences_is_one_object() {
        let series = "BEGIN:VEVENT\r\nUID:weekly-1\r\nDTSTAMP:20261228T090000Z\r\nSUMMARY:Standup\r\nDTSTART;TZID=Europe/Copenhagen:20261228T090000\r\n\
            DTEND;TZID=Europe/Copenhagen:20261228T091500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE;TZID=Europe/Copenhagen:20270111T090000\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:weekly-1\r\nDTSTAMP:20261228T090000Z\r\nRECURRENCE-ID;TZID=Europe/Copenhagen:20270104T090000\r\nSUMMARY:Standup, later\r\n\
            DTSTART;TZID=Europe/Copenhagen:20270104T100000\r\nDTEND;TZID=Europe/Copenhagen:20270104T101500\r\nEND:VEVENT\r\n";
        let read = incoming(&object(series)).expect("read");
        let master = read.master.expect("the series");
        assert_eq!(fields_from(&master, None).expect("fields").repeat.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
        let left_out: Vec<Moment> = exdate_moments(&master.event).into_values().collect();
        let eleventh = jiff::civil::date(2027, 1, 11).at(9, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time");
        assert_eq!(left_out, [Moment::At(eleventh.timestamp())]);
        assert_eq!(read.edits.len(), 1);
        let moved = fields_from(&read.edits[0], None).expect("fields");
        assert_eq!((moved.title.as_str(), moved.repeat.as_deref()), ("Standup, later", None));
        let twice = series.replace("UID:weekly-1\r\nDTSTAMP:20261228T090000Z\r\nRECURRENCE-ID", "UID:weekly-2\r\nDTSTAMP:20261228T090000Z\r\nRECURRENCE-ID");
        assert!(matches!(incoming(&object(&twice)), Err(DavError::Forbidden { .. })), "two UIDs in one object");
    }
}
