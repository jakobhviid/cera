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
//!
//! **Over the Mail window** (`GoTo::OpenMail`) Go To knows the window's list and the rows selected in it, as the
//! connection last heard them (`connection::Lists`), so it offers what GNOME's Go To offers on a selection (rule 4):
//! the message in view's actions and its sender first, "Move to Receipts" before "Go to Receipts", "Label As Travel"
//! or "Remove Label Travel" (rule 5), and the window's commands that apply; Move to…, Label As… and Snooze… open
//! their lists in its place (`GoTo::OpenPicker` and `GoTo::OpenSnooze` open them alone, over the selection or a hover
//! button's row). Moving, labelling and snoozing ask Proton what GNOME's do (`triage`), with their Undo on ⌘Z.

use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::messages::{Ask, CalendarFacts, ContactsFacts, FromCore, GoTo, GoToAnswer, GoToLevel, GoToRow, GoToThen, PersonCardShown, Picker, Route};
use cera_wire::views::PlaceRow;
use tokio::sync::mpsc;

use super::{Inner, Served};
use crate::calendar::found::{self, Kept, Paced};
use crate::calendar::shown::{FILE as SHOWN_FILE, Shown as ShownCalendars};
use crate::commands::Platform;
use crate::goto::learned::{GO_TO, Learned, PICKERS};
use crate::goto::order::{Before, Create, List, Order, Shown};
use crate::goto::{Creates, Row, RowKind, event_row, place_row};
use crate::pickers::Touched;
use crate::places::{Kind as PlaceKind, Places};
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
    /// Where Open takes it: Cera Calendar's window on its day, its popover open (`Route::Event`).
    route: Route,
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

    /// What its actions are decided over. Open and Join Meeting are done from Go To's level on the Mac
    /// (`mac_menus::go_to_serves`, and Open here), so the rest of the facts wait for the Calendar's window.
    fn facts(&self) -> EventFacts {
        EventFacts { link: self.link.is_some(), ..EventFacts::default() }
    }

    /// Its level: Open (the event in Cera Calendar, its popover open), Join Meeting where it has a link, its people.
    fn level(&self) -> List {
        let mut level = one_list::event_level(&self.title, &self.when, &self.calendar, self.facts(), self.people());
        level.rows.retain(|row| row.id == OPEN_EVENT || crate::mac_menus::go_to_serves(&row.id));
        level
    }
}

/// An event's Open, which Go To's event level does itself on every app's Go To: the Calendar window shows it.
const OPEN_EVENT: &str = "act:open-event";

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
    /// Move to… over the rows picked.
    Move(Arc<Picking>),
    /// Label As… over the rows picked, their labels counted.
    Label(Arc<Picking>),
}

/// Snooze's level as the Mac's Mail list opened it.
pub(super) struct Snoozing {
    level: crate::snoozing::Level,
    groups: Vec<crate::triage::Group>,
    /// The rows, by their keys, and the list they are in, for the row selected once they leave it.
    keys: Vec<String>,
    view: Option<u64>,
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
    /// What it learns in, where not Go To's own (`goto.json`): Move to…'s and Label As…'s `pickers.json`.
    learned: Option<Arc<Learned>>,
}

/// Which rows a level reads from the text typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reads {
    Nothing,
    /// The Calendar window's top level: the date row and Search Events for “…”.
    CalendarTop,
    /// Go To's date mode: a row for each reading of the text as a day.
    Dates,
    /// Go To's top level over the Mail window, Snooze applying to the selection: `snooze fri 14` typed whole gives the
    /// rows Snooze's level shows for `fri 14` (docs/design/typed-times.md, "Decided", 3), as GNOME's `snooze::top_reads`.
    Snooze,
}

impl Level {
    fn new(list: List, about: About) -> Self {
        Level { order: Order::new(&list.rows), list, about, typed: String::new(), reads: Reads::Nothing, card: None, fixed: false, learned: None }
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
    /// The connection's Mail lists and the rows selected in each.
    lists: Arc<Mutex<super::connection::Lists>>,
    /// The connection's queue, for the row selected once rows leave a list ([`FromCore::Follow`]).
    out: mpsc::Sender<Frame>,
    /// The Mail window Go To was opened over (`GoTo::OpenMail`), with its list and selection as they stood.
    mail: Option<Arc<MailHere>>,
    /// What Move to… and Label As… learn (`pickers.json`).
    pickers: Arc<Learned>,
}

/// The Mail window Go To is over: its list's view, the sidebar row it lists, the rows selected (`picking`, none with
/// none selected) and what the commands are decided over.
pub(super) struct MailHere {
    view: u64,
    context: crate::commands::Context,
    picking: Option<Arc<Picking>>,
    /// The one row selected, its account and its sender's address and name, for the sender's row (rule 3).
    sender: Option<(String, String, String)>,
    day_first: bool,
    /// Snooze's level over the selection, where Snooze applies to it: what `snooze fri 14` reads at the top level.
    snooze: Option<Arc<Snoozing>>,
}

/// Whether the message a reply to the row `one` answers (its newest that is not a draft, as the Mac's Reply takes it)
/// has no one on it but its sender and the account, so Go To leaves Reply All out: read from the store, no request. A
/// thread the store has no message of yet is taken as having others, as a row's Reply All is on until its card says.
async fn no_one_else(state: &super::mailbox::State, one: &crate::views::feed::FeedRow) -> bool {
    let Some((open, _)) = state.opened.get(one.account) else { return false };
    let Ok(crate::threads::Stored::Messages(messages)) = open.stored_thread(one.row.id, one.row.conversation).await else { return false };
    let Some(answered) = messages.iter().rev().find(|message| !message.draft) else { return false };
    let own = open.own_addresses().await.unwrap_or_default();
    !crate::mail::has_others_to_reply_to(&answered.from, &answered.recipients, &own)
}

/// The rows `keys` of the Mail list as the verbs take them, read from the stores of the open accounts (no request but the
/// labels' counts, which are a read of the store too): see `GoTo::picking`.
pub(super) async fn picking_of(inner: &Inner, keys: &[String], view: Option<u64>, count: bool) -> Result<Picking, String> {
    use crate::triage::Group;
    if keys.is_empty() {
        return Err("Nothing is selected.".to_owned());
    }
    let served: Vec<Served> = inner.accounts.borrow().iter().cloned().collect();
    let open: Vec<(&Served, Arc<crate::core::OpenAccount>)> = served.iter().filter_map(|served| Some((served, Arc::clone(served.open.as_ref()?)))).collect();
    let mut places = Vec::new();
    for (_, account) in &open {
        places.push(account.places().await.map_err(|error| error.to_string())?);
    }
    let names: Vec<String> = open.iter().map(|(served, _)| served.label.clone()).collect();
    let users: Vec<String> = open.iter().map(|(served, _)| served.account.user_id.clone()).collect();
    let mut by: std::collections::BTreeMap<(usize, bool, u64), Vec<u64>> = std::collections::BTreeMap::new();
    for key in keys {
        let Some((user, place, conversation, id)) = super::mailbox::read_key(key) else { return Err("Cera does not know that row.".to_owned()) };
        let Some(at) = open.iter().position(|(served, _)| served.account.user_id == user) else {
            let label = served.iter().find(|served| served.account.user_id == user).map(|served| served.label.clone());
            return Err(label.map_or_else(|| "Cera has no such account.".to_owned(), |label| crate::tray::sign_in_words(&label)));
        };
        by.entry((at, conversation, place)).or_default().push(id);
    }
    let groups: Vec<Group> =
        by.iter().map(|(&(at, threads, place), ids)| Group { account: Arc::clone(&open[at].1), place, threads, ids: ids.clone() }).collect();
    let touched: Vec<Touched> = by.keys().map(|&(account, threads, shown_in)| Touched { account, shown_in, threads }).collect();
    let threads = by.keys().all(|&(_, threads, _)| threads);
    let labels = if count {
        let reads = touched.iter().map(|touched| touched.account).zip(groups.iter().cloned()).collect();
        match crate::triage::label_counts(reads).await {
            Ok(counts) => Some(counts),
            Err(problem) => {
                tracing::warn!(%problem, "the labels of the rows could not be read");
                None
            }
        }
    } else {
        None
    };
    let mut picking = Picking { view, keys: keys.to_vec(), groups, touched, threads, places, names, labels, named: None, users, favorites: Vec::new() };
    picking.favorites = favorite_places(inner, &picking).await;
    Ok(picking)
}

/// The places each Favorite lists now, in the Favorites' order, as (account, place ID) in `picking`'s accounts: what
/// Move to… puts first (`pickers::favorites_first`). Read from the stores and the favorites file (no request).
async fn favorite_places(inner: &Inner, picking: &Picking) -> Vec<Vec<(usize, u64)>> {
    let served = Arc::clone(&inner.accounts.borrow());
    let present: Vec<String> = super::views::places_now(&served).await.into_iter().map(|row| row.key).filter(|key| crate::favorites::can_pin(key)).collect();
    let listed = inner.favorites.borrow().listed(&present);
    listed.iter().filter_map(|key| favorite_onto(key, picking)).map(|onto| onto.each).collect()
}

/// Rows of the Mail list a verb is for: the selection, or a hover button's row (DESIGN.md, "Move to… and Label As…").
pub(super) struct Picking {
    /// The list they are in, where they are a list's.
    view: Option<u64>,
    keys: Vec<String>,
    groups: Vec<crate::triage::Group>,
    /// Each group as `pickers` takes it, its account by its place in `places`.
    touched: Vec<Touched>,
    threads: bool,
    /// Every open account's places and label, in the accounts' order.
    places: Vec<Places>,
    names: Vec<String>,
    /// Each open account's user ID, in the same order.
    users: Vec<String>,
    /// How many rows have each label, per account (`triage::label_counts`), where read.
    labels: Option<Vec<crate::triage::AccountCounts>>,
    /// The one row's subject, where the rows are not the list's selection: the list names what Enter acts on.
    named: Option<String>,
    /// The places each Favorite lists, in their order, as (account, place ID) in `places`: Move to… puts them first.
    favorites: Vec<Vec<(usize, u64)>>,
}

impl Picking {
    fn accounts(&self) -> Vec<&Places> {
        self.places.iter().collect()
    }

    /// Where Move to… can move the rows, the Favorites first.
    fn move_targets(&self) -> Vec<crate::pickers::Target> {
        crate::pickers::favorites_first(crate::pickers::move_targets(&self.accounts(), &self.touched), &self.favorites)
    }

    /// The labels offered, with how many rows have each; none until counted.
    fn label_targets(&self) -> Option<Vec<crate::pickers::LabelTarget>> {
        let counts = self.labels.as_ref()?;
        let mut accounts: Vec<usize> = Vec::new();
        for touched in &self.touched {
            if !accounts.contains(&touched.account) {
                accounts.push(touched.account);
            }
        }
        let none = Vec::new();
        let labels: Vec<crate::pickers::AccountLabels<'_>> = accounts
            .iter()
            .filter_map(|&account| {
                let counts = counts.iter().find(|(known, _)| *known == account).map_or(&none, |(_, counts)| counts);
                self.places.get(account).map(|places| crate::pickers::AccountLabels { account, places, counts })
            })
            .collect();
        Some(crate::pickers::label_targets(&labels))
    }

    /// Move to…'s list over the rows (DESIGN.md, "Move to… and Label As…"): the targets, "Suggested" on the first row
    /// once one is used, New Folder “…” last; named for a row that is not the selection.
    fn move_level(&self) -> List {
        let targets = self.move_targets();
        let names = targets.iter().map(|target| target.name.clone()).collect();
        let rows = crate::goto::move_rows(&targets, Platform::Mac, &self.names);
        let full = crate::pickers::without_room(&self.accounts(), &self.touched, PlaceKind::Folder);
        let (title, placeholder) = match &self.named {
            Some(subject) => crate::pickers::move_one(subject),
            None => (crate::pickers::MOVE_TITLE.to_owned(), crate::pickers::MOVE_PLACEHOLDER.to_owned()),
        };
        let mut list = List::new(people::LevelWords { title, placeholder, header: None }, rows);
        list.before = Before::All;
        list.create = Some(Create { note: crate::goto::creation_note(&full, Creates::Folder, &self.names), ..Create::new(Creates::Folder, names) });
        list.suggest = true;
        list
    }

    /// Label As…'s list over the rows: each label's way as they stand (rule 5), New Label “…” last; none until the
    /// labels are counted, since a row could not say which way Enter goes.
    fn label_level(&self) -> Option<List> {
        let targets = self.label_targets()?;
        let names = targets.iter().map(|target| target.name.clone()).collect();
        let rows = crate::goto::label_rows(&targets, self.keys.len(), &self.names);
        let full = crate::pickers::without_room(&self.accounts(), &self.touched, PlaceKind::Label);
        let words = people::LevelWords { title: crate::pickers::LABEL_TITLE.to_owned(), placeholder: crate::pickers::LABEL_PLACEHOLDER.to_owned(), header: None };
        let mut list = List::new(words, rows);
        list.before = Before::All;
        list.create = Some(Create { note: crate::goto::creation_note(&full, Creates::Label, &self.names), ..Create::new(Creates::Label, names) });
        Some(list)
    }
}

/// Serves the Go To asks of one connection of `app`, in the order they come, until the connection closes.
pub(super) async fn session(
    inner: Arc<Inner>,
    app: App,
    lists: Arc<Mutex<super::connection::Lists>>,
    mut asked: mpsc::UnboundedReceiver<(Ask, GoTo)>,
    out: mpsc::Sender<Frame>,
) {
    let learned = Learned::of(inner.serving.data.as_deref(), GO_TO);
    let pickers = Learned::of(inner.serving.data.as_deref(), PICKERS);
    let mut session = Session {
        inner,
        here: here_of(app, None),
        levels: Vec::new(),
        learned,
        contacts: None,
        calendar: None,
        pending: Vec::new(),
        lists,
        out: out.clone(),
        mail: None,
        pickers,
    };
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
        // Go To from anywhere: in a window of its own, with nothing in view (`one_list::Here::Outside`).
        (Some("outside"), _) => Here::Outside,
        _ => Here::Mail,
    }
}

impl Session {
    async fn answer(&mut self, go: GoTo) -> GoToAnswer {
        if matches!(
            go,
            GoTo::Open { .. }
                | GoTo::OpenMail { .. }
                | GoTo::OpenContacts { .. }
                | GoTo::OpenCalendar { .. }
                | GoTo::OpenZones { .. }
                | GoTo::OpenSnooze { .. }
                | GoTo::OpenPicker { .. }
                | GoTo::OpenPerson { .. }
        ) {
            self.mail = None;
        }
        match go {
            GoTo::OpenMail { text, view, day_first, rows } => {
                self.here = Here::Mail;
                self.contacts = None;
                self.calendar = None;
                let here = self.mail_here(view, day_first, rows).await;
                let reads = if here.snooze.is_some() { Reads::Snooze } else { Reads::Nothing };
                self.mail = Some(Arc::new(here));
                let top = self.top().await;
                self.levels = vec![Level::new(top, About::Top).reading(reads)];
                self.listed(&text)
            }
            GoTo::OpenPicker { picker, rows, text, view } => {
                self.here = Here::Mail;
                self.contacts = None;
                self.calendar = None;
                let picking = match self.picking(&rows, view, picker == Picker::Label).await {
                    Ok(picking) => Arc::new(picking),
                    Err(words) => return GoToAnswer::Refused { words },
                };
                match self.picker_level(picker, picking) {
                    Ok(level) => {
                        self.levels = vec![level];
                        self.listed(&text)
                    }
                    Err(words) => GoToAnswer::Refused { words },
                }
            }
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
            GoTo::OpenSnooze { rows, text, day_first, view } => {
                self.here = Here::Mail;
                self.contacts = None;
                self.calendar = None;
                match self.snoozing(&rows, day_first, view).await {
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
        let top_snooze = self.mail.as_ref().and_then(|mail| mail.snooze.clone());
        let reads = |typed: &str| match (level.reads, dates, &top_snooze) {
            (Reads::CalendarTop, Some(dates), _) => dates.typed(typed),
            (Reads::Snooze, _, Some(snoozing)) => match crate::snoozing::command_rest(typed) {
                Some(rest) => {
                    let (clock, now) = (self.inner.serving.clock.clone(), jiff::Zoned::now());
                    snoozing.level.typed(rest, &now, &time_words(&clock, &now)).rows
                }
                None => Vec::new(),
            },
            _ => Vec::new(),
        };
        let mut of = level.list.of(level.learned.as_deref().unwrap_or(&self.learned));
        if level.reads != Reads::Nothing {
            of.reads = Some(&reads);
            of.reads_first = level.reads == Reads::Snooze;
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
    async fn snoozing(&self, keys: &[String], day_first: bool, view: Option<u64>) -> Result<Snoozing, String> {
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
        let mut level = crate::snoozing::Level::new(choices, custom, writing, &now, &time_words(&clock, &now)).without_custom();
        // A hover button's row, not the selection: the list names it.
        if let Some(subject) = self.named(keys, view) {
            (level.list.title, level.list.placeholder) = crate::pickers::snooze_one(&subject);
        }
        Ok(Snoozing { level, groups, keys: keys.to_vec(), view, shown: Mutex::new(None) })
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
        let snoozing = match self.levels.last().map(|level| (&level.about, level.reads)) {
            Some((About::Snooze(snoozing), _)) => Some(Arc::clone(snoozing)),
            // A snooze row `snooze fri 14` read at the top level: the same act as in Snooze's level.
            Some((About::Top, Reads::Snooze)) if row.id.starts_with("snooze:") => self.mail.as_ref().and_then(|mail| mail.snooze.clone()),
            _ => None,
        };
        // A typed time's row is never learned: its moment is never the same twice; nor is a pick in a popover.
        let fixed = self.levels.last().is_some_and(|level| level.fixed);
        let learned = self.levels.last().and_then(|level| level.learned.clone()).unwrap_or_else(|| Arc::clone(&self.learned));
        if !fixed
            && (snoozing.is_none() || crate::snoozing::Level::learns(&row.id))
            && let Err(error) = learned.learn(&row.id, text)
        {
            tracing::warn!(%error, "Go To could not keep what it learned");
        }
        let Some(level) = self.levels.last_mut() else { return GoToAnswer::Closed };
        level.typed = text.to_owned();
        let about = level.about.clone();
        // What the Mail window's Go To and its pickers do on the rows: a move, a label, a command on them, a picker.
        if let Some(answer) = self.on_mail(&about, &row, text).await {
            return answer;
        }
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
                match self.snooze_until(&snoozing, until).await {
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
    async fn snooze_until(&mut self, snoozing: &Snoozing, until: u64) -> Result<String, String> {
        let groups = &snoozing.groups;
        // Snoozed conversations leave the Inbox: the row after them is selected first, as GNOME's list does.
        self.follow(snoozing.view, &snoozing.keys).await;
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
        let needs = one_list::needs(self.here, &row.id).into();
        let show = |app: App, route: Route| Picked::Done(Some(GoToThen::Show { app, route, needs }));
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
                    // Their mail: Mail's search for the address in every mailbox, as GNOME's Show Mail searches it.
                    "act:show-mail" if !address.is_empty() => show(App::Mail, Route::Search { query: cera_wire::views::SearchQuery { words: address, tokens: Vec::new() } }),
                    _ => Picked::Gone,
                };
            }
            About::Event(key) => {
                if row.id == OPEN_EVENT {
                    return self.event(key).map_or(Picked::Gone, |event| show(App::Calendar, event.route));
                }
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
            About::Top | About::EventsWith | About::Snooze(_) | About::Move(_) | About::Label(_) => {}
        }
        // The search row from every window: Cera Mail's search for the text, as GNOME's `Shared::Search` does it.
        if row.id == "search:" {
            let words = self.levels.last().map(|level| level.typed.trim().to_owned()).unwrap_or_default();
            return show(App::Mail, Route::Search { query: cera_wire::views::SearchQuery { words, tokens: Vec::new() } });
        }
        // Search Messages and the search field: each app's window does them, Mail's its field, the others message mode.
        if let Some(name @ ("search-messages" | "search-field")) = row.id.strip_prefix("cmd:") {
            return Picked::Done(Some(GoToThen::Act { act: "command".to_owned(), value: name.to_owned(), said: None }));
        }
        // New Message from every window: a composer in Cera Mail, alone (DESIGN.md, "Go To from anywhere").
        if row.id == "cmd:new-message" {
            return show(App::Mail, Route::NewMessage);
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
            Shared::Setting => Picked::Done(Some(GoToThen::Act {
                act: "settings".to_owned(),
                value: crate::settings_page::go_to_target(&row.id).unwrap_or_default(),
                said: None,
            })),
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
        one_list::in_view(one_list::in_mac_words(rows), Some(&title))
    }

    /// [`Session::top`] with the Calendar window's calendars and commands (`remote::calendar::go_to`), whose typed rows
    /// take the place of the search row.
    async fn top_with(&self, calendars: Vec<Row>, calendar_commands: Vec<Row>, in_view: Vec<Row>) -> List {
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        let open: Vec<&Served> = served.iter().filter(|served| served.open.is_some()).collect();
        self.read(&open).await;
        let sidebar = super::views::places_now(&served).await;
        // Over the Mail window: the message in view first, the verbs on the rows selected, the window's commands.
        let (in_view, verbs, twins, calendar_commands) = match &self.mail {
            Some(mail) => self.mail_parts(mail).await,
            None => (in_view, Vec::new(), Vec::new(), calendar_commands),
        };
        let places = crate::goto::below_verbs(place_rows(&sidebar, open.len() > 1), &twins);
        let people = self.people();
        let events = self.events();
        let accounts: Vec<(String, String)> = open.iter().map(|served| (served.account.user_id.clone(), served.label.clone())).collect();
        let parts = Parts {
            in_view,
            places,
            verbs,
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
        };
        let mut top = one_list::top(self.here, Platform::Mac, parts);
        let over_contacts = self.here == Here::Contacts && self.contacts.is_some();
        let over_calendar = self.here == Here::Calendar && self.calendar.is_some();
        let over_mail = self.here == Here::Mail && self.mail.is_some();
        top.rows.retain(|row| {
            crate::mac_menus::go_to_serves(&row.id)
                || (over_contacts && crate::mac_menus::contacts_go_to_serves(&row.id))
                || (over_calendar && crate::mac_menus::calendar_go_to_serves(&row.id))
                || (over_mail && crate::mac_menus::mail_go_to_serves(&row.id))
        });
        if !crate::mac_menus::go_to_serves("search:") || over_calendar {
            top.search = None;
        }
        top
    }

    // Over the Mail window -------------------------------------------------------------------------------------------

    /// The Mail window whose list is `view`, as the connection last heard of it: what its commands are decided over,
    /// the rows selected with their labels counted (one read of the store per group, no request), and the sender of
    /// the one row selected.
    async fn mail_here(&self, view: u64, day_first: bool, rows: Vec<String>) -> MailHere {
        let (state, keys, place) = {
            let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
            match lists.state(view) {
                Some(state) => (Some(state), lists.selected(view), lists.places.get(&view).cloned()),
                // A conversation's own window: its message, read in a list of the connection's that shows it.
                None => {
                    let shows = lists.mailboxes.iter().find_map(|(at, mailbox)| {
                        let state = Arc::clone(&mailbox.current.borrow());
                        (!rows.is_empty() && super::mailbox::rows_of(&state, &rows).len() == rows.len()).then(|| (state, lists.places.get(at).cloned()))
                    });
                    match shows {
                        Some((state, place)) => (Some(state), rows, place),
                        None => (None, rows, None),
                    }
                }
            }
        };
        let can_undo = self.inner.undos.lock().unwrap_or_else(PoisonError::into_inner).has();
        let (mut context, sender) = match &state {
            Some(state) => {
                let rows = super::mailbox::rows_of(state, &keys);
                let mut context = super::mailbox::context(state, &rows, can_undo);
                // The Mac shows the conversation of the one row selected beside the list; under Drafts its composer.
                context.conversation = rows.len() == 1 && state.opening.kind != Some(PlaceKind::Drafts);
                if let [one] = rows.as_slice() {
                    context.no_one_else = no_one_else(state, one).await;
                }
                let sender = match rows.as_slice() {
                    [one] => state.users.get(one.account).map(|user| {
                        let given = one.row.senders.first().map(|sender| sender.name.clone()).filter(|name| !name.trim().is_empty());
                        let given = given.unwrap_or_else(|| if one.row.from_name.trim().is_empty() { one.row.from.clone() } else { one.row.from_name.clone() });
                        (user.clone(), one.row.from.clone(), given)
                    }),
                    _ => None,
                };
                (context, sender)
            }
            None => (crate::commands::Context { can_undo, ..crate::commands::Context::default() }, None),
        };
        // Its place's unread count and the Favorites, as the sidebar has them now (no request).
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        let sidebar = super::views::places_now(&served).await;
        if let Some(place) = &place {
            context.unread_here = sidebar.iter().find(|row| &row.key == place).map_or(0, |row| usize::try_from(row.count).unwrap_or(usize::MAX));
        }
        let present: Vec<String> = sidebar.iter().map(|row| row.key.clone()).filter(|key| crate::favorites::can_pin(key)).collect();
        context.favorites = self.inner.favorites.borrow().listed(&present).len();
        let picking = if keys.is_empty() { None } else { self.picking(&keys, Some(view), true).await.ok().map(Arc::new) };
        // Each account's plan and week from the store, no request, as Snooze… reads them.
        let snooze = match &picking {
            Some(picking) if crate::commands::snoozable(&context) => self.snoozing(&picking.keys, day_first, Some(view)).await.ok().map(Arc::new),
            _ => None,
        };
        MailHere { view, context, picking, sender, day_first, snooze }
    }

    /// The Mail window's parts of Go To's top level (DESIGN.md, "One list, everywhere"; rule 4), as GNOME's window
    /// gathers them: the message in view's actions in the one order and its sender (named by their card, read from the
    /// stores), the verbs on the rows selected and the names a place must rank below, and the window's commands that
    /// apply.
    async fn mail_parts(&self, mail: &MailHere) -> (Vec<Row>, Vec<Row>, Vec<String>, Vec<Row>) {
        let mut near = one_list::message_actions(Platform::Mac, &mail.context);
        if let Some((user, address, given)) = &mail.sender {
            let open: Vec<Arc<crate::core::OpenAccount>> = self.inner.accounts.borrow().iter().filter_map(|served| served.open.clone()).collect();
            let name = crate::card_names::CardNames::read(&open).await.name(Some(user), given, address);
            near.extend(one_list::sender_row(&name, address));
        }
        let in_view = one_list::in_view(near, None);
        let (verbs, twins) = match &mail.picking {
            Some(picking) => {
                let labels = picking.label_targets().unwrap_or_default();
                let counted = picking.labels.as_ref().map(|_| picking.keys.len());
                crate::goto::selection_verbs(picking.move_targets(), &labels, counted, Platform::Mac, &picking.names)
            }
            None => (Vec::new(), Vec::new()),
        };
        (in_view, verbs, twins, crate::commands::rows(Platform::Mac, &mail.context))
    }

    /// The rows `keys` of the Mail list as the verbs take them: in groups of one account, one place and one kind, each
    /// open account's places read from the store, and their labels counted where `count` (a read of the store per
    /// group, no request). `view`, the list they are in.
    async fn picking(&self, keys: &[String], view: Option<u64>, count: bool) -> Result<Picking, String> {
        let mut picking = picking_of(&self.inner, keys, view, count).await?;
        picking.named = self.named(keys, view);
        Ok(picking)
    }

    /// The subject of the one row `keys` names where it is not the selection of `view` (a hover button's, a message's
    /// own menu): the list over it names it, so the screen says what Enter acts on.
    fn named(&self, keys: &[String], view: Option<u64>) -> Option<String> {
        let [key] = keys else { return None };
        if let Some(view) = view
            && self.lists.lock().unwrap_or_else(PoisonError::into_inner).selected(view) == keys
        {
            return None;
        }
        self.inner.mailboxes.states().iter().find_map(|state| state.row(key).map(|feed| feed.row.subject.clone()))
    }

    /// Move to…'s or Label As…'s level over `picking`, learning in `pickers.json`; Label As… only with the labels
    /// counted.
    fn picker_level(&self, picker: Picker, picking: Arc<Picking>) -> Result<Level, String> {
        let (list, about) = match picker {
            Picker::Move => (picking.move_level(), About::Move(picking)),
            Picker::Label => match picking.label_level() {
                Some(list) => (list, About::Label(picking)),
                None => return Err(crate::triage::labels_unread_words("the store did not say")),
            },
        };
        let mut level = Level::new(list, about);
        level.learned = Some(Arc::clone(&self.pickers));
        Ok(level)
    }

    /// What Enter on `row` does on the Mail list's rows, in Go To over the Mail window and in its pickers: a move, a
    /// change of labels, a command on the rows, a picker in place, or the window's own command; none for any other row.
    async fn on_mail(&mut self, about: &About, row: &Row, text: &str) -> Option<GoToAnswer> {
        let gone = || GoToAnswer::Refused { words: "That is no longer here.".to_owned() };
        match about {
            About::Move(picking) => {
                let picking = Arc::clone(picking);
                let to = if row.id == "new:" {
                    Some(crate::triage::To::New(text.trim().to_owned()))
                } else {
                    let key = row.id.strip_prefix("move:")?;
                    picking.move_targets().iter().find(|target| target.key == key).and_then(|target| crate::pickers::move_to(&picking.touched, target))
                };
                return Some(match to {
                    Some(to) => self.moved(&picking, to).await,
                    None => gone(),
                });
            }
            About::Label(picking) => {
                let picking = Arc::clone(picking);
                return Some(self.label_row(&picking, row, text).await.unwrap_or_else(gone));
            }
            About::Top => {}
            _ => return None,
        }
        let mail = self.mail.clone()?;
        let (kind, rest) = row.id.split_once(':')?;
        match kind {
            "move" => {
                let picking = mail.picking.clone()?;
                // Learned as Move to…'s too, as GNOME's Go To does: the next Move to… suggests it.
                let _ = self.pickers.learn(&row.id, "");
                let to = picking.move_targets().iter().find(|target| target.key == rest).and_then(|target| crate::pickers::move_to(&picking.touched, target));
                Some(match to {
                    Some(to) => self.moved(&picking, to).await,
                    None => gone(),
                })
            }
            "add" | "remove" => {
                let picking = mail.picking.clone()?;
                let _ = self.pickers.learn(&row.id, "");
                Some(self.label_row(&picking, row, text).await.unwrap_or_else(gone))
            }
            "cmd" => match rest {
                "move-to" | "label-as" => {
                    let picking = mail.picking.clone()?;
                    let picker = if rest == "move-to" { Picker::Move } else { Picker::Label };
                    Some(match self.picker_level(picker, picking) {
                        Ok(level) => {
                            self.levels.push(level);
                            self.listed("")
                        }
                        Err(words) => GoToAnswer::Refused { words },
                    })
                }
                "snooze" => {
                    let picking = mail.picking.clone()?;
                    Some(match self.snoozing(&picking.keys, mail.day_first, Some(mail.view)).await {
                        Ok(snoozing) => {
                            let list = snoozing.level.list.clone();
                            self.levels.push(Level::new(list, About::Snooze(Arc::new(snoozing))));
                            self.listed("")
                        }
                        Err(words) => GoToAnswer::Refused { words },
                    })
                }
                name if super::mailbox::ON_ROWS.contains(&name) => {
                    let picking = mail.picking.clone()?;
                    Some(self.on_rows(name, &picking.keys, mail.view).await)
                }
                name if crate::favorites::move_number_of(name).is_some() => {
                    let picking = mail.picking.clone()?;
                    let number = crate::favorites::move_number_of(name)?;
                    self.follow_favorite(&picking, number).await;
                    let (answer, pending) = move_to_favorite(&self.inner, &picking, number).await;
                    self.pending.extend(pending);
                    self.levels.clear();
                    Some(match answer {
                        Ok(words) => said(words),
                        Err(words) => GoToAnswer::Refused { words },
                    })
                }
                name if crate::favorites::number_of(name).is_some() => {
                    self.levels.clear();
                    let command = cera_wire::messages::Command { name: name.to_owned(), ..cera_wire::messages::Command::default() };
                    Some(match super::commands::run(&self.inner, command).await.outcome {
                        cera_wire::messages::Outcome::Refused { words } => GoToAnswer::Refused { words },
                        _ => GoToAnswer::Done { then: None },
                    })
                }
                // The window's own, as its menus do them (a composer's replies, a conversation's window, the place's).
                name if !one_list::is_app_command(name) && crate::mac_menus::mail_go_to_serves(&row.id) => {
                    self.levels.clear();
                    Some(GoToAnswer::Done { then: Some(GoToThen::Act { act: "command".to_owned(), value: name.to_owned(), said: None }) })
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// A label row of Go To or Label As… over `picking`: "Label As Travel", "Remove Label Travel", or New Label “…”
    /// with `text` its name; none where the row names nothing offered or Enter does nothing (an account at its limit).
    async fn label_row(&mut self, picking: &Picking, row: &Row, text: &str) -> Option<GoToAnswer> {
        let (count, threads) = (picking.keys.len(), picking.threads);
        if row.id == "new:" {
            let (groups, words) = crate::pickers::new_label(&picking.groups, &picking.touched, text, count, threads)?;
            return Some(self.relabelled(picking, groups, Some(text.trim().to_owned()), words).await);
        }
        let (way, key) = crate::goto::label_pick(&row.id)?;
        let target = picking.label_targets()?.into_iter().find(|target| target.key == key)?;
        let (groups, made, words) = crate::pickers::labelled(&picking.groups, &picking.touched, &target, way, count, threads)?;
        Some(self.relabelled(picking, groups, made, words).await)
    }

    /// Moves `picking`'s rows `to` a place, as GNOME's window does (`triage::move_to`): the row after them selected
    /// first, a folder an account lacks made before any row moves, its Undo kept for ⌘Z, and the toast's words said.
    async fn moved(&mut self, picking: &Picking, to: crate::triage::To) -> GoToAnswer {
        use crate::triage;
        self.follow(picking.view, &picking.keys).await;
        let (words, name) = triage::move_words(&to, picking.keys.len(), picking.threads);
        let mut done = triage::move_to(&picking.groups, &to).await;
        self.levels.clear();
        self.keep(&mut done, picking, name);
        match done.failed {
            Some(problem) => GoToAnswer::Refused { words: triage::failed_words(triage::Failed::Move, &problem) },
            None => said(words),
        }
    }

    /// Changes the labels of `picking`'s rows as `groups` say, `made` a label found or made in each account first, as
    /// GNOME's window does (`triage::label`): rows taken out of the list shown hand the selection on, one Undo for ⌘Z.
    async fn relabelled(&mut self, picking: &Picking, groups: crate::pickers::Changes, made: Option<String>, words: String) -> GoToAnswer {
        use crate::triage;
        if triage::labels_take_rows_out(&groups) {
            self.follow(picking.view, &picking.keys).await;
        }
        let mut done = triage::label(groups, made).await;
        self.levels.clear();
        self.keep(&mut done, picking, triage::LABEL_CHANGE.to_owned());
        match done.failed {
            Some(problem) => GoToAnswer::Refused { words: triage::failed_words(triage::Failed::Label, &problem) },
            None => said(words),
        }
    }

    /// A change's Undo kept for ⌘Z (`name` what it says when undone), and Proton's answers heard once Enter is
    /// answered.
    fn keep(&mut self, done: &mut crate::triage::Done, picking: &Picking, name: String) {
        let back = std::mem::take(&mut done.back);
        if !back.is_empty() {
            let undo = crate::triage::Undo::TakeBack { back, first: None, name, count: picking.keys.len(), threads: picking.threads };
            self.inner.undos.lock().unwrap_or_else(PoisonError::into_inner).push(undo);
        }
        if let Some(group) = picking.groups.first() {
            self.pending.extend(std::mem::take(&mut done.pending).into_iter().map(|pending| (Arc::clone(&group.account), pending)));
        }
    }

    /// A command of the Mail list on the rows `keys` of `view` (Archive, Mark as Read, Star, ...), as the wire's
    /// commands do it (`commands::run`), the row after them selected first where they leave the list.
    async fn on_rows(&mut self, name: &str, keys: &[String], view: u64) -> GoToAnswer {
        if super::mailbox::MOVES.contains(&name) {
            self.follow(Some(view), keys).await;
        }
        let command = cera_wire::messages::Command { name: name.to_owned(), rows: keys.to_vec(), view: Some(view), ..cera_wire::messages::Command::default() };
        let ran = super::commands::run(&self.inner, command).await;
        self.pending.extend(ran.pending);
        self.levels.clear();
        match ran.outcome {
            cera_wire::messages::Outcome::Refused { words } => GoToAnswer::Refused { words },
            _ => GoToAnswer::Done { then: None },
        }
    }

    /// The row after `picking`'s rows selected first, where a move to the favorite `number` takes them out of the list.
    async fn follow_favorite(&self, picking: &Picking, number: usize) {
        if favorite_takes_rows_out(&self.inner, number).await {
            self.follow(picking.view, &picking.keys).await;
        }
    }

    /// Tells the app the row to go to in `view` once `keys` leave it, where one of them is selected there.
    async fn follow(&self, view: Option<u64>, keys: &[String]) {
        let Some(view) = view else { return };
        let frame = self.lists.lock().unwrap_or_else(PoisonError::into_inner).follow(&self.inner, view, keys);
        if let Some(frame) = frame {
            let _ = self.out.send(frame).await;
        }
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
            let names = Arc::clone(&self.inner.serving.names);
            let reading = async move {
                let events = Arc::new(read_events(events_of, data, clock, &names).await);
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


// ---- Move to Favorite 1 to 9 ----

/// The place the favorite `number` names, as a drop target over `picking`'s accounts: its kind, its name as the sidebar
/// has it, and each account's place it lists; none where the key names nothing now.
fn favorite_onto(key: &str, picking: &Picking) -> Option<crate::drag::Onto> {
    use crate::places::{Place, merged};
    fn find(list: &[Place], id: u64) -> Option<&Place> {
        list.iter().find_map(|place| if place.id == id { Some(place) } else { find(&place.children, id) })
    }
    let mut parts = key.splitn(3, ':');
    match (parts.next()?, parts.next(), parts.next()) {
        ("place", Some(user), Some(id)) => {
            let id: u64 = id.parse().ok()?;
            let at = picking.users.iter().position(|known| known == user)?;
            let places = picking.places.get(at)?;
            let place = find(&places.folders, id).or_else(|| find(&places.labels, id))?;
            Some(crate::drag::Onto { kind: place.kind, name: place.name.clone(), each: vec![(at, id)], merged: false })
        }
        ("all", Some(kind), user) => {
            let kind = super::places::kind_of(kind)?;
            let all: Vec<&Places> = picking.places.iter().collect();
            let found = merged(&all).into_iter().find(|found| found.kind == kind)?;
            let each: Vec<(usize, u64)> = found
                .each
                .iter()
                .filter(|each| user.is_none_or(|user| picking.users.get(each.account).is_some_and(|known| known == user)))
                .map(|each| (each.account, each.id))
                .collect();
            (!each.is_empty()).then(|| crate::drag::Onto {
                kind,
                name: kind.title().map_or(found.name.clone(), str::to_owned),
                each,
                merged: user.is_none(),
            })
        }
        _ => None,
    }
}

/// How many favorites the sidebar lists now, read from the stores (no request).
pub(super) async fn favorites_listed(inner: &Inner) -> usize {
    let served = Arc::clone(&inner.accounts.borrow());
    let present: Vec<String> = super::views::places_now(&served).await.into_iter().map(|row| row.key).filter(|key| crate::favorites::can_pin(key)).collect();
    inner.favorites.borrow().listed(&present).len()
}

/// The favorite `number`'s place key among the favorites the sidebar lists now, read from the stores (no request).
pub(super) async fn favorite_key(inner: &Inner, number: usize) -> Option<String> {
    let served = Arc::clone(&inner.accounts.borrow());
    let present: Vec<String> = super::views::places_now(&served).await.into_iter().map(|row| row.key).filter(|key| crate::favorites::can_pin(key)).collect();
    let listed = inner.favorites.borrow().listed(&present);
    crate::favorites::Favorites::keyed(&listed, number).map(str::to_owned)
}

/// Whether the rows selected leave the list they are in when moved to the favorite `number`: a folder or a system place
/// takes them out, a label or Starred does not. The window selects the row after them first.
pub(super) async fn favorite_takes_rows_out(inner: &Inner, number: usize) -> bool {
    let Some(key) = favorite_key(inner, number).await else { return false };
    let served = Arc::clone(&inner.accounts.borrow());
    let rows = super::views::places_now(&served).await;
    rows.iter().find(|row| row.key == key).is_some_and(|row| matches!(row.kind.as_str(), "inbox" | "archive" | "spam" | "trash" | "folder"))
}

/// The rows of `picking` as a drop takes them (`crate::drag::Dragged`): their groups, what the list shows of them
/// (a draft, starred, the labels every row has), read from the lists open now.
fn dragged_of(inner: &Inner, picking: &Picking) -> crate::drag::Dragged {
    let count = picking.keys.len();
    let state_rows: Vec<crate::views::feed::FeedRow> = {
        let states = inner.mailboxes.states();
        picking.keys.iter().filter_map(|key| states.iter().find_map(|state| state.row(key).cloned())).collect()
    };
    let shown_kind = |account: usize, id: u64| {
        let places = picking.places.get(account)?;
        places.system.iter().chain(&places.folders).chain(&places.labels).find(|place| place.id == id).map(|place| place.kind)
    };
    // The labels every row has, as the rows' chips name them: a drop on one of them has nothing to add.
    let labelled: Vec<String> = match state_rows.first() {
        Some(first) if state_rows.len() == count => first
            .row
            .labels
            .iter()
            .map(|label| crate::pickers::fold_name(&label.name))
            .filter(|name| state_rows.iter().all(|row| row.row.labels.iter().any(|label| crate::pickers::fold_name(&label.name) == *name)))
            .collect(),
        _ => Vec::new(),
    };
    crate::drag::Dragged {
        touched: picking.touched.clone(),
        counts: picking.groups.iter().map(|group| group.ids.len()).collect(),
        threads: picking.threads,
        drafts: picking.touched.iter().any(|group| shown_kind(group.account, group.shown_in) == Some(PlaceKind::Drafts)) || state_rows.iter().any(|row| row.row.draft),
        starred: state_rows.len() == count && state_rows.iter().all(|row| row.row.starred),
        labelled,
    }
}

/// What the rows of `picking` dropped on the sidebar row `key` with `modifier` held do (`crate::drag::answer`), the
/// target with it: a drop's first choice where it offers several (the Mac has no Ask).
fn row_drop(inner: &Inner, picking: &Picking, key: &str, modifier: crate::drag::Modifier) -> Result<(crate::drag::Onto, crate::drag::Drop), String> {
    use crate::drag::Answer;
    let key = key.strip_prefix("favorite:").unwrap_or(key);
    let Some(onto) = favorite_onto(key, picking) else { return Err("Drop on a folder or label".to_owned()) };
    let dragged = dragged_of(inner, picking);
    let accounts: Vec<&Places> = picking.places.iter().collect();
    match crate::drag::answer(&dragged, &onto, modifier, &accounts, &picking.names) {
        Answer::Refused(words) => Err(words),
        Answer::Drop(drop) => Ok((onto, drop)),
        Answer::Ask(drops) => drops.into_iter().next().map(|drop| (onto, drop)).ok_or_else(|| "Nothing can be dropped here".to_owned()),
    }
}

/// What the rows of `picking` dropped on the sidebar row `key` would do, as words, or why not. Reads the store only.
pub(super) fn over_row(inner: &Inner, picking: &Picking, key: &str, modifier: crate::drag::Modifier) -> Result<String, String> {
    row_drop(inner, picking, key, modifier).map(|(_, drop)| drop.words)
}

/// Move to Favorite 1 to 9 (⌃⌘1 to ⌃⌘9, Go To): the rows of `picking` go where a drop of them on that favorite's row
/// would, by the drop's own rules ([`drop_on_row`]).
///
/// The words a toast says, or why not; what waits for Proton's answer is the second part.
pub(super) async fn move_to_favorite(inner: &Inner, picking: &Picking, number: usize) -> (Result<String, String>, Vec<(Arc<crate::core::OpenAccount>, crate::actions::Pending)>) {
    let Some(key) = favorite_key(inner, number).await else { return (Err("There is no such pinned row.".to_owned()), Vec::new()) };
    drop_on_row(inner, picking, &key, crate::drag::Modifier::Plain).await
}

/// The rows of `picking` dropped on the sidebar row `key` with `modifier` held, by the drop's own rules
/// (`crate::drag::answer`, docs/design/drag-and-drop.md, section 1): a folder or Inbox, Archive, Spam or Trash moves
/// them, each account's rows to its own place; a label adds the label and keeps the others; Starred stars them;
/// Drafts, Sent, Scheduled, Outbox, All Mail and Snoozed refuse, with the drop's reason; so does a selection with rows
/// of another account for an account's own row, whole, and a place the rows are in already. Only what a move or a
/// label already asks of Proton is asked; pinning and reordering are local.
pub(super) async fn drop_on_row(inner: &Inner, picking: &Picking, key: &str, modifier: crate::drag::Modifier) -> (Result<String, String>, Vec<(Arc<crate::core::OpenAccount>, crate::actions::Pending)>) {
    use crate::drag::Does;
    use crate::triage::{self, Dest, Failed, To, Undo};
    let nothing = Vec::new;
    let (onto, drop) = match row_drop(inner, picking, key, modifier) {
        Ok(found) => found,
        Err(words) => return (Err(words), nothing()),
    };
    let count = picking.keys.len();
    let words = crate::drag::done_words(&drop, count, picking.threads);
    let (mut done, failed, undo_name) = match &drop.does {
        Does::Move { each } => {
            let to = if matches!(onto.kind, PlaceKind::Inbox | PlaceKind::Archive | PlaceKind::Spam | PlaceKind::Trash) {
                To::System(onto.kind)
            } else {
                let dests = picking
                    .touched
                    .iter()
                    .map(|group| each.iter().find(|(account, _)| *account == group.account).map(|(_, id)| Dest::Has(*id)))
                    .collect::<Option<Vec<Dest>>>();
                let Some(dests) = dests else { return (Err("That place is gone.".to_owned()), nothing()) };
                To::Each { dests, name: drop.name.clone() }
            };
            let (_, name) = triage::move_words(&to, count, picking.threads);
            (triage::move_to(&picking.groups, &to).await, Failed::Move, Some(name))
        }
        Does::Label { add, remove } => {
            let groups: crate::pickers::Changes = picking
                .groups
                .iter()
                .zip(&picking.touched)
                .map(|(group, touched)| {
                    let pick = |list: &[(usize, u64)]| list.iter().filter(|(account, _)| *account == touched.account).map(|(_, id)| *id).collect();
                    (group.clone(), crate::pickers::LabelChange { add: pick(add), remove: pick(remove) })
                })
                .collect();
            (triage::label(groups, None).await, Failed::Label, Some(triage::LABEL_CHANGE.to_owned()))
        }
        Does::Star => {
            let done = triage::mark(&picking.groups, crate::actions::Act::Star).await;
            inner.undos.lock().unwrap_or_else(PoisonError::into_inner).push(Undo::Marks { groups: picking.groups.clone(), act: crate::actions::Act::Unstar });
            (done, Failed::Mark, None)
        }
    };
    if let Some(name) = undo_name {
        let back = std::mem::take(&mut done.back);
        if !back.is_empty() {
            inner.undos.lock().unwrap_or_else(PoisonError::into_inner).push(Undo::TakeBack { back, first: None, name, count, threads: picking.threads });
        }
    }
    let pending: Vec<_> = match picking.groups.first() {
        Some(group) => std::mem::take(&mut done.pending).into_iter().map(|pending| (Arc::clone(&group.account), pending)).collect(),
        None => Vec::new(),
    };
    match done.failed {
        Some(problem) => (Err(triage::failed_words(failed, &problem)), pending),
        None => (Ok(words), pending),
    }
}

/// Enter done, with the toast's words said (VoiceOver's announcement on the Mac).
fn said(words: String) -> GoToAnswer {
    GoToAnswer::Done { then: Some(GoToThen::Act { act: "said".to_owned(), value: String::new(), said: Some(words) }) }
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
async fn read_events(accounts: Vec<(Served, bool)>, data: Option<std::path::PathBuf>, clock: super::Clock, names: &cera_calendar::view::DateNames) -> Kept<Event> {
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
            let (start, all_day) = match when {
                cera_calendar::recurrence::When::Timed { start, .. } => (start.timestamp().as_second(), false),
                cera_calendar::recurrence::When::AllDay { first, .. } => {
                    (first.to_zoned(zone.clone()).map(|day| day.timestamp().as_second()).unwrap_or_default(), true)
                }
            };
            let event = Event {
                title: found::title_words(&occurrence.summary),
                when: found::when_words(when, &zone, &at, names),
                calendar: found::calendar_words(&calendar.name, whose),
                link: occurrence.link.clone(),
                user_id: user_id.clone(),
                route: Route::Event {
                    account: user_id.clone(),
                    calendar: occurrence.calendar_id.clone(),
                    event: occurrence.event_id.clone(),
                    start,
                    all_day,
                },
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
pub(super) fn wire_row(shown: &Shown) -> GoToRow {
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
        found: shown.found.map(str::to_owned),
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

    /// A found event's level opens it first (in Cera Calendar, its popover open), then Join Meeting and its people.
    #[test]
    fn an_event_found_opens_from_its_level() {
        let route = Route::Event { account: "u1".into(), calendar: "c".into(), event: "e".into(), start: 1_800_000_000, all_day: false };
        let event = Event {
            title: "Lunch".into(),
            when: "Fri 8 Jan, 12:30 to 13:30".into(),
            calendar: "Work".into(),
            link: None,
            user_id: "u1".into(),
            route,
            organiser: None,
            attendees: Vec::new(),
            own: Vec::new(),
        };
        let ids: Vec<String> = event.level().rows.into_iter().map(|row| row.id).collect();
        assert_eq!(ids, [OPEN_EVENT]);
        let meeting = Event { link: Some("https://meet.example.org/a".into()), attendees: vec![("Anna".into(), "anna@example.org".into())], ..event };
        let titles: Vec<String> = meeting.level().rows.into_iter().map(|row| row.title).collect();
        assert_eq!(titles, ["Open", "Join Meeting", "Anna"]);
        assert_eq!(meeting.level().header, Some(("Lunch".to_owned(), "Fri 8 Jan, 12:30 to 13:30 · Work".to_owned())));
    }
}
