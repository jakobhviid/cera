//! The address book of the local DAV server (`crate::dav`; ARCHITECTURE.md, "The local CalDAV and CardDAV server"):
//! the account's contacts as one address book, each card as Proton keeps it (vCard 4.0).
//!
//! **Reading asks Proton nothing**: the cards are the SDK's store's (every card kept, `contacts::fill`), decrypted
//! with the user's keys; a contact whose card has not come yet is listed once it has.
//!
//! **Writing is the window's own**: a card changed as Contacts' editor changes one (Proton's copy read fresh, the card
//! put in its place, then kept: three requests, `update_contact`'s), made as it makes one (two, `create_contact`'s),
//! deleted through the SDK's queue (one). What is Proton's own on a card stays as Proton has it: its groups
//! (`CATEGORIES`), an address's pinned key (`KEY`) and its sending preferences (`X-PM-*`), with the addresses the card
//! still has (5E's rules, `sync::to_write`). A client that changes a group or a key is refused: those are set in Cera.

use std::collections::{BTreeMap, BTreeSet};

use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde_json::{Value, json};

use super::sync::{protons_own, to_write};
use super::transfer::prepared;
use super::vcard::{self, Property};
use crate::core::OpenAccount;
use crate::dav::state::Current;
use crate::dav::xml::CARDDAV;
use crate::dav::{Body, Condition, DavError, Written};
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// How long a deletion is waited for before the answer: it stays in the SDK's queue after.
const DELETION_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// One contact of the store, for a listing.
pub(crate) struct Card {
    pub local_id: u64,
    pub current: Current,
}

fn refused(why: impl Into<String>) -> DavError {
    DavError::refused(CARDDAV, "valid-address-data", why)
}

/// A property's values, for comparing what a client sent of Proton's own with what Proton has.
fn values_of(properties: &[Property], name: &str) -> BTreeSet<String> {
    properties
        .iter()
        .filter(|property| property.name == name)
        .flat_map(|property| {
            if name == "CATEGORIES" {
                property.unescaped().split(',').map(|part| part.trim().to_lowercase()).filter(|part| !part.is_empty()).collect::<Vec<_>>()
            } else {
                vec![property.value.trim().to_owned()]
            }
        })
        .collect()
}

/// A client's card, read as an import reads one: its UID, and its properties less what is Proton's own.
pub(crate) struct IncomingCard {
    pub uid: Option<String>,
    properties: Vec<Property>,
    /// What it says of Proton's own (groups, keys), to compare with Proton's.
    groups: BTreeSet<String>,
    keys: BTreeSet<String>,
}

/// `text` read as a card Proton keeps, or refused with why.
pub(crate) fn incoming_card(text: &str) -> Result<IncomingCard, DavError> {
    let mut cards = vcard::cards(text);
    if cards.len() != 1 {
        return Err(refused("One address object holds one vCard"));
    }
    let raw = cards.remove(0);
    let uid = raw.properties.iter().find(|property| property.name == "UID").map(|property| property.unescaped().trim().to_owned()).filter(|uid| !uid.is_empty());
    if raw.properties.iter().any(|property| property.name == "KIND" && !property.unescaped().trim().eq_ignore_ascii_case("individual")) {
        return Err(refused("Groups and organisations are made in Cera; a card here is one person"));
    }
    if raw.properties.iter().any(|property| property.name == "PHOTO" && property.value.trim_start().to_ascii_lowercase().starts_with("file:")) {
        return Err(refused("A picture kept as a file on another computer cannot be kept"));
    }
    let groups = values_of(&raw.properties, "CATEGORIES");
    let keys = values_of(&raw.properties, "KEY");
    let card = prepared(raw).map_err(|why| refused(format!("Proton does not keep this card: {why}")))?;
    let properties = card.properties.into_iter().filter(|property| !protons_own(property) && property.name != "REV").collect();
    Ok(IncomingCard { uid, properties, groups, keys })
}

impl OpenAccount {
    /// The contacts the store keeps whole, by UID: their ETags, from Proton's time of each and its cards as kept. No
    /// request. Two contacts that share a UID are told apart by their local IDs.
    pub(crate) async fn dav_cards(&self) -> Result<BTreeMap<String, Card>, MailError> {
        let tether = self.context().user_stash().connection();
        let rows = tether
            .do_query(
                "SELECT c.local_id, c.uid, c.remote_id, c.modify_time, \
                 (SELECT COUNT(*) FROM contact_cards k WHERE k.local_contact_id = c.local_id), \
                 (SELECT COALESCE(SUM(length(k.data) + COALESCE(length(k.signature), 0)), 0) FROM contact_cards k WHERE k.local_contact_id = c.local_id) \
                 FROM contacts c WHERE c.deleted = 0 AND c.remote_id IS NOT NULL ORDER BY c.local_id",
                vec![],
                |mut rows| {
                    let mut found = Vec::new();
                    while let Ok(Some(row)) = rows.next() {
                        let (Ok(local), Ok(uid), Ok(remote), Ok(modified), Ok(count), Ok(size)) = (
                            row.get::<_, i64>(0),
                            row.get::<_, String>(1),
                            row.get::<_, String>(2),
                            row.get::<_, i64>(3),
                            row.get::<_, i64>(4),
                            row.get::<_, i64>(5),
                        ) else {
                            continue;
                        };
                        found.push((local.unsigned_abs(), uid, remote, modified, count, size));
                    }
                    found
                },
            )
            .await
            .map_err(sdk)?;
        let mut cards = BTreeMap::new();
        for (local_id, uid, remote, modified, count, size) in rows {
            let key = if uid.is_empty() || cards.contains_key(&uid) { format!("{uid}-{local_id}") } else { uid };
            let etag = (count > 0).then(|| format!("\"{}\"", crate::dav::tag("card", &format!("{remote}\n{modified}\n{count}\n{size}"))));
            cards.insert(key, Card { local_id, current: Current { etag, span: None, read_only: false } });
        }
        Ok(cards)
    }

    /// The contacts `keys` as vCards, each or why not. No request.
    pub(crate) async fn dav_read_cards(&self, keys: &[String]) -> Result<Vec<Result<Body, DavError>>, MailError> {
        let cards = self.dav_cards().await?;
        let mut out = Vec::new();
        for key in keys {
            let Some(card) = cards.get(key) else {
                out.push(Err(DavError::NotFound));
                continue;
            };
            let Some(etag) = card.current.etag.clone() else {
                out.push(Err(DavError::Unavailable("The card is still on its way from Proton".to_owned())));
                continue;
            };
            match self.card_properties(card.local_id).await {
                Ok(mut properties) => {
                    properties.retain(|property| !property.name.starts_with("X-PM-") && property.name != "PRODID");
                    out.push(Ok(Body { etag, content_type: "text/vcard; charset=utf-8", data: format!("{}\r\n", vcard::write(&properties)) }));
                }
                Err(_) => {
                    tracing::warn!("a card for another app could not be read");
                    out.push(Err(DavError::Internal("the card could not be read".to_owned())));
                }
            }
        }
        Ok(out)
    }

    /// Writes `card` as the contact `key` (none for a new one, then named by the card's UID), if `condition` holds.
    pub(crate) async fn dav_write_card(&self, key: Option<&str>, card: IncomingCard, condition: &Condition) -> Result<Written, DavError> {
        let cards = self.dav_cards().await?;
        let existing = key.and_then(|key| cards.get(key));
        match existing {
            Some(stored) => {
                let local = stored.local_id;
                // Against the store first: a client retrying a stale ETag asks Proton nothing.
                if !condition.holds(stored.current.etag.as_deref()) {
                    return Err(DavError::PreconditionFailed);
                }
                self.needs_the_line()?;
                let remote = self.contact_remote_id(local).await.ok_or(DavError::NotFound)?;
                // Proton's copy fresh, as the editor reads it: a change another device made since is not written over.
                let user = self.context().user_context();
                let mut tether = user.mail_stash().connection();
                Contact::force_sync_with_card(LocalContactId::from(local), user.session(), &mut tether).await.map_err(sdk)?;
                let fresh = self.dav_cards().await?.into_values().find(|card| card.local_id == local).and_then(|card| card.current.etag);
                if !condition.holds(fresh.as_deref()) {
                    return Err(DavError::PreconditionFailed);
                }
                let old = self.card_properties(local).await.map_err(DavError::Internal)?;
                if card.groups != values_of(&old, "CATEGORIES") {
                    return Err(refused("A contact's groups are changed in Cera"));
                }
                if card.keys != values_of(&old, "KEY") {
                    return Err(refused("A contact's keys are changed in Cera"));
                }
                let uid = old
                    .iter()
                    .find(|property| property.name == "UID")
                    .map(Property::unescaped)
                    .or(card.uid)
                    .unwrap_or_else(|| format!("cera-{}", super::edit::uuid()));
                let properties = to_write(&uid, &card.properties, Some(&old));
                let sealed = self.sealed(&properties).await?;
                let request = HttpReq::new(Method::PUT, format!("/contacts/v4/contacts/{remote}")).body_json(json!({ "Cards": sealed })).map_err(sdk)?;
                let response = request.send_with(self.context().session()).await.map_err(sdk)?;
                response.ok().map_err(sdk)?;
                self.kept(remote).await?;
                Ok(Written::Replaced)
            }
            None => {
                if !condition.holds(None) {
                    return Err(DavError::PreconditionFailed);
                }
                if !card.groups.is_empty() || !card.keys.is_empty() {
                    return Err(refused("A contact's groups and keys are set in Cera"));
                }
                self.needs_the_line()?;
                let uid = card.uid.unwrap_or_else(|| format!("cera-{}", super::edit::uuid()));
                let properties = to_write(&uid, &card.properties, None);
                let sealed = self.sealed(&properties).await?;
                let body = json!({ "Contacts": [{ "Cards": sealed }], "Overwrite": 0, "Labels": 0 });
                let request = HttpReq::new(Method::POST, "/contacts/v4/contacts").body_json(body).map_err(sdk)?;
                let response = request.send_with(self.context().session()).await.map_err(sdk)?;
                let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
                let made = &answer["Responses"][0]["Response"];
                let code = made["Code"].as_u64().unwrap_or_default();
                let Some(remote) = made["Contact"]["ID"].as_str().filter(|_| code == 1000) else {
                    let message = made["Error"].as_str().unwrap_or_default().to_owned();
                    return Err(MailError::Proton(Problem::Refused { code: u32::try_from(code).unwrap_or_default(), message }).into());
                };
                self.kept(remote.to_owned()).await?;
                Ok(Written::Created)
            }
        }
    }

    /// Deletes the contact `key`, if `condition` holds, through the SDK's queue as the window deletes one.
    pub(crate) async fn dav_remove_card(&self, key: &str, condition: &Condition) -> Result<(), DavError> {
        let cards = self.dav_cards().await?;
        let card = cards.get(key).ok_or(DavError::NotFound)?;
        if !condition.holds(card.current.etag.as_deref()) {
            return Err(DavError::PreconditionFailed);
        }
        let pending = self.delete_contacts(&[card.local_id]).await?;
        pending.done_or_waiting(DELETION_WAIT).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As DAVx5 writes a new card (vCard 3.0).
    const DAVX5: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:DAVx5/4.4 ez-vcard/0.12\r\nUID:5c8d9e-davx5\r\nFN:Anna Berg\r\nN:Berg;Anna;;;\r\n\
        EMAIL;TYPE=INTERNET,HOME:anna@example.com\r\nTEL;TYPE=CELL:+45 12 34 56 78\r\nREV:20261228T090000Z\r\nEND:VCARD\r\n";

    #[test]
    fn a_clients_card_is_read_as_an_import_reads_one() {
        let card = incoming_card(DAVX5).expect("read");
        assert_eq!(card.uid.as_deref(), Some("5c8d9e-davx5"));
        let names: Vec<&str> = card.properties.iter().map(|property| property.name.as_str()).collect();
        assert!(names.contains(&"FN") && names.contains(&"EMAIL") && names.contains(&"TEL"), "{names:?}");
        assert!(!names.contains(&"REV") && !names.contains(&"UID") && !names.contains(&"PRODID"), "{names:?}");
        let written = to_write("5c8d9e-davx5", &card.properties, None);
        assert_eq!(written[0], Property::text(None, "UID", "5c8d9e-davx5"));
    }

    #[test]
    fn groups_keys_and_files_are_told_apart() {
        let grouped = DAVX5.replace("REV:", "CATEGORIES:Family,Work\r\nREV:");
        let card = incoming_card(&grouped).expect("read");
        assert_eq!(card.groups, BTreeSet::from(["family".to_owned(), "work".to_owned()]));
        assert!(card.properties.iter().all(|property| property.name != "CATEGORIES"), "Proton's own taken out");
        let group = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:g\r\nKIND:group\r\nFN:Friends\r\nEND:VCARD\r\n";
        assert!(matches!(incoming_card(group), Err(DavError::Forbidden { .. })));
        let file = DAVX5.replace("REV:", "PHOTO;VALUE=uri:file:///home/x/a.jpg\r\nREV:");
        assert!(matches!(incoming_card(&file), Err(DavError::Forbidden { .. })));
        let two = format!("{DAVX5}{DAVX5}");
        assert!(matches!(incoming_card(&two), Err(DavError::Forbidden { .. })));
        let nameless = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:n\r\nNOTE:nothing else\r\nEND:VCARD\r\n";
        assert!(matches!(incoming_card(nameless), Err(DavError::Forbidden { .. })));
    }
}
