//! What the person does to messages (`cera_core::actions`) against a fake Proton.

mod common;

use std::time::Duration;

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::mail::MailError;
use cera_core::places::Kind;
use cera_core::problem::Problem;
use common::FakeProton;
use mail_api::services::proton::common::ConversationId;
use mail_api::services::proton::response_data::{
    Conversation, ConversationCount, ConversationLabel, MessageCount, MessageMetadata,
};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::LabelId;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);

/// One unread message in the inbox.
async fn one_unread() -> (FakeProton, MessageMetadata) {
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 1 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let mut message = message_body_test_message_simple().metadata;
    message.label_ids = vec![LabelId::inbox(), LabelId::all_mail()];
    message.unread = true;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.clone()]).await;
    (fake, message)
}

async fn place_count(account: &OpenAccount, kind: Kind) -> u64 {
    let places = account.places().await.expect("the places");
    places.system.iter().find(|place| place.kind == kind).expect("the place").count
}

async fn place_id(account: &OpenAccount, kind: Kind) -> u64 {
    let places = account.places().await.expect("the places");
    places.system.iter().find(|place| place.kind == kind).expect("the place").id
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_shows_at_once_and_reaches_proton() {
    let (fake, message) = one_unread().await;
    fake.proton.mock_put_messages_read(vec![message.id.clone()], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    assert_eq!(place_count(&account, Kind::Inbox).await, 1);

    let pending = account.act(Act::Read, &[inbox[0].id]).await.expect("read");
    assert_eq!(place_count(&account, Kind::Inbox).await, 0, "the store has it before Proton answers");
    pending.done(WAIT).await.expect("Proton has it");
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_to_the_archive_reaches_proton() {
    let (fake, message) = one_unread().await;
    fake.proton.mock_label_messages(&LabelId::archive(), vec![message.id.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let archive = place_id(&account, Kind::Archive).await;
    account.act(Act::MoveTo(archive), &[inbox[0].id]).await.expect("moved").done(WAIT).await.expect("Proton has it");
    assert_eq!(place_count(&account, Kind::Inbox).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_proton_refuses_is_put_back() {
    let (fake, _) = one_unread().await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/messages/read"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "Refused" })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let result = account.act(Act::Read, &[inbox[0].id]).await.expect("read").done(WAIT).await;
    let refused = Problem::Refused { code: 2001, message: "Refused".into() };
    assert!(matches!(&result, Err(MailError::Proton(problem)) if *problem == refused), "{result:?}");
    assert_eq!(place_count(&account, Kind::Inbox).await, 1, "the store is as it was");
}

/// One unread thread in the inbox.
async fn one_unread_thread() -> (FakeProton, Conversation) {
    let params = Params {
        conversation_count: vec![ConversationCount { label_id: LabelId::inbox(), total: 1, unread: 1 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let thread = Conversation {
        id: ConversationId::from("c-1"),
        subject: "A thread".to_owned(),
        num_messages: 1,
        num_unread: 1,
        labels: vec![ConversationLabel {
            id: LabelId::inbox(),
            context_num_messages: 1,
            context_num_unread: 1,
            context_time: 1_700_000_000,
            ..ConversationLabel::test_default()
        }],
        ..Conversation::test_default()
    };
    fake.proton.mock_get_conversations(vec![thread.clone()], 1..).await;
    let mut message = message_body_test_message_simple().metadata;
    message.conversation_id = thread.id.clone();
    message.label_ids = vec![LabelId::inbox(), LabelId::all_mail()];
    message.unread = true;
    fake.proton.mock_get_messages().respond_with(vec![message]).await;
    (fake, thread)
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_a_thread_reaches_proton() {
    let (fake, thread) = one_unread_thread().await;
    fake.proton.mock_mark_conversation_read(vec![thread.id.clone()], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");
    assert_eq!(threads.len(), 1);

    let inbox = place_id(&account, Kind::Inbox).await;
    account.act_on_threads(Act::Read, inbox, &[threads[0].id]).await.expect("read").done(WAIT).await.expect("Proton has it");
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_a_thread_to_the_trash_reaches_proton() {
    let (fake, thread) = one_unread_thread().await;
    fake.proton.mock_label_conversation(&LabelId::trash(), vec![thread.id.clone()], None, vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");

    let (inbox, trash) = (place_id(&account, Kind::Inbox).await, place_id(&account, Kind::Trash).await);
    account.act_on_threads(Act::MoveTo(trash), inbox, &[threads[0].id]).await.expect("moved").done(WAIT).await.expect("Proton has it");
}

/// Waits until Proton was asked `PUT path` `times` times.
async fn asked(fake: &FakeProton, path: &str, times: usize) {
    let started = std::time::Instant::now();
    while fake.requests("PUT", path).await.len() < times {
        assert!(started.elapsed() < WAIT, "Proton was not asked PUT {path}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A move Proton has already is taken back by moving back.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_is_taken_back() {
    let (fake, message) = one_unread().await;
    fake.proton.mock_label_messages(&LabelId::archive(), vec![message.id.clone()]).await;
    fake.proton.mock_unlabel_messages(&LabelId::archive(), vec![message.id.clone()], vec![]).await;
    fake.proton.mock_label_messages(&LabelId::inbox(), vec![message.id.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let archive = place_id(&account, Kind::Archive).await;
    let mut pending = account.act(Act::MoveTo(archive), &[inbox[0].id]).await.expect("moved");
    let take_back = pending.take_back().expect("a move can be taken back");
    pending.done(WAIT).await.expect("Proton has it");
    assert_eq!(place_count(&account, Kind::Inbox).await, 0);

    account.take_back(take_back).await.expect("taken back");
    assert_eq!(place_count(&account, Kind::Inbox).await, 1, "back in the inbox, unread");
    // The SDK takes it back as Archive's label removed and Inbox's added. (Archiving left it unread, so nothing
    // marks it unread again.)
    asked(&fake, "/mail/v4/messages/unlabel", 1).await;
    asked(&fake, "/mail/v4/messages/label", 2).await;
}
