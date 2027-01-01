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
    /// The main account this one holds copies of while copies are on (`OpenAccount::in_area_of`): its groups and its
    /// plan are not the window's, its own contacts are `own` many and listed apart.
    pub follows: Option<&'a str>,
    /// How many contacts of its own a follower has (the copies left out).
    pub own: usize,
    /// Whether the follower's first copy is under way (`bond::Phase` is not Following).
    pub copying: bool,
}

/// Whether the groups' sidebar shows at first, until the person shows or hides it (DESIGN.md, "The Contacts window",
/// D-0076): with one account, or with accounts bound (one main, the others holding copies of it), the sidebar starts
/// collapsed; with several unbound accounts it starts open. `follows` says, for each open account, whether it follows
/// another.
pub fn starts_open(follows: impl IntoIterator<Item = bool>) -> bool {
    follows.into_iter().filter(|follows| !follows).count() > 1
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
    /// "Only in Work (3)": a follower's own contacts while copies are on, by its key ([`only_key`]); gone at none.
    OnlyIn { key: String, text: String, user_id: String, count: usize },
    /// The dim line at the foot, while copies are on: "Copied to Work"; it opens Preferences, Sync.
    Copies(String),
}

/// A follower's own contacts' key in the sidebar: `only:<account>`.
pub fn only_key(user_id: &str) -> String {
    format!("only:{user_id}")
}

/// "Only in Work (3)".
pub fn only_in_text(label: &str, count: usize) -> String {
    format!("Only in {label} ({count})")
}

/// The names of `labels`, as the sidebar's foot says them: "Work", "Work and Family", "Work, Family and Home", and with
/// more than three "Work, Family and 2 more".
fn names_of(labels: &[&str]) -> String {
    match labels {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [first, second] if labels.len() == 2 => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, ..] => format!("{first}, {second} and {} more", labels.len() - 2),
    }
}

/// The sidebar's foot while copies are on: "Copied to Work", "Copied to Work, Family and 2 more"; while a first copy is
/// under way, "Copying to Work…" (the accounts it is copying to, by label).
pub fn copies_line(followers: &[(&str, bool)]) -> String {
    let copying: Vec<&str> = followers.iter().filter(|(_, copying)| *copying).map(|(label, _)| *label).collect();
    if copying.is_empty() {
        let all: Vec<&str> = followers.iter().map(|(label, _)| *label).collect();
        format!("Copied to {}", names_of(&all))
    } else {
        format!("Copying to {}…", names_of(&copying))
    }
}

/// A group's key in the sidebar: `group:<account>/<id>`; All Contacts' is `all`.
pub fn group_key(user_id: &str, id: &str) -> String {
    format!("group:{user_id}/{id}")
}

/// The sidebar's lines for `accounts`: All Contacts, then each account's heading (the account's label with two or
/// more, else "Groups"), its groups or the note for their absence, and New Group… on a paid plan. While an account
/// follows another (copies are on) the window looks like one account: the accounts that follow none are the address
/// books (a heading each only if there are several), a follower's own contacts are a row "Only in Work (3)" under All
/// Contacts (none once it has none), its groups of its own follow the books' under the same heading, and the foot says
/// "Copied to Work" (DESIGN.md, "Accounts").
pub fn lines(accounts: &[Account<'_>]) -> Vec<Line> {
    let followers: Vec<&Account<'_>> = accounts.iter().filter(|account| account.follows.is_some()).collect();
    let books: Vec<&Account<'_>> = accounts.iter().filter(|account| account.follows.is_none()).collect();
    let several = books.len() > 1;
    let mut lines = vec![Line::All];
    for follower in &followers {
        if follower.own > 0 {
            lines.push(Line::OnlyIn {
                key: only_key(follower.user_id),
                text: only_in_text(follower.label, follower.own),
                user_id: follower.user_id.to_owned(),
                count: follower.own,
            });
        }
    }
    let own_groups: Vec<(&Account<'_>, &ContactGroupRow)> = followers.iter().flat_map(|follower| follower.groups.iter().map(move |group| (*follower, group))).collect();
    let last = books.len().saturating_sub(1);
    for (at, account) in books.iter().enumerate() {
        lines.push(if several {
            Line::AccountHeading { text: format!("{}: Groups", account.label), user_id: account.user_id.to_owned() }
        } else {
            Line::Heading("Groups".to_owned())
        });
        // The followers' groups of their own close the last book's section.
        let more = if at == last { own_groups.as_slice() } else { &[] };
        if !account.paid && account.groups.is_empty() && more.is_empty() {
            lines.push(Line::Note("Contact groups need a paid Proton plan"));
            continue;
        }
        if account.groups.is_empty() && more.is_empty() {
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
        for (follower, group) in more {
            lines.push(Line::Group {
                key: group_key(follower.user_id, &group.id),
                name: group.name.clone(),
                color: group.color.clone(),
                members: group.members,
            });
        }
        if account.paid {
            lines.push(Line::NewGroup(account.user_id.to_owned()));
        }
    }
    if !followers.is_empty() {
        let shown: Vec<(&str, bool)> = followers.iter().map(|follower| (follower.label, follower.copying)).collect();
        lines.push(Line::Copies(copies_line(&shown)));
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
    fn the_sidebar_starts_collapsed_with_one_account_or_bound_ones_and_open_with_several_unbound() {
        assert!(!starts_open([]), "no account yet");
        assert!(!starts_open([false]), "one account");
        assert!(!starts_open([false, true]), "one main and a copy of it");
        assert!(!starts_open([false, true, true]), "one main, two copies");
        assert!(starts_open([false, false]), "two accounts of their own");
        assert!(starts_open([false, false, true]), "two mains, a copy");
    }

    #[test]
    fn one_free_account_says_why_there_are_no_groups() {
        let accounts = [Account { user_id: "u1", label: "Work", paid: false, groups: &[], follows: None, own: 0, copying: false }];
        assert_eq!(
            lines(&accounts),
            [Line::All, Line::Heading("Groups".into()), Line::Note("Contact groups need a paid Proton plan")]
        );
        assert!(!has_sidebar(&accounts));
    }

    #[test]
    fn a_paid_account_lists_its_groups_and_offers_a_new_one() {
        let family = [group("g1", "Family", 3)];
        let accounts = [Account { user_id: "u1", label: "Work", paid: true, groups: &family, follows: None, own: 0, copying: false }];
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
        let none = [Account { user_id: "u1", label: "Work", paid: true, groups: &[], follows: None, own: 0, copying: false }];
        assert_eq!(lines(&none)[2], Line::Note("No groups"));
    }

    #[test]
    fn an_empty_list_says_why() {
        assert_eq!(empty_words(true, true).0, "No Results");
        assert_eq!(empty_words(false, true).0, "No Contacts in This Group");
        assert_eq!(empty_words(false, false), ("No Contacts", "Contacts made in Proton appear here."));
    }

    fn follower<'a>(label: &'a str, id: &'a str, own: usize, copying: bool, groups: &'a [ContactGroupRow]) -> Account<'a> {
        Account { user_id: id, label, paid: true, groups, follows: Some("u1"), own, copying }
    }

    /// While Work holds copies of Private's contacts the sidebar is one account's: one Groups heading, a row for Work's
    /// own contacts (gone at none) and the foot that opens Sync.
    #[test]
    fn with_copies_on_the_sidebar_is_one_accounts() {
        let family = [group("g1", "Family", 3)];
        let main = Account { user_id: "u1", label: "Private", paid: true, groups: &family, follows: None, own: 0, copying: false };
        let found = lines(&[main.clone(), follower("Work", "u2", 3, false, &[])]);
        assert_eq!(
            found,
            [
                Line::All,
                Line::OnlyIn { key: "only:u2".into(), text: "Only in Work (3)".into(), user_id: "u2".into(), count: 3 },
                Line::Heading("Groups".into()),
                Line::Group { key: "group:u1/g1".into(), name: "Family".into(), color: "#112233".into(), members: 3 },
                Line::NewGroup("u1".into()),
                Line::Copies("Copied to Work".into()),
            ]
        );
        let none = lines(&[main.clone(), follower("Work", "u2", 0, true, &[])]);
        assert!(!none.iter().any(|line| matches!(line, Line::OnlyIn { .. })), "no row once it has none");
        assert_eq!(none.last(), Some(&Line::Copies("Copying to Work…".into())));
        // Its own groups close the books' section, and are never a section of their own.
        let theirs = [group("g9", "Clients", 1)];
        let with_groups = lines(&[main, follower("Work", "u2", 1, false, &theirs)]);
        assert_eq!(with_groups.iter().filter(|line| matches!(line, Line::Heading(_) | Line::AccountHeading { .. })).count(), 1);
        assert!(with_groups.contains(&Line::Group { key: "group:u2/g9".into(), name: "Clients".into(), color: "#112233".into(), members: 1 }));
    }

    #[test]
    fn the_foot_names_the_accounts_copied_to() {
        assert_eq!(copies_line(&[("Work", false)]), "Copied to Work");
        assert_eq!(copies_line(&[("Work", false), ("Family", false)]), "Copied to Work and Family");
        assert_eq!(copies_line(&[("Work", false), ("Family", false), ("Home", false)]), "Copied to Work, Family and Home");
        assert_eq!(copies_line(&[("Work", false), ("Family", false), ("Home", false), ("Bar", false)]), "Copied to Work, Family and 2 more");
        assert_eq!(copies_line(&[("Work", true), ("Family", false)]), "Copying to Work…");
        assert_eq!(only_in_text("Work", 3), "Only in Work (3)");
    }

    #[test]
    fn two_accounts_have_each_its_heading_by_its_label() {
        let accounts = [
            Account { user_id: "u1", label: "Work", paid: true, groups: &[], follows: None, own: 0, copying: false },
            Account { user_id: "u2", label: "Home", paid: false, groups: &[], follows: None, own: 0, copying: false },
        ];
        let found = lines(&accounts);
        assert_eq!(found[1], Line::AccountHeading { text: "Work: Groups".into(), user_id: "u1".into() });
        assert!(found.contains(&Line::AccountHeading { text: "Home: Groups".into(), user_id: "u2".into() }));
        assert!(has_sidebar(&accounts));
    }
}
