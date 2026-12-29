//! The person popover on a name (DESIGN.md, "Moving between the windows", 1): the sender and recipients in a message's
//! head, and an event's attendees and organiser in the Calendar window's popover and form. A click, or Enter or Space
//! with the name focused, opens the person's actions, the core's one list (`cera_core::one_list::person_actions`) so
//! Go To's list and every popover agree in rows, titles and order: Show Mail, New Message, Show Contact and Edit Contact
//! for a contact or Add to Contacts… for a person who is not, New Event With…, Events "›" where events with them were
//! found, Copy Address. A popover cannot hold a level: Events opens Go To at the events with them, the person's
//! actions behind it, so Escape goes back to those. Whether the person is a contact is read
//! without asking Proton: in Mail from the contacts the window already holds, elsewhere from the open accounts' stores
//! as the popover opens. Its rows act on Enter or a click, no modifier changing what Enter does (DESIGN.md, "What Go To
//! is for, and its rules", 1), and Escape closes it with the focus back.
//!
//! In Mail the rows do what the same rows of Go To's person list do there. From another window they act through the
//! application: Show Mail and New Message raise the Mail window (a new message from the account the person was met in),
//! the contact's rows the Contacts window, New Event With… the Calendar's form, and Copy Address says so in the window
//! it was copied in. A row that opens another window closes the popover the name sat in too (an event's popover).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::one_list::{PersonFacts, person_actions};

use crate::calendar::CalendarWindow;
use crate::mail_window::MailWindow;

/// The window a person's name is in, which says whether the person is a contact and does what the rows ask.
#[derive(Clone)]
pub enum Host {
    /// The Mail window: the contacts it holds say who is one, and its own `person_act` acts, as Go To's list there does.
    Mail(Box<MailWindow>),
    /// Any other window: the open accounts' stores say who is a contact, and the rows act through the application.
    Elsewhere(Elsewhere),
}

/// What a window other than Mail's gives its person popovers.
#[derive(Clone)]
pub struct Elsewhere {
    /// The accounts open in the window, whose stores are read for the person's card.
    accounts: Rc<dyn Fn() -> Vec<Arc<OpenAccount>>>,
    /// Says a word in the window (Copy Address's "Address copied").
    toast: Rc<dyn Fn(&str)>,
}

impl Host {
    /// The Calendar window's: its accounts, and its toasts.
    pub fn calendar(window: &CalendarWindow) -> Self {
        let (accounts, toasts) = (window.clone(), window.clone());
        Self::elsewhere(move || accounts.accounts().into_iter().map(|calendars| calendars.open).collect(), move |text| toasts.toast(text))
    }

    /// A window's that is not Mail's, from what it has open and how it says a word.
    pub fn elsewhere(accounts: impl Fn() -> Vec<Arc<OpenAccount>> + 'static, toast: impl Fn(&str) + 'static) -> Self {
        Self::Elsewhere(Elsewhere { accounts: Rc::new(accounts), toast: Rc::new(toast) })
    }
}

/// A flat button holding `child` that opens `name`'s popover in Mail, `address` the one clicked, made for a message that
/// came to `account` (called `account_name` when more than one is open), which is where Add to Contacts… makes the card.
pub fn button(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    account_name: Option<&str>,
    name: &str,
    address: &str,
    child: &impl IsA<gtk::Widget>,
) -> gtk::Button {
    button_in(&Host::Mail(Box::new(window.clone())), Some(&account.user_id), account_name, name, address, child)
}

/// A flat button holding `child` that opens `name`'s popover in `host`, `address` the one clicked, met in the account
/// `user_id` (called `account_name` when more than one is open): where Add to Contacts… makes the card, New Message
/// writes from and New Event With… makes the event.
pub fn button_in(
    host: &Host,
    user_id: Option<&str>,
    account_name: Option<&str>,
    name: &str,
    address: &str,
    child: &impl IsA<gtk::Widget>,
) -> gtk::Button {
    let button = gtk::Button::builder().child(child).css_classes(["flat", "person"]).valign(gtk::Align::Center).build();
    // By the card's name where the address is on one (`cera_core::card_names`), following a card renamed.
    {
        let (user_id, name, address) = (user_id.map(str::to_owned), name.to_owned(), address.to_owned());
        crate::card_names::follow(&button, move |button, names| {
            let shown = names.name(user_id.as_deref(), &name, &address);
            let who = if shown.is_empty() || shown == address { address.clone() } else { format!("{shown}, {address}") };
            button.set_tooltip_text(Some(&format!("Actions for {who}")));
            button.update_property(&[gtk::accessible::Property::Label(&format!("Actions for {who}"))]);
        });
    }
    let person = Rc::new(Person {
        name: name.to_owned(),
        address: address.to_owned(),
        user_id: user_id.map(str::to_owned),
        account_name: account_name.map(str::to_owned),
    });
    let host = host.clone();
    // A read of the store under way, so a second click while it lasts opens no second popover.
    let reading = Rc::new(Cell::new(false));
    // Made as it opens, so the contacts known by then say what the person is.
    button.connect_clicked(move |button| match &host {
        Host::Mail(window) => {
            let in_contacts = window.is_contact(&person.address);
            open(button, &host, &person, in_contacts);
        }
        Host::Elsewhere(elsewhere) => {
            if reading.replace(true) {
                return;
            }
            let accounts = (elsewhere.accounts)();
            let address = person.address.clone();
            let (button, host, person, reading) = (button.clone(), host.clone(), Rc::clone(&person), Rc::clone(&reading));
            crate::tasks::run(
                async move {
                    for account in accounts {
                        if account.contacts().await.unwrap_or_default().iter().any(|contact| has_address(&contact.emails, &address)) {
                            return true;
                        }
                    }
                    false
                },
                move |in_contacts| {
                    reading.set(false);
                    if button.is_mapped() {
                        open(&button, &host, &person, in_contacts);
                    }
                },
            );
        }
    });
    button
}

/// Whether `emails` (a contact's) hold `address`, as Proton compares addresses: without regard to case.
fn has_address(emails: &[String], address: &str) -> bool {
    emails.iter().any(|email| email.trim().eq_ignore_ascii_case(address.trim()))
}

/// The person a popover is for.
struct Person {
    name: String,
    address: String,
    /// The account the person was met in.
    user_id: Option<String>,
    /// That account's name, said in the popover when several are open.
    account_name: Option<String>,
}

/// Opens the person's popover on `button`, `in_contacts` saying whether they are a contact.
fn open(button: &gtk::Button, host: &Host, person: &Rc<Person>, in_contacts: bool) {
    let acting = {
        let (host, person, button) = (host.clone(), Rc::clone(person), button.downgrade());
        move |id: &str| {
            if let Some(button) = button.upgrade() {
                act(&host, &button, id, &person);
            }
        }
    };
    let popover = popover(person, in_contacts, acting);
    popover.set_parent(button);
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        gtk::glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}

/// What a row of the popover does, by its ID, for `person` on `button`.
fn act(host: &Host, button: &gtk::Button, id: &str, person: &Person) {
    let Person { name, address, user_id, .. } = person;
    let elsewhere = match host {
        Host::Mail(window) => {
            window.person_act(id, name, address, user_id.as_deref());
            return;
        }
        Host::Elsewhere(elsewhere) => elsewhere,
    };
    if id == "act:events-with" {
        // Go To at the events with them, over the window the name is in, the person's actions behind it.
        let learned = crate::goto::Learned::open("goto.json");
        let known = crate::one_list::person(name, address, user_id.as_deref());
        if let Some(events) = crate::one_list::act_on_person(&known, id, &learned)
            && let Some(window) = button.root().and_downcast::<gtk::Window>()
        {
            let person = crate::one_list::person_level(known, &learned);
            crate::goto::GoTo::new().open_levels(&window, vec![person, events], "");
        }
        return;
    }
    if id == "act:copy-address" {
        button.clipboard().set_text(address);
        (elsewhere.toast)("Address copied");
        return;
    }
    // Another window comes forward: the popover the name sat in (an event's) has done its work.
    if let Some(outer) = button.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
        outer.popdown();
    }
    let (name, address, user_id) = (name.clone(), address.clone(), user_id.clone());
    match id {
        "act:show-mail" => crate::application::in_mail(move |mail| mail.search_for(&address)),
        // From the account the person was met in, where Mail has it open; else as New Message chooses.
        "act:new-message" => crate::application::in_mail(move |mail| mail.new_message_to_from(user_id.as_deref().unwrap_or_default(), &address)),
        "act:show-contact" => crate::contacts::show_address(&address),
        "act:edit-contact" => crate::contacts::edit_address(&address),
        "act:add-contact" => crate::contacts::add_person(if name.contains('@') { "" } else { &name }, &address, user_id.as_deref()),
        "act:new-event-with" => crate::calendar::with_mail::new_event_with(user_id, name, address),
        _ => {}
    }
}

/// What the person's actions are decided over: an address, whether they are a contact, the events found with them.
fn facts(address: &str, in_contacts: bool) -> PersonFacts {
    PersonFacts { has_address: true, in_contacts, events: crate::calendar::goto::count_with(address) }
}

/// What the popover says of the name a message or an event gave, under the card's name.
fn given_words(given: &str) -> String {
    format!("Named \u{201c}{given}\u{201d} here")
}

fn popover(person: &Person, in_contacts: bool, act: impl Fn(&str) + 'static) -> gtk::Popover {
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(6).margin_end(6).margin_bottom(6).build();
    // The card's name where the address is on one, with the name the message or the event gave under it when it
    // differs (DESIGN.md, "A person's name"); else the name given, or the address.
    let names = crate::card_names::get();
    let user_id = person.user_id.as_deref();
    let (name, address) = (person.name.as_str(), person.address.as_str());
    let named = names.name(user_id, name, address);
    let shown = if named.is_empty() { address } else { named.as_str() };
    head.append(&gtk::Label::builder().label(shown).xalign(0.0).css_classes(["heading"]).selectable(false).build());
    if let Some(given) = names.given_aside(user_id, name, address) {
        head.append(&gtk::Label::builder().label(given_words(&given)).xalign(0.0).css_classes(["dimmed", "caption"]).build());
    }
    if shown != address {
        head.append(&gtk::Label::builder().label(address).xalign(0.0).css_classes(["dimmed"]).build());
    }
    if let Some(account) = &person.account_name {
        head.append(&gtk::Label::builder().label(account).xalign(0.0).css_classes(["dimmed", "caption"]).build());
    }
    content.append(&head);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).activate_on_single_click(true).build();
    list.update_property(&[gtk::accessible::Property::Label("Actions")]);
    let popover = gtk::Popover::builder().child(&content).build();
    // The same rows as Mail's whichever window the name is in (Go To's rule 3).
    for row in person_actions(facts(&person.address, in_contacts)) {
        let content = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        content.append(&gtk::Label::builder().label(&row.title).xalign(0.0).hexpand(true).build());
        // Rule 2's "›", as GNOME draws it: Enter opens a list (Go To, at that list).
        if row.opens {
            content.append(&gtk::Image::builder().icon_name("go-next-symbolic").css_classes(["dimmed"]).build());
        }
        let line = gtk::ListBoxRow::builder().child(&content).build();
        line.update_property(&[gtk::accessible::Property::Label(&row.spoken(None))]);
        line.set_widget_name(&row.id);
        list.append(&line);
    }
    {
        let popover = popover.clone();
        list.connect_row_activated(move |_, row| {
            popover.popdown();
            act(&row.widget_name());
        });
    }
    // The first row is where Enter acts from the start (the list's first row, as Go To highlights its first).
    if let Some(first) = list.row_at_index(0) {
        list.select_row(Some(&first));
        let first = first.clone();
        popover.connect_map(move |_| {
            first.grab_focus();
        });
    }
    content.append(&list);
    popover
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn person(name: &str, address: &str) -> Person {
        Person { name: name.to_owned(), address: address.to_owned(), user_id: Some("u".to_owned()), account_name: None }
    }

    fn rows_of(popover: &gtk::Popover) -> (gtk::ListBox, Vec<String>) {
        let content = popover.child().and_downcast::<gtk::Box>().expect("the popover's column");
        let list = content.last_child().and_downcast::<gtk::ListBox>().expect("the actions");
        let mut ids = Vec::new();
        let mut at = 0;
        while let Some(row) = list.row_at_index(at) {
            ids.push(row.widget_name().to_string());
            at += 1;
        }
        (list, ids)
    }

    /// The popover's rows are the core's person actions in the core's order, a contact's and another's alike, wherever
    /// the name is; the first is chosen, so Enter acts on it, and a row acts by its ID.
    #[test]
    fn the_rows_are_the_cores_and_act_by_their_id() {
        crate::gtk_test::run("the_rows_are_the_cores_and_act_by_their_id", || {
            for in_contacts in [true, false] {
                let acted = Rc::new(RefCell::new(Vec::<String>::new()));
                let kept = Rc::clone(&acted);
                let popover = popover(&person("Anna Berg", "anna@example.com"), in_contacts, move |id| kept.borrow_mut().push(id.to_owned()));
                // In a window, as on a name: a row acting closes the popover, which asks its window for the focus.
                let anchor = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let window = gtk::Window::builder().child(&anchor).build();
                popover.set_parent(&anchor);
                let (list, ids) = rows_of(&popover);
                let core: Vec<String> = person_actions(facts("anna@example.com", in_contacts)).into_iter().map(|row| row.id).collect();
                assert_eq!(ids, core);
                assert_eq!(list.selected_row().map(|row| row.index()), Some(0), "Enter acts on the first row");
                let last = list.row_at_index(i32::try_from(ids.len()).expect("a few rows") - 1).expect("a last row");
                last.emit_activate();
                assert_eq!(*acted.borrow(), vec!["act:copy-address".to_owned()]);
                popover.unparent();
                window.destroy();
            }
        });
    }

    /// The head names the person, then the address when a name is given, then the account when several are open.
    #[test]
    fn the_head_names_the_person_and_their_address() {
        crate::gtk_test::run("the_head_names_the_person_and_their_address", || {
            let labels = |popover: &gtk::Popover| {
                let content = popover.child().and_downcast::<gtk::Box>().expect("the popover's column");
                let head = content.first_child().expect("the head");
                let mut said = Vec::new();
                let mut child = head.first_child();
                while let Some(label) = child {
                    said.push(label.downcast_ref::<gtk::Label>().expect("a label").label().to_string());
                    child = label.next_sibling();
                }
                said
            };
            let mut named = person("Anna Berg", "anna@example.com");
            named.account_name = Some("Work".to_owned());
            assert_eq!(labels(&popover(&named, true, |_| {})), ["Anna Berg", "anna@example.com", "Work"]);
            assert_eq!(labels(&popover(&person("", "anna@example.com"), false, |_| {})), ["anna@example.com"]);
        });
    }

    /// A person whose address is on a card is named by it, the name given said under it when it differs; renamed,
    /// the next opening says the new name.
    #[test]
    fn the_head_names_a_contact_by_the_card() {
        crate::gtk_test::run("the_head_names_a_contact_by_the_card", || {
            let labels = |popover: &gtk::Popover| {
                let content = popover.child().and_downcast::<gtk::Box>().expect("the popover's column");
                let head = content.first_child().expect("the head");
                let mut said = Vec::new();
                let mut child = head.first_child();
                while let Some(label) = child {
                    said.push(label.downcast_ref::<gtk::Label>().expect("a label").label().to_string());
                    child = label.next_sibling();
                }
                said
            };
            let card = |name: &str| cera_core::contacts::ContactRow { id: 1, name: name.to_owned(), emails: vec!["Anna@Example.com".to_owned()] };
            crate::card_names::set_for_test(cera_core::card_names::CardNames::of([("u".to_owned(), vec![card("Dr. Anna Berg, PhD")])]));
            assert_eq!(labels(&popover(&person("Anna B.", "anna@example.com"), true, |_| {})), ["Dr. Anna Berg, PhD", "Named \u{201c}Anna B.\u{201d} here", "anna@example.com"]);
            // The name given is the card's: nothing to say aside.
            assert_eq!(labels(&popover(&person("dr. anna berg, phd", "anna@example.com"), true, |_| {})), ["Dr. Anna Berg, PhD", "anna@example.com"]);
            crate::card_names::set_for_test(cera_core::card_names::CardNames::of([("u".to_owned(), vec![card("Anna Lind")])]));
            assert_eq!(labels(&popover(&person("", "anna@example.com"), true, |_| {})), ["Anna Lind", "anna@example.com"]);
            crate::card_names::set_for_test(cera_core::card_names::CardNames::default());
        });
    }

    /// A name outside Mail says whom it is for, and a click opens its popover once the stores are read (none here, no
    /// account being open), with Add to Contacts… for a person who is no contact.
    #[test]
    fn a_name_elsewhere_opens_its_popover() {
        crate::gtk_test::run("a_name_elsewhere_opens_its_popover", || {
            let toasts = Rc::new(RefCell::new(Vec::<String>::new()));
            let said = Rc::clone(&toasts);
            let host = Host::elsewhere(Vec::new, move |text| said.borrow_mut().push(text.to_owned()));
            let label = gtk::Label::new(Some("Anna: going"));
            let button = button_in(&host, Some("u"), None, "Anna Berg", "anna@example.com", &label);
            assert_eq!(button.tooltip_text().as_deref(), Some("Actions for Anna Berg, anna@example.com"));
            let window = gtk::Window::builder().child(&button).build();
            window.present();
            button.emit_clicked();
            let context = gtk::glib::MainContext::default();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let found = loop {
                if let Some(popover) = button.last_child().and_downcast::<gtk::Popover>() {
                    break popover;
                }
                assert!(std::time::Instant::now() < until, "the popover opened");
                context.iteration(false);
            };
            let (list, ids) = rows_of(&found);
            assert!(ids.iter().any(|id| id == "act:add-contact") && !ids.iter().any(|id| id == "act:show-contact"));
            // Copy Address copies and says so in the window it was copied in.
            list.row_at_index(i32::try_from(ids.len()).expect("a few rows") - 1).expect("Copy Address").emit_activate();
            assert_eq!(*toasts.borrow(), vec!["Address copied".to_owned()]);
            // The popover closed goes from its name once the loop is idle, before the window does.
            while button.last_child().and_downcast::<gtk::Popover>().is_some() {
                assert!(std::time::Instant::now() < until, "the popover went");
                context.iteration(false);
            }
            window.close();
        });
    }

    /// A name's button says whom it is for by the card's name, and again when the card is renamed (a head built before
    /// the names were first read is named once they are).
    #[test]
    fn a_names_button_follows_the_card() {
        crate::gtk_test::run("a_names_button_follows_the_card", || {
            use cera_core::card_names::CardNames;
            let card = |name: &str| cera_core::contacts::ContactRow { id: 1, name: name.to_owned(), emails: vec!["anna@example.com".to_owned()] };
            crate::card_names::set_for_test(CardNames::default());
            let host = Host::elsewhere(Vec::new, |_| {});
            let button = button_in(&host, Some("u"), None, "Anna B.", "anna@example.com", &gtk::Label::new(Some("Anna")));
            assert_eq!(button.tooltip_text().as_deref(), Some("Actions for Anna B., anna@example.com"));
            crate::card_names::set_for_test(CardNames::of([("u".to_owned(), vec![card("Dr. Anna Berg")])]));
            assert_eq!(button.tooltip_text().as_deref(), Some("Actions for Dr. Anna Berg, anna@example.com"));
            crate::card_names::set_for_test(CardNames::default());
            assert_eq!(button.tooltip_text().as_deref(), Some("Actions for Anna B., anna@example.com"));
        });
    }

    #[test]
    fn a_contact_is_found_by_any_of_its_addresses_in_any_case() {
        let emails = ["anna@work.example".to_owned(), "Anna@Example.com".to_owned()];
        assert!(has_address(&emails, "anna@example.com"));
        assert!(has_address(&emails, " ANNA@WORK.EXAMPLE "));
        assert!(!has_address(&emails, "bob@example.com"));
    }
}
