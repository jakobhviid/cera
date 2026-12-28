//! The timer that keeps an account's calendars current while a window shows them (ARCHITECTURE.md, "Calendar";
//! PRINCIPLES.md, 12 and 13): one task per account on the core's runtime, asking each calendar's change log when its
//! [`PollPlan`] says it is due, at Proton's pace, and sleeping until the next is due or the window says what it shows
//! now. What a poll brings rings the store's watch ([`OpenAccount::watch_calendar_store`]), and the window reads its
//! period again. Both platforms start one per account; dropping it stops it.

use std::sync::Arc;
use std::time::Instant;

use super::PollPlan;
use crate::core::OpenAccount;

/// The calendars a window shows and whether it is in use, as the follower's task reads them.
type Showing = (Vec<String>, bool);

/// Keeps one account's calendars current; dropping it stops.
pub struct Follower {
    showing: tokio::sync::watch::Sender<Showing>,
    task: tokio::task::AbortHandle,
}

impl Follower {
    /// Follows `calendars` of `account` on `runtime`: those the window shows (`show`) at the mail loop's pace while it
    /// is in use, the rest every five minutes; a calendar no view has read is never asked.
    pub fn start(account: Arc<OpenAccount>, calendars: Vec<String>, runtime: &tokio::runtime::Handle) -> Self {
        let (showing, mut told) = tokio::sync::watch::channel::<Showing>((Vec::new(), false));
        let task = runtime.spawn(async move {
            let mut plan = PollPlan::default();
            loop {
                let (shown, in_use) = told.borrow_and_update().clone();
                plan.show(shown, in_use);
                plan.follow(account.proton_pace().await);
                if let Err(error) = account.poll_due(&mut plan, &calendars).await {
                    // Offline, or Proton refusing: the calendar waits its turn, and the others theirs.
                    tracing::info!(%error, "a calendar's changes could not be asked for");
                }
                // A calendar filled whole has each event a change named brought in, so a search finds it.
                for calendar in &calendars {
                    if let Err(error) = account.bring_in_changed_whole(calendar, super::BRING_IN_GAP, &|| false).await {
                        tracing::info!(%error, "a changed calendar event could not be brought in");
                    }
                }
                let wait = plan.wait(&calendars, Instant::now());
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    changed = told.changed() => if changed.is_err() { return },
                }
            }
        });
        Self { showing, task: task.abort_handle() }
    }

    /// The calendars the window shows, and whether it is in use (on screen); a change wakes the task, so a calendar
    /// shown again is asked on its new pace at once.
    pub fn show(&self, shown: Vec<String>, in_use: bool) {
        self.showing.send_replace((shown, in_use));
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.task.abort();
    }
}
