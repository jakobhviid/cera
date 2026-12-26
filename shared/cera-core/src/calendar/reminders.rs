//! Reminders, as Proton's web calendar keeps them (`useCalendarsAlarms.ts`, `getPaginatedAlarms.ts`,
//! `useCalendarAlarmsEventListener.ts`): Proton's server works out when each fires; the next two days of every
//! calendar's alarms are fetched and kept, fetched again two minutes before that runs out, and kept current from
//! each calendar's change log (`CalendarAlarms`). A reminder whose event is gone is dropped: the log does not delete
//! the alarms of a deleted event. The platform posts what [`OpenAccount::reminders`] gives at its
//! time (Linux), or hands the next day's to the system ahead (the Mac).

use cera_calendar::alarms::{Alarm, LATE_BY_AT_MOST};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use mail_calendar_api_v1::CalendarEvent;
use mail_stash::stash::Tether;
use serde_json::Value;

use super::store;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How far ahead alarms are kept (`lookAhead`).
pub const LOOK_AHEAD: SignedDuration = SignedDuration::from_hours(48);

/// How long before the kept span runs out it is fetched again (`PADDING`).
const PADDING: SignedDuration = SignedDuration::from_mins(2);

/// Alarms per page, and the pages at most, as the web calendar asks for them.
const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 100;

/// A reminder to post: when, for which occurrence, and its event's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueReminder {
    pub calendar_id: String,
    pub event_id: String,
    pub alarm_id: String,
    pub fires_at: Timestamp,
    /// When the occurrence it is for starts, to say "in 15 minutes" and to open it.
    pub starts_at: Timestamp,
    pub title: String,
    pub location: Option<String>,
}

impl OpenAccount {
    /// The reminders of `calendars` firing from `now` up to `horizon` ahead (at most two days), soonest first; one
    /// missed by more than a minute is left out. Asks Proton for a calendar's alarms once its kept span runs out, and
    /// for a reminder's event only when the store has not got it.
    pub async fn reminders(
        &self,
        calendars: &[String],
        now: Timestamp,
        horizon: SignedDuration,
    ) -> Result<Vec<DueReminder>, MailError> {
        let mut tether = self.context().user_stash().connection();
        let earliest = now.checked_sub(LATE_BY_AT_MOST).map_err(sdk)?.as_second();
        let latest = now.checked_add(horizon.min(LOOK_AHEAD - PADDING)).map_err(sdk)?.as_second();
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let mut found = Vec::new();
        for calendar in calendars {
            self.keep_alarm_window(&mut tether, calendar, now).await?;
            let alarms = store::alarms_between(&mut tether, calendar, earliest, latest).await?;
            if alarms.is_empty() {
                continue;
            }
            let (bootstrap, keys) = self.unlocked(&pgp, calendar).await?;
            for alarm in alarms {
                let raw = match store::kept_event(&mut tether, calendar, &alarm.event_id).await? {
                    Some(raw) => raw,
                    None => match self.stored_event(calendar, &alarm.event_id).await {
                        Ok(raw) => {
                            store::keep_event(&mut tether, calendar, &raw).await?;
                            raw
                        }
                        // Gone (deleted since its alarm was kept): no reminder, as the web calendar posts none.
                        // Out of reach: none now either, and the alarm stays for the next look.
                        Err(error) => {
                            tracing::warn!(event = %alarm.event_id, %error, "a reminder's event could not be fetched");
                            if !error.worth_retrying() {
                                store::forget_event(&mut tether, calendar, &alarm.event_id).await?;
                            }
                            continue;
                        }
                    },
                };
                // A reminder whose event cannot be read is still posted, without its words, rather than missed.
                let vevent = match serde_json::from_value::<CalendarEvent>(raw) {
                    Ok(event) => keys.decrypt(self, &pgp, &bootstrap, &event).await.ok(),
                    Err(_) => None,
                };
                let fires_at = Timestamp::from_second(alarm.fires).map_err(sdk)?;
                let starts_at = match alarm.event_start {
                    Some(start) => Timestamp::from_second(start).map_err(sdk)?,
                    None => Alarm {
                        id: alarm.alarm_id.clone(),
                        calendar_id: calendar.clone(),
                        event_id: alarm.event_id.clone(),
                        fires_at,
                        trigger: alarm.trigger.clone(),
                    }
                    .event_start(&TimeZone::system())
                    .unwrap_or(fires_at),
                };
                let text = |text: Option<&mail_ical::Text>| text.map(|text| text.as_str().to_owned());
                found.push(DueReminder {
                    calendar_id: calendar.clone(),
                    event_id: alarm.event_id,
                    alarm_id: alarm.alarm_id,
                    fires_at,
                    starts_at,
                    title: vevent.as_ref().and_then(|event| text(event.summary.as_ref().map(|summary| &summary.value))).unwrap_or_default(),
                    location: vevent.as_ref().and_then(|event| text(event.location.as_ref().map(|location| &location.value))),
                });
            }
        }
        found.sort_by(|first, second| first.fires_at.cmp(&second.fires_at).then_with(|| first.alarm_id.cmp(&second.alarm_id)));
        Ok(found)
    }

    /// Proton's alarms of `calendar` from `from` to `to` (seconds), its first page as Proton gives it, for checks
    /// against the lab accounts (`cera-dev alarms`).
    pub async fn alarms_in(&self, calendar: &str, from: i64, to: i64) -> Result<Value, MailError> {
        let (start, end, size) = (from.to_string(), to.to_string(), PAGE_SIZE.to_string());
        let query = [("Start", start.as_str()), ("End", end.as_str()), ("PageSize", size.as_str())];
        let request = crate::api::get(&format!("/calendar/v1/{calendar}/alarms"), &query).map_err(sdk)?;
        let response = mail_muon::http::HttpReqExt::send_with(request, self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }

    /// Fetches `calendar`'s alarms of the next two days unless the kept span still reaches two minutes ahead. The
    /// change log is followed from before the fetch, so nothing between the two is missed.
    async fn keep_alarm_window(&self, tether: &mut Tether, calendar: &str, now: Timestamp) -> Result<(), MailError> {
        let refetch_at = now.checked_add(PADDING).map_err(sdk)?.as_second();
        if store::alarm_window(tether, calendar).await?.is_some_and(|(_, end)| end > refetch_at) {
            return Ok(());
        }
        if store::since(tether, calendar).await?.is_none() {
            let latest = self.calendar_latest(calendar).await?;
            store::keep_since(tether, calendar, &latest).await?;
        }
        let (from, to) = (now.as_second(), now.checked_add(LOOK_AHEAD).map_err(sdk)?.as_second());
        let path = format!("/calendar/v1/{calendar}/alarms");
        let (end, size) = (to.to_string(), PAGE_SIZE.to_string());
        let mut alarms: Vec<Value> = Vec::new();
        let mut start = Some(from);
        for _ in 0..MAX_PAGES {
            let Some(page_start) = start else { break };
            let page_start = page_start.to_string();
            let query = [("Start", page_start.as_str()), ("End", end.as_str()), ("PageSize", size.as_str())];
            let request = crate::api::get(&path, &query).map_err(sdk)?;
            let response = mail_muon::http::HttpReqExt::send_with(request, self.context().session()).await.map_err(sdk)?;
            let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            let page = answer["Alarms"].as_array().cloned().unwrap_or_default();
            // The next page starts at the last alarm's time, as the web calendar pages them.
            start = (page.len() == PAGE_SIZE).then(|| page.last().and_then(|last| last["Occurrence"].as_i64())).flatten();
            alarms.extend(page);
        }
        let mut seen = std::collections::HashSet::new();
        alarms.retain(|alarm| seen.insert(alarm["ID"].as_str().unwrap_or_default().to_owned()));
        store::keep_alarms(tether, calendar, from, to, &alarms).await
    }
}
