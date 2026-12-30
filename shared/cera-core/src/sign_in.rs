//! Signing in through the default browser: Proton's desktop fork (ARCHITECTURE.md, "Signing in").
//!
//! The SDK's "sign in from another device" flow asks Proton for a fork and gives a device code,
//! `0:<user code>:<key in base64>:<client id>`. This module checks that code as Proton's sign-in page will, and makes
//! the page's address from it. The rules follow WebClients: `packages/account/signInWithAnotherDevice/qrCodePayload.ts`
//! (the code), `packages/shared/lib/authentication/fork/clientID.ts` (the client ID) and
//! `applications/account/src/app/public-app/fork/handleDesktopFork.ts` (the address).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use mail_account_api::login::{LoginError, LoginFlow};
use mail_api_shared::ApiServiceError;
use mail_common::MailContext;
use mail_core_api::services::proton::UserId;
use mail_core_common::db::account::CoreSession;
use mail_stash::orm::Model as _;
use regex::Regex;
use tokio::sync::Notify;
use url::{Url, form_urlencoded};

/// Proton's page for signing a desktop app in from the browser.
pub const SIGN_IN_PAGE: &str = "https://account.proton.me/desktop/login";

/// The fork payload's version Cera asks for: AES-GCM with a 12-byte IV and the associated data "fork", which the
/// SDK decrypts with Cera's patch 0003.
pub const FORK_PAYLOAD_VERSION: u8 = 3;

/// The product Cera signs in to; one session serves Mail, Calendar and Contacts, as in Proton's own desktop app.
pub const SIGN_IN_APP: &str = "mail";

/// The only device code version Proton's page knows.
const DEVICE_CODE_VERSION: &str = "0";

/// A fork's user code from the API: five random bytes in Crockford base32, eight characters, uppercase, no I, L, O
/// or U. Proton's page refuses anything else.
static USER_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[0-9A-HJKMNP-TV-Z]{8}$").expect("a valid pattern"));

/// The API's `platform-product(-section)` client ID, as Proton's page checks it.
static CLIENT_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "^(web|ios|android|apple_tv|android_tv|vega_tv|linux|windows|macos|browser|cli|external)-[a-z]+(-[a-z0-9_]{1,100})?$",
    )
    .expect("a valid pattern")
});

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SignInError {
    #[error("the device code has {0} parts, not 4")]
    DeviceCodeParts(usize),
    #[error("the device code's version is {0:?}, not 0")]
    DeviceCodeVersion(String),
    #[error("the user code {0:?} is not one Proton makes")]
    UserCode(String),
    #[error("the device code carries no key, so Proton could not hand over the key passphrase")]
    NoKey,
    #[error("the client ID {0:?} is not one Proton's sign-in page accepts for Mail")]
    ClientId(String),
    #[error("Proton refused this version of Cera ({code}): {message}")]
    ClientRefused { code: u32, message: String },
    #[error("Proton could not be reached: {0}")]
    Offline(String),
    #[error("signing in failed: {0}")]
    Flow(String),
    #[error("the account {0} is signed in already")]
    AlreadySignedIn(String),
    #[error("nobody signed in on Proton's page in time")]
    TimedOut,
    #[error("the sign-in was cancelled")]
    Cancelled,
}

impl SignInError {
    /// What the window says of a sign-in that failed, in the person's words, the same on GNOME and the Mac.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::Offline(_) => "Proton could not be reached. Check the connection and try again.".to_owned(),
            Self::TimedOut => "The sign-in took too long. Try again.".to_owned(),
            other => format!("Signing in failed: {other}"),
        }
    }

    /// Whether a new code is worth a try at once: the wait ran out, or Proton could not be reached.
    #[must_use]
    pub const fn worth_again(&self) -> bool {
        matches!(self, Self::Offline(_) | Self::TimedOut)
    }
}

/// Proton's codes for a client it will not serve: an app version it does not know (5002) or no longer supports
/// (5003), a product it does not know (2064). The window asks the person to update Cera.
pub(crate) const CLIENT_REFUSED: [u32; 3] = [5002, 5003, 2064];

impl SignInError {
    /// What a failed step of the SDK's login flow means for the person (`third_party/patches/0006` passes the fork's
    /// failure on, which the SDK reported only as an invalid state).
    pub(crate) fn from_login(error: LoginError) -> Self {
        match error {
            LoginError::FlowLogin(error) => Self::from_api(&error),
            other => Self::Flow(other.to_string()),
        }
    }

    fn from_api(error: &ApiServiceError) -> Self {
        if error.is_network_failure() {
            return Self::Offline(error.to_string());
        }
        match error.to_proton_error() {
            Some(info) if CLIENT_REFUSED.contains(&info.code) => {
                Self::ClientRefused { code: info.code, message: info.error.unwrap_or_default() }
            }
            _ => Self::Flow(error.to_string()),
        }
    }
}

/// How often Cera asks whether the person has signed in on Proton's page, as Proton's own desktop apps do.
pub const POLL_INTERVAL: Duration = Duration::from_secs(3);

/// How long a sign-in waits for the person: Proton keeps a fork for 9 minutes and renews it up to 27.
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(27 * 60);

/// How long a window's sign-in waits before it says "The sign-in request ended." (DESIGN.md, "Sign-in and accounts"):
/// the nine minutes Proton keeps a fork. Cera does not renew it, so the page the person has open stops working at
/// the same time, and a new code is one button away.
pub const SIGN_IN_ENDS: Duration = Duration::from_secs(9 * 60);

/// A sign-in under way: the code to show, the page to open, and the wait for the person to sign in there. Dropping it
/// stops the wait.
pub struct SignIn {
    flow: LoginFlow,
    code: DeviceCode,
    mail: Arc<MailContext>,
    /// What was kept before this sign-in pulled its fork, so a failed one can put it back.
    before: Kept,
}

/// The accounts and sessions kept at one moment: the accounts by their Proton user IDs, and each account's session.
#[derive(Debug, Default, Clone)]
pub(crate) struct Kept {
    accounts: HashSet<String>,
    sessions: HashMap<String, CoreSession>,
}

impl Kept {
    pub(crate) async fn now(mail: &MailContext) -> Result<Self, SignInError> {
        let accounts = mail.get_accounts().await.map_err(|error| SignInError::Flow(error.to_string()))?;
        let sessions = mail.get_sessions().await.map_err(|error| SignInError::Flow(error.to_string()))?;
        Ok(Self {
            accounts: accounts.into_iter().map(|account| account.remote_id.to_string()).collect(),
            sessions: sessions.into_iter().map(|session| (session.account_id.to_string(), session)).collect(),
        })
    }
}

/// A signed-in account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    /// The account's Proton user ID.
    pub user_id: String,
}

impl SignIn {
    pub(crate) fn new(flow: LoginFlow, code: DeviceCode, mail: Arc<MailContext>, before: Kept) -> Self {
        Self { flow, code, mail, before }
    }

    /// The code the person matches on Proton's page.
    pub fn user_code(&self) -> &str {
        &self.code.user_code
    }

    /// The page to open in the default browser.
    pub fn url(&self) -> Url {
        self.code.sign_in_url()
    }

    /// Waits for the person to sign in on Proton's page, asking every `every`, for `timeout` at most. When they have,
    /// the SDK has pulled the fork once, decrypted the key passphrase with this sign-in's key, checked that it
    /// unlocks the account's keys, and kept the account and its session, encrypted with the keyring's key.
    ///
    /// A sign-in that fails after the fork was pulled (a payload that does not decrypt, a passphrase that does not
    /// unlock the keys) leaves what was there before: the SDK keeps the forked session as it pulls it, so a new
    /// account is removed, a kept account signed out stays signed out, and a kept account signed in gets its own
    /// session back. Each forked session is ended at Proton.
    ///
    /// Signing in to an account that is signed in already gives [`SignInError::AlreadySignedIn`], and the account
    /// keeps the session it had: the window shows that account instead.
    pub async fn wait(self, every: Duration, timeout: Duration) -> Result<SignedIn, SignInError> {
        self.wait_unless_cancelled(every, timeout, &Notify::new()).await
    }

    /// [`Self::wait`], ended at once with [`SignInError::Cancelled`] when `cancel` is notified (a Cancel button): the
    /// asking stops within the moment, and what a sign-in that had begun left is removed as for any failed one.
    pub async fn wait_unless_cancelled(mut self, every: Duration, timeout: Duration, cancel: &Notify) -> Result<SignedIn, SignInError> {
        match self.poll(every, timeout, cancel).await {
            Ok(signed_in) if self.before.sessions.contains_key(&signed_in.user_id) => {
                self.put_back(&signed_in.user_id).await;
                Err(SignInError::AlreadySignedIn(signed_in.user_id))
            }
            Ok(signed_in) => Ok(signed_in),
            Err(error) => {
                self.remove_what_was_left().await;
                Err(error)
            }
        }
    }

    async fn poll(&mut self, every: Duration, timeout: Duration, cancel: &Notify) -> Result<SignedIn, SignInError> {
        let started = tokio::time::Instant::now();
        loop {
            // The SDK replaces an account's session as it pulls the fork, so what it replaced is read just before;
            // a session read at the start of a long wait could have renewed its tokens since.
            if let Ok(kept) = Kept::now(&self.mail).await {
                self.before = kept;
            }
            self.flow
                .check_host_device_confirmation()
                .await
                .map_err(|error| SignInError::Flow(error.to_string()))?;
            if self.flow.is_logged_in() {
                let user_id = self.flow.user_id().map_err(|error| SignInError::Flow(error.to_string()))?;
                return Ok(SignedIn { user_id: user_id.to_string() });
            }
            if !self.flow.is_awaiting_host_device_confirmation() {
                return Err(SignInError::Flow("the sign-in left its wait without signing in".to_owned()));
            }
            if started.elapsed() + every > timeout {
                return Err(SignInError::TimedOut);
            }
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                () = cancel.notified() => return Err(SignInError::Cancelled),
            }
        }
    }

    /// Removes what this sign-in made, ending each forked session at Proton too, so none is left open there that Cera
    /// no longer knows.
    async fn remove_what_was_left(&self) {
        let Ok(accounts) = self.mail.get_accounts().await else { return };
        for account in accounts {
            let user_id = account.remote_id.to_string();
            if !self.before.accounts.contains(&user_id) {
                let _ = self.mail.delete_account(UserId::from(user_id)).await;
            } else if self.before.sessions.contains_key(&user_id) {
                self.put_back(&user_id).await;
            } else {
                self.end_new_session(&user_id).await;
            }
        }
    }

    /// Gives a signed-in account back the session the fork replaced (ARCHITECTURE.md, "Using the SDK"), and ends the
    /// forked one at Proton. The kept session goes back first, so the account never stands without one, which the SDK
    /// would take for a sign-out and clear its data.
    async fn put_back(&self, user_id: &str) {
        let Some(mut kept) = self.before.sessions.get(user_id).cloned() else { return };
        let Some(forked) = self.session(user_id).await.filter(|session| session.remote_id != kept.remote_id) else {
            return;
        };
        let core = self.mail.core_context();
        // The forked session's client is made while its tokens are still kept, to end it after.
        let api = core.new_api_session(Some(&forked)).await;
        let restored = core.account_stash().connection().write_tx(async |tx| kept.save(tx).await).await;
        if restored.is_err() {
            return;
        }
        if let Ok(api) = api {
            let _ = api.logout().await;
        }
    }

    /// Ends the session a kept account that was signed out got from the fork: it is signed out again.
    async fn end_new_session(&self, user_id: &str) {
        let Some(session) = self.session(user_id).await else { return };
        // `logout` asks Proton to end the session and then deletes it here, even when Proton could not be asked.
        if let Ok(api) = self.mail.core_context().new_api_session(Some(&session)).await {
            let _ = api.logout().await;
        }
    }

    async fn session(&self, user_id: &str) -> Option<CoreSession> {
        let sessions = self.mail.get_account_sessions(UserId::from(user_id.to_owned())).await.ok()?;
        sessions.into_iter().next()
    }
}

/// The device code the SDK's flow made, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCode {
    /// The code the person sees in Cera and on Proton's page, to match them.
    pub user_code: String,
    /// The fork's key, in standard base64. It never leaves the device except in the page address's fragment, which
    /// the browser does not send to a server.
    key_base64: String,
    pub client_id: String,
}

impl DeviceCode {
    /// Checks the SDK's device code as Proton's page will, so a code the page would refuse fails here, before the
    /// browser opens.
    pub fn parse(code: &str) -> Result<Self, SignInError> {
        let parts: Vec<&str> = code.split(':').collect();
        let [version, user_code, key_base64, client_id] = parts[..] else {
            return Err(SignInError::DeviceCodeParts(parts.len()));
        };
        if version != DEVICE_CODE_VERSION {
            return Err(SignInError::DeviceCodeVersion(version.to_owned()));
        }
        if !USER_CODE.is_match(user_code) {
            return Err(SignInError::UserCode(user_code.to_owned()));
        }
        if key_base64.is_empty() {
            return Err(SignInError::NoKey);
        }
        if !is_mail_client_id(client_id) {
            return Err(SignInError::ClientId(client_id.to_owned()));
        }
        Ok(Self {
            user_code: user_code.to_owned(),
            key_base64: key_base64.to_owned(),
            client_id: client_id.to_owned(),
        })
    }

    /// The device code again, as the page reads it.
    fn payload(&self) -> String {
        format!(
            "{DEVICE_CODE_VERSION}:{}:{}:{}",
            self.user_code, self.key_base64, self.client_id
        )
    }

    /// The address of Proton's sign-in page for this code, to open in the default browser:
    /// `…/desktop/login?app=mail&pv=3#payload=<the code>`.
    ///
    /// The page reads the fragment with `URLSearchParams`, which decodes it as a form: `+` would come back as a
    /// space and break the key's base64, so the code is form-encoded.
    pub fn sign_in_url(&self) -> Url {
        let mut url = Url::parse(SIGN_IN_PAGE).expect("a valid address");
        url.query_pairs_mut()
            .append_pair("app", SIGN_IN_APP)
            .append_pair("pv", &FORK_PAYLOAD_VERSION.to_string());
        let fragment = form_urlencoded::Serializer::new(String::new())
            .append_pair("payload", &self.payload())
            .finish();
        url.set_fragment(Some(&fragment));
        url
    }
}

/// Whether Proton's sign-in page would accept `client_id` for a fork to Mail: the API's client ID pattern, and Mail's
/// product or a section of it (`linux-mail-cera`), on any platform but a browser extension's.
pub fn is_mail_client_id(client_id: &str) -> bool {
    if !CLIENT_ID.is_match(client_id) {
        return false;
    }
    let Some((platform, product)) = client_id.split_once('-') else {
        return false;
    };
    // A section of Mail that is another app's own product (Proton's apps list) would also be refused; none of those
    // begin with "mail-".
    platform != "browser" && (product == "mail" || product.starts_with("mail-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key whose base64 has `+`, `/` and `=`, the characters a careless encoding breaks.
    const KEY: &str = "+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8=";
    const CODE: &str = "0:7XK2M9QD:+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8A+/8=:external-mail-cera";

    fn fragment_payload(url: &Url) -> String {
        let fragment = url.fragment().expect("a fragment");
        form_urlencoded::parse(fragment.as_bytes())
            .find(|(name, _)| name == "payload")
            .map(|(_, value)| value.into_owned())
            .expect("a payload")
    }

    #[test]
    fn parses_the_sdks_device_code() {
        let code = DeviceCode::parse(CODE).unwrap();
        assert_eq!(code.user_code, "7XK2M9QD");
        assert_eq!(code.client_id, "external-mail-cera");
        assert_eq!(code.payload(), CODE);
    }

    #[test]
    fn the_address_carries_the_code_unharmed() {
        let url = DeviceCode::parse(CODE).unwrap().sign_in_url();
        assert_eq!(url.origin().ascii_serialization(), "https://account.proton.me");
        assert_eq!(url.path(), "/desktop/login");
        let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(query, [("app".into(), "mail".into()), ("pv".into(), "3".into())]);
        assert_eq!(fragment_payload(&url), CODE);
        assert!(!url.fragment().unwrap().contains('+'), "a + would read as a space");
        assert!(url.fragment().unwrap().contains(&KEY.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D")));
    }

    #[test]
    fn the_key_stays_out_of_what_the_browser_sends() {
        let url = DeviceCode::parse(CODE).unwrap().sign_in_url();
        assert!(!url.query().unwrap().contains("8A"));
        assert!(!url.path().contains("8A"));
    }

    #[test]
    fn refuses_what_protons_page_refuses() {
        let refused = [
            ("7XK2M9QD:key:external-mail", SignInError::DeviceCodeParts(3)),
            ("1:7XK2M9QD:key:external-mail", SignInError::DeviceCodeVersion("1".into())),
            ("0:7xk2m9qd:key:external-mail", SignInError::UserCode("7xk2m9qd".into())),
            ("0:7XK2M9QI:key:external-mail", SignInError::UserCode("7XK2M9QI".into())),
            ("0:7XK2M9Q:key:external-mail", SignInError::UserCode("7XK2M9Q".into())),
            ("0:7XK2M9QD::external-mail", SignInError::NoKey),
            ("0:7XK2M9QD:key:", SignInError::ClientId(String::new())),
            ("0:7XK2M9QD:key:external-drive", SignInError::ClientId("external-drive".into())),
        ];
        for (code, error) in refused {
            assert_eq!(DeviceCode::parse(code), Err(error), "{code}");
        }
    }

    #[test]
    fn client_ids_for_mail() {
        for accepted in ["external-mail", "external-mail-cera", "linux-mail", "macos-mail", "cli-mail-x_1"] {
            assert!(is_mail_client_id(accepted), "{accepted}");
        }
        for refused in [
            "external-drive",
            "browser-mail",
            "mail",
            "external-Mail",
            "external-mail-",
            "external-mailbox",
            "desktop-mail",
        ] {
            assert!(!is_mail_client_id(refused), "{refused}");
        }
    }
}
