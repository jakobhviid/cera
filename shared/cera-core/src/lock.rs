//! The lock and the Proton badge in a message's head (DESIGN.md, "The conversation", "A message's head"): how the
//! message came to this computer, in words that every window says alike, the popover under the lock with the sender's
//! key fingerprint, and Trust This Key for a sender of PGP.
//!
//! The lock is Proton's own: the SDK reads the message's `X-Pm-Origin` and `X-Pm-Content-Encryption` headers and
//! checks the signature against the sender's keys (`DecryptedMessageBody::privacy_lock`), as Proton's web app does.
//! What is here is what Cera says of it ([`Lock::from_sdk`]: the words, the shape, Proton's colours kept so a Proton
//! user recognises them) and what the popover offers ([`MessageLock::popover`]). A window draws; it decides nothing.
//!
//! What it asks Proton: the sender's keys, as the SDK asks them to check a signature (`GET /core/v4/keys/all`, once
//! per sender while the SDK's cache is valid, `PublicAddressKeyApiFetchPolicy::AllowCachedFallback`), and nothing for
//! the badge, which is the message's own flags. Trust This Key looks the sender up once more where the lock's lookup
//! left external keys out (WKD and Proton's key server), asks what the web app asks (`useGetEncryptionPreferences`),
//! and pins the key in the sender's contact as the web app's Trust key does.

use mail_common::datatypes::{LocalMessageId, MessageFlags};
use mail_common::models::Message;
use mail_core_common::services::crypto_key_service::mail_core_key_manager::{PublicAddressKeyApiFetchPolicy, PublicAddressKeyContactFetchPolicy};
use mail_crypto_inbox::lock_icon::{LockColor, LockIcon, LockTooltip, UiLock};
use mail_crypto_inbox::proton_crypto::crypto::{AccessKeyInfo as _, DataEncoding, PGPProviderSync};
use mail_stash::orm::Model as _;

use crate::contacts::{ContactFields, EncryptionChange};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::senders::authenticated;

/// The badge beside a sender whose mail Proton vouches for, and its tooltip (Proton's web app: `VerifiedBadge`).
pub const PROTON_BADGE: &str = "Proton";
pub const PROTON_BADGE_SAID: &str = "Verified mail from Proton";

/// The popover's button for a key not yet trusted, and the heading over a fingerprint.
pub const TRUST_THIS_KEY: &str = "Trust This Key";
pub const FINGERPRINT: &str = "Key fingerprint";

/// The words for a key trusted, as the toast says them, and for the lock's popover once the key is pinned.
pub fn trusted_words(address: &str) -> String {
    format!("Messages from {address} are now checked against this key")
}

/// What the lock's popover says of a key that is pinned.
pub const TRUSTED: &str = "This key is trusted";

/// The shape of the lock, from Proton's: closed where the message is encrypted, open where it is only signed, with
/// a tick where the sender is verified, a pen where it is signed and a warning where the signature failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Closed,
    ClosedTick,
    ClosedPen,
    ClosedWarning,
    OpenPen,
    OpenTick,
    OpenWarning,
}

impl Glyph {
    /// Its name on the wire (`cera_wire::reading::LockShown::glyph`).
    pub fn key(self) -> &'static str {
        match self {
            Glyph::Closed => "closed",
            Glyph::ClosedTick => "closed-tick",
            Glyph::ClosedPen => "closed-pen",
            Glyph::ClosedWarning => "closed-warning",
            Glyph::OpenPen => "open-pen",
            Glyph::OpenTick => "open-tick",
            Glyph::OpenWarning => "open-warning",
        }
    }
}

/// Proton's colour for the lock: green where the sender is verified, blue where it is encrypted end to end and not
/// verified, plain where it is stored with zero-access encryption. Shape and words carry the meaning too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Blue,
    Green,
}

impl Tone {
    /// Its name on the wire (`cera_wire::reading::LockShown::tone`).
    pub fn key(self) -> &'static str {
        match self {
            Tone::Plain => "plain",
            Tone::Blue => "blue",
            Tone::Green => "green",
        }
    }
}

/// How the sender came out of the signature check, for the popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signed {
    /// Signed, and the signature matches the sender's key.
    Verified,
    /// Not signed, or the signature does not match; or no key of the sender's to check it against.
    Failed,
    /// The lock says nothing of the signature (zero-access mail, or a message the person sent).
    Unsaid,
}

/// The lock of one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lock {
    pub glyph: Glyph,
    pub tone: Tone,
    pub tooltip: LockTooltip,
}

impl Lock {
    /// Proton's lock, as Cera shows it.
    pub fn from_sdk(lock: UiLock) -> Self {
        let glyph = match lock.icon {
            LockIcon::ClosedLock => Glyph::Closed,
            LockIcon::ClosedLockWithTick => Glyph::ClosedTick,
            LockIcon::ClosedLockWithPen => Glyph::ClosedPen,
            LockIcon::ClosedLockWarning => Glyph::ClosedWarning,
            LockIcon::OpenLockWithPen => Glyph::OpenPen,
            LockIcon::OpenLockWithTick => Glyph::OpenTick,
            LockIcon::OpenLockWarning => Glyph::OpenWarning,
        };
        let tone = match lock.color {
            LockColor::Black => Tone::Plain,
            LockColor::Blue => Tone::Blue,
            LockColor::Green => Tone::Green,
        };
        Self { glyph, tone, tooltip: lock.tooltip }
    }

    /// The lock of mail Proton stores with zero-access encryption, which is what a message with no headers to read is
    /// taken to be (the SDK's own default).
    pub fn zero_access() -> Self {
        Self::from_sdk(UiLock::default_incoming())
    }

    /// The lock's words, on its tooltip and as its popover's title: "End-to-end encrypted", "End-to-end encrypted and
    /// signed by the sender", "Encrypted with PGP", "Stored with zero-access encryption", "Signature could not be
    /// verified". What is said of a message the person sent is Proton's own sentence.
    pub fn words(&self) -> String {
        match self.tooltip {
            LockTooltip::ZeroAccess => "Stored with zero-access encryption".to_owned(),
            LockTooltip::ZeroAccessSentByProton => "Sent by Proton with zero-access encryption".to_owned(),
            LockTooltip::ReceiveE2E => "End-to-end encrypted".to_owned(),
            LockTooltip::ReceiveE2EVerifiedRecipient => "End-to-end encrypted and signed by the sender".to_owned(),
            LockTooltip::ReceiveE2EExternal => "Encrypted with PGP".to_owned(),
            LockTooltip::ReceiveSignOnlyVerifiedRecipient => "Signed with PGP by the sender".to_owned(),
            LockTooltip::ReceiveE2EVerificationFailed
            | LockTooltip::ReceiveE2EVerificationFailedNoSignature
            | LockTooltip::ReceiveSignOnlyVerificationFailed => "Signature could not be verified".to_owned(),
            other => other.to_string(),
        }
    }

    /// The line under the words in the popover, where there is more to say.
    pub fn detail(&self) -> Option<&'static str> {
        Some(match self.tooltip {
            LockTooltip::ZeroAccess | LockTooltip::ZeroAccessSentByProton => {
                "Proton keeps this message encrypted; it was not end-to-end encrypted on its way here."
            }
            LockTooltip::ReceiveE2E => "Encrypted on its way here, and its sender could not be checked against a key.",
            LockTooltip::ReceiveE2EVerifiedRecipient => "Encrypted on its way here, and the signature matches the sender's key.",
            LockTooltip::ReceiveE2EExternal => "Encrypted to your key by a sender outside Proton.",
            LockTooltip::ReceiveSignOnlyVerifiedRecipient => "Not encrypted, but the signature matches the sender's key.",
            LockTooltip::ReceiveE2EVerificationFailedNoSignature => "The message is not signed, though a key of the sender's is on record.",
            LockTooltip::ReceiveE2EVerificationFailed | LockTooltip::ReceiveSignOnlyVerificationFailed => {
                "The signature does not match the sender's key."
            }
            _ => return None,
        })
    }

    /// What the signature check came to.
    pub fn signed(&self) -> Signed {
        match self.tooltip {
            LockTooltip::ReceiveE2EVerifiedRecipient | LockTooltip::ReceiveSignOnlyVerifiedRecipient => Signed::Verified,
            LockTooltip::ReceiveE2EVerificationFailed
            | LockTooltip::ReceiveE2EVerificationFailedNoSignature
            | LockTooltip::ReceiveSignOnlyVerificationFailed => Signed::Failed,
            _ => Signed::Unsaid,
        }
    }

    /// The sender is outside Proton and writes in PGP, or the signature failed: the cases where the key is the
    /// person's to trust (DESIGN.md: "Trust This Key for PGP senders").
    pub fn is_pgp(&self) -> bool {
        matches!(
            self.tooltip,
            LockTooltip::ReceiveE2EExternal
                | LockTooltip::ReceiveSignOnlyVerifiedRecipient
                | LockTooltip::ReceiveSignOnlyVerificationFailed
                | LockTooltip::ReceiveE2EVerificationFailed
                | LockTooltip::ReceiveE2EVerificationFailedNoSignature
        )
    }
}

/// A key of the sender's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFacts {
    /// As Proton's apps show a fingerprint: upper case, in groups of four.
    pub fingerprint: String,
    /// The key is pinned in the sender's contact already: the person trusts it.
    pub trusted: bool,
}

/// Everything a message's head says of how it was kept: the lock, the key it was checked against, whether Trust This Key
/// is offered, and the badge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageLock {
    pub lock: Lock,
    pub sender: String,
    pub key: Option<KeyFacts>,
    /// Trust This Key is offered ([`offers_trust`]).
    pub trust: bool,
    /// The sender is Proton's own and passed its checks: the badge shows.
    pub proton_badge: bool,
}

/// Whether the popover offers Trust This Key: the sender writes PGP (or the check failed), the key to trust is not
/// pinned yet, and the sender is not one of the person's own addresses.
pub fn offers_trust(lock: &Lock, key_trusted: bool, own_address: bool) -> bool {
    lock.is_pgp() && !key_trusted && !own_address
}

/// What the lock's popover says, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popover {
    /// The lock's words.
    pub title: String,
    pub detail: Option<&'static str>,
    /// The sender's key: its heading and its fingerprint, and what is said of it where it is trusted.
    pub fingerprint: Option<(&'static str, String)>,
    pub trusted: Option<&'static str>,
    /// The button, "Trust This Key", where it is offered.
    pub trust: Option<&'static str>,
}

impl MessageLock {
    /// The popover's content.
    pub fn popover(&self) -> Popover {
        Popover {
            title: self.lock.words(),
            detail: self.lock.detail(),
            fingerprint: self.key.as_ref().map(|key| (FINGERPRINT, key.fingerprint.clone())),
            trusted: self.key.as_ref().is_some_and(|key| key.trusted).then_some(TRUSTED),
            trust: self.trust.then_some(TRUST_THIS_KEY),
        }
    }

    /// What a screen reader says for the lock's button.
    pub fn spoken(&self) -> String {
        format!("Encryption: {}", self.lock.words())
    }

    /// What an app that draws no GTK widgets is told: the lock, its popover and the badge, in words.
    pub fn shown(&self) -> cera_wire::reading::LockShown {
        let popover = self.popover();
        cera_wire::reading::LockShown {
            glyph: self.lock.glyph.key().to_owned(),
            tone: self.lock.tone.key().to_owned(),
            words: popover.title,
            spoken: self.spoken(),
            detail: popover.detail.map(str::to_owned),
            sender: self.sender.clone(),
            key_heading: popover.fingerprint.as_ref().map(|(heading, _)| (*heading).to_owned()),
            fingerprint: popover.fingerprint.map(|(_, print)| print),
            trusted: popover.trusted.map(str::to_owned),
            trust: popover.trust.map(str::to_owned),
            badge: self.proton_badge.then(|| cera_wire::reading::BadgeShown { title: PROTON_BADGE.to_owned(), said: PROTON_BADGE_SAID.to_owned() }),
            pane_heading: cera_wire::reading::PANE_ENCRYPTION.to_owned(),
        }
    }
}

/// The words after Undo on a key trusted: the toast's button, and what it says once the key is taken back.
pub const UNDO: &str = cera_wire::reading::UNDO;
pub const UNTRUSTED: &str = "Key no longer trusted";
/// The toast while the key is looked for.
pub const LOOKING: &str = "Looking for the sender's key…";

/// A key as Proton's apps show a fingerprint: upper case, in groups of four.
pub fn shown(fingerprint: &str) -> String {
    let upper = fingerprint.to_ascii_uppercase();
    upper.as_bytes().chunks(4).map(|chunk| String::from_utf8_lossy(chunk).into_owned()).collect::<Vec<_>>().join(" ")
}

/// A key trusted, for the toast's Undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trusted {
    pub address: String,
    pub fingerprint: String,
    /// The contact the key is pinned in, and whether Trust This Key made it (Undo then deletes it).
    pub contact: u64,
    pub made_contact: bool,
}

impl OpenAccount {
    /// The lock, the key and the badge of message `id`, whose body is in the store already (a window asks after the
    /// body shows). Asks Proton what the SDK asks to check a signature, once per sender while its cache is valid.
    pub async fn message_lock(&self, id: u64) -> Result<MessageLock, MailError> {
        let context = self.context();
        let local = LocalMessageId::from(id);
        let tether = context.user_stash().connection();
        let Some(message) = Message::load(local, &tether).await.map_err(sdk)? else {
            return Ok(MessageLock { lock: Lock::zero_access(), sender: String::new(), key: None, trust: false, proton_badge: false });
        };
        let sender = message.sender.address.as_clear_text_str().trim().to_owned();
        let proton_badge =
            message.sender.is_proton && !message.flags.contains(MessageFlags::SENT) && authenticated(message.flags, true, &message.label_ids);
        let (_, body) = Message::message_body_with_sender(context, local).await.map_err(sdk)?;
        let lock = match body.privacy_lock(&tether).await.build(context).await {
            Some(lock) => Lock::from_sdk(lock),
            None => Lock::zero_access(),
        };
        let own = self.owns_address(&sender).await;
        let key = self.sender_key(&sender, false).await;
        let trust = offers_trust(&lock, key.as_ref().is_some_and(|key| key.trusted), own);
        Ok(MessageLock { lock, sender, key, trust, proton_badge })
    }

    /// Whether `address` is one of the account's own.
    async fn owns_address(&self, address: &str) -> bool {
        {
            let address = crate::mail::canonical(address);
            self.own_addresses().await.is_ok_and(|own| own.contains(&address))
        }
    }

    /// The key the SDK checks `address`'s mail against: the one pinned in the sender's contact, else Proton's own key
    /// for the address, from the SDK's cache while it is valid. `external` also looks for the keys outside Proton
    /// publishes (WKD, Proton's key server), which a signature check leaves out.
    async fn sender_key(&self, address: &str, external: bool) -> Option<KeyFacts> {
        let (pinned, key) = self.sender_keys(address, external).await.ok()?;
        key.map(|fingerprint| KeyFacts { trusted: pinned, fingerprint })
    }

    /// The first key for `address`, its fingerprint as [`shown`] says it, and whether it is pinned.
    async fn sender_keys(&self, address: &str, external: bool) -> Result<(bool, Option<String>), MailError> {
        let context = self.context();
        let tether = context.user_stash().connection();
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let selector = context
            .crypto_key_service()
            .load_with_tether(context.user_context(), &tether)
            .address_keys_for_email(
                &pgp,
                address,
                !external,
                PublicAddressKeyApiFetchPolicy::AllowCachedFallback,
                PublicAddressKeyContactFetchPolicy::AllowCachedFallback,
            )
            .await
            .map_err(|error| MailError::Sdk(error.to_string()))?;
        let prefs = selector.for_signature_verification();
        let pinned = prefs.uses_pinned_keys();
        let first = prefs.signature_verification_keys().first().map(|key| shown(key.key_fingerprint().as_ref()));
        Ok((pinned, first))
    }

    /// Trust This Key for the sender of message `id`: the key found for the address, looked up where the web app
    /// looks (the keys of someone outside Proton too), pinned in the sender's contact (made if the sender has none), so
    /// their mail is checked against it from now on and mail to them is encrypted to it.
    pub async fn trust_sender_key(&self, id: u64) -> Result<Trusted, MailError> {
        self.needs_the_line()?;
        let context = self.context();
        let tether = context.user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether).await.map_err(sdk)?.ok_or_else(|| MailError::Sdk("The message is gone".to_owned()))?;
        let address = message.sender.address.as_clear_text_str().trim().to_owned();
        let name = message.sender.name.as_clear_text_str().trim().to_owned();
        // The key found, read into plain bytes before anything more is awaited (the SDK's key types are not `Send`).
        let (fingerprint, bytes) = {
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            let selector = context
                .crypto_key_service()
                .load_with_tether(context.user_context(), &tether)
                .address_keys_for_email(
                    &pgp,
                    &address,
                    false,
                    PublicAddressKeyApiFetchPolicy::AllowCachedFallback,
                    PublicAddressKeyContactFetchPolicy::AllowCachedFallback,
                )
                .await
                .map_err(|error| MailError::Sdk(error.to_string()))?;
            let prefs = selector.for_signature_verification();
            let key = prefs.api_keys.first().ok_or_else(|| {
                MailError::Proton(crate::problem::Problem::Refused { code: 0, message: "No key of this sender's could be found".to_owned() })
            })?;
            let exported = pgp.public_key_export(key, DataEncoding::Bytes).map_err(sdk)?;
            (shown(key.key_fingerprint().as_ref()), exported.as_ref().to_vec())
        };
        let known = self.contacts().await?.into_iter().find(|row| row.emails.iter().any(|email| email.trim().eq_ignore_ascii_case(&address)));
        let (contact, made_contact) = match known {
            Some(row) => {
                self.change_encryption(row.id, &address, &EncryptionChange::PinKey(bytes)).await?;
                (row.id, false)
            }
            // No contact yet: one is made with the key already in its card, one request, not made and then changed.
            None => {
                let fields = ContactFields { name: if name.is_empty() { address.clone() } else { name }, emails: vec![address.clone()], ..ContactFields::default() };
                (self.create_contact_with(&fields, &crate::contacts::keys::pinned_lines(&bytes)?).await?, true)
            }
        };
        Ok(Trusted { address, fingerprint, contact, made_contact })
    }

    /// Takes a trusted key back: the key unpinned, and the contact deleted if Trust This Key made it.
    pub async fn untrust_sender_key(&self, trusted: &Trusted) -> Result<(), MailError> {
        if trusted.made_contact {
            self.delete_contacts(&[trusted.contact]).await?.done(std::time::Duration::from_secs(30)).await?;
            Ok(())
        } else {
            self.change_encryption(trusted.contact, &trusted.address, &EncryptionChange::RemoveKey(trusted.fingerprint.clone())).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(tooltip: LockTooltip, icon: LockIcon, color: LockColor) -> Lock {
        Lock::from_sdk(UiLock { icon, color, tooltip })
    }

    #[test]
    fn the_lock_says_how_the_message_was_kept_in_the_designs_words() {
        use LockColor::*;
        use LockIcon::*;
        use LockTooltip::*;
        let said = |tooltip, icon, color| lock(tooltip, icon, color).words();
        assert_eq!(said(ZeroAccess, ClosedLock, Black), "Stored with zero-access encryption");
        assert_eq!(said(ReceiveE2E, ClosedLock, Blue), "End-to-end encrypted");
        assert_eq!(said(ReceiveE2EVerifiedRecipient, ClosedLockWithTick, Green), "End-to-end encrypted and signed by the sender");
        assert_eq!(said(ReceiveE2EExternal, ClosedLock, Blue), "Encrypted with PGP");
        for failed in [ReceiveE2EVerificationFailed, ReceiveE2EVerificationFailedNoSignature, ReceiveSignOnlyVerificationFailed] {
            assert_eq!(said(failed, ClosedLockWarning, Black), "Signature could not be verified");
        }
        assert_eq!(said(SentE2E, ClosedLock, Blue), "Sent by you with end-to-end encryption", "a sent message keeps Proton's sentence");
    }

    #[test]
    fn the_signature_and_the_pgp_cases_follow_the_tooltip() {
        use LockTooltip::*;
        let of = |tooltip| lock(tooltip, LockIcon::ClosedLock, LockColor::Black);
        assert_eq!(of(ReceiveE2EVerifiedRecipient).signed(), Signed::Verified);
        assert_eq!(of(ReceiveE2EVerificationFailedNoSignature).signed(), Signed::Failed);
        assert_eq!(of(ZeroAccess).signed(), Signed::Unsaid);
        assert!(of(ReceiveE2EExternal).is_pgp() && of(ReceiveSignOnlyVerificationFailed).is_pgp());
        assert!(!of(ReceiveE2E).is_pgp() && !of(ZeroAccess).is_pgp() && !of(SentE2E).is_pgp());
    }

    #[test]
    fn trust_this_key_is_for_a_pgp_sender_whose_key_is_not_pinned_and_not_the_persons_own() {
        use LockTooltip::*;
        let of = |tooltip| lock(tooltip, LockIcon::ClosedLock, LockColor::Black);
        assert!(offers_trust(&of(ReceiveE2EExternal), false, false));
        assert!(offers_trust(&of(ReceiveE2EVerificationFailed), false, false), "a failed signature offers the key to trust");
        assert!(!offers_trust(&of(ReceiveE2EExternal), true, false), "pinned already");
        assert!(!offers_trust(&of(ReceiveE2EExternal), false, true), "the person's own address");
        assert!(!offers_trust(&of(ReceiveE2E), false, false), "a Proton sender's key is Proton's to vouch for");
    }

    #[test]
    fn the_popover_shows_the_words_the_fingerprint_and_the_button() {
        let facts = MessageLock {
            lock: lock(LockTooltip::ReceiveE2EExternal, LockIcon::ClosedLock, LockColor::Blue),
            sender: "ana@example.com".into(),
            key: Some(KeyFacts { fingerprint: shown("ab12cd34ef56ab12cd34ef56ab12cd34ef56ab12"), trusted: false }),
            trust: true,
            proton_badge: false,
        };
        let popover = facts.popover();
        assert_eq!(popover.title, "Encrypted with PGP");
        assert_eq!(popover.fingerprint, Some((FINGERPRINT, "AB12 CD34 EF56 AB12 CD34 EF56 AB12 CD34 EF56 AB12".to_owned())));
        assert_eq!((popover.trusted, popover.trust), (None, Some("Trust This Key")));
        let pinned = MessageLock { key: Some(KeyFacts { fingerprint: "AB12".into(), trusted: true }), trust: false, ..facts.clone() };
        let popover = pinned.popover();
        assert_eq!((popover.trusted, popover.trust), (Some(TRUSTED), None), "a trusted key offers no button");
        assert_eq!(pinned.spoken(), "Encryption: Encrypted with PGP");
        let shown = facts.shown();
        assert_eq!((shown.glyph.as_str(), shown.tone.as_str()), ("closed", "blue"));
        assert_eq!(shown.trust.as_deref(), Some("Trust This Key"));
        assert_eq!(shown.key_heading.as_deref(), Some("Key fingerprint"));
        assert!(shown.badge.is_none());
        let badge = MessageLock { proton_badge: true, ..facts.clone() }.shown().badge.expect("the badge");
        assert_eq!((badge.title.as_str(), badge.said.as_str()), ("Proton", "Verified mail from Proton"));
    }
}
