//! Duplicates found and merged within one account, by Proton's web app's rules (`packages/shared/lib/contacts/helpers/
//! merge.ts`, `packages/contacts/merge/ContactMergingContent.tsx`; `third_party/upstream.toml`).
//!
//! **Found:** two contacts are duplicates when their names are the same (lower case, the ends trimmed; "Unknown",
//! which an import gives a card with no name, never counts) or when they share an address; the pairs are linked, so
//! Anna who shares an address with Anne, named like Annie, makes one set of three. Only one account's contacts are ever
//! compared: a merge never spans accounts (DESIGN.md, "Accounts").
//!
//! **Merged:** the first contact of a set is kept, with everything it has; from each of the others what it has that the
//! first lacks is added: an address, number, postal address, note or any property that may be there more than once
//! when its value is new, a property the first lacks altogether (a birthday), and an address's own settings (its
//! pinned key, its encryption preferences, its groups) with the address. A property in a group that no address of its
//! card shares loses the group and is compared with every value of its name, as the web app does, so merging a merged
//! card again adds nothing. The name is the first's. Proton is sent the
//! merged card in place of the first (`POST contacts/v4/contacts` with `Overwrite`, by its UID), ten merged contacts
//! to a request, and the others deleted in one request after each, as the web app does; the store keeps the merged
//! contact from Proton's answer, and the cards the store already holds are not fetched again.
//!
//! Two of the web app's rules are kept better here: an address is the same whatever its case (Proton's server reads it
//! so), and an address's settings are compared with that address's alone, so a second address keeps an "encrypt"
//! that the first address also has (the web app compares them with every address's, and drops it).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde::Deserialize;
use serde_json::{Value, json};

use super::fill::FILL_GAP;
use super::transfer::{IMPORT_BATCH, Imported};
use super::vcard::Property;
use super::ContactRow;
use crate::actions::Pending;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The time between two of a merge's requests to make contacts: three times the web app's safe interval, as its merge
/// waits (`3 * API_SAFE_INTERVAL`).
pub const MERGE_GAP: Duration = Duration::from_millis(300);

/// The names an import gives a card with nothing better (the web app's `getFallbackFNValue` and the server's form of
/// it), which say nothing about who a contact is.
const NO_NAME: [&str; 2] = ["unknown", "<unknown>"];

/// The properties that may be there once at most (vCard's cardinality `1` and `*1`, as the web app's `PROPERTIES`);
/// any other may be there more than once, as the web app's `isMultiValue` takes it.
const ONCE: [&str; 9] = ["FN", "N", "BDAY", "ANNIVERSARY", "GENDER", "PRODID", "REV", "UID", "VERSION"];
/// The properties whose order the `PREF` parameter keeps (the web app's `FIELDS_WITH_PREF`).
const WITH_PREF: [&str; 6] = ["FN", "EMAIL", "TEL", "ADR", "KEY", "PHOTO"];

/// `text` as the web app compares names and addresses: in lower case, its ends trimmed (`normalize`).
fn normal(text: &str) -> String {
    text.trim().to_lowercase()
}

/// The sets of duplicates among one account's `contacts`, each set's IDs in the order the contacts are given (the
/// first is the one a merge keeps); a contact is in one set at most, and a set has two contacts or more. The sets come
/// in the order of their first contact.
pub fn duplicates(contacts: &[ContactRow]) -> Vec<Vec<u64>> {
    // Each contact's place, joined to another's by a name or an address they share (a union of sets).
    let mut parent: Vec<usize> = (0..contacts.len()).collect();
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    let mut first_with: HashMap<String, usize> = HashMap::new();
    for (at, contact) in contacts.iter().enumerate() {
        let name = normal(&contact.name);
        let mut keys: Vec<String> = Vec::new();
        if !name.is_empty() && !NO_NAME.contains(&name.as_str()) {
            keys.push(format!("name:{name}"));
        }
        keys.extend(contact.emails.iter().map(|email| normal(email)).filter(|email| !email.is_empty()).map(|email| format!("email:{email}")));
        for key in keys {
            match first_with.get(&key) {
                Some(&other) => {
                    let (a, b) = (root(&mut parent, other), root(&mut parent, at));
                    if a != b {
                        // The earlier contact stays the set's root, so a set's order is the list's.
                        parent[a.max(b)] = a.min(b);
                    }
                }
                None => {
                    first_with.insert(key, at);
                }
            }
        }
    }
    // Each set by its root, in the order of its first contact.
    let mut sets: Vec<Vec<u64>> = Vec::new();
    let mut set_of: HashMap<usize, usize> = HashMap::new();
    for (at, contact) in contacts.iter().enumerate() {
        let top = root(&mut parent, at);
        let index = *set_of.entry(top).or_insert_with(|| {
            sets.push(Vec::new());
            sets.len() - 1
        });
        sets[index].push(contact.id);
    }
    sets.into_iter().filter(|ids| ids.len() > 1).collect()
}

/// The `PREF` a property has (0 when none).
fn pref_of(property: &Property) -> usize {
    property
        .params
        .iter()
        .find_map(|param| param.to_ascii_uppercase().strip_prefix("PREF=").and_then(|pref| pref.trim_matches('"').parse().ok()))
        .unwrap_or(0)
}

/// A value as two values of `name` are compared: an address in lower case, a value with parts part by part, any other
/// as text in lower case, its ends trimmed.
fn compared(property: &Property) -> String {
    match property.name.as_str() {
        "ADR" | "ORG" | "N" => property.components().iter().map(|part| normal(part)).collect::<Vec<_>>().join(";"),
        _ => normal(&property.unescaped()),
    }
}

/// The groups the same, whatever their case.
fn same_group(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// One merged contact of `contacts`, each its cards' properties, the first kept whole and the others' new values
/// added, as described at the top of this file.
pub(crate) fn merge_cards(contacts: &[Vec<Property>]) -> Vec<Property> {
    let mut out: Vec<Property> = Vec::new();
    // What is in the merged contact: each property's values by its name and, for an address's settings, its group.
    let mut seen: HashMap<(String, Option<String>), Vec<String>> = HashMap::new();
    // The same by name alone, whatever the group: the web app compares a later contact's property with every value of its
    // name (`mergedProperties[field]`), so a property that lost its group is not added again beside its own copy.
    let mut seen_by_name: HashMap<String, Vec<String>> = HashMap::new();
    let mut prefs: HashMap<String, usize> = HashMap::new();
    // Each address merged, with its group; and every group used.
    let mut address_group: HashMap<String, Option<String>> = HashMap::new();
    let mut used: Vec<String> = Vec::new();
    for (n, contact) in contacts.iter().enumerate() {
        // An earlier contact's group taken by this one is renamed: to the group of the same address where the address is
        // merged already, else to the lowest free `ITEM<n>`.
        let mut renamed: HashMap<String, Option<String>> = HashMap::new();
        if n > 0 {
            for email in contact.iter().filter(|property| property.name == "EMAIL") {
                let Some(group) = &email.group else { continue };
                let address = normal(&email.unescaped());
                let to = match address_group.get(&address) {
                    Some(kept) => kept.clone(),
                    None if used.iter().any(|other| same_group(other, group)) => {
                        (1..).map(|n| format!("ITEM{n}")).find(|name| !used.iter().any(|other| same_group(other, name)))
                    }
                    None => Some(group.clone()),
                };
                if let Some(to) = &to
                    && !used.iter().any(|other| same_group(other, to))
                {
                    used.push(to.clone());
                }
                renamed.insert(group.to_ascii_uppercase(), to);
            }
        }
        // The addresses this contact adds, by their group: their settings go with them.
        let mut added_groups: HashSet<String> = HashSet::new();
        for property in contact {
            // A property in a group that no address of this contact has is kept without it, as the web app keeps it.
            let group = match (&property.group, n) {
                (group, 0) => group.clone(),
                (Some(group), _) => renamed.get(&group.to_ascii_uppercase()).cloned().flatten(),
                (None, _) => None,
            };
            let name = property.name.clone();
            let value = compared(property);
            let in_group = group.is_some() && name != "EMAIL";
            let key = (name.clone(), if in_group { group.as_ref().map(|group| group.to_ascii_uppercase()) } else { None });
            let first = n == 0;
            // A later contact's property outside a group is compared with its name's values from every group; an address's
            // settings (in a group) with that address's alone.
            let (unseen, is_new) = if first || in_group {
                (!seen.contains_key(&key), seen.get(&key).is_none_or(|values| !values.contains(&value)))
            } else {
                (!seen_by_name.contains_key(&name), seen_by_name.get(&name).is_none_or(|values| !values.contains(&value)))
            };
            let several = !ONCE.contains(&name.as_str());
            let take = if first {
                // The first contact is kept whole, but for a property it repeats exactly (two cards that both say it).
                is_new
            } else if in_group {
                // An address's settings: with an address this contact adds, or new to the address already merged.
                let added = group.as_ref().is_some_and(|group| added_groups.contains(&group.to_ascii_uppercase()));
                added || unseen || (is_new && matches!(name.as_str(), "KEY" | "CATEGORIES"))
            } else {
                unseen || (is_new && name != "FN" && several)
            };
            if !take {
                continue;
            }
            let mut property = Property { group: group.clone(), ..property.clone() };
            if WITH_PREF.contains(&name.as_str()) {
                if !first && !unseen {
                    let next = prefs.get(&name).copied().unwrap_or(0) + 1;
                    property = property.with_pref(next);
                }
                let pref = pref_of(&property);
                let top = prefs.entry(name.clone()).or_insert(0);
                *top = (*top).max(pref);
            }
            if name == "EMAIL" {
                address_group.insert(value.clone(), group.clone());
                if let Some(group) = &group {
                    if !first {
                        added_groups.insert(group.to_ascii_uppercase());
                    }
                    if !used.iter().any(|other| same_group(other, group)) {
                        used.push(group.clone());
                    }
                }
            }
            seen_by_name.entry(name).or_default().push(value.clone());
            seen.entry(key).or_default().push(value);
            out.push(property);
        }
    }
    out
}

/// What a merge did.
#[derive(Default)]
pub struct Merged {
    /// The local IDs of the contacts kept, each now holding its set merged.
    pub kept: Vec<u64>,
    /// How many contacts were merged into the kept ones and deleted.
    pub removed: usize,
    /// The sets that could not be merged, by their first contact's name, and why.
    pub failed: Vec<(String, String)>,
    /// Requests made of Proton.
    pub asked: usize,
    /// The deletion of the merged contacts, on its way to Proton.
    pub deleting: Vec<Pending>,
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

/// A set ready to be sent: the contacts' store and Proton IDs, its name, and the merged card.
struct Ready {
    ids: Vec<u64>,
    remotes: Vec<String>,
    name: String,
    properties: Vec<Property>,
}

impl OpenAccount {
    /// The account's duplicates as [`duplicates`] finds them in the store's list: no request.
    pub async fn duplicate_contacts(&self) -> Result<Vec<Vec<u64>>, MailError> {
        Ok(duplicates(&self.contacts().await?))
    }

    /// Merges each set of `sets` (the contacts' local IDs, the first the one kept) into its first contact, as described
    /// at the top of this file. The cards the store lacks are fetched first, [`FILL_GAP`] apart; a set whose card does
    /// not decrypt or verify, or that Proton refuses, is named in [`Merged::failed`] and the rest go on. Offline, nothing
    /// is asked.
    pub async fn merge_contacts(&self, sets: &[Vec<u64>]) -> Result<Merged, MailError> {
        self.needs_the_line()?;
        let mut merged = Merged::default();
        let mut fetched = 0;
        let mut ready: Vec<Ready> = Vec::new();
        for set in sets.iter().filter(|set| set.len() > 1) {
            let user = self.context().user_context();
            let mut tether = user.mail_stash().connection();
            let mut remotes = Vec::new();
            let mut whole = Vec::new();
            let mut why = None;
            for &id in set {
                if !self.has_cards(id).await {
                    if fetched > 0 {
                        tokio::time::sleep(FILL_GAP).await;
                    }
                    fetched += 1;
                    merged.asked += 1;
                    Contact::sync_with_card(LocalContactId::from(id), user.session(), &mut tether).await.map_err(sdk)?;
                }
                match (self.contact_remote_id(id).await, self.card_properties(id).await) {
                    (Some(remote), Ok(properties)) => {
                        remotes.push(remote);
                        whole.push(properties);
                    }
                    (None, _) => why = Some("one of them is no longer there".to_owned()),
                    (_, Err(error)) => why = Some(error),
                }
            }
            let name = self.stored_name(set[0]).await;
            if let Some(why) = why {
                merged.failed.push((name, why));
                continue;
            }
            let mut properties = merged_with_uid(merge_cards(&whole));
            if !properties.iter().any(|property| property.name == "FN") {
                properties.insert(0, Property::text(None, "FN", &name));
            }
            ready.push(Ready { ids: set.clone(), remotes, name, properties });
        }
        for (batch, chunk) in ready.chunks(IMPORT_BATCH).enumerate() {
            if batch > 0 {
                tokio::time::sleep(MERGE_GAP).await;
            }
            self.merge_batch(chunk, &mut merged).await?;
        }
        Ok(merged)
    }

    /// One request of merged contacts, its answer kept, then the contacts merged into them deleted in one more.
    async fn merge_batch(&self, chunk: &[Ready], merged: &mut Merged) -> Result<(), MailError> {
        let mut contacts = Vec::new();
        let mut sent = Vec::new();
        for set in chunk {
            let cards = Value::Array(self.sealed(&set.properties).await?);
            contacts.push(json!({ "Cards": cards }));
            sent.push(cards);
        }
        // Groups are applied from the cards' CATEGORIES only where a card has them (the web app sends those apart, with
        // `Labels: 1`; a batch of both is sent as the cards with groups are).
        let labels = u8::from(chunk.iter().any(|set| set.properties.iter().any(|property| property.name == "CATEGORIES")));
        let request = HttpReq::new(Method::POST, "/contacts/v4/contacts")
            .body_json(json!({ "Contacts": contacts, "Overwrite": 1, "Labels": labels }))
            .map_err(sdk)?;
        merged.asked += 1;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Created = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let mut made = Vec::new();
        let mut gone: Vec<u64> = Vec::new();
        for item in answer.responses {
            let Some(set) = chunk.get(item.index) else { continue };
            match (item.response.code, item.response.contact) {
                (1000, Some(contact)) => {
                    // Proton keeps the first contact under its own ID when the UID is its; were it made anew, the first
                    // goes too.
                    let first_kept = contact["ID"].as_str() == Some(set.remotes[0].as_str());
                    gone.extend(set.ids.iter().skip(usize::from(first_kept)));
                    merged.removed += set.ids.len() - 1;
                    made.push((contact, sent[item.index].clone()));
                }
                (code, _) => merged.failed.push((
                    set.name.clone(),
                    match item.response.error {
                        Some(error) if !error.is_empty() => error,
                        _ => Problem::Refused { code, message: String::new() }.to_string(),
                    },
                )),
            }
        }
        let mut kept = Imported::default();
        let ids = self.keep_made(made, &mut kept).await?;
        merged.asked += kept.asked;
        merged.kept.extend(ids);
        gone.retain(|id| !merged.kept.contains(id));
        if !gone.is_empty() {
            merged.asked += 1;
            merged.deleting.push(self.delete_contacts(&gone).await?);
        }
        Ok(())
    }
}

/// `properties` with one UID, the first contact's: Proton puts the merged card in its place by it.
fn merged_with_uid(mut properties: Vec<Property>) -> Vec<Property> {
    if !properties.iter().any(|property| property.name == "UID") {
        properties.push(Property::text(None, "UID", &format!("cera-{}", super::edit::uuid())));
    }
    properties
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::vcard;

    fn row(id: u64, name: &str, emails: &[&str]) -> ContactRow {
        ContactRow { id, name: name.to_owned(), emails: emails.iter().map(|&email| email.to_owned()).collect() }
    }

    #[test]
    fn duplicates_are_found_by_a_name_or_an_address_and_linked() {
        let contacts = [
            row(1, "Anna Berg", &["anna@example.com"]),
            row(2, "Bob", &["bob@example.com"]),
            row(3, " anna berg ", &[]),
            row(4, "Annie", &["ANNA@example.com", "annie@example.com"]),
            row(5, "Carl", &["annie@example.com"]),
            row(6, "Unknown", &["u1@example.com"]),
            row(7, "Unknown", &["u2@example.com"]),
            row(8, "Dora", &[]),
            row(9, "bob", &[]),
        ];
        assert_eq!(duplicates(&contacts), [vec![1, 3, 4, 5], vec![2, 9]]);
        assert!(duplicates(&contacts[..2]).is_empty());
        assert!(duplicates(&[]).is_empty());
    }

    #[test]
    fn a_set_linked_late_keeps_the_lists_order() {
        // 3 joins 1 through 2's address only after 2 and 3 were joined by name.
        let contacts = [row(1, "A", &["x@example.com"]), row(2, "B", &[]), row(3, "B", &["x@example.com"])];
        assert_eq!(duplicates(&contacts), [vec![1, 2, 3]]);
    }

    #[test]
    fn duplicates_match_case_and_outer_spaces() {
        let contacts = [
            row(1, " Alice Example ", &["one@example.com"]),
            row(2, "alice example", &["two@example.com"]),
            row(3, "Bob", &["shared@example.com"]),
            row(4, "Robert", &[" SHARED@example.com "]),
        ];
        assert_eq!(duplicates(&contacts), [vec![1, 2], vec![3, 4]]);
    }

    #[test]
    fn duplicates_ignore_contacts_without_identity() {
        let contacts = [
            row(1, "", &[]),
            row(2, " ", &[""]),
            row(3, "Unknown", &[]),
            row(4, "<unknown>", &[]),
            row(5, "", &["same@example.com"]),
            row(6, "", &["SAME@example.com"]),
        ];
        assert_eq!(duplicates(&contacts), [vec![5, 6]]);
    }

    #[test]
    fn duplicate_groups_are_independent_of_input_order() {
        let mut contacts: Vec<ContactRow> = (1..=200)
            .map(|id| ContactRow {
                id,
                name: format!("Person {id}"),
                emails: vec![format!("person{id}@example.com")],
            })
            .collect();
        contacts[0].name = "Alpha".to_owned();
        contacts[0].emails = vec!["shared@example.com".to_owned()];
        contacts[1].name = "Alpha".to_owned();
        contacts[1].emails = vec!["other@example.com".to_owned()];
        contacts[2].name = "Different".to_owned();
        contacts[2].emails = vec!["SHARED@example.com".to_owned()];
        contacts[49].emails = vec!["second@example.com".to_owned()];
        contacts[50].emails = vec![" SECOND@example.com ".to_owned()];
        contacts[99].name = "Same Name".to_owned();
        contacts[100].name = "same name".to_owned();

        let canonical = |rows: &[ContactRow]| {
            let mut groups = duplicates(rows);
            groups.iter_mut().for_each(|group| group.sort_unstable());
            groups.sort_unstable();
            groups
        };
        let expected = vec![vec![1, 2, 3], vec![50, 51], vec![100, 101]];
        assert_eq!(canonical(&contacts), expected);
        let mut reversed = contacts.clone();
        reversed.reverse();
        assert_eq!(canonical(&reversed), expected);
    }

    fn card(text: &str) -> Vec<Property> {
        vcard::parse(&format!("BEGIN:VCARD\r\nVERSION:4.0\r\n{text}END:VCARD"))
    }

    fn lines(properties: &[Property]) -> Vec<String> {
        let line = |property: &Property| vcard::write(std::slice::from_ref(property)).lines().nth(2).unwrap_or_default().to_owned();
        properties.iter().map(line).collect()
    }

    #[test]
    fn the_first_is_kept_and_the_others_add_what_it_lacks() {
        let first = card(
            "FN:Anna Berg\r\nUID:a\r\nITEM1.EMAIL;PREF=1:anna@example.com\r\nITEM1.X-PM-ENCRYPT:true\r\nTEL;PREF=1:+45 1234\r\n\
             NOTE:Met at the lab\r\n",
        );
        let second = card(
            "FN:Anna B.\r\nUID:b\r\nITEM1.EMAIL;PREF=1:ANNA@example.com\r\nITEM1.KEY;PREF=1:data:application/pgp-keys;base64,AAA\r\n\
             ITEM2.EMAIL;PREF=2:anna@work.example\r\nITEM2.X-PM-ENCRYPT:true\r\nITEM2.CATEGORIES:Work\r\nTEL:+45 1234\r\n\
             TEL:+45 9999\r\nBDAY:19900101\r\nNOTE: met at the LAB \r\nORG:Acme\r\n",
        );
        let third = card("FN:Berg\r\nUID:c\r\nBDAY:19910101\r\nITEM1.EMAIL:third@example.com\r\nITEM7.X-ABLABEL:odd\r\n");
        assert_eq!(
            lines(&merge_cards(&[first, second, third])),
            [
                "FN:Anna Berg",
                "UID:a",
                "ITEM1.EMAIL;PREF=1:anna@example.com",
                "ITEM1.X-PM-ENCRYPT:true",
                "TEL;PREF=1:+45 1234",
                "NOTE:Met at the lab",
                // The same address's key joins it; the new address comes with its settings, in a group of its own.
                "ITEM1.KEY;PREF=1:data:application/pgp-keys;base64,AAA",
                "ITEM2.EMAIL;PREF=2:anna@work.example",
                "ITEM2.X-PM-ENCRYPT:true",
                "ITEM2.CATEGORIES:Work",
                "TEL;PREF=2:+45 9999",
                "BDAY:19900101",
                "ORG:Acme",
                // The third's address takes the next free group; its birthday is not a second one; a property in a
                // group no address has loses the group.
                "ITEM3.EMAIL;PREF=3:third@example.com",
                "X-ABLABEL:odd",
            ]
        );
    }

    #[test]
    fn a_property_two_cards_both_carry_is_kept_once() {
        let first = card("PRODID:-//Proton//EN\r\nFN:Anna\r\nPRODID:-//Proton//EN\r\nNOTE:x\r\nNOTE:x\r\n");
        assert_eq!(lines(&merge_cards(&[first])), ["PRODID:-//Proton//EN", "FN:Anna", "NOTE:x"]);
    }

    #[test]
    fn merge_keeps_the_first_name_and_birthday() {
        let first = card("FN:First Name\r\nBDAY:19900101\r\n");
        let second = card("FN:Second Name\r\nBDAY:19910101\r\n");
        assert_eq!(lines(&merge_cards(&[first, second])), ["FN:First Name", "BDAY:19900101"]);
    }

    #[test]
    fn merge_adds_new_values_without_repeating_equivalent_ones() {
        let first = card(
            "FN:First Name\r\nEMAIL:first@example.com\r\nTEL:+45 1234\r\n\
             ADR:;;Main Street;;City;;;Denmark\r\nNOTE:First note\r\n",
        );
        let second = card(
            "FN:Second Name\r\nEMAIL: FIRST@example.com \r\nEMAIL:second@example.com\r\nTEL: +45 1234 \r\n\
             TEL:+45 9999\r\nADR:;; main street ;; city ;;;denmark\r\nADR:;;Other Road;;Town;;;Sweden\r\n\
             NOTE: first NOTE \r\nNOTE:Second note\r\nPHOTO:data:image/jpeg;base64,AAA\r\n",
        );
        assert_eq!(
            lines(&merge_cards(&[first, second])),
            [
                "FN:First Name",
                "EMAIL:first@example.com",
                "TEL:+45 1234",
                "ADR:;;Main Street;;City;;;Denmark",
                "NOTE:First note",
                "EMAIL;PREF=1:second@example.com",
                "TEL;PREF=1:+45 9999",
                "ADR;PREF=1:;;Other Road;;Town;;;Sweden",
                "NOTE:Second note",
                "PHOTO:data:image/jpeg;base64,AAA",
            ]
        );
    }

    #[test]
    fn merging_a_result_with_itself_changes_nothing() {
        let first = card(
            "FN:Anna\r\nUID:a\r\nITEM1.EMAIL:anna@example.com\r\nITEM1.NOTE:one\r\n\
             TEL:+45 1234\r\nPHOTO:data:image/jpeg;base64,AAA\r\nBDAY:19900101\r\n",
        );
        let second = card(
            "FN:Anne\r\nUID:b\r\nITEM1.EMAIL:ANNA@example.com\r\nITEM2.EMAIL:anna@work.example\r\n\
             ITEM2.NOTE:two\r\nTEL:+45 9999\r\nNOTE:three\r\nPHOTO:data:image/jpeg;base64,BBB\r\n\
             BDAY:19910101\r\n",
        );
        let merged = merge_cards(&[first, second]);
        assert_eq!(merge_cards(std::slice::from_ref(&merged)), merged);
        assert_eq!(merge_cards(&[merged.clone(), merged.clone()]), merged);
    }

    #[test]
    fn a_grouped_property_with_no_address_in_its_group_is_not_added_twice() {
        // The web app drops the group of a property no address shares a group with, and compares it with every value of
        // its name, so merging a card with itself, or with a card that says the same, adds nothing.
        let first = card(
            "FN:Anna\r\nUID:a\r\nITEM1.EMAIL:anna@example.com\r\nITEM7.X-ABLABEL:odd\r\nITEM8.NOTE:grouped\r\n\
             ITEM9.TEL:+45 1234\r\n",
        );
        let merged = merge_cards(std::slice::from_ref(&first));
        assert_eq!(merge_cards(&[merged.clone(), merged.clone()]), merged);
        assert_eq!(merge_cards(&[first.clone(), first.clone()]), first);
        let again = merge_cards(&[merged.clone(), merged.clone(), merged.clone()]);
        assert_eq!(again, merged);
        // A value the first lacks is still added, once, without its group.
        let other = card("FN:B\r\nITEM3.X-ABLABEL:new\r\nITEM4.X-ABLABEL:odd\r\n");
        let both = merge_cards(&[first.clone(), other.clone()]);
        let words = lines(&both);
        assert_eq!(words.iter().filter(|line| line.ends_with("X-ABLABEL:odd")).count(), 1);
        assert!(words.contains(&"X-ABLABEL:new".to_owned()));
        assert_eq!(merge_cards(&[both.clone(), both.clone()]), both);
    }

    #[test]
    fn a_merged_card_has_a_uid() {
        let properties = merged_with_uid(card("FN:Anna\r\n"));
        assert!(properties.iter().any(|property| property.name == "UID" && property.value.starts_with("cera-")));
        let kept = merged_with_uid(card("FN:Anna\r\nUID:a\r\n"));
        assert_eq!(kept.iter().filter(|property| property.name == "UID").count(), 1);
    }
}
