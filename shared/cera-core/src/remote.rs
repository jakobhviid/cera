//! The core process's service to the Mac's three apps (ARCHITECTURE.md, "The wire"; docs/design/mac-process-model.md,
//! 3): `cera-wire`'s frames on a Unix socket, as the AI agents' server serves its own (`mcp::server`). Each app
//! connects once and says hello; a different build or tree is refused in words. A view opened is a subscription that
//! reads the store only, shared by every app that opens it; a command is the core's own, by its name; a route is
//! carried to the app whose window it is, waiting for its hello.
//!
//! The core process itself is [`Process`]: one core ([`lock`]), its start held after three unclean ends ([`starts`]),
//! a page in the apps' windows while it cannot open (held, or the Keychain's trouble) with Try Again, Quit Cera, the
//! end once the last app has quit with Keep Running in the Background off, and signing in through Proton's page
//! ([`sign_in`]). What it runs in the background, and when, is [`crate::running`].
//!
//! No platform code: the socket's path, the bundle tree, the clock's words and the check of a peer's code are the
//! caller's ([`Opening`]; the Mac's through `cera-bridge`). Linux's app does not serve it; the gate tests it on Linux
//! over a real socket and the fake Proton (`tests/core/remote.rs`, and the request budgets in `tests/core/guard.rs`).

pub mod agents;
mod background;
mod booking_sheet;
mod calendar;
mod calendar_edit;
mod calendar_more;
mod calendar_share;
mod calendar_sheet;
mod commands;
mod composer;
mod connection;
mod contacts;
mod contacts_files;
mod contacts_window;
mod contacts_write;
mod conversation;
mod conversation_more;
mod drag;
mod frame;
pub mod go_to_anywhere;
mod goto;
mod kept;
pub mod lock;
mod looks;
mod places;
mod mailbox;
mod meet;
mod meeting;
pub mod menu_bar;
pub mod menu_panel;
pub mod notices;
mod open_again;
mod refresh;
mod reminders;
mod restart;
mod search;
mod rules;
mod settings;
pub mod spotlight;
mod sign_in;
pub mod system;
pub mod starts;
mod sync;
mod views;

use std::io;
use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use cera_wire::frame::Frame;
use cera_wire::hello::{App, Build};
use cera_wire::messages::{FromCore, Needs, Offer, Page, Route};
use tokio::sync::{mpsc, watch};

use crate::account_names::{AccountNames, Tint};
use crate::core::{Account, Core, CoreError, OpenAccount, Paths, Server};
use crate::keyring::{Keyring, Trouble};
use crate::keyring_page::Keeper;

pub(crate) use connection::passes;

pub use background::{Background, Conditions, Pacing};
pub use settings::LoginItem;

/// The socket's name in the App Group's container.
pub const SOCKET: &str = "core.sock";

/// How many frames wait for an app to read them before its views fall behind: each then sends its snapshot again
/// once the app reads, never a backlog (rule 3).
pub const QUEUE: usize = 16;

/// How many routes wait for an app that is not running; the oldest goes first.
pub const WAITING_ROUTES: usize = 16;

/// How a time of day is written, as the platform's clock writes it ("14:05" or "2:05 PM"), for a notice's words.
pub type Clock = Arc<dyn Fn(&jiff::Zoned) -> String + Send + Sync>;

/// The platform's check of the process at a socket's other end, beyond its user, which the service checks itself:
/// on the Mac the socket's audit token and Security's check of the code it names against Cera's team and the apps'
/// identifiers (docs/design/mac-process-model.md, 3, "Who may connect").
pub trait PeerCheck: Send + Sync {
    /// Whether the peer at `socket` (its descriptor, open through the call) may be served: who it is, or why not.
    /// Called on a thread that may block.
    fn check(&self, socket: std::os::fd::RawFd) -> Result<String, String>;
}

/// What the apps ask of the core process itself, outside the core's tables: its owner does it ([`Process::asked`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// The page's Try Again: open again (the held start forgiven).
    TryAgain,
    /// The page's Remove Account…, asked in the app first: forget every account kept, and open again.
    RemoveKeptAccounts,
    /// Quit Cera (an app's app menu, its Dock menu).
    QuitCera,
    /// Allow AI Agents was switched in Settings (the setting is kept): the server for AI agents starts or stops.
    AiAgents(bool),
    /// Show in Menu Bar or Show Next Event in Menu Bar was switched in Settings (kept): the menu bar item reads again.
    MenuBar,
    /// Calendar Reminders or New Invitations was switched in Settings (kept): the notifications running are told.
    Notifications { reminders: bool, invitations: bool },
    /// New Mail was changed for the account (its user ID) in Settings (kept in its store): its notifications read the
    /// choice again.
    NewMail(String),
    /// Check for Updates… (an app's app menu) or Update Cera… (a window's notice): the platform shows Sparkle's
    /// window, the app having yielded its activation to the core (`updates::CHECK_FOR_UPDATES`).
    CheckForUpdates,
    /// Go To from Anywhere's key was set, changed or taken away in Settings (kept): the platform registers what is kept.
    GoToKey,
    /// A plain start of one app: the others that were open when Cera quit are to open again, without coming forward
    /// (`open_again`).
    OpenApps(Vec<App>),
}

/// The core process's own commands, by their names on the wire.
pub mod asked {
    pub const TRY_AGAIN: &str = "try-again";
    pub const REMOVE_KEPT_ACCOUNTS: &str = "remove-kept-accounts";
    pub const QUIT_CERA: &str = "quit-cera";
}

/// Who the core is, for each app's hello.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub build: Build,
    /// The bundle tree the core runs from; none where there is none (Linux, a tool).
    pub tree: Option<String>,
}

impl Identity {
    /// This build of the core (`product`), running from `tree`.
    pub fn this(tree: Option<String>) -> Self {
        Self {
            build: Build { version: crate::product::VERSION.to_owned(), build: crate::product::BUILD.map(str::to_owned) },
            tree,
        }
    }
}

/// An account as the service serves it: kept, and open unless Proton signed it out.
#[derive(Clone)]
pub struct Served {
    pub account: Account,
    /// What the person calls it (`account_names`).
    pub label: String,
    pub tint: Option<Tint>,
    pub open: Option<Arc<OpenAccount>>,
}

/// What the service is started with.
#[derive(Clone)]
pub struct Serving {
    pub identity: Identity,
    pub clock: Clock,
    /// The core is not open (held, or the Keychain's trouble): no account, every app shown this page.
    pub page: Option<Page>,
    /// Checks each peer before its hello is read; none checks the user alone (Linux, a test).
    pub peer: Option<Arc<dyn PeerCheck>>,
    /// Where the core process's own commands go ([`Asked`]); none refuses them.
    pub asked: Option<mpsc::UnboundedSender<Asked>>,
    /// The data folder, for the accounts' names and the settings; none where there is none.
    pub data: Option<PathBuf>,
    /// Open at Login as the platform keeps it (`SMAppService`); none where there is none to show.
    pub login: Option<Arc<dyn LoginItem>>,
    /// Finds Proton's Meet app where the system has one (Open Meet Links In); none finds none.
    pub meet_app: Option<crate::meet::MeetAppFinder>,
    /// The command an AI agent's tool runs (`Cera.app/Contents/MacOS/Cera --mcp`), for the AI Agents page to copy.
    pub agent_command: Option<String>,
    /// What the menu bar item says now ([`menu_bar::View`]), for the Next event row at the foot of Mail's sidebar, which
    /// reads what the item read; none where there is no item.
    pub next_event: Option<watch::Receiver<Arc<menu_bar::View>>>,
    /// The month and weekday names the Calendar's titles and spoken dates are written in, the platform's own
    /// (English where it gave none).
    pub names: Arc<cera_calendar::view::DateNames>,
    /// The Proton Meet meetings of this process (`crate::meeting`), and what opens them where the build links Meet's
    /// core; without one every meeting asked for is refused in words.
    pub meetings: crate::meeting::Meetings,
    /// The computer's own stores this process keeps (the local DAV server, contacts from the system), for the Sync
    /// page's rows and their changes; none where the process keeps none.
    pub system: Option<Arc<system::System>>,
}

impl Serving {
    /// A service of `identity` that checks each peer's user alone and has no page, owner, folder or meetings.
    #[must_use]
    pub fn new(identity: Identity, clock: Clock) -> Self {
        Self {
            identity,
            clock,
            page: None,
            peer: None,
            asked: None,
            data: None,
            login: None,
            meet_app: None,
            agent_command: None,
            next_event: None,
            names: Arc::default(),
            meetings: crate::meeting::Meetings::default(),
            system: None,
        }
    }
}

struct Routes {
    open: Vec<(u64, App, mpsc::Sender<Frame>)>,
    waiting: std::collections::VecDeque<(App, Route, Needs)>,
}

pub(crate) struct Inner {
    serving: Serving,
    accounts: watch::Sender<Arc<Vec<Served>>>,
    views: views::Views,
    /// The Mail Rules forms open in the apps (`rules`).
    rules: rules::Sessions,
    /// What the Sync page's acts are doing, and the last result (`sync`).
    sync: Arc<sync::State>,
    /// The contacts bond's runner, which the core process's background keeps and the Sync page's acts stop and start.
    bond: Arc<crate::contacts::area::BondControl>,
    routes: Mutex<Routes>,
    next: AtomicU64,
    /// How many apps are connected, for the end once the last has quit.
    connected: watch::Sender<usize>,
    /// How each connected app's windows stand, by connection, as it said (none: not said yet, counted as in use).
    windows_said: Mutex<HashMap<u64, Option<crate::calendar::Windows>>>,
    /// The most in use of them all: what paces the event loop, the calendars' checks and the content fill.
    windows: watch::Sender<crate::calendar::Windows>,
    /// Held while a command reaches the store, one at a time: three apps marking the same messages at once find them
    /// read after the first, and ask Proton once.
    commands: tokio::sync::Mutex<()>,
    /// The core, for a sign-in: none while it is not open. Weak, so a connection's task never keeps it open.
    core: OnceLock<Weak<Core>>,
    signing: Mutex<Option<sign_in::Waiting>>,
    /// What an AI agent's looks at the apps' windows wait for.
    looks: looks::Looks,
    /// What every app's Go To reads, kept once for all of them.
    go_to: goto::Caches,
    /// What the Settings window's rows are made from has changed, by kind (`settings::Revs`).
    revs: watch::Sender<settings::Revs>,
    /// How many AI agents are connected to the server now.
    agents_connected: watch::Sender<usize>,
    /// What the last changes made through the wire can take back (⌘Z), the last ten minutes' of them.
    undos: Mutex<crate::triage::Undos>,
    /// What the last changes of contacts can take back (the Contacts app's ⌘Z), the last ten minutes' of them.
    contact_undos: Mutex<contacts_write::Undos>,
    /// The Mail lists open, each read once for every app that has it open.
    mailboxes: mailbox::Mailboxes,
    /// The conversations read, each read once for every app that has it open.
    conversations: conversation::Conversations,
    /// The conversation in front of the person (its account's user ID and the thread), as the Mail app last said, and
    /// the connection that said it: new mail in it does not notify.
    front: watch::Sender<Option<(String, u64)>>,
    front_by: Mutex<Option<u64>>,
    /// The imports of contacts read and waiting for a yes, or under way (`contacts_files`).
    imports: Mutex<contacts_files::Imports>,
    /// The messages on their way from the apps' composers and the drafts just discarded, with their Undo.
    flying: composer::Flying,
    /// The pictures Mail's lists drew for senders, by address, for an @mention's rows (`composer::Drawn`).
    drawn: composer::Drawn,
    /// The Calendar app's calendars and periods, each read once for every app that has it open.
    calendars: calendar::Calendars,
    /// The Calendar app's changes to events: one at a time, their Undo, what each card keeps.
    calendar_edits: calendar_edit::Edits,
    /// The calendars' sheets and the exports and imports open in the Calendar apps.
    calendar_sheets: calendar_sheet::Sheets,
    booking_forms: booking_sheet::Forms,
    /// The Share sheets open in the Calendar apps.
    calendar_shares: calendar_share::Shares,
    /// Whether each connection has an event or a contact being edited, as it said: a restart for an update waits
    /// until none has.
    editing_said: Mutex<HashMap<u64, bool>>,
    /// What holds a restart for an update changed (a message on its way landed, an editor closed): a restart waiting
    /// looks again.
    busy_changed: tokio::sync::Notify,
    /// The update Sparkle found and has not installed (`updates::Found`), said in every app's window.
    update: watch::Sender<Option<crate::updates::Found>>,
    /// While a restart for an update closes the apps: the drafts their composers leave.
    restarting: Mutex<Option<Arc<restart::Closing>>>,
    /// How many Mail connections' composers are open or closing: a restart waits for none before it keeps their drafts.
    sessions: watch::Sender<usize>,
    /// The places pinned to the top of Mail's sidebar (`favorites`), kept in Cera's folder.
    favorites: watch::Sender<Arc<crate::favorites::Favorites>>,
    /// What is asked of Proton that the person waits on, for the apps' "Updating…" (`frame`).
    updating: Arc<frame::Updating>,
    /// Where the person was in each window, kept across runs (`kept`), loaded when first asked.
    kept: Mutex<Option<crate::windows::Windows>>,
    /// What this run knows for opening the apps that were open again (`open_again`).
    run: Mutex<open_again::Run>,
}

impl Inner {
    /// What serves `serving`, with nothing yet: no account, app, view or route.
    fn fresh(serving: Serving) -> Self {
        let favorites = serving.data.as_deref().map(crate::favorites::Favorites::load).unwrap_or_default();
        Self {
            favorites: watch::channel(Arc::new(favorites)).0,
            serving,
            accounts: watch::channel(Arc::new(Vec::new())).0,
            views: views::Views::default(),
            rules: rules::Sessions::default(),
            sync: Arc::default(),
            bond: Arc::default(),
            routes: Mutex::new(Routes { open: Vec::new(), waiting: Default::default() }),
            next: AtomicU64::new(1),
            connected: watch::channel(0).0,
            windows_said: Mutex::default(),
            windows: watch::channel(crate::calendar::Windows::Closed).0,
            commands: tokio::sync::Mutex::new(()),
            core: OnceLock::new(),
            signing: Mutex::new(None),
            looks: looks::Looks::default(),
            go_to: goto::Caches::default(),
            revs: watch::channel(settings::Revs::default()).0,
            agents_connected: watch::channel(0).0,
            undos: Mutex::new(crate::triage::Undos::default()),
            contact_undos: Mutex::new(Vec::new()),
            mailboxes: mailbox::Mailboxes::default(),
            conversations: conversation::Conversations::default(),
            front: watch::channel(None).0,
            front_by: Mutex::new(None),
            imports: Mutex::new(contacts_files::Imports::default()),
            flying: composer::Flying::default(),
            drawn: composer::Drawn::default(),
            calendars: calendar::Calendars::default(),
            calendar_edits: calendar_edit::Edits::default(),
            calendar_sheets: calendar_sheet::Sheets::default(),
            booking_forms: booking_sheet::Forms::default(),
            calendar_shares: calendar_share::Shares::default(),
            editing_said: Mutex::default(),
            busy_changed: tokio::sync::Notify::new(),
            update: watch::channel(None).0,
            restarting: Mutex::new(None),
            sessions: watch::channel(0).0,
            updating: Arc::new(frame::Updating::new()),
            kept: Mutex::new(None),
            run: Mutex::default(),
        }
    }

    fn routes(&self) -> std::sync::MutexGuard<'_, Routes> {
        self.routes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn core(&self) -> Option<Arc<Core>> {
        self.core.get().and_then(Weak::upgrade)
    }

    /// The count of the core's background work, for the process's own reads to be counted in (`cera_core::settle`):
    /// none while no core is open.
    fn background_work(&self) -> Option<mail_core_common::background_work::BackgroundWork> {
        self.core().map(|core| core.mail().core_context().background_work().clone())
    }

    fn signing(&self) -> std::sync::MutexGuard<'_, Option<sign_in::Waiting>> {
        self.signing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The sign-in `ask` of `connection` ended: it no longer waits, unless another took its place.
    fn done_signing(&self, connection: u64, ask: u64) {
        let mut signing = self.signing();
        if signing.as_ref().is_some_and(|waiting| waiting.is(connection, ask)) {
            *signing = None;
        }
    }

    /// Carries `route` to every connection of `to`, or keeps it for the next one's hello. A message for Mail names
    /// the row a list shows it as: the conversation's ID where the place lists conversations (Show Invitation in
    /// Mail, a notification, Spotlight), found from the store ([`crate::locating`]), asking Proton nothing.
    fn route(self: &Arc<Self>, to: App, route: Route) {
        self.route_needing(to, route, Needs::Window);
    }

    /// [`Inner::route`] with what the route needs on the screen, as an app said it (Go To's row).
    fn route_needing(self: &Arc<Self>, to: App, route: Route, needs: Needs) {
        // A route sent with no word of what it needs has what its kind needs ([`Route::needs`]).
        let needs = if needs.is_window() { route.needs() } else { needs };
        if to == App::Mail
            && let Route::Message { account, id } = route
        {
            let this = Arc::clone(self);
            tokio::spawn(async move {
                let row = this.message_row(&account, id).await.unwrap_or(id);
                this.deliver_needing(to, Route::Message { account, id: row }, needs);
            });
            return;
        }
        self.deliver_needing(to, route, needs);
    }

    /// The ID of the row a list shows the message `id` of `account` as, from the store.
    async fn message_row(&self, account: &str, id: u64) -> Option<u64> {
        let served = Arc::clone(&self.accounts.borrow());
        let open = served.iter().find(|one| one.account.user_id == account)?.open.clone()?;
        open.locate(id).await.ok().flatten().map(|located| located.row)
    }

    fn deliver(&self, to: App, route: Route) {
        self.deliver_needing(to, route, Needs::Window);
    }

    fn deliver_needing(&self, to: App, route: Route, needs: Needs) {
        if to == App::Tool {
            return;
        }
        let mut routes = self.routes();
        let open: Vec<mpsc::Sender<Frame>> =
            routes.open.iter().filter(|(_, app, _)| *app == to).map(|(_, _, sender)| sender.clone()).collect();
        if open.is_empty() {
            if routes.waiting.len() == WAITING_ROUTES {
                routes.waiting.pop_front();
            }
            routes.waiting.push_back((to, route, needs));
            return;
        }
        drop(routes);
        let Ok(frame) = Frame::of(&FromCore::Routed { route, needs }) else { return };
        for sender in open {
            let frame = frame.clone();
            tokio::spawn(async move {
                let _ = sender.send(frame).await;
            });
        }
    }

    /// Takes a connection of `app` in for routes, with what waited for it.
    fn arrived(&self, connection: u64, app: App, sender: &mpsc::Sender<Frame>) -> Vec<(Route, Needs)> {
        if app == App::Tool {
            return Vec::new();
        }
        let mut routes = self.routes();
        let connected: Vec<App> = routes.open.iter().map(|(_, app, _)| *app).collect();
        routes.open.push((connection, app, sender.clone()));
        let (theirs, others): (Vec<_>, Vec<_>) = routes.waiting.drain(..).partition(|(to, _, _)| *to == app);
        routes.waiting = others.into();
        drop(routes);
        // The first app with nothing carried to it is the person's plain start (`open_again`).
        self.connected_app(app, connected.is_empty() && theirs.is_empty(), &connected);
        theirs.into_iter().map(|(_, route, needs)| (route, needs)).collect()
    }

    /// Says a stop of the request guard once to every app connected, as the account's label names it. An app shows it
    /// in its front window, and never repeats it.
    fn say_stop(&self, stop: &crate::guard::Stop) {
        let label = self
            .accounts
            .borrow()
            .iter()
            .find(|served| served.account.user_id == stop.account)
            .map_or_else(|| stop.account.clone(), |served| served.label.clone());
        let Ok(frame) = Frame::of(&FromCore::Said { words: stop.words(&label) }) else { return };
        let open: Vec<mpsc::Sender<Frame>> = self.routes().open.iter().map(|(_, _, sender)| sender.clone()).collect();
        for sender in open {
            let frame = frame.clone();
            tokio::spawn(async move {
                let _ = sender.send(frame).await;
            });
        }
    }

    /// The names of the accounts Proton signed out, as the sign-in's first page names them.
    fn signed_out_names(&self) -> Vec<String> {
        self.accounts.borrow().iter().filter(|served| served.open.is_none()).map(|served| crate::sign_in_page::shown_name(&served.account)).collect()
    }

    fn left(&self, connection: u64) {
        self.routes().open.retain(|(id, _, _)| *id != connection);
        // The conversation it said was in front is not, once it has gone.
        if self.front_by.lock().unwrap_or_else(PoisonError::into_inner).take_if(|by| *by == connection).is_some() {
            self.front.send_replace(None);
        }
        self.looks.left(connection);
        self.windows_of(connection, None, false);
        self.editing_of(connection, false);
    }

    /// The Mail app at `connection` said which conversation is in its front window (a mailbox row's key), or none: new
    /// mail in it does not notify while it is there (`notify::Quiet::Focused`). A message read alone names no
    /// conversation, so a new message in its conversation notifies.
    fn in_front(&self, connection: u64, conversation: Option<&str>) {
        let front = conversation
            .and_then(mailbox::read_key)
            .filter(|(_, _, conversation, _)| *conversation)
            .map(|(user, _, _, id)| (user.to_owned(), id));
        let mut by = self.front_by.lock().unwrap_or_else(PoisonError::into_inner);
        match &front {
            Some(_) => *by = Some(connection),
            // Only the app that said it was in front says it is not.
            None if *by != Some(connection) => return,
            None => *by = None,
        }
        self.front.send_if_modified(|now| {
            let changed = *now != front;
            *now = front;
            changed
        });
    }

    /// The connection `connection`'s windows: `said` where it has said how they stand, `there` while it is connected.
    /// The most in use of every connection's is sent on where it changed.
    fn windows_of(&self, connection: u64, said: Option<crate::calendar::Windows>, there: bool) {
        use crate::calendar::Windows;
        let mut all = self.windows_said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if there {
            all.insert(connection, said);
        } else {
            all.remove(&connection);
        }
        let rank = |windows: Windows| match windows {
            Windows::Closed => 0,
            Windows::Behind => 1,
            Windows::InUse => 2,
        };
        let most = all.values().map(|said| said.unwrap_or(Windows::InUse)).max_by_key(|windows| rank(*windows)).unwrap_or(Windows::Closed);
        drop(all);
        self.windows.send_if_modified(|now| std::mem::replace(now, most) != most);
        self.keep_open();
    }
}

/// The service while it runs: dropped, it stops, ends every connection and takes its socket away.
pub struct Service {
    inner: Arc<Inner>,
    path: PathBuf,
    task: tokio::task::JoinHandle<()>,
}

impl Service {
    /// Serves at `path` on `runtime`, making its folder (0700) where `own_folder`. Refused where another core serves
    /// there; a socket left by one that ended is taken over.
    pub fn start(path: &Path, own_folder: bool, serving: Serving, runtime: &tokio::runtime::Handle) -> io::Result<Self> {
        let listener = crate::mcp::server::bind(path, own_folder, runtime)?;
        let inner = Arc::new(Inner::fresh(serving));
        let serving = Arc::clone(&inner);
        let task = runtime.spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok((stream, _)) => {
                            if !crate::mcp::server::same_user(&stream) {
                                tracing::warn!("a process of another user reached Cera's core process, and was closed");
                                continue;
                            }
                            // The platform's check of the peer's code, on the connection's own task: a peer that
                            // fails is closed unanswered, before its hello is read.
                            let serving = Arc::clone(&serving);
                            connections.spawn(async move {
                                if let Some(peer) = serving.serving.peer.clone()
                                    && !connection::passes(&stream, peer).await
                                {
                                    return;
                                }
                                connection::serve(stream, serving).await;
                            });
                        }
                        Err(error) => {
                            tracing::warn!(%error, "Cera's core process could not take a connection");
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                    },
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        tracing::info!("Cera's core process serves its apps");
        Ok(Self { inner, path: path.to_owned(), task })
    }

    /// Serves `accounts`, in the person's order, in place of those served until now.
    pub fn serve(&self, accounts: Vec<Served>) {
        self.inner.accounts.send_replace(Arc::new(accounts));
    }

    /// Takes the account `user_id` as signed out by Proton: it stays listed, for Sign In Again.
    pub fn signed_out(&self, user_id: &str) {
        Self::signed_out_in(&self.inner, user_id);
    }

    /// The accounts served now.
    pub fn served(&self) -> Arc<Vec<Served>> {
        Arc::clone(&self.inner.accounts.borrow())
    }

    /// The accounts served, as they change: where the Mac's core process finds the open account a meeting joins with.
    pub fn accounts(&self) -> watch::Receiver<Arc<Vec<Served>>> {
        self.inner.accounts.subscribe()
    }

    /// Carries `route` to the app `to`, waiting for its hello if it is not running (a notification's click, the menu
    /// bar item's rows).
    pub fn route(&self, to: App, route: Route) {
        self.inner.route(to, route);
    }

    /// How many apps are connected.
    pub fn connected(&self) -> usize {
        *self.inner.connected.borrow()
    }

    /// How many apps are connected, as it changes.
    pub fn apps(&self) -> watch::Receiver<usize> {
        self.inner.connected.subscribe()
    }

    /// How the apps' windows stand, the most in use of them (none connected: closed), as it changes.
    pub fn windows(&self) -> watch::Receiver<crate::calendar::Windows> {
        self.inner.windows.subscribe()
    }

    /// Asks every app connected to quit (Quit Cera, an update's restart), and waits for each to close its connection,
    /// `patience` at most: an app whose core went away starts it again, so the apps go first.
    pub async fn quit_apps(&self, patience: std::time::Duration) {
        // The apps going is not the person closing their windows: the windows open stay as they were (`open_again`).
        self.inner.quitting();
        let open: Vec<App> = self.inner.routes().open.iter().map(|(_, app, _)| *app).collect();
        for app in [App::Mail, App::Calendar, App::Contacts] {
            if open.contains(&app) {
                self.inner.route(app, Route::Quit);
            }
        }
        let mut apps = self.apps();
        let _ = tokio::time::timeout(patience, apps.wait_for(|connected| *connected == 0)).await;
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // The accepting task owns every connection's: ending it ends them, and each app sees its connection close.
        self.task.abort();
        if self.path.as_os_str().is_empty() {
            return;
        }
        let _ = std::fs::remove_file(&self.path);
        tracing::info!("Cera's core process stopped serving its apps");
    }
}

/// What the core process starts with: the platform's folders, keyring and Proton, and where it serves.
#[derive(Clone)]
pub struct Opening {
    pub paths: Paths,
    pub keyring: Arc<dyn Keyring>,
    pub server: Server,
    pub socket: PathBuf,
    pub own_folder: bool,
    pub identity: Identity,
    pub clock: Clock,
    /// The platform's check of each app's code; none checks the user alone.
    pub peer: Option<Arc<dyn PeerCheck>>,
    /// Where the platform keeps the key, for the trouble's words.
    pub keeper: Keeper,
    /// The background work once the accounts are open ([`Background`]), with what holds it back and its pace; none
    /// runs none (a test of the wire alone, `cera-dev serve`).
    pub background: Option<(Arc<dyn Conditions>, Pacing)>,
    /// Where the AI agents' server serves while Allow AI Agents is on (`Preferences::ai_agents`), and who may reach
    /// it; none serves none (`cera-dev serve`).
    pub agents: Option<agents::Socket>,
    /// The platform's notifications, followed with the background ([`notices`]); none posts none.
    pub notices: Option<Arc<dyn notices::Notices>>,
    /// The platform's search index, kept as Settings, Privacy and Security says ([`spotlight`]); none keeps none.
    pub spotlight: Option<Arc<dyn spotlight::Index>>,
    /// Open at Login as the platform keeps it; none shows no row for it.
    pub login: Option<Arc<dyn LoginItem>>,
    /// Finds Proton's Meet app where the system has one (the Mac's `NSWorkspace`), for Open Meet Links In; none finds
    /// none.
    pub meet_app: Option<crate::meet::MeetAppFinder>,
    /// The command an AI agent's tool runs, for the AI Agents page to copy.
    pub agent_command: Option<String>,
    /// The locale's month and weekday names, which the Calendar's titles and spoken dates are written in
    /// (`DateNames::default` is English).
    pub names: cera_calendar::view::DateNames,
    /// The Proton Meet meetings the apps may open ([`Serving::meetings`]): `Meetings::default()` where the build has
    /// no Meet core.
    pub meetings: crate::meeting::Meetings,
    /// The computer's own stores the process keeps once the accounts are open ([`system::System`]: the local DAV server,
    /// contacts from the system); none keeps none.
    pub system: Option<Arc<system::System>>,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("the core process could not serve its apps: {0}")]
    Serve(#[from] io::Error),
}

/// Where the core process stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Open: every kept account opened, served to the apps.
    Open,
    /// Held after three unclean ends: nothing asked of Proton until Try Again.
    Held,
    /// The keyring would not give the key to the accounts: nothing kept lost, Try Again opens again.
    Trouble { trouble: Trouble, problem: String },
}

/// The core process, started: the core and every kept account open, served to the apps. Held, or where the keyring
/// would not give the key, it has opened no core and serves its page alone.
pub struct Process {
    opening: Opening,
    service: Service,
    core: Option<Arc<Core>>,
    background: Option<Background>,
    /// The menu bar item's reading of the store, fed once the accounts are open.
    menu_bar: menu_bar::MenuBar,
    start: starts::Start,
    signed_out: Option<tokio::task::AbortHandle>,
    /// Listens for the request guard's stops, to say each once to the apps.
    stopped: Option<tokio::task::AbortHandle>,
    /// The computer's own stores following the accounts ([`system::System::follow`]).
    system: Vec<tokio::task::AbortHandle>,
    standing: Standing,
    /// The keyring's troubles in a row, for the way out.
    tries: u32,
    asking: mpsc::UnboundedSender<Asked>,
    asked: mpsc::UnboundedReceiver<Asked>,
    /// Allow AI Agents, as the setting says (`Preferences::ai_agents`), read at the start and changed by
    /// [`Process::set_agents`].
    agents_allowed: bool,
    /// The AI agents' server, while it is allowed and the core is open.
    agents: Option<crate::mcp::server::Server>,
    /// The agents' budget, per account, for the whole run: turning the switch off and on does not refill it.
    gate: Arc<Mutex<crate::agents::Gate>>,
    /// Whether a restart for an update waits for what is in flight (`restart`).
    update_restart: crate::update_restart::UpdateRestart,
}

impl Process {
    /// Starts the core process on the tokio runtime it runs on: notes the start, and unless it holds back opens the
    /// core and every kept account (asking Proton what an account's opening asks, none again for a kept one), then
    /// serves. The socket is there only once the accounts are open, so an app shows "Starting Cera…" until then. A
    /// keyring that will not give the key is not an error: the apps are shown its page.
    pub async fn start(opening: Opening) -> Result<Self, StartError> {
        crate::core::start_log(&opening.paths);
        let start = starts::begin(&opening.paths.data, jiff::Timestamp::now().as_second());
        let (asking, asked) = mpsc::unbounded_channel();
        let held = start.held();
        let menu_bar = menu_bar::MenuBar::new(
            opening.paths.data.join(crate::preferences::FILE),
            Arc::clone(&opening.clock),
            crate::running::SUMMARY_EVERY,
        );
        let agents_allowed = crate::preferences::Preferences::load(&opening.paths.data.join(crate::preferences::FILE)).ai_agents;
        // Held, the page at once; else nothing is bound until the accounts are open.
        let service = if held { Self::serve(&opening, &asking, Some(held_page()), menu_bar.subscribe())? } else { Self::serve_nowhere(&opening, &asking) };
        let mut process = Self {
            opening,
            service,
            core: None,
            background: None,
            menu_bar,
            start,
            signed_out: None,
            stopped: None,
            system: Vec::new(),
            standing: if held { Standing::Held } else { Standing::Open },
            tries: 0,
            asking,
            asked,
            agents_allowed,
            agents: None,
            gate: Arc::new(Mutex::new(crate::agents::Gate::default())),
            update_restart: crate::update_restart::UpdateRestart::new(),
        };
        if !held {
            process.open().await?;
        }
        Ok(process)
    }

    fn serve(
        opening: &Opening,
        asking: &mpsc::UnboundedSender<Asked>,
        page: Option<Page>,
        next_event: watch::Receiver<Arc<menu_bar::View>>,
    ) -> io::Result<Service> {
        let serving = Serving {
            identity: opening.identity.clone(),
            clock: Arc::clone(&opening.clock),
            page,
            peer: opening.peer.clone(),
            asked: Some(asking.clone()),
            data: Some(opening.paths.data.clone()),
            login: opening.login.clone(),
            meet_app: opening.meet_app.clone(),
            agent_command: opening.agent_command.clone(),
            next_event: Some(next_event),
            names: Arc::new(opening.names.clone()),
            meetings: opening.meetings.clone(),
            system: opening.system.clone(),
        };
        Service::start(&opening.socket, opening.own_folder, serving, &tokio::runtime::Handle::current())
    }

    /// Opens the core and every kept account, and serves them; or serves the keyring's page.
    async fn open(&mut self) -> Result<(), StartError> {
        let opening = self.opening.clone();
        let core = match Core::open(&opening.paths, Arc::clone(&opening.keyring), opening.server.clone()).await {
            Ok(core) => Arc::new(core),
            Err(CoreError::KeyRing(error)) => {
                self.tries += 1;
                let (trouble, problem) = (error.trouble(), error.to_string());
                tracing::warn!(%problem, tries = self.tries, "the core process could not open: the keyring's trouble");
                let page = trouble_page(opening.keeper, trouble, &problem, self.tries, crate::core::accounts_kept(&opening.paths));
                self.replace_service(Some(page))?;
                self.standing = Standing::Trouble { trouble, problem };
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        self.tries = 0;
        let names = AccountNames::load(&opening.paths.data.join(crate::account_names::FILE));
        let mut served = Vec::new();
        for account in core.accounts().await? {
            let open = match core.open_account(&account.user_id, false).await {
                Ok(open) => Some(Arc::new(open)),
                Err(CoreError::NotSignedIn(_)) => None,
                Err(error) => {
                    tracing::warn!(%error, "a kept account could not be opened");
                    None
                }
            };
            served.push(Served { label: names.label(&account), tint: names.tint(&account.user_id), account, open });
        }
        self.replace_service(None)?;
        let _ = self.service.inner.core.set(Arc::downgrade(&core));
        self.service.serve(served);
        // An account Proton signs out is shown at once (`Core::signed_out`).
        let mut ended = core.signed_out();
        let inner = Arc::downgrade(&self.service.inner);
        self.signed_out = Some(
            tokio::spawn(async move {
                loop {
                    let user_id = ended.next().await;
                    let Some(inner) = inner.upgrade() else { return };
                    Service::signed_out_in(&inner, &user_id);
                }
            })
            .abort_handle(),
        );
        // A kind of request the guard stops is said once to the apps (`FromCore::Said`), in the words GNOME's toast has.
        let mut stops = core.guard().stops();
        let inner = Arc::downgrade(&self.service.inner);
        self.stopped = Some(
            tokio::spawn(async move {
                loop {
                    match stops.recv().await {
                        Ok(stop) => {
                            let Some(inner) = inner.upgrade() else { return };
                            inner.say_stop(&stop);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    }
                }
            })
            .abort_handle(),
        );
        if let Some((conditions, pacing)) = &opening.background {
            self.background = Some(Background::start(
                Arc::clone(&core),
                self.service.inner.accounts.subscribe(),
                self.service.windows(),
                Arc::clone(conditions),
                (
                    opening.paths.data.clone(),
                    opening.notices.clone().map(|notices| (notices, Arc::clone(&opening.clock))),
                    opening.spotlight.clone().map(|index| (index, Arc::clone(&opening.clock))),
                ),
                *pacing,
                (self.service.inner.front.subscribe(), Arc::clone(&self.service.inner.bond)),
            ));
        }
        if let Some(system) = &opening.system {
            let conditions = opening.background.as_ref().map(|(conditions, _)| Arc::clone(conditions));
            self.system = system.follow(self.service.inner.accounts.subscribe(), Arc::clone(core.guard()), conditions);
        }
        self.menu_bar.feed(self.service.inner.accounts.subscribe());
        self.core = Some(core);
        self.standing = Standing::Open;
        self.follow_agents();
        Ok(())
    }

    /// Allow AI Agents changed (the setting is kept by the caller, `Preferences::ai_agents`): the server for AI agents
    /// starts, or stops and ends every agent's connection, at once.
    pub fn set_agents(&mut self, allowed: bool) {
        self.agents_allowed = allowed;
        self.follow_agents();
    }

    /// Lets an agent see every account served, or none (the AI Agents page's switch per account is 9A's).
    pub fn set_agents_see_every_account(&self, on: bool) {
        agents::see_every_account(&self.service.inner, &self.opening.paths.data, on);
    }

    /// How many agents are connected to the server.
    pub fn agents_connected(&self) -> usize {
        self.agents.as_ref().map_or(0, crate::mcp::server::Server::connected)
    }

    /// The server serves while it is allowed, the core is open and there is a socket for it.
    fn follow_agents(&mut self) {
        let serve = self.agents_allowed && self.core.is_some();
        match (serve, self.agents.is_some()) {
            (true, false) => {
                let Some(socket) = &self.opening.agents else { return };
                match agents::start(socket, &self.service.inner, &self.opening.paths.data, Arc::clone(&self.gate)) {
                    Ok(server) => self.agents = Some(server),
                    Err(error) => tracing::warn!(%error, "Cera's server for AI agents did not start"),
                }
            }
            (false, true) => {
                self.agents = None;
                self.service.inner.agents_connected.send_replace(0);
            }
            _ => {}
        }
    }

    /// Serves anew with `page` (none: the core's accounts): the apps connected see their connection close, say
    /// "Reconnecting…" and connect again to what is served now.
    fn replace_service(&mut self, page: Option<Page>) -> io::Result<()> {
        self.background = None;
        self.menu_bar.stop();
        // The agents' server serves the accounts of the service it was started with.
        self.agents = None;
        if let Some(task) = self.signed_out.take() {
            task.abort();
        }
        if let Some(task) = self.stopped.take() {
            task.abort();
        }
        for task in self.system.drain(..) {
            task.abort();
        }
        // The old one first: it takes its socket away, and the new binds in its place.
        let placeholder = Self::serve_nowhere(&self.opening, &self.asking);
        drop(std::mem::replace(&mut self.service, placeholder));
        self.service = Self::serve(&self.opening, &self.asking, page, self.menu_bar.subscribe())?;
        Ok(())
    }

    /// A service bound nowhere a client looks, held between two real ones.
    fn serve_nowhere(opening: &Opening, asking: &mpsc::UnboundedSender<Asked>) -> Service {
        let inner = Arc::new(Inner::fresh(Serving { asked: Some(asking.clone()), ..Serving::new(opening.identity.clone(), Arc::clone(&opening.clock)) }));
        Service { inner, path: PathBuf::new(), task: tokio::spawn(async {}) }
    }

    /// A notification clicked or one of its buttons (`notify::notice::Target`): one that shows a window is carried to
    /// its app, waiting for its hello (the platform has opened the app already, the person having just clicked);
    /// one done with no window is done by the background's notifications. Gives that work, to wait for.
    pub fn answer(&self, target: crate::notify::notice::Target) -> Option<tokio::task::JoinHandle<()>> {
        if let (Some(app), Some(route)) = (target.app(), target.route()) {
            self.service.route(app, route);
            return None;
        }
        if target.link().is_some() {
            // Join: the platform opens the link itself.
            return None;
        }
        self.background.as_ref().and_then(|background| background.answer(target))
    }

    /// Calendar Reminders and New Invitations as the person set them in Settings: told to every account's
    /// notifications running, which read the settings only as they start.
    pub fn want_notifications(&self, reminders: bool, invitations: bool) {
        if let Some(background) = &self.background {
            background.want_notifications(reminders, invitations);
        }
    }

    /// New Mail changed for `user_id`'s account: its notifications follow the new choice.
    pub fn new_mail_changed(&self, user_id: &str) {
        if let Some(background) = &self.background {
            background.new_mail_changed(user_id);
        }
    }

    /// The core, unless it is not open.
    pub fn core(&self) -> Option<&Arc<Core>> {
        self.core.as_ref()
    }

    pub fn service(&self) -> &Service {
        &self.service
    }

    /// The menu bar item: what it says now, kept current while the core is open.
    pub fn menu_bar(&self) -> &menu_bar::MenuBar {
        &self.menu_bar
    }

    /// Whether this start holds back.
    pub fn held(&self) -> bool {
        self.standing == Standing::Held
    }

    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    /// The next thing an app asks of the core process itself.
    pub async fn asked(&mut self) -> Asked {
        // The process holds a sender itself, so the channel never closes.
        self.asked.recv().await.unwrap_or(Asked::QuitCera)
    }

    /// Try Again: a held start is forgiven (`Start::forgive`) and the core opens; the keyring is asked again. An open
    /// core is left as it is.
    pub async fn try_again(&mut self) -> Result<(), StartError> {
        match self.standing {
            Standing::Open => return Ok(()),
            Standing::Held => {
                tracing::info!("Try Again: the held start is forgiven, and the core opens");
                self.start.forgive();
            }
            Standing::Trouble { .. } => tracing::info!("Try Again: the keyring is asked again"),
        }
        self.open().await
    }

    /// Remove Account…, asked in the app first: only while the keyring's trouble shows, every account kept on this
    /// computer is forgotten (`core::remove_kept_accounts`), and the core opens again, with none.
    pub async fn remove_kept_accounts(&mut self) -> Result<(), StartError> {
        if !matches!(self.standing, Standing::Trouble { .. }) {
            return Ok(());
        }
        crate::core::remove_kept_accounts(&self.opening.paths)?;
        self.tries = 0;
        self.open().await
    }

    /// Waits until the core process is to end by itself: every app has quit, and Keep Running in the Background is
    /// off (`Preferences::run_in_background`, read as the last app goes). With it on, as by default, never. The wait
    /// holds nothing of the process, so it runs beside [`Process::asked`]; it follows the apps served now, so it is
    /// made again once Try Again serves anew.
    pub fn alone_and_not_kept(&self) -> impl Future<Output = ()> + Send + 'static {
        let settings = self.opening.paths.data.join(crate::preferences::FILE);
        let mut apps = self.service.apps();
        async move {
            loop {
                // An app first, then none: a core started with no app (at login) runs on until one has come and gone.
                if apps.wait_for(|connected| *connected > 0).await.is_err()
                    || apps.wait_for(|connected| *connected == 0).await.is_err()
                {
                    return std::future::pending().await;
                }
                if !crate::preferences::Preferences::load(&settings).run_in_background {
                    tracing::info!("the last app quit, and Keep Running in the Background is off: the core process ends");
                    return;
                }
            }
        }
    }

    /// The core was started at login, with no app: it opens no window, and the windows kept as open at the last quit
    /// stay as they were, so the person's first app of the run is a plain start that opens them again (DESIGN.md,
    /// "Where the windows were is kept"; D-0061, `open_again`).
    pub fn started_at_login(&self) {
        tracing::info!("a start at login: no app opened, the windows kept for the next plain start");
    }

    /// The system is powering off or logging out: the apps going are not the person closing their windows, so the
    /// windows open stay as they were (`open_again`).
    pub fn powering_off(&self) {
        self.service.inner.quitting();
    }

    /// Quit Cera: stops serving and closes the core, noting a clean end.
    pub fn quit(self) {
        let Self { service, core, background, start, signed_out, stopped, agents, system, .. } = self;
        *service.inner.restarting.lock().unwrap_or_else(PoisonError::into_inner) = None;
        drop(agents);
        drop(background);
        for task in [signed_out, stopped].into_iter().flatten().chain(system) {
            task.abort();
        }
        drop(service);
        drop(core);
        start.ended_cleanly();
    }
}

/// The held start's page.
fn held_page() -> Page {
    Page {
        kind: Some("held".to_owned()),
        title: None,
        words: starts::HELD_WORDS.to_owned(),
        offers: vec![
            Offer { title: starts::HELD_OFFERS[0].to_owned(), command: Some(asked::TRY_AGAIN.to_owned()), suggested: true, ..Offer::default() },
            Offer {
                title: starts::HELD_OFFERS[1].to_owned(),
                act: Some(crate::sign_in_page::act::COPY_TROUBLESHOOTING.to_owned()),
                ..Offer::default()
            },
        ],
    }
}

/// The keyring's page (`keyring_page`): Try Again, and Remove Account… where the way out is offered. The Mac's
/// Keychain has no Unlock.
fn trouble_page(keeper: Keeper, trouble: Trouble, problem: &str, tries: u32, accounts: usize) -> Page {
    let words = crate::keyring_page::page(keeper, trouble, problem, tries, accounts);
    let mut offers =
        vec![Offer { title: "Try Again".to_owned(), command: Some(asked::TRY_AGAIN.to_owned()), suggested: true, ..Offer::default() }];
    if words.way_out {
        offers.push(Offer {
            title: crate::keyring_page::remove_title(accounts).to_owned(),
            command: Some(asked::REMOVE_KEPT_ACCOUNTS.to_owned()),
            destructive: true,
            asks: Some({
                let (title, words, confirm) = crate::keyring_page::confirmation(keeper, accounts);
                cera_wire::messages::Question { title: title.to_owned(), words: words.to_owned(), confirm: confirm.to_owned(), cancel: "Cancel".to_owned(), destructive: true }
            }),
            ..Offer::default()
        });
    }
    Page { kind: Some("keychain".to_owned()), title: Some(words.title.to_owned()), words: words.description, offers }
}

impl Service {
    fn signed_out_in(inner: &Inner, user_id: &str) {
        inner.accounts.send_if_modified(|accounts| {
            let Some(at) = accounts.iter().position(|served| served.account.user_id == user_id && served.open.is_some()) else {
                return false;
            };
            let mut now = accounts.as_ref().clone();
            now[at].open = None;
            *accounts = Arc::new(now);
            true
        });
    }
}
