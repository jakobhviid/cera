//! Proton's extras on a draft (DESIGN.md, "The composer"): a password for recipients outside Proton, who open the
//! message on Proton's page with it, and a time the message expires, in Proton's mailboxes and on its page.
//!
//! The SDK keeps the extras only in its store, beside the draft, never at Proton (Proton's draft holds neither), and
//! opening a draft that Proton has wipes them as it takes Proton's copy: a draft closed and opened again would lose
//! its password and expiry without a word, and be sent without them. `OpenAccount::open_draft` keeps them across the
//! opening ([`Kept`]).
//!
//! An expiry reaches only those whose mail Proton keeps: Proton's own addresses, and outside recipients while the
//! message has a password. To the rest the message goes all the same and stays; [`OpenDraft::expiry_reach`] names
//! them, and a send is refused until the person has seen them ([`OpenDraft::accept_unexpiring`]).
//!
//! The sender's public key goes as a file ("publickey - jane@example.com - 0x1A2B3C4D.asc"), as the SDK attaches it
//! to a new draft, a reply and a forward when the account's setting says so (`MailSettings::attach_public_key`): the
//! account's setting is the default, and [`OpenDraft::set_public_key`] makes one draft differ, with the SDK's own
//! steps. Being a file of the draft, the choice is kept with it at Proton, and the send carries it.

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Local, TimeZone as _};
use mail_common::actions::draft::AttachmentRemove;
use mail_common::datatypes::LocalMessageId;
use mail_common::draft::{
    DraftExpirationTime, Error as DraftError, ExpirationError, MIN_EXPIRATION_TIME_SECONDS, MIN_PASSWORD_LEN, PasswordError,
};
use mail_common::models::{Attachment, DraftAttachmentMetadata, DraftMetadata};
use mail_common::{MailContextError, MailUserContext};
use mail_core_api::services::proton::PrivateEmail;
use mail_core_common::db::account::EncryptedPassword;
use mail_core_common::models::{Address, ModelIdExtension as _};
use mail_stash::orm::Model as _;

use crate::actions::{Pending, failed};
use crate::drafts::{DraftFile, OpenDraft};
use crate::mail::{MailError, SendFailure, sdk};

/// The longest Proton keeps an expiring message: 28 days.
pub const EXPIRY_MOST: u64 = 28 * 24 * 60 * 60;
/// The soonest an expiry may be, from the send: 15 minutes (`MIN_EXPIRATION_TIME_SECONDS`).
pub const EXPIRY_LEAST: u64 = MIN_EXPIRATION_TIME_SECONDS;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or_default()
}

/// When a message expires, as the composer offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expiry {
    Never,
    /// An hour, a day or three days after it is sent: Proton's own choices, counted from the send.
    OneHour,
    OneDay,
    ThreeDays,
    /// At a time (seconds since the Unix epoch): a week from when it was chosen, or a time of one's own.
    At(u64),
}

impl Expiry {
    /// How long after the send a counted choice expires, in seconds.
    pub fn after_send(self) -> Option<u64> {
        match self {
            Expiry::OneHour => Some(60 * 60),
            Expiry::OneDay => Some(24 * 60 * 60),
            Expiry::ThreeDays => Some(3 * 24 * 60 * 60),
            Expiry::Never | Expiry::At(_) => None,
        }
    }

    fn from_sdk(time: DraftExpirationTime) -> Self {
        match time {
            DraftExpirationTime::Never => Expiry::Never,
            DraftExpirationTime::OneHour => Expiry::OneHour,
            DraftExpirationTime::OneDay => Expiry::OneDay,
            DraftExpirationTime::ThreeDays => Expiry::ThreeDays,
            DraftExpirationTime::Custom(at) => Expiry::At(at.timestamp().max(0) as u64),
        }
    }

    fn to_sdk(self) -> Result<DraftExpirationTime, MailError> {
        Ok(match self {
            Expiry::Never => DraftExpirationTime::Never,
            Expiry::OneHour => DraftExpirationTime::OneHour,
            Expiry::OneDay => DraftExpirationTime::OneDay,
            Expiry::ThreeDays => DraftExpirationTime::ThreeDays,
            Expiry::At(at) => DraftExpirationTime::Custom(
                Local.timestamp_opt(at as i64, 0).single().ok_or(MailError::Unsupported("that time"))?,
            ),
        })
    }
}

/// Who an expiry reaches: the recipients it does not (outside Proton with no password: the message stays in their
/// mailbox), and those not checked yet (offline, or being checked), so it is not yet known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpiryReach {
    pub unreached: Vec<String>,
    pub unchecked: Vec<String>,
}

/// Why an extra was not set, said before anything is kept.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtraRefusal {
    #[error("the password must have at least 8 characters")]
    PasswordTooShort,
    #[error("choose a time at least 15 minutes from now")]
    ExpiryTooSoon,
    #[error("Proton keeps an expiring message at most 28 days")]
    ExpiryTooLate,
}

/// The password a draft has, as a composer shows it: never the password itself, only that there is one and its hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Password {
    pub hint: Option<String>,
}

/// The extras of a draft in the store, read before the SDK opens it, to be put back if the opening wiped them: as
/// the store keeps them (the password encrypted with the session's key), so nothing is decrypted to keep them.
pub(crate) struct Kept {
    password: Option<EncryptedPassword>,
    hint: Option<String>,
    expiry: DraftExpirationTime,
}

/// What the store keeps of the draft `id`'s extras.
pub(crate) async fn kept(context: &MailUserContext, id: u64) -> Result<Kept, MailError> {
    let tether = context.user_stash().connection();
    let found = DraftMetadata::find_by_message_id(LocalMessageId::from(id), &tether).await.map_err(sdk)?;
    Ok(match found {
        Some(metadata) => Kept {
            password: metadata.password.clone(),
            hint: metadata.password_hint.clone(),
            expiry: metadata.expiration_time(),
        },
        None => Kept { password: None, hint: None, expiry: DraftExpirationTime::Never },
    })
}

impl Kept {
    /// Whether the draft has a password, and its hint, as the store kept them.
    pub(crate) fn password(&self) -> (bool, Option<String>) {
        (self.password.is_some(), self.hint.clone().filter(|hint| !hint.trim().is_empty()))
    }
}

/// Puts back what opening the draft `id` wiped of `kept`.
pub(crate) async fn restore(context: &MailUserContext, id: u64, kept: &Kept) -> Result<(), MailError> {
    if kept.password.is_none() && kept.expiry == DraftExpirationTime::Never {
        return Ok(());
    }
    let mut tether = context.user_stash().connection();
    let Some(mut now) = DraftMetadata::find_by_message_id(LocalMessageId::from(id), &tether).await.map_err(sdk)? else {
        return Ok(());
    };
    let mut changed = false;
    if now.password.is_none() && kept.password.is_some() {
        now.password = kept.password.clone();
        now.password_hint = kept.hint.clone();
        changed = true;
    }
    if now.expiration_time() == DraftExpirationTime::Never && kept.expiry != DraftExpirationTime::Never {
        now.set_expiration_time(kept.expiry);
        changed = true;
    }
    if changed {
        tether.write_tx(async |tx| now.save(tx).await).await.map_err(sdk)?;
    }
    Ok(())
}

impl OpenDraft {
    /// The draft's password for outside recipients, if it has one: only its hint, never the password, from what was
    /// read as it opened and set since, so nothing is decrypted (the session's key is in the keyring).
    pub async fn password(&self) -> Result<Option<Password>, MailError> {
        let memory = self.memory().lock().expect("not poisoned");
        Ok(memory.password.then(|| Password { hint: memory.password_hint.clone() }))
    }

    /// Gives the message a password: recipients outside Proton with no key of theirs get a link to Proton's page and
    /// open it there with the password (and see `hint`). Proton wants eight characters at least, refused here in
    /// words before the SDK's own refusal. Kept with the draft in the store, and across its opening again.
    pub async fn set_password(&self, password: &str, hint: Option<&str>) -> Result<(), MailError> {
        if password.chars().count() < MIN_PASSWORD_LEN {
            return Err(MailError::Extra(ExtraRefusal::PasswordTooShort));
        }
        let hint = hint.map(str::trim).filter(|hint| !hint.is_empty()).map(str::to_owned);
        let hint_kept = hint.clone();
        self.draft().set_password(password, hint).await.map_err(|error| match error {
            MailContextError::Draft(DraftError::Password(PasswordError::PasswordTooShort)) => {
                MailError::Extra(ExtraRefusal::PasswordTooShort)
            }
            error => sdk(error),
        })?;
        let mut memory = self.memory().lock().expect("not poisoned");
        memory.password = true;
        memory.password_hint = hint_kept;
        Ok(())
    }

    /// Takes the password off: outside recipients get the message as plain mail again.
    pub async fn remove_password(&self) -> Result<(), MailError> {
        self.draft().remove_password().await.map_err(sdk)?;
        let mut memory = self.memory().lock().expect("not poisoned");
        memory.password = false;
        memory.password_hint = None;
        Ok(())
    }

    /// When it expires: from the store, as kept with the draft.
    pub async fn expiry(&self) -> Result<Expiry, MailError> {
        Ok(Expiry::from_sdk(self.draft().expiration_time().await.map_err(sdk)?))
    }

    /// Makes it expire `expiry`, in Proton's mailboxes and on its page. A time of one's own is refused here unless it
    /// is at least 15 minutes and at most 28 days away: the SDK measures its 28 days from the time chosen rather than
    /// from now, so it would let any time through, and Proton would refuse it only at the send.
    pub async fn set_expiry(&self, expiry: Expiry) -> Result<(), MailError> {
        if let Expiry::At(at) = expiry {
            if at < now() + EXPIRY_LEAST {
                return Err(MailError::Extra(ExtraRefusal::ExpiryTooSoon));
            }
            if at > now() + EXPIRY_MOST {
                return Err(MailError::Extra(ExtraRefusal::ExpiryTooLate));
            }
        }
        self.draft().set_expiration_time(expiry.to_sdk()?).await.map_err(|error| match error {
            MailContextError::Draft(DraftError::Expiration(ExpirationError::ExpirationTimeLessThan15Min | ExpirationError::ExpirationTimeInThePast)) => {
                MailError::Extra(ExtraRefusal::ExpiryTooSoon)
            }
            MailContextError::Draft(DraftError::Expiration(ExpirationError::ExpirationTimeExceeds28Days)) => {
                MailError::Extra(ExtraRefusal::ExpiryTooLate)
            }
            error => sdk(error),
        })?;
        self.memory().lock().expect("not poisoned").unexpiring.clear();
        Ok(())
    }

    /// Who the expiry reaches, as the SDK's checks of the recipients found (`validate_expiration_feature`): with a
    /// password, outside recipients are reached too. Nothing for a draft that does not expire.
    pub async fn expiry_reach(&self) -> Result<ExpiryReach, MailError> {
        if self.expiry().await? == Expiry::Never {
            return Ok(ExpiryReach::default());
        }
        let report = self.draft().validate_expiration_feature().await.map_err(sdk)?;
        let sorted = |set: std::collections::HashSet<PrivateEmail>| {
            let mut all: Vec<String> = set.into_iter().map(PrivateEmail::into_clear_text_string).collect();
            all.sort();
            all
        };
        // With a password, the SDK's report leaves outside recipients out altogether, neither reached nor not: they
        // are reached, by Proton's page.
        if self.memory().lock().expect("not poisoned").password {
            return Ok(ExpiryReach { unreached: Vec::new(), unchecked: Vec::new() });
        }
        Ok(ExpiryReach { unreached: sorted(report.unsupported), unchecked: sorted(report.unknown) })
    }

    /// The person has seen that `addresses` cannot receive an expiring message, and sends to them all the same: the
    /// next send goes as long as no one else is unreached. Changing the expiry asks again.
    pub fn accept_unexpiring(&self, addresses: &[String]) {
        self.memory().lock().expect("not poisoned").unexpiring = addresses.to_vec();
    }

    /// The expiry as a send at `at` (none for now) should carry it, checked first: refused while it would not reach
    /// someone the person has not accepted, or would come too soon after the send; a counted choice made a time from
    /// a scheduled send's own, as the SDK would count it from the moment the send is handed to Proton, so "1 day" on a
    /// message scheduled for Monday would expire on Sunday.
    pub(crate) async fn expiry_for_send(&self, at: Option<u64>) -> Result<(), MailError> {
        let expiry = self.expiry().await?;
        if expiry == Expiry::Never {
            return Ok(());
        }
        let unreached = self.expiry_reach().await?.unreached;
        let accepted = self.memory().lock().expect("not poisoned").unexpiring.clone();
        if !unreached.iter().all(|address| accepted.iter().any(|ok| ok.eq_ignore_ascii_case(address))) {
            return Err(MailError::Send(SendFailure::ExpiryUnreached(unreached)));
        }
        let sent = at.unwrap_or_else(now).max(now());
        match (expiry, at) {
            (Expiry::At(when), _) if when < sent + EXPIRY_LEAST => Err(MailError::Send(SendFailure::ExpiryTooSoon)),
            (counted, Some(at)) => match counted.after_send() {
                Some(after) => {
                    let when = Local.timestamp_opt((at + after) as i64, 0).single().ok_or(MailError::Unsupported("that time"))?;
                    self.draft().set_expiration_time(DraftExpirationTime::Custom(when)).await.map_err(sdk)
                }
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }
}

/// How long taking a key off is waited for (`OpenDraft::public_key_as`).
const REMOVAL_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
/// How often the draft's files are read while a key's removal is waited for.
const REMOVAL_POLL: std::time::Duration = std::time::Duration::from_millis(20);

impl OpenDraft {
    /// Whether the message asks for a read receipt (Request Read Receipt): the draft's flag, as Proton keeps it on the
    /// message and the SDK reads it back as a draft opens (patch 0041).
    pub async fn requests_read_receipt(&self) -> Result<bool, MailError> {
        self.draft().receipt_request().await.map_err(sdk)
    }

    /// Request Read Receipt, chosen or taken off: the draft's flag, carried by its next save (which it makes due),
    /// in the message's `Flags` with `RECEIPT_REQUEST`, as Proton's web composer sends it (patch 0041); asks Proton nothing itself.
    pub async fn request_read_receipt(&self, on: bool) -> Result<(), MailError> {
        if self.requests_read_receipt().await? == on {
            return Ok(());
        }
        self.draft().set_receipt_request(on).await.map_err(sdk)?;
        self.save_due();
        Ok(())
    }

    /// Whether the message carries the sender's public key: as the account's setting attached it, or as it was
    /// chosen for this draft. A key forwarded with a message is not the sender's, and does not count.
    pub async fn attaches_public_key(&self) -> Result<bool, MailError> {
        let sender = self.sender().await?;
        Ok(self.files().await?.iter().any(|file| file.is_public_key_of(&sender)))
    }

    /// Attaches the sender's public key, or takes it off. The SDK offers this only through the account's setting, as
    /// a draft begins; here it is the SDK's own steps for one draft: the key made from the address's keys and kept
    /// as a file waiting for the draft's save, as the SDK keeps it, uploaded at once when Proton has the draft.
    pub async fn set_public_key(&self, on: bool) -> Result<(), MailError> {
        let sender = self.sender().await?;
        self.public_key_as(on, &sender, None).await
    }

    /// Makes the draft carry `sender`'s key or none, and never `old`'s (the address it went from before).
    pub(crate) async fn public_key_as(&self, on: bool, sender: &str, old: Option<&str>) -> Result<(), MailError> {
        let files = self.files().await?;
        let mut removing = Vec::new();
        let mut taken_off = Vec::new();
        for file in &files {
            if !(old.is_some_and(|old| file.is_public_key_of(old)) || (!on && file.is_public_key_of(sender))) {
                continue;
            }
            taken_off.push(file.id);
            let finished = crate::actions::Finished::new(self.context());
            match self.draft().remove_attachment(file.id.into()).await {
                Ok(queued) => removing.push(Pending::new(finished, queued, failed::<AttachmentRemove>)),
                // The SDK reads a draft's files in two steps, not at once: a file whose removal ends between them
                // reads as there, its record gone. One no longer there is gone already.
                Err(error) => {
                    if self.files().await?.iter().any(|now| now.id == file.id) {
                        return Err(sdk(error));
                    }
                }
            }
        }
        // Until a removal has ended, the SDK still finds the key among the draft's keys (its list of them keeps those
        // being removed), and a From change then removes it a second time, which fails. Waited for, briefly: offline
        // it ends once Cera is back online. Our own removal is not all there is to wait for: a From change has the SDK
        // queue one for the old key itself, which runs beside ours, so ours may end (finding the key gone, or going
        // under) while the SDK's is still on its way. The wait is for the keys to leave the list.
        let deadline = tokio::time::Instant::now() + REMOVAL_WAIT;
        for mut pending in removing {
            let _ = pending.settled(deadline.saturating_duration_since(tokio::time::Instant::now())).await;
        }
        self.until_gone(&taken_off, deadline).await?;
        if on && !files.iter().any(|file| file.is_public_key_of(sender)) {
            self.attach_public_key(&files).await?;
        }
        Ok(())
    }

    /// Waits until none of the files `ids` is among the draft's, or `deadline` (offline, a removal waits for the
    /// connection).
    async fn until_gone(&self, ids: &[u64], deadline: tokio::time::Instant) -> Result<(), MailError> {
        while !ids.is_empty() && self.files().await?.iter().any(|file| ids.contains(&file.id)) {
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(REMOVAL_POLL).await;
        }
        Ok(())
    }

    async fn attach_public_key(&self, files: &[DraftFile]) -> Result<(), MailError> {
        let context = self.context();
        let mut tether = context.user_stash().connection();
        let address_id = self.draft().address_id().await.map_err(sdk)?;
        let address = Address::find_by_remote_id(address_id, &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the draft's address is not in the store".to_owned()))?;
        let key = Attachment::gen_public_key(context, &address, &tether).await.map_err(sdk)?;
        crate::drafts::room_for(files, &[(key.attachment.filename.clone(), key.attachment.size)]).map_err(MailError::Attach)?;
        let metadata_id = self.draft().metadata_id;
        let attachment = tether
            .write_tx::<_, _, MailContextError>(async |tx| {
                let attachment = key.store(context, tx).await?;
                let order = DraftAttachmentMetadata::next_display_order(metadata_id, tx).await? + 1;
                DraftAttachmentMetadata::pending(metadata_id, attachment.id(), order, true).save(tx).await?;
                Ok(attachment)
            })
            .await
            .map_err(sdk)?;
        // A draft Proton has, or will, uploads it now; a new one with nothing saved yet takes it with its first save,
        // so turning it on asks Proton nothing.
        if self.at_proton() {
            self.draft().add_attachment(&attachment).await.map_err(sdk)?;
        }
        Ok(())
    }
}
