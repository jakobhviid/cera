//! New Event's one-line field (DESIGN.md, "Making and changing events"): the header's New Event button and Ctrl+N open a
//! popover with one line to type, "Lunch with Anna Friday 12:30 at Café Noir", English or Danish. The core reads it
//! as it is typed (`cera_calendar::quick`) and the popover says what will be made, part by part (the title, when,
//! the place, who is invited, the calendar it goes to), with the words each part was read from marked in the line;
//! what could not be read stays in the title, and a name no contact has is said. Return makes the event (through
//! the core, with its Undo, into the default calendar), asking first where people are invited; Escape leaves it;
//! Add Details… opens the full form filled with what was read.
//!
//! Go To's "New Event “…”" row reads the same way ([`read`]); both make with [`make`].
//!
//! The account's contacts are read from the store with no request, once when the window shows and again as the field
//! opens, so nothing is asked of Proton as a person types.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::quick::{self, Chosen, Contact, Directory, PartKind, Reading, Settings};
use cera_core::calendar::{CalendarInfo, EventFields, Invitee};
use cera_core::goto::{Row, RowKind};
use cera_core::recipients::SuggestionKind;
use gtk::{glib, pango};

use super::views::clock;
use crate::model::label;
use super::{CalendarWindow, edit, form};
use crate::tasks;

thread_local! {
    /// The contacts of each account (by user ID), as last read from its store.
    static CONTACTS: RefCell<HashMap<String, Rc<Directory>>> = RefCell::new(HashMap::new());
    /// The field, while the window has one: the button that opens it and what to do as contacts arrive.
    static FIELD: RefCell<Option<Field>> = const { RefCell::new(None) };
    /// What the field shows as it opens: a line to be answered again.
    static PRESET: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[derive(Clone)]
struct Field {
    button: gtk::MenuButton,
    refresh: Rc<dyn Fn()>,
}

/// A line read for the calendar a new event goes to.
pub struct Made {
    pub reading: Reading,
    pub user_id: String,
    pub calendar: CalendarInfo,
}

/// Whether numeric dates are written day first in the person's locale ("23/04/2026"; "04/23/2026" is month first).
fn day_first() -> bool {
    let sample = glib::DateTime::from_utc(2026, 4, 23, 12, 0, 0.0).ok().and_then(|time| time.format("%x").ok());
    sample.is_none_or(|text| match (text.find("23"), text.find('4')) {
        (Some(day), Some(month)) => day < month,
        _ => true,
    })
}

/// `text` read as an event for the calendar a new event goes to; none where no calendar shown can take one.
pub fn read(window: &CalendarWindow, text: &str) -> Option<Made> {
    let (user_id, calendar_id) = edit::new_event_calendar(window)?;
    let calendar = window.accounts().into_iter().find(|calendars| calendars.account.user_id == user_id)?.calendars.into_iter().find(|calendar| calendar.id == calendar_id)?;
    let directory = CONTACTS.with(|contacts| contacts.borrow().get(&user_id).cloned()).unwrap_or_default();
    let now = jiff::Timestamp::now().to_zoned(window.zone_of());
    let chosen: Option<Chosen> = edit::chosen_time(window);
    let settings = Settings {
        now: &now,
        week_start: window.inner().week_start.get(),
        twelve_hour: crate::clock::twelve_hour(),
        day_first: day_first(),
        chosen: chosen.as_ref(),
        directory: &directory,
    };
    Some(Made { reading: quick::read(text, &settings), user_id, calendar })
}

/// What the line says about the event, as it will be made: the title, place and the people invited.
fn fields_of(reading: &Reading) -> EventFields {
    EventFields {
        title: reading.event_title().to_owned(),
        location: reading.place.clone().unwrap_or_default(),
        description: String::new(),
        when: reading.when.clone().into(),
        repeat: None,
        reminders: None,
        attendees: reading.invitees.iter().map(|person| Invitee::new(person.email.clone())).collect(),
        conference: None,
    }
}

/// Makes the event `made` reads, asking first where it invites people. Where the person cancels that question,
/// `again` shows the line they typed again.
pub fn make(window: &CalendarWindow, made: &Made, again: impl FnOnce() + 'static) {
    edit::make_event(window, made.user_id.clone(), made.calendar.id.clone(), fields_of(&made.reading), again, edit::Meet::IfAsked);
}

/// Reads the account's contacts from its store (no request) for the names a line can invite.
pub fn load_contacts(window: &CalendarWindow) {
    let Some((user_id, _)) = edit::new_event_calendar(window) else { return };
    let Some(open) = edit::account(window, &user_id) else { return };
    tasks::run(async move { (user_id, open.recipient_suggestions().await.unwrap_or_default()) }, move |(user_id, suggestions)| {
        let contacts: Vec<Contact> = suggestions
            .into_iter()
            .filter_map(|suggestion| match suggestion.kind {
                SuggestionKind::Person { email, .. } if !suggestion.name.contains('@') && suggestion.name != email => Some(Contact { name: suggestion.name, email }),
                _ => None,
            })
            .collect();
        CONTACTS.with(|kept| kept.borrow_mut().insert(user_id, Rc::new(Directory::new(contacts))));
        // A line typed meanwhile is read again with them.
        if let Some(field) = FIELD.with(|field| field.borrow().clone()) {
            (field.refresh)();
        }
    });
}

/// One of the summary's lines: its icon, and its words.
fn row(icon: Option<&str>, kind_label: &str) -> (gtk::Box, gtk::Label) {
    let line = gtk::Box::builder().spacing(10).build();
    let image = gtk::Image::builder().icon_name(icon.unwrap_or("")).valign(gtk::Align::Start).margin_top(2).css_classes(["dimmed"]).visible(icon.is_some()).build();
    image.set_pixel_size(16);
    image.update_property(&[gtk::accessible::Property::Label(kind_label)]);
    let label = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).max_width_chars(46).hexpand(true).build();
    line.append(&image);
    line.append(&label);
    (line, label)
}

/// The line's text marked where each part was read: the read parts underlined, the people invited in bold.
fn marks(reading: &Reading) -> pango::AttrList {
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

/// Builds the New Event button and its field, at the header's start (what a window creates sits at the start of its header); Ctrl+N and the button open it.
pub fn attach(window: &CalendarWindow) {
    let button = gtk::MenuButton::builder().icon_name("list-add-symbolic").tooltip_text("New Event (Ctrl+N)").build();
    button.update_property(&[gtk::accessible::Property::Label("New Event")]);
    let entry = gtk::Entry::builder().placeholder_text("Lunch with Anna Friday 12:30 at Café Noir").width_chars(44).build();
    entry.update_property(&[gtk::accessible::Property::Label("New Event: what, when, where and with whom")]);
    let (title_row, title) = row(Some("document-edit-symbolic"), "Title");
    title.add_css_class("heading");
    let (when_row, when) = row(Some("x-office-calendar-symbolic"), "When");
    let (place_row, place) = row(Some("mark-location-symbolic"), "Place");
    let (people_row, people) = row(Some("system-users-symbolic"), "Invited");
    let (calendar_row, calendar) = row(None, "Calendar");
    calendar.add_css_class("dimmed");
    let notes = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).max_width_chars(52).css_classes(["caption", "warning"]).build();
    let hint = gtk::Label::builder()
        .label("Return makes it, Escape leaves. English or Danish: “Frokost med Anna fredag kl. 12 på Café Noir”.")
        .xalign(0.0)
        .wrap(true)
        .max_width_chars(52)
        .css_classes(["caption", "dimmed"])
        .build();
    let details = gtk::Button::builder().label("Add Details…").css_classes(["flat"]).halign(gtk::Align::End).build();
    let summary = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).build();
    for part in [&title_row, &when_row, &place_row, &people_row, &calendar_row] {
        summary.append(part);
    }
    summary.append(&notes);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(10).margin_bottom(8).margin_start(12).margin_end(12).build();
    column.append(&entry);
    column.append(&summary);
    column.append(&hint);
    column.append(&details);
    let popover = gtk::Popover::builder().child(&column).build();
    popover.update_property(&[gtk::accessible::Property::Label("New Event")]);
    button.set_popover(Some(&popover));

    let made: Rc<RefCell<Option<Made>>> = Rc::new(RefCell::new(None));
    let refresh: Rc<dyn Fn()> = {
        let (window, entry, made) = (window.clone(), entry.clone(), Rc::clone(&made));
        let (title, when, place, people, calendar, notes) = (title.clone(), when.clone(), place.clone(), people.clone(), calendar.clone(), notes.clone());
        let rows = (title_row.clone(), when_row.clone(), place_row.clone(), people_row.clone());
        Rc::new(move || {
            let text = entry.text().to_string();
            let Some(read) = read(&window, &text) else {
                made.replace(None);
                title.set_label("No calendar shown can take new events");
                rows.1.set_visible(false);
                rows.2.set_visible(false);
                rows.3.set_visible(false);
                calendar.set_label("");
                notes.set_label("");
                return;
            };
            let said = read.reading.said(&clock);
            let words = |kind: PartKind| said.parts.iter().find(|(part, _)| *part == kind).map(|(_, words)| words.clone());
            title.set_label(&words(PartKind::Title).unwrap_or_default());
            rows.0.set_visible(true);
            when.set_label(&words(PartKind::Day).unwrap_or_default());
            rows.1.set_visible(true);
            let place_words = words(PartKind::Place);
            place.set_label(place_words.as_deref().unwrap_or_default());
            rows.2.set_visible(place_words.is_some());
            let people_words = words(PartKind::Invitee);
            people.set_label(people_words.as_deref().unwrap_or_default());
            rows.3.set_visible(people_words.is_some());
            let accounts = window.accounts();
            let whose = accounts.iter().find(|calendars| calendars.account.user_id == read.user_id).map(|calendars| label(&calendars.account));
            calendar.set_label(&match (&whose, accounts.len() > 1) {
                (Some(whose), true) => format!("In {} · {whose}", read.calendar.name),
                _ => format!("In {}", read.calendar.name),
            });
            notes.set_label(&said.notes.join("\n"));
            entry.set_attributes(&marks(&read.reading));
            made.replace(Some(read));
        })
    };
    {
        let refresh = Rc::clone(&refresh);
        entry.connect_changed(move |_| refresh());
    }
    {
        let (entry, refresh, window) = (entry.clone(), Rc::clone(&refresh), window.clone());
        popover.connect_show(move |_| {
            entry.set_text(&PRESET.with(|preset| preset.borrow_mut().take()).unwrap_or_default());
            load_contacts(&window);
            refresh();
            // Focusing selects all; typing on after a cancelled question must continue the line, not replace it.
            entry.grab_focus();
            entry.set_position(-1);
        });
    }
    // Return makes the event; one that cannot be read as an event at all makes the empty event the grid does.
    {
        let (window, popover, made, entry) = (window.clone(), popover.clone(), Rc::clone(&made), entry.clone());
        entry.connect_activate(move |entry| {
            let Some(read) = made.borrow_mut().take() else { return };
            let text = entry.text().to_string();
            popover.popdown();
            if text.trim().is_empty() {
                // The grid's own: a placeholder whose popover waits for its title.
                edit::new_event(&window, read.reading.when.clone());
                return;
            }
            let again = {
                let (window, text) = (window.clone(), text);
                move || open_with(&window, &text)
            };
            make(&window, &read, again);
        });
    }
    {
        let (window, popover, made, entry) = (window.clone(), popover.clone(), Rc::clone(&made), entry.clone());
        details.connect_clicked(move |_| {
            let Some(read) = made.borrow_mut().take() else { return };
            let text = entry.text().to_string();
            popover.popdown();
            let fields = fields_of(&read.reading);
            // Cancel in the form puts the person back in the line with what they typed.
            let back = {
                let (window, text) = (window.clone(), text.clone());
                Rc::new(move || open_with(&window, &text)) as Rc<dyn Fn()>
            };
            form::show_new_or(&window, &read.user_id, &read.calendar, fields, &read.reading.invitees, Some(back));
        });
    }
    window.inner().header.pack_start(&button);
    FIELD.with(|field| field.replace(Some(Field { button, refresh })));
}

/// Opens the field (Ctrl+N, the button).
pub fn open(_window: &CalendarWindow) {
    if let Some(field) = FIELD.with(|field| field.borrow().clone()) {
        field.button.popup();
    }
}

/// Opens the field with `text` typed: where the question of inviting people was cancelled, to be answered again.
pub(super) fn open_with(window: &CalendarWindow, text: &str) {
    PRESET.with(|preset| preset.replace(Some(text.to_owned())));
    open(window);
}

/// Go To's "New Event “…”" row (DESIGN.md, "What Go To is for, and its rules", rules 8 and 9): there where the text
/// reads as an event with a day, a time, a length or "all day" in it, saying what it was read as (the title, when,
/// the place, who is invited, a name no contact has); text that reads as nothing gives no row.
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

/// Enter on Go To's New Event row: the text typed, read again, made; where the question of inviting people is
/// cancelled, Go To opens again with the text.
pub fn make_from_go_to(window: &CalendarWindow, text: &str) {
    let Some(made) = read(window, text) else { return };
    let (again, text) = (window.clone(), text.to_owned());
    make(window, &made, move || again.go_to(&text));
}
