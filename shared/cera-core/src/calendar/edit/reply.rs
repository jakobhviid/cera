//! An attendee's answer by mail to an event the person organizes (`METHOD:REPLY`), applied as the web mail app
//! applies it when the organizer opens the mail (`updateEventInvitation` in organizer mode): the attendee's answer
//! goes into the event at Proton, unless the mail is older than what the event holds, is for another version of the
//! event, or comes from a Proton account (Proton applied that one itself).

use jiff::Zoned;
use mail_calendar_api_v1::{CalendarAttendeeStatus, CalendarEvent, ProtonCalendar as _};
use mail_common::datatypes::LocalMessageId;
use mail_common::models::{Attachment, Message};
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_ical as ical;
use serde_json::Value;

use super::Keys;
use super::invite::email_of;
use crate::core::OpenAccount;
use crate::invitations::{Answer, Person};
use crate::mail::{MailError, sdk};

/// An attendee's answer by mail to an event the person organizes, and what came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub title: String,
    /// The attendee who answered.
    pub from: Person,
    /// Their answer; none when they took it back.
    pub answer: Option<Answer>,
    pub state: ReplyState,
}

/// What came of an answer by mail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyState {
    /// The answer is in the event now.
    Applied,
    /// The event holds this answer, or a later one, already.
    Known,
    /// The answer is to an older version of the event.
    Outdated,
    /// The answer is to a newer version of the event than the person's.
    Ahead,
    /// Between Proton accounts: Proton put the answer in the event itself.
    ByProton,
    /// The answer is to one occurrence of a series; as in the web app, it is not applied.
    ForOneOccurrence,
    /// The event is cancelled.
    Cancelled,
    /// No calendar of the person's holds the event.
    NotFound,
    /// The person does not organize the event.
    NotOrganizer,
    /// The answer is from someone the event does not invite.
    NotInvited,
}

/// What a reply's `invite.ics` says.
#[derive(Debug)]
struct Read {
    uid: String,
    title: String,
    from: Person,
    answer: Option<Answer>,
    by_proton: bool,
    one_occurrence: bool,
    sequence: u32,
    stamp: Option<Zoned>,
}

impl OpenAccount {
    /// Reads the message `id` as an attendee's answer to an event the person organizes, and puts the answer into the
    /// event, as the web mail app does when the organizer opens the mail. None when the message holds no answer.
    pub async fn apply_reply(&self, id: u64) -> Result<Option<Reply>, MailError> {
        self.editing(async move {
            let context = self.context();
            let (sender, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
            let Some(attachment) = body.metadata.attachments.iter().find(|found| found.mime_type.is_calendar()).and_then(|found| found.local_id)
            else {
                return Ok(None);
            };
            // Into memory: the file is kept encrypted (`third_party/patches/0017`).
            let ics = {
                let mut tether = context.user_stash().connection();
                Attachment::sync(context, attachment, &mut tether).await.map_err(sdk)?.content_data(context, &mut tether).await.map_err(sdk)?
            };
            let Some(read) = read_reply(&ics, sender.as_clear_text_str()) else {
                return Ok(None);
            };
            let state = self.applied(&read).await?;
            Ok(Some(Reply { title: read.title, from: read.from, answer: read.answer, state }))
        })
        .await
    }

    async fn applied(&self, read: &Read) -> Result<ReplyState, MailError> {
        if read.by_proton {
            return Ok(ReplyState::ByProton);
        }
        if read.one_occurrence {
            return Ok(ReplyState::ForOneOccurrence);
        }
        let query = [("UID", read.uid.as_str()), ("PageSize", "100"), ("Page", "0")];
        let request = crate::api::get("/calendar/v1/events", &query).map_err(sdk)?;
        let response = mail_muon::http::HttpReqExt::send_with(request, self.context().session()).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let Some(raw) = answer["Events"].as_array().and_then(|all| all.iter().find(|event| event["RecurrenceID"].is_null())).cloned()
        else {
            return Ok(ReplyState::NotFound);
        };
        let stored: CalendarEvent = serde_json::from_value(raw.clone()).map_err(sdk)?;
        let bootstrap = self.bootstrap(stored.calendar_id.as_str()).await?;
        let pgp = new_pgp_provider();
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let event = keys.decrypt(self, &pgp, &bootstrap, &stored).await?;
        if !self.organizer(&bootstrap).await?.organizes(&event) {
            return Ok(ReplyState::NotOrganizer);
        }
        if event.status == Some(ical::Status::Cancelled) {
            return Ok(ReplyState::Cancelled);
        }
        let Some(invited) = event
            .attendees
            .iter()
            .find(|attendee| email_of(&attendee.address).is_some_and(|email| email.eq_ignore_ascii_case(&read.from.email)))
        else {
            return Ok(ReplyState::NotInvited);
        };
        let token = invited.x_pm_token.as_ref().map(|token| token.as_str().to_owned()).unwrap_or_default();
        let Some(kept) = stored.attendees.iter().find(|attendee| attendee.token.to_string() == token) else {
            return Ok(ReplyState::NotInvited);
        };
        let sequence = event.sequence.as_ref().map_or(0, |sequence| sequence.value);
        if read.sequence < sequence {
            return Ok(ReplyState::Outdated);
        }
        if read.sequence > sequence {
            return Ok(ReplyState::Ahead);
        }
        let stamp = read.stamp.clone().unwrap_or_else(Zoned::now);
        let answered = raw["Attendees"]
            .as_array()
            .and_then(|all| all.iter().find(|attendee| attendee["Token"].as_str() == Some(token.as_str())))
            .and_then(|attendee| attendee["UpdateTime"].as_i64());
        if answered.is_some_and(|answered| stamp.timestamp().as_second() <= answered) {
            return Ok(ReplyState::Known);
        }
        let status = match read.answer {
            Some(Answer::Yes) => CalendarAttendeeStatus::Yes,
            Some(Answer::Maybe) => CalendarAttendeeStatus::Maybe,
            Some(Answer::No) => CalendarAttendeeStatus::No,
            None => CalendarAttendeeStatus::Unanswered,
        };
        self.context()
            .session()
            .update_calendar_event_attendee_status(&stored.calendar_id, &stored.id, &kept.id, status, &stamp)
            .await
            .map_err(sdk)?;
        Ok(ReplyState::Applied)
    }
}

/// A reply's `invite.ics` read: its event, and the attendee who answered (the one the mail is from, or else the
/// first). None for one that is not a reply, or whose answer is not one Proton keeps (delegated).
fn read_reply(ics: &[u8], sender: &str) -> Option<Read> {
    let calendar = ical::VCalendar::from_bytes(ics).ok()?.cal;
    if calendar.method != Some(ical::Method::Reply) {
        return None;
    }
    let event = calendar.events.into_iter().next()?;
    let uid = event.uid.as_ref()?.value.as_str().to_owned();
    let attendee = event
        .attendees
        .iter()
        .find(|attendee| email_of(&attendee.address).is_some_and(|email| email.eq_ignore_ascii_case(sender)))
        .or_else(|| event.attendees.first())?;
    let answer = match attendee.partstat.unwrap_or_default() {
        ical::PartStat::Accepted => Some(Answer::Yes),
        ical::PartStat::Tentative => Some(Answer::Maybe),
        ical::PartStat::Declined => Some(Answer::No),
        ical::PartStat::NeedsAction => None,
        ical::PartStat::Delegated => return None,
    };
    let email = email_of(&attendee.address)?;
    let name = attendee.cn.as_ref().map(|cn| cn.value.as_str().to_owned()).filter(|name| !name.trim().is_empty());
    // `getIsProtonReply`: the property Proton's apps add to an answer between Proton accounts.
    let unfolded = String::from_utf8_lossy(ics).replace("\r\n ", "").replace("\n ", "").to_ascii_uppercase();
    let by_proton = unfolded.lines().any(|line| line.trim_end() == "X-PM-PROTON-REPLY;VALUE=BOOLEAN:TRUE");
    Some(Read {
        uid,
        title: event.summary.as_ref().map(|summary| summary.value.as_str().to_owned()).unwrap_or_default(),
        from: Person { name, email },
        answer,
        by_proton,
        one_occurrence: event.recurrence_id.is_some(),
        sequence: event.sequence.as_ref().map_or(0, |sequence| sequence.value),
        stamp: event.dtstamp.as_ref().and_then(|stamp| Zoned::try_from(stamp.value.clone()).ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\n\
        UID:abc@example.com\r\nDTSTAMP:20270104T090000Z\r\nDTSTART:20270111T090000Z\r\nDTEND:20270111T100000Z\r\n\
        SEQUENCE:1\r\nSUMMARY:Planning\r\nORGANIZER:mailto:jane@example.com\r\n\
        ATTENDEE;CN=Someone;PARTSTAT=TENTATIVE:mailto:Someone@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn a_reply_is_read_with_its_answer_and_version() {
        let read = read_reply(REPLY.as_bytes(), "someone@example.com").expect("a reply");
        assert_eq!(read.uid, "abc@example.com");
        assert_eq!(read.title, "Planning");
        assert_eq!(read.from, Person { name: Some("Someone".to_owned()), email: "Someone@example.com".to_owned() });
        assert_eq!(read.answer, Some(Answer::Maybe));
        assert_eq!((read.sequence, read.by_proton, read.one_occurrence), (1, false, false));
        assert_eq!(read.stamp.map(|stamp| stamp.timestamp().as_second()), Some(1_799_053_200));

        let proton = REPLY.replace("END:VEVENT", "X-PM-PROTON-REPLY;VALUE=BOOLEAN:TRUE\r\nEND:VEVENT");
        assert!(read_reply(proton.as_bytes(), "someone@example.com").expect("a reply").by_proton);
        assert!(read_reply(REPLY.replace("METHOD:REPLY", "METHOD:REQUEST").as_bytes(), "x@example.com").is_none(), "not a reply");
        assert!(read_reply(REPLY.replace("TENTATIVE", "DELEGATED").as_bytes(), "x@example.com").is_none(), "not an answer kept");
    }
}
