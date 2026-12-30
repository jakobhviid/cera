//! An account's settings at Proton (`cera_core::settings`) against a fake Proton.

use crate::common::FakeProton;
use cera_core::settings::{ProtonSetting, ProtonSettings};
use mail_api::services::proton::response_data::{MailSettings as ApiMailSettings, MimeType as ApiMimeType, ViewMode as ApiViewMode};
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_mail_settings, message_body_test_params};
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

/// "Week starts on" is the web app's `core/v4/settings/weekstart`, one request, and the SDK's store follows Proton's
/// answer at once; the day the account already has asks Proton nothing, and a day the SDK does not know is refused
/// unsent.
#[tokio::test(flavor = "multi_thread")]
async fn week_start_changes_at_proton_once() {
    use jiff::civil::Weekday;
    use mail_account_api::protocol::proton::WeekStart;
    let fake = FakeProton::new().await;
    let mut changed = DEFAULT_USER_SETTINGS();
    changed.week_start = WeekStart::Saturday;
    Mock::given(method("PUT"))
        .and(path("/api/core/v4/settings/weekstart"))
        .and(body_json(json!({ "WeekStart": 6 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "UserSettings": changed })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    assert_eq!(account.week_start().await, None, "the locale's own");
    account.set_week_start(None).await.expect("so already");
    account.set_week_start(Some(Weekday::Saturday)).await.expect("changed");
    assert_eq!(account.week_start().await, Some(Weekday::Saturday));
    account.set_week_start(Some(Weekday::Saturday)).await.expect("so already");
    assert!(account.set_week_start(Some(Weekday::Wednesday)).await.is_err());
    assert_eq!(fake.requests("PUT", "/core/v4/settings/weekstart").await.len(), 1);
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

/// The fake's mail settings changed by `change`, as Proton's answer to a change gives them.
pub(crate) fn mail_answer(change: impl FnOnce(&mut ApiMailSettings)) -> serde_json::Value {
    let mut settings = message_body_test_mail_settings();
    change(&mut settings);
    json!({ "Code": 1000, "MailSettings": settings })
}

pub(crate) async fn mock_put(fake: &FakeProton, name: &str, body: serde_json::Value, answer: serde_json::Value, times: u64) {
    Mock::given(method("PUT"))
        .and(path(format!("/api/mail/v4/settings/{name}")))
        .and(body_json(body))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .expect(times)
        .named(name.to_owned())
        .mount(fake.server())
        .await;
}

/// Preferences read the account's mail settings from the store, as Proton gave them, with no request of their own;
/// the calendar's are asked once and kept.
#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_settings_read_as_proton_has_them() {
    let fake = FakeProton::new().await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/user-settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Code": 1000,
            "CalendarUserSettings": { "DisplayWeekNumber": 1, "DefaultCalendarID": null, "WeekLength": 7 },
        })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    // Only requests for settings count: the account's work in the background goes on meanwhile.
    let asked = async || {
        let requests = fake.server().received_requests().await.expect("requests");
        requests.iter().filter(|request| request.url.path().contains("/settings")).count()
    };
    let before = asked().await;
    let settings = account.proton_settings().await.expect("the settings");
    assert_eq!(
        settings,
        ProtonSettings {
            conversations: false,
            sender_images: true,
            undo_send_seconds: 10,
            sign_external: false,
            attach_public_key: false,
            plain_text: false,
            remote_content: true,
            embedded_images: true,
            block_trackers: false,
            usage_diagnostics: false,
            week_numbers: Some(true),
            week_start: None,
            default_calendar: None,
            secondary_zone_shown: Some(false),
            secondary_zone: None,
            invitations_automatically: Some(false),
            meet_links_automatically: Some(false),
        }
    );
    assert_eq!(asked().await, before, "nothing asked of Proton");
    account.proton_settings().await.expect("the settings again");
}

/// Each change is the web app's request, asked once; Proton's answer is kept, so the settings read back changed, and
/// the SDK's own readers (conversation mode, sending's delay, a new draft's key) follow it at once.
#[tokio::test(flavor = "multi_thread")]
async fn each_change_is_the_web_apps_request_and_its_answer_is_kept() {
    let fake = FakeProton::new().await;
    mock_put(&fake, "hide-sender-images", json!({ "HideSenderImages": 1 }), mail_answer(|s| s.hide_sender_images = true), 1).await;
    mock_put(&fake, "viewmode", json!({ "ViewMode": 0 }), mail_answer(|s| s.view_mode = ApiViewMode::Conversations), 1).await;
    mock_put(&fake, "delaysend", json!({ "DelaySendSeconds": 20 }), mail_answer(|s| s.delay_send_seconds = 20), 1).await;
    mock_put(&fake, "sign", json!({ "Sign": 1 }), mail_answer(|s| s.sign = true), 1).await;
    mock_put(&fake, "attachpublic", json!({ "AttachPublicKey": 1 }), mail_answer(|s| s.attach_public_key = true), 1).await;
    mock_put(&fake, "drafttype", json!({ "MIMEType": "text/plain" }), mail_answer(|s| s.draft_mime_type = ApiMimeType::TextPlain), 1)
        .await;
    mock_put(&fake, "hide-remote-images", json!({ "HideRemoteImages": 1 }), mail_answer(|s| s.hide_remote_images = true), 1).await;
    mock_put(&fake, "hide-embedded-images", json!({ "HideEmbeddedImages": 1 }), mail_answer(|s| s.hide_embedded_images = true), 1)
        .await;
    mock_put(&fake, "imageproxy", json!({ "ImageProxy": 2, "Action": 1 }), mail_answer(|s| s.image_proxy = 2), 1).await;
    let (_core, account) = fake.sign_in().await;

    let changed = account.set_proton(ProtonSetting::SenderImages(false)).await.expect("changed");
    assert!(!changed.sender_images);
    let changed = account.set_proton(ProtonSetting::Conversations(true)).await.expect("changed");
    assert!(changed.conversations && account.reading().await.expect("reading").conversations, "the views follow");
    for setting in [
        ProtonSetting::UndoSendSeconds(20),
        ProtonSetting::SignExternal(true),
        ProtonSetting::AttachPublicKey(true),
        ProtonSetting::PlainText(true),
        ProtonSetting::RemoteContent(false),
        ProtonSetting::EmbeddedImages(false),
        ProtonSetting::BlockTrackers(true),
    ] {
        let changed = account.set_proton(setting.clone()).await.expect("changed");
        assert!(setting.is_in(&changed), "{setting:?} read back");
    }
    // Each answer held only its own change (the fake's settings plus one), and the last is what the store has now.
    assert!(account.proton_settings().await.expect("the settings").block_trackers);
}

/// A value the account has already asks Proton nothing, and Undo Send takes only the delays Proton's apps offer.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_to_what_is_there_asks_nothing() {
    let fake = FakeProton::new().await;
    for name in ["hide-sender-images", "delaysend", "imageproxy", "viewmode"] {
        Mock::given(method("PUT"))
            .and(path(format!("/api/mail/v4/settings/{name}")))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(fake.server())
            .await;
    }
    let (_core, account) = fake.sign_in().await;
    for setting in
        [ProtonSetting::SenderImages(true), ProtonSetting::UndoSendSeconds(10), ProtonSetting::BlockTrackers(false), ProtonSetting::Conversations(false)]
    {
        assert!(setting.is_in(&account.set_proton(setting.clone()).await.expect("nothing to change")), "{setting:?}");
    }
    assert!(account.set_proton(ProtonSetting::UndoSendSeconds(7)).await.is_err(), "7 seconds is no choice of Proton's");
}

/// Block Email Trackers turned off takes both of the proxy's flags off, the one that stores content first, one
/// after the other, as the web app does; each answer holds the whole new value.
#[tokio::test(flavor = "multi_thread")]
async fn trackers_unblocked_take_both_flags_off_in_turn() {
    let both = ApiMailSettings { image_proxy: 3, ..message_body_test_mail_settings() };
    let fake = FakeProton::with(Params { mail_settings: Some(both), ..message_body_test_params() }).await;
    mock_put(&fake, "imageproxy", json!({ "ImageProxy": 1, "Action": 0 }), mail_answer(|s| s.image_proxy = 2), 1).await;
    // The second answer only when the first was kept: wiremock matches the body.
    mock_put(&fake, "imageproxy", json!({ "ImageProxy": 2, "Action": 0 }), mail_answer(|s| s.image_proxy = 0), 1).await;
    let (_core, account) = fake.sign_in().await;
    assert!(account.proton_settings().await.expect("the settings").block_trackers);

    let changed = account.set_proton(ProtonSetting::BlockTrackers(false)).await.expect("changed");
    assert!(!changed.block_trackers);
    let asked: Vec<serde_json::Value> = fake
        .requests("PUT", "/mail/v4/settings/imageproxy")
        .await
        .iter()
        .map(|request| serde_json::from_slice(&request.body).expect("json"))
        .collect();
    assert_eq!(asked, [json!({ "ImageProxy": 1, "Action": 0 }), json!({ "ImageProxy": 2, "Action": 0 })]);
}

/// Proton refusing a change leaves the setting as it was, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_mail_setting_proton_refuses_stays_as_it_was() {
    let fake = FakeProton::new().await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/sign"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "Invalid input" })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    let result = account.set_proton(ProtonSetting::SignExternal(true)).await;
    assert!(result.is_err_and(|error| !error.worth_retrying()));
    assert!(!account.proton_settings().await.expect("the settings").sign_external);
}

/// Usage diagnostics change through their own user setting, the same as `set_usage_diagnostics`.
#[tokio::test(flavor = "multi_thread")]
async fn usage_diagnostics_change_with_the_others() {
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
    assert!(account.set_proton(ProtonSetting::UsageDiagnostics(true)).await.expect("changed").usage_diagnostics);
}
