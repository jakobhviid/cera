//! Knowing that the core's work is done without waiting for a quiet moment (ARCHITECTURE.md, "The request guard",
//! "Counting requests").
//!
//! Some of what the core asks Proton is asked after the call that caused it has returned: the event loops' polls, the
//! prefetch of what a list or an event names, a list's next page, an opened account's feature flags. A count taken
//! when Proton has been quiet for a while is wrong on a loaded machine, where that work can come later than any wait.
//! So the core says when it is done instead: no request is on its way (the request guard hears each one end, patch
//! 0031), none of the SDK's background work is running (each piece is counted from the moment it is due until it has
//! asked or queued what will ask, patch 0032), and no account's action queue holds an action. Then every request
//! already caused has been made, at any load; what comes after is caused after. A change to the store is no cause: a
//! store change never causes a fetch (ARCHITECTURE.md, "Using the SDK"). A request cancelled on its way (a list closed
//! while it asks) has ended for the core but may still reach Proton, so a count is exact where nothing is cancelled.
//!
//! The event loops' own clock is the one thing that causes requests by itself; a test holds it
//! ([`Core::hold_clock`]) and moves it a poll at a time ([`Core::tick`]). Cera's own fills and loops are not counted
//! here: a test awaits a fill it starts. Asks Proton nothing.

use std::time::Duration;

use futures::FutureExt as _;
use tokio::sync::broadcast::error::TryRecvError;

use crate::core::{Core, OpenAccount};

/// What was still going on when [`settled`] gave up waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsettled {
    /// Requests sent and not answered.
    pub on_their_way: usize,
    /// Pieces of the SDK's background work running.
    pub running: usize,
    /// Actions in the accounts' queues, run or waiting to.
    pub queued: u64,
}

impl Unsettled {
    fn is_settled(&self) -> bool {
        self.on_their_way == 0 && self.running == 0 && self.queued == 0
    }
}

impl std::fmt::Display for Unsettled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the core's work never ended: {} requests on their way, {} pieces of background work running, {} actions queued",
            self.on_their_way, self.running, self.queued
        )
    }
}

/// What is going on now in `core` and `accounts`.
pub async fn now(core: &Core, accounts: &[&OpenAccount]) -> Unsettled {
    let mut queued = 0;
    for account in accounts {
        // A store that cannot be read holds what it holds; counted as one action so it is never taken for settled.
        queued += account.context().action_queue().queued_actions_count().await.unwrap_or(1);
    }
    Unsettled {
        on_their_way: core.guard().on_their_way(),
        running: core.mail().core_context().background_work().running(),
        queued,
    }
}

/// Returns once the work of `core` and of `accounts` (every account open on it) is done: no request on its way, no
/// background work running, no action queued, all at one moment with nothing starting meanwhile. Waits on the core's
/// own signals, never for a quiet period; `give_up` only bounds a core that never settles (a loop), which it says.
pub async fn settled(core: &Core, accounts: &[&OpenAccount], give_up: Duration) -> Result<(), Unsettled> {
    let until = tokio::time::Instant::now() + give_up;
    let mut requests = core.guard().watch_on_their_way();
    let mut work = core.mail().core_context().background_work().watch();
    let mut queues: Vec<_> = accounts.iter().map(|account| account.context().action_queue().new_broadcast_receiver()).collect();
    loop {
        requests.borrow_and_update();
        work.borrow_and_update();
        for queue in &mut queues {
            while !matches!(queue.try_recv(), Err(TryRecvError::Empty | TryRecvError::Closed)) {}
        }
        let state = now(core, accounts).await;
        // Nothing started or ended while it was read: the counts were all true at one moment.
        let unchanged = !requests.has_changed().unwrap_or(false)
            && !work.has_changed().unwrap_or(false)
            && queues.iter_mut().all(|queue| matches!(queue.try_recv(), Err(TryRecvError::Empty | TryRecvError::Closed)));
        if !unchanged {
            // Read again at once: what changed may be the last of the work, and its signal is taken.
            continue;
        }
        if state.is_settled() {
            return Ok(());
        }
        let queue_moved = async {
            if queues.is_empty() {
                std::future::pending::<()>().await;
            }
            futures::future::select_all(queues.iter_mut().map(|queue| queue.recv().map(|_| ()).boxed())).await;
        };
        tokio::select! {
            _ = requests.changed() => {}
            _ = work.changed() => {}
            () = queue_moved => {}
            () = tokio::time::sleep_until(until) => return Err(now(core, accounts).await),
        }
    }
}

impl Core {
    /// Holds the event loops' clock (patch 0032): each account's loop polls when it opens, and then only at
    /// [`Core::tick`], never by its timer; the interval stays what Cera sets. For counting requests in a test, so the
    /// loops are counted at the pace the test sets and never at the machine's.
    pub fn hold_clock(&self) {
        self.poll_config().hold();
    }

    /// One interval of the event loops' clock: every account's loop polls now, as its timer would (patch 0032). Returns
    /// how many loops it reached. [`settled`] then waits for the polls too.
    pub fn tick(&self) -> usize {
        self.poll_config().tick(self.mail().core_context().background_work())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_is_nothing_going_on() {
        assert!(Unsettled { on_their_way: 0, running: 0, queued: 0 }.is_settled());
        assert!(!Unsettled { on_their_way: 1, running: 0, queued: 0 }.is_settled());
        assert!(!Unsettled { on_their_way: 0, running: 1, queued: 0 }.is_settled());
        assert!(!Unsettled { on_their_way: 0, running: 0, queued: 1 }.is_settled());
    }
}
