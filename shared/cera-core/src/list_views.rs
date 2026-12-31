//! What each mailbox's list is filtered and sorted by (DESIGN.md, "The list": Filter and Sort By), remembered per
//! mailbox across runs, as Apple Mail does: a view, Cera's to keep ("What Cera may keep itself"), in
//! [`FILE`] in the platform's data folder, and what the list's subtitle says of it. Kept here so GNOME's Mail window and
//! the Mac's read and write the same file the same way.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::views::shape::{Shape, Sort};
use serde::{Deserialize, Serialize};

/// One mailbox's filter and order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub shape: Shape,
    /// One account's mail alone, in a merged mailbox: the account's Proton user ID.
    pub account: Option<String>,
}

impl Saved {
    /// Nothing hidden, newest first.
    pub fn is_default(&self) -> bool {
        self.shape.is_default() && self.account.is_none()
    }
}

/// The file's name in the data folder.
pub const FILE: &str = "list-views.json";

/// Every mailbox's, by its sidebar key, in the data folder.
pub struct Shapes {
    path: Option<PathBuf>,
    saved: HashMap<String, Saved>,
}

impl Shapes {
    /// What `data` (the data folder; none keeps nothing) holds, or nothing yet.
    pub fn load(data: Option<&Path>) -> Self {
        let path = data.map(|data| data.join(FILE));
        let saved = path
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, saved }
    }

    pub fn get(&self, key: &str) -> Saved {
        self.saved.get(key).cloned().unwrap_or_default()
    }

    /// Keeps `saved` for `key`, leaving out what is the default.
    pub fn set(&mut self, key: &str, saved: Saved) {
        if saved.is_default() {
            self.saved.remove(key);
        } else {
            self.saved.insert(key.to_owned(), saved);
        }
        if let Some(path) = &self.path
            && let Ok(bytes) = serde_json::to_vec_pretty(&self.saved)
        {
            if let Some(folder) = path.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(path, bytes);
        }
    }
}

/// What the subtitle says of a list's filter and order, "Unread · Sorted by Sender"; none for the default.
pub fn words(saved: &Saved, account: Option<&str>) -> Option<String> {
    let shape = &saved.shape;
    let mut parts: Vec<String> = Vec::new();
    if let Some(account) = account {
        parts.push(account.to_owned());
    }
    for (on, word) in
        [(shape.unread, "Unread"), (shape.starred, "Starred"), (shape.attachments, "With Attachments"), (shape.to_me, "To Me")]
    {
        if on {
            parts.push(word.to_owned());
        }
    }
    let order = match (shape.sort, shape.reversed) {
        (Sort::Date, false) => None,
        (Sort::Date, true) => Some("Oldest First"),
        (Sort::Sender, false) => Some("Sorted by Sender"),
        (Sort::Sender, true) => Some("Sorted by Sender, Z to A"),
        (Sort::Subject, false) => Some("Sorted by Subject"),
        (Sort::Subject, true) => Some("Sorted by Subject, Z to A"),
        (Sort::Size, false) => Some("Largest First"),
        (Sort::Size, true) => Some("Smallest First"),
        (Sort::UnreadFirst, _) => Some("Unread First"),
    };
    parts.extend(order.map(str::to_owned));
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// A sort's name in the menu's actions, and back.
pub fn sort_name(sort: Sort) -> &'static str {
    match sort {
        Sort::Date => "date",
        Sort::Sender => "sender",
        Sort::Subject => "subject",
        Sort::Size => "size",
        Sort::UnreadFirst => "unread",
    }
}

pub fn sort_named(name: &str) -> Option<Sort> {
    [Sort::Date, Sort::Sender, Sort::Subject, Sort::Size, Sort::UnreadFirst].into_iter().find(|sort| sort_name(*sort) == name)
}

/// One choice of the list's filter and sort menu: its title, the command it sends (with `to`, the account's user ID
/// for the account choices, empty for all of them) and whether it is on now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub title: &'static str,
    /// The account's label for an account choice; else the title.
    pub label: Option<String>,
    pub command: &'static str,
    pub to: Option<String>,
    pub checked: bool,
}

impl Choice {
    /// The words drawn.
    pub fn words(&self) -> &str {
        self.label.as_deref().unwrap_or(self.title)
    }
}

/// A group of choices, under a heading where it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: Option<&'static str>,
    pub items: Vec<Choice>,
}

/// The commands that change a list's filter or order, by name: what GNOME's filter menu and the Mac's View menu and
/// list header send. The `show-` and `sort-` commands set; the `filter-` ones and `sort-reversed` turn; `clear-filter`
/// puts the list back to the default.
pub const SHAPE_COMMANDS: [&str; 16] = [
    "show-unread",
    "show-starred",
    "show-attachments",
    "show-to-me",
    "filter-unread",
    "filter-starred",
    "filter-attachments",
    "filter-to-me",
    "filter-account",
    "clear-filter",
    "sort-date",
    "sort-sender",
    "sort-subject",
    "sort-size",
    "sort-unread",
    "sort-reversed",
];

/// The filter and sort menu of a list (DESIGN.md, "The list"), the same on GNOME and the Mac: what to show, one account's
/// mail where the list may be merged over several (`accounts`: user ID and label, in the sidebar's order), the order,
/// and Show All Messages. Each choice says whether it is on for `saved`.
pub fn menu(saved: &Saved, accounts: &[(String, String)]) -> Vec<Section> {
    let shape = &saved.shape;
    let choice = |title: &'static str, command: &'static str, checked: bool| Choice { title, label: None, command, to: None, checked };
    let mut sections = vec![Section {
        heading: Some("Show"),
        items: vec![
            choice("Unread Only", "filter-unread", shape.unread),
            choice("Starred Only", "filter-starred", shape.starred),
            choice("With Attachments", "filter-attachments", shape.attachments),
            choice("To Me", "filter-to-me", shape.to_me),
        ],
    }];
    if accounts.len() > 1 {
        let mut items = vec![Choice { to: Some(String::new()), checked: saved.account.is_none(), ..choice("All Accounts", "filter-account", false) }];
        for (user, label) in accounts {
            items.push(Choice {
                label: Some(label.clone()),
                to: Some(user.clone()),
                checked: saved.account.as_deref() == Some(user),
                ..choice("", "filter-account", false)
            });
        }
        sections.push(Section { heading: Some("Account"), items });
    }
    let mut order: Vec<Choice> = [
        ("Date", "sort-date", Sort::Date),
        ("Sender", "sort-sender", Sort::Sender),
        ("Subject", "sort-subject", Sort::Subject),
        ("Size", "sort-size", Sort::Size),
        ("Unread First", "sort-unread", Sort::UnreadFirst),
    ]
    .into_iter()
    .map(|(title, command, sort)| choice(title, command, shape.sort == sort))
    .collect();
    order.push(choice("Reverse Order", "sort-reversed", shape.reversed));
    sections.push(Section { heading: Some("Sort By"), items: order });
    sections.push(Section { heading: None, items: vec![choice("Show All Messages", "clear-filter", false)] });
    sections
}

/// `saved` after the command `name` (one of [`SHAPE_COMMANDS`]) with the account `to` for `filter-account`; none for
/// a name that is no change of a list's shape.
pub fn apply(saved: &Saved, name: &str, to: Option<&str>) -> Option<Saved> {
    let mut now = saved.clone();
    let shape = &mut now.shape;
    match name {
        "show-unread" => shape.unread = true,
        "show-starred" => shape.starred = true,
        "show-attachments" => shape.attachments = true,
        "show-to-me" => shape.to_me = true,
        "filter-unread" => shape.unread = !shape.unread,
        "filter-starred" => shape.starred = !shape.starred,
        "filter-attachments" => shape.attachments = !shape.attachments,
        "filter-to-me" => shape.to_me = !shape.to_me,
        "sort-reversed" => shape.reversed = !shape.reversed,
        "filter-account" => now.account = to.filter(|user| !user.is_empty()).map(str::to_owned),
        "clear-filter" => now = Saved::default(),
        _ => {
            let sort = name.strip_prefix("sort-").and_then(sort_named_command)?;
            shape.sort = sort;
        }
    }
    Some(now)
}

/// The order a `sort-…` command names.
fn sort_named_command(rest: &str) -> Option<Sort> {
    match rest {
        "date" => Some(Sort::Date),
        "sender" => Some(Sort::Sender),
        "subject" => Some(Sort::Subject),
        "size" => Some(Sort::Size),
        "unread" => Some(Sort::UnreadFirst),
        _ => None,
    }
}

/// The row to select when the person steps through a list of `rows` (each whether it is unread): from the last row
/// selected going down, from the first going up (from the top, or the bottom going up, with none selected), to the
/// next row, or the next unread one. None when there is none that way.
pub fn step(rows: &[bool], selected: &[usize], forward: bool, unread: bool) -> Option<usize> {
    let count = rows.len();
    let wanted = |at: usize| !unread || rows[at];
    if forward {
        let start = selected.iter().max().map_or(0, |at| at + 1);
        (start..count).find(|&at| wanted(at))
    } else {
        let end = selected.iter().min().copied().unwrap_or(count).min(count);
        (0..end).rev().find(|&at| wanted(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subtitle_says_what_is_hidden_and_the_order() {
        assert_eq!(words(&Saved::default(), None), None);
        let saved = Saved { shape: Shape { unread: true, sort: Sort::Sender, ..Shape::default() }, account: None };
        assert_eq!(words(&saved, None).as_deref(), Some("Unread · Sorted by Sender"));
        let mine = Saved { shape: Shape { to_me: true, ..Shape::default() }, account: None };
        assert_eq!(words(&mine, None).as_deref(), Some("To Me"));
        let oldest = Saved { shape: Shape { reversed: true, ..Shape::default() }, account: Some("u1".into()) };
        assert_eq!(words(&oldest, Some("jane@proton.me")).as_deref(), Some("jane@proton.me · Oldest First"));
        assert!(!oldest.is_default());
        for sort in [Sort::Date, Sort::Sender, Sort::Subject, Sort::Size, Sort::UnreadFirst] {
            assert_eq!(sort_named(sort_name(sort)), Some(sort));
        }
    }

    /// A mailbox's view is kept across runs, and a view back at the default leaves the file.
    #[test]
    fn a_mailbox_view_is_kept_until_it_is_the_default_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let unread = Saved { shape: Shape { unread: true, ..Shape::default() }, account: Some("u1".into()) };
        Shapes::load(Some(folder.path())).set("all/Inbox", unread.clone());
        let kept = Shapes::load(Some(folder.path()));
        assert_eq!(kept.get("all/Inbox"), unread);
        assert_eq!(kept.get("all/Archive"), Saved::default());
        let mut kept = kept;
        kept.set("all/Inbox", Saved::default());
        let text = std::fs::read_to_string(folder.path().join(FILE)).expect("the file");
        assert_eq!(text.trim(), "{}");
        let mut none = Shapes::load(None);
        none.set("all/Inbox", unread.clone());
        assert_eq!(none.get("all/Inbox"), unread, "held for the run with no folder");
    }

    #[test]
    fn the_filter_menu_says_what_is_on_and_each_choice_changes_the_shape_it_names() {
        let accounts = [("u1".to_owned(), "Work".to_owned()), ("u2".to_owned(), "Home".to_owned())];
        let mut saved = Saved::default();
        let words = |sections: &[Section]| -> Vec<String> { sections.iter().flat_map(|section| section.items.iter().map(|item| item.words().to_owned())).collect() };
        let menu_now = menu(&saved, &accounts);
        assert_eq!(
            words(&menu_now),
            ["Unread Only", "Starred Only", "With Attachments", "To Me", "All Accounts", "Work", "Home", "Date", "Sender", "Subject", "Size", "Unread First", "Reverse Order", "Show All Messages"]
        );
        assert_eq!(menu_now.iter().map(|section| section.heading).collect::<Vec<_>>(), [Some("Show"), Some("Account"), Some("Sort By"), None]);
        let on = |sections: &[Section]| -> Vec<String> { sections.iter().flat_map(|s| s.items.iter().filter(|item| item.checked).map(|item| item.words().to_owned())).collect() };
        assert_eq!(on(&menu_now), ["All Accounts", "Date"]);
        for (command, to) in [("filter-unread", None), ("sort-sender", None), ("sort-reversed", None), ("filter-account", Some("u2"))] {
            saved = apply(&saved, command, to).expect("a change of shape");
        }
        assert_eq!(on(&menu(&saved, &accounts)), ["Unread Only", "Home", "Sender", "Reverse Order"]);
        assert_eq!(apply(&saved, "filter-unread", None).map(|saved| saved.shape.unread), Some(false), "a switch turns");
        assert_eq!(apply(&saved, "show-unread", None).map(|saved| saved.shape.unread), Some(true), "a Show sets");
        assert_eq!(apply(&saved, "filter-account", Some("")).and_then(|saved| saved.account), None, "All Accounts");
        assert!(apply(&saved, "clear-filter", None).expect("cleared").is_default());
        assert_eq!(apply(&saved, "archive", None), None);
        assert_eq!(apply(&saved, "sort-nonsense", None), None);
        assert!(menu(&saved, &accounts[..1]).iter().all(|section| section.heading != Some("Account")), "one account: no choice of account");
        for name in SHAPE_COMMANDS {
            assert!(apply(&Saved::default(), name, Some("u1")).is_some(), "{name}");
        }
    }

    #[test]
    fn stepping_goes_from_the_last_row_selected_down_and_the_first_up() {
        let unread = [false, true, false, false, true, false];
        assert_eq!(step(&unread, &[], true, false), Some(0), "nothing selected: the top");
        assert_eq!(step(&unread, &[], false, false), Some(5), "nothing selected, going up: the bottom");
        assert_eq!(step(&unread, &[2], true, false), Some(3));
        assert_eq!(step(&unread, &[1, 2], true, false), Some(3), "from the last of several");
        assert_eq!(step(&unread, &[1, 2], false, false), Some(0), "from the first of several");
        assert_eq!(step(&unread, &[0], false, false), None, "none above the first");
        assert_eq!(step(&unread, &[5], true, false), None, "none below the last");
        assert_eq!(step(&unread, &[0], true, true), Some(1));
        assert_eq!(step(&unread, &[1], true, true), Some(4));
        assert_eq!(step(&unread, &[4], false, true), Some(1));
        assert_eq!(step(&unread, &[5], true, true), None);
        assert_eq!(step(&[], &[], true, false), None);
    }
}
