//! A message opened for reading (`cera_core::bodies`) against a fake Proton: its body cleaned by the SDK's HTML
//! transformer, with the notices a window shows above it.


use cera_core::bodies::{Background, Notice, Showing};
use cera_core::preferences::MessageBackgrounds;
use crate::common::FakeProton;
use mail_api::services::proton::response_data::{MailSettings as ApiMailSettings, Message as ApiMessage, MessageCount};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::message_body::{
    message_body_test_addresses, message_body_test_message_simple, message_body_test_params,
    message_body_test_user_info, message_body_test_user_secret,
};
use mail_core_api::services::proton::LabelId;
use mail_crypto_inbox::message::EncryptableDraft;
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_crypto_inbox::proton_crypto::new_pgp_provider;
use mail_crypto_inbox::proton_crypto_account::keys::{LocalAddressKey, LocalUserKey, UnlockedAddressKeys};

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);
const PICTURE: &str = "https://pictures.example.com/tracker.png";

struct Html(String);

impl EncryptableDraft for Html {
    fn plaintext_message_body(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// The test account's simple message, its body `html` encrypted to the account's address key (as the SDK's own
/// privacy tests make theirs).
pub(crate) fn message_with(html: &str) -> ApiMessage {
    encrypted_with(&new_pgp_provider(), html)
}

fn encrypted_with<P: PGPProviderSync>(provider: &P, html: &str) -> ApiMessage {
    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(provider, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let address = &message_body_test_addresses()[0].keys.0[0];
    let address_key = LocalAddressKey {
        private_key: address.private_key.clone(),
        token: address.token.clone(),
        signature: address.signature.clone(),
        flags: address.flags.unwrap_or_default(),
        primary: address.primary,
    }
    .unlock_and_assign_key_id(provider, address.id.clone(), &user_key)
    .expect("the address key");
    let keys: UnlockedAddressKeys<P> = UnlockedAddressKeys::from(address_key);
    let primary = keys.primary_for_mail().expect("a primary key");
    let mut message = message_body_test_message_simple();
    message.body.body = Html(html.to_owned()).encrypt_draft_body(provider, &primary).expect("encrypted").0;
    message
}

/// The test account's message with `count` inline pictures, each sealed to the account's address key.
/// The returned data is what Proton's attachment endpoint answers with.
pub(crate) fn message_with_inline_pictures(count: usize) -> (ApiMessage, Vec<Vec<u8>>) {
    message_with_inline_pictures_with(&new_pgp_provider(), count)
}

fn message_with_inline_pictures_with<P: PGPProviderSync>(pgp: &P, count: usize) -> (ApiMessage, Vec<Vec<u8>>) {
    use mail_api::services::proton::common::AttachmentId;
    use mail_api::services::proton::prelude::{
        ContentDisposition, Disposition, MessageAttachment, MessageAttachmentHeaders,
    };
    use mail_crypto_inbox::attachment::{EncryptableAttachment as _, KeyPackets};

    struct Picture(&'static [u8]);

    impl mail_crypto_inbox::attachment::EncryptableAttachment for Picture {
        fn attachment_data(&self) -> &[u8] {
            self.0
        }
    }

    let user = &message_body_test_user_info().keys.0[0];
    let user_key = LocalUserKey { private_key: user.private_key.clone() }
        .unlock_and_assign_key_id(pgp, user.id.clone(), &message_body_test_user_secret().0)
        .expect("the user key");
    let address = &message_body_test_addresses()[0].keys.0[0];
    let address_key = LocalAddressKey {
        private_key: address.private_key.clone(),
        token: address.token.clone(),
        signature: address.signature.clone(),
        flags: address.flags.unwrap_or_default(),
        primary: address.primary,
    }
    .unlock_and_assign_key_id(pgp, address.id.clone(), &user_key)
    .expect("the address key");
    let keys: UnlockedAddressKeys<P> = UnlockedAddressKeys::from(address_key);
    let primary = keys.primary_for_mail().expect("a primary key");
    let html = (0..count).map(|n| format!("<img src=\"cid:picture-{n}\">")).collect::<String>();
    let mut message = encrypted_with(pgp, &html);
    let mut data = Vec::new();
    let mut attachments = Vec::new();
    for n in 0..count {
        let sealed = Picture(&b"picture"[..]).attachment_encrypt_and_sign(pgp, &primary).expect("sealed");
        let key_packets = KeyPackets::new_from_bytes(&sealed.metadata.key_packets);
        data.push(sealed.data);
        attachments.push(MessageAttachment {
            id: AttachmentId::from(format!("picture-{n}")),
            disposition: Disposition::Inline,
            enc_signature: None,
            headers: MessageAttachmentHeaders {
                content_disposition: ContentDisposition::One("inline".into()),
                content_id: Some(format!("picture-{n}")),
                content_transfer_encoding: Some("base64".into()),
                image_height: Some("1".into()),
                image_width: Some("1".into()),
            },
            key_packets,
            mime_type: "image/png".into(),
            name: format!("picture-{n}.png"),
            signature: None,
            size: 0,
        });
    }
    message.body.attachments = attachments;
    message.metadata.num_attachments = count as u32;
    (message, data)
}

/// An account with `message` in its inbox, its mail settings as `settings` changes them.
pub(crate) async fn inbox_holding(message: &ApiMessage, settings: impl FnOnce(&mut ApiMailSettings)) -> FakeProton {
    let mut mail_settings = message_body_test_params().mail_settings.expect("mail settings");
    settings(&mut mail_settings);
    let params = mail_common::test_utils::init::Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }],
        mail_settings: Some(mail_settings),
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![message.metadata.clone()]).await;
    fake.proton.mock_get_message_with_expected(&message.metadata.id, message.clone(), 1).await;
    fake
}

/// The one message in the inbox, opened as `showing` says.
async fn opening(html: &str, showing: Showing) -> cera_core::bodies::Opened {
    let fake = inbox_holding(&message_with(html), |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    account.open(inbox[0].id, showing).await.expect("opened")
}

#[tokio::test(flavor = "multi_thread")]
async fn scripts_go_and_the_text_stays() {
    let opened = opening("<p>Hello there.</p><script>alert('x')</script>", Showing::default()).await;
    assert!(opened.html.contains("Hello there."), "{}", opened.html);
    assert!(!opened.html.contains("alert"), "{}", opened.html);
    assert!(opened.notices.is_empty(), "{:?}", opened.notices);
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_content_stays_hidden_until_shown() {
    let html = format!("<p>Look:</p><img src=\"{PICTURE}\">");
    let hidden = opening(&html, Showing { remote_content: Some(false), ..Showing::default() }).await;
    assert!(!hidden.html.contains(&format!("src=\"{PICTURE}\"")), "{}", hidden.html);
    assert!(hidden.notices.contains(&Notice::RemoteContentHidden), "{:?}", hidden.notices);

    let shown = opening(&html, Showing { remote_content: Some(true), ..Showing::default() }).await;
    assert!(!shown.notices.contains(&Notice::RemoteContentHidden), "{:?}", shown.notices);
    assert!(shown.html.contains("tracker.png"), "{}", shown.html);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quote_is_left_out_until_asked_for() {
    let html = "<p>Thanks!</p><blockquote class=\"protonmail_quote\"><p>Earlier words.</p></blockquote>";
    let hidden = opening(html, Showing::default()).await;
    assert!(hidden.quote_hidden);
    assert!(!hidden.html.contains("Earlier words."), "{}", hidden.html);

    assert!(hidden.quote, "it has a quote, to show");
    let shown = opening(html, Showing { quote: true, ..Showing::default() }).await;
    assert!(!shown.quote_hidden);
    assert!(shown.quote, "it has a quote, to hide again");
    assert!(!opening("<p>No quote here.</p>", Showing::default()).await.quote);
    let hidden_again = opening(html, Showing::default()).await;
    assert!(hidden_again.quote_hidden && hidden_again.quote, "Hide Quoted Text leaves it out again");
    assert!(shown.html.contains("Earlier words."), "{}", shown.html);
}

/// A body that paints its own background is light by Standard (Automatic), with only light colours put on it; shown
/// dark, the web view's own light or dark look chooses. It keeps its background either way.
#[tokio::test(flavor = "multi_thread")]
async fn a_body_can_be_shown_light() {
    let html = "<div style=\"background-color: #f4f4f4\"><p style=\"color: #222\">Hard to read in the dark.</p></div>";
    let dark = opening(html, Showing { background: Background::Dark, ..Showing::default() }).await;
    assert!(dark.own_background && !dark.light && !dark.on_window());
    assert!(dark.html.contains("prefers-color-scheme: dark"), "{}", dark.html);
    let every_dark = opening(html, Showing { standard: MessageBackgrounds::EveryDark, ..Showing::default() }).await;
    assert_eq!(every_dark.html, dark.html, "Standard is Every Message Dark");
    for showing in [Showing::default(), Showing { background: Background::Light, standard: MessageBackgrounds::EveryDark, ..Showing::default() }] {
        let light = opening(html, showing).await;
        assert!(light.light && !light.on_window(), "{showing:?}");
        assert!(!light.html.contains("prefers-color-scheme"), "{}", light.html);
        assert!(light.html.contains("color-scheme: light"), "{}", light.html);
        assert!(light.html.contains("Hard to read in the dark."));
        assert!(!light.html.contains("background: transparent !important"), "it keeps its own: {}", light.html);
    }
}

/// A body with no background of its own (a reply, plain words) is drawn on the window's own background, in the
/// window's light or dark style, by Standard (Automatic) and when shown dark: its page is transparent, and it follows
/// the style. Shown light (or Standard being Every Message Light), it is on Proton's white page as it was made, its
/// white backgrounds kept (DESIGN.md, "Message backgrounds"; maintainer, 2026-12-29).
#[tokio::test(flavor = "multi_thread")]
async fn a_body_without_a_background_follows_the_window_unless_shown_light() {
    let html = "<div>Hi Jane, John here. Got it.<span style=\"background-color: rgb(255, 255, 255);\">Sincerely,</span></div>";
    for showing in [Showing::default(), Showing { background: Background::Dark, standard: MessageBackgrounds::EveryLight, ..Showing::default() }] {
        let opened = opening(html, showing).await;
        assert!(!opened.own_background && !opened.light && opened.on_window(), "{showing:?}");
        assert!(opened.html.contains("html, body { background: transparent !important; }"), "{}", opened.html);
        assert!(opened.html.contains("prefers-color-scheme: dark"), "follows the window's style: {}", opened.html);
        assert!(opened.html.contains("Got it."));
    }
    for showing in [Showing { background: Background::Light, ..Showing::default() }, Showing { standard: MessageBackgrounds::EveryLight, ..Showing::default() }] {
        let opened = opening(html, showing).await;
        assert!(!opened.own_background && opened.light && !opened.on_window(), "{showing:?}");
        assert!(!opened.html.contains("background: transparent !important"), "on its own page: {}", opened.html);
        assert!(!opened.html.contains("prefers-color-scheme"), "light colours only: {}", opened.html);
        assert!(opened.html.contains("color-scheme: light"), "{}", opened.html);
        assert!(opened.html.contains("background-color: #fff\">Sincerely,"), "its white kept, as made: {}", opened.html);
        assert!(opened.html.contains("Got it."));
    }
}

/// A plain-text body can be shown light too: on Proton's white page, not the window's.
#[tokio::test(flavor = "multi_thread")]
async fn a_plain_text_body_can_be_shown_light() {
    let mut message = message_with("Plain words, no colours.\n");
    message.body.mime_type = mail_api::services::proton::response_data::MimeType::TextPlain;
    let fake = inbox_holding(&message, |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let window = account.open(inbox[0].id, Showing::default()).await.expect("opened");
    assert!(window.on_window());
    let light = account.open(inbox[0].id, Showing { background: Background::Light, ..Showing::default() }).await.expect("opened light");
    assert!(light.light && !light.on_window());
    assert!(!light.html.contains("background: transparent !important"), "{}", light.html);
    assert!(light.html.contains("Plain words, no colours."));
}

/// A plain mail whose signature lines carry a white background (as Proton's composer writes them) is drawn on the
/// window's background whole: Proton's dark page colour is put on none of its elements, the words stay, and the window
/// can put its own link colour on its links (seen 2026-12-29: a violet-navy band under the signature in the dark).
#[tokio::test(flavor = "multi_thread")]
async fn a_signatures_white_background_does_not_show_in_the_dark() {
    let html = "<div>Thanks, see you on Monday.</div>\
                <div class=\"protonmail_signature_block-user\"><span style=\"background-color: rgb(255, 255, 255);\">Sincerely,</span>\
                <div style=\"background-color: rgb(255, 255, 255);\"><span>Phone:</span> <a style=\"color: blue;\">+45 00000000</a></div></div>";
    let opened = opening(html, Showing::default()).await;
    assert!(!opened.own_background, "a plain reply with a signature has no background of its own");
    assert!(opened.html.contains("html, body { background: transparent !important; }"), "{}", opened.html);
    assert!(!opened.html.contains("255, 255, 255"), "the white is left out: {}", opened.html);
    assert!(!opened.html.contains("#191927 !important"), "no element gets Proton's page colour: {}", opened.html);
    for words in ["see you on Monday.", "Sincerely,", "Phone:", "+45 00000000"] {
        assert!(opened.html.contains(words), "{words}: {}", opened.html);
    }
    let linked = cera_core::backgrounds::window_links(&opened.html, [0x1c, 0x71, 0xd8], [0x78, 0xae, 0xed]);
    let ours = linked.find("<style>:root { --primary: #1c71d8").expect("the window's link colours");
    assert_eq!(linked.rfind("<style"), Some(ours), "after Proton's styles, so it wins a tie: {linked}");
    assert!(linked[ours..].contains(":root a, :root a:link, :root a:visited { color: #78aeed !important; }"), "{linked}");

    // A designed mail keeps its own backgrounds.
    let designed = "<div style=\"background-color: #ffffff\"><p>All the words of the newsletter are in here.</p></div>";
    let opened = opening(designed, Showing::default()).await;
    assert!(opened.own_background);
    assert!(opened.html.contains("#ffffff") || opened.html.contains("#fff"), "{}", opened.html);
}

/// A remote picture comes through Proton's image proxy when the person has it on, over `https`.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_picture_comes_through_protons_proxy() {
    let message = message_with(&format!("<img src=\"{PICTURE}\">"));
    // Proton's flag for the proxy being on is 2.
    let fake = inbox_holding(&message, |settings| settings.image_proxy = 2).await;
    fake.proton.mock_proxy_img(PICTURE, vec![1, 2, 3], "image/png").await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");

    let picture = account.picture(inbox[0].id, &PICTURE.replace("https:", "http:")).await.expect("the picture");
    assert_eq!(picture, cera_core::bodies::Picture { data: vec![1, 2, 3], mime: "image/png".to_owned() });
    assert_eq!(fake.requests("GET", "/core/v4/images").await.len(), 1);
}

/// A link whose text names another site comes with its warning; an ordinary one opens at once, as does the message
/// (nothing makes it suspect).
#[tokio::test(flavor = "multi_thread")]
async fn a_misleading_link_comes_with_its_warning() {
    let html = r#"<p><a href="https://paypa1-login.net/x">paypal.com</a> and <a href="https://example.org/">Read more</a></p>"#;
    let opened = opening(html, Showing::default()).await;
    assert!(!opened.suspect);
    assert_eq!(
        opened.link_warnings,
        [(
            "https://paypa1-login.net/x".to_owned(),
            cera_core::links::Warning::TextNamesOther { shown: "paypal.com".into(), actual: "paypa1-login.net".into() }
        )]
    );
}

/// A body that cannot be decrypted (sealed to a key the account lacks, or damaged) opens with what Proton has, as
/// plain escaped text, under the notice that it could not be decrypted, never as an error: the window keeps the
/// message's head and actions, and says so in words.
#[tokio::test(flavor = "multi_thread")]
async fn a_body_that_cannot_be_decrypted_opens_as_text_with_its_notice() {
    let mut message = message_with("<p>Never read.</p>");
    message.body.body = "-----BEGIN PGP MESSAGE-----\n\nwcBMA<script>alert(1)</script>\n-----END PGP MESSAGE-----".to_owned();
    let fake = inbox_holding(&message, |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let opened = account.open(inbox[0].id, Showing::default()).await.expect("opens, not an error");
    assert!(opened.notices.contains(&Notice::UnableToDecrypt), "{:?}", opened.notices);
    assert!(opened.html.contains("PGP MESSAGE"), "{}", opened.html);
    assert!(!opened.html.contains("<script"), "{}", opened.html);
}

/// Addresses written out in an HTML body become links as Proton's web app makes them, before the SDK's transformer
/// reads it: so a new link is cleaned of its trackers and judged as any link is (`cera_core::linkify`).
#[tokio::test(flavor = "multi_thread")]
async fn written_addresses_in_an_html_body_become_links_cleaned_and_judged() {
    let html = "<p>See https://news.example.org/post?utm_source=mail&amp;id=7. Mail ann@example.org, \
                or https://bank.example@evil.example/login. Not http://old.example.org/ nor example.org.</p>\
                <p><code>https://code.example.org/</code></p>";
    let opened = opening(html, Showing::default()).await;
    let links: Vec<String> = cera_core::links::links_in(&opened.html).into_iter().map(|(href, _)| href).collect();
    assert_eq!(
        links,
        // The new link's tracker is taken out with the rest's.
        ["https://news.example.org/post?id=7", "mailto:ann@example.org", "https://bank.example@evil.example/login"],
        "{}",
        opened.html
    );
    assert_eq!(
        opened.link_warnings,
        [("https://bank.example@evil.example/login".to_owned(), cera_core::links::Warning::Deceptive { actual: "evil.example".into() })]
    );
    assert!(opened.html.contains("rel=\"noreferrer\""), "{}", opened.html);
}

/// A plain-text body is a page of its text with its written addresses linked; nothing written in it is read as HTML.
#[tokio::test(flavor = "multi_thread")]
async fn a_plain_text_body_has_its_addresses_linked_and_its_text_kept() {
    let mut message = message_with("Hi,\n\nSee https://news.example.org/post. <img src=https://pictures.example.com/t.png> &copy;\n");
    message.body.mime_type = mail_api::services::proton::response_data::MimeType::TextPlain;
    let fake = inbox_holding(&message, |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let opened = account.open(inbox[0].id, Showing::default()).await.expect("opened");
    let links: Vec<String> = cera_core::links::links_in(&opened.html).into_iter().map(|(href, _)| href).collect();
    assert_eq!(links, ["https://news.example.org/post"], "{}", opened.html);
    assert!(!opened.html.contains("<img"), "{}", opened.html);
    assert!(opened.html.contains("&lt;img src=") && opened.html.contains("&amp;copy;"), "{}", opened.html);
    assert!(!opened.own_background);
}

/// The links cleaned of tracking are what the SDK's tracker service wrote to the store as the body opened: read from
/// there for the shield, with nothing asked of Proton (a body with no pictures has none to check).
#[tokio::test(flavor = "multi_thread")]
async fn the_links_cleaned_are_read_for_the_shield() {
    let html = "<p><a href=\"https://news.example.org/post?utm_source=mail&amp;id=7\">News</a> \
                <a href=\"https://plain.example.org/\">Plain</a></p>";
    let fake = inbox_holding(&message_with(html), |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = account.inbox(10, WAIT).await.expect("the inbox");
    let id = inbox[0].id;
    let (before, mut changed) = account.watch_privacy(id).await.expect("watched");
    assert!(before.links.is_empty(), "nothing is known before the body opens: {before:?}");
    account.open(id, Showing::default()).await.expect("opened");
    let mut privacy = account.privacy(id).await.expect("read");
    let until = std::time::Instant::now() + WAIT;
    while privacy.links.is_empty() && std::time::Instant::now() < until {
        let _ = tokio::time::timeout(std::time::Duration::from_millis(500), changed.next()).await;
        privacy = account.privacy(id).await.expect("read");
    }
    assert_eq!(
        privacy.links,
        [cera_core::privacy::CleanedLink {
            original: "https://news.example.org/post?utm_source=mail&id=7".into(),
            cleaned: "https://news.example.org/post?id=7".into()
        }],
        "the one link with a tracker, as it was and as it opens"
    );
    assert_eq!(privacy.links_words(), "1 link cleaned");
    assert!(privacy.trackers.is_empty(), "no pictures, no trackers");
}
