//! Triage (DESIGN.md, "Go To and the keyboard", the triage flow; `docs/shortcuts.md`, "Mail list and triage"): what
//! the person does to the rows selected, by key, header bar or menu. Each change is in the store at once (the SDK's
//! queue takes it to Proton, and puts the store back if Proton refuses); rows that leave the list hand the selection
//! to the next row; every change is undone with Ctrl+Z, and a move also by its toast's Undo.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::actions::{Act, Pending, TakeBack};
use cera_core::core::OpenAccount;
use cera_core::mail::MailError;
use cera_core::places::Kind;
use cera_core::views::feed::FeedRow;

use crate::mail_window::MailWindow;
use crate::message_list::{RowKey, key_of};
use crate::tasks;

/// How long a change may wait for Proton's answer before the window stops listening (the queue keeps trying).
const WAIT: Duration = Duration::from_secs(120);
/// How many changes Ctrl+Z can take back.
pub const KEPT: usize = 30;

/// A triage command, over the rows selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Archive,
    Trash,
    /// Move to Spam; Not Spam (back to the Inbox) in Spam.
    Spam,
    /// Mark as Read; Mark as Unread when every row is read.
    Read,
    /// Star; Unstar when every row is starred.
    Star,
    DeleteForever,
}

/// What Ctrl+Z takes back.
pub enum Undo {
    /// Moves, taken back by the SDK (cancelled if Proton has not got them yet); the first row moved is selected
    /// again once it is back.
    Moves { back: Vec<(Arc<OpenAccount>, TakeBack)>, first: Option<RowKey> },
    /// Marks, taken back by the opposite mark.
    Marks { groups: Vec<Group>, act: Act },
}

/// The selected rows of one account and one kind (conversations or messages), and the place they are listed in.
#[derive(Clone)]
pub struct Group {
    account: Arc<OpenAccount>,
    place: u64,
    threads: bool,
    ids: Vec<u64>,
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
        Verb::Read if rows.iter().any(|row| row.row.unread) => Some(Meaning::Mark(Act::Read)),
        Verb::Read => Some(Meaning::Mark(Act::Unread)),
        Verb::Star if rows.iter().any(|row| !row.row.starred) => Some(Meaning::Mark(Act::Star)),
        Verb::Star => Some(Meaning::Mark(Act::Unstar)),
        Verb::DeleteForever => matches!(here, Some(Kind::Trash | Kind::Spam)).then_some(Meaning::Delete),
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

/// Whether Delete Forever is offered: in Trash and Spam only, as Proton offers it.
pub fn deletes_forever(here: Option<Kind>) -> bool {
    matches!(here, Some(Kind::Trash | Kind::Spam))
}

/// Does `verb` to the rows selected in the window's list.
pub fn run(window: &MailWindow, verb: Verb) {
    let Some((rows, places)) = window.with_list(|list| (list.selected(), list.places())) else { return };
    if rows.is_empty() {
        return;
    }
    let here = window.kind();
    let Some(meaning) = meaning(verb, &rows, here) else {
        if verb == Verb::DeleteForever {
            window.toast("Only mail in Trash or Spam can be deleted forever");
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
            mark(window, groups, act, opposite(act).map(|back| (self::groups(&changed, &places), back)));
        }
        Meaning::Move(kind) => move_to(window, groups, keys, kind, threads),
        Meaning::Delete => delete(window, groups, keys, threads),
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

/// Moves the rows to the account's own place of `kind`, the next row selected once they leave the list.
fn move_to(window: &MailWindow, groups: Vec<Group>, keys: Vec<RowKey>, kind: Kind, threads: bool) {
    window.with_list(|list| list.select_after(&keys));
    let (window, count, first) = (window.clone(), keys.len(), keys.first().copied());
    tasks::run(
        async move {
            let mut back = Vec::new();
            let mut pending = Vec::new();
            let mut failed = None;
            for group in &groups {
                let target = match group.account.system_place(kind).await {
                    Ok(Some(target)) => target,
                    Ok(None) => {
                        failed = Some(format!("the account has no {kind:?} yet"));
                        continue;
                    }
                    Err(error) => {
                        failed = Some(error.to_string());
                        continue;
                    }
                };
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
                window.push_undo(Undo::Moves { back, first });
                window.toast_with_undo(&moved_words(kind, count, threads));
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
    let target = window.clone();
    dialog.connect_response(None, move |_, response| {
        if response != "delete" {
            return;
        }
        target.with_list(|list| list.select_after(&keys));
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

/// Takes back the last change.
pub fn undo(window: &MailWindow) {
    let Some(last) = window.pop_undo() else { return };
    match last {
        Undo::Moves { back, first } => {
            if let Some(first) = first {
                window.with_list(|list| list.select_when_listed(first));
            }
            let window = window.clone();
            tasks::run(
                async move {
                    for (account, take_back) in back {
                        account.take_back(take_back).await.map_err(|error| error.to_string())?;
                    }
                    Ok::<_, String>(())
                },
                move |undone| {
                    if let Err(problem) = undone {
                        window.toast(&format!("Could not undo: {problem}"));
                    }
                },
            );
        }
        Undo::Marks { groups, act } => mark(window, groups, act, None),
    }
}

/// Listens for Proton's answers to changes, and says so if Proton refused one (the SDK has put the store back).
fn hear(window: &MailWindow, pending: Vec<Pending>) {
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
fn counted(count: usize, threads: bool, capital: bool) -> String {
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

    fn row(unread: bool, starred: bool) -> FeedRow {
        FeedRow {
            account: 0,
            row: MessageRow {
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
    }

    #[test]
    fn undo_sets_back_only_what_changed() {
        assert!(changes(Act::Read, &row(true, false)));
        assert!(!changes(Act::Read, &row(false, false)), "a read row stays read after Undo");
        assert!(changes(Act::Unstar, &row(false, true)));
        assert!(!changes(Act::Star, &row(false, true)));
    }

    #[test]
    fn toasts_count_what_moved() {
        assert_eq!(moved_words(Kind::Archive, 1, true), "Conversation archived");
        assert_eq!(moved_words(Kind::Trash, 3, false), "3 messages moved to Trash");
        assert_eq!(counted(1, false, true), "The message");
    }
}
