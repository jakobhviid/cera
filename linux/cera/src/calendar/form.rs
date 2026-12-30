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
use cera_calendar::custom::{Custom, DOES_NOT_REPEAT, Preset};
use cera_calendar::editing::{self, ALL_DAY_REMINDERS, TIMED_REMINDERS, parse_clock, reminder_words};
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::{CalendarInfo, EventFields, Invitee, Reminder};
use gtk::glib;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::views::{clock, title_of};
use super::{CalendarWindow, Item, answers, edit};
use crate::tasks;

type Changed = Rc<RefCell<Option<Rc<dyn Fn(&Times)>>>>;

/// What Repeat says of one occurrence of a series changed on its own: it has no rule of its own, and "Does Not Repeat"
/// would say the series ended.
const PART_OF_A_SERIES: &str = "Part of a Repeating Event";

/// How the form is opened: for an event being made or one that is there, at the attendees or the title; `cancelled` is
/// called where a form for an event being made is left unsaved (Cancel, Escape), to put the person back where they
/// were with what they typed.
struct How {
    making: bool,
    at_attendees: bool,
    cancelled: Option<Rc<dyn Fn()>>,
}

/// What Repeat's rule is: none, one the form models (its choices and Custom…), or one beyond the form, kept as it is.
#[derive(Clone, Debug, PartialEq)]
enum Chosen {
    Never,
    Model(Custom),
    Raw(String),
}

/// An event's times as a person edits them: All Day, the start's and end's date and time, shown in a zone.
#[derive(Clone)]
pub struct WhenEditor {
    pub all_day: gtk::Switch,
    pub start_date: gtk::MenuButton,
    pub start_time: gtk::Entry,
    pub end_date: gtk::MenuButton,
    pub end_time: gtk::Entry,
    /// The event's length beside its end ("2 h", as Proton's end list says it); empty for a whole day. The form puts
    /// it in; the popover does not.
    pub length: gtk::Label,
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

/// A combo's list shown in whole words: the stock list cuts a name at twenty characters ("Every Month on the Las…"),
/// and the web calendar's names are longer. The chosen one keeps GTK's check, as the stock rows have it.
fn whole_words() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let line = gtk::Box::builder().spacing(12).build();
        line.append(&gtk::Label::builder().xalign(0.0).hexpand(true).build());
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        item.property_expression("selected").bind(&check, "visible", gtk::Widget::NONE);
        line.append(&check);
        item.set_child(Some(&line));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        if let (Some(words), Some(label)) = (item.item().and_downcast::<gtk::StringObject>(), item.child().and_then(|line| line.first_child()).and_downcast::<gtk::Label>()) {
            label.set_label(&words.string());
        }
    });
    factory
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

/// The attendees the token field holds, each kept as the event had them (their answer) when they were invited before,
/// else a new one, each as optional or required as the field says (Make Optional).
fn invitees_of(field: &crate::composer::recipients::Recipients, before: &[Invitee]) -> Vec<Invitee> {
    field
        .addresses()
        .into_iter()
        .map(|email| {
            let optional = field.is_optional(&email);
            let held = before.iter().find(|invitee| invitee.email.eq_ignore_ascii_case(&email)).cloned();
            Invitee { optional, ..held.unwrap_or_else(|| Invitee::new(email)) }
        })
        .collect()
}

/// A row of a reminder in the form: its choice and kind, and Remove.
pub(super) struct ReminderRow {
    pub(super) row: adw::ActionRow,
    choice: gtk::DropDown,
    kind: gtk::DropDown,
    remove: gtk::Button,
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
        // Tab goes to its three fields, not to the row, which does nothing of itself.
        let row = adw::ActionRow::builder().title("Reminder").focusable(false).build();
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
        Self { row, choice, kind, remove, choices }
    }

    /// Calls `changed` when the person changes the reminder's time or kind, or removes it.
    pub(super) fn on_change(&self, changed: impl Fn() + 'static) {
        let changed = Rc::new(changed);
        let again = Rc::clone(&changed);
        self.choice.connect_selected_notify(move |_| again());
        let again = Rc::clone(&changed);
        self.kind.connect_selected_notify(move |_| again());
        self.remove.connect_clicked(move |_| changed());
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
            // The calendar's own reminders, said in the form while the event has none of its own (kept for a few
            // minutes, as Calendar Settings keeps them).
            let calendar = if fields.reminders.is_none() { open.calendar_details(&target.calendar_id).await.ok() } else { None };
            Ok::<_, cera_core::mail::MailError>((fields, suggestions, calendar))
        },
        move |read| match read {
            Ok((fields, suggestions, calendar)) => build(&window, &item, fields, suggestions, calendar, How { making: false, at_attendees, cancelled: None }),
            Err(problem) => window.toast(&format!("The event could not be read: {problem}")),
        },
    );
}

/// The item an event not made yet is shown as: its times, its calendar and those invited.
fn new_item(user_id: &str, calendar: &CalendarInfo, fields: &EventFields, people: &[cera_calendar::quick::Contact], zone: &TimeZone) -> Item {
    let when: Times = fields.when.clone().into();
    Item {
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
        laid: cera_calendar::view::event_of(&when, zone),
    }
}


/// Opens the form for an event not made yet, filled with what the one-line field read (Add Details…): saving makes it
/// in `calendar`, asking first where it invites people; Cancel makes nothing. `people` are the names of those
/// invited, by address, for their tokens.
pub fn show_new(window: &CalendarWindow, user_id: &str, calendar: &CalendarInfo, fields: EventFields, people: &[cera_calendar::quick::Contact]) {
    show_new_or(window, user_id, calendar, fields, people, None);
}

/// [`show_new`], with `cancelled` called where the form is left without saving, so the placeholder or the line it came
/// from can be shown again with what was typed.
pub fn show_new_or(
    window: &CalendarWindow,
    user_id: &str,
    calendar: &CalendarInfo,
    fields: EventFields,
    people: &[cera_calendar::quick::Contact],
    cancelled: Option<Rc<dyn Fn()>>,
) {
    let Some(open) = edit::account(window, user_id) else { return };
    let item = new_item(user_id, calendar, &fields, people, &window.zone_of());
    let window = window.clone();
    let (calendar_id, calendars_own) = (calendar.id.clone(), fields.reminders.is_none());
    tasks::run(
        async move {
            let suggestions = open.recipient_suggestions().await.unwrap_or_default();
            let calendar = if calendars_own { open.calendar_details(&calendar_id).await.ok() } else { None };
            (suggestions, calendar)
        },
        move |(suggestions, calendar)| {
            build(&window, &item, fields, suggestions, calendar, How { making: true, at_attendees: false, cancelled });
        },
    );
}

/// The form; `at_attendees` opens it with the attendees' field in view and focused, else on the title.
fn build(
    window: &CalendarWindow,
    item: &Item,
    fields: EventFields,
    suggestions: Vec<cera_core::recipients::Suggestion>,
    defaults: Option<cera_core::calendar::CalendarDetails>,
    how: How,
) {
    let How { making, at_attendees, cancelled } = how;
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
    ends.add_suffix(&editor.length);
    // Tab goes to the fields one edits: the row and its switch are one stop, and the Starts and Ends rows, which do
    // nothing on their own, none (their buttons and entries are the stops).
    editor.all_day.set_focusable(false);
    starts.set_focusable(false);
    ends.set_focusable(false);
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

    // Repeat in the web calendar's named choices ("Every Week on Wednesday": the names follow the start as it moves),
    // Custom… last, and the calendar.
    let more = adw::PreferencesGroup::new();
    let start_day = |when: &Times| match when {
        Times::AllDay { first, .. } => *first,
        Times::Timed { start, .. } => start.date(),
    };
    let first_start = start_day(&times);
    // What the rule is: none, one the form models, or one beyond it, which is kept as it is (DESIGN.md, Custom…).
    let chosen_rule = Rc::new(RefCell::new(match fields.repeat.as_deref().map(str::trim).filter(|rule| !rule.is_empty()) {
        None => Chosen::Never,
        Some(rule) => match Custom::from_rule(rule, first_start, &editor.zone()) {
            Some(custom) => Chosen::Model(custom),
            None => Chosen::Raw(rule.to_owned()),
        },
    }));
    let first_rule = chosen_rule.borrow().clone();
    // One of a series' occurrences changed on its own has no rule of its own: it is not "Does Not Repeat", it is part of
    // a series, and its Repeat is the series', which this form does not change.
    let alone = !making && item.occurrence.changed_occurrence && matches!(&*chosen_rule.borrow(), Chosen::Never);
    let repeat = adw::ComboRow::builder().title("Repeat").build();
    repeat.set_list_factory(Some(&whole_words()));
    let edit_custom = gtk::Button::builder().icon_name("document-edit-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Edit Custom Repeat…").build();
    repeat.add_suffix(&edit_custom);
    let offered: Rc<RefCell<Vec<Preset>>> = Rc::default();
    let quiet_repeat = Rc::new(Cell::new(false));
    // The menu again for the start as it is, its choice the rule's.
    let show_repeat = {
        let (repeat, chosen, offered, quiet, editor, edit_custom) =
            (repeat.clone(), Rc::clone(&chosen_rule), Rc::clone(&offered), Rc::clone(&quiet_repeat), editor.clone(), edit_custom.clone());
        let alone = alone && matches!(&*chosen.borrow(), Chosen::Never);
        Rc::new(move || {
            let start = start_day(&editor.when());
            let presets = Preset::offered(start);
            let mut words = vec![if alone { PART_OF_A_SERIES } else { DOES_NOT_REPEAT }.to_owned()];
            words.extend(presets.iter().map(|preset| preset.title(start)));
            words.push("Custom…".to_owned());
            let custom_at = words.len() - 1;
            let at = match &*chosen.borrow() {
                Chosen::Never => 0,
                Chosen::Model(custom) => Preset::of(custom, start).and_then(|preset| presets.iter().position(|offered| *offered == preset)).map_or(custom_at, |at| at + 1),
                Chosen::Raw(_) => custom_at,
            };
            quiet.set(true);
            repeat.set_model(Some(&gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>())));
            repeat.set_selected(at as u32);
            let subtitle = match &*chosen.borrow() {
                Chosen::Model(custom) if at == custom_at => custom.words(start),
                Chosen::Raw(_) => "A rule of its own, kept as it is".to_owned(),
                _ => String::new(),
            };
            repeat.set_subtitle(&subtitle);
            edit_custom.set_visible(at == custom_at);
            offered.replace(presets);
            quiet.set(false);
        })
    };
    show_repeat();
    repeat.set_sensitive(!alone);
    let open_custom = {
        let (chosen, editor, show) = (Rc::clone(&chosen_rule), editor.clone(), Rc::clone(&show_repeat));
        let repeat = repeat.clone();
        Rc::new(move || {
            let start = start_day(&editor.when());
            let custom = match &*chosen.borrow() {
                Chosen::Model(custom) => custom.clone(),
                Chosen::Never | Chosen::Raw(_) => Custom::new(start),
            };
            let (chosen, said) = (Rc::clone(&chosen), Rc::clone(&show));
            let back = Rc::clone(&show);
            super::repeat::show(
                &repeat,
                start,
                custom,
                move |custom| {
                    chosen.replace(Chosen::Model(custom));
                    said();
                },
                // Cancelled: Repeat as it was.
                move || back(),
            );
        })
    };
    {
        let (chosen, offered, editor, open_custom, quiet, hidden) =
            (Rc::clone(&chosen_rule), Rc::clone(&offered), editor.clone(), Rc::clone(&open_custom), Rc::clone(&quiet_repeat), edit_custom.clone());
        repeat.connect_selected_notify(move |row| {
            if quiet.get() {
                return;
            }
            let start = start_day(&editor.when());
            let (at, presets) = (row.selected() as usize, offered.borrow().clone());
            if at == 0 {
                chosen.replace(Chosen::Never);
            } else if let Some(preset) = at.checked_sub(1).and_then(|at| presets.get(at)) {
                chosen.replace(Chosen::Model(preset.custom(start)));
            } else {
                open_custom();
                return;
            }
            // The menu keeps its choices; only what is said under it changes.
            row.set_subtitle("");
            hidden.set_visible(false);
        });
    }
    {
        let open_custom = Rc::clone(&open_custom);
        edit_custom.connect_clicked(move |_| open_custom());
    }
    // A start moved to another day renames the choices and moves the rule with it (`getFrequencyModelChange`).
    {
        let (chosen, show, last) = (Rc::clone(&chosen_rule), Rc::clone(&show_repeat), Rc::new(Cell::new(first_start)));
        editor.on_changed(move |when| {
            let (from, to) = (last.replace(start_day(when)), start_day(when));
            if from != to {
                let moved = match &*chosen.borrow() {
                    Chosen::Model(custom) => Some(custom.moved(from, to)),
                    _ => None,
                };
                if let Some(moved) = moved {
                    chosen.replace(Chosen::Model(moved));
                }
                show();
            }
        });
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

    // Notifications, said in words: the calendar's own while the event has none of its own, which changing any of them
    // makes the event's, and Use the Calendar's puts back.
    let notifications = adw::PreferencesGroup::builder().title("Notifications").build();
    let own = Rc::new(Cell::new(fields.reminders.is_some()));
    let rows: Rc<RefCell<Vec<ReminderRow>>> = Rc::default();
    let use_calendars = gtk::Button::builder().label("Use the Calendar's").css_classes(["flat"]).valign(gtk::Align::Center).build();
    notifications.set_header_suffix(Some(&use_calendars));
    let add = adw::ButtonRow::builder().title("Add Notification").start_icon_name("list-add-symbolic").build();
    notifications.add(&add);
    let filling = Rc::new(Cell::new(false));
    let says = {
        let (own, use_calendars, notifications) = (Rc::clone(&own), use_calendars.clone(), notifications.clone());
        Rc::new(move || {
            notifications.set_description(Some(if own.get() { "" } else { "From the calendar" }));
            use_calendars.set_visible(own.get());
        })
    };
    // A row added, changing any part of it making the notifications the event's own.
    let push_row = {
        let (rows, group, add_row, own, filling, says) = (Rc::clone(&rows), notifications.clone(), add.clone(), Rc::clone(&own), Rc::clone(&filling), Rc::clone(&says));
        Rc::new(move |reminder: Reminder, all_day: bool| {
            let row = ReminderRow::new(reminder, all_day);
            let (own, filling, says) = (Rc::clone(&own), Rc::clone(&filling), Rc::clone(&says));
            row.on_change(move || {
                if !filling.get() && !own.get() {
                    own.set(true);
                    says();
                }
            });
            group.remove(&add_row);
            group.add(&row.row);
            group.add(&add_row);
            rows.borrow_mut().push(row);
        })
    };
    // The calendar's, or the event's, put in the rows for a timed or an all-day event.
    let calendar_reminders = move |all_day: bool| -> Vec<Reminder> {
        defaults.as_ref().map(|details| if all_day { details.all_day_reminders.clone() } else { details.timed_reminders.clone() }).unwrap_or_default()
    };
    let fill = {
        let (rows, group, push_row, filling) = (Rc::clone(&rows), notifications.clone(), Rc::clone(&push_row), Rc::clone(&filling));
        Rc::new(move |reminders: Vec<Reminder>, all_day: bool| {
            filling.set(true);
            for row in rows.borrow_mut().drain(..) {
                group.remove(&row.row);
            }
            for reminder in reminders {
                push_row(reminder, all_day);
            }
            filling.set(false);
        })
    };
    let all_day_now = matches!(times, Times::AllDay { .. });
    let own_first = fields.reminders.clone();
    fill(own_first.clone().unwrap_or_else(|| calendar_reminders(all_day_now)), all_day_now);
    says();
    let calendar_reminders = Rc::new(calendar_reminders);
    {
        let (fill, own, says, editor, calendar_reminders) = (Rc::clone(&fill), Rc::clone(&own), Rc::clone(&says), editor.clone(), Rc::clone(&calendar_reminders));
        use_calendars.connect_clicked(move |_| {
            own.set(false);
            let all_day = matches!(editor.when(), Times::AllDay { .. });
            fill(calendar_reminders(all_day), all_day);
            says();
        });
    }
    // Another kind of day, another set of the calendar's own.
    {
        let (fill, own) = (Rc::clone(&fill), Rc::clone(&own));
        editor.all_day.connect_active_notify(move |switch| {
            if !own.get() {
                fill(calendar_reminders(switch.is_active()), switch.is_active());
            }
        });
    }
    {
        let (push_row, editor, own, says) = (Rc::clone(&push_row), editor.clone(), Rc::clone(&own), Rc::clone(&says));
        add.connect_activated(move |_| {
            let all_day = matches!(editor.when(), Times::AllDay { .. });
            // The first of the choices, as it was: ten minutes before, or the day before at nine for a whole day.
            push_row(Reminder { minutes_before: if all_day { ALL_DAY_REMINDERS[1] } else { 10 }, by_email: false }, all_day);
            if !own.get() {
                own.set(true);
                says();
            }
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
            (cera_core::recipients::Address { name, email: invitee.email.clone() }, words)
        })
        .collect();
    let attendees = crate::composer::recipients::Recipients::attendees("Attendees", &known);
    attendees.set_account(&item.user_id);
    if !making {
        attendees.set_optional(&fields.attendees.iter().filter(|invitee| invitee.optional).map(|invitee| invitee.email.clone()).collect::<Vec<_>>());
    }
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
    let attendees_row = gtk::ListBoxRow::builder().child(&attendees_box).activatable(false).focusable(false).build();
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
    // Its style class added to the row's own: a class list given to the builder replaces them, which drew the row as
    // a thin bar (seen on the GNOME VM, 2026-12-29).
    let delete = adw::ButtonRow::builder().title("Delete Event").build();
    delete.add_css_class("destructive-action");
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
    let saved = Rc::new(Cell::new(false));
    {
        let (window, saved, key) = (window.clone(), Rc::clone(&saved), item.key());
        dialog.connect_closed(move |_| {
            window.set_editing(false);
            if making {
                if !saved.get()
                    && let Some(cancelled) = &cancelled
                {
                    cancelled();
                }
            } else {
                // The focus back on the event in the grid, which the window drew again, not on the day header.
                edit::focus_back(&window, &key);
            }
        });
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
        let (window, item, dialog, editor, rows, attendees, saved) = (window.clone(), item.clone(), dialog.clone(), editor.clone(), Rc::clone(&rows), attendees.clone(), Rc::clone(&saved));
        let (title, place, calendar, own, notes) = (title.clone(), place.clone(), calendar.clone(), Rc::clone(&own), notes.clone());
        let (chosen_rule, first_rule) = (Rc::clone(&chosen_rule), first_rule.clone());
        let attendee_names = attendee_names.clone();
        let meet = meet.clone();
        Rc::new(move || {
            if meet.as_ref().is_some_and(|meet| meet.busy()) {
                window.toast("Wait for the Proton Meet link to be made");
                return;
            }
            attendees.finish();
            let buffer = notes.buffer();
            let reminders = own.get().then(|| rows.borrow().iter().filter(|row| row.row.is_visible()).map(ReminderRow::reminder).collect::<Vec<_>>());
            let rule = {
                let (start, zone) = (start_day(&editor.when()), editor.zone());
                let all_day = matches!(editor.when(), Times::AllDay { .. });
                let now = chosen_rule.borrow().clone();
                let unchanged = now == first_rule && start == first_start;
                match now {
                    Chosen::Never => None,
                    Chosen::Raw(rule) => Some(rule),
                    // As it was read, with the start where it was: the rule's own words, not a rewrite of them.
                    Chosen::Model(_) if unchanged => original.repeat.clone(),
                    Chosen::Model(custom) => Some(custom.rule(start, all_day, &zone)),
                }
            };
            let changed = EventFields {
                title: title.text().to_string(),
                location: place.text().to_string(),
                description: buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string(),
                when: editor.when().into(),
                repeat: rule,
                reminders,
                attendees: invitees_of(&attendees, &original.attendees),
                conference: meet.as_ref().map_or_else(|| original.conference.clone(), |meet| meet.conference()),
            };
            // A link Proton's setting asks for, made only now the event is saved.
            let adds_meet = meet.as_ref().is_some_and(|meet| meet.adds_on_save());
            let to = calendars.get(calendar.selected() as usize).cloned().filter(|(to, _)| *to != item.calendar.id);
            saved.set(true);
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

    /// Every widget of type `T` under `widget` that `wanted` says yes to.
    fn find_all<T: IsA<gtk::Widget>>(widget: &gtk::Widget, wanted: &dyn Fn(&T) -> bool, found: &mut Vec<T>) {
        if let Some(one) = widget.downcast_ref::<T>()
            && wanted(one)
        {
            found.push(one.clone());
        }
        let mut child = widget.first_child();
        while let Some(one) = child {
            find_all(&one, wanted, found);
            child = one.next_sibling();
        }
    }

    fn only<T: IsA<gtk::Widget>>(widget: &gtk::Widget, what: &str, wanted: &dyn Fn(&T) -> bool) -> T {
        let mut found = Vec::new();
        find_all(widget, wanted, &mut found);
        assert_eq!(found.len(), 1, "one {what}");
        found.remove(0)
    }

    fn settle() {
        let context = glib::MainContext::default();
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            context.iteration(false);
        }
    }

    /// The form for a Wednesday event of two hours, open over a window with no account: `reminders` as the event
    /// holds them (none: the calendar's own, `defaults`), `rule` its repeat; the dialog's content.
    fn open_form(app_id: &str, rule: Option<&str>, reminders: Option<Vec<Reminder>>, defaults: Option<cera_core::calendar::CalendarDetails>, attendees: Vec<Invitee>) -> (CalendarWindow, gtk::Widget) {
        open_form_of(app_id, rule, reminders, defaults, attendees, false)
    }

    /// [`open_form`] for one occurrence of a series changed on its own, where `changed_occurrence`.
    fn open_form_of(
        app_id: &str,
        rule: Option<&str>,
        reminders: Option<Vec<Reminder>>,
        defaults: Option<cera_core::calendar::CalendarDetails>,
        attendees: Vec<Invitee>,
        changed_occurrence: bool,
    ) -> (CalendarWindow, gtk::Widget) {
        let app = adw::Application::builder().application_id(app_id).build();
        let _ = app.register(gtk::gio::Cancellable::NONE);
        let window = CalendarWindow::new(&app);
        window.present();
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        let at = |hour| jiff::civil::date(2027, 2, 3).at(hour, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
        let fields = EventFields {
            title: "Lunch".to_owned(),
            location: String::new(),
            description: String::new(),
            when: Times::Timed { start: at(10), end: at(12) }.into(),
            repeat: rule.map(str::to_owned),
            reminders,
            attendees,
            conference: None,
        };
        let calendar = CalendarInfo {
            id: "c".into(),
            name: "Work".into(),
            color: "#273EB2".into(),
            kind: cera_core::calendar::CalendarKind::Mine,
            email: "me@proton.me".into(),
            owner: "me@proton.me".into(),
            shown_at_proton: true,
            member_id: "m".into(),
            description: String::new(),
            writable: true,
            disabled: false,
        };
        let mut item = new_item("u", &calendar, &fields, &[], &zone);
        item.occurrence.changed_occurrence = changed_occurrence;
        build(&window, &item, fields, Vec::new(), defaults, How { making: false, at_attendees: false, cancelled: None });
        settle();
        let content = window.window().visible_dialog().and_then(|dialog| dialog.child()).expect("the form is shown");
        (window, content)
    }

    fn repeat_row(form: &gtk::Widget) -> adw::ComboRow {
        only::<adw::ComboRow>(form, "Repeat row", &|row| row.title() == "Repeat")
    }

    fn choices(row: &adw::ComboRow) -> Vec<String> {
        let model = row.model().and_downcast::<gtk::StringList>().expect("strings");
        (0..model.n_items()).filter_map(|at| model.string(at)).map(|text| text.to_string()).collect()
    }

    /// Repeat says its choices as the web calendar does, for the event's start, shows the one the rule is, and
    /// renames them when the start moves (DESIGN.md, Repeat).
    #[test]
    fn repeat_names_its_choices_for_the_start_and_follows_it() {
        crate::gtk_test::run("repeat_names_its_choices_for_the_start_and_follows_it", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let (window, form) = open_form("dk.hviid.cera.test.form.repeat", Some("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"), Some(Vec::new()), None, Vec::new());
            let repeat = repeat_row(&form);
            // 3 February 2027, the first Wednesday.
            assert_eq!(
                choices(&repeat),
                [
                    "Does Not Repeat",
                    "Every Day",
                    "Every Weekday (Monday to Friday)",
                    "Every Week on Wednesday",
                    "Every Month on Day 3",
                    "Every Month on the First Wednesday",
                    "Every Year",
                    "Custom…"
                ]
            );
            assert_eq!(repeat.selected(), 2, "Monday to Friday is Every Weekday, not Custom");
            assert_eq!(repeat.subtitle().unwrap_or_default().as_str(), "");
            // Every Week on Wednesday, then the start moved to the Saturday: its name follows.
            repeat.set_selected(3);
            // The first of the two date buttons is the start's.
            let mut dates = Vec::new();
            find_all::<gtk::MenuButton>(&form, &|button| button.label().as_deref() == Some("Wed 3 Feb 2027"), &mut dates);
            let starts = dates.remove(0);
            let calendar = starts.popover().and_then(|popover| popover.child()).and_downcast::<gtk::Calendar>().expect("a calendar");
            calendar.select_day(&glib::DateTime::from_local(2027, 2, 6, 12, 0, 0.0).expect("a day"));
            settle();
            let repeat = repeat_row(&form);
            assert!(choices(&repeat).contains(&"Every Week on Saturday".to_owned()), "{:?}", choices(&repeat));
            assert!(!choices(&repeat).iter().any(|choice| choice.contains("Weekday")), "a Saturday has no weekday rule");
            assert_eq!(repeat.selected_item().and_downcast::<gtk::StringObject>().map(|text| text.string().to_string()).as_deref(), Some("Every Week on Saturday"));
            window.window().destroy();
        });
    }

    /// One occurrence of a series changed on its own is part of the series, not "Does Not Repeat" (A's defect 6): its
    /// Repeat says so and is not changed here.
    #[test]
    fn an_occurrence_changed_on_its_own_says_it_is_part_of_a_series() {
        crate::gtk_test::run("an_occurrence_changed_on_its_own_says_it_is_part_of_a_series", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let (window, form) = open_form_of("dk.hviid.cera.test.form.occurrence", None, Some(Vec::new()), None, Vec::new(), true);
            let repeat = repeat_row(&form);
            assert_eq!(choices(&repeat)[0], "Part of a Repeating Event");
            assert_eq!(repeat.selected(), 0);
            assert!(!repeat.is_sensitive(), "the series' rule is not this form's to change");
            window.window().close();
            let (window, form) = open_form_of("dk.hviid.cera.test.form.oneoff", None, Some(Vec::new()), None, Vec::new(), false);
            assert_eq!(choices(&repeat_row(&form))[0], "Does Not Repeat", "a one-off does not repeat");
            assert!(repeat_row(&form).is_sensitive());
            window.window().close();
        });
    }

    /// A rule the form does not model is kept and said so; Custom… shows words under Repeat.
    #[test]
    fn a_rule_beyond_the_form_is_kept_as_custom() {
        crate::gtk_test::run("a_rule_beyond_the_form_is_kept_as_custom", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let (window, form) = open_form("dk.hviid.cera.test.form.rule", Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=WE,FR"), Some(Vec::new()), None, Vec::new());
            let repeat = repeat_row(&form);
            let at = choices(&repeat).len() - 1;
            assert_eq!(repeat.selected() as usize, at, "Custom…");
            assert_eq!(repeat.subtitle().unwrap_or_default().as_str(), "Every 2 weeks on Wednesday and Friday");
            window.window().destroy();
        });
    }

    fn notification_rows(form: &gtk::Widget) -> Vec<adw::ActionRow> {
        let mut found = Vec::new();
        find_all::<adw::ActionRow>(form, &|row| row.title() == "Reminder", &mut found);
        found
    }

    fn calendars_own() -> cera_core::calendar::CalendarDetails {
        cera_core::calendar::CalendarDetails {
            event_minutes: 60,
            timed_reminders: vec![Reminder { minutes_before: 15, by_email: false }, Reminder { minutes_before: 1_440, by_email: true }],
            all_day_reminders: vec![Reminder { minutes_before: 900, by_email: false }],
        }
    }

    /// The reminders are said in words always: the calendar's own, labelled so, until one is changed, which makes
    /// them the event's and offers Use the Calendar's, which puts the calendar's back.
    #[test]
    fn reminders_are_in_words_and_the_calendars_come_back_with_one_button() {
        crate::gtk_test::run("reminders_are_in_words_and_the_calendars_come_back_with_one_button", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let (window, form) = open_form("dk.hviid.cera.test.form.reminders", None, None, Some(calendars_own()), Vec::new());
            let group = only::<adw::PreferencesGroup>(&form, "Notifications group", &|group| group.title() == "Notifications");
            let use_calendars = only::<gtk::Button>(&form, "Use the Calendar's", &|button| button.label().as_deref() == Some("Use the Calendar's"));
            assert_eq!(group.description().as_deref(), Some("From the calendar"));
            assert!(!use_calendars.is_visible(), "the calendar's own need no button to come back");
            let rows = notification_rows(&form);
            assert_eq!(rows.len(), 2, "the calendar's two, shown");
            let words = |row: &adw::ActionRow| {
                let mut found = Vec::new();
                find_all::<gtk::DropDown>(row.upcast_ref(), &|_| true, &mut found);
                found.iter().filter_map(|drop| drop.selected_item().and_downcast::<gtk::StringObject>().map(|text| text.string().to_string())).collect::<Vec<_>>()
            };
            assert_eq!(words(&rows[0]), ["15 minutes before", "Notification"]);
            assert_eq!(words(&rows[1]), ["1 day before", "Email"]);

            // Changing one makes them the event's own.
            let mut first = Vec::new();
            find_all::<gtk::DropDown>(rows[0].upcast_ref(), &|_| true, &mut first);
            first[0].set_selected(first[0].selected() + 1);
            assert!(use_calendars.is_visible(), "Use the Calendar's, now");
            assert_ne!(group.description().as_deref(), Some("From the calendar"));

            // Use the Calendar's: the calendar's back, labelled so.
            use_calendars.emit_clicked();
            assert!(!use_calendars.is_visible());
            assert_eq!(group.description().as_deref(), Some("From the calendar"));
            assert_eq!(words(&notification_rows(&form)[0]), ["15 minutes before", "Notification"]);
            window.window().destroy();
        });
    }

    /// An event with reminders of its own shows them as its own, with Use the Calendar's.
    #[test]
    fn an_events_own_reminders_offer_the_calendars() {
        crate::gtk_test::run("an_events_own_reminders_offer_the_calendars", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let own = Some(vec![Reminder { minutes_before: 10, by_email: false }]);
            let (window, form) = open_form("dk.hviid.cera.test.form.own", None, own, Some(calendars_own()), Vec::new());
            let use_calendars = only::<gtk::Button>(&form, "Use the Calendar's", &|button| button.label().as_deref() == Some("Use the Calendar's"));
            assert!(use_calendars.is_visible());
            assert_eq!(notification_rows(&form).len(), 1, "its own one");
            window.window().destroy();
        });
    }

    /// The end shows the event's length, and Delete Event is a row of its own height with the destructive style.
    #[test]
    fn the_length_is_shown_and_delete_is_a_proper_destructive_row() {
        crate::gtk_test::run("the_length_is_shown_and_delete_is_a_proper_destructive_row", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let (window, form) = open_form("dk.hviid.cera.test.form.length", None, Some(Vec::new()), None, Vec::new());
            let length = only::<gtk::Label>(&form, "length", &|label| label.has_css_class("caption") && label.label().as_str() == "2 h");
            assert!(length.is_visible());
            assert_eq!(length.tooltip_text().as_deref(), Some("Length: 2 hours"));
            let delete = only::<adw::ButtonRow>(&form, "Delete Event", &|row| row.title() == "Delete Event");
            assert!(delete.has_css_class("destructive-action"));
            let add = only::<adw::ButtonRow>(&form, "Add Notification", &|row| row.title() == "Add Notification");
            assert!(delete.height() > 0 && delete.height() == add.height(), "a row's height like any button row's, not a thin bar: {} against {}", delete.height(), add.height());
            window.window().destroy();
        });
    }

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
    /// Tab goes to the fields one edits (the review's 20 Tabs from the title to Attendees): never to a switch inside a
    /// row that is itself a stop, nor to a row that does nothing on its own.
    #[test]
    fn tab_stops_are_the_fields_one_edits() {
        crate::gtk_test::run("form_tab_stops", || {
            crate::gtk_test::Animations::set(false);
            let (window, content) = open_form("dev.hviid.CeraFormTabs", None, Some(vec![Reminder { minutes_before: 15, by_email: false }, Reminder { minutes_before: 15, by_email: true }]), None, Vec::new());
            let dialog = window.window().visible_dialog().expect("dialog");
            let mut stops: Vec<String> = Vec::new();
            for _ in 0..30 {
                let moved = content.child_focus(gtk::DirectionType::TabForward);
                settle();
                if !moved {
                    continue;
                }
                let Some(focus) = adw::prelude::AdwDialogExt::focus(&dialog) else { continue };
                let name = {
                    let mut at = Some(focus.clone());
                    let mut name = focus.type_().name().to_owned();
                    while let Some(widget) = at {
                        if let Some(row) = widget.downcast_ref::<adw::PreferencesRow>() {
                            name = format!("{} {}", name, row.title());
                            break;
                        }
                        at = widget.parent();
                    }
                    name
                };
                let attendees = focus.type_() == gtk::Text::static_type() && focus.ancestor(adw::WrapBox::static_type()).is_some();
                stops.push(name);
                if attendees {
                    break;
                }
            }
            assert!(stops.iter().all(|stop| !stop.starts_with("GtkSwitch")), "a switch is a stop: {stops:?}");
            assert!(stops.iter().all(|stop| !stop.starts_with("AdwActionRow Starts") && !stop.starts_with("AdwActionRow Ends")), "a row is a stop: {stops:?}");
            assert!(stops.iter().all(|stop| !stop.starts_with("GtkListBoxRow") && !stop.starts_with("AdwActionRow Reminder")), "a bare row is a stop: {stops:?}");
            assert!(stops.last().is_some_and(|stop| stop.starts_with("GtkText")) && stops.len() <= 19, "Attendees after {} stops: {stops:?}", stops.len());
        });
    }

}
