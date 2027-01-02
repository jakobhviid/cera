//! An open account's mail (`cera_core::mail`) against a fake Proton: listing the inbox, reading a message, sending
//! one, and catching up on Proton's events, with the real core and SDK on Cera's side. The SDK's helpers mount most
//! of Proton's answers and expect each request a set number of times, so every test also fails on a request Cera
//! makes more often than it should.


use std::time::Duration;

use cera_core::mail::{MailError, SendFailure};
use cera_core::problem::Problem;
use crate::common::{FakeProton, mock_event, quiet_event};
use mail_api::services::proton::common::{ConversationId, MessageId};
use mail_api::services::proton::prelude::{MailEventV6, RunningTasks};
use mail_api::services::proton::response_data::{
    Conversation as ApiConversation, ConversationLabel, Message as ApiMessage, MessageCount, MessageFlags,
    MailMessageEventV6, MessageMetadata, MessageRecipient, MessageSender,
};
use mail_api::services::proton::responses::{
    GetConversationsCountResponse, GetMessagesCountResponse, GetMessagesResponse, PostCancelSendResponse,
};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::{DEFAULT_MAIL_SETTINGS, Params};
use mail_common::test_utils::message_body::{
    TEST_MESSAGE_BODY_DECRYPTED, TEST_MESSAGE_BODY_MIME_DECRYPTED, message_body_test_message_mime,
    message_body_test_message_simple, message_body_test_params,
};
use mail_common::test_utils::messages::TestDraftSendRequest;
use mail_core_common::test_utils::addresses_public::{TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user};
use mail_core_api::services::proton::common::ApiErrorInfo;
use mail_core_api::services::proton::{Action, GetKeysAllResponse, LabelId};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

pub(crate) const WAIT: Duration = Duration::from_secs(10);

/// Someone outside Proton.
pub(crate) const OUTSIDE: &str = "someone@example.com";

/// A message in the inbox, on the SDK's fixture.
fn inbox_message(id: &str, subject: &str, from: &str, time: u64, unread: bool) -> MessageMetadata {
    let mut message = message_body_test_message_simple().metadata;
    message.id = MessageId::from(id.to_owned());
    message.conversation_id = ConversationId::from(format!("conversation-{id}"));
    message.subject = subject.to_owned();
    message.sender = MessageSender { address: from.into(), name: from.into(), ..MessageSender::default() };
    message.time = time;
    message.unread = unread;
    message.label_ids = vec![LabelId::inbox()];
    message
}

/// The account's address and keys, with an inbox of `total` messages, `unread` of them unread.
pub(crate) fn inbox_of(total: u64, unread: u64) -> Params {
    Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total, unread }],
        ..message_body_test_params()
    }
}

fn subjects(rows: &[cera_core::mail::MessageRow]) -> Vec<&str> {
    rows.iter().map(|row| row.subject.as_str()).collect()
}

/// Three messages in the inbox, out of order on purpose: the SDK sorts what it keeps.
async fn three_in_the_inbox() -> FakeProton {
    let fake = FakeProton::with(inbox_of(3, 1)).await;
    let messages = vec![
        inbox_message("m-middle", "Middle", "b@example.com", 1_700_000_200, false),
        inbox_message("m-newest", "Newest", "c@example.com", 1_700_000_300, true),
        inbox_message("m-oldest", "Oldest", "a@example.com", 1_700_000_100, false),
    ];
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inbox_lists_what_proton_has_newest_first() {
    let fake = three_in_the_inbox().await;
    let (_core, account) = fake.sign_in().await;

    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    assert_eq!(subjects(&inbox), ["Newest", "Middle", "Oldest"]);
    assert_eq!(inbox[0].from, "c@example.com");
    assert_eq!(inbox[0].time, 1_700_000_300);
    assert!(inbox[0].unread);
    assert!(!inbox[1].unread);
    assert!(inbox.iter().all(|row| row.id != 0), "{inbox:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inbox_gives_at_most_count_the_newest() {
    // Proton answers all three, though the SDK asks for a page of two.
    let fake = three_in_the_inbox().await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(subjects(&account.inbox(2, WAIT).await.expect("the inbox")), ["Newest", "Middle"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_inbox_is_an_empty_list() {
    let fake = FakeProton::with(inbox_of(0, 0)).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![]).await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(account.inbox(10, WAIT).await.expect("the inbox"), []);
}

/// One message in the inbox, whose body Proton gives, once: listing a page also queues a prefetch of every listed
/// message's body, and a read right after waits for it (`third_party/patches/0010`).
pub(crate) async fn one_in_the_inbox(message: &ApiMessage) -> FakeProton {
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.metadata.clone()]).await;
    fake.proton.mock_get_message_with_expected(&message.metadata.id, message.clone(), 1).await;
    fake
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_decrypts_the_body_and_keeps_it() {
    let message = message_body_test_message_simple();
    let fake = one_in_the_inbox(&message).await;
    let (_core, account) = fake.sign_in().await;

    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    assert_eq!(subjects(&inbox), [message.metadata.subject.as_str()]);
    let read = account.read(inbox[0].id).await.expect("the body");
    assert_eq!(read.body, TEST_MESSAGE_BODY_DECRYPTED);
    assert_eq!(read.mime_type, "TextHtml");

    // Once read, the body is kept: reading again asks Proton nothing.
    let body_path = format!("/mail/v4/messages/{}", message.metadata.id);
    let fetched = fake.requests("GET", &body_path).await.len();
    let again = account.read(inbox[0].id).await.expect("the body again");
    assert_eq!(again.body, TEST_MESSAGE_BODY_DECRYPTED);
    assert_eq!(fake.requests("GET", &body_path).await.len(), fetched);
}

/// A body in MIME with attachments (as PGP/MIME senders and Proton's own imports send) reads as its text; the
/// attachments stay out of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_mime_body_reads_as_its_text() {
    let mut message = message_body_test_message_mime();
    message.metadata.label_ids = vec![LabelId::inbox()];
    let fake = one_in_the_inbox(&message).await;
    let (_core, account) = fake.sign_in().await;

    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let read = account.read(inbox[0].id).await.expect("the body");
    assert_eq!(read.body, TEST_MESSAGE_BODY_MIME_DECRYPTED, "as {}", read.mime_type);
}

/// The stores are encrypted (`third_party/patches/0008`): what was read is nowhere on disk as it is.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_read_stays_encrypted_on_disk() {
    let message = message_body_test_message_simple();
    let fake = one_in_the_inbox(&message).await;
    let (core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    account.read(inbox[0].id).await.expect("the body");
    drop(account);
    drop(core);

    for text in [message.metadata.subject.as_str(), TEST_MESSAGE_BODY_DECRYPTED] {
        assert_eq!(fake.in_the_clear(text), Vec::<std::path::PathBuf>::new(), "{text:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_that_does_not_decrypt_is_an_error() {
    let mut message = message_body_test_message_simple();
    // Armored, but no message encrypted to this account's keys.
    message.body.body = "-----BEGIN PGP MESSAGE-----\n\nwV4DAAAAAAAAAAASAQdAAAAA\n=AAAA\n-----END PGP MESSAGE-----\n".to_owned();
    let fake = one_in_the_inbox(&message).await;
    let (_core, account) = fake.sign_in().await;

    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let result = account.read(inbox[0].id).await;
    assert!(matches!(result, Err(MailError::Sdk(_))), "{result:?}");
}

/// A message in the inbox whose body Proton answers with `answer`.
async fn one_in_the_inbox_answering(message: &ApiMessage, answer: ResponseTemplate) -> FakeProton {
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.metadata.clone()]).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/mail/v4/messages/{}", message.metadata.id)))
        .respond_with(answer)
        .mount(fake.server())
        .await;
    fake
}

/// What reading the one message gives when Proton answers its body with `answer`.
async fn reading_when_proton_answers(
    answer: ResponseTemplate,
) -> (FakeProton, Result<cera_core::mail::ReadMessage, MailError>) {
    let message = message_body_test_message_simple();
    let fake = one_in_the_inbox_answering(&message, answer).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let result = account.read(inbox[0].id).await;
    (fake, result)
}

fn refusal(code: u32, error: &str) -> serde_json::Value {
    json!({ "Code": code, "Error": error })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_carries_protons_code_and_words() {
    let answer = ResponseTemplate::new(422).set_body_json(refusal(2501, "Message does not exist"));
    let (_fake, result) = reading_when_proton_answers(answer).await;
    let expected = Problem::Refused { code: 2501, message: "Message does not exist".into() };
    assert!(matches!(&result, Err(MailError::Proton(problem)) if *problem == expected), "{result:?}");
    assert!(!result.unwrap_err().worth_retrying());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_server_is_worth_trying_again() {
    let answer = ResponseTemplate::new(503).set_body_json(refusal(503, "Service unavailable"));
    let (_fake, result) = reading_when_proton_answers(answer).await;
    assert!(matches!(&result, Err(MailError::Proton(Problem::Unavailable))), "{result:?}");
    assert!(result.unwrap_err().worth_retrying());
}

/// The SDK waits as Proton asks and tries again; when Proton still says to slow down, the window is told so.
#[tokio::test(flavor = "multi_thread")]
async fn slowing_down_is_worth_trying_again() {
    let answer = ResponseTemplate::new(429)
        .insert_header("Retry-After", "1")
        .set_body_json(refusal(2028, "Too many recent requests"));
    let (fake, result) = reading_when_proton_answers(answer).await;
    assert!(matches!(&result, Err(MailError::Proton(Problem::SlowDown))), "{result:?}");
    assert!(result.unwrap_err().worth_retrying());
    // The SDK's fetch of the body tries four times at most (muon's retry policy), waiting as asked; its prefetch of
    // the listed page and the read share one fetch (`third_party/patches/0010`), and nothing in Cera adds to that.
    let body = format!("/mail/v4/messages/{}", message_body_test_message_simple().metadata.id);
    let asked = fake.requests("GET", &body).await.len();
    assert!(asked <= 4, "Proton was asked for the body {asked} times");
}

/// No keys: someone outside Proton, sent to in the clear.
pub(crate) fn no_keys() -> GetKeysAllResponse {
    GetKeysAllResponse {
        address_keys: Default::default(),
        catch_all_keys: None,
        is_proton: false,
        proton_mx: false,
        unverified_keys: None,
        warnings: vec![],
    }
}

/// Proton's side of a send up to the send itself: `to`'s keys, and the draft saved, which Proton answers in Drafts.
pub(crate) async fn mock_draft(fake: &FakeProton, to: &str, keys: GetKeysAllResponse) -> ApiMessage {
    fake.proton.core_test_context().mock_get_keys_all(to, keys).await;
    mock_draft_saved(fake, to).await
}

/// Proton saves a draft to `to`, which it answers in Drafts.
async fn mock_draft_saved(fake: &FakeProton, to: &str) -> ApiMessage {
    let mut draft = message_body_test_message_simple();
    draft.metadata.subject = "Hello".to_owned();
    draft.metadata.label_ids = vec![LabelId::drafts(), LabelId::all_drafts()];
    draft.metadata.to_list = vec![MessageRecipient { address: to.into(), is_proton: false, name: String::new().into(), group: None }];
    fake.proton.mock_create_draft_no_validation(draft.clone()).await;
    draft
}

/// Proton takes the send of `draft`, expected once, and answers it sent.
/// Proton takes the send, delivering it at `delivery` (seconds since the epoch; 0 at once).
pub(crate) async fn mock_sent(fake: &FakeProton, draft: &ApiMessage, delivery: u64) {
    let mut sent = draft.clone();
    sent.metadata.label_ids = vec![LabelId::sent(), LabelId::all_sent()];
    sent.metadata.flags.set(MessageFlags::SENT, true);
    let conversation = ApiConversation {
        id: sent.metadata.conversation_id.clone(),
        subject: sent.metadata.subject.clone(),
        num_messages: 1,
        labels: vec![ConversationLabel {
            id: LabelId::sent(),
            context_expiration_time: 0,
            context_num_attachments: 0,
            context_num_messages: 1,
            context_num_unread: 0,
            context_size: 0,
            context_snooze_time: 0,
            context_time: 0,
        }],
        ..ApiConversation::test_default()
    };
    fake.proton.mock_send_draft(draft.metadata.id.clone(), TestDraftSendRequest::default(), sent, conversation, delivery).await;
}

/// The one send Proton got for `draft`.
async fn the_send(fake: &FakeProton, draft: &ApiMessage) -> serde_json::Value {
    let sends = fake.requests("POST", &format!("/mail/v4/messages/{}", draft.metadata.id)).await;
    assert_eq!(sends.len(), 1);
    sends[0].body_json().expect("a JSON send")
}

/// The package type Proton's send gives `address`: 1 for Proton's own encryption, 4 for the clear.
fn package_type(send: &serde_json::Value, address: &str) -> u64 {
    let packages = send["Packages"].as_array().expect("packages");
    let found = packages.iter().find_map(|package| package["Addresses"].get(address));
    found.and_then(|sub| sub["Type"].as_u64()).unwrap_or_else(|| panic!("no package for {address}: {send}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_returns_once_proton_has_it() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, 0).await;
    let (_core, account) = fake.sign_in().await;

    account.send(OUTSIDE, "Hello", "A body.", WAIT).await.expect("sent");

    // The draft Proton saved carried what was written, and the send went to it, in the clear.
    let saved = fake.requests("POST", "/mail/v4/messages").await;
    assert_eq!(saved.len(), 1);
    let saved: serde_json::Value = saved[0].body_json().expect("a JSON draft");
    assert_eq!(saved["Message"]["Subject"], "Hello");
    assert_eq!(saved["Message"]["ToList"][0]["Address"], OUTSIDE);
    assert_eq!(package_type(&the_send(&fake, &draft).await, OUTSIDE), 4);
}

/// Undo-send is held at Proton's end: the send goes at once with the person's delay, and returns when Proton has it,
/// not when the delay is over.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_with_undo_send_returns_once_proton_holds_it() {
    let fake = FakeProton::with(Params { mail_settings: Some(with_undo_send(30)), ..message_body_test_params() }).await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, 0).await;
    let (_core, account) = fake.sign_in().await;

    let started = std::time::Instant::now();
    account.send(OUTSIDE, "Hello", "A body.", WAIT).await.expect("sent");
    assert!(started.elapsed() < Duration::from_secs(10), "took {:?}", started.elapsed());
    assert_eq!(the_send(&fake, &draft).await["DelaySeconds"], 30);
}

/// The SDK's default mail settings with an undo-send delay of `seconds`.
/// A message sent with undo-send's delay, from an account that has 30 s of it; Proton delivers it in 30 s.
async fn sent_with_undo() -> (FakeProton, ApiMessage, u64) {
    let fake = FakeProton::with(Params { mail_settings: Some(with_undo_send(30)), ..message_body_test_params() }).await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("after 1970").as_secs();
    mock_sent(&fake, &draft, now + 30).await;
    (fake, draft, now + 30)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_can_be_taken_back_while_proton_holds_it() {
    let (fake, draft, delivery) = sent_with_undo().await;
    let mut back = draft.metadata.clone();
    back.flags.set(MessageFlags::SENT, false);
    fake.proton.mock_undo_send(draft.metadata.id.clone(), Ok(PostCancelSendResponse { message: back })).await;
    let (_core, account) = fake.sign_in().await;

    let sent = account.send(OUTSIDE, "Hello", "A body.", WAIT).await.expect("sent");
    assert_eq!(sent.undo_until, delivery);
    account.undo_send(sent.id, WAIT).await.expect("taken back");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undo_after_delivery_is_too_late() {
    let (fake, draft, _) = sent_with_undo().await;
    let too_late = ApiErrorInfo { code: 2511, error: Some("Message already sent".to_owned()), details: None };
    fake.proton.mock_undo_send(draft.metadata.id.clone(), Err(too_late)).await;
    let (_core, account) = fake.sign_in().await;

    let sent = account.send(OUTSIDE, "Hello", "A body.", WAIT).await.expect("sent");
    let result = account.undo_send(sent.id, WAIT).await;
    assert!(matches!(result, Err(MailError::TooLateToUndo)), "{result:?}");
}

pub(crate) fn with_undo_send(seconds: u32) -> mail_api::services::proton::response_data::MailSettings {
    let mut settings = DEFAULT_MAIL_SETTINGS.clone();
    settings.delay_send_seconds = seconds;
    settings
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_to_proton_is_encrypted_to_the_recipients_key() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, TEST_OTHER_USER_EMAIL, testdata_address_keys_other_user()).await;
    mock_sent(&fake, &draft, 0).await;
    let (_core, account) = fake.sign_in().await;

    account.send(TEST_OTHER_USER_EMAIL, "Hello", "A body.", WAIT).await.expect("sent");

    let send = the_send(&fake, &draft).await;
    assert_eq!(package_type(&send, TEST_OTHER_USER_EMAIL), 1);
    assert!(!send.to_string().contains("A body."), "the body went in the clear: {send}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_proton_refuses_is_an_error() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let refusal = ApiErrorInfo { code: 2001, error: Some("The recipient does not exist".to_owned()), details: None };
    fake.proton.mock_send_draft_failure(draft.metadata.id.clone(), refusal).await;
    let (_core, account) = fake.sign_in().await;

    let result = account.send(OUTSIDE, "Hello", "A body.", WAIT).await;
    assert!(matches!(result, Err(MailError::Send(SendFailure::Other(_)))), "{result:?}");
    assert!(!result.unwrap_err().worth_retrying());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_proton_does_not_answer_in_time_is_a_timeout() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    Mock::given(method("POST"))
        .and(path(format!("/api/mail/v4/messages/{}", draft.metadata.id)))
        .respond_with(ResponseTemplate::new(503).set_delay(Duration::from_secs(5)))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let wait = Duration::from_millis(500);
    let result = account.send(OUTSIDE, "Hello", "A body.", wait).await;
    assert!(matches!(result, Err(MailError::Timeout(given)) if given == wait), "{result:?}");
}

/// A mail event, the account at `to` after it, that names `message` as created, with `more` saying Proton holds more.
fn created(to: &str, message: &MessageMetadata, more: bool) -> serde_json::Value {
    serde_json::to_value(MailEventV6 {
        event_id: to.to_owned().into(),
        labels: None,
        conversations: None,
        incoming_defaults: None,
        mail_settings: None,
        messages: Some(vec![MailMessageEventV6 { id: message.id.clone(), action: Action::Create }]),
        refresh: false,
        has_more: more,
    })
    .expect("JSON")
}

/// Proton answers the SDK's fetch of `message` by its ID, once.
async fn fetched_by_id(fake: &FakeProton, message: &MessageMetadata) {
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("ID[0]", message.id.to_string()))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetMessagesResponse {
            messages: vec![message.clone()],
            tasks_running: RunningTasks::none(),
            stale: false,
            total: 1,
        }))
        .with_priority(1)
        .expect(1)
        .mount(fake.server())
        .await;
}

/// Proton's events come in pages: one that says it holds more is followed at once, so a catch-up returns with every
/// page applied, not the first alone.
#[tokio::test(flavor = "multi_thread")]
async fn catching_up_follows_every_page_of_events() {
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    let old = inbox_message("m-old", "Old", "a@example.com", 1_700_000_100, false);
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![old]).await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(subjects(&account.inbox(10, WAIT).await.expect("the inbox")), ["Old"]);

    let first = inbox_message("m-first", "First", "b@example.com", 1_700_000_200, true);
    let second = inbox_message("m-second", "Second", "b@example.com", 1_700_000_300, true);
    mock_event(fake.server(), "mail", "0", created("1", &first, true)).await;
    mock_event(fake.server(), "mail", "1", created("2", &second, false)).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "2", quiet_event("2")).await;
    }
    for product in ["core", "contacts"] {
        mock_event(fake.server(), product, "1", quiet_event("2")).await;
    }
    fetched_by_id(&fake, &first).await;
    fetched_by_id(&fake, &second).await;
    counters_answer(&fake, inbox_of(3, 2)).await;

    account.catch_up(WAIT).await.expect("caught up");
    assert_eq!(subjects(&account.inbox(10, WAIT).await.expect("the inbox")), ["Second", "First", "Old"]);
}

/// Proton says to refresh, as it does when its events no longer reach back to the account's last one: the SDK starts
/// mail over (labels, counters and settings again; the lists from Proton), and the inbox then lists what Proton has,
/// though no event named it.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_refresh_the_inbox_is_protons_again() {
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    let old = inbox_message("m-old", "Old", "a@example.com", 1_700_000_100, false);
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![old.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(subjects(&account.inbox(10, WAIT).await.expect("the inbox")), ["Old"]);

    let missed = inbox_message("m-missed", "Missed", "b@example.com", 1_700_000_200, true);
    let refresh = serde_json::to_value(MailEventV6 {
        event_id: "1".to_owned().into(),
        labels: None,
        conversations: None,
        incoming_defaults: None,
        mail_settings: None,
        messages: None,
        refresh: true,
        has_more: false,
    })
    .expect("JSON");
    mock_event(fake.server(), "mail", "0", refresh).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("LabelID[0]", LabelId::inbox().to_string()))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetMessagesResponse {
            messages: vec![missed, old],
            tasks_running: RunningTasks::none(),
            stale: false,
            total: 2,
        }))
        .with_priority(1)
        .mount(fake.server())
        .await;
    counters_answer(&fake, inbox_of(2, 1)).await;
    // Starting over fetches the mail settings, the incoming defaults and each kind of label (labels, folders, system)
    // once more, each once.
    let settings = json!({ "Code": 1000, "MailSettings": *DEFAULT_MAIL_SETTINGS });
    let defaults = json!({ "Code": 1000, "IncomingDefaults": [], "Total": 0, "GlobalTotal": 0 });
    let labels = json!({ "Code": 1000, "Labels": [] });
    for (at, answer, times) in [
        ("/api/mail/v4/settings", settings, 1),
        ("/api/mail/v4/incomingdefaults", defaults, 1),
        ("/api/core/v4/labels", labels, 3),
    ] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .up_to_n_times(times)
            .with_priority(1)
            .expect(times)
            .named(format!("the refresh's {at}"))
            .mount(fake.server())
            .await;
    }

    account.catch_up(WAIT).await.expect("caught up");
    assert_eq!(subjects(&account.inbox(10, WAIT).await.expect("the inbox")), ["Missed", "Old"]);
}

/// Proton's counters after a change; how often the SDK asks is its own.
async fn counters_answer(fake: &FakeProton, params: Params) {
    let messages = ResponseTemplate::new(200).set_body_json(GetMessagesCountResponse { counts: params.message_count });
    let conversations = ResponseTemplate::new(200).set_body_json(GetConversationsCountResponse { counts: vec![] });
    for (counters, answer) in [("messages", messages), ("conversations", conversations)] {
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v4/{counters}/count")))
            .respond_with(answer)
            .with_priority(1)
            .mount(fake.server())
            .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn catching_up_applies_a_new_message() {
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    let old = inbox_message("m-old", "Old", "a@example.com", 1_700_000_100, false);
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![old]).await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(subjects(&account.inbox(10, WAIT).await.expect("the inbox")), ["Old"]);

    // A message arrives: Proton's next mail event names it, and the SDK fetches it by its ID.
    let new = inbox_message("m-new", "New", "b@example.com", 1_700_000_200, true);
    mock_event(fake.server(), "mail", "0", created("1", &new, false)).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    fetched_by_id(&fake, &new).await;
    counters_answer(&fake, inbox_of(2, 1)).await;

    account.catch_up(WAIT).await.expect("caught up");
    assert_eq!(subjects(&account.inbox(10, WAIT).await.expect("the inbox")), ["New", "Old"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn reaches_answers_protons_code() {
    let fake = FakeProton::new().await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1"))
        .and(query_param("PageSize", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [] })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(account.reaches("/calendar/v1", &[("PageSize", "1")]).await.expect("an answer"), 1000);
    // A query written into the path is refused before it reaches Proton.
    assert!(account.reaches("/calendar/v1?PageSize=1", &[]).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn catching_up_when_proton_refuses_is_an_error() {
    let fake = FakeProton::new().await;
    let (_core, account) = fake.sign_in().await;
    Mock::given(method("GET"))
        .and(path("/api/core/v6/events/0"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "Refused" })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let result = account.catch_up(WAIT).await;
    let refused = Problem::Refused { code: 2001, message: "Refused".into() };
    assert!(matches!(&result, Err(MailError::Proton(problem)) if *problem == refused), "{result:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn catching_up_with_nothing_new_is_quick() {
    let fake = FakeProton::new().await;
    let (_core, account) = fake.sign_in().await;
    let started = std::time::Instant::now();
    account.catch_up(WAIT).await.expect("caught up");
    // The SDK's own forced poll waits 1.5 s at least.
    assert!(started.elapsed() < Duration::from_millis(1500), "{:?}", started.elapsed());
}

/// A search asks Proton (with the words as its `Keyword`) and lists what it finds.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_lists_what_proton_finds() {
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    let old = inbox_message("m-old", "Old", "a@example.com", 1_700_000_100, false);
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![old]).await;
    let found = inbox_message("m-found", "Your invoice", "b@example.com", 1_700_000_200, true);
    fake.proton.mock_get_messages().given_keyword("invoice").respond_with(vec![found]).await;
    let (_core, account) = fake.sign_in().await;

    let rows = account.search("invoice", 10, WAIT).await.expect("the search");
    assert_eq!(subjects(&rows), ["Your invoice"]);
}

fn fields(to: &str) -> cera_core::drafts::DraftFields {
    let body = cera_core::composer::Document::from_text("A body.");
    cera_core::drafts::DraftFields { to: vec![to.to_owned()], subject: "Hello".to_owned(), body, ..Default::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_saved_and_reads_back() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    fake.proton.mock_get_message(&draft.metadata.id, draft.clone()).await;
    let (_core, account) = fake.sign_in().await;

    let saved = account.save_draft(&fields(OUTSIDE)).await.expect("saved");
    saved.pending.done(WAIT).await.expect("Proton has it");
    let read = account.draft(saved.id).await.expect("the draft");
    // Proton's copy is the one read back: the fake answers with its own body, read into the composer's document.
    assert_eq!(read.body.to_text(), "This is a test body.");
    assert_eq!((read.to, read.subject), (vec![OUTSIDE.to_owned()], "Hello".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_draft_is_sent() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, 0).await;
    fake.proton.mock_get_message(&draft.metadata.id, draft.clone()).await;
    // Sending a draft Proton already has saves it first, as the web app does: one PUT.
    Mock::given(method("PUT"))
        .and(path(format!("/api/mail/v4/messages/{}", draft.metadata.id)))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Code": 1000, "Message": draft})))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let saved = account.save_draft(&fields(OUTSIDE)).await.expect("saved");
    saved.pending.done(WAIT).await.expect("Proton has it");
    let sent = account.send_draft(saved.id, WAIT).await.expect("sent");
    assert_eq!(sent.id, saved.id);
    assert_eq!(package_type(&the_send(&fake, &draft).await, OUTSIDE), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_discarded_draft_is_gone_from_proton_too() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let id = draft.metadata.id.to_string();
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/messages/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"Code": 1000, "Responses": [{"ID": id, "Response": {"Code": 1000}}]}),
        ))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let saved = account.save_draft(&fields(OUTSIDE)).await.expect("saved");
    saved.pending.done(WAIT).await.expect("Proton has it");
    account.discard_draft(saved.id).await.expect("discarded").done(WAIT).await.expect("Proton dropped it");
    let delete = &fake.requests("PUT", "/mail/v4/messages/delete").await[0];
    assert_eq!(delete.body_json::<serde_json::Value>().expect("JSON")["IDs"], json!([id]));
    assert!(account.draft(saved.id).await.is_err(), "the draft is gone here too");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_draft_is_saved_to_proton() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    fake.proton.mock_get_message(&draft.metadata.id, draft.clone()).await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/mail/v4/messages/{}", draft.metadata.id)))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Code": 1000, "Message": draft})))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let saved = account.save_draft(&fields(OUTSIDE)).await.expect("saved");
    saved.pending.done(WAIT).await.expect("Proton has it");
    let changed = cera_core::drafts::DraftFields { subject: "Hello again".to_owned(), ..fields(OUTSIDE) };
    account.update_draft(saved.id, &changed).await.expect("changed").done(WAIT).await.expect("Proton has the change");
    let put = &fake.requests("PUT", &format!("/mail/v4/messages/{}", draft.metadata.id)).await[0];
    assert_eq!(put.body_json::<serde_json::Value>().expect("JSON")["Message"]["Subject"], "Hello again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_to_a_proton_address_that_does_not_exist_says_so() {
    let fake = FakeProton::new().await;
    let missing = "nobody@proton.me";
    let answer = ApiErrorInfo { code: 33102, error: Some("Address missing".to_owned()), details: None };
    fake.proton.core_test_context().mock_get_keys_all_failure(missing, None, answer).await;
    mock_draft_saved(&fake, missing).await;
    let (_core, account) = fake.sign_in().await;

    let result = account.send(missing, "Hello", "A body.", WAIT).await;
    assert!(matches!(&result, Err(MailError::Send(SendFailure::RecipientDoesNotExist(to))) if to == missing), "{result:?}");
}

/// A body opened while the SDK's prefetch of it is still on its way is fetched once: the read waits for the
/// prefetch and finds the body kept (`third_party/patches/0010`).
#[tokio::test(flavor = "multi_thread")]
async fn a_body_opened_while_it_is_prefetched_is_fetched_once() {
    let message = message_body_test_message_simple();
    let slow = ResponseTemplate::new(200)
        .set_body_json(json!({"Code": 1000, "Message": message}))
        .set_delay(Duration::from_millis(500));
    let (fake, result) = reading_when_proton_answers(slow).await;
    assert_eq!(result.expect("the body").body, TEST_MESSAGE_BODY_DECRYPTED);
    let body = format!("/mail/v4/messages/{}", message.metadata.id);
    assert_eq!(fake.requests("GET", &body).await.len(), 1);
}

/// What deserves a notification, from the store (`cera_core::notify`): new unread mail in the inbox, nothing older
/// than when watching began, and no request to Proton for it.
#[tokio::test(flavor = "multi_thread")]
async fn new_unread_mail_in_the_inbox_is_notified_from_the_store() {
    use cera_core::notify::{Change, Notifications, Watch};
    let fake = three_in_the_inbox().await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(10, WAIT).await.expect("the inbox");
    let places = account.places().await.expect("places");
    let inbox = places.system.iter().find(|place| place.kind == cera_core::places::Kind::Inbox).expect("an inbox");
    let watch = Watch { places: [inbox.id].into(), since: 1_700_000_150, ..Watch::default() };

    // The SDK's prefetch of the bodies may still be on its way; the list is what a query of Proton's would ask for.
    let asked = fake.requests("GET", "/mail/v4/messages").await.len();
    let arrivals = account.arrivals(&watch).await.expect("arrivals");
    assert_eq!(fake.requests("GET", "/mail/v4/messages").await.len(), asked, "a request to Proton");
    let mut subjects: Vec<&str> = arrivals.iter().map(|arrival| arrival.subject.as_str()).collect();
    subjects.sort_unstable();
    assert_eq!(subjects, ["Middle", "Newest"]);

    let changes = Notifications::default().update(&arrivals, &watch);
    let newest = arrivals.iter().find(|arrival| arrival.subject == "Newest").expect("the newest");
    let [Change::Post { id, remote, from, subject, .. }] = changes.as_slice() else { panic!("{changes:?}") };
    assert_eq!((*id, from.as_str(), subject.as_str()), (newest.id, "c@example.com", "Newest"));
    assert_eq!(*remote, newest.remote, "Proton's ID, which the notification's ID is made of");
    assert!(!remote.is_empty());
}

/// The notifier follows the store: mail that comes in through Proton's events is posted, and reading it here
/// withdraws it, with nothing asked of Proton for the notifications themselves.
#[tokio::test(flavor = "multi_thread")]
async fn a_notification_follows_mail_in_and_read() {
    use cera_core::actions::Act;
    use cera_core::notify::{Change, Watch};
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    let old = inbox_message("m-old", "Old", "a@example.com", 1_700_000_100, true);
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![old]).await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(10, WAIT).await.expect("the inbox");
    let places = account.places().await.expect("places");
    let inbox = places.system.iter().find(|place| place.kind == cera_core::places::Kind::Inbox).expect("an inbox");
    let watch = Watch { places: [inbox.id].into(), since: 1_700_000_150, ..Watch::default() };
    let mut notifier = account.notifier(watch).await.expect("a notifier");
    assert_eq!(notifier.next().await.expect("a look"), [], "old mail is not news");

    let first = inbox_message("m-first", "First", "b@example.com", 1_700_000_200, true);
    mock_event(fake.server(), "mail", "0", created("1", &first, false)).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    mock_event(fake.server(), "core", "0", quiet_event("1")).await;
    mock_event(fake.server(), "contacts", "0", quiet_event("1")).await;
    fetched_by_id(&fake, &first).await;
    counters_answer(&fake, inbox_of(2, 2)).await;
    account.catch_up(WAIT).await.expect("caught up");

    let posted = tokio::time::timeout(WAIT, async {
        loop {
            let changes = notifier.next().await.expect("a look");
            if !changes.is_empty() {
                return changes;
            }
        }
    })
    .await
    .expect("a notification");
    let [Change::Post { id, remote, from, subject, .. }] = posted.as_slice() else { panic!("{posted:?}") };
    assert_eq!(*remote, first.id.to_string());
    assert_eq!((from.as_str(), subject.as_str()), ("b@example.com", "First"));

    fake.proton.mock_put_messages_read(vec![first.id.clone()], vec![]).await;
    let read = account.act(Act::Read, &[*id]).await.expect("read");
    let withdrawn = tokio::time::timeout(WAIT, async {
        loop {
            let changes = notifier.next().await.expect("a look");
            if !changes.is_empty() {
                return changes;
            }
        }
    })
    .await
    .expect("withdrawn");
    assert_eq!(withdrawn, [Change::Withdraw { id: *id, remote: remote.clone() }]);
    read.done(WAIT).await.expect("Proton has it");
    // The next run takes up after it.
    assert_eq!(account.kept_watch([inbox.id].into()).await.expect("kept").since, 1_700_000_201);
}

/// The notifications an earlier run posted and the system still shows (the Mac's keeps them across runs, 9C) are this
/// run's to take back: one whose message is gone goes at the first look, one still unread in the Inbox stays, and one
/// read since goes at the look after, as this run's own would. Nothing is asked of Proton for it.
#[tokio::test(flavor = "multi_thread")]
async fn an_earlier_runs_notifications_are_withdrawn_once_read_or_gone() {
    use cera_core::actions::Act;
    use cera_core::notify::{Change, Watch};
    let fake = FakeProton::with(inbox_of(2, 2)).await;
    let read_later = inbox_message("m-read-later", "Read later", "a@example.com", 1_700_000_100, true);
    let unread = inbox_message("m-unread", "Unread", "b@example.com", 1_700_000_110, true);
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![unread.clone(), read_later.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let places = account.places().await.expect("places");
    let inbox = places.system.iter().find(|place| place.kind == cera_core::places::Kind::Inbox).expect("an inbox");
    let watch = Watch { places: [inbox.id].into(), since: 1_700_000_150, ..Watch::default() };
    let earlier = [read_later.id.to_string(), unread.id.to_string(), "m-gone".to_owned()].into();
    let before = fake.settled_count().await;
    let mut notifier = account.notifier(watch).await.expect("a notifier").earlier(earlier);
    assert_eq!(notifier.next().await.expect("a look"), [Change::Withdraw { id: 0, remote: "m-gone".into() }], "gone, the rest unread");

    let id = rows.iter().find(|row| row.subject == "Read later").expect("its row").id;
    fake.proton.mock_put_messages_read(vec![read_later.id.clone()], vec![]).await;
    let read = account.act(Act::Read, &[id]).await.expect("read");
    let withdrawn = tokio::time::timeout(WAIT, async {
        loop {
            let changes = notifier.next().await.expect("a look");
            if !changes.is_empty() {
                return changes;
            }
        }
    })
    .await
    .expect("withdrawn");
    assert_eq!(withdrawn, [Change::Withdraw { id: 0, remote: read_later.id.to_string() }]);
    read.done(WAIT).await.expect("Proton has it");
    let asked = fake.requests_after(before).await;
    assert!(asked.iter().all(|request| request.contains("/messages/read")), "only the read itself: {asked:#?}");
}

/// A first run takes up from now, not from every unread message there is; a muted thread stays muted next time.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_run_takes_up_from_now_and_a_mute_is_kept() {
    let fake = three_in_the_inbox().await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(10, WAIT).await.expect("the inbox");
    let thread = 42;
    let began = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a clock").as_secs();
    let watch = account.kept_watch([1].into()).await.expect("kept");
    assert!(watch.since >= began, "{} < {began}", watch.since);
    assert!(watch.muted_threads.is_empty());

    let mut notifier = account.notifier(watch).await.expect("a notifier");
    assert_eq!(notifier.next().await.expect("a look"), [], "nothing from before");
    notifier.mute(thread, true).await.expect("muted");
    let again = account.kept_watch([1].into()).await.expect("kept");
    assert_eq!(again.muted_threads, [thread].into());
    assert!(again.since >= began);
    notifier.mute(thread, false).await.expect("heard again");
    assert!(account.kept_watch([1].into()).await.expect("kept").muted_threads.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_keeps_its_copies_apart() {
    let fake = FakeProton::new().await;
    mock_draft(&fake, OUTSIDE, no_keys()).await;
    // Proton answers for the copies too: the SDK leaves out of a saved draft a recipient it has found not to exist, so
    // an address with no answer is saved or not by whether its check ended before the save.
    for copy in ["seen@example.com", "unseen@example.com"] {
        fake.proton.core_test_context().mock_get_keys_all(copy, no_keys()).await;
    }
    let (_core, account) = fake.sign_in().await;

    let copies = cera_core::drafts::DraftFields {
        cc: vec!["seen@example.com".to_owned()],
        bcc: vec!["unseen@example.com".to_owned()],
        ..fields(OUTSIDE)
    };
    account.save_draft(&copies).await.expect("saved").pending.done(WAIT).await.expect("Proton has it");
    let created = &fake.requests("POST", "/mail/v4/messages").await[0];
    let message = &created.body_json::<serde_json::Value>().expect("JSON")["Message"];
    let addresses = |list: &str| -> Vec<String> {
        message[list].as_array().map_or(vec![], |all| all.iter().map(|one| one["Address"].as_str().unwrap_or("").to_owned()).collect())
    };
    assert_eq!(addresses("ToList"), [OUTSIDE]);
    assert_eq!(addresses("CCList"), ["seen@example.com"]);
    assert_eq!(addresses("BCCList"), ["unseen@example.com"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_attached_to_a_draft_reaches_proton() {
    use mail_api::services::proton::prelude::{
        AttachmentId, ContentDisposition, Disposition as ApiDisposition, MessageAttachmentHeaders,
        NewAttachmentResponse, PostAttachmentResponse,
    };
    let fake = FakeProton::new().await;
    mock_draft(&fake, OUTSIDE, no_keys()).await;
    let uploaded = PostAttachmentResponse {
        attachment: NewAttachmentResponse {
            id: AttachmentId::from("attachment-1".to_owned()),
            file_name: "note.txt".to_owned(),
            file_size: 12,
            disposition: ApiDisposition::Attachment,
            key_packets: mail_crypto_inbox::attachment::KeyPackets::from(""),
            signature: None,
            enc_signature: None,
            headers: MessageAttachmentHeaders {
                content_disposition: ContentDisposition::One("attachment".to_owned()),
                content_id: None,
                content_transfer_encoding: None,
                image_height: None,
                image_width: None,
            },
        },
    };
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("note.txt");
    std::fs::write(&file, "A small note").expect("the file");

    // A composer window holds its draft open, so attaching and listing ask Proton nothing more.
    let draft = account.new_draft().await.expect("a new draft");
    draft.save(&fields(OUTSIDE)).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    draft.attach(&file).await.expect("attached").done(WAIT).await.expect("Proton has the file");
    let files = draft.files().await.expect("the files");
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].name, "note.txt");
    assert_eq!(files[0].state, cera_core::drafts::FileState::Uploaded);
}

/// A picture put in a draft's body is uploaded as Proton's apps upload one (inline, by its content ID), shows from
/// the SDK's copy, and goes when taken out.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_in_a_draft_reaches_proton_and_goes() {
    use mail_api::services::proton::prelude::{
        AttachmentId, ContentDisposition, Disposition as ApiDisposition, MessageAttachmentHeaders,
        NewAttachmentResponse, PostAttachmentResponse,
    };
    const PNG: [u8; 67] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00,
        0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D,
        0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let fake = FakeProton::new().await;
    mock_draft(&fake, OUTSIDE, no_keys()).await;
    let uploaded = PostAttachmentResponse {
        attachment: NewAttachmentResponse {
            id: AttachmentId::from("picture-1".to_owned()),
            file_name: "dot.png".to_owned(),
            file_size: 67,
            disposition: ApiDisposition::Inline,
            key_packets: mail_crypto_inbox::attachment::KeyPackets::from(""),
            signature: None,
            enc_signature: None,
            headers: MessageAttachmentHeaders {
                content_disposition: ContentDisposition::One("inline".to_owned()),
                content_id: None,
                content_transfer_encoding: None,
                image_height: None,
                image_width: None,
            },
        },
    };
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded))
        .expect(1)
        .mount(fake.server())
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/mail/v4/attachments/picture-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("dot.png");
    std::fs::write(&file, PNG).expect("the file");

    let draft = account.new_draft().await.expect("a new draft");
    draft.save(&fields(OUTSIDE)).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let (cid, pending) = draft.attach_picture(&file).await.expect("put in");
    let shown = draft.picture(&format!("cid:{cid}")).await.expect("shown at once");
    assert_eq!((shown.data.as_slice(), shown.mime.as_str()), (PNG.as_slice(), "image/png"));
    pending.done(WAIT).await.expect("Proton has the picture");
    let upload = &fake.requests("POST", "/mail/v4/attachments").await[0];
    let form = String::from_utf8_lossy(&upload.body);
    assert!(form.contains("inline") && form.contains(&cid), "sent inline by its content ID");
    let files = draft.files().await.expect("the files");
    assert!(files.len() == 1 && files[0].inline && files[0].state == cera_core::drafts::FileState::Uploaded, "{files:?}");

    draft.detach_picture(&cid).await.expect("taken out").done(WAIT).await.expect("Proton let it go");
    assert!(draft.files().await.expect("the files").is_empty());
}

/// A new draft begins with the address's signature, as the web app's does, below room to write.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_draft_begins_with_the_signature() {
    let mut params = message_body_test_params();
    params.addresses[0].signature = "<b>Jane</b> at Example".to_owned();
    let fake = FakeProton::with(params).await;
    let (_core, account) = fake.sign_in().await;
    let draft = account.new_draft().await.expect("a draft");
    let body = draft.fields().await.expect("its fields").body.to_text();
    assert_eq!(body, "\n\n\nJane at Example");
}

/// A draft goes from another of the account's addresses, its signature swapped for that address's.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_changes_its_sender_and_signature() {
    let mut params = message_body_test_params();
    params.addresses[0].signature = "Jane at Example".to_owned();
    let mut work = params.addresses[0].clone();
    work.id = "work-address".into();
    work.email = "jane@work.example".to_owned();
    work.display_name = "Jane at Work".to_owned();
    work.signature = "Jane, Head of Engines".to_owned();
    work.order = 1;
    params.addresses.push(work);
    let fake = FakeProton::with(params).await;
    let (_core, account) = fake.sign_in().await;
    let draft = account.new_draft().await.expect("a draft");
    let senders = draft.senders().await.expect("its senders");
    let emails: Vec<&str> = senders.iter().map(|sender| sender.email.as_str()).collect();
    assert_eq!(emails, ["rust_test@proton.ch", "jane@work.example"]);
    assert_eq!(senders[1].name, "Jane at Work");
    assert_eq!(draft.sender().await.expect("its sender"), "rust_test@proton.ch");

    let mut fields = draft.fields().await.expect("its fields");
    fields.subject = "Engines".to_owned();
    // As a composer writes: words above the signature, which stays a block of its own.
    let words = cera_core::composer::Document::from_text("Dear Charles,");
    fields.body.blocks.splice(0..1, words.blocks);
    let body = draft.change_sender("jane@work.example", &fields).await.expect("changed");
    assert_eq!(body.to_text(), "Dear Charles,\n\n\nJane, Head of Engines");
    assert_eq!(draft.sender().await.expect("its sender"), "jane@work.example");
    assert_eq!(draft.fields().await.expect("its fields").subject, "Engines");
}

/// The people a message went to are read from the store with their addresses, each once, and ask Proton nothing: the
/// person popover on a message's head names each recipient's address from them.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_s_recipients_come_from_the_store_by_name_and_address() {
    let mut message = inbox_message("m-people", "Hello", "a@example.com", 1_700_000_100, false);
    let person = |name: &str, address: &str| MessageRecipient { address: address.into(), name: name.to_owned().into(), ..MessageRecipient::default() };
    message.to_list = vec![person("Anna Berg", "anna@example.com"), person("", "bob@example.com")];
    message.cc_list = vec![person("Anna B.", "Anna@Example.com"), person("Cy", "cy@example.com")];
    let fake = FakeProton::with(inbox_of(1, 0)).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message]).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;

    let before = fake.settled_count().await;
    let people = account.message_recipients(id).await.expect("the recipients");
    let named: Vec<(&str, &str)> = people.iter().map(|person| (person.name.as_str(), person.address.as_str())).collect();
    assert_eq!(named, [("Anna Berg", "anna@example.com"), ("", "bob@example.com"), ("Cy", "cy@example.com")]);
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "the store only");
}
