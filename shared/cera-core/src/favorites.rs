//! Favorites (DESIGN.md, "The sidebar"): any place, folder or label pinned to the top of Mail's sidebar, the first nine on
//! keys (Ctrl+1 to Ctrl+9 on GNOME, ⌘1 to ⌘9 on the Mac, `docs/shortcuts.md`, "Favorite 1 to 9"). **A view kept on this
//! computer, never state**: the list is a file in Cera's own folder, and no request to Proton comes of pinning, moving or
//! unpinning one (ARCHITECTURE.md, "What Cera may keep itself"). The rule is the core's, which window draws them (the Mac
//! first, GNOME the same later): which rows may be pinned, their order, which are on keys, and the one place a key
//! names.
//!
//! A favorite is named by the sidebar row's key as the core makes it (`all:inbox` for a place merged across accounts,
//! `all:inbox:<account>` for one account's row under it, `place:<account>:<id>` for a folder or label), so it follows
//! the place and not its name. One whose place is not listed now (an account signed out, a folder gone) is kept but not
//! shown and takes no key, and comes back with its place; deleting a folder or label in Cera forgets it.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file in Cera's folder that keeps them.
pub const FILE: &str = "favorites.json";

/// How many of the favorites, from the first, are on keys.
pub const KEYED: usize = 9;

/// The sidebar section's key and its words.
pub const SECTION: &str = "favorites";
pub const TITLE: &str = "Favourites";

/// What the heading says while no place is pinned (its tooltip).
pub const EMPTY_TIP: &str = "Drag a place here to pin it";

/// The key a favorite's row has in the sidebar: its place's, under this prefix.
pub const ROW: &str = "favorite:";

/// The pinned places, in the order they were pinned or moved to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favorites {
    #[serde(default)]
    places: Vec<String>,
}

/// Whether the sidebar row `key` can be a favorite: a place (merged, one account's row under it, or a folder or label),
/// never an account's section or a favorite itself.
pub fn can_pin(key: &str) -> bool {
    key.starts_with("all:") || key.starts_with("place:")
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

    /// The favorites that are listed now, in their order: `present` is every row key the sidebar has.
    pub fn listed(&self, present: &[String]) -> Vec<String> {
        self.places.iter().filter(|place| present.contains(place)).cloned().collect()
    }

    /// The place the key numbered `number` (1 to 9) names, among the favorites `listed`.
    pub fn keyed(listed: &[String], number: usize) -> Option<&str> {
        (1..=KEYED).contains(&number).then(|| listed.get(number - 1)).flatten().map(String::as_str)
    }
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

    /// DESIGN.md, "The sidebar", "Favorites": places, folders and labels pin, in the order pinned; an account's section
    /// and a favorite's own row do not; the first nine are on keys.
    #[test]
    fn places_folders_and_labels_pin_in_order_and_nine_are_on_keys() {
        let mut favorites = Favorites::default();
        assert!(favorites.pin("all:inbox") && favorites.pin("place:u1:7") && favorites.pin("all:inbox:u2"));
        assert!(!favorites.pin("all:inbox"), "once");
        assert!(!favorites.pin("account:u1"), "a section is no place");
        assert!(!favorites.pin("next-event"), "nor is the Next event row");
        let present = keys(&["all:inbox", "all:inbox:u2", "place:u1:7", "all:sent"]);
        let listed = favorites.listed(&present);
        assert_eq!(listed, ["all:inbox", "place:u1:7", "all:inbox:u2"], "in the order pinned");
        assert_eq!(Favorites::keyed(&listed, 2), Some("place:u1:7"));
        assert_eq!(Favorites::keyed(&listed, 4), None);
        assert_eq!(Favorites::keyed(&listed, 0), None);
        assert_eq!(Favorites::keyed(&listed, 10), None, "only nine have keys");
        assert!(favorites.is_pinned("favorite:all:inbox"), "a favorite's row is its place's");
        assert!(favorites.unpin("favorite:all:inbox") && !favorites.is_pinned("all:inbox"));
        assert!(!favorites.unpin("all:inbox"));
    }

    /// A place not listed now keeps its pin and takes no key; the numbers count what is shown.
    #[test]
    fn a_place_not_listed_is_kept_and_takes_no_key() {
        let mut favorites = Favorites::default();
        for key in ["place:u1:7", "all:inbox", "place:u1:8"] {
            favorites.pin(key);
        }
        let listed = favorites.listed(&keys(&["all:inbox", "place:u1:8"]));
        assert_eq!(Favorites::keyed(&listed, 1), Some("all:inbox"), "the folder not listed does not take the first key");
        assert!(favorites.is_pinned("place:u1:7"), "it comes back with its place");
    }

    /// Dragging a place into the favorites pins it before the one it is dropped on, a favorite dragged within them
    /// reorders, and dropping a favorite on itself changes nothing (docs/design/drag-and-drop.md, section 1).
    #[test]
    fn a_place_dragged_in_pins_at_the_line_and_a_favorite_dragged_reorders() {
        let mut favorites = Favorites::default();
        assert!(favorites.pin("all:inbox") && favorites.pin("place:u1:7"));
        let listed = keys(&["all:inbox", "place:u1:7"]);
        assert!(favorites.place_at("all:sent", 1, &listed), "pinned between the two");
        let listed = keys(&["all:inbox", "all:sent", "place:u1:7"]);
        assert_eq!(favorites.listed(&listed), listed);
        assert!(!favorites.place_at("all:sent", 1, &listed), "on its own place");
        assert!(!favorites.place_at("all:sent", 2, &listed), "just after itself is where it is");
        let mut favorites = Favorites::default();
        favorites.pin("all:inbox");
        favorites.pin("all:sent");
        favorites.pin("place:u1:7");
        let listed = keys(&["all:inbox", "all:sent", "place:u1:7"]);
        assert!(favorites.place_at("favorite:place:u1:7", 0, &listed), "a favorite dragged to the top");
        assert_eq!(favorites.listed(&listed), ["place:u1:7", "all:inbox", "all:sent"]);
        assert!(favorites.place_at("all:inbox", 3, &listed), "past the last: after it");
        assert_eq!(favorites.listed(&listed), ["place:u1:7", "all:sent", "all:inbox"]);
        assert!(!favorites.place_at("account:u1", 0, &listed), "a section is no place");
        assert!(!favorites.place_at("all:inbox", 3, &listed), "last already");
    }

    #[test]
    fn a_favorite_moves_before_another_or_last() {
        let mut favorites = Favorites::default();
        for key in ["all:inbox", "all:sent", "place:u1:7"] {
            favorites.pin(key);
        }
        let listed = favorites.listed(&keys(&["all:inbox", "all:sent", "place:u1:7"]));
        assert!(favorites.move_to("place:u1:7", 0, &listed));
        assert_eq!(favorites.listed(&listed), ["place:u1:7", "all:inbox", "all:sent"]);
        let listed = favorites.listed(&listed);
        assert!(favorites.move_to("place:u1:7", 3, &listed), "past the end: last");
        assert_eq!(favorites.listed(&listed), ["all:inbox", "all:sent", "place:u1:7"]);
        assert!(!favorites.move_to("all:spam", 0, &listed), "not pinned");
    }

    #[test]
    fn they_are_kept_on_this_computer_and_a_missing_or_broken_file_is_none() {
        let folder = std::env::temp_dir().join(format!("cera-favorites-{}", std::process::id()));
        assert_eq!(Favorites::load(&folder), Favorites::default());
        let mut favorites = Favorites::default();
        favorites.pin("all:inbox");
        favorites.pin("place:u1:7");
        favorites.save(&folder).expect("saved");
        assert_eq!(Favorites::load(&folder), favorites);
        std::fs::write(folder.join(FILE), b"not json").expect("written");
        assert_eq!(Favorites::load(&folder), Favorites::default(), "a broken file is no favorites, never a failure");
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
