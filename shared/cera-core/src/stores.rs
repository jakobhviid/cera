//! The SDK's stores on disk, made ready before the SDK opens them: every one encrypted with the key derived from the
//! keyring's session key (ARCHITECTURE.md, "What is kept, and where"; `third_party/patches/0008`).
//!
//! A plain store, from a build before encryption, is encrypted in place. A store the key does not open was made under
//! a key the keyring no longer holds: what it kept (sessions, cached mail) cannot be read again, so it is removed, and
//! the accounts sign in again.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use mail_stash::rusqlite::{Connection, OpenFlags};
use mail_stash::stash::{CIPHER_PAGE_SIZE, StashKey};

/// What a plain SQLite file begins with; an encrypted one begins with random bytes.
const PLAIN_HEADER: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}: {1}")]
    File(PathBuf, std::io::Error),
    #[error("{0}: {1}")]
    Sqlite(PathBuf, mail_stash::rusqlite::Error),
}

/// What was done to a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prepared {
    /// Encrypted with the key already.
    Kept,
    /// Plain, now encrypted.
    Encrypted,
    /// Made under another key, so removed.
    Removed,
}

/// Starts SQLite (SQLCipher) once, before any thread but the one starting it can use it. SQLite marks itself started
/// before its extra start-up step has run, and SQLCipher's is that step: it registers `sqlcipher_export` and sets up
/// the crypto provider. A second thread that opens a connection in between finds SQLite started and goes on without
/// them: "no such function: sqlcipher_export", and, rarely, a crash. Every use of SQLite in `cera-core` comes after
/// this (`Core::open` and the store checks), so no thread meets SQLite half started (ARCHITECTURE.md, "Using the SDK").
///
/// It also has the process wait, as it ends, for the SDK's search index workers to finish closing their stores. A worker
/// is a thread of its own that nobody joins, and SQLCipher's own clean-up at exit frees the memory a close is using: a
/// process that ended while a worker closed (the core's test binaries, after their last test) crashed with SIGSEGV in
/// `sqlcipher_free`, about once in a few hundred runs. SQLCipher registers its clean-up with `atexit` as SQLite starts,
/// and handlers run last in, first out, so this one, registered just after, runs before it (ARCHITECTURE.md, "Using
/// the SDK").
pub(crate) fn ready() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        // Opening a connection starts SQLite whole; the others wait here until it has.
        drop(Connection::open_in_memory());
        // SAFETY: `atexit` is given a function that takes nothing and does not unwind.
        if unsafe { libc::atexit(wait_for_closing_stores) } != 0 {
            tracing::warn!("a process ending cannot wait for the stores closing");
        }
    });
}

/// Waits at most five seconds, as the process ends, for every search index worker whose account was closed to end.
extern "C" fn wait_for_closing_stores() {
    if !mail_common::wait_for_closed_search_workers(std::time::Duration::from_secs(5)) {
        tracing::warn!("a process ending with a search index worker still closing its store");
    }
}

/// Lets this process open as many files as the system allows it, once, before the first store. One core with one
/// account holds 74 files open (descriptors, its stores and their journals among them; measured on the Mac on
/// 2026-12-30), and macOS starts an app with 256 allowed (launchd's soft limit; the hard one is unlimited), so a core
/// process with a few accounts would fail at the next store with "unable to open database file". The soft limit is
/// raised to the hard one, at most `OPEN_MAX` (10240), the most macOS's `setrlimit` takes for open files
/// (getrlimit(2)). Linux's sessions allow 1024, a dozen accounts, and are left as they are: some libraries still
/// `select()`, which a descriptor past 1024 breaks (ARCHITECTURE.md, "Using the SDK").
pub(crate) fn allow_open_files() {
    #[cfg(target_os = "macos")]
    {
        static RAISED: std::sync::Once = std::sync::Once::new();
        RAISED.call_once(|| {
            const OPEN_MAX: libc::rlim_t = 10240;
            let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
            // SAFETY: getrlimit and setrlimit read and write the one struct given, which lives through each call.
            if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
                tracing::warn!("the open files allowed are unknown: {}", std::io::Error::last_os_error());
                return;
            }
            let wanted = limit.rlim_max.min(OPEN_MAX);
            if limit.rlim_cur >= wanted {
                return;
            }
            let was = limit.rlim_cur;
            limit.rlim_cur = wanted;
            // SAFETY: as above.
            if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) } == 0 {
                tracing::info!("open files allowed: {wanted}, from {was}");
            } else {
                tracing::warn!("open files allowed stay {was}: {}", std::io::Error::last_os_error());
            }
        });
    }
}

/// Makes every store (`*.db`) in `folder` one the SDK opens with `key`.
pub fn prepare(folder: &Path, key: &StashKey) -> Result<Vec<(PathBuf, Prepared)>, StoreError> {
    ready();
    let entries = fs::read_dir(folder).map_err(|error| StoreError::File(folder.to_owned(), error))?;
    let mut done = Vec::new();
    for entry in entries {
        let path = entry.map_err(|error| StoreError::File(folder.to_owned(), error))?.path();
        if path.extension().is_some_and(|extension| extension == "db") {
            let prepared = prepare_one(&path, key)?;
            done.push((path, prepared));
        }
    }
    Ok(done)
}

fn prepare_one(path: &Path, key: &StashKey) -> Result<Prepared, StoreError> {
    if is_plain(path)? {
        encrypt(path, key)?;
        return Ok(Prepared::Encrypted);
    }
    if opens_with(path, key) {
        return Ok(Prepared::Kept);
    }
    remove(path)?;
    Ok(Prepared::Removed)
}

fn is_plain(path: &Path) -> Result<bool, StoreError> {
    let mut header = [0; 16];
    let mut file = fs::File::open(path).map_err(|error| StoreError::File(path.to_owned(), error))?;
    match file.read_exact(&mut header) {
        Ok(()) => Ok(&header == PLAIN_HEADER),
        // An empty file is a store SQLite has not written yet: nothing to keep.
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(StoreError::File(path.to_owned(), error)),
    }
}

fn opens_with(path: &Path, key: &StashKey) -> bool {
    let Ok(connection) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return false };
    connection.execute_batch(&key.pragmas()).is_ok()
        && connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get::<_, i64>(0)).is_ok()
}

/// Copies a plain store into an encrypted one beside it (SQLCipher's `sqlcipher_export`, with the version the SDK's
/// migrations read), then puts that in its place.
fn encrypt(path: &Path, key: &StashKey) -> Result<(), StoreError> {
    let sqlite = |error| StoreError::Sqlite(path.to_owned(), error);
    let encrypted = path.with_extension("db-encrypting");
    let _ = fs::remove_file(&encrypted);
    {
        let connection = Connection::open(path).map_err(sqlite)?;
        // What the write-ahead log holds goes into the file first.
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).map_err(sqlite)?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(sqlite)?;
        let target = encrypted.to_string_lossy().replace('\'', "''");
        connection
            .execute_batch(&format!(
                "ATTACH DATABASE '{target}' AS encrypted KEY {key};
                 PRAGMA encrypted.cipher_page_size = {CIPHER_PAGE_SIZE};
                 SELECT sqlcipher_export('encrypted');
                 PRAGMA encrypted.user_version = {version};
                 DETACH DATABASE encrypted;",
                key = key.literal(),
            ))
            .map_err(sqlite)?;
    }
    remove(path)?;
    fs::rename(&encrypted, path).map_err(|error| StoreError::File(path.to_owned(), error))
}

/// Removes a store with its write-ahead log and shared memory.
fn remove(path: &Path) -> Result<(), StoreError> {
    for suffix in ["", "-wal", "-shm"] {
        let file = PathBuf::from(format!("{}{suffix}", path.display()));
        match fs::remove_file(&file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(StoreError::File(file, error)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> StashKey {
        StashKey::new([byte; 32])
    }

    /// On the Mac the core may open far more than the 256 files macOS starts an app with.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_allows_more_open_files_than_an_app_starts_with() {
        allow_open_files();
        let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: getrlimit writes the one struct given.
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) }, 0);
        // At least: a shell may have raised it further already (mac/build-rust.sh test does).
        assert!(limit.rlim_cur >= limit.rlim_max.min(10240), "{} of {}", limit.rlim_cur, limit.rlim_max);
        assert!(limit.rlim_cur > 256);
    }

    fn plain_store(path: &Path) {
        ready();
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA user_version = 7;
                 CREATE TABLE messages (subject TEXT);
                 INSERT INTO messages VALUES ('Lab one-off');",
            )
            .unwrap();
    }

    fn subjects(path: &Path, key: &StashKey) -> Vec<String> {
        ready();
        let connection = Connection::open(path).unwrap();
        connection.execute_batch(&key.pragmas()).unwrap();
        let mut statement = connection.prepare("SELECT subject FROM messages").unwrap();
        statement.query_map([], |row| row.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn a_plain_store_is_encrypted_in_place() {
        let folder = tempfile::tempdir().unwrap();
        let store = folder.path().join("user.db");
        plain_store(&store);

        let done = prepare(folder.path(), &key(1)).unwrap();
        assert_eq!(done, [(store.clone(), Prepared::Encrypted)]);
        assert!(!is_plain(&store).unwrap());
        let bytes = fs::read(&store).unwrap();
        assert!(!bytes.windows(11).any(|window| window == b"Lab one-off"), "the text is not on disk in the clear");
        assert_eq!(subjects(&store, &key(1)), ["Lab one-off"]);
        let connection = Connection::open(&store).unwrap();
        connection.execute_batch(&key(1).pragmas()).unwrap();
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version, 7, "the SDK's migrations still know where the store stands");
    }

    #[test]
    fn an_encrypted_store_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let store = folder.path().join("account.db");
        plain_store(&store);
        prepare(folder.path(), &key(1)).unwrap();

        assert_eq!(prepare(folder.path(), &key(1)).unwrap(), [(store.clone(), Prepared::Kept)]);
        assert_eq!(subjects(&store, &key(1)), ["Lab one-off"]);
    }

    #[test]
    fn a_store_under_a_lost_key_is_removed() {
        let folder = tempfile::tempdir().unwrap();
        let store = folder.path().join("account.db");
        plain_store(&store);
        prepare(folder.path(), &key(1)).unwrap();

        assert_eq!(prepare(folder.path(), &key(2)).unwrap(), [(store.clone(), Prepared::Removed)]);
        assert!(!store.exists());
    }
}
