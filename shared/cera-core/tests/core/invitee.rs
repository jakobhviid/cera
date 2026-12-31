//! The invitee's own copy of an invitation (DESIGN.md, "An invitation is yours"), on the fake Proton: what an update
//! changed, kept from the copy the store held and let go once the person answers; a note sent with the answer, sealed
//! and in the answer's own request, which reads back from the store; the person's own reminders through the copy's
//! personal part, with Undo; and the copy moved to another of their calendars without the organiser's parts.

use cera_core::calendar::{CalendarInfo, CalendarKind, EventFields, Invitee, Reminder, Target};
use cera_core::invitations::Answer;
use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
use mail_common::test_utils::message_body::message_body_test_addresses;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, at, bootstrap, calendar, fields, invitations, kept_event, listing, sent, stored};
use crate::common::FakeProton;

/// The person's calendar, invited at the other test address.
pub(crate) fn info() -> CalendarInfo {
    CalendarInfo {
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
    }
}

pub(crate) fn invited(title: &str, start: i8, end: i8) -> EventFields {
    EventFields { attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL), Invitee::new("someone@example.com")], ..fields(title, start, end) }
}

/// Makes the events `made` as Proton keeps them, each seen from the invited person's side (they do not organise it),
/// in the order made, all as `ev1`.
pub(crate) async fn copies(fake: &FakeProton, account: &cera_core::core::OpenAccount, made: &[EventFields]) -> Vec<Value> {
    let packet = invitations(fake).await;
    let organizer = message_body_test_addresses()[0].email.clone();
    fake.proton.core_test_context().mock_get_keys_all(&organizer, testdata_address_keys_other_user()).await;
    let mut kept = Vec::new();
    for event in made {
        account.create_event(CALENDAR, event).await.expect("made");
        // The last change sent for it holds its attendees (an invitation is made, then its people's part is sent).
        let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len();
        let mut copy = kept_event(&sent(fake, syncs - 1).await["Events"][0]["Event"], &packet.lock().expect("the packet").clone());
        copy["IsOrganizer"] = json!(0);
        kept.push(copy);
    }
    kept
}

/// Proton's answers to an answer: the attendee's and the personal part's writes, and the mail to the organiser.
pub(crate) async fn answering(fake: &FakeProton, attendee: &str, event: &Value) {
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [event] })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1/attendees/{attendee}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1/personal")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
}

/// Proton's event as read again from now on.
pub(crate) async fn read_again_as(fake: &FakeProton, event: &Value) {
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": event })))
        .with_priority(1)
        .mount(fake.server())
        .await;
}

/// An update from the organiser is said against the copy the store held before it ("Moved to 12:00 (was 10:00)"),
/// asking Proton nothing to say it; answered, the earlier copy goes. A note sent with the answer is sealed and sent in
/// the answer's own request (`Comment`, Type 1), and reads back from the store under the person's address.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_says_what_changed_and_an_answer_carries_a_note() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let made = copies(&fake, &account, &[invited("Cera lab test", 10, 11), invited("Cera lab test", 12, 13)]).await;
    let (first, second) = (&made[0], &made[1]);
    let info = info();
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    listing(&fake, first, 4).await;
    account.period(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    let copy = account.own_copy(&info, "ev1").await.expect("read from the store");
    assert!(copy.changed.is_none(), "nothing changed yet");

    // The organiser moves it: the calendar's log names it, and it is fetched by itself.
    let metadata = json!({ "ID": "ev1", "CalendarID": CALENDAR, "StartTime": second["StartTime"], "EndTime": second["EndTime"],
        "ModifyTime": second["ModifyTime"], "RRule": null, "UID": second["UID"], "RecurrenceID": null });
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/m1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarModelEventID": "m2", "More": 0, "Refresh": 0,
            "CalendarEvents": [{ "ID": "ev1", "Action": 2, "Event": metadata }] })))
        .up_to_n_times(1)
        .mount(fake.server())
        .await;
    stored(&fake, second).await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"), "a change");
    account.period(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    let asked = fake.settled_count().await;
    let copy = account.own_copy(&info, "ev1").await.expect("read from the store");
    assert_eq!(fake.settled_count().await, asked, "said from the store alone");
    let (was, now) = copy.changed.expect("the update kept against the copy before it");
    let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
    let clock = |time: jiff::civil::Time| time.strftime("%H:%M").to_string();
    let words = cera_calendar::invitee::changed_words(&was, &now, &zone, at(0).date(), &clock, &cera_calendar::view::DateNames::default());
    assert_eq!(words.as_deref(), Some("Moved to 12:00 (was 10:00)"));

    // Answered with a note: one request carries both, the note sealed.
    let attendee = second["Attendees"][0]["ID"].as_str().expect("an attendee ID").to_owned();
    answering(&fake, &attendee, second).await;
    let attendee_path = format!("/calendar/v1/{CALENDAR}/events/ev1/attendees/{attendee}");
    let note = "Running ten minutes late";
    let mut answered = second.clone();
    answered["Attendees"][0]["Status"] = json!(1);
    // As read again after the answer (the note's copy, below, comes first once it is there).
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": answered })))
        .with_priority(2)
        .mount(fake.server())
        .await;
    let puts_before = fake.requests("PUT", &attendee_path).await.len();
    let result = account.answer_event_noted(&info, "ev1", Answer::Maybe, Some(format!("  {note} "))).await.expect("answered");
    assert_eq!(result, cera_core::calendar::Answered::Sent);
    let puts = fake.requests("PUT", &attendee_path).await;
    assert_eq!(puts.len(), puts_before + 1, "one request for the answer and its note");
    let body: Value = puts.last().expect("the answer").body_json().expect("JSON");
    assert_eq!(body["Status"], 1, "Maybe");
    assert_eq!(body["Comment"]["Type"], 1, "sealed and signed");
    let message = body["Comment"]["Message"].as_str().expect("a sealed note");
    assert!(!message.contains("Running"), "never in clear");
    let copy = account.own_copy(&info, "ev1").await.expect("read from the store");
    assert!(copy.changed.is_none(), "answered: nothing to say changed");

    // Proton's copy holds the note as sent, where the web calendar reads it (`AttendeesInfo`), which the calendar's
    // log brings in: it reads back from the store under the person's address.
    let mut noted = answered.clone();
    let mut attendee = noted["Attendees"][0].clone();
    attendee["Comment"] = body["Comment"].clone();
    noted["AttendeesInfo"] = json!({ "Attendees": [attendee], "MoreAttendees": 0 });
    noted["ModifyTime"] = json!(second["ModifyTime"].as_i64().expect("a time") + 100);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Event": noted })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let metadata = json!({ "ID": "ev1", "CalendarID": CALENDAR, "StartTime": noted["StartTime"], "EndTime": noted["EndTime"],
        "ModifyTime": noted["ModifyTime"], "RRule": null, "UID": noted["UID"], "RecurrenceID": null });
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/modelevents/m2")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarModelEventID": "m3", "More": 0, "Refresh": 0,
            "CalendarEvents": [{ "ID": "ev1", "Action": 2, "Event": metadata }] })))
        .mount(fake.server())
        .await;
    assert!(account.poll_calendar(CALENDAR).await.expect("polled"), "a change");
    account.period(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    let copy = account.own_copy(&info, "ev1").await.expect("read from the store");
    assert!(copy.changed.is_none(), "an answer's change is no update");
    assert_eq!(copy.notes.get(&TEST_OTHER_USER_EMAIL.to_lowercase()).map(String::as_str), Some(note));
}

/// The person's own reminders on an invitation go to its personal part alone (`PUT …/personal`), once, and Undo gives
/// it the ones it had; the organiser is mailed nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitations_reminders_are_the_persons_own() {
    let fake = calendar().await;
    let (_core, account) = fake.sign_in().await;
    let made = copies(&fake, &account, &[invited("Cera lab test", 10, 11)]).await;
    let first = &made[0];
    let info = info();
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    listing(&fake, first, 4).await;
    account.period(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    let attendee = first["Attendees"][0]["ID"].as_str().expect("an attendee ID").to_owned();
    answering(&fake, &attendee, first).await;
    // Proton's copy once the reminders are set, as read again.
    let mut kept = first.clone();
    kept["Notifications"] = json!([{ "Type": 1, "Trigger": "-PT30M" }]);
    read_again_as(&fake, &kept).await;
    let personal = format!("/calendar/v1/{CALENDAR}/events/ev1/personal");
    let mails = fake.requests("POST", "/mail/v4/messages/send/direct").await.len();
    let target = Target { calendar_id: CALENDAR.to_owned(), event_id: "ev1".to_owned(), moment: None };
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len();

    let done = account.set_copy_reminders(&target, Some(vec![Reminder { minutes_before: 30, by_email: false }])).await.expect("set");
    let puts = fake.requests("PUT", &personal).await;
    assert_eq!(puts.len(), 1, "the personal part alone");
    let body: Value = puts[0].body_json().expect("JSON");
    assert_eq!(body["Notifications"], json!([{ "Type": 1, "Trigger": "-PT30M" }]), "{body}");
    assert_eq!(fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len(), syncs, "the event itself is not written");
    assert_eq!(fake.requests("POST", "/mail/v4/messages/send/direct").await.len(), mails, "no one is told");

    account.undo(&done.undo.expect("undone with Undo")).await.expect("undone");
    let puts = fake.requests("PUT", &personal).await;
    assert_eq!(puts.len(), 2);
    let body: Value = puts[1].body_json().expect("JSON");
    assert_eq!(body["Notifications"], first["Notifications"].clone(), "the ones it had: {body}");

    // Answered afterwards, the reminders the person set stay theirs, sent back with the answer: Proton takes a
    // personal part without them as asking for the calendar's (found on the VM, 2026-12-31). The event found by its
    // UID here has none; the store's copy, read from the event itself, has the person's.
    assert!(first["Notifications"].as_array().is_none_or(Vec::is_empty), "the UID's event comes without them: {}", first["Notifications"]);
    let before = fake.requests("PUT", &personal).await.len();
    account.answer_event(&info, "ev1", Answer::Maybe).await.expect("answered");
    let puts = fake.requests("PUT", &personal).await;
    assert_eq!(puts.len(), before + 1, "one personal part, as the answer always sends");
    let body: Value = puts[before].body_json().expect("JSON");
    assert_eq!(body["Notifications"], json!([{ "Type": 1, "Trigger": "-PT30M" }]), "the person's own sent back: {body}");
}

/// The person's copy of an invitation moved to another of their calendars is made there from the same event, its key
/// sealed to that calendar's key, with no organiser's or attendees' parts (an attendee may not send them), Proton told
/// where it came from; then deleted from the first as moved. Two requests, as the organiser's move.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitations_copy_moves_to_another_calendar() {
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
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{OTHER}/modelevents/latest")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarModelEventID": "m1" })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let made = copies(&fake, &account, &[invited("Cera lab test", 10, 11)]).await;
    let first = &made[0];
    let info = info();
    let week = (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"));
    listing(&fake, first, 4).await;
    account.period(std::slice::from_ref(&info), &week.0, &week.1).await.expect("read");
    stored(&fake, first).await;
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len();

    let moved = account.move_event(CALENDAR, "ev1", OTHER).await.expect("moved");
    assert_eq!(moved, "ev2");
    let there: Value = fake.requests("PUT", &format!("/calendar/v1/{OTHER}/events/sync")).await[0].body_json().expect("JSON");
    let event = &there["Events"][0]["Event"];
    assert!(there["Events"][0].get("ID").is_none(), "made anew in the other calendar");
    assert_eq!(event["IsOrganizer"], 0);
    assert_eq!(event["SourceCalendarID"], CALENDAR);
    assert_eq!((&event["UID"], &event["SharedEventID"]), (&first["UID"], &json!("shared-ev1")));
    for part in ["SharedEventContent", "AttendeesEventContent", "Attendees"] {
        assert!(event.get(part).is_none(), "no {part}: the organiser's alone");
    }
    assert!(event["SharedKeyPacket"].is_string(), "the key sealed anew to the other calendar");
    let gone: Value = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await[syncs].body_json().expect("JSON");
    assert_eq!(gone["Events"][0], json!({ "ID": "ev1", "DeletionReason": 1 }));
}
