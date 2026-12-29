//! Preferences, Shortcuts Outside Cera (DESIGN.md, "Go To from anywhere"; `cera_core::outside_shortcuts`): a row per
//! action (Go To, New Message, New Event, New Contact, Mail, Calendar, Contacts), each saying the key the desktop gave
//! it, read back from the Global Shortcuts portal, or "Not Set", with its own button: Set… asks the desktop to bind it,
//! Change… opens the desktop's own settings of Cera's shortcuts. Cera records no key: the desktop's dialog is where a
//! key is pressed. Where the desktop has no such portal the rows are hidden.
//!
//! Under them, for a shortcut of the person's own in any desktop: each action's command, written for how Cera is
//! installed, with Copy, and the steps on GNOME and on KDE Plasma.

use adw::prelude::*;
use cera_core::outside_shortcuts::{self, ACTIONS, Install};
use cera_core::settings_rows::{SettingId, WITH_THE_DESKTOP};

use super::toast;
use crate::global_keys::{self, Portal};
use crate::mail_window::MailWindow;

/// How Cera is installed, for the commands.
fn install() -> Install {
    Install::of(cera_linux::portal::sandboxed(), cera_linux::APP_ID, std::env::var("CERA_PROGRAM").ok().as_deref())
}

pub fn page(mail: &MailWindow) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let desktop = adw::PreferencesGroup::builder()
        .title(WITH_THE_DESKTOP)
        .description(
            "Keys of your desktop that reach Cera from anywhere, its windows closed or behind others. Cera sets none until \
             you choose Set…, and your desktop asks which key. Go To suggests Super+K, the twin of Ctrl+K in Cera's windows.",
        )
        .build();
    let mut rows = Vec::new();
    for action in ACTIONS {
        // The desktop's words for a key are shown as they are, never read as markup ("<Super>k").
        let row = adw::ActionRow::builder().title(action.title).use_markup(false).build();
        if action.id == "go-to" {
            // Go To finds it by name (Go To Shortcut), and opens the page at it.
            row.set_widget_name(SettingId::GoToShortcut.key());
        }
        let button = gtk::Button::builder().valign(gtk::Align::Center).build();
        let (id, mail) = (action.id, mail.clone());
        button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let done = {
                let (button, mail) = (button.downgrade(), mail.clone());
                move |answer: Result<Option<String>, String>| {
                    if let Some(button) = button.upgrade() {
                        button.set_sensitive(true);
                    }
                    match answer {
                        Ok(None) => {}
                        // Change… on a desktop that keeps the keys in its own settings: where they are.
                        Ok(Some(words)) => toast(&mail, &words),
                        // The person closed the desktop's dialog: nothing to say.
                        Err(problem) if problem.ends_with("cancelled") => {}
                        Err(problem) => toast(&mail, &format!("The desktop did not set the shortcut ({problem})")),
                    }
                }
            };
            if outside_shortcuts::button(&global_keys::bound(), id) == "Change…" {
                global_keys::change(id, done);
            } else {
                global_keys::set(id, move |answer| done(answer.map(|()| None)));
            }
        });
        row.add_suffix(&button);
        desktop.add(&row);
        rows.push((action.id, row.downgrade(), button.downgrade()));
    }
    page.add(&desktop);

    // Shown as the portal and the desktop's shortcuts stand, and again whenever they change.
    let show = {
        let desktop = desktop.downgrade();
        move || -> bool {
            let Some(desktop) = desktop.upgrade() else { return false };
            let portal = global_keys::portal();
            desktop.set_visible(portal != Portal::Missing);
            let bound = global_keys::bound();
            let busy = global_keys::busy() || portal == Portal::Asking;
            for (id, row, button) in &rows {
                let (Some(row), Some(button)) = (row.upgrade(), button.upgrade()) else { return false };
                row.set_subtitle(&outside_shortcuts::key_words(&bound, id));
                button.set_label(outside_shortcuts::button(&bound, id));
                button.set_sensitive(!busy);
            }
            true
        }
    };
    show();
    global_keys::watch(show);
    global_keys::refresh();

    let own = adw::PreferencesGroup::builder()
        .title("A Shortcut of Your Own")
        .description("Or give one of these commands to a shortcut in your desktop's own settings.")
        .build();
    let install = install();
    for action in ACTIONS {
        let command = outside_shortcuts::command(&install, action.option);
        let row = adw::ActionRow::builder().title(action.title).use_markup(false).subtitle(command.as_str()).subtitle_selectable(true).build();
        row.add_css_class("property");
        row.set_widget_name("own-shortcut-command");
        let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").tooltip_text("Copy Command").valign(gtk::Align::Center).css_classes(["flat"]).build();
        let mail = mail.clone();
        copy.connect_clicked(move |button| {
            button.clipboard().set_text(&command);
            toast(&mail, "Command copied");
        });
        row.add_suffix(&copy);
        own.add(&row);
    }
    page.add(&own);
    let steps = adw::PreferencesGroup::builder().title("Where to Add It").build();
    for (desktop, words) in [("GNOME", outside_shortcuts::GNOME_STEPS), ("KDE Plasma", outside_shortcuts::KDE_STEPS)] {
        let row = adw::ActionRow::builder().title(desktop).subtitle(words).build();
        row.add_css_class("property");
        steps.add(&row);
    }
    page.add(&steps);
    page
}
