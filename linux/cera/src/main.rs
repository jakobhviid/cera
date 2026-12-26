//! Cera for Proton on GNOME (ARCHITECTURE.md, "Linux"): one app, its windows opened by action.

mod application;
mod body_view;
mod clock;
mod conversation;
mod finding;
mod goto;
mod mail_window;
mod message_list;
mod model;
mod pictures;
mod sidebar;
mod sign_in;
mod tasks;
mod triage;

use gtk::glib;

fn main() -> glib::ExitCode {
    application::run()
}
