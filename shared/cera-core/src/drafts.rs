//! Drafts: saved, opened again, changed, sent or thrown away. The SDK keeps a draft in its store and saves it to
//! Proton from its queue, so a draft written offline reaches Proton when the account is online again.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_common::actions::draft::{AttachmentRemove, AttachmentUpload, Discard, Save};
use mail_common::datatypes::Disposition;
use mail_common::draft::attachments::{
    DraftAttachment, DraftAttachmentDispositionSwapError, DraftAttachmentError, DraftAttachmentRemoveError, DraftAttachmentState,
    DraftAttachmentUploadError,
};
use mail_common::MailUserContext;
use mail_common::models::Attachment;
use mail_common::datatypes::LocalMessageId;
use mail_common::draft::observers::{DraftSendResultWatcher, DraftSendResultWatcherMode};
use mail_common::draft::recipients::Recipient;
use mail_common::draft::{Draft, DraftActorOptions, DraftSyncStatus, RecipientGroupId};
use mail_common::models::MessageMimeType;
use mail_core_common::Origin;
use mail_core_common::models::Address;

use mail_common::ImagePolicy;
use mail_common::datatypes::attachment::ContentId;

use crate::actions::{Pending, failed};
use crate::bodies::Picture;
use crate::composer::Document;
use crate::core::OpenAccount;
use crate::mail::{MailError, SendFailure, Sent, sdk, send_and_wait};
use crate::recipients::{self, Field, Memory, RecipientWatch, Token, Wanted};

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
    /// Its local ID, for [`OpenDraft::detach`] and [`OpenDraft::retry`].
    pub id: u64,
    pub name: String,
    pub size: u64,
    /// Its type, as the SDK found it from its content ("image/png").
    pub mime: String,
    pub state: FileState,
    /// Whether it is a picture in the body (shown there, not in the list of files).
    pub inline: bool,
    /// A picture's content ID, by which the body shows it.
    pub cid: Option<String>,
    /// Whether it is a public key as Proton attaches one ("publickey - jane@example.com - 0x1A2B3C4D.asc"): the
    /// sender's own when it names the draft's address (`OpenDraft::attaches_public_key`), else a key forwarded.
    pub public_key: bool,
    /// It waits for the draft's first save, which takes it to Proton (the sender's key, a message forwarded as an
    /// attachment, before anything is saved): it holds no send, and nothing of it has gone yet.
    pub until_saved: bool,
}

impl DraftFile {
    /// Whether it is the public key of `address` as Proton names one ("publickey - jane@example.com - 0x1A2B3C4D.asc"):
    /// the sender's own when `address` is the draft's.
    pub fn is_public_key_of(&self, address: &str) -> bool {
        self.public_key
            && self
                .name
                .strip_prefix("publickey - ")
                .and_then(|rest| Some((rest.get(..address.len())?, rest.get(address.len()..)?)))
                .is_some_and(|(named, rest)| named.eq_ignore_ascii_case(address) && rest.starts_with(" - "))
    }

    /// Whether a send must wait for it: waiting its turn or being uploaded. Not a file waiting for the draft's first
    /// save (the SDK attaches the sender's key so, and Cera a message forwarded as an attachment): the send saves the
    /// draft first, which uploads it, and the send waits for that upload.
    pub fn on_its_way(&self) -> bool {
        self.state.in_flight() && !self.until_saved
    }
}

/// Where a draft's file is on its way to Proton.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    Waiting,
    Uploading,
    Uploaded,
    /// Out of reach; it goes when the account is online again.
    Offline,
    /// It failed, saying why in words; [`OpenDraft::retry`] tries it again.
    Failed(String),
}

impl FileState {
    /// Whether it is still on its way: waiting its turn or being uploaded (not offline, which waits for the network).
    pub fn in_flight(&self) -> bool {
        matches!(self, FileState::Waiting | FileState::Uploading)
    }
}

/// The most Proton sends in one message: 25 MB of files in all, pictures in the body counted (Proton's support page;
/// the SDK's `Attachment::MAX_ATTACHMENT_SIZE`), in Proton's megabytes of 1024 kilobytes.
pub const FILES_SIZE_LIMIT: u64 = Attachment::MAX_ATTACHMENT_SIZE;
/// The most files Proton sends in one message (`Attachment::MAX_ATTACHMENTS_PER_MESSAGE`).
pub const FILES_COUNT_LIMIT: usize = Attachment::MAX_ATTACHMENTS_PER_MESSAGE;

/// The type Proton gives a public key attached (`MimeType::application_pgp_keys`).
pub(crate) const PUBLIC_KEY_TYPE: &str = "application/pgp-keys";

/// Why a file is not attached, said before anything is copied or uploaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("{0} is a folder: only files can be attached")]
    Folder(String),
    #[error("{0} could not be read")]
    Unreadable(String),
    /// The files would make the message larger than Proton sends: `size` is what they would make it.
    #[error("{} would make the message {}: Proton sends at most 25 MB in one message", .names, over_words(*.size))]
    TooLarge { names: String, size: u64 },
    #[error("Proton sends at most 100 files in one message")]
    TooMany,
}

/// A size as Proton's apps say it, in units of 1024: "12 bytes", "3 KB", "2.4 MB".
pub fn size_words(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return if bytes == 1 { "1 byte".to_owned() } else { format!("{bytes} bytes") };
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if size < 10.0 && unit > 0 {
        format!("{:.1} {}", size, UNITS[unit]).replace(".0 ", " ")
    } else {
        format!("{} {}", size.round() as u64, UNITS[unit])
    }
}

/// A size over Proton's limit as a refusal says it: "26 MB", or "just over 25 MB" where it rounds to the limit.
fn over_words(size: u64) -> String {
    let words = size_words(size);
    if words == size_words(FILES_SIZE_LIMIT) { format!("just over {words}") } else { words }
}

/// Whether files `adding` (each name and size) fit beside the draft's files `present`, as Proton's limits allow.
pub fn room_for(present: &[DraftFile], adding: &[(String, u64)]) -> Result<(), Refusal> {
    if present.len() + adding.len() > FILES_COUNT_LIMIT {
        return Err(Refusal::TooMany);
    }
    let size = present.iter().map(|file| file.size).sum::<u64>() + adding.iter().map(|(_, size)| size).sum::<u64>();
    if size > FILES_SIZE_LIMIT {
        let names = match adding {
            [(name, _)] => name.clone(),
            _ => format!("These {} files", adding.len()),
        };
        return Err(Refusal::TooLarge { names, size });
    }
    Ok(())
}

/// Whether the files at `paths` may be attached beside the draft's files `present`: refused, with why, for a folder,
/// a file that cannot be read, or more than Proton sends. Reads only the files' sizes, so a composer can ask as a drag
/// of them comes over it, before anything is dropped.
pub fn room_for_paths(present: &[DraftFile], paths: &[&Path]) -> Result<(), Refusal> {
    let mut adding = Vec::new();
    for path in paths {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
        let found = std::fs::metadata(path).map_err(|_| Refusal::Unreadable(name.clone()))?;
        if found.is_dir() {
            return Err(Refusal::Folder(name));
        }
        adding.push((name, found.len()));
    }
    room_for(present, &adding)
}

/// Why a file did not reach Proton, in words.
fn upload_failure(error: &DraftAttachmentError) -> String {
    use DraftAttachmentUploadError as Upload;
    match error {
        DraftAttachmentError::Upload(upload) => match upload {
            Upload::Crypto(_) => "it could not be encrypted".to_owned(),
            Upload::TooManyAttachments => Refusal::TooMany.to_string(),
            Upload::MessageAlreadySent => "the message was sent already".to_owned(),
            Upload::AttachmentTooLarge | Upload::TotalAttachmentsTooLarge => {
                "Proton sends at most 25 MB in one message".to_owned()
            }
            Upload::StorageQuotaExceeded => "your Proton storage is full".to_owned(),
            Upload::Timeout => "Proton did not answer in time".to_owned(),
            Upload::Unexpected => "the SDK failed".to_owned(),
            Upload::Server(words) | Upload::BadRequest(words) => words.clone(),
        },
        DraftAttachmentError::DispositionSwap(swap) => match swap {
            DraftAttachmentDispositionSwapError::Server(words) | DraftAttachmentDispositionSwapError::BadRequest(words) => {
                words.clone()
            }
            _ => "it could not be moved in or out of the text".to_owned(),
        },
        DraftAttachmentError::Remove(remove) => match remove {
            DraftAttachmentRemoveError::Server(words) | DraftAttachmentRemoveError::BadRequest(words) => words.clone(),
            _ => "it could not be taken off".to_owned(),
        },
    }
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

/// Makes one of the draft's recipient lists the addresses `wanted`, in their order, keeping what it has: a name, a
/// state already checked, and a contact group whose members are still wanted (a group's address taken off goes
/// from the group, which `remove_single_recipient` would leave).
async fn set_addresses(draft: &Draft, memory: &Mutex<Memory>, field: Field, wanted: &[String]) -> Result<(), MailError> {
    let now = recipients::list(draft, field).await?;
    let wants = |email: &str| wanted.iter().any(|address| address.eq_ignore_ascii_case(email));
    let name = |single: &mail_common::draft::recipients::SingleRecipient| recipients::Address {
        name: single.display_name.as_ref().map(|name| name.as_clear_text_str().to_owned()).unwrap_or_default(),
        email: single.email.as_clear_text_str().to_owned(),
    };
    let mut kept: Vec<Wanted> = Vec::new();
    let mut groups_kept: Vec<&str> = Vec::new();
    for address in wanted {
        let same = |single: &mail_common::draft::recipients::SingleRecipient| single.email.as_clear_text_str().eq_ignore_ascii_case(address);
        let held = now.recipients().iter().find(|recipient| match recipient {
            Recipient::Single(single) => same(single),
            Recipient::Group(group) => group.recipients.iter().any(same),
        });
        match held {
            Some(Recipient::Single(single)) => kept.push(Wanted::Person(name(single))),
            Some(Recipient::Group(group)) => {
                // Its first address wanted brings the group, with every member still wanted.
                if !groups_kept.contains(&group.group_name.as_str()) {
                    groups_kept.push(group.group_name.as_str());
                    let members = group.recipients.iter().filter(|member| wants(member.email.as_clear_text_str())).map(name).collect();
                    kept.push(Wanted::Group { name: group.group_name.as_str().to_owned(), members, total: group.total_in_group });
                }
            }
            None => kept.push(Wanted::Person(recipients::Address { name: String::new(), email: address.clone() })),
        }
    }
    recipients::set(draft, memory, field, &kept).await
}

/// Whether `draft` is written as plain text, not HTML: the account's setting begins a draft so, a reply begins as
/// the message it answers is written, and the composer may switch it ([`OpenDraft::set_plain`]).
pub(crate) async fn writes_plain(draft: &Draft) -> Result<bool, MailError> {
    Ok(draft.mime_type().await.map_err(sdk)? == MessageMimeType::TextPlain)
}

/// `body` as `draft` is written: HTML, or plain text.
pub(crate) async fn written(draft: &Draft, body: &Document) -> Result<String, MailError> {
    Ok(if writes_plain(draft).await? { body.to_text() } else { body.to_html() })
}

async fn read_body(context: &MailUserContext, draft: &Draft) -> Result<Document, MailError> {
    let body = draft.body().await.map_err(sdk)?;
    let footer = footer(context).await;
    Ok(if writes_plain(draft).await? { plain_document(&body, &footer) } else { Document::from_html_footed(&body, &footer) })
}

/// Proton's footer as the person's settings make it ([`crate::composer::proton_footer`]), read from the store with no
/// request: `PMSignatureReferralLink` from the mail settings and the referral link from the user's settings. The SDK
/// keeps no `PMSignatureContent`, so Proton's own footer text is not known here; nothing more is asked for it.
pub(crate) async fn footer(context: &MailUserContext) -> String {
    let tether = context.user_stash().connection();
    let referral_on = mail_common::models::MailSettings::get_or_default(&tether).await.pm_signature_referral_link;
    let link = if referral_on {
        context.user_context().user_settings().await.ok().and_then(|settings| settings.referral).map(|referral| referral.link)
    } else {
        None
    };
    crate::composer::proton_footer(link.as_deref(), None)
}

/// A plain-text body as a document, the quoted original of a reply or a forward kept as a block that is never
/// rewritten. The SDK quotes a plain-text message with no marks, under its line "-------- Original Message --------"
/// (`compose::ORIGINAL_MESSAGE_BLOCK`), so read as lines the original would become paragraphs of one's own, to be
/// edited and written back as the person's (ARCHITECTURE.md, "Using the SDK"). Kept as `<pre>`, its text comes back
/// exactly as it was ([`Document::to_text`]).
pub(crate) fn plain_document(body: &str, footer: &str) -> Document {
    let marker = mail_common::draft::compose::ORIGINAL_MESSAGE_BLOCK;
    let at = body.match_indices(marker).map(|(at, _)| at).find(|&at| at == 0 || body[..at].ends_with('\n'));
    let Some(at) = at else {
        let mut document = Document::from_text(body);
        crate::composer::footer_of_plain(&mut document.blocks, footer);
        return document;
    };
    let (written, quoted) = body.split_at(at);
    let mut document = Document::from_text(written);
    crate::composer::footer_of_plain(&mut document.blocks, footer);
    let mut html = String::from("<pre class=\"protonmail_quote\">");
    for character in quoted.chars() {
        match character {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            other => html.push(other),
        }
    }
    html.push_str("</pre>");
    document.blocks.push(crate::composer::Block::Kept(crate::composer::Kept { kind: crate::composer::KeptKind::Quote, html }));
    document
}

/// Writes `fields` into `draft`, changing only what differs.
async fn write(draft: &Draft, memory: &Mutex<Memory>, fields: &DraftFields) -> Result<(), MailError> {
    set_addresses(draft, memory, Field::To, &fields.to).await?;
    set_addresses(draft, memory, Field::Cc, &fields.cc).await?;
    set_addresses(draft, memory, Field::Bcc, &fields.bcc).await?;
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
    /// What was found of its recipients (`cera_core::recipients`).
    memory: Arc<Mutex<Memory>>,
}

impl OpenDraft {
    /// A draft begun here (a reply, a forward), not yet saved.
    pub(crate) fn begun(context: &Arc<MailUserContext>, draft: Draft) -> Self {
        Self::new(context, draft, false)
    }

    pub(crate) fn context(&self) -> &Arc<MailUserContext> {
        &self.context
    }

    /// Makes the next [`OpenDraft::save`] go though the fields say what they said: something saved with them, not one
    /// of them, has changed (Request Read Receipt).
    pub(crate) fn save_due(&self) {
        self.saved.lock().expect("not poisoned").take();
    }

    pub(crate) fn draft(&self) -> &Draft {
        &self.draft
    }

    pub(crate) fn memory(&self) -> &Mutex<Memory> {
        &self.memory
    }

    /// Writes `fields` into it without saving it, with no request: what a draft begun here begins with, and what a
    /// composer had written since the last save when its draft is discarded, so the discard's Undo opens it as it was.
    pub async fn write_fields_unsaved(&self, fields: &DraftFields) -> Result<(), MailError> {
        write(&self.draft, &self.memory, fields).await
    }

    /// Writes `fields` into it as a save does, for a send that saves it from the queue itself.
    pub(crate) async fn write_fields(&self, fields: &DraftFields) -> Result<(), MailError> {
        write(&self.draft, &self.memory, fields).await?;
        self.saved.lock().expect("not poisoned").replace(fields.clone());
        self.at_proton.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn new(context: &Arc<MailUserContext>, draft: Draft, at_proton: bool) -> Self {
        Self {
            context: Arc::clone(context),
            draft,
            saved: Mutex::default(),
            at_proton: AtomicBool::new(at_proton),
            memory: Arc::default(),
        }
    }
}

/// How a draft is held open: its recipients checked as they are added (each address's keys, then how mail to it
/// goes), as Proton's apps hold one; saving stays Cera's, as one types ([`OpenDraft::save`]), so the SDK saves
/// nothing of its own accord.
pub(crate) fn options() -> DraftActorOptions {
    DraftActorOptions { address_validation_enabled: true, auto_save_every: None }
}

impl OpenAccount {
    /// A new draft from the account's default address, not saved yet.
    pub async fn new_draft(&self) -> Result<OpenDraft, MailError> {
        let draft = Draft::empty_ex(self.context(), options()).await.map_err(sdk)?;
        Ok(OpenDraft::new(self.context(), draft, false))
    }

    /// A new draft written from a `mailto:` link (`cera_core::outside::mailto`): its people, its subject and its text, from the
    /// account's default address, with that address's signature below the text. Like [`OpenAccount::new_draft`] it
    /// asks Proton nothing and is not saved: it goes to Proton only when the person saves or sends it, and one
    /// closed with nothing the link or the person wrote is thrown away. The sender, attachments and every other
    /// header of the link are never read.
    pub async fn new_draft_from_link(&self, link: &crate::outside::Mailto) -> Result<OpenDraft, MailError> {
        let draft = self.new_draft().await?;
        for (field, list) in [(Field::To, &link.to), (Field::Cc, &link.cc), (Field::Bcc, &link.bcc)] {
            let wanted: Vec<Wanted> = list.iter().filter_map(|text| recipients::address(text)).map(Wanted::Person).collect();
            if !wanted.is_empty() {
                draft.set_recipients(field, &wanted).await?;
            }
        }
        draft.set_subject(&link.subject).await?;
        let text = link.body.trim_end_matches('\n');
        if !text.is_empty() {
            let start = draft.fields().await?;
            let document = Document::from_text(&format!("{text}\n\n")).with_signature_of(&start.body);
            let body = written(&draft.draft, &document).await?;
            draft.draft.set_body(body).await.map_err(sdk)?;
        }
        Ok(draft)
    }

    /// A new draft from `email`, one of [`OpenAccount::sending_addresses`], saying `fields` with this address's signature in
    /// place of the one it had: a draft moved here from another account's address, as the composer's From does.
    /// Written as plain text when `plain`, as the draft it comes from was, whatever this account's setting begins a
    /// draft as: the SDK would write the body in the account's format, and a rich draft moved to an account that
    /// writes plain text would lose its formatting unasked. Gives the body as it now stands. Nothing goes to Proton
    /// until it is saved.
    pub async fn new_draft_with(&self, email: &str, fields: &DraftFields, plain: bool) -> Result<(OpenDraft, Document), MailError> {
        let draft = self.new_draft().await?;
        let start = draft.fields().await?;
        if writes_plain(&draft.draft).await? != plain {
            let mime = if plain { MessageMimeType::TextPlain } else { MessageMimeType::TextHtml };
            draft.draft.set_mime_type(mime).await.map_err(sdk)?;
        }
        let moved = DraftFields { body: fields.body.with_signature_of(&start.body), ..fields.clone() };
        let body = draft.change_sender(email, &moved).await?;
        Ok((draft, body))
    }

    /// The draft `id`, open for composing.
    pub async fn open_draft(&self, id: u64) -> Result<OpenDraft, MailError> {
        // Opened from Proton, the SDK wipes the extras it keeps beside the draft (`cera_core::extras`): read first,
        // put back after.
        let kept = crate::extras::kept(self.context(), id).await?;
        let (draft, synced) = Draft::open_ex(self.context(), LocalMessageId::from(id), options()).await.map_err(sdk)?;
        crate::extras::restore(self.context(), id, &kept).await?;
        let open = OpenDraft::new(self.context(), draft, true);
        {
            let mut memory = open.memory.lock().expect("not poisoned");
            (memory.password, memory.password_hint) = kept.password();
        }
        // Opened from Proton, the SDK checks every recipient; opened from the store (offline), it checks none, and
        // the store keeps no lock (and a check under way when it was saved, never finished). Checked here.
        if synced == DraftSyncStatus::Cached {
            recipients::recheck(&open.draft, &open.memory).await?;
        }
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
            body: read_body(&self.context, draft).await?,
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
        write(&self.draft, &self.memory, fields).await?;
        let queued = self.draft.save().await.map_err(sdk)?;
        self.saved.lock().expect("not poisoned").replace(fields.clone());
        self.at_proton.store(true, Ordering::Relaxed);
        Ok(Pending::new(finished, queued.id, failed::<Save>))
    }

    /// The recipients of `field` as tokens, each with how mail to it goes.
    pub async fn tokens(&self, field: Field) -> Result<Vec<Token>, MailError> {
        let list = recipients::list(&self.draft, field).await?;
        Ok(recipients::tokens(&list, &self.memory.lock().expect("not poisoned")))
    }

    /// Makes `field` hold `wanted`, token by token, each address once, at once and with no request: the SDK checks
    /// each new address in the background (its keys, once: an address taken off and put back is not looked up
    /// again), and [`OpenDraft::watch_recipients`] tells of what it finds. Saved with the next
    /// [`OpenDraft::save`], as the rest of the draft.
    pub async fn set_recipients(&self, field: Field, wanted: &[Wanted]) -> Result<(), MailError> {
        recipients::set(&self.draft, &self.memory, field, wanted).await
    }

    /// Makes the subject `subject`, at once and with no request: a new message about something (Email Attendees…,
    /// the event's title). Saved with the next [`OpenDraft::save`], as the rest of the draft.
    pub async fn set_subject(&self, subject: &str) -> Result<(), MailError> {
        if self.draft.subject().await.map_err(sdk)? != subject {
            self.draft.set_subject(subject.to_owned()).await.map_err(sdk)?;
        }
        Ok(())
    }

    /// The recipients as the SDK checks them: every field first, then each change. What could not be checked
    /// offline is checked again once the account is online.
    pub fn watch_recipients(&self) -> RecipientWatch {
        RecipientWatch {
            context: Arc::clone(&self.context),
            draft: self.draft.clone(),
            memory: Arc::clone(&self.memory),
            events: self.draft.subscribe(),
            started: false,
            online: self.context.connection_status().is_online(),
            tick: None,
            rechecked: None,
        }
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

    /// Whether it is written as plain text, so a composer offers no formatting.
    pub async fn writes_plain(&self) -> Result<bool, MailError> {
        writes_plain(&self.draft).await
    }

    /// Writes it as plain text, or as rich text (HTML), after writing `fields` into it, and gives the body as it now
    /// stands for the window to take up. Plain, the body is [`Document::to_text`] (an HTML quote by its lines, under
    /// the SDK's "Original Message" line, so it reads back as a quote) and the pictures in the text leave the draft at
    /// once, as Proton's web app takes them: the SDK would otherwise send them as files no one sees in the text. Rich,
    /// the text is kept as it was, a paragraph per line and the quote a kept block. The format is not among the
    /// fields, so the next [`OpenDraft::save`] goes even if they read the same: the SDK saves the format with the
    /// draft, and the send writes it. Nothing goes to Proton until it is saved (but pictures taken off a draft
    /// Proton has).
    pub async fn set_plain(&self, plain: bool, fields: &DraftFields) -> Result<Document, MailError> {
        if writes_plain(&self.draft).await? == plain {
            write(&self.draft, &self.memory, fields).await?;
            return read_body(&self.context, &self.draft).await;
        }
        let mime = if plain { MessageMimeType::TextPlain } else { MessageMimeType::TextHtml };
        self.draft.set_mime_type(mime).await.map_err(sdk)?;
        write(&self.draft, &self.memory, fields).await?;
        let body = read_body(&self.context, &self.draft).await?;
        if plain {
            self.detach_pictures_not_in(&body).await?;
        }
        self.forget_saved();
        Ok(body)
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
    /// old address's signature for the new one's where the signature is still as written, and the public key for
    /// the new address's when the draft carries one. Gives the body as it now stands, for the window to take up. Nothing goes to Proton
    /// until it is saved.
    pub async fn change_sender(&self, email: &str, fields: &DraftFields) -> Result<Document, MailError> {
        write(&self.draft, &self.memory, fields).await?;
        let old = self.sender().await?;
        if old != email {
            // The SDK swaps the key for the new address's only when the account's setting attaches one, and then
            // whether or not this draft carried it: the choice made for this draft stays, for the new address.
            let keyed = self.attaches_public_key().await?;
            self.draft.change_sender_address(email.to_owned()).await.map_err(sdk)?;
            self.public_key_as(keyed, email, Some(&old)).await?;
            // The sender is not among the fields: the next save must go even if they read the same.
            self.forget_saved();
        }
        read_body(&self.context, &self.draft).await
    }

    /// Whether the files at `paths` may be attached beside what the draft has, as Proton's limits allow: refused at
    /// once, before anything is copied, with why (a folder, a file that cannot be read, more than Proton sends).
    pub async fn room_for(&self, paths: &[&Path]) -> Result<(), MailError> {
        room_for_paths(&self.files().await?, paths).map_err(MailError::Attach)
    }

    /// Attaches the file at `path`: the SDK keeps a copy and uploads it from its queue, saving the draft first when
    /// Proton has none yet. A file over Proton's limits is refused here, before it is copied ([`OpenDraft::room_for`]):
    /// the SDK would refuse it only from its queue.
    pub async fn attach(&self, path: &Path) -> Result<Pending, MailError> {
        self.room_for(&[path]).await?;
        let address = self.draft.address_id().await.map_err(sdk)?;
        let mut tether = self.context.user_stash().connection();
        let file = Attachment::create_local(&self.context, address, Disposition::Attachment, path, None, &mut tether)
            .await
            .map_err(sdk)?;
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.add_attachment(&file).await.map_err(sdk)?;
        self.at_proton.store(true, Ordering::Relaxed);
        Ok(Pending::new(finished, queued, failed::<AttachmentUpload>))
    }

    /// Puts the picture at `path` in the body, as Proton's apps do (`add_inline`): the SDK keeps a copy and uploads
    /// it from its queue. Gives its content ID, for the document's [`crate::composer::Picture`]. Refused over Proton's
    /// limits as [`OpenDraft::attach`] is.
    pub async fn attach_picture(&self, path: &Path) -> Result<(String, Pending), MailError> {
        self.room_for(&[path]).await?;
        let address = self.draft.address_id().await.map_err(sdk)?;
        let mut tether = self.context.user_stash().connection();
        let picture = Attachment::create_local(&self.context, address, Disposition::Inline, path, None, &mut tether)
            .await
            .map_err(sdk)?;
        let cid = picture.content_id.clone().ok_or_else(|| MailError::Sdk("the picture has no content ID".to_owned()))?;
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.add_attachment(&picture).await.map_err(sdk)?;
        self.at_proton.store(true, Ordering::Relaxed);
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

    /// The SDK's list of the draft's files, read until two reads in a row agree. It reads the files and then their
    /// records (`DraftAttachment::build_list`), not at once, so a file whose removal ends between the two reads as
    /// there, uploaded, though it was hidden before and is gone after: a key just taken off by a From change showed
    /// again for one read, the composer's list flickering. Such a read has the file for one pass only, so the next two
    /// agree. Local reads: nothing is asked of Proton.
    async fn attachments_settled(&self) -> Result<Vec<DraftAttachment>, MailError> {
        let ids = |files: &[DraftAttachment]| files.iter().map(|file| file.metadata.local_id.map(|id| id.as_u64())).collect::<Vec<_>>();
        let mut last = self.draft.attachments().await.map_err(sdk)?;
        for _ in 0..4 {
            let next = self.draft.attachments().await.map_err(sdk)?;
            if ids(&next) == ids(&last) {
                return Ok(next);
            }
            last = next;
        }
        Ok(last)
    }

    /// The files attached, in the order they were attached; pictures in the body among them.
    pub async fn files(&self) -> Result<Vec<DraftFile>, MailError> {
        let files = self.attachments_settled().await?;
        // The SDK's list leaves out a picture's content ID, which its own record of the file has.
        let pictures: Vec<_> = files
            .iter()
            .filter(|file| file.metadata.disposition == Disposition::Inline)
            .filter_map(|file| file.metadata.local_id)
            .collect();
        let cids: std::collections::HashMap<u64, String> = if pictures.is_empty() {
            Default::default()
        } else {
            let tether = self.context.user_stash().connection();
            Attachment::find_by_ids(pictures, &tether)
                .await
                .map_err(sdk)?
                .into_iter()
                .filter_map(|found| Some((found.local_id?.as_u64(), found.content_id?.into_inner())))
                .collect()
        };
        Ok(files
            .into_iter()
            .map(|file| {
                let public_key = Attachment::is_public_key_attachment_filename(&file.metadata.filename)
                    && file.metadata.mime_type.to_string() == PUBLIC_KEY_TYPE;
                DraftFile {
                    cid: file.metadata.local_id.and_then(|id| cids.get(&id.as_u64()).cloned()),
                    id: file.metadata.local_id.map(|id| id.as_u64()).unwrap_or_default(),
                    name: file.metadata.filename,
                    size: file.metadata.size,
                    mime: file.metadata.mime_type.to_string(),
                    state: match &file.state {
                        DraftAttachmentState::Pending => FileState::Waiting,
                        DraftAttachmentState::Uploading => FileState::Uploading,
                        DraftAttachmentState::Uploaded => FileState::Uploaded,
                        DraftAttachmentState::Offline => FileState::Offline,
                        DraftAttachmentState::Error(error) => FileState::Failed(upload_failure(error)),
                    },
                    inline: file.metadata.disposition == Disposition::Inline,
                    until_saved: matches!(file.state, DraftAttachmentState::Pending) && (public_key || !self.at_proton()),
                    public_key,
                }
            })
            .collect())
    }

    /// Takes the file `file` off.
    pub async fn detach(&self, file: u64) -> Result<Pending, MailError> {
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.remove_attachment(file.into()).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued, failed::<AttachmentRemove>))
    }

    /// Takes out of its files the pictures `body` no longer shows: the SDK keeps a picture deleted from the text, and
    /// sends it as a file. A composer calls it on closing (and a send does it itself), not as each is deleted, so an
    /// undo can put a picture back. Gives how many went.
    pub async fn detach_pictures_not_in(&self, body: &Document) -> Result<usize, MailError> {
        let shown: Vec<String> = body
            .lines()
            .iter()
            .flat_map(|line| line.content.iter())
            .filter_map(|inline| match inline {
                crate::composer::Inline::Picture(picture) => Some(picture.cid.clone()),
                _ => None,
            })
            .collect();
        let mut gone = 0;
        for file in self.files().await? {
            if let (true, Some(cid)) = (file.inline, &file.cid)
                && !shown.contains(cid)
            {
                self.detach_picture(cid).await?;
                gone += 1;
            }
        }
        Ok(gone)
    }

    /// Tries the file `file` again, whose upload failed ([`FileState::Failed`]).
    pub async fn retry(&self, file: u64) -> Result<Pending, MailError> {
        let finished = crate::actions::Finished::new(&self.context);
        let queued = self.draft.retry_attachment_action(file.into()).await.map_err(sdk)?;
        Ok(Pending::new(finished, queued, failed::<AttachmentUpload>))
    }

    /// Whether its files let it be sent now: none failed, none still on its way. The SDK checks only once the send's
    /// turn in its queue comes: a failed upload then fails the send after the composer has closed, and a send queued
    /// behind an upload that never finishes waits with it, saying nothing. A file offline goes with the send, as the
    /// send waits for the network too.
    pub async fn files_ready(&self) -> Result<(), MailError> {
        for file in self.files().await? {
            if file.on_its_way() {
                return Err(MailError::Send(SendFailure::FileUploading(file.name)));
            }
            if let FileState::Failed(why) = file.state {
                return Err(MailError::Send(SendFailure::FileFailed { name: file.name, why }));
            }
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::{DraftFile, FileState, Refusal, plain_document, room_for, size_words};

    /// Sizes as Proton's apps say them, in units of 1024.
    #[test]
    fn sizes_read_as_protons_apps_say_them() {
        assert_eq!(size_words(1), "1 byte");
        assert_eq!(size_words(12), "12 bytes");
        assert_eq!(size_words(3 * 1024), "3 KB");
        assert_eq!(size_words(2_516_582), "2.4 MB");
        assert_eq!(size_words(26 * 1024 * 1024), "26 MB");
    }

    /// Proton's limits: 25 MB in all, the files there counted, and 100 files.
    #[test]
    fn files_fit_within_protons_limits() {
        let file = |size| DraftFile { id: 1, name: "a".into(), size, mime: String::new(), state: FileState::Uploaded, inline: false, cid: None, public_key: false, until_saved: false };
        let mb = 1024 * 1024;
        assert_eq!(room_for(&[file(20 * mb)], &[("b.pdf".into(), 5 * mb)]), Ok(()));
        assert_eq!(
            room_for(&[file(20 * mb)], &[("b.pdf".into(), 5 * mb + 1)]),
            Err(Refusal::TooLarge { names: "b.pdf".into(), size: 25 * mb + 1 })
        );
        let two = room_for(&[], &[("b".into(), 13 * mb), ("c".into(), 13 * mb)]).unwrap_err();
        assert_eq!(two.to_string(), "These 2 files would make the message 26 MB: Proton sends at most 25 MB in one message");
        let many: Vec<DraftFile> = (0..100).map(|_| file(1)).collect();
        assert_eq!(room_for(&many, &[("one more".into(), 1)]), Err(Refusal::TooMany));
    }
    /// The sender's own key is told from another address's, and from a file that only looks like one.
    #[test]
    fn a_key_is_the_senders_by_its_name() {
        let file = |name: &str, public_key| DraftFile {
            id: 1,
            name: name.to_owned(),
            size: 1,
            mime: String::new(),
            state: FileState::Uploaded,
            inline: false,
            cid: None,
            public_key,
            until_saved: false,
        };
        assert!(file("publickey - jane@example.com - 0x1A2B3C4D.asc", true).is_public_key_of("Jane@Example.com"));
        assert!(!file("publickey - jane@example.com - 0x1A2B3C4D.asc", true).is_public_key_of("jan@example.com"));
        assert!(!file("publickey - jane@example.com.evil - 0x1A2B3C4D.asc", true).is_public_key_of("jane@example.com"));
        assert!(!file("publickey - jane@example.com - 0x1A2B3C4D.asc", false).is_public_key_of("jane@example.com"));
        assert!(!file("publickey - é", true).is_public_key_of("jane@example.com"), "no panic on a short name");
    }

    use crate::composer::{Block, KeptKind};

    /// A plain-text reply's quote is a kept block, and comes back exactly as it was.
    #[test]
    fn a_plain_reply_keeps_its_quote_as_it_was() {
        let body = "Thanks!\n\nSent with Proton Mail.\n\n-------- Original Message --------\nOn Monday, Anna wrote:\n  two  spaces <kept> & so\n\nthe end";
        let document = plain_document(body, crate::composer::PROTON_FOOTER);
        assert!(matches!(document.blocks.last(), Some(Block::Kept(kept)) if kept.kind == KeptKind::Quote));
        assert!(!document.is_blank());
        assert_eq!(document.to_text(), body);
        // A body with no quote reads as lines.
        assert_eq!(plain_document("Hello\nthere", crate::composer::PROTON_FOOTER).to_text(), "Hello\nthere");
    }
}
