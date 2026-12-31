//! New Event: the header's "+" button and Ctrl+N give the new event's card (`placeholder`, DESIGN.md, "The new event's
//! card") at the time the grid has chosen, else the next whole hour, as a drag, a double click and Return on a chosen
//! time give it: one card wherever an event is begun. This module is the window's side of reading the card's sentence
//! with the core (`cera_calendar::quick`), the account's contacts kept for it, and Go To's "New Event “…”" row, which
//! reads the same text the same way and makes with [`make`].
//!
//! The account's contacts are read from the store with no request, once when the window shows and again as a card
//! opens, so nothing is asked of Proton as a person types.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::quick::{self, Chosen, Contact, Directory, Dismissed, PartKind, Reading, Settings};
use cera_core::calendar::{CalendarInfo, EventFields, fields_of_reading};
use cera_core::goto::{Row, RowKind};
use gtk::pango;

use super::views::clock;
use super::{CalendarWindow, edit};
use crate::clock::day_first;
use crate::tasks;

thread_local! {
    /// The contacts of each account (by user ID), as last read from its store.
    static CONTACTS: RefCell<HashMap<String, Rc<Directory>>> = RefCell::new(HashMap::new());
    /// The same contacts with their groups, as the composer completes them: the new event's card's Add People.
    static SUGGESTIONS: RefCell<HashMap<String, Rc<Vec<cera_core::recipients::Suggestion>>>> = RefCell::new(HashMap::new());
    /// What to do as contacts arrive: the open card's sentence read again.
    static REFRESH: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// A line read for the calendar a new event goes to.
pub struct Made {
    pub reading: Reading,
    pub user_id: String,
    pub calendar: CalendarInfo,
}

// The time of day a test says it is (hour and minute, today's date): the card's default time reads the clock, and a
// test must pass at any hour of the real one.
#[cfg(test)]
thread_local! {
    pub(super) static TEST_CLOCK: std::cell::Cell<Option<(i8, i8)>> = const { std::cell::Cell::new(None) };
}

/// Now, in the window's zone.
fn now_in(window: &CalendarWindow) -> jiff::Zoned {
    let now = jiff::Timestamp::now().to_zoned(window.zone_of());
    #[cfg(test)]
    if let Some((hour, minute)) = TEST_CLOCK.with(std::cell::Cell::get) {
        return now.with().hour(hour).minute(minute).second(0).subsec_nanosecond(0).build().unwrap_or(now);
    }
    now
}

/// `text` read for `user_id`'s account, `chosen` being the time the grid has chosen and `dismissed` what the person
/// took back.
pub(super) fn read_for(window: &CalendarWindow, user_id: &str, text: &str, chosen: Option<&Chosen>, dismissed: &[Dismissed]) -> Reading {
    let directory = CONTACTS.with(|contacts| contacts.borrow().get(user_id).cloned()).unwrap_or_default();
    let now = now_in(window);
    let settings = Settings {
        now: &now,
        week_start: window.inner().week_start.get(),
        twelve_hour: crate::clock::twelve_hour(),
        day_first: day_first(),
        chosen,
        directory: &directory,
        dismissed,
    };
    quick::read(text, &settings)
}

/// `text` read as a day or a week alone, for Go To's date row (`cera_calendar::quick::date_alone`): read as the sentence
/// reads a day, with no contacts and nothing chosen, so "5 march" is the day a new event typed so would be on.
pub fn date_alone(window: &CalendarWindow, text: &str) -> Option<quick::Typed> {
    let directory = Directory::default();
    let now = now_in(window);
    let settings = Settings {
        now: &now,
        week_start: window.inner().week_start.get(),
        twelve_hour: crate::clock::twelve_hour(),
        day_first: day_first(),
        chosen: None,
        directory: &directory,
        dismissed: &[],
    };
    quick::date_alone(text, &settings)
}

/// `text` read as an event for the calendar a new event goes to; none where no calendar shown can take one.
pub fn read(window: &CalendarWindow, text: &str) -> Option<Made> {
    let (user_id, calendar_id) = edit::new_event_calendar(window)?;
    let calendar = window.accounts().into_iter().find(|calendars| calendars.account.user_id == user_id)?.calendars.into_iter().find(|calendar| calendar.id == calendar_id)?;
    let chosen: Option<Chosen> = edit::chosen_time(window);
    let reading = read_for(window, &user_id, text, chosen.as_ref(), &[]);
    Some(Made { reading, user_id, calendar })
}

/// Makes the event `made` reads, with its Proton Meet link where the line asks for one; one that invites people waits
/// for Undo before anyone is told (`edit::make_event`).
pub fn make(window: &CalendarWindow, made: &Made) {
    let meet = if made.reading.meet { edit::Meet::Add } else { edit::Meet::IfAsked };
    edit::make_event(window, made.user_id.clone(), made.calendar.id.clone(), fields_of(&made.reading), meet);
}

/// What the line makes: its title, time, place, repeat, reminders and the people invited.
fn fields_of(reading: &Reading) -> EventFields {
    fields_of_reading(reading)
}

/// Reads the account's contacts from its store (no request) for the names a line can invite.
pub fn load_contacts(window: &CalendarWindow) {
    let Some((user_id, _)) = edit::new_event_calendar(window) else { return };
    let Some(open) = edit::account(window, &user_id) else { return };
    tasks::run(async move { (user_id, open.recipient_suggestions().await.unwrap_or_default()) }, move |(user_id, suggestions)| {
        SUGGESTIONS.with(|kept| kept.borrow_mut().insert(user_id.clone(), Rc::new(suggestions.clone())));
        let contacts: Vec<Contact> = cera_core::calendar_edits::contacts_of(suggestions).into_iter().map(|(name, email)| Contact { name, email }).collect();
        CONTACTS.with(|kept| kept.borrow_mut().insert(user_id, Rc::new(Directory::new(contacts))));
        // A sentence typed meanwhile is read again with them.
        if let Some(refresh) = REFRESH.with(|refresh| refresh.borrow().clone()) {
            refresh();
        }
    });
}

/// The account's contacts and groups as last read from its store, for the new event's card's Add People.
pub(super) fn suggestions_for(user_id: &str) -> Rc<Vec<cera_core::recipients::Suggestion>> {
    SUGGESTIONS.with(|kept| kept.borrow().get(user_id).cloned()).unwrap_or_default()
}

/// The open card's sentence is read again as contacts arrive; `None` once it closes.
pub(super) fn on_contacts(refresh: Option<Rc<dyn Fn()>>) {
    REFRESH.with(|kept| kept.replace(refresh));
}

/// The line's text marked where each part was read: the read parts underlined, the people invited in bold.
pub(super) fn marks(reading: &Reading) -> pango::AttrList {
    let list = pango::AttrList::new();
    for part in &reading.parts {
        let mut attribute: pango::Attribute = match part.kind {
            PartKind::Title => continue,
            PartKind::Invitee => pango::AttrInt::new_weight(pango::Weight::Bold).into(),
            _ => pango::AttrInt::new_underline(pango::Underline::Single).into(),
        };
        attribute.set_start_index(u32::try_from(part.span.start).unwrap_or(0));
        attribute.set_end_index(u32::try_from(part.span.end).unwrap_or(u32::MAX));
        list.insert(attribute);
    }
    list
}

/// Builds the New Event button at the header's start (what a window creates sits at the start of its header).
pub fn attach(window: &CalendarWindow) {
    let button = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("New Event (Ctrl+N)").action_name("win.new-event").build();
    button.update_property(&[gtk::accessible::Property::Label("New Event")]);
    window.inner().header.pack_start(&button);
}

/// Ctrl+N and the button: the new event's card at the time chosen in the grid, else the next whole hour.
pub fn open(window: &CalendarWindow) {
    open_with(window, "");
}

/// The new event's card with `text` typed: text dropped on the grid that reads as a time of its own, or a line whose
/// question of inviting people was cancelled, to be answered again.
pub(super) fn open_with(window: &CalendarWindow, text: &str) {
    let Some((user_id, _)) = edit::new_event_calendar(window) else {
        window.toast("No calendar shown can take new events");
        return;
    };
    let chosen = edit::chosen_time(window);
    let reading = read_for(window, &user_id, "", chosen.as_ref(), &[]);
    edit::new_event_with(window, reading.when, text);
}

/// Go To's "New Event “…”" row (DESIGN.md, "What Go To is for, and its rules", rules 8 and 9): there where the text
/// reads as an event with a day, a time, a length or "all day" in it, saying what it was read as (the title, when,
/// the place, who is invited, the repeat, the reminders, the meeting, a name no contact has); text that reads as
/// nothing gives no row.
pub fn go_to_row(window: &CalendarWindow, text: &str) -> Option<Row> {
    if text.trim().is_empty() {
        return None;
    }
    let made = read(window, text)?;
    if !made.reading.reads_when {
        return None;
    }
    let said = made.reading.said(&clock);
    let mut words: Vec<String> = said.parts.iter().skip(1).map(|(_, words)| words.clone()).collect();
    words.extend(said.notes.iter().cloned());
    Some(Row::new("new:event", RowKind::New, format!("New Event “{}”", made.reading.event_title())).detail(Some(words.join(" · "))))
}

/// Enter on Go To's New Event row: the text typed, read again, made; one that invites people waits for Undo before
/// anyone is told, as from the new event's card.
pub fn make_from_go_to(window: &CalendarWindow, text: &str) {
    let Some(made) = read(window, text) else { return };
    make(window, &made);
}
