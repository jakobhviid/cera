//! **Mail's search served to the Mac's apps** (DESIGN.md, "Search"; Vox Nubis's `docs/palette.md`, "Message mode"):
//! the search field's suggestions as GNOME's field makes them (`linux/cera/src/search_field.rs`), on the same core
//! (`cera_core::finding`, `cera_core::searching`), and every result of a search as a list Mail's window draws as it
//! draws a place's (`View::MailSearch`, kept beside the places' lists in `remote::mailbox`).
//!
//! **The test** every list on Go To's engine must pass: from what is on the screen, can the person tell exactly what
//! Enter will do, without remembering anything done earlier in the list? So the first row, highlighted from the start,
//! is "Search Mail for “…”" (Return lists every result); a token's row adds the token in place of the words that found
//! it; a message's row opens that message. What is searched on this computer is gathered as the suggestions open
//! (rule 7), and what comes later (the content index's matches, Proton's) is only ever appended: nothing moves under
//! the highlight. Enter acts on the rows of the words in the field, never of words typed before them.
//!
//! **Requests:** opening and typing read the store alone; Proton is asked once per pause in the typing, one page per
//! account searched (`finding::Pacer`, `searching::ask`), and an answer had is given again rather than asked for, as
//! GNOME's field asks (`tests/core/guard.rs`, `the_macs_search_field_asks_what_gnomes_asks`). Enter on a message
//! Proton found that the store lacks fetches that one message. The results list asks what GNOME's asks (one page per
//! account, more as the person scrolls). One search field per window of a connection (`ToCore::Find`'s `field`), each
//! field's asks answered in the order they came.

use std::sync::Arc;
use std::time::Instant;

use cera_wire::frame::Frame;
use cera_wire::messages::{Find, FindAnswer, FromCore, Route, ScopeBar, SearchChip, SearchListing, Suggestions};
use cera_wire::views::{SearchQuery, SearchToken};
use jiff::Zoned;
use tokio::sync::{mpsc, watch};

use super::{Inner, Served};
use crate::card_names::CardNames;
use crate::core::OpenAccount;
use crate::finding::{self, Found, Gathered, Pace, Pacer, Period, Pick, Query, Said, Scope, Sources, Suggested, Token};
use crate::goto::order::Shown as ShownRow;
use crate::mail::MessageRow;
use crate::mail_window;
use crate::places::Places;
use crate::searching::{self, Merged, Part, Source};
use crate::views::feed::Feed;
use crate::views::live::MergedView;

/// A query as the wire carries it.
pub(super) fn wire_query(query: &Query) -> SearchQuery {
    SearchQuery { words: query.words.clone(), tokens: query.tokens.iter().map(wire_token).collect() }
}

fn wire_token(token: &Token) -> SearchToken {
    match token.clone() {
        Token::From { name, address } => SearchToken::From { name, address },
        Token::To { name, address } => SearchToken::To { name, address },
        Token::Subject(words) => SearchToken::Subject { words },
        Token::Folder { name } => SearchToken::Folder { name },
        Token::Label { name } => SearchToken::Label { name },
        Token::Attachments => SearchToken::Attachments,
        Token::Date(period) => SearchToken::Date { period: period.id() },
        Token::Account { user_id, name } => SearchToken::Account { user_id, name },
    }
}

/// A query the wire carried back, as the core gave it; a token the core does not know is left out.
pub(super) fn query_of(query: &SearchQuery) -> Query {
    let tokens = query
        .tokens
        .iter()
        .filter_map(|token| {
            Some(match token.clone() {
                SearchToken::From { name, address } => Token::From { name, address },
                SearchToken::To { name, address } => Token::To { name, address },
                SearchToken::Subject { words } => Token::Subject(words),
                SearchToken::Folder { name } => Token::Folder { name },
                SearchToken::Label { name } => Token::Label { name },
                SearchToken::Attachments => Token::Attachments,
                SearchToken::Date { period } => Token::Date(Period::of_id(&period)?),
                SearchToken::Account { user_id, name } => Token::Account { user_id, name },
            })
        })
        .collect();
    Query { words: query.words.clone(), tokens }
}

/// What a search list says beside its rows ([`super::mailbox::State::search`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shown {
    /// Searched in one place: No Results says so.
    pub(super) narrow: bool,
    /// What was searched: `finding::CONTENT_NOTE`, or `CONTENT_NOTE_ON` with the content index searched too.
    pub(super) note: &'static str,
}

/// An account a search covers: its place among those searched, its user ID and label, the account, its places, and
/// the place searched in it (none for every mailbox).
#[derive(Clone)]
struct Target {
    user_id: String,
    label: String,
    open: Arc<OpenAccount>,
    places: Places,
    place: Option<u64>,
}

impl Target {
    fn part(&self, at: usize, query: &Query) -> Option<Part> {
        Part::of(at, Arc::clone(&self.open), &self.user_id, &self.places, self.place, query)
    }

    fn searched(&self, query: &Query) -> Option<Option<u64>> {
        match finding::searched(query, &self.places, self.place) {
            finding::Searched::In(place) => Some(place),
            finding::Searched::Nowhere => None,
        }
    }
}

/// Where a search looks: in the sidebar row `scope` (its places, in the accounts it is of), or with none every mailbox
/// of every open account, as GNOME's window says (`MailWindow::search_targets`).
async fn targets(served: &[Served], scope: Option<&str>) -> (Vec<Target>, Scope) {
    let now = super::mailbox::accounts_now(served).await;
    let listed: Vec<(String, String, Places)> = now.iter().map(|(user, label, places, _)| (user.clone(), label.clone(), places.clone())).collect();
    let target = |user: &str, place: Option<u64>| {
        now.iter().find(|(known, ..)| known == user).map(|(user_id, label, places, open)| Target {
            user_id: user_id.clone(),
            label: label.clone(),
            open: Arc::clone(open),
            places: places.clone(),
            place,
        })
    };
    if let Some(key) = scope
        && let Some(opening) = super::mailbox::opening(key, &listed)
    {
        let accounts = opening.places.iter().filter_map(|(user, place)| target(user, Some(*place))).collect();
        let title = finding::scope_name(&opening.title, opening.subtitle.as_deref());
        return (accounts, Scope::Place { key: key.to_owned(), title });
    }
    (now.iter().filter_map(|(user, ..)| target(user, None)).collect(), Scope::All)
}

/// What the sidebar row `key` is (Sent, Drafts, ...), read from the accounts' places: nothing is asked of Proton.
async fn place_kind(served: &[Served], key: &str) -> Option<crate::places::Kind> {
    let now = super::mailbox::accounts_now(served).await;
    let listed: Vec<(String, String, Places)> = now.into_iter().map(|(user, label, places, _)| (user, label, places)).collect();
    super::mailbox::opening(key, &listed).and_then(|opening| opening.kind)
}

/// The name the scope's switch and the subtitle give the sidebar row `key`.
async fn place_name(served: &[Served], key: &str) -> Option<String> {
    let now = super::mailbox::accounts_now(served).await;
    let listed: Vec<(String, String, Places)> = now.into_iter().map(|(user, label, places, _)| (user, label, places)).collect();
    super::mailbox::opening(key, &listed).map(|opening| finding::scope_name(&opening.title, opening.subtitle.as_deref()))
}

/// Every result of `query` listed (DESIGN.md, "Search", Return): in the place `place` when `narrow` and no token names
/// the place, else every mailbox; the words over the results, the scope's switch, the sidebar's highlight.
async fn listing(served: &[Served], query: &Query, place: Option<&str>, narrow: bool) -> SearchListing {
    let named = query.names_place();
    let place_name = match place {
        Some(key) => place_name(served, key).await,
        None => None,
    };
    let scoped = (narrow && !named).then_some(place).flatten().filter(|_| place_name.is_some());
    let scope = match (scoped, &place_name) {
        (Some(key), Some(title)) => Scope::Place { key: key.to_owned(), title: title.clone() },
        _ => Scope::All,
    };
    let bar = (!named).then(|| ScopeBar {
        label: finding::SCOPE_LABEL.to_owned(),
        all: Scope::All.words().to_owned(),
        all_tip: finding::SCOPE_ALL_TIP.to_owned(),
        place: place_name.clone().unwrap_or_default(),
        place_tip: place_name.as_deref().map(finding::scope_place_tip).unwrap_or_default(),
        place_key: place.map(str::to_owned).unwrap_or_default(),
        narrow: scoped.is_some(),
    });
    SearchListing {
        query: wire_query(query),
        chips: chips(query),
        placeholder: finding::placeholder(query).to_owned(),
        scope: scoped.map(str::to_owned),
        title: finding::RESULTS_TITLE.to_owned(),
        subtitle: query.subtitle(&scope),
        bar,
        highlight: scoped.map(str::to_owned),
        narrows: !named,
    }
}

/// What a search list says it lists, in place of a sidebar row's key (`connection::Lists::places`): no row's.
pub(super) const LISTED: &str = "search";

/// The key a search list is kept by: the same question in the same place is one list for every app.
pub(super) fn list_key(query: &Query, scope: Option<&str>) -> String {
    format!("search:{}|{}", scope.unwrap_or(""), query.key())
}

/// Keeps the results of `query` in `scope` current, as GNOME's search list (`MessageList` with `Source::Search`): each
/// account searched opened through the SDK's search with this computer's matches beside it (`open_search`), merged
/// newest first with where each was found (`MergedView::found`), fed by the core's `Feed`; opened again when the
/// accounts served change.
pub(super) async fn keep(
    inner: std::sync::Weak<Inner>,
    query: Query,
    scope: Option<String>,
    sender: watch::Sender<Arc<super::mailbox::State>>,
    mut asked: mpsc::UnboundedReceiver<()>,
) {
    use super::mailbox::{Opening, State};
    let Some(mut accounts) = inner.upgrade().map(|inner| inner.accounts.subscribe()) else { return };
    loop {
        let served = Arc::clone(&accounts.borrow_and_update());
        let (targets, scope_now) = targets(&served, scope.as_deref()).await;
        let narrow = matches!(scope_now, Scope::Place { .. }) && !query.names_place();
        let searched: Vec<(&Target, Option<u64>)> = targets
            .iter()
            .filter(|target| query.account().is_none_or(|only| only == target.user_id))
            .filter_map(|target| target.searched(&query).map(|place| (target, place)))
            .collect();
        let several = served.iter().filter(|served| served.open.is_some()).count() > 1;
        // With Search Message Content on for an account searched, words alone are looked for in its index too.
        let mut note = finding::CONTENT_NOTE;
        if query.searches_index(&Zoned::now()) {
            for (target, _) in &searched {
                if target.open.searches_content().await {
                    note = finding::CONTENT_NOTE_ON;
                    break;
                }
            }
        }
        let scope_kind = match &scope_now {
            Scope::Place { key, .. } if narrow => place_kind(&served, key).await,
            _ => None,
        };
        let mut state = State {
            opening: Opening { title: finding::RESULTS_TITLE.to_owned(), subtitle: Some(query.subtitle(&scope_now)), kind: None, places: Vec::new() },
            names_recipients: crate::mail_window::search_names_recipients(narrow, scope_kind),
            search: Some(Shown { narrow, note }),
            ..State::default()
        };
        for (target, _) in &searched {
            state.users.push(target.user_id.clone());
            state.names.push(several.then(|| target.label.clone()));
            state.tints.push(served.iter().find(|served| served.account.user_id == target.user_id).and_then(|served| served.tint).map(crate::account_names::Tint::hex));
            // A search's rows are listed in no place: read in the place each is in.
            state.opened.push((Arc::clone(&target.open), 0));
        }
        sender.send_replace(Arc::new(state.clone()));
        let now = Zoned::now();
        let opened = futures::future::join_all(searched.iter().map(|(target, place)| target.open.open_search(&query, *place, mail_window::PAGE, &now))).await;
        let views = match opened.into_iter().collect::<Result<Vec<_>, _>>() {
            Ok(views) => views,
            Err(error) => {
                state.failed = Some(format!("The search could not open: {error}"));
                state.answered = true;
                sender.send_replace(Arc::new(state));
                if accounts.changed().await.is_err() {
                    return;
                }
                continue;
            }
        };
        let woken = Arc::new(tokio::sync::Notify::new());
        let wake = Arc::clone(&woken);
        let feed = Feed::new(MergedView::found(views), move || wake.notify_one());
        let spinner = tokio::time::sleep(mail_window::SPINNER_AFTER);
        tokio::pin!(spinner);
        if searched.is_empty() {
            state.complete = true;
            state.answered = true;
            sender.send_replace(Arc::new(state.clone()));
        }
        loop {
            tokio::select! {
                () = woken.notified() => {
                    let taken = feed.take();
                    state.rows = feed.rows();
                    state.complete = taken.complete;
                    state.partial = taken.partial;
                    state.held = taken.held;
                    state.late = taken.late;
                    for failed in &taken.failed {
                        if let Some((open, _)) = state.opened.get(failed.account) {
                            open.note(&failed.error);
                        }
                    }
                    if !state.rows.is_empty() || state.complete {
                        state.answered = true;
                    }
                    sender.send_replace(Arc::new(state.clone()));
                }
                () = &mut spinner, if !state.answered && !state.slow => {
                    state.slow = true;
                    sender.send_replace(Arc::new(state.clone()));
                }
                more = asked.recv() => match more {
                    Some(()) => feed.more(),
                    None => return,
                },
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

/// The search list of `query` in `scope`, read now if no app has it open.
pub(super) fn open_list(inner: &Arc<Inner>, query: &SearchQuery, scope: Option<&str>) -> Arc<super::mailbox::Mailbox> {
    let query = query_of(query);
    let key = list_key(&query, scope);
    let scope = scope.map(str::to_owned);
    // A search's list is not filtered or sorted by the list's commands: its order is the search's, newest first.
    inner.mailboxes.open_with(&key, |sender, asked, _reshaped| tokio::spawn(keep(Arc::downgrade(inner), query, scope, sender, asked)).abort_handle())
}

/// Proton's answer to one pause: each account's matches, or why it gave none.
type Answer = Arc<Vec<(usize, Result<Vec<Found>, Said>)>>;

/// The content index's matches for one query: each account's, by its place among the targets.
type Content = Vec<(usize, Vec<Found>)>;

/// What a search started in the background brought.
enum Brought {
    /// The content index's matches for the query of key `key`, each account's by its place among the targets.
    Content { key: String, content: Content },
    /// Proton's answer to question `number`.
    Proton { number: u64, answer: Answer },
}

/// One search field of a connection: a window's.
struct Field {
    inner: Arc<Inner>,
    /// The window the field is in: `mail`, or another app's for Go To's message mode.
    here: String,
    targets: Vec<Target>,
    scope: Scope,
    /// The sidebar row the Mail window shows, searched alone where `narrow`.
    place: Option<String>,
    narrow: bool,
    query: Query,
    /// What was gathered on this computer, and for which accounts and places.
    gathered: Option<(Vec<String>, Vec<Gathered>)>,
    pacer: Pacer<Answer>,
    content: Option<(String, Content)>,
    merged: Merged,
    suggested: Suggested,
    /// What Enter on each row shown does, and the rows as the wire carries them.
    picks: Vec<Pick>,
    rows: Vec<cera_wire::messages::GoToRow>,
    line: Option<Said>,
    names: Arc<CardNames>,
    open: bool,
    /// When the content index and Proton are due to be asked.
    content_due: Option<tokio::time::Instant>,
    proton_due: Option<tokio::time::Instant>,
    brought: mpsc::UnboundedSender<Brought>,
}

/// Serves the asks of one search field `id` of a connection (a window's), in the order they come, until the connection
/// closes.
pub(super) async fn session(inner: Arc<Inner>, id: u64, mut asked: mpsc::UnboundedReceiver<(u64, Find)>, out: mpsc::Sender<Frame>) {
    let (brought, mut bringing) = mpsc::unbounded_channel();
    let mut field = Field {
        inner,
        here: "mail".to_owned(),
        targets: Vec::new(),
        scope: Scope::All,
        place: None,
        narrow: false,
        query: Query::default(),
        gathered: None,
        pacer: Pacer::default(),
        content: None,
        merged: Merged::default(),
        suggested: Suggested::default(),
        picks: Vec::new(),
        rows: Vec::new(),
        line: None,
        names: Arc::new(CardNames::default()),
        open: false,
        content_due: None,
        proton_due: None,
        brought,
    };
    let far = || tokio::time::Instant::now() + std::time::Duration::from_secs(3600);
    loop {
        let content_due = field.content_due;
        let proton_due = field.proton_due;
        tokio::select! {
            next = asked.recv() => {
                let Some((ask, find)) = next else { return };
                let answer = field.answer(find).await;
                let Ok(frame) = Frame::of(&FromCore::Find { ask, answer }) else { continue };
                if out.send(frame).await.is_err() {
                    return;
                }
            }
            Some(brought) = bringing.recv() => {
                if field.take(brought)
                    && let Ok(frame) = Frame::of(&FromCore::Suggested { field: id, suggestions: field.suggestions() })
                    && out.send(frame).await.is_err()
                {
                    return;
                }
            }
            () = tokio::time::sleep_until(content_due.unwrap_or_else(far)), if content_due.is_some() => {
                field.content_due = None;
                field.read_content();
            }
            () = tokio::time::sleep_until(proton_due.unwrap_or_else(far)), if proton_due.is_some() => {
                field.proton_due = None;
                field.ask_proton();
            }
        }
    }
}

impl Field {
    async fn answer(&mut self, find: Find) -> FindAnswer {
        match find {
            Find::Open { query, place, narrow, here } => {
                self.here = here;
                self.place = place;
                self.narrow = narrow;
                self.query = query_of(&query);
                self.gathered = None;
                self.content = None;
                self.pacer = Pacer::default();
                self.open = true;
                self.retarget().await;
                self.changed().await
            }
            Find::Type { words } => {
                // Typed again after the suggestions closed (a list shown, a message opened): they open again, over
                // the window and the scope they were opened with.
                if !self.open {
                    self.open = true;
                    self.retarget().await;
                }
                self.query.words = words;
                self.changed().await
            }
            Find::Untoken { at } => {
                if !self.open {
                    self.open = true;
                    self.retarget().await;
                }
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                if at < self.query.tokens.len() {
                    self.query.tokens.remove(at);
                }
                self.changed().await
            }
            Find::Enter { words, shown_for, at } => self.enter(words, &shown_for, at).await,
            Find::List { query, place, narrow } => {
                let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
                self.query = query_of(&query);
                self.place = place;
                self.narrow = narrow;
                self.pacer.listed();
                self.open = false;
                self.gathered = None;
                FindAnswer::Listing(listing(&served, &self.query, self.place.as_deref(), self.narrow).await)
            }
            Find::Close => {
                self.open = false;
                self.pacer.listed();
                self.content_due = None;
                self.proton_due = None;
                self.picks.clear();
                self.rows.clear();
                FindAnswer::Closed
            }
        }
    }

    /// The accounts and the scope searched, for the sidebar row the field was opened over.
    async fn retarget(&mut self) {
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        let scope_key = self.place.clone().filter(|_| self.narrow);
        let (targets, scope) = targets(&served, scope_key.as_deref()).await;
        self.targets = targets;
        self.scope = scope;
        let opens: Vec<Arc<OpenAccount>> = served.iter().filter_map(|served| served.open.clone()).collect();
        self.names = Arc::new(CardNames::read(&opens).await);
    }

    /// What identifies what is gathered: each account and the place it is searched in for the query.
    fn gather_keys(&self) -> Vec<String> {
        self.targets.iter().map(|target| format!("{}:{:?}", target.user_id, target.searched(&self.query))).collect()
    }

    /// The field changed: what is searched on this computer gathered where it is of other places (rule 7), the rows
    /// for it at once, the content index a moment later, Proton once typing rests.
    async fn changed(&mut self) -> FindAnswer {
        if self.query.is_empty() {
            self.pacer.typed(&self.query, Instant::now());
            self.picks.clear();
            self.rows.clear();
            self.line = None;
            self.content_due = None;
            self.proton_due = None;
            return FindAnswer::Suggested(self.suggestions());
        }
        let keys = self.gather_keys();
        if self.gathered.as_ref().is_none_or(|(kept, _)| *kept != keys) {
            let mut gathered = Vec::new();
            for target in &self.targets {
                gathered.push(match target.searched(&self.query) {
                    Some(place) => target.open.gather(place).await.unwrap_or_default(),
                    None => Gathered::default(),
                });
            }
            self.gathered = Some((keys, gathered));
        }
        self.refill();
        if self.query.text().chars().count() >= 2 && self.content.as_ref().is_none_or(|(kept, _)| *kept != self.query.key()) {
            self.content_due = Some(tokio::time::Instant::now() + finding::CONTENT_REST);
        } else {
            self.content_due = None;
        }
        self.proton_due = None;
        match self.pacer.typed(&self.query, Instant::now()) {
            Pace::Short => self.line = Some(Said::TypeMore),
            Pace::Rest(wait) => {
                self.line = Some(Said::Searching);
                self.proton_due = Some(tokio::time::Instant::now() + wait);
            }
            Pace::Asking => self.line = Some(Said::Searching),
            Pace::Known(answer) => self.proton_answered(&answer),
        }
        FindAnswer::Suggested(self.suggestions())
    }

    /// The rows for the query from this computer, in place of what showed: the store's gathered messages, then the
    /// content index's matches read already.
    fn refill(&mut self) {
        let gathered = self.gathered.as_ref().map(|(_, gathered)| gathered.clone()).unwrap_or_default();
        let accounts: Vec<(String, String)> = self.targets.iter().map(|target| (target.user_id.clone(), target.label.clone())).collect();
        let places: Vec<Places> = self.targets.iter().map(|target| target.places.clone()).collect();
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &places, scope: &self.scope, names: &self.names };
        let mut suggested = finding::suggestions(&self.query, &sources, &Zoned::now());
        let mut merged = Merged::default();
        for (_, pick) in &suggested.rows {
            if let Some((account, found)) = found_of(pick) {
                merged.add(account, Source::ThisComputer, &[found]);
            }
        }
        if let Some((key, content)) = &self.content
            && *key == self.query.key()
        {
            for (at, found) in content {
                let added = merged.add(*at, Source::ThisComputer, found);
                let fresh: Vec<Found> = added.new.iter().map(|&hit| merged.hits()[hit].found.clone()).collect();
                let name = (accounts.len() > 1).then(|| accounts.get(*at).map(|(_, label)| label.as_str())).flatten();
                suggested.append(*at, &fresh, name);
            }
        }
        self.merged = merged;
        self.picks.clear();
        self.rows.clear();
        let rows = suggested.rows.clone();
        self.suggested = suggested;
        self.push_rows(rows);
    }

    /// Rows appended below those shown, worded as the card draws them: a message's second line with its time, its
    /// tooltip where it was found.
    fn push_rows(&mut self, rows: Vec<(crate::goto::Row, Pick)>) {
        let now = Zoned::now();
        let clock = Arc::clone(&self.inner.serving.clock);
        for (mut row, pick) in rows {
            if let (Some((account, message)), Some(detail)) = (message_of(&pick), row.detail.as_mut()) {
                let user_id = self.targets.get(account).map(|target| target.user_id.as_str());
                let sender = self.names.senders(user_id, message);
                let sender = if sender.is_empty() { message.from.clone() } else { sender };
                let time = mail_window::row_time(message.time, &now, &*clock);
                *detail = finding::with_time(detail, &sender, &time);
            }
            let origin = found_of(&pick).and_then(|(account, found)| self.merged.origin(account, found.row.id, found.remote.as_deref()));
            let shown = ShownRow { found: origin.map(searching::Origin::words), ..ShownRow::of(row) };
            self.rows.push(super::goto::wire_row(&shown));
            self.picks.push(pick);
        }
    }

    /// What `source` found for the `at`th account searched: the messages new to the rows appended below them, and a
    /// message shown already that this source found too says so in place.
    fn show_found(&mut self, at: usize, source: Source, found: &[Found]) {
        let added = self.merged.add(at, source, found);
        for &hit in &added.widened {
            let hit = self.merged.hits()[hit].clone();
            let position = self.picks.iter().position(|pick| found_of(pick).is_some_and(|(account, shown)| account == hit.account && same_message(&shown, &hit.found)));
            if let Some(position) = position {
                self.rows[position].found = Some(hit.origin.words().to_owned());
            }
        }
        let fresh: Vec<Found> = added.new.iter().map(|&hit| self.merged.hits()[hit].found.clone()).collect();
        let name = (self.targets.len() > 1).then(|| self.targets.get(at).map(|target| target.label.clone())).flatten();
        let late = self.suggested.append(at, &fresh, name.as_deref());
        self.push_rows(late);
    }

    /// The content index's matches for the query, from each searched account's store (no request).
    fn read_content(&mut self) {
        let key = self.query.key();
        if !self.open || self.query.text().chars().count() < 2 || self.content.as_ref().is_some_and(|(kept, _)| *kept == key) {
            return;
        }
        let parts: Vec<Part> = self.targets.iter().enumerate().filter_map(|(at, target)| target.part(at, &self.query)).collect();
        let (query, brought) = (self.query.clone(), self.brought.clone());
        tokio::spawn(async move {
            let content = searching::ask(&parts, Source::ThisComputer, &query, finding::ANSWER_WAIT, &Zoned::now()).await;
            let content = content.into_iter().filter_map(|(at, found)| found.ok().filter(|found| !found.is_empty()).map(|found| (at, found))).collect();
            let _ = brought.send(Brought::Content { key, content });
        });
    }

    /// Typing has rested: Proton is asked once, each account searched, unless the field has changed since.
    fn ask_proton(&mut self) {
        if !self.open {
            return;
        }
        let Some(number) = self.pacer.due(Instant::now()) else { return };
        let parts: Vec<Part> = self.targets.iter().enumerate().filter_map(|(at, target)| target.part(at, &self.query)).collect();
        let (query, brought) = (self.query.clone(), self.brought.clone());
        tokio::spawn(async move {
            let answer = searching::ask(&parts, Source::Proton, &query, finding::ANSWER_WAIT, &Zoned::now()).await;
            let _ = brought.send(Brought::Proton { number, answer: Arc::new(answer) });
        });
    }

    /// What came from the background, taken in: whether the rows or the line changed.
    fn take(&mut self, brought: Brought) -> bool {
        if !self.open {
            return false;
        }
        match brought {
            Brought::Content { key, content } => {
                if key != self.query.key() {
                    return false;
                }
                for (at, found) in &content {
                    self.show_found(*at, Source::ThisComputer, found);
                }
                self.content = Some((key, content));
                true
            }
            Brought::Proton { number, answer } => {
                if let Some(why) = finding::none_answered(&answer) {
                    if self.pacer.failed(number) {
                        self.line = Some(why);
                        return true;
                    }
                    return false;
                }
                match self.pacer.answered(number, Arc::clone(&answer)) {
                    Some(answer) => {
                        self.proton_answered(&answer);
                        true
                    }
                    None => false,
                }
            }
        }
    }

    /// Proton's answer for what the field asks: each account's matches appended below what shows.
    fn proton_answered(&mut self, answer: &Answer) {
        let mut failed = None;
        for (at, found) in answer.iter() {
            match found {
                Ok(found) => self.show_found(*at, Source::Proton, found),
                Err(why) => failed = Some(*why),
            }
        }
        let any = self.picks.iter().any(|pick| matches!(pick, Pick::Message { .. } | Pick::Remote { .. }));
        self.line = finding::said_after(failed, any);
    }

    fn suggestions(&self) -> Suggestions {
        Suggestions {
            shown_for: self.query.words.clone(),
            query: wire_query(&self.query),
            chips: chips(&self.query),
            placeholder: finding::placeholder(&self.query).to_owned(),
            rows: self.rows.clone(),
            line: self.line.map(|said| said.words().to_owned()),
        }
    }

    /// Enter on row `at` of the rows for `shown_for`, the field holding `words` (rule 7).
    async fn enter(&mut self, words: String, shown_for: &str, at: u32) -> FindAnswer {
        if !self.open {
            return FindAnswer::Refused { words: "The search field is not open.".to_owned() };
        }
        let at = if words == shown_for && words == self.query.words { usize::try_from(at).unwrap_or(usize::MAX) } else { 0 };
        if words != self.query.words {
            self.query.words = words;
            self.changed().await;
        }
        let Some(pick) = self.picks.get(at).cloned() else {
            // No suggestion shows (the words cleared): Return lists every result, as a search field's always does.
            return if self.query.is_empty() { FindAnswer::Suggested(self.suggestions()) } else { self.list().await };
        };
        match pick {
            Pick::Search => self.list().await,
            Pick::Token(token) => {
                self.query = self.query.with(token);
                self.changed().await
            }
            Pick::Message { account, row } => match self.targets.get(account) {
                Some(target) => self.opened(found_key(&target.user_id, row.id)),
                None => FindAnswer::Refused { words: "That is no longer here.".to_owned() },
            },
            Pick::Remote { account, remote, .. } => {
                let Some(target) = self.targets.get(account).cloned() else {
                    return FindAnswer::Refused { words: "That is no longer here.".to_owned() };
                };
                match target.open.found_message(&remote).await {
                    Ok(row) => self.opened(found_key(&target.user_id, row.id)),
                    Err(error) => FindAnswer::Refused { words: format!("The message could not open: {error}") },
                }
            }
        }
    }

    /// Every result listed: in Mail's window, the list there; from another app's, in Cera Mail.
    async fn list(&mut self) -> FindAnswer {
        self.pacer.listed();
        self.open = false;
        if self.here != "mail" {
            return FindAnswer::Show { route: Route::Search { query: wire_query(&self.query) } };
        }
        let served: Vec<Served> = self.inner.accounts.borrow().iter().cloned().collect();
        FindAnswer::Listing(listing(&served, &self.query, self.place.as_deref(), self.narrow).await)
    }

    /// A message found opens: in Mail's conversation pane here, from another app's window in Cera Mail.
    fn opened(&mut self, key: String) -> FindAnswer {
        self.pacer.listed();
        self.open = false;
        if self.here == "mail" { FindAnswer::Open { key } } else { FindAnswer::Show { route: Route::Found { key } } }
    }
}

/// The field's chips for the query's tokens: each token's words, and what its × says.
fn chips(query: &Query) -> Vec<SearchChip> {
    query.tokens.iter().map(|token| SearchChip { words: token.words(), remove: finding::remove_words(token) }).collect()
}

/// The key the conversation's pane opens a found message by: in no place, read in its conversation at it
/// (`remote::conversation`).
pub(super) fn found_key(user_id: &str, id: u64) -> String {
    super::mailbox::row_key(user_id, 0, false, id)
}

/// The message a row opens, with its account's place among those searched; none for another row.
fn found_of(pick: &Pick) -> Option<(usize, Found)> {
    match pick {
        Pick::Message { account, row } => Some((*account, Found { row: row.clone(), remote: None })),
        Pick::Remote { account, remote, row } => Some((*account, Found { row: row.clone(), remote: Some(remote.clone()) })),
        _ => None,
    }
}

fn message_of(pick: &Pick) -> Option<(usize, &MessageRow)> {
    match pick {
        Pick::Message { account, row } | Pick::Remote { account, row, .. } => Some((*account, row)),
        _ => None,
    }
}

/// Whether two of one account's messages found are the same: by store ID, or by Proton ID.
fn same_message(a: &Found, b: &Found) -> bool {
    (a.row.id != 0 && a.row.id == b.row.id) || (a.remote.is_some() && a.remote == b.remote)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_crosses_the_wire_and_back_as_it_was() {
        let query = Query {
            words: "budget".into(),
            tokens: vec![
                Token::From { name: "Anna".into(), address: "anna@example.org".into() },
                Token::Date(Period::LastWeek),
                Token::Date(Period::Year(2023)),
                Token::Folder { name: "Receipts".into() },
                Token::Attachments,
                Token::Account { user_id: "u1".into(), name: "Work".into() },
            ],
        };
        assert_eq!(query_of(&wire_query(&query)), query);
        let unknown = SearchQuery { words: String::new(), tokens: vec![SearchToken::Date { period: "someday".into() }] };
        assert!(query_of(&unknown).tokens.is_empty(), "a period the core does not know is left out");
    }

    #[test]
    fn the_same_question_in_the_same_place_is_one_list() {
        let query = Query::new("budget");
        assert_eq!(list_key(&query, None), list_key(&Query::new(" budget "), None));
        assert_ne!(list_key(&query, None), list_key(&query, Some("all:inbox")));
        assert_eq!(found_key("u1", 7), "u1/0/m7");
    }
}
