//! The Mac's system calendars in the core (`cera_core::calendar::event_store`; ROADMAP.md, MP2; docs/design/system-calendars.md,
//! "On the Mac"), with a store of records standing for EventKit: the events mirror writes only into a calendar of its
//! own in the store's place for calendars kept on this computer, knows its records by a file of IDs, writes a series
//! whole and never writes a record twice; and a calendar of the store's reaches Proton as the import sends it, an
//! occurrence the store no longer lists made an `EXDATE`.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cera_core::calendar::event_store::{EventStore, Listed, Master, RecordCalendar, RecordCalendars, Rgb, StoreCalendar};
use cera_core::calendar::from_system::proton_uid;
use cera_core::calendar::mirror::{self, Place, SystemCalendar};
use cera_core::calendar::records::{Fields, Frequency, Occurrence, Rule, WeekDay};
use cera_core::system_calendars::Calendars;
use cera_core::system_contacts::Access;

use crate::calendar::{CALENDAR, calendar};
use crate::calendars_from_system::{SOURCE, sync, synced_account};
use crate::system_calendar::with_an_event;

/// One event of the store's: its calendar, fields, rule, the occurrences taken out and those changed.
#[derive(Clone, Debug)]
pub(crate) struct Record {
    pub(crate) calendar: String,
    pub(crate) fields: Fields,
    pub(crate) rule: Option<Rule>,
    pub(crate) exceptions: Vec<i64>,
    pub(crate) changed: Vec<Occurrence>,
}

/// What is staged: the calendar, the writes with their new IDs, and the removals.
type Staged = (String, Vec<(String, Fields, Option<Rule>)>, Vec<String>);

#[derive(Default)]
struct Kept {
    /// By ID: name, and whether it is in the place for calendars kept on this computer.
    calendars: BTreeMap<String, (String, bool)>,
    records: BTreeMap<String, Record>,
    staged: Option<Staged>,
    next: usize,
    commits_to_fail: usize,
    stages: usize,
    /// What a calendar lists, for reading.
    listed: BTreeMap<String, Vec<Listed>>,
    masters: BTreeMap<String, Master>,
}

/// EventKit in memory.
pub(crate) struct FakeStore {
    kept: Mutex<Kept>,
    pub(crate) local: AtomicBool,
    pub(crate) access: Mutex<Access>,
}

impl Default for FakeStore {
    fn default() -> Self {
        Self { kept: Mutex::default(), local: AtomicBool::new(true), access: Mutex::new(Access::Allowed) }
    }
}

impl FakeStore {
    pub(crate) fn calendars_now(&self) -> BTreeMap<String, (String, bool)> {
        self.kept.lock().unwrap().calendars.clone()
    }

    pub(crate) fn records_in(&self, calendar: &str) -> Vec<Record> {
        self.kept.lock().unwrap().records.values().filter(|record| record.calendar == calendar).cloned().collect()
    }

    fn stages(&self) -> usize {
        self.kept.lock().unwrap().stages
    }

    /// A calendar of the person's own, with what it lists.
    pub(crate) fn with_calendar(&self, id: &str, name: &str, listed: Vec<Listed>, masters: Vec<Master>) {
        let mut kept = self.kept.lock().unwrap();
        kept.calendars.insert(id.to_owned(), (name.to_owned(), true));
        kept.listed.insert(id.to_owned(), listed);
        kept.masters.extend(masters.into_iter().map(|master| (master.item.clone(), master)));
    }

    pub(crate) fn lists(&self, id: &str, listed: Vec<Listed>) {
        self.kept.lock().unwrap().listed.insert(id.to_owned(), listed);
    }

    fn deleted_by_the_person(&self, calendar: &str) {
        let mut kept = self.kept.lock().unwrap();
        kept.calendars.remove(calendar);
        kept.records.retain(|_, record| record.calendar != calendar);
    }
}

#[async_trait::async_trait]
impl EventStore for FakeStore {
    async fn access(&self) -> Access {
        *self.access.lock().unwrap()
    }
    async fn ask(&self) -> Access {
        let mut access = self.access.lock().unwrap();
        if *access == Access::NotAsked {
            *access = Access::Allowed;
        }
        *access
    }
    async fn local_zone(&self) -> String {
        "Europe/Berlin".to_owned()
    }
    async fn local_source(&self) -> bool {
        self.local.load(Ordering::SeqCst)
    }
    async fn calendars(&self) -> Result<Vec<StoreCalendar>, String> {
        let kept = self.kept.lock().unwrap();
        Ok(kept.calendars.iter().map(|(id, (name, _))| StoreCalendar { id: id.clone(), name: name.clone(), place: "On My Mac".to_owned() }).collect())
    }
    async fn make_calendar(&self, name: &str, _color: Rgb) -> Result<String, String> {
        if !self.local.load(Ordering::SeqCst) {
            return Err("there is no place for calendars kept on this Mac".to_owned());
        }
        let mut kept = self.kept.lock().unwrap();
        kept.next += 1;
        let id = format!("cal-{}", kept.next);
        kept.calendars.insert(id.clone(), (name.to_owned(), true));
        Ok(id)
    }
    async fn style_calendar(&self, id: &str, name: &str, _color: Rgb) -> Result<bool, String> {
        let mut kept = self.kept.lock().unwrap();
        Ok(kept.calendars.get_mut(id).map(|calendar| calendar.0 = name.to_owned()).is_some())
    }
    async fn remove_calendar(&self, id: &str) -> Result<(), String> {
        self.deleted_by_the_person(id);
        Ok(())
    }
    async fn present(&self, calendar: &str, items: Vec<String>) -> Result<Vec<String>, String> {
        let kept = self.kept.lock().unwrap();
        Ok(items.into_iter().filter(|item| kept.records.get(item).is_some_and(|record| record.calendar == calendar)).collect())
    }
    async fn stage(&self, calendar: &str, writes: Vec<(Fields, Option<Rule>)>, removes: Vec<String>) -> Result<Vec<String>, String> {
        let mut kept = self.kept.lock().unwrap();
        kept.stages += 1;
        let mut staged = Vec::new();
        for (fields, rule) in writes {
            kept.next += 1;
            staged.push((format!("ek-{}", kept.next), fields, rule));
        }
        let ids = staged.iter().map(|(id, _, _)| id.clone()).collect();
        kept.staged = Some((calendar.to_owned(), staged, removes));
        Ok(ids)
    }
    async fn commit(&self) -> Result<Vec<String>, String> {
        let mut kept = self.kept.lock().unwrap();
        if kept.commits_to_fail > 0 {
            kept.commits_to_fail -= 1;
            return Err("the store is busy".to_owned());
        }
        let Some((calendar, writes, removes)) = kept.staged.take() else { return Ok(Vec::new()) };
        for item in removes {
            kept.records.remove(&item);
        }
        let mut ids = Vec::new();
        for (id, fields, rule) in writes {
            kept.records.insert(id.clone(), Record { calendar: calendar.clone(), fields, rule, exceptions: Vec::new(), changed: Vec::new() });
            ids.push(id);
        }
        Ok(ids)
    }
    async fn reset(&self) {
        self.kept.lock().unwrap().staged = None;
    }
    async fn amend(&self, _calendar: &str, item: &str, exceptions: Vec<i64>, changed: Vec<Occurrence>) -> Result<(), String> {
        let mut kept = self.kept.lock().unwrap();
        let record = kept.records.get_mut(item).ok_or("no such event")?;
        record.exceptions.extend(exceptions);
        record.changed.extend(changed);
        Ok(())
    }
    async fn occurrences(&self, calendar: &str, from: i64, to: i64) -> Result<Vec<Listed>, String> {
        let kept = self.kept.lock().unwrap();
        Ok(kept.listed.get(calendar).into_iter().flatten().filter(|listed| listed.occurrence >= from && listed.occurrence < to).cloned().collect())
    }
    async fn masters(&self, items: Vec<String>) -> Result<Vec<Master>, String> {
        let kept = self.kept.lock().unwrap();
        Ok(items.iter().filter_map(|item| kept.masters.get(item).cloned()).collect())
    }
}

fn berlin(text: &str) -> i64 {
    let civil: jiff::civil::DateTime = text.parse().expect("a time");
    civil.to_zoned(jiff::tz::TimeZone::get("Europe/Berlin").expect("a zone")).expect("placed").timestamp().as_second()
}

/// The mirror's copy is a calendar of its own, in the place for calendars kept on this Mac alone; its records are
/// known by a file of IDs that holds none of an event's words; a pass with nothing changed writes nothing; a copy the
/// person deleted is made again; a calendar turned off leaves, with its file.
#[tokio::test(flavor = "multi_thread")]
async fn the_mirror_writes_only_into_a_calendar_of_its_own_on_this_mac() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let store = Arc::new(FakeStore::default());
    store.with_calendar("home", "Home", Vec::new(), Vec::new());
    let copies = RecordCalendar::new(&fake.paths().data, store.clone());
    let mut mirror = account.system_mirror(copies.clone()).await.expect("a mirror");
    let key = mirror::place_key(&account.user_id, CALENDAR);

    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    let pass = mirror.pass().await.expect("a pass");
    assert_eq!(pass.copies, [(CALENDAR.to_owned(), 1)], "{pass:?}");
    let calendars = store.calendars_now();
    assert_eq!(calendars.len(), 2, "the person's and Cera's own: {calendars:?}");
    let (own, (name, local)) = calendars.iter().find(|(id, _)| *id != "home").expect("Cera's own");
    assert_eq!((name.as_str(), *local), ("My calendar", true));
    assert!(store.records_in("home").is_empty(), "nothing in the person's calendar");
    let records = store.records_in(own);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].fields.title, "Lab review");
    assert!(records[0].fields.alarms.is_empty(), "no reminders");

    let file = fake.paths().data.join("system-calendar").join(format!("{key}.json"));
    let text = std::fs::read_to_string(&file).expect("the mapping");
    assert!(!text.contains("Lab review"), "IDs only: {text}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).expect("there").permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(copies.copies().await.expect("listed"), std::slice::from_ref(&key));
    assert_eq!(copies.own_calendars(), HashSet::from([own.clone()]));

    let stages = store.stages();
    for _ in 0..3 {
        mirror.pass().await.expect("a pass");
    }
    assert_eq!(store.stages(), stages, "in step, nothing written again");

    store.deleted_by_the_person(own);
    mirror.pass().await.expect("a pass");
    let calendars = store.calendars_now();
    let (again, _) = calendars.iter().find(|(id, _)| *id != "home").expect("made again");
    assert_eq!(store.records_in(again).len(), 1, "with its event");

    account.choose_system_calendar(CALENDAR, false).await.expect("left out");
    mirror.pass().await.expect("a pass");
    assert_eq!(store.calendars_now().keys().collect::<Vec<_>>(), ["home"], "Cera's calendar gone, the person's kept");
    assert!(!file.exists(), "its file gone");
}

/// A Mac with no calendars kept on it alone gets no copy anywhere: the pass says why, and nothing is made.
#[tokio::test(flavor = "multi_thread")]
async fn with_no_calendars_kept_on_this_mac_nothing_is_written_anywhere() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let store = Arc::new(FakeStore::default());
    store.local.store(false, Ordering::SeqCst);
    store.with_calendar("icloud", "Home", Vec::new(), Vec::new());
    let copies = RecordCalendar::new(&fake.paths().data, store.clone());
    assert_eq!(copies.unavailable().await.as_deref(), Some(cera_core::system_calendars::NO_LOCAL));
    let mut mirror = account.system_mirror(copies).await.expect("a mirror");
    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    let pass = mirror.pass().await.expect("a pass");
    assert!(pass.unavailable.is_some(), "{pass:?}");
    assert_eq!(store.calendars_now().len(), 1, "nothing made");
    assert!(store.records_in("icloud").is_empty(), "nothing written into another calendar");
}

/// A write the store does not commit leaves the copy as it was, and the next pass writes the event once.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_cut_short_is_never_written_twice() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let store = Arc::new(FakeStore::default());
    let copies = RecordCalendar::new(&fake.paths().data, store.clone());
    let mut mirror = account.system_mirror(copies).await.expect("a mirror");
    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    store.kept.lock().unwrap().commits_to_fail = 1;
    let pass = mirror.pass().await.expect("a pass");
    assert!(pass.unavailable.is_some(), "{pass:?}");
    let (own, _) = store.calendars_now().into_iter().next().expect("the calendar made");
    assert!(store.records_in(&own).is_empty(), "nothing committed");
    mirror.pass().await.expect("a pass");
    mirror.pass().await.expect("a pass");
    assert_eq!(store.records_in(&own).len(), 1, "written once");
}

const SERIES: &str = "BEGIN:VEVENT\r\nUID:weekly@proton.me\r\nDTSTAMP:20270101T000000Z\r\nDTSTART;TZID=Europe/Berlin:20270104T090000\r\n\
    DTEND;TZID=Europe/Berlin:20270104T100000\r\nSUMMARY:Stand-up\r\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=6\r\n\
    EXDATE;TZID=Europe/Berlin:20270111T090000\r\nEND:VEVENT\r\n";

const MOVED: &str = "BEGIN:VEVENT\r\nUID:weekly@proton.me\r\nDTSTAMP:20270101T000000Z\r\nRECURRENCE-ID;TZID=Europe/Berlin:20270118T090000\r\n\
    DTSTART;TZID=Europe/Berlin:20270118T140000\r\nDTEND;TZID=Europe/Berlin:20270118T150000\r\nSUMMARY:Stand-up (moved)\r\nEND:VEVENT\r\n";

/// A repeating event is one record with its rule, its deleted occurrence taken out and its moved one changed; written
/// again, the old record goes; a moved occurrence that goes while its series stays is taken out of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_series_is_one_record_with_its_exceptions_and_moved_occurrence() {
    let folder = tempfile::tempdir().expect("a folder");
    let store = Arc::new(FakeStore::default());
    let copies = RecordCalendar::new(folder.path(), store.clone());
    assert!(copies.series_whole(), "the mirror hands a series over whole");
    let place = Place { key: "0011223344556677-8899aabbccddeeff".into(), name: "Work".into(), color: "#273EB2".into() };
    copies.put(&place, vec![("s".into(), SERIES.into()), ("o".into(), MOVED.into())], &[]).await.expect("put");
    let (own, _) = store.calendars_now().into_iter().next().expect("made");
    let records = store.records_in(&own);
    assert_eq!(records.len(), 1, "one record for the series");
    let series = &records[0];
    assert_eq!(series.rule.as_ref().map(|rule| (rule.frequency, rule.count)), Some((Frequency::Weekly, Some(6))));
    assert_eq!(series.exceptions, [berlin("2027-01-11T09:00:00")]);
    assert_eq!(series.changed.len(), 1);
    assert_eq!(series.changed[0].original, berlin("2027-01-18T09:00:00"));
    assert_eq!(series.changed[0].fields.title, "Stand-up (moved)");
    assert_eq!(copies.held(&place.key).await.expect("held"), HashSet::from(["s".to_owned(), "o".to_owned()]));

    let renamed = SERIES.replace("SUMMARY:Stand-up", "SUMMARY:Stand-up, renamed");
    copies.put(&place, vec![("s".into(), renamed), ("o".into(), MOVED.into())], &[]).await.expect("put again");
    let records = store.records_in(&own);
    assert_eq!(records.len(), 1, "the old record gone");
    assert_eq!(records[0].fields.title, "Stand-up, renamed");

    copies.put(&place, Vec::new(), &["o".to_owned()]).await.expect("the moved one gone");
    let records = store.records_in(&own);
    assert_eq!(records.len(), 1, "the series stays");
    assert!(records[0].exceptions.contains(&berlin("2027-01-18T09:00:00")), "the occurrence taken out: {:?}", records[0].exceptions);

    copies.clear(&place.key).await.expect("cleared");
    assert!(store.calendars_now().is_empty());
    assert!(copies.copies().await.expect("listed").is_empty());
}

fn weekly_rule() -> Rule {
    Rule {
        frequency: Frequency::Weekly,
        interval: 1,
        count: Some(4),
        until: None,
        days_of_week: vec![WeekDay { weekday: 2, week: 0 }],
        days_of_month: vec![],
        months: vec![],
        weeks_of_year: vec![],
        days_of_year: vec![],
        set_positions: vec![],
        first_weekday: 0,
    }
}

fn timed(title: &str, start: &str, end: &str) -> Fields {
    Fields { title: title.into(), start: berlin(start), end: berlin(end), zone: Some("Europe/Berlin".into()), ..Fields::default() }
}

fn occurrence(item: &str, uid: &str, at: &str, detached: bool, repeats: bool, fields: Fields) -> Listed {
    Listed { item: item.into(), uid: uid.into(), occurrence: berlin(at), detached, repeats, fields }
}

/// A weekly series of four Mondays, the second deleted in Calendar and the third moved to the afternoon, and a single
/// event, as the store lists them.
pub(crate) fn macs_calendar(deleted_too: bool) -> (Vec<Listed>, Vec<Master>) {
    let series = timed("Stand-up", "2027-01-04T09:00:00", "2027-01-04T10:00:00");
    let mut listed = vec![
        occurrence("ek-series", "mac-weekly", "2027-01-04T09:00:00", false, true, series.clone()),
        occurrence("ek-series", "mac-weekly", "2027-01-18T09:00:00", true, true, timed("Stand-up (late)", "2027-01-18T15:00:00", "2027-01-18T16:00:00")),
        occurrence("ek-single", "mac-single", "2027-01-06T12:00:00", false, false, timed("Lunch", "2027-01-06T12:00:00", "2027-01-06T13:00:00")),
    ];
    if !deleted_too {
        listed.push(occurrence("ek-series", "mac-weekly", "2027-01-25T09:00:00", false, true, series.clone()));
    }
    (listed, vec![Master { item: "ek-series".into(), fields: series, rules: vec![weekly_rule()] }])
}

/// The Mac's calendar reaches Proton as the import sends it: the series first with its deleted occurrence as an
/// `EXDATE`, then its moved occurrence, then nothing again; an occurrence deleted later is one change of the series.
/// Cera's own copies are never offered.
#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_of_the_macs_reaches_proton_with_its_deleted_occurrences() {
    let (fake, _core, account, events) = synced_account().await;
    let store = Arc::new(FakeStore::default());
    let (listed, masters) = macs_calendar(false);
    store.with_calendar(SOURCE, "Home", listed, masters);
    let copies = RecordCalendar::new(&fake.paths().data, store.clone());
    // A copy of the mirror's beside it.
    let place = Place { key: "0011223344556677-8899aabbccddeeff".into(), name: "Work".into(), color: "#273EB2".into() };
    copies.put(&place, Vec::new(), &[]).await.expect("a copy made");
    let calendars = RecordCalendars::new(copies.clone());
    let offered: Vec<String> = calendars.calendars().await.expect("listed").into_iter().map(|source| source.id).collect();
    assert_eq!(offered, [SOURCE.to_owned()], "Cera's own copy is never offered");

    let texts = calendars.events(SOURCE).await.expect("read");
    assert_eq!(texts.len(), 2, "{texts:?}");
    let synced = sync(&account, &texts).await;
    assert_eq!((synced.made, synced.asked, synced.stopped.clone()), (2, 2, None), "the series, then its moved occurrence: {synced:?}");
    let parts = events.with_uid(&proton_uid(SOURCE, "mac-weekly"));
    assert_eq!(parts.len(), 2, "the series and its moved occurrence");
    let series = parts.iter().find(|part| part["RecurrenceID"].is_null()).expect("the series");
    let signed = series["SharedEvents"][0]["Data"].as_str().unwrap_or_default();
    assert!(signed.contains("EXDATE;TZID=Europe/Berlin:20270111T090000"), "{signed}");
    assert_eq!(events.with_uid(&proton_uid(SOURCE, "mac-single")).len(), 1);

    let again = sync(&account, &calendars.events(SOURCE).await.expect("read")).await;
    assert_eq!((again.asked, again.unchanged), (0, 2), "{again:?}");

    // The fourth Monday deleted in Calendar: the series changes, backed up first.
    let (listed, _) = macs_calendar(true);
    store.lists(SOURCE, listed);
    let later = sync(&account, &calendars.events(SOURCE).await.expect("read")).await;
    assert_eq!((later.deleted, later.stopped.clone()), (1, None), "{later:?}");
    let parts = events.with_uid(&proton_uid(SOURCE, "mac-weekly"));
    let series = parts.iter().find(|part| part["RecurrenceID"].is_null()).expect("the series");
    assert!(series["SharedEvents"][0]["Data"].as_str().unwrap_or_default().contains("20270125T090000"), "the new EXDATE");
    assert!(later.backup.is_some(), "backed up first");
}

/// A repeating event whose series the store cannot give has its calendar not read at all, so nothing in Proton is
/// taken for deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_series_the_store_cannot_give_stops_the_read() {
    let folder = tempfile::tempdir().expect("a folder");
    let store = Arc::new(FakeStore::default());
    let (listed, _) = macs_calendar(false);
    store.with_calendar("home", "Home", listed, Vec::new());
    let calendars = RecordCalendars::new(RecordCalendar::new(folder.path(), store));
    let read = calendars.events("home").await;
    assert_eq!(read, Err("the repeating event “Stand-up” could not be read".to_owned()));
}
