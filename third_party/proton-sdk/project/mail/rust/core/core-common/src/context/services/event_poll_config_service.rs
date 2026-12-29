use super::Service;
use crate::CoreContextError;
use crate::event_loop::EventPollMode;
use async_trait::async_trait;
use std::time::Duration;
use tokio::sync::watch;

pub struct EventPollConfigService {
    mode: EventPollMode,
    /// The automatic interval, changeable while the event loops run; `None` in manual mode.
    interval: Option<watch::Sender<Duration>>,
}

impl EventPollConfigService {
    #[must_use]
    pub fn new(mode: EventPollMode) -> Self {
        let interval = match mode {
            EventPollMode::Automatic(duration) => Some(watch::Sender::new(duration)),
            EventPollMode::Manual => None,
        };
        Self { mode, interval }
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

    #[test]
    fn manual_mode_has_no_interval_to_change() {
        let config = EventPollConfigService::new(EventPollMode::Manual);
        assert!(!config.set_automatic_interval(Duration::from_secs(30)));
        assert!(!config.restart_automatic_interval());
        assert!(config.watch_automatic_interval().is_none());
        assert_eq!(config.mode(), EventPollMode::Manual);
    }
}
