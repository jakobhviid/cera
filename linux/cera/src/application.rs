//! The application: one instance (GApplication's own), its actions, and the windows it opens by them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::calendar::CalendarWindow;
use crate::contacts::ContactsWindow;
use crate::mail_window::MailWindow;
use crate::model::Model;

/// What the application holds: the core, opened once for the process when the first window asks for it, and the
/// Mail window while it is open.
#[derive(Default)]
struct Held {
    model: RefCell<Option<Rc<Model>>>,
    mail: RefCell<Option<MailWindow>>,
    calendar: RefCell<Option<CalendarWindow>>,
    contacts: RefCell<Option<ContactsWindow>>,
}

thread_local! {
    /// The Mail window while it is open, for what outlives a window: a message on its way (`crate::sending`).
    static MAIL: RefCell<Option<MailWindow>> = const { RefCell::new(None) };
}

/// The Mail window, while one is open.
pub fn mail() -> Option<MailWindow> {
    MAIL.with(|mail| mail.borrow().clone())
}

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(cera_linux::APP_ID).build();
    let held = Rc::new(Held::default());
    app.connect_startup(|app| {
        let quit = gio::ActionEntry::builder("quit").activate(|app: &adw::Application, _, _| app.quit()).build();
        app.add_action_entries([quit]);
        // A message's notification's buttons (`crate::sending`), which work with no window open.
        let undo_send = gio::SimpleAction::new("undo-send", Some(glib::VariantTy::UINT64));
        undo_send.connect_activate(|_, key| {
            if let Some(key) = key.and_then(|key| key.get::<u64>()) {
                crate::sending::undo(key);
            }
        });
        app.add_action(&undo_send);
        for (name, run) in [("open-draft", crate::sending::open_draft as fn(&str)), ("retry-send", crate::sending::retry_send)] {
            let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
            action.connect_activate(move |_, target| {
                if let Some(target) = target.and_then(|target| target.get::<String>()) {
                    run(&target);
                }
            });
            app.add_action(&action);
        }
        // Closing the last window leaves Cera running unless Run in Background is off (DESIGN.md).
        crate::tray::keep_running(app, crate::settings::get().run_in_background);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.set_accels_for_action("window.close", &["<Control>w"]);
        style();
        icons_from_checkout();
        crate::icons::install();
        // Times drawn after a change follow it; rows drawn already keep theirs until drawn again.
        crate::clock::follow_clock_format(|| {});
    });
    let mail = gio::ActionEntry::builder("mail")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_mail(app, &held)
        })
        .build();
    let calendar = gio::ActionEntry::builder("calendar")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_calendar(app, &held)
        })
        .build();
    let contacts = gio::ActionEntry::builder("contacts")
        .activate({
            let held = Rc::clone(&held);
            move |app: &adw::Application, _, _| present_contacts(app, &held)
        })
        .build();
    app.add_action_entries([mail, calendar, contacts]);
    add_tray_actions(&app, &held);
    app.set_accels_for_action("app.mail", &["<Control><Alt>1"]);
    app.set_accels_for_action("app.calendar", &["<Control><Alt>2"]);
    app.set_accels_for_action("app.contacts", &["<Control><Alt>3"]);
    app.connect_activate(move |app| {
        // Launching Cera again raises the window last used (DESIGN.md, "The tray and the menu bar item"); with none open,
        // the Mail window.
        match app.active_window().or_else(|| app.windows().last().cloned()) {
            Some(window) => window.present(),
            None => present_mail(app, &held),
        }
    });
    app.run()
}

/// The actions the tray's menu asks for, which the desktop's own entries can use too: a window made and raised, then what
/// the item says done in it once the core is open.
fn add_tray_actions(app: &adw::Application, held: &Rc<Held>) {
    fn plain(app: &adw::Application, name: &str, run: impl Fn(&adw::Application) + 'static) {
        let action = gio::SimpleAction::new(name, None);
        let weak = app.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(app) = weak.upgrade() {
                run(&app);
            }
        });
        app.add_action(&action);
    }
    fn with_text(app: &adw::Application, name: &str, run: impl Fn(&adw::Application, String) + 'static) {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let weak = app.downgrade();
        action.connect_activate(move |_, text| {
            if let (Some(app), Some(text)) = (weak.upgrade(), text.and_then(|text| text.get::<String>())) {
                run(&app, text);
            }
        });
        app.add_action(&action);
    }
    plain(app, "new-message", {
        let held = Rc::clone(held);
        move |app| {
            present_mail(app, &held);
            when_open(&held, |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    let _ = WidgetExt::activate_action(mail.window(), "win.new-message", None);
                }
            });
        }
    });
    plain(app, "new-event", {
        let held = Rc::clone(held);
        move |app| {
            present_calendar(app, &held);
            when_open(&held, |held| {
                if let Some(calendar) = held.calendar.borrow().as_ref() {
                    let _ = WidgetExt::activate_action(calendar.window(), "win.new-event", None);
                }
            });
        }
    });
    plain(app, "new-contact", {
        let held = Rc::clone(held);
        move |app| {
            present_contacts(app, &held);
            when_open(&held, |held| {
                if let Some(contacts) = held.contacts.borrow().as_ref() {
                    let _ = WidgetExt::activate_action(contacts.window(), "win.new-contact", None);
                }
            });
        }
    });
    plain(app, "preferences", {
        let held = Rc::clone(held);
        move |app| {
            present_mail(app, &held);
            when_open(&held, |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    let _ = WidgetExt::activate_action(mail.window(), "win.preferences", None);
                }
            });
        }
    });
    plain(app, "inbox", {
        let held = Rc::clone(held);
        move |app| {
            present_mail(app, &held);
            when_open(&held, |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    mail.show_inbox();
                }
            });
        }
    });
    plain(app, "invitations", {
        let held = Rc::clone(held);
        move |app| {
            present_calendar(app, &held);
            when_open(&held, |held| {
                if let Some(calendar) = held.calendar.borrow().as_ref() {
                    calendar.show_invitations();
                }
            });
        }
    });
    with_text(app, "sign-in", {
        let held = Rc::clone(held);
        move |app, user_id| {
            present_mail(app, &held);
            when_open(&held, move |held| {
                if let Some(mail) = held.mail.borrow().as_ref() {
                    mail.show_sign_in(&user_id);
                }
            });
        }
    });
    with_text(app, "join", |app, link| {
        let parent = app.active_window();
        gtk::UriLauncher::new(&link).launch(parent.as_ref(), gio::Cancellable::NONE, |_| {});
    });
}

/// Runs `then` once the core is open and the windows have shown it: at once on the next turn of the loop when it is, else
/// when it is (every quarter of a second, for half a minute at most).
fn when_open(held: &Rc<Held>, then: impl Fn(&Rc<Held>) + 'static) {
    let (held, tries) = (Rc::clone(held), Cell::new(0));
    glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
        if held.model.borrow().is_some() {
            then(&held);
            return glib::ControlFlow::Break;
        }
        tries.set(tries.get() + 1);
        if tries.get() > 120 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

/// Lets a build run from the checkout find Cera's icon (`cera_linux::ICON`), which nothing has installed in the icon
/// theme there: the drawings' own folder, `linux/packaging/icons`, added to the theme, as Vox Nubis adds its. An
/// installed Cera has its icons in the theme, so a release build adds nothing and carries no path of the checkout.
fn icons_from_checkout() {
    #[cfg(debug_assertions)]
    {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/icons");
        if let (Some(display), true) = (gtk::gdk::Display::default(), folder.is_dir()) {
            gtk::IconTheme::for_display(&display).add_search_path(folder);
        }
    }
}

/// Shows the Mail window, opening it (and the core, the first time) if it is not open.
fn present_mail(app: &adw::Application, held: &Rc<Held>) {
    if let Some(window) = held.mail.borrow().as_ref() {
        window.present();
        return;
    }
    let window = MailWindow::new(app);
    held.mail.replace(Some(window.clone()));
    MAIL.with(|mail| mail.replace(Some(window.clone())));
    let (closing, application) = (Rc::downgrade(held), app.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.mail.replace(None);
        }
        MAIL.with(|mail| mail.replace(None));
        crate::tray::window_closed(&application);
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
                            window.show(Rc::clone(&model));
                        }
                        let calendar = held.calendar.borrow().clone();
                        if let Some(calendar) = calendar {
                            calendar.show(Rc::clone(&model));
                        }
                        let contacts = held.contacts.borrow().clone();
                        if let Some(contacts) = contacts {
                            contacts.show(Rc::clone(&model));
                        }
                        crate::tray::refresh(&model);
                    });
                    held.model.replace(Some(Rc::clone(&model)));
                    crate::tray::start(&model);
                    let calendar = held.calendar.borrow().clone();
                    if let Some(calendar) = calendar {
                        calendar.show(Rc::clone(&model));
                    }
                    let contacts = held.contacts.borrow().clone();
                    if let Some(contacts) = contacts {
                        contacts.show(Rc::clone(&model));
                    }
                    // The Calendar window's first look, made ahead of it once Mail has started; a Calendar window
                    // open by then reads for itself.
                    let (warming, warm_model) = (Rc::downgrade(&held), Rc::downgrade(&model));
                    glib::timeout_add_local_once(crate::calendar::WARM_AFTER, move || {
                        if let (Some(held), Some(model)) = (warming.upgrade(), warm_model.upgrade())
                            && held.calendar.borrow().is_none()
                        {
                            crate::calendar::warm(&model);
                        }
                    });
                    window.show(model);
                }
                Err(problem) => window.cannot_open(&problem),
            });
        }
    }
}

/// Shows the Calendar window, opening it (and the core, the first time) if it is not open: one, raised when asked
/// for again (DESIGN.md, "The three windows").
fn present_calendar(app: &adw::Application, held: &Rc<Held>) {
    if let Some(window) = held.calendar.borrow().as_ref() {
        window.present();
        return;
    }
    let window = CalendarWindow::new(app);
    held.calendar.replace(Some(window.clone()));
    let (closing, application) = (Rc::downgrade(held), app.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.calendar.replace(None);
        }
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    window.present();
    let known = held.model.borrow().clone();
    // Else the Mail window opens the core (`present_mail`), which shows this window too once it has.
    if let Some(model) = known {
        window.show(model);
    }
}

/// Shows the Contacts window, opening it (and the core, the first time) if it is not open: one, raised when asked for
/// again (DESIGN.md, "The three windows").
fn present_contacts(app: &adw::Application, held: &Rc<Held>) {
    if let Some(window) = held.contacts.borrow().as_ref() {
        window.present();
        return;
    }
    let window = ContactsWindow::new(app);
    held.contacts.replace(Some(window.clone()));
    let (closing, application) = (Rc::downgrade(held), app.clone());
    window.window().connect_close_request(move |_| {
        if let Some(held) = closing.upgrade() {
            held.contacts.replace(None);
        }
        crate::tray::window_closed(&application);
        glib::Propagation::Proceed
    });
    window.present();
    let known = held.model.borrow().clone();
    // Else the Mail window opens the core (`present_mail`), which shows this window too once it has.
    if let Some(model) = known {
        window.show(model);
    } else if held.mail.borrow().is_none() {
        present_mail(app, held);
    }
}

/// Cera's few styles beyond libadwaita's.
const STYLE: &str = "
/* The sidebar's disclosure arrows show on hover and focus, and while open (DESIGN.md, \"The sidebar\"). */
listview.cera-places > row treeexpander > expander { transition: opacity 150ms ease-out; }
listview.cera-places > row:not(:hover):not(:focus-within) treeexpander > expander:not(:checked) { opacity: 0; }
/* A section's button the same, and always while the section is closed. */
listview.cera-places > row .cera-section-toggle { transition: opacity 150ms ease-out; min-width: 24px; min-height: 24px; padding: 0; }
listview.cera-places > row:not(:hover):not(:focus-within) .cera-section-toggle:not(.closed) { opacity: 0; }
/* A conversation's count of messages, as a pill (DESIGN.md, \"The list\"). */
.cera-count { background-color: alpha(currentColor, 0.1); border-radius: 999px; padding: 0 6px; min-width: 8px; }
/* Proton's verified mark on a sender's avatar (DESIGN.md, \"Sender pictures\"): the accent's check in a ring of the
   window's colour, so it stands off any picture. */
/* The composer (DESIGN.md, \"The composer\"). From's address in the text's weight, its words where the fields'
   words start; Cc and Bcc small and quiet; the format bar's letters the size of its icons; an extra that is on, and
   the folded menu holding it, in the accent colour; the row saying what the extras mean, quietly tinted. */
menubutton.cera-from { margin-left: -7px; }
menubutton.cera-from > button { font-weight: normal; }
button.cera-summary { font-weight: normal; }
button.cera-quiet { font-weight: normal; min-height: 24px; min-width: 0; padding: 2px 6px; color: alpha(currentColor, 0.6); }
button.cera-letter label { font-size: 15px; min-width: 16px; }
.cera-on { color: @accent_color; }
.cera-extras { background-color: alpha(@accent_bg_color, 0.08); }
/* A recipient's token: a quiet pill; selected, the accent; being checked or not checked, dimmed; mail that cannot go
   to it, the error colour; the lock in the accent colour, a key problem's warning in the warning colour; one being
   dragged, faint where it was; a field a token would drop in, outlined in the accent. */
.cera-token { background-color: alpha(currentColor, 0.08); border-radius: 999px; padding: 2px 8px; min-height: 22px; }
.cera-token:focus, .cera-token.selected { background-color: @accent_bg_color; color: @accent_fg_color; outline: none; }
.cera-token.waiting { opacity: 0.55; }
.cera-token.dragged { opacity: 0.4; }
.cera-recipients:drop(active) { box-shadow: inset 0 0 0 2px @accent_color; border-radius: 6px; }
.cera-token.invalid { background-color: alpha(@error_color, 0.12); color: @error_color; }
.cera-token image.lock { color: @accent_color; }
.cera-token image.warning { color: @warning_color; }
.cera-token.selected image, .cera-token:focus image { color: inherit; }
popover.cera-completion row { padding: 4px 6px; }
/* A file attached: a quiet pill like a token, the focus in the accent; one that did not upload in the error colour.
   A drop of files shows its hint over the whole composer. */
.cera-file { background-color: alpha(currentColor, 0.08); border-radius: 999px; padding: 2px 2px 2px 10px; min-height: 28px; }
.cera-file:focus-visible { outline: 2px solid @accent_color; outline-offset: -2px; }
.cera-file.failed { background-color: alpha(@error_color, 0.12); }
.cera-file.failed > box > image { color: @error_color; }
.cera-drop { background-color: alpha(@accent_bg_color, 0.15); border: 2px dashed @accent_color; border-radius: 12px; margin: 6px; }
.cera-drop.refused { background-color: alpha(@error_bg_color, 0.15); border-color: @error_color; color: @error_color; }
/* The filter's button while a filter or an order other than newest first applies (DESIGN.md, \"The list\"). */
.cera-shaped { color: @accent_color; }
/* A setting Go To found, lit in the accent colour for two seconds, then fading (Vox Nubis's `setting-found`). */
.setting-found-fade { transition: background-color 600ms ease-out, box-shadow 600ms ease-out; }
list.boxed-list > row.setting-found { background-color: alpha(@accent_bg_color, 0.25); transition: background-color 150ms ease-in; }
.cera-verified { background-color: @accent_bg_color; color: @accent_fg_color; border-radius: 999px; padding: 2px;
  box-shadow: 0 0 0 2px @window_bg_color; }
";

fn style() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&format!("{STYLE}{}", crate::calendar::STYLE));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}
