//! The system's calendar (ARCHITECTURE.md, "The system's calendars and contacts"; DESIGN.md, "Events in the system
//! calendar"): the calendars the person chose, copied one way into the desktop's own calendar store, so its clock and
//! widgets show them. The core walks each chosen calendar's store and calls a [`SystemCalendar`], the platform's
//! adapter (Evolution Data Server on GNOME, `cera_linux::eds`), with what to put and take away.
//!
//! **It reads Cera's store only and asks Proton nothing.** The background poll and the windows keep the store current
//! (and the calendars are filled whole by default, `calendar::whole`); the mirror follows the store's watch, decrypts
//! with the keys the store keeps, and leaves a calendar no window has read on this computer waiting. A store change
//! never causes a fetch, here either (`tests/core/guard.rs`, `the_system_calendar_asks_proton_nothing`).
//!
//! What is in step is kept in the account's own store, encrypted with its mail: which calendars are chosen, and for
//! each event copied, a print of Proton's event as it was copied, its span, and whether it was shown. A pass puts what
//! is new or changed, and takes away what the store no longer holds, under the guards:
//! - **an empty source never empties the other side**: a calendar whose store holds nothing (Proton said to read it
//!   afresh, the store forgot it) while its copy holds events stops, and asks;
//! - **an event goes only when the store is known to lack it**: the calendar is whole, or a range the store fetched
//!   covers the event's span, so a calendar read only in part never loses what lies beyond its ranges;
//! - **more than [`ASK_ABOVE`] events going at once asks first**, as does a whole calendar going (deleted at Proton or
//!   left); once the person agrees, an iCalendar backup of what goes is written before it goes ([`Mirror::allow`]);
//! - **every account is a key**: each copy is named by the account's and the calendar's tags ([`place_key`]), and a
//!   pass touches only its own account's copies;
//! - **a crash or a quit mid-write leaves it consistent**: the adapter's [`SystemCalendar::put`] is one step, whole or
//!   not at all, and the record is written after it; a pass begins from what the copy holds, so a record behind the
//!   copy puts the same again, and a copy behind the record (lost, removed elsewhere) is put again.
//!
//! The copies are read-only in the system's store; what another app changes in them is not taken back, and the next
//! change of the event in Cera writes over it. Reminders are not copied (Cera's own notifications ring them; a copy
//! would ring them twice), nor invitations the person declined (hidden in Cera's grid by default).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use mail_calendar_api_v1::CalendarEvent;
use mail_stash::rusqlite::ToSql;
use mail_stash::stash::{StashError, Tether, WatcherHandle};
use sha2::Digest as _;
use sqlite_watcher::watcher::TableObserver;

use super::{CalendarInfo, edit, exporting, store};
use crate::core::OpenAccount;
use crate::invitations::Answer;
use crate::mail::{MailError, sdk};

/// How many events may leave a copy in one pass before the person is asked: a few go as they go at Proton.
pub const ASK_ABOVE: usize = 10;

/// How long the store must be quiet after it rang before a pass: a poll or a fill writes in bursts.
const QUIET: Duration = Duration::from_secs(2);

/// The longest a pass waits for the store to be quiet, while it keeps ringing (a whole calendar being filled).
const QUIET_AT_MOST: Duration = Duration::from_secs(30);

/// How often a pass is made with no ring: to put again a copy removed in another app, and to try again after the
/// system's store did not answer.
pub const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);

/// Bumped when what a copy says of an event changes: every event is put again once.
const WRITTEN_AS: &str = "1";

/// The table of the calendars chosen, by ID, in the account's store.
const CHOSEN: &str = "cera_system_calendar_chosen";

/// What the platform's store failed with, in its words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SystemError(pub String);

/// One calendar's copy, as the platform's store names and shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The copy's name in the system's store ([`place_key`]): the account's tag and the calendar's.
    pub key: String,
    /// The calendar's name and colour (`#rrggbb`), as the person gave them.
    pub name: String,
    pub color: String,
}

/// The system's calendar store, one platform's (on GNOME, Evolution Data Server). Every call may be slow (D-Bus, the
/// disk) and runs on the mirror's own task, never a window's.
#[async_trait::async_trait]
pub trait SystemCalendar: Send + Sync {
    /// The IDs of the events `key`'s copy holds, by Cera's mark on each; empty when there is no copy.
    async fn held(&self, key: &str) -> Result<HashSet<String>, SystemError>;

    /// Puts each of `put` (an event's ID and its VEVENT) into `place`'s copy, in place of the one with that ID, and
    /// takes away `remove`, making the copy first if it is not there and naming and colouring it as `place` says. One
    /// step: a crash leaves the copy as it was before or as it is after, never between.
    async fn put(&self, place: &Place, put: Vec<(String, String)>, remove: &[String]) -> Result<(), SystemError>;

    /// Writes an iCalendar file of the events `ids` in `place`'s copy, before they go; gives where.
    async fn back_up(&self, place: &Place, ids: &[String]) -> Result<String, SystemError>;

    /// Takes `key`'s copy away, with its events. Nothing there is no error.
    async fn clear(&self, key: &str) -> Result<(), SystemError>;

    /// The keys of every copy the system holds with Cera's mark, of every account.
    async fn copies(&self) -> Result<Vec<String>, SystemError>;

    /// Whether a repeating event is put whole whenever any part of it is: its series and every changed occurrence the
    /// store keeps, by UID. A store that writes a changed occurrence only through its series (EventKit) needs them
    /// together; one that keeps each VEVENT by itself (EDS) does not.
    fn series_whole(&self) -> bool {
        false
    }
}

/// A short tag of `text` that names nothing: the first 16 hex digits of its SHA-256.
fn tag(kind: &str, text: &str) -> String {
    let digest = sha2::Sha256::digest(format!("cera-{kind}:{text}").as_bytes());
    hex::encode(&digest[..8])
}

/// An account's tag, the start of each of its copies' keys.
pub fn account_tag(user_id: &str) -> String {
    tag("account", user_id)
}

/// The key of an account's calendar's copy: the account's tag and the calendar's, so two accounts never share one and
/// a copy says nothing of whose it is.
pub fn place_key(user_id: &str, calendar_id: &str) -> String {
    format!("{}-{}", account_tag(user_id), tag("calendar", calendar_id))
}

/// Whether `key` is one of `user_id`'s copies.
pub fn of_account(key: &str, user_id: &str) -> bool {
    key.strip_prefix(&account_tag(user_id)).is_some_and(|rest| rest.starts_with('-'))
}

/// A print of an event as Proton gave it, and of how a copy writes it.
fn print(raw: &str) -> i64 {
    let digest = sha2::Sha256::digest(format!("{WRITTEN_AS}\n{raw}").as_bytes());
    i64::from_le_bytes(digest[..8].try_into().unwrap_or_default())
}

/// Removals held until the person agrees ([`Mirror::allow`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    pub key: String,
    pub calendar_id: String,
    /// The calendar's name, as last listed.
    pub name: String,
    /// How many events would go.
    pub count: usize,
    pub why: Why,
}

/// Why a pass asks before it takes events away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// More than [`ASK_ABOVE`] events left the calendar at once.
    Many,
    /// The calendar's store holds nothing while its copy holds events.
    Empty,
    /// The calendar is gone from the account's list (deleted at Proton, or left): its whole copy would go.
    Gone,
}

impl Asking {
    /// What the question says.
    pub fn words(&self) -> String {
        let events = if self.count == 1 { "1 event".to_owned() } else { format!("{} events", self.count) };
        match self.why {
            Why::Many => format!("{events} left “{}” at once. Remove them from the system calendar too?", self.name),
            Why::Empty => format!("“{}” shows no events on this computer now. Remove its {events} from the system calendar?", self.name),
            Why::Gone if self.name.is_empty() => {
                format!("A calendar is no longer one of this account’s calendars. Remove its {events} from the system calendar?")
            }
            Why::Gone => format!("“{}” is no longer one of this account’s calendars. Remove its {events} from the system calendar?", self.name),
        }
    }
}

/// What a pass did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// Each chosen calendar's copy brought in step, by calendar ID, with how many events it holds.
    pub copies: Vec<(String, usize)>,
    /// Removals held until the person agrees.
    pub asking: Vec<Asking>,
    /// Chosen calendars not copied yet, by ID: no window has read them on this computer, so their keys or their list
    /// are not kept.
    pub waiting: Vec<String>,
    /// Backups written before events went, where.
    pub backups: Vec<String>,
    /// The system's store did not answer (on GNOME, Evolution Data Server not there), in its words.
    pub unavailable: Option<String>,
}

/// One event as the store keeps it whole.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    print: i64,
    start: i64,
    end: i64,
}

/// One event as the record says it was copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Recorded {
    print: i64,
    start: i64,
    end: i64,
    /// It was put in the copy; a declined invitation is recorded, and not shown.
    shown: bool,
}

/// What a pass does to one copy.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    /// Kept events to put: new, changed, or missing from the copy.
    put: Vec<String>,
    /// Events to take away: in the copy, and known to be gone from the store.
    gone: Vec<String>,
}

/// What to put and take away for one calendar: `kept` the events its store holds whole, `times_only` those it holds
/// by their times alone (to be fetched by a window), `record` what was copied, `held` what the copy holds, `whole`
/// whether the store holds every event of the calendar, `covered` the ranges it fetched.
fn plan(
    kept: &HashMap<String, Kept>,
    times_only: &HashSet<String>,
    record: &HashMap<String, Recorded>,
    held: &HashSet<String>,
    whole: bool,
    covered: &[(i64, i64)],
) -> Plan {
    let mut plan = Plan::default();
    for (id, event) in kept {
        let in_step = match record.get(id) {
            Some(recorded) => recorded.print == event.print && recorded.shown == held.contains(id),
            None => false,
        };
        if !in_step {
            plan.put.push(id.clone());
        }
    }
    // A kept event that is in the copy and should not be (a declined invitation) goes as `put` writes it.
    for id in held {
        if kept.contains_key(id) || times_only.contains(id) {
            continue;
        }
        // Known gone only where the store would hold it: the calendar whole, or a range fetched touching its span.
        let gone = whole
            || record
                .get(id)
                .is_some_and(|recorded| covered.iter().any(|(from, to)| recorded.start <= *to && recorded.end >= *from));
        if gone {
            plan.gone.push(id.clone());
        }
    }
    plan.put.sort();
    plan.gone.sort();
    plan
}

/// `put` with every other kept part of the repeating events it touches, by UID (`raws` each kept event's JSON), for a
/// store that writes a series whole ([`SystemCalendar::series_whole`]).
fn with_whole_series(mut put: Vec<String>, raws: &HashMap<String, String>) -> Vec<String> {
    let uid_of = |id: &String| {
        let raw = raws.get(id)?;
        let value: serde_json::Value = serde_json::from_str(raw).ok()?;
        value["UID"].as_str().filter(|uid| !uid.is_empty()).map(str::to_owned)
    };
    let touched: HashSet<String> = put.iter().filter_map(uid_of).collect();
    if touched.is_empty() {
        return put;
    }
    let more: Vec<String> = raws.keys().filter(|id| !put.contains(id) && uid_of(id).is_some_and(|uid| touched.contains(&uid))).cloned().collect();
    put.extend(more);
    put.sort();
    put
}

/// What may go from a copy at once, under the guards.
#[derive(Debug, PartialEq, Eq)]
enum Guarded {
    /// These go now.
    Go(Vec<String>),
    /// These go only once the person agrees, after a backup.
    Ask(Why, Vec<String>),
}

/// The guards on what a pass takes away: a source that holds nothing while its copy holds events stops and asks for
/// all of them, whatever the plan says; more than [`ASK_ABOVE`] going at once asks.
fn guarded(gone: Vec<String>, source_empty: bool, held: &HashSet<String>) -> Guarded {
    if source_empty && !held.is_empty() {
        let mut all: Vec<String> = held.iter().cloned().collect();
        all.sort();
        return Guarded::Ask(Why::Empty, all);
    }
    if gone.len() > ASK_ABOVE {
        return Guarded::Ask(Why::Many, gone);
    }
    Guarded::Go(gone)
}

/// Makes the mirror's tables in the account's store, if they are not there yet.
async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("CREATE TABLE IF NOT EXISTS cera_system_calendar_chosen (calendar_id TEXT PRIMARY KEY)", vec![]).await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_system_calendar_copied (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, \
                 print INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL, shown INTEGER NOT NULL, \
                 PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

fn params(values: Vec<Box<dyn ToSql + Send>>) -> Vec<Box<dyn ToSql + Send>> {
    values
}

async fn chosen(tether: &mut Tether) -> Result<BTreeSet<String>, MailError> {
    tables(tether).await?;
    tether
        .do_query("SELECT calendar_id FROM cera_system_calendar_chosen", vec![], |mut rows| {
            let mut found = BTreeSet::new();
            while let Ok(Some(row)) = rows.next() {
                if let Ok(id) = row.get::<_, String>(0) {
                    found.insert(id);
                }
            }
            found
        })
        .await
        .map_err(sdk)
}

/// Chooses or leaves out a calendar; left out, its record goes with it (its copy goes at the next pass).
async fn choose(tether: &mut Tether, calendar_id: &str, on: bool) -> Result<(), MailError> {
    tables(tether).await?;
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            if on {
                tx.execute("INSERT OR IGNORE INTO cera_system_calendar_chosen (calendar_id) VALUES (?)", params(vec![Box::new(calendar)])).await?;
            } else {
                tx.execute("DELETE FROM cera_system_calendar_chosen WHERE calendar_id = ?", params(vec![Box::new(calendar.clone())])).await?;
                tx.execute("DELETE FROM cera_system_calendar_copied WHERE calendar_id = ?", params(vec![Box::new(calendar)])).await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn record(tether: &mut Tether, calendar_id: &str) -> Result<HashMap<String, Recorded>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT event_id, print, start, end, shown FROM cera_system_calendar_copied WHERE calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let mut found = HashMap::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(id), Ok(print), Ok(start), Ok(end), Ok(shown)) =
                        (row.get::<_, String>(0), row.get::<_, i64>(1), row.get::<_, i64>(2), row.get::<_, i64>(3), row.get::<_, i64>(4))
                    else {
                        continue;
                    };
                    found.insert(id, Recorded { print, start, end, shown: shown != 0 });
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// The calendars the record holds events of.
async fn recorded_calendars(tether: &mut Tether) -> Result<BTreeSet<String>, MailError> {
    tables(tether).await?;
    tether
        .do_query("SELECT DISTINCT calendar_id FROM cera_system_calendar_copied", vec![], |mut rows| {
            let mut found = BTreeSet::new();
            while let Ok(Some(row)) = rows.next() {
                if let Ok(id) = row.get::<_, String>(0) {
                    found.insert(id);
                }
            }
            found
        })
        .await
        .map_err(sdk)
}

/// Writes what a pass did to one calendar's copy: `wrote` recorded, `dropped` forgotten. One transaction.
async fn keep_record(tether: &mut Tether, calendar_id: &str, wrote: Vec<(String, Recorded)>, dropped: Vec<String>) -> Result<(), MailError> {
    if wrote.is_empty() && dropped.is_empty() {
        return Ok(());
    }
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for id in dropped {
                tx.execute(
                    "DELETE FROM cera_system_calendar_copied WHERE calendar_id = ? AND event_id = ?",
                    params(vec![Box::new(calendar.clone()), Box::new(id)]),
                )
                .await?;
            }
            for (id, recorded) in wrote {
                tx.execute(
                    "INSERT INTO cera_system_calendar_copied (calendar_id, event_id, print, start, end, shown) VALUES (?, ?, ?, ?, ?, ?) \
                     ON CONFLICT (calendar_id, event_id) DO UPDATE SET print = excluded.print, start = excluded.start, \
                     end = excluded.end, shown = excluded.shown",
                    params(vec![
                        Box::new(calendar.clone()),
                        Box::new(id),
                        Box::new(recorded.print),
                        Box::new(recorded.start),
                        Box::new(recorded.end),
                        Box::new(i64::from(recorded.shown)),
                    ]),
                )
                .await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

async fn forget_record(tether: &mut Tether, calendar_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("DELETE FROM cera_system_calendar_copied WHERE calendar_id = ?", params(vec![Box::new(calendar)])).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

impl OpenAccount {
    /// The calendars chosen for the system's calendar, by ID: the account's store alone, no request.
    pub async fn system_calendars(&self) -> Result<BTreeSet<String>, MailError> {
        chosen(&mut self.context().user_stash().connection()).await
    }

    /// Chooses `calendar_id` for the system's calendar, or leaves it out: the account's mirror follows at once (its
    /// copy made, or taken away). Asks Proton nothing.
    pub async fn choose_system_calendar(&self, calendar_id: &str, on: bool) -> Result<(), MailError> {
        choose(&mut self.context().user_stash().connection(), calendar_id, on).await
    }

    /// The account's mirror into the system's calendar, following its store ([`Mirror::next`]).
    pub async fn system_mirror(self: &Arc<Self>, system: Arc<dyn SystemCalendar>) -> Result<Mirror, MailError> {
        let mut tether = self.context().user_stash().connection();
        store::tables(&mut tether).await?;
        tables(&mut tether).await?;
        let watch = self
            .context()
            .user_stash()
            .subscribe_to(|sender| {
                let ring = move || {
                    let _ = sender.send(());
                };
                Box::new(Followed { ring: Box::new(ring) }) as Box<dyn TableObserver>
            })
            .await
            .map_err(sdk)?;
        Ok(Mirror { account: Arc::clone(self), system, watch, allowed: HashMap::new(), names: HashMap::new(), first: true })
    }
}

/// The tables a mirror follows: the events kept, the calendars' list (names and colours), and the choices.
struct Followed {
    ring: Box<dyn Fn() + Send + Sync>,
}

impl TableObserver for Followed {
    fn tables(&self) -> Vec<String> {
        vec![store::EVENTS.to_owned(), store::LIST.to_owned(), CHOSEN.to_owned()]
    }

    fn on_tables_changed(&self, _: &BTreeSet<String>) {
        (self.ring)();
    }
}

/// Takes away every copy of `user_id`'s: the account signed out (DESIGN.md: its copies go with its mail).
pub async fn remove_copies(system: &dyn SystemCalendar, user_id: &str) -> Result<usize, SystemError> {
    let mut removed = 0;
    for key in system.copies().await?.into_iter().filter(|key| of_account(key, user_id)) {
        system.clear(&key).await?;
        removed += 1;
    }
    Ok(removed)
}

/// Takes away every copy of an account not among `known` (signed out while Cera was not running, or its store lost):
/// no other account's copy is touched.
pub async fn remove_strays(system: &dyn SystemCalendar, known: &[String]) -> Result<usize, SystemError> {
    let mut removed = 0;
    for key in system.copies().await? {
        if !known.iter().any(|user_id| of_account(&key, user_id)) {
            system.clear(&key).await?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// One account's mirror into the system's calendar.
pub struct Mirror {
    account: Arc<OpenAccount>,
    system: Arc<dyn SystemCalendar>,
    /// Rings on each change to the events kept, the list, or the choices.
    watch: WatcherHandle,
    /// Removals the person agreed to, by copy: how many may go.
    allowed: HashMap<String, usize>,
    /// The chosen calendars' names as last listed, for a question about one gone from the list.
    names: HashMap<String, String>,
    /// Nothing waited for yet: the first pass is at once.
    first: bool,
}

impl Mirror {
    /// Waits ([`Self::wait`]), then makes a pass ([`Self::pass`]).
    pub async fn next(&mut self) -> Result<Pass, MailError> {
        self.wait().await;
        self.pass().await
    }

    /// Waits until the store rang and has been quiet a moment, or [`LOOK_EVERY`] passed; the first wait returns at
    /// once. Safe to drop unfinished (a `select!` beside the platform's asks).
    pub async fn wait(&mut self) {
        if std::mem::take(&mut self.first) {
            return;
        }
        tokio::select! {
            _ = self.watch.receiver.recv_async() => {}
            () = tokio::time::sleep(LOOK_EVERY) => return,
        }
        let started = tokio::time::Instant::now();
        while started.elapsed() < QUIET_AT_MOST {
            match tokio::time::timeout(QUIET, self.watch.receiver.recv_async()).await {
                Ok(Ok(())) => {}
                _ => break,
            }
        }
        while self.watch.receiver.try_recv().is_ok() {}
    }

    /// The person agreed that the `count` events of `key`'s question go: the next pass writes their backup, then
    /// takes them away. A different question (more going) asks again.
    pub fn allow(&mut self, key: &str, count: usize) {
        self.allowed.insert(key.to_owned(), count);
    }

    fn allowed(&self, key: &str, count: usize) -> bool {
        self.allowed.get(key).is_some_and(|agreed| *agreed >= count)
    }

    /// Brings every chosen calendar's copy in step with the store, and takes away the account's copies no longer
    /// chosen. Reads the store only.
    pub async fn pass(&mut self) -> Result<Pass, MailError> {
        let mut pass = Pass::default();
        let user_id = self.account.user_id.clone();
        let mut tether = self.account.context().user_stash().connection();
        let chosen = chosen(&mut tether).await?;
        let copies: Vec<String> = match self.system.copies().await {
            Ok(copies) => copies.into_iter().filter(|key| of_account(key, &user_id)).collect(),
            Err(error) => {
                if !chosen.is_empty() {
                    tracing::warn!(%error, "the system's calendar did not answer");
                    pass.unavailable = Some(error.0);
                }
                return Ok(pass);
            }
        };
        if chosen.is_empty() && copies.is_empty() {
            return Ok(pass);
        }

        // Copies of calendars no longer chosen go: the person turned them off, and was told the copies go with it.
        let keys: HashMap<String, String> = chosen.iter().map(|id| (place_key(&user_id, id), id.clone())).collect();
        for key in copies.iter().filter(|key| !keys.contains_key(*key)) {
            if let Err(error) = self.system.clear(key).await {
                tracing::warn!(%error, "a copy in the system's calendar could not be taken away");
                pass.unavailable = Some(error.0);
                return Ok(pass);
            }
            tracing::info!("a calendar no longer chosen left the system's calendar");
        }
        for calendar_id in recorded_calendars(&mut tether).await?.difference(&chosen) {
            forget_record(&mut tether, calendar_id).await?;
        }

        let listed = self.account.listed_calendars().await?;
        for calendar in listed.iter().flatten().filter(|calendar| chosen.contains(&calendar.id)) {
            self.names.insert(calendar.id.clone(), calendar.name.clone());
        }
        for calendar_id in &chosen {
            let key = place_key(&user_id, calendar_id);
            let Some(listed) = &listed else {
                pass.waiting.push(calendar_id.clone());
                continue;
            };
            let result = match listed.iter().find(|calendar| &calendar.id == calendar_id) {
                Some(calendar) => self.bring_in_step(&mut tether, calendar, &key, &mut pass).await,
                None => self.gone(&mut tether, calendar_id, &key, &mut pass).await,
            };
            if let Err(error) = result {
                tracing::warn!(%error, "a copy in the system's calendar could not be written");
                pass.unavailable = Some(error.0);
                return Ok(pass);
            }
        }
        Ok(pass)
    }

    /// A chosen calendar gone from the list: its copy goes, asked first when it holds events.
    async fn gone(&mut self, tether: &mut Tether, calendar_id: &str, key: &str, pass: &mut Pass) -> Result<(), SystemError> {
        let held: Vec<String> = {
            let mut held: Vec<String> = self.system.held(key).await?.into_iter().collect();
            held.sort();
            held
        };
        let name = self.names.get(calendar_id).cloned().unwrap_or_default();
        let place = Place { key: key.to_owned(), name: name.clone(), color: String::new() };
        if !held.is_empty() {
            if !self.allowed(key, held.len()) {
                pass.asking.push(Asking { key: key.to_owned(), calendar_id: calendar_id.to_owned(), name, count: held.len(), why: Why::Gone });
                return Ok(());
            }
            pass.backups.push(self.system.back_up(&place, &held).await?);
        }
        self.system.clear(key).await?;
        self.allowed.remove(key);
        let stored = async {
            forget_record(tether, calendar_id).await?;
            choose(tether, calendar_id, false).await
        };
        if let Err(error) = stored.await {
            tracing::warn!(%error, "the record of a calendar gone could not be forgotten");
        }
        tracing::info!(events = held.len(), "a calendar gone from the account left the system's calendar");
        Ok(())
    }

    /// One listed calendar's copy brought in step.
    async fn bring_in_step(&mut self, tether: &mut Tether, calendar: &CalendarInfo, key: &str, pass: &mut Pass) -> Result<(), SystemError> {
        let place = Place { key: key.to_owned(), name: calendar.name.clone(), color: calendar.color.clone() };
        let stored = |error: MailError| SystemError(format!("the store could not be read: {error}"));
        let rows = store::kept_rows(tether, &calendar.id).await.map_err(stored)?;
        let record = record(tether, &calendar.id).await.map_err(stored)?;
        let whole = store::whole_state(tether, &calendar.id).await.map_err(stored)?.is_some_and(|state| state.whole);
        let covered = store::covered(tether, &calendar.id).await.map_err(stored)?;
        let held = self.system.held(key).await?;

        let mut kept = HashMap::new();
        let mut times_only = HashSet::new();
        let mut raws = HashMap::new();
        for row in rows {
            match row.raw {
                Some(raw) => {
                    kept.insert(row.id.clone(), Kept { print: print(&raw), start: row.start, end: row.end });
                    raws.insert(row.id, raw);
                }
                None => {
                    times_only.insert(row.id);
                }
            }
        }
        let Plan { mut put, gone } = plan(&kept, &times_only, &record, &held, whole, &covered);
        if self.system.series_whole() {
            put = with_whole_series(put, &raws);
        }
        let source_empty = kept.is_empty() && times_only.is_empty();
        let (gone, backed_up) = match guarded(gone, source_empty, &held) {
            Guarded::Go(gone) => (gone, false),
            Guarded::Ask(_, gone) if self.allowed(key, gone.len()) => (gone, true),
            Guarded::Ask(why, gone) => {
                pass.asking.push(Asking { key: key.to_owned(), calendar_id: calendar.id.clone(), name: calendar.name.clone(), count: gone.len(), why });
                // An empty source puts nothing either: the copy stays as it is until the person answers.
                if source_empty {
                    pass.copies.push((calendar.id.clone(), held.len()));
                    return Ok(());
                }
                (Vec::new(), false)
            }
        };

        // What to put, decrypted with the keys the store keeps; none kept, the calendar waits for a window to read it.
        let mut written = Vec::new();
        let mut wrote = Vec::new();
        let mut hidden = Vec::new();
        if !put.is_empty() {
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            match self.account.unlocked_kept(&pgp, &calendar.id).await {
                Ok(Some((bootstrap, keys))) => {
                    for id in &put {
                        let (Some(raw), Some(event)) = (raws.get(id), kept.get(id)) else { continue };
                        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else { continue };
                        let Ok(proton) = serde_json::from_value::<CalendarEvent>(value.clone()) else { continue };
                        let mut vevent = match keys.decrypt(&self.account, &pgp, &bootstrap, &proton).await {
                            Ok(vevent) => vevent,
                            Err(error) => {
                                tracing::warn!(%error, "an event for the system's calendar did not decrypt");
                                continue;
                            }
                        };
                        let (_, _, invited) = edit::people(&vevent, &value, Some(&calendar.email));
                        let declined = invited.is_some_and(|invited| invited.answer == Some(Answer::No));
                        let recorded = Recorded { print: event.print, start: event.start, end: event.end, shown: !declined };
                        if declined {
                            if held.contains(id) {
                                hidden.push(id.clone());
                            }
                        } else {
                            // Cera rings the reminders itself; a copy's own would ring them twice.
                            vevent.alarms.clear();
                            let Some(text) = exporting::vevent_with(&edit::ics(vevent), "") else { continue };
                            written.push((id.clone(), text));
                        }
                        wrote.push((id.clone(), recorded));
                    }
                }
                Ok(None) => pass.waiting.push(calendar.id.clone()),
                Err(error) => {
                    tracing::warn!(%error, "a calendar's keys for the system's calendar did not open");
                    pass.waiting.push(calendar.id.clone());
                }
            }
        }

        // What the person agreed should go is backed up before it goes.
        if backed_up {
            pass.backups.push(self.system.back_up(&place, &gone).await?);
        }
        let mut removed = gone.clone();
        removed.extend(hidden);
        removed.sort();
        removed.dedup();
        let added = written.iter().filter(|(id, _)| !held.contains(id)).count();
        let count = (held.len() + added).saturating_sub(removed.iter().filter(|id| held.contains(*id)).count());
        self.system.put(&place, written, &removed).await?;
        if !gone.is_empty() {
            self.allowed.remove(key);
            tracing::info!(events = gone.len(), "events left a copy in the system's calendar");
        }

        // The record follows the copy: what was written, and nothing the copy does not hold.
        let mut dropped: Vec<String> = record.keys().filter(|id| gone.contains(id) || (!held.contains(*id) && !kept.contains_key(*id))).cloned().collect();
        dropped.sort();
        if let Err(error) = keep_record(tether, &calendar.id, wrote, dropped).await {
            // The copy is ahead of the record: the next pass puts the same again.
            tracing::warn!(%error, "the record of the system's calendar could not be written");
        }
        pass.copies.push((calendar.id.clone(), count));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(events: &[(&str, i64, i64, i64)]) -> HashMap<String, Kept> {
        events.iter().map(|(id, print, start, end)| ((*id).to_owned(), Kept { print: *print, start: *start, end: *end })).collect()
    }

    fn recorded(events: &[(&str, i64, i64, i64)]) -> HashMap<String, Recorded> {
        events.iter().map(|(id, print, start, end)| ((*id).to_owned(), Recorded { print: *print, start: *start, end: *end, shown: true })).collect()
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn what_is_new_or_changed_is_put_and_what_is_in_step_is_not() {
        let kept = kept(&[("a", 1, 0, 10), ("b", 2, 0, 10), ("c", 3, 0, 10)]);
        let record = recorded(&[("a", 1, 0, 10), ("b", 9, 0, 10)]);
        let planned = plan(&kept, &HashSet::new(), &record, &set(&["a", "b"]), true, &[]);
        assert_eq!(planned, Plan { put: vec!["b".into(), "c".into()], gone: vec![] });
    }

    #[test]
    fn an_event_the_copy_lost_is_put_again_though_the_record_has_it() {
        let kept = kept(&[("a", 1, 0, 10)]);
        let record = recorded(&[("a", 1, 0, 10)]);
        assert_eq!(plan(&kept, &HashSet::new(), &record, &HashSet::new(), true, &[]).put, ["a"]);
    }

    #[test]
    fn an_event_goes_only_where_the_store_would_hold_it() {
        let record = recorded(&[("inside", 1, 100, 110), ("beyond", 2, 900, 910), ("unknown", 3, 0, 0)]);
        let held = set(&["inside", "beyond", "stray"]);
        let ranges = [(50, 200)];
        let planned = plan(&HashMap::new(), &HashSet::new(), &record, &held, false, &ranges);
        assert_eq!(planned.gone, ["inside"], "beyond the ranges fetched, and unknown to the record, they stay");
        let planned = plan(&HashMap::new(), &HashSet::new(), &record, &held, true, &ranges);
        assert_eq!(planned.gone, ["beyond", "inside", "stray"], "a whole calendar lacks them all");
    }

    #[test]
    fn an_event_known_only_by_its_times_stays_as_it_was_copied() {
        let record = recorded(&[("a", 1, 0, 10)]);
        let planned = plan(&HashMap::new(), &set(&["a"]), &record, &set(&["a"]), true, &[(0, 100)]);
        assert_eq!(planned, Plan::default());
    }

    #[test]
    fn a_declined_invitation_in_step_is_not_put_again() {
        let kept = kept(&[("a", 1, 0, 10)]);
        let mut record = recorded(&[("a", 1, 0, 10)]);
        record.get_mut("a").expect("recorded").shown = false;
        assert_eq!(plan(&kept, &HashSet::new(), &record, &HashSet::new(), true, &[]), Plan::default());
        assert_eq!(plan(&kept, &HashSet::new(), &record, &set(&["a"]), true, &[]).put, ["a"], "in the copy though declined");
    }

    #[test]
    fn a_store_that_writes_a_series_whole_is_given_all_its_parts() {
        let raws: HashMap<String, String> = [
            ("series", r#"{"UID":"weekly"}"#),
            ("moved", r#"{"UID":"weekly"}"#),
            ("other", r#"{"UID":"once"}"#),
        ]
        .into_iter()
        .map(|(id, raw)| (id.to_owned(), raw.to_owned()))
        .collect();
        assert_eq!(with_whole_series(vec!["moved".into()], &raws), ["moved", "series"], "the series with its occurrence");
        assert_eq!(with_whole_series(vec!["other".into()], &raws), ["other"], "nothing else of another UID");
        assert!(with_whole_series(vec![], &raws).is_empty());
    }

    #[test]
    fn an_empty_source_asks_for_everything_its_copy_holds() {
        assert_eq!(guarded(vec![], true, &set(&["b", "a"])), Guarded::Ask(Why::Empty, vec!["a".into(), "b".into()]));
        assert_eq!(guarded(vec![], true, &HashSet::new()), Guarded::Go(vec![]), "nothing held, nothing to ask");
    }

    #[test]
    fn a_few_go_and_more_ask() {
        let few: Vec<String> = (0..ASK_ABOVE).map(|n| n.to_string()).collect();
        assert_eq!(guarded(few.clone(), false, &HashSet::new()), Guarded::Go(few));
        let many: Vec<String> = (0..=ASK_ABOVE).map(|n| n.to_string()).collect();
        assert_eq!(guarded(many.clone(), false, &HashSet::new()), Guarded::Ask(Why::Many, many));
    }

    #[test]
    fn keys_say_whose_copy_it_is_and_nothing_more() {
        let key = place_key("user-1", "calendar==");
        assert!(of_account(&key, "user-1"));
        assert!(!of_account(&key, "user-2"));
        assert_eq!(key.len(), 33);
        assert!(key.chars().all(|character| character.is_ascii_hexdigit() || character == '-'), "{key}");
        assert_ne!(place_key("user-1", "a"), place_key("user-2", "a"));
        assert_eq!(place_key("user-1", "a"), place_key("user-1", "a"));
    }

    #[test]
    fn a_print_is_the_same_on_every_run() {
        assert_eq!(print("event"), print("event"));
        assert_ne!(print("event"), print("event "));
    }

    #[test]
    fn the_question_says_how_many_and_which() {
        let asking = Asking { key: "k".into(), calendar_id: "c".into(), name: "Work".into(), count: 12, why: Why::Many };
        assert_eq!(asking.words(), "12 events left “Work” at once. Remove them from the system calendar too?");
    }
}
