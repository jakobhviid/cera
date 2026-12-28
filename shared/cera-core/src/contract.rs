//! Contract checks against Proton's real answers (ROADMAP.md, "Priority: following Proton's changes"): the requests
//! Cera builds itself, made once each through a lab account's session, each answer read with the type Cera reads it
//! with, and its shape (the keys and JSON types, never a value) compared with the shape recorded in
//! `tests/contract/`. The core's tests check their mocks against the same recorded shapes, so a change at Proton's
//! servers shows here before a person meets it, and a mock that drifted from Proton shows in the tests.
//!
//! Only reads, unless asked for the writes too: an event's sync, a Proton Meet link with its meeting and a mail filter
//! (made off), each made and deleted again on a lab account, and the Sieve template checked.

use std::collections::BTreeSet;

use jiff::{SignedDuration, Timestamp};
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent};
use serde::de::DeserializeOwned;
use mail_muon::http::HttpReqExt as _;
use serde_json::{Map, Value};

use crate::calendar::{Calendars, EventsPage};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::settings::Answer;

/// One answer from Proton: its shape, and whether Cera's type read it.
#[derive(Clone, Debug)]
pub struct Probe {
    /// The name its shape is recorded under (`tests/contract/<name>.json`).
    pub name: &'static str,
    /// What was asked, without IDs.
    pub request: &'static str,
    pub shape: Value,
    /// Why Cera's type could not read it, if it could not.
    pub unreadable: Option<String>,
}

/// How a shape differs from the recorded one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// Proton sends a key the recorded shape does not have.
    New(String),
    /// The recorded shape has a key Proton no longer sends (or a mock has one Proton never sent).
    Gone(String),
    /// A value's JSON type changed: no type in common, leaving out `null`.
    Changed { at: String, was: String, now: String },
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::New(at) => write!(f, "new: {at}"),
            Self::Gone(at) => write!(f, "gone: {at}"),
            Self::Changed { at, was, now } => write!(f, "changed: {at} was {was}, now {now}"),
        }
    }
}

/// A JSON value's shape: each scalar replaced by its type's name (`string`, `number`, `boolean`, `null`), an array by
/// one element's shape, its elements' shapes merged.
pub fn shape(value: &Value) -> Value {
    match value {
        Value::Null => Value::from("null"),
        Value::Bool(_) => Value::from("boolean"),
        Value::Number(_) => Value::from("number"),
        Value::String(_) => Value::from("string"),
        Value::Array(items) => {
            let merged = items.iter().map(shape).reduce(merge);
            Value::Array(merged.into_iter().collect())
        }
        Value::Object(map) => Value::Object(map.iter().map(|(key, value)| (key.clone(), shape(value))).collect()),
    }
}

/// Two shapes as one: an object's keys from both, a scalar's types joined (`string|null`). An object or a list
/// seen as `null` elsewhere stays the object or the list.
fn merge(a: Value, b: Value) -> Value {
    match (a, b) {
        (Value::Object(mut a), Value::Object(b)) => {
            for (key, value) in b {
                let merged = match a.remove(&key) {
                    Some(old) => merge(old, value),
                    None => value,
                };
                a.insert(key, merged);
            }
            Value::Object(a)
        }
        (Value::Array(a), Value::Array(b)) => {
            Value::Array(a.into_iter().chain(b).reduce(merge).into_iter().collect())
        }
        (Value::String(a), Value::String(b)) => {
            let types: BTreeSet<&str> = a.split('|').chain(b.split('|')).collect();
            Value::from(types.into_iter().collect::<Vec<_>>().join("|"))
        }
        (other, Value::String(null)) | (Value::String(null), other) if null == "null" => other,
        (a, _) => a,
    }
}

/// How `now` differs from `recorded`. An empty list on either side says nothing of its elements; a type seen as
/// `null` on one side only is not a change, since a lab account's data need not show every case.
pub fn compare(recorded: &Value, now: &Value) -> Vec<Difference> {
    let mut found = Vec::new();
    walk(recorded, now, "", &mut found);
    found
}

/// Whether a mock's shape fits the recorded one: a key it has that Proton never sent, or a type Proton never used,
/// is a drift; keys it leaves out are fine, as a mock need only carry what the code reads.
pub fn fits(recorded: &Value, mock: &Value) -> Vec<Difference> {
    compare(recorded, mock).into_iter().filter(|difference| !matches!(difference, Difference::Gone(_))).collect()
}

fn walk(recorded: &Value, now: &Value, at: &str, found: &mut Vec<Difference>) {
    match (recorded, now) {
        (Value::Object(recorded), Value::Object(now)) => {
            for (key, was) in recorded {
                let here = format!("{at}.{key}");
                match now.get(key) {
                    Some(value) => walk(was, value, &here, found),
                    None => found.push(Difference::Gone(here)),
                }
            }
            for key in now.keys().filter(|key| !recorded.contains_key(*key)) {
                found.push(Difference::New(format!("{at}.{key}")));
            }
        }
        (Value::Array(recorded), Value::Array(now)) => {
            if let (Some(was), Some(value)) = (recorded.first(), now.first()) {
                walk(was, value, &format!("{at}[]"), found);
            }
        }
        _ => {
            let types = |value: &Value| -> BTreeSet<String> {
                match value {
                    Value::String(types) => types.split('|').filter(|kind| *kind != "null").map(str::to_owned).collect(),
                    Value::Object(_) => BTreeSet::from(["object".to_owned()]),
                    Value::Array(_) => BTreeSet::from(["array".to_owned()]),
                    _ => BTreeSet::new(),
                }
            };
            let (was, value) = (types(recorded), types(now));
            if !was.is_empty() && !value.is_empty() && was.is_disjoint(&value) {
                let join = |set: BTreeSet<String>| set.into_iter().collect::<Vec<_>>().join("|");
                found.push(Difference::Changed { at: at.to_owned(), was: join(was), now: join(value) });
            }
        }
    }
}

/// `value` read as `T`, as Cera reads it.
fn reads<T: DeserializeOwned>(value: &Value) -> Option<String> {
    serde_json::from_value::<T>(value.clone()).err().map(|error| error.to_string())
}

fn probe(name: &'static str, request: &'static str, answer: &Value, unreadable: Option<String>) -> Probe {
    Probe { name, request, shape: shape(answer), unreadable }
}

impl OpenAccount {
    /// Makes each request Cera builds itself once (twenty reads at most: the mail settings, the filters, Proton's SRP modulus, a page of the
    /// contacts' cards, the holiday directory, the nine one look at a calendar makes, the three Share… makes and the
    /// three Export… makes besides the events) and gives each answer's shape and whether Cera
    /// read it; with `writes`, an event made and deleted in the first calendar too, and a Proton Meet link made,
    /// checked and deleted with an event a month ahead (`check_meet_link`). For lab accounts only (AGENTS.md).
    pub async fn contract(&self, writes: bool) -> Result<Vec<Probe>, MailError> {
        let mut probes = Vec::new();

        let settings = self.calendar_get("/core/v4/settings").await?;
        probes.push(probe("user-settings", "GET core/v4/settings", &settings, reads::<Answer>(&settings)));

        // Proton's signed SRP modulus, asked for each new Proton Meet link (`calendar::meet`).
        let modulus = self.modulus().await?;
        let read = (modulus["Modulus"].is_string() && modulus["ModulusID"].is_string()).not_then("no Modulus or ModulusID");
        probes.push(probe("auth-modulus", "GET core/v4/auth/modulus", &modulus, read));

        let calendar_settings = self.calendar_get("/calendar/v1/user-settings").await?;
        let read = reads::<crate::calendar::CalendarUserSettingsAnswer>(&calendar_settings);
        probes.push(probe("calendar-user-settings", "GET calendar/v1/user-settings", &calendar_settings, read));

        // Proton's directory of holiday calendars, as Add Holidays… reads it (`calendar::adding`).
        let directory = self.answer("/calendar/v1/directory", &[("Type", "2")]).await?;
        let read = reads::<Vec<crate::calendar::HolidaysCalendar>>(&directory["Calendars"]);
        probes.push(probe("calendar-holidays-directory", "GET calendar/v1/directory?Type=2", &directory, read));

        // The contacts' cards, fifty to a page, as the fill asks for them (`contacts::fill`).
        let page = self.answer("/contacts/v4/contacts/export", &[("Page", "0"), ("PageSize", "50")]).await?;
        let read = crate::contacts::read_cards_page(&page);
        probes.push(probe("contacts-export", "GET contacts/v4/contacts/export", &page, read));

        // The mail settings as Cera reads them for the auto-reply, which the SDK's type drops (`settings::auto_reply`),
        // and the filters (`filters`).
        let mail_settings = self.calendar_get("/mail/v4/settings").await?;
        let read = mail_settings["MailSettings"]["AutoResponder"].is_object().not_then("no AutoResponder");
        probes.push(probe("mail-settings", "GET mail/v4/settings", &mail_settings, read));
        let filters = self.calendar_get("/mail/v4/filters").await?;
        probes.push(probe("mail-filters", "GET mail/v4/filters", &filters, reads::<crate::filters::Listed>(&filters)));
        if writes {
            // A filter made off and deleted again, as the web app's builder makes one, and the template checked.
            for (name, request, answer, read) in self.filters_contract().await? {
                probes.push(probe(name, request, &answer, read));
            }
        }

        // The booking pages, as the Calendar window and the composer read them (`booking`), and the first one's own
        // read, as editing it reads it; a free plan has none.
        let bookings = self.booking_answer().await?;
        let read = bookings["BookingPages"].is_array().not_then("no BookingPages");
        probes.push(probe("calendar-booking", "GET calendar/v1/booking", &bookings, read));
        if let Some(page) = bookings["BookingPages"][0]["ID"].as_str() {
            let one = self.calendar_get(&format!("/calendar/v1/booking/{page}")).await?;
            let read = one["BookingPage"]["Slots"].is_array().not_then("no Slots");
            probes.push(probe("calendar-booking-page", "GET calendar/v1/booking/{id}", &one, read));
        }

        let calendars = self.calendar_get("/calendar/v1").await?;
        probes.push(probe("calendars", "GET calendar/v1", &calendars, reads::<Calendars>(&calendars)));
        let Some(calendar) = calendars["Calendars"][0]["ID"].as_str().map(str::to_owned) else {
            return Ok(probes);
        };

        let bootstrap = self.calendar_get(&format!("/calendar/v1/{calendar}/bootstrap")).await?;
        let read = reads::<CalendarBootstrap>(&bootstrap);
        probes.push(probe("calendar-bootstrap", "GET calendar/v1/{id}/bootstrap", &bootstrap, read));

        // Who and what the first calendar of the person's own is shared with, as Share… reads it (`calendar::sharing`).
        // A free plan may be refused them: what Proton answers is recorded, a refusal only logged.
        let own = calendars["Calendars"].as_array().into_iter().flatten().find(|listed| {
            listed["Type"].as_u64() == Some(0) && listed["Members"][0]["Permissions"].as_u64() == Some(127)
        });
        if let Some(own) = own.and_then(|own| own["ID"].as_str()) {
            for (name, request, at, list) in [
                ("calendar-members", "GET calendar/v1/{id}/members/all", "members/all", "Members"),
                ("calendar-invitations", "GET calendar/v1/{id}/invitations", "invitations", "Invitations"),
                ("calendar-urls", "GET calendar/v1/{id}/urls", "urls", "CalendarUrls"),
            ] {
                match self.calendar_get(&format!("/calendar/v1/{own}/{at}")).await {
                    Ok(answer) => {
                        let read = answer[list].is_array().not_then(&format!("no {list}"));
                        probes.push(probe(name, request, &answer, read));
                    }
                    Err(error) => tracing::info!("{request} was refused: {error}"),
                }
            }
            // What Export… reads (`calendar::exporting`): the count, a page of IDs and a time zone.
            let count = self.calendar_get(&format!("/calendar/v1/{own}/events/count")).await?;
            let read = count["Total"].is_u64().not_then("no Total");
            probes.push(probe("calendar-events-count", "GET calendar/v1/{id}/events/count", &count, read));
            let ids = self.answer(&format!("/calendar/v1/{own}/events/ids"), &[("Limit", "100")]).await?;
            let read = ids["IDs"].is_array().not_then("no IDs");
            probes.push(probe("calendar-events-ids", "GET calendar/v1/{id}/events/ids?Limit=100", &ids, read));
            let zones = self.answer("/calendar/v1/vtimezones", &[("Timezones[]", "Europe/Copenhagen")]).await?;
            let read = zones["Timezones"]["Europe/Copenhagen"].is_string().not_then("no VTIMEZONE");
            probes.push(probe("calendar-vtimezones", "GET calendar/v1/vtimezones?Timezones[]=", &zones, read));
        }

        let now = Timestamp::now();
        let start = now.checked_sub(SignedDuration::from_hours(24 * 30)).map_err(sdk)?.as_second().to_string();
        let end = now.checked_add(SignedDuration::from_hours(24 * 30)).map_err(sdk)?.as_second().to_string();
        let query = [
            ("Start", start.as_str()),
            ("End", end.as_str()),
            ("Timezone", "UTC"),
            ("Type", "0"),
            ("PageSize", "100"),
            ("Page", "0"),
        ];
        let events = self.answer(&format!("/calendar/v1/{calendar}/events"), &query).await?;
        probes.push(probe("calendar-events", "GET calendar/v1/{id}/events", &events, reads::<EventsPage>(&events)));

        if let Some(event) = events["Events"][0]["ID"].as_str() {
            let one = self.calendar_get(&format!("/calendar/v1/{calendar}/events/{event}")).await?;
            let read = reads::<CalendarEvent>(&one["Event"]);
            probes.push(probe("calendar-event", "GET calendar/v1/{id}/events/{event}", &one, read));
            // A series' chain, as changing one occurrence asks for it (`calendar::edit`, `chain`).
            if let Some(uid) = one["Event"]["UID"].as_str() {
                let query = [("UID", uid), ("PageSize", "100"), ("Page", "0")];
                let chain = self.answer("/calendar/v1/events", &query).await?;
                let read = chain["Events"].is_array().not_then("no Events");
                probes.push(probe("calendar-events-by-uid", "GET calendar/v1/events?UID=", &chain, read));
            }
        }

        let latest = self.calendar_get(&format!("/calendar/v1/{calendar}/modelevents/latest")).await?;
        let read = latest["CalendarModelEventID"].is_string().not_then("no CalendarModelEventID");
        probes.push(probe("calendar-modelevents-latest", "GET calendar/v1/{id}/modelevents/latest", &latest, read));
        if let Some(since) = latest["CalendarModelEventID"].as_str() {
            let changes = self.calendar_get(&format!("/calendar/v1/{calendar}/modelevents/{since}")).await?;
            let read = changes["CalendarModelEventID"].is_string().not_then("no CalendarModelEventID");
            probes.push(probe("calendar-modelevents", "GET calendar/v1/{id}/modelevents/{since}", &changes, read));
        }

        // Not read by Cera yet: recorded for `cera_calendar::alarms` (ROADMAP.md, To check).
        let query = [("Start", start.as_str()), ("End", end.as_str()), ("PageSize", "100")];
        let alarms = self.answer(&format!("/calendar/v1/{calendar}/alarms"), &query).await?;
        probes.push(probe("calendar-alarms", "GET calendar/v1/{id}/alarms", &alarms, None));

        if writes {
            let (made, deleted) = self.sync_contract(&calendar).await?;
            let read = made["Responses"][0]["Response"]["Event"]["ID"].is_string().not_then("no event made");
            probes.push(probe("calendar-sync-create", "PUT calendar/v1/{id}/events/sync (a new event)", &made, read));
            let read = (deleted["Code"].as_u64() == Some(1001)).not_then("not taken");
            probes.push(probe("calendar-sync-delete", "PUT calendar/v1/{id}/events/sync (a delete)", &deleted, read));
            // A Proton Meet link made, checked as Proton's apps use it, and deleted with its event.
            let checked = self.check_meet_link(&calendar).await?;
            let failed: Vec<String> =
                checked.checks.iter().filter_map(|(name, result)| result.as_ref().err().map(|why| format!("{name}: {why}"))).collect();
            for (name, answer) in &checked.answers {
                let (request, read) = match *name {
                    "meet-create" => ("POST meet/v1/meetings", (!failed.is_empty()).then(|| failed.join("; "))),
                    "meet-by-link" => ("GET meet/v1/meetings/by-link/{name}", answer["Meeting"]["SessionKey"].is_string().not_then("no SessionKey")),
                    _ => ("DELETE meet/v1/meetings/{id}", None),
                };
                probes.push(probe(name, request, answer, read));
            }
        }

        Ok(probes)
    }

    async fn answer(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, MailError> {
        let request = crate::api::get(path, query).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

trait NotThen {
    fn not_then(self, why: &str) -> Option<String>;
}

impl NotThen for bool {
    fn not_then(self, why: &str) -> Option<String> {
        (!self).then(|| why.to_owned())
    }
}

/// The recorded shapes, by name, from `folder`.
pub fn recorded(folder: &std::path::Path, name: &str) -> Option<Value> {
    let text = std::fs::read_to_string(folder.join(format!("{name}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

/// A shape as it is recorded: keys sorted, one per line.
pub fn written(shape: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                Value::Object(keys.into_iter().map(|key| (key.clone(), sorted(&map[key]))).collect::<Map<_, _>>())
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    let mut text = serde_json::to_string_pretty(&sorted(shape)).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_shape_keeps_keys_and_types_and_no_values() {
        let answer = json!({ "Code": 1000, "Events": [{ "ID": "a", "Color": null }, { "ID": "b", "Color": "#fff", "More": true }] });
        assert_eq!(
            shape(&answer),
            json!({ "Code": "number", "Events": [{ "ID": "string", "Color": "null|string", "More": "boolean" }] })
        );
        assert_eq!(shape(&json!({ "List": [] })), json!({ "List": [] }));
        assert_eq!(shape(&json!([null, { "A": 1 }])), json!([{ "A": "number" }]));
    }

    #[test]
    fn differences_are_new_gone_or_changed() {
        let recorded = json!({ "Code": "number", "Old": "string", "Events": [{ "ID": "string", "Color": "null" }] });
        let now = json!({ "Code": "string", "New": "number", "Events": [{ "ID": "string", "Color": "string" }] });
        assert_eq!(
            compare(&recorded, &now),
            [
                Difference::Changed { at: ".Code".into(), was: "number".into(), now: "string".into() },
                Difference::Gone(".Old".into()),
                Difference::New(".New".into()),
            ]
        );
        // An empty list says nothing; a mock may leave keys out but not invent them.
        assert!(compare(&json!({ "Events": [] }), &json!({ "Events": [{ "ID": "string" }] })).is_empty());
        assert_eq!(fits(&recorded, &json!({ "Code": "number", "Made": "string" })), [Difference::New(".Made".into())]);
    }

    #[test]
    fn a_shape_is_written_sorted() {
        assert_eq!(written(&json!({ "B": "string", "A": [{ "D": "null", "C": "number" }] })),
            "{\n  \"A\": [\n    {\n      \"C\": \"number\",\n      \"D\": \"null\"\n    }\n  ],\n  \"B\": \"string\"\n}\n");
    }
}
