//! Export…: one calendar as an `.ics` file, as the web calendar's export makes it (WebClients
//! `packages/calendar/export/export.ts`, `createExportIcs.ts`, `packages/calendar-settings/exportModal/ExportModal.tsx`,
//! `ExportingModalContent.tsx`, `ExportSummaryModalContent.tsx`, `packages/calendar/vtimezoneHelper.ts`): every event
//! Proton holds for the calendar, listed by ID a hundred at a time, each decrypted with its alarms (the calendar's
//! default ones where the event keeps none), then the time zones they name, as Proton gives them, before the events.
//!
//! The web calendar asks for every event at once. Cera reads each from the store where it is kept, and asks Proton
//! only for the others, a few at a time with a pause between, so an export never runs at the request guard: a
//! calendar of thousands of events is minutes of steady reading, not a burst (ARCHITECTURE.md, "Using the SDK").

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use mail_calendar_api_v1::CalendarEvent;
use mail_muon::http::HttpReqExt as _;
use serde_json::Value;

use super::edit::{Reminder, folded, ics};
use super::{CalendarKind, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How many event IDs Proton lists at once (`events/ids?Limit=`).
const PAGE: usize = 100;
/// How many events are asked for together, and the pause after each group: five a second at most.
const AT_ONCE: usize = 5;
const PAUSE: Duration = Duration::from_secs(1);
/// How many time zones are asked for in one request, as the web calendar asks.
const ZONES_AT_ONCE: usize = 10;

/// How far an export has come, for the window to show while it runs.
#[derive(Debug, Default)]
pub struct ExportProgress {
    /// The events Proton holds for the calendar, once counted.
    pub total: AtomicUsize,
    /// The events read and decrypted, or found not to decrypt.
    pub done: AtomicUsize,
    /// Set by the window when the person cancels: nothing more is asked of Proton.
    pub cancelled: AtomicBool,
}

/// What a cancelled export fails with.
pub const EXPORT_CANCELLED: &str = "The export was cancelled";

fn cancelled(progress: &ExportProgress) -> Result<(), MailError> {
    if progress.cancelled.load(Ordering::Relaxed) { Err(MailError::Unsupported(EXPORT_CANCELLED)) } else { Ok(()) }
}

impl ExportProgress {
    /// The web calendar's words for where it is: "Loading events" until an event is read.
    pub fn words(&self) -> String {
        let (done, total) = (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed));
        if done == 0 { "Loading events".to_owned() } else { format!("Decrypting events from your calendar: {done}/{total}") }
    }
}

/// An export made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    /// The file's text.
    pub ics: String,
    /// The web calendar's name for the file: the calendar's name and today's date.
    pub file_name: String,
    pub exported: usize,
    pub total: usize,
    /// Each event that could not be exported: when it is, and why.
    pub failed: Vec<String>,
}

impl Exported {
    /// "3/4 events exported", as the web calendar counts.
    pub fn counted(&self) -> String {
        let noun = if self.total == 1 { "event" } else { "events" };
        format!("{}/{} {noun} exported", self.exported, self.total)
    }

    /// The web calendar's summary of the export.
    pub fn summary(&self) -> &'static str {
        if self.exported == self.total {
            "Calendar successfully exported. You can now save the ICS file."
        } else if self.exported > 0 {
            "Some of your events could not be exported. You can save an ICS file of the events that were successfully exported."
        } else {
            "None of the events could be exported."
        }
    }
}

/// An iCalendar TEXT value: backslash, semicolon, comma and line ends escaped (RFC 5545, 3.3.11).
fn text(value: &str) -> String {
    value.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace('\n', "\\n")
}

/// The time zones a VEVENT's start and end name (`DTSTART;TZID=…:`), as the web calendar collects them.
fn zones_of(vevent: &str, into: &mut BTreeSet<String>) {
    for line in vevent.lines() {
        let Some(rest) = line.strip_prefix("DTSTART;").or_else(|| line.strip_prefix("DTEND;")) else { continue };
        let Some((parameters, _)) = rest.split_once(':') else { continue };
        if let Some(zone) = parameters.split(';').find_map(|parameter| parameter.strip_prefix("TZID=")) {
            into.insert(zone.trim_matches('"').to_owned());
        }
    }
}

/// The VEVENT of one event's calendar, with `alarms` before its end.
pub(super) fn vevent_with(calendar: &str, alarms: &str) -> Option<String> {
    let start = calendar.find("BEGIN:VEVENT")?;
    let end = calendar.find("END:VEVENT")?;
    Some(format!("{}{alarms}END:VEVENT\r\n", &calendar[start..end]))
}

/// An event's alarms as VALARMs, as the web calendar writes them on export (`withMandatoryPublishFields`): each says
/// the title, and an email one is addressed to the calendar's own address.
pub(super) fn alarms(reminders: &[Value], title: &str, email: &str) -> String {
    let title = if title.is_empty() { "(no title)" } else { title };
    let mut out = String::new();
    for reminder in reminders {
        let Some(trigger) = reminder["Trigger"].as_str() else { continue };
        let by_email = reminder["Type"].as_u64() == Some(0);
        out.push_str("BEGIN:VALARM\r\n");
        out.push_str(&folded(&format!("TRIGGER:{trigger}")));
        out.push_str(if by_email { "ACTION:EMAIL\r\n" } else { "ACTION:DISPLAY\r\n" });
        out.push_str(&folded(&format!("DESCRIPTION:{}", text(title))));
        if by_email {
            out.push_str(&folded(&format!("SUMMARY:{}", text(title))));
            out.push_str(&folded(&format!("ATTENDEE:mailto:{email}")));
        }
        out.push_str("END:VALARM\r\n");
    }
    out
}

/// The file's name: the calendar's and today's date (`${calendar.Name}-${yyyy-MM-dd}.ics`), with a slash, which no
/// file name may hold, made a dash.
fn file_name(name: &str, today: jiff::civil::Date) -> String {
    format!("{}-{}.ics", name.replace(['/', '\\'], "-"), today.strftime("%Y-%m-%d"))
}

impl OpenAccount {
    /// The calendar `calendar_id`, one of the person's own or shared with them, as an `.ics` file. `progress` says how
    /// far it has come. Asks Proton for the count, the IDs a hundred at a time, each event the store does not keep
    /// (five a second at most), and the time zones ten at a time; an event that does not decrypt is left out and
    /// named in [`Exported::failed`].
    pub async fn export_calendar(&self, calendar_id: &str, progress: Arc<ExportProgress>) -> Result<Exported, MailError> {
        let calendars = self.calendars().await?;
        let calendar = calendars
            .iter()
            .find(|calendar| calendar.id == calendar_id)
            .ok_or_else(|| MailError::Unsupported("exporting a calendar that is not listed"))?
            .clone();
        if !matches!(calendar.kind, CalendarKind::Mine | CalendarKind::Shared) {
            return Err(MailError::Unsupported("exporting a subscription or a holiday calendar"));
        }
        let primary = self.calendar_settings().await.ok().and_then(|settings| settings.primary_zone);
        let zone = primary.as_deref().and_then(|name| jiff::tz::TimeZone::get(name).ok()).unwrap_or_else(jiff::tz::TimeZone::system);

        let count = self.calendar_get(&format!("/calendar/v1/{calendar_id}/events/count")).await?;
        let total = usize::try_from(count["Total"].as_u64().unwrap_or_default()).unwrap_or(usize::MAX);
        progress.total.store(total, Ordering::Relaxed);
        let mut ids: Vec<String> = Vec::new();
        while ids.len() < total {
            cancelled(&progress)?;
            let mut query = vec![("Limit", PAGE.to_string())];
            if let Some(last) = ids.last() {
                query.push(("AfterID", last.clone()));
            }
            let pairs: Vec<(&str, &str)> = query.iter().map(|(key, value)| (*key, value.as_str())).collect();
            let page = self.calendar_query(&format!("/calendar/v1/{calendar_id}/events/ids"), &pairs).await?;
            let listed: Vec<String> = page["IDs"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect();
            if listed.is_empty() {
                break;
            }
            ids.extend(listed);
        }
        // Proton may list fewer than it counted (deleted meanwhile): the IDs read are what there is.
        let total = ids.len();
        progress.total.store(total, Ordering::Relaxed);

        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let defaults = self.calendar_details(calendar_id).await.ok();
        let email = calendar.email.clone();
        let mut events = String::new();
        let mut zones = BTreeSet::new();
        let mut failed = Vec::new();
        let mut exported = 0;
        let mut kept: Vec<(String, Option<Value>)> = Vec::new();
        for id in &ids {
            let found = store::kept_event(&mut self.context().user_stash().connection(), calendar_id, id).await?;
            kept.push((id.clone(), found));
        }
        let missing: Vec<String> = kept.iter().filter(|(_, found)| found.is_none()).map(|(id, _)| id.clone()).collect();
        let mut fetched = std::collections::HashMap::new();
        for group in missing.chunks(AT_ONCE) {
            cancelled(&progress)?;
            let paths: Vec<String> = group.iter().map(|id| format!("/calendar/v1/{calendar_id}/events/{id}")).collect();
            let asked = paths.iter().map(|path| self.calendar_get(path));
            for (id, answer) in group.iter().zip(futures::future::join_all(asked).await) {
                fetched.insert(id.clone(), answer.map(|answer| answer["Event"].clone()));
            }
            tokio::time::sleep(PAUSE).await;
        }
        for (id, found) in kept {
            let raw = match found {
                Some(raw) => Ok(raw),
                None => fetched.remove(&id).unwrap_or_else(|| Err(MailError::Sdk("not fetched".to_owned()))),
            };
            progress.done.fetch_add(1, Ordering::Relaxed);
            let raw = match raw {
                Ok(raw) => raw,
                Err(error) => {
                    tracing::warn!("an event to export could not be read: {error}");
                    failed.push(format!("Event {id}: Error reading event"));
                    continue;
                }
            };
            // An invitation added on its own to a calendar shared with the person is the owner's to export.
            if calendar.kind == CalendarKind::Shared && !raw["AddressKeyPacket"].is_null() && !raw["AddressID"].is_null() {
                continue;
            }
            let when = || {
                let start = raw["StartTime"].as_i64().and_then(|seconds| jiff::Timestamp::from_second(seconds).ok());
                start.map_or_else(String::new, |start| start.to_zoned(zone.clone()).strftime("%Y-%m-%d %H:%M %Z").to_string())
            };
            let event: CalendarEvent = match serde_json::from_value(raw.clone()) {
                Ok(event) => event,
                Err(error) => {
                    tracing::warn!("an event to export could not be read: {error}");
                    failed.push(format!("Event @ {}: Error decrypting event", when()));
                    continue;
                }
            };
            let vevent = match keys.decrypt(self, &pgp, &bootstrap, &event).await {
                Ok(vevent) => vevent,
                Err(error) => {
                    tracing::warn!("an event to export did not decrypt: {error}");
                    failed.push(format!("Event @ {}: Error decrypting event", when()));
                    continue;
                }
            };
            let title = vevent.summary.as_ref().map(|summary| summary.value.as_str().to_owned()).unwrap_or_default();
            let one = ics(vevent);
            let all_day = one.lines().any(|line| line.starts_with("DTSTART;VALUE=DATE:"));
            let reminders: Vec<Value> = match raw["Notifications"].as_array() {
                Some(own) => own.clone(),
                None => defaults
                    .as_ref()
                    .map(|details| if all_day { &details.all_day_reminders } else { &details.timed_reminders })
                    .map(|reminders| reminders.iter().map(|reminder: &Reminder| reminder.json()).collect())
                    .unwrap_or_default(),
            };
            let Some(text) = vevent_with(&one, &alarms(&reminders, &title, &email)) else {
                failed.push(format!("Event @ {}: Error decrypting event", when()));
                continue;
            };
            zones_of(&text, &mut zones);
            events.push_str(&text);
            exported += 1;
        }

        if let Some(primary) = &primary {
            zones.insert(primary.clone());
        }
        zones.retain(|zone| !zone.eq_ignore_ascii_case("utc"));
        let zones: Vec<String> = zones.into_iter().collect();
        let mut timezones = String::new();
        for group in zones.chunks(ZONES_AT_ONCE) {
            let query: Vec<(&str, &str)> = group.iter().map(|zone| ("Timezones[]", zone.as_str())).collect();
            match self.calendar_query("/calendar/v1/vtimezones", &query).await {
                Ok(answer) => {
                    for zone in group {
                        if let Some(text) = answer["Timezones"][zone].as_str() {
                            let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
                            timezones.push_str(text.trim_end());
                            timezones.push_str("\r\n");
                        }
                    }
                }
                // The web calendar makes the file without them then; so does Cera.
                Err(error) => tracing::warn!("the time zones of an export could not be read: {error}"),
            }
        }

        let mut ics = String::from("BEGIN:VCALENDAR\r\n");
        ics.push_str(&folded(&format!("PRODID:-//Cera//cera-core {}//EN", crate::product::VERSION)));
        ics.push_str("VERSION:2.0\r\nMETHOD:PUBLISH\r\nCALSCALE:GREGORIAN\r\n");
        if let Some(primary) = &primary {
            ics.push_str(&folded(&format!("X-WR-TIMEZONE:{primary}")));
        }
        ics.push_str(&folded(&format!("X-WR-CALNAME:{}", text(&calendar.name))));
        if !calendar.description.is_empty() {
            ics.push_str(&folded(&format!("X-WR-CALDESC:{}", text(&calendar.description))));
        }
        ics.push_str(&timezones);
        ics.push_str(&events);
        ics.push_str("END:VCALENDAR\r\n");
        Ok(Exported { ics, file_name: file_name(&calendar.name, jiff::Zoned::now().date()), exported, total, failed })
    }

    pub(crate) async fn calendar_query(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, MailError> {
        let request = crate::api::get(path, query).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_is_the_calendars_and_the_day() {
        let day = jiff::civil::date(2026, 12, 28);
        assert_eq!(file_name("Work", day), "Work-2026-12-28.ics");
        assert_eq!(file_name("Home/Work", day), "Home-Work-2026-12-28.ics");
    }

    #[test]
    fn the_zones_an_event_names_are_collected() {
        let mut zones = BTreeSet::new();
        zones_of("BEGIN:VEVENT\r\nDTSTART;TZID=Europe/Copenhagen:20261228T100000\r\nDTEND;TZID=\"America/New_York\":20261228T110000\r\nEXDATE;TZID=Asia/Tokyo:20261229T100000\r\nEND:VEVENT\r\n", &mut zones);
        assert_eq!(zones.into_iter().collect::<Vec<_>>(), ["America/New_York", "Europe/Copenhagen"]);
    }

    #[test]
    fn an_email_alarm_says_the_title_and_goes_to_the_calendars_address() {
        let reminders = [serde_json::json!({ "Type": 0, "Trigger": "-PT15M" }), serde_json::json!({ "Type": 1, "Trigger": "-PT15H" })];
        let written = alarms(&reminders, "Lab, review", "jane@proton.me");
        assert_eq!(
            written,
            "BEGIN:VALARM\r\nTRIGGER:-PT15M\r\nACTION:EMAIL\r\nDESCRIPTION:Lab\\, review\r\nSUMMARY:Lab\\, review\r\nATTENDEE:mailto:jane@proton.me\r\nEND:VALARM\r\n\
             BEGIN:VALARM\r\nTRIGGER:-PT15H\r\nACTION:DISPLAY\r\nDESCRIPTION:Lab\\, review\r\nEND:VALARM\r\n"
        );
        assert!(alarms(&reminders[1..], "", "x").contains("DESCRIPTION:(no title)"));
    }
}
