//! The one contacts area (ROADMAP.md, "Contacts across accounts"; DESIGN.md, "Accounts", the bond): while an account
//! follows a main account ([`super::bond`]) and both are open, the two are one area, and every read a window makes
//! of the follower's contacts leaves out Cera's copies of the main account's, so a person is one card, one name, one
//! picture, one suggestion and one row in Go To, and editing them edits the main account's card. The rule is here, in
//! the store's own reads, so GNOME's windows and the Mac's apps follow it without a rule of their own:
//!
//! - [`settle`] is the one call a window makes: as its accounts open and close, and after a bond is made or left. It
//!   reads each account's record from its store (no request) and has each follower whose main is among `accounts` leave
//!   out its copies, rung to every [`OpenAccount::watch_contacts`] so the windows read again.
//! - What leaves the copies out: [`OpenAccount::contacts`] (and with it the person card, a sender's name and picture,
//!   Go To's people, the Contacts window's list, the desktop's search, the duplicates Merge offers and the AI agents'
//!   contacts), [`OpenAccount::recipient_suggestions`], [`OpenAccount::contact_group_members`],
//!   [`OpenAccount::contact_groups`] (a group of the follower's that holds copies alone is the bond's copy of a main's
//!   group, and is not listed; the others count only what is shown) and the contacts' cards' fill, which fetches no
//!   copy's card while it is not shown (the bond reads what it needs itself).
//! - **Only while the main account is open beside the follower.** A copy whose original cannot be shown (the main
//!   account signed out, or Proton ended its session) is shown as the follower's card, so no one vanishes; a follower
//!   turned off ([`super::bond::leave`] keeping the copies) shows them again as ordinary cards.
//! - The follower's own contacts (not yet brought into the main account, or added outside Cera) are shown as its own,
//!   as ever. Without a bond nothing changes: Save Contacts In's order holds ([`crate::save_in`]).
//!
//! [`Runner`] is the bond's runner the windows start beside it: a task per follower whose main is the account Save
//! Contacts In chose, calling [`super::bond::run`] at the start (where [`super::bond::standing`] left it), when the
//! main account's contacts ring, and again at [`super::bond::Ran::next`] (the first copy's pace, never sooner).

use std::borrow::Borrow;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::bond::{self, Standing};
use mail_stash::params;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How long the runner waits after the main account's contacts ring before it runs, so a burst (an import, Proton's
/// refresh, the cards' fill) is one run.
pub const SETTLE: Duration = Duration::from_secs(2);

/// What an account holds of the area: the main account it follows while that one is open beside it (its copies' UIDs
/// begin with [`bond::main_mark`] of it), and a ring for the account's contacts' watches when that changes.
pub(crate) struct Held {
    main: Mutex<Option<String>>,
    rung: tokio::sync::watch::Sender<u64>,
}

impl Default for Held {
    fn default() -> Self {
        Self { main: Mutex::new(None), rung: tokio::sync::watch::Sender::new(0) }
    }
}

impl Held {
    /// A receiver that sees each change of the area from now on.
    pub(crate) fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.rung.subscribe()
    }
}

/// Which open accounts follow which, as [`settle`] found them: each follower with its main account, both open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Area {
    follows: Vec<(String, String)>,
}

impl Area {
    /// No account follows another that is open: every account's contacts are its own, as without a bond.
    pub fn is_empty(&self) -> bool {
        self.follows.is_empty()
    }

    /// The main account `user_id` follows, when it is open.
    pub fn main_of(&self, user_id: &str) -> Option<&str> {
        self.follows.iter().find(|(follower, _)| follower == user_id).map(|(_, main)| main.as_str())
    }

    /// Whether `user_id` is the main account of an open follower.
    pub fn is_main(&self, user_id: &str) -> bool {
        self.follows.iter().any(|(_, main)| main == user_id)
    }

    /// Each follower with its main account.
    pub fn follows(&self) -> &[(String, String)] {
        &self.follows
    }
}

impl OpenAccount {
    /// The main account whose contacts this account holds copies of and leaves out of its reads ([`settle`]): none
    /// without a bond, or while the main account is not open beside it.
    pub fn in_area_of(&self) -> Option<String> {
        self.area.main.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The start of the UIDs this account's reads leave out, while it does.
    pub(crate) fn hidden_mark(&self) -> Option<String> {
        self.in_area_of().map(|main| bond::main_mark(&main))
    }

    pub(crate) fn area_held(&self) -> &Held {
        &self.area
    }

    /// Sets the main account whose copies are left out; rings the contacts' watches when that changed.
    fn set_area(&self, main: Option<String>) -> bool {
        let changed = {
            let mut held = self.area.main.lock().unwrap_or_else(PoisonError::into_inner);
            let changed = *held != main;
            *held = main;
            changed
        };
        if changed {
            self.area.rung.send_modify(|count| *count += 1);
        }
        changed
    }


    /// The local IDs of the contacts this account's reads leave out, from its store: none without a bond, or while
    /// the main account is not open beside it.
    pub(crate) async fn hidden_contacts(&self) -> Result<HashSet<u64>, MailError> {
        let Some(mark) = self.hidden_mark() else { return Ok(HashSet::new()) };
        let tether = self.context().user_stash().connection();
        let ids: Vec<i64> = tether
            .query_values(
                "SELECT local_id AS value FROM contacts WHERE substr(uid, 1, ?) = ?",
                params![i64::try_from(mark.len()).unwrap_or_default(), mark],
            )
            .await
            .map_err(sdk)?;
        Ok(ids.into_iter().map(i64::unsigned_abs).collect())
    }

    /// How many of the addresses in the group `group` (Proton's ID for it) belong to contacts this account's reads
    /// leave out: none without a bond.
    pub(crate) async fn hidden_in_group(&self, group: &str) -> Result<usize, MailError> {
        let Some(mark) = self.hidden_mark() else { return Ok(0) };
        let tether = self.context().user_stash().connection();
        tether
            .query_value(
                "SELECT COUNT(DISTINCT contact_email_groups.local_contact_email_id) FROM contact_email_groups \
                 JOIN contact_emails ON contact_emails.local_id = contact_email_groups.local_contact_email_id \
                 JOIN contacts ON contacts.local_id = contact_emails.local_contact_id \
                 WHERE contact_email_groups.local_contact_group_id = (SELECT local_id FROM contact_group WHERE remote_id = ? LIMIT 1) \
                 AND substr(contacts.uid, 1, ?) = ?",
                params![group.to_owned(), i64::try_from(mark.len()).unwrap_or_default(), mark],
            )
            .await
            .map_err(sdk)
    }
}

/// Whether a contact with `uid` is left out of the reads of an account whose hidden copies' UIDs begin with `mark`.
pub(crate) fn hides(mark: Option<&str>, uid: &str) -> bool {
    mark.is_some_and(|mark| uid.starts_with(mark))
}

/// Reads the area of `accounts` (the open ones) from their stores, asking Proton nothing, and has each follower whose
/// main account is among them leave out its copies (ringing its contacts' watches when that changed); the others show
/// every card they hold. A window calls it as its accounts open and close, and after a bond is made or left.
pub async fn settle<A: Borrow<OpenAccount> + Sync>(accounts: &[A]) -> Area {
    let open: Vec<&str> = accounts.iter().map(|account| account.borrow().user_id.as_str()).collect();
    let mut follows = Vec::new();
    for account in accounts {
        let account: &OpenAccount = account.borrow();
        let main = match bond::standing(account).await {
            Ok(Standing::Follows { main, .. }) if main != account.user_id && open.contains(&main.as_str()) => Some(main),
            Ok(_) => None,
            Err(error) => {
                // An unreadable record shows the copies, as without a bond: no one vanishes.
                tracing::warn!(%error, "the bond's record could not be read");
                None
            }
        };
        if let Some(main) = &main {
            follows.push((account.user_id.clone(), main.clone()));
        }
        account.set_area(main);
    }
    Area { follows }
}

/// What the core process keeps of the bond's runner so that a window's act can stop it and start it again, as GNOME's
/// `contacts_area` does for its own: the runner itself, and a ring that says the bond was made or left (or an option the
/// runner reads changed) so it is started again where the records left each follower. While an act holds it
/// ([`BondControl::hold`]) no runner is started, so a follower being turned off is never copied to meanwhile.
#[derive(Default)]
pub struct BondControl {
    runner: Mutex<Option<Runner>>,
    holds: std::sync::atomic::AtomicUsize,
    ring: tokio::sync::Notify,
}

/// A hold on the runner: dropped, the runner starts again.
pub struct BondHold<'a>(&'a BondControl);

impl Drop for BondHold<'_> {
    fn drop(&mut self) {
        self.0.holds.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        self.0.ring.notify_one();
    }
}

impl BondControl {
    /// Stops the runner now and keeps it stopped until the hold is dropped.
    pub fn hold(&self) -> BondHold<'_> {
        self.holds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        drop(self.runner.lock().unwrap_or_else(PoisonError::into_inner).take());
        BondHold(self)
    }

    /// A bond was made or left, or an option the runner reads changed: the area is settled and the runner started again.
    pub fn changed(&self) {
        self.ring.notify_one();
    }

    /// Whether an act holds the runner stopped.
    pub fn held(&self) -> bool {
        self.holds.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    /// Waits for a ring ([`BondControl::changed`], or a hold let go).
    pub async fn rung(&self) {
        self.ring.notified().await;
    }

    /// Keeps `runner` running, the last one stopped; it is dropped at once where an act holds the runner.
    pub fn keep(&self, runner: Option<Runner>) {
        let runner = runner.filter(|_| !self.held());
        *self.runner.lock().unwrap_or_else(PoisonError::into_inner) = runner;
    }
}

/// The bond's runner: one task per follower whose main account is open and is the one Save Contacts In chose, each
/// running [`bond::run`] when it is due. Dropped, every task stops (a run stopped part way goes on at the next start).
pub struct Runner {
    tasks: Vec<tokio::task::AbortHandle>,
}

impl Drop for Runner {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Runner {
    /// Starts a task on the current runtime for each follower in `area` whose main is `save_in` (a follower whose copies
    /// follow another account waits for the person on the Sync page: changing Save Contacts In never rewrites a
    /// follower's cards in silence), with `options` read at each run (Preferences' Copy Encryption Keys Too and what
    /// becomes of contacts added outside Cera).
    pub fn start(area: &Area, accounts: &[Arc<OpenAccount>], save_in: Option<&str>, options: Arc<dyn Fn() -> bond::Options + Send + Sync>) -> Self {
        Self::start_settling(area, accounts, save_in, options, SETTLE)
    }

    /// [`Runner::start`] with its own wait after a ring, for a test.
    #[doc(hidden)]
    pub fn start_settling(
        area: &Area,
        accounts: &[Arc<OpenAccount>],
        save_in: Option<&str>,
        options: Arc<dyn Fn() -> bond::Options + Send + Sync>,
        settle: Duration,
    ) -> Self {
        let find = |user_id: &str| accounts.iter().find(|account| account.user_id == user_id).map(Arc::clone);
        let mut tasks = Vec::new();
        for (follower, main) in area.follows() {
            if Some(main.as_str()) != save_in {
                tracing::info!("a follower's copies follow another account than Save Contacts In's: not run");
                continue;
            }
            let (Some(main), Some(follower)) = (find(main), find(follower)) else { continue };
            let options = Arc::clone(&options);
            tasks.push(tokio::spawn(follow(main, follower, options, settle)).abort_handle());
        }
        Self { tasks }
    }

    /// How many followers it runs.
    pub fn running(&self) -> usize {
        self.tasks.len()
    }
}

/// Runs `follower` for as long as it follows `main`: at once (where its record left it), then at each [`bond::Ran::next`],
/// and when in step, `settle` after each ring of the main account's contacts. A ring during a paced gap is kept for after
/// it, never run sooner.
async fn follow(main: Arc<OpenAccount>, follower: Arc<OpenAccount>, options: Arc<dyn Fn() -> bond::Options + Send + Sync>, settle: Duration) {
    let mut watch = match main.watch_contacts().await {
        Ok(watch) => Some(watch),
        Err(error) => {
            tracing::warn!(%error, "the main account's contacts could not be watched: the bond runs at its pace only");
            None
        }
    };
    loop {
        let ran = match bond::run(&main, &follower, &options()).await {
            Ok(ran) => ran,
            Err(error) => {
                // Not a follower any more, or of another account: nothing to do until the windows settle again.
                tracing::info!(%error, "the bond's runner stops");
                return;
            }
        };
        if ran.asked() > 0 || ran.stopped.is_some() {
            tracing::info!(
                written = ran.written,
                brought = ran.brought,
                deleted = ran.deleted,
                regrouped = ran.regrouped,
                asked = ran.asked(),
                skipped = ran.skipped.len(),
                stopped = ran.stopped.as_deref().unwrap_or(""),
                "the contacts bond ran"
            );
        }
        match (ran.next, watch.as_mut()) {
            (Some(gap), _) => tokio::time::sleep(gap).await,
            (None, Some(watch)) => {
                if !watch.next().await {
                    return;
                }
                tokio::time::sleep(settle).await;
            }
            (None, None) => return,
        }
    }
}
