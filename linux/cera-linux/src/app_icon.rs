//! The app icon chosen in Preferences, Appearance (DESIGN.md, "The icon"; ARCHITECTURE.md, "Linux"), one look for the
//! desktop's light style and one for its dark style (each a ground, with one wax and one frame for both), named in the
//! launcher entries GNOME Shell and KDE Plasma show the app by, Mail's and Calendar's and Contacts' (each window is its
//! launcher's app: `cera::dock`), all three following the one look: the dash, the overview, the app grid and the window
//! switcher all draw an entry's `Icon`, and know the window by its app ID. A desktop entry has one `Icon` and none per
//! style, so the look of the style now is named, and named again when the style turns. The release's own look (Ivory,
//! its dot red, in GNOME's frame) is named by each launcher's icon name, which every install puts in the icon theme; any
//! other is the path of a copy of its drawing in the app's data folder, made from the one the program carries, since
//! the Shell reads the entry outside Cera and Cera's own icon folder is not in its theme. Nothing in a Flatpak, which
//! exports its entry and cannot change it. Adapted from Vox Nubis's `vox_linux::app_icon` (the same author's).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use cera_core::app_icon::{AppIcon, Launcher};
use cera_core::commands::Platform;
use cera_core::preferences::Preferences;

use crate::APP_ID;

/// Whether this is the Dev build, a build run from the checkout: its looks are drawn in a wax of its own.
pub const DEV: bool = cfg!(debug_assertions);

/// The drawings of every look for each launcher: `drawings!(launchers [bases] looks [suffixes])` gives each base with
/// each suffix, its name and its drawing (`linux/packaging/icons/<base><suffix>.svg`).
macro_rules! drawings {
    (@each [$($done:tt)*] [] [$($look:literal)*]) => { &[$($done)*] };
    (@each [$($done:tt)*] [$base:literal $($bases:literal)*] [$($look:literal)*]) => {
        drawings!(@each [$($done)* $((concat!($base, $look), include_str!(concat!("../../packaging/icons/", $base, $look, ".svg"))),)*]
            [$($bases)*] [$($look)*])
    };
    (launchers [$($base:literal)*] looks [$($look:literal)*]) => { drawings!(@each [] [$($base)*] [$($look)*]) };
}

/// Every look's drawing for each launcher, Mail's, Calendar's and Contacts', by its icon name
/// (`AppIcon::icon_name_for`), and for the Meet window ([`meet_icon_name`]), carried in the program: the release's ten
/// each. The window finds them in the icon theme
/// (`write_drawings`), the launcher entries by the path of a copy.
pub const RELEASE_DRAWINGS: &[(&str, &str)] = drawings!(
    launchers ["dev.hviid.Cera" "dev.hviid.Cera.Calendar" "dev.hviid.Cera.Contacts" "dev.hviid.Cera.Meet"]
    looks [
        "" "-ivory-violet" "-ink" "-ink-violet" "-red" "-ivory-rounded" "-ivory-violet-rounded" "-ink-rounded"
        "-ink-violet-rounded" "-red-rounded"
    ]
);

/// The Dev build's six each, its dot blue.
pub const DEV_DRAWINGS: &[(&str, &str)] = drawings!(
    launchers ["dev.hviid.Cera.Dev" "dev.hviid.Cera.Dev.Calendar" "dev.hviid.Cera.Dev.Contacts" "dev.hviid.Cera.Dev.Meet"]
    looks ["" "-ink" "-red" "-ivory-rounded" "-ink-rounded" "-red-rounded"]
);

/// This build's drawings: the Dev build's, or the release's.
pub const DRAWINGS: &[(&str, &str)] = if DEV { DEV_DRAWINGS } else { RELEASE_DRAWINGS };

/// The drawing of the icon named `name`.
pub fn drawing(name: &str) -> Option<&'static str> {
    RELEASE_DRAWINGS.iter().chain(DEV_DRAWINGS).find(|(known, _)| *known == name).map(|(_, svg)| *svg)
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
pub fn chosen(preferences: &Preferences, dark: bool) -> AppIcon {
    if offered() { preferences.app_icon(Platform::Linux, dark) } else { AppIcon::default_for(Platform::Linux) }
}

/// The icon theme's name of Mail's look chosen for a style, in this build.
pub fn icon_name(preferences: &Preferences, dark: bool) -> String {
    icon_name_for(preferences, Launcher::Mail, dark)
}

/// The icon theme's name of a launcher's look chosen for a style, in this build: Calendar's and Contacts' windows show
/// their launcher's.
pub fn icon_name_for(preferences: &Preferences, launcher: Launcher, dark: bool) -> String {
    chosen(preferences, dark).icon_name_for(launcher, DEV)
}

/// The icon theme's name of the Meet window's look chosen for a style, in this build: Mail's look, drawn as Meet's
/// tiles (DESIGN.md, "The icon"). The Meet window has no launcher of its own, so only the window shows it.
pub fn meet_icon_name(preferences: &Preferences, dark: bool) -> String {
    meet_name(&icon_name(preferences, dark), DEV)
}

/// Mail's icon name made Meet's: the build's base with `.Meet` after it, then the look.
fn meet_name(mail: &str, dev: bool) -> String {
    let base = if dev { crate::ICON_DEV } else { crate::ICON };
    let look = mail.strip_prefix(base).unwrap_or_default();
    format!("{base}.Meet{look}")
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
        let path = folder.join(format!("{name}.svg"));
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) {
            std::fs::write(&path, svg)?;
        }
    }
    Ok(folder.to_path_buf())
}

/// The user's folder of launcher entries, then the system's (`$XDG_DATA_DIRS`), the first holding the entry winning.
fn application_folders() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|value| !value.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    crate::paths::applications_folder()
        .into_iter()
        .chain(system.split(':').filter(|folder| !folder.is_empty()).map(|folder| Path::new(folder).join("applications")))
        .collect()
}

/// Names the look chosen for the desktop's style ([`dark_style`]) in the launcher entries, Mail's (the app's own),
/// Calendar's and Contacts', all three at once, with a copy of the drawings of both styles' looks kept where they are
/// not the install's own. Nothing in a Flatpak. Off the window's thread: it reads and writes files.
pub fn apply(preferences: &Preferences) {
    if !offered() {
        return;
    }
    let Some(paths) = crate::paths::paths() else { return };
    // One at a time, each with the choice and the style as they are once it runs: a choice changed, or the style
    // turned, while another writes the same files leaves the entries as the last says.
    static APPLYING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _applying = APPLYING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let chosen = [chosen(preferences, false), chosen(preferences, true)];
    let style = usize::from(dark_style());
    let icons = icons_for(&paths.data.join("icons"), chosen).map(|[light, dark]| [light, dark][style].clone());
    let folders = application_folders();
    for (launcher, error) in name_launchers(&folders, APP_ID, icons) {
        eprintln!("cera: could not give the {launcher:?} launcher entry the app icon {}: {error}", chosen[style].key());
    }
    // An entry of the user's folder shadows the installed one, and GIO finds the apps for a scheme or a type (mailto:,
    // webcal:, proton-meet:) in a folder's `mimeinfo.cache`, which this folder has not: so it lists none.
    if let Some(own) = folders.first()
        && let Err(error) = refresh_mime_cache(own)
    {
        eprintln!("cera: could not refresh the mime cache of {}: {error}", own.display());
    }
}

/// What GIO reads of a folder of launcher entries to list the apps for a type or a scheme, `mimeinfo.cache`, made again
/// as `update-desktop-database` makes it: each `MimeType` of each entry of the folder (its folders' after their name
/// and a dash), the entries for it in a line. The folder's cache is made where the folder holds an entry Cera wrote, or
/// had a cache already (Cera's entry may have gone from it); a folder with neither is left as it is. Whether the file
/// was written.
pub fn refresh_mime_cache(folder: &Path) -> std::io::Result<bool> {
    let cache = folder.join("mimeinfo.cache");
    let mut types: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    let mut ours = false;
    fn walk(folder: &Path, prefix: &str, types: &mut std::collections::BTreeMap<String, Vec<String>>, ours: &mut bool) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if path.is_dir() {
                walk(&path, &format!("{prefix}{name}-"), types, ours);
            } else if name.ends_with(".desktop")
                && !name.starts_with('.')
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                *ours |= text.starts_with(WRITTEN);
                let mut in_entry = false;
                for line in text.lines() {
                    if line.starts_with('[') {
                        in_entry = line.trim() == "[Desktop Entry]";
                    } else if in_entry && let Some(value) = line.strip_prefix("MimeType=") {
                        for each in value.split(';').filter(|each| !each.is_empty()) {
                            let entries = types.entry(each.to_owned()).or_default();
                            let id = format!("{prefix}{name}");
                            if !entries.contains(&id) {
                                entries.push(id);
                            }
                        }
                    }
                }
            }
        }
    }
    walk(folder, "", &mut types, &mut ours);
    if !ours && !cache.exists() {
        return Ok(false);
    }
    if types.is_empty() {
        return match std::fs::remove_file(&cache) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        };
    }
    let mut text = String::from("[MIME Cache]\n");
    for (each, ids) in &types {
        text.push_str(&format!("{each}={};\n", ids.join(";")));
    }
    replace_if_changed(&cache, text.as_bytes())
}

/// Names each launcher's icon of `icons` (Mail's, Calendar's, Contacts') in its entry, `<app_id>.desktop`,
/// `<app_id>.Calendar.desktop` and `<app_id>.Contacts.desktop`; a launcher with none is left as it is. The errors,
/// each with its launcher.
fn name_launchers(folders: &[PathBuf], app_id: &str, icons: [Option<String>; 3]) -> Vec<(Launcher, std::io::Error)> {
    Launcher::ALL
        .into_iter()
        .zip(icons)
        .filter_map(|(launcher, icon)| {
            let icon = icon?;
            name_icon(folders, &format!("{app_id}{}", launcher.suffix()), &icon).err().map(|error| (launcher, error))
        })
        .collect()
}

/// What each launcher's entry's `Icon` says for each of `chosen`, the light style's and the dark style's: the
/// launcher's ID for the release's own look, which every install puts in the icon theme; for any other, the path of a
/// copy of its drawing in `copies`, as an install's own folder may be one version's (Homebrew's Caskroom) and the Shell
/// does not search Cera's icon folder. The copies of both stay, so a change of style needs only the `Icon` lines; any
/// other copy goes. None for a look the program lacks a drawing of, which leaves the entry as it is.
fn icons_for(copies: &Path, chosen: [AppIcon; 2]) -> [[Option<String>; 2]; 3] {
    let wanted: Vec<String> =
        Launcher::ALL.into_iter().flat_map(|launcher| chosen.map(|icon| icon.icon_name_for(launcher, DEV))).collect();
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
    Launcher::ALL.map(|launcher| chosen.map(|icon| copy_of(copies, icon, launcher)))
}

/// What a launcher's entry names for a look: its name where the install's icon theme has it, or the path of a copy of
/// its drawing in `copies`, made where it differs.
fn copy_of(copies: &Path, icon: AppIcon, launcher: Launcher) -> Option<String> {
    let name = icon.icon_name_for(launcher, DEV);
    if icon.in_the_theme(DEV) {
        return Some(name);
    }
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
    use cera_core::app_icon::{Frame, Ground, Wax};

    const ID: &str = "dev.hviid.Cera";
    const ENTRY: &str = "[Desktop Entry]\nName=Cera\nExec=cera %U\nIcon=dev.hviid.Cera\nTerminal=false\nType=Application\n\n[Desktop Action mail]\nName=Mail\nExec=cera --mail\n";

    fn folders(root: &Path) -> Vec<PathBuf> {
        vec![root.join("home/applications"), root.join("system/applications")]
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn look(ground: Ground, wax: Wax, frame: Frame) -> AppIcon {
        AppIcon { ground, wax, frame }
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

    /// GIO lists the apps for a scheme from the folder's `mimeinfo.cache`: the entry Cera writes over the package's
    /// is in it, and it goes from it with the entry.
    #[test]
    fn the_folder_of_an_entry_cera_wrote_has_a_mime_cache_that_names_it() {
        let root = tempfile::tempdir().unwrap();
        let folders = folders(root.path());
        let cache = folders[0].join("mimeinfo.cache");
        let entry = ENTRY.replace("Terminal=false\n", "Terminal=false\nMimeType=x-scheme-handler/mailto;text/calendar;\n");
        assert!(!refresh_mime_cache(&folders[0]).unwrap() && !cache.exists(), "no folder, and no entry of ours: nothing");
        write(&folders[1].join("dev.hviid.Cera.desktop"), &entry);
        assert!(name_icon(&folders, ID, "/icons/violet.svg").unwrap());
        write(&folders[0].join("other.desktop"), "[Desktop Entry]\nName=Other\nMimeType=text/calendar;\n");
        assert!(refresh_mime_cache(&folders[0]).unwrap());
        assert_eq!(std::fs::read_to_string(&cache).unwrap(), "[MIME Cache]\ntext/calendar=dev.hviid.Cera.desktop;other.desktop;\nx-scheme-handler/mailto=dev.hviid.Cera.desktop;\n");
        assert!(!refresh_mime_cache(&folders[0]).unwrap(), "as it is: not written again");
        assert!(name_icon(&folders, ID, ID).unwrap(), "the release's look: our entry goes");
        assert!(refresh_mime_cache(&folders[0]).unwrap());
        assert_eq!(std::fs::read_to_string(&cache).unwrap(), "[MIME Cache]\ntext/calendar=other.desktop;\n");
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
        let [[violet, night], [calendar, _], _] =
            icons_for(&copies, [look(Ground::Ivory, Wax::Violet, Frame::Object), look(Ground::Ink, Wax::Red, Frame::Rounded)]);
        let violet = PathBuf::from(violet.expect("the program carries every drawing"));
        let night = PathBuf::from(night.expect("the program carries every drawing"));
        let calendar = PathBuf::from(calendar.expect("the program carries every drawing"));
        let (violet_name, night_name, calendar_name) = if DEV {
            ("dev.hviid.Cera.Dev.svg", "dev.hviid.Cera.Dev-ink-rounded.svg", "dev.hviid.Cera.Dev.Calendar.svg")
        } else {
            ("dev.hviid.Cera-ivory-violet.svg", "dev.hviid.Cera-ink-rounded.svg", "dev.hviid.Cera.Calendar-ivory-violet.svg")
        };
        assert_eq!(violet, copies.join(violet_name));
        assert_eq!(night, copies.join(night_name));
        assert_eq!(calendar, copies.join(calendar_name), "Calendar's launcher follows the same look");
        assert!(std::fs::read_to_string(&violet).unwrap().contains("<svg"));
        assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 6, "both styles' looks for each of the three launchers");
        let [[default, day], [calendar_default, _], [contacts_default, _]] =
            icons_for(&copies, [look(Ground::Ivory, Wax::Red, Frame::Object), look(Ground::Red, Wax::Violet, Frame::Object)]);
        if DEV {
            assert_eq!(default.map(PathBuf::from), Some(copies.join("dev.hviid.Cera.Dev.svg")), "the Dev build's icon is in no theme");
        } else {
            assert_eq!(default.as_deref(), Some(ID), "the release's own look is in every install's icon theme");
            assert_eq!(calendar_default.as_deref(), Some("dev.hviid.Cera.Calendar"), "and each launcher's own");
            assert_eq!(contacts_default.as_deref(), Some("dev.hviid.Cera.Contacts"));
        }
        assert!(day.is_some());
        assert!(!violet.exists() || DEV, "only the copies of the looks chosen stay");
        assert!(!night.exists(), "only the copies of the looks chosen stay");
    }

    #[test]
    fn a_choice_writes_the_three_launchers_entries() {
        let root = tempfile::tempdir().unwrap();
        let folders = folders(root.path());
        for suffix in ["", ".Calendar", ".Contacts"] {
            write(&folders[1].join(format!("{ID}{suffix}.desktop")), &ENTRY.replace("Icon=dev.hviid.Cera\n", &format!("Icon={ID}{suffix}\n")));
        }
        let icons = ["", ".Calendar", ".Contacts"].map(|suffix| Some(format!("/icons/{ID}{suffix}-ink-violet-rounded.svg")));
        assert!(name_launchers(&folders, ID, icons).is_empty());
        for suffix in ["", ".Calendar", ".Contacts"] {
            let written = std::fs::read_to_string(folders[0].join(format!("{ID}{suffix}.desktop"))).unwrap();
            assert!(written.starts_with(WRITTEN), "{suffix}");
            assert!(written.contains(&format!("\nIcon=/icons/{ID}{suffix}-ink-violet-rounded.svg\n")), "{suffix}: {written}");
        }
        let defaults = ["", ".Calendar", ".Contacts"].map(|suffix| Some(format!("{ID}{suffix}")));
        assert!(name_launchers(&folders, ID, defaults).is_empty());
        assert_eq!(std::fs::read_dir(&folders[0]).unwrap().count(), 0, "the release's own look: the packages' entries show");
        let one = [None, Some("/icons/calendar.svg".to_owned()), None];
        assert!(name_launchers(&folders, ID, one).is_empty());
        let left: Vec<_> = std::fs::read_dir(&folders[0]).unwrap().flatten().map(|entry| entry.file_name()).collect();
        assert_eq!(left, ["dev.hviid.Cera.Calendar.desktop"], "a launcher with no icon is left as it is");
    }

    #[test]
    fn every_look_is_drawn_and_carried() {
        let mut names = std::collections::HashSet::new();
        for ground in Ground::ALL {
            for wax in Wax::ALL {
                for frame in Frame::ALL {
                    for dev in [false, true] {
                        for launcher in Launcher::ALL {
                            let name = look(ground, wax, frame).icon_name_for(launcher, dev);
                            assert!(drawing(&name).is_some_and(|svg| svg.contains("<svg")), "{name} is not carried");
                            names.insert(name);
                        }
                        let meet = meet_name(&look(ground, wax, frame).icon_name_for(Launcher::Mail, dev), dev);
                        assert!(drawing(&meet).is_some_and(|svg| svg.contains("<svg")), "{meet} is not carried");
                        names.insert(meet);
                    }
                }
            }
        }
        assert_eq!(names.len(), 4 * (10 + 6), "ten looks of the release and six of the Dev build, for each launcher and Meet");
        assert_eq!(RELEASE_DRAWINGS.len() + DEV_DRAWINGS.len(), names.len(), "and nothing else");
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/icons");
        let drawn = std::fs::read_dir(folder).unwrap().flatten().filter(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            name.starts_with("dev.hviid.Cera") && name.ends_with(".svg") && !name.contains("symbolic") && !name.contains("-tray")
        });
        assert_eq!(drawn.count(), names.len(), "every drawing draw.py makes is carried");
    }

    #[test]
    fn the_dev_builds_names_never_stand_for_the_releases() {
        assert!(DEV_DRAWINGS.iter().all(|(name, _)| name.starts_with(crate::ICON_DEV)));
        assert!(RELEASE_DRAWINGS.iter().all(|(name, _)| !name.starts_with(crate::ICON_DEV)));
    }

    #[test]
    fn the_drawings_are_written_for_the_theme_and_only_where_they_differ() {
        let root = tempfile::tempdir().unwrap();
        let folder = write_drawings(&root.path().join("icons")).unwrap();
        let count = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(count, if DEV { 4 * 6 } else { 4 * 10 }, "this build's looks alone, for each launcher and Meet");
        let first = folder.join(format!("{}.svg", AppIcon::default_for(Platform::Linux).icon_name(DEV)));
        std::fs::write(&first, "changed").unwrap();
        write_drawings(&folder).unwrap();
        assert!(std::fs::read_to_string(&first).unwrap().contains("<svg"), "put right");
    }
}
