//! Everyone Go To knows, the same in every window and on both platforms (DESIGN.md, "One list, everywhere": the person
//! rows): every contact of the open accounts, one per address, then the senders of the mail on this computer who are
//! none, each address once. Read from the stores as Go To opens ([`gather`]: rule 7, the next opening finds what a read
//! brings), never from Proton. What a person's level is titled and what a shared row does are here too, so a window
//! (GNOME's, the Mac's) draws the list and acts, and decides neither.

use std::sync::Arc;

use super::{Here, PersonFacts};
use crate::contacts::Entry;
use crate::core::OpenAccount;
use crate::goto::Row;

/// Someone Go To knows: a contact's address (or a card without one), or a sender who is no contact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    pub address: Option<String>,
    /// The contact's card (`Entry::key`), for a contact.
    pub card: Option<String>,
    /// The account's label, when several are open.
    pub whose: Option<String>,
    /// The account the person was met in: where a new card is made, and New Message writes from.
    pub user_id: Option<String>,
}

impl Known {
    pub fn is_contact(&self) -> bool {
        self.card.is_some()
    }
}

/// An account's user ID, its label when several are open, and the account.
pub type Labelled = (String, Option<String>, Arc<OpenAccount>);

/// Reads everyone known from the accounts' stores (no request): every contact, one row per address (a card with none
/// once), and the senders of the mail on this computer who are none; in [`sort_people`]'s order. With an account
/// chosen in Save Contacts In (`save_in`, `crate::save_in`) its card is the person's for an address it holds: the
/// other accounts' cards for that address are left out, and read again as the fallback where it has none.
pub async fn gather(labelled: Vec<Labelled>, save_in: Option<&str>) -> Vec<Known> {
    let mut contacts: Vec<Known> = Vec::new();
    let mut senders: Vec<Known> = Vec::new();
    for (user_id, whose, account) in labelled {
        for contact in account.contacts().await.unwrap_or_default() {
            let card = format!("{user_id}/{}", contact.id);
            let known = |address: Option<String>| Known {
                name: contact.name.clone(),
                address,
                card: Some(card.clone()),
                whose: whose.clone(),
                user_id: Some(user_id.clone()),
            };
            if contact.emails.is_empty() {
                contacts.push(known(None));
            }
            contacts.extend(contact.emails.iter().map(|email| known(Some(email.clone()))));
        }
        for (name, address) in account.gather(None).await.map(|gathered| gathered.people).unwrap_or_default() {
            senders.push(Known { name, address: Some(address), card: None, whose: whose.clone(), user_id: Some(user_id.clone()) });
        }
    }
    prefer_chosen(&mut contacts, save_in);
    sort_people(contacts, senders)
}

/// Leaves out of `contacts` the cards of other accounts for an address the account chosen in Save Contacts In holds a
/// card for (`crate::save_in::prefer_chosen`): its card is the person's, the others' the fallback.
fn prefer_chosen(contacts: &mut Vec<Known>, save_in: Option<&str>) {
    crate::save_in::prefer_chosen(contacts, |known| known.user_id.as_deref(), |known| known.address.as_deref().map(str::to_lowercase), save_in);
}

/// The contacts first, by name, then the senders who are no contact, each address once.
pub fn sort_people(mut contacts: Vec<Known>, mut senders: Vec<Known>) -> Vec<Known> {
    let folded = |known: &Known| known.address.as_deref().map(str::to_lowercase);
    contacts.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.address.cmp(&right.address)));
    contacts.dedup_by(|a, b| a.card == b.card && folded(a) == folded(b));
    senders.retain(|sender| !contacts.iter().any(|contact| folded(contact) == folded(sender)));
    senders.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| folded(left).cmp(&folded(right))));
    senders.dedup_by(|a, b| folded(a) == folded(b));
    contacts.extend(senders);
    contacts
}

/// A contact's card key (`user_id/id`) as its account's user ID and the contact's local ID; a user ID may hold a slash.
pub fn card_of(card: &str) -> Option<(&str, u64)> {
    let (user_id, id) = card.rsplit_once('/')?;
    Some((user_id, id.parse().ok()?))
}

/// What a contact's row adds from its card in the store as it shows: their work ("Designer · Acme, Sales") and the
/// card's photo's bytes. Read on this computer, never asked of Proton.
pub async fn row_facts(account: &OpenAccount, id: u64) -> (Option<String>, Option<Vec<u8>>) {
    let read = account.stored_contact(id).await.ok().flatten();
    let work = read.as_ref().and_then(|read| {
        super::person_work(crate::person_card::title_of(&read.card).as_deref(), crate::person_card::organization_of(&read.card).as_deref())
    });
    (work, read.and_then(|read| read.picture))
}

/// Everyone known, as last read.
#[derive(Clone, Debug, Default)]
pub struct People {
    known: Vec<Known>,
}

impl People {
    /// `known` as [`gather`] gives it.
    pub fn new(known: Vec<Known>) -> Self {
        Self { known }
    }

    pub fn all(&self) -> &[Known] {
        &self.known
    }

    /// The Contacts window's own list, fresher than the store's last read: its contacts stand in for the contacts
    /// known, with the account chosen in Save Contacts In (`save_in`) preferred as [`gather`] has it.
    pub fn seen_contacts(&mut self, contacts: Vec<Known>, save_in: Option<&str>) {
        let mut contacts = contacts;
        prefer_chosen(&mut contacts, save_in);
        let senders: Vec<Known> = self.known.iter().filter(|known| !known.is_contact()).cloned().collect();
        self.known = sort_people(contacts, senders);
    }

    /// Everyone known, as Go To's rows.
    pub fn rows(&self) -> Vec<Row> {
        self.known
            .iter()
            .map(|known| super::person_row(&known.name, known.address.as_deref(), known.card.as_deref(), known.whose.as_deref()))
            .collect()
    }

    /// Whether `address` is a contact's.
    pub fn is_contact(&self, address: &str) -> bool {
        let address = address.trim();
        self.known.iter().any(|known| known.is_contact() && known.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address)))
    }

    /// The person a `person:` or `contact:` row is; one met elsewhere (an attendee, a sender not read yet) by the
    /// row's name and address.
    pub fn known_of(&self, row: &Row) -> Option<Known> {
        let (kind, rest) = row.id.split_once(':')?;
        let found = self
            .known
            .iter()
            .find(|known| match kind {
                "person" => known.address.as_deref().is_some_and(|address| address.eq_ignore_ascii_case(rest)),
                _ => known.card.as_deref() == Some(rest),
            })
            .cloned();
        match (found, kind) {
            (Some(known), _) => Some(known),
            (None, "person") if !rest.is_empty() => Some(Known { name: row.title.clone(), address: Some(rest.to_owned()), ..Known::default() }),
            _ => None,
        }
    }

    /// The address a person's row is for.
    pub fn address_of(&self, row: &Row) -> Option<String> {
        self.known_of(row).and_then(|known| known.address)
    }

    /// A person known by address, or as met (`name`, `address`, in the account `user_id`).
    pub fn person(&self, name: &str, address: &str, user_id: Option<&str>) -> Known {
        let found = self
            .known
            .iter()
            .find(|known| known.is_contact() && known.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address.trim())))
            .cloned();
        found.unwrap_or_else(|| Known { name: name.to_owned(), address: Some(address.trim().to_owned()), user_id: user_id.map(str::to_owned), ..Known::default() })
    }

    /// The name to show for `address`, given as `named` (a list row's sender, which for a conversation names everyone
    /// in it): `named` where it is one name, else the name the people known give the address, else none (the address
    /// shows).
    pub fn name_of(&self, named: &str, address: &str) -> String {
        if !named.contains(',') {
            return named.to_owned();
        }
        self.known
            .iter()
            .find(|known| known.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address.trim())))
            .map(|known| known.name.clone())
            .unwrap_or_default()
    }

    /// What a person's actions are decided over; `events` how many events with them Go To found.
    pub fn facts_of(&self, known: &Known, events: impl FnOnce(&str) -> usize) -> PersonFacts {
        let address = known.address.as_deref();
        PersonFacts {
            has_address: address.is_some(),
            in_contacts: known.is_contact() || address.is_some_and(|address| self.is_contact(address)),
            events: address.map_or(0, events),
        }
    }

    /// The contacts, each once with all its addresses: what Add to Existing Contact… chooses from.
    pub fn contact_entries(&self) -> Vec<Entry> {
        self.contact_entries_in(None)
    }

    /// [`contact_entries`](Self::contact_entries) of the account chosen in Save Contacts In alone, where it is among
    /// them: the address goes there without asking, so the list is that account's contacts. With none chosen, or one
    /// that is not open, every open account's, each row naming its account.
    pub fn contact_entries_in(&self, save_in: Option<&str>) -> Vec<Entry> {
        let chosen = save_in.filter(|chosen| self.known.iter().any(|known| known.card.is_some() && known.user_id.as_deref() == Some(chosen)));
        let mut entries: Vec<Entry> = Vec::new();
        for known in &self.known {
            let Some(card) = known.card.as_deref() else { continue };
            if chosen.is_some_and(|chosen| known.user_id.as_deref() != Some(chosen)) {
                continue;
            }
            if let Some(entry) = entries.iter_mut().find(|entry| entry.key() == card) {
                entry.emails.extend(known.address.clone());
                continue;
            }
            let Some((user_id, id)) = card_of(card) else { continue };
            entries.push(Entry {
                user_id: user_id.to_owned(),
                id,
                name: known.name.clone(),
                emails: known.address.clone().into_iter().collect(),
                whose: known.whose.clone(),
            });
        }
        entries
    }
}

/// A level's words: its title, its field's placeholder, and the two lines at its top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelWords {
    pub title: String,
    pub placeholder: String,
    pub header: Option<(String, String)>,
}

/// Go To's top level.
pub fn top_words() -> LevelWords {
    LevelWords { title: "Go To".to_owned(), placeholder: "Go to a place, a person, an event, a command or a setting".to_owned(), header: None }
}

/// What shows before anything is typed, in every window: the rows used most lately of these kinds (by their IDs'
/// beginnings), then in the list's order (the places first on a first run), at most [`BEFORE_MOST`]; the thing in
/// view's few come before them.
pub const BEFORE_KINDS: &[&str] = &["place:", "calendar-", "person:", "contact:", "event:", "cmd:", "set:"];
pub const BEFORE_MOST: usize = 12;

/// A person's actions: titled by their name (their address, or "No Name", with none), the address (or the account's
/// label) under it.
pub fn person_words(known: &Known) -> LevelWords {
    let name = if known.name.trim().is_empty() { known.address.clone().unwrap_or_else(|| "No Name".to_owned()) } else { known.name.clone() };
    let header = (name.clone(), known.address.clone().or_else(|| known.whose.clone()).unwrap_or_default());
    LevelWords { placeholder: format!("Actions for {name}"), title: name, header: Some(header) }
}

/// Add to Existing Contact… for `address`, met as `name`.
pub fn existing_contact_words(name: &str, address: &str) -> LevelWords {
    let shown = if name.trim().is_empty() || name.contains('@') { address.to_owned() } else { name.to_owned() };
    LevelWords {
        title: "Add to Existing Contact…".to_owned(),
        placeholder: format!("Add {address} to a contact"),
        header: Some((shown, address.to_owned())),
    }
}

/// The events with a person.
pub fn events_with_words(name: &str, address: &str) -> LevelWords {
    let shown = if name.trim().is_empty() { address } else { name };
    LevelWords { title: format!("Events With {shown}"), placeholder: format!("Events with {shown}"), header: Some((shown.to_owned(), "Events".to_owned())) }
}

/// **A person's actions as a level** (rule 3), the person at the top: the one list's actions for them
/// ([`super::person_actions`]), the same from every window.
pub fn person_level(known: &Known, facts: PersonFacts) -> crate::goto::order::List {
    crate::goto::order::List::new(person_words(known), super::person_actions(facts))
}

/// Add to Existing Contact… for `address` (met as `name`) as a level: the contacts (`entries`), each once with its
/// addresses under it.
pub fn existing_contact_level(name: &str, address: &str, entries: &[Entry]) -> crate::goto::order::List {
    crate::goto::order::List::new(existing_contact_words(name, address), super::existing_contact_rows(entries))
}

/// A person's Events as a level: the events found with them (`events`, each an event's row).
pub fn events_with_level(name: &str, address: &str, events: Vec<Row>) -> crate::goto::order::List {
    crate::goto::order::List::new(events_with_words(name, address), events)
}

/// The name a new card made by Add to Contacts… is filled with: none where the name met is an address.
pub fn new_card_name(name: &str) -> &str {
    if name.contains('@') { "" } else { name }
}

/// What Enter on one of the rows every window shares does, from `here` (the window acts; Go To's levels open in
/// place).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shared<'a> {
    /// A person: their actions open.
    Person,
    /// An event (its key): its actions open.
    Event(&'a str),
    /// One of the app's commands: the window it names comes forward (`mail`, `calendar`, `contacts`), or the app's
    /// own command of that name runs.
    App(&'a str),
    /// A setting: Preferences at its row.
    Setting,
    /// Search the mail for what was typed, in the Mail window.
    Search,
    /// A mailbox (its key) from another window: the Mail window shows it.
    Place(&'a str),
    /// A calendar from another window: the Calendar window shows it.
    Calendar,
    /// Not one of them: the window's own.
    Not,
}

/// What the row `id`, picked in `here`, is of the rows every window shares.
pub fn shared(here: Here, id: &str) -> Shared<'_> {
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    match kind {
        "person" | "contact" => Shared::Person,
        "event" => Shared::Event(rest),
        "cmd" if super::is_app_command(rest) => Shared::App(match rest {
            "mail-window" => "mail",
            "calendar-window" => "calendar",
            "contacts-window" => "contacts",
            name => name,
        }),
        "set" => Shared::Setting,
        "search" => Shared::Search,
        "place" if here != Here::Mail => Shared::Place(rest),
        _ if kind.starts_with("calendar-") && here != Here::Calendar => Shared::Calendar,
        _ => Shared::Not,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, address: Option<&str>, card: Option<&str>) -> Known {
        Known { name: name.to_owned(), address: address.map(str::to_owned), card: card.map(str::to_owned), ..Known::default() }
    }

    /// Contacts come first, one row per address; a sender who is a contact shows once, as the contact.
    #[test]
    fn everyone_known_is_one_list_of_people() {
        let people = sort_people(
            vec![known("Peter", Some("p@x.org"), Some("u/1")), known("Anna", Some("a@x.org"), Some("u/2")), known("Anna", Some("a2@x.org"), Some("u/2"))],
            vec![known("Bob", Some("b@x.org"), None), known("A", Some("A@x.org"), None), known("Bob", Some("B@x.org"), None)],
        );
        let shown: Vec<(&str, Option<&str>)> = people.iter().map(|known| (known.name.as_str(), known.address.as_deref())).collect();
        assert_eq!(shown, [("Anna", Some("a2@x.org")), ("Anna", Some("a@x.org")), ("Peter", Some("p@x.org")), ("Bob", Some("b@x.org"))]);
    }

    /// A person is found by their address or card, case aside; one met elsewhere is who the row says.
    #[test]
    fn a_row_names_a_person_known_or_met() {
        let people = People::new(vec![known("Peter", Some("p@x.org"), Some("u/1")), known("Bob", Some("b@x.org"), None)]);
        let row = super::super::person_row("Peter", Some("P@x.org"), None, None);
        assert_eq!(people.known_of(&row).map(|known| known.card), Some(Some("u/1".to_owned())));
        assert!(people.is_contact(" P@X.org ") && !people.is_contact("b@x.org"), "a sender is no contact");
        assert_eq!(people.person("P", "p@x.org", None).name, "Peter");
        assert_eq!(people.person("Zed", " z@x.org ", Some("u")), Known { name: "Zed".into(), address: Some("z@x.org".into()), user_id: Some("u".into()), ..Known::default() });
        assert_eq!(people.name_of("Ann, Peter", "p@x.org"), "Peter", "a conversation's names give way to the one known");
        assert_eq!(people.name_of("Ann", "p@x.org"), "Ann");
        assert_eq!(people.name_of("Ann, Bo", "q@x.org"), "");
        let facts = people.facts_of(&known("Peter", Some("p@x.org"), None), |_| 2);
        assert_eq!(facts, PersonFacts { has_address: true, in_contacts: true, events: 2 });
        assert_eq!(card_of("a/b/7"), Some(("a/b", 7)));
    }

    #[test]
    fn existing_contacts_are_each_once_with_their_addresses() {
        let at = |name: &str, address: Option<&str>, card: Option<&str>| Known { user_id: Some("u".to_owned()), ..known(name, address, card) };
        let people = People::new(vec![at("Peter", Some("p@x.org"), Some("u/1")), at("Peter", Some("p2@x.org"), Some("u/1")), at("Bob", Some("b@x.org"), None)]);
        let entries = people.contact_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].emails, ["p@x.org", "p2@x.org"]);
        assert_eq!((entries[0].user_id.as_str(), entries[0].id), ("u", 1));
    }

    #[test]
    fn the_levels_say_whose_they_are() {
        assert_eq!(person_words(&known("", Some("p@x.org"), None)).title, "p@x.org");
        assert_eq!(person_words(&known(" ", None, Some("u/1"))).placeholder, "Actions for No Name");
        let words = existing_contact_words("bob@x.org", "bob@x.org");
        assert_eq!(words.header, Some(("bob@x.org".to_owned(), "bob@x.org".to_owned())));
        assert_eq!(words.placeholder, "Add bob@x.org to a contact");
        assert_eq!(events_with_words("Ann", "a@x.org").title, "Events With Ann");
        assert_eq!(new_card_name("a@x.org"), "");
    }

    #[test]
    fn a_shared_row_is_acted_on_by_the_window_it_needs() {
        assert_eq!(shared(Here::Calendar, "person:p@x.org"), Shared::Person);
        assert_eq!(shared(Here::Mail, "event:k1"), Shared::Event("k1"));
        assert_eq!(shared(Here::Mail, "place:all/Inbox"), Shared::Not, "the Mail window's own");
        assert_eq!(shared(Here::Contacts, "place:all/Inbox"), Shared::Place("all/Inbox"));
        assert_eq!(shared(Here::Calendar, "calendar-u-1"), Shared::Not);
        assert_eq!(shared(Here::Mail, "calendar-u-1"), Shared::Calendar);
        assert_eq!(shared(Here::Mail, "search:"), Shared::Search);
        assert_eq!(shared(Here::Mail, "cmd:no-such-command"), Shared::Not);
        assert_eq!(shared(Here::Viewer, "cmd:contacts-window"), Shared::App("contacts"));
        assert_eq!(shared(Here::Viewer, "cmd:refresh"), Shared::App("refresh"));
    }
}
