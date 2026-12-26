//! Creating and changing a contact as Proton's web app does (`packages/shared/lib/api/contacts.ts`,
//! `contacts/encrypt.ts`, `useSaveVCardContact.tsx`): the vCard split into a signed card Proton's server reads (the
//! name, the UID, the addresses and their sending preferences), an encrypted and signed card for the rest, and a clear
//! card for the contact's groups, all signed with the user's primary key, the private card encrypted to it.
//!
//! A change keeps every property Cera does not show (a picture, a birthday, an address's sending preferences, its
//! groups), and the UID.

use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_crypto_inbox::proton_crypto_account::contacts::{DecryptableVerifiableCard as _, EncryptableAndSignableCard};
use mail_crypto_inbox::proton_crypto_account::keys::{UnlockedUserKeys, UserKeySelector};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use serde::Deserialize;
use serde_json::{Value, json};

use super::vcard::{self, Property};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// What the person writes about a contact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactFields {
    /// The name shown (vCard FN). Required.
    pub name: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub organizations: Vec<String>,
    pub notes: Vec<String>,
}

/// The longest name Proton takes (the web app's `MAX_CONTACT_NAME_LENGTH` for FN).
const MAX_NAME: usize = 190;

/// The properties Proton keeps in the clear: the groups (`CLEAR_FIELDS`, less VERSION, which every card has).
const CLEAR: [&str; 2] = ["PRODID", "CATEGORIES"];
/// The properties Proton keeps signed (`SIGNED_FIELDS`): what its server reads to send to an address.
const SIGNED: [&str; 11] =
    ["PRODID", "FN", "UID", "EMAIL", "KEY", "X-PM-MIMETYPE", "X-PM-ENCRYPT", "X-PM-ENCRYPT-UNTRUSTED", "X-PM-SIGN", "X-PM-SCHEME", "X-PM-TLS"];

/// The properties a contact's fields set; every other property is kept as it was.
const SHOWN: [&str; 5] = ["FN", "EMAIL", "TEL", "ORG", "NOTE"];

impl OpenAccount {
    /// Creates a contact and gives its ID, once it is in the store.
    pub async fn create_contact(&self, fields: &ContactFields) -> Result<u64, MailError> {
        check(fields)?;
        let uid = format!("cera-{}", uuid());
        let properties = written(vec![Property::text(None, "UID", &uid)], fields);
        let cards = self.sealed(&properties).await?;
        let body = json!({ "Contacts": [{ "Cards": cards }], "Overwrite": 0, "Labels": 0 });
        let request = HttpReq::new(Method::POST, "/contacts/v4/contacts").body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let created: Created = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let answer = created
            .responses
            .into_iter()
            .next()
            .map(|item| item.response)
            .ok_or_else(|| MailError::Sdk("Proton answered no contact".to_owned()))?;
        if answer.code != 1000 {
            return Err(MailError::Proton(Problem::Refused { code: answer.code, message: answer.error.unwrap_or_default() }));
        }
        let remote = answer.contact.as_ref().and_then(|contact| contact["ID"].as_str()).map(str::to_owned);
        let remote = remote.ok_or_else(|| MailError::Sdk("Proton made the contact but did not say its ID".to_owned()))?;
        self.kept(remote).await
    }

    /// Changes the contact `id` to say `fields`, keeping what Cera does not show.
    pub async fn update_contact(&self, id: u64, fields: &ContactFields) -> Result<(), MailError> {
        check(fields)?;
        let local = LocalContactId::from(id);
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        Contact::sync_with_card(local, user.session(), &mut tether).await.map_err(sdk)?;
        let mut contact = Contact::load(local, &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("no contact {id}")))?;
        let remote = contact.remote_id.clone().ok_or_else(|| MailError::Sdk(format!("contact {id} is not at Proton yet")))?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await?;
        let mut kept = Vec::new();
        for card in contact.cards(&tether).await.map_err(sdk)? {
            let text = card.decrypt_and_verify_sync(&pgp, &keys, &keys).map_err(sdk)?;
            kept.extend(vcard::parse(&String::from_utf8_lossy(&text)));
        }
        if !kept.iter().any(|property| property.name == "UID") {
            kept.push(Property::text(None, "UID", &format!("cera-{}", uuid())));
        }
        let properties = written(kept, fields);
        let cards = self.sealed(&properties).await?;
        let request = HttpReq::new(Method::PUT, format!("/contacts/v4/contacts/{remote}"))
            .body_json(json!({ "Cards": cards }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        self.kept(remote.to_string()).await?;
        Ok(())
    }

    /// Fetches the contact Proton keeps as `remote` into the store, cards and all, so the windows show it at once
    /// rather than at Proton's next event; gives its local ID.
    async fn kept(&self, remote: String) -> Result<u64, MailError> {
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        let synced = Contact::sync_contacts_by_ids(user.session(), vec![remote.into()], &mut tether).await.map_err(sdk)?;
        synced.first().map(|contact| contact.id().as_u64()).ok_or_else(|| MailError::Sdk("the contact was not kept".to_owned()))
    }

    async fn user_keys<P: PGPProviderSync>(&self, pgp: &P) -> Result<UnlockedUserKeys<P>, MailError> {
        let user = self.context().user_context();
        let tether = user.mail_stash().connection();
        user.crypto_key_service()
            .load_with_tether(user, &tether)
            .user_keys(pgp)
            .await
            .map(UserKeySelector::into_raw_keys)
            .map_err(sdk)
    }

    /// The cards for `properties`, signed and encrypted with the user's primary key.
    async fn sealed(&self, properties: &[Property]) -> Result<Vec<Value>, MailError> {
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await?;
        let key = keys.first().ok_or_else(|| MailError::Sdk("the account has no user key".to_owned()))?;
        let is = |names: &[&str], property: &Property| names.contains(&property.name.as_str());
        let clear: Vec<Property> = properties.iter().filter(|p| is(&CLEAR, p)).cloned().collect();
        let signed: Vec<Property> = properties.iter().filter(|p| is(&SIGNED, p)).cloned().collect();
        let private: Vec<Property> =
            properties.iter().filter(|p| !is(&CLEAR, p) && !is(&SIGNED, p)).cloned().collect();

        let mut cards = Vec::new();
        // A clear card only for groups, as the web app writes one.
        if clear.iter().any(|property| property.name == "CATEGORIES") {
            cards.push(json!({ "Type": 0, "Data": vcard::write(&clear), "Signature": null }));
        }
        let card = Card(vcard::write(&signed));
        let signature = card.sign_sync(&pgp, key).map_err(sdk)?;
        cards.push(json!({ "Type": 2, "Data": card.0, "Signature": signature.to_string() }));
        if !private.is_empty() {
            let (encrypted, signature) = Card(vcard::write(&private)).encrypt_and_sign_sync(&pgp, key).map_err(sdk)?;
            cards.push(json!({ "Type": 3, "Data": encrypted.to_string(), "Signature": signature.to_string() }));
        }
        Ok(cards)
    }
}

struct Card(String);

impl EncryptableAndSignableCard for Card {
    fn plaintext_card_data(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    responses: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    response: Answer,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer {
    code: u32,
    error: Option<String>,
    contact: Option<Value>,
}

fn check(fields: &ContactFields) -> Result<(), MailError> {
    let name = fields.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(MailError::Proton(Problem::Refused {
            code: 0,
            message: format!("a contact needs a name of 1 to {MAX_NAME} characters"),
        }));
    }
    if let Some(bad) = fields.emails.iter().find(|email| !email.trim().contains('@')) {
        return Err(MailError::Proton(Problem::Refused { code: 0, message: format!("{bad} is not an email address") }));
    }
    Ok(())
}

/// `kept` changed to say `fields`: the shown properties set anew, everything else as it was. An address kept keeps
/// its group (and so its sending preferences and contact groups); a removed address's group goes with it; a new one
/// gets the lowest free `ITEM<n>`, as the web app gives it.
fn written(kept: Vec<Property>, fields: &ContactFields) -> Vec<Property> {
    let is_shown = |property: &Property| SHOWN.contains(&property.name.as_str());
    let old_emails: Vec<Property> = kept.iter().filter(|property| property.name == "EMAIL").cloned().collect();
    let old_phones: Vec<Property> = kept.iter().filter(|property| property.name == "TEL").cloned().collect();
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let new_emails: Vec<&str> = fields.emails.iter().map(|email| email.trim()).filter(|email| !email.is_empty()).collect();
    let gone_groups: Vec<String> = old_emails
        .iter()
        .filter(|old| !new_emails.iter().any(|new| same(new, &old.unescaped())))
        .filter_map(|old| old.group.clone())
        .collect();

    let mut properties: Vec<Property> = kept
        .into_iter()
        .filter(|property| !is_shown(property))
        .filter(|property| property.group.as_ref().is_none_or(|group| !gone_groups.iter().any(|gone| gone.eq_ignore_ascii_case(group))))
        .collect();
    let mut used: Vec<String> = properties.iter().filter_map(|property| property.group.clone()).collect();
    used.extend(old_emails.iter().filter_map(|old| old.group.clone()));

    properties.insert(0, Property::text(None, "FN", fields.name.trim()));
    for (n, email) in new_emails.iter().enumerate() {
        let property = match old_emails.iter().find(|old| same(email, &old.unescaped())) {
            Some(old) => Property { value: vcard::escape(email), ..old.clone() },
            None => {
                let group = (1..).map(|n| format!("ITEM{n}")).find(|group| !used.iter().any(|u| u.eq_ignore_ascii_case(group)));
                let group = group.expect("a free group");
                used.push(group.clone());
                Property::text(Some(group), "EMAIL", email)
            }
        };
        properties.push(property.with_pref(n + 1));
    }
    let phones = fields.phones.iter().map(|phone| phone.trim()).filter(|phone| !phone.is_empty());
    for (n, phone) in phones.enumerate() {
        let property = match old_phones.iter().find(|old| old.unescaped() == phone) {
            Some(old) => old.clone(),
            None => Property::text(None, "TEL", phone),
        };
        properties.push(property.with_pref(n + 1));
    }
    for organization in fields.organizations.iter().filter(|text| !text.trim().is_empty()) {
        properties.push(Property::part(None, "ORG", organization.trim()));
    }
    for note in fields.notes.iter().filter(|text| !text.trim().is_empty()) {
        properties.push(Property::text(None, "NOTE", note.trim()));
    }
    properties
}

/// A random UUID (version 4), for a new contact's UID.
fn uuid() -> String {
    let mut bytes = generate_secure_random_bytes::<16>();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(emails: &[&str]) -> ContactFields {
        ContactFields { name: "Ada".to_owned(), emails: emails.iter().map(|&e| e.to_owned()).collect(), ..ContactFields::default() }
    }

    #[test]
    fn a_kept_address_keeps_its_group_and_a_removed_ones_goes() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Old\r\nUID:u\r\nITEM1.EMAIL;PREF=1:a@example.com\r\nITEM1.X-PM-SIGN:true\r\n\
             ITEM2.EMAIL;PREF=2:b@example.com\r\nITEM2.CATEGORIES:Friends\r\nBDAY:19151210\r\nEND:VCARD",
        );
        let properties = written(kept, &fields(&["b@example.com", "c@example.com"]));
        let line = |property: &Property| vcard::write(std::slice::from_ref(property)).lines().nth(2).unwrap_or_default().to_owned();
        let lines: Vec<String> = properties.iter().map(line).collect();
        assert_eq!(
            lines,
            ["FN:Ada", "UID:u", "ITEM2.CATEGORIES:Friends", "BDAY:19151210", "ITEM2.EMAIL;PREF=1:b@example.com", "ITEM3.EMAIL;PREF=2:c@example.com"]
        );
    }

    #[test]
    fn a_name_is_needed() {
        assert!(check(&ContactFields::default()).is_err());
        assert!(check(&fields(&["not an address"])).is_err());
        assert!(check(&fields(&["ada@example.com"])).is_ok());
    }
}
