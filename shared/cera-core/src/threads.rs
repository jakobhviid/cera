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

/// Where a conversation's pane is shown, for which of its messages it shows ([`in_place`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// From Trash: its messages in Trash.
    InTrash,
    /// From any other place: its messages not in Trash.
    Elsewhere,
    /// From All Mail, a search's result, or alone: every message.
    Whole,
}

/// The messages of a conversation `rows` that its pane shows where it is `seen` (DESIGN.md, "The conversation"), as
/// Proton's web app shows them (`ConversationView.tsx`: in Trash those in Trash, elsewhere the others, All Mail and a
/// search's results all), with how many are left out; `all` shows them all (the line's Show Messages), still saying
/// how many would be. A conversation with none to show where it is seen shows them all, none left out.
pub fn in_place(rows: Vec<MessageRow>, seen: Seen, all: bool) -> (Vec<MessageRow>, usize) {
    let in_trash = match seen {
        Seen::InTrash => true,
        Seen::Elsewhere => false,
        Seen::Whole => return (rows, 0),
    };
    let left_out = rows.iter().filter(|row| row.trashed != in_trash).count();
    if left_out == 0 || left_out == rows.len() {
        return (rows, 0);
    }
    if all {
        return (rows, left_out);
    }
    (rows.into_iter().filter(|row| row.trashed == in_trash).collect(), left_out)
}

/// How many unread messages open with the newest when a conversation opens;/// How many unread messages open with the newest when a conversation opens; the others stay folded, one click away.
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

/// The same, for a conversation opened at message `at` (a search result: DESIGN.md, "Search"): that message opens
/// too, whether it is read or old, and is no longer one of "N more unread messages". Found among `oldest_first` or
/// not, the rest is as [`first_open`] has it.
pub fn first_open_at(oldest_first: &[MessageRow], at: u64) -> FirstOpen {
    let mut first = first_open(oldest_first);
    if oldest_first.iter().any(|message| message.id == at) {
        first.folded_unread.retain(|id| *id != at);
        if !first.open.contains(&at) {
            first.open.push(at);
            let order: Vec<u64> = oldest_first.iter().map(|message| message.id).collect();
            first.open.sort_by_key(|id| order.iter().position(|known| known == id));
        }
    }
    first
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

    /// The conversation message `id` is in, from the store, when the account reads in conversations and the store
    /// has the conversation: what a search result opens at (DESIGN.md, "Search"). A read of the store that asks Proton
    /// nothing; none for an account that lists messages, or a message with no conversation yet, which open alone.
    pub async fn conversation_of(&self, id: u64) -> Result<Option<u64>, MailError> {
        if !self.reading().await?.conversations {
            return Ok(None);
        }
        let tether = self.context().user_stash().connection();
        let Some(message) = Message::load(LocalMessageId::from(id), &tether).await.map_err(sdk)? else { return Ok(None) };
        let Some(conversation) = message.local_conversation_id else { return Ok(None) };
        let live = Conversation::find_first("WHERE local_id = ? AND deleted = 0", params![conversation], &tether).await.map_err(sdk)?;
        Ok(live.map(|_| conversation.as_u64()))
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
            trashed: false,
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
            labels: Vec::new(),
            senders: Vec::new(),
            addressees: Vec::new(),
        }
    }

    /// Outside Trash a pane leaves out the messages in Trash, in Trash the others, and shows all on asking; All Mail,
    /// and a conversation with nothing left to show, show every one.
    #[test]
    fn a_pane_shows_the_messages_of_its_place() {
        let mut thread = vec![message(1, false), message(2, false), message(3, false)];
        thread[1].trashed = true;
        let ids = |(rows, out): (Vec<MessageRow>, usize)| (rows.iter().map(|row| row.id).collect::<Vec<_>>(), out);
        assert_eq!(ids(in_place(thread.clone(), Seen::Elsewhere, false)), (vec![1, 3], 1));
        assert_eq!(ids(in_place(thread.clone(), Seen::InTrash, false)), (vec![2], 2));
        assert_eq!(ids(in_place(thread.clone(), Seen::Elsewhere, true)), (vec![1, 2, 3], 1), "shown, still counted");
        assert_eq!(ids(in_place(thread.clone(), Seen::Whole, false)), (vec![1, 2, 3], 0));
        let none: Vec<MessageRow> = thread.iter().cloned().map(|row| MessageRow { trashed: true, ..row }).collect();
        assert_eq!(ids(in_place(none, Seen::Elsewhere, false)), (vec![1, 2, 3], 0), "never an empty pane");
    }

    /// A short thread opens as it always did: the newest, and each unread one.    /// A short thread opens as it always did: the newest, and each unread one.
    #[test]
    fn a_short_thread_opens_its_newest_and_its_unread_ones() {
        let thread = [message(1, false), message(2, true), message(3, false), message(4, true), message(5, false)];
        assert_eq!(first_open(&thread), FirstOpen { open: vec![2, 4, 5], folded_unread: vec![] });
        assert_eq!(first_open(&[]), FirstOpen::default());
        assert_eq!(first_open(&[message(1, true)]), FirstOpen { open: vec![1], folded_unread: vec![] });
    }

    /// A conversation opened at a message found opens that message too, however old and read, and it leaves "N more".
    #[test]
    fn a_conversation_opened_at_a_message_opens_it() {
        let thread: Vec<MessageRow> = (1..=30).map(|id| message(id, id > 5)).collect();
        // A folded unread one leaves the folded ones.
        let first = first_open_at(&thread, 10);
        assert_eq!(first.open, [10, 26, 27, 28, 29, 30]);
        assert!(!first.folded_unread.contains(&10));
        assert_eq!(first.folded_unread.len(), 19);
        // An old read one opens beside the newest.
        let first = first_open_at(&thread, 2);
        assert_eq!(first.open, [2, 26, 27, 28, 29, 30]);
        assert_eq!(first.folded_unread.len(), 20);
        // One already open, or none such, changes nothing.
        assert_eq!(first_open_at(&thread, 30), first_open(&thread));
        assert_eq!(first_open_at(&thread, 99), first_open(&thread));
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

    /// With no unread messages, every thread size opens only its newest row.
    #[test]
    fn thread_sizes_with_no_unread_open_only_the_newest() {
        for size in [0_u64, 1, 5, 6, 30] {
            let thread: Vec<MessageRow> = (1..=size).map(|id| message(id, false)).collect();
            let open = if size == 0 { vec![] } else { vec![size] };
            assert_eq!(
                first_open(&thread),
                FirstOpen { open, folded_unread: vec![] },
                "thread size {size}"
            );
        }
    }

    /// Every row unread still opens five at most, with twenty-five folded in a thirty-row thread.
    #[test]
    fn an_all_unread_thread_folds_the_twenty_five_oldest_rows() {
        let thread: Vec<MessageRow> = (1..=30).map(|id| message(id, true)).collect();
        assert_eq!(
            first_open(&thread),
            FirstOpen { open: (26..=30).collect(), folded_unread: (1..=25).collect() }
        );
    }

    /// An unread message at either end opens with the newest message.
    #[test]
    fn unread_at_either_end_is_opened() {
        let only_oldest = [message(1, true), message(2, false), message(3, false)];
        assert_eq!(first_open(&only_oldest), FirstOpen { open: vec![1, 3], folded_unread: vec![] });

        let only_newest = [message(1, false), message(2, false), message(3, true)];
        assert_eq!(first_open(&only_newest), FirstOpen { open: vec![3], folded_unread: vec![] });
    }

    /// The four unread limit counts the newest separately from the unread messages besides it.
    #[test]
    fn unread_counts_besides_the_newest_have_the_right_folded_count() {
        for unread in [4_u64, 5, 25] {
            let mut thread: Vec<MessageRow> = (1..=unread).map(|id| message(id, true)).collect();
            thread.push(message(unread + 1, false));
            let expected_open = ((unread - 3)..=(unread + 1)).collect();
            let expected_folded = if unread == 4 { vec![] } else { (1..=(unread - 4)).collect() };
            assert_eq!(
                first_open(&thread),
                FirstOpen { open: expected_open, folded_unread: expected_folded },
                "{unread} unread besides the newest"
            );
        }
    }

    /// Equal timestamps keep the supplied oldest-first order rather than sorting the rows by ID or time.
    #[test]
    fn equal_times_keep_the_supplied_oldest_first_order() {
        let mut first_row = message(20, true);
        let mut last_row = message(10, false);
        first_row.time = 7;
        last_row.time = 7;
        let thread = [first_row, last_row];
        assert_eq!(first_open(&thread), FirstOpen { open: vec![20, 10], folded_unread: vec![] });
    }

    /// A saved draft and an inline draft are not new messages in an update.
    #[test]
    fn update_does_not_add_drafts() {
        let shown = [message(1, false), message(2, false)];
        let mut saved = message(3, true);
        saved.draft = true;
        let mut inline = message(4, true);
        inline.draft = true;
        let inline_id = inline.id;
        let stored = [shown[0].clone(), shown[1].clone(), saved, inline];
        assert_eq!(update(&shown, &stored, &[inline_id]), Update::default());
    }

    /// An inline draft already in the pane is removed, not changed or added.
    #[test]
    fn update_removes_an_inline_draft_from_the_shown_rows() {
        let mut inline = message(2, true);
        inline.draft = true;
        let shown = [message(1, false), inline.clone()];
        let stored = [shown[0].clone(), inline];
        assert_eq!(
            update(&shown, &stored, &[2]),
            Update { removed: vec![2], added: vec![], changed: vec![] }
        );
    }

    /// Adding, removing, or changing one row leaves every other row out of the update.
    #[test]
    fn update_only_reports_the_row_that_changed() {
        let shown = [message(1, false), message(2, false), message(3, false)];
        assert_eq!(update(&shown, &shown, &[]), Update::default());

        let added = message(4, true);
        let stored = [shown[0].clone(), shown[1].clone(), shown[2].clone(), added.clone()];
        assert_eq!(
            update(&shown, &stored, &[]),
            Update { removed: vec![], added: vec![added], changed: vec![] }
        );

        let stored = [shown[0].clone(), shown[2].clone()];
        assert_eq!(
            update(&shown, &stored, &[]),
            Update { removed: vec![2], added: vec![], changed: vec![] }
        );

        let mut changed = shown[1].clone();
        changed.starred = true;
        let stored = [shown[0].clone(), changed.clone(), shown[2].clone()];
        assert_eq!(
            update(&shown, &stored, &[]),
            Update { removed: vec![], added: vec![], changed: vec![changed] }
        );
    }
}
