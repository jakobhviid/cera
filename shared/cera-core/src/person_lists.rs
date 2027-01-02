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
//! **A person's history** (DESIGN.md, the contact card, "A person's history"; D-0041, D-0062; laid out in
//! docs/design/contact-card.md), the card's alone: *Recent Events*, the last [`PAST_SHOWN`] events with them that have
//! ended, over the past [`BACK_DAYS`] days, never cancelled or declined by either, a series once at its last occurrence;
//! *Files From Them*, the last [`FILES_SHOWN`] files of Proton's listable kinds they sent; *Often Interacting With*, up
//! to [`OFTEN_SHOWN`] people sharing [`OFTEN_AT_LEAST`] or more mail threads or events with them in the past year,
//! counting only those of [`MOST_PEOPLE`] people or fewer, the person's own addresses (the accounts' and My Card's)
//! never counted; and *Also at Their Organisation*, the count of the other contacts on their company domain (never a
//! free-mail one, [`crate::senders::SHARED_PROVIDERS`]). A card that is the person's own (My Card,
//! [`crate::contacts::is_mine`]) has none of it ([`Lists::mine`]). All of it derived from what the stores hold, nothing
//! kept on one computer.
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use cera_calendar::recurrence::When;
use cera_calendar::view::DateNames;
pub use cera_wire::messages::Route;
use jiff::{ToSpan as _, Zoned};
use mail_common::datatypes::{Disposition, MessageFlags, SystemLabelId as _};
use mail_common::models::Message;
use mail_core_api::services::proton::LabelId;
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;

use crate::calendar::found::{self, AHEAD_DAYS};
use crate::calendar::{CalendarInfo, EventOccurrence};
use crate::contacts::{Entry, Source};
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

/// How many ended events Recent Events shows.
pub const PAST_SHOWN: usize = 3;
/// How many files Files From Them shows.
pub const FILES_SHOWN: usize = 3;
/// How many people Often Interacting With names.
pub const OFTEN_SHOWN: usize = 3;
/// How far back Recent Events and Often Interacting With look: a year.
pub const BACK_DAYS: i64 = 365;
/// A thread or an event of more people than this says little of who works with whom: it is not counted.
pub const MOST_PEOPLE: usize = 10;
/// How many threads and events shared make someone often interacted with.
pub const OFTEN_AT_LEAST: usize = 2;
pub const RECENT_EVENTS: &str = "Recent Events";
pub const NO_PAST: &str = "No recent events on this computer";
pub const FILES_FROM_THEM: &str = "Files From Them";
pub const NO_FILES: &str = "No files from them on this computer";
pub const OFTEN_WITH: &str = "Often Interacting With";
pub const ALSO_AT: &str = "Also at Their Organisation";

/// The messages with the person looked at for a year of shared threads, newest first.
const YEAR_SCAN: usize = 2000;
/// The newest messages from the person with attachments looked at for their files.
const FILES_SCAN: usize = 100;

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
    /// The event's UID: the same event in two accounts' calendars (the organiser's and a guest's copy) is one line.
    pub uid: Option<String>,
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
                uid: event.uid.clone(),
            },
        ));
    }
    events.sort_by(|(a, left), (b, right)| a.cmp(b).then_with(|| left.event_id.cmp(&right.event_id)));
    events.retain(|(_, event)| seen.insert((event.calendar_id.clone(), event.event_id.clone())));
    events.into_iter().map(|(_, event)| event).take(EVENTS_SHOWN).collect()
}

/// A thread or an event shared with the person in the past year, for Often Interacting With: when it was last, and
/// everyone on it (lowercase addresses, the person's own among them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Met {
    pub time: i64,
    pub people: Vec<String>,
    /// What makes it the same thread or event in another account's store (an event's UID, a thread's newest Message-ID):
    /// counted once however many of the open accounts hold it.
    pub key: Option<String>,
}

/// A file the person sent, as one account's store holds its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The message's ID in the store.
    pub id: u64,
    pub time: u64,
    pub name: String,
    pub subject: String,
}

/// Whether `address` is one of `addresses` (lowercase), case aside.
fn among(addresses: &[String], address: &str) -> bool {
    addresses.iter().any(|wanted| wanted.eq_ignore_ascii_case(address.trim()))
}

/// Whether a message is one the lists never show: deleted, a draft, in Trash or in Spam.
fn left_out(message: &Message) -> bool {
    let (trash, spam) = (LabelId::trash(), LabelId::spam());
    message.deleted || message.is_draft() || message.label_ids.iter().any(|label| *label == trash || *label == spam)
}

/// The events of `found` (an account's, over the past year, read from the store) with one of `addresses` on them that
/// have ended by `now`: for Recent Events, each once at its last occurrence ended, newest first, at most
/// [`PAST_SHOWN`]; and for Often Interacting With each event once, of [`MOST_PEOPLE`] people or fewer, with those who
/// did not decline it. Never one cancelled, declined by the account or by the person, or in a calendar hidden or
/// disabled.
pub fn past_of(calendars: &[CalendarInfo], found: Vec<EventOccurrence>, addresses: &[String], now: &Zoned) -> (Vec<Upcoming>, Vec<Met>) {
    let no = Some(crate::invitations::Answer::No);
    // Each event's latest occurrence ended, by where it is kept.
    let mut latest: HashMap<(String, String), (i64, EventOccurrence)> = HashMap::new();
    for event in found {
        if event.cancelled || event.invited.is_some_and(|invited| invited.answer == no) || !over(&event.occurrence.when, now) || !is_with(&event, addresses) {
            continue;
        }
        if event.attendees.iter().any(|attendee| among(addresses, &attendee.person.email) && attendee.answer == no) {
            continue;
        }
        let Some(calendar) = calendars.iter().find(|calendar| calendar.id == event.calendar_id) else { continue };
        if calendar.disabled || !calendar.shown_at_proton {
            continue;
        }
        let Some((start, _)) = starts(&event.occurrence.when, now) else { continue };
        let key = (event.calendar_id.clone(), event.event_id.clone());
        if latest.get(&key).is_none_or(|(kept, _)| *kept < start) {
            latest.insert(key, (start, event));
        }
    }
    let mut events: Vec<(i64, EventOccurrence)> = latest.into_values().collect();
    events.sort_by(|(a, left), (b, right)| b.cmp(a).then_with(|| left.event_id.cmp(&right.event_id)));
    let mut met = Vec::new();
    let mut past = Vec::new();
    for (start, event) in events {
        let mut everyone: Vec<String> = Vec::new();
        let mut add = |address: &str| {
            let address = address.trim().to_lowercase();
            if !address.is_empty() && !everyone.contains(&address) {
                everyone.push(address);
            }
        };
        if let Some(organizer) = &event.organizer {
            add(&organizer.email);
        }
        event.attendees.iter().for_each(|attendee| add(&attendee.person.email));
        if everyone.len() <= MOST_PEOPLE {
            let declined: Vec<String> = event.attendees.iter().filter(|attendee| attendee.answer == no).map(|attendee| attendee.person.email.trim().to_lowercase()).collect();
            met.push(Met { time: start, people: everyone.into_iter().filter(|address| !declined.contains(address)).collect(), key: event.uid.clone() });
        }
        if past.len() < PAST_SHOWN {
            let Some(calendar) = calendars.iter().find(|calendar| calendar.id == event.calendar_id) else { continue };
            let all_day = matches!(event.occurrence.when, When::AllDay { .. });
            past.push(Upcoming {
                calendar_id: event.calendar_id.clone(),
                event_id: event.event_id.clone(),
                title: found::title_words(&event.summary),
                calendar: calendar.name.clone(),
                when: event.occurrence.when.clone(),
                start,
                all_day,
                uid: event.uid.clone(),
            });
        }
    }
    (past, met)
}

/// The threads of `messages` (newest first) with one of `addresses` on them, each once with everyone on its messages
/// with the person (from, To and Cc), of [`MOST_PEOPLE`] people or fewer: for Often Interacting With. None that the
/// lists leave out ([`left_out`]).
pub fn threads_of(messages: &[Message], addresses: &[String]) -> Vec<Met> {
    let mut threads: Vec<(u64, Met)> = Vec::new();
    for message in messages {
        if left_out(message) {
            continue;
        }
        let on: Vec<&str> = std::iter::once(message.sender.address.as_clear_text_str())
            .chain(message.to_list.iter().chain(message.cc_list.iter()).map(|person| person.address.as_clear_text_str()))
            .collect();
        if !on.iter().any(|address| among(addresses, address)) {
            continue;
        }
        let Some(conversation) = message.local_conversation_id.map(|id| id.as_u64()).or_else(|| message.local_id.map(|id| id.as_u64())) else { continue };
        let at = match threads.iter().position(|(id, _)| *id == conversation) {
            Some(at) => at,
            None => {
                let key = message.external_id.as_ref().map(|id| format!("message:{}", id.as_str()));
                threads.push((conversation, Met { time: i64::try_from(message.time.as_u64()).unwrap_or(i64::MAX), people: Vec::new(), key }));
                threads.len() - 1
            }
        };
        for address in on {
            let address = address.trim().to_lowercase();
            if !address.is_empty() && !threads[at].1.people.contains(&address) {
                threads[at].1.people.push(address);
            }
        }
    }
    threads.into_iter().map(|(_, met)| met).filter(|met| met.people.len() <= MOST_PEOPLE).collect()
}

/// The files in `messages` (newest first) that one of `addresses` sent: each attachment of Proton's listable kinds (a
/// picture in the text, a signature's logo, is not one), newest first, at most [`FILES_SHOWN`]. None that the lists
/// leave out.
pub fn files_of(messages: &[Message], addresses: &[String]) -> Vec<File> {
    let mut files = Vec::new();
    for message in messages {
        if left_out(message) || !among(addresses, message.sender.address.as_clear_text_str()) {
            continue;
        }
        let Some(id) = message.local_id.map(|id| id.as_u64()) else { continue };
        for attachment in &message.attachments_metadata {
            if attachment.disposition != Disposition::Attachment || !attachment.is_listable() || attachment.filename.trim().is_empty() {
                continue;
            }
            files.push(File { id, time: message.time.as_u64(), name: attachment.filename.trim().to_owned(), subject: message.subject.clone() });
            if files.len() == FILES_SHOWN {
                return files;
            }
        }
    }
    files
}

/// Who someone is for Often Interacting With: a contact (all their addresses one person), else their address.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Who {
    Contact(String),
    Address(String),
}

/// Often Interacting With from what was shared with the person (`met`, over every account): each one else on a thread
/// or an event counted once for it, the most shared first, then the most recently, then by name, those with
/// [`OFTEN_AT_LEAST`] or more, at most [`OFTEN_SHOWN`]. `person` are the person's addresses and `own` the person's own
/// (the accounts' and My Card's, as Proton compares them, [`crate::mail::canonical`]): neither is ever counted. A contact
/// in `entries` is named and opens their card; anyone else is their address and opens Mail's search for it.
pub fn often_of(met: &[Met], person: &[String], own: &HashSet<String>, entries: &[Entry]) -> Vec<Person> {
    let contact_of = |address: &str| entries.iter().find(|entry| entry.emails.iter().any(|email| email.trim().eq_ignore_ascii_case(address)));
    let mut counts: HashMap<Who, (usize, i64, String, Route)> = HashMap::new();
    let mut known: HashSet<&str> = HashSet::new();
    for one in met {
        if one.key.as_deref().is_some_and(|key| !known.insert(key)) {
            continue;
        }
        let mut seen: HashSet<Who> = HashSet::new();
        for address in &one.people {
            if among(person, address) || own.contains(&crate::mail::canonical(address)) {
                continue;
            }
            let (who, name, route) = match contact_of(address) {
                Some(entry) => {
                    let name = if entry.name.trim().is_empty() { address.clone() } else { entry.name.trim().to_owned() };
                    (Who::Contact(entry.key()), name, Route::ShowContact { card: entry.key(), edit: false })
                }
                None => (Who::Address(address.clone()), address.clone(), mail_search(address)),
            };
            if !seen.insert(who.clone()) {
                continue;
            }
            let kept = counts.entry(who).or_insert((0, i64::MIN, name, route));
            kept.0 += 1;
            kept.1 = kept.1.max(one.time);
        }
    }
    let mut found: Vec<(usize, i64, String, Route)> = counts.into_values().filter(|(count, ..)| *count >= OFTEN_AT_LEAST).collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then_with(|| a.2.to_lowercase().cmp(&b.2.to_lowercase())));
    found.truncate(OFTEN_SHOWN);
    let last = found.len();
    found
        .into_iter()
        .enumerate()
        .map(|(at, (_, _, name, route))| Person {
            name,
            after: match last - at {
                1 => "",
                2 => " and ",
                _ => ", ",
            },
            route,
        })
        .collect()
}

/// Mail's search for a person (Show Mail, Show All Mail, someone in Often Interacting With who is no contact): every
/// message with their address, as a card's Show Mail and Go To's `act:show-mail` search for it.
pub fn mail_search(address: &str) -> Route {
    Route::Search { query: cera_wire::views::SearchQuery { words: address.to_owned(), tokens: Vec::new() } }
}

/// The domain of an address, lowercase; none without one.
fn domain_of(address: &str) -> Option<String> {
    let (_, domain) = address.trim().rsplit_once('@')?;
    let domain = domain.trim().trim_end_matches('>').to_lowercase();
    (!domain.is_empty()).then_some(domain)
}

/// Also at Their Organisation: the domain of the first of the person's `addresses` that is not a free-mail one
/// ([`crate::senders::shared`]), and how many of `entries` (the list's contacts under All Contacts) other than theirs
/// have an address there; none with no such domain or nobody else.
pub fn organisation_of(addresses: &[String], entries: &[Entry]) -> Option<Organisation> {
    let domain = addresses.iter().filter_map(|address| domain_of(address)).find(|domain| !crate::senders::shared(domain))?;
    let others = entries
        .iter()
        .filter(|entry| !entry.emails.iter().any(|email| among(addresses, email)))
        .filter(|entry| entry.emails.iter().any(|email| domain_of(email).as_deref() == Some(domain.as_str())))
        .count();
    (others > 0).then(|| Organisation { words: organisation_words(others, &domain), find: format!("@{domain}") })
}

/// "3 other contacts at acme.example".
pub fn organisation_words(others: usize, domain: &str) -> String {
    if others == 1 { format!("1 other contact at {domain}") } else { format!("{others} other contacts at {domain}") }
}

/// The SQL that finds messages with one of `addresses` (lowercase) in one of `columns`, and its parameters.
fn involving(addresses: &[String], columns: &[&str]) -> (String, Vec<Box<dyn ToSql + Send>>) {
    let mut params: Vec<Box<dyn ToSql + Send>> = Vec::new();
    let mut any = Vec::new();
    for address in addresses {
        for column in columns {
            any.push(format!("instr(lower(messages.{column}), ?) > 0"));
            params.push(Box::new(format!("\"{address}\"")));
        }
    }
    (any.join(" OR "), params)
}

/// `addresses` trimmed and lowercase, the empty left out.
fn wanted(addresses: &[String]) -> Vec<String> {
    addresses.iter().map(|address| address.trim().to_lowercase()).filter(|address| !address.is_empty()).collect()
}

impl OpenAccount {
    /// The conversations in this account's store with one of `addresses` (from them, or to them on To or Cc), newest
    /// first, at most [`MAIL_SHOWN`] ([`recent_of`]). The store alone: no request to Proton.
    pub async fn recent_mail_with(&self, addresses: &[String]) -> Result<Vec<Recent>, MailError> {
        let wanted = wanted(addresses);
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let (any, params) = involving(&wanted, &["sender", "to_list", "cc_list"]);
        let query = format!("WHERE messages.deleted = 0 AND ({any}) ORDER BY messages.time DESC, messages.local_id DESC LIMIT {SCAN}");
        let tether = self.context().user_stash().connection();
        let messages = Message::find(&query, params, &tether).await.map_err(sdk)?;
        Ok(recent_of(messages, &wanted))
    }

    /// The threads in this account's store shared with one of `addresses` since `since` (Unix seconds), for Often
    /// Interacting With ([`threads_of`]). The store alone: no request to Proton.
    pub async fn threads_with(&self, addresses: &[String], since: i64) -> Result<Vec<Met>, MailError> {
        let wanted = wanted(addresses);
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let (any, params) = involving(&wanted, &["sender", "to_list", "cc_list"]);
        let since = since.max(0);
        let query = format!("WHERE messages.deleted = 0 AND messages.time >= {since} AND ({any}) ORDER BY messages.time DESC, messages.local_id DESC LIMIT {YEAR_SCAN}");
        let tether = self.context().user_stash().connection();
        let messages = Message::find(&query, params, &tether).await.map_err(sdk)?;
        Ok(threads_of(&messages, &wanted))
    }

    /// The files one of `addresses` sent, as this account's store holds their messages ([`files_of`]). The store alone:
    /// no request to Proton; a message whose attachments the store knows nothing of yet adds none.
    pub async fn files_from(&self, addresses: &[String]) -> Result<Vec<File>, MailError> {
        let wanted = wanted(addresses);
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let (any, params) = involving(&wanted, &["sender"]);
        let query = format!("WHERE messages.deleted = 0 AND messages.num_attachments > 0 AND ({any}) ORDER BY messages.time DESC, messages.local_id DESC LIMIT {FILES_SCAN}");
        let tether = self.context().user_stash().connection();
        let messages = Message::find(&query, params, &tether).await.map_err(sdk)?;
        Ok(files_of(&messages, &wanted))
    }

    /// The events with one of `addresses` over the past [`BACK_DAYS`] days that have ended by `now` ([`past_of`]): Recent
    /// Events' and what Often Interacting With counts. **No request to Proton**: what the calendars hold, as
    /// [`Self::held_events`] reads it.
    pub async fn past_with(&self, addresses: &[String], now: &Zoned) -> Result<(Vec<Upcoming>, Vec<Met>), MailError> {
        let wanted = wanted(addresses);
        if wanted.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let from = now.checked_sub(BACK_DAYS.days()).map_err(sdk)?.start_of_day().map_err(sdk)?;
        let (calendars, found) = self.held_events(&from, now).await?;
        Ok(past_of(&calendars, found, &wanted, now))
    }

    /// The events in this account's store with one of `addresses` on them, soonest first, at most [`EVENTS_SHOWN`],
    /// the next [`AHEAD_DAYS`] days from `now` ([`upcoming_of`]). **No request to Proton**: what the calendars hold,
    /// as [`Self::held_events`] reads it.
    pub async fn upcoming_with(&self, addresses: &[String], now: &Zoned) -> Result<Vec<Upcoming>, MailError> {
        let wanted = wanted(addresses);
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
    let mut rows = Vec::new();
    for (_, _, account) in accounts {
        rows.extend(account.contacts().await.unwrap_or_default());
    }
    addresses_among(&rows, seeds)
}

/// [`addresses_of`] over contacts already read.
fn addresses_among(rows: &[crate::contacts::ContactRow], seeds: &[String]) -> Vec<String> {
    fn add(found: &mut Vec<String>, address: &str) {
        let address = address.trim().to_lowercase();
        if !address.is_empty() && !found.contains(&address) {
            found.push(address);
        }
    }
    let mut found: Vec<String> = Vec::new();
    seeds.iter().for_each(|seed| add(&mut found, seed));
    let wanted: Vec<String> = found.clone();
    for contact in rows {
        if contact.emails.iter().any(|email| among(&wanted, email)) {
            contact.emails.iter().for_each(|email| add(&mut found, email));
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
    /// An event's UID: the same event held by two accounts is drawn once.
    same: Option<String>,
}

impl Line {
    /// A line made of its words and where it opens; its place among lines of other accounts is [`read`]'s to decide.
    pub fn new(title: impl Into<String>, detail: impl Into<String>, spoken: impl Into<String>, unread: bool, route: Route) -> Self {
        Self { title: title.into(), detail: detail.into(), spoken: spoken.into(), unread, route, order: (0, 0), same: None }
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

/// One person of Often Interacting With: their name (a contact's) or address, what follows it on the line (", ",
/// " and ", nothing), and where it opens (their card, or Mail's search for an address).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub after: &'static str,
    pub route: Route,
}

/// Also at Their Organisation's line: what it says, and the search that lists them in Contacts' list ("@acme.example").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Organisation {
    pub words: String,
    pub find: String,
}

/// Every list of the person, merged over the open accounts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub mail: Vec<Line>,
    pub events: Vec<Line>,
    /// Recent Events.
    pub past: Vec<Line>,
    /// Files From Them.
    pub files: Vec<Line>,
    /// Often Interacting With; none leaves the line out.
    pub often: Vec<Person>,
    /// Also at Their Organisation; none leaves the line out.
    pub organisation: Option<Organisation>,
    /// The card is the person's own (My Card): the card shows no history (docs/design/contact-card.md).
    pub mine: bool,
}

impl Lists {
    /// The two sections in the order drawn, Recent Mail first; `show_all` where the window serves Show All Mail.
    pub fn sections(&self, show_all: bool) -> [Section; 2] {
        [
            Section { title: RECENT_MAIL, lines: self.mail.clone(), empty: NO_MAIL, show_all: show_all.then_some(SHOW_ALL_MAIL) },
            Section { title: UPCOMING_EVENTS, lines: self.events.clone(), empty: NO_EVENTS, show_all: None },
        ]
    }

    /// The card's lists after those two: Recent Events, then Files From Them, each always there.
    pub fn more(&self) -> [Section; 2] {
        [
            Section { title: RECENT_EVENTS, lines: self.past.clone(), empty: NO_PAST, show_all: None },
            Section { title: FILES_FROM_THEM, lines: self.files.clone(), empty: NO_FILES, show_all: None },
        ]
    }

    /// Often Interacting With's line as read aloud: the names as the line writes them.
    pub fn often_spoken(&self) -> String {
        self.often.iter().map(|person| format!("{}{}", person.name, person.after)).collect()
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
        same: None,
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
        same: event.uid.clone(),
    }
}

/// An event in two accounts' calendars (the organiser's and a guest's copy) is one line: the first of `lines` with its UID.
fn once_each(lines: &mut Vec<Line>) {
    let mut seen = HashSet::new();
    lines.retain(|line| line.same.as_ref().is_none_or(|uid| seen.insert(uid.clone())));
}

/// A file's line: its name, then the message's subject and when it came.
fn file_line(user_id: &str, place: usize, file: &File, now: &Zoned, clock: &dyn Fn(&Zoned) -> String) -> Line {
    let when = crate::mail_window::row_time(file.time, now, clock);
    let subject = if file.subject.trim().is_empty() { crate::mail_window::NO_SUBJECT.to_owned() } else { file.subject.trim().to_owned() };
    Line {
        detail: format!("{subject} \u{b7} {when}"),
        spoken: format!("{}, {subject}, {when}", file.name),
        title: file.name.clone(),
        unread: false,
        route: Route::Message { account: user_id.to_owned(), id: file.id },
        order: (i64::try_from(file.time).unwrap_or(i64::MAX), place),
        same: None,
    }
}

/// Reads Recent Mail and Upcoming Events for the person whose addresses are `seeds` from the stores of `accounts` (an
/// account's user ID, its label where several are open, the account): each account's own, merged by time, the words in
/// the platform's `clock` (`now`'s zone). What the person pane shows. An account that cannot be read leaves the others.
/// Asks Proton nothing.
pub async fn read(accounts: &[Labelled], seeds: &[String], now: &Zoned, clock: &(dyn Fn(&Zoned) -> String + Sync), names: &DateNames) -> Lists {
    read_lists(accounts, seeds, now, clock, names, false).await
}

/// [`read`] and the person's history, for the contact card: Recent Events, Files From Them, Often Interacting With and
/// Also at Their Organisation; none of it, nor the two lists, for the person's own card ([`Lists::mine`]). Asks Proton
/// nothing.
pub async fn read_card(accounts: &[Labelled], seeds: &[String], now: &Zoned, clock: &(dyn Fn(&Zoned) -> String + Sync), names: &DateNames) -> Lists {
    read_lists(accounts, seeds, now, clock, names, true).await
}

async fn read_lists(accounts: &[Labelled], seeds: &[String], now: &Zoned, clock: &(dyn Fn(&Zoned) -> String + Sync), names: &DateNames, history: bool) -> Lists {
    // Every account's contacts and own addresses, once.
    let mut sources: Vec<Source> = Vec::new();
    let mut own: HashSet<String> = HashSet::new();
    for (user_id, label, account) in accounts {
        let rows = account.contacts().await.unwrap_or_default();
        if history {
            own.extend(account.own_addresses().await.unwrap_or_default());
        }
        sources.push(Source { user_id: user_id.clone(), label: label.clone().unwrap_or_default(), rows, follows: account.in_area_of() });
    }
    let rows: Vec<crate::contacts::ContactRow> = sources.iter().flat_map(|source| source.rows.iter().cloned()).collect();
    let addresses = addresses_among(&rows, seeds);
    if history && crate::contacts::is_mine(&addresses, &own) {
        return Lists { mine: true, ..Lists::default() };
    }
    let mut lists = Lists::default();
    let mut met: Vec<Met> = Vec::new();
    let since = now.checked_sub(BACK_DAYS.days()).map_or(0, |since| since.timestamp().as_second());
    for (place, (user_id, label, account)) in accounts.iter().enumerate() {
        match account.recent_mail_with(&addresses).await {
            Ok(found) => lists.mail.extend(found.iter().map(|recent| mail_line(user_id, place, recent, now, clock))),
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's recent mail could not be read"),
        }
        match account.upcoming_with(&addresses, now).await {
            Ok(found) => lists.events.extend(found.iter().map(|event| event_line(user_id, label.as_deref(), place, event, now, clock, names))),
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's upcoming events could not be read"),
        }
        if !history {
            continue;
        }
        match account.past_with(&addresses, now).await {
            Ok((past, shared)) => {
                lists.past.extend(past.iter().map(|event| event_line(user_id, label.as_deref(), place, event, now, clock, names)));
                met.extend(shared);
            }
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's recent events could not be read"),
        }
        match account.threads_with(&addresses, since).await {
            Ok(shared) => met.extend(shared),
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's shared threads could not be read"),
        }
        match account.files_from(&addresses).await {
            Ok(found) => lists.files.extend(found.iter().map(|file| file_line(user_id, place, file, now, clock))),
            Err(error) => tracing::warn!(%error, account = %user_id, "an account's files could not be read"),
        }
    }
    // Newest mail, event ended and file first, the soonest event first; equal times keep the accounts' order.
    let newest = |a: &Line, b: &Line| b.order.0.cmp(&a.order.0).then(a.order.1.cmp(&b.order.1));
    lists.mail.sort_by(newest);
    lists.past.sort_by(newest);
    lists.files.sort_by(newest);
    lists.events.sort_by_key(|line| line.order);
    once_each(&mut lists.events);
    once_each(&mut lists.past);
    lists.mail.truncate(MAIL_SHOWN);
    lists.events.truncate(EVENTS_SHOWN);
    lists.past.truncate(PAST_SHOWN);
    lists.files.truncate(FILES_SHOWN);
    if history {
        // The list's contacts under All Contacts (a follower's own are apart), as Contacts' list shows them.
        let apart = crate::contacts::apart(&sources);
        let entries: Vec<Entry> = crate::contacts::merge(&sources).into_iter().filter(|entry| !apart.contains(&entry.user_id)).collect();
        // The person's own addresses: the accounts', and every address on their own card.
        let mut left_out = own.clone();
        for entry in entries.iter().filter(|entry| crate::contacts::is_mine(&entry.emails, &own)) {
            left_out.extend(entry.emails.iter().map(|email| crate::mail::canonical(email)));
        }
        lists.often = often_of(&met, &addresses, &left_out, &entries);
        lists.organisation = organisation_of(&addresses, &entries);
    }
    lists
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

    fn ago(days: i64, hour: i8) -> String {
        let day = zoned(NOW).checked_sub(jiff::Span::new().days(days)).expect("a day").date();
        format!("{}T{hour:02}:00:00+00:00[UTC]", day)
    }

    /// Recent Events: the events with the person that have ended, newest first, a series once at its last occurrence,
    /// never cancelled, declined by the account or by the person, nor one not over yet.
    #[test]
    fn recent_events_are_the_ended_ones_newest_first_a_series_once() {
        let now = zoned(NOW);
        let no = |mut event: EventOccurrence, whose: &str| {
            if whose == "mine" {
                event.invited = Some(Invited { answer: Some(Answer::No) });
            } else {
                event.attendees.iter_mut().filter(|attendee| attendee.person.email == whose).for_each(|attendee| attendee.answer = Some(Answer::No));
            }
            event
        };
        let mut cancelled = event("cancelled", &ago(1, 9), "ann@example.org", &[]);
        cancelled.cancelled = true;
        let found = vec![
            event("weekly", &ago(14, 9), "ann@example.org", &["me@proton.test"]),
            event("weekly", &ago(7, 9), "ann@example.org", &["me@proton.test"]),
            event("old", &ago(30, 9), "me@proton.test", &["ann@example.org"]),
            event("older", &ago(60, 9), "me@proton.test", &["ann@example.org"]),
            event("lunch", &ago(2, 12), "me@proton.test", &["ann@example.org"]),
            event("later-today", "2027-01-04T15:00:00+00:00[UTC]", "ann@example.org", &[]),
            event("not-hers", &ago(1, 9), "bob@example.org", &["me@proton.test"]),
            cancelled,
            no(event("i-declined", &ago(1, 10), "ann@example.org", &[]), "mine"),
            no(event("she-declined", &ago(1, 11), "me@proton.test", &["ann@example.org"]), "ann@example.org"),
        ];
        let (past, met) = past_of(&[calendar("cal", "Work")], found, &ann(), &now);
        assert_eq!(ids(&past), ["lunch", "weekly", "old"], "three, newest first");
        assert_eq!(past[1].start, zoned(&ago(7, 9)).timestamp().as_second(), "a series at its last occurrence ended");
        assert_eq!(met.len(), 4, "each event once for Often Interacting With: {met:?}");
    }

    /// An event of more than ten people is not counted for Often Interacting With, and one who declined is left off it.
    #[test]
    fn a_big_event_is_not_counted_and_a_decline_is_left_off() {
        let now = zoned(NOW);
        let crowd: Vec<String> = (0..10).map(|n| format!("p{n}@example.org")).collect();
        let crowd: Vec<&str> = crowd.iter().map(String::as_str).collect();
        let mut small = event("small", &ago(3, 9), "ann@example.org", &["bob@example.org", "cy@example.org"]);
        small.attendees[1].answer = Some(Answer::No);
        let found = vec![event("big", &ago(2, 9), "ann@example.org", &crowd), small];
        let (past, met) = past_of(&[calendar("cal", "Work")], found, &ann(), &now);
        assert_eq!(ids(&past), ["big", "small"], "both are recent events");
        assert_eq!(met, [Met { time: zoned(&ago(3, 9)).timestamp().as_second(), people: vec!["ann@example.org".into(), "bob@example.org".into()], key: None }]);
    }

    fn entry(id: u64, name: &str, emails: &[&str]) -> Entry {
        Entry { user_id: "u".into(), id, name: name.into(), emails: emails.iter().map(|email| (*email).to_owned()).collect(), whose: None }
    }

    fn met(time: i64, people: &[&str]) -> Met {
        Met { time, people: people.iter().map(|person| (*person).to_owned()).collect(), key: None }
    }

    /// Often Interacting With: two or more shared, the most first, then the most recent; a contact's addresses are one
    /// person, named by the card and opening it; anyone else by address, opening Mail's search; never the person nor
    /// the person's own addresses.
    #[test]
    fn often_interacting_with_counts_two_or_more_and_leaves_out_the_person_and_yourself() {
        let own: HashSet<String> = [crate::mail::canonical("me@proton.test")].into_iter().collect();
        let entries = [entry(2, "Bob Smith", &["bob@example.org", "bob@work.test"]), entry(3, "", &["dan@example.org"])];
        let shared = [
            met(10, &["ann@example.org", "me@proton.test", "bob@example.org", "carl@example.org"]),
            met(20, &["ann@example.org", "bob@work.test", "carl@example.org", "dan@example.org"]),
            met(30, &["ann@example.org", "bob@example.org", "bob@work.test", "dan@example.org", "eve@example.org"]),
            met(40, &["ann@example.org", "me@proton.test", "eve@example.org", "fay@example.org"]),
            met(5, &["ann@example.org", "fay@example.org"]),
        ];
        let people = often_of(&shared, &ann(), &own, &entries);
        let named: Vec<(&str, &str)> = people.iter().map(|person| (person.name.as_str(), person.after)).collect();
        assert_eq!(named, [("Bob Smith", ", "), ("eve@example.org", " and "), ("fay@example.org", "")], "Bob 3; then two each, the most recent first, then by name");
        assert_eq!(people[0].route, Route::ShowContact { card: "u/2".into(), edit: false });
        assert_eq!(people[1].route, mail_search("eve@example.org"));
        assert!(often_of(&shared[..1], &ann(), &own, &entries).is_empty(), "once is not often");
        let two = often_of(&shared[..2], &ann(), &own, &entries);
        assert_eq!(two.iter().map(|person| (person.name.as_str(), person.after)).collect::<Vec<_>>(), [("Bob Smith", " and "), ("carl@example.org", "")]);
        let lists = Lists { often: two, ..Lists::default() };
        assert_eq!(lists.often_spoken(), "Bob Smith and carl@example.org");
        // The same event in two accounts' calendars (the organiser's and a guest's copy) is counted once.
        let copy = |time| Met { key: Some("event-uid".into()), ..met(time, &["ann@example.org", "gus@example.org"]) };
        assert!(often_of(&[copy(1), copy(1)], &ann(), &own, &entries).is_empty(), "one event held twice is not two");
    }

    /// Also at Their Organisation: the others with an address at the person's company domain; a free-mail domain never.
    #[test]
    fn also_at_their_organisation_counts_the_others_on_a_company_domain() {
        let entries = [
            entry(1, "Ann", &["ann@gmail.com", "ann@acme.example"]),
            entry(2, "Bob", &["bob@acme.example"]),
            entry(3, "Cy", &["cy@acme.example.net"]),
            entry(4, "Di", &["di@gmail.com"]),
        ];
        let person = vec!["ann@gmail.com".to_owned(), "ann@acme.example".to_owned()];
        assert_eq!(organisation_of(&person, &entries), Some(Organisation { words: "1 other contact at acme.example".into(), find: "@acme.example".into() }));
        assert_eq!(organisation_of(&["di@gmail.com".to_owned()], &entries), None, "free mail is no organisation");
        assert_eq!(organisation_of(&["zed@nowhere.example".to_owned()], &entries), None, "nobody else there");
        assert_eq!(organisation_words(3, "acme.example"), "3 other contacts at acme.example");
    }

    /// The same event held by two accounts is one line, the first account's; events with no UID are each their own.
    #[test]
    fn an_event_two_accounts_hold_is_one_line() {
        let now = zoned(NOW);
        let clock = |at: &Zoned| at.strftime("%H:%M").to_string();
        let mut with_uid = event("a", &ago(2, 9), "ann@example.org", &[]);
        with_uid.uid = Some("uid-1".into());
        let (past, _) = past_of(&[calendar("cal", "Work")], vec![with_uid, event("b", &ago(3, 9), "ann@example.org", &[])], &ann(), &now);
        let mut lines: Vec<Line> = Vec::new();
        for (place, user) in ["u1", "u2"].into_iter().enumerate() {
            lines.extend(past.iter().map(|event| event_line(user, None, place, event, &now, &clock, &DateNames::default())));
        }
        lines.sort_by(|a, b| b.order.0.cmp(&a.order.0).then(a.order.1.cmp(&b.order.1)));
        once_each(&mut lines);
        let owners: Vec<(&str, &str)> = lines
            .iter()
            .map(|line| match &line.route {
                Route::Event { account, .. } => (line.title.as_str(), account.as_str()),
                _ => (line.title.as_str(), ""),
            })
            .collect();
        assert_eq!(owners, [("Event a", "u1"), ("Event b", "u1"), ("Event b", "u2")]);
    }

    /// The card's lists after Recent Mail and Upcoming Events are always both, saying when they are empty.
    #[test]
    fn the_history_lists_are_always_both_and_say_when_empty() {
        let [past, files] = Lists::default().more();
        assert_eq!((past.title, past.empty), (RECENT_EVENTS, NO_PAST));
        assert_eq!((files.title, files.empty), (FILES_FROM_THEM, NO_FILES));
    }
}
