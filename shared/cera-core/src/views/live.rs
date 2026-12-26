//! Lists kept open (ARCHITECTURE.md, "How state reaches the windows"): a place's rows for one account, and the
//! merged list over several, each a snapshot and then its changes as the store moves, ready for a list that applies
//! diffs. The scroller stays open as long as the view, so the SDK keeps the rows current from the store and Proton's
//! events; it asks Proton for more only when the window does ([`PlaceView::load_more`], [`MergedView::load_more`]),
//! as scrolling does.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use mail_common::models::Message;
use mail_common::{MailScroller, MailScrollerHandle, ScrollerUpdate};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::diff::{Changes, changes};
use super::merged::{Loaded, merge};
use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, row, sdk};
use crate::scroll::apply;

/// A message row's fingerprint: what a list shows of it, so a row whose look changed is changed in place.
pub(crate) fn fingerprint(row: &MessageRow) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&row.from, &row.subject, row.time, row.unread).hash(&mut hasher);
    hasher.finish()
}

/// One account's place, kept open.
pub struct PlaceView {
    scroller: MailScroller<Message>,
    handle: MailScrollerHandle<Message>,
    messages: Vec<Message>,
    /// Every row Proton has is loaded, or the place cannot load (the window says why).
    complete: bool,
    /// An ask for more is on its way: no second until the scroller answers.
    asking: bool,
    /// The last ask brought no new row though the scroller says there is more: no more asks until rows come in
    /// some other way, so a list that is not full never asks Proton again and again.
    stalled: bool,
}

impl OpenAccount {
    /// Opens `place` as a view kept current, and asks for its first page (from the store at once, then Proton's).
    pub async fn open_place(&self, place: u64, page: usize) -> Result<PlaceView, MailError> {
        let context = self.context();
        let (scroller, handle) =
            MailScroller::messages(Arc::downgrade(context), place.into(), page, None).await.map_err(sdk)?;
        scroller.fetch_more(None).map_err(sdk)?;
        Ok(PlaceView { scroller, handle, messages: Vec::new(), complete: false, asking: true, stalled: false })
    }
}

impl PlaceView {
    /// The rows shown, newest first.
    pub fn rows(&self) -> Vec<MessageRow> {
        self.messages.iter().cloned().map(row).collect()
    }

    pub fn complete(&self) -> bool {
        self.complete
    }

    fn keyed(&self) -> Vec<(u64, u64)> {
        self.rows().iter().map(|row| (row.id, fingerprint(row))).collect()
    }

    /// Waits for the scroller's next update and gives the change it made to the rows, which may be none (a page
    /// that brought nothing new): the window then looks again at whether its list is full and asks for more.
    pub async fn next_change(&mut self) -> Result<Changes, MailError> {
        let update = self.handle.updates.recv_async().await.map_err(sdk)?;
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
    async fn take(&mut self, update: ScrollerUpdate<Message>) -> Result<(), MailError> {
        match update {
            ScrollerUpdate::List(list) => apply(&mut self.messages, list),
            ScrollerUpdate::Error { error, .. } => {
                self.complete = true;
                return Err(sdk(error));
            }
            _ => {}
        }
        self.complete = !self.scroller.has_more().await.map_err(sdk)?;
        Ok(())
    }

    /// Asks for the next page, when there is more: what a list does while it is not full or the person scrolls to its
    /// end. The scroller pages by being asked: a page Proton sent waits in the store for the next ask. Whether it
    /// asked.
    pub async fn load_more(&mut self) -> Result<bool, MailError> {
        if self.asking || self.stalled || !self.scroller.has_more().await.map_err(sdk)? {
            return Ok(false);
        }
        self.scroller.fetch_more(None).map_err(sdk)?;
        self.asking = true;
        Ok(true)
    }
}

/// One account's update to a merged view, received and not yet applied.
pub(crate) struct Update {
    account: usize,
    update: ScrollerUpdate<Message>,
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
    updates: mpsc::UnboundedReceiver<(usize, ScrollerUpdate<Message>)>,
    forwarders: Vec<AbortHandle>,
}

impl MergedView {
    /// Merges `places`, one per account (the order is the tie-break between rows of one time).
    pub fn new(places: Vec<PlaceView>) -> Self {
        let (sender, updates) = mpsc::unbounded_channel();
        let forwarders = places
            .iter()
            .enumerate()
            .map(|(account, place)| {
                let receiver = place.handle.updates.clone();
                let sender = sender.clone();
                tokio::spawn(async move {
                    while let Ok(update) = receiver.recv_async().await {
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
