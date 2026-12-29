//! The search button and the field it shows, the same in the Mail, Contacts and Calendar windows (DESIGN.md, "Search",
//! maintainer 2026-12-29): the button is always at the window's top left, at the start of the sidebar's header (as GNOME
//! Settings places its own), and moves to the start of the next header, after the sidebar's toggle, while the sidebar is
//! hidden or the window folds, so it never goes with the sidebar. The field slides in under the header of what is
//! searched on demand (a revealer, so the content under it moves down and nothing else does), and no window opens with
//! the focus in the field.
//!
//! The button is a toggle that shows pressed while the field is shown, bound to the revealer both ways: pressing it
//! shows the field with the focus in it, pressing it again (or Escape, or a search finishing) hides it.

use adw::prelude::*;
use gtk::glib;

/// How long the field takes to slide in or out.
const SLIDE_MS: u32 = 150;

/// The two places the button can be in, made before the headers are filled so each is packed where it belongs: the start
/// of the sidebar's header, and the start of the next header, after the sidebar's toggle. An empty one takes no room.
#[derive(Clone)]
pub struct Slots {
    pub sidebar: gtk::Box,
    pub next: gtk::Box,
}

impl Slots {
    pub fn new() -> Self {
        let slot = || gtk::Box::builder().visible(false).build();
        Self { sidebar: slot(), next: slot() }
    }
}

/// The button and the revealer holding the field's bar.
#[derive(Clone)]
pub struct SearchToggle {
    button: gtk::ToggleButton,
    revealer: gtk::Revealer,
    slots: Slots,
}

impl SearchToggle {
    /// The button (tooltip `tooltip`, which carries the key) and a revealer around `bar`, hidden. Pack
    /// [`SearchToggle::button`] at the end of the pane's header and put [`SearchToggle::revealer`] under it.
    pub fn new(tooltip: &str, bar: &impl IsA<gtk::Widget>, slots: Slots) -> Self {
        let button = gtk::ToggleButton::builder().icon_name("system-search-symbolic").tooltip_text(tooltip).build();
        button.update_property(&[gtk::accessible::Property::Label("Search")]);
        let revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .transition_duration(SLIDE_MS)
            .reveal_child(false)
            .child(bar)
            .build();
        revealer.bind_property("reveal-child", &button, "active").bidirectional().sync_create().build();
        let this = Self { button, revealer, slots };
        this.set_in_sidebar(false);
        this
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn button(&self) -> &gtk::ToggleButton {
        &self.button
    }

    /// Which header the button is in: the sidebar's, or the next.
    #[cfg(test)]
    pub fn in_sidebar(&self) -> bool {
        self.button.parent().as_ref() == Some(self.slots.sidebar.upcast_ref::<gtk::Widget>())
    }

    /// Puts the button in the sidebar's header (the sidebar is in sight) or in the next header (it is not).
    pub fn set_in_sidebar(&self, in_sidebar: bool) {
        let (from, to) = if in_sidebar { (&self.slots.next, &self.slots.sidebar) } else { (&self.slots.sidebar, &self.slots.next) };
        if self.button.parent().as_ref() == Some(from.upcast_ref::<gtk::Widget>()) {
            from.remove(&self.button);
        }
        if self.button.parent().is_none() {
            to.append(&self.button);
        }
        from.set_visible(false);
        to.set_visible(true);
    }

    pub fn revealer(&self) -> &gtk::Revealer {
        &self.revealer
    }

    /// The field is shown (or sliding in).
    #[cfg(test)]
    pub fn is_shown(&self) -> bool {
        self.revealer.reveals_child()
    }

    /// Shows the field.
    pub fn show(&self) {
        self.revealer.set_reveal_child(true);
    }

    /// Hides the field.
    pub fn hide(&self) {
        self.revealer.set_reveal_child(false);
    }

    /// Calls `then(shown)` when the field is shown or hidden, by the button or by the window.
    pub fn connect_changed(&self, then: impl Fn(bool) + 'static) {
        self.revealer.connect_reveal_child_notify(move |revealer| then(revealer.reveals_child()));
    }
}

/// Gives `entry` the focus, once the field is on its way in (a widget that is not yet shown cannot take it), with its
/// words selected.
pub fn focus(entry: &gtk::SearchEntry) {
    if !entry.grab_focus() {
        let entry = entry.clone();
        glib::idle_add_local_once(move || {
            entry.grab_focus();
        });
    }
    entry.select_region(0, -1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_shows_the_field_and_the_field_hides_with_it() {
        crate::gtk_test::run("the_button_shows_the_field_and_the_field_hides_with_it", || {
            let entry = gtk::SearchEntry::new();
            let toggle = SearchToggle::new("Search Events (Ctrl+F)", &entry, Slots::new());
            assert!(!toggle.is_shown());
            assert!(!toggle.button().is_active());
            toggle.button().set_active(true);
            assert!(toggle.is_shown(), "pressing the button shows the field");
            toggle.hide();
            assert!(!toggle.button().is_active(), "the button follows the field");
            toggle.show();
            assert!(toggle.button().is_active());
            toggle.button().set_active(false);
            assert!(!toggle.is_shown(), "pressing it again hides the field");
            assert_eq!(toggle.button().icon_name().as_deref(), Some("system-search-symbolic"));
        });
    }

    #[test]
    fn a_hidden_field_cannot_take_the_focus_so_no_window_starts_in_it() {
        crate::gtk_test::run("a_hidden_field_cannot_take_the_focus_so_no_window_starts_in_it", || {
            let entry = gtk::SearchEntry::new();
            let toggle = SearchToggle::new("Search", &entry, Slots::new());
            let other = gtk::Button::with_label("Other");
            toggle.set_in_sidebar(true);
            assert!(toggle.in_sidebar());
            toggle.set_in_sidebar(false);
            assert!(!toggle.in_sidebar());
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.append(toggle.revealer());
            column.append(&other);
            let window = gtk::Window::builder().child(&column).build();
            window.present();
            let context = glib::MainContext::default();
            for _ in 0..20 {
                context.iteration(false);
            }
            assert!(!entry.is_child_visible() || !toggle.is_shown());
            let focused = |window: &gtk::Window| gtk::prelude::GtkWindowExt::focus(window).is_some_and(|focus| focus == *entry.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&entry));
            assert!(!focused(&window), "a hidden field has no focus");
            toggle.show();
            focus(&entry);
            let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
            while std::time::Instant::now() < until {
                context.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(focused(&window), "a shown field takes the focus");
            window.close();
        });
    }
}
