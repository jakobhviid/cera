//! Keeping the calendar's store current (ARCHITECTURE.md, "Calendar"; PRINCIPLES.md, 12 and 13): each calendar's
//! change log asked at Proton's own interval while one of Cera's windows is open, as Proton's web calendar asks each
//! calendar's while its tab is open, and every five minutes with none open; and a watch on the store that rings after
//! each change to the events kept, so a window reads its range again. A calendar no view has read yet is never asked.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use mail_stash::stash::WatcherHandle;
use sqlite_watcher::watcher::TableObserver;

use super::store;
use crate::core::{EVENT_INTERVAL, OpenAccount};
use crate::mail::{MailError, sdk};
use crate::pace::{BACKGROUND_INTERVAL, Pace};

/// How often a calendar is asked for its changes with no window open (Cera in the background, its tray or Run in
/// Background): kept current for its reminders, more slowly. Proton's web calendar, its tab closed, asks nothing.
pub const KEPT_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Which of Cera's windows are open, as the platform sees them, which sets the calendars' pace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Windows {
    /// None open: Cera runs in the background.
    #[default]
    Closed,
    /// One or more open, none on screen (each minimized or covered): the web app's hidden tab, its background
    /// interval.
    Behind,
    /// One on screen: the web app's tab in view, its foreground interval.
    InUse,
}

/// When each calendar's change log is asked next.
#[derive(Debug, Default)]
pub struct PollPlan {
    windows: Windows,
    asked: HashMap<String, Instant>,
    /// Proton's pace for its web app's event loops, the calendar's too (`cera_core::pace`).
    pace: Option<Pace>,
}

impl PollPlan {
    /// Which of Cera's windows are open now: with one open each calendar is asked at Proton's interval, with none
    /// every five minutes.
    pub fn windows(&mut self, windows: Windows) {
        self.windows = windows;
    }

    /// Follows the pace Proton asks for (`Core::proton_pace`, `OpenAccount::proton_pace`), the one its web calendar
    /// asks each calendar's log at: never sooner than its foreground interval with a window in use, its background
    /// one with the windows behind, and with the windows behind never sooner than the event loop's own background
    /// interval (`crate::pace::BACKGROUND_INTERVAL`, the same one the design gives every loop behind). The five
    /// minutes with none open is the longest it can set.
    pub fn follow(&mut self, pace: Option<Pace>) {
        self.pace = pace;
    }

    fn interval(&self) -> Duration {
        let paced = |floor: Duration, of: fn(Pace) -> Duration| self.pace.map_or(floor, |pace| of(pace).max(floor));
        match self.windows {
            Windows::InUse => paced(EVENT_INTERVAL, |pace| pace.foreground),
            Windows::Behind => paced(BACKGROUND_INTERVAL, |pace| pace.background),
            Windows::Closed => KEPT_INTERVAL,
        }
    }

    fn due_in(&self, calendar: &str, now: Instant) -> Duration {
        self.asked.get(calendar).map_or(Duration::ZERO, |asked| (*asked + self.interval()).saturating_duration_since(now))
    }

    /// The calendars due at `now`: never asked, or asked their interval ago.
    pub fn due(&self, calendars: &[String], now: Instant) -> Vec<String> {
        calendars.iter().filter(|calendar| self.due_in(calendar, now).is_zero()).cloned().collect()
    }

    /// The calendars not asked since `since` (never asked, or asked before it): what Refresh asks, a log asked a
    /// moment ago being as fresh as its answer would be (`crate::refresh`).
    pub fn not_asked_since(&self, calendars: &[String], since: Instant) -> Vec<String> {
        calendars.iter().filter(|calendar| self.asked.get(*calendar).is_none_or(|asked| *asked < since)).cloned().collect()
    }

    /// Notes that `calendar` was asked at `at`, whether or not Proton answered, so a failing ask waits its turn.
    pub fn asked(&mut self, calendar: &str, at: Instant) {
        self.asked.insert(calendar.to_owned(), at);
    }

    /// Takes the times the account's change logs were asked by others (a warm-up, a Refresh, a first fetch): a
    /// calendar asked a moment ago is not asked again because this plan is new.
    pub fn learn(&mut self, asked: &HashMap<String, Instant>) {
        for (calendar, at) in asked {
            let kept = self.asked.entry(calendar.clone()).or_insert(*at);
            *kept = (*kept).max(*at);
        }
    }

    /// How long the timer sleeps before the next calendar is due: zero when one is due now. Calendars on the same
    /// interval come due together, so they are asked on the same wake.
    pub fn wait(&self, calendars: &[String], now: Instant) -> Duration {
        calendars.iter().map(|calendar| self.due_in(calendar, now)).min().unwrap_or(KEPT_INTERVAL)
    }
}

impl OpenAccount {
    /// Asks the change log of each of `calendars` that `plan` says is due, and says whether anything changed.
    pub async fn poll_due(&self, plan: &mut PollPlan, calendars: &[String]) -> Result<bool, MailError> {
        plan.learn(&self.polled());
        let now = Instant::now();
        let mut changed = false;
        for calendar in plan.due(calendars, now) {
            plan.asked(&calendar, now);
            changed |= self.poll_calendar(&calendar).await?;
        }
        Ok(changed)
    }

    /// Notes that `calendar_id`'s change log is being asked now.
    pub(crate) fn note_polled(&self, calendar_id: &str) {
        let mut polled = self.calendar_list().polled.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        polled.insert(calendar_id.to_owned(), Instant::now());
    }

    /// When each of the account's change logs was last asked.
    pub(crate) fn polled(&self) -> HashMap<String, Instant> {
        self.calendar_list().polled.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Notes that a change log answered now: the store's events are as of now.
    pub(crate) fn note_updated(&self) {
        *self.calendar_list().updated.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(jiff::Timestamp::now());
    }

    /// When a change log of the account last answered (a poll by the window or the background), by the wall clock;
    /// none since Cera started.
    pub fn calendar_updated(&self) -> Option<jiff::Timestamp> {
        *self.calendar_list().updated.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes what holds the background poll back on this platform (`Rounds::new`): a metered connection, the request
    /// guard having stopped anything.
    pub(crate) fn hold_calendar_with(&self, held_back: super::HeldBack) {
        *self.calendar_list().held_back.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(held_back);
    }

    /// Whether the background poll is held back now: the account known offline, or the platform holding it back. It
    /// asks Proton nothing.
    pub fn calendar_held(&self) -> bool {
        let held_back = self.calendar_list().held_back.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        self.known_offline() || held_back.is_some_and(|held_back| held_back())
    }

    /// A watch on the calendar's store: rings after each change to the events kept (a poll, Cera's own change, a
    /// range fetched) or to their marks of a refused change, so a window reads its range again. Dropping it stops it.
    pub async fn watch_calendar_store(&self) -> Result<WatcherHandle, MailError> {
        let mut tether = self.context().user_stash().connection();
        store::tables(&mut tether).await?;
        self.context()
            .user_stash()
            .subscribe_to(|sender| {
                let ring = move || {
                    // A watch whose window went away has no one to tell.
                    let _ = sender.send(());
                };
                Box::new(EventsTable { ring: Box::new(ring) }) as Box<dyn TableObserver>
            })
            .await
            .map_err(sdk)
    }
}

struct EventsTable {
    ring: Box<dyn Fn() + Send + Sync>,
}

impl TableObserver for EventsTable {
    fn tables(&self) -> Vec<String> {
        vec![store::EVENTS.to_owned(), store::REFUSED.to_owned(), store::SENDING.to_owned()]
    }

    fn on_tables_changed(&self, _: &BTreeSet<String>) {
        (self.ring)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn with_a_window_open_every_calendar_is_asked_at_protons_interval() {
        let calendars = names(&["work", "home"]);
        let mut plan = PollPlan::default();
        plan.windows(Windows::InUse);
        let start = Instant::now();
        assert_eq!(plan.due(&calendars, start), calendars, "never asked");
        for calendar in &calendars {
            plan.asked(calendar, start);
        }
        assert_eq!(plan.wait(&calendars, start), EVENT_INTERVAL);
        assert!(plan.due(&calendars, start + EVENT_INTERVAL - Duration::from_secs(1)).is_empty());
        assert_eq!(plan.due(&calendars, start + EVENT_INTERVAL), calendars, "both on the web app's 30 s");
        plan.windows(Windows::Behind);
        assert_eq!(plan.wait(&calendars, start), BACKGROUND_INTERVAL, "behind, no window in use: the event loop's own 60 s, not 30");
    }

    #[test]
    fn a_new_plan_learns_what_was_just_asked() {
        let calendars = names(&["work", "home"]);
        let mut plan = PollPlan::default();
        let start = Instant::now();
        plan.asked("home", start + EVENT_INTERVAL);
        plan.learn(&HashMap::from([("work".to_owned(), start), ("home".to_owned(), start)]));
        assert!(plan.due(&calendars, start).is_empty(), "both asked a moment ago");
        assert_eq!(plan.due(&calendars, start + KEPT_INTERVAL), names(&["work"]), "the later of two times kept");
    }

    #[test]
    fn with_no_window_open_every_calendar_is_asked_slowly() {
        let calendars = names(&["work"]);
        let mut plan = PollPlan::default();
        let start = Instant::now();
        plan.asked("work", start);
        assert!(plan.due(&calendars, start + EVENT_INTERVAL).is_empty());
        assert_eq!(plan.wait(&calendars, start), KEPT_INTERVAL);
        plan.windows(Windows::InUse);
        assert_eq!(plan.wait(&calendars, start), EVENT_INTERVAL, "a window opened, back to Proton's interval");
        assert_eq!(plan.due(&calendars, start + Duration::from_secs(4 * 60)), calendars, "asked at once when long due");
    }

    #[test]
    fn a_calendar_is_asked_no_sooner_than_proton_asks() {
        let calendars = names(&["work"]);
        let mut plan = PollPlan::default();
        let minute = Duration::from_secs(60);
        plan.follow(Some(Pace { foreground: minute, background: 2 * minute }));
        let start = Instant::now();
        plan.asked("work", start);
        plan.windows(Windows::InUse);
        assert!(plan.due(&calendars, start + EVENT_INTERVAL).is_empty());
        assert_eq!(plan.wait(&calendars, start), minute, "the foreground interval");
        plan.windows(Windows::Behind);
        assert_eq!(plan.wait(&calendars, start), 2 * minute, "the background interval");
        plan.follow(Some(Pace { foreground: EVENT_INTERVAL, background: EVENT_INTERVAL }));
        assert_eq!(plan.wait(&calendars, start), BACKGROUND_INTERVAL, "a short background interval of Proton's is raised to the event loop's");
        plan.windows(Windows::Closed);
        assert_eq!(plan.wait(&calendars, start), KEPT_INTERVAL);
    }
}
