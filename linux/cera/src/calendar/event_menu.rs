//! An event's right click (DESIGN.md, "The Calendar window", "An event's menu"): on the day, week, month and agenda
//! views' events, by a right click, or the Menu key or Shift+F10 on the event with the focus. Its entries and their
//! order are the core's (`cera_core::one_list::event_menu`: the one list's actions with the window's Edit…, Copy and
//! Delete, the frequent first and Delete last in a group of its own). Each does what the popover's, Go To's or the
//! window's key for it does, on that event; none asks Proton for more than those do. Opening it selects the event,
//! so the window's keys act on it after.

use adw::prelude::*;
use cera_core::invitations::Answer;
use gtk::{gdk, gio, glib};

use super::{CalendarWindow, Item, answers, edit, with_mail};

/// Every action the menu can hold, by the name after `act:`.
const ACTIONS: &[&str] =
    &["open-event", "join", "edit", "duplicate", "copy", "accept", "maybe", "decline", "show-invitation", "show-message", "email-attendees", "delete", "remove"];

/// Gives `widget`, the button or row of the event `item`, its menu. The event is read from the window as the menu
/// opens, `item` (as it was drawn) only where the window no longer holds it: a button is used again while its event
/// looks the same.
pub fn attach(window: &CalendarWindow, widget: &impl IsA<gtk::Widget>, item: &Item) {
    let widget = widget.upcast_ref::<gtk::Widget>();
    let open = {
        let (window, weak, key, item) = (window.clone(), widget.downgrade(), item.key(), item.clone());
        std::rc::Rc::new(move |at: Option<(f64, f64)>| {
            let Some(widget) = weak.upgrade() else { return };
            let item = window.item(&key).unwrap_or_else(|| item.clone());
            show(&window, &widget, &item, at);
        })
    };
    let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let open = std::rc::Rc::clone(&open);
        secondary.connect_pressed(move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            open(Some((x, y)));
        });
    }
    widget.add_controller(secondary);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if menu_key(key, modifiers) {
            open(None);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    widget.add_controller(keys);
}

/// The Menu key, or Shift+F10.
fn menu_key(key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    let held = modifiers & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SHIFT_MASK);
    (key == gdk::Key::Menu && held.is_empty()) || (key == gdk::Key::F10 && held == gdk::ModifierType::SHIFT_MASK)
}

/// The menu's model for `item`: the core's groups as sections.
pub(super) fn model(item: &Item) -> gio::Menu {
    let asks_first = (item.occurrence.recurring || item.occurrence.changed_occurrence) && item.occurrence.attendees.is_empty();
    let model = gio::Menu::new();
    for group in cera_core::one_list::event_menu(super::goto::item_facts(item), asks_first) {
        let section = gio::Menu::new();
        for (id, title) in group {
            section.append_item(&keyed_item(&title, &format!("event-menu.{}", id.trim_start_matches("act:")), &id));
        }
        model.append_section(None, &section);
    }
    model
}

/// A menu entry with its key shown at its end, dimmed, as GNOME's menus show an accelerator (`accel`): the window's key
/// that does exactly the entry (`cera_core::one_list::event_menu_key`).
fn keyed_item(title: &str, action: &str, id: &str) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(title), Some(action));
    if let Some(key) = cera_core::one_list::event_menu_key(id, cera_core::commands::Platform::Linux) {
        item.set_attribute_value("accel", Some(&key.to_variant()));
    }
    item
}

/// Opens `item`'s menu at `widget`, at the pointer where it was a click.
fn show(window: &CalendarWindow, widget: &gtk::Widget, item: &Item, at: Option<(f64, f64)>) {
    window.select(Some(item.key()));
    let actions = gio::SimpleActionGroup::new();
    for name in ACTIONS {
        let action = gio::SimpleAction::new(name, None);
        let (window, item, weak) = (window.clone(), item.clone(), widget.downgrade());
        // Once the menu has closed, so what it opens (the event's popover, a dialog) is not closed with it.
        action.connect_activate(move |_, _| {
            let (window, item, weak) = (window.clone(), item.clone(), weak.clone());
            glib::idle_add_local_once(move || run(&window, &item, name, weak.upgrade()));
        });
        actions.add_action(&action);
    }
    widget.insert_action_group("event-menu", Some(&actions));
    let popover = gtk::PopoverMenu::from_model(Some(&model(item)));
    popover.set_parent(widget);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    if let Some((x, y)) = at {
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    }
    crate::popovers::unparent_when_closed(&popover);
    popover.popup();
}

/// The entries the event's card shows itself, which its menu leaves out: Open (it is open), Edit… (its button), Join
/// Meeting (its meeting line), Delete and Remove from Calendar (the delete button of its header, the maintainer's
/// "I need delete often. The others stay in the menu", 2026-12-30), and the answers while they show at its top.
fn on_the_card(id: &str, answers_shown: bool) -> bool {
    matches!(id, "open-event" | "edit" | "join" | "delete" | "remove") || (answers_shown && matches!(id, "accept" | "maybe" | "decline"))
}

/// The event card's menu on `button` (DESIGN.md, "The event's card"): the same list as the right click's, in its order
/// (Duplicate and Copy; Show Invitation in Mail, Show Message, Email Attendees…), without what the card shows itself. Each closes the card, then does what the right click's does.
pub(super) fn card_menu(window: &CalendarWindow, item: &Item, button: &gtk::MenuButton, answers_shown: bool) {
    let asks_first = (item.occurrence.recurring || item.occurrence.changed_occurrence) && item.occurrence.attendees.is_empty();
    let model = gio::Menu::new();
    let actions = gio::SimpleActionGroup::new();
    for group in cera_core::one_list::event_menu(super::goto::item_facts(item), asks_first) {
        let section = gio::Menu::new();
        for (id, title) in group {
            let name = id.trim_start_matches("act:").to_owned();
            if on_the_card(&name, answers_shown) {
                continue;
            }
            section.append_item(&keyed_item(&title, &format!("card-menu.{name}"), &id));
            let action = gio::SimpleAction::new(&name, None);
            let (window, item, weak) = (window.clone(), item.clone(), button.downgrade());
            action.connect_activate(move |_, _| {
                if let Some(button) = weak.upgrade() {
                    super::popover::close_popover(&button);
                }
                // Once the menu and the card have closed, so what it opens (a dialog, a composer) is not closed with
                // them.
                let (window, item, name) = (window.clone(), item.clone(), name.clone());
                glib::idle_add_local_once(move || run(&window, &item, &name, None));
            });
            actions.add_action(&action);
        }
        if section.n_items() > 0 {
            model.append_section(None, &section);
        }
    }
    button.set_menu_model(Some(&model));
    button.insert_action_group("card-menu", Some(&actions));
}

/// Does the entry `name` on `item`.
fn run(window: &CalendarWindow, item: &Item, name: &str, widget: Option<gtk::Widget>) {
    let open = || edit::account(window, &item.user_id);
    match name {
        "open-event" => {
            if let Some(widget) = widget {
                window.open_item(item, &widget);
            }
        }
        "join" => {
            if let Some(link) = &item.occurrence.link {
                gtk::UriLauncher::new(link).launch(Some(window.window()), gio::Cancellable::NONE, |_| {});
            }
        }
        "edit" => super::pane::open_at(window, item, None),
        "duplicate" => edit::duplicate(window, item),
        "copy" => edit::copy(window, item),
        "accept" => window.answer_item(item, Answer::Yes),
        "maybe" => window.answer_item(item, Answer::Maybe),
        "decline" => window.answer_item(item, Answer::No),
        "show-invitation" => {
            if let Some(open) = open() {
                let organizer = item.occurrence.organizer.as_ref().map(|organizer| organizer.email.clone());
                answers::show_in_mail(open, item.user_id.clone(), item.calendar.id.clone(), item.occurrence.event_id.clone(), organizer);
            }
        }
        "show-message" => {
            if let Some(open) = open() {
                with_mail::show_message(open, item);
            }
        }
        "email-attendees" => {
            if let Some(open) = open() {
                with_mail::email_attendees(open, item);
            }
        }
        "delete" => edit::delete(window, item),
        "remove" => edit::remove_invitation(window, item),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry the core can give has an action here, and the keys that open it are the Menu key and Shift+F10.
    #[test]
    fn every_entry_has_its_action_and_the_keys_open_it() {
        let all = cera_core::one_list::EventFacts { link: true, invited: Some(None), cancelled: false, can_change: true, can_remove: false, attendees: true, from_message: true };
        for (id, _) in cera_core::one_list::event_menu(all, true).into_iter().flatten() {
            assert!(ACTIONS.contains(&id.trim_start_matches("act:")), "{id} has no action");
        }
        assert!(menu_key(gdk::Key::Menu, gdk::ModifierType::empty()));
        assert!(menu_key(gdk::Key::F10, gdk::ModifierType::SHIFT_MASK));
        assert!(!menu_key(gdk::Key::F10, gdk::ModifierType::empty()), "F10 alone is the window's menu");
        assert!(!menu_key(gdk::Key::F10, gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::CONTROL_MASK));
    }

    /// The card's menu leaves out what the card shows itself (Open, Edit…, Join Meeting, Delete and Remove from
    /// Calendar…, the answers while they show at its top), and keeps the rest of the right click's list.
    #[test]
    fn the_cards_menu_leaves_out_what_the_card_shows() {
        for shown in ["open-event", "edit", "join", "delete", "remove"] {
            assert!(on_the_card(shown, false), "{shown}");
        }
        assert!(on_the_card("accept", true) && on_the_card("decline", true));
        assert!(!on_the_card("accept", false), "without the answers at its top, the menu keeps them");
        for kept in ["duplicate", "copy", "show-invitation", "show-message", "email-attendees"] {
            assert!(!on_the_card(kept, true), "{kept}");
        }
    }
}
