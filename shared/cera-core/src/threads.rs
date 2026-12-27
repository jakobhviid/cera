//! An open account's conversations (threads), as the SDK keeps them: the inbox's threads through its conversation
//! scroller, one thread's messages fetched and read, and a reply that stays in the thread (ARCHITECTURE.md, "Mail").

use std::sync::Arc;
use std::time::Duration;

use mail_common::datatypes::{
    ContextualConversation, ConversationViewOptions, LocalConversationId, LocalMessageId, SystemLabelId,
};
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::{Draft, ReplyMode};
use mail_common::MailScroller;
use mail_core_api::services::proton::LabelId;
use mail_core_common::models::{Label, ModelIdExtension as _};
use mail_stash::orm::Model as _;

use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, Sent, row, sdk, send_and_wait};

/// One thread in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRow {
    /// The SDK's local ID, for [`OpenAccount::thread`].
    pub id: u64,
    pub subject: String,
    /// Who wrote in it, by address, in Proton's order.
    pub senders: Vec<String>,
    pub messages: u64,
    pub unread: u64,
    /// Seconds since the Unix epoch, of the newest message.
    pub time: u64,
}

impl OpenAccount {
    /// The newest threads in the inbox, at most `count`.
    pub async fn threads(&self, count: usize, wait: Duration) -> Result<Vec<ThreadRow>, MailError> {
        let label = self.label(LabelId::inbox()).await?;
        self.threads_in(label.as_u64(), count, wait).await
    }

    /// The newest threads in the place `place` (its local ID, as [`OpenAccount::places`] gives it), at most `count`,
    /// as Proton's conversation mode lists them.
    pub async fn threads_in(&self, place: u64, count: usize, wait: Duration) -> Result<Vec<ThreadRow>, MailError> {
        let context = self.context();
        let (scroller, handle) =
            MailScroller::conversations(Arc::downgrade(context), place.into(), count, None).await.map_err(sdk)?;
        let threads = crate::scroll::first_rows(&scroller, &handle, count, wait).await?;
        // Dropping the scroller, on every path, ends its worker.
        drop(scroller);
        Ok(threads.into_iter().take(count).map(thread_row).collect())
    }

    /// One thread's messages, oldest first, fetched from Proton when the SDK has not got them all. Seen from All
    /// Mail, so the account's own replies are in it.
    pub async fn thread(&self, id: u64) -> Result<Vec<MessageRow>, MailError> {
        let mut messages: Vec<MessageRow> = self.thread_messages(id).await?.into_iter().map(row).collect();
        messages.sort_by_key(|message| message.time);
        Ok(messages)
    }

    /// The draft in the thread `id`, the newest if it holds several: what opens in the composer from a row of Drafts,
    /// since in Proton's conversation mode a draft's thread holds the messages it answers too.
    pub async fn draft_in(&self, id: u64) -> Result<Option<u64>, MailError> {
        let drafts = self.thread_messages(id).await?.into_iter().filter(mail_common::models::Message::is_draft);
        Ok(drafts.max_by_key(|message| message.time.as_u64()).and_then(|message| message.local_id).map(|id| id.as_u64()))
    }

    async fn thread_messages(&self, id: u64) -> Result<Vec<mail_common::models::Message>, MailError> {
        let context = self.context();
        let label = self.label(LabelId::all_mail()).await?;
        let opened = ContextualConversation::open_conversation_and_messages(
            context.network_monitor_service(),
            LocalConversationId::from(id),
            label,
            ConversationViewOptions::All,
            context.user_stash(),
            context.session(),
            context.action_queue(),
            context.search_service(),
        )
        .await
        .map_err(sdk)?
        .ok_or_else(|| MailError::Sdk(format!("no thread {id}")))?;
        Ok(opened.messages)
    }

    /// Replies to the sender of one message, `body` plain text (a paragraph per line), above the quoted original the SDK puts in, and waits until Proton has
    /// it. The reply joins the message's thread.
    pub async fn reply(&self, message_id: u64, body: &str, wait: Duration) -> Result<Sent, MailError> {
        let context = self.context();
        let results = DraftSendResultWatcher::new(context.user_stash().clone(), DraftSendResultWatcherMode::SentOnly)
            .await
            .map_err(sdk)?;
        let draft = Draft::reply(context, LocalMessageId::from(message_id), ReplyMode::Sender, false)
            .await
            .map_err(sdk)?;
        let quoted = draft.body().await.map_err(sdk)?;
        let mine = crate::drafts::written(&draft, &crate::composer::Document::from_text(body)).await?;
        let separator = if crate::drafts::writes_plain(&draft).await? { "\n\n" } else { "" };
        draft.set_body(format!("{mine}{separator}{quoted}")).await.map_err(sdk)?;
        send_and_wait(draft, results, wait).await
    }

    /// The local ID of a system label, from the SDK's cache.
    async fn label(&self, id: LabelId) -> Result<mail_core_common::datatypes::LocalLabelId, MailError> {
        let tether = self.context().user_stash().connection();
        let label = Label::find_by_remote_id(id.clone(), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("the account has no {id} label")))?;
        Ok(label.id())
    }
}

fn thread_row(thread: ContextualConversation) -> ThreadRow {
    ThreadRow {
        id: thread.local_id.as_u64(),
        subject: thread.subject,
        senders: thread.senders.value.into_iter().map(|sender| sender.address.as_clear_text_str().to_owned()).collect(),
        messages: thread.num_messages,
        unread: thread.num_unread,
        time: thread.time.as_u64(),
    }
}
