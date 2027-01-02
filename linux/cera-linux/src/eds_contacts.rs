//! The system's address books on GNOME (DESIGN.md, "Contacts from the system"; ARCHITECTURE.md, "The system's
//! calendars and contacts"): Evolution Data Server, which GNOME Contacts, Evolution and the online accounts' address
//! books (Google, CardDAV, Nextcloud) keep their contacts in. Cera only reads them here: the core decides what Proton
//! is asked (`cera_core::contacts::sync`), and nothing is ever written to the system's address books.
//!
//! Over the session bus, asynchronously: the books are the source registry's sources with an `[Address Book]` section
//! (`org.gnome.evolution.dataserver.Sources5`, `GetManagedObjects`); a book is opened through the address book
//! factory (`org.gnome.evolution.dataserver.AddressBook10`, `OpenAddressBook`), which answers with the bus name and
//! path of the book's backend, and read whole there (`Open`, `GetContactList` with the query for every contact,
//! `Close`). Each card comes as EDS writes it (vCard 3.0, its UID the book's own).
//!
//! **Flatpak impact:** the two names, `--talk-name=org.gnome.evolution.dataserver.Sources5` and
//! `--talk-name=org.gnome.evolution.dataserver.AddressBook10`; the backend answers on a name of the factory's own
//! (`org.gnome.evolution.dataserver.AddressBookX_Y`), which the sandbox lets the app reach as the answer to its
//! call. GNOME Contacts' own Flatpak asks the same.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use cera_core::contacts::SystemCard;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

/// The source registry's bus name (EDS 3.60's `SOURCES_DBUS_SERVICE_NAME`).
pub const SOURCES: &str = "org.gnome.evolution.dataserver.Sources5";
/// The address book factory's bus name (`ADDRESS_BOOK_DBUS_SERVICE_NAME`).
pub const ADDRESS_BOOKS: &str = "org.gnome.evolution.dataserver.AddressBook10";
const MANAGER_PATH: &str = "/org/gnome/evolution/dataserver/SourceManager";
const SOURCE: &str = "org.gnome.evolution.dataserver.Source";
const FACTORY_PATH: &str = "/org/gnome/evolution/dataserver/AddressBookFactory";
const FACTORY: &str = "org.gnome.evolution.dataserver.AddressBookFactory";
const BOOK: &str = "org.gnome.evolution.dataserver.AddressBook";

/// EDS's query for every contact of a book.
const EVERY_CONTACT: &str = "(contains \"x-evolution-any-field\" \"\")";

/// How long a book is given to answer: a remote one (CardDAV, Google) may fetch first.
const READ_WAIT: Duration = Duration::from_secs(120);

/// What the person is told when EDS is not there.
pub const NOT_THERE: &str = "Evolution Data Server is not on this computer, or does not answer";

/// An address book of the system's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// EDS's source UID.
    pub id: String,
    pub name: String,
    /// Where it lives, as GNOME names it: its parent's name ("On This Computer", an online account).
    pub place: String,
}

/// The JPEG of a picture file, shrunk as a contact's photo is (`cera_core::contacts::PHOTO_SIDE`): the image code is
/// the app's own (GdkPixbuf), given to [`EdsContacts::with_photos`].
pub type PhotoMaker = Arc<dyn Fn(&Path) -> Option<Vec<u8>> + Send + Sync>;

/// A picture made of a file, and which file it was: its size and when it changed.
type MadePhoto = ((u64, Option<SystemTime>), Option<Vec<u8>>);

/// Evolution Data Server's address books, over the session bus, reached at the first call.
#[derive(Default)]
pub struct EdsContacts {
    bus: tokio::sync::OnceCell<zbus::Connection>,
    /// Makes a photo of a picture file (EDS keeps a local book's pictures as files).
    photos: Option<PhotoMaker>,
    /// What was made of each file, until it changes, so a run that finds the book changed does not decode its
    /// pictures again.
    made: Arc<Mutex<HashMap<PathBuf, MadePhoto>>>,
}

impl EdsContacts {
    pub fn new() -> Self {
        Self::default()
    }

    /// The same, with `photos` making a contact's photo of a picture file, so a book's pictures are copied too.
    pub fn with_photos(photos: PhotoMaker) -> Self {
        Self { photos: Some(photos), ..Self::default() }
    }

    async fn bus(&self) -> Result<&zbus::Connection, String> {
        self.bus.get_or_try_init(zbus::Connection::session).await.map_err(|error| format!("{NOT_THERE}: {error}"))
    }

    /// Whether the registry and the factory are there to be asked (running, or started when asked).
    pub async fn available(&self) -> bool {
        let Ok(bus) = self.bus().await else { return false };
        let Ok(proxy) = zbus::fdo::DBusProxy::new(bus).await else { return false };
        let has = |names: &[zbus::names::OwnedBusName], name: &str| names.iter().any(|each| each.as_str() == name);
        let activatable = proxy.list_activatable_names().await.unwrap_or_default();
        let running = proxy.list_names().await.unwrap_or_default();
        [SOURCES, ADDRESS_BOOKS].iter().all(|name| has(&activatable, name) || has(&running, name))
    }

    /// The system's address books that are switched on, by name.
    pub async fn books(&self) -> Result<Vec<Book>, String> {
        let bus = self.bus().await?;
        Ok(books_of(&sources(bus).await?))
    }

    /// Every card of the book `id`, or why it cannot be read (EDS not there, the book removed or not answering).
    pub async fn cards(&self, id: &str) -> Result<Vec<SystemCard>, String> {
        let cards = tokio::time::timeout(READ_WAIT, self.read(id)).await.map_err(|_| "the address book did not answer in time".to_owned())??;
        let Some(make) = self.photos.clone() else { return Ok(cards) };
        // Decoding pictures is work for a thread of its own, never the runtime's.
        let made = Arc::clone(&self.made);
        tokio::task::spawn_blocking(move || cards.into_iter().map(|card| card.with_photo_files(&|path| photo_of(&make, &made, path))).collect())
            .await
            .map_err(|error| error.to_string())
    }

    async fn read(&self, id: &str) -> Result<Vec<SystemCard>, String> {
        let bus = self.bus().await?;
        let reply = bus.call_method(Some(ADDRESS_BOOKS), FACTORY_PATH, Some(FACTORY), "OpenAddressBook", &(id,)).await.map_err(eds)?;
        let (path, name): (String, String) = reply.body().deserialize().map_err(eds)?;
        let path = OwnedObjectPath::try_from(path).map_err(eds)?;
        let call = |method: &'static str| {
            let (path, name) = (path.clone(), name.clone());
            async move { bus.call_method(Some(name.as_str()), path.as_str(), Some(BOOK), method, &()).await.map_err(eds) }
        };
        call("Open").await?;
        let listed = bus.call_method(Some(name.as_str()), path.as_str(), Some(BOOK), "GetContactList", &(EVERY_CONTACT,)).await.map_err(eds);
        // Let go of the book whatever the list said.
        let _ = call("Close").await;
        let vcards: Vec<String> = listed?.body().deserialize().map_err(eds)?;
        Ok(vcards.into_iter().filter_map(SystemCard::from_vcard).collect())
    }
}

/// The photo of the file `path`, made by `make` once for each state of the file, kept in `made`.
fn photo_of(make: &PhotoMaker, made: &Mutex<HashMap<PathBuf, MadePhoto>>, path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::metadata(path).ok()?;
    let state = (file.len(), file.modified().ok());
    if let Some((seen, photo)) = made.lock().unwrap_or_else(PoisonError::into_inner).get(path)
        && *seen == state
    {
        return photo.clone();
    }
    let photo = make(path);
    made.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), (state, photo.clone()));
    photo
}

/// GNOME's address books for the core's runner (`cera_core::system_contacts::Runner`): EDS asks the person nothing, so
/// access is always allowed and a book that cannot be read says why where it is read.
#[async_trait::async_trait]
impl cera_core::system_contacts::Books for EdsContacts {
    async fn access(&self) -> cera_core::system_contacts::Access {
        cera_core::system_contacts::Access::Allowed
    }

    async fn ask(&self) -> cera_core::system_contacts::Access {
        cera_core::system_contacts::Access::Allowed
    }

    async fn books(&self) -> Result<Vec<cera_core::system_contacts::SystemBook>, String> {
        if !self.available().await {
            return Err(NOT_THERE.to_owned());
        }
        let books = EdsContacts::books(self).await?;
        Ok(books.into_iter().map(|book| cera_core::system_contacts::SystemBook { id: book.id, name: book.name, place: book.place }).collect())
    }

    async fn cards(&self, book: &str) -> Result<Vec<SystemCard>, String> {
        EdsContacts::cards(self, book).await
    }

    async fn changes(&self, book: &str) -> cera_core::system_changes::Changes {
        let bus = self.bus().await?;
        follow_view(bus, &Followed::BOOK, book).await.map(Some)
    }
}

/// Where a backend's views are and what they are called: the calendars' and the address books' differ only in names.
pub(crate) struct Followed {
    factory_name: &'static str,
    factory_path: &'static str,
    factory: &'static str,
    open_method: &'static str,
    backend: &'static str,
    query: &'static str,
    view: &'static str,
}

impl Followed {
    pub(crate) const BOOK: Self = Self {
        factory_name: ADDRESS_BOOKS,
        factory_path: FACTORY_PATH,
        factory: FACTORY,
        open_method: "OpenAddressBook",
        backend: BOOK,
        query: EVERY_CONTACT,
        view: "org.gnome.evolution.dataserver.AddressBookView",
    };
    pub(crate) const CALENDAR: Self = Self {
        factory_name: crate::eds_calendars::CALENDARS,
        factory_path: crate::eds_calendars::FACTORY_PATH,
        factory: crate::eds_calendars::FACTORY,
        open_method: "OpenCalendar",
        backend: crate::eds_calendars::CALENDAR,
        query: crate::eds_calendars::EVERY_OBJECT,
        view: "org.gnome.evolution.dataserver.CalendarView",
    };
}

/// How long a view is given to say it has sent what the source holds: what it sends before is no change.
const VIEW_SETTLES: Duration = Duration::from_secs(20);

/// The changes of the source `id` as they happen: a view of every object of it (EDS's own way of following a
/// calendar or an address book, the way GNOME Calendar and Contacts do), whose `ObjectsAdded`, `ObjectsModified` and
/// `ObjectsRemoved` signals ring the channel, and never for what the source held when the view was made. Cera reads
/// nothing through it and writes nothing: it only hears. The channel closes when EDS's service goes away or the
/// source is removed, and the view and the source are let go of when the channel is dropped.
pub(crate) async fn follow_view(bus: &zbus::Connection, what: &Followed, id: &str) -> Result<tokio::sync::mpsc::Receiver<()>, String> {
    use futures_util::StreamExt;

    let reply = bus.call_method(Some(what.factory_name), what.factory_path, Some(what.factory), what.open_method, &(id,)).await.map_err(eds)?;
    let (path, name): (String, String) = reply.body().deserialize().map_err(eds)?;
    let path = OwnedObjectPath::try_from(path).map_err(eds)?;
    bus.call_method(Some(name.as_str()), path.as_str(), Some(what.backend), "Open", &()).await.map_err(eds)?;
    let close = |bus: zbus::Connection, name: String, path: OwnedObjectPath, backend: &'static str| async move {
        let _ = bus.call_method(Some(name.as_str()), path.as_str(), Some(backend), "Close", &()).await;
    };
    let heard = async {
        let view: OwnedObjectPath =
            bus.call_method(Some(name.as_str()), path.as_str(), Some(what.backend), "GetView", &(what.query,)).await.map_err(eds)?.body().deserialize().map_err(eds)?;
        // One stream of all the view's signals, so they are seen in the order they were sent: the objects the view
        // holds come first, then `Complete`. Listening before the view starts, so no change between is missed.
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(name.as_str())
            .map_err(eds)?
            .path(view.as_str())
            .map_err(eds)?
            .interface(what.view)
            .map_err(eds)?
            .build();
        let signals = zbus::MessageStream::for_match_rule(rule, bus, None).await.map_err(eds)?;
        let owners = zbus::fdo::DBusProxy::new(bus).await.map_err(eds)?.receive_name_owner_changed_with_args(&[(0, name.as_str())]).await.map_err(eds)?;
        let proxy = zbus::Proxy::new(bus, name.clone(), view, what.view).await.map_err(eds)?;
        proxy.call_method("Start", &()).await.map_err(eds)?;
        Ok::<_, String>((proxy, signals, owners))
    }
    .await;
    let (proxy, mut signals, mut owners) = match heard {
        Ok(heard) => heard,
        Err(why) => {
            close(bus.clone(), name, path, what.backend).await;
            return Err(why);
        }
    };
    let (ring, rings) = tokio::sync::mpsc::channel(1);
    let (bus, backend) = (bus.clone(), what.backend);
    tokio::spawn(async move {
        // What the view sends before it says it is complete is what the source held, no change.
        let mut settled = false;
        let settle = tokio::time::sleep(VIEW_SETTLES);
        tokio::pin!(settle);
        loop {
            tokio::select! {
                () = ring.closed() => break,
                _ = owners.next() => break,
                () = &mut settle, if !settled => settled = true,
                signal = signals.next() => {
                    let Some(Ok(signal)) = signal else { break };
                    match signal.header().member().map(|member| member.as_str().to_owned()).as_deref() {
                        Some("Complete") => settled = true,
                        // A full channel already says a change is waiting.
                        Some("ObjectsAdded" | "ObjectsModified" | "ObjectsRemoved") if settled => drop(ring.try_send(())),
                        _ => {}
                    }
                }
            }
        }
        let _ = proxy.call_method("Stop", &()).await;
        let _ = proxy.call_method("Dispose", &()).await;
        close(bus, name, path, backend).await;
    });
    Ok(rings)
}

pub(crate) fn eds(error: impl std::fmt::Display) -> String {
    format!("{NOT_THERE}: {error}")
}

/// Every source of the system's registry: its UID and its key file.
pub(crate) async fn sources(bus: &zbus::Connection) -> Result<Vec<(String, KeyFile)>, String> {
    let manager = zbus::fdo::ObjectManagerProxy::builder(bus)
        .destination(SOURCES)
        .and_then(|builder| builder.path(MANAGER_PATH))
        .map_err(eds)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .map_err(eds)?;
    let objects = manager.get_managed_objects().await.map_err(eds)?;
    let mut sources: Vec<(String, KeyFile)> = Vec::new();
    for interfaces in objects.into_values() {
        let Some(properties) = interfaces.iter().find(|(name, _)| name.as_str() == SOURCE).map(|(_, properties)| properties) else { continue };
        let text = |name: &str| properties.get(name).and_then(|value: &OwnedValue| String::try_from(value.clone()).ok());
        let (Some(uid), Some(data)) = (text("UID"), text("Data")) else { continue };
        sources.push((uid, KeyFile::read(&data)));
    }
    Ok(sources)
}

/// The address books among the registry's `sources` (each its UID and its key file): those with an `[Address Book]`
/// section and not switched off, named, with their parent's name as their place, by place and name.
fn books_of(sources: &[(String, KeyFile)]) -> Vec<Book> {
    with_section(sources, "Address Book")
}

/// The sources among `sources` with the section `section` (`Address Book`, `Calendar`) and not switched off, named,
/// with their parent's name as their place, by place and name.
pub(crate) fn with_section(sources: &[(String, KeyFile)], section: &str) -> Vec<Book> {
    let names: HashMap<&str, String> = sources.iter().map(|(uid, file)| (uid.as_str(), file.get("Data Source", "DisplayName").unwrap_or_default())).collect();
    let mut books: Vec<Book> = sources
        .iter()
        .filter(|(_, file)| file.has(section))
        .filter(|(_, file)| file.get("Data Source", "Enabled").is_none_or(|on| on != "false"))
        .map(|(uid, file)| {
            let parent = file.get("Data Source", "Parent").unwrap_or_default();
            let place = names.get(parent.as_str()).cloned().unwrap_or_default();
            let name = file.get("Data Source", "DisplayName").filter(|name| !name.trim().is_empty()).unwrap_or_else(|| uid.clone());
            Book { id: uid.clone(), name, place }
        })
        .collect();
    books.sort_by_key(|book| (book.place.to_lowercase(), book.name.to_lowercase()));
    books
}

/// Just enough of a GLib key file for a source's data: its sections, and each key's value unescaped.
#[derive(Clone, Debug, Default)]
pub(crate) struct KeyFile {
    sections: HashMap<String, HashMap<String, String>>,
}

impl KeyFile {
    pub(crate) fn read(text: &str) -> Self {
        let mut file = Self::default();
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
                section = name.to_owned();
                file.sections.entry(section.clone()).or_default();
            } else if let Some((key, value)) = line.split_once('=') {
                file.sections.entry(section.clone()).or_default().insert(key.trim().to_owned(), unescaped(value.trim()));
            }
        }
        file
    }

    pub(crate) fn has(&self, section: &str) -> bool {
        self.sections.contains_key(section)
    }

    pub(crate) fn get(&self, section: &str, key: &str) -> Option<String> {
        self.sections.get(section)?.get(key).cloned()
    }
}

/// A key file's value with GLib's escapes undone.
fn unescaped(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(uid: &str, data: &str) -> (String, KeyFile) {
        (uid.to_owned(), KeyFile::read(data))
    }

    #[test]
    fn address_books_are_found_named_and_placed() {
        let sources = [
            source("local", "[Data Source]\nDisplayName=On This Computer\nEnabled=true\nParent=\n"),
            source("system-address-book", "[Data Source]\nDisplayName=Personal\nEnabled=true\nParent=local\n\n[Address Book]\nBackendName=local\n"),
            source("system-calendar", "[Data Source]\nDisplayName=Personal\nEnabled=true\nParent=local\n\n[Calendar]\nBackendName=local\n"),
            source("google-acc", "[Data Source]\nDisplayName=test\\s@example.com\nParent=\n"),
            source("google-book", "[Data Source]\nDisplayName=Contacts\nParent=google-acc\n\n[Address Book]\nBackendName=carddav\n"),
            source("off", "[Data Source]\nDisplayName=Old\nEnabled=false\nParent=local\n\n[Address Book]\n"),
        ];
        let books = books_of(&sources);
        assert_eq!(
            books,
            [
                Book { id: "system-address-book".to_owned(), name: "Personal".to_owned(), place: "On This Computer".to_owned() },
                Book { id: "google-book".to_owned(), name: "Contacts".to_owned(), place: "test @example.com".to_owned() },
            ]
        );
    }

    #[test]
    fn a_key_files_escapes_are_undone() {
        let file = KeyFile::read("[Data Source]\nDisplayName=A\\sB\\\\C\n");
        assert_eq!(file.get("Data Source", "DisplayName").as_deref(), Some("A B\\C"));
        assert_eq!(file.get("Data Source", "Missing"), None);
    }
}
