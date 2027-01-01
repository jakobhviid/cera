//! Knowing that the core's work is done without waiting for a quiet moment (ARCHITECTURE.md, "The request guard",
//! "Counting requests").
//!
//! Some of what the core asks Proton is asked after the call that caused it has returned: the event loops' polls, the
//! prefetch of what a list or an event names, a list's next page, an opened account's feature flags. A count taken
//! when Proton has been quiet for a while is wrong on a loaded machine, where that work can come later than any wait.
//! So the core says when it is done instead: no request is on its way (the request guard hears each one end, patch
//! 0031), none of the SDK's background work is running (each piece is counted from the moment it is due until it has
//! asked or queued what will ask, patch 0032), and no action queue of an account online holds an action (an account
//! offline keeps its actions for when it is back, a cause of its own). Then every request
//! already caused has been made, at any load; what comes after is caused after. A change to the store is no cause: a
//! store change never causes a fetch (ARCHITECTURE.md, "Using the SDK"). A request cancelled on its way (a list closed
//! while it asks) has ended for the core but may still reach Proton, so a count is exact where nothing is cancelled.
//!
//! The event loops' own clock is the one thing that causes requests by itself; a test holds it
//! ([`Core::hold_clock`]) and moves it a poll at a time ([`Core::tick`]). Cera's own fills and loops are not counted
//! here: a test awaits a fill it starts. A core is read through its [`Settling`], so a test can wait on every core it
//! opened, one closed meanwhile included. Asks Proton nothing.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures::FutureExt as _;
use mail_common::MailUserContext;
use mail_core_api::connection_status::ConnectionStatus;
use mail_core_common::Context;
use tokio::sync::broadcast::error::TryRecvError;

use crate::core::Core;
use crate::guard::Guard;

/// The accounts opened on a core, held weakly: an account closed is no longer waited on. Held by the core alone, so a
/// [`Settling`] knows when the core is closed.
#[derive(Default)]
pub(crate) struct Opened(Arc<Mutex<Vec<Weak<MailUserContext>>>>);

impl Opened {
    pub(crate) fn add(&self, context: &Arc<MailUserContext>) {
        let mut opened = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        opened.retain(|open| open.strong_count() > 0);
        opened.push(Arc::downgrade(context));
    }

}

fn open(opened: &Mutex<Vec<Weak<MailUserContext>>>) -> Vec<Arc<MailUserContext>> {
    opened.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().filter_map(Weak::upgrade).collect()
}

/// A piece of Cera's own work that asks Proton after the call or the window that caused it has moved on (the core
/// process's reads for the Mac's apps): counted with the SDK's background work from the moment it is due until it has
/// asked, so [`settled`] waits for it as for the SDK's own. Taken where the work becomes due, before whatever made it
/// due lets go of its own count; never for a wait on a timer, which is a cause of its own.
pub(crate) use mail_core_common::background_work::Busy;

/// Work a ring causes in one listener (the calendars listed again in the core process, a period read again after
/// them): due from the ring until the listener has done it ([`Due::take`]). Held by the listener alone, so a listener
/// gone takes its due with it, and a ring nobody counted on (a window of GNOME's, a test's watch) holds nothing.
#[derive(Default)]
pub(crate) struct Due(Mutex<Option<Busy>>);

impl Due {
    /// What the last ring made due, for the listener to hold while it does it. Nothing when nothing was rung.
    pub(crate) fn take(&self) -> Option<Busy> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }

    fn set(&self, busy: Busy) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(busy);
    }
}

/// The listeners of one ring that count what it causes ([`Due`]).
#[derive(Default)]
pub(crate) struct Dues(Mutex<Vec<Weak<Due>>>);

impl Dues {
    /// A listener's due, for as long as it is held.
    pub(crate) fn listen(&self) -> Arc<Due> {
        let due = Arc::new(Due::default());
        let mut listeners = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        listeners.retain(|listener| listener.strong_count() > 0);
        listeners.push(Arc::downgrade(&due));
        due
    }

    /// Makes the ring's work due in every listener: called before the ring itself, so no listener wakes to it first.
    pub(crate) fn ring(&self, work: &mail_core_common::background_work::BackgroundWork) {
        let mut listeners = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        listeners.retain(|listener| listener.strong_count() > 0);
        for listener in listeners.iter().filter_map(Weak::upgrade) {
            listener.set(work.busy());
        }
    }
}

/// What tells that a core's work is done ([`Core::settling`]): its request guard, its SDK context and the accounts
/// opened on it, held weakly. Kept apart from the core, so a test's fake can wait on every core it opened, the core
/// process's too. A core closed has no more work to wait for: what its closing cut short is never waited on (the SDK's
/// tasks may outlive it a while, still counted as running), and a request it had on its way may still reach Proton.
#[derive(Clone)]
pub struct Settling {
    guard: Arc<Guard>,
    context: Weak<Context>,
    opened: Weak<Mutex<Vec<Weak<MailUserContext>>>>,
}

impl Settling {
    /// Whether the core is still open.
    pub fn is_open(&self) -> bool {
        self.opened.strong_count() > 0
    }

    fn accounts(&self) -> Vec<Arc<MailUserContext>> {
        self.opened.upgrade().map(|opened| open(&opened)).unwrap_or_default()
    }
}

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

/// What is going on now on the core `settling` tells of: nothing, once it is closed.
pub async fn now(settling: &Settling) -> Unsettled {
    if !settling.is_open() {
        return Unsettled { on_their_way: 0, running: 0, queued: 0 };
    }
    let mut queued = 0;
    for account in settling.accounts() {
        // An account offline holds its actions until it is back, which is a cause of its own.
        if account.network_monitor_service().combined_status() != ConnectionStatus::Online {
            continue;
        }
        // A store that cannot be read holds what it holds; counted as one action so it is never taken for settled.
        queued += account.action_queue().queued_actions_count().await.unwrap_or(1);
    }
    Unsettled {
        on_their_way: settling.guard.on_their_way(),
        running: settling.context.upgrade().map_or(0, |context| context.background_work().running()),
        queued,
    }
}

/// Returns once the work of the core `settling` tells of, and of every account open on it, is done: no request on its
/// way, no background work running, no action queued, all at one moment with nothing starting meanwhile. Waits on the
/// core's own signals, never for a quiet period; `give_up` only bounds a core that never settles (a loop), which it
/// says. A core closed meanwhile has nothing more to do but the requests it sent.
pub async fn settled(settling: &Settling, give_up: Duration) -> Result<(), Unsettled> {
    let until = tokio::time::Instant::now() + give_up;
    let mut requests = settling.guard.watch_on_their_way();
    let mut work = settling.context.upgrade().map(|context| context.background_work().watch());
    let mut queues: Vec<_> =
        settling.accounts().iter().map(|account| account.action_queue().new_broadcast_receiver()).collect();
    loop {
        requests.borrow_and_update();
        if let Some(work) = work.as_mut() {
            work.borrow_and_update();
        }
        for queue in &mut queues {
            while !matches!(queue.try_recv(), Err(TryRecvError::Empty | TryRecvError::Closed)) {}
        }
        let state = now(settling).await;
        // Nothing started or ended while it was read: the counts were all true at one moment.
        let unchanged = !requests.has_changed().unwrap_or(false)
            && !work.as_ref().is_some_and(|work| work.has_changed().unwrap_or(false))
            && queues.iter_mut().all(|queue| matches!(queue.try_recv(), Err(TryRecvError::Empty | TryRecvError::Closed)));
        if !unchanged {
            // Read again at once: what changed may be the last of the work, and its signal is taken.
            continue;
        }
        if state.is_settled() {
            return Ok(());
        }
        let work_moved = async {
            // A core closed: its work counts none, and its guard says its requests.
            let closed = match work.as_mut() {
                Some(work) => work.changed().await.is_err(),
                None => true,
            };
            if closed {
                std::future::pending::<()>().await;
            }
        };
        let queue_moved = async {
            if queues.is_empty() {
                std::future::pending::<()>().await;
            }
            futures::future::select_all(queues.iter_mut().map(|queue| queue.recv().map(|_| ()).boxed())).await;
        };
        tokio::select! {
            _ = requests.changed() => {}
            () = work_moved => {}
            () = queue_moved => {}
            () = tokio::time::sleep_until(until) => return Err(state),
        }
    }
}

impl Core {
    /// What tells that this core's work is done, for [`settled`].
    pub fn settling(&self) -> Settling {
        Settling {
            guard: Arc::clone(self.guard()),
            context: Arc::downgrade(self.mail().core_context()),
            opened: Arc::downgrade(&self.opened().0),
        }
    }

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
