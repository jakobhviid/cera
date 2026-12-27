//! Proton's extras on a draft (DESIGN.md, "The composer"): a password for recipients outside Proton, who open the
//! message on Proton's page with it.
//!
//! The SDK keeps the extras only in its store, beside the draft, never at Proton (Proton's draft holds neither), and
//! opening a draft that Proton has wipes them as it takes Proton's copy: a draft closed and opened again would lose
//! its password without a word, and be sent without it. `OpenAccount::open_draft` keeps them across the opening
//! ([`Kept`]).

use mail_common::datatypes::LocalMessageId;
use mail_common::draft::{Error as DraftError, MIN_PASSWORD_LEN, PasswordError};
use mail_common::models::DraftMetadata;
use mail_common::{MailContextError, MailUserContext};
use mail_core_common::db::account::EncryptedPassword;
use mail_stash::orm::Model as _;

use crate::drafts::OpenDraft;
use crate::mail::{MailError, sdk};

/// Why an extra was not set, said before anything is kept.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtraRefusal {
    #[error("the password must have at least 8 characters")]
    PasswordTooShort,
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
}

/// What the store keeps of the draft `id`'s extras.
pub(crate) async fn kept(context: &MailUserContext, id: u64) -> Result<Kept, MailError> {
    let tether = context.user_stash().connection();
    let found = DraftMetadata::find_by_message_id(LocalMessageId::from(id), &tether).await.map_err(sdk)?;
    Ok(match found {
        Some(metadata) => Kept { password: metadata.password.clone(), hint: metadata.password_hint.clone() },
        None => Kept { password: None, hint: None },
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
    if kept.password.is_none() {
        return Ok(());
    }
    let mut tether = context.user_stash().connection();
    let Some(mut now) = DraftMetadata::find_by_message_id(LocalMessageId::from(id), &tether).await.map_err(sdk)? else {
        return Ok(());
    };
    if now.password.is_some() {
        return Ok(());
    }
    now.password = kept.password.clone();
    now.password_hint = kept.hint.clone();
    tether.write_tx(async |tx| now.save(tx).await).await.map_err(sdk)?;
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
}
