//! An account's settings at Proton that Cera's Preferences show (DESIGN.md, "Settings and Preferences": "A Proton
//! setting says so and is written to Proton"). Each is the account's own, the same on every device: read from the
//! SDK's store, which the event loop keeps current, and changed with the request Proton's web app makes, Proton's
//! answer kept in the store at once, so the SDK (and every window) follows the change before its next poll. Cera
//! keeps no copy of its own (PRINCIPLES.md, 4).
//!
//! The SDK changes only Categories and Next Message on Move itself; the rest Cera asks as the web app does
//! (WebClients, `packages/mail/api/mailSettings.ts`), guarded where the SDK leaves a trap (ARCHITECTURE.md, "Using the
//! SDK"): one change at a time per account, so a later answer never puts back an earlier value; nothing asked of
//! Proton for a value the account has already; Block Email Trackers' two flags taken off one after the other, as the
//! web app takes them.

use mail_api::services::proton::response_data::MailSettings as ApiMailSettings;
use mail_common::datatypes::{MimeType, ViewMode};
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

/// Proton's answer to a change of a mail setting: every mail setting as it now stands.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MailAnswer {
    mail_settings: ApiMailSettings,
}

/// Proton's flags for its image proxy (`ImageProxy`, WebClients' `IMAGE_PROXY_FLAGS`): remote content through the
/// proxy (Block Email Trackers), and stored as attachments too.
const PROXY: u32 = 2;
const INCORPORATOR: u32 = 1;

/// Undo Send's choices, as Proton's web app offers them, in seconds; none is Off.
pub const UNDO_SEND_CHOICES: [u32; 4] = [0, 5, 10, 20];

/// One account's settings at Proton that Preferences show, as the SDK's store has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtonSettings {
    /// "Group Messages into Conversations": Proton's conversation mode (`ViewMode`).
    pub conversations: bool,
    /// "Show Sender Images": not `HideSenderImages`.
    pub sender_images: bool,
    /// "Undo Send": how long Proton holds a message sent (`DelaySendSeconds`).
    pub undo_send_seconds: u32,
    /// "Sign Messages to Outside Recipients" (`Sign`).
    pub sign_external: bool,
    /// "Attach Public Key" (`AttachPublicKey`).
    pub attach_public_key: bool,
    /// "Format for New Messages" is plain text (`DraftMIMEType`): new messages begin as plain text, not rich.
    pub plain_text: bool,
    /// "Load Remote Content": not `HideRemoteImages`.
    pub remote_content: bool,
    /// "Load Embedded Images": not `HideEmbeddedImages`.
    pub embedded_images: bool,
    /// "Block Email Trackers": remote content through Proton's proxy (`ImageProxy`'s proxy flag).
    pub block_trackers: bool,
    /// "Collect Usage Diagnostics" (`UserSettings.Telemetry`).
    pub usage_diagnostics: bool,
    /// "Show Week Numbers" (the calendar settings' `DisplayWeekNumber`); none while Proton's calendar settings
    /// could not be read.
    pub week_numbers: Option<bool>,
    /// "Week starts on" (`UserSettings.WeekStart`, from the SDK's store): none for the system's own.
    pub week_start: Option<jiff::civil::Weekday>,
    /// The calendar new events go to (`DefaultCalendarID`); none while the calendar settings could not be read, or
    /// the account has not chosen.
    pub default_calendar: Option<String>,
    /// "Show a Secondary Time Zone" and the zone chosen (`DisplaySecondaryTimezone`, `SecondaryTimezone`); none
    /// while the calendar settings could not be read.
    pub secondary_zone_shown: Option<bool>,
    pub secondary_zone: Option<String>,
    /// "Add Invitations Automatically" (`AutoImportInvite`) and "Add Proton Meet Links Automatically"
    /// (`AutoAddConferenceLink`); none while the calendar settings could not be read.
    pub invitations_automatically: Option<bool>,
    pub meet_links_automatically: Option<bool>,
}

/// A change to one of [`ProtonSettings`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProtonSetting {
    Conversations(bool),
    SenderImages(bool),
    UndoSendSeconds(u32),
    SignExternal(bool),
    AttachPublicKey(bool),
    PlainText(bool),
    RemoteContent(bool),
    EmbeddedImages(bool),
    BlockTrackers(bool),
    UsageDiagnostics(bool),
    WeekNumbers(bool),
    /// The first day of the week; none for the system's own.
    WeekStart(Option<jiff::civil::Weekday>),
    /// The calendar new events go to (its ID).
    DefaultCalendar(String),
    SecondaryZoneShown(bool),
    SecondaryZone(String),
    InvitationsAutomatically(bool),
    MeetLinksAutomatically(bool),
}

impl ProtonSetting {
    /// The calendar setting this is, where it is one of `calendar/v1/user-settings`.
    fn calendar_setting(&self) -> Option<crate::calendar::CalendarSetting> {
        use crate::calendar::CalendarSetting;
        Some(match self {
            Self::WeekNumbers(on) => CalendarSetting::WeekNumbers(*on),
            Self::DefaultCalendar(id) => CalendarSetting::DefaultCalendar(id.clone()),
            Self::SecondaryZoneShown(on) => CalendarSetting::SecondaryZoneShown(*on),
            Self::SecondaryZone(zone) => CalendarSetting::SecondaryZone(zone.clone()),
            Self::InvitationsAutomatically(on) => CalendarSetting::InvitationsAutomatically(*on),
            Self::MeetLinksAutomatically(on) => CalendarSetting::MeetLinksAutomatically(*on),
            _ => return None,
        })
    }

    /// Whether `settings` have this value already.
    pub fn is_in(&self, settings: &ProtonSettings) -> bool {
        match *self {
            Self::WeekStart(day) => settings.week_start == day,
            Self::DefaultCalendar(ref id) => settings.default_calendar.as_deref() == Some(id.as_str()),
            Self::SecondaryZoneShown(on) => settings.secondary_zone_shown == Some(on),
            Self::SecondaryZone(ref zone) => settings.secondary_zone.as_deref() == Some(zone.as_str()),
            Self::InvitationsAutomatically(on) => settings.invitations_automatically == Some(on),
            Self::MeetLinksAutomatically(on) => settings.meet_links_automatically == Some(on),
            Self::Conversations(on) => settings.conversations == on,
            Self::SenderImages(on) => settings.sender_images == on,
            Self::UndoSendSeconds(seconds) => settings.undo_send_seconds == seconds,
            Self::SignExternal(on) => settings.sign_external == on,
            Self::AttachPublicKey(on) => settings.attach_public_key == on,
            Self::PlainText(on) => settings.plain_text == on,
            Self::RemoteContent(on) => settings.remote_content == on,
            Self::EmbeddedImages(on) => settings.embedded_images == on,
            Self::BlockTrackers(on) => settings.block_trackers == on,
            Self::UsageDiagnostics(on) => settings.usage_diagnostics == on,
            Self::WeekNumbers(on) => settings.week_numbers == Some(on),
        }
    }

    /// The web app's requests for it, in their order, against the account's `image_proxy` flags now: each a path under
    /// `mail/v4/settings` and its body. Usage diagnostics are a user setting of their own
    /// ([`OpenAccount::set_usage_diagnostics`]), so none here.
    fn requests(&self, image_proxy: u32) -> Vec<(&'static str, serde_json::Value)> {
        use serde_json::json;
        let flag = |on: bool| u8::from(on);
        match *self {
            // Proton's `VIEW_MODE`: 0 groups into conversations, 1 lists single messages.
            Self::Conversations(on) => vec![("viewmode", json!({ "ViewMode": flag(!on) }))],
            Self::SenderImages(on) => vec![("hide-sender-images", json!({ "HideSenderImages": flag(!on) }))],
            Self::UndoSendSeconds(seconds) => vec![("delaysend", json!({ "DelaySendSeconds": seconds }))],
            Self::SignExternal(on) => vec![("sign", json!({ "Sign": flag(on) }))],
            Self::AttachPublicKey(on) => vec![("attachpublic", json!({ "AttachPublicKey": flag(on) }))],
            // The web app's `updateDraftType`.
            Self::PlainText(on) => vec![("drafttype", json!({ "MIMEType": if on { "text/plain" } else { "text/html" } }))],
            Self::RemoteContent(on) => vec![("hide-remote-images", json!({ "HideRemoteImages": flag(!on) }))],
            Self::EmbeddedImages(on) => vec![("hide-embedded-images", json!({ "HideEmbeddedImages": flag(!on) }))],
            Self::BlockTrackers(true) => vec![("imageproxy", json!({ "ImageProxy": PROXY, "Action": 1 }))],
            // Off, the proxy's flags go one after the other, the one that stores content as attachments first, and
            // only those set: each answer holds the whole new value.
            Self::BlockTrackers(false) => [INCORPORATOR, PROXY]
                .into_iter()
                .filter(|bit| image_proxy & bit != 0)
                .map(|bit| ("imageproxy", json!({ "ImageProxy": bit, "Action": 0 })))
                .collect(),
            Self::UsageDiagnostics(_)
            | Self::WeekNumbers(_)
            | Self::WeekStart(_)
            | Self::DefaultCalendar(_)
            | Self::SecondaryZoneShown(_)
            | Self::SecondaryZone(_)
            | Self::InvitationsAutomatically(_)
            | Self::MeetLinksAutomatically(_) => Vec::new(),
        }
    }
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

    /// The account's settings at Proton that Preferences show, from the SDK's store, and the calendar's as kept
    /// (`calendar_settings`, asked of Proton once in a few minutes).
    pub async fn proton_settings(&self) -> Result<ProtonSettings, MailError> {
        let settings = MailSettings::get_or_default(&self.context().user_stash().connection()).await;
        let calendar = self.calendar_settings().await.ok();
        Ok(ProtonSettings {
            conversations: settings.view_mode == ViewMode::Conversations,
            sender_images: !settings.hide_sender_images,
            undo_send_seconds: settings.delay_send_seconds,
            sign_external: settings.sign,
            attach_public_key: settings.attach_public_key,
            plain_text: settings.draft_mime_type == MimeType::TextPlain,
            remote_content: !settings.hide_remote_images,
            embedded_images: !settings.hide_embedded_images,
            block_trackers: settings.image_proxy.0 & PROXY != 0,
            usage_diagnostics: self.usage_diagnostics().await?,
            week_numbers: calendar.as_ref().map(|calendar| calendar.week_numbers),
            week_start: self.week_start().await,
            default_calendar: calendar.as_ref().and_then(|calendar| calendar.default_calendar.clone()),
            secondary_zone_shown: calendar.as_ref().map(|calendar| calendar.secondary_zone_shown),
            secondary_zone: calendar.as_ref().and_then(|calendar| calendar.secondary_zone.clone()),
            invitations_automatically: calendar.as_ref().map(|calendar| calendar.invitations_automatically),
            meet_links_automatically: calendar.as_ref().map(|calendar| calendar.meet_links_automatically),
        })
    }

    /// Changes one of the account's settings at Proton, as Proton's web app does, keeps Proton's answer, and gives the
    /// settings as they now stand. A value the account has already asks Proton nothing; one change at a time per
    /// account. Proton refusing it leaves the setting as it was.
    pub async fn set_proton(&self, setting: ProtonSetting) -> Result<ProtonSettings, MailError> {
        if let Some(change) = setting.calendar_setting() {
            self.set_calendar_setting(change).await?;
            return self.proton_settings().await;
        }
        if let ProtonSetting::WeekStart(day) = setting {
            self.set_week_start(day).await?;
            return self.proton_settings().await;
        }
        let _one_at_a_time = self.settings_lock().lock().await;
        let now = self.proton_settings().await?;
        if setting.is_in(&now) {
            return Ok(now);
        }
        if let ProtonSetting::UsageDiagnostics(collect) = setting {
            self.set_usage_diagnostics(collect).await?;
            return self.proton_settings().await;
        }
        if let ProtonSetting::UndoSendSeconds(seconds) = setting
            && !UNDO_SEND_CHOICES.contains(&seconds)
        {
            return Err(MailError::Unsupported("an undo-send delay Proton's apps do not offer"));
        }
        let stored = MailSettings::get_or_default(&self.context().user_stash().connection()).await;
        for (name, body) in setting.requests(stored.image_proxy.0) {
            let request = HttpReq::new(Method::PUT, format!("/mail/v4/settings/{name}")).body_json(body).map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            let answer: MailAnswer = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            let mut settings = MailSettings::from(answer.mail_settings);
            self.context().user_stash().connection().write_tx(async |tx| settings.save(tx).await).await.map_err(sdk)?;
        }
        self.proton_settings().await
    }

    /// Changes "Week starts on" at Proton, as the web app's selector does (`WeekStartSelector.tsx`,
    /// `updateWeekStart`, `core/v4/settings/weekstart`), and keeps Proton's answer, so every window follows at once.
    /// `None` is the locale's own. The SDK knows Monday, Saturday and Sunday (the days Proton's apps give people in
    /// their own settings); another day is refused unsent. A day the account already has asks Proton nothing; one
    /// change at a time per account.
    pub async fn set_week_start(&self, day: Option<jiff::civil::Weekday>) -> Result<(), MailError> {
        use jiff::civil::Weekday;
        let value = match day {
            None => 0,
            Some(Weekday::Monday) => 1,
            Some(Weekday::Saturday) => 6,
            Some(Weekday::Sunday) => 7,
            Some(_) => return Err(MailError::Unsupported("a first day of the week Cera's settings do not offer")),
        };
        let _one_at_a_time = self.settings_lock().lock().await;
        if self.week_start().await == day {
            return Ok(());
        }
        let request = HttpReq::new(Method::PUT, "/core/v4/settings/weekstart")
            .body_json(serde_json::json!({ "WeekStart": value }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Answer = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let user = self.context().user_context();
        let mut settings = UserSettings::from(answer.user_settings);
        settings.remote_id = Some(user.user_id().to_owned());
        user.mail_stash().connection().write_tx(async |tx| settings.save(tx).await).await.map_err(sdk)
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
