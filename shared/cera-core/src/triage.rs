//! Triage (DESIGN.md, "Go To and the keyboard", the triage flow; `docs/shortcuts.md`, "Mail list and triage"): what a
//! command does to the rows a window acted on, which requests make it and in what order, what its toast says, and the
//! window's one Undo with its ten minutes. A window draws the toasts, the dialog and the selection; everything it
//! would otherwise decide is here, so GNOME's windows and the Mac's say and do the same (ROADMAP.md, M3, "Nothing in
//! Swift decides").
//!
//! Each change is in the store at once (the SDK's queue takes it to Proton, and puts the store back if Proton
//! refuses); rows that leave the list hand the selection to the row Preferences' After Archiving or Deleting names
//! ([`follows`]); every change is undone with Ctrl+Z, and a move also by its toast's Undo, for
//! [`crate::actions::UNDO_FOR`] after it was made ([`Undos`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::actions::{Act, NotUndone, Pending, TakeBack};
use crate::core::OpenAccount;
use crate::goto::{Held, Way, toggled};
use crate::mail::MailError;
use crate::pickers::{LabelChange, colour_for, named};
use crate::places::Kind;
use crate::preferences::AfterMove;
use crate::views::feed::FeedRow;
use crate::views::shape::Shape;

pub mod again;

pub use again::Again;

/// How long a change may wait for Proton's answer before the window stops listening (the queue keeps trying).
pub const WAIT: Duration = Duration::from_secs(120);
/// How many changes Ctrl+Z can take back, each for [`crate::actions::UNDO_FOR`] after it was made.
pub const KEPT: usize = 30;
/// How long making a folder or label may take before the move or the labels wait no longer.
pub const MAKING: Duration = Duration::from_secs(30);

/// A row in a window's list, by its account's place among the window's open accounts, its ID, and whether it is a
/// conversation.
pub type RowKey = (usize, u64, bool);

pub fn key_of(row: &FeedRow) -> RowKey {
    (row.account, row.row.id, row.row.conversation)
}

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

/// What a command does to the rows it acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    Mark(Act),
    Move(Kind),
    Delete,
}

/// What `verb` does to `rows` listed in `here`: the mark it sets, or the place it moves them to. None when it does
/// nothing here (Archive in Archive, Delete Forever outside the places that offer it: [`NOT_DELETABLE`]).
pub fn meaning(verb: Verb, rows: &[FeedRow], here: Option<Kind>) -> Option<Meaning> {
    let to = |kind: Kind| (here != Some(kind)).then_some(Meaning::Move(kind));
    match verb {
        Verb::Archive => to(Kind::Archive),
        Verb::Trash => to(Kind::Trash),
        Verb::Spam if here == Some(Kind::Spam) => Some(Meaning::Move(Kind::Inbox)),
        Verb::Spam => to(Kind::Spam),
        // The way the key goes is Go To's, so the key shown on Go To's row is the key that does it.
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

/// What a window says when Delete Forever is asked where it is not offered.
pub const NOT_DELETABLE: &str = "Only mail in Trash, Spam, Drafts or Sent can be deleted forever";

/// The menu's words for the commands that turn around, as the rows selected stand: Mark as Read or Unread, Star or
/// Unstar, Move to Spam or Not Spam.
pub fn menu_words(rows: &[FeedRow], here: Option<Kind>) -> [&'static str; 3] {
    let read = if meaning(Verb::Read, rows, here) == Some(Meaning::Mark(Act::Unread)) { "Mark as Unread" } else { "Mark as Read" };
    let star = if meaning(Verb::Star, rows, here) == Some(Meaning::Mark(Act::Unstar)) { "Unstar" } else { "Star" };
    let spam = if here == Some(Kind::Spam) { "Not Spam" } else { "Move to Spam" };
    [read, star, spam]
}

/// Whether Delete Forever is offered: in Trash and Spam, and in Drafts and Sent, as Proton's web app offers its Delete
/// (`crate::commands::DELETES_FOREVER`).
pub fn deletes_forever(here: Option<Kind>) -> bool {
    here.is_some_and(|kind| crate::commands::DELETES_FOREVER.contains(&kind))
}

/// Whether `act` (a mark) takes the rows it changes out of a list: Unstar in Starred or under the Starred filter,
/// Mark as Read under the Unread filter. Search results are not filtered, so marks leave them as they are. Such a mark
/// leaves as a move does: the row After Archiving or Deleting names is selected next.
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

/// Whether `act` changes `row`.
pub fn changes(act: Act, row: &FeedRow) -> bool {
    match act {
        Act::Read => row.row.unread,
        Act::Unread => !row.row.unread,
        Act::Star => !row.row.starred,
        Act::Unstar => row.row.starred,
        _ => true,
    }
}

/// The rows of `rows` that `act` changes: Undo sets back only those (reading three where one was unread leaves two
/// read after it).
pub fn changed(act: Act, rows: &[FeedRow]) -> Vec<FeedRow> {
    rows.iter().filter(|row| changes(act, row)).cloned().collect()
}

/// The mark that takes `act` back; none for anything but a mark.
pub fn opposite(act: Act) -> Option<Act> {
    match act {
        Act::Read => Some(Act::Unread),
        Act::Unread => Some(Act::Read),
        Act::Star => Some(Act::Unstar),
        Act::Unstar => Some(Act::Star),
        _ => None,
    }
}

/// The row selected once rows `leaving` a list of `keys` have gone, as Preferences' After Archiving or Deleting says,
/// and whether it is selected (Next by default, the one before at the list's end; Previous) or, with Back to the List,
/// only given the keyboard's focus with nothing selected. None when none of them is listed, or no row stays.
pub fn follows<K: PartialEq + Copy>(keys: &[K], leaving: &[K], after: AfterMove) -> Option<(K, bool)> {
    let positions: Vec<usize> = keys.iter().enumerate().filter(|(_, key)| leaving.contains(key)).map(|(at, _)| at).collect();
    if positions.is_empty() {
        return None;
    }
    let select = after != AfterMove::List;
    let pick = if select { after } else { AfterMove::Next };
    let next = pick.pick(keys.len(), &positions)?;
    Some((keys[next], select))
}

/// How long after a message of the conversation shown is acted on in the pane its row may still leave the list as by
/// the person's own act (it was the conversation's last message there), so the row After Archiving or Deleting names
/// is selected rather than an empty pane.
pub const MAY_LEAVE: Duration = Duration::from_secs(60);

/// The selected rows of one account and one kind (conversations or messages), and the place they are listed in.
#[derive(Clone)]
pub struct Group {
    pub account: Arc<OpenAccount>,
    pub place: u64,
    pub threads: bool,
    pub ids: Vec<u64>,
}

/// `rows` in groups by account and kind, each with its account and the place its rows are listed in (`places`, by
/// the rows' account index), in the accounts' order, conversations after messages.
pub fn groups(rows: &[FeedRow], places: &[(Arc<OpenAccount>, u64)]) -> Vec<Group> {
    let mut by: std::collections::BTreeMap<(usize, bool), Vec<u64>> = std::collections::BTreeMap::new();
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

/// Keeps of `items` those whose account (by identity, as a window tells accounts apart: one signed in again is another)
/// is among `open`.
pub fn retain_open<T, U>(items: &mut Vec<U>, open: &[Arc<T>], account: impl Fn(&U) -> &Arc<T>) {
    items.retain(|item| open.iter().any(|known| Arc::ptr_eq(known, account(item))));
}

/// One account's labels counted over its rows selected: its place among the window's open accounts, and how many rows
/// have each label.
pub type AccountCounts = (usize, Vec<(u64, usize)>);

/// How many rows of `reads` (each group with its account's place among the window's open accounts) have each label,
/// summed per account: one read of the store per group, no request to Proton.
pub async fn label_counts(reads: Vec<(usize, Group)>) -> Result<Vec<AccountCounts>, String> {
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
    Ok(each)
}

/// `act` on one group's rows: a conversation's through the place it is listed in.
pub async fn act(group: &Group, act: Act) -> Result<Pending, MailError> {
    if group.threads {
        group.account.act_on_threads(act, group.place, &group.ids).await
    } else {
        group.account.act(act, &group.ids).await
    }
}

/// What a change made: what takes it back (each account's), Proton's answers still to hear, and the last failure's
/// words, if one failed.
#[derive(Default)]
pub struct Done {
    pub back: Vec<(Arc<OpenAccount>, TakeBack)>,
    pub pending: Vec<Pending>,
    pub failed: Option<String>,
}

/// Sets a mark (read, unread, star, unstar) on each group's rows.
pub async fn mark(groups: &[Group], mark: Act) -> Done {
    let mut done = Done::default();
    for group in groups {
        match act(group, mark).await {
            Ok(pending) => done.pending.push(pending),
            Err(error) => done.failed = Some(error.to_string()),
        }
    }
    done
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
/// `parent` (`crate::pickers::Make`). Undo takes the move back and leaves the folder made, as Proton's web app does.
#[derive(Clone, Debug)]
pub enum Dest {
    Has(u64),
    Make { parent: Option<u64>, path: Vec<String> },
}

/// The account's top-level folder or label of `name` (`kind` Folder or Label), made where it has none; `made` holds
/// what one change made already, so an account with two groups gets one.
async fn place_named(account: &Arc<OpenAccount>, kind: Kind, name: &str, made: &mut Vec<(Arc<OpenAccount>, u64)>) -> Result<u64, MailError> {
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

/// Moves each group's rows `to` a place. Every group's place is had first, folders made where an account lacks one:
/// a place that cannot be had moves nothing, so a move is never half done.
pub async fn move_to(groups: &[Group], to: &To) -> Done {
    let mut done = Done::default();
    let mut made = Vec::new();
    let mut targets = Vec::new();
    for (at, group) in groups.iter().enumerate() {
        let target = match to {
            To::System(kind) => group
                .account
                .system_place(*kind)
                .await
                .and_then(|found| found.ok_or_else(|| MailError::Sdk(format!("the account has no {kind:?} yet")))),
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
                done.failed = Some(error.to_string());
                return done;
            }
        }
    }
    for (group, target) in groups.iter().zip(targets) {
        match act(group, Act::MoveTo(target)).await {
            Ok(mut pending) => {
                if let Some(take_back) = pending.take_back() {
                    done.back.push((Arc::clone(&group.account), take_back));
                }
                done.pending.push(pending);
            }
            Err(error) => done.failed = Some(error.to_string()),
        }
    }
    done
}

/// Whether a change of labels takes its rows out of the list: a label taken off the rows listed under it.
pub fn labels_take_rows_out(groups: &[(Group, LabelChange)]) -> bool {
    groups.iter().any(|(group, change)| change.remove.contains(&group.place))
}

/// Changes the rows' labels (Label As…): each group's change, and `new` a label found or made in each account and
/// added. The label is had in every account first: one that cannot be had labels nothing, never half.
pub async fn label(groups: Vec<(Group, LabelChange)>, new: Option<String>) -> Done {
    let mut done = Done::default();
    let mut made = Vec::new();
    let mut changes = Vec::new();
    for (group, mut change) in groups {
        if let Some(name) = &new {
            match place_named(&group.account, Kind::Label, name, &mut made).await {
                Ok(id) if !change.add.contains(&id) => change.add.push(id),
                Ok(_) => {}
                Err(error) => {
                    done.failed = Some(error.to_string());
                    return done;
                }
            }
        }
        changes.push((group, change));
    }
    for (group, change) in changes {
        match group.account.label_as(group.threads, group.place, &group.ids, &change.add, &change.remove).await {
            Ok(mut pending) => {
                if let Some(take_back) = pending.take_back() {
                    done.back.push((Arc::clone(&group.account), take_back));
                }
                done.pending.push(pending);
            }
            Err(error) => done.failed = Some(error.to_string()),
        }
    }
    done
}

/// Deletes each group's rows for good, from the place they are listed in; never undone.
pub async fn delete(groups: &[Group]) -> Done {
    let mut done = Done::default();
    for group in groups {
        match act(group, Act::Delete { from: group.place }).await {
            Ok(pending) => done.pending.push(pending),
            Err(error) => done.failed = Some(error.to_string()),
        }
    }
    done
}

/// Waits for Proton's answers to changes: the words to say if Proton refused one (the SDK has put the store back),
/// none if it took them or the window stopped waiting ([`WAIT`]; the queue keeps trying).
pub async fn hear(pending: Vec<Pending>) -> Option<String> {
    for done in pending {
        if let Err(error) = done.done(WAIT).await
            && !matches!(error, MailError::Timeout(_))
        {
            return Some(refused_words(&error.to_string()));
        }
    }
    None
}

/// Why an undo did not happen: the store says the rows are no longer as the change left them, or the SDK failed.
pub enum Refused {
    Not(NotUndone),
    Failed(String),
}

/// Takes a move or a change of labels back. Every account's rows are looked at before any is undone, so nothing is
/// half done; a move whose rows the store no longer has where it put them (moved on, or deleted, elsewhere) is not
/// undone at all, since Proton's own undo would put them back from wherever they are now (R12).
pub async fn take_back(back: Vec<(Arc<OpenAccount>, TakeBack)>) -> Result<(), Refused> {
    for (account, take_back) in &back {
        account.undoable(take_back).await.map_err(Refused::Not)?;
    }
    for (account, take_back) in back {
        account.take_back(take_back).await.map_err(|error| Refused::Failed(error.to_string()))?;
    }
    Ok(())
}

/// The groups of a mark to set back, with only the rows the store still has (the rest were deleted elsewhere), and
/// the words that say so when some are gone ([`still_there_words`]).
pub async fn still_there(groups: Vec<Group>) -> (Vec<Group>, Option<String>) {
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
    (kept, still_there_words(total, left))
}

/// What an undo of a mark says when only `left` of `total` rows are still there; none when all are.
pub fn still_there_words(total: usize, left: usize) -> Option<String> {
    (left < total).then(|| {
        if left == 0 {
            format!("Not undone: {}", if total == 1 { "it was deleted since" } else { "they were deleted since" })
        } else {
            format!("Undone for {left} of {total} rows: the rest were deleted since")
        }
    })
}

/// What Ctrl+Z takes back.
pub enum Undo {
    /// Moves and changes of labels, taken back by the SDK (cancelled if Proton has not got them yet); the first row
    /// moved is selected again once it is back. `name` is the change ("Archive", "Move to Trash", "Label change"),
    /// for the toast that says what was undone or why it was not (R12).
    TakeBack { back: Vec<(Arc<OpenAccount>, TakeBack)>, first: Option<RowKey>, name: String, count: usize, threads: bool },
    /// Marks, taken back by the opposite mark.
    Marks { groups: Vec<Group>, act: Act },
    /// A change of the sender's or the clock's, taken back by its opposite request ([`again`]): Unblock, Unsnooze.
    Again(Again),
    /// A message on its way (`crate::sending::flights`), while its toast offers Undo.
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

    /// Whether it is no longer offered after `age`: a send has its own toast and goes with it, never by age.
    fn expired(&self, age: Duration) -> bool {
        !matches!(self, Self::Send(_)) && crate::actions::undo_expired(age)
    }
}

/// A window's one Undo: its last [`KEPT`] changes, each offered for [`crate::actions::UNDO_FOR`].
#[derive(Default)]
pub struct Undos {
    entries: Vec<(Undo, Instant)>,
}

impl Undos {
    pub fn push(&mut self, undo: Undo) {
        self.push_at(undo, Instant::now());
    }

    fn push_at(&mut self, undo: Undo, made: Instant) {
        self.entries.push((undo, made));
        let over = self.entries.len().saturating_sub(KEPT);
        self.entries.drain(..over);
    }

    /// Drops the changes no longer offered for age.
    fn expire(&mut self, now: Instant) {
        self.entries.retain(|(undo, made)| !undo.expired(now.saturating_duration_since(*made)));
    }

    /// Whether there is a change to take back that is not too old.
    pub fn has(&mut self) -> bool {
        self.expire(Instant::now());
        !self.entries.is_empty()
    }

    /// The last change that can still be taken back, out of the list.
    pub fn pop(&mut self) -> Option<Undo> {
        self.pop_at(Instant::now())
    }

    fn pop_at(&mut self, now: Instant) -> Option<Undo> {
        self.expire(now);
        self.entries.pop().map(|(undo, _)| undo)
    }

    /// Takes out what `which` names: a send's Undo, once its toast is gone.
    pub fn forget(&mut self, which: impl Fn(&Undo) -> bool) {
        self.entries.retain(|(undo, _)| !which(undo));
    }

    /// Keeps only what accounts among `open` can take back; true when something was dropped.
    pub fn keep_open(&mut self, open: &[Arc<OpenAccount>]) -> bool {
        let before = self.entries.len();
        self.entries.retain_mut(|(undo, _)| undo.keep_open(open));
        self.entries.len() != before
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// What Ctrl+Z says with nothing to take back.
pub const NOTHING_TO_UNDO: &str = "Nothing to undo";

/// The confirmation Delete Forever asks first: its title and its words.
pub fn delete_words(count: usize, threads: bool) -> (&'static str, String) {
    ("Delete Forever?", format!("{} will be deleted for good. This cannot be undone.", counted(count, threads, true)))
}

/// The question Delete Forever asks on the Mac before it is sent ([`delete_words`], its button "Delete Forever"), as
/// GNOME's dialog asks it.
pub fn delete_question(count: usize, threads: bool) -> cera_wire::messages::Question {
    let (title, words) = delete_words(count, threads);
    cera_wire::messages::Question { title: title.to_owned(), words, confirm: "Delete Forever".to_owned(), cancel: "Cancel".to_owned(), destructive: true }
}

/// A move's toast and the name its undo says: "Conversation archived" and "Archive", "3 messages moved to Work" and
/// "Move to Work".
pub fn move_words(to: &To, count: usize, threads: bool) -> (String, String) {
    match to {
        To::System(kind) => (moved_words(*kind, count, threads), move_name(*kind)),
        To::Each { name, .. } | To::New(name) => {
            (format!("{} moved to {}", counted(count, threads, false), name.trim()), format!("Move to {}", name.trim()))
        }
    }
}

/// The name a change of labels' undo says.
pub const LABEL_CHANGE: &str = "Label change";

/// A failure's words, for each kind of change: "Could not move the mail: ...".
pub fn failed_words(meaning: Failed, problem: &str) -> String {
    let what = match meaning {
        Failed::Mark => "change",
        Failed::Move => "move",
        Failed::Label => "label",
        Failed::Delete => "delete",
    };
    format!("Could not {what} the mail: {problem}")
}

/// Which kind of change failed, for [`failed_words`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    Mark,
    Move,
    Label,
    Delete,
}

/// Proton refused a change: the SDK has put the store back.
pub fn refused_words(problem: &str) -> String {
    format!("Proton did not take the change: {problem}")
}

/// The labels of the rows selected could not be read.
pub fn labels_unread_words(problem: &str) -> String {
    format!("Could not read the labels: {problem}")
}

/// An undo failed in the SDK.
pub fn undo_failed_words(problem: &str) -> String {
    format!("Could not undo: {problem}")
}

/// A move's name for the toast that undoes it: "Archive", "Move to Trash".
pub fn move_name(kind: Kind) -> String {
    match kind {
        Kind::Archive => "Archive".to_owned(),
        Kind::Trash => "Move to Trash".to_owned(),
        Kind::Spam => "Move to Spam".to_owned(),
        Kind::Inbox => "Move to Inbox".to_owned(),
        _ => "Move".to_owned(),
    }
}

/// What an undo did, in words: "Archive undone: the conversation is back where it was".
pub fn undone_words(name: &str, count: usize, threads: bool) -> String {
    let (what, back) = if count == 1 {
        (counted(count, threads, true).to_lowercase(), "is back where it was")
    } else {
        (counted(count, threads, true), "are back where they were")
    };
    format!("{name} undone: {what} {back}")
}

/// Why an undo did not happen, in words: "Not undone: the conversation was moved elsewhere since".
pub fn not_undone_words(count: usize, threads: bool, why: NotUndone) -> String {
    format!("Not undone: {} {}", counted(count, threads, true).to_lowercase(), why.why(count > 1))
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
pub fn moved_words(kind: Kind, count: usize, threads: bool) -> String {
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
    use crate::mail::MessageRow;

    use super::*;

    /// Delete Forever destroys what it deletes, and says so on the wire: the Mac draws its button red from it.
    #[test]
    fn delete_forever_is_asked_as_destroying() {
        assert!(delete_question(2, false).destructive);
        assert!(!crate::rules::question("Apply Filter?", "w", "Apply").destructive, "a question asks, and destroys nothing unless it says");
    }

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
        FeedRow { account: 0, found: None, preview: None, row: MessageRow { id: 1, conversation: true, messages: 1, unread, starred, ..MessageRow::default() } }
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
        assert_eq!(changed(Act::Read, &[row(true, false), row(false, false)]).len(), 1);
        assert_eq!(opposite(Act::Read), Some(Act::Unread));
        assert_eq!(opposite(Act::Unstar), Some(Act::Star));
        assert_eq!(opposite(Act::Delete { from: 3 }), None);
    }

    #[test]
    fn an_undo_says_what_it_did_or_why_it_did_not() {
        assert_eq!(undone_words("Archive", 1, true), "Archive undone: the conversation is back where it was");
        assert_eq!(undone_words("Move to Trash", 3, false), "Move to Trash undone: 3 messages are back where they were");
        assert_eq!(not_undone_words(1, true, NotUndone::Moved), "Not undone: the conversation was moved elsewhere since");
        assert_eq!(not_undone_words(2, false, NotUndone::Deleted), "Not undone: 2 messages were deleted since");
        assert_eq!(move_name(Kind::Spam), "Move to Spam");
        assert_eq!(move_name(Kind::Archive), "Archive");
        assert_eq!(still_there_words(3, 3), None);
        assert_eq!(still_there_words(1, 0).as_deref(), Some("Not undone: it was deleted since"));
        assert_eq!(still_there_words(3, 0).as_deref(), Some("Not undone: they were deleted since"));
        assert_eq!(still_there_words(3, 2).as_deref(), Some("Undone for 2 of 3 rows: the rest were deleted since"));
    }

    #[test]
    fn toasts_count_what_moved() {
        assert_eq!(moved_words(Kind::Archive, 1, true), "Conversation archived");
        assert_eq!(moved_words(Kind::Trash, 3, false), "3 messages moved to Trash");
        assert_eq!(counted(1, false, true), "The message");
        let to = To::Each { dests: Vec::new(), name: " Work ".to_owned() };
        assert_eq!(move_words(&to, 2, true), ("2 conversations moved to Work".to_owned(), "Move to Work".to_owned()));
        assert_eq!(move_words(&To::System(Kind::Archive), 1, false), ("Message archived".to_owned(), "Archive".to_owned()));
        assert_eq!(delete_words(1, true).1, "The conversation will be deleted for good. This cannot be undone.");
        assert_eq!(failed_words(Failed::Move, "offline"), "Could not move the mail: offline");
        assert_eq!(failed_words(Failed::Mark, "offline"), "Could not change the mail: offline");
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

    /// Ctrl+Z offers the last thirty changes, each for ten minutes; a send's Undo goes with its toast, never by age.
    #[test]
    fn the_undo_list_keeps_thirty_changes_for_ten_minutes() {
        let start = Instant::now();
        let mut undos = Undos::default();
        for key in 0..40 {
            undos.push_at(Undo::Send(key), start);
        }
        assert_eq!(undos.len(), KEPT, "the oldest go past thirty");
        assert!(matches!(undos.pop_at(start), Some(Undo::Send(39))), "the last change first");
        let mut undos = Undos::default();
        undos.push_at(Undo::Marks { groups: Vec::new(), act: Act::Read }, start);
        undos.push_at(Undo::Send(1), start);
        let later = start + crate::actions::UNDO_FOR;
        assert!(matches!(undos.pop_at(later), Some(Undo::Send(1))));
        assert!(undos.pop_at(later).is_none(), "a mark ten minutes old is no longer offered");
        undos.push_at(Undo::Send(2), start);
        undos.push_at(Undo::Send(3), start);
        undos.forget(|undo| matches!(undo, Undo::Send(2)));
        assert!(matches!(undos.pop_at(start), Some(Undo::Send(3))));
        assert!(undos.is_empty());
    }

    /// The row selected after rows leave: the next by default, the one before at the list's end; Previous; and Back to
    /// the List gives the next row the focus alone.
    #[test]
    fn the_row_after_a_move_is_the_one_preferences_name() {
        let keys = [1, 2, 3, 4];
        assert_eq!(follows(&keys, &[2], AfterMove::Next), Some((3, true)));
        assert_eq!(follows(&keys, &[4], AfterMove::Next), Some((3, true)), "the one before at the end");
        assert_eq!(follows(&keys, &[2, 3], AfterMove::Previous), Some((1, true)));
        assert_eq!(follows(&keys, &[2], AfterMove::List), Some((3, false)), "focus alone, nothing selected");
        assert_eq!(follows(&keys, &[9], AfterMove::Next), None, "none of them listed");
        assert_eq!(follows(&keys, &keys, AfterMove::Next), None, "no row stays");
    }
}
