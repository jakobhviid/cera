//! The core's end-to-end tests against a fake Proton, one module per part, built as one test binary: each binary
//! links the whole SDK, so one of them links once and takes a tenth of the disk eleven did.

mod common;

mod account_picture;
mod accounts;
mod attachments;
mod avatars;
mod actions;
mod bodies;
mod booking;
mod calendar;
mod calendars_from_system;
mod contacts;
mod content_search;
mod dav;
mod drafts;
mod exporting;
mod importing;
mod locating;
mod extras;
mod files;
mod filters;
mod finding;
mod forwarding;
mod guard;
mod mail;
mod managing;
mod mcp;
mod meet;
mod pickers;
mod recipients;
mod places;
mod public_key;
mod sender;
mod sharing;
mod senders;
mod scale;
mod sending;
mod site_icons;
mod settings;
mod sign_in;
mod signatures;
mod system_calendar;
mod system_contacts;
mod threads;
mod views;
