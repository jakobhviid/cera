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
use mail_stash::orm::Model as _;

use serde::{Deserialize, Serialize};

use crate::core::OpenAccount;
use crate::preferences::MessageBackgrounds;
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
    /// The message's own background, its switch of three (DESIGN.md, "Message backgrounds").
    pub background: Background,
    /// What Standard is (Preferences, Mail: Message Backgrounds).
    pub standard: MessageBackgrounds,
}

impl Showing {
    /// Whether a body is shown light, on a white page in its own light colours as it was made, for a mail that paints a
    /// background of its own (`own_background`) or not. Otherwise it is dark: a mail with a background of its own in
    /// Proton's dark colours when the window is dark (the web view's `prefers-color-scheme`), one without on the
    /// window's own background, in the window's style.
    pub fn light(self, own_background: bool) -> bool {
        match self.background {
            Background::Light => true,
            Background::Dark => false,
            Background::Standard => match self.standard {
                MessageBackgrounds::Automatic => own_background,
                MessageBackgrounds::EveryLight => true,
                MessageBackgrounds::EveryDark => false,
            },
        }
    }
}

/// A message's own background in the dark style, its switch of three (DESIGN.md, "Message backgrounds"): Standard, as
/// Preferences say ([`MessageBackgrounds`]); Light, on a white page as the message was made; Dark, on the window (a
/// mail with a background of its own in Proton's dark colours). What Proton's apps offer as viewing a message in light
/// mode, for every message and both ways. Asks Proton nothing: the body is read again from the store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Background {
    #[default]
    Standard,
    Light,
    Dark,
}

impl Background {
    pub const ALL: [Background; 3] = [Background::Standard, Background::Light, Background::Dark];

    /// Its words in the switcher.
    pub fn title(self) -> &'static str {
        match self {
            Background::Standard => "Standard",
            Background::Light => "Light",
            Background::Dark => "Dark",
        }
    }

    /// Its name as a window action's target and in the file.
    pub fn key(self) -> &'static str {
        match self {
            Background::Standard => "standard",
            Background::Light => "light",
            Background::Dark => "dark",
        }
    }

    pub fn parse(key: &str) -> Option<Background> {
        Background::ALL.into_iter().find(|background| background.key() == key)
    }
}

/// The switcher's tooltip.
pub const BACKGROUND_TIP: &str = "Message Background";

/// The file's name in the data folder: what the person chose of [`Background`] for each sender.
pub const BACKGROUNDS_FILE: &str = "message-backgrounds.json";

/// The background the person last chose on a message from each sender, Light or Dark (Standard is no entry): a
/// sender's next message opens so. Kept on this computer in the data folder, a view of Cera's own ("What Cera may keep
/// itself"); never at Proton. A sender is one address whichever account it wrote to, so it is no account's state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BySender {
    chosen: std::collections::BTreeMap<String, Background>,
}

impl BySender {
    /// What was chosen for `sender`, else Standard.
    pub fn get(&self, sender: &str) -> Background {
        self.chosen.get(&sender.trim().to_lowercase()).copied().unwrap_or_default()
    }

    /// Keeps `background` for `sender`; Standard forgets the sender. Whether anything changed.
    pub fn set(&mut self, sender: &str, background: Background) -> bool {
        let sender = sender.trim().to_lowercase();
        if sender.is_empty() {
            return false;
        }
        match background {
            Background::Standard => self.chosen.remove(&sender).is_some(),
            chosen => self.chosen.insert(sender, chosen) != Some(chosen),
        }
    }

    /// What is kept at `path`; nothing where there is no file yet or it cannot be read.
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(json) = std::fs::read(path) else { return Self::default() };
        let kept: std::collections::BTreeMap<String, String> = serde_json::from_slice(&json).unwrap_or_default();
        let chosen = kept
            .into_iter()
            .filter_map(|(sender, key)| Background::parse(&key).filter(|chosen| *chosen != Background::Standard).map(|chosen| (sender, chosen)))
            .collect();
        Self { chosen }
    }

    /// Keeps it at `path`, whole or not at all: written beside it, then put in its place.
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let beside = path.with_extension("json.new");
        std::fs::write(&beside, json)?;
        std::fs::rename(&beside, path)
    }
}

/// A message's body, cleaned, for a web view with JavaScript off and no network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub from: String,
    /// The cleaned body as HTML (a plain-text body comes as HTML too).
    pub html: String,
    /// Whether a quote was left out ([`Showing::quote`]), so the window offers to show it.
    pub quote_hidden: bool,
    /// The body quotes earlier messages, shown or left out: the window offers Show Quoted Text or Hide Quoted Text. A
    /// body asked for with its quote shown ([`Showing::quote`]) is taken to have one, as the window asks only then.
    pub quote: bool,
    pub notices: Vec<Notice>,
    /// The body's links that are not to be opened without asking, normalised (`links::normal`), with why.
    pub link_warnings: Vec<(String, crate::links::Warning)>,
    /// The message itself is suspect (Proton's phishing or spam verdict, a failed domain check, a lookalike sender):
    /// every link in it asks first.
    pub suspect: bool,
    /// The mail paints a background of its own (`backgrounds`): it keeps it, light or in Proton's dark colours.
    pub own_background: bool,
    /// It is shown light ([`Showing::light`]): on a white page in its own light colours, as it was made.
    pub light: bool,
}

impl Opened {
    /// The body is drawn on the window's own background, in the window's light or dark style: a mail with no
    /// background of its own (plain text, HTML without one) not shown light. Its page comes transparent, the white
    /// backgrounds on its elements left out (`backgrounds::without_page_backgrounds`), and the window puts its own link
    /// colour on its links (`backgrounds::window_links`).
    pub fn on_window(&self) -> bool {
        !self.own_background && !self.light
    }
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
    /// The sender asks for a read receipt (`read_receipt`), and whether it has been sent.
    ReadReceipt { sent: bool },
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

impl Notice {
    /// The notice has a button that does something (Load, Show, Not Spam, Unsubscribe, a scheduled message's Edit…):
    /// such a notice is never left out ([`notice_lines`]).
    pub fn acts(&self) -> bool {
        matches!(
            self,
            Self::Phishing { .. }
                | Self::Spam { .. }
                | Self::Unsubscribe { already: false }
                | Self::ScheduledSend(_)
                | Self::RemoteContentHidden
                | Self::EmbeddedImagesHidden
                | Self::ReadReceipt { sent: false }
        )
    }

    /// Where it stands among the lines: Proton's verdict first, then the sender, the clock, what is hidden, the list.
    fn rank(&self) -> i32 {
        match self {
            Self::UnableToDecrypt => -1,
            Self::Phishing { .. } | Self::Spam { .. } | Self::SenderNotAuthenticated => 0,
            Self::BlockedSender => 1,
            Self::Expires(_) | Self::AutoDeleted(_) | Self::ScheduledSend(_) | Self::Snoozed(_) => 2,
            Self::RemoteContentHidden | Self::EmbeddedImagesHidden => 3,
            Self::Unsubscribe { .. } => 4,
            Self::ReadReceipt { .. } => 5,
        }
    }
}

/// One line of notices above a body (DESIGN.md, "Notices between head and body").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeLine {
    One(Notice),
    /// Remote content and the pictures inside both hidden: one line, with Load and Show.
    Hidden,
}

/// How many lines of notices a body has above it at most, besides those with a button, which are never left out.
pub const NOTICE_LINES: usize = 3;

/// The lines a window shows above a body for its `notices`, in order: Proton's verdict first, then the sender, the
/// clock, what is hidden and the mailing list. Every notice with a button stays ([`Notice::acts`]), so Load, Show, Not
/// Spam and Unsubscribe are never lost to the cap; the others fill the lines left of [`NOTICE_LINES`]. Remote content
/// and pictures both hidden are one line, with both buttons.
pub fn notice_lines(notices: &[Notice]) -> Vec<NoticeLine> {
    let mut sorted: Vec<&Notice> = notices.iter().collect();
    sorted.sort_by_key(|notice| notice.rank());
    let both = notices.contains(&Notice::RemoteContentHidden) && notices.contains(&Notice::EmbeddedImagesHidden);
    let mut lines: Vec<(NoticeLine, bool)> = Vec::new();
    for notice in sorted {
        match notice {
            Notice::RemoteContentHidden | Notice::EmbeddedImagesHidden if both => {
                if !lines.iter().any(|(line, _)| *line == NoticeLine::Hidden) {
                    lines.push((NoticeLine::Hidden, true));
                }
            }
            notice => lines.push((NoticeLine::One(notice.clone()), notice.acts())),
        }
    }
    let acting = lines.iter().filter(|(_, acts)| *acts).count();
    let mut room = NOTICE_LINES.saturating_sub(acting);
    lines
        .into_iter()
        .filter(|(_, acts)| {
            if *acts {
                return true;
            }
            let kept = room > 0;
            room = room.saturating_sub(1);
            kept
        })
        .map(|(line, _)| line)
        .collect()
}

/// A picture in a body, for the window's own URL scheme: its bytes and type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub data: Vec<u8>,
    pub mime: String,
}

/// Whether a body's picture at `url` comes from the web (through Proton's proxy), not from inside the message.
fn from_the_web(url: &str) -> bool {
    let scheme = url.trim().split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https" | "proton-http" | "proton-https"))
}

/// How many bytes of remote pictures an account keeps for the run; past it, the oldest go first.
const PICTURES_KEPT_BYTES: usize = 64 * 1024 * 1024;

/// How long a remote picture that could not be fetched is not asked for again: a reload does not ask the proxy for
/// it once more, and a picture that failed for a moment comes on a later opening.
const FAILED_KEPT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// The remote pictures of an account's bodies, kept in memory for the run by their address (the same picture in
/// two messages is one), at most [`PICTURES_KEPT_BYTES`]: never on the disk, gone when Cera stops. Each is fetched
/// once at a time, so two asks at once share one request.
pub(crate) struct KeptPictures {
    inner: std::sync::Mutex<KeptInner>,
    /// How many bytes it keeps: [`PICTURES_KEPT_BYTES`].
    cap: usize,
}

impl Default for KeptPictures {
    fn default() -> Self {
        Self { inner: Default::default(), cap: PICTURES_KEPT_BYTES }
    }
}

#[derive(Default)]
struct KeptInner {
    by_url: std::collections::HashMap<String, std::sync::Arc<tokio::sync::OnceCell<KeptPicture>>>,
    /// The addresses in the order they were kept, oldest first, for letting go past the cap.
    order: std::collections::VecDeque<String>,
    bytes: usize,
}

#[derive(Clone)]
enum KeptPicture {
    Got(Picture),
    Failed { why: String, at: std::time::Instant },
}

impl KeptPictures {
    /// The picture at `url`, kept, or fetched by `load` and kept.
    async fn get_or_fetch(
        &self,
        url: &str,
        load: impl std::future::Future<Output = Result<Picture, MailError>>,
    ) -> Result<Picture, MailError> {
        let cell = {
            let mut inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let stale = inner.by_url.get(url).and_then(|cell| cell.get()).is_some_and(
                |kept| matches!(kept, KeptPicture::Failed { at, .. } if at.elapsed() >= FAILED_KEPT),
            );
            if stale {
                inner.by_url.remove(url);
                inner.order.retain(|kept| kept != url);
            }
            if !inner.by_url.contains_key(url) {
                inner.order.push_back(url.to_owned());
            }
            std::sync::Arc::clone(inner.by_url.entry(url.to_owned()).or_default())
        };
        let fetched = std::sync::atomic::AtomicBool::new(false);
        let fetching = &fetched;
        let kept = cell
            .get_or_init(|| async move {
                fetching.store(true, std::sync::atomic::Ordering::Relaxed);
                match load.await {
                    Ok(picture) => KeptPicture::Got(picture),
                    Err(error) => KeptPicture::Failed { why: error.to_string(), at: std::time::Instant::now() },
                }
            })
            .await
            .clone();
        if fetched.load(std::sync::atomic::Ordering::Relaxed) && let KeptPicture::Got(picture) = &kept {
            self.counted(url, &cell, picture.data.len());
        }
        match kept {
            KeptPicture::Got(picture) => Ok(picture),
            KeptPicture::Failed { why, .. } => Err(MailError::Sdk(why)),
        }
    }

    /// Counts a picture just kept, and lets the oldest go while the kept ones are past the cap (never the one just
    /// kept).
    fn counted(&self, url: &str, cell: &std::sync::Arc<tokio::sync::OnceCell<KeptPicture>>, bytes: usize) {
        let mut inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // One let go while it was being fetched is not kept, so not counted.
        if !inner.by_url.get(url).is_some_and(|kept| std::sync::Arc::ptr_eq(kept, cell)) {
            return;
        }
        inner.bytes += bytes;
        while inner.bytes > self.cap {
            let Some(oldest) = inner.order.pop_front() else { break };
            if oldest == url {
                inner.order.push_back(oldest);
                if inner.order.len() == 1 {
                    break;
                }
                continue;
            }
            if let Some(gone) = inner.by_url.remove(&oldest)
                && let Some(KeptPicture::Got(picture)) = gone.get()
            {
                inner.bytes = inner.bytes.saturating_sub(picture.data.len());
            }
        }
    }
}

/// A file a message carries, as its attachment cards show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageFile {
    /// Its local ID, for [`OpenAccount::message_file`].
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub mime: String,
    /// Whether it is a picture in the body: sent inline with a Content-ID, by which the body shows it. A file sent
    /// inline without one (a PDF from Apple Mail or a phone) is shown by nothing and keeps its card, as in Proton's
    /// web app (`getPureAttachments`).
    pub inline: bool,
}

impl OpenAccount {
    /// The files the message `id` carries, from its body's metadata (fetched from Proton when the SDK has not got
    /// the body yet, as [`OpenAccount::open`] does).
    ///
    /// A file the store has no ID for (one not yet stored) is left out: it could be neither fetched nor opened, and
    /// as ID 0 it would act on no file, or on the wrong one.
    pub async fn message_files(&self, id: u64) -> Result<Vec<MessageFile>, MailError> {
        let (_, body) = Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await.map_err(sdk)?;
        let tether = self.context().user_stash().connection();
        let mut files = Vec::new();
        for file in &body.metadata.attachments {
            let Some(local) = file.local_id else { continue };
            // The Content-ID is the stored file's; the body's metadata does not carry it.
            let inline = file.disposition == Disposition::Inline
                && Attachment::load(local, &tether).await.map_err(sdk)?.is_some_and(|stored| stored.content_id.is_some());
            files.push(MessageFile {
                id: local.as_u64(),
                name: file.filename.clone(),
                size: file.size,
                mime: file.mime_type.to_string(),
                inline,
            });
        }
        Ok(files)
    }

    /// The file `file` of a message ([`MessageFile::id`]) decrypted to a file for opening or saving, in the account's
    /// private folder that is cleared at each start and stop: where it is. Proton is asked for it once; it is kept
    /// encrypted across runs (`third_party/patches/0017`).
    pub async fn message_file(&self, file: u64) -> Result<std::path::PathBuf, MailError> {
        // One fetch per file at a time, shared with the preview's, Save's and a drag's (`files::FileLocks`).
        self.file_locks()
            .one_at_a_time(file, async {
                let context = self.context();
                let mut tether = context.user_stash().connection();
                let found = Attachment::get_attachment(context, file.into(), &mut tether).await.map_err(sdk)?;
                Ok(found.data_path)
            })
            .await
    }

    /// A picture the opened body of message `id` asks for at `url`: one sent inside the message (`cid:`), or one
    /// from the web, through Proton's image proxy when the person has it on (and over `https`), as the web app
    /// loads it. A window asks only for what [`Opened::html`] shows, so remote pictures come only once the person
    /// let them ([`Showing::remote_content`]). An empty `url` (a picture hidden) gives no bytes.
    ///
    /// A picture from the web is kept for the run ([`KeptPictures`]): a body shown again (Load, Show Quoted Text, the
    /// light or dark switch, the conversation opened again) asks the proxy nothing, and one asked for twice at once is
    /// fetched once. The SDK keeps none (its image loader asks every time) and the web views' session is ephemeral.
    /// One sent inside the message is kept by the SDK, encrypted, as an attachment.
    pub async fn picture(&self, id: u64, url: &str) -> Result<Picture, MailError> {
        let load = async {
            let context = self.context();
            let (_, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
            let loaded = body.load_image(context, url, ImagePolicy::Safe).await.map_err(sdk)?;
            Ok(Picture { data: loaded.data, mime: loaded.mime })
        };
        if !from_the_web(url) {
            return load.await;
        }
        self.kept_pictures().get_or_fetch(url, load).await
    }

    /// The name of the file a picture of message `id` at `url` is, for a picture sent inside the message (`cid:`): the
    /// attachment's own, by its Content-ID, so a picture dragged out of the body lands under it and not under a name the
    /// web view makes up ("Unknown.png"). None for a picture from the web, or one the message has no file for. Reads the
    /// store alone.
    pub async fn picture_name(&self, id: u64, url: &str) -> Option<String> {
        let wanted = url.strip_prefix("cid:")?.trim().trim_matches(['<', '>']).to_owned();
        let (_, body) = Message::message_body_with_sender(self.context(), LocalMessageId::from(id)).await.ok()?;
        let tether = self.context().user_stash().connection();
        for file in &body.metadata.attachments {
            let Some(local) = file.local_id else { continue };
            let Ok(Some(stored)) = Attachment::load(local, &tether).await else { continue };
            let Some(cid) = stored.content_id.as_ref() else { continue };
            if cid.as_str().trim().trim_matches(['<', '>']).eq_ignore_ascii_case(&wanted) && !file.filename.trim().is_empty() {
                return Some(file.filename.clone());
            }
        }
        None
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
        let light = showing.light(own_background);
        let on_window = !own_background && !light;
        // A body drawn on the window's background loses the white backgrounds on its elements before Proton's
        // transformer reads it, which would paint them in its own dark page colour (`backgrounds`).
        let mut body = body;
        if html_body && on_window {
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
        let options = TransformOpts {
            show_block_quote: showing.quote,
            hide_remote_images: showing.remote_content.map(|show| !show),
            hide_embedded_images: showing.embedded_images.map(|show| !show),
            // The web views follow the system's light or dark look themselves (`prefers-color-scheme`), unless the
            // body is shown light: then only the light colours are put in, as Proton's apps put them in for a light
            // override on a device without that media query, and the page is white as Proton's light page is.
            theme: light.then_some(ThemeOpts {
                current_theme: MailTheme::DarkMode,
                theme_override: Some(MailTheme::LightMode),
                supports_dark_mode_via_media_query: false,
            }),
            highlight_query: None,
        };
        let tether = context.user_stash().connection();
        // The tracker pass is Cera's to run, one at a time per message (`privacy`).
        let mut output = body.transformed_without_tracker_pass(from.as_clear_text_str(), options, &tether).await;
        self.check_trackers(id, output.remote_urls.clone(), std::mem::take(&mut output.utm_stripped));
        let mut notices: Vec<Notice> = output.body_banners.into_iter().map(Notice::from).collect();
        // A read receipt asked for, from the store's header and flags (D-0058).
        if let Some(sent) = self.read_receipt(id, &body.metadata.parsed_headers.headers).await {
            notices.push(Notice::ReadReceipt { sent });
        }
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
        let html = if on_window { crate::backgrounds::on_window_background(&output.body) } else { output.body };
        Ok(Opened {
            from: from.as_clear_text_str().to_owned(),
            html,
            quote_hidden: !showing.quote && output.had_blockquote,
            // The transformer finds a quote only when it leaves it out; one asked for shown was offered as there.
            quote: output.had_blockquote || showing.quote,
            notices,
            link_warnings,
            suspect,
            own_background,
            light,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Background, BySender, KeptPictures, Picture, Showing};
    use crate::preferences::MessageBackgrounds;

    /// No notice with a button is lost to the cap; the rest fill what is left of three; remote content and pictures
    /// hidden together are one line (V4, finding 5: Spam, a failed domain check and Auto-deleted dropped the only Load).
    #[test]
    fn a_notice_with_a_button_is_never_left_out() {
        use super::{Notice, NoticeLine, notice_lines};
        let one = |notice: Notice| NoticeLine::One(notice);
        let notices = [
            Notice::RemoteContentHidden,
            Notice::Unsubscribe { already: false },
            Notice::Expires(1),
            Notice::EmbeddedImagesHidden,
            Notice::Spam { auto: true },
        ];
        assert_eq!(notice_lines(&notices), [one(Notice::Spam { auto: true }), NoticeLine::Hidden, one(Notice::Unsubscribe { already: false })]);
        let crowded = [Notice::Spam { auto: true }, Notice::SenderNotAuthenticated, Notice::AutoDeleted(1), Notice::RemoteContentHidden, Notice::Expires(2)];
        assert_eq!(
            notice_lines(&crowded),
            [one(Notice::Spam { auto: true }), one(Notice::SenderNotAuthenticated), one(Notice::RemoteContentHidden)],
            "the Load stays; quiet ones fill what is left"
        );
        let quiet = [Notice::Expires(1), Notice::BlockedSender, Notice::SenderNotAuthenticated, Notice::Snoozed(2)];
        assert_eq!(notice_lines(&quiet).len(), 3, "three at most without a button");
        assert_eq!(notice_lines(&[Notice::EmbeddedImagesHidden]), [one(Notice::EmbeddedImagesHidden)]);
        assert_eq!(notice_lines(&[Notice::Spam { auto: true }, Notice::UnableToDecrypt])[0], one(Notice::UnableToDecrypt));
    }

    /// Standard is what Preferences say; Light and Dark are the message's own, whatever they say.
    #[test]
    fn a_background_is_the_messages_own_or_standards() {
        let light = |background, standard, own| Showing { background, standard, ..Showing::default() }.light(own);
        assert!(light(Background::Standard, MessageBackgrounds::Automatic, true), "a designed mail on its own page");
        assert!(!light(Background::Standard, MessageBackgrounds::Automatic, false), "a reply on the window");
        assert!(light(Background::Standard, MessageBackgrounds::EveryLight, false), "every message light");
        assert!(!light(Background::Standard, MessageBackgrounds::EveryDark, true));
        for standard in MessageBackgrounds::ALL {
            for own in [false, true] {
                assert!(light(Background::Light, standard, own));
                assert!(!light(Background::Dark, standard, own));
            }
        }
    }

    /// A sender's choice is kept by its address in any case, Standard forgets it, and a file that cannot be read is
    /// nothing kept.
    #[test]
    fn a_senders_background_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("data").join(super::BACKGROUNDS_FILE);
        let mut kept = BySender::load(&path);
        assert_eq!(kept.get("news@example.com"), Background::Standard);
        assert!(kept.set("News@Example.com ", Background::Light));
        assert!(!kept.set("news@example.com", Background::Light), "no change");
        assert!(kept.set("plain@example.com", Background::Dark));
        assert!(!kept.set("", Background::Dark), "no sender, nothing kept");
        kept.save(&path).expect("kept");
        let read = BySender::load(&path);
        assert_eq!(read, kept);
        assert_eq!(read.get("NEWS@example.com"), Background::Light);
        assert_eq!(read.get("plain@example.com"), Background::Dark);
        let mut read = read;
        assert!(read.set("news@example.com", Background::Standard));
        assert_eq!(read.get("news@example.com"), Background::Standard);
        std::fs::write(&path, b"{\"a@example.com\": \"purple\", \"b@example.com\": \"light\"}").expect("written");
        assert_eq!(BySender::load(&path).get("b@example.com"), Background::Light, "the one it can read");
        std::fs::write(&path, b"not json").expect("written");
        assert_eq!(BySender::load(&path), BySender::default());
    }
    use crate::mail::MailError;

    fn picture(size: usize) -> Picture {
        Picture { data: vec![7; size], mime: "image/png".into() }
    }

    /// A picture is fetched once and kept; asked for twice at once, once; past the cap the oldest goes, never the one
    /// just kept; a failure is kept too, for a while.
    #[tokio::test]
    async fn pictures_are_kept_to_their_cap() {
        let kept = KeptPictures { inner: Default::default(), cap: 10 };
        let fetches = std::sync::atomic::AtomicUsize::new(0);
        let fetch = |size| {
            let fetches = &fetches;
            async move {
                fetches.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tokio::task::yield_now().await;
                Ok::<_, MailError>(picture(size))
            }
        };
        let count = || fetches.load(std::sync::atomic::Ordering::Relaxed);
        let (one, two) = tokio::join!(kept.get_or_fetch("a", fetch(4)), kept.get_or_fetch("a", fetch(4)));
        assert_eq!((one.expect("a").data.len(), two.expect("a").data.len(), count()), (4, 4, 1), "one fetch for two asks");
        kept.get_or_fetch("a", fetch(4)).await.expect("kept");
        assert_eq!(count(), 1);
        kept.get_or_fetch("b", fetch(4)).await.expect("b");
        kept.get_or_fetch("c", fetch(4)).await.expect("c");
        assert_eq!(count(), 3);
        kept.get_or_fetch("c", fetch(4)).await.expect("c kept");
        kept.get_or_fetch("b", fetch(4)).await.expect("b kept");
        assert_eq!(count(), 3, "b and c kept");
        kept.get_or_fetch("a", fetch(4)).await.expect("a again");
        assert_eq!(count(), 4, "a, the oldest, went past the cap");
        kept.get_or_fetch("big", fetch(40)).await.expect("one past the cap alone is still kept");
        kept.get_or_fetch("big", fetch(40)).await.expect("big kept");
        assert_eq!(count(), 5);
        let failing = async { Err::<Picture, _>(MailError::Sdk("the proxy said no".into())) };
        assert!(kept.get_or_fetch("gone", failing).await.is_err());
        assert!(kept.get_or_fetch("gone", fetch(1)).await.is_err(), "a failure is not asked again at once");
    }
}
