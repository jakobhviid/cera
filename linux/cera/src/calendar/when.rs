//! An event's times as a person edits them (DESIGN.md, "The event's card" and "The event's pane"): [`WhenEditor`], the
//! When line's fields in the card and the pane, with dates from a calendar, times typed as people type them
//! (`cera_calendar::editing::parse_clock`), shown in a zone, each end keeping its own; the date buttons, which say the
//! year only where it is not this one; and [`ReminderRow`], a reminder's choice, kind and Remove, which Calendar
//! Settings uses.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::editing::{self, ALL_DAY_REMINDERS, TIMED_REMINDERS, parse_clock, reminder_words};
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::Reminder;
use gtk::glib;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::views::clock;

type Changed = Rc<RefCell<Option<Rc<dyn Fn(&Times)>>>>;

/// An event's times as a person edits them: All Day, the start's and end's date and time, shown in a zone.
#[derive(Clone)]
pub struct WhenEditor {
    pub all_day: gtk::Switch,
    pub start_date: gtk::MenuButton,
    pub start_time: gtk::Entry,
    pub end_date: gtk::MenuButton,
    pub end_time: gtk::Entry,
    /// The event's length beside its end ("2 h", as Proton's end list says it); empty for a whole day.
    pub length: gtk::Label,
    when: Rc<RefCell<Times>>,
    zone: Rc<RefCell<TimeZone>>,
    /// The zone the end is shown in: the start's (the pane's Time Zone changes the event's zones themselves).
    end_zone: Rc<RefCell<TimeZone>>,
    changed: Changed,
    quiet: Rc<Cell<bool>>,
    /// The popover's way: the end's date only where it differs from the start's (GNOME Calendar's), and an end time
    /// typed before the start, with no date shown, the next day's (an event over midnight).
    compact: Rc<Cell<bool>>,
}

/// A date's button: its day, and a calendar to choose another.
pub(super) fn date_button(on_day: impl Fn(Date) + 'static) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder().valign(gtk::Align::Center).build();
    give_calendar(&button, on_day);
    button
}

/// Gives `button` a calendar to choose a day with, `on_day` called with the day chosen.
fn give_calendar(button: &gtk::MenuButton, on_day: impl Fn(Date) + 'static) {
    let calendar = gtk::Calendar::new();
    let popover = gtk::Popover::builder().child(&calendar).build();
    button.set_popover(Some(&popover));
    let popped = popover.clone();
    calendar.connect_day_selected(move |calendar| {
        let date = calendar.date();
        let (year, month, day) = (date.year(), date.month(), date.day_of_month());
        if let Ok(date) = jiff::civil::Date::new(i16::try_from(year).unwrap_or(2000), i8::try_from(month).unwrap_or(1), i8::try_from(day).unwrap_or(1)) {
            popped.popdown();
            on_day(date);
        }
    });
}

/// Shows `date` on its button: the day short, its year only where it is not this one ("Wed 30 Dec", "Fri 1 Jan
/// 2027"; `cera_calendar::card::short_day`), and in full to a screen reader.
pub(super) fn show_date(button: &gtk::MenuButton, date: Date) {
    let today = jiff::Zoned::now().date();
    let (short, spoken) = cera_calendar::card::short_day(date, today, super::date_names());
    button.set_label(&short);
    button.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    // Selecting a day runs the button's own callback: only a day not already shown is selected, so showing what was
    // chosen does not choose it again.
    if let Some(calendar) = button.popover().and_then(|popover| popover.child()).and_downcast::<gtk::Calendar>()
        && let Ok(day) = glib::DateTime::from_local(i32::from(date.year()), i32::from(date.month()), i32::from(date.day()), 12, 0, 0.0)
    {
        let shown = calendar.date();
        if (shown.year(), shown.month(), shown.day_of_month()) != (day.year(), day.month(), day.day_of_month()) {
            calendar.select_day(&day);
        }
    }
}

fn time_entry(spoken: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder().width_chars(7).max_width_chars(8).valign(gtk::Align::Center).css_classes(["cera-time-entry"]).build();
    entry.update_property(&[gtk::accessible::Property::Label(spoken)]);
    entry
}

impl WhenEditor {
    /// An editor of `when`, shown in `zone`.
    pub fn new(when: &Times, zone: &TimeZone) -> Self {
        let editor = Self {
            all_day: gtk::Switch::builder().valign(gtk::Align::Center).build(),
            start_date: gtk::MenuButton::builder().valign(gtk::Align::Center).build(),
            start_time: time_entry("Start time"),
            end_date: gtk::MenuButton::builder().valign(gtk::Align::Center).build(),
            end_time: time_entry("End time"),
            length: gtk::Label::builder().css_classes(["dimmed", "caption"]).valign(gtk::Align::Center).width_chars(6).xalign(0.0).build(),
            when: Rc::new(RefCell::new(when.clone())),
            zone: Rc::new(RefCell::new(zone.clone())),
            end_zone: Rc::new(RefCell::new(zone.clone())),
            changed: Rc::default(),
            quiet: Rc::new(Cell::new(false)),
            compact: Rc::new(Cell::new(false)),
        };
        // The day chosen shows on the buttons themselves: each calendar's callback holds the editor with them.
        {
            let this = editor.clone();
            give_calendar(&editor.start_date, move |date| this.set_start_date(date));
            let this = editor.clone();
            give_calendar(&editor.end_date, move |date| this.set_end_date(date));
        }
        editor.all_day.update_property(&[gtk::accessible::Property::Label("All Day")]);
        {
            let this = editor.clone();
            editor.all_day.connect_active_notify(move |switch| this.set_all_day(switch.is_active()));
        }
        for (entry, start) in [(&editor.start_time, true), (&editor.end_time, false)] {
            let this = editor.clone();
            entry.connect_activate(move |entry| this.typed(entry, start));
            let focus = gtk::EventControllerFocus::new();
            let (this, typed) = (editor.clone(), entry.clone());
            focus.connect_leave(move |_| this.typed(&typed, start));
            entry.add_controller(focus);
        }
        editor.show();
        editor
    }

    /// Shows the end's date only where it differs from the start's, for a timed event: the popover's way. An all-day
    /// event keeps both, its days being all it has.
    pub fn compact(self) -> Self {
        self.compact.set(true);
        self.show();
        self
    }

    /// What is called with the times each time they change.
    pub fn on_changed(&self, changed: impl Fn(&Times) + 'static) {
        self.changed.replace(Some(Rc::new(changed)));
    }

    pub fn when(&self) -> Times {
        self.when.borrow().clone()
    }

    pub fn zone(&self) -> TimeZone {
        self.zone.borrow().clone()
    }

    pub fn end_zone(&self) -> TimeZone {
        self.end_zone.borrow().clone()
    }

    pub fn set(&self, when: Times) {
        let same = self.when() == when;
        self.when.replace(when);
        self.show();
        if !same {
            let changed = self.changed.borrow().clone();
            if let Some(changed) = changed {
                changed(&self.when());
            }
        }
    }

    fn show(&self) {
        self.quiet.set(true);
        let (zone, end_zone) = (self.zone(), self.end_zone());
        // Read first: setting the widgets calls back (a calendar's day chosen), which reads the times again.
        let when = self.when();
        match &when {
            Times::AllDay { first, last } => {
                self.all_day.set_active(true);
                show_date(&self.start_date, *first);
                show_date(&self.end_date, *last);
                self.end_date.set_visible(true);
                self.start_time.set_visible(false);
                self.end_time.set_visible(false);
                self.length.set_visible(false);
            }
            Times::Timed { start, end } => {
                self.all_day.set_active(false);
                let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(end_zone.clone()));
                show_date(&self.start_date, start.date());
                show_date(&self.end_date, end.date());
                self.end_date.set_visible(!self.compact.get() || end.date() != start.date());
                self.start_time.set_text(&clock(start.time()));
                self.end_time.set_text(&clock(end.time()));
                let minutes = (end.timestamp().as_second() - start.timestamp().as_second()) / 60;
                self.length.set_label(&editing::length_words(minutes));
                self.length.set_tooltip_text(Some(&format!("Length: {}", cera_calendar::card::length(minutes))));
                self.length.update_property(&[gtk::accessible::Property::Label(&format!("Length: {}", cera_calendar::card::length(minutes)))]);
                self.length.set_visible(true);
                self.start_time.set_visible(true);
                self.end_time.set_visible(true);
                self.start_time.remove_css_class("error");
                self.end_time.remove_css_class("error");
            }
        }
        self.quiet.set(false);
    }

    fn set_all_day(&self, on: bool) {
        if self.quiet.get() {
            return;
        }
        let (zone, end_zone) = (self.zone(), self.end_zone());
        let now = self.when();
        let changed = match (&now, on) {
            (Times::Timed { start, end }, true) => {
                let (first, last) = (start.with_time_zone(zone.clone()).date(), end.with_time_zone(end_zone.clone()).date());
                // An event to midnight ends the day before.
                let last = if end.with_time_zone(end_zone.clone()).time() == jiff::civil::Time::midnight() && last > first { last.yesterday().unwrap_or(last) } else { last };
                Some(Times::AllDay { first, last: last.max(first) })
            }
            (Times::AllDay { first, .. }, false) => {
                let start = cera_calendar::view::start_of(*first) + 9 * 60;
                editing::timed(start, start + editing::DEFAULT_LENGTH, &zone).ok()
            }
            _ => None,
        };
        if let Some(changed) = changed {
            self.set(changed);
        }
    }

    fn set_start_date(&self, date: Date) {
        if self.quiet.get() {
            return;
        }
        let zone = self.zone();
        let when = self.when();
        let moved = match &when {
            Times::AllDay { first, .. } => editing::by_days(&when, i64::from((date - *first).get_days()), &zone),
            Times::Timed { start, .. } => editing::by_days(&when, i64::from((date - start.with_time_zone(zone.clone()).date()).get_days()), &zone),
        };
        if let Ok(moved) = moved {
            self.set(moved);
        }
    }

    fn set_end_date(&self, date: Date) {
        if self.quiet.get() {
            return;
        }
        let zone = self.end_zone();
        let when = self.when();
        let changed = match &when {
            Times::AllDay { first, .. } => Ok(Times::AllDay { first: *first, last: date.max(*first) }),
            Times::Timed { end, .. } => {
                let time = end.with_time_zone(zone.clone()).time();
                editing::ending_at(&when, cera_calendar::view::minutes_of(date.to_datetime(time)), &zone)
            }
        };
        if let Ok(changed) = changed {
            self.set(changed);
        }
    }

    /// A time typed in the start's or end's field: the start moves the event, the end changes its length. One that
    /// cannot be read is marked and put back.
    fn typed(&self, entry: &gtk::Entry, start: bool) {
        if self.quiet.get() || !WidgetExt::is_visible(entry) {
            return;
        }
        // Each end is typed as the clock in its own zone shows it.
        let zone = if start { self.zone() } else { self.end_zone() };
        let when = self.when();
        let Times::Timed { start: from, end: to } = &when else { return };
        let Some(time) = parse_clock(&entry.text()) else {
            entry.add_css_class("error");
            let this = self.clone();
            glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || this.show());
            return;
        };
        let at = if start { from } else { to }.with_time_zone(zone.clone());
        let mut minutes = cera_calendar::view::minutes_of(at.date().to_datetime(time));
        // No end date shown: an end before the start is the next day's, past midnight.
        if !start && self.compact.get() && !WidgetExt::is_visible(&self.end_date) && minutes < cera_calendar::view::minutes_of(from.with_time_zone(zone.clone()).datetime()) {
            minutes += cera_calendar::layout::MINUTES_PER_DAY;
        }
        let changed = if start { editing::starting_at(&when, minutes, &zone) } else { editing::ending_at(&when, minutes, &zone) };
        match changed {
            Ok(changed) => self.set(changed),
            Err(_) => self.show(),
        }
    }
}

/// A row of a reminder in Calendar Settings: its choice and kind, and Remove.
pub(super) struct ReminderRow {
    pub(super) row: adw::ActionRow,
    choice: gtk::DropDown,
    kind: gtk::DropDown,
    choices: Vec<i64>,
}

impl ReminderRow {
    pub(super) fn new(reminder: Reminder, all_day: bool) -> Self {
        let mut choices: Vec<i64> = if all_day { ALL_DAY_REMINDERS.to_vec() } else { TIMED_REMINDERS.to_vec() };
        if !choices.contains(&reminder.minutes_before) {
            choices.push(reminder.minutes_before);
            choices.sort_unstable();
        }
        let words: Vec<String> = choices.iter().map(|minutes| reminder_words(*minutes, all_day, clock)).collect();
        let choice = gtk::DropDown::from_strings(&words.iter().map(String::as_str).collect::<Vec<_>>());
        choice.set_valign(gtk::Align::Center);
        choice.set_selected(choices.iter().position(|minutes| *minutes == reminder.minutes_before).unwrap_or(0) as u32);
        let kind = gtk::DropDown::from_strings(&cera_core::calendar_sheets::REMINDER_KINDS);
        kind.set_valign(gtk::Align::Center);
        kind.set_selected(u32::from(reminder.by_email));
        // Tab goes to its three fields, not to the row, which does nothing of itself.
        let row = adw::ActionRow::builder().title(cera_core::calendar_sheets::REMINDER).focusable(false).build();
        row.add_suffix(&choice);
        row.add_suffix(&kind);
        let remove = gtk::Button::builder().icon_name("user-trash-symbolic").valign(gtk::Align::Center).css_classes(["flat", crate::deleting::CLASS]).tooltip_text("Remove").build();
        remove.update_property(&[gtk::accessible::Property::Label(cera_core::calendar_sheets::REMOVE_REMINDER)]);
        {
            let row = row.clone();
            remove.connect_clicked(move |_| {
                row.set_widget_name("removed");
                row.set_visible(false);
            });
        }
        row.add_suffix(&remove);
        Self { row, choice, kind, choices }
    }

    pub(super) fn reminder(&self) -> Reminder {
        Reminder {
            minutes_before: self.choices.get(self.choice.selected() as usize).copied().unwrap_or(0),
            by_email: self.kind.selected() == 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A day chosen in a date button's calendar moves the event and shows on that button, the end moved with it.
    #[test]
    fn a_day_chosen_shows_on_its_button() {
        crate::gtk_test::run("a_day_chosen_shows_on_its_button", || {
            let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
            let at = |day, hour| jiff::civil::date(2027, 1, day).at(hour, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let editor = WhenEditor::new(&Times::Timed { start: at(27, 16), end: at(27, 17) }, &zone);
            let calendar = editor.start_date.popover().and_then(|popover| popover.child()).and_downcast::<gtk::Calendar>().expect("a calendar");
            calendar.select_day(&glib::DateTime::from_local(2027, 1, 29, 12, 0, 0.0).expect("a day"));
            let Times::Timed { start, end } = editor.when() else { panic!("timed") };
            assert_eq!((start.day(), end.day(), start.hour()), (29, 29, 16), "moved by its days, its hours kept");
            let (short, _) = cera_calendar::card::short_day(jiff::civil::date(2027, 1, 29), jiff::Zoned::now().date(), super::super::date_names());
            assert_eq!(editor.start_date.label().as_deref(), Some(short.as_str()), "the button says the day chosen");
            assert_eq!(editor.end_date.label().as_deref(), Some(short.as_str()));
        });
    }
}
