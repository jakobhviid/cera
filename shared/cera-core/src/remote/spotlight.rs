//! Spotlight, opt-in and off by default (docs/design/mac.md, 3; DESIGN.md, "The desktop's integration"): the core
//! process writes what the person chose into the Mac's search index, a kind at a time, and takes it all out again when
//! the kind is turned off. The index lives outside Cera's encrypted store, so nothing goes into it unasked: Settings,
//! Privacy and Security has a switch each for contacts (name and address), events (title, day and place) and
//! messages (subject and sender), and **never a message's text**.
//!
//! **Nothing here asks Proton:** what is written is gathered from each open account's store alone
//! ([`OpenAccount::desktop_items`], the gathering GNOME's search provider and KRunner's runner use), and the same
//! words are never read again from the network for the index (`tests/core/guard.rs`,
//! `the_spotlight_index_is_made_from_the_store_alone`). A fresh index is made when a switch changes, when an account
//! comes or goes, and every [`EVERY`] while a kind is on, so a message that arrived shows there within minutes without
//! the event loop knowing Spotlight exists.
//!
//! Each [`Entry`]'s id says what a click opens ([`route_of`]), so the platform keeps nothing to act on one: the same
//! way the desktop search's rows are read back on GNOME.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_wire::hello::App;
use cera_wire::messages::Route;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::sync::watch;

use super::{Clock, Served};
use crate::calendar::shown::Shown;
use crate::card_names::CardNames;
use crate::core::OpenAccount;
use crate::desktop_search::{Kind, Opens};
use crate::preferences::Preferences;

/// How often the index is made again while a kind is on, whatever changed or did not.
pub const EVERY: Duration = Duration::from_secs(5 * 60);

/// How often the settings' file is read for a switch changed in an app. The file is read, not asked of anyone.
pub const LOOK: Duration = Duration::from_secs(10);

/// What the index holds of one thing: the words the person sees in Spotlight's result, and what a click opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What a click opens, as [`route_of`] reads it back.
    pub id: String,
    pub kind: Kind,
    /// A contact's name, an event's title, a message's subject.
    pub title: String,
    /// The second line: a contact's address, an event's day, time and place, a message's sender and day; with two or
    /// more accounts, the account's label after it.
    pub detail: String,
    /// An event's start or a message's time, in seconds; none for a contact.
    pub at: Option<i64>,
    pub all_day: bool,
}

/// The Mac's search index, as the platform keeps it (Core Spotlight through `cera-bridge`). Called on the core's
/// threads, which may wait.
pub trait Index: Send + Sync {
    /// Everything indexed of `kind` becomes `entries`: what is no longer among them goes.
    fn replace(&self, kind: Kind, entries: Vec<Entry>);
    /// Everything indexed of `kind` goes, as it was turned off.
    fn remove(&self, kind: Kind);
}

/// The kinds the person chose, from Cera's settings.
pub fn chosen(preferences: &Preferences) -> [(Kind, bool); 3] {
    [
        (Kind::Contact, preferences.spotlight_contacts),
        (Kind::Event, preferences.spotlight_events),
        (Kind::Message, preferences.spotlight_messages),
    ]
}

/// The app and place a click on the entry `id` opens, from the id alone; none for an id Cera did not give.
pub fn route_of(id: &str) -> Option<(App, Route)> {
    if let Some(card) = id.strip_prefix("card\t") {
        return Some((App::Contacts, Route::ShowContact { card: card.to_owned(), edit: false }));
    }
    match Opens::read(id)? {
        Opens::Event { user_id, calendar_id, event_id, start, all_day } => {
            Some((App::Calendar, Route::Event { account: user_id, calendar: calendar_id, event: event_id, start, all_day }))
        }
        // The message wherever it is kept, as a search's row opens it (Spotlight finds mail of every place).
        Opens::Message { user_id, id } => Some((App::Mail, Route::Found { key: super::search::found_key(&user_id, id) })),
        // A contact without a card of its own to open: Contacts' window alone.
        Opens::Contact { .. } => Some((App::Contacts, Route::Present)),
    }
}

/// The index's entries of the kinds in `want`, from the accounts' stores alone: each account's contacts, the events of
/// its shown calendars and its newest messages, in the words the desktop's search gives them. `labels` names each
/// account where there are two or more.
pub async fn gather(accounts: &[(String, String, Arc<OpenAccount>)], want: [(Kind, bool); 3], shown: &Shown, zone: &TimeZone, now: Timestamp, clock: &Clock) -> Vec<Entry> {
    let wants = |kind: Kind| want.iter().any(|(wanted, on)| *wanted == kind && *on);
    let several = accounts.len() > 1;
    let opens: Vec<&OpenAccount> = accounts.iter().map(|(_, _, open)| open.as_ref()).collect();
    let names = if wants(Kind::Message) { CardNames::read(&opens).await } else { CardNames::default() };
    let mut entries = Vec::new();
    for (user_id, label, open) in accounts {
        let whose = |detail: String| if several && !label.is_empty() { join(&detail, label) } else { detail };
        if wants(Kind::Contact) {
            match open.contacts().await {
                Ok(contacts) => {
                    for contact in contacts {
                        let address = contact.emails.first().cloned().unwrap_or_default();
                        let title = if contact.name.trim().is_empty() { address.clone() } else { contact.name.clone() };
                        if title.trim().is_empty() {
                            continue;
                        }
                        entries.push(Entry {
                            id: format!("card\t{user_id}/{}", contact.id),
                            kind: Kind::Contact,
                            title,
                            detail: whose(address),
                            at: None,
                            all_day: false,
                        });
                    }
                }
                Err(error) => tracing::info!(%error, "an account's contacts for Spotlight could not be read"),
            }
        }
        if wants(Kind::Event) || wants(Kind::Message) {
            match open.desktop_items(shown, zone, now, &names).await {
                Ok(items) => {
                    for item in items {
                        match item.kind {
                            Kind::Event if wants(Kind::Event) => entries.push(Entry {
                                id: item.opens.id(),
                                kind: Kind::Event,
                                title: item.title.clone(),
                                detail: whose(event_words(&item.detail, item.at, item.all_day, zone, clock)),
                                at: item.at,
                                all_day: item.all_day,
                            }),
                            Kind::Message if wants(Kind::Message) => entries.push(Entry {
                                id: item.opens.id(),
                                kind: Kind::Message,
                                title: item.title.clone(),
                                detail: whose(message_words(&item.detail, item.at, zone)),
                                at: item.at,
                                all_day: false,
                            }),
                            _ => {}
                        }
                    }
                }
                Err(error) => tracing::info!(%error, "an account's events and messages for Spotlight could not be read"),
            }
        }
    }
    entries
}

fn join(first: &str, second: &str) -> String {
    if first.is_empty() { second.to_owned() } else { format!("{first}, {second}") }
}

/// An event's second line: its day and time ("Tue 29 Dec, 14:00", the day alone for an all-day one) and its place.
fn event_words(place: &str, at: Option<i64>, all_day: bool, zone: &TimeZone, clock: &Clock) -> String {
    let when = at.and_then(|at| Timestamp::from_second(at).ok()).map(|at| at.to_zoned(zone.clone())).map(|at| {
        let day = at.strftime("%a %-d %b").to_string();
        if all_day { day } else { format!("{day}, {}", clock(&at)) }
    });
    match when {
        Some(when) if !place.is_empty() => format!("{when}, {place}"),
        Some(when) => when,
        None => place.to_owned(),
    }
}

/// A message's second line: its sender and day.
fn message_words(sender: &str, at: Option<i64>, zone: &TimeZone) -> String {
    let day = at.and_then(|at| Timestamp::from_second(at).ok()).map(|at| at.to_zoned(zone.clone()).strftime("%a %-d %b").to_string());
    match day {
        Some(day) if !sender.is_empty() => format!("{sender}, {day}"),
        Some(day) => day,
        None => sender.to_owned(),
    }
}

/// What the index was last made from: the switches, and the accounts.
#[derive(Clone, PartialEq, Eq)]
struct Made {
    chosen: [(Kind, bool); 3],
    accounts: Vec<String>,
    at: tokio::time::Instant,
}

/// Keeps the index as the settings say, from the accounts open now: started with the background, ended with it. A kind
/// off is removed at the first look (a switch turned off while the core did not run) and whenever it is turned off;
/// a kind on is made again as [`EVERY`] and the accounts say.
pub fn start(index: Arc<dyn Index>, mut served: watch::Receiver<Arc<Vec<Served>>>, data: PathBuf, clock: Clock, look: Duration, every: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let made: Mutex<Option<Made>> = Mutex::new(None);
        let mut ticks = tokio::time::interval(look);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let preferences = Preferences::load(&data.join(crate::preferences::FILE));
            let want = chosen(&preferences);
            let accounts: Vec<(String, String, Arc<OpenAccount>)> = served
                .borrow_and_update()
                .iter()
                .filter_map(|served| Some((served.account.user_id.clone(), served.label.clone(), Arc::clone(served.open.as_ref()?))))
                .collect();
            let names: Vec<String> = accounts.iter().map(|(user_id, _, _)| user_id.clone()).collect();
            let before = made.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let due = match &before {
                None => true,
                Some(before) => before.chosen != want || before.accounts != names || before.at.elapsed() >= every,
            };
            if due {
                for (kind, on) in want {
                    let was_on = before.as_ref().is_some_and(|before| before.chosen.iter().any(|(was, on)| *was == kind && *on));
                    if !on && (before.is_none() || was_on) {
                        index.remove(kind);
                    }
                }
                if want.iter().any(|(_, on)| *on) {
                    let shown = Shown::load(&data.join(crate::calendar::shown::FILE));
                    let (zone, now) = (TimeZone::system(), Timestamp::now());
                    let entries = gather(&accounts, want, &shown, &zone, now, &clock).await;
                    for (kind, on) in want {
                        if on {
                            index.replace(kind, entries.iter().filter(|entry| entry.kind == kind).cloned().collect());
                        }
                    }
                }
                *made.lock().unwrap_or_else(PoisonError::into_inner) = Some(Made { chosen: want, accounts: names, at: tokio::time::Instant::now() });
            }
            tokio::select! {
                changed = served.changed() => if changed.is_err() { return },
                _ = ticks.tick() => {}
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entrys_id_says_what_a_click_opens() {
        assert_eq!(route_of("card\tu1/42"), Some((App::Contacts, Route::ShowContact { card: "u1/42".into(), edit: false })));
        assert_eq!(route_of("message\tu1\t9"), Some((App::Mail, Route::Found { key: super::super::search::found_key("u1", 9) })));
        assert_eq!(
            route_of("event\tu1\tcal\tev\t100\t1"),
            Some((App::Calendar, Route::Event { account: "u1".into(), calendar: "cal".into(), event: "ev".into(), start: 100, all_day: true }))
        );
        assert_eq!(route_of("contact\tanna@example.com"), Some((App::Contacts, Route::Present)));
        assert_eq!(route_of("something else"), None);
        assert_eq!(route_of(""), None);
    }

    #[test]
    fn nothing_is_chosen_until_the_person_chooses() {
        let none = chosen(&Preferences::default());
        assert!(none.iter().all(|(_, on)| !on), "Spotlight is off by default");
        let some = chosen(&Preferences { spotlight_events: true, ..Preferences::default() });
        assert_eq!(some, [(Kind::Contact, false), (Kind::Event, true), (Kind::Message, false)]);
    }

    #[test]
    fn the_second_lines_say_day_and_time_and_never_more() {
        let zone = TimeZone::UTC;
        let clock: Clock = Arc::new(|at: &jiff::Zoned| at.strftime("%H:%M").to_string());
        // Tue 29 Dec 2026, 14:00 UTC.
        let at = 1_798_552_800;
        assert_eq!(event_words("Room 4", Some(at), false, &zone, &clock), "Tue 29 Dec, 14:00, Room 4");
        assert_eq!(event_words("", Some(at), true, &zone, &clock), "Tue 29 Dec");
        assert_eq!(message_words("Anna Berg", Some(at), &zone), "Anna Berg, Tue 29 Dec");
        assert_eq!(message_words("", None, &zone), "");
        assert_eq!(join("", "Work"), "Work");
        assert_eq!(join("anna@example.com", "Work"), "anna@example.com, Work");
    }
}
