//! Drafts: saved, opened again, changed, sent or thrown away. The SDK keeps a draft in its store and saves it to
//! Proton from its queue, so a draft written offline reaches Proton when the account is online again.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_common::actions::draft::{AttachmentRemove, AttachmentUpload, Discard, Save};
use mail_common::datatypes::Disposition;
use mail_common::draft::attachments::DraftAttachmentState;
use mail_common::MailUserContext;
use mail_common::models::Attachment;
use mail_common::datatypes::LocalMessageId;
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::recipients::{Recipient, RecipientEntry};
use mail_common::draft::{Draft, RecipientGroupId};
use mail_common::models::MessageMimeType;
use mail_core_common::Origin;
use mail_core_common::models::Address;

use mail_common::ImagePolicy;
use mail_common::datatypes::attachment::ContentId;

use crate::actions::{Pending, failed};
use crate::bodies::Picture;
use crate::composer::Document;
use crate::core::OpenAccount;
use crate::mail::{MailError, Sent, sdk, send_and_wait};

/// What a draft says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftFields {
    /// The addresses it goes to.
    pub to: Vec<String>,
    /// The addresses it goes to as a copy, seen by all.
    pub cc: Vec<String>,
    /// The addresses it goes to as a copy no one else sees.
    pub bcc: Vec<String>,
    pub subject: String,
    /// What the person writes, as the composer's document; written as HTML, or as plain text for an account that
    /// writes plain text.
    pub body: Document,
}

impl DraftFields {
    /// Whether nothing is written in it: no recipient, no subject, and a body with nothing the person wrote (the
    /// signature alone). A composer closing on such a draft throws it away (DESIGN.md, "The composer").
    pub fn is_blank(&self) -> bool {
        self.to.is_empty()
            && self.cc.is_empty()
            && self.bcc.is_empty()
            && self.subject.trim().is_empty()
            && self.body.is_blank()
    }
}

impl DraftFields {
    /// Whether `other` says the same, the bodies compared as the model reads them (runs merged), so a body read back
    /// from a composer's view matches the one it was shown from.
    pub fn says_the_same(&self, other: &DraftFields) -> bool {
        self.to == other.to
            && self.cc == other.cc
            && self.bcc == other.bcc
            && self.subject == other.subject
            && self.body.normalized() == other.body.normalized()
    }
}

/// The subject the SDK gives a draft saved without one (`compose::DEFAULT_SUBJECT`), written into the draft itself.
const NO_SUBJECT: &str = "(No Subject)";

/// A file attached to a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFile {
    /// Its local ID, for [`OpenAccount::detach`].
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub state: FileState,
    /// Whether it is a picture in the body (shown there, not in the list of files).
    pub inline: bool,
}

/// Where a draft's file is on its way to Proton.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    Waiting,
    Uploading,
    Uploaded,
    /// Out of reach; it goes when the account is online again.
    Offline,
    /// It failed, in the SDK's words.
    Failed(String),
}

/// An address a draft can go from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenderAddress {
    pub email: String,
    /// The name it shows (Proton's display name for the address).
    pub name: String,
}

/// A draft saved in the store and on its way to Proton.
pub struct SavedDraft {
    /// Its local ID, for [`OpenAccount::draft`] and the rest.
    pub id: u64,
    pub pending: Pending,
}

/// The addresses in one of the draft's recipient lists, a group's members each.
async fn addresses(draft: &Draft, group: RecipientGroupId) -> Result<Vec<String>, MailError> {
    let list = match group {
        RecipientGroupId::To => draft.to_list().await,
        RecipientGroupId::Cc => draft.cc_list().await,
        RecipientGroupId::Bcc => draft.bcc_list().await,
    }
    .map_err(sdk)?;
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

/// Makes one of the draft's recipient lists `wanted`, removing and adding only what differs.
async fn set_addresses(draft: &Draft, group: RecipientGroupId, wanted: &[String]) -> Result<(), MailError> {
    let now = addresses(draft, group).await?;
    for gone in now.iter().filter(|address| !wanted.contains(address)) {
        draft.remove_single_recipient(group, gone.as_str().into()).await.map_err(sdk)?;
    }
    for new in wanted.iter().filter(|address| !now.contains(address)) {
        draft.add_single_recipient(group, RecipientEntry::new(new)).await.map_err(sdk)?;
    }
    Ok(())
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
    set_addresses(draft, RecipientGroupId::To, &fields.to).await?;
    set_addresses(draft, RecipientGroupId::Cc, &fields.cc).await?;
    set_addresses(draft, RecipientGroupId::Bcc, &fields.bcc).await?;
    if draft.subject().await.map_err(sdk)? != fields.subject {
        draft.set_subject(fields.subject.clone()).await.map_err(sdk)?;
    }
    let body = written(draft, &fields.body).await?;
    if draft.body().await.map_err(sdk)? != body {
        draft.set_body(body).await.map_err(sdk)?;
    }
    Ok(())
}

/// A draft open for composing: what a composer window holds. Opening a draft Proton has fetches it once; everything
/// after works on the SDK's copy, which it saves to Proton from its queue.
pub struct OpenDraft {
    context: Arc<MailUserContext>,
    draft: Draft,
    /// What it said when last saved (or opened), so a save with nothing changed asks Proton nothing.
    saved: Mutex<Option<DraftFields>>,
    /// Whether Proton has a copy, or will: opened from Drafts, or saved once.
    at_proton: AtomicBool,
}

impl OpenDraft {
    fn new(context: &Arc<MailUserContext>, draft: Draft, at_proton: bool) -> Self {
        Self { context: Arc::clone(context), draft, saved: Mutex::default(), at_proton: AtomicBool::new(at_proton) }
    }
}

impl OpenAccount {
    /// A new draft from the account's default address, not saved yet.
    pub async fn new_draft(&self) -> Result<OpenDraft, MailError> {
        let draft = Draft::empty(self.context()).await.map_err(sdk)?;
        Ok(OpenDraft::new(self.context(), draft, false))
    }

    /// A new draft from `email`, one of [`OpenAccount::sending_addresses`], saying `fields` with this address's signature in
    /// place of the one it had: a draft moved here from another account's address, as the composer's From does.
    /// Gives the body as it now stands. Nothing goes to Proton until it is saved.
    pub async fn new_draft_with(&self, email: &str, fields: &DraftFields) -> Result<(OpenDraft, Document), MailError> {
        let draft = self.new_draft().await?;
        let start = draft.fields().await?;
        let moved = DraftFields { body: fields.body.with_signature_of(&start.body), ..fields.clone() };
        let body = draft.change_sender(email, &moved).await?;
        Ok((draft, body))
    }

    /// The draft `id`, open for composing.
    pub async fn open_draft(&self, id: u64) -> Result<OpenDraft, MailError> {
        let (draft, _) = Draft::open(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        let open = OpenDraft::new(self.context(), draft, true);
        let fields = open.fields().await?;
        open.saved.lock().expect("not poisoned").replace(fields);
        Ok(open)
    }

    /// The addresses the account sends from, its default first (where a new draft goes from), then the rest in
    /// Proton's order: the composer's From for every account. Read from the store, with no request and no draft.
    pub async fn sending_addresses(&self) -> Result<Vec<SenderAddress>, MailError> {
        let tether = self.context().user_stash().connection();
        let mut addresses = Address::all_send_enabled(&tether).await.map_err(sdk)?;
        let default = self.context().user_context().address_service().find_valid_sender_address().await.map_err(sdk)?;
        if let Some(default) = default
            && let Some(at) = addresses.iter().position(|address| address.email == default.email)
        {
            let first = addresses.remove(at);
            addresses.insert(0, first);
        }
        Ok(addresses.into_iter().map(|address| SenderAddress { email: address.email, name: address.display_name }).collect())
    }

    /// Saves a new draft from the account's default address.
    pub async fn save_draft(&self, fields: &DraftFields) -> Result<SavedDraft, MailError> {
        let draft = self.new_draft().await?;
        let pending = draft.save(fields).await?;
        Ok(SavedDraft { id: draft.id().await?, pending })
    }

    /// What the draft `id` says.
    pub async fn draft(&self, id: u64) -> Result<DraftFields, MailError> {
        self.open_draft(id).await?.fields().await
    }

    /// Changes the draft `id` to say `fields`, and saves it.
    pub async fn update_draft(&self, id: u64, fields: &DraftFields) -> Result<Pending, MailError> {
        self.open_draft(id).await?.save(fields).await
    }

    /// Sends the draft `id`, and waits until Proton has it (or refused it).
    pub async fn send_draft(&self, id: u64, wait: Duration) -> Result<Sent, MailError> {
        self.open_draft(id).await?.send(wait).await
    }

    /// Throws the draft `id` away, here and at Proton.
    pub async fn discard_draft(&self, id: u64) -> Result<Pending, MailError> {
        // By ID, not through `Draft::open`: opening a synced draft fetches it from Proton first, a request for nothing.
        let queue = self.context().action_queue();
        let tether = self.context().user_stash().connection();
        let finished = crate::actions::Finished::new(self.context());
        let queued = Draft::action_discard(LocalMessageId::from(id), &tether, queue, Origin::App).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued.id, failed::<Discard>))
    }
}

impl OpenDraft {
    /// Its local ID, for [`OpenAccount::open_draft`] and the rest; it has one once saved.
    pub async fn id(&self) -> Result<u64, MailError> {
        let id = self.draft.message_id().await.map_err(sdk)?;
        Ok(id.ok_or_else(|| MailError::Sdk("the draft has no ID".into()))?.as_u64())
    }

    /// What it says. A draft saved without a subject reads with none, though the SDK wrote Proton's "(No Subject)"
    /// into it, so a composer never shows those words as if typed.
    pub async fn fields(&self) -> Result<DraftFields, MailError> {
        let draft = &self.draft;
        let subject = draft.subject().await.map_err(sdk)?;
        Ok(DraftFields {
            to: addresses(draft, RecipientGroupId::To).await?,
            cc: addresses(draft, RecipientGroupId::Cc).await?,
            bcc: addresses(draft, RecipientGroupId::Bcc).await?,
            subject: if subject == NO_SUBJECT { String::new() } else { subject },
            body: read_body(draft).await?,
        })
    }

    /// Makes it say `fields`, changing only what differs, and saves it, from the SDK's queue: a save queued while the
    /// one before has not reached Proton replaces it. When it says what it said at the last save (or when it opened),
    /// nothing is queued and Proton is asked nothing.
    pub async fn save(&self, fields: &DraftFields) -> Result<Pending, MailError> {
        let finished = crate::actions::Finished::new(&self.context);
        if self.saved.lock().expect("not poisoned").as_ref().is_some_and(|saved| saved.says_the_same(fields)) {
            return Ok(Pending::none(finished, failed::<Save>));
        }
        write(&self.draft, fields).await?;
        let queued = self.draft.save().await.map_err(sdk)?;
        self.saved.lock().expect("not poisoned").replace(fields.clone());
        self.at_proton.store(true, Ordering::Relaxed);
        Ok(Pending::new(finished, queued.id, failed::<Save>))
    }

    /// Forgets what was saved last, so the next [`OpenDraft::save`] saves even if nothing changed: after a save
    /// Proton refused, to try it again.
    pub fn forget_saved(&self) {
        self.saved.lock().expect("not poisoned").take();
    }

    /// Whether Proton has a copy of it, or will once online: it was opened from Drafts, or saved here. Delete Draft
    /// asks first only then (DESIGN.md, "The composer").
    pub fn at_proton(&self) -> bool {
        self.at_proton.load(Ordering::Relaxed)
    }

    /// Whether the account reaches Proton now, as the SDK last found: a save waiting while it does not is waiting
    /// to be online.
    pub fn online(&self) -> bool {
        self.context.connection_status().is_online()
    }

    /// Whether it is written as plain text (the account's setting), so a composer offers no formatting.
    pub async fn writes_plain(&self) -> Result<bool, MailError> {
        writes_plain(&self.draft).await
    }

    /// Throws it away: here and at Proton when Proton has it; one never saved leaves the store with no request.
    pub async fn discard(&self) -> Result<Pending, MailError> {
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.discard().await.map_err(sdk)?;
        Ok(Pending::new(finished, queued.id, failed::<Discard>))
    }

    /// The address it goes from.
    pub async fn sender(&self) -> Result<String, MailError> {
        self.draft.sender().await.map_err(sdk)
    }

    /// The addresses it can go from: the account's addresses that send, in Proton's order, and the alias it was
    /// written to first if it is a reply to one (`name+alias@`).
    pub async fn senders(&self) -> Result<Vec<SenderAddress>, MailError> {
        let addresses = self.draft.sender_addresses().await.map_err(sdk)?;
        Ok(addresses.into_iter().map(|address| SenderAddress { email: address.email, name: address.display_name }).collect())
    }

    /// Makes it go from `email`, one of [`OpenDraft::senders`], after writing `fields` into it: the SDK swaps the
    /// old address's signature for the new one's where the signature is still as written, and its public key if
    /// the account attaches one. Gives the body as it now stands, for the window to take up. Nothing goes to Proton
    /// until it is saved.
    pub async fn change_sender(&self, email: &str, fields: &DraftFields) -> Result<Document, MailError> {
        write(&self.draft, fields).await?;
        if self.sender().await? != email {
            self.draft.change_sender_address(email.to_owned()).await.map_err(sdk)?;
            // The sender is not among the fields: the next save must go even if they read the same.
            self.forget_saved();
        }
        read_body(&self.draft).await
    }

    /// Attaches the file at `path`: the SDK keeps a copy and uploads it from its queue.
    pub async fn attach(&self, path: &Path) -> Result<Pending, MailError> {
        let address = self.draft.address_id().await.map_err(sdk)?;
        let mut tether = self.context.user_stash().connection();
        let file = Attachment::create_local(&self.context, address, Disposition::Attachment, path, None, &mut tether)
            .await
            .map_err(sdk)?;
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.add_attachment(&file).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued, failed::<AttachmentUpload>))
    }

    /// Puts the picture at `path` in the body, as Proton's apps do (`add_inline`): the SDK keeps a copy and uploads
    /// it from its queue. Gives its content ID, for the document's [`crate::composer::Picture`].
    pub async fn attach_picture(&self, path: &Path) -> Result<(String, Pending), MailError> {
        let address = self.draft.address_id().await.map_err(sdk)?;
        let mut tether = self.context.user_stash().connection();
        let picture = Attachment::create_local(&self.context, address, Disposition::Inline, path, None, &mut tether)
            .await
            .map_err(sdk)?;
        let cid = picture.content_id.clone().ok_or_else(|| MailError::Sdk("the picture has no content ID".to_owned()))?;
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.add_attachment(&picture).await.map_err(sdk)?;
        Ok((cid.into_inner(), Pending::new(finished, queued, failed::<AttachmentUpload>)))
    }

    /// Takes the picture `cid` out of the draft's files, once the composer has taken it out of the body.
    pub async fn detach_picture(&self, cid: &str) -> Result<Pending, MailError> {
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.remove_attachment_with_cid(ContentId::from(cid.to_owned())).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued, failed::<AttachmentRemove>))
    }

    /// A picture the body shows at `url`, for the composer's own URL scheme: one of the draft's own (`cid:`, from
    /// the SDK's copy, so a picture just put in shows before it reaches Proton), or one from the web through Proton's
    /// image proxy when the person has it on.
    pub async fn picture(&self, url: &str) -> Result<Picture, MailError> {
        let loaded = self.draft.load_image(url.to_owned(), ImagePolicy::Safe).await.map_err(sdk)?;
        Ok(Picture { data: loaded.data, mime: loaded.mime })
    }

    /// The files attached.
    pub async fn files(&self) -> Result<Vec<DraftFile>, MailError> {
        Ok(self
            .draft
            .attachments()
            .await
            .map_err(sdk)?
            .into_iter()
            .map(|file| DraftFile {
                id: file.metadata.local_id.map(|id| id.as_u64()).unwrap_or_default(),
                name: file.metadata.filename,
                size: file.metadata.size,
                state: match file.state {
                    DraftAttachmentState::Pending => FileState::Waiting,
                    DraftAttachmentState::Uploading => FileState::Uploading,
                    DraftAttachmentState::Uploaded => FileState::Uploaded,
                    DraftAttachmentState::Offline => FileState::Offline,
                    DraftAttachmentState::Error(error) => FileState::Failed(format!("{error:?}")),
                },
                inline: file.metadata.disposition == Disposition::Inline,
            })
            .collect())
    }

    /// Takes the file `file` off.
    pub async fn detach(&self, file: u64) -> Result<Pending, MailError> {
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.remove_attachment(file.into()).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued, failed::<AttachmentRemove>))
    }

    /// Sends it, and waits until Proton has it (or refused it).
    pub async fn send(self, wait: Duration) -> Result<Sent, MailError> {
        let results =
            DraftSendResultWatcher::new(self.context.user_stash().clone(), DraftSendResultWatcherMode::SentOnly)
                .await
                .map_err(sdk)?;
        send_and_wait(self.draft, results, wait).await
    }
}
