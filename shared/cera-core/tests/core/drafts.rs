//! A draft held open in a composer window (`cera_core::drafts::OpenDraft`) against a fake Proton: the guards the
//! composer leans on as it saves while the person types (ARCHITECTURE.md, "Using the SDK").

use std::time::Duration;

use cera_core::composer::Document;
use cera_core::drafts::DraftFields;
use crate::common::{FakeProton, Line};
use mail_api::services::proton::response_data::{Message as ApiMessage, MessageRecipient};
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_common::datatypes::SystemLabelId as _;
use mail_core_api::services::proton::LabelId;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);

/// Someone outside Proton.
const OUTSIDE: &str = "someone@example.com";

pub(crate) fn written(subject: &str) -> DraftFields {
    DraftFields {
        to: vec![OUTSIDE.to_owned()],
        subject: subject.to_owned(),
        body: Document::from_text("Dear Anna,"),
        ..Default::default()
    }
}

/// Proton saves a draft, the first time and each time after, answering it in Drafts with `subject`.
pub(crate) async fn proton_saves(fake: &FakeProton, subject: &str) -> ApiMessage {
    let mut draft = message_body_test_message_simple();
    draft.metadata.subject = subject.to_owned();
    draft.metadata.label_ids = vec![LabelId::drafts(), LabelId::all_drafts()];
    draft.metadata.to_list = vec![MessageRecipient { address: OUTSIDE.into(), is_proton: false, name: String::new().into(), group: None }];
    fake.proton.mock_create_draft_no_validation(draft.clone()).await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/mail/v4/messages/{}", draft.metadata.id)))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Code": 1000, "Message": draft})))
        .mount(fake.server())
        .await;
    draft
}

/// The saves Proton got: the draft made, then each change.
pub(crate) async fn saves(fake: &FakeProton, draft: &ApiMessage) -> (usize, usize) {
    let made = fake.requests("POST", "/mail/v4/messages").await.len();
    let changed = fake.requests("PUT", &format!("/mail/v4/messages/{}", draft.metadata.id)).await.len();
    (made, changed)
}

/// The SDK queues a save each time it is asked, the same draft or not; a composer saving as one types would send
/// Proton a copy it has already. Saving what was saved last asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_with_nothing_changed_asks_proton_nothing() {
    let fake = FakeProton::new().await;
    let draft = proton_saves(&fake, "Hello").await;
    let (_core, account) = fake.sign_in().await;

    let open = account.new_draft().await.expect("a draft");
    open.save(&written("Hello")).await.expect("saved").done(WAIT).await.expect("Proton has it");
    open.save(&written("Hello")).await.expect("saved").done(WAIT).await.expect("nothing to do");
    assert_eq!(saves(&fake, &draft).await, (1, 0));
    open.save(&written("Hello again")).await.expect("saved").done(WAIT).await.expect("Proton has the change");
    assert_eq!(saves(&fake, &draft).await, (1, 1));
    // A save Proton refused is tried again only once forgotten.
    open.forget_saved();
    open.save(&written("Hello again")).await.expect("saved").done(WAIT).await.expect("saved again");
    assert_eq!(saves(&fake, &draft).await, (1, 2));
}

/// A draft is made in the store as soon as it is begun; one never saved goes again with no request, and Delete
/// Draft needs no asking for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_never_saved_goes_with_no_request() {
    let fake = FakeProton::new().await;
    let (_core, account) = fake.sign_in().await;

    let open = account.new_draft().await.expect("a draft");
    assert!(!open.at_proton(), "never saved");
    open.discard().await.expect("discarded").done(WAIT).await.expect("done");
    assert!(fake.requests("PUT", "/mail/v4/messages/delete").await.is_empty());
    assert!(fake.requests("POST", "/mail/v4/messages").await.is_empty());
}

/// The SDK saves a draft with no subject as "(No Subject)", in the draft itself: opened again, it would show those
/// words in the Subject field and send them. It opens with none.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_saved_without_a_subject_opens_with_none() {
    let fake = FakeProton::new().await;
    let draft = proton_saves(&fake, "(No Subject)").await;
    fake.proton.mock_get_message(&draft.metadata.id, draft.clone()).await;
    let (_core, account) = fake.sign_in().await;

    let open = account.new_draft().await.expect("a draft");
    open.save(&written("")).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert!(open.at_proton());
    let made = &fake.requests("POST", "/mail/v4/messages").await[0];
    assert_eq!(made.body_json::<serde_json::Value>().expect("JSON")["Message"]["Subject"], "(No Subject)");
    let id = open.id().await.expect("its ID");
    drop(open);
    let again = account.open_draft(id).await.expect("opened again");
    assert_eq!(again.fields().await.expect("its fields").subject, "");
    assert!(again.at_proton(), "opened from Drafts");
    // Opened, it says what it said: saving it unchanged asks nothing.
    let fields = again.fields().await.expect("its fields");
    again.save(&fields).await.expect("saved").done(WAIT).await.expect("nothing to do");
    assert_eq!(saves(&fake, &draft).await, (1, 0));
}

/// The SDK cleaned every saved draft's links of their UTM parameters (`maybe_sanitize`), so what the person wrote reached
/// the recipient changed, where Proton's web app keeps it and cleans links only when a message is read: a draft keeps
/// its links as written, saved and opened again (patch 0025).
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_keeps_its_links_as_written() {
    let fake = FakeProton::new().await;
    let mut draft = message_body_test_message_simple();
    draft.metadata.subject = "Links".to_owned();
    draft.metadata.label_ids = vec![LabelId::drafts(), LabelId::all_drafts()];
    draft.metadata.to_list = vec![MessageRecipient { address: OUTSIDE.into(), is_proton: false, name: String::new().into(), group: None }];
    // Proton keeps the body it was sent: its answers to the save and to a fetch of the draft carry it.
    let kept: std::sync::Arc<std::sync::Mutex<serde_json::Value>> = std::sync::Arc::new(std::sync::Mutex::new(serde_json::to_value(&draft).expect("JSON")));
    let saving = std::sync::Arc::clone(&kept);
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/messages"))
        .respond_with(move |request: &wiremock::Request| {
            let sent: serde_json::Value = request.body_json().expect("JSON");
            let mut answer = saving.lock().expect("kept");
            answer["Body"] = sent["Message"]["Body"].clone();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Message": *answer }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let fetching = std::sync::Arc::clone(&kept);
    Mock::given(method("GET"))
        .and(path(format!("/api/mail/v4/messages/{}", draft.metadata.id)))
        .respond_with(move |_: &wiremock::Request| {
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Message": *fetching.lock().expect("kept") }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    const LINK: &str = "https://example.org/news?utm_source=letter&utm_medium=email&id=7";
    let open = account.new_draft().await.expect("a draft");
    let mut fields = written("Links");
    fields.body = Document::from_html(&format!("<div>See <a href=\"{}\">the news</a>.</div>", LINK.replace('&', "&amp;")));
    open.save(&fields).await.expect("saved").done(WAIT).await.expect("Proton has it");
    let id = open.id().await.expect("its ID");
    drop(open);
    let again = account.open_draft(id).await.expect("opened again");
    let html = again.fields().await.expect("its fields").body.to_html();
    assert!(html.contains("utm_source=letter") && html.contains("utm_medium=email"), "the link as written: {html}");
}

/// Offline, a save waits in the SDK's queue with no word of it: the composer asks whether the account is online
/// to say "Not saved: offline", and the save reaches Proton once it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_offline_waits_and_says_so() {
    let fake = FakeProton::new().await;
    let draft = proton_saves(&fake, "Hello").await;
    let line = Line::to(fake.server()).await;
    let (_core, account) = fake.sign_in_through(&line).await;
    let open = account.new_draft().await.expect("a draft");
    assert!(open.online());

    line.cut();
    let mut pending = open.save(&written("Hello")).await.expect("saved here");
    // The SDK knows only once a request has failed (some ten seconds); the save is never taken for done meanwhile.
    let cut = tokio::time::Instant::now();
    while open.online() {
        assert!(pending.settled(Duration::from_millis(500)).await.is_none(), "not saved while offline");
        assert!(cut.elapsed() < Duration::from_secs(30), "the SDK never knew it was offline");
    }
    assert!(pending.settled(Duration::from_secs(1)).await.is_none(), "put back to wait for the network, not saved");
    assert_eq!(saves(&fake, &draft).await, (0, 0));
    line.mend();
    let mended = tokio::time::Instant::now();
    let saved = loop {
        if let Some(saved) = pending.settled(Duration::from_secs(1)).await {
            break saved;
        }
        assert!(mended.elapsed() < Duration::from_secs(60), "never saved once online");
    };
    saved.expect("Proton has it");
    assert_eq!(saves(&fake, &draft).await.0, 1);
}

/// Every address an account sends from, its default first, read from the store.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_sends_from_its_addresses_its_default_first() {
    let mut params = message_body_test_params();
    let mut work = params.addresses[0].clone();
    work.id = "work-address".into();
    work.email = "jane@work.example".to_owned();
    work.display_name = "Jane at Work".to_owned();
    work.order = 0;
    params.addresses[0].order = 1;
    params.addresses.push(work);
    let fake = FakeProton::with(params).await;
    let (_core, account) = fake.sign_in().await;
    let senders = account.sending_addresses().await.expect("the addresses");
    let emails: Vec<&str> = senders.iter().map(|sender| sender.email.as_str()).collect();
    assert_eq!(emails, ["jane@work.example", "rust_test@proton.ch"]);
    let draft = account.new_draft().await.expect("a draft");
    assert_eq!(draft.sender().await.expect("its sender"), "jane@work.example", "a new draft goes from the first");
}

/// A draft moved to another address keeps what was written, its signature swapped for the new address's.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_moved_to_another_address_takes_its_signature() {
    let mut params = message_body_test_params();
    params.addresses[0].signature = "Jane at Example".to_owned();
    let mut work = params.addresses[0].clone();
    work.id = "work-address".into();
    work.email = "jane@work.example".to_owned();
    work.signature = "Jane, Head of Engines".to_owned();
    work.order = 1;
    params.addresses.push(work);
    let fake = FakeProton::with(params).await;
    let (_core, account) = fake.sign_in().await;

    let first = account.new_draft().await.expect("a draft");
    let mut fields = first.fields().await.expect("its fields");
    fields.subject = "Engines".to_owned();
    fields.body.blocks.splice(0..1, Document::from_text("Dear Charles,").blocks);
    let (moved, body) = account.new_draft_with("jane@work.example", &fields, false).await.expect("moved");
    assert_eq!(body.to_text(), "Dear Charles,\n\n\nJane, Head of Engines");
    assert_eq!(moved.sender().await.expect("its sender"), "jane@work.example");
    assert_eq!(moved.fields().await.expect("its fields").subject, "Engines");
    first.discard().await.expect("discarded").done(WAIT).await.expect("done");
}

/// A `mailto:` link's message: its people, subject and text in the draft, the text above the signature, and nothing
/// asked of Proton before the person saves; one with only a link's recipient is still nothing written.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_from_a_mailto_link_says_what_the_link_says() {
    let mut params = message_body_test_params();
    params.addresses[0].signature = "Jane at Example".to_owned();
    let fake = FakeProton::with(params).await;
    let (_core, account) = fake.sign_in().await;

    let link = cera_core::outside::mailto("mailto:anna@example.com?cc=bo@example.com&bcc=cy@example.com&subject=Lunch&body=Hello%0D%0A%0D%0AAre%20you%20free%3F").expect("a link");
    let draft = account.new_draft_from_link(&link).await.expect("a draft");
    let fields = draft.fields().await.expect("its fields");
    assert_eq!((fields.to.as_slice(), fields.cc.as_slice(), fields.bcc.as_slice()), (&["anna@example.com".to_owned()][..], &["bo@example.com".to_owned()][..], &["cy@example.com".to_owned()][..]));
    assert_eq!(fields.subject, "Lunch");
    assert_eq!(fields.body.to_text(), "Hello\n\nAre you free?\n\nJane at Example", "the text, then the signature");
    assert!(!fields.is_blank());
    assert!(!draft.at_proton());
    draft.discard().await.expect("discarded").done(WAIT).await.expect("done");
    assert!(fake.requests("POST", "/mail/v4/messages").await.is_empty(), "nothing is saved before the person saves");

    // A link with an address and nothing else: a draft that is still nothing written once the address is counted out.
    let link = cera_core::outside::mailto("mailto:anna@example.com").expect("a link");
    let draft = account.new_draft_from_link(&link).await.expect("a draft");
    let fields = draft.fields().await.expect("its fields");
    assert_eq!(fields.to, ["anna@example.com"]);
    assert!(fields.body.is_blank() && fields.subject.is_empty());
    let empty = account.new_draft_from_link(&cera_core::outside::mailto("mailto:").expect("a link")).await.expect("a draft");
    assert!(empty.fields().await.expect("its fields").is_blank(), "a bare mailto: is New Message");
    draft.discard().await.expect("discarded").done(WAIT).await.expect("done");
    empty.discard().await.expect("discarded").done(WAIT).await.expect("done");
}

/// The body Proton got in the draft's last save, and its format.
async fn last_saved(fake: &FakeProton, draft: &ApiMessage) -> (String, serde_json::Value) {
    let mut sent = fake.requests("POST", "/mail/v4/messages").await;
    sent.extend(fake.requests("PUT", &format!("/mail/v4/messages/{}", draft.metadata.id)).await);
    let last = sent.last().expect("a save").body_json::<serde_json::Value>().expect("JSON");
    (last["Message"]["MIMEType"].as_str().unwrap_or_default().to_owned(), last["Message"]["Body"].clone())
}

/// A draft switched to plain text writes its text, and switched back keeps it; the format is not among the fields, so
/// a switch with nothing else changed is still saved (a save that compared the fields alone would keep the old one).
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_switched_to_plain_text_and_back_is_saved_so() {
    let fake = FakeProton::new().await;
    let draft = proton_saves(&fake, "Formats").await;
    let (_core, account) = fake.sign_in().await;

    let open = account.new_draft().await.expect("a draft");
    assert!(!open.writes_plain().await.expect("its format"), "the account writes rich text");
    let mut fields = written("Formats");
    fields.body = Document::from_html("<div>Dear <b>Anna</b>,</div><ul><li>one</li></ul>");
    open.save(&fields).await.expect("saved").done(WAIT).await.expect("Proton has it");
    assert_eq!(last_saved(&fake, &draft).await.0, "text/html");

    let body = open.set_plain(true, &fields).await.expect("plain");
    assert!(open.writes_plain().await.expect("its format"));
    assert_eq!(body.to_text(), "Dear Anna,\n- one");
    fields.body = body;
    open.save(&fields).await.expect("saved").done(WAIT).await.expect("Proton has the switch");
    assert_eq!(saves(&fake, &draft).await, (1, 1), "the switch was saved");
    assert_eq!(last_saved(&fake, &draft).await.0, "text/plain");

    // Back to rich text, the text as it was, a paragraph per line; saved though the fields read the same.
    let body = open.set_plain(false, &fields).await.expect("rich");
    assert!(!open.writes_plain().await.expect("its format"));
    assert_eq!(body.to_text(), "Dear Anna,\n- one");
    assert_eq!(body.to_html(), "<div>Dear Anna,</div><div>- one</div>");
    fields.body = body;
    open.save(&fields).await.expect("saved").done(WAIT).await.expect("Proton has the switch");
    assert_eq!(saves(&fake, &draft).await, (1, 2));
    assert_eq!(last_saved(&fake, &draft).await.0, "text/html");
}

/// Proton's "Format for New Messages" (its draft type) is what a new draft begins as, once changed in Preferences.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_draft_follows_the_accounts_format() {
    let fake = FakeProton::new().await;
    let mut settings = mail_common::test_utils::message_body::message_body_test_mail_settings();
    settings.draft_mime_type = mail_api::services::proton::response_data::MimeType::TextPlain;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/drafttype"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "MailSettings": settings })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    assert!(!account.new_draft().await.expect("a draft").writes_plain().await.expect("its format"));
    let now = account.set_proton(cera_core::settings::ProtonSetting::PlainText(true)).await.expect("changed");
    assert!(now.plain_text);
    assert!(account.new_draft().await.expect("a draft").writes_plain().await.expect("its format"), "begins as plain text");
}

/// Proton's "Keep messages in Drafts" (on for new accounts) makes the SDK list All Drafts as Drafts, a label Proton
/// keeps on a draft moved to Trash, so the draft stayed in Drafts after "Moved to Trash" (the 2.2.0 report). Cera's
/// Drafts is Proton's Drafts folder: a draft moved to Trash leaves it, is in Trash, and Undo puts it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_moved_to_trash_leaves_drafts_and_undo_puts_it_back() {
    use cera_core::actions::Act;
    use cera_core::places::Kind;
    use mail_api::services::proton::response_data::ShowMoved;
    use mail_common::test_utils::init::Params;
    use mail_common::test_utils::message_body::{message_body_test_mail_settings, message_body_test_params};

    let mut settings = message_body_test_mail_settings();
    settings.show_moved = ShowMoved::KeepBoth;
    let fake = FakeProton::with(Params { mail_settings: Some(settings), ..message_body_test_params() }).await;
    let draft = proton_saves(&fake, "Notes").await;
    let id = draft.metadata.id.clone();
    fake.proton.mock_label_messages(&LabelId::trash(), vec![id.clone()]).await;
    fake.proton.mock_unlabel_messages(&LabelId::trash(), vec![id.clone()], vec![]).await;
    fake.proton.mock_label_messages(&LabelId::drafts(), vec![id.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");
    open.save(&written("Notes")).await.expect("queued").done(WAIT).await.expect("saved");
    let local = open.id().await.expect("its ID");

    let places = account.places().await.expect("the places");
    let drafts = places.system.iter().find(|place| place.kind == Kind::Drafts).expect("Drafts");
    assert_eq!(drafts.name, "Drafts", "Proton's Drafts folder, not All Drafts");
    let trash = places.system.iter().find(|place| place.kind == Kind::Trash).expect("Trash").id;
    let kinds = |kept: Vec<cera_core::actions::Kept>| kept.into_iter().map(|kept| kept.kind).collect::<Vec<_>>();
    assert_eq!(kinds(account.kept_in(false, local).await.expect("the store").expect("held")), [Kind::Drafts]);

    let mut moved = account.act(Act::MoveTo(trash), &[local]).await.expect("moved");
    let back = moved.take_back().expect("a move can be taken back");
    moved.done(WAIT).await.expect("Proton has it");
    assert_eq!(kinds(account.kept_in(false, local).await.expect("the store").expect("held")), [Kind::Trash], "out of Drafts");

    account.undoable(&back).await.expect("still in Trash");
    account.take_back(back).await.expect("taken back");
    crate::actions::asked(&fake, "/mail/v4/messages/label", 2).await;
    assert_eq!(kinds(account.kept_in(false, local).await.expect("the store").expect("held")), [Kind::Drafts], "back in Drafts");
}

/// Sent the same way: under Proton's "Keep messages in Sent" the SDK lists All Sent, a label Proton keeps on a sent
/// message moved to Trash. Cera's Sent is Proton's Sent folder: a sent message moved to Trash leaves it (one request,
/// the web app's move), Undo puts it back, and Delete Forever… is offered there as in Proton's web app.
#[tokio::test(flavor = "multi_thread")]
async fn a_sent_message_moved_to_trash_leaves_sent_and_undo_puts_it_back() {
    use cera_core::actions::Act;
    use cera_core::places::Kind;
    use mail_api::services::proton::response_data::{MessageCount, MessageFlags, ShowMoved};
    use mail_common::test_utils::init::Params;
    use mail_common::test_utils::message_body::{message_body_test_mail_settings, message_body_test_params};

    let mut settings = message_body_test_mail_settings();
    settings.show_moved = ShowMoved::KeepBoth;
    let mut sent = crate::views::inbox_message("m-sent", "Minutes", 1_700_000_000, false);
    sent.label_ids = vec![LabelId::sent(), LabelId::all_sent(), LabelId::all_mail()];
    sent.flags = MessageFlags::SENT;
    let params = Params {
        mail_settings: Some(settings),
        message_count: vec![MessageCount { label_id: LabelId::sent(), total: 1, unread: 0 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::sent()).respond_with(vec![sent.clone()]).await;
    fake.proton.mock_label_messages(&LabelId::trash(), vec![sent.id.clone()]).await;
    fake.proton.mock_unlabel_messages(&LabelId::trash(), vec![sent.id.clone()], vec![]).await;
    fake.proton.mock_label_messages(&LabelId::sent(), vec![sent.id.clone()]).await;
    let (_core, account) = fake.sign_in().await;

    let places = account.places().await.expect("the places");
    let sent_place = places.system.iter().find(|place| place.kind == Kind::Sent).expect("Sent");
    assert_eq!(sent_place.name, "Sent", "Proton's Sent folder, not All Sent");
    let trash = places.system.iter().find(|place| place.kind == Kind::Trash).expect("Trash").id;
    let rows = account.messages(sent_place.id, 10, WAIT).await.expect("Sent's rows");
    assert_eq!(rows.iter().map(|row| row.subject.as_str()).collect::<Vec<_>>(), ["Minutes"]);
    let local = rows[0].id;
    let kinds = |kept: Vec<cera_core::actions::Kept>| kept.into_iter().map(|kept| kept.kind).collect::<Vec<_>>();
    assert_eq!(kinds(account.kept_in(false, local).await.expect("the store").expect("held")), [Kind::Sent]);

    // The list's own prefetch of the message (the SDK's action queue, after `messages`) is no part of the move: it is
    // waited for, and the SDK's background work let settle, before the move's requests are counted. Under load it
    // came after `before` and was counted as the move's (a gate, 2026-12-29).
    fake.waits_for("the listing's prefetch", crate::files::body_fetched).await;
    let before = fake.settled_count().await;
    let mut moved = account.act(Act::MoveTo(trash), &[local]).await.expect("moved");
    let back = moved.take_back().expect("a move can be taken back");
    moved.done(WAIT).await.expect("Proton has it");
    assert_eq!(fake.requests("PUT", "/mail/v4/messages/label").await.len(), 1, "the web app's one request");
    assert_eq!(kinds(account.kept_in(false, local).await.expect("the store").expect("held")), [Kind::Trash], "out of Sent");

    account.take_back(back).await.expect("taken back");
    crate::actions::asked(&fake, "/mail/v4/messages/label", 2).await;
    assert_eq!(kinds(account.kept_in(false, local).await.expect("the store").expect("held")), [Kind::Sent], "back in Sent");
    let after = fake.server().received_requests().await.expect("recorded").len();
    assert!(after - before <= 3, "the move and its undo, nothing more: {} requests", after - before);
    assert!(cera_core::commands::DELETES_FOREVER.contains(&Kind::Sent) && cera_core::commands::DELETES_FOREVER.contains(&Kind::Drafts));
}

/// In an account that reads in conversations, Drafts and Sent list single messages, as Proton's apps list them: Move to
/// Trash on a reply's draft moved its whole conversation, the mail received in it too. The Inbox lists conversations.
#[tokio::test(flavor = "multi_thread")]
async fn drafts_and_sent_list_single_messages_in_conversation_mode() {
    use cera_core::places::Kind;
    use mail_api::services::proton::response_data::{ShowMoved, ViewMode};
    use mail_common::test_utils::init::Params;
    use mail_common::test_utils::message_body::{message_body_test_mail_settings, message_body_test_params};

    for show_moved in [ShowMoved::DoNotKeep, ShowMoved::KeepBoth] {
        let mut settings = message_body_test_mail_settings();
        settings.view_mode = ViewMode::Conversations;
        settings.show_moved = show_moved;
        let fake = FakeProton::with(Params { mail_settings: Some(settings), ..message_body_test_params() }).await;
        let (_core, account) = fake.sign_in().await;
        let places = account.places().await.expect("the places");
        let id = |kind: Kind| places.system.iter().find(|place| place.kind == kind).expect("the place").id;
        assert!(account.lists_conversations(id(Kind::Inbox)).await.expect("the store"), "the Inbox in conversations");
        assert!(!account.lists_conversations(id(Kind::Drafts)).await.expect("the store"), "Drafts as messages");
        assert!(!account.lists_conversations(id(Kind::Sent)).await.expect("the store"), "Sent as messages");
    }
}
