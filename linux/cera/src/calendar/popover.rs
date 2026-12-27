//! An event's popover (DESIGN.md, "Making and changing events"), opened by a click or Return: its title, time (with
//! the event's own zone where it differs from the person's), calendar, place, Join when it has a meeting link, the
//! person's answer when invited, the invitees summarised, the notes. Read only in this part; editing in place comes
//! with making and changing events. Join opens the link.

use adw::prelude::*;
use cera_calendar::recurrence::When;
use cera_core::invitations::Answer;
use gtk::gio;

use super::views::{clock, short_day, title_of, when_text};
use super::{CalendarWindow, Item, style};

fn answer_words(answer: Option<Answer>) -> &'static str {
    match answer {
        Some(Answer::Yes) => "Going",
        Some(Answer::Maybe) => "Maybe going",
        Some(Answer::No) => "Not going",
        None => "Not answered yet",
    }
}

/// A line of the popover: its icon, said as `spoken`, and its words, which can be selected and copied where
/// `selectable` (the notes, the place).
fn line(icon: &str, text: &str, spoken: &str) -> gtk::Box {
    line_of(icon, text, spoken, false)
}

fn line_of(icon: &str, text: &str, spoken: &str, selectable: bool) -> gtk::Box {
    let row = gtk::Box::builder().spacing(10).build();
    let image = gtk::Image::builder().icon_name(icon).valign(gtk::Align::Start).css_classes(["dimmed"]).build();
    image.update_property(&[gtk::accessible::Property::Label(spoken)]);
    row.append(&image);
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

/// Opens `item`'s popover pointing at `at`.
pub fn show(window: &CalendarWindow, item: &Item, at: &gtk::Widget) {
    let zone = window.zone_of();
    let occurrence = &item.occurrence;
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_start(12)
        .margin_end(12)
        .margin_top(12)
        .margin_bottom(12)
        .width_request(300)
        .build();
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

    // When, in the person's zone, and in the event's own where it differs.
    let when = &occurrence.occurrence.when;
    let mut said = match when {
        When::AllDay { first, last } if first == last => format!("{}, all day", first.strftime("%A %-d %B")),
        When::AllDay { .. } => format!("{}, all day", when_text(when, &zone)),
        When::Timed { start, .. } => {
            let start = start.with_time_zone(zone.clone());
            format!("{}, {}", start.strftime("%A %-d %B"), when_text(when, &zone))
        }
    };
    if let When::Timed { start, end } = when {
        let own = start.time_zone();
        if own.iana_name().is_some() && own.iana_name() != zone.iana_name() {
            let name = own.iana_name().unwrap_or_default().replace('_', " ");
            let start_there = clock(start.time());
            let end_there = clock(end.with_time_zone(own.clone()).time());
            let day = if start.date() == start.with_time_zone(zone.clone()).date() { String::new() } else { format!("{}, ", short_day(start.date())) };
            said = format!("{said}\n{day}{start_there} to {end_there} in {name}");
        }
    }
    if occurrence.recurring {
        said = format!("{said}\nRepeats");
    }
    column.append(&line("alarm-symbolic", &said, "When"));

    // The calendar, with its colour, and its account with two or more.
    let calendar_line = gtk::Box::builder().spacing(10).build();
    let dot = gtk::Box::builder().valign(gtk::Align::Center).halign(gtk::Align::Center).margin_start(3).margin_end(3).css_classes(["cera-dot"]).build();
    dot.add_css_class(&style::class(&item.calendar.color));
    calendar_line.append(&dot);
    let calendar_name = match &item.whose {
        Some(whose) => format!("{} · {whose}", item.calendar.name),
        None => item.calendar.name.clone(),
    };
    let calendar_label = gtk::Label::builder().label(&calendar_name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    calendar_label.update_property(&[gtk::accessible::Property::Label(&format!("Calendar: {calendar_name}"))]);
    calendar_line.append(&calendar_label);
    column.append(&calendar_line);

    if let Some(place) = &occurrence.location {
        column.append(&line_of("mark-location-symbolic", place, "Place", true));
    }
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
    if let Some(invited) = occurrence.invited {
        column.append(&line("mail-unread-symbolic", &format!("Invitation: {}", answer_words(invited.answer)), "Your answer"));
    }
    if !occurrence.attendees.is_empty() {
        let names: Vec<String> = occurrence
            .attendees
            .iter()
            .map(|attendee| attendee.person.name.clone().unwrap_or_else(|| attendee.person.email.clone()))
            .collect();
        let yes = occurrence.attendees.iter().filter(|attendee| attendee.answer == Some(Answer::Yes)).count();
        let mut words = format!("{} invited: {}", occurrence.attendees.len(), cera_core::calendar::invitees_summary(&names));
        if yes > 0 {
            words = format!("{words}\n{yes} going");
        }
        if let Some(organizer) = &occurrence.organizer {
            let who = organizer.name.clone().unwrap_or_else(|| organizer.email.clone());
            words = format!("{words}\nOrganised by {who}");
        }
        column.append(&line("system-users-symbolic", &words, "Attendees"));
    }
    if let Some(notes) = &occurrence.description {
        column.append(&line_of("document-edit-symbolic", notes.trim(), "Notes", true));
    }
    if occurrence.waiting {
        column.append(&line("document-open-recent-symbolic", "Waiting to be sent: Cera sends the change once it is online", "Waiting"));
    }
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(520)
        .child(&column)
        .build();
    let popover = gtk::Popover::builder().child(&scrolled).position(gtk::PositionType::Right).build();
    popover.set_parent(at);
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        gtk::glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}
