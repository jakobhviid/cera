//! Move to… and Label As… on GNOME (DESIGN.md, "Go To and the keyboard"): Go To narrowed to one verb, the same list
//! (`crate::goto`) over what the core offers for the rows selected (`cera_core::pickers`), in the core's rows
//! (`cera_core::goto`), each saying what Enter does. Opened by their keys they are the top level and Escape closes them;
//! from Go To's "Move to…  ›" and "Label As…  ›" they open in Go To's place and Escape goes back.
//!
//! - **Move to…** (Ctrl+Shift+M): "Move to Receipts", Enter moves; the first row before anything is typed is the one
//!   used most lately, marked "Suggested", so Ctrl+Shift+M, Return is Move to Suggested Folder. The last row is "New
//!   Folder “…”" for the text typed, shown only when no folder has that name.
//! - **Label As…** (Ctrl+B): "Label As Travel" where no row selected has it, "Remove Label Travel" where every row has
//!   it, both where some have it, each with how many it changes (rule 5). Enter does it, one change with one Undo, and
//!   closes. The last row is "New Label “…”", made and added.
//!
//! What is picked is learned per typed text in `pickers.json`, on this device only, as Go To learns in `goto.json`.

use std::cell::RefCell;
use std::rc::Rc;

use cera_core::commands::Platform;
use cera_core::goto::{Creates, Way, creation_note, label_pick, label_rows, move_rows};
use cera_core::pickers::{AccountLabels, LabelTarget, Target, favorites_first, label_targets, move_targets, without_room};
use cera_core::places::{Kind as PlaceKind, Places};

use crate::goto::{Before, Create, Level};
use crate::mail_window::MailWindow;
use crate::triage::{self, Selection, To};

/// The open accounts' labels, by their place, as the rows' notes name them.
pub fn account_names(window: &MailWindow) -> Vec<String> {
    (0..window.open_account_count()).map(|at| window.account_label(at)).collect()
}

/// Where Move to… can move the rows selected, the Favorites first in their order (DESIGN.md, "The sidebar").
pub fn move_targets_for(window: &MailWindow, selection: &Selection) -> Vec<Target> {
    let places = window.account_places();
    let accounts: Vec<&Places> = places.iter().collect();
    let favorites: Vec<Vec<(usize, u64)>> =
        (1..=window.favorites_listed().len()).filter_map(|number| window.favorite_row(number)).map(|row| row.places).collect();
    favorites_first(move_targets(&accounts, &selection.touched), &favorites)
}

/// The labels the rows selected can be given or have taken off, with how many of them have each once read
/// ([`triage::read_labels`]; none counted before).
pub fn label_targets_for(window: &MailWindow, selection: &Selection) -> Vec<LabelTarget> {
    let places = window.account_places();
    let mut accounts: Vec<usize> = Vec::new();
    for touched in &selection.touched {
        if !accounts.contains(&touched.account) {
            accounts.push(touched.account);
        }
    }
    let none = Vec::new();
    let labels: Vec<AccountLabels<'_>> = accounts
        .iter()
        .filter_map(|&account| {
            let counts = selection
                .labels
                .iter()
                .flatten()
                .find(|(known, _)| *known == account)
                .map_or(&none, |(_, counts)| counts);
            places.get(account).map(|places| AccountLabels { account, places, counts })
        })
        .collect();
    label_targets(&labels)
}

/// Moves the rows selected to `target`, making it first in an account that lacks it (`cera_core::pickers::move_to`).
fn move_into(window: &MailWindow, selection: Selection, target: &Target) {
    let Some(to) = cera_core::pickers::move_to(&selection.touched, target) else { return };
    triage::move_to(window, selection.groups, selection.keys, to, selection.threads);
}

/// Move to… over the rows selected, as a list: from Ctrl+Shift+M, or Go To's "Move to…  ›".
pub fn move_level(window: &MailWindow) -> Option<Level> {
    let selection = triage::selection(window)?;
    let targets = move_targets_for(window, &selection);
    let names = targets.iter().map(|target| target.name.clone()).collect();
    let accounts = account_names(window);
    let rows = move_rows(&targets, Platform::Linux, &accounts);
    let places = window.account_places();
    let full = without_room(&places.iter().collect::<Vec<_>>(), &selection.touched, PlaceKind::Folder);
    let create = Create { note: creation_note(&full, Creates::Folder, &accounts), ..Create::new(Creates::Folder, names) };
    let (target_window, selection) = (window.clone(), RefCell::new(Some(selection)));
    Some(Level {
        title: cera_core::pickers::MOVE_TITLE.to_owned(),
        placeholder: cera_core::pickers::MOVE_PLACEHOLDER.to_owned(),
        header: None,
        person_card: None,
        rows,
        before: Before::All,
        create: Some(create),
        reads: None,
        reads_first: false,
        line: None,
        search: None,
        suggest: true,
        learned: window.pickers(),
        act: Rc::new(move |row, typed| {
            let selection = selection.borrow_mut().take()?;
            selection.clone().acting(|| {
                if row.id == "new:" {
                    let to = To::New(typed.trim().to_owned());
                    triage::move_to(&target_window, selection.groups, selection.keys, to, selection.threads);
                } else if let Some(target) = row.id.strip_prefix("move:").and_then(|key| targets.iter().find(|target| target.key == key)) {
                    move_into(&target_window, selection, target);
                }
            });
            None
        }),
    })
}

/// Label As… over `selection`, its labels read, as a list: from Ctrl+B, or Go To's "Label As…  ›". None while the
/// labels are not known, since its rows could not say which way Enter goes.
pub fn label_level(window: &MailWindow, selection: Selection) -> Option<Level> {
    selection.labels.as_ref()?;
    let targets = label_targets_for(window, &selection);
    let names = targets.iter().map(|target| target.name.clone()).collect();
    let accounts = account_names(window);
    let rows = label_rows(&targets, selection.keys.len(), &accounts);
    let places = window.account_places();
    let full = without_room(&places.iter().collect::<Vec<_>>(), &selection.touched, PlaceKind::Label);
    let create = Create { note: creation_note(&full, Creates::Label, &accounts), ..Create::new(Creates::Label, names) };
    let (target_window, selection) = (window.clone(), RefCell::new(Some(selection)));
    Some(Level {
        title: cera_core::pickers::LABEL_TITLE.to_owned(),
        placeholder: cera_core::pickers::LABEL_PLACEHOLDER.to_owned(),
        header: None,
        person_card: None,
        rows,
        before: Before::All,
        create: Some(create),
        reads: None,
        reads_first: false,
        line: None,
        search: None,
        suggest: false,
        learned: window.pickers(),
        act: Rc::new(move |row, typed| {
            let selection = selection.borrow_mut().take()?;
            selection.clone().acting(|| {
                if row.id == "new:" {
                    new_label(&target_window, selection, typed.trim());
                } else if let Some((way, key)) = label_pick(&row.id)
                    && let Some(target) = targets.iter().find(|target| target.key == key)
                {
                    apply_label(&target_window, selection, target, way);
                }
            });
            None
        }),
    })
}

/// Move to… over the rows selected (Ctrl+Shift+M).
pub fn move_to(window: &MailWindow) {
    if let Some(level) = move_level(window) {
        window.goto().open(window.window(), level, "");
    }
}

/// Label As… over the rows selected (Ctrl+B), once their labels are read from the store.
pub fn label_as(window: &MailWindow) {
    let Some(selection) = triage::selection(window) else { return };
    let target = window.clone();
    triage::read_labels(window, selection, move |selection| {
        if let Some(level) = label_level(&target, selection) {
            target.goto().open(target.window(), level, "");
        }
    });
}

/// Go To's "Move to <name>": the move to the target with `key`, if the rows selected can go there.
pub fn move_by_key(window: &MailWindow, key: &str) {
    let Some(selection) = triage::selection(window) else { return };
    let targets = move_targets_for(window, &selection);
    if let Some(target) = targets.iter().find(|target| target.key == key) {
        window.pickers().learn(&format!("move:{key}"), "");
        move_into(window, selection, target);
    }
}

/// Go To's "Label As <name>" and "Remove Label <name>": the row's label added to or taken from every row selected.
pub fn label_by_row(window: &MailWindow, id: &str) {
    let Some((way, key)) = label_pick(id) else { return };
    let Some(selection) = triage::selection(window) else { return };
    let targets = label_targets_for(window, &selection);
    let Some(target) = targets.iter().find(|target| target.key == key) else { return };
    window.pickers().learn(id, "");
    apply_label(window, selection, target, way);
}

/// Adds `target` to every row selected, or takes it from every row: one change, one Undo (`cera_core::pickers::labelled`).
fn apply_label(window: &MailWindow, selection: Selection, target: &LabelTarget, way: Way) {
    let (count, threads) = (selection.keys.len(), selection.threads);
    let Some((groups, made, words)) = cera_core::pickers::labelled(&selection.groups, &selection.touched, target, way, count, threads) else { return };
    triage::label(window, groups, made, selection.keys, words);
}

/// New Label “…”: made in each account the selection touches (or found there by its name) and added to every row.
fn new_label(window: &MailWindow, selection: Selection, name: &str) {
    let Some((groups, words)) = cera_core::pickers::new_label(&selection.groups, &selection.touched, name, selection.keys.len(), selection.threads) else { return };
    triage::label(window, groups, Some(name.to_owned()), selection.keys, words);
}
