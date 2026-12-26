//! An account's settings at Proton that Cera's Preferences show.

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

impl OpenAccount {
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
