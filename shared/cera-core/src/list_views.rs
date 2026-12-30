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
}
