//! An address's signature (`cera_core::signatures`) against a fake Proton: read from the store, written as the web app
//! writes it, Proton's answer kept so a draft started at once carries it.

use crate::common::FakeProton;
use mail_common::test_utils::message_body::TEST_USER_ADDRESS_ID;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

/// What Proton answers to `PUT core/v4/addresses/{id}`: its code and nothing else (seen with a lab account on
/// 2026-12-28), so Cera keeps what it sent.
async fn answering_with_what_was_sent(fake: &FakeProton) {
    Mock::given(method("PUT"))
        .and(path(format!("/api/core/v4/addresses/{TEST_USER_ADDRESS_ID}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
}

/// The address as an answer may give it back: Cera takes the signature and name from it.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_gives_the_address_back_is_kept_as_it_is() {
    let fake = FakeProton::new().await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/core/v4/addresses/{TEST_USER_ADDRESS_ID}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Address": { "DisplayName": "Jane", "Signature": "Kept<br>by Proton" } })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    account.set_address_signature(TEST_USER_ADDRESS_ID, "Sent").await.expect("written");
    let now = account.address_signatures().await.expect("read");
    assert_eq!((now[0].html.as_str(), now[0].display_name.as_str()), ("Kept<br>by Proton", "Jane"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signature_is_written_as_the_web_app_writes_it_and_kept_at_once() {
    let fake = FakeProton::new().await;
    answering_with_what_was_sent(&fake).await;
    let (_core, account) = fake.sign_in().await;

    let before = account.address_signatures().await.expect("read");
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].address_id, TEST_USER_ADDRESS_ID);
    assert_eq!(before[0].html, "");
    assert_eq!(before[0].text().as_deref(), Some(""));

    account.set_address_signature(TEST_USER_ADDRESS_ID, &cera_core::signatures::to_html("Jane\nProton")).await.expect("written");

    let puts = fake.requests("PUT", &format!("/core/v4/addresses/{TEST_USER_ADDRESS_ID}")).await;
    assert_eq!(puts.len(), 1);
    let body: Value = puts[0].body_json().expect("JSON");
    assert_eq!(body, json!({ "DisplayName": before[0].display_name, "Signature": "Jane<br>Proton" }), "the name goes with it, as the web app sends it");
    let after = account.address_signatures().await.expect("read");
    assert_eq!(after[0].html, "Jane<br>Proton");
    assert_eq!(after[0].display_name, before[0].display_name);
    assert_eq!(after[0].text().as_deref(), Some("Jane\nProton"));
}

#[tokio::test(flavor = "multi_thread")]
async fn signature_writes_keep_rich_html_and_empty_text_with_a_code_only_answer() {
    let fake = FakeProton::new().await;
    answering_with_what_was_sent(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let before = account.address_signatures().await.expect("read");
    let signatures = [
        cera_core::signatures::to_html("Jane\nProton"),
        "<div>Jane <a href=\"https://proton.me\">Proton</a></div>".to_owned(),
        "<div><img src=\"cid:1\" alt=\"Jane\"></div>".to_owned(),
        String::new(),
    ];

    for html in &signatures {
        account.set_address_signature(TEST_USER_ADDRESS_ID, html).await.expect("written");
        let now = account.address_signatures().await.expect("read");
        assert_eq!(now[0].html.as_str(), html.as_str(), "a code-only answer keeps what was sent");
        assert_eq!(now[0].display_name, before[0].display_name);
    }

    let puts = fake.requests("PUT", &format!("/core/v4/addresses/{TEST_USER_ADDRESS_ID}")).await;
    assert_eq!(puts.len(), signatures.len());
    for (request, html) in puts.iter().zip(&signatures) {
        let body: Value = request.body_json().expect("JSON");
        assert_eq!(body, json!({ "DisplayName": before[0].display_name, "Signature": html }));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signature_the_address_has_asks_nothing_and_an_unknown_address_is_refused_unsent() {
    let fake = FakeProton::new().await;
    answering_with_what_was_sent(&fake).await;
    let (_core, account) = fake.sign_in().await;
    account.set_address_signature(TEST_USER_ADDRESS_ID, "").await.expect("the same");
    assert!(account.set_address_signature("nobody", "x").await.is_err());
    assert!(fake.requests("PUT", "/core/v4/addresses").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signature_proton_refuses_stays_as_it_was() {
    let fake = FakeProton::new().await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/core/v4/addresses/{TEST_USER_ADDRESS_ID}")))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2000, "Error": "No" })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    assert!(account.set_address_signature(TEST_USER_ADDRESS_ID, "Jane").await.is_err());
    assert_eq!(account.address_signatures().await.expect("read")[0].html, "");
}
