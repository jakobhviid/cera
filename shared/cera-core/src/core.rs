//! The core over Proton's SDK: one `MailContext` for the process, holding every account (ARCHITECTURE.md, "The core:
//! Proton's SDK, and what Cera adds"). Cera builds on `mail-common`, under the SDK's `mail-uniffi`, and wires the
//! session itself.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mail_common::MailContext;
use mail_api_session::session::EnvIdExt;
use mail_core_api::session::EnvId;
use mail_core_common::Origin;
use mail_core_common::datatypes::ApiConfig;
use mail_core_common::db::account::SessionEncryptionKey;
use mail_core_common::event_loop::EventPollMode;
use mail_core_common::os::{KeyChain, KeyChainExt};
use mail_core_common::services::EventPollConfigService;
use mail_issue_reporter_service::NoopIssueReporter;
use mail_log_service::{Config as LogConfig, LogService};

use crate::identity;
use crate::sign_in::{DeviceCode, SignIn, SignInError};

/// How far the SDK's cache may grow, in bytes, before it evicts.
const CACHE_SIZE: u64 = 512 << 20;

/// How often each account's event loop asks Proton for changes while Cera is in use (ARCHITECTURE.md, "Notifications
/// and running in the background").
pub const EVENT_INTERVAL: Duration = Duration::from_secs(30);

/// Where the core keeps its files: given by the platform (XDG folders on Linux, the app's container on the Mac).
#[derive(Clone, Debug)]
pub struct Paths {
    /// What must be kept: the sessions (`account.db`) and each account's database.
    pub data: PathBuf,
    /// What may be thrown away: the SDK's caches and logs.
    pub cache: PathBuf,
}

/// Which Proton the core talks to.
#[derive(Clone, Debug)]
pub enum Server {
    Proton,
    /// Another address, for tests against a mock; it has no certificate pins.
    Custom(String),
}

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("the folder {0} could not be made: {1}")]
    Folder(PathBuf, std::io::Error),
    #[error("the keyring could not be used: {0}")]
    KeyRing(String),
    #[error("Proton's SDK could not start: {0}")]
    Sdk(String),
}

/// The running core.
pub struct Core {
    mail: Arc<MailContext>,
}

impl Core {
    /// Opens the core on the folders given, with the platform's keyring, on the tokio runtime it runs on.
    pub async fn open(paths: &Paths, key_chain: Arc<dyn KeyChain>, server: Server) -> Result<Self, CoreError> {
        let folders = [
            paths.data.join("sessions"),
            paths.data.join("accounts"),
            paths.cache.join("core"),
            paths.cache.join("mail"),
            paths.cache.join("logs"),
        ];
        for folder in &folders {
            std::fs::create_dir_all(folder).map_err(|error| CoreError::Folder(folder.clone(), error))?;
        }
        // The one app-wide key the SDK encrypts every account's tokens and key passphrase with; the only item Cera
        // keeps in the keyring (ARCHITECTURE.md, "Signing in").
        let kept = key_chain.load::<SessionEncryptionKey>().map_err(|error| CoreError::KeyRing(error.to_string()))?;
        if kept.is_none() {
            key_chain.store(SessionEncryptionKey::random()).map_err(|error| CoreError::KeyRing(error.to_string()))?;
        }
        let env_id = match server {
            Server::Proton => EnvId::new_prod(),
            Server::Custom(address) => {
                EnvId::new_custom_url(&address).map_err(|error| CoreError::Sdk(format!("{address}: {error}")))?
            }
        };
        let api_config = ApiConfig { app_details: identity::app_details(), env_id, ..ApiConfig::default() };
        let logs = LogConfig::builder().name("cera".to_owned()).directory(folders[4].clone()).build();
        let mail = MailContext::new(
            Origin::App,
            tokio::runtime::Handle::current(),
            folders[0].clone(),
            folders[1].clone(),
            folders[2].clone(),
            folders[3].clone(),
            CACHE_SIZE,
            None,
            key_chain,
            api_config,
            None,
            None,
            LogService::new(logs),
            EventPollMode::Automatic(EVENT_INTERVAL),
            Default::default(),
            Arc::new(NoopIssueReporter),
            None,
        )
        .await
        .map_err(|error| CoreError::Sdk(error.to_string()))?;
        Ok(Self { mail })
    }

    /// Starts signing in through the default browser: asks Proton for a fork, and gives the code to show and the
    /// page to open ([`SignIn`]).
    pub async fn begin_sign_in(&self) -> Result<SignIn, SignInError> {
        let accounts_before = self.account_ids().await.map_err(|error| SignInError::Flow(error.to_string()))?;
        let mut flow = self.mail.new_login_flow().await.map_err(|error| SignInError::Flow(error.to_string()))?;
        let code = flow.generate_sign_in_qr_code(true).await.map_err(|error| SignInError::Flow(error.to_string()))?;
        let code = DeviceCode::parse(&code)?;
        Ok(SignIn::new(flow, code, Arc::clone(&self.mail), accounts_before.into_iter().collect()))
    }

    /// How often every account's event loop asks Proton for changes: [`EVENT_INTERVAL`] while a window is in use,
    /// longer behind (PRINCIPLES.md, 12). Running loops follow at once, polling next one interval from now
    /// (`third_party/patches/0004`).
    pub fn set_poll_interval(&self, every: Duration) {
        self.config().set_automatic_interval(every);
    }

    pub fn poll_interval(&self) -> Option<Duration> {
        self.config().automatic_interval()
    }

    fn config(&self) -> &EventPollConfigService {
        self.mail.core_context().get_service::<EventPollConfigService>()
    }

    /// The accounts kept, by their Proton user ID.
    pub async fn account_ids(&self) -> Result<Vec<String>, CoreError> {
        let accounts = self.mail.get_accounts().await.map_err(|error| CoreError::Sdk(error.to_string()))?;
        Ok(accounts.into_iter().map(|account| account.remote_id.to_string()).collect())
    }
}
