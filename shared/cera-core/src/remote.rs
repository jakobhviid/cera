//! The core process's service to the Mac's three apps (ARCHITECTURE.md, "The wire"; docs/design/mac-process-model.md,
//! 3): `cera-wire`'s frames on a Unix socket, as the AI agents' server serves its own (`mcp::server`). Each app
//! connects once and says hello; a different build or tree is refused in words. A view opened is a subscription that
//! reads the store only, shared by every app that opens it; a command is the core's own, by its name; a route is
//! carried to the app whose window it is, waiting for its hello.
//!
//! No platform code: the socket's path, the bundle tree and the clock's words are the caller's. Linux's app does not
//! serve it; the gate tests it on Linux over a real socket and the fake Proton (`tests/core/remote.rs`, and the
//! request budgets in `tests/core/guard.rs`).

mod commands;
mod connection;
pub mod starts;
mod views;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::frame::Frame;
use cera_wire::hello::{App, Build};
use cera_wire::messages::{FromCore, Route};
use tokio::sync::{mpsc, watch};

use crate::account_names::{AccountNames, Tint};
use crate::core::{Account, Core, CoreError, OpenAccount, Paths, Server};
use crate::keyring::Keyring;

/// The socket's name in the App Group's container.
pub const SOCKET: &str = "core.sock";

/// How many frames wait for an app to read them before its views fall behind: each then sends its snapshot again
/// once the app reads, never a backlog (rule 3).
pub const QUEUE: usize = 16;

/// How many routes wait for an app that is not running; the oldest goes first.
pub const WAITING_ROUTES: usize = 16;

/// How a time of day is written, as the platform's clock writes it ("14:05" or "2:05 PM"), for a notice's words.
pub type Clock = Arc<dyn Fn(&jiff::Zoned) -> String + Send + Sync>;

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
    /// Started held: no account, every app shown the one page.
    pub held: bool,
}

struct Routes {
    open: Vec<(u64, App, mpsc::Sender<Frame>)>,
    waiting: std::collections::VecDeque<(App, Route)>,
}

pub(crate) struct Inner {
    serving: Serving,
    accounts: watch::Sender<Arc<Vec<Served>>>,
    views: views::Views,
    routes: Mutex<Routes>,
    next: AtomicU64,
    connected: AtomicUsize,
    /// Held while a command reaches the store, one at a time: three apps marking the same messages at once find them
    /// read after the first, and ask Proton once.
    commands: tokio::sync::Mutex<()>,
}

impl Inner {
    fn routes(&self) -> std::sync::MutexGuard<'_, Routes> {
        self.routes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Carries `route` to every connection of `to`, or keeps it for the next one's hello.
    fn route(&self, to: App, route: Route) {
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
            routes.waiting.push_back((to, route));
            return;
        }
        drop(routes);
        let Ok(frame) = Frame::of(&FromCore::Routed { route }) else { return };
        for sender in open {
            let frame = frame.clone();
            tokio::spawn(async move {
                let _ = sender.send(frame).await;
            });
        }
    }

    /// Takes a connection of `app` in for routes, with what waited for it.
    fn arrived(&self, connection: u64, app: App, sender: &mpsc::Sender<Frame>) -> Vec<Route> {
        if app == App::Tool {
            return Vec::new();
        }
        let mut routes = self.routes();
        routes.open.push((connection, app, sender.clone()));
        let (theirs, others) = routes.waiting.drain(..).partition(|(to, _)| *to == app);
        routes.waiting = others;
        theirs.into_iter().map(|(_, route)| route).collect()
    }

    fn left(&self, connection: u64) {
        self.routes().open.retain(|(id, _, _)| *id != connection);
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
        let inner = Arc::new(Inner {
            serving,
            accounts: watch::channel(Arc::new(Vec::new())).0,
            views: views::Views::default(),
            routes: Mutex::new(Routes { open: Vec::new(), waiting: Default::default() }),
            next: AtomicU64::new(1),
            connected: AtomicUsize::new(0),
            commands: tokio::sync::Mutex::new(()),
        });
        let serving = Arc::clone(&inner);
        let task = runtime.spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok((stream, _)) => {
                            // The Mac's check of the peer's code comes with the core process (ROADMAP.md, M3, 8A).
                            if !crate::mcp::server::same_user(&stream) {
                                tracing::warn!("a process of another user reached Cera's core process, and was closed");
                                continue;
                            }
                            connections.spawn(connection::serve(stream, Arc::clone(&serving)));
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

    /// Carries `route` to the app `to`, waiting for its hello if it is not running (a notification's click, the menu
    /// bar item's rows).
    pub fn route(&self, to: App, route: Route) {
        self.inner.route(to, route);
    }

    /// How many apps are connected.
    pub fn connected(&self) -> usize {
        self.inner.connected.load(Ordering::SeqCst)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // The accepting task owns every connection's: ending it ends them, and each app sees its connection close.
        self.task.abort();
        let _ = std::fs::remove_file(&self.path);
        tracing::info!("Cera's core process stopped serving its apps");
    }
}

/// What the core process starts with: the platform's folders, keyring and Proton, and where it serves.
pub struct Opening {
    pub paths: Paths,
    pub keyring: Arc<dyn Keyring>,
    pub server: Server,
    pub socket: PathBuf,
    pub own_folder: bool,
    pub identity: Identity,
    pub clock: Clock,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("the core process could not serve its apps: {0}")]
    Serve(#[from] io::Error),
}

/// The core process, started: the core and every kept account open, served to the apps. Held, it has opened no core
/// and serves the held page alone.
pub struct Process {
    service: Service,
    core: Option<Arc<Core>>,
    start: starts::Start,
    signed_out: Option<tokio::task::AbortHandle>,
}

impl Process {
    /// Starts the core process on the tokio runtime it runs on: notes the start, and unless it holds back opens the
    /// core and every kept account (asking Proton what an account's opening asks, none again for a kept one), then
    /// serves. The socket is there only once the accounts are open, so an app shows "Starting Cera…" until then.
    pub async fn start(opening: Opening) -> Result<Self, StartError> {
        let runtime = tokio::runtime::Handle::current();
        let start = starts::begin(&opening.paths.data, jiff::Timestamp::now().as_second());
        let serving = |held| Serving { identity: opening.identity.clone(), clock: Arc::clone(&opening.clock), held };
        if start.held() {
            let service = Service::start(&opening.socket, opening.own_folder, serving(true), &runtime)?;
            return Ok(Self { service, core: None, start, signed_out: None });
        }
        let core = Arc::new(Core::open(&opening.paths, opening.keyring, opening.server).await?);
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
        let service = Service::start(&opening.socket, opening.own_folder, serving(false), &runtime)?;
        service.serve(served);
        // An account Proton signs out is shown at once (`Core::signed_out`).
        let mut ended = core.signed_out();
        let inner = Arc::downgrade(&service.inner);
        let signed_out = tokio::spawn(async move {
            loop {
                let user_id = ended.next().await;
                let Some(inner) = inner.upgrade() else { return };
                Service::signed_out_in(&inner, &user_id);
            }
        })
        .abort_handle();
        Ok(Self { service, core: Some(core), start, signed_out: Some(signed_out) })
    }

    /// The core, unless the start held back.
    pub fn core(&self) -> Option<&Arc<Core>> {
        self.core.as_ref()
    }

    pub fn service(&self) -> &Service {
        &self.service
    }

    /// Whether this start holds back.
    pub fn held(&self) -> bool {
        self.start.held()
    }

    /// Quit Cera: stops serving and closes the core, noting a clean end.
    pub fn quit(self) {
        let Self { service, core, start, signed_out } = self;
        if let Some(task) = signed_out {
            task.abort();
        }
        drop(service);
        drop(core);
        start.ended_cleanly();
    }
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
