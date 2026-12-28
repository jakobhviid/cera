//! Between mail and events, both ways (DESIGN.md, "Moving between the windows", 3, and "What an event made from a
//! message keeps"): an event made from a message, its people invited, with a plain line in its notes naming the
//! message, which Show Message finds the message by again; and Email Attendees…, a message to everyone an event
//! invites. Each reads the store only: what the message says, the account's addresses, the message a line names.
//! Making the event is the form's Save, which costs what any event made costs.

use jiff::tz::TimeZone;
use mail_common::datatypes::LocalMessageId;
use mail_common::models::Message;
use mail_stash::orm::Model as _;

use super::edit::{EventFields, Invitee, When};
use super::{Attendee, EventOccurrence};
use crate::core::OpenAccount;
use crate::invitations::Person;
use crate::mail::{MailError, MessagePerson, MessageRow, canonical, sdk};

/// The words before a subject that only say it was answered or passed on ("Re:", "Fwd:", the Danish "SV:" and
/// "VS:", the German "AW:" and "WG:", the French "TR:"), left out of an event's title however many there are.
const PREFIXES: [&str; 8] = ["re:", "fw:", "fwd:", "sv:", "vs:", "aw:", "wg:", "tr:"];

/// What the line names the message by, so Show Message can find it again: its own Message-ID, which every mail has
/// and Proton keeps as the message's external ID.
const MESSAGE_ID: &str = "Message-ID: <";

/// The words a line naming a message starts with.
const FROM_THE_MESSAGE: &str = "From the message";

/// What an event made from a message starts as, before the form shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageEvent {
    /// The subject, without "Re:" and its kin: the event's title.
    pub title: String,
    /// The subject as the message has it, for a time it may say ("Lunch Friday 12:30").
    pub subject: String,
    /// Those invited: the sender, then To and Cc, each once, the account's own addresses left out. Bcc is never
    /// read: inviting someone sent a blind copy would tell the others they had it.
    pub people: Vec<MessagePerson>,
    /// The plain line in the notes naming the message ([`message_line`]).
    pub line: String,
}

impl MessageEvent {
    /// The event's fields at `when`: the title, the line as its notes, its people invited.
    pub fn fields(&self, when: When) -> EventFields {
        EventFields {
            title: self.title.clone(),
            location: String::new(),
            description: self.line.clone(),
            when,
            repeat: None,
            reminders: None,
            attendees: self.people.iter().map(|person| Invitee::new(person.address.clone())).collect(),
            conference: None,
        }
    }
}

/// When an event made from a message starts, from `reading`, its subject read by the one-line field's parser: the
/// day and clock time the subject says ("Lunch Friday 12:30"), else none, and the window takes the next whole hour.
/// A day alone is not taken, nor a day's name inside other words ("Black Friday sale"): a subject is rarely written
/// as an event, and an all-day event guessed from it is a worse start than the next hour. Nor is a time already past
/// at `now` (an invitation's own subject names its start): an event made from a message is for what is to come. The
/// title stays the subject's words, none taken out.
pub fn time_in_subject(reading: &cera_calendar::quick::Reading, now: jiff::Timestamp) -> Option<When> {
    match &reading.when {
        cera_calendar::recurrence::When::Timed { start, .. } if reading.reads_when && start.timestamp() > now => Some(reading.when.clone().into()),
        _ => None,
    }
}

/// `subject` without "Re:", "Fwd:" and their kin at its start, however many, its case kept.
pub fn title_of_subject(subject: &str) -> String {
    let mut rest = subject.trim();
    loop {
        let lower = rest.to_lowercase();
        match PREFIXES.iter().find(|prefix| lower.starts_with(**prefix)) {
            Some(prefix) => rest = rest[prefix.len()..].trim_start(),
            None => return rest.to_owned(),
        }
    }
}

/// The plain line naming a message (DESIGN.md, "What an event made from a message keeps", maintainer, 2026-12-26):
/// "From the message “Lunch?” from Anna Berg, 28 December 2026 (Message-ID: <abc@example.com>)". Plain words, so
/// Proton's web calendar shows it as it is; the Message-ID is what Show Message finds the message by, left out where
/// the message has none.
pub fn message_line(subject: &str, sender: &str, time: i64, zone: &TimeZone, message_id: Option<&str>) -> String {
    let subject = subject.trim();
    let subject = if subject.is_empty() { "(No Subject)" } else { subject };
    let day = jiff::Timestamp::from_second(time).map(|at| at.to_zoned(zone.clone()).strftime("%-d %B %Y").to_string()).unwrap_or_default();
    let mut line = format!("{FROM_THE_MESSAGE} “{subject}”");
    if !sender.trim().is_empty() {
        line.push_str(&format!(" from {}", sender.trim()));
    }
    if !day.is_empty() {
        line.push_str(&format!(", {day}"));
    }
    if let Some(id) = message_id.map(|id| id.trim().trim_start_matches('<').trim_end_matches('>')).filter(|id| !id.is_empty()) {
        line.push_str(&format!(" ({MESSAGE_ID}{id}>)"));
    }
    line
}

/// The Message-ID a line in `notes` names ([`message_line`]), without its angle brackets; none where no line does.
/// The line is found wherever it is in the notes, as the person may have written above or below it.
pub fn named_message(notes: &str) -> Option<String> {
    notes.lines().filter(|line| line.trim_start().starts_with(FROM_THE_MESSAGE)).find_map(|line| {
        let at = line.find(MESSAGE_ID)? + MESSAGE_ID.len();
        let end = line[at..].find('>')?;
        let id = line[at..at + end].trim();
        (!id.is_empty()).then(|| id.to_owned())
    })
}

/// Everyone Email Attendees… writes to: the organiser, then each attendee, each once (as Proton compares addresses),
/// the account's own addresses (`own`, canonical) left out, so the person never writes to themselves.
pub fn attendee_addresses(organizer: Option<&Person>, attendees: &[Attendee], own: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for email in organizer.map(|person| &person.email).into_iter().chain(attendees.iter().map(|attendee| &attendee.person.email)) {
        let email = email.trim();
        let compared = canonical(email);
        if email.is_empty() || own.contains(&compared) || found.iter().any(|kept| canonical(kept) == compared) {
            continue;
        }
        found.push(email.to_owned());
    }
    found
}

/// Whether Email Attendees… has anyone to write to on `occurrence`, the account's own addresses (`own`) aside.
pub fn has_attendees_to_email(occurrence: &EventOccurrence, own: &[String]) -> bool {
    !attendee_addresses(occurrence.organizer.as_ref(), &occurrence.attendees, own).is_empty()
}

/// Each person of `lists` once, as Proton compares addresses, the account's own (`own`, canonical) left out.
fn invited<'a>(lists: impl IntoIterator<Item = (&'a str, &'a str)>, own: &[String]) -> Vec<MessagePerson> {
    let mut found: Vec<MessagePerson> = Vec::new();
    for (name, address) in lists {
        let address = address.trim();
        let compared = canonical(address);
        if address.is_empty() || own.contains(&compared) || found.iter().any(|kept| canonical(&kept.address) == compared) {
            continue;
        }
        let name = name.trim();
        found.push(MessagePerson { name: if name.eq_ignore_ascii_case(address) { String::new() } else { name.to_owned() }, address: address.to_owned() });
    }
    found
}

impl OpenAccount {
    /// What an event made from the message `id` starts as: its title, its people and the line naming it, the day in
    /// the line written in `zone`. From the store: no request.
    pub async fn event_from_message(&self, id: u64, zone: &TimeZone) -> Result<MessageEvent, MailError> {
        let own = self.own_addresses().await?;
        let tether = self.context().user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether).await.map_err(sdk)?.ok_or(MailError::Gone)?;
        let sender = (message.sender.name.as_clear_text_str(), message.sender.address.as_clear_text_str());
        let people = invited(
            std::iter::once(sender).chain(
                [&message.to_list, &message.cc_list]
                    .into_iter()
                    .flat_map(|list| &list.value)
                    .map(|recipient| (recipient.name.as_clear_text_str(), recipient.address.as_clear_text_str())),
            ),
            &own,
        );
        let named = if sender.0.trim().is_empty() { sender.1 } else { sender.0 };
        let external = message.external_id.as_ref().map(|id| id.as_str().to_owned());
        Ok(MessageEvent {
            title: title_of_subject(&message.subject),
            subject: message.subject.clone(),
            people,
            line: message_line(&message.subject, named, message.time.as_u64() as i64, zone, external.as_deref()),
        })
    }

    /// The message the line in `notes` names (Show Message), the newest kept with its Message-ID, as a row a window
    /// opens; none where the notes name none or this computer keeps no such message. From the store: no request.
    pub async fn message_named_in(&self, notes: &str) -> Result<Option<MessageRow>, MailError> {
        use mail_stash::rusqlite::ToSql;
        let Some(id) = named_message(notes) else { return Ok(None) };
        let tether = self.context().user_stash().connection();
        let query = "WHERE messages.deleted = 0 AND (messages.external_id = ? OR messages.external_id = ?) ORDER BY messages.time DESC LIMIT 1";
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(id.clone()), Box::new(format!("<{id}>"))];
        let found = Message::find(query, params, &tether).await.map_err(sdk)?;
        Ok(found.into_iter().next().map(crate::mail::row))
    }

    /// Whom Email Attendees… writes to on `occurrence`: the organiser and the attendees, each once, never the
    /// account's own addresses. From the store: no request.
    pub async fn attendees_to_email(&self, occurrence: &EventOccurrence) -> Result<Vec<String>, MailError> {
        let own = self.own_addresses().await?;
        Ok(attendee_addresses(occurrence.organizer.as_ref(), &occurrence.attendees, &own))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_leaves_out_what_only_says_the_message_was_answered() {
        assert_eq!(title_of_subject("Re: Fwd: SV: Lunch on Friday?"), "Lunch on Friday?");
        assert_eq!(title_of_subject("  RE:re:Budget 2027 "), "Budget 2027");
        assert_eq!(title_of_subject("Review the plan"), "Review the plan", "a word that only starts like one stays");
        assert_eq!(title_of_subject("Re:"), "");
    }

    #[test]
    fn only_a_clock_time_to_come_is_taken_from_a_subject() {
        use cera_calendar::quick::{Directory, Settings, read};
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let now = jiff::civil::date(2026, 12, 30).at(10, 0, 0, 0).to_zoned(zone).expect("a time");
        let directory = Directory::default();
        let settings = Settings { now: &now, week_start: jiff::civil::Weekday::Monday, twelve_hour: false, day_first: true, chosen: None, directory: &directory };
        let taken = |subject: &str| time_in_subject(&read(subject, &settings), now.timestamp());
        let Some(When::Timed { start, .. }) = taken("Lunch Friday 12:30?") else { panic!("a day and a time") };
        assert_eq!((start.day(), start.hour(), start.minute()), (1, 12, 30));
        for subject in ["Re: Lunch on Friday", "Black Friday sale: 50% off", "Invoice 2026", "Weekly sync"] {
            assert_eq!(taken(subject), None, "{subject}: no clock time, the next hour instead");
        }
        assert_eq!(taken("Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM (GMT+01:00)"), None, "already past");
    }

    #[test]
    fn the_line_names_the_message_and_is_read_back() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let time = jiff::civil::date(2026, 12, 28).at(9, 30, 0, 0).to_zoned(zone.clone()).expect("a time").timestamp().as_second();
        let line = message_line("Lunch?", "Anna Berg", time, &zone, Some("<abc.123@mail.example.com>"));
        assert_eq!(line, "From the message “Lunch?” from Anna Berg, 28 December 2026 (Message-ID: <abc.123@mail.example.com>)");
        assert_eq!(named_message(&line).as_deref(), Some("abc.123@mail.example.com"));
        let written = format!("Bring the slides.\n\n{line}\nAnd coffee.");
        assert_eq!(named_message(&written).as_deref(), Some("abc.123@mail.example.com"), "found among the person's own lines");
        assert_eq!(message_line("", "", time, &zone, None), "From the message “(No Subject)”, 28 December 2026");
        assert_eq!(named_message("From the message “Lunch?” from Anna Berg"), None, "a line with no Message-ID names nothing to find");
        assert_eq!(named_message("Message-ID: <abc@x>"), None, "only Cera's line, never an ID the person wrote");
    }

    #[test]
    fn its_people_are_the_sender_to_and_cc_each_once_never_the_account() {
        let own = vec![canonical("me@proton.me")];
        let people = invited(
            [("Anna Berg", "anna@example.com"), ("", "Me@proton.me"), ("Bo", "bo@example.com"), ("anna", "ANNA@example.com"), ("cy@example.com", "cy@example.com")],
            &own,
        );
        let shown: Vec<(&str, &str)> = people.iter().map(|person| (person.name.as_str(), person.address.as_str())).collect();
        assert_eq!(shown, [("Anna Berg", "anna@example.com"), ("Bo", "bo@example.com"), ("", "cy@example.com")]);
    }

    #[test]
    fn email_attendees_writes_to_the_organiser_and_attendees_never_oneself() {
        let person = |email: &str| Person { name: None, email: email.to_owned() };
        let attendee = |email: &str| Attendee { person: person(email), answer: None };
        let own = vec![canonical("me@proton.me")];
        let to = attendee_addresses(Some(&person("boss@example.com")), &[attendee("me@proton.me"), attendee("anna@example.com"), attendee("Boss@example.com")], &own);
        assert_eq!(to, ["boss@example.com", "anna@example.com"]);
        assert!(attendee_addresses(Some(&person("me@proton.me")), &[], &own).is_empty(), "an event with only oneself has no one to write to");
    }
}
