//! A command from an app, by its name in the core's tables (rule 6): the core finds the account and does what the
//! same command does in a GNOME window, through the same calls and so the same requests. A command the core has but
//! the wire does not serve yet is refused in words; it is served with the window that offers it.

use std::sync::Arc;

use cera_wire::messages::{Command, Outcome};

use super::{Asked, Inner};
use crate::actions::{Act, Pending};
use crate::core::OpenAccount;
use crate::triage;

/// What a command came to, with what still waits for Proton's answer.
pub(super) struct Ran {
    pub(super) outcome: Outcome,
    pub(super) pending: Vec<(Arc<OpenAccount>, Pending)>,
}

fn refused(words: impl Into<String>) -> Ran {
    Ran { outcome: Outcome::Refused { words: words.into() }, pending: Vec::new() }
}

/// A change of one setting: refused while the core is not open, else done one at a time with the commands.
pub(super) async fn change(inner: &Inner, change: cera_wire::messages::Change) -> Ran {
    if inner.serving.page.is_some() {
        return refused("Cera cannot open your accounts yet: nothing is changed until it can.");
    }
    let _one_at_a_time = inner.commands.lock().await;
    super::settings::change(inner, change).await
}

pub(super) async fn run(inner: &Arc<Inner>, command: Command) -> Ran {
    // The core process's own: its owner does them (`Process::asked`).
    let asked = match command.name.as_str() {
        super::asked::QUIT_CERA => Some(Asked::QuitCera),
        crate::updates::CHECK_FOR_UPDATES => Some(Asked::CheckForUpdates),
        // Only while a page offers them, so an app cannot reopen an open core or remove what it shows.
        name if inner.serving.page.as_ref().is_some_and(|page| page.offers.iter().any(|offer| offer.command.as_deref() == Some(name))) => {
            match name {
                super::asked::TRY_AGAIN => Some(Asked::TryAgain),
                super::asked::REMOVE_KEPT_ACCOUNTS => Some(Asked::RemoveKeptAccounts),
                _ => None,
            }
        }
        _ => None,
    };
    if let Some(asked) = asked {
        return match &inner.serving.asked {
            Some(owner) if owner.send(asked).is_ok() => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() },
            _ => refused("Cera's core process does not take that here."),
        };
    }
    if let Some(page) = &inner.serving.page {
        // The held start's page has no heading; the keyring's has its trouble's.
        return refused(if page.title.is_none() {
            "Cera is holding back: nothing is changed until it starts again."
        } else {
            "Cera cannot open your accounts yet: nothing is changed until it can."
        });
    }
    let _one_at_a_time = inner.commands.lock().await;
    match command.name.as_str() {
        name if !command.rows.is_empty() && super::mailbox::ON_ROWS.contains(&name) => on_rows(inner, command).await,
        // Delete Forever, once the app has asked the core's question (`MenuItem::confirm`): never from Go To's Enter
        // alone, which hands it to the window to ask.
        super::mailbox::DELETE_FOREVER if !command.rows.is_empty() => on_rows(inner, command).await,
        "mark-read" => mark_read(inner, command).await,
        // Refresh waits for each account's poll: the one-at-a-time lock is let go first.
        "refresh" => {
            drop(_one_at_a_time);
            Ran { outcome: super::refresh::all(inner).await, pending: Vec::new() }
        }
        super::calendar::SHOW_UP_NEXT => Ran { outcome: super::calendar::toggle_up_next(inner), pending: Vec::new() },
        name if crate::calendar_window::ZOOM_COMMANDS.contains(&name) => Ran { outcome: super::calendar::zoom(inner, name), pending: Vec::new() },
        name if super::calendar::COMMANDS.contains(&name) => {
            drop(_one_at_a_time);
            Ran { outcome: super::calendar::command(inner, &command).await, pending: Vec::new() }
        }
        FORGET_GO_TO => forget_go_to(inner),
        // Move to Favorite 1 to 9 on the rows selected: the drop's rules (`goto::move_to_favorite`).
        name if !command.rows.is_empty() && crate::favorites::move_number_of(name).is_some() => {
            let number = crate::favorites::move_number_of(name).unwrap_or(1);
            let picking = match super::goto::picking_of(inner, &command.rows, command.view, true).await {
                Ok(picking) => picking,
                Err(words) => return refused(words),
            };
            let (answer, pending) = super::goto::move_to_favorite(inner, &picking, number).await;
            match answer {
                Ok(_) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending },
                Err(words) => Ran { outcome: Outcome::Refused { words }, pending },
            }
        }
        name if crate::favorites::number_of(name).is_some() => {
            drop(_one_at_a_time);
            go_to_favorite(inner, name).await
        }
        // A message on its way or a draft just discarded is taken back before anything else (Edit ▸ Undo Send).
        "undo" if inner.flying.newest_undo().is_some() => {
            let key = inner.flying.newest_undo().unwrap_or_default();
            drop(_one_at_a_time);
            match inner.flying.act(inner, key, "undo").await {
                cera_wire::composer::ComposerAnswer::Refused { words } => refused(words),
                _ => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() },
            }
        }
        "undo" => undo(inner).await,
        name => match crate::commands::definition(name) {
            Some(definition) => refused(format!("{} is not served to the apps yet.", definition.title)),
            None => refused(format!("Cera has no command {name}.")),
        },
    }
}

/// Go to Favorite 1 to 9 (⌘1 to ⌘9): carries the place the key numbers to the Mail app, which shows it. The favorites
/// listed are those the sidebar lists now, read from the stores: no request.
async fn go_to_favorite(inner: &Inner, name: &str) -> Ran {
    let served = Arc::clone(&inner.accounts.borrow());
    let present: Vec<String> =
        super::views::places_now(&served).await.into_iter().map(|row| row.key).filter(|key| crate::favorites::can_pin(key)).collect();
    let listed = inner.favorites.borrow().listed(&present);
    let key = crate::favorites::number_of(name).and_then(|number| crate::favorites::Favorites::keyed(&listed, number));
    match key {
        Some(key) => {
            inner.deliver(cera_wire::hello::App::Mail, cera_wire::messages::Route::ShowPlace { key: key.to_owned() });
            Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() }
        }
        None => refused("There is no such pinned row."),
    }
}

/// Forget What Go To Has Learned (Settings, Privacy and Security: `settings_rows`' `forget-go-to`), by the same name.
pub(super) const FORGET_GO_TO: &str = "forget-go-to";

/// Forgets what Go To and the pickers learned, for every app at once: the core keeps it once (`goto::learned`).
fn forget_go_to(inner: &Inner) -> Ran {
    match crate::goto::learned::forget_everything(inner.serving.data.as_deref()) {
        Ok(()) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() },
        Err(error) => {
            tracing::warn!(%error, "what Go To learned could not be forgotten");
            refused("Cera could not forget what Go To has learned.")
        }
    }
}

/// The open account a command names, or the words why there is none.
fn account(inner: &Inner, command: &Command) -> Result<Arc<OpenAccount>, String> {
    let Some(key) = command.account.as_deref() else {
        return Err("The command names no account.".to_owned());
    };
    let accounts = inner.accounts.borrow();
    match accounts.iter().find(|served| served.account.user_id == key) {
        Some(served) => served.open.clone().ok_or_else(|| crate::tray::sign_in_words(&served.label)),
        None => Err("Cera has no such account.".to_owned()),
    }
}

/// Mark as Read, as a GNOME window marks (`crate::triage`): messages only where the store has them unread now, so a
/// message read meanwhile, here, in another app or elsewhere, asks Proton nothing, and the rest in one request; a
/// conversation's through the place it is listed in (`triage::act`). Three apps marking the same messages make one
/// request.
async fn mark_read(inner: &Inner, command: Command) -> Ran {
    let open = match account(inner, &command) {
        Ok(open) => open,
        Err(words) => return refused(words),
    };
    let done = if command.threads {
        let group = triage::Group { account: Arc::clone(&open), place: command.place.unwrap_or(0), threads: true, ids: command.ids.clone() };
        triage::act(&group, Act::Read).await.map(|pending| Some((command.ids.clone(), pending)))
    } else {
        open.read_as_opened(&command.ids).await
    };
    match done {
        Ok(Some((changed, pending))) => {
            // What marks them unread again, for Undo, on the rows that changed.
            let group = triage::Group { account: Arc::clone(&open), place: command.place.unwrap_or(0), threads: command.threads, ids: changed.clone() };
            inner.undos.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(triage::Undo::Marks { groups: vec![group], act: Act::Unread });
            Ran { outcome: Outcome::Done { changed }, pending: vec![(open, pending)] }
        }
        Ok(None) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() },
        Err(error) => {
            open.note(&error);
            refused(triage::failed_words(triage::Failed::Mark, &error.to_string()))
        }
    }
}

/// The open account of the user `key`.
fn open_of(inner: &Inner, key: &str) -> Option<Arc<OpenAccount>> {
    inner.accounts.borrow().iter().find(|served| served.account.user_id == key).and_then(|served| served.open.clone())
}

/// A triage command on rows of the Mail list, named by their keys (`remote::mailbox::read_key`), as GNOME's window does
/// it (`triage::meaning`, `triage::mark`, `triage::move_to`): a mark only on the rows it changes, as the lists open now
/// have them, a move of each account's rows to its own place; its Undo kept for ⌘Z.
async fn on_rows(inner: &Inner, command: Command) -> Ran {
    use crate::actions::Act;
    use crate::places::Kind;
    use crate::triage::{Group, Meaning, To, Verb};
    let states = inner.mailboxes.states();
    // Each row as a list has it now, else as its key says (a row no list shows: changed as asked).
    let mut rows: Vec<(String, u64, bool, u64, Option<crate::views::feed::FeedRow>)> = Vec::new();
    for key in &command.rows {
        let Some((user, place, conversation, id)) = super::mailbox::read_key(key) else {
            return refused("Cera does not know that row.");
        };
        let feed = states.iter().find_map(|state| state.row(key).cloned());
        rows.push((user.to_owned(), place, conversation, id, feed));
    }
    // The place they are shown in, as the list that has them names it; for a row no list shows (a message's own menu
    // in a conversation), the place its key names, read from the store.
    let mut here = states.iter().find(|state| command.rows.iter().any(|key| state.row(key).is_some())).and_then(|state| state.opening.kind);
    if here.is_none()
        && let Some((user, place, _, _, None)) = rows.first()
        && let Some(open) = open_of(inner, user)
    {
        here = open.kind_of(*place).await.ok().flatten();
    }
    let feeds: Vec<crate::views::feed::FeedRow> = rows
        .iter()
        .map(|(_, _, conversation, id, feed)| {
            feed.clone().unwrap_or_else(|| crate::views::feed::FeedRow {
                account: 0,
                row: crate::mail::MessageRow { id: *id, conversation: *conversation, unread: command.name == "mark-read", starred: command.name == "unstar", ..Default::default() },
                found: None,
                preview: None,
            })
        })
        .collect();
    let verb = match command.name.as_str() {
        super::mailbox::DELETE_FOREVER => Verb::DeleteForever,
        "archive" => Verb::Archive,
        "trash" => Verb::Trash,
        "spam" | "not-spam" => Verb::Spam,
        _ => Verb::Read,
    };
    let meaning = match command.name.as_str() {
        "mark-read" => Some(Meaning::Mark(Act::Read)),
        "mark-unread" => Some(Meaning::Mark(Act::Unread)),
        "star" => Some(Meaning::Mark(Act::Star)),
        "unstar" => Some(Meaning::Mark(Act::Unstar)),
        "not-spam" => Some(Meaning::Move(Kind::Inbox)),
        "spam" if here == Some(Kind::Spam) => None,
        _ => crate::triage::meaning(verb, &feeds, here),
    };
    let Some(meaning) = meaning else {
        return Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() };
    };
    // The rows in groups of one account, one place and one kind; a mark only on those it changes.
    let mut groups: Vec<Group> = Vec::new();
    let mut changed: Vec<u64> = Vec::new();
    for ((user, place, conversation, id, _), feed) in rows.iter().zip(&feeds) {
        if let Meaning::Mark(act) = meaning
            && !crate::triage::changes(act, feed)
        {
            continue;
        }
        let Some(open) = open_of(inner, user) else {
            let label = inner.accounts.borrow().iter().find(|served| &served.account.user_id == user).map(|served| served.label.clone());
            return refused(label.map_or_else(|| "Cera has no such account.".to_owned(), |label| crate::tray::sign_in_words(&label)));
        };
        changed.push(*id);
        match groups.iter_mut().find(|group| Arc::ptr_eq(&group.account, &open) && group.place == *place && group.threads == *conversation) {
            Some(group) => group.ids.push(*id),
            None => groups.push(Group { account: open, place: *place, threads: *conversation, ids: vec![*id] }),
        }
    }
    if groups.is_empty() {
        return Ran { outcome: Outcome::Done { changed }, pending: Vec::new() };
    }
    let threads = rows.iter().all(|(_, _, conversation, _, _)| *conversation);
    let account = Arc::clone(&groups[0].account);
    let (done, failed) = match meaning {
        Meaning::Mark(act) => {
            let done = crate::triage::mark(&groups, act).await;
            if let Some(back) = crate::triage::opposite(act) {
                inner.undos.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(crate::triage::Undo::Marks { groups: groups.clone(), act: back });
            }
            (done, crate::triage::Failed::Mark)
        }
        Meaning::Move(kind) => {
            let to = To::System(kind);
            let (_, name) = crate::triage::move_words(&to, changed.len(), threads);
            let mut done = crate::triage::move_to(&groups, &to).await;
            let back = std::mem::take(&mut done.back);
            if !back.is_empty() {
                inner.undos.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(crate::triage::Undo::TakeBack {
                    back,
                    first: None,
                    name,
                    count: changed.len(),
                    threads,
                });
            }
            (done, crate::triage::Failed::Move)
        }
        // Asked first by the app, in the core's words (`MenuItem::confirm`, `triage::delete_question`); never undone.
        // Only what the store still has: a row deleted already (a second click, a menu not yet redrawn) asks nothing.
        Meaning::Delete => {
            let mut left = Vec::new();
            for mut group in groups {
                group.ids = group.account.existing(group.threads, &group.ids).await.unwrap_or(group.ids);
                if !group.ids.is_empty() {
                    left.push(group);
                }
            }
            (crate::triage::delete(&left).await, crate::triage::Failed::Delete)
        }
    };
    if let Some(problem) = done.failed {
        return refused(crate::triage::failed_words(failed, &problem));
    }
    Ran { outcome: Outcome::Done { changed }, pending: done.pending.into_iter().map(|pending| (Arc::clone(&account), pending)).collect() }
}

/// Undo, ⌘Z: takes back the last change made through the wire that can still be taken back (ten minutes at most,
/// `actions::UNDO_FOR`), or says there is nothing to undo. Only an account still open can take its change back.
pub(super) async fn undo(inner: &Inner) -> Ran {
    let last = {
        let mut undos = inner.undos.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let open: Vec<Arc<OpenAccount>> = inner.accounts.borrow().iter().filter_map(|served| served.open.clone()).collect();
        undos.keep_open(&open);
        undos.pop()
    };
    let Some(last) = last else { return refused(triage::NOTHING_TO_UNDO) };
    match last {
        triage::Undo::Marks { groups, act } => {
            let mut changed = Vec::new();
            let mut pending = Vec::new();
            for group in &groups {
                match triage::act(group, act).await {
                    Ok(done) => {
                        changed.extend(group.ids.iter().copied());
                        pending.push((Arc::clone(&group.account), done));
                    }
                    Err(error) => {
                        group.account.note(&error);
                        return refused(triage::undo_failed_words(&error.to_string()));
                    }
                }
            }
            Ran { outcome: Outcome::Done { changed }, pending }
        }
        // A move, taken back by the SDK as GNOME's Undo does: every account's rows looked at first, so nothing is
        // half undone.
        triage::Undo::TakeBack { back, count, threads, .. } => match triage::take_back(back).await {
            Ok(()) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() },
            Err(triage::Refused::Not(why)) => refused(triage::not_undone_words(count, threads, why)),
            Err(triage::Refused::Failed(problem)) => refused(triage::undo_failed_words(&problem)),
        },
        // A snooze from Go To's Snooze level, taken back by Unsnooze: one request per account, the rows looked at first.
        triage::Undo::Again(again) => match again.undo().await {
            Ok(pending) => {
                let accounts = again.items.iter().map(|(account, _)| Arc::clone(account));
                Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: accounts.zip(pending).collect() }
            }
            Err(words) => refused(words),
        },
        // Labels and sends are taken back by the windows that make them (10B, 10C).
        _ => refused(triage::NOTHING_TO_UNDO),
    }
}
