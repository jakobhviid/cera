//! Signing in through Proton's page in the default browser (ARCHITECTURE.md, "Signing in"), as Vox Nubis signs in
//! to Nextcloud: Cera shows the code the page shows, opens the page, and waits while the person signs in there. The
//! password and every second factor stay with Proton.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::core::Account;
use cera_core::sign_in::SignInError;
use gtk::gio;

use crate::mail_window::MailWindow;
use crate::model::Model;
use crate::tasks;

/// How often Cera asks whether the page has signed in, and for how long (the code's own life on Proton's side).
const EVERY: Duration = Duration::from_secs(2);
const FOR: Duration = Duration::from_secs(20 * 60);

/// The sign-in page; `closed` are kept accounts that would not open (signed out at Proton), named so the person knows
/// which to sign in to again.
pub fn page(window: &MailWindow, model: Rc<Model>, closed: &[(Account, String)]) -> gtk::Widget {
    let description = match closed {
        [] => "Cera opens Proton’s sign-in page in your browser. Your password stays with Proton.".to_owned(),
        accounts => {
            let names: Vec<String> = accounts.iter().map(|(account, _)| crate::model::shown_name(account)).collect();
            format!("{} needs to sign in again. Cera opens Proton’s sign-in page in your browser.", names.join(", "))
        }
    };
    let button = gtk::Button::builder().label("Sign In…").halign(gtk::Align::Center).build();
    button.add_css_class("pill");
    button.add_css_class("suggested-action");
    let page = adw::StatusPage::builder()
        .icon_name(cera_linux::ICON)
        .title(if closed.is_empty() { "Sign In to Proton" } else { "Sign In Again" })
        .description(description)
        .child(&with_notice(&button))
        .build();
    // Each attempt is numbered, so an older attempt's answer arriving late is ignored (as in Vox Nubis).
    let attempt = Rc::new(Cell::new(0_u32));
    let window = window.clone();
    let shown = page.clone();
    button.connect_clicked(move |button| {
        button.set_sensitive(false);
        attempt.set(attempt.get() + 1);
        begin(&window, &model, &shown, button, Rc::clone(&attempt));
    });
    page.upcast()
}

/// The page's button with the non-affiliation notice under it (DESIGN.md, principle 10).
fn with_notice(button: &gtk::Button) -> adw::Clamp {
    let notice = gtk::Label::builder()
        .label(cera_core::NOTICE)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .margin_top(36)
        .build();
    notice.add_css_class("caption");
    notice.add_css_class("dimmed");
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.append(button);
    column.append(&notice);
    // The notice keeps to about the width of the page's own text, however wide the window is.
    adw::Clamp::builder().maximum_size(NOTICE_WIDTH).tightening_threshold(NOTICE_WIDTH).child(&column).build()
}

/// How wide, at most, the notice under the button runs.
const NOTICE_WIDTH: i32 = 420;

fn begin(window: &MailWindow, model: &Rc<Model>, page: &adw::StatusPage, button: &gtk::Button, attempt: Rc<Cell<u32>>) {
    let this = attempt.get();
    let core = Arc::clone(&model.core);
    let (window, model, page, button) = (window.clone(), Rc::clone(model), page.clone(), button.clone());
    tasks::run(async move { core.begin_sign_in().await }, move |begun| {
        if attempt.get() != this {
            return;
        }
        let sign_in = match begun {
            Ok(sign_in) => sign_in,
            Err(error) => {
                button.set_sensitive(true);
                window.toast(&message(&error));
                return;
            }
        };
        let url = sign_in.url().to_string();
        open(&window, &url);
        page.set_title("Waiting for Proton");
        page.set_description(Some(&format!(
            "Sign in on Proton’s page in your browser, and check that it shows the code {}.",
            sign_in.user_code()
        )));
        page.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&page))));
        let again = gtk::Button::builder().label("Open the Page Again").halign(gtk::Align::Center).build();
        again.add_css_class("pill");
        let reopen = (window.clone(), url);
        again.connect_clicked(move |_| open(&reopen.0, &reopen.1));
        page.set_child(Some(&with_notice(&again)));
        tasks::run(async move { sign_in.wait(EVERY, FOR).await }, move |waited| {
            if attempt.get() != this {
                return;
            }
            match waited {
                Ok(signed_in) => {
                    let shown = window.clone();
                    let opened = Rc::clone(&model);
                    model.signed_in(signed_in.user_id, move || {
                        shown.show(opened);
                        // Once, after the first sign-in: Open at Login, and why.
                        crate::login::offer(&shown);
                    });
                }
                Err(SignInError::AlreadySignedIn(_)) => {
                    window.toast("That account is in Cera already");
                    window.show(model);
                }
                Err(error) => {
                    window.toast(&message(&error));
                    window.show(model);
                }
            }
        });
    });
}

/// Opens Proton's page in the default browser (the OpenURI portal inside a Flatpak).
fn open(window: &MailWindow, url: &str) {
    let opened = window.clone();
    gtk::UriLauncher::new(url).launch(Some(window.window()), gio::Cancellable::NONE, move |result| {
        if result.is_err() {
            opened.toast("Cera could not open the browser");
        }
    });
}

fn message(error: &SignInError) -> String {
    match error {
        SignInError::Offline(_) => "Proton could not be reached. Check the connection and try again.".to_owned(),
        SignInError::TimedOut => "The sign-in took too long. Try again.".to_owned(),
        other => format!("Signing in failed: {other}"),
    }
}

