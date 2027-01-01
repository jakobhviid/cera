//! Up Next in the Calendar's sidebar (DESIGN.md, "The Calendar window"; D-0072): today's events still to come above the
//! mini month, each with its time, its place and **Join** where its meeting has a link; a click on an event opens it in
//! the window. Off until the person turns it on, from the window's main menu (Show Up Next), Go To and Preferences,
//! Calendar, View.
//!
//! The list, its order, its words and each Join are the core's (`cera_core::calendar_up_next`, from
//! `cera_calendar::up_next`, the list the Mac's menu bar panel draws too). It reads what the tray read from the store
//! (`crate::tray`, once a minute and as the store changes), so it **asks Proton nothing**, and is drawn again every
//! half minute for the countdown and the events that have ended.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::calendar_up_next::{self as list, Row};
use cera_core::tray::Event;
use gtk::glib;
use gtk::glib::prelude::ToVariant;

/// How often the list is drawn again from what was read: the countdown and the events that ended.
const EVERY: u32 = 30;

const STYLE: &str = ".cera-up-next-bar { min-width: 4px; border-radius: 2px; }
.cera-up-next-row { padding: 2px 0; }";

struct Inner {
    /// The sidebar's box the list is drawn in, hidden while Show Up Next is off.
    root: gtk::Box,
    /// What the tray last read.
    events: RefCell<Vec<Event>>,
}

#[derive(Clone)]
pub struct UpNext(Rc<Inner>);

impl UpNext {
    /// The list in `root` (the sidebar's box for it), following the tray's readings and the clock for as long as the box
    /// lives, shown while the setting is on.
    pub fn new(root: gtk::Box) -> Self {
        install_style();
        let this = Self(Rc::new(Inner { root, events: RefCell::new(crate::tray::events()) }));
        let weak = Rc::downgrade(&this.0);
        crate::tray::follow_events(move |events| {
            let Some(inner) = weak.upgrade() else { return false };
            inner.events.replace(events.to_vec());
            Self(inner).draw();
            true
        });
        let weak = Rc::downgrade(&this.0);
        glib::timeout_add_seconds_local(EVERY, move || {
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            Self(inner).draw();
            glib::ControlFlow::Continue
        });
        this.apply();
        this
    }

    /// Shows or hides the list as Show Up Next says, and draws it when shown.
    pub fn apply(&self) {
        let on = crate::settings::get().show_up_next;
        self.0.root.set_visible(on);
        if on {
            self.draw();
        }
    }

    /// Draws the list at `now` from `events`, as a test's clock and events say.
    #[cfg(test)]
    pub fn show(&self, events: &[Event], now: &jiff::Zoned) {
        self.0.events.replace(events.to_vec());
        self.draw_at(now);
    }

    fn draw(&self) {
        if !self.0.root.is_visible() {
            return;
        }
        self.draw_at(&jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system()));
    }

    fn draw_at(&self, now: &jiff::Zoned) {
        let root = &self.0.root;
        while let Some(child) = root.first_child() {
            root.remove(&child);
        }
        let events = self.0.events.borrow().clone();
        let rows = list::rows_of_tray(&events, now, &crate::tray::clock);
        root.append(&gtk::Label::builder().label(list::HEADING).xalign(0.0).margin_start(12).margin_end(12).margin_top(6).css_classes(["caption-heading", "dimmed"]).build());
        if rows.is_empty() {
            let nothing = gtk::Label::builder().label(list::NOTHING).xalign(0.0).margin_start(12).margin_end(12).margin_top(4).margin_bottom(6).css_classes(["dimmed"]).build();
            root.append(&nothing);
            return;
        }
        let parent = root.root().and_downcast::<gtk::Window>();
        for row in &rows {
            let Some(event) = events.get(row.index) else { continue };
            root.append(&row_of(row, event, parent.as_ref()));
        }
        root.update_property(&[gtk::accessible::Property::Label(list::HEADING)]);
    }
}

/// The window has read its period (a change made here or in Proton's own apps rang the store): while Up Next shows, the
/// tray reads the store again at once, so a new event or a moved one is listed now rather than at the next minute. It
/// reads what the store holds and asks Proton nothing.
pub fn store_read(window: &super::CalendarWindow) {
    if !crate::settings::get().show_up_next {
        return;
    }
    let model = window.inner().model.borrow().clone();
    if let Some(model) = model {
        crate::tray::refresh(&model);
    }
}

/// One event: the calendar's colour as a bar, its title, time and place (a click opens the event, as a notification of
/// it does), and Join under them where the meeting has a link.
fn row_of(row: &Row, event: &Event, parent: Option<&gtk::Window>) -> gtk::Box {
    let bar = gtk::Box::builder().css_classes(["cera-up-next-bar"]).build();
    if let Some(colour) = row.colour.as_deref() {
        bar.add_css_class(&super::style::class(colour));
        bar.add_css_class("cera-dot");
    }
    let title = gtk::Label::builder().label(&row.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build();
    let when = gtk::Label::builder().label(&row.when).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "dimmed"]).build();
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).halign(gtk::Align::Start).build();
    texts.append(&title);
    texts.append(&when);
    if let Some(place) = &row.place {
        texts.append(&gtk::Label::builder().label(place).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "dimmed"]).build());
    }
    let open = gtk::Button::builder().child(&texts).css_classes(["flat"]).hexpand(true).tooltip_text(format!("{} (Show Event)", row.spoken)).build();
    open.update_property(&[gtk::accessible::Property::Label(&row.spoken)]);
    let target = (event.account.clone(), event.calendar_id.clone(), event.event_id.clone(), event.start.timestamp().as_second(), event.all_day).to_variant();
    // The target first: GTK checks an action's parameter type as the name is set (`next_event`).
    open.set_action_target_value(Some(&target));
    open.set_action_name(Some("app.notification-event"));
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    column.append(&open);
    if let Some(join) = &row.join {
        let button = gtk::Button::builder().label(&join.title).halign(gtk::Align::Start).margin_start(12).margin_bottom(2).build();
        if join.prominent {
            button.add_css_class("suggested-action");
        }
        let (link, parent) = (join.link.clone(), parent.cloned());
        button.connect_clicked(move |_| crate::meeting::join(parent.as_ref(), &link));
        column.append(&button);
    }
    let line = gtk::Box::builder().spacing(4).margin_start(8).margin_end(8).css_classes(["cera-up-next-row"]).build();
    line.append(&bar);
    line.append(&column);
    line
}

fn install_style() {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.with(|done| done.replace(true)) {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, hour: i8, link: Option<&str>) -> Event {
        let zone = jiff::tz::TimeZone::system();
        let start = jiff::Timestamp::now().to_zoned(zone).start_of_day().unwrap().checked_add(jiff::Span::new().hours(hour)).unwrap();
        let end = start.checked_add(jiff::Span::new().hours(1)).unwrap();
        Event {
            title: title.into(),
            start,
            end,
            all_day: false,
            link: link.map(str::to_owned),
            account: "u1".into(),
            calendar_id: "c1".into(),
            event_id: format!("e-{title}"),
            colour: Some("#3366cc".into()),
            place: Some("Room 4".into()),
        }
    }

    fn texts(root: &gtk::Widget, found: &mut Vec<String>) {
        if let Some(label) = root.downcast_ref::<gtk::Label>() {
            found.push(label.label().to_string());
        }
        if let Some(button) = root.downcast_ref::<gtk::Button>()
            && let Some(label) = button.label()
        {
            found.push(label.to_string());
        }
        let mut child = root.first_child();
        while let Some(widget) = child {
            texts(&widget, found);
            child = widget.next_sibling();
        }
    }

    /// The list is hidden until the setting turns it on; drawn, it lists today's events not over with their time and
    /// place, Join on a meeting only (prominent in its time), and says so when today holds nothing more.
    #[test]
    fn it_lists_the_events_still_to_come_with_join_on_meetings() {
        crate::gtk_test::run("it_lists_the_events_still_to_come_with_join_on_meetings", || {
            let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
            let up_next = UpNext::new(root.clone());
            assert!(!root.is_visible(), "off by default (D-0072)");
            root.set_visible(true);
            let zone = jiff::tz::TimeZone::system();
            let midnight = jiff::Timestamp::now().to_zoned(zone.clone()).start_of_day().unwrap();
            let noon = midnight.checked_add(jiff::Span::new().hours(12)).unwrap();
            up_next.show(&[event("Standup", 9, None), event("Design review", 14, Some("https://meet.proton.me/join/id")), event("Budget", 16, None)], &noon);
            let mut found = Vec::new();
            texts(root.upcast_ref(), &mut found);
            assert_eq!(found.first().map(String::as_str), Some("Up Next"));
            assert!(found.iter().any(|text| text == "Design review") && found.iter().any(|text| text == "Budget"));
            assert!(!found.iter().any(|text| text == "Standup"), "the morning's is over: {found:?}");
            assert_eq!(found.iter().filter(|text| text.starts_with("Join")).collect::<Vec<_>>(), ["Join Proton Meet"], "Join on the meeting alone");
            assert!(found.iter().any(|text| text.contains("in 2 h")), "the next has its countdown: {found:?}");
            let evening = midnight.checked_add(jiff::Span::new().hours(20)).unwrap();
            up_next.show(&[event("Standup", 9, None)], &evening);
            let mut found = Vec::new();
            texts(root.upcast_ref(), &mut found);
            assert_eq!(found, ["Up Next", "Nothing more today"]);
        });
    }
}
