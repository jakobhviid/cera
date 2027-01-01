//! What the core process runs in the background once its accounts are open, in GNOME's start-up order and at its
//! times (`crate::running::START_UP`): each account's calendars kept current, the calendar's first look and its fill,
//! the auto-replies, the content index, the sender pictures (and again every twenty minutes) and the contacts' cards.
//! An account signed in later gets what GNOME gives one: its calendars kept current, its content index, its pictures
//! and its auto-reply. Every step is the same call GNOME's makes, with the same checks first, so the requests are
//! GNOME's (`tests/core/guard.rs`).
//!
//! Each account's notifications are followed here too where the platform posts them ([`super::notices`], the Mac's
//! core process), at GNOME's step (`Step::Notifications`, at once); the menu bar item's summary is
//! [`super::menu_bar`]'s (9B).
//!
//! Not run here until their packages bring them to the Mac: the system's calendars and contacts, the local CalDAV and
//! CardDAV server, the desktop's search and the AI agents' server (8C). Whether a window is in use is what the apps say
//! of theirs (`ToCore::Windows`), the most in use of them: it paces Proton's event loop (`Core::follow_windows`), the
//! calendars' checks and the content fill, as GNOME's windows do.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::civil::Weekday;
use jiff::tz::TimeZone;
use tokio::sync::watch;

use super::Served;
use crate::calendar::Windows;
use crate::calendar::Background as CalendarCurrent;
use crate::calendar::shown::Shown;
use crate::core::{Core, OpenAccount};
use crate::preferences::Preferences;
use crate::running::fills::{self, HeldBack, Wants};
use crate::running::{OneAtATime, Step};

/// What the platform says holds the fills back, beside the request guard: a metered or constrained connection, a
/// power saving mode.
pub trait Conditions: Send + Sync {
    fn held_back(&self) -> bool;
}

/// When each step comes, after the accounts open: [`Pacing::START_UP`]'s, GNOME's; a test's own.
#[derive(Clone, Copy, Debug)]
pub struct Pacing {
    pub warm_after: Duration,
    pub auto_reply_after: Duration,
    pub fill_after: Duration,
    pub pictures_every: Duration,
    /// How often the settings' file is read for a Spotlight switch, and how often the index is made again.
    pub spotlight_look: Duration,
    pub spotlight_every: Duration,
}

impl Pacing {
    pub const START_UP: Self = Self {
        warm_after: crate::running::after(Step::CalendarWarm),
        auto_reply_after: crate::running::after(Step::AutoReplies),
        fill_after: crate::running::after(Step::ContactCards),
        pictures_every: crate::running::PICTURES_EVERY,
        spotlight_look: super::spotlight::LOOK,
        spotlight_every: super::spotlight::EVERY,
    };
}

/// The platform's notifications, and the person's clock for their words.
pub type Posting = (Arc<dyn super::notices::Notices>, super::Clock);

/// Spotlight's index, where the platform has one, and the person's clock for the words of its rows.
pub type Indexing = (Arc<dyn super::spotlight::Index>, super::Clock);

/// The core process's background work while it runs: dropped, every step stops.
pub struct Background {
    tasks: Vec<tokio::task::AbortHandle>,
    /// The notifications, where the platform posts them.
    notes: Option<Arc<super::notices::Notes>>,
}

impl Background {
    /// A button's work with no window (Archive, Mark as Read, Snooze and the answers), where notifications are
    /// followed: the work, to wait for.
    pub fn answer(&self, target: crate::notify::notice::Target) -> Option<tokio::task::JoinHandle<()>> {
        self.notes.as_ref().map(|notes| notes.answer(target))
    }
}

impl Background {
    /// An account's New Mail choice changed: read from its store again, and told to the account's loop.
    pub fn new_mail_changed(&self, user_id: &str) {
        if let Some(notes) = &self.notes {
            notes.choose(user_id);
        }
    }

    /// Reminders and invitations on or off, told to the notifications running.
    pub fn want_notifications(&self, reminders: bool, invitations: bool) {
        if let Some(notes) = &self.notes {
            notes.want(reminders, invitations);
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// One fill of each kind at a time, for the process.
#[derive(Default)]
struct Gates {
    avatars: OneAtATime,
    calendar: OneAtATime,
}

/// What every step reads.
#[derive(Clone)]
struct Shared {
    core: Arc<Core>,
    data: PathBuf,
    held_back: HeldBack,
    gates: Arc<Gates>,
    served: watch::Receiver<Arc<Vec<Served>>>,
}

impl Shared {
    fn preferences(&self) -> Preferences {
        Preferences::load(&self.data.join(crate::preferences::FILE))
    }

    /// The calendars the person shows, as kept, and whether the checks follow Proton's.
    fn wants(&self) -> Wants {
        let (shown, settings) = (self.data.join(crate::calendar::shown::FILE), self.data.join(crate::preferences::FILE));
        Arc::new(move || (Shown::load(&shown), Preferences::load(&settings).calendars_on_every_device))
    }

    /// The pictures' fills, each turned on or off as the settings say first.
    async fn pictures(&self, accounts: Vec<Arc<OpenAccount>>) {
        let settings = self.preferences();
        let (avatars, icons) = (Arc::clone(self.core.avatars()), Arc::clone(self.core.site_icons()));
        let _ = tokio::task::spawn_blocking(move || {
            avatars.set_on(settings.sender_avatars);
            icons.set_on(settings.website_icons);
        })
        .await;
        if self.held_back.as_ref()() {
            return;
        }
        // Held loosely between one account's fill and the next, so a Sign Out of one waits for none.
        let accounts = fills::loosely(accounts);
        let pictures = fills::avatars(accounts.iter().filter_map(std::sync::Weak::upgrade).collect(), Arc::clone(&self.held_back), &self.gates.avatars).await;
        let mut icons = 0;
        for open in accounts.iter().filter_map(std::sync::Weak::upgrade) {
            icons += fills::site_icons(open).await;
        }
        tracing::debug!(pictures, icons, "the sender pictures' fill");
    }
}

/// How often the core process looks at Save Contacts In for the bond's runner: the apps keep the setting, and the
/// process reads its file (no request).
const SAVE_IN_LOOK: Duration = Duration::from_secs(30);

/// The accounts open now, of those served.
fn open_of(served: &[Served]) -> Vec<(String, Arc<OpenAccount>)> {
    served.iter().filter_map(|served| Some((served.account.user_id.clone(), Arc::clone(served.open.as_ref()?)))).collect()
}

impl Background {
    /// Starts the steps for the accounts `served` gives, now and as they change, on the runtime it is called on.
    /// `windows` is how the apps' windows stand, the most in use of them; `notices`, where the platform posts notifications, with the person's
    /// clock for their words.
    pub fn start(
        core: Arc<Core>,
        mut served: watch::Receiver<Arc<Vec<Served>>>,
        mut windows: watch::Receiver<Windows>,
        conditions: Arc<dyn Conditions>,
        (data, notices, spotlight): (PathBuf, Option<Posting>, Option<Indexing>),
        pacing: Pacing,
        (front, bond): (watch::Receiver<Option<(String, u64)>>, Arc<crate::contacts::area::BondControl>),
    ) -> Self {
        let guard = Arc::clone(core.guard());
        let held_back: HeldBack = {
            let conditions = Arc::clone(&conditions);
            Arc::new(move || conditions.held_back())
        };
        let mut tasks = Vec::new();
        // Each account's notifications, at once (`Step::Notifications`).
        let notes = notices.map(|(notices, clock)| {
            let (notes, task) = super::notices::start(notices, served.clone(), data.clone(), clock, front);
            tasks.push(task.abort_handle());
            notes
        });
        // Spotlight's index, where the platform has one: kept as the switches say, off until the person turns a kind on.
        if let Some((index, clock)) = spotlight {
            tasks.push(
                super::spotlight::start(index, served.clone(), data.clone(), clock, pacing.spotlight_look, pacing.spotlight_every).abort_handle(),
            );
        }
        let shared = Shared {
            core: Arc::clone(&core),
            data,
            held_back: Arc::clone(&held_back),
            gates: Arc::default(),
            served: served.clone(),
        };

        // The content index's pace: held back as the platform says, and while no app is connected.
        core.content_pace().set_held_back(Arc::clone(&held_back), Arc::clone(&guard));
        core.content_pace().set_in_use(*windows.borrow() == Windows::InUse);

        let first = open_of(&served.borrow_and_update());
        let accounts = |open: &[(String, Arc<OpenAccount>)]| open.iter().map(|(_, open)| Arc::clone(open)).collect::<Vec<_>>();

        // The one contacts area of the accounts open, settled as they come and go and as Save Contacts In changes, and
        // the contacts bond's runner beside it (`contacts::area`), as GNOME's `contacts_area` does.
        {
            let (shared, mut served) = (shared.clone(), served.clone());
            tasks.push(
                tokio::spawn(async move {
                    let mut settled: Option<(Vec<String>, Option<String>)> = None;
                    let mut every = tokio::time::interval(SAVE_IN_LOOK);
                    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        let open: Vec<Arc<OpenAccount>> = open_of(&served.borrow_and_update()).into_iter().map(|(_, open)| open).collect();
                        let save_in = shared.preferences().save_contacts_in;
                        let now = (open.iter().map(|open| open.user_id.clone()).collect::<Vec<_>>(), save_in.clone());
                        // A bond made or left by the Sync page: settled again, the runner started where the records left
                        // each follower. While an act holds the runner stopped none is started.
                        if bond.held() {
                            settled = None;
                        } else if settled.as_ref() != Some(&now) {
                            // The last runner stops before the area changes under it.
                            bond.keep(None);
                            let area = crate::contacts::area::settle(&open).await;
                            let data = shared.data.clone();
                            let options: Arc<dyn Fn() -> crate::contacts::bond::Options + Send + Sync> = Arc::new(move || {
                                crate::contacts::bond::Options::from_preferences(&Preferences::load(&data.join(crate::preferences::FILE)))
                            });
                            bond.keep(Some(crate::contacts::area::Runner::start(&area, &open, save_in.as_deref(), options)));
                            settled = Some(now);
                        }
                        tokio::select! {
                            changed = served.changed() => if changed.is_err() { return },
                            _ = every.tick() => {}
                            () = bond.rung() => settled = None,
                        }
                    }
                })
                .abort_handle(),
            );
        }

        // Each account's calendars kept current, and the event loop's pace, followed as accounts come and go and the
        // apps' windows change.
        {
            let (shared, guard, held_back) = (shared.clone(), Arc::clone(&guard), Arc::clone(&held_back));
            let keep_held: HeldBack = Arc::new(move || !guard.stops_made().is_empty() || held_back());
            tasks.push(
                tokio::spawn(async move {
                    let runtime = tokio::runtime::Handle::current();
                    let mut current: Vec<(String, CalendarCurrent)> = Vec::new();
                    // The accounts at the last look; none before the first.
                    let mut known: Option<Vec<String>> = None;
                    loop {
                        let open = open_of(&served.borrow_and_update());
                        let now = *windows.borrow_and_update();
                        shared.core.content_pace().set_in_use(now == Windows::InUse);
                        let opened: Vec<&OpenAccount> = open.iter().map(|(_, open)| open.as_ref()).collect();
                        shared.core.follow_windows(now, &opened).await;
                        current.retain(|(user_id, _)| open.iter().any(|(id, _)| id == user_id));
                        for (user_id, account) in &open {
                            if !current.iter().any(|(id, _)| id == user_id) {
                                let held = Arc::clone(&keep_held);
                                let timer = CalendarCurrent::start(Arc::clone(account), shared.wants(), held, now, &runtime);
                                current.push((user_id.clone(), timer));
                            }
                        }
                        for (_, timer) in &current {
                            timer.windows(now);
                        }
                        // An account signed in while the process runs: what GNOME's start gives one then.
                        if let Some(before) = &known {
                            let new: Vec<Arc<OpenAccount>> =
                                open.iter().filter(|(id, _)| !before.contains(id)).map(|(_, open)| Arc::clone(open)).collect();
                            if !new.is_empty() {
                                let shared = shared.clone();
                                tokio::spawn(async move {
                                    let guard = Arc::clone(shared.core.guard());
                                    fills::content_search(new.clone(), Arc::clone(&guard), Arc::clone(&shared.held_back)).await;
                                    shared.pictures(new.clone()).await;
                                    fills::auto_replies(new, guard).await;
                                });
                            }
                        }
                        known = Some(open.iter().map(|(id, _)| id.clone()).collect());
                        tokio::select! {
                            changed = served.changed() => if changed.is_err() { return },
                            changed = windows.changed() => if changed.is_err() { return },
                        }
                    }
                })
                .abort_handle(),
            );
        }

        // The calendar's first look, then its fill.
        {
            let (shared, opened) = (shared.clone(), accounts(&first));
            tasks.push(
                tokio::spawn(async move {
                    tokio::time::sleep(pacing.warm_after).await;
                    let guard = Arc::clone(shared.core.guard());
                    if !guard.stops_made().is_empty() {
                        return;
                    }
                    let (shown, everywhere) = shared.wants()();
                    let zone = TimeZone::system();
                    if fills::calendar_warm(&opened, &shown, everywhere, Weekday::Monday, &zone).await {
                        let held_back = Arc::clone(&shared.held_back);
                        fills::calendar(opened, guard, held_back, shared.wants(), zone, &shared.gates.calendar).await;
                    }
                })
                .abort_handle(),
            );
        }

        // The auto-replies, for their notices.
        {
            let (shared, opened) = (shared.clone(), accounts(&first));
            tasks.push(
                tokio::spawn(async move {
                    tokio::time::sleep(pacing.auto_reply_after).await;
                    fills::auto_replies(opened, Arc::clone(shared.core.guard())).await;
                })
                .abort_handle(),
            );
        }

        // The fills: the content index, the pictures (then every twenty minutes, for new senders), the contacts' cards.
        {
            let (shared, opened) = (shared.clone(), accounts(&first));
            tasks.push(
                tokio::spawn(async move {
                    tokio::time::sleep(pacing.fill_after).await;
                    let guard = Arc::clone(shared.core.guard());
                    fills::content_search(opened.clone(), Arc::clone(&guard), Arc::clone(&shared.held_back)).await;
                    let pictures = {
                        let shared = shared.clone();
                        tokio::spawn(async move {
                            let mut every = tokio::time::interval(pacing.pictures_every);
                            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                            loop {
                                every.tick().await;
                                // The accounts open at each round, a later sign-in's too.
                                let open = open_of(&shared.served.borrow());
                                shared.pictures(open.into_iter().map(|(_, open)| open).collect()).await;
                            }
                        })
                    };
                    fills::contact_cards(opened, guard, Arc::clone(&shared.held_back)).await;
                    let _ = pictures.await;
                })
                .abort_handle(),
            );
        }
        Self { tasks, notes }
    }
}
