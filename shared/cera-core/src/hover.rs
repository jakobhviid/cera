//! The list's hover actions (DESIGN.md, "The list", Hover actions; maintainer, 2026-12-28): up to three buttons at a
//! row's top right, shown while the pointer is on the row. Which three is the person's choice (Preferences, Mail,
//! Hover Actions); their order is not: [`HoverAction::ALL`] is the one order, left to right, whatever is chosen, so the
//! hand learns where each is. Each button does the command of the same name on that one row (`crate::commands`: the
//! table is where the actions and their keys live), so a button and its key never drift apart.
//!
//! A chosen action that does not apply to a row (Snooze outside the Inbox, Archive in Archive) is not shown at all
//! (maintainer, 2026-12-28): fewer buttons show in some places, and the order of those that do never changes
//! ([`buttons`]). GNOME draws them; the Mac reads the same order, the same defaults and the same words.

use serde::{Deserialize, Serialize};

use crate::mail::MessageRow;
use crate::places::Kind;

/// The most buttons a row shows at once.
pub const MOST: usize = 3;

/// One of the actions a hover button can do, named by its place in [`HoverAction::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HoverAction {
    /// Mark as Read, or Mark as Unread when the row is read.
    Read,
    /// Star, or Unstar when the row is starred.
    Star,
    Snooze,
    /// Move to…, which opens its list for that row.
    MoveTo,
    Archive,
    /// Move to Trash (Delete).
    Trash,
    /// Move to Spam, or Not Spam in Spam.
    Spam,
}

impl HoverAction {
    /// Every action in the one order buttons are shown in, left to right: Read or Unread before Snooze, Archive before
    /// Trash (maintainer, 2026-12-28).
    pub const ALL: [HoverAction; 7] =
        [HoverAction::Read, HoverAction::Star, HoverAction::Snooze, HoverAction::MoveTo, HoverAction::Archive, HoverAction::Trash, HoverAction::Spam];

    fn bit(self) -> u8 {
        1 << Self::ALL.iter().position(|action| *action == self).expect("every action is in ALL")
    }

    /// What the Preferences row calls it.
    pub fn title(self) -> &'static str {
        match self {
            HoverAction::Read => "Mark as Read or Unread",
            HoverAction::Star => "Star",
            HoverAction::Snooze => "Snooze",
            HoverAction::MoveTo => "Move to…",
            HoverAction::Archive => "Archive",
            HoverAction::Trash => "Trash",
            HoverAction::Spam => "Spam",
        }
    }
}

/// The actions the person chose, at most [`MOST`] (a fourth is refused until one is turned off).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoverActions(u8);

impl Default for HoverActions {
    /// Mark as Read or Unread, Archive and Trash.
    fn default() -> Self {
        HoverActions(HoverAction::Read.bit() | HoverAction::Archive.bit() | HoverAction::Trash.bit())
    }
}

impl HoverActions {
    /// Whether `action` is chosen.
    pub fn has(self, action: HoverAction) -> bool {
        self.0 & action.bit() != 0
    }

    /// How many are chosen.
    pub fn count(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Whether another may be turned on: fewer than [`MOST`] are.
    pub fn has_room(self) -> bool {
        self.count() < MOST
    }

    /// With `action` turned on or off. Turning on a fourth changes nothing: the window shows its switch insensitive.
    pub fn with(self, action: HoverAction, on: bool) -> Self {
        match (on, self.has(action)) {
            (true, false) if self.has_room() => HoverActions(self.0 | action.bit()),
            (false, true) => HoverActions(self.0 & !action.bit()),
            _ => self,
        }
    }

    /// The chosen actions in the one order.
    pub fn chosen(self) -> Vec<HoverAction> {
        HoverAction::ALL.into_iter().filter(|action| self.has(*action)).collect()
    }

    /// The first [`MOST`] actions of `list`; used reading what a file kept.
    fn from_list(list: &[HoverAction]) -> Self {
        list.iter().fold(HoverActions(0), |kept, action| kept.with(*action, true))
    }
}

impl Serialize for HoverActions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.chosen().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HoverActions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(HoverActions::from_list(&Vec::<HoverAction>::deserialize(deserializer)?))
    }
}

/// A button as a row shows it: which action, what it says now, and which command's key it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub action: HoverAction,
    /// What it says now: "Mark as Unread" on a read row, "Not Spam" in Spam.
    pub title: &'static str,
    /// The command in `crate::commands` whose key its tooltip names.
    pub command: &'static str,
}

impl Button {
    /// It deletes (Move to Trash): drawn grey at rest and destructive on hover and focus (`crate::deleting`).
    pub fn deletes(&self) -> bool {
        crate::deleting::deletes(self.command)
    }
}

/// The buttons a row in `place` shows, for the actions `chosen`, in the one order: at most [`MOST`], and only those that
/// apply to the row here (maintainer, 2026-12-28): Snooze only in the Inbox, no Archive in Archive, no Trash in Trash.
/// What does not apply is not shown, so fewer buttons show in some places; the order of the rest never changes.
pub fn buttons(chosen: HoverActions, place: Option<Kind>, row: &MessageRow) -> Vec<Button> {
    chosen.chosen().into_iter().take(MOST).filter_map(|action| button(action, place, row)).collect()
}

fn button(action: HoverAction, place: Option<Kind>, row: &MessageRow) -> Option<Button> {
    let in_place = |kind: Kind| place == Some(kind);
    let (title, command) = match action {
        HoverAction::Read if row.unread => ("Mark as Read", "mark-read"),
        HoverAction::Read => ("Mark as Unread", "mark-unread"),
        HoverAction::Star if row.starred => ("Unstar", "unstar"),
        HoverAction::Star => ("Star", "star"),
        // Proton snoozes conversations from the Inbox alone: a snoozed one comes back to the Inbox by design.
        HoverAction::Snooze if row.conversation && in_place(Kind::Inbox) => ("Snooze…", "snooze"),
        HoverAction::Snooze => return None,
        HoverAction::MoveTo => ("Move to…", "move-to"),
        HoverAction::Archive if in_place(Kind::Archive) => return None,
        HoverAction::Archive => ("Archive", "archive"),
        HoverAction::Trash if in_place(Kind::Trash) => return None,
        HoverAction::Trash => ("Move to Trash", "trash"),
        HoverAction::Spam if in_place(Kind::Spam) => ("Not Spam", "not-spam"),
        HoverAction::Spam => ("Move to Spam", "spam"),
    };
    Some(Button { action, title, command })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(unread: bool, starred: bool, conversation: bool) -> MessageRow {
        MessageRow {
            trashed: false,
            id: 1,
            conversation,
            from: "a@example.org".into(),
            from_name: "A".into(),
            to: String::new(),
            subject: "s".into(),
            time: 1,
            unread,
            messages: 1,
            starred,
            attachments: false,
            size: 0,
            draft: false,
            recipients: Vec::new(),
            labels: Vec::new(),
            senders: Vec::new(),
            addressees: Vec::new(),
        }
    }

    fn all_on() -> HoverActions {
        // Three at most: turning on the rest changes nothing.
        HoverAction::ALL.into_iter().fold(HoverActions(0), |kept, action| kept.with(action, true))
    }

    /// The default is Mark as Read or Unread, Archive and Trash, the maintainer's choice (2026-12-28).
    #[test]
    fn the_default_is_read_archive_and_trash() {
        assert_eq!(HoverActions::default().chosen(), [HoverAction::Read, HoverAction::Archive, HoverAction::Trash]);
    }

    /// Move to Trash is the one hover action that deletes, drawn red on hover and focus (D-0135).
    #[test]
    fn only_trash_deletes() {
        let row = row(true, false, true);
        let deleting: Vec<&str> = HoverAction::ALL.iter().filter_map(|action| button(*action, Some(Kind::Inbox), &row)).filter(Button::deletes).map(|button| button.command).collect();
        assert_eq!(deleting, ["trash"]);
    }

    /// Whatever three are chosen, and in whatever order they were turned on, they show in the one order: Read or Unread
    /// before Snooze, Archive before Trash.
    #[test]
    fn the_order_is_fixed_whatever_was_chosen_first() {
        let kept = [HoverAction::Spam, HoverAction::Trash, HoverAction::Snooze].into_iter().fold(HoverActions(0), |kept, a| kept.with(a, true));
        assert_eq!(kept.chosen(), [HoverAction::Snooze, HoverAction::Trash, HoverAction::Spam]);
        let kept = [HoverAction::Trash, HoverAction::Archive, HoverAction::Read].into_iter().fold(HoverActions(0), |kept, a| kept.with(a, true));
        assert_eq!(kept.chosen(), [HoverAction::Read, HoverAction::Archive, HoverAction::Trash], "Archive, then Trash");
        let order: Vec<_> = HoverAction::ALL.iter().map(|action| action.title()).collect();
        assert_eq!(order, ["Mark as Read or Unread", "Star", "Snooze", "Move to…", "Archive", "Trash", "Spam"]);
    }

    /// At most three are on at any time: a fourth is refused until one is turned off, and then it is taken.
    #[test]
    fn no_more_than_three_are_ever_on() {
        let full = all_on();
        assert_eq!(full.count(), MOST);
        assert!(!full.has_room());
        let refused = full.with(HoverAction::Spam, true);
        assert_eq!(refused, full, "a fourth is refused");
        let freed = full.with(HoverAction::Read, false);
        assert!(freed.has_room() && freed.count() == 2);
        assert!(freed.with(HoverAction::Spam, true).has(HoverAction::Spam), "taken once there is room");
        assert_eq!(buttons(full, Some(Kind::Inbox), &row(true, false, true)).len(), MOST);
    }

    /// A file that names four or unknown actions costs the setting alone: four give the first three it names, shown in
    /// the one order; an unknown name gives the default (`Preferences::from_json`).
    #[test]
    fn what_a_file_keeps_is_read_back_within_the_rules() {
        let four: HoverActions = serde_json::from_str(r#"["spam","trash","archive","read"]"#).expect("four are read");
        assert_eq!(four.count(), MOST);
        assert_eq!(four.chosen(), [HoverAction::Archive, HoverAction::Trash, HoverAction::Spam]);
        assert!(serde_json::from_str::<HoverActions>(r#"["archive","teleport"]"#).is_err());
        let kept = serde_json::to_string(&HoverActions::default()).expect("kept");
        assert_eq!(kept, r#"["read","archive","trash"]"#);
        assert_eq!(serde_json::from_str::<HoverActions>(&kept).expect("read"), HoverActions::default());
    }

    /// A button that does not apply to the row is not shown; the rest keep the one order.
    #[test]
    fn a_button_that_does_not_apply_is_not_shown() {
        let chosen = HoverActions::default().with(HoverAction::Archive, false).with(HoverAction::Snooze, true);
        let shown = |place, row: &MessageRow| buttons(chosen, place, row).into_iter().map(|button| button.action).collect::<Vec<_>>();
        let conversation = row(true, false, true);
        assert_eq!(shown(Some(Kind::Inbox), &conversation), [HoverAction::Read, HoverAction::Snooze, HoverAction::Trash]);
        for place in [Some(Kind::Archive), Some(Kind::Sent), Some(Kind::Spam), Some(Kind::Snoozed), None] {
            assert_eq!(shown(place, &conversation), [HoverAction::Read, HoverAction::Trash], "{place:?}: Snooze is the Inbox's alone");
        }
        assert_eq!(shown(Some(Kind::Trash), &conversation), [HoverAction::Read], "Snooze and Trash out of Trash");
        assert_eq!(shown(Some(Kind::Inbox), &row(true, false, false)), [HoverAction::Read, HoverAction::Trash], "messages are not snoozed");
        let archived = buttons(HoverActions::default(), Some(Kind::Archive), &conversation);
        assert_eq!(archived.iter().map(|button| button.action).collect::<Vec<_>>(), [HoverAction::Read, HoverAction::Trash], "no Archive in Archive");
        // The order of what shows is the fixed one wherever it shows.
        let wide = [HoverAction::Spam, HoverAction::Archive, HoverAction::Snooze].into_iter().fold(HoverActions(0), |kept, a| kept.with(a, true));
        let inbox: Vec<_> = buttons(wide, Some(Kind::Inbox), &conversation).into_iter().map(|button| button.action).collect();
        assert_eq!(inbox, [HoverAction::Snooze, HoverAction::Archive, HoverAction::Spam]);
        let spam: Vec<_> = buttons(wide, Some(Kind::Spam), &conversation).into_iter().map(|button| button.action).collect();
        assert_eq!(spam, [HoverAction::Archive, HoverAction::Spam], "Not Spam keeps Spam's place");
    }

    /// The words and the key's command follow the row: Mark as Unread on a read row, Unstar on a starred one, Not
    /// Spam in Spam; each names a command of the table, so its tooltip's key is the table's.
    #[test]
    fn a_button_says_what_it_does_to_its_row() {
        let chosen = [HoverAction::Read, HoverAction::Star, HoverAction::Spam].into_iter().fold(HoverActions(0), |kept, a| kept.with(a, true));
        let unread = buttons(chosen, Some(Kind::Inbox), &row(true, false, true));
        assert_eq!((unread[0].title, unread[1].title, unread[2].title), ("Mark as Read", "Star", "Move to Spam"));
        let read = buttons(chosen, Some(Kind::Spam), &row(false, true, true));
        assert_eq!((read[0].title, read[1].title, read[2].title), ("Mark as Unread", "Unstar", "Not Spam"));
        for place in [Kind::Inbox, Kind::Spam] {
            for flags in [(true, true), (false, false)] {
                for button in buttons(all_on(), Some(place), &row(flags.0, flags.1, true)) {
                    assert!(crate::commands::definition(button.command).is_some(), "{} is a command of the table", button.command);
                }
            }
        }
        let every = |place| {
            HoverAction::ALL.iter().filter_map(|action| button(*action, place, &row(true, false, true))).map(|button| button.command).collect::<Vec<_>>()
        };
        for command in every(Some(Kind::Inbox)).into_iter().chain(every(Some(Kind::Spam))) {
            assert!(crate::commands::definition(command).is_some(), "{command}");
        }
    }
}
