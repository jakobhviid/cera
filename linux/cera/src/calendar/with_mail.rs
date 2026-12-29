//! Between mail and events, both ways (DESIGN.md, "Moving between the windows", 3, and "What an event made from a
//! message keeps"), on the core's `cera_core::calendar::messages`:
//! - **New Event from Message…** (the conversation's menu, Go To with a conversation shown): the full form for a new
//!   event in the message's account, titled by its subject, its people invited (the sender, To and Cc, never the
//!   person or a blind copy), a plain line in its notes naming the message, and the time the subject says or the
//!   next whole hour. Nothing is made until Save, which asks before it mails the invitations, as any new event's form.
//! - **New Event With…** on a person (Go To's person list, the person popover, a contact's card and Go To row): the
//!   same form with them invited.
//! - **Email Attendees…** on an event (the popover, the form's Attendees, Go To's event row): a composer to the
//!   organiser and every attendee, never the person, the event's title as its subject.
//! - **Show Message** on an event made from a message: the message its line names, opened in Mail.
//! - **Contacts dragged** from the Contacts window (`docs/design/drag-and-drop.md`, section 4): onto the grid, the same
//!   form at the time dropped on with them invited, a ghost showing that time while the drag is over the grid; onto
//!   the form's Attendees, each becomes an attendee as typing them would.
//!
//! Each reads the store only; the form's Save costs what any event made costs, and the composer what any new message
//! costs. Flatpak impact: none (no new file, portal or service).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::{CalendarInfo, EventFields, Invitee, When};
use cera_core::core::OpenAccount;
use gtk::gdk;
use jiff::ToSpan as _;

use super::views::{Hit, when_text};
use super::{CalendarWindow, Item};
use crate::tasks;

/// The calendar a new event of `user_id`'s goes to: the account's default among those shown (Proton's, else the first
/// of the person's own), else among all it can write to. None where the account has none it can write to.
fn calendar_of(window: &CalendarWindow, user_id: &str) -> Option<CalendarInfo> {
    let calendars = window.accounts().into_iter().find(|calendars| calendars.account.user_id == user_id)?.calendars;
    let settings = window.calendar_settings_of(user_id);
    let shown: Vec<CalendarInfo> = calendars.iter().filter(|calendar| window.is_shown(user_id, calendar)).cloned().collect();
    cera_core::calendar::default_calendar(&shown, settings.as_ref())
        .or_else(|| cera_core::calendar::default_calendar(&calendars, settings.as_ref()))
        .cloned()
}

/// The next whole hour, for an hour: where a new event starts when nothing says otherwise.
fn next_hour(window: &CalendarWindow) -> When {
    let now = jiff::Timestamp::now().to_zoned(window.zone_of());
    let start = now.with().minute(0).second(0).subsec_nanosecond(0).build().map_or_else(|_| now.clone(), |hour| hour.checked_add(1.hour()).unwrap_or(hour));
    let end = start.checked_add(1.hour()).unwrap_or_else(|_| start.clone());
    When::Timed { start, end }
}

/// Opens the form for a new event in `user_id`'s calendar, filled with `fields`, `people` naming the invitees' tokens.
fn open_form(window: &CalendarWindow, user_id: &str, fields: EventFields, people: &[cera_calendar::quick::Contact]) {
    match calendar_of(window, user_id) {
        Some(calendar) => super::form::show_new(window, user_id, &calendar, fields, people),
        None => window.toast("This account has no calendar that can take new events"),
    }
}

/// New Event from Message…: the message `message` of `open` read from the store, then the Calendar window's form
/// filled from it.
pub fn new_event_from_message(open: Arc<OpenAccount>, message: u64) {
    let user_id = open.user_id.clone();
    let zone = jiff::tz::TimeZone::system();
    tasks::run(async move { open.event_from_message(message, &zone).await }, move |read| {
        let made = match read {
            Ok(made) => made,
            Err(problem) => return crate::application::toast_in_front(&format!("The message could not be read: {problem}")),
        };
        crate::application::in_calendar(move |window| {
            let subject = super::quick::read(window, &made.subject).and_then(|read| cera_core::calendar::time_in_subject(&read.reading, jiff::Timestamp::now()));
            let fields = made.fields(subject.unwrap_or_else(|| next_hour(window)));
            let people: Vec<cera_calendar::quick::Contact> =
                made.people.iter().map(|person| cera_calendar::quick::Contact { name: person.name.clone(), email: person.address.clone() }).collect();
            open_form(window, &user_id, fields, &people);
        });
    });
}

/// New Event from Message… in the Mail window: on the conversation's newest message, as Reply answers it.
pub fn from_mail_window(window: &crate::mail_window::MailWindow) {
    match window.shown_message() {
        Some((open, message)) => new_event_from_message(open, message),
        None => window.toast("The conversation is still opening"),
    }
}

/// New Event With…: the Calendar window's form for a new event with `address` (called `name`) invited, in `user_id`'s
/// calendar where the person was met in an account (a contact's, a message's), else where New Event puts one.
pub fn new_event_with(user_id: Option<String>, name: String, address: String) {
    crate::application::in_calendar(move |window| {
        let when = next_hour(window);
        invite(window, user_id, when, vec![(name, address)]);
    });
}

/// The form for a new event at `when` with `people` (each a name and an address) invited, unsaved: in `user_id`'s
/// default calendar where that account has one that takes new events, else where New Event puts one.
fn invite(window: &CalendarWindow, user_id: Option<String>, when: When, people: Vec<(String, String)>) {
    let Some(user_id) = account_for(window, user_id) else {
        window.toast("No calendar shown can take new events");
        return;
    };
    let people = invitees(people);
    let fields = EventFields {
        title: String::new(),
        location: String::new(),
        description: String::new(),
        when,
        repeat: None,
        reminders: None,
        attendees: people.iter().map(|person| Invitee::new(person.email.clone())).collect(),
        conference: None,
    };
    open_form(window, &user_id, fields, &people);
}

/// The account a new event with people goes to: `user_id`'s where it has a calendar that takes new events, else the
/// one New Event uses.
fn account_for(window: &CalendarWindow, user_id: Option<String>) -> Option<String> {
    user_id.filter(|user_id| calendar_of(window, user_id).is_some()).or_else(|| super::edit::new_event_calendar(window).map(|(user_id, _)| user_id))
}

/// People to invite as the form's tokens name them: an address once, a name only where it is not an address.
fn invitees(people: Vec<(String, String)>) -> Vec<cera_calendar::quick::Contact> {
    let mut found: Vec<cera_calendar::quick::Contact> = Vec::new();
    for (name, address) in people {
        let address = address.trim().to_owned();
        if address.is_empty() || found.iter().any(|known| known.email.eq_ignore_ascii_case(&address)) {
            continue;
        }
        let name = if name.eq_ignore_ascii_case(&address) || name.contains('@') { String::new() } else { name.trim().to_owned() };
        found.push(cera_calendar::quick::Contact { name, email: address });
    }
    found
}

/// The time an event made by dropping people at `hit` takes: in the hours, an hour from the half hour under the
/// pointer; on a day (the all-day row, Month), that day, all day, as a double click there makes. `zone` is the
/// person's, in which the grid's minutes are.
pub(super) fn dropped_when(hit: Hit, zone: &jiff::tz::TimeZone) -> Option<Times> {
    match hit {
        Hit::Time(at) => {
            let start = at.div_euclid(30) * 30;
            cera_calendar::editing::timed(start, start + cera_calendar::editing::DEFAULT_LENGTH, zone).ok()
        }
        Hit::Day(_, day) => Some(Times::AllDay { first: day, last: day }),
    }
}

/// Cera's own drag of contacts, when it holds anyone with an address.
fn contacts_dragged() -> Option<crate::contacts::Dragged> {
    crate::contacts::dragged().filter(|dragged| !dragged.people.is_empty())
}

/// The grid takes contacts dragged from the Contacts window (`docs/design/drag-and-drop.md`, "A contact onto the
/// grid"): while over it, a ghost in the calendar's colour shows the time their event would take ("With Anna Berg",
/// "14:30 to 15:30"); dropped, the full form for a new event at that time opens with them invited, in their account's
/// calendar where it takes new events. Nothing is made or sent until Save, which asks before it mails anyone. Only
/// that drag is taken, and only with someone with an address in it: an `.ics` from outside is the import's
/// (`import::take_drops`, which refuses Cera's own drags), and other text shows no drop.
pub fn take_contacts_on_grid(window: &CalendarWindow) {
    let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    target.connect_accept(|_, drop| drop.drag().is_some() && contacts_dragged().is_some());
    let ghost: Rc<RefCell<Option<gtk::Label>>> = Rc::default();
    let at = {
        let (window, ghost) = (window.clone(), Rc::clone(&ghost));
        move |x: f64, y: f64| -> Option<Times> {
            let host: gtk::Widget = window.host().clone().upcast();
            let hit = window.shown_view().as_ref().and_then(|view| view.hit(&host, x, y));
            let when = hit.and_then(|hit| dropped_when(hit, &window.zone_of()));
            match (&when, contacts_dragged()) {
                (Some(times), Some(dragged)) => show_ghost(&window, &ghost, times, &dragged),
                _ => hide_ghost(&window, &ghost),
            }
            when
        }
    };
    let at = Rc::new(at);
    {
        let at = Rc::clone(&at);
        target.connect_enter(move |_, x, y| if at(x, y).is_some() { gdk::DragAction::COPY } else { gdk::DragAction::empty() });
    }
    {
        let at = Rc::clone(&at);
        target.connect_motion(move |_, x, y| if at(x, y).is_some() { gdk::DragAction::COPY } else { gdk::DragAction::empty() });
    }
    {
        let (window, ghost) = (window.clone(), Rc::clone(&ghost));
        target.connect_leave(move |_| hide_ghost(&window, &ghost));
    }
    {
        let (window, ghost) = (window.clone(), Rc::clone(&ghost));
        target.connect_drop(move |_, _, x, y| {
            let (when, dragged) = (at(x, y), contacts_dragged());
            hide_ghost(&window, &ghost);
            let (Some(when), Some(dragged)) = (when, dragged) else { return false };
            invite(&window, dragged.user_id, when.into(), dragged.people);
            true
        });
    }
    window.host().add_controller(target);
}

/// Shows the dropped people's ghost over `times`, in the colour of the calendar their event would go to.
fn show_ghost(window: &CalendarWindow, ghost: &Rc<RefCell<Option<gtk::Label>>>, times: &Times, dragged: &crate::contacts::Dragged) {
    let label = ghost.borrow_mut().get_or_insert_with(|| super::drag::ghost_label(window)).clone();
    let colour = account_for(window, dragged.user_id.clone())
        .and_then(|user_id| calendar_of(window, &user_id))
        .map_or_else(|| "#273EB2".to_owned(), |calendar| calendar.color);
    let words = format!("{}\n{}", with_whom(&dragged.people), when_text(times, &window.zone_of()));
    let (area, start, end) = super::drag::area_of(window, times);
    super::drag::place_label(window, &label, area, start, end, &words, &colour);
}

fn hide_ghost(window: &CalendarWindow, ghost: &Rc<RefCell<Option<gtk::Label>>>) {
    if let Some(label) = ghost.borrow_mut().take()
        && label.parent().is_some()
    {
        window.ghost_layer().remove(&label);
    }
}

/// Whom a dropped event invites, as its ghost says it: "With Anna Berg", "With Anna Berg and 2 others".
fn with_whom(people: &[(String, String)]) -> String {
    let first = people.first().map(|(name, address)| if name.trim().is_empty() { address.as_str() } else { name.as_str() }).unwrap_or_default();
    match people.len() {
        0 | 1 => format!("With {first}"),
        2 => format!("With {first} and 1 other"),
        count => format!("With {first} and {} others", count - 1),
    }
}

/// An event's Attendees take contacts dragged from the Contacts window anywhere over them, not only over the field:
/// each becomes an attendee as typing them would (`recipients`, whose own field takes address text too).
pub fn take_contacts(widget: &gtk::Widget, attendees: &crate::composer::recipients::Recipients) {
    let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    target.connect_accept(|_, drop| drop.drag().is_some() && contacts_dragged().is_some());
    let attendees = attendees.clone();
    target.connect_drop(move |_, _, _, _| {
        let Some(dragged) = contacts_dragged() else { return false };
        let people: Vec<cera_core::recipients::Address> =
            invitees(dragged.people).into_iter().map(|person| cera_core::recipients::Address { name: person.name, email: person.email }).collect();
        attendees.add_people(&people);
        true
    });
    widget.add_controller(target);
}

/// Email Attendees…: a composer in Mail from the event's account to its organiser and attendees (never the person),
/// the event's title as the subject.
pub fn email_attendees(open: Arc<OpenAccount>, item: &Item) {
    let (user_id, occurrence) = (item.user_id.clone(), item.occurrence.clone());
    let subject = occurrence.summary.trim().to_owned();
    tasks::run(async move { open.attendees_to_email(&occurrence).await }, move |found| {
        let to = match found {
            Ok(to) if !to.is_empty() => to,
            Ok(_) => return crate::application::toast_in_front("This event invites no one else"),
            Err(problem) => return crate::application::toast_in_front(&format!("The attendees could not be read: {problem}")),
        };
        // A composer alone (`cera_core::one_list::needs`), the Mail window left as it was.
        crate::application::with_mail_for(cera_core::one_list::Needs::Composer, move |mail| {
            match mail.opened().iter().position(|(account, _)| account.user_id == user_id) {
                Some(at) => crate::composer::Composer::new_message_about(mail, at, to, subject),
                None => mail.toast("The event’s account is not open in Mail"),
            }
        });
    });
}

/// Show Message: the message the line in `item`'s notes names, found among the account's mail on this computer and
/// opened in Mail; a toast where it is not kept here.
pub fn show_message(open: Arc<OpenAccount>, item: &Item) {
    let user_id = item.user_id.clone();
    let notes = item.occurrence.description.clone().unwrap_or_default();
    // From Go To from anywhere, in a viewer of its own (`cera_core::one_list::needs`).
    let alone = crate::goto::acting_alone();
    tasks::run(async move { open.message_named_in(&notes).await }, move |found| match found {
        Ok(Some(row)) if alone => crate::application::with_mail_for(cera_core::one_list::Needs::Viewer, move |mail| {
            if !mail.view_message(&user_id, row) {
                crate::application::toast_in_front("The message’s account is not open in Mail");
            }
        }),
        Ok(Some(row)) => crate::application::in_mail(move |mail| {
            if !mail.show_message(&user_id, row) {
                mail.toast("The message’s account is not open in Mail");
            }
        }),
        Ok(None) => crate::application::toast_in_front("The message is not in this account’s mail on this computer"),
        Err(problem) => crate::application::toast_in_front(&format!("The message could not be found: {problem}")),
    });
}

/// Whether `item`'s notes name the message it was made from.
pub fn from_message(item: &Item) -> bool {
    item.occurrence.description.as_deref().and_then(cera_core::calendar::named_message).is_some()
}

/// Whether `item` invites anyone besides the person (an organiser or attendees): the account's own addresses are not
/// known here without a read, so the organiser counts only when the person is not organising.
pub fn has_others(item: &Item) -> bool {
    let occurrence = &item.occurrence;
    !occurrence.attendees.is_empty() || (occurrence.invited.is_some() && occurrence.organizer.is_some())
}

/// What a popover's mail line does, on the event's account.
type MailAct = fn(Arc<OpenAccount>, &Item);

/// The popover's lines for mail: Show Message on an event made from a message, Email Attendees… on one that invites
/// anyone.
pub fn popover_lines(window: &CalendarWindow, item: &Item, column: &gtk::Box) {
    let buttons: [(&str, bool, MailAct); 2] = [("Show Message", from_message(item), show_message), ("Email Attendees…", has_others(item), email_attendees)];
    for (label, shown, run) in buttons {
        if !shown {
            continue;
        }
        let button = super::fields::action(label);
        let (window, item) = (window.clone(), item.clone());
        button.connect_clicked(move |button| {
            if let Some(popover) = button.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
                popover.popdown();
            }
            if let Some(open) = super::edit::account(&window, &item.user_id) {
                run(open, &item);
            }
        });
        column.append(&super::fields::row(None, &button));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(description: Option<&str>, attendees: usize, invited: bool) -> Item {
        let person = |email: &str| cera_core::invitations::Person { name: None, email: email.to_owned() };
        let when = cera_calendar::recurrence::When::AllDay { first: jiff::civil::date(2027, 1, 29), last: jiff::civil::date(2027, 1, 29) };
        Item {
            user_id: "u".into(),
            calendar: CalendarInfo {
                id: "c".into(),
                name: "Work".into(),
                color: "#273EB2".into(),
                kind: cera_core::calendar::CalendarKind::Mine,
                email: "me@proton.me".into(),
                owner: "me@proton.me".into(),
                shown_at_proton: true,
                member_id: "m".into(),
                description: String::new(),
                writable: true,
                disabled: false,
            },
            whose: None,
            occurrence: cera_core::calendar::EventOccurrence {
                calendar_id: "c".into(),
                event_id: "e".into(),
                summary: "Lunch".into(),
                location: None,
                description: description.map(str::to_owned),
                recurring: false,
                changed_occurrence: false,
                cancelled: false,
                occurrence: cera_calendar::recurrence::Occurrence { moment: cera_calendar::recurrence::Moment::Day(jiff::civil::date(2027, 1, 29)), when: when.clone() },
                organizer: Some(person("boss@example.com")),
                attendees: (0..attendees).map(|n| cera_core::calendar::Attendee { person: person(&format!("a{n}@example.com")), answer: None }).collect(),
                invited: invited.then_some(cera_core::calendar::Invited { answer: None }),
                link: None,
                conference: false,
                waiting: false,
                created: 0,
                refused: None,
                booked: None,
            },
            laid: cera_calendar::view::event_of(&when, &jiff::tz::TimeZone::UTC),
        }
    }

    /// A drop in the hours makes an hour from the half hour under the pointer, in the person's zone; a drop on a day
    /// (the all-day row, Month) that day, all day.
    #[test]
    fn a_drop_takes_the_half_hour_under_it_or_the_day() {
        let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let day = jiff::civil::date(2027, 1, 29);
        let at = |hour: i64, minute: i64| cera_calendar::view::start_of(day) + hour * 60 + minute;
        for (minute, start) in [(0, 0), (14, 0), (29, 0), (30, 30), (59, 30)] {
            let Some(Times::Timed { start: from, end }) = dropped_when(Hit::Time(at(14, minute)), &zone) else { panic!("a timed hour") };
            assert_eq!((from.hour(), from.minute()), (14, start));
            assert_eq!(end.duration_since(&from).as_mins(), 60);
            assert_eq!(from.time_zone(), &zone);
        }
        for kind in [super::super::views::AreaKind::AllDay, super::super::views::AreaKind::Month] {
            assert_eq!(dropped_when(Hit::Day(kind, day), &zone), Some(Times::AllDay { first: day, last: day }));
        }
    }

    /// People dropped are invited once each by address, named only where the name is no address; the ghost says
    /// whom.
    #[test]
    fn people_dropped_are_invited_once_each() {
        let people = vec![
            ("Anna Berg".to_owned(), "anna@example.com".to_owned()),
            ("Anna".to_owned(), "ANNA@example.com".to_owned()),
            ("bob@example.com".to_owned(), " bob@example.com ".to_owned()),
        ];
        let found: Vec<(String, String)> = invitees(people.clone()).into_iter().map(|person| (person.name, person.email)).collect();
        assert_eq!(found, [("Anna Berg".to_owned(), "anna@example.com".to_owned()), (String::new(), "bob@example.com".to_owned())]);
        assert_eq!(with_whom(&people[..1]), "With Anna Berg");
        assert_eq!(with_whom(&people[..2]), "With Anna Berg and 1 other");
        assert_eq!(with_whom(&people), "With Anna Berg and 2 others");
    }

    /// Show Message is offered only where the notes carry Cera's line with a Message-ID; Email Attendees… only where
    /// the event invites someone besides the person.
    #[test]
    fn the_popover_offers_what_the_event_can_do() {
        let line = "From the message “Lunch?” from Anna, 28 December 2026 (Message-ID: <a@b>)";
        assert!(from_message(&item(Some(&format!("Bring slides.\n{line}")), 0, false)));
        assert!(!from_message(&item(Some("Bring slides."), 0, false)));
        assert!(!from_message(&item(None, 0, false)));
        assert!(has_others(&item(None, 2, false)), "attendees to write to");
        assert!(!has_others(&item(None, 0, false)), "one's own event, no one invited");
        assert!(has_others(&item(None, 0, true)), "an invitation: its organiser");
    }
}
