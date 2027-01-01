//! The sidebar's own arrangement (DESIGN.md, "The sidebar"): what is **pinned** (folders, labels and an account's own
//! places, below the merged places), the first nine on keys (Ctrl+1 to Ctrl+9 on GNOME, ⌘1 to ⌘9 on the Mac,
//! `docs/shortcuts.md`, "Pinned 1 to 9"), and which merged places are **hidden** under the More row at their end (any
//! but the Inbox). **A view kept on this computer, never state**: the lists are a file in Cera's own folder, and no
//! request to Proton comes of pinning, moving, hiding or showing one (ARCHITECTURE.md, "What Cera may keep itself"). The
//! rule is the core's and both windows draw it (the Mac through the Places view, GNOME in its own process from the same
//! file): which rows may be pinned or hidden, their order, which are on keys, and the one place a key names. (The module
//! and the commands keep the name "favorite", which settings files and keymaps already hold; the words the person reads
//! are Pinned, More and Less.)
//!
//! A pinned place is named by the sidebar row's key as the core makes it (`all:inbox:<account>` for one account's row
//! under a merged place, `place:<account>:<id>` for a folder or label; a place merged across accounts, `all:inbox`, is
//! always shown and is never pinned), so it follows the place and not its name. One whose place is not listed now (an
//! account signed out, a folder gone) is kept but not shown and takes no key, and comes back with its place; deleting a
//! folder or label in Cera forgets it.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file in Cera's folder that keeps them.
pub const FILE: &str = "favorites.json";

/// How many of the favorites, from the first, are on keys.
pub const KEYED: usize = 9;

/// The sidebar section's key and its words.
pub const SECTION: &str = "favorites";
/// The heading's words; it is drawn only while something is pinned, and as the drop target of a drag while none is.
pub const TITLE: &str = "Pinned";

/// What the heading says while no place is pinned (its tooltip, and the mark that it is drawn only during a drag).
pub const EMPTY_TIP: &str = "Drag a folder or a label here to pin it";

/// The More row that folds the hidden merged places: its key and kind, and its words closed and open.
pub const MORE: &str = "more";
pub const MORE_TITLE: &str = "More";
pub const LESS_TITLE: &str = "Less";

/// What the More row says: More while the hidden places are folded, Less while they show.
pub fn more_title(open: bool) -> &'static str {
    if open { LESS_TITLE } else { MORE_TITLE }
}

/// The key a favorite's row has in the sidebar: its place's, under this prefix.
pub const ROW: &str = "favorite:";

/// The pinned places, in the order they were pinned or moved to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favorites {
    #[serde(default)]
    places: Vec<String>,
    /// The merged places hidden under More (`all:<kind>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden: Vec<String>,
    /// Whether More shows them now: the window's view for as long as the app runs, kept with the rest so every window
    /// draws the same, never in the file.
    #[serde(skip)]
    more_open: bool,
}

/// Whether the sidebar row `key` can be pinned: a folder or a label (`place:<account>:<id>`) or one account's own place
/// under a merged one (`all:<kind>:<account>`); never a merged place (always shown), an account's section or a pinned
/// row itself.
pub fn can_pin(key: &str) -> bool {
    key.starts_with("place:") || key.strip_prefix("all:").is_some_and(|rest| rest.contains(':'))
}

/// Whether the sidebar row `key` can be hidden under More: a place merged across accounts (`all:<kind>`), any but the
/// Inbox.
pub fn can_hide(key: &str) -> bool {
    key.strip_prefix("all:").is_some_and(|rest| !rest.contains(':') && rest != crate::places::Kind::Inbox.slug())
}

/// The merged place a row of the merged places belongs to: its own key for the place, the place's for one account's row
/// under it (`all:inbox:<account>` is of `all:inbox`); none for any other row.
pub fn merged_of(key: &str) -> Option<String> {
    let rest = key.strip_prefix("all:")?;
    Some(format!("all:{}", rest.split(':').next().unwrap_or(rest)))
}

/// The key of a place merged across accounts (`all:inbox`), as the sidebar's rows of every window name it.
pub fn merged_key(kind: crate::places::Kind) -> String {
    format!("all:{}", kind.slug())
}

/// The key of one account's row under a merged place (`all:inbox:<user>`), the account by its user ID.
pub fn account_key(kind: crate::places::Kind, user: &str) -> String {
    format!("all:{}:{user}", kind.slug())
}

/// The key of an account's folder or label (`place:<user>:<id>`).
pub fn place_key(user: &str, id: u64) -> String {
    format!("place:{user}:{id}")
}

/// The place a favorite's row (`favorite:<place>`) stands for, or `key` itself for any other row.
pub fn place_of(key: &str) -> &str {
    key.strip_prefix(ROW).unwrap_or(key)
}

impl Favorites {
    /// The favorites kept in `folder`; none where there is no file yet.
    pub fn load(folder: &Path) -> Self {
        std::fs::read(folder.join(FILE)).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
    }

    /// Keeps them in `folder`, whole or not at all.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let beside = folder.join(format!("{FILE}.new"));
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, folder.join(FILE))
    }

    /// Whether the merged place `key` is hidden under More now (never the Inbox).
    pub fn is_hidden(&self, key: &str) -> bool {
        can_hide(key) && self.hidden.iter().any(|place| place == key)
    }

    /// Hides the merged place `key` under More; false where it is hidden already or cannot be.
    pub fn hide(&mut self, key: &str) -> bool {
        if !can_hide(key) || self.is_hidden(key) {
            return false;
        }
        self.hidden.push(key.to_owned());
        true
    }

    /// Brings the merged place `key` back (Show in Sidebar); false where it was not hidden.
    pub fn show(&mut self, key: &str) -> bool {
        let before = self.hidden.len();
        self.hidden.retain(|place| place != key);
        self.hidden.len() != before
    }

    /// Whether More shows the hidden places now.
    pub fn more_open(&self) -> bool {
        self.more_open
    }

    /// Opens More, or folds it (a click on the row, a drag hovering over it); false where it is so already.
    pub fn set_more(&mut self, open: bool) -> bool {
        std::mem::replace(&mut self.more_open, open) != open
    }

    /// The merged places `merged` (`all:<kind>` keys, in the sidebar's order) split into those shown and those hidden
    /// under More, each in that order.
    pub fn split_hidden(&self, merged: &[String]) -> (Vec<String>, Vec<String>) {
        merged.iter().cloned().partition(|key| !self.is_hidden(key))
    }

    pub fn is_pinned(&self, key: &str) -> bool {
        self.places.iter().any(|place| place == place_of(key))
    }

    /// Pins the place `key` last; false where it is pinned already or cannot be.
    pub fn pin(&mut self, key: &str) -> bool {
        let key = place_of(key);
        if !can_pin(key) || self.is_pinned(key) {
            return false;
        }
        self.places.push(key.to_owned());
        true
    }

    /// Takes the place `key` off; false where it was not pinned.
    pub fn unpin(&mut self, key: &str) -> bool {
        let key = place_of(key);
        let before = self.places.len();
        self.places.retain(|place| place != key);
        self.places.len() != before
    }

    /// Moves the place `key` to position `to` among the favorites listed (a drag in the sidebar), before the one there.
    pub fn move_to(&mut self, key: &str, to: usize, listed: &[String]) -> bool {
        let key = place_of(key);
        let Some(target) = listed.get(to).map(String::as_str) else {
            // Past the last: after it.
            let Some(from) = self.places.iter().position(|place| place == key) else { return false };
            let place = self.places.remove(from);
            self.places.push(place);
            return true;
        };
        let Some(from) = self.places.iter().position(|place| place == key) else { return false };
        let place = self.places.remove(from);
        let at = self.places.iter().position(|place| place == target).unwrap_or(self.places.len());
        self.places.insert(at, place);
        true
    }

    /// A place dragged into the favorites, or a favorite dragged within them: pins `key` if it is not pinned and puts it
    /// before the favorite at position `at` of `listed`, or last when `at` is past them. False where it cannot be pinned
    /// or changes nothing (dropped on its own place).
    pub fn place_at(&mut self, key: &str, at: usize, listed: &[String]) -> bool {
        let key = place_of(key);
        if !can_pin(key) {
            return false;
        }
        let before = self.places.clone();
        self.pin(key);
        // Its own place, or the end where it is last already: nothing moves.
        let target = listed.get(at).map(String::as_str);
        if target != Some(key) && !(target.is_none() && listed.last().map(String::as_str) == Some(key)) {
            self.move_to(key, at, listed);
        }
        self.places != before
    }

    /// Moves the favorite `key` one place earlier, or later where `later`, among the favorites `listed` (Move Up and
    /// Move Down in its row's menu): the same act as a drag one line over, so both go through [`Favorites::place_at`].
    /// False where it is not listed or is first (last) already.
    pub fn step(&mut self, key: &str, later: bool, listed: &[String]) -> bool {
        let key = place_of(key);
        let Some(index) = listed.iter().position(|place| place == key) else { return false };
        match step_to(index, listed.len(), later) {
            Some(at) => self.place_at(key, at, listed),
            None => false,
        }
    }

    /// The favorites that are listed now, in their order: `present` is every row key the sidebar has.
    pub fn listed(&self, present: &[String]) -> Vec<String> {
        self.places.iter().filter(|place| can_pin(place) && present.contains(place)).cloned().collect()
    }

    /// The place the key numbered `number` (1 to 9) names, among the favorites `listed`.
    pub fn keyed(listed: &[String], number: usize) -> Option<&str> {
        (1..=KEYED).contains(&number).then(|| listed.get(number - 1)).flatten().map(String::as_str)
    }
}

/// The position [`Favorites::place_at`] takes to move the favorite at `index` of `count` listed one place earlier, or
/// later where `later`: before the one above it, or before the one two below it (past the last, after it). None where
/// it cannot move that way (the first cannot go up, the last cannot go down): its menu item is dimmed.
pub fn step_to(index: usize, count: usize, later: bool) -> Option<usize> {
    if later { (index + 1 < count).then_some(index + 2) } else { index.checked_sub(1) }
}

/// The command a favorite's key is: `go-to-favorite-1` to `go-to-favorite-9`.
pub fn command(number: usize) -> String {
    format!("go-to-favorite-{number}")
}

/// Which favorite a command names, if it is one of the nine.
pub fn number_of(command: &str) -> Option<usize> {
    command.strip_prefix("go-to-favorite-")?.parse().ok().filter(|number| (1..=KEYED).contains(number))
}

/// The command that moves the rows selected to a favorite: `move-to-favorite-1` to `move-to-favorite-9` (⌃⌘1 to ⌃⌘9 on
/// the Mac). What it does is decided where it is run (`remote::goto::move_to_favorite`): the drop's rules
/// (`crate::drag::answer`) for the favorite's place, so a key and a drag can never differ.
pub fn move_command(number: usize) -> String {
    format!("move-to-favorite-{number}")
}

/// Which favorite a Move to Favorite command names, if it is one of the nine.
pub fn move_number_of(command: &str) -> Option<usize> {
    command.strip_prefix("move-to-favorite-")?.parse().ok().filter(|number| (1..=KEYED).contains(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|key| (*key).to_owned()).collect()
    }

    /// DESIGN.md, "The sidebar", "Pinned": folders, labels and an account's own places pin, in the order pinned; a
    /// merged place, an account's section and a pinned row's own key do not; the first nine are on keys.
    #[test]
    fn folders_labels_and_an_accounts_own_places_pin_in_order_and_nine_are_on_keys() {
        let mut favorites = Favorites::default();
        assert!(favorites.pin("all:sent:u1") && favorites.pin("place:u1:7") && favorites.pin("all:inbox:u2"));
        assert!(!favorites.pin("all:sent:u1"), "once");
        assert!(!favorites.pin("all:inbox"), "a merged place is always shown, never pinned");
        assert!(!favorites.pin("account:u1"), "a section is no place");
        assert!(!favorites.pin("next-event"), "nor is the Next event row");
        let present = keys(&["all:sent:u1", "all:inbox:u2", "place:u1:7", "all:sent"]);
        let listed = favorites.listed(&present);
        assert_eq!(listed, ["all:sent:u1", "place:u1:7", "all:inbox:u2"], "in the order pinned");
        assert_eq!(Favorites::keyed(&listed, 2), Some("place:u1:7"));
        assert_eq!(Favorites::keyed(&listed, 4), None);
        assert_eq!(Favorites::keyed(&listed, 0), None);
        assert_eq!(Favorites::keyed(&listed, 10), None, "only nine have keys");
        assert!(favorites.is_pinned("favorite:all:sent:u1"), "a pinned row's key is its place's");
        assert!(favorites.unpin("favorite:all:sent:u1") && !favorites.is_pinned("all:sent:u1"));
        assert!(!favorites.unpin("all:sent:u1"));
    }

    /// Any merged place but the Inbox can be hidden under More and shown again; the order of the rest is kept, and the
    /// More row's words follow whether it is open (which is the view's, never kept in the file).
    #[test]
    fn a_merged_place_but_the_inbox_hides_under_more_and_comes_back() {
        let mut favorites = Favorites::default();
        assert!(!can_hide("all:inbox"), "the Inbox stays");
        assert!(!can_hide("all:sent:u1") && !can_hide("place:u1:7") && !can_hide("account:u1"), "only a merged place");
        assert!(favorites.hide("all:spam") && favorites.hide("all:starred"));
        assert!(!favorites.hide("all:spam"), "once");
        assert!(!favorites.hide("all:inbox"));
        assert!(favorites.is_hidden("all:spam") && !favorites.is_hidden("all:inbox"));
        let merged = keys(&["all:inbox", "all:drafts", "all:starred", "all:spam", "all:trash"]);
        let (shown, hidden) = favorites.split_hidden(&merged);
        assert_eq!((shown, hidden), (keys(&["all:inbox", "all:drafts", "all:trash"]), keys(&["all:starred", "all:spam"])), "each in the sidebar's order");
        assert!(favorites.show("all:spam") && !favorites.show("all:spam"));
        assert_eq!(favorites.split_hidden(&merged).1, ["all:starred"]);
        assert_eq!(merged_of("all:inbox:u2").as_deref(), Some("all:inbox"));
        assert_eq!(merged_of("all:inbox").as_deref(), Some("all:inbox"));
        assert_eq!(merged_of("place:u1:7"), None);
        assert_eq!((more_title(false), more_title(true)), ("More", "Less"));
        assert!(!favorites.more_open() && favorites.set_more(true) && favorites.more_open());
        assert!(!favorites.set_more(true), "open already");
        assert!(favorites.set_more(false));
    }

    /// A place not listed now keeps its pin and takes no key; the numbers count what is shown.
    #[test]
    fn a_place_not_listed_is_kept_and_takes_no_key() {
        let mut favorites = Favorites::default();
        for key in ["place:u1:7", "all:inbox:u1", "place:u1:8"] {
            favorites.pin(key);
        }
        let listed = favorites.listed(&keys(&["all:inbox:u1", "place:u1:8"]));
        assert_eq!(Favorites::keyed(&listed, 1), Some("all:inbox:u1"), "the folder not listed does not take the first key");
        assert!(favorites.is_pinned("place:u1:7"), "it comes back with its place");
    }

    /// Dragging a place into Pinned pins it before the one it is dropped on, a pinned row dragged within them
    /// reorders, and dropping a row on itself changes nothing (docs/design/drag-and-drop.md, section 1).
    #[test]
    fn a_place_dragged_in_pins_at_the_line_and_a_pinned_row_dragged_reorders() {
        let mut favorites = Favorites::default();
        assert!(favorites.pin("all:inbox:u1") && favorites.pin("place:u1:7"));
        let listed = keys(&["all:inbox:u1", "place:u1:7"]);
        assert!(favorites.place_at("all:sent:u1", 1, &listed), "pinned between the two");
        let listed = keys(&["all:inbox:u1", "all:sent:u1", "place:u1:7"]);
        assert_eq!(favorites.listed(&listed), listed);
        assert!(!favorites.place_at("all:sent:u1", 1, &listed), "on its own place");
        assert!(!favorites.place_at("all:sent:u1", 2, &listed), "just after itself is where it is");
        let mut favorites = Favorites::default();
        favorites.pin("all:inbox:u1");
        favorites.pin("all:sent:u1");
        favorites.pin("place:u1:7");
        let listed = keys(&["all:inbox:u1", "all:sent:u1", "place:u1:7"]);
        assert!(favorites.place_at("favorite:place:u1:7", 0, &listed), "a pinned row dragged to the top");
        assert_eq!(favorites.listed(&listed), ["place:u1:7", "all:inbox:u1", "all:sent:u1"]);
        assert!(favorites.place_at("all:inbox:u1", 3, &listed), "past the last: after it");
        assert_eq!(favorites.listed(&listed), ["place:u1:7", "all:sent:u1", "all:inbox:u1"]);
        assert!(!favorites.place_at("account:u1", 0, &listed), "a section is no place");
        assert!(!favorites.place_at("all:inbox", 0, &listed), "nor is a merged place");
        assert!(!favorites.place_at("all:inbox:u1", 3, &listed), "last already");
    }

    /// Move Up and Move Down in a pinned row's menu are one place by the drag's own act, and the first and the last have
    /// nowhere to go that way.
    #[test]
    fn a_pinned_row_steps_one_place_up_or_down() {
        let mut favorites = Favorites::default();
        let all = ["all:inbox:u1", "all:sent:u1", "place:u1:7", "all:trash:u1"];
        for key in all {
            favorites.pin(key);
        }
        let listed = favorites.listed(&keys(&all));
        assert_eq!((step_to(0, 4, false), step_to(0, 4, true)), (None, Some(2)));
        assert_eq!((step_to(3, 4, false), step_to(3, 4, true)), (Some(2), None));
        assert!(favorites.step("all:sent:u1", true, &listed), "Move Down");
        assert_eq!(favorites.listed(&listed), ["all:inbox:u1", "place:u1:7", "all:sent:u1", "all:trash:u1"]);
        let listed = favorites.listed(&listed);
        assert!(favorites.step("favorite:all:trash:u1", false, &listed), "Move Up, by the pinned row's own key");
        assert_eq!(favorites.listed(&listed), ["all:inbox:u1", "place:u1:7", "all:trash:u1", "all:sent:u1"]);
        let listed = favorites.listed(&listed);
        assert!(!favorites.step("all:inbox:u1", false, &listed), "the first stays first");
        assert!(!favorites.step("all:sent:u1", true, &listed), "the last stays last");
        assert!(!favorites.step("all:spam:u1", true, &listed), "not listed");
        // Only the listed count: a pinned row whose place is not shown is stepped over as the drag steps over it.
        favorites.pin("place:u9:1");
        let listed = favorites.listed(&keys(&["all:inbox:u1", "place:u1:7", "all:trash:u1", "all:sent:u1"]));
        assert!(favorites.step("all:sent:u1", false, &listed));
        assert_eq!(favorites.listed(&listed), ["all:inbox:u1", "place:u1:7", "all:sent:u1", "all:trash:u1"]);
    }

    /// The keys of a place as every window names it.
    #[test]
    fn a_places_key_is_the_same_everywhere() {
        use crate::places::Kind;
        assert_eq!(merged_key(Kind::AllMail), "all:all-mail");
        assert_eq!(account_key(Kind::Inbox, "uA=="), "all:inbox:uA==");
        assert_eq!(place_key("uA==", 7), "place:uA==:7");
        assert!(can_pin(&account_key(Kind::Sent, "u")) && can_pin(&place_key("u", 1)));
        assert!(!can_pin(&merged_key(Kind::Sent)), "a merged place is always shown");
        assert!(can_hide(&merged_key(Kind::Sent)) && !can_hide(&merged_key(Kind::Inbox)));
    }

    #[test]
    fn a_pinned_row_moves_before_another_or_last() {
        let mut favorites = Favorites::default();
        for key in ["all:inbox:u1", "all:sent:u1", "place:u1:7"] {
            favorites.pin(key);
        }
        let listed = favorites.listed(&keys(&["all:inbox:u1", "all:sent:u1", "place:u1:7"]));
        assert!(favorites.move_to("place:u1:7", 0, &listed));
        assert_eq!(favorites.listed(&listed), ["place:u1:7", "all:inbox:u1", "all:sent:u1"]);
        let listed = favorites.listed(&listed);
        assert!(favorites.move_to("place:u1:7", 3, &listed), "past the end: last");
        assert_eq!(favorites.listed(&listed), ["all:inbox:u1", "all:sent:u1", "place:u1:7"]);
        assert!(!favorites.move_to("all:spam:u1", 0, &listed), "not pinned");
    }

    #[test]
    fn they_are_kept_on_this_computer_and_a_missing_or_broken_file_is_none() {
        let folder = std::env::temp_dir().join(format!("cera-favorites-{}", std::process::id()));
        assert_eq!(Favorites::load(&folder), Favorites::default());
        let mut favorites = Favorites::default();
        favorites.pin("all:inbox:u1");
        favorites.pin("place:u1:7");
        favorites.hide("all:spam");
        favorites.set_more(true);
        favorites.save(&folder).expect("saved");
        let loaded = Favorites::load(&folder);
        assert!(loaded.is_hidden("all:spam") && loaded.is_pinned("place:u1:7"), "pinned and hidden are kept");
        assert!(!loaded.more_open(), "whether More is open is the view's, never the file's");
        std::fs::write(folder.join(FILE), b"not json").expect("written");
        assert_eq!(Favorites::load(&folder), Favorites::default(), "a broken file is no favorites, never a failure");
        std::fs::write(folder.join(FILE), br#"{"places":["all:inbox","place:u1:7"]}"#).expect("written");
        let old = Favorites::load(&folder);
        assert!(old.is_pinned("place:u1:7") && !old.is_hidden("all:spam"), "a file from before hiding still loads");
        assert_eq!(old.listed(&keys(&["all:inbox", "place:u1:7"])), ["place:u1:7"], "a merged place pinned before is kept and not shown");
        std::fs::remove_dir_all(&folder).expect("removed");
    }

    #[test]
    fn the_nine_keys_are_commands_named_by_number() {
        assert_eq!(command(3), "go-to-favorite-3");
        assert_eq!(number_of("go-to-favorite-9"), Some(9));
        assert_eq!(number_of("go-to-favorite-10"), None);
        assert_eq!(number_of("go-to-favorite-0"), None);
        assert_eq!(move_command(4), "move-to-favorite-4");
        assert_eq!(move_number_of("move-to-favorite-9"), Some(9));
        assert_eq!(move_number_of("move-to-favorite-10"), None);
        assert_eq!(move_number_of("go-to-favorite-1"), None);
        assert_eq!(number_of("archive"), None);
    }
}
