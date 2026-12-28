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
        let changed = secs(10.0);
        let due = changed + pace.changed(changed);
        assert_eq!(due, changed + QUIET);
        pace.saved(due);
        assert!(pace.first_unsaved.is_none());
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

    #[test]
    fn a_pause_just_under_or_over_the_quiet_wait() {
        let start = secs(10.0);
        let epsilon = Duration::from_millis(1);

        let mut under = SavePace::default();
        let first_due = start + under.changed(start);
        let next = start + QUIET - epsilon;
        assert!(first_due > next);
        let wait = under.changed(next);
        assert_eq!(next + wait, next + QUIET);
        assert!(next + wait > first_due);

        let mut over = SavePace::default();
        let first_due = start + over.changed(start);
        let next = start + QUIET + epsilon;
        assert!(first_due < next);
        over.saved(first_due);
        assert_eq!(first_due, start + QUIET);
        assert_eq!(over.changed(next), GAP - epsilon);
    }

    #[test]
    fn a_pause_after_a_save_waits_for_the_gap() {
        let mut pace = SavePace::default();
        pace.changed(Duration::ZERO);
        pace.saved(secs(2.0));
        let changed = secs(2.5);
        let due = changed + pace.changed(changed);
        assert_eq!(due, secs(7.0));
        assert!(due >= secs(2.0) + GAP);
        pace.saved(due);
        assert_eq!(pace.last_save, Some(secs(7.0)));
    }

    #[test]
    fn a_minute_of_typing_saves_about_every_fifteen_seconds() {
        let mut pace = SavePace::default();
        let mut now = Duration::ZERO;
        let mut due = Some(now + pace.changed(now));
        let mut saved_at = Vec::new();

        // A due timer fires before the next key, as it does in the window.
        for _ in 0..600 {
            let next = now + Duration::from_millis(100);
            if let Some(at) = due.filter(|at| *at <= next) {
                pace.saved(at);
                saved_at.push(at);
            }
            now = next;
            due = Some(now + pace.changed(now));
        }
        if let Some(at) = due {
            pace.saved(at);
            saved_at.push(at);
        }

        // The key at 60 s follows the save at 60 s, so its pause waits out the gap.
        assert_eq!(
            saved_at.as_slice(),
            &[secs(15.0), secs(30.0), secs(45.0), secs(60.0), secs(65.0)]
        );
        for pair in saved_at.windows(2) {
            assert!(pair[1] - pair[0] >= GAP, "two saves {:?} apart", pair);
        }
    }

    #[test]
    fn many_pauses_in_a_row_each_save_once() {
        let mut pace = SavePace::default();
        let mut saved_at = Vec::new();
        for index in 0..6 {
            let changed = secs(10.0 + f64::from(index) * 10.0);
            let due = changed + pace.changed(changed);
            assert_eq!(due, changed + QUIET);
            pace.saved(due);
            saved_at.push(due);
        }
        assert_eq!(saved_at.len(), 6);
        for pair in saved_at.windows(2) {
            assert!(pair[1] - pair[0] >= GAP, "two saves {:?} apart", pair);
        }
    }

    #[test]
    fn typing_stopping_exactly_at_the_longest_deadline_saves_at_once() {
        let mut pace = SavePace::default();
        let mut now = Duration::ZERO;
        let mut due = now + pace.changed(now);
        while due < MOST {
            now += Duration::from_millis(200);
            due = now + pace.changed(now);
        }
        assert_eq!(due, MOST);
        pace.saved(due);
        assert_eq!(pace.last_save, Some(MOST));
    }

    #[test]
    fn nothing_typed_since_the_last_save_leaves_no_pending_change() {
        let mut pace = SavePace::default();
        pace.changed(Duration::ZERO);
        pace.saved(QUIET);
        assert!(pace.first_unsaved.is_none());
        assert_eq!(pace.last_save, Some(QUIET));
    }
}
