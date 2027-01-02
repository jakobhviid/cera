//! Contacts into Proton from the system's own address books (ROADMAP.md, 5E; ARCHITECTURE.md, "The system's calendars
//! and contacts"; DESIGN.md, "Contacts from the system"): one way, the system's address book the truth for what it
//! holds, opt-in per address book, into one account. The platform reads the book (Evolution Data Server on GNOME,
//! `cera_linux::eds_contacts`) and hands its cards here; this decides what Proton is asked, and asks it.
//!
//! **Cera's mark.** A contact the sync makes in Proton has the UID `cera-system-<book>-<contact>`, two tags of the
//! book's and the system contact's IDs that say nothing of either. It is made and changed by `POST contacts/v4/contacts`
//! with `Overwrite`, ten to a request as the web app imports (2C's import, `transfer.rs`), so Proton puts a card in
//! place of the one with the same UID: a contact made by a run that was stopped before it could note it (a quit, a
//! crash) is put in place of on the next run, never made twice. Only a contact carrying the book's mark is ever
//! changed or deleted; a contact Proton has that the system never had is never touched.
//!
//! **What was last in step** is kept in the account's own store (`cera_contacts_from_system`): for each system contact
//! its Proton UID and ID, a key of the system's card as last written, a key of what was written, and Proton's
//! `ModifyTime` of it. A run compares, asking Proton nothing, and asks only for what changed: a second run with
//! nothing changed asks nothing.
//!
//! **The guards.** An address book that shows no contacts stops the run, and nothing in Proton is deleted. More than
//! [`LARGE_DELETION`] deletions at once wait for the person, who is asked; every deletion is backed up first, a `.vcf` of
//! the contacts that go written from the store into the data folder's `system-contacts/backups`, and a contact whose
//! card the store cannot give whole is not deleted. A contact changed in Proton since the sync wrote it (or deleted
//! there) is a conflict: shown, kept as Proton has it, and never written over in silence, until the person takes the
//! system's or Proton's. A card Proton refuses is noted with why, and asked again only once the system's card changes.
//! Should the record be lost, the next run only adds: a contact with the book's mark in Proton that matches the
//! system's is noted again with no request, one that differs is a conflict, and nothing is deleted.
//!
//! **Kept of Proton's own.** A change keeps what only Proton has for the contact: its groups (`CATEGORIES`), an
//! address's pinned key and its sending preferences (`KEY`, `X-PM-*`), with the address, by 4B's merge rules
//! (`merge::merge_cards`). The system's own groups, keys and Evolution's private fields are not taken.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::params;
use mail_stash::stash::{StashError, Tether};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::merge::merge_cards;
use super::transfer::{IMPORT_BATCH, IMPORT_GAP, Imported, prepared};
use super::vcard::{self, Property};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// Deletions a run makes without asking: more at once wait for the person ("deleting more than a few items asks
/// first", ARCHITECTURE.md).
pub const LARGE_DELETION: usize = 5;

/// The time between two of a sync's requests, as an import's.
pub const SYNC_GAP: Duration = IMPORT_GAP;

/// The start of every UID the sync gives a contact in Proton.
pub const MARK: &str = "cera-system-";

/// The folder, in Cera's data folder, where the backups of deletions are written.
pub const BACKUPS: &str = "system-contacts/backups";

/// How long a deletion is waited for before the run goes on (it stays in the SDK's queue).
const DELETION_WAIT: Duration = Duration::from_secs(30);

/// One contact of a system address book: its ID there, and its card as the system gives it (vCard 3.0 or 4.0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemCard {
    pub uid: String,
    pub vcard: String,
}

impl SystemCard {
    /// The card `vcard` as the system gives it, by the UID it carries; none for a card with no UID, which the system
    /// cannot name again on the next run.
    pub fn from_vcard(vcard: String) -> Option<Self> {
        let raw = vcard::cards(&vcard).into_iter().next()?;
        let uid = raw.properties.iter().find(|property| property.name == "UID")?.unescaped().trim().to_owned();
        (!uid.is_empty()).then_some(Self { uid, vcard })
    }

    /// The card with a `PHOTO` kept as a file on this computer (Evolution Data Server keeps a local book's pictures so)
    /// written as the picture, for the sync to send it: `jpeg` gives the JPEG of the file at a path, at most 180
    /// pixels a side as the web app makes one (the platform's image code, `contacts::photo`), or none for a file it
    /// cannot read or make, whose line the sync then leaves out as before.
    #[must_use]
    pub fn with_photo_files(self, jpeg: &dyn Fn(&Path) -> Option<Vec<u8>>) -> Self {
        Self { vcard: vcard::with_photo_files(&self.vcard, jpeg), ..self }
    }
}

/// An address book of this computer's the person chose to sync into the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenBook {
    /// The system's ID of the book (EDS's source UID).
    pub id: String,
    /// Its name as last seen, for Preferences to say while the system is not there.
    pub name: String,
    /// When a run last finished, in seconds since 1970.
    pub synced_at: Option<i64>,
    /// How many of the book's contacts are in step in Proton.
    pub in_step: usize,
}

/// Why a contact is held back as a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    /// Changed in Proton since the sync wrote it (or, after the record was lost, different there).
    EditedInProton,
    /// Deleted in Proton, still in the system's address book.
    DeletedInProton,
    /// Deleted in the system's address book, changed in Proton since.
    DeletedInSystem,
}

impl ConflictKind {
    /// What a window says of it.
    pub fn words(self) -> &'static str {
        match self {
            Self::EditedInProton => "Changed in Proton since it was copied",
            Self::DeletedInProton => "Deleted in Proton, still in this address book",
            Self::DeletedInSystem => "Deleted from this address book, changed in Proton since",
        }
    }
}

/// A contact the sync holds back until the person chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub system_uid: String,
    pub name: String,
    pub kind: ConflictKind,
    /// The key of the system's card now (empty when it is gone from the system).
    system_key: String,
    /// The key of Proton's card now (empty when it is gone from Proton), and its `ModifyTime`.
    proton_key: String,
    proton_modified: i64,
}

/// Which side a conflict takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The system's: the next run writes it to Proton (or deletes Proton's copy, backed up first).
    System,
    /// Proton's: kept as it is; the system's card is written again only once it changes there.
    Proton,
}

/// Why a run stopped before it was through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The book is not chosen for the account.
    NotChosen,
    /// The book shows no contacts: nothing in Proton was deleted.
    Empty,
    /// The book could not be read (the system's store not there, the book removed), in words.
    Unreadable(String),
    /// Proton could not be asked (offline, the request guard, a refusal), in words.
    Proton(String),
}

impl Stop {
    pub fn words(&self) -> String {
        match self {
            Self::NotChosen => "This address book is not synced into this account".to_owned(),
            Self::Empty => "The address book shows no contacts, so nothing was changed in Proton".to_owned(),
            Self::Unreadable(why) => format!("The address book could not be read: {why}"),
            Self::Proton(why) => format!("Stopped: {why}. The rest is synced next time"),
        }
    }
}

/// What a run did, and what it holds back.
#[derive(Debug, Default)]
pub struct Synced {
    pub made: usize,
    pub changed: usize,
    pub deleted: usize,
    /// Contacts in step already, nothing asked for them.
    pub unchanged: usize,
    /// Cards not synced, by name, with why (one the system gives that cannot be a contact, one Proton refused).
    pub skipped: Vec<(String, String)>,
    pub conflicts: Vec<Conflict>,
    /// Deletions waiting for the person (more than [`LARGE_DELETION`]): the system's IDs and names.
    pub held: Vec<(String, String)>,
    pub stopped: Option<Stop>,
    /// The backup written of what was deleted.
    pub backup: Option<PathBuf>,
    /// Requests made of Proton.
    pub asked: usize,
}

impl Synced {
    /// One line for Preferences: what was done, or why not.
    pub fn line(&self) -> String {
        if let Some(stop) = &self.stopped {
            return stop.words();
        }
        let count = |n: usize| if n == 1 { "1 contact".to_owned() } else { format!("{n} contacts") };
        let mut parts = Vec::new();
        if self.made > 0 {
            parts.push(format!("{} added", count(self.made)));
        }
        if self.changed > 0 {
            parts.push(format!("{} changed", count(self.changed)));
        }
        if self.deleted > 0 {
            parts.push(format!("{} deleted", count(self.deleted)));
        }
        if parts.is_empty() {
            format!("In step: {}", count(self.unchanged))
        } else {
            parts.join(", ")
        }
    }
}

/// A tag of `text` that says nothing of it: the first 16 hex digits of its SHA-256.
pub(super) fn tag(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))[..16].to_owned()
}

/// The UID in Proton of the system contact `uid` of the book `book`.
pub fn proton_uid(book: &str, uid: &str) -> String {
    format!("{}{}", book_mark(book), tag(uid))
}

/// The start of the UIDs of the book `book`'s contacts in Proton.
fn book_mark(book: &str) -> String {
    format!("{MARK}{}-", tag(book))
}

/// What only Proton has for a contact: its groups, an address's pinned key and its sending preferences.
pub(super) fn protons_own(property: &Property) -> bool {
    property.name == "CATEGORIES" || property.name == "KEY" || property.name.starts_with("X-PM-")
}

/// What says nothing of the contact itself.
const UNCOUNTED: [&str; 4] = ["UID", "PRODID", "REV", "VERSION"];

/// A key of a contact's content: its properties less Proton's own and the uncounted, each as written, sorted, so a card
/// read back from Proton's split cards has the key of what was sent.
fn key_of(properties: &[Property]) -> String {
    let mut lines: Vec<String> = properties
        .iter()
        .filter(|property| !protons_own(property) && !UNCOUNTED.contains(&property.name.as_str()))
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

/// A system card made ready for Proton: named, its addresses grouped, as an import reads one, less what is not the
/// system's to say in Proton (groups, keys, Evolution's own fields, a picture kept as a file on this computer).
fn system_card(text: &str) -> Result<(String, Vec<Property>), String> {
    let raw = vcard::cards(text).into_iter().next().ok_or_else(|| "it is not a vCard".to_owned())?;
    let card = prepared(raw)?;
    let properties = card
        .properties
        .into_iter()
        .filter(|property| {
            !protons_own(property)
                && property.name != "REV"
                && !property.name.starts_with("X-EVOLUTION-")
                && !(property.name == "PHOTO" && property.value.trim_start().to_ascii_lowercase().starts_with("file:"))
        })
        .collect();
    Ok((card.name, properties))
}

/// What the sync writes for a contact: its UID, the system's card, and what Proton's copy `old` has of its own, kept
/// with the addresses the system's card still has.
pub(super) fn to_write(uid: &str, system: &[Property], old: Option<&[Property]>) -> Vec<Property> {
    let mut first = vec![Property::text(None, "UID", uid)];
    first.extend(system.iter().cloned());
    let Some(old) = old else { return first };
    let addresses: HashSet<String> =
        system.iter().filter(|property| property.name == "EMAIL").map(|property| property.unescaped().trim().to_lowercase()).collect();
    let groups: HashSet<String> = old
        .iter()
        .filter(|property| property.name == "EMAIL" && addresses.contains(&property.unescaped().trim().to_lowercase()))
        .filter_map(|property| property.group.as_ref().map(|group| group.to_ascii_uppercase()))
        .collect();
    let in_kept_group = |property: &Property| property.group.as_ref().is_some_and(|group| groups.contains(&group.to_ascii_uppercase()));
    let own: Vec<Property> = old
        .iter()
        .filter(|property| {
            (property.name == "EMAIL" && in_kept_group(property)) || (protons_own(property) && (property.group.is_none() || in_kept_group(property)))
        })
        .cloned()
        .collect();
    if own.iter().all(|property| property.name == "EMAIL") {
        return first;
    }
    merge_cards(&[first, own])
}

/// One row of the record.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    system_uid: String,
    name: String,
    remote_id: Option<String>,
    /// The key of the system's card as last written (or decided on).
    system_key: String,
    /// The key of what was written, as Proton keeps it.
    written_key: String,
    /// Proton's `ModifyTime` of it, -1 when the key must be compared.
    modified: i64,
    /// Why Proton refused the card, if it did.
    refused: Option<String>,
}

/// One of the book's contacts in the store.
#[derive(Clone, Debug)]
struct Stored {
    local_id: u64,
    modified: i64,
}

/// A contact to write.
struct Write {
    system_uid: String,
    name: String,
    system_key: String,
    properties: Vec<Property>,
    is_new: bool,
    /// The record as it was, kept should Proton refuse the change.
    previous: Option<Kept>,
    /// The copy in Proton a change replaces, by its local ID: read fresh before it is written over.
    local_id: Option<u64>,
}

/// What a run means to do, decided from the system's cards, the record and the store, asking Proton nothing.
#[derive(Default)]
struct Plan {
    writes: Vec<Write>,
    /// Deletions: the system's ID, the name, the local ID.
    deletions: Vec<(String, String, u64)>,
    /// Records to keep as they now are (noted with no request: matched again, Proton's time moved on).
    noted: Vec<Kept>,
    /// Records to forget (gone from both sides).
    forgotten: Vec<String>,
    unchanged: usize,
    skipped: Vec<(String, String)>,
    conflicts: Vec<Conflict>,
}

impl OpenAccount {
    /// The address books chosen to sync into this account: the store only.
    pub async fn system_books(&self) -> Result<Vec<ChosenBook>, MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let books: Vec<(String, String, Option<i64>)> = tether
            .do_query("SELECT book, name, synced_at FROM cera_contacts_from_system_books ORDER BY name", Vec::new(), |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(id), Ok(name), Ok(at)) = (row.get(0), row.get(1), row.get(2)) {
                        found.push((id, name, at));
                    }
                }
                found
            })
            .await
            .map_err(sdk)?;
        let mut chosen = Vec::new();
        for (id, name, synced_at) in books {
            let in_step: usize = tether
                .query_value(
                    "SELECT COUNT(*) FROM cera_contacts_from_system WHERE book = ? AND remote_id IS NOT NULL",
                    params![id.clone()],
                )
                .await
                .map_err(sdk)?;
            chosen.push(ChosenBook { id, name, synced_at, in_step });
        }
        Ok(chosen)
    }

    /// Chooses the address book `id` (named `name`) to sync into this account, or no longer. A book no longer chosen
    /// has its record forgotten; its copies stay in Proton as the account's own contacts, and a later choice of it
    /// knows them again by their mark.
    pub async fn choose_system_book(&self, id: &str, name: &str, on: bool) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let (id, name) = (id.to_owned(), name.to_owned());
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                if on {
                    tx.execute(
                        "INSERT INTO cera_contacts_from_system_books (book, name) VALUES (?, ?) \
                         ON CONFLICT (book) DO UPDATE SET name = excluded.name",
                        params![id.clone(), name.clone()],
                    )
                    .await?;
                } else {
                    tx.execute("DELETE FROM cera_contacts_from_system_books WHERE book = ?", params![id.clone()]).await?;
                    tx.execute("DELETE FROM cera_contacts_from_system WHERE book = ?", params![id.clone()]).await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    /// Syncs the address book `book` into Proton from `read`, its cards as the platform read them (or why it could
    /// not): as the top of this file says. `allowed` are the system IDs of deletions the person said yes to (a run
    /// with more than [`LARGE_DELETION`] holds the rest back). `gap` is the time between two requests; `progress(done,
    /// total)` is called after each request. A run stopped part way (a quit, offline) leaves Proton and the record
    /// consistent, and the next run goes on from there.
    pub async fn sync_from_system(
        &self,
        book: &str,
        read: Result<Vec<SystemCard>, String>,
        allowed: &BTreeSet<String>,
        gap: Duration,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Synced, MailError> {
        let mut synced = Synced::default();
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let chosen: u32 =
            tether.query_value("SELECT COUNT(*) FROM cera_contacts_from_system_books WHERE book = ?", params![book.to_owned()]).await.map_err(sdk)?;
        if chosen == 0 {
            synced.stopped = Some(Stop::NotChosen);
            return Ok(synced);
        }
        let cards = match read {
            Ok(cards) => cards,
            Err(why) => {
                synced.stopped = Some(Stop::Unreadable(why));
                return Ok(synced);
            }
        };
        // An empty source never empties Proton.
        if cards.is_empty() {
            synced.stopped = Some(Stop::Empty);
            return Ok(synced);
        }
        let mut plan = self.sync_plan(book, &cards, &mut synced).await?;
        self.note_synced(book, &plan.noted, &plan.forgotten).await?;
        synced.unchanged = plan.unchanged;
        synced.skipped = std::mem::take(&mut plan.skipped);
        synced.conflicts = std::mem::take(&mut plan.conflicts);

        // More than a few deletions wait for the person; those they said yes to go.
        if plan.deletions.len() > LARGE_DELETION {
            let (go, wait): (Vec<_>, Vec<_>) = plan.deletions.into_iter().partition(|(uid, ..)| allowed.contains(uid));
            synced.held = wait.into_iter().map(|(uid, name, _)| (uid, name)).collect();
            plan.deletions = go;
        }
        let total = plan.writes.len().div_ceil(IMPORT_BATCH) + usize::from(!plan.deletions.is_empty());
        if total == 0 {
            self.sync_finished(book).await?;
            return Ok(synced);
        }
        if let Err(error) = self.needs_the_line() {
            synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
            return Ok(synced);
        }
        // A change is written against Proton's fresh copy, as an edit is: one changed there since, that the event loop
        // has not brought yet, is a conflict and not written over.
        let mut writes = Vec::new();
        for write in std::mem::take(&mut plan.writes) {
            let (Some(local_id), Some(previous)) = (write.local_id, write.previous.clone()) else {
                writes.push(write);
                continue;
            };
            if synced.asked > 0 {
                tokio::time::sleep(gap).await;
            }
            synced.asked += 1;
            let mut tether = self.context().user_stash().connection();
            let fresh = Contact::force_sync_with_card(LocalContactId::from(local_id), self.context().session(), &mut tether).await;
            if let Err(error) = fresh {
                synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&MailError::Sdk(format!("{error:#}")))));
                return Ok(synced);
            }
            let uid = proton_uid(book, &write.system_uid);
            let Some(copy) = self.stored_of_book(book).await?.remove(&uid) else {
                synced.conflicts.push(Conflict {
                    system_uid: write.system_uid,
                    name: write.name,
                    kind: ConflictKind::DeletedInProton,
                    system_key: write.system_key,
                    proton_key: String::new(),
                    proton_modified: 0,
                });
                continue;
            };
            let Some(old) = self.proton_copy(&copy, &mut synced).await else {
                synced.skipped.push((write.name, "its card in Proton cannot be read".to_owned()));
                continue;
            };
            let proton_key = key_of(&old);
            if proton_key != previous.written_key {
                synced.conflicts.push(Conflict {
                    system_uid: write.system_uid,
                    name: write.name,
                    kind: ConflictKind::EditedInProton,
                    system_key: write.system_key,
                    proton_key,
                    proton_modified: copy.modified,
                });
                continue;
            }
            let system: Vec<Property> = write.properties.iter().filter(|property| !protons_own(property) && property.name != "UID").cloned().collect();
            writes.push(Write { properties: to_write(&uid, &system, Some(&old)), ..write });
        }
        plan.writes = writes;
        let total = plan.writes.len().div_ceil(IMPORT_BATCH) + usize::from(!plan.deletions.is_empty());
        let mut done = 0;
        for chunk in plan.writes.chunks(IMPORT_BATCH) {
            if synced.asked > 0 {
                tokio::time::sleep(gap).await;
            }
            if let Err(error) = self.sync_batch(book, chunk, &mut synced).await {
                synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                return Ok(synced);
            }
            done += 1;
            progress(done, total);
        }
        if !plan.deletions.is_empty() {
            if synced.asked > 0 {
                tokio::time::sleep(gap).await;
            }
            if let Err(error) = self.delete_from_system(book, &plan.deletions, &mut synced).await {
                synced.stopped = Some(Stop::Proton(crate::contacts::why_stopped(&error)));
                return Ok(synced);
            }
            done += 1;
            progress(done, total);
        }
        self.sync_finished(book).await?;
        Ok(synced)
    }

    /// Takes `take` for the conflict `conflict` of the book `book`: kept in the record, for the next run to act on.
    pub async fn resolve_system_conflict(&self, book: &str, conflict: &Conflict, take: Take) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let Some(mut kept) = record(&tether, book).await?.remove(&conflict.system_uid) else {
            // Found again with no record (the record lost): kept now, as each side says.
            if take == Take::Proton {
                return Ok(());
            }
            let kept = Kept {
                system_uid: conflict.system_uid.clone(),
                name: conflict.name.clone(),
                remote_id: self.system_copy_remote(book, &conflict.system_uid).await,
                system_key: String::new(),
                written_key: conflict.proton_key.clone(),
                modified: conflict.proton_modified,
                refused: None,
            };
            return self.note_synced(book, &[kept], &[]).await;
        };
        let forget = match (conflict.kind, take) {
            // The system's: the next run writes it in place of Proton's.
            (ConflictKind::EditedInProton, Take::System) => {
                kept.written_key = conflict.proton_key.clone();
                kept.modified = conflict.proton_modified;
                kept.system_key = String::new();
                false
            }
            // Proton's: in step as Proton has it, until the system's card changes.
            (ConflictKind::EditedInProton, Take::Proton) => {
                kept.written_key = conflict.proton_key.clone();
                kept.modified = conflict.proton_modified;
                kept.system_key = conflict.system_key.clone();
                false
            }
            // Made again by the next run.
            (ConflictKind::DeletedInProton, Take::System) => true,
            // Left out of Proton until the system's card changes.
            (ConflictKind::DeletedInProton, Take::Proton) => {
                kept.remote_id = None;
                kept.system_key = conflict.system_key.clone();
                false
            }
            // Deleted by the next run, backed up first.
            (ConflictKind::DeletedInSystem, Take::System) => {
                kept.written_key = conflict.proton_key.clone();
                kept.modified = conflict.proton_modified;
                false
            }
            // Proton's own from now on, never touched again.
            (ConflictKind::DeletedInSystem, Take::Proton) => true,
        };
        if forget {
            self.note_synced(book, &[], std::slice::from_ref(&conflict.system_uid)).await
        } else {
            self.note_synced(book, &[kept], &[]).await
        }
    }

    /// The Proton ID of the book's copy of the system contact `uid`, as the store has it.
    async fn system_copy_remote(&self, book: &str, uid: &str) -> Option<String> {
        let tether = self.context().user_stash().connection();
        tether
            .query_value_opt::<String>(
                "SELECT remote_id AS value FROM contacts WHERE deleted = 0 AND uid = ?",
                params![proton_uid(book, uid)],
            )
            .await
            .ok()
            .flatten()
    }

    /// What the run means to do, as [`Plan`] says. A contact's card is read from the store only where Proton's time
    /// of it moved on (or after the record was lost); one the store lacks is fetched, as opening it would.
    async fn sync_plan(&self, book: &str, cards: &[SystemCard], synced: &mut Synced) -> Result<Plan, MailError> {
        let tether = self.context().user_stash().connection();
        let mut kept = record(&tether, book).await?;
        let stored = self.stored_of_book(book).await?;
        let mut plan = Plan::default();
        let mut present: HashSet<&str> = HashSet::new();
        for card in cards {
            present.insert(card.uid.as_str());
            let uid = proton_uid(book, &card.uid);
            let (name, system) = match system_card(&card.vcard) {
                Ok(read) => read,
                Err(why) => {
                    let name = vcard::cards(&card.vcard)
                        .into_iter()
                        .next()
                        .and_then(|raw| raw.properties.into_iter().find(|property| property.name == "FN"))
                        .map(|property| property.unescaped())
                        .unwrap_or_default();
                    plan.skipped.push((name, why));
                    continue;
                }
            };
            let system_key = key_of(&system);
            let held = kept.remove(&card.uid);
            let copy = stored.get(&uid);
            let write = |old: Option<&[Property]>, is_new: bool, previous: Option<Kept>, local_id: Option<u64>| Write {
                system_uid: card.uid.clone(),
                name: name.clone(),
                system_key: system_key.clone(),
                properties: to_write(&uid, &system, old),
                is_new,
                previous,
                local_id,
            };
            match (held, copy) {
                (None, None) => plan.writes.push(write(None, true, None, None)),
                // Found again with no record: noted if it is as the system has it, else a conflict.
                (None, Some(copy)) => {
                    let Some(old) = self.proton_copy(copy, synced).await else {
                        plan.skipped.push((name, "its card in Proton cannot be read".to_owned()));
                        continue;
                    };
                    let proton_key = key_of(&old);
                    if proton_key == key_of(&to_write(&uid, &system, Some(&old))) {
                        plan.unchanged += 1;
                        plan.noted.push(Kept {
                            system_uid: card.uid.clone(),
                            name,
                            remote_id: self.system_copy_remote(book, &card.uid).await,
                            system_key,
                            written_key: proton_key,
                            modified: copy.modified,
                            refused: None,
                        });
                    } else {
                        plan.conflicts.push(Conflict {
                            system_uid: card.uid.clone(),
                            name,
                            kind: ConflictKind::EditedInProton,
                            system_key,
                            proton_key,
                            proton_modified: copy.modified,
                        });
                    }
                }
                (Some(held), copy) if held.refused.is_some() && held.system_key == system_key => {
                    let why = held.refused.clone().unwrap_or_default();
                    plan.skipped.push((name, format!("Proton refused it: {why}")));
                    let _ = copy;
                }
                (Some(held), Some(copy)) => {
                    let changed = held.system_key != system_key;
                    let (edited, old) = match self.edited_in_proton(&held, copy, synced).await {
                        Some(found) => found,
                        None => {
                            plan.skipped.push((name, "its card in Proton cannot be read".to_owned()));
                            continue;
                        }
                    };
                    if edited.is_some() {
                        let (proton_key, proton_modified) = edited.unwrap_or_default();
                        plan.conflicts.push(Conflict {
                            system_uid: card.uid.clone(),
                            name,
                            kind: ConflictKind::EditedInProton,
                            system_key,
                            proton_key,
                            proton_modified,
                        });
                    } else if changed {
                        let old = match old {
                            Some(old) => Some(old),
                            None => self.proton_copy(copy, synced).await,
                        };
                        plan.writes.push(write(old.as_deref(), false, Some(held), Some(copy.local_id)));
                    } else {
                        plan.unchanged += 1;
                        if held.modified != copy.modified {
                            plan.noted.push(Kept { modified: copy.modified, ..held });
                        }
                    }
                }
                (Some(held), None) => {
                    if held.refused.is_some() {
                        plan.writes.push(write(None, true, Some(held), None));
                    } else if held.remote_id.is_none() && held.system_key == system_key {
                        // Left out of Proton by the person's choice.
                        plan.unchanged += 1;
                    } else {
                        plan.conflicts.push(Conflict {
                            system_uid: card.uid.clone(),
                            name,
                            kind: ConflictKind::DeletedInProton,
                            system_key,
                            proton_key: String::new(),
                            proton_modified: 0,
                        });
                    }
                }
            }
        }
        // What the record holds that the system no longer has: deleted there.
        for (system_uid, held) in kept {
            if present.contains(system_uid.as_str()) {
                continue;
            }
            let uid = proton_uid(book, &system_uid);
            let Some(copy) = stored.get(&uid) else {
                plan.forgotten.push(system_uid);
                continue;
            };
            match self.edited_in_proton(&held, copy, synced).await {
                Some((None, _)) => plan.deletions.push((system_uid, held.name, copy.local_id)),
                Some((Some((proton_key, proton_modified)), _)) => plan.conflicts.push(Conflict {
                    system_uid,
                    name: held.name,
                    kind: ConflictKind::DeletedInSystem,
                    system_key: String::new(),
                    proton_key,
                    proton_modified,
                }),
                None => plan.skipped.push((held.name, "its card in Proton cannot be read".to_owned())),
            }
        }
        Ok(plan)
    }

    /// Whether Proton's copy `copy` of `held` was changed since the sync wrote it: none when its card cannot be read;
    /// else the key and time of Proton's card when it was changed, and the card when it had to be read.
    #[allow(clippy::type_complexity)]
    async fn edited_in_proton(&self, held: &Kept, copy: &Stored, synced: &mut Synced) -> Option<(Option<(String, i64)>, Option<Vec<Property>>)> {
        if held.modified == copy.modified && held.modified >= 0 {
            return Some((None, None));
        }
        let old = self.proton_copy(copy, synced).await?;
        let key = key_of(&old);
        let edited = (key != held.written_key).then_some((key, copy.modified));
        Some((edited, Some(old)))
    }

    /// Proton's card of `copy`, from the store, fetched first if the store lacks it; none when it cannot be read whole.
    async fn proton_copy(&self, copy: &Stored, synced: &mut Synced) -> Option<Vec<Property>> {
        if !self.has_cards(copy.local_id).await && !self.known_offline() {
            let mut tether = self.context().user_stash().connection();
            synced.asked += 1;
            Contact::sync_with_card(LocalContactId::from(copy.local_id), self.context().session(), &mut tether).await.ok()?;
        }
        self.card_properties(copy.local_id).await.ok()
    }

    /// The book's contacts in the store, by their UID: those with its mark, not being deleted.
    async fn stored_of_book(&self, book: &str) -> Result<HashMap<String, Stored>, MailError> {
        let tether = self.context().user_stash().connection();
        tether
            .do_query(
                "SELECT local_id, uid, modify_time FROM contacts WHERE deleted = 0 AND remote_id IS NOT NULL AND substr(uid, 1, ?) = ?",
                params![i64::try_from(book_mark(book).len()).unwrap_or_default(), book_mark(book)],
                |mut rows| {
                    let mut found = HashMap::new();
                    while let Ok(Some(row)) = rows.next() {
                        if let (Ok(local_id), Ok(uid), Ok(modified)) = (row.get::<_, i64>(0), row.get::<_, String>(1), row.get::<_, i64>(2)) {
                            found.insert(uid, Stored { local_id: local_id.unsigned_abs(), modified });
                        }
                    }
                    found
                },
            )
            .await
            .map_err(sdk)
    }

    /// One request of a sync: `chunk` made or put in place, each kept in the store from Proton's answer and noted.
    async fn sync_batch(&self, book: &str, chunk: &[Write], synced: &mut Synced) -> Result<(), MailError> {
        let mut contacts = Vec::new();
        let mut sent = Vec::new();
        for write in chunk {
            let cards = Value::Array(self.sealed(&write.properties).await?);
            contacts.push(json!({ "Cards": cards }));
            sent.push(cards);
        }
        let labels = u8::from(chunk.iter().any(|write| write.properties.iter().any(|property| property.name == "CATEGORIES")));
        let request = HttpReq::new(Method::POST, "/contacts/v4/contacts")
            .body_json(json!({ "Contacts": contacts, "Overwrite": 1, "Labels": labels }))
            .map_err(sdk)?;
        synced.asked += 1;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let mut made = Vec::new();
        let mut noted = Vec::new();
        for item in answer["Responses"].as_array().into_iter().flatten() {
            let Some(at) = item["Index"].as_u64().and_then(|at| usize::try_from(at).ok()).filter(|at| *at < chunk.len()) else { continue };
            let write = &chunk[at];
            let response = &item["Response"];
            let code = response["Code"].as_u64().unwrap_or_default();
            let contact = &response["Contact"];
            let kept = Kept {
                system_uid: write.system_uid.clone(),
                name: write.name.clone(),
                remote_id: None,
                system_key: write.system_key.clone(),
                written_key: key_of(&write.properties),
                modified: contact["ModifyTime"].as_i64().unwrap_or(-1),
                refused: None,
            };
            match contact["ID"].as_str() {
                Some(remote) if code == 1000 => {
                    if write.is_new {
                        synced.made += 1;
                    } else {
                        synced.changed += 1;
                    }
                    noted.push(Kept { remote_id: Some(remote.to_owned()), ..kept });
                    made.push((contact.clone(), sent[at].clone()));
                }
                _ => {
                    let why = match response["Error"].as_str() {
                        Some(error) if !error.is_empty() => error.to_owned(),
                        _ => Problem::Refused { code: u32::try_from(code).unwrap_or_default(), message: String::new() }.to_string(),
                    };
                    synced.skipped.push((write.name.clone(), format!("Proton refused it: {why}")));
                    // What was in step before stays noted, so the copy in Proton is not taken for one changed there.
                    noted.push(match &write.previous {
                        Some(previous) => Kept { refused: Some(why), system_key: write.system_key.clone(), ..previous.clone() },
                        None => Kept { refused: Some(why), modified: -1, ..kept },
                    });
                }
            }
        }
        let mut imported = Imported::default();
        self.keep_made(made, &mut imported).await?;
        synced.asked += imported.asked;
        self.note_synced(book, &noted, &[]).await
    }

    /// The contacts `deletions` deleted in Proton, a backup of them written first; one the backup cannot hold whole is
    /// not deleted. The record forgets each once Proton has the deletion.
    async fn delete_from_system(&self, book: &str, deletions: &[(String, String, u64)], synced: &mut Synced) -> Result<(), MailError> {
        let mut going = Vec::new();
        let mut ids = Vec::new();
        for (uid, name, id) in deletions {
            match self.card_properties(*id).await {
                Ok(_) => {
                    going.push(uid.clone());
                    ids.push(*id);
                }
                Err(why) => synced.skipped.push((name.clone(), format!("not deleted, as it could not be backed up first: {why}"))),
            }
        }
        if ids.is_empty() {
            return Ok(());
        }
        let exported = self.export_stored_contacts(&ids).await?;
        if !exported.left_out.is_empty() || exported.count != ids.len() {
            synced.skipped.push((String::new(), "nothing was deleted, as the backup could not hold every contact".to_owned()));
            return Ok(());
        }
        let name = self.system_book_name(book).await;
        let path = write_backup(&self.paths().data, &name, &exported.text).map_err(|error| MailError::Sdk(format!("the backup could not be written: {error}")))?;
        synced.backup = Some(path);
        synced.asked += 1;
        let pending = self.delete_contacts(&ids).await?;
        match pending.done(DELETION_WAIT).await {
            Ok(()) => {
                synced.deleted += ids.len();
                self.note_synced(book, &[], &going).await
            }
            // Still on its way: the store has it marked, and the next run forgets the record.
            Err(MailError::Timeout(_)) => {
                synced.deleted += ids.len();
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    async fn system_book_name(&self, book: &str) -> String {
        let tether = self.context().user_stash().connection();
        tether
            .query_value_opt::<String>("SELECT name AS value FROM cera_contacts_from_system_books WHERE book = ?", params![book.to_owned()])
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "Address Book".to_owned())
    }

    /// Notes `kept` in the book's record and forgets `forgotten`, in one write.
    async fn note_synced(&self, book: &str, kept: &[Kept], forgotten: &[String]) -> Result<(), MailError> {
        if kept.is_empty() && forgotten.is_empty() {
            return Ok(());
        }
        let mut tether = self.context().user_stash().connection();
        let (book, kept, forgotten) = (book.to_owned(), kept.to_vec(), forgotten.to_vec());
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for row in &kept {
                    tx.execute(
                        "INSERT INTO cera_contacts_from_system (book, system_uid, name, remote_id, system_key, written_key, modified, refused) \
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (book, system_uid) DO UPDATE SET name = excluded.name, \
                         remote_id = excluded.remote_id, system_key = excluded.system_key, written_key = excluded.written_key, \
                         modified = excluded.modified, refused = excluded.refused",
                        params![
                            book.clone(),
                            row.system_uid.clone(),
                            row.name.clone(),
                            row.remote_id.clone(),
                            row.system_key.clone(),
                            row.written_key.clone(),
                            row.modified,
                            row.refused.clone()
                        ],
                    )
                    .await?;
                }
                for uid in &forgotten {
                    tx.execute("DELETE FROM cera_contacts_from_system WHERE book = ? AND system_uid = ?", params![book.clone(), uid.clone()]).await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    async fn sync_finished(&self, book: &str) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        let (book, now) = (book.to_owned(), jiff::Timestamp::now().as_second());
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                tx.execute("UPDATE cera_contacts_from_system_books SET synced_at = ? WHERE book = ?", params![now, book.clone()]).await?;
                Ok(())
            })
            .await
            .map_err(sdk)
    }
}

/// Makes the sync's tables in the account's store, if they are not there yet: they are encrypted with the mail, and go
/// with the account.
async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_contacts_from_system_books (book TEXT PRIMARY KEY, name TEXT NOT NULL, synced_at INTEGER)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_contacts_from_system (book TEXT NOT NULL, system_uid TEXT NOT NULL, name TEXT NOT NULL, \
                 remote_id TEXT, system_key TEXT NOT NULL, written_key TEXT NOT NULL, modified INTEGER NOT NULL, refused TEXT, \
                 PRIMARY KEY (book, system_uid))",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The book's record, by the system's IDs.
async fn record(tether: &Tether, book: &str) -> Result<HashMap<String, Kept>, MailError> {
    tether
        .do_query(
            "SELECT system_uid, name, remote_id, system_key, written_key, modified, refused FROM cera_contacts_from_system WHERE book = ?",
            params![book.to_owned()],
            |mut rows| {
                let mut found = HashMap::new();
                while let Ok(Some(row)) = rows.next() {
                    let read = || -> Result<Kept, mail_stash::rusqlite::Error> {
                        Ok(Kept {
                            system_uid: row.get(0)?,
                            name: row.get(1)?,
                            remote_id: row.get(2)?,
                            system_key: row.get(3)?,
                            written_key: row.get(4)?,
                            modified: row.get(5)?,
                            refused: row.get(6)?,
                        })
                    };
                    if let Ok(kept) = read() {
                        found.insert(kept.system_uid.clone(), kept);
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Writes `text`, a backup of contacts about to be deleted from Proton, into `data`'s [`BACKUPS`], named for the book
/// and the time (UTC), readable by the person alone; gives its path.
fn write_backup(data: &Path, book: &str, text: &str) -> std::io::Result<PathBuf> {
    use std::io::Write as _;
    let folder = data.join(BACKUPS);
    std::fs::create_dir_all(&folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
    }
    let clean: String = book.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.').trim_start();
    let clean = if clean.is_empty() { "Address Book" } else { clean };
    let when = jiff::Timestamp::now().strftime("%Y-%m-%d %H.%M.%S");
    let mut path = folder.join(format!("{clean} {when}.vcf"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{clean} {when} {n}.vcf"));
        n += 1;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(text: &str) -> Vec<Property> {
        system_card(text).expect("a card").1
    }

    #[test]
    fn a_uid_marks_the_book_and_says_nothing_of_either() {
        let uid = proton_uid("1a2b-book", "pas-id-ABC");
        assert!(uid.starts_with(MARK));
        assert!(uid.starts_with(&book_mark("1a2b-book")));
        assert!(!uid.contains("pas-id") && !uid.contains("book"), "{uid}");
        assert_eq!(uid, proton_uid("1a2b-book", "pas-id-ABC"), "the same every run");
        assert_ne!(uid, proton_uid("other-book", "pas-id-ABC"), "a book's own");
        assert_ne!(uid, proton_uid("1a2b-book", "pas-id-ABD"));
    }

    #[test]
    fn a_system_card_leaves_out_what_is_not_the_systems_to_say_in_proton() {
        let properties = card(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-1\r\nFN:Test Ada\r\nEMAIL;TYPE=WORK:ada@example.com\r\nCATEGORIES:Business\r\n\
             KEY:data:abc\r\nX-EVOLUTION-FILE-AS:Ada\r\nREV:2026-12-28T10:00:00Z\r\nPHOTO;VALUE=uri:file:///home/x/photo.jpg\r\nTEL:+45 1\r\nEND:VCARD\r\n",
        );
        let names: Vec<&str> = properties.iter().map(|property| property.name.as_str()).collect();
        assert_eq!(names, ["FN", "EMAIL", "TEL"], "{properties:?}");
    }

    /// A book's picture kept as a file (EDS's local books) reaches Proton as the picture in the card, shrunk by the
    /// platform's image code, and the card read back from Proton has the key of what was sent; a file that cannot be
    /// made is left out as before.
    #[test]
    fn a_picture_kept_as_a_file_is_sent_as_the_picture_and_read_back_with_the_same_key() {
        let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-2\r\nFN:Test Ada\r\nPHOTO;VALUE=uri:file:///home/x/ada.jpg\r\nEND:VCARD\r\n";
        let with = SystemCard::from_vcard(text.to_owned()).expect("a card").with_photo_files(&|_| Some(vec![0xFF, 0xD8, 0xFF, 0xE0]));
        let properties = card(&with.vcard);
        let photo = properties.iter().find(|property| property.name == "PHOTO").expect("the picture is sent");
        assert!(photo.value.starts_with("data:image/jpeg;base64,/9j/"), "{photo:?}");
        let sent = to_write("cera-system-x-y", &properties, None);
        let back = vcard::parse(&vcard::write(&sent));
        assert_eq!(key_of(&back), key_of(&sent));
        let without = SystemCard::from_vcard(text.to_owned()).expect("a card").with_photo_files(&|_| None);
        assert!(card(&without.vcard).iter().all(|property| property.name != "PHOTO"), "a file that cannot be made is left out");
    }

    /// A contact of Evolution's address book, as the VM's EDS writes one (vCard 3.0: `TYPE=INTERNET`, a `REV`), sent to
    /// Proton and read back as Proton kept it (seen on the GNOME VM, 2027-01-02: the signed card has the name and the
    /// address in a group with `PREF=1`, the encrypted card has the structured name): the read-back has the key of what
    /// was sent, so the first change made after the copy is not taken for a change made in Proton.
    #[test]
    fn an_evolution_contact_read_back_from_proton_has_the_key_of_what_was_sent() {
        let system = card("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-5d23\r\nFN:Cera test W22P4 Beta\r\nN:Beta;Cera test W22P4;;;\r\nEMAIL;TYPE=INTERNET:w22p4-beta@example.invalid\r\nREV:2027-01-02T03:59:45Z\r\nEND:VCARD\r\n");
        let sent = to_write("cera-system-x-y", &system, None);
        let mut back = vcard::parse("BEGIN:VCARD\r\nVERSION:4.0\r\nUID:cera-system-x-y\r\nFN:Cera test W22P4 Beta\r\nITEM1.EMAIL;PREF=1:w22p4-beta@example.invalid\r\nEND:VCARD\r\n");
        back.extend(vcard::parse("BEGIN:VCARD\r\nVERSION:4.0\r\nN:Beta;Cera test W22P4;;;\r\nEND:VCARD\r\n"));
        assert_eq!(key_of(&back), key_of(&sent), "sent: {sent:?}\nback: {back:?}");
    }

    #[test]
    fn the_key_of_a_card_read_back_from_protons_split_cards_is_the_key_of_what_was_sent() {
        let system = card("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Test Ada\r\nEMAIL:ada@example.com\r\nTEL:+45 1\r\nNOTE:a long note that goes on and on so that the line is folded when it is written out\r\nEND:VCARD\r\n");
        let sent = to_write("cera-system-x-y", &system, None);
        // Signed and encrypted parts, as Proton keeps them, read back and joined in another order.
        let signed: Vec<Property> = sent.iter().filter(|p| ["FN", "UID", "EMAIL"].contains(&p.name.as_str())).cloned().collect();
        let private: Vec<Property> = sent.iter().filter(|p| !["FN", "UID", "EMAIL"].contains(&p.name.as_str())).cloned().collect();
        let mut back = vcard::parse(&vcard::write(&private));
        back.extend(vcard::parse(&vcard::write(&signed)));
        back.push(Property::text(Some("ITEM1".to_owned()), "X-PM-ENCRYPT", "true"));
        assert_eq!(key_of(&back), key_of(&sent));
        let mut changed = back.clone();
        changed.retain(|property| property.name != "TEL");
        assert_ne!(key_of(&changed), key_of(&sent));
    }

    #[test]
    fn a_change_keeps_protons_own_with_the_addresses_the_system_still_has() {
        let old = vec![
            Property::text(None, "FN", "Test Ada"),
            Property::text(Some("ITEM1".to_owned()), "EMAIL", "ada@example.com"),
            Property::text(Some("ITEM1".to_owned()), "KEY", "data:application/pgp-keys;base64,AAA"),
            Property::text(Some("ITEM1".to_owned()), "X-PM-ENCRYPT", "true"),
            Property::text(Some("ITEM2".to_owned()), "EMAIL", "old@example.com"),
            Property::text(Some("ITEM2".to_owned()), "X-PM-SIGN", "true"),
            Property::text(None, "CATEGORIES", "Friends"),
            Property::text(None, "TEL", "+45 old"),
        ];
        // The system's card now: the old address gone, the kept one second, the phone changed.
        let system = card("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Test Ada\r\nEMAIL:new@example.com\r\nEMAIL:ADA@example.com\r\nTEL:+45 new\r\nEND:VCARD\r\n");
        let written = to_write("cera-system-x-y", &system, Some(&old));
        let text = vcard::write(&written);
        assert!(text.contains("CATEGORIES:Friends"), "{text}");
        assert!(text.contains("TEL;PREF=1:+45 new") || text.contains("TEL:+45 new"), "{text}");
        assert!(!text.contains("+45 old") && !text.contains("old@example.com") && !text.contains("X-PM-SIGN"), "{text}");
        // The key and its preference go with ada's address, in the group the system's card gave it.
        let ada = written.iter().find(|p| p.name == "EMAIL" && p.unescaped().eq_ignore_ascii_case("ada@example.com")).expect("ada");
        let group = ada.group.clone().expect("a group");
        for name in ["KEY", "X-PM-ENCRYPT"] {
            let setting = written.iter().find(|p| p.name == name).expect(name);
            assert_eq!(setting.group.as_deref().map(str::to_ascii_uppercase), Some(group.to_ascii_uppercase()), "{text}");
        }
        assert_eq!(written.iter().filter(|p| p.name == "EMAIL").count(), 2, "{text}");
        // Proton's own counts for nothing in the key: a contact whose groups changed in Proton is not changed.
        assert_eq!(key_of(&written), key_of(&to_write("cera-system-x-y", &system, None)));
    }

    #[test]
    fn a_backup_is_named_for_the_book_and_private() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = write_backup(folder.path(), "Personal/Work", "BEGIN:VCARD\r\nEND:VCARD\r\n").expect("written");
        let again = write_backup(folder.path(), "Personal/Work", "x").expect("written");
        assert_ne!(path, again, "never over another");
        assert!(path.starts_with(folder.path().join(BACKUPS)));
        let name = path.file_name().and_then(|name| name.to_str()).expect("a name");
        assert!(name.starts_with("Personal Work ") && name.ends_with(".vcf"), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).expect("there").permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_system_card_is_known_by_its_uid() {
        let card = SystemCard::from_vcard("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-1\r\nFN:Test\r\nEND:VCARD\r\n".to_owned()).expect("a card");
        assert_eq!(card.uid, "pas-id-1");
        assert!(SystemCard::from_vcard("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Test\r\nEND:VCARD\r\n".to_owned()).is_none());
    }

    #[test]
    fn a_line_says_what_was_done_or_why_not() {
        let synced = Synced { made: 3, deleted: 1, ..Synced::default() };
        assert_eq!(synced.line(), "3 contacts added, 1 contact deleted");
        assert_eq!(Synced { unchanged: 120, ..Synced::default() }.line(), "In step: 120 contacts");
        assert!(Synced { stopped: Some(Stop::Empty), ..Synced::default() }.line().contains("nothing was changed in Proton"));
    }
}
