//! The interface's own icons, for what Adwaita draws no glyph for (the composer's quote level, link, Remove
//! Formatting and Expiration): carried in the program and written to Cera's cache folder, which the icon theme
//! searches, as Vox Nubis carries its own. Symbolic, so they take the theme's colours like Adwaita's. In a Flatpak the
//! cache folder is the app's own.

use std::path::{Path, PathBuf};

/// Each icon's name and drawing (`linux/cera/icons/`).
const ICONS: &[(&str, &str)] = &[
    ("cera-quote-more-symbolic", include_str!("../icons/cera-quote-more-symbolic.svg")),
    ("cera-quote-less-symbolic", include_str!("../icons/cera-quote-less-symbolic.svg")),
    ("cera-insert-link-symbolic", include_str!("../icons/cera-insert-link-symbolic.svg")),
    ("cera-format-clear-symbolic", include_str!("../icons/cera-format-clear-symbolic.svg")),
    ("cera-expiration-symbolic", include_str!("../icons/cera-expiration-symbolic.svg")),
    // The tray's icon and its three states (`cera_core::tray::Badge`), under the app's icon name in every build: the
    // desktop's top bar looks them up by name, in the theme or in `tray_folder`.
    ("dev.hviid.Cera-symbolic", include_str!("../../packaging/icons/dev.hviid.Cera-symbolic.svg")),
    ("dev.hviid.Cera-unread-symbolic", include_str!("../../packaging/icons/dev.hviid.Cera-unread-symbolic.svg")),
    ("dev.hviid.Cera-sign-in-symbolic", include_str!("../../packaging/icons/dev.hviid.Cera-sign-in-symbolic.svg")),
    ("dev.hviid.Cera-offline-symbolic", include_str!("../../packaging/icons/dev.hviid.Cera-offline-symbolic.svg")),
    // The same in colour (Preferences, General: Colour Icon).
    ("dev.hviid.Cera-tray", include_str!("../../packaging/icons/dev.hviid.Cera-tray.svg")),
    ("dev.hviid.Cera-tray-unread", include_str!("../../packaging/icons/dev.hviid.Cera-tray-unread.svg")),
    ("dev.hviid.Cera-tray-sign-in", include_str!("../../packaging/icons/dev.hviid.Cera-tray-sign-in.svg")),
    ("dev.hviid.Cera-tray-offline", include_str!("../../packaging/icons/dev.hviid.Cera-tray-offline.svg")),
];

/// The folder the tray's icons are in for the desktop's top bar (StatusNotifierItem's `IconThemePath`), for a desktop
/// whose icon theme lacks them (a checkout, a tarball in a folder of its own). None in a Flatpak, whose exported icons
/// the desktop's theme has, and whose cache folder the top bar cannot see.
pub fn tray_folder() -> Option<String> {
    if crate::clock::sandboxed() {
        return None;
    }
    cera_linux::paths::paths().map(|paths| paths.cache.join("icons").to_string_lossy().into_owned())
}

/// Writes the icons where the theme finds them, each file only where it differs.
pub fn install() {
    let Some(paths) = cera_linux::paths::paths() else { return };
    if let (Ok(folder), Some(display)) = (write(&paths.cache.join("icons")), gtk::gdk::Display::default()) {
        gtk::IconTheme::for_display(&display).add_search_path(folder);
    }
}

fn write(folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for (name, svg) in ICONS {
        let path = folder.join(format!("{name}.svg"));
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) {
            std::fs::write(&path, svg)?;
        }
    }
    Ok(folder.to_path_buf())
}
