//! Signing in through Proton's page in the default browser (ARCHITECTURE.md, "Signing in"), as Vox Nubis signs in
//! to Nextcloud: Cera shows the code the page shows, opens the page, and waits while the person signs in there. The
//! password and every second factor stay with Proton.
//!
//! The waiting page (DESIGN.md, "Sign-in and accounts"): the code large and monospaced, "Check that Proton’s page
//! shows this code", "Waiting for Proton…", Open the Page Again, Copy Link and Cancel. After nine minutes, the length
//! of Proton's request, "The sign-in request ended." with Start Again. Cancel, the Back button and closing the page
//! all stop the asking at once (`SignIn::wait_unless_cancelled`), so nothing waits on for an account nobody adds.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::Account;
use cera_core::sign_in::{POLL_INTERVAL, SIGN_IN_ENDS, SignInError};
use gtk::{gio, glib};
use tokio::sync::Notify;

use crate::mail_window::MailWindow;
use crate::model::Model;
use crate::tasks;

/// The sign-in page; `closed` are kept accounts that would not open (signed out at Proton), named so the person knows
/// which to sign in to again.
pub fn page(window: &MailWindow, model: Rc<Model>, closed: &[(Account, String)]) -> gtk::Widget {
    let names: Vec<String> = closed.iter().map(|(account, _)| crate::model::shown_name(account)).collect();
    let page = adw::StatusPage::new();
    let flow = Rc::new(Flow {
        window: window.clone(),
        model,
        page: page.downgrade(),
        names,
        attempt: Cell::new(0),
        cancel: RefCell::new(None),
    });
    flow.start();
    // However the page goes (Back, a window closed, an account added), the asking stops with it. The page owns the
    // flow and the flow only watches the page, so neither keeps the other alive.
    let ending = Rc::clone(&flow);
    page.connect_destroy(move |_| ending.stop());
    page.upcast()
}

/// One sign-in page and the attempt it is making.
struct Flow {
    window: MailWindow,
    model: Rc<Model>,
    page: glib::WeakRef<adw::StatusPage>,
    /// The accounts that must sign in again, by name; none when the person adds an account.
    names: Vec<String>,
    /// Each attempt is numbered, so an older attempt's answer arriving late is ignored (as in Vox Nubis).
    attempt: Cell<u32>,
    /// What stops the attempt under way: Cancel, Back, the page closing.
    cancel: RefCell<Option<Arc<Notify>>>,
}

impl Flow {
    /// The first page: one button.
    fn start(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else { return };
        let description = match self.names.as_slice() {
            [] => "Cera opens Proton’s sign-in page in your browser. Your password stays with Proton.".to_owned(),
            names => format!("{} needs to sign in again. Cera opens Proton’s sign-in page in your browser.", names.join(", ")),
        };
        let button = gtk::Button::builder().label("Sign In…").halign(gtk::Align::Center).build();
        button.add_css_class("pill");
        button.add_css_class("suggested-action");
        page.set_paintable(gtk::gdk::Paintable::NONE);
        page.set_icon_name(Some(&crate::icons::name()));
        page.set_title(if self.names.is_empty() { "Sign In to Proton" } else { "Sign In Again" });
        page.set_description(Some(&description));
        page.set_child(Some(&with_notice(&button)));
        let this = Rc::downgrade(self);
        button.connect_clicked(move |button| {
            if let Some(this) = this.upgrade() {
                button.set_sensitive(false);
                this.begin();
            }
        });
    }

    /// Stops the attempt under way, and ignores what it would still say.
    fn stop(&self) {
        self.attempt.set(self.attempt.get() + 1);
        if let Some(cancel) = self.cancel.take() {
            cancel.notify_one();
        }
    }

    /// Asks Proton for a code, shows it, opens the page and waits.
    fn begin(self: &Rc<Self>) {
        self.stop();
        let this = self.attempt.get();
        let (core, flow) = (Arc::clone(&self.model.core), Rc::clone(self));
        tasks::run(async move { core.begin_sign_in().await }, move |begun| {
            if flow.attempt.get() != this {
                return;
            }
            let sign_in = match begun {
                Ok(sign_in) => sign_in,
                Err(error) => {
                    flow.start();
                    flow.window.toast(&message(&error));
                    return;
                }
            };
            let url = sign_in.url().to_string();
            open(&flow.window, &url);
            flow.waiting(sign_in.user_code(), &url);
            let cancel = Arc::new(Notify::new());
            flow.cancel.replace(Some(Arc::clone(&cancel)));
            let waiting = Rc::clone(&flow);
            tasks::run(async move { sign_in.wait_unless_cancelled(POLL_INTERVAL, SIGN_IN_ENDS, &cancel).await }, move |waited| {
                if waiting.attempt.get() != this {
                    return;
                }
                waiting.cancel.replace(None);
                waiting.waited(waited);
            });
        });
    }

    /// The waiting page: the code, what to check, and the three things to do.
    fn waiting(self: &Rc<Self>, code: &str, url: &str) {
        let Some(page) = self.page.upgrade() else { return };
        let shown = gtk::Label::builder().selectable(true).halign(gtk::Align::Center).build();
        shown.set_markup(&format!("<span font_family=\"monospace\" size=\"300%\" weight=\"bold\" letter_spacing=\"3072\">{}</span>", glib_escape(code)));
        shown.update_property(&[gtk::accessible::Property::Label(&format!("Sign-in code {}", code.chars().map(String::from).collect::<Vec<_>>().join(" ")))]);
        let waiting = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).margin_top(6).build();
        waiting.append(&adw::Spinner::new());
        waiting.append(&gtk::Label::builder().label("Waiting for Proton…").css_classes(["dimmed"]).build());

        let again = gtk::Button::builder().label("Open the Page Again").build();
        let copy = gtk::Button::builder().label("Copy Link").build();
        let cancel = gtk::Button::builder().label("Cancel").build();
        for button in [&again, &copy, &cancel] {
            button.add_css_class("pill");
        }
        again.add_css_class("suggested-action");
        let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).margin_top(18).build();
        buttons.append(&again);
        buttons.append(&copy);
        buttons.append(&cancel);

        let reopen = (self.window.clone(), url.to_owned());
        again.connect_clicked(move |_| open(&reopen.0, &reopen.1));
        let copied = (self.window.clone(), url.to_owned());
        copy.connect_clicked(move |_| {
            copied.0.window().clipboard().set_text(&copied.1);
            copied.0.toast("Link copied");
        });
        let this = Rc::downgrade(self);
        cancel.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                this.stop();
                this.window.show(Rc::clone(&this.model));
            }
        });

        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        column.append(&shown);
        column.append(&waiting);
        column.append(&buttons);
        page.set_icon_name(None);
        page.set_paintable(gtk::gdk::Paintable::NONE);
        page.set_title("Check that Proton’s page shows this code");
        page.set_description(None);
        page.set_child(Some(&with_notice(&column)));
    }

    /// What the wait came to.
    fn waited(self: &Rc<Self>, waited: Result<cera_core::sign_in::SignedIn, SignInError>) {
        let (window, model) = (self.window.clone(), Rc::clone(&self.model));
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
            Err(SignInError::AlreadySignedIn(user_id)) => {
                window.show(Rc::clone(&model));
                already_in_cera(&window, &model, &user_id);
            }
            Err(SignInError::TimedOut) => self.ended(),
            Err(SignInError::Cancelled) => {}
            Err(error) => {
                self.start();
                window.toast(&message(&error));
            }
        }
    }

    /// Nine minutes passed: the request is over, and a new code is one button away.
    fn ended(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else { return };
        let button = gtk::Button::builder().label("Start Again").halign(gtk::Align::Center).build();
        button.add_css_class("pill");
        button.add_css_class("suggested-action");
        let this = Rc::downgrade(self);
        button.connect_clicked(move |button| {
            if let Some(this) = this.upgrade() {
                button.set_sensitive(false);
                this.begin();
            }
        });
        page.set_paintable(gtk::gdk::Paintable::NONE);
        page.set_icon_name(Some("dialog-warning-symbolic"));
        page.set_title("The sign-in request ended.");
        page.set_description(Some("Proton keeps a sign-in request for nine minutes. Start again for a new code."));
        page.set_child(Some(&with_notice(&button)));
    }
}

/// An account the person added that Cera has already (DESIGN.md, "Sign-in and accounts"): says so, naming it, and
/// offers to show it. Nothing was changed: the account keeps the session it had.
fn already_in_cera(window: &MailWindow, model: &Rc<Model>, user_id: &str) {
    let account = model
        .open_accounts()
        .into_iter()
        .map(|(account, _)| account)
        .chain(model.closed_accounts().into_iter().map(|(account, _)| account))
        .find(|account| account.user_id == user_id);
    let Some(account) = account else {
        window.toast("That account is in Cera already");
        return;
    };
    let dialog = adw::AlertDialog::builder()
        .heading("Already in Cera")
        .body(format!("{} is signed in to Cera already, so nothing was added.", glib_escape(&crate::model::label(&account))))
        .body_use_markup(true)
        .close_response("ok")
        .build();
    dialog.add_responses(&[("ok", "_OK"), ("show", "_Show Account")]);
    dialog.set_response_appearance("show", adw::ResponseAppearance::Suggested);
    let (shown, user_id) = (window.clone(), user_id.to_owned());
    dialog.connect_response(None, move |_, response| {
        if response == "show" {
            crate::preferences::show_account(&shown, &user_id);
        }
    });
    dialog.present(Some(window.window()));
}

fn glib_escape(text: &str) -> String {
    glib::markup_escape_text(text).into()
}

/// What the page's content is with the non-affiliation notice under it (DESIGN.md, principle 10).
fn with_notice(content: &impl IsA<gtk::Widget>) -> adw::Clamp {
    let notice = gtk::Label::builder()
        .label(cera_core::NOTICE)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .margin_top(36)
        .build();
    notice.add_css_class("caption");
    notice.add_css_class("dimmed");
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.append(content);
    column.append(&notice);
    // The notice keeps to about the width of the page's own text, however wide the window is.
    adw::Clamp::builder().maximum_size(NOTICE_WIDTH).tightening_threshold(NOTICE_WIDTH).child(&column).build()
}

/// How wide, at most, the notice under the button runs.
const NOTICE_WIDTH: i32 = 420;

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
