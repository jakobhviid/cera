//! The person's calendar settings at Proton that Cera follows (`calendar/v1/user-settings`, WebClients'
//! `CalendarUserSettings`, `packages/shared/lib/api/calendars.ts`), each the account's own, the same on every
//! device: Show Week Numbers (`DisplayWeekNumber`), the calendar new events go to (`DefaultCalendarID`), the
//! secondary time zone (`DisplaySecondaryTimezone`, `SecondaryTimezone`) and the two invitation settings
//! (`AutoImportInvite`, `AutoAddConferenceLink`). Read as the web calendar reads them, kept a few minutes as the
//! list of calendars is, and each changed as the web calendar's settings change it (`updateCalendarUserSettings`,
//! `CalendarLayoutSection.tsx`, `SecondaryTimezoneSection.tsx`, `CalendarInvitationsSection.tsx`): one request for
//! one change, none for a value the account has already.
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarSettings {
    /// "Show Week Numbers": the mini month, Month and Week's title number the weeks.
    pub week_numbers: bool,
    /// The calendar new events go to, as the person chose it in the web calendar.
    pub default_calendar: Option<String>,
    /// "Show a Secondary Time Zone": the day and week grids add a second ruler in [`Self::secondary_zone`].
    pub secondary_zone_shown: bool,
    /// The secondary time zone (Proton's name for it), as chosen; kept while the ruler is off.
    pub secondary_zone: Option<String>,
    /// "Add invitations automatically": an invitation is added to the calendar, marked pending, rather than waiting.
    pub invitations_automatically: bool,
    /// The person's time zone at Proton (`PrimaryTimezone`), which an export names (`X-WR-TIMEZONE`).
    pub primary_zone: Option<String>,
    /// "Add Proton Meet links automatically": a new event with guests gets a Proton Meet link.
    pub meet_links_automatically: bool,
}

/// A change to one of the settings. Each is one request to Proton, and none when the account already has the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarSetting {
    WeekNumbers(bool),
    /// The calendar new events go to (its ID).
    DefaultCalendar(String),
    /// Turns the secondary ruler on or off; the first time on, the zone the computer is in is taken as its zone, as
    /// the web calendar's toggle does (`ShowSecondaryTimezoneToggle.tsx`).
    SecondaryZoneShown(bool),
    /// Chooses the secondary time zone (Proton's name for it).
    SecondaryZone(String),
    /// Takes the secondary time zone away again, as an account that never chose one has it.
    SecondaryZoneNone,
    InvitationsAutomatically(bool),
    MeetLinksAutomatically(bool),
}

/// The web calendar's `AutoAddVideoConferenceLinkProvider`: none, and Proton Meet.
const NO_CONFERENCE_LINK: u8 = 0;
const PROTON_MEET: u8 = 2;

impl CalendarSetting {
    /// Whether the account already has this value.
    pub fn is_in(&self, settings: &CalendarSettings) -> bool {
        match self {
            Self::WeekNumbers(on) => settings.week_numbers == *on,
            Self::DefaultCalendar(id) => settings.default_calendar.as_deref() == Some(id.as_str()),
            Self::SecondaryZoneShown(on) => settings.secondary_zone_shown == *on,
            Self::SecondaryZone(zone) => settings.secondary_zone.as_deref() == Some(zone.as_str()),
            Self::SecondaryZoneNone => settings.secondary_zone.is_none(),
            Self::InvitationsAutomatically(on) => settings.invitations_automatically == *on,
            Self::MeetLinksAutomatically(on) => settings.meet_links_automatically == *on,
        }
    }

    /// The settings once the change is made, for an answer that does not say.
    fn applied_to(&self, mut settings: CalendarSettings) -> CalendarSettings {
        match self {
            Self::WeekNumbers(on) => settings.week_numbers = *on,
            Self::DefaultCalendar(id) => settings.default_calendar = Some(id.clone()),
            Self::SecondaryZoneShown(on) => settings.secondary_zone_shown = *on,
            Self::SecondaryZone(zone) => settings.secondary_zone = Some(zone.clone()),
            Self::SecondaryZoneNone => settings.secondary_zone = None,
            Self::InvitationsAutomatically(on) => settings.invitations_automatically = *on,
            Self::MeetLinksAutomatically(on) => settings.meet_links_automatically = *on,
        }
        settings
    }

    /// The request body, as the web calendar writes the change.
    fn body(&self, settings: &CalendarSettings) -> serde_json::Value {
        match self {
            Self::WeekNumbers(on) => json!({ "DisplayWeekNumber": u8::from(*on) }),
            Self::DefaultCalendar(id) => json!({ "DefaultCalendarID": id }),
            Self::SecondaryZoneShown(on) => {
                let mut body = json!({ "DisplaySecondaryTimezone": u8::from(*on) });
                if *on
                    && settings.secondary_zone.is_none()
                    && let Some(zone) = jiff::tz::TimeZone::system().iana_name()
                {
                    body["SecondaryTimezone"] = json!(cera_calendar::zones::proton_zone(zone));
                }
                body
            }
            Self::SecondaryZone(zone) => json!({ "SecondaryTimezone": zone }),
            Self::SecondaryZoneNone => json!({ "SecondaryTimezone": null }),
            Self::InvitationsAutomatically(on) => json!({ "AutoImportInvite": u8::from(*on) }),
            Self::MeetLinksAutomatically(on) => {
                json!({ "AutoAddConferenceLink": if *on { PROTON_MEET } else { NO_CONFERENCE_LINK } })
            }
        }
    }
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
    #[serde(default)]
    display_secondary_timezone: u8,
    #[serde(default)]
    secondary_timezone: Option<String>,
    #[serde(default)]
    auto_import_invite: u8,
    #[serde(default)]
    primary_timezone: Option<String>,
    /// An object in Proton's answers (`{Provider, DisplayNotification}`), a number in what is sent.
    #[serde(default)]
    auto_add_conference_link: Option<serde_json::Value>,
}

/// Whether Proton's `AutoAddConferenceLink` says Proton Meet (`getIsAutoAddMeetLinkEnabled`).
fn meet_is_on(value: Option<&serde_json::Value>) -> bool {
    value.is_some_and(|value| value["Provider"].as_u64() == Some(u64::from(PROTON_MEET)) || value.as_u64() == Some(u64::from(PROTON_MEET)))
}

impl From<Raw> for CalendarSettings {
    fn from(raw: Raw) -> Self {
        Self {
            week_numbers: raw.display_week_number != 0,
            default_calendar: raw.default_calendar_id.filter(|id| !id.is_empty()),
            secondary_zone_shown: raw.display_secondary_timezone != 0,
            secondary_zone: raw.secondary_timezone.filter(|zone| !zone.is_empty()),
            invitations_automatically: raw.auto_import_invite != 0,
            primary_zone: raw.primary_timezone.filter(|zone| !zone.is_empty()),
            meet_links_automatically: meet_is_on(raw.auto_add_conference_link.as_ref()),
        }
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
        self.set_calendar_setting(CalendarSetting::WeekNumbers(on)).await
    }

    /// Changes one calendar setting at Proton, as the web calendar's settings do, keeps Proton's answer and gives the
    /// settings as they now stand. A value the account has already asks Proton nothing; one change at a time per
    /// account, so a later answer never puts back an earlier value.
    pub async fn set_calendar_setting(&self, change: CalendarSetting) -> Result<CalendarSettings, MailError> {
        let _one_at_a_time = self.settings_lock().lock().await;
        let now = self.calendar_settings().await?;
        if change.is_in(&now) {
            return Ok(now);
        }
        let request = HttpReq::new(Method::PUT, "/calendar/v1/user-settings").body_json(change.body(&now)).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let changed: Changed = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let settings = changed.calendar_user_settings.map_or_else(|| change.applied_to(now), CalendarSettings::from);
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
            description: String::new(),
            writable,
            disabled: false,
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
        let chosen = CalendarSettings { default_calendar: Some("second".into()), ..CalendarSettings::default() };
        assert_eq!(id(Some(&chosen)), Some("second"));
        let read_only = CalendarSettings { default_calendar: Some("feed".into()), ..chosen };
        assert_eq!(id(Some(&read_only)), Some("mine"), "never one that cannot be written");
        assert_eq!(default_calendar(&calendars[..2], None).map(|calendar| calendar.id.as_str()), Some("theirs"));
        assert!(default_calendar(&calendars[..1], None).is_none());
    }
}
