//! A sidebar row's menu, dialogs and acts for the apps (`cera_wire::places`; DESIGN.md, "The sidebar", "Context menus"),
//! made as GNOME's window makes them: its entries and words are `cera_core::place_menus`, its acts the same calls
//! (`OpenAccount::mark_place_read`, `create_folder`, `rename_place`, `recolour_place`, `delete_place`, `empty_place`,
//! `move_folder`, `set_folder_colour`) and so the same requests, and its Favorites are the core's
//! (`cera_core::favorites`, a file on this computer).
//!
//! **What asks Proton:** only an act's own request, once, as in GNOME's window. A menu, a dialog's check, a question and
//! the list of parents read the store (`tests/core/guard.rs`, `a_sidebar_rows_menus_ask_nothing_and_each_act_asks_once`).

use std::sync::Arc;

use cera_wire::messages::Question;
use cera_wire::places::{ColourMenu, NamePrompt, Naming, ParentChoice, PlaceAct, PlaceAnswer, PlaceItem, PlaceRequest, PlaceThen, Swatch};

use super::Inner;
use crate::actions::{Act, Pending};
use crate::commands::Platform;
use crate::core::OpenAccount;
use crate::place_menus::{self as menus, ColourOffer, Item, Target};
use crate::places::{Kind, Place, Places, name_problem, palette};

/// What an answer leaves waiting for Proton, to be heard once it is answered.
pub(super) type Waiting = Vec<(Arc<OpenAccount>, Pending)>;

/// One account's place a row stands for.
struct Held {
    user: String,
    label: String,
    open: Arc<OpenAccount>,
    /// The place's ID in the account; none for an account's heading.
    id: Option<u64>,
    places: Places,
    /// A folder or label, and the folder at the top it is in.
    place: Option<(Place, Place)>,
    /// What the row counts: its unread messages.
    unread: u64,
}

/// What a row of the sidebar is.
struct Row {
    /// The key of the row, a favorite's as its place's.
    key: String,
    title: String,
    kind: Option<Kind>,
    /// An account's section heading: whose.
    heading: Option<String>,
    held: Vec<Held>,
}

pub(super) fn kind_of(name: &str) -> Option<Kind> {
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

fn find(list: &[Place], id: u64) -> Option<(&Place, &Place)> {
    fn within(place: &Place, id: u64) -> Option<&Place> {
        if place.id == id { Some(place) } else { place.children.iter().find_map(|child| within(child, id)) }
    }
    list.iter().find_map(|top| within(top, id).map(|found| (found, top)))
}

impl Row {
    /// The row `key` names, read from the stores of the open accounts; none where there is no such row now.
    async fn read(inner: &Inner, key: &str) -> Option<Self> {
        let key = crate::favorites::place_of(key);
        let served = Arc::clone(&inner.accounts.borrow());
        let mut accounts: Vec<(String, String, Arc<OpenAccount>, Places)> = Vec::new();
        for one in served.iter() {
            let Some(open) = &one.open else { continue };
            if let Ok(places) = open.places().await {
                accounts.push((one.account.user_id.clone(), one.label.clone(), Arc::clone(open), places));
            }
        }
        let held = |at: usize, id: Option<u64>, place: Option<(Place, Place)>, unread: u64| {
            let (user, label, open, places) = &accounts[at];
            Held { user: user.clone(), label: label.clone(), open: Arc::clone(open), id, places: places.clone(), place, unread }
        };
        let mut parts = key.splitn(3, ':');
        match (parts.next()?, parts.next(), parts.next()) {
            ("account", Some(user), None) => {
                let at = accounts.iter().position(|(one, ..)| one == user)?;
                let label = accounts[at].1.clone();
                Some(Self { key: key.to_owned(), title: label, kind: None, heading: Some(user.to_owned()), held: vec![held(at, None, None, 0)] })
            }
            ("place", Some(user), Some(id)) => {
                let id: u64 = id.parse().ok()?;
                let at = accounts.iter().position(|(one, ..)| one == user)?;
                let places = &accounts[at].3;
                let (place, root) = find(&places.folders, id).or_else(|| find(&places.labels, id))?;
                let found = (place.clone(), root.clone());
                let (title, kind, unread) = (place.name.clone(), place.kind, place.count);
                Some(Self { key: key.to_owned(), title, kind: Some(kind), heading: None, held: vec![held(at, Some(id), Some(found), unread)] })
            }
            ("all", Some(kind), user) => {
                let kind = kind_of(kind)?;
                let all: Vec<&Places> = accounts.iter().map(|(.., places)| places).collect();
                let merged = crate::places::merged(&all).into_iter().find(|merged| merged.kind == kind)?;
                let title = kind.title().map_or_else(|| merged.name.clone(), str::to_owned);
                let mut rows = Vec::new();
                for each in &merged.each {
                    if user.is_some_and(|user| accounts[each.account].0 != user) {
                        continue;
                    }
                    rows.push(held(each.account, Some(each.id), None, each.count));
                }
                (!rows.is_empty()).then_some(Self { key: key.to_owned(), title, kind: Some(kind), heading: None, held: rows })
            }
            _ => None,
        }
    }

    fn unread(&self) -> u64 {
        self.held.iter().map(|held| held.unread).sum()
    }

    fn is_label(&self) -> bool {
        self.kind == Some(Kind::Label)
    }

    fn in_every_account(&self) -> bool {
        self.held.len() > 1
    }
}

/// The accounts a New Folder… or New Label… on `row` is made in: a heading's account, a place's accounts, else every
/// open account (`everywhere`).
fn accounts_for(row: &Row, everywhere: &[(String, String, Arc<OpenAccount>, Places)], inside: bool) -> Vec<usize> {
    if inside || row.heading.is_some() || !row.held.is_empty() {
        let mut users: Vec<&str> = row.held.iter().map(|held| held.user.as_str()).collect();
        users.dedup();
        return everywhere.iter().enumerate().filter(|(_, (user, ..))| users.contains(&user.as_str())).map(|(at, _)| at).collect();
    }
    (0..everywhere.len()).collect()
}

/// Every open account with its places, in the accounts' order.
async fn open_accounts(inner: &Inner) -> Vec<(String, String, Arc<OpenAccount>, Places)> {
    let served = Arc::clone(&inner.accounts.borrow());
    let mut found = Vec::new();
    for one in served.iter() {
        if let Some(open) = &one.open
            && let Ok(places) = open.places().await
        {
            found.push((one.account.user_id.clone(), one.label.clone(), Arc::clone(open), places));
        }
    }
    found
}

fn refused(words: impl Into<String>) -> PlaceAnswer {
    PlaceAnswer::Refused { words: words.into() }
}

const GONE: &str = "That row is not in the sidebar any more.";

/// The answer to `request`, and what it leaves waiting for Proton.
pub(super) async fn answer(inner: &Arc<Inner>, request: PlaceRequest) -> (PlaceAnswer, Waiting) {
    if inner.serving.page.is_some() {
        return (refused("Cera cannot open your accounts yet: nothing is changed until it can."), Vec::new());
    }
    match request {
        PlaceRequest::Menu { key } => (menu(inner, &key).await, Vec::new()),
        PlaceRequest::Prompt { key, what } => (prompt(inner, &key, what).await, Vec::new()),
        PlaceRequest::Name { key, what, name } => (check_name(inner, &key, what, &name).await, Vec::new()),
        PlaceRequest::Parents { key } => (parents(inner, &key).await, Vec::new()),
        PlaceRequest::Ask { key, act } => (ask(inner, &key, act).await, Vec::new()),
        PlaceRequest::Do { key, act } => {
            let _one_at_a_time = inner.commands.lock().await;
            run(inner, &key, act).await
        }
    }
}

/// A row's context menu: the core's sections for its kind, each entry saying what choosing it leads to.
async fn menu(inner: &Inner, key: &str) -> PlaceAnswer {
    let Some(row) = Row::read(inner, key).await else { return refused(GONE) };
    let pinned = inner.favorites.borrow().is_pinned(&row.key);
    // A Favorite's own row also has Move Up and Move Down, by where it is among the Favorites listed now (the store and
    // the favorites file: no request).
    let among = if key.starts_with(crate::favorites::ROW) {
        let served = Arc::clone(&inner.accounts.borrow());
        let present: Vec<String> = super::views::places_now(&served).await.into_iter().map(|row| row.key).filter(|key| crate::favorites::can_pin(key)).collect();
        let listed = inner.favorites.borrow().listed(&present);
        listed.iter().position(|place| *place == row.key).map(|at| (at, listed.len()))
    } else {
        None
    };
    // Pin is offered where a row can be pinned (or is, from before); Hide from Sidebar on a merged place but the Inbox.
    let favourite = (crate::favorites::can_pin(&row.key) || pinned).then_some(pinned);
    let hidden = crate::favorites::can_hide(&row.key).then(|| inner.favorites.borrow().is_hidden(&row.key));
    let target = Target { heading: row.heading.is_some(), has_places: row.heading.is_none(), kind: row.kind, favourite, among, hidden };
    let mac = |words: &str| menus::spelled(Platform::Mac, words);
    let sections = menus::sections(&target)
        .into_iter()
        .map(|items| {
            items
                .into_iter()
                .filter_map(|item| {
                    Some(match item {
                        Item::Colour => {
                            let (title, then) = (mac("Colour"), PlaceThen::Colours { menu: colours(&row) });
                            PlaceItem { title, enabled: true, then }
                        }
                        Item::Act(title, command) => {
                            let then = match command {
                                "mark-all-read" => PlaceThen::Do { act: PlaceAct::MarkAllRead },
                                "new-folder" => PlaceThen::Name { what: Naming::Folder },
                                "new-label" => PlaceThen::Name { what: Naming::Label },
                                "new-subfolder" => PlaceThen::Name { what: Naming::Subfolder },
                                "rename" => PlaceThen::Name { what: Naming::Rename },
                                "move-folder" => PlaceThen::Parents,
                                "delete" => PlaceThen::Ask { act: PlaceAct::Delete },
                                "empty" => PlaceThen::Ask { act: PlaceAct::Empty },
                                "favorite" => PlaceThen::Do { act: PlaceAct::Favorite },
                                "unfavorite" => PlaceThen::Do { act: PlaceAct::Unfavorite },
                                "hide" => PlaceThen::Do { act: PlaceAct::Hide },
                                "show" => PlaceThen::Do { act: PlaceAct::Show },
                                // The same act as a drag one line over (`Favorites::place_at`); dimmed where there is no such line.
                                "favorite-up" | "favorite-down" => {
                                    let later = command == "favorite-down";
                                    let at = among.and_then(|(at, count)| crate::favorites::step_to(at, count, later)).unwrap_or(0);
                                    PlaceThen::Do { act: PlaceAct::FavoriteAt { at: u32::try_from(at).unwrap_or(0) } }
                                }
                                _ => return None,
                            };
                            // Mark All as Read is dimmed where nothing is unread, Move Up on the first Favorite, Move Down on the last.
                            let enabled = match command {
                                "mark-all-read" => row.unread() > 0,
                                "favorite-up" | "favorite-down" => among.is_some_and(|among| menus::move_enabled(among, command == "favorite-down")),
                                _ => true,
                            };
                            PlaceItem { title: mac(title), enabled, then }
                        }
                    })
                })
                .collect::<Vec<_>>()
        })
        .filter(|items| !items.is_empty())
        .collect();
    PlaceAnswer::Menu { sections }
}

/// The Colour submenu of a folder or label: Proton's colours, under the line the account's folder colours being off
/// calls for, or in place of them the line saying whose colour a subfolder takes.
fn colours(row: &Row) -> ColourMenu {
    let Some(held) = row.held.first() else { return ColourMenu { note: None, swatches: Vec::new() } };
    let Some((place, root)) = &held.place else { return ColourMenu { note: None, swatches: Vec::new() } };
    let mac = |words: &str| menus::spelled(Platform::Mac, words);
    let swatches = || {
        palette()
            .into_iter()
            .map(|(name, hex)| Swatch {
                name: crate::colour_picker::titled(name),
                hex: hex.to_owned(),
                current: place.color.as_deref().is_some_and(|current| current.eq_ignore_ascii_case(hex)),
            })
            .collect()
    };
    match menus::colour_offer(&held.places, place, root) {
        ColourOffer::Inherited(parent) => ColourMenu { note: Some(mac(&menus::inherited_words(&parent))), swatches: Vec::new() },
        ColourOffer::Off => ColourMenu { note: Some(mac(menus::COLOURS_OFF)), swatches: swatches() },
        ColourOffer::Shows | ColourOffer::None => ColourMenu { note: None, swatches: swatches() },
    }
}

/// The kind of place a name is for.
fn kind_for(what: Naming, row: &Row) -> Kind {
    match what {
        Naming::Label => Kind::Label,
        Naming::Folder | Naming::Subfolder => Kind::Folder,
        Naming::Rename => if row.is_label() { Kind::Label } else { Kind::Folder },
    }
}

async fn prompt(inner: &Inner, key: &str, what: Naming) -> PlaceAnswer {
    let Some(row) = Row::read(inner, key).await else { return refused(GONE) };
    let prompt = match what {
        Naming::Rename => menus::rename_prompt(row.is_label(), &row.title),
        _ => {
            let everywhere = open_accounts(inner).await;
            let inside = (what == Naming::Subfolder).then_some(row.title.as_str());
            let accounts = accounts_for(&row, &everywhere, inside.is_some());
            // Said where it is made in one of several accounts, or in each of them.
            let one = (accounts.len() == 1 && everywhere.len() > 1).then(|| everywhere[accounts[0]].1.as_str());
            menus::create_prompt(what == Naming::Label, inside, one, accounts.len() > 1)
        }
    };
    let mac = |words: &str| menus::spelled(Platform::Mac, words);
    PlaceAnswer::Prompt { prompt: NamePrompt { heading: mac(&prompt.heading), words: mac(&prompt.body), initial: prompt.initial, button: prompt.button } }
}

/// Why `name` cannot be used for `what` on `row`, if it cannot.
async fn name_problem_of(inner: &Inner, row: &Row, what: Naming, name: &str) -> Option<&'static str> {
    let kind = kind_for(what, row);
    match what {
        Naming::Rename => {
            let held = row.held.first()?;
            name_problem(&held.places, kind, name, held.id)
        }
        Naming::Subfolder => {
            let held = row.held.first()?;
            name_problem(&held.places, kind, name, None)
        }
        Naming::Folder | Naming::Label => {
            // Made where it is missing; a problem only where every account has it already.
            let everywhere = open_accounts(inner).await;
            let problems: Vec<Option<&'static str>> =
                accounts_for(row, &everywhere, false).into_iter().map(|at| name_problem(&everywhere[at].3, kind, name, None)).collect();
            if !problems.is_empty() && problems.iter().all(Option::is_some) { problems.into_iter().next().flatten() } else { None }
        }
    }
}

async fn check_name(inner: &Inner, key: &str, what: Naming, name: &str) -> PlaceAnswer {
    let Some(row) = Row::read(inner, key).await else { return refused(GONE) };
    let found = name_problem_of(inner, &row, what, name).await;
    // Nothing is said before anything is typed; the button waits all the same.
    let words = if name.trim().is_empty() { "" } else { found.unwrap_or("") };
    PlaceAnswer::Name { ok: found.is_none(), words: words.to_owned() }
}

async fn parents(inner: &Inner, key: &str) -> PlaceAnswer {
    let Some(row) = Row::read(inner, key).await else { return refused(GONE) };
    let (Some(held), Some(id)) = (row.held.first(), row.held.first().and_then(|held| held.id)) else { return refused(GONE) };
    let (ids, words, current) = menus::parent_list(&held.places, Some(id));
    let (heading, line) = menus::move_prompt(&row.title);
    PlaceAnswer::Parents {
        heading,
        words: line.to_owned(),
        choices: ids.into_iter().zip(words).map(|(id, words)| ParentChoice { id, words }).collect(),
        current: u32::try_from(current).unwrap_or(0),
        confirm: "Move".to_owned(),
        cancel: "Cancel".to_owned(),
    }
}

/// What Delete… and Empty… ask first, in the core's words, or say instead of asking.
async fn ask(inner: &Inner, key: &str, act: PlaceAct) -> PlaceAnswer {
    let Some(row) = Row::read(inner, key).await else { return refused(GONE) };
    match act {
        PlaceAct::Delete => {
            let Some(held) = row.held.first() else { return refused(GONE) };
            let count = match held.id {
                Some(id) => held.open.messages_in(id).await.unwrap_or(0),
                None => 0,
            };
            let (title, words) = menus::delete_question(row.is_label(), &row.title, count);
            PlaceAnswer::Ask { question: Some(Question { title, words, confirm: "Delete".to_owned(), cancel: "Cancel".to_owned(), destructive: true }), said: None }
        }
        PlaceAct::Empty => {
            let Some(kind) = row.kind.filter(|kind| matches!(kind, Kind::Spam | Kind::Trash)) else { return refused(GONE) };
            let name = if kind == Kind::Spam { "Spam" } else { "Trash" };
            let mut total = 0;
            for held in &row.held {
                if let Some(id) = held.id {
                    total += held.open.messages_in(id).await.unwrap_or(0);
                }
            }
            match menus::empty_ask(name, &row.title, total, row.in_every_account()) {
                menus::EmptyAsk::Nothing(said) => PlaceAnswer::Ask { question: None, said: Some(said) },
                menus::EmptyAsk::Ask { title, body, button } => {
                    PlaceAnswer::Ask { question: Some(Question { title, words: body, confirm: button, cancel: "Cancel".to_owned(), destructive: true }), said: None }
                }
            }
        }
        _ => PlaceAnswer::Ask { question: None, said: None },
    }
}

fn done() -> PlaceAnswer {
    PlaceAnswer::Done { said: None, undo: None }
}

/// Does the act, as GNOME's window does it.
async fn run(inner: &Arc<Inner>, key: &str, act: PlaceAct) -> (PlaceAnswer, Waiting) {
    match act {
        // Another row's own: the last change, as ⌘Z takes it back, or folder colours turned off again.
        PlaceAct::Undo => {
            let ran = super::commands::undo(inner).await;
            let answer = match ran.outcome {
                cera_wire::messages::Outcome::Refused { words } => refused(words),
                cera_wire::messages::Outcome::Done { .. } => done(),
            };
            return (answer, ran.pending);
        }
        PlaceAct::FolderColoursOff { account } => {
            let open = inner.accounts.borrow().iter().find(|served| served.account.user_id == account).and_then(|served| served.open.clone());
            let Some(open) = open else { return (refused(GONE), Vec::new()) };
            return match open.set_folder_colour(false, false).await {
                Ok(()) => (done(), Vec::new()),
                Err(error) => (refused(format!("Could not turn folder colours off: {error}")), Vec::new()),
            };
        }
        PlaceAct::Favorite | PlaceAct::Unfavorite => {
            let mut next = (**inner.favorites.borrow()).clone();
            let changed = if act == PlaceAct::Favorite { next.pin(key) } else { next.unpin(key) };
            if changed {
                keep_favorites(inner, next);
            }
            return (done(), Vec::new());
        }
        PlaceAct::Hide | PlaceAct::Show => {
            let mut next = (**inner.favorites.borrow()).clone();
            let changed = if act == PlaceAct::Hide { next.hide(key) } else { next.show(key) };
            if changed {
                // Where the place hidden is the one shown, the list stays: the row only moves under More.
                keep_favorites(inner, next);
            } else if act == PlaceAct::Hide {
                return (refused("The Inbox always stays in the sidebar."), Vec::new());
            }
            return (done(), Vec::new());
        }
        PlaceAct::More { open } => {
            let mut next = (**inner.favorites.borrow()).clone();
            if next.set_more(open) {
                inner.favorites.send_replace(Arc::new(next));
            }
            return (done(), Vec::new());
        }
        PlaceAct::FavoriteAt { at } => {
            let served = Arc::clone(&inner.accounts.borrow());
            let present: Vec<String> = super::views::places_now(&served).await.into_iter().map(|row| row.key).filter(|key| crate::favorites::can_pin(key)).collect();
            let mut next = (**inner.favorites.borrow()).clone();
            let listed = next.listed(&present);
            if !crate::favorites::can_pin(crate::favorites::place_of(key)) {
                return (refused("Only a folder, a label or an account's own place can be pinned."), Vec::new());
            }
            if next.place_at(key, at as usize, &listed) {
                keep_favorites(inner, next);
            }
            return (done(), Vec::new());
        }
        _ => {}
    }
    let Some(row) = Row::read(inner, key).await else { return (refused(GONE), Vec::new()) };
    match act {
        PlaceAct::MarkAllRead => mark_all_read(inner, &row).await,
        PlaceAct::Create { what, name } => create(inner, &row, what, name.trim()).await,
        PlaceAct::Rename { name } => {
            let (Some(held), Some(id)) = (row.held.first(), row.held.first().and_then(|held| held.id)) else { return (refused(GONE), Vec::new()) };
            if let Some(problem) = name_problem(&held.places, kind_for(Naming::Rename, &row), name.trim(), Some(id)) {
                return (refused(problem), Vec::new());
            }
            // The name it has: nothing to ask Proton.
            if name.trim() == row.title {
                return (done(), Vec::new());
            }
            match held.open.rename_place(id, &name).await {
                Ok(pending) => (done(), vec![(Arc::clone(&held.open), pending)]),
                Err(error) => (refused(format!("Could not rename it: {error}")), Vec::new()),
            }
        }
        PlaceAct::Colour { hex } => recolour(inner, &row, &hex).await,
        PlaceAct::Delete => {
            let (Some(held), Some(id)) = (row.held.first(), row.held.first().and_then(|held| held.id)) else { return (refused(GONE), Vec::new()) };
            match held.open.delete_place(id).await {
                Ok(pending) => {
                    // A favorite whose place is deleted goes with it.
                    let mut next = (**inner.favorites.borrow()).clone();
                    if next.unpin(&row.key) {
                        keep_favorites(inner, next);
                    }
                    (done(), vec![(Arc::clone(&held.open), pending)])
                }
                Err(error) => (refused(format!("Could not delete it: {error}")), Vec::new()),
            }
        }
        PlaceAct::Empty => {
            let Some(kind) = row.kind.filter(|kind| matches!(kind, Kind::Spam | Kind::Trash)) else { return (refused(GONE), Vec::new()) };
            let name = if kind == Kind::Spam { "Spam" } else { "Trash" };
            let mut waiting = Vec::new();
            for held in &row.held {
                let Some(id) = held.id else { continue };
                match held.open.empty_place(id).await {
                    Ok(pending) => waiting.push((Arc::clone(&held.open), pending)),
                    Err(error) => return (refused(format!("Could not empty {name}: {error}")), waiting),
                }
            }
            (PlaceAnswer::Done { said: Some(format!("{name} emptied")), undo: None }, waiting)
        }
        PlaceAct::Move { parent } => {
            let (Some(held), Some(id)) = (row.held.first(), row.held.first().and_then(|held| held.id)) else { return (refused(GONE), Vec::new()) };
            match held.open.move_folder(id, parent).await {
                Ok(Some(pending)) => (done(), vec![(Arc::clone(&held.open), pending)]),
                Ok(None) => (done(), Vec::new()),
                Err(error) => (refused(format!("Could not move the folder: {error}")), Vec::new()),
            }
        }
        PlaceAct::Undo
        | PlaceAct::FolderColoursOff { .. }
        | PlaceAct::Favorite
        | PlaceAct::Unfavorite
        | PlaceAct::FavoriteAt { .. }
        | PlaceAct::Hide
        | PlaceAct::Show
        | PlaceAct::More { .. } => (done(), Vec::new()),
    }
}

/// Keeps `next` as the favorites, in Cera's folder and for every window's sidebar. A request to nobody: a file on this
/// computer.
fn keep_favorites(inner: &Inner, next: crate::favorites::Favorites) {
    if let Some(data) = inner.serving.data.as_deref()
        && let Err(error) = next.save(data)
    {
        tracing::warn!(%error, "the favorites could not be kept");
    }
    inner.favorites.send_replace(Arc::new(next));
}

/// Mark All as Read: every unread message in the place (in each account's, for a merged row), as one change that Undo
/// and ⌘Z take back, marking those messages unread again.
async fn mark_all_read(inner: &Inner, row: &Row) -> (PlaceAnswer, Waiting) {
    let mut done = Vec::new();
    let mut failed = None;
    for held in &row.held {
        let Some(id) = held.id else { continue };
        match held.open.mark_place_read(id).await {
            Ok((unread, pending)) => done.push((Arc::clone(&held.open), id, unread, pending)),
            Err(error) => failed = Some(error.to_string()),
        }
    }
    let count: usize = done.iter().map(|(_, _, unread, _)| unread.messages.len()).sum();
    let said = menus::marked_words(count as u64, &row.title, row.in_every_account());
    if count > 0 {
        let groups: Vec<crate::triage::Group> = done
            .iter()
            .filter(|(_, _, unread, _)| !unread.messages.is_empty())
            .map(|(account, place, unread, _)| crate::triage::Group { account: Arc::clone(account), place: *place, threads: false, ids: unread.messages.clone() })
            .collect();
        inner.undos.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(crate::triage::Undo::Marks { groups, act: Act::Unread });
    }
    let waiting: Waiting = done.into_iter().map(|(account, _, _, pending)| (account, pending)).collect();
    match failed {
        Some(problem) => (refused(format!("Could not mark the mail as read: {problem}")), waiting),
        None => (PlaceAnswer::Done { said: Some(said), undo: (count > 0).then_some(PlaceAct::Undo) }, waiting),
    }
}

/// New Folder…, New Label… and New Subfolder…: made in the accounts the row stands for (a heading's account; for a
/// merged row or a place, the accounts it holds; with none, every open account) or inside the folder.
async fn create(inner: &Inner, row: &Row, what: Naming, name: &str) -> (PlaceAnswer, Waiting) {
    let everywhere = open_accounts(inner).await;
    let inside = if what == Naming::Subfolder { row.held.first().and_then(|held| held.id) } else { None };
    let kind = kind_for(what, row);
    let mut waiting: Waiting = Vec::new();
    let mut failed = None;
    for at in accounts_for(row, &everywhere, inside.is_some()) {
        let (_, _, open, places) = &everywhere[at];
        if name_problem(places, kind, name, None).is_some() {
            continue;
        }
        let colour = crate::pickers::colour_for(name);
        let created = if kind == Kind::Label { open.create_label(name, colour).await } else { open.create_folder(name, colour, inside, true).await };
        match created {
            Ok(created) => waiting.push((Arc::clone(open), created.pending)),
            Err(error) => failed = Some(error.to_string()),
        }
    }
    match failed {
        Some(problem) => (refused(format!("Could not make it: {problem}")), waiting),
        None => (done(), waiting),
    }
}

/// Colour: gives the folder or label one of Proton's colours. On an account with folder colours off it also turns "Use
/// folder colors" on (one request), so the folders draw their colours at once, said with the way to turn it off again
/// (DESIGN.md, "The sidebar", "Context menus"; maintainer, 2026-12-31).
async fn recolour(inner: &Inner, row: &Row, hex: &str) -> (PlaceAnswer, Waiting) {
    let (Some(held), Some(id)) = (row.held.first(), row.held.first().and_then(|held| held.id)) else { return (refused(GONE), Vec::new()) };
    let turn_on = held.place.as_ref().is_some_and(|(place, root)| menus::colour_offer(&held.places, place, root) == ColourOffer::Off);
    let pending = match held.open.recolour_place(id, hex).await {
        Ok(pending) => pending,
        Err(error) => return (refused(format!("Could not change the colour: {error}")), Vec::new()),
    };
    let waiting = vec![(Arc::clone(&held.open), pending)];
    if !turn_on {
        return (done(), waiting);
    }
    let _ = inner;
    match held.open.set_folder_colour(false, true).await {
        Ok(()) => {
            let said = menus::spelled(Platform::Mac, &menus::folder_colours_on_words(&held.label));
            (PlaceAnswer::Done { said: Some(said), undo: Some(PlaceAct::FolderColoursOff { account: held.user.clone() }) }, waiting)
        }
        Err(error) => (refused(format!("Could not turn folder colours on: {error}")), waiting),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_found_in_the_folders_or_the_labels_with_the_folder_at_its_top() {
        let inner = Place { id: 5, name: "2026".into(), kind: Kind::Folder, color: None, count: 0, children: Vec::new() };
        let top = Place { id: 3, name: "Receipts".into(), kind: Kind::Folder, color: None, count: 0, children: vec![inner] };
        let list = [top];
        let (found, root) = find(&list, 5).expect("found");
        assert_eq!((found.name.as_str(), root.name.as_str()), ("2026", "Receipts"));
        assert!(find(&list, 9).is_none());
        assert_eq!(kind_of("trash"), Some(Kind::Trash));
        assert_eq!(kind_of("folder"), None, "a folder is a place's row, not a merged one");
    }
}
