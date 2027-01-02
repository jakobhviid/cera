//! **Reminders in the Calendar window** (DESIGN.md, "Reminders"; D-0082): this computer's reminders, Apple's
//! Reminders on the Mac (EventKit) and Evolution Data Server's task lists on GNOME, shown among the events as Apple's
//! Calendar shows Apple's. The rules are `cera_calendar::reminders`; this is the part both windows share: the
//! platform's store behind [`Store`] (EDS in `cera_linux::eds_tasks`, EventKit in the Mac's core process through
//! `cera-bridge`'s `SystemReminders`), the setting that turns them on (the sidebar's row, off until the person turns it
//! on and the system allows it), what a window reads for its days, and every change: the ring, a drag, the popover's
//! fields, a new reminder, Delete, and Undo of each.
//!
//! **It asks Proton nothing.** Proton has no tasks, and nothing of a reminder leaves the computer: nothing here holds an
//! account, and `tests/core/reminders.rs` shows a window with reminders shown, completed, moved and made asking the fake
//! Proton nothing more than the same window without them. Cera sends no notification for a reminder: Reminders and
//! GNOME's own apps already do.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use cera_calendar::reminders::{self as rules, Drop, Due, List, Priority, Reminder, Repeat};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::Zoned;
use tokio::sync::watch;

use crate::calendar_edits::UndoStack;
use crate::preferences::Preferences;
use crate::system_contacts::Access;

/// The platform's store of reminders, its plain operations only: what shows, what a change means and what is said are
/// the core's. `id`s are the store's own and opaque to the core.
#[async_trait::async_trait]
pub trait Store: Send + Sync {
    /// Whether the person lets Cera use them, without asking.
    async fn access(&self) -> Access;
    /// Asks the person (the system's question, the first time only) and says what they let.
    async fn ask(&self) -> Access;
    /// Every list of reminders.
    async fn lists(&self) -> Result<Vec<List>, String>;
    /// The reminders with a date, done or not, at least those due from `from` until `to` (more is no harm: the core
    /// keeps those that show).
    async fn reminders(&self, from: &Zoned, to: &Zoned) -> Result<Vec<Reminder>, String>;
    /// Writes `reminder` in place of `before` (the same `id`; its list may differ).
    async fn write(&self, reminder: &Reminder, before: &Reminder) -> Result<(), String>;
    /// Makes `reminder` in its list and gives its `id`.
    async fn make(&self, reminder: &Reminder) -> Result<String, String>;
    /// Deletes the reminder `id`; gone already is no error.
    async fn remove(&self, id: &str) -> Result<(), String>;
    /// Opens the platform's own app at the reminder `id` (Show in Reminders).
    async fn show(&self, id: &str) -> Result<(), String>;
    /// The platform's own app for reminders, by its name, where there is one ("Reminders", "Evolution").
    fn app(&self) -> Option<String>;
    /// What the platform calls this computer's own things in a sidebar ("On My Mac", "On This Computer").
    fn place(&self) -> &'static str;
    /// Why the person may not use them, where refused, in the words the row says.
    fn refused(&self) -> &'static str;
    /// Whether it keeps a reminder's flag (EventKit keeps none: Reminders' flags are its own).
    fn flags(&self) -> bool {
        true
    }
}

/// What the window says when the system refuses Cera the Mac's reminders.
pub const MAC_REFUSED: &str = "Not allowed: allow Cera in System Settings, Privacy & Security, Reminders.";

/// What is said where a reminder acted on is not there any more (deleted in Reminders meanwhile).
pub const GONE: &str = "That reminder is not there any more";

/// What is said where the reminder's list takes no changes.
pub const READ_ONLY: &str = "This list of reminders is read-only";

/// What is said where no list takes a new reminder.
pub const NO_LIST: &str = "No list of reminders takes new ones";

/// One reminder a window shows, with its list's name and colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub reminder: Reminder,
    pub list: String,
    pub colour: String,
    pub writable: bool,
}

/// The sidebar's row for this computer's reminders: its group's heading, its name, whether it is on, and what it says
/// under its name where it is not working ("Not allowed…", the store not there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub heading: &'static str,
    pub name: &'static str,
    pub on: bool,
    pub said: Option<String>,
}

/// What the window says after a change, and whether Undo has something of the reminders' to take back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub words: String,
    pub undo: bool,
}

/// A field of the popover changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Title(String),
    /// The date, the time kept (a day's reminder stays a day's).
    Date(Date),
    /// The time, or none for a day's reminder (At a Time off).
    Time(Option<Time>),
    List(String),
    Notes(String),
    Url(String),
    Priority(Priority),
    Flagged(bool),
    Repeat(Repeat),
}

/// A new reminder: its title, when, and its list (none: the first list that takes new ones).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New {
    pub title: String,
    pub due: Due,
    pub list: Option<String>,
}

/// One of the popover's choices: its key, its words, and, for a list, its colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub key: String,
    pub words: String,
    pub colour: Option<String>,
}

/// The reminder's popover, as both platforms draw it: each field's label and value, the choices, and the buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pane {
    pub id: String,
    pub title: String,
    /// What the title's field shows while empty.
    pub placeholder: &'static str,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// `HH:MM`, none for a day's reminder.
    pub time: Option<String>,
    /// The time as the person's clock says it, beside the field.
    pub time_words: Option<String>,
    pub list: String,
    pub lists: Vec<Choice>,
    pub notes: String,
    pub url: String,
    pub priority: String,
    pub priorities: Vec<Choice>,
    pub flagged: bool,
    /// Whether the platform keeps a flag: the Flagged field is offered only then.
    pub flaggable: bool,
    pub repeat: String,
    pub repeats: Vec<Choice>,
    pub done: bool,
    /// "Show in Reminders", where the platform has an app for them.
    pub show_in: Option<String>,
    /// Its list takes no changes: the fields are shown, not edited.
    pub read_only: bool,
    /// The labels, in order: Title, Date, Time, At a Time, List, Notes, URL, Priority, Flagged, Repeat, Delete, and the
    /// ring's words.
    pub labels: Vec<String>,
    /// What a screen reader says for the popover.
    pub spoken: String,
}

enum Taking {
    /// Written over `before`: written back.
    Write { before: Reminder },
    /// Made: deleted.
    Remove { id: String },
    /// Deleted: made again (under a new id).
    Make { reminder: Reminder },
}

struct Undoable {
    what: &'static str,
    taking: Taking,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// This computer's reminders for the Calendar window, over the platform's [`Store`].
pub struct Reminders {
    store: Arc<dyn Store>,
    /// Cera's settings file, which keeps whether they show ([`Preferences::show_reminders`]); none keeps it in memory.
    settings: Option<PathBuf>,
    on_here: Mutex<bool>,
    /// The reminders last read, by id, for the acts on them.
    known: Mutex<HashMap<String, Reminder>>,
    lists: Mutex<Vec<List>>,
    undos: Mutex<UndoStack<Undoable>>,
    rang: watch::Sender<u64>,
    /// One change at a time.
    turn: tokio::sync::Mutex<()>,
}

impl Reminders {
    /// Over `store`, the setting kept in the settings file `settings`.
    pub fn new(store: Arc<dyn Store>, settings: Option<PathBuf>) -> Arc<Self> {
        let on_here = settings.as_deref().is_some_and(|path| Preferences::load(path).show_reminders);
        Arc::new(Self {
            store,
            settings,
            on_here: Mutex::new(on_here),
            known: Mutex::new(HashMap::new()),
            lists: Mutex::new(Vec::new()),
            undos: Mutex::new(UndoStack::default()),
            rang: watch::channel(0).0,
            turn: tokio::sync::Mutex::new(()),
        })
    }

    /// Whether the person turned them on (the system may still refuse).
    #[must_use]
    pub fn on(&self) -> bool {
        match &self.settings {
            Some(path) => Preferences::load(path).show_reminders,
            None => *locked(&self.on_here),
        }
    }

    /// Whether they show, as the window's own settings keep it where the core keeps none (GNOME's window process keeps
    /// the settings file itself): nothing asked, nothing rung.
    pub fn hold(&self, on: bool) {
        if self.settings.is_none() {
            *locked(&self.on_here) = on;
        }
    }

    /// Rings whenever what the windows show of them may have changed: a change made here, the setting, or the
    /// platform's store telling of a change made elsewhere ([`Reminders::changed`]).
    #[must_use]
    pub fn rings(&self) -> watch::Receiver<u64> {
        self.rang.subscribe()
    }

    /// The platform's store changed (Reminders, Evolution, a sync): the windows read again.
    pub fn changed(&self) {
        self.rang.send_modify(|count| *count += 1);
    }

    /// The sidebar's row.
    pub async fn row(&self) -> Row {
        let on = self.on();
        let said = if on {
            match self.store.access().await {
                Access::Allowed => None,
                Access::Denied => Some(self.store.refused().to_owned()),
                Access::NotAsked => None,
            }
        } else {
            None
        };
        Row { heading: self.store.place(), name: rules::ROW, on, said }
    }

    /// Turns them on or off (the sidebar's row, Go To's Show or Hide Reminders): on asks the system first where it has
    /// not been asked, and is kept on even where refused, so the row says why; the setting is this computer's.
    pub async fn turn(&self, on: bool) -> Result<(), String> {
        if on && self.store.access().await == Access::NotAsked {
            self.store.ask().await;
        }
        match &self.settings {
            Some(path) => {
                let before = Preferences::load(path);
                (Preferences { show_reminders: on, ..before }).save(path).map_err(|error| format!("Cera could not keep Show Reminders: {error}"))?;
            }
            None => *locked(&self.on_here) = on,
        }
        self.changed();
        Ok(())
    }

    /// The reminders that show among the days `first..=last` in `zone`, with their lists: none while off or refused,
    /// or where the store cannot be read (said in the log, never a window's error: the events still show).
    pub async fn read(&self, first: Date, last: Date, zone: &TimeZone) -> Vec<Shown> {
        if !self.on() || self.store.access().await != Access::Allowed {
            return Vec::new();
        }
        let (Ok(from), Ok(to)) = (first.to_zoned(zone.clone()), last.tomorrow().unwrap_or(last).to_zoned(zone.clone())) else { return Vec::new() };
        let lists = match self.store.lists().await {
            Ok(lists) => lists,
            Err(problem) => {
                tracing::warn!("the reminders' lists could not be read: {problem}");
                return Vec::new();
            }
        };
        let read = match self.store.reminders(&from, &to).await {
            Ok(read) => read,
            Err(problem) => {
                tracing::warn!("the reminders could not be read: {problem}");
                return Vec::new();
            }
        };
        let shown: Vec<Shown> = rules::shown(&read, first, last, zone)
            .into_iter()
            .map(|reminder| {
                let list = lists.iter().find(|list| list.id == reminder.list);
                Shown {
                    reminder: reminder.clone(),
                    list: list.map(|list| list.name.clone()).unwrap_or_default(),
                    colour: list.map(|list| list.colour.clone()).filter(|colour| !colour.is_empty()).unwrap_or_else(|| DEFAULT_COLOUR.to_owned()),
                    writable: list.is_none_or(|list| list.writable),
                }
            })
            .collect();
        {
            let mut known = locked(&self.known);
            for reminder in read {
                known.insert(reminder.id.clone(), reminder);
            }
        }
        *locked(&self.lists) = lists;
        shown
    }

    /// When the reminder `id` is due, as last read.
    #[must_use]
    pub fn due(&self, id: &str) -> Option<Due> {
        locked(&self.known).get(id).and_then(|reminder| reminder.due.clone())
    }

    fn known(&self, id: &str) -> Result<Reminder, String> {
        locked(&self.known).get(id).cloned().ok_or_else(|| GONE.to_owned())
    }

    fn writable(&self, list: &str) -> bool {
        locked(&self.lists).iter().find(|each| each.id == list).is_none_or(|each| each.writable)
    }

    fn said(&self, words: String) -> Said {
        Said { words, undo: locked(&self.undos).holds_any() }
    }

    async fn write(&self, after: Reminder, before: Reminder, what: &'static str) -> Result<(), String> {
        if !self.writable(&before.list) || !self.writable(&after.list) {
            return Err(READ_ONLY.to_owned());
        }
        self.store.write(&after, &before).await?;
        locked(&self.known).insert(after.id.clone(), after);
        locked(&self.undos).push(Undoable { what, taking: Taking::Write { before } });
        self.changed();
        Ok(())
    }

    /// The ring: completes the reminder `id` at once, or takes its completion back; a repeating one with a plain rule
    /// moves on to its next date instead, still to do, as Reminders moves it.
    pub async fn ring(&self, id: &str, zone: &TimeZone, clock: &(dyn Fn(Time) -> String + Sync)) -> Result<Said, String> {
        let _turn = self.turn.lock().await;
        let before = self.known(id)?;
        let next = (!before.done).then(|| before.due.as_ref().and_then(|due| rules::next_due(due, before.repeat))).flatten();
        let (after, words) = match next {
            Some(next) => {
                let words = rules::moved_on_said(&before.title, &next, zone, clock);
                (Reminder { due: Some(next), ..before.clone() }, words)
            }
            None => (Reminder { done: !before.done, ..before.clone() }, rules::ring_said(&before.title, !before.done)),
        };
        self.write(after, before, rules::UNDO_COMPLETE).await?;
        Ok(self.said(words))
    }

    /// The reminder `id` dropped (`rules::dropped`).
    pub async fn dropped(&self, id: &str, drop: &Drop, zone: &TimeZone, clock: &(dyn Fn(Time) -> String + Sync)) -> Result<Said, String> {
        let _turn = self.turn.lock().await;
        let before = self.known(id)?;
        let Some(due) = before.due.as_ref().and_then(|due| rules::dropped(due, drop, zone)) else { return Err(GONE.to_owned()) };
        if before.due.as_ref() == Some(&due) {
            return Ok(self.said(String::new()));
        }
        let words = rules::moved_said(&before.title, &due, zone, clock);
        self.write(Reminder { due: Some(due), ..before.clone() }, before, rules::UNDO_MOVE).await?;
        Ok(self.said(words))
    }

    /// A field of the popover changed: written at once, with Undo.
    pub async fn edit(&self, id: &str, edit: Edit, zone: &TimeZone) -> Result<Said, String> {
        let _turn = self.turn.lock().await;
        let before = self.known(id)?;
        let mut after = before.clone();
        match edit {
            Edit::Title(title) => after.title = title.trim().to_owned(),
            Edit::Date(date) => {
                after.due = Some(match &before.due {
                    Some(Due::Timed(at)) => Due::Timed(date.to_datetime(at.with_time_zone(zone.clone()).time()).to_zoned(zone.clone()).map_err(|error| error.to_string())?),
                    _ => Due::Day(date),
                });
            }
            Edit::Time(time) => {
                let date = before.due.as_ref().map_or_else(|| jiff::Zoned::now().with_time_zone(zone.clone()).date(), |due| due.date(zone));
                after.due = Some(match time {
                    Some(time) => Due::Timed(date.to_datetime(time).to_zoned(zone.clone()).map_err(|error| error.to_string())?),
                    None => Due::Day(date),
                });
            }
            Edit::List(list) => after.list = list,
            Edit::Notes(notes) => after.notes = notes,
            Edit::Url(url) => after.url = url.trim().to_owned(),
            Edit::Priority(priority) => after.priority = priority,
            Edit::Flagged(flagged) => after.flagged = flagged,
            Edit::Repeat(repeat) => after.repeat = repeat,
        }
        if after == before {
            return Ok(self.said(String::new()));
        }
        let words = rules::changed_said(&after.title);
        self.write(after, before, rules::UNDO_CHANGE).await?;
        Ok(self.said(words))
    }

    /// Makes a new reminder; gives its id and what is said.
    pub async fn make(&self, new: New, zone: &TimeZone, clock: &(dyn Fn(Time) -> String + Sync)) -> Result<(String, Said), String> {
        let _turn = self.turn.lock().await;
        let lists = if locked(&self.lists).is_empty() { self.store.lists().await? } else { locked(&self.lists).clone() };
        let list = match new.list {
            Some(list) if lists.iter().any(|each| each.id == list && each.writable) => list,
            _ => lists.iter().find(|each| each.writable).map(|each| each.id.clone()).ok_or_else(|| NO_LIST.to_owned())?,
        };
        let reminder = Reminder { list, title: rules::title_words(&new.title), due: Some(new.due.clone()), ..Reminder::default() };
        let id = self.store.make(&reminder).await?;
        locked(&self.known).insert(id.clone(), Reminder { id: id.clone(), ..reminder.clone() });
        locked(&self.undos).push(Undoable { what: rules::UNDO_ADD, taking: Taking::Remove { id: id.clone() } });
        self.changed();
        let words = rules::made_said(&reminder.title, &new.due, zone, clock);
        Ok((id, self.said(words)))
    }

    /// Deletes the reminder `id` (the popover's Delete), with Undo.
    pub async fn delete(&self, id: &str) -> Result<Said, String> {
        let _turn = self.turn.lock().await;
        let before = self.known(id)?;
        if !self.writable(&before.list) {
            return Err(READ_ONLY.to_owned());
        }
        self.store.remove(id).await?;
        locked(&self.known).remove(id);
        let words = rules::deleted_said(&before.title);
        locked(&self.undos).push(Undoable { what: rules::UNDO_DELETE, taking: Taking::Make { reminder: before } });
        self.changed();
        Ok(self.said(words))
    }

    /// When the last change Undo would take back of the reminders' was made, for the window to take back whichever of
    /// its events' and the reminders' changes came last.
    pub fn last_change(&self) -> Option<Instant> {
        locked(&self.undos).last_made()
    }

    /// Takes back the last change; none where there is none.
    pub async fn undo(&self) -> Option<Result<Said, String>> {
        let _turn = self.turn.lock().await;
        let Undoable { what, taking } = locked(&self.undos).pop()?;
        let done = match taking {
            Taking::Write { before } => {
                let now = locked(&self.known).get(&before.id).cloned();
                match now {
                    Some(now) => self.store.write(&before, &now).await.map(|()| {
                        locked(&self.known).insert(before.id.clone(), before);
                    }),
                    None => Err(GONE.to_owned()),
                }
            }
            Taking::Remove { id } => self.store.remove(&id).await.map(|()| {
                locked(&self.known).remove(&id);
            }),
            Taking::Make { reminder } => self.store.make(&reminder).await.map(|id| {
                locked(&self.known).insert(id.clone(), Reminder { id, ..reminder });
            }),
        };
        self.changed();
        Some(done.map(|()| self.said(crate::calendar_edits::undid(what))))
    }

    /// Show in Reminders.
    pub async fn show(&self, id: &str) -> Result<(), String> {
        self.store.show(id).await
    }

    /// The popover of the reminder `id`, from what was last read; none where it is not known.
    #[must_use]
    pub fn pane(&self, id: &str, now: &Zoned, clock: &dyn Fn(Time) -> String) -> Option<Pane> {
        let reminder = locked(&self.known).get(id).cloned()?;
        let lists = locked(&self.lists).clone();
        let mut pane = pane_of(&reminder, &lists, self.store.app().as_deref(), now, clock);
        pane.flaggable = self.store.flags();
        Some(pane)
    }
}

/// A list's colour where the store gives none: Reminders' blue.
pub const DEFAULT_COLOUR: &str = "#1a73e8";

/// The popover of `reminder` among `lists`, `app` the platform's app for "Show in …".
#[must_use]
pub fn pane_of(reminder: &Reminder, lists: &[List], app: Option<&str>, now: &Zoned, clock: &dyn Fn(Time) -> String) -> Pane {
    use rules::words;
    let zone = now.time_zone();
    let list = lists.iter().find(|list| list.id == reminder.list);
    let (date, time, time_words) = match &reminder.due {
        Some(Due::Timed(at)) => {
            let here = at.with_time_zone(zone.clone());
            (here.date(), Some(here.time().strftime("%H:%M").to_string()), Some(clock(here.time())))
        }
        Some(Due::Day(date)) => (*date, None, None),
        None => (now.date(), None, None),
    };
    let mut repeats: Vec<Choice> = Vec::new();
    if reminder.repeat == Repeat::Custom {
        repeats.push(Choice { key: Repeat::Custom.key().to_owned(), words: words::CUSTOM.to_owned(), colour: None });
    }
    repeats.extend(rules::REPEATS.iter().map(|(repeat, said)| Choice { key: repeat.key().to_owned(), words: (*said).to_owned(), colour: None }));
    Pane {
        id: reminder.id.clone(),
        title: reminder.title.clone(),
        placeholder: rules::UNTITLED,
        date: date.strftime("%Y-%m-%d").to_string(),
        time,
        time_words,
        list: reminder.list.clone(),
        lists: lists
            .iter()
            .filter(|each| each.writable || each.id == reminder.list)
            .map(|each| Choice { key: each.id.clone(), words: each.name.clone(), colour: Some(each.colour.clone()).filter(|colour| !colour.is_empty()) })
            .collect(),
        notes: reminder.notes.clone(),
        url: reminder.url.clone(),
        priority: reminder.priority.key().to_owned(),
        priorities: rules::PRIORITIES.iter().map(|(priority, said)| Choice { key: priority.key().to_owned(), words: (*said).to_owned(), colour: None }).collect(),
        flagged: reminder.flagged,
        flaggable: true,
        repeat: reminder.repeat.key().to_owned(),
        repeats,
        done: reminder.done,
        show_in: app.map(words::show_in),
        read_only: list.is_some_and(|list| !list.writable),
        labels: [
            words::TITLE,
            words::DATE,
            words::TIME,
            words::AT_A_TIME,
            words::LIST,
            words::NOTES,
            words::URL,
            words::PRIORITY,
            words::FLAGGED,
            words::REPEAT,
            words::DELETE,
            rules::ring_words(reminder.done),
        ]
        .iter()
        .map(|label| (*label).to_owned())
        .collect(),
        spoken: rules::spoken(reminder, list.map_or("", |list| list.name.as_str()), now, clock),
    }
}

/// A store with nothing in it and no system behind it, for a process with no reminders (the tests' apps).
pub struct NoStore;

#[async_trait::async_trait]
impl Store for NoStore {
    async fn access(&self) -> Access {
        Access::Denied
    }
    async fn ask(&self) -> Access {
        Access::Denied
    }
    async fn lists(&self) -> Result<Vec<List>, String> {
        Ok(Vec::new())
    }
    async fn reminders(&self, _: &Zoned, _: &Zoned) -> Result<Vec<Reminder>, String> {
        Ok(Vec::new())
    }
    async fn write(&self, _: &Reminder, _: &Reminder) -> Result<(), String> {
        Err(GONE.to_owned())
    }
    async fn make(&self, _: &Reminder) -> Result<String, String> {
        Err(NO_LIST.to_owned())
    }
    async fn remove(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    async fn show(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn app(&self) -> Option<String> {
        None
    }
    fn place(&self) -> &'static str {
        "On This Computer"
    }
    fn refused(&self) -> &'static str {
        "Not on this computer"
    }
}

/// A store of reminders in memory, for the tests (`tests/core/reminders.rs`) and a window's own tests: what is written
/// is kept, and every call counted.
#[derive(Default)]
pub struct MemoryStore {
    pub lists: Mutex<Vec<List>>,
    pub reminders: Mutex<Vec<Reminder>>,
    pub access: Mutex<Option<Access>>,
    pub asked: Mutex<u32>,
    pub shown: Mutex<Vec<String>>,
    made: Mutex<u32>,
}

impl MemoryStore {
    /// One list, "Reminders", blue and writable, holding `reminders`, access allowed.
    #[must_use]
    pub fn with(reminders: Vec<Reminder>) -> Arc<Self> {
        Arc::new(Self {
            lists: Mutex::new(vec![List { id: "list".into(), name: "Reminders".into(), colour: "#1a73e8".into(), writable: true }]),
            reminders: Mutex::new(reminders),
            access: Mutex::new(Some(Access::Allowed)),
            ..Self::default()
        })
    }

    /// The reminder `id` as the store holds it.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<Reminder> {
        locked(&self.reminders).iter().find(|each| each.id == id).cloned()
    }
}

#[async_trait::async_trait]
impl Store for MemoryStore {
    async fn access(&self) -> Access {
        locked(&self.access).unwrap_or(Access::NotAsked)
    }
    async fn ask(&self) -> Access {
        *locked(&self.asked) += 1;
        let mut access = locked(&self.access);
        let answer = access.unwrap_or(Access::Allowed);
        *access = Some(answer);
        answer
    }
    async fn lists(&self) -> Result<Vec<List>, String> {
        Ok(locked(&self.lists).clone())
    }
    async fn reminders(&self, _: &Zoned, _: &Zoned) -> Result<Vec<Reminder>, String> {
        Ok(locked(&self.reminders).iter().filter(|each| each.due.is_some()).cloned().collect())
    }
    async fn write(&self, reminder: &Reminder, _: &Reminder) -> Result<(), String> {
        let mut reminders = locked(&self.reminders);
        let Some(held) = reminders.iter_mut().find(|each| each.id == reminder.id) else { return Err(GONE.to_owned()) };
        *held = reminder.clone();
        Ok(())
    }
    async fn make(&self, reminder: &Reminder) -> Result<String, String> {
        let mut made = locked(&self.made);
        *made += 1;
        let id = format!("made-{made}");
        locked(&self.reminders).push(Reminder { id: id.clone(), ..reminder.clone() });
        Ok(id)
    }
    async fn remove(&self, id: &str) -> Result<(), String> {
        locked(&self.reminders).retain(|each| each.id != id);
        Ok(())
    }
    async fn show(&self, id: &str) -> Result<(), String> {
        locked(&self.shown).push(id.to_owned());
        Ok(())
    }
    fn app(&self) -> Option<String> {
        Some("Reminders".to_owned())
    }
    fn place(&self) -> &'static str {
        "On My Mac"
    }
    fn refused(&self) -> &'static str {
        MAC_REFUSED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: i8, hour: i8) -> Zoned {
        jiff::civil::date(2027, 1, day).at(hour, 0, 0, 0).to_zoned(TimeZone::UTC).expect("a time")
    }

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn one(id: &str, due: Due) -> Reminder {
        Reminder { id: id.into(), list: "list".into(), title: id.into(), due: Some(due), ..Reminder::default() }
    }

    fn day(day: i8) -> Date {
        jiff::civil::date(2027, 1, day)
    }

    #[tokio::test]
    async fn off_until_turned_on_then_asked_once_and_shown() {
        let store = MemoryStore::with(vec![one("a", Due::Timed(at(2, 9)))]);
        *locked(&store.access) = None;
        let reminders = Reminders::new(store.clone(), None);
        assert!(reminders.read(day(2), day(2), &TimeZone::UTC).await.is_empty(), "off until the person turns it on");
        assert_eq!(*locked(&store.asked), 0, "never asked by a read");
        reminders.turn(true).await.expect("turned on");
        assert_eq!(*locked(&store.asked), 1);
        let shown = reminders.read(day(2), day(2), &TimeZone::UTC).await;
        assert_eq!(shown.len(), 1);
        assert_eq!((shown[0].list.as_str(), shown[0].colour.as_str()), ("Reminders", "#1a73e8"));
        reminders.turn(true).await.expect("on again");
        assert_eq!(*locked(&store.asked), 1, "asked the first time only");
    }

    #[tokio::test]
    async fn refused_the_row_says_why_and_nothing_shows() {
        let store = MemoryStore::with(vec![one("a", Due::Timed(at(2, 9)))]);
        *locked(&store.access) = Some(Access::Denied);
        let reminders = Reminders::new(store, None);
        reminders.turn(true).await.expect("kept on");
        let row = reminders.row().await;
        assert_eq!((row.heading, row.name, row.on, row.said.as_deref()), ("On My Mac", "Scheduled Reminders", true, Some(MAC_REFUSED)));
        assert!(reminders.read(day(2), day(2), &TimeZone::UTC).await.is_empty());
    }

    #[tokio::test]
    async fn the_ring_completes_with_undo_and_a_repeating_one_moves_on() {
        let store = MemoryStore::with(vec![one("a", Due::Timed(at(2, 9))), Reminder { repeat: Repeat::Daily, ..one("plants", Due::Day(day(2))) }]);
        let reminders = Reminders::new(store.clone(), None);
        reminders.turn(true).await.expect("on");
        reminders.read(day(2), day(2), &TimeZone::UTC).await;
        let said = reminders.ring("a", &TimeZone::UTC, &clock).await.expect("completed");
        assert_eq!(said, Said { words: "Completed “a”".into(), undo: true });
        assert!(store.get("a").expect("kept").done);
        let said = reminders.ring("plants", &TimeZone::UTC, &clock).await.expect("moved on");
        assert_eq!(said.words, "Completed “plants”, next Sunday 3 January");
        let plants = store.get("plants").expect("kept");
        assert_eq!((plants.done, plants.due), (false, Some(Due::Day(day(3)))), "still to do, on its next day");
        assert_eq!(reminders.undo().await, Some(Ok(Said { words: "Undid Complete".into(), undo: true })));
        assert_eq!(store.get("plants").expect("kept").due, Some(Due::Day(day(2))));
        reminders.undo().await.expect("one more").expect("undone");
        assert!(!store.get("a").expect("kept").done);
        assert_eq!(reminders.undo().await, None, "nothing more");
    }

    #[tokio::test]
    async fn a_drop_an_edit_a_new_one_and_delete_each_undone() {
        let store = MemoryStore::with(vec![one("a", Due::Timed(at(2, 9)))]);
        let reminders = Reminders::new(store.clone(), None);
        reminders.turn(true).await.expect("on");
        reminders.read(day(2), day(2), &TimeZone::UTC).await;
        let said = reminders.dropped("a", &Drop::Day(day(4)), &TimeZone::UTC, &clock).await.expect("moved");
        assert_eq!(said.words, "Moved “a”, Monday 4 January");
        reminders.edit("a", Edit::Time(Some(Time::constant(15, 30, 0, 0))), &TimeZone::UTC).await.expect("a time again");
        assert_eq!(store.get("a").expect("kept").due, Some(Due::Timed(jiff::civil::date(2027, 1, 4).at(15, 30, 0, 0).to_zoned(TimeZone::UTC).expect("a time"))));
        reminders.edit("a", Edit::Priority(Priority::High), &TimeZone::UTC).await.expect("a priority");
        let (id, said) = reminders.make(New { title: "Call".into(), due: Due::Day(day(5)), list: None }, &TimeZone::UTC, &clock).await.expect("made");
        assert_eq!(said.words, "Added reminder “Call”, Tuesday 5 January");
        assert_eq!(store.get(&id).expect("made").list, "list", "into the first list that takes new ones");
        reminders.delete(&id).await.expect("deleted");
        assert!(store.get(&id).is_none());
        reminders.undo().await.expect("delete undone").expect("made again");
        assert_eq!(locked(&store.reminders).len(), 2);
        let pane = reminders.pane("a", &at(2, 12), &clock).expect("known");
        assert_eq!((pane.priority.as_str(), pane.time.as_deref(), pane.show_in.as_deref()), ("high", Some("15:30"), Some("Show in Reminders")));
        assert_eq!(pane.repeats.first().map(|choice| choice.key.as_str()), Some("never"), "no Custom where the rule is plain");
    }

    #[tokio::test]
    async fn a_reminder_gone_meanwhile_is_said_so() {
        let store = MemoryStore::with(vec![one("a", Due::Timed(at(2, 9)))]);
        let reminders = Reminders::new(store, None);
        assert_eq!(reminders.ring("a", &TimeZone::UTC, &clock).await, Err(GONE.to_owned()), "not read, not known");
    }
}
