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
    rows.iter().map(|feed| ((feed.account, feed.row.id), fingerprint(&feed.row) ^ origin_mark(feed.found))).collect()
}

fn origin_mark(found: Option<Origin>) -> u64 {
    match found {
        None => 0,
        Some(Origin::ThisComputer) => 1,
        Some(Origin::Proton) => 2,
        Some(Origin::Both) => 3,
    }
}

async fn run(mut view: MergedView, shared: Arc<Mutex<Shared>>, wake: Wake, mut asked: mpsc::UnboundedReceiver<()>) {
    publish(&view, &shared, &wake, None);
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
                    publish(&view, &shared, &wake, None);
                }
            }
            update = view.next_update() => match update {
                Ok(update) => {
                    let failed = view.apply(update).await.err();
                    publish(&view, &shared, &wake, failed);
                }
                Err(closed) => {
                    publish(&view, &shared, &wake, Some(closed));
                    break;
                }
            },
            // Held, whether what held it is over; the one ask for each held list goes when it is.
            _ = look.tick(), if view.waiting() => {
                let failed = view.release().await.err();
                publish(&view, &shared, &wake, failed);
            }
            ask = asked.recv() => match ask {
                Some(()) => {
                    let failed = view.load_more().await.err();
                    publish(&view, &shared, &wake, failed);
                }
                None => break,
            },
        }
    }
}

/// Puts the view's rows where the window takes them, and wakes it if they moved and it is not woken already.
fn publish(view: &MergedView, shared: &Mutex<Shared>, wake: &Wake, failed: Option<AccountFailed>) {
    let latest: Vec<FeedRow> =
        view.rows().into_iter().map(|(account, row)| FeedRow { account, found: view.origin(account, row.id), row }).collect();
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
