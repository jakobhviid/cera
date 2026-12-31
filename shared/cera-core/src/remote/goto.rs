//! **Go To served to the Mac's apps** (docs/design/mac-process-model.md, 4; DESIGN.md, "What Go To is for, and its
//! rules", "One list, everywhere"): each app's card sends the text typed and the window it is over, and the core
//! answers with the rows, ranked and learned as GNOME's are (`goto::order`, `goto::learned`), so Cera Mail's, Cera
//! Calendar's and Cera Contacts' lists are one list, and the same as GNOME's. What is learned is kept by the core
//! once (`goto.json` in its data folder), so a pick in one app is known in the others.
//!
//! **The test** every list must pass: from what is on the screen, can the person tell exactly what Enter will do,
//! without remembering anything done earlier in the list? So a row is offered only where the Mac can do it now
//! (`mac_menus::go_to_serves`), and a person or an event only where its level holds a row.
//!
//! **What is searched is read from the store alone,** never from Proton: opening, typing, a level and Enter ask Proton
//! nothing (`tests/core/guard.rs`, `GO_TO_ON_THE_MAC`). Everyone known and the events are read as Go To opens the first
//! time, then kept for every app and read again in the background at most once a minute, so the next opening finds
//! what a read brings (rule 7). One Go To per connection, its asks answered in the order they came.

use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::messages::{Ask, CalendarFacts, ContactsFacts, FromCore, GoTo, GoToAnswer, GoToLevel, GoToRow, GoToThen, PersonCardShown, Route};
use cera_wire::views::PlaceRow;
use tokio::sync::mpsc;

use super::{Inner, Served};
use crate::calendar::found::{self, Kept, Paced};
use crate::calendar::shown::{FILE as SHOWN_FILE, Shown as ShownCalendars};
use crate::commands::Platform;
use crate::goto::learned::{GO_TO, Learned};
use crate::goto::order::{List, Order, Shown};
use crate::goto::{Row, RowKind, event_row, place_row};
use crate::one_list::people::{self, Known, People, Shared};
use crate::one_list::{self, EventFacts, Here, Parts, PersonFacts};

/// What every app's Go To reads, kept for the whole core process: everyone known, read again as Go To opens, and the
/// events found, read again at most once a minute (`calendar::found`), as GNOME reads them.
#[derive(Default)]
pub(super) struct Caches {
    people: Mutex<Option<Arc<People>>>,
    events: Mutex<Option<Arc<Kept<Event>>>>,
    events_read: Paced,
}

/// An event as Go To shows it on the Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Event {
    title: String,
    when: String,
    calendar: String,
    link: Option<String>,
    user_id: String,
    /// The organiser, shown only for an event the person was invited to (else it is the person), and the attendees,
    /// as `(name, address)`.
    organiser: Option<(String, String)>,
    attendees: Vec<(String, String)>,
    /// The account's own address, left out of the people.
    own: Vec<String>,
}

impl Event {
    fn people(&self) -> Vec<Row> {
        let organiser = self.organiser.as_ref().map(|(name, address)| (name.as_str(), address.as_str()));
        let attendees: Vec<(&str, &str)> = self.attendees.iter().map(|(name, address)| (name.as_str(), address.as_str())).collect();
        one_list::event_people(organiser, &attendees, &self.own)
    }

    fn is_on(&self, address: &str) -> bool {
        let address = address.trim();
        self.organiser.iter().chain(&self.attendees).any(|(_, email)| email.eq_ignore_ascii_case(address))
    }

    /// What its actions are decided over. Only Join Meeting is done on the Mac now (`mac_menus::go_to_serves`), so
    /// the rest of the facts wait for the Calendar's window.
    fn facts(&self) -> EventFacts {
        EventFacts { link: self.link.is_some(), ..EventFacts::default() }
    }

    fn level(&self) -> List {
        let mut level = one_list::event_level(&self.title, &self.when, &self.calendar, self.facts(), self.people());
        level.rows.retain(|row| crate::mac_menus::go_to_serves(&row.id));
        level
    }
}

/// What a level is about, for what Enter on its rows does.
#[derive(Clone)]
enum About {
    Top,
    Person(Known),
    Event(String),
    EventsWith,
    /// Add to Existing Contact… for the address held: the contacts it may be added to.
    Existing(String),
    /// Go To's date mode over the Calendar window.
    Dates,
    /// The time zone picker for the event open, for its start's zone or its end's (`start`, `end`).
    Zone(String),
    /// Snooze's level over the conversations selected: the core's level (`snoozing::Level`), and each account's rows.
    Snooze(Arc<Snoozing>),
}

/// Snooze's level as the Mac's Mail list opened it.
pub(super) struct Snoozing {
    level: crate::snoozing::Level,
    groups: Vec<crate::triage::Group>,
    /// The rows last shown, for their text: read again only when the text changes, never by the clock, so Enter does
    /// the moment the row showed (a "2 hours" row does not move a minute under the highlight).
    shown: Mutex<Option<ShownFor>>,
}

/// A text, the rows it showed and the dim line shown when none did.
type ShownFor = (String, Vec<Shown>, Option<String>);

struct Level {
    list: List,
    order: Order,
    about: About,
    /// What was typed in it when the next level opened over it.
    typed: String,
    /// The rows it reads from the text typed (rule 8): the Calendar window's.
    reads: Reads,
    /// A person's level: their card at its top.
    card: Option<PersonCardShown>,
    /// The person popover's level: its rows in the core's one order, as GNOME's popover lists them, and nothing picked
    /// in it learned (it has no field to type in).
    fixed: bool,
}

/// Which rows a level reads from the text typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reads {
    Nothing,
    /// The Calendar window's top level: the date row and Search Events for “…”.
    CalendarTop,
    /// Go To's date mode: a row for each reading of the text as a day.
    Dates,
}

impl Level {
    fn new(list: List, about: About) -> Self {
        Level { order: Order::new(&list.rows), list, about, typed: String::new(), reads: Reads::Nothing, card: None, fixed: false }
    }

    fn reading(mut self, reads: Reads) -> Self {
        self.reads = reads;
        self
    }
}

/// One connection's Go To: its levels, the top one last.
struct Session {
    inner: Arc<Inner>,
    here: Here,
    levels: Vec<Level>,
    learned: Arc<Learned>,
    /// What the Contacts window showed when Go To opened over it, for its commands.
    contacts: Option<ContactsFacts>,
    /// What the Calendar window showed when Go To opened over it, and how the text reads as a date there.
    calendar: Option<(CalendarFacts, super::calendar::Dates)>,
    /// Proton's answers to what the last Enter did (a snooze), heard once the answer is sent.
    pending: Vec<(Arc<crate::core::OpenAccount>, crate::actions::Pending)>,
}

/// Serves the Go To asks of one connection of `app`, in the order they come, until the connection closes.
pub(super) async fn session(inner: Arc<Inner>, app: App, mut asked: mpsc::UnboundedReceiver<(Ask, GoTo)>, out: mpsc::Sender<Frame>) {
    let learned = Learned::of(inner.serving.data.as_deref(), GO_TO);
    let mut session =
        Session { inner, here: here_of(app, None), levels: Vec::new(), learned, contacts: None, calendar: None, pending: Vec::new() };
    while let Some((ask, go)) = asked.recv().await {
        let answer = session.answer(go).await;
        let Ok(frame) = Frame::of(&FromCore::GoTo { ask, answer }) else { continue };
        if out.send(frame).await.is_err() {
            return;
        }
        let pending = std::mem::take(&mut session.pending);
        if !pending.is_empty() {
            drop(tokio::spawn(heard(ask, pending, out.clone())));
        }
    }
}

/// Proton's answers to a change Enter made, as a command's are heard (`connection::command_run`): a refusal said in a
/// [`FromCore::Failed`] for the ask.
async fn heard(ask: Ask, pending: Vec<(Arc<crate::core::OpenAccount>, crate::actions::Pending)>, out: mpsc::Sender<Frame>) {
    for (account, pending) in pending {
        match pending.done(crate::triage::WAIT).await {
            Ok(()) | Err(crate::mail::MailError::Timeout(_)) => {}
            Err(error) => {
                account.note(&error);
                let words = crate::triage::refused_words(&error.to_string());
                if let Ok(frame) = Frame::of(&FromCore::Failed { ask, words }) {
                    let _ = out.send(frame).await;
                }
                return;
            }
        }
    }
}

/// The window Go To is over: the one `here` names, else the app's own.
fn here_of(app: App, here: Option<&str>) -> Here {
    match (here, app) {
        (Some("calendar"), _) | (None, App::Calendar) => Here::Calendar,
        (Some("contacts"), _) | (None, App::Contacts) => Here::Contacts,
        _ => Here::Mail,
    }
}

impl Session {
    async fn answer(&mut self, go: GoTo) -> GoToAnswer {
        match go {
            GoTo::Open { here, text } => {
                self.here = here_of(App::Mail, Some(&here));
                self.contacts = None;
                self.calendar = None;
                let top = self.top().await;
                self.levels = vec![Level::new(top, About::Top)];
                self.listed(&text)
            }
            GoTo::OpenContacts { text, facts } => {
                self.here = Here::Contacts;
                self.contacts = Some(facts);
                self.calendar = None;
                let top = self.top().await;
                self.levels = vec![Level::new(top, About::Top)];
                self.listed(&text)
            }
            GoTo::OpenCalendar { text, facts, dates } => {
                self.here = Here::Calendar;
                self.contacts = None;
                let (calendars, commands, reading) = super::calendar::go_to(&self.inner, &facts).await;
                let in_view = facts.selected.as_deref().map(|key| self.event_in_view(key)).unwrap_or_default();
                self.calendar = Some((facts, reading));
                self.levels = vec![if dates { date_level() } else { Level::new(self.top_with(calendars, commands, in_view).await, About::Top).reading(Reads::CalendarTop) }];
                self.listed(&text)
            }
            GoTo::OpenZones { text, purpose, current } => {
                self.here = Here::Calendar;
                self.contacts = None;
                self.calendar = None;
                self.levels = vec![Level::new(zone_level(&self.inner, &purpose, current.as_deref()), About::Zone(purpose))];
                self.listed(&text)
            }
            GoTo::OpenSnooze { rows, text, day_first } => {
                self.here = Here::Mail;
                self.contacts = None;
                self.calendar = None;
                match self.snoozing(&rows, day_first).await {
                    Ok(snoozing) => {
                        let list = snoozing.level.list.clone();
                        self.levels = vec![Level::new(list, About::Snooze(Arc::new(snoozing)))];
                        self.listed(&text)
                    }
                    Err(words) => GoToAnswer::Refused { words },
                }
            }
            GoTo::OpenPerson { here, name, address, account, event } => {
                let account = account.or_else(|| {
                    let key = event?;
                    Some(self.inner.calendars.found(crate::calendar_window::item_key(&key))?.open.user_id.clone())
                });
                self.here = here_of(App::Mail, Some(&here));
                self.contacts = None;
                self.calendar = None;
                let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
                let open: Vec<&Served> = served.iter().filter(|served| served.open.is_some()).collect();
                self.read(&open).await;
                let mut known = self.people().person(&name, &address, account.as_deref());
                // The account it was met in: where New Message writes from and Add to Contacts… makes the card; named
                // by none, the account whose mail or card holds the address, as Go To's own row for them has it.
                if account.is_some() {
                    known.user_id.clone_from(&account);
                } else if known.user_id.is_none() {
                    let people = self.people();
                    let found = people.all().iter().find(|one| one.address.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(address.trim())));
                    known.user_id = found.and_then(|one| one.user_id.clone());
                }
                let list = person_level(&self.people(), &known, |address| self.events_with(address).len());
                let mut level = Level::new(list, About::Person(known));
                level.card = Some(self.person_card(&name, &address, account.as_deref()).await);
                level.fixed = true;
                self.levels = vec![level];
                self.listed("")
            }
            GoTo::Type { text } => self.listed(&text),
            GoTo::Enter { text, shown_for, at } => self.enter(&text, &shown_for, at).await,
            GoTo::Back => {
                self.levels.pop();
                match self.levels.last() {
                    Some(level) => {
                        let typed = level.typed.clone();
                        self.listed(&typed)
                    }
                    None => GoToAnswer::Closed,
                }
            }
            GoTo::Close => {
                self.levels.clear();
                GoToAnswer::Closed
            }
        }
    }

    fn shown(&self, text: &str) -> Vec<Shown> {
        self.shown_with_line(text).0
    }

    /// The rows for `text`, and for a level whose field takes a time, the dim line where the text gave none.
    fn shown_with_line(&self, text: &str) -> (Vec<Shown>, Option<String>) {
        let Some(level) = self.levels.last() else { return (Vec::new(), None) };
        if let About::Snooze(snoozing) = &level.about {
            let mut kept = snoozing.shown.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((shown_for, rows, line)) = kept.as_ref()
                && shown_for == text
            {
                return (rows.clone(), line.clone());
            }
            let clock = self.inner.serving.clock.clone();
            let now = jiff::Zoned::now();
            let (rows, line) = snoozing.level.shown(&self.learned, text, &now, &time_words(&clock, &now));
            *kept = Some((text.to_owned(), rows.clone(), line.clone()));
            return (rows, line);
        }
        if level.fixed {
            return (level.list.rows.iter().cloned().map(Shown::of).collect(), None);
        }
        let dates = self.calendar.as_ref().map(|(_, dates)| dates);
        // Go To's date mode: every reading of the text as a day, and the dim line where there is none.
        if let (Reads::Dates, Some(dates)) = (level.reads, dates) {
            let (rows, line) = dates.mode(text);
            return (rows.into_iter().map(Shown::of).collect(), line);
        }
        let reads = |typed: &str| match (level.reads, dates) {
            (Reads::CalendarTop, Some(dates)) => dates.typed(typed),
            _ => Vec::new(),
        };
        let mut of = level.list.of(&self.learned);
        if level.reads != Reads::Nothing {
            of.reads = Some(&reads);
        }
        (level.order.rows(of, text), None)
    }

    fn listed(&self, text: &str) -> GoToAnswer {
        let Some(level) = self.levels.last() else { return GoToAnswer::Refused { words: "Go To is not open.".to_owned() } };
        let depth = u32::try_from(self.levels.len().saturating_sub(1)).unwrap_or(u32::MAX);
        let head = GoToLevel { title: level.list.title.clone(), placeholder: level.list.placeholder.clone(), header: level.list.header.clone(), depth, card: level.card.clone().map(Box::new) };
        let (rows, line) = self.shown_with_line(text);
        GoToAnswer::Listed { level: head, text: text.to_owned(), rows: rows.iter().map(wire_row).collect(), line }
    }

    /// Snooze's level over the Mail list's rows `keys`: each account's plan and week from the SDK's store (no
    /// request), Custom… left out (the Mac has no window for it yet: a row only where the Mac can do it now).
    async fn snoozing(&self, keys: &[String], day_first: bool) -> Result<Snoozing, String> {
        use crate::triage::Group;
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        let mut groups: Vec<Group> = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        for key in keys {
            let Some((user, place, conversation, id)) = super::mailbox::read_key(key) else { return Err("Cera does not know that row.".to_owned()) };
            if !conversation {
                return Err("Only conversations can be snoozed.".to_owned());
            }
            let Some(served) = served.iter().find(|served| served.account.user_id == user) else { return Err("Cera has no such account.".to_owned()) };
            let Some(open) = served.open.clone() else { return Err(crate::tray::sign_in_words(&served.label)) };
            match groups.iter_mut().find(|group| Arc::ptr_eq(&group.account, &open) && group.place == place) {
                Some(group) => group.ids.push(id),
                None => {
                    labels.push(served.label.clone());
                    groups.push(Group { account: open, place, threads: true, ids: vec![id] });
                }
            }
        }
        if groups.is_empty() {
            return Err("Nothing is selected.".to_owned());
        }
        let mut plans = Vec::new();
        for (group, label) in groups.iter().zip(&labels) {
            let plan = group.account.snooze_plan().await.map_err(|error| error.to_string())?;
            if !plans.iter().any(|(known, _): &(String, crate::snoozing::Plan)| known == label) {
                plans.push((label.clone(), plan));
            }
        }
        let (choices, custom) = crate::snoozing::choices_for(&plans).ok_or_else(|| "Snooze is not open to these conversations.".to_owned())?;
        let now = jiff::Zoned::now();
        let clock = self.inner.serving.clock.clone();
        let writing = crate::times::Writing {
            twelve_hour: twelve_hour(&clock, &now),
            day_first,
            week_start: plans.first().and_then(|(_, plan)| plan.week_start).unwrap_or(jiff::civil::Weekday::Monday),
        };
        let level = crate::snoozing::Level::new(choices, custom, writing, &now, &time_words(&clock, &now)).without_custom();
        Ok(Snoozing { level, groups, shown: Mutex::new(None) })
    }

    /// Enter on a row of Snooze's level: the snooze until the row's moment, one request per account, its Undo kept for
    /// ⌘Z; a row whose time passed while the level was open does nothing, and says so.
    fn snooze(&mut self, snoozing: &Snoozing, row: &Row) -> Picked {
        use crate::snoozing::Pick;
        let now = jiff::Zoned::now();
        match snoozing.level.picked(&row.id, &now) {
            Some(Pick::Until(until)) => Picked::Snooze(until),
            Some(Pick::Passed) => Picked::Said("That time has passed: nothing was snoozed.".to_owned()),
            Some(Pick::Custom) | None => Picked::Gone,
        }
    }

    async fn enter(&mut self, text: &str, shown_for: &str, at: u32) -> GoToAnswer {
        // Rule 7: the rows of the text in the field, never of the text before it.
        let rows = self.shown(text);
        let at = if text == shown_for { usize::try_from(at).unwrap_or(usize::MAX) } else { 0 };
        let Some(shown) = rows.get(at) else { return self.listed(text) };
        let row = shown.row.clone();
        if row.is_held() {
            return self.listed(text);
        }
        let snoozing = match self.levels.last().map(|level| &level.about) {
            Some(About::Snooze(snoozing)) => Some(Arc::clone(snoozing)),
            _ => None,
        };
        // A typed time's row is never learned: its moment is never the same twice; nor is a pick in a popover.
        let fixed = self.levels.last().is_some_and(|level| level.fixed);
        if !fixed
            && (snoozing.is_none() || crate::snoozing::Level::learns(&row.id))
            && let Err(error) = self.learned.learn(&row.id, text)
        {
            tracing::warn!(%error, "Go To could not keep what it learned");
        }
        let Some(level) = self.levels.last_mut() else { return GoToAnswer::Closed };
        level.typed = text.to_owned();
        let about = level.about.clone();
        // The Calendar window's calendars are shown and hidden by the core, which keeps which show.
        if self.here == Here::Calendar && self.calendar.is_some() {
            for name in ["calendar-show", "calendar-hide", "calendar-only"] {
                if let Some(key) = row.id.strip_prefix(&format!("{name}:")) {
                    let command = cera_wire::messages::Command { name: name.to_owned(), rows: vec![key.to_owned()], ..cera_wire::messages::Command::default() };
                    self.levels.clear();
                    return match super::calendar::command(&self.inner, &command).await {
                        cera_wire::messages::Outcome::Refused { words } => GoToAnswer::Refused { words },
                        _ => GoToAnswer::Done { then: None },
                    };
                }
            }
        }
        let picked = match &snoozing {
            Some(snoozing) => self.snooze(snoozing, &row),
            None => self.picked(&about, &row),
        };
        match picked {
            Picked::Snooze(until) => {
                let Some(snoozing) = snoozing else { return GoToAnswer::Closed };
                self.levels.clear();
                match self.snooze_until(&snoozing.groups, until).await {
                    Ok(said) => GoToAnswer::Done { then: Some(GoToThen::Act { act: "said".to_owned(), value: String::new(), said: Some(said) }) },
                    Err(words) => GoToAnswer::Refused { words },
                }
            }
            Picked::Said(words) => GoToAnswer::Refused { words },
            Picked::Level(level) => {
                let (list, about) = *level;
                let reads = if matches!(about, About::Dates) { Reads::Dates } else { Reads::Nothing };
                // A person's level has their card at its top, read from the stores as it opens.
                let card = match &about {
                    About::Person(known) => match &known.address {
                        Some(address) => Some(self.person_card(&known.name, address, known.user_id.as_deref()).await),
                        None => None,
                    },
                    _ => None,
                };
                let mut level = Level::new(list, about).reading(reads);
                level.card = card;
                self.levels.push(level);
                self.listed("")
            }
            Picked::Done(then) => {
                self.levels.clear();
                GoToAnswer::Done { then }
            }
            Picked::Gone => GoToAnswer::Refused { words: "That is no longer here.".to_owned() },
        }
    }

    /// Snoozes each account's conversations until `until` (Unix seconds): one `PUT mail/v4/conversations/snooze` per
    /// account however many, its Undo (Unsnooze) kept for ⌘Z; the toast's words, or why it was not done.
    async fn snooze_until(&mut self, groups: &[crate::triage::Group], until: u64) -> Result<String, String> {
        let mut undo = Vec::new();
        let mut count = 0;
        for group in groups {
            let done = group.account.snooze(group.place, &group.ids, until).await.map_err(|error| format!("Could not snooze the mail: {error}"))?;
            self.pending.push((Arc::clone(&group.account), done));
            undo.push((Arc::clone(&group.account), crate::triage::again::What::Unsnooze { ids: group.ids.clone() }));
            count += group.ids.len();
        }
        if !undo.is_empty() {
            self.inner.undos.lock().unwrap_or_else(PoisonError::into_inner).push(crate::triage::Undo::Again(crate::triage::again::Again::of(undo)));
        }
        let clock = self.inner.serving.clock.clone();
        let now = jiff::Zoned::now();
        let at = jiff::Timestamp::from_second(i64::try_from(until).unwrap_or(0)).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(now.time_zone().clone());
        Ok(format!("{} snoozed until {}", crate::triage::counted(count, true, false), crate::times::date_line(&at, &now, false, &time_words(&clock, &now))))
    }

    /// What Enter on `row` of a level about `about` does.
    fn picked(&self, about: &About, row: &Row) -> Picked {
        let show = |app: App, route: Route| Picked::Done(Some(GoToThen::Show { app, route }));
        match about {
            About::Person(known) => {
                let address = known.address.clone().unwrap_or_default();
                return match row.id.as_str() {
                    "act:copy-address" => {
                        Picked::Done(Some(GoToThen::Act { act: "copy".to_owned(), value: address, said: Some("Address copied".to_owned()) }))
                    }
                    "act:events-with" => Picked::Level(Box::new((people::events_with_level(&known.name, &address, self.events_with(&address)), About::EventsWith))),
                    "act:add-existing-contact" => {
                        let entries = self.people().contact_entries_in(self.save_in().as_deref());
                        Picked::Level(Box::new((people::existing_contact_level(&known.name, &address, &entries), About::Existing(address))))
                    }
                    "act:show-contact" | "act:edit-contact" => match &known.card {
                        Some(card) => show(App::Contacts, Route::ShowContact { card: card.clone(), edit: row.id == "act:edit-contact" }),
                        None => Picked::Gone,
                    },
                    "act:add-contact" => show(App::Contacts, Route::AddToContacts { name: people::new_card_name(&known.name).to_owned(), address, account: known.user_id.clone() }),
                    "act:new-message" => match &known.user_id {
                        Some(account) => show(App::Mail, Route::NewMessageTo { account: account.clone(), to: vec![address], subject: String::new() }),
                        None => Picked::Gone,
                    },
                    "act:new-event-with" => show(App::Calendar, Route::NewEventWith { name: known.name.clone(), address, account: known.user_id.clone() }),
                    _ => Picked::Gone,
                };
            }
            About::Event(key) => {
                if row.id == "act:join" {
                    let link = self.event(key).and_then(|event| event.link);
                    return link.map_or(Picked::Gone, |link| Picked::Done(Some(GoToThen::Act { act: "open-link".to_owned(), value: link, said: None })));
                }
                if let Some(address) = one_list::person_address(&row.id) {
                    let user_id = self.event(key).map(|event| event.user_id);
                    let known = self.people().person(&row.title, address, user_id.as_deref());
                    return self.person(known);
                }
                return Picked::Gone;
            }
            About::Zone(purpose) => {
                return match crate::zone_picker::zone_of_row(&row.id) {
                    Some(zone) => Picked::Done(Some(GoToThen::Act { act: "zone".to_owned(), value: format!("{purpose} {zone}"), said: None })),
                    None => Picked::Gone,
                };
            }
            About::Dates => {
                return match crate::calendar_commands::date_of_row(&row.id) {
                    Some((date, view)) => Picked::Done(Some(GoToThen::Act {
                        act: "show-date".to_owned(),
                        value: if view.is_some() { format!("{date} week") } else { date.to_string() },
                        said: None,
                    })),
                    None => Picked::Gone,
                };
            }
            About::Existing(address) => {
                return match one_list::existing_contact_key(&row.id) {
                    Some(card) => show(App::Contacts, Route::AddAddressTo { card: card.to_owned(), address: address.clone() }),
                    None => Picked::Gone,
                };
            }
            About::Top | About::EventsWith | About::Snooze(_) => {}
        }
        if let Some(key) = row.id.strip_prefix("place:") {
            return show(App::Mail, Route::ShowPlace { key: key.to_owned() });
        }
        // The Calendar window's: a day shown, Search Events with the text, Go to Date's mode, its own commands.
        if self.here == Here::Calendar && self.calendar.is_some() {
            let act = |act: &str, value: String| Picked::Done(Some(GoToThen::Act { act: act.to_owned(), value, said: None }));
            let act_on = act;
            if let Some((date, view)) = crate::calendar_commands::date_of_row(&row.id) {
                return act("show-date", if view.is_some() { format!("{date} week") } else { date.to_string() });
            }
            if let Some(key) = row.id.strip_prefix("calendar-settings:") {
                return act("calendar-settings", key.to_owned());
            }
            if row.id == "search-events:" {
                return act("search-events", self.levels.last().map(|level| level.typed.clone()).unwrap_or_default());
            }
            // An action of the event in view: the app does it on the event selected, as its menu does.
            if let Some(act) = row.id.strip_prefix("act:").filter(|act| crate::mac_menus::CALENDAR_EVENT_ACTS.contains(act)) {
                return act_on("event", act.to_owned());
            }
            if row.id == "cmd:go-to-date" {
                let level = date_level();
                return Picked::Level(Box::new((level.list, About::Dates)));
            }
            if crate::mac_menus::calendar_go_to_serves(&row.id) && row.id.starts_with("cmd:") {
                return act("command", row.id.strip_prefix("cmd:").unwrap_or_default().to_owned());
            }
        }
        // One of the Contacts window's own commands: the app does it, as its menu does.
        if self.here == Here::Contacts && crate::mac_menus::contacts_go_to_serves(&row.id) {
            let name = row.id.strip_prefix("cmd:").unwrap_or_default();
            return Picked::Done(Some(GoToThen::Act { act: "command".to_owned(), value: name.to_owned(), said: None }));
        }
        match people::shared(self.here, &row.id) {
            Shared::Person => self.people().known_of(row).map_or(Picked::Gone, |known| self.person(known)),
            Shared::Event(key) => match self.event(key) {
                Some(event) => Picked::Level(Box::new((event.level(), About::Event(key.to_owned())))),
                None => Picked::Gone,
            },
            Shared::App("mail") => show(App::Mail, Route::Present),
            Shared::App("calendar") => show(App::Calendar, Route::Present),
            Shared::App("contacts") => show(App::Contacts, Route::Present),
            Shared::App("preferences") => Picked::Done(Some(GoToThen::Act { act: "settings".to_owned(), value: String::new(), said: None })),
            Shared::Setting => Picked::Done(Some(GoToThen::Act { act: "settings".to_owned(), value: row.id.clone(), said: None })),
            Shared::App(_) | Shared::Search | Shared::Place(_) | Shared::Calendar | Shared::Not => Picked::Gone,
        }
    }

    /// The person card of `address`, met as `name` in the account `user_id`: what the open accounts' stores say, the
    /// cards' names and the contact's photo (`person_card::read_across`, `person_card::said`). Asks Proton nothing.
    async fn person_card(&self, name: &str, address: &str, user_id: Option<&str>) -> PersonCardShown {
        use base64::Engine as _;
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        let open: Vec<Arc<crate::core::OpenAccount>> = served.iter().filter_map(|served| served.open.clone()).collect();
        let account_name = (open.len() > 1).then(|| user_id.and_then(|user_id| served.iter().find(|served| served.account.user_id == user_id)).map(|served| served.label.clone())).flatten();
        let save_in = self.save_in();
        let names = crate::card_names::CardNames::read(&open).await.with_save_in(save_in.clone());
        let across = crate::person_card::read_across(open, user_id, save_in.as_deref(), address).await;
        let whom = crate::person_card::Whom { name: name.to_owned(), address: address.trim().to_owned(), user_id: user_id.map(str::to_owned), account_name };
        let said = crate::person_card::said(&names, &whom, &across.card);
        let picture = match &across.photo {
            Some((account, id)) => account.stored_contact_picture(*id).await.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
            None => None,
        };
        PersonCardShown {
            spoken: said.spoken(),
            name: said.name,
            initials: said.initials,
            picture,
            title: said.title,
            organization: said.organization,
            address: said.address,
            encrypted: said.encrypted.map(str::to_owned),
            proton: said.proton.map(|(badge, tip)| (badge.to_owned(), tip.to_owned())),
            account: said.account,
            given: said.given,
        }
    }

    fn person(&self, known: Known) -> Picked {
        let list = person_level(&self.people(), &known, |address| self.events_with(address).len());
        Picked::Level(Box::new((list, About::Person(known))))
    }

    /// The account chosen in Save Contacts In, if any.
    fn save_in(&self) -> Option<String> {
        self.inner.serving.data.as_ref().and_then(|data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)).save_contacts_in)
    }

    fn people(&self) -> Arc<People> {
        self.inner.go_to.people.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
    }

    fn events(&self) -> Arc<Kept<Event>> {
        self.inner.go_to.events.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
    }

    fn event(&self, key: &str) -> Option<Event> {
        self.events().get(key).cloned()
    }

    /// The events found with `address` on them, soonest first, each opening its actions; those whose level would be
    /// empty left out.
    fn events_with(&self, address: &str) -> Vec<Row> {
        self.events()
            .soonest_first()
            .into_iter()
            .filter(|(_, event)| event.is_on(address) && !event.level().rows.is_empty())
            .map(|(key, event)| event_row(&key, &event.title, &event.when, &event.calendar))
            .collect()
    }

    /// Go To's top level over the window `here`: the places, everyone known, the events found, the app's commands and
    /// the settings, each where the Mac does it now.
    async fn top(&self) -> List {
        self.top_with(Vec::new(), Vec::new(), Vec::new()).await
    }

    /// The rows of the event in view (`key`, the one selected in the Calendar window): its actions as the one list
    /// gives them, with the Mac's keys, and the people on it, each naming the event (`one_list::in_view`), as GNOME's
    /// Go To lists them. Read from what the periods open lay out: no request.
    fn event_in_view(&self, key: &str) -> Vec<Row> {
        let Some(found) = self.inner.calendars.found(crate::calendar_window::item_key(key)) else { return Vec::new() };
        let item = &found.item;
        let title = super::calendar_edit::title_of(item);
        let mut rows = one_list::keyed(one_list::event_actions(crate::calendar_pane::facts_of(item)), Here::Calendar, Platform::Mac);
        let own = item.calendar.email.clone();
        let person = |person: &crate::invitations::Person| (person.name.clone().unwrap_or_default(), person.email.clone());
        let organiser = item.occurrence.organizer.as_ref().filter(|_| item.occurrence.invited.is_some()).map(person);
        let attendees: Vec<(String, String)> = item.occurrence.attendees.iter().map(|attendee| person(&attendee.person)).collect();
        let attendees: Vec<(&str, &str)> = attendees.iter().map(|(name, address)| (name.as_str(), address.as_str())).collect();
        rows.extend(one_list::event_people(organiser.as_ref().map(|(name, address)| (name.as_str(), address.as_str())), &attendees, std::slice::from_ref(&own)));
        one_list::in_view(rows, Some(&title))
    }

    /// [`Session::top`] with the Calendar window's calendars and commands (`remote::calendar::go_to`), whose typed rows
    /// take the place of the search row.
    async fn top_with(&self, calendars: Vec<Row>, calendar_commands: Vec<Row>, in_view: Vec<Row>) -> List {
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        let open: Vec<&Served> = served.iter().filter(|served| served.open.is_some()).collect();
        self.read(&open).await;
        let places = place_rows(&super::views::places_now(&served).await, open.len() > 1);
        let people = self.people();
        let events = self.events();
        let accounts: Vec<(String, String)> = open.iter().map(|served| (served.account.user_id.clone(), served.label.clone())).collect();
        let parts = Parts {
            in_view,
            places,
            people: people
                .all()
                .iter()
                .filter(|known| known.address.is_some())
                .map(|known| one_list::person_row(&known.name, known.address.as_deref(), known.card.as_deref(), known.whose.as_deref()))
                .collect(),
            events: events
                .soonest_first()
                .into_iter()
                .filter(|(_, event)| !event.level().rows.is_empty())
                .map(|(key, event)| event_row(&key, &event.title, &event.when, &event.calendar))
                .collect(),
            calendars,
            commands: match (&self.contacts, self.here) {
                (Some(facts), Here::Contacts) => super::contacts_files::go_to_commands(&self.inner, facts).await,
                _ => calendar_commands,
            },
            settings: crate::settings_rows::goto_rows_for(Platform::Mac, &accounts),
            ..Parts::default()
        };
        let mut top = one_list::top(self.here, Platform::Mac, parts);
        let over_contacts = self.here == Here::Contacts && self.contacts.is_some();
        let over_calendar = self.here == Here::Calendar && self.calendar.is_some();
        top.rows.retain(|row| {
            crate::mac_menus::go_to_serves(&row.id)
                || (over_contacts && crate::mac_menus::contacts_go_to_serves(&row.id))
                || (over_calendar && crate::mac_menus::calendar_go_to_serves(&row.id))
        });
        if !crate::mac_menus::go_to_serves("search:") || over_calendar {
            top.search = None;
        }
        top
    }

    /// Reads everyone known and the events from the stores of the `open` accounts: at once the first time, then in
    /// the background for the next opening (rule 7), the events at most once a minute. With no account open yet
    /// nothing is kept, so the first opening after one opens reads at once. No request.
    async fn read(&self, open: &[&Served]) {
        if open.is_empty() {
            return;
        }
        let several = open.len() > 1;
        let labelled: Vec<people::Labelled> = open
            .iter()
            .filter_map(|served| Some((served.account.user_id.clone(), several.then(|| served.label.clone()), Arc::clone(served.open.as_ref()?))))
            .collect();
        let events_of: Vec<(Served, bool)> = open.iter().map(|served| ((*served).clone(), several)).collect();
        let data = self.inner.serving.data.clone();
        let clock = self.inner.serving.clock.clone();
        // Save Contacts In: a chosen account's card is a person's, the others' the fallback.
        let save_in = data.as_ref().and_then(|data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)).save_contacts_in);
        let caches = &self.inner.go_to;
        let first_people = caches.people.lock().unwrap_or_else(PoisonError::into_inner).is_none();
        {
            let inner = Arc::clone(&self.inner);
            let reading = async move {
                let people = Arc::new(People::new(people::gather(labelled, save_in.as_deref()).await));
                *inner.go_to.people.lock().unwrap_or_else(PoisonError::into_inner) = Some(people);
            };
            if first_people { reading.await } else { drop(tokio::spawn(reading)) }
        }
        let first_events = caches.events.lock().unwrap_or_else(PoisonError::into_inner).is_none();
        if caches.events_read.due() || first_events {
            let inner = Arc::clone(&self.inner);
            let reading = async move {
                let events = Arc::new(read_events(events_of, data, clock).await);
                *inner.go_to.events.lock().unwrap_or_else(PoisonError::into_inner) = Some(events);
            };
            if first_events { reading.await } else { drop(tokio::spawn(reading)) }
        }
    }
}

/// The time zone picker's level for the event open (`purpose` `start` or `end`), the zone it has now `current`:
/// every zone Proton keeps, this computer's first (`zone_picker`), each saying the time there now.
fn zone_level(inner: &Inner, purpose: &str, current: Option<&str>) -> List {
    let here = jiff::tz::TimeZone::system();
    let system = here.iana_name().map(|name| cera_calendar::zones::proton_zone(name).to_owned());
    let current = current.map(cera_calendar::zones::proton_zone);
    let opened = crate::zone_picker::Opened { now: jiff::Timestamp::now(), here: &here, system: system.as_deref(), current };
    let clock = inner.serving.clock.clone();
    let rows = crate::zone_picker::rows(&opened, &|at: &jiff::Zoned| clock(at));
    let title = if purpose == "end" { cera_calendar::pane::END_TIME_ZONE } else { cera_calendar::pane::TIME_ZONE };
    let words = people::LevelWords { title: title.to_owned(), placeholder: crate::zone_picker::PLACEHOLDER.to_owned(), header: None };
    List::new(words, rows)
}

/// Go To's date mode (⇧⌘T, and Go to Date…'s "›"): the field asks for a date, and its one row is the day or week the
/// text reads as.
fn date_level() -> Level {
    let words = people::LevelWords {
        title: crate::calendar_commands::DATE_MODE_TITLE.to_owned(),
        placeholder: crate::calendar_commands::DATE_MODE_PLACEHOLDER.to_owned(),
        header: None,
    };
    Level::new(List::new(words, Vec::new()), About::Dates).reading(Reads::Dates)
}

enum Picked {
    Level(Box<(List, About)>),
    Done(Option<GoToThen>),
    /// Snooze until this moment (Unix seconds).
    Snooze(u64),
    /// Nothing done, in these words (a typed time that has passed since it was shown).
    Said(String),
    /// What the row was for is gone (an event no longer found): nothing done.
    Gone,
}

/// A time of day as the person's clock writes it, from the core process's clock (which writes a moment).
fn time_words(clock: &super::Clock, now: &jiff::Zoned) -> impl Fn(jiff::civil::Time) -> String {
    let (clock, today, zone) = (clock.clone(), now.date(), now.time_zone().clone());
    move |time| today.to_datetime(time).to_zoned(zone.clone()).map(|zoned| clock(&zoned)).unwrap_or_else(|_| time.strftime("%H:%M").to_string())
}

/// Whether the person's clock is a 12-hour one: 13:00 written without "13".
fn twelve_hour(clock: &super::Clock, now: &jiff::Zoned) -> bool {
    !time_words(clock, now)(jiff::civil::Time::constant(13, 0, 0, 0)).contains("13")
}

/// A person's actions on the Mac: those it does now.
fn person_level(people: &People, known: &Known, events: impl FnOnce(&str) -> usize) -> List {
    let facts: PersonFacts = people.facts_of(known, events);
    let mut level = people::person_level(known, facts);
    level.rows.retain(|row| crate::mac_menus::go_to_serves(&row.id));
    level
}

/// The events around today in the shown calendars of each account, from the store alone (`found::read`, held), one
/// occurrence each (the next, else the last).
async fn read_events(accounts: Vec<(Served, bool)>, data: Option<std::path::PathBuf>, clock: super::Clock) -> Kept<Event> {
    let zone = jiff::tz::TimeZone::system();
    let today = jiff::Zoned::now().with_time_zone(zone.clone()).date();
    let mut kept = Kept::default();
    let Some((from, to)) = found::span(today, &zone) else { return kept };
    let shown = data.map(|data| ShownCalendars::load(&data.join(SHOWN_FILE))).unwrap_or_default();
    let now = cera_calendar::view::minutes_of(jiff::Zoned::now().with_time_zone(zone.clone()).datetime());
    let at = |time: jiff::civil::Time| {
        today.to_datetime(time).to_zoned(zone.clone()).map(|zoned| clock(&zoned)).unwrap_or_else(|_| time.strftime("%H:%M").to_string())
    };
    for (served, several) in accounts {
        let Some(open) = served.open.as_ref() else { continue };
        let user_id = &served.account.user_id;
        let whose = several.then_some(served.label.as_str());
        for (calendar, occurrence) in found::read(open, user_id, &shown, &from, &to, true).await {
            let when = &occurrence.occurrence.when;
            let laid = cera_calendar::view::event_of(when, &zone);
            let person = |person: &crate::invitations::Person| (person.name.clone().unwrap_or_default(), person.email.clone());
            let event = Event {
                title: found::title_words(&occurrence.summary),
                when: found::when_words(when, &zone, &at),
                calendar: found::calendar_words(&calendar.name, whose),
                link: occurrence.link.clone(),
                user_id: user_id.clone(),
                organiser: occurrence.organizer.as_ref().filter(|_| occurrence.invited.is_some()).map(person),
                attendees: occurrence.attendees.iter().map(|attendee| person(&attendee.person)).collect(),
                own: served.account.address.clone().into_iter().collect(),
            };
            kept.keep(found::event_key(user_id, &occurrence), (laid.start, laid.end), event, now);
        }
    }
    kept
}

/// Go To's place rows from the sidebar's (`View::Places`): every row that lists something, as GNOME's sidebar gives
/// them (a place merged across accounts says "All Accounts" with two or more, an account's row under it its label, a
/// folder or label its account's label with two or more).
fn place_rows(rows: &[PlaceRow], several: bool) -> Vec<Row> {
    use crate::places::Kind as PlaceKind;
    rows.iter()
        .filter(|row| row.kind != "account")
        .map(|row| {
            let kind = match row.kind.as_str() {
                "folder" => Some(PlaceKind::Folder),
                "label" => Some(PlaceKind::Label),
                _ => None,
            };
            let parent = row.parent.as_deref().and_then(|parent| rows.iter().find(|other| other.key == parent));
            match parent {
                // An account's row under a merged place: the place's name, the account's under it.
                Some(parent) if parent.key.starts_with("all:") => place_row(&row.key, &parent.name, kind, Some(&row.name)),
                _ if row.key.starts_with("all:") => place_row(&row.key, &row.name, kind, several.then_some("All Accounts")),
                _ => {
                    let whose = several.then(|| row.account.as_deref().and_then(|account| rows.iter().find(|other| other.key == format!("account:{account}"))).map(|section| section.name.clone())).flatten();
                    place_row(&row.key, &row.name, kind, whose.as_deref())
                }
            }
        })
        .collect()
}

/// A row as the card draws it.
fn wire_row(shown: &Shown) -> GoToRow {
    let row = &shown.row;
    let initials = (row.kind == RowKind::Person).then(|| crate::initials::initials(&row.title)).filter(|initials| !initials.is_empty());
    GoToRow {
        id: row.id.clone(),
        title: row.title.clone(),
        detail: row.detail.clone(),
        kind: shown.kind.to_owned(),
        key: row.key.clone(),
        opens: row.opens,
        note: row.note.as_ref().map(|note| note.words.clone()),
        held: row.is_held(),
        initials,
        spoken: row.spoken(row.key.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(key: &str, parent: Option<&str>, kind: &str, name: &str, account: Option<&str>) -> PlaceRow {
        PlaceRow {
            key: key.into(),
            parent: parent.map(str::to_owned),
            kind: kind.into(),
            name: name.into(),
            count: 0,
            account: account.map(str::to_owned),
            id: None,
            colour: None,
            ..PlaceRow::default()
        }
    }

    #[test]
    fn places_read_as_the_sidebar_names_them() {
        let rows = [
            place("all:inbox", None, "inbox", "Inbox", None),
            place("all:inbox:u1", Some("all:inbox"), "inbox", "Jane", Some("u1")),
            place("account:u1", None, "account", "Jane", Some("u1")),
            place("place:u1:7", Some("account:u1"), "folder", "Receipts", Some("u1")),
        ];
        let shown: Vec<(String, Option<String>, RowKind)> =
            place_rows(&rows, true).into_iter().map(|row| (row.title, row.detail, row.kind)).collect();
        assert_eq!(
            shown,
            [
                ("Go to Inbox".to_owned(), Some("All Accounts".to_owned()), RowKind::Mailbox),
                ("Go to Inbox".to_owned(), Some("Jane".to_owned()), RowKind::Mailbox),
                ("Go to Receipts".to_owned(), Some("Jane".to_owned()), RowKind::Folder),
            ]
        );
        assert_eq!(place_rows(&rows[..1], false)[0].detail, None, "one account: no second line");
        assert_eq!(place_rows(&rows, true)[0].id, "place:all:inbox");
    }

    #[test]
    fn an_event_with_nothing_the_mac_does_yet_has_an_empty_level() {
        let event = Event {
            title: "Lunch".into(),
            when: "Fri 8 Jan, 12:30 to 13:30".into(),
            calendar: "Work".into(),
            link: None,
            user_id: "u1".into(),
            organiser: None,
            attendees: Vec::new(),
            own: Vec::new(),
        };
        assert!(event.level().rows.is_empty(), "left out of Go To");
        let meeting = Event { link: Some("https://meet.example.org/a".into()), attendees: vec![("Anna".into(), "anna@example.org".into())], ..event };
        let titles: Vec<String> = meeting.level().rows.into_iter().map(|row| row.title).collect();
        assert_eq!(titles, ["Join Meeting", "Anna"]);
        assert_eq!(meeting.level().header, Some(("Lunch".to_owned(), "Fri 8 Jan, 12:30 to 13:30 · Work".to_owned())));
    }
}
