//! The notifications of the core process (docs/design/mac-process-model.md, 6, "Notifications"; docs/design/mac.md,
//! 3.8): each open account's followed (`running::notifications::follow`, the Mac's [`Posting::mac`]: each message
//! alone, the next day of reminders handed to the system ahead), their words made by the core
//! (`notify::notice`), and the platform told to post, withdraw and hand ahead ([`Notices`], the Mac's
//! `UNUserNotificationCenter` through `cera-bridge`). An account that must sign in again is said once. A button's
//! work with no window (Archive, Mark as Read, Snooze, Accept, Maybe, Decline) is done here through the core's own
//! paths ([`Notes::answer`]); a click or a button that shows a window is routed to its app by the process
//! (`Process::answer`).
//!
//! **Nothing here asks Proton** but a button's own work: the notifiers read the store the event loop keeps current,
//! the words read the cards' names and a sender's photo from the store, and handing reminders ahead reads the kept
//! alarms (`tests/core/guard.rs`, `the_core_process_notifies_asking_nothing_of_its_own`). The reminders' one fetch is
//! their own step, as on GNOME (`running::notifications::keep_reminders`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::sync::{mpsc, watch};

use super::{Clock, Served};
use crate::card_names::CardNames;
use crate::core::OpenAccount;
use crate::notify::calendar::{InvitationChange, ReminderChange, invitation_id, reminder_id};
use crate::notify::notice::{self, Notice, Target, Words};
use crate::notify::{self as notify_, Change};
use crate::preferences::Preferences;
use crate::running::SaidOnce;
use crate::running::notifications::{self as running, Ask, Posting, Told};

/// The platform's notifications: it posts, withdraws and hands to the system what it is told, every word the core's.
/// Called on the core's threads, which may wait.
pub trait Notices: Send + Sync {
    /// Posts `notice` now, replacing one posted under its ID.
    fn post(&self, notice: Notice);
    /// Withdraws the notifications `ids`, shown or held for later.
    fn withdraw(&self, ids: Vec<String>);
    /// The reminders of `account` the system holds ahead, each at its time (`Notice::at`): the whole set now, in
    /// place of what was handed before. None takes back every one held for the account.
    fn hand_ahead(&self, account: String, notices: Vec<Notice>);
    /// The IDs of Cera's notifications the system shows or holds now, from an earlier run too.
    fn shown(&self) -> Vec<String>;
    /// Asks the person's leave to post, called once a run when an account is first there: after the first sign-in,
    /// or at a start with one. The platform's own question comes only the first time.
    fn allow(&self) {}
}

/// Each open account's notifications followed, and the buttons' work: started with the background, ended with it.
pub struct Notes {
    notices: Arc<dyn Notices>,
    served: watch::Receiver<Arc<Vec<Served>>>,
    /// Each account followed, by user ID: its loop's asks.
    followed: Mutex<HashMap<String, mpsc::UnboundedSender<Ask>>>,
    /// What this run posted and has not withdrawn: an account's go when it is no longer followed. They stay when the
    /// core ends, answerable, as a click or a button starts the core again (mac-process-model.md, 5); a later run
    /// does not keep them current.
    posted: Mutex<HashSet<String>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Notes {
    fn post(&self, notice: Notice) {
        locked(&self.posted).insert(notice.id.clone());
        self.notices.post(notice);
    }

    fn withdraw(&self, ids: Vec<String>) {
        {
            let mut posted = locked(&self.posted);
            for id in &ids {
                posted.remove(id);
            }
        }
        self.notices.withdraw(ids);
    }

    /// Every notification of `user_id`'s account this run posted, and every reminder handed ahead for it: its account
    /// is no longer followed.
    fn withdraw_account(&self, user_id: &str) {
        let mine = |id: &String| id.split('/').nth(1) == Some(user_id);
        let ids: Vec<String> = locked(&self.posted).iter().filter(|id| mine(id)).cloned().collect();
        if !ids.is_empty() {
            self.withdraw(ids);
        }
        self.notices.hand_ahead(user_id.to_owned(), Vec::new());
    }

    /// Reminders and invitations on or off, for every account followed (Settings, Notifications).
    pub fn want(&self, reminders: bool, invitations: bool) {
        for asks in locked(&self.followed).values() {
            let _ = asks.send(Ask::Want { reminders, invitations });
        }
    }

    /// An account's New Mail choice changed in Settings: read from its store (no request) and told to its loop.
    pub fn choose(self: &Arc<Self>, user_id: &str) {
        let (notes, user_id) = (Arc::clone(self), user_id.to_owned());
        tokio::spawn(async move {
            let Some(open) = notes.open(&user_id) else { return };
            match open.notification_choices().await {
                Ok(choices) => {
                    if let Some(asks) = locked(&notes.followed).get(&user_id) {
                        let _ = asks.send(Ask::Choices(choices));
                    }
                }
                Err(error) => tracing::warn!(%error, "the notification settings could not be read"),
            }
        });
    }

    fn open(&self, user_id: &str) -> Option<Arc<OpenAccount>> {
        self.served.borrow().iter().find(|served| served.account.user_id == user_id).and_then(|served| served.open.clone())
    }

    /// A button's work with no window (Archive, Mark as Read, Snooze, Accept, Maybe, Decline): done through the core's
    /// own paths, and said in a notification of its own where it did not get done. Gives the work, to wait for.
    pub fn answer(self: &Arc<Self>, target: Target) -> tokio::task::JoinHandle<()> {
        let notes = Arc::clone(self);
        tokio::spawn(async move {
            let Some(user_id) = target.account().map(str::to_owned) else { return };
            if let Target::Snooze { calendar, alarm, .. } = &target {
                if let Some(asks) = locked(&notes.followed).get(&user_id) {
                    let _ = asks.send(Ask::Snooze { calendar_id: calendar.clone(), alarm_id: alarm.clone() });
                }
                return;
            }
            let Some(open) = notes.open(&user_id) else {
                tracing::info!("a notification's button for an account not open: nothing done");
                return;
            };
            let done = open.notification_work(&target).await;
            match done {
                Ok(()) => tracing::info!(what = target.what(), "a notification's button done"),
                Err(problem) => {
                    tracing::info!(what = target.what(), %problem, "a notification's button not done");
                    if let Some(notice) = notice::not_done(&target, &problem) {
                        notes.post(notice);
                    }
                }
            }
        })
    }
}

/// Follows the notifications of the accounts `served` gives, as they come and go, telling `notices`; `data` is the
/// core's folder (the settings), `clock` the person's. Ends when the accounts' line closes.
pub fn start(
    notices: Arc<dyn Notices>,
    mut served: watch::Receiver<Arc<Vec<Served>>>,
    data: PathBuf,
    clock: Clock,
    mut front: watch::Receiver<Option<(String, u64)>>,
) -> (Arc<Notes>, tokio::task::JoinHandle<()>) {
    let notes = Arc::new(Notes {
        notices: Arc::clone(&notices),
        served: served.clone(),
        followed: Mutex::default(),
        posted: Mutex::default(),
    });
    let task = {
        let notes = Arc::clone(&notes);
        tokio::spawn(async move {
            let shown: BTreeSet<String> = {
                let notices = Arc::clone(&notices);
                tokio::task::spawn_blocking(move || notices.shown()).await.unwrap_or_default().into_iter().collect()
            };
            let (told, mut heard) = mpsc::unbounded_channel::<(String, Told)>();
            let signed_out = SaidOnce::default();
            let mut asked_leave = false;
            let mut front_gone = false;
            loop {
                let now = served.borrow_and_update().clone();
                if !asked_leave && !now.is_empty() {
                    asked_leave = true;
                    let notices = Arc::clone(&notices);
                    tokio::task::spawn_blocking(move || notices.allow());
                }
                follow_accounts(&notes, &now, &shown, &data, &told);
                sign_in_notices(&notes, &now, &signed_out);
                focus(&notes, &front.borrow_and_update());
                tokio::select! {
                    changed = served.changed() => if changed.is_err() { return },
                    // A front no longer said (its service gone) leaves the notices as they are.
                    changed = front.changed(), if !front_gone => front_gone = changed.is_err(),
                    Some((user_id, news)) = heard.recv() => {
                        let now = served.borrow().clone();
                        show(&notes, &now, &user_id, news, &clock).await;
                    }
                }
            }
        })
    };
    (notes, task)
}

/// The conversation in front of the person (its account's user ID and the thread), told to every account's loop: the
/// account whose it is keeps its new mail quiet, the others none.
fn focus(notes: &Notes, front: &Option<(String, u64)>) {
    for (user_id, asks) in locked(&notes.followed).iter() {
        let thread = front.as_ref().filter(|(whose, _)| whose == user_id).map(|(_, thread)| *thread);
        let _ = asks.send(Ask::Focus(thread));
    }
}

/// An account's loop for each open account not followed yet; an account no longer open stops, and what it showed goes.
fn follow_accounts(notes: &Notes, served: &[Served], shown: &BTreeSet<String>, data: &std::path::Path, told: &mpsc::UnboundedSender<(String, Told)>) {
    let open: Vec<(&str, &Arc<OpenAccount>)> =
        served.iter().filter_map(|served| Some((served.account.user_id.as_str(), served.open.as_ref()?))).collect();
    let mut followed = locked(&notes.followed);
    let gone: Vec<String> = followed.keys().filter(|user_id| !open.iter().any(|(id, _)| id == user_id)).cloned().collect();
    for user_id in gone {
        // Dropping its asks ends its loop.
        followed.remove(&user_id);
        notes.withdraw_account(&user_id);
    }
    let wanted = Preferences::load(&data.join(crate::preferences::FILE));
    for (user_id, open) in open {
        if followed.contains_key(user_id) {
            continue;
        }
        let (asks, asked) = mpsc::unbounded_channel();
        let mine: BTreeSet<String> = shown.iter().filter(|id| id.split('/').nth(1) == Some(user_id)).cloned().collect();
        tokio::spawn(running::follow(
            Arc::clone(open),
            user_id.to_owned(),
            (wanted.notify_reminders, wanted.notify_invitations),
            Posting::mac(mine),
            asked,
            told.clone(),
        ));
        followed.insert(user_id.to_owned(), asks);
    }
}

/// "Jane Doe must sign in again", once per account while Proton keeps it signed out; taken back once it is open.
fn sign_in_notices(notes: &Notes, served: &[Served], said: &SaidOnce) {
    let closed: Vec<&Served> = served.iter().filter(|served| served.open.is_none()).collect();
    let (new, open_again) = said.follow(closed.iter().map(|served| served.account.user_id.as_str()));
    if !open_again.is_empty() {
        notes.withdraw(open_again.iter().map(|user_id| notice::sign_in_id(user_id)).collect());
    }
    for served in closed.into_iter().filter(|served| new.contains(&served.account.user_id)) {
        let name = crate::sign_in_page::shown_name(&served.account);
        notes.post(notice::sign_in(&served.account.user_id, &name, ""));
    }
}

/// Posts, withdraws and hands ahead what an account's loop said, in the core's words.
async fn show(notes: &Notes, served: &[Served], user_id: &str, news: Told, clock: &Clock) {
    let open: Vec<Arc<OpenAccount>> = served.iter().filter_map(|served| served.open.clone()).collect();
    let account = (open.len() >= 2)
        .then(|| served.iter().find(|served| served.account.user_id == user_id).map(|served| served.label.clone()))
        .flatten();
    let Some(mine) = served.iter().find(|served| served.account.user_id == user_id).and_then(|served| served.open.clone())
    else {
        return;
    };
    // Read from the stores, asking nothing; only for what names a person.
    let names = match &news {
        Told::Mail(changes) if changes.iter().any(|change| matches!(change, Change::Post { .. })) => CardNames::read(&open).await,
        Told::Calendar(changes) if changes.invitations.iter().any(|change| matches!(change, InvitationChange::Post(_))) => {
            CardNames::read(&open).await
        }
        _ => CardNames::default(),
    };
    let clock_words = |time: &jiff::Zoned| clock(time);
    let words = Words { account: account.as_deref(), names: &names, clock: &clock_words, zone: TimeZone::system() };
    match news {
        Told::Mail(changes) => {
            for change in changes {
                match change {
                    Change::Post { id, remote, thread, from, from_name, subject, invite } => {
                        let mut notice = notice::message(user_id, (id, &remote, thread), (&from, &from_name), &subject, invite.as_deref(), &words);
                        if let Some(sender) = &mut notice.sender {
                            sender.picture = mine.notification_photo(id, &open).await;
                        }
                        notes.post(notice);
                    }
                    Change::Summary { ids, news } => {
                        if news {
                            notes.withdraw(vec![notify_::summary_id(user_id)]);
                        }
                        notes.post(notice::summary(user_id, ids.len(), &words));
                    }
                    Change::Withdraw { remote, .. } => notes.withdraw(vec![notify_::mail_id(user_id, &remote)]),
                    Change::WithdrawSummary => notes.withdraw(vec![notify_::summary_id(user_id)]),
                }
            }
        }
        Told::Calendar(changes) => {
            let now = Timestamp::now();
            for change in changes.reminders {
                match change {
                    ReminderChange::Post(reminder) => notes.post(notice::reminder(user_id, &reminder, now, &words)),
                    ReminderChange::Withdraw { calendar_id, alarm_id } => {
                        notes.withdraw(vec![reminder_id(user_id, &calendar_id, &alarm_id)]);
                    }
                }
            }
            for change in changes.invitations {
                match change {
                    InvitationChange::Post(waiting) => notes.post(notice::invitation(user_id, &waiting, &words)),
                    InvitationChange::Withdraw { calendar_id, event_id } => {
                        notes.withdraw(vec![invitation_id(user_id, &calendar_id, &event_id)]);
                    }
                }
            }
        }
        Told::Ahead(ahead) => {
            let handed = ahead
                .into_iter()
                .map(|(reminder, at)| Notice { at: Some(at), ..notice::reminder(user_id, &reminder, at, &words) })
                .collect();
            notes.notices.hand_ahead(user_id.to_owned(), handed);
        }
    }
}
