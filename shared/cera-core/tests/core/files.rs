//! A message's files and its own text (`cera_core::files`) against a fake Proton: saved and staged from memory, never
//! written anywhere unasked, each file fetched once, and the headers and original read from the body already held.

use cera_core::bodies::Showing;
use mail_api::services::proton::prelude::{
    AttachmentId, AttachmentMetadata, ContentDisposition, Disposition, MessageAttachment, MessageAttachmentHeaders,
};
use mail_common::test_utils::attachment::{testdata_attachment_data, testdata_attachment_metadata_complete};
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, ResponseTemplate};

use mail_common::test_utils::message_body::TEST_USER_ID;

use crate::common::FakeProton;
use crate::mail::WAIT;

/// The names of the files [`inbox_with_files`] holds, and their IDs at Proton.
pub(crate) const FILES: [(&str, &str); 3] = [("file-one", "report.pdf"), ("file-two", "report.pdf"), ("file-three", "photo.jpg")];

/// A message with three files as cards (two with the same name) and a picture in its body, in the inbox of a fake whose
/// attachment answers are counted, not expected. `expires` is when it expires, if it does.
pub(crate) async fn inbox_with_files(expires: Option<u64>) -> FakeProton {
    let mut all: Vec<(&str, &str, Disposition, bool)> = FILES.iter().map(|(id, name)| (*id, *name, Disposition::Attachment, false)).collect();
    all.push(("file-inline", "logo.png", Disposition::Inline, true));
    inbox_with(&all, expires).await
}

/// A message with the files `all` (its ID at Proton, its name, how it was sent, whether it has a Content-ID), in the
/// inbox of a fake whose attachment answers are counted, not expected.
async fn inbox_with(all: &[(&str, &str, Disposition, bool)], expires: Option<u64>) -> FakeProton {
    let mut message = crate::bodies::message_with("<p>See attached.</p>");
    let complete = testdata_attachment_metadata_complete(message.metadata.id.clone(), message.metadata.conversation_id.clone());
    message.metadata.num_attachments = all.len() as u32;
    message.metadata.expiration_time = expires.unwrap_or(0);
    message.metadata.attachments_metadata = all
        .iter()
        .map(|(id, name, disposition, _)| AttachmentMetadata {
            id: AttachmentId::from(*id),
            size: 61,
            name: (*name).to_owned(),
            mime_type: if name.ends_with(".pdf") { "application/pdf" } else { "image/png" }.into(),
            disposition: *disposition,
        })
        .collect();
    message.body.attachments = all
        .iter()
        .map(|(id, name, disposition, cid)| MessageAttachment {
            id: AttachmentId::from(*id),
            disposition: *disposition,
            enc_signature: None,
            headers: MessageAttachmentHeaders {
                content_disposition: ContentDisposition::One("attachment".into()),
                content_id: cid.then(|| format!("<{id}>")),
                content_transfer_encoding: None,
                image_height: None,
                image_width: None,
            },
            key_packets: complete.key_packets.clone(),
            mime_type: if name.ends_with(".pdf") { "application/pdf" } else { "image/png" }.into(),
            name: (*name).to_owned(),
            signature: None,
            size: 61,
        })
        .collect();
    let fake = crate::bodies::inbox_holding(&message, |_| {}).await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/mail/v4/attachments/file-[a-z]+$"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(testdata_attachment_data()))
        .mount(fake.server())
        .await;
    fake
}

/// How many times Proton was asked for a file's bytes, over every file of the fixture.
pub(crate) async fn file_requests(fake: &FakeProton) -> usize {
    let mut asked = 0;
    for id in ["file-one", "file-two", "file-three", "file-inline"] {
        asked += fake.requests("GET", &format!("/mail/v4/attachments/{id}")).await.len();
    }
    asked
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cards_are_the_files_that_are_not_the_bodys_pictures() {
    let fake = inbox_with_files(None).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let files = account.message_files(id).await.expect("the files");
    assert_eq!(files.len(), 4);
    let cards = cera_core::files::cards(&files);
    assert_eq!(cards.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), vec!["report.pdf", "report.pdf", "photo.jpg"]);
}

/// A file sent inline without a Content-ID (a PDF from Apple Mail or a phone) is no picture of the body: it keeps its
/// card, as in Proton's web app (`getPureAttachments`), where before it could not be reached at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_sent_inline_without_a_content_id_keeps_its_card() {
    let all = [
        ("file-logo", "logo.png", Disposition::Inline, true),
        ("file-scan", "scan.pdf", Disposition::Inline, false),
        ("file-one", "report.pdf", Disposition::Attachment, false),
    ];
    let fake = inbox_with(&all, None).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let files = account.message_files(id).await.expect("the files");
    assert!(files.iter().all(|file| file.id != 0), "every file has its ID: {files:?}");
    let cards = cera_core::files::cards(&files);
    assert_eq!(cards.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), vec!["scan.pdf", "report.pdf"]);
}

/// Saving writes where the person said and nowhere else: the decrypted file is not left in the account's private
/// folder, and Save All gives two files of one name two names.
#[tokio::test(flavor = "multi_thread")]
async fn saving_writes_only_where_asked() {
    let fake = inbox_with_files(None).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let files = account.message_files(id).await.expect("the files");
    let target = tempfile::tempdir().expect("a folder");
    let one = target.path().join("chosen.pdf");
    account.save_message_file(files[0].id, &one).await.expect("saved");
    assert_eq!(std::fs::read(&one).expect("the saved file"), b"attachment");

    let all = target.path().join("all");
    std::fs::create_dir(&all).expect("a folder");
    let done = account.save_message_files(id, &all).await.expect("saved all");
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    let mut names: Vec<String> =
        std::fs::read_dir(&all).expect("the folder").flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, vec!["photo.jpg", "report 2.pdf", "report.pdf"], "the picture of the body is not saved");
    assert_eq!(done.saved.len(), 3);

    // Nothing was decrypted to a file for it: the account's private folder was not even made.
    let opened = fake.folder().join("cache").join("mail").join(TEST_USER_ID).join("attachments");
    assert!(!opened.exists(), "saving decrypts into memory only");
}

/// A file staged for a drag out is written when asked, in the folder given, which is the person's alone, and is
/// cleared with [`cera_core::files::clear_staging`].
#[tokio::test(flavor = "multi_thread")]
async fn a_staged_file_is_private_and_cleared() {
    let fake = inbox_with_files(None).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let files = account.message_files(id).await.expect("the files");
    let outer = tempfile::tempdir().expect("a folder");
    let staging = outer.path().join("drag");
    assert!(!staging.exists(), "nothing is written before a drag asks");
    let staged = account.stage_message_file(files[2].id, "../photo.jpg", &staging).await.expect("staged");
    assert!(staged.starts_with(&staging), "{}", staged.display());
    assert_eq!(staged.file_name().and_then(|name| name.to_str()), Some("_photo.jpg"), "a name cannot leave its folder");
    assert_eq!(std::fs::read(&staged).expect("the staged file"), b"attachment");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode(&staging), 0o700);
        assert_eq!(mode(staged.parent().expect("its folder")), 0o700);
        assert_eq!(mode(&staged), 0o600);
    }
    cera_core::files::clear_staging(&staging);
    assert!(!staging.exists(), "cleared");
    cera_core::files::clear_staging(&staging);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_says_when_it_expires() {
    let fake = inbox_with_files(Some(1_900_000_000)).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    assert_eq!(account.message_expires(id).await.expect("read"), Some(1_900_000_000));
    // The listing's prefetch of the body is a request the fake expects: the fake is checked when it is dropped, so the
    // test waits for it rather than ending first.
    fake.waits_for("the body's prefetch", body_fetched).await;
    let fake = inbox_with_files(None).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    assert_eq!(account.message_expires(id).await.expect("read"), None);
    fake.waits_for("the body's prefetch", body_fetched).await;
}

/// A fetch of one message's body, the request the SDK's prefetch makes after a list.
pub(crate) fn body_fetched(request: &wiremock::Request) -> bool {
    request.method.as_str() == "GET" && request.url.path().rsplit_once("/mail/v4/messages/").is_some_and(|(_, id)| !id.is_empty() && id != "count")
}

/// Show Headers and Show Original read the body the SDK holds: the headers (made from the record when the message has
/// none), the body as it was sent, and none of the files.
#[tokio::test(flavor = "multi_thread")]
async fn the_headers_and_the_original_are_read_from_the_body() {
    let fake = inbox_with_files(None).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    // The listing's prefetch of the body comes first, as when a person opens a message they have seen listed: a body read
    // before it is fetched by the opening, with its inline pictures, which this test counts as files.
    fake.waits_for("the body's prefetch", body_fetched).await;
    account.open(id, Showing::default()).await.expect("opened");
    let headers = account.message_headers(id).await.expect("headers");
    assert!(headers.contains("From:") && headers.contains("Subject:"), "{headers}");
    let original = account.message_original(id).await.expect("the original");
    assert!(original.starts_with(headers.replace("\r\n", "\n").trim_end()), "{original}");
    assert!(original.contains("See attached."), "{original}");
    assert_eq!(file_requests(&fake).await, 0, "the original fetches no file");
}

/// Show Headers returns Proton's block unchanged, including its order, folded lines and repeated names. Show Original
/// keeps the decrypted body byte for byte as text, rather than the cleaned form used by the reading pane.
#[tokio::test(flavor = "multi_thread")]
async fn the_stored_headers_and_original_keep_their_order_folds_and_repeats() {
    let headers = concat!(
        "Received: from mail.example.com\n",
        "\tby proton.me\n",
        "From: Anna <anna@example.com>\n",
        "X-Tag: first\n",
        "X-Tag: second\n",
        "Subject: Budget"
    );
    let body = "<p>Keep <script>alert('x')</script> & æøå 💡</p>\n  trailing space  \n";
    let mut message = crate::bodies::message_with(body);
    message.body.header = headers.to_owned();
    let fake = crate::bodies::inbox_holding(&message, |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    // The listing's prefetch of the body comes first, as when a person opens a message they have seen listed: a body read
    // before it is fetched by the opening, with its inline pictures, which this test counts as files.
    fake.waits_for("the body's prefetch", body_fetched).await;
    account.open(id, Showing::default()).await.expect("opened");

    assert_eq!(account.message_headers(id).await.expect("headers"), headers);
    let original = account.message_original(id).await.expect("the original");
    assert_eq!(original, format!("{headers}\n\n{body}"));
    assert_eq!(file_requests(&fake).await, 0, "the original fetches no file");
}

/// A message dragged out as a file gets the .eml extension from its type, and its staging folder and file stay private.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_staged_as_an_eml_has_its_extension_and_private_modes() {
    let mut message = crate::bodies::message_with("<p>See attached.</p>");
    message.metadata.subject = "Budget / 2027".to_owned();
    let fake = crate::bodies::inbox_holding(&message, |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let outer = tempfile::tempdir().expect("a folder");
    let staging = outer.path().join("drag");
    let staged = account.stage_message_eml(id, &staging).await.expect("staged");
    assert_eq!(staged.file_name().and_then(|name| name.to_str()), Some("Budget _ 2027.eml"));
    let eml = std::fs::read(&staged).expect("the eml");
    assert!(String::from_utf8_lossy(&eml).contains("MIME-Version: 1.0"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode(&staging), 0o700);
        assert_eq!(mode(staged.parent().expect("its folder")), 0o700);
        assert_eq!(mode(&staged), 0o600);
    }
}
