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
/// groups apart, and each calendar with its check; then, where the computer keeps reminders (D-0082), the group for
/// this computer: a `heading` (`heading:this-computer`, "On My Mac") and `reminders` (Scheduled Reminders, `calendar`
/// `reminders`, its check `shown` while on, shown and hidden by `calendar-show` and `calendar-hide` as a calendar is),
/// with a `note` (`note:reminders`) under it saying why where the system refuses them; last, once read,
/// `invitations`, the toolbar's Invitations with how many wait (`count`), its words in `name` and `spoken`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarRow {
    /// `account:<user>`, `heading:<user>:<kind>`, `calendar:<user>/<calendar>`, `note:<user>`, `invitations`.
    pub key: String,
    /// `account`, `heading`, `calendar`, `note` (an account whose calendars could not be read, in words), or
    /// `invitations`.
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
    /// For `invitations` (the toolbar's Invitations, last in the rows once they are read): how many wait.
    #[serde(default)]
    pub count: u32,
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
///   `sideways` while the Mac's Week was scrolled sideways (its steps then go seven days from its first day shown).
///   `start`..`end` are the day's hours (minutes), `count` how many hours the time grid shows in its height; `labels`
///   the days the steps go to: the period before, the period after, and today; `day` how many days are shown and `row`
///   the first shown among those laid out (Week lays out a week on each side of its seven, `View::CalendarPeriod`'s
///   `lead`); `detail` the week's number for the corner above the hours ("W53") where week numbers show in Day and Week;
///   `parts` the title as the Mac's period line draws it.
/// - `words`: the words of the window's own controls in `labels` (`cera_core::calendar_window::control_words`): the
///   four views' names, Previous and Next of the view's period, Today, Search Events' field, the mini month's arrows,
///   the foot line's Undo and Try Again, the series question's Cancel, New Event, the event popover's Starts and Ends,
///   the all-day row's label, and the toolbar's Calendars.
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
///   `cancelled`, `sending` (dashed: not yet at Proton), `waiting` (a clock), `refused` (an exclamation), `booked` (made
///   through a booking page), `read-only`, `repeats` and `invitees` (the Mac's repeat and people glyphs), its calendar's
///   kind `calendar-shared`, `calendar-subscribed` or `calendar-holidays`, and `place-line` (a grid tile gives one of
///   its title's lines to its `place`); `day` rows carry `weekend`;
///   `lines` the read-only card's lines (when, place, calendar, notes).
/// - `more`: "3 more" in `area` `all-day` or `month` (`row`, `day`, `line` the bars' line it takes), `dot` (`row`,
///   `day`, `top`, the day's last dot row), or "+3" in `grid` (placed as an event).
/// - `hours`: the hours' labels, `labels` 1 to 23 in the person's clock; `secondary` the secondary zone's for the same
///   hours where it shows, `title` and `detail` the two zones' cities.
/// - `mini`: the sidebar's mini month, `title` its month and year, `labels` its weekdays' letters (one each), `cells` its
///   42 days (the day shown in Day ringed; no band and no dots, as Apple's),
///   `secondary` its weeks' numbers where they show, `steps` the month before's day and the month after's.
/// - `month`: one of the Year's twelve months (`row` 0 to 11), `title` its name, `cells` its days with their heat.
/// - `reminder`: one of this computer's reminders (D-0082), while the person has them on, in the areas an event's is
///   (`grid` a pill at its time, laid out half an hour long among the events; `all-day` and `month` a day's reminder;
///   `dot` a timed one in Month), keyed `r:<area>:<place>:<id>`: `title` the pill's (its priority's marks before it),
///   `detail` and `start_words` its time, `colour` its list's, `soft` its tints, `states` `done` (dimmed, the ring
///   filled), `overdue` (its time in red), `repeats`, `read-only`; `labels` the ring's words; `lines` its
///   card's lines. The ring is [`crate::messages::ReminderAct::Ring`], a drag `CalendarRequest::Drag` of its key.
/// - `up-next`: the sidebar's Up Next list (D-0072), present only while Show Up Next is on, the rows before `mini`'s
///   (the sidebar draws it above the mini month): `title` its
///   heading ("Up Next"), `detail` what it says while today holds nothing more ("Nothing more today"), `count` how many
///   `up-next-event` rows follow it.
/// - `up-next-event`: one of today's events still to come, in the list's order: `key` as an event's is
///   (`e:up-next:0:<occurrence key>`, so opening and selecting it are an event's), `title`, `detail` its time ("14:00 to
///   15:00", with " · in 8 min" or " · now" on the next event alone; "All Day"), `lines` its place where it has one,
///   `colour` its calendar's, `states`: `begun` (running now) and `next` (the one the countdown is for), `spoken` what a
///   screen reader says, and `join` its Join where the meeting has a link: the button's words by its service, the link
///   (opened by the core's one route, `ToCore::Link`) and whether it is the prominent one. The list is today's whatever
///   period is shown, read from the store alone, and made again as a minute passes and as the store changes.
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
    /// A grid tile's height in points at the hour height asked for, never under 20 so its title is a readable line
    /// (`cera_core::calendar_zoom::event_height`); `line` is then how many lines of title it holds (0: the title and its
    /// start on one line).
    #[serde(default)]
    pub height: u32,
    /// An event's Soft tints, the light style's then the dark style's (`cera_core::colours::Soft::of`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soft: Vec<Tint>,
    /// Where the person chose Vivid (Settings, Appearance, Colours) and the event is drawn filled with its colour (not
    /// ended, not an invitation waiting for an answer, declined or answered Maybe, which keep Soft's look in both): how
    /// Vivid fills it, the light style's then the dark style's (`cera_core::colours::Fill::styled`). Empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vivid: Vec<VividFill>,
    /// An event's place, for its tile's place line (the Mac's, with a pin), where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The head's title as the Mac's period line draws it, in pieces that are strong and regular in turn, the first
    /// strong: "January" " 2027"; "Dec – Jan" " 2027"; "Dec" " 2026 – " "Jan" " 2027" (`cera_core::calendar_window`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    /// An Up Next event's Join, where its meeting has a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<PeriodJoin>,
}

/// A reminder's popover (DESIGN.md, "Reminders", D-0082; `cera_core::reminders::Pane`): every label, value and choice
/// the core's. `key` is its period row's; `date` `YYYY-MM-DD`; `time` `HH:MM`, none for a day's reminder, with
/// `time_words` as the person's clock says it; `lists`, `priorities` and `repeats` the choices (a rule of the store's
/// own shown first as Custom); `show_in` "Show in Reminders" where the platform has the app; `read_only` where its list
/// takes no changes. `labels`: Title, Date, Time, At a Time, List, Notes, URL, Priority, Repeat, Delete, and
/// the ring's words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderPane {
    pub key: String,
    pub title: String,
    pub placeholder: String,
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_words: Option<String>,
    pub list: String,
    pub lists: Vec<ReminderChoice>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    pub priority: String,
    pub priorities: Vec<ReminderChoice>,
    pub repeat: String,
    pub repeats: Vec<ReminderChoice>,
    #[serde(default)]
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_in: Option<String>,
    #[serde(default)]
    pub read_only: bool,
    pub labels: Vec<String>,
    pub spoken: String,
}

/// One of a reminder popover's choices: its key, its words and, for a list, its colour.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderChoice {
    pub key: String,
    pub words: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
}

/// A meeting's Join on an Up Next row: its words by the service, the link it opens and whether it is the prominent
/// button (from ten minutes before a meeting Cera can name until it ends).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodJoin {
    pub title: String,
    pub link: String,
    pub prominent: bool,
}

/// How Vivid fills an event in one style: the fill, the fill hovered and the edge on its leading side (`#rrggbb`), and
/// its words, `white` or `black`, whichever has the higher contrast on the fill (at least 4.58:1).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VividFill {
    pub fill: String,
    pub hover: String,
    pub edge: String,
    pub text: String,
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
    /// The colour an event's title and lines are drawn in on the tint (`#rrggbb`): the edge moved toward the style's
    /// text colour until it has 4.5:1 on the fill hovered (`cera_core::colours::Soft::ink`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ink: String,
    /// What `fill` and `hover` are mixed into (`#rrggbb`), the window's own ground where empty; an ended event's parts
    /// are always in the window's ground (`cera_core::colours::AppleTile`: the Mac's dark tiles, a deep shade on black,
    /// as Apple's Calendar draws them, D-0144).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ground: String,
    /// The event selected, as Apple's Calendar draws it: filled with this (`#rrggbb`, the colour whole) and its words
    /// in `selected_ink`; empty where the platform draws its own selection.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub selected: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub selected_ink: String,
}

/// The height of one line of a tile's title and of its time in the app's fonts, in tenths of a point, as the grid draws
/// them: what the core needs to say how many lines of title a tile holds (`cera_core::calendar_zoom::tile_lines`). None
/// (0) counts every tile one line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileFont {
    pub title: u32,
    pub time: u32,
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
/// `other-month` (numbered and dimmed, in Year too, as Apple's, D-0144), `weekend` (a Year's Saturday and Sunday,
/// dimmer), `ring` (the day shown in Day); the mini month
/// marks no band over the week shown and no dots, as Apple's, D-0081); `heat` the Year's shade (0 to 3,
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
    /// What a screen reader calls the popover: the event's title.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
    /// What a change made offline has come to, where one has: waiting to be sent, on its way, or refused by Proton.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<PaneMark>,
    /// For an event booked through a booking page: the line that says so ("Booked through your booking page “Name”"),
    /// the page named where the list of pages is known (`cera_core::booking_form::booked_words`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booked: Option<String>,
    /// The popover's time box while closed: the lines under the day and the times, what it opens to that they do not
    /// say, or what can be added there (`cera_core::calendar_pane::time_lines`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_lines: Vec<String>,
}

/// The line a change made offline leaves on an event's card (`cera_core::calendar_pane::mark_of`): `kind` is
/// `waiting`, `sending` or `refused`, `words` the line, and for a refusal `dismiss` the button that takes the mark off
/// (answered by `CalendarRequest::Dismiss`) and `dismiss_spoken` what a screen reader calls it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneMark {
    pub kind: String,
    pub words: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dismiss: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dismiss_spoken: String,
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
    /// For `people` of an event the person organises, where the plan may have busy slots: the Busy Times the popover
    /// offers once the person goes to the people (`CalendarRequest::Busy`). None on a free plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busy: Option<BusyOffer>,
    /// For `people`: the words of a person's page in the popover (`cera_calendar::pane::IN_THIS_EVENT`), which pressing a
    /// row opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PersonPageWords>,
    /// A meeting's link, which Join opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Join's words ("Join Zoom"), and whether it is the card's prominent button now (from ten minutes before).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub join: String,
    /// The meeting service's small mark, an icon name of the apps' own (`cera_calendar::links::MARKS`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prominent: bool,
    /// What a screen reader says of it ("Calendar: Work").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spoken: String,
    /// For `answer`: Reply with a Note's field, where a note can go with the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteField>,
    /// For `reminders` where they can be changed: the event's own, each with its choices and kind (`kinds`); `add`
    /// the button that adds one, `remove` what a row's remove button says, `reset` the button that puts the
    /// calendar's back where the event has its own. For `people` where invitees can be added: `add` the field's words,
    /// `remove` what a person's remove button says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<SheetReminder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<SheetChoice>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub add: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remove: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reset: String,
}

/// Reply with a Note's field under an invitation's answers (`cera_calendar::invitee`): its line, the field's words
/// while empty, the longest note, Send's words, and the note given with the answer so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteField {
    pub title: String,
    pub placeholder: String,
    pub limit: u32,
    pub send: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub given: String,
}

/// The note's field as typed so far: its count ("12/128") and whether Send may go with the answer chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteState {
    pub count: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ready: bool,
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

/// The Busy Times line of an event's people: its heading, and what it says while Proton is asked
/// (`cera_calendar::busy::BUSY_TIMES`, `ASKING`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyOffer {
    pub heading: String,
    pub asking: String,
}

/// The words of a person's page in an event's popover: the heading over what they are in the event, and the button that
/// takes them off the event (for the organiser).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonPageWords {
    pub in_event: String,
    pub remove: String,
    pub optional: String,
}

/// What is known of one invitee's busy times in the days asked for (`cera_core::calendar_busy`): their busy times in
/// words, "Tue 09:00 to 10:30" or "Wed all day" (at most eight), "Free in the days shown", or "Availability unknown"
/// where Proton cannot give them (an address outside Proton, or one who does not share them); none where they were not
/// asked about; and `after_answer` the words their row adds after the answer ("Availability unknown"), else none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyPerson {
    pub email: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub after_answer: String,
    /// Their colour where their busy times are drawn (`#rrggbb`): the first of Proton's calendar colours that none of the
    /// account's calendars and no one before them has, for the first ten whose times Proton can give.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// Where their busy times are drawn: each block on the grid in Day and Week, behind the events
    /// (`cera_calendar::busy::blocks`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BusyBlock>,
    /// Where they are drawn (`colour` is set): the words of the line that hides their busy times, "Hide Busy Times", and
    /// the one that shows them again, "Show Busy Times" (`cera_calendar::busy::toggle_words`), for their row's menu and
    /// their page; which of the two a row says is the app's view state, each person's times hidden or not (the web
    /// calendar's, `BusyParticipantRow.tsx`); while hidden the dot is a ring and the grid draws none of theirs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hide: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub show: String,
}

/// The Find a Time line of an event's people (DESIGN.md, "Busy Times", "Find a Time"; `cera_calendar::busy::find_a_time`):
/// its title, what it says under it (the time found, "Tue 09:00 to 10:30", with "Availability unknown for 2 people"
/// where some invitees' times are not known; or why there is none), and the time it sets, `YYYY-MM-DDTHH:MM` in the zone
/// shown, empty where none was found (the line then only says why). Pressing it changes the event's times to these,
/// as the time box does (`EventEdit::When`); no request goes to Proton.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindTime {
    pub title: String,
    pub said: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub end: String,
}

/// One busy time of a person drawn on the grid (DESIGN.md, "Busy Times"): its day, its minutes from the day's midnight,
/// and the person's place among those drawn, each place one edge's width further in so two people busy at once show
/// both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyBlock {
    pub date: String,
    pub start: u32,
    pub end: u32,
    pub lane: u32,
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
    /// The organiser may take them off the event.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removable: bool,
    /// Their answer alone, for their page ("Organiser", "Going", "Maybe", "Not going", "Not answered yet"), and whether
    /// they are optional.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub answer: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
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
    /// The people the sentence names are settled (its last word followed by a space or punctuation) and there are some:
    /// the app may ask for their busy times (`CalendarRequest::BusyNew`), never as a word is typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub people_settled: bool,
    /// The sentence to put in the field, where the core began it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// What the card starts from besides the sentence (New Event With…, New Event from Message…): the app keeps it
    /// and sends it back with each [`crate::messages::CalendarRequest::NewCard`] and `Make` of this card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<NewSeed>,
    /// What the card's Reminder switch makes instead (D-0082, `CalendarRequest::NewReminder`): the title read from the
    /// sentence (empty where none was typed) and when the card is, `YYYY-MM-DDTHH:MM`, or the day for an all-day one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reminder_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub starts: String,
}

/// What a new event's card starts from besides the sentence typed (`cera_core::calendar::messages`, as GNOME's
/// window fills its form): the account whose calendar takes it, the title where the sentence gives none (a message's
/// subject, its words read as nothing else), those invited before any the sentence names, the line its notes begin
/// with (naming the message), and its time where the sentence and the grid give none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSeed {
    /// Proton's user ID of the account met in: its default calendar where it has one that takes new events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<SeedPerson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Its time, `YYYY-MM-DDTHH:MM` in the person's zone, or a day `YYYY-MM-DD` for one all day; none: the next whole
    /// hour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
}

/// Someone a new event starts with invited: their name (none where it is an address) and address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedPerson {
    pub name: String,
    pub address: String,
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
/// - `switch`: an on-off choice, `value` `true` or `false`, `title` its name and `detail` the line under it.
/// - `times`: a booking page's weekly times, `times` holding the rows and what their pickers offer.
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
    /// For `times`: the weekly times with the choices their pickers offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<SheetTimes>,
}

/// The weekly times of a booking page's sheet (`times`): each row a day and the quarters of an hour it runs from and to,
/// `days` (in the person's week order), `starts` (the day's 96 quarters) and `ends` (those and the day's end) what each
/// picker offers; `add` and `remove` the buttons' words, `to`, `day` and `from` the labels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetTimes {
    pub days: Vec<SheetChoice>,
    pub starts: Vec<SheetChoice>,
    pub ends: Vec<SheetChoice>,
    pub rows: Vec<SheetTime>,
    pub add: String,
    pub remove: String,
    pub to: String,
    pub day: String,
    pub from: String,
}

/// A weekly time: the `value` of one of the field's `days`, `starts` and `ends`, and what a screen reader says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetTime {
    pub day: String,
    pub from: String,
    pub to: String,
    pub said: String,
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

/// Repeat's Custom… page (DESIGN.md, "The event's pane"; `cera_calendar::custom`): every word, every choice, which
/// rows show and the summary of the rule are the core's, made from what is chosen so far ([`RepeatChosen`]); the app
/// sends the whole choice back with each change and draws the page it is given.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatPage {
    pub title: String,
    pub chosen: RepeatChosen,
    /// "Every", with the most the interval may be for the frequency chosen and the frequencies' words.
    pub every: String,
    pub interval_max: u32,
    pub frequencies: Vec<SheetChoice>,
    /// The week's days for a weekly rule (shown where `frequency` is `weekly`): the start's day always on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<RepeatDay>,
    pub days_said: String,
    /// A monthly rule's day (shown where `frequency` is `monthly`).
    pub monthly_title: String,
    pub monthly: Vec<SheetChoice>,
    pub ends_title: String,
    pub ends: Vec<SheetChoice>,
    /// After how many times (shown where `ends` is `after`), at most `count_max`; until which day (where `on`).
    pub times_title: String,
    pub count_max: u32,
    pub until_title: String,
    /// The rule in words ("Every 2 weeks on Tuesday and Wednesday").
    pub words: String,
    pub done: String,
    pub cancel: String,
}

/// What Repeat's Custom… page has chosen: `frequency` (`daily`, `weekly`, `monthly`, `yearly`), every how many, the
/// days of a weekly rule (`MO` to `SU`), the monthly rule's day (`date`, `weekday`, `last-weekday`), and how it ends
/// (`never`, `after` `count` times, `on` the day `until`, `YYYY-MM-DD`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatChosen {
    pub frequency: String,
    pub interval: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<String>,
    pub monthly: String,
    pub ends: String,
    pub count: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub until: String,
}

/// A day of a weekly rule: its value (`MO`), its short words ("Mo"), its name ("Monday"), whether it is on, and
/// whether it is the day the event starts (always on: `said` says so).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatDay {
    pub value: String,
    pub short: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
}

/// The toolbar's Invitations (DESIGN.md, "Invitations"; `cera_core::calendar_invitations`): the invitations waiting
/// for the person's answer, from every account, half a year ahead, soonest first, each a row; `empty` said where none
/// wait.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitations {
    pub title: String,
    pub empty: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<InvitationRow>,
}

/// One invitation waiting: its occurrence's key (which the answers and Show Invitation in Mail name), its title, its
/// day and time, who sent it and to which calendar, what an update changed since the person last answered, the day it
/// is on (for the grid to show it), what a screen reader says, the three answers, and the row's other acts (Show
/// Invitation in Mail, Reply with a Note), each with its words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationRow {
    pub key: String,
    pub title: String,
    pub when: String,
    pub from: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<String>,
    /// What the invitation overlaps among the person's own events ("Overlaps “Standup” and “Lunch”"), from the store;
    /// none where nothing does, or the store has not that day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlaps: Option<String>,
    pub date: String,
    pub spoken: String,
    pub answers: Vec<PaneAct>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acts: Vec<PaneAct>,
    /// The row's tooltip: what choosing it does.
    pub tip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteField>,
    /// The sender's initials, for the picture beside the row in the Mac's Inbox (D-0081); empty where the invitation
    /// names no one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub initials: String,
    /// The organiser's own contact picture as the store keeps it (a JPEG of at most 180 pixels, base64), drawn in the
    /// initials' place; none where they are no contact of the person's or their card has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// Where a move key put an event until the keys rest, drawn as a ghost (DESIGN.md: "shown at once with a ghost"):
/// its key, all day, its first day and how many, its start and end in minutes into the first day, and its words
/// ("10:00 to 11:30 · 1.5 hours").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventGhost {
    pub key: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    pub date: String,
    #[serde(default)]
    pub days: u32,
    #[serde(default)]
    pub start: i32,
    #[serde(default)]
    pub end: i32,
    pub words: String,
}

/// The empty time chosen in the grid (DESIGN.md: a click chooses an hour, the arrows move it, Return makes an event
/// over it, Paste pastes there): its start and end as the wire writes times (all day: the days), and what the keys and
/// a screen reader say of it ("Chosen: Wednesday 30 December, 16:00 to 17:00").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenTime {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    pub start: String,
    pub end: String,
    pub spoken: String,
}

/// Share Calendar…'s sheet (DESIGN.md, "Calendars, Proton's extras"; `cera_core::calendar_share`, from the web
/// calendar's words): People (Proton users, each with what they may do and a remove button) and Links (each with Copy
/// Link, a label and Delete Link), and the fields that add one of each; or, on a free plan, the web calendar's upgrade
/// notice (`upgrade`) with Open in Browser. Every word is the core's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareSheet {
    pub session: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub open_in_browser: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link: String,
    /// Proton's refusal or the sheet's own, shown above the sections until the next change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<ShareSection>,
    pub close: String,
    /// What is said once Copy Link has put a link on the pasteboard.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub copied: String,
}

/// A section of Share Calendar…: its heading, the line under it, its rows, and the fields that add one (`fields`, in
/// order: a text field, a choice and the button, or the line that says the most is reached).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareSection {
    pub key: String,
    pub title: String,
    pub about: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<ShareRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<SheetField>,
    /// The button that adds what the fields say ("Share", "Create Link"), or none where the most is reached.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
}

/// A person or a link of Share Calendar…: its key, its words and the line under them, what they may do (`choices`,
/// `value` the one chosen, none where it cannot change) and the buttons (`acts`: `remove`, `copy`, `label`, `delete`),
/// each with its words; `confirm` the question a button asks first, where it asks one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareRow {
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub under: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<SheetChoice>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub choices_said: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acts: Vec<PaneAct>,
    /// The label's question (Add Label or Edit Label): its heading, the line under it, the field's words and the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LabelAsk>,
    /// Delete Link's question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<crate::messages::Question>,
    /// The link to copy.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link: String,
}

/// A link's label asked: its heading, the line under it, the field's words, the label now and the buttons' words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelAsk {
    pub title: String,
    pub about: String,
    pub placeholder: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    pub save: String,
    pub cancel: String,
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
