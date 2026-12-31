//! Meet's core for one account: made with Cera's identity, its stores encrypted, running on a fork of the account's
//! session, every request counted.

use std::path::Path;
use std::sync::Arc;

use muon::auth::{Auth, WithSelectorFlow};
use muon::common::sdk::Sdk;
use proton_meet_core::app::App;
use proton_meet_core::infra::muon::AuthStore;
use proton_meet_core::infra::ports::user_key_provider::{UserKeyProvider, UserKeyProviderResult};
use proton_meet_core::infra::storage::StoreKey;
use proton_meet_core::infra::storage::error::StorageError;
use proton_meet_core::ProtonUserKey;
use zeroize::Zeroizing;

use crate::{Identity, Requests};

/// Meet's API and its MLS service, as Proton's apps reach them (the mobile app's `env.dart`, `prod`).
pub const HOST: &str = "meet.proton.me/meet/api";
/// The core's environment: Proton's production.
const ENVIRONMENT: &str = "prod";

/// What went wrong, in words to show or log: never a passphrase, a token or a link's password.
#[derive(Debug)]
pub enum Error {
    /// The core refused or failed.
    Core(String),
    /// The request count refused a request (past a limit).
    Refused(String),
    /// The fork could not be taken.
    Fork(String),
    /// The fork's end did not reach Proton or was refused.
    Ending(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(why) => write!(f, "Meet's core: {why}"),
            Self::Refused(why) => write!(f, "{why}"),
            Self::Fork(why) => write!(f, "the session fork was not taken: {why}"),
            Self::Ending(why) => write!(f, "the session fork was not ended: {why}"),
        }
    }
}

impl std::error::Error for Error {}

fn core(error: impl std::fmt::Display) -> Error {
    Error::Core(error.to_string())
}

/// The key passphrase of the one account the core runs for, held in memory alone; the core asks for it to open the
/// account's keys (the Personal room's password, a meeting's name).
struct Passphrase {
    user_id: String,
    secret: Zeroizing<String>,
}

#[async_trait::async_trait]
impl UserKeyProvider for Passphrase {
    /// Not asked by the native core (its keys come from Proton with the user's state).
    async fn get_default_user_key(&self, _user_id: String) -> UserKeyProviderResult<ProtonUserKey> {
        Err(StorageError::NotFound { table: "user_keys".to_owned(), key: "default".to_owned() })
    }

    async fn get_user_key_passphrase(&self, user_id: String) -> UserKeyProviderResult<String> {
        if user_id == self.user_id {
            Ok(self.secret.to_string())
        } else {
            Err(StorageError::NotFound { table: "passphrases".to_owned(), key: "another account".to_owned() })
        }
    }
}

/// Meet's core for one account.
pub struct Meet {
    app: App,
    auth: AuthStore,
    /// The SDK the core names in `x-pm-origin-sdk` (its own, made from Cera's identity), for the requests the glue
    /// sends on the core's session.
    sdk: Sdk,
    requests: Requests,
    user_id: String,
}

impl Meet {
    /// Makes the core for the account `user_id`: Cera's identity, its stores in `stores` encrypted under `key`, the
    /// account's key passphrase for its keys, and every request asked of `requests` first. Making it sends nothing.
    /// Cera's core must be open first: it starts SQLite once, before any other thread opens a store.
    pub async fn open(
        identity: &Identity,
        stores: &Path,
        key: StoreKey,
        user_id: &str,
        passphrase: Zeroizing<String>,
        requests: Requests,
    ) -> Result<Self, Error> {
        // With the core in, the build holds both of rustls's providers (Cera's aws-lc-rs, the core's ring), and a TLS
        // client made without naming one panics: Cera's is installed as the process's default first. Already
        // installed (by an earlier call, or the app) is as good.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let auth = AuthStore::from_env_str(ENVIRONMENT.to_owned(), Arc::new(tokio::sync::Mutex::new(Auth::None)));
        let provider = Arc::new(Passphrase { user_id: user_id.to_owned(), secret: passphrase });
        let stores = stores.to_str().ok_or_else(|| Error::Core("the stores' folder is not UTF-8".to_owned()))?;
        let app = App::new_with_store_key(
            ENVIRONMENT.to_owned(),
            identity.app_version.clone(),
            identity.user_agent.clone(),
            stores.to_owned(),
            auth.clone(),
            HOST.to_owned(),
            HOST.to_owned(),
            None,
            provider,
            Some(key),
        )
        .await
        .map_err(core)?;
        app.set_request_observer(Some(requests.observer()));
        let sdk = muon::App::new(&identity.app_version)
            .ok()
            .and_then(|app| proton_meet_core::infra::muon::meet_sdk_from_app(&app))
            .ok_or_else(|| Error::Core(format!("{} is not a client identity muon takes", identity.app_version)))?;
        Ok(Self { app, auth, sdk, requests, user_id: user_id.to_owned() })
    }

    /// The core, for what the glue does not wrap yet.
    pub fn app(&self) -> &App {
        &self.app
    }

    pub fn requests(&self) -> &Requests {
        &self.requests
    }

    /// Takes the fork `selector` names, made from the account's session for this core (one request, `GET
    /// auth/v4/sessions/forks/{selector}`), and runs the core on it. The fork must be for the same account.
    pub async fn take_fork(&self, selector: &str) -> Result<(), Error> {
        self.requests.ask("GET", &format!("auth/v4/sessions/forks/{selector}")).map_err(Error::Refused)?;
        let session = self.app.http_client().get_session();
        match session.auth().from_fork().with_selector(selector).await {
            WithSelectorFlow::Ok(..) => {}
            WithSelectorFlow::Failed { reason, .. } => return Err(Error::Fork(reason.to_string())),
        }
        match self.auth.get_auth_async().await.user_id() {
            Some(user_id) if user_id == self.user_id => {}
            Some(_) => return Err(Error::Fork("the fork is another account's".to_owned())),
            None => return Err(Error::Fork("the fork gave no session".to_owned())),
        }
        // The core's client rebuilt from the store the fork went into, as Proton's apps do after a sign-in.
        self.app.sync_auth_store(self.auth.clone()).await.map_err(core)
    }

    /// Ends the fork: `DELETE core/v4/auth?Child=1`, from the fork's own session, which ends it alone. Without
    /// `Child=1` Proton ends the account's session too, so nothing here sends it without (and the core's own
    /// `App::logout`, which does, is never called).
    /// The end is counted and never refused, even once the count has stopped: a fork left open is worse than one
    /// request more.
    pub async fn end_fork(&self) -> Result<(), Error> {
        self.requests.always("DELETE", "core/v4/auth?Child=1");
        let request = muon::http::DELETE!("/core/v4/auth").query(("Child", "1"));
        let session = self.app.http_client().get_session();
        let response = session.send_with_sdk(request, &self.sdk).await.map_err(|why| Error::Ending(why.to_string()))?;
        response.ok().map(drop).map_err(|why| Error::Ending(why.to_string()))
    }
}
