//! The composer's commands (ARCHITECTURE.md, "Commands, Go To and typed times"; `docs/shortcuts.md`, "Composer"):
//! one table for the composer's actions, their aliases, keys on GNOME and on the Mac, titles and places outside Go To.
//! GNOME's accelerators and the composer's tooltips read it, so a key change cannot leave one behind.

use crate::commands::{CommandPlace, Platform};
use CommandPlace::{HeaderBar, Key, Menu};

/// A command as the table has it.
pub struct Definition {
    /// The ID's name, `cmd:<name>`, and the composer action's name without the `composer.` prefix.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub linux: &'static [&'static str],
    pub mac: Option<&'static str>,
    /// No title where the command has no menu row, as Escape has none.
    pub title: Option<&'static str>,
    /// Where it is offered outside Go To.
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
        crate::keymap::linux_for(layout, crate::keymap::Table::Composer, self.name, self.linux)
    }

    pub fn key(&self, platform: Platform) -> Option<String> {
        match platform {
            Platform::Linux => self.linux_keys().first().map(|key| (*key).to_owned()),
            Platform::Mac => self.mac.map(str::to_owned),
        }
    }
}

/// Every command, in the order the composer offers them.
pub const COMMANDS: &[Definition] = &[
    Definition {
        name: "send",
        aliases: &["send message", "send now"],
        linux: &["<Control>Return", "<Control>KP_Enter"],
        mac: Some("⌘Return"),
        title: Some("Send"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "save",
        aliases: &["save draft", "save now"],
        linux: &["<Control>s"],
        mac: Some("⌘S"),
        title: Some("Save Draft"),
        places: &[Key],
    },
    Definition {
        name: "show-cc",
        aliases: &["cc", "copy"],
        linux: &["<Control><Alt>c"],
        mac: None,
        title: Some("Show Cc"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "show-bcc",
        aliases: &["bcc", "blind copy"],
        linux: &["<Control><Alt>b"],
        mac: Some("⌥⌘B"),
        title: Some("Show Bcc"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "attach",
        aliases: &["attach files", "files", "attachment"],
        linux: &["<Control>o", "<Control>t"],
        mac: Some("⇧⌘A"),
        title: Some("Attach Files…"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "toggle-format",
        aliases: &["plain text", "rich text", "format"],
        linux: &["<Control><Shift>t"],
        mac: Some("⇧⌘T"),
        title: Some("Plain text or rich"),
        places: &[HeaderBar, Menu, Key],
    },
    Definition {
        name: "escape",
        aliases: &[],
        linux: &["Escape"],
        mac: Some("Escape"),
        title: None,
        places: &[Key],
    },
    Definition {
        name: "delete-draft",
        aliases: &["delete draft", "discard draft"],
        linux: &["<Control><Shift>Delete"],
        mac: Some("⌘⌫"),
        title: Some("Discard Draft…"),
        places: &[Menu, Key],
    },
    Definition {
        name: "pop-out",
        aliases: &["pop out", "new window"],
        linux: &["<Control>d"],
        mac: None,
        title: Some("Pop Out"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "bold",
        aliases: &["bold"],
        linux: &["<Control>b"],
        mac: Some("⌘B"),
        title: Some("Bold"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "italic",
        aliases: &["italic"],
        linux: &["<Control>i"],
        mac: Some("⌘I"),
        title: Some("Italic"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "underline",
        aliases: &["underline"],
        linux: &["<Control>u"],
        mac: Some("⌘U"),
        title: Some("Underline"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "strikethrough",
        aliases: &["strike", "strikethrough"],
        linux: &["<Control><Shift>x"],
        mac: Some("⇧⌘X"),
        title: Some("Strikethrough"),
        places: &[HeaderBar, Key],
    },
    // Body's digit-key controller handles these lists; mod.rs's add_keys has no Linux accelerator for them.
    Definition {
        name: "numbered-list",
        aliases: &["numbered list", "ordered list"],
        linux: &[],
        mac: Some("⇧⌘7"),
        title: Some("Numbered List"),
        places: &[HeaderBar],
    },
    Definition {
        name: "bulleted-list",
        aliases: &["bulleted list", "bullet list"],
        linux: &[],
        mac: Some("⇧⌘8"),
        title: Some("Bulleted List"),
        places: &[HeaderBar],
    },
    Definition {
        name: "link",
        aliases: &["link", "add link", "hyperlink"],
        linux: &["<Control>k"],
        mac: Some("⌘K"),
        title: Some("Add Link…"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "quote-more",
        aliases: &["quote more", "quote deeper"],
        linux: &["<Control>apostrophe", "<Control>bracketleft"],
        mac: Some("⌘'"),
        title: Some("Quote More"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "quote-less",
        aliases: &["quote less", "quote shallower"],
        linux: &["<Control><Alt>apostrophe", "<Control>bracketright"],
        mac: Some("⌥⌘'"),
        title: Some("Quote Less"),
        places: &[HeaderBar, Key],
    },
    Definition {
        name: "remove-formatting",
        aliases: &["remove formatting", "clear formatting"],
        linux: &["<Control><Shift>y"],
        mac: Some("⇧⌘Y"),
        title: Some("Remove Formatting"),
        places: &[HeaderBar, Key],
    },
];

/// The keys the body's digit-key controller handles itself (a GTK trigger for `<Control><Shift>7` never fires, Shift
/// typing another character on the 7), by the key that types the digit on any layout: the shortcuts dialog shows them.
pub const BODY_KEYS: &[(&str, &[&str])] = &[("numbered-list", &["<Control><Shift>7"]), ("bulleted-list", &["<Control><Shift>8"])];

/// The definition named `name`.
pub fn definition(name: &str) -> Option<&'static Definition> {
    COMMANDS.iter().find(|definition| definition.name == name)
}

/// The Linux bindings `add_keys` uses, as `(action name, accelerator)`, read from the table for the keyboard's layout: the action name omits
/// the `composer.` prefix, and each of a command's keys is an entry of its own.
pub fn linux_bindings() -> Vec<(&'static str, &'static str)> {
    COMMANDS.iter().flat_map(|command| command.linux_keys().iter().map(move |key| (command.name, *key))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_place_outside_go_to_and_no_two_share_a_name_title_or_key() {
        for command in COMMANDS {
            assert!(!command.places.is_empty(), "{} has no place", command.name);
            if matches!(command.name, "save" | "escape") {
                assert_eq!(command.places, &[Key], "{} is key only", command.name);
            } else {
                assert!(
                    command.places.iter().any(|place| !matches!(place, Key)),
                    "{} has no place but a key",
                    command.name
                );
            }
            assert_eq!(
                command.places.contains(&Key),
                !command.linux.is_empty(),
                "{}: a key is recorded as a place, and the reverse",
                command.name
            );
        }
        let mut names: Vec<&str> = COMMANDS.iter().map(|definition| definition.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        let mut titles: Vec<Option<&str>> = COMMANDS.iter().map(|definition| definition.title).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), COMMANDS.len(), "two commands of one title");
        let mut keys: Vec<&str> = COMMANDS.iter().flat_map(|definition| definition.linux.iter().copied()).collect();
        keys.sort_unstable();
        keys.dedup();
        let count: usize = COMMANDS.iter().map(|definition| definition.linux.len()).sum();
        assert_eq!(keys.len(), count, "a key once");
        assert_eq!(
            definition("attach").and_then(|command| command.key(Platform::Linux)).as_deref(),
            Some("<Control>o")
        );
        assert_eq!(definition("send").and_then(|command| command.key(Platform::Mac)).as_deref(), Some("⌘Return"));
        assert_eq!(definition("show-cc").and_then(|command| command.key(Platform::Mac)), None);
        assert_eq!(definition("escape").and_then(|command| command.title), None);
    }

    #[test]
    fn the_bindings_are_the_tables_keys_as_docs_shortcuts_has_them() {
        let bindings = linux_bindings();
        let count: usize = COMMANDS.iter().map(|command| command.linux.len()).sum();
        assert_eq!(bindings.len(), count);
        for (name, key) in [
            ("quote-more", "<Control>apostrophe"),
            ("quote-more", "<Control>bracketleft"),
            ("quote-less", "<Control><Alt>apostrophe"),
            ("quote-less", "<Control>bracketright"),
            ("send", "<Control>KP_Enter"),
            ("attach", "<Control>t"),
        ] {
            assert!(bindings.contains(&(name, key)), "{name} {key}");
        }
    }

    #[test]
    fn linux_keys_have_valid_accelerator_shape() {
        fn parses(key: &str) -> bool {
            if key == "Escape" {
                return true;
            }
            let mut rest = key;
            let mut modifiers = 0;
            while let Some(after) = rest.strip_prefix('<') {
                let Some((modifier, after)) = after.split_once('>') else { return false };
                if !matches!(modifier, "Control" | "Alt" | "Shift") {
                    return false;
                }
                modifiers += 1;
                rest = after;
            }
            modifiers > 0 && !rest.is_empty() && !rest.contains(['<', '>'])
        }
        for command in COMMANDS {
            for &key in command.linux {
                assert!(parses(key), "{}: {key}", command.name);
            }
        }
    }
}
