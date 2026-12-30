//! The pages of Proton's account settings that Cera opens in the browser rather than do itself (DESIGN.md, "Sign-in
//! and accounts": "Password-scoped actions open Proton's page"): a change of password, two-factor and recovery methods
//! asks for the password, and the password and every kind of second factor stay with Proton. Cera never shows a
//! password field. The addresses follow the web app's own settings paths (WebClients, `packages/components`: the mail
//! settings' `/account-password`, `/recovery` and `/identity-addresses`), as `account.proton.me/{app}/{path}`.

/// A page of Proton's account settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountPage {
    /// The password, and two-factor authentication.
    Password,
    /// The recovery methods: the phone, the email, the recovery phrase.
    Recovery,
    /// The addresses, their names and signatures with all of Proton's formatting.
    Addresses,
}

impl AccountPage {
    /// The pages Security lists, in order.
    pub const SECURITY: [AccountPage; 2] = [AccountPage::Password, AccountPage::Recovery];

    pub fn title(self) -> &'static str {
        match self {
            AccountPage::Password => "Password and Two-Factor Authentication…",
            AccountPage::Recovery => "Recovery Methods…",
            AccountPage::Addresses => "Edit on Proton…",
        }
    }

    /// What the page is for.
    pub fn meaning(self) -> &'static str {
        match self {
            AccountPage::Password => "Change the password or set up two-factor authentication",
            AccountPage::Recovery => "Set a recovery phone, email or phrase",
            AccountPage::Addresses => "Formatting, links and pictures in a signature",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            AccountPage::Password => "https://account.proton.me/mail/account-password",
            AccountPage::Recovery => "https://account.proton.me/mail/recovery",
            AccountPage::Addresses => "https://account.proton.me/mail/identity-addresses",
        }
    }
}

/// Sign Out…'s question for the account called `who` (DESIGN.md, "Settings and Preferences"): its title, its words, its
/// two buttons. The window asks with no default button, so Return answers nothing and the person must choose; Escape
/// and Cancel leave the account signed in.
pub fn sign_out_question(who: &str) -> (String, String, String, String) {
    (
        format!("Sign out of {who}?"),
        "Its mail, drafts not yet saved to Proton, and its keys leave this computer.".to_owned(),
        "Sign Out".to_owned(),
        "Cancel".to_owned(),
    )
}

/// Remove from This Computer…'s question, for an account Proton had signed out already.
pub fn remove_question(who: &str) -> (String, String, String, String) {
    (
        format!("Remove {who}?"),
        "Proton has signed this account out. Its files and keys leave this computer. You can add it again by signing in.".to_owned(),
        "Remove".to_owned(),
        "Cancel".to_owned(),
    )
}

/// What an account Proton signed out is called on its page and what it says.
pub const SIGNED_OUT: (&str, &str) = ("Signed Out", "Proton ended this account’s session. Its mail is not kept on this computer.");

/// What a window says once it has opened one of Proton's pages.
pub const OPENED: &str = "Opened in your browser";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_page_is_one_of_protons_on_its_own_site() {
        for page in [AccountPage::Password, AccountPage::Recovery, AccountPage::Addresses] {
            let url = url::Url::parse(page.url()).expect("an address");
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some("account.proton.me"));
            assert!(url.path().starts_with("/mail/"), "{url}");
            assert!(page.title().ends_with('…'), "a title that opens a page ends with an ellipsis: {}", page.title());
        }
    }

    #[test]
    fn each_page_has_its_exact_address() {
        let pages = [
            (AccountPage::Password, "https://account.proton.me/mail/account-password"),
            (AccountPage::Recovery, "https://account.proton.me/mail/recovery"),
            (AccountPage::Addresses, "https://account.proton.me/mail/identity-addresses"),
        ];
        for (page, expected) in pages {
            assert_eq!(page.url(), expected);
        }
    }

    #[test]
    fn page_addresses_carry_no_credentials_or_secrets() {
        for page in [AccountPage::Password, AccountPage::Recovery, AccountPage::Addresses] {
            let url = url::Url::parse(page.url()).expect("an address");
            assert!(url.username().is_empty(), "no user name in {url}");
            assert!(url.password().is_none(), "no password in {url}");
            assert_eq!(url.query(), None, "no query or session token in {url}");
            assert_eq!(url.fragment(), None, "no fragment or key in {url}");
        }
    }
}
