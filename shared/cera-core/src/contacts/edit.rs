//! Creating and changing a contact as Proton's web app does (`packages/shared/lib/api/contacts.ts`,
//! `contacts/encrypt.ts`, `useSaveVCardContact.tsx`): the vCard split into a signed card Proton's server reads (the
//! name, the UID, the addresses and their sending preferences), an encrypted and signed card for the rest, and a clear
//! card for the contact's groups, all signed with the user's primary key, the private card encrypted to it.
//!
//! The name's parts (N), the work fields and the rest go in the encrypted card, as the web app's `SIGNED_FIELDS` has
//! only FN, UID, EMAIL and the keys' preferences signed in the clear.
//!
//! A change keeps every property Cera does not show (an address's sending preferences, its groups, a logo, a property
//! of another client's), and the UID; a value left as it was keeps its property as written, its type and group with it.

use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_crypto_inbox::proton_crypto_account::contacts::{DecryptableVerifiableCard as _, EncryptableAndSignableCard};
use mail_crypto_inbox::proton_crypto_account::keys::{UnlockedUserKeys, UserKeySelector};
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use mail_vcard::values::date_and_or_time::MaybeDateAndOrTime;
use serde::Deserialize;
use serde_json::{Value, json};

use super::fields::{self, Organization};
use super::vcard::{self, Property};
use super::{Birthday, ContactPicture, NameParts, PostalAddress};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// What the person writes about a contact: every field of [`super::ContactCard`] but its logos and members, which an
/// edit keeps as they were.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactFields {
    /// The name shown (vCard FN). Required: when empty, the one the parts make ([`ContactFields::display_name`]).
    pub name: String,
    /// The name in its parts (vCard N); all empty writes none.
    pub name_parts: NameParts,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub addresses: Vec<PostalAddress>,
    pub birthday: Option<Birthday>,
    pub picture: Option<ContactPicture>,
    pub titles: Vec<String>,
    pub roles: Vec<String>,
    pub organizations: Vec<Organization>,
    pub notes: Vec<String>,
    pub nicknames: Vec<String>,
    pub websites: Vec<String>,
    pub anniversary: Option<Birthday>,
    pub gender: Option<String>,
    pub languages: Vec<String>,
    pub time_zones: Vec<String>,
}

/// Whether a contact is still as a change left it ([`OpenAccount::standing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoStanding {
    /// Every field the change set is as it set it, so taking it back loses nothing.
    AsLeft,
    /// Another device has changed a field the change set since: taking it back would write over that.
    Changed,
    /// The contact is no longer in the store: deleted elsewhere.
    Gone,
}

/// Whether `stored` still has, in each field that `after` differs from `before` in, what `after` has.
fn held_as(stored: &ContactFields, after: &ContactFields, before: &ContactFields) -> bool {
    fn held<T: PartialEq>(stored: &T, after: &T, before: &T) -> bool {
        after == before || stored == after
    }
    held(&stored.name, &after.name, &before.name)
        && held(&stored.name_parts, &after.name_parts, &before.name_parts)
        && held(&stored.emails, &after.emails, &before.emails)
        && held(&stored.phones, &after.phones, &before.phones)
        && held(&stored.addresses, &after.addresses, &before.addresses)
        && held(&stored.birthday, &after.birthday, &before.birthday)
        && held(&stored.picture, &after.picture, &before.picture)
        && held(&stored.titles, &after.titles, &before.titles)
        && held(&stored.roles, &after.roles, &before.roles)
        && held(&stored.organizations, &after.organizations, &before.organizations)
        && held(&stored.notes, &after.notes, &before.notes)
        && held(&stored.nicknames, &after.nicknames, &before.nicknames)
        && held(&stored.websites, &after.websites, &before.websites)
        && held(&stored.anniversary, &after.anniversary, &before.anniversary)
        && held(&stored.gender, &after.gender, &before.gender)
        && held(&stored.languages, &after.languages, &before.languages)
        && held(&stored.time_zones, &after.time_zones, &before.time_zones)
}

/// The longest name Proton takes (the web app's `MAX_CONTACT_NAME_LENGTH` for FN).
const MAX_NAME: usize = 190;

/// The properties Proton keeps in the clear: the groups (`CLEAR_FIELDS`, less VERSION, which every card has).
const CLEAR: [&str; 2] = ["PRODID", "CATEGORIES"];
/// The properties Proton keeps signed (`SIGNED_FIELDS`): what its server reads to send to an address.
const SIGNED: [&str; 11] =
    ["PRODID", "FN", "UID", "EMAIL", "KEY", "X-PM-MIMETYPE", "X-PM-ENCRYPT", "X-PM-ENCRYPT-UNTRUSTED", "X-PM-SIGN", "X-PM-SCHEME", "X-PM-TLS"];

/// The properties a contact's fields set; every other property is kept as it was.
const SHOWN: [&str; 17] = [
    "FN", "N", "EMAIL", "TEL", "ADR", "BDAY", "PHOTO", "TITLE", "ROLE", "ORG", "NOTE", "NICKNAME", "URL", "ANNIVERSARY",
    "GENDER", "LANG", "TZ",
];

impl OpenAccount {
    /// Creates a contact and gives its ID, once it is in the store.
    pub async fn create_contact(&self, fields: &ContactFields) -> Result<u64, MailError> {
        self.create_contact_with(fields, "").await
    }

    /// [`OpenAccount::create_contact`] with the properties of `card` (vCard lines) added as written: for `cera-dev`
    /// to make a lab contact as another client writes one (a vCard 3 PHOTO, say), which Cera itself never writes.
    #[doc(hidden)]
    pub async fn create_contact_with(&self, fields: &ContactFields, card: &str) -> Result<u64, MailError> {
        check(fields)?;
        self.needs_the_line()?;
        let uid = format!("cera-{}", uuid());
        let mut properties = written(vec![Property::text(None, "UID", &uid)], fields);
        properties.extend(vcard::parse(card));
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

    /// Changes the contact `id` from `shown`, the fields the window read, to `fields`, keeping what Cera does not
    /// show. The contact is read fresh from Proton first, and a field the person left as shown takes what Proton has
    /// now: a change made on another device since the window read the card, that the event loop has not brought yet,
    /// is kept rather than written over with the old card.
    pub async fn update_contact(&self, id: u64, shown: &ContactFields, fields: &ContactFields) -> Result<(), MailError> {
        check(fields)?;
        self.needs_the_line()?;
        let local = LocalContactId::from(id);
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        // A contact deleted elsewhere is gone from the store once the event arrives: nothing is asked or written for it
        // (the SDK's own answer, `ContactDoesNotHaveRemoteId`, would not say why).
        if self.contact_remote_id(id).await.is_none() {
            return Err(Self::contact_not_there(id));
        }
        Contact::force_sync_with_card(local, user.session(), &mut tether).await.map_err(sdk)?;
        let fields = &merged(shown, fields, self.contact(id).await?.into());
        check(fields)?;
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

    /// A change that Proton must have at once (a card is written against Proton's fresh copy) cannot be made while the
    /// SDK's network monitor knows the account offline: it says so at once, as a request out of reach takes about ten
    /// seconds to fail with the SDK's own words (ARCHITECTURE.md, "Using the SDK").
    pub(crate) fn needs_the_line(&self) -> Result<(), MailError> {
        if self.known_offline() {
            return Err(MailError::Proton(Problem::Offline));
        }
        Ok(())
    }

    /// Whether the contact `id` is still as a change of it from `before` to `after` left it, as the store has it (no
    /// request): for Undo, which would write `before` back over whatever another device has put there since. A
    /// contact made is `before` the default fields. A card the store cannot give whole cannot be compared, and is
    /// taken as it was left.
    pub async fn standing(&self, id: u64, after: &ContactFields, before: &ContactFields) -> Result<UndoStanding, MailError> {
        let tether = self.context().user_stash().connection();
        // A contact deleted here is only marked until Proton has the deletion, and listed no more.
        let kept = Contact::load(LocalContactId::from(id), &tether).await.map_err(sdk)?;
        if kept.is_none_or(|contact| contact.deleted) {
            return Ok(UndoStanding::Gone);
        }
        let Some(read) = self.stored_contact(id).await? else { return Ok(UndoStanding::AsLeft) };
        if !read.is_complete() {
            return Ok(UndoStanding::AsLeft);
        }
        Ok(if held_as(&ContactFields::from(read.card), after, before) { UndoStanding::AsLeft } else { UndoStanding::Changed })
    }

    /// Fetches the contact Proton keeps as `remote` into the store, cards and all, so the windows show it at once
    /// rather than at Proton's next event; gives its local ID.
    pub(super) async fn kept(&self, remote: String) -> Result<u64, MailError> {
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        let synced = Contact::sync_contacts_by_ids(user.session(), vec![remote.into()], &mut tether).await.map_err(sdk)?;
        synced.first().map(|contact| contact.id().as_u64()).ok_or_else(|| MailError::Sdk("the contact was not kept".to_owned()))
    }

    pub(crate) async fn user_keys<P: PGPProviderSync>(&self, pgp: &P) -> Result<UnlockedUserKeys<P>, MailError> {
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
    pub(super) async fn sealed(&self, properties: &[Property]) -> Result<Vec<Value>, MailError> {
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

impl From<super::ContactCard> for ContactFields {
    fn from(card: super::ContactCard) -> Self {
        let super::ContactCard {
            id: _,
            name,
            name_parts,
            emails,
            phones,
            addresses,
            birthday,
            picture,
            titles,
            roles,
            organizations,
            notes,
            nicknames,
            websites,
            anniversary,
            gender,
            languages,
            time_zones,
            logos: _,
            members: _,
        } = card;
        Self {
            name,
            name_parts,
            emails,
            phones,
            addresses,
            birthday,
            picture,
            titles,
            roles,
            organizations,
            notes,
            nicknames,
            websites,
            anniversary,
            gender,
            languages,
            time_zones,
        }
    }
}

/// `mine` where the person changed a field from what they were `shown`, and what Proton has now (`theirs`) for each
/// field they left alone.
fn merged(shown: &ContactFields, mine: &ContactFields, theirs: ContactFields) -> ContactFields {
    fn pick<T: PartialEq + Clone>(shown: &T, mine: &T, theirs: T) -> T {
        if mine == shown { theirs } else { mine.clone() }
    }
    ContactFields {
        name: pick(&shown.name, &mine.name, theirs.name),
        name_parts: pick(&shown.name_parts, &mine.name_parts, theirs.name_parts),
        emails: pick(&shown.emails, &mine.emails, theirs.emails),
        phones: pick(&shown.phones, &mine.phones, theirs.phones),
        addresses: pick(&shown.addresses, &mine.addresses, theirs.addresses),
        birthday: pick(&shown.birthday, &mine.birthday, theirs.birthday),
        picture: pick(&shown.picture, &mine.picture, theirs.picture),
        titles: pick(&shown.titles, &mine.titles, theirs.titles),
        roles: pick(&shown.roles, &mine.roles, theirs.roles),
        organizations: pick(&shown.organizations, &mine.organizations, theirs.organizations),
        notes: pick(&shown.notes, &mine.notes, theirs.notes),
        nicknames: pick(&shown.nicknames, &mine.nicknames, theirs.nicknames),
        websites: pick(&shown.websites, &mine.websites, theirs.websites),
        anniversary: pick(&shown.anniversary, &mine.anniversary, theirs.anniversary),
        gender: pick(&shown.gender, &mine.gender, theirs.gender),
        languages: pick(&shown.languages, &mine.languages, theirs.languages),
        time_zones: pick(&shown.time_zones, &mine.time_zones, theirs.time_zones),
    }
}

fn check(fields: &ContactFields) -> Result<(), MailError> {
    match fields.problem() {
        Some(message) => Err(MailError::Proton(Problem::Refused { code: 0, message })),
        None => Ok(()),
    }
}

impl ContactFields {
    /// Whether the contact has `address` already (compared as mail compares: case aside).
    pub fn has_email(&self, address: &str) -> bool {
        let wanted = address.trim().to_lowercase();
        self.emails.iter().any(|email| email.trim().to_lowercase() == wanted)
    }

    /// The fields with `address` as one more email (Add to Existing Contact…), the rest as it was; none where the
    /// contact has it already or `address` is empty, since there is nothing to add.
    pub fn with_email_added(&self, address: &str) -> Option<ContactFields> {
        let address = address.trim();
        if address.is_empty() || self.has_email(address) {
            return None;
        }
        let mut fields = self.clone();
        fields.emails.push(address.to_owned());
        Some(fields)
    }

    /// The name shown (FN) the fields give: the one typed, else the one the parts make ("Prof. Jane Doe, PhD").
    pub fn display_name(&self) -> String {
        match self.name.trim() {
            "" => self.name_parts.display(),
            typed => typed.to_owned(),
        }
    }

    /// What is wrong with the fields, in words a form shows next to them, or none: Proton refuses a contact with no
    /// name (or one over [`MAX_NAME`]), an address with no `@` and a birthday that is not a day, so a window says so
    /// before it asks.
    pub fn problem(&self) -> Option<String> {
        let name = self.display_name();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Some(format!("a contact needs a name of 1 to {MAX_NAME} characters"));
        }
        if let Some(bad) = self.emails.iter().find(|email| !email.trim().is_empty() && !email.trim().contains('@')) {
            return Some(format!("{bad} is not an email address"));
        }
        let not_a_day = |date: &Option<Birthday>| matches!(*date, Some(Birthday::Date { year, month, day }) if !Birthday::is_a_day(year, month, day));
        if not_a_day(&self.birthday) {
            return Some("the birthday is not a day".to_owned());
        }
        not_a_day(&self.anniversary).then(|| "the anniversary is not a day".to_owned())
    }
}

/// `kept` changed to say `fields`: the shown properties set anew, everything else as it was. An address kept keeps
/// its group (and so its sending preferences and contact groups); a removed address's group goes with it; a new one
/// gets the lowest free `ITEM<n>`, as the web app gives it.
fn written(kept: Vec<Property>, fields: &ContactFields) -> Vec<Property> {
    let is_shown = |property: &Property| SHOWN.contains(&property.name.as_str());
    let old_emails: Vec<Property> = kept.iter().filter(|property| property.name == "EMAIL").cloned().collect();
    let old_phones: Vec<Property> = kept.iter().filter(|property| property.name == "TEL").cloned().collect();
    let old_addresses: Vec<Property> = kept.iter().filter(|property| property.name == "ADR").cloned().collect();
    let old_birthday = kept.iter().find(|property| property.name == "BDAY").cloned();
    let old_pictures: Vec<Property> = kept.iter().filter(|property| property.name == "PHOTO").cloned().collect();
    let old_of = |name: &str| kept.iter().filter(|property| property.name == name).cloned().collect::<Vec<Property>>();
    let (old_names, old_titles, old_roles, old_organizations) = (old_of("N"), old_of("TITLE"), old_of("ROLE"), old_of("ORG"));
    let (old_nicknames, old_websites, old_anniversaries) = (old_of("NICKNAME"), old_of("URL"), old_of("ANNIVERSARY"));
    let (old_genders, old_languages, old_time_zones) = (old_of("GENDER"), old_of("LANG"), old_of("TZ"));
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

    properties.insert(0, Property::text(None, "FN", &fields.display_name()));
    // The parts as the card had them stay as written; none are written for a name that has none.
    let parts = fields.name_parts.trimmed();
    if !parts.is_empty() {
        let first = fields::preferred(&old_names, "N").first().copied().cloned();
        let kept = first.filter(|old| NameParts::of_property(old) == parts);
        properties.insert(1, kept.unwrap_or_else(|| parts.property()));
    }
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
    for address in fields.addresses.iter().filter(|address| !address.is_empty()).map(PostalAddress::trimmed) {
        let property = match old_addresses.iter().find(|old| postal(old) == address) {
            Some(old) => old.clone(),
            None => Property::parts(
                None,
                "ADR",
                &["", "", &address.street, &address.city, &address.region, &address.postal_code, &address.country],
            ),
        };
        properties.push(property);
    }
    let words = |birthday: &&Birthday| !matches!(birthday, Birthday::Text(text) if text.trim().is_empty());
    if let Some(birthday) = fields.birthday.as_ref().filter(words) {
        let kept = old_birthday.filter(|old| Birthday::read(MaybeDateAndOrTime::from(old.unescaped())).as_ref() == Some(birthday));
        properties.push(kept.unwrap_or_else(|| birthday_property(birthday)));
    }
    // The picture shown is the card's first; left as it was, every picture the card has stays as written.
    if let Some(picture) = &fields.picture {
        let first = ContactPicture::shown_of(&old_pictures);
        if first.as_ref() == Some(picture) {
            properties.extend(old_pictures);
        } else {
            // A URI, written as it is: escaping its comma would break a `data:` one.
            properties.push(Property { params: vec!["PREF=1".to_owned()], value: picture.uri(), ..Property::text(None, "PHOTO", "") });
        }
    }
    properties.extend(each(&old_titles, &fields.titles, fields::text_of, |title| Property::text(None, "TITLE", title)));
    properties.extend(each(&old_roles, &fields.roles, fields::text_of, |role| Property::text(None, "ROLE", role)));
    let organizations: Vec<Organization> = fields.organizations.iter().filter(|organization| !organization.is_empty()).map(Organization::trimmed).collect();
    properties.extend(kept_or_new(&old_organizations, &organizations, Organization::of_property, Organization::property));
    for note in fields.notes.iter().filter(|text| !text.trim().is_empty()) {
        properties.push(Property::text(None, "NOTE", note.trim()));
    }
    properties.extend(each(&old_nicknames, &fields.nicknames, fields::nickname_of, |nickname| Property::text(None, "NICKNAME", nickname)));
    properties.extend(each(&old_websites, &fields.websites, fields::text_of, |website| Property::text(None, "URL", website)));
    if let Some(anniversary) = fields.anniversary.as_ref().filter(words) {
        let kept = old_anniversaries.iter().find(|old| fields::date_of(old).as_ref() == Some(anniversary)).cloned();
        properties.push(kept.unwrap_or_else(|| Property { name: "ANNIVERSARY".to_owned(), ..birthday_property(anniversary) }));
    }
    if let Some(gender) = fields.gender.as_deref().map(str::trim).filter(|gender| !gender.is_empty()) {
        let first = fields::preferred(&old_genders, "GENDER").first().copied().cloned();
        let kept = first.as_ref().filter(|old| fields::gender_of(old) == gender).cloned();
        properties.push(kept.unwrap_or_else(|| fields::gender_property(gender, first.as_ref())));
    }
    properties.extend(each(&old_languages, &fields.languages, fields::text_of, |language| Property::text(None, "LANG", language)));
    properties.extend(each(&old_time_zones, &fields.time_zones, fields::text_of, |zone| Property::text(None, "TZ", zone)));
    properties
}

/// A property for each of `values` (trimmed, the empty left out): the old one that reads as it does, as written (its
/// type, group and parameters with it), each old one taken once; else one made by `make`.
fn each(old: &[Property], values: &[String], read: fn(&Property) -> String, make: impl Fn(&str) -> Property) -> Vec<Property> {
    let values: Vec<String> = values.iter().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()).collect();
    kept_or_new(old, &values, read, |value: &String| make(value))
}

/// [`each`] for values of any kind: the old property that `read` reads as the value, else `make`'s.
fn kept_or_new<T: PartialEq>(old: &[Property], values: &[T], read: impl Fn(&Property) -> T, make: impl Fn(&T) -> Property) -> Vec<Property> {
    let mut left: Vec<&Property> = old.iter().collect();
    values
        .iter()
        .map(|value| match left.iter().position(|old| read(old) == *value) {
            Some(at) => left.remove(at).clone(),
            None => make(value),
        })
        .collect()
}

/// An ADR property's parts as [`PostalAddress`] has them (post box; extended address; street; city; region; postal
/// code; country).
fn postal(property: &Property) -> PostalAddress {
    let parts = property.components();
    let part = |at: usize| parts.get(at).map(|part| part.trim().to_owned()).unwrap_or_default();
    PostalAddress { street: part(2), city: part(3), region: part(4), postal_code: part(5), country: part(6) }
}

/// A birthday as the web app writes one (`yyyyMMdd`), a day without a year as vCard 4 writes it (`--MMdd`), words as
/// text.
fn birthday_property(birthday: &Birthday) -> Property {
    match birthday {
        Birthday::Date { year: Some(year), month, day } => {
            Property { value: format!("{year:04}{month:02}{day:02}"), ..Property::text(None, "BDAY", "") }
        }
        Birthday::Date { year: None, month, day } => {
            Property { value: format!("--{month:02}{day:02}"), ..Property::text(None, "BDAY", "") }
        }
        Birthday::Text(text) => Property { params: vec!["VALUE=text".to_owned()], ..Property::text(None, "BDAY", text.trim()) },
    }
}

/// A random UUID (version 4), for a new contact's UID.
pub(super) fn uuid() -> String {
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
    fn an_address_is_added_once_and_the_rest_stays() {
        let ada = fields(&["ada@example.com"]);
        let more = ada.with_email_added(" ada@work.example ").expect("a new address");
        assert_eq!(more.emails, ["ada@example.com", "ada@work.example"], "the new address last, trimmed");
        assert_eq!(ContactFields { emails: ada.emails.clone(), ..more }, ada, "nothing else changes");
        assert_eq!(ada.with_email_added("ADA@Example.com"), None, "the card has it already, in another case");
        assert_eq!(ada.with_email_added("  "), None);
        assert_eq!(fields(&[]).with_email_added("a@example.org").map(|fields| fields.emails), Some(vec!["a@example.org".to_owned()]));
    }

    /// What the person changed is theirs, even where Proton's card changed too; what they left takes Proton's.
    #[test]
    fn a_field_left_as_shown_takes_protons_and_a_changed_one_the_persons() {
        let shown = ContactFields { phones: vec!["1".to_owned()], ..fields(&["a@example.com"]) };
        let mine = ContactFields { name: "Ada Lovelace".to_owned(), emails: vec![], ..shown.clone() };
        let theirs = ContactFields {
            name: "Ada King".to_owned(),
            phones: vec!["1".to_owned(), "2".to_owned()],
            notes: vec!["from the phone".to_owned()],
            ..fields(&["a@example.com", "b@example.com"])
        };
        let expected = ContactFields {
            name: "Ada Lovelace".to_owned(),
            emails: vec![],
            phones: vec!["1".to_owned(), "2".to_owned()],
            notes: vec!["from the phone".to_owned()],
            ..ContactFields::default()
        };
        assert_eq!(merged(&shown, &mine, theirs), expected);
    }

    #[test]
    fn a_kept_address_keeps_its_group_and_a_removed_ones_goes() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Old\r\nUID:u\r\nITEM1.EMAIL;PREF=1:a@example.com\r\nITEM1.X-PM-SIGN:true\r\n\
             ITEM2.EMAIL;PREF=2:b@example.com\r\nITEM2.CATEGORIES:Friends\r\nBDAY:19151210\r\nEND:VCARD",
        );
        let fields = ContactFields {
            birthday: Some(Birthday::Date { year: Some(1915), month: 12, day: 10 }),
            ..fields(&["b@example.com", "c@example.com"])
        };
        let lines = lines(&written(kept, &fields));
        assert_eq!(
            lines,
            [
                "FN:Ada",
                "UID:u",
                "ITEM2.CATEGORIES:Friends",
                "ITEM2.EMAIL;PREF=1:b@example.com",
                "ITEM3.EMAIL;PREF=2:c@example.com",
                "BDAY:19151210"
            ]
        );
    }

    fn lines(properties: &[Property]) -> Vec<String> {
        let line = |property: &Property| vcard::write(std::slice::from_ref(property)).lines().nth(2).unwrap_or_default().to_owned();
        properties.iter().map(line).collect()
    }

    #[test]
    fn an_address_left_as_it_was_keeps_its_type_and_post_box() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada\r\nADR;TYPE=home:Box 7;;Main St 1;Odense;;5000;Denmark\r\n\
             ADR;TYPE=work:;;Old Road 2;Vejle;;7100;Denmark\r\nBDAY:--1210\r\nEND:VCARD",
        );
        let home = PostalAddress {
            street: "Main St 1".to_owned(),
            postal_code: "5000".to_owned(),
            city: "Odense".to_owned(),
            country: "Denmark".to_owned(),
            ..PostalAddress::default()
        };
        let new = PostalAddress { street: " New Road 3, back ".to_owned(), city: "Aarhus".to_owned(), ..PostalAddress::default() };
        let with = ContactFields { addresses: vec![home, new, PostalAddress::default()], ..fields(&[]) };
        assert_eq!(
            lines(&written(kept.clone(), &with)),
            ["FN:Ada", "ADR;TYPE=home:Box 7;;Main St 1;Odense;;5000;Denmark", "ADR:;;New Road 3\\, back;Aarhus;;;"]
        );
        let birthday = |birthday| lines(&written(kept.clone(), &ContactFields { birthday, ..fields(&[]) }));
        assert_eq!(birthday(Some(Birthday::Date { year: None, month: 12, day: 10 })), ["FN:Ada", "BDAY:--1210"]);
        assert_eq!(birthday(Some(Birthday::Date { year: Some(815), month: 2, day: 3 })), ["FN:Ada", "BDAY:08150203"]);
        assert_eq!(birthday(Some(Birthday::Text("circa 1900, spring".to_owned()))), ["FN:Ada", "BDAY;VALUE=text:circa 1900\\, spring"]);
        assert_eq!(birthday(Some(Birthday::Text(" ".to_owned()))), ["FN:Ada"]);
        assert_eq!(birthday(None), ["FN:Ada"]);
    }

    #[test]
    fn a_picture_is_written_as_a_uri_and_kept_while_it_stays() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada\r\nPHOTO;PREF=1;MEDIATYPE=image/png:data:image/png;base64,iVBO\r\n\
             PHOTO;PREF=2:https://example.com/ada.jpg\r\nEND:VCARD",
        );
        let with = |picture| ContactFields { picture, ..fields(&[]) };
        let same = ContactPicture::Data { mime: "image/png".to_owned(), data: vec![0x89, 0x50, 0x4E] };
        assert_eq!(
            lines(&written(kept.clone(), &with(Some(same)))),
            ["FN:Ada", "PHOTO;PREF=1;MEDIATYPE=image/png:data:image/png;base64,iVBO", "PHOTO;PREF=2:https://example.com/ada.jpg"]
        );
        let new = ContactPicture::Data { mime: "image/jpeg".to_owned(), data: vec![0xFF, 0xD8, 0xFF] };
        assert_eq!(lines(&written(kept.clone(), &with(Some(new)))), ["FN:Ada", "PHOTO;PREF=1:data:image/jpeg;base64,/9j/"]);
        assert_eq!(lines(&written(kept, &with(None))), ["FN:Ada"]);
    }

    /// A vCard 3 picture (another client's) left as it was stays as written; the one shown is the preferred one.
    #[test]
    fn a_vcard_3_picture_left_alone_stays_as_written() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada\r\nPHOTO;PREF=2:https://example.com/ada.jpg\r\n\
             PHOTO;ENCODING=b;TYPE=JPEG;PREF=1:/9j/4AEA\r\nEND:VCARD",
        );
        let shown = ContactPicture::Data { mime: "image/jpeg".to_owned(), data: vec![0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00] };
        assert_eq!(ContactPicture::shown_of(&kept), Some(shown.clone()), "the preferred picture");
        assert_eq!(
            lines(&written(kept, &ContactFields { picture: Some(shown), ..fields(&[]) })),
            ["FN:Ada", "PHOTO;PREF=2:https://example.com/ada.jpg", "PHOTO;ENCODING=b;TYPE=JPEG;PREF=1:/9j/4AEA"]
        );
    }

    #[test]
    fn a_name_is_needed() {
        assert!(check(&ContactFields::default()).is_err());
        assert!(check(&fields(&["not an address"])).is_err());
        assert!(check(&fields(&["ada@example.com"])).is_ok());
        assert_eq!(fields(&["", "ada@example.com"]).problem(), None, "an empty row of a form is dropped, not refused");
        assert_eq!(fields(&["not an address"]).problem().as_deref(), Some("not an address is not an email address"));
        let born = |year, month, day| check(&ContactFields { birthday: Some(Birthday::Date { year, month, day }), ..fields(&[]) });
        assert!(born(None, 2, 29).is_ok());
        assert!(born(Some(2023), 2, 29).is_err());
        assert!(born(Some(2024), 13, 1).is_err());
        assert!(born(Some(1915), 12, 10).is_ok());
    }

    #[test]
    fn a_change_is_held_while_the_fields_it_set_are_as_it_set_them() {
        let before = ContactFields { name: "Ada".to_owned(), emails: vec!["a@example.com".to_owned()], ..ContactFields::default() };
        let after = ContactFields { name: "Ada Lovelace".to_owned(), phones: vec!["1".to_owned()], ..before.clone() };
        assert!(held_as(&after, &after, &before), "as it was left");
        // A field the change did not set is another device's to change.
        let elsewhere = ContactFields { emails: vec!["a@example.com".to_owned(), "b@example.com".to_owned()], notes: vec!["x".to_owned()], ..after.clone() };
        assert!(held_as(&elsewhere, &after, &before), "other fields changed elsewhere");
        // A field it set, changed since.
        let renamed = ContactFields { name: "Countess".to_owned(), ..after.clone() };
        assert!(!held_as(&renamed, &after, &before), "the name changed since");
        let emptied = ContactFields { phones: Vec::new(), ..after.clone() };
        assert!(!held_as(&emptied, &after, &before), "the number removed since");
        // A contact made: every field it was made with.
        let made = ContactFields::default();
        assert!(held_as(&before, &before, &made));
        assert!(!held_as(&ContactFields { emails: Vec::new(), ..before.clone() }, &before, &made), "an address removed since");
    }

    #[test]
    fn merged_fields_keep_protons_changes_and_the_persons_wins() {
        let shown = fields(&["a@example.com"]);
        let mine = shown.clone();
        let theirs = ContactFields { name: "Proton Ada".to_owned(), ..fields(&["a@example.com"]) };
        assert_eq!(merged(&shown, &mine, theirs).name, "Proton Ada");

        let mine = ContactFields { name: "My Ada".to_owned(), ..shown.clone() };
        let theirs = ContactFields { name: "Proton Ada".to_owned(), ..fields(&["a@example.com"]) };
        assert_eq!(merged(&shown, &mine, theirs).name, "My Ada");

        let mine = ContactFields { name: String::new(), ..shown.clone() };
        let theirs = ContactFields { name: "Proton Ada".to_owned(), ..fields(&["a@example.com"]) };
        let result = merged(&shown, &mine, theirs);
        assert_eq!(result.name, "");
        assert!(check(&result).is_err());

        let mine = ContactFields { emails: Vec::new(), ..shown.clone() };
        let theirs = fields(&["a@example.com", "b@example.com"]);
        let result = merged(&shown, &mine, theirs);
        assert!(result.emails.is_empty());
        assert!(check(&result).is_ok());
    }

    #[test]
    fn merged_lists_follow_the_changed_field() {
        let merge = |shown: &[&str], mine: &[&str], theirs: &[&str]| {
            merged(&fields(shown), &fields(mine), fields(theirs)).emails
        };
        assert_eq!(merge(&["a", "b"], &["a", "b", "c"], &["a", "b", "d"]), ["a", "b", "c"]);
        assert_eq!(merge(&["a", "b"], &["a"], &["a", "b", "c"]), ["a"]);
        assert_eq!(merge(&["a", "b"], &["b", "a"], &["a", "b", "c"]), ["b", "a"]);
        assert_eq!(merge(&["a", "b"], &["a", "b"], &["a", "c"]), ["a", "c"]);

        let shown = ContactFields { phones: vec!["1".to_owned(), "2".to_owned()], ..fields(&[]) };
        let theirs = ContactFields { phones: vec!["1".to_owned(), "3".to_owned()], ..fields(&[]) };
        assert_eq!(merged(&shown, &shown, theirs).phones, ["1", "3"]);
    }

    #[test]
    fn written_keeps_unshown_properties_and_type_parameters() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Old\r\nUID:u\r\n\
             ITEM1.EMAIL;TYPE=\"home\":a@example.com\r\nITEM1.KEY:key-a\r\n\
             ITEM2.EMAIL;TYPE=\"work\":b@example.com\r\nITEM2.KEY:key-b\r\n\
             ITEM2.X-CUSTOM:keep\r\nTEL;TYPE=work:123\r\nX-UNGROUPED:keep\r\nEND:VCARD",
        );
        let with = ContactFields {
            emails: vec!["a@example.com".to_owned(), "b@example.com".to_owned()],
            phones: vec!["123".to_owned()],
            ..fields(&[])
        };
        let properties = written(kept.clone(), &with);
        for (name, value) in [("KEY", "key-a"), ("KEY", "key-b"), ("X-CUSTOM", "keep"), ("X-UNGROUPED", "keep")] {
            assert!(
                properties.iter().any(|property| property.name == name && property.value == value),
                "{name}: {value}"
            );
        }
        let email = properties.iter().find(|property| property.value == "a@example.com").expect("email");
        assert_eq!(email.params, ["TYPE=\"home\"", "PREF=1"]);
        let phone = properties.iter().find(|property| property.name == "TEL").expect("phone");
        assert_eq!(phone.params, ["TYPE=work", "PREF=1"]);

        let with = ContactFields { emails: vec!["b@example.com".to_owned()], ..fields(&[]) };
        let properties = written(kept, &with);
        assert!(!properties.iter().any(|property| property.group.as_deref() == Some("ITEM1")));
        assert!(properties.iter().any(|property| property.name == "KEY" && property.value == "key-b"));
        assert!(properties.iter().any(|property| property.name == "X-UNGROUPED"));
    }

    #[test]
    fn empty_fields_write_no_shown_properties() {
        let kept = vcard::parse(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Old\r\nUID:u\r\nEMAIL:a@example.com\r\nTEL:123\r\n\
             ADR:;;Main St;Odense;;5000;Denmark\r\nBDAY:19151210\r\nORG:Example\r\nNOTE:Note\r\nKEY:key\r\nEND:VCARD",
        );
        let properties = written(kept, &fields(&[]));
        assert!(properties.iter().any(|property| property.name == "FN"));
        assert!(properties.iter().all(|property| {
            !["EMAIL", "TEL", "ADR", "BDAY", "ORG", "NOTE"].contains(&property.name.as_str())
        }));
        assert!(properties.iter().any(|property| property.name == "KEY"));
    }

    #[test]
    fn postal_and_birthday_properties_have_their_vcard_forms() {
        let property = Property::parts(
            None,
            "ADR",
            &["Box 7", "Extended", "Main St", "Odense", "Region", "5000", "Denmark"],
        );
        assert_eq!(
            postal(&property),
            PostalAddress {
                street: "Main St".to_owned(),
                postal_code: "5000".to_owned(),
                city: "Odense".to_owned(),
                region: "Region".to_owned(),
                country: "Denmark".to_owned(),
            }
        );
        assert_eq!(birthday_property(&Birthday::Date { year: Some(1915), month: 12, day: 10 }).value, "19151210");
        assert_eq!(birthday_property(&Birthday::Date { year: None, month: 12, day: 10 }).value, "--1210");
        let text = birthday_property(&Birthday::Text("circa 1900, spring".to_owned()));
        assert_eq!(text.params, ["VALUE=text"]);
        assert_eq!(text.value, "circa 1900\\, spring");
    }

    #[test]
    fn name_length_and_address_whitespace_are_checked() {
        let max = ContactFields { name: "a".repeat(MAX_NAME), ..fields(&[]) };
        assert!(check(&max).is_ok());
        let too_long = ContactFields { name: "a".repeat(MAX_NAME + 1), ..fields(&[]) };
        assert!(check(&too_long).is_err());
        assert_eq!(too_long.problem().as_deref(), Some("a contact needs a name of 1 to 190 characters"));

        let spaces = ContactFields { name: "   ".to_owned(), ..fields(&[]) };
        assert!(check(&spaces).is_err());
        let spaced = fields(&["  ada@example.com  "]);
        assert!(check(&spaced).is_ok());
        assert_eq!(lines(&written(Vec::new(), &spaced)), ["FN:Ada", "ITEM1.EMAIL;PREF=1:ada@example.com"]);
    }
}
