//! Contacts into Proton from the system's address books, run in the background over one platform's books
//! ([`Books`]: the Mac's Contacts framework; GNOME's Evolution Data Server, `cera_linux::eds_contacts::EdsContacts`,
//! which its window process runs this [`Runner`] over, starting the runs itself): each account's
//! chosen books synced one after another (`contacts::sync`), never on a window's thread. A run starts a while after the
//! accounts open ([`FIRST_AFTER`]), then every [`EVERY`], and at once when the person chooses a book or answers a
//! question in Settings; two runs never overlap (one asked for meanwhile runs after). Not while the request guard has
//! stopped anything, nor while the platform holds the background back, unless the person asked. A quit part way leaves
//! Proton and the record consistent, and the next start goes on.
//!
//! What each book's last run said, its progress and what it holds back are kept here for Settings, with the words it
//! says them in (DESIGN.md, "Contacts from the system"), which GNOME's Preferences says too.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::watch;

use crate::contacts::{Conflict, SYNC_GAP, Synced, SystemCard};
use crate::core::OpenAccount;
use crate::system_changes::{Changes, Followed, Following, Timing};

/// The first run, after the accounts open and the first looks are made.
pub const FIRST_AFTER: Duration = Duration::from_secs(40);
/// The time between two runs.
pub const EVERY: Duration = Duration::from_secs(15 * 60);

/// The group's title.
pub const TITLE: &str = "Contacts from the System";

/// What the group says under its title, naming the platform's own address books.
pub fn about(platform: crate::commands::Platform) -> &'static str {
    match platform {
        crate::commands::Platform::Linux => {
            "Copies the contacts of an address book on this computer (GNOME Contacts, Evolution, your online accounts) into \
             Proton, and keeps them in step: a contact changed or deleted there is changed or deleted in Proton. Contacts that \
             are only in Proton are never touched."
        }
        crate::commands::Platform::Mac => {
            "Copies the contacts of an address book on this Mac (Contacts, your iCloud and other accounts) into Proton, and \
             keeps them in step: a contact changed or deleted there is changed or deleted in Proton. Contacts that are only \
             in Proton are never touched."
        }
    }
}

/// An address book of this computer's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemBook {
    /// The system's ID of it, kept in the account's record.
    pub id: String,
    pub name: String,
    /// Where it lives, as the system names it ("On My Mac", "iCloud"), or empty.
    pub place: String,
}

/// Whether the person lets Cera read the system's address books.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Not asked yet: asked only when the person asks to see them (Settings' Show Address Books…), never on its own.
    NotAsked,
    Allowed,
    /// Refused, in System Settings or at the question.
    Denied,
}

/// What Settings says where the person has refused Cera the Mac's contacts.
pub const DENIED: &str = "Cera may not read the contacts of this Mac. Allow Cera Mail in System Settings, Privacy & Security, Contacts.";

/// What the button says that asks for them.
pub const SHOW_BOOKS: &str = "Show Address Books…";

/// The system's address books, one platform's. Every call may be slow and runs on the runner's own task.
#[async_trait::async_trait]
pub trait Books: Send + Sync {
    /// Whether the person lets Cera read them, without asking.
    async fn access(&self) -> Access;
    /// Asks the person (the system's question, the first time only), and says what they let.
    async fn ask(&self) -> Access;
    /// The books there are, or why none can be read. Never asks the person.
    async fn books(&self) -> Result<Vec<SystemBook>, String>;
    /// Every card of `book`, each by its ID there, or why it could not be read.
    async fn cards(&self, book: &str) -> Result<Vec<SystemCard>, String>;
    /// A ring for each change the system reports in `book`, for as long as it is held (`system_changes`);
    /// `Ok(None)` where the platform cannot say, so the timed run covers it.
    async fn changes(&self, _book: &str) -> Changes {
        Ok(None)
    }
}

/// What Settings shows of one account's book.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Requests done of those the run means to make, while it runs.
    pub running: Option<(usize, usize)>,
    /// The last run's line, and what it holds back.
    pub line: Option<String>,
    pub conflicts: Vec<Conflict>,
    /// Deletions waiting for the person: the system's IDs and names.
    pub held: Vec<(String, String)>,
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

    /// The book's line: its run's progress, or what its last run said; `synced_before` whether it synced into the
    /// account it syncs into now at an earlier start, so a start is never said to wait for a first sync again.
    pub fn line(&self, synced_before: bool) -> String {
        match (self.running, &self.line) {
            (Some((_, 0)), _) => "Syncing…".to_owned(),
            (Some((done, total)), _) => format!("Syncing: {done} of {total} steps"),
            (None, Some(line)) => line.clone(),
            (None, None) => if synced_before { "Waiting for the next sync" } else { "Waiting for the first sync" }.to_owned(),
        }
    }

    /// The line of the contacts not copied: up to three names with why, and how many more.
    pub fn skipped_line(&self) -> String {
        let names: Vec<String> =
            self.skipped.iter().take(3).map(|(name, why)| if name.is_empty() { why.clone() } else { format!("{name}: {why}") }).collect();
        let more = self.skipped.len().saturating_sub(3);
        if more > 0 { format!("{}; and {more} more", names.join("; ")) } else { names.join("; ") }
    }

    /// The line under the deletions waiting: up to three names.
    pub fn held_line(&self) -> String {
        let names: Vec<&str> = self.held.iter().take(3).map(|(_, name)| name.as_str()).collect();
        format!("{}{}: still in Proton until you choose", names.join(", "), if self.held.len() > 3 { ", …" } else { "" })
    }
}

/// "Sync “Personal” into Proton?"
pub fn ask_title(book: &str) -> String {
    format!("Sync “{book}” into Proton?")
}

/// What choosing a book does, said before it is done; `into` is "your Proton account" or "your Proton account Work".
pub fn ask_words(into: &str) -> String {
    format!(
        "Its contacts are copied into {into} and kept in step: a contact changed or deleted in this address book is changed \
         or deleted in Proton, and Cera asks first when more than a few would be deleted at once. Contacts that are only in \
         Proton are never touched. Turn it off to stop; the copies then stay in Proton."
    )
}

/// The account a book goes into, as [`ask_words`] says it: named only where there are several.
pub fn into_words(label: Option<&str>) -> String {
    label.map_or_else(|| "your Proton account".to_owned(), |label| format!("your Proton account {label}"))
}

pub const SYNC_CONTACTS: &str = "Sync Contacts";

/// "8 contacts were deleted from this address book"
pub fn held_title(count: usize) -> String {
    format!("{count} contacts were deleted from this address book")
}

/// "Delete 8 Contacts from Proton?"
pub fn delete_title(count: usize) -> String {
    format!("Delete {count} Contacts from Proton?")
}

/// What Delete… says before the deletions go.
pub fn delete_words(book: &str) -> String {
    format!(
        "They were deleted from “{book}”. Cera first saves them in a vCard file, in its own folder’s system-contacts/backups, \
         then deletes them from Proton."
    )
}

/// "2 contacts not copied"
pub fn skipped_title(count: usize) -> String {
    if count == 1 { "1 contact not copied".to_owned() } else { format!("{count} contacts not copied") }
}

pub const BACKED_UP: &str = "The deleted contacts were saved first";
pub const USE_THIS_COMPUTERS: &str = "Use This Computer’s";
pub const KEEP_PROTONS: &str = "Keep Proton’s";

/// An account's book: its user ID and the book's ID. Every account is a key.
type Key = (String, String);

/// The runs over one platform's books, for every account open.
pub struct Runner {
    books: Arc<dyn Books>,
    states: Mutex<HashMap<Key, State>>,
    /// The deletions the person said yes to, by account and book.
    allowed: Mutex<HashMap<Key, BTreeSet<String>>>,
    running: AtomicBool,
    /// What was asked while a run was under way, run after it; the same lock says the run is over.
    queued: Mutex<Vec<Asked>>,
    /// The system's changes heard now, and whether a run they ask for may start.
    following: Following,
    background: Mutex<Option<Arc<dyn Fn() -> bool + Send + Sync>>>,
    /// The accounts last given to [`Runner::follow`].
    known: Mutex<Vec<Weak<OpenAccount>>>,
    /// Rings whenever a book's state changes.
    told: watch::Sender<u64>,
}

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

impl Runner {
    pub fn new(books: Arc<dyn Books>) -> Arc<Self> {
        Self::timed(books, Timing::default())
    }

    /// The same, waiting the times `timing` says before a change is run (a test's are short).
    pub fn timed(books: Arc<dyn Books>, timing: Timing) -> Arc<Self> {
        Arc::new(Self {
            books,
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

    /// The platform's books, where the person allowed it.
    pub async fn books(&self) -> Result<Vec<SystemBook>, String> {
        self.books.books().await
    }

    /// Whether the person lets Cera read them, without asking.
    pub async fn access(&self) -> Access {
        self.books.access().await
    }

    /// Asks the person, once; then the page reads them.
    pub async fn ask(&self) -> Access {
        let access = self.books.ask().await;
        self.tell();
        access
    }

    /// Rings whenever a book's state changes, or a run starts or ends.
    pub fn told(&self) -> watch::Receiver<u64> {
        self.told.subscribe()
    }

    fn tell(&self) {
        self.told.send_modify(|count| *count += 1);
    }

    /// The state of `user_id`'s book `book`.
    pub fn state(&self, user_id: &str, book: &str) -> State {
        locked(&self.states).get(&(user_id.to_owned(), book.to_owned())).cloned().unwrap_or_default()
    }

    fn set_state(&self, user_id: &str, book: &str, change: impl FnOnce(&mut State)) {
        change(locked(&self.states).entry((user_id.to_owned(), book.to_owned())).or_default());
        self.tell();
    }

    /// Whether a run is under way: quitting then says so.
    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Says whether a run the system's changes ask for may start now (the request guard has stopped nothing, the
    /// connection is not metered, the platform holds nothing back); without it, one may.
    pub fn allow_background(&self, allowed: impl Fn() -> bool + Send + Sync + 'static) {
        *locked(&self.background) = Some(Arc::new(allowed));
    }

    /// Follows the system's changes of the books chosen in `accounts`, in place of the timed run where the platform can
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
            match open.system_books().await {
                Ok(chosen) => wanted.extend(chosen.into_iter().map(|book| (Arc::clone(&open), book.id))),
                Err(error) => tracing::warn!(%error, "the chosen system books could not be read"),
            }
        }
        self.following.set(self, wanted);
    }

    /// Runs every chosen book of `accounts`, one after another, on the runtime it is called on; asked for while one
    /// runs, it runs again after.
    pub fn run(self: &Arc<Self>, accounts: Vec<Arc<OpenAccount>>) {
        self.start(accounts, Only::All);
    }

    /// The timed run: every chosen book the system's changes are not heard of now (`system_changes`), as [`Runner::run`]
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
                        // Held for one book at a time, so signing the account out waits for that book alone.
                        let Some(open) = account.upgrade() else { continue };
                        let chosen = match open.system_books().await {
                            Ok(chosen) => chosen,
                            Err(error) => {
                                tracing::warn!(%error, "the chosen system books could not be read");
                                continue;
                            }
                        };
                        let user_id = open.user_id.clone();
                        drop(open);
                        for book in chosen {
                            let wanted = match &only {
                                Only::All => true,
                                Only::Unfollowed => !this.following.live(&(user_id.clone(), book.id.clone())),
                                Only::One(key) => *key == (user_id.clone(), book.id.clone()),
                            };
                            if !wanted {
                                continue;
                            }
                            let Some(open) = account.upgrade() else { break };
                            this.sync_one(&open, &book.id).await;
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

    async fn sync_one(&self, open: &Arc<OpenAccount>, book: &str) {
        let user_id = open.user_id.clone();
        self.set_state(&user_id, book, |state| state.running = Some((0, 0)));
        let read = self.books.cards(book).await;
        let key = (user_id.clone(), book.to_owned());
        let yes = locked(&self.allowed).get(&key).cloned().unwrap_or_default();
        let progress = |done, total| self.set_state(&user_id, book, |state| state.running = Some((done, total)));
        match open.sync_from_system(book, read, &yes, SYNC_GAP, progress).await {
            Ok(synced) => {
                tracing::info!(
                    made = synced.made,
                    changed = synced.changed,
                    deleted = synced.deleted,
                    unchanged = synced.unchanged,
                    asked = synced.asked,
                    conflicts = synced.conflicts.len(),
                    held = synced.held.len(),
                    stopped = ?synced.stopped,
                    "an address book synced into Proton"
                );
                if synced.held.is_empty() {
                    locked(&self.allowed).remove(&key);
                }
                self.set_state(&user_id, book, |state| *state = State::of(&synced));
            }
            Err(error) => {
                tracing::warn!(%error, "an address book could not be synced into Proton");
                self.set_state(&user_id, book, |state| {
                    state.running = None;
                    state.line = Some(format!("Not synced: {error}"));
                });
            }
        }
    }

    /// The person said yes to the deletions waiting in `open`'s book `book`: they go at the next run, which starts now.
    pub fn allow_deletions(self: &Arc<Self>, open: &Arc<OpenAccount>, book: &str) {
        let uids: BTreeSet<String> = self.state(&open.user_id, book).held.into_iter().map(|(uid, _)| uid).collect();
        locked(&self.allowed).entry((open.user_id.clone(), book.to_owned())).or_default().extend(uids);
        self.run(vec![Arc::clone(open)]);
    }

    /// The person took `take` for the conflict of the system's contact `uid` in `open`'s book `book`: kept, then a run.
    pub async fn resolve(self: &Arc<Self>, open: &Arc<OpenAccount>, book: &str, uid: &str, take: crate::contacts::Take) -> Result<(), String> {
        let Some(conflict) = self.state(&open.user_id, book).conflicts.into_iter().find(|conflict| conflict.system_uid == uid) else {
            return Err("That contact no longer waits for a choice.".to_owned());
        };
        open.resolve_system_conflict(book, &conflict, take).await.map_err(|error| error.to_string())?;
        self.run(vec![Arc::clone(open)]);
        Ok(())
    }

    /// Chooses `open`'s book `book` (named `name`) or no longer, then runs; a book no longer chosen forgets its state.
    pub async fn choose(self: &Arc<Self>, open: &Arc<OpenAccount>, book: &str, name: &str, on: bool) -> Result<(), String> {
        open.choose_system_book(book, name, on).await.map_err(|error| error.to_string())?;
        if on {
            self.run(vec![Arc::clone(open)]);
        } else {
            locked(&self.states).remove(&(open.user_id.clone(), book.to_owned()));
            self.tell();
        }
        // Followed from now, or no longer.
        self.follow_known().await;
        Ok(())
    }
}

#[async_trait::async_trait]
impl Followed for Runner {
    async fn changes(&self, source: &str) -> Changes {
        self.books.changes(source).await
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
    fn a_books_line_says_its_progress_or_its_last_run() {
        assert_eq!(State::default().line(false), "Waiting for the first sync");
        assert_eq!(State::default().line(true), "Waiting for the next sync");
        assert_eq!(State { running: Some((0, 0)), ..State::default() }.line(true), "Syncing…");
        assert_eq!(State { running: Some((2, 13)), ..State::default() }.line(true), "Syncing: 2 of 13 steps");
        assert_eq!(State { line: Some("In step: 3 contacts".to_owned()), ..State::default() }.line(true), "In step: 3 contacts");
    }

    #[test]
    fn what_waits_is_said_in_a_few_names() {
        let held = (1..=5).map(|n| (format!("uid-{n}"), format!("Name {n}"))).collect();
        let state = State { held, skipped: vec![("".to_owned(), "no name".to_owned()), ("Ann".to_owned(), "refused".to_owned())], ..State::default() };
        assert_eq!(state.held_line(), "Name 1, Name 2, Name 3, …: still in Proton until you choose");
        assert_eq!(state.skipped_line(), "no name; Ann: refused");
        assert_eq!(skipped_title(1), "1 contact not copied");
        assert_eq!(into_words(None), "your Proton account");
        assert!(ask_words(&into_words(Some("Work"))).starts_with("Its contacts are copied into your Proton account Work and kept in step"));
    }
}
