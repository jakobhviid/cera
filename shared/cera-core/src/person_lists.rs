//! **Recent Mail and Upcoming Events** of a person (DESIGN.md, "The Contacts window", the card, and "The person
//! pane"): the two short lists under a contact's card and in the person pane beside the conversation, one rule for
//! both, so GNOME's card, GNOME's pane and the Mac's card cannot disagree.
//!
//! **What they are.** *Recent Mail* is the [`MAIL_SHOWN`] newest conversations with any of the person's addresses,
//! each once, by its newest message with them: mail from them, and mail the person sent them (on To or Cc), in any of
//! the open accounts, newest first. A draft, a message in Trash or in Spam, and a deleted one are never shown. *Upcoming
//! Events* is the next [`EVENTS_SHOWN`] events with them, each once, at its next occurrence not over: an event they
//! organise or are invited to, in a calendar the person shows (as Proton keeps it) in any open account, within the
//! next [`AHEAD_DAYS`] days (the weeks Go To's events read, `calendar::found`), soonest first. A cancelled event and
//! one the person declined are left out, as Go To leaves them.
//!
//! **Every account is a key.** Each open account's store is read on its own and the results merged by time; a line
//! names its account ([`Line::route`] carries its user ID). The person's addresses are those given and every other
//! address of a contact (in any account) that holds one of them ([`addresses_of`]).
//!
//! **Nothing here asks Proton.** The mail is read from the store (what the mailbox and the content index hold), the
//! events as [`OpenAccount::held_events`] reads them: a calendar nothing was fetched of says none. A card's lists
//! cost Proton nothing, however often a card is shown (`tests/core/guard.rs`). *Show All Mail* is a server search made
//! only on that click (the row that says so, [`Section::show_all`]); it is not read here.
//!
//! Each line names where it opens ([`Line::route`]): `Route::Message` for a line of mail (Mail's window at that
//! message, as a notification's click opens it) and `Route::Event` for an event (Calendar's window at its day, the
//! event's popover open).

use std::collections::HashSet;
use std::sync::Arc;

use cera_calendar::recurrence::When;
use cera_calendar::view::DateNames;
pub use cera_wire::messages::Route;
use jiff::{ToSpan as _, Zoned};
use mail_common::datatypes::{MessageFlags, SystemLabelId as _};
use mail_common::models::Message;
use mail_core_api::services::proton::LabelId;
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;

use crate::calendar::found::{self, AHEAD_DAYS};
use crate::calendar::{CalendarInfo, EventOccurrence};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::one_list::people::Labelled;

/// How many conversations Recent Mail shows.
pub const MAIL_SHOWN: usize = 3;
/// How many events Upcoming Events shows.
pub const EVENTS_SHOWN: usize = 3;

/// The section headings.
pub const RECENT_MAIL: &str = "Recent Mail";
pub const UPCOMING_EVENTS: &str = "Upcoming Events";
/// What a section says where the store holds nothing for the person.
pub const NO_MAIL: &str = "No recent mail on this computer";
pub const NO_EVENTS: &str = "No upcoming events";
/// The row under Recent Mail that searches Proton for all of it (one server search, on the click alone).
pub const SHOW_ALL_MAIL: &str = "Show All Mail";
/// A message's line says it was the person's own with this, where they wrote it.
pub const YOU: &str = "You";

/// The newest messages looked at for the few conversations wanted: a person with a great deal of mail in Trash still
/// finds their latest conversations.
const SCAN: usize = 200;

/// A conversation with the person, by its newest message with them, as one account's store holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    /// The message's ID in the store.
    pub id: u64,
    /// Seconds since the Unix epoch.
    pub time: u64,
    pub subject: String,
    pub unread: bool,
    /// The message is from them; else the person wrote it, to them.
    pub from_them: bool,
    /// Who wrote it: their name as the message gives it, else their address; [`YOU`] for the person.
    pub who: String,
}

/// An event with the person, at its next occurrence not over, as one account's store holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Upcoming {
    pub calendar_id: String,
    pub event_id: String,
    pub title: String,
    pub calendar: String,
    pub when: When,
    /// The start, Unix seconds, and whether it lasts all day: what Calendar opens an event at.
    pub start: i64,
    pub all_day: bool,
}

/// The newest message of each of the newest conversations in `messages` (newest first) that involve one of
/// `addresses` (lowercase), at most [`MAIL_SHOWN`]: none that is a draft, deleted, or in Trash or Spam.
fn recent_of(messages: Vec<Message>, addresses: &[String]) -> Vec<Recent> {
    let trash = LabelId::trash();
    let spam = LabelId::spam();
    let is = |address: &str| addresses.iter().any(|wanted| wanted.eq_ignore_ascii_case(address.trim()));
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for message in messages {
        if message.deleted || message.is_draft() || message.label_ids.iter().any(|label| *label == trash || *label == spam) {
            continue;
        }
        let from_them = is(message.sender.address.as_clear_text_str());
        let to_them = message.to_list.iter().chain(message.cc_list.iter()).any(|person| is(person.address.as_clear_text_str()));
        if !from_them && !to_them {
            continue;
        }
        let conversation = message.local_conversation_id.map(|id| id.as_u64());
        let Some(id) = message.local_id.map(|id| id.as_u64()) else { continue };
        if let Some(conversation) = conversation
            && !seen.insert(conversation)
        {
            continue;
        }
        let sent = message.flags.contains(MessageFlags::SENT);
        let who = if sent && !from_them {
            YOU.to_owned()
        } else {
            let name = message.sender.name.as_clear_text_str().trim();
            if name.is_empty() { message.sender.address.as_clear_text_str().trim().to_owned() } else { name.to_owned() }
        };
        found.push(Recent {
            id,
            time: message.time.as_u64(),
            subject: message.subject,
            unread: message.unread,
            from_them: !sent || from_them,
            who,
        });
        if found.len() == MAIL_SHOWN {
            break;
        }
    }
    found
}

/// Whether `address` is the organiser of the event or one of those invited.
fn is_with(event: &EventOccurrence, addresses: &[String]) -> bool {
    let is = |address: &str| addresses.iter().any(|wanted| wanted.eq_ignore_ascii_case(address.trim()));
    event.organizer.as_ref().is_some_and(|person| is(&person.email)) || event.attendees.iter().any(|attendee| is(&attendee.person.email))
}

/// The seconds an occurrence starts at, and whether it lasts all day, read in `now`'s zone.
fn starts(when: &When, now: &Zoned) -> Option<(i64, bool)> {
    match when {
        When::Timed { start, .. } => Some((start.timestamp().as_second(), false)),
        When::AllDay { first, .. } => Some((first.to_zoned(now.time_zone().clone()).ok()?.timestamp().as_second(), true)),
    }
}

/// Whether an occurrence is over at `now`: a timed one at its end, an all-day one at the end of its last day.
fn over(when: &When, now: &Zoned) -> bool {
    match when {
        When::Timed { end, .. } => end.timestamp() <= now.timestamp(),
        When::AllDay { last, .. } => last
            .tomorrow()
            .ok()
            .and_then(|day| day.to_zoned(now.time_zone().clone()).ok())
            .is_none_or(|end| end.timestamp() <= now.timestamp()),
    }
}

/// The events of `found` (an account's, read from the store) with one of `addresses` on them, each once at its next
/// occurrence not over, soonest first, at most [`EVENTS_SHOWN`]. `calendars` are those the account has: an event in a
/// calendar the person hides at Proton, or one disabled, is left out.
fn upcoming_of(calendars: &[CalendarInfo], found: Vec<EventOccurrence>, addresses: &[String], now: &Zoned) -> Vec<Upcoming> {
    let mut seen = HashSet::new();
    let mut events: Vec<(i64, Upcoming)> = Vec::new();
    for event in found {
        if event.cancelled
            || event.invited.is_some_and(|invited| invited.answer == Some(crate::invitations::Answer::No))
            || over(&event.occurrence.when, now)
            || !is_with(&event, addresses)
        {
            continue;
        }
        let Some(calendar) = calendars.iter().find(|calendar| calendar.id == event.calendar_id) else { continue };
        if calendar.disabled || !calendar.shown_at_proton {
            continue;
        }
        let Some((start, all_day)) = starts(&event.occurrence.when, now) else { continue };
        events.push((
            start,
            Upcoming {
                calendar_id: event.calendar_id.clone(),
                event_id: event.event_id.clone(),
                title: found::title_words(&event.summary),
                calendar: calendar.name.clone(),
                when: event.occurrence.when.clone(),
                start,
                all_day,
            },
        ));
    }
    events.sort_by(|(a, left), (b, right)| a.cmp(b).then_with(|| left.event_id.cmp(&right.event_id)));
    events.retain(|(_, event)| seen.insert((event.calendar_id.clone(), event.event_id.clone())));
    events.into_iter().map(|(_, event)| event).take(EVENTS_SHOWN).collect()
}

impl OpenAccount {
    /// The conversations in this account's store with one of `addresses` (from them, or to them on To or Cc), newest
    /// first, at most [`MAIL_SHOWN`] ([`recent_of`]). The store alone: no request to Proton.
    pub async fn recent_mail_with(&self, addresses: &[String]) -> Result<Vec<Recent>, MailError> {
        let wanted: Vec<String> = addresses.iter().map(|address| address.trim().to_lowercase()).filter(|address| !address.is_empty()).collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut params: Vec<Box<dyn ToSql + Send>> = Vec::new();
        let mut any = Vec::new();
        for address in &wanted {
            for column in ["sender", "to_list", "cc_list"] {
                any.push(format!("instr(lower(messages.{column}), ?) > 0"));
                params.push(Box::new(format!("\"{address}\"")));
            }
        }
        let query = format!("WHERE messages.deleted = 0 AND ({}) ORDER BY messages.time DESC, messages.local_id DESC LIMIT {SCAN}", any.join(" OR "));
        let tether = self.context().user_stash().connection();
        let messages = Message::find(&query, params, &tether).await.map_err(sdk)?;
        Ok(recent_of(messages, &wanted))
    }

    /// The events in this account's store with one of `addresses` on them, soonest first, at most [`EVENTS_SHOWN`],
    /// the next [`AHEAD_DAYS`] days from `now` ([`upcoming_of`]). **No request to Proton**: what the calendars hold,
    /// as [`Self::held_events`] reads it.
    pub async fn upcoming_with(&self, addresses: &[String], now: &Zoned) -> Result<Vec<Upcoming>, MailError> {
        let wanted: Vec<String> = addresses.iter().map(|address| address.trim().to_lowercase()).filter(|address| !address.is_empty()).collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        // From the start of today, so an event under way is read, and dropped if it is over.
        let from = now.start_of_day().map_err(sdk)?;
        let to = now.checked_add(AHEAD_DAYS.days()).map_err(sdk)?;
        let (calendars, found) = self.held_events(&from, &to).await?;
        Ok(upcoming_of(&calendars, found, &wanted, now))
    }
}

/// The person's addresses: `seeds`, and every other address of a contact, in any of `accounts`, that holds one of
/// them; each once, lowercase, in the order met. Read from the stores: no request.
pub async fn addresses_of(accounts: &[Labelled], seeds: &[String]) -> Vec<String> {
    fn add(found: &mut Vec<String>, address: &str) {
        let address = address.trim().to_lowercase();
        if !address.is_empty() && !found.contains(&address) {
            found.push(address);
        }
    }
    let mut found: Vec<String> = Vec::new();
    seeds.iter().for_each(|seed| add(&mut found, seed));
    let wanted: Vec<String> = found.clone();
    for (_, _, account) in accounts {
        let Ok(contacts) = account.contacts().await else { continue };
        for contact in contacts {
            if contact.emails.iter().any(|email| wanted.iter().any(|seed| seed.eq_ignore_ascii_case(email.trim()))) {
                contact.emails.iter().for_each(|email| add(&mut found, email));
            }
        }
    }
    found
}

/// One line of a list: what it says and where it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// A conversation's subject ("(No Subject)" for none), an event's title ("(No Title)").
    pub title: String,
    /// Who and when for mail ("Anna Berg · Yesterday"), when and where for an event ("Fri 8 Jan, 12:30 to 13:30 · Work").
    pub detail: String,
    /// What a screen reader says for the line.
    pub spoken: String,
    /// Mail not yet read.
    pub unread: bool,
    /// The window and item the line opens (`Route::Message`, `Route::Event`).
    pub route: Route,
    /// Where it came from, for ordering lines of different accounts alike: seconds, and the account's place.
    order: (i64, usize),
}

impl Line {
    /// A line made of its words and where it opens; its place among lines of other accounts is [`read`]'s to decide.
    pub fn new(title: impl Into<String>, detail: impl Into<String>, spoken: impl Into<String>, unread: bool, route: Route) -> Self {
        Self { title: title.into(), detail: detail.into(), spoken: spoken.into(), unread, route, order: (0, 0) }
    }
}

/// One list with its heading, its lines and what it says when it has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub lines: Vec<Line>,
    pub empty: &'static str,
    /// Recent Mail's last row, "Show All Mail", where the window serves it (a server search on the click).
    pub show_all: Option<&'static str>,
}

/// Both lists, merged over the open accounts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub mail: Vec<Line>,
    pub events: Vec<Line>,
}

impl Lists {
    /// The two sections in the order drawn, Recent Mail first; `show_all` where the window serves Show All Mail.
    pub fn sections(&self, show_all: bool) -> [Section; 2] {
        [
            Section { title: RECENT_MAIL, lines: self.mail.clone(), empty: NO_MAIL, show_all: show_all.then_some(SHOW_ALL_MAIL) },
            Section { title: UPCOMING_EVENTS, lines: self.events.clone(), empty: NO_EVENTS, show_all: None },
        ]
    }
}

/// Mail's line: subject, then who and when.
fn mail_line(user_id: &str, place: usize, recent: &Recent, now: &Zoned, clock: &dyn Fn(&Zoned) -> String) -> Line {
    let when = crate::mail_window::row_time(recent.time, now, clock);
    let title = if recent.subject.trim().is_empty() { crate::mail_window::NO_SUBJECT.to_owned() } else { recent.subject.trim().to_owned() };
    let detail = format!("{} \u{b7} {when}", recent.who);
    let spoken = format!("{}{title}, {}, {when}", if recent.unread { "Unread, " } else { "" }, recent.who);
    Line {
        title,
        detail,
        spoken,
        unread: recent.unread,
        route: Route::Message { account: user_id.to_owned(), id: recent.id },
        order: (i64::try_from(recent.time).unwrap_or(i64::MAX), place),
    }
}

/// An event's line: title, then when and which calendar (with its account's label where several are open).
fn event_line(user_id: &str, label: Option<&str>, place: usize, event: &Upcoming, now: &Zoned, clock: &dyn Fn(&Zoned) -> String, names: &DateNames) -> Line {
    let zone = now.time_zone();
    let at = |time: jiff::civil::Time| clock(&now.date().at(time.hour(), time.minute(), time.second(), 0).to_zoned(zone.clone()).unwrap_or_else(|_| now.clone()));
    let when = found::when_words(&event.when, zone, &at, names);
    let calendar = found::calendar_words(&event.calendar, label);
    Line {
        detail: format!("{when} \u{b7} {calendar}"),
        spoken: format!("{}, {when}, {calendar}", event.title),
        title: event.title.clone(),
        unread: false,
        route: Route::Event {
            account: user_id.to_owned(),
            calendar: event.calendar_id.clone(),
            event: event.event_id.clone(),
            start: event.start,
            all_day: event.all_day,
        },
        order: (event.start, place),
    }
}

/// Reads both lists for the person whose addresses are `seeds` from the stores of `accounts` (an account's user ID,
/// its label where several are open, the account): each account's own, merged by time, the words in the platform's
/// `clock` (`now`'s zone). An account that cannot be read leaves the others. Asks Proton nothing.
pub async fn read(accounts: &[Labelled], seeds: &[String], now: &Zoned, clock: &(dyn Fn(&Zoned) -> String + Sync), names: &DateNames) -> Lists {
    let addresses = addresses_of(accounts, seeds).await;
    let mut mail: Vec<Line> = Vec::new();
    let mut events: Vec<Line> = Vec::new();
    for (place, (user_id, label, account)) in accounts.iter().enumerate() {
        match account.recent_mail_with(&addresses).await {
            Ok(found) => mail.extend(found.iter().map(|recent| mail_line(user_id, place, recent, now, clock))),
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's recent mail could not be read"),
        }
        match account.upcoming_with(&addresses, now).await {
            Ok(found) => events.extend(found.iter().map(|event| event_line(user_id, label.as_deref(), place, event, now, clock, names))),
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's upcoming events could not be read"),
        }
    }
    // Newest mail first, the soonest event first; equal times keep the accounts' order.
    mail.sort_by(|a, b| b.order.0.cmp(&a.order.0).then(a.order.1.cmp(&b.order.1)));
    events.sort_by_key(|line| line.order);
    mail.truncate(MAIL_SHOWN);
    events.truncate(EVENTS_SHOWN);
    Lists { mail, events }
}

/// Rings when the mail or the events the lists read change in any of the accounts' stores ([`watch`]): a message that
/// came, moved, was read or was deleted, an event that arrived, changed or went. Dropping it stops the watching.
pub struct Changed {
    rings: tokio::sync::mpsc::UnboundedReceiver<()>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Changed {
    /// Waits for the next change and for a burst of them to end (a poll writes several rows, a fill many); false
    /// once every store has hung up, which ends the watch.
    pub async fn next(&mut self) -> bool {
        if self.rings.recv().await.is_none() {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        while self.rings.try_recv().is_ok() {}
        true
    }
}

impl Drop for Changed {
    fn drop(&mut self) {
        self.tasks.iter().for_each(tokio::task::JoinHandle::abort);
    }
}

/// Watches the stores `accounts` keep their conversations, messages and events in, so a card or a pane showing the
/// lists reads them again ([`read`]) when one changes, and only then. The store is what rings, Proton is never asked:
/// a store change reads the store and never causes a fetch. Every account is watched on its own. Call it on the
/// runtime the windows' tasks run on.
pub fn watch(accounts: &[Labelled]) -> Changed {
    let (sender, rings) = tokio::sync::mpsc::unbounded_channel::<()>();
    let mut tasks = Vec::new();
    for (_, _, account) in accounts {
        let (mail, events) = (Arc::clone(account), Arc::clone(account));
        let (mail_sender, events_sender) = (sender.clone(), sender.clone());
        tasks.push(tokio::spawn(async move {
            let Ok(mut watch) = mail.watch_threads().await else { return };
            while watch.next().await {
                if mail_sender.send(()).is_err() {
                    break;
                }
            }
        }));
        tasks.push(tokio::spawn(async move {
            let Ok(watch) = events.watch_calendar_store().await else { return };
            while watch.next().await.is_ok() {
                if events_sender.send(()).is_err() {
                    break;
                }
            }
        }));
    }
    Changed { rings, tasks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::{Attendee, CalendarKind, Invited};
    use crate::invitations::{Answer, Person};
    use cera_calendar::recurrence::{Moment, Occurrence};
    use jiff::SignedDuration;

    fn zoned(text: &str) -> Zoned {
        text.parse().expect("a time")
    }

    fn calendar(id: &str, name: &str) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            name: name.into(),
            color: "#273EB2".into(),
            kind: CalendarKind::Mine,
            email: "me@proton.test".into(),
            owner: "me@proton.test".into(),
            shown_at_proton: true,
            member_id: String::new(),
            description: String::new(),
            writable: true,
            disabled: false,
        }
    }

    fn event(id: &str, start: &str, organizer: &str, attendees: &[&str]) -> EventOccurrence {
        let start = zoned(start);
        let person = |email: &str| Person { name: None, email: email.to_owned() };
        EventOccurrence {
            calendar_id: "cal".into(),
            uid: None,
            event_id: id.into(),
            summary: format!("Event {id}"),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: Occurrence {
                moment: Moment::At(start.timestamp()),
                when: When::Timed { start: start.clone(), end: start.checked_add(SignedDuration::from_hours(1)).expect("an end") },
            },
            organizer: Some(person(organizer)),
            attendees: attendees.iter().map(|email| Attendee { person: person(email), answer: Some(Answer::Yes) }).collect(),
            invited: None,
            link: None,
            conference: false,
            waiting: false,
            sending: false,
            created: 0,
            refused: None,
            booked: None,
        }
    }

    fn ann() -> Vec<String> {
        vec!["ann@example.org".to_owned()]
    }

    fn ids(found: &[Upcoming]) -> Vec<&str> {
        found.iter().map(|event| event.event_id.as_str()).collect()
    }

    const NOW: &str = "2027-01-04T10:00:00+00:00[UTC]";

    /// The events with a person: those they organise or are invited to, by address in any case, soonest first.
    #[test]
    fn the_events_are_those_the_person_organises_or_is_invited_to_soonest_first() {
        let now = zoned(NOW);
        let found = vec![
            event("later", "2027-01-08T09:00:00+00:00[UTC]", "me@proton.test", &["Ann@Example.org"]),
            event("soon", "2027-01-05T09:00:00+00:00[UTC]", "ann@example.org", &["me@proton.test"]),
            event("not-hers", "2027-01-05T08:00:00+00:00[UTC]", "bob@example.org", &["me@proton.test"]),
        ];
        assert_eq!(ids(&upcoming_of(&[calendar("cal", "Work")], found, &ann(), &now)), ["soon", "later"]);
    }

    /// What is over, cancelled, declined, in a hidden or disabled calendar, or beyond four are not shown; an event
    /// under way is.
    #[test]
    fn what_is_over_called_off_declined_hidden_or_beyond_the_count_is_left_out() {
        let now = zoned(NOW);
        let mut cancelled = event("cancelled", "2027-01-05T09:00:00+00:00[UTC]", "ann@example.org", &[]);
        cancelled.cancelled = true;
        let mut declined = event("declined", "2027-01-05T10:00:00+00:00[UTC]", "ann@example.org", &[]);
        declined.invited = Some(Invited { answer: Some(Answer::No) });
        let mut hidden = event("hidden", "2027-01-05T11:00:00+00:00[UTC]", "ann@example.org", &[]);
        hidden.calendar_id = "cal2".into();
        let mut disabled = event("disabled", "2027-01-05T11:30:00+00:00[UTC]", "ann@example.org", &[]);
        disabled.calendar_id = "cal3".into();
        let found = vec![
            event("over", "2027-01-04T08:00:00+00:00[UTC]", "ann@example.org", &[]),
            event("under-way", "2027-01-04T09:30:00+00:00[UTC]", "ann@example.org", &[]),
            cancelled,
            declined,
            hidden,
            disabled,
            event("a", "2027-01-06T09:00:00+00:00[UTC]", "ann@example.org", &[]),
            event("b", "2027-01-07T09:00:00+00:00[UTC]", "ann@example.org", &[]),
            event("c", "2027-01-08T09:00:00+00:00[UTC]", "ann@example.org", &[]),
        ];
        let mut hides = calendar("cal2", "Hidden");
        hides.shown_at_proton = false;
        let mut off = calendar("cal3", "Off");
        off.disabled = true;
        let shown = upcoming_of(&[calendar("cal", "Work"), hides, off], found, &ann(), &now);
        assert_eq!(ids(&shown), ["under-way", "a", "b"], "three, the one under way first");
    }

    /// A repeating event is one line, at its next occurrence not over; an all-day event is over after its last day.
    #[test]
    fn an_event_is_one_line_at_its_next_occurrence_and_an_all_day_event_lasts_its_day() {
        let now = zoned(NOW);
        let mut today = event("trip", "2027-01-04T00:00:00+00:00[UTC]", "ann@example.org", &[]);
        let day = jiff::civil::date(2027, 1, 4);
        today.occurrence.when = When::AllDay { first: day, last: day };
        let mut yesterday = event("was", "2027-01-03T00:00:00+00:00[UTC]", "ann@example.org", &[]);
        let before = jiff::civil::date(2027, 1, 3);
        yesterday.occurrence.when = When::AllDay { first: before, last: before };
        let found = vec![
            event("weekly", "2027-01-05T09:00:00+00:00[UTC]", "ann@example.org", &[]),
            event("weekly", "2027-01-12T09:00:00+00:00[UTC]", "ann@example.org", &[]),
            today,
            yesterday,
        ];
        let shown = upcoming_of(&[calendar("cal", "Work")], found, &ann(), &now);
        assert_eq!(ids(&shown), ["trip", "weekly"]);
        assert!(shown[0].all_day);
        assert_eq!(shown[1].start, zoned("2027-01-05T09:00:00+00:00[UTC]").timestamp().as_second());
    }

    /// Mail's lines in `order` sort newest first, ties by the account's place; events soonest first.
    #[test]
    fn lines_of_different_accounts_are_ordered_by_time_then_by_the_accounts_place() {
        let now = zoned(NOW);
        let clock = |at: &Zoned| at.strftime("%H:%M").to_string();
        let recent = |id: u64, time: u64| Recent { id, time, subject: format!("Subject {id}"), unread: id == 2, from_them: true, who: "Ann".into() };
        let mut lines = [
            mail_line("b", 1, &recent(1, 1_800_000_000), &now, &clock),
            mail_line("a", 0, &recent(2, 1_800_000_000), &now, &clock),
            mail_line("a", 0, &recent(3, 1_800_000_500), &now, &clock),
        ];
        lines.sort_by(|a, b| b.order.0.cmp(&a.order.0).then(a.order.1.cmp(&b.order.1)));
        let routes: Vec<&Route> = lines.iter().map(|line| &line.route).collect();
        assert_eq!(routes[0], &Route::Message { account: "a".into(), id: 3 });
        assert_eq!(routes[1], &Route::Message { account: "a".into(), id: 2 }, "the same second: the first account's");
        assert_eq!(routes[2], &Route::Message { account: "b".into(), id: 1 });
        assert!(lines.iter().find(|line| matches!(line.route, Route::Message { id: 2, .. })).is_some_and(|line| line.unread && line.spoken.starts_with("Unread, ")));
    }

    #[test]
    fn an_events_line_says_when_and_where_and_opens_the_event() {
        let now = zoned(NOW);
        let clock = |at: &Zoned| at.strftime("%H:%M").to_string();
        let found = upcoming_of(&[calendar("cal", "Work")], vec![event("lunch", "2027-01-05T12:30:00+00:00[UTC]", "ann@example.org", &[])], &ann(), &now);
        let line = event_line("u1", Some("Jane"), 0, &found[0], &now, &clock, &DateNames::default());
        assert_eq!(line.title, "Event lunch");
        assert_eq!(line.detail, "Tue 5 Jan, 12:30 to 13:30 \u{b7} Work \u{b7} Jane");
        assert_eq!(
            line.route,
            Route::Event { account: "u1".into(), calendar: "cal".into(), event: "lunch".into(), start: zoned("2027-01-05T12:30:00+00:00[UTC]").timestamp().as_second(), all_day: false }
        );
    }

    /// Both sections are always there, saying what they lack; Show All Mail only where the window serves it.
    #[test]
    fn the_sections_are_always_both_and_say_when_empty() {
        let [mail, events] = Lists::default().sections(true);
        assert_eq!((mail.title, mail.empty, mail.show_all), (RECENT_MAIL, NO_MAIL, Some(SHOW_ALL_MAIL)));
        assert_eq!((events.title, events.empty, events.show_all), (UPCOMING_EVENTS, NO_EVENTS, None));
        assert_eq!(Lists::default().sections(false)[0].show_all, None);
    }
}
