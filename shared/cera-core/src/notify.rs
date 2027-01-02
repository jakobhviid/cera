//! What deserves a notification (ARCHITECTURE.md, "Notifications and running in the background"). The core decides,
//! for every account; the platform posts what it is told to, withdraws what it is told to, and answers the buttons.
//!
//! A message is worth one when it arrived after Cera began watching, in the inbox or a place the person chose, is
//! still unread, was not sent by the person, is not in a thread the person muted, and is not in the thread open and
//! focused in front of them. A notification goes again once the message is read elsewhere, moved out of every
//! watched place, or gone. Many at once from one account (a laptop waking, a mailing list's digest) make one summary
//! rather than a stack. Reminders and invitations are decided in [`calendar`], and what each account notifies of is
//! [`Choices`].
//!
//! **Nothing here asks Proton.** Every decision is read from the account's store, which the event loop keeps
//! current; a change to the store is looked at again, never fetched (`tests/core/guard.rs`,
//! `deciding_notifications_asks_nothing`). Each notification has an ID stable across runs, made of its account and
//! Proton's ID for what it is about ([`mail_id`], [`summary_id`], [`calendar::reminder_id`],
//! [`calendar::invitation_id`]), so it is withdrawn by the same name it was posted under.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mail_common::MailUserContext;
use mail_core_common::datatypes::LocalLabelId;
use mail_common::models::Message;
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use mail_stash::stash::{StashError, Tether, WatcherHandle};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

pub mod calendar;
mod choices;
pub mod notice;
pub mod once;

pub use choices::{Choices, NewMail, choosable};

/// The ID of the notification for the message Proton knows as `remote`, in the account whose key is `account`.
pub fn mail_id(account: &str, remote: &str) -> String {
    format!("mail/{account}/{remote}")
}

/// The ID of an account's summary of new mail ("5 New Messages").
pub fn summary_id(account: &str) -> String {
    format!("mail/{account}/summary")
}

/// More than this many new messages from one account at once make one summary (DESIGN.md: "more than three at once
/// become \"5 New Messages\"").
pub const SUMMARY_FROM: usize = 3;

/// The summary's title for `count` new messages: "1 New Message", "5 New Messages".
pub fn summary_title(count: usize) -> String {
    if count == 1 { "1 New Message".to_owned() } else { format!("{count} New Messages") }
}

/// A message in a watched place, as the account's store has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// The SDK's local ID.
    pub id: u64,
    /// Proton's ID, which the notification's ID is made of; empty for a message not yet at Proton.
    pub remote: String,
    pub thread: u64,
    /// Seconds since the Unix epoch.
    pub time: u64,
    pub unread: bool,
    /// The person sent it (Proton's sent flag): a message to oneself, or a reply landing in the inbox.
    pub sent: bool,
    /// The places it is in.
    pub places: Vec<u64>,
    /// The sender's address.
    pub from: String,
    /// The sender's name as the message gives it; empty when it gives none.
    pub from_name: String,
    pub subject: String,
}

/// What one account's notifications follow.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    /// The inbox and the places the person chose.
    pub places: BTreeSet<u64>,
    pub muted_threads: BTreeSet<u64>,
    /// The thread open and focused in front of the person, if any.
    pub focused_thread: Option<u64>,
    /// Messages from before this (seconds since the Unix epoch) are old news: when Cera began watching, or the
    /// newest it notified of in an earlier run.
    pub since: u64,
}

/// Why a message gets no notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    Old,
    Read,
    Sent,
    NotWatched,
    Muted,
    Focused,
}

/// Whether `arrival` is worth a notification under `watch`.
pub fn worth(arrival: &Arrival, watch: &Watch) -> Result<(), Quiet> {
    if arrival.time < watch.since {
        Err(Quiet::Old)
    } else if !arrival.unread {
        Err(Quiet::Read)
    } else if arrival.sent {
        Err(Quiet::Sent)
    } else if !arrival.places.iter().any(|place| watch.places.contains(place)) {
        Err(Quiet::NotWatched)
    } else if watch.muted_threads.contains(&arrival.thread) {
        Err(Quiet::Muted)
    } else if watch.focused_thread == Some(arrival.thread) {
        Err(Quiet::Focused)
    } else {
        Ok(())
    }
}

/// What the platform does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Posts a notification for one message: `id` the SDK's local ID, for its buttons; `remote` Proton's, for its
    /// notification's ID ([`mail_id`]). `invite` names the event of an invitation's mail, from the calendar's store
    /// (`invite_names`), so the notice says it and not Proton's generic subject.
    Post { id: u64, remote: String, thread: u64, from: String, from_name: String, subject: String, invite: Option<Box<crate::invite_names::InviteName>> },
    /// Posts one notification for `ids`, newest first, replacing any summary of the account still shown. `news`: new
    /// mail joined it, so it is shown again as a new notification (a popup), where a summary that only shrank (its mail
    /// read elsewhere) changes in place, quietly: a notification server shows no popup for one replaced in place
    /// (KDE Plasma's).
    Summary { ids: Vec<u64>, news: bool },
    /// Withdraws the notification for a message (or the summary, once none of its messages is worth one).
    Withdraw { id: u64, remote: String },
    WithdrawSummary,
}

/// One account's notifications: what is shown, so each look at the store says only what changed.
#[derive(Clone, Debug, Default)]
pub struct Notifications {
    /// Shown alone, by message, with Proton's ID it was posted under.
    shown: BTreeMap<u64, String>,
    /// Shown in the summary.
    summarized: BTreeSet<u64>,
    /// Every message already decided on, so a message is posted at most once, even after it is withdrawn.
    decided: BTreeSet<u64>,
    /// Each message its own notification however many come, for a platform that groups them by conversation itself
    /// (the Mac's), so none makes a summary.
    each_alone: bool,
}

impl Notifications {
    /// Each message its own notification however many come at once, never a summary: for a platform that groups
    /// them by conversation itself (the Mac's, DESIGN.md, "Notifications").
    #[must_use]
    pub fn each_alone() -> Self {
        Self { each_alone: true, ..Self::default() }
    }

    /// The changes for the account's watched places as the store has them now (`arrivals`, any order). A message
    /// missing from `arrivals` is gone or moved out of every watched place.
    pub fn update(&mut self, arrivals: &[Arrival], watch: &Watch) -> Vec<Change> {
        let now: BTreeMap<u64, &Arrival> = arrivals.iter().map(|arrival| (arrival.id, arrival)).collect();
        let still = |id: &u64| now.get(id).is_some_and(|arrival| worth(arrival, watch).is_ok());
        let mut changes = Vec::new();

        let gone: Vec<u64> = self.shown.keys().copied().filter(|id| !still(id)).collect();
        for id in gone {
            let remote = self.shown.remove(&id).unwrap_or_default();
            changes.push(Change::Withdraw { id, remote });
        }
        let summary_before = self.summarized.len();
        self.summarized.retain(still);
        let summary_shrank = self.summarized.len() < summary_before;
        if summary_shrank && self.summarized.is_empty() {
            changes.push(Change::WithdrawSummary);
        }

        let mut new: Vec<&Arrival> = arrivals
            .iter()
            .filter(|arrival| !self.decided.contains(&arrival.id) && worth(arrival, watch).is_ok())
            .collect();
        // Everything seen now is decided, worth one or not: a message read and then marked unread again is not news.
        self.decided.extend(arrivals.iter().filter(|arrival| arrival.time >= watch.since).map(|arrival| arrival.id));
        new.sort_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
        // Only new mail makes or grows a summary: a look with nothing new (each store change brings one) says nothing.
        let into_summary = !self.each_alone
            && !new.is_empty()
            && (new.len() + self.shown.len() + self.summarized.len() > SUMMARY_FROM || !self.summarized.is_empty());
        if into_summary {
            // Into the summary, with whatever was shown alone, which the summary replaces.
            for (id, remote) in std::mem::take(&mut self.shown) {
                changes.push(Change::Withdraw { id, remote });
                self.summarized.insert(id);
            }
            self.summarized.extend(new.iter().map(|arrival| arrival.id));
        }
        if into_summary || (summary_shrank && !self.summarized.is_empty()) {
            let mut ids: Vec<u64> = self.summarized.iter().copied().collect();
            ids.sort_by_key(|id| std::cmp::Reverse(now.get(id).map_or(0, |arrival| arrival.time)));
            changes.push(Change::Summary { ids, news: into_summary });
        }
        if !into_summary {
            for arrival in new {
                self.shown.insert(arrival.id, arrival.remote.clone());
                changes.push(Change::Post {
                    id: arrival.id,
                    remote: arrival.remote.clone(),
                    thread: arrival.thread,
                    from: arrival.from.clone(),
                    from_name: arrival.from_name.clone(),
                    subject: arrival.subject.clone(),
                    invite: None,
                });
            }
        }
        changes
    }

    /// The newest time decided on (notified of, or seen and passed over), from which the next run takes up.
    pub fn newest(&self, arrivals: &[Arrival]) -> Option<u64> {
        arrivals.iter().filter(|arrival| self.decided.contains(&arrival.id)).map(|arrival| arrival.time).max()
    }
}

impl OpenAccount {
    /// The messages in `watch`'s places from its `since` on, as the store has them: no request to Proton. Called
    /// again on each change to the store, its result goes to [`Notifications::update`].
    pub async fn arrivals(&self, watch: &Watch) -> Result<Vec<Arrival>, MailError> {
        arrivals(self.context(), watch).await
    }

    /// The message `id` as a list's row, from the store alone, for a notification to open it in the Mail window; none
    /// once it is gone.
    pub async fn message_row(&self, id: u64) -> Result<Option<crate::mail::MessageRow>, MailError> {
        let tether = self.context().user_stash().connection();
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(mail_common::datatypes::LocalMessageId::from(id))];
        let found = Message::find("WHERE messages.local_id = ? AND messages.deleted = 0", params, &tether).await.map_err(sdk)?;
        Ok(found.into_iter().next().map(crate::mail::row))
    }

    /// What the account's notifications followed when Cera last ran, for `places`: mail from after the newest it
    /// notified of then (or from now, the first time, so a first run does not bring up every unread message), and
    /// the threads the person muted.
    pub async fn kept_watch(&self, places: BTreeSet<u64>) -> Result<Watch, MailError> {
        let mut tether = self.context().user_stash().connection();
        let since = kept_since(&mut tether).await?;
        let since = match since {
            Some(since) => since,
            None => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
                keep_since(&mut tether, now).await?;
                now
            }
        };
        Ok(Watch { places, muted_threads: muted_threads(&mut tether).await?, focused_thread: None, since })
    }

    /// The places whose new mail notifies under `choices`: the Inbox, and the chosen ones where asked. Reads the store.
    pub async fn watched_places(&self, choices: &Choices) -> Result<BTreeSet<u64>, MailError> {
        let places = self.places().await?;
        let inbox = places.system.iter().find(|place| place.kind == crate::places::Kind::Inbox).map(|place| place.id);
        Ok(inbox.map_or_else(BTreeSet::new, |inbox| choices.places(inbox)))
    }

    /// The account's new-mail notifications under `choices`, taking up where the last run left off
    /// ([`OpenAccount::kept_watch`], [`OpenAccount::notifier`]).
    pub async fn mail_notifier(&self, choices: &Choices) -> Result<Notifier, MailError> {
        let places = self.watched_places(choices).await?;
        let watch = self.kept_watch(places).await?;
        self.notifier(watch).await
    }

    /// The account's notifications kept up to date: each change to the store (mail coming in through Proton's
    /// events, read or moved here or elsewhere) is looked at again, with no request to Proton of its own. Where
    /// it has got to is kept for the next run ([`OpenAccount::kept_watch`]).
    pub async fn notifier(&self, watch: Watch) -> Result<Notifier, MailError> {
        let store = Message::watch(self.context().user_stash()).await.map_err(sdk)?;
        let kept_since = watch.since;
        Ok(Notifier {
            context: Arc::clone(self.context()),
            watch,
            shown: Notifications::default(),
            store,
            look: true,
            kept_since,
            earlier: BTreeSet::new(),
        })
    }
}

// What the notifications keep between runs lives in the account's own store, so it is encrypted with the mail,
// goes when the account is removed, and goes with the local IDs it names when the SDK starts the store over.

/// Makes Cera's tables in the account's store, if they are not there yet.
async fn kept_tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("CREATE TABLE IF NOT EXISTS cera_notify_since (id INTEGER PRIMARY KEY CHECK (id = 0), since INTEGER NOT NULL)", vec![])
                .await?;
            tx.execute("CREATE TABLE IF NOT EXISTS cera_muted_threads (local_conversation_id INTEGER PRIMARY KEY)", vec![])
                .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn kept_since(tether: &mut Tether) -> Result<Option<u64>, MailError> {
    kept_tables(tether).await?;
    tether.query_value_opt::<u64>("SELECT since AS value FROM cera_notify_since WHERE id = 0", vec![]).await.map_err(sdk)
}

/// Keeps `since`, never going back from what is kept.
async fn keep_since(tether: &mut Tether, since: u64) -> Result<(), MailError> {
    kept_tables(tether).await?;
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("INSERT INTO cera_notify_since (id, since) VALUES (0, ?) \
                 ON CONFLICT (id) DO UPDATE SET since = MAX(since, excluded.since)", vec![Box::new(since)]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Where another kind of notification takes up (`kind`, such as invitations), as kept.
pub(crate) async fn kept_since_of(tether: &mut Tether, kind: &str) -> Result<Option<i64>, MailError> {
    since_of_table(tether).await?;
    tether
        .query_value_opt::<i64>("SELECT since AS value FROM cera_notify_since_of WHERE kind = ?", vec![Box::new(kind.to_owned())])
        .await
        .map_err(sdk)
}

/// Keeps where `kind` takes up, never going back from what is kept.
pub(crate) async fn keep_since_of(tether: &mut Tether, kind: &str, since: i64) -> Result<(), MailError> {
    since_of_table(tether).await?;
    let kind = kind.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "INSERT INTO cera_notify_since_of (kind, since) VALUES (?, ?) \
                 ON CONFLICT (kind) DO UPDATE SET since = MAX(since, excluded.since)",
                vec![Box::new(kind), Box::new(since)],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn since_of_table(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("CREATE TABLE IF NOT EXISTS cera_notify_since_of (kind TEXT PRIMARY KEY, since INTEGER NOT NULL)", vec![]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn muted_threads(tether: &mut Tether) -> Result<BTreeSet<u64>, MailError> {
    kept_tables(tether).await?;
    let muted: Vec<u64> = tether
        .query_values("SELECT local_conversation_id AS value FROM cera_muted_threads", vec![])
        .await
        .map_err(sdk)?;
    Ok(muted.into_iter().collect())
}

async fn keep_muted(tether: &mut Tether, thread: u64, muted: bool) -> Result<(), MailError> {
    kept_tables(tether).await?;
    let query = if muted {
        "INSERT OR IGNORE INTO cera_muted_threads (local_conversation_id) VALUES (?)"
    } else {
        "DELETE FROM cera_muted_threads WHERE local_conversation_id = ?"
    };
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(query, vec![Box::new(thread)]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// One account's notifications, following its store: [`Notifier::next`] says what to post and withdraw.
pub struct Notifier {
    context: Arc<MailUserContext>,
    watch: Watch,
    shown: Notifications,
    /// Rings on each change to the messages and their places; dropped with the notifier.
    store: WatcherHandle,
    /// The store or the watch changed since the last look.
    look: bool,
    /// Where the next run takes up, as kept.
    kept_since: u64,
    /// The messages, by Proton's ID, whose notifications an earlier run posted and the system still shows
    /// ([`Notifier::earlier`]): each withdrawn once the store has it read, out of every place followed, or gone.
    earlier: BTreeSet<String>,
}

impl Notifier {
    /// Waits for the store to change (at once the first time, or after the watch changed), then gives what changes
    /// for the platform, often nothing. Changes that come in a burst (a laptop waking to many events) make one look.
    pub async fn next(&mut self) -> Result<Vec<Change>, MailError> {
        self.wait().await;
        self.look().await
    }

    /// Waits for the store to change, at once when the watch changed or nothing was looked at yet. Safe to drop
    /// unfinished (a `select!` beside a platform's commands): nothing is lost, the next wait or look takes it up.
    pub async fn wait(&mut self) {
        if !self.look {
            // The watcher lives as long as the store; it does not hang up while the notifier holds it.
            let _ = self.store.receiver.recv_async().await;
            self.look = true;
        }
    }

    /// Looks at the store now: the changes for the platform, often none.
    pub async fn look(&mut self) -> Result<Vec<Change>, MailError> {
        while self.store.receiver.try_recv().is_ok() {}
        let now = arrivals(&self.context, &self.watch).await?;
        self.look = false;
        let mut changes = self.shown.update(&now, &self.watch);
        if !self.earlier.is_empty() {
            let gone = earlier_gone(&self.context, &self.earlier, &self.watch).await?;
            for remote in gone {
                self.earlier.remove(&remote);
                changes.push(Change::Withdraw { id: 0, remote });
            }
        }
        tracing::debug!(arrivals = now.len(), unread = now.iter().filter(|arrival| arrival.unread).count(), changes = changes.len(), "new mail looked at");
        // The next run takes up after the newest decided on, not at it, so that one is not posted again.
        if let Some(newest) = self.shown.newest(&now)
            && newest + 1 > self.kept_since
        {
            keep_since(&mut self.context.user_stash().connection(), newest + 1).await?;
            self.kept_since = newest + 1;
        }
        Ok(changes)
    }

    /// Mutes a thread, or hears from it again: kept for the next run too.
    pub async fn mute(&mut self, thread: u64, muted: bool) -> Result<(), MailError> {
        keep_muted(&mut self.context.user_stash().connection(), thread, muted).await?;
        let changed = if muted { self.watch.muted_threads.insert(thread) } else { self.watch.muted_threads.remove(&thread) };
        self.look |= changed;
        Ok(())
    }

    /// The notifications of mail an earlier run posted that the system still shows, by Proton's message ID (the Mac's,
    /// which keeps them across runs): this run withdraws each as it would its own, once the message is read (here or
    /// elsewhere), out of every place followed, or gone. Without it a later run never took them back (9C).
    #[must_use]
    pub fn earlier(mut self, remotes: BTreeSet<String>) -> Self {
        self.look |= !remotes.is_empty();
        self.earlier = remotes;
        self
    }

    /// Each message its own notification, never a summary ([`Notifications::each_alone`]), from the first look.
    #[must_use]
    pub fn each_alone(mut self) -> Self {
        self.shown = Notifications::each_alone();
        self
    }

    /// The thread open and focused in front of the person changed: its notifications go at the next look.
    pub fn focus(&mut self, thread: Option<u64>) {
        if self.watch.focused_thread != thread {
            self.watch.focused_thread = thread;
            self.look = true;
        }
    }

    /// The places followed or the threads muted changed.
    pub fn set_watch(&mut self, watch: Watch) {
        if self.watch != watch {
            self.watch = watch;
            self.look = true;
        }
    }

    /// The places followed changed (Preferences): mail in a place no longer followed is withdrawn at the next look.
    pub fn set_places(&mut self, places: BTreeSet<u64>) {
        if self.watch.places != places {
            self.watch.places = places;
            self.look = true;
        }
    }

    pub fn watch(&self) -> &Watch {
        &self.watch
    }
}

/// See [`OpenAccount::arrivals`].
async fn arrivals(context: &MailUserContext, watch: &Watch) -> Result<Vec<Arrival>, MailError> {
    let tether = context.user_stash().connection();
    let mut found: BTreeMap<u64, Arrival> = BTreeMap::new();
    for &place in &watch.places {
        // As the SDK's `Message::in_label`, from `since` on.
        let query = "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                     WHERE message_labels.local_label_id = ? AND messages.deleted = 0 AND messages.time >= ?";
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalLabelId::from(place)), Box::new(watch.since)];
        for message in Message::find(query, params, &tether).await.map_err(sdk)? {
            let Some(id) = message.local_id else { continue };
            let arrival = found.entry(id.as_u64()).or_insert_with(|| Arrival {
                id: id.as_u64(),
                remote: message.remote_id.as_ref().map(ToString::to_string).unwrap_or_default(),
                thread: message.local_conversation_id.map(|thread| thread.as_u64()).unwrap_or_default(),
                time: message.time.as_u64(),
                unread: message.unread,
                sent: message.flags.is_sent(),
                places: Vec::new(),
                from: message.sender.address.as_clear_text_str().to_owned(),
                from_name: message.sender.name.as_clear_text_str().trim().to_owned(),
                subject: message.subject.clone(),
            });
            arrival.places.push(place);
        }
    }
    Ok(found.into_values().collect())
}

/// Of `remotes` (Proton's message IDs), those no longer worth the notification an earlier run posted: gone from the
/// store, read, or in no place `watch` follows. Reads the store only.
async fn earlier_gone(context: &MailUserContext, remotes: &BTreeSet<String>, watch: &Watch) -> Result<Vec<String>, MailError> {
    let tether = context.user_stash().connection();
    let mut gone = Vec::new();
    for remote in remotes {
        let mut still = false;
        for &place in &watch.places {
            let query = "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                         WHERE message_labels.local_label_id = ? AND messages.deleted = 0 AND messages.remote_id = ?";
            let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalLabelId::from(place)), Box::new(remote.clone())];
            if Message::find(query, params, &tether).await.map_err(sdk)?.iter().any(|message| message.unread) {
                still = true;
                break;
            }
        }
        if !still {
            gone.push(remote.clone());
        }
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INBOX: u64 = 1;
    const ARCHIVE: u64 = 6;

    fn arrival(id: u64, time: u64) -> Arrival {
        Arrival {
            id,
            remote: format!("r{id}"),
            thread: id,
            time,
            unread: true,
            sent: false,
            places: vec![INBOX],
            from: format!("sender{id}@example.com"),
            from_name: String::new(),
            subject: format!("Message {id}"),
        }
    }

    fn watch() -> Watch {
        Watch { places: BTreeSet::from([INBOX]), since: 100, ..Watch::default() }
    }

    fn posted(changes: &[Change]) -> Vec<u64> {
        changes.iter().filter_map(|change| if let Change::Post { id, .. } = change { Some(*id) } else { None }).collect()
    }

    #[test]
    fn new_unread_mail_in_the_inbox_is_worth_one() {
        assert_eq!(worth(&arrival(1, 100), &watch()), Ok(()));
    }

    #[test]
    fn each_reason_to_stay_quiet() {
        let watch = Watch { muted_threads: BTreeSet::from([7]), focused_thread: Some(8), ..watch() };
        assert_eq!(worth(&arrival(1, 99), &watch), Err(Quiet::Old));
        assert_eq!(worth(&Arrival { unread: false, ..arrival(1, 100) }, &watch), Err(Quiet::Read));
        assert_eq!(worth(&Arrival { sent: true, ..arrival(1, 100) }, &watch), Err(Quiet::Sent), "the person's own");
        assert_eq!(worth(&Arrival { places: vec![ARCHIVE], ..arrival(1, 100) }, &watch), Err(Quiet::NotWatched));
        assert_eq!(worth(&Arrival { thread: 7, ..arrival(1, 100) }, &watch), Err(Quiet::Muted));
        assert_eq!(worth(&Arrival { thread: 8, ..arrival(1, 100) }, &watch), Err(Quiet::Focused));
    }

    #[test]
    fn a_chosen_folder_counts_as_the_inbox_does() {
        let watch = Watch { places: BTreeSet::from([INBOX, 42]), ..watch() };
        assert_eq!(worth(&Arrival { places: vec![42], ..arrival(1, 100) }, &watch), Ok(()));
    }

    #[test]
    fn a_message_is_posted_once_and_withdrawn_when_read_elsewhere() {
        let mut notifications = Notifications::default();
        let first = notifications.update(&[arrival(1, 100)], &watch());
        assert_eq!(posted(&first), [1]);
        assert_eq!(notifications.update(&[arrival(1, 100)], &watch()), []);

        let read = Arrival { unread: false, ..arrival(1, 100) };
        assert_eq!(notifications.update(&[read], &watch()), [Change::Withdraw { id: 1, remote: "r1".into() }]);
        // Marked unread again: not news.
        assert_eq!(notifications.update(&[arrival(1, 100)], &watch()), []);
    }

    #[test]
    fn moved_away_or_gone_withdraws_it() {
        let mut notifications = Notifications::default();
        notifications.update(&[arrival(1, 100), arrival(2, 101)], &watch());
        let changes = notifications.update(&[arrival(2, 101)], &watch());
        assert_eq!(changes, [Change::Withdraw { id: 1, remote: "r1".into() }]);
    }

    #[test]
    fn old_mail_when_watching_begins_is_quiet() {
        let mut notifications = Notifications::default();
        let changes = notifications.update(&[arrival(1, 50), arrival(2, 99)], &watch());
        assert_eq!(changes, []);
    }

    #[test]
    fn three_at_once_are_individual() {
        let mut notifications = Notifications::default();
        let arrivals: Vec<Arrival> = (1..=SUMMARY_FROM as u64).map(|id| arrival(id, 100 + id)).collect();
        let changes = notifications.update(&arrivals, &watch());
        assert_eq!(posted(&changes), [3, 2, 1]);
        assert_eq!(changes.len(), SUMMARY_FROM, "no summary at the boundary");
    }

    #[test]
    fn sent_and_read_mail_do_not_post() {
        let arrivals = [
            Arrival { sent: true, ..arrival(1, 100) },
            Arrival { unread: false, ..arrival(2, 101) },
        ];
        let mut notifications = Notifications::default();
        assert_eq!(notifications.update(&arrivals, &watch()), []);
        assert_eq!(notifications.update(&arrivals, &watch()), [], "seen and passed over stays quiet");
    }

    #[test]
    fn many_at_once_make_one_summary() {
        let mut notifications = Notifications::default();
        let arrivals: Vec<Arrival> = (1..=SUMMARY_FROM as u64 + 1).map(|id| arrival(id, 100 + id)).collect();
        let changes = notifications.update(&arrivals, &watch());
        let newest_first: Vec<u64> = (1..=SUMMARY_FROM as u64 + 1).rev().collect();
        assert_eq!(changes, [Change::Summary { ids: newest_first, news: true }]);
    }

    #[test]
    fn each_alone_many_at_once_are_each_their_own() {
        let mut notifications = Notifications::each_alone();
        let arrivals: Vec<Arrival> = (1..=SUMMARY_FROM as u64 + 3).map(|id| arrival(id, 100 + id)).collect();
        let changes = notifications.update(&arrivals, &watch());
        assert_eq!(posted(&changes), (1..=SUMMARY_FROM as u64 + 3).rev().collect::<Vec<_>>(), "newest first, no summary");
        let read: Vec<Arrival> = arrivals.iter().map(|arrival| Arrival { unread: arrival.id != 1, ..arrival.clone() }).collect();
        assert_eq!(notifications.update(&read, &watch()), [Change::Withdraw { id: 1, remote: "r1".into() }]);
    }

    #[test]
    fn mail_after_a_summary_joins_it_and_shown_ones_fold_in() {
        let mut notifications = Notifications::default();
        let mut arrivals = vec![arrival(1, 101)];
        assert_eq!(posted(&notifications.update(&arrivals, &watch())), [1]);
        arrivals.extend((2..=SUMMARY_FROM as u64 + 1).map(|id| arrival(id, 100 + id)));
        let changes = notifications.update(&arrivals, &watch());
        assert_eq!(changes[0], Change::Withdraw { id: 1, remote: "r1".into() });
        let Change::Summary { ids, news: true } = &changes[1] else { panic!("{changes:?}") };
        assert_eq!(ids.len(), SUMMARY_FROM + 1);

        arrivals.push(arrival(99, 300));
        let changes = notifications.update(&arrivals, &watch());
        let Change::Summary { ids, news: true } = &changes[0] else { panic!("{changes:?}") };
        assert_eq!(ids[0], 99);
    }

    #[test]
    fn a_look_with_nothing_new_says_nothing_of_a_summary() {
        // Each store change brings a look; a summary of four was sent again at each (three times a mail on KDE Plasma).
        let mut notifications = Notifications::default();
        let mut arrivals: Vec<Arrival> = (1..=SUMMARY_FROM as u64 + 1).map(|id| arrival(id, 100 + id)).collect();
        assert_eq!(notifications.update(&arrivals, &watch()).len(), 1);
        assert_eq!(notifications.update(&arrivals, &watch()), [], "the same mail again");
        arrivals.push(arrival(99, 300));
        assert_eq!(notifications.update(&arrivals, &watch()).len(), 1, "one more message, one change");
        assert_eq!(notifications.update(&arrivals, &watch()), [], "and nothing after it");
    }

    #[test]
    fn the_summary_says_one_message_in_the_singular() {
        assert_eq!(summary_title(1), "1 New Message");
        assert_eq!(summary_title(2), "2 New Messages");
        assert_eq!(summary_title(5), "5 New Messages");
    }

    #[test]
    fn a_summary_goes_once_all_its_mail_is_read() {
        let mut notifications = Notifications::default();
        let arrivals: Vec<Arrival> = (1..=SUMMARY_FROM as u64 + 1).map(|id| arrival(id, 100 + id)).collect();
        notifications.update(&arrivals, &watch());
        let read: Vec<Arrival> = arrivals.iter().map(|arrival| Arrival { unread: false, ..arrival.clone() }).collect();
        assert_eq!(notifications.update(&read, &watch()), [Change::WithdrawSummary]);
    }

    #[test]
    fn a_summary_shrinks_as_its_mail_is_read() {
        let mut notifications = Notifications::default();
        let mut arrivals: Vec<Arrival> = (1..=SUMMARY_FROM as u64 + 1).map(|id| arrival(id, 100 + id)).collect();
        notifications.update(&arrivals, &watch());
        arrivals[0].unread = false;
        let left: Vec<u64> = (2..=SUMMARY_FROM as u64 + 1).rev().collect();
        assert_eq!(notifications.update(&arrivals, &watch()), [Change::Summary { ids: left, news: false }], "quietly");
    }

    #[test]
    fn an_account_with_none_posts_nothing() {
        let choices = Choices { new_mail: NewMail::None, chosen: BTreeSet::from([42]) };
        let places = choices.places(INBOX);
        assert!(places.is_empty());
        let mut notifications = Notifications::default();
        let changes = notifications.update(&[arrival(1, 100)], &Watch { places, ..watch() });
        assert_eq!(changes, [], "even a message in the store is outside every watched place");
    }

    #[test]
    fn two_accounts_keep_the_same_proton_id_separate() {
        let remote = "shared".to_owned();
        let arrival = Arrival { remote: remote.clone(), ..arrival(1, 100) };
        let mut first = Notifications::default();
        let mut second = Notifications::default();
        assert_eq!(posted(&first.update(std::slice::from_ref(&arrival), &watch())), [1]);
        assert_eq!(posted(&second.update(std::slice::from_ref(&arrival), &watch())), [1]);
        let first_id = mail_id("u1", &remote);
        assert_eq!(mail_id("u1", &remote), first_id, "the ID is stable across runs");
        assert_ne!(first_id, mail_id("u2", &remote));
        assert_eq!(first.update(&[], &watch()), [Change::Withdraw { id: 1, remote }]);
        assert!(second.update(&[arrival], &watch()).is_empty(), "the other account still has its own notification");
    }

    #[test]
    fn ids_are_the_account_and_protons_id() {
        assert_eq!(mail_id("u1", "AbC=="), "mail/u1/AbC==");
        assert_eq!(summary_id("u1"), "mail/u1/summary");
        assert_ne!(mail_id("u1", "x"), mail_id("u2", "x"), "two accounts never share one");
    }

    #[test]
    fn the_newest_notified_carries_to_the_next_run() {
        let mut notifications = Notifications::default();
        let arrivals = [arrival(1, 100), arrival(2, 150), arrival(3, 50)];
        notifications.update(&arrivals, &watch());
        assert_eq!(notifications.newest(&arrivals), Some(150));
    }
}
