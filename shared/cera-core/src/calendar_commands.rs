//! The Calendar window's commands (ARCHITECTURE.md, "Commands, Go To and typed times"; `docs/shortcuts.md`,
//! "Calendar"): one table both apps read, each command's ID, the words people type for it, its keys on GNOME and on
//! the Mac, and its title as the window stands, so a row says what Enter does ("Next Week" in Week, "Next Month" in
//! Month). Go To lists what applies (rule 10); GNOME's accelerators come from the table.

use cera_calendar::view::View;

use crate::commands::Platform;
use crate::goto::{Row, RowKind};

/// What the window shows, which the rows are decided over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub view: View,
    /// Agenda takes Week's and Month's place (at most 700sp on GNOME).
    pub narrow: bool,
    /// Today is in the period shown.
    pub today_shown: bool,
    /// The sidebar is shown.
    pub sidebar: bool,
    /// How many calendars are hidden.
    pub hidden: usize,
}

/// A command as the table has it.
pub struct Definition {
    /// The ID's name, `cmd:<name>`, and the window's action.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub linux: &'static [&'static str],
    pub mac: Option<&'static str>,
    pub title: fn(&Context) -> Option<String>,
}

impl Definition {
    pub fn id(&self) -> String {
        format!("cmd:{}", self.name)
    }

    pub fn key(&self, platform: Platform) -> Option<String> {
        match platform {
            Platform::Linux => self.linux.first().map(|key| (*key).to_owned()),
            Platform::Mac => self.mac.map(str::to_owned),
        }
    }
}

fn period_word(view: View) -> &'static str {
    match view {
        View::Day => "Day",
        View::Week => "Week",
        View::Month | View::Agenda => "Month",
    }
}

fn plain(title: &str) -> Option<String> {
    Some(title.to_owned())
}

/// Every command, in the order `>` lists them before any is used.
pub const COMMANDS: &[Definition] = &[
    Definition {
        name: "today",
        aliases: &["now", "this week"],
        linux: &["<Control>t"],
        mac: Some("⌘T"),
        title: |context| (!context.today_shown).then(|| "Today".to_owned()),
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
        name: "sidebar",
        aliases: &["calendars", "mini month"],
        linux: &["F9"],
        mac: Some("⌃⌘S"),
        title: |context| plain(if context.sidebar { "Hide Sidebar" } else { "Show Sidebar" }),
    },
    Definition {
        name: "show-all-calendars",
        aliases: &["every calendar"],
        linux: &[],
        mac: None,
        title: |context| (context.hidden > 0).then(|| "Show All Calendars".to_owned()),
    },
    Definition {
        name: "mail-window",
        aliases: &["inbox", "messages"],
        linux: &["<Control><Alt>1"],
        mac: Some("⌥⌘1"),
        title: |_| plain("Go to Mail"),
    },
    Definition { name: "about", aliases: &[], linux: &[], mac: None, title: |_| plain("About Cera") },
];

/// Go To's command rows in the Calendar window as `context` stands, in the table's order: only those that apply.
pub fn rows(platform: Platform, context: &Context) -> Vec<Row> {
    COMMANDS
        .iter()
        .filter_map(|definition| {
            let title = (definition.title)(context)?;
            Some(Row::new(definition.id(), RowKind::Command, title).aliases(definition.aliases.iter().copied()).key(definition.key(platform)))
        })
        .collect()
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

    #[test]
    fn rows_say_what_enter_does_as_the_window_stands() {
        let week = Context { view: View::Week, narrow: false, today_shown: true, sidebar: true, hidden: 0 };
        let shown = titles(&week);
        assert!(shown.contains(&"Next Week".to_owned()) && shown.contains(&"Previous Week".to_owned()));
        for absent in ["Today", "Week View", "Agenda View", "Show All Calendars", "Show Sidebar"] {
            assert!(!shown.contains(&absent.to_owned()), "{absent} would do nothing");
        }
        assert!(shown.contains(&"Hide Sidebar".to_owned()));
        let month = titles(&Context { view: View::Month, today_shown: false, hidden: 2, ..week });
        for present in ["Next Month", "Today", "Week View", "Day View", "Show All Calendars"] {
            assert!(month.contains(&present.to_owned()), "{present}");
        }
        let narrow = titles(&Context { view: View::Day, narrow: true, ..week });
        assert!(narrow.contains(&"Agenda View".to_owned()) && !narrow.contains(&"Month View".to_owned()));
        assert_eq!(definition("view-week").and_then(|week| week.key(Platform::Linux)).as_deref(), Some("<Control>2"));
        let names: std::collections::HashSet<&str> = COMMANDS.iter().map(|definition| definition.name).collect();
        assert_eq!(names.len(), COMMANDS.len());
    }
}
