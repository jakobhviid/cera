//! Export… against a fake Proton (`cera_core::calendar`, "exporting"): the file the web calendar's export makes, its
//! events read from the store where kept and from Proton otherwise, its time zones before them.

use std::sync::Arc;

use cera_core::calendar::ExportProgress;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, fields, kept, sent};
use crate::common::FakeProton;

/// A short VTIMEZONE as Proton gives one.
const COPENHAGEN: &str = "BEGIN:VTIMEZONE\r\nTZID:Europe/Copenhagen\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE";

/// Proton holding `events` for the calendar, listed by ID, each fetched alone, and the zones it names.
pub(crate) async fn holding(fake: &FakeProton, events: &[Value]) {
    let ids: Vec<Value> = events.iter().map(|event| event["ID"].clone()).collect();
    for (at, body) in [
        ("events/count".to_owned(), json!({ "Code": 1000, "Total": events.len() })),
        ("events/ids".to_owned(), json!({ "Code": 1000, "IDs": ids })),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/api/calendar/v1/{CALENDAR}/{at}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(fake.server())
            .await;
    }
    for event in events {
        Mock::given(method("GET"))
            .and(path(format!("/api/calendar/v1/{CALENDAR}/events/{}", event["ID"].as_str().expect("an ID"))))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": event })))
            .mount(fake.server())
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/vtimezones"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Timezones": { "Europe/Copenhagen": COPENHAGEN } })))
        .mount(fake.server())
        .await;
}

/// An event made in Cera, as Proton keeps it: its ID `ev1`, with the calendar's own notifications.
pub(crate) async fn made(fake: &FakeProton, account: &cera_core::core::OpenAccount) -> Value {
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(fake, 0).await;
    kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"])
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_is_exported_as_the_web_calendar_exports_it() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let event = made(&fake, &account).await;
    holding(&fake, &[event]).await;
    let progress = Arc::new(ExportProgress::default());
    let exported = account.export_calendar(CALENDAR, Arc::clone(&progress)).await.expect("exported");
    assert_eq!((exported.exported, exported.total), (1, 1), "{:?}", exported.failed);
    assert_eq!(exported.counted(), "1/1 event exported");
    assert_eq!(exported.summary(), "Calendar successfully exported. You can now save the ICS file.");
    let ics = &exported.ics;
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\nPRODID:-//Cera//"), "{ics}");
    assert!(ics.contains("\r\nVERSION:2.0\r\nMETHOD:PUBLISH\r\nCALSCALE:GREGORIAN\r\n"), "{ics}");
    assert!(ics.contains("X-WR-CALNAME:My calendar\r\n"), "{ics}");
    assert!(ics.contains("SUMMARY:Lab review"), "{ics}");
    assert!(ics.contains("DTSTART;TZID=Europe/Copenhagen:"), "{ics}");
    let zone = ics.find("BEGIN:VTIMEZONE").expect("the event's zone");
    assert!(zone < ics.find("BEGIN:VEVENT").expect("the event"), "zones come first");
    assert!(ics.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"), "{ics}");
    assert!(exported.file_name.starts_with("My calendar-") && exported.file_name.ends_with(".ics"), "{}", exported.file_name);
    assert_eq!(progress.words(), "Decrypting events from your calendar: 1/1");
}

/// An event that does not decrypt is left out and named; the others are exported.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_that_does_not_decrypt_is_left_out_and_named() {
    let (fake, _) = crate::sharing::sharing(json!([]), json!([]), json!([])).await;
    let (_core, account) = fake.sign_in().await;
    let event = made(&fake, &account).await;
    let mut broken = event.clone();
    broken["ID"] = json!("ev2");
    broken["SharedKeyPacket"] = json!("AAAA");
    holding(&fake, &[event, broken]).await;
    let exported = account.export_calendar(CALENDAR, Arc::default()).await.expect("exported");
    assert_eq!((exported.exported, exported.total), (1, 2));
    assert_eq!(exported.failed.len(), 1);
    assert!(exported.failed[0].ends_with(": Error decrypting event"), "{:?}", exported.failed);
    assert!(exported.summary().starts_with("Some of your events could not be exported."));
}

/// The mocks fit the shapes of Proton's real answers, recorded from a lab account (`cera-dev contract`).
#[test]
fn the_export_mocks_fit_protons_recorded_answers() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    for (name, mock) in [
        ("calendar-events-count", json!({ "Code": 1000, "Total": 2 })),
        ("calendar-events-ids", json!({ "Code": 1000, "IDs": ["ev1", "ev2"] })),
        ("calendar-vtimezones", json!({ "Code": 1000, "Timezones": { "Europe/Copenhagen": COPENHAGEN } })),
    ] {
        let recorded = cera_core::contract::recorded(&folder, name).expect("a recorded shape");
        let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(&mock));
        assert!(drift.is_empty(), "{name}: {drift:?}");
    }
}
