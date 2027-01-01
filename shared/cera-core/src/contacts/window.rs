//! The Contacts window's own words and its context menus (DESIGN.md, "The Contacts window"; docs/design/mac-revamp.md,
//! "Cera Contacts"): the controls' titles (the search field, New Contact, Edit, Done, the form's fields), what the pane
//! says with several selected, and which of the window's commands a list row's and a group row's menu hold, in which
//! order and groups. GNOME's window and the Mac's app both read them here; neither decides a menu or a word.

/// One entry of a context menu: the window's command by its name (GNOME's action `win.<command>`, the Mac's menu
/// command) and its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub command: &'static str,
    pub title: &'static str,
}

pub const SHOW_MAIL: Item = Item { command: "show-mail-with", title: "Show Mail" };
pub const NEW_MESSAGE: Item = Item { command: "new-message-to", title: "New Message" };
pub const EDIT_CONTACT: Item = Item { command: "edit-contact", title: "Edit Contact" };
pub const NEW_EVENT_WITH: Item = Item { command: "new-event-with", title: "New Event With…" };
pub const COPY_ADDRESS: Item = Item { command: "copy-address", title: "Copy Address" };
pub const ADD_TO_GROUP: Item = Item { command: "add-to-group", title: "Add to Group…" };
pub const MERGE: Item = Item { command: "merge-contacts", title: "Merge…" };
pub const SHARE: Item = Item { command: "share-contact", title: "Share as QR Code…" };
pub const EXPORT: Item = Item { command: "export-contacts", title: "Export…" };
pub const DELETE: Item = Item { command: "delete-contacts", title: "Delete…" };
pub const RENAME_GROUP: Item = Item { command: "rename-group", title: "Rename…" };
pub const DELETE_GROUP: Item = Item { command: "delete-group", title: "Delete Group…" };

/// Every entry a context menu of the window may hold, for a window that draws them by name.
pub const MENU_ITEMS: [Item; 12] = [SHOW_MAIL, NEW_MESSAGE, EDIT_CONTACT, NEW_EVENT_WITH, COPY_ADDRESS, ADD_TO_GROUP, MERGE, SHARE, EXPORT, DELETE, RENAME_GROUP, DELETE_GROUP];

/// What a list row's menu is made from: the contacts it acts on (the row right-clicked, or the selection it is in).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    /// How many contacts.
    pub count: usize,
    /// The one contact has an address (only then is it written to, shown mail with or met at an event).
    pub addressed: bool,
    /// They are of one account whose plan has groups, and it has one.
    pub can_group: bool,
    /// Two or more, of one account.
    pub mergeable: bool,
}

/// A list row's menu, its groups in order: the person's acts in the card's order and titles (one contact only, those
/// needing an address left out where it has none), then the groups' (Add to Group… where they can join one, Merge…
/// where several of one account can be one), sending the card on (Share as QR Code… for one, Export…), and Delete…
/// last in a group of its own (the menus' rule, maintainer, 2026-12-29). What does not apply is left out, never dimmed;
/// an empty group is dropped.
pub fn row_menu(chosen: &Chosen) -> Vec<Vec<Item>> {
    if chosen.count == 0 {
        return Vec::new();
    }
    let one = chosen.count == 1;
    let mut person = Vec::new();
    if one {
        if chosen.addressed {
            person.extend([SHOW_MAIL, NEW_MESSAGE]);
        }
        person.push(EDIT_CONTACT);
        if chosen.addressed {
            person.extend([NEW_EVENT_WITH, COPY_ADDRESS]);
        }
    }
    let mut grouping = Vec::new();
    if chosen.can_group {
        grouping.push(ADD_TO_GROUP);
    }
    if chosen.mergeable {
        grouping.push(MERGE);
    }
    let mut files = Vec::new();
    if one {
        files.push(SHARE);
    }
    files.push(EXPORT);
    [person, grouping, files, vec![DELETE]].into_iter().filter(|group| !group.is_empty()).collect()
}

/// A group row's menu: Rename…, then Delete Group… in a group of its own.
pub fn group_menu() -> Vec<Vec<Item>> {
    vec![vec![RENAME_GROUP], vec![DELETE_GROUP]]
}

/// A menu's commands in order, an empty name between two groups: as the Mac's rows carry them.
pub fn commands(menu: &[Vec<Item>]) -> Vec<String> {
    let mut out = Vec::new();
    for (at, group) in menu.iter().enumerate() {
        if at > 0 {
            out.push(String::new());
        }
        out.extend(group.iter().map(|item| item.command.to_owned()));
    }
    out
}

/// What the card's place says with several contacts selected: "3 Contacts Selected".
pub fn selected(count: usize) -> String {
    if count == 1 { "1 Contact Selected".to_owned() } else { format!("{count} Contacts Selected") }
}

// ---- the window's own controls ----

pub const WINDOW: &str = "Contacts";
pub const SEARCH: &str = "Search";
/// The list column's + button, as VoiceOver says it and its tooltip.
pub const ADD: &str = "Add";
pub const NEW_CONTACT: &str = "New Contact";
pub const NEW_GROUP: &str = "New Group…";
pub const EDIT: &str = "Edit";
pub const DONE: &str = "Done";
pub const CANCEL: &str = "Cancel";
pub const SAVE: &str = "Save";
pub const OK: &str = "OK";
pub const UNDO: &str = "Undo";
pub const TRY_AGAIN: &str = "Try Again";
pub const STOP: &str = "Stop";
pub const STOPPING: &str = "Stopping…";
pub const MERGE_ONE: &str = "Merge";
pub const MERGE_ALL: &str = "Merge All";
pub const NO_CONTACT_SELECTED: &str = "No Contact Selected";
/// "Only in Work"'s Delete…, over its list.
pub const DELETE_OWN: &str = "Delete…";
/// Delete…'s question's button.
pub const DELETE_CONFIRM: &str = "Delete";
/// Bring In or Delete… asked of contacts that are not only in a follower (copies turned off meanwhile).
pub const NONE_ONLY_IN: &str = "Those contacts are not only in an account that holds copies";
/// A drop before the contacts are read, or on a row that has gone meanwhile.
pub const NOT_READ: &str = "The contacts are not read yet";
pub const ROW_GONE: &str = "That place is no longer in the sidebar";
/// Show All Mail, while the Mac's Mail has no search to show it in.
pub const SHOW_ALL_WAITS: &str = "Show All Mail waits for Mail's search";

/// A card line's buttons, by the act they do: its tooltip and what VoiceOver says of it.
pub const COPY: &str = "Copy";
pub const COPY_THE_ADDRESS: &str = "Copy Address";
pub const WRITE: &str = "New Message";
pub const OPEN_WEBSITE: &str = "Open Website";
pub const LEAVE_GROUP: &str = "Remove from Group";

/// The form's fields, sections and buttons, in the form's order.
pub mod form {
    pub const ACCOUNT: &str = "Account";
    pub const NAME: &str = "Name";
    pub const NAME_PARTS: &str = "Name Parts";
    pub const PREFIX: &str = "Prefix";
    pub const FIRST: &str = "First";
    pub const MIDDLE: &str = "Middle";
    pub const LAST: &str = "Last";
    pub const SUFFIX: &str = "Suffix";
    pub const EMAIL: &str = "Email";
    pub const ADD_EMAIL: &str = "Add Email";
    pub const PHONE: &str = "Phone";
    pub const ADD_PHONE: &str = "Add Phone";
    pub const ADDRESS: &str = "Address";
    pub const STREET: &str = "Street";
    pub const POSTAL_CODE: &str = "Postal Code";
    pub const CITY: &str = "City";
    pub const REGION: &str = "Region";
    pub const COUNTRY: &str = "Country";
    pub const ADD_ADDRESS: &str = "Add Address";
    pub const REMOVE_ADDRESS: &str = "Remove Address";
    pub const WORK: &str = "Work";
    pub const JOB_TITLE: &str = "Title";
    pub const ROLE: &str = "Role";
    pub const COMPANY: &str = "Company";
    pub const DEPARTMENT: &str = "Department";
    pub const DATES: &str = "Dates";
    pub const BIRTHDAY: &str = "Birthday";
    /// What the birthday's field shows while empty: the forms a day is typed in.
    pub const BIRTHDAY_PROMPT: &str = "1815-12-10, or 12-10";
    pub const ANNIVERSARY: &str = "Anniversary";
    pub const WEBSITE: &str = "Website";
    pub const ADD_WEBSITE: &str = "Add Website";
    pub const OTHER: &str = "Other";
    pub const NICKNAME: &str = "Nickname";
    pub const ADD_NICKNAME: &str = "Add Nickname";
    pub const GENDER: &str = "Gender";
    pub const LANGUAGE: &str = "Language";
    pub const ADD_LANGUAGE: &str = "Add Language";
    pub const TIME_ZONE: &str = "Time Zone";
    pub const ADD_TIME_ZONE: &str = "Add Time Zone";
    pub const NOTES: &str = "Notes";
    /// A line's button that takes it out of the form.
    pub const REMOVE: &str = "Remove";
    pub const CHOOSE_PHOTO: &str = "Choose Photo…";
    pub const REMOVE_PHOTO: &str = "Remove Photo";
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: &[Vec<Item>]) -> Vec<Vec<&'static str>> {
        menu.iter().map(|group| group.iter().map(|item| item.title).collect()).collect()
    }

    #[test]
    fn one_contact_with_an_address_has_the_cards_acts_then_sending_then_delete() {
        let menu = row_menu(&Chosen { count: 1, addressed: true, can_group: true, mergeable: false });
        assert_eq!(
            titles(&menu),
            vec![
                vec!["Show Mail", "New Message", "Edit Contact", "New Event With…", "Copy Address"],
                vec!["Add to Group…"],
                vec!["Share as QR Code…", "Export…"],
                vec!["Delete…"],
            ]
        );
        assert_eq!(commands(&menu)[..3], ["show-mail-with", "new-message-to", "edit-contact"]);
        assert_eq!(commands(&menu).iter().filter(|name| name.is_empty()).count(), 3, "a separator between two groups");
    }

    #[test]
    fn what_does_not_apply_is_left_out_never_dimmed() {
        let bare = row_menu(&Chosen { count: 1, addressed: false, can_group: false, mergeable: false });
        assert_eq!(titles(&bare), vec![vec!["Edit Contact"], vec!["Share as QR Code…", "Export…"], vec!["Delete…"]], "no address, no plan with groups: no empty group");
        let several = row_menu(&Chosen { count: 3, addressed: true, can_group: true, mergeable: true });
        assert_eq!(titles(&several), vec![vec!["Add to Group…", "Merge…"], vec!["Export…"], vec!["Delete…"]], "the person's acts and the code are for one");
        let mixed = row_menu(&Chosen { count: 2, addressed: false, can_group: false, mergeable: false });
        assert_eq!(titles(&mixed), vec![vec!["Export…"], vec!["Delete…"]], "two accounts: neither grouped nor merged");
        assert!(row_menu(&Chosen::default()).is_empty());
    }

    #[test]
    fn a_group_row_has_rename_then_delete_apart() {
        assert_eq!(titles(&group_menu()), vec![vec!["Rename…"], vec!["Delete Group…"]]);
        assert_eq!(commands(&group_menu()), ["rename-group", "", "delete-group"]);
    }

    #[test]
    fn every_menu_entry_is_listed_by_name_once() {
        let mut names: Vec<&str> = MENU_ITEMS.iter().map(|item| item.command).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), MENU_ITEMS.len());
        let all = row_menu(&Chosen { count: 1, addressed: true, can_group: true, mergeable: true });
        for item in all.iter().flatten().chain(group_menu().iter().flatten()) {
            assert!(MENU_ITEMS.contains(item), "{item:?}");
        }
        assert_eq!(selected(3), "3 Contacts Selected");
    }
}
