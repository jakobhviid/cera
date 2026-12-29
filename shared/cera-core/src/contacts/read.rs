//! A contact's card read so that it says what it lacks (ARCHITECTURE.md, "Using the SDK": the card fallback).
//!
//! The SDK's `InspectableContactDetails::get_from_contact` answers any failure (no network, the request guard, a
//! refusal, a card that does not decrypt, a signature that does not verify, two cards that both carry a property)
//! with a card of the name and the addresses and reports success, so a window would show a part of a contact as the
//! whole of it. This read does what it does, with each card decrypted on its own, and keeps what failed beside the
//! card: what is missing, and why.

use std::io::Cursor;

use mail_contacts_common::contact_card::ContactCard as StoredCard;
use mail_core_common::datatypes::LocalContactId;
use mail_core_common::datatypes::contact_details::InspectableContactDetails;
use mail_core_common::models::Contact;
use mail_crypto_inbox::proton_crypto::crypto::{DataEncoding, Decryptor, DecryptorSync, PGPProviderSync, VerifiedData};
use mail_crypto_inbox::proton_crypto_account::contacts::{ContactCardType, DecryptableVerifiableCard as _};
use mail_crypto_inbox::proton_crypto_account::errors::CardCryptoError;
use mail_crypto_inbox::proton_crypto_account::keys::UnlockedUserKeys;
use mail_stash::orm::Model as _;
use mail_vcard::vcard::VCard;

use super::{ContactCard, ContactPicture};
use crate::core::OpenAccount;
use crate::mail::{MailError, classify, sdk};
use crate::problem::Problem;

/// Why a card shows less than the contact has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardProblem {
    /// The card could not be fetched from Proton (offline, the request guard, a refusal), so only the name and the
    /// addresses the store has are shown.
    NotFetched(Problem),
    /// A card the store holds does not decrypt with the account's keys.
    NotDecrypted,
    /// A card's signature does not verify: its details are shown, but may have been changed outside Proton.
    SignatureFailed,
    /// A card decrypted but could not be read, or the store failed, in the SDK's words.
    Unreadable(String),
}

impl CardProblem {
    /// The problem in a line a window shows at the top of the card, in words.
    pub fn line(&self) -> String {
        match self {
            Self::NotFetched(problem) => format!("This contact's details could not be fetched: {problem}."),
            Self::NotDecrypted => "Some of this contact's details could not be decrypted, so they are not shown.".to_owned(),
            Self::SignatureFailed => {
                "This contact's signature could not be verified. Its details may have been changed outside Proton.".to_owned()
            }
            Self::Unreadable(why) => format!("Some of this contact's details could not be read: {why}"),
        }
    }

    /// Whether reading the card again may give more: Proton out of reach or slowing Cera down.
    pub fn worth_retrying(&self) -> bool {
        matches!(self, Self::NotFetched(problem) if problem.worth_retrying())
    }
}

/// A card read, with what it lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardRead {
    /// What there is: all of the card when `problems` is empty, else the name and addresses the store has and the
    /// parts of the card that could be read.
    pub card: ContactCard,
    pub problems: Vec<CardProblem>,
    /// The picture to draw, as the store keeps it: the card's own, or the one it names on the web as the contacts'
    /// fill fetched it through Proton's image proxy; none for initials.
    pub picture: Option<Vec<u8>>,
}

impl CardRead {
    /// Whether the card is the whole of the contact, verified: the only kind a window offers to edit, since a save
    /// writes the whole card back.
    pub fn is_complete(&self) -> bool {
        self.problems.is_empty()
    }

    /// The problems in words, one sentence each, for the line at the top of the card; none when complete.
    pub fn line(&self) -> Option<String> {
        (!self.problems.is_empty()).then(|| self.problems.iter().map(CardProblem::line).collect::<Vec<_>>().join(" "))
    }

    /// Whether reading again may give more.
    pub fn worth_retrying(&self) -> bool {
        self.problems.iter().any(CardProblem::worth_retrying)
    }

    /// The card, only when it is complete; else the first problem as an error.
    pub fn complete(self) -> Result<ContactCard, MailError> {
        match self.problems.into_iter().next() {
            None => Ok(self.card),
            Some(CardProblem::NotFetched(problem)) => Err(MailError::Proton(problem)),
            Some(problem) => Err(MailError::Sdk(problem.line())),
        }
    }
}

/// `problem` noted once.
fn note(problems: &mut Vec<CardProblem>, problem: CardProblem) {
    if !problems.contains(&problem) {
        problems.push(problem);
    }
}

/// What a card holds when its signature failed: its data as it stands, decrypted if it is encrypted, for a window to
/// show with the line that says it is not verified.
pub(super) fn unverified<P: PGPProviderSync>(pgp: &P, keys: &UnlockedUserKeys<P>, card: &StoredCard) -> Option<Vec<u8>> {
    match card.card_type() {
        ContactCardType::ClearText | ContactCardType::Signed => Some(card.card_data().to_vec()),
        ContactCardType::Encrypted | ContactCardType::EncryptedAndSigned => {
            let keys: &[_] = keys;
            let plain = pgp.new_decryptor().with_decryption_key_refs(keys).decrypt(card.card_data(), DataEncoding::Armor).ok()?;
            Some(plain.into_vec())
        }
    }
}

/// The vCards in a decrypted card, or why not.
fn parsed(bytes: &[u8]) -> Result<Vec<VCard>, String> {
    let text = String::from_utf8_lossy(bytes);
    ical::VcardParser::new(Cursor::new(text.as_bytes()))
        .map(|read| VCard::try_from(read.map_err(|error| error.to_string())?).map_err(|error| error.to_string()))
        .collect()
}

/// `more` joined into `card`: what a card has that the other does not (the SDK refuses two cards that both carry a
/// kind of property; here the first's is kept).
fn join(card: &mut ContactCard, more: ContactCard) {
    fn extend<T: PartialEq>(into: &mut Vec<T>, more: Vec<T>) {
        for item in more {
            if !into.contains(&item) {
                into.push(item);
            }
        }
    }
    extend(&mut card.emails, more.emails);
    extend(&mut card.phones, more.phones);
    extend(&mut card.addresses, more.addresses);
    extend(&mut card.notes, more.notes);
    if card.birthday.is_none() {
        card.birthday = more.birthday;
    }
    if card.picture.is_none() {
        card.picture = more.picture;
    }
}

impl OpenAccount {
    /// The contact `id`'s card, read to say what it lacks. Its cards are fetched from Proton the first time only (the
    /// person's own use of the contact); a fetch that fails is a problem on the card, not a card of the name and
    /// addresses that looks whole.
    pub async fn read_contact(&self, id: u64) -> Result<CardRead, MailError> {
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        let mut problems = Vec::new();
        // Known offline, nothing is tried: a request out of reach takes about ten seconds to fail. A card the store
        // holds is read from it; one it lacks says it was not fetched.
        if self.known_offline() {
            if !self.has_cards(id).await {
                note(&mut problems, CardProblem::NotFetched(Problem::Offline));
            }
        } else if let Err(error) = Contact::sync_with_card(LocalContactId::from(id), user.session(), &mut tether).await {
            note(
                &mut problems,
                match classify(&error) {
                    MailError::Proton(problem) => CardProblem::NotFetched(problem),
                    other => CardProblem::Unreadable(other.to_string()),
                },
            );
        }
        self.read_stored_cards(id, problems).await
    }

    /// The contact `id`'s card as the store has it, never fetched: `None` when the store holds no card for it (not
    /// opened yet, or its fetch failed). What a window reads when the store rings, since a store change never causes a
    /// request (ARCHITECTURE.md, "Using the SDK").
    pub async fn stored_contact(&self, id: u64) -> Result<Option<CardRead>, MailError> {
        if !self.has_cards(id).await {
            return Ok(None);
        }
        self.read_stored_cards(id, Vec::new()).await.map(Some)
    }

    /// The contact `id`'s cards as the store keeps them, each decrypted, beside its kind ("clear", "signed",
    /// "encrypted", "encrypted and signed"): for `cera-dev` and the tests, to see which card Proton keeps a property
    /// in. Never fetched; a card that does not decrypt is left out.
    #[doc(hidden)]
    pub async fn contact_vcards(&self, id: u64) -> Result<Vec<(&'static str, String)>, MailError> {
        let tether = self.context().user_stash().connection();
        let mut contact = Contact::load(LocalContactId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("no contact {id}")))?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await?;
        let mut found = Vec::new();
        for stored in contact.cards(&tether).await.map_err(sdk)? {
            let kind = match stored.card_type() {
                ContactCardType::ClearText => "clear",
                ContactCardType::Signed => "signed",
                ContactCardType::Encrypted => "encrypted",
                ContactCardType::EncryptedAndSigned => "encrypted and signed",
            };
            if let Some(bytes) = unverified(&pgp, &keys, stored) {
                found.push((kind, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
        Ok(found)
    }

    /// The card of the contact `id` from the cards in the store, each decrypted on its own, with `problems` so far.
    async fn read_stored_cards(&self, id: u64, mut problems: Vec<CardProblem>) -> Result<CardRead, MailError> {
        let user = self.context().user_context();
        let tether = user.mail_stash().connection();
        let mut contact = Contact::load(LocalContactId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("no contact {id}")))?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await?;
        let mut blobs = Vec::new();
        for stored in contact.cards(&tether).await.map_err(sdk)? {
            match stored.decrypt_and_verify_sync(&pgp, &keys, &keys) {
                Ok(bytes) => blobs.push(bytes),
                Err(CardCryptoError::DecryptionError(_)) => note(&mut problems, CardProblem::NotDecrypted),
                Err(CardCryptoError::SignatureVerificationError(_) | CardCryptoError::NoSignature) => {
                    note(&mut problems, CardProblem::SignatureFailed);
                    match unverified(&pgp, &keys, stored) {
                        Some(bytes) => blobs.push(bytes),
                        None => note(&mut problems, CardProblem::NotDecrypted),
                    }
                }
                Err(error) => note(&mut problems, CardProblem::Unreadable(error.to_string())),
            }
        }
        // The picture by Cera's own reader, which knows every form a PHOTO is met in (the SDK's drops vCard 3's): the
        // first card's that has one.
        let picture = blobs.iter().find_map(|bytes| ContactPicture::of_card(&String::from_utf8_lossy(bytes)));
        // The fields the SDK's reader drops or joins (the name's parts, the work fields, the rarer ones), by Cera's.
        let written: Vec<super::vcard::Property> = blobs.iter().flat_map(|bytes| super::vcard::parse(&String::from_utf8_lossy(bytes))).collect();
        let mut card: Option<ContactCard> = None;
        for bytes in blobs {
            match parsed(&bytes) {
                Ok(vcards) => {
                    for vcard in vcards {
                        let one = super::card(id, InspectableContactDetails::from_vcard(contact.clone(), vcard));
                        match &mut card {
                            Some(card) => join(card, one),
                            None => card = Some(one),
                        }
                    }
                }
                Err(why) => note(&mut problems, CardProblem::Unreadable(why)),
            }
        }
        // Nothing readable (or no card at all, as a contact Proton keeps with none): the name and addresses.
        let card = card.unwrap_or_else(|| super::card(id, InspectableContactDetails::get_from_contact_basic(contact.clone(), &[])));
        let mut card = self.named(id, card, &tether).await?;
        card.picture = picture;
        super::fields::read_into(&mut card, &written);
        let picture = match &card.picture {
            Some(ContactPicture::Data { data, .. }) => Some(data.clone()),
            Some(ContactPicture::Remote(url)) => self.kept_web_picture(url).await,
            None => None,
        };
        Ok(CardRead { card, problems, picture })
    }
}

/// Which read of a card is the latest, for a window that reads the card of the contact selected: each selection
/// begins one, and an answer, or a fetch waiting for the selection to rest, belongs to it only while it is the latest.
/// So a selection that moves on before it rests (arrowing down the list) never fetches: the cache rule, that a person
/// asks Proton only for what their own use needs (ARCHITECTURE.md, "Using the SDK").
#[derive(Debug, Default)]
pub struct Reads {
    latest: std::cell::Cell<u64>,
}

impl Reads {
    /// How long a selection rests before the card it stopped on is fetched.
    pub const SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

    /// A read begins (a contact is selected): its ticket, and every earlier one is out of date.
    pub fn begin(&self) -> u64 {
        let ticket = self.latest.get() + 1;
        self.latest.set(ticket);
        ticket
    }

    /// The latest ticket given.
    pub fn current(&self) -> u64 {
        self.latest.get()
    }

    /// Whether `ticket`'s read is still the latest: only then may it fetch or draw what it read.
    pub fn is_latest(&self, ticket: u64) -> bool {
        self.latest.get() == ticket
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_selections_in_quick_succession_leave_only_the_second_current() {
        let reads = Reads::default();
        let first = reads.begin();
        let second = reads.begin();

        assert_eq!(reads.current(), second);
        assert!(!reads.is_latest(first), "the first read is stale");
        assert!(reads.is_latest(second), "the second read is current");
    }

    #[test]
    fn many_selections_in_a_row_leave_only_the_last_current() {
        let reads = Reads::default();
        let tickets: Vec<u64> = (0..64).map(|_| reads.begin()).collect();
        let last = tickets.last().copied().expect("selections began");

        assert_eq!(reads.current(), last);
        assert!(tickets[..tickets.len() - 1].iter().all(|ticket| !reads.is_latest(*ticket)));
        assert!(reads.is_latest(last));
    }

    #[test]
    fn selecting_the_same_contact_twice_begins_a_fresh_read() {
        let reads = Reads::default();
        let first = reads.begin();
        let second = reads.begin();

        assert_ne!(first, second, "reselecting does not reuse a read ticket");
        assert!(!reads.is_latest(first));
        assert!(reads.is_latest(second));
    }

}
