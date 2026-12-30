//! What the bond meets after the copy: contacts added in a follower outside Cera (its web interface), moved into the
//! main account or deleted; and a follower turned off.

use std::collections::{HashMap, HashSet};

use super::record::Own;
use super::run::{Ran, copies, key_of, listed};
use super::{FIRST_COPY_BATCH, Options, Refusal, brought_uid, contacts, main_mark};
use crate::contacts::merge::merge_cards;
use crate::contacts::vcard::Property;
use crate::core::OpenAccount;
use crate::mail::MailError;

/// A contact added in a follower outside Cera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideContact {
    /// Its local ID in the follower's store.
    pub id: u64,
    pub name: String,
    pub emails: Vec<String>,
}

impl OutsideContact {
    /// The Sync page's line for the contacts `added` in `follower`: "1 contact added in Work outside Cera".
    pub fn line(added: &[OutsideContact], follower: &str) -> Option<String> {
        (!added.is_empty()).then(|| format!("{} added in {follower} outside Cera", contacts(added.len())))
    }

    /// The two actions' words: "Move to Private", "Delete".
    pub fn actions(main: &str) -> [String; 2] {
        [format!("Move to {main}"), "Delete".to_owned()]
    }
}

/// The contacts in `follower` that are neither Cera's copies of `main` nor its own from before the bond: added outside
/// Cera since. The stores only.
pub async fn added_outside(main: &OpenAccount, follower: &OpenAccount, options: &Options) -> Result<Vec<OutsideContact>, MailError> {
    let Some(state) = follower.bond_state().await? else { return Ok(Vec::new()) };
    let mark = main_mark(&main.user_id);
    if state.main != main.user_id {
        return Ok(Vec::new());
    }
    let options = &options.limited_by(state.only.as_deref());
    let own: HashSet<String> = follower.bond_own().await?.into_iter().filter(|own| own.state != "deleted").map(|own| own.remote_id).collect();
    let mut added: Vec<OutsideContact> = listed(follower)
        .await?
        .into_iter()
        .filter(|contact| !contact.uid.starts_with(&mark) && !own.contains(&contact.remote_id) && options.only.as_deref().is_none_or(|prefix| contact.name.starts_with(prefix)))
        .map(|contact| OutsideContact { id: contact.local_id, name: contact.name, emails: contact.emails })
        .collect();
    added.sort_by_cached_key(|contact| (contact.name.to_lowercase(), contact.id));
    Ok(added)
}

/// Moves the follower's contacts `ids` into the main account, as its own contacts are brought in at the start (matched
/// by address, a match's missing details added to it), `CHANGE_GAP` between two requests; then deletes from the
/// follower those written, a backup of them first. The follower gets them back as copies at the next run.
pub async fn move_to_main(main: &OpenAccount, follower: &OpenAccount, ids: &[u64], options: &Options) -> Result<Ran, MailError> {
    let mut ran = Ran::default();
    let mains = listed(main).await?;
    let by_address: HashMap<String, u64> =
        mains.iter().rev().flat_map(|original| original.emails.iter().map(move |email| (email.trim().to_lowercase(), original.local_id))).collect();
    let mut moved = Vec::new();
    for (n, chunk) in ids.chunks(FIRST_COPY_BATCH).enumerate() {
        if n > 0 {
            tokio::time::sleep(options.change_gap).await;
        }
        let mut cards: Vec<Vec<Property>> = Vec::new();
        let mut going = Vec::new();
        let mut merged_into = HashSet::new();
        for &id in chunk {
            let name = follower.stored_name(id).await;
            let card = match follower.bond_card(id, &mut ran.asked_follower).await {
                Ok(card) => card,
                Err(why) => {
                    ran.skipped.push((name, why));
                    continue;
                }
            };
            let theirs: Vec<Property> = card
                .iter()
                .filter(|property| !["UID", "PRODID", "REV", "VERSION", "CATEGORIES"].contains(&property.name.as_str()))
                .filter(|property| options.copy_keys || !(property.name == "KEY" || property.name.starts_with("X-PM-")))
                .cloned()
                .collect();
            let matched = card
                .iter()
                .filter(|property| property.name == "EMAIL")
                .find_map(|property| by_address.get(&property.unescaped().trim().to_lowercase()).copied());
            match matched {
                Some(local) if merged_into.insert(local) => {
                    let mine = match main.bond_card(local, &mut ran.asked_main).await {
                        Ok(card) => card,
                        Err(why) => {
                            ran.skipped.push((name, why));
                            continue;
                        }
                    };
                    let merged = merge_cards(&[mine.clone(), theirs]);
                    if key_of(&merged, true) == key_of(&mine, true) {
                        moved.push(id);
                        continue;
                    }
                    cards.push(merged);
                }
                // A second match of the same contact in one request: left for the person to move again.
                Some(_) => {
                    ran.skipped.push((name, "another contact moved with it has the same address".to_owned()));
                    continue;
                }
                None => {
                    let remote = follower.contact_remote_id(id).await.unwrap_or_default();
                    let mut properties = vec![Property::text(None, "UID", &brought_uid(&follower.user_id, &remote))];
                    properties.extend(theirs);
                    cards.push(properties);
                }
            }
            going.push((id, name));
        }
        if cards.is_empty() {
            continue;
        }
        let answers = main.overwrite(&cards, false, &mut ran.asked_main).await?;
        for ((id, name), answer) in going.into_iter().zip(answers) {
            match answer {
                Ok(_) => {
                    ran.brought += 1;
                    moved.push(id);
                }
                Err(why) => ran.skipped.push((name, format!("Proton refused it: {why}"))),
            }
        }
    }
    if !moved.is_empty() {
        if ran.asked() > 0 {
            tokio::time::sleep(options.change_gap).await;
        }
        let acted = delete_outside(follower, "moved", &moved).await?;
        ran.deleted += acted.deleted;
        ran.asked_follower += acted.asked_follower;
    }
    Ok(ran)
}

/// Deletes the follower's contacts `ids` (added outside Cera), a backup of them written first from the store (`why`
/// names the file); one request. One the backup cannot hold whole is not deleted.
pub async fn delete_outside(follower: &OpenAccount, why: &str, ids: &[u64]) -> Result<Ran, MailError> {
    let mut ran = Ran::default();
    if ids.is_empty() {
        return Ok(ran);
    }
    let mut going = Vec::new();
    for &id in ids {
        match follower.card_properties(id).await {
            Ok(_) => going.push(id),
            Err(error) => ran.skipped.push((follower.stored_name(id).await, format!("not deleted, as it could not be backed up first: {error}"))),
        }
    }
    if going.is_empty() {
        return Ok(ran);
    }
    super::backup::back_up_these(follower, why, &going).await?;
    follower.bond_delete(&going, &mut ran.asked_follower).await?;
    ran.deleted = going.len();
    // Known from now on as the follower's own, deleted: never listed again.
    let mut noted = Vec::new();
    for &id in &going {
        if let Some(remote) = follower.contact_remote_id(id).await {
            noted.push(Own { remote_id: remote, name: follower.stored_name(id).await, state: "deleted".to_owned(), why: None });
        }
    }
    follower.note_own(&noted).await?;
    Ok(ran)
}

/// What becomes of Cera's copies when a follower is turned off (the person's choice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// The copies are deleted from the follower, in one request: the main account keeps every one.
    RemoveCopies,
    /// The copies stay in the follower as its own ordinary cards; Cera forgets them (a later bond finds them again by
    /// their UID, and takes them for copies).
    KeepCopies,
}

impl Leave {
    /// The choice's words.
    pub fn title(self) -> &'static str {
        match self {
            Self::RemoveCopies => "Remove the Copies",
            Self::KeepCopies => "Keep Them as Ordinary Cards",
        }
    }
}

/// Turns `follower` off (Copy Contacts To off): its copies of its main account's contacts removed or kept, as `leave`
/// says, and what the bond kept in its store forgotten. Nothing is asked of Proton when they are kept.
pub async fn leave(follower: &OpenAccount, leave: Leave, options: &Options) -> Result<Ran, MailError> {
    let mut ran = Ran::default();
    let Some(state) = follower.bond_state().await? else { return Err(Refusal::NotAFollower.into()) };
    let options = &options.limited_by(state.only.as_deref());
    if leave == Leave::RemoveCopies {
        let copies = copies(follower, &state.main).await?;
        let mut ids: Vec<u64> = Vec::new();
        for copy in copies.values() {
            let name = follower.stored_name(copy.local_id).await;
            if options.only.as_deref().is_none_or(|prefix| name.starts_with(prefix)) {
                ids.push(copy.local_id);
            }
        }
        follower.bond_delete(&ids, &mut ran.asked_follower).await?;
        ran.deleted = ids.len();
    }
    follower.set_bond_state(None).await?;
    Ok(ran)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_added_outside_cera_is_said_plainly() {
        let one = [OutsideContact { id: 1, name: "Ann".to_owned(), emails: Vec::new() }];
        assert_eq!(OutsideContact::line(&one, "Work").as_deref(), Some("1 contact added in Work outside Cera"));
        assert_eq!(OutsideContact::line(&[], "Work"), None);
        assert_eq!(OutsideContact::actions("Private"), ["Move to Private".to_owned(), "Delete".to_owned()]);
        assert_eq!(Leave::KeepCopies.title(), "Keep Them as Ordinary Cards");
    }
}
