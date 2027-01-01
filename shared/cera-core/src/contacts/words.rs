//! The words of the Contacts window's file and set work (DESIGN.md, "The Contacts window", vCard import and export,
//! Duplicates, Share as QR Code, Encryption, Add to Group; ROADMAP.md, "What GNOME's windows still decide"): what an
//! import asks and says, what an export says it left out, what a merge asks and says, a set of duplicates' lines, the
//! QR code's captions, and what a change of an address's encryption says. GNOME's window and the Mac's app both read
//! them here, so a person who uses both reads the same sentences; each window draws them and decides none of them.

use super::keys::EncryptionChange;
use super::transfer::{Copied, IMPORT_BATCH, IMPORT_GAP, ImportCard, Skipped, why_stopped};
use super::undo::{retry_helps, why};
use super::{ContactRow, Entry, Style};
use crate::mail::MailError;

/// "1 card" or "12 cards".
pub fn plural(count: usize, word: &str) -> String {
    if count == 1 { format!("1 {word}") } else { format!("{count} {word}s") }
}

/// "1 contact" or "12 contacts".
pub fn contacts(count: usize) -> String {
    plural(count, "contact")
}

// ---- import ----

/// The lines for what could not be imported: each “name”: why, the first few, then how many more.
pub fn lines(left: &[String]) -> String {
    const SHOWN: usize = 8;
    let mut text = left.iter().take(SHOWN).cloned().collect::<Vec<_>>().join("\n");
    if left.len() > SHOWN {
        text.push_str(&format!("\nand {} more", left.len() - SHOWN));
    }
    text
}

/// The line for a card that cannot be imported, with its file when several were chosen.
pub fn card_line(skipped: &Skipped, file: Option<&str>) -> String {
    let who = if skipped.name.is_empty() { format!("Card {}", skipped.position) } else { format!("“{}”", skipped.name) };
    match file {
        Some(file) => format!("{who} in {file}: {}", skipped.why),
        None => format!("{who}: {}", skipped.why),
    }
}

/// A file named with what is wrong with it: "Anna.vcf: there are no contacts in this file".
pub fn file_line(name: &str, why: &str) -> String {
    format!("{name}: {why}")
}

/// A file too large to read, by its size, named.
pub fn file_too_big(name: &str) -> String {
    file_line(name, "the file is larger than 10 MB: split it into smaller files")
}

/// A file that could not be read, named, with what the system said.
pub fn file_unreadable(name: &str, said: &str) -> String {
    file_line(name, &format!("it could not be read: {said}"))
}

/// What a file is called when it has no name to say.
pub const THE_FILE: &str = "the file";

/// There is no account open to import into.
pub const NO_ACCOUNT_TO_IMPORT: &str = "There is no account open to import contacts into";
/// The account an import was asked for is gone.
pub const IMPORT_ACCOUNT_GONE: &str = "That account is no longer open, so nothing was imported";

/// Nothing to import: the heading and body of the dialog that says so, with the lines of what was wrong where there are any.
pub fn nothing_to_import(left: &[String]) -> (&'static str, String) {
    ("Nothing to Import", if left.is_empty() { "There are no contacts in what was chosen.".to_owned() } else { lines(left) })
}

/// How long an import of `count` contacts takes, if it takes long enough to say (more than three requests).
fn import_time(count: usize) -> Option<String> {
    let batches = count.div_ceil(IMPORT_BATCH);
    if batches <= 3 {
        return None;
    }
    let seconds = (batches - 1) as u64 * IMPORT_GAP.as_secs();
    Some(if seconds >= 90 { format!("{} minutes", seconds.div_ceil(60)) } else { format!("{seconds} seconds") })
}

/// What an import asks before anything is made: its heading and its body. `cards` are what will be made, `left` the lines of
/// what cannot be, `group` the group they are dropped into.
pub fn import_question(cards: &[ImportCard], left: &[String], group: Option<&str>) -> (String, String) {
    let names: Vec<String> = cards.iter().take(3).map(|card| format!("“{}”", card.name)).collect();
    let more = cards.len().saturating_sub(names.len());
    let mut body = if more > 0 { format!("{} and {more} more will be added.", names.join(", ")) } else { format!("{} will be added.", names.join(", ")) };
    if let Some(time) = import_time(cards.len()) {
        body.push_str(&format!(" Cera adds ten at a time, which takes about {time}, to be gentle with Proton."));
    }
    if !left.is_empty() {
        body.push_str(&format!("\n\n{} cannot be imported:\n{}", plural(left.len(), "card"), lines(left)));
    }
    let heading = match group {
        Some(group) => format!("Import {} to “{group}”?", contacts(cards.len())),
        None => format!("Import {}?", contacts(cards.len())),
    };
    (heading, body)
}

/// The words of the dialog that shows an import under way.
pub const IMPORTING: &str = "Importing Contacts";

/// "3 of 40".
pub fn progress(done: usize, of: usize) -> String {
    format!("{done} of {of}")
}

/// What an import says it did, once it ends: `made` contacts this time and `earlier` before it (a try again), `next` the first
/// card not tried of `total`, `refused` whether Proton refused any card, `stopped` why it stopped before the end.
pub fn import_said(made: usize, earlier: usize, by_person: bool, next: usize, total: usize, refused: bool, stopped: Option<&MailError>) -> String {
    match (made, stopped) {
        (0, None) if !refused => "Nothing was imported".to_owned(),
        (0, None) => "No contacts were imported".to_owned(),
        (made, None) if by_person && next < total => format!("{} imported; stopped at your request", contacts(made + earlier)),
        (made, None) => format!("{} imported", contacts(made + earlier)),
        (made, Some(error)) => format!("{} imported; stopped: {}", contacts(made + earlier), why(error)),
    }
}

/// What an import that made nothing and could be tried again says.
pub fn import_nothing_made(error: &MailError) -> String {
    format!("Nothing was imported: {}", why_stopped(error))
}

/// Whether trying an import that stopped for `error` again may help.
pub fn import_retry_helps(error: &MailError) -> bool {
    retry_helps(error)
}

/// The dialog that offers the rest of an import once some were made: its heading and body.
pub fn import_stopped(tried: usize, rest: usize, error: &MailError) -> (&'static str, String) {
    ("The Import Stopped", format!("{} of {} were made. {}. The rest can be tried again.", tried, tried + rest, why_stopped(error)))
}

/// The cards Proton refused: the heading and body of the dialog.
pub fn not_imported(refused: &[String]) -> (String, String) {
    (format!("{} Not Imported", plural(refused.len(), "Card")), format!("Proton did not take:\n{}", lines(refused)))
}

/// The contacts made could not be put in the group they were dropped on.
pub fn group_after_import_failed(error: &MailError) -> String {
    format!("The contacts were made but could not be added to the group: {}", why(error))
}

// ---- export ----

pub const NO_CONTACTS_TO_EXPORT: &str = "There are no contacts to export";
pub const EXPORT_ACCOUNT_GONE: &str = "The account is no longer open, so nothing was exported";
pub const EXPORTING: &str = "Exporting contacts…";
pub const NOTHING_EXPORTED: &str = "Nothing Was Exported";
pub const SOME_LEFT_OUT: &str = "Some Contacts Were Left Out";

/// The contacts could not be exported: why.
pub fn export_failed(error: &MailError) -> String {
    format!("The contacts could not be exported: {}", why(error))
}

/// "3 contacts exported to Contacts-2026-12-30.vcf".
pub fn exported(count: usize, file: &str) -> String {
    format!("{} exported to {file}", contacts(count))
}

/// The body of the dialog that names the contacts an export left out: the first few, then how many more.
pub fn left_out(left_out: &[(String, String)]) -> String {
    let list: Vec<String> = left_out.iter().take(8).map(|(name, why)| format!("“{name}”: {why}")).collect();
    let more = left_out.len().saturating_sub(list.len());
    let mut body = list.join("\n");
    if more > 0 {
        body.push_str(&format!("\nand {more} more"));
    }
    body
}

/// A line naming a contact for plain text, as a drag out gives it: "Anna Berg <anna@example.com>".
pub fn address_line(entry: &Entry) -> String {
    let name = entry.title(Style::FirstLast);
    match entry.emails.first() {
        Some(address) if name.is_empty() => address.clone(),
        Some(address) => format!("{name} <{address}>"),
        None => name,
    }
}

// ---- merge ----

/// What the banner atop All Contacts says for `count` sets of duplicates.
pub fn banner(count: usize) -> String {
    match count {
        1 => "Possible duplicates: two or more contacts may be one person".to_owned(),
        count => format!("Possible duplicates: {count} sets of contacts may each be one person"),
    }
}

/// What a contact with no name is called in a set.
pub const NO_NAME: &str = "a contact with no name";

/// A set's line under its name: the others (their names, the first being the one kept).
pub fn others_line(set: &[(u64, String)]) -> String {
    let others: Vec<&str> = set.iter().skip(1).map(|(_, name)| if name.trim().is_empty() { NO_NAME } else { name.as_str() }).collect();
    format!("With {}", others.join(", "))
}

/// A contact's name among `rows`, its first address where it has no name.
pub fn name_of(rows: &[ContactRow], id: u64) -> String {
    rows.iter().find(|row| row.id == id).map(|row| if row.name.trim().is_empty() { row.emails.first().cloned().unwrap_or_default() } else { row.name.clone() }).unwrap_or_default()
}

pub const NO_DUPLICATES: (&str, &str) = ("No Duplicates", "No two contacts of an account share a name or an address.");
pub const DUPLICATES_TITLE: &str = "Duplicates";
pub const DUPLICATES_NOTE: &str = "Each set becomes its first contact, with the others' addresses, numbers, notes and groups added; the others are then deleted. Contacts of different accounts are never merged.";

/// What merging `count` contacts asks: its heading and body, `kept` the name of the one that stays.
pub fn merge_question(count: usize, kept: &str) -> (String, String) {
    (
        format!("Merge {count} Contacts?"),
        format!("“{kept}” keeps its name and gets every address, number, note and group of the others, which are then deleted. This cannot be undone."),
    )
}

/// What a merge says, once it is done: `sets` merged, the first that failed, `name` the first set's kept contact.
pub fn merged(kept: usize, failed: Option<&(String, String)>, name: &str) -> String {
    match (kept, failed) {
        (0, Some((name, why))) => format!("“{name}” could not be merged: {why}"),
        (1, None) => format!("Merged into “{name}”"),
        (count, None) => format!("{count} sets of contacts merged"),
        (count, Some((name, why))) => format!("{count} sets merged; “{name}” could not be: {why}"),
    }
}

/// A merge that could not be asked of Proton.
pub fn merge_failed(error: &MailError) -> String {
    format!("The contacts could not be merged: {}", why(error))
}

// ---- Share as QR Code ----

pub const TOO_MUCH_FOR_A_CODE: (&str, &str) = ("Too Much for a Code", "This card has more than a QR code can hold.");

/// What a code says about what is not in it: `level` is how many steps of [`super::share_vcards`] it had to take.
pub fn code_note(level: usize) -> &'static str {
    match level {
        0 => "Scan it with a phone's camera to add this contact. The picture is not in the code.",
        1 => "Scan it with a phone's camera to add this contact. The picture and the notes are not in the code: it holds only so much.",
        _ => "Scan it with a phone's camera to add this contact. The code holds only so much, so it has the name, the addresses and the numbers, not the picture or the rest.",
    }
}

/// What a screen reader says of the code.
pub fn code_label(name: &str) -> String {
    format!("QR code of the card of {name}")
}

/// What a card with no name is called in the sheet.
pub const THIS_CONTACT: &str = "this contact";

// ---- Encryption ----

/// What the toast says once Proton took a change of an address's encryption.
pub fn encryption_said(change: &EncryptionChange) -> &'static str {
    match change {
        EncryptionChange::PinKey(_) => "Key pinned: messages to this address are encrypted to it",
        EncryptionChange::RemoveKey(_) => "Key removed",
        EncryptionChange::Encrypt(true) => "Messages to this address are encrypted",
        EncryptionChange::Encrypt(false) => "Messages to this address are not encrypted",
        EncryptionChange::Sign(true) => "Messages to this address are signed",
        EncryptionChange::Sign(false) => "Messages to this address are not signed",
        EncryptionChange::Scheme(_) => "PGP scheme changed",
    }
}

/// A change of encryption Proton did not take.
pub fn encryption_failed(error: &MailError) -> String {
    format!("Proton did not take the change: {}", why(error))
}

pub const INVALID_KEY_FILE: &str = "Invalid public key file";

/// The card's Encryption section: its heading and the words of an address's rows, as the web app's settings for an
/// address say them.
pub const ENCRYPTION_HEADING: &str = "Encryption";
pub const PUBLIC_KEY: &str = "Public key";
pub const REMOVE_KEY: &str = "Remove Key";
pub const ENCRYPT_EMAILS: &str = "Encrypt emails";
pub const SIGN_EMAILS: &str = "Sign emails";
pub const SIGNED_AUTOMATICALLY: &str = "Emails are automatically signed";
pub const PGP_SCHEME: &str = "PGP scheme";
pub const PGP_MIME: &str = "PGP/MIME";
pub const PGP_INLINE: &str = "PGP/Inline";
pub const IMPORT_KEY: &str = "Import Key…";

/// A new contact's paste box: its heading, what a screen reader says of it and the line under it.
pub const PASTE_HEADING: &str = "Paste Details";
pub const PASTE_LABEL: &str = "Paste details";
pub const PASTE_NOTE: &str = "A name, addresses, numbers and the rest: the fields below fill in as you type";

// ---- Add to Group ----

/// The heading of the list of groups: for one contact, or for `count`.
pub fn add_to_group_heading(count: usize, name: &str) -> String {
    match count {
        1 => format!("Add “{name}” to a Group"),
        many => format!("Add {many} Contacts to a Group"),
    }
}

pub const ADD_TO_GROUP_BODY: &str = "Every address of the contacts joins the group chosen.";
pub const ADD_TO_GROUP_ACROSS: &str = "Contacts join only their own account's groups";

/// What adding `count` contacts to the group `group` says it did.
pub fn added_to_group(count: usize, group: &str) -> String {
    if count == 1 { format!("Added to “{group}”") } else { format!("{count} contacts added to “{group}”") }
}

/// Every one of them was in it already.
pub fn already_in(group: &str) -> String {
    format!("Already in “{group}”")
}

/// Adding to a group could not be asked of Proton.
pub fn add_to_group_failed(group: &str, error: &MailError) -> String {
    format!("The contacts could not be added to “{group}”: {}", why(error))
}

// ---- a copy to another account (cards dropped on its heading or group) ----

pub const COPY_ACCOUNT_GONE: &str = "That account is no longer open, so nothing was copied";
pub const COPY_ACROSS_MIXED: &str = "The contacts are from more than one account";

/// The copy could not be asked of Proton.
pub fn copy_failed(error: &MailError) -> String {
    format!("The contacts could not be copied: {}", why(error))
}

/// What a copy says once it ran, in one line: what was made (`crate::drag::cards_copied_words`, the group named where the
/// copies joined it), then what was not copied and why, or where it stopped, and a group the copies could not join.
pub fn copied_said(copied: &Copied, first: &str, account: &str, group: Option<&str>, join_failed: Option<&MailError>) -> String {
    let made = copied.made.len();
    let mut left: Vec<String> = copied.left_out.iter().map(|(name, why)| format!("“{name}”: {why}")).collect();
    left.extend(copied.failed.iter().map(|skipped| format!("“{}”: {}", skipped.name, skipped.why)));
    let mut said = if let Some(error) = copied.stopped.as_ref() {
        format!("{} copied; stopped: {}", crate::drag::cards_words(made), why_stopped(error))
    } else if made == 0 {
        if left.is_empty() { "Nothing was copied".to_owned() } else { format!("Nothing was copied: {}", left.join("; ")) }
    } else {
        let mut said = crate::drag::cards_copied_words(made, first, account, group.filter(|_| join_failed.is_none()));
        if !left.is_empty() {
            said.push_str(&format!(". Not copied: {}", left.join("; ")));
        }
        said
    };
    if let (Some(error), Some(group)) = (join_failed, group) {
        said.push_str(&format!(". The copies could not be added to “{group}”: {}", why(error)));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::transfer::read_vcards;

    #[test]
    fn a_copy_says_what_was_made_and_what_was_not_in_one_line() {
        let copied = |made: usize, left: &[(&str, &str)]| Copied {
            made: (0..made as u64).collect(),
            left_out: left.iter().map(|(name, why)| ((*name).to_owned(), (*why).to_owned())).collect(),
            ..Copied::default()
        };
        assert_eq!(copied_said(&copied(1, &[]), "Anna Berg", "Work", Some("Friends"), None), "Copied Anna Berg to Work and added to Friends");
        assert_eq!(copied_said(&copied(2, &[("Bo", "no card")]), "Anna Berg", "Work", None, None), "Copied 2 contacts to Work. Not copied: “Bo”: no card");
        assert_eq!(copied_said(&copied(0, &[]), "", "Work", None, None), "Nothing was copied");
        assert_eq!(copied_said(&copied(0, &[("Bo", "no card")]), "", "Work", None, None), "Nothing was copied: “Bo”: no card");
    }

    #[test]
    fn counts_and_lines_are_said_in_words() {
        assert_eq!(contacts(1), "1 contact");
        assert_eq!(contacts(12), "12 contacts");
        let left: Vec<String> = (1..=10).map(|n| format!("Card {n}: no name")).collect();
        let said = lines(&left);
        assert!(said.starts_with("Card 1: no name") && said.ends_with("and 2 more"), "{said}");
        assert_eq!(lines(&left[..2]), "Card 1: no name\nCard 2: no name");
        let skipped = Skipped { position: 3, name: "Old".to_owned(), why: "vCard 2.1 is not supported".to_owned() };
        assert_eq!(card_line(&skipped, None), "“Old”: vCard 2.1 is not supported");
        assert_eq!(card_line(&Skipped { name: String::new(), ..skipped }, Some("a.vcf")), "Card 3 in a.vcf: vCard 2.1 is not supported");
        assert_eq!(file_too_big("big.vcf"), "big.vcf: the file is larger than 10 MB: split it into smaller files");
    }

    #[test]
    fn an_import_asks_how_many_where_and_what_cannot_be_made() {
        let text: String = (1..=45).map(|n| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person {n}\r\nEND:VCARD\r\n")).collect();
        let file = read_vcards(text.as_bytes()).expect("a file");
        let (heading, body) = import_question(&file.cards, &["Card 9: no name".to_owned()], None);
        assert_eq!(heading, "Import 45 contacts?");
        assert!(body.starts_with("“Person 1”, “Person 2”, “Person 3” and 42 more will be added."), "{body}");
        assert!(body.contains("which takes about 8 seconds") || body.contains("seconds"), "{body}");
        assert!(body.contains("1 card cannot be imported:\nCard 9: no name"), "{body}");
        let (heading, body) = import_question(&file.cards[..1], &[], Some("Family"));
        assert_eq!((heading.as_str(), body.as_str()), ("Import 1 contact to “Family”?", "“Person 1” will be added."));
        assert_eq!(nothing_to_import(&[]).1, "There are no contacts in what was chosen.");
    }

    #[test]
    fn an_import_says_what_it_did_and_where_it_stopped() {
        assert_eq!(import_said(0, 0, false, 5, 5, false, None), "Nothing was imported");
        assert_eq!(import_said(0, 0, false, 5, 5, true, None), "No contacts were imported");
        assert_eq!(import_said(10, 0, true, 10, 40, false, None), "10 contacts imported; stopped at your request");
        assert_eq!(import_said(1, 9, false, 40, 40, false, None), "10 contacts imported");
        let offline = MailError::Proton(crate::problem::Problem::Offline);
        assert_eq!(import_said(10, 0, false, 10, 40, false, Some(&offline)), "10 contacts imported; stopped: Cera is offline");
        let (heading, body) = import_stopped(10, 30, &offline);
        assert_eq!(heading, "The Import Stopped");
        assert_eq!(body, "10 of 40 were made. Cera is offline. The rest can be tried again.");
    }

    #[test]
    fn duplicates_and_merges_are_said_in_words() {
        assert_eq!(banner(1), "Possible duplicates: two or more contacts may be one person");
        assert_eq!(banner(3), "Possible duplicates: 3 sets of contacts may each be one person");
        let set = [(1, "Anna Berg".to_owned()), (2, "Anna B.".to_owned()), (3, String::new())];
        assert_eq!(others_line(&set), "With Anna B., a contact with no name");
        let (heading, body) = merge_question(3, "Anna Berg");
        assert_eq!(heading, "Merge 3 Contacts?");
        assert!(body.starts_with("“Anna Berg” keeps its name"), "{body}");
        assert_eq!(merged(1, None, "Anna Berg"), "Merged into “Anna Berg”");
        assert_eq!(merged(2, None, ""), "2 sets of contacts merged");
        assert_eq!(merged(0, Some(&("Anna".to_owned(), "no".to_owned())), ""), "“Anna” could not be merged: no");
        assert_eq!(merged(2, Some(&("Bo".to_owned(), "no".to_owned())), ""), "2 sets merged; “Bo” could not be: no");
    }

    #[test]
    fn an_export_names_what_it_left_out_and_a_contact_is_a_line() {
        let left: Vec<(String, String)> = (1..=10).map(|n| (format!("P{n}"), "no card".to_owned())).collect();
        let said = left_out(&left);
        assert!(said.starts_with("“P1”: no card") && said.ends_with("and 2 more"), "{said}");
        assert_eq!(exported(1, "a.vcf"), "1 contact exported to a.vcf");
        let entry = |name: &str, emails: &[&str]| Entry { user_id: "a".into(), id: 1, name: name.into(), emails: emails.iter().map(|e| (*e).to_owned()).collect(), whose: None };
        assert_eq!(address_line(&entry("Anna Berg", &["anna@example.com", "b@example.com"])), "Anna Berg <anna@example.com>");
        assert_eq!(address_line(&entry("Bob", &[])), "Bob");
    }

    #[test]
    fn what_the_group_and_the_encryption_say_is_each_a_sentence() {
        assert_eq!(add_to_group_heading(1, "Anna"), "Add “Anna” to a Group");
        assert_eq!(add_to_group_heading(3, "Anna"), "Add 3 Contacts to a Group");
        assert_eq!(added_to_group(1, "Family"), "Added to “Family”");
        assert_eq!(added_to_group(4, "Family"), "4 contacts added to “Family”");
        assert!(encryption_said(&EncryptionChange::PinKey(Vec::new())).starts_with("Key pinned"));
        assert_ne!(encryption_said(&EncryptionChange::Sign(true)), encryption_said(&EncryptionChange::Sign(false)));
        assert_eq!(code_note(0).split('.').next(), code_note(1).split('.').next());
    }
}
