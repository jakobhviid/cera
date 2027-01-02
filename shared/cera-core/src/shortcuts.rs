//! The plain data for the GNOME keyboard shortcuts dialog.
//!
//! Go To's command titles can depend on the current selection. The dialog has one static list per window, so the
//! Calendar and Contacts tables provide static titles for their selection-dependent commands here. App-wide commands
//! are kept in [`APP_COMMANDS`] and appear once in every window's `General` section.

use crate::commands::CommandPlace;
use crate::keymap::Layout;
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

impl AppCommand {
    /// Its keys on GNOME for the keyboard's layout (`keymap`).
    pub fn linux_keys(&self) -> &'static [&'static str] {
        self.linux_keys_for(crate::keymap::current())
    }

    /// Its keys on GNOME for `layout`.
    pub fn linux_keys_for(&self, layout: crate::keymap::Layout) -> &'static [&'static str] {
        crate::keymap::linux_for(layout, crate::keymap::Table::App, self.name, self.linux)
    }
}

/// The keys registered by the application, plus the window-local keys every window registers for itself (Go To and the
/// shortcuts dialog). Go To's Ctrl+K is the same in the composer, its body too (maintainer, 2026-12-30).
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
        name: "go-to",
        title: "Go To",
        action: "win.go-to",
        linux: &["<Control>k"],
        places: &[HeaderBar, Key],
    },
    AppCommand {
        name: "refresh",
        title: "Refresh",
        action: "app.refresh",
        linux: &["<Control><Alt>r"],
        places: &[Key],
    },
    AppCommand {
        name: "preferences",
        title: "Preferences…",
        action: "app.preferences",
        linux: &["<Control>comma"],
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
    fn linux(&self, layout: Layout) -> &'static [&'static str];
    fn shortcut_title(&self) -> Option<String>;
    /// Keys a widget handles itself, outside the accelerators, which the dialog shows all the same.
    fn handled_keys(&self) -> &'static [&'static str] {
        &[]
    }
}

impl ShortcutCommand for commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self, layout: Layout) -> &'static [&'static str] {
        self.linux_keys_for(layout)
    }

    fn shortcut_title(&self) -> Option<String> {
        Some(self.title.to_owned())
    }
}

impl ShortcutCommand for calendar_commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self, layout: Layout) -> &'static [&'static str] {
        self.linux_keys_for(layout)
    }

    fn shortcut_title(&self) -> Option<String> {
        self.shortcut_title()
    }
}

impl ShortcutCommand for contacts_commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self, layout: Layout) -> &'static [&'static str] {
        self.linux_keys_for(layout)
    }

    fn shortcut_title(&self) -> Option<String> {
        self.shortcut_title()
    }
}

impl ShortcutCommand for composer_commands::Definition {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self, layout: Layout) -> &'static [&'static str] {
        self.linux_keys_for(layout)
    }

    fn shortcut_title(&self) -> Option<String> {
        self.title.map(str::to_owned)
    }

    fn handled_keys(&self) -> &'static [&'static str] {
        composer_commands::BODY_KEYS.iter().find(|(name, _)| *name == self.name).map_or(&[], |(_, keys)| keys)
    }
}

impl ShortcutCommand for AppCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn linux(&self, layout: Layout) -> &'static [&'static str] {
        self.linux_keys_for(layout)
    }

    fn shortcut_title(&self) -> Option<String> {
        Some(self.title.to_owned())
    }
}

fn is_app_wide(name: &str) -> bool {
    APP_COMMANDS.iter().any(|command| command.name == name)
}

fn command_rows<C: ShortcutCommand>(commands: &[C], omit_app_wide: bool, layout: Layout) -> Vec<ShortcutRow> {
    commands
        .iter()
        .filter(|command| !omit_app_wide || !is_app_wide(command.name()))
        .filter_map(|command| {
            let keys = match command.linux(layout) {
                [] => command.handled_keys(),
                keys => keys,
            };
            if keys.is_empty() {
                return None;
            }
            let title = command.shortcut_title()?;
            Some(ShortcutRow { name: command.name(), title, accelerators: keys.iter().map(|key| (*key).to_owned()).collect() })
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

/// The sections and rows to show for `window`, with app-wide commands in `General`, for the keyboard's layout now.
pub fn for_window(window: Window) -> Vec<ShortcutSection> {
    for_window_in(window, crate::keymap::current())
}

/// The sections and rows to show for `window` with the keys of `layout`.
pub fn for_window_in(window: Window, layout: Layout) -> Vec<ShortcutSection> {
    let (title, window_rows) = match window {
        Window::Mail => ("Mail", command_rows(commands::COMMANDS, true, layout)),
        Window::Calendar => ("Calendar", command_rows(calendar_commands::COMMANDS, true, layout)),
        Window::Contacts => ("Contacts", command_rows(contacts_commands::COMMANDS, true, layout)),
        Window::Composer => ("Composer", command_rows(composer_commands::COMMANDS, true, layout)),
    };
    let mut sections = Vec::new();
    if let Some(section) = section(title, window_rows) {
        sections.push(section);
    }
    let general = command_rows(APP_COMMANDS, false, layout);
    if let Some(section) = section("General", general) {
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
        let sections = for_window_in(window, Layout::Standard);
        for command in commands {
            if command.linux(Layout::Standard).is_empty() || command.shortcut_title().is_none() {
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

    fn accelerators(sections: &[ShortcutSection], name: &str) -> Vec<String> {
        sections
            .iter()
            .flat_map(|section| section.rows.iter())
            .find(|row| row.name == name)
            .map(|row| row.accelerators.clone())
            .unwrap_or_default()
    }

    /// The lines the dialog lacked (ROADMAP.md, 5C): Go To and Preferences in every window, Calendar's views stepped.
    #[test]
    fn go_to_preferences_and_the_views_have_their_lines() {
        for window in [Window::Mail, Window::Calendar, Window::Contacts] {
            let sections = for_window_in(window, Layout::Standard);
            assert_eq!(accelerators(&sections, "go-to"), ["<Control>k"], "{window:?}");
            assert_eq!(accelerators(&sections, "preferences"), ["<Control>comma"], "{window:?}");
        }
        let calendar = for_window_in(Window::Calendar, Layout::Standard);
        assert_eq!(accelerators(&calendar, "next-view"), ["<Control>Page_Down"]);
        assert_eq!(accelerators(&calendar, "previous-view"), ["<Control>Page_Up"]);
        assert_eq!(accelerators(&calendar, "import-events"), ["<Control>o"]);
        let composer = for_window_in(Window::Composer, Layout::Standard);
        assert_eq!(accelerators(&composer, "numbered-list"), ["<Control><Shift>7"]);
        assert_eq!(accelerators(&composer, "bulleted-list"), ["<Control><Shift>8"]);
    }

    #[test]
    fn the_dialog_says_the_keys_of_the_layout() {
        let standard = for_window_in(Window::Composer, Layout::Standard);
        assert_eq!(accelerators(&standard, "quote-more"), ["<Control>apostrophe", "<Control>bracketleft"]);
        let danish = for_window_in(Window::Composer, Layout::Danish);
        assert_eq!(accelerators(&danish, "quote-more"), ["<Control>apostrophe", "<Control>greater"]);
        assert_eq!(accelerators(&danish, "quote-less"), ["<Control><Alt>apostrophe", "<Control>less"]);
        let mail = for_window_in(Window::Mail, Layout::Danish);
        assert_eq!(accelerators(&mail, "zoom-in"), ["<Control>plus"]);
        let calendar = for_window_in(Window::Calendar, Layout::Danish);
        assert_eq!(accelerators(&calendar, "zoom-in"), ["<Control>plus"]);
        let standard = for_window_in(Window::Calendar, Layout::Standard);
        assert_eq!(accelerators(&standard, "zoom-in"), ["<Control>plus", "<Control>equal"]);
    }

    /// Every key of every window, for each layout: none a single letter (DESIGN.md, "Keyboard shortcuts"), and on a
    /// Danish keyboard none behind AltGr.
    #[test]
    fn no_key_is_a_single_letter_and_danish_keys_need_no_altgr() {
        for layout in [Layout::Standard, Layout::Danish] {
            for window in [Window::Mail, Window::Calendar, Window::Contacts, Window::Composer] {
                for row in for_window_in(window, layout).iter().flat_map(|section| section.rows.iter()) {
                    for key in &row.accelerators {
                        assert!(!crate::keymap::is_single_letter(key), "{window:?} {}: {key} is a single letter", row.name);
                        if layout == Layout::Danish {
                            assert!(crate::keymap::danish_reaches(key), "{window:?} {}: {key} needs AltGr on Danish", row.name);
                        }
                    }
                }
            }
        }
    }

    /// Every Mac key of every command table is one a Danish Mac keyboard reaches without ⌥, so the Mac needs no map of
    /// Cera's (docs/shortcuts.md, 7): AppKit matches a key equivalent by the character the key types.
    #[test]
    fn every_mac_key_is_reached_on_a_danish_mac_keyboard() {
        let keys = commands::COMMANDS
            .iter()
            .filter_map(|command| command.mac.map(|key| (command.name, key)))
            .chain(calendar_commands::COMMANDS.iter().filter_map(|command| command.mac.map(|key| (command.name, key))))
            .chain(contacts_commands::COMMANDS.iter().filter_map(|command| command.mac.map(|key| (command.name, key))))
            .chain(composer_commands::COMMANDS.iter().filter_map(|command| command.mac.map(|key| (command.name, key))));
        let mut counted = 0;
        for (name, key) in keys {
            counted += 1;
            assert!(crate::keymap::danish_mac_reaches(key), "{name}: {key} needs ⌥ on a Danish Mac keyboard");
        }
        assert!(counted > 60, "the tables' Mac keys were read ({counted})");
    }

    /// The keys the Mac's Swift binds itself, outside the tables (`.keyboardShortcut("z")`, Settings' search, the
    /// composer's Save and Send), are reached on a Danish Mac keyboard as well: read from the sources, so a key added
    /// in Swift is held to it too (docs/shortcuts.md, 7; W24P1).
    #[test]
    fn every_key_the_mac_binds_in_swift_is_reached_on_a_danish_mac_keyboard() {
        fn swift_files(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if !["build", "build.noindex", "Generated"].iter().any(|skip| path.file_name().is_some_and(|name| name == *skip)) {
                        swift_files(&path, found);
                    }
                } else if path.extension().is_some_and(|extension| extension == "swift") {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        swift_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mac"), &mut files);
        assert!(!files.is_empty(), "the Mac's sources were found");
        let mut counted = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            for (at, _) in text.match_indices(".keyboardShortcut(\"") {
                let key: String = text[at + ".keyboardShortcut(\"".len()..].chars().take_while(|character| *character != '"').collect();
                counted += 1;
                assert!(crate::keymap::danish_mac_reaches(&key), "{}: the key {key:?} needs ⌥ on a Danish Mac keyboard", file.display());
            }
        }
        assert!(counted >= 8, "the keys bound in Swift were read ({counted})");
    }
}
