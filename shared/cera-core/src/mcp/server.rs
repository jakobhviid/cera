//! The server the running app keeps while Allow AI Agents is on (ARCHITECTURE.md, "Cera for AI agents"): a Unix socket
//! of its own, never a network port, answering each agent's lines in turn on the core's runtime. The socket is the
//! user's alone: its folder 0700 (where Cera makes the folder), the socket 0600, and a connection from another user's
//! process is closed unanswered (`SO_PEERCRED`, `getpeereid` on the Mac). The platform gives what only it knows through
//! [`Host`]: the accounts the agent sees, and the Interface group's answers from its windows.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::UnixStream;

use super::accounts::Seen;
use super::{Allowed, Answer, Group, Handled, Tool, handle, read};
use crate::agents::Gate;
use crate::remote::PeerCheck;

/// The socket's name in its folder.
pub const SOCKET: &str = "mcp.sock";

/// A line longer than this ends the connection: no request of the protocol's comes near it.
pub const LONGEST_LINE: usize = 1 << 20;

/// What only the platform knows.
#[async_trait::async_trait]
pub trait Host: Send + Sync + 'static {
    /// The open accounts the person lets an agent see, and how many other accounts are open.
    async fn accounts(&self) -> (Vec<Seen>, usize);

    /// Runs an Interface tool in the app's windows. `seen` and `others` are [`Host::accounts`]' as of this call.
    async fn interface(&self, tool: &'static Tool, arguments: Value, seen: &[Seen], others: usize) -> Answer;

    /// The number of agents connected has changed, for the AI Agents page.
    fn connected(&self, _count: usize) {}
}

/// The server while it runs: dropped, it stops, ends every connection and takes its socket away.
pub struct Server {
    path: PathBuf,
    task: tokio::task::JoinHandle<()>,
    connected: Arc<AtomicUsize>,
}

impl Server {
    /// Serves at `path` on `runtime`, making its folder (0700) where `own_folder` (not in a Flatpak, whose runtime
    /// folder is the app's own already). Refused where another Cera serves there; a socket left by one that ended is
    /// taken over.
    pub fn start(path: &Path, own_folder: bool, host: Arc<dyn Host>, gate: Arc<Mutex<Gate>>, runtime: &tokio::runtime::Handle) -> io::Result<Self> {
        Self::start_checked(path, own_folder, host, gate, runtime, None)
    }

    /// As [`Server::start`], each connection's process also checked by the platform (`peer`) before it is answered:
    /// on the Mac the code of the stdio tool against Cera's team and identifier. One that fails is closed unanswered.
    pub fn start_checked(
        path: &Path,
        own_folder: bool,
        host: Arc<dyn Host>,
        gate: Arc<Mutex<Gate>>,
        runtime: &tokio::runtime::Handle,
        peer: Option<Arc<dyn PeerCheck>>,
    ) -> io::Result<Self> {
        let listener = bind(path, own_folder, runtime)?;
        let connected = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&connected);
        let task = runtime.spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok((stream, _)) => {
                            if !same_user(&stream) {
                                tracing::warn!("a process of another user reached Cera's server for AI agents, and was closed");
                                continue;
                            }
                            let (host, gate, counting, peer) = (Arc::clone(&host), Arc::clone(&gate), Arc::clone(&counting), peer.clone());
                            connections.spawn(async move {
                                if let Some(peer) = peer
                                    && !crate::remote::passes(&stream, peer).await
                                {
                                    return;
                                }
                                host.connected(counting.fetch_add(1, Ordering::SeqCst) + 1);
                                serve(stream, host.as_ref(), &gate).await;
                                host.connected(counting.fetch_sub(1, Ordering::SeqCst).saturating_sub(1));
                            });
                        }
                        Err(error) => {
                            tracing::warn!(%error, "Cera's server for AI agents could not take a connection");
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                    },
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        tracing::info!("Cera's server for AI agents serves");
        Ok(Self { path: path.to_owned(), task, connected })
    }

    /// How many agents are connected.
    pub fn connected(&self) -> usize {
        self.connected.load(Ordering::SeqCst)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The accepting task owns every connection's: ending it ends them, and each agent's `cera --mcp` sees the end.
        self.task.abort();
        let _ = std::fs::remove_file(&self.path);
        tracing::info!("Cera's server for AI agents stopped");
    }
}

/// Listens at `path` on `runtime`, the user's alone: its folder made (0700 where `own_folder`), the socket 0600. Refused
/// where another Cera serves there; a socket left by one that ended is taken over. The AI agents' server and the
/// apps' (`crate::remote`) both bind so.
pub(crate) fn bind(path: &Path, own_folder: bool, runtime: &tokio::runtime::Handle) -> io::Result<tokio::net::UnixListener> {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = path.parent().ok_or_else(|| io::Error::other("the socket has no folder"))?;
    std::fs::create_dir_all(folder)?;
    if own_folder {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    if path.exists() {
        if long::connect(path).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, format!("another Cera serves {}", path.display())));
        }
        std::fs::remove_file(path)?;
    }
    let listener = long::bind(path)?;
    // The user's alone, as its folder is: bound with the umask's mode.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let _inside = runtime.enter();
    tokio::net::UnixListener::from_std(listener)
}

/// A socket's path past `sockaddr_un`'s 104 bytes on the Mac: a group container's path with a long account name passes
/// it, and the standard library refuses such a path. macOS takes the longer address in `sun_len` (a byte, so 252
/// bytes of path at most; docs/design/mac-process-model.md, 6, measured on the VM). Elsewhere, and for a path that
/// fits, the standard library's own.
mod long {
    use std::io;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;

    #[cfg(target_os = "macos")]
    const FITS: usize = 103;

    pub(super) fn bind(path: &Path) -> io::Result<UnixListener> {
        #[cfg(target_os = "macos")]
        if path.as_os_str().len() > FITS {
            use std::os::fd::FromRawFd as _;
            let fd = with_address(path, |fd, address, length| {
                // SAFETY: the address is a `sockaddr_un` laid out as macOS reads it, `length` bytes long.
                if unsafe { libc::bind(fd, address, length) } != 0 || unsafe { libc::listen(fd, 128) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            })?;
            // SAFETY: a listening socket this function made and owns alone.
            return Ok(unsafe { UnixListener::from_raw_fd(fd) });
        }
        UnixListener::bind(path)
    }

    pub(super) fn connect(path: &Path) -> io::Result<UnixStream> {
        #[cfg(target_os = "macos")]
        if path.as_os_str().len() > FITS {
            use std::os::fd::FromRawFd as _;
            let fd = with_address(path, |fd, address, length| {
                // SAFETY: as in `bind`.
                if unsafe { libc::connect(fd, address, length) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            })?;
            // SAFETY: a connected socket this function made and owns alone.
            return Ok(unsafe { UnixStream::from_raw_fd(fd) });
        }
        UnixStream::connect(path)
    }

    /// A new socket, and `work` given it with the address of `path`; the socket closed if `work` fails.
    #[cfg(target_os = "macos")]
    fn with_address(
        path: &Path,
        work: impl FnOnce(libc::c_int, *const libc::sockaddr, libc::socklen_t) -> io::Result<()>,
    ) -> io::Result<libc::c_int> {
        use std::os::unix::ffi::OsStrExt as _;
        let bytes = path.as_os_str().as_bytes();
        // sun_len, sun_family, the path and its NUL.
        let length = 2 + bytes.len() + 1;
        let Ok(sun_len) = u8::try_from(length) else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("the socket's path is {} bytes, past 252", bytes.len())));
        };
        let mut address = [0_u8; 256];
        address[0] = sun_len;
        address[1] = libc::AF_UNIX as u8;
        address[2..2 + bytes.len()].copy_from_slice(bytes);
        // SAFETY: socket and fcntl take plain integers.
        let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: as above, on the socket just made.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        match work(fd, address.as_ptr().cast(), libc::socklen_t::from(sun_len)) {
            Ok(()) => Ok(fd),
            Err(error) => {
                // SAFETY: the socket is this function's, closed once.
                unsafe { libc::close(fd) };
                Err(error)
            }
        }
    }
}

/// Whether the process at the other end is this user's.
pub(crate) fn same_user(stream: &UnixStream) -> bool {
    // SAFETY: getuid has no preconditions and cannot fail.
    let own = unsafe { libc::getuid() };
    stream.peer_cred().is_ok_and(|peer| peer.uid() == own)
}

/// One agent: each line it sends answered in turn, a tool's once it is done, until it closes its end or sends a line
/// too long.
async fn serve(stream: UnixStream, host: &dyn Host, gate: &Mutex<Gate>) {
    let (reading, mut writing) = stream.into_split();
    let mut reading = BufReader::new(reading);
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut reading).take(LONGEST_LINE as u64 + 1).read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if line.len() > LONGEST_LINE {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let Some(answer) = answer(text, host, gate).await else { continue };
        if writing.write_all(format!("{answer}\n").as_bytes()).await.is_err() {
            break;
        }
    }
    let _ = writing.shutdown().await;
}

/// The line answering `line`, none for a notification. The accounts and switches are read as they are now, so a
/// switch turned off refuses the next call of an agent already connected.
pub async fn answer(line: &str, host: &dyn Host, gate: &Mutex<Gate>) -> Option<String> {
    let (seen, others) = host.accounts().await;
    let allowed = Allowed { every_account: others == 0 && !seen.is_empty() };
    match handle(line, allowed, crate::product::VERSION) {
        Handled::Reply(reply) => Some(reply),
        Handled::Call { id, tool, arguments } => {
            let arguments: Value = serde_json::from_str(&arguments).unwrap_or_else(|_| json!({}));
            // The tool's name alone: what it read is the person's, and never logged.
            tracing::debug!(tool = tool.name, "an AI agent's call");
            let answer = match tool.group {
                Group::Read => read::answer(tool, &arguments, &seen, gate).await,
                Group::Interface => host.interface(tool, arguments, &seen, others).await,
            };
            Some(answer.line(&id))
        }
        Handled::Nothing => None,
    }
}
