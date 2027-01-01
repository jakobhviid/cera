//! Naming the event of an invitation's mail (the events flow review, R12; DESIGN.md, "Notifications" and "The message
//! list"): Proton's mail for an invitation says only "Invitation for an event starting on Thursday, December 31st, 2026
//! at 2:00 PM (GMT+01:00)", so a notification or a list row built from the subject names no event. The event itself is
//! in the person's calendar by then (Proton puts an invitation from another Proton address there), so its title is
//! found there: by the time the subject gives, and by who sent the mail.
//!
//! **Nothing here asks Proton.** The subject and the sender are on the message already, and the event is read from the
//! store as [`OpenAccount::held_events`] reads it (a calendar nothing was fetched of says none). A mail whose event the
//! store does not hold (not yet brought in by the calendar's own steps, not a Proton invitation, a subject in another
//! language) is left unnamed, and keeps the words it had. A match that is not one event for sure is not made: two
//! events at that time from that sender name neither.
//!
//! The words are here and not in a window, so the Mac says the same: [`InviteName::row_subject`] for a list row,
//! [`InviteName::notice_title`] and [`InviteName::when`] for a notification.

use std::collections::BTreeMap;

use jiff::civil::{Date, DateTime};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp, Zoned};

use crate::calendar::{CalendarKind, EventOccurrence};
use crate::card_names::CardNames;
use crate::core::OpenAccount;
use crate::invitations::{Answer, Person};
use crate::mail::{MailError, canonical};

/// What a calendar mail of Proton's is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// "Invitation for an event ...": the person is invited.
    Invitation,
    /// "Update for an event ...": the organiser changed it.
    Update,
    /// "Cancellation of an event ...".
    Cancellation,
    /// "Re: Invitation for an event ...": an invitee's answer, to an event the person organises.
    Answer,
}

/// When an invitation's subject says the event starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    At(Timestamp),
    /// An all-day event's first day.
    Day(Date),
}

/// What Proton's subject for a calendar mail says: its kind and when the event starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subject {
    pub kind: Kind,
    pub moment: Moment,
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Proton's English subject of a calendar mail, read (`calendar::edit::invite::subject` writes it, as the web
/// calendar's `generateEmailSubject` does); none for any other subject, or the same words in another language.
pub fn read_subject(subject: &str) -> Option<Subject> {
    let mut rest = subject.trim();
    let mut answered = false;
    while let Some(after) = strip_prefix_ignoring_case(rest, "re:") {
        rest = after.trim_start();
        answered = true;
    }
    let (kind, after) = [
        ("Invitation for an event", Kind::Invitation),
        ("Update for an event", Kind::Update),
        ("Cancellation of an event", Kind::Cancellation),
    ]
    .into_iter()
    .find_map(|(words, kind)| rest.strip_prefix(words).map(|after| (kind, after)))?;
    // An answer to an update or a cancellation is not Proton's.
    let kind = match (answered, kind) {
        (true, Kind::Invitation) => Kind::Answer,
        (true, _) => return None,
        (false, kind) => kind,
    };
    let after = after.strip_prefix(" starting on ").or_else(|| after.strip_prefix(" on "))?;
    let (day, at) = match after.split_once(" at ") {
        Some((day, at)) => (day, Some(at)),
        None => (after, None),
    };
    let date = read_day(day)?;
    let moment = match at {
        None => Moment::Day(date),
        Some(at) => Moment::At(read_clock(date, at)?),
    };
    Some(Subject { kind, moment })
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// "Monday, January 4th, 2027".
fn read_day(day: &str) -> Option<Date> {
    let mut parts = day.trim().split(", ");
    let (_weekday, month_and_day, year) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (month, ordinal) = month_and_day.split_once(' ')?;
    let month = MONTHS.iter().position(|name| name.eq_ignore_ascii_case(month))? + 1;
    let digits: String = ordinal.chars().take_while(char::is_ascii_digit).collect();
    // "4th": the digits, then st, nd, rd or th and nothing else.
    if digits.is_empty() || !matches!(&ordinal[digits.len()..], "st" | "nd" | "rd" | "th") {
        return None;
    }
    Date::new(year.trim().parse().ok()?, i8::try_from(month).ok()?, digits.parse().ok()?).ok()
}

/// "10:00 AM (GMT+01:00)" on `date`.
fn read_clock(date: Date, at: &str) -> Option<Timestamp> {
    let (clock, zone) = at.trim().split_once(" (GMT")?;
    let offset = zone.strip_suffix(')')?;
    let (clock, half) = clock.trim().rsplit_once(' ')?;
    let (hour, minute) = clock.split_once(':')?;
    let (hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match half {
        "AM" if hour == 12 => 0,
        "AM" => hour,
        "PM" if hour == 12 => 12,
        "PM" => hour + 12,
        _ => return None,
    };
    let sign = match offset.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let (offset_hour, offset_minute) = offset[1..].split_once(':')?;
    let seconds = sign * (offset_hour.parse::<i32>().ok()? * 3600 + offset_minute.parse::<i32>().ok()? * 60);
    let zone = TimeZone::fixed(Offset::from_seconds(seconds).ok()?);
    let time = DateTime::new(date.year(), date.month(), date.day(), hour, minute, 0, 0).ok()?;
    time.to_zoned(zone).ok().map(|zoned| zoned.timestamp())
}

/// An invitation mail's event, named from the person's calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteName {
    pub kind: Kind,
    pub title: String,
    /// Who the mail is about: the organiser, or for an answer the one who answered.
    pub who: Option<Person>,
    pub start: Zoned,
    pub all_day: bool,
    pub calendar_id: String,
    pub event_id: String,
    /// For an answer: what the one who answered said, as the person's own copy of the event holds it now (the mail's
    /// subject is Proton's and does not say); none while the store holds no answer of theirs yet, and then the words
    /// say only that they answered.
    pub answer: Option<Answer>,
}

/// The title as a notification or a row says it: never empty.
fn title_of(title: &str) -> &str {
    let title = title.trim();
    if title.is_empty() { "an event" } else { title }
}

impl InviteName {
    /// "Thu 14:00", "Today 09:30", "Tomorrow", "Mon 4 Jan, 10:00" in the person's clock: the weekday inside the next
    /// six days, a date past them or before yesterday (the year too when it is not this one), `clock` the clock's own
    /// words for a time.
    pub fn when(&self, now: &Zoned, clock: &dyn Fn(&Zoned) -> String) -> String {
        let zone = now.time_zone().clone();
        let start = self.start.with_time_zone(zone);
        let days = (start.date() - now.date()).get_days();
        let (word, dated) = match days {
            -1 => ("Yesterday".to_owned(), false),
            0 => ("Today".to_owned(), false),
            1 => ("Tomorrow".to_owned(), false),
            2..=6 => (start.strftime("%a").to_string(), false),
            _ if start.year() == now.year() => (start.strftime("%a %-d %b").to_string(), true),
            _ => (start.strftime("%a %-d %b %Y").to_string(), true),
        };
        match (self.all_day, dated) {
            (true, _) => word,
            (false, true) => format!("{word}, {}", clock(&start)),
            (false, false) => format!("{word} {}", clock(&start)),
        }
    }

    /// A list row's subject in place of Proton's: "Invitation · Thu 14:00 · Design sync". The time comes before the
    /// title, which may be long, so a narrow list cuts the title's end and never the time.
    pub fn row_subject(&self, now: &Zoned, clock: &dyn Fn(&Zoned) -> String) -> String {
        let label = match self.kind {
            Kind::Invitation => "Invitation",
            Kind::Update => "Updated",
            Kind::Cancellation => "Cancelled",
            Kind::Answer => match self.answer {
                Some(Answer::Yes) => "Accepted",
                Some(Answer::Maybe) => "Maybe",
                Some(Answer::No) => "Declined",
                None => "Answer",
            },
        };
        format!("{label} · {} · {}", self.when(now, clock), title_of(&self.title))
    }

    /// A notification's title: "Jane Doe invited you to “Design sync”", the person by their card's name where their
    /// address is on one of `names`' cards (the account `user_id`'s first), else the name the mail gives, else the
    /// address. Its body is [`InviteName::when`].
    pub fn notice_title(&self, names: &CardNames, user_id: &str) -> String {
        let title = title_of(&self.title);
        let who = self.who.as_ref().map(|person| {
            let name = names.name(Some(user_id), person.name.as_deref().unwrap_or_default(), &person.email);
            if name.is_empty() { person.email.trim().to_owned() } else { name }
        });
        let who = who.filter(|name| !name.is_empty());
        match (self.kind, who) {
            (Kind::Invitation, Some(who)) => format!("{who} invited you to “{title}”"),
            (Kind::Invitation, None) => format!("You are invited to “{title}”"),
            (Kind::Update, Some(who)) => format!("{who} changed “{title}”"),
            (Kind::Update, None) => format!("“{title}” was changed"),
            (Kind::Cancellation, Some(who)) => format!("{who} cancelled “{title}”"),
            (Kind::Cancellation, None) => format!("“{title}” was cancelled"),
            (Kind::Answer, Some(who)) => match self.answer {
                Some(Answer::Yes) => format!("{who} accepted “{title}”"),
                Some(Answer::Maybe) => format!("{who} answered Maybe to “{title}”"),
                Some(Answer::No) => format!("{who} declined “{title}”"),
                None => format!("{who} answered “{title}”"),
            },
            (Kind::Answer, None) => format!("An answer to “{title}”"),
        }
    }
}

/// One mail to name: the SDK's local ID, its subject and the addresses that sent it (a conversation's rows have
/// several: each of the messages' senders, one of which wrote the invitation).
#[derive(Clone, Copy, Debug)]
pub struct Mail<'a> {
    pub id: u64,
    pub subject: &'a str,
    pub from: &'a [String],
}

/// The event among `events` that `subject`, sent by `from`, is about: the organiser's for an invitation, an update and a
/// cancellation, one the sender is invited to for an answer; none when there is none, or two.
pub fn find<'a>(subject: &Subject, from: &[impl AsRef<str>], events: &'a [EventOccurrence]) -> Option<&'a EventOccurrence> {
    use cera_calendar::recurrence::When;
    let starts = |event: &EventOccurrence| match (&event.occurrence.when, subject.moment) {
        (When::Timed { start, .. }, Moment::At(at)) => start.timestamp() == at,
        (When::AllDay { first, .. }, Moment::Day(day)) => *first == day,
        _ => false,
    };
    let from: Vec<String> = from.iter().map(|address| canonical(address.as_ref())).collect();
    let by_sender = |event: &EventOccurrence| match subject.kind {
        // The mail is the organiser's.
        Kind::Invitation | Kind::Update | Kind::Cancellation => {
            event.organizer.as_ref().is_some_and(|organizer| from.contains(&canonical(&organizer.email)))
        }
        // The mail is an invitee's.
        Kind::Answer => event.attendees.iter().any(|attendee| from.contains(&canonical(&attendee.person.email))),
    };
    let mut found = events.iter().filter(|event| starts(event) && by_sender(event));
    let first = found.next()?;
    // One event, though a repeating one shows each of its occurrences at their own time: another at this time is another.
    found.next().is_none().then_some(first)
}

fn named(subject: &Subject, event: &EventOccurrence, from: &[impl AsRef<str>], zone: &TimeZone) -> Option<InviteName> {
    use cera_calendar::recurrence::When;
    let (start, all_day) = match &event.occurrence.when {
        When::Timed { start, .. } => (start.with_time_zone(zone.clone()), false),
        When::AllDay { first, .. } => (first.to_zoned(zone.clone()).ok()?, true),
    };
    let (who, answer) = match subject.kind {
        Kind::Answer => {
            let attendee = event.attendees.iter().find(|attendee| from.iter().any(|address| canonical(address.as_ref()) == canonical(&attendee.person.email)));
            (attendee.map(|attendee| attendee.person.clone()), attendee.and_then(|attendee| attendee.answer))
        }
        _ => (event.organizer.clone(), None),
    };
    Some(InviteName { kind: subject.kind, title: event.summary.clone(), who, start, all_day, calendar_id: event.calendar_id.clone(), event_id: event.event_id.clone(), answer })
}

/// How far either side of the time its subject gives an event is looked for: a zone's offset the subject got wrong
/// for a moment, and an all-day event's own day.
const AROUND: SignedDuration = SignedDuration::from_hours(14);

impl OpenAccount {
    /// The events of `mails` that Proton's subject names, from the store alone: **no request to Proton**. Mail whose
    /// subject is not Proton's for a calendar mail, or whose event the store does not hold or cannot tell from another,
    /// is left out; so is everything while no calendar was listed yet.
    pub async fn invite_names(&self, mails: &[Mail<'_>], zone: &TimeZone) -> Result<BTreeMap<u64, InviteName>, MailError> {
        let read: Vec<(Mail, Subject)> = mails.iter().filter_map(|mail| read_subject(mail.subject).map(|subject| (*mail, subject))).collect();
        let Some(from) = read.iter().map(|(_, subject)| at_of(subject, zone)).min() else { return Ok(BTreeMap::new()) };
        let Some(to) = read.iter().map(|(_, subject)| at_of(subject, zone)).max() else { return Ok(BTreeMap::new()) };
        let (Ok(from), Ok(to)) = (from.checked_sub(AROUND), to.checked_add(AROUND)) else { return Ok(BTreeMap::new()) };
        let (calendars, events) = self.held_events(&from.to_zoned(zone.clone()), &to.to_zoned(zone.clone())).await?;
        let own: Vec<&str> = calendars.iter().filter(|calendar| calendar.kind == CalendarKind::Mine).map(|calendar| calendar.id.as_str()).collect();
        let events: Vec<EventOccurrence> = events.into_iter().filter(|event| own.contains(&event.calendar_id.as_str())).collect();
        Ok(read
            .into_iter()
            .filter_map(|(mail, subject)| {
                let event = find(&subject, mail.from, &events)?;
                Some((mail.id, named(&subject, event, mail.from, zone)?))
            })
            .collect())
    }
}

fn at_of(subject: &Subject, zone: &TimeZone) -> Timestamp {
    match subject.moment {
        Moment::At(at) => at,
        Moment::Day(day) => day.to_zoned(zone.clone()).map_or(Timestamp::UNIX_EPOCH, |start| start.timestamp()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::{Attendee, Invited};
    use crate::invitations::Answer;
    use cera_calendar::recurrence::{Occurrence, When};

    fn zoned(text: &str) -> Zoned {
        text.parse().expect("a time")
    }

    fn clock(time: &Zoned) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn at(text: &str) -> Timestamp {
        text.parse::<Timestamp>().expect("a time")
    }

    #[test]
    fn proton_subjects_are_read() {
        let timed = read_subject("Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM (GMT+01:00)").expect("read");
        assert_eq!(timed, Subject { kind: Kind::Invitation, moment: Moment::At(at("2026-12-28T09:00:00Z")) });
        let update = read_subject("Update for an event starting on Thursday, December 31st, 2026 at 2:30 PM (GMT-05:00)").expect("read");
        assert_eq!(update, Subject { kind: Kind::Update, moment: Moment::At(at("2026-12-31T19:30:00Z")) });
        let cancelled = read_subject("Cancellation of an event starting on Friday, January 1st, 2027 at 12:00 AM (GMT+00:00)").expect("read");
        assert_eq!(cancelled, Subject { kind: Kind::Cancellation, moment: Moment::At(at("2027-01-01T00:00:00Z")) });
        let noon = read_subject("Invitation for an event starting on Monday, January 4th, 2027 at 12:15 PM (GMT+00:00)").expect("read");
        assert_eq!(noon.moment, Moment::At(at("2027-01-04T12:15:00Z")));
        let day = read_subject("Invitation for an event on Tuesday, January 12th, 2027").expect("read");
        assert_eq!(day, Subject { kind: Kind::Invitation, moment: Moment::Day(Date::new(2027, 1, 12).expect("a date")) });
        let days = read_subject("Invitation for an event starting on Monday, January 11th, 2027").expect("read");
        assert_eq!(days.moment, Moment::Day(Date::new(2027, 1, 11).expect("a date")));
        let answer = read_subject("Re: Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM (GMT+01:00)").expect("read");
        assert_eq!(answer.kind, Kind::Answer);
        assert_eq!(read_subject("RE: Invitation for an event on Tuesday, January 12th, 2027").expect("read").kind, Kind::Answer);
    }

    #[test]
    fn what_is_not_proton_s_subject_is_not_read() {
        for subject in [
            "",
            "Lunch Friday 12:30",
            "Invitation to my party on Monday, December 28th, 2026",
            "Invitation for an event starting on Monday, December 28th, 2026 at 25:00 AM (GMT+01:00)",
            "Invitation for an event starting on Monday, Dezember 28th, 2026 at 10:00 AM (GMT+01:00)",
            "Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM",
            "Re: Update for an event starting on Monday, December 28th, 2026 at 10:00 AM (GMT+01:00)",
            "Invitation for an event starting on Monday, December 32nd, 2026 at 10:00 AM (GMT+01:00)",
            "Invitation for an event starting on Monday, December 28, 2026 at 10:00 AM (GMT+01:00)",
        ] {
            assert_eq!(read_subject(subject), None, "{subject:?}");
        }
    }

    /// The subject Cera writes for a mail it sends (as the web calendar does) reads back as the event it was for, for
    /// the ordinals that are not "th" too.
    #[test]
    fn the_subject_cera_writes_reads_back() {
        for (day, text) in [(1, "1st"), (2, "2nd"), (3, "3rd"), (4, "4th"), (11, "11th"), (12, "12th"), (13, "13th"), (21, "21st"), (22, "22nd"), (23, "23rd"), (30, "30th")] {
            let date = Date::new(2027, 3, day).expect("a date");
            let subject = format!("Invitation for an event starting on {}, March {text}, 2027 at 9:05 PM (GMT+02:00)", date.strftime("%A"));
            let read = read_subject(&subject).unwrap_or_else(|| panic!("{subject}"));
            let expected = date.at(21, 5, 0, 0).to_zoned(TimeZone::fixed(Offset::from_seconds(7200).expect("an offset"))).expect("a time");
            assert_eq!(read.moment, Moment::At(expected.timestamp()), "{subject}");
        }
    }

    fn event(title: &str, start: &str, organizer: &str, invited: bool, attendees: &[&str]) -> EventOccurrence {
        let start = zoned(start);
        let person = |email: &str| Person { name: None, email: email.to_owned() };
        EventOccurrence {
            calendar_id: "cal".into(),
            uid: None,
            event_id: format!("ev-{title}"),
            summary: title.into(),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: Occurrence {
                moment: cera_calendar::recurrence::Moment::At(start.timestamp()),
                when: When::Timed { start: start.clone(), end: start.checked_add(SignedDuration::from_hours(1)).expect("an end") },
            },
            organizer: Some(person(organizer)),
            attendees: attendees.iter().map(|email| Attendee { person: person(email), answer: Some(Answer::Yes) }).collect(),
            invited: invited.then_some(Invited { answer: None }),
            link: None,
            conference: false,
            waiting: false,
            sending: false,
            created: 0,
            refused: None,
            booked: None,
        }
    }

    #[test]
    fn an_invitation_is_found_by_its_time_and_its_sender() {
        let events = [
            event("Design sync", "2026-12-31T14:00:00+00:00[UTC]", "jane@proton.test", true, &["me@proton.test"]),
            event("Standup", "2026-12-31T14:00:00+00:00[UTC]", "carl@proton.test", true, &["me@proton.test"]),
            event("Lunch", "2026-12-31T12:00:00+00:00[UTC]", "jane@proton.test", true, &["me@proton.test"]),
        ];
        let subject = read_subject("Invitation for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+00:00)").expect("read");
        assert_eq!(find(&subject, &["Jane@Proton.test"], &events).map(|event| event.summary.as_str()), Some("Design sync"));
        assert_eq!(find(&subject, &["carl@proton.test"], &events).map(|event| event.summary.as_str()), Some("Standup"));
        assert!(find(&subject, &["someone@else.test"], &events).is_none(), "a sender who invited the person to nothing then");
    }

    #[test]
    fn a_conversation_names_the_event_by_any_of_its_senders() {
        let events = [event("Design sync", "2026-12-31T14:00:00+00:00[UTC]", "jane@proton.test", true, &["me@proton.test"])];
        let subject = read_subject("Invitation for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+00:00)").expect("read");
        assert!(find(&subject, &["me@proton.test", "jane@proton.test"], &events).is_some(), "the person's own answer is among the senders too");
        assert!(find(&subject, &["me@proton.test"], &events).is_none());
        assert!(find(&subject, &[] as &[&str], &events).is_none());
    }

    #[test]
    fn two_events_at_that_time_from_that_sender_name_neither() {
        let events = [
            event("One", "2026-12-31T14:00:00+00:00[UTC]", "jane@proton.test", true, &[]),
            event("Two", "2026-12-31T14:00:00+00:00[UTC]", "jane@proton.test", true, &[]),
        ];
        let subject = read_subject("Update for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+00:00)").expect("read");
        assert!(find(&subject, &["jane@proton.test"], &events).is_none());
    }

    #[test]
    fn an_answer_is_found_in_the_persons_own_event() {
        let events = [
            event("Mine", "2026-12-31T14:00:00+00:00[UTC]", "me@proton.test", false, &["john@proton.test"]),
            event("Theirs", "2026-12-31T14:00:00+00:00[UTC]", "john@proton.test", true, &["me@proton.test"]),
        ];
        let subject = read_subject("Re: Invitation for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+00:00)").expect("read");
        let found = find(&subject, &["john@proton.test"], &events).expect("found");
        assert_eq!(found.summary, "Mine");
        let name = named(&subject, found, &["john@proton.test"], &TimeZone::UTC).expect("named");
        assert_eq!(name.who.map(|person| person.email), Some("john@proton.test".to_owned()));
    }

    #[test]
    fn an_all_day_event_is_found_by_its_day() {
        let day = Date::new(2027, 1, 12).expect("a date");
        let mut all_day = event("Away", "2027-01-12T00:00:00+00:00[UTC]", "jane@proton.test", true, &[]);
        all_day.occurrence.when = When::AllDay { first: day, last: day };
        let subject = read_subject("Invitation for an event on Tuesday, January 12th, 2027").expect("read");
        let events = [all_day];
        assert!(find(&subject, &["jane@proton.test"], &events).is_some());
    }

    fn name(kind: Kind, start: &str, all_day: bool) -> InviteName {
        InviteName {
            kind,
            title: "Design sync".into(),
            who: Some(Person { name: Some("Jane Doe".into()), email: "jane@proton.test".into() }),
            start: zoned(start),
            all_day,
            calendar_id: "cal".into(),
            event_id: "ev".into(),
            answer: None,
        }
    }

    #[test]
    fn the_time_is_said_short_and_near() {
        let now = zoned("2026-12-30T10:00:00+00:00[UTC]");
        let say = |start: &str, all_day: bool| name(Kind::Invitation, start, all_day).when(&now, &clock);
        assert_eq!(say("2026-12-30T14:00:00+00:00[UTC]", false), "Today 14:00");
        assert_eq!(say("2026-12-31T14:00:00+00:00[UTC]", false), "Tomorrow 14:00");
        assert_eq!(say("2027-01-01T14:00:00+00:00[UTC]", false), "Fri 14:00");
        assert_eq!(say("2027-01-05T14:00:00+00:00[UTC]", false), "Tue 14:00");
        assert_eq!(say("2027-01-06T14:00:00+00:00[UTC]", false), "Wed 6 Jan 2027, 14:00", "a week on: its date, the year when it is not this one");
        let summer = zoned("2026-06-10T10:00:00+00:00[UTC]");
        assert_eq!(name(Kind::Invitation, "2026-06-20T14:00:00+00:00[UTC]", false).when(&summer, &clock), "Sat 20 Jun, 14:00");
        assert_eq!(say("2026-12-29T14:00:00+00:00[UTC]", false), "Yesterday 14:00");
        assert_eq!(say("2026-12-20T14:00:00+00:00[UTC]", false), "Sun 20 Dec, 14:00");
        assert_eq!(say("2028-01-06T14:00:00+00:00[UTC]", false), "Thu 6 Jan 2028, 14:00");
        assert_eq!(say("2027-01-12T00:00:00+00:00[UTC]", true), "Tue 12 Jan 2027");
        assert_eq!(say("2026-12-31T00:00:00+00:00[UTC]", true), "Tomorrow");
    }

    #[test]
    fn the_person_s_zone_decides_the_day() {
        let now = zoned("2026-12-30T10:00:00+01:00[Europe/Copenhagen]");
        let late = name(Kind::Invitation, "2026-12-30T23:30:00+00:00[UTC]", false);
        assert_eq!(late.when(&now, &clock), "Tomorrow 00:30", "00:30 the next day in Copenhagen");
    }

    #[test]
    fn the_words_name_the_event_and_who() {
        let now = zoned("2026-12-30T10:00:00+00:00[UTC]");
        let names = CardNames::default();
        let said = |kind| name(kind, "2026-12-31T14:00:00+00:00[UTC]", false);
        assert_eq!(said(Kind::Invitation).notice_title(&names, "u"), "Jane Doe invited you to “Design sync”");
        assert_eq!(said(Kind::Update).notice_title(&names, "u"), "Jane Doe changed “Design sync”");
        assert_eq!(said(Kind::Cancellation).notice_title(&names, "u"), "Jane Doe cancelled “Design sync”");
        assert_eq!(said(Kind::Answer).notice_title(&names, "u"), "Jane Doe answered “Design sync”", "an answer the store does not hold yet is only said to be one");
        let mut answered = said(Kind::Answer);
        for (answer, title, row) in [
            (Answer::Yes, "Jane Doe accepted “Design sync”", "Accepted · Tomorrow 14:00 · Design sync"),
            (Answer::Maybe, "Jane Doe answered Maybe to “Design sync”", "Maybe · Tomorrow 14:00 · Design sync"),
            (Answer::No, "Jane Doe declined “Design sync”", "Declined · Tomorrow 14:00 · Design sync"),
        ] {
            answered.answer = Some(answer);
            assert_eq!(answered.notice_title(&names, "u"), title);
            assert_eq!(answered.row_subject(&now, &clock), row);
        }
        assert_eq!(said(Kind::Answer).row_subject(&now, &clock), "Answer · Tomorrow 14:00 · Design sync");
        assert_eq!(said(Kind::Invitation).row_subject(&now, &clock), "Invitation · Tomorrow 14:00 · Design sync");
        assert_eq!(said(Kind::Update).row_subject(&now, &clock), "Updated · Tomorrow 14:00 · Design sync");
        assert_eq!(said(Kind::Cancellation).row_subject(&now, &clock), "Cancelled · Tomorrow 14:00 · Design sync");
        let mut nameless = said(Kind::Invitation);
        nameless.who = None;
        nameless.title = "  ".into();
        assert_eq!(nameless.notice_title(&names, "u"), "You are invited to “an event”");
        let mut address = said(Kind::Invitation);
        address.who = Some(Person { name: None, email: "jane@proton.test".into() });
        assert_eq!(address.notice_title(&names, "u"), "jane@proton.test invited you to “Design sync”");
    }
}
