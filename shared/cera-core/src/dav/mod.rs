//! The local CalDAV and CardDAV server (ARCHITECTURE.md, "The local CalDAV and CardDAV server"; DESIGN.md, "Calendars
//! and contacts for other apps"): a program on this computer that cannot speak to Proton (Thunderbird, GNOME
//! Evolution, a phone's DAV app pointed at a tunnel the person made) reads and changes an account's calendars and
//! contacts through Cera, as Proton Bridge serves mail. Off until the person turns it on, per account.
//!
//! Cera's own small DAV layer, written from the RFCs (4918 WebDAV, 4791 CalDAV, 6352 CardDAV, 6578 sync-collection,
//! 6764 `.well-known`), with RustiCal's handling of real clients as the reference:
//! - [`xml`] reads a request's XML with no DTD, no entity but XML's own five, a depth and a count of elements at most;
//! - [`write`] writes a multistatus;
//! - [`handler`] answers each method over a [`Backend`], one account's collections;
//! - [`server`] listens on the loopback interface only, checks the Host and Origin, the sizes, and each request's
//!   credentials, and hands it to the account they belong to;
//! - [`credentials`] makes each account's username and password and keeps them in the keyring;
//! - [`local`] keeps the server listening while an account is served, on the port first used, with each account's
//!   credentials (GNOME's Preferences and the Mac's core process run it alike);
//! - [`account`] is the [`Backend`] over an open account: reads from Cera's store alone (a client polling costs
//!   Proton nothing), writes through the window's own paced and guarded paths (`calendar::dav`, `contacts::dav`).
//!
//! No GTK, nothing of one platform: the Mac takes the same server through the bridge.

pub mod account;
pub mod credentials;
pub mod digest;
pub mod handler;
pub mod local;
pub mod server;
pub(crate) mod state;
pub mod write;
pub mod xml;

pub use account::AccountDav;
pub use credentials::{Credentials, KEYRING_PREFIX};
pub use local::LocalServer;
pub use server::{DEFAULT_PORT, DavServer, Registry};

/// What kind of collection a collection is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Calendar,
    AddressBook,
}

/// One collection of an account: a calendar, or the address book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    /// Its path segment: a tag that names nothing (`calendar::mirror::place_key`'s kind).
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// `#rrggbb`, a calendar's.
    pub color: Option<String>,
    pub description: String,
    /// Whether a client may write to it: the person's own calendars and contacts, not a subscribed or holiday
    /// calendar.
    pub writable: bool,
}

/// One item of a collection as a listing gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its name in the collection's path (`<uid>.ics`, or the name a client gave it).
    pub name: String,
    pub etag: String,
    /// The UID that makes it one item: a series and its changed occurrences are one item.
    pub key: String,
    /// When it is, in seconds, for `calendar-query`'s time range: from its start to its end, a series to no end.
    pub span: Option<(i64, i64)>,
    /// Whether a client may only read it (an event with guests, or an invitation): its `current-user-privilege-set`
    /// says so, and a write or a deletion is refused (`need-privileges`).
    pub read_only: bool,
}

/// A collection's items now, and the token of this state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub token: String,
    pub entries: Vec<Entry>,
}

/// What changed in a collection since a token (RFC 6578).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub token: String,
    pub changed: Vec<Entry>,
    /// The names of the items gone since.
    pub gone: Vec<String>,
}

/// One item's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    pub etag: String,
    /// `text/calendar` or `text/vcard`.
    pub content_type: &'static str,
    pub data: String,
}

/// A write's preconditions, from `If-Match` and `If-None-Match`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Condition {
    /// `If-Match`: the ETags one of which the item must have now; `*` for any.
    pub if_match: Option<Vec<String>>,
    /// `If-None-Match: *`: the item must not be there yet.
    pub if_none_match_any: bool,
}

impl Condition {
    /// Whether the item, with `etag` now (none when it is not there), meets the condition.
    pub fn holds(&self, etag: Option<&str>) -> bool {
        if self.if_none_match_any && etag.is_some() {
            return false;
        }
        match (&self.if_match, etag) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(tags), Some(etag)) => tags.iter().any(|tag| tag == "*" || tag == etag),
        }
    }
}

/// What a write did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Created,
    Replaced,
}

/// The account a client signed in as, for the principal's properties.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Principal {
    pub name: String,
    /// The account's addresses, for `calendar-user-address-set`.
    pub addresses: Vec<String>,
}

/// Why a request was not done, as an HTTP status and, where the RFCs name one, its precondition.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DavError {
    #[error("not found")]
    NotFound,
    #[error("bad request: {0}")]
    BadRequest(String),
    /// Refused, with the RFC's precondition element (`supported-calendar-component`, `valid-calendar-data`, ...) in
    /// its namespace, and why in words.
    #[error("refused: {why}")]
    Forbidden { condition: Option<(&'static str, &'static str)>, why: String },
    /// The item's UID is another item's (`no-uid-conflict`), whose name is given.
    #[error("the UID is already another item's")]
    UidConflict { namespace: &'static str, existing: String },
    #[error("the precondition failed")]
    PreconditionFailed,
    /// A sync token this server no longer answers from (`valid-sync-token`): the client lists the collection again.
    #[error("the sync token is not valid")]
    InvalidSyncToken,
    #[error("the body is too large")]
    TooLarge,
    #[error("unsupported media type")]
    UnsupportedMediaType,
    /// Proton could not be asked now (offline, Proton busy, Cera's request guard): worth trying again after a while.
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// The account's writes from other apps are over their budget ([`account::WRITES`] a minute): tried again after
    /// the seconds given, nothing asked of Proton meanwhile.
    #[error("too many writes; again in {0} s")]
    Paced(u64),
    #[error("internal: {0}")]
    Internal(String),
}

impl DavError {
    /// Refused with an RFC's precondition.
    pub fn refused(namespace: &'static str, element: &'static str, why: impl Into<String>) -> Self {
        Self::Forbidden { condition: Some((namespace, element)), why: why.into() }
    }

    /// Refused, with why in words alone.
    pub fn forbidden(why: impl Into<String>) -> Self {
        Self::Forbidden { condition: None, why: why.into() }
    }
}

impl From<crate::mail::MailError> for DavError {
    fn from(error: crate::mail::MailError) -> Self {
        use crate::mail::MailError;
        use crate::problem::Problem;
        match error {
            MailError::Proton(Problem::Refused { code, message }) => {
                DavError::forbidden(if message.is_empty() { format!("Proton refused it (code {code})") } else { format!("Proton refused it: {message}") })
            }
            MailError::Proton(problem) => DavError::Unavailable(problem.to_string()),
            MailError::Timeout(_) => DavError::Unavailable(error.to_string()),
            MailError::Unsupported(what) => DavError::forbidden(format!("Cera does not do this for other apps: {what}")),
            other => DavError::Internal(other.to_string()),
        }
    }
}

/// One account's collections, as the server serves them. Every call may be slow (the store, decryption); none may
/// ask Proton but [`Backend::write`] and [`Backend::remove`], which go through the windows' own paths.
#[async_trait::async_trait]
pub trait Backend: Send + Sync {
    fn principal(&self) -> Principal;

    /// The calendars and the address book.
    async fn collections(&self) -> Result<Vec<Collection>, DavError>;

    /// The collection's items now.
    async fn listing(&self, collection: &str) -> Result<Listing, DavError>;

    /// What changed since `token`; the empty token for everything.
    async fn changes(&self, collection: &str, token: &str) -> Result<Changes, DavError>;

    /// The items `names`, each its text or why not (an item not there is [`DavError::NotFound`]).
    async fn read(&self, collection: &str, names: &[String]) -> Result<Vec<(String, Result<Body, DavError>)>, DavError>;

    /// Writes the item `name` from `body` (an iCalendar object or a vCard), if `condition` holds.
    async fn write(&self, collection: &str, name: &str, body: &str, condition: &Condition) -> Result<Written, DavError>;

    /// Deletes the item `name`, if `condition` holds.
    async fn remove(&self, collection: &str, name: &str, condition: &Condition) -> Result<(), DavError>;
}

/// A short tag of `text` of a kind, that names nothing: the first 16 hex digits of its SHA-256.
pub(crate) fn tag(kind: &str, text: &str) -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(format!("cera-dav-{kind}:{text}").as_bytes());
    hex::encode(&digest[..8])
}

#[cfg(test)]
mod tests {
    use super::Condition;

    #[test]
    fn conditions_hold_as_if_match_and_if_none_match_say() {
        let none = Condition::default();
        assert!(none.holds(None) && none.holds(Some("\"a\"")));
        let create = Condition { if_none_match_any: true, ..Condition::default() };
        assert!(create.holds(None) && !create.holds(Some("\"a\"")));
        let exact = Condition { if_match: Some(vec!["\"a\"".into()]), ..Condition::default() };
        assert!(exact.holds(Some("\"a\"")) && !exact.holds(Some("\"b\"")) && !exact.holds(None));
        let any = Condition { if_match: Some(vec!["*".into()]), ..Condition::default() };
        assert!(any.holds(Some("\"b\"")) && !any.holds(None));
    }
}
