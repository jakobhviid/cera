//! How often a draft being typed is saved to Proton (DESIGN.md, "The composer", drafts; PRINCIPLES.md, 13: never more
//! requests than the person's own use). Each change to the draft tells [`SavePace`], which says how long to wait
//! before saving it: once typing pauses for [`QUIET`], but at the latest [`MOST`] after the first change not yet
//! saved (so a long run of typing is still kept in Proton now and then), and never sooner than [`GAP`] after the last
//! save began. A keystroke never makes a request of its own. The window owns the timer; this holds the rule, so it
//! is the same on every platform and is tested against the fake Proton (`tests/core/guard.rs`).

use std::time::Duration;

/// A pause in typing after which the draft is saved.
pub const QUIET: Duration = Duration::from_millis(1500);
/// The longest typing runs on without a save.
pub const MOST: Duration = Duration::from_secs(15);
/// The least between the start of one save and the start of the next.
pub const GAP: Duration = Duration::from_secs(5);

/// Tells when to save a draft. Times are from any one clock that only goes forward, as a [`Duration`] since its
/// start (GTK's monotonic time, a test's counted seconds).
#[derive(Clone, Copy, Debug, Default)]
pub struct SavePace {
    /// When the oldest change not yet saved was made.
    first_unsaved: Option<Duration>,
    /// When the last save began.
    last_save: Option<Duration>,
}

impl SavePace {
    /// The draft changed at `now`: how long from now to save it, replacing any wait before.
    pub fn changed(&mut self, now: Duration) -> Duration {
        let first = *self.first_unsaved.get_or_insert(now);
        let by_quiet = now + QUIET;
        let by_most = first + MOST;
        let due = by_quiet.min(by_most).max(self.last_save.map_or(Duration::ZERO, |last| last + GAP));
        due.saturating_sub(now)
    }

    /// A save began at `now`: what was changed before it goes with it.
    pub fn saved(&mut self, now: Duration) {
        self.first_unsaved = None;
        self.last_save = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(seconds: f64) -> Duration {
        Duration::from_secs_f64(seconds)
    }

    #[test]
    fn one_change_is_saved_once_typing_pauses() {
        let mut pace = SavePace::default();
        assert_eq!(pace.changed(secs(10.0)), QUIET);
    }

    #[test]
    fn typing_on_is_saved_at_the_longest_wait() {
        let mut pace = SavePace::default();
        // A key every 200 ms: each moves the quiet wait on, until the longest wait cuts in.
        let mut now = secs(0.0);
        let mut wait = pace.changed(now);
        while wait == QUIET {
            now += secs(0.2);
            wait = pace.changed(now);
        }
        assert_eq!(now + wait, MOST, "saved {MOST:?} after the first change, whatever came since");
    }

    #[test]
    fn a_save_is_not_followed_by_another_within_the_gap() {
        let mut pace = SavePace::default();
        pace.changed(secs(0.0));
        pace.saved(secs(2.0));
        // A change a moment later waits out the gap, not just the pause.
        assert_eq!(pace.changed(secs(2.5)), secs(2.0) + GAP - secs(2.5));
        // That save made, a change long after waits for the pause alone.
        pace.saved(secs(7.0));
        assert_eq!(pace.changed(secs(20.0)), QUIET);
        // A change not yet saved for longer than the most is due at once.
        assert_eq!(pace.changed(secs(20.0) + MOST), Duration::ZERO);
    }

    #[test]
    fn a_change_made_while_saving_counts_from_its_own_time() {
        let mut pace = SavePace::default();
        pace.changed(secs(0.0));
        pace.saved(secs(1.5));
        let wait = pace.changed(secs(30.0));
        assert_eq!(wait, QUIET, "the first change of the next run, not of the one saved");
    }
}
