//! Every request the Meet core's `muon` puts on the wire, its own included (a token's refresh, an unauthenticated
//! session), which the core's observer never sees: `muon`'s hyper sender logs each request it sends at debug, with the
//! whole request, headers and tokens too. This layer keeps that one event's method, host and path, and nothing else of
//! it; nothing is printed or written but those.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tracing::field::{Field, Visit};
use tracing_subscriber::layer::Context;

/// One request on the wire: when (since the try began), its method, host and path (query names only).
#[derive(Clone, Debug)]
pub struct OnWire {
    pub after_ms: u128,
    pub method: String,
    pub host: String,
    pub path: String,
}

#[derive(Clone)]
pub struct Wire {
    start: Instant,
    seen: Arc<Mutex<Vec<OnWire>>>,
}

impl Wire {
    pub fn new() -> Self {
        Self { start: Instant::now(), seen: Arc::default() }
    }

    pub fn seen(&self) -> Vec<OnWire> {
        self.seen.lock().map(|seen| seen.clone()).unwrap_or_default()
    }

    pub fn count(&self) -> usize {
        self.seen.lock().map(|seen| seen.len()).unwrap_or(0)
    }
}

/// The `req` field's text, read and parsed at once, then dropped.
#[derive(Default)]
struct Fields {
    message: bool,
    request: Option<(String, String, String)>,
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}") == "sending request with hyper",
            "req" => self.request = parse(&format!("{value:?}")),
            _ => {}
        }
    }
}

/// Method, host and path from `http::Request`'s debug text (`Request { method: GET, uri: /core/v4/users, version:
/// HTTP/1.1, headers: {"host": "...", ...}, ... }`): the query keeps its names alone, the rest is never kept.
fn parse(text: &str) -> Option<(String, String, String)> {
    let after = |name: &str| text.split_once(name).map(|(_, rest)| rest);
    let method = after("method: ")?.split(',').next()?.trim().to_owned();
    let uri = after("uri: ")?.split(',').next()?.trim();
    let host = after("\"host\": \"").and_then(|rest| rest.split('"').next()).unwrap_or("").to_owned();
    let path = cera_meet::shape(uri);
    Some((method, host, path))
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Wire {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let target = event.metadata().target();
        if !(target == "muon" || target.starts_with("muon::")) {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        if let (true, Some((method, host, path))) = (fields.message, fields.request)
            && let Ok(mut seen) = self.seen.lock()
        {
            seen.push(OnWire { after_ms: self.start.elapsed().as_millis(), method, host, path });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_method_host_and_path_are_kept() {
        let text = r#"Request { method: DELETE, uri: /core/v4/auth?Child=1, version: HTTP/1.1, headers: {"host": "mail-api.proton.me", "authorization": "Bearer secret", "x-pm-uid": "uid"}, body: Body }"#;
        let (method, host, path) = parse(text).expect("parsed");
        assert_eq!((method.as_str(), host.as_str(), path.as_str()), ("DELETE", "mail-api.proton.me", "core/v4/auth?Child=1"));
        let kept = format!("{method}{host}{path}");
        assert!(!kept.contains("secret") && !kept.contains("uid\""));
    }
}
