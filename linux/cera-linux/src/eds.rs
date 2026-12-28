//! The system's calendar on GNOME (DESIGN.md, "Events in the system calendar"; ARCHITECTURE.md, "The system's
//! calendars and contacts"): Evolution Data Server, which GNOME Shell's top bar clock, GNOME Calendar and Evolution
//! read. The core walks the calendars chosen and says what to put and take away (`cera_core::calendar::mirror`); this
//! is its [`SystemCalendar`] on Linux.
//!
//! **One read-only calendar file per copy.** Each calendar copied is an iCalendar file of Cera's own,
//! `$XDG_DATA_HOME/cera/system-calendar/<key>.ics` (private to the person, 0600), and an EDS source of the `local`
//! backend that reads it (`[Local Backend] CustomFile=`, `Writable=false`), under "On This Computer". Cera writes the
//! file whole, to a new file renamed over the old, so a crash or a quit leaves the old file or the new and never half
//! of one; EDS's file backend watches it and tells its readers (the Shell's calendar server) what changed in it. EDS
//! holds the source read-only: GNOME Calendar and Evolution show the events and refuse a change to them, so nothing
//! is ever written there to be taken back. The source is made and removed over D-Bus, asynchronously, on the
//! registry (`org.gnome.evolution.dataserver.Sources5`: `CreateSources`, and each source's `Remove` and `Write`);
//! Cera never opens the calendar itself through EDS.
//!
//! **Cera's mark** is the source's UID, `cera-<key>` (`cera-dev-<key>` for a build of one's own, which keeps its own
//! files too), and each event's `X-CERA-ID`, Proton's event ID: only what carries it is touched, and a copy's key
//! names the account and the calendar by tags that say nothing of either (`mirror::place_key`).
//!
//! **Flatpak impact:** the registry's name, `--talk-name=org.gnome.evolution.dataserver.Sources5` (GNOME Calendar's
//! own Flatpak asks the same); the file sits in the sandbox's data folder, `~/.var/app/dev.hviid.Cera/data`, a path
//! the host's EDS reads as it is. KDE Plasma's Akonadi is not built: its `akonadi_ical_resource` reads such a file as
//! well (ROADMAP.md, "KDE Plasma").

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use cera_core::calendar::mirror::{Place, SystemCalendar, SystemError};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

/// The source registry's bus name, as EDS 3.60 names it (`SOURCES_DBUS_SERVICE_NAME`).
pub const SOURCES: &str = "org.gnome.evolution.dataserver.Sources5";
const MANAGER_PATH: &str = "/org/gnome/evolution/dataserver/SourceManager";
const MANAGER: &str = "org.gnome.evolution.dataserver.SourceManager";
const SOURCE: &str = "org.gnome.evolution.dataserver.Source";
const REMOVABLE: &str = "org.gnome.evolution.dataserver.Source.Removable";
const WRITABLE: &str = "org.gnome.evolution.dataserver.Source.Writable";

/// The start of every UID of Cera's sources.
const MARK: &str = if cfg!(debug_assertions) { "cera-dev-" } else { "cera-" };

/// The event property that carries Proton's event ID.
const ID_PROPERTY: &str = "X-CERA-ID";

/// What the person is told when EDS is not there to write to.
pub const NOT_THERE: &str = "Evolution Data Server is not on this computer, or does not answer";

/// Evolution Data Server, over the session bus, and Cera's folder of calendar files.
pub struct Eds {
    folder: PathBuf,
    bus: tokio::sync::OnceCell<zbus::Connection>,
    /// One write at a time: two accounts' mirrors, or a sign-out's removal beside a mirror.
    writing: tokio::sync::Mutex<()>,
}

/// One of Cera's sources as the registry holds it.
struct Source {
    path: OwnedObjectPath,
    data: String,
}

impl Eds {
    /// Over the folder `data`, Cera's data folder (`crate::paths`); the bus is reached at the first call.
    pub fn new(data: &Path) -> Self {
        Self { folder: data.join("system-calendar"), bus: tokio::sync::OnceCell::new(), writing: tokio::sync::Mutex::new(()) }
    }

    fn file(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.ics"))
    }

    async fn bus(&self) -> Result<&zbus::Connection, SystemError> {
        self.bus.get_or_try_init(zbus::Connection::session).await.map_err(|error| SystemError(format!("{NOT_THERE}: {error}")))
    }

    /// Whether the registry is there to be asked (running, or started when asked): for Preferences to say so before
    /// the person turns the setting on.
    pub async fn available(&self) -> bool {
        let Ok(bus) = self.bus().await else { return false };
        let Ok(proxy) = zbus::fdo::DBusProxy::new(bus).await else { return false };
        let named = |names: Vec<zbus::names::OwnedBusName>| names.iter().any(|name| name.as_str() == SOURCES);
        proxy.list_activatable_names().await.is_ok_and(named) || proxy.list_names().await.is_ok_and(named)
    }

    /// Cera's sources, by key.
    async fn sources(&self) -> Result<HashMap<String, Source>, SystemError> {
        let bus = self.bus().await?;
        let manager = zbus::fdo::ObjectManagerProxy::builder(bus)
            .destination(SOURCES)
            .and_then(|builder| builder.path(MANAGER_PATH))
            .map_err(eds)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
            .map_err(eds)?;
        let objects = manager.get_managed_objects().await.map_err(eds)?;
        let mut found = HashMap::new();
        for (path, interfaces) in objects {
            let Some(properties) = interfaces.iter().find(|(name, _)| name.as_str() == SOURCE).map(|(_, properties)| properties) else { continue };
            let text = |name: &str| properties.get(name).and_then(|value: &OwnedValue| String::try_from(value.clone()).ok());
            let Some(key) = text("UID").and_then(|uid| uid.strip_prefix(MARK).map(str::to_owned)) else { continue };
            found.insert(key, Source { path, data: text("Data").unwrap_or_default() });
        }
        Ok(found)
    }

    /// Makes `place`'s source, or names and colours it again as `place` says.
    async fn ensure(&self, place: &Place) -> Result<(), SystemError> {
        let file = self.file(&place.key);
        let bus = self.bus().await?;
        match self.sources().await?.remove(&place.key) {
            None => {
                let uid = format!("{MARK}{}", place.key);
                let data = source_data(place, &file, true);
                let sources: HashMap<&str, &str> = HashMap::from([(uid.as_str(), data.as_str())]);
                bus.call_method(Some(SOURCES), MANAGER_PATH, Some(MANAGER), "CreateSources", &(sources,)).await.map_err(eds)?;
                tracing::info!("a calendar was added to the system's calendar");
            }
            Some(source) => {
                let selected = setting(&source.data, "Calendar", "Selected").is_none_or(|selected| selected == "true");
                let wanted = source_data(place, &file, selected);
                let same = |group: &str, key: &str| setting(&source.data, group, key) == setting(&wanted, group, key);
                let in_step = same("Data Source", "DisplayName")
                    && same("Calendar", "Color")
                    && same("Local Backend", "CustomFile")
                    && same("Local Backend", "Writable");
                if !in_step {
                    let path = ObjectPath::try_from(source.path.as_str()).map_err(eds)?;
                    bus.call_method(Some(SOURCES), &path, Some(WRITABLE), "Write", &(wanted.as_str(),)).await.map_err(eds)?;
                }
            }
        }
        Ok(())
    }
}

fn eds(error: impl std::fmt::Display) -> SystemError {
    SystemError(format!("{NOT_THERE}: {error}"))
}

fn disk(error: impl std::fmt::Display) -> SystemError {
    SystemError(format!("the system calendar's file could not be written: {error}"))
}

#[async_trait::async_trait]
impl SystemCalendar for Eds {
    async fn held(&self, key: &str) -> Result<HashSet<String>, SystemError> {
        let file = self.file(key);
        let events = tokio::task::spawn_blocking(move || read_events(&file)).await.map_err(disk)??;
        Ok(events.into_keys().collect())
    }

    async fn put(&self, place: &Place, put: Vec<(String, String)>, remove: &[String]) -> Result<(), SystemError> {
        let _writing = self.writing.lock().await;
        let (file, folder, name) = (self.file(&place.key), self.folder.clone(), place.name.clone());
        let remove = remove.to_vec();
        tokio::task::spawn_blocking(move || -> Result<(), SystemError> {
            let mut events = read_events(&file)?;
            let before = events.clone();
            for id in remove {
                events.remove(&id);
            }
            for (id, vevent) in put {
                events.insert(id.clone(), marked(&vevent, &id));
            }
            if events == before && file.exists() {
                return Ok(());
            }
            write_whole(&folder, &file, &calendar_text(&name, &events))
        })
        .await
        .map_err(disk)??;
        // The file first, then its source: a source never reads a file that is not there.
        self.ensure(place).await
    }

    async fn back_up(&self, place: &Place, ids: &[String]) -> Result<String, SystemError> {
        let (file, folder, name, ids) = (self.file(&place.key), self.folder.join("backups"), place.name.clone(), ids.to_vec());
        tokio::task::spawn_blocking(move || -> Result<String, SystemError> {
            let events = read_events(&file)?;
            let going: BTreeMap<String, String> = events.into_iter().filter(|(id, _)| ids.contains(id)).collect();
            let at = jiff::Zoned::now().strftime("%Y-%m-%d %H%M%S").to_string();
            let shown = if name.trim().is_empty() { "Calendar".to_owned() } else { name.replace(['/', '\\'], "-") };
            let backup = folder.join(format!("{shown} {at}.ics"));
            write_whole(&folder, &backup, &calendar_text(&name, &going))?;
            Ok(backup.display().to_string())
        })
        .await
        .map_err(disk)?
    }

    async fn clear(&self, key: &str) -> Result<(), SystemError> {
        let _writing = self.writing.lock().await;
        // The source first, so EDS never makes the file again for a source still there.
        if let Some(source) = self.sources().await?.remove(key) {
            let path = ObjectPath::try_from(source.path.as_str()).map_err(eds)?;
            self.bus().await?.call_method(Some(SOURCES), &path, Some(REMOVABLE), "Remove", &()).await.map_err(eds)?;
            tracing::info!("a calendar left the system's calendar");
        }
        match std::fs::remove_file(self.file(key)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(disk(error)),
        }
    }

    async fn copies(&self) -> Result<Vec<String>, SystemError> {
        let mut keys: Vec<String> = self.sources().await?.into_keys().collect();
        // A file whose source was never made (a quit between the two) is a copy too, to be taken away or finished.
        if let Ok(files) = std::fs::read_dir(&self.folder) {
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if let Some(key) = name.strip_suffix(".ics").filter(|key| !key.starts_with('.'))
                    && !keys.iter().any(|kept| kept == key)
                {
                    keys.push(key.to_owned());
                }
            }
        }
        keys.sort();
        Ok(keys)
    }
}

/// A source's key file (GLib's key file format, as EDS keeps each in `~/.config/evolution/sources`): a calendar of
/// the `local` backend reading `file`, read-only, under "On This Computer".
fn source_data(place: &Place, file: &Path, selected: bool) -> String {
    let name = if place.name.trim().is_empty() { "Cera" } else { place.name.as_str() };
    let color = if is_colour(&place.color) { place.color.as_str() } else { "#273EB2" };
    format!(
        "[Data Source]\nDisplayName={}\nEnabled=true\nParent=local-stub\n\n\
         [Calendar]\nBackendName=local\nColor={color}\nSelected={selected}\n\n\
         [Local Backend]\nCustomFile={}\nWritable=false\n",
        key_file_value(name),
        file_uri(file),
    )
}

fn is_colour(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|character| character.is_ascii_hexdigit())
}

/// A value as a key file writes it: a backslash, a line end and a leading space escaped.
fn key_file_value(value: &str) -> String {
    let mut out = String::new();
    for (at, character) in value.chars().enumerate() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' ' if at == 0 => out.push_str("\\s"),
            other => out.push(other),
        }
    }
    out
}

/// One setting of a key file, as written (no unescaping: compared with another written the same way).
fn setting(data: &str, group: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in data.lines() {
        let line = line.trim_end();
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            inside = name == group;
        } else if inside
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// `file://` and the path, each byte outside the unreserved ones and `/` percent-encoded (RFC 3986).
fn file_uri(file: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let mut out = String::from("file://");
    for byte in file.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(char::from(*byte)),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// A content line folded at 75 octets, with its line end (RFC 5545, 3.1).
fn folded(line: &str) -> String {
    let mut out = String::new();
    let mut width = 0;
    for character in line.chars() {
        if width + character.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(character);
        width += character.len_utf8();
    }
    out.push_str("\r\n");
    out
}

/// A VEVENT with Cera's mark before its end, its line ends made CRLF.
fn marked(vevent: &str, id: &str) -> String {
    let text = vevent.replace("\r\n", "\n").replace('\n', "\r\n");
    let body = text.trim_end().strip_suffix("END:VEVENT").unwrap_or(text.trim_end()).to_owned();
    let body = if body.ends_with("\r\n") { body } else { format!("{body}\r\n") };
    format!("{body}{}END:VEVENT\r\n", folded(&format!("{ID_PROPERTY}:{id}")))
}

/// A whole calendar file of `events`, in the order of their IDs.
fn calendar_text(name: &str, events: &BTreeMap<String, String>) -> String {
    let mut text = String::from("BEGIN:VCALENDAR\r\nPRODID:-//Cera//cera-linux//EN\r\nVERSION:2.0\r\nCALSCALE:GREGORIAN\r\n");
    if !name.trim().is_empty() {
        let escaped = name.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n");
        text.push_str(&folded(&format!("X-WR-CALNAME:{escaped}")));
    }
    for event in events.values() {
        text.push_str(event);
    }
    text.push_str("END:VCALENDAR\r\n");
    text
}

/// The events of a calendar file Cera wrote, by their mark, each as written; none when there is no file. An event
/// without the mark is not Cera's and is left out (it would not be written again).
fn read_events(file: &Path) -> Result<BTreeMap<String, String>, SystemError> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(SystemError(format!("the system calendar's file could not be read: {error}"))),
    };
    Ok(events_of(&text))
}

fn events_of(text: &str) -> BTreeMap<String, String> {
    let mut events = BTreeMap::new();
    let mut block: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare == "BEGIN:VEVENT" {
            block = Some(String::new());
        }
        if let Some(open) = block.as_mut() {
            open.push_str(bare);
            open.push_str("\r\n");
        }
        if bare == "END:VEVENT"
            && let Some(done) = block.take()
            && let Some(id) = mark_of(&done)
        {
            events.insert(id, done);
        }
    }
    events
}

/// The `X-CERA-ID` of one VEVENT, its folded lines unfolded.
fn mark_of(vevent: &str) -> Option<String> {
    let unfolded = vevent.replace("\r\n ", "").replace("\r\n\t", "");
    unfolded.split("\r\n").find_map(|line| line.strip_prefix(&format!("{ID_PROPERTY}:")).map(str::to_owned)).filter(|id| !id.is_empty())
}

/// Writes `text` to `file` whole: a new file beside it, private to the person, synced, then renamed over it, and the
/// folder synced, so a crash leaves the old file or the new.
fn write_whole(folder: &Path, file: &Path, text: &str) -> Result<(), SystemError> {
    use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(disk)?;
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let new = folder.join(format!(".{name}.{}.new", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut out = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        std::fs::rename(&new, file)?;
        std::fs::File::open(folder)?.sync_all()
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written.map_err(disk)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENT: &str = "BEGIN:VEVENT\r\nUID:abc@proton.me\r\nDTSTART;TZID=Europe/Copenhagen:20261228T100000\r\n\
                         DTEND;TZID=Europe/Copenhagen:20261228T110000\r\nSUMMARY:Lab review\r\nEND:VEVENT\r\n";

    fn place(key: &str) -> Place {
        Place { key: key.to_owned(), name: "Work".to_owned(), color: "#5252CC".to_owned() }
    }

    #[test]
    fn an_event_is_marked_and_read_back_by_its_mark() {
        let long = "x".repeat(90);
        let marked = marked(EVENT, &long);
        assert!(marked.ends_with("END:VEVENT\r\n"));
        assert!(marked.lines().all(|line| line.len() <= 75), "folded: {marked}");
        let text = calendar_text("Work", &BTreeMap::from([(long.clone(), marked.clone())]));
        assert_eq!(events_of(&text), BTreeMap::from([(long, marked)]));
    }

    #[test]
    fn an_event_without_the_mark_is_not_cera_s() {
        let text = format!("BEGIN:VCALENDAR\r\n{EVENT}END:VCALENDAR\r\n");
        assert!(events_of(&text).is_empty());
    }

    #[test]
    fn a_file_is_written_whole_private_and_read_back() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("key.ics");
        let events = BTreeMap::from([("ev1".to_owned(), marked(EVENT, "ev1"))]);
        write_whole(folder.path(), &file, &calendar_text("Work", &events)).expect("written");
        assert_eq!(read_events(&file).expect("read"), events);
        assert_eq!(std::fs::metadata(&file).expect("there").permissions().mode() & 0o777, 0o600);
        write_whole(folder.path(), &file, &calendar_text("Work", &BTreeMap::new())).expect("written again");
        assert!(read_events(&file).expect("read").is_empty());
        let left: Vec<_> = std::fs::read_dir(folder.path()).expect("listed").flatten().map(|entry| entry.file_name()).collect();
        assert_eq!(left, ["key.ics"], "no new file left beside it");
        assert!(read_events(&folder.path().join("none.ics")).expect("no file").is_empty());
    }

    #[test]
    fn a_source_reads_its_file_read_only_under_this_computer() {
        let data = source_data(&place("k"), Path::new("/home/jane doe/.local/share/cera/system-calendar/k.ics"), true);
        assert_eq!(setting(&data, "Data Source", "DisplayName").as_deref(), Some("Work"));
        assert_eq!(setting(&data, "Data Source", "Parent").as_deref(), Some("local-stub"));
        assert_eq!(setting(&data, "Calendar", "BackendName").as_deref(), Some("local"));
        assert_eq!(setting(&data, "Calendar", "Color").as_deref(), Some("#5252CC"));
        assert_eq!(setting(&data, "Calendar", "Selected").as_deref(), Some("true"));
        assert_eq!(
            setting(&data, "Local Backend", "CustomFile").as_deref(),
            Some("file:///home/jane%20doe/.local/share/cera/system-calendar/k.ics")
        );
        assert_eq!(setting(&data, "Local Backend", "Writable").as_deref(), Some("false"));
        assert_eq!(setting(&data, "Local Backend", "Missing"), None);
    }

    #[test]
    fn a_name_is_escaped_as_a_key_file_asks() {
        assert_eq!(key_file_value(" Home\\Work\nLate"), "\\sHome\\\\Work\\nLate");
        let odd = Place { key: "k".into(), name: String::new(), color: "blue".into() };
        let data = source_data(&odd, Path::new("/k.ics"), false);
        assert_eq!(setting(&data, "Data Source", "DisplayName").as_deref(), Some("Cera"));
        assert_eq!(setting(&data, "Calendar", "Color").as_deref(), Some("#273EB2"));
        assert_eq!(setting(&data, "Calendar", "Selected").as_deref(), Some("false"));
    }
}
