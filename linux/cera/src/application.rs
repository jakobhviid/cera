//! The application: one instance (GApplication's own), its actions, and the windows it opens by them.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::mail_window::MailWindow;
use crate::model::Model;

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(cera_linux::APP_ID).build();
    // The core, opened once for the process when the first window asks for it.
    let model: Rc<RefCell<Option<Rc<Model>>>> = Rc::default();
    app.connect_startup(|app| {
        let quit = gio::ActionEntry::builder("quit").activate(|app: &adw::Application, _, _| app.quit()).build();
        app.add_action_entries([quit]);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.set_accels_for_action("window.close", &["<Control>w"]);
    });
    let mail = gio::ActionEntry::builder("mail")
        .activate({
            let model = Rc::clone(&model);
            move |app: &adw::Application, _, _| present_mail(app, &model)
        })
        .build();
    app.add_action_entries([mail]);
    app.connect_activate(move |app| present_mail(app, &model));
    app.run()
}

/// Shows the Mail window, opening it (and the core, the first time) if it is not open.
fn present_mail(app: &adw::Application, model: &Rc<RefCell<Option<Rc<Model>>>>) {
    if let Some(window) = app.windows().into_iter().find(|window| window.widget_name() == MailWindow::NAME) {
        window.present();
        return;
    }
    let window = MailWindow::new(app);
    window.present();
    let known = model.borrow().clone();
    match known {
        Some(model) => window.show(model),
        None => {
            let slot = Rc::clone(model);
            Model::open(move |opened| match opened {
                Ok(opened) => {
                    *slot.borrow_mut() = Some(Rc::clone(&opened));
                    window.show(opened);
                }
                Err(problem) => window.cannot_open(&problem),
            });
        }
    }
}
