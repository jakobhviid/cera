//! The request guard (ARCHITECTURE.md, "The request guard"; PRINCIPLES.md, 13): every request an account's session
//! sends to Proton, the SDK's and Cera's own, is asked of it first (`third_party/patches/0015`). It counts them per
//! account, and when one runs away (the same request asked again and again, or one kind of request or the account's
//! whole traffic far above what a person's use makes) it stops that kind of request for a while: the request fails at
//! once with [`Stopped`], unsent, and is never retried or queued by the guard. The stop is logged once and told once
//! ([`Guard::stops`]), for the window to show.
//!
//! Sign-in and sign-out are never stopped: their requests (`/auth/…`) are not counted, and a session with no account
//! yet asks no guard. The one request under `/auth/` that is counted is a fork of the session for Proton Meet's core
//! (`crate::meet::FORKS_PATH`), a person's act, one per meeting.

use std::collections::{HashMap, VecDeque};
use std::hash::{Hash as _, Hasher as _};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_muon::ProtonRequest;
use mail_muon::http::Method;

/// The two windows every count is kept over: a burst is seen in the minute, a slower loop in the ten minutes.
pub const WINDOWS: [Duration; 2] = [Duration::from_secs(60), Duration::from_secs(600)];

/// How many requests may be asked in each of [`WINDOWS`] before the guard stops their kind. Each is far above what
/// the person's own use makes, measured on the fake Proton and with the lab accounts (ARCHITECTURE.md, "The request
/// guard", where the measured counts are).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The same request (its method, path, query and body; a time in its query read to the ten minutes). The event
    /// loop asks the same poll twice a minute, and twenty times in ten; nothing else of normal use asks the same
    /// thing twice in a row, since the stores keep what was asked.
    pub same: [usize; 2],
    /// One kind of request (its method and path, IDs folded: `GET /calendar/v1/{id}/events`). Listing a place
    /// prefetches each conversation on its first page, two requests each, and the SDK moves or labels conversations
    /// one per request, so a thousand moved are a thousand of one kind.
    pub kind: [usize; 2],
    /// Everything the account asks.
    pub total: [usize; 2],
    /// How long a kind stays stopped the first time; each stop of the same kind within an hour of the last doubles
    /// it, up to [`Limits::longest_cool_down`].
    pub cool_down: Duration,
    pub longest_cool_down: Duration,
}

/// The limits Cera runs with (ARCHITECTURE.md, "The request guard").
pub const LIMITS: Limits = Limits {
    same: [30, 100],
    kind: [1200, 5000],
    total: [1800, 8000],
    cool_down: Duration::from_secs(5 * 60),
    longest_cool_down: Duration::from_secs(60 * 60),
};

/// What a stopped request fails with: the kind stopped and the count that stopped it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{PREFIX}{kind}: it was asked {asked} times in {seconds} seconds")]
pub struct Stopped {
    /// The kind of request, IDs folded (`GET /calendar/v1/{id}/events`).
    pub kind: String,
    pub asked: usize,
    pub seconds: u64,
}

const PREFIX: &str = "Cera stopped asking Proton for ";

impl Stopped {
    /// A refusal read back from an error's text: the SDK turns the requests it makes into its own errors with the
    /// guard's error as text alone (`ApiServiceError::UnknownError`).
    pub fn read(text: &str) -> Option<Self> {
        let (_, rest) = text.split_once(PREFIX)?;
        let (kind, rest) = rest.split_once(": it was asked ")?;
        let (asked, rest) = rest.split_once(" times in ")?;
        let seconds: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some(Self { kind: kind.to_owned(), asked: asked.parse().ok()?, seconds: seconds.parse().ok()? })
    }
}

/// Which count stopped a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The same request, again and again.
    Same,
    /// One kind of request, far more than normal use.
    Kind,
    /// The account's whole traffic: its busiest kind was stopped.
    Total,
}

/// A kind of request stopped for an account, told once when it is stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    /// The account, by its Proton user ID.
    pub account: String,
    pub stopped: Stopped,
    pub why: Why,
    /// How long it stays stopped.
    pub cool_down: Duration,
}

impl Stop {
    /// What the window in use says of it, once, as `account` (its label) names the account: the kind, the minutes it
    /// stays stopped and the count that stopped it. The same words in every window on every platform (a toast on
    /// GNOME, a line in the front window on the Mac), since the stop is a runaway in Cera that the person may report.
    pub fn words(&self, account: &str) -> String {
        let minutes = self.cool_down.as_secs().div_ceil(60);
        format!(
            "{account}: Cera stopped asking Proton for {} for {minutes} min ({} requests in {} s, a bug in Cera)",
            self.stopped.kind, self.stopped.asked, self.stopped.seconds
        )
    }
}

/// The highest counts an account has reached, in each of [`WINDOWS`], and the kind each was of (none for the
/// total): what the limits were measured against.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peaks {
    pub same: [(usize, String); 2],
    pub kind: [(usize, String); 2],
    pub total: [usize; 2],
}

/// The guard for every account of one core.
pub struct Guard {
    limits: Limits,
    accounts: Mutex<HashMap<String, Counts>>,
    told: tokio::sync::broadcast::Sender<Stop>,
    stops: Mutex<Vec<Stop>>,
    /// The requests let through and not ended yet, every account's (patch 0031), and a count that changes with each
    /// start and end: what [`crate::settle`] waits on.
    on_their_way: std::sync::atomic::AtomicUsize,
    changes: tokio::sync::watch::Sender<u64>,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guard").field("limits", &self.limits).finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Counts {
    /// Each request seen, by a hash of what makes it the same request.
    same: HashMap<u64, Seen>,
    kinds: HashMap<Arc<str>, Kind>,
    checks: u64,
    peaks: Peaks,
    /// The requests sent since the last line of the log that counted them, by kind, and when that line was.
    tally: HashMap<Arc<str>, usize>,
    tallied: Option<Instant>,
    /// Every request sent while the guard ran, by kind.
    sent: HashMap<Arc<str>, usize>,
}

struct Seen {
    kind: Arc<str>,
    times: VecDeque<Instant>,
}

#[derive(Default)]
struct Kind {
    times: VecDeque<Instant>,
    /// Until when the kind is stopped, and what it fails with until then.
    stopped: Option<(Instant, Stopped)>,
    /// The last stop's cool-down and when it ended, so a stop soon after doubles it.
    last: Option<(Instant, Duration)>,
}

/// How many of `times` (in order) fall within `window` of `now`, and how long ago the first of them was.
fn within(times: &VecDeque<Instant>, now: Instant, window: Duration) -> (usize, Duration) {
    let since = now.checked_sub(window);
    let first = since.map_or(0, |since| times.partition_point(|time| *time < since));
    let span = times.get(first).map_or(Duration::ZERO, |time| now.saturating_duration_since(*time));
    (times.len() - first, span)
}

fn forget_before(times: &mut VecDeque<Instant>, now: Instant) {
    if let Some(since) = now.checked_sub(WINDOWS[1]) {
        while times.front().is_some_and(|time| *time < since) {
            times.pop_front();
        }
    }
}

/// Whether a path segment is a word of Proton's API (`mail`, `v4`, `user-settings`) rather than an ID or a value.
fn is_word(segment: &str) -> bool {
    let version = segment.strip_prefix('v').is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    version || (segment.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) && segment.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
}

/// The kind of a request: its method and path, each ID (or other value in the path) as `{id}`.
pub fn kind_of(method: Method, path: &[String]) -> String {
    let mut kind = format!("{method} ");
    for segment in path {
        kind.push('/');
        kind.push_str(if is_word(segment) { segment } else { "{id}" });
    }
    if path.is_empty() {
        kind.push('/');
    }
    kind
}

/// A query's value as the same request reads it: a time in Unix seconds to the ten minutes, so a range that ends
/// "now" asked again a few seconds later is the same request (the loop of 2026-12-27).
fn value_read(value: &str) -> std::borrow::Cow<'_, str> {
    if value.len() == 10 && value.bytes().all(|b| b.is_ascii_digit()) && let Ok(seconds) = value.parse::<u64>() {
        return (seconds - seconds % 600).to_string().into();
    }
    value.into()
}

/// What makes two requests the same: method, path, query (times read to the ten minutes) and body, hashed.
fn same_key(method: Method, path: &[String], query: &[(String, Option<String>)], body: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    method.hash(&mut hasher);
    path.hash(&mut hasher);
    for (name, value) in query {
        name.hash(&mut hasher);
        value.as_deref().map(value_read).hash(&mut hasher);
    }
    body.hash(&mut hasher);
    hasher.finish()
}

/// Whether `asked` is the fork of a session for Proton Meet's core (`POST /auth/v4/sessions/forks`).
fn is_meet_fork(asked: Asked<'_>) -> bool {
    asked.method == Method::POST && asked.path.iter().map(String::as_str).eq(crate::meet::FORKS_PATH.trim_start_matches('/').split('/'))
}

/// What a request is to the guard.
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    pub method: Method,
    pub path: &'a [String],
    pub query: &'a [(String, Option<String>)],
    pub body: &'a [u8],
}

impl<'a> Asked<'a> {
    pub fn of(request: &'a ProtonRequest) -> Self {
        Self { method: request.get_method(), path: request.get_path(), query: request.get_query(), body: request.get_body() }
    }
}

impl Guard {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            accounts: Mutex::default(),
            told: tokio::sync::broadcast::channel(16).0,
            stops: Mutex::default(),
            on_their_way: std::sync::atomic::AtomicUsize::new(0),
            changes: tokio::sync::watch::Sender::new(0),
        }
    }

    /// How many requests the guard let through that have not ended yet: sent and not answered, every account's.
    pub fn on_their_way(&self) -> usize {
        self.on_their_way.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Follows every request's start and end.
    pub fn watch_on_their_way(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn on_its_way(&self, started: bool) {
        use std::sync::atomic::Ordering;
        if started {
            self.on_their_way.fetch_add(1, Ordering::SeqCst);
        } else {
            self.on_their_way.fetch_sub(1, Ordering::SeqCst);
        }
        self.changes.send_modify(|changes| *changes = changes.wrapping_add(1));
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Each stop from now on, as it is made. A receiver that falls behind misses the oldest.
    pub fn stops(&self) -> tokio::sync::broadcast::Receiver<Stop> {
        self.told.subscribe()
    }

    /// Every stop made so far.
    pub fn stops_made(&self) -> Vec<Stop> {
        self.stops.lock().expect("the stops").clone()
    }

    /// The highest counts `account` has reached.
    pub fn peaks(&self, account: &str) -> Peaks {
        self.accounts.lock().expect("the counts").get(account).map(|counts| counts.peaks.clone()).unwrap_or_default()
    }

    /// Counts the request `asked` of `account` at `now`, and refuses it if its kind is stopped or it stops it.
    pub fn check_at(&self, account: &str, asked: Asked<'_>, now: Instant) -> Result<(), Stopped> {
        // Signing in and out, and the session's refresh: never stopped, so never counted. A fork for Proton Meet's core
        // (`crate::meet`) is a person's act, one per meeting, and is counted as any other request.
        if asked.path.first().is_some_and(|first| first == "auth") && !is_meet_fork(asked) {
            return Ok(());
        }
        let kind = kind_of(asked.method, asked.path);
        let (stop, report) = {
            let mut accounts = self.accounts.lock().expect("the counts");
            let counts = accounts.entry(account.to_owned()).or_default();
            let stop = counts.check(&self.limits, asked, now)?;
            let refused = stop.as_ref().is_some_and(|stop| stop.stopped.kind == kind);
            let report = if refused { None } else { counts.sent(&kind, now) };
            (stop, report)
        };
        if let Some(report) = report {
            // Once a minute at most while the account asks Proton anything, and never while it asks nothing: no timer.
            tracing::info!(account, requests = %report, "requests sent to Proton in the last minute or more, by kind");
        }
        let Some(mut stop) = stop else { return Ok(()) };
        account.clone_into(&mut stop.account);
        self.tell(&stop);
        if stop.stopped.kind == kind { Err(stop.stopped) } else { Ok(()) }
    }

    /// Every request `account` has sent while the guard ran, by kind, the most asked first: what `cera-dev
    /// --requests` prints, and what the lab checks watch.
    pub fn sent(&self, account: &str) -> Vec<(String, usize)> {
        let accounts = self.accounts.lock().expect("the counts");
        let mut sent: Vec<(String, usize)> = accounts
            .get(account)
            .map(|counts| counts.sent.iter().map(|(kind, count)| (kind.to_string(), *count)).collect())
            .unwrap_or_default();
        sent.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        sent
    }

    /// The accounts the guard has counted requests of.
    pub fn accounts(&self) -> Vec<String> {
        let mut accounts: Vec<String> = self.accounts.lock().expect("the counts").keys().cloned().collect();
        accounts.sort();
        accounts
    }

    fn tell(&self, stop: &Stop) {
        tracing::warn!(
            account = %stop.account,
            kind = %stop.stopped.kind,
            asked = stop.stopped.asked,
            seconds = stop.stopped.seconds,
            why = ?stop.why,
            cool_down = ?stop.cool_down,
            "the request guard stopped a kind of request: it was asked far more often than a person's use asks"
        );
        self.stops.lock().expect("the stops").push(stop.clone());
        let _ = self.told.send(stop.clone());
    }
}

impl Counts {
    /// Counts a request sent; the line for the log when a minute has passed since the last one: each kind and its
    /// count since, the most asked first.
    fn sent(&mut self, kind: &str, now: Instant) -> Option<String> {
        let kind: Arc<str> = self.kinds.get_key_value(kind).map_or_else(|| kind.into(), |(name, _)| Arc::clone(name));
        *self.sent.entry(Arc::clone(&kind)).or_default() += 1;
        *self.tally.entry(kind).or_default() += 1;
        let since = *self.tallied.get_or_insert(now);
        if now.saturating_duration_since(since) < WINDOWS[0] {
            return None;
        }
        self.tallied = Some(now);
        let mut tally: Vec<(Arc<str>, usize)> = self.tally.drain().collect();
        tally.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Some(tally.iter().map(|(kind, count)| format!("{count} {kind}")).collect::<Vec<_>>().join(", "))
    }

    /// Counts the request; a stop made by it, or the refusal of a kind stopped already.
    fn check(&mut self, limits: &Limits, asked: Asked<'_>, now: Instant) -> Result<Option<Stop>, Stopped> {
        let kind: Arc<str> = kind_of(asked.method, asked.path).into();
        let entry = self.kinds.entry(Arc::clone(&kind)).or_default();
        if let Some((until, stopped)) = &entry.stopped {
            if now < *until {
                return Err(stopped.clone());
            }
            entry.stopped = None;
        }
        entry.times.push_back(now);
        forget_before(&mut entry.times, now);
        let kind_counts = WINDOWS.map(|window| within(&entry.times, now, window));

        let same = self.same.entry(same_key(asked.method, asked.path, asked.query, asked.body)).or_insert_with(|| Seen { kind: Arc::clone(&kind), times: VecDeque::new() });
        same.times.push_back(now);
        forget_before(&mut same.times, now);
        let same_counts = WINDOWS.map(|window| within(&same.times, now, window));

        let mut total = [(0, Duration::ZERO); 2];
        for counted in self.kinds.values().filter(|counted| counted.stopped.is_none()) {
            for (at, window) in WINDOWS.iter().enumerate() {
                let (count, span) = within(&counted.times, now, *window);
                total[at] = (total[at].0 + count, total[at].1.max(span));
            }
        }

        self.checks += 1;
        if self.checks.is_multiple_of(1024) {
            self.same.retain(|_, seen| {
                forget_before(&mut seen.times, now);
                !seen.times.is_empty()
            });
        }
        self.note_peaks(limits, &kind, same_counts, kind_counts, total);

        for at in 0..WINDOWS.len() {
            if same_counts[at].0 > limits.same[at] {
                return Ok(Some(self.stop(limits, &kind, Why::Same, same_counts[at], now)));
            }
            if kind_counts[at].0 > limits.kind[at] {
                return Ok(Some(self.stop(limits, &kind, Why::Kind, kind_counts[at], now)));
            }
            if total[at].0 > limits.total[at] {
                let window = WINDOWS[at];
                let busiest = self
                    .kinds
                    .iter()
                    .filter(|(_, counted)| counted.stopped.is_none())
                    .max_by_key(|(_, counted)| within(&counted.times, now, window).0)
                    .map(|(name, _)| Arc::clone(name))
                    .unwrap_or(kind);
                return Ok(Some(self.stop(limits, &busiest, Why::Total, total[at], now)));
            }
        }
        Ok(None)
    }

    /// Keeps the highest counts, and logs once when one first passes half its limit, so a limit that normal use
    /// comes near shows in the log before it stops anything.
    fn note_peaks(&mut self, limits: &Limits, kind: &Arc<str>, same: [(usize, Duration); 2], of_kind: [(usize, Duration); 2], total: [(usize, Duration); 2]) {
        let half = |before: usize, now: usize, limit: usize| before <= limit / 2 && now > limit / 2;
        for at in 0..WINDOWS.len() {
            let window = WINDOWS[at].as_secs();
            if same[at].0 > self.peaks.same[at].0 {
                if half(self.peaks.same[at].0, same[at].0, limits.same[at]) {
                    tracing::info!(%kind, asked = same[at].0, window, "the same request passed half the guard's limit");
                }
                self.peaks.same[at] = (same[at].0, kind.to_string());
            }
            if of_kind[at].0 > self.peaks.kind[at].0 {
                if half(self.peaks.kind[at].0, of_kind[at].0, limits.kind[at]) {
                    tracing::info!(%kind, asked = of_kind[at].0, window, "a kind of request passed half the guard's limit");
                }
                self.peaks.kind[at] = (of_kind[at].0, kind.to_string());
            }
            if half(self.peaks.total[at], total[at].0, limits.total[at]) {
                tracing::info!(asked = total[at].0, window, "an account's requests passed half the guard's limit");
            }
            self.peaks.total[at] = self.peaks.total[at].max(total[at].0);
        }
    }

    /// Stops `kind` for its cool-down, forgetting its counts, so it starts afresh once the cool-down is over.
    fn stop(&mut self, limits: &Limits, kind: &Arc<str>, why: Why, (asked, span): (usize, Duration), now: Instant) -> Stop {
        let entry = self.kinds.entry(Arc::clone(kind)).or_default();
        let cool_down = match entry.last {
            Some((ended, last)) if now.saturating_duration_since(ended) < Duration::from_secs(3600) => (last * 2).min(limits.longest_cool_down),
            _ => limits.cool_down,
        };
        let stopped = Stopped { kind: kind.to_string(), asked, seconds: span.as_secs().max(1) };
        entry.stopped = Some((now + cool_down, stopped.clone()));
        entry.last = Some((now + cool_down, cool_down));
        entry.times.clear();
        self.same.retain(|_, seen| seen.kind != *kind);
        Stop { account: String::new(), stopped, why, cool_down }
    }
}

impl mail_api_session::session::RequestGuard for Guard {
    fn check(&self, account: &str, request: &ProtonRequest) -> mail_muon::Result<()> {
        self.check_at(account, Asked::of(request), Instant::now()).map_err(mail_muon::Error::other)?;
        self.on_its_way(true);
        Ok(())
    }

    /// A request let through has ended (patch 0031).
    fn ended(&self, _account: &str) {
        self.on_its_way(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Limits = Limits {
        same: [3, 5],
        kind: [6, 10],
        total: [8, 12],
        cool_down: Duration::from_secs(300),
        longest_cool_down: Duration::from_secs(3600),
    };

    fn path(text: &str) -> Vec<String> {
        text.trim_start_matches('/').split('/').map(str::to_owned).collect()
    }

    fn query(pairs: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
        pairs.iter().map(|(name, value)| ((*name).to_owned(), Some((*value).to_owned()))).collect()
    }

    /// Asks `guard` for a `GET` of `at` with `pairs`, `seconds` after `start`.
    fn ask(guard: &Guard, account: &str, at: &str, pairs: &[(&str, &str)], start: Instant, seconds: u64) -> Result<(), Stopped> {
        let (path, query) = (path(at), query(pairs));
        let asked = Asked { method: Method::GET, path: &path, query: &query, body: &[] };
        guard.check_at(account, asked, start + Duration::from_secs(seconds))
    }

    #[test]
    fn ids_are_folded_and_words_kept() {
        let kind = |at: &str| kind_of(Method::GET, &path(at));
        assert_eq!(kind("/calendar/v1/Zx9_aB-c3dE==/events"), "GET /calendar/v1/{id}/events");
        assert_eq!(kind("/calendar/v1/user-settings"), "GET /calendar/v1/user-settings");
        assert_eq!(kind("/mail/v4/messages/5"), "GET /mail/v4/messages/{id}", "a system label's number");
        assert_eq!(kind("/core/v4/keys/jane@example.com"), "GET /core/v4/keys/{id}", "an address is never a word");
        assert_eq!(kind("/core/v6/events/latest"), "GET /core/v6/events/latest");
    }

    #[test]
    fn a_time_in_the_query_is_read_to_the_ten_minutes() {
        let key = |end: &str| same_key(Method::GET, &path("/calendar/v1/c/events"), &query(&[("Start", "1798700000"), ("End", end)]), &[]);
        assert_eq!(key("1798761600"), key("1798761605"), "a range ending a few seconds later is the same request");
        assert_ne!(key("1798761600"), key("1799366400"), "a week later is another");
        let words = |word: &str| same_key(Method::GET, &path("/mail/v4/messages"), &query(&[("Keyword", word)]), &[]);
        assert_ne!(words("lab"), words("labs"));
        let body = |body: &[u8]| same_key(Method::PUT, &path("/mail/v4/conversations/label"), &[], body);
        assert_ne!(body(b"{\"IDs\":[\"a\"]}"), body(b"{\"IDs\":[\"b\"]}"), "a move of another conversation is another");
    }

    #[test]
    fn the_same_request_again_and_again_stops_its_kind_for_a_while() {
        let (guard, start) = (Guard::new(SMALL), Instant::now());
        let mut told = guard.stops();
        let range = [("Start", "1798700000"), ("End", "1798761600")];
        for second in 0..3 {
            assert_eq!(ask(&guard, "a", "/calendar/v1/c1/events", &range, start, second), Ok(()));
        }
        let stopped = ask(&guard, "a", "/calendar/v1/c1/events", &range, start, 3).expect_err("the fourth in a minute");
        assert_eq!(stopped, Stopped { kind: "GET /calendar/v1/{id}/events".into(), asked: 4, seconds: 3 });
        assert_eq!(stopped.to_string(), "Cera stopped asking Proton for GET /calendar/v1/{id}/events: it was asked 4 times in 3 seconds");
        // The whole kind, another calendar too, until the cool-down is over; other kinds go on.
        assert_eq!(ask(&guard, "a", "/calendar/v1/c2/events", &[], start, 10), Err(stopped.clone()));
        assert_eq!(ask(&guard, "a", "/mail/v4/messages", &[], start, 10), Ok(()));
        assert_eq!(ask(&guard, "b", "/calendar/v1/c1/events", &range, start, 10), Ok(()), "each account is counted alone");
        let stop = told.try_recv().expect("told once");
        assert_eq!((stop.account.as_str(), stop.why, stop.cool_down), ("a", Why::Same, Duration::from_secs(300)));
        assert!(told.try_recv().is_err(), "a refusal is not told again");
        assert_eq!(guard.stops_made().len(), 1);
        assert_eq!(ask(&guard, "a", "/calendar/v1/c1/events", &range, start, 303), Ok(()), "counted afresh after the cool-down");
        for second in 304..306 {
            assert_eq!(ask(&guard, "a", "/calendar/v1/c1/events", &range, start, second), Ok(()));
        }
        let again = told.try_recv();
        assert!(again.is_err(), "nothing more told: {again:?}");
        assert!(ask(&guard, "a", "/calendar/v1/c1/events", &range, start, 306).is_err(), "and stopped again");
        assert_eq!(told.try_recv().expect("told").cool_down, Duration::from_secs(600), "for twice as long, soon after the last");
    }

    #[test]
    fn a_slower_loop_is_stopped_in_the_ten_minutes() {
        let (guard, start) = (Guard::new(SMALL), Instant::now());
        for at in 0..5 {
            assert_eq!(ask(&guard, "a", "/core/v6/events/e1", &[], start, at * 61), Ok(()), "never three in a minute");
        }
        let stopped = ask(&guard, "a", "/core/v6/events/e1", &[], start, 5 * 61).expect_err("the sixth in ten minutes");
        assert_eq!((stopped.asked, stopped.seconds), (6, 305));
    }

    #[test]
    fn one_kind_far_above_normal_use_is_stopped() {
        let (guard, start) = (Guard::new(SMALL), Instant::now());
        for n in 0..6 {
            assert_eq!(ask(&guard, "a", &format!("/mail/v4/messages/m{n}"), &[], start, n), Ok(()));
        }
        assert!(ask(&guard, "a", "/mail/v4/messages/m6", &[], start, 6).is_err(), "seven bodies in a minute");
        assert_eq!(guard.stops_made()[0].why, Why::Kind);
    }

    #[test]
    fn the_whole_traffic_far_above_normal_use_stops_its_busiest_kind() {
        let (guard, start) = (Guard::new(SMALL), Instant::now());
        for n in 0..5 {
            assert_eq!(ask(&guard, "a", &format!("/mail/v4/messages/m{n}"), &[], start, 0), Ok(()));
        }
        for n in 0..3 {
            assert_eq!(ask(&guard, "a", &format!("/mail/v4/conversations/c{n}"), &[], start, 1), Ok(()));
        }
        // The ninth in the minute: the busiest kind stops, and this one, of another kind, goes.
        assert_eq!(ask(&guard, "a", "/core/v4/users", &[], start, 2), Ok(()));
        let stop = &guard.stops_made()[0];
        assert_eq!((stop.why, stop.stopped.kind.as_str(), stop.stopped.asked), (Why::Total, "GET /mail/v4/messages/{id}", 9));
        assert!(ask(&guard, "a", "/mail/v4/messages/m9", &[], start, 3).is_err());
        assert_eq!(ask(&guard, "a", "/mail/v4/conversations/c9", &[], start, 3), Ok(()), "the rest is under the limit without it");
    }

    #[test]
    fn signing_in_and_out_is_never_counted() {
        let (guard, start) = (Guard::new(SMALL), Instant::now());
        for _ in 0..50 {
            assert_eq!(ask(&guard, "a", "/auth/v4/refresh", &[], start, 0), Ok(()));
            assert_eq!(ask(&guard, "a", "/auth/v4/sessions/forks/sel", &[], start, 0), Ok(()));
        }
        assert_eq!(guard.peaks("a"), Peaks::default());
    }

    #[test]
    fn the_peaks_are_kept() {
        let (guard, start) = (Guard::new(LIMITS), Instant::now());
        for n in 0..4 {
            ask(&guard, "a", "/core/v6/events/e1", &[], start, n).expect("asked");
        }
        ask(&guard, "a", "/mail/v4/messages/m1", &[], start, 5).expect("asked");
        let peaks = guard.peaks("a");
        assert_eq!(peaks.same[0], (4, "GET /core/v6/events/{id}".to_owned()));
        assert_eq!(peaks.total, [5, 5]);
    }

    #[test]
    fn what_was_sent_is_counted_by_kind_and_a_refusal_is_not() {
        let (guard, start) = (Guard::new(SMALL), Instant::now());
        for second in 0..5 {
            let _ = ask(&guard, "a", "/core/v6/events/e1", &[], start, second);
        }
        ask(&guard, "a", "/mail/v4/messages/m1", &[], start, 6).expect("asked");
        ask(&guard, "a", "/auth/v4/refresh", &[], start, 6).expect("asked");
        // Three sent and the fourth refused: the fifth is refused as stopped, and nothing refused was sent.
        assert_eq!(guard.sent("a"), [("GET /core/v6/events/{id}".to_owned(), 3), ("GET /mail/v4/messages/{id}".to_owned(), 1)]);
        assert_eq!(guard.accounts(), ["a"]);
        assert!(guard.sent("b").is_empty());
    }

    #[test]
    fn a_refusal_is_read_back_from_the_sdks_words() {
        let stopped = Stopped { kind: "GET /calendar/v1/{id}/events".into(), asked: 31, seconds: 12 };
        let muon = mail_muon::Error::other(stopped.clone());
        let api = mail_api_shared::ApiServiceError::from(muon);
        assert_eq!(Stopped::read(&api.to_string()), Some(stopped.clone()));
        assert_eq!(crate::problem::Problem::of(&api), Some(crate::problem::Problem::Stopped(stopped.clone())));
        let own = mail_muon::Error::other(stopped.clone());
        assert_eq!(crate::problem::Problem::of(&own), Some(crate::problem::Problem::Stopped(stopped)), "Cera's own request");
        assert_eq!(Stopped::read("Proton refused (2001): no"), None);
    }
}
