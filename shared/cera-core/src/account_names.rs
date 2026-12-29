//! What the person calls each account, and the tint it may carry (DESIGN.md, "Information architecture", Accounts):
//! the label shown where accounts are told apart, a row's end in a merged list, a message's head, the composer's
//! title, the sidebar's section. It is the account's primary address until the person names the account ("Work",
//! "Private"); a display name does not do, since one person's accounts often share it (maintainer, 2026-12-26).
//!
//! The names are kept on this computer, never at Proton, in `account-names.json` in the data folder, so they pass
//! ARCHITECTURE.md's test "What Cera may keep itself": a name is a view of an account Proton keeps, and nothing is
//! lost if the file is. Every account is a key (AGENTS.md): one entry per Proton user ID, none for an account the
//! person has not named.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::core::Account;

/// The file's name in the data folder.
pub const FILE: &str = "account-names.json";

/// The longest name kept, in characters: a label sits at a row's end and in a title.
pub const LONGEST: usize = 24;

/// An account's tint: a few colours chosen to stay apart from Proton's label colours and to read on both the light
/// and the dark style as text. Off by default, so it never competes with label colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tint {
    Blue,
    Teal,
    Green,
    Orange,
    Red,
    Purple,
}

impl Tint {
    pub const ALL: [Tint; 6] = [Tint::Blue, Tint::Teal, Tint::Green, Tint::Orange, Tint::Red, Tint::Purple];

    pub fn title(self) -> &'static str {
        match self {
            Tint::Blue => "Blue",
            Tint::Teal => "Teal",
            Tint::Green => "Green",
            Tint::Orange => "Orange",
            Tint::Red => "Red",
            Tint::Purple => "Purple",
        }
    }

    /// The colour as `#rrggbb`, for the mark that stands for the account (never for text): GNOME's palette (Adwaita's
    /// blue 3 and its siblings), each moved along its lightness to the value that is at least 3:1 against every
    /// background of the light and dark styles (white to #ebebeb, #242424 to #303030), WCAG's bar for a graphic.
    pub fn hex(self) -> &'static str {
        match self {
            Tint::Blue => "#3081e3",
            Tint::Teal => "#208a9d",
            Tint::Green => "#388f47",
            Tint::Orange => "#d65a00",
            Tint::Red => "#e84048",
            Tint::Purple => "#ac64c4",
        }
    }
}

/// Why a name is not kept.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("another account is named that already")]
    Taken,
    #[error("a name of at most {LONGEST} characters")]
    TooLong,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tint: Option<Tint>,
}

/// The names and tints kept, by Proton user ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountNames {
    #[serde(default)]
    accounts: BTreeMap<String, Entry>,
}

impl AccountNames {
    /// What is kept at `path`: nothing where there is no file, or it cannot be read (a file edited by hand costs the
    /// names, never the accounts).
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
    }

    /// Keeps the names at `path`, whole or not at all: written beside it, then put in its place.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }

    /// The name the person gave the account, if they have.
    pub fn name(&self, user_id: &str) -> Option<&str> {
        self.accounts.get(user_id).map(|entry| entry.name.as_str()).filter(|name| !name.is_empty())
    }

    pub fn tint(&self, user_id: &str) -> Option<Tint> {
        self.accounts.get(user_id).and_then(|entry| entry.tint)
    }

    /// Names the account, or takes the name away with an empty one (its label is then its primary address). A name is
    /// trimmed; no two accounts share one, compared without case, since a label that does not tell accounts apart
    /// does nothing.
    pub fn set_name(&mut self, user_id: &str, name: &str) -> Result<(), NameError> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.chars().count() > LONGEST {
            return Err(NameError::TooLong);
        }
        let lowered = name.to_lowercase();
        if !name.is_empty()
            && self.accounts.iter().any(|(other, entry)| other != user_id && entry.name.to_lowercase() == lowered)
        {
            return Err(NameError::Taken);
        }
        self.entry(user_id).name = name;
        self.tidy(user_id);
        Ok(())
    }

    pub fn set_tint(&mut self, user_id: &str, tint: Option<Tint>) {
        self.entry(user_id).tint = tint;
        self.tidy(user_id);
    }

    /// Forgets the account (signed out): its name and tint go with it.
    pub fn forget(&mut self, user_id: &str) {
        self.accounts.remove(user_id);
    }

    fn entry(&mut self, user_id: &str) -> &mut Entry {
        self.accounts.entry(user_id.to_owned()).or_default()
    }

    fn tidy(&mut self, user_id: &str) {
        if self.accounts.get(user_id).is_some_and(|entry| *entry == Entry::default()) {
            self.accounts.remove(user_id);
        }
    }

    /// The label of `account`: its name when it has one, else its primary address, else the name Proton gave at
    /// sign-in.
    pub fn label(&self, account: &Account) -> String {
        self.name(&account.user_id).map(str::to_owned).unwrap_or_else(|| address_label(account))
    }
}

/// The label an account has before it is named: its primary address; the name given at sign-in until Proton has
/// given the address.
pub fn address_label(account: &Account) -> String {
    account.address.clone().filter(|address| !address.trim().is_empty()).unwrap_or_else(|| account.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(user_id: &str, address: Option<&str>) -> Account {
        Account { user_id: user_id.to_owned(), name: "jane".to_owned(), display_name: Some("Jane".to_owned()), address: address.map(str::to_owned) }
    }

    #[test]
    fn an_account_is_labelled_by_its_address_until_named() {
        let mut names = AccountNames::default();
        let jane = account("a", Some("jane@proton.me"));
        assert_eq!(names.label(&jane), "jane@proton.me");
        names.set_name("a", "  Work  ").unwrap();
        assert_eq!(names.label(&jane), "Work");
        names.set_name("a", "").unwrap();
        assert_eq!(names.label(&jane), "jane@proton.me");
        assert_eq!(names, AccountNames::default(), "an empty entry is not kept");
        assert_eq!(names.label(&account("b", None)), "jane", "the name given at sign-in until Proton gives the address");
    }

    #[test]
    fn no_two_accounts_share_a_name() {
        let mut names = AccountNames::default();
        names.set_name("a", "Work").unwrap();
        assert_eq!(names.set_name("b", "work"), Err(NameError::Taken));
        assert_eq!(names.set_name("a", "WORK"), Ok(()), "an account may change its own name's case");
        assert_eq!(names.set_name("b", &"x".repeat(LONGEST + 1)), Err(NameError::TooLong));
    }

    #[test]
    fn names_are_trimmed_and_counted_in_characters() {
        let mut names = AccountNames::default();
        names.set_name("a", " \t Work \n  Private  ").unwrap();
        assert_eq!(names.name("a"), Some("Work Private"));
        names.set_name("a", " \t\n ").unwrap();
        assert_eq!(names.label(&account("a", Some("jane@proton.me"))), "jane@proton.me");

        let longest = "æ".repeat(LONGEST);
        names.set_name("a", &longest).unwrap();
        assert_eq!(names.name("a"), Some(longest.as_str()), "the limit counts characters, not bytes");
        assert_eq!(names.set_name("a", &format!("{longest}æ")), Err(NameError::TooLong));
        assert_eq!(names.name("a"), Some(longest.as_str()), "a refused name does not replace the kept one");
    }

    #[test]
    fn danish_names_fold_case_and_survive_the_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let mut names = AccountNames::default();
        names.set_name("a", "  Ærø \t Å  ").unwrap();
        assert_eq!(names.name("a"), Some("Ærø Å"));
        assert_eq!(names.set_name("b", "ærø å"), Err(NameError::Taken));
        names.save(&path).unwrap();
        let read = AccountNames::load(&path);
        assert_eq!(read.name("a"), Some("Ærø Å"));
        assert_eq!(read.name("b"), None);
    }

    #[test]
    fn a_kept_name_needs_no_open_account_and_forget_removes_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let mut names = AccountNames::default();
        names.set_name("former", "Work").unwrap();
        names.save(&path).unwrap();
        let mut kept = AccountNames::load(&path);
        assert_eq!(kept.name("former"), Some("Work"), "the file is keyed by user ID, not by an open account");
        kept.forget("former");
        assert_eq!(kept.name("former"), None, "sign-out cleanup is explicit");
    }

    #[test]
    fn a_tint_stays_with_the_account_and_goes_with_it() {
        let mut names = AccountNames::default();
        names.set_tint("a", Some(Tint::Teal));
        assert_eq!(names.tint("a"), Some(Tint::Teal));
        assert_eq!(names.name("a"), None);
        names.forget("a");
        assert_eq!(names.tint("a"), None);
    }

    /// The relative luminance of `#rrggbb` (WCAG 2).
    fn luminance(hex: &str) -> f64 {
        let channel = |at: usize| {
            let value = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).expect("hex")) / 255.0;
            if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
    }

    /// A tint's mark passes 3:1 against the light and the dark style's backgrounds, so it reads in both.
    #[test]
    fn every_tint_passes_contrast_on_light_and_dark() {
        for tint in Tint::ALL {
            for ground in ["#ffffff", "#fafafa", "#ebebeb", "#242424", "#2d2d2d", "#303030"] {
                let (a, b) = (luminance(tint.hex()), luminance(ground));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 3.0, "{} on {ground} is {ratio:.2}", tint.title());
            }
        }
    }

    #[test]
    fn every_tint_is_kept_and_an_unknown_tint_reads_as_no_names() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        for (tint, title, hex, word) in [
            (Tint::Blue, "Blue", "#3081e3", "blue"),
            (Tint::Teal, "Teal", "#208a9d", "teal"),
            (Tint::Green, "Green", "#388f47", "green"),
            (Tint::Orange, "Orange", "#d65a00", "orange"),
            (Tint::Red, "Red", "#e84048", "red"),
            (Tint::Purple, "Purple", "#ac64c4", "purple"),
        ] {
            assert_eq!(tint.title(), title);
            assert_eq!(tint.hex(), hex);
            let mut names = AccountNames::default();
            names.set_name("a", "Work").unwrap();
            names.set_tint("a", Some(tint));
            names.save(&path).unwrap();
            let read = AccountNames::load(&path);
            assert_eq!(read.name("a"), Some("Work"));
            assert_eq!(read.tint("a"), Some(tint));
            let json = std::fs::read_to_string(&path).expect("the file");
            assert!(json.contains(&format!("\"tint\": \"{word}\"")), "{json}");
        }

        std::fs::write(&path, br#"{"accounts":{"a":{"name":"Work","tint":"chartreuse"}}}"#).unwrap();
        assert_eq!(AccountNames::load(&path), AccountNames::default(), "an unreadable file costs the names, never the accounts");
    }

    #[test]
    fn names_are_kept_in_a_file_and_read_back() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        assert_eq!(AccountNames::load(&path), AccountNames::default(), "no file yet");
        let mut names = AccountNames::default();
        names.set_name("a", "Work").unwrap();
        names.set_tint("a", Some(Tint::Orange));
        names.save(&path).unwrap();
        assert_eq!(AccountNames::load(&path), names);
        std::fs::write(&path, b"").unwrap();
        assert_eq!(AccountNames::load(&path), AccountNames::default(), "an empty file is no names");
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(AccountNames::load(&path), AccountNames::default());
    }
}
