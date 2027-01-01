//! An invitation to an event, or a reminder of one, in a message, read and answered through the SDK's RSVP support
//! as Proton's apps do (ARCHITECTURE.md, "Calendar"): the invitation is found from the message's headers or its
//! `invite.ics`, its event looked up in the person's calendars, and an answer written into that event and mailed to
//! the organizer.

use jiff::Zoned;
use jiff::civil::Date;
use mail_calendar_api_v1::CalendarAttendeeStatus;
use mail_calendar_common::{self as cal, RsvpFetchApiError};
use mail_common::RsvpEvent;
use mail_common::datatypes::LocalMessageId;
use mail_common::models::Message;
use mail_ical::Role;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How many of the newest invitation mails Show Invitation in Mail looks at.
const INVITATIONS_LOOKED_AT: i64 = 30;

/// An invitation or a reminder found in a message, with what a window shows of it. Answer it with
/// [`OpenAccount::answer_invitation`].
#[derive(Clone, Debug)]
pub struct Invitation {
    pub title: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
    /// How the event repeats, in Proton's English words ("Every Monday"), when it does.
    pub repeats: Option<String>,
    pub when: When,
    pub organizer: Person,
    pub attendees: Vec<Attendee>,
    /// Which of [`Self::attendees`] the person is, when invited.
    pub you: Option<usize>,
    /// The person's calendar the event is in, when it is in one.
    pub calendar: Option<InvitationCalendar>,
    pub state: InvitationState,
    event: Option<RsvpEvent>,
    /// The message it was read from, when read through [`OpenAccount::in_message`]: an answer keeps it there too.
    message: Option<u64>,
}

/// What a message holds for the calendar, as the card above its body shows it: an invitation or a reminder, an
/// attendee's answer to an event the person organizes, or nothing.
#[derive(Clone, Debug)]
pub enum InMessage {
    Invitation(Box<Invitation>),
    Reply(crate::calendar::Reply),
    Nothing,
}

/// What each message was read as ([`InMessage`]), kept for the account's run, and a lock per message held while it is
/// read, so two reads at once ask Proton once.
#[derive(Default)]
pub(crate) struct Kept {
    by_message: std::sync::Mutex<std::collections::HashMap<u64, InMessage>>,
    locks: crate::files::FileLocks,
}

impl Kept {
    fn get(&self, message: u64) -> Option<InMessage> {
        self.by_message.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&message).cloned()
    }

    fn put(&self, message: u64, read: InMessage) {
        self.by_message.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(message, read);
    }

    /// Forgets the invitations to the event `event_id` in `calendar_id` (taken out of the calendar), so the next
    /// reading of their messages says where it stands now.
    pub(crate) fn forget_event(&self, calendar_id: &str, event_id: &str) {
        let wanted = Some((calendar_id.to_owned(), event_id.to_owned()));
        self.by_message
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|_, read| !matches!(read, InMessage::Invitation(invitation) if invitation.calendar_event() == wanted));
    }
}

/// When an invited event happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// All day, from the first day to the last, both included.
    Days { first: Date, last: Date },
    Timed { start: Zoned, end: Zoned },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: Option<String>,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attendee {
    pub person: Person,
    pub answer: Option<Answer>,
    /// Whether the organizer marked the attendee as required rather than optional.
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationCalendar {
    pub id: String,
    pub name: String,
    /// As a CSS colour, `#aabbcc`.
    pub colour: String,
}

/// An attendee's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Maybe,
    No,
}

/// Where an event stands against now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Coming,
    Happening,
    Over,
}

/// What a window can do with what it found: offer the answers, say why not, or just show a reminder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationState {
    Answerable { progress: Progress },
    Unanswerable(Unanswerable),
    /// The event was cancelled; `outdated` when a later message changed it again.
    Cancelled { outdated: bool },
    Reminder { progress: Progress },
    ReminderCancelled,
}

/// Why an invitation cannot be answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unanswerable {
    /// The person organizes it.
    Organizer,
    /// The person was not among those invited (the message was passed on to them).
    NotInvited,
    /// A later message changed the event.
    Outdated,
    /// The event is not in the person's calendars: Proton adds an invitation from another Proton address to the
    /// calendar by itself, when the person's setting lets it, and the SDK answers only an event that is there.
    NotInCalendar,
    /// The address it was sent to is disabled, or cannot send.
    AddressCannotSend,
    /// Proton could not be reached.
    Offline,
}

fn answer(status: CalendarAttendeeStatus) -> Option<Answer> {
    match status {
        CalendarAttendeeStatus::Unanswered => None,
        CalendarAttendeeStatus::Maybe => Some(Answer::Maybe),
        CalendarAttendeeStatus::No => Some(Answer::No),
        CalendarAttendeeStatus::Yes => Some(Answer::Yes),
    }
}

impl From<Answer> for cal::RsvpAnswer {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Yes => Self::Yes,
            Answer::Maybe => Self::Maybe,
            Answer::No => Self::No,
        }
    }
}

fn progress(progress: cal::RsvpProgress) -> Option<Progress> {
    match progress {
        cal::RsvpProgress::Pending => Some(Progress::Coming),
        cal::RsvpProgress::Ongoing => Some(Progress::Happening),
        cal::RsvpProgress::Ended => Some(Progress::Over),
        cal::RsvpProgress::Cancelled => None,
    }
}

/// The state as the SDK's own bindings work it out for Proton's apps; `can_send` is whether the address the
/// invitation came to can send the answer.
fn state(event: &cal::RsvpEvent, can_send: bool) -> InvitationState {
    use InvitationState as S;
    let going = progress(event.progress);
    if !can_send {
        return S::Unanswerable(Unanswerable::AddressCannotSend);
    }
    let not_attendee = match event.relation {
        cal::RsvpRelation::Organizer => Some(Unanswerable::Organizer),
        cal::RsvpRelation::PartyCrasher => Some(Unanswerable::NotInvited),
        cal::RsvpRelation::Attendee { .. } => None,
    };
    if let Some(why) = not_attendee {
        return match event.intent {
            cal::RsvpIntent::Invite => S::Unanswerable(why),
            cal::RsvpIntent::Reminder => going.map_or(S::ReminderCancelled, |progress| S::Reminder { progress }),
        };
    }
    match (event.intent, event.recency, going) {
        (cal::RsvpIntent::Invite, cal::RsvpRecency::Fresh, Some(progress)) => S::Answerable { progress },
        (cal::RsvpIntent::Invite, cal::RsvpRecency::Outdated, Some(_)) => S::Unanswerable(Unanswerable::Outdated),
        (cal::RsvpIntent::Invite, cal::RsvpRecency::Unknown(error), Some(_)) => S::Unanswerable(match error {
            RsvpFetchApiError::EventMissing => Unanswerable::NotInCalendar,
            RsvpFetchApiError::NetworkFailure => Unanswerable::Offline,
        }),
        (cal::RsvpIntent::Invite, recency, None) => S::Cancelled { outdated: recency == cal::RsvpRecency::Outdated },
        (cal::RsvpIntent::Reminder, _, Some(progress)) => S::Reminder { progress },
        (cal::RsvpIntent::Reminder, _, None) => S::ReminderCancelled,
    }
}

impl From<RsvpEvent> for Invitation {
    fn from(event: RsvpEvent) -> Self {
        let mut invitation = Self::seen(&event, event.is_address_correct());
        invitation.event = Some(event);
        invitation
    }
}

impl Invitation {
    fn seen(event: &cal::RsvpEvent, can_send: bool) -> Self {
        let when = match &event.occurrence {
            cal::RsvpOccurrence::Date { starts_at, ends_at } => When::Days { first: *starts_at, last: *ends_at },
            cal::RsvpOccurrence::DateTime { starts_at, ends_at } => {
                When::Timed { start: starts_at.clone(), end: ends_at.clone() }
            }
        };
        let you = match event.relation {
            cal::RsvpRelation::Attendee { attendee_idx } => Some(attendee_idx),
            _ => None,
        };
        Self {
            title: event.summary.clone(),
            location: event.location.clone(),
            description: event.description.clone(),
            repeats: event.recurrence.as_ref().map(ToString::to_string),
            when,
            organizer: Person { name: event.organizer.name.clone(), email: event.organizer.display_email.clone() },
            attendees: event
                .attendees
                .iter()
                .map(|attendee| Attendee {
                    person: Person { name: attendee.name.clone(), email: attendee.email.clone() },
                    answer: attendee.status.and_then(answer),
                    required: attendee.role == Role::ReqParticipant,
                })
                .collect(),
            you,
            calendar: event.calendar.as_ref().map(|calendar| InvitationCalendar {
                id: calendar.id.to_string(),
                name: calendar.name.clone(),
                colour: calendar.color.get().to_owned(),
            }),
            state: state(event, can_send),
            event: None,
            message: None,
        }
    }

    /// The person's own answer so far.
    pub fn your_answer(&self) -> Option<Answer> {
        self.you.and_then(|you| self.attendees.get(you)).and_then(|attendee| attendee.answer)
    }

    /// The event in the person's calendar, as its calendar's ID and its own, when it is in one: what Show in
    /// Calendar opens.
    pub fn calendar_event(&self) -> Option<(String, String)> {
        let raw = self.event.as_ref()?.raw.as_ref()?;
        Some((raw.calendar_id.to_string(), raw.id.to_string()))
    }
}

impl OpenAccount {
    /// What message `id` holds for the calendar ([`InMessage`]): its invitation ([`OpenAccount::invitation`]), else an
    /// attendee's answer put into the person's event ([`OpenAccount::apply_reply`]), else nothing. Read `afresh`
    /// when a conversation is opened (the event may have changed since, at Proton or in the Calendar window); else, as
    /// when a body is shown again (Load, Show Quoted Text, the light or dark switch, Not Spam), what this run read of
    /// it last, asking Proton nothing. An answer given from the card is kept with it.
    pub async fn in_message(&self, id: u64, afresh: bool) -> Result<InMessage, MailError> {
        let kept = self.messages_read_for_calendar();
        kept.locks
            .one_at_a_time(id, async {
                if !afresh && let Some(read) = kept.get(id) {
                    return Ok(read);
                }
                let read = match self.invitation(id).await? {
                    Some(mut invitation) => {
                        invitation.message = Some(id);
                        InMessage::Invitation(Box::new(invitation))
                    }
                    None => match self.apply_reply(id).await? {
                        Some(reply) => InMessage::Reply(reply),
                        None => InMessage::Nothing,
                    },
                };
                kept.put(id, read.clone());
                Ok(read)
            })
            .await
    }

    /// The invitation or reminder in message `id`, if it holds one. This reads the message's headers, or fetches its
    /// `invite.ics` and then the event from Proton, so a window asks for it once, when the message is opened, through
    /// [`OpenAccount::in_message`].
    pub async fn invitation(&self, id: u64) -> Result<Option<Invitation>, MailError> {
        let context = self.context();
        let (_, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        let Some(found) = body.identify_rsvp(context).await.map_err(sdk)? else {
            return Ok(None);
        };
        let mut tether = context.user_stash().connection();
        let event = found.fetch(context, &mut tether).await.map_err(sdk)?;
        Ok(event.map(Invitation::from))
    }

    /// What the person's own copy of the invitation's event says beyond the invitation (what the organiser's last
    /// update changed and not yet answered, the notes given with answers, `own_copy`), for its card in Mail: read
    /// from the store and the calendar's kept keys, **asking Proton nothing**; empty for an invitation not in a
    /// calendar the store has listed.
    pub async fn invitation_own_copy(&self, invitation: &Invitation) -> Result<crate::calendar::OwnCopy, MailError> {
        let Some((calendar_id, event_id)) = invitation.calendar_event() else { return Ok(Default::default()) };
        let Some(calendar) = self.listed_calendars().await?.and_then(|list| list.into_iter().find(|calendar| calendar.id == calendar_id)) else {
            return Ok(Default::default());
        };
        self.own_copy(&calendar, &event_id).await
    }

    /// [`Self::answer_invitation`] with a note to every participant (DESIGN.md, "The event's card": Reply with a Note),
    /// sent with the answer in the one request the answer is (`answer_event_noted`); the invitation is brought up to
    /// date with the answer. A note goes even with the answer the person gave already.
    pub async fn answer_invitation_noted(&self, invitation: &mut Invitation, answer: Answer, note: Option<String>) -> Result<(), MailError> {
        let Some(note) = note.map(|note| note.trim().to_owned()).filter(|note| !note.is_empty()) else {
            return self.answer_invitation(invitation, answer).await;
        };
        if let InvitationState::Cancelled { .. } = invitation.state {
            return Err(MailError::Invitation("The organiser cancelled this event"));
        }
        let Some((calendar_id, event_id)) = invitation.calendar_event() else {
            return Err(MailError::Invitation("The event is not in your calendar"));
        };
        let Some(calendar) = self.listed_calendars().await?.and_then(|list| list.into_iter().find(|calendar| calendar.id == calendar_id)) else {
            return Err(MailError::Invitation("The event's calendar is not known yet"));
        };
        self.answer_event_noted(&calendar, &event_id, answer, Some(note)).await?;
        if let Some(attendee) = invitation.you.and_then(|you| invitation.attendees.get_mut(you)) {
            attendee.answer = Some(answer);
        }
        if let Some(message) = invitation.message {
            self.messages_read_for_calendar().put(message, InMessage::Invitation(Box::new(invitation.clone())));
        }
        Ok(())
    }

    /// The message that brought the invitation to the event `event_id` in `calendar_id`: Show Invitation in Mail.
    /// Looked for in the mail on this computer, newest first, among the messages from `organizer` (when known) whose
    /// subject is one of Proton's for an invitation or an update, each read as an invitation until one is for the
    /// event's UID: a message's body and its `invite.ics` are fetched once, as opening it would fetch them. None when
    /// no such message is kept.
    pub async fn invitation_message(
        &self,
        calendar_id: &str,
        event_id: &str,
        organizer: Option<&str>,
    ) -> Result<Option<crate::mail::MessageRow>, MailError> {
        use mail_stash::orm::Model as _;
        use mail_stash::rusqlite::ToSql;
        let raw = self.stored_event(calendar_id, event_id).await?;
        let Some(uid) = raw["UID"].as_str().map(str::to_owned) else { return Ok(None) };
        let candidates = {
            let tether = self.context().user_stash().connection();
            let query = "WHERE messages.deleted = 0 AND messages.num_attachments > 0 AND \
                         (messages.subject LIKE 'Invitation for an event%' OR messages.subject LIKE 'Update for an event%') \
                         ORDER BY messages.time DESC LIMIT ?";
            let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(INVITATIONS_LOOKED_AT)];
            Message::find(query, params, &tether).await.map_err(sdk)?
        };
        let from = organizer.map(str::to_lowercase);
        for message in candidates {
            if from.as_ref().is_some_and(|from| message.sender.address.as_clear_text_str().to_lowercase() != *from) {
                continue;
            }
            let Some(id) = message.local_id else { continue };
            let context = self.context();
            let Ok((_, body)) = Message::message_body_with_sender(context, id).await else { continue };
            let Ok(Some(found)) = body.identify_rsvp(context).await else { continue };
            if let cal::RsvpEventId::Invite { uid: found_uid, .. } = &*found
                && found_uid.as_str() == uid
            {
                return Ok(Some(crate::mail::row(message)));
            }
        }
        Ok(None)
    }

    /// Answers an invitation: the person's answer goes into the event in their calendar and, as Proton's apps send
    /// it, by mail to the organizer. The invitation is brought up to date with the answer.
    ///
    /// An answer the person gave already asks nothing of Proton: the SDK would mail the organizer again (ARCHITECTURE.md,
    /// "Using the SDK"). The event is read again into the calendar's store, so the Calendar window shows the answer.
    pub async fn answer_invitation(&self, invitation: &mut Invitation, answer: Answer) -> Result<(), MailError> {
        if invitation.your_answer() == Some(answer) {
            return Ok(());
        }
        if let InvitationState::Cancelled { .. } = invitation.state {
            return Err(MailError::Invitation("The organiser cancelled this event"));
        }
        let context = self.context();
        let mut tether = context.user_stash().connection();
        let keys = context.user_stash().connection();
        let Some(mut event) = invitation.event.clone() else {
            return Err(MailError::Sdk("the invitation was not read from a message".to_owned()));
        };
        event.answer(context, &mut tether, &keys, answer.into()).await.map_err(sdk)?;
        let message = invitation.message;
        *invitation = Invitation::from(event);
        invitation.message = message;
        if let Some(message) = message {
            self.messages_read_for_calendar().put(message, InMessage::Invitation(Box::new(invitation.clone())));
        }
        if let Some((calendar_id, event_id)) = invitation.calendar_event() {
            // The store follows Proton within a poll anyway; a window open on the calendar sees it at once.
            if let Err(error) = self.read_again(&calendar_id, &event_id).await {
                tracing::warn!(%error, "the answered event could not be read again");
            }
            // Answered as it is now: what the organiser's last update changed has been seen.
            crate::calendar::forget_earlier_copy(self, &calendar_id, &event_id).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invited(relation: cal::RsvpRelation, recency: cal::RsvpRecency, progress: cal::RsvpProgress) -> cal::RsvpEvent {
        let attendee = |email: &str, status, role| cal::RsvpAttendee {
            id: None,
            token: None,
            name: None,
            email: email.to_owned(),
            status: Some(status),
            role,
        };
        cal::RsvpEvent {
            summary: Some("Planning".to_owned()),
            location: None,
            description: None,
            recurrence: None,
            occurrence: cal::RsvpOccurrence::Date {
                starts_at: jiff::civil::date(2027, 1, 4),
                ends_at: jiff::civil::date(2027, 1, 5),
            },
            organizer: cal::RsvpOrganizer {
                name: Some("John".to_owned()),
                reply_email: "john@example.org".to_owned(),
                display_email: "john@example.org".to_owned(),
            },
            attendees: vec![
                attendee("ann@example.org", CalendarAttendeeStatus::Yes, Role::OptParticipant),
                attendee("jane@example.org", CalendarAttendeeStatus::Unanswered, Role::ReqParticipant),
            ],
            relation,
            calendar: None,
            progress,
            recency,
            intent: cal::RsvpIntent::Invite,
            raw: None,
            children: Vec::new(),
        }
    }

    const YOU: cal::RsvpRelation = cal::RsvpRelation::Attendee { attendee_idx: 1 };

    #[test]
    fn an_invitation_says_what_can_be_done_with_it() {
        let fresh = Invitation::seen(&invited(YOU, cal::RsvpRecency::Fresh, cal::RsvpProgress::Pending), true);
        assert_eq!(fresh.state, InvitationState::Answerable { progress: Progress::Coming });
        assert_eq!(fresh.you, Some(1));
        assert_eq!(fresh.your_answer(), None);
        assert!(fresh.attendees[1].required && !fresh.attendees[0].required);
        assert_eq!(fresh.attendees[0].answer, Some(Answer::Yes));
        assert_eq!(fresh.when, When::Days { first: jiff::civil::date(2027, 1, 4), last: jiff::civil::date(2027, 1, 5) });

        let state = |relation, recency, progress, can_send| Invitation::seen(&invited(relation, recency, progress), can_send).state;
        use cal::{RsvpProgress as P, RsvpRecency as R, RsvpRelation as Rel};
        assert_eq!(state(YOU, R::Fresh, P::Pending, false), InvitationState::Unanswerable(Unanswerable::AddressCannotSend));
        assert_eq!(state(Rel::Organizer, R::Fresh, P::Pending, true), InvitationState::Unanswerable(Unanswerable::Organizer));
        assert_eq!(state(Rel::PartyCrasher, R::Fresh, P::Pending, true), InvitationState::Unanswerable(Unanswerable::NotInvited));
        assert_eq!(state(YOU, R::Outdated, P::Ongoing, true), InvitationState::Unanswerable(Unanswerable::Outdated));
        assert_eq!(
            state(YOU, R::Unknown(RsvpFetchApiError::EventMissing), P::Pending, true),
            InvitationState::Unanswerable(Unanswerable::NotInCalendar)
        );
        assert_eq!(
            state(YOU, R::Unknown(RsvpFetchApiError::NetworkFailure), P::Pending, true),
            InvitationState::Unanswerable(Unanswerable::Offline)
        );
        assert_eq!(state(YOU, R::Fresh, P::Cancelled, true), InvitationState::Cancelled { outdated: false });
        assert_eq!(state(YOU, R::Outdated, P::Cancelled, true), InvitationState::Cancelled { outdated: true });
        assert_eq!(state(YOU, R::Fresh, P::Ended, true), InvitationState::Answerable { progress: Progress::Over });
    }

    #[test]
    fn a_reminder_is_only_shown() {
        let reminder = |progress| {
            let mut event = invited(cal::RsvpRelation::Organizer, cal::RsvpRecency::Fresh, progress);
            event.intent = cal::RsvpIntent::Reminder;
            Invitation::seen(&event, true).state
        };
        assert_eq!(reminder(cal::RsvpProgress::Ongoing), InvitationState::Reminder { progress: Progress::Happening });
        assert_eq!(reminder(cal::RsvpProgress::Cancelled), InvitationState::ReminderCancelled);
    }
}
