//! The app icon chosen in Preferences, Appearance (DESIGN.md, "The icon"; ARCHITECTURE.md, "Linux"), one look for the
//! desktop's light style and one for its dark style, named in the launcher entry GNOME Shell and KDE Plasma show the
//! app by: the dash, the overview, the app grid and the window switcher all draw the entry's `Icon`, and know the
//! window by its app ID. A desktop entry has one `Icon` and none per style, so the look of the style now is named, and
//! named again when the style turns. The release's own look (Tablet by day, red) is named by the app's icon name,
//! which every install puts in the icon theme; any other is the path of a copy of its drawing in the app's data folder,
//! made from the one the program carries, since the Shell reads the entry outside Cera and Cera's own icon folder is
//! not in its theme. Nothing in a Flatpak, which exports its entry and cannot change it. Adapted from Vox Nubis's
//! `vox_linux::app_icon` (the same author's).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use cera_core::app_icon::{AppIcon, Wax};
use cera_core::commands::Platform;
use cera_core::preferences::Preferences;

use crate::APP_ID;

/// Whether this is the Dev build, a build run from the checkout: its looks are drawn in a wax of its own.
pub const DEV: bool = cfg!(debug_assertions);

macro_rules! drawings {
    ($($name:literal,)*) => {
        &[$(($name, include_str!(concat!("../../packaging/icons/", $name, ".svg")))),*]
    };
}

/// Every look's drawing, by its icon name (`AppIcon::icon_name`), carried in the program: the release's thirty-two and
/// the Dev build's sixteen. The window finds them in the icon theme (`write_drawings`), the launcher entry by the path
/// of a copy.
pub const DRAWINGS: &[(&str, &str)] = drawings![
    "dev.hviid.Cera",
    "dev.hviid.Cera-envelope",
    "dev.hviid.Cera-envelope-blue",
    "dev.hviid.Cera-envelope-blue-night",
    "dev.hviid.Cera-envelope-blue-night-violet",
    "dev.hviid.Cera-envelope-blue-violet",
    "dev.hviid.Cera-envelope-night",
    "dev.hviid.Cera-envelope-night-violet",
    "dev.hviid.Cera-envelope-square",
    "dev.hviid.Cera-envelope-square-night",
    "dev.hviid.Cera-envelope-square-night-violet",
    "dev.hviid.Cera-envelope-square-violet",
    "dev.hviid.Cera-envelope-tile",
    "dev.hviid.Cera-envelope-tile-night",
    "dev.hviid.Cera-envelope-tile-night-violet",
    "dev.hviid.Cera-envelope-tile-violet",
    "dev.hviid.Cera-envelope-violet",
    "dev.hviid.Cera-tablet-boxwood",
    "dev.hviid.Cera-tablet-boxwood-night",
    "dev.hviid.Cera-tablet-boxwood-night-violet",
    "dev.hviid.Cera-tablet-boxwood-violet",
    "dev.hviid.Cera-tablet-night",
    "dev.hviid.Cera-tablet-night-violet",
    "dev.hviid.Cera-tablet-square",
    "dev.hviid.Cera-tablet-square-night",
    "dev.hviid.Cera-tablet-square-night-violet",
    "dev.hviid.Cera-tablet-square-violet",
    "dev.hviid.Cera-tablet-tile",
    "dev.hviid.Cera-tablet-tile-night",
    "dev.hviid.Cera-tablet-tile-night-violet",
    "dev.hviid.Cera-tablet-tile-violet",
    "dev.hviid.Cera-tablet-violet",
    "dev.hviid.Cera.Dev",
    "dev.hviid.Cera.Dev-envelope",
    "dev.hviid.Cera.Dev-envelope-blue",
    "dev.hviid.Cera.Dev-envelope-blue-night",
    "dev.hviid.Cera.Dev-envelope-night",
    "dev.hviid.Cera.Dev-envelope-square",
    "dev.hviid.Cera.Dev-envelope-square-night",
    "dev.hviid.Cera.Dev-envelope-tile",
    "dev.hviid.Cera.Dev-envelope-tile-night",
    "dev.hviid.Cera.Dev-tablet-boxwood",
    "dev.hviid.Cera.Dev-tablet-boxwood-night",
    "dev.hviid.Cera.Dev-tablet-night",
    "dev.hviid.Cera.Dev-tablet-square",
    "dev.hviid.Cera.Dev-tablet-square-night",
    "dev.hviid.Cera.Dev-tablet-tile",
    "dev.hviid.Cera.Dev-tablet-tile-night",
];

/// The drawing of the icon named `name`.
pub fn drawing(name: &str) -> Option<&'static str> {
    DRAWINGS.iter().find(|(known, _)| *known == name).map(|(_, svg)| *svg)
}

/// Whether the desktop's style is dark, as the window last heard it: [`apply`] names that style's look.
static DARK: AtomicBool = AtomicBool::new(false);

/// Says whether the desktop's style is dark (libadwaita's style), for the next [`apply`].
pub fn set_dark_style(dark_style: bool) {
    DARK.store(dark_style, Ordering::Relaxed);
}

/// Whether the desktop's style was dark, as last said.
pub fn dark_style() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// Whether this build offers the choice: not the Flatpak, whose exported launcher entry the sandbox cannot change.
pub fn offered() -> bool {
    !crate::portal::sandboxed()
}

/// The look chosen for a style as this build shows it: the person's choice, or the default where none is offered.
pub fn chosen(preferences: &Preferences, dark: bool) -> (AppIcon, Wax) {
    if offered() {
        (preferences.app_icon(Platform::Linux, dark), preferences.seal_wax)
    } else {
        (AppIcon::default_for(Platform::Linux, dark), Wax::Red)
    }
}

/// The icon theme's name of the look chosen for a style, in this build.
pub fn icon_name(preferences: &Preferences, dark: bool) -> String {
    let (icon, wax) = chosen(preferences, dark);
    icon.icon_name(wax, DEV)
}

/// The first line of an entry Cera writes in the user's folder over a system package's own, in `$XDG_DATA_DIRS`:
/// written again from the package's at each start, so it follows the package's changes, and removed while the release's
/// own look is named, or once the package's entry is gone. Its words stay as they are, as they are how Cera knows the
/// entry for its own.
const WRITTEN: &str = "# Written by Cera over the installed entry, for the app icon chosen in Preferences, Appearance.\n";

/// Writes the drawings in `folder` where the icon theme finds them by name, each file only where it differs, and gives
/// the folder back.
pub fn write_drawings(folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for (name, svg) in DRAWINGS {
        // Not the Dev build's in a release, nor the release's in the Dev build, whose names are the same stem.
        if is_dev_name(name) != DEV {
            continue;
        }
        let path = folder.join(format!("{name}.svg"));
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) {
            std::fs::write(&path, svg)?;
        }
    }
    Ok(folder.to_path_buf())
}

fn is_dev_name(name: &str) -> bool {
    name.starts_with(crate::ICON_DEV)
}

/// The user's folder of launcher entries, then the system's (`$XDG_DATA_DIRS`), the first holding the entry winning.
fn application_folders() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|value| !value.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    crate::paths::applications_folder()
        .into_iter()
        .chain(system.split(':').filter(|folder| !folder.is_empty()).map(|folder| Path::new(folder).join("applications")))
        .collect()
}

/// Names the look chosen for the desktop's style ([`dark_style`]) in the app's launcher entry, with a copy of the
/// drawings of both styles' looks kept where they are not the install's own. Nothing in a Flatpak. Off the window's
/// thread: it reads and writes files.
pub fn apply(preferences: &Preferences) {
    if !offered() {
        return;
    }
    let Some(paths) = crate::paths::paths() else { return };
    // One at a time, each with the choice and the style as they are once it runs: a choice changed, or the style
    // turned, while another writes the same files leaves the entry as the last says.
    static APPLYING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _applying = APPLYING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let chosen = [chosen(preferences, false), chosen(preferences, true)];
    let [light, dark] = icons_for(&paths.data.join("icons"), chosen);
    let (look, icon) = if dark_style() { (chosen[1], dark) } else { (chosen[0], light) };
    let Some(icon) = icon else { return };
    if let Err(error) = name_icon(&application_folders(), APP_ID, &icon) {
        eprintln!("cera: could not give the launcher entry the app icon {}: {error}", look.0.key());
    }
}

/// What the entry's `Icon` says for each of `chosen`, the light style's and the dark style's: the app's ID for the
/// release's own look, which every install puts in the icon theme; for any other, the path of a copy of its drawing in
/// `copies`, as an install's own folder may be one version's (Homebrew's Caskroom) and the Shell does not search Cera's
/// icon folder. The copies of both stay, so a change of style needs only the `Icon` line; any other copy goes. None for
/// a look the program lacks a drawing of, which leaves the entry as it is.
fn icons_for(copies: &Path, chosen: [(AppIcon, Wax); 2]) -> [Option<String>; 2] {
    let wanted: Vec<String> = chosen.iter().map(|(icon, wax)| icon.icon_name(*wax, DEV)).collect();
    if let Ok(entries) = std::fs::read_dir(copies) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if let Some(name) = file.strip_suffix(".svg")
                && name.starts_with("dev.hviid.Cera")
                && !wanted.iter().any(|keep| keep == name)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    chosen.map(|(icon, wax)| {
        if icon.in_the_theme(wax, DEV) {
            return Some(APP_ID.to_owned());
        }
        let name = icon.icon_name(wax, DEV);
        let Some(svg) = drawing(&name) else {
            eprintln!("cera: this build has no drawing of the app icon {name}");
            return None;
        };
        let copy = copies.join(format!("{name}.svg"));
        // Private, as the app's other folders are.
        use std::os::unix::fs::DirBuilderExt;
        let made = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(copies);
        if let Err(error) = made.and_then(|()| replace_if_changed(&copy, svg.as_bytes()).map(drop)) {
            eprintln!("cera: could not keep the app icon in {}: {error}", copies.display());
            return None;
        }
        copy.to_str().map(str::to_owned)
    })
}

/// Names `icon` in the launcher entry `<id>.desktop`, in the first of `folders` (the user's own) or after it. The
/// install's entry in the user's folder (Homebrew's cask, a build of one's own) has its `Icon` line changed and nothing
/// else; over a system package's entry, Cera writes one of its own in the user's folder while it names another look than
/// the release's. Whether anything changed.
fn name_icon(folders: &[PathBuf], id: &str, icon: &str) -> std::io::Result<bool> {
    let Some((own_folder, others)) = folders.split_first() else { return Ok(false) };
    let file_name = format!("{id}.desktop");
    let own = own_folder.join(&file_name);
    // A link is the user's own arrangement, and what it points at may be anyone's: left alone.
    if own.is_symlink() {
        return Ok(false);
    }
    match std::fs::read(&own) {
        Ok(bytes) => {
            let Ok(text) = String::from_utf8(bytes) else { return Ok(false) };
            if !text.starts_with(WRITTEN) {
                return replace_if_changed(&own, with_icon(&text, icon).as_bytes());
            }
        }
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        Err(_) => {}
    }
    let installed = others.iter().find_map(|folder| std::fs::read_to_string(folder.join(&file_name)).ok());
    match installed {
        Some(text) if icon != id => replace_if_changed(&own, format!("{WRITTEN}{}", with_icon(&text, icon)).as_bytes()),
        // Cera's own entry, if any, goes: the package's shows its own icon.
        _ => match std::fs::remove_file(&own) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        },
    }
}

/// The entry's text with the `Icon` line of its `[Desktop Entry]` group saying `icon`, added under the group's heading
/// where it has none; every other line as it was.
fn with_icon(text: &str, icon: &str) -> String {
    // A value's backslash is written doubled (the Desktop Entry Specification's escapes).
    let line = format!("Icon={}", icon.replace('\\', "\\\\"));
    let mut group = "";
    let mut named = false;
    let mut lines: Vec<String> = Vec::new();
    for current in text.lines() {
        if current.starts_with('[') {
            group = current.trim();
        }
        if group == "[Desktop Entry]" && !named && current.starts_with("Icon=") {
            lines.push(line.clone());
            named = true;
        } else {
            lines.push(current.to_owned());
        }
    }
    if !named && let Some(heading) = lines.iter().position(|current| current.trim() == "[Desktop Entry]") {
        lines.insert(heading + 1, line);
    }
    lines.join("\n") + "\n"
}

/// Writes `contents` to `path` unless it holds them already: through a file beside it, renamed into place, so the file
/// is never missing or half written (Homebrew moves its own entry back at an upgrade, and the upgrade fails where it
/// is gone). Whether it was written.
fn replace_if_changed(path: &Path, contents: &[u8]) -> std::io::Result<bool> {
    if std::fs::read(path).ok().as_deref() == Some(contents) {
        return Ok(false);
    }
    let folder = path.parent().ok_or_else(|| std::io::Error::from(ErrorKind::InvalidInput))?;
    std::fs::create_dir_all(folder)?;
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    // Hidden, and not named `.desktop`, so nothing reads it as an entry meanwhile.
    let temporary = folder.join(format!(".{name}.{}.cera", std::process::id()));
    std::fs::write(&temporary, contents)?;
    std::fs::rename(&temporary, path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "dev.hviid.Cera";
    const ENTRY: &str = "[Desktop Entry]\nName=Cera\nExec=cera %U\nIcon=dev.hviid.Cera\nTerminal=false\nType=Application\n\n[Desktop Action mail]\nName=Mail\nExec=cera --mail\n";

    fn folders(root: &Path) -> Vec<PathBuf> {
        vec![root.join("home/applications"), root.join("system/applications")]
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn look(key: &str) -> AppIcon {
        AppIcon::parse(key).unwrap()
    }

    #[test]
    fn only_the_icon_line_of_the_entry_changes() {
        let named = with_icon(ENTRY, "/home/me/.local/share/cera/icons/a.svg");
        assert_eq!(named, ENTRY.replace("Icon=dev.hviid.Cera\n", "Icon=/home/me/.local/share/cera/icons/a.svg\n"));
        assert_eq!(with_icon(&named, ID), ENTRY, "back at the release's own look, the entry is as it was");
        let action = format!("{ENTRY}Icon=document-new\n");
        assert!(with_icon(&action, "x").ends_with("Icon=document-new\n"), "an action's icon is its own");
        assert_eq!(with_icon("[Desktop Entry]\nName=Cera\n", "x"), "[Desktop Entry]\nIcon=x\nName=Cera\n");
    }

    #[test]
    fn the_users_own_entry_is_changed_in_place_and_kept() {
        let root = tempfile::tempdir().unwrap();
        let folders = folders(root.path());
        let own = folders[0].join("dev.hviid.Cera.desktop");
        write(&own, ENTRY);
        assert!(name_icon(&folders, ID, "/icons/violet.svg").unwrap());
        assert!(std::fs::read_to_string(&own).unwrap().contains("\nIcon=/icons/violet.svg\n"));
        assert!(!name_icon(&folders, ID, "/icons/violet.svg").unwrap(), "already so");
        assert!(name_icon(&folders, ID, ID).unwrap());
        assert_eq!(std::fs::read_to_string(&own).unwrap(), ENTRY, "back at the release's look, the entry as it installed");
        let left: Vec<_> = std::fs::read_dir(&folders[0]).unwrap().flatten().map(|entry| entry.file_name()).collect();
        assert_eq!(left, ["dev.hviid.Cera.desktop"], "no file of ours left beside it");
    }

    #[test]
    fn over_a_packages_entry_cera_writes_its_own_while_another_look_is_chosen() {
        let root = tempfile::tempdir().unwrap();
        let folders = folders(root.path());
        let own = folders[0].join("dev.hviid.Cera.desktop");
        assert!(!name_icon(&folders, ID, "/icons/violet.svg").unwrap(), "no entry anywhere: nothing");
        write(&folders[1].join("dev.hviid.Cera.desktop"), ENTRY);
        assert!(!name_icon(&folders, ID, ID).unwrap(), "the release's look: the package's as it is");
        assert!(!own.exists());
        assert!(name_icon(&folders, ID, "/icons/violet.svg").unwrap());
        let written = std::fs::read_to_string(&own).unwrap();
        assert!(written.starts_with(WRITTEN) && written.contains("\nIcon=/icons/violet.svg\n") && written.contains("[Desktop Action mail]"));
        assert!(name_icon(&folders, ID, ID).unwrap());
        assert!(!own.exists(), "the release's look again: the package's own shows");
        assert!(name_icon(&folders, ID, "/icons/violet.svg").unwrap());
        std::fs::remove_file(folders[1].join("dev.hviid.Cera.desktop")).unwrap();
        assert!(name_icon(&folders, ID, "/icons/violet.svg").unwrap());
        assert!(!own.exists(), "the package's entry is gone, so ours goes with it");
    }

    #[test]
    fn a_link_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let folders = folders(root.path());
        std::fs::create_dir_all(&folders[0]).unwrap();
        let target = root.path().join("elsewhere.desktop");
        write(&target, ENTRY);
        std::os::unix::fs::symlink(&target, folders[0].join("dev.hviid.Cera.desktop")).unwrap();
        assert!(!name_icon(&folders, ID, "/icons/violet.svg").unwrap());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), ENTRY);
    }

    #[test]
    fn a_look_is_named_by_its_copy_and_the_default_by_the_apps_name() {
        let root = tempfile::tempdir().unwrap();
        let copies = root.path().join("icons");
        let [violet, night] = icons_for(&copies, [(look("tablet"), Wax::Violet), (look("envelope-blue-night"), Wax::Red)]);
        let violet = PathBuf::from(violet.expect("the program carries every drawing"));
        let night = PathBuf::from(night.expect("the program carries every drawing"));
        let (violet_name, night_name) = if DEV {
            ("dev.hviid.Cera.Dev.svg", "dev.hviid.Cera.Dev-envelope-blue-night.svg")
        } else {
            ("dev.hviid.Cera-tablet-violet.svg", "dev.hviid.Cera-envelope-blue-night.svg")
        };
        assert_eq!(violet, copies.join(violet_name));
        assert_eq!(night, copies.join(night_name));
        assert!(std::fs::read_to_string(&violet).unwrap().contains("<svg"));
        let [default, day] = icons_for(&copies, [(look("tablet"), Wax::Red), (look("tablet-night"), Wax::Red)]);
        if DEV {
            assert_eq!(default.map(PathBuf::from), Some(copies.join("dev.hviid.Cera.Dev.svg")), "the Dev build's icon is in no theme");
        } else {
            assert_eq!(default.as_deref(), Some(ID), "the release's own look is in every install's icon theme");
        }
        assert!(day.is_some());
        assert!(!violet.exists() || DEV, "only the copies of the looks chosen stay");
        assert!(!night.exists(), "only the copies of the looks chosen stay");
    }

    #[test]
    fn every_look_is_drawn_and_carried() {
        let mut names = std::collections::HashSet::new();
        for icon in AppIcon::all() {
            for wax in Wax::ALL {
                for dev in [false, true] {
                    let name = icon.icon_name(wax, dev);
                    assert!(drawing(&name).is_some_and(|svg| svg.contains("<svg")), "{name} is not carried");
                    names.insert(name);
                }
            }
        }
        assert_eq!(names.len(), 48, "thirty-two looks of the release and sixteen of the Dev build");
        assert_eq!(DRAWINGS.len(), 48, "and nothing else");
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/icons");
        let drawn = std::fs::read_dir(folder).unwrap().flatten().filter(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            name.starts_with("dev.hviid.Cera") && name.ends_with(".svg") && !name.contains("symbolic") && !name.contains("-tray")
                // The Calendar and Contacts launchers' icons are fixed, not looks of the App Icon choice.
                && !name.starts_with("dev.hviid.Cera.Calendar") && !name.starts_with("dev.hviid.Cera.Contacts")
                // Rounded Tablet is drawn for the maintainer's approval and not yet offered (draw.py, PROPOSED).
                && !name.contains("-tablet-rounded")
        });
        assert_eq!(drawn.count(), 48, "every drawing draw.py makes is carried");
    }

    #[test]
    fn the_dev_builds_names_never_stand_for_the_releases() {
        for icon in AppIcon::all() {
            for wax in Wax::ALL {
                assert!(is_dev_name(&icon.icon_name(wax, true)));
                assert!(!is_dev_name(&icon.icon_name(wax, false)));
            }
        }
    }

    #[test]
    fn the_drawings_are_written_for_the_theme_and_only_where_they_differ() {
        let root = tempfile::tempdir().unwrap();
        let folder = write_drawings(&root.path().join("icons")).unwrap();
        let count = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(count, if DEV { 16 } else { 32 }, "this build's looks alone");
        let first = folder.join(format!("{}.svg", AppIcon::default_for(Platform::Linux, false).icon_name(Wax::Red, DEV)));
        std::fs::write(&first, "changed").unwrap();
        write_drawings(&folder).unwrap();
        assert!(std::fs::read_to_string(&first).unwrap().contains("<svg"), "put right");
    }
}
