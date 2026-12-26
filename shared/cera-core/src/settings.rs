//! An account's settings at Proton that Cera's Preferences show.

use mail_common::datatypes::ViewMode;
use mail_common::models::MailSettings;
use mail_core_api::services::proton::UserSettings as ApiUserSettings;
use mail_core_common::models::UserSettings;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use mail_stash::orm::Model as _;
use serde::Deserialize;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Answer {
    user_settings: ApiUserSettings,
}

/// How the account reads its mail at Proton (DESIGN.md, "Reading"): what the mail list groups by, and whether the
/// Inbox splits into Proton's Categories. Both are Proton's settings, so a window follows them and changes them at
/// Proton, never on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Proton's conversation mode: the list shows conversations, not messages. Proton's Snooze works only here.
    pub conversations: bool,
    /// Proton offers this account Categories (its `CategoryView` flag); the person may still have them off.
    pub categories_offered: bool,
    /// The person has Categories on (`MailSettings.MailCategoryView`).
    pub categories_on: bool,
}

impl Reading {
    /// Whether the Inbox splits into Categories: offered, and on.
    pub fn categories(&self) -> bool {
        self.categories_offered && self.categories_on
    }
}

impl OpenAccount {
    /// How the account reads its mail at Proton, from the SDK's store: asks Proton nothing.
    pub async fn reading(&self) -> Result<Reading, MailError> {
        let tether = self.context().user_stash().connection();
        let settings = MailSettings::get_or_default(&tether).await;
        let offered = self
            .context()
            .user_context()
            .feature_flags()
            .get(mail_common::CATEGORY_VIEW_FEATURE_FLAG)
            .await
            .map_err(sdk)?
            .unwrap_or(false);
        Ok(Reading {
            conversations: settings.view_mode == ViewMode::Conversations,
            categories_offered: offered,
            categories_on: settings.mail_category_view,
        })
    }

    /// Whether the person lets Proton collect usage diagnostics from their apps ("Collect usage diagnostics",
    /// `UserSettings.Telemetry`). The SDK reads the same setting before it records or sends any of its reports, so
    /// it is the person's choice for Cera too (ROADMAP.md, M1).
    pub async fn usage_diagnostics(&self) -> Result<bool, MailError> {
        Ok(self.context().user_context().user_settings().await.map_err(sdk)?.telemetry)
    }

    /// Changes "Collect usage diagnostics" at Proton, as the web app's toggle does, and keeps Proton's answer, so the
    /// SDK follows the change at once rather than after its next poll for events.
    pub async fn set_usage_diagnostics(&self, collect: bool) -> Result<(), MailError> {
        let request = HttpReq::new(Method::PUT, "/core/v4/settings/telemetry")
            .body_json(serde_json::json!({ "Telemetry": u8::from(collect) }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Answer = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let user = self.context().user_context();
        let mut settings = UserSettings::from(answer.user_settings);
        settings.remote_id = Some(user.user_id().to_owned());
        user.mail_stash().connection().write_tx(async |tx| settings.save(tx).await).await.map_err(sdk)
    }
}
