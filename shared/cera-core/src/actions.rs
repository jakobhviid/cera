//! What the person does to messages: read and unread, star, move, label, delete. The SDK applies each to its store at
//! once, so the lists change before Proton answers, and sends it to Proton from its queue, trying again while offline.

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
}

/// What takes a move or a change of labels back ([`OpenAccount::take_back`]), for the window's Undo.
pub struct TakeBack(Undo);

impl Pending {
    /// A change queued as `id`, its end heard by `finished` (made before it was queued).
    pub(crate) fn new(finished: Finished, id: ActionId, failed: Failed) -> Self {
        Self { finished, id: Some(id), failed, undo: None }
    }

    /// A change that needed nothing done: done already.
    pub(crate) fn none(finished: Finished, failed: Failed) -> Self {
        Self { finished, id: None, failed, undo: None }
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
        self.undo.take().map(TakeBack)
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
        let ids: Vec<LocalMessageId> = ids.iter().map(|&id| LocalMessageId::from(id)).collect();
        let mut undo = None;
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
                (id, failed::<Move>)
            }
            Act::Delete { from } => {
                let queued =
                    Message::action_delete(queue, from.into(), ids).await.map_err(|error| failed::<Delete>(&error))?;
                (Some(queued.id), failed::<Delete>)
            }
        };
        Ok(Pending { finished, id, failed, undo })
    }

    /// Does `act` to the threads `ids` ([`crate::threads::ThreadRow::id`]) as shown in the place `shown_in` (reading
    /// a thread reads what of it that place shows): returns once the store has the change, with what waits for
    /// Proton's answer.
    pub async fn act_on_threads(&self, act: Act, shown_in: u64, ids: &[u64]) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        let finished = Finished::new(self.context());
        let ids: Vec<LocalConversationId> = ids.iter().map(|&id| LocalConversationId::from(id)).collect();
        let mut undo = None;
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
                (id, failed::<threads::Move>)
            }
            Act::Delete { from } => {
                let queued = Conversation::action_delete(queue, from.into(), ids)
                    .await
                    .map_err(|error| failed::<threads::Delete>(&error))?;
                (Some(queued.id), failed::<threads::Delete>)
            }
        };
        Ok(Pending { finished, id, failed, undo })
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
            return Ok(Pending { finished, id: None, failed, undo: None });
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
        Ok(Pending { finished, id, failed, undo: output.undo })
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
        take_back.0.undo(self.context().action_queue(), &mut tether).await.map_err(sdk)
    }
}
