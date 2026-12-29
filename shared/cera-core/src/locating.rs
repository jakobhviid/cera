//! Where a message is, from the store: the place it is in, and the row a list of that place shows it as. A message
//! opened from outside a list (a notification, Go To, Show Invitation in Mail, a search) is read in the place it is
//! in, so marking it read names a real place: the SDK refuses a conversation's read in no place (ARCHITECTURE.md,
//! "Using the SDK"). Asks Proton nothing.

use mail_common::datatypes::{LocalMessageId, SystemLabelId as _};
use mail_common::models::Message;
use mail_core_api::services::proton::LabelId;
use mail_core_common::models::{Label, ModelIdExtension as _};
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// A message's place and its row there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Located {
    /// The folder the message is in (the Inbox, a folder of the person's, Archive, Sent…); All Mail for one in none.
    pub place: u64,
    /// The row a list of the place shows it as: its conversation's ID where the account reads conversations, else its
    /// own.
    pub row: u64,
    /// The row is a conversation.
    pub conversation: bool,
}

impl OpenAccount {
    /// Where the message `message` is, from the store; none once it is gone.
    pub async fn locate(&self, message: u64) -> Result<Option<Located>, MailError> {
        let Some(found) = self.stored_message(message).await? else { return Ok(None) };
        let place = match found.location.as_ref() {
            Some(location) => location.local_id().as_u64(),
            None => self.all_mail().await?,
        };
        let conversations = self.lists_conversations(place).await?;
        let thread = found.local_conversation_id.map(|thread| thread.as_u64()).filter(|_| conversations);
        Ok(Some(match thread {
            Some(thread) => Located { place, row: thread, conversation: true },
            None => Located { place, row: message, conversation: false },
        }))
    }

    /// The place to read the row `id` in when it was opened from no place: a message's folder, and for a conversation
    /// (or a message the store no longer has), All Mail, where all of it is.
    pub async fn place_of(&self, id: u64, conversation: bool) -> Result<u64, MailError> {
        if !conversation && let Some(located) = self.locate(id).await? {
            return Ok(located.place);
        }
        self.all_mail().await
    }

    /// All Mail's local ID.
    pub(crate) async fn all_mail(&self) -> Result<u64, MailError> {
        let tether = self.context().user_stash().connection();
        let label = Label::find_by_remote_id(LabelId::all_mail(), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the account has no All Mail".to_owned()))?;
        Ok(label.id().as_u64())
    }

    async fn stored_message(&self, id: u64) -> Result<Option<Message>, MailError> {
        let tether = self.context().user_stash().connection();
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalMessageId::from(id))];
        let found = Message::find("WHERE messages.local_id = ? AND messages.deleted = 0", params, &tether).await.map_err(sdk)?;
        Ok(found.into_iter().next())
    }
}
