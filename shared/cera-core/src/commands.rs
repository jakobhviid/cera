//! The commands (ARCHITECTURE.md, "Commands, Go To and typed times"): one table both apps read, each command's ID,
//! title, the words people type for it, its keys on GNOME and on the Mac (`docs/shortcuts.md`), whether it asks
//! first, and when it applies, as a test over [`Context`]. Go To lists what applies; GNOME's accelerators come from
//! the table, so a key and its command never drift apart. Vox Nubis's table, in Cera's terms.

use quickpick::{Command, Entry, Kind, Registry};

use crate::places::Kind as PlaceKind;

/// Which app the table is read for: keys and a few titles differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Mac,
}

/// What "applies when" is decided over: the window fills it in when Go To opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// How many rows are selected in the list.
    pub selected: usize,
    /// Some row selected is unread; some is read.
    pub any_unread: bool,
    pub any_read: bool,
    /// Some row selected is starred; some is not.
    pub any_starred: bool,
    pub any_unstarred: bool,
    /// What the list shows: a place's kind, or none for search results.
    pub place: Option<PlaceKind>,
    /// The list shows search results.
    pub searching: bool,
    /// A filter hides rows, or the order is not the default.
    pub shaped: bool,
}

/// A command as the table has it.
pub struct Definition {
    /// The ID's name: `cmd:<name>`.
    pub name: &'static str,
    pub title: &'static str,
    /// A few words people type for it, separated by commas; empty for none.
    pub aliases: &'static str,
    /// Its keys on GNOME, as GTK accelerators, the first the one shown.
    pub linux: &'static [&'static str],
    /// Its key on the Mac, as its menus draw it.
    pub mac: Option<&'static str>,
    /// Asks first: never shown before anything is typed.
    pub destructive: bool,
    pub applies: fn(&Context) -> bool,
}

impl Definition {
    pub fn id(&self) -> String {
        format!("cmd:{}", self.name)
    }

    /// Go To's entry for it.
    pub fn entry(&self, platform: Platform) -> Entry {
        let shortcut = match platform {
            Platform::Linux => self.linux.first().map(|key| (*key).to_owned()),
            Platform::Mac => self.mac.map(str::to_owned),
        };
        let aliases = self.aliases.split(',').map(str::trim).filter(|alias| !alias.is_empty());
        Entry::new(self.id(), Kind::Command, self.title).aliases(aliases).shortcut(shortcut).destructive(self.destructive)
    }
}

fn some(context: &Context) -> bool {
    context.selected > 0
}

fn always(_: &Context) -> bool {
    true
}

fn in_place(context: &Context, kinds: &[PlaceKind]) -> bool {
    context.place.is_some_and(|kind| kinds.contains(&kind))
}

const fn command(name: &'static str, title: &'static str, applies: fn(&Context) -> bool) -> Definition {
    Definition { name, title, aliases: "", linux: &[], mac: None, destructive: false, applies }
}

/// Every command, in the order `>` lists them before any is used.
pub const COMMANDS: &[Definition] = &[
    Definition {
        aliases: "put away, done",
        linux: &["<Control>e"],
        mac: Some("⌃⌘A"),
        ..command("archive", "Archive", |context| some(context) && !in_place(context, &[PlaceKind::Archive]))
    },
    Definition {
        aliases: "delete, bin, remove",
        linux: &["Delete", "BackSpace"],
        mac: Some("⌫"),
        ..command("trash", "Move to Trash", |context| some(context) && !in_place(context, &[PlaceKind::Trash]))
    },
    Definition {
        aliases: "junk",
        linux: &["<Control>j"],
        mac: Some("⇧⌘J"),
        ..command("spam", "Move to Spam", |context| some(context) && !in_place(context, &[PlaceKind::Spam]))
    },
    Definition {
        aliases: "not junk, ham",
        linux: &["<Control>j"],
        mac: Some("⇧⌘J"),
        ..command("not-spam", "Not Spam", |context| some(context) && in_place(context, &[PlaceKind::Spam]))
    },
    Definition {
        aliases: "file, folder",
        linux: &["<Control><Shift>m"],
        mac: Some("⇧⌘M"),
        ..command("move-to", "Move to…", some)
    },
    Definition { aliases: "tag", linux: &["<Control>b"], mac: Some("⌃⌘L"), ..command("label-as", "Label As…", some) },
    Definition {
        aliases: "seen",
        linux: &["<Control>u"],
        mac: Some("⇧⌘U"),
        ..command("mark-read", "Mark as Read", |context| some(context) && context.any_unread)
    },
    Definition {
        aliases: "new",
        linux: &["<Control>u"],
        mac: Some("⇧⌘U"),
        ..command("mark-unread", "Mark as Unread", |context| some(context) && !context.any_unread)
    },
    Definition {
        aliases: "flag, favourite, favorite",
        linux: &["<Control>d"],
        mac: Some("⇧⌘L"),
        ..command("star", "Star", |context| some(context) && context.any_unstarred)
    },
    Definition {
        aliases: "unflag",
        linux: &["<Control>d"],
        mac: Some("⇧⌘L"),
        ..command("unstar", "Unstar", |context| some(context) && !context.any_unstarred)
    },
    Definition {
        aliases: "erase, destroy",
        linux: &["<Shift>Delete"],
        mac: Some("⌥⌘⌫"),
        destructive: true,
        ..command("delete-forever", "Delete Forever…", |context| {
            some(context) && in_place(context, &[PlaceKind::Trash, PlaceKind::Spam])
        })
    },
    Definition { linux: &["<Control>z"], mac: Some("⌘Z"), ..command("undo", "Undo", always) },
    Definition { linux: &["<Alt>Down"], mac: Some("⌃⌘↓"), ..command("next-message", "Next Message", always) },
    Definition { linux: &["<Alt>Up"], mac: Some("⌃⌘↑"), ..command("previous-message", "Previous Message", always) },
    Definition { linux: &["<Alt><Shift>Down"], mac: Some("⌥⌘↓"), ..command("next-unread", "Next Unread Message", always) },
    Definition {
        linux: &["<Alt><Shift>Up"],
        mac: Some("⌥⌘↑"),
        ..command("previous-unread", "Previous Unread Message", always)
    },
    Definition {
        aliases: "find",
        linux: &["<Control><Shift>k"],
        mac: Some("⇧⌘K"),
        ..command("search-messages", "Search Messages", always)
    },
    Definition {
        aliases: "find",
        linux: &["<Control><Alt>f"],
        mac: Some("⌥⌘F"),
        ..command("search-field", "Go to the Search Field", always)
    },
    Definition { linux: &["<Control>l"], mac: Some("⌘L"), ..command("filter", "Filter and Sort…", |context| !context.searching) },
    command("show-unread", "Show Unread Only", |context| !context.searching),
    command("show-starred", "Show Starred Only", |context| !context.searching),
    command("show-attachments", "Show Only With Attachments", |context| !context.searching),
    Definition { aliases: "reset", ..command("clear-filter", "Show All Messages", |context| context.shaped) },
    command("sort-date", "Sort by Date", |context| !context.searching),
    Definition { aliases: "from", ..command("sort-sender", "Sort by Sender", |context| !context.searching) },
    command("sort-subject", "Sort by Subject", |context| !context.searching),
    command("sort-size", "Sort by Size", |context| !context.searching),
    command("sort-unread", "Sort Unread First", |context| !context.searching),
    Definition {
        aliases: "compose, write, mail, email",
        linux: &["<Control>n"],
        mac: Some("⌘N"),
        ..command("new-message", "New Message", always)
    },
    Definition { aliases: "sign in, login", ..command("add-account", "Add Account…", always) },
    command("about", "About Cera", always),
];

/// The definition named `name`.
pub fn definition(name: &str) -> Option<&'static Definition> {
    COMMANDS.iter().find(|definition| definition.name == name)
}

/// Go To's commands for `platform`.
pub fn registry(platform: Platform) -> Registry<Context> {
    Registry::new(
        COMMANDS
            .iter()
            .map(|definition| Command { entry: definition.entry(platform), applies: definition.applies, exclusive: None })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(context: &Context) -> Vec<String> {
        registry(Platform::Linux).applicable(context).map(|entry| entry.title.clone()).collect()
    }

    #[test]
    fn commands_apply_as_the_selection_stands() {
        let nothing = titles(&Context { place: Some(PlaceKind::Inbox), ..Context::default() });
        assert!(!nothing.contains(&"Archive".to_owned()), "nothing selected");
        assert!(!nothing.contains(&"Move to…".to_owned()) && !nothing.contains(&"Label As…".to_owned()));
        assert!(nothing.contains(&"Next Message".to_owned()));

        let unread = Context { selected: 2, any_unread: true, any_read: true, any_unstarred: true, place: Some(PlaceKind::Inbox), ..Context::default() };
        let offered = titles(&unread);
        for title in ["Archive", "Move to Trash", "Move to Spam", "Mark as Read", "Star", "Move to…", "Label As…"] {
            assert!(offered.contains(&title.to_owned()), "{title}");
        }
        for title in ["Mark as Unread", "Unstar", "Not Spam", "Delete Forever…", "Show All Messages"] {
            assert!(!offered.contains(&title.to_owned()), "{title}");
        }

        let in_spam = titles(&Context { selected: 1, any_read: true, any_starred: true, place: Some(PlaceKind::Spam), ..Context::default() });
        for title in ["Not Spam", "Mark as Unread", "Unstar", "Delete Forever…"] {
            assert!(in_spam.contains(&title.to_owned()), "{title}");
        }
        assert!(!in_spam.contains(&"Move to Spam".to_owned()));
    }

    #[test]
    fn every_command_is_named_once_and_its_keys_are_shown() {
        let mut names: Vec<&str> = COMMANDS.iter().map(|definition| definition.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        let trash = definition("trash").expect("trash").entry(Platform::Linux);
        assert_eq!(trash.shortcut.as_deref(), Some("Delete"));
        assert_eq!(definition("archive").expect("archive").entry(Platform::Mac).shortcut.as_deref(), Some("⌃⌘A"));
        assert!(definition("delete-forever").expect("delete").destructive);
    }
}
