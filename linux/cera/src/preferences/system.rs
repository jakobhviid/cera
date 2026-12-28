//! Preferences, Calendar, System Calendar (DESIGN.md, "Events in the system calendar"): Show Events in the System
//! Calendar, per account and then per calendar, off until turned on. Turning an account's on says first, plainly, that
//! it copies decrypted events out of Cera's encrypted store, and chooses every one of its calendars; each can be left
//! out after. Turning it off takes the copies away. The choices are kept in each account's own store
//! (`cera_core::calendar::mirror`), and the account's mirror (`crate::system_calendar`) follows them at once. A
//! question the mirror holds back (events that would leave a copy at once) is shown here too, with Remove….
//!
//! Nothing here asks Proton: the calendars are those the account last listed, the choices the store's.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::CalendarInfo;
use cera_core::core::OpenAccount;
use cera_core::settings_rows::{SYSTEM_CALENDAR, SettingId, SettingRow};

use super::{Accounts, searchable};
use crate::{system_calendar, tasks};

/// What turning the setting on says before it starts (DESIGN.md).
pub const COPIES_OUT: &str = "This copies your decrypted events out of Cera’s encrypted store into the system’s calendar, \
     where other apps on this computer can read them. Turn it off to remove the copies.";

/// What the group says under its title.
const ABOUT: &str = "The events of the calendars you choose, for the top bar’s clock, GNOME Calendar and other apps on \
     this computer. They are read-only copies there: a change made to them in another app is not taken back, and the next \
     change in Cera writes over it.";

/// What the person is told when Evolution Data Server is not there.
const NOT_THERE: &str = "Needs Evolution Data Server, which is not on this computer";

/// The group, for the Calendar page: its rows are filled once each account's calendars and choices are read (the store
/// alone), and whether Evolution Data Server is there is known.
pub fn group(accounts: &Accounts) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(SYSTEM_CALENDAR).description(ABOUT).build();
    if accounts.is_empty() {
        return group;
    }
    let several = accounts.len() > 1;
    let held: Vec<(String, Arc<OpenAccount>)> = accounts.iter().map(|held| (held.label.clone(), Arc::clone(&held.account))).collect();
    let rows: Vec<adw::ExpanderRow> = held
        .iter()
        .enumerate()
        .map(|(at, (label, _))| {
            let row = adw::ExpanderRow::builder().show_enable_switch(true).enable_expansion(false).sensitive(false).build();
            if at == 0 {
                searchable(row.clone(), SettingId::SystemCalendar);
            } else {
                row.set_title(SettingRow::of(SettingId::SystemCalendar).title);
            }
            if several {
                row.set_subtitle(label);
            }
            group.add(&row);
            row
        })
        .collect();
    let asked = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).visible(false).build();
    group.add(&asked);

    let reading: Vec<Arc<OpenAccount>> = held.iter().map(|(_, open)| Arc::clone(open)).collect();
    let system = system_calendar::system();
    let weak = group.downgrade();
    tasks::run(
        async move {
            let available = match &system {
                Some(system) => system.available().await,
                None => false,
            };
            let mut read = Vec::new();
            for open in reading {
                let calendars = open.kept_calendars().await;
                let chosen = open.system_calendars().await.unwrap_or_default();
                read.push((calendars, chosen));
            }
            (available, read)
        },
        move |(available, read)| {
            let Some(group) = weak.upgrade() else { return };
            for ((row, (_, open)), (calendars, chosen)) in rows.iter().zip(&held).zip(read) {
                fill(&group, row, open, calendars, &chosen, available);
            }
            let held = Rc::new(held);
            let show = {
                let (asked, held, weak) = (asked.clone(), Rc::clone(&held), group.downgrade());
                move || {
                    if let Some(group) = weak.upgrade() {
                        questions_shown(&group, &asked, &held);
                    }
                }
            };
            show();
            system_calendar::listen(Some(Box::new(show)));
            group.connect_destroy(|_| system_calendar::listen(None));
        },
    );
    group
}

/// One account's row: the switch, and a switch per calendar inside it.
fn fill(group: &adw::PreferencesGroup, row: &adw::ExpanderRow, open: &Arc<OpenAccount>, calendars: Vec<CalendarInfo>, chosen: &BTreeSet<String>, available: bool) {
    if !available {
        row.set_subtitle(NOT_THERE);
        return;
    }
    if calendars.is_empty() {
        row.set_subtitle("Open the Calendar window once, for this account’s calendars to be listed here");
        return;
    }
    row.set_sensitive(true);
    let on = calendars.iter().any(|calendar| chosen.contains(&calendar.id));
    // Set by Cera, not the person: a switch turned back or along with another does not ask or choose again.
    let quiet = Rc::new(Cell::new(true));
    row.set_enable_expansion(on);
    row.set_expanded(on);
    let switches: Rc<Vec<(String, adw::SwitchRow)>> = Rc::new(
        calendars
            .iter()
            .map(|calendar| {
                let switch = adw::SwitchRow::builder().title(&calendar.name).active(chosen.contains(&calendar.id)).build();
                row.add_row(&switch);
                (calendar.id.clone(), switch)
            })
            .collect(),
    );
    for (id, switch) in switches.iter() {
        let (open, id, quiet, row) = (Arc::clone(open), id.clone(), Rc::clone(&quiet), row.downgrade());
        let all = Rc::clone(&switches);
        switch.connect_active_notify(move |switch| {
            if quiet.get() {
                return;
            }
            choose(&open, vec![id.clone()], switch.is_active());
            // The last calendar left out turns the account's switch off.
            if !all.iter().any(|(_, each)| each.is_active())
                && let Some(row) = row.upgrade()
            {
                quiet.set(true);
                row.set_enable_expansion(false);
                quiet.set(false);
            }
        });
    }
    let (open, weak_group) = (Arc::clone(open), group.downgrade());
    let all = Rc::clone(&switches);
    let quiet_row = Rc::clone(&quiet);
    row.connect_enable_expansion_notify(move |row| {
        if quiet_row.get() {
            return;
        }
        let ids: Vec<String> = all.iter().map(|(id, _)| id.clone()).collect();
        if !row.enables_expansion() {
            set_all(&all, &quiet_row, false);
            choose(&open, ids, false);
            return;
        }
        // Turned on: said plainly first, and only then copied. The switch stays on while asked and is turned back
        // on Cancel, outside this notify, since a switch bound to the row is not turned back from inside it.
        let dialog = adw::AlertDialog::new(Some("Show Events in the System Calendar?"), Some(COPIES_OUT));
        dialog.add_responses(&[("cancel", "_Cancel"), ("show", "_Show Events")]);
        dialog.set_response_appearance("show", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        let (quiet, weak_row) = (Rc::clone(&quiet_row), row.downgrade());
        dialog.connect_response(Some("cancel"), move |_, _| {
            let Some(row) = weak_row.upgrade() else { return };
            quiet.set(true);
            row.set_enable_expansion(false);
            quiet.set(false);
        });
        let (open, all, quiet, row) = (Arc::clone(&open), Rc::clone(&all), Rc::clone(&quiet_row), row.downgrade());
        dialog.connect_response(Some("show"), move |_, _| {
            let Some(row) = row.upgrade() else { return };
            row.set_expanded(true);
            set_all(&all, &quiet, true);
            choose(&open, ids.clone(), true);
        });
        if let Some(group) = weak_group.upgrade() {
            dialog.present(Some(&group));
        }
    });
    quiet.set(false);
}

fn set_all(switches: &[(String, adw::SwitchRow)], quiet: &Cell<bool>, on: bool) {
    quiet.set(true);
    for (_, switch) in switches {
        switch.set_active(on);
    }
    quiet.set(false);
}

/// Keeps a choice in the account's store, then has its mirror look at once.
fn choose(open: &Arc<OpenAccount>, ids: Vec<String>, on: bool) {
    let open = Arc::clone(open);
    let user_id = open.user_id.clone();
    tasks::run(
        async move {
            for id in &ids {
                open.choose_system_calendar(id, on).await?;
            }
            Ok::<(), cera_core::mail::MailError>(())
        },
        move |result| match result {
            Ok(()) => system_calendar::look(&user_id),
            Err(error) => tracing::warn!(%error, "a choice for the system's calendar could not be kept"),
        },
    );
}

/// The questions the accounts' mirrors hold back, each with Remove…; the list is hidden while there are none.
fn questions_shown(group: &adw::PreferencesGroup, asked: &gtk::ListBox, held: &Rc<Vec<(String, Arc<OpenAccount>)>>) {
    asked.remove_all();
    let several = held.len() > 1;
    let mut any = false;
    for (label, open) in held.iter() {
        for asking in system_calendar::asking(&open.user_id) {
            any = true;
            let row = adw::ActionRow::builder()
                .title(asking.words())
                .subtitle(if several { format!("{label}: kept in the system calendar until you choose") } else { "Kept in the system calendar until you choose".to_owned() })
                .build();
            let remove = gtk::Button::builder().label("Remove…").valign(gtk::Align::Center).css_classes(["destructive-action"]).build();
            let (user_id, weak) = (open.user_id.clone(), group.downgrade());
            remove.connect_clicked(move |_| {
                let dialog = adw::AlertDialog::new(
                    Some("Remove Events from the System Calendar?"),
                    Some("Cera first saves them in an iCalendar file, in its own folder’s system-calendar/backups, then removes them from the system’s calendar. Nothing changes in Proton."),
                );
                dialog.add_responses(&[("cancel", "_Cancel"), ("remove", "_Remove")]);
                dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
                dialog.set_close_response("cancel");
                let (user_id, asking) = (user_id.clone(), asking.clone());
                dialog.connect_response(Some("remove"), move |_, _| system_calendar::allow(&user_id, &asking));
                if let Some(group) = weak.upgrade() {
                    dialog.present(Some(&group));
                }
            });
            row.add_suffix(&remove);
            asked.append(&row);
        }
    }
    asked.set_visible(any);
}
