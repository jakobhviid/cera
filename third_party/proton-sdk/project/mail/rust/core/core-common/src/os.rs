//! Collection of interfaces required for OS integration.
mod keychain;

use std::path::{Path, PathBuf};
use std::{fs, io};

pub use keychain::*;
use tokio::task::spawn_blocking;

/// This is a replacement for `fs::write` that writes to a tempfile and then renames it to `path`.
pub fn safe_write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let path = path.as_ref();
    let mut filename = path.file_name().unwrap_or_default().to_owned();
    filename.push(".tmp");
    let tmp_file = path.with_file_name(filename);
    fs::write(&tmp_file, contents)?;
    fs::rename(&tmp_file, path)?;
    Ok(())
}

/// This is a replacement for `fs::write` that writes to a tempfile and then renames it to `path`.
pub async fn safe_write_async<C: AsRef<[u8]> + Send + 'static>(
    path: impl Into<PathBuf>,
    contents: C,
) -> io::Result<()> {
    let path: PathBuf = path.into();
    match spawn_blocking(move || safe_write(path, contents)).await {
        Ok(res) => res,
        Err(_) => Err(io::Error::other("background task panicked")),
    }
}

/// Replaces all instances of the platform separator with `_`.
///
/// Note: this is only intended for the file name component, not a full path.
///
/// (Cera, patch 0024.) Also both separators, NUL and control characters, leading dots (so `.` and `..` name no
/// folder and nothing is hidden) and surrounding spaces; and cut to [`FILENAME_BYTES`] bytes on a character's
/// boundary, the extension kept where it is short: a name past 255 bytes (86 Chinese characters) could not be
/// written, and opening the attachment failed. An empty name is `attachment`.
#[must_use]
pub fn sanitize_filename(filename: &str) -> String {
    let cleaned: String = filename
        .chars()
        .map(|character| {
            if character == std::path::MAIN_SEPARATOR || matches!(character, '/' | '\\' | '\0') || character.is_control() {
                '_'
            } else {
                character
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let cleaned = within_bytes(cleaned, FILENAME_BYTES);
    if cleaned.is_empty() { "attachment".to_owned() } else { cleaned }
}

/// The most bytes [`sanitize_filename`] gives: what Linux's file systems and the Mac's take (255), less a little.
pub const FILENAME_BYTES: usize = 250;

/// `name` cut to `most` bytes on a character's boundary, its extension kept where it is short (up to 16 bytes).
fn within_bytes(name: &str, most: usize) -> String {
    if name.len() <= most {
        return name.to_owned();
    }
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 && name.len() - at <= 16 => (&name[..at], &name[at..]),
        _ => (name, ""),
    };
    let mut end = most.saturating_sub(extension.len()).min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", stem[..end].trim_end())
}

#[cfg(test)]
mod tests {
    use super::{FILENAME_BYTES, sanitize_filename};

    #[test]
    fn a_file_name_names_no_folder_and_fits_the_disk() {
        assert_eq!(sanitize_filename("report.pdf"), "report.pdf");
        assert_eq!(sanitize_filename("a/b\\c\0d"), "a_b_c_d");
        assert_eq!(sanitize_filename(".."), "attachment");
        assert_eq!(sanitize_filename("."), "attachment");
        assert_eq!(sanitize_filename(" .profile "), "profile");
        let long = format!("{}.pdf", "报".repeat(86));
        let cut = sanitize_filename(&long);
        assert!(cut.len() <= FILENAME_BYTES, "{} bytes", cut.len());
        assert_eq!(cut, format!("{}.pdf", "报".repeat(82)));
        assert_eq!(sanitize_filename(&"x".repeat(300)).len(), FILENAME_BYTES);
    }
}
