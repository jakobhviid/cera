//! Share Calendar…'s sheet in the Calendar apps (DESIGN.md, "Calendars, Proton's extras"): a session per sheet open,
//! holding the calendar's sharing as read once, changed as each change Proton takes, as GNOME's dialog keeps it. Every
//! word is `calendar_share`'s and every request `calendar::sharing`'s: the sharing read once as the sheet opens (three
//! requests; none on a free plan, which gets the web calendar's upgrade notice), and one request or so per change, as
//! GNOME's dialog asks (`tests/core/guard.rs`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::messages::{CalendarAnswer, ShareEdit};

use super::Inner;
use crate::calendar::{CalendarKind, LinkAccess, Sharing};
use crate::calendar_share as words;
use crate::core::OpenAccount;

/// The Share sheets open, by session.
#[derive(Default)]
pub(super) struct Shares {
    next: AtomicU64,
    open: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<Opened>>>>,
}

/// One sheet: its calendar, the sharing as it stands, and the access chosen for a new link.
struct Opened {
    open: Arc<OpenAccount>,
    calendar_id: String,
    name: String,
    sharing: Sharing,
    link_access: LinkAccess,
}

fn refused(words: impl Into<String>) -> CalendarAnswer {
    CalendarAnswer::Refused { words: words.into(), retry: false }
}

/// Share Calendar… for `calendar` (`<user>/<calendar>`): the sheet with its people and links, or the upgrade notice.
pub(super) async fn open(inner: &Arc<Inner>, calendar: &str) -> CalendarAnswer {
    let Some((user_id, calendar_id)) = calendar.split_once('/') else { return refused("That calendar is gone") };
    let Some(account) = inner.calendars.listed().unwrap_or_default().into_iter().find(|account| account.user_id == user_id) else { return refused("That calendar is gone") };
    let Some(info) = account.calendars.iter().find(|each| each.id == calendar_id).cloned() else { return refused("That calendar is gone") };
    if info.kind != CalendarKind::Mine {
        return refused(words::ONLY_OWN);
    }
    let shares = &inner.calendar_shares;
    let session = shares.next.fetch_add(1, Ordering::Relaxed) + 1;
    let read = async {
        if !account.open.can_share_calendars().await? {
            return Ok(None);
        }
        account.open.calendar_sharing(calendar_id).await.map(Some)
    };
    match read.await {
        Ok(Some(sharing)) => {
            let link_access = words::LINK_CHOICES[0];
            let sheet = words::sheet(session, &info.name, &sharing, link_access, None);
            let opened = Opened { open: Arc::clone(&account.open), calendar_id: calendar_id.to_owned(), name: info.name.clone(), sharing, link_access };
            shares.open.lock().unwrap_or_else(PoisonError::into_inner).insert(session, Arc::new(tokio::sync::Mutex::new(opened)));
            CalendarAnswer::Share { sheet, said: None, copy: None }
        }
        Ok(None) => CalendarAnswer::Share { sheet: words::upgrade_sheet(session, &info.name, calendar_id), said: None, copy: None },
        Err(problem) => refused(words::unread(&info.name, &crate::calendar_sheets::refusal_words(&problem))),
    }
}

/// A change in the sheet `session`: made at Proton, then the sheet as it now stands with what to say; or the sheet with
/// Proton's refusal in its banner.
pub(super) async fn edit(inner: &Arc<Inner>, session: u64, edit: ShareEdit) -> CalendarAnswer {
    let Some(opened) = inner.calendar_shares.open.lock().unwrap_or_else(PoisonError::into_inner).get(&session).map(Arc::clone) else {
        return refused("That sheet is closed");
    };
    let mut opened = opened.lock().await;
    let opened = &mut *opened;
    let (open, id) = (Arc::clone(&opened.open), opened.calendar_id.clone());
    let mut copy = None;
    let done: Result<Option<String>, String> = match edit {
        ShareEdit::Invite { emails, access } => {
            let emails = words::addresses(&emails);
            if emails.is_empty() {
                Err(words::ENTER_ADDRESS.to_owned())
            } else {
                match open.share_calendar(&id, &emails, words::access_of(&access)).await {
                    Ok(invited) => {
                        let said = words::added_said(invited.len());
                        opened.sharing.people.extend(invited);
                        Ok(Some(said.to_owned()))
                    }
                    Err(problem) => Err(crate::calendar_sheets::refusal_words(&problem)),
                }
            }
        }
        ShareEdit::Access { person, access } => match opened.sharing.people.iter().find(|kept| kept.id == person).cloned() {
            Some(person) => {
                let access = words::access_of(&access);
                match open.change_access(&id, &person, access).await {
                    Ok(()) => {
                        if let Some(kept) = opened.sharing.people.iter_mut().find(|kept| kept.id == person.id) {
                            kept.access = access;
                        }
                        Ok(Some(words::access_changed_said(&person.email)))
                    }
                    Err(problem) => Err(crate::calendar_sheets::refusal_words(&problem)),
                }
            }
            None => Ok(None),
        },
        ShareEdit::Stop { person } => match opened.sharing.people.iter().find(|kept| kept.id == person).cloned() {
            Some(person) => match open.stop_sharing(&id, &person).await {
                Ok(()) => {
                    opened.sharing.people.retain(|kept| kept.id != person.id);
                    Ok(Some(words::remove_words(person.standing).1.to_owned()))
                }
                Err(problem) => Err(crate::calendar_sheets::refusal_words(&problem)),
            },
            None => Ok(None),
        },
        ShareEdit::MakeLink { access, label } => {
            let access = words::link_access_of(&access);
            match open.make_link(&id, access, &label).await {
                Ok(link) => {
                    copy = Some(link.link.clone()).filter(|link| !link.is_empty());
                    opened.sharing.links.push(link);
                    Ok(Some(words::LINK_CREATED.to_owned()))
                }
                Err(problem) => Err(crate::calendar_sheets::refusal_words(&problem)),
            }
        }
        ShareEdit::Label { link, label } => {
            let had = opened.sharing.links.iter().find(|kept| kept.id == link).is_some_and(|kept| kept.label.is_some());
            let label = label.trim_end().to_owned();
            match words::label_said(had, label.is_empty()) {
                None => Ok(None),
                Some(said) => match open.relabel_link(&id, &link, &label).await {
                    Ok(()) => {
                        if let Some(kept) = opened.sharing.links.iter_mut().find(|kept| kept.id == link) {
                            kept.label = (!label.is_empty()).then_some(label);
                        }
                        Ok(Some(said.to_owned()))
                    }
                    Err(problem) => Err(crate::calendar_sheets::refusal_words(&problem)),
                },
            }
        }
        ShareEdit::DeleteLink { link } => match open.delete_link(&id, &link).await {
            Ok(()) => {
                opened.sharing.links.retain(|kept| kept.id != link);
                Ok(Some(words::LINK_DELETED.to_owned()))
            }
            Err(problem) => Err(crate::calendar_sheets::refusal_words(&problem)),
        },
        ShareEdit::LinkAccess { access } => {
            opened.link_access = words::link_access_of(&access);
            Ok(None)
        }
    };
    let (banner, said) = match done {
        Ok(said) => (None, said),
        Err(why) => (Some(why), None),
    };
    let sheet = words::sheet(session, &opened.name, &opened.sharing, opened.link_access, banner);
    CalendarAnswer::Share { sheet, said, copy }
}

/// The sheet `session` closed.
pub(super) fn close(inner: &Arc<Inner>, session: u64) -> CalendarAnswer {
    inner.calendar_shares.open.lock().unwrap_or_else(PoisonError::into_inner).remove(&session);
    CalendarAnswer::Nothing
}
