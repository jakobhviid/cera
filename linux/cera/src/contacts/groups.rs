//! The Contacts window's groups (DESIGN.md, "The Contacts window"): New Group… (the main menu, Ctrl+Shift+N, Go To and a
//! row under an account's groups), Rename… and Delete Group… on a group (its row's right click, Go To with the group
//! shown), Add to Group… for the contacts selected (the row's menu, the page of several, Go To), and contacts dropped on
//! a group's row. Each is the web app's one request (`cera_core::contacts`' groups); a plan with no contact groups is
//! offered none of them, as Proton refuses them there. Every account is a key: contacts join only their own account's
//! groups.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::contacts::{ContactGroupRow, Entry};
use cera_core::core::OpenAccount;
use cera_core::places::palette;
use gtk::{gdk, gio, glib};

use super::edit::{retry_helps, why};
use super::{ContactsWindow, Filter, dot_class};
use crate::model::label;
use crate::tasks;

/// What the groups' commands can act on as the window stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Grouping {
    /// The contacts selected are of one account whose plan has groups, and it has a group.
    pub can_group: bool,
    /// Two contacts or more are selected, all of one account.
    pub mergeable: bool,
    /// An open account's plan has groups.
    pub can_make_groups: bool,
    /// The group the list shows, when its account's plan has groups: its account and ID, and its name.
    pub group: Option<(String, String, String)>,
}

/// A group name's problem, in words, or none: a name is needed, and an account's groups are told apart by their names.
pub(super) fn name_problem(groups: &[ContactGroupRow], name: &str, except: Option<&str>) -> Option<&'static str> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return Some("A name is needed");
    }
    groups
        .iter()
        .any(|group| Some(group.id.as_str()) != except && group.name.trim().to_lowercase() == name)
        .then_some("A group of this name exists")
}

impl ContactsWindow {
    /// What the groups' commands can act on now.
    pub(super) fn grouping(&self) -> Grouping {
        let inner = self.inner();
        let chosen: Vec<Entry> = inner.chosen.borrow().iter().filter_map(|key| self.entry(key)).collect();
        let one_account = chosen.first().map(|first| first.user_id.clone()).filter(|first| chosen.iter().all(|entry| entry.user_id == *first));
        let held = inner.held.borrow();
        let paid_with_groups = |user: &str| held.iter().any(|held| held.account.user_id == user && held.paid && !held.groups.is_empty());
        let group = match &*inner.filter.borrow() {
            Filter::Group { user_id, id, .. } => held
                .iter()
                .find(|held| held.account.user_id == *user_id && held.paid)
                .and_then(|held| held.groups.iter().find(|group| group.id == *id))
                .map(|group| (user_id.clone(), id.clone(), group.name.clone())),
            Filter::All => None,
        };
        Grouping {
            can_group: one_account.as_deref().is_some_and(paid_with_groups),
            mergeable: chosen.len() > 1 && one_account.is_some(),
            can_make_groups: held.iter().any(|held| held.paid),
            group,
        }
    }

    /// The groups' and merging's actions.
    pub(super) fn add_group_actions(&self) {
        let inner = self.inner();
        for (name, run) in [
            ("add-to-group", (|this: &ContactsWindow| this.add_to_group_dialog()) as fn(&ContactsWindow)),
            ("new-group", |this| this.group_editor(None)),
            ("rename-group", |this| {
                if let Some((user_id, id, _)) = this.grouping().group {
                    this.group_editor(Some((user_id, id)));
                }
            }),
            ("delete-group", |this| this.ask_to_delete_group()),
            ("merge-contacts", |this| this.merge_chosen()),
            ("look-for-duplicates", |this| this.look_for_duplicates()),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            inner.window.add_action(&action);
        }
        // The sidebar's "New Group…" rows and a group's right click.
        let this = self.clone();
        inner.groups.connect_row_activated(move |_, row| {
            if let Some(user_id) = row.widget_name().strip_prefix("new-group:") {
                this.group_editor_in(Some(user_id.to_owned()), None);
            }
        });
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let this = self.clone();
        click.connect_pressed(move |gesture, _, x, y| {
            let groups = &this.inner().groups;
            let Some(row) = groups.row_at_y(y as i32) else { return };
            if !row.widget_name().starts_with("group:") {
                return;
            }
            gesture.set_state(gtk::EventSequenceState::Claimed);
            // The group is shown first, so the menu's commands act on the one under the pointer.
            groups.select_row(Some(&row));
            let menu = gio::Menu::new();
            menu.append(Some("Rename…"), Some("win.rename-group"));
            menu.append(Some("Delete Group…"), Some("win.delete-group"));
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(groups);
            popover.set_has_arrow(false);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.connect_closed(|popover| {
                let popover = popover.clone();
                glib::idle_add_local_once(move || popover.unparent());
            });
            popover.popup();
        });
        inner.groups.add_controller(click);
    }

    /// The groups' and merging's actions, on as the window stands.
    pub(super) fn update_group_commands(&self) {
        let inner = self.inner();
        let free = !self.is_editing() && inner.model.borrow().is_some();
        let grouping = self.grouping();
        let set = |name: &str, on: bool| {
            if let Some(action) = inner.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        set("add-to-group", free && grouping.can_group);
        set("merge-contacts", free && grouping.mergeable);
        set("look-for-duplicates", free && !inner.entries.borrow().is_empty());
        set("new-group", free && grouping.can_make_groups);
        set("rename-group", free && grouping.group.is_some());
        set("delete-group", free && grouping.group.is_some());
    }

    /// A group's row takes contacts dragged from the list: those of its own account join it, in one request. Anything
    /// else is not taken, so the row shows no drop.
    pub(super) fn group_row_drops(&self, row: &gtk::ListBoxRow, user_id: &str, group: &str, name: &str) {
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
        let (owner, paid) = (user_id.to_owned(), self.inner().held.borrow().iter().any(|held| held.account.user_id == user_id && held.paid));
        target.connect_accept(move |_, _| paid && super::dragged().is_some_and(|dragged| dragged.user_id.as_deref() == Some(owner.as_str())));
        let (this, group, name) = (self.clone(), group.to_owned(), name.to_owned());
        target.connect_drop(move |_, _, _, _| {
            let Some(dragged) = super::dragged() else { return false };
            let entries: Vec<Entry> = dragged.keys.iter().filter_map(|key| this.entry(key)).collect();
            if entries.is_empty() {
                return false;
            }
            this.add_to_group(entries, group.clone(), name.clone());
            true
        });
        row.add_controller(target);
    }

    /// Add to Group…: the groups of the selection's account, each a row; Enter or a click on one puts every address of
    /// the contacts selected in it.
    fn add_to_group_dialog(&self) {
        let inner = self.inner();
        if !self.grouping().can_group {
            return;
        }
        let entries: Vec<Entry> = inner.chosen.borrow().iter().filter_map(|key| self.entry(key)).collect();
        let Some(user_id) = entries.first().map(|entry| entry.user_id.clone()) else { return };
        let groups = inner.held.borrow().iter().find(|held| held.account.user_id == user_id).map(|held| held.groups.clone()).unwrap_or_default();
        let heading = match entries.as_slice() {
            [one] => format!("Add “{}” to a Group", one.title(inner.style.get())),
            many => format!("Add {} Contacts to a Group", many.len()),
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some("Every address of the contacts joins the group chosen."));
        let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        list.update_property(&[gtk::accessible::Property::Label("Groups")]);
        for group in &groups {
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(&group.name).as_str()).activatable(true).build();
            let dot = gtk::Image::from_icon_name("media-record-symbolic");
            if let Some(class) = dot_class(&group.color) {
                dot.add_css_class(&class);
            }
            row.add_prefix(&dot);
            row.add_suffix(&gtk::Label::builder().label(group.members.to_string()).css_classes(["dimmed", "numeric"]).build());
            row.set_widget_name(&group.id);
            list.append(&row);
        }
        dialog.set_extra_child(Some(&list));
        dialog.add_responses(&[("cancel", "_Cancel")]);
        dialog.set_close_response("cancel");
        let (this, weak) = (self.clone(), dialog.downgrade());
        list.connect_row_activated(move |_, row| {
            let id = row.widget_name().to_string();
            let name = groups.iter().find(|group| group.id == id).map(|group| group.name.clone()).unwrap_or_default();
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
            this.add_to_group(entries.clone(), id, name);
        });
        dialog.present(Some(&inner.window));
    }

    /// Puts every address of `entries` (one account's) in the group `group`, named `name`; Undo takes out what joined.
    fn add_to_group(&self, entries: Vec<Entry>, group: String, name: String) {
        let Some(user_id) = entries.first().map(|entry| entry.user_id.clone()) else { return };
        if entries.iter().any(|entry| entry.user_id != user_id) {
            self.toast("Contacts join only their own account's groups");
            return;
        }
        let Some(open) = self.open_of(&user_id) else { return };
        let ids: Vec<u64> = entries.iter().map(|entry| entry.id).collect();
        let (this, asked) = (self.clone(), group.clone());
        tasks::run(async move { open.add_contacts_to_group(&ids, &asked).await }, move |done| match done {
            Ok(joined) if joined.is_empty() => this.toast(&format!("Already in “{name}”")),
            Ok(joined) => {
                let count = entries.len();
                this.push_undo(super::edit::Undo::Joined { user_id: user_id.clone(), group: group.clone(), addresses: joined });
                this.toast_with_undo(&if count == 1 { format!("Added to “{name}”") } else { format!("{count} contacts added to “{name}”") });
                this.read();
            }
            Err(error) => {
                let said = format!("The contacts could not be added to “{name}”: {}", why(&error));
                if retry_helps(&error) {
                    let again = this.clone();
                    this.toast_retry(&said, move || again.add_to_group(entries.clone(), group.clone(), name.clone()));
                } else {
                    this.toast(&said);
                }
            }
        });
    }

    /// New Group… or Rename…: the group's name and colour, as the web app's group editor has them. `group` is the
    /// account and ID of the group renamed; none makes one, in the account of the group or card shown (asked when two
    /// accounts have groups).
    fn group_editor(&self, group: Option<(String, String)>) {
        match group {
            Some((user_id, id)) => self.group_editor_in(Some(user_id), Some(id)),
            None => {
                let inner = self.inner();
                let shown = match &*inner.filter.borrow() {
                    Filter::Group { user_id, .. } => Some(user_id.clone()),
                    Filter::All => inner.selected.borrow().as_ref().and_then(|key| self.entry(key)).map(|entry| entry.user_id),
                };
                self.group_editor_in(shown, None);
            }
        }
    }

    fn group_editor_in(&self, user_id: Option<String>, id: Option<String>) {
        let inner = self.inner();
        let paid: Vec<(String, String, Arc<OpenAccount>, Vec<ContactGroupRow>)> = inner
            .held
            .borrow()
            .iter()
            .filter(|held| held.paid)
            .map(|held| (held.account.user_id.clone(), label(&held.account), Arc::clone(&held.open), held.groups.clone()))
            .collect();
        if paid.is_empty() {
            self.toast("Contact groups need a paid Proton plan");
            return;
        }
        let renaming = id.clone().and_then(|id| {
            let (user, _, _, groups) = paid.iter().find(|(user, ..)| Some(user) == user_id.as_ref())?;
            groups.iter().find(|group| group.id == id).map(|group| (user.clone(), group.clone()))
        });
        if id.is_some() && renaming.is_none() {
            return;
        }
        let first = user_id.as_ref().and_then(|user| paid.iter().position(|(own, ..)| own == user)).unwrap_or(0);
        let (heading, confirm) = if renaming.is_some() { ("Rename Group", "_Save") } else { ("New Group", "_Create") };
        let dialog = adw::AlertDialog::new(Some(heading), None);
        let fields = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        let name = adw::EntryRow::builder().title("Group Name").text(renaming.as_ref().map(|(_, group)| group.name.as_str()).unwrap_or_default()).build();
        fields.append(&name);
        let account = adw::ComboRow::builder()
            .title("Account")
            .model(&gtk::StringList::new(&paid.iter().map(|(_, words, ..)| words.as_str()).collect::<Vec<_>>()))
            .selected(u32::try_from(first).unwrap_or(0))
            .visible(paid.len() > 1 && renaming.is_none())
            .build();
        fields.append(&account);
        let first_colour = renaming.as_ref().map(|(_, group)| cera_core::places::nearest_colour(&group.color)).unwrap_or_else(|| palette()[0].1.to_owned());
        let chosen = Rc::new(RefCell::new(first_colour.clone()));
        let colour = adw::ActionRow::builder().title("Colour").build();
        let grid = gtk::FlowBox::builder().max_children_per_line(10).min_children_per_line(5).selection_mode(gtk::SelectionMode::None).valign(gtk::Align::Center).build();
        let mut first_button: Option<gtk::ToggleButton> = None;
        for (words, hex) in palette() {
            let dot = gtk::Label::new(None);
            dot.set_markup(&format!("<span foreground=\"{hex}\" size=\"large\">●</span>"));
            let button = gtk::ToggleButton::builder().child(&dot).tooltip_text(words).active(first_colour.eq_ignore_ascii_case(hex)).css_classes(["flat", "circular"]).build();
            button.update_property(&[gtk::accessible::Property::Label(words)]);
            match &first_button {
                Some(first) => button.set_group(Some(first)),
                None => first_button = Some(button.clone()),
            }
            let (chosen, hex) = (Rc::clone(&chosen), hex.to_owned());
            button.connect_toggled(move |button| {
                if button.is_active() {
                    *chosen.borrow_mut() = hex.clone();
                }
            });
            grid.insert(&button, -1);
        }
        colour.add_suffix(&grid);
        fields.append(&colour);
        let problem = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["caption", "error"]).visible(false).build();
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
        body.append(&fields);
        body.append(&problem);
        dialog.set_extra_child(Some(&body));
        dialog.add_responses(&[("cancel", "_Cancel"), ("save", confirm)]);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        let paid = Rc::new(paid);
        let except = renaming.as_ref().map(|(_, group)| group.id.clone());
        let check = {
            let (dialog, name, account, problem, paid, except) = (dialog.clone(), name.clone(), account.clone(), problem.clone(), Rc::clone(&paid), except.clone());
            move || {
                let at = account.selected() as usize;
                let groups = paid.get(at.min(paid.len().saturating_sub(1))).map(|(.., groups)| groups.as_slice()).unwrap_or_default();
                let wrong = name_problem(groups, &name.text(), except.as_deref());
                problem.set_label(wrong.unwrap_or_default());
                problem.set_visible(wrong.is_some() && !name.text().trim().is_empty());
                dialog.set_response_enabled("save", wrong.is_none());
            }
        };
        check();
        {
            let check = check.clone();
            name.connect_changed(move |_| check());
        }
        account.connect_selected_notify(move |_| check());
        // Enter in the name saves, as the dialog's default response.
        name.set_activates_default(true);
        let (this, focus) = (self.clone(), name.clone());
        dialog.connect_response(Some("save"), move |_, _| {
            let at = (account.selected() as usize).min(paid.len().saturating_sub(1));
            let Some((user, _, open, _)) = paid.get(at).cloned() else { return };
            let (open, user) = match &renaming {
                Some((owner, _)) => match paid.iter().find(|(own, ..)| own == owner) {
                    Some((owner, _, open, _)) => (Arc::clone(open), owner.clone()),
                    None => return,
                },
                None => (open, user),
            };
            this.save_group(open, user, renaming.as_ref().map(|(_, group)| group.id.clone()), name.text().trim().to_owned(), chosen.borrow().clone());
        });
        dialog.present(Some(&inner.window));
        focus.grab_focus();
    }

    /// Makes the group, or renames and recolours it, and shows it.
    fn save_group(&self, open: Arc<OpenAccount>, user_id: String, id: Option<String>, name: String, color: String) {
        let this = self.clone();
        let work = (id.clone(), name.clone(), color.clone());
        tasks::run(
            async move {
                match &work.0 {
                    Some(id) => open.edit_contact_group(id, &work.1, &work.2).await.map(|()| id.clone()),
                    None => open.create_contact_group(&work.1, &work.2).await,
                }
            },
            move |done| match done {
                Ok(made) => {
                    this.toast(&if id.is_some() { format!("Group renamed “{name}”") } else { format!("Group “{name}” made") });
                    // The new group is shown once the sidebar has it.
                    this.inner().filter.replace(Filter::Group { user_id, id: made, members: Default::default() });
                    this.read();
                }
                Err(error) => {
                    let said = format!("The group could not be saved: {}", why(&error));
                    if retry_helps(&error) {
                        let (again, open) = (this.clone(), this.open_of(&user_id));
                        if let Some(open) = open {
                            this.toast_retry(&said, move || again.save_group(Arc::clone(&open), user_id.clone(), id.clone(), name.clone(), color.clone()));
                        }
                    } else {
                        this.toast(&said);
                    }
                }
            },
        );
    }

    /// Delete Group…: asks, then deletes the group shown; its contacts stay.
    fn ask_to_delete_group(&self) {
        let Some((user_id, id, name)) = self.grouping().group else { return };
        let dialog = adw::AlertDialog::new(
            Some(&format!("Delete Group “{name}”?")),
            Some("The group is removed from your Proton account. Its contacts stay, in no group. This cannot be undone."),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let this = self.clone();
        dialog.connect_response(Some("delete"), move |_, _| this.delete_group(user_id.clone(), id.clone(), name.clone()));
        dialog.present(Some(&self.inner().window));
    }

    fn delete_group(&self, user_id: String, id: String, name: String) {
        let Some(open) = self.open_of(&user_id) else { return };
        let (this, asked) = (self.clone(), id.clone());
        tasks::run(async move { open.delete_contact_group(&asked).await }, move |done| match done {
            Ok(()) => {
                this.inner().filter.replace(Filter::All);
                this.toast(&format!("Group “{name}” deleted"));
                this.read();
            }
            Err(error) => {
                let said = format!("The group could not be deleted: {}", why(&error));
                if retry_helps(&error) {
                    let again = this.clone();
                    this.toast_retry(&said, move || again.delete_group(user_id.clone(), id.clone(), name.clone()));
                } else {
                    this.toast(&said);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, name: &str) -> ContactGroupRow {
        ContactGroupRow { id: id.to_owned(), name: name.to_owned(), color: "#8080FF".to_owned(), members: 0 }
    }

    #[test]
    fn a_group_needs_a_name_of_its_own_in_its_account() {
        let groups = [group("g1", "Friends"), group("g2", "Work")];
        assert_eq!(name_problem(&groups, "  ", None), Some("A name is needed"));
        assert_eq!(name_problem(&groups, " friends ", None), Some("A group of this name exists"));
        assert_eq!(name_problem(&groups, "Friends", Some("g1")), None, "a group keeps its own name when renamed");
        assert_eq!(name_problem(&groups, "Family", None), None);
    }
}
