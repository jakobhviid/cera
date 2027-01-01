//! Signatures (DESIGN.md, "Settings and Preferences", Accounts; "The composer": "Signatures per address from
//! Proton"): the addresses the account sends from, each with the first line of its signature, and one address's
//! signature as lines to write and Save, or, for a signature with more than lines in it, what it is and Edit on
//! Proton…. Read from the SDK's store (`signatures`): opening asks Proton nothing; a Save is one request.

use cera_wire::messages::Value;
use cera_wire::views::SettingsRow;

use super::{Rows, text_of};
use crate::account_pages::AccountPage;
pub use crate::signatures::{AddressSignature, to_html};

pub const TITLE: &str = "Signatures";
pub const MEANING: &str = "Added to the end of a new message from each address. Kept in your Proton account, the same on every device.";
pub const NONE: &str = "No signature";
pub const FORMATTED: &str = "Formatted on Proton’s page";
pub const EDIT: &str = "Edit…";
pub const PLAIN_LINES: &str = "Plain lines. Links, pictures and styling are written on Proton’s page.";
pub const RICH: &str = "This signature has formatting, links or pictures, which Cera shows as they are but does not edit. Proton’s page does.";
pub const SAVE: &str = "Save";
pub const SAVED: &str = "Signature saved";

pub fn not_saved_words(problem: &str) -> String {
    format!("The signature could not be saved: {problem}")
}

/// The first line of a signature, for under its address.
pub fn summary(signature: &AddressSignature) -> String {
    let line = match signature.text() {
        Some(text) => text.lines().find(|line| !line.trim().is_empty()).map(str::to_owned),
        None => Some(FORMATTED.to_owned()),
    };
    line.unwrap_or_else(|| NONE.to_owned())
}

/// The account's addresses, each with its signature.
pub struct Signatures {
    pub list: Vec<AddressSignature>,
}

impl Signatures {
    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group(TITLE);
        rows.said("about", MEANING);
        for signature in &self.list {
            rows.opens(&format!("address/{}", signature.address_id), &signature.email, &summary(signature), EDIT, &format!("open:signature:{}", signature.address_id), None);
        }
        rows.finish()
    }
}

/// One address's signature.
pub struct Signature {
    pub address: AddressSignature,
    /// The lines as typed, where the signature is lines; none where it holds more.
    pub text: Option<String>,
}

impl Signature {
    pub fn new(address: AddressSignature) -> Self {
        let text = address.text();
        Self { address, text }
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group(self.address.email.clone());
        match &self.text {
            Some(text) => {
                rows.area("text", &format!("Signature of {}", self.address.email), PLAIN_LINES, text, false);
                rows.opens("proton", "Edit on Proton…", "", "Edit on Proton…", "open-url", Some(AccountPage::Addresses.url()));
                let changed = self.html() != self.address.html;
                if changed {
                    rows.save(SAVE);
                }
            }
            None => {
                rows.said("rich", RICH);
                rows.opens("proton", "Edit on Proton…", "", "Edit on Proton…", "open-url", Some(AccountPage::Addresses.url()));
            }
        }
        rows.finish()
    }

    /// The HTML Save sends.
    pub fn html(&self) -> String {
        to_html(self.text.as_deref().unwrap_or_default())
    }

    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match (key, &self.text) {
            ("text", Some(_)) => {
                self.text = Some(text_of(value)?.to_owned());
                Ok(())
            }
            _ => Err("That is not a control of this form.".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_wire::views::Control;

    fn address(html: &str) -> AddressSignature {
        AddressSignature { address_id: "a1".to_owned(), email: "me@example.com".to_owned(), display_name: "Me".to_owned(), html: html.to_owned() }
    }

    #[test]
    fn each_address_says_the_first_line_of_its_signature_or_that_it_has_none() {
        assert_eq!(summary(&address("")), NONE);
        assert_eq!(summary(&address("<br>Best<br>Me")), "Best");
        assert_eq!(summary(&address("<a href=\"x\">Me</a>")), FORMATTED);
        let rows = Signatures { list: vec![address("Best<br>Me")] }.rows(2);
        let row = rows.iter().find(|row| row.title == "me@example.com").expect("a row for the address");
        assert_eq!(row.meaning, "Best");
        assert!(matches!(&row.slots[0].control, Control::Button { act: Some(act), .. } if act == "open:signature:a1"));
    }

    #[test]
    fn a_signature_of_lines_is_edited_and_saved_only_once_changed_and_one_with_more_is_left_to_proton() {
        let mut form = Signature::new(address("Best<br>Me"));
        assert!(form.rows(5).iter().all(|row| row.key != "rules:save"), "nothing to save yet");
        form.set("text", &Value::Text("Best\nMe & you".to_owned())).expect("kept");
        assert_eq!(form.html(), "Best<br>Me &amp; you");
        assert!(form.rows(5).iter().any(|row| row.key == "rules:save"));
        // Back to what it was: nothing to save.
        form.set("text", &Value::Text("Best\nMe\n".to_owned())).expect("kept");
        assert!(form.rows(5).iter().all(|row| row.key != "rules:save"));

        let mut rich = Signature::new(address("<b>Best</b>"));
        assert!(rich.rows(5).iter().any(|row| row.meaning == RICH));
        assert!(rich.set("text", &Value::Text("x".to_owned())).is_err(), "Cera never takes from a signature what it cannot show");
    }
}
