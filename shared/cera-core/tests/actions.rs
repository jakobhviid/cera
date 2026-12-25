//! What the person does to messages (`cera_core::actions`) against a fake Proton.

mod common;

use std::time::Duration;

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::mail::MailError;
use cera_core::places::Kind;
use cera_core::problem::Problem;
use common::FakeProton;
use mail_api::services::proton::response_data::{MessageCount, MessageMetadata};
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
