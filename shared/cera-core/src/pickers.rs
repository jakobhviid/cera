//! What Move to… and Label As… offer for the rows selected (DESIGN.md, "Go To and the keyboard"): the folders and
//! system places a move makes sense to, and the labels with each one's state over the selection. A selection may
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

/// A label's state over the rows selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Every row has it.
    All,
    /// Some rows have it, some not.
    Some,
    /// No row has it.
    None,
}

impl Check {
    /// The state over two sets of rows together.
    pub fn and(self, other: Check) -> Check {
        match (self, other) {
            (Check::All, Check::All) => Check::All,
            (Check::None, Check::None) => Check::None,
            _ => Check::Some,
        }
    }

    /// The state after a click: off and on, and back to some rows for a label only some rows had (`was`).
    pub fn toggled(self, was: Check) -> Check {
        match self {
            Check::Some => Check::All,
            Check::All => Check::None,
            Check::None if was == Check::Some => Check::Some,
            Check::None => Check::All,
        }
    }
}

/// A label Label As… offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelTarget {
    /// `label:` and the name in lower case, the same in every account.
    pub key: String,
    pub name: String,
    pub color: Option<String>,
    /// Its state over every row selected, in every account.
    pub check: Check,
    /// Each account's own label of that name, in the order the accounts are touched.
    pub each: Vec<(usize, u64)>,
}

/// One account's labels with their states over its rows selected ([`crate::core::OpenAccount::label_checks`]).
pub struct AccountLabels<'a> {
    pub account: usize,
    /// The account's labels, in Proton's order.
    pub labels: &'a [Place],
    /// Each label's state; a label left out is on no row.
    pub checks: &'a [(u64, Check)],
}

/// What Label As… does to one account's rows: labels added to every row and taken from every row. Every other label
/// stays as it is.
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
/// name offered only when every account has it, its state over all the rows. In the first account's order.
pub fn label_targets(accounts: &[AccountLabels<'_>]) -> Vec<LabelTarget> {
    let Some(first) = accounts.first() else { return Vec::new() };
    let check_of = |account: &AccountLabels<'_>, id: u64| {
        account.checks.iter().find(|(label, _)| *label == id).map_or(Check::None, |(_, check)| *check)
    };
    let mut offered = Vec::new();
    'labels: for label in first.labels {
        let key = format!("label:{}", fold_name(&label.name));
        let mut each = Vec::new();
        let mut check: Option<Check> = None;
        for account in accounts {
            let Some(own) = account.labels.iter().find(|own| fold_name(&own.name) == fold_name(&label.name)) else {
                continue 'labels;
            };
            let own_check = check_of(account, own.id);
            check = Some(check.map_or(own_check, |so_far| so_far.and(own_check)));
            each.push((account.account, own.id));
        }
        offered.push(LabelTarget {
            key,
            name: label.name.clone(),
            color: label.color.clone(),
            check: check.unwrap_or(Check::None),
            each,
        });
    }
    offered
}

/// What applying `chosen` (each target's state now, in the order of `targets`) does in each account: a label
/// turned on is added to every row, one turned off taken from every row, one back to its first state left alone.
pub fn label_changes(targets: &[LabelTarget], chosen: &[Check]) -> Vec<(usize, LabelChange)> {
    let mut changes: Vec<(usize, LabelChange)> = Vec::new();
    for (target, &now) in targets.iter().zip(chosen) {
        if now == target.check || now == Check::Some {
            continue;
        }
        for &(account, id) in &target.each {
            let at = match changes.iter().position(|(known, _)| *known == account) {
                Some(at) => at,
                None => {
                    changes.push((account, LabelChange::default()));
                    changes.len() - 1
                }
            };
            let change = &mut changes[at].1;
            if now == Check::All { change.add.push(id) } else { change.remove.push(id) }
        }
    }
    changes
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
        let jane = [(30, Check::All)];
        let john = [(131, Check::All), (130, Check::Some)];
        let targets = label_targets(&[
            AccountLabels { account: 0, labels: &jane_labels, checks: &jane },
            AccountLabels { account: 1, labels: &john_labels, checks: &john },
        ]);
        let named: Vec<(&str, Check)> = targets.iter().map(|target| (target.name.as_str(), target.check)).collect();
        assert_eq!(named, [("Travel", Check::All), ("Later", Check::Some)], "Bills is John's alone");
        assert_eq!(targets[0].each, [(0, 30), (1, 131)]);

        let alone = label_targets(&[AccountLabels { account: 1, labels: &john_labels, checks: &[] }]);
        assert!(alone.iter().all(|target| target.check == Check::None));
        assert_eq!(alone.len(), 3);
    }

    #[test]
    fn a_check_turns_and_only_what_changed_is_applied() {
        assert_eq!(Check::None.toggled(Check::None), Check::All);
        assert_eq!(Check::All.toggled(Check::All), Check::None);
        assert_eq!(Check::Some.toggled(Check::Some), Check::All);
        assert_eq!(Check::None.toggled(Check::Some), Check::Some, "back to as it was");
        assert_eq!(Check::All.and(Check::None), Check::Some);

        let targets = vec![
            LabelTarget { key: "label:travel".into(), name: "Travel".into(), color: None, check: Check::None, each: vec![(0, 30), (1, 131)] },
            LabelTarget { key: "label:later".into(), name: "Later".into(), color: None, check: Check::Some, each: vec![(0, 31), (1, 130)] },
            LabelTarget { key: "label:bills".into(), name: "Bills".into(), color: None, check: Check::All, each: vec![(1, 132)] },
        ];
        let changes = label_changes(&targets, &[Check::All, Check::Some, Check::None]);
        assert_eq!(
            changes,
            [(0, LabelChange { add: vec![30], remove: vec![] }), (1, LabelChange { add: vec![131], remove: vec![132] })],
            "Later is left as it was on each row"
        );
        assert!(label_changes(&targets, &[Check::None, Check::Some, Check::All]).is_empty());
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
