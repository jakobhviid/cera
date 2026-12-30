//! An open account's mail, as the SDK keeps it (ARCHITECTURE.md, "Mail"): the inbox through the SDK's scroller, a
//! message's body decrypted, and a message sent through its draft and action queue. The first ground for the windows,
//! checked against Proton with `cera-dev`.

use std::sync::Arc;
use std::time::Duration;

use mail_action_queue::action::Action;
use mail_action_queue::queue::{ActionError, BroadcastMessage};
use mail_common::actions::draft::UndoSend;
use mail_common::datatypes::{LocalMessageId, SystemLabelId};
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::recipients::RecipientEntry;
use mail_common::draft::{Draft, Error as DraftError, RecipientGroupId, UndoError};
use mail_common::models::{DraftSendFailure, DraftSendFailureSave, DraftSendFailureSend, Message};
use mail_common::{MailContextError, MailScroller};
use mail_core_api::services::proton::LabelId;
use mail_muon::http::HttpReqExt as _;
use mail_core_common::actions::event_poll::EventPoll;
use mail_core_common::models::{Label, ModelIdExtension as _};
use mail_stash::UserDb;
use mail_stash::orm::Model as _;

use crate::core::{CoreError, OpenAccount};
use crate::problem::Problem;

/// One row in a list: a message, or in Proton's conversation mode a conversation (`OpenAccount::reading`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageRow {
    /// The SDK's local ID: a message's, for [`OpenAccount::read`], or a conversation's, for [`OpenAccount::thread`].
    pub id: u64,
    /// The row is a conversation, and `id` is the conversation's.
    pub conversation: bool,
    /// The sender's address; a conversation's first sender's.
    pub from: String,
    /// The sender's name as the message gives it, or a conversation's senders' names in Proton's order; empty when it
    /// gives none, and a window shows the address.
    pub from_name: String,
    /// Who it went to, by name where given, each once (To, Cc, then Bcc): what Sent and Drafts show in place of the
    /// sender.
    pub to: String,
    pub subject: String,
    /// Seconds since the Unix epoch; a conversation's newest message's in this place.
    pub time: u64,
    pub unread: bool,
    /// How many messages the row stands for in this place: 1 for a message.
    pub messages: u64,
    pub starred: bool,
    pub attachments: bool,
    /// Bytes: a message's, or a conversation's messages' in this place together (Sort by Size).
    pub size: u64,
    /// A message that is a draft (in a conversation, one being written as a reply); never a conversation.
    pub draft: bool,
    /// A message in Trash; never a conversation. A conversation's pane shows its messages in Trash only in Trash, and its
    /// others only outside it, as Proton's web app does (DESIGN.md, "The conversation").
    pub trashed: bool,
    /// The addresses it went to in To and Cc, as Proton compares them ([`canonical`]); a conversation's, every
    /// recipient of its messages (the list's To Me, `views::shape`).
    pub recipients: Vec<String>,
    /// The person's own labels on it, by Proton's display order, for the chips under a row's subject; a conversation's
    /// are the labels on its messages.
    pub labels: Vec<RowLabel>,
    /// The senders, each with the name they gave and their address: a message's one, a conversation's each once in
    /// Proton's order. A window names them by [`crate::card_names::CardNames::senders`], a card's name before the one
    /// given; empty for a row made without them, which shows `from_name`.
    pub senders: Vec<MessagePerson>,
    /// Who it went to (To, Cc, then Bcc; a conversation's recipients), each with the name given and their address, as
    /// [`crate::card_names::CardNames::recipients`] names them; empty for a row made without them, which shows `to`.
    pub addressees: Vec<MessagePerson>,
}

/// One of the person's labels, as a row's chip shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowLabel {
    pub name: String,
    /// Proton's colour as `#RRGGBB`.
    pub colour: String,
}

/// Whether a row shows the paperclip: it carries files a person would look for (Proton's `is_listable`: pictures,
/// documents, sheets, slides, PDFs, audio and video), not an invitation's `.ics` or a public key, which say nothing in a
/// list. A message whose attachments the store has not described yet counts by their number, as before.
fn lists_files(described: &[mail_common::datatypes::AttachmentMetadata], count: u64) -> bool {
    if described.is_empty() { count > 0 } else { described.iter().any(|file| file.is_listable()) }
}

fn row_labels(labels: &[mail_common::datatypes::CustomLabel]) -> Vec<RowLabel> {
    labels.iter().map(|label| RowLabel { name: label.name.clone(), colour: label.color.to_string() }).collect()
}

/// A message read: its body decrypted, as the SDK gives it (HTML or plain text, by `mime_type`).
#[derive(Clone, Debug)]
pub struct ReadMessage {
    pub from: String,
    pub mime_type: String,
    pub body: String,
}

/// A message Proton has, and until when it holds it before delivery, so the send can be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The SDK's local ID, for [`OpenAccount::undo_send`].
    pub id: u64,
    /// Seconds since the Unix epoch until which [`OpenAccount::undo_send`] can take the message back; already past
    /// when the person has no undo-send delay.
    pub undo_until: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error(transparent)]
    Core(#[from] CoreError),
    /// Proton could not do it, for a reason the window can act on.
    #[error(transparent)]
    Proton(#[from] Problem),
    #[error("the SDK: {0}")]
    Sdk(String),
    #[error("Proton did not answer within {0:?}")]
    Timeout(Duration),
    #[error("sending failed: {0}")]
    Send(SendFailure),
    /// Proton delivered the message already: its undo-send delay ran out.
    #[error("the send can no longer be undone")]
    TooLateToUndo,
    /// Something Cera cannot do yet, named for the window.
    #[error("Cera cannot do this yet: {0}")]
    Unsupported(&'static str),
    /// A file not attached, and why, said before anything was copied or uploaded.
    #[error("{0}")]
    Attach(crate::drafts::Refusal),
    /// A password or an expiry not set, and why.
    #[error("{0}")]
    Extra(crate::extras::ExtraRefusal),
    /// An invitation not answered, and why, said before anything was asked of Proton.
    #[error("{0}")]
    Invitation(&'static str),
    /// The contacts bond would not do what it was asked, and why (`contacts::bond`), said before anything was asked of
    /// Proton.
    #[error("{0}")]
    Bond(#[from] crate::contacts::bond::Refusal),
    /// The conversation or message is not at Proton any more: it was deleted there, or from another device. A window
    /// says so in words, never with an ID.
    #[error("it was deleted at Proton, or from another device")]
    Gone,
    /// A filter, an auto-reply or a folder not saved, and why, said before anything was asked of Proton where Cera can
    /// tell (`filters`, `settings`, `places`).
    #[error("{0}")]
    Filter(crate::filters::FilterRefusal),
}

impl MailError {
    /// Whether the same action may succeed later as it is: Proton out of reach, busy or slowing Cera down, or no
    /// answer in time.
    pub fn worth_retrying(&self) -> bool {
        match self {
            Self::Proton(problem) => problem.worth_retrying(),
            Self::Timeout(_) => true,
            Self::Core(_)
            | Self::Sdk(_)
            | Self::Send(_)
            | Self::TooLateToUndo
            | Self::Unsupported(_)
            | Self::Attach(_)
            | Self::Extra(_)
            | Self::Invitation(_)
            | Self::Filter(_)
            | Self::Bond(_)
            | Self::Gone => false,
        }
    }
}

/// Why Proton did not send a message, for the window to word. Each is final: sending again as it is fails again.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SendFailure {
    #[error("the message has no recipients")]
    NoRecipients,
    #[error("{0} is not an email address")]
    RecipientInvalid(String),
    #[error("{0} does not exist at Proton")]
    RecipientDoesNotExist(String),
    #[error("the message is too large")]
    TooLarge,
    #[error("its attachments could not be sent")]
    Attachments,
    #[error("the sending address {0} is disabled")]
    AddressDisabled(String),
    #[error("the message was sent already")]
    AlreadySent,
    #[error("the draft is gone")]
    Gone,
    #[error("the time it was to be sent at has passed")]
    ScheduleExpired,
    #[error("too many messages are scheduled")]
    ScheduleLimit,
    #[error("its expiry time is too soon")]
    ExpiryTooSoon,
    #[error("the password for outside recipients could not be used")]
    Password,
    /// A file's upload failed: sent, the message would go without it, or not at all.
    #[error("{name} did not upload ({why}): try it again or remove it")]
    FileFailed { name: String, why: String },
    /// A file is still on its way to Proton: the send waits until it is there.
    #[error("{0} is still uploading")]
    FileUploading(String),
    /// The message expires, and these recipients cannot receive an expiring message (outside Proton, no password):
    /// it would stay in their mailbox. Sent once the person accepts it (`OpenDraft::accept_unexpiring`).
    #[error("{} cannot receive an expiring message", .0.join(", "))]
    ExpiryUnreached(Vec<String>),
    /// Proton's or the SDK's own words, when it gives no reason Cera knows.
    #[error("{0}")]
    Other(String),
}

/// A send's failure as the SDK reports it, as a [`MailError`]: no connection is [`Problem::Offline`] (the SDK's queue
/// tries again by itself), the rest a [`SendFailure`].
pub(crate) fn send_failed(failure: DraftSendFailure) -> MailError {
    use DraftSendFailureSave as SaveFailure;
    use DraftSendFailureSend as SendRefusal;
    let failure = match failure {
        DraftSendFailure::NoConnection => return MailError::Proton(Problem::Offline),
        DraftSendFailure::Send(refusal) => match refusal {
            SendRefusal::NoRecipients => SendFailure::NoRecipients,
            SendRefusal::RecipientEmailInvalid(to) => SendFailure::RecipientInvalid(to.into_clear_text_string()),
            SendRefusal::ProtonRecipientDoesNotExist(to) => {
                SendFailure::RecipientDoesNotExist(to.into_clear_text_string())
            }
            SendRefusal::MessageTooLarge => SendFailure::TooLarge,
            SendRefusal::MissingAttachmentUploads | SendRefusal::FailedAttachmentUploads => SendFailure::Attachments,
            SendRefusal::MessageDoesNotExist => SendFailure::Gone,
            SendRefusal::ScheduleSendExpired => SendFailure::ScheduleExpired,
            SendRefusal::ScheduleSendLimitExceeded => SendFailure::ScheduleLimit,
            SendRefusal::ExpirationTimeTooSoon => SendFailure::ExpiryTooSoon,
            SendRefusal::EOPasswordDecrypt => SendFailure::Password,
            SendRefusal::PackageError(text) | SendRefusal::BadRequest(text) => SendFailure::Other(text),
        },
        DraftSendFailure::Save(refusal) => match refusal {
            SaveFailure::AddressDisabled(address) => SendFailure::AddressDisabled(address),
            SaveFailure::AlreadySent | SaveFailure::MessageUpdateIsNotDraft => SendFailure::AlreadySent,
            SaveFailure::MessageDoesNotExist => SendFailure::Gone,
            SaveFailure::AddressDoesNotHavePrimaryKey(_) => SendFailure::Other("the sending address has no key".into()),
            SaveFailure::BadRequest(text) => SendFailure::Other(text),
        },
        DraftSendFailure::Attachment(_)
        | DraftSendFailure::AttachmentDispositionSwap(_)
        | DraftSendFailure::AttachmentRemove(_) => SendFailure::Attachments,
        DraftSendFailure::Server(text) => SendFailure::Other(text),
        DraftSendFailure::Internal => SendFailure::Other("the SDK failed".into()),
    };
    MailError::Send(failure)
}

/// An SDK error as a [`MailError`]: the [`Problem`] behind it when Proton's answer (or its absence) is, its text
/// otherwise.
pub(crate) fn sdk<E: std::error::Error + 'static>(error: E) -> MailError {
    classify(&error)
}

pub(crate) fn classify(error: &(dyn std::error::Error + 'static)) -> MailError {
    match Problem::of(error) {
        Some(problem) => MailError::Proton(problem),
        // A refusal of the request guard the SDK passed on in words alone, inside an error of its own.
        None => match crate::guard::Stopped::read(&error.to_string()) {
            Some(stopped) => MailError::Proton(Problem::Stopped(stopped)),
            None => MailError::Sdk(error.to_string()),
        },
    }
}

/// The error of an action `T` that the SDK's queue ran: the queue's own error shows the action's but hides it from
/// `source()`, so the [`Problem`] behind it would not be found.
pub(crate) fn action_error<'a, T>(error: &'a (dyn std::error::Error + 'static)) -> &'a (dyn std::error::Error + 'static)
where
    T: Action<UserDb>,
    T::Error: std::error::Error + 'static,
{
    match error.downcast_ref::<ActionError<T, UserDb>>() {
        Some(ActionError::Action(inner)) => inner,
        _ => error,
    }
}

impl OpenAccount {
    /// Asks Proton for the account's changes once and applies them, as the event loop does on its interval: for a
    /// short run (`cera-dev`) that would end before the loop's first poll. An error when the poll failed, and
    /// [`Problem::SignedOut`] when Proton ended the session meanwhile.
    ///
    /// Not the SDK's `force_event_loop_poll_and_wait`: that drops the poll's outcome, so a failed poll looked like a
    /// success, and waits 1.5 s at least (ARCHITECTURE.md, "Using the SDK").
    pub async fn catch_up(&self, wait: Duration) -> Result<(), MailError> {
        let user = self.context().user_context();
        // Listening before the poll is queued, so its end cannot be missed; nor the session's, after which the SDK
        // cancels the poll without a word.
        let finished = crate::actions::Finished::new(self.context());
        let signed_out = crate::core::SignedOut::of(self.context().core_context());
        let poll = user.force_event_loop_poll().await.map_err(sdk)?;
        self.poll_ended(finished, signed_out, poll, wait).await
    }

    /// The end of the event poll `poll`, listened for by `finished` and `signed_out` since before it was queued: an
    /// error when it failed or was cancelled, [`Problem::SignedOut`] when Proton ended the session meanwhile.
    pub(crate) async fn poll_ended(
        &self,
        mut finished: crate::actions::Finished,
        mut signed_out: crate::core::SignedOut,
        poll: mail_action_queue::action::ActionId,
        wait: Duration,
    ) -> Result<(), MailError> {
        let outcome = tokio::select! {
            outcome = tokio::time::timeout(wait, finished.wait(poll)) => outcome.map_err(|_| MailError::Timeout(wait))?,
            () = signed_out.until(&self.user_id) => return Err(MailError::Proton(Problem::SignedOut)),
        };
        match outcome.map_err(sdk)? {
            BroadcastMessage::Error(error, _) => match classify(action_error::<EventPoll>(error.as_ref().as_ref())) {
                MailError::Sdk(text) => Err(MailError::Sdk(format!("the poll for events failed: {text}"))),
                error => Err(error),
            },
            BroadcastMessage::Cancelled(_) => Err(MailError::Sdk("the poll for events was cancelled".into())),
            _ => Ok(()),
        }
    }

    /// Proton's answer code (1000 for success) to one `GET path` through the account's session: whether the session
    /// reaches a product's endpoints (ROADMAP.md, M0).
    pub async fn reaches(&self, path: &str, query: &[(&str, &str)]) -> Result<u64, MailError> {
        let body = self.answer_any(path, query).await?;
        body.get("Code").and_then(serde_json::Value::as_u64).ok_or_else(|| MailError::Sdk(format!("{path}: no Code")))
    }

    /// Proton's answer to one read with the account's session, whatever its code, for the lab's probes
    /// (`cera-dev`): what a product says to Cera's session before Cera builds on it.
    pub async fn answer_any(&self, path: &str, query: &[(&str, &str)]) -> Result<serde_json::Value, MailError> {
        let request = crate::api::get(path, query).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.into_body_json().map_err(sdk)
    }

    /// The newest messages in the inbox, at most `count`, fetched from Proton when the SDK has not got them yet.
    pub async fn inbox(&self, count: usize, wait: Duration) -> Result<Vec<MessageRow>, MailError> {
        let tether = self.context().user_stash().connection();
        let label = Label::find_by_remote_id(LabelId::inbox(), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the account has no inbox label".into()))?;
        self.messages(label.id().as_u64(), count, wait).await
    }

    /// The newest messages that match `words`, in every place but Spam and Trash (unless the person's settings
    /// include them), at most `count`: what the store has, and what Proton finds.
    pub async fn search(&self, words: &str, count: usize, wait: Duration) -> Result<Vec<MessageRow>, MailError> {
        let query = crate::finding::Query::new(words);
        let (scroller, handle) = self.search_scroller(&query, None, count, &jiff::Zoned::now(), false).await?;
        let messages = crate::scroll::first_rows(&scroller, &handle, count, wait).await?;
        drop(scroller);
        Ok(messages.into_iter().take(count).map(row).collect())
    }

    /// The newest messages in a place ([`crate::places::Place::id`]), at most `count`, fetched from Proton when the
    /// SDK has not got them yet.
    pub async fn messages(&self, place: u64, count: usize, wait: Duration) -> Result<Vec<MessageRow>, MailError> {
        let context = self.context();
        let (scroller, handle) =
            MailScroller::messages(Arc::downgrade(context), place.into(), count, None).await.map_err(sdk)?;
        let messages = crate::scroll::first_rows(&scroller, &handle, count, wait).await?;
        // Dropping the scroller, on every path, ends its worker.
        drop(scroller);
        Ok(messages.into_iter().take(count).map(row).collect())
    }

    /// A message's body, decrypted; fetched from Proton when the SDK has not got it yet.
    pub async fn read(&self, id: u64) -> Result<ReadMessage, MailError> {
        let (from, body) =
            Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        if let Some(error) = body.decryption_error {
            return Err(MailError::Sdk(format!("the body could not be decrypted: {error}")));
        }
        Ok(ReadMessage {
            from: from.as_clear_text_str().to_owned(),
            mime_type: format!("{:?}", body.mime_type),
            body: body.body,
        })
    }

    /// Sends a message from the account's default address, `body` plain text (a paragraph per line), and waits until Proton has it (or refused it).
    pub async fn send(&self, to: &str, subject: &str, body: &str, wait: Duration) -> Result<Sent, MailError> {
        let context = self.context();
        let results = DraftSendResultWatcher::new(context.user_stash().clone(), DraftSendResultWatcherMode::SentOnly)
            .await
            .map_err(sdk)?;
        let draft = Draft::empty(context).await.map_err(sdk)?;
        draft.add_single_recipient(RecipientGroupId::To, RecipientEntry::new(to)).await.map_err(sdk)?;
        draft.set_subject(subject.to_owned()).await.map_err(sdk)?;
        let body = crate::drafts::written(&draft, &crate::composer::Document::from_text(body)).await?;
        draft.set_body(body).await.map_err(sdk)?;
        send_and_wait(draft, results, wait).await
    }

    /// Takes back a message sent moments ago, while Proton still holds it ([`Sent::undo_until`]): it becomes a draft
    /// again. Waits for Proton's answer; [`MailError::TooLateToUndo`] when Proton delivered it already.
    pub async fn undo_send(&self, id: u64, wait: Duration) -> Result<(), MailError> {
        let queue = self.context().action_queue();
        // Listening before the undo is queued, so its end cannot be missed.
        let mut finished = crate::actions::Finished::new(self.context());
        let queued = Draft::action_undo_send(queue, LocalMessageId::from(id)).await.map_err(|error| undo_failed(&error))?;
        let outcome = tokio::time::timeout(wait, finished.wait(queued.id)).await.map_err(|_| MailError::Timeout(wait))?;
        match outcome.map_err(sdk)? {
            BroadcastMessage::Error(error, _) => Err(undo_failed(error.as_ref().as_ref())),
            BroadcastMessage::Cancelled(_) => Err(MailError::Sdk("the undo was cancelled".into())),
            _ => Ok(()),
        }
    }
}

/// Why an undo failed: too late, the [`Problem`] behind it, or its text.
fn undo_failed(error: &(dyn std::error::Error + 'static)) -> MailError {
    let error = action_error::<UndoSend>(error);
    let too_late = std::iter::successors(Some(error), |&error| error.source()).any(|error| {
        matches!(
            error.downcast_ref::<MailContextError>(),
            Some(MailContextError::Draft(DraftError::Undo(UndoError::SendCanNoLongerBeUndone)))
        ) || matches!(error.downcast_ref::<UndoError>(), Some(UndoError::SendCanNoLongerBeUndone))
    });
    if too_late {
        return MailError::TooLateToUndo;
    }
    classify(error)
}

/// Sends `draft` and waits until Proton has it or refused it. `results` is made before the draft is sent, so the
/// outcome cannot come before the wait begins.
pub(crate) async fn send_and_wait(
    draft: Draft,
    mut results: DraftSendResultWatcher,
    wait: Duration,
) -> Result<Sent, MailError> {
    draft.send().await.map_err(sdk)?;
    let id = draft.message_id().await.map_err(sdk)?.ok_or_else(|| MailError::Sdk("the draft has no ID".into()))?;
    tokio::time::timeout(wait, async {
        loop {
            for result in results.next().await.map_err(sdk)? {
                if result.local_message_id != id {
                    continue;
                }
                if let Some(error) = result.error {
                    return Err(send_failed(error));
                }
                if result.remote_message_id.is_some() {
                    return Ok(Sent { id: id.as_u64(), undo_until: result.undo_timestamp.as_u64() });
                }
            }
        }
    })
    .await
    .map_err(|_| MailError::Timeout(wait))?
}

/// People as one line: each by name, else by address, once, in the order given.
fn people<'a>(each: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut names: Vec<&str> = Vec::new();
    for (name, address) in each {
        let name = name.trim();
        let name = if name.is_empty() { address } else { name };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

fn recipients<'a>(lists: impl IntoIterator<Item = &'a mail_common::datatypes::MessageRecipients>) -> String {
    people(
        lists
            .into_iter()
            .flat_map(|list| &list.value)
            .map(|recipient| (recipient.name.as_clear_text_str(), recipient.address.as_clear_text_str())),
    )
}

/// An address as Proton compares mailboxes: in lower case, its local part without dots, dashes and underscores or a
/// `+` and what follows. Proton gives a conversation's recipients so ("ceralabvortnik…" for "ceralab-vortnik…"), while
/// a message and the person's own Address keep the address as written, so the two are compared this way (To Me;
/// ARCHITECTURE.md, "Using the SDK").
pub fn canonical(address: &str) -> String {
    let address = address.trim().to_lowercase();
    match address.rsplit_once('@') {
        Some((local, domain)) => {
            let local = local.split('+').next().unwrap_or_default();
            let local: String = local.chars().filter(|letter| !matches!(letter, '.' | '-' | '_')).collect();
            format!("{local}@{domain}")
        }
        None => address,
    }
}

/// Whether Reply All to a message answers anyone Reply does not: the people of its sender, To and Cc, the account's own
/// addresses (`own`, as [`canonical`] gives them) left out, are more than one. `recipients` are the message's To and Cc
/// ([`MessageRow::recipients`]). A message from someone to the account alone has no one else; nor has a message the
/// account sent to one person.
pub fn has_others_to_reply_to(sender: &str, recipients: &[String], own: &[String]) -> bool {
    let mut people: Vec<String> = Vec::new();
    for address in std::iter::once(canonical(sender)).chain(recipients.iter().map(|address| canonical(address))) {
        if !address.is_empty() && !own.contains(&address) && !people.contains(&address) {
            people.push(address);
        }
    }
    people.len() > 1
}

/// Each address of `lists` once, as Proton compares them ([`canonical`]).
fn addresses<'a>(lists: impl IntoIterator<Item = &'a mail_common::datatypes::MessageRecipients>) -> Vec<String> {
    let mut addresses: Vec<String> = Vec::new();
    for recipient in lists.into_iter().flat_map(|list| &list.value) {
        let address = canonical(recipient.address.as_clear_text_str());
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    addresses
}

/// One person on a message, by the name it gives (empty when it gives none) and their address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MessagePerson {
    pub name: String,
    pub address: String,
}

/// Each address of `lists` once (as [`canonical`] compares them), in the order given, with the name it was first given.
pub(crate) fn people_of<'a>(lists: impl IntoIterator<Item = &'a mail_common::datatypes::MessageRecipients>) -> Vec<MessagePerson> {
    let mut found: Vec<MessagePerson> = Vec::new();
    for recipient in lists.into_iter().flat_map(|list| &list.value) {
        let address = recipient.address.as_clear_text_str().trim().to_owned();
        if address.is_empty() || found.iter().any(|kept| canonical(&kept.address) == canonical(&address)) {
            continue;
        }
        found.push(MessagePerson { name: recipient.name.as_clear_text_str().trim().to_owned(), address });
    }
    found
}

impl OpenAccount {
    /// The people the message `id` went to (To, then Cc, then Bcc), each once, as the store has the message: no
    /// request to Proton, so a window can name each one's address when a person looks at the message's head
    /// (DESIGN.md, "Moving between the windows", 1).
    pub async fn message_recipients(&self, id: u64) -> Result<Vec<MessagePerson>, MailError> {
        let tether = self.context().user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the message is not in the store".into()))?;
        Ok(people_of([&message.to_list, &message.cc_list, &message.bcc_list]))
    }
}

pub(crate) fn row(message: Message) -> MessageRow {
    let draft = message.is_draft();
    let trashed = message.label_ids.iter().any(|label| *label == LabelId::trash());
    MessageRow {
        trashed,
        draft,
        recipients: addresses([&message.to_list, &message.cc_list]),
        to: recipients([&message.to_list, &message.cc_list, &message.bcc_list]),
        id: message.local_id.map(|id| id.as_u64()).unwrap_or_default(),
        conversation: false,
        from: message.sender.address.as_clear_text_str().to_owned(),
        from_name: message.sender.name.as_clear_text_str().trim().to_owned(),
        starred: message.is_starred(),
        attachments: lists_files(&message.attachments_metadata, u64::from(message.num_attachments)),
        subject: message.subject,
        time: message.time.as_u64(),
        unread: message.unread,
        messages: 1,
        size: message.size,
        labels: row_labels(&message.custom_labels),
        senders: vec![MessagePerson {
            name: message.sender.name.as_clear_text_str().trim().to_owned(),
            address: message.sender.address.as_clear_text_str().trim().to_owned(),
        }],
        addressees: people_of([&message.to_list, &message.cc_list, &message.bcc_list]),
    }
}

/// A conversation as a list's row, as it is in the place it was listed from: its senders by name (each once, in
/// Proton's order), its count and unread there.
pub(crate) fn conversation_row(conversation: mail_common::datatypes::ContextualConversation) -> MessageRow {
    let senders = &conversation.senders.value;
    MessageRow {
        trashed: false,
        id: conversation.local_id.as_u64(),
        conversation: true,
        from: senders.first().map(|sender| sender.address.as_clear_text_str().to_owned()).unwrap_or_default(),
        from_name: people(
            senders.iter().map(|sender| (sender.name.as_clear_text_str(), sender.address.as_clear_text_str())),
        ),
        to: recipients([&conversation.recipients]),
        recipients: addresses([&conversation.recipients]),
        subject: conversation.subject,
        time: conversation.time.as_u64(),
        unread: conversation.num_unread > 0,
        messages: conversation.num_messages,
        starred: conversation.is_starred,
        attachments: lists_files(&conversation.attachments_metadata, conversation.num_attachments),
        size: conversation.size,
        draft: false,
        labels: row_labels(&conversation.custom_labels),
        senders: senders
            .iter()
            .map(|sender| MessagePerson {
                name: sender.name.as_clear_text_str().trim().to_owned(),
                address: sender.address.as_clear_text_str().trim().to_owned(),
            })
            .collect(),
        addressees: people_of([&conversation.recipients]),
    }
}

#[cfg(test)]
mod reply_all_tests {
    use super::*;

    fn list(addresses: &[&str]) -> Vec<String> {
        addresses.iter().map(|address| canonical(address)).collect()
    }

    #[test]
    fn reply_all_has_others_when_more_than_one_person_besides_the_account() {
        let own = list(&["me@example.org"]);
        // From one person to the account alone: no one else.
        assert!(!has_others_to_reply_to("Anna@example.org", &list(&["me@example.org"]), &own));
        // The account sent it to one person: Reply already goes to them.
        assert!(!has_others_to_reply_to("me@example.org", &list(&["anna@example.org"]), &own));
        // The same person twice, or by a +tag of the account's address, is no one else.
        assert!(!has_others_to_reply_to("anna@example.org", &list(&["me+news@example.org", "an.na@example.org"]), &own));
        // A third person on To or Cc.
        assert!(has_others_to_reply_to("anna@example.org", &list(&["me@example.org", "bob@example.org"]), &own));
        assert!(has_others_to_reply_to("me@example.org", &list(&["anna@example.org", "bob@example.org"]), &own));
        // Nothing known of the account's addresses yet: any second person counts.
        assert!(has_others_to_reply_to("anna@example.org", &list(&["me@example.org"]), &[]));
        // A message with no sender and one recipient.
        assert!(!has_others_to_reply_to("", &list(&["anna@example.org"]), &own));
    }
}
