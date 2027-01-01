//! This computer's reminders on GNOME, for the Calendar window's Scheduled Reminders (DESIGN.md, "Reminders"; D-0082):
//! Evolution Data Server's task lists, which Evolution's Tasks, Endeavour and the online accounts' task lists (Google,
//! CalDAV, Nextcloud) keep their tasks in. Only EDS's plain operations are here: which show, what a change means and
//! every word are the core's (`cera_core::reminders`), and the iCalendar text is `cera_calendar::reminder_text`'s.
//!
//! Over the session bus, as the calendars are read (`eds_calendars`): the task lists are the source registry's sources
//! with a `[Task List]` section, switched on, their colour its `Color`; a list is opened through the calendar factory
//! (`org.gnome.evolution.dataserver.Calendar8`, `OpenTaskList`, as libecal's `ECalClient` opens one for
//! `E_CAL_CLIENT_SOURCE_TYPE_TASKS`), which answers with the path and bus name of its backend, read there (`Open`,
//! `GetObjectList` with the query for every object, `Close`) and written there (`ModifyObjects`, `CreateObjects`,
//! `RemoveObjects`, each with no flags, as `e_cal_client_modify_object` sends them). Each task comes as EDS writes it, a
//! `VTODO`; a task's ID is its list's UID and its own, `<list>/<uid>`.
//!
//! **Asks Proton nothing**: nothing here holds an account. EDS asks the person nothing either: access is allowed
//! wherever EDS answers.
//!
//! **Flatpak impact:** none new. The calendar factory's name (`--talk-name=org.gnome.evolution.dataserver.Calendar8`)
//! and the registry's (`Sources5`) are those Calendars from the System and the events mirror ask already, and the
//! backend answers on a name of the factory's own, reached as the answer to the app's call; GNOME's runtime has no EDS
//! of its own, so it is the host's EDS either way. Show in Evolution starts the host's app, which a Flatpak cannot:
//! there it is not offered.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use cera_calendar::reminder_text;
use cera_calendar::reminders::{List, Reminder};
use cera_core::system_contacts::Access;
use zbus::zvariant::OwnedObjectPath;

use crate::eds_calendars::CALENDARS;
use crate::eds_contacts::{KeyFile, NOT_THERE, SOURCES, eds, sources};

const FACTORY_PATH: &str = "/org/gnome/evolution/dataserver/CalendarFactory";
const FACTORY: &str = "org.gnome.evolution.dataserver.CalendarFactory";
const CALENDAR: &str = "org.gnome.evolution.dataserver.Calendar";

/// EDS's query for every object of a list.
const EVERY_OBJECT: &str = "#t";

/// How a change applies to a task that repeats: to it whole (`E_CAL_OBJ_MOD_ALL`), as the window changes it.
const WHOLE: &str = "all";

/// How long a list is given to answer: a remote one (CalDAV, Google) may fetch first.
const WAIT: Duration = Duration::from_secs(60);

/// The words of the sidebar's row where EDS does not answer.
const REFUSED: &str = "Evolution Data Server does not answer on this computer";

/// Evolution Data Server's task lists, over the session bus, reached at the first call.
#[derive(Default)]
pub struct EdsTasks {
    bus: tokio::sync::OnceCell<zbus::Connection>,
    /// Each task's text as last read, by its ID: a write puts its fields into what EDS holds, keeping the rest.
    texts: Mutex<HashMap<String, String>>,
}

/// A task list opened at its backend.
struct Opened {
    name: String,
    path: OwnedObjectPath,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A task's ID: its list's UID and its own.
fn id_of(list: &str, uid: &str) -> String {
    format!("{list}/{uid}")
}

fn parts(id: &str) -> Result<(&str, &str), String> {
    id.split_once('/').ok_or_else(|| cera_core::reminders::GONE.to_owned())
}

impl EdsTasks {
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

    async fn open(&self, list: &str) -> Result<Opened, String> {
        let bus = self.bus().await?;
        let reply = bus.call_method(Some(CALENDARS), FACTORY_PATH, Some(FACTORY), "OpenTaskList", &(list,)).await.map_err(eds)?;
        let (path, name): (String, String) = reply.body().deserialize().map_err(eds)?;
        let path = OwnedObjectPath::try_from(path).map_err(eds)?;
        bus.call_method(Some(name.as_str()), path.as_str(), Some(CALENDAR), "Open", &()).await.map_err(eds)?;
        Ok(Opened { name, path })
    }

    async fn close(&self, opened: &Opened) {
        if let Ok(bus) = self.bus().await {
            let _ = bus.call_method(Some(opened.name.as_str()), opened.path.as_str(), Some(CALENDAR), "Close", &()).await;
        }
    }

    /// Calls `method` on the list `list`'s backend with `body`, opened and closed around it.
    async fn on_list<B>(&self, list: &str, method: &str, body: &B) -> Result<zbus::Message, String>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let opened = tokio::time::timeout(WAIT, self.open(list)).await.map_err(|_| "the task list did not answer in time".to_owned())??;
        let bus = self.bus().await?;
        let answer = tokio::time::timeout(WAIT, bus.call_method(Some(opened.name.as_str()), opened.path.as_str(), Some(CALENDAR), method, body)).await;
        self.close(&opened).await;
        answer.map_err(|_| "the task list did not answer in time".to_owned())?.map_err(eds)
    }

    /// Every task of the list `list` as iCalendar text.
    async fn objects(&self, list: &str) -> Result<Vec<String>, String> {
        let answer = self.on_list(list, "GetObjectList", &(EVERY_OBJECT,)).await?;
        answer.body().deserialize().map_err(eds)
    }
}

/// The task lists among the registry's `sources`: those with a `[Task List]` section, switched on, by name.
fn lists_of(sources: &[(String, KeyFile)]) -> Vec<List> {
    let mut lists: Vec<List> = sources
        .iter()
        .filter(|(_, file)| file.has("Task List"))
        .filter(|(_, file)| file.get("Data Source", "Enabled").is_none_or(|on| on != "false"))
        .map(|(uid, file)| List {
            id: uid.clone(),
            name: file.get("Data Source", "DisplayName").filter(|name| !name.trim().is_empty()).unwrap_or_else(|| uid.clone()),
            colour: file.get("Task List", "Color").filter(|colour| colour.starts_with('#') && colour.len() == 7).unwrap_or_default(),
            // A list's contents may be read-only at its backend (a subscribed list): a write there is refused in EDS's
            // words.
            writable: true,
        })
        .collect();
    lists.sort_by_key(|list| list.name.to_lowercase());
    lists
}

/// A new task's UID: unique enough to never meet another, as libical's `e_util_generate_uid` makes one.
fn new_uid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    format!("{:016x}{:08x}@cera", hasher.finish(), std::process::id())
}

/// The host's own app for tasks, by its name and how it is started: Evolution's Tasks, else Endeavour; none in a
/// Flatpak, which cannot start the host's apps.
fn app() -> Option<(&'static str, &'static str, &'static [&'static str])> {
    if std::env::var_os("FLATPAK_ID").is_some() {
        return None;
    }
    let on_path = |program: &str| std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(program).is_file()));
    if on_path("evolution") {
        Some(("Evolution", "evolution", &["--component=tasks"]))
    } else if on_path("endeavour") {
        Some(("Endeavour", "endeavour", &[]))
    } else {
        None
    }
}

#[async_trait::async_trait]
impl cera_core::reminders::Store for EdsTasks {
    async fn access(&self) -> Access {
        if self.available().await { Access::Allowed } else { Access::Denied }
    }

    async fn ask(&self) -> Access {
        self.access().await
    }

    async fn lists(&self) -> Result<Vec<List>, String> {
        if !self.available().await {
            return Err(NOT_THERE.to_owned());
        }
        Ok(lists_of(&sources(self.bus().await?).await?))
    }

    async fn reminders(&self, _from: &jiff::Zoned, _to: &jiff::Zoned) -> Result<Vec<Reminder>, String> {
        let local = jiff::tz::TimeZone::system();
        let mut found = Vec::new();
        let mut texts = HashMap::new();
        for list in cera_core::reminders::Store::lists(self).await? {
            let objects = match self.objects(&list.id).await {
                Ok(objects) => objects,
                Err(problem) => {
                    tracing::warn!("a task list could not be read: {problem}");
                    continue;
                }
            };
            for text in objects {
                let Some((uid, mut reminder)) = reminder_text::read(&text, &list.id, &local) else { continue };
                if reminder.due.is_none() {
                    continue;
                }
                let id = id_of(&list.id, &uid);
                reminder.id = id.clone();
                texts.insert(id, text);
                found.push(reminder);
            }
        }
        locked(&self.texts).extend(texts);
        Ok(found)
    }

    async fn write(&self, reminder: &Reminder, before: &Reminder) -> Result<(), String> {
        let (list, uid) = parts(&before.id)?;
        let Some(text) = locked(&self.texts).get(&before.id).cloned() else { return Err(cera_core::reminders::GONE.to_owned()) };
        let now = jiff::Timestamp::now();
        if reminder.list != list {
            // Into another list: made there under the same UID, then taken from this one, as Evolution moves a task.
            let moved = reminder_text::write(&text, reminder, before, now);
            self.on_list(&reminder.list, "CreateObjects", &(vec![moved.clone()], 0_u32)).await?;
            self.on_list(list, "RemoveObjects", &(vec![(uid.to_owned(), String::new())], WHOLE, 0_u32)).await?;
            let mut texts = locked(&self.texts);
            texts.remove(&before.id);
            texts.insert(id_of(&reminder.list, uid), moved);
            return Ok(());
        }
        let written = reminder_text::write(&text, reminder, before, now);
        self.on_list(list, "ModifyObjects", &(vec![written.clone()], WHOLE, 0_u32)).await?;
        locked(&self.texts).insert(before.id.clone(), written);
        Ok(())
    }

    async fn make(&self, reminder: &Reminder) -> Result<String, String> {
        let uid = new_uid();
        let text = reminder_text::new_text(reminder, &uid, jiff::Timestamp::now());
        let answer = self.on_list(&reminder.list, "CreateObjects", &(vec![text.clone()], 0_u32)).await?;
        let uids: Vec<String> = answer.body().deserialize().map_err(eds)?;
        let uid = uids.into_iter().next().unwrap_or(uid);
        let id = id_of(&reminder.list, &uid);
        locked(&self.texts).insert(id.clone(), text);
        Ok(id)
    }

    async fn remove(&self, id: &str) -> Result<(), String> {
        let (list, uid) = parts(id)?;
        self.on_list(list, "RemoveObjects", &(vec![(uid.to_owned(), String::new())], WHOLE, 0_u32)).await?;
        locked(&self.texts).remove(id);
        Ok(())
    }

    async fn show(&self, _id: &str) -> Result<(), String> {
        let Some((name, program, args)) = app() else { return Err("No app for tasks on this computer".to_owned()) };
        std::process::Command::new(program).args(args).spawn().map(drop).map_err(|error| format!("{name} did not start: {error}"))
    }

    fn app(&self) -> Option<String> {
        app().map(|(name, _, _)| name.to_owned())
    }

    fn place(&self) -> &'static str {
        "On This Computer"
    }

    fn refused(&self) -> &'static str {
        REFUSED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(uid: &str, data: &str) -> (String, KeyFile) {
        (uid.to_owned(), KeyFile::read(data))
    }

    #[test]
    fn task_lists_are_found_with_their_colours() {
        let sources = [
            source("local", "[Data Source]\nDisplayName=On This Computer\nParent=\n"),
            source("system-task-list", "[Data Source]\nDisplayName=Personal\nEnabled=true\nParent=local\n\n[Task List]\nBackendName=local\nColor=#62a0ea\n"),
            source("system-calendar", "[Data Source]\nDisplayName=Personal\nParent=local\n\n[Calendar]\nBackendName=local\n"),
            source("off", "[Data Source]\nDisplayName=Old\nEnabled=false\nParent=local\n\n[Task List]\n"),
            source("work", "[Data Source]\nDisplayName=Errands\nParent=local\n\n[Task List]\nColor=blue\n"),
        ];
        let found = lists_of(&sources);
        assert_eq!(
            found,
            [
                List { id: "work".into(), name: "Errands".into(), colour: String::new(), writable: true },
                List { id: "system-task-list".into(), name: "Personal".into(), colour: "#62a0ea".into(), writable: true },
            ]
        );
    }

    #[test]
    fn a_tasks_id_is_its_lists_and_its_own() {
        assert_eq!(id_of("system-task-list", "abc@host/x"), "system-task-list/abc@host/x");
        assert_eq!(parts("system-task-list/abc@host/x"), Ok(("system-task-list", "abc@host/x")));
        assert!(new_uid().ends_with("@cera"));
    }
}
