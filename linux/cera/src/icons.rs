//! The interface's own icons, for what Adwaita draws no glyph for (the composer's quote level, link, Remove
//! Formatting and Expiration) and what Breeze, the icon theme KDE Plasma gives GTK, lacks or keeps only in Adwaita's
//! `legacy` folder (the lists, the picture glyph, the Preferences pages), and the two Mail actions the themes draw badly or
//! not at all, Archive and Label As (`cera-archive`, `cera-tag`, drawn by `linux/packaging/icons/draw.py`): carried in the program and
//! written to Cera's cache folder, which the icon theme searches, as Vox Nubis carries its own. Symbolic, so they take
//! the theme's colours like Adwaita's. In a Flatpak the cache folder is the app's own.
//!
//! The copies of Adwaita's (`cera-image`, `-list-bullet`, `-list-ordered`, `-preferences-*`, `-shield`, `-shield-off`, `-lock-open`) are GNOME's
//! adwaita-icon-theme 51.0, LGPL-3.0-only OR CC-BY-SA-3.0, drawn under their own names for Cera's.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use adw::prelude::*;
use cera_core::app_icon::Launcher;
use cera_core::preferences::Preferences;

/// Each icon's name and drawing (`linux/cera/icons/`).
const ICONS: &[(&str, &str)] = &[
    ("cera-quote-more-symbolic", include_str!("../icons/cera-quote-more-symbolic.svg")),
    ("cera-quote-less-symbolic", include_str!("../icons/cera-quote-less-symbolic.svg")),
    ("cera-insert-link-symbolic", include_str!("../icons/cera-insert-link-symbolic.svg")),
    ("cera-format-clear-symbolic", include_str!("../icons/cera-format-clear-symbolic.svg")),
    ("cera-expiration-symbolic", include_str!("../icons/cera-expiration-symbolic.svg")),
    ("cera-image-symbolic", include_str!("../icons/cera-image-symbolic.svg")),
    ("cera-archive-symbolic", include_str!("../../packaging/icons/cera-archive-symbolic.svg")),
    ("cera-tag-symbolic", include_str!("../../packaging/icons/cera-tag-symbolic.svg")),
    ("cera-list-bullet-symbolic", include_str!("../icons/cera-list-bullet-symbolic.svg")),
    ("cera-list-ordered-symbolic", include_str!("../icons/cera-list-ordered-symbolic.svg")),
    ("cera-preferences-appearance-symbolic", include_str!("../icons/cera-preferences-appearance-symbolic.svg")),
    ("cera-preferences-notifications-symbolic", include_str!("../icons/cera-preferences-notifications-symbolic.svg")),
    ("cera-preferences-privacy-symbolic", include_str!("../icons/cera-preferences-privacy-symbolic.svg")),
    // Adwaita's `input-keyboard-symbolic` (50.0): its keyboard-shortcuts glyph is only in `legacy`.
    ("cera-preferences-shortcuts-symbolic", include_str!("../icons/cera-preferences-shortcuts-symbolic.svg")),
    // Adwaita's `security-high-symbolic` and `security-low-symbolic` (50.0): the shield of a message's tracker
    // protection, on and off (`shield`); Breeze has no shield of that shape.
    ("cera-shield-symbolic", include_str!("../icons/cera-shield-symbolic.svg")),
    ("cera-shield-off-symbolic", include_str!("../icons/cera-shield-off-symbolic.svg")),
    // Adwaita's `changes-allow-symbolic` (50.0): the open lock of a message that is signed and not encrypted (`lock`);
    // the closed lock is `channel-secure-symbolic`, as the person card's.
    ("cera-lock-open-symbolic", include_str!("../icons/cera-lock-open-symbolic.svg")),
    // The meeting services' marks (`cera_calendar::links::MARKS`, drawn by `linux/packaging/icons/draw_meetings.py`): a
    // monogram of each known service, a video camera for one Cera does not know; beside the service's name.
    ("cera-meeting-proton-meet-symbolic", include_str!("../icons/cera-meeting-proton-meet-symbolic.svg")),
    ("cera-meeting-zoom-symbolic", include_str!("../icons/cera-meeting-zoom-symbolic.svg")),
    ("cera-meeting-google-meet-symbolic", include_str!("../icons/cera-meeting-google-meet-symbolic.svg")),
    ("cera-meeting-teams-symbolic", include_str!("../icons/cera-meeting-teams-symbolic.svg")),
    ("cera-meeting-slack-symbolic", include_str!("../icons/cera-meeting-slack-symbolic.svg")),
    ("cera-meeting-webex-symbolic", include_str!("../icons/cera-meeting-webex-symbolic.svg")),
    ("cera-meeting-jitsi-symbolic", include_str!("../icons/cera-meeting-jitsi-symbolic.svg")),
    ("cera-meeting-whereby-symbolic", include_str!("../icons/cera-meeting-whereby-symbolic.svg")),
    ("cera-meeting-goto-symbolic", include_str!("../icons/cera-meeting-goto-symbolic.svg")),
    ("cera-meeting-skype-symbolic", include_str!("../icons/cera-meeting-skype-symbolic.svg")),
    ("cera-meeting-zoho-symbolic", include_str!("../icons/cera-meeting-zoho-symbolic.svg")),
    ("cera-meeting-bluejeans-symbolic", include_str!("../icons/cera-meeting-bluejeans-symbolic.svg")),
    ("cera-meeting-chime-symbolic", include_str!("../icons/cera-meeting-chime-symbolic.svg")),
    ("cera-meeting-ringcentral-symbolic", include_str!("../icons/cera-meeting-ringcentral-symbolic.svg")),
    ("cera-meeting-video-symbolic", include_str!("../icons/cera-meeting-video-symbolic.svg")),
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
    // Every look of the app icon this build has, by its name (`cera_linux::app_icon`): the window, About, the sign-in
    // page and Preferences' choice find them here.
    cera_linux::app_icon::write_drawings(folder)?;
    for (name, svg) in ICONS {
        let path = folder.join(format!("{name}.svg"));
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) {
            std::fs::write(&path, svg)?;
        }
    }
    let kept: Vec<&str> = cera_linux::app_icon::DRAWINGS.iter().chain(ICONS).map(|(name, _)| *name).collect();
    remove_others(folder, &kept);
    Ok(folder.to_path_buf())
}

/// Removes the app's own drawings in `folder` this build no longer has (an earlier version's looks of the app icon), so
/// the folder holds what the build writes and nothing more. Only the app's names (`dev.hviid.Cera...`): the folder is
/// the app's, but nothing else in it is touched.
fn remove_others(folder: &Path, kept: &[&str]) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if let Some(name) = file.strip_suffix(".svg")
            && name.starts_with("dev.hviid.Cera")
            && !kept.contains(&name)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What shows the app icon besides the window's default icon (the sign-in page, an open About), told each new name;
/// false once it is gone, which drops it.
type Follower = Box<dyn Fn(&str) -> bool>;

thread_local! {
    static FOLLOWERS: RefCell<Vec<Follower>> = const { RefCell::new(Vec::new()) };
}

fn dark() -> bool {
    adw::StyleManager::default().is_dark()
}

/// As the app starts: the window shows the look chosen for the style, and the launcher entry names it again (an upgrade
/// puts the install's back); both again whenever libadwaita's style turns light or dark, which it does with the
/// desktop's, while the window is hidden too (App Icon, ARCHITECTURE.md, "Linux").
pub fn start() {
    style_changed();
    adw::StyleManager::default().connect_dark_notify(|_| style_changed());
}

fn style_changed() {
    cera_linux::app_icon::set_dark_style(dark());
    show();
    name_in_entry();
}

/// The icon of the style now, by its name in the icon theme, for a window, an About dialog or a page.
pub fn name() -> String {
    cera_linux::app_icon::icon_name(&crate::settings::get(), dark())
}

/// A launcher's icon of the style now, by its name in the icon theme: the same look as [`name`], drawn for Calendar or
/// Contacts.
pub fn name_for(launcher: Launcher) -> String {
    cera_linux::app_icon::icon_name_for(&crate::settings::get(), launcher, dark())
}

/// Shows `launcher`'s look as `window`'s icon (Calendar's and Contacts' windows, each its launcher's app for the desktop:
/// `crate::dock`), and keeps it turned with the style and the choice while the window lives.
pub fn show_in_window(window: &gtk::Window, launcher: Launcher) {
    window.set_icon_name(Some(&name_for(launcher)));
    let window = window.downgrade();
    follow(move |_| window.upgrade().inspect(|window| window.set_icon_name(Some(&name_for(launcher)))).is_some());
}

/// Shows Meet's look as the Meet window's icon (DESIGN.md, "The icon": tiles, in the look chosen for the launchers),
/// and keeps it turned with the style and the choice while the window lives.
pub fn show_meet_in_window(window: &gtk::Window) {
    let name = || cera_linux::app_icon::meet_icon_name(&crate::settings::get(), dark());
    window.set_icon_name(Some(&name()));
    let window = window.downgrade();
    follow(move |_| window.upgrade().inspect(|window| window.set_icon_name(Some(&name()))).is_some());
}

/// Shows the app icon in `about` and keeps it turned with the style and the choice while it is open.
pub fn show_in_about(about: &adw::AboutDialog) {
    about.set_application_icon(&name());
    let about = about.downgrade();
    follow(move |name| about.upgrade().inspect(|about| about.set_application_icon(name)).is_some());
}

fn follow(follower: impl Fn(&str) -> bool + 'static) {
    FOLLOWERS.with_borrow_mut(|followers| followers.push(Box::new(follower)));
}

/// A setting changed: the look shown and the launcher entry follow a new App Icon, Seal Wax or Frame.
pub fn settings_changed(before: &Preferences, after: &Preferences) {
    let look = |kept: &Preferences| (kept.app_icon_light, kept.app_icon_dark, kept.seal_wax, kept.app_icon_frame);
    if look(before) != look(after) {
        show();
        name_in_entry();
    }
}

fn show() {
    let name = name();
    gtk::Window::set_default_icon_name(&name);
    FOLLOWERS.with_borrow_mut(|followers| followers.retain(|follower| follower(&name)));
}

/// The launcher entry, off the window's thread, as it reads and writes files.
fn name_in_entry() {
    let preferences = crate::settings::get();
    std::thread::spawn(move || cera_linux::app_icon::apply(&preferences));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_the_icons_removes_an_earlier_versions_looks_and_nothing_else() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("icons");
        std::fs::create_dir_all(&folder).unwrap();
        for old in ["dev.hviid.Cera-tablet-night.svg", "dev.hviid.Cera.Dev.Calendar-envelope-blue.svg"] {
            std::fs::write(folder.join(old), "<svg/>").unwrap();
        }
        std::fs::write(folder.join("someone-else.svg"), "<svg/>").unwrap();
        std::fs::write(folder.join("dev.hviid.Cera.txt"), "a note").unwrap();
        write(&folder).unwrap();
        let mut left: Vec<String> =
            std::fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let mut wanted: Vec<String> =
            cera_linux::app_icon::DRAWINGS.iter().chain(ICONS).map(|(name, _)| format!("{name}.svg")).collect();
        wanted.extend(["dev.hviid.Cera.txt".to_owned(), "someone-else.svg".to_owned()]);
        wanted.sort();
        assert_eq!(left, wanted);
    }

    /// Every mark the core names for a meeting service has its drawing, and a drawing is a mark the core names.
    #[test]
    fn every_meeting_mark_the_core_names_is_drawn() {
        for mark in cera_calendar::links::MARKS {
            assert!(ICONS.iter().any(|(name, svg)| *name == mark && svg.contains("<path")), "{mark}");
        }
        let drawn: Vec<&str> = ICONS.iter().map(|(name, _)| *name).filter(|name| name.starts_with("cera-meeting-")).collect();
        assert_eq!(drawn.len(), cera_calendar::links::MARKS.len(), "{drawn:?}");
    }

    /// Every icon name the windows use is in the icon theme or Cera's own (D-0151): a name the theme lacks draws as a
    /// grey blob (GNOME 50's Adwaita has no `emblem-ok-symbolic`, `emblem-shared-symbolic` or
    /// `emblem-synchronizing-symbolic`). The names are the `-symbolic` string literals of `linux/cera/src` (the tests
    /// excepted), looked up in the display's theme with Cera's own icons written where it searches. Skipped with no
    /// display, as the other GTK tests are; the gate's broadway display has Adwaita.
    #[test]
    fn every_icon_name_the_windows_use_is_in_the_theme_or_cera_s_own() {
        let names = icon_names_in_the_source();
        assert!(names.len() > 100, "the scan found only {}", names.len());
        crate::gtk_test::run("every_icon_name_the_windows_use_is_in_the_theme_or_cera_s_own", move || {
            let folder = tempfile::tempdir().unwrap();
            write(folder.path()).unwrap();
            let display = gtk::gdk::Display::default().expect("a display");
            let theme = gtk::IconTheme::for_display(&display);
            theme.add_search_path(folder.path());
            let missing: Vec<&String> = names.iter().filter(|name| !theme.has_icon(name)).collect();
            assert!(missing.is_empty(), "icon names the theme and Cera's own icons lack (they draw as a blob): {missing:?}");
        });
    }

    /// The icon names in the program's source: each `"...-symbolic"` string literal outside the test modules, and the
    /// names in `ICONS` are excluded by the test above's look-up, not here.
    fn icon_names_in_the_source() -> std::collections::BTreeSet<String> {
        fn walk(folder: &Path, names: &mut std::collections::BTreeSet<String>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, names);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    // A file's tests come last (`#[cfg(test)]`): what follows is not the windows'.
                    let text = text.split("#[cfg(test)]").next().unwrap_or_default();
                    for literal in text.split('"').skip(1).step_by(2) {
                        let icon = literal.ends_with("-symbolic")
                            && !literal.is_empty()
                            && literal.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.' || c.is_ascii_uppercase());
                        if icon {
                            names.insert(literal.to_owned());
                        }
                    }
                }
            }
        }
        let mut names = std::collections::BTreeSet::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut names);
        names
    }
}
