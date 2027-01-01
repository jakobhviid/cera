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

/// A domain the person wrote to is known, but drawing its row fetches no website icon: the icons' own fill does
/// (`tests/core/site_icons.rs`), so a row shows initials until one is kept, and the person's history is asked once.
#[tokio::test(flavor = "multi_thread")]
async fn a_known_domains_row_fetches_no_website_icon() {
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
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");

    for _ in 0..2 {
        let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("the message is kept");
        assert_eq!(picture.source, Source::Initials);
    }
    assert!(fake.requests("GET", "/core/v4/images").await.is_empty(), "no icon fetched for a row");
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

/// A contact's photo kept after its row was drawn (the contacts' fill bringing its card, as on a first start, or a
/// contact's event) shows once the window says the contacts changed (`OpenAccount::contacts_changed`, which the
/// window calls when the contacts' watch rings): what the pictures read of the contacts is read again, from the store.
/// Before, the row kept its initials for minutes (the 2.1.0 report: no contact photos at all).
#[tokio::test(flavor = "multi_thread")]
async fn a_contacts_photo_kept_after_its_row_was_drawn_shows_once_the_contacts_change() {
    use mail_api::services::proton::response_data::MessageCount;
    let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 0\r\nEMAIL:friend@shop.dk\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AEA\r\nEND:VCARD\r\n";
    let params = Params { message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }], ..message_body_test_params() };
    // Two cards, so the fill takes Proton's page, which carries each contact's addresses (the fake's own fetch of one
    // contact carries none).
    let other = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 1\r\nEND:VCARD\r\n";
    let fake = crate::contacts::contacts_with_cards_in(params, vec![card.to_owned(), other.to_owned()]).await;
    fake.proton
        .mock_get_messages()
        .given_label_id(&LabelId::inbox())
        .respond_with(vec![inbox_message("m-1", "friend@shop.dk", 1_700_000_100, checked())])
        .await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let drawn = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(drawn.source, Source::Initials, "no card kept yet");

    account.fill_contact_cards(Duration::ZERO).await.expect("the cards filled");
    let stale = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(stale.source, Source::Initials, "read a moment ago, so not read again by itself");
    let before = fake.server().received_requests().await.expect("recorded").len();
    account.contacts_changed();
    let shown = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(shown.source, Source::Contact);
    assert_eq!(shown.image.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00][..]));
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "read from the store");
}

/// A contact of another open account gives a sender their photo as their card gives their name (the merged Inbox): the
/// sender's mail came to an account that has no card for them, and the photo of the card in the other account shows,
/// read from that account's store alone. Mail that failed its check gets none, as for an own contact; an account's
/// own contact comes first, and a contact there with no photo keeps the other account's from giving one (the picture
/// comes from the card that names them).
#[tokio::test(flavor = "multi_thread")]
async fn a_contacts_photo_in_another_account_shows_on_the_senders_mail_here() {
    use mail_api::services::proton::response_data::MessageCount;
    let jpeg = |address: &str| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Friend\r\nEMAIL:{address}\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AEA\r\nEND:VCARD\r\n");
    // The account with the card, filled as the contacts' fill does.
    let params = Params { message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 0, unread: 0 }], ..message_body_test_params() };
    let with_card = crate::contacts::contacts_with_cards_in(params, vec![jpeg("friend@shop.dk"), jpeg("spoof@shop.dk")]).await;
    // The account the mail came to: no card for the sender.
    let fake = inbox_with(vec![
        // Newest first, as Proton answers.
        inbox_message("m-2", "spoof@shop.dk", 1_700_000_200, MessageFlags::RECEIVED),
        inbox_message("m-1", "friend@shop.dk", 1_700_000_100, checked()),
    ])
    .await;
    let (_core_a, a) = fake.sign_in().await;
    let rows = a.inbox(10, WAIT).await.expect("the inbox");
    let (_core_b, b) = with_card.sign_in().await;
    b.fill_contact_cards(Duration::ZERO).await.expect("the cards filled");
    let passed = rows.iter().find(|row| row.time == 1_700_000_100).expect("the checked message");
    let failed = rows.iter().find(|row| row.time == 1_700_000_200).expect("the unchecked message");
    assert_eq!(a.sender_picture(passed, false).await.expect("a picture").expect("kept").source, Source::Initials, "alone, no card here");

    let (asked_a, asked_b) = (fake.server().received_requests().await.expect("recorded").len(), with_card.server().received_requests().await.expect("recorded").len());
    let shown = a.sender_picture_among(passed, false, &[&a, &b]).await.expect("a picture").expect("kept");
    assert_eq!(shown.source, Source::Contact, "the card in the other account gives the picture");
    assert_eq!(shown.image.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00][..]));
    let unchecked = a.sender_picture_among(failed, false, &[&a, &b]).await.expect("a picture").expect("kept");
    assert_eq!(unchecked.source, Source::Initials, "mail that failed its check gets no contact's picture, whichever account");
    assert_eq!(
        (fake.server().received_requests().await.expect("recorded").len(), with_card.server().received_requests().await.expect("recorded").len()),
        (asked_a, asked_b),
        "read from the stores: neither Proton was asked"
    );

    // An account whose own card for the sender has no photo: that card names them, so no photo is taken from another.
    let plain = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Friend\r\nEMAIL:friend@shop.dk\r\nEND:VCARD\r\n".to_owned();
    let params = Params { message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }], ..message_body_test_params() };
    let own_card = crate::contacts::contacts_with_cards_in(params, vec![plain, "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 1\r\nEND:VCARD\r\n".to_owned()]).await;
    own_card.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![inbox_message("m-1", "friend@shop.dk", 1_700_000_100, checked())]).await;
    let (_core_c, c) = own_card.sign_in().await;
    let rows = c.inbox(10, WAIT).await.expect("the inbox");
    c.fill_contact_cards(Duration::ZERO).await.expect("the cards filled");
    c.contacts_changed();
    let named = c.sender_picture_among(&rows[0], false, &[&c, &b]).await.expect("a picture").expect("kept");
    assert_ne!(named.source, Source::Contact, "the card that names them has no photo, and the other account's is not taken");
}

/// Save Contacts In: a sender's photo is looked for in the account chosen first (`cera_core::save_in::lookup_order`, tested
/// there with accounts that differ; the fake Protons here all share one user ID). A chosen account that is not open leaves
/// the order as it was, and asking for a photo in either order asks Proton nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_account_that_is_not_open_leaves_the_photos_order_and_asks_nothing() {
    use mail_api::services::proton::response_data::MessageCount;
    let jpeg = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Friend\r\nEMAIL:friend@shop.dk\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AEA\r\nEND:VCARD\r\n".to_owned();
    let params = Params { message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 0, unread: 0 }], ..message_body_test_params() };
    let private = crate::contacts::contacts_with_cards_in(params, vec![jpeg.clone(), jpeg.replace("friend@", "spoof@")]).await;
    let fake = inbox_with(vec![inbox_message("m-1", "friend@shop.dk", 1_700_000_100, checked())]).await;
    let (_core_w, w) = fake.sign_in().await;
    let rows = w.inbox(10, WAIT).await.expect("the inbox");
    let (_core_p, p) = private.sign_in().await;
    p.fill_contact_cards(Duration::ZERO).await.expect("the cards filled");
    // What the accounts' opening goes on to ask (the listing's prefetch of the body, the event loops' first polls) is
    // part of opening them, not of what the lookups below ask, and a loaded machine makes it after the sign-in returns.
    fake.waits_for("the body's prefetch", crate::files::body_fetched).await;
    fake.waits_for_first_polls().await;
    private.waits_for_first_polls().await;
    let (asked_w, asked_p) = (fake.server().received_requests().await.expect("recorded").len(), private.server().received_requests().await.expect("recorded").len());

    let today = w.sender_picture_among(&rows[0], false, &[&w, &p]).await.expect("a picture").expect("kept");
    assert_eq!(today.source, Source::Contact, "the card in the other account gives the photo");
    let gone = w.sender_picture_in(&rows[0], false, &[&w, &p], Some("not-open")).await.expect("a picture").expect("kept");
    assert_eq!((gone.source, gone.image), (today.source, today.image), "a chosen account that is not open changes nothing");
    let none = w.sender_picture_in(&rows[0], false, &[&w, &p], None).await.expect("a picture").expect("kept");
    assert_eq!(none.source, Source::Contact);
    assert_eq!(
        (fake.server().received_requests().await.expect("recorded").len(), private.server().received_requests().await.expect("recorded").len()),
        (asked_w, asked_p),
        "read from the stores: neither Proton was asked"
    );
}

/// Save Contacts In, with two accounts that differ (`FakeProton::with_user`): the account chosen is read first and its
/// card's photo is the sender's, whichever account the mail came to; with none chosen the account the mail came to
/// answers first, as it did before. Asking for either asks Proton nothing (a read from the stores).
#[tokio::test(flavor = "multi_thread")]
async fn the_account_chosen_in_save_contacts_in_wins_over_the_account_the_mail_came_to() {
    use mail_api::services::proton::response_data::MessageCount;
    let card = |photo: &str| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Friend\r\nEMAIL:friend@shop.dk\r\nPHOTO;ENCODING=b;TYPE=JPEG:{photo}\r\nEND:VCARD\r\n");
    // A second contact, so that the cards are filled by the page (one contact alone is fetched one by one).
    let filler = || "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 1\r\nEND:VCARD\r\n".to_owned();
    let (met_photo, chosen_photo) = ("/9j/4AEA", "/9j/4AEB");
    let params = || Params { message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }], ..message_body_test_params() };
    let met = crate::contacts::contacts_with_cards_as(Some(crate::bond::PRIVATE), params(), vec![card(met_photo), filler()]).await;
    met.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![inbox_message("m-1", "friend@shop.dk", 1_700_000_100, checked())]).await;
    let chosen = crate::contacts::contacts_with_cards_as(Some(crate::bond::WORK), params(), vec![card(chosen_photo), filler()]).await;
    let (_core_m, m) = met.sign_in().await;
    let rows = m.inbox(10, WAIT).await.expect("the inbox");
    let (_core_c, c) = chosen.sign_in().await;
    assert_ne!(m.user_id, c.user_id, "two accounts, told apart");
    for account in [&m, &c] {
        account.fill_contact_cards(Duration::ZERO).await.expect("the cards filled");
        account.contacts_changed();
    }
    met.waits_for_first_polls().await;
    chosen.waits_for_first_polls().await;
    let asked = || async { (met.server().received_requests().await.expect("recorded").len(), chosen.server().received_requests().await.expect("recorded").len()) };
    let before = asked().await;

    let image = |picture: cera_core::senders::SenderPicture| picture.image.unwrap_or_else(|| panic!("a photo, from {:?}", picture.source));
    let as_it_was = image(m.sender_picture_in(&rows[0], false, &[&m, &c], None).await.expect("a picture").expect("kept"));
    let by_choice = image(m.sender_picture_in(&rows[0], false, &[&m, &c], Some(c.user_id.as_str())).await.expect("a picture").expect("kept"));
    let by_the_other = image(m.sender_picture_in(&rows[0], false, &[&m, &c], Some(m.user_id.as_str())).await.expect("a picture").expect("kept"));
    assert_eq!(as_it_was, [0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00], "no choice: the account the mail came to answers first");
    assert_eq!(by_choice, [0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x01], "the chosen account's photo, though the mail came to the other");
    assert_eq!(by_the_other, as_it_was, "choosing the account the mail came to is the order as it was");
    assert_eq!(asked().await, before, "read from the stores: neither Proton was asked");
}

/// The searches of the person's history Proton was asked for: sent mail to a domain, or mail from it.
pub(crate) async fn history_searches(fake: &FakeProton) -> usize {
    let searches = fake.requests("GET", "/mail/v4/messages").await;
    searches.iter().filter(|request| request.url.query_pairs().any(|(name, _)| name == "To" || name == "From")).count()
}

/// A domain whose earlier mail on this computer passed its check is known from the store, with no search of the
/// person's history at Proton; its first message here, with none before it, is asked of Proton as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_domain_with_earlier_checked_mail_here_is_known_without_asking_proton() {
    use cera_core::senders::{Knowing, Why};
    use cera_core::site_icons::Kept;
    let fake = inbox_with(vec![
        inbox_message("m-2", "news@info.shop.dk", 1_700_000_100, checked()),
        inbox_message("m-1", "orders@shop.dk", 1_700_000_000, checked()),
    ])
    .await;
    fake.proton.mock_get_images_logo("news@info.shop.dk", Vec::new()).await;
    let none = GetMessagesResponse { messages: Vec::new(), tasks_running: RunningTasks::none(), stale: false, total: 0 };
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(none))
        .with_priority(10)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let newest = row_from(&rows, "news@info.shop.dk");

    let (org, source, why) = account.why_picture(newest.id, false).await.expect("a picture").expect("kept");
    assert_eq!(org.as_deref(), Some("shop.dk"), "judged by its organisation");
    assert_eq!(source, Source::Initials, "no icon kept yet");
    assert_eq!(why, Why::Site { kept: Kept::Nothing, known: Knowing::Store });
    assert_eq!(history_searches(&fake).await, 0, "known from the store: Proton not asked");
    let words = why.to_string();
    assert!(words.contains("not searched yet") && !words.contains('@'), "{words}");
}

/// Each reason a sender shows initials is named, and never with the address.
#[tokio::test(flavor = "multi_thread")]
async fn why_a_sender_has_no_picture_is_named() {
    use cera_core::senders::{Knowing, Unchecked, Why};
    let fake = inbox_with(vec![
        inbox_message("m-3", "hello@stranger.dk", 1_700_000_300, checked()),
        inbox_message("m-2", "hello@unchecked.dk", 1_700_000_200, MessageFlags::RECEIVED),
        inbox_message("m-1", "friend@gmail.com", 1_700_000_100, checked()),
    ])
    .await;
    for from in ["hello@stranger.dk", "friend@gmail.com"] {
        fake.proton.mock_get_images_logo(from, Vec::new()).await;
    }
    let none = GetMessagesResponse { messages: Vec::new(), tasks_running: RunningTasks::none(), stale: false, total: 0 };
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(none))
        .with_priority(10)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let why = |from: &'static str| {
        let account = &account;
        let rows = &rows;
        async move { account.why_picture(row_from(rows, from).id, false).await.expect("a picture").expect("kept").2 }
    };
    assert_eq!(why("hello@unchecked.dk").await, Why::Unchecked(Unchecked::NoPass));
    assert_eq!(why("friend@gmail.com").await, Why::Shared { avatar: false });
    let stranger = why("hello@stranger.dk").await;
    assert!(matches!(stranger, Why::NotKnown(Knowing::No { earlier: 0, .. })), "{stranger:?}");
    assert!(stranger.to_string().contains("asked again after"), "{stranger}");
    assert!(account.why_picture(999_999, false).await.expect("an answer").is_none(), "not in the store");
}
