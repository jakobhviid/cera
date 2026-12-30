//! A person's name from their contact card, one rule for every place a person is named (DESIGN.md, "A person's name",
//! the maintainer's decision of 2026-12-29): Mail's rows, a message's head, the person popover, Calendar's attendees
//! and organiser, the notifications, the tray, the composer's tokens and Go To. A person whose address is on a card is
//! shown by the card's name (its display name, FN, as the person saved it: "Prof. Jane Doe, PhD"); with no card, the
//! name the sender or the event gave stays, and with none, the window shows the address.
//!
//! The card is looked for in the account the mail came to (or the event is in) first, then in the person's other open
//! accounts in their order, so a colleague saved in the work account is named by the card when they write to the
//! personal address too. Proton's own apps look in the one account only; the fallback is the maintainer's choice. The
//! address is matched exactly, without regard to case, against every address of the card (as Proton compares a
//! contact's addresses), never as [`crate::mail::canonical`] folds them: a card for `jane.doe@` says nothing of
//! `janedoe@`.
//!
//! [`CardNames`] is read once from the stores ([`CardNames::read`], one query an account, no request) and kept in
//! memory by a window, read again when an account's contacts change (`OpenAccount::watch_contacts`); a lookup is a
//! hash map's, so a list of thousands of rows names each from memory as it is drawn. The lookalike and DMARC rules
//! look at the address, never at the name, and are untouched by it. Initials keep coming from
//! [`crate::initials`], which leaves titles and degrees out.

use std::borrow::Borrow;
use std::collections::HashMap;

use crate::contacts::ContactRow;
use crate::core::OpenAccount;
use crate::mail::{MessagePerson, MessageRow};

/// The open accounts' cards' names by address, each account's apart, in the accounts' order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardNames {
    accounts: Vec<(String, HashMap<String, String>)>,
    /// The account chosen in Save Contacts In: its card names a person before any other account's.
    save_in: Option<String>,
}

/// The key an address is looked up by: trimmed, in lower case.
fn key(address: &str) -> String {
    address.trim().to_lowercase()
}

impl CardNames {
    /// The names of `accounts`' contacts (each account's user ID with its contacts, in the accounts' order). A card
    /// with no name names no one; where two cards of one account hold an address, the first by the contacts' order
    /// (by name, as `OpenAccount::contacts` gives them) names it.
    pub fn of(accounts: impl IntoIterator<Item = (String, Vec<ContactRow>)>) -> Self {
        let accounts = accounts
            .into_iter()
            .map(|(user_id, contacts)| {
                let mut names: HashMap<String, String> = HashMap::new();
                for contact in contacts {
                    let name = contact.name.trim();
                    if name.is_empty() {
                        continue;
                    }
                    for email in &contact.emails {
                        let address = key(email);
                        if !address.is_empty() {
                            names.entry(address).or_insert_with(|| name.to_owned());
                        }
                    }
                }
                (user_id, names)
            })
            .collect();
        Self { accounts, save_in: None }
    }

    /// The names with the account chosen in Save Contacts In (`crate::save_in`) read first, before the account the
    /// person was met in; none leaves the rule as it was.
    pub fn with_save_in(mut self, save_in: Option<String>) -> Self {
        self.save_in = save_in;
        self
    }

    /// The open accounts' cards' names, read from their stores in `accounts`' order: one query an account, no request
    /// to Proton. An account whose contacts cannot be read names no one.
    pub async fn read<A: Borrow<OpenAccount> + Sync>(accounts: &[A]) -> Self {
        let mut read = Vec::with_capacity(accounts.len());
        for account in accounts {
            let account: &OpenAccount = account.borrow();
            read.push((account.user_id.clone(), account.contacts().await.unwrap_or_default()));
        }
        Self::of(read)
    }

    /// Whether no card names anyone.
    pub fn is_empty(&self) -> bool {
        self.accounts.iter().all(|(_, names)| names.is_empty())
    }

    /// The name on the card holding `address`: in the account chosen in Save Contacts In first, then in the account
    /// `user_id` (the one the mail came to, the event is in), then in the other open accounts in their order. None
    /// when no card holds it.
    pub fn card_name(&self, user_id: Option<&str>, address: &str) -> Option<&str> {
        let address = key(address);
        if address.is_empty() {
            return None;
        }
        let chosen = self.save_in.as_deref();
        let first = self.accounts.iter().filter(|(id, _)| Some(id.as_str()) == chosen);
        let met = self.accounts.iter().filter(|(id, _)| Some(id.as_str()) != chosen && Some(id.as_str()) == user_id);
        let others = self.accounts.iter().filter(|(id, _)| Some(id.as_str()) != chosen && Some(id.as_str()) != user_id);
        first.chain(met).chain(others).find_map(|(_, names)| names.get(&address)).map(String::as_str)
    }

    /// The name to show for the person `address`, met in `user_id`, who gave the name `given`: the card's, or else
    /// `given` as it is (trimmed; empty when they gave none, and the window shows the address).
    pub fn name(&self, user_id: Option<&str>, given: &str, address: &str) -> String {
        self.card_name(user_id, address).unwrap_or(given.trim()).to_owned()
    }

    /// The name `given` gave when it is not the one shown: what the person popover says under the card's name. None
    /// when no card names the person, or the card's name is the one given (compared without regard to case).
    pub fn given_aside(&self, user_id: Option<&str>, given: &str, address: &str) -> Option<String> {
        let card = self.card_name(user_id, address)?;
        let given = given.trim();
        (!given.is_empty() && !given.eq_ignore_ascii_case(address.trim()) && card.to_lowercase() != given.to_lowercase())
            .then(|| given.to_owned())
    }

    /// The names on a list's row, as the row shows them in the place of its sender: each sender's name once (a
    /// conversation's in Proton's order), their address where they have none. A row made without its senders (a
    /// search's, read whole elsewhere) shows the names it was given.
    pub fn senders(&self, user_id: Option<&str>, row: &MessageRow) -> String {
        if row.senders.is_empty() {
            return row.from_name.clone();
        }
        self.line(user_id, &row.senders)
    }

    /// The people a row went to, as Sent's and Drafts' rows name them in the place of the sender (To, Cc, then Bcc,
    /// each once). A row made without them shows the names it was given.
    pub fn recipients(&self, user_id: Option<&str>, row: &MessageRow) -> String {
        if row.addressees.is_empty() {
            return row.to.clone();
        }
        self.line(user_id, &row.addressees)
    }

    /// `people` named, each name once, joined by commas: the card's name, the name given, or the address.
    pub fn line(&self, user_id: Option<&str>, people: &[MessagePerson]) -> String {
        let mut names: Vec<String> = Vec::new();
        for person in people {
            let name = self.name(user_id, &person.name, &person.address);
            let name = if name.is_empty() { person.address.trim().to_owned() } else { name };
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        names.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: u64, name: &str, emails: &[&str]) -> ContactRow {
        ContactRow { id, name: name.to_owned(), emails: emails.iter().map(|email| (*email).to_owned()).collect() }
    }

    fn person(name: &str, address: &str) -> MessagePerson {
        MessagePerson { name: name.to_owned(), address: address.to_owned() }
    }

    fn names() -> CardNames {
        CardNames::of([
            ("work".to_owned(), vec![card(1, "Prof. Jane Doe, PhD", &["jane@uni.example", "J.Doe@Lab.example"]), card(2, "Bob (Work)", &["bob@example.org"])]),
            ("home".to_owned(), vec![card(3, "Bobby", &["bob@example.org"]), card(4, "Carla", &["carla@example.net"]), card(5, "", &["nameless@example.net"])]),
        ])
    }

    #[test]
    fn a_card_names_the_person_and_with_none_the_given_name_stays() {
        let names = names();
        assert_eq!(names.name(Some("work"), "jane", "jane@uni.example"), "Prof. Jane Doe, PhD");
        assert_eq!(names.name(Some("work"), "  Someone Else ", "nobody@example.org"), "Someone Else");
        // No name given and no card: empty, and the window shows the address.
        assert_eq!(names.name(Some("work"), "", "nobody@example.org"), "");
        // A card with no name names no one.
        assert_eq!(names.name(Some("home"), "Given", "nameless@example.net"), "Given");
    }

    #[test]
    fn the_receiving_account_comes_first_then_the_others_in_order() {
        let names = names();
        assert_eq!(names.card_name(Some("work"), "bob@example.org"), Some("Bob (Work)"));
        assert_eq!(names.card_name(Some("home"), "bob@example.org"), Some("Bobby"));
        // Saved in the other account only: its card still names them.
        assert_eq!(names.card_name(Some("home"), "jane@uni.example"), Some("Prof. Jane Doe, PhD"));
        assert_eq!(names.card_name(Some("work"), "carla@example.net"), Some("Carla"));
        // Met in no account (an account not open): the accounts in their order.
        assert_eq!(names.card_name(None, "bob@example.org"), Some("Bob (Work)"));
        assert_eq!(names.card_name(Some("gone"), "bob@example.org"), Some("Bob (Work)"));
    }

    /// With an account chosen in Save Contacts In its card names the person whichever account the mail came to; the
    /// others' cards name them only where it has none, and a chosen account that is not open changes nothing.
    #[test]
    fn the_chosen_account_names_the_person_before_the_one_met() {
        let chosen = names().with_save_in(Some("home".to_owned()));
        assert_eq!(chosen.card_name(Some("work"), "bob@example.org"), Some("Bobby"));
        assert_eq!(chosen.card_name(Some("home"), "bob@example.org"), Some("Bobby"));
        assert_eq!(chosen.card_name(Some("work"), "jane@uni.example"), Some("Prof. Jane Doe, PhD"), "its fallback: another account's card");
        assert_eq!(chosen.name(Some("work"), "Given", "nameless@example.net"), "Given", "its card with no name names no one");
        let gone = names().with_save_in(Some("signed-out".to_owned()));
        assert_eq!(gone.card_name(Some("work"), "bob@example.org"), Some("Bob (Work)"));
        assert_eq!(gone.card_name(Some("home"), "bob@example.org"), Some("Bobby"));
    }

    #[test]
    fn the_address_matches_exactly_without_regard_to_case_on_any_of_the_cards_addresses() {
        let names = names();
        assert_eq!(names.card_name(Some("work"), " JANE@UNI.EXAMPLE "), Some("Prof. Jane Doe, PhD"));
        assert_eq!(names.card_name(Some("work"), "j.doe@lab.example"), Some("Prof. Jane Doe, PhD"));
        // Proton's folding of dots and tags is not the card's address.
        assert_eq!(names.card_name(Some("work"), "jdoe@lab.example"), None);
        assert_eq!(names.card_name(Some("work"), "jane+news@uni.example"), None);
        assert_eq!(names.card_name(Some("work"), ""), None);
    }

    #[test]
    fn the_given_name_is_said_aside_only_when_it_differs() {
        let names = names();
        assert_eq!(names.given_aside(Some("work"), "Jane D.", "jane@uni.example").as_deref(), Some("Jane D."));
        assert_eq!(names.given_aside(Some("work"), "prof. jane doe, phd", "jane@uni.example"), None);
        assert_eq!(names.given_aside(Some("work"), "", "jane@uni.example"), None);
        assert_eq!(names.given_aside(Some("work"), "jane@uni.example", "jane@uni.example"), None);
        assert_eq!(names.given_aside(Some("work"), "Someone", "nobody@example.org"), None);
    }

    #[test]
    fn a_row_names_its_senders_and_recipients_each_once() {
        let names = names();
        let row = MessageRow {
            from: "bob@example.org".into(),
            from_name: "bob, Anna".into(),
            senders: vec![person("bob", "bob@example.org"), person("Anna", "anna@example.org"), person("", "nobody@example.org"), person("B.", "BOB@example.org")],
            to: "Carla C.".into(),
            addressees: vec![person("Carla C.", "carla@example.net"), person("", "x@example.org")],
            ..MessageRow::default()
        };
        assert_eq!(names.senders(Some("home"), &row), "Bobby, Anna, nobody@example.org");
        assert_eq!(names.recipients(Some("home"), &row), "Carla, x@example.org");
        // A row made without its people shows what it was given.
        let bare = MessageRow { from_name: "Given".into(), to: "To".into(), ..MessageRow::default() };
        assert_eq!(names.senders(Some("home"), &bare), "Given");
        assert_eq!(names.recipients(Some("home"), &bare), "To");
        assert!(!names.is_empty());
        assert!(CardNames::default().is_empty());
    }
}
