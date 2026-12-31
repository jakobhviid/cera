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
///   four views' names, Previous and Next of the view's period, Today, Search Events' field, the mini month's arrows,
///   the foot line's Undo and Try Again, the series question's Cancel, New Event, and the inspector's title.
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

/// An event's card and the Calendar window's inspector (DESIGN.md, "The event's card", "The event's pane";
/// `cera_core::remote::calendar_edit`), every word, order and rule the core's (`cera_calendar::pane`, `card`,
/// `invitee`, `links`): its groups in the pane's order, the header's delete button, the event's menu, and the line that
/// says what the card keeps until it leaves the event. Read from the store only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPane {
    /// The occurrence's key, as the period's rows end theirs (`<user>/<calendar>/<event>/<minute>`).
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// The person may change its fields (the title, when, the place, the notes, the calendar).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_change: bool,
    /// Why it reads only, where it cannot be changed: said at the card's foot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
    /// Its groups, in the pane's order (`cera_calendar::pane::ORDER`), those the event has; the card shows those with
    /// `card` set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<PaneGroup>,
    /// The header's delete icon (`cera_calendar::pane::delete_button_of`): its words, its act (`delete`, `delete-asking`,
    /// `remove`, `remove-cancelled`) and the command whose key it shares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<PaneAct>,
    /// The event's menu, its groups in the core's order (`one_list::event_menu`), each entry's act (`open-event`,
    /// `join`, `edit`, `duplicate`, `copy`, `accept`, `maybe`, `decline`, `show-invitation`, `show-message`,
    /// `email-attendees`, `delete`, `remove`) and key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<Vec<PaneAct>>,
    /// For a series with no one invited, the inspector's first control: which events its changes are for, This Event
    /// first (`act` `this` or `all`, `on` the one chosen), and `scope_said` its name to a screen reader.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scope: Vec<PaneAct>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope_said: String,
    /// What the card keeps until it leaves the event, where it keeps anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<HeldBar>,
    /// What a screen reader calls the card ("Details", the inspector's name).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
}

/// One group of an event's card or inspector (`cera_calendar::pane::Group`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneGroup {
    /// `title`, `answer`, `when`, `zone`, `repeat`, `meeting`, `place`, `calendar`, `people`, `reminders`, `notes`.
    pub group: String,
    /// The group's heading in the inspector, where it has one ("People", "Reminders").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub heading: String,
    /// Its line as the card reads it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The line under it, dimmed ("Optional · Going", "From the calendar", "Yours to move").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    /// How it is changed in place: `text` (one line), `notes` (several), `when`, `calendar`, `answer`; none where it
    /// reads only.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub edit: String,
    /// What it edits as kept: the title, the place or the notes; the calendar's key for `calendar`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// For `when`: all day, and the start and end in the person's zone, `YYYY-MM-DDTHH:MM` (for all day `YYYY-MM-DD`,
    /// the end the last day).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub end: String,
    /// The card shows it, not only the inspector.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub card: bool,
    /// Its choices: the answers (`accept`, `maybe`, `decline`, the one given `on`), the calendars it may move to (the
    /// act each calendar's key, `colour` its colour, the event's `on`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<PaneAct>,
    /// The people, a row each, the organiser first (`cera_calendar::pane::PersonRow`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<PanePerson>,
    /// A meeting's link, which Join opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Join's words ("Join Zoom"), and whether it is the card's prominent button now (from ten minutes before).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub join: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prominent: bool,
    /// What a screen reader says of it ("Calendar: Work").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
}

/// An act of an event's card: a button, a menu entry or a choice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneAct {
    pub act: String,
    pub title: String,
    /// Its key, as the menus write keys (`⌘D`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// The Mac does it now; else its entry is dimmed until its package.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
}

/// Someone on an event, as their row says them: the name ("Jane Doe (you)"), the line under it ("Organiser",
/// "Optional · Going", a note sent with an answer after it), their mark (`organiser`, `going`, `maybe`, `not-going`,
/// `waiting`) and their address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanePerson {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub second: String,
    pub mark: String,
    pub email: String,
}

/// The line at the foot of the card and the inspector while it keeps changes (`cera_calendar::pane::held_words`,
/// `held_under`, `held_button`): what waits, who is told and when, Send Now (or Save Now) and Discard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldBar {
    pub words: String,
    pub under: String,
    pub send: String,
    pub discard: String,
}

/// The new event's card (DESIGN.md, "The new event's card"; `cera_calendar::new_card`): the title it will save, read
/// from the sentence typed, its lines in their order, and its default button naming what Return does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCard {
    /// The title it will save, and what a screen reader says of it.
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title_said: String,
    /// The field's words while nothing is typed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// Its lines, in the card's order (`new_card::lines`): `when`, `repeat`, `people`, `reminders`, `calendar`, `meet`,
    /// `place`, `notes`, each as an event's card says it; one read from the words says so in `under`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<PaneGroup>,
    /// The default button's words ("Add and Invite Jane"), its tooltip saying the whole of it.
    pub button: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub button_said: String,
    /// The day the event starts, `YYYY-MM-DD`, for the grid to show it there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    /// Where nothing can be made from it, why (no calendar shown takes new events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// One of the calendars' sheets (DESIGN.md, "Calendars, Proton's extras", "Get Info / Calendar Settings", "Import and
/// export, a basic"; `cera_core::calendar_sheets`): New Calendar, Subscribe to Calendar, Add Holidays, a calendar's
/// Settings and Import, as a form the core fills, checks and does. The app draws its fields in order and sends what the
/// person changes; every word, every choice and whether the action may be pressed are the core's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarSheet {
    /// The core's session for this sheet, which every change and the action name.
    pub session: u64,
    pub title: String,
    /// The line under the title, where the sheet has one (what Proton does with a subscription; what a file holds).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// The default button's words, and Cancel's.
    pub action: String,
    pub cancel: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<SheetField>,
    /// What stops the action, in the core's words (the plan's limit, Proton's refusal), shown above the fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    /// The action may be pressed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ready: bool,
}

/// One field of a [`CalendarSheet`], by its kind:
///
/// - `section`: a group's heading (`title`) and the line under it (`detail`), above the fields after it.
/// - `text`: one line, `value` as typed, at most `limit` characters where there is a limit; `detail` its hint.
/// - `choice`: a popup of `choices` (`value` the chosen one's); `search` where the list is long enough to type into.
/// - `colours`: Proton's colours as dots, `choices` each a colour (`value` `#rrggbb`, `words` what a screen reader
///   says), `value` the chosen one.
/// - `info`: a line that reads only, `title` and `value`.
/// - `reminders`: the rows of reminders, each with its choices and kind (`kinds`), `add` the button that adds one and
///   `remove` what a row's remove button says.
/// - `file`: the file chosen (`value`, or `detail` while none is), and `title` the button that chooses one.
///
/// `enabled` is false where the kind of calendar keeps the field Proton's (shown, not changed).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetField {
    pub key: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enabled: bool,
    #[serde(default)]
    pub limit: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<SheetChoice>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub search: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<SheetReminder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<SheetChoice>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub add: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remove: String,
}

/// A choice of a sheet's field: what is sent when it is chosen, and its words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetChoice {
    pub value: String,
    pub words: String,
}

/// A reminder's row of a sheet: when (`value`, one of `choices`), and whether by email (the second of the field's
/// `kinds`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetReminder {
    pub value: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub email: bool,
    pub choices: Vec<SheetChoice>,
    /// What a screen reader calls the row ("Reminder").
    pub said: String,
}

/// An export or an import on its way, or ended (`cera_core::calendar_sheets`): its heading and words as the web
/// calendar says them, how far it has come (`done` of `total`, none counted yet where `total` is 0), the lines under it
/// (what could not be exported or imported), and its buttons: Cancel while it runs, Close once it ended, and an
/// export's Save ICS File… (`save`) once its file is made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarJob {
    pub session: u64,
    pub title: String,
    pub words: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub running: bool,
    pub close: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub save: String,
    /// The file's name to offer, once an export's file is made.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// What the window says once it ended, where it says something (a toast).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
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
