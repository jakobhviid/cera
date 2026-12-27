//! The person popover on a name in a message's head (DESIGN.md, "Moving between the windows", 1): a click, or Enter or
//! Space with the name focused, opens the person's actions, the core's own (`cera_core::goto::person_actions`) so
//! Go To's list and the popover agree: Show Mail, New Message, Show Contact and Edit Contact for a contact or Add to
//! Contacts… for a person who is not, Copy Address. Whether the person is a contact is what the window already holds
//! of the contacts: opening the popover asks nobody anything. Its rows act on Enter or a click, no modifier changing
//! what Enter does (DESIGN.md, "What Go To is for, and its rules", 1), and Escape closes it with the focus back.

use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::goto::{Window, person_actions};

use crate::mail_window::MailWindow;

/// A flat button holding `child` that opens `name`'s popover, `address` the one clicked, made for a message that came to
/// `account` (called `account_name` when more than one is open), which is where Add to Contacts… makes the card.
pub fn button(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    account_name: Option<&str>,
    name: &str,
    address: &str,
    child: &impl IsA<gtk::Widget>,
) -> gtk::Button {
    let button = gtk::Button::builder().child(child).css_classes(["flat", "person"]).valign(gtk::Align::Center).build();
    let who = if name.trim().is_empty() || name == address { address.to_owned() } else { format!("{name}, {address}") };
    button.set_tooltip_text(Some(&format!("Actions for {who}")));
    button.update_property(&[gtk::accessible::Property::Label(&format!("Actions for {who}"))]);
    let (window, user_id) = (window.clone(), account.user_id.clone());
    let (name, address, account_name) = (name.to_owned(), address.to_owned(), account_name.map(str::to_owned));
    // Made as it opens, so the contacts the window holds by then say what the person is.
    button.connect_clicked(move |button| {
        let popover = popover(&window, &user_id, account_name.as_deref(), &name, &address);
        popover.set_parent(button);
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            gtk::glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    });
    button
}

fn popover(window: &MailWindow, user_id: &str, account_name: Option<&str>, name: &str, address: &str) -> gtk::Popover {
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(6).margin_end(6).margin_bottom(6).build();
    let shown = if name.trim().is_empty() { address } else { name };
    head.append(&gtk::Label::builder().label(shown).xalign(0.0).css_classes(["heading"]).selectable(false).build());
    if shown != address {
        head.append(&gtk::Label::builder().label(address).xalign(0.0).css_classes(["dimmed"]).build());
    }
    if let Some(account) = account_name {
        head.append(&gtk::Label::builder().label(account).xalign(0.0).css_classes(["dimmed", "caption"]).build());
    }
    content.append(&head);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).activate_on_single_click(true).build();
    list.update_property(&[gtk::accessible::Property::Label("Actions")]);
    let popover = gtk::Popover::builder().child(&content).build();
    for row in person_actions(Window::Mail, window.is_contact(address)) {
        let line = gtk::ListBoxRow::builder().child(&gtk::Label::builder().label(&row.title).xalign(0.0).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build()).build();
        line.set_widget_name(&row.id);
        list.append(&line);
    }
    {
        let (window, popover, user_id, name, address) =
            (window.clone(), popover.clone(), user_id.to_owned(), name.to_owned(), address.to_owned());
        list.connect_row_activated(move |_, row| {
            popover.popdown();
            window.person_act(&row.widget_name(), &name, &address, Some(&user_id));
        });
    }
    // The first row is where Enter acts from the start (the list's first row, as Go To highlights its first).
    if let Some(first) = list.row_at_index(0) {
        list.select_row(Some(&first));
        let first = first.clone();
        popover.connect_map(move |_| {
            first.grab_focus();
        });
    }
    content.append(&list);
    popover
}
