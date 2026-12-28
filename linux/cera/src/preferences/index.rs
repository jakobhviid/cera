//! Privacy and Security, Message Content: Search Message Content, the local encrypted index (docs/design/caching.md,
//! "Content search (step 5)"; `cera_core::content_search`). On for every account by default, a switch per account
//! saying what Cera does; under the switch, while it is on, how far the download is ("Downloading messages: 4,210 of
//! 10,000", "About 20 minutes left") and the index's size, with Pause and Resume. Turning it off asks first, as it
//! deletes the index.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::content_search::{ContentState, FILL_GAP, Phase, left_words, size_words};
use cera_core::core::OpenAccount;
use cera_core::settings_rows::{MESSAGE_CONTENT, SettingId, SettingRow, per_account};
use gtk::glib;

use super::{Accounts, searchable, toast};
use crate::mail_window::MailWindow;
use crate::tasks;

/// How often the rows read the account's progress from its store while the window shows them.
const READ_EVERY: Duration = Duration::from_secs(2);

/// The group: one switch with one account, an expander with a switch per account with two or more, its second line
/// saying each account's ("On for every account", "On for Work, off for Private"), as Proton's settings' rows say.
pub fn group(mail: &MailWindow, accounts: &Accounts) -> Option<adw::PreferencesGroup> {
    if accounts.is_empty() {
        return None;
    }
    let group = adw::PreferencesGroup::builder().title(MESSAGE_CONTENT).build();
    let meaning = SettingRow::of(SettingId::SearchContent).meaning;
    match accounts.as_slice() {
        [_] => {
            let (switch, status) = account_rows(mail, accounts, 0, None);
            searchable(switch.clone(), SettingId::SearchContent);
            switch.set_subtitle(&format!("{meaning}."));
            group.add(&switch);
            group.add(&status);
        }
        _ => {
            let expander = searchable(adw::ExpanderRow::new(), SettingId::SearchContent);
            expander.set_subtitle(&format!("{meaning}."));
            // Each account's switch as last read, the summary drawn once every account's is known.
            let known: Rc<RefCell<Vec<Option<bool>>>> = Rc::new(RefCell::new(vec![None; accounts.len()]));
            let told: Told = {
                let (expander, accounts, known) = (expander.downgrade(), Rc::clone(accounts), Rc::clone(&known));
                Rc::new(move |at: usize, on: bool| {
                    let Some(expander) = expander.upgrade() else { return };
                    let each: Option<Vec<(String, String)>> = {
                        let mut known = known.borrow_mut();
                        if let Some(slot) = known.get_mut(at) {
                            *slot = Some(on);
                        }
                        known
                            .iter()
                            .zip(accounts.iter())
                            .map(|(on, held)| on.map(|on| (held.label.clone(), (if on { "On" } else { "Off" }).to_owned())))
                            .collect()
                    };
                    if let Some(each) = each {
                        expander.set_subtitle(&format!("{meaning}.\n{}", glib::markup_escape_text(&per_account(&each))));
                    }
                })
            };
            for at in 0..accounts.len() {
                let (switch, status) = account_rows(mail, accounts, at, Some(Rc::clone(&told)));
                switch.set_title(&glib::markup_escape_text(&accounts[at].label));
                switch.set_subtitle("");
                expander.add_row(&switch);
                expander.add_row(&status);
            }
            group.add(&expander);
        }
    }
    Some(group)
}

/// Told each account's switch as it is read: its place among the accounts, and whether it is on.
type Told = Rc<dyn Fn(usize, bool)>;

/// One account's switch and the row under it that says how far its index is, kept current while shown; `told` hears
/// the switch each time it is read.
fn account_rows(mail: &MailWindow, accounts: &Accounts, at: usize, told: Option<Told>) -> (adw::SwitchRow, adw::ActionRow) {
    let switch = adw::SwitchRow::builder().title(SettingRow::of(SettingId::SearchContent).title).build();
    let status = adw::ActionRow::builder().visible(false).build();
    let pause = gtk::Button::builder().label("Pause").valign(gtk::Align::Center).build();
    status.add_suffix(&pause);
    let told = told.map(|told| Rc::new(move |on: bool| told(at, on)) as Rc<dyn Fn(bool)>);
    let rows = Rc::new(Rows { switch: switch.downgrade(), status: status.downgrade(), pause: pause.downgrade(), quiet: Cell::new(true), told });
    let account = Arc::clone(&accounts[at].account);
    read(&rows, &account);
    {
        // Read again every few seconds while the row is on screen; it stops with the window.
        let (rows, account) = (Rc::clone(&rows), Arc::clone(&account));
        glib::timeout_add_local(READ_EVERY, move || {
            if rows.switch.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            read(&rows, &account);
            glib::ControlFlow::Continue
        });
    }
    {
        let (rows, account, mail) = (Rc::clone(&rows), Arc::clone(&account), mail.clone());
        switch.connect_active_notify(move |switch| {
            if rows.quiet.get() {
                return;
            }
            if switch.is_active() {
                change(&rows, &account, &mail, true);
            } else {
                confirm_off(switch, &rows, &account, &mail);
            }
        });
    }
    {
        let (rows, account) = (Rc::clone(&rows), Arc::clone(&account));
        pause.connect_clicked(move |button| {
            let pausing = button.label().as_deref() == Some("Pause");
            let (rows, account_read, open) = (Rc::clone(&rows), Arc::clone(&account), Arc::clone(&account));
            tasks::run(
                async move { if pausing { open.pause_content_search().await } else { open.resume_content_search().await } },
                move |_| read(&rows, &account_read),
            );
        });
    }
    (switch, status)
}

struct Rows {
    switch: glib::WeakRef<adw::SwitchRow>,
    status: glib::WeakRef<adw::ActionRow>,
    pause: glib::WeakRef<gtk::Button>,
    /// Set while the rows are drawn from the store, so the switch's change is not taken for the person's.
    quiet: Cell<bool>,
    /// Hears the switch as read: the summary over several accounts.
    told: Option<Rc<dyn Fn(bool)>>,
}

/// Reads the account's index from its store (no request) and draws it.
fn read(rows: &Rc<Rows>, account: &Arc<OpenAccount>) {
    let open = Arc::clone(account);
    let rows = Rc::clone(rows);
    tasks::run(async move { open.content_search().await.ok() }, move |state| {
        if let Some(state) = state {
            draw(&rows, &state);
        }
    });
}

fn draw(rows: &Rows, state: &ContentState) {
    let (Some(switch), Some(status), Some(pause)) = (rows.switch.upgrade(), rows.status.upgrade(), rows.pause.upgrade()) else {
        return;
    };
    rows.quiet.set(true);
    switch.set_active(state.on());
    rows.quiet.set(false);
    if let Some(told) = &rows.told {
        told(state.on());
    }
    status.set_visible(state.on());
    let (title, subtitle) = words(state);
    status.set_title(&title);
    status.set_subtitle(&subtitle);
    pause.set_visible(matches!(state.phase, Phase::Downloading | Phase::Paused | Phase::Waiting) && state.total.is_some());
    pause.set_label(if state.phase == Phase::Paused { "Resume" } else { "Pause" });
}

/// The status row's two lines.
fn words(state: &ContentState) -> (String, String) {
    let size = size_words(state.size);
    match state.phase {
        Phase::Off => (String::new(), String::new()),
        Phase::Done => ("Every message is searchable".to_owned(), format!("New mail is added as it comes · {size}")),
        Phase::Paused => (
            state.progress().unwrap_or_else(|| "Paused".to_owned()),
            format!("Paused · {size}"),
        ),
        Phase::Downloading | Phase::Waiting => {
            let progress = state.progress().unwrap_or_else(|| "Downloading messages…".to_owned());
            let left = state.left(FILL_GAP).map(left_words);
            let mut second: Vec<String> = Vec::new();
            match (state.phase, state.stopped) {
                (Phase::Waiting, Some(why)) => second.push(why.to_owned()),
                (Phase::Waiting, None) => second.push("Waiting: it goes on while a Cera window is open, on a connection that is not metered".to_owned()),
                _ => second.extend(left),
            }
            second.push(size);
            (progress, second.join(" · "))
        }
    }
}

/// Turns the account's content search on or off, then draws what its store says.
fn change(rows: &Rc<Rows>, account: &Arc<OpenAccount>, mail: &MailWindow, on: bool) {
    let open = Arc::clone(account);
    let (rows, account, mail) = (Rc::clone(rows), Arc::clone(account), mail.clone());
    tasks::run(async move { open.set_content_search(on).await }, move |done| {
        if let Err(error) = done {
            toast(&mail, &format!("Search Message Content could not be changed: {error}"));
        } else if !on {
            toast(&mail, "The index of your messages was deleted");
        }
        read(&rows, &account);
    });
}

/// Off deletes the index: asked first, with no default button; Cancel puts the switch back.
fn confirm_off(switch: &adw::SwitchRow, rows: &Rc<Rows>, account: &Arc<OpenAccount>, mail: &MailWindow) {
    let dialog = adw::AlertDialog::new(
        Some("Delete the Index?"),
        Some("Searching message content stops, and the index of your messages is deleted from this computer. Turned on again, the messages are downloaded again."),
    );
    dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete Index")]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    let (rows, account, mail) = (Rc::clone(rows), Arc::clone(account), mail.clone());
    dialog.connect_response(None, move |_, response| {
        if response == "delete" {
            change(&rows, &account, &mail, false);
        } else {
            read(&rows, &account);
        }
    });
    dialog.present(Some(switch));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(phase: Phase, fetched: u64, stopped: Option<&'static str>) -> ContentState {
        ContentState { phase, fetched, total: Some(10_000), indexed: fetched, size: 12_400_000, stopped }
    }

    #[test]
    fn the_status_says_how_far_and_how_long_in_the_web_apps_words() {
        assert_eq!(
            words(&state(Phase::Downloading, 4_210, None)),
            ("Downloading messages: 4,210 of 10,000".to_owned(), "About 13 minutes left · 12.4 MB".to_owned())
        );
        assert_eq!(words(&state(Phase::Paused, 4_210, None)).1, "Paused · 12.4 MB");
        assert_eq!(words(&state(Phase::Done, 10_000, None)).0, "Every message is searchable");
        let stopped = words(&state(Phase::Waiting, 4_210, Some("Not connected: it goes on when Cera is online")));
        assert_eq!(stopped.1, "Not connected: it goes on when Cera is online · 12.4 MB");
    }
}
