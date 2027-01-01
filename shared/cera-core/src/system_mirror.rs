//! The events mirror as the core process runs it (the Mac's; DESIGN.md, "Events in the system calendar"): each open
//! account's mirror (`calendar::mirror`) follows its store on the core's runtime, writing to the platform's calendar
//! store through a [`RecordCalendar`] (EventKit's "On My Mac", never anywhere else), and what each pass did is kept
//! for the Sync page of Settings, which asks the person before events leave a copy in a way the guards hold back.
//! GNOME runs the same mirror from its window process (`system_calendar.rs`).
//!
//! **Nothing here asks Proton.** The mirror reads the store the background poll and the windows keep current
//! (`tests/core/guard.rs`, `the_system_calendar_asks_proton_nothing`). An account signed out loses its copies; an
//! account the process no longer knows loses them at the first look after the accounts are served.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::{mpsc, watch};

use crate::calendar::event_store::RecordCalendar;
use crate::calendar::mirror::{self, Asking, Pass, SystemCalendar};
use crate::core::OpenAccount;

/// How long an account's task waits after a pass failed to read the store, so a broken store does not spin.
const AFTER_A_FAILURE: Duration = Duration::from_secs(60);

/// What the page asks of an account's task.
enum Ask {
    /// The person agreed that `count` events of the copy `key` go.
    Allow { key: String, count: usize },
    /// The choices changed: a pass now.
    Look,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every open account's mirror into the platform's calendar store.
pub struct Mirrors {
    calendar: Arc<RecordCalendar>,
    followed: Mutex<HashMap<String, (tokio::task::AbortHandle, mpsc::UnboundedSender<Ask>)>>,
    passes: Mutex<HashMap<String, Pass>>,
    told: watch::Sender<u64>,
}

impl Mirrors {
    pub fn new(calendar: Arc<RecordCalendar>) -> Arc<Self> {
        Arc::new(Self { calendar, followed: Mutex::default(), passes: Mutex::default(), told: watch::channel(0).0 })
    }

    pub fn calendar(&self) -> &Arc<RecordCalendar> {
        &self.calendar
    }

    /// Rings after each pass.
    pub fn told(&self) -> watch::Receiver<u64> {
        self.told.subscribe()
    }

    fn tell(&self) {
        self.told.send_modify(|count| *count += 1);
    }

    /// The last pass of `user_id`'s account, if one was made.
    pub fn pass(&self, user_id: &str) -> Option<Pass> {
        locked(&self.passes).get(user_id).cloned()
    }

    /// The questions waiting for `user_id`'s account.
    pub fn asking(&self, user_id: &str) -> Vec<Asking> {
        self.pass(user_id).map(|pass| pass.asking).unwrap_or_default()
    }

    /// Follows `open`s (every account open now), once each; an account no longer among them stops. `known` are every
    /// account the process knows, open or not: the first time, the copies of any other account are taken away.
    pub fn follow(self: &Arc<Self>, open: &[Arc<OpenAccount>], known: &[String], first: bool) {
        if first {
            let (calendar, known) = (Arc::clone(&self.calendar), known.to_vec());
            tokio::spawn(async move {
                match mirror::remove_strays(calendar.as_ref(), &known).await {
                    Ok(0) => {}
                    Ok(removed) => tracing::info!(removed, "copies of accounts no longer in Cera left the system's calendar"),
                    Err(error) => tracing::debug!(%error, "the system's calendar was not looked at for strays"),
                }
            });
        }
        let mut followed = locked(&self.followed);
        followed.retain(|user_id, (task, _)| {
            let keep = open.iter().any(|account| account.user_id == *user_id);
            if !keep {
                task.abort();
            }
            keep
        });
        locked(&self.passes).retain(|user_id, _| followed.contains_key(user_id));
        for account in open {
            if followed.contains_key(&account.user_id) {
                continue;
            }
            let (asks, asked) = mpsc::unbounded_channel();
            let task = tokio::spawn(Self::one(Arc::downgrade(self), Arc::clone(&self.calendar), Arc::clone(account), asked)).abort_handle();
            followed.insert(account.user_id.clone(), (task, asks));
        }
    }

    /// One account's mirror, for as long as it is open: a pass at once, then at each ring of its store once it has
    /// been quiet a moment, and at once after the person answers.
    async fn one(this: Weak<Self>, calendar: Arc<RecordCalendar>, open: Arc<OpenAccount>, mut asked: mpsc::UnboundedReceiver<Ask>) {
        let user_id = open.user_id.clone();
        let system: Arc<dyn SystemCalendar> = calendar;
        let mut mirror = match open.system_mirror(system).await {
            Ok(mirror) => mirror,
            Err(error) => return tracing::warn!(%error, "the system's calendar cannot follow an account"),
        };
        drop(open);
        loop {
            tokio::select! {
                () = mirror.wait() => {}
                ask = asked.recv() => match ask {
                    None => return,
                    Some(Ask::Allow { key, count }) => mirror.allow(&key, count),
                    Some(Ask::Look) => {}
                },
            }
            match mirror.pass().await {
                Ok(pass) => {
                    if !pass.backups.is_empty() {
                        tracing::info!(backups = pass.backups.len(), "events backed up before they left the system's calendar");
                    }
                    let Some(this) = this.upgrade() else { return };
                    locked(&this.passes).insert(user_id.clone(), pass);
                    this.tell();
                }
                Err(error) => {
                    tracing::warn!(%error, "the system's calendar could not be brought in step");
                    tokio::time::sleep(AFTER_A_FAILURE).await;
                }
            }
        }
    }

    fn send(&self, user_id: &str, ask: Ask) {
        if let Some((_, asks)) = locked(&self.followed).get(user_id) {
            let _ = asks.send(ask);
        }
    }

    /// The choices of `user_id`'s account changed: a pass now.
    pub fn look(&self, user_id: &str) {
        self.send(user_id, Ask::Look);
    }

    /// The person agreed that the question of the copy `key` of `user_id`'s account is answered yes: its events are
    /// backed up, then go.
    pub fn allow(&self, user_id: &str, key: &str) -> Result<(), String> {
        let Some(asking) = self.asking(user_id).into_iter().find(|asking| asking.key == key) else {
            return Err("Those events no longer wait for a choice.".to_owned());
        };
        self.send(user_id, Ask::Allow { key: asking.key, count: asking.count });
        Ok(())
    }

    /// Stops every account's mirror (the process quits, or serves no more).
    pub fn stop(&self) {
        for (_, (task, _)) in locked(&self.followed).drain() {
            task.abort();
        }
        locked(&self.passes).clear();
    }

    /// `user_id`'s account signed out: it stops, and its copies leave the system's calendar (they go with its mail).
    pub fn signed_out(&self, user_id: &str) {
        if let Some((task, _)) = locked(&self.followed).remove(user_id) {
            task.abort();
        }
        locked(&self.passes).remove(user_id);
        let (calendar, user_id) = (Arc::clone(&self.calendar), user_id.to_owned());
        tokio::spawn(async move {
            match mirror::remove_copies(calendar.as_ref(), &user_id).await {
                Ok(0) => {}
                Ok(removed) => tracing::info!(removed, "a signed-out account's calendars left the system's calendar"),
                Err(error) => tracing::warn!(%error, "a signed-out account's calendars could not leave the system's calendar"),
            }
        });
    }
}

impl Drop for Mirrors {
    fn drop(&mut self) {
        self.stop();
    }
}
