//! The Interface group's state (ARCHITECTURE.md, "Cera for AI agents", Interface): what `get_state` answers, built
//! here from what each platform says its windows show, so both answer in one shape. It names only the accounts the
//! agent sees; the others are a count.

use serde::Serialize;
use serde_json::{Value, json};

use super::accounts::Seen;

/// One of Cera's windows as the platform says it shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WindowShown {
    /// What it is: mail, viewer (a message in a window of its own), calendar, contacts, preferences, composer or
    /// other.
    pub window: &'static str,
    pub width: i32,
    pub height: i32,
    /// It is the one in front.
    pub front: bool,
    /// What it shows, in the window's own words (Mail's place and message, the Calendar's view and days); never an
    /// account the agent does not see.
    pub shows: Value,
}

/// What `get_state` answers: Cera's version and platform, the accounts seen and how many others, the windows.
pub fn state(platform: &str, seen: &[Seen], others: usize, windows: &[WindowShown]) -> Value {
    json!({
        "app": "Cera for Proton (unofficial)",
        "version": crate::product::VERSION,
        "build": crate::product::BUILD,
        "platform": platform,
        "accounts": seen.iter().map(|seen| json!({
            "id": seen.user_id(),
            "label": seen.label,
            "online": !seen.open.offline(),
        })).collect::<Vec<_>>(),
        "otherAccounts": others,
        "windows": windows,
    })
}
