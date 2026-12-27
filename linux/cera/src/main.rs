//! Cera for Proton on GNOME (ARCHITECTURE.md, "Linux"): one app, its windows opened by action.

mod application;
mod body_view;
mod calendar;
mod clock;
mod composer;
mod conversation;
mod finding;
mod goto;
mod icons;
mod invitation_card;
mod mail_window;
mod message_list;
mod model;
mod pickers;
mod pictures;
mod preferences;
mod search_field;
mod sending;
mod settings;
mod sidebar;
mod sign_in;
mod tasks;
mod triage;

use gtk::glib;

fn main() -> glib::ExitCode {
    // `cera --version`, before GTK: what the release's packaging checks, and what a person asks of a command.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("Cera {}", cera_core::product::version_line());
        return glib::ExitCode::SUCCESS;
    }
    // The GPU probe's child (`cera_linux::webkit_gpu`): asks the GPU and says what answered, nothing else.
    if std::env::args().nth(1).as_deref() == Some(cera_linux::webkit_gpu::PROBE_ARG) {
        cera_linux::webkit_gpu::probe_main();
        return glib::ExitCode::SUCCESS;
    }
    application::run()
}
