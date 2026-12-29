//! The keyring of `cera-dev` on a machine with no Secret Service, as the lab's headless server: each secret in a file
//! only its owner reads, in a folder only its owner opens.
//!
//! For the lab's throwaway accounts alone. The app never does this (PRINCIPLES.md, 5): where Linux has no Secret
//! Service, Cera keeps nothing. This file lives in `cera-dev` so no app can reach it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use cera_core::keyring::{ExposeSecret, Keyring, KeyringError, Secret};

pub struct LabFile {
    folder: PathBuf,
}

impl LabFile {
    pub fn open(folder: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
        Ok(Self { folder })
    }

    fn path(&self, name: &str) -> Result<PathBuf, KeyringError> {
        if name.is_empty() || !name.chars().all(|character| character.is_ascii_alphanumeric() || character == '-') {
            return Err(KeyringError::failed(format!("{name:?} is not a keyring name")));
        }
        Ok(self.folder.join(name))
    }
}

fn error(error: std::io::Error) -> KeyringError {
    KeyringError::failed(error)
}

impl Keyring for LabFile {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        match fs::read_to_string(self.path(name)?) {
            Ok(text) => Ok(Some(Secret::from(text))),
            Err(problem) if problem.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(problem) => Err(error(problem)),
        }
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        let path = self.path(name)?;
        let partial = path.with_extension("partial");
        let mut file =
            fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&partial).map_err(error)?;
        file.write_all(secret.expose_secret().as_bytes()).map_err(error)?;
        file.sync_all().map_err(error)?;
        fs::rename(&partial, &path).map_err(error)
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        match fs::remove_file(self.path(name)?) {
            Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => Err(error(problem)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_secrets_for_its_owner_alone() {
        let folder = tempfile::tempdir().unwrap();
        let keyring = LabFile::open(folder.path().join("keyring")).unwrap();
        assert!(keyring.load("session-key").unwrap().is_none());
        keyring.store("session-key", Secret::from("one".to_owned())).unwrap();
        keyring.store("session-key", Secret::from("two".to_owned())).unwrap();
        assert_eq!(keyring.load("session-key").unwrap().unwrap().expose_secret(), "two");
        let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(folder.path().join("keyring")), 0o700);
        assert_eq!(mode(folder.path().join("keyring/session-key")), 0o600);
        keyring.delete("session-key").unwrap();
        keyring.delete("session-key").unwrap();
        assert!(keyring.load("session-key").unwrap().is_none());
        assert!(keyring.store("../out", Secret::from("x".to_owned())).is_err());
    }
}
