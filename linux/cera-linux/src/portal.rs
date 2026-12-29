//! The desktop's portals a Flatpak needs where Cera's own way does not reach out of the sandbox (ARCHITECTURE.md,
//! "Linux", "The Flatpak"): the Background portal's leave to run with no window, with Open at Login's autostart and the
//! status line under Cera in GNOME's Background Apps, the FileTransfer portal for a file dragged out, and the Global
//! Shortcuts portal for the keys of Shortcuts Outside Cera ([`GlobalShortcuts`]). Each is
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

// The Global Shortcuts portal --------------------------------------------------------------------------------------

const GLOBAL_SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";

/// How long a request may wait for its answer: a bind waits on the person, in the desktop's own dialog.
const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(600);

/// What the Global Shortcuts portal tells of a session: a key pressed, or the shortcuts changed in the desktop's own
/// settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutEvent {
    /// The shortcut `id` was pressed at `at` (the desktop's timestamp);
    /// `token` is the activation token that lets the window it opens take the focus on Wayland, where the desktop
    /// gives one.
    Activated { id: String, at: u64, token: Option<String> },
    /// The shortcuts as they are now.
    Changed(Vec<Bound>),
}

pub use cera_core::outside_shortcuts::Bound;

/// One session of the desktop's Global Shortcuts portal (`org.freedesktop.portal.GlobalShortcuts`, KDE Plasma since
/// 5.27, GNOME since 48): its keys reach Cera while it is open. Where a session binds once (GNOME 50 refuses a second
/// bind), a new bind is a new session ([`GlobalShortcuts::open`] again), asked for every action bound.
/// Outside a sandbox the connection first tells the portal Cera's app ID (`org.freedesktop.host.portal.Registry`,
/// xdg-desktop-portal 1.19 and newer), since a host program has none the portal can read and it is the key the
/// desktop keeps the shortcuts under; in the Flatpak the portal knows it already.
pub struct GlobalShortcuts {
    connection: zbus::Connection,
    session: zbus::zvariant::OwnedObjectPath,
    version: u32,
}

impl GlobalShortcuts {
    /// Opens a session, for `app_id` outside a sandbox. `Err` where the desktop has no such portal.
    pub async fn open(app_id: &str) -> Result<Self, String> {
        let connection = zbus::Connection::session().await.map_err(failed)?;
        if !sandboxed() {
            // Refused by an older portal, or for a connection known already: the portal then reads what it can.
            let registry = zbus::Proxy::new(&connection, DESKTOP, PATH, "org.freedesktop.host.portal.Registry").await.map_err(failed)?;
            let none: HashMap<&str, Value<'_>> = HashMap::new();
            if let Err(error) = registry.call::<_, _, ()>("Register", &(app_id, none)).await {
                tracing::debug!("the portal's registry did not take Cera's app ID: {error}");
            }
        }
        let portal = zbus::Proxy::new(&connection, DESKTOP, PATH, GLOBAL_SHORTCUTS).await.map_err(failed)?;
        // A portal without the interface has no version: missing.
        let version: u32 = portal.get_property("version").await.map_err(|error| format!("the desktop has no Global Shortcuts portal: {error}"))?;
        let number = TOKENS.fetch_add(1, Ordering::Relaxed);
        let session_token = format!("cera_shortcuts_{}_{number}", std::process::id());
        let results = request(&connection, "CreateSession", |token| {
            let options: HashMap<&str, Value<'_>> =
                HashMap::from([("handle_token", Value::from(token.to_owned())), ("session_handle_token", Value::from(session_token.clone()))]);
            async move { portal.call_method("CreateSession", &(options,)).await }
        })
        .await?;
        let session = results
            .get("session_handle")
            .and_then(|value| match &**value {
                Value::Str(path) => Some(path.to_string()),
                Value::ObjectPath(path) => Some(path.to_string()),
                _ => None,
            })
            .ok_or("the portal gave no session")?;
        let session = zbus::zvariant::OwnedObjectPath::try_from(session).map_err(failed)?;
        Ok(GlobalShortcuts { connection, session, version })
    }

    /// The portal's version: ConfigureShortcuts came with 2.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The shortcuts bound: this session's once it has bound, else those an earlier session of Cera's bound, with the
    /// keys as the desktop describes them.
    pub async fn list(&self) -> Result<Vec<Bound>, String> {
        let portal = self.portal().await?;
        let results = request(&self.connection, "ListShortcuts", |token| {
            let options: HashMap<&str, Value<'_>> = HashMap::from([("handle_token", Value::from(token.to_owned()))]);
            let session = &self.session;
            async move { portal.call_method("ListShortcuts", &(session, options)).await }
        })
        .await?;
        Ok(results.get("shortcuts").map(|value| shortcuts_of(value)).unwrap_or_default())
    }

    /// Binds `shortcuts` (id, description, the suggested key in the XDG shortcuts form) in this session, once: the
    /// desktop shows its own dialog where it asks, and the answer is the shortcuts it bound. `parent_window` is the
    /// window the dialog is for, in the portal's form, or empty.
    pub async fn bind(&self, shortcuts: &[(&str, &str, Option<&str>)], parent_window: &str) -> Result<Vec<Bound>, String> {
        let portal = self.portal().await?;
        let asked: Vec<(String, HashMap<String, Value<'_>>)> = shortcuts
            .iter()
            .map(|(id, description, preferred)| {
                let mut properties = HashMap::from([("description".to_owned(), Value::from((*description).to_owned()))]);
                if let Some(preferred) = preferred {
                    properties.insert("preferred_trigger".to_owned(), Value::from((*preferred).to_owned()));
                }
                ((*id).to_owned(), properties)
            })
            .collect();
        let results = request(&self.connection, "BindShortcuts", |token| {
            let options: HashMap<&str, Value<'_>> = HashMap::from([("handle_token", Value::from(token.to_owned()))]);
            let (session, asked) = (&self.session, &asked);
            async move { portal.call_method("BindShortcuts", &(session, asked, parent_window, options)).await }
        })
        .await?;
        Ok(results.get("shortcuts").map(|value| shortcuts_of(value)).unwrap_or_default())
    }

    /// Opens the desktop's own settings of this session's shortcuts (portal version 2), with `token` to give it the
    /// focus. The changes come as [`ShortcutEvent::Changed`].
    pub async fn configure(&self, parent_window: &str, token: Option<&str>) -> Result<(), String> {
        let portal = self.portal().await?;
        let mut options: HashMap<&str, Value<'_>> = HashMap::new();
        if let Some(token) = token {
            options.insert("activation_token", Value::from(token.to_owned()));
        }
        portal.call::<_, _, ()>("ConfigureShortcuts", &(&self.session, parent_window, options)).await.map_err(failed)
    }

    /// This session's keys pressed and its shortcuts changed, as they come, until the session closes.
    pub async fn events(&self) -> Result<impl futures_util::Stream<Item = ShortcutEvent> + use<>, String> {
        let portal = self.portal().await?;
        let session = self.session.clone();
        let activated = portal.receive_signal("Activated").await.map_err(failed)?;
        let changed = portal.receive_signal("ShortcutsChanged").await.map_err(failed)?;
        let mine = session.clone();
        let activated = activated.filter_map(move |message| {
            let parsed = message.body().deserialize::<(zbus::zvariant::OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>().ok();
            let event = parsed.filter(|(at, ..)| *at == mine).map(|(_, id, at, options)| {
                let token = options.get("activation_token").and_then(|value| String::try_from(value.clone()).ok()).filter(|token| !token.is_empty());
                ShortcutEvent::Activated { id, at, token }
            });
            async move { event }
        });
        let changed = changed.filter_map(move |message| {
            let body = message.body();
            let parsed: Option<(zbus::zvariant::OwnedObjectPath, OwnedValue)> = body.deserialize::<(zbus::zvariant::OwnedObjectPath, Value<'_>)>().ok().and_then(|(at, value)| Some((at, value.try_to_owned().ok()?)));
            let event = parsed.filter(|(at, _)| *at == session).map(|(_, value)| ShortcutEvent::Changed(shortcuts_of(&value)));
            async move { event }
        });
        Ok(futures_util::stream::select(activated, changed))
    }

    /// Closes the session: its keys no longer reach Cera through it.
    pub async fn close(&self) {
        if let Ok(session) = zbus::Proxy::new(&self.connection, DESKTOP, self.session.as_str(), "org.freedesktop.portal.Session").await {
            let _ = session.call::<_, _, ()>("Close", &()).await;
        }
    }

    async fn portal(&self) -> Result<zbus::Proxy<'static>, String> {
        zbus::Proxy::new(&self.connection, DESKTOP, PATH, GLOBAL_SHORTCUTS).await.map_err(failed)
    }
}

/// Makes one of a portal's requests (`call`, given the handle token) and waits for its answer: the results, or why
/// there are none (the person cancelled, the desktop refused).
async fn request<F, R>(connection: &zbus::Connection, what: &str, call: F) -> Result<HashMap<String, OwnedValue>, String>
where
    F: FnOnce(&str) -> R,
    R: std::future::Future<Output = zbus::Result<zbus::Message>>,
{
    let sender = connection.unique_name().map(|name| name.trim_start_matches(':').replace('.', "_")).ok_or("no bus name")?;
    let token = format!("cera_{}_{}", what.to_lowercase(), TOKENS.fetch_add(1, Ordering::Relaxed));
    // The request's object path is known before the call, so the answer is awaited from the first moment.
    let path = format!("{PATH}/request/{sender}/{token}");
    let signal = zbus::Proxy::new(connection, DESKTOP, path.as_str(), "org.freedesktop.portal.Request").await.map_err(failed)?;
    let mut responses = signal.receive_signal("Response").await.map_err(failed)?;
    call(&token).await.map_err(|error| format!("{what}: {error}"))?;
    let answer = tokio::time::timeout(ANSWER_WITHIN, responses.next()).await.map_err(|_| format!("{what}: the portal did not answer"))?;
    let message = answer.ok_or("the portal's answer was lost")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize().map_err(failed)?;
    match code {
        0 => Ok(results),
        1 => Err(format!("{what}: cancelled")),
        _ => Err(format!("{what}: refused by the desktop")),
    }
}

/// The shortcuts in a portal's `a(sa{sv})`: each id with its `trigger_description`.
fn shortcuts_of(value: &Value<'_>) -> Vec<Bound> {
    let value = match value {
        Value::Value(inner) => inner,
        value => value,
    };
    let Value::Array(array) = value else { return Vec::new() };
    array
        .inner()
        .iter()
        .filter_map(|item| {
            let Value::Structure(shortcut) = item else { return None };
            let (Some(Value::Str(id)), properties) = (shortcut.fields().first(), shortcut.fields().get(1)) else { return None };
            let trigger = match properties {
                Some(Value::Dict(properties)) => properties.iter().find_map(|(key, value)| match (key, value) {
                    (Value::Str(key), Value::Value(value)) if key.as_str() == "trigger_description" => match &**value {
                        Value::Str(trigger) => Some(trigger.to_string()),
                        _ => None,
                    },
                    (Value::Str(key), Value::Str(trigger)) if key.as_str() == "trigger_description" => Some(trigger.to_string()),
                    _ => None,
                }),
                _ => None,
            };
            Some(Bound { id: id.to_string(), trigger: trigger.filter(|trigger| !trigger.trim().is_empty()) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portal_s_shortcuts_are_read_with_their_keys() {
        let shortcuts: Vec<(String, HashMap<String, Value<'_>>)> = vec![
            ("go-to".to_owned(), HashMap::from([("description".to_owned(), Value::from("Open Go To")), ("trigger_description".to_owned(), Value::from("Super+K"))])),
            ("mail".to_owned(), HashMap::from([("description".to_owned(), Value::from("Open the Mail window"))])),
        ];
        let value = Value::from(shortcuts);
        assert_eq!(
            shortcuts_of(&value),
            [Bound { id: "go-to".to_owned(), trigger: Some("Super+K".to_owned()) }, Bound { id: "mail".to_owned(), trigger: None }]
        );
        assert!(shortcuts_of(&Value::from(3u32)).is_empty());
    }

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
