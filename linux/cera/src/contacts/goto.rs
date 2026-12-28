//! Go To over the Contacts window (DESIGN.md, "What Go To is for, and its rules"): every contact of every account as a
//! row (a person has no one act people want most, so Enter opens their actions, Show Contact first as the window's
//! own), the window's commands from the core's table, and the settings. What is searched is the list the window holds
//! (rule 7: gathered as the list opens).

use std::rc::Rc;

use adw::prelude::*;

use cera_core::commands::Platform;
use cera_core::contacts_commands::Context;
use cera_core::goto::{Row, contact_actions, contact_row};

use super::ContactsWindow;
use crate::goto::{Before, Level};

/// What shows before anything is typed: the commands and contacts used most lately.
const FIRST: &[&str] = &["cmd:", "contact:"];

pub(super) fn open(window: &ContactsWindow, text: &str) {
    let inner = window.inner();
    if !text.is_empty() && inner.goto.type_in(text) {
        return;
    }
    // The card's commands act on one contact; Delete on every one selected, named by the first.
    let chosen: Vec<_> = inner.chosen.borrow().iter().filter_map(|key| window.entry(key)).collect();
    let selected = window.selected_entry();
    let title = chosen.first().map(|entry| entry.title(inner.style.get()));
    let grouping = window.grouping();
    let context = Context {
        has_sidebar: inner.has_sidebar.get(),
        sidebar: inner.split.shows_sidebar(),
        selected: title.as_deref(),
        has_address: selected.as_ref().is_some_and(|entry| !entry.emails.is_empty()),
        selected_count: chosen.len(),
        can_edit: !window.is_editing() && selected.is_some() && window.editable_card().is_some(),
        can_undo: !window.is_editing() && window.has_undo(),
        can_group: !window.is_editing() && grouping.can_group,
        mergeable: !window.is_editing() && grouping.mergeable,
        can_make_groups: !window.is_editing() && grouping.can_make_groups,
        group: grouping.group.as_ref().filter(|_| !window.is_editing()).map(|(_, _, name)| name.as_str()),
        order: inner.order.get(),
        style: inner.style.get(),
    };
    let mut rows = cera_core::contacts_commands::rows(Platform::Linux, &context);
    let style = inner.style.get();
    rows.extend(
        inner.entries.borrow().iter().map(|entry| contact_row(&entry.key(), &entry.title(style), &entry.emails, entry.whose.as_deref())),
    );
    rows.extend(cera_core::settings_rows::goto_rows(Platform::Linux));
    let this = window.clone();
    let level = Level {
        title: "Go To".to_owned(),
        placeholder: "Go to a contact, a command or a setting".to_owned(),
        header: None,
        rows,
        reads: None,
        before: Before::With(FIRST, 12),
        create: None,
        search: None,
        suggest: false,
        learned: Rc::clone(&inner.learned),
        act: Rc::new(move |row, _| picked(&this, row)),
    };
    inner.goto.open(&inner.window, level, text);
}

/// What Enter on a row does: a contact opens their actions; a command does itself.
fn picked(window: &ContactsWindow, row: &Row) -> Option<Level> {
    let inner = window.inner();
    let (kind, rest) = row.id.split_once(':').unwrap_or((row.id.as_str(), ""));
    match kind {
        "contact" => {
            // The rows are the contacts as they were when Go To opened: one deleted elsewhere since says so.
            let level = contact_level(window, rest);
            if level.is_none() {
                window.toast("That contact was deleted");
            }
            return level;
        }
        "set" => {
            if let Some(id) = cera_core::settings_rows::of_row(&row.id) {
                let _ = inner.window.application().map(|app| app.activate_action("mail", None));
                if let Some(mail) = crate::application::mail() {
                    crate::preferences::show_row(&mail, id);
                }
            }
        }
        "cmd" if rest == "mail-window" || rest == "calendar-window" => {
            let window_name = rest.trim_end_matches("-window");
            let _ = inner.window.application().map(|app| app.activate_action(window_name, None));
        }
        "cmd" => {
            let _ = gtk::prelude::WidgetExt::activate_action(&inner.window, &format!("win.{rest}"), None);
        }
        _ => {}
    }
    None
}

/// A contact's actions (rule 3), the contact at the top: Show Contact, then New Message, Show Mail and Copy Address
/// for their addresses.
fn contact_level(window: &ContactsWindow, key: &str) -> Option<Level> {
    let entry = window.entry(key)?;
    let inner = window.inner();
    let name = entry.title(inner.style.get());
    let header = (name.clone(), entry.emails.first().cloned().unwrap_or_else(|| entry.whose.clone().unwrap_or_default()));
    let this = window.clone();
    let shown = entry.clone();
    Some(Level {
        title: name.clone(),
        placeholder: format!("Actions for {name}"),
        header: Some(header),
        rows: contact_actions(&entry.emails),
        reads: None,
        before: Before::All,
        create: None,
        search: None,
        suggest: false,
        learned: Rc::clone(&inner.learned),
        act: Rc::new(move |row, _| {
            // `act:new-message` for the one address, `act:new-message:a@b` for one of several.
            let mut parts = row.id.splitn(3, ':');
            let (_, action, address) = (parts.next(), parts.next().unwrap_or_default(), parts.next());
            match action {
                "show-contact" => this.show_key(&shown.key()),
                "edit-contact" => this.edit_key(&shown.key()),
                // On the contact's addresses as the list has them: nothing is selected, read or fetched.
                "new-message" => this.write_to_entry(&shown, address),
                "show-mail" => this.show_mail_of(&shown, address),
                "copy-address" => this.copy_address_of(&shown, address),
                "new-event-with" => this.new_event_with_entry(&shown, address),
                _ => {}
            }
            None
        }),
    })
}
