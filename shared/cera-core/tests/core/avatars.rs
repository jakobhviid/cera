//! Pictures from Gravatar and Libravatar (`cera_core::avatars`) against a fake Proton and a fake Libravatar: one ask
//! per address, none with the setting off, none for a sender whose mail did not pass its check, was spam, is at
//! Proton, or is new to the person; and what is kept is shown in the picture order and removed when turned off.

use std::time::Duration;

use cera_core::avatars::{self, hash};
use cera_core::mail::MessageRow;
use cera_core::senders::Source;
use mail_api::services::proton::response_data::MessageFlags;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::senders::{checked, inbox_message, inbox_with};

const WAIT: Duration = Duration::from_secs(10);
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nJane's own picture";

/// A fake Libravatar: `friend@gmail.com` has a picture, everyone else none (a 404, as `d=404` asks).
async fn libravatar() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/avatar/{}", hash("friend@gmail.com"))))
        .respond_with(ResponseTemplate::new(200).set_body_raw(PNG.to_vec(), "image/png"))
        .mount(&server)
        .await;
    server
}

/// The hashes Libravatar was asked for, in order.
async fn asked(server: &MockServer) -> Vec<String> {
    let requests = server.received_requests().await.unwrap_or_default();
    requests.iter().map(|request| request.url.path().trim_start_matches("/avatar/").to_owned()).collect()
}

fn row_from<'a>(rows: &'a [MessageRow], from: &str) -> &'a MessageRow {
    rows.iter().find(|row| row.from == from).expect("the row")
}

#[tokio::test(flavor = "multi_thread")]
async fn each_known_checked_sender_is_asked_once_and_none_else() {
    // Marked spam by Proton's filter, left in the Inbox.
    let spam = inbox_message("m-spam-2", "phish@gmail.com", 1_700_000_900, checked() | MessageFlags::SPAM_AUTO);
    let spam_before = inbox_message("m-spam-1", "phish@gmail.com", 1_600_000_900, checked() | MessageFlags::SPAM_AUTO);
    let mut proton = inbox_message("m-proton-2", "someone@proton.me", 1_700_000_800, MessageFlags::RECEIVED | MessageFlags::PROTON);
    proton.sender.is_proton = true;
    let mut proton_before = inbox_message("m-proton-1", "someone@proton.me", 1_600_000_800, MessageFlags::RECEIVED | MessageFlags::PROTON);
    proton_before.sender.is_proton = true;
    let fake = inbox_with(vec![
        // Newest first, as Proton answers.
        spam,
        proton,
        inbox_message("m-friend-2", "friend@gmail.com", 1_700_000_700, checked()),
        inbox_message("m-none-2", "nobody@gmail.com", 1_700_000_600, checked()),
        inbox_message("m-unchecked-2", "unchecked@gmail.com", 1_700_000_500, MessageFlags::RECEIVED),
        inbox_message("m-stranger", "stranger@gmail.com", 1_700_000_400, checked()),
        spam_before,
        proton_before,
        inbox_message("m-friend-1", "friend@gmail.com", 1_600_000_700, checked()),
        inbox_message("m-none-1", "nobody@gmail.com", 1_600_000_600, checked()),
        inbox_message("m-unchecked-1", "unchecked@gmail.com", 1_600_000_500, MessageFlags::RECEIVED),
    ])
    .await;
    fake.proton.mock_get_images_logo("friend@gmail.com", Vec::new()).await;
    let service = libravatar().await;
    let (core, account) = fake.sign_in().await;
    core.avatars().set_service(&service.uri());
    let rows = account.inbox(20, WAIT).await.expect("the inbox");

    // Off, as it starts: nothing asked, nothing shown.
    let filled = account.fill_sender_avatars(Duration::ZERO).await.expect("a fill");
    assert_eq!(filled.asked, 0);
    assert!(asked(&service).await.is_empty(), "nothing asked with the setting off");
    let friend = row_from(&rows, "friend@gmail.com");
    let picture = account.sender_picture(friend, false).await.expect("a picture").expect("the message is kept");
    assert_eq!(picture.source, Source::Initials);

    // On: the two senders one knows whose mail passed its check, once each.
    core.avatars().set_on(true);
    let filled = account.fill_sender_avatars(Duration::ZERO).await.expect("a fill");
    assert_eq!((filled.asked, filled.pictures), (2, 1));
    let mut wanted = vec![hash("friend@gmail.com"), hash("nobody@gmail.com")];
    wanted.sort();
    let mut got = asked(&service).await;
    got.sort();
    assert_eq!(got, wanted, "not the spam, the Proton, the unchecked or the new sender");
    let requests = service.received_requests().await.unwrap_or_default();
    for request in &requests {
        let query = request.url.query().unwrap_or_default();
        assert!(query.contains("d=404") && query.contains(&format!("s={}", avatars::SIZE)), "{query}");
    }

    // Kept, a picture and a "none": the next fill asks nothing.
    let filled = account.fill_sender_avatars(Duration::ZERO).await.expect("a fill");
    assert_eq!(filled.asked, 0);
    assert_eq!(asked(&service).await.len(), 2, "one ask per address");

    // Shown plainly, never verified; reading it asks nothing.
    let picture = account.sender_picture(friend, false).await.expect("a picture").expect("the message is kept");
    assert_eq!(picture.source, Source::Avatar);
    assert_eq!(picture.image.as_deref(), Some(PNG));
    assert!(!picture.verified());
    let stranger = row_from(&rows, "stranger@gmail.com");
    let picture = account.sender_picture(stranger, false).await.expect("a picture").expect("the message is kept");
    assert_eq!(picture.source, Source::Initials, "a first message shows initials");
    assert_eq!(asked(&service).await.len(), 2, "a row never asks");

    // Off: nothing more asked, and what was fetched is gone.
    core.avatars().set_on(false);
    let picture = account.sender_picture(friend, false).await.expect("a picture").expect("the message is kept");
    assert_eq!(picture.source, Source::Initials);
    core.avatars().set_on(true);
    assert!(core.avatars().kept_picture("friend@gmail.com").is_none(), "removed when turned off");
}

/// A service that fails stops the fill and keeps nothing, so the next asks again.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_service_keeps_nothing() {
    let fake = inbox_with(vec![
        inbox_message("m-2", "friend@gmail.com", 1_700_000_700, checked()),
        inbox_message("m-1", "friend@gmail.com", 1_600_000_700, checked()),
    ])
    .await;
    let service = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(503)).mount(&service).await;
    let (core, account) = fake.sign_in().await;
    account.inbox(20, WAIT).await.expect("the inbox");
    core.avatars().set_service(&service.uri());
    core.avatars().set_on(true);
    for _ in 0..2 {
        let filled = account.fill_sender_avatars(Duration::ZERO).await.expect("a fill");
        assert_eq!((filled.asked, filled.pictures), (1, 0));
    }
    assert!(core.avatars().kept_picture("friend@gmail.com").is_none());
}
