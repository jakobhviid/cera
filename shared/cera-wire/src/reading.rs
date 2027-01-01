//! What a conversation shows besides its bodies, and the sums a body's view needs (DESIGN.md, "The conversation"): a
//! message's lock with its popover and the Proton badge, the shield with what the protection did, the column's width and
//! the fit of a wide body at the person's text size. The words are the core's (`cera_core::lock`, `cera_core::privacy`);
//! a window draws them and decides nothing.
//!
//! The sums live in the wire crate, as the time grid's do (`crate::zoom`), so the Mac's apps, which link the wire and not
//! the core, call the same functions GNOME's window calls through `cera_core::reading`.

use serde::{Deserialize, Serialize};

/// A message's lock in its head, and the popover under it (`cera_core::lock`).
///
/// - `glyph`: `closed`, `closed-tick`, `closed-pen`, `closed-warning`, `open-pen`, `open-tick`, `open-warning`.
/// - `tone`: `plain`, `blue` (encrypted end to end, not verified) or `green` (the sender is verified): Proton's colours,
///   kept so a Proton user recognises them; the shape and the words carry the meaning too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockShown {
    pub glyph: String,
    pub tone: String,
    /// The lock's words: its tooltip and the popover's title.
    pub words: String,
    /// What a screen reader says for the lock's button.
    pub spoken: String,
    /// The line under the words, where there is more to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The sender the lock was read for.
    pub sender: String,
    /// The heading over the sender's key, and its fingerprint in groups of four.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_heading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// "This key is trusted", where it is pinned in the sender's contact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted: Option<String>,
    /// The popover's button, "Trust This Key", where it is offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<String>,
    /// The Proton badge beside the sender's name, for verified mail from Proton.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<BadgeShown>,
    /// What the person pane calls the key section.
    pub pane_heading: String,
}

/// The Proton badge: its word and its tooltip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BadgeShown {
    pub title: String,
    pub said: String,
}

/// What the protection did to a message, for the shield in its head (`cera_core::privacy`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShieldShown {
    /// Block Email Trackers is on: the filled shield; else the empty one.
    pub filled: bool,
    /// The number beside it (trackers and links together, "99+" past 99); empty for none.
    pub count: String,
    /// The shield is in the accent: the protection is on and found something.
    pub accent: bool,
    /// The tooltip and the popover's title, and what a screen reader says.
    pub title: String,
    pub spoken: String,
    /// Proton's words under the title, where it has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// "Block Email Trackers…" while the protection is off: the setting, in Settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_on: Option<String>,
    /// The two rows that unfold: the trackers blocked, and the links cleaned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trackers: Option<ShieldGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<ShieldGroup>,
    /// What the core may still find (the tracker service writes as the body opens): ask again with `wait`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// A row of the shield's popover that unfolds, and what it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShieldGroup {
    pub title: String,
    pub rows: Vec<ShieldRow>,
}

/// A tracking company with the addresses of its pictures, or a link as it opens now with what it was; `copy` is what
/// its Copy button puts on the pasteboard, its tooltip `copy_tip`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShieldRow {
    pub title: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_tip: Option<String>,
}

/// The title of the button that takes back a key trusted and a sender blocked: Undo.
pub const UNDO: &str = "Undo";

/// The person pane beside the conversation (DESIGN.md, "The person pane"): the window's width, in logical pixels, from
/// which four panes (the places, the list, the conversation, the person) fit side by side; its own width; its name to a
/// screen reader; what it says before a conversation is shown; what it calls the key section. `cera_core::person_pane`
/// re-exports them for GNOME, and the Mac reads them over the client.
pub const PANE_MIN_WIDTH: u32 = 1400;
pub const PANE_WIDTH: u32 = 320;
pub const PANE_HEADING: &str = "Person";
pub const PANE_NOTHING: &str = "Choose a message to see its sender here";
pub const PANE_ENCRYPTION: &str = "Encryption";

/// How far a message's column may widen with the text size, as `(widest, where it starts to tighten)` in logical
/// pixels, at the person's text size `percentage`: 900 and 700 at 100% and below, growing above it, so a larger text
/// keeps about as many words to a line and a wide screen is used. The pane is the limit: a column is never wider than
/// what it is given (DESIGN.md, "The conversation").
pub fn column_width(percentage: i32) -> (i32, i32) {
    let percentage = percentage.clamp(100, MAX_MESSAGE_ZOOM);
    (900 * percentage / 100, 700 * percentage / 100)
}

/// The largest message text size, in percent (`cera_core::preferences::MAX_MESSAGE_ZOOM`, which reads it from here).
pub const MAX_MESSAGE_ZOOM: i32 = 300;

/// The smallest fit factor a wide body is shrunk to; past it, the reader zooms in or the body scrolls sideways. The
/// person's size is multiplied after this factor.
pub const LEAST_FIT: f64 = 0.5;

/// The total zoom of a body: the fit that shrinks a wide body (a newsletter's fixed 600-pixel table) to its view,
/// never above 1 and never below [`LEAST_FIT`], multiplied by the person's size `person` (1.0 at 100%). `zoom` and
/// `inner` describe the current total (the view's zoom, and its width in CSS pixels at it) and `content` the body's
/// own width in CSS pixels; dividing by `person` finds the fit alone, so the same measurement works at every size.
pub fn fitting_zoom(zoom: f64, content: f64, inner: f64, person: f64) -> f64 {
    if content <= 0.0 || inner <= 0.0 || person <= 0.0 {
        return zoom;
    }
    let fit = (zoom * inner / content / person).clamp(LEAST_FIT, 1.0);
    fit * person
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_widens_with_the_text_size() {
        assert_eq!(column_width(100), (900, 700));
        assert_eq!(column_width(150), (1350, 1050));
        assert_eq!(column_width(300), (2700, 2100));
        assert_eq!(column_width(50), (900, 700), "a smaller text keeps the width");
    }

    /// A 600-pixel newsletter in a 450-pixel view shrinks to fit; a body that fills its view stays; the zoom never
    /// goes under half, and the person's size multiplies the fit.
    #[test]
    fn a_wide_body_shrinks_to_fit_and_the_persons_size_multiplies() {
        assert_eq!(fitting_zoom(1.0, 600.0, 450.0, 1.0), 0.75);
        assert_eq!(fitting_zoom(0.75, 600.0, 600.0, 1.0), 0.75);
        assert_eq!(fitting_zoom(0.75, 800.0, 800.0, 1.0), 0.75);
        assert_eq!(fitting_zoom(0.75, 600.0, 1200.0, 1.0), 1.0);
        assert_eq!(fitting_zoom(1.0, 4000.0, 450.0, 1.0), LEAST_FIT);
        assert_eq!(fitting_zoom(1.5, 600.0, 450.0, 1.5), 1.5 * 0.75);
        assert_eq!(fitting_zoom(1.0, 0.0, 450.0, 1.0), 1.0, "nothing measured yet");
    }
}
