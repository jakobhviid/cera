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
];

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
