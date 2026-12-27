//! Open at Login on GNOME and KDE Plasma (DESIGN.md, "The tray and the menu bar item"; Preferences, General): Cera is
//! put among the programs a login starts, to run with no window (`cera --background`).
//!
//! **Outside a sandbox** that is an XDG autostart entry, `$XDG_CONFIG_HOME/autostart/<app id>.desktop`, which GNOME's
//! session and Plasma's both read. **In a Flatpak** it is the Background portal's `RequestBackground` with `autostart`,
//! since the app cannot write the host's autostart folder and the portal does it with the person's say: the portal
//! refuses a program outside a sandbox ("Autostart not supported (no AppId detected)", checked on GNOME 50 with
//! xdg-desktop-portal 1.22.2), which is why both exist. Flatpak impact: the portal needs no `--talk-name` of its own
//! (`org.freedesktop.portal.Desktop` is reachable from the sandbox), and the command it is given is the Flatpak's own
//! (`cera --background`, which the portal runs as `flatpak run dev.hviid.Cera --background`).

use std::path::{Path, PathBuf};

use zbus::zvariant::{OwnedValue, Value};

/// The flag a login start passes: no window, the tray and notifications only, if Run in Background is on.
pub const BACKGROUND_FLAG: &str = "--background";

/// The autostart folder: `$XDG_CONFIG_HOME/autostart`, or `~/.config/autostart`.
pub fn folder() -> Option<PathBuf> {
    folder_in(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from), std::env::var_os("HOME").map(PathBuf::from))
}

fn folder_in(config: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = config.filter(|path| path.is_absolute()).or_else(|| home.map(|home| home.join(".config")))?;
    Some(base.join("autostart"))
}

/// The entry's file in `folder`: the app's ID, as the portal names its own.
pub fn entry_in(folder: &Path) -> PathBuf {
    folder.join(format!("{}.desktop", crate::APP_ID))
}

/// A word of an `Exec` line, quoted as the Desktop Entry Specification asks when it holds a space or a reserved
/// character (inside quotes a backslash, a quote, a backtick and a dollar sign are each escaped).
fn quoted(word: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";
    if !word.chars().any(|character| RESERVED.contains(character)) {
        return word.to_owned();
    }
    let mut out = String::from("\"");
    for character in word.chars() {
        if matches!(character, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(character);
    }
    out.push('"');
    out
}

/// The entry's text for the program at `program`.
pub fn entry(program: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Cera\nComment=Opens Cera at login, with no window (Preferences, General: Open at Login)\nExec={} {BACKGROUND_FLAG}\nIcon={}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        quoted(&program.to_string_lossy()),
        crate::ICON,
    )
}

/// Puts the entry for `program` in `folder`, or takes it away: only written where it differs, so a login's start is
/// the only thing that ever reads it.
pub fn set_in(folder: &Path, program: &Path, on: bool) -> std::io::Result<()> {
    let file = entry_in(folder);
    if !on {
        return match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    let text = entry(program);
    if std::fs::read_to_string(&file).ok().as_deref() == Some(&text) {
        return Ok(());
    }
    std::fs::create_dir_all(folder)?;
    std::fs::write(&file, text)
}

/// What a login should run for the program at `exe`: the release's launcher, `bin/cera` beside `libexec/cera`, which
/// checks the system's libraries first and says why when it cannot run (`cera-launcher.sh`); else the program itself.
pub fn start_of(exe: &Path) -> PathBuf {
    exe.parent()
        .filter(|folder| folder.file_name().is_some_and(|name| name == "libexec"))
        .and_then(Path::parent)
        .map(|prefix| prefix.join("bin").join("cera"))
        .filter(|launcher| launcher.exists())
        .unwrap_or_else(|| exe.to_path_buf())
}

/// Puts Cera among the programs a login starts, or takes it away, outside a sandbox: the entry in the autostart folder,
/// for the program that is running.
pub fn set(on: bool) -> std::io::Result<()> {
    let folder = folder().ok_or_else(|| std::io::Error::other("no home folder"))?;
    set_in(&folder, &start_of(&std::env::current_exe()?), on)
}

/// Whether the entry is there.
pub fn is_set() -> bool {
    folder().is_some_and(|folder| entry_in(&folder).exists())
}

/// What the portal said to a `RequestBackground`.
#[derive(Debug, PartialEq, Eq)]
pub enum Portal {
    /// Allowed: the portal made the entry (or removed it).
    Done,
    /// The person said no in the portal's dialog, or the portal refused (a program outside a sandbox).
    Refused(String),
}

/// Asks the Background portal for autostart with `command`, or to take it away, and waits for its answer: the one way
/// in a Flatpak. Without a sandbox the portal refuses (`Portal::Refused`), so the caller uses [`set`] there.
pub async fn request_portal(on: bool, command: Vec<String>) -> Result<Portal, String> {
    use futures_util::StreamExt;
    let connection = zbus::Connection::session().await.map_err(|error| error.to_string())?;
    let sender = connection.unique_name().map(|name| name.trim_start_matches(':').replace('.', "_")).ok_or("no bus name")?;
    let token = "cera_login";
    // The request's object path is known before the call, so the answer is awaited from the first moment.
    let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let signal = zbus::Proxy::new(&connection, "org.freedesktop.portal.Desktop", request.as_str(), "org.freedesktop.portal.Request")
        .await
        .map_err(|error| error.to_string())?;
    let mut responses = signal.receive_signal("Response").await.map_err(|error| error.to_string())?;
    let options: std::collections::HashMap<&str, Value<'_>> = std::collections::HashMap::from([
        ("handle_token", Value::from(token)),
        ("reason", Value::from("Cera opens at login to keep checking your mail and calendar")),
        ("autostart", Value::from(on)),
        ("commandline", Value::from(command)),
        ("dbus-activatable", Value::from(false)),
    ]);
    let portal = zbus::Proxy::new(&connection, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Background")
        .await
        .map_err(|error| error.to_string())?;
    let _handle: zbus::zvariant::OwnedObjectPath = match portal.call("RequestBackground", &("", options)).await {
        Ok(handle) => handle,
        Err(error) => return Ok(Portal::Refused(error.to_string())),
    };
    let answer = tokio::time::timeout(std::time::Duration::from_secs(120), responses.next()).await.map_err(|_| "the portal did not answer".to_owned())?;
    let message = answer.ok_or("the portal's answer was lost")?;
    let (code, results): (u32, std::collections::HashMap<String, OwnedValue>) = message.body().deserialize().map_err(|error| error.to_string())?;
    if code != 0 {
        return Ok(Portal::Refused("the request was declined".into()));
    }
    let granted = results.get("autostart").and_then(|value| bool::try_from(value).ok()).unwrap_or(false);
    Ok(if granted == on { Portal::Done } else { Portal::Refused("the portal did not set autostart".into()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_xdgs_or_the_homes() {
        assert_eq!(folder_in(Some("/c".into()), Some("/h".into())), Some("/c/autostart".into()));
        assert_eq!(folder_in(None, Some("/h".into())), Some("/h/.config/autostart".into()));
        assert_eq!(folder_in(Some("relative".into()), Some("/h".into())), Some("/h/.config/autostart".into()), "a relative XDG path is no path");
        assert_eq!(folder_in(None, None), None);
    }

    #[test]
    fn the_entry_runs_the_program_with_no_window_and_hides_from_the_menu() {
        let text = entry(Path::new("/opt/cera/cera"));
        assert!(text.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(text.contains("\nExec=/opt/cera/cera --background\n"), "{text}");
        assert!(text.contains("\nNoDisplay=true\n") && text.contains("\nX-GNOME-Autostart-enabled=true\n"));
    }

    #[test]
    fn a_path_with_a_space_is_quoted_as_the_specification_asks() {
        assert!(entry(Path::new("/home/jane doe/cera")).contains("\nExec=\"/home/jane doe/cera\" --background\n"));
        assert_eq!(quoted("/a/b$c"), "\"/a/b\\$c\"");
        assert_eq!(quoted("/plain/path"), "/plain/path");
    }

    #[test]
    fn a_release_starts_through_its_launcher() {
        let prefix = tempfile::tempdir().expect("a folder");
        let (bin, libexec) = (prefix.path().join("bin"), prefix.path().join("libexec"));
        std::fs::create_dir_all(&bin).and_then(|()| std::fs::create_dir_all(&libexec)).expect("folders");
        let window = libexec.join("cera");
        assert_eq!(start_of(&window), window, "no launcher beside it: the program itself");
        std::fs::write(bin.join("cera"), "#!/bin/sh\n").expect("a launcher");
        assert_eq!(start_of(&window), bin.join("cera"), "the launcher, which checks the libraries");
        assert_eq!(start_of(Path::new("/opt/cera/cera")), Path::new("/opt/cera/cera"), "a program on its own");
    }

    #[test]
    fn it_puts_the_entry_there_and_takes_it_away_again() {
        let home = tempfile::tempdir().expect("a folder");
        let folder = home.path().join("autostart");
        let program = Path::new("/opt/cera/cera");
        set_in(&folder, program, false).expect("taking away what is not there is fine");
        assert!(!entry_in(&folder).exists());
        set_in(&folder, program, true).expect("put");
        let file = entry_in(&folder);
        assert!(file.ends_with(format!("{}.desktop", crate::APP_ID)));
        assert_eq!(std::fs::read_to_string(&file).expect("the entry"), entry(program));
        // The program moved (an update): the entry follows at the next start; one already right is not written again.
        let before = std::fs::metadata(&file).and_then(|meta| meta.modified()).expect("a time");
        set_in(&folder, program, true).expect("again");
        assert_eq!(std::fs::metadata(&file).and_then(|meta| meta.modified()).expect("a time"), before, "left alone");
        set_in(&folder, Path::new("/usr/bin/cera"), true).expect("moved");
        assert!(std::fs::read_to_string(&file).expect("the entry").contains("Exec=/usr/bin/cera --background"));
        set_in(&folder, program, false).expect("off");
        assert!(!file.exists());
    }
}
