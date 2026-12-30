//! A core that keeps stopping holds back (docs/design/mac-process-model.md, 5): each start is noted in `starts.json`
//! in the data folder and marked once it ends cleanly, and a start that finds [`HOLD_AFTER`] starts within
//! [`WITHIN`] that did not end cleanly starts held: it opens no session and asks Proton nothing, and serves one page
//! to the apps. Each start otherwise costs a refresh and a poll per account, and an app reconnecting to a core that
//! crashes must never drive that as a loop against Proton (AGENTS.md: the loop of 2026-12-27).
//!
//! The file holds when each start was and whether it ended cleanly, nothing of an account.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file's name in the data folder.
pub const FILE: &str = "starts.json";

/// How many unclean ends hold the next start back.
pub const HOLD_AFTER: usize = 3;

/// Within how many seconds of the start they count.
pub const WITHIN: i64 = 10 * 60;

/// What the held page says, and its buttons.
pub const HELD_WORDS: &str = "Cera stopped three times in ten minutes and is holding back.";
pub const HELD_OFFERS: [&str; 2] = ["Try Again", "Copy Troubleshooting Information"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Noted {
    /// Unix seconds.
    at: i64,
    clean: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    starts: Vec<Noted>,
}

/// This run's start, noted. Dropped without [`Start::ended_cleanly`], it stays an unclean end, as a crash leaves it.
#[derive(Debug)]
pub struct Start {
    path: PathBuf,
    at: i64,
    held: bool,
}

/// Notes a start at `now` (Unix seconds) in `data`, and says whether it is held. A file that cannot be read counts
/// no start against this one; one that cannot be written is said in the log, and the start goes on.
pub fn begin(data: &Path, now: i64) -> Start {
    let path = data.join(FILE);
    let mut kept = load(&path);
    kept.starts.retain(|start| start.at > now - WITHIN && start.at <= now);
    let held = kept.starts.iter().filter(|start| !start.clean).count() >= HOLD_AFTER;
    kept.starts.push(Noted { at: now, clean: false });
    save(&path, &kept);
    if held {
        tracing::warn!("Cera stopped {HOLD_AFTER} times in ten minutes: this start holds back, asking Proton nothing");
    }
    Start { path, at: now, held }
}

impl Start {
    /// Whether this start holds back.
    pub fn held(&self) -> bool {
        self.held
    }

    /// The person's Try Again: the unclean ends are forgiven, and the next start opens as usual.
    pub fn forgive(&mut self) {
        let mut kept = load(&self.path);
        for start in &mut kept.starts {
            start.clean = true;
        }
        save(&self.path, &kept);
        self.held = false;
    }

    /// The run ended as it should (Quit Cera, or an update's restart).
    pub fn ended_cleanly(self) {
        let mut kept = load(&self.path);
        if let Some(start) = kept.starts.iter_mut().rev().find(|start| start.at == self.at) {
            start.clean = true;
        }
        save(&self.path, &kept);
    }
}

fn load(path: &Path) -> Kept {
    std::fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn save(path: &Path, kept: &Kept) {
    let written = (|| {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec(kept).map_err(std::io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    })();
    if let Err(error) = written {
        tracing::warn!(%error, "the starts could not be noted");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_unclean_ends_in_ten_minutes_hold_the_next_start() {
        let folder = tempfile::tempdir().expect("a folder");
        for at in [0, 60, 120] {
            assert!(!begin(folder.path(), at).held(), "a crash or two is not yet a loop");
        }
        let held = begin(folder.path(), 180);
        assert!(held.held(), "the fourth start in ten minutes, after three that did not end cleanly");
        // Quitting a held start cleanly does not lift it within the ten minutes.
        held.ended_cleanly();
        assert!(begin(folder.path(), 200).held());
        // Ten minutes after the first ones, the start opens again.
        assert!(!begin(folder.path(), 200 + WITHIN).held());
    }

    #[test]
    fn clean_ends_never_hold_and_try_again_forgives() {
        let folder = tempfile::tempdir().expect("a folder");
        for at in 0..5 {
            begin(folder.path(), at).ended_cleanly();
        }
        assert!(!begin(folder.path(), 10).held(), "quitting and opening again is not stopping");
        for at in [11, 12] {
            begin(folder.path(), at);
        }
        let mut held = begin(folder.path(), 13);
        assert!(held.held());
        held.forgive();
        assert!(!held.held());
        assert!(!begin(folder.path(), 14).held(), "forgiven: the next start opens");
    }
}
