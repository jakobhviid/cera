//! A calendar's own settings, as the web calendar's "Edit calendar" and "Default event settings" write them
//! (WebClients `packages/calendar/calendar.ts` `updateCalendar`, `calendar-settings/calendarModal/personalCalendarModal/
//! PersonalCalendarModal.tsx` and `calendarModalState.ts`, `calendarModal/holidaysCalendarModal/
//! HolidaysCalendarModalWithDirectory.tsx`, `packages/shared/lib/api/calendars.ts`): the name, colour and description
//! are the person's member of the calendar's (`PUT calendar/v1/{id}/members/{member id}`); the default event length
//! and default reminders are the member's settings of the calendar (`PUT calendar/v1/{id}/settings`), read from its
//! bootstrap (`CalendarSettings`), which the SDK's type drops.
//!
//! Every member keeps these for themselves, whatever the calendar's kind and whatever their access to its events,
//! and changes what the web calendar offers them for that kind ([`Changeable`]). A change asks Proton for the member's
//! data when it differs and for the settings when they differ, so one request each and none for a change that is no
//! change. The details are read once and kept as the list of calendars is.

use std::time::Instant;

use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde_json::{Value, json};

use super::{CalendarInfo, CalendarKind, LIST_KEPT};
use crate::calendar::Reminder;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The web calendar's `MAX_LENGTHS_API.CALENDAR_NAME` and `CALENDAR_DESCRIPTION`.
pub const NAME_LONGEST: usize = 100;
pub const DESCRIPTION_LONGEST: usize = 255;

/// The default event lengths the web calendar offers (`getCalendarEventDefaultDuration`), in minutes.
pub const EVENT_LENGTHS: [u32; 4] = [30, 60, 90, 120];

/// The web calendar's `DEFAULT_EVENT_DURATION`.
const DEFAULT_LENGTH: u32 = 30;

/// What a calendar gives the events made in it (`CalendarSettings`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDetails {
    /// The length of a new event, in minutes.
    pub event_minutes: u32,
    /// The reminders a new event with a time gets, soonest first.
    pub timed_reminders: Vec<Reminder>,
    /// The reminders a new all-day event gets, soonest first.
    pub all_day_reminders: Vec<Reminder>,
    /// "Show others when I'm busy" (`MakesUserBusy`): whether the calendar's events make the person busy to others in
    /// their organisation; none where Proton's settings do not say.
    pub shows_busy: Option<bool>,
}

/// What a person changes of a calendar of their own: `None` leaves it as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarChange {
    pub name: Option<String>,
    /// `#rrggbb`.
    pub color: Option<String>,
    pub description: Option<String>,
    pub event_minutes: Option<u32>,
    pub timed_reminders: Option<Vec<Reminder>>,
    pub all_day_reminders: Option<Vec<Reminder>>,
    /// "Show others when I'm busy", offered only on a plan with busy slots (`OpenAccount::busy_slots_offered`).
    pub shows_busy: Option<bool>,
}

/// Reminders kept as the web calendar keeps them (`dedupeNotifications`, `sortNotificationsByAscendingTrigger`):
/// each once, the one nearest the event first.
fn tidy(mut reminders: Vec<Reminder>) -> Vec<Reminder> {
    reminders.sort_by_key(|reminder| (reminder.minutes_before, reminder.by_email));
    reminders.dedup();
    reminders
}

fn reminders_json(reminders: &[Reminder]) -> Value {
    reminders.iter().map(|reminder| reminder.json()).collect()
}

fn details_of(settings: &Value) -> CalendarDetails {
    let reminders = |name: &str| -> Vec<Reminder> {
        tidy(settings[name].as_array().map(|list| list.iter().filter_map(Reminder::from_json).collect()).unwrap_or_default())
    };
    CalendarDetails {
        event_minutes: settings["DefaultEventDuration"].as_u64().and_then(|minutes| u32::try_from(minutes).ok()).unwrap_or(DEFAULT_LENGTH),
        timed_reminders: reminders("DefaultPartDayNotifications"),
        all_day_reminders: reminders("DefaultFullDayNotifications"),
        shows_busy: settings["MakesUserBusy"].as_u64().map(|busy| busy != 0),
    }
}

/// Whether `colour` is `#rrggbb`.
fn is_colour(colour: &str) -> bool {
    colour.len() == 7 && colour.starts_with('#') && colour[1..].chars().all(|digit| digit.is_ascii_hexdigit())
}

fn refused(message: &str) -> MailError {
    MailError::Proton(Problem::Refused { code: 2000, message: message.to_owned() })
}

/// Which of a calendar's own settings the person may change, as the web calendar offers them for its kind: the whole
/// "Edit calendar" for one of their own (`CALENDAR_MODAL_TYPE.COMPLETE`); for one shared with them or a subscription,
/// all but the length of new events (`getShowDuration`: only an owned personal calendar's, `CALENDAR_MODAL_TYPE.SHARED`
/// for a shared one, read-only access or not); for a holiday calendar, its colour and the reminders of its days
/// (`HolidaysCalendarModalWithDirectory`, whose name and description are Proton's).
///
/// "Show others when I'm busy" (`MakesUserBusy`) is offered by the web calendar for every kind, but only on a plan with
/// busy slots, which the plan's entitlements say (`OpenAccount::busy_slots_offered`), so it is not among these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changeable {
    pub name: bool,
    pub description: bool,
    pub color: bool,
    pub event_length: bool,
    pub timed_reminders: bool,
    pub all_day_reminders: bool,
}

impl Changeable {
    /// Whether any of the calendar's default event settings may change, so its details are worth reading.
    pub fn any_defaults(&self) -> bool {
        self.event_length || self.timed_reminders || self.all_day_reminders
    }
}

impl CalendarInfo {
    /// Which of this calendar's settings the person may change, by its kind ([`Changeable`]).
    pub fn changeable(&self) -> Changeable {
        let all_but_length =
            Changeable { name: true, description: true, color: true, event_length: false, timed_reminders: true, all_day_reminders: true };
        match self.kind {
            CalendarKind::Mine => Changeable { event_length: true, ..all_but_length },
            CalendarKind::Shared | CalendarKind::Subscribed => all_but_length,
            CalendarKind::Holidays => {
                Changeable { name: false, description: false, color: true, event_length: false, timed_reminders: false, all_day_reminders: true }
            }
        }
    }

    /// The owner the settings page names: for a calendar shared with the person, who shared it. A subscription's or a
    /// holiday calendar's owner at Proton is the person's own address, which says nothing of where it comes from, so
    /// there is none (the web calendar names none either).
    pub fn owner_shown(&self) -> Option<&str> {
        (self.kind == CalendarKind::Shared && !self.owner.is_empty()).then_some(self.owner.as_str())
    }

    /// What the person should know about whose settings these are, in words for the person: none for a calendar of
    /// their own.
    pub fn settings_note(&self) -> Option<String> {
        match self.kind {
            CalendarKind::Mine => None,
            CalendarKind::Shared => Some(if self.owner.is_empty() {
                "This calendar was shared with you. Its name, colour, description and notifications here are yours alone.".to_owned()
            } else {
                format!("This calendar was shared with you by {}. Its name, colour, description and notifications here are yours alone.", self.owner)
            }),
            CalendarKind::Subscribed => {
                Some("Proton fetches this calendar's events from its address. Its name, colour, description and notifications here are yours.".to_owned())
            }
            CalendarKind::Holidays => Some("Proton names its holiday calendars. Their colour and notifications are yours.".to_owned()),
        }
    }
}

impl OpenAccount {
    /// What the calendar `calendar_id` gives its new events as the core keeps it: [`Self::calendar_details`]'s answer
    /// while fresh, else the settings the store keeps with the calendar's bootstrap (read with it, and followed from
    /// the calendar's change log); none where neither has them. Never asks Proton: the event's card and pane say the
    /// calendar's reminders in words by it, so opening an event adds no request.
    pub async fn kept_calendar_details(&self, calendar_id: &str) -> Option<CalendarDetails> {
        {
            let kept = self.calendar_list().details.lock().await;
            if let Some((_, details)) = kept.get(calendar_id).filter(|(at, _)| at.elapsed() < LIST_KEPT) {
                return Some(details.clone());
            }
        }
        let mut tether = self.context().user_stash().connection();
        let settings = super::store::calendar_settings(&mut tether, calendar_id).await.ok().flatten()?;
        Some(details_of(&settings))
    }

    /// Reads the settings of a calendar whose kept bootstrap has none (a store saved before they were kept with it),
    /// so the card and the pane can say its reminders: one request, once a run for each such calendar, which keeps
    /// them with the bootstrap (an answer with none is marked as asked), so no later start asks. A calendar with no
    /// bootstrap kept asks nothing (its first read brings the settings with the bootstrap), nor one that has its
    /// settings. A failure is only logged: the card says "Reminders from the calendar" meanwhile.
    pub(crate) async fn read_missing_settings(&self, calendar_id: &str) {
        let mut tether = self.context().user_stash().connection();
        let lacking = match super::store::bootstrap(&mut tether, calendar_id).await {
            Ok(kept) => kept.is_some_and(|kept| kept.get("CalendarSettings").is_none() && kept.get("SettingsAsked").is_none()),
            Err(_) => false,
        };
        if !lacking || !self.calendar_list().settings_asked.lock().expect("not poisoned").insert(calendar_id.to_owned()) {
            return;
        }
        if let Err(error) = self.calendar_details(calendar_id).await {
            tracing::info!(calendar = calendar_id, %error, "a calendar's own settings could not be read");
            return;
        }
        // An answer with no settings in it is not asked for again on a later start.
        if let Ok(Some(mut kept)) = super::store::bootstrap(&mut tether, calendar_id).await
            && kept.get("CalendarSettings").is_none()
            && let Some(fields) = kept.as_object_mut()
        {
            fields.insert("SettingsAsked".to_owned(), true.into());
            let _ = super::store::keep_bootstrap(&mut tether, calendar_id, &kept).await;
        }
    }

    /// What the calendar `calendar_id` gives its new events, from Proton once, then kept a few minutes as the list of
    /// calendars is: Calendar Settings opening again within them asks Proton nothing.
    pub async fn calendar_details(&self, calendar_id: &str) -> Result<CalendarDetails, MailError> {
        let mut kept = self.calendar_list().details.lock().await;
        if let Some((at, details)) = kept.get(calendar_id)
            && at.elapsed() < LIST_KEPT
        {
            return Ok(details.clone());
        }
        let answer = self.calendar_get(&format!("/calendar/v1/{calendar_id}/bootstrap")).await?;
        let details = details_of(&answer["CalendarSettings"]);
        if let Some(id) = answer["Passphrase"]["ID"].as_str() {
            self.calendar_list().passphrase_ids.lock().expect("not poisoned").insert(calendar_id.to_owned(), id.to_owned());
        }
        // The same answer is the calendar's bootstrap: kept as Proton gave it when the store has none, its keys not
        // asked again; else its settings kept with the one there.
        let mut tether = self.context().user_stash().connection();
        if super::store::bootstrap(&mut tether, calendar_id).await?.is_none() {
            if serde_json::from_value::<mail_calendar_api_v1::CalendarBootstrap>(answer.clone()).is_ok() {
                let mut kept = answer.clone();
                if let Some(fields) = kept.as_object_mut() {
                    fields.remove("Code");
                }
                super::store::keep_bootstrap(&mut tether, calendar_id, &kept).await?;
            }
        } else if answer["CalendarSettings"].is_object() {
            super::store::keep_calendar_settings(&mut tether, calendar_id, &answer["CalendarSettings"]).await?;
        }
        kept.insert(calendar_id.to_owned(), (Instant::now(), details.clone()));
        Ok(details)
    }

    /// Changes the person's own settings of the calendar `calendar_id`, of any kind, as the web calendar does: the
    /// member's name, colour and description in one request when any differs, the default length and reminders in one
    /// when any differs, and nothing for a change that is no change. Gives the calendar as it now stands. A change to a
    /// setting the calendar's kind does not offer ([`CalendarInfo::changeable`]) is refused unsent.
    pub async fn change_calendar(&self, calendar_id: &str, change: &CalendarChange) -> Result<CalendarInfo, MailError> {
        let calendars = self.calendars().await?;
        let Some(calendar) = calendars.iter().find(|calendar| calendar.id == calendar_id) else {
            return Err(refused("The calendar does not exist"));
        };
        let may = calendar.changeable();
        if calendar.member_id.is_empty() {
            return Err(MailError::Unsupported("changing a calendar Proton lists with no membership"));
        }
        let name = change.name.as_deref().map_or(calendar.name.clone(), |name| name.trim().to_owned());
        if name.is_empty() || name.chars().count() > NAME_LONGEST {
            return Err(refused("A calendar's name is 1 to 100 characters"));
        }
        let description = change.description.as_deref().map_or(calendar.description.clone(), |text| text.trim().to_owned());
        if description.chars().count() > DESCRIPTION_LONGEST {
            return Err(refused("A calendar's description is at most 255 characters"));
        }
        let color = match change.color.as_deref() {
            Some(colour) if !is_colour(colour) => return Err(refused("A calendar's colour is #rrggbb")),
            Some(colour) => colour.to_owned(),
            None => calendar.color.clone(),
        };
        if let Some(minutes) = change.event_minutes
            && !EVENT_LENGTHS.contains(&minutes)
        {
            return Err(MailError::Unsupported("an event length Proton's apps do not offer"));
        }

        let (new_name, new_description, new_color) =
            (name != calendar.name, description != calendar.description, !color.eq_ignore_ascii_case(&calendar.color));
        if (new_name && !may.name) || (new_description && !may.description) || (new_color && !may.color) {
            return Err(MailError::Unsupported("changing a setting Proton keeps for this kind of calendar"));
        }

        let _one_at_a_time = self.settings_lock().lock().await;
        let member_changed = new_name || new_description || new_color;
        // The calendar's own defaults are read (once) only when a change to them is asked for.
        let mut settings = serde_json::Map::new();
        if change.event_minutes.is_some() || change.timed_reminders.is_some() || change.all_day_reminders.is_some() || change.shows_busy.is_some() {
            let now = self.calendar_details(calendar_id).await?;
            if let Some(minutes) = change.event_minutes.filter(|minutes| *minutes != now.event_minutes) {
                settings.insert("DefaultEventDuration".to_owned(), json!(minutes));
            }
            if let Some(reminders) = change.timed_reminders.clone().map(tidy).filter(|reminders| *reminders != now.timed_reminders) {
                settings.insert("DefaultPartDayNotifications".to_owned(), reminders_json(&reminders));
            }
            if let Some(reminders) = change.all_day_reminders.clone().map(tidy).filter(|reminders| *reminders != now.all_day_reminders) {
                settings.insert("DefaultFullDayNotifications".to_owned(), reminders_json(&reminders));
            }
            if let Some(busy) = change.shows_busy.filter(|busy| Some(*busy) != now.shows_busy) {
                settings.insert("MakesUserBusy".to_owned(), json!(u8::from(busy)));
            }
        }
        // Offered on a plan with busy slots only, as the core already knows it from the settings' opening: never asked here.
        let busy_offered = !settings.contains_key("MakesUserBusy") || self.kept_busy_slots_offered().await == Some(true);
        let offered = |setting: &str| match setting {
            "MakesUserBusy" => busy_offered,
            "DefaultEventDuration" => may.event_length,
            "DefaultPartDayNotifications" => may.timed_reminders,
            _ => may.all_day_reminders,
        };
        if settings.keys().any(|setting| !offered(setting)) {
            return Err(MailError::Unsupported("changing a setting Proton keeps for this kind of calendar"));
        }
        if member_changed {
            let request = HttpReq::new(Method::PUT, format!("/calendar/v1/{calendar_id}/members/{}", calendar.member_id))
                .body_json(json!({
                    "Display": u8::from(calendar.shown_at_proton),
                    "Color": color,
                    "Description": description,
                    "Name": name,
                }))
                .map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            response.ok().map_err(sdk)?;
        }
        let mut changed = calendar.clone();
        changed.name = name;
        changed.color = color;
        changed.description = description;
        if member_changed
            && let Some((_, list)) = &mut *self.calendar_list().list.lock().await
            && let Some(kept) = list.iter_mut().find(|kept| kept.id == calendar_id)
        {
            *kept = changed.clone();
        }
        if !settings.is_empty() {
            let request = HttpReq::new(Method::PUT, format!("/calendar/v1/{calendar_id}/settings"))
                .body_json(Value::Object(settings))
                .map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            // Proton answers with the settings as they now stand; without them, they are asked again next time.
            let mut kept = self.calendar_list().details.lock().await;
            match answer.get("CalendarSettings") {
                Some(now) if now.is_object() => {
                    kept.insert(calendar_id.to_owned(), (Instant::now(), details_of(now)));
                    super::store::keep_calendar_settings(&mut self.context().user_stash().connection(), calendar_id, now).await?;
                }
                _ => {
                    kept.remove(calendar_id);
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_settings_as_proton_gives_them() {
        let details = details_of(&json!({
            "DefaultEventDuration": 60,
            "DefaultPartDayNotifications": [{ "Type": 0, "Trigger": "-PT1H" }, { "Type": 1, "Trigger": "-PT15M" }],
            "DefaultFullDayNotifications": [{ "Type": 1, "Trigger": "-PT15H" }],
        }));
        assert_eq!(details.event_minutes, 60);
        assert_eq!(
            details.timed_reminders,
            vec![Reminder { minutes_before: 15, by_email: false }, Reminder { minutes_before: 60, by_email: true }],
            "soonest first, a device's by Type 1"
        );
        assert_eq!(details.all_day_reminders, vec![Reminder { minutes_before: 900, by_email: false }]);
    }

    #[test]
    fn settings_proton_does_not_give_are_the_web_calendars_defaults() {
        let details = details_of(&Value::Null);
        assert_eq!(details, CalendarDetails { event_minutes: 30, timed_reminders: vec![], all_day_reminders: vec![], shows_busy: None });
    }

    #[test]
    fn reminders_are_kept_once_and_in_order() {
        let at = |minutes_before, by_email| Reminder { minutes_before, by_email };
        assert_eq!(tidy(vec![at(60, false), at(10, false), at(60, false), at(10, true)]), vec![at(10, false), at(10, true), at(60, false)]);
    }

    #[test]
    fn a_colour_is_six_hex_digits() {
        assert!(is_colour("#273EB2"));
        assert!(is_colour("#273eb2"));
        assert!(!is_colour("273EB2"));
        assert!(!is_colour("#273EB"));
        assert!(!is_colour("#27 EB2"));
    }

    fn calendar(kind: CalendarKind, owner: &str) -> CalendarInfo {
        CalendarInfo {
            id: "c".into(),
            name: "Family".into(),
            color: "#273eb2".into(),
            kind,
            email: "jane@proton.me".into(),
            owner: owner.into(),
            shown_at_proton: true,
            member_id: "m".into(),
            description: String::new(),
            writable: false,
            disabled: false,
        }
    }

    /// A subscription's owner at Proton is the person, so its page names no owner; a shared calendar names who shared it.
    #[test]
    fn only_a_shared_calendar_names_an_owner() {
        assert_eq!(calendar(CalendarKind::Shared, "anna@proton.me").owner_shown(), Some("anna@proton.me"));
        assert_eq!(calendar(CalendarKind::Shared, "").owner_shown(), None);
        assert_eq!(calendar(CalendarKind::Subscribed, "jane@proton.me").owner_shown(), None);
        assert_eq!(calendar(CalendarKind::Holidays, "jane@proton.me").owner_shown(), None);
        assert_eq!(calendar(CalendarKind::Mine, "jane@proton.me").owner_shown(), None);
    }
}
