//! An account's background work, which a Sign Out stops first (DESIGN.md, "Settings and Preferences", Sign Out…).
//!
//! The fills (`crate::running::fills`) and the loops that follow an account hold it while they run, some for minutes
//! (a paced fill of hundreds of cards). Signing the account out needs every holder gone, since its stores must close
//! before its files do, and it used to wait for them to end of themselves: up to ten seconds, then answer "still in
//! use". Now the work of an account is run through [`Work::run`], which ends it when the account is told to stop
//! ([`Work::stop_and_wait`]): the work's future is dropped at its next wait, the account it held is let go with it, and
//! the Sign Out goes on at once. A Sign Out that fails leaves the account to be opened again from its session, with
//! its work new. What was filled stays in the store; a fill asks only for what is missing, so a later
//! one carries on from there.
//!
//! A [`Work`] is one account's, in its [`crate::core::OpenAccount`]. It asks Proton nothing.

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{Notify, watch};

/// One account's background work: whether it is told to stop, and how much of it is running.
#[derive(Debug)]
pub struct Work {
    stop: watch::Sender<bool>,
    running: AtomicUsize,
    ended: Notify,
}

impl Default for Work {
    fn default() -> Self {
        Self { stop: watch::channel(false).0, running: AtomicUsize::new(0), ended: Notify::new() }
    }
}

/// Counts one piece of work as running while it is held.
struct Running<'a>(&'a Work);

impl<'a> Running<'a> {
    fn begin(work: &'a Work) -> Self {
        work.running.fetch_add(1, Ordering::SeqCst);
        Self(work)
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if self.0.running.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.ended.notify_waiters();
        }
    }
}

impl Work {
    /// Whether the account was told to stop: its work starts no more.
    pub fn is_stopping(&self) -> bool {
        *self.stop.borrow()
    }

    /// Runs `work` for the account: `None` at once if it is stopping, and `None` when it is told to stop meanwhile, the
    /// work dropped at its next wait. Otherwise the work's own answer.
    pub async fn run<F: Future>(&self, work: F) -> Option<F::Output> {
        let mut told = self.stop.subscribe();
        if *told.borrow_and_update() {
            return None;
        }
        let _running = Running::begin(self);
        tokio::select! {
            output = work => Some(output),
            _ = told.wait_for(|stopped| *stopped) => None,
        }
    }

    /// Tells the account's work to stop, and returns once what was running has let go. Work started after this is
    /// never run. Idempotent.
    pub async fn stop_and_wait(&self) {
        self.stop.send_replace(true);
        loop {
            let ended = self.ended.notified();
            tokio::pin!(ended);
            // Registered before the count is looked at, so an end between the two is not missed.
            ended.as_mut().enable();
            if self.running.load(Ordering::SeqCst) == 0 {
                return;
            }
            ended.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn work_runs_to_its_end_unless_told_to_stop() {
        let work = Work::default();
        assert_eq!(work.run(async { 7 }).await, Some(7));
        assert!(!work.is_stopping());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_ends_what_runs_at_once_and_waits_for_it_to_let_go() {
        let work = Arc::new(Work::default());
        let held = Arc::new(());
        let (runner, kept) = (Arc::clone(&work), Arc::clone(&held));
        let task = tokio::spawn(async move { runner.run(async move { tokio::time::sleep(Duration::from_secs(3600)).await; drop(kept) }).await });
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&held), 2, "the work holds what it was given");
        work.stop_and_wait().await;
        assert_eq!(Arc::strong_count(&held), 1, "it let go before the stop returned");
        assert_eq!(task.await.expect("joined"), None, "it was stopped, not finished");
        assert_eq!(work.run(async { 1 }).await, None, "no work starts after a stop");
    }
}
