//! An event with attendees, kept by its organizer as the web calendar keeps one (`inviteActions.ts`,
//! `getSaveSingleEventActions.ts`, `getDeleteEventActions.ts`, `packages/calendar/mailIntegration/invite.ts`):
//!
//! - **Made:** the event first without its attendees, so Proton gives it its shared ID; then the invitation mailed to
//!   each (`METHOD:REQUEST`); then the attendees added to the event, each with a token from the event's UID and their
//!   canonical address, and the event's session key sealed to each Proton attendee's key, so Proton puts it in their
//!   calendars (`AddedProtonAttendees`).
//! - **Changed:** an update mailed to those still invited when what the invitation says changed, the invitation to
//!   those added, a cancellation to those taken off; a new time asks everyone to answer again.
//! - **Deleted:** a cancellation mailed to each first.
//!
//! The mails go as the web calendar sends them, through the SDK's direct send (`send_ics`, patch 0012). Proton applies
//! a Proton attendee's answer to the organizer's event itself; an outside attendee's answer by mail is not read yet.

use std::collections::HashMap;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use jiff::Zoned;
use jiff::civil::Date;
use mail_calendar_api_v1::{CalendarAttendeeStatus, CalendarBootstrap, CalendarEvent, ProtonCalendar as _};
use mail_core_api::services::proton::PrivateEmail;
use mail_core_common::models::{Address, ModelIdExtension as _};
use mail_crypto_inbox::keys::{PackageCryptoType, SendPreferences};
use mail_crypto_inbox::proton_crypto::crypto::{
    Decryptor as _, DecryptorSync as _, Encryptor as _, EncryptorSync as _, PGPProvider, PGPProviderSync,
};
use mail_ical as ical;
use mail_muon::http::HttpReqExt as _;
use serde_json::{Value, json};
use sha1::{Digest as _, Sha1};

use super::ahead::Offline;
use super::{
    EventFields, Invitee, Keys, Opened, When, create_item, folded, made, now_stamp, prodid, reminders_json, uid_text,
    update_item, versioned, when, written,
};
use crate::core::OpenAccount;
use crate::invitations::Answer;
use crate::mail::{MailError, sdk};

/// How an attendee is asked to see the event, from the [`PrivateEmail`] the SDK's sending knows them by.
type Preferences<P> = HashMap<PrivateEmail, SendPreferences<<P as PGPProvider>::PublicKey>>;

/// Whether Proton keeps attendees for the stored event `raw`.
pub(super) fn has_attendees(raw: &Value) -> bool {
    raw.get("Attendees").and_then(Value::as_array).is_some_and(|all| !all.is_empty())
}

pub(super) fn email_of(address: &ical::CalAddress) -> Option<String> {
    match address {
        ical::CalAddress::Email(email) => Some(email.value().as_str().to_owned()),
        ical::CalAddress::Url(_) => None,
    }
}

/// Proton's `ATTENDEE_STATUS_API`.
fn answer_of(status: u64) -> Option<Answer> {
    match status {
        1 => Some(Answer::Maybe),
        2 => Some(Answer::No),
        3 => Some(Answer::Yes),
        _ => None,
    }
}

/// Proton's `ATTENDEE_STATUS_API` for `answer`.
pub(super) fn status_of(answer: Answer) -> u64 {
    match answer {
        Answer::Maybe => 1,
        Answer::No => 2,
        Answer::Yes => 3,
    }
}

/// Each attendee's answer as Proton keeps it, by token.
fn statuses(raw: &Value) -> HashMap<String, u64> {
    raw.get("Attendees")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|attendee| Some((attendee["Token"].as_str()?.to_owned(), attendee["Status"].as_u64()?)))
        .collect()
}

/// Those invited to `vevent`, with their answers from Proton's `Attendees`.
pub(super) fn invitees(vevent: &ical::VEvent, raw: &Value) -> Vec<Invitee> {
    let statuses = statuses(raw);
    vevent
        .attendees
        .iter()
        .filter_map(|attendee| {
            let email = email_of(&attendee.address)?;
            let token = attendee.x_pm_token.as_ref().map(|token| token.as_str().to_owned());
            let answer = token.and_then(|token| statuses.get(&token).copied()).and_then(answer_of);
            Some(Invitee { email, optional: attendee.role == Some(ical::Role::OptParticipant), answer })
        })
        .collect()
}

/// Who an event is with, for a window: its organizer, its attendees with their names and answers as Proton keeps them,
/// and the person's own place when they were invited, found by `email` (the calendar's address) as an attendee of an
/// event they do not organize (Proton's `IsOrganizer`), their answer by their token.
pub(in crate::calendar) fn people(
    vevent: &ical::VEvent,
    raw: &Value,
    email: Option<&str>,
) -> (Option<crate::invitations::Person>, Vec<super::super::Attendee>, Option<super::super::Invited>) {
    use crate::invitations::Person;
    let statuses = statuses(raw);
    let name = |cn: Option<&ical::Cn>| cn.map(|cn| cn.value.as_str().to_owned()).filter(|name| !name.trim().is_empty());
    let organizer = vevent.organizer.as_ref().and_then(|organizer| {
        Some(Person { name: name(organizer.cn.as_ref()), email: email_of(&organizer.address)? })
    });
    let mut attendees = Vec::new();
    let mut invited = None;
    let organizing = raw.get("IsOrganizer").and_then(Value::as_u64).is_some_and(|organizing| organizing != 0);
    for attendee in &vevent.attendees {
        let Some(address) = email_of(&attendee.address) else { continue };
        let token = attendee.x_pm_token.as_ref().map(|token| token.as_str().to_owned());
        let answer = token.and_then(|token| statuses.get(&token).copied()).and_then(answer_of);
        let is_me = email.is_some_and(|email| same_address(email, &address));
        let is_organizer = organizer.as_ref().is_some_and(|organizer| same_address(&organizer.email, &address));
        if is_me && !organizing && !is_organizer {
            invited = Some(super::super::Invited { answer });
        }
        attendees.push(super::super::Attendee { person: Person { name: name(attendee.cn.as_ref()), email: address }, answer });
    }
    (organizer, attendees, invited)
}

/// Whether two addresses are one: the same without case, or the same Proton address as Proton reads one
/// (`canonicalizeInternalEmail`: no dots, dashes or underscores in the name, nothing after a plus).
pub(in crate::calendar) fn same_address(first: &str, second: &str) -> bool {
    let canonical = |address: &str| {
        let address = address.trim().to_lowercase();
        match address.rsplit_once('@') {
            Some((name, domain)) if PROTON_DOMAINS.contains(&domain) => {
                let name = name.split('+').next().unwrap_or(name).replace(['.', '-', '_'], "");
                format!("{name}@{domain}")
            }
            _ => address,
        }
    };
    canonical(first) == canonical(second)
}

/// Proton's own domains, where its addresses are read without dots (`PROTONMAIL_DOMAINS`).
const PROTON_DOMAINS: [&str; 4] = ["proton.me", "protonmail.com", "protonmail.ch", "pm.me"];

/// An attendee's token, as the web calendar makes it (`generateAttendeeToken`): the SHA-1 of the event's UID and
/// the attendee's canonical address, each character taken as one byte (`binaryStringToUint8Array`), in hex.
fn token(uid: &str, canonical: &str) -> String {
    #[allow(clippy::cast_possible_truncation, reason = "a binary string's characters are bytes, as in JavaScript")]
    let bytes: Vec<u8> = uid.chars().chain(canonical.chars()).map(|character| character as u32 as u8).collect();
    hex::encode(Sha1::digest(&bytes))
}

/// A new attendee as the web calendar's form writes one (`modelToProperties`, `getSupportedAttendee`).
fn attendee(invitee: &Invitee, token: String) -> ical::Attendee {
    let role = if invitee.optional { ical::Role::OptParticipant } else { ical::Role::ReqParticipant };
    let mut attendee = ical::Attendee::from(ical::EmailAddress::from(invitee.email.clone()))
        .with_cn(invitee.email.clone())
        .with_role(role)
        .with_partstat(ical::PartStat::NeedsAction)
        .with_rsvp(true);
    attendee.x_pm_token = Some(token.into());
    attendee
}

/// What a mail about an event is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Invitation,
    Update,
    Cancellation,
    /// An attendee's answer to the organizer; the event holds that attendee alone.
    Reply,
}

impl OpenAccount {
    /// Makes `event`, which says `fields`, with its attendees: see the module's notes. Gives its ID.
    pub(super) async fn create_invited<P: PGPProviderSync>(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        pgp: &P,
        keys: &Keys<P>,
        mut event: ical::VEvent,
        fields: &EventFields,
    ) -> Result<String, MailError> {
        let organizer = self.organizer(bootstrap).await?;
        event.organizer = Some(organizer.property());
        let notifications = reminders_json(fields.reminders.as_ref());
        let mut item = create_item(pgp, keys, &event, fields.conference.as_ref(), notifications.clone(), false)?;
        self.with_meet_title(bootstrap, &mut item, fields, None).await?;
        let answers = self.sync_all(calendar_id, bootstrap, vec![item]).await?;
        let id = made(&answers)?;
        // Shown since the first request, the event stays marked as on its way until its attendees are with Proton.
        let inviting = async {
            let raw = match answers.iter().rev().find_map(|answer| answer.event.clone()) {
                Some(raw) if raw.get("SharedKeyPacket").is_some() => raw,
                _ => self.stored_event(calendar_id, &id).await?,
            };
            let mut opened = self.open_event(pgp, keys, bootstrap, raw, "inviting to an event").await?;
            opened.conference.clone_from(&fields.conference);

            let emails: Vec<String> = fields.attendees.iter().map(|invitee| invitee.email.clone()).collect();
            let canonical = self.canonical_emails(&emails).await?;
            let uid = uid_text(&event);
            event.attendees =
                fields.attendees.iter().map(|invitee| attendee(invitee, token(&uid, &canonical.of(&invitee.email)))).collect();

            let preferences = mail_common::ics_send_preferences(self.context(), pgp, &emails).await.map_err(sdk)?;
            let added = proton_attendees(pgp, &opened.session_key, &preferences)?;
            let shared_id = opened.raw["SharedEventID"].as_str().unwrap_or_default().to_owned();
            let ics = self.invite_ics(&event, ical::Method::Request, request_lines(&shared_id, &opened.session_key, opened.conference.as_ref())).await?;
            self.send_mail(pgp, bootstrap, preferences, Kind::Invitation, &event, None, &ics).await?;

            let statuses = HashMap::new();
            let mut item = update_item(pgp, keys, opened, &event, notifications)?;
            item["Event"]["Attendees"] = attendee_statuses(&event, &statuses);
            item["Event"]["AddedProtonAttendees"] = json!(added);
            self.sync_all(calendar_id, bootstrap, vec![item]).await?;
            Ok::<_, MailError>(())
        };
        self.while_sending(calendar_id, std::slice::from_ref(&id), inviting).await??;
        Ok(id)
    }

    /// Changes the stored event `raw`, which has attendees or is given some, to say `fields`: see the module's
    /// notes. A series given a new time loses its single edits, as without attendees.
    pub(super) async fn update_invited<P: PGPProviderSync>(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        pgp: &P,
        keys: &Keys<P>,
        raw: Value,
        fields: &EventFields,
    ) -> Result<(), MailError> {
        let organizer = self.organizer(bootstrap).await?;
        let mut opened = self.open_organized(pgp, keys, bootstrap, raw, &organizer).await?;
        let previous = opened.vevent.clone();
        let conference_changed = opened.conference != fields.conference;
        opened.conference.clone_from(&fields.conference);
        if previous.recurrence_id.is_some() {
            // The web calendar changes a series with attendees as a whole (`getSaveEventActions`).
            return Err(MailError::Unsupported("changing one occurrence of an event with attendees"));
        }
        let mut event = previous.clone();
        written(&mut event, fields)?;
        if event.organizer.is_none() {
            event.organizer = Some(organizer.property());
        }

        let old: Vec<(String, ical::Attendee)> = previous
            .attendees
            .iter()
            .filter_map(|attendee| Some((email_of(&attendee.address)?, attendee.clone())))
            .collect();
        let mut asked: Vec<String> = old.iter().map(|(email, _)| email.clone()).collect();
        asked.extend(fields.attendees.iter().map(|invitee| invitee.email.clone()));
        let canonical = self.canonical_emails(&asked).await?;
        let uid = uid_text(&event);

        let mut kept = Vec::new();
        let mut added = Vec::new();
        event.attendees = fields
            .attendees
            .iter()
            .map(|invitee| {
                let found = old.iter().find(|(email, _)| canonical.of(email) == canonical.of(&invitee.email));
                match found {
                    Some((email, attendee)) => {
                        kept.push(email.clone());
                        let role = if invitee.optional { ical::Role::OptParticipant } else { ical::Role::ReqParticipant };
                        ical::Attendee { role: Some(role), ..attendee.clone() }
                    }
                    None => {
                        added.push(invitee.email.clone());
                        attendee(invitee, token(&uid, &canonical.of(&invitee.email)))
                    }
                }
            })
            .collect();
        let removed: Vec<String> = old.iter().map(|(email, _)| email.clone()).filter(|email| !kept.contains(email)).collect();

        let moved = versioned(&previous, &mut event)?;
        let mut statuses = statuses(&opened.raw);
        if moved {
            // A new time asks everyone again (`invite.ts`, a REQUEST with a new SEQUENCE).
            statuses.clear();
            for attendee in &mut event.attendees {
                attendee.partstat = Some(ical::PartStat::NeedsAction);
            }
        }
        let changed = says_otherwise(&previous, &event) || conference_changed;
        let shared_id = opened.raw["SharedEventID"].as_str().unwrap_or_default().to_owned();

        // The change shown at once (`ahead`), before any mail goes: the event as Proton will keep it, marked as on its
        // way, while the mails and the change go.
        let (raw, session_key, conference) = (opened.raw.clone(), opened.session_key.clone(), opened.conference.clone());
        let previous_title = previous.summary.as_ref().map(|summary| summary.value.as_str().to_owned()).unwrap_or_default();
        let mut item = update_item(pgp, keys, opened, &event, reminders_json(fields.reminders.as_ref()))?;
        item["Event"]["Attendees"] = attendee_statuses(&event, &statuses);
        if !removed.is_empty() {
            item["Event"]["RemovedAttendeeAddresses"] = json!(removed);
        }
        // Changes waiting in the outbox go first, as with any change.
        let waiting = self.send_waiting(calendar_id).await?;
        let mut ahead = self.put_ahead(calendar_id, bootstrap, std::slice::from_ref(&item)).await?;
        let shown = std::slice::from_ref(&item).to_vec();

        // The mails first, as the web calendar sends them: if one fails, the event is put back as it was.
        let mailed = async {
            if !removed.is_empty() {
                let preferences = mail_common::ics_send_preferences(self.context(), pgp, &removed).await.map_err(sdk)?;
                let ics = self.invite_ics(&previous, ical::Method::Cancel, vec![shared_line(&shared_id)]).await?;
                self.send_mail(pgp, bootstrap, preferences, Kind::Cancellation, &previous, None, &ics).await?;
            }
            let request = if kept.is_empty() && added.is_empty() || !changed && added.is_empty() {
                None
            } else {
                Some(self.invite_ics(&event, ical::Method::Request, request_lines(&shared_id, &session_key, conference.as_ref())).await?)
            };
            if let (Some(ics), true, false) = (&request, changed, kept.is_empty()) {
                let preferences = mail_common::ics_send_preferences(self.context(), pgp, &kept).await.map_err(sdk)?;
                self.send_mail(pgp, bootstrap, preferences, Kind::Update, &event, Some(&previous), ics).await?;
            }
            let mut proton_added = Vec::new();
            if let (Some(ics), false) = (&request, added.is_empty()) {
                let preferences = mail_common::ics_send_preferences(self.context(), pgp, &added).await.map_err(sdk)?;
                proton_added = proton_attendees(pgp, &session_key, &preferences)?;
                self.send_mail(pgp, bootstrap, preferences, Kind::Invitation, &event, None, ics).await?;
            }
            let lost = if moved { self.lost_edits(calendar_id, &previous, &raw, None).await? } else { Vec::new() };
            Ok::<_, MailError>((proton_added, lost))
        };
        let (proton_added, lost) = match mailed.await {
            Ok(done) => done,
            Err(error) => {
                self.take_ahead_back(calendar_id, &shown, &ahead).await?;
                return Err(error);
            }
        };
        if !proton_added.is_empty() {
            item["Event"]["AddedProtonAttendees"] = json!(proton_added);
        }
        if let Err(error) = self.with_meet_title(bootstrap, &mut item, fields, Some(&previous_title)).await {
            self.take_ahead_back(calendar_id, &shown, &ahead).await?;
            return Err(error);
        }
        // A series' single edits a new time leaves behind go with it, shown gone at once too.
        if !lost.is_empty() {
            ahead.join(self.put_ahead(calendar_id, bootstrap, &lost).await?);
        }
        let mut items = lost;
        items.push(item);
        self.send_ahead(calendar_id, bootstrap, items, ahead, Offline::Fail, waiting).await?;
        Ok(())
    }

    /// What goes before the stored event `raw`, which has attendees, is deleted (`getDeleteEventActions`): a
    /// cancellation mailed to each attendee of one the person organizes, its SEQUENCE one up; for one they were
    /// invited to and had said yes or maybe to, a decline to its organizer (`EventPopover`'s
    /// `sendCancellationNotice`), unless it was cancelled.
    pub(super) async fn before_delete(&self, bootstrap: &CalendarBootstrap, raw: Value) -> Result<(), MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = Keys::unlock(self, &pgp, bootstrap).await?;
        let organizer = self.organizer(bootstrap).await?;
        let stored: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let mut event = keys.decrypt(self, &pgp, bootstrap, &stored).await?;
        if !organizer.organizes(&event) {
            return self.decline_invited(&pgp, bootstrap, &organizer, &stored, &raw, event).await;
        }
        let emails: Vec<String> = event.attendees.iter().filter_map(|attendee| email_of(&attendee.address)).collect();
        if emails.is_empty() {
            return Ok(());
        }
        let sequence = event.sequence.as_ref().map_or(0, |sequence| sequence.value);
        event.sequence = Some(ical::Sequence::from(sequence + 1));
        let shared_id = raw["SharedEventID"].as_str().unwrap_or_default();
        let preferences = mail_common::ics_send_preferences(self.context(), &pgp, &emails).await.map_err(sdk)?;
        let ics = self.invite_ics(&event, ical::Method::Cancel, vec![shared_line(shared_id)]).await?;
        self.send_mail(&pgp, bootstrap, preferences, Kind::Cancellation, &event, None, &ics).await
    }

    /// The decline an invitation the person had said yes or maybe to is given before it is taken off their calendar
    /// (`decline_invited`), whoever the event's ICS names as organiser: Proton's own `IsOrganizer` has said the person
    /// does not organise `raw`. Nothing is mailed or answered for one cancelled, declined or not yet answered.
    pub(super) async fn decline_before_removal(&self, bootstrap: &CalendarBootstrap, raw: Value) -> Result<(), MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = Keys::unlock(self, &pgp, bootstrap).await?;
        let organizer = self.organizer(bootstrap).await?;
        let stored: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let event = keys.decrypt(self, &pgp, bootstrap, &stored).await?;
        self.decline_invited(&pgp, bootstrap, &organizer, &stored, &raw, event).await
    }

    /// Declines an invitation the person had said yes or maybe to, before it is removed: a reply to its organizer
    /// (`METHOD:REPLY`, `PARTSTAT=DECLINED`), then the answer at Proton, as the web calendar does both.
    async fn decline_invited<P: PGPProviderSync>(
        &self,
        pgp: &P,
        bootstrap: &CalendarBootstrap,
        own: &Organizer,
        stored: &CalendarEvent,
        raw: &Value,
        event: ical::VEvent,
    ) -> Result<(), MailError> {
        if event.status == Some(ical::Status::Cancelled) {
            return Ok(());
        }
        let Some(mine) = event
            .attendees
            .iter()
            .find(|attendee| email_of(&attendee.address).is_some_and(|email| email.eq_ignore_ascii_case(&own.email)))
        else {
            return Ok(());
        };
        let token = mine.x_pm_token.as_ref().map(|token| token.as_str().to_owned()).unwrap_or_default();
        let Some(kept) = stored.attendees.iter().find(|attendee| attendee.token.to_string() == token) else {
            return Ok(());
        };
        if !matches!(kept.status, CalendarAttendeeStatus::Yes | CalendarAttendeeStatus::Maybe) {
            return Ok(());
        }
        let Some(to) = event.organizer.as_ref().and_then(|organizer| email_of(&organizer.address)) else {
            return Ok(());
        };
        let mut reply = event.clone();
        reply.attendees = vec![ical::Attendee::from(mine.address.clone()).with_partstat(ical::PartStat::Declined)];
        let mut lines = Vec::new();
        if raw["IsProtonProtonInvite"].as_u64() == Some(1) || raw["IsProtonProtonInvite"] == true {
            lines.push("X-PM-PROTON-REPLY;VALUE=BOOLEAN:TRUE".to_owned());
        }
        let ics = self.invite_ics(&reply, ical::Method::Reply, lines).await?;
        let preferences = mail_common::ics_send_preferences(self.context(), pgp, &[to]).await.map_err(sdk)?;
        self.send_mail(pgp, bootstrap, preferences, Kind::Reply, &reply, None, &ics).await?;
        self.context()
            .session()
            .update_calendar_event_attendee_status(&stored.calendar_id, &stored.id, &kept.id, CalendarAttendeeStatus::No, &Zoned::now())
            .await
            .map_err(sdk)
    }

    /// Opens the stored event `raw` for its organizer to change; one the person was invited to is refused.
    async fn open_organized<P: PGPProviderSync>(
        &self,
        pgp: &P,
        keys: &Keys<P>,
        bootstrap: &CalendarBootstrap,
        raw: Value,
        organizer: &Organizer,
    ) -> Result<Opened<P>, MailError> {
        let stored: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let Some(shared_key_packet) = &stored.shared_key_packet else {
            return Err(MailError::Unsupported("changing an event you were invited to"));
        };
        let (vevent, texts) = keys.decrypt_parts(self, pgp, bootstrap, &stored).await?;
        if !vevent.attendees.is_empty() && !organizer.organizes(&vevent) {
            return Err(MailError::Unsupported("changing an event you were invited to"));
        }
        let packet = BASE64_STANDARD.decode(shared_key_packet).map_err(sdk)?;
        let session_key =
            pgp.new_decryptor().with_decryption_key(&keys.calendar.private_key).decrypt_session_key(packet).map_err(sdk)?;
        let conference = cera_calendar::conference::read(&texts, None);
        Ok(Opened { raw, vevent, session_key, conference })
    }

    /// The person's address the calendar belongs to, which organizes its events and sends their mail.
    pub(in crate::calendar) async fn organizer(&self, bootstrap: &CalendarBootstrap) -> Result<Organizer, MailError> {
        let id = bootstrap.member().address_id.clone();
        let tether = self.context().user_stash().connection();
        let address = Address::find_by_remote_id(id, &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the calendar's address is not known".to_owned()))?;
        Ok(Organizer { email: address.email, name: address.display_name })
    }

    /// Each address in its canonical form, as Proton gives it (`core/v4/addresses/canonical`), in one ask.
    async fn canonical_emails(&self, emails: &[String]) -> Result<Canonical, MailError> {
        let mut found = HashMap::new();
        if emails.is_empty() {
            return Ok(Canonical(found));
        }
        let query: Vec<(&str, &str)> = emails.iter().map(|email| ("Emails[]", email.as_str())).collect();
        let request = crate::api::get("/core/v4/addresses/canonical", &query).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        for item in answer["Responses"].as_array().into_iter().flatten() {
            if let (Some(email), Some(canonical)) = (item["Email"].as_str(), item["Response"]["CanonicalEmail"].as_str()) {
                found.insert(email.to_owned(), canonical.to_owned());
            }
        }
        Ok(Canonical(found))
    }

    /// The `invite.ics` of `event` for `method` (`createInviteIcs`), with its zones and the `lines` Proton's apps
    /// read it by: a request with the whole event and its attendees as kept; a cancellation or a reply with what
    /// names the event alone, a reply with the one answering (in `event`) and its stamp kept.
    async fn invite_ics(&self, event: &ical::VEvent, method: ical::Method, lines: Vec<String>) -> Result<String, MailError> {
        let mut part = if method == ical::Method::Reply {
            let mut part = ical::VEvent::default();
            part.uid.clone_from(&event.uid);
            part.dtstart.clone_from(&event.dtstart);
            part.dtend.clone_from(&event.dtend);
            part.sequence.clone_from(&event.sequence);
            part.recurrence_id.clone_from(&event.recurrence_id);
            part.organizer.clone_from(&event.organizer);
            part.rrule.clone_from(&event.rrule);
            part.exdates.clone_from(&event.exdates);
            part.location.clone_from(&event.location);
            part.summary.clone_from(&event.summary);
            part.dtstamp.clone_from(&event.dtstamp);
            part.attendees.clone_from(&event.attendees);
            part
        } else if method == ical::Method::Cancel {
            let mut part = ical::VEvent::default();
            part.uid.clone_from(&event.uid);
            part.dtstart.clone_from(&event.dtstart);
            part.dtend.clone_from(&event.dtend);
            part.sequence.clone_from(&event.sequence);
            part.recurrence_id.clone_from(&event.recurrence_id);
            part.organizer.clone_from(&event.organizer);
            part.rrule.clone_from(&event.rrule);
            part.location.clone_from(&event.location);
            part.summary.clone_from(&event.summary);
            part.attendees = event.attendees.iter().map(|attendee| ical::Attendee::from(attendee.address.clone())).collect();
            part
        } else {
            let mut part = event.clone();
            part.alarms.clear();
            part
        };
        if part.summary.is_none() {
            part.summary = Some(ical::Summary::from(ical::Text::new("")));
        }
        if method != ical::Method::Reply || part.dtstamp.is_none() {
            part.dtstamp = Some(now_stamp()?);
        }
        let zones: Vec<&str> = [part.dtstart.as_ref().map(|start| &start.value), part.dtend.as_ref().map(|end| &end.value)]
            .into_iter()
            .flatten()
            .filter_map(|date| date.tzid())
            .map(|tzid| tzid.value.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let timezones = if zones.is_empty() {
            Vec::new()
        } else {
            let found = self.context().session().get_calendar_vtimezones(&zones).await.map_err(sdk)?;
            // A zone Proton's text does not parse is left out: DTSTART still names it.
            found.timezones.into_values().filter_map(|text| ical::VTimeZone::from_str(&text).ok().map(|zone| zone.tz)).collect()
        };
        let calendar = ical::VCalendar::new(prodid()).with_method(method).with_event(part).with_timezones(timezones);
        let text = match calendar.validate() {
            ical::ValidatedVCalendar::Clean(calendar) => calendar.to_string(),
            ical::ValidatedVCalendar::Dirty(calendar) => calendar.to_string(),
        };
        let extra: String = lines.iter().map(|line| folded(line)).collect();
        Ok(text.replacen("END:VEVENT\r\n", &format!("{extra}END:VEVENT\r\n"), 1))
    }

    /// Mails `ics` about `event` to those `preferences` were asked for, from the calendar's address.
    #[allow(clippy::too_many_arguments, reason = "one mail's parts")]
    async fn send_mail<P: PGPProviderSync>(
        &self,
        pgp: &P,
        bootstrap: &CalendarBootstrap,
        preferences: Preferences<P>,
        kind: Kind,
        event: &ical::VEvent,
        before: Option<&ical::VEvent>,
        ics: &str,
    ) -> Result<(), MailError> {
        let method = match kind {
            Kind::Cancellation => "cancel",
            Kind::Reply => "reply",
            Kind::Invitation | Kind::Update => "request",
        };
        let subject = subject(kind, event)?;
        let body = body(kind, event, before)?;
        let address = &bootstrap.member().address_id;
        mail_common::send_ics(self.context(), pgp, address, preferences, &subject, &body, ics, method).await.map_err(sdk)
    }
}

/// The address that organizes.
pub(in crate::calendar) struct Organizer {
    pub(in crate::calendar) email: String,
    name: String,
}

impl Organizer {
    /// `ORGANIZER;CN=<name or address>:mailto:<address>` (`buildVcalOrganizer`).
    fn property(&self) -> ical::Organizer {
        let cn = if self.name.trim().is_empty() { self.email.clone() } else { self.name.clone() };
        ical::Organizer::from(ical::EmailAddress::from(self.email.clone())).with_cn(cn)
    }

    pub(super) fn organizes(&self, event: &ical::VEvent) -> bool {
        event
            .organizer
            .as_ref()
            .and_then(|organizer| email_of(&organizer.address))
            .is_some_and(|email| email.eq_ignore_ascii_case(&self.email))
    }
}

/// Addresses in their canonical forms; one Proton did not give is its own, in lower case.
struct Canonical(HashMap<String, String>);

impl Canonical {
    fn of(&self, email: &str) -> String {
        self.0.get(email).cloned().unwrap_or_else(|| email.to_lowercase())
    }
}

/// Proton's `Attendees`: each attendee's token and answer, a new one unanswered.
fn attendee_statuses(event: &ical::VEvent, statuses: &HashMap<String, u64>) -> Value {
    event
        .attendees
        .iter()
        .filter_map(|attendee| attendee.x_pm_token.as_ref().map(|token| token.as_str().to_owned()))
        .map(|token| {
            let status = statuses.get(&token).copied().unwrap_or(0);
            json!({ "Token": token, "Status": status, "Comment": null })
        })
        .collect()
}

/// The event's session key sealed to each Proton attendee's key, so Proton adds the event to their calendars
/// (`AddedProtonAttendees`, `getAddedAttendeesPublicKeysMap`).
fn proton_attendees<P: PGPProviderSync>(
    pgp: &P,
    session_key: &P::SessionKey,
    preferences: &Preferences<P>,
) -> Result<Vec<Value>, MailError> {
    let mut added = Vec::new();
    for (email, preference) in preferences {
        let (PackageCryptoType::ProtonMail, Some(key)) = (preference.pgp_scheme, &preference.selected_key) else {
            continue;
        };
        let packet = pgp.new_encryptor().with_encryption_key(key).encrypt_session_key(session_key).map_err(sdk)?;
        added.push(json!({ "Email": email.as_clear_text_str(), "AddressKeyPacket": BASE64_STANDARD.encode(packet) }));
    }
    Ok(added)
}

/// Whether what an invitation says changed (`getHasUpdatedInviteData`).
fn says_otherwise(previous: &ical::VEvent, event: &ical::VEvent) -> bool {
    previous.summary != event.summary
        || previous.location != event.location
        || previous.description != event.description
        || previous.dtstart != event.dtstart
        || previous.dtend != event.dtend
        || previous.rrule != event.rrule
}

/// The lines Proton's apps take an invitation in by: the event's shared ID and its session key, and its conference
/// as the event keeps it (`createInviteIcs` leaves Proton's conference properties in a request).
fn request_lines<K: mail_crypto_inbox::proton_crypto::crypto::SessionKey>(
    shared_id: &str,
    key: &K,
    conference: Option<&cera_calendar::conference::Conference>,
) -> Vec<String> {
    let mut lines = vec![shared_line(shared_id), format!("X-PM-SESSION-KEY:{}", BASE64_STANDARD.encode(key.export()))];
    if let Some(conference) = conference {
        lines.extend([conference.id_line(), conference.url_line()]);
    }
    lines
}

fn shared_line(shared_id: &str) -> String {
    format!("X-PM-SHARED-EVENT-ID:{shared_id}")
}

/// The web calendar's subject (`generateEmailSubject`).
pub(super) fn subject(kind: Kind, event: &ical::VEvent) -> Result<String, MailError> {
    let what = match kind {
        Kind::Invitation | Kind::Reply => "Invitation for an event",
        Kind::Update => "Update for an event",
        Kind::Cancellation => "Cancellation of an event",
    };
    let subject = match when(event)? {
        When::AllDay { first, last } if first == last => format!("{what} on {}", day(first)),
        When::AllDay { first, .. } => format!("{what} starting on {}", day(first)),
        When::Timed { start, .. } => format!("{what} starting on {}", moment(&start)),
    };
    Ok(if kind == Kind::Reply { format!("Re: {subject}") } else { subject })
}

/// The web calendar's plain-text body (`generateEmailBody`).
fn body(kind: Kind, event: &ical::VEvent, before: Option<&ical::VEvent>) -> Result<String, MailError> {
    let text = |text: Option<&ical::Text>| text.map(|text| text.as_str().trim().to_owned()).filter(|text| !text.is_empty());
    let title = |event: &ical::VEvent| text(event.summary.as_ref().map(|summary| &summary.value));
    let location = |event: &ical::VEvent| text(event.location.as_ref().map(|location| &location.value));
    let description = |event: &ical::VEvent| text(event.description.as_ref().map(|description| &description.value));
    let named = title(event).unwrap_or_else(|| "(no title)".to_owned());
    let time = time_text(&when(event)?);
    Ok(match (kind, before) {
        (Kind::Cancellation, _) => format!("{named} was canceled."),
        (Kind::Reply, _) => {
            let by = event.attendees.first().and_then(|attendee| email_of(&attendee.address)).unwrap_or_default();
            format!("{by} declined your invitation to {named}")
        }
        (Kind::Update, Some(before)) => {
            let mut changed = Vec::new();
            if title(before) != title(event) {
                changed.push(format!("TITLE:\n{named}"));
            }
            if before.dtstart != event.dtstart || before.dtend != event.dtend || before.rrule != event.rrule {
                changed.push(format!("TIME:\n{time}"));
            }
            if location(before) != location(event) {
                changed.push(format!("LOCATION:\n{}", location(event).unwrap_or_default()));
            }
            if description(before) != description(event) {
                changed.push(format!("DESCRIPTION:\n{}", description(event).unwrap_or_default()));
            }
            format!("This event was updated.\n\nHere's what changed:\n\n{}", changed.join("\n\n"))
        }
        _ => {
            let mut parts = vec![format!("You are invited to {named}."), format!("TIME:\n{time}")];
            parts.extend(location(event).map(|location| format!("LOCATION:\n{location}")));
            parts.extend(description(event).map(|description| format!("DESCRIPTION:\n{description}")));
            parts.join("\n\n")
        }
    })
}

fn time_text(when: &When) -> String {
    match when {
        When::AllDay { first, last } if first == last => day(*first),
        When::AllDay { first, last } => format!("{} - {}", day(*first), day(*last)),
        When::Timed { start, end } => format!("{} - {}", moment(start), moment(end)),
    }
}

/// `cccc PPP`: "Monday, January 4th, 2027".
fn day(date: Date) -> String {
    let n = date.day();
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{}, {} {n}{suffix}, {}", date.strftime("%A"), date.strftime("%B"), date.year())
}

/// `cccc PPPp (GMT±hh:mm)`: "Monday, January 4th, 2027 at 10:00 AM (GMT+01:00)", in the time's own zone.
fn moment(zoned: &Zoned) -> String {
    format!("{} at {} (GMT{})", day(zoned.date()), zoned.strftime("%-I:%M %p"), zoned.strftime("%:z"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_written_as_proton_reads_it() {
        for answer in [Answer::Yes, Answer::Maybe, Answer::No] {
            assert_eq!(answer_of(status_of(answer)), Some(answer));
        }
        assert_eq!(answer_of(0), None, "not answered");
    }

    #[test]
    fn a_token_is_the_web_calendars() {
        // hex(SHA-1("abc@proton.mejane@proton.me")).
        let expected = hex::encode(Sha1::digest(b"abc@proton.mejane@proton.me"));
        assert_eq!(token("abc@proton.me", "jane@proton.me"), expected);
        assert_eq!(token("abc@proton.me", "jane@proton.me").len(), 40);
    }

    #[test]
    fn a_long_line_is_folded() {
        let line = format!("X-PM-SHARED-EVENT-ID:{}", "a".repeat(100));
        let folded = folded(&line);
        assert!(folded.lines().all(|line| line.trim_end_matches('\r').len() <= 75));
        assert_eq!(folded.replace("\r\n ", ""), format!("{line}\r\n"));
    }

    #[test]
    fn a_subject_names_the_start_as_the_web_calendar_does() {
        let start: Zoned = "2027-01-04T10:00[Europe/Copenhagen]".parse().expect("a time");
        assert_eq!(moment(&start), "Monday, January 4th, 2027 at 10:00 AM (GMT+01:00)");
        assert_eq!(day(jiff::civil::date(2027, 1, 22)), "Friday, January 22nd, 2027");
        assert_eq!(day(jiff::civil::date(2027, 1, 11)), "Monday, January 11th, 2027");
    }
}
