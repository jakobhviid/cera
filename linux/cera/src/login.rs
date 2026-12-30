//! Open at Login (DESIGN.md, "The tray and the menu bar item" and "Sign-in and accounts"): Cera among the programs a
//! login starts, with no window (`cera --background`), offered once after the first sign-in and kept in Preferences,
//! General. Outside a sandbox that is an XDG autostart entry (`cera_linux::autostart`), in a Flatpak the Background
//! portal's autostart: the portal refuses a program outside a sandbox, and a Flatpak cannot write the entry itself.

use adw::prelude::*;
use cera_core::login as words;
use gtk::glib;

use crate::mail_window::MailWindow;
use crate::{settings, tasks};

/// Puts Cera among the programs a login starts, or takes it away, and says how it went: `Err` holds a sentence for
/// the person.
pub fn apply(on: bool, done: impl FnOnce(Result<(), String>) + 'static) {
    if crate::clock::sandboxed() {
        // The Flatpak's own command, `cera --background`, which the portal runs as `flatpak run --command=cera
        // dev.hviid.Cera --background`; the same request asks the leave to run with no window.
        let reason = "Cera opens at login to keep checking your mail and calendar";
        tasks::run(async move { cera_linux::portal::request_background(on, reason).await }, move |result| {
            done(match result {
                Ok(leave) if leave.autostart == on => Ok(()),
                Ok(_) => Err("The desktop did not allow it (Settings, Apps).".to_owned()),
                Err(problem) => Err(format!("Cera could not ask the desktop: {problem}")),
            });
        });
    } else {
        done(cera_linux::autostart::set(on).map_err(|error| format!("Cera could not write its entry in the autostart folder: {error}")));
    }
}

/// At each start: the entry follows the setting, so a program that moved (an update, Homebrew's new folder) or an entry
/// taken away by hand is put right. Nothing in a Flatpak, where the portal keeps its own.
pub fn follow_setting() {
    if crate::clock::sandboxed() {
        return;
    }
    let on = settings::get().open_at_login;
    // On: the entry is written, or left as it is when it is right already. Off: taken away only if it is there.
    if (on || cera_linux::autostart::is_set())
        && let Err(error) = cera_linux::autostart::set(on)
    {
        glib::g_warning!("cera", "Cera could not keep its autostart entry: {error}");
    }
}

/// After a sign-in: asks once whether Cera should open at login, saying why. A sign-in later, or after any answer, asks
/// nothing (`cera_core::login::offer_due`).
pub fn offer(mail: &MailWindow) {
    if !words::offer_due(&settings::get()) {
        return;
    }
    let dialog = adw::AlertDialog::builder().heading(words::OFFER_TITLE).body(words::OFFER_BODY).close_response("later").default_response("accept").build();
    dialog.add_responses(&[("later", words::OFFER_DECLINE), ("accept", words::OFFER_ACCEPT)]);
    dialog.set_response_appearance("accept", adw::ResponseAppearance::Suggested);
    let window = mail.clone();
    dialog.connect_response(None, move |_, response| {
        let accepted = response == "accept";
        // Spent either way; a yes also turns the switch on, and a refusal by the desktop turns it off again with a word.
        settings::change(|kept| *kept = words::answered(kept.clone(), accepted));
        if accepted {
            let window = window.clone();
            apply(true, move |result| {
                if let Err(problem) = result {
                    settings::change(|kept| kept.open_at_login = false);
                    window.toast(&problem);
                }
            });
        }
    });
    dialog.present(Some(mail.window()));
}
