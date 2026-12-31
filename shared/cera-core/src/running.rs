//! What Cera does in the background, and when: the start-up order, the fills and their paces, one refresh at a time,
//! the notifications' follow loop, and what is said once. GNOME's application decided these in its windows' code
//! (7D's inventory, ROADMAP.md, M3); they are the core's, so the Mac's core process (`crate::remote::Process`, its
//! [`crate::remote::Background`]) runs the same steps at the same times, and GNOME's app reads them from here.
//!
//! Nothing here fetches anything a GNOME start does not: each fill is the same call with the same checks first, and
//! each asks Proton only for what the store lacks (docs/design/caching.md; the budgets in `tests/core/guard.rs`).

pub mod fills;
pub mod notifications;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// How long after the accounts open the calendar's first look is made ahead of its window: once Mail's first page has
/// listed, so Mail's start goes first.
pub const WARM_AFTER: Duration = Duration::from_secs(10);

/// How long after the accounts open each account's auto-reply is read, for its notice: after the first looks.
pub const AUTO_REPLY_AFTER: Duration = Duration::from_secs(10);

/// How long after the accounts open the fills start (the contacts' cards, the content index, the pictures): after
/// Mail's first page and the Calendar's first look ([`WARM_AFTER`]), so the person's own first reads go first.
pub const FILL_AFTER: Duration = Duration::from_secs(30);

/// How often the sender pictures' fills (Gravatar and Libravatar, website icons) look again for new senders: each
/// asks only for what is not kept.
pub const PICTURES_EVERY: Duration = Duration::from_secs(20 * 60);

/// How often whether a window is in use is looked at, for the content index's fill, which runs only while one is.
pub const IN_USE_LOOK_EVERY: Duration = Duration::from_secs(5);

/// How long an account's poll is waited for before a Refresh is said to have failed.
pub const REFRESH_WAIT: Duration = Duration::from_secs(60);

/// How often the tray's and the menu bar item's words (the countdown, the next event) are made again from the store.
pub const SUMMARY_EVERY: Duration = Duration::from_secs(60);

/// How long "no picture" for a sender holds before the core is asked again: it may have been offline, or the message
/// not yet in the store.
pub const NO_PICTURE_LIFE: Duration = Duration::from_secs(cera_wire::picture_contrast::NO_PICTURE_LIFE_SECS);

/// One step of the start, once the core and its accounts are open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The tray (GNOME) or the menu bar item (the Mac): its rows from the store.
    Summary,
    /// Each account's notifications followed ([`notifications::follow`]).
    Notifications,
    /// Proton's calendars mirrored into the system's.
    SystemCalendar,
    /// The local CalDAV and CardDAV server.
    LocalDav,
    /// Each account's calendars kept current (`calendar::background`).
    CalendarCurrent,
    /// The desktop's search provider (GNOME Shell's, KRunner's; Spotlight's on the Mac, opt-in).
    DesktopSearch,
    /// The AI agents' server, where it is on.
    AiAgents,
    /// Each account's content index, where Search Message Content is on ([`fills::content_search`]).
    ContentSearch,
    /// Sender pictures: Gravatar and Libravatar where on, website icons where on ([`fills::avatars`],
    /// [`fills::site_icons`]), then every [`PICTURES_EVERY`].
    Pictures,
    /// What Go To from anywhere searches, read from the store for its first opening.
    GoTo,
    /// The calendar's weeks around today and the invitations' half year, then its fill ([`fills::calendar_warm`],
    /// [`fills::calendar`]).
    CalendarWarm,
    /// Each account's auto-reply, for its notice ([`fills::auto_replies`]).
    AutoReplies,
    /// Every contact's card ([`fills::contact_cards`]).
    ContactCards,
    /// The system's address books and calendars chosen to sync into Proton, then on their own pace.
    SystemSync,
}

/// The start, in order, each step with how long after the accounts open it comes. GNOME's start (`application.rs`)
/// and the Mac's core process both follow it; a platform without a step yet (the Mac's tray, before it is built)
/// leaves it out, and never moves another.
pub const START_UP: [(Step, Duration); 14] = [
    (Step::Summary, Duration::ZERO),
    (Step::Notifications, Duration::ZERO),
    (Step::SystemCalendar, Duration::ZERO),
    (Step::LocalDav, Duration::ZERO),
    (Step::CalendarCurrent, Duration::ZERO),
    (Step::DesktopSearch, Duration::ZERO),
    (Step::AiAgents, Duration::ZERO),
    (Step::GoTo, Duration::ZERO),
    (Step::CalendarWarm, WARM_AFTER),
    (Step::AutoReplies, AUTO_REPLY_AFTER),
    (Step::ContentSearch, FILL_AFTER),
    (Step::Pictures, FILL_AFTER),
    (Step::ContactCards, FILL_AFTER),
    (Step::SystemSync, FILL_AFTER),
];

/// How long after the accounts open `step` comes.
#[must_use]
pub const fn after(step: Step) -> Duration {
    let mut at = 0;
    while at < START_UP.len() {
        if START_UP[at].0 as u8 == step as u8 {
            return START_UP[at].1;
        }
        at += 1;
    }
    Duration::ZERO
}

/// A piece of work that runs one at a time: a second asked for while one runs is not started, and with
/// [`OneAtATime::take_or_again`] is run once more when the first is done.
#[derive(Debug, Default)]
pub struct OneAtATime {
    running: AtomicBool,
    again: AtomicBool,
}

/// The work marked running; unmarked when dropped, however the work ends (a panic too).
#[derive(Debug)]
pub struct Running<'a>(&'a OneAtATime);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.store(false, Ordering::SeqCst);
    }
}

impl OneAtATime {
    #[must_use]
    pub const fn new() -> Self {
        Self { running: AtomicBool::new(false), again: AtomicBool::new(false) }
    }

    /// Marks the work running; none while it runs.
    pub fn take(&self) -> Option<Running<'_>> {
        (!self.running.swap(true, Ordering::SeqCst)).then_some(Running(self))
    }

    /// As [`Self::take`], and while it runs notes that it is asked for again, for [`Self::asked_again`].
    pub fn take_or_again(&self) -> Option<Running<'_>> {
        let taken = self.take();
        if taken.is_none() {
            self.again.store(true, Ordering::SeqCst);
        }
        taken
    }

    /// Whether it was asked for again since the last look; the note is cleared.
    pub fn asked_again(&self) -> bool {
        self.again.swap(false, Ordering::SeqCst)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

/// What is said once of each key while it holds ("Jane Doe must sign in again", once per account while it stays
/// signed out), and may be said again once it no longer holds.
#[derive(Debug, Default)]
pub struct SaidOnce(Mutex<HashSet<String>>);

impl SaidOnce {
    /// Of `holding` (the keys it holds for now), those not said yet, now said; and those said that no longer hold,
    /// now forgotten, for their words to be taken back.
    pub fn follow<'a>(&self, holding: impl IntoIterator<Item = &'a str>) -> (Vec<String>, Vec<String>) {
        let holding: HashSet<&str> = holding.into_iter().collect();
        let mut said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let gone: Vec<String> = said.iter().filter(|key| !holding.contains(key.as_str())).cloned().collect();
        for key in &gone {
            said.remove(key);
        }
        let mut new: Vec<String> = holding.into_iter().filter(|key| said.insert((*key).to_owned())).map(str::to_owned).collect();
        new.sort();
        (new, gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_runs_the_persons_first_reads_first() {
        assert_eq!(after(Step::Summary), Duration::ZERO);
        assert!(after(Step::CalendarWarm) < after(Step::ContactCards), "the calendar's first look before the fills");
        for step in [Step::ContentSearch, Step::Pictures, Step::ContactCards] {
            assert_eq!(after(step), FILL_AFTER);
        }
        let times: Vec<Duration> = START_UP.iter().map(|(_, after)| *after).collect();
        assert!(times.is_sorted(), "the steps in the order they come");
    }

    #[test]
    fn one_at_a_time_runs_once_more_when_asked_meanwhile() {
        let work = OneAtATime::new();
        let running = work.take_or_again().expect("none runs");
        assert!(work.take_or_again().is_none(), "one at a time");
        drop(running);
        assert!(work.asked_again(), "asked meanwhile: once more");
        assert!(!work.asked_again(), "the note is cleared");
        assert!(work.take().is_some(), "unmarked when its mark went");
    }

    #[test]
    fn said_once_while_it_holds_and_again_after() {
        let said = SaidOnce::default();
        assert_eq!(said.follow(["a", "b"]), (vec!["a".to_owned(), "b".to_owned()], vec![]));
        assert_eq!(said.follow(["a", "b"]), (vec![], vec![]), "said once");
        assert_eq!(said.follow(["b"]), (vec![], vec!["a".to_owned()]), "a holds no longer: taken back");
        assert_eq!(said.follow(["a", "b"]), (vec!["a".to_owned()], vec![]), "said again once it holds again");
    }
}
