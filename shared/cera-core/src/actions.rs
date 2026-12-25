//! What the person does to messages: read and unread, star, move, label, delete. The SDK applies each to its store at
//! once, so the lists change before Proton answers, and sends it to Proton from its queue, trying again while offline.

use std::error::Error;
use std::time::Duration;

use mail_action_queue::action::{Action, ActionId};
use mail_action_queue::observers::ActionAwaiter;
use mail_action_queue::queue::BroadcastMessage;
use mail_common::actions::Undo;
use mail_common::actions::messages::{Delete, LabelAs, Move, Read, Unread};
use mail_common::datatypes::LocalMessageId;
use mail_common::models::Message;
use mail_stash::UserDb;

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

type Failed = fn(&(dyn Error + 'static)) -> MailError;

fn failed<T>(error: &(dyn Error + 'static)) -> MailError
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
}

impl Pending {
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
                let undo = Message::action_move(&tether, queue, place.into(), ids).await.map_err(sdk)?;
                let id = match undo {
                    Some(Undo::MessagesMoveTo(moved)) => Some(moved.id),
                    // Nothing to move (all there already), or a category's move, which the SDK makes per thread.
                    _ => None,
                };
                (id, failed::<Move>)
            }
            Act::Delete { from } => {
                let queued =
                    Message::action_delete(queue, from.into(), ids).await.map_err(|error| failed::<Delete>(&error))?;
                (Some(queued.id), failed::<Delete>)
            }
        };
        Ok(Pending { finished, id, failed })
    }
}
