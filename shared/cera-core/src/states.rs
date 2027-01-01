//! What state a window is in, and what it says about it (DESIGN.md, "States"): decided here, once, so every window and
//! both platforms say the same things in the same words; the platform only draws them.
//!
//! Nothing here asks Proton for anything. A notice is read from what the core already knows: the SDK's network monitor
//! (offline), and what Proton last answered a request of this account ([`Standing::note`]). A state that caused a
//! request would be a request the person did not make ("Never more requests than the person's own use").
//!
//! Every account is a key: a [`Standing`] belongs to one [`crate::core::OpenAccount`], and a window with several
//! accounts shows the most pressing notice among them ([`most_pressing`]) and names the account of a problem in the
//! sidebar.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::mail::MailError;
use crate::problem::Problem;
use crate::views::live::Held;

/// The windows that say states in their own words where what they can do differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    Mail,
    Calendar,
    Contacts,
}

/// How long Cera takes Proton's "slow down" to last when it has no other word: the SDK has already waited for what
/// Proton asked before the error reaches a window, so a minute is a wait on top of that.
pub const PROTON_WAIT: Duration = Duration::from_secs(60);

/// How long a server failure (maintenance, an outage) is said before it is taken as over unless it comes again.
pub const UNAVAILABLE_FOR: Duration = Duration::from_secs(60);

/// A window-level notice: one line over the content, the most pressing of what is true (DESIGN.md, "States").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Proton cannot be reached: the window shows what this computer has.
    Offline,
    /// Cera's own request guard stopped a kind of request, for a while.
    Stopped,
    /// Proton asked Cera to wait, until this Unix second (or soon, when it gave no time).
    ProtonWaiting { until: Option<i64> },
    /// Proton's servers are failing (maintenance, an outage): nothing to do but wait.
    Unavailable,
    /// Proton no longer accepts this version of Cera.
    VersionRefused,
    /// The account's auto-reply is on at Proton (a person writing to them gets an answer): said so it is not forgotten.
    AutoReply,
}

/// What a notice offers, beside its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Update Cera (where Cera is released).
    Update,
}

impl Offer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Update => "Update",
        }
    }
}

impl Notice {
    /// How pressing: the smaller the more. A window shows one notice, the most pressing.
    pub fn rank(self) -> u8 {
        match self {
            Self::VersionRefused => 0,
            Self::Offline => 1,
            Self::Stopped => 2,
            Self::ProtonWaiting { .. } => 3,
            Self::Unavailable => 4,
            Self::AutoReply => 5,
        }
    }

    /// The words, as `window` says them; `time` writes a Unix second as the person's clock does ("14:05").
    pub fn words(self, window: Window, time: &dyn Fn(i64) -> String) -> String {
        match self {
            Self::Offline => match window {
                Window::Mail => "Offline: showing what this computer has. More loads once Cera is back online.".to_owned(),
                Window::Calendar => {
                    "Offline: showing what this computer has. Changes are sent when Cera is back online.".to_owned()
                }
                Window::Contacts => {
                    "Offline: showing what this computer has. Contacts can be edited once Cera is back online.".to_owned()
                }
            },
            Self::Stopped => "Cera stopped asking Proton for a while: showing what this computer has.".to_owned(),
            Self::ProtonWaiting { until: Some(until) } => format!("Proton asked Cera to wait. Trying again at {}", time(until)),
            Self::ProtonWaiting { until: None } => "Proton asked Cera to wait. Trying again soon.".to_owned(),
            Self::Unavailable => "Proton is not answering as it should. Cera tries again by itself.".to_owned(),
            Self::VersionRefused => "Proton no longer accepts this version of Cera".to_owned(),
            Self::AutoReply => "Auto-reply is on: Proton answers the mail sent to this account.".to_owned(),
        }
    }

    /// The button beside the words, if one helps: never where waiting is all there is (maintenance has none).
    pub fn offer(self) -> Option<Offer> {
        matches!(self, Self::VersionRefused).then_some(Offer::Update)
    }

    /// Whether the window shows what it has while the notice stands (a hold), as opposed to a notice about the
    /// account that leaves the window as it is.
    pub fn holds(self) -> bool {
        matches!(self, Self::Offline | Self::Stopped)
    }

    /// The account's problem for the sidebar, short, beside its name (the notice's words are for the window): none for
    /// what is not a problem of the account.
    pub fn problem(self) -> Option<&'static str> {
        match self {
            Self::Offline => Some("Offline"),
            Self::Stopped => Some("Cera stopped asking Proton for a while"),
            Self::ProtonWaiting { .. } => Some("Proton asked Cera to wait"),
            Self::Unavailable => Some("Proton is not answering as it should"),
            Self::VersionRefused => Some("Proton no longer accepts this version of Cera"),
            Self::AutoReply => None,
        }
    }
}

impl From<Held> for Notice {
    fn from(held: Held) -> Self {
        match held {
            Held::Offline => Self::Offline,
            Held::Stopped => Self::Stopped,
        }
    }
}

/// The most pressing of the notices, for a window over several accounts (the same notice of two accounts is one).
pub fn most_pressing(notices: impl IntoIterator<Item = Notice>) -> Option<Notice> {
    notices.into_iter().min_by_key(|notice| notice.rank())
}

/// What a list that shows rows from the store and asks Proton for more is in, as the window draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListState {
    /// Nothing has come yet and more may: the page stays as it is (the spinner, if its moment has passed).
    Loading,
    /// Rows to show.
    Rows,
    /// Everything was asked for and there is nothing: "No Messages".
    Empty,
    /// Nothing on this computer, and Proton cannot be asked: not "No Messages", which would say what is not known.
    Held(Held),
}

impl ListState {
    /// The state of a list of `rows` rows, `complete` once everything the place has is in, `held` while it cannot ask.
    pub fn of(rows: usize, complete: bool, held: Option<Held>) -> Self {
        match (rows, complete, held) {
            (0, true, None) => Self::Empty,
            (0, true, Some(held)) => Self::Held(held),
            (0, false, _) => Self::Loading,
            _ => Self::Rows,
        }
    }
}

/// How long a read that shows what the store had takes before "Updating…" shows (docs/design/caching.md, step 4). A
/// Refresh the person pressed shows it at once.
pub const UPDATING_AFTER: Duration = Duration::from_secs(1);

/// When a Mail list says "Updating…" (DESIGN.md, "States"): while it asks Proton for its first page over rows the store
/// held, never for the more a scroll asks (those have their own spinner at the foot), and never over an empty list
/// (which says it is loading). One per list opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListUpdating {
    first_asked: bool,
}

impl ListUpdating {
    /// Whether the list is updating now: it `asking` Proton, with `rows` rows shown. The first ask over, later asks
    /// are scrolls.
    pub fn follow(&mut self, asking: bool, rows: usize) -> bool {
        let updating = asking && rows > 0 && !self.first_asked;
        if !asking {
            self.first_asked = true;
        }
        updating
    }
}

/// Words for a list with nothing to show because Proton cannot be asked: the status page's title and description.
pub fn nothing_yet(held: Held) -> (&'static str, &'static str) {
    match held {
        Held::Offline => ("Offline", "Nothing here is on this computer yet. It loads once Cera is back online."),
        Held::Stopped => ("Cera Stopped Asking Proton", "Nothing here is on this computer yet. Cera asks again in a while."),
    }
}

/// What an account's notices are made of: the last thing Proton answered that says something of the account.
#[derive(Debug, Default)]
pub struct Standing {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// The last problem worth a notice, and when it was met.
    problem: Option<(Problem, Instant, i64)>,
    /// Proton refused this version of Cera: for the run, as an update is a new run.
    version_refused: bool,
    /// While the account's auto-reply answers: from and to, in Unix seconds (the whole of time for one that repeats).
    auto_reply: Option<(i64, i64)>,
}

impl Standing {
    /// Takes note of what a request of the account came to: a window gives each error it meets. Whether a notice says
    /// it now, so the window need not say it again in a toast; what is not worth a notice (a refused change, an error
    /// of the SDK's) is left to the window's own words for that one thing.
    pub fn note(&self, error: &MailError) -> bool {
        match error {
            MailError::Proton(problem) => self.note_problem(problem, unix_now()),
            _ => false,
        }
    }

    /// As [`Self::note`], at a given Unix second (for tests: the instant is now).
    pub fn note_problem(&self, problem: &Problem, unix: i64) -> bool {
        let mut inner = self.lock();
        match problem {
            Problem::Refused { code, .. } if crate::sign_in::CLIENT_REFUSED.contains(code) => inner.version_refused = true,
            Problem::SlowDown | Problem::Unavailable | Problem::Stopped(_) => {
                inner.problem = Some((problem.clone(), Instant::now(), unix));
            }
            // Offline is the network monitor's to say, live, and said by the banner already.
            Problem::Offline => return true,
            _ => return false,
        }
        true
    }

    /// Whether the account's auto-reply is on, as read from Proton's settings, whenever it is.
    pub fn set_auto_reply(&self, on: bool) {
        self.set_auto_reply_window(on.then_some((i64::MIN, i64::MAX)));
    }

    /// When the account's auto-reply answers, as read from Proton's settings (`OpenAccount::auto_reply`): from and to,
    /// in Unix seconds; none while it is off. A fixed one is said only within its dates.
    pub fn set_auto_reply_window(&self, window: Option<(i64, i64)>) {
        self.lock().auto_reply = window;
    }

    /// The account's notice now: `offline` is what the SDK's network monitor says. The most pressing of what is true.
    pub fn notice(&self, offline: bool) -> Option<Notice> {
        self.notice_at(offline, Instant::now())
    }

    /// As [`Self::notice`], at a given instant.
    pub fn notice_at(&self, offline: bool, now: Instant) -> Option<Notice> {
        let inner = self.lock();
        let mut found = Vec::new();
        if offline {
            found.push(Notice::Offline);
        }
        if inner.version_refused {
            found.push(Notice::VersionRefused);
        }
        if let Some((from, to)) = inner.auto_reply {
            let unix = unix_now();
            if from <= unix && unix < to {
                found.push(Notice::AutoReply);
            }
        }
        if let Some((problem, at, unix)) = &inner.problem {
            let since = now.saturating_duration_since(*at);
            match problem {
                Problem::SlowDown if since < PROTON_WAIT => {
                    found.push(Notice::ProtonWaiting { until: Some(unix + i64::try_from(PROTON_WAIT.as_secs()).unwrap_or(60)) });
                }
                Problem::Unavailable if since < UNAVAILABLE_FOR => found.push(Notice::Unavailable),
                Problem::Stopped(_) if since < crate::guard::LIMITS.cool_down => found.push(Notice::Stopped),
                _ => {}
            }
        }
        most_pressing(found)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(seconds: i64) -> String {
        format!("t{seconds}")
    }

    #[test]
    fn a_list_says_updating_for_its_first_ask_over_rows_and_not_for_scrolls() {
        let mut list = ListUpdating::default();
        assert!(!list.follow(true, 0), "an empty list says it is loading, not updating");
        assert!(list.follow(true, 30), "the first page asked afresh over rows the store held");
        assert!(!list.follow(false, 30));
        assert!(!list.follow(true, 60), "a page asked for by scrolling has its own spinner");
    }

    #[test]
    fn nothing_noted_is_no_notice_and_offline_is_the_monitors() {
        let standing = Standing::default();
        assert_eq!(standing.notice(false), None);
        assert_eq!(standing.notice(true), Some(Notice::Offline));
    }

    #[test]
    fn proton_asking_to_wait_is_said_until_the_wait_is_over() {
        let standing = Standing::default();
        standing.note_problem(&Problem::SlowDown, 1000);
        assert_eq!(standing.notice(false), Some(Notice::ProtonWaiting { until: Some(1060) }));
        let later = Instant::now() + PROTON_WAIT + Duration::from_secs(1);
        assert_eq!(standing.notice_at(false, later), None, "the wait is over, and so is the notice");
    }

    #[test]
    fn a_refused_version_stays_and_is_the_most_pressing() {
        let standing = Standing::default();
        standing.note_problem(&Problem::Refused { code: 5003, message: "old".into() }, 0);
        standing.note_problem(&Problem::SlowDown, 0);
        assert_eq!(standing.notice(true), Some(Notice::VersionRefused));
        let much_later = Instant::now() + Duration::from_secs(86_400);
        assert_eq!(standing.notice_at(false, much_later), Some(Notice::VersionRefused));
    }

    #[test]
    fn another_refusal_is_not_a_notice() {
        let standing = Standing::default();
        assert!(!standing.note_problem(&Problem::Refused { code: 2001, message: "No".into() }, 0));
        assert!(standing.note_problem(&Problem::Offline, 0), "offline is said by the banner, so not again in a toast");
        assert_eq!(standing.notice(false), None, "and the monitor, not an error, says it");
    }

    #[test]
    fn the_most_pressing_of_several_is_the_one_said() {
        let standing = Standing::default();
        standing.note_problem(&Problem::Unavailable, 0);
        standing.set_auto_reply(true);
        assert_eq!(standing.notice(false), Some(Notice::Unavailable));
        assert_eq!(standing.notice(true), Some(Notice::Offline));
        assert_eq!(most_pressing([Notice::AutoReply, Notice::Offline, Notice::Offline]), Some(Notice::Offline));
        assert_eq!(most_pressing([]), None);
    }

    #[test]
    fn words_are_the_designs_and_never_a_sdk_text() {
        assert_eq!(Notice::ProtonWaiting { until: Some(5) }.words(Window::Mail, &time), "Proton asked Cera to wait. Trying again at t5");
        assert_eq!(Notice::VersionRefused.words(Window::Mail, &time), "Proton no longer accepts this version of Cera");
        assert_eq!(Notice::VersionRefused.offer(), Some(Offer::Update));
        assert_eq!(Notice::Unavailable.offer(), None, "maintenance has no button");
        assert!(Notice::Offline.words(Window::Calendar, &time).contains("Changes are sent"));
        assert!(Notice::Offline.words(Window::Contacts, &time).contains("Contacts can be edited"));
        for notice in [
            Notice::Offline,
            Notice::Stopped,
            Notice::ProtonWaiting { until: None },
            Notice::Unavailable,
            Notice::VersionRefused,
            Notice::AutoReply,
        ] {
            for window in [Window::Mail, Window::Calendar, Window::Contacts] {
                let words = notice.words(window, &time);
                assert!(!words.contains('\u{2014}') && !words.contains("No connection"), "{words}");
            }
        }
    }

    #[test]
    fn a_list_is_empty_only_when_everything_was_asked_and_it_could_be() {
        assert_eq!(ListState::of(0, false, None), ListState::Loading);
        assert_eq!(ListState::of(0, true, None), ListState::Empty);
        assert_eq!(ListState::of(0, true, Some(Held::Offline)), ListState::Held(Held::Offline), "offline is not empty");
        assert_eq!(ListState::of(3, false, None), ListState::Rows);
        assert_eq!(ListState::of(3, true, Some(Held::Stopped)), ListState::Rows, "rows are shown held or not");
    }

    #[test]
    fn only_a_problem_of_the_account_is_said_in_the_sidebar() {
        assert_eq!(Notice::AutoReply.problem(), None);
        assert!(Notice::Offline.problem().is_some());
        assert!(!Notice::VersionRefused.holds());
    }
}
