//! Writing to a calendar against a fake Proton (`cera_core::calendar::edit`): what Cera sends is read back through
//! the same decryption Cera reads Proton's events with, which is the SDK's.

mod common;

use cera_core::calendar::{EventFields, When};
use common::FakeProton;
use jiff::Zoned;
use mail_calendar_api_v1::{
    CalendarBootstrap, CalendarKey, CalendarKeyFlags, CalendarMember, CalendarMemberPassphrase, CalendarPassphrase,
};
use mail_common::test_utils::message_body::{
    message_body_test_addresses, message_body_test_user_info, message_body_test_user_secret,
};
use mail_crypto_calendar::UnlockedCalendarKey;
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_crypto_inbox::proton_crypto_account::keys::{LocalAddressKey, LocalUserKey};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const CALENDAR: &str = "cal1";

/// The calendar's bootstrap: a new calendar key, its passphrase for the test account's address.
fn bootstrap() -> CalendarBootstrap {
    let pgp = new_pgp_provider();
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(&pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let address = &message_body_test_addresses()[0];
    let key = &address.keys.0[0];
    let address_key = LocalAddressKey {
        private_key: key.private_key.clone(),
        token: key.token.clone(),
        signature: key.signature.clone(),
        flags: key.flags.unwrap_or_default(),
        primary: key.primary,
    }
    .unlock_and_assign_key_id(&pgp, key.id.clone(), &user_key)
    .expect("the address key");
    let locked = UnlockedCalendarKey::generate(&pgp).expect("a calendar key").export(&pgp, &address_key).expect("exported");
    CalendarBootstrap {
        keys: vec![CalendarKey {
            id: "key1".into(),
            private_key: locked.key().into(),
            flags: CalendarKeyFlags::ActiveAndPrimary,
        }],
        passphrase: CalendarPassphrase {
            member_passphrases: vec![CalendarMemberPassphrase {
                member_id: "member1".into(),
                passphrase: locked.passphrase().into(),
                signature: locked.signature().into(),
            }],
        },
        members: [CalendarMember {
            id: "member1".into(),
            name: "My calendar".into(),
            color: "#273EB2".into(),
            address_id: address.id.clone(),
        }],
    }
}

async fn calendar() -> FakeProton {
    let fake = FakeProton::new().await;
    let mut answer = serde_json::to_value(bootstrap()).expect("JSON");
    answer["Code"] = json!(1000);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/bootstrap")))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1001,
            "Responses": [{ "Index": 0, "Response": { "Code": 1000, "Event": { "ID": "ev1" } } }],
        })))
        .mount(fake.server())
        .await;
    fake
}

/// The `n`th change Cera sent.
async fn sent(fake: &FakeProton, n: usize) -> Value {
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await;
    syncs[n].body_json().expect("JSON")
}

/// The event as Proton would keep it from what Cera sent, with its key packet.
fn kept(sent: &Value, key_packet: &Value) -> Value {
    let event = &sent["Events"][0]["Event"];
    let authored = |cards: &Value| -> Value {
        cards.as_array().expect("cards").iter().map(|card| {
            let mut card = card.clone();
            card["Author"] = json!(message_body_test_addresses()[0].email);
            card
        }).collect()
    };
    let signed = event["SharedEventContent"][0]["Data"].as_str().unwrap_or_default();
    let uid = signed.lines().find_map(|line| line.strip_prefix("UID:")).unwrap_or_default().trim();
    json!({
        "ID": "ev1", "CalendarID": CALENDAR, "AddressID": null, "UID": uid, "SharedEventID": "shared-ev1",
        "SharedEvents": authored(&event["SharedEventContent"]),
        "CalendarEvents": authored(&event["CalendarEventContent"]),
        "SharedKeyPacket": key_packet, "AddressKeyPacket": null,
        "AttendeesEvents": [], "Attendees": [], "Notifications": event["Notifications"], "Color": null, "IsProtonProtonInvite": 0,
    })
}

/// Proton lists `event` for a range, for the next `times` asks (one per event kind).
async fn listing(fake: &FakeProton, event: &Value, times: u64) {
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [event], "More": 0 })))
        .up_to_n_times(times)
        .with_priority(1)
        .mount(fake.server())
        .await;
}

fn at(hour: i8) -> Zoned {
    jiff::civil::date(2026, 12, 28).at(hour, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time")
}

fn fields(title: &str, start: i8, end: i8) -> EventFields {
    EventFields {
        title: title.to_owned(),
        location: "The lab".to_owned(),
        description: String::new(),
        when: When::Timed { start: at(start), end: at(end) },
        repeat: None,
        reminders: None,
    }
}

/// An event made, changed and deleted: what Proton gets is split as the web calendar splits it, the words never in
/// the clear, and reads back as written.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_is_made_changed_and_deleted() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));

    let id = account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    assert_eq!(id, "ev1");
    let created = sent(&fake, 0).await;
    assert_eq!(created["MemberID"], "member1");
    let event = &created["Events"][0]["Event"];
    assert!(event["Notifications"].is_null(), "the calendar's own notifications");
    let types = |cards: &Value| -> Vec<u64> { cards.as_array().expect("cards").iter().map(|card| card["Type"].as_u64().expect("a type")).collect() };
    assert_eq!(types(&event["SharedEventContent"]), [2, 3]);
    assert_eq!(types(&event["CalendarEventContent"]), [2]);
    let clear = event["SharedEventContent"][0]["Data"].as_str().expect("the signed part");
    assert!(clear.contains("DTSTART;TZID=Europe/Copenhagen:20261228T100000"), "{clear}");
    assert!(clear.contains("SEQUENCE:0"), "{clear}");
    assert!(!clear.contains("Lab review") && !created.to_string().contains("The lab"), "words in the clear");
    assert!(event["CalendarEventContent"][0]["Data"].as_str().expect("the calendar part").contains("STATUS:CONFIRMED"));

    let first = kept(&created, &event["SharedKeyPacket"]);
    listing(&fake, &first, 4).await;
    let read = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read back");
    assert_eq!(read.len(), 1);
    assert_eq!((read[0].summary.as_str(), read[0].location.as_deref()), ("Lab review", Some("The lab")));

    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": first })))
        .mount(fake.server())
        .await;
    account.update_event(CALENDAR, "ev1", &fields("Lab review, later", 12, 13)).await.expect("changed");
    let changed = sent(&fake, 1).await;
    let item = &changed["Events"][0];
    assert_eq!(item["ID"], "ev1");
    assert!(item["Event"].get("SharedKeyPacket").is_none(), "the event keeps its key");
    assert_eq!(item["Event"]["IsOrganizer"], 1);
    let clear = item["Event"]["SharedEventContent"][0]["Data"].as_str().expect("the signed part");
    assert!(clear.contains("SEQUENCE:1"), "a new time is a new version: {clear}");

    // The parts read with the key Proton already holds.
    let second = kept(&changed, &event["SharedKeyPacket"]);
    listing(&fake, &second, 4).await;
    let read = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read back");
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].summary, "Lab review, later");
    assert_eq!(read[0].occurrence.moment, cera_calendar::recurrence::Moment::At(at(12).timestamp()));

    // Proton answers a delete with no item.
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": [] })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    account.delete_event(CALENDAR, "ev1").await.expect("deleted");
    let deleted = sent(&fake, 2).await;
    assert_eq!(deleted, json!({ "MemberID": "member1", "Events": [{ "ID": "ev1", "DeletionReason": 0 }] }));
}

/// An all-day event: dates, with the day after as its end, and none for a single day.
#[tokio::test(flavor = "multi_thread")]
async fn an_all_day_event_is_written_in_dates() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let day = jiff::civil::date(2026, 12, 28);
    let mut trip = fields("Trip", 0, 0);
    trip.when = When::AllDay { first: day, last: day.checked_add(jiff::Span::new().days(2)).expect("a date") };
    account.create_event(CALENDAR, &trip).await.expect("made");
    trip.when = When::AllDay { first: day, last: day };
    account.create_event(CALENDAR, &trip).await.expect("made");

    let signed = |sent: &Value| sent["Events"][0]["Event"]["SharedEventContent"][0]["Data"].as_str().expect("signed").to_owned();
    let three = signed(&sent(&fake, 0).await);
    assert!(three.contains("DTSTART;VALUE=DATE:20261228\r\n") && three.contains("DTEND;VALUE=DATE:20261231\r\n"), "{three}");
    let one = signed(&sent(&fake, 1).await);
    assert!(one.contains("DTSTART;VALUE=DATE:20261228\r\n") && !one.contains("DTEND"), "{one}");
}

/// An event that repeats, with reminders of its own: the rule signed with the times, the reminders as Proton takes
/// them, and the event read back for a window as it was written.
#[tokio::test(flavor = "multi_thread")]
async fn a_repeating_event_with_reminders_reads_back_as_written() {
    use cera_core::calendar::Reminder;
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let weekly = EventFields {
        repeat: Some("FREQ=WEEKLY;BYDAY=MO".to_owned()),
        reminders: Some(vec![
            Reminder { minutes_before: 15, by_email: false },
            Reminder { minutes_before: 24 * 60, by_email: true },
        ]),
        description: "Bring the numbers".to_owned(),
        ..fields("Lab weekly", 10, 11)
    };
    account.create_event(CALENDAR, &weekly).await.expect("made");
    let created = sent(&fake, 0).await;
    let event = &created["Events"][0]["Event"];
    assert_eq!(event["Notifications"], json!([{ "Type": 1, "Trigger": "-PT15M" }, { "Type": 0, "Trigger": "-P1D" }]));
    let clear = event["SharedEventContent"][0]["Data"].as_str().expect("the signed part");
    assert!(clear.contains("RRULE:FREQ=WEEKLY;BYDAY=MO\r\n"), "{clear}");

    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": kept(&created, &event["SharedKeyPacket"]) })))
        .mount(fake.server())
        .await;
    assert_eq!(account.event(CALENDAR, "ev1").await.expect("read back"), weekly);

    let refused = EventFields { repeat: Some("FREQ=SOMETIMES".to_owned()), ..weekly };
    assert!(account.create_event(CALENDAR, &refused).await.is_err(), "a rule that is not one");
}

/// The calendar mocks fit the shapes of Proton's real answers, recorded from a lab account (`cera-dev contract`): a
/// key a mock has that Proton never sent, or a type Proton never used, is a drift to fix in the mock.
#[tokio::test(flavor = "multi_thread")]
async fn the_mocks_fit_protons_recorded_answers() {
    let fits = |name: &str, mock: Value| {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
        let recorded = cera_core::contract::recorded(&folder, name).expect("a recorded shape");
        let drift = cera_core::contract::fits(&recorded, &cera_core::contract::shape(&mock));
        assert!(drift.is_empty(), "{name}: {drift:?}");
    };
    let mut bootstrap = serde_json::to_value(bootstrap()).expect("JSON");
    bootstrap["Code"] = json!(1000);
    fits("calendar-bootstrap", bootstrap);

    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let made = fields("Lab review", 10, 11);
    let made = EventFields { reminders: Some(vec![cera_core::calendar::Reminder { minutes_before: 10, by_email: false }]), ..made };
    account.create_event(CALENDAR, &made).await.expect("made");
    let created = sent(&fake, 0).await;
    let event = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    fits("calendar-events", json!({ "Code": 1000, "Events": [event], "More": 0 }));
    fits("calendar-event", json!({ "Code": 1000, "Event": event }));
}

/// An event moved to another calendar is made there from the same event, its key sealed to that calendar's key so
/// it reads back there, Proton told where it came from; then deleted from the first as moved.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_moves_to_another_calendar() {
    const OTHER: &str = "cal2";
    let fake = calendar().await;
    let mut other = serde_json::to_value(bootstrap()).expect("JSON");
    other["Code"] = json!(1000);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{OTHER}/bootstrap")))
        .respond_with(ResponseTemplate::new(200).set_body_json(other))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{OTHER}/events/sync")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1001,
            "Responses": [{ "Index": 0, "Response": { "Code": 1000, "Event": { "ID": "ev2" } } }],
        })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let first = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": first })))
        .mount(fake.server())
        .await;

    let moved = account.move_event(CALENDAR, "ev1", OTHER).await.expect("moved");
    assert_eq!(moved, "ev2");
    let there: Value = fake.requests("PUT", &format!("/calendar/v1/{OTHER}/events/sync")).await[0].body_json().expect("JSON");
    let item = &there["Events"][0];
    assert!(item.get("ID").is_none(), "made anew in the other calendar");
    assert_eq!(item["Event"]["SourceCalendarID"], CALENDAR);
    assert!(first["UID"].as_str().is_some_and(|uid| uid.ends_with("@proton.me")), "{first}");
    assert_eq!(item["Event"]["UID"], first["UID"]);
    assert_eq!(item["Event"]["SharedEventID"], "shared-ev1");
    let gone = sent(&fake, 1).await;
    assert_eq!(gone["Events"][0], json!({ "ID": "ev1", "DeletionReason": 1 }));

    // It reads back in the other calendar, with that calendar's key.
    let mut second = kept(&there, &item["Event"]["SharedKeyPacket"]);
    second["ID"] = json!("ev2");
    second["CalendarID"] = json!(OTHER);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{OTHER}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [second], "More": 0 })))
        .mount(fake.server())
        .await;
    let week = at(0).checked_add(jiff::Span::new().days(7)).expect("a week");
    let read = account.occurrences(OTHER, &at(0), &week).await.expect("read in the other calendar");
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].summary, "Lab review");
}
