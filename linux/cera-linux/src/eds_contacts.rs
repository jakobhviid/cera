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
use std::time::Duration;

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

/// Evolution Data Server's address books, over the session bus, reached at the first call.
#[derive(Default)]
pub struct EdsContacts {
    bus: tokio::sync::OnceCell<zbus::Connection>,
}

impl EdsContacts {
    pub fn new() -> Self {
        Self::default()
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
        tokio::time::timeout(READ_WAIT, self.read(id)).await.map_err(|_| "the address book did not answer in time".to_owned())?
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
