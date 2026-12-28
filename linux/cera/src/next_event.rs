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
        self.button.set_action_name(Some("app.notification-event"));
        self.button.set_action_target_value(Some(&target));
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
