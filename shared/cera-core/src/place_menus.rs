//! What the sidebar's rows offer and say (DESIGN.md, "The sidebar", "Context menus"), the same for GNOME's window and the
//! Mac's: which entries a row's context menu has and in what order, what Colour offers where the colour does not show,
//! the words each question and each result says, the name a new or renamed folder may have, and the folders a folder
//! may be put in. Each window draws them and asks the core to do the choice (`cera_core::remote`'s places, GNOME's
//! `place_menus.rs`); neither decides them (ROADMAP.md, M3, "Nothing in Swift decides").

use crate::commands::Platform;
use crate::places::{Kind, Place, Places};

/// One entry of a row's context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// Its words, and the command it does (`mark-all-read`, `new-folder`, `new-label`, `new-subfolder`, `rename`,
    /// `move-folder`, `delete`, `empty`, `favorite` (Pin), `unfavorite` (Unpin), `favorite-up`, `favorite-down`, `hide`, `show`).
    Act(&'static str, &'static str),
    /// The submenu of Proton's colours.
    Colour,
}

/// What a sidebar row is, for its menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// An account's section heading: no place, a place of its own to make.
    pub heading: bool,
    /// The row stands for at least one place (a heading does not).
    pub has_places: bool,
    pub kind: Option<Kind>,
    /// Whether the row is pinned, where it can be (a folder, a label, an account's own place): none where it cannot, so
    /// its menu has no Pin.
    pub favourite: Option<bool>,
    /// Where the row is among the pinned rows listed, as (its place from 0, how many are listed), when it is a pinned
    /// row's own: its menu then has Move Up and Move Down, the way to reorder without dragging.
    pub among: Option<(usize, usize)>,
    /// Whether the row is a merged place hidden under More, where it can be hidden (any but the Inbox): none where it
    /// cannot, so its menu has no Hide from Sidebar.
    pub hidden: Option<bool>,
}

/// A row's context menu as sections (DESIGN.md, "The sidebar", "Context menus"): a folder's Mark All as Read, New
/// Subfolder…, Rename…, Move to Folder…, Colour and Delete…; a label's the same without the subfolder; Spam's and
/// Trash's emptying; every other place's Mark All as Read; and a section heading's New Folder… and New Label…. A merged
/// place but the Inbox has Hide from Sidebar, and Show in Sidebar once it is under More; a folder, a label or an
/// account's own place has Pin or Unpin last, and a pinned row's own Move Up and Move Down before Unpin
/// ([`move_enabled`] says which of the two can go).
pub fn sections(target: &Target) -> Vec<Vec<Item>> {
    if !target.has_places {
        return if target.heading {
            vec![vec![Item::Act("New Folder…", "new-folder"), Item::Act("New Label…", "new-label")]]
        } else {
            Vec::new()
        };
    }
    let mut sections = vec![vec![Item::Act("Mark All as Read", "mark-all-read")]];
    match target.kind {
        Some(Kind::Folder) => {
            sections.push(vec![
                Item::Act("New Subfolder…", "new-subfolder"),
                Item::Act("Rename…", "rename"),
                Item::Act("Move to Folder…", "move-folder"),
                Item::Colour,
            ]);
            sections.push(vec![Item::Act("Delete…", "delete")]);
        }
        Some(Kind::Label) => {
            sections.push(vec![Item::Act("Rename…", "rename"), Item::Colour]);
            sections.push(vec![Item::Act("Delete…", "delete")]);
        }
        Some(Kind::Spam) => sections.push(vec![Item::Act("Empty Spam…", "empty")]),
        Some(Kind::Trash) => sections.push(vec![Item::Act("Empty Trash…", "empty")]),
        _ => {}
    }
    match target.hidden {
        Some(true) => sections.push(vec![Item::Act("Show in Sidebar", "show")]),
        Some(false) => sections.push(vec![Item::Act("Hide from Sidebar", "hide")]),
        None => {}
    }
    if target.among.is_some() {
        sections.push(vec![Item::Act("Move Up", "favorite-up"), Item::Act("Move Down", "favorite-down")]);
    }
    match target.favourite {
        Some(true) => sections.push(vec![Item::Act("Unpin", "unfavorite")]),
        Some(false) => sections.push(vec![Item::Act("Pin", "favorite")]),
        None => {}
    }
    sections
}

/// Whether Move Up (`later` false) or Move Down is on for a Favorite at `among` (`Target::among`): the first cannot go
/// up, the last cannot go down.
pub fn move_enabled(among: (usize, usize), later: bool) -> bool {
    crate::favorites::step_to(among.0, among.1, later).is_some()
}

/// A title as `platform` spells it: GNOME's family writes British English ("Colour"), the Mac Apple's US English
/// ("Color"), DESIGN.md, "Words".
pub fn spelled(platform: Platform, words: &str) -> String {
    match platform {
        Platform::Linux => words.to_owned(),
        Platform::Mac => words.replace("olour", "olor").replace("avourite", "avorite"),
    }
}

/// What a folder's or label's Colour submenu holds (DESIGN.md, "The sidebar", "Context menus"; maintainer,
/// 2026-12-31). Colour is always in a folder's menu, so an account with Proton's "Use folder colors" off
/// (`EnableFolderColor`) never leaves the person wondering why it is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ColourOffer {
    /// No Colour: a system place, a heading.
    #[default]
    None,
    /// Proton's colours, the colour shown (a label's; a folder's while folder colours are on).
    Shows,
    /// Proton's colours under a line saying the account's folder colours are off: a choice sets the colour and turns
    /// them on for the account, with Undo.
    Off,
    /// A subfolder that takes the colour of the folder at its top (named) while "Inherit color from parent folder" is
    /// on: the submenu says so, with no colours to choose.
    Inherited(String),
}

/// What `place`'s Colour offers, `root` the folder at the top it is in: a label's colour always shows; a folder's
/// while the account's folder colours are on, a subfolder's then unless it takes `root`'s.
pub fn colour_offer(places: &Places, place: &Place, root: &Place) -> ColourOffer {
    if place.kind == Kind::Label {
        ColourOffer::Shows
    } else if !places.folder_colours.shown {
        ColourOffer::Off
    } else if places.folder_colours.inherited && !std::ptr::eq(place, root) {
        ColourOffer::Inherited(root.name.clone())
    } else {
        ColourOffer::Shows
    }
}

/// The Colour submenu's line on an account with folder colours off.
pub const COLOURS_OFF: &str = "Folder colours are off in this account. Choosing one turns Use Folder Colours on.";

/// The Colour submenu's line for a subfolder taking the colour of `parent`, the folder at its top.
pub fn inherited_words(parent: &str) -> String {
    format!("Takes the colour of “{parent}”. Change it there, or turn Inherit Colour from Parent Folder off in Preferences, Folders and Labels.")
}

/// The words a result says when a colour chosen turned folder colours on for the account named `account`.
pub fn folder_colours_on_words(account: &str) -> String {
    format!("Folder colours turned on for {account}")
}

/// "1 message" or "N messages".
pub fn messages(count: u64) -> String {
    if count == 1 { "1 message".to_owned() } else { format!("{count} messages") }
}

/// What deleting a folder or label does to its `count` messages, for the question asked first. Proton keeps the
/// messages of a deleted folder in All Mail alone (seen on the lab accounts, 2026-12-27), and those of a deleted
/// label where they are.
pub fn delete_body(label: bool, count: u64) -> String {
    match (label, count) {
        (true, 0) => "No message has this label.".to_owned(),
        (true, _) => format!("The label is taken off its {}. The messages stay where they are.", messages(count)),
        (false, 0) => "The folder and the folders inside it are deleted. The folder holds no messages itself.".to_owned(),
        (false, _) => format!("The folder and the folders inside it are deleted. Its {} stay in All Mail.", messages(count)),
    }
}

/// The question Delete… asks first: its title and what it does to its messages.
pub fn delete_question(label: bool, title: &str, count: u64) -> (String, String) {
    let what = if label { "label" } else { "folder" };
    (format!("Delete the {what} “{title}”?"), delete_body(label, count))
}

/// What Empty Spam… or Empty Trash… asks first with `total` messages to delete for good (`name` Spam or Trash), or says
/// instead of asking where there are none: "Spam is already empty" (in every account, for a merged row).
pub enum EmptyAsk {
    Nothing(String),
    Ask { title: String, body: String, button: String },
}

pub fn empty_ask(name: &str, title: &str, total: u64, in_every_account: bool) -> EmptyAsk {
    if total == 0 {
        let where_ = if in_every_account { " in every account" } else { "" };
        return EmptyAsk::Nothing(format!("{title} is already empty{where_}"));
    }
    EmptyAsk::Ask {
        title: format!("Empty {name}?"),
        body: format!("{} will be deleted for good. This cannot be undone.", messages(total)),
        button: format!("Empty {name}"),
    }
}

/// What a name's dialog is made of: the heading, the line under it, the name it starts with and its button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamePrompt {
    pub heading: String,
    pub body: String,
    pub initial: String,
    pub button: String,
}

/// New Folder…, New Label… and New Subfolder…'s dialog: `inside` the folder it goes in (New Subfolder…, by the folder's
/// title), else `account` the label of the one account it is made for where several are open, or, with `every`, the
/// line saying it is made in each account.
pub fn create_prompt(label: bool, inside: Option<&str>, account: Option<&str>, every: bool) -> NamePrompt {
    let heading = match (label, inside.is_some()) {
        (true, _) => "New Label",
        (false, true) => "New Subfolder",
        _ => "New Folder",
    };
    let body = match (inside, account, every) {
        (Some(folder), _, _) => format!("Inside “{folder}”."),
        (None, Some(account), _) => format!("For {account}."),
        (None, None, true) => "Made in each of your accounts.".to_owned(),
        (None, None, false) => String::new(),
    };
    NamePrompt { heading: heading.to_owned(), body, initial: String::new(), button: "Create".to_owned() }
}

/// Rename…'s dialog for the folder or label titled `title`.
pub fn rename_prompt(label: bool, title: &str) -> NamePrompt {
    NamePrompt {
        heading: if label { "Rename Label" } else { "Rename Folder" }.to_owned(),
        body: String::new(),
        initial: title.to_owned(),
        button: "Rename".to_owned(),
    }
}

/// Mark All as Read's words once it is done: how many messages it marked, or that none were unread (`title` the place's,
/// `in_every_account` for a merged row).
pub fn marked_words(count: u64, title: &str, in_every_account: bool) -> String {
    if count == 0 {
        let where_ = if in_every_account { " in every account" } else { "" };
        format!("Nothing unread in {title}{where_}")
    } else {
        format!("{} marked as read", messages(count))
    }
}

/// The folders a folder may be put in, as the web app's parent picker words them: "No Parent Folder" first, each
/// folder after with a dot for each level ("∙ Clients"), and the index of the one it is in now.
pub fn parent_list(places: &Places, folder: Option<u64>) -> (Vec<Option<u64>>, Vec<String>, usize) {
    let choices = crate::places::parent_choices(places, folder);
    let current = folder.and_then(|folder| crate::places::parent_of(places, folder));
    let mut ids = vec![None];
    let mut words = vec!["No Parent Folder".to_owned()];
    for choice in choices {
        ids.push(Some(choice.id));
        words.push(format!("{}{}", " ∙ ".repeat(choice.level), choice.name));
    }
    let chosen = ids.iter().position(|id| *id == current).unwrap_or(0);
    (ids, words, chosen)
}

/// Move to Folder…'s dialog: its heading and the line under it.
pub fn move_prompt(title: &str) -> (String, &'static str) {
    (format!("Move “{title}”"), "Into the folder chosen, or to the top with no parent folder.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labelled(target: Target) -> Vec<Vec<&'static str>> {
        sections(&target)
            .into_iter()
            .map(|items| {
                items
                    .into_iter()
                    .map(|item| match item {
                        Item::Act(label, _) => label,
                        Item::Colour => "Colour",
                    })
                    .collect()
            })
            .collect()
    }

    fn row(kind: Kind) -> Target {
        Target { has_places: true, kind: Some(kind), ..Target::default() }
    }

    /// DESIGN.md, "The sidebar", "Context menus": each kind of row has its own, a heading's making places, Hide from
    /// Sidebar follows a merged place's, and Pin comes last where a row can be pinned.
    #[test]
    fn each_kind_of_row_has_its_menu_and_pin_comes_last_where_drawn() {
        assert_eq!(labelled(Target { heading: true, ..Target::default() }), [["New Folder…", "New Label…"]]);
        assert!(sections(&Target::default()).is_empty(), "no row, no menu");
        assert_eq!(labelled(row(Kind::Inbox)), [["Mark All as Read"]]);
        assert_eq!(labelled(row(Kind::Spam)), [vec!["Mark All as Read"], vec!["Empty Spam…"]]);
        assert_eq!(labelled(row(Kind::Trash)), [vec!["Mark All as Read"], vec!["Empty Trash…"]]);
        assert_eq!(
            labelled(row(Kind::Folder)),
            [vec!["Mark All as Read"], vec!["New Subfolder…", "Rename…", "Move to Folder…", "Colour"], vec!["Delete…"]],
            "Colour is always in a folder's menu"
        );
        assert_eq!(labelled(row(Kind::Label)), [vec!["Mark All as Read"], vec!["Rename…", "Colour"], vec!["Delete…"]]);
        let pinned = |favourite| Target { favourite: Some(favourite), ..row(Kind::Label) };
        assert_eq!(labelled(pinned(false)).last(), Some(&vec!["Pin"]));
        assert_eq!(labelled(pinned(true)).last(), Some(&vec!["Unpin"]));
        // A merged place but the Inbox can be hidden under More and shown from it again.
        let merged = |hidden| Target { hidden: Some(hidden), ..row(Kind::Sent) };
        assert_eq!(labelled(merged(false)), [vec!["Mark All as Read"], vec!["Hide from Sidebar"]]);
        assert_eq!(labelled(merged(true)), [vec!["Mark All as Read"], vec!["Show in Sidebar"]]);
        // A pinned row's own also has Move Up and Move Down, before Unpin; the first cannot go up, the last down.
        let own = |among| Target { favourite: Some(true), among: Some(among), ..row(Kind::Inbox) };
        assert_eq!(labelled(own((1, 3))), [vec!["Mark All as Read"], vec!["Move Up", "Move Down"], vec!["Unpin"]]);
        assert!(!move_enabled((0, 3), false) && move_enabled((0, 3), true));
        assert!(move_enabled((2, 3), false) && !move_enabled((2, 3), true));
        assert!(!move_enabled((0, 1), false) && !move_enabled((0, 1), true), "alone, it stays");
    }

    #[test]
    fn the_mac_spells_as_apple_does() {
        assert_eq!(spelled(Platform::Mac, "Colour"), "Color");
        assert_eq!(spelled(Platform::Mac, COLOURS_OFF), "Folder colors are off in this account. Choosing one turns Use Folder Colors on.");
        assert_eq!(spelled(Platform::Linux, "Colour"), "Colour");
    }

    fn place(id: u64, kind: Kind, name: &str, children: Vec<Place>) -> Place {
        Place { id, name: name.into(), kind, color: None, count: 0, children }
    }

    /// Colour says what a choice does where the colour does not show (maintainer, 2026-12-31).
    #[test]
    fn colour_says_what_a_choice_does_where_it_does_not_show() {
        let receipts = place(3, Kind::Folder, "Receipts", vec![place(4, Kind::Folder, "2026", Vec::new())]);
        let mut places = Places { folders: vec![receipts], ..Places::default() };
        let (top, sub) = (&places.folders[0], &places.folders[0].children[0]);
        assert_eq!((colour_offer(&places, top, top), colour_offer(&places, sub, top)), (ColourOffer::Off, ColourOffer::Off));
        places.folder_colours = crate::places::FolderColours { shown: true, inherited: false };
        let (top, sub) = (&places.folders[0], &places.folders[0].children[0]);
        assert_eq!((colour_offer(&places, top, top), colour_offer(&places, sub, top)), (ColourOffer::Shows, ColourOffer::Shows));
        places.folder_colours.inherited = true;
        let (top, sub) = (&places.folders[0], &places.folders[0].children[0]);
        assert_eq!(colour_offer(&places, sub, top), ColourOffer::Inherited("Receipts".into()));
        let label = place(9, Kind::Label, "Travel", Vec::new());
        assert_eq!(colour_offer(&places, &label, &label), ColourOffer::Shows, "a label's colour always shows");
    }

    #[test]
    fn what_is_asked_and_said_is_in_the_cores_words() {
        assert_eq!(delete_body(true, 0), "No message has this label.");
        assert_eq!(delete_body(false, 1), "The folder and the folders inside it are deleted. Its 1 message stay in All Mail.");
        assert_eq!(delete_question(false, "Receipts", 2).0, "Delete the folder “Receipts”?");
        assert!(matches!(empty_ask("Spam", "Spam", 0, true), EmptyAsk::Nothing(words) if words == "Spam is already empty in every account"));
        let EmptyAsk::Ask { title, body, button } = empty_ask("Trash", "Trash", 3, false) else { panic!("asks") };
        assert_eq!((title.as_str(), button.as_str()), ("Empty Trash?", "Empty Trash"));
        assert_eq!(body, "3 messages will be deleted for good. This cannot be undone.");
        assert_eq!(marked_words(0, "Inbox", false), "Nothing unread in Inbox");
        assert_eq!(marked_words(1, "Inbox", false), "1 message marked as read");
        assert_eq!(folder_colours_on_words("Work"), "Folder colours turned on for Work");
        let prompt = create_prompt(false, Some("Receipts"), None, false);
        assert_eq!((prompt.heading.as_str(), prompt.body.as_str(), prompt.button.as_str()), ("New Subfolder", "Inside “Receipts”.", "Create"));
        assert_eq!(create_prompt(true, None, Some("Work"), false).body, "For Work.");
        assert_eq!(create_prompt(false, None, None, true).body, "Made in each of your accounts.");
        assert_eq!(rename_prompt(true, "Travel").heading, "Rename Label");
    }

    #[test]
    fn a_folder_may_go_in_the_top_folders_and_one_level_down_but_never_in_itself() {
        let inner = place(5, Kind::Folder, "2026", Vec::new());
        let places = Places { folders: vec![place(3, Kind::Folder, "Receipts", vec![inner]), place(6, Kind::Folder, "Work", Vec::new())], ..Places::default() };
        let (ids, words, chosen) = parent_list(&places, Some(5));
        assert_eq!(ids, [None, Some(3), Some(6)]);
        assert_eq!(words, ["No Parent Folder", "Receipts", "Work"]);
        assert_eq!(chosen, 1, "the folder it is in is chosen");
        let (ids, _, chosen) = parent_list(&places, Some(3));
        assert_eq!((ids, chosen), (vec![None, Some(6)], 0), "never itself");
    }
}
