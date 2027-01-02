//! A message's files and its own text, for the reading pane's attachment cards and its Show Headers, Show Original and
//! Save as File (DESIGN.md, "The conversation"; `docs/design/drag-and-drop.md`, section 8).
//!
//! A file is fetched from Proton only when the person opens, previews, saves or drags it out, once, and kept encrypted
//! as Proton sent it (`third_party/patches/0017`). Saving and dragging out decrypt into memory and write the file
//! only where it is asked for; opening is the SDK's own step, a decrypted file in the account's private folder that is
//! cleared at each start and stop ([`OpenAccount::message_file`]). Nothing here writes a decrypted file anywhere else.

use std::future::Future;
use std::path::{Path, PathBuf};

use mail_common::datatypes::LocalMessageId;
use mail_common::models::{Attachment, Message};
use mail_stash::orm::Model as _;

use crate::bodies::MessageFile;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// Why a file was not saved or staged: Proton or the SDK could not give it, or the disk would not take it.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error(transparent)]
    Mail(#[from] MailError),
    #[error("{}: {why}", .path.display())]
    Write { path: PathBuf, why: String },
}

impl FileError {
    fn write(path: &Path, error: std::io::Error) -> Self {
        Self::Write { path: path.to_owned(), why: error.to_string() }
    }
}

/// What [`OpenAccount::save_message_files`] did: each file saved, with where, and each that failed, with why. One
/// failing never stops the others.
#[derive(Debug, Default)]
pub struct Saved {
    pub saved: Vec<PathBuf>,
    pub failed: Vec<(String, FileError)>,
}

/// The most bytes a file's name may have: what Linux's file systems and the Mac's take (255), less room for the " 99"
/// [`free_name`] may add.
pub const NAME_BYTES: usize = 250;

/// A file's name as it may be written to the disk: no folders, nothing that hides it, nothing a file system refuses,
/// and at most [`NAME_BYTES`] bytes, cut on a character's boundary with its extension kept (`.pdf`), as Proton's
/// SDK writes it too (`third_party/patches/0024`). A name of 86 Chinese characters is 258 bytes.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| if matches!(character, '/' | '\\' | '\0') || character.is_control() { '_' } else { character })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let cleaned = within_bytes(cleaned, NAME_BYTES);
    if cleaned.is_empty() { "Attachment".to_owned() } else { cleaned }
}

/// `name` cut to `most` bytes on a character's boundary, its extension kept where it is short (up to 16 bytes).
fn within_bytes(name: &str, most: usize) -> String {
    if name.len() <= most {
        return name.to_owned();
    }
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 && name.len() - at <= 16 => (&name[..at], &name[at..]),
        _ => (name, ""),
    };
    let room = most.saturating_sub(extension.len());
    let mut end = room.min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", stem[..end].trim_end())
}

/// `name` in `folder`, or with " 2", " 3" and so on before its extension when that is taken: Save All never writes over
/// a file, its own or another's.
pub fn free_name(folder: &Path, name: &str) -> PathBuf {
    let name = safe_name(name);
    let first = folder.join(&name);
    if !first.exists() {
        return first;
    }
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name.as_str(), ""),
    };
    (2..)
        .map(|number| folder.join(format!("{stem} {number}{extension}")))
        .find(|candidate| !candidate.exists())
        .expect("a free name")
}

/// Why a file is not handed to the default app without asking: what it is, told from its name and its first bytes as
/// the desktop tells a file's type (GIO goes by the name, and by the bytes where the name says nothing), never from the
/// type the sender declared. Opened, such a file runs: a Windows program under Wine where it is installed, a Java
/// archive under Java, a script or a launcher as a program, a web page in the browser from the disk with its scripts
/// and whatever it loads from the web. Proton's web app only downloads such files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// A program: Windows, Linux or the Mac's, or a package that installs one.
    Program,
    /// A script, which runs as a program.
    Script,
    /// A launcher (a desktop entry, a shortcut) that starts a program.
    Launcher,
    /// A Java archive.
    Java,
    /// A web page, opened in the browser from the disk.
    WebPage,
}

impl Risk {
    /// The question's words for the file `name`.
    pub fn words(self, name: &str) -> String {
        let what = match self {
            Self::Program => "is a program",
            Self::Script => "is a script, a program in text",
            Self::Launcher => "is a launcher that starts a program",
            Self::Java => "is a Java program",
            Self::WebPage => "is a web page: opened, it runs in your browser with its scripts, and may load from the web",
        };
        format!("{name} {what}. Opening it could change your computer or your files. Save it instead, unless you trust who sent it and expected it.")
    }
}

/// The last extension of a file's name, in lower case, the trailing dots and spaces some systems drop left out first.
fn extension(name: &str) -> Option<String> {
    let name = name.trim_end_matches(|character: char| character == '.' || character.is_whitespace());
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty() && !extension.is_empty()).then(|| extension.to_ascii_lowercase())
}

/// What a file's name says it is, of the [`Risk`]s: by its last extension, as the desktop's types go by it, so
/// `report.pdf.exe` is a program.
pub fn named_risk(name: &str) -> Option<Risk> {
    let risk = match extension(name)?.as_str() {
        "exe" | "msi" | "msp" | "msix" | "msixbundle" | "appx" | "appxbundle" | "com" | "scr" | "pif" | "cpl" | "hta"
        | "reg" | "msc" | "gadget" | "application" | "appref-ms" | "appimage" | "run" | "deb" | "rpm" | "apk" | "xapk"
        | "flatpak" | "flatpakref" | "flatpakrepo" | "snap" | "dmg" | "pkg" | "mpkg" | "app" | "elf" => Risk::Program,
        "sh" | "bash" | "zsh" | "csh" | "ksh" | "fish" | "command" | "tool" | "py" | "pyw" | "pyz" | "pl" | "rb"
        | "php" | "lua" | "tcl" | "js" | "jse" | "mjs" | "cjs" | "vbs" | "vbe" | "wsf" | "wsh" | "ps1" | "psm1" | "psd1"
        | "bat" | "cmd" | "applescript" | "scpt" | "workflow" => Risk::Script,
        "desktop" | "lnk" | "url" | "webloc" | "inetloc" | "scf" | "inf" => Risk::Launcher,
        "jar" | "jnlp" | "class" | "war" | "ear" => Risk::Java,
        "html" | "htm" | "xhtml" | "xht" | "shtml" | "mht" | "mhtml" => Risk::WebPage,
        _ => return None,
    };
    Some(risk)
}

/// What a file's first bytes say it is, of the [`Risk`]s: a program's header (Windows', Linux's, the Mac's), a
/// script's `#!`, a desktop entry, a Java archive's manifest; and a web page where the name has no extension, the one
/// case in which the desktop goes by the bytes for it.
fn risk_in_bytes(head: &[u8], extension_given: bool) -> Option<Risk> {
    const PROGRAMS: [&[u8]; 6] =
        [b"MZ", b"\x7fELF", b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xcf\xfa\xed\xfe"];
    if PROGRAMS.iter().any(|magic| head.starts_with(magic)) || head.starts_with(b"\xca\xfe\xba\xbe") {
        return Some(Risk::Program);
    }
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}');
    if text.starts_with("#!") {
        return Some(Risk::Script);
    }
    if text.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with('#')) == Some("[Desktop Entry]") {
        return Some(Risk::Launcher);
    }
    if head.starts_with(b"PK\x03\x04") && head.windows(20).any(|window| window == b"META-INF/MANIFEST.MF") {
        return Some(Risk::Java);
    }
    let start: String = text.trim_start().chars().take(15).collect::<String>().to_ascii_lowercase();
    let page = start.starts_with("<!doctype html") || start.starts_with("<html") || start.starts_with("<script");
    (!extension_given && page).then_some(Risk::WebPage)
}

/// What a file is, of the [`Risk`]s, from its name and its first bytes (`head`, a few kilobytes): the name first,
/// then the bytes, so a program called `invoice.pdf` asks too.
pub fn risk(name: &str, head: &[u8]) -> Option<Risk> {
    named_risk(name).or_else(|| risk_in_bytes(head, extension(name).is_some()))
}

/// How much of a file [`risk`] reads.
const HEAD: usize = 4096;

/// Each attachment's lock, held while it is fetched (or read from the kept copy), so one asked for twice at once (a
/// preview still loading and then Open, a double click, a drag whose receiver asks twice) is fetched once: the second
/// waits, then finds it kept. The SDK sees such a race only after both downloads (`attachment_cache.rs`).
#[derive(Default)]
pub(crate) struct FileLocks {
    locks: std::sync::Mutex<std::collections::HashMap<u64, std::sync::Arc<tokio::sync::Mutex<()>>>>,
}

impl FileLocks {
    /// Runs `work` for the attachment `file`, one at a time per attachment.
    pub(crate) async fn one_at_a_time<T>(&self, file: u64, work: impl Future<Output = T>) -> T {
        let lock = {
            let mut locks = self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            std::sync::Arc::clone(locks.entry(file).or_default())
        };
        let done = {
            let _held = lock.lock().await;
            work.await
        };
        let mut locks = self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // The map's and this one: no one else waits, so the lock goes.
        if std::sync::Arc::strong_count(&lock) == 2 {
            locks.remove(&file);
        }
        done
    }
}

/// The picture formats the preview shows: the common four and HEIF (HEIC, a phone camera's), each told from its first
/// bytes, never from the type the sender declared, so a rare format never reaches a decoder (`docs` of the preview:
/// DESIGN.md, "Attachments").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    /// HEIF, HEIC among them: decoded by the system's image loading where it has HEVC, else no preview.
    Heif,
}

impl PictureFormat {
    /// The decoder's name for it (gdk-pixbuf's loaders go by these); none for HEIF, whose loader is found by the
    /// bytes, as the system has it (glycin's, with libheif).
    pub fn loader(self) -> Option<&'static str> {
        match self {
            Self::Png => Some("png"),
            Self::Jpeg => Some("jpeg"),
            Self::Gif => Some("gif"),
            Self::Webp => Some("webp"),
            Self::Heif => None,
        }
    }
}

/// The brands an ISO file names first (after `ftyp`) when it holds HEIF pictures.
const HEIF_BRANDS: [&[u8; 4]; 11] = [b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"hevm", b"hevs", b"mif1", b"msf1", b"heif"];

/// How much of a HEIF file is searched for its picture's size: the boxes that describe it come before the pixels.
const HEIF_HEAD: usize = 1024 * 1024;

/// A HEIF file's size: the largest picture its properties name (`ispe`, image spatial extents), which is the whole
/// picture where it is made of tiles. None where the file is no HEIF one, or names no size.
fn heif_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.get(4..8) != Some(b"ftyp") || !HEIF_BRANDS.iter().any(|brand| data.get(8..12) == Some(&brand[..])) {
        return None;
    }
    let head = &data[..data.len().min(HEIF_HEAD)];
    let mut best: Option<(u32, u32)> = None;
    let mut from = 0;
    while let Some(found) = head[from..].windows(4).position(|window| window == b"ispe") {
        let at = from + found + 4;
        // Version and flags (4 bytes), then the width and the height.
        if let (Some(width), Some(height)) = (head.get(at + 4..at + 8), head.get(at + 8..at + 12)) {
            let width = u32::from_be_bytes(width.try_into().ok()?);
            let height = u32::from_be_bytes(height.try_into().ok()?);
            if width > 0 && height > 0 && best.is_none_or(|(w, h)| u64::from(width) * u64::from(height) > u64::from(w) * u64::from(h)) {
                best = Some((width, height));
            }
        }
        from = at;
    }
    best
}

/// The most pixels a picture may say it has to be previewed: a phone's 48-megapixel photo, with room. Past it a
/// picture of a few kilobytes could ask for gigabytes as it is decoded.
pub const PREVIEW_PIXELS: u64 = 50_000_000;
/// The largest file the preview fetches and decodes; Open and Save take any.
pub const PREVIEW_BYTES: u64 = 40 * 1024 * 1024;
/// The longest side a preview is decoded to: the dialog never shows more, and a large photo is scaled as it decodes.
pub const PREVIEW_SIDE: u32 = 2048;

/// A picture's format and size (width, height) from its first bytes, read from its header without decoding it; None
/// for anything that is not a PNG, JPEG, GIF or WebP, or whose header is cut or says nothing.
pub fn picture_size(data: &[u8]) -> Option<(PictureFormat, u32, u32)> {
    let u16_be = |at: usize| Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]) as u32);
    let u16_le = |at: usize| Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]) as u32);
    let u24_le = |at: usize| Some(u32::from_le_bytes([*data.get(at)?, *data.get(at + 1)?, *data.get(at + 2)?, 0]));
    let u32_be = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let found = if let Some((width, height)) = heif_size(data) {
        (PictureFormat::Heif, width, height)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") && data.get(12..16) == Some(b"IHDR") {
        (PictureFormat::Png, u32_be(16)?, u32_be(20)?)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        (PictureFormat::Gif, u16_le(6)?, u16_le(8)?)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        match data.get(12..16)? {
            b"VP8 " if data.get(23..26) == Some(&[0x9d, 0x01, 0x2a]) => (PictureFormat::Webp, u16_le(26)? & 0x3fff, u16_le(28)? & 0x3fff),
            b"VP8L" if data.get(20) == Some(&0x2f) => {
                let bits = u32::from_le_bytes(data.get(21..25)?.try_into().ok()?);
                (PictureFormat::Webp, (bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
            }
            b"VP8X" => (PictureFormat::Webp, u24_le(24)? + 1, u24_le(27)? + 1),
            _ => return None,
        }
    } else if data.starts_with(&[0xff, 0xd8]) {
        // The frame's header (SOF0 to SOF15, not DHT, JPG or DAC) after the segments before it, each skipped by its
        // length.
        let mut at = 2;
        loop {
            while data.get(at) == Some(&0xff) && data.get(at + 1) == Some(&0xff) {
                at += 1;
            }
            if data.get(at) != Some(&0xff) {
                return None;
            }
            let marker = *data.get(at + 1)?;
            if matches!(marker, 0x01 | 0xd0..=0xd7) {
                at += 2;
                continue;
            }
            let length = u16_be(at + 2)? as usize;
            if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                break (PictureFormat::Jpeg, u16_be(at + 7)?, u16_be(at + 5)?);
            }
            if length < 2 {
                return None;
            }
            at += 2 + length;
        }
    } else {
        return None;
    };
    (found.1 > 0 && found.2 > 0).then_some(found)
}

/// Whether a picture of `width` by `height` is previewed: within [`PREVIEW_PIXELS`].
pub fn previewable(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) <= PREVIEW_PIXELS
}

/// The size a picture of `width` by `height` is decoded to for the preview: as it is, or scaled down so its longer side
/// is [`PREVIEW_SIDE`].
pub fn preview_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= PREVIEW_SIDE {
        return (width, height);
    }
    let scale = |side: u32| ((u64::from(side) * u64::from(PREVIEW_SIDE) / u64::from(longest)) as u32).max(1);
    (scale(width), scale(height))
}

/// What a file's preview shows (DESIGN.md, "Attachments, built on GNOME"): what Proton's web app previews, in the app.
/// Told by the declared type, and by the name's extension where the sender declared none (`application/octet-stream`);
/// the bytes are checked again where they are read (a picture's header, a PDF's parser, GStreamer's type finding), so a
/// type that lies shows nothing rather than reaching a reader it was not meant for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    /// A picture: PNG, JPEG, GIF, WebP or HEIF ([`PictureFormat`]).
    Picture,
    /// A PDF, its pages drawn by the system's PDF library.
    Pdf,
    /// A video, played.
    Video,
    /// A sound, played.
    Sound,
    /// Plain text, its start ([`crate::reading::PREVIEW_TEXT`]).
    Text,
    /// Nothing: the preview says so and offers Open and Save.
    Nothing,
}

impl PreviewKind {
    /// What `mime` (as the sender declared it) and `name` say the file is.
    pub fn of(mime: &str, name: &str) -> Self {
        let mime = mime.trim().to_ascii_lowercase();
        let extension = name.rsplit_once('.').map(|(_, extension)| extension.trim().to_ascii_lowercase()).unwrap_or_default();
        let unsaid = mime.is_empty() || mime == "application/octet-stream";
        let by = |extensions: &[&str]| unsaid && extensions.contains(&extension.as_str());
        if (mime.starts_with("image/") && !mime.contains("svg")) || by(&["heic", "heif", "png", "jpg", "jpeg", "gif", "webp"]) {
            Self::Picture
        } else if mime == "application/pdf" || mime == "application/x-pdf" || by(&["pdf"]) {
            Self::Pdf
        } else if mime.starts_with("video/") || by(&["mp4", "m4v", "mov", "webm", "mkv"]) {
            Self::Video
        } else if mime.starts_with("audio/") || by(&["mp3", "m4a", "ogg", "oga", "opus", "flac", "wav", "aac"]) {
            Self::Sound
        } else if (mime.starts_with("text/") && !mime.contains("html")) || by(&["txt"]) {
            Self::Text
        } else {
            Self::Nothing
        }
    }

    /// Whether the preview fetches the file to show it.
    pub fn shows(self) -> bool {
        self != Self::Nothing
    }
}

/// The words of a preview that shows nothing: its title and what to do instead.
pub fn no_preview_words(name: &str) -> (&'static str, String) {
    ("No Preview", format!("Open {name} with another app, or save it."))
}

/// The words of a file that is too large to preview: it is not fetched for it, and Open and Save take any size.
pub fn too_large_words(name: &str) -> (&'static str, String) {
    ("Too Large to Preview", format!("{name} is over {} MB. Open it with another app, or save it.", PREVIEW_BYTES / (1024 * 1024)))
}

/// The words of a picture the preview could not decode (a HEIC on a system without HEVC, a damaged file).
pub fn no_picture_words(name: &str, heif: bool) -> (&'static str, String) {
    let why = if heif { "This system cannot read this kind of picture." } else { "The picture could not be read." };
    ("No Preview", format!("{why} Open {name} with another app, or save it."))
}

/// The words of a PDF the preview could not show (damaged, or locked with a password).
pub fn no_pdf_words(name: &str, locked: bool) -> (&'static str, String) {
    let why = if locked { "This PDF is locked with a password." } else { "The PDF could not be read." };
    ("No Preview", format!("{why} Open {name} with another app, or save it."))
}

/// The words of a video or a sound the system cannot play, with the parts it lacks (`missing`, as GStreamer names
/// them), or what went wrong.
pub fn cannot_play_words(name: &str, missing: &[String]) -> (&'static str, String) {
    let what = if missing.is_empty() { String::from("This system could not play it.") } else { format!("This system lacks what plays it: {}.", missing.join(", ")) };
    ("Cannot Be Played", format!("{what} Open {name} with another app, or save it."))
}

/// Whether a message keeps its files as cards: the ones that are not pictures of its body.
pub fn cards(files: &[MessageFile]) -> Vec<&MessageFile> {
    files.iter().filter(|file| !file.inline).collect()
}

/// Makes `folder` the person's alone (`0700`).
fn private_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Writes `data` to `path`, the person's alone (`0600`) where the system has such modes, over what is there.
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        file.write_all(data)
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data)
    }
}

/// Removes everything in the staging folder `folder` (drag out's, see [`OpenAccount::stage_message_file`]): at each
/// start and stop, so no decrypted file stays beyond a run.
pub fn clear_staging(folder: &Path) {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!("{}: {error}", folder.display()),
    }
}

impl OpenAccount {
    /// The bytes of the file `file` ([`MessageFile::id`]), decrypted into memory, never to a file. Proton is asked for
    /// it once; it is kept encrypted across runs.
    pub async fn message_file_data(&self, file: u64) -> Result<Vec<u8>, MailError> {
        self.file_locks()
            .one_at_a_time(file, async {
                let context = self.context();
                let mut tether = context.user_stash().connection();
                let found = Attachment::sync(context, file.into(), &mut tether).await.map_err(sdk)?;
                found.content_data(context, &mut tether).await.map_err(sdk)
            })
            .await
    }

    /// The file `file` decrypted for opening, as [`OpenAccount::message_file`] gives it, with what it is of the
    /// [`Risk`]s by its `name` and its first bytes: a window asks before it hands such a file to the default app.
    pub async fn message_file_to_open(&self, file: u64, name: &str) -> Result<(PathBuf, Option<Risk>), MailError> {
        let path = self.message_file(file).await?;
        let head = {
            use std::io::Read as _;
            let mut head = Vec::with_capacity(HEAD);
            match std::fs::File::open(&path) {
                Ok(opened) => opened.take(HEAD as u64).read_to_end(&mut head).map(|_| head),
                Err(error) => Err(error),
            }
        };
        // A file that cannot be read back is not opened as if it were harmless.
        let head = head.map_err(|error| MailError::Sdk(format!("the file could not be read: {error}")))?;
        Ok((path, risk(name, &head)))
    }

    /// Saves the file `file` as `path`, the place the person chose (a file chooser has asked about writing over what
    /// is there). Decrypted into memory and written there; no other copy is made.
    pub async fn save_message_file(&self, file: u64, path: &Path) -> Result<(), FileError> {
        let data = self.message_file_data(file).await?;
        std::fs::write(path, data).map_err(|error| FileError::write(path, error))
    }

    /// Saves every file the message `id` shows as a card into `folder`, each under its own name (or " 2" and so on when
    /// that is taken), each fetched once. A file that fails is reported and the rest go on.
    pub async fn save_message_files(&self, id: u64, folder: &Path) -> Result<Saved, FileError> {
        let files = self.message_files(id).await?;
        let mut done = Saved::default();
        for file in cards(&files) {
            let path = free_name(folder, &file.name);
            match self.save_message_file(file.id, &path).await {
                Ok(()) => done.saved.push(path),
                Err(error) => done.failed.push((file.name.clone(), error)),
            }
        }
        Ok(done)
    }

    /// The file `file` written under its own name in `folder` for a drag out: asked for only when the receiving app
    /// asks, decrypted into memory and written there (a folder of the person's alone, `0700`, that the window clears
    /// at each start and stop, in the runtime folder, never the disk cache). Where it is.
    pub async fn stage_message_file(&self, file: u64, name: &str, folder: &Path) -> Result<PathBuf, FileError> {
        let data = self.message_file_data(file).await?;
        let own = folder.join(file.to_string());
        private_folder(folder).map_err(|error| FileError::write(folder, error))?;
        private_folder(&own).map_err(|error| FileError::write(&own, error))?;
        let path = own.join(safe_name(name));
        write_private(&path, &data).map_err(|error| FileError::write(&path, error))?;
        Ok(path)
    }

    /// The message `id` written as an `.eml` under its subject's name in `folder` for a drag out, as
    /// [`OpenAccount::stage_message_file`] writes a file. Where it is.
    pub async fn stage_message_eml(&self, id: u64, folder: &Path) -> Result<PathBuf, FileError> {
        let (name, _, eml) = self.message_as_eml(id).await?;
        let own = folder.join(format!("message-{id}"));
        private_folder(folder).map_err(|error| FileError::write(folder, error))?;
        private_folder(&own).map_err(|error| FileError::write(&own, error))?;
        let path = own.join(safe_name(&name));
        write_private(&path, &eml).map_err(|error| FileError::write(&path, error))?;
        Ok(path)
    }

    /// The message `id`'s own headers, as Proton keeps them (Show Headers); for a message with none (one of one's own
    /// not sent yet) the ones its record makes.
    pub async fn message_headers(&self, id: u64) -> Result<String, MailError> {
        let context = self.context();
        let (_, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        if !body.metadata.header.trim().is_empty() {
            return Ok(body.metadata.header.clone());
        }
        let tether = context.user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the message is not in the store".into()))?;
        Ok(crate::forwarding::made_headers(&message))
    }

    /// The message `id` as Proton has it (Show Original): its headers, a blank line, and its body decrypted as it was
    /// sent (HTML or text), none of it cleaned for showing and none of its files fetched. A body that cannot be
    /// decrypted is refused rather than shown as armoured text.
    pub async fn message_original(&self, id: u64) -> Result<String, MailError> {
        let context = self.context();
        let (_, body) = Message::message_body_with_sender(context, LocalMessageId::from(id)).await.map_err(sdk)?;
        if let Some(error) = &body.decryption_error {
            return Err(MailError::Sdk(format!("the message could not be decrypted: {error}")));
        }
        let headers = self.message_headers(id).await?;
        let mut original = headers.replace("\r\n", "\n").trim_end().to_owned();
        original.push_str("\n\n");
        original.push_str(&body.body);
        Ok(original)
    }

    /// When the message `id` expires (seconds since the Unix epoch), if it does: such a message is not dragged out, and
    /// saving it as a file asks first, since the copy will not expire (`docs/design/drag-and-drop.md`, section 8).
    pub async fn message_expires(&self, id: u64) -> Result<Option<u64>, MailError> {
        let context = self.context();
        let tether = context.user_stash().connection();
        let message = Message::load(LocalMessageId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk("the message is not in the store".into()))?;
        let time = message.expiration_time.as_u64();
        Ok((time != 0).then_some(time))
    }

    /// The message `id` as an `.eml` written to `path` (Save as File), as [`OpenAccount::message_as_eml`] makes it. The
    /// message's name for the file, from its subject, is [`crate::forwarding::eml_name`].
    pub async fn save_message_as_file(&self, id: u64, path: &Path) -> Result<(), FileError> {
        let (_, _, eml) = self.message_as_eml(id).await?;
        std::fs::write(path, eml).map_err(|error| FileError::write(path, error))
    }
}

#[cfg(test)]
mod tests {
    use super::{PictureFormat, picture_size, preview_size, previewable};

    /// The four formats are told by their bytes, with their sizes, before anything is decoded; a declared type, a
    /// rare format or a cut header gives nothing.
    #[test]
    fn a_pictures_format_and_size_are_read_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(picture_size(&png), Some((PictureFormat::Png, 640, 480)));
        assert_eq!(picture_size(&png[..18]), None, "cut");
        let gif = b"GIF89a\x20\x03\x58\x02rest";
        assert_eq!(picture_size(gif), Some((PictureFormat::Gif, 800, 600)));
        // A JPEG with an APP0 segment before its frame (SOF0: precision, height 300, width 400).
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x4a, 0x46, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x01, 0x2c, 0x01, 0x90, 0x03];
        assert_eq!(picture_size(&jpeg), Some((PictureFormat::Jpeg, 400, 300)));
        // A WebP, lossy (VP8), lossless (VP8L) and extended (VP8X).
        let mut lossy = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".to_vec();
        lossy.extend_from_slice(&[0x20, 0x03, 0x58, 0x02]);
        assert_eq!(picture_size(&lossy), Some((PictureFormat::Webp, 800, 600)));
        let mut lossless = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        let bits: u32 = (800 - 1) | ((600 - 1) << 14);
        lossless.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(picture_size(&lossless), Some((PictureFormat::Webp, 800, 600)));
        let mut extended = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();
        extended.extend_from_slice(&[0x1f, 0x03, 0x00, 0x57, 0x02, 0x00]);
        assert_eq!(picture_size(&extended), Some((PictureFormat::Webp, 800, 600)));
        assert_eq!(picture_size(b"BM\x00\x00 a bitmap"), None, "a rare format never reaches a decoder");
        assert_eq!(picture_size(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), None);
        assert_eq!(picture_size(&[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x01]), None, "a segment that says nothing");
    }

    /// A picture that says it is huge is not decoded; a large photo is decoded scaled to the dialog's most.
    #[test]
    fn a_huge_picture_is_not_decoded_and_a_large_one_is_scaled() {
        assert!(previewable(8000, 6000), "a phone's 48-megapixel photo");
        assert!(!previewable(60_000, 60_000), "a few kilobytes asking for gigabytes");
        assert_eq!(preview_size(800, 600), (800, 600));
        assert_eq!(preview_size(8000, 6000), (2048, 1536));
        assert_eq!(preview_size(1, 100_000), (1, 2048), "never below a pixel");
    }


    /// What a file previews as follows its declared type, and its extension only where the type says nothing.
    #[test]
    fn a_file_previews_as_its_declared_type_says() {
        use super::PreviewKind as K;
        assert_eq!(K::of("image/png", "a.png"), K::Picture);
        assert_eq!(K::of("image/heic", "IMG_0001.HEIC"), K::Picture);
        assert_eq!(K::of("application/octet-stream", "IMG_0001.heic"), K::Picture);
        assert_eq!(K::of("image/svg+xml", "logo.svg"), K::Nothing, "a drawing runs no reader here");
        assert_eq!(K::of("application/pdf", "report"), K::Pdf);
        assert_eq!(K::of("application/octet-stream", "Report.PDF"), K::Pdf);
        assert_eq!(K::of("video/mp4", "clip.mp4"), K::Video);
        assert_eq!(K::of("video/quicktime", "clip"), K::Video);
        assert_eq!(K::of("audio/mpeg", "song.mp3"), K::Sound);
        assert_eq!(K::of("", "voice.m4a"), K::Sound);
        assert_eq!(K::of("text/plain", "notes"), K::Text);
        assert_eq!(K::of("application/octet-stream", "notes.txt"), K::Text);
        assert_eq!(K::of("text/html", "page.html"), K::Nothing);
        assert_eq!(K::of("application/zip", "a.pdf"), K::Nothing, "a declared type is not overruled by the name");
        assert_eq!(K::of("application/vnd.ms-excel", "sheet.xls"), K::Nothing);
        assert!(K::Video.shows() && !K::Nothing.shows());
    }

    /// A HEIF file's size is the largest its properties name, found before anything decodes it; the 64-pixel HEIC
    /// (HEVC, as phones write them) Vox Nubis probes with is told by its bytes.
    #[test]
    fn a_heif_pictures_size_is_read_from_its_boxes() {
        let heic = include_bytes!("../tests/data/probe.heic");
        assert_eq!(picture_size(heic), Some((PictureFormat::Heif, 64, 64)));
        assert_eq!(PictureFormat::Heif.loader(), None);
        // A grid of tiles: the whole picture's extents are the largest.
        let mut grid = b"\0\0\0\x18ftypheic\0\0\0\0heicmif1".to_vec();
        for (width, height) in [(512u32, 512u32), (1024, 1024), (512, 512)] {
            grid.extend_from_slice(b"\0\0\0\x14ispe\0\0\0\0");
            grid.extend_from_slice(&width.to_be_bytes());
            grid.extend_from_slice(&height.to_be_bytes());
        }
        assert_eq!(picture_size(&grid), Some((PictureFormat::Heif, 1024, 1024)));
        assert_eq!(picture_size(b"\0\0\0\x18ftypmp42\0\0\0\0mp42isomispe"), None, "a video is no picture");
        assert_eq!(picture_size(b"\0\0\0\x18ftypheic"), None, "no size named");
    }

    use super::{Risk, cards, clear_staging, free_name, named_risk, risk, safe_name};
    use crate::bodies::MessageFile;

    /// A file's name says what it is by its last extension, so a program dressed as a PDF is a program; documents,
    /// pictures and archives are not risks.
    #[test]
    fn a_name_tells_a_program_by_its_last_extension() {
        assert_eq!(named_risk("report.pdf.exe"), Some(Risk::Program));
        assert_eq!(named_risk("Setup.EXE"), Some(Risk::Program));
        assert_eq!(named_risk("setup.exe. "), Some(Risk::Program), "a trailing dot or space some systems drop");
        assert_eq!(named_risk("install.sh"), Some(Risk::Script));
        assert_eq!(named_risk("Invoice.desktop"), Some(Risk::Launcher));
        assert_eq!(named_risk("tool.jar"), Some(Risk::Java));
        assert_eq!(named_risk("page.html"), Some(Risk::WebPage));
        for harmless in ["report.pdf", "photo.jpg", "notes.txt", "archive.zip", "sheet.xlsx", "README", ".exe", "exe"] {
            assert_eq!(named_risk(harmless), None, "{harmless}");
        }
    }

    /// The first bytes tell a program or a launcher whatever the name; a web page only where the name has no
    /// extension, as the desktop goes by the bytes only then.
    #[test]
    fn the_bytes_tell_a_program_whatever_the_name() {
        assert_eq!(risk("invoice.pdf", b"MZ\x90\x00"), Some(Risk::Program));
        assert_eq!(risk("invoice", b"\x7fELF\x02\x01"), Some(Risk::Program));
        assert_eq!(risk("invoice", b"\xcf\xfa\xed\xfe"), Some(Risk::Program));
        assert_eq!(risk("notes.txt", b"#!/bin/sh\nrm -rf ~\n"), Some(Risk::Script));
        assert_eq!(risk("notes.txt", b"# made by hand\n[Desktop Entry]\nExec=x\n"), Some(Risk::Launcher));
        assert_eq!(risk("data.zip", b"PK\x03\x04....META-INF/MANIFEST.MF...."), Some(Risk::Java));
        assert_eq!(risk("page", b"  <!DOCTYPE html><p>hi"), Some(Risk::WebPage));
        assert_eq!(risk("page", b"<html>"), Some(Risk::WebPage));
        assert_eq!(risk("page.txt", b"<html>"), None, "the name decides for a text file");
        assert_eq!(risk("report.pdf", b"%PDF-1.7"), None);
        assert_eq!(risk("archive.zip", b"PK\x03\x04word/document.xml"), None);
        assert_eq!(risk("empty", b""), None);
        assert!(Risk::Program.words("Setup.exe").starts_with("Setup.exe is a program."));
    }

    #[test]
    fn a_name_cannot_leave_its_folder_or_hide() {
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(safe_name("a\\b\0c"), "a_b_c");
        assert_eq!(safe_name("  "), "Attachment");
        assert_eq!(safe_name("Budget 2027.pdf"), "Budget 2027.pdf");
        // Cut by bytes, never inside a character, the extension kept: 86 Chinese characters are 258 bytes.
        let long = format!("{}.pdf", "报".repeat(86));
        let cut = safe_name(&long);
        assert!(cut.len() <= super::NAME_BYTES && cut.ends_with(".pdf"), "{} bytes: {cut}", cut.len());
        assert_eq!(cut, format!("{}.pdf", "报".repeat(82)));
        let ascii = format!("{}.tar.gz", "a".repeat(300));
        assert_eq!(safe_name(&ascii).len(), super::NAME_BYTES);
        assert!(safe_name(&ascii).ends_with("a.gz"));
        assert_eq!(safe_name(".."), "Attachment");
    }

    #[test]
    fn safe_names_cover_empty_names_controls_unicode_and_length() {
        assert_eq!(safe_name(""), "Attachment");
        assert_eq!(safe_name(".."), "Attachment");
        assert_eq!(safe_name("..."), "Attachment");
        assert_eq!(safe_name("  ..  "), "Attachment");
        assert_eq!(safe_name("  .hidden  "), "hidden");
        assert_eq!(safe_name("a/b\\c\n d"), "a_b_c_ d");
        assert_eq!(safe_name("a\nb\tc"), "a_b_c");
        assert_eq!(safe_name("æøå 💡.pdf"), "æøå 💡.pdf");

        let long = safe_name(&"x".repeat(300));
        assert_eq!(long, "x".repeat(super::NAME_BYTES), "cut to the bytes a file system takes");
        let unicode = safe_name(&"💡".repeat(201));
        assert_eq!(unicode.chars().count(), super::NAME_BYTES / 4, "four bytes each, never cut inside one");
        assert!(unicode.chars().all(|character| character == '💡'));
    }

    #[test]
    fn a_taken_name_gets_a_number_before_its_extension() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(free_name(folder.path(), "a.pdf"), folder.path().join("a.pdf"));
        std::fs::write(folder.path().join("a.pdf"), b"x").expect("a file");
        assert_eq!(free_name(folder.path(), "a.pdf"), folder.path().join("a 2.pdf"));
        std::fs::write(folder.path().join("a 2.pdf"), b"x").expect("a file");
        assert_eq!(free_name(folder.path(), "a.pdf"), folder.path().join("a 3.pdf"));
        std::fs::write(folder.path().join("notes"), b"x").expect("a file");
        assert_eq!(free_name(folder.path(), "notes"), folder.path().join("notes 2"));
    }

    #[test]
    fn clashing_safe_names_keep_their_extensions_and_existing_bytes() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = free_name(folder.path(), "a/b.tar.gz");
        assert_eq!(first, folder.path().join("a_b.tar.gz"));
        std::fs::write(&first, b"first").expect("the first file");

        let second = free_name(folder.path(), "a\\b.tar.gz");
        assert_eq!(second, folder.path().join("a_b.tar 2.gz"));
        std::fs::write(&second, b"second").expect("the second file");
        assert_eq!(free_name(folder.path(), "a/b.tar.gz"), folder.path().join("a_b.tar 3.gz"));
        assert_eq!(std::fs::read(&first).expect("the first file"), b"first");
        assert_eq!(std::fs::read(&second).expect("the second file"), b"second");

        assert_eq!(free_name(folder.path(), "README"), folder.path().join("README"));
    }

    #[cfg(unix)]
    #[test]
    fn staging_folders_and_files_are_private() {
        use std::os::unix::fs::PermissionsExt as _;

        use super::{private_folder, write_private};

        let folder = tempfile::tempdir().expect("a folder");
        let staging = folder.path().join("nested").join("drag");
        private_folder(&staging).expect("a staging folder");
        std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755)).expect("a mode");
        private_folder(&staging).expect("a private staging folder");
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode(&staging), 0o700);

        let path = staging.join("report.pdf");
        write_private(&path, b"first").expect("a private file");
        assert_eq!(mode(&path), 0o600);
        assert_eq!(std::fs::read(&path).expect("the file"), b"first");
        write_private(&path, b"x").expect("a shorter file");
        assert_eq!(std::fs::read(&path).expect("the file"), b"x");
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn clearing_staging_removes_the_folder_and_ignores_a_missing_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let staging = folder.path().join("drag");
        std::fs::create_dir(&staging).expect("a staging folder");
        std::fs::write(staging.join("file"), b"data").expect("a file");
        clear_staging(&staging);
        assert!(!staging.exists());
        clear_staging(&staging);
        assert!(!staging.exists());
    }

    #[test]
    fn the_pictures_of_a_body_are_not_cards() {
        let file = |id, inline| MessageFile { id, name: format!("{id}"), size: 1, mime: "image/png".into(), inline };
        let files = [file(1, true), file(2, false), file(3, false)];
        assert_eq!(cards(&files).iter().map(|file| file.id).collect::<Vec<_>>(), vec![2, 3]);
    }
}
