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
/// Apple keyboard, so a Danish one has ⌘<, the key beside the left Shift, which types `<` with no modifier.
pub fn settings_back(source: &str) -> &'static str {
    if is_danish_source(source) { "⌘<" } else { "⌘[" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danish_is_told_from_the_others() {
        for source in ["com.apple.keylayout.Danish", "com.apple.keylayout.DanishPro"] {
            assert!(is_danish_source(source), "{source}");
            assert_eq!(settings_back(source), "⌘<");
        }
        for source in ["com.apple.keylayout.US", "com.apple.keylayout.Norwegian", "", "com.apple.keylayout.Swedish"] {
            assert!(!is_danish_source(source), "{source}");
            assert_eq!(settings_back(source), "⌘[");
        }
    }
}
