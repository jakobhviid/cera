//! The bridge the Mac's core process calls from Swift (docs/design/mac-process-model.md, 2 and 5): Cera's core process
//! (`cera_core::remote::Process`) with what only the Mac knows given as foreign traits, the Keychain ([`Keychain`]),
//! and the clock's words, the check of each app's code, whether the background is held back and the end
//! ([`Platform`]), and the notifications, which Swift posts under the core's bundle as it is told ([`Notifications`]),
//! every word and target the core's. The core process runs on the bridge's own runtime; Swift starts it, asks Quit
//! Cera of it, hands it a notification's click or button ([`CoreProcess::answer`]), and is told when it has ended, to
//! end the app.
//!
//! Opening a URL is not here: Proton's sign-in page is opened by the app that asked, from the front (the wire's
//! `SignInPage`), so the core never opens one. Open at Login is Swift's (`SMAppService.mainApp`), the core's own
//! bundle.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cera_core::core::{Paths, Server};
use cera_core::keyring::{ExposeSecret as _, Keyring, KeyringError, Secret, Timed};
use cera_core::keyring_page::Keeper;
use cera_core::remote::lock::{Lock, LockError};
use cera_core::remote::agents::Socket as AgentsSocket;
use cera_core::preferences::Preferences;
use cera_core::remote::{Asked, Conditions, Identity, LoginItem, Opening, Pacing, PeerCheck, Process, SOCKET, Standing};
use cera_core::settings_page::LoginState;
use tokio::sync::{Notify, mpsc};

mod menu_bar;

pub use menu_bar::{Chosen, MenuBadge, MenuBarListener, MenuBarView, MenuMark, MenuRow};

uniffi::setup_scaffolding!();

/// How long Quit Cera waits for the apps to go before the core quits all the same.
pub const QUIT_PATIENCE: Duration = Duration::from_secs(10);

/// Where the core process keeps its files: its own container's data and cache, and the App Group's container, where
/// the apps find its socket.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Folders {
    pub data: String,
    pub cache: String,
    pub group: String,
}

/// Why the Keychain refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum KeychainError {
    /// Locked: the data-protection Keychain before this Mac is unlocked once after it starts.
    #[error("the Keychain is locked")]
    Locked,
    /// Anything else, in Security's words.
    #[error("{said}")]
    Failed { said: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for KeychainError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { said: error.reason }
    }
}

/// The core's items in the Mac's data-protection Keychain, in the core's own access group, this device only, after
/// the first unlock (Swift's `CoreKeychain`). Called on a thread that may wait.
#[uniffi::export(with_foreign)]
pub trait Keychain: Send + Sync {
    /// The item `name`, if it is kept.
    fn load(&self, name: String) -> Result<Option<String>, KeychainError>;
    /// Keeps `secret` as `name`, replacing one kept before.
    fn store(&self, name: String, secret: String) -> Result<(), KeychainError>;
    /// Forgets `name`; one not kept is not an error.
    fn delete(&self, name: String) -> Result<(), KeychainError>;
}

/// What only the Mac knows, for the core process. Called on the bridge's threads, never the main thread.
#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    /// A time of day in the person's clock ("14:05", "2:05 PM"), the Unix second given.
    fn time_words(&self, unix: i64) -> String;
    /// The check of the app at the socket `fd`'s other end (mac-process-model.md, 3, "Who may connect"): its
    /// identifier when it is one of Cera's apps of this build's team, why not when it is not.
    fn check_peer(&self, fd: i32) -> PeerAnswer;
    /// The check of the process at the AI agents' socket `fd`'s other end: the stdio tool, which is the core's own
    /// binary run with `--mcp` (its identifier when it is, why not when it is not).
    fn check_agent(&self, fd: i32) -> PeerAnswer;
    /// Whether the background's fills hold back: a constrained or expensive network, Low Power Mode.
    fn held_back(&self) -> bool;
    /// The core process has ended (Quit Cera, or the last app gone with Keep Running in the Background off): the app
    /// terminates.
    fn ended(&self);
    /// Open at Login as `SMAppService.mainApp` reads it now.
    fn login_status(&self) -> LoginStatus;
    /// Registers the core as a login item, or unregisters it, and says how `SMAppService` reads afterwards (a failure
    /// is the status it was).
    fn set_login(&self, on: bool) -> LoginStatus;
}

/// The core process's notifications, posted by the platform under the core's bundle, "Cera" (Swift's
/// `CoreNotifications`, `UNUserNotificationCenter`): every word, button and target the core's
/// (`cera_core::notify::notice`). Called on the bridge's threads, which may wait.
#[uniffi::export(with_foreign)]
pub trait Notifications: Send + Sync {
    /// Posts `notice` now, replacing one posted under its ID.
    fn post(&self, notice: Posted);
    /// Withdraws the notifications `ids`, shown or held for later.
    fn withdraw(&self, ids: Vec<String>);
    /// The reminders of `account` the system holds ahead, each at its time: the whole set now, in place of what was
    /// handed before (none takes back every one held for the account), so they fire though the core has quit.
    fn hand_ahead(&self, account: String, notices: Vec<Posted>);
    /// The IDs of Cera's notifications the system shows or holds now.
    fn shown(&self) -> Vec<String>;
    /// Asks the person's leave to post, once a person has an account (after the first sign-in, or at a start with
    /// one): the system asks only the first time.
    fn allow(&self);
}

/// A notification as the platform posts it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Posted {
    pub id: String,
    /// Its kind's category ([`categories`]).
    pub category: String,
    pub title: String,
    /// The account's label, with two or more accounts open.
    pub subtitle: Option<String>,
    pub body: String,
    /// What its click and buttons do, kept with it (`userInfo`) and given back to [`CoreProcess::answer`].
    pub answers: String,
    /// It breaks through a Focus: a reminder (time-sensitive).
    pub urgent: bool,
    /// What it is grouped with: a message's conversation.
    pub group: Option<String>,
    /// A new message's sender, for the communication notification.
    pub sender: Option<PostedSender>,
    /// When it is shown, the Unix second, for one handed ahead; none now.
    pub at: Option<i64>,
}

/// A new message's sender.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PostedSender {
    pub name: String,
    pub address: String,
    /// The contact's photo as the store keeps it.
    pub picture: Option<Vec<u8>>,
}

impl From<cera_core::notify::notice::Notice> for Posted {
    fn from(notice: cera_core::notify::notice::Notice) -> Self {
        Self {
            category: notice.kind.key().to_owned(),
            answers: notice.answers(),
            subtitle: notice.account.clone(),
            urgent: notice.urgent,
            group: notice.group.clone(),
            sender: notice.sender.clone().map(|sender| PostedSender { name: sender.name, address: sender.address, picture: sender.picture }),
            at: notice.at.map(jiff::Timestamp::as_second),
            id: notice.id,
            title: notice.title,
            body: notice.body,
        }
    }
}

/// A kind of notification, as the platform registers it before any is posted (the Mac's category).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Category {
    pub id: String,
    /// Its buttons, in order.
    pub buttons: Vec<CategoryButton>,
    /// What the lock screen says in its place while previews are hidden.
    pub hidden_words: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CategoryButton {
    /// Its key, the action's identifier, given back to [`CoreProcess::answer`].
    pub key: String,
    pub title: String,
    /// It opens something in front of the person (a window, a link): the platform brings it forward.
    pub opens: bool,
}

/// Every kind of notification the core posts, with its buttons, in the core's words.
#[uniffi::export]
pub fn categories() -> Vec<Category> {
    use cera_core::notify::notice::{KINDS, opens};
    KINDS
        .iter()
        .map(|kind| Category {
            id: kind.key().to_owned(),
            buttons: kind
                .buttons()
                .into_iter()
                .map(|(key, title)| CategoryButton { key: key.to_owned(), title: title.to_owned(), opens: opens(key) })
                .collect(),
            hidden_words: kind.hidden_words().to_owned(),
        })
        .collect()
}

/// The key a click on the notification itself is given back as.
#[uniffi::export]
pub fn click_key() -> String {
    cera_core::notify::notice::CLICK.to_owned()
}

/// What a notification's click or button comes to, for the platform to do at once (the person has just clicked): the
/// app to bring forward, the link to open. The rest is the core's, queued until it is open.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Answering {
    pub open: Option<AppKind>,
    pub link: Option<String>,
}

/// The core's notifications for the platform's.
struct Poster(Arc<dyn Notifications>);

impl cera_core::remote::notices::Notices for Poster {
    fn post(&self, notice: cera_core::notify::notice::Notice) {
        self.0.post(notice.into());
    }

    fn withdraw(&self, ids: Vec<String>) {
        self.0.withdraw(ids);
    }

    fn hand_ahead(&self, account: String, notices: Vec<cera_core::notify::notice::Notice>) {
        self.0.hand_ahead(account, notices.into_iter().map(Posted::from).collect());
    }

    fn shown(&self) -> Vec<String> {
        self.0.shown()
    }

    fn allow(&self) {
        self.0.allow();
    }
}

/// A peer's check, as the platform answers it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PeerAnswer {
    Passed { identifier: String },
    Refused { why: String },
}

/// Why the core process did not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum BridgeError {
    /// Another core holds `core.lock`: this one ends at once, having opened nothing.
    #[error("another core of Cera's is running")]
    AnotherCore,
    #[error("{said}")]
    Failed { said: String },
}

/// Where the core process stands, for the menu bar item.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CoreStanding {
    Starting,
    Open,
    Held,
    /// The Keychain would not give the key: its page shows in every app.
    Trouble { problem: String },
    Ended,
}

/// One of the three apps, for a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AppKind {
    Mail,
    Calendar,
    Contacts,
}

impl AppKind {
    /// The app, where it is one of the three (not a tool, which no notification opens).
    fn of(app: cera_wire::hello::App) -> Option<Self> {
        match app {
            cera_wire::hello::App::Mail => Some(Self::Mail),
            cera_wire::hello::App::Calendar => Some(Self::Calendar),
            cera_wire::hello::App::Contacts => Some(Self::Contacts),
            cera_wire::hello::App::Tool => None,
        }
    }
}

impl From<AppKind> for cera_wire::hello::App {
    fn from(kind: AppKind) -> Self {
        match kind {
            AppKind::Mail => Self::Mail,
            AppKind::Calendar => Self::Calendar,
            AppKind::Contacts => Self::Contacts,
        }
    }
}

/// Open at Login as `SMAppService.mainApp` reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LoginStatus {
    Enabled,
    NotRegistered,
    /// Registered, and switched off by the person under Background App Activity in System Settings, or not yet
    /// allowed there (mac-process-model.md, section 11, row 6).
    RequiresApproval,
    /// Never registered.
    NotFound,
}

/// What Open at Login is, as Cera says it and switches it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LoginSwitch {
    /// On only where macOS opens the core at login: "requires approval" is off, as System Settings shows it.
    pub on: bool,
    /// The switch's words beside its title.
    pub words: String,
    /// Turning it on is the person's in System Settings, Login Items, which the core opens for them.
    pub approve_in_settings: bool,
}

/// Open at Login as `status` reads.
#[uniffi::export]
pub fn open_at_login(status: LoginStatus) -> LoginSwitch {
    match status {
        LoginStatus::Enabled => LoginSwitch { on: true, words: "on".to_owned(), approve_in_settings: false },
        LoginStatus::RequiresApproval => {
            LoginSwitch { on: false, words: "off in System Settings".to_owned(), approve_in_settings: true }
        }
        LoginStatus::NotRegistered | LoginStatus::NotFound => {
            LoginSwitch { on: false, words: "off".to_owned(), approve_in_settings: false }
        }
    }
}

/// Whether the core may start from the tree at `path`, its volume `read_only` or not: from `/Applications` alone
/// (`cera_wire::tree`); elsewhere it ends at once and the apps say Move to Applications.
#[uniffi::export]
pub fn runs_from_applications(path: String, read_only: bool) -> bool {
    cera_wire::tree::placement(&path, read_only) == cera_wire::tree::Placement::Applications
}

/// The Keychain as the core's keyring: an empty item is taken for a locked one, as every keyring's is
/// (`keyring::kept`).
struct KeychainKeyring(Arc<dyn Keychain>);

fn keyring_error(name: &str, error: KeychainError) -> KeyringError {
    match error {
        KeychainError::Locked => KeyringError::locked(name),
        KeychainError::Failed { said } => KeyringError::failed(said),
    }
}

impl Keyring for KeychainKeyring {
    fn load(&self, name: &str) -> Result<Option<Secret>, KeyringError> {
        let loaded = self.0.load(name.to_owned()).map_err(|error| keyring_error(name, error))?;
        cera_core::keyring::kept(name, loaded.map(Secret::from))
    }

    fn store(&self, name: &str, secret: Secret) -> Result<(), KeyringError> {
        self.0.store(name.to_owned(), secret.expose_secret().to_owned()).map_err(|error| keyring_error(name, error))
    }

    fn delete(&self, name: &str) -> Result<(), KeyringError> {
        self.0.delete(name.to_owned()).map_err(|error| keyring_error(name, error))
    }
}

/// The platform's check of each app, for the service.
struct Peers(Arc<dyn Platform>);

impl PeerCheck for Peers {
    fn check(&self, socket: std::os::fd::RawFd) -> Result<String, String> {
        match self.0.check_peer(socket) {
            PeerAnswer::Passed { identifier } => Ok(identifier),
            PeerAnswer::Refused { why } => Err(why),
        }
    }
}

/// The platform's check of the stdio tool at the AI agents' socket.
struct AgentPeers(Arc<dyn Platform>);

impl PeerCheck for AgentPeers {
    fn check(&self, socket: std::os::fd::RawFd) -> Result<String, String> {
        match self.0.check_agent(socket) {
            PeerAnswer::Passed { identifier } => Ok(identifier),
            PeerAnswer::Refused { why } => Err(why),
        }
    }
}

/// Open at Login, as the platform keeps it: Settings' switch and the offer after the first sign-in.
struct Login(Arc<dyn Platform>);

fn state_of(status: LoginStatus) -> LoginState {
    let switch = open_at_login(status);
    LoginState { on: switch.on, words: switch.words, approve_in_settings: switch.approve_in_settings }
}

impl LoginItem for Login {
    fn state(&self) -> LoginState {
        state_of(self.0.login_status())
    }

    fn set(&self, on: bool) -> LoginState {
        state_of(self.0.set_login(on))
    }
}

/// What holds the background back, as the platform says.
struct Held(Arc<dyn Platform>);

impl Conditions for Held {
    fn held_back(&self) -> bool {
        self.0.held_back()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Cera's core process on the Mac: made with `core.lock` taken, started once, ended by Quit Cera or by the last app
/// going with Keep Running in the Background off.
#[derive(uniffi::Object)]
pub struct CoreProcess {
    runtime: tokio::runtime::Runtime,
    platform: Arc<dyn Platform>,
    opening: Mutex<Option<Opening>>,
    lock: Mutex<Option<Lock>>,
    quit: Arc<Notify>,
    standing: Arc<Mutex<CoreStanding>>,
    present: mpsc::UnboundedSender<AppKind>,
    presenting: Mutex<Option<mpsc::UnboundedReceiver<AppKind>>>,
    /// The preferences' file, for the menu bar item's own switches (`-showInMenuBar` at the start).
    settings: PathBuf,
    switches: mpsc::UnboundedSender<Switch>,
    switching: Mutex<Option<mpsc::UnboundedReceiver<Switch>>>,
    /// What the menu bar item says, and the routes a row chosen carries to an app (`menu_bar`).
    menu: Arc<menu_bar::Menu>,
    routes: mpsc::UnboundedSender<(cera_wire::hello::App, cera_wire::messages::Route)>,
    routing: Mutex<Option<mpsc::UnboundedReceiver<(cera_wire::hello::App, cera_wire::messages::Route)>>>,
    answers: mpsc::UnboundedSender<cera_core::notify::notice::Target>,
    answering: Mutex<Option<mpsc::UnboundedReceiver<cera_core::notify::notice::Target>>>,
}

/// What Swift switches in the running core process.
enum Switch {
    /// A setting the menu bar item shows changed: it reads again at once.
    MenuBar,
}

#[uniffi::export]
impl CoreProcess {
    /// The core process of the bundle tree `tree`, its files in `folders`, with `core.lock` taken first: another core
    /// holding it is [`BridgeError::AnotherCore`], and nothing is opened.
    #[uniffi::constructor]
    pub fn new(
        folders: Folders,
        tree: Option<String>,
        keychain: Arc<dyn Keychain>,
        platform: Arc<dyn Platform>,
        notifications: Arc<dyn Notifications>,
        agent_command: Option<String>,
    ) -> Result<Arc<Self>, BridgeError> {
        let paths = Paths { data: PathBuf::from(&folders.data), cache: PathBuf::from(&folders.cache) };
        std::fs::create_dir_all(&paths.data).map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let lock = match Lock::take(&paths.data) {
            Ok(lock) => lock,
            Err(LockError::Held(_)) => return Err(BridgeError::AnotherCore),
            Err(error) => return Err(BridgeError::Failed { said: error.to_string() }),
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("cera-core")
            .build()
            .map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let clock: cera_core::remote::Clock = {
            let platform = Arc::clone(&platform);
            Arc::new(move |time: &jiff::Zoned| platform.time_words(time.timestamp().as_second()))
        };
        let keyring: Arc<dyn Keyring> =
            Arc::new(Timed::new(Arc::new(KeychainKeyring(keychain)), cera_core::keyring::LIMITS));
        let settings = paths.data.join(cera_core::preferences::FILE);
        let (present, presenting) = mpsc::unbounded_channel();
        let (switches, switching) = mpsc::unbounded_channel();
        let (routes, routing) = mpsc::unbounded_channel();
        let menu = Arc::new(menu_bar::Menu::new(cera_core::remote::menu_bar::View::bare(
            &Preferences::load(&settings),
            &jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system()),
            &*clock,
        )));
        let (answers, answering) = mpsc::unbounded_channel();
        let opening = Opening {
            paths,
            keyring,
            server: Server::Proton,
            socket: PathBuf::from(&folders.group).join(SOCKET),
            // The group's container is macOS's, made for the group; the socket is the core's own (0600).
            own_folder: false,
            identity: Identity::this(tree),
            clock,
            peer: Some(Arc::new(Peers(Arc::clone(&platform)))),
            keeper: Keeper::Keychain,
            background: Some((Arc::new(Held(Arc::clone(&platform))), Pacing::START_UP)),
            // mcp.sock beside core.sock, served while Allow AI Agents is on; the stdio tool is checked as an app is.
            agents: Some(AgentsSocket {
                path: PathBuf::from(&folders.group).join(cera_core::mcp::server::SOCKET),
                own_folder: false,
                peer: Some(Arc::new(AgentPeers(Arc::clone(&platform)))),
            }),
            notices: Some(Arc::new(Poster(notifications))),
            login: Some(Arc::new(Login(Arc::clone(&platform)))),
            agent_command,
        };
        Ok(Arc::new(Self {
            runtime,
            platform,
            opening: Mutex::new(Some(opening)),
            lock: Mutex::new(Some(lock)),
            quit: Arc::new(Notify::new()),
            standing: Arc::new(Mutex::new(CoreStanding::Starting)),
            present,
            presenting: Mutex::new(Some(presenting)),
            settings,
            switches,
            switching: Mutex::new(Some(switching)),
            menu,
            routes,
            routing: Mutex::new(Some(routing)),
            answers,
            answering: Mutex::new(Some(answering)),
        }))
    }

    /// Starts the core process on the bridge's runtime: its log, its start noted, the accounts opened and served (or
    /// the page of a held start or of the Keychain's trouble), and the background work. A second call does nothing.
    pub fn start(&self) {
        let (Some(opening), Some(presenting), Some(switching), Some(routing), Some(answering)) = (
            locked(&self.opening).take(),
            locked(&self.presenting).take(),
            locked(&self.switching).take(),
            locked(&self.routing).take(),
            locked(&self.answering).take(),
        ) else {
            return;
        };
        let (platform, quit, standing) = (Arc::clone(&self.platform), Arc::clone(&self.quit), Arc::clone(&self.standing));
        let menu = Arc::clone(&self.menu);
        let settings = self.settings.clone();
        self.runtime.spawn(drive(
            opening,
            platform,
            Ends { quit, presenting, switching, routing, menu, answering, settings },
            standing,
        ));
    }

    /// A notification clicked (`key` the click's, [`click_key`]) or one of its buttons, its `answers` as it was posted
    /// with them: what the platform does at once (the app to open, the link), the rest queued for the core, which
    /// does it once it is open (a click or an answer that started it). Unknown answers come to nothing.
    pub fn answer(&self, answers: String, key: String) -> Answering {
        let Some(target) = cera_core::notify::notice::answered(&answers, &key) else {
            tracing::info!(key, "a notification's answer the core does not know");
            return Answering { open: None, link: None };
        };
        let answering = Answering { open: target.app().and_then(AppKind::of), link: target.link().map(str::to_owned) };
        let _ = self.answers.send(target);
        answering
    }

    /// Present to `app`: its window brought forward (the menu bar item's rows, a notification's click), held for its
    /// hello when it is not running yet (mac-process-model.md, 4).
    pub fn present(&self, app: AppKind) {
        let _ = self.present.send(app);
    }

    /// What the menu bar item says now (`cera_core::remote::menu_bar`): its rows, icon state, tooltip and the next
    /// event's words. Told again, as it changes, to the listener.
    pub fn menu_bar(&self) -> MenuBarView {
        self.menu.view()
    }

    pub fn set_menu_bar_listener(&self, listener: Arc<dyn MenuBarListener>) {
        self.menu.listen(listener);
    }

    /// A row of the menu chosen by its key: its place is carried to the app it opens (held for the app's hello while it
    /// is not running), and what Swift does is answered: open that app, open an address, quit, or nothing.
    pub fn choose_menu_item(&self, key: String) -> Chosen {
        let (chosen, route) = self.menu.choose(&key);
        if let Some(route) = route {
            let _ = self.routes.send(route);
        }
        chosen
    }

    /// The app that came to the front last, none when it is something else (the rows that go "to the app in front":
    /// Settings…, an account to sign in again).
    pub fn set_app_in_front(&self, app: Option<AppKind>) {
        self.menu.in_front(app.map(Into::into));
    }

    /// Show in Menu Bar (Settings, General; `Preferences::show_in_top_bar`, on by default): off, the item is not in
    /// the menu bar and the core runs on.
    pub fn show_in_menu_bar(&self) -> bool {
        Preferences::load(&self.settings).show_in_top_bar
    }

    pub fn set_show_in_menu_bar(&self, on: bool) -> Result<(), BridgeError> {
        let preferences = Preferences { show_in_top_bar: on, ..Preferences::load(&self.settings) };
        preferences.save(&self.settings).map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let _ = self.switches.send(Switch::MenuBar);
        Ok(())
    }

    /// Show Next Event in Menu Bar (`Preferences::next_event_in_menu_bar`, off by default).
    pub fn next_event_in_menu_bar(&self) -> bool {
        Preferences::load(&self.settings).next_event_in_menu_bar
    }

    pub fn set_next_event_in_menu_bar(&self, on: bool) -> Result<(), BridgeError> {
        let preferences = Preferences { next_event_in_menu_bar: on, ..Preferences::load(&self.settings) };
        preferences.save(&self.settings).map_err(|error| BridgeError::Failed { said: error.to_string() })?;
        let _ = self.switches.send(Switch::MenuBar);
        Ok(())
    }

    /// Quit Cera: every app is asked to quit, and once they have gone (or [`QUIT_PATIENCE`] has passed) the core
    /// closes, notes a clean end and says it has ended.
    pub fn quit_cera(&self) {
        self.quit.notify_one();
    }

    pub fn standing(&self) -> CoreStanding {
        locked(&self.standing).clone()
    }
}

impl Drop for CoreProcess {
    fn drop(&mut self) {
        // The lock last, once nothing of the core is left.
        locked(&self.lock).take();
    }
}

fn standing_of(process: &Process) -> CoreStanding {
    match process.standing() {
        Standing::Open => CoreStanding::Open,
        Standing::Held => CoreStanding::Held,
        Standing::Trouble { problem, .. } => CoreStanding::Trouble { problem: problem.clone() },
    }
}

/// What Swift asks of the running core process: Quit Cera, an app's window presented, a notification answered.
struct Ends {
    quit: Arc<Notify>,
    presenting: mpsc::UnboundedReceiver<AppKind>,
    switching: mpsc::UnboundedReceiver<Switch>,
    routing: mpsc::UnboundedReceiver<(cera_wire::hello::App, cera_wire::messages::Route)>,
    menu: Arc<menu_bar::Menu>,
    answering: mpsc::UnboundedReceiver<cera_core::notify::notice::Target>,
    /// The settings' file, for Keep Running in the Background.
    settings: PathBuf,
}

/// The core process from its start to its end.
async fn drive(opening: Opening, platform: Arc<dyn Platform>, mut asks: Ends, standing: Arc<Mutex<CoreStanding>>) {
    let mut process = match Process::start(opening).await {
        Ok(process) => process,
        Err(error) => {
            tracing::error!(%error, "Cera's core process could not start");
            *locked(&standing) = CoreStanding::Ended;
            platform.ended();
            return;
        }
    };
    *locked(&standing) = standing_of(&process);
    // The menu bar item's words, told to Swift as the core says them.
    let mut said = process.menu_bar().subscribe();
    let menu = Arc::clone(&asks.menu);
    let following = tokio::spawn(async move {
        loop {
            let view = Arc::clone(&said.borrow_and_update());
            menu.said(view);
            if said.changed().await.is_err() {
                return;
            }
        }
    });
    let why = loop {
        let alone = process.alone_and_not_kept();
        tokio::select! {
            asked = process.asked() => {
                let done = match asked {
                    Asked::TryAgain => process.try_again().await,
                    Asked::RemoveKeptAccounts => process.remove_kept_accounts().await,
                    Asked::QuitCera => break "an app asked to Quit Cera",
                    // A setting the menu bar item shows changed in the Settings window: it reads again at once.
                    Asked::MenuBar => {
                        process.menu_bar().refresh();
                        Ok(())
                    }
                    // Calendar Reminders or New Invitations, switched in Settings: the notifications running are told.
                    Asked::Notifications { reminders, invitations } => {
                        process.want_notifications(reminders, invitations);
                        Ok(())
                    }
                    // Allow AI Agents, switched in Settings: the server on mcp.sock starts, or stops with its agents.
                    Asked::AiAgents(on) => {
                        process.set_agents(on);
                        Ok(())
                    }
                };
                if let Err(error) = done {
                    tracing::error!(%error, "Cera's core process could not open again");
                }
                *locked(&standing) = standing_of(&process);
            }
            () = alone => break "the last app quit",
            () = asks.quit.notified() => break "Quit Cera",
            Some(app) = asks.presenting.recv() => {
                process.service().route(app.into(), cera_wire::messages::Route::Present);
            }
            Some((app, route)) = asks.routing.recv() => process.service().route(app, route),
            Some(switch) = asks.switching.recv() => match switch {
                Switch::MenuBar => process.menu_bar().refresh(),
            },
            Some(target) = asks.answering.recv() => {
                let work = process.answer(target);
                // Started for an answer with no app and Keep Running in the Background off: it quits again once the
                // answer is done (mac-process-model.md, 5).
                if let Some(work) = work
                    && process.service().connected() == 0
                    && !Preferences::load(&asks.settings).run_in_background
                {
                    let _ = work.await;
                    if process.service().connected() == 0 {
                        break "a notification answered with no app, and Keep Running in the Background off";
                    }
                }
            }
        }
    };
    tracing::info!(why, "the core process ends: any app still open is asked to quit first");
    process.service().quit_apps(QUIT_PATIENCE).await;
    following.abort();
    process.quit();
    *locked(&standing) = CoreStanding::Ended;
    platform.ended();
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoKeychain;

    impl Keychain for NoKeychain {
        fn load(&self, _name: String) -> Result<Option<String>, KeychainError> {
            Err(KeychainError::Locked)
        }
        fn store(&self, _name: String, _secret: String) -> Result<(), KeychainError> {
            Err(KeychainError::Locked)
        }
        fn delete(&self, _name: String) -> Result<(), KeychainError> {
            Err(KeychainError::Failed { said: "no".to_owned() })
        }
    }

    struct Quiet;

    impl Platform for Quiet {
        fn time_words(&self, _unix: i64) -> String {
            String::new()
        }
        fn check_peer(&self, _fd: i32) -> PeerAnswer {
            PeerAnswer::Refused { why: "a test".to_owned() }
        }
        fn check_agent(&self, _fd: i32) -> PeerAnswer {
            PeerAnswer::Refused { why: "a test".to_owned() }
        }
        fn held_back(&self) -> bool {
            true
        }
        fn ended(&self) {}
        fn login_status(&self) -> LoginStatus {
            LoginStatus::NotRegistered
        }
        fn set_login(&self, _on: bool) -> LoginStatus {
            LoginStatus::NotRegistered
        }
    }

    struct Unposted;

    impl Notifications for Unposted {
        fn post(&self, _notice: Posted) {}
        fn withdraw(&self, _ids: Vec<String>) {}
        fn hand_ahead(&self, _account: String, _notices: Vec<Posted>) {}
        fn shown(&self) -> Vec<String> {
            Vec::new()
        }
        fn allow(&self) {}
    }

    #[test]
    fn every_kind_is_registered_with_its_buttons_and_a_click_is_answered() {
        let kinds = categories();
        let message = kinds.iter().find(|kind| kind.id == "message").expect("mail's");
        let titles: Vec<&str> = message.buttons.iter().map(|button| button.title.as_str()).collect();
        assert_eq!(titles, ["Archive", "Mark as Read", "Reply"]);
        assert!(message.buttons.iter().find(|button| button.key == "reply").is_some_and(|reply| reply.opens), "Reply opens");
        assert_eq!(message.hidden_words, "New Mail");
        let folder = tempfile::tempdir().expect("a folder");
        let core = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), None).expect("a core");
        let answers = r#"{"click":{"do":"event","account":"u1","calendar":"c","event":"e","start":5,"all_day":false},"join":{"do":"join","link":"https://meet.proton.me/x"}}"#;
        assert_eq!(core.answer(answers.into(), click_key()), Answering { open: Some(AppKind::Calendar), link: None });
        assert_eq!(core.answer(answers.into(), "join".into()), Answering { open: None, link: Some("https://meet.proton.me/x".into()) });
        assert_eq!(core.answer("{}".into(), click_key()), Answering { open: None, link: None });
    }

    fn folders(folder: &tempfile::TempDir) -> Folders {
        let at = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        Folders { data: at("data"), cache: at("cache"), group: at("group") }
    }

    #[test]
    fn requires_approval_is_off_as_system_settings_shows_it() {
        assert!(open_at_login(LoginStatus::Enabled).on);
        let waiting = open_at_login(LoginStatus::RequiresApproval);
        assert!(!waiting.on && waiting.approve_in_settings);
        assert!(!open_at_login(LoginStatus::NotFound).on, "never registered is off");
        assert!(runs_from_applications("/Applications/Cera Mail.app".into(), false));
        assert!(!runs_from_applications("/Users/a/Applications/Cera Mail.app".into(), false));
    }

    #[test]
    fn one_core_at_a_time() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), None).expect("the first");
        let second = CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), None);
        assert_eq!(second.err(), Some(BridgeError::AnotherCore));
        drop(first);
        assert!(CoreProcess::new(folders(&folder), None, Arc::new(NoKeychain), Arc::new(Quiet), Arc::new(Unposted), None).is_ok(), "taken again");
    }

    #[test]
    fn the_keychain_locked_or_empty_is_the_keyrings_locked() {
        use cera_core::keyring::Trouble;
        struct Empty;
        impl Keychain for Empty {
            fn load(&self, _name: String) -> Result<Option<String>, KeychainError> {
                Ok(Some(String::new()))
            }
            fn store(&self, _name: String, _secret: String) -> Result<(), KeychainError> {
                Ok(())
            }
            fn delete(&self, _name: String) -> Result<(), KeychainError> {
                Ok(())
            }
        }
        for keychain in [Arc::new(NoKeychain) as Arc<dyn Keychain>, Arc::new(Empty)] {
            let error = KeychainKeyring(keychain).load("session-key").expect_err("refused");
            assert_eq!(error.trouble(), Trouble::Locked);
        }
        let failed = KeychainKeyring(Arc::new(NoKeychain)).delete("session-key").expect_err("refused");
        assert_eq!(failed.trouble(), Trouble::Failed);
    }
}
