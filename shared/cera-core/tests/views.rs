//! Lists kept open (`cera_core::views::live`) against a fake Proton: a place's rows, then their changes as the store
//! moves, and the merged list over two accounts.

mod common;

use std::time::Duration;

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::places::Kind;
use cera_core::views::live::{MergedView, PlaceView};
use common::FakeProton;
use mail_api::services::proton::common::{ConversationId, MessageId};
use mail_api::services::proton::response_data::{MessageCount, MessageMetadata, MessageSender};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::LabelId;

const WAIT: Duration = Duration::from_secs(10);

fn inbox_message(id: &str, subject: &str, time: u64, unread: bool) -> MessageMetadata {
    let mut message = message_body_test_message_simple().metadata;
    message.id = MessageId::from(id.to_owned());
    message.conversation_id = ConversationId::from(format!("conversation-{id}"));
    message.subject = subject.to_owned();
    message.sender = MessageSender { address: "a@example.com".into(), name: "A".into(), ..MessageSender::default() };
    message.time = time;
    message.unread = unread;
    message.label_ids = vec![LabelId::inbox()];
    message
}

/// An account whose inbox holds `messages`, which Proton lists in that order: newest first, as it does (the SDK takes
/// a page's last message as where the next page starts).
async fn inbox_with(messages: Vec<MessageMetadata>) -> FakeProton {
    let total = messages.len() as u64;
    let unread = messages.iter().filter(|message| message.unread).count() as u64;
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total, unread }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake
}

async fn inbox_view(account: &OpenAccount) -> PlaceView {
    let places = account.places().await.expect("places");
    let inbox = places.system.iter().find(|place| place.kind == Kind::Inbox).expect("an inbox").id;
    account.open_place(inbox, 10).await.expect("the inbox open")
}

fn subjects(rows: &[MessageRow]) -> Vec<String> {
    rows.iter().map(|row| row.subject.clone()).collect()
}

/// Takes changes until the view shows `count` rows, asking for more while it has fewer, as a list not yet full does.
async fn settled(view: &mut PlaceView, count: usize) {
    tokio::time::timeout(WAIT, async {
        while view.rows().len() < count {
            view.next_change().await.expect("a change");
            if view.rows().len() < count {
                view.load_more().await.expect("more");
            }
        }
    })
    .await
    .expect("the rows in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_shows_its_rows_then_their_changes() {
    let fake = inbox_with(vec![
        inbox_message("m-new", "New", 1_700_000_300, true),
        inbox_message("m-old", "Old", 1_700_000_100, true),
    ])
    .await;
    let new_id = MessageId::from("m-new".to_owned());
    fake.proton.mock_put_messages_read(vec![new_id], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let mut view = inbox_view(&account).await;
    settled(&mut view, 2).await;
    assert_eq!(subjects(&view.rows()), ["New", "Old"]);

    let pending = account.act(Act::Read, &[view.rows()[0].id]).await.expect("read");
    let change = tokio::time::timeout(WAIT, view.next_change()).await.expect("in time").expect("a change");
    assert_eq!(change.changed, [0], "{change:?}");
    assert!(change.removed.is_empty() && change.inserted.is_empty(), "{change:?}");
    assert!(!view.rows()[0].unread);
    pending.done(WAIT).await.expect("Proton has it");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_merge_newest_first() {
    let jane = inbox_with(vec![
        inbox_message("j-3", "Jane new", 1_700_000_300, false),
        inbox_message("j-1", "Jane old", 1_700_000_100, false),
    ])
    .await;
    let john = inbox_with(vec![inbox_message("o-2", "John between", 1_700_000_200, false)]).await;
    let (_jane_core, jane_account) = jane.sign_in().await;
    let (_john_core, john_account) = john.sign_in().await;
    let mut merged = MergedView::new(vec![inbox_view(&jane_account).await, inbox_view(&john_account).await]);

    tokio::time::timeout(WAIT, async {
        while merged.rows().len() < 3 {
            merged.next_change().await.expect("a change");
            if merged.rows().len() < 3 {
                merged.load_more().await.expect("more");
            }
        }
    })
    .await
    .expect("the rows in time");
    let rows = merged.rows();
    let order: Vec<(usize, &str)> = rows.iter().map(|(account, row)| (*account, row.subject.as_str())).collect();
    assert_eq!(order, [(0, "Jane new"), (1, "John between"), (0, "Jane old")]);
}

/// When a page brings nothing though the SDK says there is more (here Proton's pages disagree with its count), the
/// view stops asking rather than asking Proton again and again for a list that is not full.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_brings_nothing_stops_the_asking() {
    // Oldest last but one: the SDK's cursor lands on the newest, and the older message never comes.
    let fake = inbox_with(vec![
        inbox_message("m-old", "Old", 1_700_000_100, false),
        inbox_message("m-new", "New", 1_700_000_300, false),
    ])
    .await;
    let (_core, account) = fake.sign_in().await;
    let mut view = inbox_view(&account).await;
    let mut asks = 0;
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            view.next_change().await.expect("a change");
            if view.load_more().await.expect("more") {
                asks += 1;
            }
        }
    })
    .await;
    assert!(asks <= 1, "asked {asks} times");
    let pages = fake.requests("GET", "/mail/v4/messages").await.len();
    // The first page, and the SDK's own few tries within the one ask.
    assert!(pages <= 6, "Proton was asked for {pages} pages");
}
