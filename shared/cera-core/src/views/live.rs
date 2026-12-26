//! Lists kept open (ARCHITECTURE.md, "How state reaches the windows"): a place's rows for one account, and the
//! merged list over several, each a snapshot and then its changes as the store moves, ready for a list that applies
//! diffs. The scroller stays open as long as the view, so the SDK keeps the rows current from the store and Proton's
//! events; it asks Proton for more only when the window does ([`PlaceView::load_more`], [`MergedView::load_more`]),
//! as scrolling does. A place lists conversations or messages as the account's Proton setting has it, each as a
//! [`MessageRow`], so a merged list may hold an account of each.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use mail_common::datatypes::ContextualConversation;
use mail_common::models::Message;
use mail_common::{MailScroller, MailScrollerHandle, MailScrollerItem, ScrollerListUpdate, ScrollerUpdate};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::diff::{Changes, changes};
use super::merged::{Loaded, merge};
use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, conversation_row, row, sdk};

/// A message row's fingerprint: what a list shows of it, so a row whose look changed is changed in place.
pub(crate) fn fingerprint(row: &MessageRow) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&row.from, &row.from_name, &row.to, &row.subject, row.time, row.unread, row.messages, row.starred, row.attachments)
        .hash(&mut hasher);
    hasher.finish()
}

/// One account's scroller: of conversations or of messages, as the account's Proton setting has it.
enum Scroller {
    Messages(MailScroller<Message>),
    Conversations(MailScroller<ContextualConversation>),
}

impl Scroller {
    async fn has_more(&self) -> Result<bool, MailError> {
        match self {
            Self::Messages(scroller) => scroller.has_more().await.map_err(sdk),
            Self::Conversations(scroller) => scroller.has_more().await.map_err(sdk),
        }
    }

    fn fetch_more(&self) -> Result<(), MailError> {
        match self {
            Self::Messages(scroller) => scroller.fetch_more(None).map_err(sdk),
            Self::Conversations(scroller) => scroller.fetch_more(None).map_err(sdk),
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
    /// Nothing the rows show (the scroller's status, its categories).
    Other,
}

impl Change {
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
    (receiver, task.abort_handle())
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
}

impl OpenAccount {
    /// Opens `place` as a view kept current, of conversations or messages as the account's Proton setting has it, and
    /// asks for its first page (from the store at once, then Proton's).
    pub async fn open_place(&self, place: u64, page: usize) -> Result<PlaceView, MailError> {
        let context = Arc::downgrade(self.context());
        let (scroller, (updates, forwarder)) = if self.reading().await?.conversations {
            let (scroller, handle) =
                MailScroller::conversations(context, place.into(), page, None).await.map_err(sdk)?;
            (Scroller::Conversations(scroller), forward(handle, conversation_row))
        } else {
            let (scroller, handle) = MailScroller::messages(context, place.into(), page, None).await.map_err(sdk)?;
            (Scroller::Messages(scroller), forward(handle, row))
        };
        scroller.fetch_more()?;
        Ok(PlaceView { scroller, updates, forwarder, rows: Vec::new(), complete: false, asking: true, stalled: false })
    }
}

impl Drop for PlaceView {
    fn drop(&mut self) {
        self.forwarder.abort();
    }
}

impl PlaceView {
    /// The rows shown, newest first.
    pub fn rows(&self) -> Vec<MessageRow> {
        self.rows.clone()
    }

    pub fn complete(&self) -> bool {
        self.complete
    }

    fn keyed(&self) -> Vec<(u64, u64)> {
        self.rows.iter().map(|row| (row.id, fingerprint(row))).collect()
    }

    /// Waits for the scroller's next update and gives the change it made to the rows, which may be none (a page
    /// that brought nothing new): the window then looks again at whether its list is full and asks for more.
    pub async fn next_change(&mut self) -> Result<Changes, MailError> {
        let update = self.updates.recv().await.ok_or_else(|| MailError::Sdk("the place's list closed".into()))?;
        let before = self.keyed();
        self.take(update).await?;
        let found = changes(&before, &self.keyed());
        self.answered(&found);
        Ok(found)
    }

    /// Notes what an update brought, for [`PlaceView::load_more`].
    fn answered(&mut self, found: &Changes) {
        if !found.inserted.is_empty() {
            self.stalled = false;
        } else if self.asking {
            self.stalled = true;
        }
        self.asking = false;
    }

    /// Applies one of the scroller's updates.
    async fn take(&mut self, update: Change) -> Result<(), MailError> {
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
                return Err(error);
            }
            Change::Other => {}
        }
        self.complete = !self.scroller.has_more().await?;
        Ok(())
    }

    /// Asks for the next page, when there is more: what a list does while it is not full or the person scrolls to its
    /// end. The scroller pages by being asked: a page Proton sent waits in the store for the next ask. Whether it
    /// asked.
    pub async fn load_more(&mut self) -> Result<bool, MailError> {
        if self.asking || self.stalled || !self.scroller.has_more().await? {
            return Ok(false);
        }
        self.scroller.fetch_more()?;
        self.asking = true;
        Ok(true)
    }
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

/// Several accounts' places as one list, newest first ([`merge`]): a row shows only once no account could still
/// bring one before it.
pub struct MergedView {
    places: Vec<PlaceView>,
    updates: mpsc::UnboundedReceiver<(usize, Change)>,
    forwarders: Vec<AbortHandle>,
}

impl MergedView {
    /// Merges `places`, one per account (the order is the tie-break between rows of one time).
    pub fn new(mut places: Vec<PlaceView>) -> Self {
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
        Self { places, updates, forwarders }
    }

    /// The rows shown, newest first, each with its account.
    pub fn rows(&self) -> Vec<(usize, MessageRow)> {
        let rows: Vec<Vec<MessageRow>> = self.places.iter().map(PlaceView::rows).collect();
        self.merged(&rows).rows.into_iter().map(|(account, at)| (account, rows[account][at].clone())).collect()
    }

    fn merged(&self, rows: &[Vec<MessageRow>]) -> super::merged::Merged {
        let loaded: Vec<Loaded<MessageRow>> = rows
            .iter()
            .zip(&self.places)
            .map(|(rows, place)| Loaded { rows: rows.clone(), complete: place.complete })
            .collect();
        merge(&loaded, |row| i64::try_from(row.time).unwrap_or(i64::MAX))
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
        let place_before = self.places[account].keyed();
        let taken = self.places[account].take(update).await;
        let place_found = changes(&place_before, &self.places[account].keyed());
        self.places[account].answered(&place_found);
        let after = self.keyed();
        taken.map_err(|error| AccountFailed { account, error })?;
        Ok(changes(&before, &after))
    }

    /// Every account's rows are loaded.
    pub fn complete(&self) -> bool {
        self.places.iter().all(PlaceView::complete)
    }

    /// Asks the account holding the list back for its next page. Whether one was asked.
    pub async fn load_more(&mut self) -> Result<bool, AccountFailed> {
        let rows: Vec<Vec<MessageRow>> = self.places.iter().map(PlaceView::rows).collect();
        let Some(account) = self.merged(&rows).next_to_load else { return Ok(false) };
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
