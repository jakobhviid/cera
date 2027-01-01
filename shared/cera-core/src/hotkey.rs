//! The Mac's global key for Go To (DESIGN.md, "Go To from anywhere"; docs/shortcuts.md, "Outside Cera's windows"; the
//! Settings row "Go To from Anywhere"). **Cera binds none by itself**: it is off until the person records a key in
//! Settings, and it is never one of Cera's own. What a key may be is decided here, once, for the row that records it and
//! for the process that registers it; the Mac registers what is kept and says only that it was pressed.
//!
//! A key is written as the Mac's menus write a key (`⌃⌥Space`, `⇧⌘J`): the modifiers in Apple's order, then the key. It
//! needs ⌘, ⌃ or ⌥, so it never takes a key a person types with; and it is refused when it is one of Cera's own keys in
//! any app (it would take the key from the window in front), or one the system keeps (Spotlight, Siri, the
//! screenshot keys, the Dock's).

/// The modifiers of a Mac key, in the order the Mac writes them.
pub const MODIFIERS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

/// Keys a Mac menu names with a word: what a key stands for besides a letter, a digit or a mark.
const NAMED: &[&str] = &[
    "Space", "Return", "Tab", "Escape", "Delete", "↑", "↓", "←", "→", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11",
    "F12", "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20",
];

/// The marks a key may be, beside letters and digits: those of the keyboards' main blocks, a Danish, German or French
/// layout's own among them (the ISO key's `<`, the `§` and `½` keys, the accents' keys).
const MARKS: &[char] = &['\'', '+', '-', ',', '.', '/', ';', '[', ']', '=', '\\', '`', '<', '>', '§', '½', '´', '¨', '^', '°', '#', '$', '*', '!'];

/// Keys the system keeps for itself, which a global key would fight (docs/shortcuts.md, section 3, "macOS").
const SYSTEM: &[&str] = &[
    "⌘Space", "⌥⌘Space", "⇧⌘Space", "⌃⌘Space", "⌘Tab", "⇧⌘Tab", "⌘`", "⌃⌘Q", "⌃⌘D", "⌥⌘D", "⌥⌘Escape", "⇧⌘Q", "⇧⌘3", "⇧⌘4", "⇧⌘5",
    "⌃F1", "⌃F2", "⌃F3", "⌃F4", "⌃F5", "⌃F6", "⌃F7", "⌃↑", "⌃↓", "⌃←", "⌃→", "⌘Escape",
];

/// Keys of Cera's apps beyond the command tables': the app's own menu and the windows' (docs/shortcuts.md, section 2).
const OF_THE_APPS: &[&str] = &["⌘,", "⌘Q", "⌘H", "⌥⌘H", "⌘W", "⌘M", "⌘K", "⇧⌘K", "⌥⌘1", "⌥⌘2", "⌥⌘3", "⌃1", "⌃2", "⌃3", "⌃4"];

/// Why a key is not taken, in words for the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a key at all (nothing, or something a keyboard has no key for).
    NotAKey,
    /// No ⌘, ⌃ or ⌥ with it: it would take a key a person types with.
    NoModifier,
    /// A key the system keeps.
    System,
    /// A key Cera's apps use, and the command that has it.
    Cera(String),
}

impl Refused {
    /// What the row says.
    pub fn words(&self) -> String {
        match self {
            Refused::NotAKey => "That is not a key Cera can use. Press a key with ⌘, ⌃ or ⌥.".to_owned(),
            Refused::NoModifier => "A key for Go To needs ⌘, ⌃ or ⌥ with it, so it takes nothing you type. Press it again with one.".to_owned(),
            Refused::System => "macOS keeps that key for itself. Press another.".to_owned(),
            Refused::Cera(command) => format!("Cera's apps use that key for {command}. Press another."),
        }
    }
}

/// `key` as the Mac writes it: the modifiers in the Mac's order, the key in capitals; none where it is not a key.
pub fn canonical(key: &str) -> Option<String> {
    let mut held = [false; 4];
    let mut rest = key.trim();
    while let Some(first) = rest.chars().next() {
        match MODIFIERS.iter().position(|modifier| *modifier == first) {
            Some(at) => {
                held[at] = true;
                rest = &rest[first.len_utf8()..];
            }
            None => break,
        }
    }
    let named = NAMED.iter().find(|name| name.eq_ignore_ascii_case(rest));
    let named = named.copied().or(match rest {
        "⎋" => Some("Escape"),
        "↩" => Some("Return"),
        "⌫" => Some("Delete"),
        _ => None,
    });
    let key = match named {
        Some(name) => name.to_owned(),
        None => {
            let mut letters = rest.chars();
            let (Some(one), None) = (letters.next(), letters.next()) else { return None };
            // The minus sign a menu draws is the hyphen's key.
            let one = if one == '−' { '-' } else { one };
            // A letter of any layout's keys (Æ, Ø and Å on a Danish keyboard, É on a French one), in capitals as a Mac
            // menu writes it; a letter with no one capital (ß) as it is.
            if one.is_alphanumeric() {
                let mut upper = one.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(capital), None) => capital.to_string(),
                    _ => one.to_string(),
                }
            } else if MARKS.contains(&one) {
                one.to_string()
            } else {
                return None;
            }
        }
    };
    let modifiers: String = MODIFIERS.iter().zip(held).filter_map(|(modifier, held)| held.then_some(*modifier)).collect();
    Some(format!("{modifiers}{key}"))
}

/// Whether `key` (canonical) holds ⌘, ⌃ or ⌥.
fn has_modifier(key: &str) -> bool {
    key.chars().any(|character| ['⌃', '⌥', '⌘'].contains(&character))
}

/// The commands of Cera's apps that have the Mac key `key`: the name of one, none where no key of Cera's is it.
fn used_by(key: &str) -> Option<String> {
    let same = |other: &str| canonical(other).as_deref() == Some(key);
    if let Some(found) = crate::commands::COMMANDS.iter().find(|command| command.mac.is_some_and(same)) {
        return Some(found.title.to_owned());
    }
    if let Some(found) = crate::calendar_commands::COMMANDS.iter().find(|command| command.mac.is_some_and(same)) {
        return Some(found.shortcut_title().unwrap_or_else(|| found.name.to_owned()));
    }
    if let Some(found) = crate::contacts_commands::COMMANDS.iter().find(|command| command.mac.is_some_and(same)) {
        return Some(found.shortcut_title().unwrap_or_else(|| found.name.to_owned()));
    }
    OF_THE_APPS.iter().any(|other| same(other)).then(|| "its own menus".to_owned())
}

/// The key Go To from Anywhere may be, as the Mac writes it; or why it may not. The one rule for the row that records it
/// and the process that registers what is kept.
pub fn check(key: &str) -> Result<String, Refused> {
    let key = canonical(key).ok_or(Refused::NotAKey)?;
    if !has_modifier(&key) {
        return Err(Refused::NoModifier);
    }
    if SYSTEM.iter().any(|system| canonical(system).as_deref() == Some(key.as_str())) {
        return Err(Refused::System);
    }
    match used_by(&key) {
        Some(command) => Err(Refused::Cera(command)),
        None => Ok(key),
    }
}

/// What a row says of the key kept: the key as the Mac writes it, or "Not Set" (the switch is off: Cera binds none).
pub fn words(kept: &str) -> String {
    canonical(kept).unwrap_or_else(|| "Not Set".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_written_as_the_mac_writes_it() {
        assert_eq!(canonical("⌘⌥ space").as_deref(), None, "a space inside is no key");
        assert_eq!(canonical("⌘⌥Space").as_deref(), Some("⌥⌘Space"));
        assert_eq!(canonical("⌥⌃j").as_deref(), Some("⌃⌥J"));
        assert_eq!(canonical("⇧⌘7").as_deref(), Some("⇧⌘7"));
        assert_eq!(canonical("⌃F5").as_deref(), Some("⌃F5"));
        assert_eq!(canonical("⌘↩").as_deref(), Some("⌘Return"));
        assert_eq!(canonical("⌘'").as_deref(), Some("⌘'"));
        assert_eq!(canonical(""), None);
        assert_eq!(canonical("⌘"), None);
        assert_eq!(canonical("⌘JK"), None);
        assert_eq!(canonical("⌘é").as_deref(), Some("⌘É"), "a French keyboard's key");
        assert_eq!(canonical("⌃⌥æ").as_deref(), Some("⌃⌥Æ"), "a Danish keyboard's keys");
        assert_eq!(canonical("⌃⌥ø").as_deref(), Some("⌃⌥Ø"));
        assert_eq!(canonical("⌃⌥å").as_deref(), Some("⌃⌥Å"));
        assert_eq!(canonical("⌃⌥<").as_deref(), Some("⌃⌥<"), "the ISO key");
        assert_eq!(canonical("⌃⌥½").as_deref(), Some("⌃⌥½"));
        assert_eq!(canonical("⌘\u{1b}"), None, "a control character is no key");
    }

    #[test]
    fn a_key_needs_command_control_or_option_and_is_never_cera_s_own_or_the_system_s() {
        assert_eq!(check("J"), Err(Refused::NoModifier));
        assert_eq!(check("⇧J"), Err(Refused::NoModifier), "Shift alone types a capital");
        assert_eq!(check("⇧F5"), Err(Refused::NoModifier));
        assert_eq!(check(""), Err(Refused::NotAKey));
        assert_eq!(check("⌘Space"), Err(Refused::System), "Spotlight's");
        assert_eq!(check("⇧⌘Space"), Err(Refused::System), "Siri's");
        assert_eq!(check("⌃⌘Q"), Err(Refused::System));
        assert_eq!(check("⌘K"), Err(Refused::Cera("its own menus".to_owned())), "Go To's own key in the windows");
        assert_eq!(check("⌘R"), Err(Refused::Cera("Reply".to_owned())));
        assert_eq!(check("⌥⌘Space"), Err(Refused::System));
        assert_eq!(check("⌃⌥Space"), Ok("⌃⌥Space".to_owned()));
        assert_eq!(check("⌥⌃space"), Ok("⌃⌥Space".to_owned()));
        assert_eq!(check("⌃⌥J"), Ok("⌃⌥J".to_owned()));
    }

    #[test]
    fn no_key_of_cera_s_apps_is_taken_and_the_words_follow_the_key_kept() {
        for definition in crate::commands::COMMANDS {
            if let Some(key) = definition.mac
                && has_modifier(&canonical(key).expect("a key"))
            {
                // Two commands may share a key (Mark as Read and Unread, by the message in view): the first is named.
                let first = crate::commands::COMMANDS.iter().find(|other| other.mac.and_then(canonical) == canonical(key)).expect("itself");
                assert_eq!(check(key), Err(Refused::Cera(first.title.to_owned())), "{key}");
            }
        }
        assert_eq!(words("⌥⌃J"), "⌃⌥J");
        assert_eq!(words(""), "Not Set");
        assert_eq!(words("nonsense key"), "Not Set");
    }
}
