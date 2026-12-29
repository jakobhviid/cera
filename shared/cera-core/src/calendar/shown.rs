//! Which calendars the Calendar window shows, kept on this computer (DESIGN.md, "The Calendar window"): each
//! calendar's check, keyed by its account and its ID, so two accounts never share a choice. A calendar the person
//! has not chosen for shows as their web calendar shows it (the member's `Display` at Proton), so a calendar hidden
//! there starts hidden here. The choice is not written to Proton: hiding a calendar in one window or on one device
//! leaves the others as they were, as Calendar.app's checks do.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::CalendarInfo;

/// The file in the data folder.
pub const FILE: &str = "calendars-shown.json";

/// The person's choices, by account and calendar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    #[serde(default)]
    chosen: BTreeMap<String, bool>,
}

fn key(user_id: &str, calendar_id: &str) -> String {
    format!("{user_id}/{calendar_id}")
}

impl Shown {
    /// The choices kept at `path`; none where the file is missing or cannot be read.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
    }

    /// Keeps the choices at `path`, whole or not at all.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }

    /// Whether the account's `calendar` is shown: as the person chose, else as Proton shows it.
    pub fn is_shown(&self, user_id: &str, calendar: &CalendarInfo) -> bool {
        self.chosen.get(&key(user_id, &calendar.id)).copied().unwrap_or(calendar.shown_at_proton)
    }

    /// Whether the account's `calendar` is shown, `everywhere` saying the person keeps the checks in step with Proton
    /// (Preferences, Calendar, "Show and Hide Calendars on Every Device"): then as Proton has it, the choices kept
    /// here left aside; else as [`Self::is_shown`].
    pub fn shows(&self, user_id: &str, calendar: &CalendarInfo, everywhere: bool) -> bool {
        if everywhere { calendar.shown_at_proton } else { self.is_shown(user_id, calendar) }
    }

    /// Shows or hides one calendar.
    pub fn set(&mut self, user_id: &str, calendar_id: &str, shown: bool) {
        self.chosen.insert(key(user_id, calendar_id), shown);
    }

    /// Shows `only` (an account and a calendar) and hides every other of `all`.
    pub fn show_only(&mut self, all: &[(String, String)], only: (&str, &str)) {
        for (user_id, calendar_id) in all {
            self.set(user_id, calendar_id, (user_id.as_str(), calendar_id.as_str()) == only);
        }
    }

    /// Shows every one of `all`.
    pub fn show_all(&mut self, all: &[(String, String)]) {
        for (user_id, calendar_id) in all {
            self.set(user_id, calendar_id, true);
        }
    }
}

/// What Proton is asked when the checks are kept in step with it and each of `all` (an account's user ID and a
/// calendar) is to show as `wanted` says: only those Proton shows otherwise, so a calendar already so costs no
/// request.
pub fn proton_changes(all: &[(String, CalendarInfo)], wanted: impl Fn(&str, &CalendarInfo) -> bool) -> Vec<(&str, &CalendarInfo, bool)> {
    all.iter()
        .filter_map(|(user_id, calendar)| {
            let shown = wanted(user_id, calendar);
            (shown != calendar.shown_at_proton).then_some((user_id.as_str(), calendar, shown))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::CalendarKind;

    fn calendar(id: &str, shown_at_proton: bool) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            name: id.into(),
            color: "#273EB2".into(),
            kind: CalendarKind::Mine,
            email: "jane@proton.me".into(),
            owner: "jane@proton.me".into(),
            shown_at_proton,
            member_id: format!("m-{id}"),
            description: String::new(),
            writable: true,
            disabled: false,
        }
    }

    #[test]
    fn a_choice_is_per_account_and_kept_else_protons() {
        let mut shown = Shown::default();
        let (work, hidden) = (calendar("work", true), calendar("hidden", false));
        assert!(shown.is_shown("jane", &work));
        assert!(!shown.is_shown("jane", &hidden), "hidden on the web, hidden here until chosen");
        shown.set("jane", "work", false);
        assert!(!shown.is_shown("jane", &work));
        assert!(shown.is_shown("john", &work), "the same ID in another account is another calendar");

        let all = [("jane".to_owned(), "work".to_owned()), ("jane".to_owned(), "hidden".to_owned()), ("john".to_owned(), "work".to_owned())];
        shown.show_only(&all, ("jane", "hidden"));
        assert!(shown.is_shown("jane", &hidden) && !shown.is_shown("jane", &work) && !shown.is_shown("john", &work));
        shown.show_all(&all);
        assert!(shown.is_shown("john", &work) && shown.is_shown("jane", &work));

        let folder = std::env::temp_dir().join(format!("cera-shown-{}", std::process::id()));
        let path = folder.join(FILE);
        shown.set("jane", "work", false);
        shown.save(&path).expect("kept");
        assert_eq!(Shown::load(&path), shown);
        std::fs::write(&path, "not json").expect("written");
        assert_eq!(Shown::load(&path), Shown::default(), "a file that cannot be read costs the choices, not the window");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn kept_in_step_with_proton_the_checks_are_protons_and_only_changes_are_asked() {
        let mut shown = Shown::default();
        let (work, hidden) = (calendar("work", true), calendar("hidden", false));
        shown.set("jane", "work", false);
        assert!(shown.shows("jane", &work, true), "Proton's, the choice kept here left aside");
        assert!(!shown.shows("jane", &work, false));
        assert!(!shown.shows("jane", &hidden, true));
        let all = vec![("jane".to_owned(), work), ("jane".to_owned(), hidden)];
        let only_hidden = proton_changes(&all, |_, calendar| calendar.id == "hidden");
        let asked: Vec<(&str, bool)> = only_hidden.iter().map(|(_, calendar, shown)| (calendar.id.as_str(), *shown)).collect();
        assert_eq!(asked, [("work", false), ("hidden", true)]);
        assert!(proton_changes(&all, |_, calendar| calendar.shown_at_proton).is_empty(), "nothing to ask");
    }
}
