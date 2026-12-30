//! Finding mail (`cera_core::finding`) against a fake Proton: the search field's questions to Proton, one page each
//! and nothing kept; a search in one place; a question Proton never answers; a suggestion asked while results are
//! listed; and what the suggestions find on this computer.

use std::time::Duration;

use cera_core::core::OpenAccount;
use cera_core::finding::{self, Found, Gathered, Pick, Query, Scope, Sources, Token};
use cera_core::mail::{MailError, MessageRow};
use cera_core::places::Kind;
use cera_core::views::live::PlaceView;
use jiff::Zoned;
use mail_api::services::proton::common::{ConversationId, MessageId};
use mail_api::services::proton::response_data::{MessageCount, MessageMetadata, MessageSender, ViewMode};
use mail_api::services::proton::responses::{GetMessagesResponse, RunningTasks};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_mail_settings, message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::LabelId;
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;

const WAIT: Duration = Duration::from_secs(10);

fn message(id: &str, subject: &str, from: &str, time: u64) -> MessageMetadata {
    let mut message = message_body_test_message_simple().metadata;
    message.id = MessageId::from(id.to_owned());
    message.conversation_id = ConversationId::from(format!("conversation-{id}"));
    message.subject = subject.to_owned();
    message.sender = MessageSender { address: from.into(), name: "Anna Berg".into(), ..MessageSender::default() };
    message.time = time;
    message.unread = false;
    message.num_attachments = 1;
    message.label_ids = vec![LabelId::inbox()];
    message
}

async fn fake() -> FakeProton {
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }],
        ..message_body_test_params()
    };
    FakeProton::with(params).await
}

/// The searches Proton was asked for: each request for messages with a `Keyword` or a `From`.
async fn searches(fake: &FakeProton) -> Vec<String> {
    fake.requests("GET", "/mail/v4/messages")
        .await
        .into_iter()
        .filter(|request| request.url.query_pairs().any(|(name, _)| name == "Keyword" || name == "From"))
        .map(|request| request.url.query().unwrap_or_default().to_owned())
        .collect()
}

/// Proton's answer to a request for messages with each of `asked` among its parameters.
async fn answer(fake: &FakeProton, asked: &[(&str, &str)], messages: Vec<MessageMetadata>) {
    let mut mock = Mock::given(method("GET")).and(path("/api/mail/v4/messages"));
    for (name, value) in asked {
        mock = mock.and(query_param(*name, *value));
    }
    let body = GetMessagesResponse { total: messages.len() as u64, messages, tasks_running: RunningTasks::none(), stale: false };
    mock.respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(fake.server()).await;
}

async fn inbox_id(account: &OpenAccount) -> u64 {
    let places = account.places().await.expect("places");
    places.system.iter().find(|place| place.kind == Kind::Inbox).expect("an inbox").id
}

fn subjects(rows: &[MessageRow]) -> Vec<&str> {
    rows.iter().map(|row| row.subject.as_str()).collect()
}

/// Takes the view's changes until its rows are `wanted`.
async fn shows(view: &mut PlaceView, wanted: &[&str]) {
    tokio::time::timeout(WAIT, async {
        while subjects(&view.rows()) != wanted {
            view.next_change().await.expect("a change");
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the rows {:?} in time, not {:?}", wanted, subjects(&view.rows())));
}

/// A pause in typing asks Proton once, with the words and the tokens as Proton's own fields, for one page; what it
/// finds is shown, not kept; Enter on it fetches that one message into the store.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_asks_proton_once_with_its_tokens_and_keeps_nothing() {
    let fake = fake().await;
    let found = message("m-found", "Budget for 2027", "anna@example.org", 1_700_000_200);
    let page = finding::PROTON_PAGE.to_string();
    let asked = [("Keyword", "budget"), ("From", "anna@example.org"), ("Attachments", "1"), ("PageSize", page.as_str())];
    answer(&fake, &asked, vec![found.clone()]).await;
    let (_core, account) = fake.sign_in().await;

    let query = Query {
        words: "budget".into(),
        tokens: vec![Token::From { name: "Anna Berg".into(), address: "anna@example.org".into() }, Token::Attachments],
    };
    let rows = account.ask_proton(&query, None, finding::PROTON_PAGE, WAIT, &Zoned::now()).await.expect("Proton's matches");
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].row.subject.as_str(), rows[0].row.id, rows[0].remote.as_deref()), ("Budget for 2027", 0, Some("m-found")));
    assert_eq!(searches(&fake).await.len(), 1, "one request");
    assert!(account.gather(None).await.expect("gathered").messages.is_empty(), "nothing kept");

    // Enter on it: the one message fetched by its ID, and opened from the store.
    answer(&fake, &[("ID[0]", "m-found")], vec![found]).await;
    let opened = account.found_message("m-found").await.expect("the message");
    assert_eq!(opened.subject, "Budget for 2027");
    assert_ne!(opened.id, 0, "in the store now");
    assert_eq!(account.found_message("m-found").await.expect("again").id, opened.id, "found again without a request");
}

/// A question Proton does not answer in time is given up with a timeout, so the field can say so.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_that_never_answers_is_given_up() {
    let fake = fake().await;
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("Keyword", "slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "Code": 1000, "Messages": [], "Total": 0 }))
                .set_delay(Duration::from_secs(30)),
        )
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let wait = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let result = account.ask_proton(&Query::new("slow"), None, finding::PROTON_PAGE, wait, &Zoned::now()).await;
    assert!(matches!(result, Err(MailError::Timeout(_))), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
}

/// The scope: a search in one place asks Proton for that place alone, both the list Return shows and the
/// suggestions' question.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_in_one_place_asks_for_that_place() {
    let fake = fake().await;
    let found = message("m-found", "Budget", "anna@example.org", 1_700_000_200);
    fake.proton
        .mock_get_messages()
        .given_keyword("budget")
        .given_label_id(&LabelId::inbox())
        .respond_with(vec![found])
        .await;
    let (_core, account) = fake.sign_in().await;
    let inbox = inbox_id(&account).await;
    let query = Query::new("budget");

    let mut view = account.open_search(&query, Some(inbox), 10, &Zoned::now()).await.expect("the search");
    shows(&mut view, &["Budget"]).await;
    let rows = account.ask_proton(&query, Some(inbox), finding::PROTON_PAGE, WAIT, &Zoned::now()).await.expect("asked");
    assert_eq!(rows.iter().map(|found| found.row.subject.as_str()).collect::<Vec<_>>(), ["Budget"]);
    let asked = searches(&fake).await;
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().all(|query| query.contains(&format!("LabelID%5B0%5D={}", LabelId::inbox()))), "{asked:?}");
}

/// The SDK keeps one search per account, cleared by the next: the suggestions ask Proton apart, so a question asked
/// while results are listed leaves the list as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_suggestion_asked_while_results_are_listed_leaves_the_list_as_it_is() {
    let fake = fake().await;
    fake.proton
        .mock_get_messages()
        .given_keyword("budget")
        .respond_with(vec![message("m-budget", "Budget", "anna@example.org", 1_700_000_200)])
        .await;
    fake.proton
        .mock_get_messages()
        .given_keyword("lunch")
        .respond_with(vec![message("m-lunch", "Lunch", "bo@example.org", 1_700_000_300)])
        .await;
    let (_core, account) = fake.sign_in().await;
    let mut view = account.open_search(&Query::new("budget"), None, 10, &Zoned::now()).await.expect("the search");
    shows(&mut view, &["Budget"]).await;

    let lunch = account.ask_proton(&Query::new("lunch"), None, finding::PROTON_PAGE, WAIT, &Zoned::now()).await.expect("asked");
    assert_eq!(lunch.len(), 1);
    // Whatever the view hears for a while, it still lists the search it was opened for.
    let _ = tokio::time::timeout(Duration::from_millis(500), async {
        loop {
            view.next_change().await.expect("a change");
        }
    })
    .await;
    assert_eq!(subjects(&view.rows()), ["Budget"]);
}

/// What the suggestions find on this computer: the messages a list brought into the store, their senders as people,
/// and the rows the field shows for them, with no request.
#[tokio::test(flavor = "multi_thread")]
async fn the_suggestions_find_mail_already_on_this_computer() {
    let fake = fake().await;
    fake.proton
        .mock_get_messages()
        .given_label_id(&LabelId::inbox())
        .respond_with(vec![message("m-one", "Budget for 2027", "anna@example.org", 1_700_000_200)])
        .await;
    let (_core, account) = fake.sign_in().await;
    let inbox = inbox_id(&account).await;
    let mut view = account.open_place(inbox, 10).await.expect("the inbox");
    shows(&mut view, &["Budget for 2027"]).await;
    // The SDK lists a small label's next page in the background once the first is in (`sync_next_page`, and the body's
    // prefetch after it): the row shows after the first, so both are waited for, or the second page would come after
    // the count and be taken for a request the suggestions made (a gate, 2026-12-29).
    let started = std::time::Instant::now();
    while fake.requests("GET", "/mail/v4/messages").await.len() < 2 {
        assert!(started.elapsed() < WAIT, "the SDK never listed the label's next page");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    fake.waits_for("the body's prefetch", crate::files::body_fetched).await;
    fake.settled_count().await;
    let before = fake.requests("GET", "/mail/v4/messages").await.len();

    let gathered: Gathered = account.gather(Some(inbox)).await.expect("gathered");
    assert_eq!(gathered.messages.iter().map(|found: &Found| found.remote.as_deref()).collect::<Vec<_>>(), [Some("m-one")]);
    assert!(gathered.people.iter().any(|(name, address)| name == "Anna Berg" && address == "anna@example.org"));
    let accounts = [(account.user_id.clone(), "Jane".to_owned())];
    let scope = Scope::Place { key: "inbox".into(), title: "Inbox".into() };
    let sources = Sources { gathered: std::slice::from_ref(&gathered), accounts: &accounts, places: &[], scope: &scope, names: &std::sync::Arc::default() };
    let suggested = finding::suggestions(&Query::new("anna"), &sources, &Zoned::now());
    let titles: Vec<&str> = suggested.rows.iter().map(|(row, _)| row.title.as_str()).collect();
    assert_eq!(titles, ["Search Mail for “anna”", "From: Anna Berg", "To: Anna Berg", "Subject: anna", "Budget for 2027"]);
    assert!(matches!(&suggested.rows[4].1, Pick::Message { account: 0, row } if row.id != 0));
    assert_eq!(fake.requests("GET", "/mail/v4/messages").await.len(), before, "from the store alone");
}

/// A message found opens in its conversation (DESIGN.md, "Search"): the store tells which, with no request, for a
/// message Proton found and the store fetched, and for none the store has not got.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_found_knows_its_conversation_from_the_store() {
    let mut settings = message_body_test_mail_settings();
    settings.view_mode = ViewMode::Conversations;
    let fake = FakeProton::with(Params { mail_settings: Some(settings), ..message_body_test_params() }).await;
    let found = message("m-found", "Budget for 2027", "anna@example.org", 1_700_000_200);
    answer(&fake, &[("ID[0]", "m-found")], vec![found]).await;
    let (_core, account) = fake.sign_in().await;
    let opened = account.found_message("m-found").await.expect("the message");
    let before = fake.requests("GET", "/mail/v4/messages").await.len();
    let conversation = account.conversation_of(opened.id).await.expect("read");
    assert!(conversation.is_some(), "the fetched message belongs to a conversation of the store");
    assert_eq!(account.conversation_of(opened.id + 1000).await.expect("read"), None, "a message the store lacks opens alone");
    assert_eq!(fake.requests("GET", "/mail/v4/messages").await.len(), before, "a read of the store");
}

/// The list Return shows asks Proton with To and Subject as its own fields too, through the SDK's search (patch 0019),
/// and a page of fewer than a page is the last: one request.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_asks_proton_with_to_and_subject() {
    let fake = fake().await;
    let found = message("m-found", "Budget for 2027", "anna@example.org", 1_700_000_200);
    answer(&fake, &[("To", "bo@example.org"), ("Subject", "budget"), ("Keyword", "plan")], vec![found]).await;
    let (_core, account) = fake.sign_in().await;
    let query = Query {
        words: "plan".into(),
        tokens: vec![Token::To { name: "Bo".into(), address: "bo@example.org".into() }, Token::Subject("budget".into())],
    };
    let mut view = account.open_search(&query, None, 10, &Zoned::now()).await.expect("the search");
    shows(&mut view, &["Budget for 2027"]).await;
    let asked = fake.requests("GET", "/mail/v4/messages").await;
    assert!(asked.iter().any(|request| request.url.query_pairs().any(|(name, value)| name == "To" && value == "bo@example.org")));
}
