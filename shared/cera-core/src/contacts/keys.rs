//! A contact's encryption, per address, as Proton's web app keeps it in the card (`packages/contacts/email/
//! ContactEmailSettingsModal.tsx`, `packages/shared/lib/contacts/keyProperties.ts`; `third_party/upstream.toml`): in the
//! signed card, each address's group holds its pinned keys (`KEY`, a `data:application/pgp-keys;base64,` URI of the
//! key's bytes, ordered by `PREF`) and its sending preferences (`X-PM-ENCRYPT`, `X-PM-SIGN`, `X-PM-SCHEME`,
//! `X-PM-MIMETYPE`). Proton's SDK reads the same properties when it sends (`crypto-contact-keys`,
//! `pinned_keys_for_email_address`), so what the card says here is what a message to the address does.
//!
//! Reading it asks Proton nothing: the cards are the store's, and whether an address is Proton's is the store's
//! `IsProton`. A change is the web app's Save: the card read fresh from Proton, the address's key fields written anew
//! and the card put back, signed with the user's key, as any edit of the contact. Keys are read and written with the
//! SDK's own OpenPGP (`proton_crypto`), never a crypto of Cera's own.

use base64::Engine as _;
use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::{Contact, ContactEmail};
use mail_crypto_inbox::proton_crypto::crypto::{AccessKeyInfo as _, DataEncoding, PGPProviderSync, UnixTimestamp};
use mail_crypto_inbox::proton_crypto_account::contacts::{ContactCardType, DecryptableVerifiableCard as _};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use mail_stash::params;
use serde_json::json;

use super::vcard::{self, Property};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The largest key file read (an `.asc` of a key with many signatures is a few hundred kilobytes).
pub const MAX_KEY_FILE: usize = 1_000_000;

/// How a message to an address outside Proton is encrypted (`X-PM-SCHEME`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// PGP/MIME: the message whole, attachments and all (`pgp-mime`).
    Mime,
    /// Inline PGP: each part on its own, plain text only (`pgp-inline`).
    Inline,
}

impl Scheme {
    fn value(self) -> &'static str {
        match self {
            Self::Mime => "pgp-mime",
            Self::Inline => "pgp-inline",
        }
    }

    fn read(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "pgp-mime" => Some(Self::Mime),
            "pgp-inline" => Some(Self::Inline),
            _ => None,
        }
    }
}

/// A key pinned for an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedKey {
    /// Its fingerprint, as Proton's apps show one: upper case, in groups of four.
    pub fingerprint: String,
    /// It can encrypt now (not expired, not revoked, with a key for encryption).
    pub can_encrypt: bool,
    /// Why it cannot, in words: "Revoked", "Expired", or "Cannot encrypt" for a key with no part for encryption.
    pub why_not: Option<&'static str>,
}

/// One address's encryption, as the card says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressEncryption {
    pub email: String,
    /// A Proton address: its keys are Proton's, and messages to it are encrypted end to end whatever the card says.
    pub proton: bool,
    /// The keys pinned for it, the preferred first.
    pub keys: Vec<PinnedKey>,
    /// Encrypt to the pinned keys (`X-PM-ENCRYPT`); none when the card does not say.
    pub encrypt: Option<bool>,
    /// Sign messages to it (`X-PM-SIGN`); none when the card does not say, and the account's setting holds.
    pub sign: Option<bool>,
    pub scheme: Option<Scheme>,
}

impl AddressEncryption {
    /// The address's line in words, as the card's Encryption section shows it.
    pub fn summary(&self) -> String {
        match (self.proton, self.keys.is_empty(), self.encrypt) {
            (true, true, _) => "Uses Proton's keys".to_owned(),
            (true, false, _) => "Uses Proton's keys, verified with a key you trust".to_owned(),
            (false, true, _) => "No key: messages to this address are not end-to-end encrypted".to_owned(),
            (false, false, Some(false)) => "Has a key you trust, but messages are not encrypted to it".to_owned(),
            (false, false, _) if !self.keys.iter().any(|key| key.can_encrypt) => {
                "Has a key you trust, but it cannot encrypt: messages to this address are not end-to-end encrypted".to_owned()
            }
            (false, false, _) => "Encrypted with a key you trust".to_owned(),
        }
    }
}

/// A contact's encryption, and whether its card is signed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactEncryption {
    /// The card has a signed part and every part verified with the account's keys (the card's "Signed").
    pub signed: bool,
    pub addresses: Vec<AddressEncryption>,
}

/// A change of an address's encryption, as the web app's settings for an address make one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EncryptionChange {
    /// Pins the key in this file (armoured or binary): messages to the address are then encrypted and signed to it.
    PinKey(Vec<u8>),
    /// Removes the key with this fingerprint (as [`PinnedKey::fingerprint`] gives it).
    RemoveKey(String),
    Encrypt(bool),
    Sign(bool),
    Scheme(Scheme),
}

/// A fingerprint as Proton's apps show one: upper case, in groups of four.
fn shown(fingerprint: &str) -> String {
    let upper = fingerprint.to_ascii_uppercase();
    upper.as_bytes().chunks(4).map(|chunk| String::from_utf8_lossy(chunk).into_owned()).collect::<Vec<_>>().join(" ")
}

/// The key a `KEY` property holds, read with the SDK's OpenPGP.
fn key_of<P: PGPProviderSync>(pgp: &P, property: &Property) -> Option<PinnedKey> {
    let value = property.value.rsplit(',').next()?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(value.trim()).ok()?;
    let key = pgp.public_key_import(bytes, DataEncoding::Bytes).ok()?;
    let now = UnixTimestamp::new(jiff::Timestamp::now().as_second().unsigned_abs());
    let can_encrypt = key.can_encrypt(now);
    let why_not = if can_encrypt {
        None
    } else if key.is_revoked(now) {
        Some("Revoked")
    } else if key.is_expired(now) {
        Some("Expired")
    } else {
        Some("Cannot encrypt")
    };
    Some(PinnedKey { fingerprint: shown(key.key_fingerprint().as_ref()), can_encrypt, why_not })
}

/// The group of `email` among `properties`.
fn group_of(properties: &[Property], email: &str) -> Option<String> {
    properties
        .iter()
        .find(|property| property.name == "EMAIL" && property.unescaped().trim().eq_ignore_ascii_case(email.trim()))
        .and_then(|property| property.group.clone())
}

fn in_group(property: &Property, group: &str) -> bool {
    property.group.as_ref().is_some_and(|own| own.eq_ignore_ascii_case(group))
}

fn pref_of(property: &Property) -> usize {
    property
        .params
        .iter()
        .find_map(|param| param.to_ascii_uppercase().strip_prefix("PREF=").and_then(|pref| pref.parse().ok()))
        .unwrap_or(usize::MAX)
}

/// Each address of `properties` with what its group says, `proton` saying which addresses are Proton's.
fn encryption_of<P: PGPProviderSync>(pgp: &P, properties: &[Property], proton: &dyn Fn(&str) -> bool) -> Vec<AddressEncryption> {
    let mut found = Vec::new();
    for email in properties.iter().filter(|property| property.name == "EMAIL") {
        let address = email.unescaped().trim().to_owned();
        let mut entry = AddressEncryption { proton: proton(&address), email: address, keys: Vec::new(), encrypt: None, sign: None, scheme: None };
        if let Some(group) = &email.group {
            let mut keys: Vec<&Property> = properties.iter().filter(|property| property.name == "KEY" && in_group(property, group)).collect();
            keys.sort_by_key(|property| pref_of(property));
            entry.keys = keys.into_iter().filter_map(|property| key_of(pgp, property)).collect();
            for property in properties.iter().filter(|property| in_group(property, group)) {
                let flag = || property.unescaped().trim().parse::<bool>().ok();
                match property.name.as_str() {
                    "X-PM-ENCRYPT" => entry.encrypt = flag(),
                    "X-PM-SIGN" => entry.sign = flag(),
                    "X-PM-SCHEME" => entry.scheme = Scheme::read(&property.unescaped()),
                    _ => {}
                }
            }
        }
        found.push(entry);
    }
    found
}

/// The key in `file` as a `KEY` property's value: its bytes, base64, in a `data:` URI, as the web app writes a pinned
/// key (`toKeyProperty`). An armoured or a binary key is taken; a private key gives its public part only.
fn key_value<P: PGPProviderSync>(pgp: &P, file: &[u8]) -> Result<(String, String), MailError> {
    if file.len() > MAX_KEY_FILE {
        return Err(refused("The file is too large to be a key"));
    }
    let key = pgp.public_key_import(file, DataEncoding::Auto).map_err(|_| refused("Invalid public key file"))?;
    let bytes = pgp.public_key_export(&key, DataEncoding::Bytes).map_err(sdk)?;
    let value = format!("data:application/pgp-keys;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes.as_ref()));
    Ok((value, shown(key.key_fingerprint().as_ref())))
}

/// The lines of a new card that pin the key in `file` for its one address, which a card made by Cera gives the group
/// `ITEM1`: the key, and encryption and signing turned on with it, as [`changed`] writes them. A contact made for a key
/// trusted is made with them in one request, not made and then changed (`crate::lock`).
pub(crate) fn pinned_lines(file: &[u8]) -> Result<String, MailError> {
    let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
    let (value, _) = key_value(&pgp, file)?;
    Ok(format!("ITEM1.KEY;PREF=1:{value}\r\nITEM1.X-PM-ENCRYPT:true\r\nITEM1.X-PM-SIGN:true\r\n"))
}

fn refused(words: &str) -> MailError {
    MailError::Proton(Problem::Refused { code: 0, message: words.to_owned() })
}

/// `properties` with `email`'s encryption changed by `change`, the address given a group of its own first if it has
/// none (the lowest free `ITEM<n>`). `pinned` is the new key's value and fingerprint, read already, for a key pinned.
fn changed<P: PGPProviderSync>(
    pgp: &P,
    mut properties: Vec<Property>,
    email: &str,
    change: &EncryptionChange,
    pinned: Option<(String, String)>,
) -> Result<Vec<Property>, MailError> {
    let group = match group_of(&properties, email) {
        Some(group) => group,
        None => {
            let at = properties
                .iter()
                .position(|property| property.name == "EMAIL" && property.unescaped().trim().eq_ignore_ascii_case(email.trim()))
                .ok_or_else(|| refused("That address is no longer on the card"))?;
            let used: Vec<String> = properties.iter().filter_map(|property| property.group.clone()).collect();
            let free = (1..).map(|n| format!("ITEM{n}")).find(|name| !used.iter().any(|other| other.eq_ignore_ascii_case(name)));
            let free = free.expect("a free group");
            properties[at].group = Some(free.clone());
            free
        }
    };
    let ours = |property: &Property, name: &str| property.name == name && in_group(property, &group);
    let set_flag = |properties: &mut Vec<Property>, name: &str, value: &str| {
        properties.retain(|property| !ours(property, name));
        properties.push(Property::text(Some(group.clone()), name, value));
    };
    match change {
        EncryptionChange::PinKey(_) => {
            let (value, fingerprint) = pinned.ok_or_else(|| refused("Invalid public key file"))?;
            let keys: Vec<&Property> = properties.iter().filter(|property| ours(property, "KEY")).collect();
            if keys.iter().any(|property| key_of(pgp, property).is_some_and(|key| key.fingerprint == fingerprint)) {
                return Err(refused("That key is pinned for this address already"));
            }
            let pref = keys.iter().map(|property| pref_of(property)).filter(|pref| *pref != usize::MAX).max().unwrap_or(0) + 1;
            properties.push(Property { params: vec![format!("PREF={pref}")], value, ..Property::text(Some(group.clone()), "KEY", "") });
            // A key pinned is a key to encrypt to: the web app's model turns encryption and signing on with it.
            set_flag(&mut properties, "X-PM-ENCRYPT", "true");
            set_flag(&mut properties, "X-PM-SIGN", "true");
        }
        EncryptionChange::RemoveKey(fingerprint) => {
            let before = properties.len();
            properties.retain(|property| !(ours(property, "KEY") && key_of(pgp, property).is_some_and(|key| key.fingerprint == *fingerprint)));
            if properties.len() == before {
                return Err(refused("That key is not pinned for this address"));
            }
            // With no key left there is nothing to encrypt to (the web app writes `X-PM-ENCRYPT` only with keys).
            if !properties.iter().any(|property| ours(property, "KEY")) {
                properties.retain(|property| !ours(property, "X-PM-ENCRYPT"));
            }
        }
        EncryptionChange::Encrypt(on) => {
            set_flag(&mut properties, "X-PM-ENCRYPT", if *on { "true" } else { "false" });
            // Encrypted mail is signed too (the web app: `sign = encrypt || sign`).
            if *on {
                set_flag(&mut properties, "X-PM-SIGN", "true");
            }
        }
        EncryptionChange::Sign(on) => set_flag(&mut properties, "X-PM-SIGN", if *on { "true" } else { "false" }),
        EncryptionChange::Scheme(scheme) => {
            set_flag(&mut properties, "X-PM-SCHEME", scheme.value());
            // Inline PGP is for plain text only (the web app: "PGP/Inline is only compatible with Plain Text format").
            if *scheme == Scheme::Inline {
                set_flag(&mut properties, "X-PM-MIMETYPE", "text/plain");
            } else {
                properties.retain(|property| !ours(property, "X-PM-MIMETYPE"));
            }
        }
    }
    Ok(properties)
}

impl OpenAccount {
    /// The contact `id`'s encryption, from the cards the store holds, asking Proton nothing; none when the store lacks
    /// the cards or one does not decrypt or verify (the card then says what it lacks, and nothing here is offered).
    pub async fn contact_encryption(&self, id: u64) -> Result<Option<ContactEncryption>, MailError> {
        let tether = self.context().user_stash().connection();
        let Some(mut contact) = Contact::load(LocalContactId::from(id), &tether).await.map_err(sdk)? else { return Ok(None) };
        let cards = contact.cards(&tether).await.map_err(sdk)?.to_vec();
        if cards.is_empty() {
            return Ok(None);
        }
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await?;
        let mut properties = Vec::new();
        let mut signed = false;
        for card in &cards {
            signed |= matches!(card.card_type(), ContactCardType::Signed | ContactCardType::EncryptedAndSigned);
            match card.decrypt_and_verify_sync(&pgp, &keys, &keys) {
                Ok(text) => properties.extend(vcard::parse(&String::from_utf8_lossy(&text))),
                Err(_) => return Ok(None),
            }
        }
        let emails = ContactEmail::find("WHERE local_contact_id = ?", params![id], &tether).await.map_err(sdk)?;
        // The contact's own flag first; where it is 0 (Proton's autosaved contacts often are), the mail the store holds.
        let mut by_mail = Vec::new();
        for property in properties.iter().filter(|property| property.name == "EMAIL") {
            let address = property.unescaped().trim().to_owned();
            let flagged = emails.iter().any(|email| email.is_proton && email.email.as_clear_text_str().eq_ignore_ascii_case(&address));
            if !flagged && self.proton_by_mail(&address).await {
                by_mail.push(address.to_lowercase());
            }
        }
        let proton = |address: &str| {
            emails.iter().any(|email| email.is_proton && email.email.as_clear_text_str().eq_ignore_ascii_case(address))
                || by_mail.iter().any(|known| known.eq_ignore_ascii_case(address))
        };
        Ok(Some(ContactEncryption { signed, addresses: encryption_of(&pgp, &properties, &proton) }))
    }

    /// Changes the encryption of the contact `id`'s address `email` as Proton's web app's settings for an address save
    /// it: the card read fresh from Proton, the change made in the address's group, the card put back and kept. A key
    /// file is read before anything is asked, and one that holds no key is refused in words.
    pub async fn change_encryption(&self, id: u64, email: &str, change: &EncryptionChange) -> Result<(), MailError> {
        self.needs_the_line()?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let pinned = match change {
            EncryptionChange::PinKey(file) => Some(key_value(&pgp, file)?),
            _ => None,
        };
        let Some(remote) = self.contact_remote_id(id).await else { return Err(Self::contact_not_there(id)) };
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        Contact::force_sync_with_card(LocalContactId::from(id), user.session(), &mut tether).await.map_err(sdk)?;
        let properties = self.card_properties(id).await.map_err(MailError::Sdk)?;
        let properties = changed(&pgp, properties, email, change, pinned)?;
        let cards = self.sealed(&properties).await?;
        let request = HttpReq::new(Method::PUT, format!("/contacts/v4/contacts/{remote}")).body_json(json!({ "Cards": cards })).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        self.kept(remote).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(text: &str) -> Vec<Property> {
        vcard::parse(&format!("BEGIN:VCARD\r\nVERSION:4.0\r\n{text}END:VCARD"))
    }

    fn lines(properties: &[Property]) -> Vec<String> {
        let line = |property: &Property| vcard::write(std::slice::from_ref(property)).lines().nth(2).unwrap_or_default().to_owned();
        properties.iter().map(line).collect()
    }

    #[test]
    fn a_fingerprint_is_shown_in_groups_of_four() {
        assert_eq!(shown("c5e0f1a2b3c4d5e6"), "C5E0 F1A2 B3C4 D5E6");
        assert_eq!(shown("abcdef"), "ABCD EF");
    }

    #[test]
    fn each_address_says_what_its_group_holds() {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let properties = card(
            "FN:Anna\r\nITEM1.EMAIL:anna@proton.me\r\nITEM2.EMAIL:anna@example.com\r\nITEM2.X-PM-ENCRYPT:false\r\n\
             ITEM2.X-PM-SIGN:true\r\nITEM2.X-PM-SCHEME:pgp-inline\r\nEMAIL:loose@example.com\r\n",
        );
        let found = encryption_of(&pgp, &properties, &|address| address.ends_with("proton.me"));
        assert_eq!(found.len(), 3);
        assert!(found[0].proton && found[0].keys.is_empty());
        assert_eq!(found[0].summary(), "Uses Proton's keys");
        assert_eq!((found[1].encrypt, found[1].sign, found[1].scheme), (Some(false), Some(true), Some(Scheme::Inline)));
        assert_eq!(found[2].summary(), "No key: messages to this address are not end-to-end encrypted");
        let signing_only = AddressEncryption {
            keys: vec![PinnedKey { fingerprint: "ABCD".to_owned(), can_encrypt: false, why_not: Some("Cannot encrypt") }],
            encrypt: Some(true),
            ..found[2].clone()
        };
        assert!(signing_only.summary().contains("cannot encrypt"), "a key that cannot encrypt is never said to");
    }

    #[test]
    fn a_preference_is_set_in_the_addresss_group_and_an_address_with_none_gets_one() {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let properties = card("FN:Anna\r\nITEM1.EMAIL:a@example.com\r\nITEM1.X-PM-SIGN:false\r\nEMAIL:b@example.com\r\n");
        let signed = changed(&pgp, properties.clone(), "a@example.com", &EncryptionChange::Sign(true), None).expect("changed");
        assert_eq!(lines(&signed), ["FN:Anna", "ITEM1.EMAIL:a@example.com", "EMAIL:b@example.com", "ITEM1.X-PM-SIGN:true"]);
        let inline = changed(&pgp, properties.clone(), "B@example.com", &EncryptionChange::Scheme(Scheme::Inline), None).expect("changed");
        assert_eq!(
            lines(&inline),
            ["FN:Anna", "ITEM1.EMAIL:a@example.com", "ITEM1.X-PM-SIGN:false", "ITEM2.EMAIL:b@example.com", "ITEM2.X-PM-SCHEME:pgp-inline", "ITEM2.X-PM-MIMETYPE:text/plain"]
        );
        let encrypt = changed(&pgp, properties.clone(), "a@example.com", &EncryptionChange::Encrypt(true), None).expect("changed");
        assert!(lines(&encrypt).contains(&"ITEM1.X-PM-ENCRYPT:true".to_owned()) && lines(&encrypt).contains(&"ITEM1.X-PM-SIGN:true".to_owned()));
        assert!(changed(&pgp, properties.clone(), "c@example.com", &EncryptionChange::Sign(true), None).is_err(), "no such address");
        assert!(changed(&pgp, properties, "a@example.com", &EncryptionChange::RemoveKey("AAAA".to_owned()), None).is_err(), "no such key");
    }

    #[test]
    fn a_file_with_no_key_is_refused_in_words() {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let error = key_value(&pgp, b"not a key").expect_err("refused");
        assert!(error.to_string().contains("Invalid public key file"), "{error}");
        assert!(key_value(&pgp, &vec![0; MAX_KEY_FILE + 1]).is_err());
    }
}
