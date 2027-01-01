//! The Contacts app's own words, its rows' menus for several chosen, "Only in Work"'s Bring In and Delete…, and contacts
//! dropped on the sidebar (DESIGN.md, "The Contacts window", "Accounts"; docs/design/drag-and-drop.md, 6). The rules and
//! the words are the core's (`contacts::window`, `contacts::bond::say`, `drag::cards_onto`), as GNOME's window reads
//! them; the Mac's app draws them.
//!
//! **What asks Proton:** Bring In and Delete… are the bond's own acts (`remote::sync::only_in`), a copy to another
//! account is `OpenAccount::copy_contacts_to` (and one request more to join a group there), a join is Add to Group's
//! one request; `tests/core/requests.rs` counts each. The words and the menus read the store only.

use std::collections::HashSet;

use cera_wire::drag::DragModifier;
use cera_wire::messages::{ContactsAnswer, ContactsFormWords, ContactsWords, Question};
use cera_wire::views::MenuItem;

use super::Inner;
use super::contacts_write::{contact_of, open_of, refused, remember, undoable};
use crate::contacts::bond::say;
use crate::contacts::undo::Undo;
use crate::contacts::window::{self, form};
use crate::contacts::{Style, words};
use crate::drag::{self, Carry, Modifier, Origin, Outcome};

/// The words of the window's own controls.
pub(super) fn words() -> ContactsAnswer {
    let text = |words: &str| words.to_owned();
    ContactsAnswer::Words {
        words: ContactsWords {
            window: text(window::WINDOW),
            search: text(window::SEARCH),
            add: text(window::ADD),
            new_contact: text(window::NEW_CONTACT),
            new_group: text(window::NEW_GROUP),
            edit: text(window::EDIT),
            done: text(window::DONE),
            cancel: text(window::CANCEL),
            save: text(window::SAVE),
            ok: text(window::OK),
            undo: text(window::UNDO),
            try_again: text(window::TRY_AGAIN),
            stop: text(window::STOP),
            stopping: text(window::STOPPING),
            merge: text(window::MERGE_ONE),
            merge_all: text(window::MERGE_ALL),
            no_contact_selected: text(window::NO_CONTACT_SELECTED),
            bring_in: text(say::BRING_IN),
            delete_own: text(window::DELETE_OWN),
            show_all_waits: text(window::SHOW_ALL_WAITS),
            form: ContactsFormWords {
                account: text(form::ACCOUNT),
                name: text(form::NAME),
                name_parts: text(form::NAME_PARTS),
                prefix: text(form::PREFIX),
                first: text(form::FIRST),
                middle: text(form::MIDDLE),
                last: text(form::LAST),
                suffix: text(form::SUFFIX),
                email: text(form::EMAIL),
                add_email: text(form::ADD_EMAIL),
                phone: text(form::PHONE),
                add_phone: text(form::ADD_PHONE),
                address: text(form::ADDRESS),
                street: text(form::STREET),
                postal_code: text(form::POSTAL_CODE),
                city: text(form::CITY),
                region: text(form::REGION),
                country: text(form::COUNTRY),
                add_address: text(form::ADD_ADDRESS),
                remove_address: text(form::REMOVE_ADDRESS),
                work: text(form::WORK),
                job_title: text(form::JOB_TITLE),
                role: text(form::ROLE),
                company: text(form::COMPANY),
                department: text(form::DEPARTMENT),
                dates: text(form::DATES),
                birthday: text(form::BIRTHDAY),
                birthday_prompt: text(form::BIRTHDAY_PROMPT),
                anniversary: text(form::ANNIVERSARY),
                website: text(form::WEBSITE),
                add_website: text(form::ADD_WEBSITE),
                other: text(form::OTHER),
                nickname: text(form::NICKNAME),
                add_nickname: text(form::ADD_NICKNAME),
                gender: text(form::GENDER),
                language: text(form::LANGUAGE),
                add_language: text(form::ADD_LANGUAGE),
                time_zone: text(form::TIME_ZONE),
                add_time_zone: text(form::ADD_TIME_ZONE),
                notes: text(form::NOTES),
                remove: text(form::REMOVE),
                choose_photo: text(form::CHOOSE_PHOTO),
                remove_photo: text(form::REMOVE_PHOTO),
            },
            commands: window::MENU_ITEMS
                .iter()
                .map(|item| MenuItem { title: item.title.to_owned(), command: Some(item.command.to_owned()), ..MenuItem::default() })
                .collect(),
        },
    }
}

/// The rows' menu with the contacts `keys` chosen, and what the card's place says of them.
pub(super) fn menu(inner: &Inner, keys: &[String]) -> ContactsAnswer {
    let chosen = inner.views.contacts_now().map(|data| data.chosen(keys)).unwrap_or_default();
    ContactsAnswer::Menu { menu: super::contacts::row_commands(&chosen), selected: window::selected(chosen.count) }
}

/// The account of `keys` and their numbers, all of one account; none where they are of several or none.
fn of_one_account(keys: &[String]) -> Option<(String, Vec<u64>)> {
    let mut user: Option<&str> = None;
    let mut ids = Vec::new();
    for key in keys {
        let (account, id) = contact_of(key)?;
        if user.is_some_and(|first| first != account) {
            return None;
        }
        user = Some(account);
        ids.push(id);
    }
    user.map(|user| (user.to_owned(), ids))
}

/// Bring In or Delete… of the contacts `keys`, all only in one follower: Delete… asks first.
pub(super) async fn only_in(inner: &Inner, keys: &[String], delete: bool, asked: bool) -> ContactsAnswer {
    let Some((follower, ids)) = of_one_account(keys).filter(|(_, ids)| !ids.is_empty()) else { return refused(window::NONE_ONLY_IN, false) };
    if !inner.views.contacts_now().is_some_and(|data| data.follows(&follower)) {
        return refused(window::NONE_ONLY_IN, false);
    }
    let follower_label = match super::sync::only_in_labels(inner, &follower) {
        Ok((label, _)) => label,
        Err(words) => return refused(words, false),
    };
    if delete && !asked {
        return ContactsAnswer::Ask {
            question: Question {
                title: say::delete_heading(&follower_label, ids.len()),
                words: say::DELETE_BODY_HERE.to_owned(),
                confirm: window::DELETE_CONFIRM.to_owned(),
                cancel: window::CANCEL.to_owned(),
            },
        };
    }
    match super::sync::only_in(inner, &follower, &ids, delete).await {
        Ok(said) => ContactsAnswer::Done { said, key: None, undo: undoable(inner) },
        Err(words) => refused(words, false),
    }
}

/// The contacts' keys among Cera's items `carried`, as the pasteboard holds them.
pub(super) fn carried_keys(carried: &[String]) -> Vec<String> {
    carried.iter().filter_map(|item| cera_wire::drag::Carried::read(item)).filter(|item| item.kind == cera_wire::drag::DragKind::Contacts).map(|item| item.key).collect()
}

fn modifier_of(held: DragModifier) -> Modifier {
    match held {
        DragModifier::Plain => Modifier::Plain,
        DragModifier::Copy => Modifier::Copy,
        DragModifier::Move => Modifier::Move,
    }
}

/// What the contacts `keys` do dropped on the sidebar's row `onto` with `held`: the rule's outcome, the account of the
/// row and the group's ID at Proton where the row is a group.
fn outcome(inner: &Inner, keys: &[String], onto: &str, held: DragModifier) -> Result<(Outcome, String, Option<String>, String), String> {
    let data = inner.views.contacts_now().ok_or_else(|| window::NOT_READ.to_owned())?;
    let (user, group, target) = data.drop_target(onto).ok_or_else(|| window::ROW_GONE.to_owned())?;
    let from: HashSet<&str> = keys.iter().filter_map(|key| contact_of(key).map(|(account, _)| account)).collect();
    let origin = match from.iter().next() {
        Some(first) if from.len() == 1 && *first == user => Origin::Same,
        Some(_) if from.len() == 1 => Origin::Other,
        _ => Origin::Mixed,
    };
    Ok((drag::cards_onto(keys.len(), origin, &target, modifier_of(held)), user, group, target.account))
}

/// What a drop of the contacts `keys` on `onto` would do, said while they hover; or why not.
pub(super) fn over(inner: &Inner, keys: &[String], onto: &str, held: DragModifier) -> Result<String, String> {
    match outcome(inner, keys, onto, held)?.0 {
        Outcome::Do(_, words) => Ok(words),
        Outcome::Refused(why) => Err(why),
    }
}

/// The contacts `keys` dropped on `onto`: joined to the group of their own account, or copied to another account (and
/// joined to its group there); Undo takes either back.
pub(super) async fn onto(inner: &Inner, keys: &[String], onto: &str, held: DragModifier) -> ContactsAnswer {
    let (outcome, user, group, account) = match outcome(inner, keys, onto, held) {
        Ok(found) => found,
        Err(why) => return refused(why, false),
    };
    match outcome {
        Outcome::Refused(why) => refused(why, false),
        Outcome::Do(Carry::Join, _) => super::contacts_files::add_to_group(inner, keys, onto).await,
        Outcome::Do(_, _) => copy(inner, keys, &user, group.as_deref(), &account).await,
    }
}

/// Copies the contacts `keys` (all of one account) into `user`'s account, `account` its label, joining `group` there;
/// the originals untouched, as GNOME's drop does (`linux/cera/src/contacts/drops.rs`).
async fn copy(inner: &Inner, keys: &[String], user: &str, group: Option<&str>, account: &str) -> ContactsAnswer {
    let Some((from, ids)) = of_one_account(keys) else { return refused(words::COPY_ACROSS_MIXED, false) };
    let (Some((source, _)), Some((into, _))) = (open_of(inner, &from), open_of(inner, user)) else { return refused(words::COPY_ACCOUNT_GONE, false) };
    let data = inner.views.contacts_now();
    let first = keys.first().and_then(|key| data.as_ref().and_then(|data| data.entry(key))).map(|entry| entry.title(Style::FirstLast)).unwrap_or_default();
    let group_name = group.and_then(|id| data.as_ref().and_then(|data| data.group_name(user, id)));
    let copied = match source.copy_contacts_to(&ids, &into).await {
        Ok(copied) => copied,
        Err(error) => return refused(words::copy_failed(&error), crate::contacts::undo::retry_helps(&error)),
    };
    let joined = match (group, copied.made.is_empty()) {
        (Some(group), false) => into.add_contacts_to_group(&copied.made, group).await.map(|_| ()),
        _ => Ok(()),
    };
    let mut remote = Vec::new();
    for id in &copied.made {
        remote.extend(into.contact_remote_id(*id).await);
    }
    if !copied.made.is_empty() {
        remember(inner, Undo::Imported { user_id: user.to_owned(), remote });
    }
    let said = words::copied_said(&copied, &first, account, group_name.as_deref(), joined.as_ref().err());
    if copied.made.is_empty() {
        return refused(said, copied.stopped.as_ref().is_some_and(crate::contacts::undo::retry_helps));
    }
    ContactsAnswer::Done { said, key: None, undo: undoable(inner) }
}
