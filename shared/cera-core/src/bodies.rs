//! A message opened for reading: its body cleaned by the SDK's HTML transformer (scripts and trackers removed, remote
//! content and embedded pictures hidden as the person's mail settings say), with the notices a window shows above it
//! (ARCHITECTURE.md, "Mail").

use mail_common::datatypes::LocalMessageId;
use mail_common::datatypes::message_banner::MessageBanner;
use mail_common::datatypes::theme::MailTheme;
use mail_common::decrypted_message::{ThemeOpts, TransformOpts};
use mail_common::ImagePolicy;
use mail_common::datatypes::Disposition;
use mail_common::models::{Attachment, Message};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// What to show of a body. `None` follows the person's mail settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Showing {
    /// The quoted text of earlier messages; hidden, as Proton's apps do, until the person asks for it.
    pub quote: bool,
    /// Pictures and other content from the web.
    pub remote_content: Option<bool>,
    /// Pictures sent inside the message.
    pub embedded_images: Option<bool>,
    /// The body in its own light colours even when the system is dark, for a body hard to read with Proton's dark
    /// colours put on it: what Proton's apps offer as viewing a message in light mode. Only a mail that paints a
    /// background of its own is shown light: one that does not is drawn on the window's background, in its style
    /// ([`Opened::own_background`]).
    pub light: bool,
}

/// A message's body, cleaned, for a web view with JavaScript off and no network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub from: String,
    /// The cleaned body as HTML (a plain-text body comes as HTML too).
    pub html: String,
    /// Whether a quote was left out ([`Showing::quote`]), so the window offers to show it.
    pub quote_hidden: bool,
    /// How many tracking parameters were taken out of the body's links.
    pub trackers_removed: usize,
    pub notices: Vec<Notice>,
    /// The body's links that are not to be opened without asking, normalised (`links::normal`), with why.
    pub link_warnings: Vec<(String, crate::links::Warning)>,
    /// The message itself is suspect (Proton's phishing or spam verdict, a failed domain check, a lookalike sender):
    /// every link in it asks first.
    pub suspect: bool,
    /// The mail paints a background of its own (`backgrounds`): it keeps it, and may be shown light. A mail that does
    /// not (plain text, HTML without one) comes with its page transparent, drawn on the window's own background in the
    /// window's light or dark style, and has no light or dark of its own to switch: the white backgrounds on its
    /// elements are left out (`backgrounds::without_page_backgrounds`), and the window puts its own link colour on its
    /// links (`backgrounds::window_links`).
    pub own_background: bool,
}

/// What a window says above a body. Times are seconds since the Unix epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    BlockedSender,
    /// Proton (`auto`) or the person took it for phishing.
    Phishing { auto: bool },
    /// Proton (`auto`) or the person took it for spam.
    Spam { auto: bool },
    Expires(u64),
    /// Deleted at that time, being in Spam or Trash.
    AutoDeleted(u64),
    /// A newsletter that can be unsubscribed from.
    Unsubscribe { already: bool },
    ScheduledSend(u64),
    Snoozed(u64),
    EmbeddedImagesHidden,
    RemoteContentHidden,
    UnableToDecrypt,
    /// The sender's domain failed its authentication (SPF, DKIM or DMARC).
    SenderNotAuthenticated,
}

impl From<MessageBanner> for Notice {
    fn from(banner: MessageBanner) -> Self {
        match banner {
            MessageBanner::BlockedSender => Self::BlockedSender,
            MessageBanner::PhishingAttempt { auto } => Self::Phishing { auto },
            MessageBanner::Spam { auto } => Self::Spam { auto },
            MessageBanner::Expiry { timestamp } => Self::Expires(timestamp.as_u64()),
            MessageBanner::AutoDelete { timestamp } => Self::AutoDeleted(timestamp.as_u64()),
            MessageBanner::UnsubscribeNewsletter { already_unsubscribed } => {
                Self::Unsubscribe { already: already_unsubscribed }
            }
            MessageBanner::ScheduledSend { timestamp } => Self::ScheduledSend(timestamp.as_u64()),
            MessageBanner::Snoozed { timestamp } => Self::Snoozed(timestamp.as_u64()),
            MessageBanner::EmbeddedImages => Self::EmbeddedImagesHidden,
            MessageBanner::RemoteContent => Self::RemoteContentHidden,
            MessageBanner::UnableToDecrypt => Self::UnableToDecrypt,
            MessageBanner::DomainAuthFail => Self::SenderNotAuthenticated,
        }
    }
}

/// A picture in a body, for the window's own URL scheme: its bytes and type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub data: Vec<u8>,
    pub mime: String,
}

/// A file a message carries, as its attachment cards show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageFile {
    /// Its local ID, for [`OpenAccount::message_file`].
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub mime: String,
    /// Whether it is a picture in the body.
    pub inline: bool,
}

impl OpenAccount {
    /// The files the message `id` carries, from its body's metadata (fetched from Proton when the SDK has not got
    /// the body yet, as [`OpenAccount::open`] does).
    pub async fn message_files(&self, id: u64) -> Result<Vec<MessageFile>, MailError> {
        let (_, body) = Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        Ok(body
            .metadata
            .attachments
            .iter()
            .map(|file| MessageFile {
                id: file.local_id.map(|id| id.as_u64()).unwrap_or_default(),
                name: file.filename.clone(),
                size: file.size,
                mime: file.mime_type.to_string(),
                inline: file.disposition == Disposition::Inline,
            })
            .collect())
    }

    /// The file `file` of a message ([`MessageFile::id`]) decrypted to a file for opening or saving, in the account's
    /// private folder that is cleared at each start and stop: where it is. Proton is asked for it once; it is kept
    /// encrypted across runs (`third_party/patches/0017`).
    pub async fn message_file(&self, file: u64) -> Result<std::path::PathBuf, MailError> {
        let context = self.context();
        let mut tether = context.user_stash().connection();
        let found = Attachment::get_attachment(context, file.into(), &mut tether).await.map_err(sdk)?;
        Ok(found.data_path)
    }

    /// A picture the opened body of message `id` asks for at `url`: one sent inside the message (`cid:`), or one
    /// from the web, through Proton's image proxy when the person has it on (and over `https`), as the web app
    /// loads it. A window asks only for what [`Opened::html`] shows, so remote pictures come only once the person
    /// let them ([`Showing::remote_content`]). An empty `url` (a picture hidden) gives no bytes.
    pub async fn picture(&self, id: u64, url: &str) -> Result<Picture, MailError> {
        let context = self.context();
        let (_, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        let loaded = body.load_image(context, url, ImagePolicy::Safe).await.map_err(sdk)?;
        Ok(Picture { data: loaded.data, mime: loaded.mime })
    }

    /// A message's body, cleaned, with its notices; fetched from Proton when the SDK has not got it yet.
    pub async fn open(&self, id: u64, showing: Showing) -> Result<Opened, MailError> {
        let context = self.context();
        let (from, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        // A body that cannot be decrypted is shown as the SDK has it (the armoured text, as plain text, escaped by its
        // transformer) under the `UnableToDecrypt` notice, as Proton's apps do: the person still sees who wrote it and
        // when, and that it is a key problem. The cause is for the log, never for the window.
        if let Some(error) = &body.decryption_error {
            tracing::warn!(message = id, "a message body could not be decrypted: {error}");
        }
        let html_body = body.mime_type == mail_common::models::MessageMimeType::TextHtml;
        let own_background = html_body && crate::backgrounds::paints_background(&body.body);
        // A body drawn on the window's background loses the white backgrounds on its elements before Proton's
        // transformer reads it, which would paint them in its own dark page colour (`backgrounds`).
        let mut body = body;
        if html_body && !own_background {
            body.body = crate::backgrounds::without_page_backgrounds(&body.body);
        }
        // Addresses written out in the text made links, as Proton's web app makes them, before the transformer reads
        // the body, so they are cleaned and judged as every link is (`linkify`). A plain-text body is made its page
        // here and given to the transformer as HTML, in place of its own plain-text pass, which reads text as HTML.
        if html_body {
            body.body = crate::linkify::in_html(&body.body);
        } else {
            body.body = crate::linkify::plain_text_page(&body.body);
            body.mime_type = mail_common::models::MessageMimeType::TextHtml;
        }
        let light = showing.light && own_background;
        let options = TransformOpts {
            show_block_quote: showing.quote,
            hide_remote_images: showing.remote_content.map(|show| !show),
            hide_embedded_images: showing.embedded_images.map(|show| !show),
            // The web views follow the system's light or dark look themselves (`prefers-color-scheme`), unless the
            // person asked for this body light: then only the light colours are put in, as Proton's apps put them
            // in for a light override on a device without that media query. A body with no background of its own
            // always follows the window.
            theme: light.then_some(ThemeOpts {
                current_theme: MailTheme::DarkMode,
                theme_override: Some(MailTheme::LightMode),
                supports_dark_mode_via_media_query: false,
            }),
            highlight_query: None,
        };
        let tether = context.user_stash().connection();
        let output = body.transformed(from.as_clear_text_str(), options, context, &tether).await;
        let notices: Vec<Notice> = output.body_banners.into_iter().map(Notice::from).collect();
        let flagged = notices
            .iter()
            .any(|notice| matches!(notice, Notice::Phishing { .. } | Notice::Spam { .. } | Notice::SenderNotAuthenticated));
        let suspect = flagged || self.sender_suspect(id).await;
        let known = self.lookalike_targets().await;
        let link_warnings = crate::links::links_in(&output.body)
            .into_iter()
            .filter_map(|(href, text)| {
                crate::links::judge(&href, Some(&text), known.iter().map(String::as_str)).map(|warning| (href, warning))
            })
            .collect();
        let html = if own_background { output.body } else { crate::backgrounds::on_window_background(&output.body) };
        Ok(Opened {
            from: from.as_clear_text_str().to_owned(),
            html,
            quote_hidden: !showing.quote && output.had_blockquote,
            trackers_removed: output.utm_stripped.len(),
            notices,
            link_warnings,
            suspect,
            own_background,
        })
    }
}
