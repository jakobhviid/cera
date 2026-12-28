//! Go To over the Contacts window (DESIGN.md, "What Go To is for, and its rules", "One list, everywhere"): the one list
//! every window shows (`crate::one_list`), the contact selected first (a person's actions, with the window's keys:
//! everything but Show Contact, since it is shown), everyone known as people whose Enter opens their actions, and the
//! window's own commands from the core's table. What is searched is the list the window holds (rule 7: gathered as the
//! list opens), its contacts standing in for the store's last read.

use std::rc::Rc;

use cera_core::commands::Platform;
use cera_core::contacts_commands::Context;
use cera_core::goto::Row;
use cera_core::one_list::{self, Here};

use super::ContactsWindow;
use crate::goto::Level;
use crate::one_list::Known;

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
    let style = inner.style.get();
    let contacts: Vec<Known> = inner
        .entries
        .borrow()
        .iter()
        .flat_map(|entry| {
            let known = |address: Option<String>| Known {
                name: entry.title(style),
                address,
                card: Some(entry.key()),
                whose: entry.whose.clone(),
                user_id: Some(entry.user_id.clone()),
            };
            if entry.emails.is_empty() { vec![known(None)] } else { entry.emails.iter().map(|email| known(Some(email.clone()))).collect() }
        })
        .collect();
    crate::one_list::seen_contacts(contacts);
    let mut parts = crate::one_list::gather(Here::Contacts);
    // The contact in view: a person's actions, the card's own key on Edit Contact; Show Contact is what is shown.
    if let Some(entry) = selected.as_ref().filter(|_| chosen.len() <= 1) {
        let known = in_view_person(window, entry);
        let rows = one_list::keyed(one_list::person_actions(crate::one_list::facts_of(&known)), Here::Contacts, Platform::Linux)
            .into_iter()
            .filter(|row| row.id != "act:show-contact")
            .collect();
        parts.in_view = one_list::in_view(rows, Some(&known.name));
    }
    parts.commands = cera_core::contacts_commands::rows(Platform::Linux, &context);
    let this = window.clone();
    let level = crate::one_list::top_level(Here::Contacts, parts, &inner.learned, Rc::new(move |row, typed| picked(&this, row, typed)));
    inner.goto.open(&inner.window, level, text);
}

/// The contact selected, as a person: its first address the one its actions act on, as the card's buttons do.
fn in_view_person(window: &ContactsWindow, entry: &cera_core::contacts::Entry) -> Known {
    Known {
        name: entry.title(window.inner().style.get()),
        address: entry.address(None),
        card: Some(entry.key()),
        whose: entry.whose.clone(),
        user_id: Some(entry.user_id.clone()),
    }
}

/// What Enter on a row does: a person or an event opens their actions; a command does itself; an action of the
/// contact in view acts on it.
fn picked(window: &ContactsWindow, row: &Row, typed: &str) -> Option<Level> {
    let inner = window.inner();
    match crate::one_list::picked(Here::Contacts, row, typed, &inner.learned) {
        crate::one_list::Picked::Level(level) => return Some(*level),
        crate::one_list::Picked::Done => return None,
        crate::one_list::Picked::Not => {}
    }
    let (kind, rest) = row.id.split_once(':').unwrap_or((row.id.as_str(), ""));
    match kind {
        "act" => {
            let entry = window.selected_entry()?;
            let known = in_view_person(window, &entry);
            match rest {
                // On the contact's addresses as the list has them: nothing is selected, read or fetched.
                "edit-contact" => window.edit_key(&entry.key()),
                "new-message" => window.write_to_entry(&entry, None),
                "show-mail" => window.show_mail_of(&entry, None),
                "copy-address" => window.copy_address_of(&entry, None),
                "new-event-with" => window.new_event_with_entry(&entry, None),
                _ => return crate::one_list::act_on_person(&known, &row.id, &inner.learned),
            }
        }
        "cmd" => {
            let _ = gtk::prelude::WidgetExt::activate_action(&inner.window, &format!("win.{rest}"), None);
        }
        _ => {}
    }
    None
}
