//! Joining a follower and running it: its own contacts brought in, the first copy, then one write per change.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::params;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::record::{Link, Own, Phase, State};
use super::{BackupFile, FIRST_COPY_BATCH, FIRST_COPY_GAP, CHANGE_GAP, Outside, OwnContacts, Refusal, brought_uid, copy_uid, main_mark};
use crate::contacts::merge::merge_cards;
use crate::contacts::transfer::Imported;
use crate::contacts::vcard::Property;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// How the bond runs: Preferences' options, and its pace.
#[derive(Clone, Debug)]
pub struct Options {
    /// Copy Encryption Keys Too: off, a copy carries the card's ordinary details only.
    pub copy_keys: bool,
    /// What becomes of a contact added in a follower outside Cera.
    pub outside: Outside,
    /// The time between two requests of a run of many writes ([`FIRST_COPY_GAP`]): [`run`] says to come back after it.
    pub first_gap: Duration,
    /// The time between two requests of a few changes ([`CHANGE_GAP`]).
    pub change_gap: Duration,
    /// For `cera-dev`'s live check on the lab accounts alone: only contacts whose name starts with this are copied,
    /// brought in or deleted, so a lab account's other contacts are never touched.
    #[doc(hidden)]
    pub only: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self { copy_keys: false, outside: Outside::Ask, first_gap: FIRST_COPY_GAP, change_gap: CHANGE_GAP, only: None }
    }
}

impl Options {
    /// The options Preferences holds, at the bond's own pace.
    pub fn from_preferences(preferences: &crate::preferences::Preferences) -> Self {
        Self { copy_keys: preferences.copy_encryption_keys, outside: preferences.contacts_added_outside, ..Self::default() }
    }

    /// The limit of a live check on the lab accounts (`CERA_DEV_BOND_ONLY`, kept in the bond's record so the runner keeps
    /// to it too): only contacts whose name starts with it are copied, brought in or deleted. Unset for a person; the
    /// backups and the preview still read the whole account, and nothing is changed by them.
    pub fn live_limit() -> Option<String> {
        std::env::var("CERA_DEV_BOND_ONLY").ok().filter(|prefix| !prefix.is_empty())
    }

    /// These options with the limit a bond was joined with (`cera-dev`'s live check), when it has one.
    pub(super) fn limited_by(&self, only: Option<&str>) -> Self {
        Self { only: self.only.clone().or_else(|| only.map(str::to_owned)), ..self.clone() }
    }

    fn passes(&self, name: &str) -> bool {
        self.only.as_deref().is_none_or(|prefix| name.starts_with(prefix))
    }
}

/// What one [`run`] did, and when to run again.
#[derive(Debug, Default)]
pub struct Ran {
    /// Where the follower is now.
    pub phase: Option<Phase>,
    /// Copies made or put in place.
    pub written: usize,
    /// The follower's contacts brought into (or merged with) the main account.
    pub brought: usize,
    /// Contacts deleted: copies whose original is gone, the follower's own once copied, or those added outside Cera.
    pub deleted: usize,
    /// Copies' addresses put in or taken out of a group.
    pub regrouped: usize,
    /// Requests made of the main account's Proton and the follower's.
    pub asked_main: usize,
    pub asked_follower: usize,
    /// Contacts not written, by name, with why (a card that cannot be read, Proton refusing it).
    pub skipped: Vec<(String, String)>,
    /// Why it stopped before it was through (offline, Proton busy, the request guard), in words; the next run goes on.
    pub stopped: Option<String>,
    /// When to run again: during a run of many writes, after the pace's gap; none when it is in step, until the main
    /// account's contacts change (its watch rings).
    pub next: Option<Duration>,
}

impl Ran {
    pub fn asked(&self) -> usize {
        self.asked_main + self.asked_follower
    }
}

/// One of the main account's contacts, from its store.
#[derive(Clone, Debug)]
pub(super) struct Original {
    pub local_id: u64,
    pub remote_id: String,
    pub uid: String,
    pub name: String,
    pub modified: i64,
    pub emails: Vec<String>,
}

/// A copy in the follower's store.
#[derive(Clone, Debug)]
pub(super) struct Stored {
    pub local_id: u64,
    pub remote_id: String,
    pub modified: i64,
}

/// The account's contacts at Proton, from its store, nearest first: the contacts last written to first (an address's
/// `LastUsedTime`), then by name.
pub(super) async fn listed(account: &OpenAccount) -> Result<Vec<Original>, MailError> {
    let tether = account.context().user_stash().connection();
    let found: Vec<(Original, i64)> = tether
        .do_query(
            "SELECT contacts.local_id, contacts.remote_id, contacts.uid, contacts.name, contacts.modify_time, contact_emails.email, \
             contact_emails.last_used_time FROM contacts LEFT JOIN contact_emails ON contact_emails.local_contact_id = contacts.local_id \
             WHERE contacts.deleted = 0 AND contacts.remote_id IS NOT NULL ORDER BY contacts.local_id, contact_emails.display_order",
            vec![],
            |mut rows| {
                let mut found: Vec<(Original, i64)> = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(local_id), Ok(remote_id), Ok(uid), Ok(name), Ok(modified)) =
                        (row.get::<_, i64>(0), row.get::<_, String>(1), row.get::<_, String>(2), row.get::<_, String>(3), row.get::<_, i64>(4))
                    else {
                        continue;
                    };
                    let email: Option<String> = row.get(5).ok().flatten();
                    let used: i64 = row.get::<_, Option<i64>>(6).ok().flatten().unwrap_or(0);
                    let local_id = local_id.unsigned_abs();
                    if found.last().is_none_or(|(last, _)| last.local_id != local_id) {
                        found.push((Original { local_id, remote_id, uid, name, modified, emails: Vec::new() }, used));
                    }
                    if let Some((last, last_used)) = found.last_mut() {
                        last.emails.extend(email);
                        *last_used = (*last_used).max(used);
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)?;
    Ok(nearest_first(found))
}

/// `found` (each contact with the last time one of its addresses was written to) nearest first: the last written to
/// first, then by name.
fn nearest_first(mut found: Vec<(Original, i64)>) -> Vec<Original> {
    found.sort_by_cached_key(|(original, used)| (std::cmp::Reverse(*used), original.name.to_lowercase(), original.local_id));
    found.into_iter().map(|(original, _)| original).collect()
}

/// The main account's contacts the bond copies, nearest first.
pub(super) async fn originals(main: &OpenAccount, options: &Options) -> Result<Vec<Original>, MailError> {
    let mut all = listed(main).await?;
    all.retain(|original| options.passes(&original.name));
    Ok(all)
}

/// The copies of `main`'s contacts in the follower's store, by UID.
pub(super) async fn copies(follower: &OpenAccount, main: &str) -> Result<HashMap<String, Stored>, MailError> {
    let mark = main_mark(main);
    let tether = follower.context().user_stash().connection();
    tether
        .do_query(
            "SELECT local_id, remote_id, uid, modify_time FROM contacts WHERE deleted = 0 AND remote_id IS NOT NULL AND substr(uid, 1, ?) = ?",
            params![i64::try_from(mark.len()).unwrap_or_default(), mark],
            |mut rows| {
                let mut found = HashMap::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(local_id), Ok(remote_id), Ok(uid), Ok(modified)) =
                        (row.get::<_, i64>(0), row.get::<_, String>(1), row.get::<_, String>(2), row.get::<_, i64>(3))
                    {
                        found.insert(uid, Stored { local_id: local_id.unsigned_abs(), remote_id, modified });
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Whether `property` is a key or a sending preference of an address.
fn keyish(property: &Property) -> bool {
    property.name == "KEY" || property.name.starts_with("X-PM-")
}

/// What says nothing of the card for the bond: its UID, its writer, its time, its groups (set by name with the labels'
/// calls).
const UNCOUNTED: [&str; 5] = ["UID", "PRODID", "REV", "VERSION", "CATEGORIES"];

/// A key of what the bond writes for a card: its properties, each as written, sorted, less the uncounted, and less its
/// keys and sending preferences unless they are copied (`with_keys`), so a card read back from Proton's split cards
/// has the key of what was sent.
pub(super) fn key_of(properties: &[Property], with_keys: bool) -> String {
    let mut lines: Vec<String> = properties
        .iter()
        .filter(|property| !UNCOUNTED.contains(&property.name.as_str()) && (with_keys || !keyish(property)))
        .map(|property| {
            let mut line = String::new();
            if let Some(group) = &property.group {
                line.push_str(&group.to_ascii_uppercase());
                line.push('.');
            }
            line.push_str(&property.name);
            for param in &property.params {
                line.push(';');
                line.push_str(param);
            }
            line.push(':');
            line.push_str(property.value.trim_end());
            line
        })
        .collect();
    lines.sort();
    hex::encode(Sha256::digest(lines.join("\n").as_bytes()))
}

/// The address an EMAIL property holds, folded.
fn address(property: &Property) -> String {
    property.unescaped().trim().to_lowercase()
}

/// The copy to write of an original's card `main`, as the UID `uid`: every property but those [`UNCOUNTED`] says
/// nothing of, and the keys and sending preferences only when they are copied (`copy_keys`). Without them, the copy
/// keeps the follower's own from `old` (the copy as it is now) for each address the original still has, moved to that
/// address's group, so Cera never sets them unasked.
pub(super) fn copy_of(main: &[Property], uid: &str, copy_keys: bool, old: Option<&[Property]>) -> Vec<Property> {
    let mut out = vec![Property::text(None, "UID", uid)];
    out.extend(
        main.iter()
            .filter(|property| !UNCOUNTED.contains(&property.name.as_str()) && (copy_keys || !keyish(property)))
            .cloned(),
    );
    if copy_keys {
        return out;
    }
    let Some(old) = old else { return out };
    let group_of = |properties: &[Property], wanted: &str| {
        properties.iter().find(|property| property.name == "EMAIL" && address(property) == wanted).and_then(|property| property.group.clone())
    };
    let mut kept = Vec::new();
    for property in old.iter().filter(|property| keyish(property)) {
        let Some(group) = &property.group else { continue };
        let Some(email) = old.iter().find(|email| email.name == "EMAIL" && email.group.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(group))) else {
            continue;
        };
        if let Some(to) = group_of(&out, &address(email)) {
            kept.push(Property { group: Some(to), ..property.clone() });
        }
    }
    out.extend(kept);
    out
}

/// What a contact brought from a follower carries into the main account: its card less its UID, its writer, its groups
/// and, unless keys are copied, its keys and sending preferences.
fn brought_of(own: &[Property], copy_keys: bool) -> Vec<Property> {
    own.iter().filter(|property| !UNCOUNTED.contains(&property.name.as_str()) && (copy_keys || !keyish(property))).cloned().collect()
}

impl OpenAccount {
    /// The contact `id`'s properties from the store, its cards fetched first (one request, `asked` counted) only when
    /// the store has none.
    pub(super) async fn bond_card(&self, id: u64, asked: &mut usize) -> Result<Vec<Property>, String> {
        if !self.has_cards(id).await && !self.known_offline() {
            let mut tether = self.context().user_stash().connection();
            *asked += 1;
            Contact::sync_with_card(LocalContactId::from(id), self.context().session(), &mut tether).await.map_err(|error| format!("{error:#}"))?;
        }
        self.card_properties(id).await
    }

    /// One request: each card of `cards` made, or put in place of the contact with its UID (`Overwrite`), each kept in
    /// the store from Proton's answer. For each card, in order: Proton's ID and `ModifyTime` of it, or why Proton
    /// refused it. `labels` has Proton set the groups the cards' CATEGORIES name (a restore).
    pub(super) async fn overwrite(&self, cards: &[Vec<Property>], labels: bool, asked: &mut usize) -> Result<Vec<Result<(String, i64), String>>, MailError> {
        self.needs_the_line()?;
        let mut contacts = Vec::new();
        let mut sent = Vec::new();
        for properties in cards {
            let sealed = Value::Array(self.sealed(properties).await?);
            contacts.push(json!({ "Cards": sealed }));
            sent.push(sealed);
        }
        let request = HttpReq::new(Method::POST, "/contacts/v4/contacts")
            .body_json(json!({ "Contacts": contacts, "Overwrite": 1, "Labels": u8::from(labels) }))
            .map_err(sdk)?;
        *asked += 1;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let mut out: Vec<Result<(String, i64), String>> = vec![Err("Proton did not answer for it".to_owned()); cards.len()];
        let mut made = Vec::new();
        for item in answer["Responses"].as_array().into_iter().flatten() {
            let Some(at) = item["Index"].as_u64().and_then(|at| usize::try_from(at).ok()).filter(|at| *at < cards.len()) else { continue };
            let response = &item["Response"];
            let code = response["Code"].as_u64().unwrap_or_default();
            let contact = &response["Contact"];
            match contact["ID"].as_str() {
                Some(remote) if code == 1000 => {
                    out[at] = Ok((remote.to_owned(), contact["ModifyTime"].as_i64().unwrap_or(-1)));
                    made.push((contact.clone(), sent[at].clone()));
                }
                _ => {
                    out[at] = Err(match response["Error"].as_str() {
                        Some(error) if !error.is_empty() => error.to_owned(),
                        _ => Problem::Refused { code: u32::try_from(code).unwrap_or_default(), message: String::new() }.to_string(),
                    });
                }
            }
        }
        let mut imported = Imported::default();
        self.keep_made(made, &mut imported).await?;
        *asked += imported.asked;
        Ok(out)
    }

    /// One request: the contacts `ids` deleted, here at once and at Proton through the SDK's queue, waited for a while.
    pub(super) async fn bond_delete(&self, ids: &[u64], asked: &mut usize) -> Result<(), MailError> {
        if ids.is_empty() {
            return Ok(());
        }
        self.needs_the_line()?;
        *asked += 1;
        match self.delete_contacts(ids).await?.done(Duration::from_secs(30)).await {
            // Still on its way: the store has it marked, and the queue sends it.
            Ok(()) | Err(MailError::Timeout(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// The local ID of the contact Proton keeps as `remote`, when the store has it.
    pub(super) async fn local_of(&self, remote: &str) -> Option<u64> {
        let tether = self.context().user_stash().connection();
        tether
            .query_value_opt::<i64>("SELECT local_id AS value FROM contacts WHERE deleted = 0 AND remote_id = ?", params![remote.to_owned()])
            .await
            .ok()
            .flatten()
            .map(i64::unsigned_abs)
    }
}

/// Makes `follower` a follower of `main` (Copy Contacts To turned on, once the person confirmed the preview), with
/// `own` for its own contacts. Nothing is asked of Proton: it is noted in the follower's store, and [`run`] does the
/// rest. `backups` must hold a whole backup of each account made in the last hour ([`super::back_up`]). Its own
/// contacts are those it holds now that are not Cera's copies of `main` (copies found from an earlier bond, after a
/// reinstall, are copies again).
pub async fn join(main: &OpenAccount, main_label: &str, follower: &OpenAccount, follower_label: &str, own: OwnContacts, backups: &[BackupFile], options: &Options) -> Result<(), MailError> {
    if main.user_id == follower.user_id {
        return Err(Refusal::SameAccount.into());
    }
    if main.bond_state().await?.is_some() {
        return Err(Refusal::MainFollows(main_label.to_owned()).into());
    }
    if let Some(state) = follower.bond_state().await? {
        let whom = if state.main == main.user_id { main_label.to_owned() } else { "another account".to_owned() };
        return Err(Refusal::AlreadyFollowing(follower_label.to_owned(), whom).into());
    }
    let hour_ago = jiff::Timestamp::now().as_second() - 3600;
    for (account, label) in [(main, main_label), (follower, follower_label)] {
        let backed_up = backups.iter().any(|backup| backup.user_id.as_deref() == Some(account.user_id.as_str()) && backup.whole && backup.made >= hour_ago && backup.path.exists());
        if !backed_up {
            return Err(Refusal::NoBackup(label.to_owned()).into());
        }
    }
    let mark = main_mark(&main.user_id);
    let held: Vec<Own> = listed(follower)
        .await?
        .into_iter()
        .filter(|contact| !contact.uid.starts_with(&mark) && options.passes(&contact.name))
        .map(|contact| Own { remote_id: contact.remote_id, name: contact.name, state: "waiting".to_owned(), why: None })
        .collect();
    let phase = if own == OwnContacts::BringIntoMain && !held.is_empty() { Phase::Bringing } else { Phase::Copying };
    follower.set_bond_state(None).await?;
    follower.note_own(&held).await?;
    follower.set_bond_state(Some(&State { main: main.user_id.clone(), phase, own, copy_keys: options.copy_keys, only: options.only.clone() })).await
}

/// Does what is due for `follower`, which follows `main`, and says when to come back ([`Ran::next`]): as the top of
/// this module says. A run stopped part way (offline, a quit) leaves both accounts and the record consistent, and the
/// next goes on from there.
pub async fn run(main: &OpenAccount, follower: &OpenAccount, options: &Options) -> Result<Ran, MailError> {
    let mut ran = Ran::default();
    let Some(mut state) = follower.bond_state().await? else { return Err(Refusal::NotAFollower.into()) };
    if state.main != main.user_id {
        return Err(Refusal::FollowsAnother.into());
    }
    let options = &options.limited_by(state.only.as_deref());
    if state.copy_keys != options.copy_keys {
        // Copy Encryption Keys Too turned on or off: every copy is written again, at the first copy's pace.
        let stale: Vec<Link> = follower.bond_links().await?.into_values().map(|link| Link { main_modified: -1, ..link }).collect();
        follower.note_links(&stale, &[]).await?;
        state.copy_keys = options.copy_keys;
        follower.set_bond_state(Some(&state)).await?;
    }
    ran.phase = Some(state.phase);
    let outcome = match state.phase {
        Phase::Bringing => bring(main, follower, &mut state, options, &mut ran).await,
        Phase::Copying | Phase::Following => copy(main, follower, &mut state, options, &mut ran).await,
        Phase::Finishing => finish(follower, &mut state, &mut ran).await,
    };
    if let Err(error) = outcome {
        ran.stopped = Some(crate::contacts::why_stopped(&error));
        // Come back at the pace's gap: the line may be back by then.
        ran.next = Some(options.first_gap);
    }
    ran.phase = Some(state.phase);
    Ok(ran)
}

async fn set_phase(follower: &OpenAccount, state: &mut State, phase: Phase) -> Result<(), MailError> {
    state.phase = phase;
    follower.set_bond_state(Some(state)).await
}

/// One batch of the follower's own contacts brought into the main account: each matched by address to one there is
/// merged into it (and written only when that adds something), each other made there with a UID of its own; then come
/// back at the pace's gap. None left: on to the copy.
async fn bring(main: &OpenAccount, follower: &OpenAccount, state: &mut State, options: &Options, ran: &mut Ran) -> Result<(), MailError> {
    let mut own = follower.bond_own().await?;
    let waiting: Vec<usize> = own.iter().enumerate().filter(|(_, own)| own.state == "waiting").map(|(at, _)| at).collect();
    if waiting.is_empty() {
        set_phase(follower, state, Phase::Copying).await?;
        return copy(main, follower, state, options, ran).await;
    }
    let mains = listed(main).await?;
    let by_address: HashMap<String, &Original> =
        mains.iter().rev().flat_map(|original| original.emails.iter().map(move |email| (email.trim().to_lowercase(), original))).collect();
    let mut cards: Vec<Vec<Property>> = Vec::new();
    let mut written: Vec<(usize, &'static str)> = Vec::new();
    let mut merged_into: HashSet<u64> = HashSet::new();
    let mut noted: Vec<Own> = Vec::new();
    for at in waiting {
        if cards.len() >= FIRST_COPY_BATCH {
            break;
        }
        let row = own[at].clone();
        let Some(local) = follower.local_of(&row.remote_id).await else {
            noted.push(Own { state: "deleted".to_owned(), ..row });
            continue;
        };
        let card = match follower.bond_card(local, &mut ran.asked_follower).await {
            Ok(card) => card,
            Err(why) => {
                ran.skipped.push((row.name.clone(), why.clone()));
                noted.push(Own { state: "refused".to_owned(), why: Some(why), ..row });
                continue;
            }
        };
        let theirs = brought_of(&card, options.copy_keys);
        let emails: Vec<String> = card.iter().filter(|property| property.name == "EMAIL").map(address).collect();
        match emails.iter().find_map(|email| by_address.get(email)) {
            Some(original) => {
                // Two of the follower's own matching one contact: the second waits for the next batch, merged into what the
                // first left.
                if !merged_into.insert(original.local_id) {
                    continue;
                }
                let mine = match main.bond_card(original.local_id, &mut ran.asked_main).await {
                    Ok(card) => card,
                    Err(why) => {
                        ran.skipped.push((row.name.clone(), why.clone()));
                        noted.push(Own { state: "refused".to_owned(), why: Some(why), ..row });
                        continue;
                    }
                };
                let merged = merge_cards(&[mine.clone(), theirs]);
                if key_of(&merged, true) == key_of(&mine, true) {
                    noted.push(Own { state: "matched".to_owned(), ..row });
                } else {
                    cards.push(merged);
                    written.push((at, "merged"));
                }
            }
            None => {
                let mut properties = vec![Property::text(None, "UID", &brought_uid(&follower.user_id, &row.remote_id))];
                properties.extend(theirs);
                cards.push(properties);
                written.push((at, "brought"));
            }
        }
    }
    follower.note_own(&noted).await?;
    if !cards.is_empty() {
        let answers = main.overwrite(&cards, false, &mut ran.asked_main).await?;
        let mut done = Vec::new();
        for ((at, kind), answer) in written.into_iter().zip(answers) {
            let row = own[at].clone();
            match answer {
                Ok(_) => {
                    ran.brought += 1;
                    done.push(Own { state: kind.to_owned(), ..row });
                }
                Err(why) => {
                    ran.skipped.push((row.name.clone(), format!("Proton refused it: {why}")));
                    done.push(Own { state: "refused".to_owned(), why: Some(why), ..row });
                }
            }
        }
        follower.note_own(&done).await?;
    }
    own = follower.bond_own().await?;
    if own.iter().any(|own| own.state == "waiting") {
        ran.next = Some(options.first_gap);
    } else {
        set_phase(follower, state, Phase::Copying).await?;
        ran.next = Some(options.first_gap);
    }
    Ok(())
}

/// A copy to write.
struct Write {
    original: Original,
    copy: Option<Stored>,
    link: Option<Link>,
}

/// The copy's card as the follower's store has it, for a comparison: none when it cannot be read whole.
async fn copy_card(follower: &OpenAccount, copy: &Stored) -> Option<Vec<Property>> {
    follower.card_properties(copy.local_id).await.ok()
}

/// The copies to write, and what is noted with no request: as the top of this module says.
async fn plan(main: &OpenAccount, follower: &OpenAccount, state: &State, options: &Options, ran: &mut Ran) -> Result<(Vec<Write>, Vec<(String, u64)>), MailError> {
    let originals = originals(main, options).await?;
    let everyone: HashSet<String> = listed(main).await?.into_iter().map(|original| original.remote_id).collect();
    let links = follower.bond_links().await?;
    let copies = copies(follower, &state.main).await?;
    let mut writes = Vec::new();
    let mut noted = Vec::new();
    for original in originals {
        let uid = copy_uid(&state.main, &original.remote_id);
        let copy = copies.get(&uid).cloned();
        let link = links.get(&original.remote_id).cloned();
        let changed = link.as_ref().is_none_or(|link| link.main_modified != original.modified || link.main_modified < 0);
        match (link, copy) {
            (None, None) => writes.push(Write { original, copy: None, link: None }),
            // Found again with no link (a reinstall, a record lost): linked with no request when it holds what would be
            // written.
            (None, Some(copy)) => {
                let wanted = match main.card_properties(original.local_id).await {
                    Ok(card) => card,
                    Err(_) => {
                        writes.push(Write { original, copy: Some(copy), link: None });
                        continue;
                    }
                };
                let old = copy_card(follower, &copy).await;
                let written = copy_of(&wanted, &uid, options.copy_keys, old.as_deref());
                if old.as_deref().is_some_and(|old| key_of(old, options.copy_keys) == key_of(&written, options.copy_keys)) {
                    noted.push(Link {
                        original: original.remote_id.clone(),
                        copy_uid: uid,
                        name: original.name.clone(),
                        main_modified: original.modified,
                        copy_modified: copy.modified,
                        written_key: key_of(&written, options.copy_keys),
                        outside: None,
                        refused: None,
                    });
                } else {
                    writes.push(Write { original, copy: Some(copy), link: None });
                }
            }
            (Some(link), _) if link.refused.is_some() && !changed => {
                ran.skipped.push((link.name.clone(), format!("Proton refused it: {}", link.refused.clone().unwrap_or_default())));
            }
            // Deleted in the follower outside Cera: made again at that person's next change.
            (Some(link), None) => {
                if changed {
                    writes.push(Write { original, copy: None, link: Some(link) });
                } else if link.outside.as_deref() != Some("deleted") {
                    noted.push(Link { outside: Some("deleted".to_owned()), ..link });
                }
            }
            (Some(link), Some(copy)) => {
                let mut link = link;
                let mut note = false;
                if copy.modified != link.copy_modified {
                    // Proton's copy moved on since the write: changed outside Cera, unless it holds what was written.
                    match copy_card(follower, &copy).await {
                        Some(card) if key_of(&card, state.copy_keys) == link.written_key => link.copy_modified = copy.modified,
                        Some(_) => {
                            link.copy_modified = copy.modified;
                            link.outside = Some("changed".to_owned());
                        }
                        None => {}
                    }
                    note = true;
                }
                if changed {
                    writes.push(Write { original, copy: Some(copy), link: Some(link) });
                } else if note {
                    noted.push(link);
                }
            }
        }
    }
    follower.note_links(&noted, &[]).await?;
    // A link whose original the main account no longer has: its copy is deleted.
    let deletions: Vec<(String, u64)> = links
        .values()
        .filter(|link| !everyone.contains(&link.original))
        .map(|link| (link.original.clone(), copies.get(&link.copy_uid).map_or(0, |copy| copy.local_id)))
        .collect();
    Ok((writes, deletions))
}

/// The first copy, a batch at a time, or the changes since the last run: as the top of this module says.
async fn copy(main: &OpenAccount, follower: &OpenAccount, state: &mut State, options: &Options, ran: &mut Ran) -> Result<(), MailError> {
    let (writes, deletions) = plan(main, follower, state, options, ran).await?;
    let many = state.phase == Phase::Copying || writes.len() > FIRST_COPY_BATCH;
    let mut done = 0;
    let mut requests = 0usize;
    for chunk in writes.chunks(FIRST_COPY_BATCH) {
        if requests > 0 {
            tokio::time::sleep(options.change_gap).await;
        }
        write_batch(main, follower, state, options, chunk, ran).await?;
        requests += 1;
        done += chunk.len();
        if many {
            break;
        }
    }
    if !deletions.is_empty() && (!many || done == writes.len()) {
        if requests > 0 {
            tokio::time::sleep(options.change_gap).await;
        }
        let ids: Vec<u64> = deletions.iter().map(|(_, id)| *id).filter(|id| *id != 0).collect();
        follower.bond_delete(&ids, &mut ran.asked_follower).await?;
        ran.deleted += ids.len();
        let forgotten: Vec<String> = deletions.into_iter().map(|(original, _)| original).collect();
        follower.note_links(&[], &forgotten).await?;
    }
    if done == writes.len() {
        ran.regrouped += super::groups::regroup(main, follower, state, options, &mut ran.asked_follower).await?;
    }
    let through = done == writes.len();
    if state.phase == Phase::Copying && through {
        set_phase(follower, state, Phase::Finishing).await?;
        // Nothing of its own to delete: in step now, with no request to pace.
        if own_to_delete(follower, state).await?.is_empty() {
            return finish(follower, state, ran).await;
        }
    }
    if state.phase == Phase::Following && through && options.outside != Outside::Ask {
        let added = super::outside::added_outside(main, follower, options).await?;
        if !added.is_empty() {
            let ids: Vec<u64> = added.iter().map(|contact| contact.id).collect();
            let label = "added outside Cera";
            let acted = match options.outside {
                Outside::MoveToMain => super::outside::move_to_main(main, follower, &ids, options).await?,
                _ => super::outside::delete_outside(follower, label, &ids).await?,
            };
            ran.brought += acted.brought;
            ran.deleted += acted.deleted;
            ran.asked_main += acted.asked_main;
            ran.asked_follower += acted.asked_follower;
            ran.skipped.extend(acted.skipped);
        }
    }
    ran.next = (!through || state.phase == Phase::Finishing).then_some(options.first_gap);
    Ok(())
}

/// One request of copies: `chunk` made or put in place, each noted.
async fn write_batch(main: &OpenAccount, follower: &OpenAccount, state: &State, options: &Options, chunk: &[Write], ran: &mut Ran) -> Result<(), MailError> {
    let mut cards = Vec::new();
    let mut going: Vec<&Write> = Vec::new();
    for write in chunk {
        let card = match main.bond_card(write.original.local_id, &mut ran.asked_main).await {
            Ok(card) => card,
            Err(why) => {
                ran.skipped.push((write.original.name.clone(), why));
                continue;
            }
        };
        let old = match &write.copy {
            Some(copy) => copy_card(follower, copy).await,
            None => None,
        };
        let uid = copy_uid(&state.main, &write.original.remote_id);
        cards.push(copy_of(&card, &uid, options.copy_keys, old.as_deref()));
        going.push(write);
    }
    if cards.is_empty() {
        return Ok(());
    }
    let answers = follower.overwrite(&cards, false, &mut ran.asked_follower).await?;
    let mut noted = Vec::new();
    for ((write, card), answer) in going.into_iter().zip(&cards).zip(answers) {
        let link = Link {
            original: write.original.remote_id.clone(),
            copy_uid: copy_uid(&state.main, &write.original.remote_id),
            name: write.original.name.clone(),
            main_modified: write.original.modified,
            copy_modified: -1,
            written_key: key_of(card, options.copy_keys),
            outside: None,
            refused: None,
        };
        match answer {
            Ok((_, modified)) => {
                ran.written += 1;
                noted.push(Link { copy_modified: modified, ..link });
            }
            Err(why) => {
                ran.skipped.push((write.original.name.clone(), format!("Proton refused it: {why}")));
                // What was in step before stays as it was, so the copy is not taken for one changed outside Cera.
                let previous = write.link.clone().unwrap_or(Link { written_key: String::new(), ..link.clone() });
                noted.push(Link { refused: Some(why), main_modified: write.original.modified, ..previous });
            }
        }
    }
    follower.note_links(&noted, &[])
        .await
}

/// The follower's own contacts to delete once the copy is through, each with its local ID: each brought in or matched,
/// or every one when the person chose to delete them, that the store still has.
async fn own_to_delete(follower: &OpenAccount, state: &State) -> Result<Vec<(Own, u64)>, MailError> {
    let mut going = Vec::new();
    for row in follower.bond_own().await? {
        let due = match state.own {
            OwnContacts::Delete => row.state != "deleted",
            OwnContacts::BringIntoMain => matches!(row.state.as_str(), "brought" | "merged" | "matched"),
        };
        if due && let Some(local) = follower.local_of(&row.remote_id).await {
            going.push((row, local));
        }
    }
    Ok(going)
}

/// The copy is through: the follower's own contacts from before the bond are deleted, in one request (each brought in
/// or matched, or every one when the person chose to delete them; one Proton refused to bring in stays). Then it
/// follows.
async fn finish(follower: &OpenAccount, state: &mut State, ran: &mut Ran) -> Result<(), MailError> {
    let going = own_to_delete(follower, state).await?;
    let ids: Vec<u64> = going.iter().map(|(_, id)| *id).collect();
    follower.bond_delete(&ids, &mut ran.asked_follower).await?;
    ran.deleted += ids.len();
    let deleted: Vec<Own> = going.into_iter().map(|(row, _)| Own { state: "deleted".to_owned(), ..row }).collect();
    follower.note_own(&deleted).await?;
    set_phase(follower, state, Phase::Following).await?;
    ran.next = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::vcard;

    fn card(text: &str) -> Vec<Property> {
        vcard::parse(text)
    }

    #[test]
    fn a_copy_carries_the_ordinary_details_and_the_followers_own_keys_unless_keys_are_copied() {
        let main = card(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nPRODID:-//Proton//\r\nUID:proton-web-anna\r\nFN:Anna Berg\r\nITEM1.EMAIL;PREF=1:anna@example.com\r\n\
             ITEM1.KEY;PREF=1:data:application/pgp-keys;base64,main\r\nITEM1.X-PM-ENCRYPT:true\r\nITEM1.CATEGORIES:Friends\r\nTEL:+45 1\r\nEND:VCARD\r\n",
        );
        let old = card(
            "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:cera-copy-x-y\r\nFN:Anna Berg\r\nITEM7.EMAIL;PREF=1:Anna@Example.com\r\n\
             ITEM7.KEY;PREF=1:data:application/pgp-keys;base64,follower\r\nITEM7.X-PM-SIGN:true\r\nEND:VCARD\r\n",
        );
        let written = vcard::write(&copy_of(&main, "cera-copy-x-y", false, Some(&old)));
        assert!(written.contains("UID:cera-copy-x-y") && !written.contains("proton-web-anna"), "{written}");
        assert!(written.contains("TEL:+45 1") && written.contains("ITEM1.EMAIL;PREF=1:anna@example.com"), "{written}");
        assert!(!written.contains("base64,main") && !written.contains("X-PM-ENCRYPT") && !written.contains("CATEGORIES"), "{written}");
        assert!(written.contains("ITEM1.KEY;PREF=1:data:application/pgp-keys;base64,follower"), "the follower's own key, at its address: {written}");
        assert!(written.contains("ITEM1.X-PM-SIGN:true"), "{written}");
        assert!(!written.contains("PRODID"), "{written}");

        let with_keys = vcard::write(&copy_of(&main, "cera-copy-x-y", true, Some(&old)));
        assert!(with_keys.contains("base64,main") && with_keys.contains("ITEM1.X-PM-ENCRYPT:true"), "{with_keys}");
        assert!(!with_keys.contains("base64,follower"), "{with_keys}");
    }

    #[test]
    fn the_key_says_whether_a_copy_holds_what_was_written_whatever_its_order_and_groups() {
        let written = copy_of(&card("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada\r\nITEM1.EMAIL:ada@example.com\r\nTEL:+44 1\r\nEND:VCARD\r\n"), "u", false, None);
        let mut back = written.clone();
        back.reverse();
        back.push(Property::text(Some("ITEM1".to_owned()), "X-PM-ENCRYPT", "true"));
        back.push(Property::text(None, "CATEGORIES", "Friends"));
        assert_eq!(key_of(&back, false), key_of(&written, false), "keys, groups and order say nothing");
        assert_ne!(key_of(&back, true), key_of(&written, true), "but keys count when they are copied");
        back.push(Property::text(None, "NOTE", "changed in the web app"));
        assert_ne!(key_of(&back, false), key_of(&written, false));
    }

    #[test]
    fn the_contacts_last_written_to_go_first_then_by_name() {
        let original = |name: &str, local_id| Original { local_id, remote_id: String::new(), uid: String::new(), name: name.to_owned(), modified: 0, emails: Vec::new() };
        let order = nearest_first(vec![(original("bo", 1), 0), (original("Ann", 2), 0), (original("Cy", 3), 900), (original("Di", 4), 100)]);
        assert_eq!(order.iter().map(|original| original.name.as_str()).collect::<Vec<_>>(), ["Cy", "Di", "Ann", "bo"]);
    }

    #[test]
    fn a_contact_brought_in_leaves_its_uid_groups_and_keys_behind() {
        let own = card("BEGIN:VCARD\r\nVERSION:4.0\r\nUID:theirs\r\nFN:Bo\r\nITEM1.EMAIL:bo@example.com\r\nITEM1.X-PM-ENCRYPT:true\r\nCATEGORIES:Work\r\nEND:VCARD\r\n");
        let names: Vec<String> = brought_of(&own, false).into_iter().map(|property| property.name).collect();
        assert_eq!(names, ["FN", "EMAIL"]);
        assert_eq!(brought_of(&own, true).len(), 3);
    }
}
