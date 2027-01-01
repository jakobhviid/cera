//! The SDK's background work, counted (Cera, patch 0032).
//!
//! Some of what the SDK asks Proton is asked after the call that caused it has returned: the event loop's poll,
//! queued when the loop starts and at each tick of its clock; the prefetch of what a list or an event names, handed to
//! the prefetch task, which queues it as actions; a list's page, asked by the mail scroller's sync task; an opened
//! account's feature flags, asked by their own task. Each holds a [`Busy`] from the moment it is due, taken in the call
//! or task that makes it due before that one lets go of its own, until it has made its requests or queued the actions
//! that will make them. So a reader that sees nothing running here, nothing in the action queue and no request on its
//! way knows that every request already caused has been made, whatever the machine's load: no quiet period is waited
//! for. What a change to the store causes is not counted: a change to the store should cause no request.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::watch;

/// The count of the SDK's background work of one context, every account's.
#[derive(Clone, Debug)]
pub struct BackgroundWork(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    running: AtomicUsize,
    /// Changes with every start and end of a piece of work.
    changes: watch::Sender<u64>,
}

impl Default for BackgroundWork {
    fn default() -> Self {
        Self(Arc::new(Inner {
            running: AtomicUsize::new(0),
            changes: watch::Sender::new(0),
        }))
    }
}

impl BackgroundWork {
    /// A piece of work begun: it counts as running until the [`Busy`] is dropped.
    pub fn busy(&self) -> Busy {
        self.0.running.fetch_add(1, Ordering::SeqCst);
        self.0.changes.send_modify(|changes| *changes = changes.wrapping_add(1));
        Busy(Arc::clone(&self.0))
    }

    /// How many pieces of work are running now.
    #[must_use]
    pub fn running(&self) -> usize {
        self.0.running.load(Ordering::SeqCst)
    }

    /// Follows every start and end of a piece of work.
    #[must_use]
    pub fn watch(&self) -> watch::Receiver<u64> {
        self.0.changes.subscribe()
    }
}

/// A piece of the SDK's background work, running while held.
#[derive(Debug)]
#[must_use = "the work counts as running only while its Busy is held"]
pub struct Busy(Arc<Inner>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::SeqCst);
        self.0.changes.send_modify(|changes| *changes = changes.wrapping_add(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn work_runs_while_its_busy_is_held() {
        let work = BackgroundWork::default();
        let mut changes = work.watch();
        assert_eq!(work.running(), 0);
        let first = work.busy();
        let second = work.clone().busy();
        assert_eq!(work.running(), 2);
        assert!(changes.has_changed().unwrap());
        changes.borrow_and_update();
        drop(first);
        assert_eq!(work.running(), 1);
        assert!(changes.has_changed().unwrap());
        drop(second);
        assert_eq!(work.running(), 0);
    }
}
