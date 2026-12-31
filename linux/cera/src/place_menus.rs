//! What the sidebar's context menus and its headings' buttons do (DESIGN.md, "The sidebar", "Context menus"): Mark All
//! as Read, New Folder…, New Label…, New Subfolder…, Rename…, Move to Folder…, Colour, Delete…, Empty Spam… and Empty
//! Trash…. Each writes
//! through the core (`cera_core::places`, `cera_core::actions`), which puts it in the store at once and sends it to
//! Proton from the SDK's queue; each that destroys asks first, and Mark All as Read is undone by the toast and Ctrl+Z
//! as the triage marks are. The same commands, from Go To or their keys, act on the place listed.

use std::cell::RefCell;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::pickers::colour_for;
use cera_core::places::{Kind, Places, name_problem};
use gtk::gio;

use crate::mail_window::MailWindow;
use crate::sidebar::{ColourOffer, PlaceAction, Selected};
use crate::tasks;
use crate::triage::{self, Group, Undo};

/// The window's actions for the commands that act on the place listed: Mark All as Read, Empty Spam…, Empty Trash…,
/// New Folder… and New Label… (`cera_core::commands`).
pub fn add_actions(window: &MailWindow) {
    let commands = [
        ("mark-all-read", PlaceAction::MarkAllRead),
        ("empty-spam", PlaceAction::Empty),
        ("empty-trash", PlaceAction::Empty),
        ("new-folder", PlaceAction::NewFolder),
        ("new-label", PlaceAction::NewLabel),
    ];
    for (name, action) in commands {
        let simple = gio::SimpleAction::new(name, None);
        let this = window.clone();
        simple.connect_activate(move |_, _| {
            // Over search results the list is not the place's: the commands wait for it.
            if this.searching() {
                return;
            }
            let Some(here) = this.selected() else { return };
            let wanted = match name {
                "empty-spam" => Some(Kind::Spam),
                "empty-trash" => Some(Kind::Trash),
                _ => here.kind,
            };
            if here.kind == wanted {
                run(&this, action.clone(), here);
            }
        });
        window.window().add_action(&simple);
    }
}

/// Does `action` on the row `target`.
pub fn run(window: &MailWindow, action: PlaceAction, target: Selected) {
    match action {
        PlaceAction::MarkAllRead => mark_all_read(window, &target),
        PlaceAction::NewFolder => create(window, &target, Kind::Folder, None),
        PlaceAction::NewLabel => create(window, &target, Kind::Label, None),
        PlaceAction::NewSubfolder => {
            if let Some(&(account, parent)) = target.places.first() {
                create(window, &target, Kind::Folder, Some((account, parent)));
            }
        }
        PlaceAction::Rename => rename(window, &target),
        PlaceAction::MoveFolder => move_folder(window, &target),
        PlaceAction::Colour(hex) => recolour(window, &target, &hex),
        PlaceAction::Delete => delete(window, &target),
        PlaceAction::Empty => empty(window, &target),
    }
}

/// What the row stands for: the open accounts that hold its places, with each place.
fn accounts_of(window: &MailWindow, target: &Selected) -> Vec<(usize, Arc<OpenAccount>, u64)> {
    target.places.iter().filter_map(|&(account, id)| Some((account, window.open_account(account)?, id))).collect()
}

/// "is already empty", or "is already empty in every account" for a merged row.
fn everywhere(target: &Selected) -> &'static str {
    if target.places.len() > 1 { " in every account" } else { "" }
}

fn messages(count: u64) -> String {
    if count == 1 { "1 message".to_owned() } else { format!("{count} messages") }
}

/// Mark All as Read: every unread message in the place (in each account's, for a merged row), as one change that the
/// toast's Undo and Ctrl+Z take back, marking those messages unread again.
fn mark_all_read(window: &MailWindow, target: &Selected) {
    let places = accounts_of(window, target);
    let (window, title, where_) = (window.clone(), target.title.clone(), everywhere(target));
    tasks::run(
        async move {
            let mut done = Vec::new();
            let mut failed = None;
            for (_, account, place) in places {
                match account.mark_place_read(place).await {
                    Ok((unread, pending)) => done.push((account, place, unread, pending)),
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            (done, failed)
        },
        move |(done, failed)| {
            let had_problem = failed.is_some();
            if let Some(problem) = failed {
                window.toast(&format!("Could not mark the mail as read: {problem}"));
            }
            let count: usize = done.iter().map(|(_, _, unread, _)| unread.messages.len()).sum();
            if count == 0 {
                if !had_problem {
                    window.toast(&format!("Nothing unread in {title}{where_}"));
                }
                return;
            }
            let groups: Vec<Group> = done
                .iter()
                .filter(|(_, _, unread, _)| !unread.messages.is_empty())
                .map(|(account, place, unread, _)| Group {
                    account: Arc::clone(account),
                    place: *place,
                    threads: false,
                    ids: unread.messages.clone(),
                })
                .collect();
            window.push_undo(Undo::Marks { groups, act: Act::Unread });
            window.toast_with_undo(&format!("{} marked as read", messages(count as u64)));
            triage::hear(&window, done.into_iter().map(|(_, _, _, pending)| pending).collect());
        },
    );
}

/// New Folder…, New Label… and New Subfolder…: asks for the name, then makes it in the accounts the row stands for (a
/// heading's account; for a merged row or a place, the accounts it holds; with none, every open account) or inside the
/// folder `inside`.
fn create(window: &MailWindow, target: &Selected, kind: Kind, inside: Option<(usize, u64)>) {
    let accounts: Vec<(usize, Arc<OpenAccount>)> = match (target.heading(), inside) {
        (_, Some((account, _))) => window.open_account(account).map(|open| (account, open)).into_iter().collect(),
        (Some(account), None) => window.open_account(account).map(|open| (account, open)).into_iter().collect(),
        (None, None) => {
            let mut held: Vec<usize> = target.places.iter().map(|&(account, _)| account).collect();
            held.dedup();
            if held.is_empty() {
                held = (0..window.open_account_count()).collect();
            }
            held.into_iter().filter_map(|account| window.open_account(account).map(|open| (account, open))).collect()
        }
    };
    if accounts.is_empty() {
        return;
    }
    let heading = match (kind, inside.is_some()) {
        (Kind::Label, _) => "New Label",
        (_, true) => "New Subfolder",
        _ => "New Folder",
    };
    let body = match (&inside, accounts.len()) {
        (Some(_), _) => format!("Inside “{}”.", target.title),
        (None, 1) if window.open_account_count() > 1 => format!("For {}.", window.account_label(accounts[0].0)),
        (None, 1) => String::new(),
        (None, _) => "Made in each of your accounts.".to_owned(),
    };
    let places: Vec<Places> = window.account_places();
    let held: Vec<usize> = accounts.iter().map(|(account, _)| *account).collect();
    let problem = {
        let held = held.clone();
        move |name: &str| {
            // Made where it is missing; a problem only where every account has it already.
            let problems: Vec<Option<&'static str>> =
                held.iter().map(|&account| places.get(account).and_then(|places| name_problem(places, kind, name, None))).collect();
            if problems.iter().all(Option::is_some) { problems.into_iter().next().flatten() } else { None }
        }
    };
    let window_for = window.clone();
    let parent = inside.map(|(_, parent)| parent);
    ask_name(window, heading, &body, "", "_Create", problem, move |name| {
        let name = name.trim().to_owned();
        let accounts = accounts.clone();
        let made_in = window_for.clone();
        let existing = made_in.account_places();
        tasks::run(
            async move {
                let mut pending = Vec::new();
                let mut failed = None;
                for (account, open) in accounts {
                    if existing.get(account).and_then(|places| name_problem(places, kind, &name, None)).is_some() {
                        continue;
                    }
                    let colour = colour_for(&name);
                    let created = if kind == Kind::Label {
                        open.create_label(&name, colour).await
                    } else {
                        open.create_folder(&name, colour, parent, true).await
                    };
                    match created {
                        Ok(created) => pending.push(created.pending),
                        Err(error) => failed = Some(error.to_string()),
                    }
                }
                (pending, failed)
            },
            move |(pending, failed)| {
                if let Some(problem) = failed {
                    window_for.toast(&format!("Could not make it: {problem}"));
                }
                triage::hear(&window_for, pending);
            },
        );
    });
}

/// Rename…: asks for the new name, then renames the folder or label.
fn rename(window: &MailWindow, target: &Selected) {
    let (Some(kind), Some(&(account, id))) = (target.kind, target.places.first()) else { return };
    let Some(open) = window.open_account(account) else { return };
    let places = window.account_places();
    let problem = move |name: &str| places.get(account).and_then(|places| name_problem(places, kind, name, Some(id)));
    let heading = if kind == Kind::Label { "Rename Label" } else { "Rename Folder" };
    let window_for = window.clone();
    ask_name(window, heading, "", &target.title, "_Rename", problem, move |name| {
        let window = window_for.clone();
        tasks::run(async move { open.rename_place(id, &name).await.map_err(|error| error.to_string()) }, move |result| match result {
            Ok(pending) => triage::hear(&window, vec![pending]),
            Err(problem) => window.toast(&format!("Could not rename it: {problem}")),
        });
    });
}

/// Move to Folder…: asks which folder to put the folder in (the web app's parent picker: "No parent folder", then the
/// folders at the top and one level down, never the folder itself or one inside it), then moves it there.
fn move_folder(window: &MailWindow, target: &Selected) {
    let Some(&(account, id)) = target.places.first() else { return };
    let Some(open) = window.open_account(account) else { return };
    let Some(places) = window.account_places().get(account).cloned() else { return };
    let shown_on = window.window().clone();
    let window = window.clone();
    ask_parent(&shown_on, &target.title, &places, id, move |parent| {
        let shown = window.clone();
        tasks::run(async move { open.move_folder(id, parent).await.map_err(|error| error.to_string()) }, move |result| match result {
            Ok(Some(pending)) => triage::hear(&shown, vec![pending]),
            Ok(None) => {}
            Err(problem) => shown.toast(&format!("Could not move the folder: {problem}")),
        });
    });
}

/// The folders a folder may go in, as the web app's picker words them: "No Parent Folder" first, each folder after
/// with a dot for each level ("∙ Clients"), and the one it is in chosen.
pub fn parent_list(places: &Places, folder: Option<u64>) -> (Vec<Option<u64>>, Vec<String>, u32) {
    let choices = cera_core::places::parent_choices(places, folder);
    let current = folder.and_then(|folder| cera_core::places::parent_of(places, folder));
    let mut ids = vec![None];
    let mut words = vec!["No Parent Folder".to_owned()];
    for choice in choices {
        ids.push(Some(choice.id));
        words.push(format!("{}{}", " ∙ ".repeat(choice.level), choice.name));
    }
    let chosen = ids.iter().position(|id| *id == current).unwrap_or(0);
    (ids, words, u32::try_from(chosen).unwrap_or(0))
}

/// Asks which folder `id` (named `title`) goes in; `then` gets the choice when Move is pressed and it changed.
pub fn ask_parent(parent: &impl IsA<gtk::Widget>, title: &str, places: &Places, id: u64, then: impl FnOnce(Option<u64>) + 'static) {
    let (ids, words, chosen) = parent_list(places, Some(id));
    let dialog = adw::AlertDialog::new(Some(&format!("Move “{title}”")), Some("Into the folder chosen, or to the top with no parent folder."));
    dialog.add_responses(&[("cancel", "_Cancel"), ("move", "_Move")]);
    dialog.set_response_appearance("move", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("move"));
    dialog.set_close_response("cancel");
    let names: Vec<&str> = words.iter().map(String::as_str).collect();
    let list = gtk::DropDown::from_strings(&names);
    list.set_selected(chosen);
    list.update_property(&[gtk::accessible::Property::Label("Parent Folder")]);
    dialog.set_extra_child(Some(&list));
    let (shown, then) = (list.clone(), RefCell::new(Some(then)));
    dialog.connect_response(Some("move"), move |_, _| {
        let picked = ids.get(shown.selected() as usize).copied().flatten();
        if shown.selected() != chosen
            && let Some(then) = then.borrow_mut().take()
        {
            then(picked);
        }
    });
    dialog.present(Some(parent));
}

/// Colour: gives the folder or label one of Proton's colours. On an account with folder colours off it also turns
/// "Use folder colors" on (one request), so the folders draw their colours at once, and a toast naming the account
/// offers Undo, which turns it off again (DESIGN.md, "The sidebar", "Context menus"; maintainer, 2026-12-31).
fn recolour(window: &MailWindow, target: &Selected, hex: &str) {
    let Some(&(account, id)) = target.places.first() else { return };
    let Some(open) = window.open_account(account) else { return };
    let turn_on = target.colour_offer == ColourOffer::Off;
    let (window, hex) = (window.clone(), hex.to_owned());
    tasks::run(async move { open.recolour_place(id, &hex).await.map_err(|error| error.to_string()).map(|pending| (pending, open)) }, move |result| match result {
        Ok((pending, open)) => {
            triage::hear(&window, vec![pending]);
            if turn_on {
                turn_folder_colours_on(&window, account, open);
            }
        }
        Err(problem) => window.toast(&format!("Could not change the colour: {problem}")),
    });
}

/// "Use folder colors" turned on for the account at `account`, with a toast naming it whose Undo turns it off again.
fn turn_folder_colours_on(window: &MailWindow, account: usize, open: Arc<OpenAccount>) {
    let window = window.clone();
    let asked = Arc::clone(&open);
    tasks::run(async move { asked.set_folder_colour(false, true).await.map_err(|error| error.to_string()) }, move |result| {
        if let Err(problem) = result {
            window.toast(&format!("Could not turn folder colours on: {problem}"));
            return;
        }
        let toast = adw::Toast::builder().title(folder_colours_on_words(&window.account_label(account))).button_label("Undo").build();
        let again = window.clone();
        toast.connect_button_clicked(move |_| {
            let (window, open) = (again.clone(), Arc::clone(&open));
            tasks::run(async move { open.set_folder_colour(false, false).await.map_err(|error| error.to_string()) }, move |result| {
                if let Err(problem) = result {
                    window.toast(&format!("Could not turn folder colours off: {problem}"));
                }
            });
        });
        window.add_toast(&toast);
    });
}

/// The toast's words when a colour chosen turned folder colours on for the account named `account`.
pub fn folder_colours_on_words(account: &str) -> String {
    format!("Folder colours turned on for {account}")
}

/// What deleting a folder or label does to its `count` messages, for the question asked first. Proton keeps the
/// messages of a deleted folder in All Mail alone (seen on the lab accounts, 2026-12-27), and those of a deleted
/// label where they are.
pub fn delete_body(label: bool, count: u64) -> String {
    match (label, count) {
        (true, 0) => "No message has this label.".to_owned(),
        (true, _) => format!("The label is taken off its {}. The messages stay where they are.", messages(count)),
        (false, 0) => "The folder and the folders inside it are deleted. The folder holds no messages itself.".to_owned(),
        (false, _) => format!("The folder and the folders inside it are deleted. Its {} stay in All Mail.", messages(count)),
    }
}

/// Delete…: asks first, saying how many messages are in it, then deletes the folder (and the folders in it) or label.
fn delete(window: &MailWindow, target: &Selected) {
    let (Some(kind), Some(&(account, id))) = (target.kind, target.places.first()) else { return };
    let Some(open) = window.open_account(account) else { return };
    let (window, title) = (window.clone(), target.title.clone());
    let asked = Arc::clone(&open);
    tasks::run(async move { asked.messages_in(id).await.unwrap_or(0) }, move |count| {
        let what = if kind == Kind::Label { "label" } else { "folder" };
        let body = delete_body(kind == Kind::Label, count);
        let dialog = adw::AlertDialog::new(Some(&format!("Delete the {what} “{title}”?")), Some(&body));
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let again = window.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "delete" {
                return;
            }
            let (window, open) = (again.clone(), Arc::clone(&open));
            tasks::run(async move { open.delete_place(id).await.map_err(|error| error.to_string()) }, move |result| match result {
                Ok(pending) => triage::hear(&window, vec![pending]),
                Err(problem) => window.toast(&format!("Could not delete it: {problem}")),
            });
        });
        dialog.present(Some(window.window()));
    });
}

/// Empty Spam… and Empty Trash…: asks first, saying how many messages (and if there are none, saying so instead),
/// then deletes them all for good, in each account's for a merged row.
fn empty(window: &MailWindow, target: &Selected) {
    let Some(kind) = target.kind.filter(|kind| matches!(kind, Kind::Spam | Kind::Trash)) else { return };
    let places = accounts_of(window, target);
    let name = if kind == Kind::Spam { "Spam" } else { "Trash" };
    let (window, title, where_) = (window.clone(), target.title.clone(), everywhere(target));
    let counting = places.clone();
    tasks::run(
        async move {
            let mut total = 0;
            for (_, account, place) in counting {
                total += account.messages_in(place).await.unwrap_or(0);
            }
            total
        },
        move |total| {
            if total == 0 {
                window.toast(&format!("{title} is already empty{where_}"));
                return;
            }
            let body = format!("{} will be deleted for good. This cannot be undone.", messages(total));
            let dialog = adw::AlertDialog::new(Some(&format!("Empty {name}?")), Some(&body));
            dialog.add_responses(&[("cancel", "_Cancel"), ("empty", &format!("_Empty {name}"))]);
            dialog.set_response_appearance("empty", adw::ResponseAppearance::Destructive);
            dialog.set_close_response("cancel");
            let again = window.clone();
            dialog.connect_response(None, move |_, response| {
                if response != "empty" {
                    return;
                }
                let (window, places) = (again.clone(), places.clone());
                tasks::run(
                    async move {
                        let mut pending = Vec::new();
                        let mut failed = None;
                        for (_, account, place) in places {
                            match account.empty_place(place).await {
                                Ok(done) => pending.push(done),
                                Err(error) => failed = Some(error.to_string()),
                            }
                        }
                        (pending, failed)
                    },
                    move |(pending, failed)| {
                        match failed {
                            Some(problem) => window.toast(&format!("Could not empty {name}: {problem}")),
                            None => window.toast(&format!("{name} emptied")),
                        }
                        triage::hear(&window, pending);
                    },
                );
            });
            dialog.present(Some(window.window()));
        },
    );
}

/// A small dialog asking for a name (a folder's or label's), its button off while `problem` says the name cannot be
/// used (and saying why); `then` gets the name when the button is pressed or Return is.
fn ask_name(
    window: &MailWindow,
    heading: &str,
    body: &str,
    initial: &str,
    button: &str,
    problem: impl Fn(&str) -> Option<&'static str> + 'static,
    then: impl FnOnce(String) + 'static,
) {
    let dialog = adw::AlertDialog::new(Some(heading), (!body.is_empty()).then_some(body));
    dialog.add_responses(&[("cancel", "_Cancel"), ("ok", button)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    let entry = gtk::Entry::builder().text(initial).activates_default(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(heading)]);
    let why = gtk::Label::builder().xalign(0.0).css_classes(["caption", "dimmed"]).build();
    let extra = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    extra.append(&entry);
    extra.append(&why);
    dialog.set_extra_child(Some(&extra));
    let check = {
        let (dialog, why) = (dialog.clone(), why.clone());
        move |name: &str| {
            let found = problem(name);
            // Nothing is said before anything is typed; the button waits all the same.
            why.set_label(if name.trim().is_empty() { "" } else { found.unwrap_or("") });
            dialog.set_response_enabled("ok", found.is_none());
        }
    };
    check(initial);
    entry.connect_changed(move |entry| check(&entry.text()));
    let entered = entry.clone();
    let then = RefCell::new(Some(then));
    dialog.connect_response(None, move |_, response| {
        if response == "ok"
            && let Some(then) = then.borrow_mut().take()
        {
            then(entered.text().to_string());
        }
    });
    dialog.set_focus(Some(&entry));
    dialog.present(Some(window.window()));
}
