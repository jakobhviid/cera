//! The desktop's own search (DESIGN.md, "The desktop's integration"): GNOME Shell's overview, KRunner, later
//! Spotlight. Contacts by name and address, events by title, messages by subject and sender, never by what a message
//! says, [`SHOWN`] rows at most, answered by the running app from each account's store alone: nothing here asks
//! Proton, whatever is typed (ARCHITECTURE.md, "Using the SDK": a window reads the store only, and so does the
//! desktop).
//!
//! What is searched is gathered once per search ([`OpenAccount::desktop_items`]) and matched as each letter comes
//! ([`matches`]): every word typed must begin a word of the row (its title, its address or sender), so "anna ber"
//! finds Anna Berg and "budget" a message titled "Q3 budget". Contacts come first, then events (the soonest still to
//! come, then the latest past), then messages (the newest), and among them those whose title holds every word.
//! Each row has an ID that says what it opens ([`Opens`]), so the platform's provider needs nothing kept to act on a
//! click.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::calendar::shown::Shown;
use crate::core::OpenAccount;
use crate::mail::MailError;
use crate::pickers::fold_name;

/// The most rows the desktop is given (DESIGN.md: five).
pub const SHOWN: usize = 5;

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Contact,
    Event,
    Message,
}

/// What a row opens when the person picks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The Contacts window at the contact with this address (Show Contact), or the window alone for one without.
    Contact { address: Option<String> },
    /// The Calendar window at the occurrence starting at `start` (seconds; an all-day one's first day at its
    /// start), its popover open.
    Event { user_id: String, calendar_id: String, event_id: String, start: i64, all_day: bool },
    /// The message in the Mail window.
    Message { user_id: String, id: u64 },
}

impl Opens {
    /// The row's ID for the desktop, read back by [`Opens::read`].
    pub fn id(&self) -> String {
        match self {
            Opens::Contact { address } => format!("contact\t{}", address.as_deref().unwrap_or("")),
            Opens::Event { user_id, calendar_id, event_id, start, all_day } => {
                format!("event\t{user_id}\t{calendar_id}\t{event_id}\t{start}\t{}", u8::from(*all_day))
            }
            Opens::Message { user_id, id } => format!("message\t{user_id}\t{id}"),
        }
    }

    /// What the row of `id` opens; none for an ID Cera did not give.
    pub fn read(id: &str) -> Option<Self> {
        let parts: Vec<&str> = id.split('\t').collect();
        match parts.as_slice() {
            ["contact", address] => Some(Opens::Contact { address: (!address.is_empty()).then(|| (*address).to_owned()) }),
            ["event", user_id, calendar_id, event_id, start, all_day] => Some(Opens::Event {
                user_id: (*user_id).to_owned(),
                calendar_id: (*calendar_id).to_owned(),
                event_id: (*event_id).to_owned(),
                start: start.parse().ok()?,
                all_day: *all_day == "1",
            }),
            ["message", user_id, id] => Some(Opens::Message { user_id: (*user_id).to_owned(), id: id.parse().ok()? }),
            _ => None,
        }
    }
}

/// One thing the desktop's search can find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub opens: Opens,
    /// The row's first line: a contact's name, an event's title, a message's subject.
    pub title: String,
    /// The second line's own part: a contact's address, a message's sender; an event's is its time, which the
    /// platform says in its own clock's words from `at`.
    pub detail: String,
    /// An event's start or a message's time, in seconds; none for a contact.
    pub at: Option<i64>,
    pub all_day: bool,
    /// The account's user ID, for its label with two or more.
    pub user_id: String,
    title_words: Vec<String>,
    other_words: Vec<String>,
}

impl Item {
    fn new(kind: Kind, opens: Opens, title: String, detail: String, matched: &[&str], user_id: &str) -> Self {
        Item {
            kind,
            opens,
            title_words: words(&title),
            other_words: matched.iter().flat_map(|text| words(text)).collect(),
            title,
            detail,
            at: None,
            all_day: false,
            user_id: user_id.to_owned(),
        }
    }
}

/// The words a text is matched by, folded: each word, and an address whole and in its parts ("anna@example.com",
/// "anna", "example", "com").
fn words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || ",;:()[]<>\"'«»“”‘’!?".contains(c)) {
        let word = fold_name(word);
        if word.is_empty() {
            continue;
        }
        if word.contains(['@', '.', '-', '_']) {
            found.extend(word.split(['@', '.', '-', '_']).filter(|part| !part.is_empty()).map(str::to_owned));
        }
        found.push(word);
    }
    found
}

/// The rows for the words typed (`terms`, as the desktop splits them), [`SHOWN`] at most, in order (the module's
/// text); `now` orders events, the soonest to come first.
pub fn matches(items: &[Item], terms: &[String], now: Timestamp) -> Vec<Item> {
    let terms: Vec<String> = terms.iter().map(|term| fold_name(term)).filter(|term| !term.is_empty()).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let starts = |words: &[String], term: &str| words.iter().any(|word| word.starts_with(term));
    let mut found: Vec<(bool, &Item)> = items
        .iter()
        .filter(|item| terms.iter().all(|term| starts(&item.title_words, term) || starts(&item.other_words, term)))
        .map(|item| (terms.iter().all(|term| starts(&item.title_words, term)), item))
        .collect();
    let now = now.as_second();
    found.sort_by_key(|(in_title, item)| {
        let when = match (item.kind, item.at) {
            // Events: those to come, soonest first, then the past, latest first.
            (Kind::Event, Some(at)) if at >= now => (0, at - now),
            (Kind::Event, Some(at)) => (1, now - at),
            // Messages: the newest first.
            (_, Some(at)) => (0, -at),
            (_, None) => (0, 0),
        };
        (item.kind, !*in_title, when, item.title.to_lowercase())
    });
    found.into_iter().take(SHOWN).map(|(_, item)| item.clone()).collect()
}

/// The words a runner that is given one string for the whole query (KRunner's `Match`) is searched by: the query split
/// at whitespace.
pub fn terms_of(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_owned).collect()
}

/// The rows for a query as one string, as [`matches`] gives them for its words.
pub fn matches_query(items: &[Item], query: &str, now: Timestamp) -> Vec<Item> {
    matches(items, &terms_of(query), now)
}

/// How many of the newest messages of each account the desktop searches: those the store keeps, as the search
/// field's suggestions do ([`crate::finding::GATHERED`]).
pub const MESSAGES_SEARCHED: usize = crate::finding::GATHERED;

impl OpenAccount {
    /// What the desktop's search can find in the account, from its store alone: its contacts, each event of its shown
    /// calendars once (its next occurrence not over by `now`, else its last), and its newest messages (not drafts).
    /// Nothing is asked of Proton; an account whose calendars no window has listed yet gives no events. A message's
    /// sender is named by the card's name where their address is on one of `names`' cards (`crate::card_names`).
    pub async fn desktop_items(&self, shown: &Shown, zone: &TimeZone, now: Timestamp, names: &crate::card_names::CardNames) -> Result<Vec<Item>, MailError> {
        let user_id = self.user_id.as_str();
        let mut items = Vec::new();
        for contact in self.contacts().await? {
            let address = contact.emails.first().cloned();
            let title = if contact.name.trim().is_empty() { address.clone().unwrap_or_default() } else { contact.name.clone() };
            let addresses: Vec<&str> = contact.emails.iter().map(String::as_str).collect();
            items.push(Item::new(
                Kind::Contact,
                Opens::Contact { address: address.clone() },
                title,
                address.unwrap_or_default(),
                &addresses,
                user_id,
            ));
        }
        let calendars: Vec<_> =
            self.kept_calendars().await.into_iter().filter(|calendar| shown.is_shown(user_id, calendar)).collect();
        if !calendars.is_empty() {
            let loaded = self.loaded_occurrences(&calendars, zone).await?;
            // Each event's occurrence kept, and whether it is over.
            let mut events: std::collections::HashMap<(String, String), (bool, Item)> = std::collections::HashMap::new();
            for found in loaded.occurrences {
                let (start, end, all_day) = match &found.occurrence.when {
                    cera_calendar::recurrence::When::Timed { start, end } => {
                        (start.timestamp().as_second(), end.timestamp().as_second(), false)
                    }
                    cera_calendar::recurrence::When::AllDay { first, last } => {
                        let at = |day: jiff::civil::Date| day.to_zoned(zone.clone()).map_or(0, |at| at.timestamp().as_second());
                        (at(*first), at(last.tomorrow().unwrap_or(*last)), true)
                    }
                };
                if found.summary.trim().is_empty() {
                    continue;
                }
                let key = (found.calendar_id.clone(), found.event_id.clone());
                // Its next occurrence not over, else its last: the occurrences come in order of their starts, so the
                // first not over is kept, and before it each later one.
                let over = end <= now.as_second();
                if events.get(&key).is_some_and(|(kept_over, _)| !kept_over) {
                    continue;
                }
                let mut item = Item::new(
                    Kind::Event,
                    Opens::Event {
                        user_id: user_id.to_owned(),
                        calendar_id: found.calendar_id.clone(),
                        event_id: found.event_id.clone(),
                        start,
                        all_day,
                    },
                    found.summary.clone(),
                    found.location.clone().unwrap_or_default(),
                    &[found.location.as_deref().unwrap_or("")],
                    user_id,
                );
                // Ordered by start; one not over counts as to come.
                item.at = Some(if over { start } else { start.max(now.as_second()) });
                item.all_day = all_day;
                events.insert(key, (over, item));
            }
            items.extend(events.into_values().map(|(_, item)| item));
        }
        for found in self.gather(None).await?.messages {
            let message = found.row;
            if message.draft || message.subject.trim().is_empty() {
                continue;
            }
            let named = names.senders(Some(user_id), &message);
            let sender = if named.is_empty() { message.from.clone() } else { named.clone() };
            let mut item = Item::new(
                Kind::Message,
                Opens::Message { user_id: user_id.to_owned(), id: message.id },
                message.subject.clone(),
                sender,
                &[message.from_name.as_str(), named.as_str(), message.from.as_str()],
                user_id,
            );
            item.at = Some(i64::try_from(message.time).unwrap_or(i64::MAX));
            items.push(item);
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(name: &str, address: &str) -> Item {
        Item::new(Kind::Contact, Opens::Contact { address: Some(address.to_owned()) }, name.to_owned(), address.to_owned(), &[address], "u")
    }

    fn message(subject: &str, sender: &str, at: i64) -> Item {
        let mut item =
            Item::new(Kind::Message, Opens::Message { user_id: "u".into(), id: at as u64 }, subject.to_owned(), sender.to_owned(), &[sender], "u");
        item.at = Some(at);
        item
    }

    fn event(title: &str, at: i64) -> Item {
        let opens = Opens::Event { user_id: "u".into(), calendar_id: "c".into(), event_id: title.into(), start: at, all_day: false };
        let mut item = Item::new(Kind::Event, opens, title.to_owned(), String::new(), &[], "u");
        item.at = Some(at);
        item
    }

    fn titles(found: &[Item]) -> Vec<&str> {
        found.iter().map(|item| item.title.as_str()).collect()
    }

    fn terms(typed: &str) -> Vec<String> {
        typed.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn every_word_typed_begins_a_word_of_the_row() {
        let items = vec![
            contact("Anna Berg", "anna@example.com"),
            contact("Bert Andersen", "bert@example.com"),
            message("Q3 budget", "Anna Berg", 100),
            message("Lunch", "anna@example.com", 200),
        ];
        let now = Timestamp::from_second(1_000).unwrap();
        assert_eq!(titles(&matches(&items, &terms("anna ber"), now)), ["Anna Berg", "Q3 budget"]);
        assert_eq!(titles(&matches(&items, &terms("budg"), now)), ["Q3 budget"]);
        // An address is matched whole and by its parts; never a word's middle.
        assert_eq!(titles(&matches(&items, &terms("example"), now)), ["Anna Berg", "Bert Andersen", "Lunch"]);
        assert_eq!(titles(&matches(&items, &terms("anna@ex"), now)), ["Anna Berg", "Lunch"]);
        assert!(matches(&items, &terms("udget"), now).is_empty());
        assert!(matches(&items, &[], now).is_empty());
    }

    #[test]
    fn contacts_then_events_soonest_then_messages_newest_five_at_most() {
        let now = Timestamp::from_second(10_000).unwrap();
        let items = vec![
            message("Design review notes", "Anna", 9_000),
            message("Design review agenda", "Anna", 9_500),
            event("Design review", 20_000),
            event("Design review (old)", 5_000),
            event("Design review soon", 12_000),
            contact("Design Team", "design@example.com"),
            message("Design again", "Anna", 1_000),
        ];
        assert_eq!(
            titles(&matches(&items, &terms("design"), now)),
            ["Design Team", "Design review soon", "Design review", "Design review (old)", "Design review agenda"]
        );
    }

    #[test]
    fn a_rows_id_says_what_it_opens() {
        for opens in [
            Opens::Contact { address: Some("anna@example.com".into()) },
            Opens::Contact { address: None },
            Opens::Event { user_id: "u-1".into(), calendar_id: "c==".into(), event_id: "e-_1".into(), start: -5, all_day: true },
            Opens::Message { user_id: "u-1".into(), id: 42 },
        ] {
            assert_eq!(Opens::read(&opens.id()), Some(opens));
        }
        assert_eq!(Opens::read("something else"), None);
    }
}
