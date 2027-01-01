//! Where the person was in an app's window, kept across runs and given back at its next opening (`cera_wire::kept`;
//! DESIGN.md, "Where the windows were is kept"; `crate::windows` decides what is kept and how a place is found again,
//! the same file's meaning on both platforms). The Mac's windows keep their own frame through AppKit; the place inside
//! is the core's, so a restart after an update and a plain start both put the person back.
//!
//! A place that cannot be found again (a folder deleted, an account no longer open, a message or a contact gone) is
//! left out, and the window opens on its first place. Nothing here asks Proton for anything: it reads what the stores
//! hold, as the windows do.

use std::sync::Arc;
use std::time::Duration;

use cera_calendar::view::View;
use cera_wire::calendar::CalendarView;
use cera_wire::kept::KeptRequest;
use cera_wire::messages::Route;

use super::Inner;
use crate::windows::{CalendarPlace, ContactAt, ContactsPlace, GroupAt, MailPlace, Shown, Windows, kept_wire_key, wire_key_from_kept};

/// How long the Contacts window's restore waits for the stores to be read before it restores nothing.
const CONTACTS_WAIT: Duration = Duration::from_secs(5);

/// Runs `change` on what is kept, and keeps the result on this computer (whole or not at all); none where there is no
/// folder to keep it in.
pub(super) fn keeping<T>(inner: &Inner, change: impl FnOnce(&mut Windows) -> T) -> Option<T> {
    let path = inner.serving.data.as_ref()?.join(crate::windows::FILE);
    let mut kept = inner.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let windows = kept.get_or_insert_with(|| Windows::load(&path));
    let result = change(windows);
    if let Err(error) = windows.save(&path) {
        tracing::info!(%error, "where the windows were could not be kept");
    }
    Some(result)
}

/// What is kept of where the windows were.
pub(super) fn kept(inner: &Inner) -> Option<Windows> {
    let path = inner.serving.data.as_ref()?.join(crate::windows::FILE);
    let mut kept = inner.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Some(kept.get_or_insert_with(|| Windows::load(&path)).clone())
}

/// What an app says of where its window is now: kept, at once and in the order said (a small file, written whole).
pub(super) fn keep(inner: &Inner, request: KeptRequest) {
    match request {
        KeptRequest::Mail { list, shown } => {
            let shown = shown.as_deref().and_then(super::mailbox::read_key).map(|(account, _, conversation, id)| Shown { account: account.to_owned(), id, conversation });
            let list = list.as_deref().and_then(kept_wire_key);
            keeping(inner, |windows| windows.set_mail(Some(MailPlace { list, shown })));
        }
        KeptRequest::Calendar { view, date } => {
            let Ok(date) = date.parse::<jiff::civil::Date>() else { return };
            let view = match view {
                CalendarView::Day => View::Day,
                CalendarView::Week => View::Week,
                CalendarView::Month => View::Month,
                CalendarView::Year => View::Year,
            };
            keeping(inner, |windows| windows.set_calendar(Some(CalendarPlace::of(view, date, jiff::Timestamp::now()))));
        }
        KeptRequest::Contacts { group, contact } => {
            let group = group.as_deref().and_then(group_at);
            let contact = contact.as_deref().and_then(|key| {
                let data = inner.views.contacts_now()?;
                let entry = data.entry(key)?;
                Some(ContactAt { account: entry.user_id.clone(), name: entry.name.clone(), address: entry.emails.first().cloned() })
            });
            keeping(inner, |windows| windows.set_contacts(Some(ContactsPlace { group, contact })));
        }
    }
}

/// The group a sidebar key (`group:<user>/<id>`) names.
fn group_at(key: &str) -> Option<GroupAt> {
    let (account, id) = key.strip_prefix("group:")?.rsplit_once('/')?;
    Some(GroupAt { account: account.to_owned(), id: id.to_owned() })
}

/// The routes that put `app`'s window back where it was kept, in order; none where nothing was kept or nothing kept can
/// be found again.
pub(super) async fn restore(inner: &Arc<Inner>, app: cera_wire::hello::App) -> Vec<Route> {
    let Some(windows) = kept(inner) else { return Vec::new() };
    match app {
        cera_wire::hello::App::Mail => match windows.inside().mail.as_ref() {
            Some(place) => mail(inner, place).await,
            None => Vec::new(),
        },
        cera_wire::hello::App::Calendar => calendar(windows.inside().calendar.as_ref()),
        cera_wire::hello::App::Contacts => match windows.inside().contacts.as_ref() {
            Some(place) => contacts(inner, place).await,
            None => Vec::new(),
        },
        cera_wire::hello::App::Tool => Vec::new(),
    }
}

/// Mail: the list, if its row is still in the sidebar, and the conversation that was open, if its account is.
async fn mail(inner: &Arc<Inner>, place: &MailPlace) -> Vec<Route> {
    let Some(key) = place.list.as_deref().and_then(wire_key_from_kept) else { return Vec::new() };
    let served = Arc::clone(&inner.accounts.borrow());
    let now = super::mailbox::accounts_now(&served).await;
    let listed: Vec<_> = now.iter().map(|(user, label, places, _)| (user.clone(), label.clone(), places.clone())).collect();
    let Some(opening) = super::mailbox::opening(&key, &listed) else { return Vec::new() };
    let mut routes = vec![Route::ShowPlace { key }];
    if let Some(shown) = &place.shown
        && let Some((_, at)) = opening.places.iter().find(|(user, _)| *user == shown.account)
        && let Some((.., open)) = now.iter().find(|(user, ..)| *user == shown.account)
        && (shown.conversation || open.locate(shown.id).await.ok().flatten().is_some())
    {
        routes.push(Route::ShowRow { key: super::mailbox::row_key(&shown.account, *at, shown.conversation, shown.id) });
    }
    routes
}

/// Calendar: the view kept, on today unless the window was left less than an hour ago (`CalendarPlace::opening`).
fn calendar(kept: Option<&CalendarPlace>) -> Vec<Route> {
    let Some(kept) = kept else { return Vec::new() };
    let now = jiff::Timestamp::now();
    let today = jiff::Zoned::now().date();
    let (view, date) = CalendarPlace::opening(Some(kept), now, today);
    let view = match view {
        View::Day => CalendarView::Day,
        View::Week | View::Agenda => CalendarView::Week,
        View::Month => CalendarView::Month,
        View::Year => CalendarView::Year,
    };
    vec![Route::ShowDay { view, date: date.to_string() }]
}

/// Contacts: the group, if its account still has it, and the contact, if still there.
async fn contacts(inner: &Arc<Inner>, place: &ContactsPlace) -> Vec<Route> {
    let shared = inner.views.contacts(&inner.accounts);
    let mut current = shared.current.clone();
    let waited = tokio::time::timeout(CONTACTS_WAIT, async {
        while current.borrow_and_update().is_empty() {
            if current.changed().await.is_err() {
                return;
            }
        }
    })
    .await;
    if waited.is_err() {
        return Vec::new();
    }
    let data = current.borrow().clone();
    data.restore(place)
}
