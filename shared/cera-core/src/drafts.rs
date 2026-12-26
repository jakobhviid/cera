//! Drafts: saved, opened again, changed, sent or thrown away. The SDK keeps a draft in its store and saves it to
//! Proton from its queue, so a draft written offline reaches Proton when the account is online again.

use std::time::Duration;

use mail_action_queue::observers::ActionAwaiter;
use mail_common::actions::draft::{Discard, Save};
use mail_common::datatypes::LocalMessageId;
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::recipients::{Recipient, RecipientEntry};
use mail_common::draft::{Draft, RecipientGroupId};
use mail_common::models::MessageMimeType;
use mail_core_common::Origin;

use crate::actions::{Pending, failed};
use crate::composer::Document;
use crate::core::OpenAccount;
use crate::mail::{MailError, Sent, sdk, send_and_wait};

/// What a draft says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftFields {
    /// The addresses it goes to.
    pub to: Vec<String>,
    pub subject: String,
    /// What the person writes, as the composer's document; written as HTML, or as plain text for an account that
    /// writes plain text.
    pub body: Document,
}

/// A draft saved in the store and on its way to Proton.
pub struct SavedDraft {
    /// Its local ID, for [`OpenAccount::draft`] and the rest.
    pub id: u64,
    pub pending: Pending,
}

async fn to_list(draft: &Draft) -> Result<Vec<String>, MailError> {
    let list = draft.to_list().await.map_err(sdk)?;
    Ok(list
        .recipients()
        .iter()
        .flat_map(|recipient| match recipient {
            Recipient::Single(single) => vec![single.email.as_clear_text_str().to_owned()],
            Recipient::Group(group) => {
                group.recipients.iter().map(|single| single.email.as_clear_text_str().to_owned()).collect()
            }
        })
        .collect())
}

/// Whether `draft` is written as plain text (the account's setting), not HTML.
pub(crate) async fn writes_plain(draft: &Draft) -> Result<bool, MailError> {
    Ok(draft.mime_type().await.map_err(sdk)? == MessageMimeType::TextPlain)
}

/// `body` as `draft` is written: HTML, or plain text.
pub(crate) async fn written(draft: &Draft, body: &Document) -> Result<String, MailError> {
    Ok(if writes_plain(draft).await? { body.to_text() } else { body.to_html() })
}

async fn read_body(draft: &Draft) -> Result<Document, MailError> {
    let body = draft.body().await.map_err(sdk)?;
    Ok(if writes_plain(draft).await? { Document::from_text(&body) } else { Document::from_html(&body) })
}

/// Writes `fields` into `draft`, changing only what differs.
async fn write(draft: &Draft, fields: &DraftFields) -> Result<(), MailError> {
    let now = to_list(draft).await?;
    for gone in now.iter().filter(|address| !fields.to.contains(address)) {
        draft.remove_single_recipient(RecipientGroupId::To, gone.as_str().into()).await.map_err(sdk)?;
    }
    for new in fields.to.iter().filter(|address| !now.contains(address)) {
        draft.add_single_recipient(RecipientGroupId::To, RecipientEntry::new(new)).await.map_err(sdk)?;
    }
    if draft.subject().await.map_err(sdk)? != fields.subject {
        draft.set_subject(fields.subject.clone()).await.map_err(sdk)?;
    }
    let body = written(draft, &fields.body).await?;
    if draft.body().await.map_err(sdk)? != body {
        draft.set_body(body).await.map_err(sdk)?;
    }
    Ok(())
}

impl OpenAccount {
    /// Saves a new draft from the account's default address.
    pub async fn save_draft(&self, fields: &DraftFields) -> Result<SavedDraft, MailError> {
        let draft = Draft::empty(self.context()).await.map_err(sdk)?;
        write(&draft, fields).await?;
        let pending = self.save(&draft).await?;
        let id = draft.message_id().await.map_err(sdk)?.ok_or_else(|| MailError::Sdk("the draft has no ID".into()))?;
        Ok(SavedDraft { id: id.as_u64(), pending })
    }

    /// What the draft `id` says.
    pub async fn draft(&self, id: u64) -> Result<DraftFields, MailError> {
        let (draft, _) = Draft::open(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        Ok(DraftFields {
            to: to_list(&draft).await?,
            subject: draft.subject().await.map_err(sdk)?,
            body: read_body(&draft).await?,
        })
    }

    /// Changes the draft `id` to say `fields`, and saves it.
    pub async fn update_draft(&self, id: u64, fields: &DraftFields) -> Result<Pending, MailError> {
        let (draft, _) = Draft::open(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        write(&draft, fields).await?;
        self.save(&draft).await
    }

    /// Sends the draft `id`, and waits until Proton has it (or refused it).
    pub async fn send_draft(&self, id: u64, wait: Duration) -> Result<Sent, MailError> {
        let context = self.context();
        let results = DraftSendResultWatcher::new(context.user_stash().clone(), DraftSendResultWatcherMode::SentOnly)
            .await
            .map_err(sdk)?;
        let (draft, _) = Draft::open(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        send_and_wait(draft, results, wait).await
    }

    /// Throws the draft `id` away, here and at Proton.
    pub async fn discard_draft(&self, id: u64) -> Result<Pending, MailError> {
        // By ID, not through `Draft::open`: opening a synced draft fetches it from Proton first, a request for nothing.
        let queue = self.context().action_queue();
        let tether = self.context().user_stash().connection();
        let finished = ActionAwaiter::new(queue);
        let queued = Draft::action_discard(LocalMessageId::from(id), &tether, queue, Origin::App).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued.id, failed::<Discard>))
    }

    async fn save(&self, draft: &Draft) -> Result<Pending, MailError> {
        let finished = ActionAwaiter::new(self.context().action_queue());
        let queued = draft.save().await.map_err(sdk)?;
        Ok(Pending::new(finished, queued.id, failed::<Save>))
    }
}
