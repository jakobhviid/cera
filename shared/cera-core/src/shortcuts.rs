//! The plain data for the GNOME keyboard shortcuts dialog.
//!
//! Go To's command titles can depend on the current selection. The dialog has one static list per window, so the
//! Calendar and Contacts tables provide static titles for their selection-dependent commands here. App-wide commands
//! are kept in [`APP_COMMANDS`] and appear once in every window's `General` section.

use crate::commands::CommandPlace;
use crate::{calendar_commands, composer_commands, contacts_commands, commands};
use CommandPlace::{HeaderBar, Key, Menu};

/// The accelerator for the window's shortcuts dialog.
pub const SHORTCUTS_KEY: &str = "<Control>question";

/// A window whose own commands belong in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Mail,
    Calendar,
    Contacts,
    Composer,
}

/// One command and all of its GNOME accelerators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutRow {
    pub name: &'static str,
    pub title: String,
    pub accelerators: Vec<String>,
}

/// A titled group of rows, in the order the command table lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutSection {
    pub title: &'static str,
    pub rows: Vec<ShortcutRow>,
}

/// An application-wide command and the action its accelerator belongs to.
pub struct AppCommand {
    pub name: &'static str,
    pub title: &'static str,
    pub action: &'static str,
    pub linux: &'static [&'static str],
    pub places: &'static [CommandPlace],
}

/// The keys registered by the application, plus the window-local shortcuts dialog's key.
pub const APP_COMMANDS: &[AppCommand] = &[
    AppCommand {
        name: "mail-window",
        title: "Go to Mail",
        action: "app.mail",
        linux: &["<Control><Alt>1"],
        places: &[Menu, Key],
    },
    AppCommand {
        name: "calendar-window",
        title: "Go to Calendar",
        action: "app.calendar",
        linux: &["<Control><Alt>2"],
        places: &[Menu, Key],
    },
    AppCommand {
        name: "contacts-window",
        title: "Go to Contacts",
        action: "app.contacts",
        linux: &["<Control><Alt>3"],
        places: &[Menu, Key],
    },
    AppCommand {
        name: "show-shortcuts",
        title: "Keyboard Shortcuts",
        action: "win.show-shortcuts",
        linux: &[SHORTCUTS_KEY],
        places: &[Menu, Key],
    },
    AppCommand {
        name: "close-window",
        title: "Close Window",
        action: "window.close",
        linux: &["<Control>w"],
        places: &[HeaderBar, Key],
    },
    AppCommand {
        name: "quit",
        title: "Quit Cera",
        action: "app.quit",
        linux: &["<Control>q"],
        places: &[Menu, Key],
    },
];

trait ShortcutCommand {
    fn name(&self) -> &'static str;
    fn linux(&self) -> &'static [&'static str];
    fn shortcut_title(&self) -> Option<String>;
}

impl ShortcutCommand for commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self) -> &'static [&'static str] {
        self.linux
    }

    fn shortcut_title(&self) -> Option<String> {
        Some(self.title.to_owned())
    }
}

impl ShortcutCommand for calendar_commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self) -> &'static [&'static str] {
        self.linux
    }

    fn shortcut_title(&self) -> Option<String> {
        self.shortcut_title()
    }
}

impl ShortcutCommand for contacts_commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self) -> &'static [&'static str] {
        self.linux
    }

    fn shortcut_title(&self) -> Option<String> {
        self.shortcut_title()
    }
}

impl ShortcutCommand for composer_commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self) -> &'static [&'static str] {
        self.linux
    }

    fn shortcut_title(&self) -> Option<String> {
        self.title.map(str::to_owned)
    }
}

impl ShortcutCommand for AppCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self) -> &'static [&'static str] {
        self.linux
    }

    fn shortcut_title(&self) -> Option<String> {
        Some(self.title.to_owned())
    }
}

fn is_app_wide(name: &str) -> bool {
    APP_COMMANDS.iter().any(|command| command.name == name)
}

fn command_rows<C: ShortcutCommand>(commands: &[C], omit_app_wide: bool) -> Vec<ShortcutRow> {
    commands
        .iter()
        .filter(|command| !omit_app_wide || !is_app_wide(command.name()))
        .filter(|command| !command.linux().is_empty())
        .filter_map(|command| {
            let title = command.shortcut_title()?;
            Some(ShortcutRow {
                name: command.name(),
                title,
                accelerators: command.linux().iter().map(|key| (*key).to_owned()).collect(),
            })
        })
        .collect()
}

fn section(title: &'static str, rows: Vec<ShortcutRow>) -> Option<ShortcutSection> {
    if rows.is_empty() {
        None
    } else {
        Some(ShortcutSection { title, rows })
    }
}

/// The sections and rows to show for `window`, with app-wide commands in `General`.
pub fn for_window(window: Window) -> Vec<ShortcutSection> {
    let (title, window_rows) = match window {
        Window::Mail => ("Mail", command_rows(commands::COMMANDS, true)),
        Window::Calendar => ("Calendar", command_rows(calendar_commands::COMMANDS, true)),
        Window::Contacts => ("Contacts", command_rows(contacts_commands::COMMANDS, true)),
        Window::Composer => ("Composer", command_rows(composer_commands::COMMANDS, true)),
    };
    let mut sections = Vec::new();
    if let Some(section) = section(title, window_rows) {
        sections.push(section);
    }
    if let Some(section) = section("General", command_rows(APP_COMMANDS, false)) {
        sections.push(section);
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(sections: &[ShortcutSection], name: &str) -> usize {
        sections
            .iter()
            .flat_map(|section| section.rows.iter())
            .filter(|row| row.name == name)
            .count()
    }

    fn check_commands<C: ShortcutCommand>(window: Window, commands: &[C]) {
        let sections = for_window(window);
        for command in commands {
            if command.linux().is_empty() || command.shortcut_title().is_none() {
                continue;
            }
            assert_eq!(count(&sections, command.name()), 1, "{window:?}: {} must appear once", command.name());
        }
    }

    #[test]
    fn every_keyed_command_with_a_title_appears_once() {
        check_commands(Window::Mail, commands::COMMANDS);
        check_commands(Window::Calendar, calendar_commands::COMMANDS);
        check_commands(Window::Contacts, contacts_commands::COMMANDS);
        check_commands(Window::Composer, composer_commands::COMMANDS);
        assert_eq!(count(&for_window(Window::Composer), "escape"), 0, "Escape has no title");
    }

    #[test]
    fn no_section_is_empty_and_the_window_section_keeps_table_order() {
        for window in [Window::Mail, Window::Calendar, Window::Contacts, Window::Composer] {
            let sections = for_window(window);
            assert!(!sections.is_empty(), "{window:?}");
            assert!(sections.iter().all(|section| !section.rows.is_empty()), "{window:?}");
            assert_eq!(sections.last().map(|section| section.title), Some("General"));
        }
        let sections = for_window(Window::Mail);
        let expected: Vec<&str> = commands::COMMANDS
            .iter()
            .filter(|command| !command.linux.is_empty() && !is_app_wide(command.name))
            .map(|command| command.name)
            .collect();
        let actual: Vec<&str> = sections[0].rows.iter().map(|row| row.name).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn app_wide_keys_appear_in_every_window() {
        for window in [Window::Mail, Window::Calendar, Window::Contacts, Window::Composer] {
            let sections = for_window(window);
            for command in APP_COMMANDS {
                assert_eq!(count(&sections, command.name), 1, "{window:?}: {}", command.name);
                let row = sections
                    .iter()
                    .flat_map(|section| section.rows.iter())
                    .find(|row| row.name == command.name)
                    .expect("an app-wide row");
                let accelerators: Vec<String> = command.linux.iter().map(|key| (*key).to_owned()).collect();
                assert_eq!(row.accelerators, accelerators);
            }
        }
    }

    #[test]
    fn the_shortcuts_command_has_menu_and_key_places() {
        let command = APP_COMMANDS.iter().find(|command| command.name == "show-shortcuts").expect("the command");
        assert_eq!(command.linux, &[SHORTCUTS_KEY]);
        assert!(command.places.contains(&Menu));
        assert!(command.places.contains(&Key));
    }
}
