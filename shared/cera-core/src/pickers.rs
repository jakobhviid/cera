//! What Move to… and Label As… offer for the rows selected (DESIGN.md, "Go To and the keyboard"): the folders and
//! system places a move makes sense to, and the labels with how many of the rows selected have each. The rows they
//! are shown as are [`crate::goto`]'s. A selection may
//! span accounts: places are merged by name, as the sidebar merges the system places ([`crate::places::merged`]),
//! and a name is offered only when every account the selection touches has it, each account's rows going to its own.
//! Both apps read this; the windows only draw it and rank it with `quickpick`.
//!
//! Which system places a move offers follows the SDK's `MoveTo` (`mail-common`, `available_action/move_to.rs`): not
//! the place the rows are in, and no Inbox or Spam for messages moved out of Sent.

use crate::places::{Kind, Place, Places, palette};

/// Rows selected of one account and one kind (conversations or messages), and where they are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touched {
    /// The account's place in the accounts given with it.
    pub account: usize,
    /// The place the rows are listed in, 0 for search results.
    pub shown_in: u64,
    /// Conversations, not messages.
    pub threads: bool,
}

/// A place Move to… offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The same in every account and every run, for what the picker learns: `inbox`, `archive`, `spam`, `trash`, or
    /// `folder:` and the folder's path in lower case (`folder:work/clients`).
    pub key: String,
    /// As the first account names it; the system places in Cera's words.
    pub name: String,
    /// The folders it is inside, outermost first.
    pub within: Vec<String>,
    pub kind: Kind,
    /// Proton's colour for a folder, as the first account has it.
    pub color: Option<String>,
    /// Each account's own place of that name: the account and the place's ID, in the order the accounts are touched.
    pub each: Vec<(usize, u64)>,
}

/// A label Label As… offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelTarget {
    /// `label:` and the name in lower case, the same in every account.
    pub key: String,
    pub name: String,
    pub color: Option<String>,
    /// How many of the rows selected have it, in every account together.
    pub have: usize,
    /// Each account's own label of that name, in the order the accounts are touched.
    pub each: Vec<(usize, u64)>,
}

/// One account's labels with how many of its rows selected have each
/// ([`crate::core::OpenAccount::label_counts`]).
pub struct AccountLabels<'a> {
    pub account: usize,
    /// The account's labels, in Proton's order.
    pub labels: &'a [Place],
    /// How many rows have each label; a label left out is on no row.
    pub counts: &'a [(u64, usize)],
}

/// What a label row does to one account's rows (`crate::goto::label_change`): labels added to every row and taken
/// from every row. Every other label stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelChange {
    pub add: Vec<u64>,
    pub remove: Vec<u64>,
}

impl LabelChange {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }
}

/// The accounts in `touched`, each once, in order.
fn accounts_of(touched: &[Touched]) -> Vec<usize> {
    let mut accounts = Vec::new();
    for group in touched {
        if !accounts.contains(&group.account) {
            accounts.push(group.account);
        }
    }
    accounts
}

/// A name as it is compared across accounts and with what is typed: Proton's names differ by more than case.
pub fn fold_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// An account's places a move can go to, in the order offered: its folders as the sidebar lists them (each inside
/// its parent), then Inbox, Archive, Spam and Trash. Folders first: the system places have keys of their own, and a
/// move to the first row (Ctrl+Shift+M, Return) should not be to Spam or Trash for want of anything used before.
fn movable(places: &Places) -> Vec<Target> {
    fn walk(folder: &Place, within: &[String], found: &mut Vec<Target>) {
        let path: Vec<String> = within.iter().cloned().chain([folder.name.clone()]).collect();
        let key = format!("folder:{}", path.iter().map(|name| fold_name(name)).collect::<Vec<_>>().join("/"));
        found.push(Target {
            key,
            name: folder.name.clone(),
            within: within.to_vec(),
            kind: Kind::Folder,
            color: folder.color.clone(),
            each: vec![(0, folder.id)],
        });
        for child in &folder.children {
            walk(child, &path, found);
        }
    }
    let mut found = Vec::new();
    for folder in &places.folders {
        walk(folder, &[], &mut found);
    }
    for (kind, key, name) in
        [(Kind::Inbox, "inbox", "Inbox"), (Kind::Archive, "archive", "Archive"), (Kind::Spam, "spam", "Spam"), (Kind::Trash, "trash", "Trash")]
    {
        if let Some(place) = places.system.iter().find(|place| place.kind == kind) {
            found.push(Target { key: key.to_owned(), name: name.to_owned(), within: Vec::new(), kind, color: None, each: vec![(0, place.id)] });
        }
    }
    found
}

/// What the place `id` is in `places`.
fn kind_in(places: &Places, id: u64) -> Option<Kind> {
    fn find(places: &[Place], id: u64) -> Option<Kind> {
        places.iter().find_map(|place| if place.id == id { Some(place.kind) } else { find(&place.children, id) })
    }
    find(&places.system, id).or_else(|| find(&places.folders, id)).or_else(|| find(&places.labels, id))
}

/// Where Move to… can move the rows `touched`, `accounts[n]` being account n's places: each account's folders and
/// system places merged by name, a name offered only when every account touched has it, and none the rows are in.
pub fn move_targets(accounts: &[&Places], touched: &[Touched]) -> Vec<Target> {
    let touched_accounts = accounts_of(touched);
    let Some(&first) = touched_accounts.first() else { return Vec::new() };
    let excluded = |account: usize, target: &Target| {
        touched.iter().filter(|group| group.account == account).any(|group| {
            let from = accounts.get(account).and_then(|places| kind_in(places, group.shown_in));
            target.each[0].1 == group.shown_in
                || (!group.threads && from == Some(Kind::Sent) && matches!(target.kind, Kind::Inbox | Kind::Spam))
        })
    };
    let Some(first_places) = accounts.get(first) else { return Vec::new() };
    let mut offered = Vec::new();
    'targets: for mut target in movable(first_places) {
        target.each.clear();
        for &account in &touched_accounts {
            let Some(places) = accounts.get(account) else { continue 'targets };
            let Some(own) = movable(places).into_iter().find(|own| own.key == target.key) else { continue 'targets };
            if excluded(account, &own) {
                continue 'targets;
            }
            target.each.push((account, own.each[0].1));
        }
        offered.push(target);
    }
    offered
}

/// The labels Label As… offers for the rows of `accounts` (one entry per account touched, in order): merged by name, a
/// name offered only when every account has it, with how many rows have it in all the accounts. In the first account's
/// order.
pub fn label_targets(accounts: &[AccountLabels<'_>]) -> Vec<LabelTarget> {
    let Some(first) = accounts.first() else { return Vec::new() };
    let count_of = |account: &AccountLabels<'_>, id: u64| {
        account.counts.iter().find(|(label, _)| *label == id).map_or(0, |(_, count)| *count)
    };
    let mut offered = Vec::new();
    'labels: for label in first.labels {
        let key = format!("label:{}", fold_name(&label.name));
        let mut each = Vec::new();
        let mut have = 0;
        for account in accounts {
            let Some(own) = account.labels.iter().find(|own| fold_name(&own.name) == fold_name(&label.name)) else {
                continue 'labels;
            };
            have += count_of(account, own.id);
            each.push((account.account, own.id));
        }
        offered.push(LabelTarget { key, name: label.name.clone(), color: label.color.clone(), have, each });
    }
    offered
}

/// The account's top-level folder (or label, for `Kind::Label`) named `name`, compared as [`fold_name`] does: New
/// Folder and New Label use it where an account has the name already.
pub fn named(places: &Places, kind: Kind, name: &str) -> Option<u64> {
    let list = if kind == Kind::Label { &places.labels } else { &places.folders };
    list.iter().find(|place| fold_name(&place.name) == fold_name(name)).map(|place| place.id)
}

/// The colour a new folder or label of `name` is made in: one of Proton's ([`palette`]), the same for the name in
/// every account, as Proton's web app picks one of them for a new place.
pub fn colour_for(name: &str) -> &'static str {
    let colours = palette();
    let sum = fold_name(name).chars().fold(0usize, |sum, character| sum.wrapping_mul(31).wrapping_add(character as usize));
    colours[sum % colours.len()].1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(id: u64, kind: Kind, name: &str) -> Place {
        Place { id, name: name.into(), kind, color: None, count: 0, children: Vec::new() }
    }

    fn account(base: u64, folders: Vec<Place>, labels: Vec<Place>) -> Places {
        Places {
            system: vec![
                place(base + 1, Kind::Inbox, "Inbox"),
                place(base + 2, Kind::Sent, "All Sent"),
                place(base + 3, Kind::Archive, "Archive"),
                place(base + 4, Kind::Spam, "Spam"),
                place(base + 5, Kind::Trash, "Trash"),
            ],
            folders,
            labels,
            folder_colours: Default::default(),
        }
    }

    fn keys(targets: &[Target]) -> Vec<&str> {
        targets.iter().map(|target| target.key.as_str()).collect()
    }

    #[test]
    fn a_move_offers_the_folders_then_the_system_places_but_not_where_the_rows_are() {
        let mut work = place(20, Kind::Folder, "Work");
        work.children.push(place(21, Kind::Folder, "Clients"));
        let jane = account(0, vec![work, place(22, Kind::Folder, "Receipts")], Vec::new());
        let from_inbox = move_targets(&[&jane], &[Touched { account: 0, shown_in: 1, threads: true }]);
        assert_eq!(keys(&from_inbox), ["folder:work", "folder:work/clients", "folder:receipts", "archive", "spam", "trash"]);
        assert_eq!(from_inbox[1].within, ["Work"]);
        assert_eq!(from_inbox[1].each, [(0, 21)]);

        let from_work = move_targets(&[&jane], &[Touched { account: 0, shown_in: 20, threads: true }]);
        assert!(!keys(&from_work).contains(&"folder:work"));
        assert!(keys(&from_work).contains(&"inbox"));

        let searched = move_targets(&[&jane], &[Touched { account: 0, shown_in: 0, threads: false }]);
        assert_eq!(searched.len(), 7, "search results can go anywhere");

        let sent_messages = move_targets(&[&jane], &[Touched { account: 0, shown_in: 2, threads: false }]);
        assert!(!keys(&sent_messages).contains(&"inbox") && !keys(&sent_messages).contains(&"spam"), "as Proton's MoveTo");
        let sent_threads = move_targets(&[&jane], &[Touched { account: 0, shown_in: 2, threads: true }]);
        assert!(keys(&sent_threads).contains(&"inbox"));
    }

    #[test]
    fn across_accounts_a_name_is_offered_only_where_every_account_has_it() {
        let jane = account(0, vec![place(20, Kind::Folder, "Receipts"), place(21, Kind::Folder, "Work")], Vec::new());
        let john = account(100, vec![place(120, Kind::Folder, "receipts"), place(121, Kind::Folder, "Travel")], Vec::new());
        let touched = [Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }];
        let targets = move_targets(&[&jane, &john], &touched);
        assert_eq!(keys(&targets), ["folder:receipts", "archive", "spam", "trash"], "Work and Travel are one account's");
        assert_eq!(targets[0].name, "Receipts", "named as the first account names it");
        assert_eq!(targets[0].each, [(0, 20), (1, 120)]);
        assert_eq!(targets[1].each, [(0, 3), (1, 103)], "each account's own Archive");

        let only_john = move_targets(&[&jane, &john], &touched[1..]);
        assert_eq!(keys(&only_john)[..2], ["folder:receipts", "folder:travel"]);
    }

    #[test]
    fn labels_merge_by_name_with_their_state_over_every_row() {
        let jane_labels = vec![place(30, Kind::Label, "Travel"), place(31, Kind::Label, "Later")];
        let john_labels = vec![place(130, Kind::Label, "Later"), place(131, Kind::Label, "Travel"), place(132, Kind::Label, "Bills")];
        let jane = [(30, 2)];
        let john = [(131, 3), (130, 1)];
        let targets = label_targets(&[
            AccountLabels { account: 0, labels: &jane_labels, counts: &jane },
            AccountLabels { account: 1, labels: &john_labels, counts: &john },
        ]);
        let named: Vec<(&str, usize)> = targets.iter().map(|target| (target.name.as_str(), target.have)).collect();
        assert_eq!(named, [("Travel", 5), ("Later", 1)], "counted over both accounts; Bills is John's alone");
        assert_eq!(targets[0].each, [(0, 30), (1, 131)]);

        let alone = label_targets(&[AccountLabels { account: 1, labels: &john_labels, counts: &[] }]);
        assert!(alone.iter().all(|target| target.have == 0));
        assert_eq!(alone.len(), 3);
    }

    #[test]
    fn new_places_find_an_existing_name_and_take_one_colour_for_it() {
        let jane = account(0, vec![place(20, Kind::Folder, "Receipts")], vec![place(30, Kind::Label, "Travel")]);
        assert_eq!(named(&jane, Kind::Folder, " receipts "), Some(20));
        assert_eq!(named(&jane, Kind::Label, "TRAVEL"), Some(30));
        assert_eq!(named(&jane, Kind::Folder, "Travel"), None, "a label is not a folder");
        assert_eq!(colour_for("Receipts"), colour_for("receipts"));
        assert!(palette().iter().any(|(_, hex)| *hex == colour_for("Anything")));
    }
}
