//! What Move to… and Label As… offer for the rows selected (DESIGN.md, "Go To and the keyboard"): the folders and
//! system places a move makes sense to, and the labels with how many of the rows selected have each. The rows they
//! are shown as are [`crate::goto`]'s. A selection may span accounts: places are merged by name, as the sidebar merges
//! the system places ([`crate::places::merged`]), each account's rows going to its own. A name any account the
//! selection touches has is offered (the maintainer, 2026-12-28); where an account lacks it, the move makes it there
//! first, level by level for a nested folder ([`Make`]), and where an account cannot (at its plan's limit), the target
//! says so and is not taken ([`Blocked`]), so a move is never half done. Messages never move between accounts.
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
    /// An account that lacks it is in `make` or `blocked` instead.
    pub each: Vec<(usize, u64)>,
    /// The accounts touched that lack the folder, each with what the move makes there before it moves.
    pub make: Vec<Make>,
    /// The accounts touched that lack the folder and cannot make it: while any is, the target does nothing.
    pub blocked: Vec<(usize, Blocked)>,
}

/// A folder made in an account that lacks it before a move goes there: `path` made level by level, the first inside
/// `parent` (the account's own deepest folder of the path, or the top), each inside the one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Make {
    pub account: usize,
    pub parent: Option<u64>,
    pub path: Vec<String>,
}

/// Why an account cannot make a folder or label a move or a label needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// The account's plan allows no more ([`Places::has_room`]).
    AtLimit,
    /// The account has a folder of that name elsewhere: Proton's names are unique within a kind, however they nest.
    NameTaken,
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
    /// The accounts touched that lack the label, made there before it is added.
    pub make: Vec<usize>,
    /// The accounts touched that lack the label and cannot make it (at their plan's limit): while any is, adding it
    /// does nothing. Taking it off is still offered where some rows have it.
    pub blocked: Vec<usize>,
}

/// One account's labels with how many of its rows selected have each
/// ([`crate::core::OpenAccount::label_counts`]).
pub struct AccountLabels<'a> {
    pub account: usize,
    /// The account's places: its labels, in Proton's order, and its plan's limits.
    pub places: &'a Places,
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
            make: Vec::new(),
            blocked: Vec::new(),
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
            found.push(Target {
                key: key.to_owned(),
                name: name.to_owned(),
                within: Vec::new(),
                kind,
                color: None,
                each: vec![(0, place.id)],
                make: Vec::new(),
                blocked: Vec::new(),
            });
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

/// Every folder of `places` with its path, as `movable` keys them.
fn folders_of(places: &Places) -> Vec<Target> {
    movable(places).into_iter().filter(|target| target.kind == Kind::Folder).collect()
}

/// Whether the account has a folder named `name` anywhere in its tree.
fn has_folder_named(places: &Places, name: &str) -> bool {
    fn any(list: &[Place], name: &str) -> bool {
        list.iter().any(|place| fold_name(&place.name) == name || any(&place.children, name))
    }
    any(&places.folders, &fold_name(name))
}

/// What the account with `places` makes for the folder `target` it lacks: the levels of its path it has not got, inside
/// the deepest it has; or why it cannot.
fn make_in(account: usize, places: &Places, target: &Target) -> Result<Make, Blocked> {
    let path: Vec<String> = target.within.iter().cloned().chain([target.name.clone()]).collect();
    let own = folders_of(places);
    let key_of = |levels: &[String]| format!("folder:{}", levels.iter().map(|name| fold_name(name)).collect::<Vec<_>>().join("/"));
    let mut parent = None;
    let mut from = 0;
    for depth in (1..path.len()).rev() {
        if let Some(found) = own.iter().find(|folder| folder.key == key_of(&path[..depth])) {
            parent = Some(found.each[0].1);
            from = depth;
            break;
        }
    }
    let path = path[from..].to_vec();
    if path.iter().any(|name| has_folder_named(places, name)) {
        return Err(Blocked::NameTaken);
    }
    if !places.has_room(Kind::Folder, path.len()) {
        return Err(Blocked::AtLimit);
    }
    Ok(Make { account, parent, path })
}

/// Where Move to… can move the rows `touched`, `accounts[n]` being account n's places: each account's folders and
/// system places merged by name, none the rows are in. A folder any account touched has is offered, in the order the
/// accounts are touched (the first account's first); an account that lacks it makes it first ([`Target::make`]), or
/// holds the target back ([`Target::blocked`]). A system place is offered where every account has it.
pub fn move_targets(accounts: &[&Places], touched: &[Touched]) -> Vec<Target> {
    let touched_accounts = accounts_of(touched);
    let excluded = |account: usize, target: &Target| {
        touched.iter().filter(|group| group.account == account).any(|group| {
            let from = accounts.get(account).and_then(|places| kind_in(places, group.shown_in));
            target.each[0].1 == group.shown_in
                || (!group.threads && from == Some(Kind::Sent) && matches!(target.kind, Kind::Inbox | Kind::Spam))
        })
    };
    let Some(&first) = touched_accounts.first() else { return Vec::new() };
    let Some(first_places) = accounts.get(first) else { return Vec::new() };
    // Every name, as the first account to have it names it.
    let mut names: Vec<Target> = Vec::new();
    for &account in &touched_accounts {
        let Some(places) = accounts.get(account) else { return Vec::new() };
        for folder in folders_of(places) {
            if !names.iter().any(|known| known.key == folder.key) {
                names.push(folder);
            }
        }
    }
    names.extend(movable(first_places).into_iter().filter(|target| target.kind != Kind::Folder));
    let mut offered = Vec::new();
    'targets: for mut target in names {
        target.each.clear();
        for &account in &touched_accounts {
            let Some(places) = accounts.get(account) else { continue 'targets };
            match movable(places).into_iter().find(|own| own.key == target.key) {
                Some(own) if excluded(account, &own) => continue 'targets,
                Some(own) => target.each.push((account, own.each[0].1)),
                None if target.kind != Kind::Folder => continue 'targets,
                None => match make_in(account, places, &target) {
                    Ok(make) => target.make.push(make),
                    Err(why) => target.blocked.push((account, why)),
                },
            }
        }
        offered.push(target);
    }
    offered
}

/// Move to… with the Favorites first (DESIGN.md, "The sidebar", "Favorites"): the targets a Favorite names come before
/// the rest, in the Favorites' order, and the rest keep their own. `favorites` is each Favorite listed now, in order, as
/// the places it lists: (account, place ID) pairs in the accounts `move_targets` was given. A Favorite that is a label,
/// or whose place the rows are in, names no target and leaves no gap.
pub fn favorites_first(targets: Vec<Target>, favorites: &[Vec<(usize, u64)>]) -> Vec<Target> {
    let mut rest = targets;
    let mut first = Vec::new();
    for places in favorites {
        if let Some(at) = rest.iter().position(|target| target.each.iter().any(|each| places.contains(each))) {
            first.push(rest.remove(at));
        }
    }
    first.extend(rest);
    first
}

/// The labels Label As… offers for the rows of `accounts` (one entry per account touched, in order): merged by name,
/// a name any account has offered, with how many rows have it in all the accounts; an account that lacks it makes it
/// first ([`LabelTarget::make`]), or holds it back at its plan's limit ([`LabelTarget::blocked`]). In the order the
/// accounts are touched, the first account's first.
pub fn label_targets(accounts: &[AccountLabels<'_>]) -> Vec<LabelTarget> {
    let count_of = |account: &AccountLabels<'_>, id: u64| {
        account.counts.iter().find(|(label, _)| *label == id).map_or(0, |(_, count)| *count)
    };
    let mut names: Vec<&Place> = Vec::new();
    for account in accounts {
        for label in &account.places.labels {
            if !names.iter().any(|known| fold_name(&known.name) == fold_name(&label.name)) {
                names.push(label);
            }
        }
    }
    names
        .into_iter()
        .map(|label| {
            let mut target = LabelTarget {
                key: format!("label:{}", fold_name(&label.name)),
                name: label.name.clone(),
                color: label.color.clone(),
                have: 0,
                each: Vec::new(),
                make: Vec::new(),
                blocked: Vec::new(),
            };
            for account in accounts {
                match account.places.labels.iter().find(|own| fold_name(&own.name) == fold_name(&label.name)) {
                    Some(own) => {
                        target.have += count_of(account, own.id);
                        target.each.push((account.account, own.id));
                    }
                    None if account.places.has_room(Kind::Label, 1) => target.make.push(account.account),
                    None => target.blocked.push(account.account),
                }
            }
            target
        })
        .collect()
}

/// The accounts of `touched` that cannot make one more folder or label (`kind`): New Folder and New Label, made in
/// each, do nothing while any is.
pub fn without_room(accounts: &[&Places], touched: &[Touched], kind: Kind) -> Vec<usize> {
    accounts_of(touched)
        .into_iter()
        .filter(|&account| accounts.get(account).is_some_and(|places| !places.has_room(kind, 1)))
        .collect()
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

// What a pick does, and what its list says ------------------------------------------------------------------------
//
// Decided here for both apps (ROADMAP.md, M3, "Nothing in Swift decides"): GNOME's window and the Mac's core process
// read the same words and send the rows to the same places.

/// Move to…'s list over the rows selected: its title, and the field's words before anything is typed.
pub const MOVE_TITLE: &str = "Move to…";
pub const MOVE_PLACEHOLDER: &str = "Move to a folder";
/// Label As…'s list over the rows selected.
pub const LABEL_TITLE: &str = "Label As…";
pub const LABEL_PLACEHOLDER: &str = "Label as";

/// What a row is called in a list that acts on it alone (a hover button's, so not the rows selected): its subject in
/// quotes, shortened to forty characters.
pub fn called(subject: &str) -> String {
    let subject = if subject.trim().is_empty() { "(No Subject)" } else { subject.trim() };
    let mut name: String = subject.chars().take(40).collect();
    if subject.chars().count() > 40 {
        name.push('…');
    }
    format!("“{name}”")
}

/// Move to…'s title and placeholder over one row that is not the selection, named as [`called`] names it (DESIGN.md,
/// "Move to… and Label As…", from a row's hover button): the screen says what Enter will move.
pub fn move_one(subject: &str) -> (String, String) {
    let name = called(subject);
    (format!("Move {name} to…"), format!("Move {name} to a folder"))
}

/// Snooze's title and placeholder over one row that is not the selection.
pub fn snooze_one(subject: &str) -> (String, String) {
    let name = called(subject);
    (format!("Snooze {name}…"), format!("Snooze {name} until a time"))
}

/// Where each group of rows goes for `target` (`touched`, the groups as Move to… took them), as a move takes it: the
/// account's own Inbox, Archive, Spam or Trash; else each group to its account's own folder, or the folder that
/// account makes first. None while an account cannot make it (the row is held: a move is never half done).
pub fn move_to(touched: &[Touched], target: &Target) -> Option<crate::triage::To> {
    use crate::triage::{Dest, To};
    if !target.blocked.is_empty() {
        return None;
    }
    if matches!(target.kind, Kind::Inbox | Kind::Archive | Kind::Spam | Kind::Trash) {
        return Some(To::System(target.kind));
    }
    let dests = touched
        .iter()
        .map(|group| {
            if let Some((_, id)) = target.each.iter().find(|(account, _)| *account == group.account) {
                return Some(Dest::Has(*id));
            }
            let make = target.make.iter().find(|make| make.account == group.account)?;
            Some(Dest::Make { parent: make.parent, path: make.path.clone() })
        })
        .collect::<Option<Vec<Dest>>>()?;
    Some(To::Each { dests, name: target.name.clone() })
}

/// Each of `groups` (in the order of `touched`, one for one) with what `changes` does in its account; an account with no
/// change keeps its labels.
pub fn grouped(groups: &[crate::triage::Group], touched: &[Touched], changes: &[(usize, LabelChange)]) -> Changes {
    groups
        .iter()
        .zip(touched)
        .map(|(group, touched)| {
            let change = changes.iter().find(|(account, _)| *account == touched.account).map(|(_, change)| change.clone()).unwrap_or_default();
            (group.clone(), change)
        })
        .collect()
}

/// A change of labels' toast: "Conversation labelled Travel", "Travel taken off 3 messages".
pub fn label_words(way: crate::goto::Way, name: &str, count: usize, threads: bool) -> String {
    use crate::triage::counted;
    match way {
        crate::goto::Way::Add => format!("{} labelled {name}", counted(count, threads, false)),
        crate::goto::Way::Remove => format!("{name} taken off {}", counted(count, threads, true).to_lowercase()),
    }
}

/// Each group of rows with the change of labels it takes ([`grouped`]).
pub type Changes = Vec<(crate::triage::Group, LabelChange)>;

/// What a label row does, as the rows selected stand: the change for each group, the name of the label an account
/// lacks and makes first, and the toast's words; none where Enter does nothing (an account at its plan's limit).
pub fn labelled(
    groups: &[crate::triage::Group],
    touched: &[Touched],
    target: &LabelTarget,
    way: crate::goto::Way,
    count: usize,
    threads: bool,
) -> Option<(Changes, Option<String>, String)> {
    let adding = way == crate::goto::Way::Add;
    if adding && !target.blocked.is_empty() {
        return None;
    }
    let groups = grouped(groups, touched, &crate::goto::label_change(target, way));
    let made = (adding && !target.make.is_empty()).then(|| target.name.clone());
    Some((groups, made, label_words(way, &target.name, count, threads)))
}

/// New Label “…”: the label made (or found by its name) in each account the rows are of and added to every row, and
/// the toast's words; none for a name of nothing.
pub fn new_label(groups: &[crate::triage::Group], touched: &[Touched], name: &str, count: usize, threads: bool) -> Option<(Changes, String)> {
    if fold_name(name).is_empty() {
        return None;
    }
    Some((grouped(groups, touched, &[]), label_words(crate::goto::Way::Add, name.trim(), count, threads)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::Limits;

    fn place(id: u64, kind: Kind, name: &str) -> Place {
        Place { id, name: name.into(), kind, color: None, count: 0, children: Vec::new() }
    }

    fn account(base: u64, folders: Vec<Place>, labels: Vec<Place>) -> Places {
        Places {
            limits: Limits::default(),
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

    /// DESIGN.md, "The sidebar", "Favorites": Move to… lists the Favorites first, in their order, then the rest as before.
    #[test]
    fn move_to_lists_the_favorites_first_in_their_order() {
        let jane = account(0, vec![place(20, Kind::Folder, "Work"), place(22, Kind::Folder, "Receipts")], vec![place(30, Kind::Label, "Later")]);
        let targets = move_targets(&[&jane], &[Touched { account: 0, shown_in: 1, threads: true }]);
        assert_eq!(keys(&targets), ["folder:work", "folder:receipts", "archive", "spam", "trash"]);
        // Trash, then Receipts are Favorites; a label names no target, and the Inbox the rows are in none.
        let favorites = [vec![(0, 5)], vec![(0, 30)], vec![(0, 22)], vec![(0, 1)]];
        assert_eq!(keys(&favorites_first(targets.clone(), &favorites)), ["trash", "folder:receipts", "folder:work", "archive", "spam"]);
        assert_eq!(keys(&favorites_first(targets.clone(), &[])), keys(&targets), "none pinned: as before");
        // A merged Favorite (every account's Archive) and one account's own Spam.
        let john = account(100, vec![place(120, Kind::Folder, "Work")], Vec::new());
        let touched = [Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }];
        let both = move_targets(&[&jane, &john], &touched);
        let favorites = [vec![(0, 3), (1, 103)], vec![(1, 104)]];
        assert_eq!(keys(&favorites_first(both, &favorites))[..2], ["archive", "spam"]);
    }

    #[test]
    fn across_accounts_a_name_any_account_has_is_offered_and_made_where_one_lacks_it() {
        let jane = account(0, vec![place(20, Kind::Folder, "Receipts"), place(21, Kind::Folder, "Work")], Vec::new());
        let john = account(100, vec![place(120, Kind::Folder, "receipts"), place(121, Kind::Folder, "Travel")], Vec::new());
        let touched = [Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }];
        let targets = move_targets(&[&jane, &john], &touched);
        assert_eq!(keys(&targets), ["folder:receipts", "folder:work", "folder:travel", "archive", "spam", "trash"], "the first account's first");
        assert_eq!(targets[0].name, "Receipts", "named as the first account names it");
        assert_eq!(targets[0].each, [(0, 20), (1, 120)]);
        assert!(targets[0].make.is_empty() && targets[0].blocked.is_empty());
        assert_eq!(targets[1].each, [(0, 21)]);
        assert_eq!(targets[1].make, [Make { account: 1, parent: None, path: vec!["Work".into()] }], "made in John's first");
        assert_eq!(targets[2].make, [Make { account: 0, parent: None, path: vec!["Travel".into()] }]);
        assert_eq!(targets[3].each, [(0, 3), (1, 103)], "each account's own Archive");

        let only_john = move_targets(&[&jane, &john], &touched[1..]);
        assert_eq!(keys(&only_john)[..2], ["folder:receipts", "folder:travel"], "one account's selection: its own folders only");
        assert!(only_john.iter().all(|target| target.make.is_empty()));
    }

    #[test]
    fn a_nested_folder_is_made_level_by_level_inside_what_the_account_has() {
        let mut shopping = place(20, Kind::Folder, "Shopping");
        shopping.children.push(place(21, Kind::Folder, "Receipts"));
        let jane = account(0, vec![shopping], Vec::new());
        let bare = account(100, Vec::new(), Vec::new());
        let john = account(100, vec![place(120, Kind::Folder, "Shopping")], Vec::new());
        let touched = [Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }];

        let into_bare = move_targets(&[&jane, &bare], &touched);
        let receipts = into_bare.iter().find(|target| target.key == "folder:shopping/receipts").expect("offered");
        assert_eq!(receipts.make, [Make { account: 1, parent: None, path: vec!["Shopping".into(), "Receipts".into()] }]);

        let into_john = move_targets(&[&jane, &john], &touched);
        let receipts = into_john.iter().find(|target| target.key == "folder:shopping/receipts").expect("offered");
        assert_eq!(receipts.make, [Make { account: 1, parent: Some(120), path: vec!["Receipts".into()] }], "inside John's Shopping");

        // John has a Receipts elsewhere: Proton's names are unique however they nest, so it cannot be made.
        let elsewhere = account(100, vec![place(120, Kind::Folder, "Receipts")], Vec::new());
        let blocked = move_targets(&[&jane, &elsewhere], &touched);
        let receipts = blocked.iter().find(|target| target.key == "folder:shopping/receipts").expect("offered");
        assert_eq!(receipts.blocked, [(1, Blocked::NameTaken)]);
    }

    #[test]
    fn an_account_at_its_plans_limit_holds_the_target_back() {
        let jane = account(0, vec![place(20, Kind::Folder, "Receipts")], vec![place(30, Kind::Label, "Travel")]);
        let mut john = account(
            100,
            vec![place(120, Kind::Folder, "A"), place(121, Kind::Folder, "B"), place(122, Kind::Folder, "C")],
            vec![place(130, Kind::Label, "X"), place(131, Kind::Label, "Y"), place(132, Kind::Label, "Z")],
        );
        john.limits = Limits::of_plan(false);
        let touched = [Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }];
        let targets = move_targets(&[&jane, &john], &touched);
        assert_eq!(targets[0].key, "folder:receipts");
        assert_eq!(targets[0].blocked, [(1, Blocked::AtLimit)], "John's three folders are the free plan's");
        assert!(targets[0].make.is_empty());
        assert_eq!(without_room(&[&jane, &john], &touched, Kind::Folder), [1]);
        assert!(without_room(&[&jane, &john], &touched[..1], Kind::Folder).is_empty());

        let labels = label_targets(&[
            AccountLabels { account: 0, places: &jane, counts: &[] },
            AccountLabels { account: 1, places: &john, counts: &[] },
        ]);
        assert_eq!(labels[0].name, "Travel");
        assert_eq!(labels[0].blocked, [1]);
        assert_eq!(labels[1].name, "X");
        assert_eq!(labels[1].make, [0], "Jane has room");
    }

    #[test]
    fn labels_merge_by_name_with_their_state_over_every_row() {
        let jane = account(0, Vec::new(), vec![place(30, Kind::Label, "Travel"), place(31, Kind::Label, "Later")]);
        let john =
            account(100, Vec::new(), vec![place(130, Kind::Label, "Later"), place(131, Kind::Label, "Travel"), place(132, Kind::Label, "Bills")]);
        let jane_counts = [(30, 2)];
        let john_counts = [(131, 3), (130, 1)];
        let targets = label_targets(&[
            AccountLabels { account: 0, places: &jane, counts: &jane_counts },
            AccountLabels { account: 1, places: &john, counts: &john_counts },
        ]);
        let named: Vec<(&str, usize)> = targets.iter().map(|target| (target.name.as_str(), target.have)).collect();
        assert_eq!(named, [("Travel", 5), ("Later", 1), ("Bills", 0)], "counted over both accounts; Bills is John's alone");
        assert_eq!(targets[0].each, [(0, 30), (1, 131)]);
        assert_eq!(targets[2].each, [(1, 132)]);
        assert_eq!(targets[2].make, [0], "made in Jane's before it is added");

        let alone = label_targets(&[AccountLabels { account: 1, places: &john, counts: &[] }]);
        assert!(alone.iter().all(|target| target.have == 0 && target.make.is_empty()));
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

    #[test]
    fn a_list_over_one_row_not_selected_names_it_shortened() {
        assert_eq!(called("  Lunch  "), "“Lunch”");
        assert_eq!(called(""), "“(No Subject)”");
        let long = "a".repeat(45);
        assert_eq!(called(&long), format!("“{}…”", "a".repeat(40)));
        assert_eq!(move_one("Lunch"), ("Move “Lunch” to…".to_owned(), "Move “Lunch” to a folder".to_owned()));
        assert_eq!(snooze_one("Lunch").0, "Snooze “Lunch”…");
        assert_eq!(label_words(crate::goto::Way::Add, "Travel", 1, true), "Conversation labelled Travel");
        assert_eq!(label_words(crate::goto::Way::Remove, "Travel", 3, false), "Travel taken off 3 messages");
    }

    #[test]
    fn a_move_goes_to_each_accounts_own_place_or_one_it_makes_and_never_half() {
        use crate::triage::{Dest, To};
        let jane = account(0, vec![place(20, Kind::Folder, "Receipts")], Vec::new());
        let john = account(100, Vec::new(), Vec::new());
        let touched = [Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }];
        let targets = move_targets(&[&jane, &john], &touched);
        let receipts = targets.iter().find(|target| target.key == "folder:receipts").expect("offered");
        let Some(To::Each { dests, name }) = move_to(&touched, receipts) else { panic!("each account's own") };
        assert_eq!(name, "Receipts");
        assert!(matches!(dests.as_slice(), [Dest::Has(20), Dest::Make { parent: None, path }] if path == &["Receipts".to_owned()]));
        let archive = targets.iter().find(|target| target.kind == Kind::Archive).expect("offered");
        assert!(matches!(move_to(&touched, archive), Some(To::System(Kind::Archive))));

        let mut full = account(100, vec![place(120, Kind::Folder, "A"), place(121, Kind::Folder, "B"), place(122, Kind::Folder, "C")], Vec::new());
        full.limits = Limits::of_plan(false);
        let targets = move_targets(&[&jane, &full], &touched);
        let receipts = targets.iter().find(|target| target.key == "folder:receipts").expect("offered");
        assert!(move_to(&touched, receipts).is_none(), "John cannot make it: nothing moves");
    }

    #[test]
    fn go_tos_verbs_on_the_selection_leave_the_commands_own_places_out_and_labels_until_counted() {
        use crate::commands::Platform;
        use crate::goto::{Row, RowKind, below_verbs, selection_verbs};
        let jane = account(0, vec![place(20, Kind::Folder, "Receipts")], vec![place(30, Kind::Label, "Travel")]);
        let touched = [Touched { account: 0, shown_in: 1, threads: true }];
        let moves = move_targets(&[&jane], &touched);
        let labels = label_targets(&[AccountLabels { account: 0, places: &jane, counts: &[] }]);
        let titles = |rows: &[Row]| rows.iter().map(|row| row.title.clone()).collect::<Vec<_>>();

        let (verbs, twins) = selection_verbs(moves.clone(), &labels, None, Platform::Mac, &[]);
        assert_eq!(titles(&verbs), ["Move to Receipts"], "Archive, Trash and Spam are commands; labels wait to be counted");
        assert!(twins.contains(&"travel".to_owned()) && twins.contains(&"archive".to_owned()));
        let (verbs, _) = selection_verbs(moves, &labels, Some(2), Platform::Mac, &[]);
        assert_eq!(titles(&verbs), ["Move to Receipts", "Label As Travel"]);

        let places = vec![crate::goto::place_row("0:20", "Receipts", Some(Kind::Folder), None), crate::goto::place_row("0:1", "Inbox", Some(Kind::Inbox), None)];
        let ranked = below_verbs(places.clone(), &twins);
        assert!(ranked[0].kind == RowKind::Folder && ranked[0] != places[0], "Go to Receipts ranks below Move to Receipts");
        assert!(ranked[1] == places[1], "a place no verb names is left as it is");
    }
}
