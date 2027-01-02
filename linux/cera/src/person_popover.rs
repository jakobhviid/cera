//! The person popover on a name (DESIGN.md, "Moving between the windows", 1): the sender and recipients in a message's
//! head, and an event's attendees and organiser in the Calendar window's popover and form. A click, or Enter or Space
//! with the name focused, opens the person's actions, the core's one list (`cera_core::one_list::person_actions`) so
//! Go To's list and every popover agree in rows, titles and order: Show Mail, New Message, Show Contact and Edit Contact
//! for a contact or Add to Contacts… for a person who is not, New Event With…, Events "›" where events with them were
//! found, Copy Address. A popover cannot hold a level: Events opens Go To at the events with them, the person's
//! actions behind it, so Escape goes back to those. Its top is the person's card
//! (`crate::person_card`), read with whether the person is a contact from the open accounts' stores as the popover
//! opens, without asking Proton. Its rows act on Enter or a click, no modifier changing what Enter does (DESIGN.md, "What Go To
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
use cera_core::mail::MessageRow;
use cera_core::one_list::{PersonFacts, person_actions};

use crate::person_card::{Facts, Whom};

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

    /// The accounts open in the window, whose stores the card is read from.
    fn accounts(&self) -> Vec<Arc<OpenAccount>> {
        match self {
            Self::Mail(window) => (0..window.open_account_count()).filter_map(|index| window.open_account(index)).collect(),
            Self::Elsewhere(elsewhere) => (elsewhere.accounts)(),
        }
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

/// The button on a message's sender, `message` in `account`: its card shows the picture the list shows for it, and
/// Add to Contacts… fills the new contact from the signature in it.
pub fn sender_button(window: &MailWindow, account: &Arc<OpenAccount>, account_name: Option<&str>, message: &MessageRow, child: &impl IsA<gtk::Widget>) -> gtk::Button {
    let host = Host::Mail(Box::new(window.clone()));
    let met = Some((Arc::clone(account), message.clone()));
    button_with(&host, Some(&account.user_id), account_name, &message.from_name, &message.from, met, child)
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
    button_with(host, user_id, account_name, name, address, None, child)
}

fn button_with(
    host: &Host,
    user_id: Option<&str>,
    account_name: Option<&str>,
    name: &str,
    address: &str,
    message: Option<(Arc<OpenAccount>, MessageRow)>,
    child: &impl IsA<gtk::Widget>,
) -> gtk::Button {
    let button = gtk::Button::builder().child(child).css_classes(["flat", "person"]).valign(gtk::Align::Center).build();
    // By the card's name where the address is on one (`cera_core::card_names`), following a card renamed.
    {
        let (user_id, name, address) = (user_id.map(str::to_owned), name.to_owned(), address.to_owned());
        crate::card_names::follow(&button, move |button, names| {
            let shown = names.name(user_id.as_deref(), &name, &address);
            let said = cera_core::person_card::actions_for(&shown, &address);
            button.set_tooltip_text(Some(&said));
            button.update_property(&[gtk::accessible::Property::Label(&said)]);
        });
    }
    let person = Rc::new(Person {
        whom: Whom { name: name.to_owned(), address: address.to_owned(), user_id: user_id.map(str::to_owned), account_name: account_name.map(str::to_owned) },
        message,
    });
    let host = host.clone();
    // A read of the store under way, so a second click while it lasts opens no second popover.
    let reading = Rc::new(Cell::new(false));
    button.connect_clicked(move |button| open_on(button.upcast_ref(), &host, &person, &reading));
    button
}

/// Opens `whom`'s popover on `anchor` (a composer's token), as a click on a name does.
pub fn open_person(anchor: &gtk::Widget, host: &Host, whom: Whom) {
    let person = Rc::new(Person { whom, message: None });
    open_on(anchor, host, &person, &Rc::new(Cell::new(false)));
}

/// Shows `whom`'s popover pointing at `at` on `anchor`, as hovering a mention in a draft does (DESIGN.md, "The composer",
/// An @mention; D-0093): the person's card read from the stores, the contact's or Add to Contacts… for an address that
/// is none, and taking no focus, so the typing goes on (no autohide, nothing focused). `shown` is given the popover once
/// it is up, for the caller to close when the pointer leaves or a key is pressed.
pub fn hover_person(anchor: &gtk::Widget, at: gtk::gdk::Rectangle, host: &Host, whom: Whom, shown: impl FnOnce(gtk::Popover) + 'static) {
    let person = Rc::new(Person { whom, message: None });
    let read = crate::person_card::read(host.accounts(), person.whom.user_id.clone(), person.whom.address.clone());
    let (anchor, host) = (anchor.downgrade(), host.clone());
    crate::tasks::run(read, move |facts| {
        let Some(anchor) = anchor.upgrade().filter(gtk::Widget::is_mapped) else { return };
        let in_contacts = facts.in_contacts();
        let acting = {
            let (host, person, anchor) = (host.clone(), Rc::clone(&person), anchor.downgrade());
            move |id: &str| {
                if let Some(anchor) = anchor.upgrade() {
                    act(&host, &anchor, id, &person);
                }
            }
        };
        let popover = popover(&person.whom, &facts, in_contacts, acting, true);
        popover.set_autohide(false);
        popover.set_can_focus(false);
        popover.set_has_arrow(false);
        popover.set_position(gtk::PositionType::Bottom);
        popover.set_halign(gtk::Align::Start);
        popover.set_parent(&anchor);
        popover.set_pointing_to(Some(&at));
        crate::popovers::unparent_when_closed(&popover);
        popover.popup();
        shown(popover);
    });
}

/// Reads the person's card from the stores, then opens the popover on `anchor`, made as it opens so the contacts
/// in the stores by then say what the person is.
fn open_on(anchor: &gtk::Widget, host: &Host, person: &Rc<Person>, reading: &Rc<Cell<bool>>) {
    if reading.replace(true) {
        return;
    }
    let accounts = host.accounts();
    let read = crate::person_card::read(accounts, person.whom.user_id.clone(), person.whom.address.clone());
    let (anchor, host, person, reading) = (anchor.downgrade(), host.clone(), Rc::clone(person), Rc::clone(reading));
    crate::tasks::run(read, move |facts| {
        reading.set(false);
        let Some(anchor) = anchor.upgrade().filter(gtk::Widget::is_mapped) else { return };
        // The stores as read now, fresher than a window's last list of contacts: the card and its rows agree.
        let in_contacts = facts.in_contacts();
        open(&anchor, &host, &person, &facts, in_contacts);
    });
}

/// The person a popover is for.
struct Person {
    whom: Whom,
    /// The message the name sits on, from them, with its account: its picture is the card's, and Add to Contacts…
    /// reads the signature in it.
    message: Option<(Arc<OpenAccount>, MessageRow)>,
}

/// Opens the person's popover on `anchor`, `in_contacts` saying whether they are a contact.
fn open(anchor: &gtk::Widget, host: &Host, person: &Rc<Person>, facts: &Facts, in_contacts: bool) {
    let acting = {
        let (host, person, anchor) = (host.clone(), Rc::clone(person), anchor.downgrade());
        move |id: &str| {
            if let Some(anchor) = anchor.upgrade() {
                act(&host, &anchor, id, &person);
            }
        }
    };
    let popover = popover(&person.whom, facts, in_contacts, acting, false);
    popover.set_parent(anchor);
    crate::popovers::unparent_when_closed(&popover);
    popover.popup();
}

/// What a row of the person pane does, by its ID, for `whom` (met on `message` where there is one): the popover's act.
pub fn act_in(host: &Host, anchor: &gtk::Widget, id: &str, whom: &Whom, message: Option<(Arc<OpenAccount>, MessageRow)>) {
    act(host, anchor, id, &Person { whom: whom.clone(), message });
}

/// Reads whether `whom` is a contact in the open accounts of `host`, from the stores, and gives the facts to `then`.
pub fn read_facts(host: &Host, whom: &Whom, then: impl FnOnce(Facts) + 'static) {
    let read = crate::person_card::read(host.accounts(), whom.user_id.clone(), whom.address.clone());
    crate::tasks::run(read, then);
}

/// What a row of the popover does, by its ID, for `person` on `button`.
fn act(host: &Host, button: &gtk::Widget, id: &str, person: &Person) {
    let Whom { name, address, user_id, .. } = &person.whom;
    // Add to Contacts… on a message from them: the form filled from the signature in it as well, read from the store.
    if id == "act:add-contact"
        && let Some(met) = &person.message
    {
        crate::person_card::add_from_message(met, name, address, user_id.as_deref());
        return;
    }
    let elsewhere = match host {
        Host::Mail(window) => {
            window.person_act(id, name, address, user_id.as_deref());
            return;
        }
        Host::Elsewhere(elsewhere) => elsewhere,
    };
    if id == "act:events-with" || id == "act:add-existing-contact" {
        // Go To at the events with them, or at the contacts the address can join, over the window the name is in, the
        // person's actions behind it.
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

/// The person's actions as rows (the core's `person_actions`, the same in every window), each acting by its ID on a click
/// or Enter. The popover and the person pane both hold this list.
pub fn actions(whom: &Whom, in_contacts: bool, act: impl Fn(&str) + 'static) -> gtk::ListBox {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).activate_on_single_click(true).build();
    list.update_property(&[gtk::accessible::Property::Label("Actions")]);
    // The same rows as Mail's whichever window the name is in (Go To's rule 3).
    for row in person_actions(facts(&whom.address, in_contacts)) {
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
    list.connect_row_activated(move |_, row| act(&row.widget_name()));
    list
}

/// `hover`: the popover of a mention hovered, which takes no focus (the typing goes on), so no row is focused as it opens.
fn popover(whom: &Whom, read: &Facts, in_contacts: bool, act: impl Fn(&str) + 'static, hover: bool) -> gtk::Popover {
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    // The person's card: the picture, the card's name where the address is on one (DESIGN.md, "A person's name"), the
    // title and organisation, the address with its lock and badge, the account, the name given when it differs.
    let card = crate::person_card::card(whom);
    card.fill(read);
    card.widget.set_margin_bottom(6);
    content.append(&card.widget);
    let popover = gtk::Popover::builder().child(&content).build();
    let list = {
        let popover = popover.clone();
        actions(whom, in_contacts, move |id| {
            popover.popdown();
            act(id);
        })
    };
    // The first row is where Enter acts from the start (the list's first row, as Go To highlights its first).
    if let Some(first) = list.row_at_index(0) {
        list.select_row(Some(&first));
        let first = first.clone();
        if !hover {
            popover.connect_map(move |_| {
                first.grab_focus();
            });
        }
    }
    content.append(&list);
    popover
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn person(name: &str, address: &str) -> Whom {
        Whom { name: name.to_owned(), address: address.to_owned(), user_id: Some("u".to_owned()), account_name: None }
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
                let popover = popover(&person("Anna Berg", "anna@example.com"), &Facts::default(), in_contacts, move |id| kept.borrow_mut().push(id.to_owned()), false);
                // In a window, as on a name: a row acting closes the popover, which asks its window for the focus.
                let anchor = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let window = gtk::Window::builder().child(&anchor).build();
                popover.set_parent(&anchor);
                crate::popovers::unparent_when_closed(&popover);
                window.present();
                popover.popup();
                let (list, ids) = rows_of(&popover);
                let core: Vec<String> = person_actions(facts("anna@example.com", in_contacts)).into_iter().map(|row| row.id).collect();
                assert_eq!(ids, core);
                assert_eq!(list.selected_row().map(|row| row.index()), Some(0), "Enter acts on the first row");
                let last = list.row_at_index(i32::try_from(ids.len()).expect("a few rows") - 1).expect("a last row");
                last.emit_activate();
                assert_eq!(*acted.borrow(), vec!["act:copy-address".to_owned()]);
                // Closed by the row, and taken off its anchor after.
                let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
                while std::time::Instant::now() < until {
                    gtk::glib::MainContext::default().iteration(false);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                assert!(!popover.is_visible(), "a row acting closes the popover");
                assert!(popover.parent().is_none(), "taken off its anchor once closed");
                window.destroy();
            }
        });
    }

    /// The popover's top is the person's card (`crate::person_card`): the picture, the name, then the address and the
    /// account when several are open, the card's name with the name given aside; its rows under it.
    #[test]
    fn the_top_is_the_person_s_card() {
        crate::gtk_test::run("the_top_is_the_person_s_card", || {
            let said = |popover: &gtk::Popover| {
                let content = popover.child().and_downcast::<gtk::Box>().expect("the popover's column");
                let card = content.first_child().and_downcast::<gtk::Box>().expect("the card");
                assert!(card.has_css_class("cera-person-card"));
                assert!(card.first_child().is_some_and(|picture| picture.is::<gtk::Overlay>()), "the picture first");
                crate::person_card::said_of(&card)
            };
            crate::card_names::set_for_test(cera_core::card_names::CardNames::default());
            let mut named = person("Anna Berg", "anna@example.com");
            named.account_name = Some("Work".to_owned());
            assert_eq!(said(&popover(&named, &Facts::default(), true, |_| {}, false)), ["Anna Berg", "anna@example.com", "Work"]);
            assert_eq!(said(&popover(&person("", "anna@example.com"), &Facts::default(), false, |_| {}, false)), ["anna@example.com"]);
            let card = |name: &str| cera_core::contacts::ContactRow { id: 1, name: name.to_owned(), emails: vec!["Anna@Example.com".to_owned()] };
            crate::card_names::set_for_test(cera_core::card_names::CardNames::of([("u".to_owned(), vec![card("Dr. Anna Berg, PhD")])]));
            assert_eq!(
                said(&popover(&person("Anna B.", "anna@example.com"), &Facts::default(), true, |_| {}, false)),
                ["Dr. Anna Berg, PhD", "anna@example.com", "Named \u{201c}Anna B.\u{201d} here"]
            );
            // The name given is the card's: nothing to say aside.
            assert_eq!(said(&popover(&person("dr. anna berg, phd", "anna@example.com"), &Facts::default(), true, |_| {}, false)), ["Dr. Anna Berg, PhD", "anna@example.com"]);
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
}
