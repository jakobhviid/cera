//! HTTP Digest (RFC 7616, MD5 with `qop=auth`) for the DAV server, beside Basic: macOS's own DAV client (CoreDAV,
//! behind Calendar, Contacts and Internet Accounts) will not send a password by Basic over plain http, even to
//! `localhost`, and answers a Digest challenge there (measured, macOS 27; docs/design/system-calendars.md, "On the
//! Mac"). Digest adds nothing Basic lacks on the loopback interface, where anyone who can read the traffic can read
//! the keyring too: it is here for the clients that ask for it.
//!
//! The server keeps each account's HA1, MD5(username:realm:password), beside the SHA-256s of [`super::credentials`];
//! a nonce is the time it was made and an HMAC of it under a key made when the server starts, so none are kept, and
//! one older than [`NONCE_LIFE`] is answered `stale=true`, which a client answers with the same password and no
//! question to the person.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac as _};
use md5::{Digest as _, Md5};
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use subtle::ConstantTimeEq as _;

/// The realm every challenge names, and every HA1 is made with.
pub const REALM: &str = "Cera";
/// How long a nonce is taken: after it, a client is asked again with a fresh one (`stale=true`).
pub const NONCE_LIFE: Duration = Duration::from_secs(60 * 60);

/// MD5(username:realm:password), what a Digest response is checked with.
pub fn ha1(username: &str, password: &str) -> [u8; 16] {
    md5(&format!("{username}:{REALM}:{password}"))
}

/// The nonces the server gives and takes back: each the time it was made and an HMAC of that time.
pub struct Nonces {
    key: [u8; 32],
}

/// What a nonce given back is.
#[derive(Debug, PartialEq, Eq)]
pub enum Nonce {
    /// One the server made, within its life.
    Fresh,
    /// One the server made, too old: the client is asked again with a fresh one.
    Stale,
    /// Not one the server made.
    Forged,
}

type Sha256Mac = Hmac<sha2::Sha256>;

impl Default for Nonces {
    fn default() -> Self {
        Self { key: generate_secure_random_bytes::<32>() }
    }
}

impl Nonces {
    fn seconds(now: SystemTime) -> u64 {
        now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
    }

    fn mac(&self, seconds: u64) -> [u8; 16] {
        let mut mac = Sha256Mac::new_from_slice(&self.key).expect("HMAC takes a key of any length");
        mac.update(&seconds.to_be_bytes());
        let mut out = [0u8; 16];
        out.copy_from_slice(&mac.finalize().into_bytes()[..16]);
        out
    }

    /// A new nonce, made at `now`.
    pub fn issue(&self, now: SystemTime) -> String {
        let seconds = Self::seconds(now);
        format!("{seconds:016x}{}", hex(&self.mac(seconds)))
    }

    /// Whether `nonce` is one of the server's, and fresh at `now`.
    pub fn check(&self, nonce: &str, now: SystemTime) -> Nonce {
        let (Some(time), Some(mac)) = (nonce.get(..16), nonce.get(16..)) else { return Nonce::Forged };
        let Ok(seconds) = u64::from_str_radix(time, 16) else { return Nonce::Forged };
        let Some(given) = unhex::<16>(mac) else { return Nonce::Forged };
        if !bool::from(self.mac(seconds).ct_eq(&given)) {
            return Nonce::Forged;
        }
        let age = Self::seconds(now).saturating_sub(seconds);
        if age > NONCE_LIFE.as_secs() { Nonce::Stale } else { Nonce::Fresh }
    }

    /// The `WWW-Authenticate` value asking for Digest with a fresh nonce.
    pub fn challenge(&self, now: SystemTime, stale: bool) -> String {
        let stale = if stale { ", stale=true" } else { "" };
        format!("Digest realm=\"{REALM}\", qop=\"auth\", algorithm=MD5, nonce=\"{}\"{stale}", self.issue(now))
    }
}

/// An `Authorization: Digest` header's parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given {
    pub username: String,
    pub realm: String,
    pub nonce: String,
    pub uri: String,
    pub qop: String,
    pub nc: String,
    pub cnonce: String,
    pub response: String,
    pub algorithm: Option<String>,
}

impl Given {
    /// The parameters of `header`, if it is a Digest one with all a `qop=auth` response needs.
    pub fn parse(header: &str) -> Option<Self> {
        let (scheme, rest) = header.trim().split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("digest") {
            return None;
        }
        let params = params(rest);
        let get = |name: &str| params.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone());
        Some(Self {
            username: get("username")?,
            realm: get("realm")?,
            nonce: get("nonce")?,
            uri: get("uri")?,
            qop: get("qop")?,
            nc: get("nc")?,
            cnonce: get("cnonce")?,
            response: get("response")?,
            algorithm: get("algorithm"),
        })
    }

    /// Whether this is a response the server takes at all: its realm, MD5, `qop=auth`, and for `uri`, the request's.
    pub fn is_for(&self, uri: &str) -> bool {
        self.realm == REALM
            && self.qop.eq_ignore_ascii_case("auth")
            && self.algorithm.as_deref().is_none_or(|algorithm| algorithm.eq_ignore_ascii_case("MD5"))
            && self.uri == uri
    }

    /// Whether the response is the one an account with `ha1` would send for `method`, compared in constant time.
    pub fn answers(&self, ha1: &[u8; 16], method: &str) -> bool {
        let ha2 = hex(&md5(&format!("{method}:{}", self.uri)));
        let expected: [u8; 16] =
            md5(&format!("{}:{}:{}:{}:{}:{ha2}", hex(ha1), self.nonce, self.nc, self.cnonce, self.qop));
        unhex::<16>(&self.response).is_some_and(|given| bool::from(expected.ct_eq(&given)))
    }
}

/// `key=value` and `key="value"` pairs, comma separated, a quoted value's `\"` and `\\` unescaped.
fn params(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| *c == ',' || c.is_whitespace()) {
            chars.next();
        }
        let mut key = String::new();
        while let Some(&c) = chars.peek() {
            if c == '=' || c == ',' {
                break;
            }
            key.push(c);
            chars.next();
        }
        if key.is_empty() {
            return out;
        }
        let mut value = String::new();
        if chars.peek() == Some(&'=') {
            chars.next();
            if chars.peek() == Some(&'"') {
                chars.next();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => value.extend(chars.next()),
                        _ => value.push(c),
                    }
                }
            } else {
                while let Some(&c) = chars.peek() {
                    if c == ',' {
                        break;
                    }
                    value.push(c);
                    chars.next();
                }
            }
        }
        out.push((key.trim().to_owned(), value.trim().to_owned()));
    }
}

fn md5(text: &str) -> [u8; 16] {
    Md5::digest(text.as_bytes()).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(at * 2..at * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The `Authorization: Digest` value a client sends for `method` of `uri`, after `challenge` (for tests, and for
/// reading how the response is made).
pub fn respond(username: &str, password: &str, method: &str, uri: &str, nonce: &str, cnonce: &str) -> String {
    let nc = "00000001";
    let ha2 = hex(&md5(&format!("{method}:{uri}")));
    let response = hex(&md5(&format!("{}:{nonce}:{nc}:{cnonce}:auth:{ha2}", hex(&ha1(username, password)))));
    format!(
        "Digest username=\"{username}\", realm=\"{REALM}\", nonce=\"{nonce}\", uri=\"{uri}\", algorithm=MD5, qop=auth, nc={nc}, cnonce=\"{cnonce}\", response=\"{response}\""
    )
}

/// The nonce of a `WWW-Authenticate: Digest` value.
pub fn nonce_of(challenge: &str) -> Option<String> {
    let (_, rest) = challenge.trim().split_once(' ')?;
    params(rest).into_iter().find(|(key, _)| key == "nonce").map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rfc_example_is_answered_as_the_rfc_says() {
        // RFC 2617, 3.5 (MD5, qop=auth), with its own realm in place of ours.
        let header = "Digest username=\"Mufasa\", realm=\"testrealm@host.com\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", \
                      uri=\"/dir/index.html\", qop=auth, nc=00000001, cnonce=\"0a4f113b\", response=\"6629fae49393a05397450978507c4ef1\", \
                      opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"";
        let given = Given::parse(header).expect("parsed");
        assert_eq!(given.username, "Mufasa");
        assert_eq!(given.uri, "/dir/index.html");
        let ha1 = md5("Mufasa:testrealm@host.com:Circle Of Life");
        assert!(given.answers(&ha1, "GET"));
        assert!(!given.answers(&ha1, "PUT"), "for its method alone");
        assert!(!given.is_for("/dir/index.html"), "another realm");
    }

    #[test]
    fn a_response_made_for_an_account_signs_in_as_that_account_alone() {
        let nonces = Nonces::default();
        let now = SystemTime::now();
        let nonce = nonce_of(&nonces.challenge(now, false)).expect("a nonce");
        assert_eq!(nonces.check(&nonce, now), Nonce::Fresh);
        let header = respond("cera-user", "pass-word", "PROPFIND", "/dav/", &nonce, "c1");
        let given = Given::parse(&header).expect("parsed");
        assert!(given.is_for("/dav/"));
        assert!(!given.is_for("/dav/other/"), "for its path alone");
        assert!(given.answers(&ha1("cera-user", "pass-word"), "PROPFIND"));
        assert!(!given.answers(&ha1("cera-user", "wrong"), "PROPFIND"));
        assert!(!given.answers(&ha1("someone", "pass-word"), "PROPFIND"));
    }

    #[test]
    fn a_nonce_is_the_servers_own_and_grows_stale() {
        let nonces = Nonces::default();
        let then = SystemTime::now();
        let nonce = nonces.issue(then);
        assert_eq!(nonces.check(&nonce, then + NONCE_LIFE), Nonce::Fresh);
        assert_eq!(nonces.check(&nonce, then + NONCE_LIFE + Duration::from_secs(1)), Nonce::Stale);
        assert_eq!(Nonces::default().check(&nonce, then), Nonce::Forged, "another server's");
        let mut changed = nonce.clone();
        changed.replace_range(..1, if nonce.starts_with('0') { "1" } else { "0" });
        assert_eq!(nonces.check(&changed, then), Nonce::Forged, "a time moved");
        assert_eq!(nonces.check("", then), Nonce::Forged);
        assert_eq!(nonces.check("zz", then), Nonce::Forged);
        assert!(nonces.challenge(then, true).ends_with("stale=true"));
    }

    #[test]
    fn parameters_read_quoted_and_bare() {
        let got = params(r#"a="x, y", b=z,c="q\"uote""#);
        assert_eq!(got, vec![("a".into(), "x, y".into()), ("b".into(), "z".into()), ("c".into(), "q\"uote".into())]);
        assert!(Given::parse("Basic abc").is_none());
        assert!(Given::parse("Digest username=\"u\"").is_none(), "missing what qop=auth needs");
    }
}
