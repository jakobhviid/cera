//! Keys an app binds itself, that no command table holds, as the keyboard's layout reaches them (`docs/shortcuts.md`,
//! 7, "On the Mac"). The Mac's apps read the active input source's id (a fact the system gives) and ask the core's
//! words for the key; the tables' own keys are the core's `keymap` and need no map on a Danish Apple keyboard.

/// The id of a Danish Apple input source begins so ("com.apple.keylayout.Danish", "com.apple.keylayout.DanishPro").
const DANISH_SOURCE: &str = "com.apple.keylayout.Danish";

/// Whether the Mac's input source `source` (`com.apple.keylayout.US`, `com.apple.keylayout.Danish`) is a Danish one.
pub fn is_danish_source(source: &str) -> bool {
    source.starts_with(DANISH_SOURCE)
}

/// The key of Settings' Back for the input source `source`, as a Mac menu writes a key ("⌘["). `[` is ⌥8 on a Danish
/// Apple keyboard, so a Danish one has ⌘Æ, the key System Settings and Safari show for Back there (AppKit gives a menu's
/// ⌘[ that key on a Danish input source, and Forward's ⌘] is ⌘Ø; seen on macOS 27, W24P1). Not ⌘<: the system's own
/// "Cycle Through Windows" is ⌘ with the key left of Z on an ISO keyboard, which types `<` on a Danish one.
pub fn settings_back(source: &str) -> &'static str {
    if is_danish_source(source) { "⌘Æ" } else { "⌘[" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danish_is_told_from_the_others() {
        for source in ["com.apple.keylayout.Danish", "com.apple.keylayout.DanishPro"] {
            assert!(is_danish_source(source), "{source}");
            assert_eq!(settings_back(source), "⌘Æ");
        }
        for source in ["com.apple.keylayout.US", "com.apple.keylayout.Norwegian", "", "com.apple.keylayout.Swedish"] {
            assert!(!is_danish_source(source), "{source}");
            assert_eq!(settings_back(source), "⌘[");
        }
    }
}
