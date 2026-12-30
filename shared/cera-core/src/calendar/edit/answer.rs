//! Answering an invitation from the calendar, where no message is open (the popover, an event's "›" list in Go To,
//! the Invitations row): the event in the person's calendar answered as the SDK's RSVP support answers one from its
//! message (`mail_calendar_common::RsvpEvent::answer`, Proton's own: the attendee's answer at Proton, the event's
//! reminders and single edits as the answer asks, its key packet upgraded, and the answer mailed to the organizer),
//! the event read from Cera's store standing in for the invitation's `invite.ics`. The mail goes as the web calendar
//! sends an answer given in the calendar (`useSendIcs`), a new message from the calendar's address, its subject
//! "Re: Invitation for an event …".
//!
//! Guarded here (ARCHITECTURE.md, "Using the SDK"): the SDK answers again whatever the answer was, mailing the
//! organizer each time, so an answer the event holds already asks nothing of Proton; one that cannot be answered
//! (cancelled, organized by the person, not invited, offline) says why before any request; and the event is read
//! again from Proton afterwards, so the window shows the answer at once and a second press finds it given.

use jiff::Zoned;
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent, CalendarEventRecurrenceId, CalendarEventUid, CalendarId};
use mail_calendar_common::{self as cal, RsvpAnswerError, RsvpFetchError};
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_ical as ical;

use super::invite::{Kind, subject};
use super::{Keys, store};
use crate::calendar::CalendarInfo;
use crate::core::OpenAccount;
use crate::invitations::Answer;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// What came of answering an invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    /// Proton has the answer, and the organizer was mailed it.
    Sent,
    /// The event held this answer already: nothing was asked of Proton, nothing mailed.
    Already,
}

/// Why an event in the person's calendar cannot be answered, in the words a toast says.
pub(crate) fn unanswerable(event: &ical::VEvent, invited: bool) -> Option<&'static str> {
    if event.status == Some(ical::Status::Cancelled) {
        return Some("The organiser cancelled this event");
    }
    if !invited {
        return Some("You were not invited to this event");
    }
    None
}

impl OpenAccount {
    /// Answers the invitation `event_id` in `calendar` (the person's own calendar the event is in, its address the
    /// one invited) as `answer`: see the module's notes. The event as Proton keeps it afterwards is kept in the store.
    pub async fn answer_event(&self, calendar: &CalendarInfo, event_id: &str, answer: Answer) -> Result<Answered, MailError> {
        self.answer_event_noted(calendar, event_id, answer, None).await
    }

    /// [`Self::answer_event`], with a note to every participant (DESIGN.md, "The event's card": Reply with a Note):
    /// sealed with the event's key and sent with the answer in the same request, and in the reply mailed to the
    /// organizer (`third_party/patches/0028`). An answer given already is sent again when a note goes with it.
    pub async fn answer_event_noted(&self, calendar: &CalendarInfo, event_id: &str, answer: Answer, note: Option<String>) -> Result<Answered, MailError> {
        let note = note.map(|note| note.trim().to_owned()).filter(|note| !note.is_empty());
        // On the heap: the answer's future is large in a debug build, and two held at once (a second answer taking
        // the first's place) overflowed a test thread's stack.
        Box::pin(self.editing(async move {
            let calendar_id = calendar.id.as_str();
            let event_id = &self.resolved(calendar_id, event_id).await?;
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let bootstrap = self.calendar_bootstrap(calendar_id).await?;
            let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
            let raw = self.stored_event(calendar_id, event_id).await?;
            let stored: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
            let vevent = keys.decrypt(self, &pgp, &bootstrap, &stored).await?;
            let (_, _, invited) = super::people(&vevent, &raw, Some(&calendar.email));
            if let Some(why) = unanswerable(&vevent, invited.is_some()) {
                return Err(MailError::Invitation(why));
            }
            if note.is_none() && invited.is_some_and(|invited| invited.answer == Some(answer)) {
                return Ok(Answered::Already);
            }
            if self.context().network_monitor_service().is_os_offline() {
                return Err(MailError::Proton(Problem::Offline));
            }
            // The answer shown at once, marked as on its way, while Proton is asked; put back if it is not taken.
            let ahead = answered_ahead(&raw, &vevent, &calendar.email, answer);
            let mut tether = self.context().user_stash().connection();
            let ids = [event_id.clone()];
            if let Some(shown) = &ahead {
                let lock = self.range_locks().of(calendar_id);
                let _keeping = lock.lock().await;
                store::keep_event(&mut tether, calendar_id, shown).await?;
            }
            store::mark_sending(&mut tether, calendar_id, &ids).await?;
            let sent = async {
                let mut event = self.rsvp_event(calendar, &bootstrap, &pgp, &vevent).await?;
                keep_own_reminders(&mut event, &stored);
                if !event.can_be_answered() {
                    return Err(MailError::Invitation(match event.progress {
                        cal::RsvpProgress::Cancelled => "The organiser cancelled this event",
                        _ => "Proton cannot answer this invitation now",
                    }));
                }
                let context = self.context();
                let rsvp_keys = AddressKeys(self);
                let cache = Bootstraps(calendar_id, bootstrap.clone());
                let mail = AnswerMail { account: self, bootstrap: &bootstrap, event: &vevent };
                let now = Zoned::now();
                event.answer_with_note(context.session(), &pgp, &rsvp_keys, &cache, mail, &now, answer.into(), note.as_deref()).await.map_err(|error| match error {
                    RsvpAnswerError::Keys(error) => sdk(error),
                    RsvpAnswerError::Mail(error) => error,
                    RsvpAnswerError::Rsvp(error) => sdk(error),
                })
            }
            .await;
            if let Err(error) = sent {
                if ahead.is_some() {
                    let lock = self.range_locks().of(calendar_id);
                    let _keeping = lock.lock().await;
                    store::keep_event(&mut tether, calendar_id, &raw).await?;
                }
                store::unmark_sending(&mut tether, calendar_id, &ids).await?;
                return Err(error);
            }
            let read = self.read_again(calendar_id, event_id).await;
            store::unmark_sending(&mut tether, calendar_id, &ids).await?;
            read?;
            // Answered as it is now: what the organiser's last update changed has been seen.
            store::forget_was(&mut tether, calendar_id, event_id).await?;
            Ok(Answered::Sent)
        }))
        .await
    }

    /// The invitation the event `vevent` (as kept in `calendar`) is, as the SDK reads one: fetched by its UID, as from
    /// its message, the event itself standing in for the `invite.ics`.
    async fn rsvp_event<P: PGPProviderSync>(
        &self,
        calendar: &CalendarInfo,
        bootstrap: &CalendarBootstrap,
        pgp: &P,
        vevent: &ical::VEvent,
    ) -> Result<cal::RsvpEvent, MailError> {
        let uid = vevent.uid.as_ref().map(|uid| uid.value.as_str().to_owned()).ok_or_else(|| MailError::Sdk("the event has no UID".to_owned()))?;
        let rid = vevent
            .recurrence_id
            .as_ref()
            .and_then(|rid| Zoned::try_from(rid.value.clone()).ok())
            .map(|rid| CalendarEventRecurrenceId::new(rid.timestamp().as_second()));
        let id = cal::RsvpEventId::Invite {
            uid: CalendarEventUid::new(uid),
            rid,
            method: ical::Method::Request,
            invite: Box::new(vevent.clone()),
        };
        let context = self.context();
        let rsvp_keys = AddressKeys(self);
        let week_start = context.user_settings().await.map_err(sdk)?.week_start.into();
        let cache = Bootstraps(&calendar.id, bootstrap.clone());
        let fetched = id
            .fetch(context.session(), pgp, &rsvp_keys, &cache, &NoNames, &Zoned::now(), &calendar.email, week_start)
            .await
            .map_err(|error| match error {
                RsvpFetchError::Keys(error) => sdk(error),
                RsvpFetchError::Rsvp(error) => sdk(error),
            })?;
        fetched.ok_or(MailError::Invitation("The event is no longer in your calendar"))
    }

    /// Reads the event `event_id` from Proton again into the store, after a change Proton made to it.
    pub(crate) async fn read_again(&self, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
        // Fetched and kept under the calendar's lock, so a change the person makes meanwhile is kept after it.
        let lock = self.range_locks().of(calendar_id);
        let _reading = lock.lock().await;
        let fresh = self.calendar_get(&format!("/calendar/v1/{calendar_id}/events/{event_id}")).await?;
        if let Some(event) = fresh.get("Event").filter(|event| event.is_object()) {
            let mut tether = self.context().user_stash().connection();
            store::keep_event(&mut tether, calendar_id, event).await?;
        }
        Ok(())
    }
}

/// An answer sends the person's reminders back with it (`third_party/patches/0029`), as the SDK read them from the
/// event it fetched by UID, and a first Accept or Maybe sets the calendar's where that event has none. The store's
/// copy, read from the event itself and shown on the card, has the ones the person set: they stand in where the
/// fetched event has none, as the web calendar answers with the reminders the event shows (found on the VM,
/// 2026-12-31: an Accept set the calendar's in place of the person's own).
fn keep_own_reminders(event: &mut cal::RsvpEvent, stored: &CalendarEvent) {
    let Some(own) = stored.notifications.as_ref().filter(|own| !own.is_empty()) else { return };
    if let Some(fetched) = event.raw.as_deref_mut()
        && fetched.notifications.as_ref().is_none_or(Vec::is_empty)
    {
        fetched.notifications = Some(own.clone());
    }
}

/// The stored event `raw` (which says `vevent`) with the person's answer as `answer`, as Proton will keep it once it
/// takes it, to show at once: their attendee, found by the calendar's address `email`, given the answer by their
/// token. None where the event holds no answer of theirs to change.
fn answered_ahead(raw: &serde_json::Value, vevent: &ical::VEvent, email: &str, answer: Answer) -> Option<serde_json::Value> {
    let mine = vevent.attendees.iter().find(|attendee| super::invite::email_of(&attendee.address).is_some_and(|address| super::same_address(&address, email)))?;
    let token = mine.x_pm_token.as_ref()?.as_str().to_owned();
    let mut shown = raw.clone();
    let attendees = shown.get_mut("Attendees")?.as_array_mut()?;
    let kept = attendees.iter_mut().find(|attendee| attendee["Token"].as_str() == Some(token.as_str()))?;
    kept["Status"] = serde_json::json!(super::invite::status_of(answer));
    Some(shown)
}

/// The calendar's bootstrap as Cera keeps it, for the SDK's answering: asked of Proton only for another calendar.
struct Bootstraps<'a>(&'a str, CalendarBootstrap);

impl cal::RsvpCache for Bootstraps<'_> {
    async fn get_calendar_bootstrap<E, Fn, Fut>(&self, id: &CalendarId, fetch: Fn) -> Result<CalendarBootstrap, E>
    where
        Fn: FnOnce() -> Fut + Send,
        Fut: Future<Output = Result<CalendarBootstrap, E>> + Send,
    {
        // The SDK asks for the event's own calendar, which is the one kept; another goes to Proton.
        if id.as_str() == self.0 { Ok(self.1.clone()) } else { fetch().await }
    }
}

/// The person's address keys, as the SDK's answering asks for them.
struct AddressKeys<'a>(&'a OpenAccount);

impl cal::RsvpKeys for AddressKeys<'_> {
    type Error = MailError;

    async fn get_address_keys<P: PGPProviderSync>(
        &self,
        pgp: &P,
        id: &mail_core_api::services::proton::AddressId,
    ) -> Result<mail_crypto_inbox::proton_crypto_account::keys::UnlockedAddressKeys<P>, MailError> {
        crate::calendar::address_keys(self.0, pgp, id).await
    }
}

/// No names from the contacts: the SDK reads them only for what it shows of an invitation, which the calendar shows
/// from the event itself.
struct NoNames;

impl cal::RsvpContacts for NoNames {
    async fn get_display_name(&self, _email: &str) -> Option<String> {
        None
    }
}

/// The answer mailed to the organizer from the calendar's address, as the web calendar sends one from the calendar.
struct AnswerMail<'a> {
    account: &'a OpenAccount,
    bootstrap: &'a CalendarBootstrap,
    event: &'a ical::VEvent,
}

impl cal::RsvpMail for AnswerMail<'_> {
    type Error = MailError;

    async fn send(self, to: &str, body: &str, ics: &str) -> Result<(), MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let context = self.account.context();
        let preferences = mail_common::ics_send_preferences(context, &pgp, &[to.to_owned()]).await.map_err(sdk)?;
        let subject = subject(Kind::Reply, self.event)?;
        let address = &self.bootstrap.member().address_id;
        mail_common::send_ics(context, &pgp, address, preferences, &subject, body, ics, "reply").await.map_err(sdk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_or_uninvited_event_is_not_answered() {
        let mut event = ical::VEvent::default();
        assert_eq!(unanswerable(&event, true), None);
        assert_eq!(unanswerable(&event, false), Some("You were not invited to this event"));
        event.status = Some(ical::Status::Cancelled);
        assert_eq!(unanswerable(&event, true), Some("The organiser cancelled this event"));
    }
}
