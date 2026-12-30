//! The Contacts window's sidebar (DESIGN.md, "The Contacts window"): All Contacts, then each account's groups, the
//! line for a free plan, and the row to make a group on a paid one. Made from the accounts' groups as the store has
//! them; a window draws the lines and decides none of them (ROADMAP.md, "What GNOME's windows still decide": grouping).

use super::ContactGroupRow;

/// What the sidebar is made from, for one open account.
#[derive(Clone, Debug)]
pub struct Account<'a> {
    pub user_id: &'a str,
    /// The account's label, said in its heading when there are two accounts or more.
    pub label: &'a str,
    /// The plan allows contact groups (Proton's web app: a paid Mail plan).
    pub paid: bool,
    pub groups: &'a [ContactGroupRow],
}

/// One line of the sidebar, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// All Contacts: every contact of every account, the key `all`.
    All,
    /// A heading ("Groups").
    Heading(String),
    /// An account's heading when there are several: contacts of another account dropped on it are copied there.
    AccountHeading { text: String, user_id: String },
    /// Words in place of groups.
    Note(&'static str),
    /// A group of an account, by its key ([`group_key`]), with how many addresses are in it.
    Group { key: String, name: String, color: String, members: usize },
    /// "New Group…" under a paid account's groups, by the account.
    NewGroup(String),
}

/// A group's key in the sidebar: `group:<account>/<id>`; All Contacts' is `all`.
pub fn group_key(user_id: &str, id: &str) -> String {
    format!("group:{user_id}/{id}")
}

/// The sidebar's lines for `accounts`: All Contacts, then each account's heading (the account's label with two or
/// more, else "Groups"), its groups or the note for their absence, and New Group… on a paid plan.
pub fn lines(accounts: &[Account<'_>]) -> Vec<Line> {
    let several = accounts.len() > 1;
    let mut lines = vec![Line::All];
    for account in accounts {
        lines.push(if several {
            Line::AccountHeading { text: format!("{}: Groups", account.label), user_id: account.user_id.to_owned() }
        } else {
            Line::Heading("Groups".to_owned())
        });
        if !account.paid && account.groups.is_empty() {
            lines.push(Line::Note("Contact groups need a paid Proton plan"));
            continue;
        }
        if account.groups.is_empty() {
            lines.push(Line::Note("No groups"));
        }
        for group in account.groups {
            lines.push(Line::Group {
                key: group_key(account.user_id, &group.id),
                name: group.name.clone(),
                color: group.color.clone(),
                members: group.members,
            });
        }
        if account.paid {
            lines.push(Line::NewGroup(account.user_id.to_owned()));
        }
    }
    lines
}

/// What an empty list says: its title and the line under it (DESIGN.md, "States"), by whether something was typed to find
/// and whether the list is a group's.
pub fn empty_words(found_by_typing: bool, in_group: bool) -> (&'static str, &'static str) {
    match (found_by_typing, in_group) {
        (true, _) => ("No Results", "Try another name or address."),
        (false, true) => ("No Contacts in This Group", "Add a contact to it from the contact's card."),
        (false, false) => ("No Contacts", "Contacts made in Proton appear here."),
    }
}

/// Whether the window has a sidebar at all: two accounts or more, or a group (GNOME Contacts' two panes; the Mac always
/// has one).
pub fn has_sidebar(accounts: &[Account<'_>]) -> bool {
    accounts.len() > 1 || accounts.iter().any(|account| !account.groups.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, name: &str, members: usize) -> ContactGroupRow {
        ContactGroupRow { id: id.into(), name: name.into(), color: "#112233".into(), members }
    }

    #[test]
    fn one_free_account_says_why_there_are_no_groups() {
        let accounts = [Account { user_id: "u1", label: "Work", paid: false, groups: &[] }];
        assert_eq!(
            lines(&accounts),
            [Line::All, Line::Heading("Groups".into()), Line::Note("Contact groups need a paid Proton plan")]
        );
        assert!(!has_sidebar(&accounts));
    }

    #[test]
    fn a_paid_account_lists_its_groups_and_offers_a_new_one() {
        let family = [group("g1", "Family", 3)];
        let accounts = [Account { user_id: "u1", label: "Work", paid: true, groups: &family }];
        assert_eq!(
            lines(&accounts),
            [
                Line::All,
                Line::Heading("Groups".into()),
                Line::Group { key: "group:u1/g1".into(), name: "Family".into(), color: "#112233".into(), members: 3 },
                Line::NewGroup("u1".into()),
            ]
        );
        assert!(has_sidebar(&accounts));
        let none = [Account { user_id: "u1", label: "Work", paid: true, groups: &[] }];
        assert_eq!(lines(&none)[2], Line::Note("No groups"));
    }

    #[test]
    fn an_empty_list_says_why() {
        assert_eq!(empty_words(true, true).0, "No Results");
        assert_eq!(empty_words(false, true).0, "No Contacts in This Group");
        assert_eq!(empty_words(false, false), ("No Contacts", "Contacts made in Proton appear here."));
    }

    #[test]
    fn two_accounts_have_each_its_heading_by_its_label() {
        let accounts = [
            Account { user_id: "u1", label: "Work", paid: true, groups: &[] },
            Account { user_id: "u2", label: "Home", paid: false, groups: &[] },
        ];
        let found = lines(&accounts);
        assert_eq!(found[1], Line::AccountHeading { text: "Work: Groups".into(), user_id: "u1".into() });
        assert!(found.contains(&Line::AccountHeading { text: "Home: Groups".into(), user_id: "u2".into() }));
        assert!(has_sidebar(&accounts));
    }
}
