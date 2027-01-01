//! The DAV server's HTTP: one listener on the loopback interface for every account the person turned it on for, the
//! credentials of a request choosing the account (ARCHITECTURE.md, "The local CalDAV and CardDAV server", which has
//! the security model this follows).
//!
//! - **Loopback only**: bound to `127.0.0.1` and `[::1]` and no other address, and a peer from elsewhere is closed
//!   at once all the same. A fixed port: once one has been used it is the only one (something else on it is said,
//!   never moved from in silence); the first time, [`DEFAULT_PORT`] or the next free of a few.
//! - **A browser cannot reach it**: the `Host` must be a loopback name (DNS rebinding), and a request with an
//!   `Origin` or a cross-site `Sec-Fetch-Site` is refused (a page's script; no DAV client sends them).
//! - **Each account's own credentials**, by HTTP Basic or Digest ([`super::digest`], for macOS's own client, which
//!   sends no password by Basic over http), compared with every account's in constant time; right ones are always
//!   served, and each wrong one waits [`WRONG_WAIT`] for its 401, a few at a time ([`WRONG_AT_ONCE`]).
//! - **Limits**: a request's head, its body ([`super::handler::MAX_ITEM`] for an item, less for XML), how long each
//!   may take, and how many connections at once.
//! - **Nothing of a request in the log**: not its credentials, path, names, contents or tokens; only its method and
//!   the status answered.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use http_body_util::{BodyExt as _, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderMap, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use super::credentials::{Check, Credentials, basic};
use super::digest::{Given, Nonce, Nonces};
use super::handler::{self, Handler, MAX_ITEM, Request, Response};
use super::{Backend, DavError};

/// The port the server listens on, unless it is taken.
pub const DEFAULT_PORT: u16 = 8232;
/// How many ports after [`DEFAULT_PORT`] are tried when it is taken.
const FALLBACKS: u16 = 9;
/// The largest XML body a client may send (a `PROPFIND`, a `REPORT` of many hrefs).
const MAX_XML: usize = 1 << 20;
/// The largest request head.
const MAX_HEAD: usize = 16 << 10;
/// How long a request's head and its body may take to arrive.
const HEAD_TIME: Duration = Duration::from_secs(10);
const BODY_TIME: Duration = Duration::from_secs(30);
/// How many connections at once: DAV clients open one or two each.
const CONNECTIONS: usize = 32;
/// How long a request with wrong credentials waits for its 401: a guess a second, whatever a client sends. Right ones
/// never wait, so a client left on an old password slows no other.
pub const WRONG_WAIT: Duration = Duration::from_secs(1);
/// How many requests with wrong credentials wait at once; others wait their turn.
pub const WRONG_AT_ONCE: usize = 4;

/// The URL to give a client, for Preferences: discovery leads from it to the account's calendars and contacts.
pub fn url(port: u16) -> String {
    format!("http://localhost:{port}/dav/")
}

/// The accounts the server serves now, each with the check of its credentials and its backend. Changed while the
/// server runs: an account turned on or off, its password made anew, an account signed out.
#[derive(Default)]
pub struct Registry {
    accounts: RwLock<Vec<Served>>,
}

#[derive(Clone)]
struct Served {
    user_id: String,
    /// The principal's path segment, a tag of the user ID that names nothing.
    tag: String,
    check: Check,
    backend: Arc<dyn Backend>,
}

impl Registry {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Serves `user_id` with `credentials` through `backend`, in place of what it was served with before.
    pub fn serve(&self, user_id: &str, credentials: &Credentials, backend: Arc<dyn Backend>) {
        let served = Served { user_id: user_id.to_owned(), tag: account_tag(user_id), check: credentials.check(), backend };
        let mut accounts = self.accounts.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        accounts.retain(|account| account.user_id != user_id);
        accounts.push(served);
    }

    /// Serves `user_id` no more: its next request is not signed in.
    pub fn stop_serving(&self, user_id: &str) {
        self.accounts.write().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|account| account.user_id != user_id);
    }

    pub fn serves(&self, user_id: &str) -> bool {
        self.accounts.read().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|account| account.user_id == user_id)
    }

    pub fn is_empty(&self) -> bool {
        self.accounts.read().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty()
    }

    /// The account whose credentials these are. Every account's are compared, whichever matches, so how long it takes
    /// says nothing of which or whether.
    fn signed_in(&self, username: &str, password: &str) -> Option<Served> {
        let accounts = self.accounts.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut found = None;
        for account in accounts.iter() {
            if account.check.matches(username, password) && found.is_none() {
                found = Some(account.clone());
            }
        }
        found
    }

    /// The account whose Digest response this is, every account's compared as in [`Self::signed_in`].
    fn signed_in_by_digest(&self, given: &Given, method: &str) -> Option<Served> {
        let accounts = self.accounts.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut found = None;
        for account in accounts.iter() {
            if account.check.answers(given, method) && found.is_none() {
                found = Some(account.clone());
            }
        }
        found
    }
}

/// An account's principal's path segment.
pub fn account_tag(user_id: &str) -> String {
    super::tag("account", user_id)
}

struct Shared {
    registry: Arc<Registry>,
    port: u16,
    wrong: Semaphore,
    nonces: Nonces,
}

/// The server running: it stops when dropped.
pub struct DavServer {
    port: u16,
    addresses: Vec<SocketAddr>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for DavServer {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Binds `port` on both loopback addresses, or on IPv4's alone where the computer has no IPv6.
async fn bind(port: u16) -> std::io::Result<Vec<TcpListener>> {
    let v4 = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)).await?;
    let bound = v4.local_addr()?.port();
    match TcpListener::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), bound)).await {
        Ok(v6) => Ok(vec![v4, v6]),
        Err(error) if matches!(error.kind(), std::io::ErrorKind::AddrNotAvailable | std::io::ErrorKind::Unsupported) => Ok(vec![v4]),
        Err(error) => Err(error),
    }
}

impl DavServer {
    /// Starts serving `registry` on the loopback interface: on `remembered`, the port used before, and no other (apps
    /// are set up for it: another program holding it now may be one listening for their credentials, and moving on
    /// in silence would leave it them); with none remembered, on [`DEFAULT_PORT`] or one of the few after it.
    pub async fn start(registry: Arc<Registry>, remembered: Option<u16>) -> std::io::Result<Self> {
        match remembered.filter(|port| *port != 0) {
            Some(port) => Self::start_on(registry, &[port]).await,
            None => Self::start_on(registry, &(0..=FALLBACKS).map(|step| DEFAULT_PORT + step).collect::<Vec<_>>()).await,
        }
    }

    /// Starts on the first of `ports` free on both loopback addresses (`0` for any, in tests).
    pub async fn start_on(registry: Arc<Registry>, ports: &[u16]) -> std::io::Result<Self> {
        let mut last = std::io::Error::new(std::io::ErrorKind::AddrInUse, "no port to listen on");
        for &port in ports {
            // Any port: the IPv6 one may be taken where the IPv4 one was not; a few tries.
            for _ in 0..if port == 0 { 5 } else { 1 } {
                match bind(port).await {
                    Ok(listeners) => return Self::serve(registry, listeners),
                    Err(error) => last = error,
                }
            }
        }
        Err(last)
    }

    fn serve(registry: Arc<Registry>, listeners: Vec<TcpListener>) -> std::io::Result<Self> {
        let addresses = listeners.iter().map(TcpListener::local_addr).collect::<std::io::Result<Vec<_>>>()?;
        let port = addresses[0].port();
        let shared = Arc::new(Shared { registry, port, wrong: Semaphore::new(WRONG_AT_ONCE), nonces: Nonces::default() });
        let connections = Arc::new(Semaphore::new(CONNECTIONS));
        let tasks = listeners.into_iter().map(|listener| tokio::spawn(accept(listener, shared.clone(), connections.clone()))).collect();
        tracing::info!(port, "the local DAV server listens on the loopback interface");
        Ok(DavServer { port, addresses, tasks })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The addresses listened on: loopback ones only.
    pub fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    pub fn url(&self) -> String {
        url(self.port)
    }
}

/// Accepts connections until stopped; each connection is a task of its own, held here, so stopping the server (its
/// tasks aborted) ends every connection with it.
async fn accept(listener: TcpListener, shared: Arc<Shared>, connections: Arc<Semaphore>) {
    let mut open = tokio::task::JoinSet::new();
    loop {
        while open.try_join_next().is_some() {}
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::debug!("the local DAV server could not accept a connection: {}", error.kind());
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(permit) = connections.clone().try_acquire_owned() else {
            tracing::debug!("the local DAV server has as many connections as it takes");
            continue;
        };
        let shared = shared.clone();
        open.spawn(async move {
            connection(stream, shared).await;
            drop(permit);
        });
    }
}

async fn connection(stream: TcpStream, shared: Arc<Shared>) {
    let service = service_fn(move |request: hyper::Request<Incoming>| {
        let shared = shared.clone();
        async move { Ok::<_, Infallible>(shared.answer(request).await) }
    });
    let mut builder = http1::Builder::new();
    builder.timer(TokioTimer::new()).header_read_timeout(HEAD_TIME).max_buf_size(MAX_HEAD);
    if let Err(error) = builder.serve_connection(TokioIo::new(stream), service).await {
        tracing::debug!("a connection to the local DAV server ended: {}", if error.is_timeout() { "it took too long" } else { "it broke off" });
    }
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_owned)
}

/// Whether `host`, a `Host` header, names this computer's loopback on `port`.
pub fn loopback_host(host: &str, port: u16) -> bool {
    let host = host.trim();
    let (name, given) = if let Some(rest) = host.strip_prefix('[') {
        let Some((inside, after)) = rest.split_once(']') else { return false };
        (format!("[{inside}]"), after.strip_prefix(':'))
    } else {
        match host.rsplit_once(':') {
            Some((name, given)) => (name.to_owned(), Some(given)),
            None => (host.to_owned(), None),
        }
    };
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix('.').unwrap_or(&name);
    let loopback = matches!(name, "localhost" | "127.0.0.1" | "[::1]") || name.ends_with(".localhost");
    let port_ok = match given {
        None => port == 80,
        Some(given) => given.parse::<u16>().is_ok_and(|given| given == port),
    };
    loopback && port_ok
}

/// Why a request is refused before its credentials are looked at, if it is: one from a browser's page, or for a
/// name that is not this computer's.
pub fn refused_before(headers: &HeaderMap, port: u16) -> Option<(u16, &'static str)> {
    match header(headers, "host") {
        Some(host) if loopback_host(&host, port) => {}
        _ => return Some((421, "The Host is not this computer")),
    }
    if headers.contains_key("origin") {
        return Some((403, "A web page may not use this server"));
    }
    if header(headers, "sec-fetch-site").is_some_and(|site| !site.eq_ignore_ascii_case("none")) {
        return Some((403, "A web page may not use this server"));
    }
    None
}

fn plain(status: u16, text: &str) -> Response {
    Response { status, headers: vec![("Content-Type", "text/plain; charset=utf-8".to_owned())], body: format!("{text}\n") }
}

impl Shared {
    async fn answer(&self, request: hyper::Request<Incoming>) -> hyper::Response<Full<Bytes>> {
        let method = request.method().as_str().to_owned();
        let response = self.respond(request).await;
        tracing::debug!(method, status = response.status, "the local DAV server answered");
        into_http(response)
    }

    async fn respond(&self, request: hyper::Request<Incoming>) -> Response {
        let (parts, body) = request.into_parts();
        if let Some((status, why)) = refused_before(&parts.headers, self.port) {
            return plain(status, why);
        }
        let path = parts.uri.path().to_owned();
        let method = parts.method.as_str().to_ascii_uppercase();
        // RFC 6764: the well-known names lead to the root, from which the principal is found.
        if matches!(path.trim_end_matches('/'), "/.well-known/caldav" | "/.well-known/carddav") {
            return Response { status: 301, headers: vec![("Location", "/dav/".to_owned())], body: String::new() };
        }
        // Some clients ask what is spoken before they sign in.
        if method == "OPTIONS" {
            return handler::options();
        }
        let authorization = header(&parts.headers, "authorization");
        let now = std::time::SystemTime::now();
        let mut stale = false;
        let account = match authorization.as_deref() {
            None => None,
            Some(value) => match (basic(value), Given::parse(value)) {
                (Some((username, password)), _) => self.registry.signed_in(&username, &password),
                (None, Some(given)) => {
                    let uri = parts.uri.path_and_query().map_or(path.as_str(), |it| it.as_str());
                    let nonce = self.nonces.check(&given.nonce, now);
                    let account = (given.is_for(uri) && nonce != Nonce::Forged)
                        .then(|| self.registry.signed_in_by_digest(&given, &method))
                        .flatten();
                    // Right but old: asked again at once with a fresh nonce, which a client answers unasked.
                    stale = account.is_some() && nonce == Nonce::Stale;
                    account.filter(|_| !stale)
                }
                (None, None) => None,
            },
        };
        let Some(account) = account else {
            if authorization.is_some() && !stale {
                // Wrong: answered after a while, a few at a time, so guessing goes at a guess a second.
                let _turn = self.wrong.acquire().await;
                tokio::time::sleep(WRONG_WAIT).await;
                tracing::info!("the local DAV server refused a wrong username or password");
            }
            let mut answer = plain(401, "Sign in with the username and password Cera gives");
            // Digest first: a client that takes either uses the first it knows, and macOS's takes only Digest here.
            answer.headers.push(("WWW-Authenticate", self.nonces.challenge(now, stale)));
            answer.headers.push(("WWW-Authenticate", "Basic realm=\"Cera\", charset=\"UTF-8\"".to_owned()));
            return answer;
        };
        let limit = if method == "PUT" { MAX_ITEM } else { MAX_XML };
        let declared = header(&parts.headers, "content-length").and_then(|length| length.trim().parse::<usize>().ok());
        if declared.is_some_and(|length| length > limit) {
            return Response::from_error(&DavError::TooLarge, &account.tag);
        }
        let body = match tokio::time::timeout(BODY_TIME, Limited::new(body, limit).collect()).await {
            Ok(Ok(collected)) => collected.to_bytes().to_vec(),
            Ok(Err(error)) if error.is::<http_body_util::LengthLimitError>() => return Response::from_error(&DavError::TooLarge, &account.tag),
            Ok(Err(_)) => return plain(400, "The body did not arrive whole"),
            Err(_) => return plain(408, "The body took too long"),
        };
        let request = Request {
            method,
            path,
            depth: header(&parts.headers, "depth"),
            if_match: header(&parts.headers, "if-match"),
            if_none_match: header(&parts.headers, "if-none-match"),
            content_type: header(&parts.headers, "content-type"),
            body,
        };
        Handler { backend: account.backend.as_ref(), account: &account.tag }.handle(request).await
    }
}

fn into_http(response: Response) -> hyper::Response<Full<Bytes>> {
    let mut http = hyper::Response::new(Full::new(Bytes::from(response.body)));
    *http.status_mut() = hyper::StatusCode::from_u16(response.status).unwrap_or(hyper::StatusCode::INTERNAL_SERVER_ERROR);
    let headers = http.headers_mut();
    for (name, value) in response.headers {
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.append(name, value);
        }
    }
    headers.insert("X-Content-Type-Options", HeaderValue::from_static("nosniff"));
    headers.insert("Cache-Control", HeaderValue::from_static("no-store"));
    http
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_hosts_on_our_port_are_this_computer() {
        for host in ["localhost:8232", "127.0.0.1:8232", "[::1]:8232", "LOCALHOST:8232", "localhost.:8232", "cera.localhost:8232"] {
            assert!(loopback_host(host, 8232), "{host}");
        }
        for host in ["localhost:8233", "evil.example:8232", "127.0.0.2:8232", "[::2]:8232", "localhost.evil.example:8232", "", "[::1", "localhost:x"] {
            assert!(!loopback_host(host, 8232), "{host}");
        }
        assert!(loopback_host("localhost", 80) && !loopback_host("localhost", 8232));
    }

    #[test]
    fn a_browsers_request_is_refused_and_a_clients_is_not() {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("localhost:8232"));
        assert_eq!(refused_before(&headers, 8232), None);
        headers.insert("sec-fetch-site", HeaderValue::from_static("none"));
        assert_eq!(refused_before(&headers, 8232), None, "typed into the address bar");
        headers.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert_eq!(refused_before(&headers, 8232).map(|(status, _)| status), Some(403));
        headers.remove("sec-fetch-site");
        headers.insert("origin", HeaderValue::from_static("http://localhost:8232"));
        assert_eq!(refused_before(&headers, 8232).map(|(status, _)| status), Some(403), "even a page of its own name");
        let mut rebound = HeaderMap::new();
        rebound.insert("host", HeaderValue::from_static("attacker.example:8232"));
        assert_eq!(refused_before(&rebound, 8232).map(|(status, _)| status), Some(421));
        assert_eq!(refused_before(&HeaderMap::new(), 8232).map(|(status, _)| status), Some(421));
    }
}
