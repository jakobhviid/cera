//! Sending a draft from a composer (DESIGN.md, "The composer", Sending): queued at once, so the window closes, and its
//! outcome heard as Proton gives it; Undo Send while Proton holds it; Schedule Send and its cancelling; and the reply,
//! Reply All and Forward a composer opens on a message.
//!
//! The SDK's traps met here (ARCHITECTURE.md, "Using the SDK"): a send waiting offline gives no word at all, so a
//! window asks whether the account is online ([`Sending::online`]); the SDK's undo refuses a send still in the queue
//! (the message is in the outbox, not yet sent: `MessageCanNotBeUndoSent`), and the send then goes all the same, so
//! it is cancelled in the queue instead, with no request ([`OpenAccount::take_back_send`]); an undo once Proton's delay
//! is over is refused here, with no request; cancelling a scheduled send offline or after it went says so in words;
//! and a plain-text reply keeps its quoted original as a block that is never rewritten (`drafts.rs`).

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{Local, TimeZone as _};
use mail_action_queue::observers::ActionAwaiter;
use mail_action_queue::queue::QueuedError;
use mail_common::MailUserContext;
use mail_common::MailContextError;
use mail_common::datatypes::LocalMessageId;
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::{CancelScheduleSendError, Draft, Error as DraftError, OpenError, ReplyMode};
use mail_common::models::{DraftMetadata, DraftSendResult, Message};
use mail_core_common::models::ModelExtension as _;

pub mod flights;

use crate::core::OpenAccount;
use crate::composer::{Block, KeptKind};
use crate::drafts::{DraftFields, OpenDraft, options};
use crate::mail::{MailError, Sent, sdk, send_failed};
use crate::problem::Problem;

/// The seconds since the Unix epoch now.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or_default()
}

/// A message on its way to Proton: queued to be sent now or at a time, its outcome heard from the SDK's send results,
/// which tell of nothing while the send waits for the network.
pub struct Sending {
    context: Arc<MailUserContext>,
    id: LocalMessageId,
    results: DraftSendResultWatcher,
    /// When it is to be sent, for a scheduled send (seconds since the Unix epoch).
    at: Option<u64>,
    /// The outcome, once heard, so it is given again if asked again.
    heard: Option<Result<Sent, SendOutcomeError>>,
}

/// A failure kept to be given again: [`MailError`] is not `Clone`.
#[derive(Clone, Debug)]
struct SendOutcomeError(Arc<MailError>);

impl Sending {
    /// The message's local ID: a draft's again after a failure or an undo ([`OpenAccount::open_draft`]).
    pub fn id(&self) -> u64 {
        self.id.as_u64()
    }

    /// When a scheduled send is to go, in seconds since the Unix epoch.
    pub fn at(&self) -> Option<u64> {
        self.at
    }

    /// Whether the account reaches Proton now, as the SDK last found: a send that has no outcome while it does not is
    /// waiting to be online, and goes once it is.
    pub fn online(&self) -> bool {
        self.context.connection_status().is_online()
    }

    /// Waits up to `wait` for Proton's answer: none while the send waits in the queue (for the network, or behind the
    /// save before it), and it can be waited for again. Proton has the message once it answers: sent, held for the
    /// undo-send delay ([`Sent::undo_until`]), or scheduled; or it refused it, and the message is a draft again.
    pub async fn outcome(&mut self, wait: Duration) -> Option<Result<Sent, Arc<MailError>>> {
        if let Some(heard) = &self.heard {
            return Some(heard.clone().map_err(|error| error.0));
        }
        let id = self.id;
        let heard = tokio::time::timeout(wait, async {
            loop {
                let results = match self.results.next().await {
                    Ok(results) => results,
                    Err(error) => return Err(sdk(error)),
                };
                for result in results {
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
        .ok()?;
        // Told: the SDK's result is seen, so no later watcher gives it again.
        let mut tether = self.context.user_stash().connection();
        let _ = tether.write_tx(async |tx| DraftSendResult::mark_seen([id], tx).await).await;
        let heard = heard.map_err(|error| SendOutcomeError(Arc::new(error)));
        self.heard = Some(heard.clone());
        Some(heard.map_err(|error| error.0))
    }
}

/// How a send was taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakenBack {
    /// It had not left: the send was cancelled in the queue, and the draft is as it was, open where it was.
    BeforeSending,
    /// Proton held it, and gave it back as a draft, which opens anew ([`OpenAccount::open_draft`]).
    FromProton,
}

/// The times Schedule Send offers, as Proton's apps give them, in seconds since the Unix epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduleTimes {
    /// Tomorrow at 08:00.
    pub tomorrow: u64,
    /// The next Monday at 08:00; none when that is tomorrow (a Sunday), as Proton's web app offers it once.
    pub monday: Option<u64>,
    /// Whether a time of one's own may be chosen: Proton allows it on a paid plan only.
    pub custom: bool,
}

/// What a reply starts as: to the sender, to everyone, or forwarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Sender,
    All,
    Forward,
}

/// A scheduled send must be at least this far ahead when Proton gets it (the SDK refuses one closer).
pub const SCHEDULE_AHEAD: u64 = 2 * 60;

impl OpenDraft {
    /// Makes it say `fields` and queues it to be sent now: returns at once, the message on its way (DESIGN.md, "The
    /// composer", Sending). The SDK saves it first, from the same queue; offline it waits there.
    pub async fn send_now(&self, fields: &DraftFields) -> Result<Sending, MailError> {
        self.queue_send(fields, None).await
    }

    /// Makes it say `fields` and queues it to be sent at `at` (seconds since the Unix epoch), which Proton holds in
    /// Scheduled until then. A time too soon is refused here, as the SDK would refuse it only once it reached Proton.
    pub async fn schedule(&self, fields: &DraftFields, at: u64) -> Result<Sending, MailError> {
        if at < now() + SCHEDULE_AHEAD {
            return Err(MailError::Send(crate::mail::SendFailure::ScheduleExpired));
        }
        self.queue_send(fields, Some(at)).await
    }

    async fn queue_send(&self, fields: &DraftFields, at: Option<u64>) -> Result<Sending, MailError> {
        // Refused here, the composer still open, rather than from the queue once it has closed.
        self.files_ready().await?;
        self.expiry_for_send(at).await?;
        self.detach_pictures_not_in(&fields.body).await?;
        let context = Arc::clone(self.context());
        // Listening before the send is queued, so its outcome cannot be missed.
        let results = DraftSendResultWatcher::new(context.user_stash().clone(), DraftSendResultWatcherMode::SentOnly)
            .await
            .map_err(sdk)?;
        self.write_fields(fields).await?;
        match at {
            None => self.draft().send().await.map_err(sdk)?,
            Some(at) => {
                let when = Local.timestamp_opt(at as i64, 0).single().ok_or(MailError::Unsupported("that time"))?;
                self.draft().schedule_send(when).await.map_err(sdk)?
            }
        };
        let id = self.draft().message_id().await.map_err(sdk)?.ok_or_else(|| MailError::Sdk("the draft has no ID".into()))?;
        Ok(Sending { context, id, results, at, heard: None })
    }
}

impl OpenAccount {
    /// Takes back the message `id` sent moments ago ([`Sending::id`]), whose undo-send delay ends at `undo_until` when
    /// Proton has said so. Still in the queue (offline, or not yet reached), the send is cancelled there, with no
    /// request: Proton never had it. Held by Proton, Proton is asked for it back. Once the delay is over it is too
    /// late, said here with no request ([`MailError::TooLateToUndo`]).
    pub async fn take_back_send(&self, id: u64, undo_until: Option<u64>, wait: Duration) -> Result<TakenBack, MailError> {
        let context = self.context();
        let message = LocalMessageId::from(id);
        let tether = context.user_stash().connection();
        let queued = DraftMetadata::find_by_message_id(message, &tether).await.map_err(sdk)?.and_then(|metadata| metadata.send_action_id);
        if let Some(send) = queued {
            match context.action_queue().cancel(send).await {
                Ok(_) => return Ok(TakenBack::BeforeSending),
                Err(QueuedError::ActionNotFound(_)) => {}
                Err(QueuedError::ActionInExecution(_)) => {
                    // On its way to Proton now: its end is waited for, then it is taken back as one Proton has.
                    let mut awaiter = ActionAwaiter::new(context.action_queue());
                    tokio::time::timeout(wait, awaiter.wait(send)).await.map_err(|_| MailError::Timeout(wait))?.map_err(sdk)?;
                }
                Err(error) => return Err(sdk(error)),
            }
        }
        let Some(found) = Message::find_by_id(message, &tether).await.map_err(sdk)? else {
            return Err(MailError::Send(crate::mail::SendFailure::Gone));
        };
        if !found.is_sent() {
            // Refused by Proton, so a draft again already.
            return Ok(TakenBack::BeforeSending);
        }
        let until = match undo_until {
            Some(until) => Some(until),
            None => DraftSendResult::find_by_id(message, &tether).await.map_err(sdk)?.map(|result| result.undo_timestamp.as_u64()),
        };
        if until.is_some_and(|until| now() >= until) {
            return Err(MailError::TooLateToUndo);
        }
        self.undo_send(id, wait).await?;
        Ok(TakenBack::FromProton)
    }

    /// The times Schedule Send offers now, and whether the account may choose its own (a paid plan). From the store,
    /// with no request.
    pub async fn schedule_times(&self) -> Result<ScheduleTimes, MailError> {
        let options = Draft::schedule_send_options(self.context()).await.map_err(sdk)?;
        let tomorrow = options.time_tomorrow.timestamp().max(0) as u64;
        let monday = options.time_next_monday.timestamp().max(0) as u64;
        Ok(ScheduleTimes { tomorrow, monday: (monday != tomorrow).then_some(monday), custom: options.is_custom_datetime_available })
    }

    /// Cancels the scheduled send of the message `id`: it goes back to Drafts, to be sent or scheduled again, and the
    /// time it was to go at is given. Proton must hear of it at once, so it is never queued: offline it is refused
    /// with [`Problem::Offline`], and one Proton sent already with [`MailError::TooLateToUndo`].
    pub async fn cancel_scheduled(&self, id: u64) -> Result<u64, MailError> {
        let cancelled = Draft::cancel_schedule_send(self.context(), LocalMessageId::from(id)).await;
        match cancelled {
            Ok(at) => Ok(at.timestamp().max(0) as u64),
            Err(MailContextError::Draft(DraftError::CancelScheduleSend(why))) => Err(match why {
                CancelScheduleSendError::AlreadySent(_) => MailError::TooLateToUndo,
                CancelScheduleSendError::TimedOut => MailError::Timeout(Duration::from_secs(15)),
                CancelScheduleSendError::MessageIsNotScheduled(_) => MailError::Unsupported("a message that is not scheduled"),
                CancelScheduleSendError::MessageNotFound(_) | CancelScheduleSendError::MetadataNotFound(_) => {
                    MailError::Send(crate::mail::SendFailure::Gone)
                }
            }),
            // The SDK's own check that the account is offline says so as a network error with a bare "Offline".
            Err(MailContextError::Api(error)) if error.to_string().contains("Offline") => Err(MailError::Proton(Problem::Offline)),
            Err(error) => Err(sdk(error)),
        }
    }

    /// A reply to the message `message`, to its sender or to everyone, or the message forwarded, as Proton's apps
    /// begin one: the subject with "Re:" or "Fw:", the recipients (none for a forward), the quoted original below the
    /// signature as a block that is never rewritten, and a forward's attachments. Nothing goes to Proton until it is
    /// saved; a reply never saved leaves no draft.
    pub async fn reply_draft(&self, message: u64, how: Reply) -> Result<OpenDraft, MailError> {
        self.reply_draft_with(message, how, true).await
    }

    /// [`Self::reply_draft`] with or without the From address's signature (Preferences, Composing: Signature in Replies
    /// and Forwards): the SDK begins a reply and a forward with it, between the place to write and the quote, as
    /// Proton's web app does, and `signature` false takes that block out before the person sees it. The signature
    /// the account's Proton setting appends ("Sent from Proton Mail") is not the address's and stays. A reply with
    /// nothing but its signature is blank (`Document::is_blank`), as a new message's is.
    pub async fn reply_draft_with(&self, message: u64, how: Reply, signature: bool) -> Result<OpenDraft, MailError> {
        let draft = self.begin_reply(message, how).await?;
        if !signature {
            let mut fields = draft.fields().await?;
            let before = fields.body.blocks.len();
            fields.body.blocks.retain(|block| !matches!(block, Block::Kept(kept) if kept.kind == KeptKind::Signature));
            if fields.body.blocks.len() != before {
                draft.write_fields_unsaved(&fields).await?;
            }
        }
        Ok(draft)
    }

    async fn begin_reply(&self, message: u64, how: Reply) -> Result<OpenDraft, MailError> {
        let mode = match how {
            Reply::Sender => ReplyMode::Sender,
            Reply::All => ReplyMode::All,
            Reply::Forward => ReplyMode::Forward,
        };
        let draft = Draft::reply_ex(self.context(), LocalMessageId::from(message), mode, false, options()).await.map_err(|error| match error {
            MailContextError::Draft(DraftError::Open(OpenError::ReplyOrForwardToDraft(_))) => MailError::Unsupported("replying to a draft"),
            MailContextError::Draft(DraftError::Open(OpenError::MessageBodyMissing(_))) => {
                MailError::Sdk("the message's body could not be read for the quote".into())
            }
            error => sdk(error),
        })?;
        Ok(OpenDraft::begun(self.context(), draft))
    }
}
