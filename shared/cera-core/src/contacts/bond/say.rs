//! What the Sync page says and does around the bond, as the core has it for every window (GNOME's Preferences and the
//! Mac's Settings): the questions asked before an act, the words each result says, and the act's steps that a window
//! used to decide (back both accounts up, refuse a backup that left a contact out, then join). Nothing here draws.
//!
//! The acts asked of Proton are the bond's own ([`super::back_up`], [`super::join`], [`super::leave`],
//! [`super::move_to_main`], [`super::delete_outside`], [`super::restore`]); this module only orders them and words
//! what they did, so the request budgets of `tests/core/guard.rs` hold for both windows.

use std::time::Duration;

use super::{BackupFile, Leave, Options, OutsideContact, OwnContacts, Ran, Restored, back_up, join};
use crate::core::OpenAccount;

/// The preview's title, the confirm step: "Copy Private’s Contacts to Work?".
pub fn copy_heading(main: &str, follower: &str) -> String {
    format!("Copy {main}’s Contacts to {follower}?")
}

/// The preview's one answer besides Cancel. Neither is the default: Return answers nothing.
pub const COPY_RESPONSE: &str = "Back Up and Copy";

/// Said while both accounts are backed up and the bond is made.
pub fn backing_up(main: &str, follower: &str) -> String {
    format!("Backing up {main} and {follower}, with their pictures…")
}

/// Said while an account is turned off.
pub const TURNING_OFF: &str = "Turning off…";

/// Said while what was added outside Cera is moved into the main account.
pub fn moving(main: &str) -> String {
    format!("Moving into {main}…")
}

/// Said while what was added outside Cera is deleted.
pub const DELETING: &str = "Deleting…";

/// Said while an account is restored from a backup.
pub fn restoring(label: &str) -> String {
    format!("Restoring {label}…")
}

/// A result a window says once the act it ran away from the page ended badly: the act's heading and why.
pub fn failed(heading: &str, problem: &str) -> String {
    format!("{heading}: {problem}")
}

/// Said when the preview could not be read.
pub const NOT_LOOKED_AT: &str = "Copying Could Not Be Looked At";

/// Said when the backups or the join failed: nothing was copied.
pub const NOT_STARTED: &str = "The Copy Did Not Start";

/// What turning on says once the bond is made.
pub fn started(main: &str, follower: &str) -> String {
    format!("Copying {main}’s contacts to {follower}, a few at a time")
}

/// Backs both accounts up, with their pictures, then makes `follower` follow `main` (the runner copies from there): the
/// steps of Copy Contacts To turned on, after the person confirmed the preview. A backup that left a contact out stops
/// it before anything is written. Says what happened, in words, either way.
pub async fn turn_on(
    main: &OpenAccount,
    main_label: &str,
    follower: &OpenAccount,
    follower_label: &str,
    own: OwnContacts,
    options: &Options,
    gap: Duration,
) -> Result<String, String> {
    let first = back_up(main, main_label, gap).await.map_err(|error| error.to_string())?;
    let second = back_up(follower, follower_label, gap).await.map_err(|error| error.to_string())?;
    for backed in [&first, &second] {
        if !backed.left_out.is_empty() {
            return Err(format!("{} Nothing was copied.", backed.line()));
        }
    }
    join(main, main_label, follower, follower_label, own, &[first.file, second.file], options).await.map_err(|error| error.to_string())?;
    Ok(started(main_label, follower_label))
}

/// The question Turn Off asks: its heading.
pub fn off_heading(label: &str) -> String {
    format!("Turn Off Copy Contacts To for {label}?")
}

/// What turning off does, under the heading: `recorded` is the account whose contacts the copies are of.
pub fn off_body(label: &str, recorded: &str) -> String {
    format!("{label} holds Cera’s copies of {recorded}’s contacts. They can be removed from {label}, or kept there as ordinary cards. {recorded} keeps every contact either way.")
}

/// Said when turning off failed.
pub const NOT_TURNED_OFF: &str = "Copy Contacts To Could Not Be Turned Off";

/// What turning off did: the copies removed or kept.
pub fn left(ran: &Ran, leave: Leave, label: &str) -> String {
    match leave {
        Leave::RemoveCopies => format!("Removed {} of Cera’s copies from {label}", ran.deleted),
        Leave::KeepCopies => format!("{label}’s copies are ordinary cards now"),
    }
}

/// The names under "1 contact added in Work outside Cera": the first three in quotes, then how many more.
pub fn names(added: &[OutsideContact]) -> String {
    let names: Vec<String> = added.iter().take(3).map(|contact| format!("“{}”", contact.name)).collect();
    match added.len().saturating_sub(3) {
        0 => names.join(", "),
        more => format!("{} and {more} more", names.join(", ")),
    }
}

/// What a contact added outside Cera moved into the main account says.
pub fn moved(main: &str, ran: &Ran) -> String {
    format!("Moved into {main}: {} written", ran.written + ran.brought)
}

/// Said when a move failed.
pub const NOT_MOVED: &str = "The Contacts Could Not Be Moved";

/// The question Delete asks first, for the contacts added outside Cera: its heading.
pub fn delete_heading(label: &str, count: usize) -> String {
    format!("Delete {} from {label}?", if count == 1 { "1 Contact".to_owned() } else { format!("{count} Contacts") })
}

/// Under the delete question's heading.
pub const DELETE_BODY: &str = "A backup of them is kept first, with Backups below.";

/// Under the same question in the Contacts window, where no Backups list is below it.
pub const DELETE_BODY_HERE: &str = "A backup of them is kept first, in Preferences, Sync, Backups.";

/// The Contacts window's "Only in Work": the button that moves the contacts selected into the main account (the act of
/// Move to the main account), and the line above the list.
pub const BRING_IN: &str = "Bring In";

pub fn only_in_note(main: &str, follower: &str) -> String {
    format!("Only in {follower}, not in {main}. Bring In moves what you select into {main}, which copies it back.")
}

/// The reason the backup of what is deleted says it was made for.
pub const DELETE_WHY: &str = "added outside Cera";

/// What a delete did.
pub fn deleted(ran: &Ran) -> String {
    format!("Deleted {}", if ran.deleted == 1 { "1 contact".to_owned() } else { format!("{} contacts", ran.deleted) })
}

/// Said when a delete failed.
pub const NOT_DELETED: &str = "The Contacts Could Not Be Deleted";

/// The line under "Backups": what they are, and where they are.
pub fn backups_about(place: &str) -> String {
    format!("Made before anything is copied, with every picture in the file. Kept in {place} until you remove them")
}

/// Restore's question: its heading.
pub fn restore_heading(label: &str) -> String {
    format!("Restore {label} from This Backup?")
}

/// Restore's question: what it does.
pub fn restore_body(label: &str) -> String {
    format!("Each contact in {label} is put back as the backup has it. What Cera copied or brought in since is removed; a contact you made since is left alone.")
}

/// What a restore did.
pub fn restored(done: &Restored) -> String {
    done.line()
}

/// Said when a restore failed.
pub const NOT_RESTORED: &str = "The Backup Could Not Be Restored";

/// Remove's question: its heading.
pub const REMOVE_HEADING: &str = "Remove This Backup?";

/// Remove's question: what it does.
pub fn remove_body(file: &BackupFile) -> String {
    format!("{}, as they were. It cannot be made again.", file.line())
}

/// Said when a backup could not be removed.
pub const NOT_REMOVED: &str = "The Backup Could Not Be Removed";

/// What Proton refused, as a row says it.
pub fn refused_title(name: &str) -> String {
    format!("Proton refused “{name}”")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added(names: &[&str]) -> Vec<OutsideContact> {
        names.iter().enumerate().map(|(id, name)| OutsideContact { id: id as u64, name: (*name).to_owned(), emails: Vec::new() }).collect()
    }

    #[test]
    fn the_questions_and_results_are_worded_as_gnome_has_always_said_them() {
        assert_eq!(copy_heading("Private", "Work"), "Copy Private’s Contacts to Work?");
        assert_eq!(backing_up("Private", "Work"), "Backing up Private and Work, with their pictures…");
        assert_eq!(started("Private", "Work"), "Copying Private’s contacts to Work, a few at a time");
        assert_eq!(off_heading("Work"), "Turn Off Copy Contacts To for Work?");
        assert_eq!(
            off_body("Work", "Private"),
            "Work holds Cera’s copies of Private’s contacts. They can be removed from Work, or kept there as ordinary cards. Private keeps every contact either way."
        );
        assert_eq!(delete_heading("Work", 1), "Delete 1 Contact from Work?");
        assert_eq!(delete_heading("Work", 3), "Delete 3 Contacts from Work?");
        assert_eq!(restore_heading("Work"), "Restore Work from This Backup?");
        assert_eq!(backups_about("/data/backups"), "Made before anything is copied, with every picture in the file. Kept in /data/backups until you remove them");
    }

    #[test]
    fn what_was_added_outside_is_named_three_at_a_time() {
        assert_eq!(names(&added(&["Ann"])), "“Ann”");
        assert_eq!(names(&added(&["Ann", "Bo", "Cy"])), "“Ann”, “Bo”, “Cy”");
        assert_eq!(names(&added(&["Ann", "Bo", "Cy", "Di", "Ed"])), "“Ann”, “Bo”, “Cy” and 2 more");
    }

    #[test]
    fn a_turned_off_account_says_whether_its_copies_went() {
        let ran = Ran { deleted: 4, ..Ran::default() };
        assert_eq!(left(&ran, Leave::RemoveCopies, "Work"), "Removed 4 of Cera’s copies from Work");
        assert_eq!(left(&ran, Leave::KeepCopies, "Work"), "Work’s copies are ordinary cards now");
        assert_eq!(deleted(&Ran { deleted: 1, ..Ran::default() }), "Deleted 1 contact");
        assert_eq!(deleted(&ran), "Deleted 4 contacts");
        assert_eq!(moved("Private", &Ran { written: 2, brought: 1, ..Ran::default() }), "Moved into Private: 3 written");
    }
}
