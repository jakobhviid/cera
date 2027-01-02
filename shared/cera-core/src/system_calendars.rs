//! Calendars into Proton from the system's calendars, run in the background over one platform's calendars
//! ([`Calendars`]: the Mac's EventKit, `calendar::event_store::RecordCalendars`; GNOME's Evolution Data Server,
//! `cera_linux::eds_calendars::EdsCalendars`, which its window process runs this [`Runner`] over, starting the runs
//! itself): each account's chosen calendars synced one after another
//! (`calendar::from_system`), never on a window's thread. A run starts a while after the accounts open
//! ([`FIRST_AFTER`], after the contacts' first), then every [`EVERY`], and at once when the person chooses a calendar or
//! answers a question in Settings; two runs never overlap (one asked for meanwhile runs after). Not while the request
//! guard has stopped anything, nor while the platform holds the background back, unless the person asked. A quit part
//! way leaves Proton and the record consistent, and the next start goes on.
//!
//! The words of the Mac's events mirror ("Show Events in the System Calendar") are here too, beside the
//! calendars' (DESIGN.md, "Events in the system calendar", "Calendars from the system").

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::watch;

use crate::calendar::from_system::{Conflict, SYNC_GAP, Synced, Take};
use crate::core::OpenAccount;
use crate::system_changes::{Changes, Followed, Following, Timing};
use crate::system_contacts::Access;

/// The first run, after the accounts open and the contacts' first run.
pub const FIRST_AFTER: Duration = Duration::from_secs(55);
/// The time between two runs.
pub const EVERY: Duration = Duration::from_secs(15 * 60);

/// What Calendars from the System says under its title, naming the platform's own calendars.
pub fn about(platform: crate::commands::Platform) -> &'static str {
    match platform {
        crate::commands::Platform::Linux => {
            "Copies the events of a calendar on this computer (GNOME Calendar, Evolution, your online accounts) into a Proton \
             calendar, and keeps them in step: an event changed or deleted there is changed or deleted in Proton. Events that \
             are only in Proton are never touched."
        }
        crate::commands::Platform::Mac => {
            "Copies the events of a calendar on this Mac (Calendar, your iCloud and other accounts) into a Proton calendar, and \
             keeps them in step: an event changed or deleted there is changed or deleted in Proton. Events that are only in \
             Proton are never touched."
        }
    }
}

/// A calendar of this computer's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The system's ID of it, kept in the account's record.
    pub id: String,
    pub name: String,
    /// Where it lives, as the system names it ("On My Mac", "iCloud"), or empty.
    pub place: String,
}

/// What Settings says where the person has refused Cera the Mac's calendars.
pub const DENIED: &str = "Cera may not use the calendars of this Mac. Allow Cera Mail in System Settings, Privacy & Security, Calendars.";

/// What the events mirror says before the person has been asked for the Mac's calendars.
pub const NOT_ASKED: &str = "Cera has not asked for the calendars of this Mac yet";

/// What the events mirror says where the Mac has no calendars kept on it alone: it never writes anywhere else.
pub const NO_LOCAL: &str = "This Mac has no calendars kept on it alone (On My Mac), so Cera copies no events into it: a \
     calendar anywhere else could send them to a server";

/// What the button says that asks for the Mac's calendars.
pub const SHOW_CALENDARS: &str = "Show Calendars…";

/// The system's calendars, one platform's. Every call may be slow and runs on the runner's own task.
#[async_trait::async_trait]
pub trait Calendars: Send + Sync {
    /// Whether the person lets Cera read them, without asking.
    async fn access(&self) -> Access;
    /// Asks the person (the system's question, the first time only), and says what they let.
    async fn ask(&self) -> Access;
    /// The calendars there are (Cera's own copies left out), or why none can be read. Never asks the person.
    async fn calendars(&self) -> Result<Vec<Source>, String>;
    /// Every event of `calendar` as iCalendar text, or why it could not be read whole.
    async fn events(&self, calendar: &str) -> Result<Vec<String>, String>;
    /// A ring for each change the system reports in `calendar`, for as long as it is held
    /// (`system_changes`); `Ok(None)` where the platform cannot say, so the timed run covers it.
    async fn changes(&self, _calendar: &str) -> Changes {
        Ok(None)
    }
}

/// What Settings shows of one account's calendar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Requests done of those the run means to make, while it runs.
    pub running: Option<(usize, usize)>,
    /// The last run's line, and what it holds back.
    pub line: Option<String>,
    pub conflicts: Vec<Conflict>,
    /// Events whose deletions wait for the person: the system's UIDs, names and how many deletions each.
    pub held: Vec<(String, String, usize)>,
    pub skipped: Vec<(String, String)>,
    pub backup: Option<PathBuf>,
}

impl State {
    /// What a run that ended says.
    pub fn of(synced: &Synced) -> Self {
        Self {
            running: None,
            line: Some(synced.line()),
            conflicts: synced.conflicts.clone(),
            held: synced.held.clone(),
            skipped: synced.skipped.clone(),
            backup: synced.backup.clone(),
        }
    }

    /// The calendar's line: its run's progress, or what its last run said; `synced_before` whether it synced into the
    /// calendar it syncs into now at an earlier start.
    pub fn line(&self, synced_before: bool) -> String {
        match (self.running, &self.line) {
            (Some((_, 0)), _) => "Syncing…".to_owned(),
            (Some((done, total)), _) => format!("Syncing: {done} of {total} steps"),
            (None, Some(line)) => line.clone(),
            (None, None) => if synced_before { "Waiting for the next sync" } else { "Waiting for the first sync" }.to_owned(),
        }
    }

    /// How many deletions wait.
    pub fn held_count(&self) -> usize {
        self.held.iter().map(|(_, _, count)| count).sum()
    }

    /// The line under the deletions waiting: up to three names.
    pub fn held_line(&self) -> String {
        let names: Vec<&str> = self.held.iter().take(3).map(|(_, name, _)| name.as_str()).collect();
        format!("{}{}: still in Proton until you choose", names.join(", "), if self.held.len() > 3 { ", …" } else { "" })
    }

    /// The line of the events not copied in full: up to three names with why, and how many more.
    pub fn skipped_line(&self) -> String {
        let names: Vec<String> =
            self.skipped.iter().take(3).map(|(name, why)| if name.is_empty() { why.clone() } else { format!("{name}: {why}") }).collect();
        let more = self.skipped.len().saturating_sub(3);
        if more > 0 { format!("{}; and {more} more", names.join("; ")) } else { names.join("; ") }
    }
}

/// "Sync “Birthdays” into Proton?"
pub fn ask_title(calendar: &str) -> String {
    format!("Sync “{calendar}” into Proton?")
}

/// The Proton calendar a system calendar goes into, as the question names it: “Personal”, or “Personal” of Work with
/// several accounts.
pub fn named(calendar: &str, account: Option<&str>) -> String {
    account.map_or_else(|| format!("“{calendar}”"), |account| format!("“{calendar}” of {account}"))
}

/// What choosing a calendar does, said before it is done; `into` as [`named`] says it.
pub fn ask_words(into: &str) -> String {
    format!(
        "Its events are copied into your Proton calendar {into} and kept in step: an event changed or deleted in this \
         calendar is changed or deleted in Proton, and Cera asks first when more than a few would be deleted at once. A \
         change made in Proton is kept until you choose. Events that are only in Proton are never touched. Turn it off to \
         stop; the copies then stay in Proton."
    )
}

pub const SYNC_EVENTS: &str = "Sync Events";

/// "8 events or occurrences were deleted from this calendar"
pub fn held_title(count: usize) -> String {
    format!("{count} events or occurrences were deleted from this calendar")
}

/// "Delete 8 Events from Proton?"
pub fn delete_title(count: usize) -> String {
    format!("Delete {count} Events from Proton?")
}

/// What Delete… says before the deletions go.
pub fn delete_words(calendar: &str) -> String {
    format!(
        "They were deleted from “{calendar}”. Cera first saves them in an iCalendar file, in its own folder’s \
         system-calendars/backups, then deletes them from Proton."
    )
}

/// "2 events not copied in full"
pub fn skipped_title(count: usize) -> String {
    if count == 1 { "1 event not copied in full".to_owned() } else { format!("{count} events not copied in full") }
}

pub const BACKED_UP: &str = "What was replaced or deleted was saved first";

/// What turning the events mirror on says before it starts (DESIGN.md).
pub const COPIES_OUT: &str = "This copies your decrypted events out of Cera’s encrypted store into the system’s calendar, \
     where other apps on this computer can read them. Turn it off to remove the copies.";

/// The events mirror's group, under its title, on the Mac.
pub const MIRROR_ABOUT: &str = "The events of the calendars you choose, for Calendar, its widgets and other apps \
     on this Mac, in calendars of Cera’s own under On My Mac. They are copies there: a change made to them in another app \
     is not taken back, and the next change in Cera writes over it.";

pub const SHOW_EVENTS_TITLE: &str = "Show Events in the System Calendar?";
pub const SHOW_EVENTS: &str = "Show Events";

/// What Remove… asks before events leave a copy.
pub const REMOVE_TITLE: &str = "Remove Events from the System Calendar?";
pub const REMOVE_WORDS: &str = "Cera first saves them in an iCalendar file, in its own folder’s system-calendar/backups, \
     then removes them from the system’s calendar. Nothing changes in Proton.";

/// An account's calendar: its user ID and the system calendar's ID. Every account is a key.
type Key = (String, String);

/// Which chosen sources a run covers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Only {
    All,
    /// Those whose changes are not heard now.
    Unfollowed,
    /// One account's source, run because it changed.
    One(Key),
}

/// A run asked for while another was under way.
struct Asked {
    accounts: Vec<Weak<OpenAccount>>,
    only: Only,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The runs over one platform's calendars, for every account open.
pub struct Runner {
    calendars: Arc<dyn Calendars>,
    states: Mutex<HashMap<Key, State>>,
    /// The series whose deletions the person said yes to, by account and calendar.
    allowed: Mutex<HashMap<Key, BTreeSet<String>>>,
    running: AtomicBool,
    /// What was asked while a run was under way, run after it; the same lock says the run is over.
    queued: Mutex<Vec<Asked>>,
    /// The system's changes heard now, and whether a run they ask for may start.
    following: Following,
    background: Mutex<Option<Arc<dyn Fn() -> bool + Send + Sync>>>,
    /// The accounts last given to [`Runner::follow`].
    known: Mutex<Vec<Weak<OpenAccount>>>,
    /// Rings whenever a calendar's state changes.
    told: watch::Sender<u64>,
}

impl Runner {
    pub fn new(calendars: Arc<dyn Calendars>) -> Arc<Self> {
        Self::timed(calendars, Timing::default())
    }

    /// The same, waiting the times `timing` says before a change is run (a test's are short).
    pub fn timed(calendars: Arc<dyn Calendars>, timing: Timing) -> Arc<Self> {
        Arc::new(Self {
            calendars,
            states: Mutex::default(),
            allowed: Mutex::default(),
            running: AtomicBool::new(false),
            queued: Mutex::default(),
            following: Following::new(timing),
            background: Mutex::new(None),
            known: Mutex::default(),
            told: watch::channel(0).0,
        })
    }

    /// The platform's calendars, where the person allowed it.
    pub async fn sources(&self) -> Result<Vec<Source>, String> {
        self.calendars.calendars().await
    }

    /// Whether the person lets Cera read them, without asking.
    pub async fn access(&self) -> Access {
        self.calendars.access().await
    }

    /// Asks the person, once; then the page reads them.
    pub async fn ask(&self) -> Access {
        let access = self.calendars.ask().await;
        self.tell();
        access
    }

    /// Rings whenever a calendar's state changes, or a run starts or ends.
    pub fn told(&self) -> watch::Receiver<u64> {
        self.told.subscribe()
    }

    fn tell(&self) {
        self.told.send_modify(|count| *count += 1);
    }

    /// The state of `user_id`'s system calendar `source`.
    pub fn state(&self, user_id: &str, source: &str) -> State {
        locked(&self.states).get(&(user_id.to_owned(), source.to_owned())).cloned().unwrap_or_default()
    }

    fn set_state(&self, user_id: &str, source: &str, change: impl FnOnce(&mut State)) {
        change(locked(&self.states).entry((user_id.to_owned(), source.to_owned())).or_default());
        self.tell();
    }

    /// Whether a run is under way.
    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Says whether a run the system's changes ask for may start now (the request guard has stopped nothing, the
    /// connection is not metered, the platform holds nothing back); without it, one may.
    pub fn allow_background(&self, allowed: impl Fn() -> bool + Send + Sync + 'static) {
        *locked(&self.background) = Some(Arc::new(allowed));
    }

    /// Follows the system's changes of the calendars chosen in `accounts`, in place of the timed run where the platform can
    /// say them (`system_changes`): one newly chosen is followed from now, one let go of no longer. Called again
    /// whenever the accounts or the choice change.
    pub async fn follow(self: &Arc<Self>, accounts: Vec<Arc<OpenAccount>>) {
        *locked(&self.known) = accounts.iter().map(Arc::downgrade).collect();
        drop(accounts);
        self.follow_known().await;
    }

    async fn follow_known(self: &Arc<Self>) {
        let accounts: Vec<Arc<OpenAccount>> = locked(&self.known).iter().filter_map(Weak::upgrade).collect();
        let mut wanted = Vec::new();
        for open in accounts {
            match open.calendars_from_system().await {
                Ok(chosen) => wanted.extend(chosen.into_iter().map(|calendar| (Arc::clone(&open), calendar.id))),
                Err(error) => tracing::warn!(%error, "the chosen system calendars could not be read"),
            }
        }
        self.following.set(self, wanted);
    }

    /// Runs every chosen calendar of `accounts`, one after another, on the runtime it is called on; asked for while one
    /// runs, it runs again after.
    pub fn run(self: &Arc<Self>, accounts: Vec<Arc<OpenAccount>>) {
        self.start(accounts, Only::All);
    }

    /// The timed run: every chosen calendar the system's changes are not heard of now (`system_changes`), as [`Runner::run`]
    /// runs.
    pub fn run_unfollowed(self: &Arc<Self>, accounts: Vec<Arc<OpenAccount>>) {
        self.start(accounts, Only::Unfollowed);
    }

    fn start(self: &Arc<Self>, accounts: Vec<Arc<OpenAccount>>, only: Only) {
        let weak: Vec<Weak<OpenAccount>> = accounts.iter().map(Arc::downgrade).collect();
        drop(accounts);
        {
            let mut queued = locked(&self.queued);
            if self.running.swap(true, Ordering::SeqCst) {
                // The same asked twice is run once.
                let same = queued.iter().any(|asked| asked.only == only && asked.accounts.len() == weak.len() && asked.accounts.iter().zip(&weak).all(|(a, b)| a.ptr_eq(b)));
                if !same {
                    queued.push(Asked { accounts: weak, only });
                }
                return;
            }
        }
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let mut asked = vec![Asked { accounts: weak, only }];
            loop {
                for Asked { accounts, only } in asked {
                    for account in &accounts {
                        // Held for one calendar at a time, so signing the account out waits for that calendar alone.
                        let Some(open) = account.upgrade() else { continue };
                        let chosen = match open.calendars_from_system().await {
                            Ok(chosen) => chosen,
                            Err(error) => {
                                tracing::warn!(%error, "the chosen system calendars could not be read");
                                continue;
                            }
                        };
                        let user_id = open.user_id.clone();
                        drop(open);
                        for calendar in chosen {
                            let wanted = match &only {
                                Only::All => true,
                                Only::Unfollowed => !this.following.live(&(user_id.clone(), calendar.id.clone())),
                                Only::One(key) => *key == (user_id.clone(), calendar.id.clone()),
                            };
                            if !wanted {
                                continue;
                            }
                            let Some(open) = account.upgrade() else { break };
                            this.sync_one(&open, &calendar.id).await;
                        }
                    }
                }
                let mut queued = locked(&this.queued);
                if queued.is_empty() {
                    this.running.store(false, Ordering::SeqCst);
                    break;
                }
                asked = std::mem::take(&mut *queued);
            }
            this.tell();
        });
    }

    async fn sync_one(&self, open: &Arc<OpenAccount>, source: &str) {
        let user_id = open.user_id.clone();
        self.set_state(&user_id, source, |state| state.running = Some((0, 0)));
        let read = self.calendars.events(source).await;
        let key = (user_id.clone(), source.to_owned());
        let yes = locked(&self.allowed).get(&key).cloned().unwrap_or_default();
        let progress = |done, total| self.set_state(&user_id, source, |state| state.running = Some((done, total)));
        match open.sync_calendar_from_system(source, read, &yes, SYNC_GAP, progress).await {
            Ok(synced) => {
                tracing::info!(
                    made = synced.made,
                    changed = synced.changed,
                    deleted = synced.deleted,
                    unchanged = synced.unchanged,
                    asked = synced.asked,
                    conflicts = synced.conflicts.len(),
                    held = synced.held.len(),
                    skipped = synced.skipped.len(),
                    stopped = ?synced.stopped,
                    "a system calendar synced into Proton"
                );
                if synced.held.is_empty() {
                    locked(&self.allowed).remove(&key);
                }
                self.set_state(&user_id, source, |state| *state = State::of(&synced));
            }
            Err(error) => {
                tracing::warn!(%error, "a system calendar could not be synced into Proton");
                self.set_state(&user_id, source, |state| {
                    state.running = None;
                    state.line = Some(format!("Not synced: {error}"));
                });
            }
        }
    }

    /// The person said yes to the deletions waiting in `open`'s system calendar `source`: they go at the next run,
    /// which starts now.
    pub fn allow_deletions(self: &Arc<Self>, open: &Arc<OpenAccount>, source: &str) {
        let series: BTreeSet<String> = self.state(&open.user_id, source).held.into_iter().map(|(uid, _, _)| uid).collect();
        locked(&self.allowed).entry((open.user_id.clone(), source.to_owned())).or_default().extend(series);
        self.run(vec![Arc::clone(open)]);
    }

    /// The person took `take` for the conflict of the system series `series` in `open`'s calendar `source`: kept, then
    /// a run.
    pub async fn resolve(self: &Arc<Self>, open: &Arc<OpenAccount>, source: &str, series: &str, take: Take) -> Result<(), String> {
        let Some(conflict) = self.state(&open.user_id, source).conflicts.into_iter().find(|conflict| conflict.series == series) else {
            return Err("That event no longer waits for a choice.".to_owned());
        };
        open.resolve_calendar_from_system(source, &conflict, take).await.map_err(|error| error.to_string())?;
        self.run(vec![Arc::clone(open)]);
        Ok(())
    }

    /// Chooses `open`'s system calendar `source` (named `name`) into its calendar `into`, or no longer, then runs; a
    /// calendar no longer chosen forgets its state.
    pub async fn choose(self: &Arc<Self>, open: &Arc<OpenAccount>, source: &str, name: &str, into: Option<&str>) -> Result<(), String> {
        open.choose_calendar_from_system(source, name, into).await.map_err(|error| error.to_string())?;
        locked(&self.states).remove(&(open.user_id.clone(), source.to_owned()));
        self.tell();
        if into.is_some() {
            self.run(vec![Arc::clone(open)]);
        }
        // Followed from now, or no longer.
        self.follow_known().await;
        Ok(())
    }
}

#[async_trait::async_trait]
impl Followed for Runner {
    async fn changes(&self, source: &str) -> Changes {
        self.calendars.changes(source).await
    }

    fn changed(self: &Arc<Self>, open: &Arc<OpenAccount>, source: &str) -> bool {
        if locked(&self.background).as_ref().is_some_and(|allowed| !allowed()) {
            return false;
        }
        self.start(vec![Arc::clone(open)], Only::One((open.user_id.clone(), source.to_owned())));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calendars_line_says_its_progress_or_its_last_run() {
        assert_eq!(State::default().line(false), "Waiting for the first sync");
        assert_eq!(State::default().line(true), "Waiting for the next sync");
        assert_eq!(State { running: Some((0, 0)), ..State::default() }.line(true), "Syncing…");
        assert_eq!(State { running: Some((12, 211)), ..State::default() }.line(true), "Syncing: 12 of 211 steps");
    }

    #[test]
    fn what_waits_is_said_in_a_few_names() {
        let held = (1..=4).map(|n| (format!("uid-{n}"), format!("Event {n}"), 2)).collect();
        let state = State { held, skipped: vec![("Trip".to_owned(), "extra dates".to_owned())], ..State::default() };
        assert_eq!(state.held_count(), 8);
        assert_eq!(state.held_line(), "Event 1, Event 2, Event 3, …: still in Proton until you choose");
        assert_eq!(state.skipped_line(), "Trip: extra dates");
        assert_eq!(skipped_title(2), "2 events not copied in full");
        assert_eq!(named("Personal", Some("Work")), "“Personal” of Work");
        assert!(ask_words(&named("Personal", None)).starts_with("Its events are copied into your Proton calendar “Personal” and kept in step"));
    }
}
