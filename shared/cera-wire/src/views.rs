//! The views an app subscribes to and their rows (ARCHITECTURE.md, "How state reaches the windows"): a snapshot, then
//! changes by stable key, ready for a list that applies diffs. Every word a row carries is the core's: the app draws
//! a row, it never words one.
//!
//! The views so far: the accounts and their standing, the sidebar's places with their counts, the pages an app shows
//! in a window's place or its sign-in window, and the app's menus, read from the core's command tables.

use serde::{Deserialize, Serialize};

use crate::messages::Page;

/// What an app opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum View {
    /// Every account, in the person's order, with its label and its standing.
    Accounts,
    /// The sidebar's places: those merged across accounts first, then each account's folders and labels.
    Places,
    /// The window-level pages and notices an app shows ([`PageRow`]).
    Pages,
    /// The app's menu bar and its Dock menu, from the core's command tables, for the app that opens it.
    Menus,
}

/// A row with a stable key, by which its changes are said.
pub trait Keyed {
    fn key(&self) -> &str;
}

/// What changed in a view's rows since the rows last sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes<R> {
    /// The keys of rows that went.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Rows that came or changed, whole.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<R>,
    /// Every key in its order now, where a row came, went or moved; none where only rows' contents changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

/// The changes from `before` to `after`; none when nothing changed.
pub fn changes<R: Keyed + PartialEq + Clone>(before: &[R], after: &[R]) -> Option<Changes<R>> {
    use std::collections::HashMap;
    let was: HashMap<&str, &R> = before.iter().map(|row| (row.key(), row)).collect();
    let now: std::collections::HashSet<&str> = after.iter().map(Keyed::key).collect();
    let removed: Vec<String> = before.iter().map(Keyed::key).filter(|key| !now.contains(key)).map(str::to_owned).collect();
    let set: Vec<R> = after.iter().filter(|row| was.get(row.key()).is_none_or(|old| *old != *row)).cloned().collect();
    let same_order = before.len() == after.len() && before.iter().zip(after).all(|(old, new)| old.key() == new.key());
    let order = (!same_order).then(|| after.iter().map(|row| row.key().to_owned()).collect());
    (!removed.is_empty() || !set.is_empty() || order.is_some()).then_some(Changes { removed, set, order })
}

/// Applies `changes` to `rows`, as an app keeps a view: the rows afterwards are the core's.
pub fn apply<R: Keyed + Clone>(rows: &mut Vec<R>, changes: Changes<R>) {
    rows.retain(|row| !changes.removed.iter().any(|key| key == row.key()));
    let mut new = Vec::new();
    for row in changes.set {
        match rows.iter_mut().find(|old| old.key() == row.key()) {
            Some(old) => *old = row,
            None => new.push(row),
        }
    }
    rows.extend(new);
    if let Some(order) = changes.order {
        let at: std::collections::HashMap<&str, usize> = order.iter().enumerate().map(|(at, key)| (key.as_str(), at)).collect();
        rows.sort_by_key(|row| at.get(row.key()).copied().unwrap_or(usize::MAX));
    }
}

/// A view's rows, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "rows", rename_all = "kebab-case")]
pub enum Rows {
    Accounts(Vec<AccountRow>),
    Places(Vec<PlaceRow>),
    Pages(Vec<PageRow>),
    Menus(Vec<MenuRow>),
}

/// A view's changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "changes", rename_all = "kebab-case")]
pub enum ViewChanges {
    Accounts(Changes<AccountRow>),
    Places(Changes<PlaceRow>),
    Pages(Changes<PageRow>),
    Menus(Changes<MenuRow>),
}

impl Rows {
    pub fn view(&self) -> View {
        match self {
            Self::Accounts(_) => View::Accounts,
            Self::Places(_) => View::Places,
            Self::Pages(_) => View::Pages,
            Self::Menus(_) => View::Menus,
        }
    }

    /// The rows after `changes`; a change of another view's rows leaves them as they are.
    pub fn apply(&mut self, changes: ViewChanges) -> bool {
        match (self, changes) {
            (Self::Accounts(rows), ViewChanges::Accounts(changes)) => apply(rows, changes),
            (Self::Places(rows), ViewChanges::Places(changes)) => apply(rows, changes),
            (Self::Pages(rows), ViewChanges::Pages(changes)) => apply(rows, changes),
            (Self::Menus(rows), ViewChanges::Menus(changes)) => apply(rows, changes),
            _ => return false,
        }
        true
    }
}

/// An account, as every window that names accounts shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    /// Proton's user ID: the key every other row names its account by.
    pub key: String,
    /// What the person calls it ("Work"), else its primary address.
    pub label: String,
    pub address: Option<String>,
    /// The tint the person gave it, as `#rrggbb`, for the mark that stands for it.
    pub tint: Option<String>,
    pub standing: Standing,
}

impl Keyed for AccountRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// How an account stands, as its windows say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Standing {
    /// Open: its mail, calendars and contacts are served. A notice while something is true of it.
    Open { notice: Option<NoticeRow> },
    /// Proton ended its session: it stays listed, for Sign In Again.
    SignedOut {
        /// "Jane Doe Must Sign In Again…".
        words: String,
    },
}

/// A window-level notice of an account (`cera_core::states::Notice`), worded for the app it is sent to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeRow {
    /// What it is, for its icon: `offline`, `stopped`, `proton-waiting`, `unavailable`, `version-refused`,
    /// `auto-reply`.
    pub kind: String,
    /// The line over the window's content.
    pub words: String,
    /// The account's problem, short, beside its name in the sidebar; none for what is not a problem.
    pub problem: Option<String>,
    /// The button beside the words ("Update"), if one helps.
    pub offer: Option<String>,
    /// The window shows what it has while it stands (offline, stopped).
    pub holds: bool,
    /// How pressing: the smaller the more. A window over several accounts says the most pressing.
    pub rank: u8,
}

/// One row of the sidebar's places, in the order drawn. A tree is told by `parent`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceRow {
    /// `all:inbox` for a place merged across accounts, `all:inbox:<account>` for one account's row under it,
    /// `account:<account>` for an account's section, `place:<account>:<id>` for its folder or label.
    pub key: String,
    /// The row it is under: an account's row under its merged place, a folder under its folder or its section.
    pub parent: Option<String>,
    /// What it is, for its icon: `inbox`, `snoozed`, `scheduled`, `drafts`, `outbox`, `sent`, `starred`, `archive`,
    /// `spam`, `trash`, `all-mail`, `folder`, `label`, or `account` for an account's section.
    pub kind: String,
    /// The row's words: a system place in Cera's words by kind, a folder or label by its name, an account's section
    /// or its row under a merged place by the account's label.
    pub name: String,
    /// The number beside it: its unread messages (Drafts, Scheduled and Outbox all of theirs); an account's section
    /// its folders' unread, shown while it is closed.
    pub count: u64,
    /// The account it is of; none for a place merged across two or more accounts.
    pub account: Option<String>,
    /// The place's ID in that account, for the commands and views that name a place.
    pub id: Option<u64>,
    /// The colour it is drawn in, as `#rrggbb`: a label's dot, a folder's icon where Proton's folder colours show.
    pub colour: Option<String>,
}

impl Keyed for PlaceRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// A window-level page, by its key: `sign-in` (the sign-in window's first page, also a window's content while no
/// account is kept), `signed-out` (the notice naming the accounts Proton signed out, while there are some), `notice`
/// (the window's one notice, the most pressing of the accounts', its kind for its symbol, while there is one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRow {
    pub key: String,
    pub page: Page,
}

impl Keyed for PageRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One menu of the app's menu bar, in order, or its Dock menu (`dock`): `app` (the app's own menu, its name the
/// system's), `file`, `edit`, `view`, `mailbox`, `message`, `event`, `card`, `window`, `help`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuRow {
    pub key: String,
    /// The menu's title ("Mailbox"); the app's own menu's is the app's name, which the system draws.
    pub title: String,
    pub items: Vec<MenuItem>,
}

impl Keyed for MenuRow {
    fn key(&self) -> &str {
        &self.key
    }
}

/// One item of a menu: one of the core's commands by its name, an act of the app's own by its name, or a separator.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuItem {
    /// Its title, as the Mac's menus write it; empty for a separator.
    pub title: String,
    /// Its key, as the Mac's menus draw it (`⇧⌘R`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The core's command it sends, by its name in the tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The act the app does itself, by its name: `add-account`, `about`, `quit-cera`, `show-mail`, `show-calendar`,
    /// `show-contacts`, `sign-in-again`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
    /// The account it is for (Sign In Again…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// It can be done from this build's apps; dimmed until its window comes, never hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub separator: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Row(&'static str, u32);

    impl Keyed for Row {
        fn key(&self) -> &str {
            self.0
        }
    }

    fn after(before: &[Row], now: &[Row]) -> Vec<Row> {
        let mut rows = before.to_vec();
        if let Some(changes) = changes(before, now) {
            apply(&mut rows, changes);
        }
        rows
    }

    #[test]
    fn changes_applied_give_the_rows_now() {
        let before = [Row("a", 1), Row("b", 2), Row("c", 3)];
        for now in [
            vec![Row("a", 1), Row("b", 5), Row("c", 3)],
            vec![Row("c", 3), Row("a", 1)],
            vec![Row("d", 4), Row("a", 1), Row("b", 2), Row("c", 3)],
            vec![],
            vec![Row("b", 2), Row("a", 9), Row("e", 0)],
        ] {
            assert_eq!(after(&before, &now), now);
        }
    }

    #[test]
    fn a_count_changed_sends_its_row_alone_and_no_order() {
        let before = [Row("a", 1), Row("b", 2)];
        let found = changes(&before, &[Row("a", 1), Row("b", 3)]).expect("a change");
        assert_eq!(found, Changes { removed: vec![], set: vec![Row("b", 3)], order: None });
        assert!(changes(&before, &before).is_none(), "nothing changed: nothing sent");
    }

    #[test]
    fn a_view_reads_as_its_kind_and_rows() {
        let rows = Rows::Accounts(vec![AccountRow {
            key: "u1".into(),
            label: "Work".into(),
            address: Some("jane@example.com".into()),
            tint: None,
            standing: Standing::Open { notice: None },
        }]);
        let json = serde_json::to_value(&rows).expect("JSON");
        assert_eq!(json["kind"], "accounts");
        assert_eq!(json["rows"][0]["standing"]["state"], "open");
        assert_eq!(serde_json::from_value::<Rows>(json).expect("read"), rows);
        assert_eq!(serde_json::to_value(View::Places).expect("JSON"), serde_json::json!({ "kind": "places" }));
    }
}
