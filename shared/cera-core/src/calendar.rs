//! An open account's calendars, read from Proton (ARCHITECTURE.md, "Calendar"): the list of calendars, and one range
//! of events fetched as Proton's web calendar fetches it and kept in the calendar's store (`store`), decrypted with
//! the calendar's key, and expanded into occurrences by `cera_calendar::recurrence`.

use std::collections::HashMap;

use cera_calendar::recurrence::{Occurrence, Recurrence};
use jiff::Zoned;
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent, CalendarId, ProtonCalendar as _};
use mail_core_api::services::proton::AddressId;
use mail_crypto_calendar::{CalendarEventDecryptor, EncryptedIcsRef, KeyPackets, LockedCalendarKey};
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_crypto_inbox::proton_crypto_account::keys::{AddressKeySelector, UnlockedAddressKeys};
use mail_ical::{VCalendar, VEvent};
use mail_muon::http::HttpReqExt as _;
use serde::Deserialize;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

mod edit;
mod poll;
mod reminders;
mod setup;
mod store;
pub use edit::{EventFields, Invitee, OfflineChange, Occurrences, RefusedChange, Reminder, Reply, ReplyState, When};
pub use poll::{KEPT_INTERVAL, PollPlan};
pub use reminders::{DueReminder, LOOK_AHEAD};
pub use setup::{CALENDAR_COLOURS, FIRST_CALENDAR_NAME};

/// One of the account's calendars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarInfo {
    pub id: String,
    pub name: String,
    /// `#rrggbb`, as the person chose it.
    pub color: String,
}

/// One occurrence of an event in a range.
#[derive(Clone, Debug)]
pub struct EventOccurrence {
    pub calendar_id: String,
    pub event_id: String,
    pub summary: String,
    pub location: Option<String>,
    /// Whether the event repeats.
    pub recurring: bool,
    /// Whether it was cancelled (`STATUS:CANCELLED`): an invitation its organizer called off stays in the invited
    /// person's calendar, which the web calendar shows struck through until they remove it.
    pub cancelled: bool,
    pub occurrence: Occurrence,
}

/// The event kinds Proton answers apart for a range, all four asked for, as the web calendar does
/// (`getPaginatedEvents.ts`): timed events inside the range and begun before it, all-day ones the same.
const EVENT_KINDS: [u8; 4] = [0, 1, 2, 3];

/// Events per page, as the web calendar asks.
const PAGE_SIZE: &str = "100";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Calendars {
    calendars: Vec<RawCalendar>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawCalendar {
    #[serde(rename = "ID")]
    id: String,
    members: Vec<RawMember>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawMember {
    name: String,
    color: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct EventsPage {
    events: Vec<serde_json::Value>,
    more: u8,
}

impl OpenAccount {
    /// The account's calendars, with the name and colour the person gave each.
    pub async fn calendars(&self) -> Result<Vec<CalendarInfo>, MailError> {
        let request = crate::api::get("/calendar/v1", &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let calendars: Calendars = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        Ok(calendars
            .calendars
            .into_iter()
            .map(|calendar| {
                let member = calendar.members.into_iter().next();
                CalendarInfo {
                    id: calendar.id,
                    name: member.as_ref().map(|member| member.name.clone()).unwrap_or_default(),
                    color: member.map(|member| member.color).unwrap_or_default(),
                }
            })
            .collect())
    }

    /// The occurrences in one calendar from `from` to `to`, decrypted, sorted by start. `zone` is the person's: the
    /// range Proton answers for is read in it, and floating times are placed in it.
    pub async fn occurrences(
        &self,
        calendar_id: &str,
        from: &Zoned,
        to: &Zoned,
    ) -> Result<Vec<EventOccurrence>, MailError> {
        let events = self.kept_events(calendar_id, from, to).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let zone = from.time_zone().clone();

        let mut decrypted = Vec::new();
        for event in &events {
            match keys.decrypt(self, &pgp, &bootstrap, event).await {
                Ok(vevent) => decrypted.push((event, vevent)),
                // One event that cannot be read does not hide the others; the log says which.
                Err(error) => tracing::warn!(event = %event.id, %error, "a calendar event could not be read"),
            }
        }

        // An override (an event with a RECURRENCE-ID) replaces one occurrence of its series.
        let mut overridden: HashMap<String, Vec<cera_calendar::recurrence::Moment>> = HashMap::new();
        for (_, vevent) in &decrypted {
            if let (Some(uid), Ok(Some(moment))) = (uid_of(vevent), Recurrence::overridden_moment(vevent, &zone)) {
                overridden.entry(uid).or_default().push(moment);
            }
        }

        let mut found = Vec::new();
        for (event, vevent) in decrypted {
            let mut recurrence = match Recurrence::new(&vevent, &zone) {
                Ok(recurrence) => recurrence,
                Err(error) => {
                    tracing::warn!(event = %event.id, %error, "a calendar event's times could not be read");
                    continue;
                }
            };
            if vevent.recurrence_id.is_none() {
                for moment in uid_of(&vevent).and_then(|uid| overridden.get(&uid)).into_iter().flatten() {
                    recurrence.exclude(*moment);
                }
            }
            let summary = vevent.summary.as_ref().map(|summary| summary.value.as_str().to_owned()).unwrap_or_default();
            let location = vevent.location.as_ref().map(|location| location.value.as_str().to_owned());
            for occurrence in recurrence.between(from, to).map_err(sdk)? {
                found.push(EventOccurrence {
                    calendar_id: calendar_id.to_owned(),
                    event_id: event.id.to_string(),
                    summary: summary.clone(),
                    location: location.clone(),
                    recurring: vevent.rrule.is_some(),
                    cancelled: vevent.status == Some(mail_ical::Status::Cancelled),
                    occurrence,
                });
            }
        }
        found.sort_by_key(|found| found.occurrence.moment);
        Ok(found)
    }

    /// The events touching the range from the calendar's store, the range fetched first if the store has not got
    /// all of it, and each event known only by its times fetched again by itself.
    async fn kept_events(&self, calendar_id: &str, from: &Zoned, to: &Zoned) -> Result<Vec<CalendarEvent>, MailError> {
        let (start, end) = (from.timestamp().as_second(), to.timestamp().as_second());
        let mut tether = self.context().user_stash().connection();
        if !store::covers(&mut tether, calendar_id, start, end).await? {
            if store::since(&mut tether, calendar_id).await?.is_none() {
                // The change log is followed from before the fetch, so nothing between the two is missed.
                let latest = self.calendar_latest(calendar_id).await?;
                store::keep_since(&mut tether, calendar_id, &latest).await?;
            }
            let fetched = self.events_between(calendar_id, from, to).await?;
            store::keep_range(&mut tether, calendar_id, start, end, &fetched).await?;
        }
        let mut events = Vec::new();
        for (id, raw) in store::events(&mut tether, calendar_id, start, end).await? {
            let raw = match raw {
                Some(raw) => raw,
                None => match self.stored_event(calendar_id, &id).await {
                    Ok(raw) => {
                        store::keep_event(&mut tether, calendar_id, &raw).await?;
                        raw
                    }
                    Err(error) => {
                        // Gone since the change that named it; the log will say so too.
                        tracing::warn!(event = %id, %error, "a changed calendar event could not be fetched");
                        store::forget_event(&mut tether, calendar_id, &id).await?;
                        continue;
                    }
                },
            };
            match serde_json::from_value::<CalendarEvent>(raw) {
                Ok(event) => events.push(event),
                Err(error) => tracing::warn!(event = %id, %error, "a kept calendar event could not be read"),
            }
        }
        Ok(events)
    }

    /// Every event Proton has touching the range, in pages, as Proton gives them.
    async fn events_between(&self, calendar_id: &str, from: &Zoned, to: &Zoned) -> Result<Vec<serde_json::Value>, MailError> {
        let path = format!("/calendar/v1/{calendar_id}/events");
        let start = from.timestamp().as_second().max(0).to_string();
        let end = to.timestamp().as_second().max(0).to_string();
        let zone = from.time_zone().iana_name().unwrap_or("UTC").to_owned();
        let mut events = Vec::new();
        for kind in EVENT_KINDS {
            let kind = kind.to_string();
            let mut page = 0u32;
            loop {
                let page_number = page.to_string();
                let query = [
                    ("Start", start.as_str()),
                    ("End", end.as_str()),
                    ("Timezone", zone.as_str()),
                    ("Type", kind.as_str()),
                    ("PageSize", PAGE_SIZE),
                    ("Page", page_number.as_str()),
                ];
                let request = crate::api::get(&path, &query).map_err(sdk)?;
                let response = request.send_with(self.context().session()).await.map_err(sdk)?;
                let answer: EventsPage = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
                events.extend(answer.events);
                if answer.more != 1 {
                    break;
                }
                page += 1;
            }
        }
        // An event can come under two kinds; keep each once.
        let mut seen = std::collections::HashSet::new();
        events.retain(|event| seen.insert(event["ID"].as_str().unwrap_or_default().to_owned()));
        Ok(events)
    }
}

/// What changed in one calendar since a point in its change log (`calendar/v1/{id}/modelevents`, as the web calendar
/// polls it), and the point to ask from next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarChanges {
    pub next: String,
    /// The events changed, by ID, with Proton's action (0 deleted, 1 created, 2 updated, 3 updated flags).
    pub events: Vec<(String, u64)>,
    /// More changes wait: ask again from `next` at once.
    pub more: bool,
    /// Proton cannot say what changed: fetch the calendar's ranges again.
    pub refresh: bool,
}

impl OpenAccount {
    /// The newest point in one calendar's change log, to poll from.
    pub async fn calendar_latest(&self, calendar_id: &str) -> Result<String, MailError> {
        let body = self.calendar_get(&format!("/calendar/v1/{calendar_id}/modelevents/latest")).await?;
        body.get("CalendarModelEventID")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| MailError::Sdk("no CalendarModelEventID".into()))
    }

    /// Sends the calendar's changes made offline, then brings what the store keeps of `calendar_id` up to date
    /// from its change log, as the web calendar polls it, and says whether anything changed. Until a view has read the calendar there is nothing to keep current, and
    /// Proton is not asked.
    pub async fn poll_calendar(&self, calendar_id: &str) -> Result<bool, MailError> {
        // Changes made offline go first, so the log brings Proton's view of them.
        self.send_waiting(calendar_id).await?;
        let mut tether = self.context().user_stash().connection();
        let Some(mut since) = store::since(&mut tether, calendar_id).await? else { return Ok(false) };
        let mut changed = false;
        loop {
            let body = self.calendar_get(&format!("/calendar/v1/{calendar_id}/modelevents/{since}")).await?;
            let flag = |name: &str| body.get(name).and_then(serde_json::Value::as_u64).is_some_and(|value| value != 0);
            if flag("Refresh") {
                store::forget_calendar(&mut tether, calendar_id).await?;
                return Ok(true);
            }
            // A key changed: the bootstrap is fetched again on the next look, as the web calendar refetches it.
            if body["CalendarKeys"].as_array().is_some_and(|keys| !keys.is_empty()) {
                store::forget_bootstrap(&mut tether, calendar_id).await?;
                changed = true;
            }
            for change in body["CalendarEvents"].as_array().into_iter().flatten() {
                let Some(id) = change["ID"].as_str() else { continue };
                match (change["Action"].as_u64(), change.get("Event")) {
                    // `EVENT_ACTIONS.DELETE`.
                    (Some(0), _) => {
                        store::forget_event(&mut tether, calendar_id, id).await?;
                        store::forget_pending(&mut tether, calendar_id, id).await?;
                    }
                    (Some(_), Some(event)) => store::keep_times(&mut tether, calendar_id, event).await?,
                    _ => continue,
                }
                changed = true;
            }
            for change in body["CalendarAlarms"].as_array().into_iter().flatten() {
                let Some(id) = change["ID"].as_str() else { continue };
                match (change["Action"].as_u64(), change.get("Alarm")) {
                    (Some(0), _) => store::forget_alarm(&mut tether, calendar_id, id).await?,
                    (Some(_), Some(alarm)) => store::keep_alarm(&mut tether, calendar_id, alarm).await?,
                    _ => continue,
                }
                changed = true;
            }
            if let Some(next) = body["CalendarModelEventID"].as_str() {
                next.clone_into(&mut since);
                store::keep_since(&mut tether, calendar_id, &since).await?;
            }
            if !flag("More") {
                return Ok(changed);
            }
        }
    }

    /// One poll of a calendar's change log from `since`.
    pub async fn calendar_changes(&self, calendar_id: &str, since: &str) -> Result<CalendarChanges, MailError> {
        let body = self.calendar_get(&format!("/calendar/v1/{calendar_id}/modelevents/{since}")).await?;
        let flag = |name: &str| body.get(name).and_then(serde_json::Value::as_u64).is_some_and(|value| value != 0);
        let events = body
            .get("CalendarEvents")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|change| {
                let id = change.get("ID")?.as_str()?.to_owned();
                let action = change.get("Action")?.as_u64()?;
                Some((id, action))
            })
            .collect();
        Ok(CalendarChanges {
            next: body
                .get("CalendarModelEventID")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(since)
                .to_owned(),
            events,
            more: flag("More"),
            refresh: flag("Refresh"),
        })
    }

    /// The calendar's bootstrap, from the store, or from Proton (then kept) the first time and after its keys
    /// changed, as the web calendar keeps it (`calendarBootstrapThunk`, refetched on `CalendarKeys`).
    pub(crate) async fn calendar_bootstrap(&self, calendar_id: &str) -> Result<CalendarBootstrap, MailError> {
        let mut tether = self.context().user_stash().connection();
        if let Some(kept) = store::bootstrap(&mut tether, calendar_id).await?
            && let Ok(bootstrap) = serde_json::from_value::<CalendarBootstrap>(kept)
        {
            return Ok(bootstrap);
        }
        let id = CalendarId::from(calendar_id.to_owned());
        let bootstrap = self.context().session().get_calendar_bootstrap(&id).await.map_err(sdk)?;
        store::keep_bootstrap(&mut tether, calendar_id, &serde_json::to_value(&bootstrap).map_err(sdk)?).await?;
        Ok(bootstrap)
    }

    /// The calendar's bootstrap and its keys unlocked; a kept bootstrap whose keys no longer open is fetched again.
    async fn unlocked<P: PGPProviderSync>(&self, pgp: &P, calendar_id: &str) -> Result<(CalendarBootstrap, Keys<P>), MailError> {
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        if let Ok(keys) = Keys::unlock(self, pgp, &bootstrap).await {
            return Ok((bootstrap, keys));
        }
        store::forget_bootstrap(&mut self.context().user_stash().connection(), calendar_id).await?;
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, pgp, &bootstrap).await?;
        Ok((bootstrap, keys))
    }

    pub(crate) async fn calendar_get(&self, path: &str) -> Result<serde_json::Value, MailError> {
        let request = crate::api::get(path, &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

fn uid_of(event: &VEvent) -> Option<String> {
    event.uid.as_ref().map(|uid| uid.value.as_str().to_owned())
}

/// The keys one calendar's events are read with: the calendar's, unlocked by its member's address keys, and any
/// other address's keys an event was encrypted to.
struct Keys<P: PGPProviderSync> {
    member: UnlockedAddressKeys<P>,
    calendar: mail_crypto_calendar::UnlockedCalendarKey<P>,
    others: tokio::sync::Mutex<HashMap<String, std::sync::Arc<UnlockedAddressKeys<P>>>>,
}

impl<P: PGPProviderSync> Keys<P> {
    async fn unlock(account: &OpenAccount, pgp: &P, bootstrap: &CalendarBootstrap) -> Result<Self, MailError> {
        let member = address_keys(account, pgp, &bootstrap.member().address_id).await?;
        let calendar = LockedCalendarKey::from_bootstrap(bootstrap).map_err(sdk)?.import(pgp, &member).map_err(sdk)?;
        Ok(Self { member, calendar, others: tokio::sync::Mutex::new(HashMap::new()) })
    }

    async fn decrypt(
        &self,
        account: &OpenAccount,
        pgp: &P,
        bootstrap: &CalendarBootstrap,
        event: &CalendarEvent,
    ) -> Result<VEvent, MailError> {
        let other = match &event.address_id {
            Some(id) if *id != bootstrap.member().address_id => {
                let mut others = self.others.lock().await;
                let keys = match others.get(&id.to_string()) {
                    Some(keys) => keys.clone(),
                    None => {
                        let keys = std::sync::Arc::new(address_keys(account, pgp, id).await?);
                        others.insert(id.to_string(), keys.clone());
                        keys
                    }
                };
                Some(keys)
            }
            _ => None,
        };
        let address_keys = other.as_deref().unwrap_or(&self.member);
        let decryptor = CalendarEventDecryptor::new(pgp, address_keys, &self.calendar, KeyPackets::from_event(event))
            .map_err(sdk)?;
        let mut merged: Option<VEvent> = None;
        for part in event.shared_events.iter().chain(&event.calendar_events).chain(&event.attendees_events) {
            let ics = if part.ty.is_encrypted() {
                // Signatures are not checked, as in the SDK: only the person's keys can encrypt to the calendar.
                decryptor.decrypt(pgp, EncryptedIcsRef::from_base64(&part.data), None).map_err(sdk)?.into_bytes()
            } else {
                part.data.as_bytes().to_vec()
            };
            let parsed = VCalendar::from_bytes(&ics).map_err(sdk)?;
            for vevent in parsed.cal.events {
                merged = Some(match merged {
                    None => vevent,
                    Some(into) => merge(into, vevent),
                });
            }
        }
        merged.ok_or_else(|| MailError::Sdk(format!("event {} has no VEVENT", event.id)))
    }
}

async fn address_keys<P: PGPProviderSync>(
    account: &OpenAccount,
    pgp: &P,
    id: &AddressId,
) -> Result<UnlockedAddressKeys<P>, MailError> {
    let context = account.context();
    let tether = context.user_stash().connection();
    context
        .crypto_key_service()
        .load_with_tether(context.user_context(), &tether)
        .address_keys(pgp, id)
        .await
        .map(AddressKeySelector::into_raw_keys)
        .map_err(sdk)
}

/// One event from its parts: Proton splits an event into a signed part (times, the rule), an encrypted one (the
/// title, the place) and the calendar's own; each part has some of the properties, so the first part that has one
/// gives it, and EXDATEs add up.
fn merge(mut into: VEvent, from: VEvent) -> VEvent {
    macro_rules! first {
        ($($field:ident),*) => { $( if into.$field.is_none() { into.$field = from.$field; } )* };
    }
    first!(uid, dtstamp, dtstart, dtend, created, status, priority, summary, location, description, organizer, rrule,
        duration, sequence, recurrence_id);
    into.exdates.extend(from.exdates);
    if into.attendees.is_empty() {
        into.attendees = from.attendees;
    }
    if into.alarms.is_empty() {
        into.alarms = from.alarms;
    }
    into
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_events_parts_make_one_event() {
        let signed = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//t//EN\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20261225T200000Z\r\nDTSTART:20261225T203000Z\r\nDTEND:20261225T210000Z\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let encrypted = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//t//EN\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20261225T200000Z\r\nSUMMARY:Lab weekly\r\nLOCATION:The lab\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let parse = |ics: &str| VCalendar::from_bytes(ics.as_bytes()).unwrap().cal.events.remove(0);
        let event = merge(parse(signed), parse(encrypted));
        assert_eq!(event.summary.unwrap().value.as_str(), "Lab weekly");
        assert_eq!(event.location.unwrap().value.as_str(), "The lab");
        assert!(event.rrule.is_some());
        assert!(event.dtstart.is_some());
    }
}
