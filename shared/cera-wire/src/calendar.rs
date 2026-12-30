//! The Calendar window over the wire (docs/design/mac.md, 3.3; DESIGN.md, "The Calendar window";
//! `cera_core::remote::calendar`, 10D): the sidebar's calendars with their checks, and a period laid out as GNOME's
//! grid lays it out, every word, mark and place the core's (`cera_core::calendar_window`). The app draws the rows it is
//! given; it measures its own font and says how many minutes its shortest tile takes, nothing more.

use serde::{Deserialize, Serialize};

use crate::views::Keyed;

/// The grid's views on the Mac (Agenda is GNOME's narrow window's, and the Mac has none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CalendarView {
    Day,
    #[default]
    Week,
    Month,
    Year,
}

/// One line of the Calendar window's sidebar, in the order drawn (`cera_core::calendar_sidebar`): an account's heading
/// (with two accounts or more), a kind's heading (My Calendars, Shared with Me, Subscribed, Holidays) where it tells two
/// groups apart, and each calendar with its check.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarRow {
    /// `account:<user>`, `heading:<user>:<kind>`, `calendar:<user>/<calendar>`, `note:<user>`.
    pub key: String,
    /// `account`, `heading`, `calendar`, or `note` (an account whose calendars could not be read, in words).
    pub kind: String,
    /// The account's label, the heading's words, the calendar's name, or the note.
    pub name: String,
    /// The account it is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// A calendar's key for the commands that name it (`<user>/<calendar>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<String>,
    /// A calendar's colour, as `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// A calendar's mark beside its name: `shared` (a person), `subscribed` (an antenna).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// A calendar's check.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shown: bool,
    /// What a screen reader says: "Work, shown, shared by anna@example.com".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
    /// A calendar's menu (right click), in GNOME's order and words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<CalendarAct>,
}

impl Keyed for CalendarRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// An entry of a calendar's menu: its title, the act's name (`calendar-only`, `calendar-settings`, `calendar-share`,
/// `calendar-import`, `calendar-export`, `calendar-delete`), and whether this build's app does it yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarAct {
    pub title: String,
    pub act: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
}

/// One thing of a period as the grid draws it, by its key and kind:
///
/// - `head`: the period's title in steps, the longest first (`steps`), its long title (`title`) and what a screen
///   reader says; `states` holds `today-shown` while the period holds today, `hidden` while a calendar is hidden,
///   `loading` while the period is read with nothing of it held, `week-numbers` where Proton shows them.
///   `start`..`end` are the day's hours (minutes, tinted outside them), `count` how many hours the time grid shows in
///   its height; `labels` the days the steps go to: the period before, the period after, and today.
/// - `words`: the words of the window's own controls in `labels` (`cera_core::calendar_window::control_words`): the
///   four views' names, Previous and Next of the view's period, Today, Search Events' field, the mini month's arrows.
/// - `note`: the window's one banner (offline, Proton out of reach), in `title`.
/// - `day`: a day's head in Day and Week (`day` its place; `title` the weekday, `detail` the date's number), or a
///   Month cell (`row` its week, `day` its place in the week, `title` its number); `states`: `today`, `other-month`.
/// - `week`: a Month week's number (`row`), where week numbers show.
/// - `event`: an event, in `area` `grid` (Day and Week's hours: `day`, `start`..`end` minutes into the day, `left` and
///   `width` in ten-thousandths of the day's width, `depth`, `covered_from`), `all-day` (`row`, the days
///   `day`..`day + days`), `month` (an all-day or several-day event as a bar: `row` is the week, `line` the bar's line
///   in it, `day`..`day + days`) or `dot` (a timed event in Month as a dot row: `row` the week, `day`, `top` points
///   under the day's number; its dot a ring once ended, a hatched ring while unanswered). `title` is its title,
///   `detail` its time as the tile shows it ("09:30 to 10:00"), `start_words` its start alone ("09:30") for a one-line
///   tile and a dot row; `colour` its calendar's, `soft` how Soft draws it in the light and dark styles; `states`:
///   `past`, `invitation` (not answered: hatched), `declined`,
///   `cancelled`, `sending` (dashed: not yet at Proton), `waiting` (a clock), `refused` (an exclamation), `read-only`;
///   `lines` the read-only card's lines (when, place, calendar, notes).
/// - `more`: "3 more" in `area` `all-day` or `month` (`row`, `day`, `line` the bars' line it takes), `dot` (`row`,
///   `day`, `top`, the day's last dot row), or "+3" in `grid` (placed as an event).
/// - `hours`: the hours' labels, `labels` 1 to 23 in the person's clock; `secondary` the secondary zone's for the same
///   hours where it shows, `title` and `detail` the two zones' cities.
/// - `mini`: the sidebar's mini month, `title` its month and year, `labels` its weekdays' letters, `cells` its 42 days,
///   `secondary` its weeks' numbers where they show, `steps` the month before's day and the month after's.
/// - `month`: one of the Year's twelve months (`row` 0 to 11), `title` its name, `cells` its days with their heat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodRow {
    pub key: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// The day it is of, `YYYY-MM-DD`: a head's, a cell's, an event's first day, a "3 more"'s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub area: String,
    #[serde(default)]
    pub day: u32,
    #[serde(default)]
    pub days: u32,
    #[serde(default)]
    pub row: u32,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub start: i32,
    #[serde(default)]
    pub end: i32,
    #[serde(default)]
    pub left: u32,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub depth: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered_from: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_words: Option<String>,
    #[serde(default)]
    pub count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<DayCell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// A Month dot row's top, or its "3 more"'s, in points under its day's number (`area` `dot`).
    #[serde(default)]
    pub top: u32,
    /// An event's Soft tints, the light style's then the dark style's (`cera_core::colours::Soft::of`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soft: Vec<Tint>,
}

/// How Soft draws an event's calendar colour in one style: the edge (`#rrggbb`, the dark style's lifted to 3:1 on the
/// window) and the parts of it mixed into the window's ground for its fill, hovered, and once ended, in thousandths.
/// The words on it are the window's own text colour, never faded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tint {
    pub edge: String,
    pub fill: u32,
    pub hover: u32,
    pub past_fill: u32,
    pub past_hover: u32,
}

/// The room Month's weeks have for events, in points: what is under a day's number in a week, and the height of a
/// bar's row and of a dot row, each with its gap (`cera_calendar::view::MonthSizes`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonthRoom {
    pub room: u32,
    pub bar: u32,
    pub dot: u32,
}

impl Keyed for PeriodRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// A day of the mini month or of a Year's month: its date, its number, and how it shows (`states`: `today`,
/// `other-month`, `blank` (a Year's day of another month, drawn empty), `band`, `band-first`, `band-last` (in the week
/// shown), `ring` (the day shown), `dot` (an event that day)); `heat` the Year's shade (0 to 3,
/// `cera_calendar::view::heat`); what a screen reader says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayCell {
    pub date: String,
    pub number: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    #[serde(default)]
    pub heat: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Changes, apply, changes};

    #[test]
    fn a_period_row_is_small_on_the_wire_and_changes_by_key() {
        let row = PeriodRow { key: "e:1".into(), kind: "event".into(), title: "Standup".into(), ..PeriodRow::default() };
        let text = serde_json::to_string(&row).expect("JSON");
        assert!(!text.contains("labels") && !text.contains("covered_from"), "{text}");
        let back: PeriodRow = serde_json::from_str(&text).expect("read back");
        assert_eq!(back, row);
        let moved = PeriodRow { start: 30, ..row.clone() };
        let found: Changes<PeriodRow> = changes(std::slice::from_ref(&row), std::slice::from_ref(&moved)).expect("a change");
        let mut rows = vec![row];
        apply(&mut rows, found);
        assert_eq!(rows[0].start, 30);
    }
}
