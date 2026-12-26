//! What the person does to messages: read and unread, star, move, label, delete. The SDK applies each to its store at
//! once, so the lists change before Proton answers, and sends it to Proton from its queue, trying again while offline.

use std::error::Error;
use std::time::Duration;

use mail_action_queue::action::{Action, ActionId};
use mail_action_queue::observers::ActionAwaiter;
use mail_action_queue::queue::BroadcastMessage;
use mail_common::actions::Undo;
use mail_common::actions::conversations as threads;
use mail_common::actions::messages::{Delete, LabelAs, Move, Read, Unread};
use mail_common::datatypes::{LocalConversationId, LocalMessageId};
use mail_common::models::{Conversation, Message};
use mail_core_common::datatypes::{LabelType, LocalLabelId};
use mail_core_common::models::Label;
use mail_stash::UserDb;

use crate::core::OpenAccount;
use crate::mail::{MailError, action_error, classify, sdk};
use crate::pickers::Check;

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

/// A change made in the store and on its way to Proton.
pub struct Pending {
    finished: ActionAwaiter,
    id: Option<ActionId>,
    failed: Failed,
    undo: Option<Undo>,
}

/// What takes a move or a change of labels back ([`OpenAccount::take_back`]), for the window's Undo.
pub struct TakeBack(Undo);

impl Pending {
    /// A change queued as `id`, its end heard by `finished` (made before it was queued).
    pub(crate) fn new(finished: ActionAwaiter, id: ActionId, failed: Failed) -> Self {
        Self { finished, id: Some(id), failed, undo: None }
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

impl OpenAccount {
    /// Does `act` to the messages `ids` ([`crate::mail::MessageRow::id`]): returns once the store has the change,
    /// with what waits for Proton's answer.
    pub async fn act(&self, act: Act, ids: &[u64]) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        // Listening before the action is queued, so its end cannot be missed.
        let finished = ActionAwaiter::new(queue);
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
        let finished = ActionAwaiter::new(queue);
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

    /// Each label's state over the rows `ids` (conversations when `conversations`), from the store: a label on no row is
    /// left out.
    pub async fn label_checks(&self, conversations: bool, ids: &[u64]) -> Result<Vec<(u64, Check)>, MailError> {
        // The SDK refuses an empty list rather than answering that no row has a label.
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let tether = self.context().user_stash().connection();
        let actions = if conversations {
            let ids = ids.iter().map(|&id| LocalConversationId::from(id)).collect();
            Conversation::available_label_as_actions(ids, &tether).await.map_err(sdk)?
        } else {
            let ids = ids.iter().map(|&id| LocalMessageId::from(id)).collect();
            Message::available_label_as_actions(ids, &tether).await.map_err(sdk)?
        };
        Ok(actions
            .into_iter()
            .filter_map(|action| {
                let check = match action.is_selected {
                    Some(true) => Check::All,
                    Some(false) => return None,
                    None => Check::Some,
                };
                Some((action.label_id.as_u64(), check))
            })
            .collect())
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
        let finished = ActionAwaiter::new(queue);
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

    /// Takes a move or a change of labels back: cancelled if Proton has not got it yet, moved back (and unread again,
    /// as it was) or labelled as before otherwise. Returns once the store has it.
    pub async fn take_back(&self, take_back: TakeBack) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        take_back.0.undo(self.context().action_queue(), &mut tether).await.map_err(sdk)
    }
}
