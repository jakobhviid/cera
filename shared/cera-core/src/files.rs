//! A message's files and its own text, for the reading pane's attachment cards and its Show Headers, Show Original and
//! Save as File (DESIGN.md, "The conversation"; `docs/design/drag-and-drop.md`, section 8).
//!
//! A file is fetched from Proton only when the person opens, previews, saves or drags it out, once, and kept encrypted
//! as Proton sent it (`third_party/patches/0017`). Saving and dragging out decrypt into memory and write the file
//! only where it is asked for; opening is the SDK's own step, a decrypted file in the account's private folder that is
//! cleared at each start and stop ([`OpenAccount::message_file`]). Nothing here writes a decrypted file anywhere else.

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

/// A file's name as it may be written to the disk: no folders, nothing that hides it, nothing a file system refuses.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| if matches!(character, '/' | '\\' | '\0') || character.is_control() { '_' } else { character })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let cleaned: String = cleaned.chars().take(200).collect();
    if cleaned.is_empty() { "Attachment".to_owned() } else { cleaned }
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
        let context = self.context();
        let mut tether = context.user_stash().connection();
        let found = Attachment::sync(context, file.into(), &mut tether).await.map_err(sdk)?;
        found.content_data(context, &mut tether).await.map_err(sdk)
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
    use super::{cards, clear_staging, free_name, safe_name};
    use crate::bodies::MessageFile;

    #[test]
    fn a_name_cannot_leave_its_folder_or_hide() {
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(safe_name("a\\b\0c"), "a_b_c");
        assert_eq!(safe_name("  "), "Attachment");
        assert_eq!(safe_name("Budget 2027.pdf"), "Budget 2027.pdf");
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

        let long = safe_name(&"x".repeat(250));
        assert_eq!(long, "x".repeat(200));
        let unicode = safe_name(&"💡".repeat(201));
        assert_eq!(unicode.chars().count(), 200);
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
