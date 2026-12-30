//! Creating, changing and deleting an event in one of the person's own calendars, as Proton's web calendar does
//! (`getSyncMultipleEventsPayload.ts`, `packages/calendar/serialize.ts`, `veventHelper.ts`): one
//! `PUT calendar/v1/{id}/events/sync` with the event split into Proton's parts, each signed with the calendar
//! member's address key, the private ones encrypted with the event's session key, which the calendar's key opens.
//!
//! An event with attendees is the organizer's: made, changed and deleted with the invitations, updates and
//! cancellations mailed to them as the web calendar mails them (`invite`). One the person was invited to is answered
//! from its invitation (`crate::invitations`), not changed here.

mod ahead;
mod answer;
mod cancelled;
mod export;
mod invite;
mod own_copy;
mod reply;
mod series;
pub use answer::Answered;
pub use own_copy::OwnCopy;
pub(crate) use own_copy::forget_earlier_copy;
pub use series::{Occurrences, Split};
pub use reply::{Reply, ReplyState};
pub use ahead::{OfflineChange, RefusedChange};
pub(super) use invite::{people, same_address};
use ahead::{Offline, is_pending};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent};
use mail_crypto_inbox::proton_crypto::crypto::{
    DataEncoding, Decryptor as _, DecryptorSync as _, Encryptor as _, EncryptorSync as _, PGPMessage as _,
    PGPProviderSync, SessionKeyAlgorithm, Signer as _, SignerSync as _,
};
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_ical as ical;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde::Deserialize;
use serde_json::{Value, json};

use cera_calendar::conference::{self, Conference};

use super::{Keys, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// When an event is.
#[derive(Clone, Debug, PartialEq)]
pub enum When {
    /// From the start of `first` to the end of `last`, in whatever zone the person is in.
    AllDay { first: Date, last: Date },
    /// From `start` to `end`, each in its own zone (an event can end in another zone than it starts in).
    Timed { start: Zoned, end: Zoned },
}

impl From<cera_calendar::recurrence::When> for When {
    /// An occurrence's times as a window writes them.
    fn from(when: cera_calendar::recurrence::When) -> Self {
        match when {
            cera_calendar::recurrence::When::AllDay { first, last } => When::AllDay { first, last },
            cera_calendar::recurrence::When::Timed { start, end } => When::Timed { start, end },
        }
    }
}

impl From<When> for cera_calendar::recurrence::When {
    fn from(when: When) -> Self {
        match when {
            When::AllDay { first, last } => cera_calendar::recurrence::When::AllDay { first, last },
            When::Timed { start, end } => cera_calendar::recurrence::When::Timed { start, end },
        }
    }
}

/// What the person writes about an event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventFields {
    pub title: String,
    pub location: String,
    pub description: String,
    pub when: When,
    /// How it repeats, as an RRULE's value (`FREQ=WEEKLY;BYDAY=MO`), or not at all.
    pub repeat: Option<String>,
    /// Its own reminders, or `None` for the calendar's defaults.
    pub reminders: Option<Vec<Reminder>>,
    /// Those invited, the person organizing it. Saving the event mails each the invitation, update or cancellation
    /// that the change makes.
    pub attendees: Vec<Invitee>,
    /// Its video conference (a Proton Meet link, or a Zoom meeting made in the web calendar), kept in Proton's
    /// conference properties and at the end of the notes, which [`Self::description`] is without
    /// (`cera_calendar::conference`). `None` removes it from the event; Proton deletes its meeting.
    pub conference: Option<Conference>,
}

/// Someone invited to an event, as its organizer sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitee {
    pub email: String,
    /// Optional rather than required.
    pub optional: bool,
    /// Their answer so far; Proton keeps it, and saving leaves it as it is.
    pub answer: Option<crate::invitations::Answer>,
}

impl Invitee {
    /// A required attendee who has not answered.
    pub fn new(email: impl Into<String>) -> Self {
        Self { email: email.into(), optional: false, answer: None }
    }
}

/// One reminder of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reminder {
    /// Minutes before the start (negative for after it). An all-day event starts at midnight, so 15 hours before is
    /// 9:00 the day before.
    pub minutes_before: i64,
    /// By email rather than on the person's devices.
    pub by_email: bool,
}

impl Reminder {
    /// Proton's form (`{Type, Trigger}`), the trigger as the web calendar writes it.
    pub(crate) fn json(self) -> Value {
        let minutes = self.minutes_before.unsigned_abs();
        let sign = if self.minutes_before >= 0 { "-" } else { "" };
        let trigger = if minutes == 0 {
            "PT0S".to_owned()
        } else if minutes.is_multiple_of(24 * 60) {
            format!("{sign}P{}D", minutes / (24 * 60))
        } else if minutes.is_multiple_of(60) {
            format!("{sign}PT{}H", minutes / 60)
        } else {
            format!("{sign}PT{minutes}M")
        };
        json!({ "Type": u8::from(!self.by_email), "Trigger": trigger })
    }

    pub(crate) fn from_json(value: &Value) -> Option<Self> {
        let trigger: jiff::Span = value["Trigger"].as_str()?.parse().ok()?;
        let relative = jiff::SpanRelativeTo::days_are_24_hours();
        #[allow(clippy::cast_possible_truncation, reason = "a reminder is minutes to weeks away")]
        let minutes = trigger.total((jiff::Unit::Minute, relative)).ok()?.round() as i64;
        Some(Self { minutes_before: -minutes, by_email: value["Type"].as_u64()? == 0 })
    }
}

fn reminders_json(reminders: Option<&Vec<Reminder>>) -> Value {
    reminders.map_or(Value::Null, |reminders| reminders.iter().map(|reminder| reminder.json()).collect())
}

/// The web calendar's `CALENDAR_CARD_TYPE`.
const SIGNED: u8 = 2;
const ENCRYPTED_AND_SIGNED: u8 = 3;

/// The web calendar's `DEFAULT_ATTENDEE_PERMISSIONS` (see the event).
const PERMISSIONS: u8 = 1;

/// `exdates` one value to a line, as the web calendar writes them (`vcalParse.ts`) and the import does
/// (`cera_calendar::import`): Proton refuses a line of several date-times ("Date-time must be localized").
fn one_to_a_line(exdates: &[ical::ExDate]) -> Vec<ical::ExDate> {
    exdates
        .iter()
        .flat_map(|exdate| match exdate {
            ical::ExDate::Dates(dates) => dates.iter().map(|date| ical::ExDate::Dates(vec![*date])).collect::<Vec<_>>(),
            ical::ExDate::DateTimes(form, times) => times.iter().map(|time| ical::ExDate::DateTimes(form.clone(), vec![*time])).collect(),
        })
        .collect()
}

impl OpenAccount {
    /// Creates an event in the calendar `calendar_id`, with the calendar's default notifications, and gives its ID.
    pub async fn create_event(&self, calendar_id: &str, fields: &EventFields) -> Result<String, MailError> {
        self.create_event_as(calendar_id, fields, None).await
    }

    /// [`Self::create_event`] with the UID `uid` rather than a new one: an event another app made keeps the UID it
    /// gave it (the local DAV server, `calendar::dav`).
    pub(super) async fn create_event_as(&self, calendar_id: &str, fields: &EventFields, uid: Option<&str>) -> Result<String, MailError> {
        self.create_event_with(calendar_id, fields, uid, &[]).await
    }

    /// [`Self::create_event_as`] with the occurrences `exdates` left out of its series from the start, in the one
    /// request, as the web calendar's import writes a series' EXDATEs into the event it makes.
    pub(super) async fn create_event_with(&self, calendar_id: &str, fields: &EventFields, uid: Option<&str>, exdates: &[ical::ExDate]) -> Result<String, MailError> {
        self.editing(async move {
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let bootstrap = self.bootstrap(calendar_id).await?;
            let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
            let mut event = ical::VEvent::new(uid.map_or_else(new_uid, str::to_owned), now_stamp()?);
            event.status = Some(ical::Status::Confirmed);
            event.sequence = Some(ical::Sequence::from(0));
            written(&mut event, fields)?;
            if fields.repeat.is_some() {
                event.exdates = one_to_a_line(exdates);
            }
            if !fields.attendees.is_empty() {
                // On the heap, so a caller deep in futures already (the DAV server's) keeps its stack.
                return Box::pin(self.create_invited(calendar_id, &bootstrap, &pgp, &keys, event, fields)).await;
            }
            let mut item = create_item(&pgp, &keys, &event, fields.conference.as_ref(), reminders_json(fields.reminders.as_ref()), false)?;
            self.with_meet_title(&bootstrap, &mut item, fields, None).await?;
            let answers = self.sync(calendar_id, &bootstrap, vec![item], Offline::Wait).await?;
            made(&answers)
        })
        .await
    }

    /// What the event `event_id` says, for a window to change: one fetch of the event.
    pub async fn event(&self, calendar_id: &str, event_id: &str) -> Result<EventFields, MailError> {
        let event_id = &self.resolved(calendar_id, event_id).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(calendar_id, event_id).await?;
        let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let (vevent, texts) = keys.decrypt_parts(self, &pgp, &bootstrap, &event).await?;
        fields_of(&vevent, &raw, &texts)
    }

    /// Puts the meeting's new name into the change `item` where the event's title is not its Proton Meet meeting's
    /// name (`meet::meet_title`); `previous` is the title the event had.
    async fn with_meet_title(&self, bootstrap: &CalendarBootstrap, item: &mut Value, fields: &EventFields, previous: Option<&str>) -> Result<(), MailError> {
        if !fields.conference.as_ref().is_some_and(Conference::is_proton_meet) {
            return Ok(());
        }
        let host = self.organizer(bootstrap).await?.email;
        if let Some(title) = self.meet_title(&host, fields, previous).await {
            item["Event"]["VideoConferencingData"] = json!({ "MeetEncryptedTitle": title });
        }
        Ok(())
    }

    /// The event stored as `event_id`, as Proton gives it.
    pub(crate) async fn stored_event(&self, calendar_id: &str, event_id: &str) -> Result<Value, MailError> {
        // Kept whole in the store and followed from the change log, as the web calendar reads its own cache.
        if let Some(kept) = store::kept_event(&mut self.context().user_stash().connection(), calendar_id, event_id).await? {
            return Ok(kept);
        }
        // An ID of Cera's own that is neither kept nor Proton's (refused, or made and deleted while it waited) is
        // gone: Proton would not know it either. Its answer for a missing event, `NOT_FOUND`.
        if is_pending(event_id) {
            return Err(MailError::Proton(Problem::Refused { code: 2501, message: "The event does not exist".to_owned() }));
        }
        let raw = self.calendar_get(&format!("/calendar/v1/{calendar_id}/events/{event_id}")).await?;
        Ok(raw.get("Event").cloned().unwrap_or(Value::Null))
    }

    /// Opens the stored event `raw` to be changed. One with attendees is refused, `doing` saying what was.
    async fn open_event<P: PGPProviderSync>(
        &self,
        pgp: &P,
        keys: &Keys<P>,
        bootstrap: &CalendarBootstrap,
        raw: Value,
        doing: &'static str,
    ) -> Result<Opened<P>, MailError> {
        let old: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let (Some(shared_key_packet), true) = (&old.shared_key_packet, old.attendees.is_empty()) else {
            return Err(MailError::Unsupported(doing));
        };
        let (vevent, texts) = keys.decrypt_parts(self, pgp, bootstrap, &old).await?;
        if !vevent.attendees.is_empty() {
            return Err(MailError::Unsupported(doing));
        }
        let packet = BASE64_STANDARD.decode(shared_key_packet).map_err(sdk)?;
        let session_key =
            pgp.new_decryptor().with_decryption_key(&keys.calendar.private_key).decrypt_session_key(packet).map_err(sdk)?;
        let conference = conference::read(&texts, None);
        Ok(Opened { raw, vevent, session_key, conference })
    }
}

/// What a stored event says, for a window, `texts` being its parts' iCalendar text: its conference read as the web
/// calendar reads it (`propertiesToModel`), and the notes without the conference's block.
pub(super) fn fields_of(vevent: &ical::VEvent, raw: &Value, texts: &[String]) -> Result<EventFields, MailError> {
    let text = |text: Option<&ical::Text>| text.map(|text| text.as_str().to_owned()).unwrap_or_default();
    let reminders = raw.get("Notifications").and_then(Value::as_array).map(|all| all.iter().filter_map(Reminder::from_json).collect());
    let description = text(vevent.description.as_ref().map(|description| &description.value));
    let conference = conference::read(texts, Some(&description));
    let description = if conference.is_some() { conference::without_details(&description).trim().to_owned() } else { description };
    Ok(EventFields {
        title: text(vevent.summary.as_ref().map(|summary| &summary.value)),
        location: text(vevent.location.as_ref().map(|location| &location.value)),
        description,
        when: when(vevent)?,
        repeat: vevent.rrule.clone().map(rule_text),
        reminders,
        attendees: invite::invitees(vevent, raw),
        conference,
    })
}

impl OpenAccount {
    /// Changes the event `event_id` to say `fields`. Its colour stays, and its exceptions while its rule does; a
    /// series given a new time or rule loses its single edits.
    pub async fn update_event(&self, calendar_id: &str, event_id: &str, fields: &EventFields) -> Result<(), MailError> {
        self.editing(async move {
            let event_id = &self.resolved(calendar_id, event_id).await?;
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let bootstrap = self.bootstrap(calendar_id).await?;
            let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
            let raw = self.stored_event(calendar_id, event_id).await?;
            if !fields.attendees.is_empty() || invite::has_attendees(&raw) {
                // On the heap, so a caller deep in futures already (the DAV server's) keeps its stack.
                return Box::pin(self.update_invited(calendar_id, &bootstrap, &pgp, &keys, raw, fields)).await;
            }
            let opened = self.open_event(&pgp, &keys, &bootstrap, raw, "changing an event with attendees").await?;
            self.rewrite(calendar_id, &bootstrap, &pgp, &keys, opened, fields, None).await
        })
        .await
    }

    /// Changes the opened event to say `fields`, as [`Self::update_event`]. A series given a new time or rule loses
    /// its changed occurrences, which name occurrences it no longer has, as the web calendar deletes them
    /// (`getSaveRecurringEventActions`, "breaking change"). `chain` is the series' chain, if it was asked for already.
    #[allow(clippy::too_many_arguments, reason = "the parts of one request, each made once by the caller")]
    async fn rewrite<P: PGPProviderSync>(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        pgp: &P,
        keys: &Keys<P>,
        mut opened: Opened<P>,
        fields: &EventFields,
        chain: Option<&[Linked]>,
    ) -> Result<(), MailError> {
        let previous = opened.vevent.clone();
        let conferences = (opened.conference.clone(), fields.conference.clone());
        opened.conference.clone_from(&fields.conference);
        let mut event = previous.clone();
        written(&mut event, fields)?;
        if previous.recurrence_id.is_some() {
            // A changed occurrence stays one occurrence.
            event.rrule = None;
        }
        let moved = versioned(&previous, &mut event)?;
        let notifications = reminders_json(fields.reminders.as_ref());
        let waiting = opened.raw["ID"].as_str().is_some_and(is_pending);
        let mut items = if waiting {
            // Still waiting to be made: Proton holds no occurrences of it to change.
            Vec::new()
        } else if moved {
            self.lost_edits(calendar_id, &previous, &opened.raw, chain).await?
        } else {
            let change = Carried { previous: &previous, event: &event, notifications: &notifications, raw: &opened.raw, conferences: &conferences };
            self.carried_edits(calendar_id, bootstrap, pgp, keys, change, chain).await?
        };
        let previous_title = previous.summary.as_ref().map(|summary| summary.value.as_str().to_owned()).unwrap_or_default();
        // The event's session key stays, so the key packet Proton keeps still opens the new parts.
        let mut item = update_item(pgp, keys, opened, &event, notifications)?;
        self.with_meet_title(bootstrap, &mut item, fields, Some(&previous_title)).await?;
        items.push(item);
        // A change to the event alone may wait offline; one asked about its occurrences was online.
        let offline = if chain.is_none() { Offline::Wait } else { Offline::Fail };
        self.sync(calendar_id, bootstrap, items, offline).await?;
        Ok(())
    }

    /// The changes that carry a whole series' new words or reminders into its single edits, when its times and rule
    /// stay, as the web calendar's "smart rules" do (`getUpdateSingleEditMergeVevent`): each field the series changed
    /// is written into each single edit, which keeps the rest of its own; one it leaves as it was is not sent.
    async fn carried_edits<P: PGPProviderSync>(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        pgp: &P,
        keys: &Keys<P>,
        change: Carried<'_>,
        chain: Option<&[Linked]>,
    ) -> Result<Vec<Value>, MailError> {
        let Carried { previous, event, notifications, raw, conferences } = change;
        if previous.rrule.is_none() || previous.recurrence_id.is_some() {
            return Ok(Vec::new());
        }
        let title = previous.summary != event.summary;
        let place = previous.location != event.location;
        let words = previous.description != event.description;
        let reminders = raw.get("Notifications").unwrap_or(&Value::Null) != notifications;
        let conference = conferences.0 != conferences.1;
        if !(title || place || words || reminders || conference) {
            return Ok(Vec::new());
        }
        let series_id = raw["ID"].as_str().unwrap_or_default();
        let asked = match chain {
            Some(_) => Vec::new(),
            None => self.chain(calendar_id, &uid_text(previous)).await?,
        };
        let mut items = Vec::new();
        for edit in chain.unwrap_or(&asked).iter().filter(|edit| edit.id != series_id && edit.recurrence_id) {
            let mut opened = self.open_event(pgp, keys, bootstrap, edit.raw.clone(), "carrying a series' change").await?;
            let mut carried = opened.vevent.clone();
            let own_conference = opened.conference.clone();
            if conference {
                opened.conference.clone_from(&conferences.1);
            }
            if title {
                carried.summary.clone_from(&event.summary);
            }
            if place {
                carried.location.clone_from(&event.location);
            }
            if words {
                carried.description.clone_from(&event.description);
            }
            let own = edit.raw.get("Notifications").cloned().unwrap_or(Value::Null);
            let carried_notifications = if reminders { notifications.clone() } else { own.clone() };
            if carried == opened.vevent && carried_notifications == own && opened.conference == own_conference {
                continue;
            }
            items.push(update_item(pgp, keys, opened, &carried, carried_notifications)?);
        }
        Ok(items)
    }

    /// The deletes of a series' single edits once its time or rule changed (none for an event that does not repeat):
    /// they name occurrences it no longer has. `chain` is the series' chain, if it was asked for already.
    async fn lost_edits(
        &self,
        calendar_id: &str,
        previous: &ical::VEvent,
        raw: &Value,
        chain: Option<&[Linked]>,
    ) -> Result<Vec<Value>, MailError> {
        if previous.rrule.is_none() {
            return Ok(Vec::new());
        }
        let series_id = raw["ID"].as_str().unwrap_or_default();
        let asked = match chain {
            Some(_) => Vec::new(),
            None => self.chain(calendar_id, &uid_text(previous)).await?,
        };
        Ok(chain
            .unwrap_or(&asked)
            .iter()
            .filter(|edit| edit.id != series_id && edit.recurrence_id)
            .map(|edit| delete_item(&edit.id))
            .collect())
    }

    /// Moves the event `event_id` from the calendar `from` to the calendar `to`, as the web calendar does
    /// (`getSaveSingleEventActions`, `isSwitchCalendar`): made in `to` from the same event (its UID, its session key
    /// sealed anew to `to`'s key, Proton told where it came from), then deleted from `from` as moved. Gives its ID
    /// in `to`. An event with attendees is refused, as the web calendar refuses it while inviting.
    pub async fn move_event(&self, from: &str, event_id: &str, to: &str) -> Result<String, MailError> {
        self.editing(async move {
            let event_id = &self.resolved(from, event_id).await?;
            if from == to {
                return Ok(event_id.to_owned());
            }
            // An invitation the person did not organise is theirs to move, its organiser's parts as they are.
            if let Some(kept) = store::kept_event(&mut self.context().user_stash().connection(), from, event_id).await?
                && kept["IsOrganizer"].as_u64() == Some(0)
            {
                return self.move_invitation(from, event_id, to, kept).await;
            }
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let old_bootstrap = self.bootstrap(from).await?;
            let old_keys = Keys::unlock(self, &pgp, &old_bootstrap).await?;
            let raw = self.calendar_get(&format!("/calendar/v1/{from}/events/{event_id}")).await?;
            let raw = raw.get("Event").cloned().unwrap_or(Value::Null);
            let old: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
            let (Some(shared_key_packet), true) = (&old.shared_key_packet, old.attendees.is_empty()) else {
                return Err(MailError::Unsupported("moving an event with attendees"));
            };
            let (previous, texts) = old_keys.decrypt_parts(self, &pgp, &old_bootstrap, &old).await?;
            if !previous.attendees.is_empty() {
                return Err(MailError::Unsupported("moving an event with attendees"));
            }
            let kept_conference = conference::read(&texts, None);
            let packet = BASE64_STANDARD.decode(shared_key_packet).map_err(sdk)?;
            let session_key =
                pgp.new_decryptor().with_decryption_key(&old_keys.calendar.private_key).decrypt_session_key(packet).map_err(sdk)?;

            let new_bootstrap = self.bootstrap(to).await?;
            let new_keys = Keys::unlock(self, &pgp, &new_bootstrap).await?;
            let key_packet =
                pgp.new_encryptor().with_encryption_key(&new_keys.calendar.public_key).encrypt_session_key(&session_key).map_err(sdk)?;
            let mut event = previous.clone();
            // As `withUpdatedDtstamp`: the same version of the event, stamped anew.
            event.dtstamp = Some(now_stamp()?);
            let mut body = Sealer::new(&pgp, &new_keys, session_key)?.parts(&event, kept_conference.as_ref())?;
            body["Permissions"] = json!(PERMISSIONS);
            body["IsOrganizer"] = json!(1);
            body["IsBreakingChange"] = json!(0);
            body["IsPersonalSingleEdit"] = json!(raw.get("IsPersonalSingleEdit").and_then(Value::as_bool).unwrap_or(false));
            body["Notifications"] = raw.get("Notifications").cloned().unwrap_or(Value::Null);
            body["Color"] = raw.get("Color").cloned().unwrap_or(Value::Null);
            body["VideoConferencingData"] = Value::Null;
            body["SharedKeyPacket"] = json!(BASE64_STANDARD.encode(key_packet));
            body["SourceCalendarID"] = json!(from);
            body["UID"] = raw.get("UID").cloned().unwrap_or_else(|| json!(uid_text(&event)));
            body["SharedEventID"] = raw.get("SharedEventID").cloned().unwrap_or(Value::Null);
            let answers = self.sync_all(to, &new_bootstrap, vec![json!({ "Event": body })]).await?;
            let moved = made(&answers)?;
            // `DELETION_REASON.CHANGE_CALENDAR`.
            self.sync_all(from, &old_bootstrap, vec![json!({ "ID": event_id, "DeletionReason": 1 })]).await?;
            Ok(moved)
        })
        .await
    }

    /// Deletes the event `event_id`, every occurrence of it: a series with its single edits, as
    /// [`Self::delete_occurrences`] with [`Occurrences::All`] deletes it (a series with attendees keeps them). An event with attendees that the person
    /// organizes is cancelled for them first, by mail, as the web calendar cancels it (`getDeleteEventActions`); an
    /// invitation they had said yes or maybe to is declined first.
    pub async fn delete_event(&self, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
        self.editing(async move {
            let event_id = &self.resolved(calendar_id, event_id).await?;
            let bootstrap = self.bootstrap(calendar_id).await?;
            let kept = {
                let mut tether = self.context().user_stash().connection();
                store::kept_event(&mut tether, calendar_id, event_id).await?
            };
            let raw = match kept {
                Some(raw) => raw,
                None => self.stored_event(calendar_id, event_id).await?,
            };
            // A series goes with its single edits, as the web calendar deletes all of a series' events
            // (`getDeleteRecurringEventActions`, `RECURRING_TYPES.ALL`). One with attendees keeps them: an attendee's
            // stay there, and an organizer's would each need their own cancellation.
            let series_uid = (raw["RRule"].is_string() && raw["RecurrenceID"].is_null() && !invite::has_attendees(&raw) && !is_pending(event_id))
                .then(|| raw["UID"].as_str().map(str::to_owned))
                .flatten();
            if invite::has_attendees(&raw) {
                // Gone from the grid at once, while those invited are told; back as it was if the mail fails.
                let items = vec![delete_item(event_id)];
                let waiting = self.known_offline() || self.send_waiting(calendar_id).await?;
                let ahead = self.put_ahead(calendar_id, &bootstrap, &items).await?;
                if let Err(error) = self.before_delete(&bootstrap, raw).await {
                    self.take_ahead_back(calendar_id, &items, &ahead).await?;
                    return Err(error);
                }
                self.send_ahead(calendar_id, &bootstrap, items, ahead, Offline::Wait, waiting).await?;
                return Ok(());
            }
            let mut items = vec![delete_item(event_id)];
            if let Some(uid) = series_uid {
                let chain = self.chain(calendar_id, &uid).await?;
                items.extend(chain.iter().filter(|linked| linked.id != *event_id).map(|linked| delete_item(&linked.id)));
            }
            self.sync(calendar_id, &bootstrap, items, Offline::Wait).await?;
            Ok(())
        })
        .await
    }

    async fn bootstrap(&self, calendar_id: &str) -> Result<CalendarBootstrap, MailError> {
        self.calendar_bootstrap(calendar_id).await
    }

    /// Sends changes to Proton in one request, as the web calendar sends the changes one action makes, shown in
    /// the store first (`ahead`), and gives Proton's answers, or why it refused one.
    async fn sync_all(&self, calendar_id: &str, bootstrap: &CalendarBootstrap, items: Vec<Value>) -> Result<Vec<Answer>, MailError> {
        self.sync(calendar_id, bootstrap, items, Offline::Fail).await
    }

    /// Proton's answer to changes sent in one request, as it came.
    pub(super) async fn sync_answer(&self, calendar_id: &str, bootstrap: &CalendarBootstrap, items: Vec<Value>) -> Result<Value, MailError> {
        let body = json!({ "MemberID": bootstrap.member().id.to_string(), "Events": items });
        let request =
            HttpReq::new(Method::PUT, format!("/calendar/v1/{calendar_id}/events/sync")).body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }

    /// One event made a month from now in `calendar_id` and deleted again, for the contract check
    /// (`crate::contract`): Proton's answer to each change as it came. For lab accounts only (AGENTS.md).
    pub(crate) async fn sync_contract(&self, calendar_id: &str) -> Result<(Value, Value), MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let start = Zoned::now().with_time_zone(TimeZone::UTC).date().checked_add(jiff::Span::new().days(30)).map_err(sdk)?;
        let start = start.at(9, 0, 0, 0).to_zoned(TimeZone::UTC).map_err(sdk)?;
        let end = start.checked_add(jiff::Span::new().hours(1)).map_err(sdk)?;
        let fields = EventFields {
            title: "Cera contract check".to_owned(),
            location: String::new(),
            description: String::new(),
            when: When::Timed { start, end },
            repeat: None,
            reminders: None,
            attendees: Vec::new(),
            conference: None,
        };
        let mut event = ical::VEvent::new(new_uid(), now_stamp()?);
        event.status = Some(ical::Status::Confirmed);
        event.sequence = Some(ical::Sequence::from(0));
        written(&mut event, &fields)?;
        let item = create_item(&pgp, &keys, &event, None, reminders_json(None), false)?;
        let made = self.sync_answer(calendar_id, &bootstrap, vec![item]).await?;
        let Some(id) = made["Responses"][0]["Response"]["Event"]["ID"].as_str() else {
            return Err(MailError::Proton(Problem::Refused { code: 0, message: format!("no event made: {made}") }));
        };
        let deleted = self.sync_answer(calendar_id, &bootstrap, vec![delete_item(id)]).await?;
        Ok((made, deleted))
    }

    /// Keeps what Proton made of a change in the calendar's store at once: its answer holds each event as it now
    /// keeps it. An answer without the event's parts makes the calendar's ranges fetched again.
    async fn keep_answers(&self, calendar_id: &str, deleted: &[String], answers: &[Answer]) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        for id in deleted {
            store::forget_event(&mut tether, calendar_id, id).await?;
        }
        for event in answers.iter().filter_map(|answer| answer.event.as_ref()) {
            if event.get("SharedEvents").is_some() {
                let calendar = event["CalendarID"].as_str().unwrap_or(calendar_id);
                store::keep_event(&mut tether, calendar, event).await?;
            } else {
                store::forget_calendar(&mut tether, calendar_id).await?;
            }
        }
        Ok(())
    }

    /// The events of one chain (a series and its changed occurrences, by their UID) in the calendar `calendar_id`,
    /// in one ask (`getEventByUID`).
    async fn chain(&self, calendar_id: &str, uid: &str) -> Result<Vec<Linked>, MailError> {
        let mut found = Vec::new();
        let mut page = 0u32;
        loop {
            let page_number = page.to_string();
            let query = [("UID", uid), ("PageSize", "100"), ("Page", page_number.as_str())];
            let request = crate::api::get("/calendar/v1/events", &query).map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            let events = answer["Events"].as_array().cloned().unwrap_or_default();
            let full = events.len() == 100;
            found.extend(events.into_iter().filter(|event| event["CalendarID"] == calendar_id).map(|raw| Linked {
                id: raw["ID"].as_str().unwrap_or_default().to_owned(),
                recurrence_id: !raw["RecurrenceID"].is_null(),
                raw,
            }));
            if !full || answer["More"] == 0 {
                break;
            }
            page += 1;
        }
        Ok(found)
    }
}

/// A series' change to carry into its single edits: the series before and after, its new reminders as Proton takes
/// them, and the series as stored.
struct Carried<'a> {
    previous: &'a ical::VEvent,
    event: &'a ical::VEvent,
    notifications: &'a Value,
    raw: &'a Value,
    /// The series' conference before and after.
    conferences: &'a (Option<Conference>, Option<Conference>),
}

/// An event of a chain, as Proton lists it.
struct Linked {
    id: String,
    /// Whether it is a changed occurrence, not the series.
    recurrence_id: bool,
    raw: Value,
}

/// An event as Proton keeps it, opened to be changed: what it says, and the session key its parts are sealed with.
struct Opened<P: PGPProviderSync> {
    raw: Value,
    vevent: ical::VEvent,
    session_key: P::SessionKey,
    /// Its conference as kept in Proton's properties, which the SDK's parser drops from `vevent`: written again
    /// with the event, so a change made in Cera keeps it.
    conference: Option<Conference>,
}

/// The change that makes the stored event `opened` say `event`, sealed with its own session key, so the key packet
/// Proton keeps still opens it.
fn update_item<P: PGPProviderSync>(
    pgp: &P,
    keys: &Keys<P>,
    opened: Opened<P>,
    event: &ical::VEvent,
    notifications: Value,
) -> Result<Value, MailError> {
    let mut body = Sealer::new(pgp, keys, opened.session_key)?.parts(event, opened.conference.as_ref())?;
    body["Permissions"] = json!(PERMISSIONS);
    body["IsOrganizer"] = json!(1);
    body["IsBreakingChange"] = json!(0);
    body["IsPersonalSingleEdit"] = json!(opened.raw.get("IsPersonalSingleEdit").and_then(Value::as_bool).unwrap_or(false));
    body["Notifications"] = notifications;
    body["Color"] = opened.raw.get("Color").cloned().unwrap_or(Value::Null);
    body["VideoConferencingData"] = Value::Null;
    Ok(json!({ "ID": opened.raw["ID"], "Event": body }))
}

/// The change that makes `event` anew with `conference`, sealed with a new session key that the calendar's key opens.
/// `personal_single_edit` is the web calendar's `IsPersonalSingleEdit`: a changed occurrence whose words and
/// times are its series' (only its reminders differ).
fn create_item<P: PGPProviderSync>(
    pgp: &P,
    keys: &Keys<P>,
    event: &ical::VEvent,
    conference: Option<&Conference>,
    notifications: Value,
    personal_single_edit: bool,
) -> Result<Value, MailError> {
    let session_key = pgp.session_key_generate(SessionKeyAlgorithm::default()).map_err(sdk)?;
    let key_packet =
        pgp.new_encryptor().with_encryption_key(&keys.calendar.public_key).encrypt_session_key(&session_key).map_err(sdk)?;
    let mut body = Sealer::new(pgp, keys, session_key)?.parts(event, conference)?;
    body["Permissions"] = json!(PERMISSIONS);
    body["IsPersonalSingleEdit"] = json!(personal_single_edit);
    body["Notifications"] = notifications;
    body["Color"] = Value::Null;
    body["VideoConferencingData"] = Value::Null;
    body["SharedKeyPacket"] = json!(BASE64_STANDARD.encode(key_packet));
    Ok(json!({ "Overwrite": 0, "Event": body }))
}

/// The change that imports `event`, as the web calendar's import sends it (`encryptAndSubmit.ts`): made anew with a
/// new session key, over any event of the same UID (`Overwrite`), its reminders given (none is none, never the
/// calendar's), and the calendar's part only when it has exceptions.
pub(super) fn import_item<P: PGPProviderSync>(pgp: &P, keys: &Keys<P>, event: &ical::VEvent, notifications: Value) -> Result<Value, MailError> {
    let session_key = pgp.session_key_generate(SessionKeyAlgorithm::default()).map_err(sdk)?;
    let key_packet =
        pgp.new_encryptor().with_encryption_key(&keys.calendar.public_key).encrypt_session_key(&session_key).map_err(sdk)?;
    let mut body = Sealer::new(pgp, keys, session_key)?.parts(event, None)?;
    if event.exdates.is_empty()
        && let Some(parts) = body.as_object_mut()
    {
        parts.remove("CalendarEventContent");
    }
    body["Permissions"] = json!(PERMISSIONS);
    body["Notifications"] = notifications;
    body["Color"] = Value::Null;
    body["VideoConferencingData"] = Value::Null;
    body["SharedKeyPacket"] = json!(BASE64_STANDARD.encode(key_packet));
    Ok(json!({ "Overwrite": 1, "Event": body }))
}

/// `DELETION_REASON.NORMAL`.
fn delete_item(event_id: &str) -> Value {
    json!({ "ID": event_id, "DeletionReason": 0 })
}

/// The ID of the event the last change made: a request's changes are sent with the new event last.
fn made(answers: &[Answer]) -> Result<String, MailError> {
    answers
        .iter()
        .rev()
        .find_map(|answer| answer.event.as_ref().and_then(|event| event["ID"].as_str()))
        .map(str::to_owned)
        .ok_or_else(|| MailError::Sdk("Proton made the event but did not say its ID".to_owned()))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Synced {
    #[serde(default)]
    responses: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    /// The change's place in the request.
    #[serde(default)]
    index: usize,
    response: Answer,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer {
    code: u32,
    error: Option<String>,
    event: Option<Value>,
}

/// Makes `event` a new version of `previous`, as the web calendar does (`withVeventSequence`, `dtstamp.ts`): a new
/// time or rule is a new SEQUENCE, and any change to what it says is stamped anew. A new rule drops the exceptions,
/// which name occurrences of the old one. Gives whether the time or rule changed.
fn versioned(previous: &ical::VEvent, event: &mut ical::VEvent) -> Result<bool, MailError> {
    let moved = event.dtstart != previous.dtstart || event.dtend != previous.dtend || event.rrule != previous.rrule;
    if event.rrule != previous.rrule {
        event.exdates.clear();
    }
    let old_sequence = previous.sequence.as_ref().map_or(0, |sequence| sequence.value);
    event.sequence = Some(ical::Sequence::from(if moved { old_sequence + 1 } else { old_sequence }));
    if event != previous {
        event.dtstamp = Some(now_stamp()?);
    }
    Ok(moved)
}

/// Makes `event` say `fields`.
/// `at` in a zone Proton keeps: its own, unless Proton refuses it ("The time zone is not supported", code 2011:
/// `Etc/UTC`, which a Linux system with no zone chosen has, and the others `cera_calendar::zones` lists), then the
/// one Proton keeps for it, as the web calendar writes it; a zone with no name (a fixed offset) in UTC. The moment
/// stays the same.
pub(crate) fn kept_zone(at: &Zoned) -> Zoned {
    let zone = at.time_zone();
    if zone.is_unknown() || *zone == TimeZone::UTC {
        return at.clone();
    }
    let Some(name) = zone.iana_name() else { return at.with_time_zone(TimeZone::UTC) };
    match cera_calendar::zones::proton_zone(name) {
        kept if kept == name => at.clone(),
        "UTC" => at.with_time_zone(TimeZone::UTC),
        kept => TimeZone::get(kept).map_or_else(|_| at.with_time_zone(TimeZone::UTC), |kept| at.with_time_zone(kept)),
    }
}

fn written(event: &mut ical::VEvent, fields: &EventFields) -> Result<(), MailError> {
    let text = |text: &str| Some(text.trim()).filter(|text| !text.is_empty()).map(ical::Text::new);
    event.summary = text(&fields.title).map(ical::Summary::from);
    event.location = text(&fields.location).map(ical::Location::from);
    // The notes, and the conference's block after them as the web calendar writes it.
    let notes = conference::with_details(fields.description.trim(), fields.conference.as_ref());
    event.description = Some(notes).filter(|notes| !notes.trim().is_empty()).map(|notes| ical::Description::from(ical::Text::new(notes)));
    let (start, end): (ical::DateOrDt, Option<ical::DateOrDt>) = match &fields.when {
        When::AllDay { first, last } => {
            // DTEND is the day after, and left out for one day, as the web calendar writes it.
            let end = (last > first).then(|| last.tomorrow()).transpose().map_err(sdk)?;
            (ical::Date::from(*first).into(), end.map(|end| ical::Date::from(end).into()))
        }
        When::Timed { start, end } => {
            let at = |zoned: &Zoned| ical::DateTime::try_from(kept_zone(zoned)).map(ical::DateOrDt::from).map_err(sdk);
            (at(start)?, (end != start).then(|| at(end)).transpose()?)
        }
    };
    event.dtstart = Some(ical::DtStart::from(start));
    event.dtend = end.map(ical::DtEnd::from);
    event.duration = None;
    event.rrule = fields.repeat.as_deref().map(rule).transpose()?;
    Ok(())
}

/// An RRULE from its value, read as Proton's iCal crate reads one.
fn rule(value: &str) -> Result<ical::RRule, MailError> {
    let refused = || MailError::Proton(Problem::Refused { code: 0, message: format!("{value} is not a rule for repeating") });
    if value.contains(['\r', '\n', ':']) {
        return Err(refused());
    }
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:{}\r\nBEGIN:VEVENT\r\nUID:r\r\nDTSTAMP:20260101T000000Z\r\n\
         DTSTART:20260101T000000Z\r\nRRULE:{value}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        prodid()
    );
    let parsed = ical::VCalendar::from_bytes(ics.as_bytes()).map_err(|_| refused())?;
    let rule = parsed.cal.events.into_iter().next().and_then(|event| event.rrule).ok_or_else(refused)?;
    // One Proton's apps would not make: Proton refuses it, and the web calendar could not edit it.
    let until = value.split(';').find_map(|part| part.trim().strip_prefix("UNTIL="));
    if !cera_calendar::rules::supported(&rule.value, until) {
        return Err(MailError::Proton(Problem::Refused { code: 0, message: format!("Proton does not keep events repeating as {value}") }));
    }
    Ok(rule)
}

/// An RRULE's value, as Proton's iCal crate writes it.
pub(super) fn rule_text(rrule: ical::RRule) -> String {
    ics(ical::VEvent { rrule: Some(rrule), ..ical::VEvent::default() })
        .lines()
        .find_map(|line| line.trim_end_matches('\r').strip_prefix("RRULE:").map(str::to_owned))
        .unwrap_or_default()
}

/// When `event` is, from its DTSTART and DTEND (or its length, or none).
pub(super) fn when(event: &ical::VEvent) -> Result<When, MailError> {
    let start = event.dtstart.as_ref().map(|start| start.value.clone()).ok_or_else(|| MailError::Sdk("the event has no start".to_owned()))?;
    let end = event.dtend.as_ref().map(|end| end.value.clone());
    match start {
        ical::DateOrDt::Date(first) => {
            let first = Date::from(first);
            let last = match end {
                Some(ical::DateOrDt::Date(end)) => Date::from(end).yesterday().map_err(sdk)?.max(first),
                _ => first,
            };
            Ok(When::AllDay { first, last })
        }
        start @ ical::DateOrDt::DateTime(_) => {
            // A floating time (no zone) is read as UTC; Proton's apps write none.
            let start = Zoned::try_from(start).map_err(sdk)?;
            let end = match end {
                Some(end @ ical::DateOrDt::DateTime(_)) => Zoned::try_from(end).map_err(sdk)?,
                _ => match &event.duration {
                    Some(duration) => start.checked_add(cera_calendar::recurrence::span_of(duration)).map_err(sdk)?,
                    None => start.clone(),
                },
            };
            Ok(When::Timed { start, end })
        }
    }
}

/// A new event's UID, as the web calendar makes one (`packages/calendar/helper.ts`): 21 random bytes.
fn uid_text(event: &ical::VEvent) -> String {
    event.uid.as_ref().map(|uid| uid.value.as_str().to_owned()).unwrap_or_default()
}

fn new_uid() -> String {
    let random = generate_secure_random_bytes::<21>();
    format!("{}@proton.me", base64::prelude::BASE64_URL_SAFE_NO_PAD.encode(random))
}

fn now_stamp() -> Result<ical::DtStamp, MailError> {
    let now = Zoned::now().with_time_zone(TimeZone::UTC);
    Ok(ical::DtStamp::from(ical::DateTime::try_from(now).map_err(sdk)?))
}

/// One part as a calendar of its own. Its zones are named by TZID alone, with no VTIMEZONE, as the web calendar
/// writes them, so the check finds them unknown; that is expected.
pub(super) fn ics(part: ical::VEvent) -> String {
    match ical::VCalendar::new(prodid()).with_event(part).validate() {
        ical::ValidatedVCalendar::Clean(calendar) => calendar.to_string(),
        ical::ValidatedVCalendar::Dirty(calendar) => calendar.to_string(),
    }
}

/// `ics` with `lines` folded before the event's end, as Proton's apps write the properties the SDK's iCal does not.
pub(super) fn with_lines(ics: String, lines: &[String]) -> String {
    if lines.is_empty() {
        return ics;
    }
    let extra: String = lines.iter().map(|line| folded(line)).collect();
    ics.replacen("END:VEVENT\r\n", &format!("{extra}END:VEVENT\r\n"), 1)
}

/// One content line folded at 75 octets, as RFC 5545 asks, with its line end.
pub(super) fn folded(line: &str) -> String {
    let mut out = String::new();
    let mut width = 0;
    for character in line.chars() {
        if width + character.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(character);
        width += character.len_utf8();
    }
    out.push_str("\r\n");
    out
}

fn prodid() -> String {
    format!("-//Cera//cera-core {}//EN", crate::product::VERSION)
}

/// Signs and encrypts an event's parts.
struct Sealer<'a, P: PGPProviderSync> {
    pgp: &'a P,
    session_key: P::SessionKey,
    signing_key: &'a P::PrivateKey,
}

impl<'a, P: PGPProviderSync> Sealer<'a, P> {
    fn new(pgp: &'a P, keys: &'a Keys<P>, session_key: P::SessionKey) -> Result<Self, MailError> {
        // The member's address's primary key signs, as in the web calendar (`getCreationKeys`).
        let address_key =
            keys.member.primary_default().ok_or_else(|| MailError::Sdk("the calendar's address has no key".to_owned()))?;
        Ok(Self { pgp, session_key, signing_key: &address_key.private_key })
    }

    /// The parts of `event` as the sync request takes them (`veventHelper.ts`, `getVeventParts`): the shared ones
    /// (times, the rule and the conference's ID signed, the words and the conference's link encrypted) and the
    /// calendar's (its status).
    fn parts(&self, event: &ical::VEvent, conference: Option<&Conference>) -> Result<Value, MailError> {
        let base = || {
            let mut part = ical::VEvent::default();
            part.uid.clone_from(&event.uid);
            part.dtstamp.clone_from(&event.dtstamp);
            part
        };
        let mut shared_signed = base();
        shared_signed.dtstart.clone_from(&event.dtstart);
        shared_signed.dtend.clone_from(&event.dtend);
        shared_signed.recurrence_id.clone_from(&event.recurrence_id);
        shared_signed.rrule.clone_from(&event.rrule);
        shared_signed.exdates.clone_from(&event.exdates);
        shared_signed.organizer.clone_from(&event.organizer);
        shared_signed.sequence.clone_from(&event.sequence);

        let mut shared_encrypted = base();
        shared_encrypted.created.clone_from(&event.created);
        shared_encrypted.description.clone_from(&event.description);
        shared_encrypted.summary.clone_from(&event.summary);
        shared_encrypted.location.clone_from(&event.location);

        let mut calendar_signed = base();
        calendar_signed.exdates.clone_from(&event.exdates);
        calendar_signed.status = event.status;
        calendar_signed.transp = event.transp;

        // `SHARED_SIGNED_FIELDS` and `SHARED_ENCRYPTED_FIELDS` hold the conference's two properties.
        let (id_line, url_line) = conference.map(|conference| (conference.id_line(), conference.url_line())).unzip();
        let mut parts = json!({
            "SharedEventContent": [
                self.signed_with(shared_signed, id_line.as_slice())?,
                self.sealed_with(shared_encrypted, url_line.as_slice())?,
            ],
            "CalendarEventContent": [self.signed(calendar_signed)?],
            "Attendees": [],
        });
        if !event.attendees.is_empty() {
            // The attendees encrypted alone, each answer left to Proton's `Attendees` (`fromInternalAttendee`).
            let mut attendees = ical::VEvent::default();
            attendees.uid.clone_from(&event.uid);
            attendees.attendees = event.attendees.iter().cloned().map(|attendee| ical::Attendee { partstat: None, ..attendee }).collect();
            parts["AttendeesEventContent"] = json!([self.sealed(attendees)?]);
        }
        Ok(parts)
    }

    fn signed(&self, part: ical::VEvent) -> Result<Value, MailError> {
        self.signed_with(part, &[])
    }

    /// The part signed, with `lines` the SDK's iCal does not write.
    fn signed_with(&self, part: ical::VEvent, lines: &[String]) -> Result<Value, MailError> {
        let ics = with_lines(ics(part), lines);
        let signature = self.signature(&ics)?;
        Ok(json!({ "Type": SIGNED, "Data": ics, "Signature": signature }))
    }

    fn sealed(&self, part: ical::VEvent) -> Result<Value, MailError> {
        self.sealed_with(part, &[])
    }

    /// The part signed and encrypted, with `lines` the SDK's iCal does not write.
    fn sealed_with(&self, part: ical::VEvent, lines: &[String]) -> Result<Value, MailError> {
        let ics = with_lines(ics(part), lines);
        let signature = self.signature(&ics)?;
        let encrypted = self.pgp.new_encryptor().with_session_key_ref(&self.session_key).encrypt(&ics).map_err(sdk)?;
        let data = BASE64_STANDARD.encode(encrypted.as_data_packet());
        Ok(json!({ "Type": ENCRYPTED_AND_SIGNED, "Data": data, "Signature": signature }))
    }

    fn signature(&self, ics: &str) -> Result<String, MailError> {
        let signature = self
            .pgp
            .new_signer()
            .with_signing_key(self.signing_key)
            .sign_detached(ics.as_bytes(), DataEncoding::Armor)
            .map_err(sdk)?;
        String::from_utf8(signature).map_err(sdk)
    }
}
