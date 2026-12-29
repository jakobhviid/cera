//! Preferences, the system's calendars and contacts.
//!
//! **Calendar, System Calendar** (DESIGN.md, "Events in the system calendar"): Show Events in the System
//! Calendar, per account and then per calendar, off until turned on. Turning an account's on says first, plainly, that
//! it copies decrypted events out of Cera's encrypted store, and chooses every one of its calendars; each can be left
//! out after. Turning it off takes the copies away. The choices are kept in each account's own store
//! (`cera_core::calendar::mirror`), and the account's mirror (`crate::system_calendar`) follows them at once. A
//! question the mirror holds back (events that would leave a copy at once) is shown here too, with Remove….
//!
//! **Contacts from the System** (Contacts page; DESIGN.md, "Contacts from the system"): each address book of this
//! computer's (Evolution Data Server's), off until chosen, synced into one account; with one account a switch, with
//! several a choice of Off or the account. Choosing one says first what it does. Under each book its last run, what it
//! holds back (deletions to allow, with Delete…; conflicts, with Use This Computer's and Keep Proton's) and what it
//! could not copy. The choices are kept in each account's store (`cera_core::contacts::sync`); the runs are
//! `crate::system_contacts`.
//!
//! **Calendars from the System** (Calendar page; DESIGN.md, "Calendars from the system"): each calendar of this
//! computer's (Evolution Data Server's, less Cera's own copies), off until chosen, synced into one calendar of one
//! account, a choice of Off or "Into" each calendar the person may write to. Choosing one says first what it does. Under
//! each its last run or its progress, what it holds back (deletions to allow, with Delete…; conflicts, with Use This
//! Computer's and Keep Proton's) and what Proton could not hold. The choices are kept in each account's store
//! (`cera_core::calendar::from_system`); the runs are `crate::system_calendars`.
//!
//! Nothing here asks Proton: the calendars are those the account last listed, the books and calendars the system's
//! registry's, the choices the store's.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::CalendarInfo;
use cera_core::contacts::{ChosenBook, Take};
use cera_core::core::OpenAccount;
use cera_core::settings_rows::{CALENDARS_FROM_THE_SYSTEM, CONTACTS_FROM_THE_SYSTEM, SYSTEM_CALENDAR, SettingId, SettingRow};
use cera_linux::eds_contacts::Book;
use gtk::glib;

use super::{Accounts, searchable};
use crate::system_contacts::{self, State};
use crate::{system_calendar, system_calendars, tasks};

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
            let row = adw::ExpanderRow::builder().use_markup(false).show_enable_switch(true).enable_expansion(false).sensitive(false).build();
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
                let switch = adw::SwitchRow::builder().use_markup(false).title(&calendar.name).active(chosen.contains(&calendar.id)).build();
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
            let row = adw::ActionRow::builder().use_markup(false)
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

/// What the group says under its title.
const CONTACTS_ABOUT: &str = "Copies the contacts of an address book on this computer (GNOME Contacts, Evolution, your \
     online accounts) into Proton, and keeps them in step: a contact changed or deleted there is changed or deleted in \
     Proton. Contacts that are only in Proton are never touched.";

/// The group of Contacts from the System, for the Contacts page: filled once the books and each account's choices
/// are read (the system's registry and the stores, no request to Proton).
pub fn contacts_group(accounts: &Accounts) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(CONTACTS_FROM_THE_SYSTEM).description(CONTACTS_ABOUT).build();
    if accounts.is_empty() {
        group.set_visible(false);
        return group;
    }
    let held: Vec<(String, Arc<OpenAccount>)> = accounts.iter().map(|held| (held.label.clone(), Arc::clone(&held.account))).collect();
    let reading: Vec<Arc<OpenAccount>> = held.iter().map(|(_, open)| Arc::clone(open)).collect();
    let weak = group.downgrade();
    tasks::run(
        async move {
            let eds = system_contacts::eds();
            let books = if eds.available().await { Some(eds.books().await) } else { None };
            let mut chosen = Vec::new();
            for open in reading {
                chosen.push(open.system_books().await.unwrap_or_default());
            }
            (books, chosen)
        },
        move |(books, chosen)| {
            let Some(group) = weak.upgrade() else { return };
            fill_books(&group, Rc::new(held), books, chosen);
        },
    );
    group
}

/// One book's rows: its own, and what it holds back inside it.
struct BookRows {
    book: Book,
    row: adw::ExpanderRow,
    added: RefCell<Vec<gtk::Widget>>,
    /// The account it syncs into, by its place in the accounts, if any.
    into: RefCell<Option<usize>>,
}

fn fill_books(group: &adw::PreferencesGroup, held: Rc<Vec<(String, Arc<OpenAccount>)>>, books: Option<Result<Vec<Book>, String>>, chosen: Vec<Vec<ChosenBook>>) {
    let books = match books {
        None => return note(group, NOT_THERE),
        Some(Err(why)) => return note(group, &why),
        Some(Ok(books)) if books.is_empty() => return note(group, "There are no address books on this computer"),
        Some(Ok(books)) => books,
    };
    let rows: Rc<Vec<Rc<BookRows>>> = Rc::new(
        books
            .into_iter()
            .enumerate()
            .map(|(at, book)| {
                let row = adw::ExpanderRow::builder().use_markup(false).title(&book.name).enable_expansion(false).build();
                if at == 0 {
                    // Go To lands on the first book.
                    row.set_widget_name(SettingId::SystemContacts.key());
                }
                group.add(&row);
                let into = chosen.iter().position(|books| books.iter().any(|chosen| chosen.id == book.id));
                Rc::new(BookRows { book, row, added: RefCell::new(Vec::new()), into: RefCell::new(into) })
            })
            .collect(),
    );
    for rows in rows.iter() {
        chooser(rows, &held);
        shown(rows, &held);
    }
    let (weak, listened, listened_held) = (group.downgrade(), Rc::clone(&rows), Rc::clone(&held));
    system_contacts::listen(Some(Box::new(move || {
        if weak.upgrade().is_none() {
            return;
        }
        for rows in listened.iter() {
            shown(rows, &listened_held);
        }
    })));
    group.connect_destroy(|_| system_contacts::listen(None));
}

/// A line in place of the books, named for Go To.
fn note(group: &adw::PreferencesGroup, words: &str) {
    let row = adw::ActionRow::builder().use_markup(false).title("Sync Contacts from the System").subtitle(words).build();
    row.set_widget_name(SettingId::SystemContacts.key());
    group.add(&row);
}

/// The book's switch (one account) or its choice of account (several).
fn chooser(rows: &Rc<BookRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>) {
    if held.len() == 1 {
        let switch = gtk::Switch::builder().valign(gtk::Align::Center).active(rows.into.borrow().is_some()).build();
        switch.update_property(&[gtk::accessible::Property::Label(&format!("Sync {}", rows.book.name))]);
        rows.row.add_suffix(&switch);
        let (rows, held) = (Rc::clone(rows), Rc::clone(held));
        switch.connect_state_set(move |switch, on| {
            if on == rows.into.borrow().is_some() {
                return glib::Propagation::Proceed;
            }
            if on {
                asked_first(&rows, &held, 0, {
                    let switch = switch.downgrade();
                    move |chosen| {
                        if let (false, Some(switch)) = (chosen, switch.upgrade()) {
                            switch.set_active(false);
                        }
                    }
                });
            } else {
                to(&rows, &held, None);
            }
            glib::Propagation::Proceed
        });
        return;
    }
    let mut names = vec!["Off".to_owned()];
    names.extend(held.iter().map(|(label, _)| format!("Into {label}")));
    let list = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let choice = gtk::DropDown::builder().model(&list).valign(gtk::Align::Center).build();
    choice.set_selected(rows.into.borrow().map_or(0, |at| u32::try_from(at + 1).unwrap_or(0)));
    choice.update_property(&[gtk::accessible::Property::Label(&format!("Sync {} into", rows.book.name))]);
    rows.row.add_suffix(&choice);
    let (rows, held) = (Rc::clone(rows), Rc::clone(held));
    choice.connect_selected_notify(move |choice| {
        let picked = usize::try_from(choice.selected()).ok().and_then(|at| at.checked_sub(1));
        if picked == *rows.into.borrow() {
            return;
        }
        match picked {
            None => to(&rows, &held, None),
            Some(at) => asked_first(&rows, &held, at, {
                let (choice, before) = (choice.downgrade(), rows.into.borrow().map_or(0, |at| u32::try_from(at + 1).unwrap_or(0)));
                move |chosen| {
                    if let (false, Some(choice)) = (chosen, choice.upgrade()) {
                        choice.set_selected(before);
                    }
                }
            }),
        }
    });
}

/// Says what syncing the book into the account `at` does, and does it if the person says so; `then(chosen)` after.
fn asked_first(rows: &Rc<BookRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>, at: usize, then: impl Fn(bool) + 'static) {
    let into = if held.len() > 1 { format!("your Proton account {}", held[at].0) } else { "your Proton account".to_owned() };
    let dialog = adw::AlertDialog::new(
        Some(&format!("Sync “{}” into Proton?", rows.book.name)),
        Some(&format!(
            "Its contacts are copied into {into} and kept in step: a contact changed or deleted in this address book is changed \
             or deleted in Proton, and Cera asks first when more than a few would be deleted at once. Contacts that are only in \
             Proton are never touched. Turn it off to stop; the copies then stay in Proton."
        )),
    );
    dialog.add_responses(&[("cancel", "_Cancel"), ("sync", "_Sync Contacts")]);
    dialog.set_response_appearance("sync", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("cancel");
    let then = Rc::new(then);
    let (rows_sync, held_sync, then_sync) = (Rc::clone(rows), Rc::clone(held), Rc::clone(&then));
    dialog.connect_response(None, move |_, response| {
        if response == "sync" {
            to(&rows_sync, &held_sync, Some(at));
            then_sync(true);
        } else {
            then_sync(false);
        }
    });
    dialog.present(Some(&rows.row));
}

/// Syncs the book into the account `at`, or into none: one account at a time, the one before let go first.
fn to(rows: &Rc<BookRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>, at: Option<usize>) {
    let before = rows.into.replace(at);
    if let Some(before) = before
        && Some(before) != at
    {
        system_contacts::choose(&held[before].1, &rows.book.id, &rows.book.name, false, || {});
    }
    if let Some(at) = at {
        system_contacts::choose(&held[at].1, &rows.book.id, &rows.book.name, true, || {});
    }
    shown(rows, held);
}

/// The book's second line and what it holds back, as its account's runs say.
fn shown(rows: &Rc<BookRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>) {
    for widget in rows.added.take() {
        rows.row.remove(&widget);
    }
    let place = rows.book.place.clone();
    let with_place = |line: &str| if place.is_empty() { line.to_owned() } else { format!("{place} · {line}") };
    let Some(at) = *rows.into.borrow() else {
        rows.row.set_subtitle(&with_place("Off"));
        rows.row.set_enable_expansion(false);
        return;
    };
    let open = &held[at].1;
    let state = system_contacts::state(&open.user_id, &rows.book.id);
    rows.row.set_subtitle(&with_place(&line_of(&state)));
    let mut added: Vec<gtk::Widget> = Vec::new();
    if !state.held.is_empty() {
        added.push(deletions_row(rows, open, &state).upcast());
    }
    for conflict in &state.conflicts {
        let row = adw::ActionRow::builder().use_markup(false).title(&conflict.name).subtitle(conflict.kind.words()).build();
        for (label, take) in [("Use This Computer’s", Take::System), ("Keep Proton’s", Take::Proton)] {
            let button = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
            let (open, book, conflict) = (Arc::clone(open), rows.book.id.clone(), conflict.clone());
            button.connect_clicked(move |_| system_contacts::resolve(&open, &book, conflict.clone(), take));
            row.add_suffix(&button);
        }
        added.push(row.upcast());
    }
    if !state.skipped.is_empty() {
        let names: Vec<String> = state
            .skipped
            .iter()
            .take(3)
            .map(|(name, why)| if name.is_empty() { why.clone() } else { format!("{name}: {why}") })
            .collect();
        let more = state.skipped.len().saturating_sub(3);
        let subtitle = if more > 0 { format!("{}; and {more} more", names.join("; ")) } else { names.join("; ") };
        let title = if state.skipped.len() == 1 { "1 contact not copied".to_owned() } else { format!("{} contacts not copied", state.skipped.len()) };
        added.push(adw::ActionRow::builder().use_markup(false).title(title).subtitle(subtitle).subtitle_lines(3).build().upcast());
    }
    if let Some(backup) = &state.backup {
        added.push(
            adw::ActionRow::builder().use_markup(false)
                .title("The deleted contacts were saved first")
                .subtitle(backup.display().to_string())
                .subtitle_selectable(true)
                .build()
                .upcast(),
        );
    }
    rows.row.set_enable_expansion(!added.is_empty());
    rows.row.set_expanded(!state.held.is_empty() || !state.conflicts.is_empty());
    for widget in &added {
        rows.row.add_row(widget);
    }
    rows.added.replace(added);
}

/// The book's line: its run's progress, or what its last run said.
fn line_of(state: &State) -> String {
    match (state.running, &state.line) {
        (Some((_, 0)), _) => "Syncing…".to_owned(),
        (Some((done, total)), _) => format!("Syncing: {done} of {total} steps"),
        (None, Some(line)) => line.clone(),
        (None, None) => "Waiting for the first sync".to_owned(),
    }
}

/// The deletions waiting for the person, with Delete….
fn deletions_row(rows: &Rc<BookRows>, open: &Arc<OpenAccount>, state: &State) -> adw::ActionRow {
    let count = state.held.len();
    let names: Vec<&str> = state.held.iter().take(3).map(|(_, name)| name.as_str()).collect();
    let row = adw::ActionRow::builder().use_markup(false)
        .title(format!("{count} contacts were deleted from this address book"))
        .subtitle(format!("{}{}: still in Proton until you choose", names.join(", "), if count > 3 { ", …" } else { "" }))
        .build();
    let delete = gtk::Button::builder().label("Delete…").valign(gtk::Align::Center).css_classes(["destructive-action"]).build();
    let uids: BTreeSet<String> = state.held.iter().map(|(uid, _)| uid.clone()).collect();
    let (open, book, name, weak) = (Arc::clone(open), rows.book.id.clone(), rows.book.name.clone(), rows.row.downgrade());
    delete.connect_clicked(move |_| {
        let dialog = adw::AlertDialog::new(
            Some(&format!("Delete {count} Contacts from Proton?")),
            Some(&format!(
                "They were deleted from “{name}”. Cera first saves them in a vCard file, in its own folder’s \
                 system-contacts/backups, then deletes them from Proton."
            )),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let (open, book, uids) = (Arc::clone(&open), book.clone(), uids.clone());
        dialog.connect_response(Some("delete"), move |_, _| system_contacts::allow_deletions(&open, &book, uids.clone()));
        if let Some(row) = weak.upgrade() {
            dialog.present(Some(&row));
        }
    });
    row.add_suffix(&delete);
    row
}

/// What the group of Calendars from the System says under its title.
const CALENDARS_ABOUT: &str = "Copies the events of a calendar on this computer (GNOME Calendar, Evolution, your online \
     accounts) into a Proton calendar, and keeps them in step: an event changed or deleted there is changed or deleted in \
     Proton. Events that are only in Proton are never touched.";

/// A Proton calendar a system calendar may sync into: the account's place among the accounts, the calendar's ID, and
/// its name as the choice says it.
#[derive(Clone)]
struct Into {
    account: usize,
    calendar_id: String,
    label: String,
    /// The calendar as the question names it: “Personal”, or “Personal” of Work with several accounts.
    named: String,
}

/// The group of Calendars from the System, for the Calendar page: filled once the system's calendars, each account's
/// calendars and its choices are read (the system's registry and the stores, no request to Proton).
pub fn calendars_group(accounts: &Accounts) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(CALENDARS_FROM_THE_SYSTEM).description(CALENDARS_ABOUT).build();
    if accounts.is_empty() {
        group.set_visible(false);
        return group;
    }
    let held: Vec<(String, Arc<OpenAccount>)> = accounts.iter().map(|held| (held.label.clone(), Arc::clone(&held.account))).collect();
    let reading: Vec<Arc<OpenAccount>> = held.iter().map(|(_, open)| Arc::clone(open)).collect();
    let weak = group.downgrade();
    tasks::run(
        async move {
            let eds = system_calendars::eds();
            let calendars = if eds.available().await { Some(eds.calendars().await) } else { None };
            let mut each = Vec::new();
            for open in reading {
                let writable: Vec<CalendarInfo> = open.kept_calendars().await.into_iter().filter(|calendar| calendar.writable).collect();
                each.push((writable, open.calendars_from_system().await.unwrap_or_default()));
            }
            (calendars, each)
        },
        move |(calendars, each)| {
            let Some(group) = weak.upgrade() else { return };
            let several = held.len() > 1;
            let mut into = Vec::new();
            let mut chosen = Vec::new();
            for (at, (writable, picked)) in each.into_iter().enumerate() {
                for calendar in writable {
                    let label = if several { format!("Into {} · {}", held[at].0, calendar.name) } else { format!("Into {}", calendar.name) };
                    let named = if several { format!("“{}” of {}", calendar.name, held[at].0) } else { format!("“{}”", calendar.name) };
                    into.push(Into { account: at, calendar_id: calendar.id, label, named });
                }
                chosen.push(picked);
            }
            fill_calendars(&group, Rc::new(held), Rc::new(into), calendars, chosen);
        },
    );
    group
}

/// One system calendar's rows: its own, and what it holds back inside it.
struct CalendarRows {
    calendar: Book,
    row: adw::ExpanderRow,
    added: RefCell<Vec<gtk::Widget>>,
    /// Where it syncs into, by its place among the choices, if anywhere.
    into: RefCell<Option<usize>>,
    /// Whether it has synced into the account it syncs into now, at an earlier start.
    synced_before: Cell<bool>,
}

fn fill_calendars(
    group: &adw::PreferencesGroup,
    held: Rc<Vec<(String, Arc<OpenAccount>)>>,
    into: Rc<Vec<Into>>,
    calendars: Option<Result<Vec<Book>, String>>,
    chosen: Vec<Vec<cera_core::calendar::from_system::ChosenCalendar>>,
) {
    let calendars = match calendars {
        None => return calendars_note(group, NOT_THERE),
        Some(Err(why)) => return calendars_note(group, &why),
        Some(Ok(calendars)) if calendars.is_empty() => return calendars_note(group, "There are no calendars on this computer"),
        Some(Ok(calendars)) => calendars,
    };
    if into.is_empty() {
        return calendars_note(group, "Open the Calendar window once, for your Proton calendars to be listed here");
    }
    let rows: Rc<Vec<Rc<CalendarRows>>> = Rc::new(
        calendars
            .into_iter()
            .enumerate()
            .map(|(at, calendar)| {
                let row = adw::ExpanderRow::builder().use_markup(false).title(&calendar.name).enable_expansion(false).build();
                if at == 0 {
                    // Go To lands on the first calendar.
                    row.set_widget_name(SettingId::SystemCalendars.key());
                }
                group.add(&row);
                let found = chosen.iter().enumerate().find_map(|(account, list)| {
                    let one = list.iter().find(|chosen| chosen.id == calendar.id)?;
                    let at = into.iter().position(|each| each.account == account && each.calendar_id == one.calendar_id)?;
                    Some((at, one.synced_at.is_some()))
                });
                Rc::new(CalendarRows {
                    calendar,
                    row,
                    added: RefCell::new(Vec::new()),
                    into: RefCell::new(found.map(|(at, _)| at)),
                    synced_before: Cell::new(found.is_some_and(|(_, synced)| synced)),
                })
            })
            .collect(),
    );
    for rows in rows.iter() {
        calendar_chooser(rows, &held, &into);
        calendar_shown(rows, &held, &into);
    }
    let (weak, listened, listened_held, listened_into) = (group.downgrade(), Rc::clone(&rows), Rc::clone(&held), Rc::clone(&into));
    system_calendars::listen(Some(Box::new(move || {
        if weak.upgrade().is_none() {
            return;
        }
        for rows in listened.iter() {
            calendar_shown(rows, &listened_held, &listened_into);
        }
    })));
    group.connect_destroy(|_| system_calendars::listen(None));
}

/// A line in place of the calendars, named for Go To.
fn calendars_note(group: &adw::PreferencesGroup, words: &str) {
    let row = adw::ActionRow::builder().use_markup(false).title("Sync Calendars from the System").subtitle(words).build();
    row.set_widget_name(SettingId::SystemCalendars.key());
    group.add(&row);
}

/// The calendar's choice of Off or a Proton calendar.
fn calendar_chooser(rows: &Rc<CalendarRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>, into: &Rc<Vec<Into>>) {
    let mut names = vec!["Off".to_owned()];
    names.extend(into.iter().map(|each| each.label.clone()));
    let list = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let choice = gtk::DropDown::builder().model(&list).valign(gtk::Align::Center).factory(&shortened()).build();
    // The list shows each choice whole; the button only as much as leaves the calendar's name room.
    choice.set_list_factory(Some(&whole()));
    let shown = |at: Option<usize>| at.map_or(0, |at| u32::try_from(at + 1).unwrap_or(0));
    choice.set_selected(shown(*rows.into.borrow()));
    choice.update_property(&[gtk::accessible::Property::Label(&format!("Sync {} into", rows.calendar.name))]);
    rows.row.add_suffix(&choice);
    let (rows, held, into) = (Rc::clone(rows), Rc::clone(held), Rc::clone(into));
    choice.connect_selected_notify(move |choice| {
        let picked = usize::try_from(choice.selected()).ok().and_then(|at| at.checked_sub(1));
        if picked == *rows.into.borrow() {
            return;
        }
        match picked {
            None => calendar_to(&rows, &held, &into, None),
            Some(at) => {
                let before = shown(*rows.into.borrow());
                let dialog = adw::AlertDialog::new(
                    Some(&format!("Sync “{}” into Proton?", rows.calendar.name)),
                    Some(&format!(
                        "Its events are copied into your Proton calendar {} and kept in step: an event changed or deleted in \
                         this calendar is changed or deleted in Proton, and Cera asks first when more than a few would be \
                         deleted at once. A change made in Proton is kept until you choose. Events that are only in Proton \
                         are never touched. Turn it off to stop; the copies then stay in Proton.",
                        into[at].named
                    )),
                );
                dialog.add_responses(&[("cancel", "_Cancel"), ("sync", "_Sync Events")]);
                dialog.set_response_appearance("sync", adw::ResponseAppearance::Suggested);
                dialog.set_close_response("cancel");
                let (rows_sync, held_sync, into_sync, weak) = (Rc::clone(&rows), Rc::clone(&held), Rc::clone(&into), choice.downgrade());
                dialog.connect_response(None, move |_, response| {
                    if response == "sync" {
                        calendar_to(&rows_sync, &held_sync, &into_sync, Some(at));
                    } else if let Some(choice) = weak.upgrade() {
                        choice.set_selected(before);
                    }
                });
                dialog.present(Some(&rows.row));
            }
        }
    });
}

/// A choice in the list, whole, with a check mark on the chosen one as GTK's own list shows it.
fn whole() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(&gtk::Label::builder().xalign(0.0).hexpand(true).build());
        let mark = gtk::Image::from_icon_name("object-select-symbolic");
        item.bind_property("selected", &mark, "visible").sync_create().build();
        line.append(&mark);
        item.set_child(Some(&line));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let label = item.child().and_then(|line| line.first_child()).and_downcast::<gtk::Label>();
        if let (Some(label), Some(text)) = (label, item.item().and_downcast::<gtk::StringObject>()) {
            label.set_text(&text.string());
        }
    });
    factory
}

/// The choice on the button, cut short with an ellipsis past about 24 characters.
fn shortened() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(24).build();
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(label), Some(text)) = (item.child().and_downcast::<gtk::Label>(), item.item().and_downcast::<gtk::StringObject>()) else { return };
        label.set_text(&text.string());
        label.set_tooltip_text(Some(&text.string()));
    });
    factory
}

/// Syncs the calendar into the choice `at`, or into none: one account at a time, the one before let go first.
fn calendar_to(rows: &Rc<CalendarRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>, into: &Rc<Vec<Into>>, at: Option<usize>) {
    let before = rows.into.replace(at);
    // A new choice has not synced yet.
    rows.synced_before.set(false);
    let (id, name) = (rows.calendar.id.clone(), rows.calendar.name.clone());
    if let Some(before) = before
        && at.is_none_or(|at| into[at].account != into[before].account)
    {
        system_calendars::choose(&held[into[before].account].1, &id, &name, None);
    }
    if let Some(at) = at {
        system_calendars::choose(&held[into[at].account].1, &id, &name, Some(into[at].calendar_id.clone()));
    }
    calendar_shown(rows, held, into);
}

/// The calendar's second line and what it holds back, as its account's runs say.
fn calendar_shown(rows: &Rc<CalendarRows>, held: &Rc<Vec<(String, Arc<OpenAccount>)>>, into: &Rc<Vec<Into>>) {
    for widget in rows.added.take() {
        rows.row.remove(&widget);
    }
    let place = rows.calendar.place.clone();
    let with_place = |line: &str| if place.is_empty() { line.to_owned() } else { format!("{place} · {line}") };
    let Some(at) = *rows.into.borrow() else {
        rows.row.set_subtitle(&with_place("Off"));
        rows.row.set_enable_expansion(false);
        return;
    };
    let open = &held[into[at].account].1;
    let state = system_calendars::state(&open.user_id, &rows.calendar.id);
    rows.row.set_subtitle(&with_place(&calendar_line(&state, rows.synced_before.get())));
    let mut added: Vec<gtk::Widget> = Vec::new();
    if !state.held.is_empty() {
        added.push(calendar_deletions_row(rows, open, &state).upcast());
    }
    for conflict in &state.conflicts {
        let row = adw::ActionRow::builder().use_markup(false).title(&conflict.name).subtitle(conflict.words()).subtitle_lines(3).build();
        for (label, take) in [("Use This Computer’s", cera_core::calendar::from_system::Take::System), ("Keep Proton’s", cera_core::calendar::from_system::Take::Proton)] {
            let button = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
            let (open, source, conflict) = (Arc::clone(open), rows.calendar.id.clone(), conflict.clone());
            button.connect_clicked(move |_| system_calendars::resolve(&open, &source, conflict.clone(), take));
            row.add_suffix(&button);
        }
        added.push(row.upcast());
    }
    if !state.skipped.is_empty() {
        let names: Vec<String> = state
            .skipped
            .iter()
            .take(3)
            .map(|(name, why)| if name.is_empty() { why.clone() } else { format!("{name}: {why}") })
            .collect();
        let more = state.skipped.len().saturating_sub(3);
        let subtitle = if more > 0 { format!("{}; and {more} more", names.join("; ")) } else { names.join("; ") };
        let title = if state.skipped.len() == 1 { "1 event not copied in full".to_owned() } else { format!("{} events not copied in full", state.skipped.len()) };
        added.push(adw::ActionRow::builder().use_markup(false).title(title).subtitle(subtitle).subtitle_lines(3).build().upcast());
    }
    if let Some(backup) = &state.backup {
        added.push(
            adw::ActionRow::builder().use_markup(false)
                .title("What was replaced or deleted was saved first")
                .subtitle(backup.display().to_string())
                .subtitle_selectable(true)
                .build()
                .upcast(),
        );
    }
    rows.row.set_enable_expansion(!added.is_empty());
    rows.row.set_expanded(!state.held.is_empty() || !state.conflicts.is_empty());
    for widget in &added {
        rows.row.add_row(widget);
    }
    rows.added.replace(added);
}

/// The calendar's line: its run's progress, or what its last run said.
fn calendar_line(state: &system_calendars::State, synced_before: bool) -> String {
    match (state.running, &state.line) {
        (Some((_, 0)), _) => "Syncing…".to_owned(),
        (Some((done, total)), _) => format!("Syncing: {done} of {total} steps"),
        (None, Some(line)) => line.clone(),
        (None, None) => if synced_before { "Waiting for the next sync" } else { "Waiting for the first sync" }.to_owned(),
    }
}

/// The deletions waiting for the person, with Delete….
fn calendar_deletions_row(rows: &Rc<CalendarRows>, open: &Arc<OpenAccount>, state: &system_calendars::State) -> adw::ActionRow {
    let count: usize = state.held.iter().map(|(_, _, count)| count).sum();
    let names: Vec<&str> = state.held.iter().take(3).map(|(_, name, _)| name.as_str()).collect();
    let row = adw::ActionRow::builder().use_markup(false)
        .title(format!("{count} events or occurrences were deleted from this calendar"))
        .subtitle(format!("{}{}: still in Proton until you choose", names.join(", "), if state.held.len() > 3 { ", …" } else { "" }))
        .build();
    let delete = gtk::Button::builder().label("Delete…").valign(gtk::Align::Center).css_classes(["destructive-action"]).build();
    let series: BTreeSet<String> = state.held.iter().map(|(uid, _, _)| uid.clone()).collect();
    let (open, source, name, weak) = (Arc::clone(open), rows.calendar.id.clone(), rows.calendar.name.clone(), rows.row.downgrade());
    delete.connect_clicked(move |_| {
        let dialog = adw::AlertDialog::new(
            Some(&format!("Delete {count} Events from Proton?")),
            Some(&format!(
                "They were deleted from “{name}”. Cera first saves them in an iCalendar file, in its own folder’s \
                 system-calendars/backups, then deletes them from Proton."
            )),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let (open, source, series) = (Arc::clone(&open), source.clone(), series.clone());
        dialog.connect_response(Some("delete"), move |_, _| system_calendars::allow_deletions(&open, &source, series.clone()));
        if let Some(row) = weak.upgrade() {
            dialog.present(Some(&row));
        }
    });
    row.add_suffix(&delete);
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calendars_line_says_its_progress_or_its_last_run() {
        assert_eq!(calendar_line(&system_calendars::State::default(), false), "Waiting for the first sync");
        assert_eq!(calendar_line(&system_calendars::State::default(), true), "Waiting for the next sync");
        assert_eq!(calendar_line(&system_calendars::State { running: Some((12, 211)), ..Default::default() }, true), "Syncing: 12 of 211 steps");
    }

    #[test]
    fn a_books_line_says_its_progress_or_its_last_run() {
        assert_eq!(line_of(&State::default()), "Waiting for the first sync");
        assert_eq!(line_of(&State { running: Some((0, 0)), ..State::default() }), "Syncing…");
        assert_eq!(line_of(&State { running: Some((2, 13)), ..State::default() }), "Syncing: 2 of 13 steps");
        assert_eq!(line_of(&State { line: Some("In step: 3 contacts".to_owned()), ..State::default() }), "In step: 3 contacts");
    }
}
