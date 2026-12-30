//! What a window shows when the keyring will not give the key to the accounts as Cera starts (DESIGN.md, "Keyring
//! trouble at the start"; docs/design/mac.md, 3.9): what is wrong in plain words, and the ways on. The words are the
//! core's, so GNOME's page (`linux/cera`, `keyring_page`) and the Mac's (each app's window, from the core process's
//! [`crate::remote`] page) say the same; only where the key is kept is named for the platform.

use crate::keyring::Trouble;

/// Where the platform keeps the key: GNOME's and KDE Plasma's keyring, or the Mac's Keychain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper {
    Keyring,
    /// The data-protection Keychain: it asks the person nothing, so there is no Unlock to offer
    /// (docs/design/mac-process-model.md, 6).
    Keychain,
}

/// The page for one trouble.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TroublePage {
    pub title: &'static str,
    pub description: String,
    /// Unlock is offered: the keyring has a prompt of its own, and did not answer with the key.
    pub unlock: bool,
    /// Remove Account… is offered: at once where the keyring answered without the key, from the second try in a row
    /// otherwise; only with accounts kept.
    pub way_out: bool,
}

/// The page for `trouble` met on try `tries` in a row, with `accounts` kept on this computer; `problem` is what the
/// keyring said, for a failure of its own.
#[must_use]
pub fn page(keeper: Keeper, trouble: Trouble, problem: &str, tries: u32, accounts: usize) -> TroublePage {
    let answered = matches!(trouble, Trouble::Missing | Trouble::Unreadable);
    let (title, mut description) = words(keeper, trouble, problem);
    let way_out = accounts > 0 && (answered || tries >= 2);
    if way_out && !answered {
        description.push_str(if accounts == 1 {
            " If it keeps failing, remove the account from Cera and sign in again."
        } else {
            " If it keeps failing, remove the accounts from Cera and sign in again."
        });
    }
    TroublePage { title, description, unlock: keeper == Keeper::Keyring && !answered, way_out }
}

/// Remove Account…'s title, for `accounts` kept.
#[must_use]
pub fn remove_title(accounts: usize) -> &'static str {
    if accounts == 1 { "Remove Account…" } else { "Remove Accounts…" }
}

/// The question Remove asks first: its heading and body, and its button's title.
#[must_use]
pub fn confirmation(keeper: Keeper, accounts: usize) -> (&'static str, &'static str, &'static str) {
    match (accounts == 1, keeper) {
        (true, _) => (
            "Remove the Account From This Computer?",
            "Cera forgets the account and its mail, calendars and contacts kept on this computer. Nothing at Proton is \
             deleted: sign in again to add it back.",
            "Remove Account",
        ),
        (false, Keeper::Keyring) => (
            "Remove the Accounts From This Computer?",
            "Cera forgets every account kept on this computer and their mail, calendars and contacts kept here: one key \
             in the keyring opens them all. Nothing at Proton is deleted: sign in again to add each back.",
            "Remove Accounts",
        ),
        (false, Keeper::Keychain) => (
            "Remove the Accounts From This Computer?",
            "Cera forgets every account kept on this computer and their mail, calendars and contacts kept here: one key \
             in the Keychain opens them all. Nothing at Proton is deleted: sign in again to add each back.",
            "Remove Accounts",
        ),
    }
}

/// The page's title and description for `trouble`.
fn words(keeper: Keeper, trouble: Trouble, problem: &str) -> (&'static str, String) {
    let kept = match keeper {
        Keeper::Keyring => "Cera keeps the key to your accounts in the keyring (the login keyring on GNOME, KWallet on KDE Plasma).",
        Keeper::Keychain => "Cera keeps the key to your accounts in this Mac's Keychain.",
    };
    match (keeper, trouble) {
        (Keeper::Keyring, Trouble::Locked) => ("The Keyring Is Locked", format!("{kept} Unlock it to open your mail.")),
        // The data-protection Keychain is locked only until the Mac is unlocked once after it starts.
        (Keeper::Keychain, Trouble::Locked) => {
            ("The Keychain Is Locked", format!("{kept} It opens once this Mac is unlocked: try again then."))
        }
        (Keeper::Keyring, Trouble::NoAnswer) => (
            "The Keyring Did Not Answer",
            format!("{kept} It did not answer in time. Unlock it, or try again in a moment."),
        ),
        (Keeper::Keychain, Trouble::NoAnswer) => {
            ("The Keychain Did Not Answer", format!("{kept} It did not answer in time. Try again in a moment."))
        }
        (_, Trouble::Missing) => (
            "The Key to Your Accounts Is Missing",
            format!(
                "The {} answered, but the key Cera keeps there for your accounts is gone, so they cannot be opened on \
                 this computer. Remove them from Cera, then sign in again to add each back.",
                keeper.name()
            ),
        ),
        (_, Trouble::Unreadable) => (
            "The Key to Your Accounts Cannot Be Read",
            format!(
                "The {} answered, but what it holds for Cera is not the key to your accounts, so they cannot be opened \
                 on this computer. Remove them from Cera, then sign in again to add each back.",
                keeper.name()
            ),
        ),
        (Keeper::Keyring, Trouble::Failed) => ("The Keyring Could Not Be Used", format!("{kept} It said: {}", said(problem))),
        (Keeper::Keychain, Trouble::Failed) => ("The Keychain Could Not Be Used", format!("{kept} It said: {}", said(problem))),
    }
}

impl Keeper {
    const fn name(self) -> &'static str {
        match self {
            Self::Keyring => "keyring",
            Self::Keychain => "Keychain",
        }
    }
}

/// What the keyring said, without Cera's own words around it.
fn said(problem: &str) -> &str {
    problem.rsplit_once("the keyring failed: ").map_or(problem, |(_, said)| said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnomes_words_and_the_macs_name_their_keeper() {
        let locked = page(Keeper::Keyring, Trouble::Locked, "", 1, 1);
        assert_eq!(locked.title, "The Keyring Is Locked");
        assert!(locked.unlock && !locked.way_out, "Unlock, and no way out at the first try");
        let mac = page(Keeper::Keychain, Trouble::Locked, "", 1, 1);
        assert_eq!(mac.title, "The Keychain Is Locked");
        assert!(!mac.unlock, "the data-protection Keychain has no prompt to show");
        assert!(mac.description.starts_with("Cera keeps the key to your accounts in this Mac's Keychain."));
    }

    #[test]
    fn the_way_out_is_offered_at_once_for_a_key_gone_and_from_the_second_try_otherwise() {
        let missing = page(Keeper::Keychain, Trouble::Missing, "", 1, 2);
        assert!(missing.way_out && !missing.unlock);
        assert!(missing.description.starts_with("The Keychain answered"), "{}", missing.description);
        let twice = page(Keeper::Keyring, Trouble::NoAnswer, "", 2, 1);
        assert!(twice.way_out);
        assert!(twice.description.ends_with("remove the account from Cera and sign in again."));
        assert!(!page(Keeper::Keyring, Trouble::NoAnswer, "", 2, 0).way_out, "never with no account kept");
        let failed = page(Keeper::Keyring, Trouble::Failed, "the keyring failed: no bus", 1, 1);
        assert!(failed.description.ends_with("It said: no bus"));
        assert_eq!(remove_title(2), "Remove Accounts…");
    }
}
