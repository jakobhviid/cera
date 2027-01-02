//! A conversation read over the wire (`View::Conversation`; docs/design/mac.md, 3.1; DESIGN.md, "The conversation"):
//! a mailbox row's thread opened as GNOME's pane opens it (`OpenAccount::thread`, asking Proton only where the store
//! lacks it), the messages of the place it is read in (`threads::in_place`), the newest and the newest unread open
//! (`threads::first_open`), followed in the store as it changes (`OpenAccount::watch_threads`, a read of the store at
//! each ring, never a request), read once for every app that has it open, and worded by `cera_core::reading`.
//!
//! What the view asks of its messages ([`answer`]) is the body, four at a time for the conversation
//! (`reading::BODIES_AT_ONCE`), its pictures (through Proton's proxy, kept for the run: `bodies::KeptPictures`), its
//! files, its headers and original, a link's judgement and a scheduled message's Edit…; only of a message the view
//! shows. The bodies that show are read as GNOME's pane reads them ([`Reads`]): once a body has shown for Mark Messages
//! as Read's delay, if it still shows then, those due together in one request, only those the store has unread.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cera_wire::invitation::{InvitationCard, Settled};
use cera_wire::messages::{
    BodyOffer, BodyShowing, BodyShown, FileCard, LinkOpening, NoticeShown, Offer, Question, ReadingAnswer, ReadingRequest,
};
use cera_wire::views::{MenuItem, MessageCard, Person, ReadingRow};
use tokio::sync::{Semaphore, oneshot, watch};

use super::{Clock, Inner, Served};
use crate::bodies::{Background, BySender, Showing};
use crate::card_names::CardNames;
use crate::calendar::{Shown, Telling};
use crate::core::OpenAccount;
use crate::invitation_card::{self, Drawn};
use crate::invitations::{InMessage, Invitation, When};
use crate::mail::{MailError, MessagePerson, MessageRow};
use crate::places::Kind;
use crate::preferences::Preferences;
use crate::reading;
use crate::threads::{self, FirstOpen, Seen, Stored};

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A conversation as it stands, before it is worded for an app.
#[derive(Clone, Default)]
pub(super) struct State {
    pub(super) user: String,
    pub(super) place: u64,
    pub(super) conversation: bool,
    /// Every message shown, those left out where it is read too (the left-out line's Show Messages).
    whole: bool,
    pub(super) open: Option<Arc<OpenAccount>>,
    /// The account's label and tint, where several accounts are open.
    label: Option<String>,
    tint: Option<&'static str>,
    kind: Option<Kind>,
    seen: Option<Seen>,
    /// Its messages, oldest first, those of the place it is read in.
    pub(super) messages: Vec<MessageRow>,
    left_out: usize,
    first: FirstOpen,
    /// Each message's recipients, its expiry, as the store has them.
    people: HashMap<u64, Vec<MessagePerson>>,
    expires: HashMap<u64, Option<u64>>,
    own: Vec<String>,
    names: Option<Arc<CardNames>>,
    answered: bool,
    slow: bool,
    gone: bool,
    failed: Option<(&'static str, String, bool)>,
    missing: bool,
}

impl State {
    /// Whether message `id` is one the view shows.
    pub(super) fn shows(&self, id: u64) -> bool {
        self.messages.iter().any(|message| message.id == id)
    }
}

/// A body's links that ask before they open, and whether its message is suspect (every link asks).
type Links = (Vec<(String, crate::links::Warning)>, bool);

/// One conversation read for every app that has it open: dropped with its last subscription.
pub(super) struct Conversation {
    pub(super) current: watch::Receiver<Arc<State>>,
    /// Its bodies' turns: four at once.
    pub(super) turns: Arc<Semaphore>,
    /// What it keeps between asks: the keys trusted (`conversation_more`).
    pub(super) kept: super::conversation_more::Kept,
    /// What each body shown said of its links (the warnings and whether the message is suspect), for a click.
    links: Mutex<HashMap<u64, Links>>,
    /// The answers held on a card, by the hold's number, until the view asks how each ended
    /// ([`ReadingRequest::InvitationSettle`]).
    settling: Mutex<HashMap<u64, oneshot::Receiver<Ended>>>,
    task: tokio::task::AbortHandle,
}

/// How an answer given on a card ended: the invitation as it then stood, and how.
struct Ended {
    invitation: Invitation,
    done: Result<Telling<()>, MailError>,
}

impl Drop for Conversation {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The conversations open, by their key and whether whole.
#[derive(Default)]
pub(super) struct Conversations {
    open: Mutex<HashMap<(String, bool), Weak<Conversation>>>,
}

impl Conversations {
    /// The conversation of the mailbox row `key`, read now if no app has it open.
    pub(super) fn open(&self, inner: &Arc<Inner>, key: &str, whole: bool) -> Arc<Conversation> {
        let mut open = locked(&self.open);
        open.retain(|_, kept| kept.strong_count() > 0);
        if let Some(kept) = open.get(&(key.to_owned(), whole)).and_then(Weak::upgrade) {
            return kept;
        }
        let (sender, current) = watch::channel(Arc::new(State::default()));
        let task = tokio::spawn(keep(Arc::downgrade(inner), key.to_owned(), whole, sender)).abort_handle();
        let made = Arc::new(Conversation {
            current,
            turns: Arc::new(Semaphore::new(reading::BODIES_AT_ONCE)),
            kept: super::conversation_more::Kept::default(),
            links: Mutex::default(),
            settling: Mutex::default(),
            task,
        });
        open.insert((key.to_owned(), whole), Arc::downgrade(&made));
        made
    }
}

/// Which of its messages a conversation shows where it is read: those of its place, as GNOME's pane has it.
fn seen_in(kind: Option<Kind>, conversation: bool) -> Seen {
    match kind {
        _ if !conversation => Seen::Whole,
        Some(Kind::Trash) => Seen::InTrash,
        Some(Kind::AllMail) | None => Seen::Whole,
        Some(_) => Seen::Elsewhere,
    }
}

async fn keep(inner: Weak<Inner>, key: String, whole: bool, sender: watch::Sender<Arc<State>>) {
    let Some((user, place, conversation, id)) = super::mailbox::read_key(&key).map(|(user, place, conversation, id)| (user.to_owned(), place, conversation, id))
    else {
        sender.send_replace(Arc::new(State { missing: true, answered: true, ..State::default() }));
        return;
    };
    let Some(served) = inner.upgrade().map(|inner| Arc::clone(&inner.accounts.borrow())) else { return };
    let opens: Vec<Arc<OpenAccount>> = served.iter().filter_map(|served| served.open.clone()).collect();
    let mine: Option<&Served> = served.iter().find(|served| served.account.user_id == user);
    let Some((mine, open)) = mine.and_then(|served| Some((served, Arc::clone(served.open.as_ref()?)))) else {
        sender.send_replace(Arc::new(State { user, missing: true, answered: true, ..State::default() }));
        return;
    };
    let several = opens.len() > 1;
    // A message found by a search (`remote::search::found_key`), listed in no place: read in its conversation at that
    // message, in the place it is in, as GNOME's window opens a result (`MailWindow::open_in_its_place`).
    let (place, conversation, id, at) = if place == 0 && !conversation {
        let thread = open.conversation_of(id).await.ok().flatten();
        match open.place_of(id, false).await {
            Ok(found) => match thread {
                Some(thread) => (found, true, thread, Some(id)),
                None => (found, false, id, None),
            },
            Err(_) => (place, conversation, id, None),
        }
    } else {
        (place, conversation, id, None)
    };
    let kind = match open.places().await {
        Ok(places) => super::mailbox::find(&places.system, place)
            .or_else(|| super::mailbox::find(&places.folders, place))
            .or_else(|| super::mailbox::find(&places.labels, place))
            .map(|found| found.kind),
        Err(_) => None,
    };
    let seen = seen_in(kind, conversation);
    let mut state = State {
        user: user.clone(),
        place,
        conversation,
        whole,
        open: Some(Arc::clone(&open)),
        label: several.then(|| mine.label.clone()),
        tint: if several { mine.tint.map(crate::account_names::Tint::hex) } else { None },
        kind,
        seen: Some(seen),
        own: open.own_addresses().await.unwrap_or_default(),
        names: Some(Arc::new(CardNames::read(&opens).await)),
        ..State::default()
    };
    sender.send_replace(Arc::new(state.clone()));
    // The store's rings from before the first reading, so a change that comes meanwhile is not missed.
    let watch = open.watch_threads().await.ok();
    let first = tokio::select! {
        read = async { if conversation { open.thread(id).await } else { stored(&open, id, false).await } } => read,
        () = tokio::time::sleep(crate::mail_window::SPINNER_AFTER) => {
            state.slow = true;
            sender.send_replace(Arc::new(state.clone()));
            if conversation { open.thread(id).await } else { stored(&open, id, false).await }
        }
    };
    state.answered = true;
    match first {
        Ok(messages) if !messages.is_empty() => {
            let (messages, left_out) = threads::in_place(messages, seen, whole);
            state.first = match at {
                Some(at) => threads::first_open_at(&messages, at),
                None => threads::first_open(&messages),
            };
            state.messages = messages;
            state.left_out = left_out;
            read_details(&open, &mut state).await;
        }
        Ok(_) | Err(MailError::Gone) => state.gone = true,
        Err(error) => {
            open.note(&error);
            state.failed = Some((reading::failed_title(&error), reading::open_words(&error), reading::retry_helps(&error)));
        }
    }
    sender.send_replace(Arc::new(state.clone()));
    let Some(mut watch) = watch else { return };
    while watch.next().await {
        match open.stored_thread(id, conversation).await {
            Ok(Stored::Gone) => state.gone = true,
            Ok(Stored::Messages(rows)) if rows.is_empty() => continue,
            Ok(Stored::Messages(rows)) => {
                let (messages, left_out) = threads::in_place(rows, seen, whole);
                state.gone = false;
                state.failed = None;
                // A message that arrives is folded; the first opening's choice stays as it was.
                state.messages = messages;
                state.left_out = left_out;
                read_details(&open, &mut state).await;
            }
            // A read of the store that failed is tried again at the next ring.
            Err(_) => continue,
        }
        sender.send_if_modified(|now| {
            let changed = now.messages != state.messages || now.gone != state.gone || now.left_out != state.left_out;
            if changed {
                *now = Arc::new(state.clone());
            }
            changed
        });
    }
}

/// One message alone, as the store has it (single-message mode).
async fn stored(open: &OpenAccount, id: u64, conversation: bool) -> Result<Vec<MessageRow>, MailError> {
    match open.stored_thread(id, conversation).await? {
        Stored::Messages(messages) => Ok(messages),
        Stored::Gone => Err(MailError::Gone),
    }
}

/// Each message's recipients and expiry not read yet: reads of the store, asking nothing.
async fn read_details(open: &OpenAccount, state: &mut State) {
    for message in &state.messages {
        if let std::collections::hash_map::Entry::Vacant(entry) = state.people.entry(message.id) {
            entry.insert(open.message_recipients(message.id).await.unwrap_or_default());
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = state.expires.entry(message.id) {
            entry.insert(open.message_expires(message.id).await.ok().flatten());
        }
    }
}

/// What the one message a viewer shows (a conversation in a window of its own, no list) can have done to it, the
/// viewer's commands on or off as GNOME's viewer sets them (`mail_window::commands_on`, less what
/// `mail_window::allowed` leaves out of a viewer), said to an app that asks with `ToCore::Select` on its conversation's
/// view. Read from the conversation as the store last gave it, so a mark read or a move out of a place is in the next
/// answer; asks nothing of Proton. A conversation deleted, not read yet or not read at all has no row: every command off.
pub(super) fn viewer_selection(state: &State, can_undo: bool) -> cera_wire::messages::Selection {
    let rows = viewer_rows(state);
    let context = crate::commands::Context {
        selected: rows.len(),
        unread: rows.iter().filter(|row| row.row.unread).count(),
        starred: rows.iter().filter(|row| row.row.starred).count(),
        place: state.kind,
        can_undo,
        threads: !rows.is_empty() && state.conversation,
        conversation: !rows.is_empty(),
        viewer: true,
        ..crate::commands::Context::default()
    };
    super::mailbox::selection_over(&rows, state.kind, &context, true)
}

/// The row a viewer's commands act on: the conversation (or the message) as the store has it, a conversation unread
/// where any of its messages is and starred where any is, as Proton marks it; none once it is gone.
fn viewer_rows(state: &State) -> Vec<crate::views::feed::FeedRow> {
    if state.gone || state.missing || state.failed.is_some() {
        return Vec::new();
    }
    let Some(newest) = state.messages.last() else { return Vec::new() };
    let mut row = newest.clone();
    row.conversation = state.conversation;
    row.unread = state.messages.iter().any(|message| message.unread);
    row.starred = state.messages.iter().any(|message| message.starred);
    vec![crate::views::feed::FeedRow { account: 0, row, found: None, preview: None }]
}

/// The view's rows for an app: none until the store has answered or the spinner's moment has passed.
pub(super) fn rows(state: &State, clock: &Clock, preferences: &Preferences) -> Option<Vec<ReadingRow>> {
    if !state.answered && !state.slow {
        return None;
    }
    let note = |kind: &str, title: Option<&str>, words: Option<String>, offers: Vec<Offer>| ReadingRow {
        key: if kind == "left-out" { "left-out".to_owned() } else { "note".to_owned() },
        kind: kind.to_owned(),
        title: title.map(str::to_owned),
        words,
        offers,
        ..ReadingRow::default()
    };
    let offer = |title: &str, act: &str| Offer { title: title.to_owned(), act: Some(act.to_owned()), ..Offer::default() };
    let mut rows = Vec::new();
    let newest = state.messages.last();
    let subject = newest.map_or(String::new(), |message| message.subject.clone());
    rows.push(ReadingRow {
        key: "head".to_owned(),
        kind: "head".to_owned(),
        title: Some(if subject.is_empty() { crate::mail_window::NO_SUBJECT.to_owned() } else { subject }),
        words: state.label.clone(),
        zoom: Some(preferences.message_zoom),
        backgrounds: Some(backgrounds()),
        ..ReadingRow::default()
    });
    let gone = reading::gone(state.conversation, false);
    if state.missing {
        rows.push(note("gone", Some(gone.title), Some(gone.words.to_owned()), vec![offer(gone.way_out, "back")]));
        return Some(rows);
    }
    if !state.answered {
        rows.push(note("loading", None, None, Vec::new()));
        return Some(rows);
    }
    if let Some((title, words, retry)) = &state.failed {
        let offers = if *retry { vec![offer("Try Again", "try-again")] } else { Vec::new() };
        rows.push(note("failed", Some(title), Some(words.clone()), offers));
        return Some(rows);
    }
    if state.gone {
        if state.messages.is_empty() {
            rows.push(note("gone", Some(gone.title), Some(gone.words.to_owned()), vec![offer(gone.way_out, "back")]));
            return Some(rows);
        }
        rows.push(note("gone", None, Some(gone.banner.to_owned()), vec![offer(gone.way_out, "back")]));
    }
    if state.left_out > 0
        && let Some(seen) = state.seen
    {
        let (words, button) = reading::left_out_line(seen, state.whole);
        let act = if state.whole { "in-place" } else { "whole" };
        rows.push(note("left-out", None, Some(words.to_owned()), vec![offer(button, act)]));
    }
    let now = jiff::Zoned::now();
    let mut ordered: Vec<&MessageRow> = state.messages.iter().collect();
    if preferences.newest_first {
        ordered.reverse();
    }
    let folded: Vec<u64> = state.first.folded_unread.iter().copied().filter(|id| state.shows(*id)).collect();
    let mut more_put = false;
    for message in ordered {
        if !more_put && folded.contains(&message.id) {
            more_put = true;
            let unfolds: Vec<String> = state
                .messages
                .iter()
                .filter(|message| folded.contains(&message.id))
                .map(|message| super::mailbox::row_key(&state.user, state.place, false, message.id))
                .collect();
            rows.push(ReadingRow {
                key: "more".to_owned(),
                kind: "more".to_owned(),
                title: Some(reading::more_unread(unfolds.len())),
                spoken: Some(reading::MORE_UNREAD_SPOKEN.to_owned()),
                offers: vec![offer(&reading::more_unread(unfolds.len()), "unfold")],
                unfolds,
                ..ReadingRow::default()
            });
        }
        let card = card(state, message, &now, clock, &folded);
        rows.push(ReadingRow { key: card.key.clone(), kind: "message".to_owned(), message: Some(card), ..ReadingRow::default() });
    }
    Some(rows)
}

/// The switcher of a message's background: its tooltip and its three choices (`bodies::Background`).
fn backgrounds() -> cera_wire::views::Backgrounds {
    cera_wire::views::Backgrounds {
        tooltip: crate::bodies::BACKGROUND_TIP.to_owned(),
        choices: Background::ALL
            .into_iter()
            .map(|choice| cera_wire::views::BackgroundChoice { key: choice.key().to_owned(), title: choice.title().to_owned() })
            .collect(),
    }
}

/// A message's card.
fn card(state: &State, message: &MessageRow, now: &jiff::Zoned, clock: &Clock, folded: &[u64]) -> MessageCard {
    let names = state.names.clone().unwrap_or_default();
    let user = Some(state.user.as_str());
    let named = names.name(user, &message.from_name, &message.from);
    let sender = if named.is_empty() { message.from.clone() } else { named.clone() };
    let empty = Vec::new();
    let recipients = state.people.get(&message.id).unwrap_or(&empty);
    let shown: Vec<String> = recipients
        .iter()
        .map(|person| {
            let name = names.name(user, &person.name, &person.address);
            if name.is_empty() { person.address.clone() } else { name }
        })
        .collect();
    let mut people = vec![Person { name: sender.clone(), address: message.from.clone(), role: "from".to_owned() }];
    people.extend(recipients.iter().zip(&shown).map(|(person, name)| Person {
        name: name.clone(),
        address: person.address.clone(),
        role: "to".to_owned(),
    }));
    let time = reading::head_time(message.time, now, &**clock);
    let key = super::mailbox::row_key(&state.user, state.place, false, message.id);
    let item = |name: &str, act: Option<&str>, served: bool| {
        let definition = crate::commands::definition(name);
        MenuItem {
            title: definition.map_or(name, |definition| definition.title).to_owned(),
            key: definition.and_then(|definition| definition.key(crate::commands::Platform::Mac)),
            command: act.is_none().then(|| name.to_owned()),
            act: act.map(str::to_owned),
            served,
            ..MenuItem::default()
        }
    };
    let answers = if message.draft {
        Vec::new()
    } else {
        // Reply, Reply All and Forward open the window's composer on this message (10C).
        ["reply", "reply-all", "forward"].into_iter().map(|name| item(name, None, true)).collect()
    };
    let mut menu: Vec<MenuItem> = Vec::new();
    for name in MESSAGE_OWN {
        let name = match name {
            "mark-read" if !message.unread => "mark-unread",
            "mark-read" => "mark-read",
            "delete-forever" if !crate::triage::deletes_forever(state.kind) => continue,
            other => other,
        };
        // Move to… and Label As… open Go To's card at their picker on this message alone (MC); Delete Forever… asks
        // first, of this one message.
        let served = super::mailbox::ON_ROWS.contains(&name) || matches!(name, "move-to" | "label-as" | super::mailbox::DELETE_FOREVER);
        let confirm = (name == super::mailbox::DELETE_FOREVER).then(|| crate::triage::delete_question(1, false));
        menu.push(MenuItem { confirm, ..item(name, None, served) });
    }
    menu.push(MenuItem { separator: true, ..MenuItem::default() });
    // Its tools, those the Mac's window serves on (Show Headers and Show Original read the store), the others dimmed.
    for name in crate::mail_window::MESSAGE_TOOLS {
        let served = crate::mac_menus::SERVED.contains(&name);
        menu.push(item(name, served.then_some(name), served));
    }
    // The shield's popover, where GNOME's menu has Show Trackers and Cleaned Links.
    menu.push(MenuItem {
        title: crate::one_list::BodyAct::Trackers.title().to_owned(),
        act: Some(crate::one_list::BodyAct::Trackers.key().to_owned()),
        served: true,
        ..MenuItem::default()
    });
    let others = crate::mail::has_others_to_reply_to(&message.from, &message.recipients, &state.own);
    MessageCard {
        key,
        account: state.user.clone(),
        id: message.id,
        initials: crate::initials::initials(&sender),
        try_again: "Try Again".to_owned(),
        address: (!named.is_empty()).then(|| message.from.clone()),
        recipients: reading::recipients_line(&shown),
        people,
        subject: message.subject.clone(),
        spoken: reading::head_words(&sender, &message.subject, &time),
        sender,
        time,
        unread: message.unread,
        starred: message.starred,
        draft: message.draft,
        opens: state.first.open.contains(&message.id),
        newest: state.messages.last().is_some_and(|newest| newest.id == message.id),
        folded_unread: folded.contains(&message.id),
        account_label: state.label.clone(),
        tint: state.tint.map(str::to_owned),
        reply_all_off: (!others && !message.draft).then(|| reading::NO_ONE_ELSE.to_owned()),
        answers,
        menu,
        kept_in: state.expires.get(&message.id).copied().flatten().map(|until| reading::expiring_drag(&reading::long_time(until, now, &**clock), false)),
    }
}

/// A message's own actions in its "…" menu, on it alone, in the one order (DESIGN.md, "A message's own actions").
const MESSAGE_OWN: [&str; 6] = ["mark-read", "move-to", "label-as", "archive", "trash", "delete-forever"];


/// The answer to a reading request on `conversation`, with what it carries in the frame's tail.
pub(super) async fn answer(inner: &Inner, conversation: &Conversation, request: ReadingRequest) -> (ReadingAnswer, Vec<u8>) {
    let refused = |words: String, retry: bool| (ReadingAnswer::Refused { words, retry }, Vec::new());
    let state = Arc::clone(&conversation.current.borrow());
    let message = request.message();
    let (Some(open), true) = (state.open.clone(), state.shows(message)) else {
        return refused("This message is not in the conversation shown.".to_owned(), false);
    };
    let preferences = super::settings::preferences(inner);
    match request {
        ReadingRequest::Body { showing, .. } => {
            let from = state.messages.iter().find(|row| row.id == message).map(|row| row.from.clone()).unwrap_or_default();
            let remembered = inner
                .serving
                .data
                .as_deref()
                .map_or_else(BySender::default, |data| BySender::load(&data.join(crate::bodies::BACKGROUNDS_FILE)))
                .get(&from);
            let asked = showing_of(&showing, remembered, preferences.message_backgrounds);
            let opened = {
                let Ok(_turn) = conversation.turns.acquire().await else { return refused(String::new(), false) };
                open.open(message, asked).await
            };
            let opened = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    open.note(&error);
                    return refused(reading::body_failed(&error), reading::retry_helps(&error));
                }
            };
            locked(&conversation.links).insert(message, (opened.link_warnings.clone(), opened.suspect));
            let now = jiff::Zoned::now();
            let clock = Arc::clone(&inner.serving.clock);
            let at = |seconds: u64| reading::long_time(seconds, &now, &*clock);
            let lines = crate::bodies::notice_lines(&opened.notices)
                .iter()
                .map(|line| {
                    let (words, acts) = reading::line_words(line, &at);
                    NoticeShown { words, offers: acts.into_iter().map(|act| notice_offer(act, &showing)).collect() }
                })
                .collect();
            let quote = opened.quote.then(|| {
                let shown = !opened.quote_hidden;
                BodyOffer {
                    title: reading::quote_words(shown).to_owned(),
                    act: if shown { "hide-quote" } else { "show-quote" }.to_owned(),
                    showing: Some(BodyShowing { quote: !shown, ..showing.clone() }),
                    ..BodyOffer::default()
                }
            });
            let files = open.message_files(message).await.unwrap_or_default();
            let cards: Vec<FileCard> = crate::files::cards(&files)
                .into_iter()
                .map(|file| {
                    let size = crate::drafts::size_words(file.size);
                    FileCard {
                        id: file.id,
                        name: file.name.clone(),
                        mime: file.mime.clone(),
                        spoken: reading::file_spoken(&file.name, &size),
                        tooltip: reading::file_tooltip(&file.name, &size, reading::QUICK_LOOK),
                        save: reading::OPEN_RISKY.3.to_owned(),
                        open: reading::open_file_words(&file.name).to_owned(),
                        size,
                    }
                })
                .collect();
            let on_window = opened.on_window();
            let colours = showing.link_light.as_deref().and_then(rgb).zip(showing.link_dark.as_deref().and_then(rgb));
            let html = match colours {
                Some((light, dark)) if on_window => crate::backgrounds::window_links(&opened.html, light, dark),
                _ => opened.html.clone(),
            };
            let body = BodyShown {
                lines,
                quote,
                light: opened.light,
                on_window,
                background: asked.background.key().to_owned(),
                files_title: (!cards.is_empty()).then(|| reading::files_title(cards.len())),
                save_all: (cards.len() > 1).then(|| reading::SAVE_ALL.0.to_owned()),
                files: cards,
            };
            (ReadingAnswer::Body { body }, html.into_bytes())
        }
        ReadingRequest::Picture { url, .. } => match open.picture(message, &url).await {
            Ok(picture) => {
                let name = open.picture_name(message, &url).await;
                (ReadingAnswer::Picture { mime: picture.mime, name }, picture.data)
            }
            Err(error) => refused(error.to_string(), false),
        },
        ReadingRequest::File { file, preview, .. } => {
            let files = open.message_files(message).await.unwrap_or_default();
            let Some(found) = files.iter().find(|known| known.id == file) else {
                return refused("This file is not in the message.".to_owned(), false);
            };
            if preview && found.size > crate::files::PREVIEW_BYTES {
                // Too large to look at: not fetched for it; Open and Save take any size.
                let (title, words) = crate::files::too_large_words(&found.name);
                return refused(format!("{title}. {words}"), false);
            }
            // Decrypted into memory and handed over in the frame's tail: the SDK's decrypted copy on disk
            // (`message_file`) is refused in the Mac core's sandbox ("Operation not permitted"), and the app keeps its
            // own copy for Quick Look.
            match open.message_file_data(file).await {
                Ok(bytes) => {
                    let asks = crate::files::risk(&found.name, &bytes).map(|risk| {
                        let (title, cancel, confirm, _) = reading::OPEN_RISKY;
                        Question { title: title.to_owned(), words: risk.words(&found.name), confirm: confirm.to_owned(), cancel: cancel.to_owned(), destructive: false }
                    });
                    let name = crate::files::safe_name(&found.name);
                    (ReadingAnswer::File { name, mime: found.mime.clone(), asks }, bytes)
                }
                Err(error) => {
                    open.note(&error);
                    refused(format!("{} could not be opened: {}", found.name, crate::sending::flights::words(&error)), reading::retry_helps(&error))
                }
            }
        }
        ReadingRequest::Text { original, .. } => {
            let read = if original { open.message_original(message).await } else { open.message_headers(message).await };
            let title = if original { "Original" } else { "Headers" };
            match read {
                Ok(text) => {
                    let (shown, cut) = reading::cut(&text, reading::MOST_SHOWN);
                    let mut shown = shown.to_owned();
                    if cut {
                        shown.push_str(reading::CUT_NOTE);
                    }
                    (ReadingAnswer::Text { title: title.to_owned() }, shown.into_bytes())
                }
                Err(error) => refused(format!("The {} could not be read: {}", title.to_lowercase(), crate::sending::flights::words(&error)), false),
            }
        }
        ReadingRequest::Link { href, .. } => {
            let (warnings, suspect) = locked(&conversation.links).get(&message).cloned().unwrap_or_default();
            // A link that opens at once goes by the core's route for Proton Meet links (`crate::meet::route`).
            let opening = super::meet::in_body(inner, link_opening(&href, &warnings, suspect, preferences.ask_links));
            (ReadingAnswer::Link { opening }, Vec::new())
        }
        ReadingRequest::Unsubscribe { .. } => {
            let done = match open.unsubscribe(message).await {
                Ok(pending) => pending.done(std::time::Duration::from_secs(60)).await,
                Err(error) => Err(error),
            };
            match done {
                Ok(()) => (ReadingAnswer::Done { said: Some(reading::UNSUBSCRIBED.to_owned()) }, Vec::new()),
                Err(error) => {
                    open.note(&error);
                    refused(reading::unsubscribe_failed(&error), false)
                }
            }
        }
        ReadingRequest::ReadReceipt { .. } => match open.send_read_receipt(message).await {
            Ok(()) => (ReadingAnswer::Done { said: Some(crate::read_receipt::SENT.to_owned()) }, Vec::new()),
            Err(error) => {
                open.note(&error);
                refused(crate::read_receipt::failed(&error), reading::retry_helps(&error))
            }
        },
        // The person inspector's lists: every open account's store read, no request, as the Contacts card reads them.
        ReadingRequest::PersonLists { address, .. } => {
            let lists_from: Vec<crate::one_list::people::Labelled> = {
                let accounts = inner.accounts.borrow();
                let several = accounts.iter().filter(|served| served.open.is_some()).count() > 1;
                accounts.iter().filter_map(|served| served.open.clone().map(|open| (served.account.user_id.clone(), several.then(|| served.label.clone()), open))).collect()
            };
            let lists = crate::person_lists::read(&lists_from, std::slice::from_ref(&address), &jiff::Zoned::now(), &*inner.serving.clock, &inner.serving.names).await;
            (ReadingAnswer::PersonLists { rows: super::contacts::person_list_rows(&lists, Some(&address)) }, Vec::new())
        }
        ReadingRequest::Invitation { afresh, .. } => invitation_read(inner, &state, &open, message, afresh).await,
        ReadingRequest::InvitationAnswer { answer, note, .. } => Box::pin(invitation_answered(inner, conversation, &state, &open, message, &answer, note)).await,
        ReadingRequest::InvitationNote { note, answer, .. } => invitation_note(&open, message, &note, answer.as_deref()).await,
        ReadingRequest::InvitationSettle { hold, .. } => Box::pin(invitation_settled(inner, conversation, &state, &open, message, hold)).await,
        ReadingRequest::InvitationUndo { hold, .. } => invitation_undone(&open, message, hold).await,
        ReadingRequest::InvitationRemove { .. } => invitation_removed(inner, &state, &open, message).await,
        request @ (ReadingRequest::Lock { .. }
        | ReadingRequest::TrustKey { .. }
        | ReadingRequest::UntrustKey { .. }
        | ReadingRequest::Shield { .. }
        | ReadingRequest::Background { .. }
        | ReadingRequest::Print { .. }
        | ReadingRequest::SaveAsFile { .. }
        | ReadingRequest::Sender { .. }) => super::conversation_more::answer(inner, conversation, &state, &open, message, request).await,
        ReadingRequest::EditScheduled { .. } => match open.cancel_scheduled(message).await {
            Ok(_) => (ReadingAnswer::Done { said: Some(reading::EDITED_SCHEDULED.to_owned()) }, Vec::new()),
            Err(error) => refused(reading::edit_scheduled_refused(&error), false),
        },
    }
}

// The calendar card of a message (10G3) -------------------------------------------------------------------------------

/// The invitation message `message` holds as it was read for the card, kept for the account's run
/// (`OpenAccount::in_message`, not read again: asking Proton nothing here).
async fn invitation_kept(open: &OpenAccount, message: u64) -> Result<Invitation, (String, bool)> {
    match open.in_message(message, false).await {
        Ok(InMessage::Invitation(invitation)) => Ok(*invitation),
        Ok(_) => Err((invitation_card::NOTHING_TO_ANSWER.to_owned(), false)),
        Err(error) => {
            open.note(&error);
            Err((error.to_string(), reading::retry_helps(&error)))
        }
    }
}

/// `invitation`'s card as it stands now, the strip of the person's own day read from the store.
async fn invitation_card_of(inner: &Inner, state: &State, open: &Arc<OpenAccount>, message: u64, invitation: &Invitation, drawn: Drawn) -> InvitationCard {
    let zone = super::calendar::zone_shown();
    let clock = super::calendar_edit::clock_of(inner, &zone);
    let now = jiff::Zoned::now();
    let names = state.names.clone().unwrap_or_default();
    let organiser = invitation_card::organiser_named(&names, &state.user, &invitation.organizer);
    let strip = strip_of(open, invitation, &zone, &clock).await;
    // What an update changed and the note Proton holds: from the store, asking nothing.
    let own = open.invitation_own_copy(invitation).await.ok();
    // The days and months of the person's language, as the platform's formatter writes them (English where the app gave
    // none: GNOME's card, whose window names them itself).
    invitation_card::card(message, &state.user, invitation, &organiser, strip, &invitation_card::In { zone: &zone, clock: &clock, names: &inner.serving.names, now: &now, own: own.as_ref() }, drawn)
}

/// The strip of the person's own day around a timed invitation: read from the store alone, none where the store has not
/// that day.
async fn strip_of(open: &OpenAccount, invitation: &Invitation, zone: &jiff::tz::TimeZone, clock: &(impl Fn(jiff::civil::Time) -> String + Sync)) -> Option<cera_wire::invitation::DayStrip> {
    let When::Timed { start, end } = &invitation.when else { return None };
    let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone()));
    let (from, to) = invitation_card::strip_span(&start, &end)?;
    let own = invitation.calendar_event().map(|(_, event_id)| event_id);
    let day = match open.kept_day(&from, &to).await {
        Ok(Some(day)) => day,
        Ok(None) => return None,
        Err(problem) => {
            tracing::warn!(%problem, "the day around the invitation could not be read");
            return None;
        }
    };
    let others = invitation_card::others_of(day, own.as_deref());
    let span = (start.timestamp().as_second(), end.timestamp().as_second());
    Some(invitation_card::strip((from.timestamp().as_second(), to.timestamp().as_second()), span, &others, (&from, &to), clock))
}

/// The card of message `message`, or the line an attendee's answer put into the person's event says; read through the
/// SDK's RSVP support `afresh` the first time the conversation shows the message, else as it was read then.
async fn invitation_read(inner: &Inner, state: &State, open: &Arc<OpenAccount>, message: u64, afresh: bool) -> (ReadingAnswer, Vec<u8>) {
    let answer = match open.in_message(message, afresh).await {
        Ok(InMessage::Invitation(invitation)) => {
            ReadingAnswer::Invitation { card: Some(invitation_card_of(inner, state, open, message, &invitation, Drawn::default()).await), line: None }
        }
        Ok(InMessage::Reply(reply)) => ReadingAnswer::Invitation { card: None, line: invitation_card::reply_line(&reply) },
        Ok(InMessage::Nothing) => ReadingAnswer::Invitation { card: None, line: None },
        Err(error) => {
            open.note(&error);
            tracing::warn!(%error, "the message's invitation could not be read");
            ReadingAnswer::Invitation { card: None, line: None }
        }
    };
    (answer, Vec::new())
}

/// An answer given on the card: shown at once and held for the account's Undo Send delay, as GNOME's card holds it
/// (`OpenAccount::hold`), then sent through the SDK's RSVP answer (`answer_invitation`, which asks nothing of Proton for
/// an answer given already) in a task of its own; [`invitation_settled`] says how it ended.
async fn invitation_answered(inner: &Inner, conversation: &Conversation, state: &State, open: &Arc<OpenAccount>, message: u64, act: &str, note: Option<String>) -> (ReadingAnswer, Vec<u8>) {
    let refused = |words: String, retry: bool| (ReadingAnswer::Refused { words, retry }, Vec::new());
    let Some(chosen) = crate::calendar_pane::answer_of(act) else { return refused("That is not an answer".to_owned(), false) };
    let invitation = match invitation_kept(open, message).await {
        Ok(invitation) => invitation,
        Err((words, retry)) => return refused(words, retry),
    };
    if !invitation_card::answerable(&invitation) {
        return refused(invitation_card::NOTHING_TO_ANSWER.to_owned(), false);
    }
    let title = invitation_card::title_of(&invitation);
    let note = note.map(|note| note.trim().to_owned()).filter(|note| !note.is_empty());
    if invitation.your_answer() == Some(chosen) && note.is_none() {
        // Chosen again: nothing to hold or send.
        let card = invitation_card_of(inner, state, open, message, &invitation, Drawn::default()).await;
        return (ReadingAnswer::Invitation { card: Some(card), line: None }, Vec::new());
    }
    let shown = match invitation.calendar_event() {
        Some((calendar_id, event_id)) => Shown::Answered { calendar_id, event_id, answer: chosen },
        None => Shown::Nothing,
    };
    let hold = match open.hold(shown).await {
        Ok(hold) => hold,
        Err(problem) => return refused(crate::calendar::not_sent(&title, &problem), true),
    };
    let names = state.names.clone().unwrap_or_default();
    let organiser = invitation_card::organiser_named(&names, &state.user, &invitation.organizer);
    let answered = crate::calendar::answered_words(chosen, &title);
    let answered = if note.is_some() { cera_calendar::invitee::with_note(&answered) } else { answered };
    let said = crate::calendar::said_told(&answered, crate::calendar::told_in(std::slice::from_ref(&organiser), hold.seconds).as_deref());
    let (sender, ended) = oneshot::channel();
    locked(&conversation.settling).insert(hold.id, ended);
    let (sending, writing) = (Arc::clone(open), Arc::clone(open));
    let mut answering = invitation.clone();
    tokio::spawn(async move {
        let done = Box::pin(sending.after_hold(hold, async { writing.answer_invitation_noted(&mut answering, chosen, note).await })).await;
        let _ = sender.send(Ended { invitation: answering, done });
    });
    // Shown as chosen meanwhile.
    let mut showing = invitation;
    if let Some(attendee) = showing.you.and_then(|you| showing.attendees.get_mut(you)) {
        attendee.answer = Some(chosen);
    }
    let card = invitation_card_of(inner, state, open, message, &showing, Drawn { answering: true, removed: false }).await;
    (ReadingAnswer::InvitationHeld { said, seconds: hold.seconds, hold: hold.id, card }, Vec::new())
}

/// How the answer held as `hold` ended, once it has: the card as it then stands.
async fn invitation_settled(inner: &Inner, conversation: &Conversation, state: &State, open: &Arc<OpenAccount>, message: u64, hold: u64) -> (ReadingAnswer, Vec<u8>) {
    let Some(ended) = locked(&conversation.settling).remove(&hold) else {
        return (ReadingAnswer::Refused { words: "This answer is not waiting.".to_owned(), retry: false }, Vec::new());
    };
    let Ok(Ended { invitation, done }) = ended.await else {
        return (ReadingAnswer::Refused { words: "This answer was lost.".to_owned(), retry: false }, Vec::new());
    };
    let title = invitation_card::title_of(&invitation);
    let (outcome, said, shown) = match done {
        Ok(Telling::Sent(())) => (Settled::Sent, None, invitation),
        Ok(Telling::Undone) => (Settled::Undone, None, kept_or(open, message, invitation).await),
        Ok(Telling::Replaced) => (Settled::Replaced, None, kept_or(open, message, invitation).await),
        Err(problem) => {
            open.note(&problem);
            (Settled::Refused, Some(crate::calendar::not_sent(&title, &problem)), kept_or(open, message, invitation).await)
        }
    };
    let card = invitation_card_of(inner, state, open, message, &shown, Drawn::default()).await;
    (ReadingAnswer::InvitationSettled { outcome, card, said }, Vec::new())
}

/// The invitation as it stands where the answer was not sent (the account's kept reading of it, else what was answered).
async fn kept_or(open: &OpenAccount, message: u64, answered: Invitation) -> Invitation {
    invitation_kept(open, message).await.unwrap_or(answered)
}

/// Undo on the answer held as `hold`, inside its wait: nothing is sent.
/// Reply with a Note's field as typed: its count, and whether Send may go with the answer chosen, against what the
/// person's copy holds (`invitation_card::note_state`). A store read: nothing is asked of Proton.
async fn invitation_note(open: &Arc<OpenAccount>, message: u64, note: &str, chosen: Option<&str>) -> (ReadingAnswer, Vec<u8>) {
    let invitation = match invitation_kept(open, message).await {
        Ok(invitation) => invitation,
        Err((words, retry)) => return (ReadingAnswer::Refused { words, retry }, Vec::new()),
    };
    let own = open.invitation_own_copy(&invitation).await.ok();
    let (count, ready) = invitation_card::note_state(&invitation, own.as_ref(), note, chosen.and_then(crate::calendar_pane::answer_of));
    (ReadingAnswer::InvitationNote { count, ready }, Vec::new())
}

async fn invitation_undone(open: &OpenAccount, message: u64, hold: u64) -> (ReadingAnswer, Vec<u8>) {
    if open.undo_hold(hold) {
        let title = invitation_kept(open, message).await.map_or_else(|_| invitation_card::NO_TITLE.to_owned(), |invitation| invitation_card::title_of(&invitation));
        (ReadingAnswer::Done { said: Some(crate::calendar::answer_taken_back(&title)) }, Vec::new())
    } else {
        (ReadingAnswer::Refused { words: "The answer is on its way already.".to_owned(), retry: false }, Vec::new())
    }
}

/// Remove from Calendar on a cancelled invitation still in the calendar: taken out with nothing mailed to anyone
/// (`OpenAccount::remove_cancelled`), the card then saying it is removed.
async fn invitation_removed(inner: &Inner, state: &State, open: &Arc<OpenAccount>, message: u64) -> (ReadingAnswer, Vec<u8>) {
    let refused = |words: String, retry: bool| (ReadingAnswer::Refused { words, retry }, Vec::new());
    let invitation = match invitation_kept(open, message).await {
        Ok(invitation) => invitation,
        Err((words, retry)) => return refused(words, retry),
    };
    let (true, Some((calendar_id, event_id))) = (matches!(invitation.state, crate::invitations::InvitationState::Cancelled { outdated: false }), invitation.calendar_event()) else {
        return refused(invitation_card::NOTHING_TO_REMOVE.to_owned(), false);
    };
    match open.remove_cancelled(&calendar_id, &event_id).await {
        Ok(()) => {
            let card = invitation_card_of(inner, state, open, message, &invitation, Drawn { answering: false, removed: true }).await;
            (ReadingAnswer::Invitation { card: Some(card), line: None }, Vec::new())
        }
        Err(problem) => {
            open.note(&problem);
            refused(invitation_card::not_removed(&problem), true)
        }
    }
}

/// What a link clicked does, in the core's words.
pub(super) fn link_opening(href: &str, warnings: &[(String, crate::links::Warning)], suspect: bool, asking: crate::preferences::AskLinks) -> LinkOpening {
    let (title, cancel, copy, open) = reading::LINK_QUESTION;
    if crate::links::is_mailto(href) {
        // Cera's own composer writes it (10C); until it comes, it is said.
        return LinkOpening::Refused { href: href.to_owned(), words: reading::MAILTO_LATER.to_owned(), copy: copy.to_owned() };
    }
    let found = crate::links::found(href, warnings, suspect);
    match crate::links::opening(href, found, asking) {
        crate::links::Opening::Open => LinkOpening::Open { href: href.to_owned(), failed: reading::link_not_opened("") },
        crate::links::Opening::Ask(warning) => {
            let (before, host, after) = crate::links::address_parts(href).unwrap_or_else(|| (href.to_owned(), String::new(), String::new()));
            LinkOpening::Ask {
                href: href.to_owned(),
                title: title.to_owned(),
                words: warning.words(),
                before,
                host,
                after,
                cancel: cancel.to_owned(),
                copy: copy.to_owned(),
                open: open.to_owned(),
            }
        }
        crate::links::Opening::Refuse => LinkOpening::Refused { href: href.to_owned(), words: reading::LINK_REFUSED.to_owned(), copy: copy.to_owned() },
    }
}

fn rgb(hex: &str) -> Option<[u8; 3]> {
    let value = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok().filter(|_| hex.len() == 7)?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

/// The body asked for: `showing` as the app has it, its background the one remembered for the sender where the app
/// names none.
fn showing_of(showing: &BodyShowing, remembered: Background, standard: crate::preferences::MessageBackgrounds) -> Showing {
    Showing {
        quote: showing.quote,
        remote_content: showing.remote,
        embedded_images: showing.embedded,
        background: Background::parse(&showing.background).unwrap_or(remembered),
        standard,
    }
}

/// A notice's button as the app shows it: the body asked again another way, or a command on the message.
fn notice_offer(act: reading::NoticeAct, showing: &BodyShowing) -> BodyOffer {
    use reading::NoticeAct;
    let mut offer = BodyOffer { title: act.title().to_owned(), act: act.key().to_owned(), ..BodyOffer::default() };
    match act {
        NoticeAct::LoadRemote => offer.showing = Some(BodyShowing { remote: Some(true), ..showing.clone() }),
        NoticeAct::ShowPictures => offer.showing = Some(BodyShowing { embedded: Some(true), ..showing.clone() }),
        NoticeAct::NotSpam => offer.command = Some("not-spam".to_owned()),
        // Asked as a reading of the message (`ReadingRequest::Unsubscribe`), the app saying `UNSUBSCRIBING` meanwhile.
        NoticeAct::Unsubscribe => {}
        // Asked as a reading of the message (`ReadingRequest::ReadReceipt`).
        NoticeAct::SendReadReceipt => {}
        NoticeAct::EditScheduled => {
            let (title, words, cancel, confirm) = reading::EDIT_SCHEDULED;
            offer.asks = Some(Question { title: title.to_owned(), words: words.to_owned(), confirm: confirm.to_owned(), cancel: cancel.to_owned(), destructive: false });
        }
    }
    offer
}

/// The bodies shown in one app's conversations, read as GNOME's pane reads them: each once it has shown for the delay,
/// if it still shows then, those due together in one request.
#[derive(Default)]
pub(super) struct Reads {
    inner: Arc<Mutex<ReadsInner>>,
}

#[derive(Default)]
struct ReadsInner {
    shown: HashSet<(u64, u64)>,
    /// Each message once in a view; one that stopped showing before its time is asked again when shown again.
    asked: HashSet<(u64, u64)>,
    due: Vec<(Arc<OpenAccount>, u64)>,
}

impl Reads {
    /// Message `message` of the conversation `view` (`state`) shows, or stopped showing.
    pub(super) fn showing(&self, view: u64, state: &State, message: u64, shown: bool, delay: Option<std::time::Duration>) {
        let mut inner = locked(&self.inner);
        if !shown {
            inner.shown.remove(&(view, message));
            return;
        }
        inner.shown.insert((view, message));
        let (Some(delay), Some(open)) = (delay, state.open.clone()) else { return };
        if !state.shows(message) || !inner.asked.insert((view, message)) {
            return;
        }
        let reads = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let Some(reads) = reads.upgrade() else { return };
            let first = {
                let mut inner = locked(&reads);
                if !inner.shown.contains(&(view, message)) {
                    inner.asked.remove(&(view, message));
                    return;
                }
                inner.due.push((open, message));
                inner.due.len() == 1
            };
            if first {
                tokio::time::sleep(reading::READS_TOGETHER).await;
                let due = std::mem::take(&mut locked(&reads).due);
                let mut by_account: Vec<(Arc<OpenAccount>, Vec<u64>)> = Vec::new();
                for (open, id) in due {
                    match by_account.iter_mut().find(|(known, _)| Arc::ptr_eq(known, &open)) {
                        Some((_, ids)) => ids.push(id),
                        None => by_account.push((open, vec![id])),
                    }
                }
                for (open, ids) in by_account {
                    if let Err(error) = open.read_as_opened(&ids).await {
                        open.note(&error);
                        tracing::warn!(%error, "messages shown could not be marked read");
                    }
                }
            }
        });
    }

    /// The view `view` closed: nothing of it shows.
    pub(super) fn closed(&self, view: u64) {
        let mut inner = locked(&self.inner);
        inner.shown.retain(|(shown, _)| *shown != view);
        inner.asked.retain(|(asked, _)| *asked != view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_shows_the_messages_of_its_place() {
        assert_eq!(seen_in(Some(Kind::Trash), true), Seen::InTrash);
        assert_eq!(seen_in(Some(Kind::Inbox), true), Seen::Elsewhere);
        assert_eq!(seen_in(Some(Kind::AllMail), true), Seen::Whole);
        assert_eq!(seen_in(Some(Kind::Trash), false), Seen::Whole);
    }

    #[test]
    fn a_link_opens_asks_or_is_refused_in_the_cores_words() {
        use crate::preferences::AskLinks;
        assert_eq!(
            link_opening("https://example.org/", &[], false, AskLinks::default()),
            LinkOpening::Open { href: "https://example.org/".into(), failed: "The link could not be opened".into() }
        );
        let LinkOpening::Ask { title, host, .. } = link_opening("https://example.org/a", &[], true, AskLinks::default()) else {
            panic!("a suspect message's link asks");
        };
        assert_eq!((title.as_str(), host.as_str()), ("Open This Link?", "example.org"));
        assert!(matches!(link_opening("not a link", &[], false, AskLinks::default()), LinkOpening::Refused { .. }));
    }

    #[test]
    fn a_notices_button_asks_the_body_again_or_names_its_command() {
        let showing = BodyShowing { background: "standard".into(), ..BodyShowing::default() };
        let load = notice_offer(reading::NoticeAct::LoadRemote, &showing);
        assert_eq!(load.showing.and_then(|showing| showing.remote), Some(true));
        assert_eq!(notice_offer(reading::NoticeAct::NotSpam, &showing).command.as_deref(), Some("not-spam"));
        assert!(notice_offer(reading::NoticeAct::EditScheduled, &showing).asks.is_some());
        assert_eq!(rgb("#0a84ff"), Some([10, 132, 255]));
    }
}
