//! Move to… and Label As… (`cera_core::pickers`, `OpenAccount::label_counts`, `OpenAccount::label_as`) against a fake
//! Proton: the targets read from the store, labels added and taken off as one change with the rest left alone, taken
//! back whole, and a new folder made and moved into.

use std::collections::HashMap;
use std::time::Duration;

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::goto::{Way, label_change, label_pick, label_rows};
use cera_core::pickers::{Touched, colour_for, label_targets, move_targets, named, AccountLabels};
use cera_core::places::Kind;
use crate::common::{FakeProton, mock_event, quiet_event};
use mail_api::services::proton::common::ConversationId;
use mail_api::services::proton::response_data::{Conversation, ConversationCount, ConversationLabel};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::{Label as ApiLabel, LabelId, LabelType as ApiLabelType};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);

pub(crate) fn label(id: &str, name: &str, kind: ApiLabelType) -> ApiLabel {
    ApiLabel {
        id: LabelId::from(id),
        name: name.to_owned(),
        color: "#179FD9".to_owned(),
        label_type: kind,
        ..ApiLabel::test_default()
    }
}

fn in_place(id: LabelId) -> ConversationLabel {
    ConversationLabel {
        id,
        context_num_messages: 1,
        context_num_unread: 0,
        context_time: 1_700_000_000,
        ..ConversationLabel::test_default()
    }
}

/// Two threads in the inbox: "First" labelled Later and Bills, "Second" labelled Bills; the account has Travel too.
async fn two_labelled_threads() -> FakeProton {
    threads_with(Vec::new()).await
}

/// The two labelled threads of [`two_labelled_threads`], on an account that also has `folders`.
pub(crate) async fn threads_with(folders: Vec<ApiLabel>) -> FakeProton {
    let mut labels = HashMap::new();
    if !folders.is_empty() {
        labels.insert(ApiLabelType::Folder, folders);
    }
    labels.insert(
        ApiLabelType::Label,
        vec![
            label("l-travel", "Travel", ApiLabelType::Label),
            label("l-later", "Later", ApiLabelType::Label),
            label("l-bills", "Bills", ApiLabelType::Label),
        ],
    );
    let params = Params {
        labels,
        conversation_count: vec![ConversationCount { label_id: LabelId::inbox(), total: 2, unread: 0 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let threads: Vec<Conversation> = [("c-1", "First", vec!["l-later", "l-bills"]), ("c-2", "Second", vec!["l-bills"])]
        .into_iter()
        .map(|(id, subject, custom)| Conversation {
            id: ConversationId::from(id),
            subject: subject.to_owned(),
            num_messages: 1,
            num_unread: 0,
            labels: [LabelId::inbox(), LabelId::all_mail()]
                .into_iter()
                .chain(custom.into_iter().map(LabelId::from))
                .map(in_place)
                .collect(),
            ..Conversation::test_default()
        })
        .collect();
    fake.proton.mock_get_conversations(threads, 1..).await;
    let mut messages = Vec::new();
    for (at, (id, custom)) in [("c-1", vec!["l-later", "l-bills"]), ("c-2", vec!["l-bills"])].into_iter().enumerate() {
        let mut message = message_body_test_message_simple().metadata;
        message.id = format!("m-{at}").as_str().into();
        message.conversation_id = ConversationId::from(id);
        message.label_ids = [LabelId::inbox(), LabelId::all_mail()].into_iter().chain(custom.into_iter().map(LabelId::from)).collect();
        message.unread = false;
        messages.push(message);
    }
    fake.proton.mock_get_messages().respond_with(messages).await;
    fake
}

/// Proton takes every label and unlabel of conversations it is asked.
async fn proton_labels(fake: &FakeProton) {
    for at in ["/api/mail/v4/conversations/label", "/api/mail/v4/conversations/unlabel"] {
        Mock::given(method("PUT"))
            .and(path(at))
            .respond_with(move |request: &wiremock::Request| {
                let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
                let responses: Vec<Value> = body["IDs"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|id| json!({ "ID": id, "Response": { "Code": 1000 } }))
                    .collect();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses, "UndoToken": null }))
            })
            .mount(fake.server())
            .await;
    }
}

/// The labels Proton was asked to put on (`unlabel` false) or take off, each with the threads asked for, sorted. The
/// SDK asks for one conversation at a time.
async fn asked(fake: &FakeProton, unlabel: bool) -> Vec<(String, Vec<String>)> {
    let at = if unlabel { "/mail/v4/conversations/unlabel" } else { "/mail/v4/conversations/label" };
    let mut asked: Vec<(String, Vec<String>)> = Vec::new();
    for request in fake.requests("PUT", at).await {
        let Ok(body) = serde_json::from_slice::<Value>(&request.body) else { continue };
        let Some(label) = body["LabelID"].as_str().filter(|label| label.starts_with("l-")) else { continue };
        let ids = body["IDs"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned));
        match asked.iter_mut().find(|(known, _)| known == label) {
            Some((_, known)) => known.extend(ids),
            None => asked.push((label.to_owned(), ids.collect())),
        }
    }
    for (_, ids) in &mut asked {
        ids.sort();
    }
    asked.sort();
    asked
}

async fn wait_for(fake: &FakeProton, unlabel: bool, count: usize) {
    let started = std::time::Instant::now();
    while asked(fake, unlabel).await.iter().map(|(_, ids)| ids.len()).sum::<usize>() < count {
        assert!(started.elapsed() < WAIT, "Proton was not asked to label");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// How many of `ids` have each label, by name.
async fn counts(account: &OpenAccount, ids: &[u64]) -> Vec<(String, usize)> {
    let places = account.places().await.expect("the places");
    let counts = account.label_counts(true, ids).await.expect("the counts");
    let mut named: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(id, count)| (places.labels.iter().find(|label| label.id == id).expect("a label").name.clone(), count))
        .collect();
    named.sort_by(|left, right| left.0.cmp(&right.0));
    named
}

#[tokio::test(flavor = "multi_thread")]
async fn a_label_row_adds_or_takes_off_its_label_and_leaves_the_rest_alone() {
    let fake = two_labelled_threads().await;
    proton_labels(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");
    let ids: Vec<u64> = threads.iter().map(|thread| thread.id).collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(counts(&account, &ids).await, [("Bills".to_owned(), 2), ("Later".to_owned(), 1)]);
    assert!(account.label_counts(true, &[]).await.expect("nothing selected").is_empty(), "no request of the SDK's that fails");

    // The rows over both threads: Travel on none, Later on one, Bills on both.
    let places = account.places().await.expect("the places");
    let held = account.label_counts(true, &ids).await.expect("the counts");
    let targets = label_targets(&[AccountLabels { account: 0, places: &places, counts: &held }]);
    let rows = label_rows(&targets, ids.len(), &[]);
    let mut titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
    let later = titles.iter().position(|title| *title == "Label As Later");
    assert_eq!(later.map(|at| titles[at + 1]), Some("Remove Label Later"), "a label on some rows: both, adding first");
    titles.sort_unstable();
    assert_eq!(titles, ["Label As Later", "Label As Travel", "Remove Label Bills", "Remove Label Later"]);

    // Enter on "Remove Label Bills": one change, Bills off both, the rest left as they are.
    let bills_row = rows.iter().find(|row| row.title == "Remove Label Bills").expect("Bills");
    let (way, key) = label_pick(&bills_row.id).expect("a label row");
    assert_eq!(way, Way::Remove);
    let bills = targets.iter().find(|target| target.key == key).expect("Bills");
    let changes = label_change(bills, way);
    let [(0, change)] = changes.as_slice() else { panic!("one account's change: {changes:?}") };
    let inbox = account.system_place(Kind::Inbox).await.expect("the store").expect("an inbox");
    let mut pending = account.label_as(true, inbox, &ids, &change.add, &change.remove).await.expect("labelled");
    let take_back = pending.take_back().expect("a change of labels is taken back");
    assert_eq!(counts(&account, &ids).await, [("Later".to_owned(), 1)], "the store has it before Proton answers");
    pending.done(WAIT).await.expect("Proton has it");
    let both = vec!["c-1".to_owned(), "c-2".to_owned()];
    assert_eq!(asked(&fake, true).await, [("l-bills".to_owned(), both.clone())], "Later is not taken off First");
    assert!(asked(&fake, false).await.is_empty(), "nothing added");

    account.undoable(&take_back).await.expect("the rows still stand as the change left them");
    account.take_back(take_back).await.expect("taken back");
    assert_eq!(counts(&account, &ids).await, [("Bills".to_owned(), 2), ("Later".to_owned(), 1)]);
    wait_for(&fake, false, 2).await;
    assert_eq!(asked(&fake, false).await, [("l-bills".to_owned(), both.clone())]);

    // Enter on "Label As Later": added where it was not, kept where it was.
    let later = targets.iter().find(|target| target.name == "Later").expect("Later");
    let changes = label_change(later, Way::Add);
    let [(0, change)] = changes.as_slice() else { panic!("one account's change: {changes:?}") };
    account.label_as(true, inbox, &ids, &change.add, &change.remove).await.expect("labelled").done(WAIT).await.expect("Proton has it");
    assert_eq!(counts(&account, &ids).await, [("Bills".to_owned(), 2), ("Later".to_owned(), 2)]);

    let nothing = account.label_as(true, inbox, &ids, &[], &[]).await.expect("nothing to do");
    nothing.done(WAIT).await.expect("nothing queued");
}

/// Proton makes `made` (a folder or label) once, as `POST core/v4/labels`.
pub(crate) async fn proton_makes(fake: &FakeProton, made: ApiLabel) {
    Mock::given(method("POST"))
        .and(path("/api/core/v4/labels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Label": made })))
        .expect(1)
        .mount(fake.server())
        .await;
}

/// Proton's next mail event tells of `made`, which the SDK then fetches with every place's counts. Mounted once the
/// account is open, so the event loop's first polls do not hear of it early.
pub(crate) async fn proton_tells_of(fake: &FakeProton, made: ApiLabel) {
    let made_again = made;
    let id = made_again.id.to_string();
    mock_event(fake.server(), "mail", "0", json!({ "Code": 1000, "EventID": "1", "More": false, "Refresh": false, "Labels": [{ "ID": id, "Action": 1 }] })).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    Mock::given(method("POST"))
        .and(path("/api/core/v4/labels/by-ids"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Labels": [made_again] })))
        .mount(fake.server())
        .await;
    for counters in ["messages", "conversations"] {
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v4/{counters}/count")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Counts": [] })))
            .with_priority(1)
            .mount(fake.server())
            .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_folder_is_made_and_moved_into() {
    let fake = two_labelled_threads().await;
    proton_makes(&fake, label("f-new", "Receipts", ApiLabelType::Folder)).await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");
    fake.proton.mock_label_conversation(&LabelId::from("f-new"), vec![ConversationId::from("c-1")], None, vec![]).await;
    proton_tells_of(&fake, label("f-new", "Receipts", ApiLabelType::Folder)).await;

    let places = account.places().await.expect("the places");
    assert_eq!(named(&places, Kind::Folder, "receipts"), None);
    let created = account.create_folder("Receipts", colour_for("Receipts"), None, false).await.expect("made");
    let inbox = account.system_place(Kind::Inbox).await.expect("the store").expect("an inbox");
    // The trap: until Proton's event has told the SDK of the folder, moving into it fails in the store.
    let first = threads.iter().find(|thread| thread.subject == "First").expect("First").id;
    let early = account.act_on_threads(Act::MoveTo(created.id), inbox, &[first]).await;
    assert!(early.is_err(), "the SDK has no counts for the new folder yet");
    let polled = fake.requests("GET", "/mail/v6/events/0").await.len();
    let made = account.made(created, WAIT).await.expect("Proton has it, and the SDK its counts");
    assert_eq!(fake.requests("GET", "/mail/v6/events/0").await.len(), polled + 1, "one poll for the folder's event");

    let places = account.places().await.expect("the places");
    assert_eq!(named(&places, Kind::Folder, "receipts"), Some(made), "found where it is there already");
    let targets = move_targets(&[&places], &[Touched { account: 0, shown_in: inbox, threads: true }]);
    assert_eq!(targets[0].key, "folder:receipts", "the folders first");
    assert_eq!(targets[0].each, [(0, made)]);
    assert!(!targets.iter().any(|target| target.kind == Kind::Inbox), "not where the rows are");

    account.act_on_threads(Act::MoveTo(made), inbox, &[first]).await.expect("moved").done(WAIT).await.expect("Proton has it");
}
