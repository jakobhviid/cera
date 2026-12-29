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
    /// Whether the place `place` lists conversations: the account's setting, but Drafts, Sent, Scheduled and Outbox
    /// list single messages whatever it says, as Proton's apps list them (the SDK's `MailLabel::view_mode`, the web
    /// app's `isAlwaysMessageLabels`). In conversations there, Move to Trash on a reply's draft, or on a reply in Sent,
    /// moved its whole conversation, the mail received in it too. The store alone, no request.
    pub async fn lists_conversations(&self, place: u64) -> Result<bool, MailError> {
        use mail_common::models::MailLabel as _;
        use mail_core_common::models::Label;
        let tether = self.context().user_stash().connection();
        let conversations = self.reading().await?.conversations;
        let Some(label) = Label::load(mail_core_common::datatypes::LocalLabelId::from(place), &tether).await.map_err(sdk)? else {
            return Ok(conversations);
        };
        Ok(conversations && label.view_mode(&tether).await.map_err(sdk)? == ViewMode::Conversations)
    }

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

/// Proton's kinds of auto-reply schedule (`AutoReplyDuration`), in the web app's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    /// From one moment to another.
    Fixed,
    /// The chosen days of each week, between two times of day.
    Daily,
    /// From a day and time of each week to another.
    Weekly,
    /// From a day and time of each month to another.
    Monthly,
    /// Until it is turned off.
    Permanent,
}

impl Repeat {
    pub const ALL: [Repeat; 5] = [Repeat::Fixed, Repeat::Daily, Repeat::Weekly, Repeat::Monthly, Repeat::Permanent];

    fn code(self) -> u8 {
        match self {
            Self::Fixed => 0,
            Self::Daily => 1,
            Self::Weekly => 2,
            Self::Monthly => 3,
            Self::Permanent => 4,
        }
    }

    fn of(code: u64) -> Self {
        match code {
            1 => Self::Daily,
            2 => Self::Weekly,
            3 => Self::Monthly,
            4 => Self::Permanent,
            _ => Self::Fixed,
        }
    }

    /// The web app's words for it (`getDurationOptions`).
    pub fn words(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed duration",
            Self::Daily => "Repeat daily",
            Self::Weekly => "Repeat weekly",
            Self::Monthly => "Repeat monthly",
            Self::Permanent => "Permanent",
        }
    }
}

/// When an auto-reply answers, as the web app's form holds it (`toDateTimes`, `toUnixTime` in
/// `packages/mail-settings/autoReply/AutoReplyForm/useAutoReplyForm.ts`). Days of the week count from Sunday (0), as
/// JavaScript's `getDay` does; days of the month from the first (0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Schedule {
    /// From `start` to `end`, each a date and time in the auto-reply's zone.
    Fixed { start: jiff::civil::DateTime, end: jiff::civil::DateTime },
    /// On each of `days`, from `start` to `end`.
    Daily { days: Vec<u8>, start: jiff::civil::Time, end: jiff::civil::Time },
    Weekly { start_day: u8, start: jiff::civil::Time, end_day: u8, end: jiff::civil::Time },
    Monthly { start_day: u8, start: jiff::civil::Time, end_day: u8, end: jiff::civil::Time },
    Permanent,
}

/// The account's auto-reply at Proton (`MailSettings.AutoResponder`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoReply {
    pub enabled: bool,
    /// What it answers, in HTML.
    pub message: String,
    /// Proton's subject for the answer: "Auto", which the web app never changes.
    pub subject: String,
    pub repeat: Repeat,
    pub days_selected: Vec<u8>,
    /// Unix seconds for a fixed schedule; seconds into the day, week or month for a repeating one.
    pub start_time: i64,
    pub end_time: i64,
    /// The zone a fixed schedule's dates are in (an IANA name).
    pub zone: String,
}

/// The longest message the web app's auto-reply takes (`AUTO_REPLY_MAX_LENGTH`), and its words past it.
pub const AUTO_REPLY_LONGEST: usize = 10_000;
pub const AUTO_REPLY_TOO_LONG: &str = "Auto-reply message exceeds the allowed length. Please shorten it to fit within the limit.";

/// The web app's refusal on a free plan, and where it says the feature is.
pub const AUTO_REPLY_PAID: &str = "Automatic replies is a paid feature. Please upgrade to a paid account to use this feature.";
pub const AUTO_REPLY_PLANS: &str = "Included with Mail Plus, Proton Unlimited, and Proton for Business.";

/// The web app's message for a new auto-reply.
pub const AUTO_REPLY_DEFAULT: &str = "I'm out of the office with limited access to my email.";

const DAY: i64 = 86_400;

impl AutoReply {
    /// A new auto-reply as the web app's form starts one (`getDefaultAutoResponder`): fixed, from now to a week and
    /// two hours on, in `zone`, the message kept from `kept` if it has one.
    pub fn new_default(kept: Option<&AutoReply>, zone: &str, now: jiff::Timestamp) -> Self {
        let end = now.as_second() + 7 * DAY + 2 * 3600;
        Self {
            enabled: true,
            message: kept.map(|kept| kept.message.clone()).filter(|message| !message.is_empty()).unwrap_or_else(|| AUTO_REPLY_DEFAULT.to_owned()),
            subject: "Auto".to_owned(),
            repeat: Repeat::Fixed,
            days_selected: Vec::new(),
            start_time: now.as_second(),
            end_time: end,
            zone: zone.to_owned(),
        }
    }

    /// Its schedule in the form's terms; a time Proton holds that the zone cannot read is the epoch.
    pub fn schedule(&self) -> Schedule {
        let zone = jiff::tz::TimeZone::get(&self.zone).unwrap_or(jiff::tz::TimeZone::UTC);
        let civil = |seconds: i64| {
            jiff::Timestamp::from_second(seconds).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(zone.clone()).datetime()
        };
        let time = |seconds: i64| {
            let within = seconds.rem_euclid(DAY);
            jiff::civil::Time::new(i8::try_from(within / 3600).unwrap_or(0), i8::try_from(within % 3600 / 60).unwrap_or(0), 0, 0).unwrap_or_default()
        };
        let day = |seconds: i64, of: i64| u8::try_from(seconds.div_euclid(DAY).rem_euclid(of)).unwrap_or(0);
        match self.repeat {
            Repeat::Permanent => Schedule::Permanent,
            Repeat::Fixed => {
                // The form keeps minutes alone.
                let minutes = |at: jiff::civil::DateTime| at.with().second(0).subsec_nanosecond(0).build().unwrap_or(at);
                Schedule::Fixed { start: minutes(civil(self.start_time)), end: minutes(civil(self.end_time)) }
            }
            Repeat::Daily => Schedule::Daily { days: self.days_selected.clone(), start: time(self.start_time), end: time(self.end_time) },
            Repeat::Weekly => Schedule::Weekly {
                start_day: day(self.start_time, 7),
                start: time(self.start_time),
                end_day: day(self.end_time, 7),
                end: time(self.end_time),
            },
            Repeat::Monthly => Schedule::Monthly {
                start_day: day(self.start_time, 31),
                start: time(self.start_time),
                end_day: day(self.end_time, 31),
                end: time(self.end_time),
            },
        }
    }

    /// The auto-reply with `schedule`, its times as Proton keeps them (`toAutoResponder`). A fixed schedule's dates
    /// are read in the auto-reply's zone.
    pub fn with_schedule(&self, schedule: &Schedule) -> Self {
        let zone = jiff::tz::TimeZone::get(&self.zone).unwrap_or(jiff::tz::TimeZone::UTC);
        let seconds = |time: jiff::civil::Time| i64::from(time.hour()) * 3600 + i64::from(time.minute()) * 60;
        let at = |when: jiff::civil::DateTime| when.to_zoned(zone.clone()).map_or(0, |zoned| zoned.timestamp().as_second());
        let (repeat, days, start, end) = match schedule {
            Schedule::Permanent => (Repeat::Permanent, Vec::new(), 0, 0),
            Schedule::Fixed { start, end } => (Repeat::Fixed, Vec::new(), at(*start), at(*end)),
            Schedule::Daily { days, start, end } => (Repeat::Daily, days.clone(), seconds(*start), seconds(*end)),
            Schedule::Weekly { start_day, start, end_day, end } => {
                (Repeat::Weekly, Vec::new(), i64::from(*start_day) * DAY + seconds(*start), i64::from(*end_day) * DAY + seconds(*end))
            }
            Schedule::Monthly { start_day, start, end_day, end } => {
                (Repeat::Monthly, Vec::new(), i64::from(*start_day) * DAY + seconds(*start), i64::from(*end_day) * DAY + seconds(*end))
            }
        };
        Self { repeat, days_selected: days, start_time: start, end_time: end, ..self.clone() }
    }

    /// Whether Proton answers mail with it at `now` (Unix seconds): on, and for a fixed schedule within it.
    pub fn answering_at(&self, now: i64) -> bool {
        self.enabled && (self.repeat != Repeat::Fixed || (self.start_time <= now && now < self.end_time))
    }

    fn from_json(value: &serde_json::Value) -> Self {
        let number = |key: &str| value[key].as_i64().or_else(|| value[key].as_str().and_then(|text| text.parse().ok())).unwrap_or(0);
        let days = value["DaysSelected"]
            .as_array()
            .map(|days| {
                days.iter()
                    .filter_map(|day| day.as_u64().or_else(|| day.as_str().and_then(|text| text.parse().ok())))
                    .filter_map(|day| u8::try_from(day).ok())
                    .collect()
            })
            .unwrap_or_default();
        let enabled = value["IsEnabled"].as_bool().unwrap_or_else(|| value["IsEnabled"].as_u64().is_some_and(|on| on != 0));
        Self {
            enabled,
            message: value["Message"].as_str().unwrap_or_default().to_owned(),
            subject: value["Subject"].as_str().filter(|subject| !subject.is_empty()).unwrap_or("Auto").to_owned(),
            repeat: Repeat::of(u64::try_from(number("Repeat")).unwrap_or(0)),
            days_selected: days,
            start_time: number("StartTime"),
            end_time: number("EndTime"),
            zone: value["Zone"].as_str().unwrap_or_default().to_owned(),
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "StartTime": self.start_time,
            "EndTime": self.end_time,
            "Repeat": self.repeat.code(),
            "DaysSelected": self.days_selected,
            "Subject": self.subject,
            "Message": self.message,
            "IsEnabled": self.enabled,
            "Zone": self.zone,
        })
    }
}

/// The account's auto-reply as last read from Proton or written to it, and when.
#[derive(Default)]
pub struct KeptAutoReply(tokio::sync::Mutex<Option<(std::time::Instant, AutoReply)>>);

/// How long a read auto-reply stands before Preferences ask for it again.
const AUTO_REPLY_KEPT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl OpenAccount {
    /// The account's auto-reply, kept a few minutes: within them a look asks nothing. The SDK keeps mail settings
    /// without it (its type drops `AutoResponder`), so Cera asks for the mail settings as the web app asks at each
    /// load (`GET mail/v4/settings`), once per run for the account's notice and again when Preferences look after
    /// the few minutes (ARCHITECTURE.md, "Using the SDK"). Each read tells the account's notice.
    pub async fn auto_reply(&self) -> Result<AutoReply, MailError> {
        let mut kept = self.kept_auto_reply().0.lock().await;
        if let Some((at, reply)) = &*kept
            && at.elapsed() < AUTO_REPLY_KEPT
        {
            return Ok(reply.clone());
        }
        let request = crate::api::get("/mail/v4/settings", &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: serde_json::Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let reply = AutoReply::from_json(&answer["MailSettings"]["AutoResponder"]);
        self.tell_auto_reply(&reply);
        *kept = Some((std::time::Instant::now(), reply.clone()));
        Ok(reply)
    }

    /// The auto-reply as last read, asking nothing; none before the first read.
    pub async fn auto_reply_kept(&self) -> Option<AutoReply> {
        self.kept_auto_reply().0.lock().await.as_ref().map(|(_, reply)| reply.clone())
    }

    /// Reads the auto-reply once in the run, for the account's notice: nothing when it has been read already.
    pub async fn learn_auto_reply(&self) -> Result<(), MailError> {
        if self.auto_reply_kept().await.is_none() {
            self.auto_reply().await?;
        }
        Ok(())
    }

    /// Sets the account's auto-reply at Proton, as the web app's Save does (`PUT mail/v4/settings/autoresponder`):
    /// one request, Proton's answer kept. Turning one on or changing it is refused unsent on a free plan, in the web
    /// app's words; turning it off is asked of Proton on any plan, so an auto-reply left on from a paid plan can be
    /// stopped (the web app's switch refuses that too).
    pub async fn set_auto_reply(&self, reply: &AutoReply) -> Result<AutoReply, MailError> {
        let _one_at_a_time = self.settings_lock().lock().await;
        if reply.enabled && !self.paid_mail().await? {
            return Err(MailError::Proton(crate::problem::Problem::Refused { code: 0, message: AUTO_REPLY_PAID.to_owned() }));
        }
        if reply.message.chars().count() > AUTO_REPLY_LONGEST {
            return Err(MailError::Proton(crate::problem::Problem::Refused { code: 0, message: AUTO_REPLY_TOO_LONG.to_owned() }));
        }
        let request = HttpReq::new(Method::PUT, "/mail/v4/settings/autoresponder")
            .body_json(serde_json::json!({ "AutoResponder": reply.to_json() }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: serde_json::Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let kept = match answer.get("MailSettings") {
            Some(settings) => {
                // The rest of the answer is the SDK's to keep, as with every other mail setting.
                if let Ok(api) = serde_json::from_value::<ApiMailSettings>(settings.clone()) {
                    let mut stored = MailSettings::from(api);
                    self.context().user_stash().connection().write_tx(async |tx| stored.save(tx).await).await.map_err(sdk)?;
                }
                if settings.get("AutoResponder").is_some() { AutoReply::from_json(&settings["AutoResponder"]) } else { reply.clone() }
            }
            None => reply.clone(),
        };
        self.tell_auto_reply(&kept);
        *self.kept_auto_reply().0.lock().await = Some((std::time::Instant::now(), kept.clone()));
        Ok(kept)
    }

    fn tell_auto_reply(&self, reply: &AutoReply) {
        let window = reply.enabled.then(|| if reply.repeat == Repeat::Fixed { (reply.start_time, reply.end_time) } else { (i64::MIN, i64::MAX) });
        self.account_standing().set_auto_reply_window(window);
    }

    /// Proton's "Use folder colors" and "Inherit color from parent folder" (`EnableFolderColor`,
    /// `InheritParentFolderColor`), from the SDK's store: asks nothing.
    pub async fn folder_colours(&self) -> (bool, bool) {
        let settings = MailSettings::get_or_default(&self.context().user_stash().connection()).await;
        (settings.enable_folder_color, settings.inherit_parent_folder_color)
    }

    /// Turns "Use folder colors" (`inherit` false) or "Inherit color from parent folder" (`inherit` true) on or
    /// off at Proton, as the web app's Folders page does (`mail/v4/settings/enablefoldercolor`,
    /// `inheritparentfoldercolor`): one request, none for the value the account has, Proton's answer kept in the
    /// store so the sidebar follows at once.
    pub async fn set_folder_colour(&self, inherit: bool, on: bool) -> Result<(), MailError> {
        let _one_at_a_time = self.settings_lock().lock().await;
        let (enabled, inherited) = self.folder_colours().await;
        if (if inherit { inherited } else { enabled }) == on {
            return Ok(());
        }
        let (name, body) = if inherit {
            ("inheritparentfoldercolor", serde_json::json!({ "InheritParentFolderColor": u8::from(on) }))
        } else {
            ("enablefoldercolor", serde_json::json!({ "EnableFolderColor": u8::from(on) }))
        };
        let request = HttpReq::new(Method::PUT, format!("/mail/v4/settings/{name}")).body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: MailAnswer = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        let mut settings = MailSettings::from(answer.mail_settings);
        self.context().user_stash().connection().write_tx(async |tx| settings.save(tx).await).await.map_err(sdk)
    }
}

#[cfg(test)]
mod auto_reply_tests {
    use super::*;
    use jiff::civil::{date, time};

    fn reply(repeat: Repeat, start: i64, end: i64) -> AutoReply {
        AutoReply { enabled: true, message: "Away".into(), subject: "Auto".into(), repeat, days_selected: vec![1, 2], start_time: start, end_time: end, zone: "Europe/Copenhagen".into() }
    }

    #[test]
    fn a_fixed_schedule_is_read_in_its_zone_and_written_back() {
        let start = date(2026, 12, 24).at(9, 30, 0, 0);
        let end = date(2027, 1, 2).at(17, 0, 0, 0);
        let written = reply(Repeat::Fixed, 0, 0).with_schedule(&Schedule::Fixed { start, end });
        // 9:30 in Copenhagen, in winter, is 8:30 UTC.
        assert_eq!(written.start_time, jiff::civil::date(2026, 12, 24).at(8, 30, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).unwrap().timestamp().as_second());
        assert_eq!(written.schedule(), Schedule::Fixed { start, end });
        assert!(written.answering_at(written.start_time) && !written.answering_at(written.end_time));
    }

    #[test]
    fn a_repeating_schedule_is_seconds_into_its_day_week_or_month() {
        let weekly = reply(Repeat::Weekly, 0, 0).with_schedule(&Schedule::Weekly { start_day: 5, start: time(18, 0, 0, 0), end_day: 1, end: time(8, 15, 0, 0) });
        assert_eq!((weekly.start_time, weekly.end_time), (5 * DAY + 18 * 3600, DAY + 8 * 3600 + 15 * 60));
        assert_eq!(weekly.schedule(), Schedule::Weekly { start_day: 5, start: time(18, 0, 0, 0), end_day: 1, end: time(8, 15, 0, 0) });
        let monthly = reply(Repeat::Monthly, 30 * DAY + 3600, 2 * DAY);
        assert_eq!(monthly.schedule(), Schedule::Monthly { start_day: 30, start: time(1, 0, 0, 0), end_day: 2, end: time(0, 0, 0, 0) });
        let daily = reply(Repeat::Daily, 9 * 3600, 17 * 3600);
        assert_eq!(daily.schedule(), Schedule::Daily { days: vec![1, 2], start: time(9, 0, 0, 0), end: time(17, 0, 0, 0) });
        assert!(daily.answering_at(0), "a repeating one is on whenever it is on");
        assert_eq!(reply(Repeat::Permanent, 5, 6).with_schedule(&Schedule::Permanent).start_time, 0);
    }

    #[test]
    fn protons_auto_reply_reads_as_it_comes() {
        let read = AutoReply::from_json(&serde_json::json!({
            "StartTime": 0, "EndTime": 0, "Repeat": 0, "DaysSelected": [], "Subject": "Auto", "Message": "", "IsEnabled": false, "Zone": "Europe/Zurich",
        }));
        assert!(!read.enabled && read.repeat == Repeat::Fixed && read.zone == "Europe/Zurich");
        let none = AutoReply::from_json(&serde_json::Value::Null);
        assert!(!none.enabled && none.subject == "Auto");
        let new = AutoReply::new_default(Some(&read), "Europe/Copenhagen", jiff::Timestamp::from_second(1_000_000).unwrap());
        assert_eq!((new.message.as_str(), new.end_time - new.start_time), (AUTO_REPLY_DEFAULT, 7 * DAY + 2 * 3600));
    }
}
