//! Writing to a calendar against a fake Proton (`cera_core::calendar::edit`): what Cera sends is read back through
//! the same decryption Cera reads Proton's events with, which is the SDK's.

use crate::common;

use cera_core::calendar::{EventFields, When};
use crate::common::FakeProton;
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

pub(crate) const CALENDAR: &str = "cal1";
const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The calendar's bootstrap: a new calendar key, its passphrase for the test account's address.
pub(crate) fn bootstrap() -> CalendarBootstrap {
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

pub(crate) async fn calendar() -> FakeProton {
    calendar_on(FakeProton::new().await).await
}

/// `fake` with the test calendar: its bootstrap, its change log, and Proton taking a change to it.
async fn calendar_on(fake: FakeProton) -> FakeProton {
    calendar_with(fake, &bootstrap()).await
}

/// [`calendar_on`] with the calendar's bootstrap `bootstrap`, whose key a test opens the events with.
pub(crate) async fn calendar_with(fake: FakeProton, bootstrap: &CalendarBootstrap) -> FakeProton {
    let mut answer = serde_json::to_value(bootstrap).expect("JSON");
    answer["Code"] = json!(1000);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/bootstrap")))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(fake.server())
        .await;
    // Proton's answer to a change, as Proton gives it (`answers_sync_as_proton`), at the default priority: a test's own
    // answer, mounted at a lower number, takes over.
    crate::remote::answers_sync_as_proton_at(&fake, CALENDAR, Value::Null, 5).await;
    latest(&fake, CALENDAR).await;
    // The Calendar app's sidebar lists the booking pages as GNOME's window does: a free plan's answer, an empty list,
    // unless a test makes pages of its own (`booking::bookings`, which takes precedence).
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/booking"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BookingPages": [] })))
        .with_priority(10)
        .mount(fake.server())
        .await;
    fake
}

/// The newest point in a calendar's change log, which the store follows from its first fetch on.
pub(crate) async fn latest(fake: &FakeProton, calendar: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{calendar}/modelevents/latest")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarModelEventID": "m1" })))
        .mount(fake.server())
        .await;
}

/// The `n`th change Cera sent.
pub(crate) async fn sent(fake: &FakeProton, n: usize) -> Value {
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await;
    syncs[n].body_json().expect("JSON")
}

/// The event as Proton would keep it from what Cera sent, with its key packet.
pub(crate) fn kept(sent: &Value, key_packet: &Value) -> Value {
    kept_event(&sent["Events"][0]["Event"], key_packet)
}

/// One event of a change as Proton would keep it, with its key packet.
pub(crate) fn kept_event(event: &Value, key_packet: &Value) -> Value {
    let authored = |cards: &Value| -> Value {
        cards.as_array().into_iter().flatten().map(|card| {
            let mut card = card.clone();
            card["Author"] = json!(message_body_test_addresses()[0].email);
            card
        }).collect()
    };
    let signed = event["SharedEventContent"][0]["Data"].as_str().unwrap_or_default();
    let uid = signed.lines().find_map(|line| line.strip_prefix("UID:")).unwrap_or_default().trim();
    // Proton's own fields for the event's times, which it reads from the signed part.
    let parsed = mail_ical::VCalendar::from_bytes(signed.as_bytes()).ok().and_then(|parsed| parsed.cal.events.into_iter().next());
    let seconds = |value: Option<mail_ical::DateOrDt>| value.and_then(|value| Zoned::try_from(value).ok()).map(|at| at.timestamp().as_second());
    let start = seconds(parsed.as_ref().and_then(|event| event.dtstart.as_ref().map(|start| start.value.clone())));
    let end = seconds(parsed.as_ref().and_then(|event| event.dtend.as_ref().map(|end| end.value.clone()))).or(start);
    let rule = signed.lines().find_map(|line| line.strip_prefix("RRULE:")).map(str::trim);
    static MODIFIED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
    let modified = MODIFIED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    json!({
        "ID": "ev1", "CalendarID": CALENDAR, "AddressID": null, "UID": uid, "SharedEventID": "shared-ev1", "RecurrenceID": null,
        "StartTime": start, "EndTime": end, "RRule": rule, "ModifyTime": modified,
        "SharedEvents": authored(&event["SharedEventContent"]),
        // An import sends the calendar's part only when the event has exceptions.
        "CalendarEvents": event.get("CalendarEventContent").map_or(json!([]), authored),
        "SharedKeyPacket": key_packet, "AddressKeyPacket": null,
        "AttendeesEvents": event.get("AttendeesEventContent").map_or(json!([]), authored),
        "Attendees": attendees_kept(event),
        "Notifications": event["Notifications"], "Color": null, "IsProtonProtonInvite": 0,
    })
}

/// The attendees Proton keeps from a change: each token and answer, with an ID of its own.
fn attendees_kept(event: &Value) -> Value {
    let all = event["Attendees"].as_array().cloned().unwrap_or_default();
    all.iter().enumerate().map(|(n, attendee)| json!({ "ID": format!("att{n}"), "Token": attendee["Token"], "Status": attendee["Status"] })).collect()
}

/// Proton lists `event` for a range, for the next `times` asks (one per event kind).
pub(crate) async fn listing(fake: &FakeProton, event: &Value, times: u64) {
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [event], "More": 0 })))
        .up_to_n_times(times)
        .with_priority(1)
        .mount(fake.server())
        .await;
}

pub(crate) fn at(hour: i8) -> Zoned {
    jiff::civil::date(2026, 12, 28).at(hour, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time")
}

pub(crate) fn fields(title: &str, start: i8, end: i8) -> EventFields {
    fields_between(title, at(start), at(end))
}

/// As [`fields`], on `day` in the zone of [`at`]: for a test whose event must be among the days the store holds, which
/// are the ones around today, whatever day the test runs.
pub(crate) fn fields_on(title: &str, day: jiff::civil::Date, start: i8, end: i8) -> EventFields {
    let at = |hour: i8| day.at(hour, 0, 0, 0).in_tz("Europe/Copenhagen").expect("a time");
    fields_between(title, at(start), at(end))
}

fn fields_between(title: &str, start: Zoned, end: Zoned) -> EventFields {
    EventFields {
        title: title.to_owned(),
        location: "The lab".to_owned(),
        description: String::new(),
        when: When::Timed { start, end },
        repeat: None,
        reminders: None,
        attendees: Vec::new(),
        conference: None,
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
    fits("calendar-events-by-uid", json!({ "Code": 1000, "Events": [event] }));
    // Proton's answers to Cera's writes, as the tests' sync mocks give them.
    fits("calendar-sync-create", json!({ "Code": 1001, "Responses": [{ "Index": 0, "Response": { "Code": 1000, "Event": event } }] }));
    fits("calendar-sync-delete", json!({ "Code": 1001, "Responses": [] }));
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
    // Proton keeps the copy made in the other calendar and answers with it, under the ID it names it.
    next_made_in(&fake, OTHER, "ev2", Value::Null).await;
    latest(&fake, OTHER).await;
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

/// Proton's stored `event`, as `GET calendar/v1/{CALENDAR}/events/{id}` gives it.
pub(crate) async fn stored(fake: &FakeProton, event: &Value) {
    let id = event["ID"].as_str().expect("an ID");
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/{id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": event })))
        .mount(fake.server())
        .await;
}

/// Proton lists `events` for the next ask by UID.
pub(crate) async fn chained(fake: &FakeProton, events: &[&Value]) {
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": events })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(fake.server())
        .await;
}

/// A weekly event from Monday 28 December 2026, 10 to 11 in Copenhagen, as Proton keeps it.
pub(crate) async fn weekly(fake: &FakeProton, account: &cera_core::core::OpenAccount) -> Value {
    let weekly = EventFields { repeat: Some("FREQ=WEEKLY".to_owned()), ..fields("Lab weekly", 10, 11) };
    account.create_event(CALENDAR, &weekly).await.expect("made");
    let created = sent(fake, 0).await;
    let series = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    stored(fake, &series).await;
    series
}

/// 10:00 in Copenhagen on a day `weeks` weeks after the series' first.
pub(crate) fn week(weeks: i64) -> Zoned {
    at(10).checked_add(jiff::Span::new().weeks(weeks)).expect("a time")
}

pub(crate) fn moment(weeks: i64) -> cera_calendar::recurrence::Moment {
    cera_calendar::recurrence::Moment::At(week(weeks).timestamp())
}

pub(crate) fn signed(event: &Value) -> String {
    event["SharedEventContent"][0]["Data"].as_str().expect("the signed part").to_owned()
}

/// One occurrence of a weekly event changed, then deleted, and another deleted: the change an event of its own with
/// the series' UID and the occurrence's RECURRENCE-ID, read back in place of the occurrence; a deletion an EXDATE,
/// and with a changed occurrence, that event deleted too, in the same request.
#[tokio::test(flavor = "multi_thread")]
async fn one_occurrence_is_changed_and_deleted() {
    use cera_core::calendar::Occurrences;
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let series = weekly(&fake, &account).await;
    let uid = series["UID"].as_str().expect("a UID").to_owned();

    let mut second = account.occurrence(CALENDAR, "ev1", moment(1)).await.expect("the second occurrence");
    assert_eq!(second.when, When::Timed { start: week(1), end: week(1).checked_add(jiff::Span::new().hours(1)).expect("an hour") });
    assert_eq!(second.repeat.as_deref(), Some("FREQ=WEEKLY"));
    second.title = "Lab weekly, with guests".to_owned();
    account.update_occurrences(CALENDAR, "ev1", moment(1), Occurrences::This, &second).await.expect("changed");
    let changed = sent(&fake, 1).await;
    assert_eq!(changed["Events"].as_array().expect("changes").len(), 1, "the series had its sequence");
    let edit = &changed["Events"][0];
    assert_eq!(edit["Overwrite"], 0);
    assert_eq!(edit["Event"]["IsPersonalSingleEdit"], false, "its words changed");
    let clear = signed(&edit["Event"]);
    assert!(clear.contains(&format!("UID:{uid}")), "{clear}");
    assert!(clear.contains("RECURRENCE-ID;TZID=Europe/Copenhagen:20270104T100000\r\n"), "{clear}");
    assert!(clear.contains("SEQUENCE:0") && !clear.contains("RRULE") && !clear.contains("EXDATE"), "{clear}");
    assert!(edit["Event"]["SharedKeyPacket"].is_string(), "a key of its own");

    // Read back, the change stands in for its occurrence.
    let mut edited = kept_event(&edit["Event"], &edit["Event"]["SharedKeyPacket"]);
    edited["ID"] = json!("ev2");
    edited["RecurrenceID"] = json!(week(1).timestamp().as_second());
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [series, edited], "More": 0 })))
        .up_to_n_times(4)
        .with_priority(1)
        .mount(fake.server())
        .await;
    let read = account.occurrences(CALENDAR, &at(0), &week(2)).await.expect("read back");
    let titles: Vec<(&str, &str)> = read.iter().map(|found| (found.event_id.as_str(), found.summary.as_str())).collect();
    assert_eq!(titles, [("ev1", "Lab weekly"), ("ev2", "Lab weekly, with guests"), ("ev1", "Lab weekly")]);

    // The third deleted: an EXDATE on the series, its words and key as they were.
    account.delete_occurrences(CALENDAR, "ev1", moment(2), Occurrences::This).await.expect("deleted");
    let deleted = sent(&fake, 2).await;
    let item = &deleted["Events"][0];
    assert_eq!(item["ID"], "ev1");
    assert!(item["Event"].get("SharedKeyPacket").is_none(), "the series keeps its key");
    let clear = signed(&item["Event"]);
    assert!(clear.contains("EXDATE;TZID=Europe/Copenhagen:20270111T100000\r\n") && clear.contains("RRULE:FREQ=WEEKLY"), "{clear}");
    assert!(account.delete_occurrences(CALENDAR, "ev1", jiff_moment_off_the_rule(), Occurrences::This).await.is_err(), "no such occurrence");

    // The changed one deleted: it goes, and its series leaves its occurrence out.
    stored(&fake, &edited).await;
    chained(&fake, &[&series, &edited]).await;
    account.delete_occurrences(CALENDAR, "ev2", moment(5), Occurrences::This).await.expect("deleted");
    let deleted = sent(&fake, 3).await;
    assert_eq!(deleted["Events"][0], json!({ "ID": "ev2", "DeletionReason": 0 }));
    assert_eq!(deleted["Events"][1]["ID"], "ev1");
    let clear = signed(&deleted["Events"][1]["Event"]);
    assert!(clear.contains("EXDATE;TZID=Europe/Copenhagen:20270104T100000\r\n"), "its own occurrence, not the one given: {clear}");
    let asked = fake.requests("GET", "/calendar/v1/events").await;
    assert_eq!(asked.len(), 1);
    assert!(asked[0].url.query().is_some_and(|query| query.contains("UID=")), "{:?}", asked[0].url);
}

/// A whole series changed in its words only: its single edits take the new words too, keeping their own title, as the
/// web calendar's "smart rules" carry them; a change that leaves a single edit as it was does not send it. The series
/// deleted takes its single edits with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_series_change_is_carried_into_its_single_edits() {
    use cera_core::calendar::Occurrences;
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let series = weekly(&fake, &account).await;
    let mut second = account.occurrence(CALENDAR, "ev1", moment(1)).await.expect("the second occurrence");
    second.title = "Lab weekly, with guests".to_owned();
    account.update_occurrences(CALENDAR, "ev1", moment(1), Occurrences::This, &second).await.expect("changed");
    let changed = sent(&fake, 1).await;
    let key = changed["Events"][0]["Event"]["SharedKeyPacket"].clone();
    let mut edited = kept_event(&changed["Events"][0]["Event"], &key);
    edited["ID"] = json!("ev2");
    edited["RecurrenceID"] = json!(week(1).timestamp().as_second());

    // New words for the series: the single edit gets them, with its own title, before the series.
    chained(&fake, &[&series, &edited]).await;
    let worded = EventFields { repeat: Some("FREQ=WEEKLY".to_owned()), description: "Bring cake".to_owned(), ..fields("Lab weekly", 10, 11) };
    account.update_event(CALENDAR, "ev1", &worded).await.expect("changed");
    let carried = sent(&fake, 2).await;
    let ids: Vec<&Value> = carried["Events"].as_array().expect("changes").iter().map(|item| &item["ID"]).collect();
    assert_eq!(ids, [&json!("ev2"), &json!("ev1")]);
    let mut kept_edit = kept_event(&carried["Events"][0]["Event"], &key);
    kept_edit["ID"] = json!("ev2");
    kept_edit["RecurrenceID"] = json!(week(1).timestamp().as_second());
    stored(&fake, &kept_edit).await;
    let read = account.event(CALENDAR, "ev2").await.expect("read back");
    assert_eq!((read.title.as_str(), read.description.as_str()), ("Lab weekly, with guests", "Bring cake"));
    assert!(signed(&carried["Events"][0]["Event"]).contains("RECURRENCE-ID"), "still the occurrence's change");

    // A new title the single edit already has: it stays as it was, and only the series goes.
    let mut renamed_series = kept_event(&carried["Events"][1]["Event"], &series["SharedKeyPacket"]);
    renamed_series["ID"] = json!("ev1");
    stored(&fake, &renamed_series).await;
    chained(&fake, &[&renamed_series, &kept_edit]).await;
    let same = EventFields { title: "Lab weekly, with guests".to_owned(), ..worded };
    account.update_event(CALENDAR, "ev1", &same).await.expect("changed");
    let alone = sent(&fake, 3).await;
    let ids: Vec<&Value> = alone["Events"].as_array().expect("changes").iter().map(|item| &item["ID"]).collect();
    assert_eq!(ids, [&json!("ev1")]);

    // The series deleted: its single edit goes with it, in the same request.
    chained(&fake, &[&renamed_series, &kept_edit]).await;
    account.delete_event(CALENDAR, "ev1").await.expect("deleted");
    let deleted = sent(&fake, 4).await;
    assert_eq!(deleted["Events"], json!([{ "ID": "ev1", "DeletionReason": 0 }, { "ID": "ev2", "DeletionReason": 0 }]));
}

fn jiff_moment_off_the_rule() -> cera_calendar::recurrence::Moment {
    cera_calendar::recurrence::Moment::At(week(2).checked_add(jiff::Span::new().hours(1)).expect("a time").timestamp())
}

/// A weekly event split and moved: deleted from one occurrence on (an UNTIL the day before, the changed occurrences
/// from there deleted); changed from one occurrence on (ended there, a new series with a UID of its own); and
/// changed as a whole from one changed occurrence (moved as far as it was, and its changed occurrences gone).
/// A weekly series with two changed occurrences (the second and the fifth, each its own event), as Proton keeps them,
/// on an account of its own: a write is kept by the store as Proton answered it, so each change below starts from the
/// series as Proton first had it.
async fn series_with_two_changes() -> (FakeProton, cera_core::core::Core, cera_core::core::OpenAccount, Value, Vec<Value>) {
    use cera_core::calendar::Occurrences;
    let fake = calendar().await;
    let (core, account) = fake.sign_in().await;
    let series = weekly(&fake, &account).await;
    let mut edits = Vec::new();
    for (n, weeks) in [(1, 1), (2, 4)] {
        let mut changed = account.occurrence(CALENDAR, "ev1", moment(weeks)).await.expect("an occurrence");
        changed.location = "Room 2".to_owned();
        account.update_occurrences(CALENDAR, "ev1", moment(weeks), Occurrences::This, &changed).await.expect("changed");
        let made = sent(&fake, n).await;
        let mut edit = kept_event(&made["Events"][0]["Event"], &made["Events"][0]["Event"]["SharedKeyPacket"]);
        edit["ID"] = json!(format!("edit{weeks}"));
        edit["RecurrenceID"] = json!(week(weeks).timestamp().as_second());
        stored(&fake, &edit).await;
        edits.push(edit);
    }
    (fake, core, account, series, edits)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_series_is_split_and_moved() {
    use cera_core::calendar::Occurrences;
    let (fake, _core, account, series, edits) = series_with_two_changes().await;

    // Deleted from the fourth on: ended the day before, the fifth's change gone, the second's kept.
    chained(&fake, &[&series, &edits[0], &edits[1]]).await;
    account.delete_occurrences(CALENDAR, "ev1", moment(3), Occurrences::ThisAndFollowing).await.expect("deleted");
    let ended = sent(&fake, 3).await;
    assert_eq!(ended["Events"][0], json!({ "ID": "edit4", "DeletionReason": 0 }));
    assert_eq!(ended["Events"].as_array().expect("changes").len(), 2);
    let clear = signed(&ended["Events"][1]["Event"]);
    assert!(clear.contains("RRULE:FREQ=WEEKLY;UNTIL=20270117T225959Z\r\n"), "{clear}");

    // Changed from the third on: the series ends before it, a new one starts there (on the series as first kept).
    let (fake, _core, account, series, edits) = series_with_two_changes().await;
    let uid = series["UID"].as_str().expect("a UID").to_owned();
    chained(&fake, &[&series, &edits[0], &edits[1]]).await;
    let mut third = account.occurrence(CALENDAR, "ev1", moment(2)).await.expect("the third");
    third.title = "Lab weekly, new room".to_owned();
    let new = account.update_occurrences(CALENDAR, "ev1", moment(2), Occurrences::ThisAndFollowing, &third).await.expect("split");
    // The new series is the fourth event Proton has made here (the series and its two changed occurrences came first),
    // and Proton names it so.
    assert_eq!(new, "ev4", "the fake's answer");
    let split = sent(&fake, 3).await;
    let items = split["Events"].as_array().expect("changes");
    assert_eq!(items.len(), 3);
    assert_eq!(items[0], json!({ "ID": "edit4", "DeletionReason": 0 }));
    let old = signed(&items[1]["Event"]);
    assert_eq!(items[1]["ID"], "ev1");
    assert!(old.contains("RRULE:FREQ=WEEKLY;UNTIL=20270110T225959Z\r\n") && old.contains("SEQUENCE:1"), "{old}");
    let made = signed(&items[2]["Event"]);
    let base = uid.trim_end_matches("@proton.me");
    assert!(made.contains(&format!("UID:{base}_R20270011T100000@proton.me")), "{made}");
    assert!(made.contains("DTSTART;TZID=Europe/Copenhagen:20270111T100000") && made.contains("RRULE:FREQ=WEEKLY\r\n"), "{made}");
    assert!(made.contains("SEQUENCE:0") && !made.contains("RECURRENCE-ID"), "{made}");

    // Changed as a whole from the second's change, an hour later: the series moves an hour, its changes go.
    let (fake, _core, account, series, edits) = series_with_two_changes().await;
    chained(&fake, &[&series, &edits[0], &edits[1]]).await;
    let mut all = account.occurrence(CALENDAR, "edit1", moment(1)).await.expect("the second");
    let (start, end) = (week(1).checked_add(jiff::Span::new().hours(1)).expect("a time"), week(1).checked_add(jiff::Span::new().hours(2)).expect("a time"));
    all.when = When::Timed { start, end };
    all.repeat = Some("FREQ=WEEKLY".to_owned());
    account.update_occurrences(CALENDAR, "edit1", moment(1), Occurrences::All, &all).await.expect("moved");
    let moved = sent(&fake, 3).await;
    let items = moved["Events"].as_array().expect("changes");
    assert_eq!(items.len(), 3, "{moved}");
    assert_eq!((items[0]["ID"].as_str(), items[1]["ID"].as_str()), (Some("edit1"), Some("edit4")));
    assert_eq!(items[2]["ID"], "ev1");
    let clear = signed(&items[2]["Event"]);
    assert!(clear.contains("DTSTART;TZID=Europe/Copenhagen:20261228T110000") && clear.contains("DTEND;TZID=Europe/Copenhagen:20261228T120000"), "{clear}");
    assert!(clear.contains("SEQUENCE:1") && clear.contains("RRULE:FREQ=WEEKLY\r\n"), "{clear}");
}

/// Proton answers the next change as it does, with each event as it now keeps it: a changed one under its ID (sealed
/// with `key_packet`, the series' own), one made under `id`, as a split makes the new series.
pub(crate) async fn next_made(fake: &FakeProton, id: &'static str, key_packet: Value) {
    next_made_in(fake, CALENDAR, id, key_packet).await;
}

/// [`next_made`] in `calendar`.
pub(crate) async fn next_made_in(fake: &FakeProton, calendar: &str, id: &'static str, key_packet: Value) {
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{calendar}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let responses: Vec<Value> = body["Events"]
                .as_array()
                .expect("changes")
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let event = item.get("Event")?;
                    let key = if event["SharedKeyPacket"].is_string() { event["SharedKeyPacket"].clone() } else { key_packet.clone() };
                    let mut kept = kept_event(event, &key);
                    kept["ID"] = item.get("ID").cloned().unwrap_or_else(|| json!(id));
                    Some(json!({ "Index": index, "Response": { "Code": 1000, "Event": kept } }))
                })
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .up_to_n_times(1)
        .with_priority(1)
        .mount(fake.server())
        .await;
}

/// A weekly series with its fifth occurrence changed on its own, as Proton keeps them both.
pub(crate) async fn weekly_with_an_edit(fake: &FakeProton, account: &cera_core::core::OpenAccount) -> (Value, Value) {
    use cera_core::calendar::Occurrences;
    let series = weekly(fake, account).await;
    let mut fifth = account.occurrence(CALENDAR, "ev1", moment(4)).await.expect("the fifth");
    fifth.location = "Room 2".to_owned();
    account.update_occurrences(CALENDAR, "ev1", moment(4), Occurrences::This, &fifth).await.expect("changed");
    let made = sent(fake, 1).await;
    let mut edit = kept_event(&made["Events"][0]["Event"], &made["Events"][0]["Event"]["SharedKeyPacket"]);
    edit["ID"] = json!("edit4");
    edit["RecurrenceID"] = json!(week(4).timestamp().as_second());
    stored(fake, &edit).await;
    (series, edit)
}

/// A change from one occurrence on is undone (DESIGN.md, "Making and changing events": Ctrl+Z and the toast's Undo):
/// in one request the new series is deleted, the series given its rule again and the single edit the split deleted
/// made again, as it said, for its own occurrence. A deletion from one occurrence on is undone the same way, with no
/// new series to delete.
#[tokio::test(flavor = "multi_thread")]
async fn a_split_series_is_joined_back_by_undo() {
    use cera_core::calendar::{Occurrences, Target, Undo};
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let (series, edit) = weekly_with_an_edit(&fake, &account).await;

    chained(&fake, &[&series, &edit]).await;
    next_made(&fake, "ev9", series["SharedKeyPacket"].clone()).await;
    let target = Target { calendar_id: CALENDAR.into(), event_id: "ev1".into(), moment: Some(moment(2)) };
    let mut third = account.occurrence(CALENDAR, "ev1", moment(2)).await.expect("the third");
    third.title = "Lab weekly, new room".to_owned();
    let done = account.change(&target, Occurrences::ThisAndFollowing, &third).await.expect("split");
    assert_eq!(done.event_id, "ev9", "the new series says it now");
    let Some(Undo::Rejoin { split, made, .. }) = &done.undo else { panic!("joined back: {:?}", done.undo) };
    assert_eq!((split.series_id.as_str(), split.rule.as_str(), made.as_deref()), ("ev1", "FREQ=WEEKLY", Some("ev9")));
    assert_eq!(split.edits.len(), 1);
    assert_eq!((split.edits[0].0, split.edits[0].1.location.as_str()), (moment(4), "Room 2"));
    assert_eq!(done.undo.as_ref().map(Undo::invitees), Some(0), "a series with no one invited mails no one");

    let syncs = || async { fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len() };
    let before = syncs().await;
    account.undo(done.undo.as_ref().expect("an undo")).await.expect("undone");
    assert_eq!(syncs().await, before + 1, "one request");
    let back = sent(&fake, before).await;
    let items = back["Events"].as_array().expect("changes");
    assert_eq!(items.len(), 3, "{back}");
    assert_eq!(items[0], json!({ "ID": "ev9", "DeletionReason": 0 }));
    assert_eq!(items[1]["ID"], "ev1");
    let series_back = signed(&items[1]["Event"]);
    assert!(series_back.contains("RRULE:FREQ=WEEKLY\r\n") && !series_back.contains("UNTIL"), "its rule as it was: {series_back}");
    assert!(series_back.contains("SEQUENCE:2"), "a version after the split's: {series_back}");
    assert_eq!(fake.requests("GET", "/calendar/v1/events").await.len(), 1, "the chain asked once, by the split; the undo reads the store");
    assert!(items[2].get("ID").is_none(), "the single edit made again");
    let edit_back = signed(&items[2]["Event"]);
    assert!(edit_back.contains("RECURRENCE-ID;TZID=Europe/Copenhagen:20270125T100000") && !edit_back.contains("RRULE"), "{edit_back}");

    // Deleted from the fourth on, then undone: the series' rule back, and the fifth's change made again.
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let (series, edit) = weekly_with_an_edit(&fake, &account).await;
    chained(&fake, &[&series, &edit]).await;
    next_made(&fake, "ev9", series["SharedKeyPacket"].clone()).await;
    let target = Target { calendar_id: CALENDAR.into(), event_id: "ev1".into(), moment: Some(moment(3)) };
    let done = account.remove(&target, Occurrences::ThisAndFollowing).await.expect("deleted");
    let Some(Undo::Rejoin { made: None, split, .. }) = &done.undo else { panic!("joined back: {:?}", done.undo) };
    assert_eq!(split.edits.len(), 1);
    account.undo(done.undo.as_ref().expect("an undo")).await.expect("undone");
    let back = sent(&fake, 3).await;
    let items = back["Events"].as_array().expect("changes");
    assert_eq!(items.len(), 2, "{back}");
    assert_eq!(items[0]["ID"], "ev1");
    assert!(!signed(&items[0]["Event"]).contains("UNTIL"), "its rule as it was");
    assert!(signed(&items[1]["Event"]).contains("RECURRENCE-ID"), "the fifth's change made again");
}

/// A range read once is kept: read again, Proton is not asked. The calendar's change log keeps it current: a changed
/// event fetched again by itself when next read, a deleted one gone, and Proton's "refresh" makes the range fetched
/// again. The calendar's bootstrap is kept the same way, and fetched again when its keys change.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_range_is_kept_and_followed_from_the_change_log() {
    let keys = bootstrap();
    let fake = calendar_with(FakeProton::new().await, &keys).await;
    let (_core, account) = fake.sign_in().await;
    // The event, and as it will be once changed elsewhere, as Proton keeps them: made on another fake with the same
    // calendar keys, whose account the bytes are taken from, so this account's store holds neither until it reads them
    // (Proton's answer to a change makes the store keep the event at once, and the range would read both).
    let scratch = calendar_with(FakeProton::new().await, &keys).await;
    let (_maker_core, maker) = scratch.sign_in().await;
    maker.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    maker.create_event(CALENDAR, &fields("Lab review, moved", 12, 13)).await.expect("made");
    let created = sent(&scratch, 0).await;
    let first = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    let changed = sent(&scratch, 1).await;
    let second = kept(&changed, &changed["Events"][0]["Event"]["SharedKeyPacket"]);
    assert_eq!(first["StartTime"], at(10).timestamp().as_second(), "the mock's times as Proton's");
    listing(&fake, &first, 4).await;
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    let titles = |read: &[cera_core::calendar::EventOccurrence]| read.iter().map(|found| found.summary.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read")), ["Lab review"]);
    let day = (at(9), at(12));
    assert_eq!(titles(&account.occurrences(CALENDAR, &day.0, &day.1).await.expect("read again")), ["Lab review"]);
    let listed = fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await;
    assert_eq!(listed.len(), 4, "a range inside the kept one is not asked for");
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/modelevents/latest")).await.len(), 1);
    let bootstraps = async || fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/bootstrap")).await.len();
    assert_eq!(bootstraps().await, 1, "the calendar's bootstrap kept from the first change on");

    // Changed elsewhere: the log gives its times, and the event is fetched by itself when read.
    let metadata = json!({ "ID": "ev1", "CalendarID": CALENDAR, "StartTime": second["StartTime"], "EndTime": second["EndTime"],
        "ModifyTime": second["ModifyTime"], "RRule": null, "UID": second["UID"], "RecurrenceID": null });
    let log = |since: &str, answer: Value| {
        Mock::given(method("GET"))
            .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/{since}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
    };
    log("m1", json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 0,
        "CalendarEvents": [{ "ID": "ev1", "Action": 2, "Event": metadata }] })).mount(fake.server()).await;
    stored(&fake, &second).await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"), "a change");
    assert_eq!(titles(&account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read")), ["Lab review, moved"]);
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events/ev1")).await.len(), 1, "fetched again once");

    // Nothing new: nothing changes.
    log("m2", json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 0, "CalendarEvents": [] }))
        .up_to_n_times(1)
        .mount(fake.server())
        .await;
    assert!(!account.poll_calendar(CALENDAR).await.expect("polled"));

    // Deleted elsewhere: gone without asking.
    log("m2", json!({ "Code": 1000, "CalendarModelEventID": "m3", "More": 0, "Refresh": 0,
        "CalendarEvents": [{ "ID": "ev1", "Action": 0 }] })).mount(fake.server()).await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"));
    assert!(account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read").is_empty());

    // Proton cannot say what changed: the range is fetched again.
    log("m3", json!({ "Code": 1000, "CalendarModelEventID": "m4", "More": 0, "Refresh": 1, "CalendarEvents": [] }))
        .mount(fake.server())
        .await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"));
    listing(&fake, &second, 4).await;
    assert_eq!(titles(&account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read")), ["Lab review, moved"]);
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await.len(), 8);
    assert_eq!(bootstraps().await, 1, "its bootstrap kept still");

    // A key of the calendar changed: its bootstrap is fetched again, the events stay. (Started over, the store
    // follows the log from the newest point the fake gives, `m1`.)
    log("m1", json!({ "Code": 1000, "CalendarModelEventID": "m5", "More": 0, "Refresh": 0,
        "CalendarKeys": [{ "ID": "key2", "Action": 1, "Key": { "ID": "key2", "CalendarID": CALENDAR } }] }))
        .with_priority(1)
        .mount(fake.server())
        .await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"));
    assert_eq!(titles(&account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read")), ["Lab review, moved"]);
    assert_eq!(bootstraps().await, 2);
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await.len(), 8, "the events kept");
}

/// A change shows in the store before Proton answers, and Proton's answer takes its place; one Proton refuses is
/// undone. Offline, a new event, a change to it and another event's deletion wait, shown as made, and go in order
/// once the connection is back, the new event under the ID Proton gives it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_shows_at_once_and_waits_while_offline() {
    let fake = calendar().await;
    let line = common::Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .mount(fake.server())
        .await;
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    let shown = async || -> Vec<(String, String)> {
        let read = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read");
        read.into_iter().map(|found| (found.event_id, found.summary)).collect()
    };
    assert!(shown().await.is_empty());
    // Proton keeps what it is sent, under `id`, after `delay`.
    let keeps = |id: &'static str, delay: u64| {
        move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let responses: Vec<Value> = body["Events"]
                .as_array()
                .expect("changes")
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let event = item.get("Event")?;
                    let mut kept = kept_event(event, &event["SharedKeyPacket"]);
                    kept["ID"] = json!(id);
                    Some(json!({ "Index": index, "Response": { "Code": 1000, "Event": kept } }))
                })
                .collect();
            ResponseTemplate::new(200)
                .set_body_json(json!({ "Code": 1001, "Responses": responses }))
                .set_delay(std::time::Duration::from_millis(delay))
        }
    };

    // Shown while the request is on its way, under an ID of Cera's own, then under Proton's.
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(keeps("ev1", 600))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(fake.server())
        .await;
    let review = fields("Lab review", 10, 11);
    // The event is stored, and shown, before its request goes, and the request then takes 600 ms to be answered: it is
    // looked for until it shows, not after a fixed time, which under load came before the store had it (a gate).
    let (made, early) = tokio::join!(account.create_event(CALENDAR, &review), async {
        let started = std::time::Instant::now();
        loop {
            let read = shown().await;
            if !read.is_empty() || started.elapsed() > std::time::Duration::from_secs(5) {
                return read;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    });
    assert_eq!(made.expect("made"), "ev1");
    assert_eq!(early.len(), 1);
    assert!(early[0].0.starts_with("cera-pending-") && early[0].1 == "Lab review", "{early:?}");
    assert_eq!(shown().await, [("ev1".to_owned(), "Lab review".to_owned())]);

    // Refused: as it was.
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001,
            "Responses": [{ "Index": 0, "Response": { "Code": 2001, "Error": "Invalid" } }] })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(fake.server())
        .await;
    assert!(account.create_event(CALENDAR, &fields("Lab refused", 12, 13)).await.is_err());
    assert_eq!(shown().await, [("ev1".to_owned(), "Lab review".to_owned())]);
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len();

    // Offline: made, changed and the other deleted, each shown at once.
    line.cut();
    let waiting = account.create_event(CALENDAR, &fields("Lab offline", 12, 13)).await.expect("waits");
    assert!(waiting.starts_with("cera-pending-"), "{waiting}");
    let renamed = fields("Lab offline renamed", 12, 13);
    account.update_event(CALENDAR, &waiting, &renamed).await.expect("waits");
    account.delete_event(CALENDAR, "ev1").await.expect("waits");
    assert_eq!(shown().await, [(waiting.clone(), "Lab offline renamed".to_owned())]);
    let marked = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read");
    assert!(marked.iter().all(|found| found.waiting), "each waiting change marked, for the window's clock");
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len(), syncs);

    // Back: the waiting changes go first, in order, the change folded into the one that made the event. Proton
    // refuses the deletion: it is undone, and kept for a window to tell.
    line.mend();
    let made_keeps = keeps("ev2", 0);
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            if body["Events"][0]["ID"] == "ev1" && body["Events"][0].get("DeletionReason").is_some() {
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001,
                    "Responses": [{ "Index": 0, "Response": { "Code": 2011, "Error": "Not allowed" } }] }))
            } else {
                made_keeps(request)
            }
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/m1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarModelEventID": "m1", "More": 0, "Refresh": 0 })))
        .mount(fake.server())
        .await;
    account.poll_calendar(CALENDAR).await.expect("polled");
    let all = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await;
    let syncs: Vec<Value> = all[syncs..]
        .iter()
        .map(|request| request.body_json().expect("JSON"))
        .collect();
    assert_eq!(syncs.len(), 2, "{syncs:?}");
    assert!(syncs[0]["Events"][0]["Event"]["SharedKeyPacket"].is_string(), "made, with its key");
    assert_eq!(syncs[1]["Events"], json!([{ "ID": "ev1", "DeletionReason": 0 }]));
    let mut now = shown().await;
    now.sort();
    assert_eq!(now, [("ev1".to_owned(), "Lab review".to_owned()), ("ev2".to_owned(), "Lab offline renamed".to_owned())]);
    assert!(account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read").iter().all(|found| !found.waiting), "sent");
    assert_eq!(account.event(CALENDAR, &waiting).await.expect("Proton's ID for Cera's").title, "Lab offline renamed");
    let refused = account.refused_calendar_changes().await.expect("refusals");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!((refused[0].event_id.as_str(), refused[0].kind), ("ev1", cera_core::calendar::OfflineChange::Deleted));
    assert!(refused[0].why.contains("Not allowed"), "{refused:?}");
    assert!(account.refused_calendar_changes().await.expect("refusals").is_empty(), "given once");
    // The event the refused deletion was undone on is back, marked with why until dismissed, which asks Proton nothing.
    let marked = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read");
    let back = marked.iter().find(|found| found.event_id == "ev1").expect("back in the grid");
    assert!(back.refused.as_deref().is_some_and(|why| why.contains("Not allowed")), "{:?}", back.refused);
    assert!(marked.iter().filter(|found| found.event_id != "ev1").all(|found| found.refused.is_none()), "only the one refused");
    let asked_before = fake.server().received_requests().await.expect("recorded").len();
    account.dismiss_refusal(CALENDAR, "ev1").await.expect("dismissed");
    assert!(account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read").iter().all(|found| found.refused.is_none()), "dismissed");
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), asked_before, "a dismissal asks Proton nothing");

    // Deleted at Proton: Cera's own ID for it goes too, and is not asked of Proton.
    account.delete_event(CALENDAR, "ev2").await.expect("deleted");
    assert!(account.event(CALENDAR, &waiting).await.is_err());
    let asked: Vec<String> = fake.server().received_requests().await.expect("recorded").iter().map(|request| request.url.path().to_owned()).collect();
    assert!(asked.iter().all(|path| !path.ends_with("/events/ev2") && !path.contains("cera-pending-")), "{asked:?}");
}

/// Cera's own change is kept from Proton's answer, which holds the event as Proton keeps it: a range read before
/// shows it at once, without asking Proton again.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_kept_from_protons_answer() {
    let fake = calendar().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(|request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let event = &body["Events"][0]["Event"];
            // Proton answers a delete with no item.
            let responses = if event.is_null() {
                json!([])
            } else {
                json!([{ "Index": 0, "Response": { "Code": 1000, "Event": kept_event(event, &event["SharedKeyPacket"]) } }])
            };
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    assert!(account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read").is_empty());

    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let read = account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read again");
    assert_eq!(read.iter().map(|found| found.summary.as_str()).collect::<Vec<_>>(), ["Lab review"]);
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await.len(), 4, "listed once");

    // Deleted: gone from the store with Proton's answer.
    account.delete_event(CALENDAR, "ev1").await.expect("deleted");
    assert!(account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read").is_empty());
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await.len(), 4, "still listed once");
}

/// A range asked of Proton before a change and answered after it does not put the event back as it was: the change
/// is kept after the range, under the calendar's lock. The range here is held 600 ms on its way, and the change is
/// made 200 ms into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_range_on_its_way_while_an_event_is_changed_keeps_the_change() {
    let fake = calendar().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .mount(fake.server())
        .await;
    // Proton keeps each change; a change after the first keeps the key packet the event was made with.
    let packet = std::sync::Arc::new(std::sync::Mutex::new(Value::Null));
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let event = &body["Events"][0]["Event"];
            let mut packet = packet.lock().expect("the packet");
            if event["SharedKeyPacket"].is_string() {
                *packet = event["SharedKeyPacket"].clone();
            }
            let responses = json!([{ "Index": 0, "Response": { "Code": 1000, "Event": kept_event(event, &packet) } }]);
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let this_week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    let last_week = (at(0).checked_sub(jiff::Span::new().days(7)).expect("a week"), at(0));
    let titles = async |range: &(Zoned, Zoned)| -> Vec<String> {
        account.occurrences(CALENDAR, &range.0, &range.1).await.expect("read").into_iter().map(|found| found.summary).collect()
    };
    assert!(titles(&this_week).await.is_empty());
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let before = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);

    // Last week's events, asked for now, come back with the event as it was before the change, late.
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "Code": 1000, "Events": [before], "More": 0 }))
                .set_delay(std::time::Duration::from_millis(600)),
        )
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (read, changed) = tokio::join!(titles(&last_week), async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        account.update_event(CALENDAR, "ev1", &fields("Lab review, moved", 12, 13)).await
    });
    changed.expect("changed");
    assert!(read.is_empty(), "last week has nothing of its own");
    assert_eq!(titles(&this_week).await, ["Lab review, moved"], "the change, not the range's older copy");
}

/// A window's watch on the store rings when a poll brings a change, so it reads its range again; a poll that finds
/// nothing new leaves it quiet. The calendar timer's plan goes by the account's last ask of the log (the first fetch's start, a
/// poll), so it asks only when due.
#[tokio::test(flavor = "multi_thread")]
async fn a_watch_rings_when_the_store_changes() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let first = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    listing(&fake, &first, 4).await;
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    account.occurrences(CALENDAR, &week.0, &week.1).await.expect("read");

    let watch = account.watch_calendar_store().await.expect("a watch");
    let quiet = tokio::time::timeout(std::time::Duration::from_millis(300), watch.next()).await;
    assert!(quiet.is_err(), "nothing changed yet");
    let log = |since: &str, answer: Value| {
        Mock::given(method("GET"))
            .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/{since}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
    };
    log("m1", json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 0,
        "CalendarEvents": [{ "ID": "ev1", "Action": 0 }] })).mount(fake.server()).await;
    let mut plan = cera_core::calendar::PollPlan::default();
    plan.windows(cera_core::calendar::Windows::InUse);
    assert!(!account.poll_due(&mut plan, &[CALENDAR.to_owned()]).await.expect("not due"), "the log's start asked a moment ago");
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"));
    tokio::time::timeout(std::time::Duration::from_secs(5), watch.next()).await.expect("rang").expect("a ring");
    assert!(!account.poll_due(&mut plan, &[CALENDAR.to_owned()]).await.expect("not due"), "asked again only when due");
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/modelevents/m1")).await.len(), 1, "the log asked once");
}

/// Reminders come from Proton's alarms, kept for the next two days: each with its event's words and the start of
/// the occurrence it is for; asked again neither for the alarms nor for the event while kept; one whose event is
/// gone dropped; one missed by more than a minute left out; one the change log deletes gone; one the change log
/// brings for an event the store lacks making the fetch due at once.
#[tokio::test(flavor = "multi_thread")]
async fn reminders_come_from_protons_alarms() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    // The calendar known to the store (its keys, its log), and the event one Proton lists and this account's store
    // lacks: made here and deleted again, its bytes are Proton's to list from elsewhere. (Left made, Proton's answer
    // would have put it in the store, and the reminder of an event just made asks for nothing.)
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let first = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    delete_answered(&fake).await;
    account.delete_event(CALENDAR, "ev1").await.expect("deleted");
    stored(&fake, &first).await;
    let fires = at(10).checked_sub(jiff::Span::new().minutes(15)).expect("a time");
    let alarms = json!({ "Code": 1000, "Alarms": [{
        "ID": "a1", "CalendarID": CALENDAR, "EventID": "ev1", "MemberID": "member1", "Action": 1,
        "Occurrence": fires.timestamp().as_second(), "EventOccurrence": at(10).timestamp().as_second(), "Trigger": "-PT15M",
    }, {
        // Its event deleted since: Proton's log keeps no account of that for alarms, and fetching it fails.
        "ID": "a2", "CalendarID": CALENDAR, "EventID": "gone", "MemberID": "member1", "Action": 1,
        "Occurrence": fires.timestamp().as_second(), "EventOccurrence": at(10).timestamp().as_second(), "Trigger": "-PT15M",
    }] });
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let recorded = cera_core::contract::recorded(&folder, "calendar-alarms").expect("a recorded shape");
    assert!(cera_core::contract::fits(&recorded, &cera_core::contract::shape(&alarms)).is_empty(), "the mock fits Proton's");
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/alarms")))
        .respond_with(ResponseTemplate::new(200).set_body_json(alarms))
        .expect(1)
        .mount(fake.server())
        .await;

    let now = at(9).timestamp();
    let calendars = [CALENDAR.to_owned()];
    let day = jiff::SignedDuration::from_hours(24);
    let due = account.reminders(&calendars, now, day).await.expect("reminders");
    assert_eq!(due.len(), 1);
    assert_eq!((due[0].title.as_str(), due[0].location.as_deref()), ("Lab review", Some("The lab")));
    assert_eq!((due[0].fires_at, due[0].starts_at), (fires.timestamp(), at(10).timestamp()));
    assert_eq!(account.reminders(&calendars, now, day).await.expect("again"), due, "from the store");
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events/ev1")).await.len(), 1);
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events/gone")).await.len(), 1, "dropped once gone");
    assert!(account.reminders(&calendars, now, jiff::SignedDuration::from_mins(30)).await.expect("soon").is_empty());
    let late = fires.timestamp().checked_add(jiff::SignedDuration::from_mins(2)).expect("a time");
    assert!(account.reminders(&calendars, late, day).await.expect("late").is_empty(), "missed by more than a minute");

    let kept_until = account.reminders_kept_until(&calendars, now).await.expect("read").expect("a span kept");
    assert!(kept_until > now, "nothing to fetch while the span and its events are kept");

    // An event made elsewhere comes with its alarm from the change log, but only its times: its reminder is due to be
    // fetched at once, not when the span runs out.
    let fresh = json!({ "ID": "a3", "CalendarID": CALENDAR, "EventID": "fresh", "MemberID": "member1", "Action": 1,
        "Occurrence": fires.timestamp().as_second(), "EventOccurrence": at(10).timestamp().as_second(), "Trigger": "-PT15M" });
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/m1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarModelEventID": "m2",
            "More": 0, "Refresh": 0, "CalendarAlarms": [{ "ID": "a1", "Action": 0 }, { "ID": "a3", "Action": 1, "Alarm": fresh }] })))
        .mount(fake.server())
        .await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"));
    let kept_until = account.reminders_kept_until(&calendars, now).await.expect("read").expect("a span kept");
    assert!(kept_until <= now, "an alarm's event to fetch");
    // Proton no longer has it: it goes with its alarm, and nothing is due.
    account.keep_reminders(&calendars, now).await.expect("kept");
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events/fresh")).await.len(), 1);
    assert!(account.reminders_kept_until(&calendars, now).await.expect("read").expect("a span kept") > now);
    assert!(account.reminders(&calendars, now, day).await.expect("after").is_empty(), "deleted");
}

/// Proton and the attendees' keys as an event with attendees needs them: the change made answered with the event as
/// Proton keeps it, canonical addresses, zones, the mail sent; a Proton attendee (the SDK's other test user) and
/// an outside one (`someone@example.com`). Gives the made event's key packet, once it is made.
pub(crate) async fn invitations(fake: &FakeProton) -> std::sync::Arc<std::sync::Mutex<Value>> {
    use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
    const OUTSIDE: &str = "someone@example.com";
    let packet = std::sync::Arc::new(std::sync::Mutex::new(Value::Null));
    let kept_packet = packet.clone();
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let item = &body["Events"][0];
            let responses = match item.get("Event") {
                None => json!([]),
                Some(event) if item.get("ID").is_none() => {
                    *kept_packet.lock().expect("the packet") = event["SharedKeyPacket"].clone();
                    json!([{ "Index": 0, "Response": { "Code": 1000, "Event": kept_event(event, &event["SharedKeyPacket"]) } }])
                }
                Some(event) => {
                    // A change is answered with the event as Proton keeps it, under its ID, in the packet it was made with.
                    let held = kept_packet.lock().expect("the packet").clone();
                    let packet = if event["SharedKeyPacket"].is_string() { event["SharedKeyPacket"].clone() } else { held };
                    let mut kept = kept_event(event, &packet);
                    kept["ID"] = item["ID"].clone();
                    json!([{ "Index": 0, "Response": { "Code": 1000, "Event": kept } }])
                }
            };
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/addresses/canonical"))
        .respond_with(|request: &wiremock::Request| {
            let responses: Vec<Value> = request
                .url
                .query_pairs()
                .filter(|(key, _)| key == "Emails[]")
                .map(|(_, email)| json!({ "Email": email, "Response": { "Code": 1000, "CanonicalEmail": email.to_lowercase() } }))
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/vtimezones"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Timezones": {} })))
        .mount(fake.server())
        .await;
    let mut sent_message = mail_common::test_utils::message_body::message_body_test_message_simple();
    sent_message.metadata.label_ids = vec![
        mail_core_api::services::proton::LabelId::from("2".to_owned()),
        mail_core_api::services::proton::LabelId::from("7".to_owned()),
    ];
    let mut answer = json!({ "Code": 1000, "Sent": serde_json::to_value(&sent_message).expect("JSON") });
    answer["Sent"]["Attachments"] = json!([]);
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/messages/send/direct"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(fake.server())
        .await;
    let keys = fake.proton.core_test_context();
    keys.mock_get_keys_all(TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user()).await;
    keys.mock_get_keys_all(
        OUTSIDE,
        mail_core_api::services::proton::GetKeysAllResponse {
            address_keys: Default::default(),
            catch_all_keys: None,
            is_proton: false,
            proton_mx: false,
            unverified_keys: None,
            warnings: vec![],
        },
    )
    .await;
    packet
}

/// An event with attendees is made as the web calendar makes one: the event alone first, then the invitation mailed
/// to each (with the event's shared ID and session key), then the attendees added with their tokens, the session key
/// sealed to the Proton attendee's key alone. Taking one off mails them a cancellation and tells Proton; deleting
/// the event mails the rest a cancellation first.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_with_attendees_goes_with_its_invitations() {
    use cera_core::calendar::Invitee;
    use mail_core_common::test_utils::addresses_public::TEST_OTHER_USER_EMAIL;
    const OUTSIDE: &str = "someone@example.com";
    let fake = calendar().await;
    let packet = invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;

    let invited = EventFields {
        attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL), Invitee { optional: true, ..Invitee::new(OUTSIDE) }],
        ..fields("Planning", 10, 11)
    };
    assert_eq!(account.create_event(CALENDAR, &invited).await.expect("made"), "ev1");

    // The event alone first, organized by the calendar's address.
    let first = sent(&fake, 0).await;
    let event = &first["Events"][0]["Event"];
    assert!(event.get("AttendeesEventContent").is_none());
    assert!(event["SharedEventContent"][0]["Data"].as_str().expect("signed").contains("ORGANIZER;CN="));

    // The invitation, to both, as a request with what Proton's apps take the event in by.
    let mails = fake.requests("POST", "/mail/v4/messages/send/direct").await;
    assert_eq!(mails.len(), 1);
    let mail: Value = mails[0].body_json().expect("JSON");
    assert_eq!(mail["Message"]["Subject"], "Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM (GMT+01:00)");
    let to: Vec<&str> = mail["Message"]["ToList"].as_array().expect("to").iter().filter_map(|to| to["Address"].as_str()).collect();
    assert_eq!(to.len(), 2);
    assert!(to.contains(&TEST_OTHER_USER_EMAIL) && to.contains(&OUTSIDE));
    assert_eq!(mail["Message"]["Attachments"][0]["Filename"], "invite.ics");
    assert_eq!(mail["Message"]["Attachments"][0]["MIMEType"], "text/calendar; method=request");

    // Then the attendees, each with a token, the Proton one given the session key.
    let second = sent(&fake, 1).await;
    let item = &second["Events"][0];
    assert_eq!(item["ID"], "ev1");
    let event = &item["Event"];
    assert_eq!(event["IsOrganizer"], 1);
    assert!(event.get("SharedKeyPacket").is_none());
    let attendees = event["Attendees"].as_array().expect("attendees");
    assert_eq!(attendees.len(), 2);
    assert!(attendees.iter().all(|attendee| attendee["Status"] == 0 && attendee["Token"].as_str().is_some_and(|token| token.len() == 40)));
    assert_eq!(event["AttendeesEventContent"][0]["Type"], 3);
    let added = event["AddedProtonAttendees"].as_array().expect("added");
    assert_eq!(added.len(), 1);
    assert_eq!(added[0]["Email"], TEST_OTHER_USER_EMAIL);

    // As Proton keeps it now: the attendees read back, the outside one optional.
    let stored = kept_event(event, &packet.lock().expect("the packet").clone());
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": stored })))
        .mount(fake.server())
        .await;
    let read = account.event(CALENDAR, "ev1").await.expect("read");
    assert_eq!(read.attendees, invited.attendees);

    // The outside attendee taken off: a cancellation to them alone, and Proton told.
    let fewer = EventFields { attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL)], ..read };
    account.update_event(CALENDAR, "ev1", &fewer).await.expect("changed");
    let mails = fake.requests("POST", "/mail/v4/messages/send/direct").await;
    assert_eq!(mails.len(), 2, "nothing the invitation says changed, so no update");
    let cancel: Value = mails[1].body_json().expect("JSON");
    assert!(cancel["Message"]["Subject"].as_str().expect("subject").starts_with("Cancellation of an event"));
    assert_eq!(cancel["Message"]["ToList"].as_array().expect("to").len(), 1);
    assert_eq!(cancel["Message"]["ToList"][0]["Address"], OUTSIDE);
    assert_eq!(cancel["Message"]["Attachments"][0]["MIMEType"], "text/calendar; method=cancel");
    let third = sent(&fake, 2).await;
    assert_eq!(third["Events"][0]["Event"]["RemovedAttendeeAddresses"], json!([OUTSIDE]));
    assert_eq!(third["Events"][0]["Event"]["Attendees"].as_array().expect("attendees").len(), 1);

    // Deleted: the one left gets a cancellation before the event goes.
    account.delete_event(CALENDAR, "ev1").await.expect("deleted");
    let mails = fake.requests("POST", "/mail/v4/messages/send/direct").await;
    assert_eq!(mails.len(), 3);
    let last: Value = mails[2].body_json().expect("JSON");
    // The event as Proton now keeps it, after the outside attendee was taken off, names the one left (the store kept
    // Proton's answer; the old answer named the event alone, and the store read it again as it had first been given).
    assert_eq!(last["Message"]["ToList"].as_array().expect("to").len(), 1, "the event as Proton now keeps it");
    assert!(sent(&fake, 3).await["Events"][0].get("DeletionReason").is_some());
}

/// The `invite.ics` of an attendee's answer by mail, for the next test.
struct Ics(String);

impl mail_crypto_inbox::attachment::EncryptableAttachment for Ics {
    fn attachment_data(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// `ics` sealed to the test account's address key, as a sender seals an attachment.
fn sealed_ics<P: mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync>(
    pgp: &P,
    ics: &str,
) -> mail_crypto_inbox::attachment::EncryptedAttachment {
    use mail_crypto_inbox::attachment::EncryptableAttachment as _;
    use mail_crypto_inbox::proton_crypto_account::keys::UnlockedAddressKeys;
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let key = &message_body_test_addresses()[0].keys.0[0];
    let address_key = LocalAddressKey {
        private_key: key.private_key.clone(),
        token: key.token.clone(),
        signature: key.signature.clone(),
        flags: key.flags.unwrap_or_default(),
        primary: key.primary,
    }
    .unlock_and_assign_key_id(pgp, key.id.clone(), &user_key)
    .expect("the address key");
    let keys: UnlockedAddressKeys<P> = UnlockedAddressKeys::from(address_key);
    Ics(ics.to_owned()).attachment_encrypt_and_sign(pgp, &keys.primary_for_mail().expect("a primary key")).expect("sealed")
}

/// The test account's simple message carrying `ics` as its calendar attachment, sealed to the account's address key.
fn mail_with_ics(ics: &str) -> mail_api::services::proton::response_data::Message {
    use mail_api::services::proton::prelude::{
        AttachmentId, AttachmentMetadata, ContentDisposition, Disposition, MessageAttachment, MessageAttachmentHeaders,
    };
    use mail_crypto_inbox::attachment::KeyPackets;
    let sealed = sealed_ics(&new_pgp_provider(), ics);
    let mut message = mail_common::test_utils::message_body::message_body_test_message_simple();
    message.metadata.subject = "Accepted: Planning".into();
    message.metadata.attachments_metadata = vec![AttachmentMetadata {
        id: AttachmentId::from(ICS_ATTACHMENT),
        size: 0,
        name: "invite.ics".into(),
        mime_type: "text/calendar".into(),
        disposition: Disposition::Attachment,
    }];
    message.body.attachments = vec![MessageAttachment {
        id: AttachmentId::from(ICS_ATTACHMENT),
        disposition: Disposition::Attachment,
        enc_signature: None,
        headers: MessageAttachmentHeaders {
            content_disposition: ContentDisposition::One("attachment".into()),
            content_id: None,
            content_transfer_encoding: None,
            image_height: None,
            image_width: None,
        },
        key_packets: KeyPackets::new_from_bytes(&sealed.metadata.key_packets),
        mime_type: "text/calendar".into(),
        name: "invite.ics".into(),
        signature: None,
        size: 0,
    }];
    ICS_DATA.with(|data| *data.borrow_mut() = sealed.data);
    message
}

const ICS_ATTACHMENT: &str = "ics-1";

thread_local! {
    static ICS_DATA: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// An event the person organizes with a Proton attendee and an outside one (`someone@example.com`), made, and in the
/// inbox the outside attendee's acceptance by mail. Proton gives the event without the answer the first time it is
/// looked up by its UID, then with it, and takes the answer into the event (`PUT` of the attendee). Gives the account,
/// the answer's message, the event as Proton keeps it, and the outside attendee's ID.
pub(crate) async fn an_answer_in_the_inbox() -> (FakeProton, cera_core::core::Core, cera_core::core::OpenAccount, u64, Value, String) {
    use cera_core::calendar::Invitee;
    use mail_common::datatypes::SystemLabelId as _;
    use mail_core_api::services::proton::LabelId;
    use mail_core_common::test_utils::addresses_public::TEST_OTHER_USER_EMAIL;
    const OUTSIDE: &str = "someone@example.com";
    let organizer = message_body_test_addresses()[0].email.clone();
    let ics = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\n\
         UID:planning@example.com\r\nDTSTAMP:20261227T090000Z\r\nDTSTART:20261228T090000Z\r\n\
         DTEND:20261228T100000Z\r\nSEQUENCE:0\r\nSUMMARY:Planning\r\nORGANIZER:mailto:{organizer}\r\n\
         ATTENDEE;CN=Someone;PARTSTAT=ACCEPTED:mailto:{OUTSIDE}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    let message = mail_with_ics(&ics);
    let params = mail_common::test_utils::init::Params {
        message_count: vec![mail_api::services::proton::response_data::MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }],
        ..mail_common::test_utils::message_body::message_body_test_params()
    };
    let fake = calendar_on(FakeProton::with(params).await).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.metadata.clone()]).await;
    fake.proton.mock_get_message_with_expected(&message.metadata.id, message.clone(), 1).await;
    fake.proton.mock_get_attachment_data(ICS_ATTACHMENT.into(), ICS_DATA.with(|data| data.borrow().clone()), 1).await;
    let packet = invitations(&fake).await;
    let (core, account) = fake.sign_in().await;

    let invited = EventFields {
        attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL), Invitee::new(OUTSIDE)],
        ..fields("Planning", 10, 11)
    };
    account.create_event(CALENDAR, &invited).await.expect("made");
    let stored = kept_event(&sent(&fake, 1).await["Events"][0]["Event"], &packet.lock().expect("the packet").clone());
    let outside = stored["Attendees"][1]["ID"].as_str().expect("an attendee ID").to_owned();
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [stored] })))
        .up_to_n_times(1)
        .with_priority(2)
        .mount(fake.server())
        .await;
    let mut answered = stored.clone();
    answered["Attendees"][1]["Status"] = json!(3);
    answered["Attendees"][1]["UpdateTime"] = json!(1_798_362_000);
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [answered] })))
        .with_priority(3)
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1/attendees/{outside}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    (fake, core, account, inbox[0].id, stored, outside)
}

/// An outside attendee's answer by mail to an event the person organizes is put into the event, as the web mail
/// app does when the organizer opens it: the attendee's answer at Proton, with the time of the answer; read again,
/// it changes nothing, since the event holds it already.
#[tokio::test(flavor = "multi_thread")]
async fn an_outside_attendees_answer_by_mail_goes_into_the_event() {
    use cera_core::calendar::ReplyState;
    use cera_core::invitations::Answer;
    let (fake, _core, account, id, _, outside) = an_answer_in_the_inbox().await;
    let reply = account.apply_reply(id).await.expect("read").expect("an answer");
    assert_eq!(reply.state, ReplyState::Applied);
    assert_eq!((reply.title.as_str(), reply.from.email.as_str(), reply.answer), ("Planning", "someone@example.com", Some(Answer::Yes)));
    let put = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/ev1/attendees/{outside}")).await;
    assert_eq!(put.len(), 1);
    let body: Value = put[0].body_json().expect("JSON");
    assert_eq!((body["Status"].clone(), body["UpdateTime"].clone()), (json!(3), json!(1_798_362_000)));

    // Opened again, Proton holding the answer: nothing to do.
    let again = account.apply_reply(id).await.expect("read").expect("an answer");
    assert_eq!(again.state, ReplyState::Known);
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/ev1/attendees/{outside}")).await.len(), 1);
}

/// A person's first calendar is made as the web calendar makes it: for their address, in one of Proton's colours,
/// its key given to Proton apart, the zone they are in kept following them. The key opens through the SDK as
/// Proton gives it back, so an event can be made in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_calendar_is_made_with_a_key_the_sdk_opens() {
    use base64::Engine as _;
    use mail_crypto_inbox::proton_crypto::crypto::{ArmorerSync as _, PGPProviderSync as _};
    const MADE: &str = "cal-new";
    let fake = calendar().await;
    Mock::given(method("POST"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendar": { "ID": MADE, "Members": [] } })))
        .expect(1)
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/api/calendar/v1/{MADE}/keys")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Passphrase": { "Flags": 1 } })))
        .expect(1)
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/calendar/v1/user-settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    assert_eq!(account.create_first_calendar().await.expect("made"), MADE);
    let made: Value = fake.requests("POST", "/calendar/v1").await[0].body_json().expect("JSON");
    assert_eq!(made["Name"], cera_core::calendar::FIRST_CALENDAR_NAME);
    assert_eq!(made["Display"], 1);
    assert!(cera_core::calendar::CALENDAR_COLOURS.contains(&made["Color"].as_str().expect("a colour")));
    assert_eq!(made["AddressID"], message_body_test_addresses()[0].id.to_string());
    let settings: Value = fake.requests("PUT", "/calendar/v1/user-settings").await[0].body_json().expect("JSON");
    assert_eq!(settings["AutoDetectPrimaryTimezone"], 1);

    // Proton gives the passphrase back as one message, its key packet and data packet together.
    let keys: Value = fake.requests("POST", &format!("/calendar/v1/{MADE}/keys")).await[0].body_json().expect("JSON");
    let packet = |name: &str| base64::prelude::BASE64_STANDARD.decode(keys["Passphrase"][name].as_str().expect("a packet")).expect("base64");
    let message = [packet("KeyPacket"), packet("DataPacket")].concat();
    let armored = String::from_utf8(new_pgp_provider().armorer().armor_message(message).expect("armored")).expect("text");
    let mut made_bootstrap = bootstrap();
    made_bootstrap.keys[0].private_key = keys["PrivateKey"].as_str().expect("a key").into();
    made_bootstrap.passphrase.member_passphrases[0].passphrase = armored;
    made_bootstrap.passphrase.member_passphrases[0].signature = keys["Signature"].as_str().expect("a signature").into();
    let mut answer = serde_json::to_value(made_bootstrap).expect("JSON");
    answer["Code"] = json!(1000);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{MADE}/bootstrap")))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(fake.server())
        .await;
    next_made_in(&fake, MADE, "ev9", Value::Null).await;
    latest(&fake, MADE).await;
    assert_eq!(account.create_event(MADE, &fields("In the new calendar", 10, 11)).await.expect("made there"), "ev9");
}

/// The calendars as the window groups them: the person's own, one shared with them, a subscription and holidays, each
/// with whether the web calendar shows it, in the web calendar's order; the list kept a while, so a second look asks
/// Proton nothing. The mock fits Proton's recorded answer.
#[tokio::test(flavor = "multi_thread")]
async fn the_calendars_are_told_apart_and_kept_a_while() {
    use cera_core::calendar::CalendarKind;
    let fake = FakeProton::new().await;
    let me = message_body_test_addresses()[0].email.clone();
    let calendar = |id: &str, kind: u8, owner: &str, priority: i64, display: u8| {
        json!({ "ID": id, "Type": kind, "CreateTime": 1, "Owner": { "Email": owner }, "Members": [{
            "ID": format!("m-{id}"), "CalendarID": id, "AddressID": "a1", "Email": me, "Name": id, "Color": "#273EB2",
            "Description": "", "Display": display, "Flags": 1, "Permissions": 127, "Priority": priority }] })
    };
    let answer = json!({ "Code": 1000, "Calendars": [
        calendar("holidays", 2, "holidays@proton.me", 1, 1),
        calendar("theirs", 0, "anna@example.org", 2, 1),
        calendar("second", 0, &me, 3, 0),
        calendar("feed", 1, &me, 4, 1),
        calendar("first", 0, &me, 1, 1),
    ] });
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let recorded = cera_core::contract::recorded(&folder, "calendars").expect("a recorded shape");
    assert!(cera_core::contract::fits(&recorded, &cera_core::contract::shape(&answer)).is_empty());
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let calendars = account.calendars().await.expect("listed");
    let shown: Vec<(&str, CalendarKind, bool)> =
        calendars.iter().map(|calendar| (calendar.id.as_str(), calendar.kind, calendar.shown_at_proton)).collect();
    assert_eq!(
        shown,
        [
            ("first", CalendarKind::Mine, true),
            ("second", CalendarKind::Mine, false),
            ("theirs", CalendarKind::Shared, true),
            ("feed", CalendarKind::Subscribed, true),
            ("holidays", CalendarKind::Holidays, true),
        ]
    );
    assert_eq!(calendars[2].owner, "anna@example.org");
    assert_eq!(calendars[0].email, me);
    account.calendars().await.expect("listed again");
    assert_eq!(fake.requests("GET", "/calendar/v1").await.len(), 1, "kept, not asked again");
}

/// A period as the window reads it: an event with attendees the person was invited to says their answer, found by
/// the calendar's address, with the organizer and every attendee's answer, its notes and its meeting link; the one
/// who organizes it is not invited. Proton's range limit: a longer range is asked in parts, and two reads of the
/// same weeks at once ask Proton once.
#[tokio::test(flavor = "multi_thread")]
async fn a_period_says_who_is_invited_and_asks_proton_within_its_limits() {
    use cera_core::calendar::{CalendarInfo, CalendarKind, Invitee, Invited};
    use cera_core::invitations::Answer;
    use mail_core_common::test_utils::addresses_public::TEST_OTHER_USER_EMAIL;
    let fake = calendar().await;
    let packet = invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let invited = EventFields {
        description: "Notes, then the call: https://us02web.zoom.us/j/123456?pwd=abc".to_owned(),
        attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL), Invitee::new("someone@example.com")],
        ..fields("Planning", 10, 11)
    };
    account.create_event(CALENDAR, &invited).await.expect("made");
    let added = sent(&fake, 1).await;
    let mut stored = kept_event(&added["Events"][0]["Event"], &packet.lock().expect("the packet").clone());
    // As the invited one's copy: they do not organize it, and they said yes.
    stored["IsOrganizer"] = json!(0);
    stored["Attendees"][0]["Status"] = json!(3);
    listing(&fake, &stored, 4).await;
    let info = |email: &str| CalendarInfo {
        id: CALENDAR.to_owned(),
        name: "My calendar".to_owned(),
        color: "#273EB2".to_owned(),
        kind: CalendarKind::Mine,
        email: email.to_owned(),
        owner: email.to_owned(),
        shown_at_proton: true,
        member_id: "member1".to_owned(),
        description: String::new(),
        writable: true,
        disabled: false,
    };
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    let read = account.period(&[info(TEST_OTHER_USER_EMAIL)], &week.0, &week.1).await.expect("read");
    assert_eq!(read.len(), 1);
    let event = &read[0];
    assert_eq!(event.invited, Some(Invited { answer: Some(Answer::Yes) }));
    assert_eq!(event.attendees.len(), 2);
    assert_eq!(event.attendees[1].answer, None, "the other has not answered");
    assert!(event.organizer.as_ref().is_some_and(|organizer| organizer.email == message_body_test_addresses()[0].email));
    assert_eq!(event.link.as_deref(), Some("https://us02web.zoom.us/j/123456?pwd=abc"));
    assert!(event.description.as_deref().is_some_and(|notes| notes.starts_with("Notes")));
    assert!(!event.waiting);
    let organizer = account.period(&[info(&message_body_test_addresses()[0].email)], &week.0, &week.1).await.expect("read");
    assert_eq!(organizer[0].invited, None, "the organizer is not invited to their own event");
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await.len(), 4, "the week kept");

    // Two reads at once of a range longer than Proton answers: asked once, in two parts within the limit.
    let quarter = (at(0).checked_add(jiff::Span::new().days(30)).expect("later"), at(0).checked_add(jiff::Span::new().days(130)).expect("later"));
    listing(&fake, &stored, 8).await;
    let calendars = [info(TEST_OTHER_USER_EMAIL)];
    let (first, second) = tokio::join!(account.period(&calendars, &quarter.0, &quarter.1), account.period(&calendars, &quarter.0, &quarter.1));
    first.expect("read");
    second.expect("read");
    let asked = fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await;
    assert_eq!(asked.len(), 4 + 8, "two parts of four kinds, once");
    for request in &asked[4..] {
        let query: std::collections::HashMap<String, String> = request.url.query_pairs().into_owned().collect();
        let (start, end): (i64, i64) = (query["Start"].parse().expect("a start"), query["End"].parse().expect("an end"));
        assert!(end - start <= cera_core::calendar::LONGEST_FETCH.as_secs(), "within Proton's limit");
    }
}

/// Proton's sync answering a delete with no event, once.
async fn delete_answered(fake: &FakeProton) {
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": [] })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(fake.server())
        .await;
}

/// A window's changes each come with what puts them back (`cera_core::calendar::changes`): an event made is deleted,
/// a change written back as it was, a deleted event made again.
#[tokio::test(flavor = "multi_thread")]
async fn each_change_is_undone() {
    use cera_core::calendar::{Occurrences, Target, Undo};
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;

    let done = account.make(CALENDAR, &fields("Cera lab test", 10, 11)).await.expect("made");
    assert_eq!(done.undo, Some(Undo::Delete { calendar_id: CALENDAR.into(), event_id: "ev1".into() }));
    let made = sent(&fake, 0).await;
    let first = kept(&made, &made["Events"][0]["Event"]["SharedKeyPacket"]);
    stored(&fake, &first).await;

    let target = Target { calendar_id: CALENDAR.into(), event_id: "ev1".into(), moment: None };
    let done = account.change(&target, Occurrences::All, &fields("Cera lab test, later", 12, 13)).await.expect("changed");
    let Some(Undo::Rewrite { fields: before, event_id, .. }) = &done.undo else { panic!("written back: {:?}", done.undo) };
    assert_eq!((event_id.as_str(), before.title.as_str()), ("ev1", "Cera lab test"));
    assert_eq!(before.when, fields("", 10, 11).when);
    assert!(signed(&sent(&fake, 1).await["Events"][0]["Event"]).contains("T120000"), "the change went");
    account.undo(done.undo.as_ref().expect("an undo")).await.expect("undone");
    let back = sent(&fake, 2).await;
    assert_eq!(back["Events"][0]["ID"], "ev1");
    assert!(signed(&back["Events"][0]["Event"]).contains("DTSTART;TZID=Europe/Copenhagen:20261228T100000"), "back as it was");

    delete_answered(&fake).await;
    let done = account.remove(&target, Occurrences::All).await.expect("deleted");
    assert_eq!(sent(&fake, 3).await["Events"][0], json!({ "ID": "ev1", "DeletionReason": 0 }));
    let Some(Undo::Remake { fields: gone, .. }) = &done.undo else { panic!("made again: {:?}", done.undo) };
    assert_eq!(gone.title, "Cera lab test");
    account.undo(done.undo.as_ref().expect("an undo")).await.expect("undone");
    let again = sent(&fake, 4).await;
    assert!(again["Events"][0].get("ID").is_none() && again["Events"][0]["Event"]["SharedKeyPacket"].is_string(), "a new event");
}

/// No change means no event (maintainer, 2026-12-27): a new event nothing was changed in is never sent, however much it
/// was looked at; one with only a changed time, only a note, only a place or only a title is made, once, as any event
/// made, with Undo.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_event_nothing_was_changed_in_is_never_sent() {
    use cera_core::calendar::{Draft, Undo};
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let syncs = || async { fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len() };

    // As it was made, and with changes put back: nothing to make.
    let mut draft = Draft::new(CALENDAR, fields("", 10, 11).when);
    assert!(account.make_draft(&draft).await.expect("nothing to make").is_none(), "as it was made");
    draft.set_title("   ");
    draft.set_description("  ");
    assert!(account.make_draft(&draft).await.expect("nothing to make").is_none(), "only spaces");
    draft.set_when(fields("", 11, 12).when);
    draft.set_title("Lunch");
    draft.set_when(fields("", 10, 11).when);
    draft.set_title("");
    assert!(account.make_draft(&draft).await.expect("nothing to make").is_none(), "every change put back");
    assert_eq!(syncs().await, 0, "nothing sent");

    // Each change alone makes it, in one request.
    type Change = (&'static str, fn(&mut Draft), &'static str);
    let changes: [Change; 4] = [
        ("a title", |draft| draft.set_title("  Lunch  "), "T100000"),
        ("a time", |draft| draft.set_when(fields("", 12, 13).when), "T120000"),
        ("a note", |draft| draft.set_description("Bring the plans"), "T100000"),
        ("a place", |draft| draft.set_location("Café Noir"), "T100000"),
    ];
    for (n, (what, change, written)) in changes.into_iter().enumerate() {
        let mut draft = Draft::new(CALENDAR, fields("", 10, 11).when);
        change(&mut draft);
        let done = account.make_draft(&draft).await.expect("made").unwrap_or_else(|| panic!("{what} makes it"));
        // Proton names each event it makes (the fake's ev1, ev2, in the order made), as it does.
        assert_eq!(done.undo, Some(Undo::Delete { calendar_id: CALENDAR.into(), event_id: format!("ev{}", n + 1) }), "{what}");
        assert_eq!(syncs().await, n + 1, "{what}: one request");
        // The words are encrypted; the times, signed in the clear, show which change went.
        let clear = signed(&sent(&fake, n).await["Events"][0]["Event"]);
        assert!(clear.contains(written), "{what}: {clear}");
    }
}

/// An occurrence of a weekly event deleted alone is put back by Undo: its EXDATE taken off the series, the rule kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_occurrence_is_put_back() {
    use cera_core::calendar::{Occurrences, Target, Undo};
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let series = weekly(&fake, &account).await;
    let target = Target { calendar_id: CALENDAR.into(), event_id: "ev1".into(), moment: Some(moment(2)) };
    let done = account.remove(&target, Occurrences::This).await.expect("deleted");
    let deleted = sent(&fake, 1).await;
    assert!(signed(&deleted["Events"][0]["Event"]).contains("EXDATE;TZID=Europe/Copenhagen:20270111T100000"));
    let Some(Undo::Restore { moment: kept_moment, edit, .. }) = &done.undo else { panic!("put back: {:?}", done.undo) };
    assert_eq!((*kept_moment, edit.is_none()), (moment(2), true));

    let with_exdate = kept_event(&deleted["Events"][0]["Event"], &series["SharedKeyPacket"]);
    chained(&fake, &[&with_exdate]).await;
    account.undo(done.undo.as_ref().expect("an undo")).await.expect("undone");
    let restored = signed(&sent(&fake, 2).await["Events"][0]["Event"]);
    assert!(!restored.contains("EXDATE") && restored.contains("RRULE:FREQ=WEEKLY"), "{restored}");
}

/// An event's times in a zone Proton refuses ("The time zone is not supported") are written in the zone Proton keeps
/// for it, at the same moment, as the web calendar writes them: `Etc/UTC`, a Linux system's with no zone chosen, as
/// UTC, and `Etc/GMT-1` as Paris.
#[tokio::test(flavor = "multi_thread")]
async fn a_zone_proton_refuses_is_written_as_the_one_it_keeps() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    for zone in ["Etc/UTC", "Etc/GMT-1", "US/Pacific"] {
        let zone = jiff::tz::TimeZone::get(zone).expect("a zone");
        let start = jiff::civil::date(2027, 2, 1).at(9, 0, 0, 0).to_zoned(zone).expect("a time");
        let end = start.checked_add(jiff::Span::new().hours(1)).expect("later");
        account.create_event(CALENDAR, &EventFields { when: When::Timed { start, end }, ..fields("Cera lab test", 10, 11) }).await.expect("made");
    }
    let written = ["DTSTART:20270201T090000Z", "DTSTART;TZID=Europe/Paris:20270201T090000", "DTSTART;TZID=America/Los_Angeles:20270201T090000"];
    for (n, written) in written.into_iter().enumerate() {
        let clear = signed(&sent(&fake, n).await["Events"][0]["Event"]);
        assert!(clear.contains(written) && !clear.contains("Etc/") && !clear.contains("US/"), "{clear}");
    }
}

/// A system whose zone is an alias (`US/Pacific`, met on the Mac VM, 2026-12-30) read its calendar's first look in it,
/// and Proton refused the whole read ("The time zone is not supported", 2011). The range is asked in the zone the alias
/// links to, as the web calendar names it; the fake refuses the alias as Proton does.
#[tokio::test(flavor = "multi_thread")]
async fn a_range_in_an_alias_zone_is_asked_in_the_zone_it_links_to() {
    use wiremock::matchers::query_param;
    let fake = calendar().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .and(query_param("Timezone", "US/Pacific"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2011, "Error": "The time zone is not supported" })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .with_priority(2)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let from = jiff::civil::date(2027, 2, 1).at(0, 0, 0, 0).in_tz("US/Pacific").expect("a time");
    let to = from.checked_add(jiff::Span::new().days(7)).expect("a week");
    assert!(account.occurrences(CALENDAR, &from, &to).await.expect("read").is_empty());
    let asked = fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await;
    assert_eq!(asked.len(), 4, "one ask per kind of event, none refused and asked again");
    for request in asked {
        let zone = request.url.query_pairs().find(|(key, _)| key == "Timezone").map(|(_, value)| value.into_owned());
        assert_eq!(zone.as_deref(), Some("America/Los_Angeles"));
    }
}

/// The calendar settings Cera follows are Proton's, asked once and kept; Show Week Numbers and a calendar's `Display`
/// are written as the web calendar writes them, and a value Proton has already asks it nothing. The mock fits
/// Proton's recorded answer.
#[tokio::test(flavor = "multi_thread")]
async fn week_numbers_and_shown_calendars_are_protons() {
    use cera_core::settings::ProtonSetting;
    use wiremock::matchers::body_json;
    let fake = FakeProton::new().await;
    let settings = |week_numbers: u8| {
        json!({ "Code": 1000, "CalendarUserSettings": {
            "AutoAddConferenceLink": { "DisplayNotification": 1, "Provider": 1 }, "AutoDetectPrimaryTimezone": 1, "AutoImportInvite": 0,
            "DefaultCalendarID": "first", "DisplaySecondaryTimezone": 0, "DisplayWeekNumber": week_numbers, "InviteLocale": null,
            "PrimaryTimezone": "Europe/Copenhagen", "SecondaryTimezone": null, "ShareBusySchedule": 1, "ShowCancelled": 1, "ShowDeclined": 1,
            "ViewPreference": 2, "WeekLength": 7 } })
    };
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let recorded = cera_core::contract::recorded(&folder, "calendar-user-settings").expect("a recorded shape");
    assert!(cera_core::contract::fits(&recorded, &cera_core::contract::shape(&settings(1))).is_empty());
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/user-settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(settings(1)))
        .expect(1)
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/calendar/v1/user-settings"))
        .and(body_json(json!({ "DisplayWeekNumber": 0 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(settings(0)))
        .expect(1)
        .mount(fake.server())
        .await;
    let me = message_body_test_addresses()[0].email.clone();
    let calendar = |id: &str, display: u8| {
        json!({ "ID": id, "Type": 0, "CreateTime": 1, "Owner": { "Email": me }, "Members": [{
            "ID": format!("m-{id}"), "CalendarID": id, "AddressID": "a1", "Email": me, "Name": id, "Color": "#273EB2",
            "Description": "", "Display": display, "Flags": 1, "Permissions": 127, "Priority": 1 }] })
    };
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [calendar("first", 1), calendar("second", 0)] })))
        .expect(1)
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/calendar/v1/second/members/m-second"))
        .and(body_json(json!({ "Display": 1 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let read = account.calendar_settings().await.expect("read");
    assert_eq!((read.week_numbers, read.default_calendar.as_deref()), (true, Some("first")));
    assert!(account.set_week_numbers(true).await.expect("so already").week_numbers, "nothing asked");
    assert!(!account.set_week_numbers(false).await.expect("changed").week_numbers);
    assert!(!account.calendar_settings().await.expect("kept").week_numbers, "kept from Proton's answer");
    assert_eq!(account.set_proton(ProtonSetting::WeekNumbers(false)).await.expect("so already").week_numbers, Some(false));

    let calendars = account.calendars().await.expect("listed");
    assert!(calendars.iter().all(|calendar| calendar.writable && calendar.member_id == format!("m-{}", calendar.id)));
    account.set_calendar_shown("first", true).await.expect("shown already");
    account.set_calendar_shown("second", true).await.expect("shown");
    let calendars = account.calendars().await.expect("kept");
    assert!(calendars.iter().all(|calendar| calendar.shown_at_proton), "kept in the list");
    let default = cera_core::calendar::default_calendar(&calendars, Some(&read)).map(|calendar| calendar.id.clone());
    assert_eq!(default.as_deref(), Some("first"));
}

/// An invitation is answered from the calendar as from its message (`OpenAccount::answer_event`): the SDK's answering
/// puts the person's answer at Proton, turns on the event's reminders, and mails the organizer, from the calendar's
/// address, "Re: Invitation for an event …"; the event is read again so the window shows the answer. The same answer
/// again asks nothing of Proton and mails no one (the SDK would mail again), and Proton refusing an answer says
/// Proton's reason.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_is_answered_from_the_calendar_once() {
    use cera_core::calendar::{Answered, CalendarInfo, CalendarKind, Invitee, Invited};
    use cera_core::invitations::Answer;
    use cera_core::mail::MailError;
    use cera_core::problem::Problem;
    use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
    let fake = calendar().await;
    let packet = invitations(&fake).await;
    let organizer = message_body_test_addresses()[0].email.clone();
    fake.proton.core_test_context().mock_get_keys_all(&organizer, testdata_address_keys_other_user()).await;
    let (_core, account) = fake.sign_in().await;
    let invited = EventFields {
        attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL), Invitee::new("someone@example.com")],
        ..fields("Cera lab test", 10, 11)
    };
    account.create_event(CALENDAR, &invited).await.expect("made");
    let mut stored = kept_event(&sent(&fake, 1).await["Events"][0]["Event"], &packet.lock().expect("the packet").clone());
    // As the invited one's copy: they do not organize it, and have not answered.
    stored["IsOrganizer"] = json!(0);
    let attendee = stored["Attendees"][0]["ID"].as_str().expect("an attendee ID").to_owned();
    let event_path = format!("/api/calendar/v1/{CALENDAR}/events/ev1");
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [stored] })))
        .mount(fake.server())
        .await;
    let attendee_path = format!("/calendar/v1/{CALENDAR}/events/ev1/attendees/{attendee}");
    Mock::given(method("PUT"))
        .and(path(format!("/api/{}", attendee_path.trim_start_matches('/'))))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1/personal")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    // Proton's event afterwards, as read again: the answer given.
    let mut answered = stored.clone();
    answered["Attendees"][0]["Status"] = json!(1);
    Mock::given(method("GET"))
        .and(path(&event_path))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": answered })))
        .mount(fake.server())
        .await;

    let info = CalendarInfo {
        id: CALENDAR.to_owned(),
        name: "My calendar".to_owned(),
        color: "#273EB2".to_owned(),
        kind: CalendarKind::Mine,
        email: TEST_OTHER_USER_EMAIL.to_owned(),
        owner: TEST_OTHER_USER_EMAIL.to_owned(),
        shown_at_proton: true,
        member_id: "member1".to_owned(),
        description: String::new(),
        writable: true,
        disabled: false,
    };
    // Waiting for the answer: the Invitations row lists it.
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    listing(&fake, &stored, 4).await;
    let waiting = account.waiting_invitations(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].summary, "Cera lab test");
    // A second look a little later asks Proton nothing (whole days are read), and a range reaching a little past
    // the kept one asks for that little alone: a window's "now" never sets off a fetch of the whole again.
    let asked = || async { fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await.len() };
    let before = asked().await;
    let later = |at: &Zoned| at.checked_add(jiff::Span::new().seconds(30)).expect("later");
    account.waiting_invitations(std::slice::from_ref(&info), &later(&week.0), &later(&week.1)).await.expect("read");
    assert_eq!(asked().await, before, "kept");
    let past = week.1.checked_add(jiff::Span::new().days(2)).expect("later");
    listing(&fake, &stored, 4).await;
    account.period(std::slice::from_ref(&info), &week.0, &past).await.expect("read");
    let tail = fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events")).await;
    assert_eq!(tail.len(), before + 4, "the four kinds, for the days not kept");
    let query: std::collections::HashMap<String, String> = tail[before].url.query_pairs().into_owned().collect();
    assert!(query["Start"].parse::<i64>().expect("a start") > week.0.timestamp().as_second(), "from where the kept range ends");

    let mails_before = fake.requests("POST", "/mail/v4/messages/send/direct").await.len();
    assert_eq!(account.answer_event(&info, "ev1", Answer::Maybe).await.expect("answered"), Answered::Sent);
    let puts = fake.requests("PUT", &attendee_path).await;
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].body_json::<Value>().expect("JSON")["Status"], 1, "Maybe");
    let mails = fake.requests("POST", "/mail/v4/messages/send/direct").await;
    assert_eq!(mails.len(), mails_before + 1, "the organizer is told");
    let reply: Value = mails.last().expect("a reply").body_json().expect("JSON");
    assert!(reply["Message"]["Subject"].as_str().expect("subject").starts_with("Re: Invitation for an event"));
    assert_eq!(reply["Message"]["ToList"][0]["Address"], organizer);
    assert_eq!(reply["Message"]["Attachments"][0]["MIMEType"], "text/calendar; method=reply");

    // Read again: the window shows the answer, and the same answer again asks nothing of Proton.
    let read = account.period(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    assert_eq!(read[0].invited, Some(Invited { answer: Some(Answer::Maybe) }));
    assert_eq!(account.answer_event(&info, "ev1", Answer::Maybe).await.expect("nothing to do"), Answered::Already);
    assert_eq!(fake.requests("PUT", &attendee_path).await.len(), 1, "not answered twice");
    assert_eq!(fake.requests("POST", "/mail/v4/messages/send/direct").await.len(), mails_before + 1, "not mailed twice");
    let waiting = account.waiting_invitations(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    assert!(waiting.is_empty(), "answered, it waits no more");

    // Proton refusing an answer says why.
    Mock::given(method("PUT"))
        .and(path(format!("/api/{}", attendee_path.trim_start_matches('/'))))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "The event was changed" })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let refused = account.answer_event(&info, "ev1", Answer::Yes).await.expect_err("refused");
    assert!(matches!(&refused, MailError::Proton(Problem::Refused { code: 2001, .. })), "{refused:?}");
}

/// Offline, a period reaching past the weeks kept shows what the store holds of it and says Proton was out of reach,
/// rather than nothing for the whole period; the list of calendars last given is read from the store by an account
/// opened again offline, so the window still lists them.
#[tokio::test(flavor = "multi_thread")]
async fn offline_a_period_shows_what_the_store_holds() {
    use mail_common::test_utils::message_body::TEST_USER_ID;
    let fake = calendar().await;
    let me = message_body_test_addresses()[0].email.clone();
    let member = json!({ "ID": "member1", "CalendarID": CALENDAR, "AddressID": "a1", "Email": me, "Name": "Mine", "Color": "#273EB2",
        "Description": "", "Display": 1, "Flags": 1, "Permissions": 127, "Priority": 1 });
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [
            { "ID": CALENDAR, "Type": 0, "CreateTime": 1, "Owner": { "Email": me }, "Members": [member] }] })))
        .mount(fake.server())
        .await;
    let line = common::Line::to(fake.server()).await;
    let (core, account) = fake.sign_in_through(&line).await;
    account.create_event(CALENDAR, &fields("Lab review", 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let first = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    listing(&fake, &first, 4).await;
    let calendars = account.calendars().await.expect("the list");
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    let read = account.period_read(&calendars, &week.0, &week.1).await.expect("read");
    assert!(read.held_only.is_none(), "online, all from Proton or kept");
    assert_eq!(read.occurrences.iter().map(|found| found.summary.as_str()).collect::<Vec<_>>(), ["Lab review"]);

    line.cut();
    let wider = (week.0.checked_sub(jiff::Span::new().days(7)).expect("before"), week.1.checked_add(jiff::Span::new().days(7)).expect("after"));
    let read = account.period_read(&calendars, &wider.0, &wider.1).await.expect("read offline");
    assert_eq!(read.occurrences.iter().map(|found| found.summary.as_str()).collect::<Vec<_>>(), ["Lab review"], "what the store holds");
    assert!(read.held_only.as_ref().is_some_and(cera_core::calendar::out_of_reach), "said: {:?}", read.held_only);
    let again = core.open_account(TEST_USER_ID, false).await.expect("opened again offline");
    let listed = again.calendars().await.expect("the list last given");
    assert_eq!(listed.iter().map(|calendar| calendar.id.as_str()).collect::<Vec<_>>(), [CALENDAR]);
    line.mend();
}

/// With no Calendar window open, one background round (`cera_core::calendar::Rounds`) is enough for an event made
/// elsewhere with a reminder soon, and an invitation sent to the person, to notify: the change log brings both, the
/// two events are fetched whole (one request each, what the window's read would ask), and the notifications, which
/// read the store alone, post the reminder and the invitation at their next look. Nothing else is asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_background_round_brings_a_new_events_reminder_and_an_invitation_within_one_poll() {
    background_round_with_a_reminder_fired(20).await;
}

/// A reminder the change log brings after its time while Cera was looking (an event made elsewhere a moment before
/// its reminder, and the log asked every five minutes with no window): posted when it comes, its event not begun,
/// with no request more than the round's.
#[tokio::test(flavor = "multi_thread")]
async fn a_reminder_brought_after_its_time_while_cera_looks_is_posted_when_it_comes() {
    background_round_with_a_reminder_fired(3 * 60).await;
}

/// The background round of the two tests above, its reminder's alarm fired `fired_ago` seconds before the round,
/// the notifications looking since before that.
async fn background_round_with_a_reminder_fired(fired_ago: i64) {
    use cera_core::calendar::{HeldBack, Invitee, Rounds, Wants, shown::Shown};
    use cera_core::notify::calendar::{InvitationChange, ReminderChange};
    use mail_core_common::test_utils::addresses_public::TEST_OTHER_USER_EMAIL;
    use std::sync::Arc;
    const OUTSIDE: &str = "someone@example.com";
    let fake = calendar().await;
    let packet = invitations(&fake).await;
    // The calendar is the person's own, its address the one the invitation is for.
    let member = json!({ "ID": "member1", "CalendarID": CALENDAR, "AddressID": "a1", "Email": TEST_OTHER_USER_EMAIL, "Name": "My calendar",
        "Color": "#273EB2", "Description": "", "Display": 1, "Flags": 1, "Permissions": 127, "Priority": 1 });
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [
            { "ID": CALENDAR, "Type": 0, "CreateTime": 1, "Owner": { "Email": TEST_OTHER_USER_EMAIL }, "Members": [member] }] })))
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/alarms")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Alarms": [] })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let here = |minutes: i64| {
        jiff::Timestamp::now().in_tz("Europe/Copenhagen").expect("a zone").checked_add(jiff::Span::new().minutes(minutes)).expect("a time")
    };

    // The two events as Proton would keep them, made through Cera for their fixtures: a reminder's, 14 minutes ahead,
    // and an invitation's, in three days.
    let soon = EventFields { when: When::Timed { start: here(14), end: here(74) }, ..fields("Reminder event", 10, 11) };
    account.create_event(CALENDAR, &soon).await.expect("made");
    let mut reminder = kept(&sent(&fake, 0).await, &packet.lock().expect("the packet").clone());
    reminder["ID"] = json!("evR");
    let invited = EventFields {
        attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL), Invitee::new(OUTSIDE)],
        when: When::Timed { start: here(3 * 24 * 60), end: here(3 * 24 * 60 + 60) },
        ..fields("Design review", 10, 11)
    };
    account.create_event(CALENDAR, &invited).await.expect("made");
    let mut invitation = kept_event(&sent(&fake, 2).await["Events"][0]["Event"], &packet.lock().expect("the packet").clone());
    invitation["ID"] = json!("evI");
    // As the invited one's copy: they do not organize it, and have not answered; Proton made it after Cera began to watch.
    invitation["IsOrganizer"] = json!(0);
    invitation["CreateTime"] = json!(jiff::Timestamp::now().as_second() + 600);

    // The calendar read for the week, as a window did once; then the events made here forgotten again, as if made
    // elsewhere later.
    let calendars = account.calendars().await.expect("the list");
    let today = here(0).start_of_day().expect("today");
    account.period(&calendars, &today, &today.checked_add(jiff::Span::new().days(7)).expect("a week")).await.expect("the week");
    let log = |since: &str, answer: Value| {
        Mock::given(method("GET"))
            .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/{since}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
    };
    log("m1", json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 0,
        "CalendarEvents": [{ "ID": "ev1", "Action": 0 }] })).mount(fake.server()).await;
    account.poll_calendar(CALENDAR).await.expect("polled");
    let ids = [CALENDAR.to_owned()];
    account.keep_reminders(&ids, jiff::Timestamp::now()).await.expect("the alarms' span kept, empty");
    let account = Arc::new(account);
    let mut notifier = account.calendar_notifier(true, true).await.expect("a notifier");
    // Looking every minute or two since before the alarm's time, as the platform's task does.
    let ago = |seconds: i64| jiff::Timestamp::now().checked_sub(jiff::SignedDuration::from_secs(seconds)).expect("a time");
    for looked in [fired_ago + 60, fired_ago / 2 + 10] {
        assert!(notifier.look_at(ago(looked)).await.expect("a look").is_empty(), "nothing yet");
    }

    // Made elsewhere: the change log names both events and the reminder's alarm.
    let metadata = |event: &Value| json!({ "ID": event["ID"], "CalendarID": CALENDAR, "StartTime": event["StartTime"], "EndTime": event["EndTime"],
        "ModifyTime": event["ModifyTime"], "RRule": null, "UID": event["UID"], "RecurrenceID": null, "CreateTime": event["CreateTime"] });
    let alarm = json!({ "ID": "a-r", "CalendarID": CALENDAR, "EventID": "evR", "MemberID": "member1", "Action": 1,
        "Occurrence": jiff::Timestamp::now().as_second() - fired_ago, "EventOccurrence": reminder["StartTime"], "Trigger": "-PT15M" });
    log("m2", json!({ "Code": 1000, "CalendarModelEventID": "m3", "More": 0, "Refresh": 0,
        "CalendarEvents": [{ "ID": "evR", "Action": 1, "Event": metadata(&reminder) }, { "ID": "evI", "Action": 1, "Event": metadata(&invitation) }],
        "CalendarAlarms": [{ "ID": "a-r", "Action": 1, "Alarm": alarm }] }))
        .mount(fake.server())
        .await;
    stored(&fake, &reminder).await;
    stored(&fake, &invitation).await;

    // One round of the background, a poll's time on: the log asked, the two events fetched, nothing else.
    let wants: Wants = Arc::new(|| (Shown::default(), false));
    let held_back: HeldBack = Arc::new(|| false);
    let mut rounds = Rounds::new(Arc::clone(&account), wants, held_back).with_gap(std::time::Duration::ZERO);
    let before = fake.settled_count().await;
    rounds.round(std::time::Instant::now() + std::time::Duration::from_secs(6 * 60)).await;
    assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/modelevents/m2")).await.len(), 1, "the log asked once");
    for id in ["evR", "evI"] {
        assert_eq!(fake.requests("GET", &format!("/calendar/v1/{CALENDAR}/events/{id}")).await.len(), 1, "{id} fetched once");
    }
    assert_eq!(fake.settled_count().await - before, 3, "the log and the two events, nothing else");

    // The notifications read the store alone: the reminder kept (nothing to fetch, its event whole), and both post.
    let kept_before = fake.settled_count().await;
    account.keep_reminders(&ids, jiff::Timestamp::now()).await.expect("kept");
    let changes = notifier.look().await.expect("a look");
    assert_eq!(fake.settled_count().await, kept_before, "keeping and looking asked Proton");
    let [ReminderChange::Post(due)] = changes.reminders.as_slice() else { panic!("a reminder to post: {:?}", changes.reminders) };
    assert_eq!((due.title.as_str(), due.alarm_id.as_str()), ("Reminder event", "a-r"));
    let [InvitationChange::Post(waiting)] = changes.invitations.as_slice() else { panic!("an invitation to post: {:?}", changes.invitations) };
    assert_eq!((waiting.title.as_str(), waiting.event_id.as_str()), ("Design review", "evI"));
}
