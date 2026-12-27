//! What the person does about a sender and the clock (`cera_core::sender_actions`, `cera_core::snoozing`) against a
//! fake Proton: each action is the requests the SDK makes for it, and the blocked list is read from the store.

use std::time::Duration;

use cera_core::actions::Pending;
use cera_core::places::Kind;
use cera_core::sender_actions::Blocked;
use mail_api::services::proton::common::MessageId;
use mail_api::services::proton::response_data::{
    IncomingDefault as ApiIncomingDefault, IncomingDefaultLocation as ApiLocation, MessageCount,
};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::message_body_test_params;
use mail_core_api::services::proton::LabelId;

use crate::common::FakeProton;

pub(crate) const WAIT: Duration = Duration::from_secs(10);

pub(crate) async fn place_id(account: &cera_core::core::OpenAccount, kind: Kind) -> u64 {
    let places = account.places().await.expect("the places");
    places.system.iter().find(|place| place.kind == kind).expect("the place").id
}

/// An address blocked, as Proton answers the block.
pub(crate) fn blocked_at_proton(address: &str) -> ApiIncomingDefault {
    ApiIncomingDefault {
        email: Some(address.into()),
        location: ApiLocation::Blocked,
        action: None,
        id: format!("incoming-{address}"),
        domain: None,
    }
}

/// Every change Proton has to take, done.
pub(crate) async fn all_done(pending: Vec<Pending>) {
    for done in pending {
        done.done(WAIT).await.expect("Proton has it");
    }
}

/// One unread message in Spam.
pub(crate) async fn one_in_spam() -> (FakeProton, MessageId) {
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::spam(), total: 1, unread: 1 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let mut message = crate::bodies::message_with("<p>You won a prize</p>");
    message.metadata.label_ids = vec![LabelId::spam(), LabelId::all_mail()];
    message.metadata.unread = true;
    fake.proton.mock_get_messages().given_label_id(&LabelId::spam()).respond_with(vec![message.metadata.clone()]).await;
    let id = message.metadata.id.clone();
    (fake, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_snoozed_with_one_request_and_unsnoozed_with_one() {
    let (fake, thread) = crate::actions::one_unread_thread().await;
    let until = jiff::Timestamp::now().as_second() as u64 + 86_400;
    fake.proton.mock_put_conversations_snooze(vec![thread.id.clone()], until, vec![]).await;
    fake.proton.mock_put_conversations_unsnooze(vec![thread.id.clone()], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");
    let (inbox, archive) = (place_id(&account, Kind::Inbox).await, place_id(&account, Kind::Archive).await);

    // Refused before anything is asked: a time that has passed, and a place the SDK does not snooze from.
    assert!(account.snooze(inbox, &[threads[0].id], 1_000).await.is_err(), "a time in the past");
    assert!(account.snooze(archive, &[threads[0].id], until).await.is_err(), "the SDK snoozes from the Inbox and Snoozed only");
    assert!(fake.requests("PUT", "/mail/v4/conversations/snooze").await.is_empty());

    account.snooze(inbox, &[threads[0].id], until).await.expect("snoozed").done(WAIT).await.expect("Proton has it");
    assert_eq!(fake.requests("PUT", "/mail/v4/conversations/snooze").await.len(), 1);
    let snoozed = account.snoozed_place().await.expect("the places").expect("the Snoozed place, as Undo finds it");
    assert_eq!(snoozed, place_id(&account, Kind::Snoozed).await);
    // The undo of a snooze is looked at in the store first (R12): in Snoozed it stands; out of it, it is refused.
    account.still_in(true, &[threads[0].id], snoozed).await.expect("the thread is in Snoozed, where the snooze put it");
    assert_eq!(account.still_in(true, &[threads[0].id], inbox).await, Err(cera_core::actions::NotUndone::Moved), "not in the Inbox");
    assert_eq!(account.still_in(true, &[999_999], snoozed).await, Err(cera_core::actions::NotUndone::Deleted), "a row the store lacks");
    account.unsnooze(snoozed, &[threads[0].id]).await.expect("unsnoozed").done(WAIT).await.expect("Proton has it");
    assert_eq!(fake.requests("PUT", "/mail/v4/conversations/unsnooze").await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sender_is_blocked_listed_and_unblocked_with_one_request_each() {
    let fake = FakeProton::new().await;
    fake.proton.mock_post_incoming_default(blocked_at_proton("ana@example.com")).await;
    fake.proton.mock_delete_incoming_default().await;
    let (_core, account) = fake.sign_in().await;
    assert!(account.blocked_senders().await.expect("the list").is_empty());

    account.block_sender("ana@example.com").await.expect("blocked").done(WAIT).await.expect("Proton has it");
    assert_eq!(
        account.blocked_senders().await.expect("the list"),
        [Blocked { address: Some("ana@example.com".to_owned()), domain: None }],
        "the list is the store's, at once"
    );
    account.unblock("ana@example.com").await.expect("unblocked").done(WAIT).await.expect("Proton has it");
    assert!(account.blocked_senders().await.expect("the list").is_empty());
    assert_eq!(fake.requests("POST", "/mail/v4/incomingdefaults").await.len(), 1);
    assert_eq!(fake.requests("PUT", "/mail/v4/incomingdefaults/delete").await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_reported_as_phishing_is_moved_and_its_body_sent_once() {
    let fake = crate::bodies::inbox_holding(&crate::bodies::message_with("<p>Log in here</p>"), |_| {}).await;
    let message = crate::bodies::message_with("<p>Log in here</p>");
    fake.proton.mock_label_messages(&LabelId::spam(), vec![message.metadata.id.clone()]).await;
    fake.proton.mock_report_phishing().await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    all_done(account.report_phishing(inbox[0].id).await.expect("reported")).await;
    let reports = fake.requests("POST", "/core/v4/reports/phishing").await;
    assert_eq!(reports.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&reports[0].body).expect("a JSON body");
    assert_eq!(body["MessageID"], message.metadata.id.to_string(), "the report names the message");
    assert!(body["Body"].is_string(), "and holds its body");
    assert_eq!(fake.requests("PUT", "/mail/v4/messages/label").await.len(), 1, "one move to Spam");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_marked_not_spam_is_moved_to_the_inbox_and_proton_told() {
    let (fake, id) = one_in_spam().await;
    fake.proton.mock_label_messages(&LabelId::inbox(), vec![id.clone()]).await;
    fake.proton.mock_put_message_ham(&id).await;
    let (_core, account) = fake.sign_in().await;
    let spam = place_id(&account, Kind::Spam).await;
    let listed = account.messages(spam, 10, WAIT).await.expect("Spam");

    all_done(account.not_spam(&[listed[0].id]).await.expect("not spam")).await;
    assert_eq!(fake.requests("PUT", &format!("/mail/v4/messages/{id}/mark/ham")).await.len(), 1);
}
