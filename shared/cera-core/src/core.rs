//! The core over Proton's SDK: one `MailContext` for the process, holding every account (ARCHITECTURE.md, "The core:
//! Proton's SDK, and what Cera adds"). Cera builds on `mail-common`, under the SDK's `mail-uniffi`, and wires the
//! session itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mail_common::{MailContext, MailUserContext, NewMailUserContextOptions};
use mail_api_session::session::EnvIdExt;
use mail_core_api::session::EnvId;
use mail_core_common::app_events::UserSessionDeletedEvent;
use mail_core_common::{Context, Origin};
use mail_event_service::EventStream;
use mail_core_common::datatypes::ApiConfig;
use mail_core_common::event_loop::EventPollMode;
use mail_core_api::services::proton::UserId;
use mail_core_common::os::KeyChain;
use mail_core_common::services::EventPollConfigService;
use mail_issue_reporter_service::NoopIssueReporter;
use mail_log_service::{Config as LogConfig, LogService};

use crate::identity;
use crate::keyring::{ForSdk, Keyring};
use crate::sign_in::{DeviceCode, Kept, SignIn, SignInError};
use crate::stores;

/// How far each account's attachment cache may grow, in bytes, before the SDK evicts: counted on the files kept
/// encrypted as Proton sent them (`third_party/patches/0017`), never a draft's or the outbox's.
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
    KeyRing(crate::keyring::KeyringError),
    #[error("Proton's SDK could not start: {0}")]
    Sdk(String),
    #[error("the account {0} has no session: it is signed out")]
    NotSignedIn(String),
    #[error("a store could not be made ready: {0}")]
    Store(stores::StoreError),
}

/// A kept account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Proton's user ID.
    pub user_id: String,
    /// The account's name or address, as Proton gave it at sign-in.
    pub name: String,
    pub display_name: Option<String>,
    /// The account's primary address, once Proton has given the user.
    pub address: Option<String>,
}

/// An account opened from its session.
pub struct OpenAccount {
    pub user_id: String,
    context: Arc<MailUserContext>,
    paths: Paths,
    senders: crate::senders::Senders,
    /// Pictures from Gravatar and Libravatar, the core's one for every account (`avatars`).
    pub(crate) avatars: Arc<crate::avatars::Avatars>,
    /// Website icons, the core's one for every account (`site_icons`).
    pub(crate) site_icons: Arc<crate::site_icons::SiteIcons>,
    /// Held while one of the account's settings at Proton changes (`settings::set_proton`): one at a time.
    settings_lock: tokio::sync::Mutex<()>,
    /// What the account's calendars are, kept a while (`calendar`), and one lock per calendar held while its ranges
    /// are fetched, so two windows reading the same weeks at once ask Proton once.
    calendar_list: crate::calendar::KeptList,
    range_locks: crate::calendar::RangeLocks,
    /// Held through each change to the account's events, the window's and a DAV client's alike (`calendar::editing`):
    /// one at a time, so a client's `If-Match` checked against the store cannot have the window's edit come between.
    edit_lock: tokio::sync::Mutex<()>,
    /// Each calendar's keys once unlocked, and each event once decrypted, for the account's life (`calendar`).
    calendar_unlocked: crate::calendar::Unlocked,
    /// The keys of the Proton Meet meetings made or opened, for renaming them with their events (`calendar::meet`).
    meetings: crate::calendar::Meetings,
    /// The changes that tell an event's people, waiting the account's Undo Send delay (`calendar::telling`).
    holds: crate::calendar::Holds,
    /// The account's booking pages, kept a few minutes (`booking`).
    bookings: crate::booking::Kept,
    /// What the account's plan offers beyond the SDK's user, as read once (`entitlements`).
    entitlements: crate::entitlements::Kept,
    /// Other people's busy times, each kept for the days it was asked for (`calendar::busy`).
    busy_times: crate::calendar::BusyKept,
    /// The account's content-search fill as this run holds it: paused or not (`content_search`).
    content: crate::content_search::Held,
    /// What Proton last said of this account that a window tells (`states`): never read from Proton.
    standing: crate::states::Standing,
    /// The account's filters at Proton, kept a few minutes (`filters`).
    filters: crate::filters::Kept,
    /// The account's auto-reply at Proton, as last read or written (`settings`).
    auto_reply: crate::settings::KeptAutoReply,
    /// Held while the person's Refresh asks Proton (`refresh`): a second press meanwhile asks nothing more.
    pub(crate) refreshing: tokio::sync::Mutex<()>,
    /// One lock per attachment while it is fetched, so one asked for twice at once is fetched once (`files`).
    file_locks: crate::files::FileLocks,
    /// The bodies' pictures from the web, kept for the run (`bodies`).
    kept_pictures: crate::bodies::KeptPictures,
    /// The read receipts this run has sent, until Proton's event marks each message (`read_receipt`).
    receipts_sent: crate::read_receipt::Sent,
    /// The tracker passes running, one a message (`privacy`).
    tracker_passes: std::sync::Arc<crate::privacy::Passes>,
    /// What each message opened was read as for the calendar (an invitation, an answer, nothing), kept for the run
    /// and read afresh when a conversation is opened (`invitations`).
    read_for_calendar: crate::invitations::Kept,
    /// What runs in the background for the account, which a Sign Out stops first (`work`).
    work: crate::work::Work,
    /// The main account whose contacts' copies this account leaves out of its reads, while it follows one open beside
    /// it (`contacts::area`).
    pub(crate) area: crate::contacts::area::Held,
}

impl OpenAccount {
    pub(crate) fn context(&self) -> &Arc<MailUserContext> {
        &self.context
    }

    /// A piece of Cera's own work for this account begun, counted until the [`crate::settle::Busy`] is dropped
    /// (`cera_core::settle`).
    pub(crate) fn busy(&self) -> crate::settle::Busy {
        self.background_work().busy()
    }

    /// The count of the core's background work, the SDK's and Cera's own (`cera_core::settle`).
    pub(crate) fn background_work(&self) -> &mail_core_common::background_work::BackgroundWork {
        self.context.core_context().background_work()
    }

    /// The account's session at Proton, for `cera-dev`'s commands on the lab's accounts alone (a calendar's removal
    /// behind Proton's password scope, which the app leaves to Proton's page). Only with the `lab` feature, which
    /// only `cera-dev` turns on.
    #[cfg(feature = "lab")]
    pub fn lab_session(&self) -> &mail_core_api::session::Session {
        self.context.session()
    }

    pub(crate) fn paths(&self) -> &Paths {
        &self.paths
    }

    pub(crate) fn file_locks(&self) -> &crate::files::FileLocks {
        &self.file_locks
    }

    pub(crate) fn kept_pictures(&self) -> &crate::bodies::KeptPictures {
        &self.kept_pictures
    }

    pub(crate) fn receipts_sent(&self) -> &crate::read_receipt::Sent {
        &self.receipts_sent
    }

    pub(crate) fn tracker_passes(&self) -> &std::sync::Arc<crate::privacy::Passes> {
        &self.tracker_passes
    }

    pub(crate) fn messages_read_for_calendar(&self) -> &crate::invitations::Kept {
        &self.read_for_calendar
    }

    /// The account's background work, run through [`crate::work::Work::run`] so that a Sign Out can stop it.
    pub fn work(&self) -> &crate::work::Work {
        &self.work
    }

    pub(crate) fn senders(&self) -> &crate::senders::Senders {
        &self.senders
    }

    pub(crate) fn settings_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.settings_lock
    }

    pub(crate) fn entitlements(&self) -> &crate::entitlements::Kept {
        &self.entitlements
    }

    pub(crate) fn busy_times(&self) -> &crate::calendar::BusyKept {
        &self.busy_times
    }

    pub(crate) fn calendar_list(&self) -> &crate::calendar::KeptList {
        &self.calendar_list
    }

    pub(crate) fn edit_lock(&self) -> &tokio::sync::Mutex<()> {
        &self.edit_lock
    }

    pub(crate) fn range_locks(&self) -> &crate::calendar::RangeLocks {
        &self.range_locks
    }

    /// What Proton last said of the account, for its notices (`states`).
    pub fn account_standing(&self) -> &crate::states::Standing {
        &self.standing
    }

    /// The account's notice now: offline as the SDK's network monitor says, else what [`Self::note`] was told. Asks
    /// Proton nothing, so a window may read it as often as it likes.
    pub fn notice(&self) -> Option<crate::states::Notice> {
        self.standing.notice(self.known_offline())
    }

    /// Tells the account of an error one of its requests came to, for its notices; whether a notice says it, so a
    /// window need not toast it too.
    pub fn note(&self, error: &crate::mail::MailError) -> bool {
        self.standing.note(error)
    }

    pub(crate) fn meetings(&self) -> &crate::calendar::Meetings {
        &self.meetings
    }

    pub(crate) fn bookings(&self) -> &crate::booking::Kept {
        &self.bookings
    }

    pub(crate) fn holds(&self) -> &crate::calendar::Holds {
        &self.holds
    }

    pub(crate) fn calendar_unlocked(&self) -> &crate::calendar::Unlocked {
        &self.calendar_unlocked
    }

    pub(crate) fn content_held(&self) -> &crate::content_search::Held {
        &self.content
    }

    pub(crate) fn kept_filters(&self) -> &crate::filters::Kept {
        &self.filters
    }

    pub(crate) fn kept_auto_reply(&self) -> &crate::settings::KeptAutoReply {
        &self.auto_reply
    }

    /// Signs the account out, as the person asks: its sessions end at Proton, its mail and caches leave the disk, and
    /// it leaves the list of accounts. (An account Proton signs out stays listed, for Sign In Again.)
    pub async fn sign_out(self) -> Result<(), crate::mail::MailError> {
        let Self { user_id, context, paths, .. } = self;
        context.sign_out().await.map_err(crate::mail::sdk)?;
        // Its stores close before their files go (`third_party/patches/0009`).
        drop(context);
        // The SDK removes the account's database as if it were a folder, so its WAL stays, and it leaves the core's
        // caches for the account (ARCHITECTURE.md, "Using the SDK").
        for folder in [paths.data.join("accounts"), paths.cache.join("core"), paths.cache.join("mail")] {
            remove_named(&folder, &user_id);
        }
        Ok(())
    }

    /// [`Self::sign_out`] for an account the windows hold through an `Arc`: waits, up to `wait`, for every other
    /// holder to let go (the windows are told first, and drop the account as they redraw), since the account's stores
    /// must close before its files go. When one holds on, nothing is signed out and the error says so; either way the
    /// caller's hold is gone, so the app opens the account again from its session when this fails.
    pub async fn sign_out_alone(account: Arc<Self>, wait: Duration) -> Result<(), crate::mail::MailError> {
        // The account's background work (the fills, which hold it for minutes) is stopped and waited for first, so what
        // is waited for below is the windows alone, which let go at once.
        account.work.stop_and_wait().await;
        let started = tokio::time::Instant::now();
        let mut account = account;
        loop {
            match Arc::try_unwrap(account) {
                Ok(alone) => return alone.sign_out().await,
                Err(_) if started.elapsed() >= wait => {
                    return Err(crate::mail::MailError::Sdk("the account is still in use by a window".to_owned()));
                }
                Err(shared) => account = shared,
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// The accounts signed out while Cera runs ([`Core::signed_out`]): the SDK's own stream of ended sessions, which it
/// publishes once it has stopped the account's work. Dropping it stops listening.
pub struct SignedOut(Option<EventStream<UserSessionDeletedEvent>>);

impl SignedOut {
    pub(crate) fn of(core: &Context) -> Self {
        let stream = core.session_observer_service().subscribe_to_session_deleted(core.event_service());
        if stream.is_none() {
            tracing::error!("the SDK does not tell ended sessions; a signed-out account shows only once Cera starts again");
        }
        Self(stream)
    }

    /// The next account signed out, by its user ID; never, once the core is gone.
    pub async fn next(&mut self) -> String {
        if let Some(stream) = &mut self.0
            && let Ok(ended) = stream.next().await
        {
            return ended.user_id.to_string();
        }
        self.0 = None;
        std::future::pending().await
    }

    /// Returns once the account `user_id` is signed out.
    pub(crate) async fn until(&mut self, user_id: &str) {
        while self.next().await != user_id {}
    }
}

/// The running core.
pub struct Core {
    mail: Arc<MailContext>,
    paths: Paths,
    /// Asked before every request of every account (`guard`, `third_party/patches/0015`).
    guard: Arc<crate::guard::Guard>,
    /// The pace of every account's content-search fill (`content_search`).
    content: Arc<crate::content_search::ContentPace>,
    /// Pictures from Gravatar and Libravatar, off until the person turns them on, one for every account (`avatars`).
    avatars: Arc<crate::avatars::Avatars>,
    /// Website icons, on until the person turns them off, one for every account (`site_icons`).
    site_icons: Arc<crate::site_icons::SiteIcons>,
    /// Every account opened on this core, held weakly: whose action queues `settle` waits on.
    opened: crate::settle::Opened,
}

impl Drop for Core {
    fn drop(&mut self) {
        clear_attachments(&self.paths.cache);
    }
}

/// Removes what in `folder` is named for the account `user_id` (its database and the files beside it, its caches).
fn remove_named(folder: &Path, user_id: &str) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with(user_id) {
            continue;
        }
        let path = entry.path();
        let removed = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        if let Err(error) = removed {
            tracing::warn!("signing out could not remove {}: {error}", path.display());
        }
    }
}

/// Removes the attachments the SDK decrypted to files for opening, each account's (`mail/{user ID}/attachments`,
/// `third_party/patches/0016`) and the shared folder older builds used (`mail/attachments`). What Proton sent is kept,
/// still encrypted, beside it (`mail/{user ID}/kept-attachments`, `third_party/patches/0017`) and stays: an opened file
/// is decrypted from it again, and an inline picture is decrypted into memory only.
fn clear_attachments(cache: &Path) {
    let mail = cache.join("mail");
    let mut folders = vec![mail.join("attachments")];
    for entry in std::fs::read_dir(&mail).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            folders.push(entry.path().join("attachments"));
        }
    }
    for attachments in folders {
        match std::fs::remove_dir_all(&attachments) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!("{}: {error}", attachments.display()),
        }
    }
}

/// The stores kept under `data`, by the folders `Core::open` keeps them in: the sessions' and each account's.
fn stores_in(data: &Path) -> Vec<PathBuf> {
    ["sessions", "accounts"]
        .into_iter()
        .flat_map(|folder| std::fs::read_dir(data.join(folder)).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "db"))
        .collect()
}

/// Whether anything is kept under the session key: then a key missing or unreadable is never replaced by a new one,
/// which would make every store unreadable.
fn stores_kept(paths: &Paths) -> bool {
    !stores_in(&paths.data).is_empty()
}

/// How many accounts are kept on this computer, by their stores, read with no key: for a window that cannot open
/// the core to say "Remove Account" or "Remove Accounts".
#[must_use]
pub fn accounts_kept(paths: &Paths) -> usize {
    std::fs::read_dir(paths.data.join("accounts"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "db"))
        .count()
}

/// The way out of a keyring that will not give the key (DESIGN.md, "Keyring trouble at the start"): forgets every
/// account kept on this computer, with the core closed and asking no keyring and nothing of Proton. The sessions'
/// store, each account's store and their caches are removed; the logs stay. The key itself is left in the keyring,
/// which may not answer: with nothing kept under it, the next start uses it if it can be read and makes a new one in
/// its place if not. One key encrypts every account's store, so without it no account opens, and every one is removed:
/// each signs in again. At Proton nothing changes; their sessions stay until they end there.
pub fn remove_kept_accounts(paths: &Paths) -> Result<(), CoreError> {
    for folder in [paths.data.join("sessions"), paths.data.join("accounts"), paths.cache.join("core"), paths.cache.join("mail")] {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(CoreError::Folder(folder, error)),
        };
        for entry in entries {
            let path = entry.map_err(|error| CoreError::Folder(folder.clone(), error))?.path();
            let removed = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            removed.map_err(|error| CoreError::Folder(path.clone(), error))?;
        }
    }
    tracing::warn!("every account kept on this computer was removed: the keyring would not give their key");
    Ok(())
}

impl Core {
    /// Opens the core on the folders given, with the platform's keyring, on the tokio runtime it runs on.
    pub async fn open(paths: &Paths, keyring: Arc<dyn Keyring>, server: Server) -> Result<Self, CoreError> {
        crate::stores::ready();
        // Every call with its deadline: a keyring that does not answer is said so, never waited on for ever.
        let key_chain = Arc::new(ForSdk::new(crate::keyring::timed(keyring)));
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
        // The log names accounts and sessions: for the person alone, as the rest of their data is.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let logs = &folders[4];
            std::fs::set_permissions(logs, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| CoreError::Folder(logs.clone(), error))?;
        }
        let logs = || LogConfig::builder().name("cera".to_owned()).directory(folders[4].clone()).build();
        install_log(&LogService::new(logs()));
        // Before the first store, and after the log, which says a raised limit.
        crate::stores::allow_open_files();
        // The one app-wide key the SDK encrypts every account's tokens and key passphrase with; the only item Cera
        // keeps in the keyring (ARCHITECTURE.md, "Signing in").
        let session_key = key_chain.session_key(stores_kept(paths)).map_err(CoreError::KeyRing)?;
        let key_chain: Arc<dyn KeyChain> = key_chain;
        // Every store is encrypted with a key derived from it (`third_party/patches/0008`); the SDK opens them so.
        let stash_key = session_key.stash_key();
        for folder in &folders[..2] {
            for (store, prepared) in stores::prepare(folder, &stash_key).map_err(CoreError::Store)? {
                if prepared != stores::Prepared::Kept {
                    tracing::warn!("{}: {prepared:?}", store.display());
                }
            }
        }
        // Opened attachments are decrypted files: kept only while Cera runs (their encrypted copies stay).
        clear_attachments(&paths.cache);
        let env_id = match server {
            Server::Proton => EnvId::new_prod(),
            Server::Custom(address) => {
                EnvId::new_custom_url(&address).map_err(|error| CoreError::Sdk(format!("{address}: {error}")))?
            }
        };
        // Written out: the SDK's `ApiConfig::default` exists only for its tests.
        let api_config =
            ApiConfig { app_details: identity::app_details(), user_agent: None, env_id, proxy: None, resolver: None };
        let guard = Arc::new(crate::guard::Guard::new(crate::guard::LIMITS));
        // Every account's content-search fill asks this one pace; the SDK takes the provider for every account, and
        // each account's own switch decides whether it indexes (`content_search`).
        let content = Arc::new(crate::content_search::ContentPace::new(Arc::clone(&guard)));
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
            LogService::new(logs()),
            EventPollMode::Automatic(EVENT_INTERVAL),
            Default::default(),
            Arc::new(NoopIssueReporter),
            Some(content.provider()),
        )
        .await
        .map_err(|error| CoreError::Sdk(error.to_string()))?;
        // Before any account opens, so every account's session asks it (ARCHITECTURE.md, "The request guard").
        mail.core_context().set_request_guard(Arc::clone(&guard) as Arc<dyn mail_api_session::session::RequestGuard>);
        let avatars = Arc::new(crate::avatars::Avatars::new(&paths.cache));
        let site_icons = Arc::new(crate::site_icons::SiteIcons::new(&paths.cache));
        Ok(Self { mail, paths: paths.clone(), guard, content, avatars, site_icons, opened: Default::default() })
    }

    /// Starts signing in through the default browser: asks Proton for a fork, and gives the code to show and the
    /// page to open ([`SignIn`]).
    pub async fn begin_sign_in(&self) -> Result<SignIn, SignInError> {
        let before = Kept::now(&self.mail).await?;
        let mut flow = self.mail.new_login_flow().await.map_err(|error| SignInError::Flow(error.to_string()))?;
        let code = flow.generate_sign_in_qr_code(true).await.map_err(SignInError::from_login)?;
        let code = DeviceCode::parse(&code)?;
        Ok(SignIn::new(flow, code, Arc::clone(&self.mail), before))
    }

    /// How often every account's event loop asks Proton for changes: [`EVENT_INTERVAL`] while a window is in use,
    /// longer behind (PRINCIPLES.md, 12). Running loops follow at once, polling next one interval from now
    /// (`third_party/patches/0004`).
    pub fn set_poll_interval(&self, every: Duration) {
        self.poll_config().set_automatic_interval(every);
    }

    pub fn poll_interval(&self) -> Option<Duration> {
        self.poll_config().automatic_interval()
    }

    /// The accounts whose session ends while Cera runs, by their user IDs, as each ends: Proton signed it out (from
    /// another device, a password change), or Cera did ([`OpenAccount::sign_out`]). Signing in again to an account
    /// replaces its session and is not here (`third_party/patches/0007`). The SDK has stopped the account's work and
    /// taken its mail off the disk by then, as Proton's own apps do; the account stays listed, for Sign In Again.
    ///
    /// A window drops its [`OpenAccount`] for one and shows that it must sign in again (ROADMAP.md, M2). Each call
    /// gives its own stream.
    pub fn signed_out(&self) -> SignedOut {
        SignedOut::of(self.mail.core_context())
    }

    pub(crate) fn mail(&self) -> &Arc<MailContext> {
        &self.mail
    }

    /// The request guard every account's requests pass (ARCHITECTURE.md, "The request guard"): its stops, as they are
    /// made, for a window to show once each ([`crate::guard::Guard::stops`]), and the counts each account reached.
    pub fn guard(&self) -> &Arc<crate::guard::Guard> {
        &self.guard
    }

    /// The pace every account's content-search fill keeps: the platform says whether a window is in use and what else
    /// holds the fills back (a metered connection, Power Saver).
    pub fn content_pace(&self) -> &Arc<crate::content_search::ContentPace> {
        &self.content
    }

    /// Pictures from Gravatar and Libravatar (`avatars`): the platform turns them on or off as Preferences says, and
    /// starts each account's fill ([`OpenAccount::fill_sender_avatars`]).
    pub fn avatars(&self) -> &Arc<crate::avatars::Avatars> {
        &self.avatars
    }

    /// Website icons (`site_icons`): the platform turns them on or off as Preferences says, and starts each account's
    /// fill ([`OpenAccount::fill_website_icons`]).
    pub fn site_icons(&self) -> &Arc<crate::site_icons::SiteIcons> {
        &self.site_icons
    }

    pub(crate) fn opened(&self) -> &crate::settle::Opened {
        &self.opened
    }

    pub(crate) fn poll_config(&self) -> &EventPollConfigService {
        self.mail.core_context().get_service::<EventPollConfigService>()
    }

    /// The accounts kept, by their Proton user ID.
    pub async fn account_ids(&self) -> Result<Vec<String>, CoreError> {
        Ok(self.accounts().await?.into_iter().map(|account| account.user_id).collect())
    }

    /// The sessions kept for an account, by their Proton session IDs: one while all is well, since
    /// [`Self::open_account`] opens the first.
    pub async fn session_ids(&self, user_id: &str) -> Result<Vec<String>, CoreError> {
        let sessions = self
            .mail
            .get_account_sessions(UserId::from(user_id.to_owned()))
            .await
            .map_err(|error| CoreError::Sdk(error.to_string()))?;
        Ok(sessions.into_iter().map(|session| session.remote_id.to_string()).collect())
    }

    /// The accounts kept, signed in or not.
    pub async fn accounts(&self) -> Result<Vec<Account>, CoreError> {
        let accounts = self.mail.get_accounts().await.map_err(|error| CoreError::Sdk(error.to_string()))?;
        Ok(accounts
            .into_iter()
            .map(|account| Account {
                user_id: account.remote_id.to_string(),
                name: account.name_or_addr,
                display_name: account.display_name,
                address: account.primary_addr,
            })
            .collect())
    }

    /// Takes an account that Proton signed out off this computer (a kept account with no session, which cannot be
    /// signed out the usual way): its record, its files and its caches. Nothing is asked of Proton, which has ended
    /// the session. An account with a session is refused: [`OpenAccount::sign_out`] ends it at Proton first.
    pub async fn forget_account(&self, user_id: &str) -> Result<(), CoreError> {
        if !self.session_ids(user_id).await?.is_empty() {
            return Err(CoreError::Sdk(format!("the account {user_id} is signed in: sign it out instead")));
        }
        self.mail.delete_account(UserId::from(user_id.to_owned())).await.map_err(|error| CoreError::Sdk(error.to_string()))?;
        for folder in [self.paths.data.join("accounts"), self.paths.cache.join("core"), self.paths.cache.join("mail")] {
            remove_named(&folder, user_id);
        }
        Ok(())
    }

    /// Opens a kept account from its session: the SDK's `MailUserContext`, started as the SDK starts an account
    /// (its keys unlocked with the kept passphrase, the user, addresses and labels, its event loop). `just_signed_in`
    /// fetches the user again, as after a sign-in.
    pub async fn open_account(&self, user_id: &str, just_signed_in: bool) -> Result<OpenAccount, CoreError> {
        let sdk = |error: mail_common::MailContextError| CoreError::Sdk(error.to_string());
        let sessions = self.mail.get_account_sessions(UserId::from(user_id.to_owned())).await.map_err(sdk)?;
        let session = sessions.into_iter().next().ok_or_else(|| CoreError::NotSignedIn(user_id.to_owned()))?;
        let options =
            if just_signed_in { NewMailUserContextOptions::login() } else { NewMailUserContextOptions::default() };
        let context = self.mail.user_context_from_session(&session, options).await.map_err(sdk)?;
        self.opened.add(&context);
        let account = OpenAccount {
            user_id: user_id.to_owned(),
            context,
            paths: self.paths.clone(),
            senders: Default::default(),
            avatars: Arc::clone(&self.avatars),
            site_icons: Arc::clone(&self.site_icons),
            settings_lock: tokio::sync::Mutex::new(()),
            calendar_list: Default::default(),
            range_locks: Default::default(),
            edit_lock: Default::default(),
            calendar_unlocked: Default::default(),
            meetings: Default::default(),
            holds: Default::default(),
            bookings: Default::default(),
            entitlements: Default::default(),
            busy_times: Default::default(),
            content: Default::default(),
            standing: Default::default(),
            filters: Default::default(),
            auto_reply: Default::default(),
            refreshing: Default::default(),
            file_locks: Default::default(),
            kept_pictures: Default::default(),
            receipts_sent: Default::default(),
            tracker_passes: Default::default(),
            read_for_calendar: Default::default(),
            work: Default::default(),
            area: Default::default(),
        };
        // Content search is on for every account by default, given once (`content_search`); the store alone.
        if let Err(error) = account.content_search_by_default().await {
            tracing::warn!(%error, "content search could not be turned on by default");
        }
        Ok(account)
    }
}

/// What the SDK's log keeps by default: its own crates' info, and `muon`'s warnings (its every request otherwise).
/// `CERA_LOG` replaces it, in `tracing`'s filter syntax (`CERA_LOG=debug`).
const LOG_FILTER: &str = "info,mail_muon=warn";

/// Installs Cera's log under `paths` before the core opens, as [`Core::open`] does: for a process that may not open
/// one (the Mac's core process, held or meeting the keyring's trouble), so what it did is in the log too. The folder
/// is the person's alone; where it cannot be made, nothing is logged until the core opens.
pub fn start_log(paths: &Paths) {
    let logs = paths.cache.join("logs");
    if std::fs::create_dir_all(&logs).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o700)).is_err() {
            return;
        }
    }
    install_log(&LogService::new(LogConfig::builder().name("cera".to_owned()).directory(logs).build()));
}

/// Installs the SDK's log file, under the cache's `logs` folder, as the process's log. The SDK only writes where a
/// subscriber is installed, which its `mail-uniffi` does and Cera, building under it, did not: the folder stayed empty
/// and the reason for a refused sign-in was lost (ARCHITECTURE.md, "Using the SDK"). A process that has installed one
/// already (a test, the platform's own) keeps it.
fn install_log(logs: &LogService) {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    use tracing_subscriber::{EnvFilter, Layer as _};

    let filter = std::env::var("CERA_LOG").unwrap_or_else(|_| LOG_FILTER.to_owned());
    let filter = EnvFilter::try_new(&filter).unwrap_or_else(|_| EnvFilter::new(LOG_FILTER));
    let layer = match logs.create_layer() {
        Ok(layer) => layer.with_ansi(false).with_filter(filter),
        Err(error) => {
            eprintln!("cera: the log file could not be opened: {error}");
            return;
        }
    };
    if tracing_subscriber::registry().with(layer).try_init().is_ok() {
        tracing::info!(path = ?logs.default_log_path(), version = crate::product::VERSION, "Cera's log");
    }
}
