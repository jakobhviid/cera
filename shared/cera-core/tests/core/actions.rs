//! What the person does to messages (`cera_core::actions`) against a fake Proton.


use std::time::Duration;

use cera_core::actions::{Act, NotUndone};
use cera_core::core::OpenAccount;
use cera_core::mail::MailError;
use cera_core::places::Kind;
use cera_core::problem::Problem;
use crate::common::FakeProton;
use crate::views::{inbox_message, inbox_with};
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
pub(crate) async fn one_unread_thread() -> (FakeProton, Conversation) {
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
    let mut pending = account.act_on_threads(Act::MoveTo(trash), inbox, &[threads[0].id]).await.expect("moved");
    let take_back = pending.take_back().expect("a move of a thread can be taken back");
    pending.done(WAIT).await.expect("Proton has it");
    account.undoable(&take_back).await.expect("the thread is in the trash, where the move put it");
    assert_eq!(account.existing(true, &[threads[0].id]).await.expect("the store"), [threads[0].id]);
}

/// Waits until Proton was asked `PUT path` `times` times.
pub(crate) async fn asked(fake: &FakeProton, path: &str, times: usize) {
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

    account.undoable(&take_back).await.expect("the message is still in the archive, where the move put it");
    account.take_back(take_back).await.expect("taken back");
    assert_eq!(place_count(&account, Kind::Inbox).await, 1, "back in the inbox, unread");
    // The SDK takes it back as Archive's label removed and Inbox's added. (Archiving left it unread, so nothing
    // marks it unread again.)
    asked(&fake, "/mail/v4/messages/unlabel", 1).await;
    asked(&fake, "/mail/v4/messages/label", 2).await;
}

/// A move that something else moved on since is not undone: Undo would put the message back in the inbox from the
/// trash (the SDK takes a move back as the labels of the time of the move), and says so in the store, with no request.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_moved_on_since_is_not_undone() {
    let (fake, message) = one_unread().await;
    fake.proton.mock_label_messages(&LabelId::archive(), vec![message.id.clone()]).await;
    fake.proton.mock_label_messages(&LabelId::trash(), vec![message.id.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let id = inbox[0].id;

    let (archive, trash) = (place_id(&account, Kind::Archive).await, place_id(&account, Kind::Trash).await);
    let mut archived = account.act(Act::MoveTo(archive), &[id]).await.expect("archived");
    let archived_back = archived.take_back().expect("a move can be taken back");
    archived.done(WAIT).await.expect("Proton has it");
    account.undoable(&archived_back).await.expect("in the archive still");

    // Moved on to the trash (by the web app, here by a second move): the archive's undo no longer applies.
    let mut trashed = account.act(Act::MoveTo(trash), &[id]).await.expect("trashed");
    let trashed_back = trashed.take_back().expect("a move can be taken back");
    trashed.done(WAIT).await.expect("Proton has it");
    assert_eq!(account.undoable(&archived_back).await, Err(NotUndone::Moved));
    account.undoable(&trashed_back).await.expect("the last move is still where it put the message");
    let before = fake.requests("PUT", "/mail/v4/messages/label").await.len();
    assert_eq!(before, 2, "the two moves, and the check asked nothing");
}

/// A window showing one message (a viewer) says where it went, from the store alone: the folders it is in are read before
/// and after a move, and the words are the core's. A message the store lacks is in none, and no read asked Proton.
#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_says_where_its_message_went_from_the_store() {
    let (fake, message) = one_unread().await;
    fake.proton.mock_label_messages(&LabelId::archive(), vec![message.id.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let id = inbox[0].id;

    let before = account.kept_in(false, id).await.expect("a read of the store").expect("the store has the message");
    assert_eq!(before.iter().map(|kept| kept.kind).collect::<Vec<_>>(), [Kind::Inbox], "All Mail is not a folder to say");
    assert_eq!(cera_core::actions::moved_words(false, &before, &before), None, "where it was: nothing to say");

    let archive = place_id(&account, Kind::Archive).await;
    let archived = account.act(Act::MoveTo(archive), &[id]).await.expect("archived");
    archived.done(WAIT).await.expect("Proton has it");
    let requests = fake.requests("PUT", "/mail/v4/messages/label").await.len();
    let after = account.kept_in(false, id).await.expect("a read of the store").expect("still held");
    assert_eq!(cera_core::actions::moved_words(false, &before, &after).as_deref(), Some("This message is now in Archive."));
    assert_eq!(account.kept_in(false, 987_654).await.expect("a read of the store"), None, "the store lacks it");
    assert_eq!(fake.requests("PUT", "/mail/v4/messages/label").await.len(), requests, "the reads asked nothing");
}

/// Which of some rows the store still has, for an undo of a mark: a row it lacks is not among them.
#[tokio::test(flavor = "multi_thread")]
async fn the_rows_the_store_still_has_are_told() {
    let (fake, _message) = one_unread().await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    assert_eq!(account.existing(false, &[inbox[0].id, 987_654]).await.expect("the store"), [inbox[0].id]);
    assert!(account.existing(false, &[]).await.expect("nothing asked").is_empty());
    assert!(account.existing(true, &[987_654]).await.expect("the store").is_empty());
}

/// Three unread messages in the inbox, each in a thread of its own, and one already read.
async fn several_unread() -> (FakeProton, Vec<MessageMetadata>) {
    let messages: Vec<MessageMetadata> = [("m-3", false), ("m-2", true), ("m-1", true), ("m-0", true)]
        .into_iter()
        .enumerate()
        .map(|(at, (id, unread))| inbox_message(id, id, 1_700_000_400 - at as u64 * 100, unread))
        .collect();
    (inbox_with(messages.clone()).await, messages)
}

/// Mark All as Read reads every unread message in a place with one request to Proton, however many there are (the SDK
/// reads a conversation to a request, a message 150 to one), and Undo marks the same ones unread again.
#[tokio::test(flavor = "multi_thread")]
async fn a_whole_place_is_read_in_one_request_and_unread_again() {
    let (fake, messages) = several_unread().await;
    let unread: Vec<_> = messages.iter().filter(|message| message.unread).map(|message| message.id.clone()).collect();
    fake.proton.mock_put_messages_read(unread.clone(), vec![]).await;
    fake.proton.mock_put_messages_unread(unread.clone(), vec![]).await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(10, WAIT).await.expect("the inbox");
    let inbox = place_id(&account, Kind::Inbox).await;

    let found = account.unread_in(inbox).await.expect("the store");
    assert_eq!((found.messages.len(), found.conversations), (3, 3));
    assert_eq!(account.messages_in(inbox).await.expect("the counter"), 4, "the counter has all of them");
    let before = fake.server().received_requests().await.expect("recorded").len();

    let (read, pending) = account.mark_place_read(inbox).await.expect("read");
    assert_eq!(read, found);
    assert_eq!(place_count(&account, Kind::Inbox).await, 0, "the store has it before Proton answers");
    pending.done(WAIT).await.expect("Proton has it");
    assert_eq!(fake.requests("PUT", "/mail/v4/messages/read").await.len(), 1, "three messages, one request");
    assert_eq!(fake.requests("PUT", "/mail/v4/conversations/read").await.len(), 0, "no request to a conversation");
    // The SDK's own prefetch of the newest unread message's body may run meanwhile; nothing else is written.
    let after: Vec<String> = fake.server().received_requests().await.expect("recorded")[before..]
        .iter()
        .filter(|request| request.method.as_str() != "GET")
        .map(|request| format!("{} {}", request.method, request.url.path()))
        .collect();
    assert_eq!(after, ["PUT /api/mail/v4/messages/read"], "nothing else asked");
    assert_eq!(account.unread_in(inbox).await.expect("the store"), Default::default(), "nothing left to read");

    // Nothing unread: nothing asked, and the change is done at once.
    let (none, pending) = account.mark_place_read(inbox).await.expect("nothing to read");
    assert!(none.messages.is_empty());
    pending.done(WAIT).await.expect("done");
    assert_eq!(fake.requests("PUT", "/mail/v4/messages/read").await.len(), 1);

    account.act(Act::Unread, &read.messages).await.expect("unread").done(WAIT).await.expect("Proton has it");
    assert_eq!(place_count(&account, Kind::Inbox).await, 3, "Undo marks the same three unread");
    assert_eq!(fake.requests("PUT", "/mail/v4/messages/unread").await.len(), 1);
}

/// Empty Trash is one request, however much is in it, and the store is empty before Proton answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_is_emptied_with_one_request() {
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::trash(), total: 2, unread: 0 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let messages: Vec<MessageMetadata> = [("t-1", 1_700_000_200), ("t-0", 1_700_000_100)]
        .into_iter()
        .map(|(id, time)| {
            let mut message = inbox_message(id, id, time, false);
            message.label_ids = vec![LabelId::trash(), LabelId::all_mail()];
            message
        })
        .collect();
    fake.proton.mock_get_messages().given_label_id(&LabelId::trash()).respond_with(messages).await;
    fake.proton.mock_empty_label(LabelId::trash()).await;
    let (_core, account) = fake.sign_in().await;
    let trash = place_id(&account, Kind::Trash).await;
    assert_eq!(account.messages(trash, 10, WAIT).await.expect("the trash").len(), 2);
    assert_eq!(account.messages_in(trash).await.expect("the counter"), 2);

    let pending = account.empty_place(trash).await.expect("emptied");
    assert_eq!(account.messages_in(trash).await.expect("the counter"), 0, "the store is empty at once");
    pending.done(WAIT).await.expect("Proton has it");
    assert_eq!(fake.requests("DELETE", "/mail/v4/messages/empty").await.len(), 1);
}
