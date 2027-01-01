//! The person pane beside the conversation (DESIGN.md, "The person pane"): the rules and words both platforms read, so
//! GNOME's end-side split view and the Mac's inspector say the same. The pane shows the sender of the conversation
//! shown: their card, the key their mail is kept with (`lock`), and the actions of `one_list::person_actions`, the
//! popover's. It reads the store only and asks Proton nothing: the key is the one the message's lock read already.

/// The window's width, in logical pixels, from which four panes (the places, the list, the conversation, the person)
/// fit side by side. Under it the pane has no place and the person popover serves.
pub const MIN_WIDTH: u32 = cera_wire::reading::PANE_MIN_WIDTH;

/// The pane's width, in logical pixels.
pub const WIDTH: u32 = cera_wire::reading::PANE_WIDTH;

/// The pane's name to a screen reader.
pub const HEADING: &str = cera_wire::reading::PANE_HEADING;

/// What the pane says before a conversation is shown.
pub const NOTHING: &str = cera_wire::reading::PANE_NOTHING;

/// What it calls the key section, where the sender's mail has a lock to read.
pub const ENCRYPTION: &str = cera_wire::reading::PANE_ENCRYPTION;

/// Whether a window `width` logical pixels wide has room for the pane.
pub const fn fits(width: u32) -> bool {
    width >= MIN_WIDTH
}

/// What the commands' "applies when" reads (`commands::Context::person_pane`): none where the pane has no place (a
/// viewer, a window too narrow), else whether it shows, as the person last left it.
pub const fn state(viewer: bool, width: u32, kept: bool) -> Option<bool> {
    if viewer || !fits(width) { None } else { Some(kept) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Closed until opened, kept as the person left it; no place in a viewer or under four panes' width.
    #[test]
    fn the_pane_has_a_place_only_where_four_panes_fit() {
        assert_eq!(state(false, 1400, false), Some(false));
        assert_eq!(state(false, 1400, true), Some(true));
        assert_eq!(state(false, 1399, true), None, "the popover serves");
        assert_eq!(state(true, 2000, true), None, "a viewer has no pane");
    }
}
