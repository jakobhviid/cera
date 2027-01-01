//! Events in Go To, from every window (DESIGN.md, "What Go To is for, and its rules", rule 3): each event found by its
//! title, one row per event with its next occurrence (or its last, when all are past), its time and calendar under
//! it, and "›": Enter opens its actions, the event at the top: the core's one list (`cera_core::one_list::event_actions`:
//! Open, the Calendar window at the event with its popover; Join Meeting; the answers; Show Invitation in Mail; Show
//! Message; Email Attendees…; Duplicate), then the people on it, each opening their actions in place. A person's
//! Events lists the events found with them.
//!
//! What is searched is gathered before the list opens (rule 7): the events the Calendar window last read, and the
//! weeks around today in every shown calendar, read in the background when Go To opens (from the store; Proton asked
//! only for weeks not kept), so the next opening finds them, as people are. The span, the pace, the read and which
//! occurrence shows are the core's (`cera_core::calendar::found`); here they are kept with what GNOME's window acts on.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::view::event_of;
use cera_core::calendar::found::{self, Kept};
use cera_core::calendar::shown::{FILE as SHOWN_FILE, Shown};
use cera_core::goto::{Row, event_row};
use cera_core::one_list::{self, EventFacts, Here, event_actions, event_people};
use cera_core::invitations::Answer;
use gtk::gio;
use jiff::civil::Date;

use super::views::{first_day, title_of};
use super::{Item, today, zone};
use crate::goto::{Learned, Level};
use crate::model::{Model, label};
use crate::tasks;

/// An event as Go To shows it.
#[derive(Clone)]
struct Found {
    /// Its occurrence shown (`Item::key`), for Open.
    occurrence: String,
    title: String,
    when: String,
    calendar: String,
    link: Option<String>,
    date: Date,
    /// Its start and end in the layout's minutes, which occurrence is shown being decided by them.
    start: i64,
    end: i64,
    /// Its account, calendar and ID, which its answers go to.
    user_id: String,
    calendar_info: cera_core::calendar::CalendarInfo,
    event_id: String,
    /// The person's answer when invited (`None` when not invited), and whether it was cancelled.
    invited: Option<Option<cera_core::invitations::Answer>>,
    cancelled: bool,
    organizer: Option<String>,
    /// The occurrence as the window shows it, which Duplicate copies, and whether its calendar can take the copy.
    item: Item,
    can_change: bool,
    can_remove: bool,
}

thread_local! {
    static FOUND: RefCell<Kept<Found>> = RefCell::new(Kept::default());
    static READ_AT: found::Paced = found::Paced::default();
}

/// Now in the layout's minutes.
fn now_minutes() -> i64 {
    cera_calendar::view::minutes_of(jiff::Timestamp::now().to_zoned(zone()).datetime())
}

fn found_of(item: &Item) -> Found {
    let zone = zone();
    let when = &item.occurrence.occurrence.when;
    let day = first_day(when, &zone);
    // A day and its time, or the days an event over several takes.
    let time = found::when_words(when, &zone, &super::views::clock, super::date_names());
    let calendar = found::calendar_words(&item.calendar.name, item.whose.as_deref());
    Found {
        occurrence: item.key(),
        title: title_of(item),
        when: time,
        calendar,
        link: item.occurrence.link.clone(),
        date: day,
        start: item.laid.start,
        end: item.laid.end,
        user_id: item.user_id.clone(),
        calendar_info: item.calendar.clone(),
        event_id: item.occurrence.event_id.clone(),
        invited: item.occurrence.invited.map(|invited| invited.answer),
        cancelled: item.occurrence.cancelled,
        organizer: item.occurrence.organizer.as_ref().map(|organizer| organizer.email.clone()),
        item: item.clone(),
        can_change: super::edit::editable(item).is_ok(),
        can_remove: super::edit::removable(item).is_ok(),
    }
}

fn keep(found: &mut Kept<Found>, items: &[Item]) {
    let now = now_minutes();
    for item in items {
        let new = found_of(item);
        found.keep(item.event_key(), (new.start, new.end), new, now);
    }
}

/// The events the Calendar window read: found at once.
pub fn seen(items: &[Item]) {
    FOUND.with(|found| keep(&mut found.borrow_mut(), items));
}

/// Reads the weeks around today in every shown calendar of `model`'s accounts, in the background, at most once a
/// minute; the next opening of Go To finds them.
pub fn refresh(model: &Rc<Model>) {
    read(model, false);
}

/// [`refresh`] from the store alone, with no request to Proton (`OpenAccount::held_events`): Go To from anywhere's
/// read, since a key pressed anywhere never asks Proton.
pub fn refresh_held(model: &Rc<Model>) {
    read(model, true);
}

fn read(model: &Rc<Model>, held: bool) {
    if !READ_AT.with(found::Paced::due) {
        return;
    }
    let accounts = model.open_accounts();
    let several = accounts.len() > 1;
    let shown = cera_linux::paths::paths().map(|paths| Shown::load(&paths.data.join(SHOWN_FILE))).unwrap_or_default();
    let zone = zone();
    let Some((from, to)) = found::span(today(&zone), &zone) else { return };
    tasks::run(
        async move {
            let mut items = Vec::new();
            for (account, open) in accounts {
                for (calendar, occurrence) in found::read(&open, &account.user_id, &shown, &from, &to, held).await {
                    let laid = event_of(&occurrence.occurrence.when, &zone);
                    items.push(Item { user_id: account.user_id.clone(), calendar, whose: several.then(|| label(&account)), occurrence, laid });
                }
            }
            items
        },
        |items: Vec<Item>| {
            let mut found = Kept::default();
            keep(&mut found, &items);
            FOUND.with(|kept| kept.replace(found));
        },
    );
}

/// Go To's event rows, soonest first.
pub fn event_rows() -> Vec<Row> {
    let found: Vec<(String, Found)> = FOUND.with(|found| found.borrow().soonest_first());
    found.iter().map(|(key, found)| event_row(key, &found.title, &found.when, &found.calendar)).collect()
}

/// What `item`'s actions are decided over, as Go To decides them (its right click, `event_menu`).
pub(super) fn item_facts(item: &Item) -> EventFacts {
    facts_of(&found_of(item))
}

/// What `found`'s actions are decided over.
fn facts_of(found: &Found) -> EventFacts {
    EventFacts {
        link: found.link.is_some(),
        invited: found.invited,
        cancelled: found.cancelled,
        can_change: found.can_change,
        can_remove: found.can_remove,
        attendees: super::with_mail::has_others(&found.item),
        from_message: super::with_mail::from_message(&found.item),
    }
}

/// The people on `found`: its organiser and attendees, each opening their actions in place.
fn people_of(found: &Found) -> Vec<Row> {
    let occurrence = &found.item.occurrence;
    // Each by the card's name where their address is on one (`cera_core::card_names`), else as the event names them.
    let names = crate::card_names::get();
    let named = |person: &cera_core::invitations::Person| (names.name(Some(&found.user_id), person.name.as_deref().unwrap_or_default(), &person.email), person.email.clone());
    let organiser = occurrence.organizer.as_ref().map(named);
    let attendees: Vec<(String, String)> = occurrence.attendees.iter().map(|attendee| named(&attendee.person)).collect();
    let organiser = organiser.as_ref().map(|(name, email)| (name.as_str(), email.as_str()));
    let attendees: Vec<(&str, &str)> = attendees.iter().map(|(name, email)| (name.as_str(), email.as_str())).collect();
    // The organiser of an event the person was not invited to is the person; the account's primary address is left
    // out of the attendees.
    let organiser = organiser.filter(|_| occurrence.invited.is_some());
    let own: Vec<String> = crate::application::mail()
        .map(|mail| mail.opened().into_iter().filter(|(account, _)| account.user_id == found.user_id).filter_map(|(account, _)| account.address).collect())
        .unwrap_or_default();
    event_people(organiser, &attendees, &own)
}

/// Whether `address` is on `found`, as organiser or attendee.
fn is_on(found: &Found, address: &str) -> bool {
    let occurrence = &found.item.occurrence;
    let address = address.trim();
    occurrence.organizer.as_ref().is_some_and(|person| person.email.eq_ignore_ascii_case(address))
        || occurrence.attendees.iter().any(|attendee| attendee.person.email.eq_ignore_ascii_case(address))
}

/// The events found with `address` on them, soonest first, each opening its actions (a person's Events).
pub fn events_with(address: &str) -> Vec<Row> {
    let found: Vec<(String, Found)> =
        FOUND.with(|found| found.borrow().soonest_first().into_iter().filter(|(_, found)| is_on(found, address)).collect());
    found.iter().map(|(key, found)| event_row(key, &found.title, &found.when, &found.calendar)).collect()
}

/// How many events found have `address` on them.
pub fn count_with(address: &str) -> usize {
    FOUND.with(|found| found.borrow().values().filter(|found| is_on(found, address)).count())
}

/// The event in view's rows at the top of the Calendar window's Go To (`cera_core::one_list::in_view`): its actions with
/// the window's keys (it is the event selected, which they act on), then the people on it.
pub fn in_view_rows(item: &Item) -> Vec<Row> {
    let found = found_of(item);
    let mut rows = one_list::keyed(event_actions(facts_of(&found)), Here::Calendar, cera_core::commands::Platform::Linux);
    rows.extend(people_of(&found));
    one_list::in_view(rows, Some(&found.title))
}

/// What an action of the event in view does: on `item`, the event selected.
pub fn act_on_item(item: &Item, id: &str, learned: &Rc<Learned>) -> Option<Level> {
    act(&found_of(item), id, None, learned)
}

/// An event's actions (rule 3), the event at the top: the core's one list, then the people on it, from every window.
pub fn event_level(key: &str, learned: &Rc<Learned>) -> Option<Level> {
    let found = FOUND.with(|found| found.borrow().get(key).cloned())?;
    let list = one_list::event_level(&found.title, &found.when, &found.calendar, facts_of(&found), people_of(&found));
    let learned_too = Rc::clone(learned);
    Some(Level::of(list, learned, Rc::new(move |row, _| act(&found, &row.id, Some(&row.title), &learned_too))))
}

/// What a row of an event's actions does; a person on it (`title` their name) opens their actions in place.
fn act(found: &Found, id: &str, title: Option<&str>, learned: &Rc<Learned>) -> Option<Level> {
    if let Some(address) = one_list::person_address(id) {
        let known = crate::one_list::person(title.unwrap_or_default(), address, Some(&found.user_id));
        return Some(crate::one_list::person_level(known, learned));
    }
    match id {
        "act:open-event" => open(found),
        "act:accept" => answer(found, Answer::Yes),
        "act:maybe" => answer(found, Answer::Maybe),
        "act:decline" => answer(found, Answer::No),
        "act:duplicate" => duplicate(found),
        "act:show-message" => {
            if let Some(open) = account(&found.user_id) {
                super::with_mail::show_message(open, &found.item);
            }
        }
        "act:email-attendees" => {
            if let Some(open) = account(&found.user_id) {
                super::with_mail::email_attendees(open, &found.item);
            }
        }
        "act:show-invitation" => {
            if let Some(open) = account(&found.user_id) {
                super::answers::show_in_mail(open, found.user_id.clone(), found.calendar_info.id.clone(), found.event_id.clone(), found.organizer.clone());
            }
        }
        "act:join" => {
            if let Some(link) = &found.link {
                let parent = gio::Application::default().and_downcast::<gtk::Application>().and_then(|app| app.active_window());
                crate::meeting::join_as(parent.as_ref(), link, Some(&found.user_id));
            }
        }
        _ => {}
    }
    None
}

/// The open account of `user_id`.
fn account(user_id: &str) -> Option<std::sync::Arc<cera_core::core::OpenAccount>> {
    crate::application::mail()?.opened().into_iter().find(|(account, _)| account.user_id == user_id).map(|(_, open)| open)
}

/// Answers the invitation `found` is, from Go To; the event's row says the answer at its next opening.
fn answer(found: &Found, answer: Answer) {
    let Some(open) = account(&found.user_id) else { return };
    let key = found.occurrence.rsplit_once('/').map(|(event, _)| event.to_owned()).unwrap_or_default();
    super::answers::answer(open, found.calendar_info.clone(), found.event_id.clone(), found.title.clone(), answer, move |ok| {
        if ok {
            FOUND.with(|kept| {
                if let Some(kept) = kept.borrow_mut().get_mut(&key) {
                    kept.invited = Some(Some(answer));
                }
            });
        }
    });
}

/// Duplicates the event from Go To, in its own calendar at its time, in the Calendar window (raised, as Open does),
/// which says so and offers Undo as Ctrl+D does.
fn duplicate(found: &Found) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("calendar", None);
    }
    if let Some(window) = super::open_window() {
        if window.accounts().is_empty() {
            // A window just opened has not listed its calendars yet: nothing is made on a guess.
            window.toast("The Calendar is still loading: choose Duplicate again in a moment");
        } else {
            super::edit::duplicate(&window, &found.item);
        }
    }
}

/// Opens the Calendar window at the event, its popover open.
fn open(found: &Found) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("calendar", None);
    }
    if let Some(window) = super::open_window() {
        window.open_occurrence(&found.occurrence, found.date);
    }
}
