//! An invitation's mail in a list says its event (the events flow review, R12; DESIGN.md, "The message list"): where
//! Proton's subject reads "Invitation for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+01:00)",
//! the row says "Invitation · Thu 14:00 · Design sync", the title and time read from the person's calendar as the store
//! holds it (`cera_core::invite_names`: **no request to Proton**); an answer says which ("Accepted · Thu 14:00 ·
//! Design sync"). A row whose event the store does not hold yet keeps Proton's subject, and is asked again a minute later
//! at its next showing. **A row shown is renamed when the calendar's store changes** (the event retitled or moved by
//! an update, or brought in by the calendar's own steps): each account's watch on the store (`watch_calendar_store`)
//! makes the rows shown ask the store again, a moment after the last change, asking Proton nothing. The words are the
//! core's, so the Mac's rows will say the same; this draws them.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::invite_names::{InviteName, Mail, read_subject};
use cera_core::mail::MessageRow;

use gtk::glib;

use crate::tasks;

/// How long a row the store could not name waits before it asks the store again.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(60);

#[derive(Clone)]
enum Known {
    Named(Box<InviteName>),
    /// The store held no such event when asked, at this time.
    Unnamed(Instant),
    Asking,
}

/// How long after a change of the calendar's store the rows shown ask it again: one look for a burst of changes.
const RENAME_AFTER: Duration = Duration::from_secs(1);

/// A row shown, so that a change of its account's calendar store can rename it.
#[derive(Clone)]
struct Showing {
    account: Arc<OpenAccount>,
    row: MessageRow,
    subject: glib::WeakRef<gtk::Label>,
    child: glib::WeakRef<gtk::Widget>,
    shown: String,
    spoken: String,
}

thread_local! {
    /// What each row (by its account and ID) was asked and told, for the run.
    static KNOWN: RefCell<HashMap<(String, u64, String), Known>> = RefCell::default();
    /// The rows shown, by the label each is drawn in.
    static SHOWING: RefCell<Vec<Showing>> = RefCell::default();
    /// The accounts whose calendar store is watched.
    static WATCHED: RefCell<HashSet<String>> = RefCell::default();
    /// A look at the rows of an account is waiting for the changes to end.
    static WAITING: Cell<bool> = const { Cell::new(false) };
}

/// The words a row says: Proton's own subject where it names no event, else the event's.
fn said(name: &InviteName) -> String {
    let now = jiff::Zoned::now();
    name.row_subject(&now, &|at: &jiff::Zoned| crate::calendar::clock_text(at.time()))
}

/// What the widget name of a row's subject label is while it shows `row`: a label recycled for another row is not set
/// by an answer for this one.
fn tag(user_id: &str, row: &MessageRow) -> String {
    format!("invite-{user_id}-{}", row.id)
}

/// Shows `row`'s event in `subject` in place of Proton's subject where the store names it, and in `child`'s spoken
/// label (`spoken`, which holds `shown` once). Called each time the row is filled.
pub fn show(account: &Arc<OpenAccount>, row: &MessageRow, subject: &gtk::Label, child: &gtk::Widget, (shown, spoken): (&str, &str)) {
    subject.set_widget_name("");
    if read_subject(&row.subject).is_none() {
        return;
    }
    // A row shown is renamed when its account's calendar store changes.
    let tag = tag(&account.user_id, row);
    subject.set_widget_name(&tag);
    SHOWING.with(|showing| {
        let mut showing = showing.borrow_mut();
        showing.retain(|each| each.subject.upgrade().is_some_and(|label| label != *subject));
        showing.push(Showing { account: Arc::clone(account), row: row.clone(), subject: subject.downgrade(), child: child.downgrade(), shown: shown.to_owned(), spoken: spoken.to_owned() });
    });
    watch(account);
    let key = (account.user_id.clone(), row.id, row.subject.clone());
    let known = KNOWN.with(|known| known.borrow().get(&key).cloned());
    match known {
        Some(Known::Named(name)) => put(&subject.downgrade(), &child.downgrade(), (shown, spoken), &said(&name)),
        Some(Known::Asking) => {}
        Some(Known::Unnamed(at)) if at.elapsed() < ASK_AGAIN_AFTER => {}
        _ => ask(account, row, subject.downgrade(), child.downgrade(), (shown.to_owned(), spoken.to_owned())),
    }
}

/// Puts `text` in the row's label and its spoken label, where they still are the row's.
fn put(subject: &glib::WeakRef<gtk::Label>, child: &glib::WeakRef<gtk::Widget>, (shown, spoken): (&str, &str), text: &str) {
    let (Some(subject), Some(child)) = (subject.upgrade(), child.upgrade()) else { return };
    subject.set_label(text);
    child.update_property(&[gtk::accessible::Property::Label(&spoken.replacen(shown, text, 1))]);
}

/// Asks the store which event the row's mail is about, and says it where the label still shows the row.
fn ask(account: &Arc<OpenAccount>, row: &MessageRow, subject: glib::WeakRef<gtk::Label>, child: glib::WeakRef<gtk::Widget>, (shown, spoken): (String, String)) {
    let key = (account.user_id.clone(), row.id, row.subject.clone());
    KNOWN.with(|known| known.borrow_mut().insert(key.clone(), Known::Asking));
    let tag = tag(&account.user_id, row);
    let asking = Arc::clone(account);
    // A conversation's invitation was written by one of its senders; the person's answer is another.
    let mut from: Vec<String> = row.senders.iter().map(|sender| sender.address.clone()).collect();
    if from.is_empty() {
        from.push(row.from.clone());
    }
    let (id, text) = (row.id, row.subject.clone());
    tasks::run(
        async move {
            let mail = Mail { id, subject: &text, from: &from };
            asking.invite_names(&[mail], &jiff::tz::TimeZone::system()).await.map(|mut names| names.remove(&id))
        },
        move |found| {
            let named = found.ok().flatten();
            KNOWN.with(|known| {
                known.borrow_mut().insert(key, named.clone().map_or_else(|| Known::Unnamed(Instant::now()), |name| Known::Named(Box::new(name))));
            });
            // Only where the label still shows the row that asked: the event's words, or Proton's subject where the
            // store holds the event no longer.
            if subject.upgrade().is_some_and(|label| label.widget_name() == tag) {
                match named {
                    Some(name) => put(&subject, &child, (&shown, &spoken), &said(&name)),
                    None => put(&subject, &child, (&shown, &spoken), &shown),
                }
            }
        },
    );
}

/// Watches `account`'s calendar store once: a change asks the rows shown again, after the burst it is part of.
fn watch(account: &Arc<OpenAccount>) {
    if !WATCHED.with(|watched| watched.borrow_mut().insert(account.user_id.clone())) {
        return;
    }
    let (sender, receiver) = async_channel::unbounded::<()>();
    let open = Arc::clone(account);
    tasks::runtime().spawn(async move {
        let Ok(watch) = open.watch_calendar_store().await else { return };
        while watch.next().await.is_ok() {
            if sender.send(()).await.is_err() {
                break;
            }
        }
    });
    let user_id = account.user_id.clone();
    glib::spawn_future_local(async move {
        while receiver.recv().await.is_ok() {
            if WAITING.with(|waiting| waiting.replace(true)) {
                continue;
            }
            let user_id = user_id.clone();
            glib::timeout_add_local_once(RENAME_AFTER, move || {
                WAITING.with(|waiting| waiting.set(false));
                renamed(&user_id);
            });
        }
    });
}

/// Asks the store again for each row of `user_id` that is shown: what the store names now replaces what it named.
fn renamed(user_id: &str) {
    let rows: Vec<Showing> = SHOWING.with(|showing| {
        let mut showing = showing.borrow_mut();
        // A label gone, or recycled for another row, is no one's now.
        showing.retain(|each| each.subject.upgrade().is_some_and(|label| label.widget_name() == tag(&each.account.user_id, &each.row)));
        showing.iter().filter(|each| each.account.user_id == user_id).cloned().collect()
    });
    for each in rows {
        ask(&each.account, &each.row, each.subject, each.child, (each.shown, each.spoken));
    }
}
