//! Sender pictures (`cera_core::senders`) against a fake Proton: which picture a row gets, what Proton is asked for
//! it, and what is kept so it is not asked again.


use std::time::Duration;

use cera_core::mail::MessageRow;
use cera_core::senders::Source;
use crate::common::FakeProton;
use mail_api::services::proton::common::{ConversationId, MessageId};
use mail_api::services::proton::response_data::{MessageCount, MessageFlags, MessageMetadata, MessageRecipient, MessageSender};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::LabelId;
use mail_api::services::proton::prelude::RunningTasks;
use mail_api::services::proton::responses::GetMessagesResponse;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture, but it starts as one";
const LOGO: &[u8] = b"\x89PNG\r\n\x1a\nProton's logo";

/// A message in the inbox from `from`, with `flags`.
pub(crate) fn inbox_message(id: &str, from: &str, time: u64, flags: MessageFlags) -> MessageMetadata {
    let mut message = message_body_test_message_simple().metadata;
    message.id = MessageId::from(id.to_owned());
    message.conversation_id = ConversationId::from(format!("conversation-{id}"));
    message.subject = format!("From {from}");
    message.sender =
        MessageSender { address: from.into(), name: from.into(), display_sender_image: true, ..MessageSender::default() };
    message.unread = false;
    message.time = time;
    message.flags = flags;
    message.label_ids = vec![LabelId::inbox()];
    message
}

pub(crate) fn checked() -> MessageFlags {
    MessageFlags::RECEIVED | MessageFlags::DMARC_PASS
}

pub(crate) async fn inbox_with(messages: Vec<MessageMetadata>) -> FakeProton {
    let total = messages.len() as u64;
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total, unread: 0 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake
}

fn row_from<'a>(rows: &'a [MessageRow], from: &str) -> &'a MessageRow {
    rows.iter().find(|row| row.from == from).expect("the row")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_sender_gets_initials_and_nothing_is_asked() {
    let fake = inbox_with(vec![inbox_message("m-1", "news@shop.dk", 1_700_000_100, MessageFlags::RECEIVED)]).await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");

    let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("the message is kept");
    assert_eq!(picture, cera_core::senders::SenderPicture::INITIALS);
    assert!(fake.requests("GET", "/core/v4/images/logo").await.is_empty());
    assert!(fake.requests("GET", "/core/v4/images").await.is_empty());
}

/// A domain the person wrote to is known: it shows its website icon, through Proton's proxy, kept so neither the
/// icon nor the person's history is asked for again.
#[tokio::test(flavor = "multi_thread")]
async fn a_known_domain_shows_its_website_icon_once_fetched() {
    let fake = inbox_with(vec![inbox_message("m-1", "news@mail.shop.dk", 1_700_000_100, checked())]).await;
    fake.proton.mock_get_images_logo("news@mail.shop.dk", Vec::new()).await;
    let mut wrote = inbox_message("m-sent", "me@example.com", 1_600_000_000, MessageFlags::SENT);
    wrote.label_ids = vec![LabelId::all_sent()];
    wrote.to_list = vec![MessageRecipient { address: "orders@shop.dk".into(), ..MessageRecipient::default() }];
    let answer = GetMessagesResponse { messages: vec![wrote], tasks_running: RunningTasks::none(), stale: false, total: 1 };
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("LabelID[0]", LabelId::all_sent().to_string()))
        .and(query_param("To", "shop.dk"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .expect(1)
        .mount(fake.server())
        .await;
    fake.proton.mock_proxy_img("https://shop.dk/apple-touch-icon.png", PNG.to_vec(), "image/png").await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");

    for _ in 0..2 {
        let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("the message is kept");
        assert_eq!(picture.source, Source::Site);
        assert_eq!(picture.image.as_deref(), Some(PNG));
        assert!(!picture.verified());
    }
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), 1, "the icon is kept");
}

/// Proton's logo is the verified picture, and a domain passing itself off as that sender's is told, with no picture.
#[tokio::test(flavor = "multi_thread")]
async fn a_lookalike_of_a_verified_sender_is_told() {
    let fake = inbox_with(vec![
        // Newest first, as Proton answers.
        inbox_message("m-2", "service@paypa1.com", 1_700_000_200, checked()),
        inbox_message("m-1", "service@paypal.com", 1_700_000_100, checked()),
    ])
    .await;
    fake.proton.mock_get_images_logo("service@paypal.com", LOGO.to_vec()).await;
    fake.proton.mock_get_images_logo("service@paypa1.com", Vec::new()).await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");

    let real = account.sender_picture(row_from(&rows, "service@paypal.com"), false).await.expect("a picture").expect("the message is kept");
    assert_eq!(real.source, Source::Certified);
    assert_eq!(real.image.as_deref(), Some(LOGO));
    assert!(real.verified());

    let fake_one = account.sender_picture(row_from(&rows, "service@paypa1.com"), false).await.expect("a picture").expect("the message is kept");
    assert_eq!(fake_one.source, Source::Initials);
    assert_eq!(fake_one.image, None);
    assert_eq!(fake_one.lookalike.map(|found| found.like).as_deref(), Some("paypal.com"));
    assert!(fake.requests("GET", "/core/v4/images").await.is_empty(), "no website icon for an unknown domain");
}

/// A lookalike whose domain had no check (no DMARC record, as many a fresh lookalike domain has) gets the warning
/// too, from what is kept alone: nothing is asked of Proton for it.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_lookalike_is_told_with_nothing_asked() {
    let fake = inbox_with(vec![
        inbox_message("m-2", "service@paypa1.com", 1_700_000_200, MessageFlags::RECEIVED),
        inbox_message("m-1", "service@paypal.com", 1_700_000_100, checked()),
    ])
    .await;
    fake.proton.mock_get_images_logo("service@paypal.com", LOGO.to_vec()).await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let real = account.sender_picture(row_from(&rows, "service@paypal.com"), false).await.expect("a picture").expect("the message is kept");
    assert!(real.verified());

    let before = fake.settled_count().await;
    let fake_one = account.sender_picture(row_from(&rows, "service@paypa1.com"), false).await.expect("a picture").expect("the message is kept");
    assert_eq!(fake_one.source, Source::Initials);
    let found = fake_one.lookalike.expect("a lookalike");
    assert_eq!(found.like, "paypal.com");
    assert_eq!(found.how, cera_core::senders::Likeness::Letters);
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "nothing asked for an unchecked sender");
}

/// Show Sender Images turned off at Proton takes Proton's logo away at once, though its answer was kept, and asks
/// for it no more; turned on again, the kept logo shows with nothing asked.
#[tokio::test(flavor = "multi_thread")]
async fn sender_images_turned_off_hide_a_logo_kept() {
    use cera_core::settings::ProtonSetting;
    use mail_common::test_utils::message_body::message_body_test_mail_settings;
    let fake = inbox_with(vec![inbox_message("m-1", "service@paypal.com", 1_700_000_100, checked())]).await;
    fake.proton.mock_get_images_logo("service@paypal.com", LOGO.to_vec()).await;
    for hide in [true, false] {
        let settings = mail_api::services::proton::response_data::MailSettings { hide_sender_images: hide, ..message_body_test_mail_settings() };
        Mock::given(method("PUT"))
            .and(path("/api/mail/v4/settings/hide-sender-images"))
            .and(wiremock::matchers::body_json(serde_json::json!({ "HideSenderImages": u8::from(hide) })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000, "MailSettings": settings })))
            .expect(1)
            .mount(fake.server())
            .await;
    }
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let source = async || account.sender_picture(&rows[0], false).await.expect("a picture").expect("the message is kept").source;

    assert_eq!(source().await, Source::Certified);
    account.set_proton(ProtonSetting::SenderImages(false)).await.expect("turned off");
    assert_eq!(source().await, Source::Initials);
    account.set_proton(ProtonSetting::SenderImages(true)).await.expect("turned on");
    assert_eq!(source().await, Source::Certified);
    assert_eq!(fake.requests("GET", "/core/v4/images/logo").await.len(), 1, "the logo asked once");
}
