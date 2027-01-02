//! The Mac's menu bar item, as the core process keeps it (docs/design/mac.md, 3.5; DESIGN.md, "The tray and the menu
//! bar item"): the same [`Summary`] GNOME's tray is made from, read from the store of every open account on a minute's
//! tick, when an account's places or its calendar's store change (an event arriving shows in the next event at once, not
//! at the next minute), when an account signs in or is signed out, and when a setting changed, and
//! made into the menu's rows, the icon's state, its tooltip and, where the person asked, the next event's words for
//! the bar. Swift draws what is said here ([`View`]) and carries each row's [`Act`] out: the rows, their order, their
//! words and where each one goes are the core's.
//!
//! **Nothing here asks Proton.** A reading is the store's alone (`OpenAccount::tray_reading`), and a store's change
//! never causes a fetch (ARCHITECTURE.md, "Using the SDK"); `tests/core/guard.rs` holds the whole menu, over two
//! accounts, to no request at all.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use cera_wire::hello::App;
use cera_wire::messages::Route;
use jiff::Zoned;
use tokio::sync::{Notify, mpsc, watch};

use super::{Clock, Served};
use crate::card_names::CardNames;
use crate::commands::Platform;
use crate::core::OpenAccount;
use crate::preferences::Preferences;
use crate::tray::{Accounts, Badge, Clock as TrayClock, Command, Line, Mark, SignIn, Summary};

/// How long a change to the places waits for more before the store is read again.
const SETTLE: Duration = Duration::from_millis(500);

/// How often the preferences' file is looked at for a change, to show it at once (Show in Menu Bar, the next event's
/// title): a stat, no read until the file's time has changed.
const LOOK_AT_SETTINGS: Duration = Duration::from_secs(2);

/// What a row does when it is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Open `app` (opened by the core when it is not running) and carry `route` to it.
    Open { app: App, route: Route },
    /// The same in the app last in front, Cera Mail when none has been (Settings…, an account to sign in again).
    InFront(Route),
    /// A meeting's link, opened in the browser.
    Link(String),
    /// Quit Cera.
    Quit,
    /// Update Cera…: Sparkle's window, showing the update found (`crate::updates`).
    Update,
}

/// The kind of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A row that does something.
    Action,
    /// A grey line, saying what is.
    Note,
    Separator,
}

/// One row of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What names the row between two readings: the same row has the same key, so a click on a row the menu has since
    /// changed finds it, or finds nothing.
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub mark: Option<Mark>,
    /// What choosing it does; none on a note and a separator.
    pub act: Option<Act>,
}

/// What the item says now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// In the menu bar (Settings, General: Show in Menu Bar); off, the item is not there and the core runs on.
    pub shown: bool,
    pub badge: Badge,
    /// The next event beside the icon (Show Next Event in Menu Bar), none when it is off or there is none.
    pub title: Option<String>,
    /// The status line: the item's tooltip and its accessibility label.
    pub tooltip: String,
    pub items: Vec<Item>,
    /// The Next event row of Mail's sidebar (DESIGN.md, "The sidebar"): what the Mail window's places view carries as its
    /// foot row, from the same reading, none while there is no event to name.
    pub next_row: Option<crate::tray::NextRow>,
    /// The unread mail the setting counts (Settings, General: Dock Badge), less what is in accounts whose new mail
    /// notifies of nothing ([`Summary::counted`]): what Cera Mail's Dock icon carries. From the same reading.
    pub counted: u64,
    /// The invitations waiting over every open account: what Cera Calendar's Dock icon carries.
    pub invitations: u64,
    /// The Mac's panel, what a click on the item shows (D-0064, `super::menu_panel`); `items` stay the flat menu's
    /// rows, the same as GNOME's tray.
    pub panel: super::menu_panel::Panel,
    /// What each of the panel's keys does.
    pub acts: Vec<(String, Act)>,
}

impl View {
    /// What there is to say where there is no menu bar item: nothing shown, no row.
    pub fn nothing() -> Self {
        Self {
            shown: false,
            badge: Badge::None,
            title: None,
            tooltip: String::new(),
            items: Vec::new(),
            next_row: None,
            counted: 0,
            invitations: 0,
            panel: super::menu_panel::Panel::default(),
            acts: Vec::new(),
        }
    }

    /// What the item says with no account read: the three apps, Settings and Quit, as a first run's does.
    pub fn bare(settings: &Preferences, now: &Zoned, clock: TrayClock<'_>) -> Self {
        Self::of(&Summary::default(), settings, now, clock)
    }

    /// The item for `summary`, by `settings`.
    pub fn of(summary: &Summary, settings: &Preferences, now: &Zoned, clock: TrayClock<'_>) -> Self {
        let summary = &Summary { count: settings.unread_count, ..summary.clone() };
        let items = summary.lines_on(Platform::Mac, now, clock).into_iter().map(|line| item_of(line, summary)).collect();
        let made = super::menu_panel::panel(summary, now, clock, None);
        Self {
            shown: settings.show_in_top_bar,
            badge: summary.badge(),
            title: if settings.next_event_in_menu_bar { summary.bar_words(now, clock) } else { None },
            tooltip: summary.status_line(now, clock),
            items,
            next_row: summary.next_row(now, clock),
            counted: summary.counted(),
            invitations: summary.invitations as u64,
            panel: made.panel,
            acts: made.acts,
        }
    }

    /// The item with Update Cera… first, above a line, while `found` is an update Sparkle found and has not
    /// installed.
    #[must_use]
    pub fn with_update(mut self, found: Option<&crate::updates::Found>) -> Self {
        if found.is_some() {
            let row = Item {
                key: "update".to_owned(),
                kind: Kind::Action,
                title: crate::updates::UPDATE_TITLE.to_owned(),
                mark: None,
                act: Some(Act::Update),
            };
            let line = Item { key: String::new(), kind: Kind::Separator, title: String::new(), mark: None, act: None };
            self.items.splice(0..0, [row, line]);
        }
        if let Some(found) = found {
            self.panel.alerts.insert(0, super::menu_panel::update_row(found));
            self.acts.push(("update".to_owned(), Act::Update));
        }
        self
    }

    /// The row `key` names.
    pub fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.key == key && item.act.is_some())
    }

    /// What the row or the panel's part `key` names does, none where it has gone (the item changed under the click).
    pub fn act(&self, key: &str) -> Option<Act> {
        self.item(key).and_then(|item| item.act.clone()).or_else(|| self.acts.iter().find(|(known, _)| known == key).map(|(_, act)| act.clone()))
    }
}

fn item_of(line: Line, summary: &Summary) -> Item {
    match line {
        Line::Separator => Item { key: String::new(), kind: Kind::Separator, title: String::new(), mark: None, act: None },
        Line::Text(title) => Item { key: String::new(), kind: Kind::Note, title, mark: None, act: None },
        Line::Action(title, command) => Item {
            key: key_of(&command, summary),
            kind: Kind::Action,
            mark: command.mark(),
            act: Some(act_of(&command, summary)),
            title,
        },
    }
}

/// The name of a row, from what it opens.
fn key_of(command: &Command, summary: &Summary) -> String {
    match command {
        Command::Mail => "mail".into(),
        Command::Calendar => "calendar".into(),
        Command::Contacts => "contacts".into(),
        Command::Inbox => "inbox".into(),
        Command::Invitations => "invitations".into(),
        Command::Message(at) => summary.messages.get(*at).map_or_else(|| format!("message:{at}"), |message| format!("message:{}:{}", message.account, message.id)),
        Command::NewMessage => "new-message".into(),
        Command::NewEvent => "new-event".into(),
        Command::NewContact => "new-contact".into(),
        Command::Join(link) => format!("join:{link}"),
        Command::Event(at) => summary.events.get(*at).map_or_else(
            || format!("event:{at}"),
            |event| format!("event:{}:{}:{}:{}", event.account, event.calendar_id, event.event_id, event.start.timestamp().as_second()),
        ),
        Command::Tomorrow => "tomorrow".into(),
        Command::SignIn(key) => format!("sign-in:{key}"),
        Command::Preferences => "settings".into(),
        Command::Quit => "quit".into(),
    }
}

/// Where a row goes (docs/design/mac-process-model.md, 6, "The menu bar item"): "Inbox: 12 Unread" and a message
/// open Cera Mail at the place or message, an event row and "Invitations (2)…" Cera Calendar, New Message, New Event
/// and New Contact the right app's new item, "Mail", "Calendar" and "Contacts" the apps, Join the browser.
pub fn act_of(command: &Command, summary: &Summary) -> Act {
    let open = |app, route| Act::Open { app, route };
    match command {
        Command::Mail => open(App::Mail, Route::Present),
        Command::Calendar => open(App::Calendar, Route::Present),
        Command::Contacts => open(App::Contacts, Route::Present),
        Command::Inbox => open(App::Mail, Route::Inbox),
        Command::Message(at) => match summary.messages.get(*at) {
            Some(message) => open(App::Mail, Route::Message { account: message.account.clone(), id: message.id }),
            None => open(App::Mail, Route::Present),
        },
        Command::NewMessage => open(App::Mail, Route::NewMessage),
        Command::NewEvent => open(App::Calendar, Route::NewEvent),
        Command::NewContact => open(App::Contacts, Route::NewContact),
        Command::Event(at) => match summary.events.get(*at) {
            Some(event) => open(App::Calendar, event_route(event)),
            None => open(App::Calendar, Route::Present),
        },
        Command::Tomorrow => open(App::Calendar, Route::Tomorrow),
        Command::Invitations => open(App::Calendar, Route::Invitations),
        Command::Join(link) => Act::Link(link.clone()),
        Command::SignIn(account) => Act::InFront(Route::SignIn { account: account.clone() }),
        Command::Preferences => Act::InFront(Route::Settings),
        Command::Quit => Act::Quit,
    }
}

/// The route that opens `event` in Cera Calendar's window, its popover open (a reminder's click, a menu bar row, the Next
/// event row of Mail's sidebar).
pub fn event_route(event: &crate::tray::Event) -> Route {
    Route::Event {
        account: event.account.clone(),
        calendar: event.calendar_id.clone(),
        event: event.event_id.clone(),
        start: event.start.timestamp().as_second(),
        all_day: event.all_day,
    }
}

/// The app an [`Act::InFront`] goes to: the one last in front, else Cera Mail.
pub fn in_front(front: Option<App>) -> App {
    front.filter(|app| *app != App::Tool).unwrap_or(App::Mail)
}

/// The menu bar item of one core process: what it says now, kept current while the accounts are fed to it.
pub struct MenuBar {
    view: watch::Sender<Arc<View>>,
    settings: PathBuf,
    clock: Clock,
    every: Duration,
    wake: Arc<Notify>,
    feeding: Option<tokio::task::AbortHandle>,
    /// The update Sparkle found and has not installed, whose row leads the menu.
    update: Arc<std::sync::Mutex<Option<crate::updates::Found>>>,
}

impl MenuBar {
    /// A menu bar item that says [`View::bare`] until it is fed accounts. `settings` is the preferences' file, `every`
    /// the minute's tick ([`crate::running::SUMMARY_EVERY`]).
    pub fn new(settings: PathBuf, clock: Clock, every: Duration) -> Self {
        let bare = Self::bare(&settings, &clock, None);
        Self {
            view: watch::channel(Arc::new(bare)).0,
            settings,
            clock,
            every,
            wake: Arc::new(Notify::new()),
            feeding: None,
            update: Arc::default(),
        }
    }

    fn bare(settings: &Path, clock: &Clock, update: Option<&crate::updates::Found>) -> View {
        let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
        View::bare(&Preferences::load(settings), &now, &**clock).with_update(update)
    }

    /// An update Sparkle found, or none: its row leads the menu, or goes.
    pub fn set_update(&self, found: Option<crate::updates::Found>) {
        let mut update = self.update.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if *update == found {
            return;
        }
        *update = found;
        drop(update);
        if self.feeding.is_some() {
            self.wake.notify_one();
        } else {
            self.show_bare();
        }
    }

    /// What a first run says, with the update's row where there is one.
    fn show_bare(&self) {
        let found = self.update.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let bare = Arc::new(Self::bare(&self.settings, &self.clock, found.as_ref()));
        self.view.send_if_modified(|view| {
            let changed = **view != *bare;
            *view = bare;
            changed
        });
    }

    /// What the item says now, and each time it changes.
    pub fn subscribe(&self) -> watch::Receiver<Arc<View>> {
        self.view.subscribe()
    }

    /// Reads the store again now, as after a setting changed or something the core knows changed the menu.
    pub fn refresh(&self) {
        self.wake.notify_one();
    }

    /// Keeps the item current from `served`, the accounts the core process serves, on the runtime this is called on:
    /// each account's store read, the places watched. Fed again, it follows the new accounts.
    pub fn feed(&mut self, served: watch::Receiver<Arc<Vec<Served>>>) {
        self.stop();
        let task = Task {
            view: self.view.clone(),
            settings: self.settings.clone(),
            clock: Arc::clone(&self.clock),
            every: self.every,
            wake: Arc::clone(&self.wake),
            update: Arc::clone(&self.update),
        };
        self.feeding = Some(tokio::spawn(task.run(served)).abort_handle());
    }

    /// Stops reading (the core is not open now): the item says what a first run's does.
    pub fn stop(&mut self) {
        if let Some(task) = self.feeding.take() {
            task.abort();
        }
        self.show_bare();
    }
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        if let Some(task) = self.feeding.take() {
            task.abort();
        }
    }
}

/// An account's places watched: told to the task, one nudge for each change.
struct Watching {
    user_id: String,
    /// Which opening of the account it is, so one signed in again is watched anew.
    opened: usize,
    /// The places' watch and the calendar store's.
    tasks: [tokio::task::AbortHandle; 2],
}

impl Drop for Watching {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

struct Task {
    view: watch::Sender<Arc<View>>,
    settings: PathBuf,
    clock: Clock,
    every: Duration,
    wake: Arc<Notify>,
    update: Arc<std::sync::Mutex<Option<crate::updates::Found>>>,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

impl Task {
    async fn run(self, mut served: watch::Receiver<Arc<Vec<Served>>>) {
        let (nudge, mut nudged) = mpsc::unbounded_channel::<()>();
        let mut watching: Vec<Watching> = Vec::new();
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + self.every, self.every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut look = tokio::time::interval(LOOK_AT_SETTINGS);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut seen = modified(&self.settings);
        loop {
            let current = served.borrow_and_update().clone();
            self.watch(&current, &mut watching, &nudge);
            let summary = self.read(&current).await;
            self.publish(&summary);
            loop {
                tokio::select! {
                    _ = tick.tick() => break,
                    changed = served.changed() => {
                        if changed.is_err() {
                            return;
                        }
                        break;
                    }
                    Some(()) = nudged.recv() => {
                        tokio::time::sleep(SETTLE).await;
                        while nudged.try_recv().is_ok() {}
                        break;
                    }
                    () = self.wake.notified() => break,
                    _ = look.tick() => {
                        let now = modified(&self.settings);
                        if now != seen {
                            seen = now;
                            self.publish(&summary);
                        }
                    }
                }
            }
        }
    }

    /// Starts watching the places of each open account not watched, and stops watching those that are gone.
    fn watch(&self, served: &[Served], watching: &mut Vec<Watching>, nudge: &mpsc::UnboundedSender<()>) {
        watching.retain(|watched| served.iter().any(|one| one.account.user_id == watched.user_id && one.open.as_ref().is_some_and(|open| Arc::as_ptr(open) as usize == watched.opened)));
        for one in served {
            let Some(open) = &one.open else { continue };
            let opened = Arc::as_ptr(open) as usize;
            if watching.iter().any(|watched| watched.user_id == one.account.user_id && watched.opened == opened) {
                continue;
            }
            let (places_of, events_of, places_nudge, events_nudge) = (Arc::clone(open), Arc::clone(open), nudge.clone(), nudge.clone());
            let places = tokio::spawn(async move {
                let Ok(mut changes) = places_of.watch_places().await else { return };
                loop {
                    changes.next().await;
                    if places_nudge.send(()).is_err() {
                        return;
                    }
                }
            });
            // The events kept in the calendar's store too: the Next event row and the menu's events come as the store
            // fills (a range fetched, a poll, a change of the person's), not at the minute's tick after it.
            let events = tokio::spawn(async move {
                let Ok(watch) = events_of.watch_calendar_store().await else { return };
                while watch.next().await.is_ok() {
                    if events_nudge.send(()).is_err() {
                        return;
                    }
                }
            });
            watching.push(Watching { user_id: one.account.user_id.clone(), opened, tasks: [places.abort_handle(), events.abort_handle()] });
        }
    }

    /// The store's reading of every open account, as one summary.
    async fn read(&self, served: &[Served]) -> Summary {
        let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
        let open: Vec<(&Served, &Arc<OpenAccount>)> = served.iter().filter_map(|one| Some((one, one.open.as_ref()?))).collect();
        // The calendars shown on this computer (D-0099): the choices' file sits beside the preferences'.
        let shown = crate::calendar::shown::Shown::load(&self.settings.with_file_name(crate::calendar::shown::FILE));
        let everywhere = Preferences::load(&self.settings).calendars_on_every_device;
        let mut readings = Vec::new();
        for (_, account) in &open {
            match account.tray_reading(&now, &shown, everywhere).await {
                Ok(reading) => readings.push(reading),
                Err(error) => tracing::warn!(%error, "the menu bar item could not read the store"),
            }
        }
        let accounts = Accounts {
            count: Preferences::load(&self.settings).unread_count,
            sign_in: served
                .iter()
                .filter(|one| one.open.is_none())
                .map(|one| SignIn { key: one.account.user_id.clone(), name: crate::sign_in_page::shown_name(&one.account) })
                .collect(),
            open: open.iter().map(|(one, _)| (one.account.user_id.clone(), one.label.clone())).collect(),
        };
        let mut summary = Summary::compose(&readings, &accounts);
        // Each open account's tint, the mark that names a message's account in the panel (D-0038).
        summary.tints = open.iter().filter_map(|(one, _)| Some((one.account.user_id.clone(), one.tint?.hex().to_owned()))).collect();
        // A sender by the name on the person's card (`card_names`): one store query an account, no request.
        let names = CardNames::read(&open.iter().map(|(_, account)| Arc::clone(account)).collect::<Vec<_>>()).await;
        summary.named_by(&names)
    }

    fn publish(&self, summary: &Summary) {
        let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::system());
        let found = self.update.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let view = Arc::new(View::of(summary, &Preferences::load(&self.settings), &now, &*self.clock).with_update(found.as_ref()));
        self.view.send_if_modified(|current| {
            let changed = **current != *view;
            *current = view;
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::{Event, SignIn, Unread};

    fn at(time: &str) -> Zoned {
        format!("2027-01-12T{time}[Europe/Copenhagen]").parse().expect("a time")
    }

    fn clock(time: &Zoned) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn event(title: &str, start: &str, end: &str) -> Event {
        Event {
            title: title.into(),
            start: at(start),
            end: at(end),
            all_day: false,
            link: None,
            account: "u1".into(),
            calendar_id: "cal".into(),
            event_id: format!("e-{title}"),
            colour: None,
            place: None,
        }
    }

    fn summary() -> Summary {
        let mut meeting = event("Design review", "14:00:00", "15:00:00");
        meeting.link = Some("https://meet.proton.me/join/id".into());
        Summary {
            has_accounts: true,
            unread: 3,
            invitations: 1,
            events: vec![meeting],
            messages: vec![Unread {
                account: "u1".into(),
                id: 42,
                from: "Anna Berg".into(),
                sender: crate::mail::MessagePerson { name: "Anna Berg".into(), address: "anna@example.org".into() },
                subject: "Budget".into(),
                time: 1,
                whose: None,
            }],
            sign_in: vec![SignIn { key: "u2".into(), name: "John Smith".into() }],
            ..Summary::default()
        }
    }

    fn acts(view: &View) -> std::collections::HashMap<String, Act> {
        view.items.iter().filter_map(|item| Some((item.key.clone(), item.act.clone()?))).collect()
    }

    #[test]
    fn every_row_goes_where_the_design_says() {
        let now = at("13:50:00");
        let view = View::of(&summary(), &Preferences::default(), &now, &clock);
        let acts = acts(&view);
        let open = |app, route| Some(&Act::Open { app, route }).cloned();
        assert_eq!(acts.get("inbox").cloned(), open(App::Mail, Route::Inbox));
        assert_eq!(acts.get("message:u1:42").cloned(), open(App::Mail, Route::Message { account: "u1".into(), id: 42 }));
        let event = acts.get(&format!("event:u1:cal:e-Design review:{}", at("14:00:00").timestamp().as_second())).cloned();
        assert_eq!(
            event,
            open(
                App::Calendar,
                Route::Event { account: "u1".into(), calendar: "cal".into(), event: "e-Design review".into(), start: at("14:00:00").timestamp().as_second(), all_day: false }
            )
        );
        assert_eq!(acts.get("invitations").cloned(), open(App::Calendar, Route::Invitations));
        assert_eq!(acts.get("new-message").cloned(), open(App::Mail, Route::NewMessage));
        assert_eq!(acts.get("new-event").cloned(), open(App::Calendar, Route::NewEvent));
        assert_eq!(acts.get("new-contact").cloned(), open(App::Contacts, Route::NewContact));
        assert_eq!(acts.get("mail").cloned(), open(App::Mail, Route::Present));
        assert_eq!(acts.get("calendar").cloned(), open(App::Calendar, Route::Present));
        assert_eq!(acts.get("contacts").cloned(), open(App::Contacts, Route::Present));
        assert_eq!(acts.get("join:https://meet.proton.me/join/id").cloned(), Some(Act::Link("https://meet.proton.me/join/id".into())));
        assert_eq!(acts.get("sign-in:u2").cloned(), Some(Act::InFront(Route::SignIn { account: "u2".into() })));
        assert_eq!(acts.get("settings").cloned(), Some(Act::InFront(Route::Settings)));
        assert_eq!(acts.get("quit").cloned(), Some(Act::Quit));
    }

    #[test]
    fn the_words_are_the_trays_and_the_marks_are_the_two_a_glance_looks_for() {
        let now = at("13:50:00");
        let view = View::of(&summary(), &Preferences::default(), &now, &clock);
        let words: Vec<&str> = view.items.iter().filter(|item| item.kind != Kind::Separator).map(|item| item.title.as_str()).collect();
        assert_eq!(words.first(), Some(&"John Smith Must Sign In Again…"), "the alerts first");
        assert!(words.contains(&"Inbox: 3 Unread") && words.contains(&"Anna Berg: Budget") && words.contains(&"Design review, 14:00 to 15:00, in 10 min"));
        assert!(words.contains(&"Join Proton Meet") && words.contains(&"Invitations (1)…") && words.contains(&"Quit Cera"));
        let marks: Vec<(&str, Mark)> = view.items.iter().filter_map(|item| Some((item.title.as_str(), item.mark?))).collect();
        assert_eq!(marks, [("John Smith Must Sign In Again…", Mark::Warning), ("Join Proton Meet", Mark::Camera)]);
        assert_eq!(view.badge, Badge::SignIn);
        assert_eq!(view.tooltip, "John Smith must sign in again · 3 unread · Next: Design review at 14:00");
    }

    #[test]
    fn the_next_event_is_in_the_bar_only_where_asked_and_its_title_is_what_is_cut() {
        let now = at("13:50:00");
        let off = View::of(&summary(), &Preferences::default(), &now, &clock);
        assert_eq!(off.title, None, "off by default");
        let on = Preferences { next_event_in_menu_bar: true, ..Preferences::default() };
        assert_eq!(View::of(&summary(), &on, &now, &clock).title.as_deref(), Some("Design review, 14:00"));
        let begun = View::of(&summary(), &on, &at("14:20:00"), &clock);
        assert_eq!(begun.title.as_deref(), Some("Design review, until 15:00"));
        let long = Summary { events: vec![event("A quarterly planning review with everyone", "14:00:00", "15:00:00")], ..summary() };
        assert_eq!(View::of(&long, &on, &now, &clock).title.as_deref(), Some("A quarterly planning re…, 14:00"));
        let none = Summary { events: vec![], ..summary() };
        assert_eq!(View::of(&none, &on, &now, &clock).title, None, "no event, nothing beside the icon");
    }

    #[test]
    fn show_in_menu_bar_is_the_settings() {
        let now = at("13:50:00");
        assert!(View::of(&summary(), &Preferences::default(), &now, &clock).shown, "on by default");
        let off = Preferences { show_in_top_bar: false, ..Preferences::default() };
        assert!(!View::of(&summary(), &off, &now, &clock).shown);
    }

    #[test]
    fn with_no_account_the_menu_offers_the_apps_settings_and_quit() {
        let view = View::bare(&Preferences::default(), &at("13:50:00"), &clock);
        let words: Vec<&str> = view.items.iter().filter(|item| item.kind == Kind::Action).map(|item| item.title.as_str()).collect();
        assert_eq!(words, ["Mail", "Calendar", "Contacts", "Settings…", "Quit Cera"]);
        assert_eq!(view.badge, Badge::None);
    }

    #[test]
    fn an_update_found_leads_the_menu_until_it_goes() {
        let found = crate::updates::Found { version: "0.2.0".into(), build: "202701051230".into() };
        let view = View::bare(&Preferences::default(), &at("13:50:00"), &clock).with_update(Some(&found));
        assert_eq!(view.items[0].title, "Update Cera…");
        assert_eq!(view.item("update").and_then(|item| item.act.clone()), Some(Act::Update));
        assert_eq!(view.items[1].kind, Kind::Separator, "a line under it");
        let gone = View::bare(&Preferences::default(), &at("13:50:00"), &clock).with_update(None);
        assert!(gone.item("update").is_none());
    }

    #[test]
    fn settings_and_a_sign_in_go_to_the_app_last_in_front_else_mail() {
        assert_eq!(in_front(None), App::Mail);
        assert_eq!(in_front(Some(App::Contacts)), App::Contacts);
        assert_eq!(in_front(Some(App::Tool)), App::Mail);
    }
}
