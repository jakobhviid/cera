//! An account's settings at Proton (`cera_core::settings`) against a fake Proton.

mod common;

use common::FakeProton;
use mail_core_common::test_utils::users::DEFAULT_USER_SETTINGS;
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, ResponseTemplate};

/// "Collect usage diagnostics" reads as the account has it, and changing it asks Proton once, as the web app's toggle
/// does; the SDK, which reads the same setting before its reports, sees the change at once.
#[tokio::test(flavor = "multi_thread")]
async fn usage_diagnostics_read_and_change_at_proton() {
    let fake = FakeProton::new().await;
    let mut changed = DEFAULT_USER_SETTINGS();
    changed.telemetry = true;
    Mock::given(method("PUT"))
        .and(path("/api/core/v4/settings/telemetry"))
        .and(body_json(json!({ "Telemetry": 1 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "UserSettings": changed })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    assert!(!account.usage_diagnostics().await.expect("the setting"));
    account.set_usage_diagnostics(true).await.expect("changed");
    assert!(account.usage_diagnostics().await.expect("the setting"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_proton_refuses_leaves_the_setting() {
    let fake = FakeProton::new().await;
    Mock::given(method("PUT"))
        .and(path("/api/core/v4/settings/telemetry"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "Invalid input" })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let result = account.set_usage_diagnostics(true).await;
    assert!(result.is_err_and(|error| !error.worth_retrying()));
    assert!(!account.usage_diagnostics().await.expect("the setting"));
}
