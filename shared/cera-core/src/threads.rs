//! An open account's conversations (threads), as the SDK keeps them: the inbox's threads through its conversation
//! scroller, one thread's messages fetched and read, and a reply that stays in the thread (ARCHITECTURE.md, "Mail").

use std::sync::Arc;
use std::time::Duration;

use mail_common::datatypes::{
    ContextualConversation, ConversationViewOptions, LocalConversationId, LocalMessageId, SystemLabelId,
};
use mail_common::models::{Conversation, Message};
use mail_stash::params;
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::{Draft, ReplyMode};
use mail_common::MailScroller;
use mail_core_api::services::proton::LabelId;
use mail_core_common::models::{Label, ModelIdExtension as _};
use mail_stash::orm::Model as _;

use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, Sent, row, sdk, send_and_wait};
use crate::problem::Problem;

/// A thread as the store has it ([`OpenAccount::stored_thread`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stored {
    /// Its messages, oldest first; a conversation of which the store has none yet gives none.
    Messages(Vec<MessageRow>),
    /// Deleted: the store has marked it so or has none.
    Gone,
}

/// Rings when the store's conversations or messages change ([`OpenAccount::watch_threads`]).
pub struct ThreadsChanged(mail_stash::stash::WatcherHandle);

impl ThreadsChanged {
    /// Waits for the next change, and for a burst of them to end; false once the store has hung up, which ends the
    /// watch.
    pub async fn next(&mut self) -> bool {
        if self.0.receiver.recv_async().await.is_err() {
            return false;
        }
        // A burst of writes (an event brings several) makes one ring.
        tokio::time::sleep(Duration::from_millis(150)).await;
        while self.0.receiver.try_recv().is_ok() {}
        true
    }
}

/// What a pane showing a thread does when the store's rows for it change, in place (DESIGN.md, "The conversation").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    /// Messages no longer in the thread: their cards go.
    pub removed: Vec<u64>,
    /// Messages new in it, oldest first: each goes at the newest end, folded.
    pub added: Vec<MessageRow>,
    /// Messages shown whose row changed (read, starred): their cards' marks change, nothing else moves.
    pub changed: Vec<MessageRow>,
}

impl Update {
    /// Whether the pane is as the store has it.
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty() && self.changed.is_empty()
    }
}

/// The change from what a pane `shown` (each message's row as the pane last had it) to the thread's `stored` rows,
/// oldest first. A draft being written inline (`writing`: the inline replies' drafts) is never shown as a message, and
/// a draft the pane did not show is not added: it is the person's own reply saving, in this window or another.
pub fn update(shown: &[MessageRow], stored: &[MessageRow], writing: &[u64]) -> Update {
    let wanted = |message: &&MessageRow| !writing.contains(&message.id);
    let kept = |id: u64| shown.iter().find(|message| message.id == id);
    Update {
        removed: shown.iter().filter(|message| !stored.iter().any(|now| now.id == message.id) || writing.contains(&message.id)).map(|message| message.id).collect(),
        added: stored.iter().filter(wanted).filter(|message| kept(message.id).is_none() && !message.draft).cloned().collect(),
        changed: stored.iter().filter(wanted).filter(|message| kept(message.id).is_some_and(|before| before != *message)).cloned().collect(),
    }
}

/// How many unread messages open with the newest when a conversation opens; the others stay folded, one click away.
pub const UNREAD_OPENED: usize = 4;

/// Which messages of a conversation open when it does (DESIGN.md, "The conversation"): the newest, and the newest
/// unread ones up to [`UNREAD_OPENED`] more. Every open message is a body fetched (a request where the SDK has not kept
/// it) and a web view, so a mailing-list thread of sixty unread messages does not open sixty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstOpen {
    /// The messages to open, oldest first.
    pub open: Vec<u64>,
    /// The unread messages left folded, oldest first: "N more unread messages" opens them.
    pub folded_unread: Vec<u64>,
}

/// The messages of a thread `oldest_first` that open at first.
pub fn first_open(oldest_first: &[MessageRow]) -> FirstOpen {
    let Some(newest) = oldest_first.last() else { return FirstOpen::default() };
    let mut room = UNREAD_OPENED;
    let mut taken = vec![newest.id];
    let mut folded = Vec::new();
    for message in oldest_first[..oldest_first.len() - 1].iter().rev().filter(|message| message.unread) {
        if room > 0 {
            room -= 1;
            taken.push(message.id);
        } else {
            folded.push(message.id);
        }
    }
    taken.reverse();
    folded.reverse();
    FirstOpen { open: taken, folded_unread: folded }
}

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
    ///
    /// A thread Proton no longer has, or has with no message in it, is [`MailError::Gone`], never an ID.
    ///
    /// Known offline, Proton is not asked (a request out of reach takes seconds to fail): the thread is what the
    /// store has of it, or [`Problem::Offline`] when the store has none of its messages yet.
    pub async fn thread(&self, id: u64) -> Result<Vec<MessageRow>, MailError> {
        if self.known_offline() {
            return match self.stored_thread(id, true).await? {
                Stored::Messages(messages) if !messages.is_empty() => Ok(messages),
                Stored::Gone => Err(MailError::Gone),
                Stored::Messages(_) => Err(MailError::Proton(Problem::Offline)),
            };
        }
        let mut messages: Vec<MessageRow> = self.thread_messages(id).await?.into_iter().map(row).collect();
        if messages.is_empty() {
            return Err(MailError::Gone);
        }
        messages.sort_by_key(|message| message.time);
        Ok(messages)
    }

    /// The thread `id` (a conversation's, or with `conversation` false one message's) as the store has it, oldest
    /// first: a read of the store that asks Proton nothing, however often it is made, for a pane that follows its
    /// thread when the store rings ([`OpenAccount::watch_threads`]). A conversation the store has marked deleted or
    /// not got, and a message likewise, is [`Stored::Gone`]; one the store has with no message yet (not opened, so not
    /// fetched) is [`Stored::Messages`] with none, which a pane takes as nothing to change.
    pub async fn stored_thread(&self, id: u64, conversation: bool) -> Result<Stored, MailError> {
        let tether = self.context().user_stash().connection();
        if !conversation {
            let message = Message::load(LocalMessageId::from(id), &tether).await.map_err(sdk)?;
            return Ok(match message {
                Some(message) if !message.deleted => Stored::Messages(vec![row(message)]),
                _ => Stored::Gone,
            });
        }
        let id = LocalConversationId::from(id);
        let live = Conversation::find_first("WHERE local_id = ? AND deleted = 0", params![id], &tether).await.map_err(sdk)?;
        if live.is_none() {
            return Ok(Stored::Gone);
        }
        let messages = Message::in_conversation(id, ConversationViewOptions::All, &tether).await.map_err(sdk)?;
        let mut rows: Vec<MessageRow> = messages.into_iter().map(row).collect();
        rows.sort_by_key(|message| message.time);
        Ok(Stored::Messages(rows))
    }

    /// Watches the account's conversations and messages in the store, which Proton's events, Cera's own actions and
    /// the SDK's fetches all write to: a pane showing a thread reads [`OpenAccount::stored_thread`] when it rings. It
    /// asks Proton nothing.
    pub async fn watch_threads(&self) -> Result<ThreadsChanged, MailError> {
        let watch = ContextualConversation::watch(self.context().user_stash()).await.map_err(sdk)?;
        Ok(ThreadsChanged(watch))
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
        .ok_or(MailError::Gone)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: u64, unread: bool) -> MessageRow {
        MessageRow {
            id,
            conversation: false,
            from: "anna@example.com".into(),
            from_name: String::new(),
            to: String::new(),
            subject: "Hello".into(),
            time: id,
            unread,
            messages: 1,
            starred: false,
            attachments: false,
            size: 0,
            draft: false,
            recipients: Vec::new(),
        }
    }

    /// A short thread opens as it always did: the newest, and each unread one.
    #[test]
    fn a_short_thread_opens_its_newest_and_its_unread_ones() {
        let thread = [message(1, false), message(2, true), message(3, false), message(4, true), message(5, false)];
        assert_eq!(first_open(&thread), FirstOpen { open: vec![2, 4, 5], folded_unread: vec![] });
        assert_eq!(first_open(&[]), FirstOpen::default());
        assert_eq!(first_open(&[message(1, true)]), FirstOpen { open: vec![1], folded_unread: vec![] });
    }

    /// A long thread of unread messages opens the newest and the four newest unread before it; the rest stay folded.
    #[test]
    fn a_long_thread_opens_five_at_most_and_folds_the_unread_rest() {
        let thread: Vec<MessageRow> = (1..=30).map(|id| message(id, id > 5)).collect();
        let first = first_open(&thread);
        assert_eq!(first.open, [26, 27, 28, 29, 30]);
        assert_eq!(first.folded_unread, (6..=25).collect::<Vec<u64>>());
        // The newest opens even when it is read, with the four newest unread ones.
        let mut thread = thread;
        thread[29].unread = false;
        let first = first_open(&thread);
        assert_eq!(first.open, [26, 27, 28, 29, 30]);
        assert_eq!(first.folded_unread.len(), 20);
    }
}
