//! The application: one instance (GApplication's own), its actions, and the windows it opens by them.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::mail_window::MailWindow;
use crate::model::Model;

/// What the application holds: the core, opened once for the process when the first window asks for it, and the
/// Mail window while it is open.
#[derive(Default)]
struct Held {
    model: RefCell<Option<Rc<Model>>>,
    mail: RefCell<Option<MailWindow>>,
}

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(cera_linux::APP_ID).build();
    let held = Rc::new(Held::default());
    app.connect_startup(|app| {
        let quit = gio::ActionEntry::builder("quit").activate(|app: &adw::Application, _, _| app.quit()).build();
        app.add_action_entries([quit]);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.set_accels_for_action("window.close", &["<Control>w"]);
    });
    let mail = gio::ActionEntry::builder("mail")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_mail(app, &held)
        })
        .build();
    app.add_action_entries([mail]);
    app.connect_activate(move |app| present_mail(app, &held));
    app.run()
}

/// Shows the Mail window, opening it (and the core, the first time) if it is not open.
fn present_mail(app: &adw::Application, held: &Rc<Held>) {
    if let Some(window) = held.mail.borrow().as_ref() {
        window.present();
        return;
    }
    let window = MailWindow::new(app);
    held.mail.replace(Some(window.clone()));
    let closing = Rc::downgrade(held);
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.mail.replace(None);
        }
        glib::Propagation::Proceed
    });
    window.present();
    let known = held.model.borrow().clone();
    match known {
        Some(model) => window.show(model),
        None => {
            let held = Rc::clone(held);
            Model::open(move |opened| match opened {
                Ok(model) => {
                    // An account signed out while Cera runs shows at once in the Mail window, if open.
                    let (showing, weak) = (Rc::downgrade(&held), Rc::downgrade(&model));
                    model.on_change(move || {
                        let (Some(held), Some(model)) = (showing.upgrade(), weak.upgrade()) else { return };
                        let window = held.mail.borrow().clone();
                        if let Some(window) = window {
                            window.show(model);
                        }
                    });
                    held.model.replace(Some(Rc::clone(&model)));
                    window.show(model);
                }
                Err(problem) => window.cannot_open(&problem),
            });
        }
    }
}
