//! An event's popover (DESIGN.md, "Making and changing events"), opened by a click or Return: its title, time (with
//! the event's own zone where it differs from the person's), calendar, place, Join when it has a meeting link (Add
//! Proton Meet Link where it has none and the person organizes it, Remove Meet Link where it is its conference), the
//! person's answer when invited (Accept, Maybe, Decline, and Show Invitation in Mail), the invitees and their answers
//! (each name listed, and the organiser's, opening the person popover), the notes, Show Message for one made from a
//! message and Email Attendees… for one that invites anyone (`with_mail`). For an event the person may change, the
//! simple fields edit in place: the title, All Day and the times, the calendar (within the account), the place and the
//! notes, each saved through the core as one leaves it (Return in a line, the focus moving on). An event that
//! repeats or has invitees asks one question, so its changes are kept until the popover closes and go then as one.
//! Its menu: Edit… (the form), Duplicate, Delete. One that cannot be changed reads only, saying why.
//!
//! While it is open the view waits to be drawn again (`CalendarWindow::set_editing`), so the popover stays on its
//! event as its changes come back.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::recurrence::When;
use cera_core::calendar::EventFields;
use cera_core::invitations::Answer;
use gtk::{gio, glib};

use super::form::WhenEditor;
use super::views::{clock, short_day, title_of, when_text};
use super::answers::{ANSWERS, answer_words};
use super::{CalendarWindow, Item, answers, edit, style};

/// A line of the popover: its icon, said as `spoken`, and its words, which can be selected and copied where
/// `selectable` (the notes, the place).
fn line(icon: &str, text: &str, spoken: &str) -> gtk::Box {
    line_of(icon, text, spoken, false)
}

fn line_of(icon: &str, text: &str, spoken: &str, selectable: bool) -> gtk::Box {
    let row = gtk::Box::builder().spacing(10).build();
    row.append(&icon_of(icon, spoken));
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(selectable)
        .max_width_chars(44)
        .hexpand(true)
        .build();
    row.append(&label);
    row
}

fn icon_of(icon: &str, spoken: &str) -> gtk::Image {
    let image = gtk::Image::builder().icon_name(icon).valign(gtk::Align::Start).margin_top(4).css_classes(["dimmed"]).build();
    image.update_property(&[gtk::accessible::Property::Label(spoken)]);
    image
}

/// When, in the person's zone, and in the event's own where it differs; "Repeats" for one that does.
fn when_words(item: &Item, zone: &jiff::tz::TimeZone) -> String {
    let occurrence = &item.occurrence;
    let when = &occurrence.occurrence.when;
    let mut said = match when {
        When::AllDay { first, last } if first == last => format!("{}, all day", first.strftime("%A %-d %B")),
        When::AllDay { .. } => format!("{}, all day", when_text(when, zone)),
        When::Timed { start, .. } => {
            let start = start.with_time_zone(zone.clone());
            format!("{}, {}", start.strftime("%A %-d %B"), when_text(when, zone))
        }
    };
    if let When::Timed { start, end } = when {
        let own = start.time_zone();
        if own.iana_name().is_some() && !super::views::same_zone(own, zone) {
            let name = own.iana_name().unwrap_or_default().replace('_', " ");
            let start_there = clock(start.time());
            let end_there = clock(end.with_time_zone(own.clone()).time());
            let day = if start.date() == start.with_time_zone(zone.clone()).date() { String::new() } else { format!("{}, ", short_day(start.date())) };
            said = format!("{said}\n{day}{start_there} to {end_there} in {name}");
        }
    }
    if occurrence.recurring || occurrence.changed_occurrence {
        said = format!("{said}\nRepeats");
    }
    said
}

/// The calendar's line: its colour and name, and its account with two or more.
fn calendar_line(item: &Item) -> gtk::Box {
    let calendar_line = gtk::Box::builder().spacing(10).build();
    calendar_line.append(&dot(&item.calendar.color));
    let calendar_name = match &item.whose {
        Some(whose) => format!("{} · {whose}", item.calendar.name),
        None => item.calendar.name.clone(),
    };
    let calendar_label = gtk::Label::builder().label(&calendar_name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    calendar_label.update_property(&[gtk::accessible::Property::Label(&format!("Calendar: {calendar_name}"))]);
    calendar_line.append(&calendar_label);
    calendar_line
}

fn dot(colour: &str) -> gtk::Box {
    let dot = gtk::Box::builder().valign(gtk::Align::Center).halign(gtk::Align::Center).margin_start(3).margin_end(3).css_classes(["cera-dot"]).build();
    dot.add_css_class(&style::class(colour));
    dot
}

/// The lines every popover has after the editable ones: Join, the person's answer, the invitees, what waits.
fn people_and_state(window: &CalendarWindow, item: &Item, column: &gtk::Box, editable: bool) {
    let occurrence = &item.occurrence;
    if let Some(link) = &occurrence.link {
        let join = gtk::Button::builder().label("Join Meeting").css_classes(["suggested-action", "pill"]).halign(gtk::Align::Start).build();
        join.set_tooltip_text(Some(link));
        let (link, window) = (link.clone(), window.clone());
        join.connect_clicked(move |button| {
            if let Some(popover) = button.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
                popover.popdown();
            }
            gtk::UriLauncher::new(&link).launch(Some(window.window()), gio::Cancellable::NONE, |_| {});
        });
        column.append(&join);
    }
    // Proton Meet, for an event the person organizes: Add Proton Meet Link where it has no meeting link, Remove Meet
    // Link where its link is its conference (one only written in the notes is the person's to take out).
    if editable && occurrence.invited.is_none() && !occurrence.cancelled {
        let (label, adding) = match (&occurrence.link, occurrence.conference) {
            (None, _) => (Some("Add Proton Meet Link"), true),
            (Some(_), true) => (Some("Remove Meet Link"), false),
            (Some(_), false) => (None, false),
        };
        if let Some(label) = label {
            let button = gtk::Button::builder().label(label).css_classes(["flat"]).halign(gtk::Align::Start).build();
            let (window, item) = (window.clone(), item.clone());
            button.connect_clicked(move |button| {
                close_popover(button);
                if adding {
                    super::meet::add_to(&window, &item);
                } else {
                    super::meet::remove_from(&window, &item);
                }
            });
            column.append(&button);
        }
    }
    if let Some(invited) = occurrence.invited {
        column.append(&line("mail-unread-symbolic", &format!("Invitation: {}", answer_words(invited.answer)), "Your answer"));
        if !occurrence.cancelled {
            column.append(&answer_buttons(window, item, invited.answer));
        }
        let show = gtk::Button::builder().label("Show Invitation in Mail").css_classes(["flat"]).halign(gtk::Align::Start).build();
        let (window, item) = (window.clone(), item.clone());
        show.connect_clicked(move |button| {
            close_popover(button);
            if let Some(open) = edit::account(&window, &item.user_id) {
                let organizer = item.occurrence.organizer.as_ref().map(|organizer| organizer.email.clone());
                answers::show_in_mail(open, item.user_id.clone(), item.calendar.id.clone(), item.occurrence.event_id.clone(), organizer);
            }
        });
        column.append(&show);
    }
    let organizing = editable && occurrence.invited.is_none();
    if !occurrence.attendees.is_empty() {
        attendees_lines(window, item, column);
    }
    // The invitees summary leads to the form, where they are invited and removed.
    if organizing {
        let label = if occurrence.attendees.is_empty() { "Invite Attendees…" } else { "Edit Attendees…" };
        let button = gtk::Button::builder().label(label).css_classes(["flat"]).halign(gtk::Align::Start).build();
        let (window, item) = (window.clone(), item.clone());
        button.connect_clicked(move |button| {
            close_popover(button);
            super::form::show(&window, &item);
        });
        column.append(&button);
    }
    super::with_mail::popover_lines(window, item, column);
    super::booking::popover_lines(item, column, line);
    super::marks::popover_lines(window, item, column, line);
}

/// At most this many attendees are listed each with their answer; more are counted.
const ATTENDEES_LISTED: usize = 6;

/// The attendees: up to six each with their answer ("Anna: going"), more counted by answer, then the organiser. Each
/// name listed, and the organiser's, is a flat button opening the person's popover (`person_popover`), in the event's
/// account.
fn attendees_lines(window: &CalendarWindow, item: &Item, column: &gtk::Box) {
    let occurrence = &item.occurrence;
    let host = crate::person_popover::Host::calendar(window);
    let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
    if occurrence.attendees.len() <= ATTENDEES_LISTED {
        // Each attendee with their answer, as the organiser follows them.
        lines.append(&gtk::Label::builder().label(format!("{} invited", occurrence.attendees.len())).xalign(0.0).build());
        for attendee in &occurrence.attendees {
            let answer = short_answer(attendee.answer);
            let button = person_button(&host, item, &attendee.person, &format!("{}: {answer}", shown_name(&attendee.person)));
            button.update_property(&[gtk::accessible::Property::Description(answer)]);
            lines.append(&button);
        }
    } else {
        let names: Vec<String> = occurrence.attendees.iter().map(|attendee| shown_name(&attendee.person)).collect();
        let count = |answer| occurrence.attendees.iter().filter(|attendee| attendee.answer == answer).count();
        let mut summary = format!("{} invited: {}", occurrence.attendees.len(), cera_core::calendar::invitees_summary(&names));
        for (answer, words) in [(Some(Answer::Yes), "going"), (Some(Answer::Maybe), "maybe"), (Some(Answer::No), "not going"), (None, "not answered")] {
            if count(answer) > 0 {
                summary = format!("{summary}\n{} {words}", count(answer));
            }
        }
        lines.append(&gtk::Label::builder().label(summary).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(44).build());
    }
    if let Some(by) = organised_by(window, item) {
        lines.append(&by);
    }
    let row = gtk::Box::builder().spacing(10).build();
    row.append(&icon_of("system-users-symbolic", "Attendees"));
    row.append(&lines);
    column.append(&row);
}

/// "Organised by Anna", the name a flat button opening the organiser's popover; none for an event with no organiser.
/// The event's popover and its form say it alike.
pub(super) fn organised_by(window: &CalendarWindow, item: &Item) -> Option<gtk::Box> {
    let organizer = item.occurrence.organizer.as_ref()?;
    let by = gtk::Box::builder().spacing(6).build();
    by.append(&gtk::Label::builder().label("Organised by").xalign(0.0).build());
    by.append(&person_button(&crate::person_popover::Host::calendar(window), item, organizer, &shown_name(organizer)));
    Some(by)
}

/// A person's name as an event's lines say it: their name, else their address.
fn shown_name(person: &cera_core::invitations::Person) -> String {
    person.name.clone().filter(|name| !name.trim().is_empty()).unwrap_or_else(|| person.email.clone())
}

/// A flat button saying `words` that opens `person`'s popover, met in `item`'s account.
fn person_button(host: &crate::person_popover::Host, item: &Item, person: &cera_core::invitations::Person, words: &str) -> gtk::Button {
    let label = gtk::Label::builder().label(words).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(40).build();
    let button = crate::person_popover::button_in(host, Some(&item.user_id), item.whose.as_deref(), person.name.as_deref().unwrap_or_default(), &person.email, &label);
    button.set_halign(gtk::Align::Start);
    button.add_css_class("cera-person");
    button
}

/// An attendee's answer, as the list of them says it.
fn short_answer(answer: Option<Answer>) -> &'static str {
    match answer {
        Some(Answer::Yes) => "going",
        Some(Answer::Maybe) => "maybe",
        Some(Answer::No) => "not going",
        None => "not answered",
    }
}

/// The popover holding `widget`, closed.
fn close_popover(widget: &impl IsA<gtk::Widget>) {
    if let Some(popover) = widget.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
        popover.popdown();
    }
}

/// Accept, Maybe and Decline as one toggle group, the answer given chosen: choosing another sends it, and the
/// popover closes (a declined event leaves the grid unless Show Declined Events is on).
fn answer_buttons(window: &CalendarWindow, item: &Item, given: Option<Answer>) -> gtk::Box {
    let row = gtk::Box::builder().spacing(10).build();
    row.append(&icon_of("object-select-symbolic", "Answer"));
    let group = adw::ToggleGroup::builder().hexpand(true).build();
    group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Your answer")]);
    for (answer, words) in ANSWERS {
        group.add(adw::Toggle::builder().name(name_of(answer)).label(words).build());
    }
    group.set_active_name(given.map(name_of));
    let (window, item) = (window.clone(), item.clone());
    group.connect_active_name_notify(move |group| {
        let Some(chosen) = group.active_name().and_then(|name| ANSWERS.iter().map(|(answer, _)| *answer).find(|answer| name_of(*answer) == name)) else { return };
        if Some(chosen) == item.occurrence.invited.and_then(|invited| invited.answer) {
            return;
        }
        close_popover(group);
        let Some(open) = edit::account(&window, &item.user_id) else { return };
        answers::answer(open, item.calendar.clone(), item.occurrence.event_id.clone(), title_of(&item), chosen, |_| {});
    });
    row.append(&group);
    row
}

fn name_of(answer: Answer) -> &'static str {
    match answer {
        Answer::Yes => "yes",
        Answer::Maybe => "maybe",
        Answer::No => "no",
    }
}

/// Opens `item`'s popover pointing at `at`.
pub fn show(window: &CalendarWindow, item: &Item, at: &gtk::Widget) {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_start(12)
        .margin_end(12)
        .margin_top(12)
        .margin_bottom(12)
        .width_request(320)
        .build();
    let pending: Pending = Rc::default();
    let focus = match edit::editable(item) {
        Ok(()) => editable(window, item, &column, &pending),
        Err(why) => {
            read_only(window, item, &column, why);
            None
        }
    };
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(560)
        .child(&column)
        .build();
    let popover = gtk::Popover::builder().child(&scrolled).position(gtk::PositionType::Right).build();
    popover.set_parent(at);
    window.set_editing(true);
    {
        let popover = popover.downgrade();
        window.editing_for(&item.user_id, move || {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
        });
    }
    {
        let (window, item, pending) = (window.clone(), item.clone(), Rc::clone(&pending));
        popover.connect_closed(move |popover| {
            // What waited for the popover to close goes as one change, asking once.
            let changes: Vec<Change> = pending.borrow_mut().drain(..).collect();
            window.set_editing(false);
            if !changes.is_empty() {
                let said = format!("Saved “{}”", title_of(&item));
                edit::change(&window, &item, "Change", said, false, move |fields| {
                    for change in changes {
                        change(fields);
                    }
                });
            }
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
    }
    popover.popup();
    if let Some(focus) = focus {
        focus.grab_focus();
    }
}

/// A change to an event's fields, waiting for the popover to close.
type Change = Box<dyn FnOnce(&mut EventFields)>;
type Pending = Rc<RefCell<Vec<Change>>>;

/// Saves `change` now, for a one-off event with no invitees; else keeps it for the popover's close.
fn save(window: &CalendarWindow, item: &Item, pending: &Pending, said: String, change: impl FnOnce(&mut EventFields) + 'static) {
    let asks = item.occurrence.recurring || item.occurrence.changed_occurrence || !item.occurrence.attendees.is_empty();
    if asks {
        pending.borrow_mut().push(Box::new(change));
    } else {
        edit::change(window, item, "Change", said, false, change);
    }
}

/// A line of text edited in place, saved as one leaves it (Return, or the focus moving on) when it changed.
fn edited_line(entry: &gtk::Entry, then: impl Fn(String) + 'static) {
    let kept = Rc::new(RefCell::new(entry.text().to_string()));
    let then = Rc::new(then);
    let commit = {
        let (kept, then) = (Rc::clone(&kept), Rc::clone(&then));
        Rc::new(move |entry: &gtk::Entry| {
            let now = entry.text().to_string();
            if now != *kept.borrow() {
                kept.replace(now.clone());
                then(now);
            }
        })
    };
    {
        let commit = Rc::clone(&commit);
        entry.connect_activate(move |entry| commit(entry));
    }
    let focus = gtk::EventControllerFocus::new();
    let (commit, left) = (Rc::clone(&commit), entry.clone());
    focus.connect_leave(move |_| commit(&left));
    entry.add_controller(focus);
}

/// The editable popover's lines; gives the title's field, which takes the focus.
fn editable(window: &CalendarWindow, item: &Item, column: &gtk::Box, pending: &Pending) -> Option<gtk::Entry> {
    let zone = window.zone_of();
    // The title as it now is, for what the toasts say.
    let named = Rc::new(RefCell::new(title_of(item)));
    // The title, and the menu: Edit…, Duplicate, Delete.
    let head = gtk::Box::builder().spacing(6).build();
    let title = gtk::Entry::builder().text(item.occurrence.summary.trim()).placeholder_text("Title").hexpand(true).css_classes(["flat", "cera-popover-title"]).build();
    title.update_property(&[gtk::accessible::Property::Label("Title")]);
    {
        let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
        edited_line(&title, move |now| {
            named.replace(if now.trim().is_empty() { "(No Title)".to_owned() } else { now.trim().to_owned() });
            let said = format!("Renamed to “{}”", now.trim());
            save(&window, &item, &pending, said, move |fields| fields.title = now);
        });
    }
    head.append(&title);
    let menu = gio::Menu::new();
    menu.append(Some("Edit…"), Some("event.edit"));
    menu.append(Some("Duplicate"), Some("event.duplicate"));
    let deleting = gio::Menu::new();
    deleting.append(Some(if item.occurrence.recurring || item.occurrence.changed_occurrence { "Delete…" } else { "Delete" }), Some("event.delete"));
    menu.append_section(None, &deleting);
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).valign(gtk::Align::Start).css_classes(["flat"]).tooltip_text("Event Menu").build();
    head.append(&more);
    let actions = gio::SimpleActionGroup::new();
    for (name, run) in [
        ("edit", (|window, item| super::form::show(window, item)) as fn(&CalendarWindow, &Item)),
        ("duplicate", |window, item| edit::duplicate(window, item)),
        ("delete", |window, item| edit::delete(window, item)),
    ] {
        let action = gio::SimpleAction::new(name, None);
        let (window, item, head) = (window.clone(), item.clone(), head.clone());
        action.connect_activate(move |_, _| {
            if let Some(popover) = head.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
                popover.popdown();
            }
            run(&window, &item);
        });
        actions.add_action(&action);
    }
    column.insert_action_group("event", Some(&actions));
    column.append(&head);
    if item.occurrence.cancelled {
        column.append(&gtk::Label::builder().label("Cancelled by the organiser").xalign(0.0).css_classes(["dimmed"]).build());
    }

    // When: All Day, the start and the end, in the person's zone.
    let editor = WhenEditor::new(&item.occurrence.occurrence.when, &zone);
    let times = gtk::Grid::builder().row_spacing(6).column_spacing(6).build();
    let all_day = gtk::Label::builder().label("All Day").xalign(0.0).hexpand(true).build();
    times.attach(&icon_of("x-office-calendar-symbolic", "When"), 0, 0, 1, 1);
    times.attach(&all_day, 1, 0, 2, 1);
    times.attach(&editor.all_day, 3, 0, 1, 1);
    let starts = gtk::Label::builder().label("Starts").xalign(0.0).css_classes(["dimmed"]).build();
    times.attach(&starts, 1, 1, 1, 1);
    times.attach(&editor.start_date, 2, 1, 1, 1);
    times.attach(&editor.start_time, 3, 1, 1, 1);
    let ends = gtk::Label::builder().label("Ends").xalign(0.0).css_classes(["dimmed"]).build();
    times.attach(&ends, 1, 2, 1, 1);
    times.attach(&editor.end_date, 2, 2, 1, 1);
    times.attach(&editor.end_time, 3, 2, 1, 1);
    {
        let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
        editor.on_changed(move |when| {
            let when = when.clone();
            let said = format!("Moved “{}”", named.borrow());
            save(&window, &item, &pending, said, move |fields| fields.when = when.into());
        });
    }
    column.append(&times);
    let own_zone = when_words(item, &zone);
    if let Some(extra) = own_zone.split_once('\n').map(|(_, rest)| rest.to_owned()) {
        column.append(&gtk::Label::builder().label(&extra).xalign(0.0).wrap(true).css_classes(["dimmed", "caption"]).margin_start(26).build());
    }

    // The calendar, among the account's that can be written.
    let calendars: Vec<(String, String, String)> = window
        .accounts()
        .into_iter()
        .filter(|calendars| calendars.account.user_id == item.user_id)
        .flat_map(|calendars| calendars.calendars.into_iter().filter(|calendar| calendar.writable).map(|calendar| (calendar.id, calendar.name, calendar.color)))
        .collect();
    if calendars.len() > 1 {
        let row = gtk::Box::builder().spacing(10).build();
        row.append(&dot(&item.calendar.color));
        let names: Vec<&str> = calendars.iter().map(|(_, name, _)| name.as_str()).collect();
        let choose = gtk::DropDown::from_strings(&names);
        choose.set_hexpand(true);
        choose.set_selected(calendars.iter().position(|(id, _, _)| *id == item.calendar.id).unwrap_or(0) as u32);
        choose.update_property(&[gtk::accessible::Property::Label("Calendar")]);
        let (window, item) = (window.clone(), item.clone());
        choose.connect_selected_notify(move |choose| {
            if let Some((id, name, _)) = calendars.get(choose.selected() as usize).filter(|(id, _, _)| *id != item.calendar.id) {
                edit::move_to_calendar(&window, &item, id, name);
            }
        });
        row.append(&choose);
        column.append(&row);
    } else {
        column.append(&calendar_line(item));
    }

    // The place.
    let place_row = gtk::Box::builder().spacing(10).build();
    place_row.append(&icon_of("mark-location-symbolic", "Place"));
    let place = gtk::Entry::builder().text(item.occurrence.location.as_deref().unwrap_or_default()).placeholder_text("Add Place").hexpand(true).css_classes(["flat"]).build();
    place.update_property(&[gtk::accessible::Property::Label("Place")]);
    {
        let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
        edited_line(&place, move |now| {
            let said = format!("Changed the place of “{}”", named.borrow());
            save(&window, &item, &pending, said, move |fields| fields.location = now);
        });
    }
    place_row.append(&place);
    column.append(&place_row);

    people_and_state(window, item, column, true);

    // The notes, saved as the focus leaves them.
    let notes_row = gtk::Box::builder().spacing(10).build();
    notes_row.append(&icon_of("document-edit-symbolic", "Notes"));
    let notes = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).hexpand(true).top_margin(4).bottom_margin(4).left_margin(4).right_margin(4).accepts_tab(false).build();
    notes.buffer().set_text(item.occurrence.description.as_deref().unwrap_or_default().trim());
    notes.update_property(&[gtk::accessible::Property::Label("Notes")]);
    let frame = gtk::Frame::builder().child(&notes).height_request(64).css_classes(["view"]).build();
    frame.set_hexpand(true);
    {
        let kept = Rc::new(RefCell::new(item.occurrence.description.clone().unwrap_or_default().trim().to_owned()));
        let (window, item, pending, named) = (window.clone(), item.clone(), Rc::clone(pending), Rc::clone(&named));
        let focus = gtk::EventControllerFocus::new();
        let view = notes.clone();
        focus.connect_leave(move |_| {
            let buffer = view.buffer();
            let now = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string();
            if now.trim() != kept.borrow().as_str() {
                kept.replace(now.trim().to_owned());
                let said = format!("Changed the notes of “{}”", named.borrow());
                save(&window, &item, &pending, said, move |fields| fields.description = now);
            }
        });
        notes.add_controller(focus);
    }
    notes_row.append(&frame);
    column.append(&notes_row);
    Some(title)
}

/// The popover of an event that cannot be changed: what it says, and why it cannot be changed.
fn read_only(window: &CalendarWindow, item: &Item, column: &gtk::Box, why: &str) {
    let zone = window.zone_of();
    let occurrence = &item.occurrence;
    let title = gtk::Label::builder()
        .label(title_of(item))
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .max_width_chars(36)
        .css_classes(["title-3"])
        .build();
    if occurrence.cancelled {
        title.add_css_class("dimmed");
    }
    column.append(&title);
    if occurrence.cancelled {
        column.append(&gtk::Label::builder().label("Cancelled by the organiser").xalign(0.0).css_classes(["dimmed"]).build());
    }
    column.append(&line("x-office-calendar-symbolic", &when_words(item, &zone), "When"));
    column.append(&calendar_line(item));
    if let Some(place) = &occurrence.location {
        column.append(&line_of("mark-location-symbolic", place, "Place", true));
    }
    people_and_state(window, item, column, false);
    if let Some(notes) = &occurrence.description {
        column.append(&line_of("document-edit-symbolic", notes.trim(), "Notes", true));
    }
    column.append(&gtk::Label::builder().label(why).xalign(0.0).wrap(true).css_classes(["dimmed", "caption"]).build());
}
