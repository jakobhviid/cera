//! Keeping the calendar's store current, one timer per account (ARCHITECTURE.md, "Calendar", "Kept current";
//! docs/design/caching.md; PRINCIPLES.md, 12 and 13). While one of Cera's windows is open (Mail, Calendar, Contacts,
//! a message), every calendar of the account is asked for its changes at Proton's own interval, 30 s unless Proton
//! sets more, as Proton's web calendar asks each calendar's change log while its tab is open: an event made elsewhere
//! shows in no other signal. With none open (the tray, Run in Background) each shown calendar's change log is asked
//! every five minutes, one calendar at a time, so a reminder for an event made elsewhere and an invitation sent to the
//! person are in the store, and notify ([`crate::notify::calendar`], which only reads it), within a poll of their being
//! made.
//!
//! One timer whatever the windows, so two windows ask no more than one: the platform says which are open
//! ([`Windows`]), and a change wakes the timer, which asks only what is due. It goes by the account's last ask of each
//! log ([`PollPlan::learn`]): a log a window's first read, a warm-up or Refresh asked a moment ago is not asked again.
//! It asks no new kind of request: the change log, and, for an event the log brings that starts inside what the store
//! holds and has not ended, the event itself (`GET calendar/v1/{id}/events/{event}`), which the window's read would ask
//! for as it opened, a few at a time with a gap. Held back while the account is known offline, and with no window open
//! while the platform says so (a metered connection, the request guard having stopped anything): it asks nothing, and
//! looks again half a minute later.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};

use super::shown::Shown;
use super::{INVITATIONS_AHEAD_DAYS, PollPlan, Windows, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How long the task waits before looking again when it asked nothing: held back, or no calendar listed yet. Looking
/// is no request.
pub const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// How many events one poll's changes bring in at most; the rest wait for the next round or the window's read.
pub const BRING_IN_AT_MOST: usize = 20;

/// The pause after each event brought in: one request every two seconds, 30 a minute at most
/// (docs/design/caching.md, "Pacing every background fill").
pub const BRING_IN_GAP: Duration = Duration::from_secs(2);

/// What the platform keeps of which calendars show: the person's checks, and whether they follow Proton's
/// ([`Shown::shows`]), read afresh each round, so a choice made in a window closed since is taken up.
pub type Wants = Arc<dyn Fn() -> (Shown, bool) + Send + Sync>;

/// Whether the platform holds the background back (a metered connection, the request guard having stopped anything).
pub type HeldBack = Arc<dyn Fn() -> bool + Send + Sync>;

/// One account's rounds: what each look at the calendars asks, decided from a plan and the time given, so a test can
/// play an hour in a moment ([`Background`] gives it the clock).
pub struct Rounds {
    account: Arc<OpenAccount>,
    plan: PollPlan,
    wants: Wants,
    held_back: HeldBack,
    /// Whether one of Cera's windows is open: then only offline holds the rounds back.
    open: Arc<AtomicBool>,
    gap: Duration,
}

impl Rounds {
    /// The rounds of `account`, held back with no window open while `held_back` says so, which the account keeps for
    /// the tray to say its events are not being updated ([`OpenAccount::calendar_held`]).
    pub fn new(account: Arc<OpenAccount>, wants: Wants, held_back: HeldBack) -> Self {
        let open = Arc::new(AtomicBool::new(false));
        let held_back: HeldBack = {
            let open = Arc::clone(&open);
            Arc::new(move || !open.load(Ordering::SeqCst) && held_back())
        };
        account.hold_calendar_with(Arc::clone(&held_back));
        Self { account, plan: PollPlan::default(), wants, held_back, open, gap: BRING_IN_GAP }
    }

    /// The pause after each event brought in, for a test to shorten.
    #[must_use]
    pub fn with_gap(mut self, gap: Duration) -> Self {
        self.gap = gap;
        self
    }

    /// Which of Cera's windows are open now (the platform's [`Windows`]); the next round goes by it.
    pub fn windows(&mut self, windows: Windows) {
        self.open.store(windows != Windows::Closed, Ordering::SeqCst);
        self.plan.windows(windows);
    }

    fn held(&self) -> bool {
        self.account.calendar_held()
    }

    /// One look at `now`: asks the change log of each calendar that is due, one at a time (never one nobody has read,
    /// which has no log to follow), brings in the events a change names, and says how long to wait for the next look.
    /// With a window open every calendar of the account is followed, shown or hidden, as the web calendar follows
    /// each; with none, the shown ones. Held back, it asks nothing.
    pub async fn round(&mut self, now: Instant) -> Duration {
        if self.held() {
            return LOOK_AGAIN;
        }
        // The list as last fetched, however old: this asks Proton nothing, as the tray's reading does.
        let kept = self.account.kept_calendars().await;
        let calendars: Vec<String> = if self.open.load(Ordering::SeqCst) {
            kept.into_iter().map(|calendar| calendar.id).collect()
        } else {
            let (shown, everywhere) = (self.wants)();
            kept.into_iter().filter(|calendar| shown.shows(&self.account.user_id, calendar, everywhere)).map(|calendar| calendar.id).collect()
        };
        if calendars.is_empty() {
            return LOOK_AGAIN;
        }
        // The flags the SDK keeps: no request.
        self.plan.follow(self.account.proton_pace().await);
        self.plan.learn(&self.account.polled());
        for calendar in self.plan.due(&calendars, now) {
            if self.held() {
                break;
            }
            self.plan.asked(&calendar, now);
            match self.account.poll_calendar(&calendar).await {
                Ok(true) => {
                    if let Err(error) = self.account.bring_in_changed(&calendar, self.gap, &*self.held_back).await {
                        tracing::info!(%error, "a calendar's changed events could not be brought in");
                        break;
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    // Offline, or Proton refusing: it waits its turn, and the rest are tried a little later.
                    tracing::info!(%error, "a calendar's changes could not be asked for");
                    break;
                }
            }
        }
        // Something still due (a failure, or held back meanwhile) is looked at again soon, never at once.
        match self.plan.wait(&calendars, now) {
            wait if wait.is_zero() => LOOK_AGAIN,
            wait => wait,
        }
    }
}

/// One account's calendar timer: a task on the core's runtime, paced by which of Cera's windows are open. Dropping it
/// stops it.
pub struct Background {
    windows: tokio::sync::watch::Sender<Windows>,
    task: tokio::task::AbortHandle,
}

impl Background {
    /// Starts following `account`'s calendars on `runtime`. `windows` says which of Cera's windows are open now.
    pub fn start(account: Arc<OpenAccount>, wants: Wants, held_back: HeldBack, windows: Windows, runtime: &tokio::runtime::Handle) -> Self {
        let (sender, mut told) = tokio::sync::watch::channel(windows);
        let task = runtime.spawn(async move {
            let mut rounds = Rounds::new(account, wants, held_back);
            loop {
                rounds.windows(*told.borrow_and_update());
                let wait = rounds.round(Instant::now()).await;
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    changed = told.changed() => if changed.is_err() { return },
                }
            }
        });
        Self { windows: sender, task: task.abort_handle() }
    }

    /// Which of Cera's windows are open now. A change wakes the timer, which asks what is due on the new pace (a
    /// window opened after a while: every log at once) and nothing else.
    pub fn windows(&self, windows: Windows) {
        self.windows.send_if_modified(|kept| std::mem::replace(kept, windows) != windows);
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl OpenAccount {
    /// Fetches, one at a time with `gap` between, the events of `calendar_id` the change log named and the store has
    /// only by their times, when they start inside what it holds of the calendar and are not over, up to the invitations'
    /// half year ahead (every one of a calendar filled whole, `calendar::whole`): what the window's read would fetch as it opened, so a reminder and an invitation are whole in
    /// the store for the notifications to read. At most [`BRING_IN_AT_MOST`]; stops when `held_back` says so, or the
    /// account is known offline, keeping what it fetched.
    pub async fn bring_in_changed(&self, calendar_id: &str, gap: Duration, held_back: &(dyn Fn() -> bool + Send + Sync)) -> Result<usize, MailError> {
        let now = Timestamp::now();
        let ahead = now.checked_add(SignedDuration::from_hours(24 * INVITATIONS_AHEAD_DAYS)).map_err(sdk)?;
        let mut tether = self.context().user_stash().connection();
        let covered = store::covered(&mut tether, calendar_id).await?;
        // A calendar filled whole holds every event, so each one a change names is brought in, whenever it falls
        // (what the web calendar's search does for each changed event); another's only those about to matter.
        let whole = store::whole_state(&mut tether, calendar_id).await?.is_some_and(|state| state.whole);
        let (from, to) = if whole { (0, i64::MAX) } else { (now.as_second(), ahead.as_second()) };
        let waiting: Vec<String> = store::by_times_only(&mut tether, calendar_id, from, to)
            .await?
            .into_iter()
            .filter(|(_, start)| whole || covered.iter().any(|(from, to)| from <= start && start < to))
            .map(|(id, _)| id)
            .take(BRING_IN_AT_MOST)
            .collect();
        let mut brought = 0;
        for id in waiting {
            if self.known_offline() || held_back() {
                break;
            }
            // One calendar's read at a time: a window opening meanwhile waits for one event at most, and finds it kept.
            let lock = self.range_locks().of(calendar_id);
            let reading = lock.lock().await;
            if store::kept_event(&mut tether, calendar_id, &id).await?.is_some() {
                continue;
            }
            match self.stored_event(calendar_id, &id).await {
                Ok(raw) => {
                    store::keep_event(&mut tether, calendar_id, &raw).await?;
                    brought += 1;
                }
                // Gone since the change that named it (the log will say so too), or out of reach: the rest wait.
                Err(error) if error.worth_retrying() => return Err(error),
                Err(error) => {
                    tracing::warn!(event = %id, %error, "a changed calendar event could not be fetched");
                    store::forget_event(&mut tether, calendar_id, &id).await?;
                }
            }
            drop(reading);
            tokio::time::sleep(gap).await;
        }
        Ok(brought)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use super::Background;
    use crate::calendar::{KEPT_INTERVAL, PollPlan, Windows};

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_next_due_calendar_uses_each_calendars_last_asked_time() {
        let calendars = names(&["work", "home", "personal"]);
        let start = Instant::now();
        let mut plan = PollPlan::default();
        plan.learn(&HashMap::from([
            ("work".to_owned(), start),
            ("home".to_owned(), start + Duration::from_secs(60)),
            ("personal".to_owned(), start + Duration::from_secs(120)),
        ]));

        assert!(plan.due(&calendars, start).is_empty());
        assert_eq!(plan.wait(&calendars, start), KEPT_INTERVAL);

        let work_due = start + KEPT_INTERVAL;
        let due = plan.due(&calendars, work_due);
        assert_eq!(due, names(&["work"]));
        for calendar in due {
            plan.asked(&calendar, work_due);
        }
        assert_eq!(plan.wait(&calendars, work_due), Duration::from_secs(60));

        let home_due = work_due + Duration::from_secs(60);
        let due = plan.due(&calendars, home_due);
        assert_eq!(due, names(&["home"]));
        for calendar in due {
            plan.asked(&calendar, home_due);
        }
        assert_eq!(plan.wait(&calendars, home_due), Duration::from_secs(60));

        let personal_due = home_due + Duration::from_secs(60);
        assert_eq!(plan.due(&calendars, personal_due), names(&["personal"]));
    }

    #[test]
    fn the_five_minute_boundary_is_exact() {
        let calendars = names(&["work"]);
        let start = Instant::now();
        let mut plan = PollPlan::default();
        plan.asked("work", start);

        let before = start + KEPT_INTERVAL - Duration::from_secs(1);
        assert!(plan.due(&calendars, before).is_empty());
        assert_eq!(plan.wait(&calendars, before), Duration::from_secs(1));

        let due = start + KEPT_INTERVAL;
        assert_eq!(plan.due(&calendars, due), calendars);
        assert_eq!(plan.wait(&calendars, due), Duration::ZERO);
    }

    #[test]
    fn calendars_added_or_removed_between_rounds_use_the_current_list() {
        let start = Instant::now();
        let at = start + KEPT_INTERVAL;
        let original = names(&["work", "home"]);
        let mut plan = PollPlan::default();
        plan.asked("work", start);
        plan.asked("home", start);
        assert_eq!(plan.due(&original, at), original);

        // Home is gone and new has not been asked before: only work and new are due.
        let changed = names(&["work", "new"]);
        let due = plan.due(&changed, at);
        assert_eq!(due, names(&["work", "new"]));
        for calendar in due {
            plan.asked(&calendar, at);
        }

        let removed = names(&["work"]);
        assert!(plan.due(&removed, at).is_empty());
        assert_eq!(plan.wait(&removed, at), KEPT_INTERVAL);

        let added = names(&["work", "new", "other"]);
        assert_eq!(plan.due(&added, at), names(&["other"]));
    }

    #[test]
    fn a_long_sleep_leaves_one_due_round() {
        let calendars = names(&["work", "home"]);
        let start = Instant::now();
        let mut plan = PollPlan::default();
        plan.asked("work", start);
        plan.asked("home", start);

        let woke = start + Duration::from_secs(60 * 60);
        let due = plan.due(&calendars, woke);
        assert_eq!(due, calendars, "each calendar is due once, however long it slept");
        for calendar in due {
            plan.asked(&calendar, woke);
        }
        assert!(plan.due(&calendars, woke).is_empty());
        assert_eq!(plan.wait(&calendars, woke), KEPT_INTERVAL);
    }

    #[tokio::test]
    async fn window_changes_are_sent_once_and_drop_stops_the_task() {
        let (windows, mut told) = tokio::sync::watch::channel(Windows::InUse);
        let task = tokio::spawn(std::future::pending::<()>());
        let background = Background { windows, task: task.abort_handle() };

        assert_eq!(*told.borrow_and_update(), Windows::InUse);
        background.windows(Windows::InUse);
        assert!(!told.has_changed().expect("open"), "the same windows wake nothing");
        background.windows(Windows::Closed);
        assert_eq!(*told.borrow_and_update(), Windows::Closed);
        background.windows(Windows::Behind);
        assert_eq!(*told.borrow_and_update(), Windows::Behind);

        drop(background);
        let stopped = task.await.expect_err("dropping Background stops its task");
        assert!(stopped.is_cancelled());
    }
}
