//! A meeting's link opened from a GNOME window (Join on an event's card, its menu, Go To, Ctrl+J, a reminder's
//! notification, the invitation card): sent where the core's one route for Proton Meet links says
//! (`cera_core::meet::route`), today the browser, a `proton-meet:` link as Meet's own address.

use gtk::gio;
use gtk::prelude::IsA;

/// Opens the meeting `link` where the core's route sends it, over `parent`.
pub fn join(parent: Option<&impl IsA<gtk::Window>>, link: &str) {
    let address = cera_core::meet::browser_address(&crate::settings::get(), link);
    gtk::UriLauncher::new(&address).launch(parent, gio::Cancellable::NONE, |_| {});
}
