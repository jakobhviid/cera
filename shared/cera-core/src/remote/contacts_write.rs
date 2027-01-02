//! The Contacts app's changes (DESIGN.md, "The Contacts window"): a contact made, edited or deleted, put in a group or
//! taken out, a group made, renamed or deleted, and Undo of them. Each goes through the same calls GNOME's window
//! makes (`contacts::edit`, `contacts::groups`) and says what happened in the words GNOME's window uses
//! (`contacts::undo`, `contacts::form`); the app shows the form and the words, and decides none of them. Every one asks
//! Proton for what the person's own change needs and nothing more (ARCHITECTURE.md, "The request guard").

use std::sync::{Arc, PoisonError};
use std::time::Instant;

use cera_wire::messages::{ContactsAccount, ContactsAnswer, ContactsRequest, GroupColour, Question};
use cera_wire::views::NameStyle;

use super::Inner;
use crate::contacts::undo::{self, Kept, Undo};
use crate::contacts::{ContactFields, Style, UndoStanding, form, is_gone};
use crate::core::OpenAccount;
use crate::mail::MailError;

/// What the changes of contacts can take back (⌘Z): in the core, since the Mac's windows come and go.
pub(super) type Undos = Vec<Kept>;

pub(super) fn refused(words: impl Into<String>, retry: bool) -> ContactsAnswer {
    ContactsAnswer::Refused { words: words.into(), retry }
}

pub(super) fn failed(what: &str, error: &MailError) -> ContactsAnswer {
    refused(format!("{what}: {}", undo::why(error)), undo::retry_helps(error))
}

/// The open account `user_id`, and its label.
pub(super) fn open_of(inner: &Inner, user_id: &str) -> Option<(Arc<OpenAccount>, String)> {
    inner.accounts.borrow().iter().find(|served| served.account.user_id == user_id).and_then(|served| served.open.clone().map(|open| (open, served.label.clone())))
}

pub(super) fn accounts_open(inner: &Inner) -> Vec<(String, String)> {
    inner.accounts.borrow().iter().filter(|served| served.open.is_some()).map(|served| (served.account.user_id.clone(), served.label.clone())).collect()
}

/// A contact's key (`Entry::key`) as its account and number.
pub(super) fn contact_of(key: &str) -> Option<(&str, u64)> {
    let (user, id) = key.rsplit_once('/')?;
    Some((user, id.parse().ok()?))
}

/// A group's key (`sidebar::group_key`) as its account, found among those open, and its ID at Proton.
pub(super) fn group_of(inner: &Inner, key: &str) -> Option<(String, String)> {
    let rest = key.strip_prefix("group:")?;
    let accounts = inner.accounts.borrow();
    accounts.iter().find_map(|served| rest.strip_prefix(served.account.user_id.as_str()).and_then(|id| id.strip_prefix('/')).map(|id| (served.account.user_id.clone(), id.to_owned())))
}

pub(super) fn key_of(user: &str, id: u64) -> String {
    format!("{user}/{id}")
}

fn kept(inner: &Inner) -> std::sync::MutexGuard<'_, Undos> {
    inner.contact_undos.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What Undo has to take back now, with the changes of accounts no longer open forgotten.
pub(super) fn undoable(inner: &Inner) -> bool {
    let open: Vec<String> = accounts_open(inner).into_iter().map(|(user, _)| user).collect();
    let mut undos = kept(inner);
    undo::fresh(&mut undos, Instant::now(), |user| open.iter().any(|open| open == user));
    !undos.is_empty()
}

pub(super) fn remember(inner: &Inner, change: Undo) {
    undo::push(&mut kept(inner), change, Instant::now());
}

pub(super) async fn run(inner: &Inner, request: ContactsRequest, tail: Vec<u8>) -> super::contacts_files::Reply {
    use super::contacts_files as files;
    match request {
        ContactsRequest::NewFrom { name, address, pasted, account } => files::new_from(inner, &name, &address, pasted.as_deref(), account.as_deref()).into(),
        ContactsRequest::Paste { text, form } => files::paste(&text, form).into(),
        ContactsRequest::Pictures { keys } => files::pictures(inner, &keys).await.into(),
        ContactsRequest::SenderPictures { keys, dark } => files::sender_pictures(inner, &keys, dark).await.into(),
        ContactsRequest::Groups { keys, style } => files::groups(inner, &keys, style).await.into(),
        ContactsRequest::AddToGroup { keys, group } => files::add_to_group(inner, &keys, &group).await.into(),
        ContactsRequest::Duplicates => files::duplicates(inner).into(),
        ContactsRequest::Merge { sets, asked, style } => files::merge(inner, &sets, asked, style).await.into(),
        ContactsRequest::Share { key } => files::share(inner, &key).await.into(),
        ContactsRequest::Encryption { key, address, change } => files::encryption(inner, &key, &address, &change, tail).await.into(),
        ContactsRequest::ExportName { keys } => files::export_name(inner, &keys).into(),
        ContactsRequest::Export { keys, file } => files::export(inner, &keys, &file).await,
        ContactsRequest::ImportRead { files: chosen, hint } => files::import_read(inner, &chosen, hint.as_deref(), &tail).into(),
        ContactsRequest::ImportRun { session, account } => files::import_run(inner, session, &account).await.into(),
        ContactsRequest::ImportStop { session, account } => files::import_stop(inner, session, &account).await.into(),
        ContactsRequest::ImportCancel { session } => files::import_cancel(inner, session).into(),
        ContactsRequest::Words => super::contacts_window::words().into(),
        ContactsRequest::Menu { keys } => super::contacts_window::menu(inner, &keys).into(),
        ContactsRequest::OnlyIn { keys, delete, asked } => super::contacts_window::only_in(inner, &keys, delete, asked).await.into(),
        ContactsRequest::Onto { carried, onto, modifier } => super::contacts_window::onto(inner, &super::contacts_window::carried_keys(&carried), &onto, modifier).await.into(),
        other => run_changes(inner, other).await.into(),
    }
}

async fn run_changes(inner: &Inner, request: ContactsRequest) -> ContactsAnswer {
    match request {
        ContactsRequest::Form { key, account } => form_for(inner, key, account).await,
        ContactsRequest::AddAddress { key, address } => form_adding(inner, &key, &address).await,
        ContactsRequest::Save { account, id, shown, typed } => save(inner, &account, id, &shown, &typed).await,
        ContactsRequest::Delete { keys, asked, style } => delete(inner, keys, asked, style).await,
        ContactsRequest::SetGroup { key, group, member } => set_group(inner, &key, &group, member).await,
        ContactsRequest::GroupForm { group, account } => group_form(inner, group, account).await,
        ContactsRequest::SaveGroup { group, account, name, color } => save_group(inner, group, account, &name, &color).await,
        ContactsRequest::DeleteGroup { group, asked } => delete_group(inner, &group, asked).await,
        ContactsRequest::Undo { anyway } => take_back(inner, anyway).await,
        _ => refused("This change is not one the contacts make here", false),
    }
}

/// The fields of the contact `id` as the store has them, if it holds the whole card (the only kind that is edited, as
/// a save writes the whole card back).
async fn stored_fields(open: &OpenAccount, id: u64) -> Result<ContactFields, String> {
    match open.stored_contact(id).await {
        Ok(Some(read)) if read.is_complete() => Ok(ContactFields::from(read.card)),
        Ok(Some(read)) => Err(read.line().unwrap_or_else(|| "This card cannot be edited here".to_owned())),
        Ok(None) => Err("The contact's card has not been read yet".to_owned()),
        Err(error) => Err(undo::why(&error)),
    }
}

async fn form_for(inner: &Inner, key: Option<String>, account: Option<String>) -> ContactsAnswer {
    if let Some(key) = key {
        let Some((user, id)) = contact_of(&key) else { return refused("That contact is not there", false) };
        let Some((open, label)) = open_of(inner, user) else { return refused(format!("{user} is not signed in"), false) };
        return match stored_fields(&open, id).await {
            Ok(fields) => ContactsAnswer::Form {
                account: user.to_owned(),
                id: Some(id),
                title: "Edit Contact".to_owned(),
                form: form::of(&fields),
                accounts: vec![ContactsAccount { user_id: user.to_owned(), label }],
                note: None,
                paste: None,
            },
            Err(words) => refused(words, false),
        };
    }
    // Save Contacts In's account first when it is open, else the one asked for, else the first.
    let accounts = super::contacts_files::ordered(inner, account.as_deref());
    if accounts.is_empty() {
        return refused("No account is signed in, so a contact cannot be made", false);
    }
    ContactsAnswer::Form { account: accounts[0].user_id.clone(), id: None, title: "New Contact".to_owned(), form: form::of(&ContactFields::default()), accounts, note: None, paste: Some(super::contacts_files::paste_box()) }
}

/// Add to Existing Contact…: the contact `key`'s form with `address` as one more email, as GNOME's Contacts window
/// opens it; refused, in the words GNOME's toast says, where the contact has it already. Reads the store only.
async fn form_adding(inner: &Inner, key: &str, address: &str) -> ContactsAnswer {
    let Some((user, id)) = contact_of(key) else { return refused("That contact is not in your contacts", false) };
    let Some((open, label)) = open_of(inner, user) else { return refused(format!("{user} is not signed in"), false) };
    let fields = match stored_fields(&open, id).await {
        Ok(fields) => fields,
        Err(words) => return refused(words, false),
    };
    let Some(added) = fields.with_email_added(address) else {
        return refused(format!("{} has that address already", fields.display_name()), false);
    };
    ContactsAnswer::Form {
        account: user.to_owned(),
        id: Some(id),
        title: "Edit Contact".to_owned(),
        form: form::of(&added),
        accounts: vec![ContactsAccount { user_id: user.to_owned(), label }],
        note: None,
        paste: None,
    }
}

async fn save(inner: &Inner, user: &str, id: Option<u64>, shown: &form::ContactForm, typed: &form::ContactForm) -> ContactsAnswer {
    let Some((open, _)) = open_of(inner, user) else { return refused("The account was signed out, so this change cannot be saved", false) };
    let base = match id {
        Some(id) => match stored_fields(&open, id).await {
            Ok(fields) => fields,
            Err(words) => return refused(words, false),
        },
        None => ContactFields::default(),
    };
    let fields = match form::read_back(typed, &base) {
        Ok(fields) => fields,
        Err(problem) => return refused(problem, false),
    };
    // A new contact has no form to compare with: what was shown is an empty one.
    let before = match id {
        Some(_) => match form::read_back(shown, &base) {
            Ok(fields) => fields,
            Err(problem) => return refused(problem, false),
        },
        None => ContactFields::default(),
    };
    if id.is_some() && fields == before {
        return ContactsAnswer::Unchanged;
    }
    let done = match id {
        Some(id) => open.update_contact(id, &before, &fields).await.map(|()| (id, before)),
        None => open.create_contact(&fields).await.map(|id| (id, ContactFields::default())),
    };
    match done {
        Ok((made, before)) => {
            let change = match id {
                Some(_) => Undo::Edit { user_id: user.to_owned(), id: made, before: Box::new(before), after: Box::new(fields) },
                None => Undo::Made { user_id: user.to_owned(), id: made, fields: Box::new(fields) },
            };
            remember(inner, change);
            ContactsAnswer::Done { said: if id.is_some() { "Contact saved" } else { "Contact added" }.to_owned(), key: Some(key_of(user, made)), undo: undoable(inner) }
        }
        Err(error) if is_gone(&error) && id.is_some() => refused("This contact was deleted on another device, so it cannot be saved", false),
        Err(error) => failed("The contact could not be saved", &error),
    }
}

async fn delete(inner: &Inner, keys: Vec<String>, asked: bool, style: NameStyle) -> ContactsAnswer {
    let mut by_account: Vec<(String, Arc<OpenAccount>, Vec<u64>)> = Vec::new();
    let mut names = Vec::new();
    let data = inner.views.contacts_now();
    for key in &keys {
        let Some((user, id)) = contact_of(key) else { continue };
        let Some((open, _)) = open_of(inner, user) else { continue };
        let style = match style {
            NameStyle::FirstLast => Style::FirstLast,
            NameStyle::LastFirst => Style::LastFirst,
        };
        names.push(data.as_ref().and_then(|data| data.entry(key)).map(|entry| entry.title(style)).unwrap_or_else(|| "Contact".to_owned()));
        match by_account.iter_mut().find(|(kept, ..)| kept == user) {
            Some((.., ids)) => ids.push(id),
            None => by_account.push((user.to_owned(), open, vec![id])),
        }
    }
    if names.is_empty() {
        return refused("Those contacts are not there any more", false);
    }
    let (heading, body, done) = undo::delete_words(&names);
    if !asked {
        return ContactsAnswer::Ask { question: Question { title: heading, words: body.to_owned(), confirm: "Delete".to_owned(), cancel: "Cancel".to_owned(), destructive: true } };
    }
    // What Undo would take back of these contacts is gone with them.
    kept(inner).retain(|kept| {
        let (user, id) = kept.undo.contact();
        !by_account.iter().any(|(account, _, ids)| account == user && ids.contains(&id))
    });
    let mut waiting = false;
    let mut offline = false;
    for (_, open, ids) in &by_account {
        match open.delete_contacts(ids).await {
            Ok(queued) => {
                if open.offline() {
                    // Offline, the SDK's queue holds the deletion and sends it once the account is back.
                    offline = true;
                    continue;
                }
                match queued.done_or_waiting(undo::PROTON_WAITS).await {
                    Ok(crate::actions::Waited::Done) => {}
                    Ok(crate::actions::Waited::Waiting) => waiting = true,
                    // The SDK puts the contacts back in the store when Proton refuses.
                    Err(error) => return refused(format!("Proton did not delete the contacts: {}", undo::why(&error)), false),
                }
            }
            Err(error) => return failed("The contacts could not be deleted", &error),
        }
    }
    let said = if offline {
        format!("{done} here; {}", undo::WAITING_OFFLINE)
    } else if waiting {
        format!("{done} here; {}", undo::WAITING_SLOW)
    } else {
        done
    };
    ContactsAnswer::Done { said, key: None, undo: undoable(inner) }
}

async fn set_group(inner: &Inner, key: &str, group: &str, member: bool) -> ContactsAnswer {
    let Some((user, id)) = contact_of(key) else { return refused("That contact is not there", false) };
    let Some((open, _)) = open_of(inner, user) else { return refused("The account was signed out", false) };
    let Some((group_user, group_id)) = group_of(inner, group) else { return refused("That group is not there", false) };
    if group_user != user {
        return refused("A contact joins only the groups of its own account", false);
    }
    let addresses = match open.stored_contact(id).await {
        Ok(Some(read)) => read.card.emails.clone(),
        Ok(None) => return refused("The contact's card has not been read yet", false),
        Err(error) => return failed("The group could not be changed", &error),
    };
    let name = open.contact_groups().await.ok().and_then(|groups| groups.into_iter().find(|candidate| candidate.id == group_id)).map(|found| found.name).unwrap_or_default();
    match open.set_contact_group(id, &group_id, &addresses, member).await {
        Ok(()) => {
            remember(inner, Undo::Group { user_id: user.to_owned(), id, group: group_id, addresses, joined: member });
            let said = if member { format!("Added to “{name}”") } else { format!("Removed from “{name}”") };
            ContactsAnswer::Done { said, key: None, undo: undoable(inner) }
        }
        Err(error) => failed("The group could not be changed", &error),
    }
}

fn colours() -> Vec<GroupColour> {
    crate::places::palette().into_iter().map(|(words, hex)| GroupColour { words: words.to_owned(), hex: hex.to_owned() }).collect()
}

async fn group_form(inner: &Inner, group: Option<String>, account: Option<String>) -> ContactsAnswer {
    if let Some(key) = group {
        let Some((user, id)) = group_of(inner, &key) else { return refused("That group is not there", false) };
        let Some((open, _)) = open_of(inner, &user) else { return refused("The account was signed out", false) };
        let found = open.contact_groups().await.ok().and_then(|groups| groups.into_iter().find(|candidate| candidate.id == id));
        let Some(found) = found else { return refused("That group is not there", false) };
        return ContactsAnswer::GroupForm { account: user, title: "Rename Group".to_owned(), name: found.name, color: crate::places::nearest_colour(&found.color), colours: colours() };
    }
    let accounts = accounts_open(inner);
    let user = account.filter(|asked| accounts.iter().any(|(user, _)| user == asked)).or_else(|| accounts.first().map(|(user, _)| user.clone()));
    let Some(user) = user else { return refused("No account is signed in", false) };
    let first = crate::places::palette().first().map(|(_, hex)| (*hex).to_owned()).unwrap_or_default();
    ContactsAnswer::GroupForm { account: user, title: "New Group".to_owned(), name: String::new(), color: first, colours: colours() }
}

async fn save_group(inner: &Inner, group: Option<String>, account: Option<String>, name: &str, color: &str) -> ContactsAnswer {
    let name = name.trim();
    if name.is_empty() {
        return refused("A group needs a name", false);
    }
    let (user, id) = match (&group, &account) {
        (Some(key), _) => match group_of(inner, key) {
            Some((user, id)) => (user, Some(id)),
            None => return refused("That group is not there", false),
        },
        (None, Some(user)) => (user.clone(), None),
        (None, None) => return refused("Which account is the group for?", false),
    };
    let Some((open, _)) = open_of(inner, &user) else { return refused("The account was signed out", false) };
    let done = match &id {
        Some(id) => open.edit_contact_group(id, name, color).await.map(|()| id.clone()),
        None => open.create_contact_group(name, color).await,
    };
    match done {
        Ok(made) => {
            let said = if id.is_some() { format!("Group renamed “{name}”") } else { format!("Group “{name}” made") };
            ContactsAnswer::Done { said, key: Some(crate::contacts::sidebar::group_key(&user, &made)), undo: undoable(inner) }
        }
        Err(error) => failed("The group could not be saved", &error),
    }
}

async fn delete_group(inner: &Inner, group: &str, asked: bool) -> ContactsAnswer {
    let Some((user, id)) = group_of(inner, group) else { return refused("That group is not there", false) };
    let Some((open, _)) = open_of(inner, &user) else { return refused("The account was signed out", false) };
    let name = open.contact_groups().await.ok().and_then(|groups| groups.into_iter().find(|candidate| candidate.id == id)).map(|found| found.name).unwrap_or_default();
    if !asked {
        return ContactsAnswer::Ask {
            question: Question {
                title: format!("Delete Group “{name}”?"),
                words: "The group is removed from your Proton account. Its contacts stay, in no group. This cannot be undone.".to_owned(),
                confirm: "Delete".to_owned(),
                cancel: "Cancel".to_owned(),
                destructive: true,
            },
        };
    }
    match open.delete_contact_group(&id).await {
        Ok(()) => ContactsAnswer::Done { said: format!("Group “{name}” deleted"), key: None, undo: undoable(inner) },
        Err(error) => failed("The group could not be deleted", &error),
    }
}

async fn take_back(inner: &Inner, anyway: bool) -> ContactsAnswer {
    if !undoable(inner) {
        return refused(undo::NOTHING_TO_UNDO, false);
    }
    let Some(last) = kept(inner).last().cloned() else { return refused(undo::NOTHING_TO_UNDO, false) };
    let Some((open, _)) = open_of(inner, last.undo.contact().0) else { return refused(undo::ACCOUNT_GONE, false) };
    if !anyway {
        match undo::standing(&open, &last.undo).await {
            UndoStanding::AsLeft => {}
            UndoStanding::Gone => {
                kept(inner).pop();
                return refused(undo::CONTACT_GONE, false);
            }
            UndoStanding::Changed => {
                let (title, words) = undo::ask_words(matches!(last.undo, Undo::Made { .. }));
                return ContactsAnswer::Ask { question: Question { title: title.to_owned(), words: words.to_owned(), confirm: "Undo Anyway".to_owned(), cancel: "Cancel".to_owned(), destructive: true } };
            }
        }
    }
    kept(inner).pop();
    match undo::take_back(&open, last.undo.clone()).await {
        Ok(_) => ContactsAnswer::Done { said: undo::UNDONE.to_owned(), key: None, undo: undoable(inner) },
        Err(error) => {
            // What could not be taken back may be asked again where trying again helps.
            if undo::retry_helps(&error) {
                kept(inner).push(last);
            }
            failed("The change could not be undone", &error)
        }
    }
}
