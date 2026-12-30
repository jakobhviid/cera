//! One core process (docs/design/mac-process-model.md, 5): the core takes an exclusive lock on `core.lock` in its own
//! data folder before it opens a store or listens, and a process that cannot take it ends having done nothing. Launch
//! Services already gives a running app's second launch to the first; the lock holds where it does not (the binary
//! started by hand, `open -n`).

use std::fs::File;
use std::path::{Path, PathBuf};

/// The lock's name in the data folder.
pub const FILE: &str = "core.lock";

/// The lock, held until dropped (or the process ends, which lets it go with its descriptor).
#[derive(Debug)]
pub struct Lock {
    _file: File,
    path: PathBuf,
}

/// Why the lock was not taken.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// Another core holds it: this one ends having opened nothing.
    #[error("another core holds {0}")]
    Held(PathBuf),
    #[error("{0} could not be opened: {1}")]
    File(PathBuf, std::io::Error),
}

impl Lock {
    /// Takes `core.lock` in `data`, making the folder where it is not yet; never waits.
    pub fn take(data: &Path) -> Result<Self, LockError> {
        use std::os::fd::AsRawFd as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let path = data.join(FILE);
        std::fs::create_dir_all(data).map_err(|error| LockError::File(path.clone(), error))?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(|error| LockError::File(path.clone(), error))?;
        // SAFETY: flock takes the descriptor of a file this function owns, open for the call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = std::io::Error::last_os_error();
            return Err(match error.raw_os_error() {
                Some(code) if code == libc::EWOULDBLOCK => LockError::Held(path),
                _ => LockError::File(path, error),
            });
        }
        tracing::info!(path = %path.display(), "took the core's lock");
        Ok(Self { _file: file, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_core_finds_the_lock_held_until_the_first_lets_it_go() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = Lock::take(folder.path()).expect("the first core takes it");
        // Another descriptor, as another process's would be: flock's locks are its open files'.
        assert!(matches!(Lock::take(folder.path()), Err(LockError::Held(_))), "a second core ends having opened nothing");
        drop(first);
        Lock::take(folder.path()).expect("taken again once let go, as after a crash");
    }
}
