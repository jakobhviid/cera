//! The Calendar window's commands (ARCHITECTURE.md, "Commands, Go To and typed times"; `docs/shortcuts.md`,
//! "Calendar"): one table both apps read, each command's ID, the words people type for it, its keys on GNOME and on
//! the Mac, and its title as the window stands, so a row says what Enter does ("Next Week" in Week, "Next Month" in
//! Month). Go To lists what applies (rule 10); GNOME's accelerators come from the table.

use cera_calendar::view::View;

use crate::commands::Platform;
use crate::invitations::Answer;
use crate::goto::{Row, RowKind};

/// What the window shows, which the rows are decided over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context<'a> {
    pub view: View,
    /// Agenda takes Week's, Month's and Year's place (at most 700sp on GNOME).
    pub narrow: bool,
    /// Today is in the period shown.
    pub today_shown: bool,
    /// The sidebar is shown.
    pub sidebar: bool,
    /// The event's pane is shown (DESIGN.md, "The event's pane").
    pub pane: bool,
    /// How many calendars are hidden.
    pub hidden: usize,
    /// The title of the event selected, which the event's commands act on, if it can be changed.
    pub selected: Option<&'a str>,
    /// The event selected repeats, so deleting it asks which of its events first.
    pub selected_repeats: bool,
    /// The title of the event copied, which Paste makes again.
    pub copied: Option<&'a str>,
    /// What Undo puts back ("Move", "New Event").
    pub undo: Option<&'a str>,
    /// The event selected is an invitation to the person (not cancelled): its title and their answer so far, which
    /// the answers are offered against (rule 4, and rule 10: the answer given is left out).
    pub invited: Option<(&'a str, Option<Answer>)>,
    /// The title of the meeting Join Meeting joins: the event selected with a link, else the one whose Join is on
    /// offer now (from ten minutes before it starts, `crate::tray::join_open`).
    pub joinable: Option<&'a str>,
    /// Some account's plan has room for a booking page (`crate::booking::MayMake::Yes`).
    pub may_make_booking_page: bool,
    /// How many hours of the day the time grid shows, where the view has one (Day and Week); the zoom commands apply
    /// only then (`crate::calendar_zoom`).
    pub hours: Option<i32>,
    /// Whether Up Next shows in the sidebar (Preferences, Calendar: Show Up Next), where the window says (D-0072): the
    /// command is offered as what Enter does, "Show Up Next" or "Hide Up Next"; none, and it is not offered.
    pub up_next: Option<bool>,
    /// Whether this computer's reminders show in the window (D-0082), where the platform keeps any: New Reminder and
    /// Show or Hide Reminders are offered as what Enter does ("Show Reminders" or "Hide Reminders"); none, and neither is.
    pub reminders: Option<bool>,
}


/// A command as the table has it.
pub struct Definition {
    /// The ID's name, `cmd:<name>`, and the window's action.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub linux: &'static [&'static str],
    pub mac: Option<&'static str>,
    pub title: fn(&Context<'_>) -> Option<String>,
}

impl Definition {
    pub fn id(&self) -> String {
        format!("cmd:{}", self.name)
    }

    /// Its keys on GNOME for the keyboard's layout (`keymap`): the table's, or the layout's map's; the first is shown.
    pub fn linux_keys(&self) -> &'static [&'static str] {
        self.linux_keys_for(crate::keymap::current())
    }

    /// Its keys on GNOME for `layout`.
    pub fn linux_keys_for(&self, layout: crate::keymap::Layout) -> &'static [&'static str] {
        crate::keymap::linux_for(layout, crate::keymap::Table::Calendar, self.name, self.linux)
    }

    pub fn key(&self, platform: Platform) -> Option<String> {
        match platform {
            Platform::Linux => self.linux_keys().first().map(|key| (*key).to_owned()),
            Platform::Mac => self.mac.map(str::to_owned),
        }
    }

    /// A static title for the shortcuts dialog, where Go To's selection-dependent title is not available.
    pub fn shortcut_title(&self) -> Option<String> {
        let title = match self.name {
            "undo" => "Undo",
            "edit-event" => "Edit Event…",
            "get-info" => "Get Info",
            "duplicate-event" => "Duplicate Event",
            "copy-event" => "Copy Event",
            "paste-event" => "Paste Event",
            "delete-event" => "Delete Event…",
            "event-earlier" => "Move Event 15 Minutes Earlier",
            "event-later" => "Move Event 15 Minutes Later",
            "event-day-earlier" => "Move Event a Day Earlier",
            "event-day-later" => "Move Event a Day Later",
            "go-to-date" => "Go to Date…",
            "next" => "Next Period",
            "previous" => "Previous Period",
            "view-day" => "Day View",
            "view-week" => "Week View",
            "view-month" => "Month View",
            "view-year" => "Year View",
            "sidebar" => "Show or Hide Sidebar",
            "show-up-next" => "Show or Hide Up Next",
            "pane" => "Show or Hide Details",
            "join-meeting" => "Join Meeting",
            "zoom-in" => "Zoom In (Fewer Hours)",
            "zoom-out" => "Zoom Out (More Hours)",
            "zoom-reset" => "Reset Zoom",
            "next-view" => "Next View",
            "previous-view" => "Previous View",
            _ => return (self.title)(&Context::default()),
        };
        Some(title.to_owned())
    }
}

/// The view Ctrl+Page Down (`forward`) or Ctrl+Page Up shows after `view`, as GNOME Calendar steps them: Day, Week,
/// Month, Year and round; narrow, Week's place is Agenda's, so the keys go between Day and Agenda.
pub fn stepped_view(view: View, forward: bool) -> View {
    match (view, forward) {
        (View::Day, true) => View::Week,
        (View::Week, true) => View::Month,
        (View::Month, true) => View::Year,
        (View::Year | View::Agenda, true) => View::Day,
        (View::Day, false) => View::Year,
        (View::Week | View::Agenda, false) => View::Day,
        (View::Month, false) => View::Week,
        (View::Year, false) => View::Month,
    }
}

/// A view's name as the header's toggle says it; narrow, Agenda takes Week's, Month's and Year's place.
fn view_name(view: View, narrow: bool) -> &'static str {
    match view {
        View::Day => "Day",
        _ if narrow => "Agenda",
        View::Week => "Week",
        View::Month => "Month",
        View::Year => "Year",
        View::Agenda => "Agenda",
    }
}

/// A view's period in a title: "Next Week", "Previous Month".
pub fn period_word(view: View) -> &'static str {
    match view {
        View::Day => "Day",
        View::Week => "Week",
        View::Month | View::Agenda => "Month",
        View::Year => "Year",
    }
}

/// "Accept “Design review”", unless that is the answer given already.
fn answer_title(context: &Context<'_>, answer: Answer, verb: &str) -> Option<String> {
    let (title, given) = context.invited?;
    (given != Some(answer)).then(|| format!("{verb} {}", quoted(title)))
}

fn plain(title: &str) -> Option<String> {
    Some(title.to_owned())
}

/// The commands whose keys are the grid's, after a text field's own (Ctrl+C in a field copies its text): GNOME puts
/// them on the window's content rather than among the application's accelerators.
pub const GRID_KEYS: &[&str] = &[
    "undo",
    "copy-event",
    "paste-event",
    "duplicate-event",
    "delete-event",
    "event-earlier",
    "event-later",
    "event-day-earlier",
    "event-day-later",
];

fn quoted(title: &str) -> String {
    format!("“{title}”")
}

/// Every command, in the order `>` lists them before any is used.
pub const COMMANDS: &[Definition] = &[
    Definition {
        name: "new-event",
        aliases: &["add event", "create"],
        linux: &["<Control>n"],
        mac: Some("⌘N"),
        title: |_| plain("New Event"),
    },
    Definition {
        name: "new-reminder",
        aliases: &["add reminder", "create reminder", "task", "to do", "todo"],
        linux: &[],
        mac: None,
        // The + button's menu on the Mac and the main menu on GNOME have it; a key is not settled (D-0111).
        title: |context| context.reminders.map(|_| cera_calendar::reminders::words::NEW_REMINDER.to_owned()),
    },
    Definition {
        name: "show-reminders",
        aliases: &["reminders", "scheduled reminders", "tasks", "hide reminders"],
        linux: &[],
        mac: None,
        // The sidebar's Scheduled Reminders row as a command (D-0082): the row says what Enter does.
        title: |context| context.reminders.map(|on| if on { "Hide Reminders" } else { "Show Reminders" }.to_owned()),
    },
    Definition {
        name: "find-events",
        aliases: &["look for", "find event"],
        linux: &["<Control>f"],
        mac: Some("⌘F"),
        title: |_| plain("Search Events"),
    },
    Definition {
        name: "search-messages",
        aliases: &["search mail", "find mail", "messages"],
        linux: &["<Control><Shift>k"],
        mac: Some("⇧⌘K"),
        title: |_| plain("Search Mail"),
    },
    Definition {
        name: "undo",
        aliases: &["take back", "revert"],
        linux: &["<Control>z"],
        mac: Some("⌘Z"),
        title: |context| context.undo.map(|what| format!("Undo {what}")),
    },
    Definition {
        name: "edit-event",
        aliases: &["change event", "details", "form"],
        linux: &["<Control>e"],
        mac: Some("⌘E"),
        title: |context| context.selected.map(|title| format!("Edit {}…", quoted(title))),
    },
    Definition {
        name: "duplicate-event",
        aliases: &["copy of"],
        linux: &["<Control>d"],
        mac: Some("⌘D"),
        title: |context| context.selected.map(|title| format!("Duplicate {}", quoted(title))),
    },
    Definition {
        name: "copy-event",
        aliases: &[],
        linux: &["<Control>c"],
        mac: Some("⌘C"),
        title: |context| context.selected.map(|title| format!("Copy {}", quoted(title))),
    },
    Definition {
        name: "paste-event",
        aliases: &[],
        linux: &["<Control>v"],
        mac: Some("⌘V"),
        title: |context| context.copied.map(|title| format!("Paste {}", quoted(title))),
    },
    Definition {
        name: "delete-event",
        aliases: &["remove", "cancel event"],
        linux: &["Delete"],
        mac: Some("⌫"),
        title: |context| {
            let more = if context.selected_repeats { "…" } else { "" };
            context.selected.map(|title| format!("Delete {}{more}", quoted(title)))
        },
    },
    Definition {
        name: "event-earlier",
        aliases: &["sooner"],
        linux: &["<Alt><Shift>Up"],
        mac: Some("⌃⌥↑"),
        title: |context| context.selected.map(|title| format!("Move {} 15 Minutes Earlier", quoted(title))),
    },
    Definition {
        name: "event-later",
        aliases: &["postpone"],
        linux: &["<Alt><Shift>Down"],
        mac: Some("⌃⌥↓"),
        title: |context| context.selected.map(|title| format!("Move {} 15 Minutes Later", quoted(title))),
    },
    Definition {
        name: "event-day-earlier",
        aliases: &["day before"],
        linux: &["<Alt><Shift>Left"],
        mac: Some("⌃⌥←"),
        title: |context| context.selected.map(|title| format!("Move {} a Day Earlier", quoted(title))),
    },
    Definition {
        name: "event-day-later",
        aliases: &["day after"],
        linux: &["<Alt><Shift>Right"],
        mac: Some("⌃⌥→"),
        title: |context| context.selected.map(|title| format!("Move {} a Day Later", quoted(title))),
    },
    Definition {
        name: "accept-invitation",
        aliases: &["yes", "going", "attend"],
        linux: &[],
        mac: None,
        title: |context| answer_title(context, Answer::Yes, "Accept"),
    },
    Definition {
        name: "maybe-invitation",
        aliases: &["tentative", "perhaps"],
        linux: &[],
        mac: None,
        title: |context| answer_title(context, Answer::Maybe, "Maybe"),
    },
    Definition {
        name: "decline-invitation",
        aliases: &["no", "not going", "reject"],
        linux: &[],
        mac: None,
        title: |context| answer_title(context, Answer::No, "Decline"),
    },
    Definition {
        name: "show-invitation",
        aliases: &["invitation mail", "message"],
        linux: &[],
        mac: None,
        title: |context| context.invited.map(|_| "Show Invitation in Mail".to_owned()),
    },
    Definition {
        name: "join-meeting",
        aliases: &["meet", "call", "video", "conference"],
        linux: &["<Control>j"],
        mac: Some("⌘J"),
        title: |context| context.joinable.map(|title| format!("Join {}", quoted(title))),
    },
    Definition {
        name: "today",
        aliases: &["now", "this week"],
        linux: &["<Control>t"],
        mac: Some("⌘T"),
        title: |context| (!context.today_shown).then(|| "Today".to_owned()),
    },
    Definition {
        name: "go-to-date",
        aliases: &["date", "jump to", "show day"],
        linux: &["<Control><Shift>t"],
        mac: Some("⇧⌘T"),
        title: |_| plain("Go to Date…"),
    },
    Definition {
        name: "next",
        aliases: &["forward", "later"],
        linux: &["<Alt>Right"],
        mac: Some("⌘→"),
        title: |context| Some(format!("Next {}", period_word(context.view))),
    },
    Definition {
        name: "previous",
        aliases: &["back", "earlier"],
        linux: &["<Alt>Left"],
        mac: Some("⌘←"),
        title: |context| Some(format!("Previous {}", period_word(context.view))),
    },
    Definition {
        name: "view-day",
        aliases: &["one day"],
        linux: &["<Control>1"],
        mac: Some("⌘1"),
        title: |context| (context.view != View::Day).then(|| "Day View".to_owned()),
    },
    Definition {
        name: "view-week",
        aliases: &["seven days", "list"],
        linux: &["<Control>2"],
        mac: Some("⌘2"),
        // Narrow, Week is the agenda's place.
        title: |context| match (context.narrow, context.view) {
            (true, View::Agenda) | (false, View::Week) => None,
            (true, _) => plain("Agenda View"),
            (false, _) => plain("Week View"),
        },
    },
    Definition {
        name: "view-month",
        aliases: &["calendar month"],
        linux: &["<Control>3"],
        mac: Some("⌘3"),
        title: |context| (!context.narrow && context.view != View::Month).then(|| "Month View".to_owned()),
    },
    Definition {
        name: "view-year",
        aliases: &["twelve months", "whole year"],
        linux: &["<Control>4"],
        mac: Some("⌘4"),
        title: |context| (!context.narrow && context.view != View::Year).then(|| "Year View".to_owned()),
    },
    Definition {
        name: "zoom-in",
        aliases: &["fewer hours", "bigger", "larger", "closer", "hour height", "zoom hours"],
        linux: &["<Control>plus", "<Control>equal"],
        mac: Some("⌃⌘+"),
        title: |context| {
            let now = context.hours?;
            let next = crate::calendar_zoom::zoom_in(now);
            (next != now).then(|| format!("Zoom In to {}", crate::calendar_zoom::hours_words(next)))
        },
    },
    Definition {
        name: "zoom-out",
        aliases: &["more hours", "smaller", "whole day", "further", "hour height", "zoom hours"],
        linux: &["<Control>minus"],
        mac: Some("⌃⌘−"),
        title: |context| {
            let now = context.hours?;
            let next = crate::calendar_zoom::zoom_out(now);
            (next != now).then(|| format!("Zoom Out to {}", crate::calendar_zoom::hours_words(next)))
        },
    },
    Definition {
        name: "zoom-reset",
        aliases: &["actual size", "default zoom", "normal size", "hour height", "zoom hours"],
        linux: &["<Control>0"],
        mac: Some("⌃⌘0"),
        title: |context| {
            let now = context.hours?;
            let default = crate::calendar_zoom::DEFAULT_HOURS;
            (now != default).then(|| format!("Reset Zoom to {}", crate::calendar_zoom::hours_words(default)))
        },
    },
    Definition {
        name: "next-view",
        aliases: &["other view", "switch view"],
        linux: &["<Control>Page_Down"],
        mac: None,
        title: |context| Some(format!("Next View: {}", view_name(stepped_view(context.view, true), context.narrow))),
    },
    Definition {
        name: "previous-view",
        aliases: &["other view", "switch view"],
        linux: &["<Control>Page_Up"],
        mac: None,
        title: |context| Some(format!("Previous View: {}", view_name(stepped_view(context.view, false), context.narrow))),
    },
    Definition {
        name: "sidebar",
        aliases: &["calendars", "mini month"],
        linux: &["F9"],
        mac: Some("⌃⌘S"),
        title: |context| plain(if context.sidebar { "Hide Sidebar" } else { "Show Sidebar" }),
    },
    Definition {
        name: "show-up-next",
        aliases: &["up next", "meetings today", "todays meetings"],
        linux: &[],
        mac: None,
        // The View menu's entry on GNOME (the main menu's) and Go To's row, beside Preferences' and Settings' switch (D-0072).
        title: |context| context.up_next.map(|on| if on { "Hide Up Next" } else { "Show Up Next" }.to_owned()),
    },
    Definition {
        name: "pane",
        aliases: &["details", "inspector", "event pane", "info"],
        linux: &["<Control><Alt>i"],
        // GNOME's pane; the Mac has none, an event's popover holding all of it (D-0040).
        mac: None,
        title: |context| plain(if context.pane { "Hide Details" } else { "Show Details" }),
    },
    Definition {
        name: "get-info",
        aliases: &["calendar settings", "properties"],
        linux: &[],
        mac: Some("⌘I"),
        // The Mac's Event menu names it (Get Info: the event selected's popover, else the calendar chosen's Calendar
        // Settings); Go To has the event's rows and each calendar's "Calendar Settings for …", so lists none of its own.
        title: |_| None,
    },
    Definition {
        name: "show-all-calendars",
        aliases: &["every calendar"],
        linux: &[],
        mac: None,
        title: |context| (context.hidden > 0).then(|| "Show All Calendars".to_owned()),
    },
    Definition {
        name: "new-calendar",
        aliases: &["add calendar", "create calendar"],
        linux: &["<Control><Shift>n"],
        mac: Some("⇧⌘N"),
        title: |_| plain("New Calendar…"),
    },
    Definition {
        name: "subscribe-calendar",
        aliases: &["add calendar from url", "webcal", "ics address", "feed"],
        linux: &["<Control><Alt>s"],
        mac: Some("⌥⌘S"),
        title: |_| plain("Subscribe to Calendar…"),
    },
    Definition {
        name: "add-holidays",
        aliases: &["public holidays", "bank holidays", "holiday calendar"],
        linux: &[],
        mac: None,
        title: |_| plain("Add Holidays…"),
    },
    Definition {
        name: "new-booking-page",
        aliases: &["booking link", "scheduling", "appointments", "availability"],
        linux: &[],
        mac: None,
        title: |context| context.may_make_booking_page.then(|| "New Booking Page…".to_owned()),
    },
    Definition {
        name: "import-events",
        aliases: &["import calendar", "ics", "open file", "load events"],
        linux: &["<Control>o"],
        mac: Some("⌘O"),
        title: |_| plain("Import…"),
    },
    Definition {
        name: "mail-window",
        aliases: &["inbox", "messages"],
        linux: &["<Control><Alt>1"],
        mac: Some("⌥⌘1"),
        title: |_| plain("Go to Mail"),
    },
    Definition {
        name: "refresh",
        aliases: &["reload", "sync", "fetch or check for new mail"],
        linux: &["<Control><Alt>r"],
        mac: Some("⌥⌘R"),
        title: |_| plain("Refresh"),
    },
    Definition {
        name: "contacts-window",
        aliases: &["people", "address book"],
        linux: &["<Control><Alt>3"],
        mac: Some("⌥⌘3"),
        title: |_| plain("Go to Contacts"),
    },
    Definition { name: "about", aliases: &[], linux: &[], mac: None, title: |_| plain("About Cera") },
];

/// Go To's command rows in the Calendar window as `context` stands, in the table's order: only those that apply.
pub fn rows(platform: Platform, context: &Context) -> Vec<Row> {
    COMMANDS
        .iter()
        .filter_map(|definition| {
            let title = (definition.title)(context)?;
            let row = Row::new(definition.id(), RowKind::Command, title).aliases(definition.aliases.iter().copied()).key(definition.key(platform));
            // Go to Date… opens Go To's date mode in its place (rule 2's "›").
            Some(if definition.name == "go-to-date" { row.opens() } else { row })
        })
        .collect()
}

/// **The Calendar window's rows read from the text typed, in their order** (rules 8, 9 and 11, question 4): the date
/// row (`date`, [`date_row`]) before the creation row ("New Event “…”", `new_event`), then "Search Mail for “…”" with the
/// mail search's key (`mail_key`) and last "Search Events for “…”" with Ctrl+F's (`events_key`). The window's level
/// sets no search row of its own: these are its last rows. Both apps put them under the ranked rows in this order.
/// A day or a week typed alone has no title to make an event with: the date row is its one reading, and no New Event
/// row says "New Event" of a day it names without the year (2026-12-30: "5 march" showed both).
pub fn typed_rows(typed: &str, date: Option<Row>, new_event: Option<Row>, mail_key: Option<String>, events_key: Option<String>) -> Vec<Row> {
    let new_event = new_event.filter(|_| date.is_none());
    date.into_iter().chain(new_event).chain(crate::goto::search_row(typed, mail_key)).chain(search_events_row(typed, events_key)).collect()
}

// Going to a date -------------------------------------------------------------------------------------------------

/// Go To's date mode (Ctrl+Shift+T, ⇧⌘T, and Go to Date…'s "›"), as Ctrl+Shift+K is its message mode: the same field,
/// whose one row is the date the text reads as ([`date_row`]).
pub const DATE_MODE_TITLE: &str = "Go to Date";
pub const DATE_MODE_PLACEHOLDER: &str = "Type a date: 5 March, next Friday, week 12";

/// A day as the date row says it: "Friday 5 March 2027", the year only where it is not this one (`today`'s).
fn day_words(date: jiff::civil::Date, today: jiff::civil::Date) -> String {
    if date.year() == today.year() { date.strftime("%A %-d %B").to_string() } else { date.strftime("%A %-d %B %Y").to_string() }
}

/// **Go To's date row** (the calendar review's finding 10, rule 8): text that reads as a day alone gives "Show Friday 5
/// March 2027" over "Week, in this window" (the view shown, `shown`), and Enter shows that day there; a week ("week
/// 12") gives "Show Week 12" over its days ("22 to 28 March 2027, in Week"), and Enter shows it in Week. The row says
/// exactly where Enter goes; text that reads as no date gives no row (`cera_calendar::quick::date_alone`). Its ID is
/// `date:` and the day, `date-week:` and the week's Monday.
pub fn date_row(typed: cera_calendar::quick::Typed, shown: View, today: jiff::civil::Date, week_start: jiff::civil::Weekday, week_days: i64) -> Row {
    use cera_calendar::quick::Typed;
    match typed {
        Typed::Day(date) => Row::new(format!("date:{date}"), RowKind::Command, format!("Show {}", day_words(date, today)))
            .detail(Some(format!("{}, in this window", view_name(shown, false)))),
        Typed::Week { monday, number } => {
            let week = cera_calendar::view::Period::new(View::Week, monday, week_start, week_days);
            let (first, last) = (week.first, week.last());
            let days = if first.month() == last.month() {
                format!("{} to {} {}", first.day(), last.day(), last.strftime("%B %Y"))
            } else if first.year() == last.year() {
                format!("{} to {} {}", first.strftime("%-d %B"), last.strftime("%-d %B"), last.year())
            } else {
                format!("{} to {}", first.strftime("%-d %B %Y"), last.strftime("%-d %B %Y"))
            };
            Row::new(format!("date-week:{monday}"), RowKind::Command, format!("Show Week {number}")).detail(Some(format!("{days}, in Week")))
        }
    }
}

/// **Go To's date mode** (Ctrl+Shift+T, ⇧⌘T): the field asks for a date, and what is typed is read as a time field reads
/// it with a day wanted (`cera_calendar::typed::read_days`, docs/design/typed-times.md, "What else uses it"): `14` is
/// the 14th, `mar` March, `3/4` both ways round as two rows, half-typed and misspelt words are read, a day gone is
/// still a day. Each reading is a row saying exactly where Enter goes ([`date_row`]), up to four; for text read as
/// nothing, no row and the dim line. `how` is how the person writes ([`crate::times::Writing`]), `now` in the
/// window's zone.
pub fn date_mode_rows(text: &str, now: &jiff::Zoned, writing: crate::times::Writing, shown: View, week_days: i64) -> (Vec<Row>, Option<String>) {
    use cera_calendar::quick::Typed;
    use cera_calendar::typed::{self, Field, How};
    let how = How {
        now,
        twelve_hour: writing.twelve_hour,
        day_first: writing.day_first,
        week_start: writing.week_start,
        field: Field::Time,
        hour: jiff::civil::Time::midnight(),
        soonest: 0,
    };
    let read = typed::read_days(text, &how);
    let today = now.date();
    let mut rows: Vec<Row> = Vec::new();
    for reading in &read.readings {
        let typed = match reading.week {
            Some(number) => Typed::Week { monday: reading.at.date(), number },
            None => Typed::Day(reading.at.date()),
        };
        let row = date_row(typed, shown, today, writing.week_start, week_days);
        if !rows.iter().any(|known| known.id == row.id) {
            rows.push(row);
        }
    }
    let line = if rows.is_empty() { read.unread.map(date_unread_line) } else { None };
    (rows, line)
}

/// The dim line under the date mode's field for text that gives no row.
pub fn date_unread_line(unread: cera_calendar::typed::Unread) -> String {
    match unread {
        cera_calendar::typed::Unread::Nothing => "Not read as a date. Try “5 March”, “next friday” or “week 12”.".to_owned(),
        other => crate::times::unread_line(other),
    }
}

/// Where Enter on a date row goes: the day, and the view it is shown in (Week for a week; else the view shown).
pub fn date_of_row(id: &str) -> Option<(jiff::civil::Date, Option<View>)> {
    if let Some(day) = id.strip_prefix("date:") {
        return Some((day.parse().ok()?, None));
    }
    Some((id.strip_prefix("date-week:")?.parse().ok()?, Some(View::Week)))
}

/// **The Calendar window's search row** (the calendar review's question 4, maintainer, 2026-12-30): Go To's last row
/// there is "Search Events for “lunch”" with Ctrl+F's key (`key`), which shows the events found, "Search Mail for
/// “lunch”" (`goto::search_row`) just before it; the rows stay as in every other window otherwise. None for nothing
/// typed. Its ID is `search-events:`.
pub fn search_events_row(typed: &str, key: Option<String>) -> Option<Row> {
    let words = typed.trim();
    (!words.is_empty()).then(|| Row::new("search-events:", RowKind::Search, format!("Search Events for “{words}”")).key(key))
}

/// The definition named `name`.
pub fn definition(name: &str) -> Option<&'static Definition> {
    COMMANDS.iter().find(|definition| definition.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(context: &Context) -> Vec<String> {
        rows(Platform::Linux, context).into_iter().map(|row| row.title).collect()
    }

    /// The date row says the day and where it shows, the year only where it is not this one; a week its days and
    /// Week; and Enter goes where it says.
    #[test]
    fn the_date_row_says_where_enter_goes() {
        use cera_calendar::quick::Typed;
        use jiff::civil::{Weekday, date};
        let today = date(2026, 12, 30);
        let row = date_row(Typed::Day(date(2027, 3, 5)), View::Week, today, Weekday::Monday, 7);
        assert_eq!((row.title.as_str(), row.detail.as_deref()), ("Show Friday 5 March 2027", Some("Week, in this window")));
        assert_eq!(date_of_row(&row.id), Some((date(2027, 3, 5), None)), "in the view shown");
        let row = date_row(Typed::Day(date(2026, 12, 31)), View::Month, today, Weekday::Monday, 7);
        assert_eq!((row.title.as_str(), row.detail.as_deref()), ("Show Thursday 31 December", Some("Month, in this window")));
        let week = date_row(Typed::Week { monday: date(2027, 3, 22), number: 12 }, View::Month, today, Weekday::Monday, 7);
        assert_eq!((week.title.as_str(), week.detail.as_deref()), ("Show Week 12", Some("22 to 28 March 2027, in Week")));
        assert_eq!(date_of_row(&week.id), Some((date(2027, 3, 22), Some(View::Week))));
        // A Sunday week holding the ISO week's Monday, across a month's end.
        let sunday = date_row(Typed::Week { monday: date(2027, 3, 1), number: 9 }, View::Week, today, Weekday::Sunday, 7);
        assert_eq!(sunday.detail.as_deref(), Some("28 February to 6 March 2027, in Week"));
        assert_eq!(date_of_row("cmd:today"), None);
        let typed: Vec<String> = typed_rows("5 march", Some(row), Some(Row::new("new:event", RowKind::New, "New Event “New Event”")), None, None)
            .into_iter()
            .map(|row| row.title)
            .collect();
        assert_eq!(typed, ["Show Thursday 31 December", "Search Mail for “5 march”", "Search Events for “5 march”"], "a date alone has no title to make an event with; Search Events last");
        let titled: Vec<String> = typed_rows("lunch 5 march", None, Some(Row::new("new:event", RowKind::New, "New Event “lunch”")), None, None).into_iter().map(|row| row.title).collect();
        assert_eq!(titled, ["New Event “lunch”", "Search Mail for “lunch 5 march”", "Search Events for “lunch 5 march”"], "an event with a title keeps its row");
        assert_eq!(search_events_row(" lunch ", Some("<Control>f".into())).map(|row| row.title), Some("Search Events for “lunch”".to_owned()));
        assert_eq!(search_events_row("  ", None), None);
        let go = rows(Platform::Linux, &Context::default()).into_iter().find(|row| row.id == "cmd:go-to-date").expect("Go to Date…");
        assert!(go.opens, "it opens the date mode in Go To's place");
        assert_eq!(go.key.as_deref(), Some("<Control><Shift>t"));
    }

    /// The date mode reads as a time field does, with a day wanted: each reading a row saying where Enter goes, the
    /// locale's order of `3/4` first, a day gone still a day, and the dim line for text read as nothing.
    #[test]
    fn the_date_mode_gives_each_reading_a_row_and_a_line_for_none() {
        use crate::times::Writing;
        let now: jiff::Zoned = "2026-12-30T15:00:00+01:00[Europe/Copenhagen]".parse().expect("now");
        let titles = |text: &str| -> (Vec<String>, Option<String>) {
            let (rows, line) = date_mode_rows(text, &now, Writing::default(), View::Week, 7);
            (rows.into_iter().map(|row| format!("{} · {}", row.title, row.detail.unwrap_or_default())).collect(), line)
        };
        assert_eq!(titles("14").0, ["Show Thursday 14 January 2027 · Week, in this window"], "the 14th, a year on as it is another year");
        assert_eq!(titles("mar").0, ["Show Monday 1 March 2027 · Week, in this window"], "a month alone");
        assert_eq!(titles("3/4").0, ["Show Saturday 3 April 2027 · Week, in this window", "Show Thursday 4 March 2027 · Week, in this window"]);
        assert_eq!(titles("yesterday").0, ["Show Tuesday 29 December · Week, in this window"], "a day gone is still a day");
        assert_eq!(titles("week 2").0, ["Show Week 2 · 11 to 17 January 2027, in Week"]);
        assert_eq!(titles("5 days").0.len(), 1, "two hours of one day are one row");
        assert_eq!(titles("call friday"), (Vec::new(), Some("Not read as a date. Try “5 March”, “next friday” or “week 12”.".to_owned())));
        assert_eq!(titles("31/2").1.as_deref(), Some("31 February is not a date."));
        assert_eq!(titles(""), (Vec::new(), None), "nothing typed, nothing said");
        let sunday = Writing { week_start: jiff::civil::Weekday::Sunday, ..Writing::default() };
        let (week, _) = date_mode_rows("week 2", &now, sunday, View::Week, 7);
        assert_eq!(week[0].detail.as_deref(), Some("10 to 16 January 2027, in Week"));
    }

    #[test]
    fn rows_say_what_enter_does_as_the_window_stands() {
        let week = Context { view: View::Week, narrow: false, today_shown: true, sidebar: true, hidden: 0, ..Context::default() };
        let shown = titles(&week);
        for absent in ["Undo", "Edit", "Duplicate", "Copy", "Paste", "Delete", "Move"] {
            assert!(!shown.iter().any(|title| title.starts_with(absent)), "{absent}: nothing to act on");
        }
        assert!(shown.contains(&"New Event".to_owned()) && shown.contains(&"Search Events".to_owned()));
        let selected = titles(&Context { selected: Some("Standup"), selected_repeats: true, copied: Some("Lunch"), undo: Some("Move"), ..week });
        for present in ["Undo Move", "Edit “Standup”…", "Duplicate “Standup”", "Copy “Standup”", "Paste “Lunch”", "Delete “Standup”…", "Move “Standup” a Day Later"] {
            assert!(selected.contains(&present.to_owned()), "{present}");
        }
        let one_off = titles(&Context { selected: Some("Lunch"), ..week });
        assert!(one_off.contains(&"Delete “Lunch”".to_owned()), "a one-off asks nothing, so no ellipsis");
        assert!(GRID_KEYS.iter().all(|name| definition(name).is_some()));
        assert!(shown.contains(&"Next Week".to_owned()) && shown.contains(&"Previous Week".to_owned()));
        for absent in ["Today", "Week View", "Agenda View", "Show All Calendars", "Show Sidebar"] {
            assert!(!shown.contains(&absent.to_owned()), "{absent} would do nothing");
        }
        assert!(shown.contains(&"Hide Sidebar".to_owned()));
        assert!(shown.contains(&"Year View".to_owned()), "Year is one key from Week");
        let year = titles(&Context { view: View::Year, ..week });
        assert!(year.contains(&"Next Year".to_owned()) && !year.contains(&"Year View".to_owned()));
        let month = titles(&Context { view: View::Month, today_shown: false, hidden: 2, ..week });
        for present in ["Next Month", "Today", "Week View", "Day View", "Show All Calendars"] {
            assert!(month.contains(&present.to_owned()), "{present}");
        }
        let narrow = titles(&Context { view: View::Day, narrow: true, ..week });
        assert!(narrow.contains(&"Agenda View".to_owned()) && !narrow.contains(&"Month View".to_owned()));
        assert!(!narrow.contains(&"Year View".to_owned()), "narrow, Agenda takes Year's place too");
        assert_eq!(definition("view-week").and_then(|week| week.key(Platform::Linux)).as_deref(), Some("<Control>2"));
        let invited = titles(&Context { invited: Some(("Review", Some(Answer::Maybe))), ..week });
        assert!(invited.contains(&"Accept “Review”".to_owned()) && invited.contains(&"Decline “Review”".to_owned()));
        assert!(!invited.iter().any(|title| title.starts_with("Maybe")), "the answer given is left out");
        assert!(invited.contains(&"Show Invitation in Mail".to_owned()));
        assert!(!shown.iter().any(|title| title.starts_with("Accept") || title.starts_with("Show Invitation")), "not invited");
        assert!(!shown.iter().any(|title| title.starts_with("Join") || title.starts_with("New Booking")), "nothing to join, no room");
        let joining = titles(&Context { joinable: Some("Standup"), may_make_booking_page: true, ..week });
        assert!(joining.contains(&"Join “Standup”".to_owned()) && joining.contains(&"New Booking Page…".to_owned()));
        assert_eq!(definition("join-meeting").and_then(|join| join.key(Platform::Mac)).as_deref(), Some("⌘J"));
        let names: std::collections::HashSet<&str> = COMMANDS.iter().map(|definition| definition.name).collect();
        assert_eq!(names.len(), COMMANDS.len());
        assert!(shown.contains(&"Next View: Month".to_owned()) && shown.contains(&"Previous View: Day".to_owned()));
        assert!(narrow.contains(&"Next View: Agenda".to_owned()), "narrow, Week's place is Agenda's");
        assert!(shown.contains(&"Import…".to_owned()));
    }

    /// The Up Next row says what Enter does, by the setting now, and is there only where the window says it (D-0072).
    #[test]
    fn the_up_next_row_says_show_or_hide_by_the_setting() {
        let off = titles(&Context { up_next: Some(false), ..Context::default() });
        assert!(off.contains(&"Show Up Next".to_owned()) && !off.contains(&"Hide Up Next".to_owned()));
        let on = titles(&Context { up_next: Some(true), ..Context::default() });
        assert!(on.contains(&"Hide Up Next".to_owned()) && !on.contains(&"Show Up Next".to_owned()));
        assert!(!titles(&Context::default()).iter().any(|title| title.contains("Up Next")), "a window that does not say has no row");
    }

    /// New Reminder and Show or Hide Reminders are there only where the platform keeps reminders, and the second says
    /// what Enter does by whether they show (D-0082); neither has a key, nor a checkbox or a modifier (Go To's test).
    #[test]
    fn the_reminders_rows_say_what_enter_does_and_are_there_only_where_reminders_are() {
        let off = titles(&Context { reminders: Some(false), ..Context::default() });
        assert!(off.contains(&"New Reminder".to_owned()) && off.contains(&"Show Reminders".to_owned()) && !off.contains(&"Hide Reminders".to_owned()));
        let on = titles(&Context { reminders: Some(true), ..Context::default() });
        assert!(on.contains(&"New Reminder".to_owned()) && on.contains(&"Hide Reminders".to_owned()) && !on.contains(&"Show Reminders".to_owned()));
        let none = titles(&Context::default());
        assert!(!none.iter().any(|title| title.contains("Reminder")), "where the platform keeps none, no row");
        for name in ["new-reminder", "show-reminders"] {
            let definition = definition(name).expect("a command");
            assert!(definition.linux.is_empty() && definition.mac.is_none(), "{name} has no key");
        }
    }

    #[test]
    fn the_zoom_rows_say_the_hours_they_give_and_only_where_a_time_grid_is() {
        let week = Context { view: View::Week, hours: Some(12), ..Context::default() };
        let shown = titles(&week);
        for present in ["Zoom In to 10 Hours", "Zoom Out to 16 Hours"] {
            assert!(shown.contains(&present.to_owned()), "{present}");
        }
        assert!(!shown.iter().any(|title| title.starts_with("Reset Zoom")), "the default is shown already");
        let eight = titles(&Context { hours: Some(8), ..week });
        assert!(eight.contains(&"Reset Zoom to 12 Hours".to_owned()));
        let whole = titles(&Context { hours: Some(24), ..week });
        assert!(!whole.iter().any(|title| title.starts_with("Zoom Out")), "nothing further out");
        let wide = titles(&Context { hours: Some(20), ..week });
        assert!(wide.contains(&"Zoom Out to the Whole Day".to_owned()));
        let closest = titles(&Context { hours: Some(4), ..week });
        assert!(!closest.iter().any(|title| title.starts_with("Zoom In")), "nothing closer");
        let month = titles(&Context { view: View::Month, hours: None, ..week });
        assert!(!month.iter().any(|title| title.contains("Zoom")), "Month has no hours");
        let keys: Vec<_> = ["zoom-in", "zoom-out", "zoom-reset"].iter().map(|name| definition(name).expect("a zoom command").linux).collect();
        assert_eq!(keys, [&["<Control>plus", "<Control>equal"][..], &["<Control>minus"][..], &["<Control>0"][..]]);
    }

    #[test]
    fn the_views_step_round_as_gnome_calendar_steps_them() {
        let mut view = View::Day;
        let mut seen = Vec::new();
        for _ in 0..4 {
            view = stepped_view(view, true);
            seen.push(view);
        }
        assert_eq!(seen, [View::Week, View::Month, View::Year, View::Day]);
        for view in [View::Day, View::Week, View::Month, View::Year] {
            assert_eq!(stepped_view(stepped_view(view, true), false), view, "{view:?} back again");
        }
        assert_eq!(stepped_view(View::Agenda, true), View::Day);
        assert_eq!(stepped_view(View::Agenda, false), View::Day);
    }

    /// Every key once in the window, none a single letter (DESIGN.md, "Keyboard shortcuts").
    #[test]
    fn each_key_is_one_commands_and_none_is_a_single_letter() {
        let mut keys: Vec<&str> = COMMANDS.iter().flat_map(|definition| definition.linux.iter().copied()).collect();
        assert!(keys.iter().all(|key| !crate::keymap::is_single_letter(key)));
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count, "a key once");
    }
}
