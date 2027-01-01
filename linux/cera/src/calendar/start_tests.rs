//! Where the Calendar window starts and what its sidebar and menus show (the calendar review's C4 and C5): the focus
//! on the grid with nothing selected until the person acts, the mini month's marks, the kinds' headings, and an
//! event's menu with its keys.

use adw::prelude::*;
use cera_calendar::view::{View, event_of};
use cera_core::calendar::{CalendarInfo, CalendarKind};
use gtk::{gio, glib};

use super::{CalendarWindow, Item};

fn spin() {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
    while std::time::Instant::now() < until {
        glib::MainContext::default().iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn window(name: &str) -> CalendarWindow {
    let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.start.{name}")).build();
    let _ = app.register(gio::Cancellable::NONE);
    let window = CalendarWindow::new(&app);
    window.window().set_default_size(1400, 800);
    window.present();
    spin();
    window
}

fn calendar(kind: CalendarKind, id: &str) -> CalendarInfo {
    CalendarInfo {
        id: id.into(),
        name: "Work".into(),
        color: "#273EB2".into(),
        kind,
        email: "me@proton.me".into(),
        owner: "me@proton.me".into(),
        shown_at_proton: true,
        member_id: "m".into(),
        description: String::new(),
        writable: true,
        disabled: false,
    }
}

fn event(id: &str, day: jiff::civil::Date, from: i8, to: i8) -> Item {
    let zone = jiff::tz::TimeZone::UTC;
    let when = cera_calendar::recurrence::When::Timed { start: day.at(from, 0, 0, 0).to_zoned(zone.clone()).expect("start"), end: day.at(to, 0, 0, 0).to_zoned(zone.clone()).expect("end") };
    Item {
        user_id: "u".into(),
        calendar: calendar(CalendarKind::Mine, "c"),
        whose: None,
        occurrence: cera_core::calendar::EventOccurrence {
            calendar_id: "c".into(),
            uid: None,
            event_id: id.into(),
            summary: format!("Test {id}"),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: cera_calendar::recurrence::Occurrence { moment: cera_calendar::recurrence::Moment::Day(day), when: when.clone() },
            organizer: None,
            attendees: Vec::new(),
            invited: None,
            link: Some("https://meet.proton.me/join/x".into()),
            conference: false,
            waiting: false,
            sending: false,
            created: 0,
            refused: None,
            booked: None,
        },
        laid: event_of(&when, &zone),
    }
}

/// The window opens with the grid's focus and nothing selected: an event GTK gave the focus to as the window filled is
/// let go and the grid takes it back, until the person presses a key or clicks (the calendar review's finding 6).
#[test]
fn the_window_opens_on_the_grid_with_nothing_selected() {
    crate::gtk_test::run("the_window_opens_on_the_grid_with_nothing_selected", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("focus");
        window.show_day(window.period().first);
        let day = window.period().first;
        let item = event("a", day, 10, 11);
        let key = item.key();
        window.inner().items.replace(vec![item]);
        window.redraw();
        let button = window.inner_button(&key).expect("the event's button");
        // As GTK's own focus moves did (the page shown, the window presented): the event takes the focus.
        button.grab_focus();
        assert_eq!(window.inner().selected.borrow().as_deref(), Some(key.as_str()), "the focus selects an event");
        window.redraw();
        let focus = gtk::prelude::GtkWindowExt::focus(window.window());
        assert_ne!(focus.as_ref(), window.inner_button(&key).as_ref(), "the event is let go");
        assert!(focus.is_some_and(|focus| focus.is_ancestor(&window.inner().host)), "the grid has the focus");
        assert_eq!(window.inner().selected.borrow().as_deref(), None, "nothing is selected");
        // Once the person has acted, what they chose is kept as the view is drawn again.
        window.inner().acted.set(true);
        let button = window.inner_button(&key).expect("the event's button");
        button.grab_focus();
        window.redraw();
        assert_eq!(window.inner().selected.borrow().as_deref(), Some(key.as_str()), "chosen by the person, it stays");
        window.window().destroy();
    });
}

/// The mini month bands the week shown in Week, rings the day in Day, and marks nothing in Month; today is its own
/// mark (the calendar review's finding 9).
#[test]
fn the_mini_month_marks_the_period_shown() {
    crate::gtk_test::run("the_mini_month_marks_the_period_shown", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("mini");
        let marked = |window: &CalendarWindow, class: &str| window.inner().sidebar.day_buttons().iter().filter(|button| button.has_css_class(class)).count();
        let day = window.period().first;
        window.inner().chosen.set(View::Week);
        window.go_to_date(day);
        spin();
        assert_eq!(marked(&window, "band"), 7, "the week shown");
        assert_eq!(marked(&window, "band-first"), 1);
        assert_eq!(marked(&window, "band-last"), 1);
        assert_eq!(marked(&window, "ring"), 0);
        window.show_day(day);
        spin();
        assert_eq!((marked(&window, "band"), marked(&window, "ring")), (0, 1), "the day shown, ringed");
        window.show_month(day);
        spin();
        assert_eq!((marked(&window, "band"), marked(&window, "ring")), (0, 0), "Month needs no map");
        assert!(marked(&window, "today") <= 1, "today, its own mark");
        window.window().destroy();
    });
}

/// A kind's heading shows where an account has two kinds, or is the only account; one account's calendars of one kind
/// under its own heading have none.
#[test]
fn kind_headings_show_only_where_they_tell_groups_apart() {
    crate::gtk_test::run("kind_headings_show_only_where_they_tell_groups_apart", || {
        let sidebar = super::sidebar::Sidebar::new();
        let headings = |sidebar: &super::sidebar::Sidebar| -> Vec<String> {
            let mut found = Vec::new();
            let mut child = sidebar.widget().child().and_then(|viewport| viewport.first_child()).and_then(|column| column.last_child()).and_then(|bookings| bookings.prev_sibling()).and_then(|calendars| calendars.first_child());
            while let Some(widget) = child {
                if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                    found.push(label.label().to_string());
                }
                child = widget.next_sibling();
            }
            found
        };
        let group = |user: &str, heading: Option<&str>, kinds: &[CalendarKind]| super::sidebar::AccountGroup {
            user_id: user.into(),
            heading: heading.map(str::to_owned),
            calendars: kinds.iter().enumerate().map(|(at, kind)| (calendar(*kind, &format!("c{at}")), true)).collect(),
        };
        let toggle: super::sidebar::Toggle = std::rc::Rc::new(|_, _, _| {});
        sidebar.show_calendars(vec![group("a", Some("Private"), &[CalendarKind::Mine, CalendarKind::Mine]), group("b", Some("Work"), &[CalendarKind::Mine, CalendarKind::Holidays])], toggle.clone());
        assert_eq!(headings(&sidebar), ["Private", "Work", "My Calendars", "Holidays"], "Private's one kind has no heading");
        sidebar.show_calendars(vec![group("a", None, &[CalendarKind::Mine])], toggle);
        assert_eq!(headings(&sidebar), ["My Calendars"], "a lone account's list keeps its heading");
    });
}

/// An event's menu shows each entry's key, the window's key that does it: Return for Open, Ctrl+J, Ctrl+E, Ctrl+D,
/// Ctrl+C and Delete ("Across the flow" C).
#[test]
fn an_event_s_menu_shows_its_keys() {
    let item = event("a", jiff::civil::date(2026, 12, 30), 10, 11);
    let model = super::event_menu::model(&item);
    let mut keys = Vec::new();
    for section in 0..model.n_items() {
        let Some(section) = model.item_link(section, gio::MENU_LINK_SECTION) else { continue };
        for at in 0..section.n_items() {
            let label = section.item_attribute_value(at, gio::MENU_ATTRIBUTE_LABEL, None).and_then(|label| label.get::<String>()).unwrap_or_default();
            let accel = section.item_attribute_value(at, "accel", None).and_then(|accel| accel.get::<String>());
            keys.push((label, accel));
        }
    }
    let key = |label: &str| keys.iter().find(|(known, _)| known == label).and_then(|(_, accel)| accel.clone());
    assert_eq!(key("Open").as_deref(), Some("Return"));
    assert_eq!(key("Join Meeting").as_deref(), Some("<Control>j"));
    assert_eq!(key("Edit…").as_deref(), Some("<Control>e"));
    assert_eq!(key("Duplicate").as_deref(), Some("<Control>d"));
    assert_eq!(key("Copy").as_deref(), Some("<Control>c"));
    assert_eq!(key("Delete").as_deref(), Some("Delete"));
}
