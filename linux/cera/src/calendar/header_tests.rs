//! The Calendar window's header (DESIGN.md, "The Calendar window"): its controls in their order, the search button and the
//! main menu following the sidebar, the sidebar's state kept for the next start.

use adw::prelude::*;
use gtk::{gio, glib};

use super::CalendarWindow;

fn spin() {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
    while std::time::Instant::now() < until {
        glib::MainContext::default().iteration(false);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn window(name: &str) -> CalendarWindow {
    let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.header.{name}")).build();
    let _ = app.register(gio::Cancellable::NONE);
    let window = CalendarWindow::new(&app);
    // Wide, whatever size an earlier window was kept at, so the sidebar's own folding does not move things.
    window.window().set_default_size(1400, 800);
    window.present();
    spin();
    window
}

/// The first button under `root` with the icon `icon`.
fn button_with(root: &gtk::Widget, icon: &str) -> Option<gtk::Widget> {
    let mut child = root.first_child();
    while let Some(widget) = child {
        let named = widget.downcast_ref::<gtk::Button>().is_some_and(|button| button.icon_name().as_deref() == Some(icon))
            || widget.downcast_ref::<gtk::MenuButton>().is_some_and(|button| button.icon_name().as_deref() == Some(icon))
            || widget.downcast_ref::<gtk::ToggleButton>().is_some_and(|button| button.icon_name().as_deref() == Some(icon));
        if named {
            return Some(widget);
        }
        if let Some(found) = button_with(&widget, icon) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

/// Where `widget`'s left edge is in `header`.
fn left(widget: &gtk::Widget, header: &gtk::Widget) -> f64 {
    widget.compute_point(header, &gtk::graphene::Point::new(0.0, 0.0)).map_or(f64::NAN, |point| f64::from(point.x()))
}

/// With the sidebar hidden the header reads, start to end: search and the sidebar's toggle, New Event, the linked
/// previous, Today and next, the title, the views' toggle group, the main menu. With the sidebar in sight the pair and
/// the menu are in the sidebar's header and not in this one.
#[test]
fn the_header_reads_from_the_sidebar_toggle_to_the_menu() {
    crate::gtk_test::run("the_header_reads_from_the_sidebar_toggle_to_the_menu", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("order");
        let inner = window.inner();
        let header: gtk::Widget = inner.header.clone().upcast();
        inner.split.set_collapsed(false);
        inner.split.set_show_sidebar(true);
        spin();
        assert!(button_with(&header, "system-search-symbolic").is_none(), "the search button is in the sidebar's header");
        assert!(button_with(&header, "sidebar-show-symbolic").is_none(), "and the sidebar's toggle after it, a pair");
        assert!(button_with(&header, "open-menu-symbolic").is_none(), "and the main menu");
        assert!(button_with(&header, "list-add-symbolic").is_some(), "New Event stays in this header");

        inner.split.set_show_sidebar(false);
        spin();
        // The layout comes with the frame clock: wait for the moved button to have its place.
        let at = |icon: &str| left(&button_with(&header, icon).unwrap_or_else(|| panic!("{icon} is in the header")), &header);
        // The pair moves as one box, whose buttons keep their old places until it is laid out again: wait for New Event to
        // have been moved after it.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while button_with(&header, "system-search-symbolic").is_none_or(|search| search.width() == 0 || at("list-add-symbolic") <= at("system-search-symbolic")) && std::time::Instant::now() < until {
            spin();
        }
        let sidebar = at("sidebar-show-symbolic");
        let search = at("system-search-symbolic");
        let add = at("list-add-symbolic");
        let previous = left(inner.previous.upcast_ref(), &header);
        let next = left(inner.next.upcast_ref(), &header);
        let title = left(inner.step_title.upcast_ref(), &header);
        let views = left(inner.toggle.upcast_ref(), &header);
        let menu = at("open-menu-symbolic");
        assert!(
            search < sidebar && sidebar < add && add < previous && previous < next,
            "the start: search, toggle, New Event, previous, next ({search} {sidebar} {add} {previous} {next})"
        );
        assert!(next < title && title < views && views < menu, "then the title, the views and the menu");
        window.window().destroy();
    });
}

/// The sidebar shown or hidden by the person is kept for the next start, as Mail's and Contacts' are, and the
/// window's own placing of it is not.
#[test]
fn the_sidebar_stays_as_the_person_left_it() {
    crate::gtk_test::run("the_sidebar_stays_as_the_person_left_it", || {
        use cera_core::windows::Kind;
        let _animations = crate::gtk_test::Animations::set(false);
        crate::window_state::keep_sidebar(Kind::Calendar, true);
        let first = window("kept-first");
        assert!(first.inner().split.shows_sidebar(), "shown until hidden");
        first.inner().split.set_show_sidebar(false);
        assert!(!crate::window_state::get().layout(Kind::Calendar).sidebar, "hidden by the person: kept");
        first.window().destroy();

        let second = window("kept-second");
        assert!(!second.inner().split.shows_sidebar(), "the next start opens it hidden");
        second.inner().split.set_collapsed(true);
        second.inner().split.set_collapsed(false);
        assert!(!second.inner().split.shows_sidebar(), "folded and unfolded, still hidden");
        second.inner().split.set_show_sidebar(true);
        assert!(crate::window_state::get().layout(Kind::Calendar).sidebar);
        second.inner().split.set_collapsed(true);
        assert!(crate::window_state::get().layout(Kind::Calendar).sidebar, "the fold's own closing keeps nothing");
        assert!(crate::window_state::get().layout(Kind::Mail).sidebar, "Mail's is its own");
        second.window().destroy();
    });
}

/// The search button and the main menu cross-fade to their new place with the sidebar's slide, and move at once where
/// animations are off.
#[test]
fn the_buttons_cross_fade_to_the_next_header() {
    crate::gtk_test::run("the_buttons_cross_fade_to_the_next_header", || {
        let _animations = crate::gtk_test::Animations::set(true);
        let window = window("fade");
        let inner = window.inner();
        let header: gtk::Widget = inner.header.clone().upcast();
        inner.split.set_collapsed(false);
        inner.split.set_show_sidebar(true);
        spin();
        let menu = || button_with(&header, "open-menu-symbolic").is_some();
        assert!(!menu());
        inner.split.set_show_sidebar(false);
        assert!(!menu(), "not there the instant the sidebar starts to close: it is fading out of the sidebar's header");
        // The frame clock decides how long a fade takes on a display: wait for it, up to a few seconds.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let whole = || button_with(&header, "open-menu-symbolic").is_some_and(|menu| (menu.opacity() - 1.0).abs() < f64::EPSILON);
        while !whole() && std::time::Instant::now() < until {
            spin();
        }
        assert!(whole(), "the menu is in the header after the fade, and whole");
        let _animations = crate::gtk_test::Animations::set(false);
        inner.split.set_show_sidebar(true);
        assert!(button_with(&header, "open-menu-symbolic").is_none(), "with animations off it moves at once");
        window.window().destroy();
    });
}

/// Wide, the previous, Today and next and the views' group are in the header; folded, the group is in the bottom bar;
/// tight (at most 500sp, where the header cannot hold both), the stepping controls are in the bottom bar too, so the
/// header keeps its title and buttons at 360sp.
#[test]
fn the_controls_move_to_the_bottom_bar_as_the_window_narrows() {
    crate::gtk_test::run("the_controls_move_to_the_bottom_bar_as_the_window_narrows", || {
        let _animations = crate::gtk_test::Animations::set(false);
        let window = window("narrow");
        let inner = window.inner();
        let at = |widget: &gtk::Widget| {
            if widget.is_ancestor(&inner.header) {
                "header"
            } else if widget.is_ancestor(&inner.bottom) {
                "bottom"
            } else {
                "nowhere"
            }
        };
        let (nav, views): (gtk::Widget, gtk::Widget) = (inner.nav.clone().upcast(), inner.toggle.clone().upcast());
        window.fold(false, false, false);
        assert_eq!((at(&nav), at(&views)), ("header", "header"), "wide");
        window.fold(false, true, false);
        assert_eq!((at(&nav), at(&views)), ("header", "bottom"), "folded");
        window.fold(true, true, true);
        assert_eq!((at(&nav), at(&views)), ("bottom", "bottom"), "tight");
        window.fold(false, false, false);
        assert_eq!((at(&nav), at(&views)), ("header", "header"), "wide again");
        window.window().destroy();
    });
}
