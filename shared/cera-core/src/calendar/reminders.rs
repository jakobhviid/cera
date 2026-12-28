//! Reminders, as Proton's web calendar keeps them (`useCalendarsAlarms.ts`, `getPaginatedAlarms.ts`,
//! `useCalendarAlarmsEventListener.ts`): Proton's server works out when each fires; the next two days of every
//! calendar's alarms are fetched and kept, fetched again two minutes before that runs out, and kept current from
//! each calendar's change log (`CalendarAlarms`). A reminder whose event is gone is dropped: the log does not delete
//! the alarms of a deleted event. Keeping them ([`OpenAccount::keep_reminders`], which fetches) and reading them
//! ([`OpenAccount::kept_reminders`], which never does) are apart: the platform posts what the reading gives at its
//! time (Linux, through `cera_core::notify`), or hands the next day's to the system ahead (the Mac).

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
    /// When that occurrence ends (its event's length after `starts_at`): a reminder shown is withdrawn then.
    pub ends_at: Timestamp,
    /// An all-day event's: its start is midnight, and it is opened on its day.
    pub all_day: bool,
    pub title: String,
    pub location: Option<String>,
    /// Its meeting link, for Join (`cera_calendar::links`).
    pub link: Option<String>,
}

impl OpenAccount {
    /// The reminders of `calendars` firing from `now` up to `horizon` ahead (at most two days), soonest first; one
    /// missed by more than a minute is left out. Keeps them first ([`Self::keep_reminders`]), so it asks Proton for a
    /// calendar's alarms once its kept span runs out, and for a reminder's event only when the store has not got it.
    pub async fn reminders(
        &self,
        calendars: &[String],
        now: Timestamp,
        horizon: SignedDuration,
    ) -> Result<Vec<DueReminder>, MailError> {
        self.keep_reminders(calendars, now).await?;
        let earliest = now.checked_sub(LATE_BY_AT_MOST).map_err(sdk)?;
        let latest = now.checked_add(horizon.min(LOOK_AHEAD - PADDING)).map_err(sdk)?;
        self.kept_reminders(calendars, earliest, latest).await
    }

    /// The fetching step of reminders, apart from their reading (ARCHITECTURE.md, "Using the SDK": a read never
    /// fetches): each of `calendars`' next two days of alarms fetched when the span kept no longer reaches two
    /// minutes ahead, and the event of an alarm kept fetched when the store has not got it. Asks nothing while all
    /// of it is kept, so it may be called as often as is handy (`tests/core/guard.rs`).
    pub async fn keep_reminders(&self, calendars: &[String], now: Timestamp) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        let earliest = now.checked_sub(LATE_BY_AT_MOST).map_err(sdk)?.as_second();
        for calendar in calendars {
            self.keep_alarm_window(&mut tether, calendar, now).await?;
            let Some((_, end)) = store::alarm_window(&mut tether, calendar).await? else { continue };
            let mut events: Vec<String> =
                store::alarms_between(&mut tether, calendar, earliest, end).await?.into_iter().map(|alarm| alarm.event_id).collect();
            events.sort_unstable();
            events.dedup();
            for event_id in events {
                // Fetched and kept under the calendar's lock, so a change the person makes meanwhile is kept after it.
                let lock = self.range_locks().of(calendar);
                let _reading = lock.lock().await;
                if store::kept_event(&mut tether, calendar, &event_id).await?.is_some() {
                    continue;
                }
                match self.stored_event(calendar, &event_id).await {
                    Ok(raw) => store::keep_event(&mut tether, calendar, &raw).await?,
                    // Gone (deleted since its alarm was kept): its alarms go, as the web calendar posts none.
                    // Out of reach: the alarm stays for the next keep.
                    Err(error) => {
                        tracing::warn!(event = %event_id, %error, "a reminder's event could not be fetched");
                        if !error.worth_retrying() {
                            store::forget_event(&mut tether, calendar, &event_id).await?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// When [`Self::keep_reminders`] next has something to fetch for `calendars`: the soonest moment a kept span of
    /// alarms stops reaching two minutes ahead; at once for a calendar with none kept, or with an alarm whose event
    /// the store has not got whole (an event made elsewhere comes from the change log with its alarms but only its
    /// times). Reads the store only.
    pub async fn reminders_kept_until(&self, calendars: &[String], now: Timestamp) -> Result<Option<Timestamp>, MailError> {
        let mut tether = self.context().user_stash().connection();
        let earliest = now.checked_sub(LATE_BY_AT_MOST).map_err(sdk)?.as_second();
        let mut soonest: Option<i64> = None;
        for calendar in calendars {
            let until = match store::alarm_window(&mut tether, calendar).await? {
                Some((_, end)) if alarms_lack_events(&mut tether, calendar, earliest, end).await? => 0,
                Some((_, end)) => end - PADDING.as_secs(),
                None => 0,
            };
            soonest = Some(soonest.map_or(until, |soonest| soonest.min(until)));
        }
        soonest.map(|seconds| Timestamp::from_second(seconds).map_err(sdk)).transpose()
    }

    /// The reminders of `calendars` the store keeps, firing from `from` to `to`, soonest first, with **no request to
    /// Proton**: what a notification posts and withdraws by (`cera_core::notify`). One whose event the store has not
    /// got (never fetched, or deleted at Proton since) or that is cancelled is left out; a calendar whose keys the
    /// store has not got is passed over.
    pub async fn kept_reminders(&self, calendars: &[String], from: Timestamp, to: Timestamp) -> Result<Vec<DueReminder>, MailError> {
        let mut tether = self.context().user_stash().connection();
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let mut found = Vec::new();
        for calendar in calendars {
            let alarms = store::alarms_between(&mut tether, calendar, from.as_second(), to.as_second()).await?;
            // The keys from the store alone: a calendar never read has none kept, and fetching them is not a read's.
            if alarms.is_empty() || store::bootstrap(&mut tether, calendar).await?.is_none() {
                continue;
            }
            let (bootstrap, keys) = self.unlocked(&pgp, calendar).await?;
            for alarm in alarms {
                let Some(raw) = store::kept_event(&mut tether, calendar, &alarm.event_id).await? else { continue };
                // A reminder whose event cannot be read is still posted, without its words, rather than missed.
                let parts = match serde_json::from_value::<CalendarEvent>(raw.clone()) {
                    Ok(event) => keys.decrypt_parts(self, &pgp, &bootstrap, &event).await.ok(),
                    Err(_) => None,
                };
                let vevent = parts.as_ref().map(|(vevent, _)| vevent);
                if vevent.is_some_and(|event| event.status == Some(mail_ical::Status::Cancelled)) {
                    continue;
                }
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
                // Proton's times in the clear give the event's length, which each occurrence shares.
                let length = raw["EndTime"].as_i64().zip(raw["StartTime"].as_i64()).map_or(0, |(end, start)| (end - start).max(0));
                let ends_at = starts_at.checked_add(SignedDuration::from_secs(length)).map_err(sdk)?;
                let text = |text: Option<&mail_ical::Text>| text.map(|text| text.as_str().to_owned()).filter(|text| !text.trim().is_empty());
                let location = vevent.and_then(|event| text(event.location.as_ref().map(|location| &location.value)));
                let description = vevent.and_then(|event| text(event.description.as_ref().map(|description| &description.value)));
                let conference = parts.as_ref().and_then(|(_, texts)| texts.iter().find_map(|ics| cera_calendar::links::conference_url(ics)));
                found.push(DueReminder {
                    calendar_id: calendar.clone(),
                    event_id: alarm.event_id,
                    alarm_id: alarm.alarm_id,
                    fires_at,
                    starts_at,
                    ends_at,
                    all_day: raw["FullDay"].as_i64() == Some(1),
                    title: vevent.and_then(|event| text(event.summary.as_ref().map(|summary| &summary.value))).unwrap_or_default(),
                    link: cera_calendar::links::meeting_link(conference.as_deref(), location.as_deref(), description.as_deref()),
                    location,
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

/// Whether an alarm of `calendar` firing from `from` to `to` has an event the store has not got whole.
async fn alarms_lack_events(tether: &mut Tether, calendar: &str, from: i64, to: i64) -> Result<bool, MailError> {
    for alarm in store::alarms_between(tether, calendar, from, to).await? {
        if store::kept_event(tether, calendar, &alarm.event_id).await?.is_none() {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alarm(fires_at: &str, trigger: &str) -> Alarm {
        Alarm {
            id: "alarm".into(),
            calendar_id: "calendar".into(),
            event_id: "event".into(),
            fires_at: fires_at.parse().unwrap(),
            trigger: trigger.into(),
        }
    }

    #[test]
    fn an_all_day_occurrence_starts_at_midnight() {
        // When Proton omits EventOccurrence, kept_reminders uses this conversion. In Copenhagen, midnight is 23:00
        // UTC in winter, and a reminder 15 hours before it fires at 08:00 UTC.
        let zone = TimeZone::get("Europe/Copenhagen").unwrap();
        let all_day = alarm("2026-11-30T08:00:00Z", "-PT15H");
        assert_eq!(all_day.event_start(&zone), Ok("2026-11-30T23:00:00Z".parse().unwrap()));
    }
}
