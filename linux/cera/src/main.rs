//! Cera for Proton on GNOME (ARCHITECTURE.md, "Linux"): one app, its windows opened by action.

mod account_names;
mod account_picture;
mod again;
mod application;
mod areas;
mod attachments;
mod avatars;
mod background;
mod body_view;
mod calendar;
mod card_names;
mod clock;
mod colour_picker;
mod composer;
mod contacts;
mod contacts_area;
mod divider;
mod deleting;
mod dock;
mod drag;
mod content_search;
mod conversation;
mod favorites;
mod finding;
mod goto;
mod go_to_window;
mod global_keys;
#[cfg(test)]
mod gtk_test;
mod header_fit;
mod icons;
mod invitation_card;
mod invite_rows;
mod keyring_page;
mod keys;
mod krunner;
mod mail_window;
mod mcp;
mod list_row;
mod local_dav;
mod login;
mod message_answers;
mod message_list;
mod message_tools;
mod message_mode;
mod model;
mod next_event;
mod notifications;
mod one_list;
mod pickers;
mod person_card;
mod person_lists;
mod person_popover;
mod pictures;
mod popovers;
mod place_menus;
mod preferences;
mod preview;
mod poppler;
mod preview_pdf;
#[cfg(feature = "preview-media")]
mod preview_media;
#[cfg(feature = "preview-media")]
mod preview_player;
mod refresh;
mod restart;
mod search_field;
mod search_toggle;
mod search_provider;
mod row_hover;
mod sender;
mod sending;
mod meeting;
mod meet_window;
#[cfg(feature = "meet")]
mod meet_devices;
#[cfg(feature = "meet")]
mod meet_media;
#[cfg(feature = "meet")]
mod meet_screen;
#[cfg(feature = "meet")]
mod meet_video;
mod settings;
mod site_icons;
mod shortcuts;
mod lock;
mod shield;
mod sidebar;
mod snooze;
mod time_dialog;
mod sign_in;
mod states;
mod system_calendar;
mod system_calendars;
mod system_contacts;
mod tasks;
mod tooltips;
mod tray;
mod triage;
mod window_state;
mod zones;

use gtk::glib;

fn main() -> glib::ExitCode {
    // `cera --version`, before GTK: what the release's packaging checks, and what a person asks of a command.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("Cera {}", cera_core::product::version_line());
        return glib::ExitCode::SUCCESS;
    }
    // `cera --restart-for-update`, from the Homebrew cask's postflight after an upgrade: asks a running Cera over D-Bus to
    // restart as this version, and ends; nothing running, nothing started. Before GTK, so it needs no display.
    // `cera --mcp`, the stdio server an AI agent starts (ARCHITECTURE.md, "Cera for AI agents"): it passes lines to the
    // running Cera's socket and needs no display.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        return mcp::serve_stdio();
    }
    if std::env::args().skip(1).any(|argument| argument == "--restart-for-update") {
        return restart::ask_running(&restart::program());
    }
    application::run()
}
