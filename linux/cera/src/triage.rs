//! Triage (DESIGN.md, "Go To and the keyboard", the triage flow; `docs/shortcuts.md`, "Mail list and triage"): what
//! the person does to the rows selected, by key, header bar or menu. Each change is in the store at once (the SDK's
//! queue takes it to Proton, and puts the store back if Proton refuses); rows that leave the list hand the selection
//! to the next row; every change is undone with Ctrl+Z, and a move also by its toast's Undo. Move to… and Label As…
//! (`crate::pickers`) act through here too.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::actions::{Act, NotUndone, Pending, TakeBack};
use cera_core::core::OpenAccount;
use cera_core::goto::{Held, Way, toggled};
use cera_core::mail::MailError;
use cera_core::pickers::{LabelChange, Touched, colour_for, named};
use cera_core::places::Kind;
use cera_core::views::feed::FeedRow;
use cera_core::views::shape::Shape;

use crate::mail_window::MailWindow;
use crate::message_list::{RowKey, key_of};
use crate::tasks;

/// How long a change may wait for Proton's answer before the window stops listening (the queue keeps trying).
const WAIT: Duration = Duration::from_secs(120);
/// How many changes Ctrl+Z can take back, each for [`cera_core::actions::UNDO_FOR`] after it was made.
pub const KEPT: usize = 30;

/// A triage command, over the rows selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Archive,
    Trash,
    /// Move to Spam; Not Spam (back to the Inbox) in Spam.
    Spam,
    /// Mark as Read; Mark as Unread when every row is read (the toggle, Ctrl+U).
    Read,
    /// Star; Unstar when every row is starred (the toggle, Ctrl+D).
    Star,
    DeleteForever,
}

/// What Ctrl+Z takes back.
pub enum Undo {
    /// Moves and changes of labels, taken back by the SDK (cancelled if Proton has not got them yet); the first row
    /// moved is selected again once it is back. `name` is the change ("Archive", "Move to Trash", "Label change"),
    /// for the toast that says what was undone or why it was not (R12).
    TakeBack { back: Vec<(Arc<OpenAccount>, TakeBack)>, first: Option<RowKey>, name: String, count: usize, threads: bool },
    /// Marks, taken back by the opposite mark.
    Marks { groups: Vec<Group>, act: Act },
    /// A change of the sender's or the clock's, taken back by its opposite request (`crate::again`): Unblock, Unsnooze.
    Again(crate::again::Again),
    /// A message on its way (`crate::sending`), while its toast offers Undo.
    Send(u64),
}

impl Undo {
    /// Drops what belongs to an account that is not among `open` (Proton signed it out: its session cannot take
    /// anything back); false when nothing is left to take back.
    pub fn keep_open(&mut self, open: &[Arc<OpenAccount>]) -> bool {
        match self {
            Self::TakeBack { back, .. } => {
                retain_open(back, open, |(account, _)| account);
                !back.is_empty()
            }
            Self::Marks { groups, .. } => {
                retain_open(groups, open, |group| &group.account);
                !groups.is_empty()
            }
            Self::Again(again) => again.keep_open(open),
            Self::Send(_) => true,
        }
    }
}

/// Keeps of `items` those whose account (by identity, as the window tells accounts apart) is among `open`.
pub fn retain_open<T, U>(items: &mut Vec<U>, open: &[Arc<T>], account: impl Fn(&U) -> &Arc<T>) {
    items.retain(|item| open.iter().any(|known| Arc::ptr_eq(known, account(item))));
}

/// The selected rows of one account and one kind (conversations or messages), and the place they are listed in.
#[derive(Clone)]
pub struct Group {
    pub account: Arc<OpenAccount>,
    pub place: u64,
    pub threads: bool,
    pub ids: Vec<u64>,
}

/// One account's labels counted over its rows selected: its place among the window's open accounts, and how many rows
/// have each label.
pub type AccountCounts = (usize, Vec<(u64, usize)>);

/// The rows selected in the window's list, as the commands and the pickers take them.
#[derive(Clone)]
pub struct Selection {
    pub groups: Vec<Group>,
    pub keys: Vec<RowKey>,
    /// Every row is a conversation.
    pub threads: bool,
    /// Each group as the core's pickers take it (`cera_core::pickers`), its account by its place among the window's
    /// open accounts ([`MailWindow::account_places`]); in the order of `groups`.
    pub touched: Vec<Touched>,
    /// For each account touched, by its place among the window's open accounts: how many rows selected have each
    /// label, read from the store as Go To and Label As… open ([`read_labels`]); none until read.
    pub labels: Option<Vec<AccountCounts>>,
    /// The one row is a message of the conversation shown ([`on_message`]): what is picked for it later acts as there.
    pub in_pane: bool,
}

impl Selection {
    /// Runs `command`, which acts on this selection, as where it was taken ([`on_message`]'s, or the list's).
    pub fn acting(&self, command: impl FnOnce()) {
        let before = IN_PANE.replace(self.in_pane);
        command();
        IN_PANE.set(before);
    }
}

/// The rows selected in the window's list; none when no row is.
pub fn selection(window: &MailWindow) -> Option<Selection> {
    let (rows, places) = acting(window)?;
    if rows.is_empty() {
        return None;
    }
    let groups = groups(&rows, &places);
    let touched = groups
        .iter()
        .map(|group| Touched {
            account: window.account_index(&group.account).unwrap_or(usize::MAX),
            shown_in: group.place,
            threads: group.threads,
        })
        .collect();
    let keys = rows.iter().map(key_of).collect();
    let threads = rows.iter().all(|row| row.row.conversation);
    Some(Selection { groups, keys, threads, touched, labels: None, in_pane: IN_PANE.get() })
}

/// Reads how many rows of `selection` have each label from the store (one read per group, no request to Proton), and
/// gives the selection with them to `then`; with the labels left unknown if the store cannot say.
pub fn read_labels(window: &MailWindow, mut selection: Selection, then: impl FnOnce(Selection) + 'static) {
    let reads: Vec<(usize, Group)> =
        selection.touched.iter().map(|touched| touched.account).zip(selection.groups.iter().cloned()).collect();
    let window = window.clone();
    tasks::run(
        async move {
            let mut each: Vec<AccountCounts> = Vec::new();
            for (account, group) in reads {
                let counts = group.account.label_counts(group.threads, &group.ids).await.map_err(|error| error.to_string())?;
                match each.iter_mut().find(|(known, _)| *known == account) {
                    Some((_, known)) => {
                        for (label, count) in counts {
                            match known.iter_mut().find(|(id, _)| *id == label) {
                                Some((_, sum)) => *sum += count,
                                None => known.push((label, count)),
                            }
                        }
                    }
                    None => each.push((account, counts)),
                }
            }
            Ok::<_, String>(each)
        },
        move |read| {
            match read {
                Ok(each) => selection.labels = Some(each),
                Err(problem) => window.toast(&format!("Could not read the labels: {problem}")),
            }
            then(selection);
        },
    );
}

fn groups(rows: &[FeedRow], places: &[(Arc<OpenAccount>, u64)]) -> Vec<Group> {
    let mut by: BTreeMap<(usize, bool), Vec<u64>> = BTreeMap::new();
    for row in rows {
        by.entry((row.account, row.row.conversation)).or_default().push(row.row.id);
    }
    by.into_iter()
        .filter_map(|((account, threads), ids)| {
            let (open, place) = places.get(account)?;
            Some(Group { account: Arc::clone(open), place: *place, threads, ids })
        })
        .collect()
}

async fn act(group: &Group, act: Act) -> Result<Pending, MailError> {
    if group.threads {
        group.account.act_on_threads(act, group.place, &group.ids).await
    } else {
        group.account.act(act, &group.ids).await
    }
}

/// What a command does to these rows: the mark it sets, or the place it moves them to. None when it does nothing
/// here (Archive in Archive).
fn meaning(verb: Verb, rows: &[FeedRow], here: Option<Kind>) -> Option<Meaning> {
    let to = |kind: Kind| (here != Some(kind)).then_some(Meaning::Move(kind));
    match verb {
        Verb::Archive => to(Kind::Archive),
        Verb::Trash => to(Kind::Trash),
        Verb::Spam if here == Some(Kind::Spam) => Some(Meaning::Move(Kind::Inbox)),
        Verb::Spam => to(Kind::Spam),
        // The way the key goes is the core's, so the key shown on Go To's row is the key that does it.
        Verb::Read => {
            let read = Held { have: rows.iter().filter(|row| !row.row.unread).count(), of: rows.len() };
            Some(Meaning::Mark(if toggled(read) == Way::Add { Act::Read } else { Act::Unread }))
        }
        Verb::Star => {
            let starred = Held { have: rows.iter().filter(|row| row.row.starred).count(), of: rows.len() };
            Some(Meaning::Mark(if toggled(starred) == Way::Add { Act::Star } else { Act::Unstar }))
        }
        Verb::DeleteForever => deletes_forever(here).then_some(Meaning::Delete),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meaning {
    Mark(Act),
    Move(Kind),
    Delete,
}

/// The menu's words for the commands that turn around, as the rows selected stand: Mark as Read or Unread, Star or
/// Unstar, Move to Spam or Not Spam.
pub fn menu_words(rows: &[FeedRow], here: Option<Kind>) -> [&'static str; 3] {
    let read = if meaning(Verb::Read, rows, here) == Some(Meaning::Mark(Act::Unread)) { "Mark as Unread" } else { "Mark as Read" };
    let star = if meaning(Verb::Star, rows, here) == Some(Meaning::Mark(Act::Unstar)) { "Unstar" } else { "Star" };
    let spam = if here == Some(Kind::Spam) { "Not Spam" } else { "Move to Spam" };
    [read, star, spam]
}

/// Whether Delete Forever is offered: in Trash and Spam, and in Drafts and Sent, as Proton's web app offers its Delete
/// (the core's table, `cera_core::commands::DELETES_FOREVER`).
pub fn deletes_forever(here: Option<Kind>) -> bool {
    here.is_some_and(|kind| cera_core::commands::DELETES_FOREVER.contains(&kind))
}

thread_local! {
    /// The rows a hover button or a drag acts on, while its action runs: the commands below read them where they read
    /// the selection, so a hover action is the key's act on that row alone, never on the selection and never
    /// selecting, and a drag of a row not selected moves that row alone.
    static ON_ROW: std::cell::RefCell<Option<Vec<FeedRow>>> = const { std::cell::RefCell::new(None) };
    /// The row acted on is one message of the conversation shown (its own "…" menu), not a row of the list: the list's
    /// selection is not moved, and Undo selects nothing.
    static IN_PANE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The rows acted on, with the accounts and places they belong to.
type Acted = (Vec<FeedRow>, std::rc::Rc<Vec<(Arc<OpenAccount>, u64)>>);

/// The rows the commands act on: the one a hover button was pressed on (or a message's own menu, `message_tools`),
/// else the window's (the list's selection). Their places are the list's, or in a viewer, which has none, its own.
fn acting(window: &MailWindow) -> Option<Acted> {
    match ON_ROW.with_borrow(Clone::clone) {
        Some(rows) => {
            let places = window.with_list(|list| list.places()).or_else(|| window.acting().map(|(_, places)| places))?;
            Some((rows, places))
        }
        None => window.acting(),
    }
}

/// Runs `command` over the one `row`: a hover button's act, which the selection never joins.
pub fn on_row(row: FeedRow, command: impl FnOnce()) {
    on_rows(vec![row], command);
}

/// Runs `command` over the one message `row` of the conversation shown, not the selection (its own "…" menu): the
/// conversation stays selected, and stays while other messages remain.
pub fn on_message(row: FeedRow, command: impl FnOnce()) {
    let before = IN_PANE.replace(true);
    on_row(row, command);
    IN_PANE.set(before);
}

/// Rows leave the list, unless the one acted on is a message of the conversation shown ([`on_message`]).
fn leave(window: &MailWindow, keys: &[RowKey]) {
    if !IN_PANE.get() {
        leaving(window, keys);
    }
}

/// The row Undo selects again once it is back: the first of `keys`, none for a message of the conversation shown.
fn first_of(keys: &[RowKey]) -> Option<RowKey> {
    if IN_PANE.get() { None } else { keys.first().copied() }
}

/// Runs `command` over `rows`, not the selection (the rows a drag carries), and gives what it gave.
pub fn on_rows<T>(rows: Vec<FeedRow>, command: impl FnOnce() -> T) -> T {
    let before = ON_ROW.replace(Some(rows));
    let done = command();
    ON_ROW.replace(before);
    done
}

/// Rows leave the list by the person's own act: the pane may clear as the selection empties, and the row Preferences'
/// After Archiving or Deleting names is selected next. Both only when one of the rows is selected: a hover button acts
/// on a row the person is not reading, and the row being read stays as it is.
pub fn leaving(window: &MailWindow, keys: &[RowKey]) {
    leaving_in(window, keys);
    // The rows leave every window's list: a viewer, or another Mail window, acting on the row selected in this one
    // leaves this one on the row after, not on an empty pane (or, narrow, its list).
    for other in crate::application::mail_windows() {
        if other.window() != window.window() {
            leaving_in(&other, keys);
        }
    }
}

fn leaving_in(window: &MailWindow, keys: &[RowKey]) {
    if window.with_list(|list| list.any_selected(keys)).unwrap_or(false) {
        window.departing();
        window.with_list(|list| list.select_after(keys));
    }
}

/// Does `verb` to the rows selected in the window's list.
pub fn run(window: &MailWindow, verb: Verb) {
    let Some((rows, places)) = acting(window) else { return };
    if rows.is_empty() {
        return;
    }
    let here = window.kind();
    let Some(meaning) = meaning(verb, &rows, here) else {
        if verb == Verb::DeleteForever {
            window.toast("Only mail in Trash, Spam, Drafts or Sent can be deleted forever");
        }
        return;
    };
    let groups = groups(&rows, &places);
    let keys: Vec<RowKey> = rows.iter().map(key_of).collect();
    let threads = rows.iter().all(|row| row.row.conversation);
    match meaning {
        Meaning::Mark(act) => {
            // Undo sets back only the rows this changed: reading three where one was unread leaves two read after it.
            let changed: Vec<FeedRow> = rows.iter().filter(|row| changes(act, row)).cloned().collect();
            marking(window, act, &changed);
            mark(window, groups, act, opposite(act).map(|back| (self::groups(&changed, &places), back)));
        }
        Meaning::Move(kind) => move_to(window, groups, keys, To::System(kind), threads),
        Meaning::Delete => delete(window, groups, keys, threads),
    }
}

/// Sets `act` (Mark as Read or Unread, Star or Unstar) on the rows selected, whichever way they stand: Go To's rows
/// for the two ways of a verb, each making every row selected match it (rule 5).
pub fn set_mark(window: &MailWindow, act: Act) {
    let Some((rows, places)) = acting(window) else { return };
    let changed: Vec<FeedRow> = rows.iter().filter(|row| changes(act, row)).cloned().collect();
    if changed.is_empty() {
        return;
    }
    let groups = groups(&changed, &places);
    let undo = opposite(act).map(|back| (groups.clone(), back));
    marking(window, act, &changed);
    mark(window, groups, act, undo);
}

/// Whether `act` (a mark) takes the rows it changes out of a list: Unstar in Starred or under the Starred filter,
/// Mark as Read under the Unread filter. Search results are not filtered, so marks leave them as they are.
pub fn takes_rows_out(act: Act, place: Option<Kind>, shape: &Shape, searching: bool) -> bool {
    if searching {
        return false;
    }
    match act {
        Act::Unstar => place == Some(Kind::Starred) || shape.starred,
        Act::Read => shape.unread,
        _ => false,
    }
}

/// A mark that takes rows out of the list shown (Unstar in Starred or under the Starred filter, Mark as Read under
/// the Unread filter) leaves as a move does: the row After Archiving or Deleting names is selected next.
fn marking(window: &MailWindow, act: Act, changed: &[FeedRow]) {
    if window.mark_takes_rows_out(act) {
        let keys: Vec<RowKey> = changed.iter().map(key_of).collect();
        leave(window, &keys);
    }
}

/// Whether `act` changes `row`.
fn changes(act: Act, row: &FeedRow) -> bool {
    match act {
        Act::Read => row.row.unread,
        Act::Unread => !row.row.unread,
        Act::Star => !row.row.starred,
        Act::Unstar => row.row.starred,
        _ => true,
    }
}

/// Sets a mark (read, unread, star, unstar); `undo` is what Ctrl+Z sets after it, on which rows.
fn mark(window: &MailWindow, groups: Vec<Group>, mark: Act, undo: Option<(Vec<Group>, Act)>) {
    let window = window.clone();
    tasks::run(
        async move {
            let mut pending = Vec::new();
            let mut failed = None;
            for group in &groups {
                match act(group, mark).await {
                    Ok(done) => pending.push(done),
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            (pending, failed)
        },
        move |(pending, failed)| {
            if let Some(problem) = failed {
                window.toast(&format!("Could not change the mail: {problem}"));
            }
            if let Some((groups, act)) = undo.filter(|(groups, _)| !groups.is_empty()) {
                window.push_undo(Undo::Marks { groups, act });
            }
            hear(&window, pending);
        },
    );
}

fn opposite(act: Act) -> Option<Act> {
    match act {
        Act::Read => Some(Act::Unread),
        Act::Unread => Some(Act::Read),
        Act::Star => Some(Act::Unstar),
        Act::Unstar => Some(Act::Star),
        _ => None,
    }
}

/// Where a move goes.
#[derive(Clone, Debug)]
pub enum To {
    /// Each account's own Inbox, Archive, Spam or Trash.
    System(Kind),
    /// A place for each group, in the order of the groups, `name` for the toast (Move to…).
    Each { dests: Vec<Dest>, name: String },
    /// A folder of this name in each account, made where the account has none (Move to…'s New Folder).
    New(String),
}

/// Where one group's rows go: its account's own folder, or one the account lacks, made first, level by level inside
/// `parent` (`cera_core::pickers::Make`). Undo takes the move back and leaves the folder made, as Proton's web app does.
#[derive(Clone, Debug)]
pub enum Dest {
    Has(u64),
    Make { parent: Option<u64>, path: Vec<String> },
}

/// How long making a folder or label may take before the move or the labels wait no longer.
const MAKING: Duration = Duration::from_secs(30);

/// The account's top-level folder or label of `name` (`kind` Folder or Label), made where it has none; `made` holds
/// what one picker made already, so an account with two groups gets one.
async fn place_named(
    account: &Arc<OpenAccount>,
    kind: Kind,
    name: &str,
    made: &mut Vec<(Arc<OpenAccount>, u64)>,
) -> Result<u64, MailError> {
    if let Some((_, id)) = made.iter().find(|(known, _)| Arc::ptr_eq(known, account)) {
        return Ok(*id);
    }
    let places = account.places().await?;
    let id = match named(&places, kind, name) {
        Some(id) => id,
        None => {
            let created = if kind == Kind::Label {
                account.create_label(name.trim(), colour_for(name)).await?
            } else {
                account.create_folder(name.trim(), colour_for(name), None, true).await?
            };
            account.made(created, MAKING).await?
        }
    };
    made.push((Arc::clone(account), id));
    Ok(id)
}

/// Moves the rows `to` a place, the next row selected once they leave the list.
pub fn move_to(window: &MailWindow, groups: Vec<Group>, keys: Vec<RowKey>, to: To, threads: bool) {
    let first = first_of(&keys);
    leave(window, &keys);
    let (window, count) = (window.clone(), keys.len());
    let words = match &to {
        To::System(kind) => moved_words(*kind, count, threads),
        To::Each { name, .. } | To::New(name) => format!("{} moved to {}", counted(count, threads, false), name.trim()),
    };
    let name = match &to {
        To::System(kind) => move_name(*kind).to_owned(),
        To::Each { name, .. } | To::New(name) => format!("Move to {}", name.trim()),
    };
    tasks::run(
        async move {
            let mut back = Vec::new();
            let mut pending = Vec::new();
            let mut failed = None;
            let mut made = Vec::new();
            // Every group's place first, folders made where an account lacks one: a place that cannot be had moves
            // nothing, so a move is never half done.
            let mut targets = Vec::new();
            for (at, group) in groups.iter().enumerate() {
                let target = match &to {
                    To::System(kind) => group.account.system_place(*kind).await.and_then(|found| {
                        found.ok_or_else(|| MailError::Sdk(format!("the account has no {kind:?} yet")))
                    }),
                    To::Each { dests, .. } => match dests.get(at) {
                        Some(Dest::Has(id)) => Ok(*id),
                        // Made once for the account, though it have two groups (conversations and messages).
                        Some(Dest::Make { parent, path }) => match made.iter().find(|(known, _)| Arc::ptr_eq(known, &group.account)) {
                            Some((_, id)) => Ok(*id),
                            None => group.account.make_folders(*parent, path, MAKING).await.inspect(|&id| made.push((Arc::clone(&group.account), id))),
                        },
                        None => Err(MailError::Sdk("no place for the account".into())),
                    },
                    To::New(name) => place_named(&group.account, Kind::Folder, name, &mut made).await,
                };
                match target {
                    Ok(target) => targets.push(target),
                    Err(error) => {
                        failed = Some(error.to_string());
                        break;
                    }
                }
            }
            if failed.is_some() {
                return (back, pending, failed);
            }
            for (group, target) in groups.iter().zip(targets) {
                match act(group, Act::MoveTo(target)).await {
                    Ok(mut done) => {
                        if let Some(take_back) = done.take_back() {
                            back.push((Arc::clone(&group.account), take_back));
                        }
                        pending.push(done);
                    }
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            (back, pending, failed)
        },
        move |(back, pending, failed)| {
            if let Some(problem) = failed {
                window.toast(&format!("Could not move the mail: {problem}"));
            }
            if !back.is_empty() {
                window.push_undo(Undo::TakeBack { back, first, name, count, threads });
                window.toast_with_undo(&words);
            }
            hear(&window, pending);
        },
    );
}

/// Changes the rows' labels (Label As…): each group's change, in the order of the groups, and `new` a label made (or
/// found) in each account and added; `words` is the toast's. Rows listed under a label taken off them leave the list,
/// and the next row is selected.
pub fn label(window: &MailWindow, groups: Vec<(Group, LabelChange)>, new: Option<String>, keys: Vec<RowKey>, words: String) {
    let leaves = groups.iter().any(|(group, change)| change.remove.contains(&group.place));
    // Undo selects the first row again when it comes back, as after a move.
    let first = if leaves { first_of(&keys) } else { None };
    if leaves {
        leave(window, &keys);
    }
    let (count, threads) = (keys.len(), groups.iter().all(|(group, _)| group.threads));
    let window = window.clone();
    tasks::run(
        async move {
            let mut back = Vec::new();
            let mut pending = Vec::new();
            let mut failed = None;
            let mut made = Vec::new();
            // The label found or made in every account first: one that cannot be had labels nothing, never half.
            let mut changes = Vec::new();
            for (group, mut change) in groups {
                if let Some(name) = &new {
                    match place_named(&group.account, Kind::Label, name, &mut made).await {
                        Ok(id) if !change.add.contains(&id) => change.add.push(id),
                        Ok(_) => {}
                        Err(error) => {
                            failed = Some(error.to_string());
                            break;
                        }
                    }
                }
                changes.push((group, change));
            }
            if failed.is_some() {
                return (back, pending, failed);
            }
            for (group, change) in changes {
                match group.account.label_as(group.threads, group.place, &group.ids, &change.add, &change.remove).await {
                    Ok(mut done) => {
                        if let Some(take_back) = done.take_back() {
                            back.push((Arc::clone(&group.account), take_back));
                        }
                        pending.push(done);
                    }
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            (back, pending, failed)
        },
        move |(back, pending, failed)| {
            if let Some(problem) = failed {
                window.toast(&format!("Could not label the mail: {problem}"));
            }
            if !back.is_empty() {
                window.push_undo(Undo::TakeBack { back, first, name: "Label change".to_owned(), count, threads });
                window.toast_with_undo(&words);
            }
            hear(&window, pending);
        },
    );
}

/// Deletes the rows for good, once the person confirms; never undone.
fn delete(window: &MailWindow, groups: Vec<Group>, keys: Vec<RowKey>, threads: bool) {
    let dialog = adw::AlertDialog::new(
        Some("Delete Forever?"),
        Some(&format!("{} will be deleted for good. This cannot be undone.", counted(keys.len(), threads, true))),
    );
    dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete Forever")]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let (target, in_pane) = (window.clone(), IN_PANE.get());
    dialog.connect_response(None, move |_, response| {
        if response != "delete" {
            return;
        }
        if !in_pane {
            leaving(&target, &keys);
        }
        let (window, groups) = (target.clone(), groups.clone());
        tasks::run(
            async move {
                let mut pending = Vec::new();
                let mut failed = None;
                for group in &groups {
                    match act(group, Act::Delete { from: group.place }).await {
                        Ok(done) => pending.push(done),
                        Err(error) => failed = Some(error.to_string()),
                    }
                }
                (pending, failed)
            },
            move |(pending, failed)| {
                if let Some(problem) = failed {
                    window.toast(&format!("Could not delete the mail: {problem}"));
                }
                hear(&window, pending);
            },
        );
    });
    dialog.present(Some(window.window()));
}

/// Takes back the last change that can still be taken back, and says what was undone, or why nothing was (R12): a
/// change older than [`cera_core::actions::UNDO_FOR`] is no longer offered, and a move whose rows the store no longer
/// has where the move put them (moved on, or deleted, elsewhere) is not undone at all, since Proton's own undo would
/// put them back from wherever they are now.
pub fn undo(window: &MailWindow) {
    let Some(last) = window.pop_undo() else {
        window.toast("Nothing to undo");
        return;
    };
    match last {
        Undo::TakeBack { back, first, name, count, threads } => {
            let window = window.clone();
            tasks::run(
                async move {
                    // Every account's rows are looked at before any is undone: nothing is half done.
                    for (account, take_back) in &back {
                        account.undoable(take_back).await.map_err(Refused::Not)?;
                    }
                    for (account, take_back) in back {
                        account.take_back(take_back).await.map_err(|error| Refused::Failed(error.to_string()))?;
                    }
                    Ok::<_, Refused>(())
                },
                move |undone| match undone {
                    Ok(()) => {
                        if let Some(first) = first {
                            window.with_list(|list| list.select_when_listed(first));
                        }
                        window.toast(&undone_words(&name, count, threads));
                    }
                    Err(Refused::Not(why)) => window.toast(&not_undone_words(count, threads, why)),
                    Err(Refused::Failed(problem)) => window.toast(&format!("Could not undo: {problem}")),
                },
            );
        }
        Undo::Marks { groups, act } => {
            let window = window.clone();
            tasks::run(
                async move {
                    // A mark is set back on the rows the store still has: the rest were deleted elsewhere.
                    let (mut kept, mut total, mut left) = (Vec::new(), 0, 0);
                    for mut group in groups {
                        total += group.ids.len();
                        if let Ok(existing) = group.account.existing(group.threads, &group.ids).await {
                            group.ids = existing;
                        }
                        left += group.ids.len();
                        if !group.ids.is_empty() {
                            kept.push(group);
                        }
                    }
                    (kept, total, left)
                },
                move |(kept, total, left)| {
                    if left < total {
                        window.toast(&if left == 0 {
                            format!("Not undone: {}", if total == 1 { "it was deleted since" } else { "they were deleted since" })
                        } else {
                            format!("Undone for {left} of {total} rows: the rest were deleted since")
                        });
                    }
                    if !kept.is_empty() {
                        mark(&window, kept, act, None);
                    }
                },
            );
        }
        Undo::Again(again) => crate::again::undo(window, again),
        Undo::Send(key) => crate::sending::undo(key),
    }
}

/// Why an undo did not happen: the store says the rows are no longer as the change left them, or the SDK failed.
enum Refused {
    Not(NotUndone),
    Failed(String),
}

/// A move's name for the toast that undoes it: "Archive", "Move to Trash".
fn move_name(kind: Kind) -> String {
    match kind {
        Kind::Archive => "Archive".to_owned(),
        Kind::Trash => "Move to Trash".to_owned(),
        Kind::Spam => "Move to Spam".to_owned(),
        Kind::Inbox => "Move to Inbox".to_owned(),
        _ => "Move".to_owned(),
    }
}

/// What an undo did, in words: "Archive undone: the conversation is back where it was".
fn undone_words(name: &str, count: usize, threads: bool) -> String {
    let (what, back) = if count == 1 { (counted(count, threads, true).to_lowercase(), "is back where it was") } else { (counted(count, threads, true), "are back where they were") };
    format!("{name} undone: {what} {back}")
}

/// Why an undo did not happen, in words: "Not undone: the conversation was moved elsewhere since".
pub(crate) fn not_undone_words(count: usize, threads: bool, why: NotUndone) -> String {
    format!("Not undone: {} {}", counted(count, threads, true).to_lowercase(), why.why(count > 1))
}

/// Listens for Proton's answers to changes, and says so if Proton refused one (the SDK has put the store back).
pub fn hear(window: &MailWindow, pending: Vec<Pending>) {
    if pending.is_empty() {
        return;
    }
    let window = window.clone();
    tasks::run(
        async move {
            for done in pending {
                if let Err(error) = done.done(WAIT).await
                    && !matches!(error, MailError::Timeout(_))
                {
                    return Some(error.to_string());
                }
            }
            None
        },
        move |refused| {
            if let Some(problem) = refused {
                window.toast(&format!("Proton did not take the change: {problem}"));
            }
        },
    );
}

/// "Conversation", "3 messages": the rows a command acted on, `capital` at the start of a sentence.
pub fn counted(count: usize, threads: bool, capital: bool) -> String {
    match (count, threads, capital) {
        (1, true, true) => "The conversation".to_owned(),
        (1, false, true) => "The message".to_owned(),
        (1, true, false) => "Conversation".to_owned(),
        (1, false, false) => "Message".to_owned(),
        (_, true, _) => format!("{count} conversations"),
        (_, false, _) => format!("{count} messages"),
    }
}

/// A move's toast: "Conversation archived", "3 messages moved to Trash".
fn moved_words(kind: Kind, count: usize, threads: bool) -> String {
    let what = counted(count, threads, false);
    match kind {
        Kind::Archive => format!("{what} archived"),
        Kind::Trash => format!("{what} moved to Trash"),
        Kind::Spam => format!("{what} moved to Spam"),
        Kind::Inbox => format!("{what} moved to Inbox"),
        other => format!("{what} moved to {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use cera_core::mail::MessageRow;

    use super::*;

    /// Unstar in Starred or under the Starred filter and Mark as Read under the Unread filter take the row out of the
    /// list, so they follow After Archiving or Deleting as a move does; nothing else, and nothing in search results.
    #[test]
    fn a_mark_that_takes_rows_out_follows_the_rule() {
        let none = Shape::default();
        let starred = Shape { starred: true, ..Shape::default() };
        let unread = Shape { unread: true, ..Shape::default() };
        assert!(takes_rows_out(Act::Unstar, Some(Kind::Starred), &none, false));
        assert!(takes_rows_out(Act::Unstar, Some(Kind::Inbox), &starred, false));
        assert!(takes_rows_out(Act::Read, Some(Kind::Inbox), &unread, false));
        assert!(!takes_rows_out(Act::Unstar, Some(Kind::Inbox), &none, false));
        assert!(!takes_rows_out(Act::Read, Some(Kind::Inbox), &none, false));
        assert!(!takes_rows_out(Act::Unread, Some(Kind::Inbox), &unread, false));
        assert!(!takes_rows_out(Act::Star, Some(Kind::Starred), &starred, false));
        assert!(!takes_rows_out(Act::Unstar, None, &starred, true), "search results are not filtered");
    }

    fn row(unread: bool, starred: bool) -> FeedRow {
        FeedRow {
            account: 0,
            found: None,
            row: MessageRow {
                trashed: false,
                id: 1,
                conversation: true,
                from: String::new(),
                from_name: String::new(),
                to: String::new(),
                subject: String::new(),
                time: 0,
                unread,
                messages: 1,
                starred,
                attachments: false,
                size: 0,
                draft: false,
                recipients: Vec::new(),
                labels: Vec::new(),
                senders: Vec::new(),
                addressees: Vec::new(),
            },
        }
    }

    #[test]
    fn commands_turn_around_as_the_rows_stand() {
        let unread = [row(true, false), row(false, false)];
        let read = [row(false, true)];
        assert_eq!(meaning(Verb::Read, &unread, None), Some(Meaning::Mark(Act::Read)), "any unread: read them all");
        assert_eq!(meaning(Verb::Read, &read, None), Some(Meaning::Mark(Act::Unread)));
        assert_eq!(meaning(Verb::Star, &unread, None), Some(Meaning::Mark(Act::Star)));
        assert_eq!(meaning(Verb::Star, &read, None), Some(Meaning::Mark(Act::Unstar)));
        assert_eq!(menu_words(&read, Some(Kind::Spam)), ["Mark as Unread", "Unstar", "Not Spam"]);
        assert_eq!(menu_words(&unread, Some(Kind::Inbox)), ["Mark as Read", "Star", "Move to Spam"]);
    }

    #[test]
    fn moves_go_where_the_place_says() {
        let rows = [row(false, false)];
        assert_eq!(meaning(Verb::Spam, &rows, Some(Kind::Inbox)), Some(Meaning::Move(Kind::Spam)));
        assert_eq!(meaning(Verb::Spam, &rows, Some(Kind::Spam)), Some(Meaning::Move(Kind::Inbox)), "Not Spam");
        assert_eq!(meaning(Verb::Archive, &rows, Some(Kind::Archive)), None, "already there");
        assert_eq!(meaning(Verb::Trash, &rows, None), Some(Meaning::Move(Kind::Trash)));
        assert_eq!(meaning(Verb::DeleteForever, &rows, Some(Kind::Inbox)), None);
        assert_eq!(meaning(Verb::DeleteForever, &rows, Some(Kind::Trash)), Some(Meaning::Delete));
        assert_eq!(meaning(Verb::DeleteForever, &rows, Some(Kind::Drafts)), Some(Meaning::Delete), "as Proton's web app");
        assert_eq!(meaning(Verb::DeleteForever, &rows, Some(Kind::Sent)), Some(Meaning::Delete));
    }

    #[test]
    fn undo_sets_back_only_what_changed() {
        assert!(changes(Act::Read, &row(true, false)));
        assert!(!changes(Act::Read, &row(false, false)), "a read row stays read after Undo");
        assert!(changes(Act::Unstar, &row(false, true)));
        assert!(!changes(Act::Star, &row(false, true)));
    }

    #[test]
    fn an_undo_says_what_it_did_or_why_it_did_not() {
        assert_eq!(undone_words("Archive", 1, true), "Archive undone: the conversation is back where it was");
        assert_eq!(undone_words("Move to Trash", 3, false), "Move to Trash undone: 3 messages are back where they were");
        assert_eq!(not_undone_words(1, true, NotUndone::Moved), "Not undone: the conversation was moved elsewhere since");
        assert_eq!(not_undone_words(2, false, NotUndone::Deleted), "Not undone: 2 messages were deleted since");
        assert_eq!(move_name(Kind::Spam), "Move to Spam");
        assert_eq!(move_name(Kind::Archive), "Archive");
    }

    #[test]
    fn toasts_count_what_moved() {
        assert_eq!(moved_words(Kind::Archive, 1, true), "Conversation archived");
        assert_eq!(moved_words(Kind::Trash, 3, false), "3 messages moved to Trash");
        assert_eq!(counted(1, false, true), "The message");
    }

    /// An account signed out takes its undo entries with it; the others' stay, in their order.
    #[test]
    fn undo_entries_of_a_closed_account_go() {
        let (jane, john) = (Arc::new("Jane"), Arc::new("John"));
        let mut entries = vec![(Arc::clone(&jane), 1), (Arc::clone(&john), 2), (Arc::clone(&jane), 3), (Arc::clone(&john), 4)];
        retain_open(&mut entries, &[Arc::clone(&john)], |(account, _)| account);
        assert_eq!(entries.iter().map(|(_, id)| *id).collect::<Vec<_>>(), [2, 4]);
        retain_open(&mut entries, &[], |(account, _)| account);
        assert!(entries.is_empty(), "no account open: nothing to take back");
        assert!(Undo::Send(7).keep_open(&[]), "a send on its way is not an account's session");
    }
}
