//! The Calendar app's views (DESIGN.md, "The Calendar window"; docs/design/mac.md, 3.3; 10D): the sidebar's calendars
//! and a period laid out, as GNOME's window reads and draws them (`crate::calendar_window`). Every open account's
//! calendars are listed once for every app (`OpenAccount::calendars`, the list Proton gives kept a few minutes, and the
//! person's calendar settings, as GNOME's window lists them as it opens), and listed again when Proton says one is
//! gone. A period's days are read once for every app with the same days open (`OpenAccount::period_read`, the store,
//! and Proton for what the store lacks of them), again a moment after the store rings (`calendar_window::ring_wait`),
//! and a step that comes quickly after another waits before asking Proton (`calendar::Steps`), so a run of steps asks
//! only for the days stopped on. Which calendars show is kept on this computer (`calendar::shown`), or with Show and
//! Hide Calendars on Every Device written to Proton, as GNOME's window keeps it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use cera_calendar::view::{self, Period, View};
use cera_wire::calendar::CalendarView;
use cera_wire::frame::Frame;
use cera_wire::messages::{Command, Outcome, ViewId};
use cera_wire::views::{Rows, ViewChanges};
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use tokio::sync::{mpsc, watch};

use super::Served;
use super::views::{Shared, feed, shared};
use crate::booking::MayMake;
use crate::booking_form::AccountPages;
use crate::calendar::shown::{self, Shown};
use crate::calendar::{CalendarInfo, CalendarSettings, Steps, out_of_reach};
use crate::calendar_window::{self as window, Item, Listed, Look};
use crate::core::OpenAccount;
use crate::mail::MailError;
use crate::preferences::Preferences;
use crate::states::{Notice, Window};

/// How often a period held offline looks whether its accounts are back, asking Proton nothing.
const BACK_ONLINE_EVERY: Duration = Duration::from_secs(5);

/// How long a period's reading is kept after its last view closes.
const LINGER: Duration = Duration::from_secs(3);

/// How often a period's rows are made again with nothing read: an event that ends is drawn quieter the minute it does.
const MINUTE: Duration = Duration::from_secs(60);

/// One open account's calendars as the windows list them.
#[derive(Clone)]
pub(super) struct Account {
    user_id: String,
    label: String,
    open: Arc<OpenAccount>,
    calendars: Result<Vec<CalendarInfo>, String>,
    settings: Option<CalendarSettings>,
    week_start: Option<Weekday>,
}

/// Every open account's calendars, and which show.
#[derive(Clone, Default)]
pub(super) struct Lists {
    /// None until the accounts are first listed.
    accounts: Option<Vec<Account>>,
    shown: Shown,
    /// Show and Hide Calendars on Every Device.
    everywhere: bool,
    /// The accounts a Focus filter shows (`crate::intents::FOCUS_ACCOUNTS`), none while no Focus asks for any: the
    /// other accounts' calendars are left out of every window without being hidden, so ending the Focus gives back
    /// what the person had chosen, and nothing is written to Proton for it.
    focus: Option<Vec<String>>,
}

impl Lists {
    fn accounts(&self) -> &[Account] {
        self.accounts.as_deref().unwrap_or_default()
    }

    fn shows(&self, user_id: &str, calendar: &CalendarInfo) -> bool {
        self.shown.shows(user_id, calendar, self.everywhere) && self.focus.as_ref().is_none_or(|accounts| accounts.iter().any(|account| account == user_id))
    }

    /// Every calendar of every account, with its account's user ID.
    fn all(&self) -> Vec<(String, CalendarInfo)> {
        self.accounts()
            .iter()
            .flat_map(|account| account.calendars.iter().flatten().map(|calendar| (account.user_id.clone(), calendar.clone())))
            .collect()
    }

    fn hidden(&self) -> usize {
        self.all().iter().filter(|(user, calendar)| !self.shows(user, calendar)).count()
    }

    /// The day weeks start on: the first account's Proton setting, else Monday (the platform's locale is not read
    /// yet on the Mac).
    fn week_start(&self) -> Weekday {
        self.accounts().iter().find_map(|account| account.week_start).unwrap_or(Weekday::Monday)
    }

    fn week_numbers(&self) -> bool {
        self.accounts().iter().any(|account| account.settings.as_ref().is_some_and(|settings| settings.week_numbers))
    }

    /// The first account (by ID, so it does not change from one look to the next) that shows a secondary zone.
    fn secondary(&self) -> Option<(String, TimeZone)> {
        self.accounts()
            .iter()
            .filter_map(|account| account.settings.as_ref().map(|settings| (&account.user_id, settings)))
            .filter(|(_, settings)| settings.secondary_zone_shown)
            .min_by_key(|(user, _)| user.as_str())
            .and_then(|(_, settings)| settings.secondary_zone.clone())
            .and_then(|name| TimeZone::get(&name).ok().map(|zone| (name, zone)))
    }
}

/// A period's days as read: the occurrences of the shown calendars, and why some calendar showed only what this
/// computer has.
#[derive(Clone, Default)]
pub(super) struct Reading {
    items: Vec<Item>,
    /// Proton out of reach: offline (`true`) or stopped by the guard.
    held: Option<bool>,
    /// Nothing read yet.
    loading: bool,
    /// What the rows are made from beside the events, as the lists said when the days were read.
    week_numbers: bool,
    secondary: Option<(String, TimeZone)>,
    hidden: usize,
    /// Counts the minutes, so the rows are made again as an event ends.
    minute: u64,
    /// Today's events when the days read do not include today, from the store alone (Up Next is today's whatever
    /// period is shown, D-0072); empty when `items` hold today.
    today: Vec<Item>,
}

/// A period's reading, shared by every view of the same days while one is open, and how many show them.
type SharedReading = (Weak<Shared<Arc<Reading>>>, Arc<Viewers>);

/// Which calendars a change leaves shown.
type Wanted<'a> = Box<dyn Fn(&str, &CalendarInfo) -> bool + Send + 'a>;

/// The Calendar's shared readings in the core process.
#[derive(Default)]
pub(super) struct Calendars {
    lists: Mutex<Weak<Shared<Arc<Lists>>>>,
    readings: Mutex<HashMap<(Date, Date), SharedReading>>,
    /// Which calendars show, as kept on this computer: loaded once, then changed here.
    shown: std::sync::OnceLock<watch::Sender<Shown>>,
    /// Calendars shown or hidden at Proton through the wire, until the list Proton gives says so too.
    at_proton: Mutex<HashMap<(String, String), bool>>,
    /// The accounts a Focus filter shows, in memory only: a Focus that ended while the core did not run must never
    /// leave calendars left out.
    focus: Mutex<Option<Vec<String>>>,
    /// A window's steps from period to period, for the settle before a read asks Proton.
    steps: Steps,
    /// What the store holds of the shown calendars, for Search, while a search is open.
    loaded: Mutex<Weak<Shared<Arc<Loaded>>>>,
    /// The invitations waiting, while a sidebar is open (the toolbar's Invitations).
    invited: Mutex<Weak<Shared<Arc<Invited>>>>,
    /// The booking pages of every account, while a sidebar is open.
    bookings: Mutex<Weak<Shared<Arc<Bookings>>>>,
    /// Rung once a page was made, changed or deleted: the sidebar reads the pages again (kept by the core, so nothing
    /// is asked of Proton).
    changed: Arc<tokio::sync::Notify>,
    /// The periods read again as the lists change, each counted from the lists' change until its read is done
    /// (`cera_core::settle`).
    relisted: crate::settle::Dues,
}

/// The invitations waiting for the person's answer, from every account, as last read: none until first read.
#[derive(Clone, Default)]
pub(super) struct Invited {
    pub(super) items: Option<Vec<Item>>,
}

/// The booking pages of every account as last read: none until first read.
#[derive(Clone, Default)]
pub(super) struct Bookings {
    pub(super) accounts: Option<Vec<AccountPages>>,
}

/// How often a ring reads the invitations again at most, as GNOME's window reads its Invitations row: they are half a
/// year of the person's calendars, and an answer given here is shown on its own path.
const INVITATIONS_EVERY: Duration = Duration::from_secs(10);

/// How long the invitations wait once the calendars are listed, so the period shown is read first, as GNOME reads its
/// Invitations row after the window's own read.
const INVITATIONS_AFTER: Duration = Duration::from_secs(2);

impl Calendars {
    fn shown(&self, data: Option<&std::path::Path>) -> &watch::Sender<Shown> {
        self.shown.get_or_init(|| watch::channel(data.map(|data| Shown::load(&data.join(shown::FILE))).unwrap_or_default()).0)
    }

    /// Which calendars show now, as Refresh reads them.
    pub(super) fn shown_now(&self, data: Option<&std::path::Path>) -> Shown {
        self.shown(data).borrow().clone()
    }

    fn lists(&self, inner: &Arc<super::Inner>) -> Arc<Shared<Arc<Lists>>> {
        let accounts = inner.accounts.subscribe();
        let shown = self.shown(inner.serving.data.as_deref()).subscribe();
        let weak = Arc::downgrade(inner);
        let work = inner.background_work();
        shared(&self.lists, Arc::new(Lists::default()), move |sender| {
            // The first listing is due from the moment a window asks for it (`cera_core::settle`).
            let first = work.as_ref().map(mail_core_common::background_work::BackgroundWork::busy);
            tokio::spawn(keep_lists(weak, accounts, shown, sender, work, first))
        })
    }

    /// The reading of `days`, shared by every view of them, and a view's hold on it ([`Viewing`]).
    fn reading(
        &self,
        lists: &Arc<Shared<Arc<Lists>>>,
        days: (Date, Date),
        updating: &Arc<super::frame::Updating>,
        work: Option<mail_core_common::background_work::BackgroundWork>,
    ) -> (Arc<Shared<Arc<Reading>>>, Viewing) {
        let mut readings = self.readings.lock().unwrap_or_else(PoisonError::into_inner);
        readings.retain(|_, (reading, _)| reading.strong_count() > 0);
        // Every step is a step, onto days still read or not: a run of steps through readings kept a moment, and the
        // step after it, settle as any quick step does.
        let settle = self.steps.settle();
        if let Some((open, viewers)) = readings.get(&days).and_then(|(reading, viewers)| Some((reading.upgrade()?, Arc::clone(viewers)))) {
            return (open, Viewing::back(viewers, settle));
        }
        let lists_now = lists.current.clone();
        let kept = Mutex::new(Weak::new());
        let first = Arc::new(Reading { loading: true, ..Reading::default() });
        let viewers = Arc::new(Viewers::default());
        let viewing = Viewing::new(Arc::clone(&viewers));
        let watched = Arc::clone(&viewers);
        let updating = Arc::clone(updating);
        // The first read is due from the moment a view asks for the days; a change of the lists after it, from the change
        // (`cera_core::settle`).
        let counted = Counted { first: work.as_ref().map(mail_core_common::background_work::BackgroundWork::busy), relisted: self.relisted.listen(), work };
        let open = shared(&kept, first, move |sender| tokio::spawn(keep_reading(lists_now, days, settle, watched, updating, counted, sender)));
        readings.insert(days, (Arc::downgrade(&open), viewers));
        (open, viewing)
    }
}

/// An open account as the calendars' sheets choose among them: its label and calendars as the sidebar lists them.
#[derive(Clone)]
pub(super) struct SheetAccount {
    pub(super) user_id: String,
    pub(super) label: String,
    pub(super) open: Arc<OpenAccount>,
    pub(super) calendars: Vec<CalendarInfo>,
}

/// An event a period open in an app lays out, as a change names it, with what its account has.
pub(super) struct Found {
    pub(super) item: Item,
    pub(super) open: Arc<OpenAccount>,
    /// The account's calendars.
    pub(super) calendars: Vec<CalendarInfo>,
}

impl Calendars {
    /// The event the occurrence's key `key` names (`<user>/<calendar>/<event>/<minute>`), among the periods open and
    /// the invitations waiting.
    pub(super) fn found(&self, key: &str) -> Option<Found> {
        let zone = zone();
        let item = {
            let readings = self.readings.lock().unwrap_or_else(PoisonError::into_inner);
            readings.values().filter_map(|(reading, _)| reading.upgrade()).find_map(|reading| reading.current.borrow().items.iter().find(|item| item.key(&zone) == key).cloned())
        };
        let item = item.or_else(|| {
            let invited = self.invited.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
            let invited = invited.current.borrow();
            invited.items.as_ref()?.iter().find(|item| item.key(&zone) == key).cloned()
        })?;
        let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
        let lists = Arc::clone(&lists.current.borrow());
        let account = lists.accounts().iter().find(|account| account.user_id == item.user_id)?;
        Some(Found { open: Arc::clone(&account.open), calendars: account.calendars.clone().unwrap_or_default(), item })
    }

    /// The calendar a new event goes to: of the first account with one that shows and can be written, its default
    /// (Proton's, else the first of the person's own), as GNOME's window chooses with no calendar chosen.
    pub(super) fn new_event_calendar(&self) -> Option<(Arc<OpenAccount>, CalendarInfo, Weekday)> {
        let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
        let lists = Arc::clone(&lists.current.borrow());
        let week_start = lists.week_start();
        lists.accounts().iter().find_map(|account| {
            let shown: Vec<CalendarInfo> = account.calendars.iter().flatten().filter(|calendar| lists.shows(&account.user_id, calendar)).cloned().collect();
            crate::calendar::default_calendar(&shown, account.settings.as_ref()).map(|calendar| (Arc::clone(&account.open), calendar.clone(), week_start))
        })
    }

    /// The calendar a new event met in the account `user_id` goes to (New Event With…, New Event from Message…): that
    /// account's default among the calendars shown, else among all it can write to, as GNOME's window chooses; where it
    /// has none that takes new events, or none is named, the one a new event goes to.
    pub(super) fn new_event_calendar_in(&self, user_id: Option<&str>) -> Option<(Arc<OpenAccount>, CalendarInfo, Weekday)> {
        let own = user_id.and_then(|user_id| {
            let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
            let lists = Arc::clone(&lists.current.borrow());
            let week_start = lists.week_start();
            let account = lists.accounts().iter().find(|account| account.user_id == user_id)?;
            let all: Vec<CalendarInfo> = account.calendars.iter().flatten().cloned().collect();
            let shown: Vec<CalendarInfo> = all.iter().filter(|calendar| lists.shows(user_id, calendar)).cloned().collect();
            let calendar = crate::calendar::default_calendar(&shown, account.settings.as_ref()).or_else(|| crate::calendar::default_calendar(&all, account.settings.as_ref()))?;
            Some((Arc::clone(&account.open), calendar.clone(), week_start))
        });
        own.or_else(|| self.new_event_calendar())
    }

    /// The calendar Paste puts an event copied from `calendar_id` of `user_id` in: its own while it shows and takes
    /// events, else the one a new event goes to, as GNOME's window pastes.
    pub(super) fn paste_calendar(&self, user_id: &str, calendar_id: &str) -> Option<(Arc<OpenAccount>, CalendarInfo)> {
        let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
        let own = {
            let lists = lists.current.borrow();
            lists.accounts().iter().find(|account| account.user_id == user_id).and_then(|account| {
                let calendar = account.calendars.iter().flatten().find(|calendar| calendar.id == calendar_id)?;
                (calendar.writable && lists.shows(user_id, calendar)).then(|| (Arc::clone(&account.open), calendar.clone()))
            })
        };
        own.or_else(|| self.new_event_calendar().map(|(open, calendar, _)| (open, calendar)))
    }

    /// The period of `view` holding `date`, weeks as the windows lay them out (Proton's first day, Cera's days a week).
    pub(super) fn period_of(&self, inner: &super::Inner, view: CalendarView, date: Date) -> Period {
        let preferences = inner.serving.data.as_deref().map(|data| Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default();
        Period::new(view_of(view), date, self.week_start(), i64::from(preferences.days_per_week))
    }

    /// Every open account's calendars as the windows list them now (the sidebar's lists), in their order: what the
    /// calendars' sheets choose among. None while no window lists them.
    pub(super) fn listed(&self) -> Option<Vec<SheetAccount>> {
        let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
        let lists = Arc::clone(&lists.current.borrow());
        lists.accounts.as_ref()?;
        Some(
            lists
                .accounts()
                .iter()
                .map(|account| SheetAccount {
                    user_id: account.user_id.clone(),
                    label: account.label.clone(),
                    open: Arc::clone(&account.open),
                    calendars: account.calendars.clone().unwrap_or_default(),
                })
                .collect(),
        )
    }

    /// The invitations waiting, shared by every sidebar open, read once the calendars are listed and again a while
    /// after a store rings.
    fn invited(&self, lists: &Arc<Shared<Arc<Lists>>>) -> Arc<Shared<Arc<Invited>>> {
        let lists_now = lists.current.clone();
        shared(&self.invited, Arc::new(Invited::default()), move |sender| tokio::spawn(keep_invited(lists_now, sender)))
    }

    /// The booking pages, shared by every sidebar open, read once the calendars are listed and again once a page is made,
    /// changed or deleted or the calendars change.
    fn bookings(&self, lists: &Arc<Shared<Arc<Lists>>>) -> Arc<Shared<Arc<Bookings>>> {
        let (lists_now, changed) = (lists.current.clone(), Arc::clone(&self.changed));
        shared(&self.bookings, Arc::new(Bookings::default()), move |sender| tokio::spawn(keep_bookings(lists_now, changed, sender)))
    }

    /// The booking pages as last read (none while no sidebar is open or before the first read).
    pub(super) fn kept_bookings(&self) -> Option<Vec<AccountPages>> {
        let bookings = self.bookings.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
        bookings.current.borrow().accounts.clone()
    }

    /// A page was made, changed or deleted: the sidebar reads the pages again.
    pub(super) fn bookings_changed(&self) {
        self.changed.notify_one();
    }

    /// The invitations waiting as last read (none while no sidebar is open or before the first read).
    pub(super) fn invitations(&self) -> Option<Vec<Item>> {
        let invited = self.invited.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
        invited.current.borrow().items.clone()
    }

    /// The day weeks start on, as the period's rows have it.
    pub(super) fn week_start(&self) -> Weekday {
        self.lists.lock().unwrap_or_else(PoisonError::into_inner).upgrade().map_or(Weekday::Monday, |lists| lists.current.borrow().week_start())
    }
}

/// The person's zone, as the Calendar's rows are laid out in.
pub(super) fn zone_shown() -> TimeZone {
    zone()
}

/// Lists every open account's calendars, again when an account comes or goes and when Proton says a calendar is gone;
/// when only which show changes, the lists stand and ask nothing.
async fn keep_lists(
    inner: Weak<super::Inner>,
    mut accounts: watch::Receiver<Arc<Vec<Served>>>,
    mut shown: watch::Receiver<Shown>,
    sender: watch::Sender<Arc<Lists>>,
    work: Option<mail_core_common::background_work::BackgroundWork>,
    first: Option<crate::settle::Busy>,
) {
    let mut listed: Vec<Account> = Vec::new();
    let mut gone: Vec<(watch::Receiver<u64>, Arc<crate::settle::Due>)> = Vec::new();
    let mut relist = true;
    // What is due until this round's lists are sent: the first listing, or what a calendar's ring made due.
    let mut due = first;
    loop {
        // A round's reads and the lists it sends are one piece of work, however it came (`cera_core::settle`).
        let _round = work.as_ref().map(mail_core_common::background_work::BackgroundWork::busy);
        drop(due.take());
        if relist {
            let served = Arc::clone(&accounts.borrow_and_update());
            listed.clear();
            gone.clear();
            for served in served.iter() {
                let Some(account) = &served.open else { continue };
                let calendars = account.calendars().await.map_err(|error| error.to_string());
                let settings = account.calendar_settings().await.ok();
                let week_start = account.week_start().await;
                gone.push(account.watch_calendar_list_counted());
                listed.push(Account { user_id: served.account.user_id.clone(), label: served.label.clone(), open: Arc::clone(account), calendars, settings, week_start });
            }
        }
        let Some(strong) = inner.upgrade() else { return };
        let at_proton = strong.calendars.at_proton.lock().unwrap_or_else(PoisonError::into_inner).clone();
        drop(strong);
        let mut accounts_now = listed.clone();
        for account in &mut accounts_now {
            if let Ok(calendars) = &mut account.calendars {
                for calendar in calendars.iter_mut() {
                    if let Some(shown) = at_proton.get(&(account.user_id.clone(), calendar.id.clone())) {
                        calendar.shown_at_proton = *shown;
                    }
                }
            }
        }
        let everywhere = everywhere(&inner);
        let focus = inner.upgrade().and_then(|strong| strong.calendars.focus.lock().unwrap_or_else(PoisonError::into_inner).clone());
        // The periods read again for the lists are due before they can hear of them.
        if let (Some(strong), Some(work)) = (inner.upgrade(), work.as_ref()) {
            strong.calendars.relisted.ring(work);
        }
        sender.send_replace(Arc::new(Lists { accounts: Some(accounts_now), shown: shown.borrow_and_update().clone(), everywhere, focus }));
        drop(_round);
        let gone_at_proton = async {
            if gone.is_empty() {
                return std::future::pending::<Arc<crate::settle::Due>>().await;
            }
            let waits = gone.iter_mut().map(|(watch, due)| Box::pin(async move { (watch.changed().await.is_ok(), Arc::clone(due)) }));
            let ((alive, rung), _, _) = futures::future::select_all(waits).await;
            if !alive {
                return std::future::pending::<Arc<crate::settle::Due>>().await;
            }
            rung
        };
        tokio::select! {
            changed = accounts.changed() => {
                if changed.is_err() {
                    return;
                }
                relist = true;
            }
            rung = gone_at_proton => {
                // What the ring made due is held until this round's lists are sent.
                due = rung.take();
                relist = true;
            }
            changed = shown.changed() => {
                if changed.is_err() {
                    return;
                }
                relist = false;
            }
        }
    }
}

/// Reads the invitations waiting once the calendars are listed (after [`INVITATIONS_AFTER`]), again when the accounts
/// or their calendars change, and a while after a store rings, at most every [`INVITATIONS_EVERY`].
async fn keep_invited(mut lists: watch::Receiver<Arc<Lists>>, sender: watch::Sender<Arc<Invited>>) {
    while lists.borrow_and_update().accounts.is_none() {
        if lists.changed().await.is_err() {
            return;
        }
    }
    tokio::time::sleep(INVITATIONS_AFTER).await;
    let (rang, mut rings) = mpsc::unbounded_channel::<()>();
    let mut watching: Vec<tokio::task::AbortHandle> = Vec::new();
    let mut watched: Vec<String> = Vec::new();
    // Which calendars were read: showing or hiding one reads nothing again (every calendar of one's own is read).
    let mut read_for: Vec<(String, Vec<String>)> = Vec::new();
    let mut last: Option<Instant> = None;
    let mut read_now = true;
    loop {
        if read_now {
            let now = Arc::clone(&lists.borrow_and_update());
            rewatch(&now, &rang, &mut watched, &mut watching);
            read_for = calendars_of(&now);
            sender.send_replace(Arc::new(Invited { items: Some(read_invited(&now).await) }));
            last = Some(Instant::now());
        }
        tokio::select! {
            changed = lists.changed() => {
                if changed.is_err() {
                    break;
                }
                read_now = calendars_of(&lists.borrow()) != read_for;
            }
            Some(()) = rings.recv() => {
                quiet(&mut rings).await;
                if let Some(since) = last.map(|at| at.elapsed()).filter(|since| *since < INVITATIONS_EVERY) {
                    tokio::time::sleep(INVITATIONS_EVERY - since).await;
                    while rings.try_recv().is_ok() {}
                }
                read_now = true;
            }
        }
    }
    for task in watching {
        task.abort();
    }
}

/// Reads the booking pages once the calendars are listed, again when an account's calendars change and whenever
/// [`Calendars::bookings_changed`] rings. The core keeps what Proton gave a few minutes (`OpenAccount::booking_pages`, a
/// free plan's refusal too), so this asks Proton once per account as GNOME's window does as it lists its calendars.
async fn keep_bookings(mut lists: watch::Receiver<Arc<Lists>>, changed: Arc<tokio::sync::Notify>, sender: watch::Sender<Arc<Bookings>>) {
    while lists.borrow_and_update().accounts.is_none() {
        if lists.changed().await.is_err() {
            return;
        }
    }
    let mut read_for: Vec<(String, Vec<String>)> = Vec::new();
    let mut read_now = true;
    loop {
        if read_now {
            let now = Arc::clone(&lists.borrow_and_update());
            read_for = booked_calendars_of(&now);
            sender.send_replace(Arc::new(Bookings { accounts: Some(read_bookings(&now).await) }));
        }
        tokio::select! {
            ring = lists.changed() => {
                if ring.is_err() {
                    break;
                }
                read_now = booked_calendars_of(&lists.borrow()) != read_for;
            }
            () = changed.notified() => read_now = true,
        }
    }
}

/// Each account's pages as the core has them (one request, kept), and whether it may make another.
async fn read_bookings(lists: &Lists) -> Vec<AccountPages> {
    let mut read = Vec::new();
    for account in lists.accounts() {
        let Ok(calendars) = &account.calendars else { continue };
        // The request runs to its end on a task of its own: a sidebar closed while it is on its way (the window's
        // views come and go) leaves its answer kept, so the next one asks nothing.
        let asking = Arc::clone(&account.open);
        let listed = match tokio::spawn(async move { asking.booking_pages().await }).await {
            Ok(listed) => listed,
            Err(joined) => Err(crate::mail::MailError::Sdk(joined.to_string())),
        };
        let pages = match listed {
            Ok(pages) => pages,
            Err(error) => {
                tracing::info!(%error, "the booking pages could not be read");
                account.open.kept_booking_pages().await
            }
        };
        let may = account.open.may_make_booking_page().await.unwrap_or(MayMake::Upgrade);
        read.push(AccountPages { user_id: account.user_id.clone(), label: account.label.clone(), pages, may, calendars: calendars.clone() });
    }
    read
}

/// The calendars, by ID, of each account whose calendars are listed (one not read leaves the booking pages as they are).
fn booked_calendars_of(lists: &Lists) -> Vec<(String, Vec<String>)> {
    lists.accounts().iter().filter(|account| account.calendars.is_ok()).map(|account| (account.user_id.clone(), account.calendars.iter().flatten().map(|calendar| calendar.id.clone()).collect())).collect()
}

/// Each account's calendars, by ID, as listed.
fn calendars_of(lists: &Lists) -> Vec<(String, Vec<String>)> {
    lists.accounts().iter().map(|account| (account.user_id.clone(), account.calendars.iter().flatten().map(|calendar| calendar.id.clone()).collect())).collect()
}

/// The invitations waiting in every account's calendars of its own, half a year ahead, soonest first, as GNOME's
/// Invitations row lists them, from what the store holds alone (`OpenAccount::held_invitations`: no request).
async fn read_invited(lists: &Lists) -> Vec<Item> {
    use jiff::ToSpan as _;
    let zone = zone();
    let now = jiff::Timestamp::now().to_zoned(zone);
    let Ok(until) = now.checked_add(crate::calendar::INVITATIONS_AHEAD_DAYS.days()) else { return Vec::new() };
    let several = lists.accounts().len() > 1;
    let mut items = Vec::new();
    for account in lists.accounts() {
        let Ok(calendars) = &account.calendars else { continue };
        match account.open.held_invitations(calendars, &now, &until).await {
            Ok(found) => {
                for occurrence in found {
                    let Some(calendar) = calendars.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
                    items.push(Item { user_id: account.user_id.clone(), calendar, whose: several.then(|| account.label.clone()), occurrence });
                }
            }
            Err(error) => tracing::warn!("the invitations could not be read: {error}"),
        }
    }
    items.sort_by_key(|item| item.occurrence.occurrence.moment);
    items
}

/// Show and Hide Calendars on Every Device, as Cera's settings say now.
fn everywhere(inner: &Weak<super::Inner>) -> bool {
    inner.upgrade().and_then(|inner| inner.serving.data.clone()).is_some_and(|data| Preferences::load(&data.join(crate::preferences::FILE)).calendars_on_every_device)
}

/// The person's zone: the system's.
fn zone() -> TimeZone {
    TimeZone::system()
}

/// Reads the days `days` of the shown calendars once the accounts are listed (after `settle`, a quick step's wait),
/// then again a moment after an account's store rings, when the lists change, once an account held offline is back,
/// and makes its rows again each minute.
/// How many views show a period's days. A reading kept after its last view closed ([`Linger`]) reads the store alone,
/// asking Proton nothing for days nobody looks at; a view coming back to it reads them again, Proton included.
#[derive(Default)]
pub(super) struct Viewers {
    count: std::sync::atomic::AtomicUsize,
    back: tokio::sync::Notify,
    /// The settle of the step that last brought a view back ([`Steps::settle`]), in milliseconds: a reading kept from
    /// the store alone waits it out before reading again, so a held key stepping back over such readings asks Proton
    /// only for the one it stops on.
    settle: std::sync::atomic::AtomicU64,
}

impl Viewers {
    fn wanted(&self) -> bool {
        self.count.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    fn settle(&self) -> Duration {
        Duration::from_millis(self.settle.load(std::sync::atomic::Ordering::SeqCst))
    }
}

/// One view's hold on a reading's days, let go as the view closes.
pub(super) struct Viewing(Arc<Viewers>);

impl Viewing {
    fn new(viewers: Arc<Viewers>) -> Self {
        Self::back(viewers, Duration::ZERO)
    }

    /// A view of days already being read, come by a step that settles `settle`.
    fn back(viewers: Arc<Viewers>, settle: Duration) -> Self {
        viewers.settle.store(u64::try_from(settle.as_millis()).unwrap_or(u64::MAX), std::sync::atomic::Ordering::SeqCst);
        if viewers.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            viewers.back.notify_one();
        }
        Viewing(viewers)
    }
}

impl Drop for Viewing {
    fn drop(&mut self) {
        self.0.count.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// How a period's reads are counted as the core's work (`cera_core::settle`): the first from the moment a view asked
/// for the days, each after a change of the lists from the change.
struct Counted {
    first: Option<crate::settle::Busy>,
    relisted: Arc<crate::settle::Due>,
    work: Option<mail_core_common::background_work::BackgroundWork>,
}

async fn keep_reading(
    mut lists: watch::Receiver<Arc<Lists>>,
    days: (Date, Date),
    settle: Duration,
    viewers: Arc<Viewers>,
    updating: Arc<super::frame::Updating>,
    counted: Counted,
    sender: watch::Sender<Arc<Reading>>,
) {
    let Counted { first, relisted, work } = counted;
    let mut due = first;
    // The accounts listed first: their calendars are what is read.
    while lists.borrow_and_update().accounts.is_none() {
        if lists.changed().await.is_err() {
            return;
        }
    }
    // A change of the lists before this first read is read with it.
    drop(relisted.take());
    if !settle.is_zero() {
        tokio::time::sleep(settle).await;
    }
    let (rang, mut rings) = mpsc::unbounded_channel::<()>();
    let mut watching: Vec<tokio::task::AbortHandle> = Vec::new();
    let mut watched: Vec<String> = Vec::new();
    let mut minute = tokio::time::interval_at(tokio::time::Instant::now() + MINUTE, MINUTE);
    let mut back_online = tokio::time::interval(BACK_ONLINE_EVERY);
    back_online.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut read_now = true;
    let mut store_only = false;
    loop {
        if read_now {
            // The read is one piece of work from here to its reading sent, whatever made it due (`cera_core::settle`).
            let _reading = work.as_ref().map(mail_core_common::background_work::BackgroundWork::busy);
            drop(due.take());
            let now = Arc::clone(&lists.borrow_and_update());
            // The stores of the accounts listed rung, each watched once.
            rewatch(&now, &rang, &mut watched, &mut watching);
            let still = Arc::clone(&viewers);
            // A read of days the window already showed from the store asks Proton for newer: "Updating…" if slow. The
            // first read has nothing shown yet, and says it is loading.
            let _updating = (!sender.borrow().loading).then(|| updating.reading(cera_wire::hello::App::Calendar));
            // Whether the read was told it was not wanted at any point: a view that closed after the read began (a
            // step passed by the next one, which comes microseconds later) cuts it short as surely as one that had
            // closed already, so what it gave is the store's alone, not what Proton holds.
            let cut = Arc::new(std::sync::atomic::AtomicBool::new(!viewers.wanted()));
            let noted = Arc::clone(&cut);
            let read = read_days(
                &now,
                days,
                Arc::new(move || {
                    let wanted = still.wanted();
                    if !wanted {
                        noted.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    wanted
                }),
            )
            .await;
            // Read while no view wanted it, or cut short once none did: the store alone, so read again once one wants it.
            store_only = cut.load(std::sync::atomic::Ordering::SeqCst);
            let mut reading = read;
            // A store-only reading says it is loading: a view that comes back to it within the linger (a period stepped
            // past and stepped back to) waits for the read Proton is asked in, never shows an empty period as read.
            reading.loading = store_only;
            reading.minute = sender.borrow().minute;
            sender.send_replace(Arc::new(reading));
            read_now = false;
        }
        tokio::select! {
            changed = lists.changed() => {
                if changed.is_err() {
                    break;
                }
                due = relisted.take();
                read_now = true;
            }
            Some(()) = rings.recv() => {
                quiet(&mut rings).await;
                read_now = true;
            }
            () = viewers.back.notified() => {
                // Come back to by a quick step, the reading waits as a new one would, and reads again only if a view
                // still wants it then: a step passed by the next asks nothing (the store says nothing new meanwhile).
                if store_only {
                    tokio::time::sleep(viewers.settle()).await;
                    read_now = viewers.wanted();
                }
            }
            _ = minute.tick() => {
                sender.send_modify(|reading| Arc::make_mut(reading).minute += 1);
            }
            _ = back_online.tick() => {
                // Offline, the days are read again once every account is back, asking nothing meanwhile.
                if sender.borrow().held == Some(true) && lists.borrow().accounts().iter().all(|account| !account.open.offline()) {
                    read_now = true;
                }
            }
        }
    }
    for task in watching {
        task.abort();
    }
}

/// Watches the store of each account `lists` has, each once, sending on `rang` as it rings; the accounts watched before
/// (`watched`) left when they change.
fn rewatch(lists: &Lists, rang: &mpsc::UnboundedSender<()>, watched: &mut Vec<String>, watching: &mut Vec<tokio::task::AbortHandle>) {
    let users: Vec<String> = lists.accounts().iter().map(|account| account.user_id.clone()).collect();
    if users == *watched {
        return;
    }
    for task in watching.drain(..) {
        task.abort();
    }
    for account in lists.accounts() {
        let (open, rang) = (Arc::clone(&account.open), rang.clone());
        watching.push(
            tokio::spawn(async move {
                let Ok(watch) = open.watch_calendar_store().await else { return };
                while watch.next().await.is_ok() {
                    if rang.send(()).is_err() {
                        break;
                    }
                }
            })
            .abort_handle(),
        );
    }
    *watched = users;
}

/// Waits out a burst of rings, the first just come: until it has been quiet a moment, or at most a while after it
/// began (`calendar_window::ring_wait`), so the burst is read once.
async fn quiet(rings: &mut mpsc::UnboundedReceiver<()>) {
    let first = Instant::now();
    loop {
        let wait = window::ring_wait(first.elapsed());
        if wait.is_zero() {
            return;
        }
        match tokio::time::timeout(wait, rings.recv()).await {
            Ok(Some(())) => {}
            _ => return,
        }
    }
}

/// The shown calendars' occurrences in `days`, every account read at once.
async fn read_days(lists: &Lists, days: (Date, Date), wanted: Arc<dyn Fn() -> bool + Send + Sync>) -> Reading {
    let zone = zone();
    let several = lists.accounts().len() > 1;
    let (Ok(from), Ok(to)) = (days.0.to_zoned(zone.clone()), days.1.tomorrow().unwrap_or(days.1).to_zoned(zone.clone())) else {
        return Reading::default();
    };
    let reads: Vec<_> = lists
        .accounts()
        .iter()
        .filter_map(|account| {
            let visible: Vec<CalendarInfo> = account.calendars.iter().flatten().filter(|calendar| lists.shows(&account.user_id, calendar)).cloned().collect();
            if visible.is_empty() {
                return None;
            }
            let (open, from, to, read_visible) = (Arc::clone(&account.open), from.clone(), to.clone(), visible.clone());
            let wanted = Arc::clone(&wanted);
            Some((account, visible, tokio::spawn(crate::calendar::while_wanted(wanted, async move { open.period_read(&read_visible, &from, &to).await }))))
        })
        .collect();
    let mut items = Vec::new();
    let mut held: Option<bool> = None;
    for (account, visible, read) in reads {
        match read.await.unwrap_or_else(|error| Err(MailError::Sdk(error.to_string()))) {
            Ok(read) => {
                if let Some(why) = &read.held_only {
                    account.open.note(why);
                    let offline = matches!(why, MailError::Proton(crate::problem::Problem::Offline)) || account.open.offline();
                    held = Some(held.unwrap_or(false) || offline);
                }
                for occurrence in read.occurrences {
                    let Some(calendar) = visible.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
                    items.push(Item { user_id: account.user_id.clone(), calendar, whose: several.then(|| account.label.clone()), occurrence });
                }
            }
            Err(error) => {
                if out_of_reach(&error) {
                    held = Some(held.unwrap_or(false) || account.open.offline());
                }
                account.open.note(&error);
                tracing::warn!(account = %account.user_id, %error, "a period's calendars could not be read");
            }
        }
    }
    let today = today_outside(lists, days, &zone, several).await;
    Reading {
        items,
        held,
        loading: false,
        week_numbers: lists.week_numbers(),
        secondary: lists.secondary(),
        hidden: lists.hidden(),
        minute: 0,
        today,
    }
}

/// Today's events of the shown calendars, as the store holds them with **no request to Proton**
/// (`OpenAccount::held_period`), where `days` do not hold today: Up Next's list is today's whatever period is shown.
async fn today_outside(lists: &Lists, days: (Date, Date), zone: &TimeZone, several: bool) -> Vec<Item> {
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
    if days.0 <= today && today <= days.1 {
        return Vec::new();
    }
    let (Ok(from), Ok(to)) = (today.to_zoned(zone.clone()), today.tomorrow().unwrap_or(today).to_zoned(zone.clone())) else { return Vec::new() };
    let mut items = Vec::new();
    for account in lists.accounts() {
        let visible: Vec<CalendarInfo> = account.calendars.iter().flatten().filter(|calendar| lists.shows(&account.user_id, calendar)).cloned().collect();
        if visible.is_empty() {
            continue;
        }
        let Ok(found) = account.open.held_period(&visible, &from, &to).await else { continue };
        for occurrence in found {
            let Some(calendar) = visible.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
            items.push(Item { user_id: account.user_id.clone(), calendar, whose: several.then(|| account.label.clone()), occurrence });
        }
    }
    items
}

fn view_of(view: CalendarView) -> View {
    match view {
        CalendarView::Day => View::Day,
        CalendarView::Week => View::Week,
        CalendarView::Month => View::Month,
        CalendarView::Year => View::Year,
    }
}

/// The period `view` shows holding `date`, and the mini month at `mini`, for weeks starting on `week_start`.
fn periods(view: CalendarView, date: Date, mini: Date, week_start: Weekday, week_days: i64) -> (Period, Period) {
    (Period::new(view_of(view), date, week_start, week_days), view::mini_month(mini, week_start))
}


/// The sidebar's rows, from the lists, and last the toolbar's Invitations once they are read.
pub(super) async fn sidebar(inner: Arc<super::Inner>, view: ViewId, out: mpsc::Sender<Frame>) {
    let open = inner.calendars.lists(&inner);
    let invited = inner.calendars.invited(&open);
    let booked = inner.calendars.bookings(&open);
    let (mut lists, mut invitations, mut pages) = (open.current.clone(), invited.current.clone(), booked.current.clone());
    let first = (Arc::clone(&lists.borrow_and_update()), Arc::clone(&invitations.borrow_and_update()), Arc::clone(&pages.borrow_and_update()));
    // The reminders' row (D-0082), read at once and again as they ring.
    let reminders = super::reminders::of(&inner);
    let mut reminder_row = match &reminders {
        Some(reminders) => Some(reminders.row().await),
        None => None,
    };
    let (both, current) = watch::channel((first.0, first.1, first.2, reminder_row.clone()));
    let merging = tokio::spawn(async move {
        let mut rings = reminders.as_ref().map(|reminders| reminders.rings());
        loop {
            let rang = async {
                match rings.as_mut() {
                    Some(rings) => rings.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                changed = lists.changed() => if changed.is_err() { break },
                changed = invitations.changed() => if changed.is_err() { break },
                changed = pages.changed() => if changed.is_err() { break },
                ok = rang => {
                    if !ok {
                        break;
                    }
                    if let Some(reminders) = &reminders {
                        reminder_row = Some(reminders.row().await);
                    }
                }
            }
            both.send_replace((Arc::clone(&lists.borrow_and_update()), Arc::clone(&invitations.borrow_and_update()), Arc::clone(&pages.borrow_and_update()), reminder_row.clone()));
        }
    });
    feed(
        view,
        current,
        |(lists, invited, booked, reminders)| {
            lists.accounts.as_ref().map(|_| {
                let mut rows = window::sidebar_rows(&listed(lists), &|user, calendar| lists.shows(user, calendar));
                if let Some(accounts) = &booked.accounts {
                    rows.extend(crate::booking_form::rows(accounts, lists.accounts().len() > 1));
                }
                if let Some(row) = reminders {
                    rows.extend(window::reminder_rows(row));
                }
                if let Some(items) = &invited.items {
                    rows.push(invitations_row(items.len()));
                }
                rows
            })
        },
        Rows::CalendarSidebar,
        ViewChanges::CalendarSidebar,
        out,
    )
    .await;
    merging.abort();
    drop((open, invited, booked));
}

/// The toolbar's Invitations as the sidebar's last row: how many wait, in the core's words.
fn invitations_row(count: usize) -> cera_wire::calendar::CalendarRow {
    cera_wire::calendar::CalendarRow {
        key: "invitations".into(),
        kind: "invitations".into(),
        name: crate::calendar_invitations::TITLE.into(),
        spoken: crate::calendar_invitations::button_said(count),
        count: u32::try_from(count).unwrap_or(u32::MAX),
        ..cera_wire::calendar::CalendarRow::default()
    }
}

fn listed(lists: &Lists) -> Vec<Listed> {
    lists.accounts().iter().map(|account| Listed { user_id: account.user_id.clone(), label: account.label.clone(), calendars: account.calendars.clone() }).collect()
}

/// What a period view asks: its view, day, mini month, the app's hour height and Month's room.
pub(super) struct Asked {
    pub(super) view: CalendarView,
    pub(super) date: String,
    pub(super) mini: String,
    pub(super) hour: u32,
    pub(super) month: cera_wire::calendar::MonthRoom,
    pub(super) font: cera_wire::calendar::TileFont,
    pub(super) first: Option<String>,
    pub(super) lead: u32,
}

/// A period's rows: the days read once the accounts are listed, laid out as GNOME's grid.
pub(super) async fn period(inner: Arc<super::Inner>, view: ViewId, asked: Asked, out: mpsc::Sender<Frame>) {
    let zone = zone();
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
    let date = asked.date.parse::<Date>().unwrap_or(today);
    let mini = asked.mini.parse::<Date>().unwrap_or(date);
    let lists = inner.calendars.lists(&inner);
    let mut current = lists.current.clone();
    while current.borrow_and_update().accounts.is_none() {
        if current.changed().await.is_err() {
            return;
        }
    }
    let data = inner.serving.data.clone();
    let preferences = data.as_deref().map(|data| Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default();
    let week_start = current.borrow().week_start();
    let (period, mini_period) = periods(asked.view, date, mini, week_start, i64::from(preferences.days_per_week));
    let (shown, period, sideways) = window::shown_and_laid(period, asked.first.as_deref().and_then(|first| first.parse::<Date>().ok()), asked.lead);
    let read = window::read_days(period, sideways, week_start);
    let days = (read.0.min(mini_period.first), read.1.max(mini_period.last()));
    let (reading, viewing) = inner.calendars.reading(&lists, days, &inner.updating, inner.background_work());
    let current = reading.current.clone();
    let kept = Linger(Some((reading, lists)));
    let clock = inner.serving.clock.clone();
    let names = Arc::clone(&inner.serving.names);
    let hour = f64::from(asked.hour);
    let font = (f64::from(asked.font.title) / 10.0, f64::from(asked.font.time) / 10.0);
    let month = view::MonthSizes { room: f64::from(asked.month.room), bar: f64::from(asked.month.bar.max(1)), dot: f64::from(asked.month.dot.max(1)) };
    // The settings are read as each set of rows is made, and the rows are made again as one changes (the zoom of the
    // hours, the day's hours, Show Declined Events).
    let (current, _following) = follow_settings(current, inner.revs.subscribe());
    // This computer's reminders among the days laid out (D-0082), read from the platform's store, never Proton.
    let (current, _reminding) = follow_reminders(current, super::reminders::of(&inner), (period.first, period.last()));
    let settings = data.clone();
    feed(
        view,
        current,
        move |((reading, _), reminders)| {
            let preferences = settings.as_deref().map(|data| Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default();
            let show_declined = preferences.show_declined;
            let up_next = preferences.show_up_next;
            let day_hours = (preferences.day_starts, preferences.day_ends);
            let hours = preferences.calendar_hours;
            let vivid = preferences.colours == crate::preferences::Colours::Vivid;
            let zone = zone.clone();
            let now = jiff::Timestamp::now().to_zoned(zone.clone());
            let today = now.date();
            let clock_of = |time: jiff::civil::Time| today.to_datetime(time).to_zoned(zone.clone()).map(|at| clock(&at)).unwrap_or_default();
            let held = reading.held.map(|offline| (if offline { Notice::Offline } else { Notice::Stopped }).words(Window::Calendar, &|_| String::new()));
            let items: Vec<Item> = reading.items.iter().filter(|item| show_declined || !window::declined(&item.occurrence)).cloned().collect();
            let look = Look {
                period,
                shown,
                sideways,
                mini: mini_period,
                today,
                now: view::minutes_of(now.datetime()),
                zone: &zone,
                clock: &clock_of,
                names: &names,
                week_numbers: reading.week_numbers,
                secondary: reading.secondary.clone(),
                least: crate::calendar_zoom::least_minutes(hour),
                hour,
                font,
                month,
                held,
                hidden: reading.hidden,
                loading: reading.loading,
                day_hours,
                hours,
                vivid,
                up_next: up_next.then(|| {
                    // Today's events: those read, else the store's for today (`Reading::today`).
                    let mine: &[Item] = if reading.today.is_empty() { &items } else { &reading.today };
                    (window::up_next_candidates(mine, &zone), now.clone())
                }),
                reminders: reminders.as_ref().map(|shown| window::Reminding { shown: shown.to_vec(), now: now.clone() }),
            };
            Some(window::period_rows(&look, &items))
        },
        Rows::CalendarPeriod,
        ViewChanges::CalendarPeriod,
        out,
    )
    .await;
    drop((viewing, kept));
}

/// A reading's watch joined with the settings' revision, so a period's rows are made again when either moves (a
/// setting of this computer's changed: the zoom of the hours, the day's hours). The task that joins them ends with the
/// guard returned.
fn follow_settings(
    mut reading: watch::Receiver<Arc<Reading>>,
    mut revs: watch::Receiver<super::settings::Revs>,
) -> (watch::Receiver<(Arc<Reading>, u64)>, Following) {
    let (sender, receiver) = watch::channel((Arc::clone(&reading.borrow_and_update()), revs.borrow_and_update().here));
    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                moved = reading.changed() => if moved.is_err() { return },
                moved = revs.changed() => if moved.is_err() { return },
            }
            let now = (Arc::clone(&reading.borrow_and_update()), revs.borrow_and_update().here);
            if sender.send(now).is_err() {
                return;
            }
        }
    });
    (receiver, Following(task.abort_handle()))
}

/// A reading joined with this computer's reminders among `days` (D-0082), read from the platform's store (never
/// Proton) at once and again as the reminders ring (a change made here or in Reminders, the setting turned): none while
/// they are off or the platform keeps none.
#[allow(clippy::type_complexity, reason = "a reading, its settings' revision and the reminders, as the rows are made from them")]
fn follow_reminders(
    mut reading: watch::Receiver<(Arc<Reading>, u64)>,
    reminders: Option<Arc<crate::reminders::Reminders>>,
    days: (Date, Date),
) -> (watch::Receiver<((Arc<Reading>, u64), Option<Arc<Vec<crate::reminders::Shown>>>)>, Following) {
    let (sender, receiver) = watch::channel((reading.borrow_and_update().clone(), None));
    let task = tokio::spawn(async move {
        let mut rings = reminders.as_ref().map(|reminders| reminders.rings());
        let mut shown: Option<Arc<Vec<crate::reminders::Shown>>> = None;
        let mut read = true;
        loop {
            if read {
                shown = match &reminders {
                    Some(reminders) if reminders.on() => Some(Arc::new(reminders.read(days.0, days.1, &zone()).await)),
                    _ => None,
                };
                read = false;
                if sender.send((reading.borrow_and_update().clone(), shown.clone())).is_err() {
                    return;
                }
            }
            let rang = async {
                match rings.as_mut() {
                    Some(rings) => rings.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                moved = reading.changed() => {
                    if moved.is_err() || sender.send((reading.borrow_and_update().clone(), shown.clone())).is_err() {
                        return;
                    }
                }
                ok = rang => {
                    if !ok {
                        return;
                    }
                    read = true;
                }
            }
        }
    });
    (receiver, Following(task.abort_handle()))
}

/// The task that [`follow_settings`] runs, ended when it is dropped.
struct Following(tokio::task::AbortHandle);

impl Drop for Following {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Keeps what it holds a moment after it is dropped (a view closed: its task aborted), so the next view of the same
/// days, which the app opens as it closes this one (another view, Month's lines), finds them read.
struct Linger<T: Send + 'static>(Option<T>);

impl<T: Send + 'static> Drop for Linger<T> {
    fn drop(&mut self) {
        let (Some(kept), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current()) else { return };
        drop(runtime.spawn(async move {
            tokio::time::sleep(LINGER).await;
            drop(kept);
        }));
    }
}

// ---- search ----

/// What the store holds of the shown calendars, for Search Events: every account's, in time order.
#[derive(Default)]
pub(super) struct Loaded {
    /// None until the store is first read.
    read: Option<Read>,
}

struct Read {
    items: Vec<Item>,
    filled: crate::calendar::Filled,
    span: Option<(jiff::Zoned, jiff::Zoned)>,
}

impl Calendars {
    fn loaded(&self, lists: &Arc<Shared<Arc<Lists>>>) -> Arc<Shared<Arc<Loaded>>> {
        let lists_now = lists.current.clone();
        shared(&self.loaded, Arc::new(Loaded::default()), move |sender| tokio::spawn(keep_loaded(lists_now, sender)))
    }
}

/// Reads what the store holds of the shown calendars once the accounts are listed, and again a moment after a store
/// rings or when the lists change. The store alone: nothing is asked of Proton.
async fn keep_loaded(mut lists: watch::Receiver<Arc<Lists>>, sender: watch::Sender<Arc<Loaded>>) {
    while lists.borrow_and_update().accounts.is_none() {
        if lists.changed().await.is_err() {
            return;
        }
    }
    let (rang, mut rings) = mpsc::unbounded_channel::<()>();
    let mut watching: Vec<tokio::task::AbortHandle> = Vec::new();
    let mut watched: Vec<String> = Vec::new();
    loop {
        let now = Arc::clone(&lists.borrow_and_update());
        rewatch(&now, &rang, &mut watched, &mut watching);
        sender.send_replace(Arc::new(Loaded { read: Some(read_loaded(&now).await) }));
        tokio::select! {
            changed = lists.changed() => {
                if changed.is_err() {
                    break;
                }
            }
            Some(()) = rings.recv() => quiet(&mut rings).await,
        }
    }
    for task in watching {
        task.abort();
    }
}

async fn read_loaded(lists: &Lists) -> Read {
    let zone = zone();
    let several = lists.accounts().len() > 1;
    let mut read = Read { items: Vec::new(), filled: crate::calendar::Filled { whole: true, ..crate::calendar::Filled::default() }, span: None };
    for account in lists.accounts() {
        let visible: Vec<CalendarInfo> = account.calendars.iter().flatten().filter(|calendar| lists.shows(&account.user_id, calendar)).cloned().collect();
        if visible.is_empty() {
            continue;
        }
        let loaded = match account.open.loaded_occurrences(&visible, &zone).await {
            Ok(loaded) => loaded,
            Err(error) => {
                tracing::warn!(account = %account.user_id, %error, "the events could not be searched");
                continue;
            }
        };
        read.filled = read.filled.and(loaded.filled);
        if let Some((from, to)) = loaded.span {
            read.span = Some(match read.span.take() {
                Some((first, last)) => (if from < first { from } else { first }, if to > last { to } else { last }),
                None => (from, to),
            });
        }
        for occurrence in loaded.occurrences {
            let Some(calendar) = visible.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
            read.items.push(Item { user_id: account.user_id.clone(), calendar, whose: several.then(|| account.label.clone()), occurrence });
        }
    }
    read.items.sort_by_key(|item| {
        let laid = view::event_of(&item.occurrence.occurrence.when, &zone);
        (laid.start, laid.end)
    });
    read
}

/// Search Events' rows for `find`, from the store.
pub(super) async fn search(inner: Arc<super::Inner>, view: ViewId, find: String, out: mpsc::Sender<Frame>) {
    let lists = inner.calendars.lists(&inner);
    let loaded = inner.calendars.loaded(&lists);
    let show_declined = inner.serving.data.as_deref().map(|data| Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default().show_declined;
    let clock = inner.serving.clock.clone();
    let names = Arc::clone(&inner.serving.names);
    feed(
        view,
        loaded.current.clone(),
        move |loaded| {
            let zone = zone();
            let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
            let clock_of = |time: jiff::civil::Time| today.to_datetime(time).to_zoned(zone.clone()).map(|at| clock(&at)).unwrap_or_default();
            let Some(read) = &loaded.read else { return Some(window::search_rows(None, &find, today, &zone, &clock_of, &names)) };
            let items: Vec<Item> = read.items.iter().filter(|item| show_declined || !window::declined(&item.occurrence)).cloned().collect();
            let searched = window::Searched { items: &items, filled: &read.filled, span: read.span.as_ref().map(|(from, to)| (from, to)) };
            Some(window::search_rows(Some(&searched), &find, today, &zone, &clock_of, &names))
        },
        Rows::CalendarSearch,
        ViewChanges::CalendarSearch,
        out,
    )
    .await;
    drop((loaded, lists));
}

// ---- the zoom of the hours ----

/// Zoom In, Zoom Out and Reset Zoom as GNOME's window does them (`calendar_zoom`): the hours Day and Week show, one step
/// or back to the first choice, kept on this computer and shown at once in every Calendar window; nothing is asked of
/// Proton. A step that would do nothing is done, and does nothing.
pub(super) fn zoom(inner: &Arc<super::Inner>, name: &str) -> Outcome {
    let Some(data) = inner.serving.data.as_deref() else { return Outcome::Refused { words: "Cera keeps no settings here.".into() } };
    let path = data.join(crate::preferences::FILE);
    let before = Preferences::load(&path);
    let hours = match name {
        "zoom-in" => crate::calendar_zoom::zoom_in(before.calendar_hours),
        "zoom-out" => crate::calendar_zoom::zoom_out(before.calendar_hours),
        _ => crate::calendar_zoom::DEFAULT_HOURS,
    };
    if hours == before.calendar_hours {
        return Outcome::Done { changed: Vec::new() };
    }
    if let Err(error) = (Preferences { calendar_hours: hours, ..before }).save(&path) {
        tracing::warn!(%error, "Cera could not keep the hours shown");
        return Outcome::Refused { words: "Cera could not keep the hours shown.".into() };
    }
    super::settings::touched(inner, false);
    Outcome::Done { changed: Vec::new() }
}

/// Show Up Next and Hide Up Next (D-0072): the sidebar's list turned on or off as Settings' switch does, kept on this
/// computer and shown at once in every Calendar window; nothing is asked of Proton.
pub(super) fn toggle_up_next(inner: &Arc<super::Inner>) -> Outcome {
    let Some(data) = inner.serving.data.as_deref() else { return Outcome::Refused { words: "Cera keeps no settings here.".into() } };
    let path = data.join(crate::preferences::FILE);
    let before = Preferences::load(&path);
    if let Err(error) = (Preferences { show_up_next: !before.show_up_next, ..before }).save(&path) {
        tracing::warn!(%error, "Cera could not keep Show Up Next");
        return Outcome::Refused { words: "Cera could not keep Show Up Next.".into() };
    }
    super::settings::touched(inner, false);
    Outcome::Done { changed: Vec::new() }
}

/// The command that turns Up Next on and off.
pub(super) const SHOW_UP_NEXT: &str = "show-up-next";

// ---- which calendars show ----

/// The commands of the sidebar and Go To that show and hide calendars: `calendar-show`, `calendar-hide`,
/// `calendar-only` (the calendar `<user>/<calendar>` in `rows`), `show-all-calendars`, `show-account-only` (the account
/// in `account`).
pub(super) const COMMANDS: &[&str] =
    &["calendar-show", "calendar-hide", "calendar-only", "show-all-calendars", "show-account-only", "show-reminders", crate::intents::FOCUS_ACCOUNTS];

/// Shows and hides calendars as `command` says: kept on this computer, or with Show and Hide Calendars on Every
/// Device each change written to Proton (only those Proton shows otherwise), put back if Proton refuses it.
pub(super) async fn command(inner: &Arc<super::Inner>, command: &Command) -> Outcome {
    if command.name == crate::intents::FOCUS_ACCOUNTS {
        // A Focus filter's accounts (`rows`, their user IDs): kept here, not in what the person chose, and not at Proton.
        let accounts = Some(command.rows.clone()).filter(|rows| !rows.is_empty());
        *inner.calendars.focus.lock().unwrap_or_else(PoisonError::into_inner) = accounts;
        let sender = inner.calendars.shown(inner.serving.data.as_deref());
        sender.send_modify(|_| {});
        return Outcome::Done { changed: Vec::new() };
    }
    // Go To's Show or Hide Reminders: the sidebar row's other state (D-0082).
    if command.name == "show-reminders" {
        let Some(reminders) = super::reminders::of(inner) else { return Outcome::Refused { words: "This computer keeps no reminders for Cera.".into() } };
        return match reminders.turn(!reminders.on()).await {
            Ok(()) => Outcome::Done { changed: Vec::new() },
            Err(words) => Outcome::Refused { words },
        };
    }
    // The sidebar's Scheduled Reminders (D-0082): turned on (the system asked the first time) or off.
    if matches!(command.name.as_str(), "calendar-show" | "calendar-hide") && command.rows.first().map(String::as_str) == Some(window::REMINDERS_ROW) {
        let Some(reminders) = super::reminders::of(inner) else { return Outcome::Refused { words: "This computer keeps no reminders for Cera.".into() } };
        return match reminders.turn(command.name == "calendar-show").await {
            Ok(()) => Outcome::Done { changed: Vec::new() },
            Err(words) => Outcome::Refused { words },
        };
    }
    let open = inner.calendars.lists(inner);
    let mut current = open.current.clone();
    while current.borrow_and_update().accounts.is_none() {
        if current.changed().await.is_err() {
            return Outcome::Refused { words: "The calendars are not listed yet.".into() };
        }
    }
    let lists = Arc::clone(&current.borrow());
    let all = lists.all();
    let named = command.rows.first().and_then(|key| key.split_once('/')).map(|(user, calendar)| (user.to_owned(), calendar.to_owned()));
    let is = |user: &str, calendar: &CalendarInfo| named.as_ref().is_some_and(|(named_user, id)| named_user == user && *id == calendar.id);
    let wanted: Wanted<'_> = match command.name.as_str() {
        "calendar-show" | "calendar-hide" if named.is_some() => {
            let show = command.name == "calendar-show";
            let lists = Arc::clone(&lists);
            Box::new(move |user, calendar| if is(user, calendar) { show } else { lists.shows(user, calendar) })
        }
        "calendar-only" if named.is_some() => Box::new(is),
        "show-all-calendars" => Box::new(|_, _| true),
        "show-account-only" if command.account.is_some() => {
            let account = command.account.clone().unwrap_or_default();
            Box::new(move |user, _| user == account)
        }
        _ => return Outcome::Refused { words: "That calendar is not listed.".into() },
    };
    if !lists.everywhere {
        let sender = inner.calendars.shown(inner.serving.data.as_deref());
        let mut shown = sender.borrow().clone();
        for (user, calendar) in &all {
            let now = wanted(user, calendar);
            if now != shown.is_shown(user, calendar) {
                shown.set(user, &calendar.id, now);
            }
        }
        if let Some(data) = &inner.serving.data
            && let Err(error) = shown.save(&data.join(shown::FILE))
        {
            tracing::warn!(%error, "Cera could not keep which calendars show");
        }
        sender.send_replace(shown);
        return Outcome::Done { changed: Vec::new() };
    }
    let changes: Vec<(String, String, bool)> =
        shown::proton_changes(&all, |user, calendar| wanted(user, calendar)).into_iter().map(|(user, calendar, shown)| (user.to_owned(), calendar.id.clone(), shown)).collect();
    let mut refused = None;
    for (user, calendar, show) in changes {
        let Some(account) = lists.accounts().iter().find(|account| account.user_id == user) else { continue };
        match account.open.set_calendar_shown(&calendar, show).await {
            Ok(()) => {
                inner.calendars.at_proton.lock().unwrap_or_else(PoisonError::into_inner).insert((user, calendar), show);
            }
            Err(error) => {
                refused.get_or_insert(error.to_string());
            }
        }
    }
    // The lists again, with what Proton took: the shown watch rings them without asking Proton.
    let sender = inner.calendars.shown(inner.serving.data.as_deref());
    sender.send_modify(|_| {});
    match refused {
        Some(why) => Outcome::Refused { words: format!("Proton did not show or hide the calendar: {why}") },
        None => Outcome::Done { changed: Vec::new() },
    }
}

// ---- Go To over the Calendar window ----

/// What Go To over the Calendar window reads the text typed with: the view and day shown, the week's start and length,
/// and how the platform writes dates and times.
pub(super) struct Dates {
    view: View,
    today: Date,
    week_start: Weekday,
    week_days: i64,
    twelve_hour: bool,
    day_first: bool,
}

impl Dates {
    /// The date row for `text`, where it reads as a day or a week alone (`calendar_commands::date_row`).
    pub(super) fn row(&self, text: &str) -> Option<crate::goto::Row> {
        let now = jiff::Timestamp::now().to_zoned(zone());
        let directory = cera_calendar::quick::Directory::default();
        let settings = cera_calendar::quick::Settings {
            now: &now,
            week_start: self.week_start,
            twelve_hour: self.twelve_hour,
            day_first: self.day_first,
            chosen: None,
            directory: &directory,
            dismissed: &[],
        };
        let typed = cera_calendar::quick::date_alone(text, &settings)?;
        Some(crate::calendar_commands::date_row(typed, self.view, self.today, self.week_start, self.week_days))
    }

    /// Go To's date mode's rows for `text` (`calendar_commands::date_mode_rows`): each reading a row, and where there
    /// are none the dim line saying so.
    pub(super) fn mode(&self, text: &str) -> (Vec<crate::goto::Row>, Option<String>) {
        let now = jiff::Timestamp::now().to_zoned(zone());
        let writing = crate::times::Writing { twelve_hour: self.twelve_hour, day_first: self.day_first, week_start: self.week_start };
        crate::calendar_commands::date_mode_rows(text, &now, writing, self.view, self.week_days)
    }

    /// The rows read from the text at Go To's top level, in the core's order (`calendar_commands::typed_rows`), those
    /// the Mac does now: the date row and Search Events for “…”.
    pub(super) fn typed(&self, text: &str) -> Vec<crate::goto::Row> {
        let key = |name| crate::one_list::key_in(crate::one_list::Here::Calendar, name, crate::commands::Platform::Mac);
        crate::calendar_commands::typed_rows(text, self.row(text), None, key("search-messages"), key("find-events"))
            .into_iter()
            .filter(|row| crate::mac_menus::calendar_go_to_serves(&row.id))
            .collect()
    }
}

/// What Go To over the Calendar window offers beside the one list: the calendars' rows (Hide Work, Show Only Work), the
/// window's own commands as `facts` stand, and how the text typed reads as a date.
pub(super) async fn go_to(inner: &Arc<super::Inner>, facts: &cera_wire::messages::CalendarFacts) -> (Vec<crate::goto::Row>, Vec<crate::goto::Row>, Dates) {
    let open = inner.calendars.lists(inner);
    let mut current = open.current.clone();
    let lists = match tokio::time::timeout(Duration::from_secs(2), async {
        while current.borrow_and_update().accounts.is_none() {
            if current.changed().await.is_err() {
                break;
            }
        }
    })
    .await
    {
        Ok(()) => Arc::clone(&current.borrow()),
        Err(_) => Arc::new(Lists::default()),
    };
    let several = lists.accounts().len() > 1;
    let all: Vec<(&Account, &CalendarInfo)> = lists.accounts().iter().flat_map(|account| account.calendars.iter().flatten().map(move |calendar| (account, calendar))).collect();
    let alike = crate::goto::alike(all.iter().map(|(account, calendar)| (account.user_id.as_str(), calendar.name.as_str())));
    let places: Vec<crate::goto::CalendarPlace> = all
        .iter()
        .zip(alike)
        .map(|((account, calendar), alike)| crate::goto::CalendarPlace {
            key: format!("{}/{}", account.user_id, calendar.id),
            name: calendar.name.clone(),
            whose: several.then(|| account.label.clone()),
            shared_by: (alike && calendar.kind == crate::calendar::CalendarKind::Shared && !calendar.owner.is_empty()).then(|| calendar.owner.clone()),
            shown: lists.shows(&account.user_id, calendar),
        })
        .collect();
    let calendars = crate::goto::calendar_rows(&places).into_iter().filter(|row| crate::mac_menus::calendar_go_to_serves(&row.id)).collect();
    let preferences = inner.serving.data.as_deref().map(|data| Preferences::load(&data.join(crate::preferences::FILE))).unwrap_or_default();
    let week_start = lists.week_start();
    let week_days = i64::from(preferences.days_per_week);
    let today = jiff::Timestamp::now().to_zoned(zone()).date();
    let date = facts.date.parse::<Date>().unwrap_or(today);
    let view = view_of(facts.view);
    // The event open, as GNOME's window names its selected one: its commands where it can be changed, the answers where
    // it is an invitation not cancelled.
    let open_item = facts.selected.as_deref().and_then(|key| inner.calendars.found(crate::calendar_window::item_key(key))).map(|found| found.item);
    let title = open_item.as_ref().map(super::calendar_edit::title_of);
    let invited = open_item.as_ref().filter(|item| !item.occurrence.cancelled).and_then(|item| item.occurrence.invited.map(|invited| invited.answer));
    let changeable = open_item.as_ref().filter(|item| crate::calendar_edits::editable(&item.calendar, &item.occurrence).is_ok());
    let (undo, copied) = inner.calendar_edits.undo_and_copied();
    let context = crate::calendar_commands::Context {
        view,
        today_shown: Period::new(view, date, week_start, week_days).contains(today),
        sidebar: facts.sidebar,
        hidden: lists.hidden(),
        selected: changeable.and(title.as_deref()),
        selected_repeats: changeable.is_some_and(|item| item.occurrence.recurring || item.occurrence.changed_occurrence),
        copied: copied.as_deref(),
        undo,
        invited: title.as_deref().zip(invited),
        hours: matches!(view, View::Day | View::Week).then(|| crate::calendar_zoom::snap(preferences.calendar_hours)),
        up_next: Some(preferences.show_up_next),
        reminders: super::reminders::of(inner).map(|reminders| reminders.on()),
        ..crate::calendar_commands::Context::default()
    };
    let commands = crate::calendar_commands::rows(crate::commands::Platform::Mac, &context)
        .into_iter()
        .filter(|row| crate::mac_menus::calendar_go_to_serves(&row.id))
        .collect();
    // The clock's words for three in the afternoon say whether it is a 12-hour clock.
    let afternoon = jiff::civil::date(2026, 1, 1).at(15, 0, 0, 0).to_zoned(zone()).map(|at| (inner.serving.clock)(&at)).unwrap_or_default();
    let dates = Dates { view, today, week_start, week_days, twelve_hour: !afternoon.contains("15"), day_first: facts.day_first };
    drop(open);
    (calendars, commands, dates)
}
