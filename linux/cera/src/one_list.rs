//! Go To's one list on GNOME (`cera_core::one_list`; DESIGN.md, "What Go To is for, and its rules", "One list,
//! everywhere"): what every window gathers alike (the places, everyone known, the events, the calendars, the app's
//! commands, the settings), a person's actions and what they do from any window, and what Enter does on the rows every
//! window shares. The Mail window, a viewer, the Calendar and the Contacts window add the thing in view and their own
//! commands, and the core puts the list together, so Go To is the same list in each.
//!
//! What is searched is read from the store as Go To opens (rule 7: the next opening finds what a read brings), never
//! from Proton: the contacts and the senders of the mail on this computer, and the events the Calendar read.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::commands::Platform;
use cera_core::core::OpenAccount;
use cera_core::goto::Row;
use cera_core::one_list::{self, Here, Parts, PersonFacts};
use gtk::{gdk, gio};

use crate::goto::{Before, Learned, Level};

/// What shows before anything is typed, in every window: the rows used most lately, of any kind, then in the list's
/// order (the places first on a first run), at most this many; the thing in view's few come before them.
pub const BEFORE: Before = Before::With(&["place:", "calendar-", "person:", "contact:", "event:", "cmd:", "set:"], 12);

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
    fn is_contact(&self) -> bool {
        self.card.is_some()
    }
}

/// What a person's row adds from the store as it shows (DESIGN.md, "One list, everywhere": the person rows): their work
/// from their card, and the card's photo. A sender who is no contact has neither: their row shows their initials.
#[derive(Clone, Default)]
pub struct RowFacts {
    /// "Designer · Acme, Sales" (`cera_core::one_list::person_work`).
    pub work: Option<String>,
    pub photo: Option<gdk::Texture>,
}

/// A row waiting for its facts.
type Waiting = Box<dyn FnOnce(&RowFacts)>;

/// A contact's row facts: being read, with the rows waiting for them, or read.
enum Facts {
    Reading(Vec<Waiting>),
    Read(RowFacts),
}

thread_local! {
    static PEOPLE: RefCell<Vec<Known>> = const { RefCell::new(Vec::new()) };
    /// Each contact's row facts, by its card, read once while the people read last hold (`refresh` forgets them).
    static FACTS: RefCell<std::collections::HashMap<String, Facts>> = RefCell::default();
    /// The accounts open as last read, whose stores a person level's card reads (`crate::person_card`).
    static ACCOUNTS: RefCell<Vec<Arc<OpenAccount>>> = const { RefCell::new(Vec::new()) };
    /// The accounts the last [`refresh`] read, with their labels, so a change of the contacts reads them again ([`reread`]).
    static LAST: RefCell<Vec<Labelled>> = const { RefCell::new(Vec::new()) };
}

/// An account's user ID, its label when several are open, and the account.
type Labelled = (String, Option<String>, Arc<OpenAccount>);

/// Reads everyone known from the open accounts' stores in the background (no request): every contact, one row per
/// address, and the senders of the mail on this computer who are none. The next opening of Go To finds them; `then`
/// is told them too.
pub fn refresh(accounts: Vec<(cera_core::core::Account, Arc<OpenAccount>)>, then: impl FnOnce(&[Known]) + 'static) {
    let several = accounts.len() > 1;
    ACCOUNTS.with(|kept| kept.replace(accounts.iter().map(|(_, open)| Arc::clone(open)).collect()));
    let labelled: Vec<Labelled> = accounts
        .into_iter()
        .map(|(account, open)| (account.user_id.clone(), several.then(|| crate::model::label(&account)), open))
        .collect();
    LAST.with(|kept| kept.replace(labelled.clone()));
    read(labelled, then);
}

/// Reads everyone known again from the stores of the accounts the last [`refresh`] read: the contacts changed (a card
/// made, renamed or kept at Proton), so a list made from them now (Add to Existing Contact…, from a popover that is not
/// Go To's opening) is not behind the store. No request.
pub fn reread() {
    let labelled = LAST.with(|kept| kept.borrow().clone());
    if !labelled.is_empty() {
        read(labelled, |_| {});
    }
}

fn read(labelled: Vec<Labelled>, then: impl FnOnce(&[Known]) + 'static) {
    crate::tasks::run(
        async move {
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
            sort_people(contacts, senders)
        },
        move |people: Vec<Known>| {
            PEOPLE.with(|kept| kept.replace(people.clone()));
            // A card changed since is read again as its row next shows.
            FACTS.with(|facts| facts.borrow_mut().retain(|_, facts| matches!(facts, Facts::Reading(_))));
            then(&people);
        },
    );
}

/// The contacts first, by name, then the senders who are no contact, each address once.
fn sort_people(mut contacts: Vec<Known>, mut senders: Vec<Known>) -> Vec<Known> {
    let folded = |known: &Known| known.address.as_deref().map(str::to_lowercase);
    contacts.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| left.address.cmp(&right.address)));
    contacts.dedup_by(|a, b| a.card == b.card && folded(a) == folded(b));
    senders.retain(|sender| !contacts.iter().any(|contact| folded(contact) == folded(sender)));
    senders.sort_by(|left, right| left.name.cmp(&right.name).then_with(|| folded(left).cmp(&folded(right))));
    senders.dedup_by(|a, b| folded(a) == folded(b));
    contacts.extend(senders);
    contacts
}

/// The Contacts window's own list, fresher than the store's last read: its contacts stand in for the contacts known.
pub fn seen_contacts(contacts: Vec<Known>) {
    PEOPLE.with(|kept| {
        let senders: Vec<Known> = kept.borrow().iter().filter(|known| !known.is_contact()).cloned().collect();
        kept.replace(sort_people(contacts, senders));
    });
}

/// Everyone known, as Go To's rows.
pub fn people_rows() -> Vec<Row> {
    PEOPLE.with(|kept| {
        kept.borrow()
            .iter()
            .map(|known| one_list::person_row(&known.name, known.address.as_deref(), known.card.as_deref(), known.whose.as_deref()))
            .collect()
    })
}

/// What `row`, a person's, adds from the store: `put` is told at once where it was read, else once it is. Read from
/// the contact's card in the store, decrypted on this computer, never asked of Proton (rule 7 and "Never more requests
/// than the person's own use"): a sender's logo or picture is only what the lists kept (`crate::pictures::held`, put in by the row itself),
/// since a question to Proton for it is the list's and the head's, never Go To's. Nothing for a sender who is no contact, or a row of no one known.
pub fn row_facts(row: &Row, put: impl FnOnce(&RowFacts) + 'static) {
    let Some(card) = known_of(row).and_then(|known| known.card) else { return };
    // The card's key is the account's user ID, a slash, and the contact's local ID; a user ID may hold a slash.
    let Some((user_id, id)) = card.rsplit_once('/').and_then(|(user_id, id)| Some((user_id.to_owned(), id.parse::<u64>().ok()?))) else { return };
    let Some(account) = ACCOUNTS.with(|kept| kept.borrow().iter().find(|open| open.user_id == user_id).cloned()) else { return };
    let read = FACTS.with(|facts| match facts.borrow_mut().entry(card.clone()) {
        std::collections::hash_map::Entry::Occupied(mut found) => match found.get_mut() {
            Facts::Read(facts) => Err(Some((facts.clone(), put))),
            Facts::Reading(waiting) => {
                waiting.push(Box::new(put));
                Err(None)
            }
        },
        std::collections::hash_map::Entry::Vacant(empty) => {
            empty.insert(Facts::Reading(vec![Box::new(put)]));
            Ok(())
        }
    });
    match read {
        Err(Some((facts, put))) => put(&facts),
        Err(None) => {}
        Ok(()) => crate::tasks::run(
            async move {
                let read = account.stored_contact(id).await.ok().flatten();
                let work = read.as_ref().and_then(|read| {
                    one_list::person_work(cera_core::person_card::title_of(&read.card).as_deref(), cera_core::person_card::organization_of(&read.card).as_deref())
                });
                (work, read.and_then(|read| read.picture))
            },
            move |(work, bytes): (Option<String>, Option<Vec<u8>>)| {
                let facts = RowFacts { work, photo: bytes.as_deref().and_then(crate::pictures::texture_of) };
                let waiting = FACTS.with(|kept| match kept.borrow_mut().insert(card, Facts::Read(facts.clone())) {
                    Some(Facts::Reading(waiting)) => waiting,
                    _ => Vec::new(),
                });
                for put in waiting {
                    put(&facts);
                }
            },
        ),
    }
}

/// The address a person's row is for, as last read.
pub fn address_of(row: &Row) -> Option<String> {
    known_of(row).and_then(|known| known.address)
}

/// Whether `address` is a contact's, as last read.
pub fn is_contact(address: &str) -> bool {
    let address = address.trim();
    PEOPLE.with(|kept| kept.borrow().iter().any(|known| known.is_contact() && known.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address))))
}

/// The person a `person:` or `contact:` row is, as last read; one met elsewhere (an attendee, a sender not read yet)
/// by the row's name and address.
fn known_of(row: &Row) -> Option<Known> {
    let (kind, rest) = row.id.split_once(':')?;
    let found = PEOPLE.with(|kept| {
        kept.borrow()
            .iter()
            .find(|known| match kind {
                "person" => known.address.as_deref().is_some_and(|address| address.eq_ignore_ascii_case(rest)),
                _ => known.card.as_deref() == Some(rest),
            })
            .cloned()
    });
    match (found, kind) {
        (Some(known), _) => Some(known),
        (None, "person") if !rest.is_empty() => Some(Known { name: row.title.clone(), address: Some(rest.to_owned()), ..Known::default() }),
        _ => None,
    }
}

/// A person known by address, as last read, or as met (`name`, `address`, in the account `user_id`).
pub fn person(name: &str, address: &str, user_id: Option<&str>) -> Known {
    let found = PEOPLE.with(|kept| {
        kept.borrow().iter().find(|known| known.is_contact() && known.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address.trim()))).cloned()
    });
    found.unwrap_or_else(|| Known { name: name.to_owned(), address: Some(address.trim().to_owned()), user_id: user_id.map(str::to_owned), ..Known::default() })
}

/// The name to show for `address`, given as `named` (a list row's sender, which for a conversation names everyone in
/// it): `named` where it is one name, else the name the people known give the address, else none (the address shows).
pub fn name_of(named: &str, address: &str) -> String {
    if !named.contains(',') {
        return named.to_owned();
    }
    PEOPLE.with(|kept| {
        kept.borrow()
            .iter()
            .find(|known| known.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address.trim())))
            .map(|known| known.name.clone())
            .unwrap_or_default()
    })
}

/// What a person's actions are decided over, as last read.
pub fn facts_of(known: &Known) -> PersonFacts {
    let address = known.address.as_deref();
    PersonFacts {
        has_address: address.is_some(),
        in_contacts: known.is_contact() || address.is_some_and(is_contact),
        events: address.map_or(0, crate::calendar::goto::count_with),
    }
}

/// A person's actions (rule 3), the person at the top: the core's one list, the same from every window.
pub fn person_level(known: Known, learned: &Rc<Learned>) -> Level {
    person_level_met(known, None, learned)
}

/// A person's actions as Go To's level, met on `met` (the message in view, from them, with its account): its picture
/// is the card's, and Add to Contacts… fills the new contact from the signature in it.
pub fn person_level_met(known: Known, met: Option<(Arc<OpenAccount>, cera_core::mail::MessageRow)>, learned: &Rc<Learned>) -> Level {
    let name = if known.name.trim().is_empty() { known.address.clone().unwrap_or_else(|| "No Name".to_owned()) } else { known.name.clone() };
    let header = (name.clone(), known.address.clone().or_else(|| known.whose.clone()).unwrap_or_default());
    let rows = one_list::person_actions(facts_of(&known));
    let learned_too = Rc::clone(learned);
    // The person popover's card, for a person with an address (a card without one keeps the two lines).
    let person_card: Option<Rc<dyn Fn() -> gtk::Widget>> = known.address.clone().map(|address| {
        let whom = crate::person_card::Whom { name: known.name.clone(), address, user_id: known.user_id.clone(), account_name: known.whose.clone() };
        Rc::new(move || {
            let card = crate::person_card::card(&whom);
            let accounts = ACCOUNTS.with(|kept| kept.borrow().clone());
            let (user_id, address, filling) = (whom.user_id.clone(), whom.address.clone(), card.clone());
            crate::tasks::run(crate::person_card::read(accounts, user_id, address), move |facts| filling.fill(&facts));
            card.widget.upcast()
        }) as Rc<dyn Fn() -> gtk::Widget>
    });
    Level {
        title: name.clone(),
        placeholder: format!("Actions for {name}"),
        header: Some(header),
        person_card,
        rows,
        before: Before::All,
        create: None,
        reads: None,
        search: None,
        suggest: false,
        learned: Rc::clone(learned),
        act: Rc::new(move |row, _| match &met {
            Some(met) if row.id == "act:add-contact" => {
                let address = known.address.clone().unwrap_or_default();
                crate::person_card::add_from_message(met, &known.name, &address, known.user_id.as_deref());
                None
            }
            _ => act_on_person(&known, &row.id, &learned_too),
        }),
    }
}

/// What a row of a person's actions does, from any window: through the application, the window it needs coming
/// forward. Events opens the events with them in place.
pub fn act_on_person(known: &Known, id: &str, learned: &Rc<Learned>) -> Option<Level> {
    let name = known.name.clone();
    let address = known.address.clone().unwrap_or_default();
    let user_id = known.user_id.clone();
    match id {
        "act:show-mail" => crate::application::in_mail(move |mail| mail.search_for(&address)),
        // A composer alone (`cera_core::one_list::needs`), the Mail window left as it was.
        "act:new-message" => crate::application::with_mail_for(one_list::Needs::Composer, move |mail| {
            mail.new_message_to_from(user_id.as_deref().unwrap_or_default(), &address)
        }),
        "act:show-contact" => match &known.card {
            Some(card) => with_contacts(card, false),
            None => crate::contacts::show_address(&address),
        },
        "act:edit-contact" => match &known.card {
            Some(card) => with_contacts(card, true),
            None => crate::contacts::edit_address(&address),
        },
        "act:add-contact" => crate::contacts::add_person(if name.contains('@') { "" } else { &name }, &address, user_id.as_deref()),
        "act:new-event-with" => crate::calendar::with_mail::new_event_with(user_id, name, address),
        "act:copy-address" => {
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(&address);
            }
            crate::application::toast_in_front("Address copied");
        }
        "act:events-with" => return Some(events_level(&name, &address, learned)),
        "act:add-existing-contact" => return Some(existing_contact_level(&name, &address, learned)),
        _ => {}
    }
    None
}

/// The contacts as last read, each once with all its addresses: what Add to Existing Contact… chooses from.
fn contact_entries() -> Vec<cera_core::contacts::Entry> {
    PEOPLE.with(|kept| {
        let mut entries: Vec<cera_core::contacts::Entry> = Vec::new();
        for known in kept.borrow().iter() {
            let Some(card) = known.card.as_deref() else { continue };
            if let Some(entry) = entries.iter_mut().find(|entry| entry.key() == card) {
                entry.emails.extend(known.address.clone());
                continue;
            }
            // The card's key is the account's user ID, a slash, and the contact's local ID; a user ID may hold a slash.
            let Some((user_id, id)) = card.rsplit_once('/').and_then(|(user_id, id)| Some((user_id.to_owned(), id.parse::<u64>().ok()?))) else { continue };
            entries.push(cera_core::contacts::Entry {
                user_id,
                id,
                name: known.name.clone(),
                emails: known.address.clone().into_iter().collect(),
                whose: known.whose.clone(),
            });
        }
        entries
    })
}

/// Add to Existing Contact… for `address` (met as `name`): a list of the contacts on Go To's engine, each its name with
/// its addresses under it. Enter on the row lit opens that contact's form in the Contacts window with the address
/// added as one more email, for the person to save as any edit; nothing is asked of Proton to show the list.
pub fn existing_contact_level(name: &str, address: &str, learned: &Rc<Learned>) -> Level {
    let rows = one_list::existing_contact_rows(&contact_entries());
    let shown = if name.trim().is_empty() || name.contains('@') { address.to_owned() } else { name.to_owned() };
    let address = address.to_owned();
    Level {
        title: "Add to Existing Contact…".to_owned(),
        placeholder: format!("Add {address} to a contact"),
        header: Some((shown, address.clone())),
        person_card: None,
        rows,
        before: Before::All,
        create: None,
        reads: None,
        search: None,
        suggest: false,
        learned: Rc::clone(learned),
        act: Rc::new(move |row, _| {
            if let Some(key) = one_list::existing_contact_key(&row.id) {
                crate::contacts::add_address_to(key, &address);
            }
            None
        }),
    }
}

/// Shows (or edits) the card `card` in the Contacts window, raised.
fn with_contacts(card: &str, edit: bool) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("contacts", None);
    }
    if let Some(window) = crate::contacts::open_window() {
        if edit { window.edit_key(card) } else { window.show_key(card) }
    }
}

/// The events with a person (as organiser or attendee) that Go To found, each opening its actions.
fn events_level(name: &str, address: &str, learned: &Rc<Learned>) -> Level {
    let learned_too = Rc::clone(learned);
    let shown = if name.trim().is_empty() { address } else { name };
    Level {
        title: format!("Events With {shown}"),
        placeholder: format!("Events with {shown}"),
        header: Some((shown.to_owned(), "Events".to_owned())),
        person_card: None,
        rows: crate::calendar::goto::events_with(address),
        before: Before::All,
        create: None,
        reads: None,
        search: None,
        suggest: false,
        learned: Rc::clone(learned),
        act: Rc::new(move |row, _| row.id.strip_prefix("event:").and_then(|key| crate::calendar::goto::event_level(key, &learned_too))),
    }
}

/// What every window gathers alike: the places (the Mail window's, unless it is the Mail window, which adds its own),
/// everyone known, the events, the calendars (the Calendar window's), the settings.
pub fn gather(here: Here) -> Parts {
    let places = match here {
        Here::Mail => Vec::new(),
        _ => crate::application::mail().map(|mail| mail.place_rows()).unwrap_or_default(),
    };
    let calendars = match here {
        Here::Calendar => Vec::new(),
        _ => crate::calendar::open_window().map(|window| cera_core::goto::calendar_rows(&window.calendar_places())).unwrap_or_default(),
    };
    Parts {
        places,
        people: people_rows(),
        events: crate::calendar::goto::event_rows(),
        calendars,
        settings: cera_core::settings_rows::goto_rows_for(Platform::Linux, &crate::application::accounts_for_go_to()),
        ..Parts::default()
    }
}

/// The list's top level in `here`, from `parts`: the core's one list, with the search row last and what shows first.
pub fn top_level(here: Here, parts: Parts, learned: &Rc<Learned>, act: crate::goto::Act) -> Level {
    let search_key = one_list::key_in(here, "search-messages", Platform::Linux);
    Level {
        title: "Go To".to_owned(),
        placeholder: "Go to a place, a person, an event, a command or a setting".to_owned(),
        header: None,
        person_card: None,
        rows: one_list::list(here, Platform::Linux, parts),
        before: BEFORE,
        create: None,
        reads: None,
        search: Some(search_key),
        suggest: false,
        learned: Rc::clone(learned),
        act,
    }
}

/// What Enter on one of the rows every window shares does.
pub enum Picked {
    /// It opens this list in place.
    Level(Box<Level>),
    /// Done.
    Done,
    /// Not one of them: the window's own.
    Not,
}

/// Enter on a row every window shares, from `here`: a person or an event opens its actions, a place, a calendar, a
/// setting, the app's commands and the search row act through the window they need.
pub fn picked(here: Here, row: &Row, typed: &str, learned: &Rc<Learned>) -> Picked {
    let (kind, rest) = row.id.split_once(':').unwrap_or((row.id.as_str(), ""));
    match kind {
        "person" | "contact" => match known_of(row) {
            Some(known) => Picked::Level(Box::new(person_level(known, learned))),
            None => Picked::Done,
        },
        "event" => match crate::calendar::goto::event_level(rest, learned) {
            Some(level) => Picked::Level(Box::new(level)),
            None => Picked::Done,
        },
        "cmd" if one_list::is_app_command(rest) => {
            let action = match rest {
                "mail-window" => "mail",
                "calendar-window" => "calendar",
                "contacts-window" => "contacts",
                name => name,
            };
            if let Some(app) = gio::Application::default() {
                app.activate_action(action, None);
            }
            Picked::Done
        }
        // Preferences alone (`cera_core::one_list::needs`), the Mail window left as it was.
        "set" => {
            if let Some(id) = cera_core::settings_rows::of_row(&row.id) {
                crate::preferences::show_row(id, cera_core::settings_rows::account_of_row(&row.id).map(str::to_owned));
            }
            Picked::Done
        }
        "search" => {
            let words = typed.trim().to_owned();
            crate::application::in_mail(move |mail| mail.search_for(&words));
            Picked::Done
        }
        "place" if here != Here::Mail => {
            let key = rest.to_owned();
            crate::application::in_mail(move |mail| mail.go_to_place(&key));
            Picked::Done
        }
        _ if kind.starts_with("calendar-") && here != Here::Calendar => {
            let id = row.id.clone();
            crate::application::in_calendar(move |calendar| calendar.calendar_row_picked(&id));
            Picked::Done
        }
        _ => Picked::Not,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, address: Option<&str>, card: Option<&str>) -> Known {
        Known { name: name.to_owned(), address: address.map(str::to_owned), card: card.map(str::to_owned), ..Known::default() }
    }

    /// A person's row opens the core's one list for them, from whichever window: a contact's with Show Contact, a
    /// sender's with Add to Contacts…, and Escape's way back is the level below.
    #[test]
    fn a_person_opens_the_same_list_from_every_window() {
        PEOPLE.with(|kept| kept.replace(vec![known("Peter", Some("p@x.org"), Some("u/1"))]));
        let learned = Learned::none();
        let titles = |level: &Level| level.rows.iter().map(|row| row.title.clone()).collect::<Vec<_>>();
        for here in [Here::Mail, Here::Viewer, Here::Calendar, Here::Contacts] {
            let row = one_list::person_row("Peter", Some("p@x.org"), Some("u/1"), None);
            let Picked::Level(level) = picked(here, &row, "", &learned) else { panic!("a person opens their actions") };
            assert_eq!(titles(&level), ["Show Mail", "New Message", "Show Contact", "Edit Contact", "New Event With…", "Copy Address"], "{here:?}");
            assert_eq!(level.header, Some(("Peter".to_owned(), "p@x.org".to_owned())));
            let stranger = one_list::sender_row("Bob", "b@x.org").expect("a sender");
            let Picked::Level(level) = picked(here, &stranger, "", &learned) else { panic!("a sender opens their actions") };
            assert!(titles(&level).contains(&"Add to Contacts…".to_owned()), "{here:?}");
            assert!(
                level.rows.iter().any(|row| row.title == "Add to Existing Contact…" && row.opens),
                "beside it, Add to Existing Contact…, which opens a list: {here:?}"
            );
        }
        PEOPLE.with(|kept| kept.replace(Vec::new()));
    }

    /// Add to Existing Contact… is a list of the contacts as last read, each once with its addresses on the second line,
    /// under the person's name and address; Enter on a row is the one act, and the list is made from what is held.
    #[test]
    fn add_to_existing_contact_lists_the_contacts_with_their_addresses() {
        let at = |name: &str, address: &str, card: Option<&str>| Known { user_id: Some("u".to_owned()), ..known(name, Some(address), card) };
        PEOPLE.with(|kept| {
            kept.replace(vec![
                at("Peter", "p@x.org", Some("u/1")),
                at("Peter", "p2@x.org", Some("u/1")),
                at("Anna", "a@x.org", Some("u/2")),
                known("No Address", None, Some("u/3")),
                at("Bob", "b@x.org", None),
            ])
        });
        let learned = Learned::none();
        let bob = person("Bob", "b@x.org", Some("u"));
        let level = act_on_person(&bob, "act:add-existing-contact", &learned).expect("a list opens in place");
        let rows: Vec<(&str, Option<&str>)> = level.rows.iter().map(|row| (row.title.as_str(), row.detail.as_deref())).collect();
        assert_eq!(rows, [("Anna", Some("a@x.org")), ("No Address", Some("No address")), ("Peter", Some("p@x.org, p2@x.org"))]);
        assert_eq!(level.header, Some(("Bob".to_owned(), "b@x.org".to_owned())), "which address is being added, at the top");
        assert!(level.create.is_none() && level.rows.iter().all(|row| !row.opens && row.key.is_none()), "no mode, no mark, no key");
        assert!((level.act)(&level.rows[0], "").is_none(), "Enter acts and goes back to the window");
        PEOPLE.with(|kept| kept.replace(Vec::new()));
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
}
