//! What the sign-in page says, every word of it (DESIGN.md, "Sign-in and accounts"), for GNOME's page
//! (`linux/cera/src/sign_in.rs`) and the Mac's sign-in window (through `remote`, `View::Pages` and the sign-in's
//! messages), so the two say the same: the first page, the waiting page with its code, the end after nine minutes,
//! and an account added that Cera has already.

use cera_wire::messages::{Offer, Page};

use crate::core::Account;

/// The name the sign-in and its notice call an account by: its display name, else its name.
pub fn shown_name(account: &Account) -> String {
    account.display_name.clone().filter(|name| !name.trim().is_empty()).unwrap_or_else(|| account.name.clone())
}

/// The notice over a window's content while Proton has signed accounts out: "Jane Doe must sign in again", with
/// Sign In….
pub fn signed_out_notice(names: &[String]) -> String {
    format!("{} must sign in again", names.join(", "))
}

/// The first page's heading: signing a new account in, or ones Proton signed out in again.
pub fn start_title(signed_out: &[String]) -> &'static str {
    if signed_out.is_empty() { "Sign In to Proton" } else { "Sign In Again" }
}

/// The first page's line, naming the accounts that must sign in again.
pub fn start_words(signed_out: &[String]) -> String {
    match signed_out {
        [] => "Cera opens Proton’s sign-in page in your browser. Your password stays with Proton.".to_owned(),
        names => format!("{} needs to sign in again. Cera opens Proton’s sign-in page in your browser.", names.join(", ")),
    }
}

/// The first page's button.
pub const SIGN_IN: &str = "Sign In…";

/// The waiting page's heading, over the code.
pub const WAITING_TITLE: &str = "Check that Proton’s page shows this code";

/// Beside the spinner while Proton is asked.
pub const WAITING: &str = "Waiting for Proton…";

pub const OPEN_AGAIN: &str = "Open the Page Again";
pub const COPY_LINK: &str = "Copy Link";
pub const CANCEL: &str = "Cancel";

/// Said once the link is copied (GNOME's toast).
pub const LINK_COPIED: &str = "Link copied";

/// The code as a screen reader says it: each character apart.
pub fn spoken_code(code: &str) -> String {
    format!("Sign-in code {}", code.chars().map(String::from).collect::<Vec<_>>().join(" "))
}

/// After nine minutes, the length of Proton's request.
pub const ENDED_TITLE: &str = "The sign-in request ended.";
pub const ENDED_WORDS: &str = "Proton keeps a sign-in request for nine minutes. Start again for a new code.";
pub const START_AGAIN: &str = "Start Again";

/// An account added that Cera has already: it keeps the session it had.
pub const ALREADY_TITLE: &str = "Already in Cera";

pub fn already_words(label: &str) -> String {
    format!("{label} is signed in to Cera already, so nothing was added.")
}

pub const OK: &str = "OK";
pub const SHOW_ACCOUNT: &str = "Show Account";

/// The browser would not open.
pub const NO_BROWSER: &str = "Cera could not open the browser";

/// The names of the acts a page's button asks of the app itself ([`Offer::act`]), beside the core's commands.
pub mod act {
    /// Begin signing in (the app asks the core: `ToCore::SignIn`).
    pub const SIGN_IN: &str = "sign-in";
    /// Open Proton's page in the browser again, from the front.
    pub const OPEN_PAGE: &str = "open-page";
    /// Copy the page's address.
    pub const COPY_LINK: &str = "copy-link";
    /// Cancel the sign-in waiting (`ToCore::CancelSignIn`).
    pub const CANCEL: &str = "cancel-sign-in";
    /// Show the account named.
    pub const SHOW_ACCOUNT: &str = "show-account";
    /// Close what shows the page.
    pub const CLOSE: &str = "close";
    /// Copy what happened, for a report.
    pub const COPY_TROUBLESHOOTING: &str = "copy-troubleshooting";
}

fn offer(title: &str, act: &str, suggested: bool) -> Offer {
    Offer { title: title.to_owned(), act: Some(act.to_owned()), suggested, ..Offer::default() }
}

/// The first page, as the wire carries it: its heading, its line and Sign In….
pub fn start_page(signed_out: &[String]) -> Page {
    Page {
        kind: Some("sign-in".to_owned()),
        title: Some(start_title(signed_out).to_owned()),
        words: start_words(signed_out),
        offers: vec![offer(SIGN_IN, act::SIGN_IN, true)],
    }
}

/// The notice naming the accounts Proton signed out, with Sign In…; none while every account is open.
pub fn signed_out_page(names: &[String]) -> Option<Page> {
    (!names.is_empty()).then(|| Page {
        kind: Some("signed-out".to_owned()),
        title: None,
        words: signed_out_notice(names),
        offers: vec![offer(SIGN_IN, act::SIGN_IN, false)],
    })
}

/// The waiting page, over the code: Open the Page Again, Copy Link and Cancel.
pub fn waiting_page() -> Page {
    Page {
        kind: Some("waiting".to_owned()),
        title: Some(WAITING_TITLE.to_owned()),
        words: WAITING.to_owned(),
        offers: vec![offer(OPEN_AGAIN, act::OPEN_PAGE, true), offer(COPY_LINK, act::COPY_LINK, false), offer(CANCEL, act::CANCEL, false)],
    }
}

/// A sign-in that ended without an account: after nine minutes its own page with Start Again; else the first page
/// again with what went wrong in its line (GNOME shows the first page and says it in a toast).
pub fn ended_page(timed_out: bool, words: &str, signed_out: &[String]) -> Page {
    if timed_out {
        return Page {
            kind: Some("ended".to_owned()),
            title: Some(ENDED_TITLE.to_owned()),
            words: ENDED_WORDS.to_owned(),
            offers: vec![offer(START_AGAIN, act::SIGN_IN, true)],
        };
    }
    Page { words: words.to_owned(), ..start_page(signed_out) }
}

/// An account already in Cera, by its label: OK, and Show Account.
pub fn already_page(label: &str) -> Page {
    Page {
        kind: Some("already".to_owned()),
        title: Some(ALREADY_TITLE.to_owned()),
        words: already_words(label),
        offers: vec![offer(OK, act::CLOSE, false), offer(SHOW_ACCOUNT, act::SHOW_ACCOUNT, true)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_page_names_who_must_sign_in_again() {
        assert_eq!(start_title(&[]), "Sign In to Proton");
        assert_eq!(start_words(&[]), "Cera opens Proton’s sign-in page in your browser. Your password stays with Proton.");
        let names = ["Work".to_owned(), "jane@example.com".to_owned()];
        assert_eq!(start_title(&names), "Sign In Again");
        assert_eq!(start_words(&names), "Work, jane@example.com needs to sign in again. Cera opens Proton’s sign-in page in your browser.");
    }

    #[test]
    fn the_pages_offer_what_the_page_does() {
        let titles = |page: Page| page.offers.into_iter().map(|offer| (offer.title, offer.act.unwrap_or_default())).collect::<Vec<_>>();
        assert_eq!(titles(start_page(&[])), [("Sign In…".to_owned(), "sign-in".to_owned())]);
        let waiting = titles(waiting_page());
        assert_eq!(waiting.iter().map(|(title, _)| title.as_str()).collect::<Vec<_>>(), ["Open the Page Again", "Copy Link", "Cancel"]);
        let ended = ended_page(true, "", &[]);
        assert_eq!((ended.title.as_deref(), ended.offers[0].title.as_str()), (Some("The sign-in request ended."), "Start Again"));
        let failed = ended_page(false, "Proton could not be reached.", &[]);
        assert_eq!((failed.title.as_deref(), failed.words.as_str()), (Some("Sign In to Proton"), "Proton could not be reached."));
        assert_eq!(already_page("Work").words, "Work is signed in to Cera already, so nothing was added.");
        assert_eq!(spoken_code("AB12"), "Sign-in code A B 1 2");
        assert_eq!(signed_out_page(&[]), None);
        assert_eq!(signed_out_page(&["Jane Doe".to_owned()]).expect("a notice").words, "Jane Doe must sign in again");
    }
}
