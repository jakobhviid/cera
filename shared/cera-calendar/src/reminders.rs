//! Reminders in the Calendar window (DESIGN.md, "Reminders"; D-0082): this computer's reminders shown as Apple's
//! Calendar shows Apple's, Apple's Reminders on the Mac (EventKit) and Evolution Data Server's task lists on GNOME. No
//! toolkit and no store: whoever read them hands them here, and the rules are here, once for both platforms.
//!
//! - **Which show:** only a reminder with a date, done or not, on the days it is due. One with no date, and subtasks,
//!   tags, smart lists and location reminders, are Reminders' own work and never shown.
//! - **Where:** at its time as a rounded pill with a ring, laid out among the events as one [`PILL_MINUTES`] long, so
//!   overlapping ones stand side by side with events; one with a date and no time in the all-day row.
//! - **How it looks:** in its list's colour; a done one dimmed with its ring filled; one not done whose time has passed
//!   overdue (its time in red, as Reminders shows it); a repeating one with the repeat glyph; its priority as
//!   Reminders marks it before its title ("!", "!!", "!!!"), and a flag where flagged.
//! - **The ring** completes it at once, with Undo, or takes the completion back on a done one. A repeating reminder
//!   completed moves on to its next date and stays to do, as Reminders moves it ([`next_due`]).
//! - **A drag** moves it: by whole quarters of an hour in the hours, to a day in the all-day row or Month (a day's
//!   reminder, no time), or from the all-day row into the hours (a time).

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{ToSpan, Zoned};

use crate::recurrence::When;

/// How long a timed reminder is laid out among the events, in minutes: a half hour, the pill's height at the grid's
/// usual zoom, so a pill never hides the event under it and two at the same time stand side by side.
pub const PILL_MINUTES: i64 = 30;

/// The time a day's reminder takes when At a Time is turned on in its popover: nine in the morning, as Reminders gives.
pub const AT_A_TIME: jiff::civil::Time = jiff::civil::Time::constant(9, 0, 0, 0);

/// A reminder with no title, as Reminders calls a new one.
pub const UNTITLED: &str = "New Reminder";

/// The sidebar's row that turns reminders on and off (Apple's Calendar's name for it).
pub const ROW: &str = "Scheduled Reminders";

/// When a reminder is due: at a time, or on a day with no time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Due {
    Timed(Zoned),
    Day(Date),
}

impl Due {
    /// The day it is due on, in `zone`.
    #[must_use]
    pub fn date(&self, zone: &TimeZone) -> Date {
        match self {
            Due::Timed(at) => at.with_time_zone(zone.clone()).date(),
            Due::Day(date) => *date,
        }
    }

    /// When it is laid out: a timed one [`PILL_MINUTES`] from its time, a day's one as an all-day event of that day.
    #[must_use]
    pub fn when(&self) -> When {
        match self {
            Due::Timed(at) => When::Timed { start: at.clone(), end: at.checked_add(PILL_MINUTES.minutes()).unwrap_or_else(|_| at.clone()) },
            Due::Day(date) => When::AllDay { first: *date, last: *date },
        }
    }
}

/// How important a reminder is, as Reminders and iCalendar's `PRIORITY` keep it (RFC 5545, 3.8.1.9: 1 to 4 high, 5
/// medium, 6 to 9 low, 0 none; EventKit's `EKReminderPriority` uses the same numbers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
}

impl Priority {
    /// From iCalendar's and EventKit's number.
    #[must_use]
    pub fn of(number: u32) -> Self {
        match number {
            1..=4 => Priority::High,
            5 => Priority::Medium,
            6..=9 => Priority::Low,
            _ => Priority::None,
        }
    }

    /// The number written for it: 1 high, 5 medium, 9 low, 0 none, as Reminders writes them.
    #[must_use]
    pub fn number(self) -> u32 {
        match self {
            Priority::None => 0,
            Priority::Low => 9,
            Priority::Medium => 5,
            Priority::High => 1,
        }
    }

    /// The marks Reminders puts before the title: "!", "!!", "!!!"; none without a priority.
    #[must_use]
    pub fn marks(self) -> &'static str {
        match self {
            Priority::None => "",
            Priority::Low => "!",
            Priority::Medium => "!!",
            Priority::High => "!!!",
        }
    }

    /// The popover's choice's key.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Priority::None => "none",
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
        }
    }

    /// From the popover's choice's key.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        PRIORITIES.iter().find(|(each, _)| each.key() == key).map(|(each, _)| *each)
    }
}

/// The popover's Priority choices, in Reminders' order and words.
pub const PRIORITIES: [(Priority, &str); 4] = [(Priority::None, "None"), (Priority::Low, "Low"), (Priority::Medium, "Medium"), (Priority::High, "High")];

/// How a reminder repeats: the plain rules Reminders offers first, or a rule of the store's own that Cera shows and
/// keeps as it is ([`Repeat::Custom`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Never,
    Daily,
    Weekly,
    Monthly,
    Yearly,
    /// Any other rule (every two weeks, weekdays only, an end): shown as "Custom", kept as the store has it.
    Custom,
}

impl Repeat {
    /// The popover's choice's key.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Repeat::Never => "never",
            Repeat::Daily => "daily",
            Repeat::Weekly => "weekly",
            Repeat::Monthly => "monthly",
            Repeat::Yearly => "yearly",
            Repeat::Custom => "custom",
        }
    }

    /// From the popover's choice's key ("custom" is not a choice: it is what the store has).
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        REPEATS.iter().find(|(each, _)| each.key() == key).map(|(each, _)| *each)
    }

    /// Its words.
    #[must_use]
    pub fn words(self) -> &'static str {
        REPEATS.iter().find(|(each, _)| *each == self).map_or("Custom", |(_, words)| words)
    }
}

/// The popover's Repeat choices, in Reminders' order and words. A reminder with a rule of its own shows "Custom"
/// above them, chosen, and keeps its rule until another is chosen.
pub const REPEATS: [(Repeat, &str); 5] =
    [(Repeat::Never, "Never"), (Repeat::Daily, "Every Day"), (Repeat::Weekly, "Every Week"), (Repeat::Monthly, "Every Month"), (Repeat::Yearly, "Every Year")];

/// A reminder as the platform's store reads it. `id` is the store's and opaque here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reminder {
    pub id: String,
    /// The list it is in, by the store's ID.
    pub list: String,
    pub title: String,
    /// None: it has no date, and is never shown.
    pub due: Option<Due>,
    pub done: bool,
    pub priority: Priority,
    pub flagged: bool,
    pub notes: String,
    pub url: String,
    pub repeat: Repeat,
}

/// A list of reminders: its name and colour (`#rrggbb`), and whether new reminders and changes may go into it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub id: String,
    pub name: String,
    pub colour: String,
    pub writable: bool,
}

/// Its title as the pill and the words name it: [`UNTITLED`] where it has none.
#[must_use]
pub fn title_words(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() { UNTITLED.to_owned() } else { title.to_owned() }
}

/// The pill's title: the priority's marks before the title, as Reminders writes them ("!! Call Anna").
#[must_use]
pub fn pill_title(reminder: &Reminder) -> String {
    let title = title_words(&reminder.title);
    match reminder.priority.marks() {
        "" => title,
        marks => format!("{marks} {title}"),
    }
}

/// Whether the reminder shows among the days `first..=last` (in `zone`): it has a date, and that day is one of them.
#[must_use]
pub fn shows(reminder: &Reminder, first: Date, last: Date, zone: &TimeZone) -> bool {
    reminder.due.as_ref().is_some_and(|due| {
        let day = due.date(zone);
        first <= day && day <= last
    })
}

/// The reminders that show among the days `first..=last`, in the order a day lists them: by their time, a day's
/// reminders before the timed ones, then by title; the rest left out.
#[must_use]
pub fn shown<'a>(reminders: &'a [Reminder], first: Date, last: Date, zone: &TimeZone) -> Vec<&'a Reminder> {
    let mut shown: Vec<&Reminder> = reminders.iter().filter(|reminder| shows(reminder, first, last, zone)).collect();
    shown.sort_by_key(|reminder| {
        let due = reminder.due.as_ref();
        let (day, minute) = match due {
            Some(Due::Timed(at)) => {
                let here = at.with_time_zone(zone.clone());
                (here.date(), i32::from(here.hour()) * 60 + i32::from(here.minute()))
            }
            Some(Due::Day(date)) => (*date, -1),
            None => (Date::MIN, -1),
        };
        (day, minute, title_words(&reminder.title).to_lowercase())
    });
    shown
}

/// Whether it is overdue at `now`: not done, and its time passed (a day's reminder once its day has).
#[must_use]
pub fn overdue(reminder: &Reminder, now: &Zoned) -> bool {
    if reminder.done {
        return false;
    }
    match &reminder.due {
        Some(Due::Timed(at)) => at.timestamp() < now.timestamp(),
        Some(Due::Day(date)) => *date < now.date(),
        None => false,
    }
}

/// Its time as the pill shows it ("14:00"); none for a day's reminder.
#[must_use]
pub fn time_words(due: &Due, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> Option<String> {
    match due {
        Due::Timed(at) => Some(clock(at.with_time_zone(zone.clone()).time())),
        Due::Day(_) => None,
    }
}

/// The states its pill is drawn with: `done`, `overdue`, `repeats`, `flagged`, and `read-only` where its list takes no
/// changes.
#[must_use]
pub fn states(reminder: &Reminder, writable: bool, now: &Zoned) -> Vec<String> {
    let mut states = Vec::new();
    if reminder.done {
        states.push("done".to_owned());
    }
    if overdue(reminder, now) {
        states.push("overdue".to_owned());
    }
    if reminder.repeat != Repeat::Never {
        states.push("repeats".to_owned());
    }
    if reminder.flagged {
        states.push("flagged".to_owned());
    }
    if !writable {
        states.push("read-only".to_owned());
    }
    states
}

/// What a screen reader says for a reminder, and its tooltip: "Reminder, Call Anna, Saturday 2 January, 14:00,
/// Groceries, overdue, high priority, flagged, repeats".
#[must_use]
pub fn spoken(reminder: &Reminder, list: &str, now: &Zoned, clock: &dyn Fn(Time) -> String) -> String {
    let zone = now.time_zone();
    let mut parts = vec!["Reminder".to_owned(), title_words(&reminder.title)];
    if let Some(due) = &reminder.due {
        parts.push(due_words(due, zone, clock));
    }
    if !list.is_empty() {
        parts.push(list.to_owned());
    }
    if reminder.done {
        parts.push("completed".to_owned());
    } else if overdue(reminder, now) {
        parts.push("overdue".to_owned());
    }
    match reminder.priority {
        Priority::None => {}
        Priority::Low => parts.push("low priority".to_owned()),
        Priority::Medium => parts.push("medium priority".to_owned()),
        Priority::High => parts.push("high priority".to_owned()),
    }
    if reminder.flagged {
        parts.push("flagged".to_owned());
    }
    if reminder.repeat != Repeat::Never {
        parts.push("repeats".to_owned());
    }
    parts.join(", ")
}

/// When it is due, as the words say it: "Saturday 2 January, 14:00", or "Saturday 2 January" for a day's.
#[must_use]
pub fn due_words(due: &Due, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    match due {
        Due::Day(date) => date.strftime("%A %-d %B").to_string(),
        Due::Timed(at) => {
            let here = at.with_time_zone(zone.clone());
            format!("{}, {}", here.strftime("%A %-d %B"), clock(here.time()))
        }
    }
}

/// The ring's words, what choosing it does: complete it, or take the completion back.
#[must_use]
pub fn ring_words(done: bool) -> &'static str {
    if done { "Mark as Not Completed" } else { "Mark as Completed" }
}

fn quoted(title: &str) -> String {
    format!("“{}”", title_words(title))
}

/// What the window says once the ring is chosen: "Completed “Call Anna”", or "“Call Anna” not completed".
#[must_use]
pub fn ring_said(title: &str, done_now: bool) -> String {
    if done_now { format!("Completed {}", quoted(title)) } else { format!("{} not completed", quoted(title)) }
}

/// What the window says once a repeating reminder is completed and moves on: "Completed “Water the plants”, next
/// Sunday 3 January".
#[must_use]
pub fn moved_on_said(title: &str, next: &Due, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    format!("Completed {}, next {}", quoted(title), due_words(next, zone, clock))
}

/// "Moved “Call Anna”, Saturday 2 January, 14:00".
#[must_use]
pub fn moved_said(title: &str, due: &Due, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    format!("Moved {}, {}", quoted(title), due_words(due, zone, clock))
}

/// "Added reminder “Call Anna”, Saturday 2 January, 14:00".
#[must_use]
pub fn made_said(title: &str, due: &Due, zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> String {
    format!("Added reminder {}, {}", quoted(title), due_words(due, zone, clock))
}

/// "Changed “Call Anna”".
#[must_use]
pub fn changed_said(title: &str) -> String {
    format!("Changed {}", quoted(title))
}

/// "Deleted “Call Anna”".
#[must_use]
pub fn deleted_said(title: &str) -> String {
    format!("Deleted {}", quoted(title))
}

/// What Undo names for each kind of change ("Undid Complete").
pub const UNDO_COMPLETE: &str = "Complete";
pub const UNDO_MOVE: &str = "Move";
pub const UNDO_ADD: &str = "New Reminder";
pub const UNDO_CHANGE: &str = "Change";
pub const UNDO_DELETE: &str = "Delete";

/// The next date of a repeating reminder completed on `due`, by its plain rule, as Reminders moves one on: a day, a
/// week, a month or a year later (a month's 31st on a shorter month's last day, as jiff's arithmetic gives). None for
/// one that does not repeat, or whose rule is the store's own ([`Repeat::Custom`]: the store completes it itself).
#[must_use]
pub fn next_due(due: &Due, repeat: Repeat) -> Option<Due> {
    let span = match repeat {
        Repeat::Never | Repeat::Custom => return None,
        Repeat::Daily => 1.day(),
        Repeat::Weekly => 1.week(),
        Repeat::Monthly => 1.month(),
        Repeat::Yearly => 1.year(),
    };
    match due {
        Due::Timed(at) => at.checked_add(span).ok().map(Due::Timed),
        Due::Day(date) => date.checked_add(span).ok().map(Due::Day),
    }
}

/// Where a reminder was dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drop {
    /// Moved along the hours or the days by `days` and `minutes` (the grid's drag).
    By { days: i64, minutes: i64 },
    /// Onto the day `date` with no time (the all-day row, a Month day).
    Day(Date),
    /// Onto the time `at` in the hours.
    At(Zoned),
}

/// When a reminder due `due` is due once dropped: a drag by minutes snaps to a quarter of an hour, as an event's does;
/// onto a day it becomes that day's with no time; onto the hours it takes that time. A day's reminder dragged by
/// minutes only changes day.
#[must_use]
pub fn dropped(due: &Due, drop: &Drop, zone: &TimeZone) -> Option<Due> {
    match (due, drop) {
        (Due::Timed(at), Drop::By { days, minutes }) => {
            let quarters = (minutes + minutes.signum() * 7) / 15;
            let here = at.with_time_zone(zone.clone());
            here.checked_add(days.days()).ok()?.checked_add((quarters * 15).minutes()).ok().map(Due::Timed)
        }
        (Due::Day(date), Drop::By { days, .. }) => date.checked_add(days.days()).ok().map(Due::Day),
        (_, Drop::Day(date)) => Some(Due::Day(*date)),
        (_, Drop::At(at)) => Some(Due::Timed(at.with_time_zone(zone.clone()))),
    }
}

/// When a new reminder is due: the time or day chosen in the grid where there is one, else the next whole hour from
/// `now`, as New Event starts.
#[must_use]
pub fn new_due(chosen: Option<Due>, now: &Zoned) -> Due {
    chosen.unwrap_or_else(|| {
        let next = now.with().minute(0).second(0).subsec_nanosecond(0).build().ok().and_then(|hour| hour.checked_add(1.hour()).ok());
        Due::Timed(next.unwrap_or_else(|| now.clone()))
    })
}

/// The popover's words, for both platforms: its fields' labels and its buttons.
pub mod words {
    pub const TITLE: &str = "Title";
    pub const DATE: &str = "Date";
    pub const TIME: &str = "Time";
    /// The switch that gives a reminder a time, or leaves it a day's.
    pub const AT_A_TIME: &str = "At a Time";
    pub const LIST: &str = "List";
    pub const NOTES: &str = "Notes";
    pub const URL: &str = "URL";
    pub const PRIORITY: &str = "Priority";
    pub const FLAGGED: &str = "Flagged";
    pub const REPEAT: &str = "Repeat";
    pub const CUSTOM: &str = "Custom";
    pub const DELETE: &str = "Delete";
    /// The new item's switch between an event and a reminder, as Apple's Calendar has it.
    pub const EVENT: &str = "Event";
    pub const REMINDER: &str = "Reminder";
    /// New Event's menu's entry, and Go To's command.
    pub const NEW_REMINDER: &str = "New Reminder";

    /// "Show in Reminders": the platform's own app for them, where there is one.
    #[must_use]
    pub fn show_in(app: &str) -> String {
        format!("Show in {app}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: i8, hour: i8, minute: i8) -> Zoned {
        jiff::civil::date(2027, 1, day).at(hour, minute, 0, 0).to_zoned(TimeZone::UTC).expect("a time")
    }

    fn reminder(title: &str, due: Option<Due>) -> Reminder {
        Reminder { id: title.to_owned(), list: "l".to_owned(), title: title.to_owned(), due, ..Reminder::default() }
    }

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    #[test]
    fn only_reminders_with_a_date_on_the_days_show_a_days_first_then_by_time() {
        let zone = TimeZone::UTC;
        let day = jiff::civil::date(2027, 1, 2);
        let reminders = [
            reminder("Late", Some(Due::Timed(at(2, 18, 0)))),
            reminder("No date", None),
            reminder("Early", Some(Due::Timed(at(2, 9, 0)))),
            reminder("All day", Some(Due::Day(day))),
            reminder("Tomorrow", Some(Due::Day(jiff::civil::date(2027, 1, 3)))),
            reminder("Yesterday", Some(Due::Timed(at(1, 23, 59)))),
        ];
        let shown: Vec<&str> = shown(&reminders, day, day, &zone).iter().map(|each| each.title.as_str()).collect();
        assert_eq!(shown, ["All day", "Early", "Late"]);
    }

    #[test]
    fn a_timed_reminder_is_laid_out_half_an_hour_and_a_days_in_the_all_day_row() {
        assert_eq!(Due::Timed(at(2, 14, 0)).when(), When::Timed { start: at(2, 14, 0), end: at(2, 14, 30) });
        let day = jiff::civil::date(2027, 1, 2);
        assert_eq!(Due::Day(day).when(), When::AllDay { first: day, last: day });
    }

    #[test]
    fn overdue_is_not_done_and_past_its_time_or_its_day() {
        let now = at(2, 12, 0);
        assert!(overdue(&reminder("a", Some(Due::Timed(at(2, 11, 59)))), &now));
        assert!(!overdue(&reminder("a", Some(Due::Timed(at(2, 12, 1)))), &now));
        assert!(!overdue(&reminder("a", Some(Due::Day(jiff::civil::date(2027, 1, 2)))), &now), "today's is not overdue until today ends");
        assert!(overdue(&reminder("a", Some(Due::Day(jiff::civil::date(2027, 1, 1)))), &now));
        let done = Reminder { done: true, ..reminder("a", Some(Due::Timed(at(1, 9, 0)))) };
        assert!(!overdue(&done, &now), "a done one is never overdue");
        assert_eq!(states(&done, true, &now), ["done"]);
    }

    #[test]
    fn the_words_say_what_it_is_and_the_pill_carries_its_priority() {
        let now = at(2, 12, 0);
        let urgent = Reminder { priority: Priority::High, flagged: true, repeat: Repeat::Weekly, ..reminder("Call Anna", Some(Due::Timed(at(2, 9, 30)))) };
        assert_eq!(pill_title(&urgent), "!!! Call Anna");
        assert_eq!(spoken(&urgent, "Home", &now, &clock), "Reminder, Call Anna, Saturday 2 January, 09:30, Home, overdue, high priority, flagged, repeats");
        assert_eq!(states(&urgent, false, &now), ["overdue", "repeats", "flagged", "read-only"]);
        assert_eq!(pill_title(&reminder(" ", None)), UNTITLED);
        assert_eq!(ring_said("Call Anna", true), "Completed “Call Anna”");
        assert_eq!(ring_said("", false), "“New Reminder” not completed");
        assert_eq!((ring_words(false), ring_words(true)), ("Mark as Completed", "Mark as Not Completed"));
    }

    #[test]
    fn priorities_read_and_write_as_reminders_and_icalendar_number_them() {
        assert_eq!([0, 1, 4, 5, 6, 9, 12].map(Priority::of), [Priority::None, Priority::High, Priority::High, Priority::Medium, Priority::Low, Priority::Low, Priority::None]);
        for (priority, _) in PRIORITIES {
            assert_eq!(Priority::of(priority.number()), priority);
            assert_eq!(Priority::from_key(priority.key()), Some(priority));
        }
        assert_eq!(Repeat::from_key("custom"), None, "Custom is what the store has, never a choice");
        assert_eq!(Repeat::Custom.words(), "Custom");
    }

    #[test]
    fn a_repeating_reminder_completed_moves_on_by_its_rule() {
        assert_eq!(next_due(&Due::Timed(at(2, 9, 0)), Repeat::Daily), Some(Due::Timed(at(3, 9, 0))));
        assert_eq!(next_due(&Due::Day(jiff::civil::date(2027, 1, 31)), Repeat::Monthly), Some(Due::Day(jiff::civil::date(2027, 2, 28))));
        assert_eq!(next_due(&Due::Day(jiff::civil::date(2027, 1, 2)), Repeat::Weekly), Some(Due::Day(jiff::civil::date(2027, 1, 9))));
        assert_eq!(next_due(&Due::Timed(at(2, 9, 0)), Repeat::Never), None);
        assert_eq!(next_due(&Due::Timed(at(2, 9, 0)), Repeat::Custom), None, "the store's own rule is the store's to move on");
    }

    #[test]
    fn a_drop_snaps_to_a_quarter_and_changes_kind_by_where_it_lands() {
        let zone = TimeZone::UTC;
        assert_eq!(dropped(&Due::Timed(at(2, 9, 0)), &Drop::By { days: 1, minutes: 38 }, &zone), Some(Due::Timed(at(3, 9, 45))));
        assert_eq!(dropped(&Due::Timed(at(2, 9, 0)), &Drop::By { days: 0, minutes: -23 }, &zone), Some(Due::Timed(at(2, 8, 30))));
        let day = jiff::civil::date(2027, 1, 5);
        assert_eq!(dropped(&Due::Timed(at(2, 9, 0)), &Drop::Day(day), &zone), Some(Due::Day(day)), "onto the all-day row: no time");
        assert_eq!(dropped(&Due::Day(day), &Drop::At(at(2, 15, 0)), &zone), Some(Due::Timed(at(2, 15, 0))), "into the hours: a time");
        assert_eq!(dropped(&Due::Day(day), &Drop::By { days: -2, minutes: 90 }, &zone), Some(Due::Day(jiff::civil::date(2027, 1, 3))));
    }

    #[test]
    fn a_new_reminder_is_due_when_chosen_or_at_the_next_hour() {
        assert_eq!(new_due(None, &at(2, 9, 20)), Due::Timed(at(2, 10, 0)));
        let day = Due::Day(jiff::civil::date(2027, 1, 4));
        assert_eq!(new_due(Some(day.clone()), &at(2, 9, 20)), day);
    }
}
