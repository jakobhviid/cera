//! The local server kept running for the accounts the person turned it on for (DESIGN.md, "Calendars and contacts for
//! other apps"): one server for every account, on loopback only, and only while an account is served; with none on,
//! nothing listens. Its port is the one last used (`dav-port` in Cera's data folder), so a client's URL keeps working,
//! else [`super::DEFAULT_PORT`] or the next free; another program on it is said, never moved from in silence. Each
//! account's username and password are made once and kept in the keyring; signed out, the account's are forgotten.
//! GNOME's Preferences and the Mac's core process both run it, and say what it says ([`ABOUT`], [`LocalServer::line`]).
//!
//! **Nothing here asks Proton.** Reading answers from the store; writing goes through the windows' own edits
//! (`tests/core/guard.rs`, `a_dav_client_polling_and_syncing_asks_proton_nothing`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

use super::{AccountDav, Credentials, DavServer, Principal, Registry};
use crate::core::{Account, OpenAccount};
use crate::keyring::{ExposeSecret as _, Keyring};

/// The file in Cera's data folder that keeps the port first used.
pub const PORT_FILE: &str = "dav-port";

/// What the group says of itself.
pub const ABOUT: &str = "Thunderbird, Evolution and other apps on this computer can read and change this account's calendars and \
                         contacts through Cera. Only apps on this computer can reach it, with this username and password.";

/// New Password…'s question and what it says.
pub const NEW_PASSWORD_TITLE: &str = "Make a New Password?";
pub const NEW_PASSWORD_WORDS: &str = "Apps signed in with the old password stop reaching this account until they are given the new one.";
pub const NEW_PASSWORD: &str = "New Password";

/// The server of one process: which accounts it serves, whether it listens, and on which port.
pub struct LocalServer {
    registry: Arc<Registry>,
    keyring: Arc<dyn Keyring>,
    port_file: PathBuf,
    state: Mutex<State>,
    /// One start or stop at a time: two starts would each take a port.
    listening: tokio::sync::Mutex<()>,
    /// Rings whenever the server starts or stops, or an account is served or not.
    told: watch::Sender<u64>,
}

#[derive(Default)]
struct State {
    server: Option<DavServer>,
    /// The port used before, held now by another program: nothing is served until it is free again.
    held: Option<u16>,
    starting: bool,
}

/// What a client is told the account is: its name, and its address.
pub fn principal(account: &Account) -> Principal {
    let name = account.display_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| account.name.clone());
    Principal { name, addresses: account.address.iter().cloned().collect() }
}

fn blocking_error(error: tokio::task::JoinError) -> String {
    error.to_string()
}

impl LocalServer {
    /// The server of a process whose data folder is `data`, keeping credentials in `keyring`. Nothing listens yet.
    pub fn new(data: &Path, keyring: Arc<dyn Keyring>) -> Arc<Self> {
        Arc::new(Self {
            registry: Registry::new(),
            keyring,
            port_file: data.join(PORT_FILE),
            state: Mutex::default(),
            listening: tokio::sync::Mutex::new(()),
            told: watch::channel(0).0,
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self) {
        self.told.send_modify(|count| *count += 1);
    }

    /// Rings whenever what [`Self::line`] or [`Self::url`] say may have changed.
    pub fn told(&self) -> watch::Receiver<u64> {
        self.told.subscribe()
    }

    /// Whether `user_id`'s account is served now.
    pub fn serves(&self, user_id: &str) -> bool {
        self.registry.serves(user_id)
    }

    /// The URL a client is given, while the server listens.
    pub fn url(&self) -> Option<String> {
        self.state().server.as_ref().map(DavServer::url)
    }

    /// What the Server row says: the URL while it listens, else why not (an account being on).
    pub fn line(&self) -> String {
        let state = self.state();
        if let Some(server) = &state.server {
            return server.url();
        }
        match state.held {
            Some(port) => format!(
                "Another program holds port {port}, which apps set up for Cera use, and may be taking their username and \
                 password: make a new password. Once the program has let go of the port, turn this off and on again."
            ),
            None if state.starting => "Starting…".to_owned(),
            None => "Not running. Turn this off and on again to try once more.".to_owned(),
        }
    }

    fn remembered_port(&self) -> Option<u16> {
        std::fs::read_to_string(&self.port_file).ok()?.trim().parse().ok()
    }

    /// The account's username and password, made and kept the first time.
    pub async fn credentials(&self, user_id: &str) -> Result<Credentials, String> {
        let (keyring, user_id) = (Arc::clone(&self.keyring), user_id.to_owned());
        tokio::task::spawn_blocking(move || Credentials::load_or_make(&*keyring, &user_id))
            .await
            .map_err(blocking_error)?
            .map_err(|error| error.to_string())
    }

    /// The account's username and password as words, for a window to show and copy.
    pub async fn shown_credentials(&self, user_id: &str) -> Result<(String, String), String> {
        self.credentials(user_id).await.map(|credentials| (credentials.username.clone(), credentials.password.expose_secret().to_owned()))
    }

    async fn serve(&self, open: Arc<OpenAccount>, account: &Account) -> Result<(), String> {
        let credentials = self.credentials(&account.user_id).await?;
        self.registry.serve(&account.user_id, &credentials, Arc::new(AccountDav::new(open, principal(account))));
        Ok(())
    }

    /// Serves every account of `open` turned on that is not served yet, and none of `gone`; then listens as needed.
    /// Called once the accounts are open and whenever they change. Gives what could not be served, in words.
    pub async fn follow(&self, open: &[(Account, Arc<OpenAccount>)], gone: &[String]) -> Vec<String> {
        for user_id in gone {
            self.registry.stop_serving(user_id);
        }
        let mut problems = Vec::new();
        for (account, open) in open {
            if self.registry.serves(&account.user_id) || !open.dav_on().await {
                continue;
            }
            if let Err(problem) = self.serve(Arc::clone(open), account).await {
                problems.push(problem);
            }
        }
        self.listen().await;
        problems
    }

    /// The person's switch for `account`: kept in its store, then served or not, and the server listening as needed.
    pub async fn set_on(&self, open: Arc<OpenAccount>, account: &Account, on: bool) -> Result<(), String> {
        open.set_dav_on(on).await.map_err(|error| error.to_string())?;
        let served = if on {
            self.serve(open, account).await
        } else {
            self.registry.stop_serving(&account.user_id);
            Ok(())
        };
        self.listen().await;
        served
    }

    /// New Password…: made anew and kept, and the account served with it at once if it is served, so the old no longer
    /// signs in. Gives the new ones as words.
    pub async fn new_password(&self, open: Arc<OpenAccount>, account: &Account) -> Result<(String, String), String> {
        let (keyring, user_id) = (Arc::clone(&self.keyring), account.user_id.clone());
        let credentials = tokio::task::spawn_blocking(move || Credentials::regenerate(&*keyring, &user_id))
            .await
            .map_err(blocking_error)?
            .map_err(|error| error.to_string())?;
        if self.registry.serves(&account.user_id) {
            self.registry.serve(&account.user_id, &credentials, Arc::new(AccountDav::new(open, principal(account))));
        }
        self.tell();
        Ok((credentials.username.clone(), credentials.password.expose_secret().to_owned()))
    }

    /// An account signed out: served no more, and its credentials forgotten.
    pub async fn signed_out(&self, user_id: &str) -> Result<(), String> {
        self.registry.stop_serving(user_id);
        self.listen().await;
        let (keyring, user_id) = (Arc::clone(&self.keyring), user_id.to_owned());
        tokio::task::spawn_blocking(move || Credentials::forget(&*keyring, &user_id)).await.map_err(blocking_error)?.map_err(|error| error.to_string())
    }

    /// Listens while an account is served, and stops once none is. The first port used is kept, and the only one from
    /// then on; one held by another program is said, and tried again only when an account is turned off and on.
    pub async fn listen(&self) {
        let _one = self.listening.lock().await;
        if self.registry.is_empty() {
            let stopped = {
                let mut state = self.state();
                state.held = None;
                state.server.take().is_some()
            };
            if stopped {
                tracing::info!("the local DAV server stopped: no account is served");
            }
            self.tell();
            return;
        }
        if self.state().server.is_some() {
            self.tell();
            return;
        }
        let remembered = self.remembered_port();
        self.state().starting = true;
        self.tell();
        let started = DavServer::start(Arc::clone(&self.registry), remembered).await;
        let mut state = self.state();
        state.starting = false;
        match started {
            Ok(server) => {
                state.held = None;
                if remembered.is_none()
                    && let Err(error) = std::fs::write(&self.port_file, server.port().to_string())
                {
                    tracing::warn!("the local DAV server's port was not kept: {}", error.kind());
                }
                // Turned off while it started: not kept.
                if !self.registry.is_empty() {
                    state.server = Some(server);
                }
            }
            Err(error) => {
                state.held = remembered.filter(|_| error.kind() == std::io::ErrorKind::AddrInUse);
                tracing::warn!("the local DAV server could not listen: {}", error.kind());
            }
        }
        drop(state);
        self.tell();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring::{KeyringError, Secret};
    use std::collections::HashMap;

    #[derive(Default)]
    struct Kept(Mutex<HashMap<String, String>>);

    impl Keyring for Kept {
        fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
            Ok(self.0.lock().unwrap().get(name).cloned().map(Secret::from))
        }
        fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
            self.0.lock().unwrap().insert(name.to_owned(), secret.expose_secret().to_owned());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), KeyringError> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    /// Nothing listens while no account is served, and the Server row says so.
    #[tokio::test]
    async fn nothing_listens_while_no_account_is_served() {
        let folder = tempfile::tempdir().unwrap();
        let server = LocalServer::new(folder.path(), Arc::new(Kept::default()));
        server.listen().await;
        assert_eq!(server.url(), None);
        assert!(!folder.path().join(PORT_FILE).exists(), "no port kept before one is used");
        assert!(server.line().starts_with("Not running"), "{}", server.line());
    }

    /// The port used before, held by another program: said, with what to do, never moved from in silence.
    #[test]
    fn a_port_held_by_another_program_is_said() {
        let folder = tempfile::tempdir().unwrap();
        let server = LocalServer::new(folder.path(), Arc::new(Kept::default()));
        server.state().held = Some(8232);
        let said = server.line();
        assert!(said.contains("port 8232") && said.contains("make a new password"), "{said}");
    }

    /// Credentials are made once and kept, made anew only when asked, and forgotten at sign-out.
    #[tokio::test]
    async fn credentials_are_kept_until_made_anew_or_forgotten() {
        let folder = tempfile::tempdir().unwrap();
        let kept = Arc::new(Kept::default());
        let server = LocalServer::new(folder.path(), kept.clone());
        let first = server.shown_credentials("user-1").await.unwrap();
        assert_eq!(server.shown_credentials("user-1").await.unwrap(), first, "kept, not made again");
        assert!(first.0.starts_with("cera-"));
        server.signed_out("user-1").await.unwrap();
        assert!(kept.0.lock().unwrap().is_empty(), "forgotten at sign-out");
        assert_ne!(server.shown_credentials("user-1").await.unwrap(), first);
    }
}
