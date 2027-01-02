//! The Calendar app's booking pages (DESIGN.md, "Booking pages"; `crate::booking_form`): the pages under the
//! calendars in the sidebar, Copy Booking Link, Edit Booking Page…, Delete Booking Page… and New Booking Page…. A page's
//! dialog is a form the core holds for the app (`booking_form::Form`), changed field by field, checked and saved here
//! with GNOME's words; each asks Proton what GNOME's dialog asks for the same (`tests/core/guard.rs`): the list of pages
//! is read once with the calendars (kept a few minutes), a page once when it is opened to change, and a save is the
//! web calendar's own count.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::messages::{CalendarAnswer, Question, SheetEdit};

use super::Inner;
use super::calendar::zone_shown;
use super::calendar_edit::clock_of;
use crate::booking::{MayMake, UPGRADE_FOR_BOOKINGS};
use crate::booking_form::{self as words, AccountPages, Form};
use crate::calendar_sheets::refusal_words;
use crate::core::OpenAccount;

/// The booking dialogs open in the Calendar apps, by session (the same numbers as the calendars' sheets).
#[derive(Default)]
pub(super) struct Forms(Mutex<HashMap<u64, Arc<tokio::sync::Mutex<Opened>>>>);

struct Opened {
    form: Form,
    open: Arc<OpenAccount>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(words: impl Into<String>) -> CalendarAnswer {
    CalendarAnswer::Refused { words: words.into(), retry: false }
}

/// Whether `session` is a booking dialog's.
pub(super) fn holds(inner: &Inner, session: u64) -> bool {
    locked(&inner.booking_forms.0).contains_key(&session)
}

fn sheet_of(inner: &Inner, session: u64, form: &Form) -> CalendarAnswer {
    let clock = clock_of(inner, &zone_shown());
    CalendarAnswer::Sheet { sheet: form.sheet(session, &inner.serving.names, &clock) }
}

/// The account `user` of the calendars listed, and its pages as last read.
fn account_of(inner: &Inner, user: &str) -> Option<AccountPages> {
    inner.calendars.kept_bookings().and_then(|accounts| accounts.into_iter().find(|account| account.user_id == user))
}

/// What an event booked through a page says of it: the page's name where the list of pages is kept (read with the
/// calendars, so nothing is asked of Proton), else the line without it. None for an event not booked through a page.
pub(super) fn booked_line(inner: &Inner, user: &str, uid: Option<&str>) -> Option<String> {
    let uid = uid?;
    let name = account_of(inner, user).and_then(|account| account.pages.into_iter().find(|page| crate::booking::same_uid(&page.booking_uid, uid)).map(|page| page.name().to_owned()));
    Some(words::booked_words(name.as_deref()))
}

/// New Booking Page… (`calendar` the calendar chosen last, `<user>/<calendar>`, whose account comes first) or Edit
/// Booking Page… (`calendar` the page's `<user>/<page>`): the dialog.
pub(super) async fn open(inner: &Arc<Inner>, editing: bool, key: Option<&str>) -> CalendarAnswer {
    let Some(listed) = inner.calendars.listed() else { return CalendarAnswer::Nothing };
    let hint = key.and_then(|key| key.split_once('/')).map(|(user, id)| (user.to_owned(), id.to_owned()));
    let zone = zone_shown();
    let zone_name = zone.iana_name().unwrap_or("UTC").to_owned();
    let (user, details) = if editing {
        let Some((user, page_id)) = hint else { return CalendarAnswer::Nothing };
        let Some(account) = listed.iter().find(|account| account.user_id == user) else { return refused("That booking page is gone") };
        let name = account_of(inner, &user).and_then(|pages| pages.pages.into_iter().find(|page| page.id == page_id)).map(|page| page.name().to_owned()).unwrap_or_default();
        match account.open.booking_details(&page_id).await {
            Ok(details) => (user, Some(details)),
            Err(problem) => return refused(words::not_read(&name, &refusal_words(&problem))),
        }
    } else {
        let mut mays = Vec::new();
        for account in &listed {
            mays.push((account.user_id.clone(), account.open.may_make_booking_page().await.unwrap_or(MayMake::Upgrade)));
        }
        let chosen = hint.as_ref().map(|(user, _)| user.as_str());
        match words::account_for_new(chosen, &mays) {
            Some(user) => (user.to_owned(), None),
            None => return refused(UPGRADE_FOR_BOOKINGS),
        }
    };
    let Some(account) = listed.iter().find(|account| account.user_id == user) else { return CalendarAnswer::Nothing };
    let form = match Form::new(&user, account.calendars.clone(), details, &zone_name, inner.calendars.week_start()) {
        Ok(form) => form,
        Err(why) => return refused(why),
    };
    let session = inner.calendar_sheets.next_session();
    let answer = sheet_of(inner, session, &form);
    locked(&inner.booking_forms.0).insert(session, Arc::new(tokio::sync::Mutex::new(Opened { form, open: Arc::clone(&account.open) })));
    answer
}

fn form_of(inner: &Inner, session: u64) -> Option<Arc<tokio::sync::Mutex<Opened>>> {
    locked(&inner.booking_forms.0).get(&session).cloned()
}

pub(super) async fn edited(inner: &Arc<Inner>, session: u64, edit: SheetEdit) -> CalendarAnswer {
    let Some(form) = form_of(inner, session) else { return CalendarAnswer::Nothing };
    let mut opened = form.lock().await;
    match edit {
        SheetEdit::Set { field, value } => {
            opened.form.set(&field, &value);
        }
        SheetEdit::AddTime { .. } => opened.form.add_time(),
        SheetEdit::RemoveTime { at, .. } => opened.form.remove_time(at as usize),
        SheetEdit::SetTime { at, day, from, to, .. } => opened.form.set_time(at as usize, &day, &from, &to),
        SheetEdit::AddReminder { .. } | SheetEdit::RemoveReminder { .. } | SheetEdit::SetReminder { .. } => {}
    }
    sheet_of(inner, session, &opened.form)
}

pub(super) fn close(inner: &Inner, session: u64) {
    locked(&inner.booking_forms.0).remove(&session);
}

/// The dialog's action: checked as the web calendar checks, then made or saved; Proton's refusal comes back in the
/// sheet's banner and nothing typed is lost.
pub(super) async fn done(inner: &Arc<Inner>, session: u64) -> CalendarAnswer {
    let Some(form) = form_of(inner, session) else { return CalendarAnswer::Nothing };
    let mut opened = form.lock().await;
    let fields = opened.form.fields(opened.form.today());
    if let Some(problem) = fields.problem() {
        opened.form.banner = Some(problem);
        return sheet_of(inner, session, &opened.form);
    }
    let made = match opened.form.editing.clone() {
        Some(details) => opened.open.update_booking_page(&details, &fields).await,
        None => opened.open.create_booking_page(&fields).await,
    };
    match made {
        Ok(_) => {
            drop(opened);
            locked(&inner.booking_forms.0).remove(&session);
            // The core keeps the list as Proton now has it: the sidebar reads it again, nothing is asked.
            inner.calendars.bookings_changed();
            CalendarAnswer::Done { said: words::saved_said(&fields.title), undo: false, key: None, seconds: 0 }
        }
        Err(problem) => {
            opened.form.banner = Some(words::not_saved_said(&fields.title, &refusal_words(&problem)));
            sheet_of(inner, session, &opened.form)
        }
    }
}

/// An act of a page's row: Copy Booking Link answers the link and what to say once it is copied; Delete Booking Page…
/// asks first, and once answered yes deletes the page.
pub(super) async fn act(inner: &Arc<Inner>, key: &str, act: &str, confirmed: bool) -> CalendarAnswer {
    let Some((user, page_id)) = key.split_once('/') else { return CalendarAnswer::Nothing };
    let Some(account) = account_of(inner, user) else { return refused("That booking page is gone") };
    let Some(page) = account.pages.iter().find(|page| page.id == page_id).cloned() else { return refused("That booking page is gone") };
    match act {
        "copy-booking-link" | "copy" => CalendarAnswer::Copied { text: page.link.clone(), said: words::LINK_COPIED.to_owned() },
        "delete-booking-page" | "delete" => {
            if !confirmed {
                let (title, body) = words::delete_question(&page);
                return CalendarAnswer::Confirm {
                    question: Question { title, words: body, confirm: "Delete".into(), cancel: words::CANCEL.into(), destructive: true },
                    link: None,
                    said: None,
                    details: Vec::new(),
                };
            }
            let Some(listed) = inner.calendars.listed() else { return CalendarAnswer::Nothing };
            let Some(open) = listed.iter().find(|listed| listed.user_id == user).map(|listed| Arc::clone(&listed.open)) else { return CalendarAnswer::Nothing };
            match open.delete_booking_page(&page.id).await {
                Ok(()) => {
                    inner.calendars.bookings_changed();
                    CalendarAnswer::Done { said: words::DELETED.to_owned(), undo: false, key: None, seconds: 0 }
                }
                Err(problem) => refused(words::not_deleted(&refusal_words(&problem))),
            }
        }
        _ => CalendarAnswer::Nothing,
    }
}
