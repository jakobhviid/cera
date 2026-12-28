//! The keys of every window, bound from the core's command tables for the keyboard's layout (`cera_core::keymap`;
//! `docs/shortcuts.md`, "Keyboard layouts"). The layout is read from the keymap the compositor sends, through GDK's
//! keyboard device (`layout-names` and `active-layout-index`), which GNOME's input sources and KDE Plasma's layouts both
//! fill, in a Flatpak too; a switch of layout binds the keys again, so the menus, which show the accelerators bound,
//! follow at once, as do Go To, the tooltips and the shortcuts dialog when next drawn. The widgets' own controllers
//! (the composer's, the grid's) take the keys when they are made.

use adw::prelude::*;
use cera_core::keymap::{self, Layout};
use gtk::gdk;

/// Reads the keyboard's layout, binds the keys for it, and follows a switch of layout.
pub fn follow_layout(app: &adw::Application) {
    let keyboard = gdk::Display::default().and_then(|display| display.default_seat()).and_then(|seat| seat.keyboard());
    let Some(keyboard) = keyboard else {
        bind(app);
        return;
    };
    // GDK holds a US keymap until the compositor's arrives, a moment after the start: the first read is usually that,
    // and the real layout comes as a change (seen on GNOME 50).
    keymap::set(read(&keyboard));
    bind(app);
    for property in ["active-layout-index", "layout-names"] {
        let app = app.downgrade();
        keyboard.connect_notify_local(Some(property), move |keyboard, _| {
            let layout = read(keyboard);
            if keymap::set(layout) {
                tracing::info!(?layout, "the keyboard's layout changed");
                if let Some(app) = app.upgrade() {
                    bind(&app);
                }
            }
        });
    }
}

fn read(keyboard: &gdk::Device) -> Layout {
    Layout::of_keyboard(&keyboard.layout_names(), keyboard.active_layout_index())
}

/// Binds every table's keys as the application's accelerators, for the layout now.
pub fn bind(app: &adw::Application) {
    // Go To and the shortcuts dialog are each window's own action; every window's `win.` action of the name answers.
    for command in cera_core::shortcuts::APP_COMMANDS {
        app.set_accels_for_action(command.action, command.linux_keys());
    }
    crate::mail_window::bind_keys(app);
    crate::calendar::bind_keys(app);
    crate::contacts::bind_keys(app);
}
