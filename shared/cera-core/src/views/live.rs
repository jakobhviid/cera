//! Lists kept open (ARCHITECTURE.md, "How state reaches the windows"): a place's rows for one account, and the
//! merged list over several, each a snapshot and then its changes as the store moves, ready for a list that applies
//! diffs. The scroller stays open as long as the view, so the SDK keeps the rows current from the store and Proton's
//! events; it asks Proton for more only when the window does ([`PlaceView::load_more`], [`MergedView::load_more`]),
//! as scrolling does. A place lists conversations or messages as the account's Proton setting has it, each as a
//! [`MessageRow`], so a merged list may hold an account of each.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};
use std::time::Instant;

use jiff::Zoned;
use mail_common::datatypes::{ContextualConversation, ReadFilter};
use mail_common::models::Message;
use mail_common::{MailScroller, MailScrollerHandle, MailScrollerItem, ScrollerListUpdate, ScrollerUpdate};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::diff::{Changes, changes};
use super::merged::{Late, Loaded, below_floor, merge_late};
use super::shape::{Kept, Shape, StoredCost};
use crate::core::OpenAccount;
use crate::finding::Query;
use crate::mail::{MailError, MessageRow, conversation_row, row, sdk};
use crate::problem::Problem;
use crate::searching::Origin;

/// A message row's fingerprint: what a list shows of it, so a row whose look changed is changed in place.
pub(crate) fn fingerprint(row: &MessageRow) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&row.from, &row.from_name, &row.to, &row.subject, row.time, row.unread, row.messages, row.starred, row.attachments)
        .hash(&mut hasher);
    hasher.finish()
}

/// Why a list asks Proton for no more, and shows what this computer has: Proton out of reach, or Cera's own request
/// guard stopping the kind (ARCHITECTURE.md, "Offline, and the request guard"). A window says it in one banner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The SDK's network monitor has the account offline.
    Offline,
    /// The request guard stopped the kind; it asks again once the cool-down ends.
    Stopped,
}

impl Held {
    /// The hold an error puts on a list, if it is one: other errors are failures to say.
    fn of(error: &MailError) -> Option<Self> {
        match error {
            MailError::Proton(Problem::Offline) => Some(Self::Offline),
            MailError::Proton(Problem::Stopped(_)) => Some(Self::Stopped),
            _ => None,
        }
    }
}

/// Whether the SDK's network monitor knows the account to be offline (no request is made to know it).
fn offline(context: &Weak<mail_common::MailUserContext>) -> bool {
    use mail_core_api::connection_status::ConnectionStatus;
    context.upgrade().is_some_and(|context| context.network_monitor_service().combined_status() != ConnectionStatus::Online)
}

/// One account's scroller: of conversations or of messages, as the account's Proton setting has it; or none, for a
/// place read whole from the store ([`Shape::paged`]).
enum Scroller {
    Messages(MailScroller<Message>),
    Conversations(MailScroller<ContextualConversation>),
    Stored,
}

impl Scroller {
    async fn has_more(&self) -> Result<bool, MailError> {
        match self {
            Self::Messages(scroller) => scroller.has_more().await.map_err(sdk),
            Self::Conversations(scroller) => scroller.has_more().await.map_err(sdk),
            Self::Stored => Ok(false),
        }
    }

    fn fetch_more(&self) -> Result<(), MailError> {
        match self {
            Self::Messages(scroller) => scroller.fetch_more(None).map_err(sdk),
            Self::Conversations(scroller) => scroller.fetch_more(None).map_err(sdk),
            Self::Stored => Ok(()),
        }
    }
}

/// One of the scroller's updates, its items made rows.
pub(crate) enum Change {
    /// The rows from `at` on are `rows`, or with `to` the rows from `at` until `to`.
    List { at: usize, to: Option<usize>, rows: Vec<MessageRow> },
    /// Rows added at the end.
    Append(Vec<MessageRow>),
    Failed(MailError),
    /// A stored place read again: all its rows, shaped, and how many of the place's the store has of how many.
    Stored { rows: Vec<MessageRow>, have: u64, total: u64 },
    /// A search's matches on this computer, read again from the store ([`OpenAccount::open_search`]).
    Here(Vec<MessageRow>),
    /// Nothing the rows show (the scroller's status, its categories).
    Other,
}

impl Change {
    /// Whether it is the scroller's answer to an ask: a search's matches read again from the store are not.
    fn answers(&self) -> bool {
        !matches!(self, Self::Here(_))
    }

    fn of<T>(update: ScrollerUpdate<T>, to_row: fn(T) -> MessageRow) -> Self {
        let rows = |items: Vec<T>| items.into_iter().map(to_row).collect();
        match update {
            ScrollerUpdate::List(list) => match list {
                ScrollerListUpdate::None { .. } => Self::Other,
                ScrollerListUpdate::Append { items, .. } => Self::Append(rows(items)),
                ScrollerListUpdate::ReplaceFrom { idx, items, .. } => Self::List { at: idx, to: None, rows: rows(items) },
                ScrollerListUpdate::ReplaceBefore { idx, items, .. } => Self::List { at: 0, to: Some(idx), rows: rows(items) },
                ScrollerListUpdate::ReplaceRange { from, to, items, .. } => {
                    Self::List { at: from, to: Some(to), rows: rows(items) }
                }
            },
            ScrollerUpdate::Error { error, .. } => Self::Failed(sdk(error)),
            _ => Self::Other,
        }
    }
}

/// Turns a scroller's updates into [`Change`]s on a channel, for as long as the channel is read.
fn forward<T: MailScrollerItem + Send + 'static>(
    handle: MailScrollerHandle<T>,
    to_row: fn(T) -> MessageRow,
) -> (mpsc::UnboundedReceiver<Change>, AbortHandle) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (receiver, forward_to(handle, to_row, sender))
}

/// As [`forward`], onto a channel of the caller's, which other changes may share.
fn forward_to<T: MailScrollerItem + Send + 'static>(
    handle: MailScrollerHandle<T>,
    to_row: fn(T) -> MessageRow,
    sender: mpsc::UnboundedSender<Change>,
) -> AbortHandle {
    // The store's observer goes with the task by name: it is what keeps the rows current, and an async block that
    // only reads `handle.updates` would take that field alone and drop the observer here.
    let MailScrollerHandle { updates, source_db_handle } = handle;
    let task = tokio::spawn(async move {
        let _observing = source_db_handle;
        while let Ok(update) = updates.recv_async().await {
            if sender.send(Change::of(update, to_row)).is_err() {
                break;
            }
        }
    });
    task.abort_handle()
}

/// A search's two sources, merged into the view's rows ([`OpenAccount::open_search`]): Proton's rows as the SDK's
/// search pages them, and this computer's, the content index's matches the store holds.
#[derive(Default)]
struct Sources {
    proton: Vec<MessageRow>,
    here: Vec<MessageRow>,
}

impl Sources {
    /// The two as one list, each message once, newest first.
    fn merged(&self) -> Vec<MessageRow> {
        let mut rows = self.proton.clone();
        rows.extend(self.here.iter().filter(|row| !self.proton.iter().any(|known| known.id == row.id)).cloned());
        rows.sort_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
        rows
    }

    /// Where the message of store ID `id` was found, if it was.
    fn origin(&self, id: u64) -> Option<Origin> {
        let proton = self.proton.iter().any(|row| row.id == id);
        let here = self.here.iter().any(|row| row.id == id);
        match (here, proton) {
            (true, true) => Some(Origin::Both),
            (true, false) => Some(Origin::ThisComputer),
            (false, true) => Some(Origin::Proton),
            (false, false) => None,
        }
    }
}

/// Reads the rows of the messages `ids` again each time the store's messages change (a burst read once, a fifth of a
/// second after it began), and sends them when they changed: a search's matches on this computer kept current, as the
/// SDK keeps Proton's. The store alone, for as long as the channel is read.
fn watch_here(context: Arc<mail_common::MailUserContext>, ids: Vec<u64>, mut shown: Vec<MessageRow>, sender: mpsc::UnboundedSender<Change>) -> AbortHandle {
    let task = tokio::spawn(async move {
        let Ok(watch) = Message::watch(context.user_stash()).await else { return };
        while watch.receiver.recv_async().await.is_ok() {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            while watch.receiver.try_recv().is_ok() {}
            let rows = match stored_rows(&context, &ids).await {
                Ok(rows) => rows,
                Err(error) => {
                    tracing::info!(%error, "a search's matches on this computer could not be read again");
                    continue;
                }
            };
            if rows != shown {
                shown = rows.clone();
                if sender.send(Change::Here(rows)).is_err() {
                    break;
                }
            }
        }
    });
    task.abort_handle()
}

/// The rows of the store's messages `ids` that are still there, in the order of `ids`.
async fn stored_rows(context: &mail_common::MailUserContext, ids: &[u64]) -> Result<Vec<MessageRow>, MailError> {
    use mail_stash::orm::Model as _;
    use mail_stash::rusqlite::ToSql;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let tether = context.user_stash().connection();
    let marks = vec!["?"; ids.len()].join(", ");
    let query = format!("WHERE messages.local_id IN ({marks}) AND messages.deleted = 0");
    let params: Vec<Box<dyn ToSql + Send>> = ids.iter().map(|&id| Box::new(id as i64) as Box<dyn ToSql + Send>).collect();
    let mut rows: Vec<MessageRow> = Message::find(&query, params, &tether).await.map_err(sdk)?.into_iter().map(row).collect();
    rows.sort_by_key(|row| ids.iter().position(|&id| id == row.id));
    Ok(rows)
}

/// One account's place, kept open.
pub struct PlaceView {
    scroller: Scroller,
    updates: mpsc::UnboundedReceiver<Change>,
    forwarder: AbortHandle,
    rows: Vec<MessageRow>,
    /// Every row Proton has is loaded, or the place cannot load (the window says why).
    complete: bool,
    /// An ask for more is on its way: no second until the scroller answers.
    asking: bool,
    /// The last ask brought no new row though the scroller says there is more: no more asks until rows come in
    /// some other way, so a list that is not full never asks Proton again and again.
    stalled: bool,
    /// A stored place the store does not hold whole yet: how many it has, of how many.
    partial: Option<(u64, u64)>,
    /// The last ask failed because Proton was out of reach or the guard stopped it: nothing more is asked until that
    /// is over ([`PlaceView::release`]), and when it began.
    held: Option<(Held, Instant)>,
    /// A hold has just ended, and the ask that followed it has not yet brought rows: the SDK gives a page it fetched
    /// to the ask after the one that fetched it, so one more ask (of the store, no request) follows.
    after_hold: bool,
    again: bool,
    /// What a stored place has read from the store so far.
    cost: Option<Arc<StoredCost>>,
    /// For knowing whether the account is offline, without keeping it open.
    context: Weak<mail_common::MailUserContext>,
    /// A search's two sources, whose merge `rows` is; none for a place.
    found: Option<Sources>,
    /// What keeps a search's matches on this computer current.
    watcher: Option<AbortHandle>,
}

impl OpenAccount {
    /// Opens `place` as a view kept current, of conversations or messages as the account's Proton setting has it, and
    /// asks for its first page (from the store at once, then Proton's).
    pub async fn open_place(&self, place: u64, page: usize) -> Result<PlaceView, MailError> {
        self.open_shaped(place, page, Shape::default()).await
    }

    /// Opens `place` shaped as `shape` says: from Proton's pages when they give it (Proton filters unread itself),
    /// else read whole from the store and read again each time the store changes.
    pub async fn open_shaped(&self, place: u64, page: usize, shape: Shape) -> Result<PlaceView, MailError> {
        let context = Arc::downgrade(self.context());
        let conversations = self.lists_conversations(place).await?;
        if !shape.paged() {
            let cost = Arc::new(StoredCost::default());
            let (updates, forwarder) =
                read_stored(Arc::clone(self.context()), place, conversations, shape, Arc::clone(&cost));
            let mut view = PlaceView::new(Scroller::Stored, updates, forwarder, Arc::downgrade(self.context()));
            view.cost = Some(cost);
            return Ok(view);
        }
        let filter = if shape.unread { ReadFilter::Unread } else { ReadFilter::All };
        let (scroller, (updates, forwarder)) = if conversations {
            let (scroller, handle) =
                MailScroller::conversations(context, place.into(), page, None).await.map_err(sdk)?;
            if shape.unread {
                scroller.change_filter(filter).await.map_err(sdk)?;
            }
            (Scroller::Conversations(scroller), forward(handle, conversation_row))
        } else {
            let (scroller, handle) = MailScroller::messages(context, place.into(), page, None).await.map_err(sdk)?;
            if shape.unread {
                scroller.change_filter(filter).await.map_err(sdk)?;
            }
            (Scroller::Messages(scroller), forward(handle, row))
        };
        scroller.fetch_more()?;
        Ok(PlaceView::new(scroller, updates, forwarder, Arc::downgrade(self.context())))
    }

    /// Opens the search for `query` (its dates read as of `now`) over every mailbox, or in `place` alone, as a view
    /// kept current: the list Return shows, on the one search over the sources (`crate::searching`). Its rows are
    /// this computer's matches ([`OpenAccount::found_here`], [`crate::finding::LISTED_HERE`] at most, read at once)
    /// and Proton's, paged as the SDK pages its search (its search scroller, asked for Proton's search alone,
    /// `third_party/patches/0021`), each message once, newest first, each with where it was found
    /// ([`PlaceView::origin`]). No request but Proton's pages, no more than the SDK's own search asks for the same
    /// words (`guard.rs`, `a_search_listed_asks_no_more_than_the_sdks_own`).
    pub async fn open_search(&self, query: &Query, place: Option<u64>, page: usize, now: &Zoned) -> Result<PlaceView, MailError> {
        let (scroller, handle) = self.search_scroller(query, place, page, now, true).await?;
        let here: Vec<MessageRow> = match self.found_here(query, place, crate::finding::LISTED_HERE, now).await {
            Ok(found) => found.into_iter().map(|found| found.row).collect(),
            Err(error) => {
                tracing::info!(%error, "the content index could not be searched");
                Vec::new()
            }
        };
        let (sender, updates) = mpsc::unbounded_channel();
        let forwarder = forward_to(handle, row, sender.clone());
        let ids: Vec<u64> = here.iter().map(|row| row.id).collect();
        let watcher = (!ids.is_empty()).then(|| watch_here(Arc::clone(self.context()), ids, here.clone(), sender.clone()));
        let _ = sender.send(Change::Here(here));
        let scroller = Scroller::Messages(scroller);
        scroller.fetch_more()?;
        let mut view = PlaceView::new(scroller, updates, forwarder, Arc::downgrade(self.context()));
        view.found = Some(Sources::default());
        view.watcher = watcher;
        Ok(view)
    }
}

/// Reads a stored place whole, shaped, and again each time the store's messages or conversations change (a burst of
/// changes read once, a fifth of a second after it began), for as long as the view lasts.
fn read_stored(
    context: Arc<mail_common::MailUserContext>,
    place: u64,
    conversations: bool,
    shape: Shape,
    cost: Arc<StoredCost>,
) -> (mpsc::UnboundedReceiver<Change>, AbortHandle) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        let watch = if conversations {
            ContextualConversation::watch(context.user_stash()).await
        } else {
            Message::watch(context.user_stash()).await
        };
        let watch = match watch {
            Ok(watch) => watch,
            Err(error) => {
                let _ = sender.send(Change::Failed(sdk(error)));
                return;
            }
        };
        // Whom To Me means: read once, as the account's addresses seldom change while a list shows.
        let mine = if shape.to_me { super::shape::own_addresses(&context).await.unwrap_or_default() } else { Vec::new() };
        let mut kept = Kept::new(place, conversations, shape, mine, cost);
        loop {
            // Only what moved is read and given: a write to another place, which wakes the watch all the same, gives
            // nothing (P5, review-mail-robustness.md).
            let change = match kept.reread(&context).await {
                Ok(Some((rows, have, total))) => Some(Change::Stored { rows, have, total }),
                Ok(None) => None,
                Err(error) => Some(Change::Failed(error)),
            };
            if change.is_some_and(|change| sender.send(change).is_err()) || watch.receiver.recv_async().await.is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            while watch.receiver.try_recv().is_ok() {}
        }
    });
    (receiver, task.abort_handle())
}

impl Drop for PlaceView {
    fn drop(&mut self) {
        self.forwarder.abort();
        if let Some(watcher) = &self.watcher {
            watcher.abort();
        }
    }
}

impl PlaceView {
    fn new(
        scroller: Scroller,
        updates: mpsc::UnboundedReceiver<Change>,
        forwarder: AbortHandle,
        context: Weak<mail_common::MailUserContext>,
    ) -> Self {
        let stored = matches!(scroller, Scroller::Stored);
        Self {
            scroller,
            updates,
            forwarder,
            rows: Vec::new(),
            complete: false,
            asking: !stored,
            stalled: false,
            partial: None,
            held: None,
            after_hold: false,
            again: false,
            cost: None,
            context,
            found: None,
            watcher: None,
        }
    }

    /// Where a search's row of store ID `id` was found ("Found on this computer", "Found at Proton"); none for a
    /// place's rows.
    pub fn origin(&self, id: u64) -> Option<Origin> {
        self.found.as_ref().and_then(|found| found.origin(id))
    }

    /// The rows as the scroller pages them, which say what the last ask brought: Proton's alone for a search.
    fn paged(&self) -> &[MessageRow] {
        self.found.as_ref().map_or(&self.rows, |found| &found.proton)
    }

    fn paged_keyed(&self) -> Vec<(u64, u64)> {
        self.paged().iter().map(|row| (row.id, fingerprint(row))).collect()
    }

    /// What a stored place has read from the store so far: the rows built as models and the signatures read (none for
    /// a place Proton's pages give). A test of what a write costs reads it before and after.
    pub fn stored_cost(&self) -> Option<(u64, u64)> {
        self.cost.as_ref().map(|cost| cost.read())
    }

    /// Why the list asks for no more, if it does not.
    pub fn held(&self) -> Option<Held> {
        self.held.map(|(held, _)| held)
    }

    /// Ends the hold when what caused it is over (the account is online again, or the guard's cool-down has passed),
    /// so the list may ask once more, and says whether it ended. Asks Proton nothing itself.
    pub async fn release(&mut self) -> Result<bool, MailError> {
        // An ask that brought nothing is a stall like any other until the account is known offline; from then it is a
        // hold, which ends when the account is back (the SDK answers such an ask with no error at all).
        if self.held.is_none() && self.stalled && !self.complete && offline(&self.context) {
            self.held = Some((Held::Offline, Instant::now()));
        }
        let over = match self.held {
            None => return Ok(false),
            Some((Held::Offline, _)) => !offline(&self.context),
            Some((Held::Stopped, since)) => since.elapsed() >= crate::guard::LIMITS.cool_down,
        };
        if over {
            self.held = None;
            self.stalled = false;
            self.after_hold = true;
            self.complete = !self.scroller.has_more().await?;
        }
        Ok(over)
    }

    /// A stored place the store does not hold whole yet: how many rows it has, of how many Proton says.
    pub fn partial(&self) -> Option<(u64, u64)> {
        self.partial
    }

    /// The rows shown, newest first.
    pub fn rows(&self) -> Vec<MessageRow> {
        self.rows.clone()
    }

    pub fn complete(&self) -> bool {
        self.complete
    }

    /// A page has been asked of Proton and has not come.
    pub fn asking(&self) -> bool {
        self.asking && self.held.is_none()
    }

    fn keyed(&self) -> Vec<(u64, u64)> {
        self.rows.iter().map(|row| (row.id, fingerprint(row))).collect()
    }

    /// Waits for the scroller's next update and gives the change it made to the rows, which may be none (a page
    /// that brought nothing new): the window then looks again at whether its list is full and asks for more.
    pub async fn next_change(&mut self) -> Result<Changes, MailError> {
        let update = self.updates.recv().await.ok_or_else(|| MailError::Sdk("the place's list closed".into()))?;
        let before = self.keyed();
        let (paged, asked) = (self.paged_keyed(), update.answers());
        self.take(update).await?;
        let found = changes(&before, &self.keyed());
        if asked {
            self.answered(&changes(&paged, &self.paged_keyed()));
        }
        if self.again {
            self.load_more().await?;
        }
        Ok(found)
    }

    /// Notes what an update brought, for [`PlaceView::load_more`].
    fn answered(&mut self, found: &Changes) {
        if !found.inserted.is_empty() {
            self.after_hold = false;
            self.stalled = false;
            // Rows came in from Proton by the SDK's own doing once it was back: the hold is over.
            if matches!(self.held, Some((Held::Offline, _))) && !offline(&self.context) {
                self.held = None;
            }
        } else if self.asking && self.after_hold {
            // The ask after a hold brought nothing yet: the page it fetched comes with the next ask.
            self.after_hold = false;
            self.again = true;
        } else if self.asking {
            self.stalled = true;
            // Offline, an ask that brought nothing is a hold, not the end of the place.
            if offline(&self.context) && self.held.is_none() {
                self.held = Some((Held::Offline, Instant::now()));
            }
        }
        self.asking = false;
    }

    /// Applies one of the scroller's updates; a search's go to its sources, merged into the rows.
    async fn take(&mut self, update: Change) -> Result<(), MailError> {
        let Some(mut found) = self.found.take() else { return self.take_paged(update).await };
        let taken = match update {
            Change::Here(rows) => {
                found.here = rows;
                Ok(())
            }
            update => {
                std::mem::swap(&mut self.rows, &mut found.proton);
                let taken = self.take_paged(update).await;
                std::mem::swap(&mut self.rows, &mut found.proton);
                taken
            }
        };
        self.rows = found.merged();
        self.found = Some(found);
        taken
    }

    /// Applies one of the scroller's updates to the rows it pages.
    async fn take_paged(&mut self, update: Change) -> Result<(), MailError> {
        match update {
            Change::Append(rows) => self.rows.extend(rows),
            Change::List { at, to: None, rows } => {
                self.rows.truncate(at);
                self.rows.extend(rows);
            }
            Change::List { at, to: Some(to), rows } => {
                let len = self.rows.len();
                self.rows.splice(at.min(len)..to.min(len), rows);
            }
            Change::Failed(error) => {
                self.complete = true;
                self.asking = false;
                self.stalled = true;
                // Proton out of reach, or stopped by the guard: not a failure to tell of, a hold the window shows
                // once, and the list asks again when it is over.
                return match Held::of(&error) {
                    Some(held) => {
                        self.held = Some((held, Instant::now()));
                        Ok(())
                    }
                    None => Err(error),
                };
            }
            Change::Stored { rows, have, total } => {
                self.rows = rows;
                self.partial = (have < total).then_some((have, total));
            }
            Change::Here(_) | Change::Other => {}
        }
        self.complete = !self.scroller.has_more().await?;
        Ok(())
    }

    /// Asks for the next page, when there is more: what a list does while it is not full or the person scrolls to its
    /// end. The scroller pages by being asked: a page Proton sent waits in the store for the next ask. Whether it
    /// asked.
    pub async fn load_more(&mut self) -> Result<bool, MailError> {
        self.again = false;
        // Held, nothing is asked until its cause is over.
        if self.held.is_some() && !self.release().await? {
            return Ok(false);
        }
        if self.asking || self.stalled || !self.scroller.has_more().await? {
            return Ok(false);
        }
        self.scroller.fetch_more()?;
        self.asking = true;
        Ok(true)
    }
}

/// A row's time as the merge orders by it.
fn time_of(row: &MessageRow) -> i64 {
    i64::try_from(row.time).unwrap_or(i64::MAX)
}

/// One account's update to a merged view, received and not yet applied.
pub(crate) struct Update {
    account: usize,
    update: Change,
}

/// One account of a merged view failed; the others go on, and that account no longer holds the list back.
#[derive(Debug, thiserror::Error)]
#[error("account {account}: {error}")]
pub struct AccountFailed {
    /// Its place in the views given to [`MergedView::new`].
    pub account: usize,
    pub error: MailError,
}

/// How long a merged list waits for its slowest account before it shows what the others have
/// (review-mail-robustness.md, P2): the first paint comes by then at the latest, and the late account's rows come in
/// where they belong when they come.
pub const FIRST_PAINT: std::time::Duration = std::time::Duration::from_millis(1500);

/// Several accounts' places as one list, newest first ([`merge_late`]): a row shows only once no account could still
/// bring one before it, or, from the first paint's deadline on, once the accounts that answered have it
/// ([`MergedView::first_paint_due`]).
pub struct MergedView {
    places: Vec<PlaceView>,
    /// The accounts the first paint's deadline waived, and the rows shown that stay.
    late: Late,
    /// The order across accounts when it is not Proton's (newest first): every account's rows sorted together.
    shape: Option<Shape>,
    updates: mpsc::UnboundedReceiver<(usize, Change)>,
    forwarders: Vec<AbortHandle>,
}

impl MergedView {
    /// Merges `places`, one per account (the order is the tie-break between rows of one time).
    pub fn new(places: Vec<PlaceView>) -> Self {
        Self::shaped(places, Shape::default())
    }

    /// Merges `places`, opened with `shape` ([`OpenAccount::open_shaped`]): newest first as Proton pages them, or for
    /// any other order every account's rows sorted together.
    pub fn shaped(mut places: Vec<PlaceView>, shape: Shape) -> Self {
        let (sender, updates) = mpsc::unbounded_channel();
        let forwarders = places
            .iter_mut()
            .enumerate()
            .map(|(account, place)| {
                // The place's updates come through the merged view from now on.
                let mut receiver = std::mem::replace(&mut place.updates, mpsc::unbounded_channel().1);
                let sender = sender.clone();
                tokio::spawn(async move {
                    while let Some(update) = receiver.recv().await {
                        if sender.send((account, update)).is_err() {
                            break;
                        }
                    }
                })
                .abort_handle()
            })
            .collect();
        let late = Late { waived: vec![false; places.len()], floor: None };
        Self { places, late, shape: (!shape.paged()).then_some(shape), updates, forwarders }
    }

    /// Merges a search's views, one per account ([`OpenAccount::open_search`]): every account's rows sorted together,
    /// newest first, each with where it was found ([`MergedView::origin`]). Each account pages as the SDK pages its
    /// search, asked for its next page by the list as a place's is.
    pub fn found(places: Vec<PlaceView>) -> Self {
        let mut view = Self::shaped(places, Shape::default());
        view.shape = Some(Shape::default());
        view
    }

    /// Where account `account`'s row of store ID `id` was found, in a search's view; none in a place's.
    pub fn origin(&self, account: usize, id: u64) -> Option<Origin> {
        self.places.get(account).and_then(|place| place.origin(id))
    }

    /// Each account's context, for reading what its store holds of the rows (`previews`); none where it is closed.
    pub(crate) fn contexts(&self) -> Vec<Option<Arc<mail_common::MailUserContext>>> {
        self.places.iter().map(|place| place.context.upgrade()).collect()
    }

    /// The stored places the store does not hold whole yet: how many rows they have, of how many, together.
    pub fn partial(&self) -> Option<(u64, u64)> {
        let partial: Vec<(u64, u64)> = self.places.iter().filter_map(PlaceView::partial).collect();
        (!partial.is_empty()).then(|| partial.iter().fold((0, 0), |(have, total), (h, t)| (have + h, total + t)))
    }

    /// The rows shown, newest first, each with its account.
    pub fn rows(&self) -> Vec<(usize, MessageRow)> {
        let rows: Vec<Vec<MessageRow>> = self.places.iter().map(PlaceView::rows).collect();
        if let Some(shape) = self.shape {
            let mut all: Vec<(usize, MessageRow)> =
                rows.into_iter().enumerate().flat_map(|(account, rows)| rows.into_iter().map(move |row| (account, row))).collect();
            all.sort_by(|(a_account, a), (b_account, b)| shape.compare(a, b).then(a_account.cmp(b_account)));
            return all;
        }
        self.merged(&rows).rows.into_iter().map(|(account, at)| (account, rows[account][at].clone())).collect()
    }

    fn merged(&self, rows: &[Vec<MessageRow>]) -> super::merged::Merged {
        let loaded: Vec<Loaded<MessageRow>> = rows
            .iter()
            .zip(&self.places)
            .map(|(rows, place)| Loaded { rows: rows.clone(), complete: place.complete })
            .collect();
        merge_late(&loaded, time_of, &self.late)
    }

    fn loaded(&self) -> Vec<Loaded<MessageRow>> {
        self.places.iter().map(|place| Loaded { rows: place.rows.clone(), complete: place.complete }).collect()
    }

    /// The first paint's deadline has passed ([`FIRST_PAINT`]): an account that has brought nothing yet holds the
    /// others back no more, until its first rows come, and the rows shown from then on stay. Asks Proton nothing;
    /// whether it changed anything (a list Cera sorts, or of one account, has no one to wait for).
    pub fn first_paint_due(&mut self) -> bool {
        if self.shape.is_some() || self.places.len() < 2 {
            return false;
        }
        let mut any = false;
        for (account, place) in self.places.iter().enumerate() {
            if !place.complete && place.rows.is_empty() {
                self.late.waived[account] = true;
                any = true;
            }
        }
        if any {
            self.lower_floor();
        }
        any
    }

    /// The accounts the list no longer waits for and that have brought nothing yet: the window says it is still
    /// loading their mail.
    pub fn late(&self) -> Vec<usize> {
        self.places
            .iter()
            .enumerate()
            .filter(|(account, place)| self.late.waived[*account] && place.rows.is_empty() && !place.complete)
            .map(|(account, _)| account)
            .collect()
    }

    /// While an account is waived, the rows shown stay: the floor follows the oldest of them.
    fn lower_floor(&mut self) {
        if !self.late.waived.contains(&true) {
            return;
        }
        let rows: Vec<Vec<MessageRow>> = self.places.iter().map(PlaceView::rows).collect();
        let Some(&(account, at)) = self.merged(&rows).rows.last() else { return };
        let oldest = (time_of(&rows[account][at]), account);
        let lower = match self.late.floor {
            None => true,
            Some((time, at)) => oldest.0 < time || (oldest.0 == time && oldest.1 > at),
        };
        if lower {
            self.late.floor = Some(oldest);
        }
    }

    /// Asks each account whose rows stop above the floor for its next page: rows of its may be missing between the
    /// rows shown. What the list would ask of it to show those rows anyway; each account asks again only once its
    /// page has come (`PlaceView::load_more`).
    async fn fill_to_floor(&mut self) -> Result<(), AccountFailed> {
        for account in below_floor(&self.loaded(), time_of, &self.late) {
            self.places[account].load_more().await.map_err(|error| AccountFailed { account, error })?;
        }
        Ok(())
    }

    fn keyed(&self) -> Vec<((usize, u64), u64)> {
        self.rows().iter().map(|(account, row)| ((*account, row.id), fingerprint(row))).collect()
    }

    /// Waits for any account's next update and gives the change it made to the merged rows, which may be none.
    pub async fn next_change(&mut self) -> Result<Changes, AccountFailed> {
        let update = self.next_update().await?;
        self.apply(update).await
    }

    /// Waits for any account's next update; safe to drop while waiting (`tokio::select!`), nothing is lost.
    pub(crate) async fn next_update(&mut self) -> Result<Update, AccountFailed> {
        let (account, update) = self.updates.recv().await.ok_or_else(|| AccountFailed {
            account: 0,
            error: MailError::Sdk("every account's list closed".into()),
        })?;
        Ok(Update { account, update })
    }

    /// Applies an update [`MergedView::next_update`] gave; not to be dropped halfway.
    pub(crate) async fn apply(&mut self, Update { account, update }: Update) -> Result<Changes, AccountFailed> {
        let before = self.keyed();
        let (place_before, asked) = (self.places[account].paged_keyed(), update.answers());
        let taken = self.places[account].take(update).await;
        if asked {
            let place_found = changes(&place_before, &self.places[account].paged_keyed());
            self.places[account].answered(&place_found);
        }
        // A late account's first rows: it holds the others back again, below the rows already shown.
        if !self.places[account].rows.is_empty() {
            self.late.waived[account] = false;
        }
        self.lower_floor();
        let after = self.keyed();
        let retried = if self.places[account].again { self.places[account].load_more().await } else { Ok(false) };
        taken.map_err(|error| AccountFailed { account, error })?;
        retried.map_err(|error| AccountFailed { account, error })?;
        self.fill_to_floor().await?;
        Ok(changes(&before, &after))
    }

    /// Every account's rows are loaded.
    pub fn complete(&self) -> bool {
        self.places.iter().all(PlaceView::complete)
    }

    /// Whether some list has asked Proton for a page and is waiting for it: what a window says as "Updating…" when
    /// it is slow, while it shows what the store held.
    pub fn asking(&self) -> bool {
        self.places.iter().any(PlaceView::asking)
    }

    /// Whether some list is held, or stalled and so may become held: the feed looks again, asking nothing.
    pub fn waiting(&self) -> bool {
        self.places.iter().any(|place| place.held.is_some() || (place.stalled && !place.complete))
    }

    /// Why some account's list asks for no more: offline first, as it is what the person can mend.
    pub fn held(&self) -> Option<Held> {
        let held: Vec<Held> = self.places.iter().filter_map(PlaceView::held).collect();
        held.iter().find(|held| **held == Held::Offline).or(held.first()).copied()
    }

    /// Asks once, of each list that was held, now that what held it is over (the account back online, the guard's
    /// cool-down passed); nothing of the others, nothing while it lasts. Whether any list was released.
    pub async fn release(&mut self) -> Result<bool, AccountFailed> {
        let mut any = false;
        for (account, place) in self.places.iter_mut().enumerate() {
            if place.release().await.map_err(|error| AccountFailed { account, error })? {
                any = true;
                place.load_more().await.map_err(|error| AccountFailed { account, error })?;
            }
        }
        Ok(any)
    }

    /// Asks the account holding the list back for its next page: one whose rows stop above the rows shown first.
    /// Whether one was asked.
    pub async fn load_more(&mut self) -> Result<bool, AccountFailed> {
        // As each account pages: a search's matches on this computer say nothing of how far Proton's pages reach.
        let rows: Vec<Vec<MessageRow>> = self.places.iter().map(|place| place.paged().to_vec()).collect();
        let short = below_floor(&self.loaded(), time_of, &self.late).first().copied();
        let Some(account) = short.or(self.merged(&rows).next_to_load) else { return Ok(false) };
        self.places[account].load_more().await.map_err(|error| AccountFailed { account, error })
    }
}

impl Drop for MergedView {
    fn drop(&mut self) {
        for forwarder in &self.forwarders {
            forwarder.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn stored_view(context: Weak<mail_common::MailUserContext>, held: Option<(Held, Instant)>) -> PlaceView {
        let (_sender, updates) = mpsc::unbounded_channel();
        let forwarder = tokio::spawn(async { std::future::pending::<()>().await }).abort_handle();
        let mut view = PlaceView::new(Scroller::Stored, updates, forwarder, context);
        view.held = held;
        view
    }

    fn stopped() -> MailError {
        MailError::Proton(Problem::Stopped(crate::guard::Stopped {
            kind: "GET /mail/v4/messages".into(),
            asked: 31,
            seconds: 12,
        }))
    }

    #[tokio::test]
    async fn offline_and_guard_failures_hold_a_list() {
        let mut offline = stored_view(Weak::new(), None);
        offline.take(Change::Failed(MailError::Proton(Problem::Offline))).await.expect("offline is a hold");
        assert_eq!(offline.held(), Some(Held::Offline));

        let mut stopped = stored_view(Weak::new(), None);
        stopped.take(Change::Failed(self::stopped())).await.expect("the guard is a hold");
        assert_eq!(stopped.held(), Some(Held::Stopped));
    }

    #[tokio::test]
    async fn a_guard_hold_asks_nothing_and_releases_after_the_cool_down() {
        let mut view = stored_view(Weak::new(), Some((Held::Stopped, Instant::now())));
        view.complete = false;
        view.stalled = false;
        view.asking = false;

        assert!(!view.load_more().await.expect("still held"), "asked while the guard held the list");
        assert!(!view.release().await.expect("still held"), "released before the cool-down");
        assert_eq!(view.held(), Some(Held::Stopped));
        assert!(!view.asking, "no fetch was started");

        let since = Instant::now().checked_sub(crate::guard::LIMITS.cool_down).expect("a representable timestamp");
        view.held = Some((Held::Stopped, since));
        assert!(view.release().await.expect("cool-down passed"), "did not release");
        assert_eq!(view.held(), None);
        assert!(!view.release().await.expect("already released"), "released twice");
    }

    #[tokio::test]
    async fn a_merged_list_can_be_held_for_both_reasons_at_once() {
        let offline = stored_view(Weak::new(), Some((Held::Offline, Instant::now())));
        let stopped = stored_view(Weak::new(), Some((Held::Stopped, Instant::now())));
        let merged = MergedView::new(vec![offline, stopped]);

        assert!(merged.waiting());
        assert_eq!(merged.held(), Some(Held::Offline), "offline is the banner's first reason");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_offline_hold_asks_nothing_and_releases_when_back_online() {
        use mail_common::test_utils::message_body::{
            TEST_USER_ID, message_body_test_params, message_body_test_user_secret,
        };
        use mail_common::test_utils::test_context::MailTestContext;
        use mail_core_api::connection_status::ConnectionStatus;
        use mail_core_api::services::proton::UserId;

        let proton = MailTestContext::with_user_secret_and_user_id(
            message_body_test_user_secret(),
            UserId::from(TEST_USER_ID),
        )
        .await;
        proton.setup_user(message_body_test_params()).await;
        let context = proton.mail_user_context().await;
        proton.set_network_offline();
        tokio::time::timeout(Duration::from_secs(5), async {
            while context.network_monitor_service().combined_status() == ConnectionStatus::Online {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the test context went offline");

        let mut view = stored_view(Arc::downgrade(&context), Some((Held::Offline, Instant::now())));
        for _ in 0..3 {
            assert!(!view.load_more().await.expect("still offline"), "asked while offline");
            assert!(!view.release().await.expect("still offline"), "released while offline");
        }
        assert_eq!(view.held(), Some(Held::Offline));

        proton.set_network_online();
        tokio::time::timeout(Duration::from_secs(5), async {
            while context.network_monitor_service().combined_status() != ConnectionStatus::Online {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the test context came back online");
        assert!(view.release().await.expect("online"), "did not release");
        assert_eq!(view.held(), None);
        assert!(!view.release().await.expect("already released"), "released twice");
    }
}
