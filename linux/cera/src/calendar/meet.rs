//! Proton Meet links in the Calendar window (DESIGN.md, "Making and changing events"): the meeting's line of the event's
//! card and pane (`card_line`: Add Proton Meet Link, made with the change; the link once made, with Join Meeting, Copy
//! Link and Remove Meet Link), and Proton's Add Proton Meet Links Automatically turned off from a toast. What a link is and how it is made is the core's (`cera_core::calendar`, `create_meet_link`,
//! `adds_meet_link`); removing one only takes it out of the event, and Proton deletes the meeting itself.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::CalendarSetting;
use cera_core::core::OpenAccount;
use gtk::gio;

use super::line::{Does, Icon, Line};
use super::{CalendarWindow, Item, edit};
use crate::tasks;

/// Turns Proton's Add Proton Meet Links Automatically off for `open`'s account, as the web calendar's notice does.
pub fn turn_off_automatic(window: &CalendarWindow, open: Arc<OpenAccount>) {
    let window = window.clone();
    tasks::run(async move { open.set_calendar_setting(CalendarSetting::MeetLinksAutomatically(false)).await }, move |done| match done {
        Ok(_) => window.toast("Proton Meet links are no longer added automatically"),
        Err(problem) => window.toast(&format!("The setting could not be changed: {problem}")),
    });
}

/// The card's meeting line (DESIGN.md, "The event line"), right under When: where the event has a link, the meeting's
/// service by name ("Proton Meet") and never the link, which carries the meeting's password; while joining is on offer
/// (from ten minutes before until the end, as the notification and the tray offer it) **Join** with the service's name
/// as the card's one prominent button, and pressing the line joins too. Its menu (also the Menu key and Shift+F10 on
/// the line): Join Meeting while the button is not shown, Copy Link, and Remove Meet Link where the link is the
/// event's conference and the person organizes it. Where the person organizes an event with no link, the line says
/// "Add Proton Meet Link", dimmed, and pressing it makes one with the change (`edit::add_meet_link`) while the card
/// waits, saying "Adding a Proton Meet link…", then shows the link's line; a change that asks first ("Send Update?")
/// closes the card for the question, and one cancelled or refused offers Add Proton Meet Link again. None for an event
/// with no link the person cannot add one to.
pub fn card_line(window: &CalendarWindow, item: &Item, organizing: bool) -> Option<Line> {
    let occurrence = &item.occurrence;
    // A cancelled event has no meeting: its link goes nowhere, and the card does not offer it.
    if occurrence.cancelled {
        return None;
    }
    let icon = Icon::Named("camera-video-symbolic", "Meeting");
    match &occurrence.link {
        Some(link) => {
            let line = Line::new(icon, cera_calendar::links::service_name(link), None, Does::Reads);
            show_link(window, item, &line, link, organizing && occurrence.conference);
            Some(line)
        }
        None if organizing && !occurrence.cancelled => {
            let line = Line::new(icon, "Add Proton Meet Link", None, Does::Acts);
            line.set_hint(true);
            let (window, item) = (window.clone(), item.clone());
            line.on_press(move |line| add_from_card(&window, &item, line));
            Some(line)
        }
        None => None,
    }
}

/// When joining `item` is on offer now, in words: "starts in 6 min", "on now".
fn on_offer(item: &Item, now: &jiff::Zoned) -> Option<String> {
    let cera_calendar::recurrence::When::Timed { start, end } = &item.occurrence.occurrence.when else { return None };
    let event = cera_core::tray::Event {
        title: String::new(),
        start: start.clone(),
        end: end.clone(),
        all_day: false,
        link: Some(String::new()),
        account: String::new(),
        calendar_id: String::new(),
        event_id: String::new(),
    };
    if item.occurrence.cancelled || !cera_core::tray::join_open(&event, now) {
        return None;
    }
    Some(if start.timestamp() > now.timestamp() { format!("starts {}", cera_core::tray::in_words(start, now)) } else { "on now".to_owned() })
}

/// Fills `line` with the meeting at `link`: Join while it is on offer, the service's name otherwise, and its menu.
fn show_link(window: &CalendarWindow, item: &Item, line: &Line, link: &str, removable: bool) {
    let service = cera_calendar::links::service_name(link);
    let offered = on_offer(item, &jiff::Zoned::now());
    let open = {
        let (link, window) = (link.to_owned(), window.clone());
        Rc::new(move |widget: &gtk::Widget| {
            super::popover::close_popover(widget);
            gtk::UriLauncher::new(&link).launch(Some(window.window()), gio::Cancellable::NONE, |_| {});
        })
    };
    match &offered {
        Some(when) => {
            let join = gtk::Button::builder().label(format!("Join {service}")).css_classes(["suggested-action"]).halign(gtk::Align::Start).build();
            let open_now = Rc::clone(&open);
            join.connect_clicked(move |button| open_now(button.upcast_ref()));
            let content = gtk::Box::builder().spacing(12).build();
            content.append(&join);
            content.append(&gtk::Label::builder().label(when).xalign(0.0).css_classes(["dimmed"]).build());
            line.set_content(&content);
            line.set_text(&format!("Join {service}"), when);
            line.set_does(Does::Acts);
            let open_now = Rc::clone(&open);
            line.on_press(move |line| open_now(line.row().upcast_ref()));
        }
        None => {
            line.set_hint(false);
            line.set_text(service, "");
            line.set_does(Does::Reads);
        }
    }
    let menu = gio::Menu::new();
    if offered.is_none() {
        menu.append(Some("Join Meeting"), Some("meet.join"));
    }
    menu.append(Some("Copy Link"), Some("meet.copy"));
    if removable {
        menu.append(Some("Remove Meet Link"), Some("meet.remove"));
    }
    let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).css_classes(["flat"]).tooltip_text("Meeting Menu").valign(gtk::Align::Center).build();
    let actions = gio::SimpleActionGroup::new();
    let join = gio::SimpleAction::new("join", None);
    {
        let (open, weak) = (Rc::clone(&open), button.downgrade());
        join.connect_activate(move |_, _| {
            if let Some(button) = weak.upgrade() {
                open(button.upcast_ref());
            }
        });
    }
    let copy = gio::SimpleAction::new("copy", None);
    {
        let (link, window) = (link.to_owned(), window.clone());
        copy.connect_activate(move |_, _| {
            window.window().clipboard().set_text(&link);
            window.toast("Meeting link copied");
        });
    }
    let remove = gio::SimpleAction::new("remove", None);
    {
        let (window, item, weak) = (window.clone(), item.clone(), button.downgrade());
        remove.connect_activate(move |_, _| {
            if let Some(button) = weak.upgrade() {
                super::popover::close_popover(&button);
            }
            remove_from(&window, &item);
        });
    }
    for action in [join, copy, remove] {
        actions.add_action(&action);
    }
    button.insert_action_group("meet", Some(&actions));
    line.add_menu(&button);
}

/// Add Proton Meet Link pressed on the card: the link made with the change, the line saying so while it waits.
fn add_from_card(window: &CalendarWindow, item: &Item, line: &Line) {
    line.set_does(Does::Reads);
    line.set_hint(false);
    line.set_text("Adding a Proton Meet link…", "");
    crate::drag::announce(window.window(), "Adding a Proton Meet link");
    let (asking, ended) = (line.clone(), line.clone());
    let (window_then, item_then) = (window.clone(), item.clone());
    edit::add_meet_link(
        window,
        item,
        edit::MeetHeard {
            asking: Box::new(move || super::popover::close_popover(asking.row())),
            ended: Box::new(move |conference| match conference {
                Some(conference) => show_link(&window_then, &item_then, &ended, &conference.url, true),
                None => {
                    ended.set_text("Add Proton Meet Link", "");
                    ended.set_hint(true);
                    ended.set_does(Does::Acts);
                }
            }),
        },
    );
}

/// Takes the conference out of `item`'s event from its popover; Proton deletes its meeting itself.
pub fn remove_from(window: &CalendarWindow, item: &Item) {
    let said = format!("Removed the meeting link from “{}”", super::views::title_of(item));
    edit::change(window, item, "Remove Meet Link", said, false, |fields| fields.conference = None);
}

/// What Join Meeting (Ctrl+J, Go To) joins: the event selected where it has a meeting link, else the soonest shown
/// whose Join is on offer now, from ten minutes before it starts until it ends (`cera_core::tray::join_open`), as the
/// notification and the tray offer it.
pub fn to_join(window: &CalendarWindow) -> Option<Item> {
    let inner = window.inner();
    let selected = inner.selected.borrow().clone().and_then(|key| window.item(&key));
    if let Some(item) = selected.filter(|item| item.occurrence.link.is_some() && !item.occurrence.cancelled) {
        return Some(item);
    }
    let now = jiff::Zoned::now();
    let items = inner.items.borrow();
    items
        .iter()
        .filter(|item| !item.occurrence.cancelled && !item.declined())
        .filter_map(|item| {
            let cera_calendar::recurrence::When::Timed { start, end } = &item.occurrence.occurrence.when else { return None };
            let event = cera_core::tray::Event { title: String::new(), start: start.clone(), end: end.clone(), all_day: false, link: item.occurrence.link.clone(), account: String::new(), calendar_id: String::new(), event_id: String::new() };
            cera_core::tray::join_open(&event, &now).then(|| (start.timestamp(), item))
        })
        .min_by_key(|(start, _)| *start)
        .map(|(_, item)| item.clone())
}

/// Join Meeting: opens the meeting's link, or says there is none to join now.
pub fn join(window: &CalendarWindow) {
    match to_join(window).and_then(|item| item.occurrence.link) {
        Some(link) => gtk::UriLauncher::new(&link).launch(Some(window.window()), gio::Cancellable::NONE, |_| {}),
        None => window.toast("No meeting to join now"),
    }
}
