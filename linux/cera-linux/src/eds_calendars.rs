//! The system's calendars on GNOME, read to sync into Proton (DESIGN.md, "Calendars from the system"; ARCHITECTURE.md,
//! "Calendars in from the system"): Evolution Data Server, which GNOME Calendar, Evolution and the online accounts'
//! calendars (Google, CalDAV, Nextcloud) keep their events in. Cera only reads them here: the core decides what Proton
//! is asked (`cera_core::calendar::from_system`), and nothing is ever written to the system's calendars.
//!
//! Over the session bus, asynchronously, as the address books are read (`eds_contacts`): the calendars are the source
//! registry's sources with a `[Calendar]` section, less Cera's own copies of Proton's calendars (the events mirror's,
//! `cera-…`), which would carry Proton's events back into Proton; a calendar is opened through the calendar factory
//! (`org.gnome.evolution.dataserver.Calendar8`, `OpenCalendar`), which answers with the path and bus name of its
//! backend, and read whole there (`Open`, `GetObjectList` with the query for every object, `Close`). Each object comes
//! as EDS writes it, an iCalendar VEVENT (a series and its changed occurrences each their own, by UID).
//!
//! **Flatpak impact:** `--talk-name=org.gnome.evolution.dataserver.Calendar8` beside the registry's name, which the
//! events mirror asks already; the backend answers on a name of the factory's own
//! (`org.gnome.evolution.dataserver.CalendarX_Y`), reached as the answer to the app's call. GNOME Calendar's own
//! Flatpak asks the same.

use std::time::Duration;

use zbus::zvariant::OwnedObjectPath;

use crate::eds_contacts::{Book, SOURCES, eds, sources, with_section};

/// The calendar factory's bus name (EDS 3.60's `CALENDAR_DBUS_SERVICE_NAME`).
pub const CALENDARS: &str = "org.gnome.evolution.dataserver.Calendar8";
pub(crate) const FACTORY_PATH: &str = "/org/gnome/evolution/dataserver/CalendarFactory";
pub(crate) const FACTORY: &str = "org.gnome.evolution.dataserver.CalendarFactory";
pub(crate) const CALENDAR: &str = "org.gnome.evolution.dataserver.Calendar";

/// EDS's query for every object of a calendar.
pub(crate) const EVERY_OBJECT: &str = "#t";

/// How long a calendar is given to answer: a remote one (CalDAV, Google) may fetch first.
const READ_WAIT: Duration = Duration::from_secs(120);

/// The start of the UIDs of the events mirror's sources, Cera's own copies of Proton's calendars (`eds`).
const CERAS_OWN: &str = "cera-";

/// Evolution Data Server's calendars, over the session bus, reached at the first call.
#[derive(Default)]
pub struct EdsCalendars {
    bus: tokio::sync::OnceCell<zbus::Connection>,
}

impl EdsCalendars {
    pub fn new() -> Self {
        Self::default()
    }

    async fn bus(&self) -> Result<&zbus::Connection, String> {
        self.bus.get_or_try_init(zbus::Connection::session).await.map_err(eds)
    }

    /// Whether the registry and the factory are there to be asked (running, or started when asked).
    pub async fn available(&self) -> bool {
        let Ok(bus) = self.bus().await else { return false };
        let Ok(proxy) = zbus::fdo::DBusProxy::new(bus).await else { return false };
        let has = |names: &[zbus::names::OwnedBusName], name: &str| names.iter().any(|each| each.as_str() == name);
        let activatable = proxy.list_activatable_names().await.unwrap_or_default();
        let running = proxy.list_names().await.unwrap_or_default();
        [SOURCES, CALENDARS].iter().all(|name| has(&activatable, name) || has(&running, name))
    }

    /// The system's calendars that are switched on, by place and name, Cera's own copies left out.
    pub async fn calendars(&self) -> Result<Vec<Book>, String> {
        let bus = self.bus().await?;
        Ok(calendars_of(&sources(bus).await?))
    }

    /// Every event of the calendar `id` as iCalendar text, or why it cannot be read (EDS not there, the calendar
    /// removed or not answering).
    pub async fn events(&self, id: &str) -> Result<Vec<String>, String> {
        tokio::time::timeout(READ_WAIT, self.read(id)).await.map_err(|_| "the calendar did not answer in time".to_owned())?
    }

    async fn read(&self, id: &str) -> Result<Vec<String>, String> {
        let bus = self.bus().await?;
        let reply = bus.call_method(Some(CALENDARS), FACTORY_PATH, Some(FACTORY), "OpenCalendar", &(id,)).await.map_err(eds)?;
        let (path, name): (String, String) = reply.body().deserialize().map_err(eds)?;
        let path = OwnedObjectPath::try_from(path).map_err(eds)?;
        bus.call_method(Some(name.as_str()), path.as_str(), Some(CALENDAR), "Open", &()).await.map_err(eds)?;
        let listed = bus.call_method(Some(name.as_str()), path.as_str(), Some(CALENDAR), "GetObjectList", &(EVERY_OBJECT,)).await.map_err(eds);
        // Let go of the calendar whatever the list said.
        let _ = bus.call_method(Some(name.as_str()), path.as_str(), Some(CALENDAR), "Close", &()).await;
        let objects: Vec<String> = listed?.body().deserialize().map_err(eds)?;
        Ok(objects)
    }
}

/// GNOME's calendars for the core's runner (`cera_core::system_calendars::Runner`): EDS asks the person nothing, so
/// access is always allowed and a calendar that cannot be read says why where it is read.
#[async_trait::async_trait]
impl cera_core::system_calendars::Calendars for EdsCalendars {
    async fn access(&self) -> cera_core::system_contacts::Access {
        cera_core::system_contacts::Access::Allowed
    }

    async fn ask(&self) -> cera_core::system_contacts::Access {
        cera_core::system_contacts::Access::Allowed
    }

    async fn calendars(&self) -> Result<Vec<cera_core::system_calendars::Source>, String> {
        if !self.available().await {
            return Err(crate::eds_contacts::NOT_THERE.to_owned());
        }
        let calendars = EdsCalendars::calendars(self).await?;
        Ok(calendars.into_iter().map(|book| cera_core::system_calendars::Source { id: book.id, name: book.name, place: book.place }).collect())
    }

    async fn events(&self, calendar: &str) -> Result<Vec<String>, String> {
        EdsCalendars::events(self, calendar).await
    }

    async fn changes(&self, calendar: &str) -> cera_core::system_changes::Changes {
        let bus = self.bus().await?;
        crate::eds_contacts::follow_view(bus, &crate::eds_contacts::Followed::CALENDAR, calendar).await.map(Some)
    }
}

/// The calendars among the registry's `sources`, as [`with_section`] finds them, less Cera's own copies.
fn calendars_of(sources: &[(String, crate::eds_contacts::KeyFile)]) -> Vec<Book> {
    with_section(sources, "Calendar").into_iter().filter(|book| !book.id.starts_with(CERAS_OWN)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eds_contacts::KeyFile;

    fn source(uid: &str, data: &str) -> (String, KeyFile) {
        (uid.to_owned(), KeyFile::read(data))
    }

    #[test]
    fn calendars_are_found_and_ceras_own_copies_left_out() {
        let sources = [
            source("local", "[Data Source]\nDisplayName=On This Computer\nParent=\n"),
            source("system-calendar", "[Data Source]\nDisplayName=Personal\nEnabled=true\nParent=local\n\n[Calendar]\nBackendName=local\n"),
            source("system-address-book", "[Data Source]\nDisplayName=Personal\nParent=local\n\n[Address Book]\nBackendName=local\n"),
            source("cera-1a2b-3c4d", "[Data Source]\nDisplayName=Work\nParent=local\n\n[Calendar]\nBackendName=local\n"),
            source("cera-dev-1a2b-3c4d", "[Data Source]\nDisplayName=Work\nParent=local\n\n[Calendar]\nBackendName=local\n"),
            source("off", "[Data Source]\nDisplayName=Old\nEnabled=false\nParent=local\n\n[Calendar]\n"),
        ];
        let found = calendars_of(&sources);
        assert_eq!(found, [Book { id: "system-calendar".to_owned(), name: "Personal".to_owned(), place: "On This Computer".to_owned() }]);
    }
}
