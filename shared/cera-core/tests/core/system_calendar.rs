//! The system's calendar against a fake Proton (`cera_core::calendar::mirror`), with an in-memory store standing for
//! the platform's (Evolution Data Server on GNOME): what a chosen calendar's copy holds as its store changes, and the
//! guards on what leaves it.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cera_core::calendar::mirror::{self, Place, SystemCalendar, SystemError, Why};
use cera_core::core::OpenAccount;
use jiff::ToSpan as _;
use mail_common::test_utils::message_body::message_body_test_addresses;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, at, calendar, fields, kept, listing, sent};
use crate::common::FakeProton;

/// A copy in memory: its place, and its events by ID.
type Copy = (Place, BTreeMap<String, String>);

/// The system's store, in memory: each copy's place and events, and what was written to it.
#[derive(Default)]
pub(crate) struct Memory {
    copies: Mutex<BTreeMap<String, Copy>>,
    /// Every event put, counted.
    pub(crate) written: AtomicUsize,
    /// Every backup, with the IDs in it.
    pub(crate) backups: Mutex<Vec<Vec<String>>>,
}

impl Memory {
    pub(crate) fn events(&self, key: &str) -> BTreeMap<String, String> {
        self.copies.lock().expect("held").get(key).map(|(_, events)| events.clone()).unwrap_or_default()
    }

    pub(crate) fn place(&self, key: &str) -> Option<Place> {
        self.copies.lock().expect("held").get(key).map(|(place, _)| place.clone())
    }

    fn seed(&self, key: &str) {
        let place = Place { key: key.to_owned(), name: "Someone else's".to_owned(), color: "#000000".to_owned() };
        self.copies.lock().expect("held").insert(key.to_owned(), (place, BTreeMap::from([("x".to_owned(), "BEGIN:VEVENT".to_owned())])));
    }
}

#[async_trait::async_trait]
impl SystemCalendar for Memory {
    async fn held(&self, key: &str) -> Result<HashSet<String>, SystemError> {
        Ok(self.events(key).into_keys().collect())
    }

    async fn put(&self, place: &Place, put: Vec<(String, String)>, remove: &[String]) -> Result<(), SystemError> {
        let mut copies = self.copies.lock().expect("held");
        let (kept, events) = copies.entry(place.key.clone()).or_insert_with(|| (place.clone(), BTreeMap::new()));
        *kept = place.clone();
        for id in remove {
            events.remove(id);
        }
        self.written.fetch_add(put.len(), Ordering::Relaxed);
        events.extend(put);
        Ok(())
    }

    async fn back_up(&self, place: &Place, ids: &[String]) -> Result<String, SystemError> {
        self.backups.lock().expect("held").push(ids.to_vec());
        Ok(format!("{}.ics", place.key))
    }

    async fn clear(&self, key: &str) -> Result<(), SystemError> {
        self.copies.lock().expect("held").remove(key);
        Ok(())
    }

    async fn copies(&self) -> Result<Vec<String>, SystemError> {
        Ok(self.copies.lock().expect("held").keys().cloned().collect())
    }
}

/// Proton lists the test calendar, the person's own.
pub(crate) async fn listed(fake: &FakeProton) {
    let email = message_body_test_addresses()[0].email.clone();
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [{
            "ID": CALENDAR, "Type": 0,
            "Members": [{ "ID": "member1", "Name": "My calendar", "Color": "#273EB2", "Email": email, "Display": 1, "Permissions": 127 }],
        }] })))
        .mount(fake.server())
        .await;
}

/// An account whose store holds one event, "Lab review", read as a window reads its week, and the event as Proton
/// keeps it.
pub(crate) async fn with_an_event(fake: &FakeProton) -> (cera_core::core::Core, Arc<OpenAccount>, Value) {
    listed(fake).await;
    let (core, account) = fake.sign_in().await;
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(fake, 0).await;
    let event = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    listing(fake, &event, 4).await;
    let calendars = account.calendars().await.expect("listed");
    let week = account.period(&calendars, &at(0), &at(0).checked_add(7.days()).expect("a week")).await.expect("the week");
    assert_eq!(week.len(), 1, "the event in the store");
    (core, Arc::new(account), event)
}

/// The change log's next answer, from `since`.
async fn log(fake: &FakeProton, since: &str, answer: Value) {
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/{since}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .up_to_n_times(1)
        .mount(fake.server())
        .await;
}

/// A chosen calendar is copied, without its reminders, named and coloured as the person gave it; a pass with nothing
/// changed writes nothing; an event deleted at Proton leaves the copy once the person agrees (the store shows
/// nothing then, and an empty source never empties the other side by itself), its backup written first.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_calendar_is_copied_and_follows_its_store() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let memory = Arc::new(Memory::default());
    let mut mirror = account.system_mirror(memory.clone()).await.expect("a mirror");
    let key = mirror::place_key(&account.user_id, CALENDAR);

    let pass = mirror.pass().await.expect("a pass");
    assert_eq!(pass, mirror::Pass::default(), "nothing chosen, nothing done");
    assert!(memory.copies().await.expect("listed").is_empty());

    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    assert_eq!(account.system_calendars().await.expect("read"), [CALENDAR.to_owned()].into());
    let pass = mirror.pass().await.expect("a pass");
    assert_eq!(pass.copies, [(CALENDAR.to_owned(), 1)]);
    assert!(pass.asking.is_empty() && pass.waiting.is_empty(), "{pass:?}");
    let events = memory.events(&key);
    let copied = events.get("ev1").expect("the event copied by its ID");
    assert!(copied.starts_with("BEGIN:VEVENT\r\n") && copied.ends_with("END:VEVENT\r\n"), "{copied}");
    assert!(copied.contains("SUMMARY:Lab review"), "{copied}");
    assert!(!copied.contains("VALARM"), "no reminders: {copied}");
    let place = memory.place(&key).expect("a copy");
    assert_eq!((place.name.as_str(), place.color.as_str()), ("My calendar", "#273EB2"));

    for _ in 0..3 {
        mirror.pass().await.expect("a pass");
    }
    assert_eq!(memory.written.load(Ordering::Relaxed), 1, "in step, written once");

    log(&fake, "m1", json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 0,
        "CalendarEvents": [{ "ID": "ev1", "Action": 0 }] }))
    .await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"), "deleted at Proton");
    let pass = mirror.pass().await.expect("a pass");
    assert_eq!(pass.asking.len(), 1, "{pass:?}");
    assert_eq!((pass.asking[0].why, pass.asking[0].count), (Why::Empty, 1));
    assert_eq!(memory.events(&key).len(), 1, "kept until the person agrees");
    mirror.pass().await.expect("a pass");
    assert_eq!(memory.events(&key).len(), 1, "asked again, still kept");

    mirror.allow(&key, 1);
    let pass = mirror.pass().await.expect("a pass");
    assert!(pass.asking.is_empty(), "{pass:?}");
    assert_eq!(pass.backups.len(), 1);
    assert!(memory.events(&key).is_empty(), "gone once agreed");
    assert_eq!(*memory.backups.lock().expect("held"), [vec!["ev1".to_owned()]], "backed up first");
    assert!(memory.place(&key).is_some(), "the calendar's copy stays, empty");
}

/// Proton cannot say what changed, so the store forgets the calendar and reads it afresh: meanwhile the copy keeps its
/// events, and once the store holds them again the copy is in step with nothing written.
#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_read_afresh_keeps_its_copy() {
    let fake = calendar().await;
    let (_core, account, event) = with_an_event(&fake).await;
    let memory = Arc::new(Memory::default());
    let mut mirror = account.system_mirror(memory.clone()).await.expect("a mirror");
    let key = mirror::place_key(&account.user_id, CALENDAR);
    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    mirror.pass().await.expect("a pass");
    assert_eq!(memory.events(&key).len(), 1);

    log(&fake, "m1", json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 1, "CalendarEvents": [] })).await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"));
    let pass = mirror.pass().await.expect("a pass");
    assert_eq!(pass.asking.first().map(|asking| asking.why), Some(Why::Empty));
    assert_eq!(memory.events(&key).len(), 1, "the copy kept while the store holds nothing");

    listing(&fake, &event, 4).await;
    let calendars = account.calendars().await.expect("listed");
    account.period(&calendars, &at(0), &at(0).checked_add(7.days()).expect("a week")).await.expect("read afresh");
    let pass = mirror.pass().await.expect("a pass");
    assert!(pass.asking.is_empty(), "{pass:?}");
    assert_eq!(memory.events(&key).len(), 1);
    assert_eq!(memory.written.load(Ordering::Relaxed), 1, "the same event, not written again");
}

/// A calendar turned off leaves the system's calendar at the next pass, with its record: turned on again, it is
/// copied whole again.
#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_turned_off_leaves_the_system_calendar() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let memory = Arc::new(Memory::default());
    let mut mirror = account.system_mirror(memory.clone()).await.expect("a mirror");
    let key = mirror::place_key(&account.user_id, CALENDAR);
    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    mirror.pass().await.expect("a pass");
    assert!(memory.place(&key).is_some());

    account.choose_system_calendar(CALENDAR, false).await.expect("left out");
    assert!(account.system_calendars().await.expect("read").is_empty());
    let pass = mirror.pass().await.expect("a pass");
    assert!(pass.copies.is_empty(), "{pass:?}");
    assert!(memory.place(&key).is_none(), "the copy gone with its events");
    assert!(memory.backups.lock().expect("held").is_empty(), "turned off by the person: nothing asked or backed up");

    account.choose_system_calendar(CALENDAR, true).await.expect("chosen again");
    mirror.pass().await.expect("a pass");
    assert_eq!(memory.events(&key).len(), 1, "copied again");
}

/// A copy the system lost (removed in another app, its file deleted) is written again, though the record says it was
/// copied: a pass begins from what the copy holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_lost_elsewhere_is_written_again() {
    let fake = calendar().await;
    let (_core, account, _) = with_an_event(&fake).await;
    let memory = Arc::new(Memory::default());
    let mut mirror = account.system_mirror(memory.clone()).await.expect("a mirror");
    let key = mirror::place_key(&account.user_id, CALENDAR);
    account.choose_system_calendar(CALENDAR, true).await.expect("chosen");
    mirror.pass().await.expect("a pass");
    memory.clear(&key).await.expect("cleared elsewhere");
    mirror.pass().await.expect("a pass");
    assert_eq!(memory.events(&key).len(), 1, "written again");
}

/// Every account is a key: one account's copies are taken away (signed out) without touching another's, and a copy of
/// an account Cera no longer knows is taken away as a stray.
#[tokio::test]
async fn one_accounts_copies_are_its_own() {
    let memory = Memory::default();
    let (jane, john) = (mirror::place_key("jane", "work"), mirror::place_key("john", "work"));
    memory.seed(&jane);
    memory.seed(&mirror::place_key("jane", "home"));
    memory.seed(&john);
    assert_eq!(mirror::remove_copies(&memory, "jane").await.expect("removed"), 2);
    assert_eq!(memory.copies().await.expect("listed"), std::slice::from_ref(&john));
    assert_eq!(mirror::remove_strays(&memory, &["john".to_owned()]).await.expect("none"), 0);
    assert_eq!(mirror::remove_strays(&memory, &["jane".to_owned()]).await.expect("john's"), 1);
    assert!(memory.copies().await.expect("listed").is_empty());
}
