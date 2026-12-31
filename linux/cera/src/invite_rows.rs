//! An invitation's mail in a list says its event (the events flow review, R12; DESIGN.md, "The message list"): where
//! Proton's subject reads "Invitation for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+01:00)",
//! the row says "Invitation · Thu 14:00 · Design sync", the title and time read from the person's calendar as the store
//! holds it (`cera_core::invite_names`: **no request to Proton**). A row whose event the store does not hold yet keeps
//! Proton's subject, and is asked again a minute later at its next showing. The words are the core's, so the Mac's
//! rows will say the same; this draws them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::invite_names::{InviteName, Mail, read_subject};
use cera_core::mail::MessageRow;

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

thread_local! {
    /// What each row (by its account and ID) was asked and told, for the run.
    static KNOWN: RefCell<HashMap<(String, u64, String), Known>> = RefCell::default();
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
    let key = (account.user_id.clone(), row.id, row.subject.clone());
    let known = KNOWN.with(|known| known.borrow().get(&key).cloned());
    let put = {
        let (subject, child, shown, spoken) = (subject.downgrade(), child.downgrade(), shown.to_owned(), spoken.to_owned());
        move |text: &str| {
            let (Some(subject), Some(child)) = (subject.upgrade(), child.upgrade()) else { return };
            subject.set_label(text);
            child.update_property(&[gtk::accessible::Property::Label(&spoken.replacen(&shown, text, 1))]);
        }
    };
    match known {
        Some(Known::Named(name)) => put(&said(&name)),
        Some(Known::Asking) => subject.set_widget_name(&tag(&account.user_id, row)),
        Some(Known::Unnamed(at)) if at.elapsed() < ASK_AGAIN_AFTER => {}
        _ => {
            KNOWN.with(|known| known.borrow_mut().insert(key.clone(), Known::Asking));
            let tag = tag(&account.user_id, row);
            subject.set_widget_name(&tag);
            let (asking, weak) = (Arc::clone(account), subject.downgrade());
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
                    // Only where the label still shows the row that asked.
                    if let Some(name) = named
                        && weak.upgrade().is_some_and(|label| label.widget_name() == tag)
                    {
                        put(&said(&name));
                    }
                },
            );
        }
    }
}
