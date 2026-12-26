//! One of the composer's recipient fields, To, Cc or Bcc: for now a plain entry taking addresses separated by commas
//! (or semicolons), read into the draft's list. Recipients as tokens with Proton's encryption state replace what is
//! inside (DESIGN.md, "The composer"); the composer knows a field only by what is here.

use adw::prelude::*;

/// A recipient field.
#[derive(Clone)]
pub struct Recipients {
    entry: gtk::Entry,
}

impl Recipients {
    /// A field named `name` for the screen reader ("To", "Cc", "Bcc").
    pub fn new(name: &str) -> Self {
        let entry = gtk::Entry::builder().hexpand(true).has_frame(false).input_purpose(gtk::InputPurpose::Email).build();
        entry.update_property(&[gtk::accessible::Property::Label(name)]);
        Self { entry }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.entry.upcast_ref()
    }

    /// The addresses written, each once, in order.
    pub fn addresses(&self) -> Vec<String> {
        parse(&self.entry.text())
    }

    pub fn set_addresses(&self, addresses: &[String]) {
        self.entry.set_text(&addresses.join(", "));
    }

    /// Calls `changed` each time what the field says changes.
    pub fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.entry.connect_changed(move |_| changed());
    }

    pub fn grab_focus(&self) {
        self.entry.grab_focus();
    }
}

/// The addresses in what a field says: split at commas and semicolons, trimmed, a name's angle brackets taken off
/// ("Anna <anna@example.com>"), each once. Only what looks like an address (something, "@", something) is taken:
/// one being typed is not a recipient yet.
pub fn parse(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for part in text.split([',', ';']) {
        let part = part.trim();
        let address = match (part.rfind('<'), part.ends_with('>')) {
            (Some(open), true) => &part[open + 1..part.len() - 1],
            _ => part,
        }
        .trim();
        let looks_like = address
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty() && !address.contains(char::is_whitespace));
        if looks_like && !found.iter().any(|known| known.eq_ignore_ascii_case(address)) {
            found.push(address.to_owned());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_as_written() {
        assert_eq!(parse("anna@example.com, Bo <bo@example.org>; anna@EXAMPLE.com"), ["anna@example.com", "bo@example.org"]);
        assert_eq!(parse(" , anna@, @x, half typed, c@d"), ["c@d"]);
        assert!(parse("").is_empty());
    }
}
