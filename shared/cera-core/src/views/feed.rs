//! A list's feed for a window (ARCHITECTURE.md, "How state reaches the windows": "the bridge is a feed of these
//! views"), the same for GNOME and the Mac: the view is kept current on the core's runtime, the window is woken once
//! when there is something new, and takes, on its own thread, what changed since its last take. A burst of changes
//! wakes it once, and a window busy elsewhere takes them together, as Vox Nubis's feeds do.

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::diff::{Changes, changes};
use super::live::{AccountFailed, Held, MergedView, fingerprint};
use crate::mail::MessageRow;
use crate::searching::Origin;

/// One row of a feed, with its account (its place in the views the feed was made from).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedRow {
    pub account: usize,
    pub row: MessageRow,
    /// Where a search's row was found, said in its tooltip and to a screen reader, never as a mark (DESIGN.md,
    /// "Search"); none for a place's rows.
    pub found: Option<Origin>,
    /// One line of the message's text (a conversation's newest message's) where the store holds its body, for a
    /// Relaxed row's preview line (`crate::previews`); none where it does not, filled in when the body arrives.
    pub preview: Option<String>,
}

/// What changed since the last take ([`Feed::take`]).
#[derive(Debug)]
pub struct Taken {
    /// The changes, by place, from the rows last taken to the rows now (everything inserted at the first take).
    pub changes: Changes,
    /// The rows inserted and changed, each with its place in the list now, in rising order: the window needs no
    /// other row's content.
    pub rows: Vec<(usize, FeedRow)>,
    /// How many rows the list has now.
    pub count: usize,
    /// Every account's rows are loaded: no more to ask for.
    pub complete: bool,
    /// Accounts that failed since the last take; the others go on.
    pub failed: Vec<AccountFailed>,
    /// A list read from the store that does not hold the place whole yet: how many rows it has, of how many.
    pub partial: Option<(u64, u64)>,
    /// A list that asks Proton for no more, and why: offline, or the request guard's stop. One banner says it, and the
    /// feed asks again once it is over.
    pub held: Option<Held>,
    /// A page is asked of Proton and has not come: a window that shows rows meanwhile says "Updating…" if it takes
    /// long (caching step 4). Reading it asks nothing.
    pub asking: bool,
    /// The accounts the list stopped waiting for at the first paint's deadline that have brought nothing yet: the
    /// window says it is still loading their mail.
    pub late: Vec<usize>,
}

/// How often a held feed looks, asking Proton nothing, whether what held it is over.
const HELD_LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

struct Shared {
    /// The rows now.
    latest: Vec<FeedRow>,
    complete: bool,
    partial: Option<(u64, u64)>,
    held: Option<Held>,
    asking: bool,
    late: Vec<usize>,
    /// The rows as last taken, by key and fingerprint.
    taken: Vec<((usize, u64), u64)>,
    /// The window was woken and has not taken since.
    woken: bool,
    failed: Vec<AccountFailed>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// A merged view fed to a window. Dropping it closes the view.
pub struct Feed {
    shared: Arc<Mutex<Shared>>,
    asks: mpsc::UnboundedSender<()>,
    task: AbortHandle,
}

impl Feed {
    /// Feeds `view` to a window: `wake` is called, on one of the core's threads, when there is something to take, and
    /// not again until the window takes. To be made inside the core's runtime.
    pub fn new(view: MergedView, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            latest: Vec::new(),
            complete: false,
            partial: None,
            held: None,
            asking: false,
            late: Vec::new(),
            taken: Vec::new(),
            woken: false,
            failed: Vec::new(),
        }));
        let (asks, asked) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(view, Arc::clone(&shared), Arc::new(wake), asked)).abort_handle();
        Self { shared, asks, task }
    }

    /// What changed since the last take.
    pub fn take(&self) -> Taken {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        let now = keyed(&shared.latest);
        let found = changes(&shared.taken, &now);
        let mut places: Vec<usize> = found.inserted.iter().chain(&found.changed).copied().collect();
        places.sort_unstable();
        let rows = places.into_iter().map(|at| (at, shared.latest[at].clone())).collect();
        shared.taken = now;
        shared.woken = false;
        Taken {
            changes: found,
            rows,
            count: shared.latest.len(),
            complete: shared.complete,
            failed: std::mem::take(&mut shared.failed),
            partial: shared.partial,
            held: shared.held,
            asking: shared.asking,
            late: shared.late.clone(),
        }
    }

    /// Every row now, in the list's order: what a list kept elsewhere (the Mac's, over the wire) diffs by key itself.
    pub fn rows(&self) -> Vec<FeedRow> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner).latest.clone()
    }

    /// Asks for the next page, as a list does while it is not full or the person scrolls to its end. The view asks
    /// Proton only when it has more and no ask is on its way, so asking often costs nothing.
    pub fn more(&self) {
        let _ = self.asks.send(());
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn keyed(rows: &[FeedRow]) -> Vec<((usize, u64), u64)> {
    // Where a row was found is part of what it shows: a row of this computer's that Proton finds too is drawn again.
    rows.iter().map(|feed| ((feed.account, feed.row.id), fingerprint(&feed.row) ^ origin_mark(feed.found) ^ preview_mark(&feed.preview))).collect()
}

/// The line a row shows is part of what it draws: a row whose line arrived is drawn again.
fn preview_mark(preview: &Option<String>) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    preview.hash(&mut hasher);
    hasher.finish().rotate_left(17)
}

fn origin_mark(found: Option<Origin>) -> u64 {
    match found {
        None => 0,
        Some(Origin::ThisComputer) => 1,
        Some(Origin::Proton) => 2,
        Some(Origin::Both) => 3,
    }
}

/// How long after a body is stored the lines are read again, once for a burst of them (the content search's fill
/// stores many a second).
const BODIES_SETTLE: std::time::Duration = std::time::Duration::from_millis(600);

/// Rings once for every change of an open account's stored bodies, for as long as it is held.
struct BodyRing {
    rung: Arc<tokio::sync::Notify>,
    watchers: Vec<AbortHandle>,
}

impl BodyRing {
    fn of(view: &MergedView) -> Self {
        let rung = Arc::new(tokio::sync::Notify::new());
        let watchers = view
            .contexts()
            .into_iter()
            .flatten()
            .map(|context| {
                let rung = Arc::clone(&rung);
                tokio::spawn(async move {
                    let Ok(watch) = crate::previews::watch_bodies(&context).await else { return };
                    // A body stored before the watch began rang nothing: the rows are looked at once now it has.
                    rung.notify_one();
                    drop(context);
                    while watch.receiver.recv_async().await.is_ok() {
                        rung.notify_one();
                    }
                })
                .abort_handle()
            })
            .collect();
        Self { rung, watchers }
    }
}

impl Drop for BodyRing {
    fn drop(&mut self) {
        for watcher in &self.watchers {
            watcher.abort();
        }
    }
}

/// A view's rows with the lines the store holds of them: read, and kept between reads.
struct Lines {
    previews: crate::previews::Previews,
}

impl Lines {
    /// Reads the lines the rows lack from the store (no request); `again` also looks anew at rows whose body was not
    /// held when last looked at.
    async fn read(&mut self, view: &MergedView, again: bool) {
        // The contexts are held weakly by the view: taken for the read, let go again after.
        let contexts = view.contexts();
        let rows = view.rows();
        let shown: Vec<(usize, &crate::mail::MessageRow)> = rows.iter().map(|(account, row)| (*account, row)).collect();
        self.previews.keep(&shown);
        self.previews.fill(&contexts, &shown, again).await;
    }
}

async fn run(mut view: MergedView, shared: Arc<Mutex<Shared>>, wake: Wake, mut asked: mpsc::UnboundedReceiver<()>) {
    let bodies = BodyRing::of(&view);
    let mut lines = Lines { previews: crate::previews::Previews::default() };
    let mut settle: Option<tokio::time::Instant> = None;
    lines.read(&view, false).await;
    publish(&view, &lines.previews, &shared, &wake, None);
    let mut look = tokio::time::interval(HELD_LOOK_EVERY);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first paint's deadline: from then the list shows what the accounts that answered have.
    let first_paint = tokio::time::sleep(super::live::FIRST_PAINT);
    tokio::pin!(first_paint);
    let mut painted = false;
    loop {
        tokio::select! {
            () = &mut first_paint, if !painted => {
                painted = true;
                if view.first_paint_due() {
                    lines.read(&view, false).await;
                    publish(&view, &lines.previews, &shared, &wake, None);
                }
            }
            update = view.next_update() => match update {
                Ok(update) => {
                    let failed = view.apply(update).await.err();
                    lines.read(&view, false).await;
                    publish(&view, &lines.previews, &shared, &wake, failed);
                }
                Err(closed) => {
                    publish(&view, &lines.previews, &shared, &wake, Some(closed));
                    break;
                }
            },
            // A body was stored: the lines the rows lack are read again once the burst has settled, from the store.
            // The wait is a deadline of the loop's own, never a sleep in it: the list's updates and its asks go on.
            () = bodies.rung.notified() => {
                settle.get_or_insert_with(|| tokio::time::Instant::now() + BODIES_SETTLE);
            },
            () = async { tokio::time::sleep_until(settle.unwrap_or_else(tokio::time::Instant::now)).await }, if settle.is_some() => {
                settle = None;
                lines.read(&view, true).await;
                publish(&view, &lines.previews, &shared, &wake, None);
            },
            // Held, whether what held it is over; the one ask for each held list goes when it is.
            _ = look.tick(), if view.waiting() => {
                let failed = view.release().await.err();
                lines.read(&view, false).await;
                publish(&view, &lines.previews, &shared, &wake, failed);
            }
            ask = asked.recv() => match ask {
                Some(()) => {
                    let failed = view.load_more().await.err();
                    lines.read(&view, false).await;
                    publish(&view, &lines.previews, &shared, &wake, failed);
                }
                None => break,
            },
        }
    }
}

/// Puts the view's rows where the window takes them, and wakes it if they moved and it is not woken already.
fn publish(view: &MergedView, previews: &crate::previews::Previews, shared: &Mutex<Shared>, wake: &Wake, failed: Option<AccountFailed>) {
    let latest: Vec<FeedRow> = view
        .rows()
        .into_iter()
        .map(|(account, row)| FeedRow {
            account,
            found: view.origin(account, row.id),
            preview: previews.line(account, &row).map(str::to_owned),
            row,
        })
        .collect();
    let complete = view.complete();
    let partial = view.partial();
    let held = view.held();
    let asking = view.asking();
    let late = view.late();
    let wakes = {
        let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
        let moved = keyed(&latest) != keyed(&shared.latest)
            || complete != shared.complete
            || partial != shared.partial
            || held != shared.held
            || asking != shared.asking
            || late != shared.late
            || failed.is_some();
        shared.latest = latest;
        shared.complete = complete;
        shared.partial = partial;
        shared.held = held;
        shared.asking = asking;
        shared.late = late;
        shared.failed.extend(failed);
        let wakes = moved && !shared.woken;
        shared.woken |= wakes;
        wakes
    };
    // Outside the lock: a window may take at once, on this thread.
    if wakes {
        wake();
    }
}
