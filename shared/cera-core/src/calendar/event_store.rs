//! The system's calendars through a store of records (EventKit on the Mac: docs/design/system-calendars.md, "On the
//! Mac"): the platform gives the store's plain operations ([`EventStore`], Swift's `SystemCalendars` through
//! cera-bridge), and this makes of them the two things the core asks of a system calendar:
//!
//! - [`RecordCalendar`], the events mirror's [`SystemCalendar`]: each copy a calendar Cera makes in the store's place
//!   for calendars kept on this computer alone ("On My Mac", EventKit's source of kind `local`) and nowhere else, so no
//!   decrypted event can reach a server (PRINCIPLES.md, 5). Where there is no such place, nothing is made. A record in
//!   the store carries no mark of Cera's, so which record holds which Proton event is kept in a mapping file per copy
//!   (`system-calendar/<key>.json` in Cera's data folder, 0600: IDs only, never an event's words). A write is staged,
//!   its new records noted in the file, then committed in one step, so a crash leaves the copy as it was or as it is
//!   after, and never a record the file does not know (which would be written twice).
//! - [`RecordCalendars`], the platform of the calendars synced in from the system (`crate::system_calendars`): the
//!   store's calendars, less Cera's own copies, and one calendar's events read over [`records::window`] into the
//!   iCalendar texts `sync_calendar_from_system` reads ([`records::texts_of`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::mirror::{Place, SystemCalendar, SystemError};
use super::records::{self, Fields, Occurrence, Read, Rule};
use crate::system_calendars::{Calendars, Source};
use crate::system_contacts::Access;

/// A calendar of the store's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreCalendar {
    pub id: String,
    pub name: String,
    /// Where it lives, in the store's words ("On My Mac", "iCloud"), or empty.
    pub place: String,
}

/// One occurrence the store lists in a span of time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The store's ID of the event (EventKit's `calendarItemIdentifier`).
    pub item: String,
    /// Its UID, one for a series and its changed occurrences.
    pub uid: String,
    /// The moment the rule gave it (EventKit's `occurrenceDate`), seconds since 1970.
    pub occurrence: i64,
    /// Changed from what its series says (EventKit's `isDetached`).
    pub detached: bool,
    /// Of a repeating event.
    pub repeats: bool,
    pub fields: Fields,
}

/// A repeating event's series as the store keeps it: its first occurrence's fields, and its rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Master {
    pub item: String,
    pub fields: Fields,
    pub rules: Vec<Rule>,
}

/// A colour as the store takes it: red, green and blue from 0 to 1.
pub type Rgb = (f64, f64, f64);

/// The store's plain operations, one platform's. Each may be slow and runs on the caller's task; nothing here decides.
#[async_trait::async_trait]
pub trait EventStore: Send + Sync {
    /// Whether the person lets Cera read and write the store's calendars, without asking.
    async fn access(&self) -> Access;
    /// Asks the person (the system's question, the first time only), and says what they let.
    async fn ask(&self) -> Access;
    /// The computer's own zone, as IANA names it.
    async fn local_zone(&self) -> String;
    /// Whether the store has a place for calendars kept on this computer alone (EventKit's source of kind `local`,
    /// found by its kind and never by its name).
    async fn local_source(&self) -> bool;
    /// Every calendar of events the store has.
    async fn calendars(&self) -> Result<Vec<StoreCalendar>, String>;
    /// Makes a calendar in the place for calendars kept on this computer alone, and nowhere else; an error where there
    /// is none. Gives its ID.
    async fn make_calendar(&self, name: &str, color: Rgb) -> Result<String, String>;
    /// Names and colours the calendar `id`; false where it is gone.
    async fn style_calendar(&self, id: &str, name: &str, color: Rgb) -> Result<bool, String>;
    /// Takes the calendar `id` away, with its events. Gone already is no error.
    async fn remove_calendar(&self, id: &str) -> Result<(), String>;
    /// Which of `items` the calendar holds; none where the calendar is gone.
    async fn present(&self, calendar: &str, items: Vec<String>) -> Result<Vec<String>, String>;
    /// Stages, uncommitted, the removal of `removes` (each with all its occurrences) and each of `writes` as a new
    /// event in `calendar`; gives the new events' IDs as far as the store knows them before the commit.
    async fn stage(&self, calendar: &str, writes: Vec<(Fields, Option<Rule>)>, removes: Vec<String>) -> Result<Vec<String>, String>;
    /// Commits what is staged, in one step; gives the staged writes' IDs, in order.
    async fn commit(&self) -> Result<Vec<String>, String>;
    /// Forgets what is staged.
    async fn reset(&self);
    /// In one step: the occurrences of the series `item` at `exceptions` taken away, and those of `changed` changed.
    async fn amend(&self, calendar: &str, item: &str, exceptions: Vec<i64>, changed: Vec<Occurrence>) -> Result<(), String>;
    /// The occurrences of the calendar's events from `from` to `to` (seconds since 1970; at most
    /// [`records::SPAN`]).
    async fn occurrences(&self, calendar: &str, from: i64, to: i64) -> Result<Vec<Listed>, String>;
    /// The series of the repeating events `items`.
    async fn masters(&self, items: Vec<String>) -> Result<Vec<Master>, String>;
}

/// A colour `#rrggbb` as the store takes it; grey where it cannot be read.
pub fn rgb(color: &str) -> Rgb {
    let hex = color.trim().trim_start_matches('#');
    let part = |at: usize| hex.get(at..at + 2).and_then(|part| u8::from_str_radix(part, 16).ok()).map(|value| f64::from(value) / 255.0);
    match (part(0), part(2), part(4)) {
        (Some(red), Some(green), Some(blue)) if hex.len() == 6 => (red, green, blue),
        _ => (0.5, 0.5, 0.5),
    }
}

/// The folder, in Cera's data folder, of the copies' mapping files and their backups.
pub const FOLDER: &str = "system-calendar";

/// Which record holds which Proton event, in one copy.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Mapping {
    /// The store's ID of the copy's calendar.
    calendar: String,
    /// By Proton event ID.
    events: BTreeMap<String, Entry>,
    /// Records staged and not yet known to be committed, by Proton event ID.
    #[serde(default)]
    staged: BTreeMap<String, Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    /// The record: the event's own, or its series' for a changed occurrence.
    item: String,
    /// The occurrence a changed occurrence is, by the moment its series' rule gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<i64>,
}

impl Mapping {
    fn items(&self) -> Vec<String> {
        let items: BTreeSet<String> = self.events.values().chain(self.staged.values()).map(|entry| entry.item.clone()).collect();
        items.into_iter().collect()
    }
}

fn is_key(name: &str) -> bool {
    name.split_once('-').is_some_and(|(account, calendar)| {
        !account.is_empty() && !calendar.is_empty() && name.chars().all(|character| character.is_ascii_hexdigit() || character == '-')
    })
}

fn wrong(error: impl std::fmt::Display) -> SystemError {
    SystemError(error.to_string())
}

/// The events mirror's copies in a store of records, in calendars of the computer's own place alone.
pub struct RecordCalendar {
    store: Arc<dyn EventStore>,
    folder: PathBuf,
    /// One write at a time: a stage and its commit are never crossed by another account's.
    writing: tokio::sync::Mutex<()>,
    /// Held to make a copy's calendar and note it in its mapping, and to list the calendars that are not copies, so a
    /// calendar just made is never offered as one of the computer's own.
    making: tokio::sync::RwLock<()>,
}

impl RecordCalendar {
    /// The copies of a process whose data folder is `data`.
    pub fn new(data: &Path, store: Arc<dyn EventStore>) -> Arc<Self> {
        Arc::new(Self { store, folder: data.join(FOLDER), writing: tokio::sync::Mutex::new(()), making: tokio::sync::RwLock::new(()) })
    }

    pub fn store(&self) -> &Arc<dyn EventStore> {
        &self.store
    }

    fn file(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.json"))
    }

    fn load(&self, key: &str) -> Result<Option<Mapping>, SystemError> {
        match std::fs::read(self.file(key)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(wrong),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(wrong(error)),
        }
    }

    /// Writes the mapping whole, a new file renamed over the old, the folder 0700 and the file 0600.
    fn save(&self, key: &str, mapping: &Mapping) -> Result<(), SystemError> {
        let bytes = serde_json::to_vec(mapping).map_err(wrong)?;
        write_private(&self.folder, &self.file(key), &bytes)
    }

    /// Whether the store lets the mirror write, and why not: the person's leave, and a place kept on this computer.
    pub async fn unavailable(&self) -> Option<String> {
        match self.store.access().await {
            Access::Allowed => {}
            Access::NotAsked => return Some(crate::system_calendars::NOT_ASKED.to_owned()),
            Access::Denied => return Some(crate::system_calendars::DENIED.to_owned()),
        }
        if !self.store.local_source().await {
            return Some(crate::system_calendars::NO_LOCAL.to_owned());
        }
        None
    }

    /// The store's IDs of Cera's own copies, never offered to be synced into Proton.
    pub fn own_calendars(&self) -> HashSet<String> {
        let Ok(entries) = std::fs::read_dir(&self.folder) else { return HashSet::new() };
        entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().strip_suffix(".json").map(str::to_owned)?;
                is_key(&name).then_some(name)
            })
            .filter_map(|key| self.load(&key).ok().flatten().map(|mapping| mapping.calendar))
            .filter(|calendar| !calendar.is_empty())
            .collect()
    }

    /// Folds what was staged into the mapping: a staged record that is there was committed and takes its event's
    /// place (the record before it, if still there, to be taken away); one that is not there never was.
    async fn settle(&self, mapping: &mut Mapping) -> Result<Vec<String>, SystemError> {
        if mapping.staged.is_empty() {
            return Ok(Vec::new());
        }
        let present: HashSet<String> = self.store.present(&mapping.calendar, mapping.items()).await.map_err(SystemError)?.into_iter().collect();
        let mut stale = Vec::new();
        for (id, entry) in std::mem::take(&mut mapping.staged) {
            if !present.contains(&entry.item) {
                continue;
            }
            if let Some(before) = mapping.events.insert(id, entry.clone())
                && before.item != entry.item
                && present.contains(&before.item)
            {
                stale.push(before.item);
            }
        }
        Ok(stale)
    }

    async fn local(&self) -> TimeZone {
        TimeZone::get(&self.store.local_zone().await).unwrap_or_else(|_| TimeZone::system())
    }
}

/// Writes `bytes` to `file` whole: a new file beside it renamed over it, the folder 0700 and the file 0600.
fn write_private(folder: &Path, file: &Path, bytes: &[u8]) -> Result<(), SystemError> {
    use std::io::Write as _;
    std::fs::create_dir_all(folder).map_err(wrong)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).map_err(wrong)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let new = file.with_extension("new");
    let mut out = options.open(&new).map_err(wrong)?;
    out.write_all(bytes).map_err(wrong)?;
    out.sync_all().map_err(wrong)?;
    std::fs::rename(&new, file).map_err(wrong)
}

#[async_trait::async_trait]
impl SystemCalendar for RecordCalendar {
    async fn held(&self, key: &str) -> Result<HashSet<String>, SystemError> {
        let Some(mapping) = self.load(key)? else { return Ok(HashSet::new()) };
        if mapping.calendar.is_empty() {
            return Ok(HashSet::new());
        }
        let present: HashSet<String> = self.store.present(&mapping.calendar, mapping.items()).await.map_err(SystemError)?.into_iter().collect();
        Ok(mapping
            .events
            .iter()
            .chain(mapping.staged.iter())
            .filter(|(_, entry)| present.contains(&entry.item))
            .map(|(id, _)| id.clone())
            .collect())
    }

    async fn put(&self, place: &Place, put: Vec<(String, String)>, remove: &[String]) -> Result<(), SystemError> {
        let _writing = self.writing.lock().await;
        let mut mapping = self.load(&place.key)?.unwrap_or_default();
        let color = rgb(&place.color);
        let there = !mapping.calendar.is_empty() && self.store.style_calendar(&mapping.calendar, &place.name, color).await.map_err(SystemError)?;
        if !there {
            // Made in the computer's own place, never anywhere else; the mapping notes it at once.
            let _making = self.making.write().await;
            mapping = Mapping { calendar: self.store.make_calendar(&place.name, color).await.map_err(SystemError)?, ..Mapping::default() };
            self.save(&place.key, &mapping)?;
        }
        let mut removes = self.settle(&mut mapping).await?;
        let local = self.local().await;
        let (groups, unwritten) = records::written_of(&put, &local);
        for each in &unwritten {
            tracing::warn!(why = %each.why, "an event was not copied in full to the system's calendar");
        }

        // What goes: each removed event's record, and the record before of each event written again. A changed
        // occurrence that goes while its series stays is taken out of the series.
        let rewritten: HashSet<&str> = groups.iter().flat_map(|group| group.parts.iter().map(|(id, _)| id.as_str())).collect();
        let kept_series: HashSet<String> = groups.iter().filter_map(|group| group.parts.first()).filter_map(|(id, _)| mapping.events.get(id)).map(|entry| entry.item.clone()).collect();
        let mut taken_out: HashMap<String, Vec<i64>> = HashMap::new();
        for id in remove {
            let Some(entry) = mapping.events.remove(id) else { continue };
            match entry.at {
                Some(at) if !kept_series.contains(&entry.item) => taken_out.entry(entry.item).or_default().push(at),
                Some(_) => {}
                None => removes.push(entry.item),
            }
        }
        for id in &rewritten {
            if let Some(entry) = mapping.events.remove(*id) {
                removes.push(entry.item);
            }
        }
        removes.sort();
        removes.dedup();
        // A record going whole needs no occurrence taken out of it.
        taken_out.retain(|item, _| !removes.contains(item));

        if !groups.is_empty() || !removes.is_empty() {
            let writes = groups.iter().map(|group| (group.written.fields.clone(), group.written.rule.clone())).collect();
            let staged = match self.store.stage(&mapping.calendar, writes, removes).await {
                Ok(staged) => staged,
                Err(why) => {
                    self.store.reset().await;
                    return Err(SystemError(why));
                }
            };
            // Noted before the commit: a crash after it finds them there, one before it finds them not.
            for (group, item) in groups.iter().zip(&staged) {
                for (id, at) in &group.parts {
                    if !item.is_empty() {
                        mapping.staged.insert(id.clone(), Entry { item: item.clone(), at: *at });
                    }
                }
            }
            self.save(&place.key, &mapping)?;
            let committed = match self.store.commit().await {
                Ok(committed) => committed,
                Err(why) => {
                    self.store.reset().await;
                    mapping.staged.clear();
                    self.save(&place.key, &mapping)?;
                    return Err(SystemError(why));
                }
            };
            mapping.staged.clear();
            for (group, item) in groups.iter().zip(&committed) {
                for (id, at) in &group.parts {
                    mapping.events.insert(id.clone(), Entry { item: item.clone(), at: *at });
                }
            }
            self.save(&place.key, &mapping)?;
            for (group, item) in groups.iter().zip(&committed) {
                let written = &group.written;
                if written.rule.is_some() && (!written.exceptions.is_empty() || !written.changed.is_empty()) {
                    self.store.amend(&mapping.calendar, item, written.exceptions.clone(), written.changed.clone()).await.map_err(SystemError)?;
                }
            }
        }
        for (item, exceptions) in taken_out {
            self.store.amend(&mapping.calendar, &item, exceptions, Vec::new()).await.map_err(SystemError)?;
        }
        Ok(())
    }

    async fn back_up(&self, place: &Place, ids: &[String]) -> Result<String, SystemError> {
        let mapping = self.load(&place.key)?.unwrap_or_default();
        let items: HashSet<String> = ids.iter().filter_map(|id| mapping.events.get(id)).map(|entry| entry.item.clone()).collect();
        let local = self.local().await;
        let now = jiff::Timestamp::now().as_second();
        let (texts, _) = read_calendar(self.store.as_ref(), &mapping.calendar, now, &local, Some(&items)).await.map_err(SystemError)?;
        let name = if place.name.trim().is_empty() { "Calendar".to_owned() } else { place.name.replace(['/', '\\', ':'], "-") };
        let at = jiff::Zoned::now().strftime("%Y-%m-%d %H%M%S").to_string();
        let folder = self.folder.join("backups");
        let file = folder.join(format!("{name} {at}.ics"));
        let mut text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cera//Cera//EN\r\n".to_owned();
        for each in texts {
            text.push_str(&each);
        }
        text.push_str("END:VCALENDAR\r\n");
        write_private(&folder, &file, text.as_bytes())?;
        Ok(file.display().to_string())
    }

    async fn clear(&self, key: &str) -> Result<(), SystemError> {
        let _writing = self.writing.lock().await;
        if let Some(mapping) = self.load(key)?
            && !mapping.calendar.is_empty()
        {
            self.store.remove_calendar(&mapping.calendar).await.map_err(SystemError)?;
            tracing::info!("a calendar left the system's calendar");
        }
        match std::fs::remove_file(self.file(key)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(wrong(error)),
        }
    }

    async fn copies(&self) -> Result<Vec<String>, SystemError> {
        let entries = match std::fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(wrong(error)),
        };
        let mut keys: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_string_lossy().strip_suffix(".json").map(str::to_owned))
            .filter(|name| is_key(name))
            .collect();
        keys.sort();
        Ok(keys)
    }

    fn series_whole(&self) -> bool {
        true
    }
}

/// One calendar of the store read whole over the window at `now` (only the events `only`, where given), as
/// iCalendar texts, and the UIDs of the series whose deleted occurrences could not be found, with why.
async fn read_calendar(
    store: &dyn EventStore,
    calendar: &str,
    now: i64,
    local: &TimeZone,
    only: Option<&HashSet<String>>,
) -> Result<(Vec<String>, Vec<(String, String)>), String> {
    let spans = records::window(now);
    let (from, to) = (spans.first().map_or(0, |span| span.0), spans.last().map_or(0, |span| span.1));
    // A repeating event by its UID (its changed occurrences may be records of their own), one alone by its record.
    let mut series: BTreeMap<String, Vec<Listed>> = BTreeMap::new();
    let mut alone: BTreeMap<String, Listed> = BTreeMap::new();
    for (span_from, span_to) in spans {
        for listed in store.occurrences(calendar, span_from, span_to).await? {
            if only.is_some_and(|only| !only.contains(&listed.item)) {
                continue;
            }
            if listed.repeats || listed.detached {
                series.entry(listed.uid.clone()).or_default().push(listed);
            } else {
                alone.entry(listed.item.clone()).or_insert(listed);
            }
        }
    }
    let wanted: Vec<String> = series
        .values()
        .filter_map(|each| each.iter().find(|listed| !listed.detached).or_else(|| each.first()).map(|listed| listed.item.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let masters: HashMap<String, Master> = if wanted.is_empty() { HashMap::new() } else { store.masters(wanted).await?.into_iter().map(|master| (master.item.clone(), master)).collect() };
    let mut reads = Vec::new();
    for listed in alone.into_values() {
        reads.push(Read { id: listed.item, uid: listed.uid, fields: listed.fields, rules: Vec::new(), listed: BTreeSet::new(), changed: Vec::new() });
    }
    for (uid, occurrences) in series {
        // Its series not found: the calendar is not read at all, so no occurrence is taken for one deleted.
        let Some(master) = occurrences.iter().find_map(|listed| masters.get(&listed.item)) else {
            let title = occurrences.first().map(|listed| listed.fields.title.clone()).unwrap_or_default();
            return Err(format!("the repeating event “{title}” could not be read"));
        };
        let mut read = Read { id: master.item.clone(), uid, fields: master.fields.clone(), rules: master.rules.clone(), listed: BTreeSet::new(), changed: Vec::new() };
        let mut changed: BTreeMap<i64, Occurrence> = BTreeMap::new();
        for listed in occurrences {
            read.listed.insert(listed.occurrence);
            if listed.detached {
                changed.insert(listed.occurrence, Occurrence { original: listed.occurrence, fields: listed.fields });
            }
        }
        read.changed = changed.into_values().collect();
        reads.push(read);
    }
    Ok(records::texts_of(&reads, from, to, local))
}

/// The calendars synced in from a store of records.
pub struct RecordCalendars {
    mirror: Arc<RecordCalendar>,
}

impl RecordCalendars {
    /// Over the same store as the mirror's copies `mirror`, which are never offered.
    pub fn new(mirror: Arc<RecordCalendar>) -> Arc<Self> {
        Arc::new(Self { mirror })
    }
}

#[async_trait::async_trait]
impl Calendars for RecordCalendars {
    async fn access(&self) -> Access {
        self.mirror.store.access().await
    }

    async fn ask(&self) -> Access {
        self.mirror.store.ask().await
    }

    async fn calendars(&self) -> Result<Vec<Source>, String> {
        let _making = self.mirror.making.read().await;
        let own = self.mirror.own_calendars();
        Ok(self
            .mirror
            .store
            .calendars()
            .await?
            .into_iter()
            .filter(|calendar| !own.contains(&calendar.id))
            .map(|calendar| Source { id: calendar.id, name: calendar.name, place: calendar.place })
            .collect())
    }

    async fn events(&self, calendar: &str) -> Result<Vec<String>, String> {
        let local = self.mirror.local().await;
        let now = jiff::Timestamp::now().as_second();
        let (texts, unread) = read_calendar(self.mirror.store.as_ref(), calendar, now, &local, None).await?;
        // A series read in part would lose occurrences in Proton: the calendar is then not read at all.
        if let Some((_, why)) = unread.first() {
            return Err(format!("an event could not be read: {why}"));
        }
        Ok(texts)
    }
}
