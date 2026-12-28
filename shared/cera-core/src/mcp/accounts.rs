//! Which accounts an AI agent sees (DESIGN.md, "Settings and Preferences", AI Agents): a switch per account under
//! Allow AI Agents, all off at first (the orchestrator's choice, 2026-12-28, pending the maintainer), kept on this
//! computer by account, so an account signed in later is unseen until the person turns it on. Kept apart from
//! `settings.json`, whose settings speak of no account (AGENTS.md: every account is a key).

use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::core::OpenAccount;

/// The file in the data folder.
pub const FILE: &str = "ai-agents.json";

/// The accounts the person lets an agent see, by Proton's user ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAccounts {
    #[serde(default)]
    seen: BTreeSet<String>,
}

impl AgentAccounts {
    /// The choice kept at `path`; none seen where the file is missing or cannot be read.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
    }

    /// Keeps the choice at `path`, whole or not at all.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }

    /// Whether an agent sees the account `user_id`.
    pub fn sees(&self, user_id: &str) -> bool {
        self.seen.contains(user_id)
    }

    /// Lets an agent see the account `user_id`, or not.
    pub fn set(&mut self, user_id: &str, seen: bool) {
        if seen {
            self.seen.insert(user_id.to_owned());
        } else {
            self.seen.remove(user_id);
        }
    }

    /// Forgets an account signed out of Cera, so one signed in again starts unseen.
    pub fn forget(&mut self, user_id: &str) {
        self.seen.remove(user_id);
    }
}

/// An open account an agent sees: its user ID (the tools' `account`), the label the windows give it, its address.
#[derive(Clone)]
pub struct Seen {
    pub label: String,
    pub address: Option<String>,
    pub open: Arc<OpenAccount>,
}

impl Seen {
    pub fn user_id(&self) -> &str {
        &self.open.user_id
    }
}

impl std::fmt::Debug for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seen").field("user_id", &self.open.user_id).field("label", &self.label).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_account_starts_unseen_and_the_choice_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let mut chosen = AgentAccounts::load(&path);
        assert!(!chosen.sees("jane"), "none seen at first");
        chosen.set("jane", true);
        chosen.save(&path).expect("kept");
        let kept = AgentAccounts::load(&path);
        assert!(kept.sees("jane") && !kept.sees("john"));
        let mut kept = kept;
        kept.set("jane", false);
        assert!(!kept.sees("jane"));
        kept.set("john", true);
        kept.forget("john");
        assert!(!kept.sees("john"));
        std::fs::write(&path, b"not json").expect("written");
        assert_eq!(AgentAccounts::load(&path), AgentAccounts::default(), "a file that cannot be read sees none");
    }
}
