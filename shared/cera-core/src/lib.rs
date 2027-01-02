//! Cera's shared core: the app's model over Proton's SDK. The only crate that calls the SDK
//! (ARCHITECTURE.md, "What Cera adds in Rust").

// The Mac's rustc computes the layout of the local DAV server's write future (an async chain through the core's contact
// writes) deeper than the default 128 allows; the toolbox's does not.
#![recursion_limit = "256"]

/// The product's name, untranslated.
pub const PRODUCT_NAME: &str = "Cera";

/// The non-affiliation notice, shown in the About window on every platform (AGENTS.md, "Hard rules").
pub use cera_wire::about::NOTICE;

pub mod account_names;
pub mod account_picture;
pub mod account_pages;
pub mod actions;
pub mod agents;
pub mod api;
pub mod avatars;
pub mod app_icon;
pub mod backgrounds;
pub mod bodies;
pub mod booking;
pub mod booking_form;
pub mod calendar;
pub mod card_names;
pub mod colour_picker;
pub mod colours;
pub mod calendar_busy;
pub mod calendar_commands;
pub mod calendar_sidebar;
pub mod calendar_up_next;
pub mod calendar_edits;
pub mod calendar_invitations;
pub mod calendar_pane;
pub mod calendar_repeat;
pub mod calendar_share;
pub mod calendar_sheets;
pub mod calendar_window;
/// The time grid's zoom, which lives in `cera_wire::zoom` so the Mac's app, which links the wire alone, reads the same sums.
pub use cera_wire::zoom as calendar_zoom;
/// The message column's width and the fit of a wide body at the person's text size, which live in `cera_wire::reading`
/// for the same reason.
pub use cera_wire::reading as body_fit;
pub mod contacts_commands;
pub mod content_search;
pub mod composer_commands;
pub mod commands;
pub mod composer;
pub mod contract;
pub mod deleting;
pub mod desktop_search;
pub mod contacts;
pub mod drafts;
pub mod dav;
pub mod drag;
pub mod entitlements;
pub mod extras;
pub mod favorites;
pub mod files;
pub mod list_views;
pub mod filters;
pub mod finding;
pub mod free_times;
pub mod forwarding;
pub mod goto;
pub mod hotkey;
pub mod guard;
pub mod hover;
pub mod core;
pub mod identity;
pub mod initials;
pub mod intents;
pub mod invitation_card;
pub mod invitations;
pub mod invite_names;
pub mod keymap;
pub mod keyring;
pub mod keyring_page;
pub mod links;
pub mod linkify;
pub mod locating;
pub mod lock;
pub mod login;
pub mod mac_menus;
pub mod mail_window;
#[cfg(test)]
mod lookalike_corpus;
pub mod mail;
pub mod mcp;
pub mod meet;
pub mod meeting;
pub mod mentions;
pub mod notify;
pub mod one_list;
pub mod outside;
pub mod outside_shortcuts;
pub mod pace;
pub mod person_card;
pub mod person_lists;
pub mod person_pane;
pub mod pickers;
mod scroll;
pub mod searching;
pub mod places;
pub mod place_menus;
pub mod plan;
pub mod problem;
pub mod product;
pub mod reading;
pub mod read_receipt;
pub mod recipients;
pub mod refresh;
pub mod rules;
pub mod remote;
pub mod reminders;
pub mod running;
pub mod sender_actions;
pub mod zone_picker;
/// The maths of a picture on its ground, in `cera-wire` so the Mac's apps use the same (`cera_wire::picture_contrast`).
pub use cera_wire::picture_contrast;
pub mod senders;
pub mod save_pace;
pub mod sending;
pub mod settle;
pub mod site_icons;
pub mod system_calendars;
pub mod system_changes;
pub mod system_contacts;
pub mod system_mirror;
pub mod preferences;
pub mod previews;
pub mod save_in;
pub mod privacy;
pub mod settings;
pub mod settings_page;
pub mod settings_rows;
pub mod shortcuts;
pub mod snoozing;
pub mod states;
pub mod sign_in;
pub mod sign_in_page;
pub mod signatures;
mod stores;
pub mod threads;
pub mod times;
pub mod tray;
pub mod triage;
pub mod update_restart;
pub mod updates;
pub mod views;
pub mod windows;
pub mod work;

#[cfg(test)]
mod testing;
