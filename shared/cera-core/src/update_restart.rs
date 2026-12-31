//! Restarting as the newer version once an update is installed (ARCHITECTURE.md, "Restarting for an update"). An
//! update replaces the app's files while the old version runs on, and computers are seldom restarted now, so without
//! this an old version could run for days after its owner thought it updated. Homebrew's cask asks a running Cera on
//! Linux to restart (`cera --restart-for-update`). Ported from Vox Nubis's `vox_core::update_restart`
//! (THIRD-PARTY-NOTICES.md), where a call is what a restart waits for; here it is a message on its way and an editor
//! with work in it.
//!
//! **Rules.**
//! - Asked to restart with nothing in flight, the app restarts at once.
//! - A **message on its way** (sent, with Proton's undo-send delay still running, or going out) is waited for: the
//!   restart comes as it lands, so Undo is never taken away from under a person who has just pressed Send. A message
//!   waiting for the network is not waited for: it is in the SDK's queue on disk and goes at the next start, as it
//!   does when Cera is quit.
//! - An **event or contact editor** open is waited for, until the person closes it: what is typed there is theirs
//!   to save or throw away, and a restart that did either would write to Proton what they did not choose, or lose
//!   what they typed. Nothing is asked of them and nothing is shown; the restart comes after they are done.
//! - A **composer with typing** is not waited for: a composer's draft is saved as one types and when it closes, so the
//!   restart closes each one (the draft saved, as closing does) and opens it again at the start ([`Reopen`]).
//! - A **sync or an index batch** is not waited for: they are resumable (the store is a cache and fills what is
//!   missing at the next start).
//! - It comes back as it was: with its windows where a window was shown (the ones open when it quit, as at any start),
//!   in the background (as a login starts it) where none was.
//! - Not running, it is not started: nothing asks it then.
//! - Asked again while it waits, it still waits, once.
//!
//! [`UpdateRestart`] is these rules as a pure state machine: the app tells it when it is asked and when what it waits
//! for changes, and it answers when to restart and how.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// How the app comes back after restarting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Its windows shown, the ones open when it quit.
    Window,
    /// No window, as a login starts it: the icon and the notifications as before.
    Background,
}

impl Mode {
    /// The mode for an app whose windows are shown or not.
    pub fn of(window_shown: bool) -> Self {
        if window_shown { Mode::Window } else { Mode::Background }
    }
}

/// What holds a restart, as the app finds it now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Busy {
    /// A message is on its way, and not waiting for the network.
    pub sending: bool,
    /// An event or a contact is being edited.
    pub editing: bool,
}

impl Busy {
    /// Nothing in flight.
    pub const NONE: Busy = Busy { sending: false, editing: false };

    /// Whether anything holds a restart.
    pub fn is_busy(self) -> bool {
        self.sending || self.editing
    }
}

/// What a restart that waits waits for, for the words it says (the first that holds it: a message on its way ends by
/// itself, an editor needs the person).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// A message on its way.
    Sending,
    /// An editor open.
    Editing,
}

impl Wait {
    /// What `busy` holds, if it holds anything.
    fn of(busy: Busy) -> Option<Self> {
        if busy.sending {
            Some(Wait::Sending)
        } else if busy.editing {
            Some(Wait::Editing)
        } else {
            None
        }
    }
}

/// What the app does when asked to restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Restart now, coming back in this mode.
    Now(Mode),
    /// Something is in flight: restart when it is done.
    Waiting(Wait),
}

/// Whether a restart waits for what is in flight ([`Answer`]).
#[derive(Debug, Default)]
pub struct UpdateRestart {
    waiting: bool,
}

impl UpdateRestart {
    pub fn new() -> Self {
        Self::default()
    }

    /// The app was asked to restart as the newer version.
    pub fn asked(&mut self, busy: Busy, window_shown: bool) -> Answer {
        match Wait::of(busy) {
            Some(wait) => {
                self.waiting = true;
                Answer::Waiting(wait)
            }
            None => {
                self.waiting = false;
                Answer::Now(Mode::of(window_shown))
            }
        }
    }

    /// What is in flight changed (a message landed, an editor closed): where a restart waits and nothing holds it now,
    /// the mode to restart in.
    pub fn changed(&mut self, busy: Busy, window_shown: bool) -> Option<Mode> {
        if !self.waiting || busy.is_busy() {
            return None;
        }
        self.waiting = false;
        Some(Mode::of(window_shown))
    }

    /// Whether a restart waits for what is in flight.
    pub fn is_waiting(&self) -> bool {
        self.waiting
    }
}

/// The file's name in the data folder.
pub const FILE: &str = "restart.json";

/// How long a [`Reopen`] is believed: a restart takes seconds, so a file older than this is one of a restart that did
/// not come, and opening its drafts at some later start would surprise.
pub const FRESH_SECONDS: u64 = 120;

/// A draft to open again, by its account (the user ID, AGENTS.md: every account is a key) and its local ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftRef {
    pub user_id: String,
    pub id: u64,
}

/// What the restarted app opens again that `windows.json` does not hold: the composers that were open, their drafts
/// saved as they closed, and on the Mac the apps that had a window shown (the core process opens them again, each
/// with its windows). Kept by the old version just before it starts the new one, taken (read and removed) by the new,
/// and then gone, so a later start never opens it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reopen {
    /// When it was kept, in seconds since the Unix epoch.
    pub at: u64,
    pub drafts: Vec<DraftRef>,
    /// The Mac's apps to open again (none on Linux, where one process holds every window, and none where no app had
    /// a window shown: the core comes back alone).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<cera_wire::hello::App>,
}

impl Reopen {
    /// The drafts `drafts`, kept at `now`.
    pub fn new(now: u64, drafts: Vec<DraftRef>) -> Self {
        Self { at: now, drafts, apps: Vec::new() }
    }

    /// Keeps it at `path`, whole or not at all: written beside it, then put in its place.
    pub fn keep(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec(self).map_err(io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }

    /// What was kept at `path`, which is removed: nothing where there is no file, it is damaged, or it is older than
    /// [`FRESH_SECONDS`] at `now`.
    pub fn take(path: &Path, now: u64) -> Self {
        let kept = std::fs::read(path).ok().and_then(|json| serde_json::from_slice::<Self>(&json).ok());
        let _ = std::fs::remove_file(path);
        kept.filter(|kept| now.saturating_sub(kept.at) <= FRESH_SECONDS).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENDING: Busy = Busy { sending: true, editing: false };
    const EDITING: Busy = Busy { sending: false, editing: true };

    #[test]
    fn with_nothing_in_flight_it_restarts_at_once_in_the_mode_it_was_in() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.asked(Busy::NONE, true), Answer::Now(Mode::Window));
        assert_eq!(restart.asked(Busy::NONE, false), Answer::Now(Mode::Background));
        assert!(!restart.is_waiting());
    }

    #[test]
    fn a_message_on_its_way_is_waited_for_and_the_restart_comes_as_it_lands() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.asked(SENDING, true), Answer::Waiting(Wait::Sending));
        assert!(restart.is_waiting());
        // Another message queued, a change of its own: still waiting.
        assert_eq!(restart.changed(SENDING, true), None);
        // The window was closed while it went: it comes back in the background.
        assert_eq!(restart.changed(Busy::NONE, false), Some(Mode::Background));
        assert!(!restart.is_waiting());
        // Once only.
        assert_eq!(restart.changed(Busy::NONE, false), None);
    }

    #[test]
    fn an_editor_is_waited_for_until_the_person_closes_it() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.asked(EDITING, true), Answer::Waiting(Wait::Editing));
        assert_eq!(restart.changed(EDITING, true), None);
        assert_eq!(restart.changed(Busy::NONE, true), Some(Mode::Window));
    }

    #[test]
    fn both_hold_it_until_both_are_done_and_the_message_is_what_is_said() {
        let mut restart = UpdateRestart::new();
        let both = Busy { sending: true, editing: true };
        assert_eq!(restart.asked(both, true), Answer::Waiting(Wait::Sending));
        assert_eq!(restart.changed(EDITING, true), None, "the message landed, the editor is still open");
        assert_eq!(restart.changed(Busy::NONE, true), Some(Mode::Window));
    }

    #[test]
    fn the_mode_is_the_one_when_it_restarts() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.asked(SENDING, false), Answer::Waiting(Wait::Sending));
        assert_eq!(restart.changed(Busy::NONE, true), Some(Mode::Window));
    }

    #[test]
    fn changes_that_come_and_go_without_a_request_restart_nothing() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.changed(SENDING, true), None);
        assert_eq!(restart.changed(Busy::NONE, true), None);
    }

    #[test]
    fn asked_twice_while_it_waits_it_restarts_once_after() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.asked(SENDING, true), Answer::Waiting(Wait::Sending));
        assert_eq!(restart.asked(SENDING, true), Answer::Waiting(Wait::Sending));
        assert_eq!(restart.changed(Busy::NONE, true), Some(Mode::Window));
        assert_eq!(restart.changed(Busy::NONE, true), None);
    }

    #[test]
    fn asked_again_once_free_it_restarts_at_once_and_no_longer_waits() {
        let mut restart = UpdateRestart::new();
        assert_eq!(restart.asked(EDITING, true), Answer::Waiting(Wait::Editing));
        assert_eq!(restart.asked(Busy::NONE, true), Answer::Now(Mode::Window));
        assert!(!restart.is_waiting(), "it restarts now: nothing is left to restart later");
        assert_eq!(restart.changed(Busy::NONE, true), None);
    }

    #[test]
    fn the_drafts_to_open_again_are_kept_taken_and_gone() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("data").join(FILE);
        let drafts = vec![DraftRef { user_id: "u1".into(), id: 7 }, DraftRef { user_id: "u2".into(), id: 9 }];
        Reopen::new(1_000, drafts.clone()).keep(&path).expect("kept");
        let taken = Reopen::take(&path, 1_010);
        assert_eq!(taken.drafts, drafts);
        assert!(!path.exists(), "taken once: a later start opens nothing");
        assert_eq!(Reopen::take(&path, 1_010), Reopen::default());
    }

    #[test]
    fn the_macs_apps_to_open_again_are_kept_with_the_drafts() {
        use cera_wire::hello::App;
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let kept = Reopen { apps: vec![App::Mail, App::Contacts], ..Reopen::new(1_000, vec![DraftRef { user_id: "u1".into(), id: 7 }]) };
        kept.keep(&path).expect("kept");
        assert_eq!(Reopen::take(&path, 1_001), kept);
        // Linux's file, with no apps, reads as before.
        std::fs::write(&path, br#"{"at":1000,"drafts":[]}"#).expect("written");
        assert_eq!(Reopen::take(&path, 1_001), Reopen::new(1_000, Vec::new()));
    }

    #[test]
    fn drafts_of_a_restart_that_did_not_come_are_not_opened_later() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        Reopen::new(1_000, vec![DraftRef { user_id: "u1".into(), id: 7 }]).keep(&path).expect("kept");
        assert_eq!(Reopen::take(&path, 1_000 + FRESH_SECONDS + 1), Reopen::default());
        assert!(!path.exists(), "removed all the same");
    }

    #[test]
    fn a_damaged_file_opens_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        std::fs::write(&path, b"{not json").expect("written");
        assert_eq!(Reopen::take(&path, 5), Reopen::default());
        assert!(!path.exists());
    }
}
