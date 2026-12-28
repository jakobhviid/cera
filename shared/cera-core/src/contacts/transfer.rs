//! Contacts in and out as `.vcf` files (DESIGN.md, "The Contacts window", vCard import and export).
//!
//! **Out:** each contact's cards are read from the store (fetched first only for a contact whose cards it lacks, paced),
//! decrypted and joined into one vCard 4.0, as the web app's export joins them (`helpers/export.ts`); Proton's own
//! `X-PM-*` settings and its `PRODID` stay behind, the rest (a picture, a pinned key, groups) goes.
//!
//! **In:** a file of vCards 3.0 or 4.0 read card by card; a card that cannot be made a contact is named and skipped, the
//! rest are made ten to a request, as the web app imports them (`ADD_CONTACTS_MAX_SIZE`), with a pause between two
//! requests; each contact made is kept in the store from Proton's own answer, so a file of many contacts asks Proton for
//! the creating and nothing more (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use mail_contacts_api::ContactFull;
use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_crypto_inbox::proton_crypto_account::contacts::DecryptableVerifiableCard as _;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use serde::Deserialize;
use serde_json::{Value, json};

use super::fill::{CARDS_PAGE, FILL_GAP};
use super::vcard::{self, Property, Raw};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The largest file Proton's web app imports (`MAX_IMPORT_FILE_SIZE`, 10 MB).
pub const MAX_IMPORT_FILE: usize = 10_000_000;

/// Contacts to a request when importing (the web app's `ADD_CONTACTS_MAX_SIZE`).
pub const IMPORT_BATCH: usize = 10;

/// The time between two requests of an import: five contacts a second at most, where the web app waits 300 ms between
/// its batches. A person's own import is one request an interval, never a burst (PRINCIPLES.md, 13).
pub const IMPORT_GAP: Duration = Duration::from_secs(2);

/// The longest name Proton takes (the web app's `CONTACT_NAME_MAX_LENGTH`).
const MAX_NAME: usize = 190;

/// A card of a file, ready to be made a contact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportCard {
    /// The name the contact will have.
    pub name: String,
    /// Its addresses, for the line that says what is about to be added.
    pub emails: Vec<String>,
    pub(super) properties: Vec<Property>,
}

/// A card that cannot be made a contact, and why, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// Which card of the file, counting from 1.
    pub position: usize,
    /// Its name, as far as it has one.
    pub name: String,
    pub why: String,
}

/// A `.vcf` file read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VcardFile {
    pub cards: Vec<ImportCard>,
    pub skipped: Vec<Skipped>,
}

impl VcardFile {
    /// The count the import dialog says before anything is added: "12 contacts", "1 contact".
    pub fn how_many(&self) -> String {
        match self.cards.len() {
            1 => "1 contact".to_owned(),
            count => format!("{count} contacts"),
        }
    }
}

/// What an import did.
#[derive(Debug, Default)]
pub struct Imported {
    /// The local IDs of the contacts made, in the store.
    pub made: Vec<u64>,
    /// The cards Proton refused, and why.
    pub failed: Vec<Skipped>,
    /// Requests made of Proton.
    pub asked: usize,
    /// Why it stopped before the end (offline, Proton busy, the request guard), if it did: the cards from `next` on were
    /// not tried, and an import of those goes on from there.
    pub stopped: Option<MailError>,
    /// The first card not tried (the count of cards when all were).
    pub next: usize,
}

/// A file's cards, or why it cannot be read at all.
pub fn read_vcards(bytes: &[u8]) -> Result<VcardFile, String> {
    if bytes.len() > MAX_IMPORT_FILE {
        return Err("the file is larger than 10 MB: split it into smaller files".to_owned());
    }
    let text = String::from_utf8_lossy(bytes);
    let raw = vcard::cards(&text);
    if raw.is_empty() {
        return Err("there are no contacts in this file".to_owned());
    }
    let mut file = VcardFile::default();
    for (at, card) in raw.into_iter().enumerate() {
        let position = at + 1;
        let name = card.properties.iter().find(|property| property.name == "FN").map(Property::unescaped).unwrap_or_default();
        match prepared(card) {
            Ok(card) => file.cards.push(card),
            Err(why) => file.skipped.push(Skipped { position, name, why }),
        }
    }
    Ok(file)
}

/// The properties 3.0 had and 4.0 dropped, which Proton's reader would refuse.
const DROPPED: [&str; 8] = ["LABEL", "AGENT", "MAILER", "NAME", "SORT-STRING", "CLASS", "PROFILE", "PRODID"];

/// `card` as a contact Proton takes: upgraded from 3.0, named, its addresses grouped, with a UID of its own.
pub(super) fn prepared(card: Raw) -> Result<ImportCard, String> {
    if !matches!(card.version.as_str(), "3.0" | "4.0") {
        return Err(if card.version.is_empty() {
            "it has no vCard version".to_owned()
        } else {
            format!("vCard {} is not supported: only 3.0 and 4.0 are", card.version)
        });
    }
    let mut properties: Vec<Property> = card
        .properties
        .into_iter()
        .filter(|property| !DROPPED.contains(&property.name.as_str()) && property.name != "UID")
        .map(|property| upgraded(property, &card.version))
        .collect();
    let text = |name: &str| properties.iter().find(|property| property.name == name).map(Property::unescaped).filter(|text| !text.trim().is_empty());
    let from_parts = || {
        let parts = properties.iter().find(|property| property.name == "N")?.components();
        // N is family; given; additional; prefix; suffix.
        let part = |at: usize| parts.get(at).map(|part| part.trim().to_owned()).filter(|part| !part.is_empty());
        let name = [part(3), part(1), part(2), part(0), part(4)].into_iter().flatten().collect::<Vec<_>>().join(" ");
        (!name.is_empty()).then_some(name)
    };
    let name = text("FN")
        .or_else(from_parts)
        .or_else(|| text("EMAIL"))
        .or_else(|| properties.iter().find(|property| property.name == "ORG").and_then(|property| property.components().into_iter().next()))
        .map(|name| name.trim().chars().take(MAX_NAME).collect::<String>())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "it has no name, no address and no organisation".to_owned())?;
    properties.retain(|property| property.name != "FN");
    properties.insert(0, Property::text(None, "FN", &name));

    // Every address in a group of its own with a preference, as Proton's web app saves one.
    let mut used: Vec<String> = properties.iter().filter_map(|property| property.group.clone()).collect();
    let mut emails = Vec::new();
    let mut order = 0;
    for property in properties.iter_mut().filter(|property| property.name == "EMAIL") {
        order += 1;
        emails.push(property.unescaped().trim().to_owned());
        if property.group.is_none() {
            let group = (1..).map(|n| format!("ITEM{n}")).find(|group| !used.iter().any(|used| used.eq_ignore_ascii_case(group)));
            let group = group.unwrap_or_default();
            used.push(group.clone());
            property.group = Some(group);
        }
        if !property.params.iter().any(|param| param.to_ascii_uppercase().starts_with("PREF=")) {
            *property = property.clone().with_pref(order);
        }
    }
    Ok(ImportCard { name, emails, properties })
}

/// `property` of a card of `version` as 4.0 writes it.
fn upgraded(mut property: Property, version: &str) -> Property {
    if version != "3.0" {
        return property;
    }
    let is = |param: &str, name: &str| param.to_ascii_uppercase().starts_with(name);
    match property.name.as_str() {
        // PHOTO;ENCODING=b;TYPE=JPEG:<base64> is 4.0's data: URI.
        "PHOTO" | "LOGO" if property.params.iter().any(|param| is(param, "ENCODING=")) => {
            let kind = property
                .params
                .iter()
                .find(|param| is(param, "TYPE=") || is(param, "MEDIATYPE="))
                .and_then(|param| param.split_once('=').map(|(_, kind)| kind.trim_matches('"').to_ascii_lowercase()))
                .unwrap_or_else(|| "jpeg".to_owned());
            let kind = if kind.contains('/') { kind } else { format!("image/{kind}") };
            property.value = format!("data:{kind};base64,{}", property.value.trim());
            property.params.retain(|param| !is(param, "ENCODING=") && !is(param, "TYPE=") && !is(param, "MEDIATYPE="));
        }
        // TYPE=INTERNET says nothing in 4.0.
        "EMAIL" => {
            let kinds = |param: &str| {
                let (_, list) = param.split_once('=')?;
                let kept: Vec<&str> = list.split(',').filter(|kind| !kind.eq_ignore_ascii_case("internet") && !kind.eq_ignore_ascii_case("pref")).collect();
                Some(kept.join(","))
            };
            property.params = property
                .params
                .iter()
                .filter_map(|param| match is(param, "TYPE=") {
                    true => kinds(param).filter(|kept| !kept.is_empty()).map(|kept| format!("TYPE={kept}")),
                    false => Some(param.clone()),
                })
                .collect();
        }
        _ => {}
    }
    property
}

/// What a contact's cards give, joined: the properties of each card, less Proton's own settings.
#[cfg(test)]
fn joined(blobs: &[Vec<u8>]) -> Vec<Property> {
    let mut properties = Vec::new();
    for blob in blobs {
        properties.extend(vcard::parse(&String::from_utf8_lossy(blob)));
    }
    properties.retain(|property| !property.name.starts_with("X-PM-") && property.name != "PRODID");
    properties
}

/// The vCards `contacts` as a file: each its properties after `VERSION:4.0`, each card ending its line.
fn file_of(contacts: &[Vec<Property>]) -> String {
    contacts.iter().map(|properties| format!("{}\r\n", vcard::write(properties))).collect()
}

/// A file name for an export, as the web app names one: "Anna Berg-2026-12-28.vcf" for one contact, "Contacts-…" for
/// several. What a file name cannot hold is taken out.
pub fn export_file_name(names: &[&str], on: jiff::civil::Date) -> String {
    let one = match names {
        [name] => {
            let clean: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { ' ' } else { c }).collect();
            let clean: String = clean.trim().trim_start_matches('.').chars().take(100).collect();
            (!clean.is_empty()).then_some(clean)
        }
        _ => None,
    };
    format!("{}-{on}.vcf", one.as_deref().unwrap_or("Contacts"))
}

/// What copying contacts into another account did.
#[derive(Debug, Default)]
pub struct Copied {
    /// The local IDs of the contacts made there.
    pub made: Vec<u64>,
    /// The contacts that could not be read here, named, with why.
    pub left_out: Vec<(String, String)>,
    /// The cards Proton refused, or that could not be made a contact, and why.
    pub failed: Vec<Skipped>,
    /// Requests made of this account's Proton, for cards the store lacked.
    pub asked_here: usize,
    /// Requests made of the other account's Proton.
    pub asked_there: usize,
    /// Why it stopped before the end (offline, Proton busy, the request guard), if it did.
    pub stopped: Option<MailError>,
}

/// A set of contacts as a `.vcf` file's text.
#[derive(Debug, Default)]
pub struct Exported {
    pub text: String,
    /// How many contacts the text holds.
    pub count: usize,
    /// The contacts left out (a card that could not be fetched or read whole), named, with why.
    pub left_out: Vec<(String, String)>,
    /// Requests made of Proton, for cards the store lacked.
    pub asked: usize,
}

impl OpenAccount {
    /// The contacts `ids` as one `.vcf` text. Cards are read from the store; a contact whose cards the store lacks
    /// (the background fill has not reached it, or a refresh emptied it) is fetched first, `FILL_GAP` between two
    /// requests, or by Proton's pages of fifty when many are missing: the person asked for these cards, and nothing
    /// else is fetched. A contact whose card does not decrypt or verify is left out and named.
    pub async fn export_contacts(&self, ids: &[u64]) -> Result<Exported, MailError> {
        self.export(ids, true).await
    }

    /// The contacts `ids` as one `.vcf` text from what the store holds, asking Proton nothing: a contact whose cards the
    /// store lacks is left out and named. For a drag out, which must never cause a request.
    pub async fn export_stored_contacts(&self, ids: &[u64]) -> Result<Exported, MailError> {
        self.export(ids, false).await
    }

    async fn export(&self, ids: &[u64], fetch: bool) -> Result<Exported, MailError> {
        let mut exported = Exported::default();
        let mut missing = Vec::new();
        for &id in ids {
            if !self.has_cards(id).await {
                missing.push(id);
            }
        }
        if fetch && !missing.is_empty() && !self.known_offline() {
            if missing.len() > CARDS_PAGE / 5 {
                exported.asked += self.fill_contact_cards(FILL_GAP).await?.asked;
            } else {
                let mut tether = self.context().user_stash().connection();
                for (n, &id) in missing.iter().enumerate() {
                    if n > 0 {
                        tokio::time::sleep(FILL_GAP).await;
                    }
                    exported.asked += 1;
                    Contact::sync_with_card(LocalContactId::from(id), self.context().session(), &mut tether).await.map_err(sdk)?;
                }
            }
        }
        let mut contacts = Vec::new();
        for &id in ids {
            let name = self.stored_name(id).await;
            match self.whole_properties(id).await {
                Ok(properties) => contacts.push(properties),
                Err(why) => exported.left_out.push((name, why)),
            }
        }
        exported.count = contacts.len();
        exported.text = file_of(&contacts);
        Ok(exported)
    }

    /// Copies the contacts `ids` of this account into `into` as new contacts (dropped on another account in Contacts:
    /// a copy, never a move, the originals untouched, `docs/design/drag-and-drop.md`, 6). Their cards are read from the
    /// store, fetched first only where it lacks them, as an export reads them; they are made in `into` as an import
    /// makes them, ten to a request, as the web app's own import does. A card that cannot be read or that Proton refuses
    /// is named and the rest go on.
    pub async fn copy_contacts_to(&self, ids: &[u64], into: &OpenAccount) -> Result<Copied, MailError> {
        let exported = self.export_contacts(ids).await?;
        let mut copied = Copied { left_out: exported.left_out, asked_here: exported.asked, ..Copied::default() };
        if exported.count == 0 {
            return Ok(copied);
        }
        let file = read_vcards(exported.text.as_bytes()).map_err(MailError::Sdk)?;
        copied.failed = file.skipped;
        let imported = into.import_contacts(&file.cards, IMPORT_GAP, |_, _| true).await;
        copied.made = imported.made;
        copied.failed.extend(imported.failed);
        copied.asked_there = imported.asked;
        copied.stopped = imported.stopped;
        Ok(copied)
    }

    /// A contact's name as the store has it, for a line that names it.
    pub(super) async fn stored_name(&self, id: u64) -> String {
        let tether = self.context().user_stash().connection();
        let contact = Contact::load(LocalContactId::from(id), &tether).await.ok().flatten();
        contact.map(|contact| contact.name).unwrap_or_default()
    }

    /// The properties of the contact `id`'s cards in the store, all of them read and verified, else why not; Proton's
    /// own settings and `PRODID` left out, as an export leaves them.
    async fn whole_properties(&self, id: u64) -> Result<Vec<Property>, String> {
        let mut properties = self.card_properties(id).await?;
        properties.retain(|property| !property.name.starts_with("X-PM-") && property.name != "PRODID");
        Ok(properties)
    }

    /// Every property of the contact `id`'s cards in the store, Proton's own settings with them, all of them read and
    /// verified, else why not.
    pub(super) async fn card_properties(&self, id: u64) -> Result<Vec<Property>, String> {
        let tether = self.context().user_stash().connection();
        let mut contact = Contact::load(LocalContactId::from(id), &tether)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "it is no longer there".to_owned())?;
        let stored = contact.cards(&tether).await.map_err(|error| error.to_string())?;
        if stored.is_empty() {
            return Err("its details are not on this computer and could not be fetched".to_owned());
        }
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await.map_err(|error| error.to_string())?;
        let mut blobs = Vec::new();
        for card in stored {
            match card.decrypt_and_verify_sync(&pgp, &keys, &keys) {
                Ok(bytes) => blobs.push(bytes),
                Err(error) => return Err(format!("a card did not decrypt or verify: {error}")),
            }
        }
        let mut properties = Vec::new();
        for blob in &blobs {
            properties.extend(vcard::parse(&String::from_utf8_lossy(blob)));
        }
        Ok(properties)
    }

    /// Makes the contacts of `cards` in Proton, `IMPORT_BATCH` to a request and `gap` between two requests, keeping each
    /// in the store from Proton's own answer. `progress(done, total)` is called after each request and says whether to go
    /// on (false: stop, as a person cancelling does). A card Proton refuses is named in [`Imported::failed`] and the rest
    /// go on; a request that cannot be made (offline, Proton busy, the request guard) stops it, with what was made kept
    /// and [`Imported::next`] where to go on from.
    pub async fn import_contacts(&self, cards: &[ImportCard], gap: Duration, mut progress: impl FnMut(usize, usize) -> bool) -> Imported {
        let mut imported = Imported::default();
        for (batch, chunk) in cards.chunks(IMPORT_BATCH).enumerate() {
            if batch > 0 {
                tokio::time::sleep(gap).await;
            }
            let first = batch * IMPORT_BATCH;
            match self.import_batch(chunk, first, &mut imported).await {
                Ok(()) => imported.next = first + chunk.len(),
                Err(error) => {
                    imported.stopped = Some(error);
                    imported.next = first;
                    return imported;
                }
            }
            if !progress(imported.next, cards.len()) {
                break;
            }
        }
        imported
    }

    /// One request of an import: `chunk` made, its answer kept. `first` is the position of its first card in the whole.
    async fn import_batch(&self, chunk: &[ImportCard], first: usize, imported: &mut Imported) -> Result<(), MailError> {
        self.needs_the_line()?;
        let mut contacts = Vec::new();
        let mut sent = Vec::new();
        for card in chunk {
            let mut properties = vec![Property::text(None, "UID", &format!("cera-{}", super::edit::uuid()))];
            properties.extend(card.properties.iter().cloned());
            let cards = Value::Array(self.sealed(&properties).await?);
            contacts.push(json!({ "Cards": cards }));
            sent.push(cards);
        }
        let request = HttpReq::new(Method::POST, "/contacts/v4/contacts")
            .body_json(json!({ "Contacts": contacts, "Overwrite": 0, "Labels": 0 }))
            .map_err(sdk)?;
        imported.asked += 1;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Created = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let mut kept = Vec::new();
        for item in answer.responses {
            let Some(card) = chunk.get(item.index) else { continue };
            let skipped = |why: String| Skipped { position: first + item.index + 1, name: card.name.clone(), why };
            let answer = item.response;
            match (answer.code, answer.contact) {
                (1000, Some(contact)) => kept.push((contact, sent[item.index].clone())),
                (1000, None) => imported.failed.push(skipped("Proton made it but did not say so".to_owned())),
                (code, _) => imported.failed.push(skipped(match answer.error {
                    Some(error) if !error.is_empty() => error,
                    _ => format!("Proton refused it (code {code})"),
                })),
            }
        }
        let ids = self.keep_made(kept, imported).await?;
        imported.made.extend(ids);
        Ok(())
    }

    /// Keeps contacts Proton has just made in the store, from its answer and the cards sent: no request. An answer that
    /// cannot be made a whole contact is fetched instead, one request each (the way a single contact made is kept).
    pub(super) async fn keep_made(&self, made: Vec<(Value, Value)>, imported: &mut Imported) -> Result<Vec<u64>, MailError> {
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        let mut whole: Vec<Contact> = Vec::new();
        let mut odd: Vec<String> = Vec::new();
        for (contact, cards) in made {
            let contact = with_cards_sent(contact, cards);
            match serde_json::from_value::<ContactFull>(contact.clone()) {
                Ok(full) => whole.push(full.into()),
                Err(_) => match contact["ID"].as_str() {
                    Some(remote) => odd.push(remote.to_owned()),
                    None => imported.failed.push(Skipped { position: 0, name: String::new(), why: "Proton did not say which contact it made".to_owned() }),
                },
            }
        }
        let mut ids = Vec::new();
        if !whole.is_empty() {
            let saved = tether
                .write_tx(async |tx| {
                    for contact in &mut whole {
                        contact.save(tx).await?;
                    }
                    Ok::<_, mail_stash::stash::StashError>(())
                })
                .await;
            saved.map_err(sdk)?;
            ids.extend(whole.iter().filter_map(|contact| contact.local_id).map(|id| id.as_u64()));
        }
        for remote in odd {
            imported.asked += 1;
            ids.push(self.kept(remote).await?);
        }
        Ok(ids)
    }
}

/// Proton's answer to `POST contacts/v4/contacts` made a whole contact as the SDK keeps one: the answer is the contact's
/// metadata (the web app's `ContactMetadata`), without its cards, so the cards are those sent, which Proton keeps as they
/// were sent; an address the answer lists without what the SDK reads of it (its canonical form, whether it is Proton's)
/// takes what the SDK would until the contact's event brings Proton's own (ARCHITECTURE.md, "Using the SDK").
fn with_cards_sent(mut contact: Value, cards: Value) -> Value {
    let Some(fields) = contact.as_object_mut() else { return contact };
    if fields.get("Cards").is_none_or(Value::is_null) {
        fields.insert("Cards".to_owned(), cards);
    }
    for key in ["LabelIDs", "ContactEmails"] {
        if fields.get(key).is_none_or(Value::is_null) {
            fields.insert(key.to_owned(), json!([]));
        }
    }
    let id = fields.get("ID").cloned().unwrap_or(Value::Null);
    if let Some(Value::Array(emails)) = fields.get_mut("ContactEmails") {
        for (at, email) in emails.iter_mut().enumerate() {
            let Some(email) = email.as_object_mut() else { continue };
            let address = email.get("Email").and_then(Value::as_str).unwrap_or_default().to_owned();
            let defaults = [
                ("CanonicalEmail", json!(address.to_lowercase())),
                ("ContactID", id.clone()),
                ("Type", json!([])),
                ("Defaults", json!(1)),
                ("IsProton", json!(0)),
                ("LabelIDs", json!([])),
                ("LastUsedTime", json!(0)),
                ("Name", json!("")),
                ("Order", json!(at + 1)),
            ];
            for (key, value) in defaults {
                if email.get(key).is_none_or(Value::is_null) {
                    email.insert(key.to_owned(), value);
                }
            }
        }
    }
    contact
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Created {
    responses: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    #[serde(default)]
    index: usize,
    response: Answer,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer {
    code: u32,
    error: Option<String>,
    contact: Option<Value>,
}

/// Why an import stopped, in words a window says.
pub fn why_stopped(error: &MailError) -> String {
    match error {
        MailError::Proton(Problem::Offline) => "Cera is offline".to_owned(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> VcardFile {
        read_vcards(text.as_bytes()).expect("a file")
    }

    #[test]
    fn a_vcard_3_is_upgraded_named_and_its_addresses_grouped() {
        let file = read(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Lovelace;Ada;Augusta;Countess of;\r\nEMAIL;TYPE=INTERNET,HOME:ada@example.com\r\n\
             EMAIL:countess@example.com\r\nitem1.TEL:+44 1\r\nPHOTO;ENCODING=b;TYPE=JPEG:QUJD\r\nLABEL:old\r\nUID:theirs\r\nEND:VCARD\r\n",
        );
        assert!(file.skipped.is_empty(), "{:?}", file.skipped);
        let card = &file.cards[0];
        assert_eq!(card.name, "Countess of Ada Augusta Lovelace");
        assert_eq!(card.emails, ["ada@example.com", "countess@example.com"]);
        let written = vcard::write(&card.properties);
        assert!(written.contains(".EMAIL;TYPE=HOME;PREF=1:ada@example.com") && written.contains(".EMAIL;PREF=2:countess@example.com"), "{written}");
        assert!(written.contains("PHOTO:data:image/jpeg;base64,QUJD"), "{written}");
        assert!(!written.contains("LABEL") && !written.contains("UID"), "{written}");
        // The addresses are grouped apart from the one the phone already holds.
        let groups: Vec<_> = card.properties.iter().filter(|p| p.name == "EMAIL").map(|p| p.group.clone().unwrap_or_default()).collect();
        assert_eq!(groups.len(), 2);
        assert!(groups.iter().all(|group| !group.is_empty() && !group.eq_ignore_ascii_case("item1")), "{groups:?}");
        assert_ne!(groups[0], groups[1]);
    }

    #[test]
    fn a_card_with_no_name_takes_one_from_its_address_and_a_card_with_nothing_is_skipped() {
        let file = read(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nEMAIL:x@example.com\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:4.0\r\nNOTE:only a note\r\nEND:VCARD\r\n\
             BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Old\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:4.0\r\nFN:Bob\r\nEND:VCARD\r\n",
        );
        assert_eq!(file.cards.iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["x@example.com", "Bob"]);
        assert_eq!(file.skipped.len(), 2);
        assert_eq!((file.skipped[0].position, file.skipped[1].position), (2, 3));
        assert_eq!(file.skipped[1].name, "Old");
        assert!(file.skipped[1].why.contains("2.1"), "{}", file.skipped[1].why);
        assert_eq!(file.how_many(), "2 contacts");
    }

    #[test]
    fn a_file_with_no_cards_or_too_large_is_refused_in_words() {
        assert_eq!(read_vcards(b"hello"), Err("there are no contacts in this file".to_owned()));
        assert!(read_vcards(&vec![b' '; MAX_IMPORT_FILE + 1]).expect_err("too large").contains("10 MB"));
        assert_eq!(read("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Solo\r\nEND:VCARD").how_many(), "1 contact");
    }

    #[test]
    fn a_name_is_cut_at_what_proton_takes() {
        let long = "x".repeat(300);
        let file = read(&format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:{long}\r\nEND:VCARD"));
        assert_eq!(file.cards[0].name.chars().count(), MAX_NAME);
    }

    #[test]
    fn what_is_exported_leaves_protons_own_settings_behind_and_reads_back() {
        let blobs = [
            b"BEGIN:VCARD\r\nVERSION:4.0\r\nPRODID:-//Proton//\r\nFN:Ada\r\nUID:u\r\nITEM1.EMAIL;PREF=1:ada@example.com\r\nITEM1.X-PM-ENCRYPT:true\r\nEND:VCARD".to_vec(),
            b"BEGIN:VCARD\r\nVERSION:4.0\r\nTEL;PREF=1:+44 1\r\nPHOTO;PREF=1:data:image/jpeg;base64,QUJD\r\nEND:VCARD".to_vec(),
        ];
        let text = file_of(&[joined(&blobs)]);
        assert!(text.starts_with("BEGIN:VCARD\r\nVERSION:4.0\r\n") && text.ends_with("END:VCARD\r\n"), "{text}");
        assert!(!text.contains("X-PM") && !text.contains("PRODID"), "{text}");
        let read = read_vcards(text.as_bytes()).expect("a file");
        assert_eq!(read.cards[0].name, "Ada");
        assert!(text.contains("PHOTO;PREF=1:data:image/jpeg;base64,QUJD") && text.contains("TEL;PREF=1:+44 1"), "{text}");
    }

    #[test]
    fn an_export_is_named_as_the_web_app_names_one() {
        let day = jiff::civil::date(2026, 12, 28);
        assert_eq!(export_file_name(&["Anna Berg"], day), "Anna Berg-2026-12-28.vcf");
        assert_eq!(export_file_name(&["a/b"], day), "a b-2026-12-28.vcf");
        assert_eq!(export_file_name(&["A", "B"], day), "Contacts-2026-12-28.vcf");
        assert_eq!(export_file_name(&[], day), "Contacts-2026-12-28.vcf");
        assert_eq!(export_file_name(&[" .. "], day), "Contacts-2026-12-28.vcf");
    }

    #[test]
    fn lf_cards_and_folded_lines_are_read() {
        let file = read(
            "BEGIN:VCARD\nVERSION:4.0\nFN:Ada \n Lovelace\nEMAIL:ada@example.com\nEND:VCARD\n",
        );
        assert_eq!(file.cards.len(), 1);
        assert_eq!(file.cards[0].name, "Ada Lovelace");
        assert_eq!(file.cards[0].emails, ["ada@example.com"]);
        assert!(file.skipped.is_empty(), "{:?}", file.skipped);
    }

    #[test]
    fn a_bom_and_junk_between_cards_are_ignored() {
        let file = read(
            "\u{feff}junk\nBEGIN:VCARD\nVERSION:3.0\nFN:Ada\nEND:VCARD\njunk\nBEGIN:VCARD\nVERSION:4.0\nFN:Bob\nEND:VCARD\n",
        );
        assert_eq!(file.cards.iter().map(|card| card.name.as_str()).collect::<Vec<_>>(), ["Ada", "Bob"]);
        assert!(file.skipped.is_empty(), "{:?}", file.skipped);
    }

    #[test]
    fn an_empty_file_is_refused() {
        assert_eq!(read_vcards(b""), Err("there are no contacts in this file".to_owned()));
    }

    #[test]
    fn an_export_name_replaces_forbidden_characters_with_spaces() {
        let day = jiff::civil::date(2026, 12, 28);
        assert_eq!(export_file_name(&["a/b:c\\d\n"], day), "a b c d-2026-12-28.vcf");
    }
}
