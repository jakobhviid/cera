//! Triage (DESIGN.md, "Go To and the keyboard", the triage flow; `docs/shortcuts.md`, "Mail list and triage"): what
//! the person does to the rows selected, by key, header bar or menu, drawn: the toasts, the dialog and the selection.
//! What each command means, which requests make it, what its toast says and the window's Undo are the core's
//! (`cera_core::triage`), the same for the Mac's windows. Move to… and Label As… (`crate::pickers`) act through here
//! too.

use std::sync::Arc;

use adw::prelude::*;
use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::pickers::{LabelChange, Touched};
use cera_core::triage::{self as rules, Done, Failed, Meaning, Refused};
pub use cera_core::triage::{AccountCounts, Dest, Group, To, Undo, Verb, counted, deletes_forever, menu_words, takes_rows_out};
use cera_core::views::feed::FeedRow;

use crate::mail_window::MailWindow;
use crate::message_list::{RowKey, key_of};
use crate::tasks;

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
    let groups = rules::groups(&rows, &places);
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
    tasks::run(rules::label_counts(reads), move |read| {
        match read {
            Ok(each) => selection.labels = Some(each),
            Err(problem) => window.toast(&rules::labels_unread_words(&problem)),
        }
        then(selection);
    });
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
/// After Archiving or Deleting names is selected next (`cera_core::triage::follows`). Both only when one of the rows
/// is selected: a hover button acts on a row the person is not reading, and the row being read stays as it is.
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
    let Some(meaning) = rules::meaning(verb, &rows, window.kind()) else {
        if verb == Verb::DeleteForever {
            window.toast(rules::NOT_DELETABLE);
        }
        return;
    };
    let groups = rules::groups(&rows, &places);
    let keys: Vec<RowKey> = rows.iter().map(key_of).collect();
    let threads = rows.iter().all(|row| row.row.conversation);
    match meaning {
        Meaning::Mark(act) => {
            let changed = rules::changed(act, &rows);
            marking(window, act, &changed);
            mark(window, groups, act, rules::opposite(act).map(|back| (rules::groups(&changed, &places), back)));
        }
        Meaning::Move(kind) => move_to(window, groups, keys, To::System(kind), threads),
        Meaning::Delete => delete(window, groups, keys, threads),
    }
}

/// Sets `act` (Mark as Read or Unread, Star or Unstar) on the rows selected, whichever way they stand: Go To's rows
/// for the two ways of a verb, each making every row selected match it (rule 5).
pub fn set_mark(window: &MailWindow, act: Act) {
    let Some((rows, places)) = acting(window) else { return };
    let changed = rules::changed(act, &rows);
    if changed.is_empty() {
        return;
    }
    let groups = rules::groups(&changed, &places);
    let undo = rules::opposite(act).map(|back| (groups.clone(), back));
    marking(window, act, &changed);
    mark(window, groups, act, undo);
}

/// A mark that takes rows out of the list shown (`cera_core::triage::takes_rows_out`) leaves as a move does: the row
/// After Archiving or Deleting names is selected next.
fn marking(window: &MailWindow, act: Act, changed: &[FeedRow]) {
    if window.mark_takes_rows_out(act) {
        let keys: Vec<RowKey> = changed.iter().map(key_of).collect();
        leave(window, &keys);
    }
}

/// Says what failed of `done`, keeps its Undo and listens for Proton's answers.
fn after(window: &MailWindow, done: Done, failed: Failed, undo: impl FnOnce(Vec<(Arc<OpenAccount>, cera_core::actions::TakeBack)>) -> Option<(Undo, String)>) {
    if let Some(problem) = done.failed {
        window.toast(&rules::failed_words(failed, &problem));
    }
    if !done.back.is_empty()
        && let Some((entry, words)) = undo(done.back)
    {
        window.push_undo(entry);
        window.toast_with_undo(&words);
    }
    hear(window, done.pending);
}

/// Sets a mark (read, unread, star, unstar); `undo` is what Ctrl+Z sets after it, on which rows.
fn mark(window: &MailWindow, groups: Vec<Group>, mark: Act, undo: Option<(Vec<Group>, Act)>) {
    let window = window.clone();
    tasks::run(async move { rules::mark(&groups, mark).await }, move |done| {
        if let Some(problem) = &done.failed {
            window.toast(&rules::failed_words(Failed::Mark, problem));
        }
        if let Some((groups, act)) = undo.filter(|(groups, _)| !groups.is_empty()) {
            window.push_undo(Undo::Marks { groups, act });
        }
        hear(&window, done.pending);
    });
}

/// Moves the rows `to` a place, the next row selected once they leave the list.
pub fn move_to(window: &MailWindow, groups: Vec<Group>, keys: Vec<RowKey>, to: To, threads: bool) {
    let first = first_of(&keys);
    leave(window, &keys);
    let (window, count) = (window.clone(), keys.len());
    let (words, name) = rules::move_words(&to, count, threads);
    tasks::run(async move { rules::move_to(&groups, &to).await }, move |done| {
        after(&window, done, Failed::Move, |back| Some((Undo::TakeBack { back, first, name, count, threads }, words)));
    });
}

/// Changes the rows' labels (Label As…): each group's change, in the order of the groups, and `new` a label made (or
/// found) in each account and added; `words` is the toast's. Rows listed under a label taken off them leave the list,
/// and the next row is selected.
pub fn label(window: &MailWindow, groups: Vec<(Group, LabelChange)>, new: Option<String>, keys: Vec<RowKey>, words: String) {
    let leaves = rules::labels_take_rows_out(&groups);
    // Undo selects the first row again when it comes back, as after a move.
    let first = if leaves { first_of(&keys) } else { None };
    if leaves {
        leave(window, &keys);
    }
    let (count, threads) = (keys.len(), groups.iter().all(|(group, _)| group.threads));
    let window = window.clone();
    tasks::run(rules::label(groups, new), move |done| {
        after(&window, done, Failed::Label, |back| {
            Some((Undo::TakeBack { back, first, name: rules::LABEL_CHANGE.to_owned(), count, threads }, words))
        });
    });
}

/// Deletes the rows for good, once the person confirms; never undone.
fn delete(window: &MailWindow, groups: Vec<Group>, keys: Vec<RowKey>, threads: bool) {
    let (title, words) = rules::delete_words(keys.len(), threads);
    let dialog = adw::AlertDialog::new(Some(title), Some(&words));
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
        tasks::run(async move { rules::delete(&groups).await }, move |done| after(&window, done, Failed::Delete, |_| None));
    });
    dialog.present(Some(window.window()));
}

/// Takes back the last change that can still be taken back, and says what was undone, or why nothing was (R12;
/// `cera_core::triage::take_back`).
pub fn undo(window: &MailWindow) {
    let Some(last) = window.pop_undo() else {
        window.toast(rules::NOTHING_TO_UNDO);
        return;
    };
    match last {
        Undo::TakeBack { back, first, name, count, threads } => {
            let window = window.clone();
            tasks::run(rules::take_back(back), move |undone| match undone {
                Ok(()) => {
                    if let Some(first) = first {
                        window.with_list(|list| list.select_when_listed(first));
                    }
                    window.toast(&rules::undone_words(&name, count, threads));
                }
                Err(Refused::Not(why)) => window.toast(&rules::not_undone_words(count, threads, why)),
                Err(Refused::Failed(problem)) => window.toast(&rules::undo_failed_words(&problem)),
            });
        }
        Undo::Marks { groups, act } => {
            let window = window.clone();
            tasks::run(rules::still_there(groups), move |(kept, words)| {
                if let Some(words) = words {
                    window.toast(&words);
                }
                if !kept.is_empty() {
                    mark(&window, kept, act, None);
                }
            });
        }
        Undo::Again(again) => crate::again::undo(window, again),
        Undo::Send(key) => crate::sending::undo(key),
    }
}

/// Listens for Proton's answers to changes, and says so if Proton refused one (the SDK has put the store back).
pub fn hear(window: &MailWindow, pending: Vec<cera_core::actions::Pending>) {
    if pending.is_empty() {
        return;
    }
    let window = window.clone();
    tasks::run(rules::hear(pending), move |refused| {
        if let Some(words) = refused {
            window.toast(&words);
        }
    });
}
