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
//!
//! Each reads the store only; the form's Save costs what any event made costs, and the composer what any new message
//! costs. Flatpak impact: none (no new file, portal or service).

use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::{CalendarInfo, EventFields, Invitee, When};
use cera_core::core::OpenAccount;
use jiff::ToSpan as _;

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
        let Some(user_id) = user_id.filter(|user_id| super::edit::account(window, user_id).is_some()).or_else(|| super::edit::new_event_calendar(window).map(|(user_id, _)| user_id)) else {
            window.toast("No calendar shown can take new events");
            return;
        };
        let fields = EventFields {
            title: String::new(),
            location: String::new(),
            description: String::new(),
            when: next_hour(window),
            repeat: None,
            reminders: None,
            attendees: vec![Invitee::new(address.clone())],
            conference: None,
        };
        let name = if name.eq_ignore_ascii_case(&address) || name.contains('@') { String::new() } else { name };
        open_form(window, &user_id, fields, &[cera_calendar::quick::Contact { name, email: address }]);
    });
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
        crate::application::in_mail(move |mail| {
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
    tasks::run(async move { open.message_named_in(&notes).await }, move |found| match found {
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
        let button = gtk::Button::builder().label(label).css_classes(["flat"]).halign(gtk::Align::Start).build();
        let (window, item) = (window.clone(), item.clone());
        button.connect_clicked(move |button| {
            if let Some(popover) = button.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
                popover.popdown();
            }
            if let Some(open) = super::edit::account(&window, &item.user_id) {
                run(open, &item);
            }
        });
        column.append(&button);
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
            },
            laid: cera_calendar::view::event_of(&when, &jiff::tz::TimeZone::UTC),
        }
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
