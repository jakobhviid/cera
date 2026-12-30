//! The invitee's own copy of an event (DESIGN.md, "The event's card", an invitation's lines; the events plan's EV3c,
//! the maintainer's "the invitee owns their copy", 2026-12-30): what the person may change of an invitation they did not
//! organise, and what their card reads of it beyond the occurrence, as Proton's web calendar lets an invitee
//! (`EventForm.tsx`: Notifications and Calendar stay editable when `canEditSharedEventData` is false).
//!
//! - **Their reminders** go through Proton's personal part (`PUT calendar/v1/{id}/events/{id}/personal`, the web
//!   calendar's `getUpdatePersonalPartActions`): the organiser's parts are not the person's to sign. An invitation still
//!   sealed to the person's address (one Proton put in the calendar itself) has its key packet moved to the calendar's
//!   key first, as the web calendar's `reencryptSharedEvent` and the SDK's answering do.
//! - **What an update changed** is read from the copy the store held before the organiser's update
//!   (`store::was_of`), kept until the person answers: no request.
//! - **The notes given with answers** (Proton's "Reply with a note") are opened from the event as kept, with the
//!   event's own session key: no request. They are not verified (the web calendar verifies them with each attendee's
//!   keys, a request per person; Cera reads the store only to show a card) and are shown as plain text, never as links.

use std::collections::HashMap;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use mail_calendar_api_v1::{CalendarEvent, CalendarNotification, CalendarNotificationsUpdate, ProtonCalendar as _};
use mail_crypto_calendar::{CalendarEventDecryptor, CalendarKeyPacketUpgrader, KeyPacketRef, KeyPackets};
use mail_crypto_inbox::proton_crypto::crypto::{DataEncoding, Decryptor as _, DecryptorSync as _, PGPProviderSync, VerifiedData as _};
use mail_ical as ical;
use serde_json::Value;

use cera_calendar::invitee::Copy;
use cera_calendar::pane::Answer as Said;

use super::{Keys, Reminder, fields_of, people, store};
use crate::calendar::CalendarInfo;
use crate::core::OpenAccount;
use crate::invitations::Answer;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// What an invitation's card reads of the person's copy beyond the occurrence, from the store alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnCopy {
    /// What the organiser's last update changed, not yet answered: the copy before it, and the copy now.
    pub changed: Option<(Copy, Copy)>,
    /// The notes given with answers, by the attendee's address in lower case.
    pub notes: HashMap<String, String>,
}

/// An answer as the invitee's words take it.
fn said(answer: Option<Answer>) -> Option<Said> {
    match answer? {
        Answer::Yes => Some(Said::Going),
        Answer::Maybe => Some(Said::Maybe),
        Answer::No => Some(Said::NotGoing),
    }
}

/// An event's times as the calendar's words take them.
fn times(when: super::When) -> cera_calendar::recurrence::When {
    match when {
        super::When::AllDay { first, last } => cera_calendar::recurrence::When::AllDay { first, last },
        super::When::Timed { start, end } => cera_calendar::recurrence::When::Timed { start, end },
    }
}

/// Whether Proton's copy `raw` is an invitation the person did not organise.
fn invitation(raw: &Value) -> bool {
    raw["IsOrganizer"].as_u64() == Some(0)
}

impl OpenAccount {
    /// What the card of the event `event_id` in `calendar` reads beyond its occurrence ([`OwnCopy`]: what changed, for
    /// an invitation; the notes sent with the answers, for any event with attendees): read from
    /// the store and opened with the calendar's kept keys, asking Proton nothing. Empty where the store holds no copy
    /// of it, or its keys are not kept.
    pub async fn own_copy(&self, calendar: &CalendarInfo, event_id: &str) -> Result<OwnCopy, MailError> {
        let mut tether = self.context().user_stash().connection();
        let Some(raw) = store::kept_event(&mut tether, &calendar.id, event_id).await? else { return Ok(OwnCopy::default()) };
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let Some((bootstrap, keys)) = self.unlocked_kept(&pgp, &calendar.id).await? else { return Ok(OwnCopy::default()) };
        let copy = |raw: Value| {
            let (keys, bootstrap) = (&keys, &bootstrap);
            let pgp = &pgp;
            async move {
                let event: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
                let (vevent, texts) = keys.decrypt_parts(self, pgp, bootstrap, &event).await?;
                let fields = fields_of(&vevent, &raw, &texts)?;
                let (_, _, invited) = people(&vevent, &raw, Some(&calendar.email));
                let text = |text: String| Some(text).filter(|text| !text.trim().is_empty());
                let copy = Copy {
                    title: fields.title,
                    when: times(fields.when),
                    place: text(fields.location),
                    notes: text(fields.description),
                    answer: said(invited.and_then(|invited| invited.answer)),
                };
                Ok::<_, MailError>((copy, vevent, event))
            }
        };
        let (now, vevent, event) = copy(raw.clone()).await?;
        let changed = match store::was_of(&mut tether, &calendar.id, event_id).await? {
            Some(was) if invitation(&raw) => copy(was).await.ok().map(|(was, _, _)| (was, now)),
            _ => None,
        };
        let notes = self.notes_of(&pgp, &keys, &bootstrap, &vevent, &event, &raw).await;
        Ok(OwnCopy { changed, notes })
    }

    /// The notes the event's attendees gave with their answers, opened with the event's session key; one that does not
    /// open is left out.
    async fn notes_of<P: PGPProviderSync>(
        &self,
        pgp: &P,
        keys: &Keys<P>,
        bootstrap: &mail_calendar_api_v1::CalendarBootstrap,
        vevent: &ical::VEvent,
        event: &CalendarEvent,
        raw: &Value,
    ) -> HashMap<String, String> {
        let mut notes = HashMap::new();
        // Where the web calendar reads them (`AttendeesInfo.Attendees[].Comment`), the event's top-level attendees after.
        let lists = [&raw["AttendeesInfo"]["Attendees"], &raw["Attendees"]];
        let mut commented: Vec<(&str, &Value)> = Vec::new();
        for attendee in lists.into_iter().filter_map(Value::as_array).flatten() {
            let (Some(token), Some(comment)) = (attendee["Token"].as_str(), attendee.get("Comment").filter(|comment| comment.is_object())) else { continue };
            if !commented.iter().any(|(kept, _)| *kept == token) {
                commented.push((token, comment));
            }
        }
        if commented.is_empty() {
            return notes;
        }
        let other = match &event.address_id {
            Some(id) if *id != bootstrap.member().address_id => match crate::calendar::address_keys(self, pgp, id).await {
                Ok(keys) => Some(keys),
                Err(_) => return notes,
            },
            _ => None,
        };
        let address_keys = other.as_ref().unwrap_or(&keys.member);
        let Ok(decryptor) = CalendarEventDecryptor::new(pgp, address_keys, &keys.calendar, KeyPackets::from_event(event)) else { return notes };
        for (token, comment) in commented {
            let Some(email) = vevent
                .attendees
                .iter()
                .find(|attendee| attendee.x_pm_token.as_ref().is_some_and(|kept| kept.as_str() == token))
                .and_then(|attendee| super::invite::email_of(&attendee.address))
            else {
                continue;
            };
            let Some(message) = comment["Message"].as_str() else { continue };
            let note = match comment["Type"].as_u64() {
                // `ATTENDEE_COMMENT_ENCRYPTION_TYPE.CLEARTEXT`.
                Some(0) => Some(message.to_owned()),
                _ => BASE64_STANDARD
                    .decode(message)
                    .ok()
                    .and_then(|sealed| pgp.new_decryptor().with_session_key_ref(decryptor.session_key()).decrypt(sealed, DataEncoding::Bytes).ok())
                    .map(|opened| String::from_utf8_lossy(opened.as_bytes()).into_owned()),
            };
            if let Some(note) = note.map(|note| note.trim().to_owned()).filter(|note| !note.is_empty()) {
                notes.insert(email.to_lowercase(), note);
            }
        }
        notes
    }

    /// Sets the person's own reminders on the invitation `event_id` in their calendar `calendar_id`: `reminders`, or the calendar's own
    /// with none. Shown at once and marked while Proton is asked, put back if it refuses; gives the reminders it had,
    /// for Undo. One `PUT …/personal`, with one `PUT …/upgrade` before it where the copy is still sealed to the
    /// person's address; the event is read again afterwards, as after an answer.
    pub async fn set_own_reminders(&self, calendar_id: &str, event_id: &str, reminders: Option<Vec<Reminder>>) -> Result<Option<Vec<Reminder>>, MailError> {
        self.editing(async move {
            let event_id = &self.resolved(calendar_id, event_id).await?;
            let raw = self.stored_event(calendar_id, event_id).await?;
            if !invitation(&raw) {
                return Err(MailError::Invitation("You organise this event: its reminders change with it"));
            }
            let before: Option<Vec<Reminder>> = raw.get("Notifications").and_then(Value::as_array).map(|all| all.iter().filter_map(Reminder::from_json).collect());
            if before == reminders {
                return Ok(before);
            }
            if self.context().network_monitor_service().is_os_offline() {
                return Err(MailError::Proton(Problem::Offline));
            }
            let json = reminders.as_ref().map(|reminders| reminders.iter().map(|reminder| reminder.json()).collect::<Vec<_>>());
            let mut shown = raw.clone();
            shown["Notifications"] = json.clone().map_or(Value::Null, Value::Array);
            let mut tether = self.context().user_stash().connection();
            let ids = [event_id.clone()];
            {
                let lock = self.range_locks().of(calendar_id);
                let _keeping = lock.lock().await;
                store::keep_event(&mut tether, calendar_id, &shown).await?;
            }
            store::mark_sending(&mut tether, calendar_id, &ids).await?;
            let sent = async {
                let stored: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
                self.sealed_to_calendar(calendar_id, &stored).await?;
                let notifications = match json {
                    Some(json) => CalendarNotificationsUpdate::SetTo(serde_json::from_value::<Vec<CalendarNotification>>(Value::Array(json)).map_err(sdk)?),
                    None => CalendarNotificationsUpdate::SetToDefault,
                };
                self.context()
                    .session()
                    .update_calendar_event_personal_part(&stored.calendar_id, &stored.id, stored.color.clone(), notifications)
                    .await
                    .map_err(sdk)
            }
            .await;
            if let Err(error) = sent {
                let lock = self.range_locks().of(calendar_id);
                let _keeping = lock.lock().await;
                store::keep_event(&mut tether, calendar_id, &raw).await?;
                drop(_keeping);
                store::unmark_sending(&mut tether, calendar_id, &ids).await?;
                return Err(error);
            }
            let read = self.read_again(calendar_id, event_id).await;
            store::unmark_sending(&mut tether, calendar_id, &ids).await?;
            read?;
            Ok(before)
        })
        .await
    }

    /// Moves the person's copy of the invitation `event_id` (every occurrence) from their calendar `from` to `to`, as
    /// the web calendar moves an attendee's (`getSaveSingleEventActions`, `isSwitchCalendar` with `isAttendee`): made
    /// in `to` from the same event, its session key sealed anew to `to`'s key and its calendar part signed by the
    /// person, the organiser's parts left as Proton holds them (an attendee may not send them), Proton told where it came
    /// from; then deleted from `from` as moved. Gives its ID in `to`. `raw` is the copy kept. Two requests, as the
    /// organiser's move.
    pub(super) async fn move_invitation(&self, from: &str, event_id: &str, to: &str, raw: Value) -> Result<String, MailError> {
        use mail_crypto_inbox::proton_crypto::crypto::{Encryptor as _, EncryptorSync as _};
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let old_bootstrap = self.calendar_bootstrap(from).await?;
        let old_keys = Keys::unlock(self, &pgp, &old_bootstrap).await?;
        let old: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let other = match &old.address_id {
            Some(id) if *id != old_bootstrap.member().address_id => Some(crate::calendar::address_keys(self, &pgp, id).await?),
            _ => None,
        };
        let decryptor = CalendarEventDecryptor::new(&pgp, other.as_ref().unwrap_or(&old_keys.member), &old_keys.calendar, KeyPackets::from_event(&old)).map_err(sdk)?;
        let session_key = decryptor.session_key().clone();
        let (previous, _) = old_keys.decrypt_parts(self, &pgp, &old_bootstrap, &old).await?;

        let new_bootstrap = self.calendar_bootstrap(to).await?;
        let new_keys = Keys::unlock(self, &pgp, &new_bootstrap).await?;
        let key_packet = pgp.new_encryptor().with_encryption_key(&new_keys.calendar.public_key).encrypt_session_key(&session_key).map_err(sdk)?;
        let mut event = previous.clone();
        event.dtstamp = Some(super::now_stamp()?);
        let sealer = super::Sealer::new(&pgp, &new_keys, session_key)?;
        let parts = sealer.parts(&event, None)?;
        let body = serde_json::json!({
            "CalendarEventContent": parts["CalendarEventContent"],
            "Permissions": super::PERMISSIONS,
            "IsOrganizer": 0,
            "IsBreakingChange": 0,
            "IsPersonalSingleEdit": raw.get("IsPersonalSingleEdit").and_then(Value::as_bool).unwrap_or(false),
            "Notifications": raw.get("Notifications").cloned().unwrap_or(Value::Null),
            "Color": raw.get("Color").cloned().unwrap_or(Value::Null),
            "SharedKeyPacket": BASE64_STANDARD.encode(key_packet),
            "SourceCalendarID": from,
            "UID": raw.get("UID").cloned().unwrap_or_else(|| serde_json::json!(super::uid_text(&event))),
            "SharedEventID": raw.get("SharedEventID").cloned().unwrap_or(Value::Null),
        });
        let answers = self.sync_all(to, &new_bootstrap, vec![serde_json::json!({ "Event": body })]).await?;
        let moved = super::made(&answers)?;
        // `DELETION_REASON.CHANGE_CALENDAR`.
        self.sync_all(from, &old_bootstrap, vec![serde_json::json!({ "ID": event_id, "DeletionReason": 1 })]).await?;
        Ok(moved)
    }

    /// Moves the invitation's session key from the person's address key to the calendar's, where Proton put the
    /// invitation in the calendar itself sealed to the address (`AddressKeyPacket`): one `PUT …/upgrade`, as the SDK's
    /// answering does first (`exec_upgrade_event`). Nothing for one sealed to the calendar already.
    async fn sealed_to_calendar(&self, calendar_id: &str, stored: &CalendarEvent) -> Result<(), MailError> {
        let (Some(packet), Some(address)) = (&stored.address_key_packet, &stored.address_id) else { return Ok(()) };
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let address_keys = crate::calendar::address_keys(self, &pgp, address).await?;
        let upgraded = CalendarKeyPacketUpgrader::upgrade(&pgp, &address_keys, &keys.calendar, KeyPacketRef::from_base64(packet)).map_err(sdk)?;
        self.context().session().upgrade_calendar_event_invite(&stored.calendar_id, &stored.id, upgraded.as_base64()).await.map_err(sdk)
    }
}

/// Lets the invitation's earlier copy go once the person has answered it, from wherever they answered (Mail's card).
pub(crate) async fn forget_earlier_copy(account: &OpenAccount, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
    store::forget_was(&mut account.context().user_stash().connection(), calendar_id, event_id).await
}
