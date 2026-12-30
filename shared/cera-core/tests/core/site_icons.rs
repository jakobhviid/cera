//! Website icons (`cera_core::site_icons`) against a fake Proton and a fake web: a known domain's icon read from its
//! home page's declarations by the fill, never from the sender's own host, never when a row is drawn or a message
//! opened; the fallback through Proton's image proxy only when the site refuses or declares nothing; a "none" kept;
//! nothing at all with the switch off.

use std::time::Duration;

use cera_core::core::{Core, OpenAccount};
use cera_core::mail::MessageRow;
use cera_core::senders::Source;
use mail_api::services::proton::prelude::RunningTasks;
use mail_api::services::proton::response_data::{MessageFlags, MessageMetadata, MessageRecipient};
use mail_api::services::proton::responses::GetMessagesResponse;
use mail_common::datatypes::SystemLabelId as _;
use mail_core_api::services::proton::LabelId;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::common::FakeProton;
use crate::senders::{checked, inbox_message, inbox_with};

const WAIT: Duration = Duration::from_secs(10);
/// No pause between a fill's requests in the tests.
const NO_GAP: Duration = Duration::ZERO;
pub(crate) const ICON: &[u8] = b"\x89PNG\r\n\x1a\nshop.dk's icon";
const SERVICE_ICON: &[u8] = b"\x89PNG\r\n\x1a\nDuckDuckGo's copy";

/// A page that declares its icon on another host, as a Shopify shop's does.
const PAGE: &str = r#"<!doctype html><html><head><title>Shop</title>
    <link rel="icon" sizes="32x32" href="/favicon-32x32.png">
    <link rel="apple-touch-icon" href="https://cdn.example/files/shop-icon.png?width=180">
    </head><body>…</body></html>"#;

/// An inbox with mail from `senders` (each `local@host`), all checked, newest first, and the person's sent mail to
/// shop.dk, so shop.dk is a domain they know once a row has asked.
pub(crate) async fn shop_mail(senders: &[&str]) -> FakeProton {
    let messages: Vec<MessageMetadata> = senders
        .iter()
        .enumerate()
        .map(|(n, from)| inbox_message(&format!("m-{n:02}"), from, 1_700_000_000 - n as u64 * 60, checked()))
        .collect();
    let fake = inbox_with(messages).await;
    for from in senders {
        fake.proton.mock_get_images_logo(from, Vec::new()).await;
    }
    let mut wrote = inbox_message("m-sent", "me@example.com", 1_600_000_000, MessageFlags::SENT);
    wrote.label_ids = vec![LabelId::all_sent()];
    wrote.to_list = vec![MessageRecipient { address: "orders@shop.dk".into(), ..MessageRecipient::default() }];
    let answer = GetMessagesResponse { messages: vec![wrote], tasks_running: RunningTasks::none(), stale: false, total: 1 };
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("LabelID[0]", LabelId::all_sent().to_string()))
        .and(query_param("To", "shop.dk"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .mount(fake.server())
        .await;
    fake
}

/// A fake web: shop.dk's page at `status` with `page`, and the icon it declares on cdn.example.
pub(crate) async fn web(status: u16, page: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/shop.dk/"))
        .respond_with(ResponseTemplate::new(status).set_body_raw(page.as_bytes().to_vec(), "text/html"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/cdn.example/files/shop-icon.png"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(ICON.to_vec(), "image/png"))
        .mount(&server)
        .await;
    server
}

/// What the fake web was asked, as `host/path`.
pub(crate) async fn asked(web: &MockServer) -> Vec<String> {
    let requests = web.received_requests().await.unwrap_or_default();
    requests.iter().map(|request| request.url.path().trim_start_matches('/').to_owned()).collect()
}

/// Signs in with the website icons asking `web`, and draws each inbox row once, so the domains the person knows are
/// known (Proton is asked that, as a row is drawn).
pub(crate) async fn signed_in(fake: &FakeProton, web: &MockServer) -> (Core, OpenAccount, Vec<MessageRow>) {
    let (core, account) = fake.sign_in().await;
    core.site_icons().set_web(&web.uri());
    let rows = account.inbox(30, WAIT).await.expect("the inbox");
    for row in &rows {
        account.sender_picture(row, false).await.expect("a picture");
    }
    (core, account, rows)
}

/// The fill reads shop.dk's page and the icon it declares, largest first, and keeps it: the row then shows it, plainly.
/// Never the sender's own host (`mail.shop.dk`); nothing of Proton for it; the next fill asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_known_domains_declared_icon_is_read_from_its_page_and_kept() {
    let fake = shop_mail(&["news@mail.shop.dk"]).await;
    let web = web(200, PAGE).await;
    let (_core, account, rows) = signed_in(&fake, &web).await;
    assert!(asked(&web).await.is_empty(), "drawing a row asks no website");

    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!((filled.searched, filled.icons), (1, 1));
    assert_eq!(asked(&web).await, ["shop.dk/", "cdn.example/files/shop-icon.png"]);
    assert!(fake.requests("GET", "/core/v4/images").await.is_empty(), "no fallback for a site that answered");

    let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(picture.source, Source::Site);
    assert_eq!(picture.image.as_deref(), Some(ICON));
    assert!(!picture.verified(), "a website icon is shown plainly");

    let again = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!(again.searched, 0);
    assert_eq!(asked(&web).await.len(), 2, "kept: asked once");
}

/// A site that refuses (bot protection) gets DuckDuckGo's copy, through Proton's image proxy alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusing_site_falls_back_to_the_service_through_proton() {
    let fake = shop_mail(&["news@shop.dk"]).await;
    fake.proton.mock_proxy_img("https://icons.duckduckgo.com/ip3/shop.dk.ico", SERVICE_ICON.to_vec(), "image/png").await;
    let web = web(403, "Forbidden").await;
    let (_core, account, rows) = signed_in(&fake, &web).await;

    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!(filled.icons, 1);
    let asked = asked(&web).await;
    assert!(asked.iter().all(|request| !request.contains("duckduckgo")), "the service is never asked from here: {asked:?}");
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), 1, "the service once, through Proton");
    let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(picture.image.as_deref(), Some(SERVICE_ICON));
}

/// Off: neither a website nor the service is asked, and what was kept is removed, so the row shows initials.
#[tokio::test(flavor = "multi_thread")]
async fn off_asks_nothing_and_removes_what_was_kept() {
    let fake = shop_mail(&["news@shop.dk"]).await;
    let web = web(200, PAGE).await;
    let (core, account, rows) = signed_in(&fake, &web).await;
    account.fill_website_icons(NO_GAP).await.expect("the fill");
    let asked_on = asked(&web).await.len();
    core.site_icons().set_on(false);

    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!(filled.searched, 0);
    assert_eq!(asked(&web).await.len(), asked_on, "no website asked while off");
    assert!(fake.requests("GET", "/core/v4/images").await.is_empty());
    let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(picture.source, Source::Initials, "what was kept is gone");
}

/// A domain the person does not know, or mail that did not pass its check, is never searched.
#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_or_unchecked_domain_is_never_searched() {
    let fake = inbox_with(vec![
        inbox_message("m-2", "hello@stranger.dk", 1_700_000_100, checked()),
        inbox_message("m-1", "hello@unchecked.dk", 1_700_000_000, MessageFlags::RECEIVED),
    ])
    .await;
    fake.proton.mock_get_images_logo("hello@stranger.dk", Vec::new()).await;
    let none = GetMessagesResponse { messages: Vec::new(), tasks_running: RunningTasks::none(), stale: false, total: 0 };
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(none))
        .with_priority(10)
        .mount(fake.server())
        .await;
    let web = web(200, PAGE).await;
    let (_core, account, _) = signed_in(&fake, &web).await;
    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!(filled.searched, 0);
    assert!(asked(&web).await.is_empty());
}

/// EWII's home page's head as it was (2026-12-30, `https://www.ewii.dk/privat/`, after a 301 from ewii.dk and another
/// from www.ewii.dk): a `shortcut icon` typed PNG that is an `.ico`, Apple's sizes and PNG icons, each with a query.
const EWII_HEAD: &str = r#"<!DOCTYPE html><html lang="da"><head><meta charset="utf-8" /><title>EWII - Privat</title>
    <link rel="shortcut icon" type="image/png" href="/Static/Favicon/favicon.ico?v-504911232000000000" />
    <link rel="apple-touch-icon" sizes="57x57" href="/Static/Favicon/Favicon_EWII_CVI_2021_57x57_px.png?v-504911232000000000">
    <link rel="apple-touch-icon" sizes="180x180" href="/Static/Favicon/Favicon_EWII_CVI_2021_180x180_px.png?v-504911232000000000">
    <link rel="icon" type="image/png" sizes="192x192" href="/Static/Favicon/Favicon_EWII_CVI_2021_192x192_px.png?v-504911232000000000">
    <link rel="icon" type="image/png" sizes="32x32" href="/Static/Favicon/Favicon_EWII_CVI_2021_32x32_px.png?v-504911232000000000">
    </head><body>"#;
const EWII_ICON: &[u8] = b"\x89PNG\r\n\x1a\nEWII's 192";

/// A message from `from` at `time`, checked or not.
fn from_at(id: &str, from: &str, time: u64, flags: MessageFlags) -> MessageMetadata {
    inbox_message(id, from, time, flags)
}

/// EWII (the maintainer's report, 2026-12-29): a sender of many years, its mail through a mailing service's
/// subdomain (`info.ewii.dk`), never written to. Its oldest mail predates its domain's DMARC record and passed no check,
/// so the oldest page of earlier mail, which Cera read, found none checked and the domain was never known. The newest
/// page is read now, the domain is known, and the fill reads its page through both redirects and keeps its 192 icon.
#[tokio::test(flavor = "multi_thread")]
async fn a_sender_of_many_years_whose_oldest_mail_passed_no_check_gets_its_icon() {
    use cera_core::senders::{Knowing, Why};
    use cera_core::site_icons::Kept;
    let now = 1_767_000_000;
    let fake = inbox_with(vec![from_at("m-ewii", "noreply@info.ewii.dk", now, checked())]).await;
    fake.proton.mock_get_images_logo("noreply@info.ewii.dk", Vec::new()).await;
    let page = |messages: Vec<MessageMetadata>| {
        let total = messages.len() as u64;
        ResponseTemplate::new(200).set_body_json(GetMessagesResponse { messages, tasks_running: RunningTasks::none(), stale: false, total })
    };
    // The oldest page: from 2015, before the domain's DMARC record, no check passed.
    let oldest = (0..25).map(|n| from_at(&format!("old-{n}"), "kundeservice@ewii.dk", 1_430_000_000 + n * 86_400, MessageFlags::RECEIVED)).collect();
    // The newest page before this one: last month's bill, checked.
    let newest = vec![from_at("bill", "noreply@info.ewii.dk", now - 30 * 86_400, checked())];
    for (desc, answer) in [("0", oldest), ("1", newest)] {
        Mock::given(method("GET"))
            .and(path("/api/mail/v4/messages"))
            .and(query_param("From", "ewii.dk"))
            .and(query_param("Desc", desc))
            .respond_with(page(answer))
            .mount(fake.server())
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("To", "ewii.dk"))
        .respond_with(page(Vec::new()))
        .mount(fake.server())
        .await;

    let web = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ewii.dk/"))
        .respond_with(ResponseTemplate::new(301).insert_header("Location", format!("{}/www.ewii.dk/", web.uri())))
        .mount(&web)
        .await;
    Mock::given(method("GET"))
        .and(path("/www.ewii.dk/"))
        .respond_with(ResponseTemplate::new(301).insert_header("Location", format!("{}/www.ewii.dk/privat/", web.uri())))
        .mount(&web)
        .await;
    Mock::given(method("GET"))
        .and(path("/www.ewii.dk/privat/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(EWII_HEAD.as_bytes().to_vec(), "text/html; charset=utf-8"))
        .mount(&web)
        .await;
    Mock::given(method("GET"))
        .and(path("/www.ewii.dk/Static/Favicon/Favicon_EWII_CVI_2021_192x192_px.png"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(EWII_ICON.to_vec(), "image/png"))
        .mount(&web)
        .await;

    let (_core, account, rows) = signed_in(&fake, &web).await;
    let (org, _, why) = account.why_picture(rows[0].id, false).await.expect("a picture").expect("kept");
    assert_eq!(org.as_deref(), Some("ewii.dk"));
    assert_eq!(why, Why::Site { kept: Kept::Nothing, known: Knowing::History }, "known by its newest earlier mail");
    let asked_desc: Vec<String> = fake
        .requests("GET", "/mail/v4/messages")
        .await
        .iter()
        .filter(|request| request.url.query_pairs().any(|(name, _)| name == "From"))
        .filter_map(|request| request.url.query_pairs().find(|(name, _)| name == "Desc").map(|(_, value)| value.into_owned()))
        .collect();
    assert_eq!(asked_desc, ["1"], "the newest page of earlier mail, once");

    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!((filled.searched, filled.icons), (1, 1));
    assert_eq!(
        asked(&web).await,
        ["ewii.dk/", "www.ewii.dk/", "www.ewii.dk/privat/", "www.ewii.dk/Static/Favicon/Favicon_EWII_CVI_2021_192x192_px.png"]
    );
    assert!(fake.requests("GET", "/core/v4/images").await.is_empty(), "the site answered: no fallback");
    let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!((picture.source, picture.image.as_deref()), (Source::Site, Some(EWII_ICON)));
}

/// A domain found known before, whose mail is no longer among the newest (a monthly bill's sender), is searched by
/// the fill all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_domain_found_known_before_is_searched_whatever_the_newest_mail() {
    let fake = shop_mail(&[]).await;
    let web = web(200, PAGE).await;
    let (_core, account, _) = signed_in(&fake, &web).await;
    assert_eq!(account.fill_website_icons(NO_GAP).await.expect("the fill").searched, 0, "nothing known yet");
    account.domain_found_known_earlier("shop.dk").await;
    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!((filled.searched, filled.icons), (1, 1));
    assert_eq!(asked(&web).await, ["shop.dk/", "cdn.example/files/shop-icon.png"]);
}

/// No host of the domain answers from here (no such site, or not reachable): DuckDuckGo's copy, through Proton, once.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_that_never_answers_falls_back_to_the_service_through_proton() {
    let fake = shop_mail(&["news@shop.dk"]).await;
    fake.proton.mock_proxy_img("https://icons.duckduckgo.com/ip3/shop.dk.ico", SERVICE_ICON.to_vec(), "image/png").await;
    let (core, account) = fake.sign_in().await;
    // Nothing listens there: every host is refused its connection.
    core.site_icons().set_web("http://127.0.0.1:9");
    let rows = account.inbox(30, WAIT).await.expect("the inbox");
    account.sender_picture(&rows[0], false).await.expect("a picture");
    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!(filled.icons, 1);
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), 1, "the service once, through Proton");
    let picture = account.sender_picture(&rows[0], false).await.expect("a picture").expect("kept");
    assert_eq!(picture.image.as_deref(), Some(SERVICE_ICON));
}

/// The fallback not reached (Proton failing, after the SDK's own retries): nothing is kept, so the next fill searches
/// again rather than keeping "none" for a week, and the fill stops there, the other domains waiting for the next one
/// rather than each asking a Proton that does not answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_fallback_not_reached_keeps_nothing_and_stops_the_fill() {
    use cera_core::senders::Why;
    use cera_core::site_icons::Kept;
    let fake = shop_mail(&["news@shop.dk"]).await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .respond_with(ResponseTemplate::new(500))
        .mount(fake.server())
        .await;
    let web = web(403, "Forbidden").await;
    let (_core, account, rows) = signed_in(&fake, &web).await;
    account.domain_found_known_earlier("other.dk").await;
    let filled = account.fill_website_icons(NO_GAP).await.expect("the fill");
    assert_eq!((filled.searched, filled.icons), (1, 0), "stopped at the first domain");
    assert!(asked(&web).await.iter().all(|request| !request.starts_with("other.dk")), "the next domain waits");
    let (_, _, why) = account.why_picture(rows[0].id, false).await.expect("a picture").expect("kept");
    assert!(matches!(why, Why::Site { kept: Kept::Nothing, .. }), "nothing kept, so searched again: {why:?}");
}
