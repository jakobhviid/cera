//! What a drop does in Mail (`docs/design/drag-and-drop.md`, sections 1 and 2), decided here so that GNOME and the Mac
//! cannot disagree; the windows only draw it. Messages dropped on a folder or a system place move, on a label gain it
//! and keep their others, on Starred are starred; a folder dropped on a folder nests in it, and between rows reorders
//! the folders or labels at Proton. What a drop cannot do it refuses with its reason in words, shown while the drag
//! hovers (never a dialog). Nothing moves between two Proton accounts: a per-account row takes only that account's
//! messages, and a selection with another account's is refused whole, never moved in part; a merged system row
//! ("Inbox" over every account) sends each message to its own account's place.
//!
//! Modifiers are read at the drop (rule 2): Copy (Ctrl on GNOME and Plasma, ⌥ on the Mac), Move (Shift, ⌘), and on
//! GNOME Ask (Alt or the middle button), which offers what the target can do in a menu.

use crate::pickers::{Touched, fold_name};
use crate::places::{Kind, Place, Places};

/// The modifier held at the drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    Plain,
    /// Ctrl on GNOME and Plasma, ⌥ on the Mac.
    Copy,
    /// Shift on GNOME and Plasma, ⌘ on the Mac: forces a move where the default is to add.
    Move,
    /// Alt or the middle button on GNOME (Mutter's Ask): a menu of what the target can do.
    Ask,
}

/// Rows dragged out of the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dragged {
    /// The rows' groups as the pickers take them: an account (by its place among the open accounts), the place the
    /// rows are listed in, conversations or messages.
    pub touched: Vec<Touched>,
    /// How many rows each group has, in the order of `touched`.
    pub counts: Vec<usize>,
    /// Every row is a conversation.
    pub threads: bool,
    /// A row is a draft.
    pub drafts: bool,
    /// Every row is starred.
    pub starred: bool,
    /// The labels every row has, by name as [`fold_name`] compares them (the rows' chips).
    pub labelled: Vec<String>,
}

impl Dragged {
    pub fn count(&self) -> usize {
        self.counts.iter().sum()
    }

    fn accounts(&self) -> Vec<usize> {
        let mut accounts = Vec::new();
        for group in &self.touched {
            if !accounts.contains(&group.account) {
                accounts.push(group.account);
            }
        }
        accounts
    }
}

/// A sidebar row as a target: what it is, as named there, and each account's place it lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Onto {
    pub kind: Kind,
    pub name: String,
    /// Each account's place the row lists: the account and the place's ID.
    pub each: Vec<(usize, u64)>,
    /// The row merges every account's place of its kind ("Inbox", All Accounts).
    pub merged: bool,
}

/// What a drop does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// Moves each account's rows into its own place: the account and the place's ID.
    Move { each: Vec<(usize, u64)> },
    /// Adds a label in each account, and takes off the label the list shows (Move held while a label is shown).
    Label { add: Vec<(usize, u64)>, remove: Vec<(usize, u64)> },
    /// Stars the rows (Proton's Starred is a label).
    Star,
}

/// A drop and its words: what it does, for the drag's icon, the toast and what a screen reader hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drop {
    pub does: Does,
    /// The act, as a menu or the drag icon names it: "Move to Receipts", "Label As Travel", "Star".
    pub words: String,
    /// The place's name, for the toast ("3 conversations moved to Receipts").
    pub name: String,
}

/// The answer a target gives a drag over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Drop(Drop),
    /// Ask: a menu of what the target can do, the first being what a plain drop does.
    Ask(Vec<Drop>),
    /// Refused, with the reason shown while hovering.
    Refused(String),
}

/// What Proton says of a message kept in one folder, for the Copy modifier on a folder.
pub const ONE_FOLDER: &str = "Proton keeps a message in one folder; use a label";
/// The reason any drop across accounts is refused.
pub const ACROSS_ACCOUNTS: &str = "Proton can't move mail between accounts";

/// "3 conversations", "1 message".
fn rows_words(count: usize, threads: bool) -> String {
    let noun = if threads { "conversation" } else { "message" };
    if count == 1 { format!("1 {noun}") } else { format!("{count} {noun}s") }
}

/// What a place is in `places`, searched through the folders' tree.
fn kind_in(places: &Places, id: u64) -> Option<Kind> {
    fn find(list: &[Place], id: u64) -> Option<Kind> {
        list.iter().find_map(|place| if place.id == id { Some(place.kind) } else { find(&place.children, id) })
    }
    find(&places.system, id).or_else(|| find(&places.folders, id)).or_else(|| find(&places.labels, id))
}

/// What the rows `dragged` do dropped on `onto` with `modifier` held: `accounts[n]` is account n's places, `names[n]`
/// its label (for "2 of 5 messages are in Personal").
pub fn answer(dragged: &Dragged, onto: &Onto, modifier: Modifier, accounts: &[&Places], names: &[String]) -> Answer {
    let refused = |why: &str| Answer::Refused(why.to_owned());
    let mine = dragged.accounts();
    if mine.is_empty() {
        return refused("Nothing to move");
    }
    // A per-account row takes only its account's rows, never part of a selection.
    let each: Vec<(usize, u64)> = if onto.merged {
        onto.each.iter().copied().filter(|(account, _)| mine.contains(account)).collect()
    } else {
        let Some(&(account, _)) = onto.each.first() else { return refused("Nothing can be dropped here") };
        if !mine.contains(&account) {
            return refused(ACROSS_ACCOUNTS);
        }
        let others: usize =
            dragged.touched.iter().zip(&dragged.counts).filter(|(group, _)| group.account != account).map(|(_, count)| count).sum();
        if others > 0 {
            let elsewhere = dragged.touched.iter().find(|group| group.account != account).map_or(0, |group| group.account);
            let whose = names.get(elsewhere).cloned().unwrap_or_else(|| "another account".to_owned());
            let are = if others == 1 { "is" } else { "are" };
            return Answer::Refused(format!("{others} of {} {are} in {whose}", rows_words(dragged.count(), dragged.threads)));
        }
        onto.each.clone()
    };
    if mine.iter().any(|account| !each.iter().any(|(own, _)| own == account)) {
        return Answer::Refused(format!("Not every account has {}", onto.name));
    }
    if dragged.drafts && onto.kind != Kind::Trash {
        return refused("A draft goes only to Trash");
    }
    let drops = match onto.kind {
        Kind::Snoozed => return refused("A snooze needs a time: use Snooze…"),
        Kind::Drafts | Kind::Sent | Kind::Scheduled | Kind::Outbox | Kind::AllMail | Kind::OtherSystem => {
            return Answer::Refused(format!("Mail can't be moved to {}", onto.name));
        }
        Kind::Starred if dragged.starred => return refused("Already starred"),
        Kind::Starred => vec![Drop { does: Does::Star, words: "Star".to_owned(), name: onto.name.clone() }],
        Kind::Inbox | Kind::Archive | Kind::Spam | Kind::Trash | Kind::Folder => {
            if modifier == Modifier::Copy {
                return refused(ONE_FOLDER);
            }
            let here = dragged.touched.iter().any(|group| each.iter().any(|&(account, id)| account == group.account && id == group.shown_in));
            if here {
                return Answer::Refused(format!("Already in {}", onto.name));
            }
            let from_sent = dragged.touched.iter().any(|group| {
                !group.threads && accounts.get(group.account).and_then(|places| kind_in(places, group.shown_in)) == Some(Kind::Sent)
            });
            if from_sent && matches!(onto.kind, Kind::Inbox | Kind::Spam) {
                return Answer::Refused(format!("Sent messages can't go to {}", onto.name));
            }
            vec![Drop { does: Does::Move { each }, words: format!("Move to {}", onto.name), name: onto.name.clone() }]
        }
        Kind::Label => {
            if dragged.labelled.contains(&fold_name(&onto.name)) {
                return Answer::Refused(format!("Already labelled {}", onto.name));
            }
            let add = Drop {
                does: Does::Label { add: each.clone(), remove: Vec::new() },
                words: format!("Label As {}", onto.name),
                name: onto.name.clone(),
            };
            // The label the list shows, in each account, when it is not this one: Move takes it off.
            let shown: Vec<(usize, u64)> = dragged
                .touched
                .iter()
                .filter(|group| accounts.get(group.account).and_then(|places| kind_in(places, group.shown_in)) == Some(Kind::Label))
                .filter(|group| !each.iter().any(|&(account, id)| account == group.account && id == group.shown_in))
                .map(|group| (group.account, group.shown_in))
                .collect();
            let shown_name = dragged.touched.first().and_then(|group| {
                let places = accounts.get(group.account)?;
                places.labels.iter().find(|label| shown.iter().any(|&(account, id)| account == group.account && id == label.id))
            });
            match shown_name {
                Some(from) => {
                    let moved = Drop {
                        does: Does::Label { add: each, remove: shown },
                        words: format!("Move from {} to {}", from.name, onto.name),
                        name: onto.name.clone(),
                    };
                    if modifier == Modifier::Move { vec![moved, add] } else { vec![add, moved] }
                }
                None => vec![add],
            }
        }
    };
    if modifier == Modifier::Ask {
        Answer::Ask(drops)
    } else {
        drops.into_iter().next().map_or_else(|| refused("Nothing can be dropped here"), Answer::Drop)
    }
}

/// The words a drop leaves in its toast and announcement: "3 conversations moved to Receipts".
pub fn done_words(drop: &Drop, count: usize, threads: bool) -> String {
    let rows = rows_words(count, threads);
    let rows = format!("{}{}", rows[..1].to_uppercase(), &rows[1..]);
    match &drop.does {
        Does::Move { .. } => format!("{rows} moved to {}", drop.name),
        Does::Label { remove, .. } if !remove.is_empty() => format!("{rows} moved to label {}", drop.name),
        Does::Label { .. } => format!("{rows} labelled {}", drop.name),
        Does::Star => format!("{rows} starred"),
    }
}

/// What a drop onto a composer says while it hovers: each message becomes a file, a conversation each of its messages
/// (docs/design/drag-and-drop.md, sections 3 and 8).
pub fn attach_words(count: usize, threads: bool) -> String {
    match (count, threads) {
        (1, false) => "Attach as a file".to_owned(),
        (1, true) => "Attach its messages as files".to_owned(),
        (count, false) => format!("Attach {count} messages as files"),
        (count, true) => format!("Attach the messages of {count} conversations as files"),
    }
}

/// What the composer says once the files are attached, by the files made.
pub fn attached_words(files: usize) -> String {
    if files == 1 { "Message attached".to_owned() } else { format!("{files} messages attached") }
}

/// What a drag's icon shows: the first row's subject, and the count on a badge when there are more rows.
pub fn icon_words(first_subject: &str, count: usize) -> (String, Option<String>) {
    let subject = if first_subject.trim().is_empty() { "(No Subject)".to_owned() } else { first_subject.trim().to_owned() };
    (subject, (count > 1).then(|| count.to_string()))
}

/// A folder or label dragged within the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraggedPlace {
    pub account: usize,
    pub id: u64,
    /// Folder or Label.
    pub kind: Kind,
    pub name: String,
}

/// Where a place is dropped, against the row under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    /// Above it, in its list.
    Before,
    /// Into it: a folder nested in the folder.
    Into,
    /// Below it, in its list.
    After,
}

/// What a place dropped does at Proton.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reorder {
    /// The folder goes inside `parent` (the top when none), at the end of its folders.
    Nest { parent: Option<u64> },
    /// The places inside `parent` (the top when none) take the order `ids`, the dragged one among them; `moved` when the
    /// dragged folder changes parent too.
    Order { parent: Option<u64>, ids: Vec<u64>, moved: bool },
}

/// The places in the same list as `id` (a folder's siblings, or the labels), in order, and their parent.
fn siblings(places: &Places, kind: Kind, id: u64) -> Option<(Option<u64>, Vec<u64>)> {
    fn find(list: &[Place], parent: Option<u64>, id: u64) -> Option<(Option<u64>, Vec<u64>)> {
        if list.iter().any(|place| place.id == id) {
            return Some((parent, list.iter().map(|place| place.id).collect()));
        }
        list.iter().find_map(|place| find(&place.children, Some(place.id), id))
    }
    if kind == Kind::Label { find(&places.labels, None, id) } else { find(&places.folders, None, id) }
}

/// Whether the folder `inner` is `outer` or inside it.
fn within(places: &Places, outer: u64, inner: u64) -> bool {
    fn find(list: &[Place], id: u64) -> Option<&Place> {
        list.iter().find_map(|place| if place.id == id { Some(place) } else { find(&place.children, id) })
    }
    fn holds(place: &Place, id: u64) -> bool {
        place.id == id || place.children.iter().any(|child| holds(child, id))
    }
    find(&places.folders, outer).is_some_and(|place| holds(place, inner))
}

/// What the place `dragged` does dropped `at` the row `onto` (one of the account's places, or a system place) of the
/// account `onto_account`, `places` being the dragged place's account's: nested, reordered, or refused with the reason.
pub fn reorder(
    dragged: &DraggedPlace,
    onto_account: usize,
    onto: Option<(Kind, u64)>,
    at: Position,
    places: &Places,
) -> Result<(Reorder, String), String> {
    if onto_account != dragged.account {
        let what = if dragged.kind == Kind::Label { "labels" } else { "folders" };
        return Err(format!("Proton can't move {what} between accounts"));
    }
    let Some((kind, id)) = onto else {
        // The account's heading: a folder to the top, last.
        if dragged.kind != Kind::Folder {
            return Err("Labels keep their order: drop it between two labels".to_owned());
        }
        let mut ids: Vec<u64> = places.folders.iter().map(|place| place.id).filter(|&known| known != dragged.id).collect();
        ids.push(dragged.id);
        let moved = !places.folders.iter().any(|place| place.id == dragged.id);
        return Ok((Reorder::Order { parent: None, ids, moved }, format!("Move {} to the top", dragged.name)));
    };
    match kind {
        Kind::Trash => return Err("Use Delete… to delete it".to_owned()),
        Kind::Folder | Kind::Label if kind != dragged.kind => {
            let what = if dragged.kind == Kind::Label { "A label stays among the labels" } else { "A folder stays among the folders" };
            return Err(what.to_owned());
        }
        Kind::Folder | Kind::Label => {}
        _ => return Err("Only mail can be dropped here".to_owned()),
    }
    if id == dragged.id {
        return Err("It is here already".to_owned());
    }
    if dragged.kind == Kind::Folder && within(places, dragged.id, id) {
        return Err("A folder can't go inside itself".to_owned());
    }
    let onto_name = {
        fn name_of(list: &[Place], id: u64) -> Option<&str> {
            list.iter().find_map(|place| if place.id == id { Some(place.name.as_str()) } else { name_of(&place.children, id) })
        }
        name_of(if kind == Kind::Label { &places.labels } else { &places.folders }, id).unwrap_or_default().to_owned()
    };
    if at == Position::Into && dragged.kind == Kind::Folder {
        return Ok((Reorder::Nest { parent: Some(id) }, format!("Move {} into {onto_name}", dragged.name)));
    }
    let (parent, list) = siblings(places, kind, id).ok_or_else(|| "The place is gone".to_owned())?;
    let moved = siblings(places, dragged.kind, dragged.id).is_none_or(|(was, _)| was != parent);
    let mut ids: Vec<u64> = list.into_iter().filter(|&known| known != dragged.id).collect();
    let at_index = ids.iter().position(|&known| known == id).unwrap_or(ids.len());
    let index = if at == Position::Before { at_index } else { at_index + 1 };
    ids.insert(index.min(ids.len()), dragged.id);
    let side = if at == Position::Before { "above" } else { "below" };
    Ok((Reorder::Order { parent, ids, moved }, format!("Put {} {side} {onto_name}", dragged.name)))
}

// Calendar and Contacts (`docs/design/drag-and-drop.md`, sections 4 to 7): what a drop of contacts, an event or files
// means, decided here for both platforms. Nothing moves between two Proton accounts: contacts and events dropped on
// another account are copied (Finder's rule across volumes), a move (Shift, or ⌘ on the Mac) refused.

/// The reason contacts dropped on another account with Move held are refused.
pub const CARDS_ACROSS: &str = "Proton can't move contacts between accounts";
/// The reason an event dropped on another account with Move held is refused.
pub const EVENTS_ACROSS: &str = "Proton can't move events between accounts";
/// The reason a group of a free plan takes no contact.
pub const GROUPS_NEED_PLAN: &str = "Contact groups need a paid Proton plan";
/// The reason an event with people invited goes to no other account.
pub const SECOND_ORGANISER: &str = "An event with attendees cannot go to another account: it would have a second organiser";

/// What dropping contacts or an event does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    /// Moved within its account (an event onto another calendar of it).
    Move,
    /// Copied within its account (an event with Copy held).
    Copy,
    /// Copied as new in another account: the original stays, as a copy does across containers.
    CopyAcross,
    /// Joins a group of its own account, keeping its other groups.
    Join,
}

/// What a drop does, with its words (the drag's icon and the tooltip), or why it is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Do(Carry, String),
    Refused(String),
}

/// Where the contacts dragged are from, against the account they are dropped on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Every one is of that account.
    Same,
    /// Every one is of another account.
    Other,
    /// From more than one account.
    Mixed,
}

/// The account's heading or group in Contacts' sidebar a drag is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardsOnto {
    /// The account as named in the sidebar ("Work").
    pub account: String,
    /// A group of it: its name, and whether the plan allows groups.
    pub group: Option<(String, bool)>,
}

/// "1 contact", "3 contacts".
pub fn cards_words(count: usize) -> String {
    if count == 1 { "1 contact".to_owned() } else { format!("{count} contacts") }
}

/// What `count` contacts from `origin` do dropped on `onto` with `modifier` held. Onto another account they are copied
/// as new contacts there, joining the group when a group is the target; never moved. Onto a group of their own account
/// they join it.
pub fn cards_onto(count: usize, origin: Origin, onto: &CardsOnto, modifier: Modifier) -> Outcome {
    let refused = |why: &str| Outcome::Refused(why.to_owned());
    if count == 0 {
        return refused("Nothing to copy");
    }
    if origin == Origin::Mixed {
        return refused("The contacts are from more than one account");
    }
    if let Some((_, false)) = onto.group {
        return refused(GROUPS_NEED_PLAN);
    }
    match (origin, &onto.group) {
        (Origin::Same, None) => Outcome::Refused(format!("{} already in {}", if count == 1 { "It is" } else { "They are" }, onto.account)),
        (Origin::Same, Some((group, _))) => Outcome::Do(Carry::Join, format!("Add to {group}")),
        (_, _) if modifier == Modifier::Move => refused(CARDS_ACROSS),
        (_, None) => Outcome::Do(Carry::CopyAcross, format!("Copy {} to {}", cards_words(count), onto.account)),
        (_, Some((group, _))) => Outcome::Do(Carry::CopyAcross, format!("Copy {} to {} and add to {group}", cards_words(count), onto.account)),
    }
}

/// What a copy of contacts says once made: "Copied 3 contacts to Work", "Copied Anna Berg to Work and added to Friends".
pub fn cards_copied_words(count: usize, first: &str, account: &str, group: Option<&str>) -> String {
    let who = if count == 1 && !first.trim().is_empty() { first.trim().to_owned() } else { cards_words(count) };
    match group {
        Some(group) => format!("Copied {who} to {account} and added to {group}"),
        None => format!("Copied {who} to {account}"),
    }
}

/// The event dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventDragged {
    pub title: String,
    /// It invites people, or is an invitation: it would have a second organiser in another account.
    pub with_people: bool,
    /// Why it cannot be changed (only the organiser changes it, a calendar it may not write), when it cannot.
    pub unchangeable: Option<String>,
    /// It is the person's own copy of an invitation still standing, in a calendar they can write to
    /// (`calendar_edits::owns_copy`): which calendar it is in is theirs to change, though nothing else of it is.
    pub own_copy: bool,
}

/// The calendar an event is dropped on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarOnto {
    pub name: String,
    /// The account's name when it is not the event's own.
    pub other_account: Option<String>,
    pub writable: bool,
    /// The event is in it already.
    pub holds_it: bool,
}

/// What an event dropped on a calendar does with `modifier` held: moved there within its account (Copy held: copied),
/// copied as new into another account, never moved (Move held is refused); a read-only calendar takes none, nor does
/// an event with people invited go to another account. An invitation's own copy moves between the account's calendars
/// though only the organiser changes the rest of it.
pub fn event_onto(event: &EventDragged, onto: &CalendarOnto, modifier: Modifier) -> Outcome {
    let title = format!("\u{201c}{}\u{201d}", event.title);
    if onto.holds_it {
        return Outcome::Refused("The event is in this calendar".to_owned());
    }
    if !onto.writable {
        return Outcome::Refused(format!("\u{201c}{}\u{201d} is read-only", onto.name));
    }
    match &onto.other_account {
        Some(_) if event.with_people => Outcome::Refused(SECOND_ORGANISER.to_owned()),
        Some(_) if modifier == Modifier::Move => Outcome::Refused(EVENTS_ACROSS.to_owned()),
        Some(account) => Outcome::Do(Carry::CopyAcross, format!("Copy {title} to {} ({account})", onto.name)),
        None if modifier == Modifier::Copy => Outcome::Do(Carry::Copy, format!("Copy {title} to {}", onto.name)),
        None => match &event.unchangeable {
            Some(why) if !event.own_copy => Outcome::Refused(why.clone()),
            _ => Outcome::Do(Carry::Move, format!("Move {title} to {}", onto.name)),
        },
    }
}

/// What an event dropped on a calendar says once made.
pub fn event_done_words(carry: Carry, title: &str, calendar: &str, account: Option<&str>) -> String {
    let into = match account {
        Some(account) => format!("{calendar} ({account})"),
        None => calendar.to_owned(),
    };
    match carry {
        Carry::Move => format!("Moved \u{201c}{title}\u{201d} to {into}"),
        _ => format!("Copied \u{201c}{title}\u{201d} to {into}"),
    }
}

/// What the composer says while an event hovers over it, and once it is dropped: its details join the text and its
/// `.ics` is attached.
pub const EVENT_ATTACH_WORDS: &str = "Add its details and attach its .ics";
pub const EVENT_ATTACHED_WORDS: &str = "Event details added and its .ics attached";

/// What a drop of files on the Calendar window (the grid or a calendar's row) does: only `.ics` files, imported (the
/// count asked first); Proton's events carry no attachments.
pub fn files_on_calendar(names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        Err("Nothing to import".to_owned())
    } else if names.iter().any(|name| ends_with(name, &[".ics"])) {
        Ok(())
    } else {
        Err("Proton's events carry no attachments: only .ics files can be dropped here".to_owned())
    }
}

/// What `.ics` files hovering over Calendar say they do: "Import 2 calendar files".
pub fn calendar_files_words(names: &[String]) -> String {
    let count = names.iter().filter(|name| ends_with(name, &[".ics"])).count();
    format!("Import {count} calendar {}", if count == 1 { "file" } else { "files" })
}

/// What `.vcf` files hovering over Contacts' list say they do: "Import 3 contact files".
pub fn contacts_files_words(names: &[String]) -> String {
    let count = names.iter().filter(|name| ends_with(name, &[".vcf"])).count();
    format!("Import {count} contact {}", if count == 1 { "file" } else { "files" })
}

/// What a drop of files on Contacts' list or a group does: `.vcf` files, imported into the account asked (a group's
/// own, and added to it, when it is one; a free plan has none); a picture or a key belongs on a card.
pub fn files_on_contacts(names: &[String], group_plan: Option<bool>) -> Result<(), String> {
    if names.is_empty() {
        return Err("Nothing to import".to_owned());
    }
    if !names.iter().any(|name| ends_with(name, &[".vcf"])) {
        let picture = names.iter().any(|name| ends_with(name, PICTURES));
        let key = names.iter().any(|name| ends_with(name, KEYS));
        return Err(if picture {
            "Only .vcf files make contacts: drop a picture on a contact's card for its photo".to_owned()
        } else if key {
            "Only .vcf files make contacts: drop a key on a contact's address to pin it".to_owned()
        } else {
            "Only .vcf files make contacts".to_owned()
        });
    }
    if group_plan == Some(false) {
        return Err(GROUPS_NEED_PLAN.to_owned());
    }
    Ok(())
}

const PICTURES: &[&str] = &[".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".tif", ".tiff", ".heic", ".avif"];
const KEYS: &[&str] = &[".asc", ".gpg", ".pgp", ".key"];

fn ends_with(name: &str, endings: &[&str]) -> bool {
    let name = name.to_lowercase();
    endings.iter().any(|ending| name.ends_with(ending))
}

/// What a drop of files on a contact's card does: a picture is its photo, a key (`.asc`) is pinned from the card's
/// Encryption section.
pub fn files_on_card(names: &[String]) -> Result<(), String> {
    if names.iter().any(|name| ends_with(name, PICTURES) || ends_with(name, KEYS)) {
        Ok(())
    } else {
        Err("Drop a picture here for its photo, or a key (.asc) on an address in Encryption".to_owned())
    }
}

/// Whether a file is a picture by its name, which is all a drag over a window can tell before it is dropped: on a
/// contact's card it is the photo.
pub fn is_picture(name: &str) -> bool {
    ends_with(name, PICTURES)
}

// ---- out to other apps (section 8) ----

/// An event's `.ics` dragged out: "Design review.ics", its title with what a file name cannot hold taken out.
pub fn event_file_name(title: &str) -> String {
    let clean: String = title.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim().trim_start_matches('.');
    let clean: String = clean.chars().take(120).collect();
    format!("{}.ics", if clean.is_empty() { "Event" } else { clean.as_str() })
}

/// Why an expiring message does not drag out of Cera (section 8, limit 3): a copy would outlive it.
pub const EXPIRES_NOT_OUT: &str = "An expiring message is not copied out: use Save as File…";
/// Why a draft does not drag out: it is not a message yet.
pub const DRAFTS_NOT_OUT: &str = "A draft is not a message yet: it does not drag out";

// ---- onto Calendar's grid (section 4) ----

/// Where on Calendar's grid a drop lands: a minute of the hours, in the person's zone as the grid's minutes are, or a
/// day (the all-day row, a Month cell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridAt {
    Time(cera_calendar::layout::Minutes),
    Day(jiff::civil::Date),
}

/// The time an event made by dropping people at `at` takes: in the hours, an hour from the half hour under the
/// pointer; on a day (the all-day row, Month), that day, all day, as a double click there makes. `zone` is the
/// person's, in which the grid's minutes are.
pub fn dropped_when(at: GridAt, zone: &jiff::tz::TimeZone) -> Option<cera_calendar::recurrence::When> {
    match at {
        GridAt::Time(minute) => {
            let start = minute.div_euclid(30) * 30;
            cera_calendar::editing::timed(start, start + cera_calendar::editing::DEFAULT_LENGTH, zone).ok()
        }
        GridAt::Day(day) => Some(cera_calendar::recurrence::When::AllDay { first: day, last: day }),
    }
}

/// Whom an event made by dropping people invites, as its ghost says it: "With Anna Berg", "With Anna Berg and 2
/// others"; a person with no name by their address.
pub fn with_whom(people: &[(String, String)]) -> String {
    let first = people.first().map(|(name, address)| if name.trim().is_empty() { address.as_str() } else { name.as_str() }).unwrap_or_default();
    match people.len() {
        0 | 1 => format!("With {first}"),
        2 => format!("With {first} and 1 other"),
        count => format!("With {first} and {} others", count - 1),
    }
}

/// What the grid says while Cera's items other than contacts hover over it: only contacts are invited there (a
/// message's event is New Event from Message…, an `.ics` is imported).
pub const GRID_TAKES_CONTACTS: &str = "Only contacts can be dropped here, to invite them";
/// What a contact with no address says where it would be invited or written to.
pub fn no_address(name: &str) -> String {
    if name.trim().is_empty() { "This contact has no email address".to_owned() } else { format!("{} has no email address", name.trim()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::Limits;

    /// An event's file is named by its title, with what a file name cannot hold taken out; a picture is known by its
    /// name.
    #[test]
    fn an_events_file_is_named_by_its_title() {
        assert_eq!(event_file_name("Design review"), "Design review.ics");
        assert_eq!(event_file_name("a/b\\c"), "a b c.ics");
        assert_eq!(event_file_name("  ..hidden"), "hidden.ics");
        assert_eq!(event_file_name(""), "Event.ics");
        assert!(is_picture("/tmp/a.PNG") && is_picture("b.heic"));
        assert!(!is_picture("a.vcf"));
    }

    /// A drop in the hours makes an hour from the half hour under the pointer, in the person's zone; a drop on a day
    /// (the all-day row, Month) that day, all day; the ghost says whom.
    #[test]
    fn a_drop_on_the_grid_takes_the_half_hour_under_it_or_the_day() {
        use cera_calendar::recurrence::When;
        let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let day = jiff::civil::date(2027, 1, 29);
        let at = |hour: i64, minute: i64| cera_calendar::view::start_of(day) + hour * 60 + minute;
        for (minute, start) in [(0, 0), (14, 0), (29, 0), (30, 30), (59, 30)] {
            let Some(When::Timed { start: from, end }) = dropped_when(GridAt::Time(at(14, minute)), &zone) else { panic!("a timed hour") };
            assert_eq!((from.hour(), from.minute()), (14, start));
            assert_eq!(end.duration_since(&from).as_mins(), 60);
            assert_eq!(from.time_zone(), &zone);
        }
        assert_eq!(dropped_when(GridAt::Day(day), &zone), Some(When::AllDay { first: day, last: day }));
        let people = vec![
            ("Anna Berg".to_owned(), "anna@example.com".to_owned()),
            (String::new(), "bob@example.com".to_owned()),
            ("Carl".to_owned(), "carl@example.com".to_owned()),
        ];
        assert_eq!(with_whom(&people[..1]), "With Anna Berg");
        assert_eq!(with_whom(&people[1..2]), "With bob@example.com");
        assert_eq!(with_whom(&people[..2]), "With Anna Berg and 1 other");
        assert_eq!(with_whom(&people), "With Anna Berg and 2 others");
        assert_eq!(no_address("Anna "), "Anna has no email address");
    }

    fn place(id: u64, kind: Kind, name: &str) -> Place {
        Place { id, name: name.into(), kind, color: None, count: 0, children: Vec::new() }
    }

    fn account(base: u64) -> Places {
        let mut work = place(base + 20, Kind::Folder, "Work");
        work.children.push(place(base + 21, Kind::Folder, "Clients"));
        Places {
            system: vec![
                place(base + 1, Kind::Inbox, "Inbox"),
                place(base + 2, Kind::Sent, "Sent"),
                place(base + 3, Kind::Archive, "Archive"),
                place(base + 5, Kind::Trash, "Trash"),
                place(base + 6, Kind::Starred, "Starred"),
                place(base + 7, Kind::Snoozed, "Snoozed"),
            ],
            folders: vec![work, place(base + 22, Kind::Folder, "Receipts")],
            labels: vec![place(base + 30, Kind::Label, "Travel"), place(base + 31, Kind::Label, "Later")],
            limits: Limits::default(),
            folder_colours: Default::default(),
        }
    }

    fn from(account: usize, shown_in: u64, count: usize) -> Dragged {
        Dragged {
            touched: vec![Touched { account, shown_in, threads: true }],
            counts: vec![count],
            threads: true,
            ..Dragged::default()
        }
    }

    fn onto(kind: Kind, name: &str, each: Vec<(usize, u64)>) -> Onto {
        Onto { kind, name: name.into(), merged: each.len() > 1, each }
    }

    fn names() -> Vec<String> {
        vec!["Work".into(), "Personal".into()]
    }

    #[test]
    fn a_folder_moves_and_refuses_a_copy_or_another_accounts_mail() {
        let (jane, john) = (account(0), account(100));
        let accounts = [&jane, &john];
        let receipts = onto(Kind::Folder, "Receipts", vec![(0, 22)]);
        let dragged = from(0, 1, 3);
        let Answer::Drop(drop) = answer(&dragged, &receipts, Modifier::Plain, &accounts, &names()) else { panic!("a move") };
        assert_eq!(drop.does, Does::Move { each: vec![(0, 22)] });
        assert_eq!(drop.words, "Move to Receipts");
        assert_eq!(done_words(&drop, 3, true), "3 conversations moved to Receipts");
        assert_eq!(answer(&dragged, &receipts, Modifier::Copy, &accounts, &names()), Answer::Refused(ONE_FOLDER.into()));
        assert_eq!(answer(&dragged, &receipts, Modifier::Move, &accounts, &names()), Answer::Drop(drop.clone()), "Shift is the move it is");
        assert_eq!(answer(&from(1, 101, 2), &receipts, Modifier::Plain, &accounts, &names()), Answer::Refused(ACROSS_ACCOUNTS.into()));
        let mixed = Dragged {
            touched: vec![Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }],
            counts: vec![3, 2],
            threads: true,
            ..Dragged::default()
        };
        assert_eq!(
            answer(&mixed, &receipts, Modifier::Plain, &accounts, &names()),
            Answer::Refused("2 of 5 conversations are in Personal".into()),
            "never moved in part"
        );
        assert_eq!(answer(&from(0, 22, 1), &receipts, Modifier::Plain, &accounts, &names()), Answer::Refused("Already in Receipts".into()));
        assert_eq!(answer(&dragged, &receipts, Modifier::Ask, &accounts, &names()), Answer::Ask(vec![drop]));
    }

    #[test]
    fn a_merged_place_sends_each_account_to_its_own() {
        let (jane, john) = (account(0), account(100));
        let mixed = Dragged {
            touched: vec![Touched { account: 0, shown_in: 1, threads: true }, Touched { account: 1, shown_in: 101, threads: true }],
            counts: vec![1, 1],
            threads: true,
            ..Dragged::default()
        };
        let archive = onto(Kind::Archive, "Archive", vec![(0, 3), (1, 103)]);
        let Answer::Drop(drop) = answer(&mixed, &archive, Modifier::Plain, &[&jane, &john], &names()) else { panic!("a move") };
        assert_eq!(drop.does, Does::Move { each: vec![(0, 3), (1, 103)] });
        let inbox = onto(Kind::Inbox, "Inbox", vec![(0, 1), (1, 101)]);
        assert_eq!(answer(&mixed, &inbox, Modifier::Plain, &[&jane, &john], &names()), Answer::Refused("Already in Inbox".into()));
        let jane_only = from(0, 1, 1);
        let Answer::Drop(drop) = answer(&jane_only, &archive, Modifier::Plain, &[&jane, &john], &names()) else { panic!("a move") };
        assert_eq!(drop.does, Does::Move { each: vec![(0, 3)] }, "only the accounts dragged from");
    }

    #[test]
    fn a_label_adds_and_with_move_takes_the_shown_one_off() {
        let jane = account(0);
        let travel = onto(Kind::Label, "Travel", vec![(0, 30)]);
        let in_later = from(0, 31, 2);
        let Answer::Drop(drop) = answer(&in_later, &travel, Modifier::Plain, &[&jane], &names()) else { panic!("labelled") };
        assert_eq!(drop.does, Does::Label { add: vec![(0, 30)], remove: vec![] }, "adds, keeping the others");
        assert_eq!(done_words(&drop, 2, true), "2 conversations labelled Travel");
        let Answer::Drop(moved) = answer(&in_later, &travel, Modifier::Move, &[&jane], &names()) else { panic!("moved") };
        assert_eq!(moved.does, Does::Label { add: vec![(0, 30)], remove: vec![(0, 31)] });
        assert_eq!(moved.words, "Move from Later to Travel");
        let Answer::Ask(asked) = answer(&in_later, &travel, Modifier::Ask, &[&jane], &names()) else { panic!("asked") };
        assert_eq!(asked.iter().map(|drop| drop.words.as_str()).collect::<Vec<_>>(), ["Label As Travel", "Move from Later to Travel"]);
        let Answer::Drop(plain) = answer(&from(0, 1, 1), &travel, Modifier::Move, &[&jane], &names()) else { panic!("labelled") };
        assert_eq!(plain.words, "Label As Travel", "no label shown: Move adds");
        let labelled = Dragged { labelled: vec!["travel".into()], ..from(0, 1, 1) };
        assert_eq!(answer(&labelled, &travel, Modifier::Plain, &[&jane], &names()), Answer::Refused("Already labelled Travel".into()));
    }

    #[test]
    fn some_places_take_no_mail_and_say_why() {
        let jane = account(0);
        let dragged = from(0, 1, 1);
        let refused = |kind, name: &str| answer(&dragged, &onto(kind, name, vec![(0, 99)]), Modifier::Plain, &[&jane], &names());
        assert_eq!(refused(Kind::Snoozed, "Snoozed"), Answer::Refused("A snooze needs a time: use Snooze…".into()));
        assert_eq!(refused(Kind::Sent, "Sent"), Answer::Refused("Mail can't be moved to Sent".into()));
        let Answer::Drop(star) = refused(Kind::Starred, "Starred") else { panic!("starred") };
        assert_eq!(star.does, Does::Star);
        let starred = Dragged { starred: true, ..from(0, 1, 1) };
        assert_eq!(answer(&starred, &onto(Kind::Starred, "Starred", vec![(0, 6)]), Modifier::Plain, &[&jane], &names()), Answer::Refused("Already starred".into()));
        let draft = Dragged { drafts: true, ..from(0, 1, 1) };
        assert_eq!(answer(&draft, &onto(Kind::Folder, "Receipts", vec![(0, 22)]), Modifier::Plain, &[&jane], &names()), Answer::Refused("A draft goes only to Trash".into()));
        assert!(matches!(answer(&draft, &onto(Kind::Trash, "Trash", vec![(0, 5)]), Modifier::Plain, &[&jane], &names()), Answer::Drop(_)));
        let sent = Dragged { touched: vec![Touched { account: 0, shown_in: 2, threads: false }], threads: false, ..from(0, 2, 1) };
        assert_eq!(answer(&sent, &onto(Kind::Inbox, "Inbox", vec![(0, 1)]), Modifier::Plain, &[&jane], &names()), Answer::Refused("Sent messages can't go to Inbox".into()));
    }

    #[test]
    fn folders_nest_and_reorder_within_their_account_and_kind() {
        let jane = account(0);
        let receipts = DraggedPlace { account: 0, id: 22, kind: Kind::Folder, name: "Receipts".into() };
        assert_eq!(reorder(&receipts, 0, Some((Kind::Folder, 20)), Position::Into, &jane), Ok((Reorder::Nest { parent: Some(20) }, "Move Receipts into Work".into())));
        assert_eq!(
            reorder(&receipts, 0, Some((Kind::Folder, 20)), Position::Before, &jane),
            Ok((Reorder::Order { parent: None, ids: vec![22, 20], moved: false }, "Put Receipts above Work".into()))
        );
        assert_eq!(
            reorder(&receipts, 0, Some((Kind::Folder, 21)), Position::After, &jane),
            Ok((Reorder::Order { parent: Some(20), ids: vec![21, 22], moved: true }, "Put Receipts below Clients".into())),
            "beside a subfolder: into its parent"
        );
        let work = DraggedPlace { account: 0, id: 20, kind: Kind::Folder, name: "Work".into() };
        assert_eq!(reorder(&work, 0, Some((Kind::Folder, 21)), Position::Into, &jane), Err("A folder can't go inside itself".into()));
        assert_eq!(reorder(&work, 1, Some((Kind::Folder, 121)), Position::Into, &jane), Err("Proton can't move folders between accounts".into()));
        assert_eq!(reorder(&work, 0, Some((Kind::Trash, 5)), Position::Into, &jane), Err("Use Delete… to delete it".into()));
        assert_eq!(reorder(&work, 0, Some((Kind::Label, 30)), Position::Before, &jane), Err("A folder stays among the folders".into()));
        let clients = DraggedPlace { account: 0, id: 21, kind: Kind::Folder, name: "Clients".into() };
        assert_eq!(
            reorder(&clients, 0, None, Position::Into, &jane),
            Ok((Reorder::Order { parent: None, ids: vec![20, 22, 21], moved: true }, "Move Clients to the top".into()))
        );
        let later = DraggedPlace { account: 0, id: 31, kind: Kind::Label, name: "Later".into() };
        assert_eq!(
            reorder(&later, 0, Some((Kind::Label, 30)), Position::Before, &jane),
            Ok((Reorder::Order { parent: None, ids: vec![31, 30], moved: false }, "Put Later above Travel".into()))
        );
    }

    #[test]
    fn a_composer_says_how_the_messages_are_attached() {
        assert_eq!(attach_words(1, false), "Attach as a file");
        assert_eq!(attach_words(1, true), "Attach its messages as files");
        assert_eq!(attach_words(3, false), "Attach 3 messages as files");
        assert_eq!(attach_words(2, true), "Attach the messages of 2 conversations as files");
        assert_eq!(attached_words(1), "Message attached");
        assert_eq!(attached_words(3), "3 messages attached");
    }

    #[test]
    fn every_place_answers_each_modifier_for_one_and_two_accounts() {
        let (jane, john) = (account(0), account(100));
        let accounts = [&jane, &john];
        let names = names();
        let single = from(0, 20, 2);
        let mixed = Dragged {
            touched: vec![
                Touched { account: 0, shown_in: 20, threads: true },
                Touched { account: 1, shown_in: 120, threads: true },
            ],
            counts: vec![2, 1],
            threads: true,
            ..Dragged::default()
        };
        let targets = [
            (Kind::Folder, "Receipts", 22),
            (Kind::Label, "Travel", 30),
            (Kind::Starred, "Starred", 6),
            (Kind::Inbox, "Inbox", 1),
            (Kind::Archive, "Archive", 3),
            (Kind::Spam, "Spam", 4),
            (Kind::Trash, "Trash", 5),
            (Kind::Drafts, "Drafts", 8),
            (Kind::Sent, "Sent", 2),
            (Kind::Snoozed, "Snoozed", 7),
            (Kind::Scheduled, "Scheduled", 9),
            (Kind::Outbox, "Outbox", 10),
            (Kind::AllMail, "All Mail", 11),
            (Kind::OtherSystem, "Other System", 12),
        ];
        for (kind, name, id) in targets {
            let refusal = match kind {
                Kind::Drafts | Kind::Sent | Kind::Scheduled | Kind::Outbox | Kind::AllMail | Kind::OtherSystem => {
                    Some(format!("Mail can't be moved to {name}"))
                }
                Kind::Snoozed => Some("A snooze needs a time: use Snooze…".to_owned()),
                _ => None,
            };
            for (dragged, each) in [(&single, vec![(0, id)]), (&mixed, vec![(0, id), (1, id + 100)])] {
                let target = onto(kind, name, each.clone());
                for modifier in [Modifier::Plain, Modifier::Copy, Modifier::Move, Modifier::Ask] {
                    let expected = if let Some(why) = &refusal {
                        Answer::Refused(why.clone())
                    } else if modifier == Modifier::Copy
                        && matches!(kind, Kind::Folder | Kind::Inbox | Kind::Archive | Kind::Spam | Kind::Trash)
                    {
                        Answer::Refused(ONE_FOLDER.into())
                    } else {
                        let does = match kind {
                            Kind::Folder | Kind::Inbox | Kind::Archive | Kind::Spam | Kind::Trash => {
                                Does::Move { each: each.clone() }
                            }
                            Kind::Label => Does::Label { add: each.clone(), remove: Vec::new() },
                            Kind::Starred => Does::Star,
                            _ => unreachable!(),
                        };
                        let words = match kind {
                            Kind::Label => format!("Label As {name}"),
                            Kind::Starred => "Star".to_owned(),
                            _ => format!("Move to {name}"),
                        };
                        let drop = Drop { does, words, name: name.to_owned() };
                        if modifier == Modifier::Ask { Answer::Ask(vec![drop]) } else { Answer::Drop(drop) }
                    };
                    assert_eq!(
                        answer(dragged, &target, modifier, &accounts, &names),
                        expected,
                        "{name} with {modifier:?}, {} account(s)",
                        each.len()
                    );
                }
            }
        }
    }

    #[test]
    fn a_per_account_place_refuses_mixed_rows_and_another_account() {
        let (jane, john) = (account(0), account(100));
        let accounts = [&jane, &john];
        let names = names();
        let mixed = Dragged {
            touched: vec![
                Touched { account: 0, shown_in: 20, threads: false },
                Touched { account: 1, shown_in: 120, threads: false },
            ],
            counts: vec![2, 1],
            threads: false,
            ..Dragged::default()
        };
        let jane_receipts = onto(Kind::Folder, "Receipts", vec![(0, 22)]);
        let john_receipts = onto(Kind::Folder, "Receipts", vec![(1, 122)]);
        for modifier in [Modifier::Plain, Modifier::Copy, Modifier::Move, Modifier::Ask] {
            assert_eq!(
                answer(&mixed, &jane_receipts, modifier, &accounts, &names),
                Answer::Refused("1 of 3 messages is in Personal".into())
            );
            assert_eq!(
                answer(&mixed, &john_receipts, modifier, &accounts, &names),
                Answer::Refused("2 of 3 messages are in Work".into())
            );
            assert_eq!(
                answer(&from(0, 20, 1), &john_receipts, modifier, &accounts, &names),
                Answer::Refused(ACROSS_ACCOUNTS.into())
            );
        }
    }

    #[test]
    fn empty_and_incomplete_targets_are_refused() {
        let (jane, john) = (account(0), account(100));
        let accounts = [&jane, &john];
        let names = names();
        let receipts = onto(Kind::Folder, "Receipts", vec![(0, 22)]);
        assert_eq!(
            answer(&Dragged::default(), &receipts, Modifier::Plain, &accounts, &names),
            Answer::Refused("Nothing to move".into())
        );
        let empty = Onto { kind: Kind::Folder, name: "Nowhere".into(), each: Vec::new(), merged: false };
        assert_eq!(
            answer(&from(0, 20, 1), &empty, Modifier::Plain, &accounts, &names),
            Answer::Refused("Nothing can be dropped here".into())
        );
        let mixed = Dragged {
            touched: vec![
                Touched { account: 0, shown_in: 20, threads: true },
                Touched { account: 1, shown_in: 120, threads: true },
            ],
            counts: vec![1, 1],
            threads: true,
            ..Dragged::default()
        };
        let incomplete = Onto { kind: Kind::Archive, name: "Archive".into(), each: vec![(0, 3)], merged: true };
        assert_eq!(
            answer(&mixed, &incomplete, Modifier::Plain, &accounts, &names),
            Answer::Refused("Not every account has Archive".into())
        );
    }

    #[test]
    fn a_drop_on_the_current_folder_is_refused() {
        let jane = account(0);
        let accounts = [&jane];
        let names = names();
        let targets = [
            (Kind::Folder, "Receipts", 22),
            (Kind::Inbox, "Inbox", 1),
            (Kind::Archive, "Archive", 3),
            (Kind::Spam, "Spam", 4),
            (Kind::Trash, "Trash", 5),
        ];
        for (kind, name, id) in targets {
            let dragged = from(0, id, 1);
            let target = onto(kind, name, vec![(0, id)]);
            for modifier in [Modifier::Plain, Modifier::Move, Modifier::Ask] {
                assert_eq!(
                    answer(&dragged, &target, modifier, &accounts, &names),
                    Answer::Refused(format!("Already in {name}"))
                );
            }
            assert_eq!(answer(&dragged, &target, Modifier::Copy, &accounts, &names), Answer::Refused(ONE_FOLDER.into()));
        }
    }

    #[test]
    fn a_label_copy_from_a_label_view_keeps_the_shown_label() {
        let jane = account(0);
        let travel = onto(Kind::Label, "Travel", vec![(0, 30)]);
        let Answer::Drop(drop) = answer(&from(0, 31, 2), &travel, Modifier::Copy, &[&jane], &names()) else {
            panic!("a label copy")
        };
        assert_eq!(drop.does, Does::Label { add: vec![(0, 30)], remove: vec![] });
        assert_eq!(drop.words, "Label As Travel");
    }

    #[test]
    fn done_words_cover_counts_and_row_kinds() {
        let moved = Drop { does: Does::Move { each: vec![] }, words: String::new(), name: "Receipts".into() };
        let labelled = Drop {
            does: Does::Label { add: vec![], remove: vec![] },
            words: String::new(),
            name: "Travel".into(),
        };
        let moved_label = Drop {
            does: Does::Label { add: vec![], remove: vec![(0, 31)] },
            words: String::new(),
            name: "Travel".into(),
        };
        let starred = Drop { does: Does::Star, words: String::new(), name: "Starred".into() };
        let cases = [
            (
                0,
                false,
                "0 messages moved to Receipts",
                "0 messages labelled Travel",
                "0 messages moved to label Travel",
                "0 messages starred",
            ),
            (
                0,
                true,
                "0 conversations moved to Receipts",
                "0 conversations labelled Travel",
                "0 conversations moved to label Travel",
                "0 conversations starred",
            ),
            (
                1,
                false,
                "1 message moved to Receipts",
                "1 message labelled Travel",
                "1 message moved to label Travel",
                "1 message starred",
            ),
            (
                1,
                true,
                "1 conversation moved to Receipts",
                "1 conversation labelled Travel",
                "1 conversation moved to label Travel",
                "1 conversation starred",
            ),
            (
                2,
                false,
                "2 messages moved to Receipts",
                "2 messages labelled Travel",
                "2 messages moved to label Travel",
                "2 messages starred",
            ),
            (
                2,
                true,
                "2 conversations moved to Receipts",
                "2 conversations labelled Travel",
                "2 conversations moved to label Travel",
                "2 conversations starred",
            ),
            (
                1000,
                false,
                "1000 messages moved to Receipts",
                "1000 messages labelled Travel",
                "1000 messages moved to label Travel",
                "1000 messages starred",
            ),
            (
                1000,
                true,
                "1000 conversations moved to Receipts",
                "1000 conversations labelled Travel",
                "1000 conversations moved to label Travel",
                "1000 conversations starred",
            ),
        ];
        for (count, threads, move_words, label_words, moved_label_words, star_words) in cases {
            assert_eq!(done_words(&moved, count, threads), move_words);
            assert_eq!(done_words(&labelled, count, threads), label_words);
            assert_eq!(done_words(&moved_label, count, threads), moved_label_words);
            assert_eq!(done_words(&starred, count, threads), star_words);
        }
    }

    #[test]
    fn composer_words_cover_zero_two_and_large_counts() {
        assert_eq!(attach_words(0, false), "Attach 0 messages as files");
        assert_eq!(attach_words(0, true), "Attach the messages of 0 conversations as files");
        assert_eq!(attach_words(2, false), "Attach 2 messages as files");
        assert_eq!(attach_words(1000, false), "Attach 1000 messages as files");
        assert_eq!(attach_words(1000, true), "Attach the messages of 1000 conversations as files");
        assert_eq!(attached_words(0), "0 messages attached");
        assert_eq!(attached_words(2), "2 messages attached");
        assert_eq!(attached_words(1000), "1000 messages attached");
    }

    #[test]
    fn icon_words_handle_empty_long_and_emoji_subjects() {
        assert_eq!(icon_words("", 1), (String::from("(No Subject)"), None::<String>));
        assert_eq!(icon_words(" \t ", 2), (String::from("(No Subject)"), Some(String::from("2"))));
        let long = "x".repeat(500);
        assert_eq!(icon_words(&long, 2), (long.clone(), Some(String::from("2"))));
        assert_eq!(icon_words("  Budget 🌍 2027  ", 1), (String::from("Budget 🌍 2027"), None::<String>));
        assert_eq!(icon_words("Budget 🌍 2027", 2), (String::from("Budget 🌍 2027"), Some(String::from("2"))));
    }

    #[test]
    fn folders_reorder_up_down_to_first_and_last() {
        let mut jane = account(0);
        jane.folders.push(place(23, Kind::Folder, "Later"));
        let work = DraggedPlace { account: 0, id: 20, kind: Kind::Folder, name: "Work".into() };
        let receipts = DraggedPlace { account: 0, id: 22, kind: Kind::Folder, name: "Receipts".into() };
        let later = DraggedPlace { account: 0, id: 23, kind: Kind::Folder, name: "Later".into() };
        assert_eq!(
            reorder(&receipts, 0, Some((Kind::Folder, 20)), Position::Before, &jane),
            Ok((
                Reorder::Order { parent: None, ids: vec![22, 20, 23], moved: false },
                "Put Receipts above Work".into()
            ))
        );
        assert_eq!(
            reorder(&work, 0, Some((Kind::Folder, 22)), Position::After, &jane),
            Ok((
                Reorder::Order { parent: None, ids: vec![22, 20, 23], moved: false },
                "Put Work below Receipts".into()
            ))
        );
        assert_eq!(
            reorder(&work, 0, Some((Kind::Folder, 23)), Position::After, &jane),
            Ok((
                Reorder::Order { parent: None, ids: vec![22, 23, 20], moved: false },
                "Put Work below Later".into()
            ))
        );
        assert_eq!(
            reorder(&later, 0, Some((Kind::Folder, 20)), Position::Before, &jane),
            Ok((
                Reorder::Order { parent: None, ids: vec![23, 20, 22], moved: false },
                "Put Later above Work".into()
            ))
        );
        assert_eq!(
            reorder(&work, 0, None, Position::Into, &jane),
            Ok((
                Reorder::Order { parent: None, ids: vec![22, 23, 20], moved: false },
                "Move Work to the top".into()
            ))
        );
    }

    #[test]
    fn reorder_refuses_a_folder_onto_itself_and_its_descendant() {
        let jane = account(0);
        let work = DraggedPlace { account: 0, id: 20, kind: Kind::Folder, name: "Work".into() };
        for at in [Position::Before, Position::Into, Position::After] {
            assert_eq!(reorder(&work, 0, Some((Kind::Folder, 20)), at, &jane), Err("It is here already".into()));
        }
        let mut deep = jane;
        deep.folders[0].children[0].children.push(place(24, Kind::Folder, "Grandchild"));
        assert_eq!(
            reorder(&work, 0, Some((Kind::Folder, 24)), Position::Into, &deep),
            Err("A folder can't go inside itself".into())
        );
    }

    #[test]
    fn a_single_folder_stays_in_a_one_row_list() {
        let mut jane = account(0);
        jane.folders = vec![place(20, Kind::Folder, "Only")];
        let only = DraggedPlace { account: 0, id: 20, kind: Kind::Folder, name: "Only".into() };
        assert_eq!(
            reorder(&only, 0, None, Position::Into, &jane),
            Ok((
                Reorder::Order { parent: None, ids: vec![20], moved: false },
                "Move Only to the top".into()
            ))
        );
        assert_eq!(
            reorder(&only, 0, Some((Kind::Folder, 20)), Position::After, &jane),
            Err("It is here already".into())
        );
    }

    fn cards_target(account: &str, group: Option<(&str, bool)>) -> CardsOnto {
        CardsOnto { account: account.to_owned(), group: group.map(|(name, paid)| (name.to_owned(), paid)) }
    }

    #[test]
    fn contacts_dropped_on_another_account_are_copied_never_moved() {
        let work = cards_target("Work", None);
        assert_eq!(
            cards_onto(3, Origin::Other, &work, Modifier::Plain),
            Outcome::Do(Carry::CopyAcross, "Copy 3 contacts to Work".to_owned())
        );
        assert_eq!(cards_onto(1, Origin::Other, &work, Modifier::Copy), Outcome::Do(Carry::CopyAcross, "Copy 1 contact to Work".to_owned()));
        assert_eq!(cards_onto(2, Origin::Other, &work, Modifier::Move), Outcome::Refused(CARDS_ACROSS.to_owned()));
        assert_eq!(cards_onto(2, Origin::Same, &work, Modifier::Plain), Outcome::Refused("They are already in Work".to_owned()));
        assert_eq!(cards_onto(1, Origin::Same, &work, Modifier::Plain), Outcome::Refused("It is already in Work".to_owned()));
        assert_eq!(cards_onto(2, Origin::Mixed, &work, Modifier::Plain), Outcome::Refused("The contacts are from more than one account".to_owned()));
        assert_eq!(cards_onto(0, Origin::Other, &work, Modifier::Plain), Outcome::Refused("Nothing to copy".to_owned()));
    }

    #[test]
    fn contacts_dropped_on_a_group_join_it_or_are_copied_into_its_account() {
        let friends = cards_target("Work", Some(("Friends", true)));
        assert_eq!(cards_onto(2, Origin::Same, &friends, Modifier::Plain), Outcome::Do(Carry::Join, "Add to Friends".to_owned()));
        assert_eq!(
            cards_onto(2, Origin::Other, &friends, Modifier::Plain),
            Outcome::Do(Carry::CopyAcross, "Copy 2 contacts to Work and add to Friends".to_owned())
        );
        assert_eq!(cards_onto(2, Origin::Other, &friends, Modifier::Move), Outcome::Refused(CARDS_ACROSS.to_owned()));
        let free = cards_target("Home", Some(("Friends", false)));
        assert_eq!(cards_onto(2, Origin::Other, &free, Modifier::Plain), Outcome::Refused(GROUPS_NEED_PLAN.to_owned()));
        assert_eq!(cards_onto(2, Origin::Same, &free, Modifier::Plain), Outcome::Refused(GROUPS_NEED_PLAN.to_owned()));
        assert_eq!(cards_copied_words(1, "Anna Berg", "Work", Some("Friends")), "Copied Anna Berg to Work and added to Friends");
        assert_eq!(cards_copied_words(3, "Anna Berg", "Work", None), "Copied 3 contacts to Work");
        assert_eq!(cards_copied_words(1, " ", "Work", None), "Copied 1 contact to Work");
    }

    fn event(with_people: bool, unchangeable: Option<&str>) -> EventDragged {
        EventDragged { title: "Review".to_owned(), with_people, unchangeable: unchangeable.map(str::to_owned), own_copy: false }
    }

    fn calendar(other: Option<&str>, writable: bool, holds_it: bool) -> CalendarOnto {
        CalendarOnto { name: "Team".to_owned(), other_account: other.map(str::to_owned), writable, holds_it }
    }

    #[test]
    fn an_event_dropped_on_a_calendar_moves_within_its_account_and_is_copied_across() {
        let own = calendar(None, true, false);
        assert_eq!(event_onto(&event(true, None), &own, Modifier::Plain), Outcome::Do(Carry::Move, "Move \u{201c}Review\u{201d} to Team".to_owned()));
        assert_eq!(event_onto(&event(true, None), &own, Modifier::Copy), Outcome::Do(Carry::Copy, "Copy \u{201c}Review\u{201d} to Team".to_owned()));
        let only_organiser = event(false, Some("Only the organiser can change the time"));
        assert_eq!(event_onto(&only_organiser, &own, Modifier::Plain), Outcome::Refused("Only the organiser can change the time".to_owned()));
        assert_eq!(event_onto(&only_organiser, &own, Modifier::Copy), Outcome::Do(Carry::Copy, "Copy \u{201c}Review\u{201d} to Team".to_owned()), "a copy changes nothing");
        assert_eq!(event_onto(&event(false, None), &calendar(None, true, true), Modifier::Plain), Outcome::Refused("The event is in this calendar".to_owned()));
        assert_eq!(event_onto(&event(false, None), &calendar(None, false, false), Modifier::Plain), Outcome::Refused("\u{201c}Team\u{201d} is read-only".to_owned()));

        let other = calendar(Some("Work"), true, false);
        assert_eq!(
            event_onto(&event(false, None), &other, Modifier::Plain),
            Outcome::Do(Carry::CopyAcross, "Copy \u{201c}Review\u{201d} to Team (Work)".to_owned())
        );
        assert_eq!(event_onto(&event(false, Some("not yours")), &other, Modifier::Copy), Outcome::Do(Carry::CopyAcross, "Copy \u{201c}Review\u{201d} to Team (Work)".to_owned()));
        assert_eq!(event_onto(&event(false, None), &other, Modifier::Move), Outcome::Refused(EVENTS_ACROSS.to_owned()));
        assert_eq!(event_onto(&event(true, None), &other, Modifier::Plain), Outcome::Refused(SECOND_ORGANISER.to_owned()));
        // An invitation's own copy moves between the account's calendars (the organiser's the rest), never across accounts.
        let invitation = EventDragged { own_copy: true, ..event(true, Some("Only the organiser can change the time")) };
        assert_eq!(event_onto(&invitation, &own, Modifier::Plain), Outcome::Do(Carry::Move, "Move \u{201c}Review\u{201d} to Team".to_owned()), "the calendar is the person's to change");
        assert_eq!(event_onto(&invitation, &calendar(None, false, false), Modifier::Plain), Outcome::Refused("\u{201c}Team\u{201d} is read-only".to_owned()));
        assert_eq!(event_onto(&invitation, &calendar(None, true, true), Modifier::Plain), Outcome::Refused("The event is in this calendar".to_owned()));
        assert_eq!(event_onto(&invitation, &other, Modifier::Plain), Outcome::Refused(SECOND_ORGANISER.to_owned()));
        assert_eq!(event_done_words(Carry::CopyAcross, "Review", "Team", Some("Work")), "Copied \u{201c}Review\u{201d} to Team (Work)");
        assert_eq!(event_done_words(Carry::Move, "Review", "Team", None), "Moved \u{201c}Review\u{201d} to Team");
    }

    fn listed(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn files_dropped_on_calendar_and_contacts_say_what_they_can_be() {
        assert_eq!(calendar_files_words(&listed(&["a.ics", "b.png"])), "Import 1 calendar file");
        assert_eq!(contacts_files_words(&listed(&["a.vcf", "B.VCF", "c.png"])), "Import 2 contact files");
        assert_eq!(files_on_calendar(&listed(&["a.ics", "b.png"])), Ok(()));
        assert_eq!(files_on_calendar(&listed(&["A.ICS"])), Ok(()));
        assert!(files_on_calendar(&listed(&["b.png"])).unwrap_err().contains("no attachments"));
        assert!(files_on_calendar(&[]).is_err());
        assert_eq!(files_on_contacts(&listed(&["a.VCF"]), None), Ok(()));
        assert_eq!(files_on_contacts(&listed(&["a.vcf"]), Some(true)), Ok(()));
        assert_eq!(files_on_contacts(&listed(&["a.vcf"]), Some(false)), Err(GROUPS_NEED_PLAN.to_owned()));
        assert!(files_on_contacts(&listed(&["me.jpg"]), None).unwrap_err().contains("photo"));
        assert!(files_on_contacts(&listed(&["key.asc"]), None).unwrap_err().contains("pin"));
        assert_eq!(files_on_contacts(&listed(&["notes.txt"]), None), Err("Only .vcf files make contacts".to_owned()));
        assert_eq!(files_on_card(&listed(&["me.jpg"])), Ok(()));
        assert_eq!(files_on_card(&listed(&["key.asc"])), Ok(()));
        assert!(files_on_card(&listed(&["a.vcf"])).is_err());
    }
}
