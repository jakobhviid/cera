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
        self.0.load(name_of(kind)).map_err(sdk_error)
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
}
