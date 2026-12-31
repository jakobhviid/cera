//! The new event's card opens each way a person asks for it: the header's New Event button, Ctrl+N and a drag on
//! empty time. In Day the placeholder spans the grid, and a card always placed to its right had no room there: GTK
//! closed it as it opened, and nothing showed (seen on the VM, 2026-12-31).

use adw::prelude::*;
use cera_calendar::view::View;
use gtk::{gio, glib};

use super::CalendarWindow;
use super::views::Hit;

fn spin(millis: u64) {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(millis);
    while std::time::Instant::now() < until {
        glib::MainContext::default().iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn window(name: &str, view: View) -> CalendarWindow {
    let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.newevent.{name}")).build();
    let _ = app.register(gio::Cancellable::NONE);
    super::bind_keys(&app);
    let window = CalendarWindow::new(&app);
    window.window().set_default_size(1280, 800);
    window.present();
    spin(300);
    window.set_view(view);
    spin(300);
    window
}

/// The header's button that runs `action`.
fn button_for(root: &gtk::Widget, action: &str) -> Option<gtk::Button> {
    if let Some(button) = root.downcast_ref::<gtk::Button>()
        && button.action_name().as_deref() == Some(action)
        && button.is_mapped()
    {
        return Some(button.clone());
    }
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Some(found) = button_for(&widget, action) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

/// A point of empty time in the grid shown, in its host's coordinates.
fn empty_time(window: &CalendarWindow) -> (f64, f64) {
    let host: gtk::Widget = window.host().clone().upcast();
    let view = window.shown_view();
    let view = view.as_ref().expect("a view shown");
    let x = f64::from(host.width()) * 0.6;
    (1..10)
        .map(|tenth| f64::from(host.height()) * f64::from(tenth) / 10.0)
        .find(|&y| matches!(view.hit(&host, x, y), Some(Hit::Time(_))) && host.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|picked| view.is_ground(&picked)))
        .map(|y| (x, y))
        .expect("empty time in the grid")
}

fn assert_shown(how: &str, view: View) {
    spin(500);
    assert!(super::placeholder::card_on_screen(), "the card opened by {how} in {view:?} is on the screen");
    super::placeholder::close_card();
    spin(200);
}

#[test]
fn the_new_events_card_opens_by_the_button_ctrl_n_and_a_drag() {
    crate::gtk_test::run("the_new_events_card_opens_by_the_button_ctrl_n_and_a_drag", || {
        let _animations = crate::gtk_test::Animations::set(false);
        super::edit::TEST_CALENDAR.with(|chosen| chosen.replace(Some(("u".to_owned(), "c".to_owned()))));
        // At ten in the morning, and at half past eleven at night, when the next whole hour is midnight, tomorrow: a
        // time the day shown has no column for. The clock is the test's, so it passes at any hour of the real one.
        for (hour, minute) in [(10, 0), (23, 30)] {
            super::quick::TEST_CLOCK.with(|clock| clock.set(Some((hour, minute))));
            for view in [View::Day, View::Week] {
                for how in ["the button", "Ctrl+N", "a drag on empty time"] {
                    let window = window(&format!("{view:?}{}{hour}", how.len()).to_lowercase(), view);
                    let root: gtk::Widget = window.window().clone().upcast();
                    match how {
                        "the button" => button_for(&root, "win.new-event").expect("the header's New Event button").emit_clicked(),
                        "Ctrl+N" => {
                            let app = window.window().application().expect("the window's application");
                            let actions = app.actions_for_accel("<Control>n");
                            assert!(actions.iter().any(|action| action == "win.new-event"), "Ctrl+N runs New Event: {actions:?}");
                            assert!(WidgetExt::activate_action(&root, "win.new-event", None).is_ok());
                        }
                        _ => {
                            let (x, y) = empty_time(&window);
                            super::drag::drag_through(&window, x, y, 0.0, 40.0);
                        }
                    }
                    assert_shown(&format!("{how} at {hour}:{minute:02}"), view);
                    window.window().close();
                    spin(100);
                }
            }
        }
        super::quick::TEST_CLOCK.with(|clock| clock.set(None));
        super::edit::TEST_CALENDAR.with(|chosen| chosen.replace(None));
    });
}
