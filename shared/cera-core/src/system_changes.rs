//! Following what the system's calendars and address books report as they change (ARCHITECTURE.md, "Calendars in from
//! the system"), in place of a run every quarter of an hour: a platform that can say when a source changed (GNOME's
//! Evolution Data Server, through a view's signals) gives a channel that rings for each change, and the source's own
//! sync runs once the changes have stopped for [`QUIET`]. The sync itself is what it always was: it reads the source
//! from the system (no request to Proton), compares it with the record and asks Proton only for what differs, so a
//! change costs Proton what the change itself costs and a ring with nothing changed costs it nothing.
//!
//! The rules, each with its test below or in `tests/core/system_follow.rs`:
//! - **Quiet first.** A burst of changes (a CalDAV calendar refreshing a thousand events) is one run, started [`QUIET`]
//!   after its last ring, or [`MOST`] after its first where the rings never stop.
//! - **Not too often.** A source is run at most once per [`MIN_GAP`], whatever it rings, so a calendar that changes all
//!   the time (a backend touching an event again and again) is a run and a pause, never a loop.
//! - **Not where a run may not start.** While the request guard has stopped anything, or on a metered connection, the
//!   change waits ([`RETRY`]) and is run when that ends: nothing is lost, nothing is asked.
//! - **What was missed is caught up.** A source whose changes were lost (the system's service restarted) is run once
//!   when it can be followed again; one that cannot be followed at all ([`Changes`] `Ok(None)`, or the service not
//!   there) is left to the timed run, which the runner keeps for the sources not followed now.
//! - **Every account is a key.** A source is followed for each account it is chosen in, and no longer once it is not.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

use crate::core::OpenAccount;

/// How long the changes of a source must have stopped before its run starts.
pub const QUIET: Duration = Duration::from_secs(5);
/// The longest a run waits for the changes to stop.
pub const MOST: Duration = Duration::from_secs(60);
/// The least time between two runs of one source that its changes ask for.
pub const MIN_GAP: Duration = Duration::from_secs(30);
/// How long before a source that could not be followed is tried again, and a run held back is asked again.
pub const RETRY: Duration = Duration::from_secs(60);

/// The times a [`Following`] waits: the constants above, or shorter ones in a test.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub quiet: Duration,
    pub most: Duration,
    pub min_gap: Duration,
    pub retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { quiet: QUIET, most: MOST, min_gap: MIN_GAP, retry: RETRY }
    }
}

/// An account's source: its user ID and the system's ID of the calendar or book. Every account is a key.
pub type Key = (String, String);

/// What a platform says of the changes of one source: a channel that rings for each change for as long as it is held
/// (it closes when the system's service goes away), `Ok(None)` where the platform cannot say, or why it cannot now.
pub type Changes = Result<Option<mpsc::Receiver<()>>, String>;

/// A runner that can be told of a source's changes.
#[async_trait::async_trait]
pub trait Followed: Send + Sync + 'static {
    /// The platform's changes of `source`.
    async fn changes(&self, source: &str) -> Changes;

    /// `source` changed, or may have: runs it for `open`'s account. False when a run may not start now (the request
    /// guard has stopped something, a metered connection), so that it is asked again later.
    fn changed(self: &Arc<Self>, open: &Arc<OpenAccount>, source: &str) -> bool;
}

/// The sources followed now, each by a task of its own.
#[derive(Default)]
pub struct Following {
    timing: Timing,
    tasks: Mutex<HashMap<Key, JoinHandle<()>>>,
    live: Arc<Mutex<HashSet<Key>>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Following {
    pub fn new(timing: Timing) -> Self {
        Self { timing, tasks: Mutex::default(), live: Arc::default() }
    }

    /// Whether the system's changes of `key` are being heard now, so the timed run leaves it alone.
    pub fn live(&self, key: &Key) -> bool {
        locked(&self.live).contains(key)
    }

    /// Follows exactly the sources `wanted` (each with the account it is chosen in): one newly wanted is followed from
    /// now, one no longer wanted is let go of, and one followed already is left as it is.
    pub fn set<R: Followed>(&self, runner: &Arc<R>, wanted: Vec<(Arc<OpenAccount>, String)>) {
        let mut tasks = locked(&self.tasks);
        let keys: HashSet<Key> = wanted.iter().map(|(open, source)| (open.user_id.clone(), source.clone())).collect();
        tasks.retain(|key, task| {
            let keep = keys.contains(key) && !task.is_finished();
            if !keep {
                task.abort();
                locked(&self.live).remove(key);
            }
            keep
        });
        for (open, source) in wanted {
            let key = (open.user_id.clone(), source);
            if tasks.contains_key(&key) {
                continue;
            }
            let task = tokio::spawn(follow_one(Arc::clone(runner), Arc::clone(&self.live), self.timing, key.clone(), Arc::downgrade(&open)));
            tasks.insert(key, task);
        }
    }

    /// Lets go of every source.
    pub fn stop(&self) {
        for (key, task) in locked(&self.tasks).drain() {
            task.abort();
            locked(&self.live).remove(&key);
        }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Hears the changes of one source until it is aborted, and asks for its runs.
async fn follow_one<R: Followed>(runner: Arc<R>, live: Arc<Mutex<HashSet<Key>>>, timing: Timing, key: Key, open: Weak<OpenAccount>) {
    let mut heard_before = false;
    loop {
        match runner.changes(&key.1).await {
            // The platform cannot say: the timed run covers it.
            Ok(None) => return,
            Err(why) => tracing::debug!(%why, source = key.1, "the changes of a system source cannot be heard yet"),
            Ok(Some(mut rings)) => {
                locked(&live).insert(key.clone());
                // Heard again after a while of not being: what was missed is run once.
                let mut due = heard_before;
                heard_before = true;
                let mut last: Option<Instant> = None;
                loop {
                    if !due && !settled(&mut rings, timing).await {
                        break;
                    }
                    due = false;
                    // Not sooner than the gap after the last run; rings meanwhile wait, as one.
                    if let Some(last) = last {
                        tokio::time::sleep_until(last + timing.min_gap).await;
                    }
                    if !ask(&runner, &open, &key.1, timing).await {
                        locked(&live).remove(&key);
                        return;
                    }
                    last = Some(Instant::now());
                }
                locked(&live).remove(&key);
            }
        }
        if open.strong_count() == 0 {
            return;
        }
        sleep(timing.retry).await;
    }
}

/// Asks for the run of `source` until it is taken, waiting while it may not start; false once the account is gone.
async fn ask<R: Followed>(runner: &Arc<R>, open: &Weak<OpenAccount>, source: &str, timing: Timing) -> bool {
    loop {
        let Some(open) = open.upgrade() else { return false };
        if runner.changed(&open, source) {
            return true;
        }
        drop(open);
        sleep(timing.retry).await;
    }
}

/// Waits for a ring and then for the rings to stop for `timing.quiet` (at most `timing.most` from the first); false
/// where the channel closed with none.
async fn settled(rings: &mut mpsc::Receiver<()>, timing: Timing) -> bool {
    if rings.recv().await.is_none() {
        return false;
    }
    let until = Instant::now() + timing.most;
    loop {
        let wait = timing.quiet.min(until.saturating_duration_since(Instant::now()));
        match timeout(wait, rings.recv()).await {
            Ok(Some(())) if Instant::now() < until => continue,
            _ => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMING: Timing = Timing { quiet: Duration::from_secs(5), most: Duration::from_secs(60), min_gap: Duration::from_secs(30), retry: Duration::from_secs(60) };

    #[tokio::test(start_paused = true)]
    async fn a_burst_of_changes_is_one_wait_that_ends_when_they_stop() {
        let (send, mut rings) = mpsc::channel(1);
        let began = Instant::now();
        tokio::spawn(async move {
            for _ in 0..4 {
                let _ = send.send(()).await;
                sleep(Duration::from_secs(3)).await;
            }
            // Held open: the rings stopped, the channel did not close.
            sleep(Duration::from_secs(600)).await;
        });
        assert!(settled(&mut rings, TIMING).await);
        // Four rings three seconds apart, then five seconds of quiet.
        assert_eq!(began.elapsed(), Duration::from_secs(3 * 3 + 5));
    }

    #[tokio::test(start_paused = true)]
    async fn changes_that_never_stop_are_waited_for_no_longer_than_the_most() {
        let (send, mut rings) = mpsc::channel(1);
        let began = Instant::now();
        tokio::spawn(async move {
            loop {
                if send.send(()).await.is_err() {
                    return;
                }
                sleep(Duration::from_secs(2)).await;
            }
        });
        assert!(settled(&mut rings, TIMING).await);
        assert_eq!(began.elapsed(), TIMING.most);
    }

    #[tokio::test(start_paused = true)]
    async fn a_channel_closed_with_no_change_is_no_change() {
        let (send, mut rings) = mpsc::channel::<()>(1);
        drop(send);
        assert!(!settled(&mut rings, TIMING).await);
    }
}
