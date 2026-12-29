//! Where the platform keeps Cera's secrets (ARCHITECTURE.md, "Signing in"): the Secret Service on Linux, the Keychain
//! on the Mac. A platform gives the core a [`Keyring`]; the core hands it to Proton's SDK as the SDK's own key chain,
//! so no crate but this one sees the SDK's types.
//!
//! The SDK keeps one item here, the key it encrypts every account's tokens and key passphrase with. The password is
//! never kept anywhere.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core_common::os::{KeyChain, KeyChainEntryKind, KeyChainError};

/// A secret, kept out of debug output and wiped from memory when dropped; `expose_secret` reads it.
pub use secrecy::{ExposeSecret, SecretString as Secret};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct KeyringError(pub String);

/// How every locked keyring's error begins, for a window to tell it from another failure.
pub const LOCKED: &str = "the keyring is locked";

impl KeyringError {
    /// The keyring is locked, or gave an empty secret for `name` (KWallet's Secret Service answers so for an item in
    /// a locked wallet, with no error): what to tell the person, rather than the SDK's "The length of the key is
    /// invalid" or a key made anew over the one kept.
    #[must_use]
    pub fn locked(name: &str) -> Self {
        Self(format!(
            "{LOCKED}, or gave Cera an empty secret for its {name}: unlock the keyring (KWallet on KDE Plasma, the \
             login keyring on GNOME) and start Cera again"
        ))
    }
}

/// What a platform's keyring loaded, as Cera takes it: an empty secret is never a secret kept, nor "nothing kept", since
/// either would lose what is kept (a new session key over the old makes every store unreadable, and they are removed;
/// new DAV credentials over the old lock other apps out). Every `load` of the core goes through this.
pub fn kept(name: &str, loaded: Option<Secret>) -> Result<Option<Secret>, KeyringError> {
    match loaded {
        Some(secret) if secret.expose_secret().trim().is_empty() => Err(KeyringError::locked(name)),
        loaded => Ok(loaded),
    }
}

/// A platform's keyring, holding Cera's secrets by name (`session-key`, ...).
pub trait Keyring: Send + Sync {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError>;
    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError>;
    /// Removing what is not there is not an error.
    fn delete(&self, name: &str) -> Result<(), KeyringError>;
}

/// A keyring in memory, for tests: what it keeps ends with it.
#[derive(Default)]
pub struct InMemory {
    secrets: Mutex<HashMap<String, Secret>>,
}

impl Keyring for InMemory {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        Ok(self.secrets.lock().expect("not poisoned").get(name).cloned())
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        self.secrets.lock().expect("not poisoned").insert(name.to_owned(), secret);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        self.secrets.lock().expect("not poisoned").remove(name);
        Ok(())
    }
}

/// The name each of the SDK's items is kept under.
fn name_of(kind: KeyChainEntryKind) -> &'static str {
    match kind {
        KeyChainEntryKind::EncryptionKey => "session-key",
        KeyChainEntryKind::DeviceKey => "device-key",
        KeyChainEntryKind::PinHash => "pin-hash",
    }
}

/// A platform's keyring as the SDK's key chain.
pub(crate) struct ForSdk(pub Arc<dyn Keyring>);

fn sdk_error(error: KeyringError) -> KeyChainError {
    KeyChainError::new(Box::new(error))
}

impl KeyChain for ForSdk {
    fn store_entry(&self, kind: KeyChainEntryKind, key: Secret) -> Result<(), KeyChainError> {
        self.0.store(name_of(kind), key).map_err(sdk_error)
    }

    fn delete_entry(&self, kind: KeyChainEntryKind) -> Result<(), KeyChainError> {
        self.0.delete(name_of(kind)).map_err(sdk_error)
    }

    fn load_entry(&self, kind: KeyChainEntryKind) -> Result<Option<Secret>, KeyChainError> {
        let name = name_of(kind);
        self.0.load(name).and_then(|loaded| kept(name, loaded)).map_err(sdk_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_core_common::db::account::SessionEncryptionKey;
    use mail_core_common::os::KeyChainExt;

    #[test]
    fn the_sdk_keeps_its_session_key_under_one_name() {
        let keyring = Arc::new(InMemory::default());
        let sdk = ForSdk(keyring.clone());
        assert!(sdk.load::<SessionEncryptionKey>().unwrap().is_none());
        sdk.store(SessionEncryptionKey::random()).unwrap();
        let kept = keyring.load("session-key").unwrap().expect("kept under session-key");
        assert!(!kept.expose_secret().is_empty());
        assert!(sdk.load::<SessionEncryptionKey>().unwrap().is_some());
        sdk.delete::<SessionEncryptionKey>().unwrap();
        assert!(keyring.load("session-key").unwrap().is_none());
    }

    #[test]
    fn an_empty_secret_is_a_locked_keyring_never_a_key() {
        let keyring = Arc::new(InMemory::default());
        keyring.store("session-key", Secret::from(String::new())).unwrap();
        let error = ForSdk(keyring.clone()).load::<SessionEncryptionKey>().err().expect("refused");
        assert!(error.to_string().contains("keyring is locked"), "{error}");
        assert!(kept("session-key", Some(Secret::from(" \n".to_owned()))).is_err());
        assert!(kept("session-key", None).unwrap().is_none());
        assert_eq!(kept("session-key", Some(Secret::from("a".to_owned()))).unwrap().unwrap().expose_secret(), "a");
    }
}
