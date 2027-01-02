//! The Mail list over the wire (`View::Mailbox`; docs/design/mac.md, 3.1): a sidebar row's places opened as GNOME's
//! list opens them (each account's place in the row's kept filter and order, `OpenAccount::open_shaped`, merged by
//! `MergedView::shaped` and fed by the core's `Feed`), read once for every app that has the same row open (rule 5),
//! and worded for each by `cera_core::mail_window`. Opening it asks Proton what GNOME's list asks as it opens (the
//! first page where the store lacks it, more while the list is shorter than a page), and nothing more until the
//! person scrolls to its end (`ToCore::More`); opening it again while it is open asks nothing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cera_wire::views::{Chip, MailRow, MessageLine, NoteLine, RowAct};
use tokio::sync::{Notify, mpsc, watch};

use super::{Clock, Inner, Served};
use crate::core::OpenAccount;
use crate::list_views::Saved;
use crate::mail_window::{self, Listing};
use crate::places::{Kind, Place, Places};
use crate::preferences::Preferences;
use crate::states::ListState;
use crate::views::feed::{Feed, FeedRow};
use crate::views::live::{Held, MergedView};

/// A sidebar row's list as it opens: its title, whose it is, what it is, and each account's place in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Opening {
    pub(super) title: String,
    /// "All Accounts" for a merged place over two or more; the account's label for one account's place when several
    /// are open.
    pub(super) subtitle: Option<String>,
    pub(super) kind: Option<Kind>,
    /// Each account's place: the account's user ID and the place's ID.
    pub(super) places: Vec<(String, u64)>,
}

fn kind_named(name: &str) -> Option<Kind> {
    Some(match name {
        "inbox" => Kind::Inbox,
        "drafts" => Kind::Drafts,
        "scheduled" => Kind::Scheduled,
        "outbox" => Kind::Outbox,
        "snoozed" => Kind::Snoozed,
        "sent" => Kind::Sent,
        "starred" => Kind::Starred,
        "spam" => Kind::Spam,
        "archive" => Kind::Archive,
        "trash" => Kind::Trash,
        "all-mail" => Kind::AllMail,
        _ => return None,
    })
}

pub(super) fn find(list: &[Place], id: u64) -> Option<&Place> {
    list.iter().find_map(|place| if place.id == id { Some(place) } else { find(&place.children, id) })
}

/// What the sidebar row `key` (`views::PlaceRow::key`) opens, over `accounts` (each open account's user ID, label
/// and places, in the sidebar's order): none for a row that opens no list (an account's section) or is not there.
pub(super) fn opening(key: &str, accounts: &[(String, String, Places)]) -> Option<Opening> {
    let several = accounts.len() > 1;
    if let Some(rest) = key.strip_prefix("all:") {
        let (kind, one) = rest.split_once(':').map_or((rest, None), |(kind, account)| (kind, Some(account)));
        let kind = kind_named(kind)?;
        let all: Vec<&Places> = accounts.iter().map(|(_, _, places)| places).collect();
        let merged = crate::places::merged(&all).into_iter().find(|place| place.kind == kind)?;
        let title = kind.title().map_or_else(|| merged.name.clone(), str::to_owned);
        let places: Vec<(String, u64)> = merged
            .each
            .iter()
            .map(|each| (accounts[each.account].0.clone(), each.id))
            .filter(|(user, _)| one.is_none_or(|one| one == user))
            .collect();
        if places.is_empty() {
            return None;
        }
        let subtitle = match one {
            Some(one) => accounts.iter().find(|(user, _, _)| user == one).map(|(_, label, _)| label.clone()),
            None => several.then(|| "All Accounts".to_owned()),
        };
        return Some(Opening { title, subtitle, kind: Some(kind), places });
    }
    let rest = key.strip_prefix("place:")?;
    let (user, id) = rest.rsplit_once(':')?;
    let id: u64 = id.parse().ok()?;
    let (_, label, places) = accounts.iter().find(|(known, _, _)| known == user)?;
    let place = find(&places.folders, id).or_else(|| find(&places.labels, id)).or_else(|| find(&places.system, id))?;
    Some(Opening {
        title: place.name.clone(),
        subtitle: several.then(|| label.clone()),
        kind: Some(place.kind),
        places: vec![(user.to_owned(), id)],
    })
}

/// A row's key on the wire: its account, its place and what it is.
pub(super) fn row_key(user: &str, place: u64, conversation: bool, id: u64) -> String {
    format!("{user}/{place}/{}{id}", if conversation { 'c' } else { 'm' })
}

/// A row's key read back: its account, its place, whether a conversation, and its ID.
pub(super) fn read_key(key: &str) -> Option<(&str, u64, bool, u64)> {
    let (rest, which) = key.rsplit_once('/')?;
    let (user, place) = rest.rsplit_once('/')?;
    let conversation = match which.chars().next()? {
        'c' => true,
        'm' => false,
        _ => return None,
    };
    Some((user, place.parse().ok()?, conversation, which[1..].parse().ok()?))
}

/// A list as it stands, before it is worded for an app.
#[derive(Clone, Default)]
pub(super) struct State {
    pub(super) opening: Opening,
    /// A search's rows name who the mail went to (`mail_window::search_names_recipients`): a search has no kind of its
    /// own, so it says so.
    pub(super) names_recipients: bool,
    /// What the places shown count, for the subtitle (unread, or drafts, scheduled, waiting): read from the stores.
    pub(super) count: u64,
    /// The kept filter and order, and the words for them.
    pub(super) saved: Saved,
    /// For each of the feed's accounts (its place among `opening.places`): its user ID, its label where the list
    /// mixes accounts, its tint, and the open account with the place.
    pub(super) users: Vec<String>,
    pub(super) names: Vec<Option<String>>,
    pub(super) tints: Vec<Option<&'static str>>,
    pub(super) opened: Vec<(Arc<OpenAccount>, u64)>,
    pub(super) rows: Vec<FeedRow>,
    pub(super) complete: bool,
    pub(super) partial: Option<(u64, u64)>,
    pub(super) held: Option<Held>,
    pub(super) late: Vec<usize>,
    /// Rows came, or none are to come.
    pub(super) answered: bool,
    /// Nothing came within `mail_window::SPINNER_AFTER`: the spinner shows.
    pub(super) slow: bool,
    /// Why the list could not open, in words.
    pub(super) failed: Option<String>,
    /// The row opens no list (an account's section), or is not there any more.
    pub(super) missing: bool,
    /// The events Proton's invitation mails are about, by the feed's account and the row's ID, as the store names them
    /// (`invite_names`): the rows say them in place of Proton's subject.
    pub(super) invites: std::collections::HashMap<(usize, u64), crate::invite_names::InviteName>,
    /// The open accounts' cards' names, read from the stores (no request) and again when a card changes: a row names a
    /// person by their card before the name the mail gave (`card_names`).
    pub(super) cards: Arc<crate::card_names::CardNames>,
    /// The accounts the filter may choose between, as the list could be merged over them: user ID and label.
    pub(super) choosable: Vec<(String, String)>,
    /// A search's results (`View::MailSearch`, `remote::search`), not a place's: their empty page and the note on
    /// what was searched.
    pub(super) search: Option<super::search::Shown>,
}

/// How long a row the store could not name waits before it is asked again, as GNOME's rows wait (`invite_rows`).
const NAME_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// What each invitation mail's row was told, by its account, ID and subject: its event, or none since that moment.
type Named = std::collections::HashMap<(String, u64, String), (Option<crate::invite_names::InviteName>, std::time::Instant)>;

/// Names the events of the invitation mails among `state`'s rows from the store (no request), each asked once and an
/// unnamed one again a minute later, as GNOME's list names them.
async fn name_invites(state: &mut State, named: &mut Named) {
    let mut asking: std::collections::HashMap<usize, Vec<(u64, String, Vec<String>)>> = std::collections::HashMap::new();
    for feed in &state.rows {
        if crate::invite_names::read_subject(&feed.row.subject).is_none() {
            continue;
        }
        let Some(user) = state.users.get(feed.account) else { continue };
        let key = (user.clone(), feed.row.id, feed.row.subject.clone());
        if named.get(&key).is_some_and(|(name, at)| name.is_some() || at.elapsed() < NAME_AGAIN_AFTER) {
            continue;
        }
        let mut from: Vec<String> = feed.row.senders.iter().map(|sender| sender.address.clone()).collect();
        if from.is_empty() {
            from.push(feed.row.from.clone());
        }
        asking.entry(feed.account).or_default().push((feed.row.id, feed.row.subject.clone(), from));
    }
    for (account, mails) in asking {
        let (Some((open, _)), Some(user)) = (state.opened.get(account), state.users.get(account)) else { continue };
        let asked: Vec<crate::invite_names::Mail<'_>> = mails.iter().map(|(id, subject, from)| crate::invite_names::Mail { id: *id, subject, from }).collect();
        let mut found = open.invite_names(&asked, &jiff::tz::TimeZone::system()).await.unwrap_or_default();
        for (id, subject, _) in &mails {
            named.insert((user.clone(), *id, subject.clone()), (found.remove(id), std::time::Instant::now()));
        }
    }
    state.invites = state
        .rows
        .iter()
        .filter_map(|feed| {
            let user = state.users.get(feed.account)?;
            let (name, _) = named.get(&(user.clone(), feed.row.id, feed.row.subject.clone()))?;
            Some(((feed.account, feed.row.id), name.clone()?))
        })
        .collect();
}

impl State {
    /// The feed's row of `key`, where the list has it.
    pub(super) fn row(&self, key: &str) -> Option<&FeedRow> {
        let (user, _, conversation, id) = read_key(key)?;
        let account = self.users.iter().position(|known| known == user)?;
        self.rows.iter().find(|feed| feed.account == account && feed.row.id == id && feed.row.conversation == conversation)
    }

    /// The key of a feed's row.
    pub(super) fn key_of(&self, feed: &FeedRow) -> Option<String> {
        let user = self.users.get(feed.account)?;
        let (_, place) = self.opened.get(feed.account)?;
        Some(row_key(user, *place, feed.row.conversation, feed.row.id))
    }
}

/// One list read for every app that has it open: dropped with its last subscription.
pub(super) struct Mailbox {
    pub(super) current: watch::Receiver<Arc<State>>,
    more: mpsc::UnboundedSender<()>,
    /// A change of the list's filter or order, by the command's name and its account.
    shaped: mpsc::UnboundedSender<(String, Option<String>)>,
    task: tokio::task::AbortHandle,
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Mailbox {
    /// The person scrolled to the end: the next page, if the list has more.
    pub(super) fn more(&self) {
        let _ = self.more.send(());
    }

    /// The person changed the list's filter or order (`list_views::SHAPE_COMMANDS`): kept for the mailbox, and the list
    /// made anew for every app that has it open.
    pub(super) fn reshape(&self, command: &str, to: Option<String>) {
        let _ = self.shaped.send((command.to_owned(), to));
    }
}

/// A list's changes of filter or order, as `Mailbox::reshape` sends them.
pub(super) type Reshaped = mpsc::UnboundedReceiver<(String, Option<String>)>;

/// The lists open, by their sidebar key.
#[derive(Default)]
pub(super) struct Mailboxes {
    open: Mutex<HashMap<String, Weak<Mailbox>>>,
}

impl Mailboxes {
    /// The list of the sidebar row `key`, read now if no app has it open.
    pub(super) fn open(&self, inner: &Arc<Inner>, key: &str) -> Arc<Mailbox> {
        self.open_with(key, |sender, asked, reshaped| tokio::spawn(keep(Arc::downgrade(inner), key.to_owned(), sender, asked, reshaped)).abort_handle())
    }

    /// The list kept by `key` (a sidebar row's, or a search's: `remote::search::list_key`), kept by the task `start`
    /// makes if no app has it open.
    pub(super) fn open_with(
        &self,
        key: &str,
        start: impl FnOnce(watch::Sender<Arc<State>>, mpsc::UnboundedReceiver<()>, Reshaped) -> tokio::task::AbortHandle,
    ) -> Arc<Mailbox> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|_, kept| kept.strong_count() > 0);
        if let Some(kept) = open.get(key).and_then(Weak::upgrade) {
            return kept;
        }
        let (sender, current) = watch::channel(Arc::new(State::default()));
        let (more, asked) = mpsc::unbounded_channel();
        let (shaped, reshaped) = mpsc::unbounded_channel();
        let task = start(sender, asked, reshaped);
        let made = Arc::new(Mailbox { current, more, shaped, task });
        open.insert(key.to_owned(), Arc::downgrade(&made));
        made
    }

    /// Every list open now, as it stands.
    pub(super) fn states(&self) -> Vec<Arc<State>> {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.values().filter_map(Weak::upgrade).map(|mailbox| Arc::clone(&mailbox.current.borrow())).collect()
    }
}

/// The open accounts served now, with their places read from the store.
pub(super) async fn accounts_now(served: &[Served]) -> Vec<(String, String, Places, Arc<OpenAccount>)> {
    let mut now = Vec::new();
    for served in served {
        let Some(open) = &served.open else { continue };
        match open.places().await {
            Ok(places) => now.push((served.account.user_id.clone(), served.label.clone(), places, Arc::clone(open))),
            Err(error) => tracing::warn!(%error, "an account's places could not be read from the store"),
        }
    }
    now
}

/// Rings once for every change of an open account's contacts, for as long as it is held: its watchers stop with it.
struct CardRing {
    rung: Arc<Notify>,
    watchers: Vec<tokio::task::AbortHandle>,
}

impl CardRing {
    fn of(accounts: &[Arc<OpenAccount>]) -> Self {
        let rung = Arc::new(Notify::new());
        let watchers = accounts
            .iter()
            .map(|account| {
                let (account, rung) = (Arc::clone(account), Arc::clone(&rung));
                tokio::spawn(async move {
                    let Ok(mut watch) = account.watch_contacts().await else { return };
                    while watch.next().await {
                        rung.notify_one();
                    }
                })
                .abort_handle()
            })
            .collect();
        Self { rung, watchers }
    }
}

impl Drop for CardRing {
    fn drop(&mut self) {
        for watcher in &self.watchers {
            watcher.abort();
        }
    }
}

/// How long after a card changes the names are read again, once for a burst (GNOME's `card_names::SETTLE`).
const CARDS_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);

/// The cards' names of `accounts` as the person's Save Contacts In reads them.
async fn read_cards(accounts: &[Arc<OpenAccount>], data: Option<&std::path::Path>) -> Arc<crate::card_names::CardNames> {
    let save_in = data.and_then(|data| Preferences::load(&data.join(crate::preferences::FILE)).save_contacts_in);
    Arc::new(crate::card_names::CardNames::read(accounts).await.with_save_in(save_in))
}

/// The count the subtitle names for the places `opened` shows: each place's own number in its account's store, summed.
/// Read from the store; it asks Proton nothing.
async fn count_of(opened: &[(Arc<OpenAccount>, u64)]) -> u64 {
    fn find(places: &[crate::places::Place], id: u64) -> Option<u64> {
        places.iter().find_map(|place| if place.id == id { Some(place.count) } else { find(&place.children, id) })
    }
    let mut total = 0;
    for (open, place) in opened {
        let Ok(places) = open.places().await else { continue };
        let all = [places.system.as_slice(), places.folders.as_slice(), places.labels.as_slice()].concat();
        total += find(&all, *place).unwrap_or(0);
    }
    total
}

/// Keeps the list of `key` current: opened when it is first asked for and again when the accounts served change, fed
/// by the core's `Feed`.
async fn keep(
    inner: Weak<Inner>,
    key: String,
    sender: watch::Sender<Arc<State>>,
    mut asked: mpsc::UnboundedReceiver<()>,
    mut reshaped: Reshaped,
) {
    let Some(mut accounts) = inner.upgrade().map(|inner| inner.accounts.subscribe()) else { return };
    let mut named = Named::new();
    loop {
        let served = Arc::clone(&accounts.borrow_and_update());
        let data = inner.upgrade().and_then(|inner| inner.serving.data.clone());
        let now = accounts_now(&served).await;
        let listed: Vec<(String, String, Places)> =
            now.iter().map(|(user, label, places, _)| (user.clone(), label.clone(), places.clone())).collect();
        let Some(opening) = opening(&key, &listed) else {
            sender.send_replace(Arc::new(State { missing: true, answered: true, ..State::default() }));
            if accounts.changed().await.is_err() {
                return;
            }
            continue;
        };
        let saved = crate::list_views::Shapes::load(data.as_deref()).get(&key);
        // One account's mail alone, where the filter asks it of a merged place.
        let shown: Vec<(String, u64)> = opening
            .places
            .iter()
            .filter(|(user, _)| saved.account.as_ref().is_none_or(|only| only == user))
            .cloned()
            .collect();
        let shown = if shown.is_empty() { opening.places.clone() } else { shown };
        let merged = shown.len() > 1;
        let mut state = State { opening: opening.clone(), saved: saved.clone(), ..State::default() };
        state.choosable = opening
            .places
            .iter()
            .filter_map(|(user, _)| now.iter().find(|(known, ..)| known == user).map(|(user, label, ..)| (user.clone(), label.clone())))
            .collect();
        let cards_of: Vec<Arc<OpenAccount>> = now.iter().map(|(.., open)| Arc::clone(open)).collect();
        state.cards = read_cards(&cards_of, data.as_deref()).await;
        let ring = CardRing::of(&cards_of);
        for (user, place) in &shown {
            let Some((_, label, _, open)) = now.iter().find(|(known, ..)| known == user) else { continue };
            state.users.push(user.clone());
            state.names.push(merged.then(|| label.clone()));
            state.tints.push(served.iter().find(|served| &served.account.user_id == user).and_then(|served| served.tint).map(crate::account_names::Tint::hex));
            state.opened.push((Arc::clone(open), *place));
        }
        state.count = count_of(&state.opened).await;
        sender.send_replace(Arc::new(state.clone()));
        // Every account's view at once, the same first page each, asked together, as GNOME's list does.
        let opened = futures::future::join_all(
            state.opened.iter().map(|(open, place)| open.open_shaped(*place, mail_window::PAGE, saved.shape)),
        )
        .await;
        let views = match opened.into_iter().collect::<Result<Vec<_>, _>>() {
            Ok(views) => views,
            Err(error) => {
                state.failed = Some(format!("The mailbox could not open: {error}"));
                state.answered = true;
                sender.send_replace(Arc::new(state));
                if accounts.changed().await.is_err() {
                    return;
                }
                continue;
            }
        };
        let woken = Arc::new(Notify::new());
        let wake = Arc::clone(&woken);
        let feed = Feed::new(MergedView::shaped(views, saved.shape), move || wake.notify_one());
        let spinner = tokio::time::sleep(mail_window::SPINNER_AFTER);
        tokio::pin!(spinner);
        // "Updating…" while the list asks Proton for its first page over rows the store held.
        let mut list_updating = crate::states::ListUpdating::default();
        let mut reading = None;
        loop {
            tokio::select! {
                () = woken.notified() => {
                    let taken = feed.take();
                    match (list_updating.follow(taken.asking, taken.count), reading.is_some()) {
                        (true, false) => reading = inner.upgrade().map(|inner| inner.updating.reading(cera_wire::hello::App::Mail)),
                        (false, true) => reading = None,
                        _ => {}
                    }
                    state.rows = feed.rows();
                    name_invites(&mut state, &mut named).await;
                    state.complete = taken.complete;
                    state.partial = taken.partial;
                    state.held = taken.held;
                    state.late = taken.late;
                    state.count = count_of(&state.opened).await;
                    for failed in &taken.failed {
                        if let Some((open, _)) = state.opened.get(failed.account) {
                            open.note(&failed.error);
                        }
                    }
                    if !state.rows.is_empty() || state.complete {
                        state.answered = true;
                    }
                    sender.send_replace(Arc::new(state.clone()));
                    // A list shorter than a page asks for more until the place has no more to give.
                    if mail_window::fills_its_page(state.rows.len(), state.complete, taken.asking) {
                        feed.more();
                    }
                }
                () = ring.rung.notified() => {
                    // A card changed: the names read again once the burst has settled, from the stores.
                    tokio::time::sleep(CARDS_SETTLE).await;
                    let read = read_cards(&cards_of, data.as_deref()).await;
                    if *read != *state.cards {
                        state.cards = read;
                        sender.send_replace(Arc::new(state.clone()));
                    }
                }
                () = &mut spinner, if !state.answered && !state.slow => {
                    state.slow = true;
                    sender.send_replace(Arc::new(state.clone()));
                }
                more = asked.recv() => match more {
                    Some(()) => feed.more(),
                    None => return,
                },
                change = reshaped.recv() => {
                    let Some((command, to)) = change else { return };
                    // Kept for the mailbox, then the list opened anew in its new shape (GNOME's `reshape`).
                    if let Some(now) = crate::list_views::apply(&state.saved, &command, to.as_deref()) {
                        let mut shapes = crate::list_views::Shapes::load(data.as_deref());
                        shapes.set(&key, now);
                        break;
                    }
                }
                changed = accounts.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
            }
        }
    }
}

/// The act of No Results' "Search All Mailboxes": the window's own, the search asked again over every mailbox.
pub(crate) const SEARCH_ALL_MAILBOXES: &str = "search-all-mailboxes";

fn note(key: &str, kind: &str, title: Option<&str>, words: Option<String>) -> MailRow {
    MailRow::Note(NoteLine { key: key.to_owned(), kind: kind.to_owned(), title: title.map(str::to_owned), words, menu: Vec::new(), shaped: false, metrics: None, offers: Vec::new() })
}

/// The list's filter and sort menu (`list_views::menu`) as the wire has it: a heading for each section, a separator
/// between them.
fn shape_menu(saved: &Saved, accounts: &[(String, String)]) -> Vec<cera_wire::views::ShapeChoice> {
    use cera_wire::views::ShapeChoice;
    let mut lines = Vec::new();
    for (at, section) in crate::list_views::menu(saved, accounts).into_iter().enumerate() {
        if at > 0 {
            lines.push(ShapeChoice { separator: true, ..ShapeChoice::default() });
        }
        if let Some(heading) = section.heading {
            lines.push(ShapeChoice { title: heading.to_owned(), heading: true, ..ShapeChoice::default() });
        }
        for choice in section.items {
            lines.push(ShapeChoice { title: choice.words().to_owned(), command: choice.command.to_owned(), to: choice.to, checked: choice.checked, ..ShapeChoice::default() });
        }
    }
    lines
}

/// The list's rows for an app: its head, its notes and its messages; none until the store has answered or the
/// spinner's moment has passed, so an app is never sent an empty list that is not empty.
pub(super) fn rows(state: &State, clock: &Clock, preferences: &Preferences) -> Option<Vec<MailRow>> {
    if !state.answered && !state.slow {
        return None;
    }
    let mut rows = Vec::new();
    if state.missing {
        rows.push(note("empty", "empty", Some("No Mailbox"), Some("This mailbox is not in Cera any more.".to_owned())));
        return Some(rows);
    }
    let only = state.saved.account.as_ref().and_then(|only| {
        state.users.iter().position(|user| user == only).and_then(|at| state.names.get(at).cloned().flatten())
    });
    let shape = crate::list_views::words(&state.saved, only.as_deref());
    let whose = mail_window::list_subtitle(state.opening.subtitle.as_deref(), state.opening.kind, state.count, shape.as_deref());
    let mut head = note("head", "head", Some(&state.opening.title), (!whose.is_empty()).then_some(whose));
    if let MailRow::Note(line) = &mut head {
        line.menu = shape_menu(&state.saved, &state.choosable);
        line.shaped = !state.saved.is_default();
        line.metrics = Some(preferences.list_density.metrics());
    }
    rows.push(head);
    if let Some(failed) = &state.failed {
        rows.push(note("failed", "failed", None, Some(failed.clone())));
        return Some(rows);
    }
    let late: Vec<String> = state.late.iter().filter_map(|at| state.names.get(*at).cloned().flatten()).collect();
    if let Some(words) = mail_window::list_note(&late, state.partial, state.search.map(|search| search.note)) {
        rows.push(note("note", "note", None, Some(words)));
    }
    match ListState::of(state.rows.len(), state.complete, state.held) {
        ListState::Empty => {
            let listing = match state.search {
                Some(search) => Listing::Search { narrow: search.narrow },
                None => Listing::Place { filtered: !state.saved.is_default() },
            };
            let (title, words) = mail_window::empty_page(listing);
            let mut empty = note("empty", "empty", Some(title), words.map(str::to_owned));
            // A narrow search that found nothing offers the same search over every mailbox, as GNOME's page does.
            if let (Some(search), MailRow::Note(line)) = (state.search, &mut empty)
                && search.narrow
            {
                line.offers.push(cera_wire::messages::Offer {
                    title: crate::finding::SEARCH_ALL_MAILBOXES.to_owned(),
                    act: Some(SEARCH_ALL_MAILBOXES.to_owned()),
                    suggested: true,
                    ..cera_wire::messages::Offer::default()
                });
            }
            rows.push(empty);
        }
        ListState::Held(held) => {
            let (title, words) = crate::states::nothing_yet(held);
            rows.push(note("held", "held", Some(title), Some(words.to_owned())));
        }
        ListState::Loading => rows.push(note("loading", "loading", None, None)),
        ListState::Rows => {}
    }
    let now = jiff::Zoned::now();
    let names = &*state.cards;
    let recipients = state.names_recipients || mail_window::names_recipients(state.opening.kind);
    for feed in &state.rows {
        let Some(key) = state.key_of(feed) else { continue };
        let (Some(user), Some((_, place))) = (state.users.get(feed.account), state.opened.get(feed.account)) else { continue };
        let time = mail_window::row_time(feed.row.time, &now, &**clock);
        // Relaxed's line under the subject, where the store holds the body (`previews`); no other density draws one.
        let preview = if preferences.list_density.preview() > 0 { feed.preview.clone() } else { None };
        let mut words = mail_window::row_words(feed, names, Some(user), recipients, &time, preview.as_deref());
        // An invitation's mail says its event where the store names it, after the row's own words (`invite_names`).
        if let Some(name) = state.invites.get(&(feed.account, feed.row.id)) {
            let said = name.row_subject(&now, &|at: &jiff::Zoned| clock(at));
            words.spoken = words.spoken.replacen(&words.subject, &said, 1);
            words.subject = said;
        }
        let hover = if preferences.hover_actions {
            crate::hover::buttons(preferences.hover_choice, state.opening.kind, &feed.row)
                .into_iter()
                .map(|button| RowAct { title: button.title.to_owned(), command: button.command.to_owned() })
                .collect()
        } else {
            Vec::new()
        };
        let [leading, trailing] = mail_window::swipes(&feed.row, state.opening.kind);
        let act = |(title, command): (&str, &str)| RowAct { title: title.to_owned(), command: command.to_owned() };
        rows.push(MailRow::Message(MessageLine {
            key,
            account: user.clone(),
            id: feed.row.id,
            conversation: feed.row.conversation,
            place: *place,
            person: words.person,
            initials: if words.first.is_empty() { String::new() } else { crate::initials::initials(&crate::initials::avatar_name(&words.first)) },
            first: words.first,
            address: words.address,
            subject: words.subject,
            time,
            count: words.count,
            unread: feed.row.unread,
            starred: feed.row.starred,
            attachments: feed.row.attachments,
            chips: mail_window::chips(&feed.row.labels, preferences.list_density.chips_shown()).into_iter().map(|chip| Chip { name: chip.name, colour: chip.colour }).collect(),
            account_label: state.names.get(feed.account).cloned().flatten(),
            tint: state.tints.get(feed.account).copied().flatten().map(str::to_owned),
            hover,
            leading: Some(act(leading)),
            trailing: Some(act(trailing)),
            spoken: words.spoken,
            found: words.found.map(str::to_owned),
            preview,
        }));
    }
    Some(rows)
}

/// The commands of a selection that move its rows out of the list: the row after them is selected next.
pub(super) const MOVES: [&str; 5] = ["archive", "trash", "spam", "not-spam", "delete-forever"];

/// The commands that act on the list as a whole: its filter and order (`list_views::SHAPE_COMMANDS`, the menu bar's
/// and Go To's forms) and the steps from row to row.
pub(super) const ON_THE_LIST: [&str; 15] = [
    "show-unread",
    "show-starred",
    "show-attachments",
    "show-to-me",
    "clear-filter",
    "sort-date",
    "sort-sender",
    "sort-subject",
    "sort-size",
    "sort-unread",
    "next-message",
    "previous-message",
    "next-unread",
    "previous-unread",
    "filter",
];

/// Whether `name` steps through the list, and the way: forward, and to an unread row.
pub(super) fn step_of(name: &str) -> Option<(bool, bool)> {
    match name {
        "next-message" => Some((true, false)),
        "previous-message" => Some((false, false)),
        "next-unread" => Some((true, true)),
        "previous-unread" => Some((false, true)),
        _ => None,
    }
}

/// The commands the Mail list serves over the wire, on rows named by their keys.
pub(super) const ON_ROWS: [&str; 8] = ["archive", "trash", "spam", "not-spam", "mark-read", "mark-unread", "star", "unstar"];

/// What the rows `keys` selected in `state` can have done to them: the commands on, by the core's names (a verb with
/// an opposite by the way that applies), those a selection turns that are off now, the other way of each such verb
/// left out, and the rows' context menu.
pub(super) fn selection(state: &State, keys: &[String], can_undo: bool, favorites: usize) -> cera_wire::messages::Selection {
    let rows = rows_of(state, keys);
    let here = state.opening.kind;
    let mut context = context(state, &rows, can_undo);
    // The window alone knows how many Favorites the sidebar lists: Move to Favorite 1 to 9 apply to as many.
    context.favorites = favorites;
    selection_over(&rows, here, &context, false)
}

/// What `rows` in `here` can have done to them, as [`selection`] says it for a list's rows, or, for a viewer (one
/// message in a window of its own, `remote::conversation::viewer_selection`), only what a viewer has: no steps, filter
/// or order, no Favorites, no context menu, and not what `mail_window::allowed` leaves out of a viewer.
pub(super) fn selection_over(rows: &[FeedRow], here: Option<Kind>, context: &crate::commands::Context, viewer: bool) -> cera_wire::messages::Selection {
    use cera_wire::views::MenuItem;
    let window = mail_window::Window { viewer, ..mail_window::Window::default() };
    let menu = if viewer { Vec::new() } else { mail_window::mac_row_menu(mail_window::triage_menu(rows, here, context, false, true)) };
    // A verb that turns is on by the way that applies, its other way left out while rows are selected.
    let mut on: Vec<String> = Vec::new();
    let mut hidden: Vec<String> = Vec::new();
    let mut off: Vec<String> = Vec::new();
    for (name, enabled) in mail_window::commands_on(rows, here, context) {
        // A viewer has no list and no other window: what it leaves out is off.
        let enabled = enabled && mail_window::allowed(name, window);
        let (way, other) = match name {
            "read" => (mail_window::way_of("mark-read", rows, here), Some(["mark-read", "mark-unread"])),
            "star" => (mail_window::way_of("star", rows, here), Some(["star", "unstar"])),
            "spam" => (mail_window::way_of("spam", rows, here), Some(["spam", "not-spam"])),
            other => (other, None),
        };
        if enabled {
            on.push(way.to_owned());
        } else {
            off.extend(other.map_or_else(|| vec![way.to_owned()], |pair| pair.into_iter().map(str::to_owned).collect()));
        }
        if let (Some(pair), false) = (other, rows.is_empty()) {
            hidden.extend(pair.into_iter().filter(|name| *name != way).map(str::to_owned));
        }
    }
    // What acts on the list itself: its filter and order, and the steps between its rows, each on where it applies; and
    // Move to Favorite 1 to 9, on where the rows selected have a Favorite to go to.
    let to_favorites: Vec<String> = (1..=crate::favorites::KEYED).map(crate::favorites::move_command).collect();
    let list_commands: &[&str] = if viewer { &[] } else { &ON_THE_LIST };
    let to_favorites: &[String] = if viewer { &[] } else { &to_favorites };
    for name in list_commands.iter().copied().chain(to_favorites.iter().map(String::as_str)) {
        let applies = crate::commands::definition(name).is_some_and(|definition| (definition.applies)(context));
        if applies {
            on.push(name.to_owned());
        } else {
            off.push(name.to_owned());
        }
    }
    let mut items: Vec<MenuItem> = Vec::new();
    for part in menu {
        let mail_window::Part::Section(entries) = part else { continue };
        if !items.is_empty() {
            items.push(MenuItem { separator: true, ..MenuItem::default() });
        }
        for entry in entries {
            let key = crate::commands::definition(entry.command).and_then(|definition| definition.key(crate::commands::Platform::Mac));
            items.push(MenuItem {
                title: entry.title.to_owned(),
                key,
                command: Some(entry.command.to_owned()),
                served: crate::mac_menus::SERVED.contains(&entry.command),
                confirm: asks(entry.command, rows),
                ..MenuItem::default()
            });
        }
    }
    // A viewer draws no context menu: its menu holds only what its Message menu asks before it is sent.
    if viewer && on.iter().any(|name| name == DELETE_FOREVER) {
        let title = crate::commands::definition(DELETE_FOREVER).map_or(DELETE_FOREVER, |definition| definition.title);
        items.push(MenuItem { title: title.to_owned(), command: Some(DELETE_FOREVER.to_owned()), served: true, confirm: asks(DELETE_FOREVER, rows), ..MenuItem::default() });
    }
    // Several rows selected: the pane's title and the actions for all of them, as the core words them.
    let several = (rows.len() > 1).then(|| {
        let several = mail_window::several_selected(rows, here, context);
        let actions = several
            .actions
            .iter()
            .map(|entry| MenuItem {
                title: entry.title.to_owned(),
                key: crate::commands::definition(entry.command).and_then(|definition| definition.key(crate::commands::Platform::Mac)),
                command: Some(entry.command.to_owned()),
                served: crate::mac_menus::SERVED.contains(&entry.command),
                confirm: asks(entry.command, rows),
                ..MenuItem::default()
            })
            .collect();
        cera_wire::messages::SeveralSelected { title: several.title, actions }
    });
    cera_wire::messages::Selection { on, off, hidden, menu: items, several }
}

/// What the command `name` asks before it is sent on `rows`: Delete Forever's question, with how many it deletes.
pub(super) fn asks(name: &str, rows: &[FeedRow]) -> Option<cera_wire::messages::Question> {
    (name == DELETE_FOREVER).then(|| crate::triage::delete_question(rows.len(), !rows.is_empty() && rows.iter().all(|row| row.row.conversation)))
}

/// Delete Forever, by its name on the wire.
pub(super) const DELETE_FOREVER: &str = "delete-forever";

/// The rows of `keys` the list `state` holds, in the order of the keys.
pub(super) fn rows_of(state: &State, keys: &[String]) -> Vec<FeedRow> {
    keys.iter().filter_map(|key| state.row(key).cloned()).collect()
}

/// What the commands' "applies when" is decided over for `rows` selected in the list `state`, as GNOME's window fills
/// it in (`commands::Context`): what the window alone knows (a conversation shown, the dark style, the sidebar, the
/// Favorites) is the caller's to add.
pub(super) fn context(state: &State, rows: &[FeedRow], can_undo: bool) -> crate::commands::Context {
    crate::commands::Context {
        selected: rows.len(),
        unread: rows.iter().filter(|row| row.row.unread).count(),
        starred: rows.iter().filter(|row| row.row.starred).count(),
        place: state.opening.kind,
        shape: state.saved.shape,
        shaped: !state.saved.is_default(),
        can_undo,
        threads: !rows.is_empty() && rows.iter().all(|row| row.row.conversation),
        ..crate::commands::Context::default()
    }
}

/// The row to select once the rows `leaving` (keys) leave `state`'s list, as Settings' After Archiving or Deleting
/// says, and whether it is selected or only given the focus; none where none of them is listed or no row stays.
pub(super) fn follows(state: &State, leaving: &[String], after: crate::preferences::AfterMove) -> Option<(String, bool)> {
    let keys: Vec<String> = state.rows.iter().filter_map(|feed| state.key_of(feed)).collect();
    let indexes: Vec<usize> = (0..keys.len()).collect();
    let gone: Vec<usize> = keys.iter().enumerate().filter(|(_, key)| leaving.contains(key)).map(|(at, _)| at).collect();
    let (at, select) = crate::triage::follows(&indexes, &gone, after)?;
    Some((keys[at].clone(), select))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(id: u64, kind: Kind, name: &str, children: Vec<Place>) -> Place {
        Place { id, name: name.into(), kind, color: None, count: 0, children }
    }

    fn account(user: &str, label: &str, inbox: u64) -> (String, String, Places) {
        let places = Places {
            system: vec![place(inbox, Kind::Inbox, "Inbox", vec![]), place(7, Kind::Sent, "All Sent", vec![])],
            folders: vec![place(10, Kind::Folder, "Work", vec![place(11, Kind::Folder, "Clients", vec![])])],
            labels: vec![place(20, Kind::Label, "Later", vec![])],
            ..Places::default()
        };
        (user.into(), label.into(), places)
    }

    #[test]
    fn a_sidebar_row_opens_its_places_with_its_title_and_whose_it_is() {
        let one = [account("u1", "Work", 1)];
        assert_eq!(
            opening("all:inbox", &one),
            Some(Opening { title: "Inbox".into(), subtitle: None, kind: Some(Kind::Inbox), places: vec![("u1".into(), 1)] })
        );
        assert_eq!(opening("all:sent", &one).map(|opened| opened.title), Some("Sent".into()), "Cera's words, not Proton's stored All Sent");
        let two = [account("u1", "Work", 1), account("u2", "Home", 2)];
        let merged = opening("all:inbox", &two).expect("merged");
        assert_eq!((merged.subtitle.as_deref(), merged.places.len()), (Some("All Accounts"), 2));
        let alone = opening("all:inbox:u2", &two).expect("one account's");
        assert_eq!((alone.subtitle.as_deref(), alone.places), (Some("Home"), vec![("u2".into(), 2)]));
        let folder = opening("place:u1:11", &two).expect("a subfolder");
        assert_eq!((folder.title.as_str(), folder.kind, folder.subtitle.as_deref()), ("Clients", Some(Kind::Folder), Some("Work")));
        assert_eq!(opening("place:u1:20", &one).map(|opened| opened.kind), Some(Some(Kind::Label)));
        assert_eq!(opening("account:u1", &one), None, "a section opens no list");
        assert_eq!(opening("place:u9:11", &one), None);
        assert_eq!(opening("all:snoozed", &one), None, "a place no account has");
    }

    #[test]
    fn a_rows_key_names_its_account_place_and_kind() {
        let key = row_key("u1/x", 3, true, 42);
        assert_eq!(read_key(&key), Some(("u1/x", 3, true, 42)));
        assert_eq!(read_key(&row_key("u1", 3, false, 7)), Some(("u1", 3, false, 7)));
        assert_eq!(read_key("u1/3/x7"), None);
        assert_eq!(read_key("nonsense"), None);
    }

    #[test]
    fn no_results_of_a_narrow_search_offers_every_mailbox() {
        let clock: Clock = Arc::new(|_: &jiff::Zoned| String::new());
        let preferences = Preferences::default();
        let empty = |narrow: bool| {
            let search = super::super::search::Shown { narrow, note: crate::finding::CONTENT_NOTE };
            let state = State { answered: true, complete: true, search: Some(search), ..State::default() };
            rows(&state, &clock, &preferences)
                .expect("answered")
                .into_iter()
                .find_map(|row| match row {
                    MailRow::Note(note) if note.kind == "empty" => Some(note),
                    _ => None,
                })
                .expect("the empty page")
        };
        let narrow = empty(true);
        let offers: Vec<(&str, Option<&str>)> = narrow.offers.iter().map(|offer| (offer.title.as_str(), offer.act.as_deref())).collect();
        assert_eq!((narrow.title.as_deref(), offers), (Some("No Results"), vec![("Search All Mailboxes", Some(SEARCH_ALL_MAILBOXES))]));
        assert!(empty(false).offers.is_empty(), "every mailbox searched already: nothing to offer");
    }
}
