//! A composer's message on its way, after its window has closed (DESIGN.md, "The composer", Sending): what is kept of
//! each one until its outcome is told and its Undo is over, what each word from the queue means for what a window
//! shows, Undo's choice of request, and every word said of it. A window (GNOME's toast or notification, the Mac's)
//! draws what [`Flights::heard`] gives; the core keeps the flights, so a restart for an update, the conversation that
//! shows a message sent from here open, and the Mac's three apps all ask the same place.
//!
//! "Sending…" with Undo for Proton's undo-send delay (Ctrl+Z too while it shows), then "Sent", or "Not Sent" with the
//! reason, Open Draft and, where sending again may help, Retry. Offline it says the message goes once Cera is back
//! online. A scheduled message says when it goes, and Undo takes it out of Scheduled. Undo opens the message in a
//! composer as it was.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{Sending, TakenBack};
use crate::core::OpenAccount;
use crate::drafts::{DraftFields, OpenDraft};
use crate::mail::{MailError, SendFailure, Sent};

/// How long an outcome is waited for before asking whether the account is offline.
pub const PATIENCE: Duration = Duration::from_secs(3);
/// How long Undo and a cancel wait for Proton.
pub const WAIT: Duration = Duration::from_secs(30);
/// How long a message on its way holds a restart for an update: Proton's undo-send delay is 30 seconds at most, so a
/// flight older than this is stuck, and a restart does not wait for it (its message is in the SDK's queue, which a
/// restart keeps as Quit does).
pub const HOLDS_RESTART: Duration = Duration::from_secs(300);
/// How many sent messages [`Flights::sent_here`] remembers: far more than are sent in the moment it is asked about.
pub const SENT_REMEMBERED: usize = 64;
/// How long a scheduled message's "Scheduled for …" stays, with its Undo, before the flight is over (Undo is then the
/// message's Edit in Scheduled).
pub const SCHEDULED_SHOWN: Duration = Duration::from_secs(10);

/// A message to send: its account, its draft, and its subject for the notification.
pub struct Outgoing {
    pub user_id: String,
    pub open: Arc<OpenAccount>,
    pub draft: Arc<OpenDraft>,
    pub subject: String,
}

/// What a flight carries: its account's user ID, beside what its window needs to take it back.
pub trait Carried {
    fn user_id(&self) -> &str;
    /// The subject, for a notification.
    fn subject(&self) -> &str;
}

impl Carried for Outgoing {
    fn user_id(&self) -> &str {
        &self.user_id
    }

    fn subject(&self) -> &str {
        &self.subject
    }
}

/// What the queue said of a message on its way ([`follow`]).
#[derive(Debug)]
pub enum Heard {
    Queued(u64),
    Offline,
    Online,
    Done(Sent),
    /// Not sent: the reason in words, and whether sending again as it is may help.
    Failed(String, bool),
}

/// One message on its way, until its outcome is told and its Undo is over.
pub struct Flight<T = Outgoing> {
    pub outgoing: T,
    /// Its local ID, once queued.
    pub id: Option<u64>,
    /// When a scheduled message goes.
    pub at: Option<u64>,
    /// When Proton's undo-send delay ends, once Proton holds it.
    pub undo_until: Option<u64>,
    /// Undo was asked before the message had an ID.
    undo_wanted: bool,
    /// Taken back: what the queue says after is not told.
    stopped: Arc<AtomicBool>,
    /// When it was queued, and whether it waits for the network: neither holds a restart for an update for long
    /// ([`Flights::in_flight`]).
    began: Instant,
    offline: bool,
}

/// What a window shows next for a flight, after a word from the queue.
#[derive(Debug, PartialEq, Eq)]
pub enum Show {
    /// Nothing changes.
    Nothing,
    /// Queued: the message `id` of `user_id` was sent from here (a conversation shows it open when it arrives); and
    /// `undo`, Undo was asked before it was queued and is to be done now ([`Flights::undo`]).
    Queued { user_id: String, id: u64, undo: bool },
    /// On its way, with Undo; `offline` while it waits for the network ([`sending_title`]).
    Sending { offline: bool },
    /// A scheduled message Proton took: when it goes ([`scheduled_title`]), with Undo for [`SCHEDULED_SHOWN`].
    Scheduled { at: u64 },
    /// Sent, Undo offered for `left` seconds more (none left: say "Sent" now, [`Flights::sent`]).
    Sent { left: u64 },
    /// Not sent: the reason, whether Retry may help, the draft it is again if it was ever queued, and its subject.
    Failed { why: String, retry: bool, draft: Option<(String, u64)>, subject: String },
}

/// What Undo does for a flight.
pub enum UndoNow<T = Outgoing> {
    /// No such flight (over already).
    Gone,
    /// Not yet queued: it is taken back once it is ([`Show::Queued`]'s `undo`).
    Later,
    /// The flight is over; take the message back ([`take_back`]) and open it in a composer as it was.
    TakeBack(Flight<T>),
}

/// Every message on its way, by a key of the window's own.
pub struct Flights<T = Outgoing> {
    flights: HashMap<u64, Flight<T>>,
    next: u64,
    /// The messages sent in this run, by the account's user ID and the message's local ID, the newest last.
    sent_here: Vec<(String, u64)>,
}

impl<T> Default for Flights<T> {
    fn default() -> Self {
        Self { flights: HashMap::new(), next: 0, sent_here: Vec::new() }
    }
}

impl<T: Carried> Flights<T> {
    /// A new flight for `outgoing`, now or at `at` (seconds since the Unix epoch) for a scheduled send: its key, and
    /// what stops [`follow`] once it is taken back. The window shows [`Show::Sending`] at once.
    pub fn start(&mut self, outgoing: T, at: Option<u64>) -> (u64, Arc<AtomicBool>) {
        self.next += 1;
        let key = self.next;
        let stopped = Arc::new(AtomicBool::new(false));
        let flight = Flight { outgoing, id: None, at, undo_until: None, undo_wanted: false, stopped: Arc::clone(&stopped), began: Instant::now(), offline: false };
        self.flights.insert(key, flight);
        (key, stopped)
    }

    /// The flight `key`, while it is on its way.
    pub fn get(&self, key: u64) -> Option<&Flight<T>> {
        self.flights.get(&key)
    }

    /// What a window shows after `heard` of flight `key`, at `now` (seconds since the Unix epoch).
    pub fn heard(&mut self, key: u64, heard: Heard, now: u64) -> Show {
        let Some(flight) = self.flights.get_mut(&key) else { return Show::Nothing };
        if flight.stopped.load(Ordering::Relaxed) {
            return Show::Nothing;
        }
        match heard {
            Heard::Queued(id) => {
                flight.id = Some(id);
                let (user_id, undo) = (flight.outgoing.user_id().to_owned(), flight.undo_wanted);
                self.remember_sent(&user_id, id);
                Show::Queued { user_id, id, undo }
            }
            Heard::Offline => {
                flight.offline = true;
                Show::Sending { offline: true }
            }
            Heard::Online => {
                flight.offline = false;
                Show::Sending { offline: false }
            }
            Heard::Done(sent) => {
                flight.undo_until = Some(sent.undo_until);
                match flight.at {
                    Some(at) => Show::Scheduled { at },
                    None => Show::Sent { left: sent.undo_until.saturating_sub(now) },
                }
            }
            Heard::Failed(why, retry) => {
                let flight = self.flights.remove(&key);
                let subject = flight.as_ref().map(|flight| flight.outgoing.subject().to_owned()).unwrap_or_default();
                let draft = flight.and_then(|flight| Some((flight.outgoing.user_id().to_owned(), flight.id?)));
                Show::Failed { why, retry, draft, subject }
            }
        }
    }

    fn remember_sent(&mut self, user_id: &str, id: u64) {
        self.sent_here.retain(|(user, known)| !(user == user_id && *known == id));
        self.sent_here.push((user_id.to_owned(), id));
        let over = self.sent_here.len().saturating_sub(SENT_REMEMBERED);
        self.sent_here.drain(..over);
    }

    /// Whether message `id` of account `user_id` was sent from this run: the conversation shows each one open when it
    /// arrives in its thread, rather than folded as mail from someone else is (DESIGN.md, "The composer", Sending).
    pub fn sent_here(&self, user_id: &str, id: u64) -> bool {
        self.sent_here.iter().any(|(user, known)| user == user_id && *known == id)
    }

    /// Whether the flight `key` is a scheduled send.
    pub fn scheduled(&self, key: u64) -> bool {
        self.flights.get(&key).is_some_and(|flight| flight.at.is_some())
    }

    /// The flight is over (sent and its Undo past, or its "Scheduled for …" gone): out of the list.
    pub fn land(&mut self, key: u64) -> Option<Flight<T>> {
        self.flights.remove(&key)
    }

    /// Undo of the flight `key`: later if it has no ID yet, else the flight is over and taken back.
    pub fn undo(&mut self, key: u64) -> UndoNow<T> {
        let Some(flight) = self.flights.get_mut(&key) else { return UndoNow::Gone };
        if flight.id.is_none() {
            flight.undo_wanted = true;
            return UndoNow::Later;
        }
        flight.stopped.store(true, Ordering::Relaxed);
        match self.flights.remove(&key) {
            Some(flight) => UndoNow::TakeBack(flight),
            None => UndoNow::Gone,
        }
    }

    /// Whether a message is on its way that a restart for an update waits for (ARCHITECTURE.md, "Restarting for an
    /// update"): sent, or going out, while its Undo shows. A message waiting for the network does not hold it: it is in
    /// the queue on disk and goes at the next start, as it does when Cera quits.
    pub fn in_flight(&self) -> bool {
        self.flights.values().any(|flight| !flight.offline && flight.began.elapsed() < HOLDS_RESTART)
    }
}

/// Follows a message queued by `queued` (after the composer's own work on the draft) until its outcome, telling each
/// word of it to `tell`: queued, offline and online again as the account's standing changes, and sent or not. Stops
/// once `stopped` (taken back). Run on the core's runtime.
pub async fn follow(queued: impl Future<Output = Result<Sending, MailError>>, stopped: Arc<AtomicBool>, tell: impl Fn(Heard)) {
    let mut sending = match queued.await {
        Ok(sending) => sending,
        Err(error) => {
            tell(Heard::Failed(words(&error), retry_helps(&error)));
            return;
        }
    };
    tell(Heard::Queued(sending.id()));
    let mut offline = false;
    loop {
        if stopped.load(Ordering::Relaxed) {
            break;
        }
        match sending.outcome(PATIENCE).await {
            None => {
                if sending.online() == offline {
                    offline = !offline;
                    tell(if offline { Heard::Offline } else { Heard::Online });
                }
            }
            Some(Ok(sent)) => {
                tell(Heard::Done(sent));
                break;
            }
            Some(Err(error)) => {
                tell(Heard::Failed(words(&error), retry_helps(&error)));
                break;
            }
        }
    }
}

/// Takes a message back: a scheduled one out of Scheduled (to Drafts), one sent now within Proton's delay
/// ([`OpenAccount::take_back_send`]).
pub async fn take_back(open: &OpenAccount, id: u64, at: Option<u64>, undo_until: Option<u64>) -> Result<TakenBack, MailError> {
    if at.is_some() { open.cancel_scheduled(id).await.map(|_| TakenBack::FromProton) } else { open.take_back_send(id, undo_until, WAIT).await }
}

/// What Undo says when it could not take the message back.
pub fn undo_failed_words(error: &MailError, scheduled: bool) -> String {
    match error {
        MailError::TooLateToUndo if scheduled => "Too late to undo: the message was sent".to_owned(),
        MailError::TooLateToUndo => "Too late to undo: the message was delivered".to_owned(),
        other => format!("Could not undo: {}", words(other)),
    }
}

/// Reads draft `id` again to send it as it is (Retry).
pub async fn reopen(open: &OpenAccount, id: u64) -> Result<(Arc<OpenDraft>, DraftFields), MailError> {
    let draft = open.open_draft(id).await?;
    let fields = draft.fields().await?;
    Ok((Arc::new(draft), fields))
}

/// What Retry says when the draft could not be read again.
pub fn retry_failed_words(error: &MailError) -> String {
    format!("Could not send again: {}", words(error))
}

/// The seconds since the Unix epoch now.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or_default()
}

/// A toast's title while the message is on its way.
pub fn sending_title(offline: bool, scheduled: bool) -> &'static str {
    match (offline, scheduled) {
        (true, _) => "Offline: the message is sent when Cera is back online",
        (false, true) => "Scheduling…",
        (false, false) => "Sending…",
    }
}

/// A notification's title and body while the message is on its way, with no Mail window open.
pub fn sending_notification(subject: &str, offline: bool, scheduled: bool) -> (String, Option<&'static str>) {
    let verb = if scheduled { "Scheduling" } else { "Sending" };
    (format!("{verb} “{}”", shown_subject(subject)), offline.then_some("Offline: it is sent when Cera is back online."))
}

/// What a toast says once a message is sent and its Undo is past.
pub const SENT: &str = "Sent";

/// A scheduled message's toast, with `when` it goes in the platform's words for a day and time.
pub fn scheduled_title(when: &str) -> String {
    format!("Scheduled for {when}")
}

/// A toast's words for a message not sent.
pub fn not_sent_words(why: &str) -> String {
    format!("Not Sent: {why}")
}

/// A notification's title and body for a message not sent, with no Mail window open.
pub fn not_sent_notification(subject: &str, why: &str) -> (&'static str, String) {
    ("Message not sent", format!("“{}”: {why}", shown_subject(subject)))
}

/// A subject as a notification quotes it.
pub fn shown_subject(subject: &str) -> &str {
    if subject.trim().is_empty() { "(No Subject)" } else { subject.trim() }
}

/// A draft named for Open Draft and Retry, from a notification's button: "user_id:id".
pub fn draft_target(user_id: &str, id: u64) -> String {
    format!("{user_id}:{id}")
}

/// The account and draft a [`draft_target`] names; a user ID may hold a colon.
pub fn draft_of(target: &str) -> Option<(&str, u64)> {
    let (user_id, id) = target.rsplit_once(':')?;
    Some((user_id, id.parse().ok()?))
}

/// Why a message was not sent, in words.
pub fn words(error: &MailError) -> String {
    match error {
        MailError::Send(failure) => failure.to_string(),
        MailError::Proton(problem) => problem.to_string(),
        MailError::Timeout(_) => "Proton did not answer in time".to_owned(),
        other => other.to_string(),
    }
}

/// Whether sending again as it is may succeed: not when the message itself must change first.
pub fn retry_helps(error: &MailError) -> bool {
    match error {
        MailError::Send(failure) => matches!(failure, SendFailure::Attachments | SendFailure::Other(_)),
        MailError::TooLateToUndo | MailError::Unsupported(_) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_on_its_way_says_how_it_stands() {
        assert_eq!(sending_title(false, false), "Sending…");
        assert_eq!(sending_title(false, true), "Scheduling…");
        assert_eq!(sending_title(true, true), "Offline: the message is sent when Cera is back online");
        assert_eq!(sending_notification("  ", true, false), ("Sending “(No Subject)”".to_owned(), Some("Offline: it is sent when Cera is back online.")));
        assert_eq!(sending_notification(" Plans ", false, true), ("Scheduling “Plans”".to_owned(), None));
        assert_eq!(not_sent_notification("Plans", "the message is too large"), ("Message not sent", "“Plans”: the message is too large".to_owned()));
        assert_eq!(scheduled_title("Monday 28 December at 08:00"), "Scheduled for Monday 28 December at 08:00");
        assert_eq!(undo_failed_words(&MailError::TooLateToUndo, true), "Too late to undo: the message was sent");
        assert_eq!(undo_failed_words(&MailError::TooLateToUndo, false), "Too late to undo: the message was delivered");
        assert_eq!(undo_failed_words(&MailError::Timeout(WAIT), false), "Could not undo: Proton did not answer in time");
    }

    #[test]
    fn retry_is_offered_where_sending_again_may_help() {
        assert!(retry_helps(&MailError::Send(SendFailure::Attachments)));
        assert!(!retry_helps(&MailError::Send(SendFailure::TooLarge)));
        assert!(!retry_helps(&MailError::TooLateToUndo));
        assert!(retry_helps(&MailError::Timeout(PATIENCE)));
    }

    struct Test(&'static str);

    impl Carried for Test {
        fn user_id(&self) -> &str {
            self.0
        }

        fn subject(&self) -> &str {
            "Plans"
        }
    }

    /// A flight from queued to sent: Undo asked before it was queued is done once it is; a message sent is remembered
    /// as sent from here; Proton's delay is what is left of Undo; offline it holds no restart.
    #[test]
    fn a_flight_goes_from_queued_to_sent() {
        let mut flights = Flights::default();
        let (key, stopped) = flights.start(Test("u"), None);
        assert!(flights.in_flight());
        assert!(matches!(flights.undo(key), UndoNow::Later), "no ID yet: taken back once queued");
        assert_eq!(flights.heard(key, Heard::Queued(9), 100), Show::Queued { user_id: "u".to_owned(), id: 9, undo: true });
        assert!(flights.sent_here("u", 9) && !flights.sent_here("v", 9));
        assert_eq!(flights.heard(key, Heard::Offline, 100), Show::Sending { offline: true });
        assert!(!flights.in_flight(), "waiting for the network holds no restart");
        assert_eq!(flights.heard(key, Heard::Online, 100), Show::Sending { offline: false });
        assert_eq!(flights.heard(key, Heard::Done(Sent { id: 9, undo_until: 120 }), 100), Show::Sent { left: 20 });
        assert!(matches!(flights.undo(key), UndoNow::TakeBack(flight) if flight.id == Some(9) && flight.undo_until == Some(120)));
        assert!(stopped.load(Ordering::Relaxed), "taken back: the queue's words are no longer followed");
        assert!(matches!(flights.undo(key), UndoNow::Gone));
        assert_eq!(flights.heard(key, Heard::Online, 100), Show::Nothing);
    }

    #[test]
    fn a_scheduled_or_failed_flight_says_so() {
        let mut flights = Flights::default();
        let (key, _) = flights.start(Test("u"), Some(500));
        assert!(flights.scheduled(key));
        assert_eq!(flights.heard(key, Heard::Done(Sent { id: 3, undo_until: 0 }), 100), Show::Scheduled { at: 500 });
        let (failed, _) = flights.start(Test("u"), None);
        assert_eq!(flights.heard(failed, Heard::Failed("offline".into(), true), 0), Show::Failed { why: "offline".into(), retry: true, draft: None, subject: "Plans".into() }, "never queued: no draft to open");
        let (queued, _) = flights.start(Test("u"), None);
        flights.heard(queued, Heard::Queued(4), 0);
        assert_eq!(flights.heard(queued, Heard::Failed("too large".into(), false), 0), Show::Failed { why: "too large".into(), retry: false, draft: Some(("u".into(), 4)), subject: "Plans".into() });
        assert!(flights.get(queued).is_none(), "a failure ends the flight");
        for id in 0..(SENT_REMEMBERED as u64 + 5) {
            flights.remember_sent("u", 100 + id);
        }
        assert!(!flights.sent_here("u", 100) && flights.sent_here("u", 104 + SENT_REMEMBERED as u64), "the newest are remembered");
    }

    #[test]
    fn a_draft_is_named_by_its_account_and_id() {
        assert_eq!(draft_of(&draft_target("a:b", 7)), Some(("a:b", 7)));
        assert_eq!(draft_of("nothing"), None);
        assert_eq!(draft_of("u:x"), None);
    }
}
