//! The Contacts app's file and set work (DESIGN.md, "The Contacts window": vCard import and export, Duplicates, Share as
//! QR Code, Encryption, Add to Group, New Contact from pasted text, Add to Contacts…; ARCHITECTURE.md, "The Contacts
//! app"): each through the same calls GNOME's window makes (`contacts::transfer`, `merge`, `keys`, `groups`, `share`) and
//! in the words GNOME's window uses (`contacts::words`). The app shows the sheets and moves the files; it decides none of
//! the words, the order or the pace. A file's bytes ride the frame's tail, never the head.
//!
//! **What Proton is asked.** An import asks for nothing to read the files and one request to make each ten contacts, the
//! core keeping the pause between two (`IMPORT_GAP`); an export asks only for the cards the store lacks; a merge asks
//! what the web app's merge asks; looking for duplicates, sharing a card, the pictures of the rows, the groups to
//! choose from and the form of a pasted text read the stores and ask nothing (`tests/core/guard.rs`).

use std::collections::HashMap;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use cera_wire::messages::{ContactsAccount, ContactsAnswer, ContactsFacts, DuplicateSet, EncryptionAsk, GroupChoice, ImportFile, KeyedPicture, Note, Question, SenderPictureRow};
use cera_wire::views::{ContactForm, NameStyle};
use qrcode::{Color, EcLevel, QrCode};

use super::Inner;
use super::contacts_write::{accounts_open, contact_of, failed, group_of, key_of, open_of, refused, remember, undoable};
use crate::contacts::undo::{self, Undo};
use crate::contacts::words;
use crate::contacts::{
    ContactFields, EncryptionChange, IMPORT_BATCH, IMPORT_GAP, ImportCard, MAX_IMPORT_FILE, MAX_KEY_FILE, NameParts, Scheme, Skipped, Style, export_file_name,
    form, parse_pasted, read_vcards, share_vcards,
};
use crate::core::OpenAccount;
use crate::mail::MailError;

/// What a request answers: the answer, and the frame's tail where the answer has a file.
pub(super) struct Reply {
    pub answer: ContactsAnswer,
    pub tail: Vec<u8>,
}

impl From<ContactsAnswer> for Reply {
    fn from(answer: ContactsAnswer) -> Self {
        Self { answer, tail: Vec::new() }
    }
}

fn style_of(style: NameStyle) -> Style {
    match style {
        NameStyle::FirstLast => Style::FirstLast,
        NameStyle::LastFirst => Style::LastFirst,
    }
}

/// The account Save Contacts In chose, read as it is now (the setting changes in the Settings window at any time).
fn saving_in(inner: &Inner) -> Option<String> {
    let data = inner.serving.data.as_ref()?;
    crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)).save_contacts_in
}

/// The open accounts with the one a new contact starts in first: the account Save Contacts In chose when it is open, else
/// the one `hint` names (the group's or the card's shown), else the first (`save_in::default_index`). While copies are on
/// an account that holds another's copies is not among them, so the main account's is the one address book and nobody
/// is asked, as GNOME's window makes them (`makes_in`).
pub(super) fn ordered(inner: &Inner, hint: Option<&str>) -> Vec<ContactsAccount> {
    let open: Vec<(String, String)> = accounts_open(inner).into_iter().filter(|(user, _)| open_of(inner, user).is_none_or(|(open, _)| open.in_area_of().is_none())).collect();
    let save_in = saving_in(inner);
    let at = crate::save_in::default_index(open.iter().map(|(user, _)| user.as_str()), save_in.as_deref(), hint);
    let mut accounts: Vec<ContactsAccount> = open.into_iter().map(|(user_id, label)| ContactsAccount { user_id, label }).collect();
    if at < accounts.len() {
        let chosen = accounts.remove(at);
        accounts.insert(0, chosen);
    }
    accounts
}

// ---- a new contact from a name and address, or from pasted text ----

/// The words of a new contact's paste box.
pub(super) fn paste_box() -> Note {
    Note { title: words::PASTE_HEADING.to_owned(), words: words::PASTE_NOTE.to_owned() }
}

/// The fields pasted text describes, its name in the parts a new contact is saved with.
fn pasted_fields(text: &str) -> ContactFields {
    let mut fields = parse_pasted(text);
    fields.name_parts = NameParts::split(&fields.name);
    fields
}

pub(super) fn new_from(inner: &Inner, name: &str, address: &str, pasted: Option<&str>, account: Option<&str>) -> ContactsAnswer {
    let accounts = ordered(inner, account);
    let Some(first) = accounts.first() else { return refused("No account is signed in, so a contact cannot be made", false) };
    let fields = match pasted {
        Some(text) => pasted_fields(text),
        None => ContactFields {
            name: name.to_owned(),
            name_parts: NameParts::split(name),
            emails: if address.is_empty() { Vec::new() } else { vec![address.to_owned()] },
            ..ContactFields::default()
        },
    };
    ContactsAnswer::Form { account: first.user_id.clone(), id: None, title: "New Contact".to_owned(), form: form::of(&fields), accounts, note: None, paste: Some(paste_box()) }
}

/// The form with the fields of `text` in it, its picture as it was; a text with nothing in it leaves the form as it is.
pub(super) fn paste(text: &str, now: ContactForm) -> ContactsAnswer {
    if text.trim().is_empty() {
        return ContactsAnswer::Pasted { form: now };
    }
    let mut filled = form::of(&pasted_fields(text));
    filled.picture = now.picture;
    ContactsAnswer::Pasted { form: filled }
}

// ---- pictures and groups ----

pub(super) async fn pictures(inner: &Inner, keys: &[String]) -> ContactsAnswer {
    let mut found = Vec::new();
    for key in keys {
        let Some((user, id)) = contact_of(key) else { continue };
        let Some((open, _)) = open_of(inner, user) else { continue };
        if let Some(bytes) = open.stored_contact_picture(id).await {
            found.push(KeyedPicture { key: key.clone(), picture: base64::engine::general_purpose::STANDARD.encode(bytes) });
        }
    }
    ContactsAnswer::Pictures { found }
}

/// The pictures of the senders of the Mail list's rows `keys`, as GNOME's list asks for them
/// (`OpenAccount::sender_picture_in`): the contact's photo from the card that names the sender in any open account, the
/// logo, the picture the person allowed, the website's icon, else none for the initials. The store only.
pub(super) async fn sender_pictures(inner: &Inner, keys: &[String], dark: bool) -> ContactsAnswer {
    let served: Vec<super::Served> = inner.accounts.borrow().iter().cloned().collect();
    let among: Vec<Arc<crate::core::OpenAccount>> = served.iter().filter_map(|served| served.open.clone()).collect();
    let save_in = inner.serving.data.as_ref().and_then(|data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)).save_contacts_in);
    let states = inner.mailboxes.states();
    let mut found = Vec::new();
    for key in keys {
        let Some((state, feed)) = states.iter().find_map(|state| state.row(key).map(|feed| (state, feed))) else { continue };
        let Some((open, _)) = state.opened.get(feed.account) else { continue };
        let picture = open.sender_picture_in(&feed.row, dark, &among, save_in.as_deref()).await.ok().flatten();
        // What the list draws is kept by address, for an @mention's rows to draw the same (`composer::Drawn`).
        if let Some(image) = picture.as_ref().and_then(|picture| picture.image.as_deref()) {
            inner.drawn.remember(&feed.row.from, image);
        }
        found.push(SenderPictureRow {
            key: key.clone(),
            verified: picture.as_ref().is_some_and(crate::senders::SenderPicture::verified),
            lookalike: picture.as_ref().and_then(|picture| picture.lookalike.as_ref()).map(crate::senders::Lookalike::words),
            picture: picture.and_then(|picture| picture.image).map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
        });
    }
    ContactsAnswer::SenderPictures { found }
}

/// The account and numbers of `keys`, all of one account, else why not.
fn one_account(keys: &[String]) -> Result<(String, Vec<u64>), &'static str> {
    let mut user: Option<&str> = None;
    let mut ids = Vec::new();
    for key in keys {
        let Some((account, id)) = contact_of(key) else { return Err("That contact is not there") };
        if user.is_some_and(|first| first != account) {
            return Err(words::ADD_TO_GROUP_ACROSS);
        }
        user = Some(account);
        ids.push(id);
    }
    user.map(|user| (user.to_owned(), ids)).ok_or("No contact is chosen")
}

pub(super) async fn groups(inner: &Inner, keys: &[String], style: NameStyle) -> ContactsAnswer {
    let (user, ids) = match one_account(keys) {
        Ok(found) => found,
        Err(why) => return refused(why, false),
    };
    let Some((open, _)) = open_of(inner, &user) else { return refused("The account was signed out", false) };
    if !open.can_edit_contact_groups().await.unwrap_or(false) {
        return refused("Contact groups need a paid Proton plan", false);
    }
    let all = open.contact_groups().await.unwrap_or_default();
    if all.is_empty() {
        return refused("This account has no group yet: make one first", false);
    }
    let data = inner.views.contacts_now();
    let name = data.as_ref().and_then(|data| data.entry(&keys[0])).map(|entry| entry.title(style_of(style))).unwrap_or_default();
    ContactsAnswer::Groups {
        title: words::add_to_group_heading(ids.len(), &name),
        words: words::ADD_TO_GROUP_BODY.to_owned(),
        groups: all
            .into_iter()
            .map(|group| GroupChoice { key: crate::contacts::sidebar::group_key(&user, &group.id), name: group.name, colour: group.color, members: group.members as u64 })
            .collect(),
    }
}

pub(super) async fn add_to_group(inner: &Inner, keys: &[String], group: &str) -> ContactsAnswer {
    let (user, ids) = match one_account(keys) {
        Ok(found) => found,
        Err(why) => return refused(why, false),
    };
    let Some((open, _)) = open_of(inner, &user) else { return refused("The account was signed out", false) };
    let Some((group_user, group_id)) = group_of(inner, group) else { return refused("That group is not there", false) };
    if group_user != user {
        return refused(words::ADD_TO_GROUP_ACROSS, false);
    }
    let name = open.contact_groups().await.ok().and_then(|groups| groups.into_iter().find(|candidate| candidate.id == group_id)).map(|found| found.name).unwrap_or_default();
    match open.add_contacts_to_group(&ids, &group_id).await {
        Ok(joined) if joined.is_empty() => ContactsAnswer::Done { said: words::already_in(&name), key: None, undo: undoable(inner) },
        Ok(joined) => {
            remember(inner, Undo::Joined { user_id: user, group: group_id, addresses: joined });
            ContactsAnswer::Done { said: words::added_to_group(ids.len(), &name), key: None, undo: undoable(inner) }
        }
        Err(error) => refused(words::add_to_group_failed(&name, &error), undo::retry_helps(&error)),
    }
}

// ---- duplicates and merging ----

pub(super) fn duplicates(inner: &Inner) -> ContactsAnswer {
    let sets: Vec<DuplicateSet> = inner.views.contacts_now().map(|data| data.duplicate_sets()).unwrap_or_default();
    ContactsAnswer::Duplicates {
        title: words::DUPLICATES_TITLE.to_owned(),
        words: words::DUPLICATES_NOTE.to_owned(),
        empty: sets.is_empty().then(|| Note { title: words::NO_DUPLICATES.0.to_owned(), words: words::NO_DUPLICATES.1.to_owned() }),
        sets,
    }
}

pub(super) async fn merge(inner: &Inner, sets: &[Vec<String>], asked: bool, style: NameStyle) -> ContactsAnswer {
    // Each set's account and numbers; a merge never spans accounts.
    let mut by_account: Vec<(String, Vec<Vec<u64>>)> = Vec::new();
    for set in sets.iter().filter(|set| set.len() > 1) {
        let (user, ids) = match one_account(set) {
            Ok(found) => found,
            Err(_) => return refused("Contacts of different accounts are never merged", false),
        };
        match by_account.iter_mut().find(|(kept, _)| *kept == user) {
            Some((_, kept)) => kept.push(ids),
            None => by_account.push((user, vec![ids])),
        }
    }
    let Some(first) = sets.iter().find(|set| set.len() > 1) else { return refused("Nothing to merge", false) };
    let data = inner.views.contacts_now();
    let title_of = |key: &str| data.as_ref().and_then(|data| data.entry(key)).map(|entry| entry.title(style_of(style))).unwrap_or_default();
    if !asked && sets.len() == 1 {
        let (title, body) = words::merge_question(first.len(), &title_of(&first[0]));
        return ContactsAnswer::Ask { question: Question { title, words: body, confirm: "Merge".to_owned(), cancel: "Cancel".to_owned(), destructive: false } };
    }
    let name = data.as_ref().map(|data| data.name_of(&first[0])).unwrap_or_default();
    let mut kept: Vec<String> = Vec::new();
    let mut failed_first: Option<(String, String)> = None;
    for (user, sets) in &by_account {
        let Some((open, _)) = open_of(inner, user) else { return refused("The account was signed out", false) };
        match open.merge_contacts(sets).await {
            Ok(merged) => {
                kept.extend(merged.kept.iter().map(|id| key_of(user, *id)));
                if failed_first.is_none() {
                    failed_first = merged.failed.first().cloned();
                }
            }
            Err(error) => return refused(words::merge_failed(&error), undo::retry_helps(&error)),
        }
    }
    let key = match kept.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    };
    ContactsAnswer::Done { said: words::merged(kept.len(), failed_first.as_ref(), &name), key, undo: undoable(inner) }
}

// ---- Share as QR Code ----

/// The quiet edge round the modules the code's own rule asks for.
const QUIET: usize = 4;

pub(super) async fn share(inner: &Inner, key: &str) -> ContactsAnswer {
    let Some((user, id)) = contact_of(key) else { return refused("That contact is not there", false) };
    let Some((open, _)) = open_of(inner, user) else { return refused("The account was signed out", false) };
    let card = match open.stored_contact(id).await {
        Ok(Some(read)) => read.card,
        Ok(None) => return refused("The contact's card has not been read yet", false),
        Err(error) => return failed("The card could not be read", &error),
    };
    let name = if card.name.is_empty() { words::THIS_CONTACT.to_owned() } else { card.name.clone() };
    let candidates = share_vcards(&card);
    let found = candidates.iter().enumerate().find_map(|(at, text)| QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).ok().map(|code| (code, at)));
    let Some((code, level)) = found else {
        return ContactsAnswer::Shared {
            name,
            label: String::new(),
            caption: String::new(),
            side: 0,
            dark: Vec::new(),
            note: Some(Note { title: words::TOO_MUCH_FOR_A_CODE.0.to_owned(), words: words::TOO_MUCH_FOR_A_CODE.1.to_owned() }),
        };
    };
    // The modules with their quiet edge, row by row.
    let width = code.width();
    let side = width + 2 * QUIET;
    let colours = code.to_colors();
    let mut dark = vec![false; side * side];
    for (at, colour) in colours.into_iter().enumerate() {
        if colour == Color::Dark {
            dark[(at / width + QUIET) * side + at % width + QUIET] = true;
        }
    }
    ContactsAnswer::Shared {
        label: words::code_label(&name),
        caption: words::code_note(level).to_owned(),
        name,
        side: u32::try_from(side).unwrap_or(0),
        dark,
        note: None,
    }
}

// ---- Encryption ----

pub(super) async fn encryption(inner: &Inner, key: &str, address: &str, change: &EncryptionAsk, tail: Vec<u8>) -> ContactsAnswer {
    let Some((user, id)) = contact_of(key) else { return refused("That contact is not there", false) };
    let Some((open, _)) = open_of(inner, user) else { return refused("The account was signed out", false) };
    let change = match change {
        EncryptionAsk::PinKey => {
            if tail.is_empty() || tail.len() > MAX_KEY_FILE {
                return refused(words::INVALID_KEY_FILE, false);
            }
            EncryptionChange::PinKey(tail)
        }
        EncryptionAsk::RemoveKey { fingerprint } => EncryptionChange::RemoveKey(fingerprint.clone()),
        EncryptionAsk::Encrypt { on } => EncryptionChange::Encrypt(*on),
        EncryptionAsk::Sign { on } => EncryptionChange::Sign(*on),
        EncryptionAsk::Scheme { mime } => EncryptionChange::Scheme(if *mime { Scheme::Mime } else { Scheme::Inline }),
    };
    match open.change_encryption(id, address, &change).await {
        Ok(()) => ContactsAnswer::Done { said: words::encryption_said(&change).to_owned(), key: None, undo: undoable(inner) },
        Err(error) => refused(words::encryption_failed(&error), undo::retry_helps(&error)),
    }
}

// ---- export ----

/// The account and numbers of each account's contacts in `keys`, in the accounts' first-seen order.
fn by_account(keys: &[String]) -> Vec<(String, Vec<u64>)> {
    let mut accounts: Vec<(String, Vec<u64>)> = Vec::new();
    for key in keys {
        let Some((user, id)) = contact_of(key) else { continue };
        match accounts.iter_mut().find(|(kept, _)| kept == user) {
            Some((_, ids)) => ids.push(id),
            None => accounts.push((user.to_owned(), vec![id])),
        }
    }
    accounts
}

pub(super) fn export_name(inner: &Inner, keys: &[String]) -> ContactsAnswer {
    if keys.is_empty() {
        return refused(words::NO_CONTACTS_TO_EXPORT, false);
    }
    let data = inner.views.contacts_now();
    let names: Vec<String> = keys.iter().map(|key| data.as_ref().and_then(|data| data.entry(key)).map(|entry| entry.title(Style::FirstLast)).unwrap_or_default()).collect();
    let named: Vec<&str> = names.iter().map(String::as_str).collect();
    ContactsAnswer::ExportName { name: export_file_name(&named, jiff::Zoned::now().date()), count: keys.len() as u64 }
}

pub(super) async fn export(inner: &Inner, keys: &[String], file: &str) -> Reply {
    let mut text = String::new();
    let mut count = 0usize;
    let mut left_out: Vec<(String, String)> = Vec::new();
    let accounts: Vec<(Arc<OpenAccount>, Vec<u64>)> = by_account(keys).into_iter().filter_map(|(user, ids)| Some((open_of(inner, &user)?.0, ids))).collect();
    if accounts.is_empty() {
        return refused(words::EXPORT_ACCOUNT_GONE, false).into();
    }
    for (open, ids) in accounts {
        match open.export_contacts(&ids).await {
            Ok(one) => {
                text.push_str(&one.text);
                count += one.count;
                left_out.extend(one.left_out);
            }
            Err(error) => return refused(words::export_failed(&error), undo::retry_helps(&error)).into(),
        }
    }
    let told = |title: &str| (!left_out.is_empty()).then(|| Note { title: title.to_owned(), words: words::left_out(&left_out) });
    if count == 0 {
        return ContactsAnswer::Exported { count: 0, said: None, told: told(words::NOTHING_EXPORTED) }.into();
    }
    Reply { answer: ContactsAnswer::Exported { count: count as u64, said: Some(words::exported(count, file)), told: told(words::SOME_LEFT_OUT) }, tail: text.into_bytes() }
}

// ---- import ----

/// An import read and waiting for the person's yes, or under way.
pub(super) struct Session {
    cards: Vec<ImportCard>,
    /// The first card not made.
    next: usize,
    /// The contacts made, in the store, so far.
    made: Vec<u64>,
    /// How many of them an end has said already (Undo has them).
    told: usize,
    /// The cards Proton refused since the last end.
    refused: Vec<Skipped>,
    /// Whether a request was made, so the next waits the pause.
    ran: bool,
}

/// The imports waiting or under way, by their numbers.
#[derive(Default)]
pub(super) struct Imports {
    last: u64,
    sessions: HashMap<u64, Session>,
}

fn imports(inner: &Inner) -> std::sync::MutexGuard<'_, Imports> {
    inner.imports.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The files of an import with what each holds: the cards, and the lines of what cannot be read.
fn read_files(files: &[ImportFile], tail: &[u8]) -> (Vec<ImportCard>, Vec<String>) {
    let mut cards = Vec::new();
    let mut left = Vec::new();
    let mut at = 0usize;
    let several = files.len() > 1;
    for file in files {
        let name = if file.name.is_empty() { words::THE_FILE } else { file.name.as_str() };
        if let Some(said) = &file.unreadable {
            left.push(words::file_unreadable(name, said));
            continue;
        }
        if usize::try_from(file.length).unwrap_or(usize::MAX) > MAX_IMPORT_FILE {
            left.push(words::file_too_big(name));
            continue;
        }
        let length = usize::try_from(file.length).unwrap_or(usize::MAX);
        let Some(bytes) = at.checked_add(length).and_then(|end| tail.get(at..end)) else {
            left.push(words::file_unreadable(name, "its contents did not arrive"));
            continue;
        };
        at += length;
        match read_vcards(bytes) {
            Ok(found) => {
                left.extend(found.skipped.iter().map(|skipped| words::card_line(skipped, several.then_some(name))));
                cards.extend(found.cards);
            }
            Err(why) => left.push(words::file_line(name, &why)),
        }
    }
    (cards, left)
}

pub(super) fn import_read(inner: &Inner, files: &[ImportFile], hint: Option<&str>, tail: &[u8]) -> ContactsAnswer {
    let accounts = ordered(inner, hint);
    if accounts.is_empty() {
        return refused(words::NO_ACCOUNT_TO_IMPORT, false);
    }
    let (cards, left) = read_files(files, tail);
    if cards.is_empty() {
        let (title, body) = words::nothing_to_import(&left);
        return ContactsAnswer::ImportNothing { note: Note { title: title.to_owned(), words: body } };
    }
    let (title, body) = words::import_question(&cards, &left, None);
    let question = Question { title, words: body, confirm: "Import".to_owned(), cancel: "Cancel".to_owned(), destructive: false };
    let mut book = imports(inner);
    book.last += 1;
    let session = book.last;
    book.sessions.insert(session, Session { cards, next: 0, made: Vec::new(), told: 0, refused: Vec::new(), ran: false });
    ContactsAnswer::ImportAsk { session, question, accounts }
}

pub(super) fn import_cancel(inner: &Inner, session: u64) -> ContactsAnswer {
    imports(inner).sessions.remove(&session);
    ContactsAnswer::Unchanged
}

/// Makes the next contacts of the import: one request, after the pause the core keeps between two.
pub(super) async fn import_run(inner: &Inner, session: u64, account: &str) -> ContactsAnswer {
    let Some(mut held) = imports(inner).sessions.remove(&session) else { return refused("This import is not open any more", false) };
    let Some((open, _)) = open_of(inner, account) else { return refused(words::IMPORT_ACCOUNT_GONE, false) };
    if held.ran {
        tokio::time::sleep(IMPORT_GAP).await;
    }
    held.ran = true;
    let total = held.cards.len();
    let end = (held.next + IMPORT_BATCH).min(total);
    let imported = open.import_contacts(&held.cards[held.next..end], Duration::ZERO, |_, _| true).await;
    held.made.extend(imported.made.iter().copied());
    // The positions a batch names count from its own first card.
    let start = held.next;
    held.refused.extend(imported.failed.into_iter().map(|skipped| Skipped { position: skipped.position + start, ..skipped }));
    match imported.stopped {
        Some(error) => import_end(inner, session, held, &open, account, Some(error), false).await,
        None => {
            held.next = end;
            if held.next < total {
                let words = words::progress(held.next, total);
                let done = held.next as u64;
                imports(inner).sessions.insert(session, held);
                ContactsAnswer::ImportProgress { done, of: total as u64, words }
            } else {
                import_end(inner, session, held, &open, account, None, false).await
            }
        }
    }
}

/// Ends the import where it is, as the person asked: what was made stays.
pub(super) async fn import_stop(inner: &Inner, session: u64, account: &str) -> ContactsAnswer {
    let Some(held) = imports(inner).sessions.remove(&session) else { return refused("This import is not open any more", false) };
    let Some((open, _)) = open_of(inner, account) else { return refused(words::IMPORT_ACCOUNT_GONE, false) };
    import_end(inner, session, held, &open, account, None, true).await
}

/// What an import says when it ends or stops: its words, Undo's offer, the rest offered again where trying again helps,
/// and the cards Proton refused.
async fn import_end(inner: &Inner, session: u64, mut held: Session, open: &OpenAccount, account: &str, stopped: Option<MailError>, by_person: bool) -> ContactsAnswer {
    let made_now = held.made.len() - held.told;
    if made_now > 0 {
        // By Proton's own IDs, which Undo finds the contacts by.
        let mut remote = Vec::new();
        for id in &held.made[held.told..] {
            remote.extend(open.contact_remote_id(*id).await);
        }
        remember(inner, Undo::Imported { user_id: account.to_owned(), remote });
        held.told = held.made.len();
    }
    let refused_lines: Vec<String> = std::mem::take(&mut held.refused).iter().map(|skipped| words::card_line(skipped, None)).collect();
    let total = held.cards.len();
    let mut said = words::import_said(held.made.len(), 0, by_person, held.next, total, !refused_lines.is_empty(), stopped.as_ref());
    let mut offer = None;
    let mut retry = false;
    let mut keep = false;
    if let Some(error) = stopped.as_ref().filter(|error| undo::retry_helps(error)) {
        keep = true;
        if made_now > 0 {
            // Some were made: the rest are offered once the person has seen that.
            let (title, body) = words::import_stopped(held.made.len(), total - held.next, error);
            offer = Some(Question { title: title.to_owned(), words: body, confirm: "Try Again".to_owned(), cancel: "Not Now".to_owned(), destructive: false });
        } else {
            said = words::import_nothing_made(error);
            retry = true;
            offer = Some(Question { title: said.clone(), words: String::new(), confirm: "Try Again".to_owned(), cancel: "Not Now".to_owned(), destructive: false });
        }
    }
    let told = (offer.is_none() && !refused_lines.is_empty()).then(|| {
        let (title, words) = words::not_imported(&refused_lines);
        Note { title, words }
    });
    if keep {
        imports(inner).sessions.insert(session, held);
    }
    ContactsAnswer::ImportEnded { said, key: None, undo: undoable(inner), offer, told, retry }
}

// ---- Go To's commands over the Contacts window ----

/// Go To's command rows over the Contacts window as it stands (`facts`): decided by the core's table from what the
/// window selects and shows and from the stores, as GNOME's window decides them; the rows the Mac does now.
pub(super) async fn go_to_commands(inner: &Inner, facts: &ContactsFacts) -> Vec<crate::goto::Row> {
    let data = inner.views.contacts_now();
    let style = style_of(facts.style);
    let order = match facts.order {
        cera_wire::views::ListOrder::FirstName => crate::contacts::Order::FirstName,
        cera_wire::views::ListOrder::Surname => crate::contacts::Order::Surname,
    };
    let entries: Vec<&crate::contacts::Entry> = data.as_ref().map(|data| facts.selection.iter().filter_map(|key| data.entry(key)).collect()).unwrap_or_default();
    let first = entries.first();
    let title = first.map(|entry| entry.title(style));
    let one_account = first.map(|first| first.user_id.clone()).filter(|user| entries.iter().all(|entry| entry.user_id == *user));
    let editing = facts.editing;
    // The card is read: the only kind that can be changed (a save writes the whole card back).
    let mut can_edit = false;
    if let (Some(entry), 1, false) = (first, entries.len(), editing)
        && let Some((open, _)) = open_of(inner, &entry.user_id)
    {
        can_edit = matches!(open.stored_contact(entry.id).await, Ok(Some(read)) if read.is_complete());
    }
    let group_name = data.as_ref().and_then(|data| data.group_named(&facts.place));
    let context = crate::contacts_commands::Context {
        has_sidebar: true,
        sidebar: facts.sidebar,
        selected: title.as_deref(),
        has_address: entries.len() == 1 && first.is_some_and(|entry| !entry.emails.is_empty()),
        selected_count: entries.len(),
        can_edit,
        can_undo: !editing && undoable(inner),
        can_group: !editing && one_account.as_deref().is_some_and(|user| data.as_ref().is_some_and(|data| data.grouping(user))),
        mergeable: !editing && entries.len() > 1 && one_account.is_some(),
        can_make_groups: !editing && data.as_ref().is_some_and(|data| data.can_make_groups()),
        group: group_name.as_deref().filter(|_| !editing),
        order,
        style,
    };
    crate::contacts_commands::rows(crate::commands::Platform::Mac, &context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_one_account_are_numbers_and_of_two_are_refused() {
        assert_eq!(one_account(&["u1/3".to_owned(), "u1/7".to_owned()]), Ok(("u1".to_owned(), vec![3, 7])));
        assert!(one_account(&["u1/3".to_owned(), "u2/7".to_owned()]).is_err(), "never across accounts");
        assert!(one_account(&[]).is_err());
        assert!(one_account(&["nonsense".to_owned()]).is_err());
    }

    #[test]
    fn the_apps_file_limits_are_the_cores() {
        assert_eq!(cera_wire::messages::LONGEST_IMPORT_FILE, MAX_IMPORT_FILE as u64);
        assert_eq!(cera_wire::messages::LONGEST_KEY_FILE, MAX_KEY_FILE as u64);
    }

    #[test]
    fn a_pasted_text_fills_the_form_and_keeps_its_picture() {
        let now = ContactForm { picture: Some("data:image/jpeg;base64,QUJD".into()), ..ContactForm::default() };
        let ContactsAnswer::Pasted { form } = paste("Anna Berg anna@example.com +45 1234 5678 Acme", now.clone()) else { panic!("pasted") };
        assert_eq!(form.name, "Anna Berg");
        assert_eq!(form.emails, ["anna@example.com"]);
        assert_eq!(form.phones, ["+45 1234 5678"]);
        assert_eq!((form.first.as_str(), form.last.as_str()), ("Anna", "Berg"), "a new contact's parts are what the form shows");
        assert_eq!(form.picture, now.picture);
        let ContactsAnswer::Pasted { form } = paste("   ", now.clone()) else { panic!("pasted") };
        assert_eq!(form, now, "nothing pasted leaves the form as it is");
    }

    #[test]
    fn the_files_of_an_import_are_read_in_order_and_what_cannot_be_is_said() {
        let one = b"BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Anna\r\nEND:VCARD\r\n";
        let two = b"BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Old\r\nEND:VCARD\r\n";
        let files = [
            ImportFile { name: "a.vcf".into(), length: one.len() as u64, unreadable: None },
            ImportFile { name: "b.vcf".into(), length: 0, unreadable: Some("Permission denied".into()) },
            ImportFile { name: "c.vcf".into(), length: two.len() as u64, unreadable: None },
            ImportFile { name: "d.vcf".into(), length: (MAX_IMPORT_FILE + 1) as u64, unreadable: None },
        ];
        let tail: Vec<u8> = [&one[..], &two[..]].concat();
        let (cards, left) = read_files(&files, &tail);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].name, "Anna");
        assert_eq!(
            left,
            [
                "b.vcf: it could not be read: Permission denied",
                "“Old” in c.vcf: vCard 2.1 is not supported: only 3.0 and 4.0 are",
                "d.vcf: the file is larger than 10 MB: split it into smaller files"
            ]
        );
        let (none, short) = read_files(&files[..1], &[]);
        assert!(none.is_empty() && short[0].contains("did not arrive"), "{short:?}");
    }
}
