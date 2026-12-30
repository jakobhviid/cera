//! Sending from a composer (`cera_core::sending`) against a fake Proton: a send queued at once and heard of later,
//! waiting offline without being taken for done, taken back before it leaves or while Proton holds it (and not once
//! Proton's delay is over), scheduled with Proton's times and cancelled, and a reply that keeps its quote.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cera_core::composer::{Block, Document, KeptKind};
use cera_core::drafts::DraftFields;
use cera_core::mail::{MailError, SendFailure};
use cera_core::problem::Problem;
use cera_core::sending::{Reply, TakenBack};
use mail_api::services::proton::common::MessageId;
use mail_api::services::proton::response_data::{
    Conversation as ApiConversation, ConversationLabel, Message as ApiMessage, MessageFlags,
};
use mail_api::services::proton::responses::PostCancelSendResponse;
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_common::test_utils::messages::TestDraftSendRequest;
use mail_core_api::services::proton::LabelId;
use mail_core_api::services::proton::common::ApiErrorInfo;

use crate::common::{FakeProton, Line};
use crate::mail::{OUTSIDE, WAIT, mock_draft, mock_sent, no_keys, one_in_the_inbox, with_undo_send};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_secs()
}

fn to_outside() -> DraftFields {
    DraftFields { to: vec![OUTSIDE.to_owned()], subject: "Hello".to_owned(), body: Document::from_text("A body."), ..Default::default() }
}

/// The sends Proton got for `draft`.
async fn sends(fake: &FakeProton, draft: &ApiMessage) -> usize {
    fake.requests("POST", &format!("/mail/v4/messages/{}", draft.metadata.id)).await.len()
}

/// The undo-sends Proton got for `draft`.
async fn undos(fake: &FakeProton, draft: &ApiMessage) -> usize {
    fake.requests("POST", &format!("/mail/v4/messages/{}/cancel_send", draft.metadata.id)).await.len()
}

/// Waits for the send's outcome, at most a minute.
async fn outcome(sending: &mut cera_core::sending::Sending) -> Result<cera_core::mail::Sent, std::sync::Arc<MailError>> {
    let started = tokio::time::Instant::now();
    loop {
        if let Some(outcome) = sending.outcome(Duration::from_secs(1)).await {
            return outcome;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "no outcome in a minute");
    }
}

/// Offline, the SDK's queue keeps the send and tells of nothing: no outcome is taken for one (a send reported done
/// while it waits), the window asks whether the account is online, and the send goes once it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_offline_waits_with_no_outcome_and_goes_once_online() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, 0).await;
    let line = Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    let open = account.new_draft().await.expect("a draft");

    line.cut();
    let mut sending = open.send_now(&to_outside()).await.expect("queued");
    let cut = tokio::time::Instant::now();
    while sending.online() {
        assert!(sending.outcome(Duration::from_millis(500)).await.is_none(), "no outcome while offline");
        assert!(cut.elapsed() < Duration::from_secs(30), "the SDK never knew it was offline");
    }
    assert!(sending.outcome(Duration::from_secs(1)).await.is_none(), "waiting for the network, not sent");
    assert_eq!(sends(&fake, &draft).await, 0);

    line.mend();
    let sent = outcome(&mut sending).await.expect("sent once online");
    assert_eq!(sent.id, sending.id());
    assert_eq!(sends(&fake, &draft).await, 1);
}

/// An undo while the send still waits in the queue cancels it there: Proton never had it, so it is asked nothing (the
/// SDK's own undo refuses a message still in the outbox, and the queued send would then go all the same).
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_while_the_send_waits_takes_it_back_with_no_request() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let line = Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    let open = account.new_draft().await.expect("a draft");

    line.cut();
    let sending = open.send_now(&to_outside()).await.expect("queued");
    let back = account.take_back_send(sending.id(), None, WAIT).await.expect("taken back");
    assert_eq!(back, TakenBack::BeforeSending);
    // As it was, open where it was.
    assert_eq!(open.fields().await.expect("its fields").subject, "Hello");

    line.mend();
    // The save before it still goes; the send never does.
    let mended = tokio::time::Instant::now();
    while fake.requests("POST", "/mail/v4/messages").await.is_empty() {
        assert!(mended.elapsed() < Duration::from_secs(60), "the save never went");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(sends(&fake, &draft).await, 0);
    assert_eq!(undos(&fake, &draft).await, 0);
}

/// While Proton holds a message for the undo-send delay, Undo asks Proton for it back; the message is a draft again.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_while_proton_holds_it_takes_it_back_from_proton() {
    let fake = FakeProton::with(Params { mail_settings: Some(with_undo_send(30)), ..message_body_test_params() }).await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, now() + 30).await;
    let mut back = draft.metadata.clone();
    back.flags.set(MessageFlags::SENT, false);
    fake.proton.mock_undo_send(draft.metadata.id.clone(), Ok(PostCancelSendResponse { message: back })).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");

    let mut sending = open.send_now(&to_outside()).await.expect("queued");
    let sent = outcome(&mut sending).await.expect("Proton holds it");
    assert!(sent.undo_until > now(), "held for the delay");
    let back = account.take_back_send(sent.id, Some(sent.undo_until), WAIT).await.expect("taken back");
    assert_eq!(back, TakenBack::FromProton);
    assert_eq!(undos(&fake, &draft).await, 1);
}

/// Once Proton's delay is over the message is delivered: Undo says it is too late, and asks Proton nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_after_the_delay_asks_proton_nothing() {
    let fake = FakeProton::with(Params { mail_settings: Some(with_undo_send(30)), ..message_body_test_params() }).await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, now().saturating_sub(1)).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");

    let mut sending = open.send_now(&to_outside()).await.expect("queued");
    let sent = outcome(&mut sending).await.expect("sent");
    let result = account.take_back_send(sent.id, Some(sent.undo_until), WAIT).await;
    assert!(matches!(result, Err(MailError::TooLateToUndo)), "{result:?}");
    // Without the time given, it is read from the SDK's own record of the send.
    let result = account.take_back_send(sent.id, None, WAIT).await;
    assert!(matches!(result, Err(MailError::TooLateToUndo)), "{result:?}");
    assert_eq!(undos(&fake, &draft).await, 0);
}

/// A send Proton refuses is a draft again, with the reason.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_send_says_why_and_is_a_draft_again() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let refusal = ApiErrorInfo { code: 2001, error: Some("Something is wrong".to_owned()), details: None };
    fake.proton.mock_send_draft_failure(draft.metadata.id.clone(), refusal).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");

    let mut sending = open.send_now(&to_outside()).await.expect("queued");
    let refused = outcome(&mut sending).await.expect_err("refused");
    assert!(matches!(&*refused, MailError::Send(SendFailure::Other(why)) if why == "Something is wrong"), "{refused:?}");
    // Asked again, the same outcome, with no wait.
    assert!(matches!(sending.outcome(Duration::ZERO).await, Some(Err(_))));
    // Nothing to take back: it is a draft already.
    assert_eq!(account.take_back_send(sending.id(), None, WAIT).await.expect("a draft"), TakenBack::BeforeSending);
}

/// A free plan schedules for Proton's own times only, tomorrow and Monday at 08:00; a time of one's own is a paid
/// plan's (the SDK's `is_custom_datetime_available`, as Proton's web app).
#[tokio::test(flavor = "multi_thread")]
async fn a_free_plan_schedules_at_protons_times_only() {
    let mut free = message_body_test_params();
    if let Some(user) = free.user_info.as_mut() {
        user.subscribed = 0;
    }
    for (params, paid) in [(free, false), (message_body_test_params(), true)] {
        let fake = FakeProton::with(params).await;
        let (_core, account) = fake.sign_in().await;
        let times = account.schedule_times().await.expect("the times");
        assert_eq!(times.custom, paid, "{times:?}");
        assert!(times.tomorrow > now() && times.tomorrow <= now() + 2 * 24 * 3600, "{times:?}");
        if let Some(monday) = times.monday {
            assert!(monday > times.tomorrow, "{times:?}");
        }
    }
}

/// Proton's answer to a scheduled send of `draft`, to go at `at`: in Scheduled.
async fn mock_scheduled(fake: &FakeProton, draft: &ApiMessage, at: u64) {
    let asked = TestDraftSendRequest { delivery_time: Some(at), ..TestDraftSendRequest::default() };
    mock_scheduled_asking(fake, draft, at, asked).await;
}

/// The same, taken only when the send asks what `asked` says.
pub(crate) async fn mock_scheduled_asking(fake: &FakeProton, draft: &ApiMessage, at: u64, asked: TestDraftSendRequest) {
    let mut scheduled = draft.clone();
    scheduled.metadata.label_ids = vec![LabelId::all_scheduled(), LabelId::all_sent()];
    scheduled.metadata.flags.set(MessageFlags::SCHEDULED_SEND, true);
    scheduled.metadata.time = at;
    let conversation = ApiConversation {
        id: scheduled.metadata.conversation_id.clone(),
        subject: scheduled.metadata.subject.clone(),
        num_messages: 1,
        labels: vec![ConversationLabel {
            id: LabelId::all_scheduled(),
            context_expiration_time: 0,
            context_num_attachments: 0,
            context_num_messages: 1,
            context_num_unread: 0,
            context_size: 0,
            context_snooze_time: 0,
            context_time: at,
        }],
        ..ApiConversation::test_default()
    };
    fake.proton.mock_send_draft(draft.metadata.id.clone(), asked, scheduled, conversation, at).await;
}

/// A scheduled send goes to Proton with its time and waits in Scheduled; cancelling it is never queued, so offline it
/// is refused in words, and online the message is a draft again.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_send_goes_with_its_time_and_cancels_only_online() {
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    let at = now() + 3600;
    mock_scheduled(&fake, &draft, at).await;
    let mut back = draft.metadata.clone();
    back.label_ids = vec![LabelId::drafts(), LabelId::all_drafts()];
    fake.proton.mock_undo_send(draft.metadata.id.clone(), Ok(PostCancelSendResponse { message: back })).await;
    let line = Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    let open = account.new_draft().await.expect("a draft");

    let mut sending = open.schedule(&to_outside(), at).await.expect("queued");
    assert_eq!(sending.at(), Some(at));
    let scheduled = outcome(&mut sending).await.expect("scheduled");
    assert_eq!(scheduled.undo_until, at);

    line.cut();
    let offline = account.cancel_scheduled(scheduled.id).await;
    assert!(matches!(offline, Err(MailError::Proton(Problem::Offline))), "{offline:?}");
    line.mend();
    let mended = tokio::time::Instant::now();
    let was = loop {
        match account.cancel_scheduled(scheduled.id).await {
            Err(MailError::Proton(Problem::Offline)) if mended.elapsed() < Duration::from_secs(60) => {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            other => break other.expect("cancelled"),
        }
    };
    assert_eq!(was, at);
    assert_eq!(undos(&fake, &draft).await, 1);
}

/// A time too soon is refused at once, as the SDK would refuse it only on reaching Proton.
#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_too_soon_is_refused_at_once() {
    let fake = FakeProton::new().await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");

    let result = open.schedule(&to_outside(), now() + 30).await;
    assert!(matches!(result, Err(MailError::Send(SendFailure::ScheduleExpired))), "{}", result.err().map(|e| e.to_string()).unwrap_or_default());
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(fake.requests("POST", "/mail/v4/messages").await.is_empty(), "nothing went to Proton");
}

/// The kept quote of a document: the quoted original.
fn quote(document: &Document) -> Option<String> {
    document.blocks.iter().find_map(|block| match block {
        Block::Kept(kept) if kept.kind == KeptKind::Quote => Some(kept.html.clone()),
        _ => None,
    })
}

/// A reply begins as Proton's apps begin one: to the sender, "Re:", and the original quoted as a kept block that a
/// save writes back as it was; a forward goes to no one.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_keeps_its_quote_and_a_forward_goes_to_no_one() {
    let mut message = message_body_test_message_simple();
    message.metadata.flags = MessageFlags::RECEIVED;
    message.metadata.sender.address = OUTSIDE.into();
    message.body.reply_to.address = OUTSIDE.into();
    let fake = one_in_the_inbox(&message).await;
    fake.proton.core_test_context().mock_get_keys_all(OUTSIDE, no_keys()).await;
    let mut saved = message.clone();
    saved.metadata.id = MessageId::from("reply-draft".to_owned());
    saved.metadata.label_ids = vec![LabelId::drafts(), LabelId::all_drafts()];
    fake.proton.mock_create_draft_no_validation(saved).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let reply = account.reply_draft(inbox[0].id, Reply::Sender).await.expect("a reply");
    let fields = reply.fields().await.expect("its fields");
    assert_eq!(fields.to, [OUTSIDE.to_owned()]);
    assert!(fields.subject.starts_with("Re:"), "{}", fields.subject);
    let quoted = quote(&fields.body).expect("the original quoted");
    assert!(quoted.contains("This is a test body."), "{quoted}");
    assert!(fields.body.is_blank(), "nothing written yet");

    // Written above, and saved: the quote is written back as it was.
    let mut written = fields.clone();
    written.body.blocks.insert(0, Document::from_text("Thanks!").blocks.remove(0));
    reply.save(&written).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert_eq!(quote(&reply.fields().await.expect("read back").body).as_deref(), Some(quoted.as_str()));

    let forward = account.reply_draft(inbox[0].id, Reply::Forward).await.expect("a forward");
    let fields = forward.fields().await.expect("its fields");
    assert!(fields.to.is_empty() && fields.cc.is_empty() && fields.bcc.is_empty(), "{fields:?}");
    assert!(quote(&fields.body).is_some_and(|quoted| quoted.contains("This is a test body.")));
}

/// The kind of each block, to read a draft's shape.
fn shape(document: &Document) -> Vec<&'static str> {
    document
        .blocks
        .iter()
        .map(|block| match block {
            Block::Kept(kept) if kept.kind == KeptKind::Signature => "signature",
            Block::Kept(kept) if kept.kind == KeptKind::Quote => "quote",
            Block::Kept(_) => "kept",
            _ => "text",
        })
        .collect()
}

/// A fake Proton with one received message in the inbox, and the account's address with two signatures to choose from.
async fn a_message_and_two_addresses() -> (FakeProton, u64, cera_core::core::OpenAccount, cera_core::core::Core) {
    let mut message = message_body_test_message_simple();
    message.metadata.flags = MessageFlags::RECEIVED;
    message.metadata.sender.address = OUTSIDE.into();
    message.body.reply_to.address = OUTSIDE.into();
    let mut params = crate::mail::inbox_of(1, 0);
    params.addresses[0].signature = "Jane at Example".to_owned();
    let mut work = params.addresses[0].clone();
    work.id = "work-address".into();
    work.email = "jane@work.example".to_owned();
    work.display_name = "Jane at Work".to_owned();
    work.signature = "Jane, Head of Engines".to_owned();
    work.order = 1;
    params.addresses.push(work);
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.metadata.clone()]).await;
    fake.proton.mock_get_message_with_expected(&message.metadata.id, message.clone(), 1).await;
    fake.proton.core_test_context().mock_get_keys_all(OUTSIDE, no_keys()).await;
    let (core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    (fake, id, account, core)
}

/// Every message Cera begins begins with the From address's signature: a reply and a forward between the place to
/// write and the quoted original, as Proton's web app has it (`insertSignature` before the blockquote); a reply with
/// nothing but its signature is nothing written; and From changed swaps it for the other address's, the words written
/// above it kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_and_a_forward_begin_with_the_signature_between_the_place_to_write_and_the_quote() {
    let (_fake, message, account, _core) = a_message_and_two_addresses().await;
    for how in [Reply::Sender, Reply::All, Reply::Forward] {
        let draft = account.reply_draft(message, how).await.expect("a draft");
        let fields = draft.fields().await.expect("its fields");
        let kinds = shape(&fields.body);
        let (at_signature, at_quote) = (kinds.iter().position(|kind| *kind == "signature"), kinds.iter().position(|kind| *kind == "quote"));
        assert!(at_signature.is_some() && at_signature < at_quote, "the signature, then the quote: {kinds:?}");
        assert!(at_signature.is_some_and(|at| at >= 1 && kinds[..at].iter().all(|kind| *kind == "text")), "room to write above it: {kinds:?}");
        assert!(fields.body.is_blank(), "nothing but its signature is nothing written ({how:?})");
    }

    let reply = account.reply_draft(message, Reply::Sender).await.expect("a reply");
    let mut fields = reply.fields().await.expect("its fields");
    fields.body.blocks.splice(0..1, Document::from_text("Dear Charles,").blocks);
    assert!(!fields.body.is_blank(), "words above the signature are written");
    let body = reply.change_sender("jane@work.example", &fields).await.expect("From changed");
    let signatures: Vec<String> = body
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Kept(kept) if kept.kind == KeptKind::Signature => Some(kept.html.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(signatures.len(), 1, "one signature, swapped not added: {signatures:?}");
    assert!(signatures[0].contains("Jane, Head of Engines"), "{signatures:?}");
    assert!(body.to_text().starts_with("Dear Charles,"), "{}", body.to_text());
    assert!(shape(&body).contains(&"quote"), "the quote stays");
}

/// With Signature in Replies and Forwards off, a reply and a forward begin without the address's signature and keep
/// their quote, a place to write and nothing else; a message begun as new is not its business.
#[tokio::test(flavor = "multi_thread")]
async fn with_the_signature_in_replies_off_a_reply_and_a_forward_begin_without_it() {
    let (_fake, message, account, _core) = a_message_and_two_addresses().await;
    for how in [Reply::Sender, Reply::All, Reply::Forward] {
        let draft = account.reply_draft_with(message, how, false).await.expect("a draft");
        let fields = draft.fields().await.expect("its fields");
        let kinds = shape(&fields.body);
        assert!(!kinds.contains(&"signature") && kinds.contains(&"quote"), "{how:?}: {kinds:?}");
        assert!(fields.body.is_blank(), "nothing written yet");
    }
    let new = account.new_draft().await.expect("a new draft");
    assert!(shape(&new.fields().await.expect("its fields").body).contains(&"signature"), "a new message always has its signature");
}

/// A signature as Proton's settings write it (several lines, each its own block, a bold name, links, a mail link, a
/// logo) begins a reply and a forward whole: its words and every link in it, between the place to write and the quote,
/// the quote intact after it, and nothing but it written (maintainer, 2026-12-30: the signature seemed to do nothing in
/// replies; the SDK keeps a rich one as it keeps a plain one).
#[tokio::test(flavor = "multi_thread")]
async fn a_rich_signature_begins_a_reply_and_a_forward_whole() {
    let rich = concat!(
        r#"<div style="font-family: Arial, sans-serif; font-size: 14px;"><b>Jane Doe</b>, Test Engineer<br></div>"#,
        r#"<div style="font-family: Arial, sans-serif; font-size: 14px;">Cera Lab · <a href="https://example.com/lab" rel="noopener noreferrer" target="_blank">example.com/lab</a><br></div>"#,
        r#"<div style="font-family: Arial, sans-serif; font-size: 14px;"><a href="mailto:jane@example.com" rel="noopener noreferrer" target="_blank">jane@example.com</a> | <a href="https://example.com/cv">CV</a><br></div>"#,
        r#"<div><img src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==" alt="logo" width="100"><br></div>"#,
    );
    let mut message = message_body_test_message_simple();
    message.metadata.flags = MessageFlags::RECEIVED;
    message.metadata.sender.address = OUTSIDE.into();
    message.body.reply_to.address = OUTSIDE.into();
    let mut params = crate::mail::inbox_of(1, 0);
    params.addresses[0].signature = rich.to_owned();
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.metadata.clone()]).await;
    fake.proton.mock_get_message_with_expected(&message.metadata.id, message.clone(), 1).await;
    fake.proton.core_test_context().mock_get_keys_all(OUTSIDE, no_keys()).await;
    let (_core, account) = fake.sign_in().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    for how in [Reply::Sender, Reply::All, Reply::Forward] {
        let draft = account.reply_draft(id, how).await.expect("a draft");
        let fields = draft.fields().await.expect("its fields");
        assert_eq!(shape(&fields.body), ["text", "text", "text", "signature", "quote"], "{how:?}");
        let Block::Kept(signature) = &fields.body.blocks[3] else { panic!("the signature") };
        for part in ["Jane Doe", "Test Engineer", "https://example.com/lab", "mailto:jane@example.com", "https://example.com/cv", "<img"] {
            assert!(signature.html.contains(part), "{how:?}: {part} in {}", signature.html);
        }
        assert!(fields.body.is_blank(), "nothing but the signature is nothing written ({how:?})");
        // With words above it, the signature and the quote read back as they went.
        let mut written = fields.clone();
        written.body.blocks.splice(0..1, Document::from_text("Thanks!").blocks);
        draft.write_fields_unsaved(&written).await.expect("written");
        let read = draft.fields().await.expect("read back");
        assert_eq!(shape(&read.body), ["text", "text", "text", "signature", "quote"], "{how:?}");
        assert!(!read.body.is_blank(), "words are written ({how:?})");
    }
}
