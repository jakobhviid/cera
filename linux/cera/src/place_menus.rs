//! What the sidebar's context menus and its headings' buttons do (DESIGN.md, "The sidebar", "Context menus"): Mark All
//! as Read, New Folder…, New Label…, New Subfolder…, Rename…, Move to Folder…, Colour, Delete…, Empty Spam… and Empty
//! Trash…. Each writes
//! through the core (`cera_core::places`, `cera_core::actions`), which puts it in the store at once and sends it to
//! Proton from the SDK's queue; each that destroys asks first, and Mark All as Read is undone by the toast and Ctrl+Z
//! as the triage marks are. The same commands, from Go To or their keys, act on the place listed. Pin, Unpin,
//! Hide from Sidebar, Show in Sidebar, Move Up and Move Down change what is pinned and hidden, which are kept on this computer
//! (`crate::favorites`).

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
        PlaceAction::Favorite | PlaceAction::Unfavorite | PlaceAction::MoveUp | PlaceAction::MoveDown | PlaceAction::Hide | PlaceAction::Show => {
            favorites(window, &action, &target);
        }
    }
}

/// Pin, Unpin, a pinned row's Move Up and Move Down, and Hide from Sidebar and Show in Sidebar: the core's act on the
/// places pinned and hidden (`cera_core::favorites`), kept on this computer and asking Proton nothing. A move is by the
/// pinned rows listed now, the same act as a drag one line over.
fn favorites(window: &MailWindow, action: &PlaceAction, target: &Selected) {
    let Some(pin) = target.pin.clone() else { return };
    let listed = window.favorites_listed();
    crate::favorites::change(|favorites| match action {
        PlaceAction::Favorite => favorites.pin(&pin),
        PlaceAction::Unfavorite => favorites.unpin(&pin),
        PlaceAction::MoveUp => favorites.step(&pin, false, &listed),
        PlaceAction::MoveDown => favorites.step(&pin, true, &listed),
        PlaceAction::Hide => favorites.hide(&pin),
        PlaceAction::Show => favorites.show(&pin),
        _ => false,
    });
}

/// What the row stands for: the open accounts that hold its places, with each place.
fn accounts_of(window: &MailWindow, target: &Selected) -> Vec<(usize, Arc<OpenAccount>, u64)> {
    target.places.iter().filter_map(|&(account, id)| Some((account, window.open_account(account)?, id))).collect()
}

/// A merged row acts in every account.
fn in_every_account(target: &Selected) -> bool {
    target.places.len() > 1
}

/// Mark All as Read: every unread message in the place (in each account's, for a merged row), as one change that the
/// toast's Undo and Ctrl+Z take back, marking those messages unread again.
fn mark_all_read(window: &MailWindow, target: &Selected) {
    let places = accounts_of(window, target);
    let (window, title, every) = (window.clone(), target.title.clone(), in_every_account(target));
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
                    window.toast(&cera_core::place_menus::marked_words(0, &title, every));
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
            window.toast_with_undo(&cera_core::place_menus::marked_words(count as u64, &title, every));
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
    let one = (accounts.len() == 1 && window.open_account_count() > 1).then(|| window.account_label(accounts[0].0));
    let prompt = cera_core::place_menus::create_prompt(kind == Kind::Label, inside.map(|_| target.title.as_str()), one.as_deref(), accounts.len() > 1);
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
    // The colour offers Automatic (the name's own, as the sidebar makes one) beside Proton's twenty (D-0060).
    ask_name(window, &prompt, true, problem, move |name, chosen| {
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
                    let colour = chosen.unwrap_or_else(|| colour_for(&name));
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
    let prompt = cera_core::place_menus::rename_prompt(kind == Kind::Label, &target.title);
    let window_for = window.clone();
    ask_name(window, &prompt, false, problem, move |name, _| {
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

/// The folders a folder may go in, as the web app's picker words them (`cera_core::place_menus::parent_list`).
pub fn parent_list(places: &Places, folder: Option<u64>) -> (Vec<Option<u64>>, Vec<String>, u32) {
    let (ids, words, chosen) = cera_core::place_menus::parent_list(places, folder);
    (ids, words, u32::try_from(chosen).unwrap_or(0))
}

/// Asks which folder `id` (named `title`) goes in; `then` gets the choice when Move is pressed and it changed.
pub fn ask_parent(parent: &impl IsA<gtk::Widget>, title: &str, places: &Places, id: u64, then: impl FnOnce(Option<u64>) + 'static) {
    let (ids, words, chosen) = parent_list(places, Some(id));
    let (heading, body) = cera_core::place_menus::move_prompt(title);
    let dialog = adw::AlertDialog::new(Some(&heading), Some(body));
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

pub use cera_core::place_menus::folder_colours_on_words;

/// Delete…: asks first, saying how many messages are in it, then deletes the folder (and the folders in it) or label.
fn delete(window: &MailWindow, target: &Selected) {
    let (Some(kind), Some(&(account, id))) = (target.kind, target.places.first()) else { return };
    let Some(open) = window.open_account(account) else { return };
    let (window, title, pin) = (window.clone(), target.title.clone(), target.pin.clone());
    let asked = Arc::clone(&open);
    tasks::run(async move { asked.messages_in(id).await.unwrap_or(0) }, move |count| {
        let (heading, body) = cera_core::place_menus::delete_question(kind == Kind::Label, &title, count);
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let again = window.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "delete" {
                return;
            }
            let (window, open, pin) = (again.clone(), Arc::clone(&open), pin.clone());
            tasks::run(async move { open.delete_place(id).await.map_err(|error| error.to_string()) }, move |result| match result {
                Ok(pending) => {
                    // A Favorite whose place is deleted goes with it.
                    if let Some(pin) = &pin {
                        crate::favorites::change(|favorites| favorites.unpin(pin));
                    }
                    triage::hear(&window, vec![pending]);
                }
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
    let (window, title, every) = (window.clone(), target.title.clone(), in_every_account(target));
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
            let (heading, body, button) = match cera_core::place_menus::empty_ask(name, &title, total, every) {
                cera_core::place_menus::EmptyAsk::Nothing(said) => {
                    window.toast(&said);
                    return;
                }
                cera_core::place_menus::EmptyAsk::Ask { title, body, button } => (title, body, button),
            };
            let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
            dialog.add_responses(&[("cancel", "_Cancel"), ("empty", &format!("_{button}"))]);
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
/// used (and saying why); `then` gets the name when the button is pressed or Return is, and with `coloured` the colour
/// chosen beside it: Proton's colour, or none for Automatic, the name's own (DESIGN.md, Preferences' Folders and Labels).
fn ask_name(
    window: &MailWindow,
    prompt: &cera_core::place_menus::NamePrompt,
    coloured: bool,
    problem: impl Fn(&str) -> Option<&'static str> + 'static,
    then: impl FnOnce(String, Option<&'static str>) + 'static,
) {
    let (heading, body, initial) = (prompt.heading.as_str(), prompt.body.as_str(), prompt.initial.as_str());
    let dialog = adw::AlertDialog::new(Some(heading), (!body.is_empty()).then_some(body));
    dialog.add_responses(&[("cancel", "_Cancel"), ("ok", &format!("_{}", prompt.button))]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    let entry = gtk::Entry::builder().text(initial).activates_default(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(heading)]);
    let why = gtk::Label::builder().xalign(0.0).css_classes(["caption", "dimmed"]).build();
    let extra = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    extra.append(&entry);
    extra.append(&why);
    // Colour: Automatic first, then Proton's twenty by their names; Return in the name still makes it.
    let palette = cera_core::places::palette();
    let colour = coloured.then(|| {
        let capitalised: Vec<String> = palette
            .iter()
            .map(|(name, _)| {
                let mut letters = name.chars();
                letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
            })
            .collect();
        let mut names = vec!["Automatic"];
        names.extend(capitalised.iter().map(String::as_str));
        let drop = gtk::DropDown::from_strings(&names);
        drop.set_hexpand(true);
        drop.update_property(&[gtk::accessible::Property::Label("Colour")]);
        drop.set_tooltip_text(Some("One of Proton\u{2019}s colours; Automatic picks one from the name"));
        let label = gtk::Label::builder().label("Colour").xalign(0.0).css_classes(["dimmed"]).build();
        label.set_mnemonic_widget(Some(&drop));
        let line = gtk::Box::builder().spacing(12).build();
        line.append(&label);
        line.append(&drop);
        extra.append(&line);
        drop
    });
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
            // Index 0 is Automatic; the others are Proton's colours in the palette's order.
            let chosen = colour.as_ref().and_then(|drop| (drop.selected() as usize).checked_sub(1)).and_then(|at| palette.get(at)).map(|(_, hex)| *hex);
            then(entered.text().to_string(), chosen);
        }
    });
    dialog.set_focus(Some(&entry));
    dialog.present(Some(window.window()));
}
