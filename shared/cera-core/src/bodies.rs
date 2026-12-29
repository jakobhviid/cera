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

#[cfg(test)]
mod tests {
    use super::{KeptPictures, Picture};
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
