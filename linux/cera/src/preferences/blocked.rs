//! Preferences, Accounts, Blocked Senders (DESIGN.md, "Settings and Preferences"): the addresses each account has
//! blocked at Proton, which Proton deletes the mail of before it reaches any mailbox, with Unblock on each. Read from
//! the SDK's store (`cera_core::sender_actions`), which Proton's events keep: opening the page asks Proton nothing; each
//! Unblock is one request. An address is blocked from a message (Block Sender…); a domain blocked at Proton's web app
//! is listed, and left to the web app to lift.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::sender_actions::Blocked;
use cera_core::settings_rows::SettingId;
use gtk::glib;

use crate::mail_window::MailWindow;
use crate::model::label;
use crate::tasks;

/// One group per open account, its rows filled once the store has been read. The first group is the one Go To's
/// "Blocked Senders" finds.
pub fn groups(mail: &MailWindow) -> Vec<adw::PreferencesGroup> {
    let accounts = mail.opened();
    let several = accounts.len() > 1;
    accounts
        .into_iter()
        .enumerate()
        .map(|(at, (account, open))| {
            let group = group_for(mail, &open, several.then(|| label(&account)).as_deref());
            if at == 0 {
                group.set_widget_name(SettingId::BlockedSenders.key());
            }
            group
        })
        .collect()
}

/// One account's blocked senders, its label in the description where `named` (with several accounts on one page).
pub fn group_for(mail: &MailWindow, open: &Arc<OpenAccount>, named: Option<&str>) -> adw::PreferencesGroup {
    let meaning = "Proton deletes what these addresses send, before it reaches any mailbox";
    let group = adw::PreferencesGroup::builder()
        .title("Blocked Senders")
        .description(match named {
            Some(name) => format!("{}: {meaning}", glib::markup_escape_text(name)),
            None => meaning.to_owned(),
        })
        .build();
    fill(mail, &group, open);
    group
}

/// Reads the account's blocked list and puts a row for each in `group`.
fn fill(mail: &MailWindow, group: &adw::PreferencesGroup, account: &Arc<OpenAccount>) {
    let (mail, group, account) = (mail.clone(), group.clone(), Arc::clone(account));
    let read = Arc::clone(&account);
    tasks::run(async move { read.blocked_senders().await }, move |listed| {
        match listed {
            Ok(listed) if listed.is_empty() => none_row(&group),
            Ok(listed) => {
                let left = Rc::new(Cell::new(listed.len()));
                for blocked in listed {
                    group.add(&row_for(&mail, &group, &account, &blocked, &left));
                }
            }
            Err(error) => {
                group.add(&adw::ActionRow::builder().title(format!("Could not read the list: {error}")).build());
            }
        }
    });
}

/// The row that says the list is empty.
fn none_row(group: &adw::PreferencesGroup) {
    let none = adw::ActionRow::builder().title("No blocked senders").build();
    none.add_css_class("dim-label");
    group.add(&none);
}

/// A blocked address's row with its Unblock button; a blocked domain's row without one. `left` counts the rows still
/// in the group, so the last one to go brings the empty row back.
fn row_for(mail: &MailWindow, group: &adw::PreferencesGroup, account: &Arc<OpenAccount>, blocked: &Blocked, left: &Rc<Cell<usize>>) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(&blocked.title())).build();
    let Some(address) = blocked.address.clone() else {
        row.set_subtitle("Blocked at Proton's web app; lift it there");
        return row;
    };
    let button = gtk::Button::builder().label("Unblock").valign(gtk::Align::Center).build();
    button.add_css_class("flat");
    let (mail, group, account, shown, left) = (mail.clone(), group.clone(), Arc::clone(account), row.downgrade(), Rc::clone(left));
    button.connect_clicked(move |button| {
        button.set_sensitive(false);
        let (mail, group, account, shown, button, left) =
            (mail.clone(), group.clone(), Arc::clone(&account), shown.clone(), button.clone(), Rc::clone(&left));
        let (taken, address) = (address.clone(), address.clone());
        let unblocked = Arc::clone(&account);
        tasks::run(async move { unblocked.unblock(&taken).await }, move |done| match done {
            Ok(pending) => {
                if let Some(row) = shown.upgrade() {
                    group.remove(&row);
                    left.set(left.get().saturating_sub(1));
                    if left.get() == 0 {
                        none_row(&group);
                    }
                }
                super::toast(&mail, &format!("{address} unblocked"));
                crate::triage::hear(&mail, vec![pending]);
            }
            Err(error) => {
                button.set_sensitive(true);
                super::toast(&mail, &format!("Could not unblock {address}: {error}"));
            }
        });
    });
    row.add_suffix(&button);
    row
}
