//! Every request Meet sends for one account, counted, and refused past a limit (AGENTS.md: never more requests than
//! the person's own use). The core asks before each of its own (`App::set_request_observer`, Cera's patch
//! `meet/0006`), the glue before each it sends itself; what `muon` sends on its own (a token's refresh) is noted where
//! it is seen, and counts toward the limits too, though it cannot be refused.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How many requests Meet may send for one account: in any minute, and in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub per_minute: usize,
    pub total: usize,
}

impl Limits {
    /// A join and a leave take about twenty (docs/design/meet-native-spike.md, "MN1"); a minute in a meeting asks
    /// for nothing but the MLS socket's pings. These leave room for a rejoin, never for a loop.
    pub const JOIN: Self = Self { per_minute: 40, total: 80 };
    /// A whole meeting's (`crate::meeting`): its join and leave take 13, and then each newcomer's names one request
    /// for all who came together, and the host's admits and denials one each. A minute as busy as forty is no
    /// person's use; two hundred in all is a long, large meeting.
    pub const MEETING: Self = Self { per_minute: 40, total: 200 };
}

/// One request, as it was asked: when, its method, and its path's shape ([`shape`]), with nothing a link or a fork
/// is named by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub after: Duration,
    pub method: String,
    pub path: String,
    /// Refused unsent, past a limit.
    pub refused: bool,
    /// Noted where it was seen, not asked first (`muon`'s own).
    pub unasked: bool,
}

struct Counts {
    limits: Limits,
    start: Instant,
    seen: Vec<Seen>,
    stopped: Option<String>,
}

/// What the core asks before each request (`proton_meet_core`'s `RequestObserver`, the same type).
pub type Observer = Arc<dyn Fn(&str, &str) -> Result<(), String> + Send + Sync>;

/// The count for one account, shared by the core's observer and the glue.
#[derive(Clone)]
pub struct Requests(Arc<Mutex<Counts>>);

impl Requests {
    pub fn new(limits: Limits) -> Self {
        Self(Arc::new(Mutex::new(Counts { limits, start: Instant::now(), seen: Vec::new(), stopped: None })))
    }

    /// Asked before a request is sent: `Err` refuses it, and every request after it.
    pub fn ask(&self, method: &str, path: &str) -> Result<(), String> {
        self.ask_at(method, path, Instant::now())
    }

    fn ask_at(&self, method: &str, path: &str, now: Instant) -> Result<(), String> {
        let mut counts = self.0.lock().map_err(|_| "the request count is poisoned".to_owned())?;
        let past = counts.past_a_limit(now);
        let after = now.saturating_duration_since(counts.start);
        let refused = past.is_some() || counts.stopped.is_some();
        counts.seen.push(Seen { after, method: method.to_owned(), path: shape(path), refused, unasked: false });
        if let Some(why) = past {
            counts.stopped.get_or_insert(why);
        }
        match &counts.stopped {
            Some(why) => Err(format!("Meet's requests stopped: {why}")),
            None => Ok(()),
        }
    }

    /// Notes a request sent without asking (`muon`'s own): counted, and it may stop the rest.
    pub fn note(&self, method: &str, path: &str) {
        let now = Instant::now();
        let Ok(mut counts) = self.0.lock() else { return };
        let past = counts.past_a_limit(now);
        let after = now.saturating_duration_since(counts.start);
        counts.seen.push(Seen { after, method: method.to_owned(), path: shape(path), refused: false, unasked: true });
        if let Some(why) = past {
            counts.stopped.get_or_insert(why);
        }
    }

    /// Counts a request that is never refused, even past a limit: the end of a session's fork, since a fork left open
    /// is worse than one request more (`Meet::end_fork`).
    pub fn always(&self, method: &str, path: &str) {
        let now = Instant::now();
        let Ok(mut counts) = self.0.lock() else { return };
        let after = now.saturating_duration_since(counts.start);
        counts.seen.push(Seen { after, method: method.to_owned(), path: shape(path), refused: false, unasked: false });
    }

    /// Every request asked or noted, in order.
    pub fn seen(&self) -> Vec<Seen> {
        self.0.lock().map(|counts| counts.seen.clone()).unwrap_or_default()
    }

    /// Why requests stopped, once they have.
    pub fn stopped(&self) -> Option<String> {
        self.0.lock().ok().and_then(|counts| counts.stopped.clone())
    }

    /// The observer the core asks (`App::set_request_observer`).
    pub fn observer(&self) -> Observer {
        let requests = self.clone();
        Arc::new(move |method, path| requests.ask(method, path))
    }
}

impl Counts {
    /// Which limit one more request would pass, if any.
    fn past_a_limit(&self, now: Instant) -> Option<String> {
        let sent: Vec<&Seen> = self.seen.iter().filter(|seen| !seen.refused).collect();
        if sent.len() >= self.limits.total {
            return Some(format!("{} requests in all", self.limits.total));
        }
        let minute = now.saturating_duration_since(self.start).saturating_sub(Duration::from_secs(60));
        let in_minute = sent.iter().filter(|seen| seen.after > minute).count();
        (in_minute >= self.limits.per_minute).then(|| format!("{} requests in a minute", self.limits.per_minute))
    }
}

/// A path as it may be written down: the segment after `links` (a meeting's link name), after `forks` (a fork's
/// selector) and any long identifier become placeholders, and a query keeps its names alone.
pub fn shape(path: &str) -> String {
    let (path, query) = path.split_once('?').map_or((path, None), |(path, query)| (path, Some(query)));
    let mut out = Vec::new();
    let mut after: Option<&str> = None;
    for segment in path.trim_start_matches('/').split('/') {
        let named = match after {
            Some("links") => Some("{link}"),
            Some("forks") => Some("{selector}"),
            _ if segment.len() >= 20 => Some("{id}"),
            _ => None,
        };
        out.push(named.unwrap_or(segment).to_owned());
        after = Some(segment);
    }
    let mut shaped = out.join("/");
    if let Some(query) = query {
        let names: Vec<&str> = query.split('&').map(|pair| pair.split('=').next().unwrap_or(pair)).collect();
        // `Child=1` is the one value that matters: a fork's end without it ends the account's own session.
        let names: Vec<String> =
            names.iter().map(|name| if *name == "Child" && query.contains("Child=1") { "Child=1".to_owned() } else { (*name).to_owned() }).collect();
        shaped = format!("{shaped}?{}", names.join("&"));
    }
    shaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_down_without_its_link_selector_or_ids() {
        assert_eq!(shape("/meet/api/v1/meetings/links/abcDEF123/info"), "meet/api/v1/meetings/links/{link}/info");
        assert_eq!(shape("auth/v4/sessions/forks/0123456789abcdef"), "auth/v4/sessions/forks/{selector}");
        assert_eq!(shape("core/v4/keys/salts"), "core/v4/keys/salts");
        assert_eq!(shape("meet/v1/meetings/aGVsbG8gd29ybGQgdGhpcyBpcyBhbiBpZA==/participants"), "meet/v1/meetings/{id}/participants");
        assert_eq!(shape("core/v4/auth?Child=1"), "core/v4/auth?Child=1");
        assert_eq!(shape("v1/ws?token=secret&x=y"), "v1/ws?token&x");
    }

    #[test]
    fn requests_past_the_total_are_refused_and_stay_refused() {
        let requests = Requests::new(Limits { per_minute: 100, total: 3 });
        for _ in 0..3 {
            assert!(requests.ask("GET", "core/v4/users").is_ok());
        }
        assert!(requests.ask("GET", "core/v4/users").is_err());
        assert!(requests.stopped().is_some());
        assert!(requests.ask("GET", "core/v4/addresses").is_err(), "once stopped, every request is refused");
        let seen = requests.seen();
        assert_eq!(seen.len(), 5);
        assert_eq!(seen.iter().filter(|seen| seen.refused).count(), 2);
    }

    #[test]
    fn a_minutes_limit_counts_only_that_minute() {
        let requests = Requests::new(Limits { per_minute: 2, total: 100 });
        let start = requests.0.lock().expect("counts").start;
        assert!(requests.ask_at("GET", "a", start).is_ok());
        assert!(requests.ask_at("GET", "b", start + Duration::from_secs(30)).is_ok());
        assert!(requests.ask_at("GET", "c", start + Duration::from_secs(61)).is_ok(), "the first left the minute");
        assert!(requests.ask_at("GET", "d", start + Duration::from_secs(62)).is_err());
    }

    #[test]
    fn a_forks_end_is_counted_and_never_refused() {
        let requests = Requests::new(Limits { per_minute: 100, total: 1 });
        assert!(requests.ask("GET", "core/v4/users").is_ok());
        assert!(requests.ask("GET", "core/v4/users").is_err(), "stopped");
        requests.always("DELETE", "core/v4/auth?Child=1");
        let last = requests.seen().pop().expect("counted");
        assert_eq!((last.path.as_str(), last.refused), ("core/v4/auth?Child=1", false));
    }

    #[test]
    fn noted_requests_count_toward_the_limits() {
        let requests = Requests::new(Limits { per_minute: 100, total: 2 });
        requests.note("POST", "auth/v4/refresh");
        requests.note("POST", "auth/v4/refresh");
        assert!(requests.ask("GET", "core/v4/users").is_err());
        assert!(requests.seen()[0].unasked);
    }
}
