//! Month and Agenda as the calendar review's C3 has them: a timed event a dot row below the bars of all-day events, the
//! agenda opening at today with the earlier days folded, and Today dimmed only while today is in sight.

use adw::prelude::*;
use cera_calendar::view::{View, event_of};
use cera_core::calendar::{CalendarInfo, CalendarKind};
use gtk::{gio, glib};

use super::{CalendarWindow, Item};

fn spin() {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
    while std::time::Instant::now() < until {
        glib::MainContext::default().iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn window(name: &str) -> CalendarWindow {
    let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.month.{name}")).build();
    let _ = app.register(gio::Cancellable::NONE);
    let window = CalendarWindow::new(&app);
    window.window().set_default_size(1400, 900);
    window.present();
    spin();
    window
}

fn calendar() -> CalendarInfo {
    CalendarInfo {
        id: "c".into(),
        name: "Work".into(),
        color: "#273EB2".into(),
        kind: CalendarKind::Mine,
        email: "me@proton.me".into(),
        owner: "me@proton.me".into(),
        shown_at_proton: true,
        member_id: "m".into(),
        description: String::new(),
        writable: true,
        disabled: false,
    }
}

/// A timed event of `from` to `to` o'clock on `day`, or an all-day one when `from` is `None`.
fn event(id: &str, day: jiff::civil::Date, hours: Option<(i8, i8)>) -> Item {
    let zone = jiff::tz::TimeZone::UTC;
    let when = match hours {
        Some((from, to)) => cera_calendar::recurrence::When::Timed {
            start: day.at(from, 0, 0, 0).to_zoned(zone.clone()).expect("start"),
            end: day.at(to, 0, 0, 0).to_zoned(zone.clone()).expect("end"),
        },
        None => cera_calendar::recurrence::When::AllDay { first: day, last: day },
    };
    Item {
        user_id: "u".into(),
        calendar: calendar(),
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
            link: None,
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

/// A timed event in Month is a dot row (the class `dotted`), an all-day one a bar; what does not fit a day is counted
/// in its last row, which opens the day.
#[test]
fn month_draws_timed_events_as_dot_rows_and_all_day_ones_as_bars() {
    crate::gtk_test::run("month_draws_timed_events_as_dot_rows_and_all_day_ones_as_bars", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("dots");
        let day = super::today(&window.inner().zone());
        window.show_month(day);
        spin();
        let mut items = vec![event("all", day, None)];
        items.extend((0..3).map(|at| event(&format!("t{at}"), day, Some((8 + at, 9 + at)))));
        let keys: Vec<String> = items.iter().map(Item::key).collect();
        window.inner().items.replace(items);
        window.redraw();
        spin();
        let dotted = |key: &String| window.inner_button(key).is_some_and(|button| button.has_css_class("dotted"));
        assert!(!dotted(&keys[0]), "an all-day event stays a bar");
        assert!(keys[1..].iter().all(dotted), "a timed event is a dot row");
        // Many on one day: the rest is counted, not drawn.
        let many: Vec<Item> = (0..40).map(|at| event(&format!("m{at}"), day, Some((at % 20, at % 20 + 1)))).collect();
        let shown = many.len();
        window.inner().items.replace(many);
        window.redraw();
        spin();
        let drawn = window.inner().buttons.borrow().values().filter(|button| button.has_css_class("dotted")).count();
        assert!(drawn > 0 && drawn < shown, "{drawn} of {shown} dot rows fit the day, the rest are counted");
        window.window().destroy();
    });
}

/// Agenda opens with today in sight and Today dimmed; scrolled away from today, Today is enabled and brings it back
/// (the calendar review's finding 7: Today always does something visible).
#[test]
fn today_is_dimmed_only_while_the_agenda_shows_it() {
    crate::gtk_test::run("today_is_dimmed_only_while_the_agenda_shows_it", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("today");
        let day = super::today(&window.inner().zone());
        window.inner().narrow.set(true);
        window.inner().chosen.set(View::Month);
        window.go_to_date(day);
        // The read of the period answers (with nothing, here) before the events are put in, or its answer would replace them.
        (0..4).for_each(|_| spin());
        // A long day, so the heading can be scrolled out of sight.
        let items: Vec<Item> = (0..40).map(|at| event(&format!("a{at}"), day, Some((at % 20, at % 20 + 1)))).collect();
        window.inner().items.replace(items);
        window.redraw();
        spin();
        assert_eq!(window.view(), View::Agenda);
        let enabled = |window: &CalendarWindow| window.window().is_action_enabled("today");
        assert!(!enabled(&window), "today's heading is at the top: Today is dimmed");
        let scrolled = window.shown_view().as_ref().and_then(|view| view.widget.clone().downcast::<gtk::ScrolledWindow>().ok()).expect("the agenda's list");
        let adjustment = scrolled.vadjustment();
        // Until the list has its height (a read's answer may have drawn it again just now).
        for _ in 0..20 {
            if adjustment.upper() > adjustment.page_size() * 2.0 {
                break;
            }
            spin();
        }
        // The scroll's change is followed at once, not at the next frame.
        adjustment.set_value(adjustment.upper() - adjustment.page_size());
        assert!(enabled(&window), "scrolled away from today, Today works (value {} of {}, page {})", adjustment.value(), adjustment.upper(), adjustment.page_size());
        window.show_today();
        assert!(!enabled(&window), "Today scrolled back to today's heading");
        assert!(adjustment.value() < adjustment.upper() - adjustment.page_size(), "the list moved back up");
        window.window().destroy();
    });
}

/// The agenda opens at today with the month's earlier days folded into one row, "Earlier this month: 1 day", which a
/// press unfolds; the heading of a day gone by is in the secondary dim once shown (the calendar review's finding 7).
#[test]
fn the_agenda_folds_the_earlier_days_and_a_press_unfolds_them() {
    crate::gtk_test::run("the_agenda_folds_the_earlier_days_and_a_press_unfolds_them", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("earlier");
        let day = super::today(&window.inner().zone());
        if day.day() == 1 {
            // The first of a month has no earlier day to fold.
            window.window().destroy();
            return;
        }
        window.inner().narrow.set(true);
        window.inner().chosen.set(View::Month);
        window.go_to_date(day);
        spin();
        window.inner().items.replace(vec![event("early", day.first_of_month(), Some((9, 10))), event("now", day, Some((9, 10)))]);
        window.redraw();
        spin();
        let all = |root: &gtk::Widget, class: &str| {
            let mut found = Vec::new();
            let mut stack = vec![root.clone()];
            while let Some(widget) = stack.pop() {
                if widget.has_css_class(class) {
                    found.push(widget.clone());
                }
                let mut child = widget.first_child();
                while let Some(next) = child {
                    stack.push(next.clone());
                    child = next.next_sibling();
                }
            }
            found
        };
        let root = window.shown_view().as_ref().map(|view| view.widget.clone()).expect("the agenda");
        let rows = all(&root, "cera-agenda-earlier");
        assert_eq!(rows.len(), 1, "one row folds the earlier days");
        let button = rows[0].clone().downcast::<gtk::Button>().expect("a button");
        assert_eq!(button.label().as_deref(), Some("Earlier this month: 1 day"));
        assert!(button.is_visible(), "folded: the row shows");
        let past: Vec<gtk::Widget> = all(&root, "past").into_iter().filter(|heading| heading.has_css_class("cera-agenda-day")).collect();
        assert!(past.iter().all(|heading| !heading.is_mapped()), "the days gone by are folded away: {}", past.len());
        button.emit_clicked();
        spin();
        assert!(!button.is_visible(), "unfolded: the row gives way to the days");
        assert!(past.iter().all(|heading| heading.is_mapped()), "the days gone by show");
        window.window().destroy();
    });
}
