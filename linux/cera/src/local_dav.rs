//! Calendars and contacts for other apps on GNOME (DESIGN.md, "Calendars and contacts for other apps";
//! `cera_core::dav`): the local CalDAV and CardDAV server, serving each open account the person turned it on for,
//! and its section on each account's Preferences page.
//!
//! One server for every account, listening on the loopback interface only, and only while an account is served: with
//! none on, nothing listens. Its port is the one last used (`dav-port` in Cera's data folder), so a client's URL keeps
//! working, else `cera_core::dav::DEFAULT_PORT` or the next free. Each account's username and password are made once
//! and kept in the keyring (`cera_linux::keyring`); signed out, the account's are forgotten.
//!
//! **Nothing here asks Proton.** Reading answers from the store; writing goes through the windows' own edits
//! (`tests/core/guard.rs`, `a_dav_client_polling_and_syncing_asks_proton_nothing`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use adw::prelude::*;
use cera_core::core::{Account, OpenAccount};
use cera_core::dav::{AccountDav, Credentials, DavServer, Principal, Registry};
use cera_core::keyring::ExposeSecret as _;

use crate::model::Model;
use crate::tasks;

thread_local! {
    static SERVER: RefCell<Option<DavServer>> = const { RefCell::new(None) };
    /// A start under way: another waits for it, so two never run at once (each would take a port).
    static STARTING: Cell<bool> = const { Cell::new(false) };
    /// The port used before, held now by another program: nothing is served until it is free again.
    static HELD: Cell<Option<u16>> = const { Cell::new(None) };
    /// The sections an account's page shows, filled again when the server starts or stops; each kept until its page
    /// closes.
    static SECTIONS: RefCell<Vec<Rc<Section>>> = const { RefCell::new(Vec::new()) };
}

fn registry() -> &'static Arc<Registry> {
    static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Registry::new)
}

fn port_file() -> Option<std::path::PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join("dav-port"))
}

fn remembered_port() -> Option<u16> {
    std::fs::read_to_string(port_file()?).ok()?.trim().parse().ok()
}

fn principal(account: &Account) -> Principal {
    let name = account.display_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| account.name.clone());
    Principal { name, addresses: account.address.iter().cloned().collect() }
}

/// Serves `open` with its credentials, made and kept the first time. On the runtime: the keyring waits there.
async fn serve(open: Arc<OpenAccount>, account: Account) -> Result<(), String> {
    let keyring = cera_linux::keyring::keyring();
    let user_id = account.user_id.clone();
    let credentials = tokio::task::spawn_blocking(move || Credentials::load_or_make(&*keyring, &user_id))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    registry().serve(&account.user_id, &credentials, Arc::new(AccountDav::new(open, principal(&account))));
    Ok(())
}

/// Serves every open account turned on, and no other; called once the core is open and whenever its accounts change.
pub fn start(model: &Rc<Model>) {
    let registry = registry();
    // An account no longer open is served no more.
    for (account, _) in model.closed_accounts() {
        registry.stop_serving(&account.user_id);
    }
    let waiting: Vec<(Account, Arc<OpenAccount>)> = model.open_accounts().into_iter().filter(|(account, _)| !registry.serves(&account.user_id)).collect();
    tasks::run(
        async move {
            let mut problems = Vec::new();
            for (account, open) in waiting {
                if open.dav_on().await
                    && let Err(problem) = serve(open, account).await
                {
                    problems.push(problem);
                }
            }
            problems
        },
        |problems| {
            for problem in problems {
                tracing::warn!("an account could not be served to other apps: {problem}");
            }
            listen_as_needed();
        },
    );
}

/// The server listening while an account is served, and stopped once none is.
fn listen_as_needed() {
    if STARTING.get() {
        // The start under way looks again when it is done.
        return;
    }
    let running = SERVER.with(|server| server.borrow().is_some());
    if registry().is_empty() {
        HELD.set(None);
        if running {
            SERVER.with(|server| server.borrow_mut().take());
            tracing::info!("the local DAV server stopped: no account is served");
            told();
        }
        return;
    }
    if running {
        return;
    }
    let remembered = remembered_port();
    STARTING.set(true);
    tasks::run(DavServer::start(Arc::clone(registry()), remembered), move |started| {
        STARTING.set(false);
        match started {
            Ok(server) => {
                HELD.set(None);
                // The first port is kept, and the only one from then on (`DavServer::start`).
                if remembered.is_none()
                    && let Some(file) = port_file()
                    && let Err(error) = std::fs::write(&file, server.port().to_string())
                {
                    tracing::warn!("the local DAV server's port was not kept: {}", error.kind());
                }
                SERVER.with(|kept| kept.borrow_mut().replace(server));
                // Turned off while it started: stopped again.
                listen_as_needed();
            }
            Err(error) => {
                // Not tried again by itself: turning an account off and on again tries once more.
                HELD.set(remembered.filter(|_| error.kind() == std::io::ErrorKind::AddrInUse && !registry().is_empty()));
                tracing::warn!("the local DAV server could not listen: {}", error.kind());
            }
        }
        told();
    });
}

/// What the Server row says while nothing listens, though an account is turned on.
fn not_listening() -> String {
    match HELD.get() {
        Some(port) => format!(
            "Another program holds port {port}, which apps set up for Cera use, and may be taking their username and \
             password: make a new password. Once the program has let go of the port, turn this off and on again."
        ),
        None if STARTING.get() => "Starting…".to_owned(),
        None => "Not running. Turn this off and on again to try once more.".to_owned(),
    }
}

/// The URL a client is given, while the server listens.
pub fn url() -> Option<String> {
    SERVER.with(|server| server.borrow().as_ref().map(DavServer::url))
}

/// An account signed out: served no more, and its credentials forgotten.
pub fn signed_out(user_id: &str) {
    registry().stop_serving(user_id);
    listen_as_needed();
    let user_id = user_id.to_owned();
    tasks::run(
        async move {
            let keyring = cera_linux::keyring::keyring();
            tokio::task::spawn_blocking(move || Credentials::forget(&*keyring, &user_id)).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
        },
        |forgotten| {
            if let Err(problem) = forgotten {
                tracing::warn!("an account's credentials for other apps were not forgotten: {problem}");
            }
        },
    );
}

fn told() {
    let sections = SECTIONS.with(|sections| sections.borrow().clone());
    for section in sections {
        section.fill();
    }
}

/// The rows of an account's section, kept to fill them as the server and the keyring answer.
struct Section {
    switch: adw::SwitchRow,
    server: adw::ActionRow,
    username: adw::ActionRow,
    password: adw::ActionRow,
    reveal: gtk::ToggleButton,
    regenerate: adw::ButtonRow,
    credentials: RefCell<Option<(String, String)>>,
    /// What a dialog the section asks for comes up over, and how it says something short (Preferences' toast).
    parent: gtk::Widget,
    toast: Rc<dyn Fn(&str)>,
}

/// The password as the row shows it until revealed.
fn hidden(password: &str) -> String {
    password.chars().map(|c| if c == '-' { '-' } else { '•' }).collect()
}

impl Section {
    fn copy_button(&self, what: &'static str, value: impl Fn(&Section) -> Option<String> + 'static, this: &Rc<Self>) -> gtk::Button {
        let button = gtk::Button::builder().icon_name("edit-copy-symbolic").valign(gtk::Align::Center).tooltip_text(format!("Copy {what}")).build();
        button.add_css_class("flat");
        let weak = Rc::downgrade(this);
        button.connect_clicked(move |button| {
            let Some(section) = weak.upgrade() else { return };
            if let Some(text) = value(&section) {
                button.clipboard().set_text(&text);
                (section.toast)(&format!("{what} copied to clipboard"));
            }
        });
        button
    }

    /// The rows as things stand: hidden while off.
    fn fill(&self) {
        let on = self.switch.is_active();
        let url = url();
        let credentials = self.credentials.borrow().clone();
        for row in [&self.server, &self.username, &self.password] {
            row.set_visible(on);
        }
        self.regenerate.set_visible(on);
        self.server.set_subtitle(&url.clone().unwrap_or_else(|| if on { not_listening() } else { String::new() }));
        match credentials {
            Some((username, password)) => {
                self.username.set_subtitle(&username);
                self.password.set_subtitle(&if self.reveal.is_active() { password } else { hidden(&password) });
            }
            None => {
                self.username.set_subtitle("");
                self.password.set_subtitle("");
            }
        }
    }

    /// The account's credentials read from the keyring, for the rows; with `renew`, made anew first, and the account
    /// served with the new ones at once if it is served, so the old no longer sign in.
    fn read(this: &Rc<Self>, user_id: &str, renew: Option<(Arc<OpenAccount>, Account)>) {
        let user_id = user_id.to_owned();
        let weak = Rc::downgrade(this);
        tasks::run(
            async move {
                let keyring = cera_linux::keyring::keyring();
                tokio::task::spawn_blocking(move || {
                    let made = match renew {
                        None => Credentials::load_or_make(&*keyring, &user_id),
                        Some((open, account)) => Credentials::regenerate(&*keyring, &user_id).inspect(|credentials| {
                            if registry().serves(&user_id) {
                                registry().serve(&user_id, credentials, Arc::new(AccountDav::new(open, principal(&account))));
                            }
                        }),
                    };
                    made.map(|credentials| (credentials.username.clone(), credentials.password.expose_secret().to_owned()))
                })
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())
            },
            move |read| {
                let Some(section) = weak.upgrade() else { return };
                match read {
                    Ok(credentials) => {
                        section.credentials.replace(Some(credentials));
                    }
                    Err(problem) => (section.toast)(&format!("The keyring did not answer: {problem}")),
                }
                section.fill();
            },
        );
    }
}

/// An account's section on the Sync page, in With Other Apps on This Computer: Serve to Other Apps (off until turned
/// on), the server's URL, the username and password with their copy buttons, and New Password…. With several accounts
/// (`label`) the switch says whose it is.
pub fn group(parent: &gtk::Widget, toast: Rc<dyn Fn(&str)>, open: &Arc<OpenAccount>, account: &Account, label: Option<&str>, first: bool) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(cera_core::settings_rows::SERVE_TO_OTHER_APPS)
        .description(
            "Thunderbird, Evolution and other apps on this computer can read and change this account's calendars and contacts \
             through Cera. Only apps on this computer can reach it, with this username and password.",
        )
        .build();
    let switch = adw::SwitchRow::builder().title("Serve to Other Apps").build();
    if let Some(label) = label {
        switch.set_subtitle(label);
    }
    if first {
        // Go To lands on the first account's.
        switch.set_widget_name(cera_core::settings_rows::SettingId::ServeToOtherApps.key());
    }
    let server = adw::ActionRow::builder().title("Server").subtitle_selectable(true).build();
    let username = adw::ActionRow::builder().title("Username").subtitle_selectable(true).build();
    let password = adw::ActionRow::builder().title("Password").subtitle_selectable(true).build();
    let reveal = gtk::ToggleButton::builder().icon_name("view-reveal-symbolic").valign(gtk::Align::Center).tooltip_text("Show Password").build();
    reveal.add_css_class("flat");
    let regenerate = adw::ButtonRow::builder().title("New Password…").build();
    let section = Rc::new(Section {
        switch: switch.clone(),
        server: server.clone(),
        username: username.clone(),
        password: password.clone(),
        reveal: reveal.clone(),
        regenerate: regenerate.clone(),
        credentials: RefCell::new(None),
        parent: parent.clone(),
        toast,
    });
    server.add_suffix(&section.copy_button("Server", |_| url(), &section));
    username.add_suffix(&section.copy_button("Username", |section| section.credentials.borrow().as_ref().map(|(username, _)| username.clone()), &section));
    password.add_suffix(&reveal);
    password.add_suffix(&section.copy_button("Password", |section| section.credentials.borrow().as_ref().map(|(_, password)| password.clone()), &section));
    for row in [&switch.clone().upcast::<gtk::Widget>(), server.upcast_ref(), username.upcast_ref(), password.upcast_ref(), regenerate.upcast_ref()] {
        group.add(row);
    }
    section.fill();

    let weak = Rc::downgrade(&section);
    reveal.connect_toggled(move |reveal| {
        reveal.set_tooltip_text(Some(if reveal.is_active() { "Hide Password" } else { "Show Password" }));
        if let Some(section) = weak.upgrade() {
            section.fill();
        }
    });

    // The switch as the account's store has it, then the person's.
    let (held, weak, user_id) = (Arc::clone(open), Rc::downgrade(&section), account.user_id.clone());
    let (switch_open, switch_account) = (Arc::clone(open), account.clone());
    tasks::run(async move { held.dav_on().await }, move |on| {
        let Some(section) = weak.upgrade() else { return };
        // Set before the person's handler is connected: this is the store's, not a change.
        section.switch.set_active(on);
        if on {
            Section::read(&section, &user_id, None);
        }
        section.fill();
        connect_switch(&section, switch_open, switch_account);
    });

    let (held, account_kept, weak) = (Arc::clone(open), account.clone(), Rc::downgrade(&section));
    regenerate.connect_activated(move |_| {
        let Some(section) = weak.upgrade() else { return };
        let ask = new_password_dialog();
        let (open, account, weak) = (Arc::clone(&held), account_kept.clone(), Rc::downgrade(&section));
        ask.connect_response(Some("new"), move |_, _| {
            let Some(section) = weak.upgrade() else { return };
            Section::read(&section, &account.user_id, Some((Arc::clone(&open), account.clone())));
        });
        ask.present(Some(&section.parent));
    });

    // Kept while its page is open, and filled again when the server starts or stops.
    SECTIONS.with(|sections| sections.borrow_mut().push(Rc::clone(&section)));
    let weak = Rc::downgrade(&section);
    group.connect_destroy(move |_| {
        if let Some(closed) = weak.upgrade() {
            SECTIONS.with(|sections| sections.borrow_mut().retain(|section| !Rc::ptr_eq(section, &closed)));
        }
    });
    group
}

/// The person's switch: turning the account's serving on or off, kept in its store.
fn connect_switch(section: &Rc<Section>, open: Arc<OpenAccount>, account: Account) {
    let weak = Rc::downgrade(section);
    section.switch.connect_active_notify(move |switch| {
        let Some(section) = weak.upgrade() else { return };
        let on = switch.is_active();
        if on && section.credentials.borrow().is_none() {
            Section::read(&section, &account.user_id, None);
        }
        section.fill();
        let (open, account, weak) = (Arc::clone(&open), account.clone(), Rc::downgrade(&section));
        tasks::run(
            async move {
                open.set_dav_on(on).await.map_err(|error| error.to_string())?;
                if on {
                    serve(open, account).await
                } else {
                    registry().stop_serving(&account.user_id);
                    Ok(())
                }
            },
            move |changed| {
                if let Err(problem) = changed
                    && let Some(section) = weak.upgrade()
                {
                    (section.toast)(&format!("Could not change it: {problem}"));
                }
                listen_as_needed();
            },
        );
    });
}

/// New Password…, which asks first: apps signed in with the old one must be given the new.
fn new_password_dialog() -> adw::AlertDialog {
    let dialog = adw::AlertDialog::builder()
        .heading("Make a New Password?")
        .body("Apps signed in with the old password stop reaching this account until they are given the new one.")
        .build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("new", "New Password");
    dialog.set_close_response("cancel");
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gtk_test;

    /// New Password… asks first, with Cancel as Escape's answer and no default: Return answers nothing.
    #[test]
    fn a_new_password_is_asked_for_first() {
        gtk_test::run("a_new_password_is_asked_for_first", || {
            let dialog = new_password_dialog();
            assert_eq!(dialog.heading().as_deref(), Some("Make a New Password?"));
            assert!(dialog.default_response().is_none_or(|response| response.is_empty()), "no default response");
            assert_eq!(dialog.close_response(), "cancel");
            assert!(dialog.has_response("cancel") && dialog.has_response("new"));
        });
    }

    #[test]
    fn a_hidden_password_keeps_its_groups() {
        assert_eq!(hidden("abcd-efgh-2345"), "••••-••••-••••");
    }

    /// Nothing listens until an account is served.
    #[test]
    fn nothing_listens_while_no_account_is_served() {
        assert!(registry().is_empty());
        assert_eq!(url(), None);
    }

    /// The port used before, held by another program: said, with what to do, never moved from in silence.
    #[test]
    fn a_port_held_by_another_program_is_said() {
        HELD.set(Some(8232));
        let said = not_listening();
        assert!(said.contains("port 8232") && said.contains("make a new password"), "{said}");
        HELD.set(None);
        listen_as_needed();
        assert_eq!(HELD.get(), None, "no account served: nothing held, nothing started");
        assert!(!STARTING.get());
    }
}
