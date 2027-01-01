//! Changes shown at once (DESIGN.md, "Changes show at once"; ARCHITECTURE.md, "Calendar"), against a fake Proton: a
//! change to a meeting is in the store, marked as on its way, while its mails and the change go, as one without
//! invitees always was; it goes back as it was when Proton refuses it or a mail cannot go, writing nothing more; an
//! answer shows at once the same way.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cera_core::calendar::{EventFields, EventOccurrence, Invitee};
use cera_core::core::OpenAccount;
use jiff::Zoned;
use mail_core_common::test_utils::addresses_public::TEST_OTHER_USER_EMAIL;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::calendar::{CALENDAR, at, calendar, fields, invitations, kept_event, listing};
use crate::common::FakeProton;

/// How long the fake Proton holds a request on its way.
const HELD: Duration = Duration::from_millis(900);

/// What the fake Proton does with the next changes and mails, switched by a test.
#[derive(Clone, Default)]
pub(crate) struct Switches {
    /// The next change to an event that exists is refused.
    pub refuse: Arc<AtomicBool>,
    /// Mails fail.
    pub mail_fails: Arc<AtomicBool>,
    /// Mails are held on their way.
    pub mail_held: Arc<AtomicBool>,
    /// Changes are held on their way.
    pub sync_held: Arc<AtomicBool>,
}

/// The fake Proton's answers to changes and mails, mounted before `invitations` (which mounts the rest), so they are
/// the ones taken: each change kept as Proton keeps it (whole, so the store holds Proton's answer), or refused, and
/// mails sent, held or failing as `switches` say.
pub(crate) async fn taking(fake: &FakeProton, switches: &Switches) {
    let packet = Arc::new(std::sync::Mutex::new(Value::Null));
    let (refuse, sync_held) = (Arc::clone(&switches.refuse), Arc::clone(&switches.sync_held));
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: Value = request.body_json().expect("JSON");
            let item = &body["Events"][0];
            let mut packet = packet.lock().expect("the packet");
            let responses = match item.get("Event") {
                None => json!([]),
                Some(_) if item.get("ID").is_some() && refuse.swap(false, Ordering::SeqCst) => {
                    json!([{ "Index": 0, "Response": { "Code": 2001, "Error": "The event was changed elsewhere" } }])
                }
                Some(event) => {
                    if event["SharedKeyPacket"].is_string() {
                        *packet = event["SharedKeyPacket"].clone();
                    }
                    json!([{ "Index": 0, "Response": { "Code": 1000, "Event": kept_event(event, &packet) } }])
                }
            };
            let answer = ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }));
            if sync_held.load(Ordering::SeqCst) { answer.set_delay(HELD) } else { answer }
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (fails, held) = (Arc::clone(&switches.mail_fails), Arc::clone(&switches.mail_held));
    let mut message = mail_common::test_utils::message_body::message_body_test_message_simple();
    message.metadata.label_ids = vec![
        mail_core_api::services::proton::LabelId::from("2".to_owned()),
        mail_core_api::services::proton::LabelId::from("7".to_owned()),
    ];
    let mut sent = json!({ "Code": 1000, "Sent": serde_json::to_value(&message).expect("JSON") });
    sent["Sent"]["Attachments"] = json!([]);
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/messages/send/direct"))
        .respond_with(move |_: &wiremock::Request| {
            if fails.load(Ordering::SeqCst) {
                return ResponseTemplate::new(422).set_body_json(json!({ "Code": 2500, "Error": "The message could not be sent" }));
            }
            let answer = ResponseTemplate::new(200).set_body_json(sent.clone());
            if held.load(Ordering::SeqCst) { answer.set_delay(HELD) } else { answer }
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
}

/// The week the tests look at.
pub(crate) fn week() -> (Zoned, Zoned) {
    (at(0), at(0).checked_add(jiff::Span::new().days(7)).expect("a week"))
}

/// A meeting the person organises, 10 to 11, with one Proton attendee, as the grid shows it: in the store whole, as
/// Proton keeps it, read for the week.
pub(crate) async fn a_meeting_shown(fake: &FakeProton, account: &OpenAccount) -> EventFields {
    let invited = EventFields { attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL)], ..fields("Cera test: design review", 10, 11) };
    account.create_event(CALENDAR, &invited).await.expect("made");
    let read = account.event(CALENDAR, "ev1").await.expect("read");
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await;
    let last: Value = syncs.last().expect("a change").body_json().expect("JSON");
    let first: Value = syncs[0].body_json().expect("JSON");
    let stored = kept_event(&last["Events"][0]["Event"], &first["Events"][0]["Event"]["SharedKeyPacket"]);
    listing(fake, &stored, 4).await;
    let (from, to) = week();
    account.occurrences(CALENDAR, &from, &to).await.expect("read");
    assert_eq!(read.attendees.len(), 1);
    read
}

/// The hour each occurrence of the week starts at, and whether a change to it is on its way.
pub(crate) async fn shown(account: &OpenAccount) -> Vec<(i8, bool)> {
    let (from, to) = week();
    account.occurrences(CALENDAR, &from, &to).await.expect("read").iter().map(|found| (start_hour(found), found.sending)).collect()
}

fn start_hour(found: &EventOccurrence) -> i8 {
    match &found.occurrence.when {
        cera_calendar::recurrence::When::Timed { start, .. } => start.with_time_zone(at(0).time_zone().clone()).hour(),
        cera_calendar::recurrence::When::AllDay { .. } => -1,
    }
}

/// What `read` gives once `is` holds of it, or at the end of 20 seconds if it never does: the change shown at once,
/// while its mail or answer is held. A loaded machine can take longer than a fixed look to reach that point, and the
/// store passes through other states on its way, so this looks every few milliseconds; what it returns is what the
/// person saw when the change was shown, and the assertion on it says whether that was right.
async fn looked_until<T, Fut: std::future::Future<Output = T>>(mut read: impl FnMut() -> Fut, is: impl Fn(&T) -> bool) -> T {
    let started = tokio::time::Instant::now();
    loop {
        let now = read().await;
        if is(&now) || started.elapsed() > Duration::from_secs(20) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn shown_until(account: &OpenAccount, is: impl Fn(&[(i8, bool)]) -> bool) -> Vec<(i8, bool)> {
    looked_until(|| shown(account), |now| is(now)).await
}

pub(crate) async fn mails(fake: &FakeProton) -> usize {
    fake.requests("POST", "/mail/v4/messages/send/direct").await.len()
}

pub(crate) async fn syncs(fake: &FakeProton) -> usize {
    fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await.len()
}

/// A meeting moved is at its new time, marked as on its way, while its update is mailed (D2 of the flow's review B:
/// it sat at its old time until Proton answered), and plain once Proton has it. Refused by Proton, it is back at the
/// time Proton keeps; a mail that cannot go puts it back too, and no change is sent. Deleted, it is gone at once, and
/// back if the cancellation cannot go.
#[tokio::test(flavor = "multi_thread")]
async fn a_meeting_changed_shows_at_once_and_goes_back_if_refused() {
    let fake = calendar().await;
    let switches = Switches::default();
    taking(&fake, &switches).await;
    invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let meeting = a_meeting_shown(&fake, &account).await;
    assert_eq!(shown(&account).await, [(10, false)]);

    // Moved: at once, marked, while the update is on its way; then plain.
    switches.mail_held.store(true, Ordering::SeqCst);
    let moved = EventFields { when: fields("", 12, 13).when, ..meeting.clone() };
    let (done, midway) = tokio::join!(account.update_event(CALENDAR, "ev1", &moved), shown_until(&account, |now| now == [(12, true)]));
    done.expect("moved");
    assert_eq!(midway, [(12, true)], "at its new time, marked as on its way, while the update is mailed");
    assert_eq!(shown(&account).await, [(12, false)], "Proton has it");
    switches.mail_held.store(false, Ordering::SeqCst);

    // Refused by Proton: back at the time Proton keeps, unmarked.
    switches.refuse.store(true, Ordering::SeqCst);
    let later = EventFields { when: fields("", 14, 15).when, ..account.event(CALENDAR, "ev1").await.expect("read") };
    account.update_event(CALENDAR, "ev1", &later).await.expect_err("refused");
    assert_eq!(shown(&account).await, [(12, false)], "back as Proton keeps it");

    // The update cannot be mailed: back, and nothing written at Proton.
    let written = syncs(&fake).await;
    switches.mail_fails.store(true, Ordering::SeqCst);
    account.update_event(CALENDAR, "ev1", &later).await.expect_err("not mailed");
    assert_eq!(shown(&account).await, [(12, false)], "back as it was");
    assert_eq!(syncs(&fake).await, written, "no change sent when its mail did not go");

    // Deleted while the cancellation cannot go: back; deleted with the cancellation held, gone at once.
    account.delete_event(CALENDAR, "ev1").await.expect_err("not mailed");
    assert_eq!(shown(&account).await, [(12, false)], "back as it was");
    switches.mail_fails.store(false, Ordering::SeqCst);
    switches.mail_held.store(true, Ordering::SeqCst);
    let before = mails(&fake).await;
    let (done, midway) = tokio::join!(account.delete_event(CALENDAR, "ev1"), shown_until(&account, |now| now.is_empty()));
    done.expect("deleted");
    assert!(midway.is_empty(), "gone at once, while the cancellation is mailed: {midway:?}");
    assert!(shown(&account).await.is_empty());
    assert_eq!(mails(&fake).await, before + 1, "the cancellation went");
}

/// A meeting made shows at once and stays marked as on its way through all its requests (the event, its invitation,
/// its attendees), then plain.
#[tokio::test(flavor = "multi_thread")]
async fn a_meeting_made_is_marked_until_its_attendees_are_with_proton() {
    let fake = calendar().await;
    let switches = Switches::default();
    taking(&fake, &switches).await;
    invitations(&fake).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    assert!(shown(&account).await.is_empty());
    switches.mail_held.store(true, Ordering::SeqCst);
    let invited = EventFields { attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL)], ..fields("Cera test: planning", 10, 11) };
    let (made, midway) = tokio::join!(account.create_event(CALENDAR, &invited), shown_until(&account, |now| now == [(10, true)]));
    assert_eq!(made.expect("made"), "ev1");
    assert_eq!(midway, [(10, true)], "shown, marked, while the invitation is mailed");
    assert_eq!(shown(&account).await, [(10, false)]);
}

/// An event with no invitees changed: shown at once, marked while Proton is asked (held here), plain after; refused,
/// back and unmarked.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_marked_while_proton_is_asked() {
    let fake = calendar().await;
    let switches = Switches::default();
    taking(&fake, &switches).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    assert!(shown(&account).await.is_empty());
    account.create_event(CALENDAR, &fields("Cera test: lunch", 10, 11)).await.expect("made");
    assert_eq!(shown(&account).await, [(10, false)]);

    // Proton's answer held on its way.
    switches.sync_held.store(true, Ordering::SeqCst);
    let moved = fields("Cera test: lunch", 12, 13);
    let (done, midway) = tokio::join!(account.update_event(CALENDAR, "ev1", &moved), shown_until(&account, |now| now == [(12, true)]));
    done.expect("moved");
    assert_eq!(midway, [(12, true)]);
    assert_eq!(shown(&account).await, [(12, false)]);
    switches.sync_held.store(false, Ordering::SeqCst);

    switches.refuse.store(true, Ordering::SeqCst);
    account.update_event(CALENDAR, "ev1", &fields("Cera test: lunch", 14, 15)).await.expect_err("refused");
    assert_eq!(shown(&account).await, [(12, false)], "back, unmarked");
}

/// An invitation in the person's calendar, not yet answered, as the grid shows it (read for the week): the event as
/// the invited one's copy, Proton taking an answer to it (held on its way) until `refuse` is set, and reading it again
/// answered Maybe. Its calendar is given, as the windows know it.
pub(crate) async fn an_invitation_shown(fake: &FakeProton, account: &OpenAccount) -> (cera_core::calendar::CalendarInfo, Arc<AtomicBool>) {
    use cera_core::calendar::{CalendarInfo, CalendarKind};
    use mail_core_common::test_utils::addresses_public::testdata_address_keys_other_user;
    let organizer = mail_common::test_utils::message_body::message_body_test_addresses()[0].email.clone();
    fake.proton.core_test_context().mock_get_keys_all(&organizer, testdata_address_keys_other_user()).await;
    let invited = EventFields { attendees: vec![Invitee::new(TEST_OTHER_USER_EMAIL)], ..fields("Cera test: design review", 10, 11) };
    account.create_event(CALENDAR, &invited).await.expect("made");
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{CALENDAR}/events/sync")).await;
    let first: Value = syncs[0].body_json().expect("JSON");
    let last: Value = syncs.last().expect("a change").body_json().expect("JSON");
    let mut stored = kept_event(&last["Events"][0]["Event"], &first["Events"][0]["Event"]["SharedKeyPacket"]);
    // As the invited one's copy: they do not organise it, and have not answered.
    stored["IsOrganizer"] = json!(0);
    let attendee = stored["Attendees"][0]["ID"].as_str().expect("an attendee ID").to_owned();
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [stored] })))
        .mount(fake.server())
        .await;
    let attendee_path = format!("/api/calendar/v1/{CALENDAR}/events/ev1/attendees/{attendee}");
    let refuse = Arc::new(AtomicBool::new(false));
    let refusing = Arc::clone(&refuse);
    Mock::given(method("PUT"))
        .and(path(attendee_path))
        .respond_with(move |_: &wiremock::Request| {
            if refusing.load(Ordering::SeqCst) {
                ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "The event was changed" }))
            } else {
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })).set_delay(HELD)
            }
        })
        .mount(fake.server())
        .await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1/personal")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    let mut answered = stored.clone();
    answered["Attendees"][0]["Status"] = json!(1);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events/ev1")))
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
    let (from, to) = week();
    listing(fake, &stored, 4).await;
    account.period(std::slice::from_ref(&info), &from, &to).await.expect("read");
    (info, refuse)
}

/// An answer shows at once, marked as on its way while Proton is asked and the organiser told (D4 of the flow's
/// review B: the card closed on nothing for seconds); refused, the answer before is back.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_shows_at_once_and_goes_back_if_refused() {
    use cera_core::calendar::{Answered, Invited};
    use cera_core::invitations::Answer;
    let fake = calendar().await;
    let switches = Switches::default();
    taking(&fake, &switches).await;
    invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let (info, refuse) = an_invitation_shown(&fake, &account).await;
    let (from, to) = week();
    let answer_now = async || -> Vec<(Option<Answer>, bool)> {
        let read = account.period(std::slice::from_ref(&info), &from, &to).await.expect("read");
        read.iter().map(|found| (found.invited.and_then(|invited| invited.answer), found.sending)).collect()
    };
    assert_eq!(answer_now().await, [(None, false)]);

    let (done, midway) = tokio::join!(account.answer_event(&info, "ev1", Answer::Maybe), looked_until(answer_now, |now| now == &[(Some(Answer::Maybe), true)]));
    assert_eq!(done.expect("answered"), Answered::Sent);
    assert_eq!(midway, [(Some(Answer::Maybe), true)], "the answer at once, marked as on its way");
    assert_eq!(answer_now().await, [(Some(Answer::Maybe), false)]);
    let read = account.period(std::slice::from_ref(&info), &from, &to).await.expect("read");
    assert_eq!(read[0].invited, Some(Invited { answer: Some(Answer::Maybe) }));

    // Refused: the answer before is back, unmarked.
    refuse.store(true, Ordering::SeqCst);
    account.answer_event(&info, "ev1", Answer::Yes).await.expect_err("refused");
    assert_eq!(answer_now().await, [(Some(Answer::Maybe), false)], "back as Proton keeps it");
}
