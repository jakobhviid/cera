//! What follows hello, both ways. The same build is at both ends (`crate::hello`), so these change freely from one
//! build to the next, [`crate::PROTOCOL`] raised with each change.

use serde::{Deserialize, Serialize};

use crate::hello::App;
use crate::views::{Rows, View, ViewChanges};

/// An app's name for one of its open views, its own to choose; the core's answers name it.
pub type ViewId = u64;

/// An app's number for one of its commands, its own to choose; the core's answer names it.
pub type Ask = u64;

/// From an app to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ToCore {
    /// Opens a view: a snapshot comes, then its changes. Opening asks Proton nothing (rule 4).
    Open { view: ViewId, what: View },
    /// Closes a view: nothing more comes of it.
    Close { view: ViewId },
    /// Does one of the core's commands; one answer comes.
    Command { ask: Ask, command: Command },
    /// Carries `route` to the app `to`, waiting for its hello if it is not running.
    Route { to: App, route: Route },
}

/// From the core to an app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum FromCore {
    /// A view's rows, whole: first after it opens, and again in place of the changes an app fell behind on.
    Snapshot { view: ViewId, rows: Rows },
    /// What changed in a view since its last snapshot or changes.
    Changes { view: ViewId, changes: ViewChanges },
    /// A command's answer.
    Answer { ask: Ask, outcome: Outcome },
    /// Proton did not take a change the core answered done: the store is as it was, and the app says why.
    Failed { ask: Ask, words: String },
    /// A link the core carries to this app (DESIGN.md, "How the windows link").
    Routed { route: Route },
    /// The core started held, asking Proton nothing (docs/design/mac-process-model.md, 5): the one page each app
    /// shows in its window's place.
    Holding {
        words: String,
        /// The page's buttons, in order.
        offers: Vec<String>,
    },
}

/// One of the core's commands (`cera_core::commands` and its siblings): its name there, its account, the rows it is
/// for, and where they are shown. One message for every command, so a command added to the core reaches the apps
/// with no change here (rule 6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// The command's name in the core's table (`mark-read`).
    pub name: String,
    /// The account's key (Proton's user ID), for a command of one account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The rows it is for, by the IDs the views give them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<u64>,
    /// The rows are conversations (Proton's conversation mode), else messages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub threads: bool,
    /// The place the rows are shown in, by its ID in the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<u64>,
}

/// What a command came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum Outcome {
    /// The store has it, and it is on its way to Proton: `changed` are the rows it changed (none where nothing
    /// needed it, and then Proton is not asked). A later [`FromCore::Failed`] says if Proton refuses it.
    Done { changed: Vec<u64> },
    /// Not done, in the core's words.
    Refused { words: String },
}

/// A link to an app's window, delivered to the app whose window it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "route", rename_all = "kebab-case")]
pub enum Route {
    /// Bring your window forward, opening one if none is open (the menu bar item's "Mail", the Window menu's ⌥⌘1).
    Present,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_its_name_and_what_it_is_for() {
        let ask = ToCore::Command {
            ask: 7,
            command: Command { name: "mark-read".into(), account: Some("u1".into()), ids: vec![3, 4], ..Command::default() },
        };
        let json = serde_json::to_value(&ask).expect("JSON");
        assert_eq!(
            json,
            serde_json::json!({ "type": "command", "ask": 7, "command": { "name": "mark-read", "account": "u1", "ids": [3, 4] } })
        );
        assert_eq!(serde_json::from_value::<ToCore>(json).expect("read"), ask);
    }

    #[test]
    fn the_cores_messages_read_back() {
        for message in [
            FromCore::Answer { ask: 1, outcome: Outcome::Done { changed: vec![2] } },
            FromCore::Answer { ask: 2, outcome: Outcome::Refused { words: "No.".into() } },
            FromCore::Routed { route: Route::Present },
            FromCore::Holding { words: "Held.".into(), offers: vec!["Try Again".into()] },
            FromCore::Snapshot { view: 1, rows: Rows::Places(vec![]) },
        ] {
            let json = serde_json::to_string(&message).expect("JSON");
            assert_eq!(serde_json::from_str::<FromCore>(&json).expect("read"), message, "{json}");
        }
    }
}
