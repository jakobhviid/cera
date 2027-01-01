//! What Preferences' Sync page shows, and in which words (DESIGN.md, "Sync"; ROADMAP.md, "Contacts across accounts"):
//! the core decides, the window draws, so the Mac's Settings can take it later.
//!
//! The page has two groups, each shown only where it applies. **Between Your Accounts** is for two accounts or more:
//! the Main Contacts Account (Save Contacts In's choice), a drawing of the accounts as boxes with a one-way arrow and
//! "copies" on a follower, **Copy Contacts To** with a switch per account, its progress, what happened outside Cera,
//! the options and the backups. **With Other Apps on This Computer** is for a computer that has other apps to talk to,
//! each row with the direction it moves data ([`Direction`]). A line or two above each says what it does.
//!
//! [`read`] gathers it from the accounts' stores alone: opening the page, and reading it again while a copy goes on,
//! ask Proton nothing (`tests/core/guard.rs`).

use std::path::Path;

use super::run::listed;
use super::{BackupFile, Options, OutsideContact, Phase, Progress, Standing, added_outside, backups, contacts, main_mark, progress, standing};
use crate::core::OpenAccount;
use crate::mail::MailError;
use crate::settings_rows::SettingId;

/// The line under "Between Your Accounts".
pub const BETWEEN_ABOUT: &str = "One of your accounts is the main one: new contacts are saved there and its cards are read first. The others can hold a copy of its contacts, for their own web interface.";

/// The line under "With Other Apps on This Computer".
pub const WITH_OTHER_APPS_ABOUT: &str = "Calendars and contacts that other apps here can read, or that Cera reads from them. The arrow says which way each goes.";

/// The line under "Copy Contacts To": "A change to a contact in Private reaches Work. Never the other way: Work's copies
/// are Cera's, not yours to edit."
pub fn copy_about(main: &str, followers: &[&str]) -> String {
    match followers {
        [only] => format!("A change to a contact in {main} reaches {only}. Never the other way: {only}'s copies are Cera's, not yours to edit."),
        _ => format!("A change to a contact in {main} reaches each account below. Never the other way: their copies are Cera's, not yours to edit."),
    }
}

/// Said in place of "Copy Contacts To" when no account is the main one.
pub const NO_MAIN: &str = "Choose a main account above. The other accounts can then hold a copy of its contacts.";

/// The way a setting in "With Other Apps on This Computer" moves data, as the small tag on its row says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Cera's data shown to the system: the system calendar.
    CeraToSystem,
    /// The system's data copied into Proton.
    SystemToProton,
    /// Other apps read and change Cera's calendars and contacts.
    BothWays,
}

impl Direction {
    /// The tag: "Cera → System", "System → Proton", "both ways".
    pub fn tag(self) -> &'static str {
        match self {
            Self::CeraToSystem => "Cera → System",
            Self::SystemToProton => "System → Proton",
            Self::BothWays => "both ways",
        }
    }

    /// The direction of a setting of the page's second group; none for any other.
    pub fn of(setting: SettingId) -> Option<Self> {
        match setting {
            SettingId::SystemCalendar => Some(Self::CeraToSystem),
            SettingId::SystemCalendars | SettingId::SystemContacts => Some(Self::SystemToProton),
            SettingId::ServeToOtherApps => Some(Self::BothWays),
            _ => None,
        }
    }
}

/// One account drawn as a box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub name: String,
    /// "copies" on a follower the copies are on.
    pub tag: Option<&'static str>,
    /// Under the name: "main · 400 contacts", "400 of Private's, kept for its web interface", "its own 12 contacts".
    pub detail: String,
}

/// The accounts as boxes with an arrow: the main account, each follower, and the arrow's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub main: Drawn,
    pub followers: Vec<Drawn>,
    /// "each change, one way" while a copy is on, else "nothing moves between them".
    pub arrow: &'static str,
    /// Whether the arrow is drawn: only while a copy is on.
    pub arrow_shown: bool,
}

/// The main account.
#[derive(Clone, Debug)]
pub struct Main {
    pub user_id: String,
    pub label: String,
    pub contacts: usize,
}

/// What a follower is doing.
#[derive(Clone, Debug)]
pub enum State {
    /// Not copying. `copies_found` of Cera's copies of the main account's contacts are in it from before (another
    /// computer's bond, or an earlier one turned off keeping them): turning it on finds them with no request.
    Off { copies_found: usize },
    /// Copying the main account's contacts.
    On(Box<On>),
    /// Its copies follow another account than the main one now, or it is the main account itself (Save Contacts In changed): it waits for the person
    /// ([`super::Refusal::FollowsAnother`]) and is offered to be turned off.
    FollowsAnother { recorded: String },
}

/// A follower that copies.
#[derive(Clone, Debug)]
pub struct On {
    pub phase: Phase,
    pub progress: Progress,
    /// The progress in words: "Copied 120 of 400", "In step: 400 contacts".
    pub line: String,
    /// How far the first copy is, 0 to 1, while it goes; none once it is in step.
    pub fraction: Option<f64>,
    /// "2 copies were changed in Work outside Cera. Private's version replaces each at its next change".
    pub changed_outside: Option<String>,
    /// The contacts added in the follower outside Cera, and their line: "1 contact added in Work outside Cera".
    pub added: Vec<OutsideContact>,
    pub added_line: Option<String>,
    /// What Proton refused, by name, with its words.
    pub refused: Vec<(String, String)>,
}

/// One account that may copy the main account's contacts.
#[derive(Clone, Debug)]
pub struct Follower {
    pub user_id: String,
    pub label: String,
    /// Its own contacts and copies, all it holds.
    pub contacts: usize,
    /// Its contacts that are its own (not Cera's copies of the main account's).
    pub own: usize,
    pub state: State,
}

impl Follower {
    /// The row's second line.
    pub fn line(&self, main: Option<&Main>) -> String {
        match &self.state {
            State::Off { copies_found } if *copies_found > 0 => format!(
                "Off. {} holds {} of Cera's copies of {}'s contacts already; turning this on finds them again",
                self.label,
                copies_found,
                main.map_or("the main account", |main| main.label.as_str())
            ),
            State::Off { .. } => "Off".to_owned(),
            State::On(on) => on.line.clone(),
            State::FollowsAnother { recorded } => match main {
                Some(main) if main.user_id == self.user_id => {
                    format!("It copies {recorded}'s contacts, but it is the main account now. Turn this off to remove or keep the copies")
                }
                Some(main) => format!("Its copies follow {recorded}, not {}. Turn this off to remove or keep them", main.label),
                None => format!("Its copies follow {recorded}, which is not the main account now. Turn this off to remove or keep them"),
            },
        }
    }

    /// Whether the switch shows on: copying, or holding copies of another account's contacts.
    pub fn is_on(&self) -> bool {
        !matches!(self.state, State::Off { .. })
    }
}

/// "Between Your Accounts".
#[derive(Clone, Debug)]
pub struct Between {
    /// The account Save Contacts In chose, when it is open.
    pub main: Option<Main>,
    pub followers: Vec<Follower>,
    /// The backups, newest first, each with why Restore waits, if it does.
    pub backups: Vec<Backup>,
}

/// A backup file with what the page says of it.
#[derive(Clone, Debug)]
pub struct Backup {
    pub file: BackupFile,
    /// Restore is refused while the account follows (it would be undone at the next copy): the words, when so.
    pub restore_waits: Option<String>,
}

impl Between {
    /// Whether any follower copies now: the options and the arrow show only then.
    pub fn any_on(&self) -> bool {
        self.followers.iter().any(Follower::is_on)
    }

    /// The accounts as boxes and an arrow.
    pub fn drawing(&self) -> Option<Drawing> {
        let main = self.main.as_ref()?;
        let followers = self
            .followers
            .iter()
            .map(|follower| match &follower.state {
                State::On(_) => Drawn {
                    name: follower.label.clone(),
                    tag: Some("copies"),
                    detail: format!("{} of {}'s, kept for its web interface", main.contacts, main.label),
                },
                _ => Drawn { name: follower.label.clone(), tag: None, detail: format!("its own {}", contacts(follower.own)) },
            })
            .collect();
        Some(Drawing {
            main: Drawn { name: main.label.clone(), tag: None, detail: format!("main · {}", contacts(main.contacts)) },
            followers,
            arrow: if self.any_on() { "each change, one way" } else { "nothing moves between them" },
            arrow_shown: self.any_on(),
        })
    }

    /// The line under the group's title above the switches.
    pub fn copy_about(&self) -> String {
        match &self.main {
            Some(main) => copy_about(&main.label, &self.followers.iter().map(|follower| follower.label.as_str()).collect::<Vec<_>>()),
            None => NO_MAIN.to_owned(),
        }
    }

    /// The words for "When a Contact Is Added Outside Cera": Ask, Move to Private, Delete.
    pub fn outside_choices(&self) -> [String; 3] {
        let main = self.main.as_ref().map_or("the Main Account", |main| main.label.as_str());
        ["Ask".to_owned(), format!("Move to {main}"), "Delete".to_owned()]
    }
}

/// Everything the page shows from the accounts.
#[derive(Clone, Debug)]
pub struct SyncPage {
    /// For two accounts or more.
    pub between: Option<Between>,
    /// What the process that shows it is doing with it now (read by the window that has its own: the core process's).
    pub doing: Doing,
}

/// What a window is doing on the page beside what the stores say: which accounts are being backed up or turned off and
/// what is said of each meanwhile, what the last act said, and the words a window cannot make itself (when a backup was
/// made, in the person's clock; where the backups are kept).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    /// An account's Proton user ID, and what is said of it while it is backed up or turned off.
    pub busy: std::collections::BTreeMap<String, String>,
    /// What the last act said (a result, or why it failed), until the next act.
    pub said: Option<String>,
    /// Each backup's time in words, by the file's name.
    pub made: std::collections::BTreeMap<String, String>,
    /// Where the backups are kept, in words.
    pub place: String,
}

/// One open account and the words that name it.
pub struct Held<'a> {
    pub account: &'a OpenAccount,
    pub label: &'a str,
}

/// Reads the page from the stores alone: no request. `save_in` is Save Contacts In's account (its Proton user ID), `data`
/// the data folder the backups are in, `options` as Preferences holds them.
pub async fn read(accounts: &[Held<'_>], save_in: Option<&str>, data: &Path, options: &Options) -> Result<SyncPage, MailError> {
    if accounts.len() < 2 {
        return Ok(SyncPage { between: None, doing: Doing::default() });
    }
    let main_held = save_in.and_then(|chosen| accounts.iter().find(|held| held.account.user_id == chosen));
    let main = match main_held {
        Some(held) => Some(Main { user_id: held.account.user_id.clone(), label: held.label.to_owned(), contacts: listed(held.account).await?.len() }),
        None => None,
    };
    let mut followers = Vec::new();
    for held in accounts {
        // The main account is no follower, unless a bond it made when it was another's still holds (Save Contacts In
        // changed): the page offers to turn it off.
        let is_main = Some(held.account.user_id.as_str()) == main.as_ref().map(|main| main.user_id.as_str());
        if is_main && matches!(standing(held.account).await?, Standing::NotFollowing) {
            continue;
        }
        followers.push(follower(held, main_held, accounts, options).await?);
    }
    let mut files = Vec::new();
    for file in backups(data) {
        let following = match accounts.iter().find(|held| file.user_id.as_deref() == Some(held.account.user_id.as_str())) {
            Some(held) => matches!(standing(held.account).await?, Standing::Follows { .. }),
            None => false,
        };
        let restore_waits = following.then(|| format!("Turn off Copy Contacts To for {} first: Cera would copy the main account's contacts back", file.label));
        files.push(Backup { file, restore_waits });
    }
    Ok(SyncPage { between: Some(Between { main, followers, backups: files }), doing: Doing::default() })
}

async fn follower(held: &Held<'_>, main: Option<&Held<'_>>, accounts: &[Held<'_>], options: &Options) -> Result<Follower, MailError> {
    let all = listed(held.account).await?;
    let (user_id, label) = (held.account.user_id.clone(), held.label.to_owned());
    let copies_of = |main: &str| all.iter().filter(|contact| contact.uid.starts_with(&main_mark(main))).count();
    let state = match standing(held.account).await? {
        Standing::NotFollowing => State::Off { copies_found: main.map_or(0, |main| copies_of(&main.account.user_id)) },
        Standing::Follows { main: recorded, .. } if main.is_some_and(|main| main.account.user_id == held.account.user_id) => State::FollowsAnother {
            recorded: accounts.iter().find(|other| other.account.user_id == recorded).map_or_else(|| "another account".to_owned(), |other| other.label.to_owned()),
        },
        Standing::Follows { main: recorded, phase, .. } => match main {
            Some(main) if main.account.user_id == recorded => {
                let progress = progress(main.account, held.account, options).await?;
                let added = if phase == Phase::Following { added_outside(main.account, held.account, options).await? } else { Vec::new() };
                let fraction = match phase {
                    Phase::Following => None,
                    _ if progress.total == 0 => None,
                    _ => Some((progress.copied as f64 / progress.total as f64).clamp(0.0, 1.0)),
                };
                State::On(Box::new(On {
                    phase,
                    line: progress.line(main.label, held.label),
                    changed_outside: progress.changed_outside_line(main.label, held.label),
                    added_line: OutsideContact::line(&added, held.label),
                    added,
                    refused: progress.refused.clone(),
                    fraction,
                    progress,
                }))
            }
            _ => State::FollowsAnother {
                recorded: accounts.iter().find(|other| other.account.user_id == recorded).map_or_else(|| "another account".to_owned(), |other| other.label.to_owned()),
            },
        },
    };
    let own = match &state {
        State::On(_) | State::FollowsAnother { .. } => all.iter().filter(|contact| !contact.uid.starts_with(super::MARK)).count(),
        State::Off { copies_found } => all.len().saturating_sub(*copies_found),
    };
    Ok(Follower { user_id, label, contacts: all.len(), own, state })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn between(follower: State, main_contacts: usize) -> Between {
        Between {
            main: Some(Main { user_id: "u1".to_owned(), label: "Private".to_owned(), contacts: main_contacts }),
            followers: vec![Follower { user_id: "u2".to_owned(), label: "Work".to_owned(), contacts: 12, own: 12, state: follower }],
            backups: Vec::new(),
        }
    }

    fn on() -> State {
        State::On(Box::new(On {
            phase: Phase::Copying,
            progress: Progress::default(),
            line: "Copied 120 of 400".to_owned(),
            fraction: Some(0.3),
            changed_outside: None,
            added: Vec::new(),
            added_line: None,
            refused: Vec::new(),
        }))
    }

    #[test]
    fn the_accounts_are_drawn_as_boxes_with_an_arrow_only_while_a_copy_is_on() {
        let off = between(State::Off { copies_found: 0 }, 400).drawing().expect("a drawing");
        assert_eq!(off.main, Drawn { name: "Private".to_owned(), tag: None, detail: "main · 400 contacts".to_owned() });
        assert_eq!(off.followers[0], Drawn { name: "Work".to_owned(), tag: None, detail: "its own 12 contacts".to_owned() });
        assert_eq!((off.arrow, off.arrow_shown), ("nothing moves between them", false));
        let copying = between(on(), 400).drawing().expect("a drawing");
        assert_eq!(copying.followers[0], Drawn { name: "Work".to_owned(), tag: Some("copies"), detail: "400 of Private's, kept for its web interface".to_owned() });
        assert_eq!((copying.arrow, copying.arrow_shown), ("each change, one way", true));
        let mut none = between(on(), 1);
        none.main = None;
        assert!(none.drawing().is_none(), "no main account, nothing to draw");
        assert_eq!(none.copy_about(), NO_MAIN);
    }

    #[test]
    fn each_group_says_what_it_does_and_each_row_which_way() {
        assert_eq!(between(on(), 1).copy_about(), "A change to a contact in Private reaches Work. Never the other way: Work's copies are Cera's, not yours to edit.");
        let mut several = between(on(), 1);
        several.followers.push(several.followers[0].clone());
        assert_eq!(several.copy_about(), "A change to a contact in Private reaches each account below. Never the other way: their copies are Cera's, not yours to edit.");
        assert_eq!(between(on(), 1).outside_choices(), ["Ask".to_owned(), "Move to Private".to_owned(), "Delete".to_owned()]);
        assert_eq!(Direction::of(SettingId::SystemCalendar).map(Direction::tag), Some("Cera → System"));
        assert_eq!(Direction::of(SettingId::SystemCalendars).map(Direction::tag), Some("System → Proton"));
        assert_eq!(Direction::of(SettingId::SystemContacts).map(Direction::tag), Some("System → Proton"));
        assert_eq!(Direction::of(SettingId::ServeToOtherApps).map(Direction::tag), Some("both ways"));
        assert_eq!(Direction::of(SettingId::SaveContactsIn), None);
    }

    #[test]
    fn a_followers_line_says_where_it_stands() {
        let shown = between(State::Off { copies_found: 0 }, 400);
        let main = shown.main.as_ref();
        assert_eq!(shown.followers[0].line(main), "Off");
        assert!(!shown.followers[0].is_on());
        let found = between(State::Off { copies_found: 390 }, 400);
        assert_eq!(
            found.followers[0].line(found.main.as_ref()),
            "Off. Work holds 390 of Cera's copies of Private's contacts already; turning this on finds them again"
        );
        let copying = between(on(), 400);
        assert_eq!(copying.followers[0].line(copying.main.as_ref()), "Copied 120 of 400");
        assert!(copying.followers[0].is_on());
        let another = between(State::FollowsAnother { recorded: "Business".to_owned() }, 400);
        assert_eq!(another.followers[0].line(another.main.as_ref()), "Its copies follow Business, not Private. Turn this off to remove or keep them");
        assert!(another.followers[0].is_on(), "still bound: the switch says so");
    }
}
