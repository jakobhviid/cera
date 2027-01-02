//! The keys' maps (`docs/shortcuts.md`, "Keyboard layouts"): the command tables hold each command's GNOME keys as a US
//! keyboard reaches them, and a map for a layout that puts some of them behind AltGr gives those commands keys its
//! person reaches where they expect them. The platform reads the keyboard's layout (GNOME and KDE Plasma alike, from
//! the keymap the compositor sends, GDK's `layout-names` and `active-layout-index`) and sets it here; the keys bound,
//! the menus, the tooltips, Go To's rows and the shortcuts dialog then all read the same keys through [`linux`].
//!
//! The Mac's tables need no map of Cera's: AppKit matches a menu's key equivalent by the character the key types, so
//! every key they name fires as written on a Danish Apple keyboard (checked on the macOS VM with the input source
//! switched), and [`danish_mac_reaches`] holds every Mac key to the ones that keyboard reaches without ⌥. The keys an app
//! binds itself, that no table holds, take the input source's own key where the table's is out of reach
//! (`cera_wire::keys`, Settings' Back).

use std::sync::atomic::{AtomicU8, Ordering};

/// A keyboard layout whose keys differ from the tables' own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// The tables' own keys: US, and every layout with no map of its own.
    #[default]
    Standard,
    /// Danish (xkeyboard-config's `dk`, each of its variants): the brackets and braces behind AltGr, `+` and `'` on
    /// keys of their own, `=` over the 0.
    Danish,
}

impl Layout {
    /// The layout named `name`, as XKB names a keymap's layouts ("Danish", "Danish (Macintosh)", "English (US)").
    pub fn named(name: &str) -> Layout {
        if name.trim_start().starts_with("Danish") { Layout::Danish } else { Layout::Standard }
    }

    /// The layout in use among a keyboard's `names` (GNOME's input sources and Plasma's layouts are the keymap's
    /// layouts, in order), `active` the one switched to; Standard where there is none.
    pub fn of_keyboard<S: AsRef<str>>(names: &[S], active: i32) -> Layout {
        usize::try_from(active).ok().and_then(|at| names.get(at)).map_or(Layout::Standard, |name| Layout::named(name.as_ref()))
    }

    fn code(self) -> u8 {
        match self {
            Layout::Standard => 0,
            Layout::Danish => 1,
        }
    }

    fn from_code(code: u8) -> Layout {
        if code == 1 { Layout::Danish } else { Layout::Standard }
    }
}

/// The keyboard's layout now: the process has one keyboard focus, so one layout, set by the platform as it changes.
static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The layout the keys follow now.
pub fn current() -> Layout {
    Layout::from_code(CURRENT.load(Ordering::Relaxed))
}

/// Makes `layout` the one the keys follow; whether it changed, so the platform binds the keys again.
pub fn set(layout: Layout) -> bool {
    CURRENT.swap(layout.code(), Ordering::Relaxed) != layout.code()
}

/// Which command table a command is in, as the same name means another command in another window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Mail,
    Calendar,
    Contacts,
    Composer,
    App,
}

/// One command's keys in a map, in place of the table's.
struct Mapped {
    table: Table,
    name: &'static str,
    keys: &'static [&'static str],
}

/// The Danish map: each command whose table key needs AltGr or sits on another key on a Danish keyboard, with the keys
/// a Danish person reaches. The rest keep the table's keys, which a Danish keyboard reaches as they are (Ctrl+',
/// Ctrl+plus, Ctrl+minus, Ctrl+comma, Ctrl+? with Shift on the plus key).
const DANISH: &[Mapped] = &[
    // Geary's Ctrl+[ and Ctrl+] are AltGr+8 and AltGr+9 here: the pair takes Danish's own pair beside Z, `>` (the
    // quote's own mark) for more and `<` for less, beside Ctrl+' and Ctrl+Alt+' on the key by Return.
    Mapped { table: Table::Composer, name: "quote-more", keys: &["<Control>apostrophe", "<Control>greater"] },
    Mapped { table: Table::Composer, name: "quote-less", keys: &["<Control><Alt>apostrophe", "<Control>less"] },
    // `=` is Shift+0 here, which reads as nothing like Zoom In; `+` has a key of its own.
    Mapped { table: Table::Mail, name: "zoom-in", keys: &["<Control>plus"] },
    Mapped { table: Table::Calendar, name: "zoom-in", keys: &["<Control>plus"] },
];

fn map(layout: Layout) -> &'static [Mapped] {
    match layout {
        Layout::Standard => &[],
        Layout::Danish => DANISH,
    }
}

/// The GNOME keys of the command `name` in `table` for `layout`, `keys` the table's own: the map's where it has the
/// command, else the table's. The first is the one shown.
pub fn linux_for(layout: Layout, table: Table, name: &str, keys: &'static [&'static str]) -> &'static [&'static str] {
    map(layout).iter().find(|mapped| mapped.table == table && mapped.name == name).map_or(keys, |mapped| mapped.keys)
}

/// The GNOME keys of the command `name` in `table` for the keyboard's layout now ([`current`]).
pub fn linux(table: Table, name: &str, keys: &'static [&'static str]) -> &'static [&'static str] {
    linux_for(current(), table, name, keys)
}

/// The key a GTK accelerator ends in, after its modifiers: `<Control><Alt>apostrophe` is `apostrophe`.
pub fn key_of(accelerator: &str) -> &str {
    accelerator.rsplit('>').next().unwrap_or(accelerator)
}

/// The keys a Danish keyboard types without AltGr (alone or with Shift), as xkeyboard-config's `dk(basic)` has them over
/// `latin(type2)`: the letters and digits, and these. A key in the Danish map is one of them.
pub const DANISH_REACHED: &[&str] = &[
    "exclam", "quotedbl", "numbersign", "currency", "percent", "ampersand", "slash", "parenleft", "parenright", "equal",
    "plus", "question", "onehalf", "section", "apostrophe", "asterisk", "less", "greater", "comma", "semicolon",
    "period", "colon", "minus", "underscore", "aring", "ae", "oslash",
];

/// Keys that are no layout's character: a Danish keyboard has them where a US one does.
const NAMED: &[&str] = &[
    "Return", "KP_Enter", "Escape", "Delete", "BackSpace", "Tab", "space", "Home", "End", "Page_Up", "Page_Down", "Up",
    "Down", "Left", "Right", "Menu", "Insert", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];

/// Whether a Danish keyboard reaches `accelerator`'s key without AltGr.
pub fn danish_reaches(accelerator: &str) -> bool {
    let key = key_of(accelerator);
    let plain = key.len() == 1 && key.chars().all(|character| character.is_ascii_alphanumeric());
    plain || NAMED.contains(&key) || DANISH_REACHED.contains(&key)
}

/// The Mac's keys are written as a Mac menu writes them ("⇧⌘7", "⌘'", "⌥⌘↑"): modifiers, then a key.
const MAC_MODIFIERS: &[char] = &['⌃', '⌥', '⇧', '⌘'];

/// Keys a Mac menu names with a word or a symbol, which every keyboard has.
const MAC_NAMED: &[&str] = &["Return", "Escape", "Delete", "Tab", "Space", "⌫", "⌦", "↑", "↓", "←", "→", "↩", "⎋"];

/// Whether a Danish Mac keyboard (Apple's Danish layout, "Danish" and its variants) reaches the Mac key `key` with the
/// key it names, none behind ⌥: a letter (Æ, Ø and Å too) or a digit, `'` (the key left of Return), `+` (right of 0), `-` and `,` and `.`
/// on their own keys, `<` and `>` (the key left of Z), or a named key. `[`, `]` and `=` are not reached: `[` and `]` are ⌥8 and ⌥9, `=` is ⇧0.
/// AppKit matches a menu's key equivalent by the character the key types, so a key reached here fires as written
/// (docs/shortcuts.md, 7).
pub fn danish_mac_reaches(key: &str) -> bool {
    let key = key.trim_start_matches(MAC_MODIFIERS);
    let single = key.chars().count() == 1;
    let plain = single && key.chars().all(char::is_alphanumeric);
    plain || MAC_NAMED.contains(&key) || ["'", "+", "-", "−", ",", ".", "<", ">"].contains(&key)
}

/// Whether `accelerator` is a bare letter, which no command takes (DESIGN.md, "Keyboard shortcuts": no single-letter
/// keys); Shift alone with a letter types a capital, so it counts as bare.
pub fn is_single_letter(accelerator: &str) -> bool {
    let key = key_of(accelerator);
    let modifiers = &accelerator[..accelerator.len() - key.len()];
    let letter = key.chars().count() == 1 && key.chars().all(char::is_alphabetic);
    let held = ["<Control>", "<Primary>", "<Alt>", "<Super>", "<Meta>"].iter().any(|modifier| modifiers.contains(modifier));
    letter && !held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danish_is_read_from_each_of_its_variants() {
        for name in ["Danish", "Danish (Macintosh)", "Danish (no dead keys)", "Danish (Windows)", "Danish (Dvorak)"] {
            assert_eq!(Layout::named(name), Layout::Danish, "{name}");
        }
        for name in ["English (US)", "German", "Norwegian", "", "English (Denmark)"] {
            assert_eq!(Layout::named(name), Layout::Standard, "{name}");
        }
    }

    #[test]
    fn the_active_layout_counts_not_the_first() {
        let names = ["English (US)", "Danish"];
        assert_eq!(Layout::of_keyboard(&names, 0), Layout::Standard);
        assert_eq!(Layout::of_keyboard(&names, 1), Layout::Danish);
        assert_eq!(Layout::of_keyboard(&names, 2), Layout::Standard, "past the end");
        assert_eq!(Layout::of_keyboard(&names, -1), Layout::Standard, "none active");
        assert_eq!(Layout::of_keyboard::<&str>(&[], 0), Layout::Standard, "no keyboard");
    }

    #[test]
    fn the_map_changes_only_what_it_names() {
        let table = &["<Control>apostrophe", "<Control>bracketleft"][..];
        assert_eq!(linux_for(Layout::Standard, Table::Composer, "quote-more", table), table);
        assert_eq!(linux_for(Layout::Danish, Table::Composer, "quote-more", table), &["<Control>apostrophe", "<Control>greater"]);
        assert_eq!(linux_for(Layout::Danish, Table::Mail, "quote-more", table), table, "another table's command of that name");
        let reply = &["<Control>r"][..];
        assert_eq!(linux_for(Layout::Danish, Table::Mail, "reply", reply), reply);
    }

    #[test]
    fn every_key_the_danish_map_gives_is_reached_without_altgr() {
        for mapped in DANISH {
            assert!(!mapped.keys.is_empty(), "{}: a mapped command keeps a key", mapped.name);
            for key in mapped.keys {
                assert!(danish_reaches(key), "{}: {key} needs AltGr on a Danish keyboard", mapped.name);
            }
        }
    }

    #[test]
    fn a_danish_mac_keyboard_reaches_what_a_mac_key_names() {
        for key in ["⌘N", "⇧⌘7", "⌘'", "⌥⌘'", "⌘+", "⌘−", "⌘,", "⌘<", "⌘Æ", "⌘Ø", "⌥⌘↑", "⌃⌥→", "⌘⌫", "⌘Return", "Escape", "⌘4"] {
            assert!(danish_mac_reaches(key), "{key}");
        }
        for key in ["⌘[", "⇧⌘]", "⌘=", "⌘{", "⌘\\"] {
            assert!(!danish_mac_reaches(key), "{key}");
        }
    }

    #[test]
    fn the_key_of_settings_back_is_reached_on_a_danish_keyboard_only_where_it_is_the_danish_one() {
        for source in ["com.apple.keylayout.Danish", "com.apple.keylayout.US"] {
            let key = cera_wire::keys::settings_back(source);
            assert_eq!(danish_mac_reaches(key), cera_wire::keys::is_danish_source(source), "{source}: {key}");
        }
    }

    #[test]
    fn single_letters_are_told_from_keys_with_a_modifier() {
        for bare in ["a", "j", "<Shift>k", "å"] {
            assert!(is_single_letter(bare), "{bare}");
        }
        for held in ["<Control>a", "<Alt>j", "<Control><Shift>k", "Delete", "F5", "<Control>1", "Return", "space"] {
            assert!(!is_single_letter(held), "{held}");
        }
    }
}
