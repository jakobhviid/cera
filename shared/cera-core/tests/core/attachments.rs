//! A draft's files (`cera_core::drafts`) against a fake Proton: refused over Proton's limits before anything is
//! copied, a failed upload never sent and tried again, and a send refused while a file is still on its way, so the
//! composer stays open rather than closing on a send that fails or waits behind it (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use cera_core::drafts::{FileState, Refusal};
use cera_core::mail::{MailError, SendFailure};
use mail_api::services::proton::prelude::{
    AttachmentId, ContentDisposition, Disposition as ApiDisposition, MessageAttachmentHeaders, NewAttachmentResponse,
    PostAttachmentResponse,
};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;
use crate::mail::{OUTSIDE, WAIT, mock_draft, no_keys};

/// Proton's answer to an upload of `name`.
pub(crate) fn uploaded(name: &str, size: u64) -> PostAttachmentResponse {
    PostAttachmentResponse {
        attachment: NewAttachmentResponse {
            id: AttachmentId::from(format!("attachment-{name}")),
            file_name: name.to_owned(),
            file_size: size,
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
    }
}

fn fields() -> cera_core::drafts::DraftFields {
    cera_core::drafts::DraftFields {
        to: vec![OUTSIDE.to_owned()],
        subject: "Hello".to_owned(),
        body: cera_core::composer::Document::from_text("A body."),
        ..Default::default()
    }
}

/// Waits until `file`'s state is no longer on its way, at most a minute.
async fn settled(draft: &cera_core::drafts::OpenDraft) -> FileState {
    let started = tokio::time::Instant::now();
    loop {
        let files = draft.files().await.expect("the files");
        if let Some(file) = files.first()
            && !file.state.in_flight()
        {
            return file.state.clone();
        }
        assert!(started.elapsed() < Duration::from_secs(60), "the upload never settled: {files:?}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The SDK refuses a file over 25 MB only as it copies it, and the whole message's 25 MB only from its queue, once
/// the upload's turn comes. Cera refuses either at once, saying the limit, with nothing copied or asked; and a folder.
#[tokio::test(flavor = "multi_thread")]
async fn files_over_protons_limit_are_refused_before_anything_is_copied() {
    let fake = FakeProton::new().await;
    mock_draft(&fake, OUTSIDE, no_keys()).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded("half.bin", 15 * 1024 * 1024)))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let folder = tempfile::tempdir().expect("a folder");
    let big = folder.path().join("big.bin");
    std::fs::File::create(&big).expect("the file").set_len(26 * 1024 * 1024).expect("26 MB");
    let half = folder.path().join("half.bin");
    std::fs::File::create(&half).expect("the file").set_len(15 * 1024 * 1024).expect("15 MB");

    let draft = account.new_draft().await.expect("a new draft");
    draft.save(&fields()).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let refused = draft.attach(&big).await.err().expect("refused");
    assert!(matches!(&refused, MailError::Attach(Refusal::TooLarge { names, .. }) if names == "big.bin"), "{refused:?}");
    assert_eq!(refused.to_string(), "big.bin would make the message 26 MB: Proton sends at most 25 MB in one message");
    assert!(matches!(draft.attach(folder.path()).await, Err(MailError::Attach(Refusal::Folder(_)))));
    assert!(draft.files().await.expect("the files").is_empty(), "nothing copied");

    // Each fits alone; two do not, together with what is there.
    draft.attach(&half).await.expect("attached").done(WAIT).await.expect("Proton has it");
    let second = folder.path().join("again.bin");
    std::fs::File::create(&second).expect("the file").set_len(15 * 1024 * 1024).expect("15 MB");
    assert!(matches!(draft.room_for(&[second.as_path()]).await, Err(MailError::Attach(Refusal::TooLarge { .. }))));
    assert!(matches!(draft.attach(&second).await, Err(MailError::Attach(Refusal::TooLarge { .. }))));
    assert_eq!(fake.requests("POST", "/mail/v4/attachments").await.len(), 1, "only the one that fits went to Proton");
}

/// The SDK fails a send whose upload failed only once the send's turn comes in its queue, after the composer has
/// closed. Cera refuses the send at once, naming the file and why; Retry tries the upload again.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_upload_is_never_sent_and_is_tried_again() {
    let fake = FakeProton::new().await;
    mock_draft(&fake, OUTSIDE, no_keys()).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 11100, "Error": "Storage quota exceeded" })))
        .up_to_n_times(1)
        .mount(fake.server())
        .await;
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded("note.txt", 12)))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("note.txt");
    std::fs::write(&file, "A small note").expect("the file");

    let draft = account.new_draft().await.expect("a new draft");
    draft.save(&fields()).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let _ = draft.attach(&file).await.expect("attached").done(WAIT).await;
    assert_eq!(settled(&draft).await, FileState::Failed("your Proton storage is full".to_owned()));
    let refused = draft.send_now(&fields()).await.err().expect("not sent");
    assert!(
        matches!(&refused, MailError::Send(SendFailure::FileFailed { name, why }) if name == "note.txt" && why == "your Proton storage is full"),
        "{refused:?}"
    );
    let id = draft.files().await.expect("the files")[0].id;
    draft.retry(id).await.expect("tried again").done(WAIT).await.expect("Proton has it now");
    assert_eq!(settled(&draft).await, FileState::Uploaded);
    draft.files_ready().await.expect("ready to send");
}

/// A send queued behind an upload waits for it in the SDK's queue, saying nothing, however long the upload takes.
/// Cera refuses it while a file is on its way, so the composer can say so and wait.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_is_refused_while_a_file_is_on_its_way() {
    let fake = FakeProton::new().await;
    let saved = mock_draft(&fake, OUTSIDE, no_keys()).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(uploaded("slow.txt", 4)).set_delay(Duration::from_secs(30)))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("slow.txt");
    std::fs::write(&file, "slow").expect("the file");

    let draft = account.new_draft().await.expect("a new draft");
    draft.save(&fields()).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let _pending = draft.attach(&file).await.expect("attached");
    let refused = draft.send_now(&fields()).await.err().expect("not sent");
    assert!(matches!(&refused, MailError::Send(SendFailure::FileUploading(name)) if name == "slow.txt"), "{refused:?}");
    assert!(fake.requests("POST", &format!("/mail/v4/messages/{}", saved.metadata.id)).await.is_empty());
}

/// A draft saved at Proton with a picture in its text, whose removal Proton expects once: the draft, the picture's
/// content ID, and what keeps the account open.
async fn a_draft_with_a_picture(fake: &FakeProton) -> (cera_core::core::Core, cera_core::core::OpenAccount, cera_core::drafts::OpenDraft, String) {
    const PNG: [u8; 67] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00,
        0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D,
        0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    mock_draft(fake, OUTSIDE, no_keys()).await;
    let mut picture = uploaded("dot.png", 67);
    picture.attachment.disposition = ApiDisposition::Inline;
    picture.attachment.id = AttachmentId::from("picture-1".to_owned());
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(picture))
        .mount(fake.server())
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/mail/v4/attachments/picture-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (core, account) = fake.sign_in().await;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("dot.png");
    std::fs::write(&file, PNG).expect("the file");

    let draft = account.new_draft().await.expect("a new draft");
    draft.save(&fields()).await.expect("saved").done(WAIT).await.expect("Proton has the draft");
    let (cid, pending) = draft.attach_picture(&file).await.expect("put in");
    pending.done(WAIT).await.expect("Proton has it");
    assert_eq!(draft.files().await.expect("the files")[0].cid.as_deref(), Some(cid.as_str()), "its content ID known");
    (core, account, draft, cid)
}

/// Waits until the picture has left the draft, here and at Proton.
async fn picture_gone(fake: &FakeProton, draft: &cera_core::drafts::OpenDraft) {
    let started = tokio::time::Instant::now();
    while !draft.files().await.expect("the files").is_empty()
        || fake.requests("DELETE", "/mail/v4/attachments/picture-1").await.is_empty()
    {
        assert!(started.elapsed() < Duration::from_secs(30), "the picture stayed");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The SDK keeps a picture deleted from the text among the draft's files, and sends it as a file. What the body no
/// longer shows leaves the draft (on closing, and before a send), by its content ID.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_gone_from_the_text_leaves_the_draft() {
    use cera_core::composer::{Block, Document, Inline, Paragraph, Picture};
    let fake = FakeProton::new().await;
    let (_core, _account, draft, cid) = a_draft_with_a_picture(&fake).await;
    let mut shown = Document::from_text("A body.");
    shown.blocks.push(Block::Paragraph(Paragraph { content: vec![Inline::Picture(Picture { cid, alt: None })], ..Paragraph::default() }));
    assert_eq!(draft.detach_pictures_not_in(&shown).await.expect("looked at"), 0, "still in the text");
    assert_eq!(draft.detach_pictures_not_in(&Document::from_text("A body.")).await.expect("taken out"), 1);
    picture_gone(&fake, &draft).await;
}

/// Plain text has no pictures, and the SDK would send a picture of the text as a file no one sees in it: switched to
/// plain text, the draft's pictures leave it at once, as Proton's web app takes them.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_switched_to_plain_text_loses_its_pictures() {
    use cera_core::composer::{Block, Inline, Paragraph, Picture};
    let fake = FakeProton::new().await;
    let (_core, _account, draft, cid) = a_draft_with_a_picture(&fake).await;
    let mut with_picture = fields();
    with_picture.body.blocks.push(Block::Paragraph(Paragraph { content: vec![Inline::Picture(Picture { cid, alt: Some("a dot".into()) })], ..Paragraph::default() }));
    assert_eq!(with_picture.body.plain_loss().pictures, 1, "the question says so");
    let body = draft.set_plain(true, &with_picture).await.expect("plain");
    assert!(!body.to_text().is_empty());
    picture_gone(&fake, &draft).await;
}
