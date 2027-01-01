//! Calendars and contacts for other apps on GNOME (DESIGN.md, "Calendars and contacts for other apps";
//! `cera_core::dav`): the local CalDAV and CardDAV server, serving each open account the person turned it on for,
//! and its rows on Preferences' Sync page: one section, Serve to Other Apps, with a row for each account inside it
//! (its switch, and while on, the server, the username and the password), never a section for each account.
//!
//! The server is the core's (`cera_core::dav::LocalServer`, which the Mac's core process runs too): one for every
//! account, on loopback only, and only while an account is served; its port the one last used; each account's
//! username and password made once and kept in the keyring (`cera_linux::keyring`), forgotten at sign-out. This is
//! GNOME's section of it in Preferences, Sync.
//!
//! **Nothing here asks Proton.** Reading answers from the store; writing goes through the windows' own edits
//! (`tests/core/guard.rs`, `a_dav_client_polling_and_syncing_asks_proton_nothing`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use adw::prelude::*;
use cera_core::core::{Account, OpenAccount};
use cera_core::dav::LocalServer;
use cera_core::dav::local::{ABOUT, NEW_PASSWORD, NEW_PASSWORD_TITLE, NEW_PASSWORD_WORDS};

use crate::model::Model;
use crate::tasks;

thread_local! {
    /// The sections an account's page shows, filled again when the server starts or stops; each kept until its page
    /// closes.
    static SECTIONS: RefCell<Vec<Rc<Section>>> = const { RefCell::new(Vec::new()) };
}

/// The server, the core's (`cera_core::dav::local`): none without a data folder.
fn server() -> Option<&'static Arc<LocalServer>> {
    static SERVER: OnceLock<Option<Arc<LocalServer>>> = OnceLock::new();
    SERVER.get_or_init(|| cera_linux::paths::paths().map(|paths| LocalServer::new(&paths.data, cera_linux::keyring::keyring()))).as_ref()
}

/// Serves every open account turned on, and no other; called once the core is open and whenever its accounts change.
pub fn start(model: &Rc<Model>) {
    let Some(server) = server() else { return };
    let gone: Vec<String> = model.closed_accounts().into_iter().map(|(account, _)| account.user_id).collect();
    let open: Vec<(Account, Arc<OpenAccount>)> = model.open_accounts();
    tasks::run(
        async move { server.follow(&open, &gone).await },
        |problems| {
            for problem in problems {
                tracing::warn!("an account could not be served to other apps: {problem}");
            }
            told();
        },
    );
}

/// The URL a client is given, while the server listens.
pub fn url() -> Option<String> {
    server().and_then(|server| server.url())
}

/// An account signed out: served no more, and its credentials forgotten.
pub fn signed_out(user_id: &str) {
    let Some(server) = server() else { return };
    let user_id = user_id.to_owned();
    tasks::run(async move { server.signed_out(&user_id).await }, |forgotten| {
        if let Err(problem) = forgotten {
            tracing::warn!("an account's credentials for other apps were not forgotten: {problem}");
        }
        told();
    });
}

fn told() {
    let sections = SECTIONS.with(|sections| sections.borrow().clone());
    for section in sections {
        section.fill();
    }
}

/// The rows of an account's place in the section, kept to fill them as the server and the keyring answer.
struct Section {
    /// The account's row: its switch, and the rows below it while on.
    switch: adw::ExpanderRow,
    server: adw::ActionRow,
    username: adw::ActionRow,
    password: adw::ActionRow,
    reveal: gtk::ToggleButton,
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
        let on = self.switch.enables_expansion();
        let url = url();
        let credentials = self.credentials.borrow().clone();
        let line = if on { server().map(|server| server.line()).unwrap_or_default() } else { String::new() };
        self.server.set_subtitle(&url.clone().unwrap_or(line));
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
        let Some(server) = server() else { return };
        let user_id = user_id.to_owned();
        let weak = Rc::downgrade(this);
        tasks::run(
            async move {
                match renew {
                    None => server.shown_credentials(&user_id).await,
                    Some((open, account)) => server.new_password(open, &account).await,
                }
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

/// What one account's row in the section needs.
pub struct Served<'a> {
    pub open: &'a Arc<OpenAccount>,
    pub account: &'a Account,
    /// The account's label, said under the switch where there are several accounts.
    pub label: &'a str,
}

/// Serve to Other Apps on the Sync page, once: the title and its line above a row for each account (off until turned
/// on; on, it opens to the server's URL, the username and password with their copy buttons, and New Password…). With
/// several accounts each row's second line says whose it is.
pub fn group(parent: &gtk::Widget, toast: Rc<dyn Fn(&str)>, accounts: &[Served]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(cera_core::settings_rows::SERVE_TO_OTHER_APPS)
        .description(ABOUT)
        .build();
    let several = accounts.len() > 1;
    for (at, served) in accounts.iter().enumerate() {
        // Go To lands on the first account's.
        let row = account_row(parent, Rc::clone(&toast), served, several, at == 0);
        group.add(&row);
    }
    group
}

/// One account's row in the section.
fn account_row(parent: &gtk::Widget, toast: Rc<dyn Fn(&str)>, served: &Served, several: bool, first: bool) -> adw::ExpanderRow {
    let (open, account) = (served.open, served.account);
    let switch = adw::ExpanderRow::builder()
        .title(cera_core::settings_rows::SERVE_TO_OTHER_APPS)
        .use_markup(false)
        .show_enable_switch(true)
        .enable_expansion(false)
        .build();
    if several {
        switch.set_subtitle(served.label);
    }
    if first {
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
        credentials: RefCell::new(None),
        parent: parent.clone(),
        toast,
    });
    server.add_suffix(&section.copy_button("Server", |_| url(), &section));
    username.add_suffix(&section.copy_button("Username", |section| section.credentials.borrow().as_ref().map(|(username, _)| username.clone()), &section));
    password.add_suffix(&reveal);
    password.add_suffix(&section.copy_button("Password", |section| section.credentials.borrow().as_ref().map(|(_, password)| password.clone()), &section));
    for row in [server.upcast_ref::<gtk::Widget>(), username.upcast_ref(), password.upcast_ref(), regenerate.upcast_ref()] {
        switch.add_row(row);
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
        section.switch.set_enable_expansion(on);
        section.switch.set_expanded(on);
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
    switch.connect_destroy(move |_| {
        if let Some(closed) = weak.upgrade() {
            SECTIONS.with(|sections| sections.borrow_mut().retain(|section| !Rc::ptr_eq(section, &closed)));
        }
    });
    switch
}

/// The person's switch: turning the account's serving on or off, kept in its store.
fn connect_switch(section: &Rc<Section>, open: Arc<OpenAccount>, account: Account) {
    let weak = Rc::downgrade(section);
    section.switch.connect_enable_expansion_notify(move |switch| {
        let Some(section) = weak.upgrade() else { return };
        let on = switch.enables_expansion();
        switch.set_expanded(on);
        if on && section.credentials.borrow().is_none() {
            Section::read(&section, &account.user_id, None);
        }
        section.fill();
        let Some(server) = server() else { return };
        let (open, account, weak) = (Arc::clone(&open), account.clone(), Rc::downgrade(&section));
        tasks::run(async move { server.set_on(open, &account, on).await }, move |changed| {
            if let Err(problem) = changed
                && let Some(section) = weak.upgrade()
            {
                (section.toast)(&format!("Could not change it: {problem}"));
            }
            told();
        });
    });
}

/// New Password…, which asks first: apps signed in with the old one must be given the new.
fn new_password_dialog() -> adw::AlertDialog {
    let dialog = adw::AlertDialog::builder()
        .heading(NEW_PASSWORD_TITLE)
        .body(NEW_PASSWORD_WORDS)
        .build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("new", NEW_PASSWORD);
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
}
