//! The GNOME keyboard shortcuts dialog, built from the core's plain data.

use adw::prelude::*;
use cera_core::shortcuts::{self, Window};

/// Shows `window`'s shortcuts over `parent`.
pub fn show(parent: &impl IsA<gtk::Widget>, window: Window) {
    let dialog = adw::ShortcutsDialog::builder().title("Keyboard Shortcuts").build();
    for section in shortcuts::for_window(window) {
        let section_widget = adw::ShortcutsSection::new(Some(section.title));
        for row in section.rows {
            // libadwaita displays alternative accelerators separated by spaces in one item.
            let accelerator = row.accelerators.join(" ");
            section_widget.add(adw::ShortcutsItem::new(&row.title, &accelerator));
        }
        dialog.add(section_widget);
    }
    dialog.present(Some(parent));
}
