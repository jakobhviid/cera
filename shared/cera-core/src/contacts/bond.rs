//! Contacts across accounts: the bond (ROADMAP.md, "Contacts across accounts"; ARCHITECTURE.md, "The contacts bond").
//! One account is the **main** one, the account Save Contacts In chose ([`crate::save_in`]); each other account may
//! **follow** it (Copy Contacts To, a switch per account), and then holds a copy of every one of the main account's
//! contacts, for its own web interface. One direction only: a change in the main account (made, edited, deleted, its
//! photo, its groups by name) reaches every follower; nothing a follower holds ever reaches the main account by itself.
//!
//! **The link.** A copy's UID is `cera-copy-<main>-<original>` ([`copy_uid`]): two tags of the main account's user ID
//! and of the original's Proton ID that say nothing of either. Cera keeps each link in the follower's own store too
//! (`cera_bond_links`: the original, the copy, the times and a key of what was written), so it knows what it wrote
//! without asking. Each copy is written with `POST contacts/v4/contacts` and `Overwrite`, so a copy written again, by
//! a run stopped before it noted the first (a quit, a crash), or after a reinstall that lost the store, is put in
//! place of the one with the same UID and never made twice; and a copy found again with no link is linked with no
//! request when it holds what would be written.
//!
//! **What a copy carries.** The original's card, every property Proton keeps, less its groups (set by name with the
//! labels' own calls, [`groups`]) and, unless Copy Encryption Keys Too is on, less its keys and sending preferences
//! (`KEY`, `X-PM-*`): without it the copy keeps the follower's own for each address, so Cera never sets a follower's
//! keys or trust unasked.
//!
//! **Asking first.** [`Preview`] is read from the stores alone. Nothing is written before [`join`], which needs a
//! backup of both accounts made for it ([`back_up`]); the follower's own contacts are then brought into the main
//! account or deleted, as the person chose ([`OwnContacts`]), after the copy is through, so the follower never lacks
//! a person meanwhile.
//!
//! **The pace.** [`run`] does what is due for one follower and says when to come back: the first copy (and any other
//! run of many writes, as after Copy Encryption Keys Too is turned on) a batch of [`FIRST_COPY_BATCH`] cards a
//! request and one request every [`FIRST_COPY_GAP`], nearest first (the contacts last written to first); after it, one
//! write per change, at once. Everything it needs to go on is in the follower's store, so a restart goes on where it
//! stopped. Reading the bond's state ([`standing`]) asks nothing.
//!
//! Nothing here is GTK's or AppKit's: S2 (the one contacts area) and S3 (Preferences, Sync) call it, and the words they
//! show are made here ([`Preview`], [`Progress`], [`Refusal`]).

use std::time::Duration;

use serde::{Deserialize, Serialize};

mod backup;
mod groups;
mod outside;
pub mod page;
mod preview;
mod record;
mod run;
pub mod say;

pub use backup::{BACKUPS, BackedUp, BackupFile, Restored, back_up, backup_place, backups, remove_backup, restore};
pub use outside::{Leave, OutsideContact, added_outside, delete_outside, leave, move_to_main};
pub use preview::{FEW_AND_MANY, Preview, Side, preview};
pub use record::{Phase, Progress, Standing, progress, standing};
pub use run::{Options, Ran, join, run};

/// The start of every UID Cera gives a copy.
pub const MARK: &str = "cera-copy-";

/// The start of every UID Cera gives a contact it brought into the main account from a follower.
pub const BROUGHT: &str = "cera-brought-";

/// Cards to a request in a run of many writes: the web app's import batch (`ADD_CONTACTS_MAX_SIZE`).
pub const FIRST_COPY_BATCH: usize = super::IMPORT_BATCH;

/// The time between two requests of a run of many writes: ten cards every two minutes, five a minute, so a first copy
/// of 400 contacts takes about an hour and a half and never looks like more than a person's own use (PRINCIPLES.md,
/// 13). The windows read the main account, so the pace is never seen in Cera, only on the Sync page.
pub const FIRST_COPY_GAP: Duration = Duration::from_secs(120);

/// The time between two requests of a few changes: an import's.
pub const CHANGE_GAP: Duration = super::IMPORT_GAP;

/// What becomes of the follower's own contacts, those it held before the bond (the person's choice, after the
/// backup). There is no third choice: a contact the area neither shows nor lets the person edit is not kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OwnContacts {
    /// Copied into the main account, matched by address so no one is there twice (a match's details the main card
    /// lacks are added to it), then deleted from the follower, which gets them back as copies.
    #[default]
    BringIntoMain,
    /// Deleted from the follower, which then holds exactly what the main account gives it.
    Delete,
}

impl OwnContacts {
    /// The choice's words, as the preview offers it: "Bring Them Into Private", "Delete Them from Work".
    pub fn title(self, main: &str, follower: &str) -> String {
        match self {
            Self::BringIntoMain => format!("Bring Them Into {main}"),
            Self::Delete => format!("Delete Them from {follower}"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::BringIntoMain => "bring",
            Self::Delete => "delete",
        }
    }

    fn of_key(key: &str) -> Self {
        if key == "delete" { Self::Delete } else { Self::BringIntoMain }
    }
}

/// What happens to a contact added in a follower outside Cera (its web interface): Preferences' option, Ask by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outside {
    /// Said on the Sync page with Move to Main and Delete, and left until the person chooses.
    #[default]
    Ask,
    /// Moved into the main account by itself (matched by address), and copied back.
    MoveToMain,
    /// Deleted by itself, a backup of it written first.
    Delete,
}

/// Why the bond would not do what it was asked, in words a window says. Nothing was asked of Proton.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("An account cannot copy its contacts to itself")]
    SameAccount,
    /// The account is the main account of a bond, or follows one, so it cannot follow (or lead) another.
    #[error("{0} already copies its contacts to another account")]
    MainFollows(String),
    #[error("{0} already follows {1}")]
    AlreadyFollowing(String, String),
    #[error("This account does not copy another's contacts")]
    NotAFollower,
    /// Save Contacts In names another account than the one the follower's copies follow.
    #[error("This account's copies follow another account than the one Save Contacts In chose. Turn off Copy Contacts To for it first")]
    FollowsAnother,
    #[error("Back up {0} first: nothing is written before both accounts are backed up")]
    NoBackup(String),
    /// Restoring an account that follows would be undone by the next copy.
    #[error("Turn off Copy Contacts To for {0} first: Cera would copy the main account's contacts back")]
    RestoreWhileFollowing(String),
    #[error("The backup could not be read: {0}")]
    Unreadable(String),
}

/// A tag of `text` that says nothing of it.
fn tag(text: &str) -> String {
    super::sync::tag(text)
}

/// The UID of the copy of the main account `main`'s contact `original` (its Proton ID), the same in every follower and
/// every run.
pub fn copy_uid(main: &str, original: &str) -> String {
    format!("{}{}", main_mark(main), tag(original))
}

/// The start of the UIDs of the copies of `main`'s contacts.
pub fn main_mark(main: &str) -> String {
    format!("{MARK}{}-", tag(main))
}

/// The UID of the follower `follower`'s contact `own` (its Proton ID) brought into the main account: the same every
/// run, so a run stopped part way never brings one in twice.
fn brought_uid(follower: &str, own: &str) -> String {
    format!("{BROUGHT}{}-{}", tag(follower), tag(own))
}

/// "1 contact", "12 contacts".
fn contacts(count: usize) -> String {
    if count == 1 { "1 contact".to_owned() } else { format!("{count} contacts") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copys_uid_marks_its_main_account_and_says_nothing_of_either() {
        let uid = copy_uid("user-private", "c-anna");
        assert!(uid.starts_with(MARK) && uid.starts_with(&main_mark("user-private")), "{uid}");
        assert!(!uid.contains("private") && !uid.contains("anna"), "{uid}");
        assert_eq!(uid, copy_uid("user-private", "c-anna"), "the same every run");
        assert_ne!(uid, copy_uid("user-other", "c-anna"));
        assert_ne!(uid, copy_uid("user-private", "c-bob"));
        let brought = brought_uid("user-work", "c-own");
        assert!(brought.starts_with(BROUGHT) && !brought.contains("work"), "{brought}");
    }

    #[test]
    fn the_choices_are_said_with_the_accounts_names() {
        assert_eq!(OwnContacts::BringIntoMain.title("Private", "Work"), "Bring Them Into Private");
        assert_eq!(OwnContacts::Delete.title("Private", "Work"), "Delete Them from Work");
        assert_eq!(OwnContacts::default(), OwnContacts::BringIntoMain, "bringing them in is the default");
        assert_eq!(Outside::default(), Outside::Ask, "a contact added outside Cera is asked about by default");
        for choice in [OwnContacts::BringIntoMain, OwnContacts::Delete] {
            assert_eq!(OwnContacts::of_key(choice.key()), choice);
        }
        assert_eq!(contacts(1), "1 contact");
        assert_eq!(contacts(0), "0 contacts");
    }
}
