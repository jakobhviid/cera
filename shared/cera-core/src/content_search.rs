//! Searching what messages say (docs/design/caching.md, "Content search (step 5)"; DESIGN.md, "Search"): the SDK's
//! own index (`mail-search`, Proton's foundation search, in the account's encrypted store), on for every account by
//! default (maintainer, 2026-12-28) with a switch per account to turn it off, and its fill, which walks All Mail newest
//! first and indexes every body without keeping it.
//!
//! **The fill's pace** ([`ContentPace`]): one pace for every account, asked before each request a fill sends (its
//! metadata pages of sixty and its bodies, twenty to a request, as Proton's web app's content search reads them,
//! `third_party/patches/0020`), so the accounts' fills together ask at most once per [`FILL_GAP`], 30 a minute, as
//! the other fills keep to. It waits while no window is in use (Run in Background) and stops the fill when held back
//! (the request guard has stopped anything; the platform adds a metered connection and Power Saver), the checkpoint
//! kept after each batch of bodies: [`OpenAccount::start_content_search`] goes on from there, asking only for what is
//! not indexed yet. Four requests per sixty messages, once (a metadata page and three batches of bodies), the web
//! app's count; new mail adds none, since the SDK's prefetch stores each new body, which queues it for the index.
//!
//! **On by default** ([`OpenAccount::content_search_by_default`]): the SDK's switch starts off in a new store, so the
//! core turns it on once when the account opens, and keeps a record of that in the account's store
//! (`cera_content_search`), so it is done once: from then on the person's switch decides, and an account turned off
//! stays off. An account signed in before this was the default is turned on at its next start, as a new one is.
//!
//! **Off** means nothing is indexed: the SDK queues a stored body for the index only while the account's switch is on
//! (patch 0020), and turning it off deletes the index. The SDK takes its historic-indexing provider for every account
//! of the context at once (`MailContext::new`), so Cera gives it always, and the switch, kept in the account's store
//! by the SDK, decides per account.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_common::historic_mailbox_walker::{HistoricFetchPace, HistoricPace};
use mail_common::search::ContentSearchHistoricIndexingProvider;
use mail_historic_ephemeral_load::{ContentSearchIndexingOrchestrator, ContentSearchIndexingOrchestratorConfig};
use mail_search::{ContentSearchIndexingLastErrorCode, ContentSearchIndexingStatus};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// The least time between two requests of the fills: one every two seconds, 30 a minute (`contacts::FILL_GAP`;
/// docs/design/caching.md, "Pacing every background fill").
pub const FILL_GAP: Duration = crate::contacts::FILL_GAP;

/// The messages one round of a fill indexes: a metadata page of sixty
/// (`mail_historic_ephemeral_load::EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE`, the web app's page).
pub const MESSAGES_PER_ROUND: u64 = mail_historic_ephemeral_load::EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE as u64;
/// The requests a round sends: the page, and its bodies twenty to a request (`mail_api::MAX_MESSAGES_BATCH`, the web
/// app's batch).
pub const REQUESTS_PER_ROUND: u64 = 1 + MESSAGES_PER_ROUND.div_ceil(mail_api::MAX_MESSAGES_BATCH as u64);

/// Whether a fill must stop now: the request guard has stopped anything, a metered connection, Power Saver.
pub type HeldBack = Arc<dyn Fn() -> bool + Send + Sync>;

/// The pace every account's fill keeps (the module's text): shared, so two accounts' fills take turns.
pub struct ContentPace {
    gap: Mutex<Duration>,
    /// When the next request may go; held while a fill waits for it, so fills go one request at a time.
    next: tokio::sync::Mutex<tokio::time::Instant>,
    in_use: tokio::sync::watch::Sender<bool>,
    held_back: Mutex<HeldBack>,
}

impl ContentPace {
    pub(crate) fn new(guard: Arc<crate::guard::Guard>) -> Self {
        Self {
            gap: Mutex::new(FILL_GAP),
            next: tokio::sync::Mutex::new(tokio::time::Instant::now()),
            in_use: tokio::sync::watch::Sender::new(true),
            held_back: Mutex::new(Arc::new(move || !guard.stops_made().is_empty())),
        }
    }

    /// What holds the fills back, beyond the request guard's stops, which always do: the platform's metered
    /// connection and Power Saver. Asked before each request.
    pub fn set_held_back(&self, also: HeldBack, guard: Arc<crate::guard::Guard>) {
        let held: HeldBack = Arc::new(move || !guard.stops_made().is_empty() || also());
        *self.held_back.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = held;
    }

    /// Whether a window is in use: with none, the fills wait (Run in Background), and go on when one is again.
    pub fn set_in_use(&self, in_use: bool) {
        self.in_use.send_replace(in_use);
    }

    /// The least time between two requests ([`FILL_GAP`]); a test sets its own.
    pub fn set_gap(&self, gap: Duration) {
        *self.gap.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = gap;
    }

    pub fn gap(&self) -> Duration {
        *self.gap.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn held_back(&self) -> bool {
        let held = self.held_back.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        held()
    }

    /// Waits until the next request of a fill may go: a window in use, the gap since the last request of any fill.
    /// `false` when held back: the fill stops, its checkpoint kept.
    pub async fn wait(&self) -> bool {
        loop {
            if self.held_back() {
                return false;
            }
            let mut in_use = self.in_use.subscribe();
            if in_use.wait_for(|in_use| *in_use).await.is_err() {
                return false;
            }
            let mut next = self.next.lock().await;
            tokio::time::sleep_until(*next).await;
            if self.held_back() {
                return false;
            }
            // The window went while the gap passed: wait for one again.
            if !*self.in_use.borrow() {
                continue;
            }
            *next = tokio::time::Instant::now() + self.gap();
            return true;
        }
    }

    /// The provider the SDK builds each account's fill with: every fill asks this pace.
    pub(crate) fn provider(self: &Arc<Self>) -> ContentSearchHistoricIndexingProvider {
        let pace = HistoricPace(Arc::new(Asks(Arc::clone(self))));
        Arc::new(move || {
            let config = ContentSearchIndexingOrchestratorConfig { pace: Some(pace.clone()), ..Default::default() };
            Arc::new(ContentSearchIndexingOrchestrator::with_config(config))
        })
    }
}

struct Asks(Arc<ContentPace>);

#[async_trait::async_trait]
impl HistoricFetchPace for Asks {
    async fn before_request(&self) -> bool {
        self.0.wait().await
    }
}

/// Where an account's content search stands, for Preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Off: no index.
    Off,
    /// On, the fill not running: waiting for its start, held back (metered, the guard), or stopped by a failure
    /// (`stopped` says why), to go on at the next start.
    Waiting,
    /// The fill is downloading.
    Downloading,
    /// The person paused it.
    Paused,
    /// Every message is indexed; new mail is indexed as it comes.
    Done,
}

/// An account's content search, read from its store (no request).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentState {
    pub phase: Phase,
    /// Messages fetched so far, and All Mail's count when the fill began (none until its first page).
    pub fetched: u64,
    pub total: Option<u64>,
    pub indexed: u64,
    /// The index's size on disk, in bytes (inside the encrypted store).
    pub size: u64,
    /// Why the last run stopped short, if it did.
    pub stopped: Option<&'static str>,
}

impl ContentState {
    /// Whether the account searches what messages say: on, whatever the fill's progress.
    pub fn on(&self) -> bool {
        self.phase != Phase::Off
    }

    /// "Downloading messages: 4,210 of 10,000", the web app's words; none before the first page or when done.
    pub fn progress(&self) -> Option<String> {
        let total = self.total?;
        if self.phase == Phase::Done {
            return None;
        }
        Some(format!("Downloading messages: {} of {}", thousands(self.fetched.min(total)), thousands(total)))
    }

    /// How long what is left takes at `gap` between requests: four requests per sixty messages.
    pub fn left(&self, gap: Duration) -> Option<Duration> {
        let total = self.total?;
        if self.phase == Phase::Done {
            return None;
        }
        let rounds = total.saturating_sub(self.fetched).div_ceil(MESSAGES_PER_ROUND);
        Some(gap * u32::try_from(rounds * REQUESTS_PER_ROUND).unwrap_or(u32::MAX))
    }
}

/// The question asked before turning the index off, which deletes it: GNOME's dialog and the Mac's alert read it.
pub const OFF_TITLE: &str = "Delete the Index?";
pub const OFF_WORDS: &str = "Searching message content stops, and the index of your messages is deleted from this computer. Turned on again, the messages are downloaded again.";
pub const OFF_CONFIRM: &str = "Delete Index";
pub const OFF_DONE: &str = "The index of your messages was deleted";

/// The two lines under Search Message Content's switch while it is on: how far the download is and how long it has
/// still to go, with the index's size. Both empty while off.
pub fn status_words(state: &ContentState) -> (String, String) {
    let size = size_words(state.size);
    match state.phase {
        Phase::Off => (String::new(), String::new()),
        Phase::Done => ("Every message is searchable".to_owned(), format!("New mail is added as it comes · {size}")),
        Phase::Paused => (state.progress().unwrap_or_else(|| "Paused".to_owned()), format!("Paused · {size}")),
        Phase::Downloading | Phase::Waiting => {
            let progress = state.progress().unwrap_or_else(|| "Downloading messages…".to_owned());
            let left = state.left(FILL_GAP).map(left_words);
            let mut second: Vec<String> = Vec::new();
            match (state.phase, state.stopped) {
                (Phase::Waiting, Some(why)) => second.push(why.to_owned()),
                (Phase::Waiting, None) => second.push("Waiting: it goes on while a Cera window is open, on a connection that is not metered".to_owned()),
                _ => second.extend(left),
            }
            second.push(size);
            (progress, second.join(" · "))
        }
    }
}

impl ContentState {
    /// Whether the fill can be paused or resumed now: it has begun and is not done.
    pub fn pausable(&self) -> bool {
        matches!(self.phase, Phase::Downloading | Phase::Paused | Phase::Waiting) && self.total.is_some()
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    fn state(phase: Phase, fetched: u64, stopped: Option<&'static str>) -> ContentState {
        ContentState { phase, fetched, total: Some(10_000), indexed: fetched, size: 12_400_000, stopped }
    }

    #[test]
    fn the_status_says_how_far_and_how_long_in_the_web_apps_words() {
        assert_eq!(
            status_words(&state(Phase::Downloading, 4_210, None)),
            ("Downloading messages: 4,210 of 10,000".to_owned(), "About 13 minutes left · 12.4 MB".to_owned())
        );
        assert_eq!(status_words(&state(Phase::Paused, 4_210, None)).1, "Paused · 12.4 MB");
        assert_eq!(status_words(&state(Phase::Done, 10_000, None)).0, "Every message is searchable");
        let stopped = status_words(&state(Phase::Waiting, 4_210, Some("Not connected: it goes on when Cera is online")));
        assert_eq!(stopped.1, "Not connected: it goes on when Cera is online · 12.4 MB");
    }
}

/// "About 20 minutes left", "About an hour left", "Less than a minute left".
pub fn left_words(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60);
    match minutes {
        0 | 1 => "Less than a minute left".to_owned(),
        2..=59 => format!("About {minutes} minutes left"),
        60..=89 => "About an hour left".to_owned(),
        _ => format!("About {} hours left", (minutes + 30) / 60),
    }
}

/// A size in the units Files shows: "12.4 MB".
pub fn size_words(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["kB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let mut size = bytes as f64 / 1000.0;
    let mut unit = 0;
    while size >= 1000.0 && unit + 1 < UNITS.len() {
        size /= 1000.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

fn thousands(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Why a run stopped short, in words (`last_error`), or none for a clean stop.
fn stopped_words(code: ContentSearchIndexingLastErrorCode) -> &'static str {
    use ContentSearchIndexingLastErrorCode as Code;
    match code {
        Code::RetryableNetwork => "Not connected: it goes on when Cera is online",
        Code::FatalApi => "Proton refused a request: it goes on at the next start",
        Code::IncompleteWithSkippedBodies => "Some messages could not be read: they are tried again at the next start",
        _ => "The index could not be written: it goes on at the next start",
    }
}

/// What a run of the account's fill is doing in this process, beside what its store says.
#[derive(Default)]
pub(crate) struct Held {
    paused: AtomicBool,
}

impl OpenAccount {
    /// The account's content search, from its store: no request.
    pub async fn content_search(&self) -> Result<ContentState, MailError> {
        let Some(service) = self.context().search_service() else {
            return Ok(ContentState { phase: Phase::Off, fetched: 0, total: None, indexed: 0, size: 0, stopped: None });
        };
        let state = service.load_indexing_state().await.map_err(sdk)?;
        let size = index_size(self).await?;
        let paused = self.content_held().paused.load(Ordering::SeqCst);
        let phase = match state.status {
            _ if !state.enabled => Phase::Off,
            ContentSearchIndexingStatus::Completed => Phase::Done,
            _ if paused => Phase::Paused,
            ContentSearchIndexingStatus::Ongoing => Phase::Downloading,
            _ => Phase::Waiting,
        };
        Ok(ContentState {
            phase,
            fetched: state.messages_fetched_total,
            total: state.mailbox_messages_total,
            indexed: state.messages_indexed_total,
            size,
            stopped: state.last_error.filter(|_| phase == Phase::Waiting).map(stopped_words),
        })
    }

    /// Turns the account's content search on, once, the first time the account opens with this record missing from
    /// its store: the default (the module's text). Whether it turned it on now. The store alone: no request; the fill
    /// starts later, when the platform starts it ([`Self::start_content_search`]).
    pub async fn content_search_by_default(&self) -> Result<bool, MailError> {
        if self.context().search_service().is_none() {
            return Ok(false);
        }
        let mut tether = self.context().user_stash().connection();
        if defaulted(&mut tether).await? {
            return Ok(false);
        }
        self.context().content_search_set_historic_indexing_enabled(true).await.map_err(sdk)?;
        keep_defaulted(&mut tether).await?;
        Ok(true)
    }

    /// Turns content search on or off for the account, as the person asks in Preferences. On, the fill starts (at the
    /// pace); off, it stops and the index is deleted, so nothing of what messages say stays indexed.
    pub async fn set_content_search(&self, on: bool) -> Result<(), MailError> {
        let context = self.context();
        self.content_held().paused.store(false, Ordering::SeqCst);
        // The person's choice is the account's from now on: the default is never given over it.
        keep_defaulted(&mut context.user_stash().connection()).await?;
        if on {
            context.content_search_set_historic_indexing_enabled(true).await.map_err(sdk)?;
            self.start_content_search().await?;
        } else {
            // Off first, so no body stored meanwhile is queued; then the index goes, the run waited for.
            context.content_search_set_historic_indexing_enabled(false).await.map_err(sdk)?;
            context.content_search_clear_historic_indexing_data().await.map_err(sdk)?;
        }
        Ok(())
    }

    /// Pauses the account's fill until [`Self::resume_content_search`] or Cera's next start; what is indexed stays,
    /// and new mail is still indexed as it comes (it needs no request).
    pub async fn pause_content_search(&self) -> Result<(), MailError> {
        self.content_held().paused.store(true, Ordering::SeqCst);
        self.context().content_search_cancel_historic_indexing(false).await.map_err(sdk)
    }

    /// Goes on with a paused fill from where it stopped.
    pub async fn resume_content_search(&self) -> Result<(), MailError> {
        self.content_held().paused.store(false, Ordering::SeqCst);
        self.start_content_search().await.map(|_| ())
    }

    /// Starts the account's fill if its content search is on, not paused and not done; at once a fill is running.
    /// Whether one runs now. The pace decides when its requests go.
    pub async fn start_content_search(&self) -> Result<bool, MailError> {
        if self.content_held().paused.load(Ordering::SeqCst) || self.context().search_service().is_none() {
            return Ok(false);
        }
        let outcome = self.context().content_search_start_historic_indexing().await.map_err(sdk)?;
        Ok(!matches!(outcome, mail_search::ContentSearchStartOutcome::NoWork))
    }

    /// Whether the account searches what messages say (its switch on): the search field says so.
    pub async fn searches_content(&self) -> bool {
        match self.context().search_service() {
            Some(service) => service.load_indexing_state().await.is_ok_and(|state| state.enabled),
            None => false,
        }
    }
}

impl OpenAccount {
    /// The messages whose content matches `words` in the account's index, best first, `count` at most: from the store
    /// alone (no request), so an index hit whose message the store lacks is left out. None with content search off.
    pub async fn content_matches(&self, words: &str, count: usize) -> Result<Vec<crate::finding::Found>, MailError> {
        self.content_matches_where(words, None, count, |_| true).await
    }

    /// As [`Self::content_matches`], only the messages in the local label `label` (none for any) that `keep` keeps.
    ///
    /// **A trap of the SDK's guarded here** (ARCHITECTURE.md, "Using the SDK"): a message deleted at Proton leaves its
    /// entry in the index (the SDK queues its removal by the store's ID and deletes the row in the same write, so the
    /// index worker finds no Proton ID to remove), and the SDK's own search fetches each match the store cannot
    /// resolve, one request each, up to a hundred, when none of them resolves. Here a match is resolved from the store
    /// alone, never fetched, and one whose message the store no longer has (the fill keeps every indexed message's
    /// metadata, so only a deleted message is missing) is removed from the index, as Proton's web app drops a match
    /// its message cache lacks.
    pub(crate) async fn content_matches_where(
        &self,
        words: &str,
        label: Option<u64>,
        count: usize,
        keep: impl Fn(&crate::finding::Found) -> bool,
    ) -> Result<Vec<crate::finding::Found>, MailError> {
        use mail_api::services::proton::common::MessageId;
        use mail_common::models::Message;
        use mail_core_common::models::ModelIdExtension as _;

        let Some(service) = self.context().search_service() else { return Ok(Vec::new()) };
        if words.trim().is_empty() || !service.load_indexing_state().await.is_ok_and(|state| state.enabled) {
            return Ok(Vec::new());
        }
        let tether = self.context().user_stash().connection();
        let mut hits: Vec<(f64, String)> = service
            .search_local_with_metadata(words)
            .await
            .map_err(sdk)?
            .into_iter()
            .map(|hit| (f64::from(hit.score()), hit.identifier().to_string()))
            .collect();
        // Best first, as the SDK's search orders them; ties by Proton ID, so the order is the same each time.
        hits.sort_by(|(score_a, id_a), (score_b, id_b)| score_b.total_cmp(score_a).then_with(|| id_a.cmp(id_b)));
        let mut found = Vec::new();
        let mut gone = Vec::new();
        // Best first: a filter that keeps few looks at a bounded number, so a word in every message stays quick.
        for (_, remote) in hits.into_iter().take(count.saturating_mul(LOOKED_AT_PER_KEPT)) {
            if found.len() >= count {
                break;
            }
            let Some(message) = Message::find_by_remote_id(MessageId::from(remote.clone()), &tether).await.map_err(sdk)? else {
                gone.push(remote);
                continue;
            };
            if message.deleted {
                continue;
            }
            if let Some(label) = label
                && !labelled(&tether, message.local_id.map_or(0, |id| id.as_u64()), label).await?
            {
                continue;
            }
            let candidate = crate::finding::Found { remote: Some(remote), row: crate::mail::row(message) };
            if keep(&candidate) {
                found.push(candidate);
            }
        }
        drop(tether);
        for remote in &gone {
            if let Err(error) = service.remove_message(&MessageId::from(remote.clone())).await {
                tracing::info!(%error, "a deleted message's entry could not be removed from the content index");
            }
        }
        if !gone.is_empty() {
            tracing::info!(removed = gone.len(), "content index: entries of messages no longer on this computer removed");
        }
        Ok(found)
    }
}

/// How many of the index's hits are looked at for each one kept, at most, when a place or the tokens filter them.
const LOOKED_AT_PER_KEPT: usize = 25;

/// Whether the message of local ID `message` has the local label `label`: is in that place.
async fn labelled(tether: &mail_stash::stash::Tether, message: u64, label: u64) -> Result<bool, MailError> {
    let params: Vec<Box<dyn mail_stash::rusqlite::ToSql + Send>> = vec![Box::new(message as i64), Box::new(label as i64)];
    tether
        .do_query(
            "SELECT COUNT(*) FROM message_labels WHERE local_message_id = ? AND local_label_id = ?",
            params,
            |mut found| found.next().ok().flatten().and_then(|row| row.get::<_, i64>(0).ok()).is_some_and(|count| count > 0),
        )
        .await
        .map_err(sdk)
}

// Cera's record that an account's content search was given its default lives in the account's own store, beside the
// SDK's switch: it goes with the account, and with the switch when the SDK starts the store over.

async fn default_table(tether: &mut mail_stash::stash::Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), mail_stash::stash::StashError> {
            tx.execute("CREATE TABLE IF NOT EXISTS cera_content_search (id INTEGER PRIMARY KEY CHECK (id = 0), defaulted INTEGER NOT NULL)", vec![])
                .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Whether the account's content search was given its default, or the person has chosen.
async fn defaulted(tether: &mut mail_stash::stash::Tether) -> Result<bool, MailError> {
    default_table(tether).await?;
    let kept = tether.query_value_opt::<i64>("SELECT defaulted AS value FROM cera_content_search WHERE id = 0", vec![]).await.map_err(sdk)?;
    Ok(kept.is_some())
}

async fn keep_defaulted(tether: &mut mail_stash::stash::Tether) -> Result<(), MailError> {
    default_table(tether).await?;
    tether
        .write_tx(async |tx| -> Result<(), mail_stash::stash::StashError> {
            tx.execute("INSERT OR IGNORE INTO cera_content_search (id, defaulted) VALUES (0, 1)", vec![]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The bytes of the account's index blobs.
async fn index_size(account: &OpenAccount) -> Result<u64, MailError> {
    let tether = account.context().user_stash().connection();
    tether
        .do_query("SELECT COALESCE(SUM(LENGTH(blob_data)), 0) FROM search_index_blobs", Vec::new(), |mut found| {
            found.next().ok().flatten().and_then(|row| row.get::<_, i64>(0).ok()).map_or(0, i64::unsigned_abs)
        })
        .await
        .map_err(sdk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Arc<crate::guard::Guard> {
        Arc::new(crate::guard::Guard::new(crate::guard::LIMITS))
    }

    #[tokio::test(start_paused = true)]
    async fn the_fills_ask_one_request_per_gap_together() {
        let pace = Arc::new(ContentPace::new(guard()));
        let started = tokio::time::Instant::now();
        let (one, two) = (Arc::clone(&pace), Arc::clone(&pace));
        let a = tokio::spawn(async move { (one.wait().await, one.wait().await) });
        let b = tokio::spawn(async move { (two.wait().await, two.wait().await) });
        assert_eq!(a.await.unwrap(), (true, true));
        assert_eq!(b.await.unwrap(), (true, true));
        // Four requests in all: the first at once, then one per gap.
        assert_eq!(started.elapsed(), FILL_GAP * 3);
    }

    #[tokio::test(start_paused = true)]
    async fn with_no_window_in_use_a_fill_waits_and_goes_on_when_one_is() {
        let pace = Arc::new(ContentPace::new(guard()));
        pace.set_in_use(false);
        let waiting = tokio::spawn({
            let pace = Arc::clone(&pace);
            async move { pace.wait().await }
        });
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert!(!waiting.is_finished(), "a fill asked with no window in use");
        pace.set_in_use(true);
        assert!(waiting.await.unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn held_back_a_fill_stops() {
        let pace = Arc::new(ContentPace::new(guard()));
        let metered = Arc::new(AtomicBool::new(false));
        let held = Arc::clone(&metered);
        pace.set_held_back(Arc::new(move || held.load(Ordering::SeqCst)), guard());
        assert!(pace.wait().await);
        metered.store(true, Ordering::SeqCst);
        assert!(!pace.wait().await, "a fill went on, metered");
    }

    #[test]
    fn progress_and_time_left_in_the_web_apps_words() {
        let state = ContentState {
            phase: Phase::Downloading,
            fetched: 4_210,
            total: Some(10_000),
            indexed: 4_200,
            size: 0,
            stopped: None,
        };
        assert_eq!(state.progress().as_deref(), Some("Downloading messages: 4,210 of 10,000"));
        // 5,790 left: 97 rounds of four requests, 2 s apart.
        assert_eq!(REQUESTS_PER_ROUND, 4);
        assert_eq!(state.left(FILL_GAP), Some(Duration::from_secs(776)));
        assert_eq!(left_words(Duration::from_secs(776)), "About 13 minutes left");
        assert_eq!(left_words(Duration::from_secs(1160)), "About 20 minutes left");
        assert_eq!(left_words(Duration::from_secs(30)), "Less than a minute left");
        assert_eq!(left_words(Duration::from_secs(3600)), "About an hour left");
        assert_eq!(size_words(12_400_000), "12.4 MB");
        let done = ContentState { phase: Phase::Done, ..state };
        assert_eq!(done.progress(), None);
    }
}
