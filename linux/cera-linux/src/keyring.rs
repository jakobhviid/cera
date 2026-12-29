//! Cera's secrets in the desktop's keyring: the Secret Service through `oo7` (inside a Flatpak, the Secret portal),
//! as Vox Nubis keeps its own. Where Linux has no Secret Service, Cera keeps nothing (PRINCIPLES.md, 5): there is no
//! file to fall back to, and the sign-in says why it cannot keep the account.
//!
//! The core asks for its secrets while it works on the runtime, and `oo7` answers asynchronously; each call waits
//! for the answer on its worker thread (`block_in_place`), which the core asks for once when it opens and when an
//! account signs in.
//!
//! A locked keyring is unlocked before each use, through the Secret Service's own prompt (KWallet's password dialog on
//! KDE Plasma, the login keyring's on GNOME), as every app that keeps a secret there asks. Never read locked: KWallet
//! answers an item in a locked wallet with an empty secret and no error, which the core refuses
//! (`cera_core::keyring::kept`; ARCHITECTURE.md, "Signing in").

use cera_core::keyring::{ExposeSecret, Keyring, KeyringError, Secret};

/// The Secret Service, holding each secret as an item with the app's ID and the secret's name.
pub struct SecretService;

fn attributes(name: &str) -> [(&'static str, &str); 2] {
    [("application", crate::APP_ID), ("name", name)]
}

fn failed(error: oo7::Error) -> KeyringError {
    KeyringError(format!("the keyring: {error}"))
}

/// The keyring, unlocked: its prompt shown if it is locked. Dismissed, Cera says so and keeps nothing.
async fn unlocked(name: &str) -> Result<oo7::Keyring, KeyringError> {
    let keyring = oo7::Keyring::new().await.map_err(failed)?;
    if keyring.is_locked().await.map_err(failed)? {
        keyring.unlock().await.map_err(|error| refused(name, error))?;
    }
    Ok(keyring)
}

/// A dismissed unlock is the person's choice: said as a locked keyring, not as the bus's error.
fn refused(name: &str, error: oo7::Error) -> KeyringError {
    match error {
        oo7::Error::DBus(oo7::dbus::Error::Dismissed) => KeyringError::locked(name),
        error => failed(error),
    }
}

/// Runs `work` to its end from the core's synchronous call: on a worker of the runtime when there is one, or on a
/// runtime of its own (a call from outside, as a test makes).
fn wait<T>(work: impl Future<Output = T>) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => tokio::task::block_in_place(|| handle.block_on(work)),
        Err(_) => tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime").block_on(work),
    }
}

impl Keyring for SecretService {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        wait(async {
            let keyring = unlocked(name).await?;
            // An empty secret is kept as found, for the core to refuse, unless another item has the secret.
            let mut empty = None;
            for item in keyring.search_items(&attributes(name)).await.map_err(failed)? {
                // An item can be locked in an unlocked collection (the Secret Service allows it).
                if item.is_locked().await.map_err(failed)? {
                    item.unlock().await.map_err(|error| refused(name, error))?;
                }
                let secret = item.secret().await.map_err(failed)?;
                if let Ok(text) = std::str::from_utf8(secret.as_bytes()) {
                    if text.is_empty() {
                        empty = Some(Secret::from(String::new()));
                        continue;
                    }
                    return Ok(Some(Secret::from(text.to_owned())));
                }
            }
            Ok(empty)
        })
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        wait(async {
            let keyring = unlocked(name).await?;
            // Replacing the item kept before, if any.
            let label = format!("Cera: {name}");
            keyring.create_item(&label, &attributes(name), secret.expose_secret(), true).await.map_err(failed)
        })
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        wait(async {
            let keyring = unlocked(name).await?;
            keyring.delete(&attributes(name)).await.map_err(failed)
        })
    }
}
