//! What the Mail window shows when the keyring will not give the key to the accounts as Cera starts (DESIGN.md,
//! "Keyring trouble at the start"): what is wrong in plain words, Unlock and Try Again, and when it keeps failing the
//! way out, Remove Account, which forgets the accounts on this computer for the person to sign in again. The start's
//! own page says when it waits for the keyring's prompt rather than "Opening…".

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::keyring::Trouble;
use gtk::glib;

thread_local! {
    /// How many times in a row the start has met the keyring's trouble: from the second, the way out is offered too.
    static TRIES: Cell<u32> = const { Cell::new(0) };
}

/// The start opened: the next trouble is a first again.
pub fn opened() {
    TRIES.with(|tries| tries.set(0));
}

/// One more try that met the keyring's trouble; how many in a row.
fn tried() -> u32 {
    TRIES.with(|tries| {
        tries.set(tries.get() + 1);
        tries.get()
    })
}

/// The start's page: "Opening…", and while the keyring's prompt is open, what it waits for.
pub fn opening() -> adw::StatusPage {
    let page = crate::states::waiting("Opening…");
    let weak = page.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
        let Some(page) = weak.upgrade() else { return glib::ControlFlow::Break };
        let prompting = cera_linux::keyring::prompt_open_since().is_some();
        let (title, description) = if prompting {
            ("Waiting for the Keyring", Some("Unlock the keyring in its window to open your mail."))
        } else {
            ("Opening…", None)
        };
        if page.title() != title {
            page.set_title(title);
            page.set_description(description);
        }
        glib::ControlFlow::Continue
    });
    page
}

/// The page's title and description for `trouble`.
fn words(trouble: Trouble, problem: &str) -> (&'static str, String) {
    const KEPT: &str = "Cera keeps the key to your accounts in the keyring (the login keyring on GNOME, KWallet on KDE Plasma).";
    match trouble {
        Trouble::Locked => ("The Keyring Is Locked", format!("{KEPT} Unlock it to open your mail.")),
        Trouble::NoAnswer => (
            "The Keyring Did Not Answer",
            format!("{KEPT} It did not answer in time. Unlock it, or try again in a moment."),
        ),
        Trouble::Missing => (
            "The Key to Your Accounts Is Missing",
            "The keyring answered, but the key Cera keeps there for your accounts is gone, so they cannot be opened on \
             this computer. Remove them from Cera, then sign in again to add each back."
                .to_owned(),
        ),
        Trouble::Unreadable => (
            "The Key to Your Accounts Cannot Be Read",
            "The keyring answered, but what it holds for Cera is not the key to your accounts, so they cannot be opened \
             on this computer. Remove them from Cera, then sign in again to add each back."
                .to_owned(),
        ),
        Trouble::Failed => ("The Keyring Could Not Be Used", format!("{KEPT} It said: {}", said(problem))),
    }
}

/// What the keyring said, without Cera's own words around it.
fn said(problem: &str) -> &str {
    problem.rsplit_once("the keyring failed: ").map_or(problem, |(_, said)| said)
}

/// The page's buttons, for the window to connect.
pub struct Buttons {
    pub unlock: Option<gtk::Button>,
    pub again: gtk::Button,
    /// The way out: offered at once when the keyring answered without the key, and from the second try otherwise; only
    /// with accounts kept.
    pub remove: Option<gtk::Button>,
}

fn button(label: &str, class: Option<&str>) -> gtk::Button {
    let button = gtk::Button::builder().label(label).halign(gtk::Align::Center).build();
    button.add_css_class("pill");
    if let Some(class) = class {
        button.add_css_class(class);
    }
    button
}

/// The page for `trouble` met on try `tries` in a row, with `accounts` kept on this computer.
pub fn page(trouble: Trouble, problem: &str, tries: u32, accounts: usize) -> (adw::StatusPage, Buttons) {
    let answered = matches!(trouble, Trouble::Missing | Trouble::Unreadable);
    let (title, mut description) = words(trouble, problem);
    let way_out = accounts > 0 && (answered || tries >= 2);
    if way_out && !answered {
        description.push_str(if accounts == 1 {
            " If it keeps failing, remove the account from Cera and sign in again."
        } else {
            " If it keeps failing, remove the accounts from Cera and sign in again."
        });
    }
    let page = crate::states::page("dialog-password-symbolic", title, Some(&description));
    let unlock = (!answered).then(|| button("Unlock", Some("suggested-action")));
    let again = button("Try Again", answered.then_some("suggested-action"));
    let remove = way_out.then(|| button(if accounts == 1 { "Remove Account…" } else { "Remove Accounts…" }, Some("destructive-action")));
    let row = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).halign(gtk::Align::Center).build();
    for button in unlock.iter().chain([&again]).chain(remove.iter()) {
        row.append(button);
    }
    page.set_child(Some(&row));
    (page, Buttons { unlock, again, remove })
}

/// Asks before removing, saying what it does; `remove` runs on Remove.
pub fn confirm_removal(parent: &impl IsA<gtk::Widget>, accounts: usize, remove: impl Fn() + 'static) {
    let (heading, body) = confirmation(accounts);
    let dialog = adw::AlertDialog::builder().heading(heading).body(body).build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("remove", if accounts == 1 { "Remove Account" } else { "Remove Accounts" });
    dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let remove = Rc::new(remove);
    dialog.connect_response(None, move |_, response| {
        if response == "remove" {
            remove();
        }
    });
    dialog.present(Some(parent));
}

/// The confirmation's heading and body.
fn confirmation(accounts: usize) -> (&'static str, &'static str) {
    if accounts == 1 {
        (
            "Remove the Account From This Computer?",
            "Cera forgets the account and its mail, calendars and contacts kept on this computer. Nothing at Proton is \
             deleted: sign in again to add it back.",
        )
    } else {
        (
            "Remove the Accounts From This Computer?",
            "Cera forgets every account kept on this computer and their mail, calendars and contacts kept here: one key \
             in the keyring opens them all. Nothing at Proton is deleted: sign in again to add each back.",
        )
    }
}

/// Shows the page for the keyring's trouble in `window`, its buttons connected: Unlock asks the keyring to unlock (its
/// prompt) and opens again, Try Again opens again, Remove Account asks, removes and opens again (the sign-in).
pub fn show(window: &crate::mail_window::MailWindow, trouble: Trouble, problem: &str, again: Rc<dyn Fn()>) {
    let paths = cera_linux::paths::paths();
    let accounts = paths.as_ref().map_or(0, cera_core::core::accounts_kept);
    let (page, buttons) = page(trouble, problem, tried(), accounts);
    {
        let (window, again) = (window.clone(), Rc::clone(&again));
        buttons.again.connect_clicked(move |_| {
            window.start_page();
            again();
        });
    }
    if let Some(unlock) = &buttons.unlock {
        let (window, again) = (window.clone(), Rc::clone(&again));
        unlock.connect_clicked(move |_| {
            window.start_page();
            let (window, again) = (window.clone(), Rc::clone(&again));
            crate::tasks::run(
                async {
                    tokio::task::spawn_blocking(|| cera_linux::keyring::keyring().unlock())
                        .await
                        .map_err(|error| error.to_string())?
                        .map_err(|error| error.to_string())
                },
                move |unlocked| match unlocked {
                    Ok(()) => again(),
                    Err(problem) => match Trouble::in_text(&problem) {
                        Some(trouble) => show(&window, trouble, &problem, again),
                        None => window.cannot_open(&problem, move || again()),
                    },
                },
            );
        });
    }
    if let (Some(remove), Some(paths)) = (&buttons.remove, paths) {
        let (window, again) = (window.clone(), Rc::clone(&again));
        remove.connect_clicked(move |button| {
            let (window, again, paths) = (window.clone(), Rc::clone(&again), paths.clone());
            confirm_removal(button, accounts, move || match cera_core::core::remove_kept_accounts(&paths) {
                Ok(()) => {
                    opened();
                    window.start_page();
                    again();
                }
                Err(error) => window.cannot_open(&format!("The accounts could not be removed: {error}"), || {}),
            });
        });
    }
    window.show_start_page(&page);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(buttons: &Buttons) -> Vec<String> {
        buttons.unlock.iter().chain([&buttons.again]).chain(buttons.remove.iter()).map(|button| button.label().unwrap_or_default().to_string()).collect()
    }

    #[test]
    fn the_page_offers_unlock_and_try_again_then_the_way_out() {
        crate::gtk_test::run("the_page_offers_unlock_and_try_again_then_the_way_out", || {
            let (shown, buttons) = page(Trouble::Locked, "", 1, 1);
            assert_eq!(shown.title(), "The Keyring Is Locked");
            assert_eq!(labels(&buttons), ["Unlock", "Try Again"]);
            // Failing again: the way out too, said in the description.
            let (shown, buttons) = page(Trouble::NoAnswer, "", 2, 1);
            assert_eq!(shown.title(), "The Keyring Did Not Answer");
            assert_eq!(labels(&buttons), ["Unlock", "Try Again", "Remove Account…"]);
            assert!(shown.description().unwrap().ends_with("remove the account from Cera and sign in again."));
            assert!(buttons.remove.unwrap().has_css_class("destructive-action"));
            let (_, buttons) = page(Trouble::Locked, "", 3, 2);
            assert_eq!(labels(&buttons), ["Unlock", "Try Again", "Remove Accounts…"]);
            // Nothing kept, nothing to remove: the keyring must answer to keep an account at all.
            let (_, buttons) = page(Trouble::NoAnswer, "", 5, 0);
            assert_eq!(labels(&buttons), ["Unlock", "Try Again"]);
            // The keyring answered without the key: the way out at once, and no Unlock.
            let (shown, buttons) = page(Trouble::Missing, "", 1, 1);
            assert_eq!(shown.title(), "The Key to Your Accounts Is Missing");
            assert_eq!(labels(&buttons), ["Try Again", "Remove Account…"]);
            let (_, buttons) = page(Trouble::Unreadable, "", 1, 1);
            assert_eq!(labels(&buttons), ["Try Again", "Remove Account…"]);
            let (shown, _) = page(Trouble::Failed, "the keyring could not be used: the keyring failed: no such name", 1, 1);
            assert!(shown.description().unwrap().ends_with("It said: no such name"), "{:?}", shown.description());
        });
    }

    #[test]
    fn the_confirmation_says_what_removing_does() {
        let (heading, body) = confirmation(1);
        assert_eq!(heading, "Remove the Account From This Computer?");
        assert!(body.contains("Nothing at Proton is deleted") && body.contains("sign in again"), "{body}");
        let (heading, body) = confirmation(2);
        assert_eq!(heading, "Remove the Accounts From This Computer?");
        assert!(body.contains("every account"), "{body}");
    }
}
