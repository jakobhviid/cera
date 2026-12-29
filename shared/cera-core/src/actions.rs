//! What the person does to messages: read and unread, star, move, label, delete. The SDK applies each to its store at
//! once, so the lists change before Proton answers, and sends it to Proton from its queue, trying again while offline.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::sync::{Arc, Weak};
use std::time::Duration;

use mail_action_queue::action::{Action, ActionId};
use mail_action_queue::observers::ActionAwaiter;
use mail_action_queue::queue::BroadcastMessage;
use mail_common::actions::Undo;
use mail_common::actions::conversations as threads;
use mail_common::actions::messages::{Delete, DeleteAllMessagesInLabel, LabelAs, Move, Read, Unread};
use mail_common::datatypes::{LocalConversationId, LocalMessageId};
use mail_common::MailUserContext;
use mail_common::models::{Conversation, Message, MessageCounter};
use mail_core_common::datatypes::{LabelType, LocalLabelId};
use mail_core_common::models::Label;
use mail_stash::UserDb;
use mail_stash::orm::Model as _;

use crate::core::OpenAccount;
use crate::mail::{MailError, action_error, classify, sdk};

/// One thing done to messages. Places are [`crate::places::Place::id`]s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Read,
    Unread,
    Star,
    Unstar,
    /// Into a folder (or Inbox, Archive, Spam, Trash).
    MoveTo(u64),
    Label(u64),
    Unlabel(u64),
    /// For good, from the place they are shown in (Trash or Spam, say).
    Delete { from: u64 },
}

pub(crate) type Failed = fn(&(dyn Error + 'static)) -> MailError;

pub(crate) fn failed<T>(error: &(dyn Error + 'static)) -> MailError
where
    T: Action<UserDb>,
    T::Error: Error + 'static,
{
    classify(action_error::<T>(error))
}

/// Listens for the end of an action queued after it was made.
///
/// The SDK's queue tells of an action it put back to wait for the network (`ActionRequeueReason::NetworkFailed`)
/// with the same `Success` it gives one Proton took (`QueueExecutor::execute_one`), so the SDK's `ActionAwaiter`
/// takes an action waiting to be online for one done: a draft saved offline said "Saved", a move offline said
/// Proton had it. A success here is one whose action has left the queue (ARCHITECTURE.md, "Using the SDK").
pub(crate) struct Finished {
    awaiter: ActionAwaiter,
    context: Weak<MailUserContext>,
}

impl Finished {
    /// Listening on `context`'s queue from now, before the action is queued, so its end cannot be missed.
    pub(crate) fn new(context: &Arc<MailUserContext>) -> Self {
        Self { awaiter: ActionAwaiter::new(context.action_queue()), context: Arc::downgrade(context) }
    }

    /// The action's end: Proton took it (it left the queue), refused it, or it was cancelled or deleted.
    pub(crate) async fn wait(
        &mut self,
        id: ActionId,
    ) -> Result<BroadcastMessage, tokio::sync::broadcast::error::RecvError> {
        loop {
            let message = self.awaiter.wait(id).await?;
            if let BroadcastMessage::Success(..) = message
                && let Some(context) = self.context.upgrade()
                && context.action_queue().contains(id).await.unwrap_or(false)
            {
                // Put back to wait for the network: not done.
                continue;
            }
            return Ok(message);
        }
    }
}

/// The unread mail in one place, as the store has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceUnread {
    /// Its unread messages ([`crate::mail::MessageRow::id`]).
    pub messages: Vec<u64>,
    /// How many conversations those messages belong to.
    pub conversations: usize,
}

/// A change made in the store and on its way to Proton.
pub struct Pending {
    finished: Finished,
    id: Option<ActionId>,
    failed: Failed,
    undo: Option<Undo>,
    /// Where the change left its rows, for [`OpenAccount::undoable`].
    standing: Option<Standing>,
}

/// What takes a move or a change of labels back ([`OpenAccount::take_back`]), for the window's Undo, and where the
/// change left its rows, which [`OpenAccount::undoable`] reads the store against.
pub struct TakeBack {
    undo: Undo,
    standing: Standing,
}

/// How long Ctrl+Z can take a change back (review-mail-robustness.md, R12): the toast offering Undo is gone long
/// before, and an hour on a person cannot see what Ctrl+Z would do, nor is the row likely to be where it was.
pub const UNDO_FOR: Duration = Duration::from_secs(10 * 60);

/// Whether a change made `age` ago is past [`UNDO_FOR`].
pub fn undo_expired(age: Duration) -> bool {
    age >= UNDO_FOR
}

/// Where a move or a change of labels left its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Standing {
    /// The rows are conversations (else messages).
    conversations: bool,
    ids: Vec<u64>,
    what: Left,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Left {
    /// Moved to this place.
    In(u64),
    /// Given these labels and taken off these.
    Labelled { add: Vec<u64>, remove: Vec<u64> },
}

/// Why a change can no longer be taken back (a store read says it, no request): what has happened to its rows
/// since, as the store has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotUndone {
    /// A row was deleted, here or elsewhere.
    Deleted,
    /// A row is no longer in the place the move put it.
    Moved,
    /// A row's labels are no longer as the change left them.
    Relabelled,
}

impl NotUndone {
    /// The reason for a toast, after "The conversation", "3 messages" and so on: `plural` for several rows.
    pub fn why(self, plural: bool) -> &'static str {
        match (self, plural) {
            (Self::Deleted, false) => "was deleted since",
            (Self::Deleted, true) => "were deleted since",
            (Self::Moved, false) => "was moved elsewhere since",
            (Self::Moved, true) => "were moved elsewhere since",
            (Self::Relabelled, false) => "had its labels changed elsewhere since",
            (Self::Relabelled, true) => "had their labels changed elsewhere since",
        }
    }
}

impl Standing {
    /// Whether the rows stand as the change left them, given the labels the store holds of each row (`held`; a row it
    /// does not hold is deleted). A row gone is said first, as nothing can be done about it.
    fn verdict(&self, held: &HashMap<u64, HashSet<u64>>) -> Result<(), NotUndone> {
        if self.ids.iter().any(|id| !held.contains_key(id)) {
            return Err(NotUndone::Deleted);
        }
        match &self.what {
            Left::In(place) => {
                if self.ids.iter().all(|id| held[id].contains(place)) { Ok(()) } else { Err(NotUndone::Moved) }
            }
            Left::Labelled { add, remove } => {
                let stands = self
                    .ids
                    .iter()
                    .all(|id| add.iter().all(|label| held[id].contains(label)) && !remove.iter().any(|label| held[id].contains(label)));
                if stands { Ok(()) } else { Err(NotUndone::Relabelled) }
            }
        }
    }
}

impl Pending {
    /// A change queued as `id`, its end heard by `finished` (made before it was queued).
    pub(crate) fn new(finished: Finished, id: ActionId, failed: Failed) -> Self {
        Self { finished, id: Some(id), failed, undo: None, standing: None }
    }

    /// A change that needed nothing done: done already.
    pub(crate) fn none(finished: Finished, failed: Failed) -> Self {
        Self { finished, id: None, failed, undo: None, standing: None }
    }

    /// Waits up to `wait` for Proton's answer: none when it has not come, and it can be waited for again (a window
    /// saying a save is still on its way, or waiting to be online).
    pub async fn settled(&mut self, wait: Duration) -> Option<Result<(), MailError>> {
        let Some(id) = self.id else {
            return Some(Ok(()));
        };
        let outcome = tokio::time::timeout(wait, self.finished.wait(id)).await.ok()?;
        Some(match outcome.map_err(sdk) {
            Ok(BroadcastMessage::Error(error, _)) => Err((self.failed)(error.as_ref().as_ref())),
            Ok(BroadcastMessage::Cancelled(_)) => Err(MailError::Sdk("the change was cancelled".into())),
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        })
    }

    /// What takes the change back, for a move or a change of labels; taken once.
    pub fn take_back(&mut self) -> Option<TakeBack> {
        let (undo, standing) = (self.undo.take()?, self.standing.take()?);
        Some(TakeBack { undo, standing })
    }

    /// Waits until Proton has the change, or refused it (the SDK then puts the store back as it was).
    pub async fn done(mut self, wait: Duration) -> Result<(), MailError> {
        let Some(id) = self.id else {
            return Ok(());
        };
        let outcome = tokio::time::timeout(wait, self.finished.wait(id)).await.map_err(|_| MailError::Timeout(wait))?;
        match outcome.map_err(sdk)? {
            BroadcastMessage::Error(error, _) => Err((self.failed)(error.as_ref().as_ref())),
            BroadcastMessage::Cancelled(_) => Err(MailError::Sdk("the change was cancelled".into())),
            _ => Ok(()),
        }
    }
}

/// How a change Cera queued stands once its wait is over ([`Pending::done_or_waiting`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited {
    /// Proton has it.
    Done,
    /// Proton has not answered: the SDK's queue still holds the change, sends it when it can (once the account is back
    /// online) and puts the store back as it was if Proton refuses it.
    Waiting,
}

impl Pending {
    /// [`Self::done`], where no answer in time is `Waiting`, not a failure: the change is in the store and in the
    /// SDK's queue (offline, or Proton slow), and a window says it will be at Proton when it can.
    pub async fn done_or_waiting(self, wait: Duration) -> Result<Waited, MailError> {
        match self.done(wait).await {
            Ok(()) => Ok(Waited::Done),
            Err(MailError::Timeout(_)) => Ok(Waited::Waiting),
            Err(error) => Err(error),
        }
    }
}

impl OpenAccount {
    /// Does `act` to the messages `ids` ([`crate::mail::MessageRow::id`]): returns once the store has the change,
    /// with what waits for Proton's answer.
    pub async fn act(&self, act: Act, ids: &[u64]) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        // Listening before the action is queued, so its end cannot be missed.
        let finished = Finished::new(self.context());
        let raw_ids = ids.to_vec();
        let ids: Vec<LocalMessageId> = ids.iter().map(|&id| LocalMessageId::from(id)).collect();
        let mut undo = None;
        let mut standing = None;
        let (id, failed): (Option<ActionId>, Failed) = match act {
            Act::Read => {
                let queued = Message::action_mark_read(queue, ids).await.map_err(|error| failed::<Read>(&error))?;
                (Some(queued.id), failed::<Read>)
            }
            Act::Unread => {
                let queued = Message::action_mark_unread(queue, ids).await.map_err(|error| failed::<Unread>(&error))?;
                (Some(queued.id), failed::<Unread>)
            }
            Act::Star | Act::Unstar | Act::Label(_) | Act::Unlabel(_) => {
                let queued = match act {
                    Act::Star => Message::action_star(queue, ids).await,
                    Act::Unstar => Message::action_unstar(queue, ids).await,
                    Act::Label(place) => Message::action_apply_label(queue, place.into(), ids).await,
                    Act::Unlabel(place) => Message::action_remove_label(queue, place.into(), ids).await,
                    _ => unreachable!("only labels here"),
                }
                .map_err(|error| failed::<LabelAs>(&error))?;
                (Some(queued.id), failed::<LabelAs>)
            }
            Act::MoveTo(place) => {
                let tether = self.context().user_stash().connection();
                let moved = Message::action_move(&tether, queue, place.into(), ids).await.map_err(sdk)?;
                let id = match &moved {
                    Some(Undo::MessagesMoveTo(moved)) => Some(moved.id),
                    // Nothing to move (all there already), or a category's move, which the SDK makes per thread.
                    _ => None,
                };
                undo = moved;
                standing = Some(Standing { conversations: false, ids: raw_ids.clone(), what: Left::In(place) });
                (id, failed::<Move>)
            }
            Act::Delete { from } => {
                let queued =
                    Message::action_delete(queue, from.into(), ids).await.map_err(|error| failed::<Delete>(&error))?;
                (Some(queued.id), failed::<Delete>)
            }
        };
        Ok(Pending { finished, id, failed, undo, standing })
    }

    /// Marks read the messages `ids` the window has shown as they were opened (Mark Messages as Read, by opening them):
    /// only those the store has unread at this moment, so a message read meanwhile, here or elsewhere, asks Proton
    /// nothing, and all of them in one request. Returns what was marked, with what waits for Proton's answer; none
    /// when nothing was unread, and then Proton is not asked.
    pub async fn read_as_opened(&self, ids: &[u64]) -> Result<Option<(Vec<u64>, Pending)>, MailError> {
        let tether = self.context().user_stash().connection();
        let mut unread = Vec::new();
        for &id in ids {
            let message = Message::load(LocalMessageId::from(id), &tether).await.map_err(sdk)?;
            if message.is_some_and(|message| !message.deleted && message.unread) && !unread.contains(&id) {
                unread.push(id);
            }
        }
        if unread.is_empty() {
            return Ok(None);
        }
        let pending = self.act(Act::Read, &unread).await?;
        Ok(Some((unread, pending)))
    }

    /// Does `act` to the threads `ids` ([`crate::threads::ThreadRow::id`]) as shown in the place `shown_in` (reading
    /// a thread reads what of it that place shows): returns once the store has the change, with what waits for
    /// Proton's answer.
    pub async fn act_on_threads(&self, act: Act, shown_in: u64, ids: &[u64]) -> Result<Pending, MailError> {
        // A thread shown in no place (0: a search's row, a message opened from outside a list) is read or unread in
        // All Mail: the SDK queues a read in place 0, then refuses it and puts it back, with no error until then
        // (ARCHITECTURE.md, "Using the SDK").
        let shown_in = if shown_in == 0 && matches!(act, Act::Read | Act::Unread) {
            tracing::warn!("a thread read or unread in no place: read in All Mail");
            self.all_mail().await?
        } else {
            shown_in
        };
        let queue = self.context().action_queue();
        let finished = Finished::new(self.context());
        let raw_ids = ids.to_vec();
        let ids: Vec<LocalConversationId> = ids.iter().map(|&id| LocalConversationId::from(id)).collect();
        let mut undo = None;
        let mut standing = None;
        let (id, failed): (Option<ActionId>, Failed) = match act {
            Act::Read => {
                let queued = Conversation::action_mark_read(queue, shown_in.into(), ids)
                    .await
                    .map_err(|error| failed::<threads::MarkRead>(&error))?;
                (Some(queued.id), failed::<threads::MarkRead>)
            }
            Act::Unread => {
                let queued = Conversation::action_mark_unread(queue, shown_in.into(), ids)
                    .await
                    .map_err(|error| failed::<threads::MarkUnread>(&error))?;
                (Some(queued.id), failed::<threads::MarkUnread>)
            }
            Act::Star | Act::Unstar | Act::Label(_) | Act::Unlabel(_) => {
                let queued = match act {
                    Act::Star => Conversation::action_star(queue, ids).await,
                    Act::Unstar => Conversation::action_unstar(queue, ids).await,
                    Act::Label(place) => Conversation::action_apply_label(queue, place.into(), ids).await,
                    Act::Unlabel(place) => Conversation::action_remove_label(queue, place.into(), ids).await,
                    _ => unreachable!("only labels here"),
                }
                .map_err(|error| failed::<threads::LabelAs>(&error))?;
                (Some(queued.id), failed::<threads::LabelAs>)
            }
            Act::MoveTo(place) => {
                let tether = self.context().user_stash().connection();
                let moved = Conversation::action_move(&tether, queue, place.into(), ids).await.map_err(sdk)?;
                let id = match &moved {
                    Some(Undo::ConversationsMoveTo(moved)) => Some(moved.id),
                    _ => None,
                };
                undo = moved;
                standing = Some(Standing { conversations: true, ids: raw_ids.clone(), what: Left::In(place) });
                (id, failed::<threads::Move>)
            }
            Act::Delete { from } => {
                let queued = Conversation::action_delete(queue, from.into(), ids)
                    .await
                    .map_err(|error| failed::<threads::Delete>(&error))?;
                (Some(queued.id), failed::<threads::Delete>)
            }
        };
        Ok(Pending { finished, id, failed, undo, standing })
    }

    /// How many of the rows `ids` (conversations when `conversations`) have each label, from the store: a label on no
    /// row is left out. One read of the store, no request to Proton, as Go To and Label As… open: the store has a
    /// change of labels at once, while a list's rows may not show it.
    pub async fn label_counts(&self, conversations: bool, ids: &[u64]) -> Result<Vec<(u64, usize)>, MailError> {
        // The SDK's own readers refuse an empty list rather than answer that no row has a label.
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let tether = self.context().user_stash().connection();
        let listed = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let labels: Vec<Vec<u64>> = if conversations {
            Conversation::find(format!("WHERE deleted = 0 AND local_id IN ({listed})"), vec![], &tether)
                .await
                .map_err(sdk)?
                .into_iter()
                .map(|conversation| conversation.custom_labels.iter().map(|label| label.local_id.as_u64()).collect())
                .collect()
        } else {
            Message::find(format!("WHERE local_id IN ({listed})"), vec![], &tether)
                .await
                .map_err(sdk)?
                .into_iter()
                .map(|message| message.custom_labels.iter().map(|label| label.local_id.as_u64()).collect())
                .collect()
        };
        Ok(crate::goto::label_counts(labels.iter().map(Vec::as_slice)))
    }

    /// Labels the rows `ids` (conversations when `conversations`) listed in `shown_in` (0 for search results): adds each of
    /// `add` to every row and takes each of `remove` from every row, as one change that [`Pending::take_back`] takes
    /// back whole. Every other label stays as it is on each row: the SDK's `action_label_as` takes off every label it
    /// is not told to keep, so each label not changed here is passed as one to keep.
    pub async fn label_as(
        &self,
        conversations: bool,
        shown_in: u64,
        ids: &[u64],
        add: &[u64],
        remove: &[u64],
    ) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        let finished = Finished::new(self.context());
        let failed: Failed = if conversations { failed::<threads::LabelAs> } else { failed::<LabelAs> };
        if ids.is_empty() || (add.is_empty() && remove.is_empty()) {
            return Ok(Pending { finished, id: None, failed, undo: None, standing: None });
        }
        let tether = self.context().user_stash().connection();
        let every = Label::local_ids_by_kind(LabelType::Label, &tether).await.map_err(sdk)?;
        let selected: Vec<LocalLabelId> = add.iter().map(|&id| LocalLabelId::from(id)).collect();
        let kept: Vec<LocalLabelId> = every
            .into_iter()
            .filter(|label| !add.contains(&label.as_u64()) && !remove.contains(&label.as_u64()))
            .collect();
        let output = if conversations {
            let ids = ids.iter().map(|&id| LocalConversationId::from(id)).collect();
            Conversation::action_label_as(&tether, queue, shown_in.into(), ids, selected, kept, false).await
        } else {
            let ids = ids.iter().map(|&id| LocalMessageId::from(id)).collect();
            Message::action_label_as(&tether, queue, shown_in.into(), ids, selected, kept, false).await
        }
        .map_err(sdk)?;
        let id = output.undo.as_ref().map(Undo::action_id);
        let standing = Standing {
            conversations,
            ids: ids.to_vec(),
            what: Left::Labelled { add: add.to_vec(), remove: remove.to_vec() },
        };
        Ok(Pending { finished, id, failed, undo: output.undo, standing: Some(standing) })
    }

    /// The unread mail in the place `place`, from the store: one read, no request to Proton.
    pub async fn unread_in(&self, place: u64) -> Result<PlaceUnread, MailError> {
        let tether = self.context().user_stash().connection();
        let unread = Message::find(
            format!(
                "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                 WHERE message_labels.local_label_id = {place} AND messages.deleted = 0 AND messages.unread = 1"
            ),
            vec![],
            &tether,
        )
        .await
        .map_err(sdk)?;
        let mut conversations: Vec<u64> =
            unread.iter().filter_map(|message| message.local_conversation_id.map(|id| id.as_u64())).collect();
        conversations.sort_unstable();
        conversations.dedup();
        Ok(PlaceUnread { messages: unread.iter().map(|message| message.id().as_u64()).collect(), conversations: conversations.len() })
    }

    /// Marks every unread message in the place `place` read, as one change: the SDK sends messages 150 to a request
    /// where it sends a conversation to each (ARCHITECTURE.md, "Using the SDK"), so a place of many unread
    /// conversations is a few requests, not as many as there are conversations. Gives what was unread, which
    /// [`Act::Unread`] sets again for the window's Undo.
    pub async fn mark_place_read(&self, place: u64) -> Result<(PlaceUnread, Pending), MailError> {
        let unread = self.unread_in(place).await?;
        let pending = self.act(Act::Read, &unread.messages).await?;
        Ok((unread, pending))
    }

    /// How many messages the store counts in the place `place` (its counter, which Proton's events keep).
    pub async fn messages_in(&self, place: u64) -> Result<u64, MailError> {
        let tether = self.context().user_stash().connection();
        let counter = MessageCounter::load(LocalLabelId::from(place), &tether).await.map_err(sdk)?;
        Ok(counter.map_or(0, |counter| counter.total))
    }

    /// Deletes every message in the place `place` for good (Empty Trash, Empty Spam): one request, the SDK's
    /// `DeleteAllMessagesInLabel`. The store is emptied at once; Proton's answer is waited for through the `Pending`.
    /// A place already being emptied is left to the first, and the change that comes back is done already.
    pub async fn empty_place(&self, place: u64) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        let finished = Finished::new(self.context());
        let tether = self.context().user_stash().connection();
        let queued = Message::action_delete_all_in_label(queue, place.into(), &tether)
            .await
            .map_err(|error| failed::<DeleteAllMessagesInLabel>(&error))?;
        Ok(match queued {
            Some(queued) => Pending::new(finished, queued.id, failed::<DeleteAllMessagesInLabel>),
            None => Pending::none(finished, failed::<DeleteAllMessagesInLabel>),
        })
    }

    /// Takes a move or a change of labels back: cancelled if Proton has not got it yet, moved back (and unread again,
    /// as it was) or labelled as before otherwise. Returns once the store has it.
    pub async fn take_back(&self, take_back: TakeBack) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        take_back.undo.undo(self.context().action_queue(), &mut tether).await.map_err(sdk)
    }

    /// Whether `take_back` can still be done, from the store alone (no request): the rows must still be where the
    /// change left them. A move Proton has is undone as labels from the time of the move, whatever happened since, so
    /// a conversation moved to Trash elsewhere after being archived here would come back to the Inbox; this says it
    /// would, and nothing is undone then (R12). Every row is looked at: nothing is half done.
    pub async fn undoable(&self, take_back: &TakeBack) -> Result<(), NotUndone> {
        // A read of the store that failed says nothing: the SDK is left to say its own words, as before.
        let Ok(held) = self.labels_held(take_back.standing.conversations, &take_back.standing.ids).await else {
            return Ok(());
        };
        take_back.standing.verdict(&held)
    }

    /// Whether `ids` are all still in `place`, from the store alone (no request): the check of an undo that is not a
    /// move of the SDK's own (Unsnooze after a Snooze), by the same rule as [`Self::undoable`]. A row deleted is said
    /// first, then one moved elsewhere.
    pub async fn still_in(&self, conversations: bool, ids: &[u64], place: u64) -> Result<(), NotUndone> {
        let Ok(held) = self.labels_held(conversations, ids).await else {
            return Ok(());
        };
        Standing { conversations, ids: ids.to_vec(), what: Left::In(place) }.verdict(&held)
    }

    /// The rows of `ids` the store still has (not deleted), of those given: for a window to say which rows an undo of
    /// a mark can still reach. One read of the store.
    pub async fn existing(&self, conversations: bool, ids: &[u64]) -> Result<Vec<u64>, MailError> {
        let held = self.labels_held(conversations, ids).await?;
        Ok(ids.iter().copied().filter(|id| held.contains_key(id)).collect())
    }

    /// The labels (system, folders and labels) each of `ids` has in the store, by row; a row the store lacks or has
    /// deleted is not in the map. One query of plain columns, no request to Proton.
    async fn labels_held(&self, conversations: bool, ids: &[u64]) -> Result<HashMap<u64, HashSet<u64>>, MailError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let tether = self.context().user_stash().connection();
        let listed = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let query = if conversations {
            format!(
                "SELECT conversations.local_id || ',' || ifnull(conversation_labels.local_label_id, 0) \
                 FROM conversations LEFT JOIN conversation_labels \
                 ON conversations.local_id = conversation_labels.local_conversation_id AND conversation_labels.deleted = 0 \
                 WHERE conversations.deleted = 0 AND conversations.local_id IN ({listed})"
            )
        } else {
            format!(
                "SELECT messages.local_id || ',' || ifnull(message_labels.local_label_id, 0) \
                 FROM messages LEFT JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                 WHERE messages.deleted = 0 AND messages.local_id IN ({listed})"
            )
        };
        let lines: Vec<String> = tether.query_values(query, Vec::new()).await.map_err(sdk)?;
        let mut held: HashMap<u64, HashSet<u64>> = HashMap::new();
        for line in lines {
            if let Some((row, label)) = line.split_once(',')
                && let (Ok(row), Ok(label)) = (row.parse::<u64>(), label.parse::<u64>())
            {
                held.entry(row).or_default().insert(label);
            }
        }
        Ok(held)
    }
}

/// A folder a thread is kept in: a system folder or one of the person's own (never All Mail, Starred or a label).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: u64,
    pub name: String,
    pub kind: crate::places::Kind,
}

/// The folders of `places` that are among the labels `held`, in the order the sidebar lists them.
pub fn folders_among(places: &crate::places::Places, held: &HashSet<u64>) -> Vec<Kept> {
    use crate::places::{Kind, Place};
    fn walk(into: &mut Vec<Kept>, places: &[Place], held: &HashSet<u64>) {
        for place in places {
            let folder = !matches!(place.kind, Kind::AllMail | Kind::Starred | Kind::OtherSystem | Kind::Label);
            // A system folder has one name however many of Proton's labels stand for it (Drafts and All Drafts).
            let again = into.iter().any(|kept| kept.kind == place.kind && place.kind != Kind::Folder);
            if folder && !again && held.contains(&place.id) {
                into.push(Kept { id: place.id, name: place.name.clone(), kind: place.kind });
            }
            walk(into, &place.children, held);
        }
    }
    let mut kept = Vec::new();
    walk(&mut kept, &places.system, held);
    walk(&mut kept, &places.folders, held);
    kept
}

/// What a window showing one conversation or message says when it has been moved elsewhere: "This conversation is now
/// in Archive." for the folders it is in now that it was not in `before`; none while it is where it was.
pub fn moved_words(conversation: bool, before: &[Kept], now: &[Kept]) -> Option<String> {
    let new: Vec<&str> = now.iter().filter(|kept| !before.iter().any(|was| was.id == kept.id)).map(|kept| kept.name.as_str()).collect();
    let (last, rest) = new.split_last()?;
    let places = if rest.is_empty() { (*last).to_owned() } else { format!("{} and {last}", rest.join(", ")) };
    Some(format!("This {} is now in {places}.", if conversation { "conversation" } else { "message" }))
}

impl OpenAccount {
    /// The folders the conversation or message `id` is kept in, from the store alone (no request); none when the store
    /// has deleted it or lacks it. A window showing it says where it went when the person, or another device, moves it.
    pub async fn kept_in(&self, conversations: bool, id: u64) -> Result<Option<Vec<Kept>>, MailError> {
        let held = self.labels_held(conversations, &[id]).await?;
        let Some(held) = held.get(&id) else { return Ok(None) };
        let places = self.places().await?;
        Ok(Some(folders_among(&places, held)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(rows: &[(u64, &[u64])]) -> HashMap<u64, HashSet<u64>> {
        rows.iter().map(|(id, labels)| (*id, labels.iter().copied().collect())).collect()
    }

    fn moved(ids: &[u64], to: u64) -> Standing {
        Standing { conversations: true, ids: ids.to_vec(), what: Left::In(to) }
    }

    #[test]
    fn a_change_is_undone_for_ten_minutes() {
        assert!(!undo_expired(Duration::from_secs(9 * 60 + 59)));
        assert!(undo_expired(Duration::from_secs(10 * 60)));
    }

    #[test]
    fn a_move_is_undone_only_while_its_rows_are_where_it_put_them() {
        let archive = 6;
        assert_eq!(moved(&[1, 2], archive).verdict(&held(&[(1, &[archive, 5]), (2, &[archive])])), Ok(()));
        assert_eq!(
            moved(&[1, 2], archive).verdict(&held(&[(1, &[archive]), (2, &[3])])),
            Err(NotUndone::Moved),
            "one of two moved on: none is undone, not half"
        );
        assert_eq!(moved(&[1, 2], archive).verdict(&held(&[(1, &[archive])])), Err(NotUndone::Deleted), "one is gone");
        assert_eq!(moved(&[1], archive).verdict(&held(&[])), Err(NotUndone::Deleted));
    }

    #[test]
    fn labels_are_undone_only_while_they_stand_as_the_change_left_them() {
        let change = Standing { conversations: false, ids: vec![1, 2], what: Left::Labelled { add: vec![20], remove: vec![21] } };
        assert_eq!(change.verdict(&held(&[(1, &[20, 4]), (2, &[20])])), Ok(()));
        assert_eq!(change.verdict(&held(&[(1, &[20]), (2, &[4])])), Err(NotUndone::Relabelled), "the label was taken off elsewhere");
        assert_eq!(change.verdict(&held(&[(1, &[20]), (2, &[20, 21])])), Err(NotUndone::Relabelled), "the removed one is back");
    }

    #[test]
    fn a_window_says_where_a_thing_went_and_nothing_while_it_stays() {
        use crate::places::{Kind, Place, Places};
        let place = |id, name: &str, kind| Place { id, name: name.to_owned(), kind, color: None, count: 0, children: Vec::new() };
        let places = Places {
            system: vec![place(0, "Inbox", Kind::Inbox), place(5, "All Mail", Kind::AllMail), place(6, "Archive", Kind::Archive), place(10, "Starred", Kind::Starred)],
            folders: vec![Place { children: vec![place(31, "Receipts", Kind::Folder)], ..place(30, "Home", Kind::Folder) }],
            labels: vec![place(40, "Travel", Kind::Label)],
            ..Places::default()
        };
        let set = |ids: &[u64]| ids.iter().copied().collect::<HashSet<u64>>();
        let inbox = folders_among(&places, &set(&[0, 5, 10, 40]));
        assert_eq!(inbox.iter().map(|kept| kept.name.as_str()).collect::<Vec<_>>(), ["Inbox"], "no All Mail, Starred or label");
        assert_eq!(moved_words(true, &inbox, &inbox), None, "where it was");
        let archived = folders_among(&places, &set(&[6, 5]));
        assert_eq!(moved_words(true, &inbox, &archived).as_deref(), Some("This conversation is now in Archive."));
        assert_eq!(moved_words(false, &inbox, &archived).as_deref(), Some("This message is now in Archive."));
        let nested = folders_among(&places, &set(&[31, 30]));
        assert_eq!(moved_words(true, &inbox, &nested).as_deref(), Some("This conversation is now in Home and Receipts."));
        assert_eq!(moved_words(true, &inbox, &[]), None, "in no folder: nothing to name");
    }

    #[test]
    fn the_reasons_are_said_in_words() {
        assert_eq!(NotUndone::Moved.why(false), "was moved elsewhere since");
        assert_eq!(NotUndone::Deleted.why(true), "were deleted since");
        assert_eq!(NotUndone::Relabelled.why(true), "had their labels changed elsewhere since");
    }
}
