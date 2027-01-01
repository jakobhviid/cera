use super::Service;
use crate::CoreContextError;
use crate::event_loop::EventPollMode;
use crate::background_work::{BackgroundWork, Busy};
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

pub struct EventPollConfigService {
    mode: EventPollMode,
    /// The automatic interval, changeable while the event loops run; `None` in manual mode.
    interval: Option<watch::Sender<Duration>>,
    /// (Cera, patch 0032.) Whether the event loops' clock is held: each polls when it starts and then at each
    /// [`Self::tick`], never by its timer.
    held: AtomicBool,
    /// (Cera, patch 0032.) Where each running event loop hears a tick, with the work it is due to do.
    ticks: parking_lot::Mutex<Vec<mpsc::UnboundedSender<Busy>>>,
}

impl EventPollConfigService {
    #[must_use]
    pub fn new(mode: EventPollMode) -> Self {
        let interval = match mode {
            EventPollMode::Automatic(duration) => Some(watch::Sender::new(duration)),
            EventPollMode::Manual => None,
        };
        Self {
            mode,
            interval,
            held: AtomicBool::new(false),
            ticks: parking_lot::Mutex::default(),
        }
    }

    /// Holds the event loops' clock: from now each loop polls only at a [`Self::tick`] (and when the app comes to the
    /// foreground), never by its timer, though each still polls when it starts. The interval stays what it is, and
    /// changes as before. For a test that counts requests: the loops are measured, at a pace the test sets, never at
    /// the machine's.
    ///
    /// (Cera, patch 0032.)
    pub fn hold(&self) {
        self.held.store(true, Ordering::SeqCst);
    }

    /// Whether the event loops' clock is held ([`Self::hold`]).
    ///
    /// (Cera, patch 0032.)
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    /// Makes every running event loop poll now, as its timer would, and the feature flags' first round go on if it
    /// still waits for an account; each counts as `work` until it has queued its poll. Returns how many it reached.
    ///
    /// (Cera, patch 0032.)
    pub fn tick(&self, work: &BackgroundWork) -> usize {
        let mut ticks = self.ticks.lock();
        ticks.retain(|tick| tick.send(work.busy()).is_ok());
        ticks.len()
    }

    /// Where a running event loop hears each [`Self::tick`].
    ///
    /// (Cera, patch 0032.)
    #[must_use]
    pub fn subscribe_ticks(&self) -> mpsc::UnboundedReceiver<Busy> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.ticks.lock().push(sender);
        receiver
    }

    #[must_use]
    pub fn mode(&self) -> EventPollMode {
        match &self.interval {
            Some(interval) => EventPollMode::Automatic(*interval.borrow()),
            None => self.mode,
        }
    }

    #[must_use]
    pub fn is_manual(&self) -> bool {
        matches!(self.mode, EventPollMode::Manual)
    }

    #[must_use]
    pub fn is_automatic(&self) -> bool {
        matches!(self.mode, EventPollMode::Automatic(_))
    }

    #[must_use]
    pub fn automatic_interval(&self) -> Option<Duration> {
        self.interval.as_ref().map(|interval| *interval.borrow())
    }

    /// Changes the automatic interval of every running event loop: each polls next one new interval from now.
    /// Returns false, changing nothing, in manual mode.
    pub fn set_automatic_interval(&self, duration: Duration) -> bool {
        match &self.interval {
            Some(interval) => {
                interval.send_if_modified(|current| {
                    let changed = *current != duration;
                    *current = duration;
                    changed
                });
                true
            }
            None => false,
        }
    }

    /// Restarts every running event loop's timer at the interval it has: each polls next one interval from now, as
    /// after a poll asked of all of them outside their timers. Returns false, doing nothing, in manual mode.
    pub fn restart_automatic_interval(&self) -> bool {
        match &self.interval {
            Some(interval) => {
                interval.send_modify(|_| {});
                true
            }
            None => false,
        }
    }

    /// Follows the automatic interval; `None` in manual mode.
    #[must_use]
    pub fn watch_automatic_interval(&self) -> Option<watch::Receiver<Duration>> {
        self.interval.as_ref().map(watch::Sender::subscribe)
    }
}

#[async_trait]
impl Service for EventPollConfigService {
    type Error = CoreContextError;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_automatic_interval_changes_while_watched() {
        let config = EventPollConfigService::new(EventPollMode::Automatic(Duration::from_secs(30)));
        let mut watched = config.watch_automatic_interval().unwrap();
        assert_eq!(*watched.borrow_and_update(), Duration::from_secs(30));

        assert!(config.set_automatic_interval(Duration::from_secs(300)));
        watched.changed().await.unwrap();
        assert_eq!(*watched.borrow_and_update(), Duration::from_secs(300));
        assert_eq!(config.mode(), EventPollMode::Automatic(Duration::from_secs(300)));
        assert_eq!(config.automatic_interval(), Some(Duration::from_secs(300)));

        // Setting the same interval again wakes nobody.
        assert!(config.set_automatic_interval(Duration::from_secs(300)));
        assert!(!watched.has_changed().unwrap());

        // A restart wakes every loop with the interval it has.
        assert!(config.restart_automatic_interval());
        watched.changed().await.unwrap();
        assert_eq!(*watched.borrow_and_update(), Duration::from_secs(300));
    }

    #[tokio::test]
    async fn a_held_clock_ticks_each_loop_with_its_work() {
        let config = EventPollConfigService::new(EventPollMode::Automatic(Duration::from_secs(30)));
        let work = BackgroundWork::default();
        assert!(!config.is_held());
        config.hold();
        assert!(config.is_held());
        let mut first = config.subscribe_ticks();
        let second = config.subscribe_ticks();
        assert_eq!(config.tick(&work), 2);
        assert_eq!(work.running(), 2, "each loop's poll is due");
        drop(first.recv().await.unwrap());
        assert_eq!(work.running(), 1);
        drop(second);
        assert_eq!(work.running(), 0, "a loop gone takes its tick with it");
        assert_eq!(config.tick(&work), 1, "a loop gone is not ticked");
        assert_eq!(work.running(), 1);
        assert_eq!(config.automatic_interval(), Some(Duration::from_secs(30)), "the interval stays");
    }

    #[test]
    fn manual_mode_has_no_interval_to_change() {
        let config = EventPollConfigService::new(EventPollMode::Manual);
        assert!(!config.set_automatic_interval(Duration::from_secs(30)));
        assert!(!config.restart_automatic_interval());
        assert!(config.watch_automatic_interval().is_none());
        assert_eq!(config.mode(), EventPollMode::Manual);
    }
}
