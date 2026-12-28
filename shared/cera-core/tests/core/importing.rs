//! Import… against a fake Proton (`cera_core::calendar`, "importing"): a file's events sealed and sent ten at a time as
//! the web calendar's import sends them, its changed occurrences after their series, Proton's 429 waited out.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cera_core::calendar::{ImportFile, ImportProgress};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, kept_event};
use crate::common::FakeProton;

/// A file of `events` VEVENT bodies.
pub(crate) fn file(method: &str, events: &[String]) -> Vec<u8> {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Lab//EN\r\n");
    if !method.is_empty() {
        text.push_str(&format!("METHOD:{method}\r\n"));
    }
    for event in events {
        text.push_str("BEGIN:VEVENT\r\n");
        text.push_str(event);
        text.push_str("END:VEVENT\r\n");
    }
    text.push_str("END:VCALENDAR\r\n");
    text.into_bytes()
}

/// `n` events a day apart, the first with a reminder.
pub(crate) fn days(n: usize) -> Vec<String> {
    (0..n)
        .map(|day| {
            let alarm = if day == 0 { "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:x\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n" } else { "" };
            format!(
                "UID:day-{day}@lab\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=Europe/Copenhagen:202701{:02}T100000\r\n\
                 DTEND;TZID=Europe/Copenhagen:202701{:02}T110000\r\nSUMMARY:Day {day}\r\n{alarm}",
                day + 1,
                day + 1
            )
        })
        .collect()
}

/// Proton taking every event it is sent, each kept under a new ID as it would keep it.
pub(crate) async fn taking(fake: &FakeProton) {
    let made = Arc::new(AtomicUsize::new(0));
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let responses: Vec<Value> = body["Events"]
                .as_array()
                .expect("events")
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let event = &item["Event"];
                    let mut kept = kept_event(event, &event["SharedKeyPacket"]);
                    kept["ID"] = json!(format!("imported{}", made.fetch_add(1, Ordering::Relaxed)));
                    json!({ "Index": index, "Response": { "Code": 1000, "Event": kept } })
                })
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .with_priority(2)
        .mount(fake.server())
        .await;
}

async fn read(account: &cera_core::core::OpenAccount, bytes: &[u8]) -> ImportFile {
    account.read_import("lab.ics", bytes).await.expect("read").expect("a file to import")
}

async fn imports(fake: &FakeProton) -> Vec<Value> {
    let requests = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await;
    requests.iter().map(|request| request.body_json().expect("JSON")).collect()
}

fn signed(event: &Value) -> String {
    event["SharedEventContent"][0]["Data"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_imported_as_the_web_calendar_imports_it() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    taking(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let mut events = days(11);
    events.push(
        "UID:weekly@lab\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=Europe/Copenhagen:20270104T090000\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\n\
         EXDATE;TZID=Europe/Copenhagen:20270111T090000\r\nSUMMARY:Weekly\r\n"
            .to_owned(),
    );
    let prepared = read(&account, &file("", &events)).await;
    assert_eq!(prepared.to_import(), 12);
    let progress = Arc::new(ImportProgress::default());
    let imported = account.import_events(CALENDAR, prepared, Arc::clone(&progress)).await.expect("imported");
    assert_eq!((imported.imported, imported.total), (12, 12), "{:?}", imported.failed);
    assert_eq!(imported.summary().0, "Events successfully imported. The imported events will now appear in your calendar.");
    assert_eq!(progress.words(), "Encrypting and adding events to your calendar: 12/12");

    let sent = imports(&fake).await;
    assert_eq!(sent.len(), 2, "ten at a time");
    assert_eq!(sent[0]["Events"].as_array().map(Vec::len), Some(10));
    assert_eq!((&sent[0]["MemberID"], &sent[0]["IsImport"]), (&json!("member1"), &json!(1)));
    let first = &sent[0]["Events"][0];
    assert_eq!(first["Overwrite"], 1);
    assert_eq!(first["Event"]["Permissions"], 1);
    assert_eq!(first["Event"]["Notifications"], json!([{ "Type": 1, "Trigger": "-PT15M" }]), "the file's reminder");
    assert_eq!(sent[0]["Events"][1]["Event"]["Notifications"], json!([]), "none is none, never the calendar's");
    assert!(first["Event"].get("CalendarEventContent").is_none(), "no calendar part without exceptions");
    assert!(signed(&first["Event"]).contains("UID:day-0@lab"), "{}", signed(&first["Event"]));
    let weekly = &sent[1]["Events"][1]["Event"];
    assert!(weekly.get("CalendarEventContent").is_some(), "the exceptions' part");
    assert!(signed(weekly).contains("EXDATE;TZID=Europe/Copenhagen:20270111T090000"), "{}", signed(weekly));
}

/// A changed occurrence goes after its series, linked to its start; one whose series is nowhere is named.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_occurrence_is_sent_after_its_series() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    taking(&fake).await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [] })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let events = [
        "UID:edited@lab\r\nDTSTAMP:20261201T000000Z\r\nRECURRENCE-ID:20270105T080000Z\r\nDTSTART:20270105T120000Z\r\nSUMMARY:Moved\r\n".to_owned(),
        "UID:series@lab\r\nDTSTAMP:20261201T000000Z\r\nDTSTART;TZID=Europe/Paris:20270104T090000\r\nRRULE:FREQ=DAILY;COUNT=5\r\n".to_owned(),
        "UID:orphan@lab\r\nDTSTAMP:20261201T000000Z\r\nRECURRENCE-ID:20270105T080000Z\r\nDTSTART:20270105T120000Z\r\n".to_owned(),
    ];
    let mut events = events.to_vec();
    events[0] = events[0].replace("edited@lab", "series@lab");
    let prepared = read(&account, &file("PUBLISH", &events)).await;
    let imported = account.import_events(CALENDAR, prepared, Arc::default()).await.expect("imported");
    assert_eq!((imported.imported, imported.total), (2, 3));
    assert_eq!(imported.failed, ["Event orphan@lab: Original recurring event could not be found"]);
    let sent = imports(&fake).await;
    assert_eq!(sent.len(), 2, "the series, then its change");
    let edit = signed(&sent[1]["Events"][0]["Event"]);
    assert!(edit.contains("RECURRENCE-ID;TZID=Europe/Paris:20270105T090000"), "{edit}");
    let asked = fake.requests("GET", "/calendar/v1/events").await;
    assert_eq!(asked.len(), 1, "only the series not in the file is asked for");
}

/// A file of invitations: each event a new UID, the calendar's default reminders, the file's own dropped.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_is_imported_as_a_simple_event() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    taking(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let prepared = read(&account, &file("REQUEST", &days(1))).await;
    assert_eq!(prepared.invitation_question().map(|(title, _)| title), Some("Import as simple event?"));
    let defaults = account.calendar_details(CALENDAR).await.expect("details");
    account.import_events(CALENDAR, prepared, Arc::default()).await.expect("imported");
    let sent = imports(&fake).await;
    let event = &sent[0]["Events"][0]["Event"];
    assert!(signed(event).contains("UID:original-uid-day-0@lab-sha1-uid-"), "{}", signed(event));
    let given = event["Notifications"].as_array().cloned().unwrap_or_default();
    assert_eq!(given.len(), defaults.timed_reminders.len(), "the calendar's own: {given:?}");
    assert!(defaults.timed_reminders.iter().any(|reminder| reminder.minutes_before == 15) || !given.contains(&json!({ "Type": 1, "Trigger": "-PT15M" })), "the file's own is dropped");
}

/// Proton asking the import to slow down: it waits as asked and sends again.
#[tokio::test(flavor = "multi_thread")]
async fn proton_asking_to_slow_down_is_waited_out() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    taking(&fake).await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1").set_body_json(json!({ "Code": 2028, "Error": "Too many requests" })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let prepared = read(&account, &file("", &days(2))).await;
    let started = std::time::Instant::now();
    let imported = account.import_events(CALENDAR, prepared, Arc::default()).await.expect("imported");
    assert_eq!(imported.imported, 2, "{:?}", imported.failed);
    assert!(started.elapsed() >= std::time::Duration::from_secs(1), "waited as Proton asked");
    assert_eq!(imports(&fake).await.len(), 2, "the same request again, once");
}

/// A file that cannot be imported is refused in the web calendar's words, asking Proton nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_not_a_calendar_is_refused() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let refused = account.read_import("notes.txt", b"hello").await.expect("read").expect_err("refused");
    assert_eq!(refused.to_string(), "An error occurred uploading your file \"notes.txt\". Only ICS file formats are allowed.");
}
