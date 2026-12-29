//! The Next event row at the foot of Mail's sidebar (DESIGN.md, "The sidebar"): "Next: Design review, 14:00" with a
//! calendar icon, which opens the Calendar window at the event. It teaches that Calendar exists by showing what is in
//! it. It says what the tray read (`crate::tray`, `cera_core::tray::Summary::next_row`) from the store, once a minute
//! and when the store changes: it asks Proton nothing.

use adw::prelude::*;
use cera_core::tray::NextRow;
use gtk::glib::prelude::ToVariant;

/// The row: a flat button that shows while there is an event to name.
#[derive(Clone)]
pub struct NextEvent {
    button: gtk::Button,
    /// "Next: Design review", cut with an ellipsis when the sidebar is narrow, and the time after it, never cut.
    label: gtk::Label,
    when: gtk::Label,
}

impl NextEvent {
    /// A row showing what the tray last read, and following it from now on for as long as the row lives.
    pub fn new() -> Self {
        let label = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).xalign(0.0).build();
        let when = gtk::Label::builder().xalign(0.0).build();
        let icon = gtk::Image::from_icon_name("x-office-calendar-symbolic");
        let content = gtk::Box::builder().spacing(8).halign(gtk::Align::Start).build();
        content.append(&icon);
        content.append(&label);
        content.append(&when);
        let button = gtk::Button::builder()
            .child(&content)
            .css_classes(["flat", "cera-next-event"])
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(6)
            .margin_end(6)
            .visible(false)
            .build();
        let this = Self { button, label, when };
        this.show(crate::tray::next_row());
        let weak = this.button.downgrade();
        let follower = this.clone();
        crate::tray::follow_next_row(move |row| {
            if weak.upgrade().is_none() {
                return false;
            }
            follower.show(row);
            true
        });
        this
    }

    pub fn widget(&self) -> &gtk::Button {
        &self.button
    }

    /// Says `row`, or hides the row when there is none. Its click opens the event in the Calendar window, as the
    /// notification of the same event does.
    fn show(&self, row: Option<NextRow>) {
        let Some(row) = row else {
            self.button.set_visible(false);
            return;
        };
        self.label.set_label(&format!("{}: {}", row.lead, row.event.title));
        self.when.set_label(&format!(", {}", row.when));
        self.button.set_tooltip_text(Some(&format!("{} (Show in Calendar)", row.words)));
        self.button.update_property(&[gtk::accessible::Property::Label(&format!("{}, show in Calendar", row.words))]);
        let event = row.event;
        let target = (event.account.clone(), event.calendar_id.clone(), event.event_id.clone(), event.start.timestamp().as_second(), event.all_day).to_variant();
        // The target first: GTK checks an action's parameter type as the name is set, and a name with no target yet
        // is reported as a mismatch (the session log's six "can't be activated" warnings).
        self.button.set_action_target_value(Some(&target));
        self.button.set_action_name(Some("app.notification-event"));
        self.button.set_visible(true);
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::tray::{Event, Summary};

    fn summary(events: Vec<Event>) -> Summary {
        Summary { has_accounts: true, events, ..Summary::default() }
    }

    fn event(title: &str, hour: i8) -> Event {
        let zone = jiff::tz::TimeZone::system();
        let start = jiff::Timestamp::now().to_zoned(zone.clone()).start_of_day().unwrap().checked_add(jiff::Span::new().hours(hour)).unwrap();
        let end = start.checked_add(jiff::Span::new().hours(1)).unwrap();
        Event { title: title.into(), start, end, all_day: false, link: None, account: "u1".into(), calendar_id: "c1".into(), event_id: "e1".into() }
    }

    /// The row's click activates `app.notification-event` with the event as its parameter, and GTK never reports the
    /// action as one that cannot be activated (the name once came before the target: a parameter type mismatch
    /// against a NULL target, logged each time an event arrived).
    #[test]
    fn the_click_activates_the_action_with_the_event_and_gtk_is_quiet() {
        crate::gtk_test::run("the_click_activates_the_action_with_the_event_and_gtk_is_quiet", || {
            use gtk::gio;
            use std::cell::RefCell;
            use std::rc::Rc;
            // GTK reports through structured logging, which a log handler never sees: this run's writer keeps each
            // message and prints it as the default one does. It is set once for the process, by the one test that reads it.
            static HEARD: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
            gtk::glib::log_set_writer_func(|level, fields| {
                if let Some(message) = fields.iter().find(|field| field.key() == "MESSAGE").and_then(|field| field.value_str()) {
                    HEARD.lock().expect("the log").push(message.to_owned());
                }
                gtk::glib::log_writer_standard_streams(level, fields)
            });
            crate::tray::tell_next_row(&summary(Vec::new()));
            let row = NextEvent::new();
            let group = gio::SimpleActionGroup::new();
            let action = gio::SimpleAction::new("notification-event", Some(&<(String, String, String, i64, bool)>::static_variant_type()));
            type Target = (String, String, String, i64, bool);
            let got: Rc<RefCell<Vec<Target>>> = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&got);
            action.connect_activate(move |_, target| {
                if let Some(target) = target.and_then(|target| target.get::<Target>()) {
                    sink.borrow_mut().push(target);
                }
            });
            group.add_action(&action);
            row.widget().insert_action_group("app", Some(&group));
            let mut late = event("Design review", 23);
            late.end = late.start.checked_add(jiff::Span::new().minutes(30)).unwrap();
            crate::tray::tell_next_row(&summary(vec![late.clone()]));
            if row.widget().is_visible() {
                row.widget().emit_clicked();
                let got = got.borrow();
                assert_eq!(got.len(), 1, "the click ran the action once");
                assert_eq!((got[0].0.as_str(), got[0].1.as_str(), got[0].2.as_str(), got[0].3, got[0].4), ("u1", "c1", "e1", late.start.timestamp().as_second(), false));
            }
            crate::tray::tell_next_row(&summary(Vec::new()));
            let heard = HEARD.lock().expect("the log");
            assert!(heard.iter().all(|line| !line.contains("can't be activated")), "GTK reported the action: {heard:?}");
        });
    }

    /// The row is not there with no event, says the next one when the store has it, and follows the tray's next reading,
    /// opening the event as a notification of it does.
    #[test]
    fn the_row_follows_the_tray_and_opens_the_event() {
        crate::gtk_test::run("the_row_follows_the_tray_and_opens_the_event", || {
            crate::tray::tell_next_row(&summary(Vec::new()));
            let row = NextEvent::new();
            assert!(!row.widget().is_visible(), "no event, no row");
            // An event at 23:00 today, half an hour long: the row says it until it is over.
            let mut late = event("Design review", 23);
            late.end = late.start.checked_add(jiff::Span::new().minutes(30)).unwrap();
            crate::tray::tell_next_row(&summary(vec![late.clone()]));
            let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
            if late.end.timestamp() > now.timestamp() {
                assert!(row.widget().is_visible(), "an event to come shows the row");
                let text = row.label.label();
                assert!(text.contains("Design review"), "{text}");
                assert!(row.when.label().starts_with(", "), "the time follows the title: {}", row.when.label());
                assert_eq!(row.widget().action_name().as_deref(), Some("app.notification-event"), "the click opens the event in Calendar");
                let target = row.widget().action_target_value().and_then(|target| target.get::<(String, String, String, i64, bool)>());
                assert_eq!(target.map(|(user, calendar, id, _, all_day)| (user, calendar, id, all_day)), Some(("u1".into(), "c1".into(), "e1".into(), false)));
            }
            crate::tray::tell_next_row(&summary(Vec::new()));
            assert!(!row.widget().is_visible(), "the event is over: the row goes");
        });
    }
}
