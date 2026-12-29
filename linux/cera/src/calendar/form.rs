//! The full form (DESIGN.md, "Making and changing events": Edit…, Ctrl+E), GNOME Calendar's `AdwDialog` editor:
//! title and place; All Day, Starts and Ends, the time zone where the event's differs from this computer's (or the
//! person asks); Repeat in Proton's choices, a rule of its own kept as Custom; the calendar, among the account's that
//! can be written; notifications, the calendar's own or the event's (each "10 minutes before", by notification or
//! email); the attendees as tokens completed from the account's contacts, each with their answer, added and
//! removed there; notes; Delete Event at its foot. Save (Ctrl+S, Ctrl+Return) makes
//! the change through the core, asking first as any change does; Escape or Cancel leaves the event as it was.
//!
//! The times are edited with [`WhenEditor`], which the popover uses too: dates from a calendar, times typed as people
//! type them (`cera_calendar::editing::parse_clock`), shown in a zone, each end keeping its own.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::editing::{self, ALL_DAY_REMINDERS, Repeat, TIMED_REMINDERS, parse_clock, reminder_words};
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::{CalendarInfo, EventFields, Invitee, Reminder};
use gtk::glib;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::views::{clock, title_of};
use super::{CalendarWindow, Item, answers, edit};
use crate::tasks;

type Changed = Rc<RefCell<Option<Rc<dyn Fn(&Times)>>>>;

/// An event's times as a person edits them: All Day, the start's and end's date and time, shown in a zone.
#[derive(Clone)]
pub struct WhenEditor {
    pub all_day: gtk::Switch,
    pub start_date: gtk::MenuButton,
    pub start_time: gtk::Entry,
    pub end_date: gtk::MenuButton,
    pub end_time: gtk::Entry,
    when: Rc<RefCell<Times>>,
    zone: Rc<RefCell<TimeZone>>,
    /// The zone the end is shown in: the start's, unless the event ends in another (a flight).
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

pub(super) fn show_date(button: &gtk::MenuButton, date: Date) {
    button.set_label(&date.strftime("%a %-d %b %Y").to_string());
    button.update_property(&[gtk::accessible::Property::Label(&date.strftime("%A %-d %B %Y").to_string())]);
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

    /// Shows the end in `zone` from the first, where the event ends in another zone than it starts in.
    fn showing_end_in(self, zone: &TimeZone) -> Self {
        self.end_zone.replace(zone.clone());
        self.show();
        self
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

    /// Shows the start in `zone`, the same on the clock there (Time Zone in the form: "10:00 in Tokyo"), and the end
    /// with it where it was in the start's zone; an end in a zone of its own keeps it.
    pub fn set_zone(&self, zone: &TimeZone) {
        let old = self.zone();
        let together = super::views::same_zone(&old, &self.end_zone());
        let again = |at: &jiff::Zoned, from: &TimeZone| at.with_time_zone(from.clone()).datetime().to_zoned(zone.clone());
        let moved = match &*self.when.borrow() {
            Times::Timed { start, end } => match (again(start, &old), if together { again(end, &old) } else { Ok(end.clone()) }) {
                (Ok(start), Ok(end)) => Some(Times::Timed { start, end }),
                _ => None,
            },
            Times::AllDay { .. } => None,
        };
        self.zone.replace(zone.clone());
        if together {
            self.end_zone.replace(zone.clone());
        }
        if let Some(moved) = moved {
            self.set(moved);
        } else {
            self.show();
        }
    }

    /// Shows the end in `zone`, the same on the clock there: an event that ends in another zone than it starts in
    /// (DESIGN.md, "a time zone per end").
    pub fn set_end_zone(&self, zone: &TimeZone) {
        let old = self.end_zone();
        let moved = match &*self.when.borrow() {
            Times::Timed { start, end } => {
                end.with_time_zone(old.clone()).datetime().to_zoned(zone.clone()).ok().map(|end| Times::Timed { start: start.clone(), end: if end.timestamp() < start.timestamp() { start.with_time_zone(zone.clone()) } else { end } })
            }
            Times::AllDay { .. } => None,
        };
        self.end_zone.replace(zone.clone());
        if let Some(moved) = moved {
            self.set(moved);
        } else {
            self.show();
        }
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
            }
            Times::Timed { start, end } => {
                self.all_day.set_active(false);
                let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(end_zone.clone()));
                show_date(&self.start_date, start.date());
                show_date(&self.end_date, end.date());
                self.end_date.set_visible(!self.compact.get() || end.date() != start.date());
                self.start_time.set_text(&clock(start.time()));
                self.end_time.set_text(&clock(end.time()));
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

/// The attendees the token field holds, each kept as the event had them (optional, their answer) when they were
/// invited before, else a new required one.
fn invitees_of(field: &crate::composer::recipients::Recipients, before: &[Invitee]) -> Vec<Invitee> {
    field
        .addresses()
        .into_iter()
        .map(|email| before.iter().find(|invitee| invitee.email.eq_ignore_ascii_case(&email)).cloned().unwrap_or_else(|| Invitee::new(email)))
        .collect()
}

/// A row of a reminder in the form: its choice and kind, and Remove.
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
        let kind = gtk::DropDown::from_strings(&["Notification", "Email"]);
        kind.set_valign(gtk::Align::Center);
        kind.set_selected(u32::from(reminder.by_email));
        let row = adw::ActionRow::builder().title("Reminder").build();
        row.add_suffix(&choice);
        row.add_suffix(&kind);
        let remove = gtk::Button::builder().icon_name("user-trash-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Remove").build();
        remove.update_property(&[gtk::accessible::Property::Label("Remove Reminder")]);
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

/// Opens the form for `item`'s event, read first; one that cannot be changed is said so instead.
pub fn show(window: &CalendarWindow, item: &Item) {
    show_at(window, item, false);
}

/// The form for `item`'s event opened at its attendees, in view and focused: the popover's Invite Attendees… and Edit
/// Attendees….
pub fn show_at_attendees(window: &CalendarWindow, item: &Item) {
    show_at(window, item, true);
}

fn show_at(window: &CalendarWindow, item: &Item, at_attendees: bool) {
    if let Err(why) = edit::editable(item) {
        window.toast(why);
        return;
    }
    let Some(open) = edit::account(window, &item.user_id) else { return };
    let target = edit::target(item);
    let (window, item) = (window.clone(), item.clone());
    tasks::run(
        async move {
            let fields = open.read_target(&target).await?;
            // The account's contacts, for completing attendees; a form without them still opens.
            let suggestions = open.recipient_suggestions().await.unwrap_or_default();
            Ok::<_, cera_core::mail::MailError>((fields, suggestions))
        },
        move |read| match read {
            Ok((fields, suggestions)) => build(&window, &item, fields, suggestions, false, at_attendees),
            Err(problem) => window.toast(&format!("The event could not be read: {problem}")),
        },
    );
}

/// Opens the form for an event not made yet, filled with what the one-line field read (Add Details…): saving makes it
/// in `calendar`, asking first where it invites people; Cancel makes nothing. `people` are the names of those
/// invited, by address, for their tokens.
pub fn show_new(window: &CalendarWindow, user_id: &str, calendar: &CalendarInfo, fields: EventFields, people: &[cera_calendar::quick::Contact]) {
    let Some(open) = edit::account(window, user_id) else { return };
    let zone = window.zone_of();
    let when: Times = fields.when.clone().into();
    let item = Item {
        user_id: user_id.to_owned(),
        calendar: calendar.clone(),
        whose: None,
        occurrence: cera_core::calendar::EventOccurrence {
            calendar_id: calendar.id.clone(),
            event_id: String::new(),
            summary: fields.title.clone(),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: cera_calendar::recurrence::Occurrence { moment: cera_calendar::recurrence::Moment::Day(jiff::civil::Date::constant(1970, 1, 1)), when: when.clone() },
            organizer: None,
            attendees: people
                .iter()
                .map(|person| cera_core::calendar::Attendee {
                    person: cera_core::invitations::Person { name: (!person.name.is_empty()).then(|| person.name.clone()), email: person.email.clone() },
                    answer: None,
                })
                .collect(),
            invited: None,
            link: None,
            conference: false,
            waiting: false,
            created: 0,
            refused: None,
            booked: None,
        },
        laid: cera_calendar::view::event_of(&when, &zone),
    };
    let window = window.clone();
    tasks::run(async move { open.recipient_suggestions().await.unwrap_or_default() }, move |suggestions| {
        build(&window, &item, fields, suggestions, true, false);
    });
}

/// The form; `at_attendees` opens it with the attendees' field in view and focused, else on the title.
fn build(window: &CalendarWindow, item: &Item, fields: EventFields, suggestions: Vec<cera_core::recipients::Suggestion>, making: bool, at_attendees: bool) {
    let original = if making { EventFields { attendees: Vec::new(), ..fields.clone() } } else { fields.clone() };
    // The attendees' names, from the event as the calendar shows it.
    let attendee_names: std::collections::HashMap<String, String> = item
        .occurrence
        .attendees
        .iter()
        .filter_map(|attendee| Some((attendee.person.email.to_lowercase(), attendee.person.name.clone()?)))
        .filter(|(email, name)| !name.eq_ignore_ascii_case(email))
        .collect();
    let times: Times = fields.when.clone().into();
    let person = window.zone_of();
    let (own, own_end) = match &times {
        Times::Timed { start, end } => (start.time_zone().clone(), end.time_zone().clone()),
        Times::AllDay { .. } => (person.clone(), person.clone()),
    };
    // A zone per end where the event ends in another than it starts in (DESIGN.md: "a time zone per end").
    let ends_apart = own_end.iana_name().is_some() && !super::views::same_zone(&own, &own_end);
    let differs = (own.iana_name().is_some() && !super::views::same_zone(&own, &person)) || ends_apart;
    let start_zone = if differs { own.clone() } else { person.clone() };
    let editor = WhenEditor::new(&times, &start_zone).showing_end_in(if ends_apart { &own_end } else { &start_zone });

    let page = adw::PreferencesPage::new();
    let words = adw::PreferencesGroup::new();
    let title = adw::EntryRow::builder().title("Title").text(&fields.title).build();
    let place = adw::EntryRow::builder().title("Place").text(&fields.location).build();
    words.add(&title);
    words.add(&place);
    page.add(&words);

    // Proton Meet: Add Proton Meet Link, or the link with Join Meeting and Remove Meet Link; made for the calendar
    // the event is in when it is made.
    let chosen_calendar = Rc::new(RefCell::new(item.calendar.id.clone()));
    let meet = edit::account(window, &item.user_id).map(|open| {
        let (chosen, typed) = (Rc::clone(&chosen_calendar), title.clone());
        super::meet::MeetGroup::new(window, open, fields.conference.clone(), move || chosen.borrow().clone(), move || typed.text().to_string())
    });
    if let Some(meet) = &meet {
        page.add(&meet.group);
    }

    let when = adw::PreferencesGroup::new();
    let all_day = adw::ActionRow::builder().title("All Day").activatable_widget(&editor.all_day).build();
    all_day.add_suffix(&editor.all_day);
    let starts = adw::ActionRow::builder().title("Starts").build();
    starts.add_suffix(&editor.start_date);
    starts.add_suffix(&editor.start_time);
    let ends = adw::ActionRow::builder().title("Ends").build();
    ends.add_suffix(&editor.end_date);
    ends.add_suffix(&editor.end_time);
    when.add(&all_day);
    when.add(&starts);
    when.add(&ends);
    // The time zone, where the event's differs from this computer's or the person asks for it; the end's own where
    // it ends in another (a flight), or the person asks.
    let names = cera_calendar::zones::offered();
    let zone_names = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let zone_row_for = |title: &str, zone: &TimeZone| {
        let row = adw::ComboRow::builder().title(title).model(&zone_names).enable_search(true).build();
        row.set_expression(Some(&gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<&gtk::Expression>, "string")));
        let current = zone.iana_name().map(|name| cera_calendar::zones::proton_zone(name).to_owned()).unwrap_or_default();
        if let Some(at) = names.iter().position(|name| *name == current) {
            row.set_selected(at as u32);
        }
        row
    };
    let zone_row = zone_row_for(if ends_apart { "Start Time Zone" } else { "Time Zone" }, &editor.zone());
    let end_zone_row = zone_row_for("End Time Zone", &editor.end_zone());
    let quiet_zones = Rc::new(Cell::new(false));
    {
        let (editor, names, end_row, quiet) = (editor.clone(), names.clone(), end_zone_row.clone(), Rc::clone(&quiet_zones));
        zone_row.connect_selected_notify(move |row| {
            if quiet.get() {
                return;
            }
            if let Some(zone) = names.get(row.selected() as usize).and_then(|name| TimeZone::get(name).ok()) {
                editor.set_zone(&zone);
                // An end shown with the start follows it.
                quiet.set(true);
                if let Some(at) = editor.end_zone().iana_name().and_then(|name| names.iter().position(|offered| offered == cera_calendar::zones::proton_zone(name))) {
                    end_row.set_selected(at as u32);
                }
                quiet.set(false);
            }
        });
    }
    {
        let (editor, names, quiet) = (editor.clone(), names.clone(), Rc::clone(&quiet_zones));
        end_zone_row.connect_selected_notify(move |row| {
            if quiet.get() {
                return;
            }
            if let Some(zone) = names.get(row.selected() as usize).and_then(|name| TimeZone::get(name).ok()) {
                editor.set_end_zone(&zone);
            }
        });
    }
    let timed = matches!(times, Times::Timed { .. });
    let ask_zone = adw::ButtonRow::builder().title("Set Time Zone…").build();
    let ask_end_zone = adw::ButtonRow::builder().title("Set End Time Zone…").build();
    zone_row.set_visible(differs);
    end_zone_row.set_visible(ends_apart);
    ask_zone.set_visible(!differs && timed);
    ask_end_zone.set_visible(differs && !ends_apart && timed);
    {
        let (zone_row, button, ask_end) = (zone_row.clone(), ask_zone.clone(), ask_end_zone.clone());
        ask_zone.connect_activated(move |_| {
            button.set_visible(false);
            zone_row.set_visible(true);
            ask_end.set_visible(true);
            zone_row.grab_focus();
        });
    }
    {
        let (zone_row, end_row, button) = (zone_row.clone(), end_zone_row.clone(), ask_end_zone.clone());
        ask_end_zone.connect_activated(move |_| {
            button.set_visible(false);
            zone_row.set_title("Start Time Zone");
            end_row.set_visible(true);
            end_row.grab_focus();
        });
    }
    // An all-day event has no zone: the rows go while All Day is on.
    {
        let (zone_row, end_row, ask, ask_end) = (zone_row.clone(), end_zone_row.clone(), ask_zone.clone(), ask_end_zone.clone());
        editor.all_day.connect_active_notify(move |switch| {
            let timed = !switch.is_active();
            let (zoned, end_zoned) = (zone_row.is_visible() || ask_end.is_visible(), end_row.is_visible());
            if !timed {
                for row in [zone_row.upcast_ref::<gtk::Widget>(), end_row.upcast_ref(), ask.upcast_ref(), ask_end.upcast_ref()] {
                    row.set_visible(false);
                }
            } else if !zoned && !end_zoned {
                ask.set_visible(true);
            }
        });
    }
    when.add(&zone_row);
    when.add(&end_zone_row);
    when.add(&ask_zone);
    when.add(&ask_end_zone);
    page.add(&when);

    // Repeat, Proton's choices and Custom… last, and the calendar.
    let more = adw::PreferencesGroup::new();
    let repeats: Vec<Repeat> = Repeat::CHOICES.to_vec();
    let now = Repeat::of(fields.repeat.as_deref());
    let mut repeat_words: Vec<&str> = repeats.iter().map(Repeat::title).collect();
    repeat_words.push("Custom…");
    let custom_at = repeats.len() as u32;
    let repeat = adw::ComboRow::builder().title("Repeat").model(&gtk::StringList::new(&repeat_words)).build();
    // A rule of its own is kept as it is until the person chooses another (DESIGN.md, Repeat's Custom…).
    let custom_rule: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(match &now {
        Repeat::Custom(rule) => Some(rule.clone()),
        _ => None,
    }));
    let start_day = |when: &Times| match when {
        Times::AllDay { first, .. } => *first,
        Times::Timed { start, .. } => start.date(),
    };
    let first_start = start_day(&times);
    let say_custom = {
        let (repeat, custom_rule, editor) = (repeat.clone(), Rc::clone(&custom_rule), editor.clone());
        Rc::new(move || {
            let rule = custom_rule.borrow().clone();
            let words = rule.map(|rule| match cera_calendar::custom::Custom::from_rule(&rule, start_day(&editor.when()), &editor.zone()) {
                Some(custom) => custom.words(start_day(&editor.when())),
                None => "A rule of its own, kept as it is".to_owned(),
            });
            repeat.set_subtitle(words.as_deref().unwrap_or(""));
        })
    };
    repeat.set_selected(if custom_rule.borrow().is_some() { custom_at } else { repeats.iter().position(|choice| *choice == now).unwrap_or(0) as u32 });
    say_custom();
    let edit_custom = gtk::Button::builder().icon_name("document-edit-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Edit Custom Repeat…").build();
    edit_custom.set_visible(custom_rule.borrow().is_some());
    repeat.add_suffix(&edit_custom);
    let last_choice = Rc::new(Cell::new(repeat.selected()));
    let quiet_repeat = Rc::new(Cell::new(false));
    let open_custom = {
        let (repeat, custom_rule, editor, say_custom, last_choice, quiet, edit_custom) =
            (repeat.clone(), Rc::clone(&custom_rule), editor.clone(), Rc::clone(&say_custom), Rc::clone(&last_choice), Rc::clone(&quiet_repeat), edit_custom.clone());
        Rc::new(move || {
            let start = start_day(&editor.when());
            let zone = editor.zone();
            let custom = custom_rule.borrow().as_deref().and_then(|rule| cera_calendar::custom::Custom::from_rule(rule, start, &zone)).unwrap_or_else(|| cera_calendar::custom::Custom::new(start));
            let all_day = matches!(editor.when(), Times::AllDay { .. });
            let (chosen, said, editing, last) = (Rc::clone(&custom_rule), Rc::clone(&say_custom), edit_custom.clone(), Rc::clone(&last_choice));
            let (back, back_quiet, back_last) = (repeat.clone(), Rc::clone(&quiet), Rc::clone(&last_choice));
            super::repeat::show(
                &repeat,
                start,
                custom,
                move |custom| {
                    chosen.replace(Some(custom.rule(start, all_day, &zone)));
                    editing.set_visible(true);
                    last.set(custom_at);
                    said();
                },
                move || {
                    // Cancelled: Repeat as it was.
                    back_quiet.set(true);
                    back.set_selected(back_last.get());
                    back_quiet.set(false);
                },
            );
        })
    };
    {
        let (open_custom, custom_rule, say_custom, last_choice, quiet, edit_custom) =
            (Rc::clone(&open_custom), Rc::clone(&custom_rule), Rc::clone(&say_custom), Rc::clone(&last_choice), Rc::clone(&quiet_repeat), edit_custom.clone());
        repeat.connect_selected_notify(move |row| {
            if quiet.get() {
                return;
            }
            if row.selected() == custom_at {
                open_custom();
            } else {
                custom_rule.replace(None);
                edit_custom.set_visible(false);
                last_choice.set(row.selected());
                say_custom();
            }
        });
    }
    {
        let open_custom = Rc::clone(&open_custom);
        edit_custom.connect_clicked(move |_| open_custom());
    }
    more.add(&repeat);
    let calendars: Vec<(String, String)> = window
        .accounts()
        .into_iter()
        .filter(|calendars| calendars.account.user_id == item.user_id)
        .flat_map(|calendars| calendars.calendars.into_iter().filter(|calendar| calendar.writable).map(|calendar| (calendar.id, calendar.name)))
        .collect();
    let calendar_words: Vec<&str> = calendars.iter().map(|(_, name)| name.as_str()).collect();
    let calendar = adw::ComboRow::builder().title("Calendar").model(&gtk::StringList::new(&calendar_words)).build();
    calendar.set_tooltip_text(Some("The account's calendars: Proton cannot move an event to another account"));
    calendar.set_selected(calendars.iter().position(|(id, _)| *id == item.calendar.id).unwrap_or(0) as u32);
    {
        let (chosen, calendars) = (Rc::clone(&chosen_calendar), calendars.clone());
        calendar.connect_selected_notify(move |row| {
            if let Some((id, _)) = calendars.get(row.selected() as usize) {
                chosen.replace(id.clone());
            }
        });
    }
    more.add(&calendar);
    page.add(&more);

    // Notifications.
    let notifications = adw::PreferencesGroup::builder().title("Notifications").build();
    let defaults = adw::SwitchRow::builder().title("The Calendar's Own").subtitle("The notifications the calendar gives its events").active(fields.reminders.is_none()).build();
    notifications.add(&defaults);
    let rows: Rc<RefCell<Vec<ReminderRow>>> = Rc::default();
    let all_day_now = matches!(times, Times::AllDay { .. });
    for reminder in fields.reminders.clone().unwrap_or_default() {
        let row = ReminderRow::new(reminder, all_day_now);
        notifications.add(&row.row);
        rows.borrow_mut().push(row);
    }
    let add = adw::ButtonRow::builder().title("Add Notification").start_icon_name("list-add-symbolic").build();
    notifications.add(&add);
    let refresh = {
        let (rows, add, defaults) = (Rc::clone(&rows), add.clone(), defaults.clone());
        Rc::new(move || {
            let own = !defaults.is_active();
            add.set_visible(own);
            for row in rows.borrow().iter().filter(|row| row.row.widget_name() != "removed") {
                row.row.set_visible(own);
            }
        })
    };
    refresh();
    {
        let refresh = Rc::clone(&refresh);
        defaults.connect_active_notify(move |_| refresh());
    }
    {
        let (rows, group, add_row, editor) = (Rc::clone(&rows), notifications.clone(), add.clone(), editor.clone());
        add.connect_activated(move |_| {
            let all_day = matches!(editor.when(), Times::AllDay { .. });
            let reminder = Reminder { minutes_before: if all_day { ALL_DAY_REMINDERS[1] } else { 10 }, by_email: false };
            let row = ReminderRow::new(reminder, all_day);
            group.remove(&add_row);
            group.add(&row.row);
            group.add(&add_row);
            rows.borrow_mut().push(row);
        });
    }
    page.add(&notifications);

    // The attendees as tokens, completed from the account's contacts as the composer's recipients are (DESIGN.md,
    // rule 6), each saying their answer; saving mails each what the change makes, asking first.
    let attendees_group = adw::PreferencesGroup::builder()
        .title("Attendees")
        .description("Each is sent the invitation, update or cancellation by mail when the event is saved")
        .build();
    // An event being made has no attendees yet: those read from the line are tokens to be invited when it is saved.
    let known: Vec<(cera_core::recipients::Address, String)> = fields
        .attendees
        .iter()
        .filter(|_| !making)
        .map(|invitee| {
            let name = attendee_names.get(&invitee.email.to_lowercase()).cloned().unwrap_or_default();
            let words = answers::answer_words(invitee.answer).to_owned();
            (cera_core::recipients::Address { name, email: invitee.email.clone() }, if invitee.optional { format!("{words}, optional") } else { words })
        })
        .collect();
    let attendees = crate::composer::recipients::Recipients::attendees("Attendees", &known);
    attendees.set_account(&item.user_id);
    // An attendee's token opens their person popover on a click, as the event's popover's names do.
    attendees.open_people_in(crate::person_popover::Host::calendar(window));
    attendees.set_suggestions(Rc::new(suggestions));
    if making {
        for invitee in &fields.attendees {
            let name = attendee_names.get(&invitee.email.to_lowercase()).cloned().unwrap_or_default();
            attendees.add_attendee(cera_core::recipients::Address { name, email: invitee.email.clone() });
        }
    }
    let attendees_box = gtk::Box::builder().margin_top(6).margin_bottom(6).margin_start(12).margin_end(12).build();
    attendees_box.append(attendees.widget());
    let attendees_frame = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    let attendees_row = gtk::ListBoxRow::builder().child(&attendees_box).activatable(false).build();
    attendees_frame.append(&attendees_row);
    attendees_group.add(&attendees_frame);
    if let Some(by) = super::popover::organised_by(window, item) {
        by.add_css_class("dimmed");
        by.add_css_class("caption");
        attendees_group.set_header_suffix(Some(&by));
    }
    super::with_mail::take_contacts(attendees_group.upcast_ref(), &attendees);
    if !making && super::with_mail::has_others(item) {
        let email = gtk::Button::builder().label("Email Attendees…").css_classes(["flat"]).halign(gtk::Align::Start).margin_top(6).build();
        let (window, item) = (window.clone(), item.clone());
        email.connect_clicked(move |_| {
            if let Some(open) = edit::account(&window, &item.user_id) {
                super::with_mail::email_attendees(open, &item);
            }
        });
        attendees_group.add(&email);
    }
    page.add(&attendees_group);

    let notes_group = adw::PreferencesGroup::builder().title("Notes").build();
    let notes = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).top_margin(8).bottom_margin(8).left_margin(8).right_margin(8).build();
    notes.buffer().set_text(&fields.description);
    notes.update_property(&[gtk::accessible::Property::Label("Notes")]);
    let frame = gtk::Frame::builder().child(&notes).height_request(96).css_classes(["view"]).build();
    notes_group.add(&frame);
    page.add(&notes_group);

    // Proton's Add Proton Meet Links Automatically: a link when the first attendee is added (for a new event, those
    // read from the line count as added), as the web calendar adds one.
    if let Some(meet) = &meet {
        let last = Rc::new(RefCell::new(original.attendees.clone()));
        let now_fields = {
            let (attendees, place, notes, original, meet) = (attendees.clone(), place.clone(), notes.clone(), original.clone(), Rc::clone(meet));
            move || {
                let buffer = notes.buffer();
                EventFields {
                    location: place.text().to_string(),
                    description: buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string(),
                    attendees: invitees_of(&attendees, &original.attendees),
                    conference: meet.conference(),
                    ..original.clone()
                }
            }
        };
        let check = {
            let (meet, last) = (Rc::clone(meet), Rc::clone(&last));
            Rc::new(move || {
                let now = now_fields();
                let before = last.replace(now.attendees.clone());
                meet.attendees_changed(before, now);
            })
        };
        {
            let check = Rc::clone(&check);
            attendees.connect_changed(move || check());
        }
        if making && !fields.attendees.is_empty() {
            check();
        }
    }

    let foot = adw::PreferencesGroup::new();
    let delete = adw::ButtonRow::builder().title("Delete Event").css_classes(["destructive-action"]).build();
    foot.add(&delete);
    if !making {
        page.add(&foot);
    }

    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let save = gtk::Button::builder().label("Save").css_classes(["suggested-action"]).tooltip_text("Save (Ctrl+S)").build();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let heading = if making {
        "New Event".to_owned()
    } else if fields.title.trim().is_empty() {
        title_of(item)
    } else {
        fields.title.trim().to_owned()
    };
    let dialog = adw::Dialog::builder().title(heading).content_width(520).content_height(720).child(&toolbar).build();
    window.set_editing(true);
    {
        let dialog = dialog.downgrade();
        window.editing_for(&item.user_id, move || {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        });
    }
    {
        let window = window.clone();
        dialog.connect_closed(move |_| window.set_editing(false));
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    {
        let (window, item, dialog) = (window.clone(), item.clone(), dialog.clone());
        delete.connect_activated(move |_| {
            dialog.close();
            edit::delete(&window, &item);
        });
    }
    let saving = {
        let (window, item, dialog, editor, rows, attendees) = (window.clone(), item.clone(), dialog.clone(), editor.clone(), Rc::clone(&rows), attendees.clone());
        let (title, place, repeat, calendar, defaults, notes) = (title.clone(), place.clone(), repeat.clone(), calendar.clone(), defaults.clone(), notes.clone());
        let attendee_names = attendee_names.clone();
        let meet = meet.clone();
        let custom_rule = Rc::clone(&custom_rule);
        Rc::new(move || {
            if meet.as_ref().is_some_and(|meet| meet.busy()) {
                window.toast("Wait for the Proton Meet link to be made");
                return;
            }
            attendees.finish();
            let buffer = notes.buffer();
            let reminders = (!defaults.is_active()).then(|| rows.borrow().iter().filter(|row| row.row.is_visible()).map(ReminderRow::reminder).collect::<Vec<_>>());
            let chosen = match (repeat.selected() == custom_at, custom_rule.borrow().clone()) {
                // A custom rule moves with a start moved since it was chosen (its weekday, its month's day, its end).
                (true, Some(rule)) => {
                    let (start, zone) = (start_day(&editor.when()), editor.zone());
                    let all_day = matches!(editor.when(), Times::AllDay { .. });
                    match cera_calendar::custom::Custom::from_rule(&rule, first_start, &zone) {
                        Some(custom) if start != first_start => Repeat::Custom(custom.moved(first_start, start).rule(start, all_day, &zone)),
                        _ => Repeat::Custom(rule),
                    }
                }
                _ => repeats.get(repeat.selected() as usize).cloned().unwrap_or(Repeat::Never),
            };
            let changed = EventFields {
                title: title.text().to_string(),
                location: place.text().to_string(),
                description: buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string(),
                when: editor.when().into(),
                repeat: chosen.rule(),
                reminders,
                attendees: invitees_of(&attendees, &original.attendees),
                conference: meet.as_ref().map_or_else(|| original.conference.clone(), |meet| meet.conference()),
            };
            // A link Proton's setting asks for, made only now the event is saved.
            let adds_meet = meet.as_ref().is_some_and(|meet| meet.adds_on_save());
            let to = calendars.get(calendar.selected() as usize).cloned().filter(|(to, _)| *to != item.calendar.id);
            dialog.close();
            if making {
                // Made in the calendar chosen, asking first where people are invited; cancelled, the form is shown again.
                let calendar_id = to.map_or_else(|| item.calendar.id.clone(), |(to, _)| to);
                let (again_window, again_item, again_fields) = (window.clone(), item.clone(), changed.clone());
                let people: Vec<cera_calendar::quick::Contact> = changed
                    .attendees
                    .iter()
                    .map(|invitee| cera_calendar::quick::Contact {
                        name: attendee_names.get(&invitee.email.to_lowercase()).cloned().unwrap_or_default(),
                        email: invitee.email.clone(),
                    })
                    .collect();
                let meet = if adds_meet { edit::Meet::Add } else { edit::Meet::No };
                edit::make_event(&window, item.user_id.clone(), calendar_id, changed, move || {
                    show_new(&again_window, &again_item.user_id, &again_item.calendar, again_fields, &people);
                }, meet);
                return;
            }
            if changed == original && !adds_meet {
                if let Some((to, name)) = to {
                    edit::move_to_calendar(&window, &item, &to, &name);
                }
                return;
            }
            let new_rule = changed.repeat != original.repeat;
            let said = format!("Saved “{}”", changed.title.trim());
            // The calendar after the rest, so the two do not cross on their way to Proton.
            let (this, moving) = (window.clone(), item.clone());
            edit::change_then_with_meet(&window, &item, said, new_rule, move |fields| *fields = changed, move |done| {
                if let Some((to, name)) = to {
                    let mut moved = moving.clone();
                    moved.occurrence.event_id.clone_from(&done.event_id);
                    edit::move_to_calendar(&this, &moved, &to, &name);
                }
            }, adds_meet);
        })
    };
    {
        let saving = Rc::clone(&saving);
        save.connect_clicked(move |_| saving());
    }
    let keys = gtk::ShortcutController::new();
    keys.set_scope(gtk::ShortcutScope::Managed);
    for trigger in ["<Control>s", "<Control>Return"] {
        let saving = Rc::clone(&saving);
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(trigger),
            Some(gtk::CallbackAction::new(move |_, _| {
                saving();
                glib::Propagation::Stop
            })),
        ));
    }
    dialog.add_controller(keys);
    dialog.set_default_widget(Some(&save));
    dialog.present(Some(window.window()));
    if at_attendees {
        focus_once_laid_out(attendees_group.upcast_ref(), attendees.clone());
    } else {
        title.grab_focus();
    }
}

/// Focuses the attendees' field once the form is laid out, and scrolls the form so their `group` is in view: before
/// its first frame the form has no size to scroll in.
fn focus_once_laid_out(group: &gtk::Widget, attendees: crate::composer::recipients::Recipients) {
    let frames = Cell::new(0);
    group.add_tick_callback(move |group, _| {
        frames.set(frames.get() + 1);
        let scrolled = group.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
        let laid_out = group.height() > 0 && scrolled.as_ref().is_some_and(|scrolled| scrolled.height() > 0);
        if !laid_out && frames.get() < 30 {
            return glib::ControlFlow::Continue;
        }
        attendees.grab_focus();
        if let Some(scrolled) = scrolled
            && let Some(child) = scrolled.child()
            && let Some(at) = group.compute_point(&child, &gtk::graphene::Point::new(0.0, 0.0))
        {
            // The group's heading a little below the top, its whole field shown where the page has the room.
            let adjustment = scrolled.vadjustment();
            let wanted = f64::from(at.y()) - 12.0;
            adjustment.set_value(wanted.clamp(adjustment.lower(), (adjustment.upper() - adjustment.page_size()).max(adjustment.lower())));
        }
        glib::ControlFlow::Break
    });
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
            assert_eq!(editor.start_date.label().as_deref(), Some("Fri 29 Jan 2027"), "the button says the day chosen");
            assert_eq!(editor.end_date.label().as_deref(), Some("Fri 29 Jan 2027"));
        });
    }

    /// A zone per end (DESIGN.md, "a time zone per end"): the start's zone moves the end with it while both are
    /// shown in one, the end's own zone changes the end alone, and each end is typed as its own zone's clock shows it.
    #[test]
    fn each_end_keeps_its_own_zone() {
        crate::gtk_test::run("each_end_keeps_its_own_zone", || {
            let copenhagen = TimeZone::get("Europe/Copenhagen").expect("a zone");
            let tokyo = TimeZone::get("Asia/Tokyo").expect("a zone");
            let new_york = TimeZone::get("America/New_York").expect("a zone");
            let at = |hour, zone: &TimeZone| jiff::civil::date(2027, 2, 1).at(hour, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
            let editor = WhenEditor::new(&Times::Timed { start: at(10, &copenhagen), end: at(11, &copenhagen) }, &copenhagen);

            // Both shown in Tokyo: the same on the clock there, both ends in Tokyo's zone.
            editor.set_zone(&tokyo);
            let Times::Timed { start, end } = editor.when() else { panic!("timed") };
            assert_eq!((start.time_zone(), end.time_zone()), (&tokyo, &tokyo));
            assert_eq!((start.hour(), end.hour()), (10, 11));

            // The end landing in New York at 18:00 there: the start stays in Tokyo.
            editor.set_end_zone(&new_york);
            editor.end_time.set_text("18:00");
            editor.typed(&editor.end_time.clone(), false);
            let Times::Timed { start, end } = editor.when() else { panic!("timed") };
            assert_eq!((start.time_zone(), start.hour()), (&tokyo, 10));
            assert_eq!((end.time_zone(), end.hour()), (&new_york, 18), "typed as New York's clock shows it");
            assert_eq!(editor.end_time.text(), "18:00");

            // A start moved to another zone now leaves the end's own as it is.
            editor.set_zone(&copenhagen);
            let Times::Timed { end: kept, .. } = editor.when() else { panic!("timed") };
            assert_eq!(kept, end, "the end in a zone of its own stays");
        });
    }
}
