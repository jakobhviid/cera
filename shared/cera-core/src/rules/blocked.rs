//! Blocked Senders (DESIGN.md, "Settings and Preferences", Accounts, Mail Rules): the addresses the account has
//! blocked at Proton, which Proton deletes the mail of before it reaches any mailbox, with Unblock on each. Read from
//! the SDK's store (`sender_actions`), which Proton's events keep: opening the form asks Proton nothing; each Unblock
//! is one request. An address is blocked from a message (Block Sender…); a domain blocked at Proton's web app is
//! listed, and left to the web app to lift.

use cera_wire::views::SettingsRow;

use super::Rows;
use crate::sender_actions::Blocked as Entry;

pub const TITLE: &str = "Blocked Senders";
pub const MEANING: &str = "Proton deletes what these addresses send, before it reaches any mailbox";
pub const NONE: &str = "No blocked senders";
pub const DOMAIN_MEANING: &str = "Blocked at Proton's web app; lift it there";
pub const UNBLOCK: &str = "Unblock";

/// The key of an address's Unblock.
const UNBLOCK_KEY: &str = "unblock/";

pub fn unblocked_words(address: &str) -> String {
    format!("{address} unblocked")
}

pub fn not_unblocked_words(address: &str, problem: &str) -> String {
    format!("Could not unblock {address}: {problem}")
}

pub fn not_read_words(problem: &str) -> String {
    format!("Could not read the list: {problem}")
}

/// The account's blocked list.
pub struct Blocked {
    pub list: Vec<Entry>,
    /// Why the list could not be read, in words.
    pub unread: Option<String>,
}

impl Blocked {
    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group(TITLE);
        if let Some(problem) = &self.unread {
            rows.said("unread", &not_read_words(problem));
            return rows.finish();
        }
        rows.said("about", MEANING);
        if self.list.is_empty() {
            rows.said("none", NONE);
        }
        for entry in &self.list {
            match &entry.address {
                Some(address) => {
                    rows.press(&format!("{UNBLOCK_KEY}{address}"), address, "", UNBLOCK, false, None);
                }
                None => {
                    rows.row(&format!("domain/{}", entry.title()), &entry.title(), DOMAIN_MEANING, cera_wire::views::Control::Note { words: String::new() });
                }
            }
        }
        rows.finish()
    }

    /// The address a press names, where it is an Unblock.
    pub fn unblock_of(key: &str) -> Option<&str> {
        key.strip_prefix(UNBLOCK_KEY)
    }

    /// The list without `address`, after it was unblocked.
    pub fn without(&mut self, address: &str) {
        self.list.retain(|entry| entry.address.as_deref() != Some(address));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_wire::views::Control;

    #[test]
    fn each_address_has_unblock_and_a_domain_is_left_to_the_web_app() {
        let mut form = Blocked {
            list: vec![
                Entry { address: Some("spam@example.com".to_owned()), domain: None },
                Entry { address: None, domain: Some("bad.example".to_owned()) },
            ],
            unread: None,
        };
        let rows = form.rows(3);
        let unblock = rows.iter().find(|row| row.title == "spam@example.com").expect("a row for the address");
        assert_eq!(unblock.setting, "rules/3/unblock/spam@example.com");
        assert!(matches!(&unblock.slots[0].control, Control::Button { title, act: None, .. } if title == "Unblock"));
        assert_eq!(Blocked::unblock_of("unblock/spam@example.com"), Some("spam@example.com"));
        let domain = rows.iter().find(|row| row.title == "Everyone at bad.example").expect("a row for the domain");
        assert_eq!(domain.meaning, DOMAIN_MEANING);
        assert!(!matches!(&domain.slots[0].control, Control::Button { .. }), "no Unblock for a domain");

        form.without("spam@example.com");
        assert!(form.rows(3).iter().all(|row| row.title != "spam@example.com"));
        form.without("not-there@example.com");
        form.list.clear();
        assert!(form.rows(3).iter().any(|row| row.meaning == NONE), "an empty list says so");
    }

    #[test]
    fn a_list_that_could_not_be_read_says_why_and_offers_nothing() {
        let form = Blocked { list: vec![Entry { address: Some("a@example.com".to_owned()), domain: None }], unread: Some("Offline".to_owned()) };
        let rows = form.rows(1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].meaning, "Could not read the list: Offline");
    }
}
