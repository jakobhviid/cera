//! The system's calendars and address books followed as they change (`cera_core::system_changes`; ARCHITECTURE.md,
//! "Calendars in from the system"), against the fake Proton and a platform that says when a source changed: a change
//! runs that source alone, a burst of them once, a ring with nothing changed asks Proton nothing, and one that may not
//! start waits. The counts of what it asks Proton are in `requests.rs`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::contacts::SystemCard;
use cera_core::core::OpenAccount;
use cera_core::system_calendars::{Calendars, Runner, Source};
use cera_core::system_changes::{Changes, Timing};
use cera_core::system_contacts::{Access, Books, Runner as BookRunner, SystemBook};
use tokio::sync::mpsc;

use crate::calendars_from_system::{SOURCE, single, synced_account};
use crate::calendar::CALENDAR;

pub(crate) const OTHER: &str = "4d5e6f-other-calendar";

/// Short waits, so a test does not sit through the real ones, and no gap between runs: what these tests assert holds
/// whatever the machine's pace because each waits for what the code does (a read, a run ended), never for a time. The
/// quiet period, the most and the gap are the follower's own tests on a clock of their own (`system_changes`).
pub(crate) const TIMING: Timing = Timing { quiet: Duration::from_millis(60), most: Duration::from_millis(400), min_gap: Duration::ZERO, retry: Duration::from_millis(50) };

/// Calendars that keep their events and ring where a test says they changed, as EDS's views do: each read and each
/// following is counted.
#[derive(Default)]
pub(crate) struct Changing {
    events: Mutex<HashMap<String, Vec<String>>>,
    rings: Mutex<HashMap<String, mpsc::Sender<()>>>,
    reads: Mutex<HashMap<String, usize>>,
    followed: AtomicUsize,
    /// The platform cannot say when a calendar changes.
    pub(crate) deaf: AtomicBool,
}

impl Changing {
    pub(crate) fn holds(&self, source: &str, events: Vec<String>) {
        self.events.lock().unwrap().insert(source.to_owned(), events);
    }

    /// The system reports a change in `source`.
    pub(crate) fn rings(&self, source: &str) {
        let ring = self.rings.lock().unwrap().get(source).cloned();
        if let Some(ring) = ring {
            let _ = ring.try_send(());
        }
    }

    /// Whether the channel of `source` is held by a follower.
    pub(crate) fn heard(&self, source: &str) -> bool {
        self.rings.lock().unwrap().get(source).is_some_and(|ring| !ring.is_closed())
    }

    pub(crate) fn reads(&self, source: &str) -> usize {
        self.reads.lock().unwrap().get(source).copied().unwrap_or(0)
    }

    pub(crate) fn followed(&self) -> usize {
        self.followed.load(Ordering::SeqCst)
    }

    /// The service's channel for `source` closed, as it does when EDS goes away.
    pub(crate) fn goes_away(&self, source: &str) {
        self.rings.lock().unwrap().remove(source);
    }
}

#[async_trait::async_trait]
impl Calendars for Changing {
    async fn access(&self) -> Access {
        Access::Allowed
    }
    async fn ask(&self) -> Access {
        Access::Allowed
    }
    async fn calendars(&self) -> Result<Vec<Source>, String> {
        Ok([(SOURCE, "Personal"), (OTHER, "Other")].into_iter().map(|(id, name)| Source { id: id.into(), name: name.into(), place: String::new() }).collect())
    }
    async fn events(&self, calendar: &str) -> Result<Vec<String>, String> {
        *self.reads.lock().unwrap().entry(calendar.to_owned()).or_default() += 1;
        Ok(self.events.lock().unwrap().get(calendar).cloned().unwrap_or_default())
    }
    async fn changes(&self, calendar: &str) -> Changes {
        if self.deaf.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let (ring, rings) = mpsc::channel(1);
        self.rings.lock().unwrap().insert(calendar.to_owned(), ring);
        self.followed.fetch_add(1, Ordering::SeqCst);
        Ok(Some(rings))
    }
}

/// Waits until `test` holds, or fails.
pub(crate) async fn until(what: &str, test: impl Fn() -> bool) {
    let began = tokio::time::Instant::now();
    while !test() {
        assert!(began.elapsed() < Duration::from_secs(10), "never: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The fake Proton with two system calendars chosen into its calendar, each holding an event, synced once and followed.
pub(crate) async fn following() -> (crate::common::FakeProton, cera_core::core::Core, Arc<OpenAccount>, Arc<Changing>, Arc<Runner>) {
    let (fake, core, account, _events) = synced_account().await;
    account.choose_calendar_from_system(OTHER, "Other", Some(CALENDAR)).await.expect("chosen");
    let account = Arc::new(account);
    let system = Arc::new(Changing::default());
    system.holds(SOURCE, vec![single(1, 5)]);
    system.holds(OTHER, vec![single(2, 6)]);
    let runner = Runner::timed(system.clone(), TIMING);
    runner.run(vec![account.clone()]);
    until("the first run", || !runner.running()).await;
    assert_eq!(runner.state(&account.user_id, SOURCE).line(false), "1 event added", "{:?}", runner.state(&account.user_id, SOURCE));
    runner.follow(vec![account.clone()]).await;
    until("both followed", || system.heard(SOURCE) && system.heard(OTHER)).await;
    (fake, core, account, system, runner)
}

fn line(runner: &Runner, account: &OpenAccount, source: &str) -> String {
    runner.state(&account.user_id, source).line(true)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_the_system_reports_runs_that_calendar_alone() {
    let (_fake, _core, account, system, runner) = following().await;
    let (mine, other) = (system.reads(SOURCE), system.reads(OTHER));
    system.holds(SOURCE, vec![single(1, 5), single(3, 7), single(5, 8)]);
    system.rings(SOURCE);
    until("the new events synced", || line(&runner, &account, SOURCE) == "2 events added").await;
    assert_eq!(system.reads(SOURCE), mine + 1);
    assert_eq!(system.reads(OTHER), other, "the other calendar is not read for it");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ring_with_nothing_changed_is_a_read_of_the_calendar_and_asks_nothing() {
    let (fake, _core, account, system, runner) = following().await;
    let before = system.reads(SOURCE);
    let requests = fake.settled_exactly().await;
    // Rung in a burst, the calendar the same as it was. How many runs a burst is, and how far apart, is the follower's
    // own test on a clock of its own (`system_changes`); here is what a run of an unchanged calendar asks.
    for _ in 0..20 {
        system.rings(SOURCE);
    }
    until("the calendar read", || system.reads(SOURCE) > before).await;
    until("the run ended", || !runner.running()).await;
    assert_eq!(fake.settled_exactly().await, requests, "nothing changed, nothing asked: {:#?}", fake.requests_after(requests).await);
    assert_eq!(line(&runner, &account, SOURCE), "In step: 1 event");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_may_not_start_waits_and_is_made_when_it_may() {
    let (_fake, _core, account, system, runner) = following().await;
    let allowed = Arc::new(AtomicBool::new(false));
    let gate = allowed.clone();
    // Asked of each time the follower would start the run: it says no until the test lets it.
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    runner.allow_background(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        gate.load(Ordering::SeqCst)
    });
    let before = system.reads(SOURCE);
    system.holds(SOURCE, vec![single(1, 5), single(3, 7), single(5, 8), single(6, 9)]);
    system.rings(SOURCE);
    until("asked to start three times", || asked.load(Ordering::SeqCst) >= 3).await;
    assert_eq!(system.reads(SOURCE), before, "held back while it may not start");
    allowed.store(true, Ordering::SeqCst);
    until("the held change synced", || line(&runner, &account, SOURCE) == "3 events added").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_let_go_of_is_no_longer_followed_and_one_chosen_is() {
    let (_fake, _core, account, system, runner) = following().await;
    runner.choose(&account, OTHER, "Other", None).await.expect("let go");
    until("the other let go", || !system.heard(OTHER)).await;
    assert!(system.heard(SOURCE), "the one still chosen is followed");
    let followed = system.followed();
    runner.choose(&account, OTHER, "Other", Some(CALENDAR)).await.expect("chosen again");
    until("followed again", || system.heard(OTHER) && system.followed() == followed + 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_followed_again_after_the_service_went_away_is_run_once_for_what_it_missed() {
    let (_fake, _core, account, system, runner) = following().await;
    let before = system.reads(SOURCE);
    system.goes_away(SOURCE);
    // Changed meanwhile, with nobody to hear it.
    system.holds(SOURCE, vec![single(1, 5), single(3, 7), single(4, 8), single(5, 9), single(6, 10)]);
    until("heard again", || system.heard(SOURCE)).await;
    until("what was missed synced", || line(&runner, &account, SOURCE) == "4 events added").await;
    assert_eq!(system.reads(SOURCE), before + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_platform_that_cannot_say_is_left_to_the_timed_run_and_one_that_can_is_not_run_by_it() {
    let (_fake, _core, account, system, runner) = following().await;
    let (mine, other) = (system.reads(SOURCE), system.reads(OTHER));
    // Both followed: the timed run leaves them alone.
    runner.run_unfollowed(vec![account.clone()]);
    until("the timed run ended", || !runner.running()).await;
    assert_eq!((system.reads(SOURCE), system.reads(OTHER)), (mine, other));
    // One no longer heard is run by it.
    system.goes_away(OTHER);
    until("the other not heard", || !system.heard(OTHER)).await;
    runner.run_unfollowed(vec![account.clone()]);
    until("the timed run read it", || system.reads(OTHER) > other).await;
    until("the timed run ended", || !runner.running()).await;
    assert_eq!(system.reads(SOURCE), mine, "the calendar still heard is not read");
}

/// Address books that keep their cards and ring where a test says.
#[derive(Default)]
pub(crate) struct Ringing {
    cards: Mutex<HashMap<String, Vec<SystemCard>>>,
    rings: Mutex<HashMap<String, mpsc::Sender<()>>>,
    reads: Mutex<HashMap<String, usize>>,
}

pub(crate) const PERSONAL: &str = "1a2b3c-system-address-book";

impl Ringing {
    pub(crate) fn holds(&self, cards: Vec<SystemCard>) {
        self.cards.lock().unwrap().insert(PERSONAL.into(), cards);
    }

    /// The system reports a change in the book.
    pub(crate) fn rings(&self) {
        let ring = self.rings.lock().unwrap().get(PERSONAL).cloned();
        if let Some(ring) = ring {
            let _ = ring.try_send(());
        }
    }

    pub(crate) fn heard(&self) -> bool {
        self.rings.lock().unwrap().get(PERSONAL).is_some_and(|ring| !ring.is_closed())
    }

    pub(crate) fn reads(&self) -> usize {
        self.reads.lock().unwrap().get(PERSONAL).copied().unwrap_or(0)
    }
}

/// The fake Proton with a system address book of `count` contacts chosen into the account, synced once and followed.
pub(crate) async fn following_book(
    count: usize,
) -> (crate::common::FakeProton, cera_core::core::Core, Arc<OpenAccount>, Arc<Ringing>, Arc<BookRunner>) {
    use crate::system_contacts::{book, synced_account};
    let (fake, core, account) = synced_account().await;
    let account = Arc::new(account);
    let system = Arc::new(Ringing::default());
    system.holds(book(count));
    let runner = BookRunner::timed(system.clone(), TIMING);
    runner.run(vec![account.clone()]);
    until("the first run", || !runner.running()).await;
    assert_eq!(runner.state(&account.user_id, PERSONAL).line(true), format!("{count} contacts added"));
    runner.follow(vec![account.clone()]).await;
    until("followed", || system.heard()).await;
    (fake, core, account, system, runner)
}

#[async_trait::async_trait]
impl Books for Ringing {
    async fn access(&self) -> Access {
        Access::Allowed
    }
    async fn ask(&self) -> Access {
        Access::Allowed
    }
    async fn books(&self) -> Result<Vec<SystemBook>, String> {
        Ok(vec![SystemBook { id: PERSONAL.into(), name: "Personal".into(), place: String::new() }])
    }
    async fn cards(&self, book: &str) -> Result<Vec<SystemCard>, String> {
        *self.reads.lock().unwrap().entry(book.to_owned()).or_default() += 1;
        Ok(self.cards.lock().unwrap().get(book).cloned().unwrap_or_default())
    }
    async fn changes(&self, book: &str) -> Changes {
        let (ring, rings) = mpsc::channel(1);
        self.rings.lock().unwrap().insert(book.to_owned(), ring);
        Ok(Some(rings))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_book_changed_in_the_system_is_synced_when_it_changes() {
    use crate::system_contacts::{book, person};
    let (fake, _core, account, system, runner) = following_book(3).await;

    // One contact's number changed in the book: the book is read, one contact is asked of Proton.
    let requests = fake.settled_exactly().await;
    let mut cards = book(3);
    cards[1] = person(1, "+45 2000 9999");
    system.holds(cards);
    system.rings();
    until("the change synced", || runner.state(&account.user_id, PERSONAL).line(true) == "1 contact changed").await;
    let asked = fake.requests_after(requests).await;
    assert_eq!(asked.len(), 2, "{asked:#?}");
    assert!(asked[0].starts_with("GET /api/contacts/v4/contacts/c-"), "the contact's card as Proton has it now: {asked:#?}");
    assert_eq!(asked[1], "POST /api/contacts/v4/contacts", "the changed card put in its place: {asked:#?}");
}
