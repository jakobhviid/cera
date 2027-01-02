//! Calendars into Proton from the system's own (`cera_core::calendar::from_system`; ARCHITECTURE.md, "Calendars in
//! from the system"; the rules of `docs/design/system-calendars.md`): each rule against the fake Proton, with the
//! system's calendar as Evolution Data Server gives its events. The budgets are in `guard.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::calendar::from_system::{ConflictKind, LARGE_DELETION, Stop, Synced, Take, proton_uid};
use cera_core::core::OpenAccount;
use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, kept_event};
use crate::common::FakeProton;

pub(crate) const SOURCE: &str = "1a2b3c-system-calendar";
const GAP: Duration = Duration::from_millis(1);

/// Proton's calendar of events, kept as Proton keeps them: made, put in place by UID (`Overwrite`), changed by ID and
/// deleted, each change a new `ModifyTime`.
#[derive(Clone, Default)]
pub(crate) struct Events {
    pub(crate) kept: Arc<Mutex<BTreeMap<String, Value>>>,
    next: Arc<AtomicUsize>,
    modified: Arc<AtomicI64>,
}

impl Events {
    /// The events whose UID starts with `prefix`.
    pub(crate) fn with_uid(&self, prefix: &str) -> Vec<Value> {
        self.kept.lock().expect("held").values().filter(|event| event["UID"].as_str().is_some_and(|uid| uid.starts_with(prefix))).cloned().collect()
    }

    fn signed(event: &Value) -> String {
        event["SharedEvents"][0]["Data"].as_str().unwrap_or_default().to_owned()
    }
}

/// The moment a signed part's RECURRENCE-ID names, in seconds, as Proton keeps it.
fn recurrence_id(signed: &str) -> Value {
    let Ok(parsed) = mail_ical::VCalendar::from_bytes(signed.as_bytes()) else { return Value::Null };
    let Some(event) = parsed.cal.events.into_iter().next() else { return Value::Null };
    let Some(id) = event.recurrence_id else { return Value::Null };
    match jiff::Zoned::try_from(id.value) {
        Ok(at) => json!(at.timestamp().as_second()),
        Err(_) => Value::Null,
    }
}

impl wiremock::Respond for Events {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: Value = request.body_json().expect("JSON");
        let mut kept = self.kept.lock().expect("held");
        let mut responses = Vec::new();
        for (index, item) in body["Events"].as_array().into_iter().flatten().enumerate() {
            let modified = self.modified.fetch_add(1, Ordering::Relaxed) + 100;
            match (item.get("ID").and_then(Value::as_str), item.get("Event")) {
                // A deletion: Proton names none it took in its answer (`tests/contract/calendar-sync-delete.json`).
                (Some(id), None) => {
                    if kept.remove(id).is_none() {
                        responses.push(json!({ "Index": index, "Response": { "Code": 2501, "Error": "The event does not exist" } }));
                    }
                }
                // A change of an event by its ID.
                (Some(id), Some(event)) => {
                    let Some(old) = kept.get(id).cloned() else {
                        responses.push(json!({ "Index": index, "Response": { "Code": 2501, "Error": "The event does not exist" } }));
                        continue;
                    };
                    let mut new = kept_event(event, &old["SharedKeyPacket"]);
                    new["ID"] = json!(id);
                    new["RecurrenceID"] = recurrence_id(&Events::signed(&new));
                    new["ModifyTime"] = json!(modified);
                    if new["Notifications"].is_null() {
                        new["Notifications"] = old["Notifications"].clone();
                    }
                    kept.insert(id.to_owned(), new.clone());
                    responses.push(json!({ "Index": index, "Response": { "Code": 1000, "Event": new } }));
                }
                // A new event, put in place of the one of its UID and occurrence with `Overwrite`.
                (None, Some(event)) => {
                    let mut new = kept_event(event, &event["SharedKeyPacket"]);
                    new["RecurrenceID"] = recurrence_id(&Events::signed(&new));
                    new["ModifyTime"] = json!(modified);
                    if item["Overwrite"] == 1 {
                        kept.retain(|_, each| !(each["UID"] == new["UID"] && each["RecurrenceID"] == new["RecurrenceID"]));
                    }
                    let id = format!("pe{}", self.next.fetch_add(1, Ordering::Relaxed));
                    new["ID"] = json!(id);
                    kept.insert(id, new.clone());
                    responses.push(json!({ "Index": index, "Response": { "Code": 1000, "Event": new } }));
                }
                _ => responses.push(json!({ "Index": index, "Response": { "Code": 2000, "Error": "Bad change" } })),
            }
        }
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
    }
}

/// One event as Proton keeps it, by its ID.
struct Serves(Events);

impl wiremock::Respond for Serves {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let id = request.url.path().rsplit('/').next().unwrap_or_default();
        match self.0.kept.lock().expect("held").get(id) {
            Some(event) => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": event })),
            None => ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "The event does not exist" })),
        }
    }
}

/// Proton's events of one UID (`GET calendar/v1/events?UID=`), as the web calendar lists a series' chain.
struct ByUid(Events);

impl wiremock::Respond for ByUid {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let uid = request.url.query_pairs().find(|(name, _)| name == "UID").map(|(_, uid)| uid.into_owned()).unwrap_or_default();
        let found: Vec<Value> = self.0.kept.lock().expect("held").values().filter(|event| event["UID"] == uid.as_str()).cloned().collect();
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": found, "More": 0 }))
    }
}

/// The fake Proton with the test calendar keeping its events, signed in, the system calendar chosen into it.
pub(crate) async fn synced_account() -> (FakeProton, cera_core::core::Core, OpenAccount, Events) {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    let events = Events::default();
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(events.clone())
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path_regex(format!(r"^/api/calendar/v1/{CALENDAR}/events/pe[0-9]+$")))
        .respond_with(Serves(events.clone()))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET")).and(path("/api/calendar/v1/events")).respond_with(ByUid(events.clone())).with_priority(1).mount(fake.server()).await;
    let (core, account) = fake.sign_in().await;
    account.choose_calendar_from_system(SOURCE, "Personal", Some(CALENDAR)).await.expect("chosen");
    (fake, core, account, events)
}

pub(crate) async fn sync(account: &OpenAccount, texts: &[String]) -> Synced {
    sync_allowing(account, texts, &BTreeSet::new()).await
}

async fn sync_allowing(account: &OpenAccount, texts: &[String], allowed: &BTreeSet<String>) -> Synced {
    account.sync_calendar_from_system(SOURCE, Ok(texts.to_vec()), allowed, GAP, |_, _| {}).await.expect("synced")
}

/// A single event of the system's, as EDS gives it, on day `day` of January 2027.
pub(crate) fn single(n: usize, day: usize) -> String {
    format!(
        "BEGIN:VEVENT\r\nUID:test-single-{n}@lab\r\nDTSTAMP:20261229T100000Z\r\nCREATED:20261229T100000Z\r\nLAST-MODIFIED:20261229T100000Z\r\n\
         DTSTART;TZID=Europe/Copenhagen:202701{day:02}T100000\r\nDTEND;TZID=Europe/Copenhagen:202701{day:02}T110000\r\n\
         SUMMARY:Test single {n}\r\nX-EVOLUTION-CALDAV-ETAG:abc\r\nEND:VEVENT\r\n"
    )
}

/// A weekly series of the system's from Monday 4 January 2027, with `extra` lines in the series.
pub(crate) fn weekly(n: usize, extra: &str) -> String {
    format!(
        "BEGIN:VEVENT\r\nUID:test-weekly-{n}@lab\r\nDTSTAMP:20261229T100000Z\r\nDTSTART;TZID=Europe/Copenhagen:20270104T090000\r\n\
         DTEND;TZID=Europe/Copenhagen:20270104T093000\r\nRRULE:FREQ=WEEKLY;COUNT=10\r\nSUMMARY:Test weekly {n}\r\n{extra}\
         BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Test\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n"
    )
}

/// A changed occurrence of the weekly series `n`: the one of Monday `day` January 2027 moved an hour later.
pub(crate) fn moved(n: usize, day: usize, title: &str) -> String {
    format!(
        "BEGIN:VEVENT\r\nUID:test-weekly-{n}@lab\r\nDTSTAMP:20261229T100000Z\r\nRECURRENCE-ID;TZID=Europe/Copenhagen:202701{day:02}T090000\r\n\
         DTSTART;TZID=Europe/Copenhagen:202701{day:02}T100000\r\nDTEND;TZID=Europe/Copenhagen:202701{day:02}T103000\r\nSUMMARY:{title}\r\nEND:VEVENT\r\n"
    )
}

/// The requests of a kind Cera sent to the calendar since `from`: their bodies.
async fn syncs(fake: &FakeProton) -> Vec<Value> {
    fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.iter().map(|request| request.body_json().expect("JSON")).collect()
}

fn signed(event: &Value) -> String {
    event["SharedEventContent"][0]["Data"].as_str().unwrap_or_default().to_owned()
}

/// A calendar of three events and a series with a changed and a cancelled occurrence: the series and the events in one
/// request, the changed occurrence in the next, as the import sends them, under the calendar's mark; again, nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_is_copied_its_series_before_their_changed_occurrences() {
    let (fake, _core, account, events) = synced_account().await;
    let cancelled = "BEGIN:VEVENT\r\nUID:test-weekly-0@lab\r\nDTSTAMP:20261229T100000Z\r\nRECURRENCE-ID;TZID=Europe/Copenhagen:20270118T090000\r\n\
                     DTSTART;TZID=Europe/Copenhagen:20270118T090000\r\nSTATUS:CANCELLED\r\nSUMMARY:Test weekly 0\r\nEND:VEVENT\r\n";
    let texts = vec![single(0, 5), single(1, 6), single(2, 7), weekly(0, ""), moved(0, 11, "Test moved"), cancelled.to_owned()];
    let first = sync(&account, &texts).await;
    assert_eq!((first.made, first.changed, first.deleted), (4, 0, 0), "{first:?}");
    assert!(first.skipped.is_empty() && first.conflicts.is_empty(), "{first:?}");
    let sent = syncs(&fake).await;
    assert_eq!(sent.len(), 2, "the series and events, then the changed occurrence");
    assert_eq!(sent[0]["Events"].as_array().map(Vec::len), Some(4));
    assert_eq!(sent[0]["IsImport"], 1);
    assert!(sent[0]["Events"].as_array().expect("events").iter().all(|item| item["Overwrite"] == 1));
    let series = sent[0]["Events"].as_array().expect("events").iter().map(|item| signed(&item["Event"])).find(|text| text.contains("RRULE")).expect("the series");
    let mark = proton_uid(SOURCE, "test-weekly-0@lab");
    assert!(series.contains(&format!("UID:{mark}")) && !series.contains("test-weekly"), "{series}");
    assert!(series.contains("EXDATE;TZID=Europe/Copenhagen:20270118T090000"), "the cancelled occurrence an exception: {series}");
    let edit = signed(&sent[1]["Events"][0]["Event"]);
    assert!(edit.contains("RECURRENCE-ID;TZID=Europe/Copenhagen:20270111T090000") && edit.contains(&format!("UID:{mark}")), "{edit}");
    assert_eq!(sent[0]["Events"].as_array().expect("events").iter().find(|item| signed(&item["Event"]).contains("RRULE")).map(|item| item["Event"]["Notifications"].clone()), Some(json!([{ "Type": 1, "Trigger": "-PT15M" }])), "the reminder kept");
    assert_eq!(events.with_uid(&proton_uid(SOURCE, "")[..29]).len(), 5);

    let before = fake.server().received_requests().await.expect("recorded").len();
    let again = sync(&account, &texts).await;
    assert_eq!(again.unchanged, 4, "{again:?}");
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "nothing asked again");
}

/// An empty or unreadable calendar stops the run before anything is planned, and Proton keeps every event.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_or_unreadable_calendar_never_empties_proton() {
    let (fake, _core, account, events) = synced_account().await;
    sync(&account, &[single(0, 5), single(1, 6)]).await;
    let before = syncs(&fake).await.len();
    let empty = sync(&account, &[]).await;
    assert_eq!(empty.stopped, Some(Stop::Empty));
    let wrapped = sync(&account, &["BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n".to_owned()]).await;
    assert_eq!(wrapped.stopped, Some(Stop::Empty), "a calendar of no events is empty too");
    let unreadable = account.sync_calendar_from_system(SOURCE, Err("the calendar was removed".to_owned()), &BTreeSet::new(), GAP, |_, _| {}).await.expect("ran");
    assert_eq!(unreadable.stopped, Some(Stop::Unreadable("the calendar was removed".to_owned())));
    assert!(empty.line().contains("nothing was changed in Proton"), "{}", empty.line());
    assert_eq!(syncs(&fake).await.len(), before, "nothing asked");
    assert_eq!(events.kept.lock().expect("held").len(), 2);
}

/// One occurrence changed on the system sends that occurrence alone (rule 4); a series changed is sent whole, its
/// changed occurrences after it and the one the system dropped deleted, Proton's copy backed up first (rules 3, 6).
#[tokio::test(flavor = "multi_thread")]
async fn an_occurrence_changed_goes_alone_and_a_series_changed_goes_whole() {
    let (fake, _core, account, events) = synced_account().await;
    let mut texts = vec![weekly(0, ""), moved(0, 11, "Test moved"), moved(0, 25, "Test moved too")];
    sync(&account, &texts).await;
    let before = syncs(&fake).await.len();

    texts[1] = moved(0, 11, "Test moved again");
    let one = sync(&account, &texts).await;
    assert_eq!(one.changed, 1, "{one:?}");
    let sent = syncs(&fake).await;
    assert_eq!(sent.len(), before + 1, "one request");
    assert_eq!(sent[before]["Events"].as_array().map(Vec::len), Some(1), "the occurrence alone");
    assert!(signed(&sent[before]["Events"][0]["Event"]).contains("RECURRENCE-ID"), "an occurrence");
    assert!(one.backup.is_some(), "what it replaced was saved first");

    // The rule changes, and the system drops the occurrence of the 25th, as GNOME Calendar does.
    texts = vec![weekly(0, "").replace("COUNT=10", "COUNT=3"), moved(0, 11, "Test moved again")];
    let before = syncs(&fake).await.len();
    let whole = sync(&account, &texts).await;
    assert_eq!((whole.changed, whole.deleted), (1, 1), "{whole:?}");
    let sent = syncs(&fake).await;
    assert_eq!(sent.len(), before + 3, "the series, its occurrence, the one dropped");
    assert!(signed(&sent[before]["Events"][0]["Event"]).contains("COUNT=3"));
    assert!(signed(&sent[before + 1]["Events"][0]["Event"]).contains("RECURRENCE-ID"));
    assert!(sent[before + 2]["Events"][0]["ID"].is_string() && sent[before + 2]["Events"][0].get("Event").is_none(), "a deletion");
    let backup = whole.backup.expect("backed up first");
    let saved = std::fs::read_to_string(&backup).expect("the backup");
    assert!(saved.contains("COUNT=10") && saved.contains("Test moved too"), "Proton's series as it was: {saved}");
    assert!(backup.to_string_lossy().contains("system-calendars/backups"));
    let mark = proton_uid(SOURCE, "test-weekly-0@lab");
    assert_eq!(events.with_uid(&mark).len(), 2, "the series and its one changed occurrence");
}

/// Occurrences deleted on the system are exceptions on the series in Proton, each a deletion: more than five at once
/// wait for the person, and go once they say yes, backed up first (rules 5, 6).
#[tokio::test(flavor = "multi_thread")]
async fn occurrences_deleted_on_the_system_are_exceptions_and_ask_first_past_five() {
    let (fake, _core, account, _events) = synced_account().await;
    sync(&account, &[weekly(0, "")]).await;
    let before = syncs(&fake).await.len();
    let exdates: String = [4, 11, 18, 25].iter().map(|day| format!("EXDATE;TZID=Europe/Copenhagen:202701{day:02}T090000\r\n")).collect::<String>()
        + "EXDATE;TZID=Europe/Copenhagen:20270201T090000\r\nEXDATE;TZID=Europe/Copenhagen:20270208T090000\r\n";
    let texts = vec![weekly(0, &exdates)];
    let held = sync(&account, &texts).await;
    assert_eq!(held.held_deletions(), 6, "{held:?}");
    assert_eq!(LARGE_DELETION, 5, "six is past the line");
    assert_eq!(syncs(&fake).await.len(), before, "nothing sent while it waits");
    let allowed = BTreeSet::from([held.held[0].0.clone()]);
    let gone = sync_allowing(&account, &texts, &allowed).await;
    assert_eq!(gone.deleted, 6, "{gone:?}");
    assert!(gone.backup.is_some());
    let sent = syncs(&fake).await;
    assert!(signed(&sent[before]["Events"][0]["Event"]).contains("EXDATE"));
    // Two at once go without asking.
    let fewer = weekly(0, &(exdates.clone() + "EXDATE;TZID=Europe/Copenhagen:20270215T090000\r\nEXDATE;TZID=Europe/Copenhagen:20270222T090000\r\n"));
    let two = sync(&account, &[fewer]).await;
    assert_eq!((two.deleted, two.held.len()), (2, 0), "{two:?}");
}

/// An event that does not repeat, changed in Proton, is a conflict that names no part: it has no series.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_in_proton_to_an_event_that_does_not_repeat_names_no_part() {
    let (_fake, _core, account, events) = synced_account().await;
    let texts = vec![single(0, 5)];
    sync(&account, &texts).await;
    let id = events.with_uid(&proton_uid(SOURCE, "test-single-0@lab"))[0]["ID"].as_str().expect("an ID").to_owned();
    let mut fields = account.event(CALENDAR, &id).await.expect("the event");
    fields.title = "Test changed in Proton".to_owned();
    account.update_event(CALENDAR, &id, &fields).await.expect("changed in Proton");
    let held = sync(&account, &texts).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    assert_eq!(held.conflicts[0].words(), "Changed in Proton since it was copied");
}

/// A change made in Proton to a series is a conflict, whatever the system did (rule 2): held as Proton has it until the
/// person chooses; Use This Computer's writes the system's, Keep Proton's waits for the system's next change (rule 8).
#[tokio::test(flavor = "multi_thread")]
async fn a_change_made_in_proton_is_a_conflict_for_the_series() {
    let (fake, _core, account, events) = synced_account().await;
    let mut texts = vec![weekly(0, ""), single(0, 5)];
    sync(&account, &texts).await;
    let mark = proton_uid(SOURCE, "test-weekly-0@lab");
    let id = events.with_uid(&mark)[0]["ID"].as_str().expect("an ID").to_owned();
    let mut fields = account.event(CALENDAR, &id).await.expect("the event");
    fields.title = "Test changed in Proton".to_owned();
    account.update_event(CALENDAR, &id, &fields).await.expect("changed in Proton");

    let before = syncs(&fake).await.len();
    let held = sync(&account, &texts).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    let conflict = held.conflicts[0].clone();
    assert_eq!(conflict.kind, ConflictKind::EditedInProton);
    assert_eq!(conflict.words(), "Changed in Proton since it was copied: the series");
    assert_eq!(syncs(&fake).await.len(), before, "nothing written over");
    // Changed on the system too: still held.
    texts[0] = weekly(0, "").replace("Test weekly 0", "Test weekly 0 renamed");
    assert_eq!(sync(&account, &texts).await.conflicts.len(), 1);
    assert_eq!(syncs(&fake).await.len(), before);

    account.resolve_calendar_from_system(SOURCE, &conflict, Take::System).await.expect("chosen");
    let written = sync(&account, &texts).await;
    assert_eq!((written.changed, written.conflicts.len()), (1, 0), "{written:?}");
    assert!(written.backup.is_some(), "Proton's change saved first");
    assert!(signed(&syncs(&fake).await[before]["Events"][0]["Event"]).contains(&mark));
    let now = account.event(CALENDAR, events.with_uid(&mark)[0]["ID"].as_str().expect("an ID")).await.expect("the event");
    assert_eq!(now.title, "Test weekly 0 renamed");

    // Keep Proton's: in step as Proton has it, until the system's series changes.
    let id = events.with_uid(&mark)[0]["ID"].as_str().expect("an ID").to_owned();
    let mut fields = account.event(CALENDAR, &id).await.expect("the event");
    fields.title = "Test Proton's own".to_owned();
    account.update_event(CALENDAR, &id, &fields).await.expect("changed in Proton");
    let held = sync(&account, &texts).await;
    account.resolve_calendar_from_system(SOURCE, &held.conflicts[0], Take::Proton).await.expect("chosen");
    let before = syncs(&fake).await.len();
    let kept = sync(&account, &texts).await;
    assert_eq!((kept.unchanged, kept.conflicts.len()), (2, 0), "{kept:?}");
    assert_eq!(syncs(&fake).await.len(), before, "Proton's kept");
    texts[0] = weekly(0, "").replace("Test weekly 0", "Test weekly 0 third");
    assert_eq!(sync(&account, &texts).await.changed, 1, "the system's next change is written");
}

/// An occurrence changed in Proton is a new event under the series' mark: a conflict naming the occurrence (rule 2).
#[tokio::test(flavor = "multi_thread")]
async fn an_occurrence_changed_in_proton_is_a_conflict_naming_it() {
    use cera_calendar::recurrence::Moment;
    use cera_core::calendar::Occurrences;
    let (_fake, _core, account, events) = synced_account().await;
    let texts = vec![weekly(0, "")];
    sync(&account, &texts).await;
    let mark = proton_uid(SOURCE, "test-weekly-0@lab");
    let id = events.with_uid(&mark)[0]["ID"].as_str().expect("an ID").to_owned();
    let at = jiff::civil::date(2027, 1, 11).at(9, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time").timestamp();
    let mut fields = account.occurrence(CALENDAR, &id, Moment::At(at)).await.expect("the occurrence");
    fields.title = "Test moved in Proton".to_owned();
    account.update_occurrences(CALENDAR, &id, Moment::At(at), Occurrences::This, &fields).await.expect("changed in Proton");
    assert_eq!(events.with_uid(&mark).len(), 2, "a single edit made");
    let held = sync(&account, &texts).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    assert!(held.conflicts[0].words().contains("the occurrence of 11 January 2027"), "{}", held.conflicts[0].words());
    // The system's: the occurrence made in Proton goes, backed up first.
    account.resolve_calendar_from_system(SOURCE, &held.conflicts[0], Take::System).await.expect("chosen");
    let written = sync(&account, &texts).await;
    assert_eq!(written.conflicts.len(), 0, "{written:?}");
    assert!(written.backup.is_some());
    assert_eq!(events.with_uid(&mark).len(), 1, "the series as the system has it");
}

/// Deleted on one side and changed on the other is a conflict (rule 8): deleted in Proton, Use This Computer's makes it
/// again; deleted from the system after a change in Proton, Keep Proton's leaves it Proton's own.
#[tokio::test(flavor = "multi_thread")]
async fn deletions_on_either_side_with_a_change_on_the_other_are_conflicts() {
    let (_fake, _core, account, events) = synced_account().await;
    let texts = vec![weekly(0, ""), single(0, 5)];
    sync(&account, &texts).await;
    let mark = proton_uid(SOURCE, "test-weekly-0@lab");
    let id = events.with_uid(&mark)[0]["ID"].as_str().expect("an ID").to_owned();
    account.delete_event(CALENDAR, &id).await.expect("deleted in Proton");
    let held = sync(&account, &texts).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    assert_eq!(held.conflicts[0].kind, ConflictKind::DeletedInProton);
    account.resolve_calendar_from_system(SOURCE, &held.conflicts[0], Take::System).await.expect("chosen");
    let made = sync(&account, &texts).await;
    assert_eq!(made.made, 1, "{made:?}");
    assert_eq!(events.with_uid(&mark).len(), 1, "made again");

    // Changed in Proton, then deleted from the system.
    let single_mark = proton_uid(SOURCE, "test-single-0@lab");
    let id = events.with_uid(&single_mark)[0]["ID"].as_str().expect("an ID").to_owned();
    let mut fields = account.event(CALENDAR, &id).await.expect("the event");
    fields.location = "Test changed in Proton".to_owned();
    account.update_event(CALENDAR, &id, &fields).await.expect("changed in Proton");
    let held = sync(&account, &texts[..1]).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    assert_eq!(held.conflicts[0].kind, ConflictKind::DeletedInSystem);
    assert_eq!(held.deleted, 0);
    account.resolve_calendar_from_system(SOURCE, &held.conflicts[0], Take::Proton).await.expect("chosen");
    let after = sync(&account, &texts[..1]).await;
    assert_eq!((after.deleted, after.conflicts.len()), (0, 0), "{after:?}");
    assert_eq!(events.with_uid(&single_mark).len(), 1, "Proton's own now, never touched");
}

/// A change to this and following occurrences, as another iCalendar writer may send it (`RANGE=THISANDFUTURE`; EDS does not, see below), is Proton's own split: the
/// series ended before it, a new series from it under the mark with Proton's suffix (rule 7).
#[tokio::test(flavor = "multi_thread")]
async fn this_and_following_is_protons_split() {
    let (_fake, _core, account, events) = synced_account().await;
    let series = weekly(0, "").replace("RRULE:FREQ=WEEKLY;COUNT=10", "RRULE:FREQ=WEEKLY");
    let following = "BEGIN:VEVENT\r\nUID:test-weekly-0@lab\r\nDTSTAMP:20261229T100000Z\r\nRECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Copenhagen:20270118T090000\r\n\
                     DTSTART;TZID=Europe/Copenhagen:20270118T140000\r\nDTEND;TZID=Europe/Copenhagen:20270118T150000\r\nSUMMARY:Test afternoons\r\nEND:VEVENT\r\n";
    let synced = sync(&account, &[series, following.to_owned()]).await;
    assert_eq!(synced.made, 2, "{synced:?}");
    let mark = proton_uid(SOURCE, "test-weekly-0@lab");
    let all = events.with_uid(&mark);
    assert_eq!(all.len(), 2, "{all:?}");
    let old = all.iter().map(Events::signed).find(|text| text.contains(&format!("UID:{mark}\r\n"))).expect("the old series");
    assert!(old.contains("UNTIL=20270117T225959Z"), "ended before the change: {old}");
    let new = all.iter().map(Events::signed).find(|text| text.contains(&format!("UID:{mark}_R20270118T090000"))).expect("the new series");
    assert!(new.contains("RRULE:FREQ=WEEKLY") && new.contains("20270118T140000"), "{new}");
}

/// A change to this and following occurrences as EDS really writes it (checked on the GNOME VM, 2027-01-02, with
/// libecal's `E_CAL_OBJ_MOD_THIS_AND_FUTURE` on the local backend and on the CalDAV backend over a Radicale server):
/// never `RANGE=THISANDFUTURE`, but Proton's own form. The old series is cut by its `COUNT` (8 to 2, with Evolution's
/// `X-EVOLUTION-ENDDATE` parameter on the `RRULE`), and the occurrences from the chosen one on are a new series under a
/// new UID that nothing links to the old one, with the rest of the count (6). Both texts are as EDS gave them.
#[tokio::test(flavor = "multi_thread")]
async fn this_and_following_as_eds_really_writes_it_is_one_series_changed_and_one_made() {
    let (fake, _core, account, events) = synced_account().await;
    let before = "BEGIN:VEVENT\r\nUID:cera-test-w25p1-dav@lab\r\nDTSTAMP:20270102T080000Z\r\nDTSTART:20270104T090000Z\r\nDTEND:20270104T093000Z\r\n\
                  RRULE;X-EVOLUTION-ENDDATE=20270222T090000Z:FREQ=WEEKLY;COUNT=8\r\nSUMMARY:Cera test w25p1 dav series\r\n\
                  CREATED:20270102T081959Z\r\nLAST-MODIFIED:20270102T081959Z\r\nX-EVOLUTION-CALDAV-ETAG:\r\n 6e961654729bc1cf\r\nEND:VEVENT\r\n";
    let old = "BEGIN:VEVENT\r\nUID:cera-test-w25p1-dav@lab\r\nDTSTAMP:20270102T080000Z\r\nDTSTART:20270104T090000Z\r\nDTEND:20270104T093000Z\r\n\
               RRULE;X-EVOLUTION-ENDDATE=20270111T090000Z:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Cera test w25p1 dav series\r\n\
               CREATED:20270102T081959Z\r\nLAST-MODIFIED:20270102T081959Z\r\nX-EVOLUTION-CALDAV-ETAG:\r\n 8d95ee08236f2dc3\r\nEND:VEVENT\r\n";
    let new = "BEGIN:VEVENT\r\nUID:33c8120bfa49f53fdc18f33d23f4118cb1350b99\r\nDTSTAMP:20270102T080100Z\r\nDTSTART:20270118T100000Z\r\nDTEND:20270118T103000Z\r\n\
               RRULE;X-EVOLUTION-ENDDATE=20270222T100000Z:FREQ=WEEKLY;COUNT=6\r\nSUMMARY:Cera test w25p1 dav series later\r\n\
               LAST-MODIFIED:20270102T082005Z\r\nCREATED:20270102T082005Z\r\nX-EVOLUTION-CALDAV-ETAG:\r\n 6e961654729bc1cf\r\nEND:VEVENT\r\n";
    let first = sync(&account, &[before.to_owned()]).await;
    assert_eq!((first.made, first.skipped.len()), (1, 0), "{first:?}");
    let mark = proton_uid(SOURCE, "cera-test-w25p1-dav@lab");
    let series = events.with_uid(&mark);
    assert_eq!(series.len(), 1);
    assert!(Events::signed(&series[0]).contains("COUNT=8") && !Events::signed(&series[0]).contains("X-EVOLUTION"), "{}", Events::signed(&series[0]));

    let sent = syncs(&fake).await.len();
    let split = sync(&account, &[old.to_owned(), new.to_owned()]).await;
    assert_eq!((split.made, split.changed, split.deleted), (1, 1, 0), "{split:?}");
    assert!(split.skipped.is_empty() && split.conflicts.is_empty(), "{split:?}");
    assert_eq!(syncs(&fake).await.len() - sent, 1, "the old series changed and the new made, in one request");
    let ended = events.with_uid(&mark);
    assert_eq!(ended.len(), 1, "the old series in Proton still one event");
    assert!(Events::signed(&ended[0]).contains("COUNT=2") && !Events::signed(&ended[0]).contains("X-EVOLUTION"), "{}", Events::signed(&ended[0]));
    let later = events.with_uid(&proton_uid(SOURCE, "33c8120bfa49f53fdc18f33d23f4118cb1350b99"));
    assert_eq!(later.len(), 1, "the new series under its own mark");
    let text = Events::signed(&later[0]);
    assert!(text.contains("COUNT=6") && text.contains("DTSTART:20270118T100000Z") && !text.contains("RECURRENCE-ID"), "{text}");
    assert_eq!(sync(&account, &[old.to_owned(), new.to_owned()]).await.unchanged, 2, "in step");
}

/// What Proton cannot hold is named, never dropped in silence (rule 10, and the alarms): a rule Proton refuses, extra
/// dates, a reminder from the end; an occurrence with no series is an event of its own.
#[tokio::test(flavor = "multi_thread")]
async fn what_proton_cannot_hold_is_named() {
    let (_fake, _core, account, events) = synced_account().await;
    let refused = "BEGIN:VEVENT\r\nUID:test-hourly@lab\r\nDTSTAMP:20261229T100000Z\r\nDTSTART:20270104T090000Z\r\nRRULE:FREQ=SECONDLY\r\nSUMMARY:Test every second\r\nEND:VEVENT\r\n";
    let extra = weekly(1, "RDATE;TZID=Europe/Copenhagen:20270106T090000\r\n");
    let from_end = single(3, 8).replace("END:VEVENT", "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;RELATED=END:PT5M\r\nEND:VALARM\r\nEND:VEVENT");
    let orphan = moved(9, 11, "Test one occurrence");
    let synced = sync(&account, &[refused.to_owned(), extra, from_end, orphan]).await;
    let said: Vec<String> = synced.skipped.iter().map(|(name, why)| format!("{name}: {why}")).collect();
    assert!(said.iter().any(|line| line.starts_with("Test every second: ")), "{said:?}");
    assert!(said.iter().any(|line| line.contains("RDATE")), "{said:?}");
    assert!(said.iter().any(|line| line.starts_with("Test single 3: 1 reminder")), "{said:?}");
    assert_eq!(synced.made, 3, "{synced:?}");
    let orphan = events.with_uid(&proton_uid(SOURCE, "test-weekly-9@lab#20270111T090000"));
    assert_eq!(orphan.len(), 1, "an event of its own");
    assert!(!Events::signed(&orphan[0]).contains("RECURRENCE-ID"));
}

/// With the record lost (the calendar turned off and on), the series are found again by their mark and noted with no
/// request, and nothing is deleted (rule 11).
#[tokio::test(flavor = "multi_thread")]
async fn with_the_record_lost_nothing_is_made_twice_or_deleted() {
    let (fake, _core, account, events) = synced_account().await;
    let texts = vec![weekly(0, ""), moved(0, 11, "Test moved"), single(0, 5), single(1, 6)];
    sync(&account, &texts).await;
    account.choose_calendar_from_system(SOURCE, "Personal", None).await.expect("off");
    account.choose_calendar_from_system(SOURCE, "Personal", Some(CALENDAR)).await.expect("on");
    let before = syncs(&fake).await.len();
    let again = sync(&account, &texts[..3]).await;
    assert_eq!((again.made, again.deleted, again.unchanged), (0, 0, 2), "{again:?}");
    assert_eq!(syncs(&fake).await.len(), before, "nothing sent");
    assert_eq!(events.kept.lock().expect("held").len(), 4, "the one the system no longer has stays");
}

/// A run's progress is told after each request, and a calendar of the system's counts its series once.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_tells_its_progress() {
    let (_fake, _core, account, _events) = synced_account().await;
    let texts: Vec<String> = (0..25).map(|n| single(n, 1 + n % 28)).chain([weekly(0, ""), moved(0, 11, "Test moved")]).collect();
    let steps = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&steps);
    let synced = account
        .sync_calendar_from_system(SOURCE, Ok(texts), &BTreeSet::new(), GAP, move |done, total| seen.lock().expect("held").push((done, total)))
        .await
        .expect("synced");
    assert_eq!(synced.made, 26);
    assert_eq!(*steps.lock().expect("held"), [(1, 4), (2, 4), (3, 4), (4, 4)]);
    assert_eq!(synced.line(), "26 events added");
}

/// A copy changed in Proton while a run is under way, after it planned and before the batch that would write over it,
/// is a conflict as one found when planning (rule 2): each batch reads its series again from the store under the
/// account's edit lock, held through its request, so the window's change is kept and nothing is sent for it.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_made_during_a_run_is_kept_and_becomes_a_conflict() {
    let (fake, _core, account, events) = synced_account().await;
    let texts: Vec<String> = (0..11).map(|n| single(n, 5 + n)).collect();
    assert_eq!(sync(&account, &texts).await.made, 11);
    // All eleven renamed on the system: two batches, the last series in order ("test-single-9") alone in the second.
    let renamed: Vec<String> = texts.iter().map(|text| text.replace("SUMMARY:Test single", "SUMMARY:Test renamed")).collect();
    let last = proton_uid(SOURCE, "test-single-9@lab");
    let before = syncs(&fake).await.len();
    let window = &account;
    let edited = &events;
    let mark = &last;
    let synced = account
        .sync_calendar_from_system(SOURCE, Ok(renamed.clone()), &BTreeSet::new(), GAP, move |done, _| {
            if done != 1 {
                return;
            }
            // Between the batches, the person renames that event in the window.
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(async {
                    let id = edited.with_uid(mark)[0]["ID"].as_str().expect("an ID").to_owned();
                    let mut fields = window.event(CALENDAR, &id).await.expect("the event");
                    fields.title = "Test changed in the window".to_owned();
                    window.update_event(CALENDAR, &id, &fields).await.expect("changed in the window");
                });
            });
        })
        .await
        .expect("synced");
    assert_eq!(synced.changed, 10, "{synced:?}");
    assert_eq!(synced.conflicts.len(), 1, "{synced:?}");
    assert_eq!(synced.conflicts[0].kind, ConflictKind::EditedInProton);
    assert_eq!(synced.conflicts[0].words(), "Changed in Proton since it was copied");
    assert_eq!(syncs(&fake).await.len(), before + 2, "the first batch and the window's change, nothing for the second batch");
    let id = events.with_uid(&last)[0]["ID"].as_str().expect("an ID").to_owned();
    assert_eq!(account.event(CALENDAR, &id).await.expect("the event").title, "Test changed in the window", "the window's change kept");
    // The next run holds it too, until the person chooses.
    let again = sync(&account, &renamed).await;
    assert_eq!((again.conflicts.len(), again.unchanged), (1, 10), "{again:?}");
    assert_eq!(syncs(&fake).await.len(), before + 2);
}
