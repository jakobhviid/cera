//! The person's calendar settings at Proton that Cera follows (`calendar/v1/user-settings`, WebClients'
//! `CalendarUserSettings`, `packages/shared/lib/api/calendars.ts`), each the account's own, the same on every
//! device: Show Week Numbers (`DisplayWeekNumber`) and the calendar new events go to (`DefaultCalendarID`). Read as
//! the web calendar reads them, kept a few minutes as the list of calendars is, and Show Week Numbers changed as the
//! web calendar's settings change it (`updateCalendarUserSettings`, `CalendarLayoutSection.tsx`).
//!
//! Which calendars show is the member's `Display` (`updateMember`, as the web calendar's sidebar checks write it,
//! `packages/calendar/calendars/actions.ts`), written only when the person asks Cera to keep its checks in step with
//! Proton (DESIGN.md, "The Calendar window", 2026-12-27); otherwise they are this computer's (`shown`).

use std::time::Instant;

use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde::Deserialize;
use serde_json::json;

use super::{CalendarInfo, CalendarKind, LIST_KEPT};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// The calendar settings at Proton Cera follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarSettings {
    /// "Show Week Numbers": the mini month, Month and Week's title number the weeks.
    pub week_numbers: bool,
    /// The calendar new events go to, as the person chose it in the web calendar.
    pub default_calendar: Option<String>,
}

/// Proton's answer for the calendar settings, as `cera-dev contract` checks it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Answer {
    calendar_user_settings: Raw,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Raw {
    #[serde(default)]
    display_week_number: u8,
    #[serde(default, rename = "DefaultCalendarID")]
    default_calendar_id: Option<String>,
}

impl From<Raw> for CalendarSettings {
    fn from(raw: Raw) -> Self {
        Self { week_numbers: raw.display_week_number != 0, default_calendar: raw.default_calendar_id.filter(|id| !id.is_empty()) }
    }
}

/// An answer that may hold the settings as they now stand.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Changed {
    #[serde(default)]
    calendar_user_settings: Option<Raw>,
}

impl OpenAccount {
    /// The account's calendar settings at Proton, kept a few minutes as the list of calendars is: a window opening and
    /// Preferences within them ask Proton once. Proton refusing them is kept as long, so Preferences, which read them
    /// at each change, do not ask again for each (ARCHITECTURE.md, "Using the SDK").
    pub async fn calendar_settings(&self) -> Result<CalendarSettings, MailError> {
        let mut kept = self.calendar_list().settings.lock().await;
        match &*kept {
            Some((at, Ok(settings))) if at.elapsed() < LIST_KEPT => return Ok(settings.clone()),
            Some((at, Err(problem))) if at.elapsed() < LIST_KEPT => return Err(MailError::Proton(problem.clone())),
            _ => {}
        }
        let asked = async {
            let request = crate::api::get("/calendar/v1/user-settings", &[]).map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            let answer: Answer = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            Ok::<_, MailError>(CalendarSettings::from(answer.calendar_user_settings))
        };
        match asked.await {
            Ok(settings) => {
                *kept = Some((Instant::now(), Ok(settings.clone())));
                Ok(settings)
            }
            Err(MailError::Proton(problem)) if !problem.worth_retrying() => {
                *kept = Some((Instant::now(), Err(problem.clone())));
                Err(MailError::Proton(problem))
            }
            Err(error) => Err(error),
        }
    }

    /// Turns Show Week Numbers on or off at Proton, as the web calendar's settings do, and gives the settings as they
    /// now stand. The value the account has already asks Proton nothing.
    pub async fn set_week_numbers(&self, on: bool) -> Result<CalendarSettings, MailError> {
        let _one_at_a_time = self.settings_lock().lock().await;
        let now = self.calendar_settings().await?;
        if now.week_numbers == on {
            return Ok(now);
        }
        let request = HttpReq::new(Method::PUT, "/calendar/v1/user-settings")
            .body_json(json!({ "DisplayWeekNumber": u8::from(on) }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let changed: Changed = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let settings = changed.calendar_user_settings.map_or(CalendarSettings { week_numbers: on, ..now }, CalendarSettings::from);
        *self.calendar_list().settings.lock().await = Some((Instant::now(), Ok(settings.clone())));
        Ok(settings)
    }

    /// Shows or hides the calendar `calendar_id` in the person's calendars at Proton (the member's `Display`), as the
    /// web calendar's checks do, and keeps it in the list. A calendar already so asks Proton nothing.
    pub async fn set_calendar_shown(&self, calendar_id: &str, shown: bool) -> Result<(), MailError> {
        let calendars = self.calendars().await?;
        let Some(calendar) = calendars.iter().find(|calendar| calendar.id == calendar_id) else {
            return Err(MailError::Proton(crate::problem::Problem::Refused { code: 2501, message: "The calendar does not exist".to_owned() }));
        };
        if calendar.shown_at_proton == shown {
            return Ok(());
        }
        if calendar.member_id.is_empty() {
            return Err(MailError::Unsupported("showing a calendar Proton lists with no membership"));
        }
        let request = HttpReq::new(Method::PUT, format!("/calendar/v1/{calendar_id}/members/{}", calendar.member_id))
            .body_json(json!({ "Display": u8::from(shown) }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        if let Some((_, list)) = &mut *self.calendar_list().list.lock().await
            && let Some(kept) = list.iter_mut().find(|kept| kept.id == calendar_id)
        {
            kept.shown_at_proton = shown;
        }
        Ok(())
    }
}

/// The calendar a new event goes to: Proton's default where the person may write to it, else the first of their own
/// they may write to, else the first they may write to (one shared with them).
pub fn default_calendar<'a>(calendars: &'a [CalendarInfo], settings: Option<&CalendarSettings>) -> Option<&'a CalendarInfo> {
    let chosen = settings.and_then(|settings| settings.default_calendar.as_deref());
    calendars
        .iter()
        .find(|calendar| calendar.writable && Some(calendar.id.as_str()) == chosen)
        .or_else(|| calendars.iter().find(|calendar| calendar.writable && calendar.kind == CalendarKind::Mine))
        .or_else(|| calendars.iter().find(|calendar| calendar.writable))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar(id: &str, kind: CalendarKind, writable: bool) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            name: id.into(),
            color: "#273EB2".into(),
            kind,
            email: "jane@proton.me".into(),
            owner: "jane@proton.me".into(),
            shown_at_proton: true,
            member_id: format!("m-{id}"),
            writable,
        }
    }

    #[test]
    fn new_events_go_to_protons_default_where_it_can_be_written() {
        let calendars = [
            calendar("feed", CalendarKind::Subscribed, false),
            calendar("theirs", CalendarKind::Shared, true),
            calendar("mine", CalendarKind::Mine, true),
            calendar("second", CalendarKind::Mine, true),
        ];
        let id = |settings: Option<&CalendarSettings>| default_calendar(&calendars, settings).map(|calendar| calendar.id.as_str());
        assert_eq!(id(None), Some("mine"), "the first of the person's own");
        let chosen = CalendarSettings { week_numbers: false, default_calendar: Some("second".into()) };
        assert_eq!(id(Some(&chosen)), Some("second"));
        let read_only = CalendarSettings { default_calendar: Some("feed".into()), ..chosen };
        assert_eq!(id(Some(&read_only)), Some("mine"), "never one that cannot be written");
        assert_eq!(default_calendar(&calendars[..2], None).map(|calendar| calendar.id.as_str()), Some("theirs"));
        assert!(default_calendar(&calendars[..1], None).is_none());
    }
}
