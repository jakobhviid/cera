//! A conversation shown follows its thread in the store (DESIGN.md, "The conversation"): a message that arrives, a flag
//! that changes, and a conversation or message deleted elsewhere, all read from the store with no request to Proton,
//! and in words when it is gone, never an ID.

use std::time::Duration;

use cera_core::mail::{MailError, MessageRow};
use cera_core::threads::{Stored, update};
use mail_api::services::proton::prelude::MailEventV6;
use mail_api::services::proton::response_data::{
    Conversation, ConversationCount, MailConversationEventV6, MailMessageEventV6, Message as ApiMessage,
};
use mail_api::services::proton::responses::{
    GetConversationResponse, GetConversationsResponse, GetMessageResponse, GetMessagesResponse, RunningTasks,
};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::message_body_test_params;
use mail_core_api::services::proton::{Action, LabelId};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::{FakeProton, quiet_event};
use crate::guard::{api_conversation, message_in};

const WAIT: Duration = Duration::from_secs(10);

/// The conversation `c-1` in the inbox with three messages, `m-0` the newest, and a fake that serves it and each of its
/// messages.
pub(crate) async fn conversation_of_three() -> (FakeProton, Conversation, Vec<ApiMessage>) {
    conversation_of_three_labelled(Vec::new()).await
}

/// [`conversation_of_three`] on an account that has the labels `labels`.
pub(crate) async fn conversation_of_three_labelled(
    labels: Vec<mail_core_api::services::proton::Label>,
) -> (FakeProton, Conversation, Vec<ApiMessage>) {
    let conversation = api_conversation("c-1", 3, 1_700_000_300);
    let messages: Vec<ApiMessage> = (0..3)
        .map(|n| {
            message_in(
                &crate::bodies::message_with(&format!("<p>Message {n}.</p>")),
                &format!("m-{n}"),
                &conversation,
                1_700_000_300 - n * 60,
                false,
            )
        })
        .collect();
    let base = message_body_test_params();
    let mut by_kind = base.labels.clone();
    if !labels.is_empty() {
        by_kind.insert(mail_core_api::services::proton::LabelType::Label, labels);
    }
    let params = Params {
        labels: by_kind,
        conversation_count: vec![ConversationCount { label_id: LabelId::inbox(), total: 1, unread: 0 }],
        ..base
    };
    let fake = FakeProton::with(params).await;
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/conversations"))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetConversationsResponse {
            conversations: vec![conversation.clone()],
            tasks_running: RunningTasks::none(),
            stale: false,
            total: 1,
        }))
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(|request: &wiremock::Request| request.url.query_pairs().any(|(name, _)| name.starts_with("ConversationID")))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetMessagesResponse {
            total: 0,
            messages: Vec::new(),
            tasks_running: RunningTasks::none(),
            stale: false,
        }))
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/conversations/c-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetConversationResponse {
            conversation: conversation.clone(),
            messages: messages.iter().map(|message| message.metadata.clone()).collect(),
        }))
        .mount(fake.server())
        .await;
    for message in &messages {
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v4/messages/{}", message.metadata.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(GetMessageResponse { message: message.clone() }))
            .mount(fake.server())
            .await;
    }
    (fake, conversation, messages)
}

/// What Proton's event number `round` tells: the messages `acted` (each with its action), and the conversations
/// `conversations`; the SDK then fetches the metadata of those `served` (the messages' current state) by ID, as it does
/// for a change it is told of. The next event is a quiet one.
pub(crate) async fn event(
    fake: &FakeProton,
    round: usize,
    acted: &[(&ApiMessage, Action)],
    conversations: &[(&Conversation, Action)],
    served: &[ApiMessage],
) {
    // An event makes the SDK ask for the places' counts again.
    for at in ["/api/mail/v4/messages/count", "/api/mail/v4/conversations/count"] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000, "Counts": [] })))
            .with_priority(1)
            .mount(fake.server())
            .await;
    }
    if let Some(first) = served.first() {
        let first_id = first.metadata.id.to_string();
        Mock::given(method("GET"))
            .and(path("/api/mail/v4/messages"))
            .and(move |request: &wiremock::Request| {
                request.url.query_pairs().any(|(name, value)| name == "ID[0]" && value == first_id.as_str())
            })
            .respond_with(ResponseTemplate::new(200).set_body_json(GetMessagesResponse {
                total: served.len() as u64,
                messages: served.iter().map(|message| message.metadata.clone()).collect(),
                tasks_running: RunningTasks::none(),
                stale: false,
            }))
            .with_priority(1)
            .mount(fake.server())
            .await;
    }
    let told = MailEventV6 {
        event_id: (round + 1).to_string().into(),
        labels: None,
        conversations: (!conversations.is_empty()).then(|| {
            conversations.iter().map(|(conversation, action)| MailConversationEventV6 { id: conversation.id.clone(), action: *action }).collect()
        }),
        incoming_defaults: None,
        mail_settings: None,
        messages: (!acted.is_empty())
            .then(|| acted.iter().map(|(message, action)| MailMessageEventV6 { id: message.metadata.id.clone(), action: *action }).collect()),
        refresh: false,
        has_more: false,
    };
    Mock::given(method("GET"))
        .and(path(format!("/api/mail/v6/events/{round}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::to_value(told).expect("JSON")))
        .with_priority(1)
        .mount(fake.server())
        .await;
    for product in ["core", "contacts"] {
        Mock::given(method("GET"))
            .and(path(format!("/api/{product}/v6/events/{round}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(quiet_event(&(round + 1).to_string())))
            .with_priority(1)
            .mount(fake.server())
            .await;
    }
    for product in ["core", "contacts", "mail"] {
        Mock::given(method("GET"))
            .and(path(format!("/api/{product}/v6/events/{}", round + 1)))
            .respond_with(ResponseTemplate::new(200).set_body_json(quiet_event(&(round + 1).to_string())))
            .with_priority(2)
            .mount(fake.server())
            .await;
    }
}

fn messages_of(stored: Stored) -> Vec<MessageRow> {
    match stored {
        Stored::Messages(rows) => rows,
        Stored::Gone => panic!("the thread is gone"),
    }
}

fn row(id: u64, time: u64) -> MessageRow {
    MessageRow {
        trashed: false,
        id,
        conversation: false,
        from: "anna@example.com".into(),
        from_name: String::new(),
        to: String::new(),
        subject: "Hello".into(),
        time,
        unread: false,
        messages: 1,
        starred: false,
        attachments: false,
        size: 0,
        draft: false,
        recipients: Vec::new(),
        labels: Vec::new(),
        senders: Vec::new(),
        addressees: Vec::new(),
    }
}

/// A message that arrives is added, one whose flags change is changed, one gone is removed, and a draft the pane never
/// showed (the person's own reply saving) or one it is writing inline is never added.
#[test]
fn what_arrives_changes_and_goes_is_told_in_place() {
    let shown = [row(1, 10), row(2, 20), row(3, 30)];
    let mut read = row(2, 20);
    read.unread = true;
    let mut draft = row(6, 50);
    draft.draft = true;
    let stored = [row(1, 10), read.clone(), row(4, 40), row(5, 45), draft.clone()];
    let told = update(&shown, &stored, &[5]);
    assert_eq!(told.removed, [3], "a message gone loses its card");
    assert_eq!(told.added, [row(4, 40)], "a new message, not the draft being written inline, and not a new draft");
    assert_eq!(told.changed, [read], "only the changed row");
    assert_eq!(update(&stored, &stored, &[5]).removed, [5], "a draft taken up for writing leaves");
}

#[test]
fn a_thread_as_it_is_shown_changes_nothing() {
    let shown = [row(1, 10), row(2, 20)];
    assert!(update(&shown, &shown, &[]).is_empty());
}

/// A new message in the store (an event brings it) is in the conversation's rows, newest last, and a flag changed is
/// in its row, both read from the store with no request.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_arrives_and_a_flag_that_changes_are_in_the_stored_thread() {
    let (fake, conversation, messages) = conversation_of_three().await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");
    let id = threads[0].id;
    let opened = account.thread(id).await.expect("the conversation");
    assert_eq!(opened.len(), 3);
    let mut watch = account.watch_threads().await.expect("a watch");

    // A fourth message arrives, and the newest is starred elsewhere.
    let arrived = message_in(&crate::bodies::message_with("<p>Message 3.</p>"), "m-3", &conversation, 1_700_000_400, true);
    let mut starred = messages[0].clone();
    starred.metadata.label_ids.push(LabelId::starred());
    let served = [arrived.clone(), starred.clone()];
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages/m-3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetMessageResponse { message: arrived.clone() }))
        .mount(fake.server())
        .await;
    event(&fake, 0, &[(&arrived, Action::Create), (&starred, Action::UpdateFlags)], &[], &served).await;
    account.catch_up(WAIT).await.expect("caught up");
    assert!(tokio::time::timeout(Duration::from_secs(5), watch.next()).await.expect("the store rang"));

    let before = fake.settled_count().await;
    let stored = messages_of(account.stored_thread(id, true).await.expect("the store's read"));
    assert_eq!(stored.len(), 4, "the new message is in the thread");
    assert_eq!(stored.last().map(|row| row.time), Some(1_700_000_400), "oldest first, so it is the newest end");
    assert!(stored.iter().find(|row| row.time == 1_700_000_300).is_some_and(|row| row.starred), "the changed flag is in its row");
    assert_eq!(fake.settled_count().await, before, "reading the store asked Proton");

    // What a pane that showed the three does with it: add one, change one, remove none.
    let told = update(&opened, &stored, &[]);
    assert_eq!((told.added.len(), told.changed.len(), told.removed.len()), (1, 1, 0));
}

/// A conversation deleted elsewhere is gone in the store's read, in words, however often it is read, and a message
/// deleted from it is not in its rows.
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_deleted_elsewhere_is_gone() {
    let (fake, conversation, messages) = conversation_of_three().await;
    let (_core, account) = fake.sign_in().await;
    let id = account.threads(10, WAIT).await.expect("the threads")[0].id;
    let first = account.thread(id).await.expect("the conversation")[0].id;
    let mut watch = account.watch_threads().await.expect("a watch");

    // The newest message is deleted: the thread has two.
    event(&fake, 0, &[(&messages[0], Action::Delete)], &[], &[]).await;
    account.catch_up(WAIT).await.expect("caught up");
    assert!(tokio::time::timeout(Duration::from_secs(5), watch.next()).await.expect("the store rang"));
    assert_eq!(messages_of(account.stored_thread(id, true).await.expect("read")).len(), 2);

    // Then the conversation: it is gone, and so is each of its messages.
    event(&fake, 1, &[], &[(&conversation, Action::Delete)], &[]).await;
    account.catch_up(WAIT).await.expect("caught up");
    assert!(tokio::time::timeout(Duration::from_secs(5), watch.next()).await.expect("the store rang"));
    let before = fake.settled_count().await;
    for _ in 0..3 {
        assert_eq!(account.stored_thread(id, true).await.expect("read"), Stored::Gone);
        assert_eq!(account.stored_thread(first, false).await.expect("read"), Stored::Gone, "a message of it, shown alone");
    }
    assert_eq!(fake.settled_count().await, before, "reading the store asked Proton");
}

/// A conversation that is not there when it is opened (from a notification, Show in Mail, a stale search result) says
/// so in words: never "no thread 123".
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_opened_after_it_was_deleted_says_so_in_words() {
    let (fake, conversation, _) = conversation_of_three().await;
    let (_core, account) = fake.sign_in().await;
    let id = account.threads(10, WAIT).await.expect("the threads")[0].id;
    event(&fake, 0, &[], &[(&conversation, Action::Delete)], &[]).await;
    account.catch_up(WAIT).await.expect("caught up");

    let opened = account.thread(id).await;
    let Err(error) = opened else { panic!("a deleted conversation opened") };
    assert!(matches!(error, MailError::Gone), "{error:?}");
    let words = error.to_string();
    assert!(!words.contains("no thread") && !words.contains(&id.to_string()), "{words}");
    assert!(matches!(account.thread(987_654).await, Err(MailError::Gone)), "a conversation the account never had");
    assert!(!error.worth_retrying(), "asking again will not bring it back");
}
