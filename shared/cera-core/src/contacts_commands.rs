//! The Contacts window's commands (ARCHITECTURE.md, "Commands, Go To and typed times"; `docs/shortcuts.md`,
//! "Contacts"): one table both apps read, each command's ID, the words people type for it, its keys on GNOME and on
//! the Mac, its title as the window stands (so a row says whose card Enter acts on) and its places outside Go To.
//! Go To lists what applies (rule 10); GNOME's accelerators come from the table.

use crate::commands::{CommandPlace, Platform};
use crate::contacts::{Order, Style};
use crate::goto::{Row, RowKind};

use CommandPlace::{ContextMenu, HeaderBar, Key, Menu, Toast};

/// What the window shows, which the rows are decided over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context<'a> {
    /// The window has a sidebar (two accounts or more, or a group), and whether it is shown.
    pub has_sidebar: bool,
    pub sidebar: bool,
    /// The name of the card shown (with several selected, the first's), which the card's commands act on, and whether
    /// it has an address (false with several selected: the card's commands act on one).
    pub selected: Option<&'a str>,
    pub has_address: bool,
    /// How many cards are selected (the list may select several; the card's commands act on one).
    pub selected_count: usize,
    /// The card shown is read, so it can be changed.
    pub can_edit: bool,
    /// A change made in this window can be taken back.
    pub can_undo: bool,
    /// The contacts selected are all of one account whose plan has groups, and it has a group to put them in.
    pub can_group: bool,
    /// The contacts selected are two or more, all of one account: they can be merged.
    pub mergeable: bool,
    /// An open account's plan has contact groups, so a group can be made.
    pub can_make_groups: bool,
    /// The group the list shows (by name), when its account's plan allows changing it.
    pub group: Option<&'a str>,
    pub order: Order,
    pub style: Style,
}

/// A command as the table has it.
pub struct Definition {
    /// The ID's name, `cmd:<name>`, and the window's action.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub linux: &'static [&'static str],
    pub mac: Option<&'static str>,
    pub title: fn(&Context<'_>) -> Option<String>,
    /// Where it is offered outside Go To: a test fails a command with no place but a key.
    pub places: &'static [CommandPlace],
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
        crate::keymap::linux_for(layout, crate::keymap::Table::Contacts, self.name, self.linux)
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
            "edit-contact" => "Edit Contact",
            "delete-contacts" => "Delete Contacts…",
            "merge-contacts" => "Merge Contacts…",
            "new-group" => "New Group…",
            "undo" => "Undo",
            "sidebar" => "Show or Hide Sidebar",
            _ => return (self.title)(&Context::default()),
        };
        Some(title.to_owned())
    }
}

fn plain(title: &str) -> Option<String> {
    Some(title.to_owned())
}

fn quoted(name: &str) -> String {
    format!("“{name}”")
}

/// Every command, in the order `>` lists them before any is used.
pub const COMMANDS: &[Definition] = &[
    Definition {
        name: "new-contact",
        aliases: &["add contact", "create contact", "add person"],
        linux: &["<Control>n"],
        mac: Some("⌘N"),
        title: |_| plain("New Contact"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "edit-contact",
        aliases: &["change", "modify", "edit card"],
        linux: &["<Control>l"],
        mac: Some("⌘L"),
        title: |context| context.selected.filter(|_| context.can_edit && context.selected_count == 1).map(|name| format!("Edit {}", quoted(name))),
        places: &[HeaderBar, Menu, ContextMenu, Key],
    },
    Definition {
        name: "delete-contacts",
        aliases: &["remove contact", "remove"],
        linux: &["Delete"],
        mac: Some("⌫"),
        title: |context| match (context.selected, context.selected_count) {
            (_, 0) | (None, _) => None,
            (Some(name), 1) => Some(format!("Delete {}…", quoted(name))),
            (Some(_), count) => Some(format!("Delete {count} Contacts…")),
        },
        places: &[Menu, ContextMenu, Key],
    },
    Definition {
        name: "add-to-group",
        aliases: &["group", "join group", "add to list"],
        linux: &[],
        mac: None,
        title: |context| match (context.selected, context.selected_count) {
            (Some(name), 1) if context.can_group => Some(format!("Add {} to Group…", quoted(name))),
            (Some(_), count) if count > 1 && context.can_group => Some(format!("Add {count} Contacts to Group…")),
            _ => None,
        },
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "merge-contacts",
        aliases: &["duplicates", "combine", "join", "same person"],
        linux: &["<Control><Shift>l"],
        mac: Some("⇧⌘L"),
        title: |context| (context.mergeable && context.selected_count > 1).then(|| format!("Merge {} Contacts…", context.selected_count)),
        places: &[ContextMenu, Key],
    },
    Definition {
        name: "look-for-duplicates",
        aliases: &["duplicates", "merge", "same person", "doubles"],
        linux: &[],
        mac: None,
        title: |_| plain("Look for Duplicates…"),
        places: &[Menu],
    },
    Definition {
        name: "new-group",
        aliases: &["make group", "create group", "add group", "list"],
        linux: &["<Control><Shift>n"],
        mac: Some("⇧⌘N"),
        title: |context| context.can_make_groups.then(|| "New Group…".to_owned()),
        places: &[Menu, ContextMenu, Key],
    },
    Definition {
        name: "rename-group",
        aliases: &["group name", "recolour group", "edit group"],
        linux: &[],
        mac: None,
        title: |context| context.group.map(|name| format!("Rename {}…", quoted(name))),
        places: &[ContextMenu],
    },
    Definition {
        name: "delete-group",
        aliases: &["remove group"],
        linux: &[],
        mac: None,
        title: |context| context.group.map(|name| format!("Delete Group {}…", quoted(name))),
        places: &[ContextMenu],
    },
    Definition {
        name: "import-contacts",
        aliases: &["import vcard", "open vcf", "add from file", "vcf"],
        linux: &["<Control>o"],
        mac: Some("⌘O"),
        title: |_| plain("Import Contacts…"),
        places: &[Menu, Key],
    },
    Definition {
        name: "export-contacts",
        aliases: &["export vcard", "save vcf", "backup", "vcf"],
        linux: &[],
        mac: None,
        title: |context| match (context.selected, context.selected_count) {
            (Some(name), 1) => Some(format!("Export {}…", quoted(name))),
            (_, count) if count > 1 => Some(format!("Export {count} Contacts…")),
            _ => Some("Export All Contacts…".to_owned()),
        },
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "share-contact",
        aliases: &["qr", "qr code", "share card"],
        linux: &[],
        mac: None,
        title: |context| context.selected.filter(|_| context.selected_count == 1).map(|name| format!("Share {} as QR Code…", quoted(name))),
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "new-contact-from-clipboard",
        aliases: &["paste contact", "contact from text", "paste"],
        linux: &[],
        mac: None,
        title: |_| plain("New Contact from Clipboard"),
        places: &[Menu],
    },
    Definition {
        name: "undo",
        aliases: &["take back"],
        linux: &["<Control>z"],
        mac: Some("⌘Z"),
        title: |context| context.can_undo.then(|| "Undo".to_owned()),
        places: &[Toast, Key],
    },
    Definition {
        name: "new-message-to",
        aliases: &["write", "compose", "email", "mail to"],
        linux: &[],
        mac: None,
        title: |context| context.selected.filter(|_| context.has_address).map(|name| format!("New Message to {}", quoted(name))),
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "show-mail-with",
        aliases: &["messages", "search mail", "conversations"],
        linux: &[],
        mac: None,
        title: |context| context.selected.filter(|_| context.has_address).map(|name| format!("Show Mail with {}", quoted(name))),
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "new-event-with",
        aliases: &["meeting", "invite", "calendar"],
        linux: &[],
        mac: None,
        title: |context| context.selected.filter(|_| context.has_address).map(|name| format!("New Event With {}…", quoted(name))),
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "copy-address",
        aliases: &["clipboard", "email address"],
        linux: &[],
        mac: None,
        title: |context| context.selected.filter(|_| context.has_address).map(|name| format!("Copy Address of {}", quoted(name))),
        places: &[Menu, ContextMenu],
    },
    Definition {
        name: "find-contacts",
        aliases: &["search", "filter"],
        linux: &["<Control>f"],
        mac: Some("⌘F"),
        title: |_| plain("Find Contacts"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "search-messages",
        aliases: &["search mail", "find mail", "messages", "email"],
        linux: &["<Control><Shift>k"],
        mac: Some("⇧⌘K"),
        title: |_| plain("Search Mail"),
        places: &[Menu, Key],
    },
    Definition {
        name: "sort-first-name",
        aliases: &["order", "by first name"],
        linux: &[],
        mac: None,
        title: |context| (context.order != Order::FirstName).then(|| "Sort by First Name".to_owned()),
        places: &[Menu],
    },
    Definition {
        name: "sort-surname",
        aliases: &["order", "by last name", "by surname"],
        linux: &[],
        mac: None,
        title: |context| (context.order != Order::Surname).then(|| "Sort by Surname".to_owned()),
        places: &[Menu],
    },
    Definition {
        name: "names-first-last",
        aliases: &["name order"],
        linux: &[],
        mac: None,
        title: |context| (context.style != Style::FirstLast).then(|| "Write Names as First Last".to_owned()),
        places: &[Menu],
    },
    Definition {
        name: "names-last-first",
        aliases: &["name order"],
        linux: &[],
        mac: None,
        title: |context| (context.style != Style::LastFirst).then(|| "Write Names as Last, First".to_owned()),
        places: &[Menu],
    },
    Definition {
        name: "sidebar",
        aliases: &["groups", "address books"],
        linux: &["F9"],
        mac: Some("⌃⌘S"),
        title: |context| context.has_sidebar.then(|| (if context.sidebar { "Hide Sidebar" } else { "Show Sidebar" }).to_owned()),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "mail-window",
        aliases: &["inbox", "messages"],
        linux: &["<Control><Alt>1"],
        mac: Some("⌥⌘1"),
        title: |_| plain("Go to Mail"),
        places: &[Menu, Key],
    },
    Definition {
        name: "calendar-window",
        aliases: &["events", "agenda", "week"],
        linux: &["<Control><Alt>2"],
        mac: Some("⌥⌘2"),
        title: |_| plain("Go to Calendar"),
        places: &[Menu, Key],
    },
    Definition {
        name: "refresh",
        aliases: &["reload", "sync", "fetch or check for new mail"],
        linux: &["<Control><Alt>r"],
        mac: Some("⌥⌘R"),
        title: |_| plain("Refresh"),
        places: &[Menu, Key],
    },
    Definition { name: "about", aliases: &[], linux: &[], mac: None, title: |_| plain("About Cera"), places: &[Menu] },
];

/// Go To's command rows in the Contacts window as `context` stands, in the table's order: only those that apply.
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
    fn rows_say_whose_card_enter_acts_on_and_leave_out_what_would_do_nothing() {
        let none = titles(&Context::default());
        for absent in ["New Message to", "Show Mail with", "New Event With", "Copy Address", "Hide Sidebar", "Show Sidebar", "Sort by First Name", "Write Names as First Last"] {
            assert!(!none.iter().any(|title| title.starts_with(absent)), "{absent}: nothing to act on, or already so");
        }
        for present in ["Import Contacts…", "Export All Contacts…", "New Contact from Clipboard", "Find Contacts", "Sort by Surname", "Write Names as Last, First", "Go to Mail", "Go to Calendar", "About Cera"] {
            assert!(none.contains(&present.to_owned()), "{present}");
        }
        let anna = titles(&Context { selected: Some("Anna Berg"), has_address: true, has_sidebar: true, sidebar: true, ..Context::default() });
        for present in ["New Message to “Anna Berg”", "Show Mail with “Anna Berg”", "New Event With “Anna Berg”…", "Copy Address of “Anna Berg”", "Hide Sidebar"] {
            assert!(anna.contains(&present.to_owned()), "{present}");
        }
        assert!(anna.contains(&"Export All Contacts…".to_owned()) && !anna.iter().any(|title| title.contains("QR")), "none counted as selected: all are exported, and no card to share");
        let one_selected = titles(&Context { selected: Some("Anna Berg"), selected_count: 1, ..Context::default() });
        assert!(one_selected.contains(&"Share “Anna Berg” as QR Code…".to_owned()) && one_selected.contains(&"Export “Anna Berg”…".to_owned()));
        let several = titles(&Context { selected: Some("Anna Berg"), selected_count: 4, ..Context::default() });
        assert!(several.contains(&"Export 4 Contacts…".to_owned()) && !several.iter().any(|title| title.contains("QR")));
        let no_address = titles(&Context { selected: Some("Anna Berg"), ..Context::default() });
        assert!(!no_address.iter().any(|title| title.contains("Anna")), "a card with no address: no mail to write or find");
        let surname = titles(&Context { order: Order::Surname, style: Style::LastFirst, ..Context::default() });
        assert!(surname.contains(&"Sort by First Name".to_owned()) && !surname.contains(&"Sort by Surname".to_owned()));
        assert!(surname.contains(&"Write Names as First Last".to_owned()) && !surname.contains(&"Write Names as Last, First".to_owned()));
    }

    #[test]
    fn editing_acts_on_one_card_and_deleting_on_every_card_selected_and_undo_only_when_there_is_something_to_undo() {
        let none = titles(&Context::default());
        assert!(none.contains(&"New Contact".to_owned()), "a new contact needs no selection");
        for absent in ["Edit", "Delete", "Undo"] {
            assert!(!none.iter().any(|title| title.starts_with(absent)), "{absent}: nothing to act on");
        }
        let one = Context { selected: Some("Anna Berg"), selected_count: 1, can_edit: true, ..Context::default() };
        let titles_of = titles(&one);
        assert!(titles_of.contains(&"Edit “Anna Berg”".to_owned()) && titles_of.contains(&"Delete “Anna Berg”…".to_owned()));
        let not_read = titles(&Context { can_edit: false, ..one });
        assert!(!not_read.iter().any(|title| title.starts_with("Edit")), "a card not read yet cannot be changed");
        assert!(not_read.contains(&"Delete “Anna Berg”…".to_owned()), "but it can be deleted");
        let three = titles(&Context { selected: Some("Anna Berg"), selected_count: 3, ..Context::default() });
        assert!(three.contains(&"Delete 3 Contacts…".to_owned()));
        assert!(!three.iter().any(|title| title.starts_with("Edit")), "one card is edited at a time");
        assert!(titles(&Context { can_undo: true, ..Context::default() }).contains(&"Undo".to_owned()));
    }

    #[test]
    fn groups_and_merging_are_offered_only_where_they_can_be_done() {
        let none = titles(&Context::default());
        assert!(none.contains(&"Look for Duplicates…".to_owned()), "duplicates are looked for with nothing selected");
        for absent in ["Add", "Merge", "New Group", "Rename", "Delete Group"] {
            assert!(!none.iter().any(|title| title.starts_with(absent)), "{absent}: nothing to act on, or no plan for it");
        }
        let one = titles(&Context { selected: Some("Anna Berg"), selected_count: 1, can_group: true, ..Context::default() });
        assert!(one.contains(&"Add “Anna Berg” to Group…".to_owned()) && !one.iter().any(|title| title.starts_with("Merge")));
        let three = Context { selected: Some("Anna Berg"), selected_count: 3, can_group: true, mergeable: true, ..Context::default() };
        let three_titles = titles(&three);
        assert!(three_titles.contains(&"Add 3 Contacts to Group…".to_owned()) && three_titles.contains(&"Merge 3 Contacts…".to_owned()));
        let two_accounts = titles(&Context { mergeable: false, can_group: false, ..three });
        assert!(!two_accounts.iter().any(|title| title.starts_with("Merge") || title.starts_with("Add")), "never across accounts");
        let paid = titles(&Context { can_make_groups: true, group: Some("Friends"), ..Context::default() });
        for present in ["New Group…", "Rename “Friends”…", "Delete Group “Friends”…"] {
            assert!(paid.contains(&present.to_owned()), "{present}");
        }
    }

    #[test]
    fn every_command_has_a_place_outside_go_to_and_no_two_share_a_name_title_or_key() {
        for command in COMMANDS {
            assert!(command.places.iter().any(|place| !matches!(place, CommandPlace::Key)), "{} has no place but a key", command.name);
            assert_eq!(command.places.contains(&Key), !command.linux.is_empty(), "{}: a key is recorded as a place, and the reverse", command.name);
        }
        let mut names: Vec<&str> = COMMANDS.iter().map(|definition| definition.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        let mut keys: Vec<&str> = COMMANDS.iter().filter_map(|definition| definition.linux.first().copied()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), COMMANDS.iter().filter(|definition| !definition.linux.is_empty()).count(), "a key once");
        assert_eq!(definition("find-contacts").and_then(|search| search.key(Platform::Linux)).as_deref(), Some("<Control>f"));
        assert_eq!(definition("mail-window").and_then(|window| window.key(Platform::Mac)).as_deref(), Some("⌥⌘1"));
    }
}
