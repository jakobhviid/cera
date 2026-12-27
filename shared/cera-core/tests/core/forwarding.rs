//! Forward as Attachment (`cera_core::forwarding`) against a fake Proton: the message as an `.eml` of its own
//! headers, body and files; a new message with it attached and nothing quoted, which asks Proton nothing until it is
//! saved, and then uploads the file as a message (`message/rfc822`) (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use cera_core::drafts::FileState;
use mail_common::test_utils::message_body::{TEST_MESSAGE_BODY_DECRYPTED, message_body_test_message_simple};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::attachments::uploaded;
use crate::extras::mock_saved_again;
use crate::mail::{OUTSIDE, WAIT, mock_draft, no_keys, one_in_the_inbox};

/// The inbox's message, under an ID of its own (the fake's drafts answer with the simple message's).
fn the_message() -> mail_api::services::proton::response_data::Message {
    let mut message = message_body_test_message_simple();
    message.metadata.id = "forwarded-1".into();
    message.metadata.subject = "Budget for 2027".to_owned();
    message
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_as_an_eml_is_its_headers_body_and_files() {
    let message = the_message();
    let fake = one_in_the_inbox(&message).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let (name, subject, eml) = account.message_as_eml(inbox[0].id).await.expect("an eml");
    assert_eq!(name, "Budget for 2027.eml");
    assert_eq!(subject, "Budget for 2027");
    let eml = String::from_utf8(eml).expect("text");
    assert!(eml.contains("MIME-Version: 1.0\r\n"), "{eml}");
    assert!(eml.contains("Content-Type: multipart/mixed"), "{eml}");
    assert!(eml.contains("Subject: Budget for 2027\r\n") || eml.lines().any(|line| line.starts_with("Subject:")), "{eml}");
    assert!(eml.lines().any(|line| line.starts_with("From:")), "{eml}");
    // The body as sent, in its own part.
    let parsed = mail_parser::MessageParser::default().parse(eml.as_bytes()).expect("a message");
    assert_eq!(parsed.body_html(0).as_deref(), Some(TEST_MESSAGE_BODY_DECRYPTED));
}

/// The new message begins with "Fw:" and the `.eml`, no quote, and waits for its first save; saved, the file goes
/// to Proton as a message.
#[tokio::test(flavor = "multi_thread")]
async fn a_forward_as_attachment_waits_for_its_save_and_goes_as_a_message() {
    let message = the_message();
    let fake = one_in_the_inbox(&message).await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_saved_again(&fake, &saved).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded("Budget for 2027.eml", 900)))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let draft = account.forward_as_attachment(inbox[0].id).await.expect("a forward");
    let mut fields = draft.fields().await.expect("its fields");
    assert_eq!(fields.subject, "Fw: Budget for 2027");
    assert!(!fields.body.to_text().contains("This is a test body."), "nothing quoted: {}", fields.body.to_text());
    let files = draft.files().await.expect("its files");
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!((files[0].name.as_str(), files[0].mime.as_str()), ("Budget for 2027.eml", "message/rfc822"));
    assert_eq!(files[0].state, FileState::Waiting);
    assert!(files[0].until_saved && !files[0].on_its_way(), "it waits for the first save and holds no send");
    assert!(!draft.at_proton());
    assert!(fake.requests("POST", "/mail/v4/attachments").await.is_empty(), "nothing asked of Proton before a save");

    fields.to = vec![OUTSIDE.to_owned()];
    draft.save(&fields).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let started = tokio::time::Instant::now();
    while draft.files().await.expect("the files").iter().any(|file| file.state != FileState::Uploaded) {
        assert!(started.elapsed() < Duration::from_secs(30), "the file was never uploaded: {:?}", draft.files().await);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let uploads = fake.requests("POST", "/mail/v4/attachments").await;
    assert_eq!(uploads.len(), 1);
    let body = String::from_utf8_lossy(&uploads[0].body).into_owned();
    assert!(body.contains("message/rfc822"), "sent as a message");
}

/// A draft is not a message yet: it is not forwarded.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_not_forwarded_as_an_attachment() {
    let fake = crate::common::FakeProton::new().await;
    let _saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let (_core, account) = fake.sign_in().await;
    let draft = account.new_draft().await.expect("a draft");
    let fields = cera_core::drafts::DraftFields { to: vec![OUTSIDE.to_owned()], subject: "Hello".into(), ..Default::default() };
    draft.save(&fields).await.expect("saved").done(WAIT).await.expect("Proton has it");
    let id = draft.id().await.expect("its ID");
    let refused = account.forward_as_attachment(id).await.err().expect("refused");
    assert!(matches!(refused, cera_core::mail::MailError::Unsupported(_)), "{refused:?}");
}
