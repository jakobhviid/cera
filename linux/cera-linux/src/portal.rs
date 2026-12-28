//! The desktop's portals a Flatpak needs where Cera's own way does not reach out of the sandbox (ARCHITECTURE.md,
//! "Linux", "The Flatpak"): the Background portal's leave to run with no window, with Open at Login's autostart and the
//! status line under Cera in GNOME's Background Apps, and the FileTransfer portal for a file dragged out. Each is
//! `org.freedesktop.portal.Desktop`, which the sandbox reaches with no permission of its own. Outside a sandbox the
//! portal refuses a program with no app ID ("Autostart not supported (no AppId detected)", "Only sandboxed
//! applications can set background status", GNOME 50, xdg-desktop-portal 1.22.2), so the app uses these only in a
//! Flatpak ([`sandboxed`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use futures_util::StreamExt;
use zbus::zvariant::{OwnedValue, Value};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// The longest status line the portal takes, in characters.
pub const STATUS_LONGEST: usize = 96;

/// Whether Cera runs in a Flatpak.
pub fn sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

/// What the Background portal answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leave {
    /// Cera may run with no window open.
    pub background: bool,
    /// Cera starts at login (`cera --background`).
    pub autostart: bool,
}

/// Each request's own token, so two at once do not share an answer.
static TOKENS: AtomicU32 = AtomicU32::new(0);

fn failed(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Asks the Background portal for leave to run with no window, and for autostart at login with `cera --background`
/// or not (the portal writes or removes its entry as asked), and waits for the answer. GNOME's portal answers at once
/// what it was told before; Settings, Apps, Run in Background changes it. `Err` when the portal could not be asked;
/// a refusal is a [`Leave`] with `background` false.
pub async fn request_background(autostart: bool, reason: &str) -> Result<Leave, String> {
    let connection = zbus::Connection::session().await.map_err(failed)?;
    let sender = connection.unique_name().map(|name| name.trim_start_matches(':').replace('.', "_")).ok_or("no bus name")?;
    let token = format!("cera_background_{}", TOKENS.fetch_add(1, Ordering::Relaxed));
    // The request's object path is known before the call, so the answer is awaited from the first moment.
    let request = format!("{PATH}/request/{sender}/{token}");
    let signal = zbus::Proxy::new(&connection, DESKTOP, request.as_str(), "org.freedesktop.portal.Request").await.map_err(failed)?;
    let mut responses = signal.receive_signal("Response").await.map_err(failed)?;
    let command = vec![crate::PROGRAM.to_owned(), crate::autostart::BACKGROUND_FLAG.to_owned()];
    let options: HashMap<&str, Value<'_>> = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("reason", Value::from(reason)),
        ("autostart", Value::from(autostart)),
        ("commandline", Value::from(command)),
        ("dbus-activatable", Value::from(false)),
    ]);
    let portal = zbus::Proxy::new(&connection, DESKTOP, PATH, "org.freedesktop.portal.Background").await.map_err(failed)?;
    let _handle: zbus::zvariant::OwnedObjectPath = portal.call("RequestBackground", &("", options)).await.map_err(failed)?;
    let answer = tokio::time::timeout(std::time::Duration::from_secs(120), responses.next()).await.map_err(|_| "the portal did not answer".to_owned())?;
    let message = answer.ok_or("the portal's answer was lost")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize().map_err(failed)?;
    let granted = |key: &str| results.get(key).and_then(|value| bool::try_from(value).ok()).unwrap_or(false);
    Ok(if code == 0 { Leave { background: granted("background"), autostart: granted("autostart") } } else { Leave { background: false, autostart: false } })
}

/// The line under Cera in GNOME's Background Apps (the portal's `SetStatus`), cut to what the portal takes.
pub async fn set_status(line: &str) -> Result<(), String> {
    let connection = zbus::Connection::session().await.map_err(failed)?;
    let portal = zbus::Proxy::new(&connection, DESKTOP, PATH, "org.freedesktop.portal.Background").await.map_err(failed)?;
    let message = cut(line);
    let options: HashMap<&str, Value<'_>> = HashMap::from([("message", Value::from(message.as_str()))]);
    portal.call::<_, _, ()>("SetStatus", &(options,)).await.map_err(failed)
}

/// `line` cut to [`STATUS_LONGEST`] characters, with an ellipsis where it was cut.
fn cut(line: &str) -> String {
    if line.chars().count() <= STATUS_LONGEST {
        return line.to_owned();
    }
    let kept: String = line.chars().take(STATUS_LONGEST - 1).collect();
    format!("{}…", kept.trim_end())
}

/// The FileTransfer portal's mime type: what a drag out of a sandbox carries in place of paths the receiving app could
/// not read (GTK reads it, and so do Qt's and Electron's file managers).
pub const FILE_TRANSFER: &str = "application/vnd.portal.filetransfer";

/// Hands `paths` to the FileTransfer portal, read-only, and gives the key the receiving app asks the portal for: the
/// files are then put in the document portal for that app alone, once, as GTK does for a drag of a file list in a sandbox.
pub async fn transfer(paths: &[std::path::PathBuf]) -> Result<String, String> {
    use std::os::fd::AsFd;
    let opened = paths.iter().map(std::fs::File::open).collect::<Result<Vec<_>, _>>().map_err(failed)?;
    let connection = zbus::Connection::session().await.map_err(failed)?;
    let portal = zbus::Proxy::new(&connection, DESKTOP, PATH, "org.freedesktop.portal.FileTransfer").await.map_err(failed)?;
    let start: HashMap<&str, Value<'_>> = HashMap::from([("writable", Value::from(false)), ("autostop", Value::from(true))]);
    let key: String = portal.call("StartTransfer", &(start,)).await.map_err(failed)?;
    let files: Vec<_> = opened.iter().map(|file| zbus::zvariant::Fd::from(file.as_fd())).collect();
    let none: HashMap<&str, Value<'_>> = HashMap::new();
    portal.call::<_, _, ()>("AddFiles", &(key.as_str(), files, none)).await.map_err(failed)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_status_line_is_cut_to_what_the_portal_takes() {
        assert_eq!(cut("3 unread · Next: Design review at 14:00"), "3 unread · Next: Design review at 14:00");
        let long = "x".repeat(200);
        let line = cut(&long);
        assert_eq!(line.chars().count(), STATUS_LONGEST);
        assert!(line.ends_with('…'));
        assert_eq!(cut(&"é".repeat(STATUS_LONGEST)).chars().count(), STATUS_LONGEST, "characters, not bytes");
    }
}
