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
    pub(super) pending: Option<(Arc<OpenAccount>, Pending)>,
}

fn refused(words: impl Into<String>) -> Ran {
    Ran { outcome: Outcome::Refused { words: words.into() }, pending: None }
}

/// A change of one setting: refused while the core is not open, else done one at a time with the commands.
pub(super) async fn change(inner: &Inner, change: cera_wire::messages::Change) -> Ran {
    if inner.serving.page.is_some() {
        return refused("Cera cannot open your accounts yet: nothing is changed until it can.");
    }
    let _one_at_a_time = inner.commands.lock().await;
    super::settings::change(inner, change).await
}

pub(super) async fn run(inner: &Inner, command: Command) -> Ran {
    // The core process's own: its owner does them (`Process::asked`).
    let asked = match command.name.as_str() {
        super::asked::QUIT_CERA => Some(Asked::QuitCera),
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
            Some(owner) if owner.send(asked).is_ok() => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: None },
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
        "mark-read" => mark_read(inner, command).await,
        FORGET_GO_TO => forget_go_to(inner),
        "undo" => undo(inner).await,
        name => match crate::commands::definition(name) {
            Some(definition) => refused(format!("{} is not served to the apps yet.", definition.title)),
            None => refused(format!("Cera has no command {name}.")),
        },
    }
}

/// Forget What Go To Has Learned (Settings, Privacy and Security: `settings_rows`' `forget-go-to`), by the same name.
pub(super) const FORGET_GO_TO: &str = "forget-go-to";

/// Forgets what Go To and the pickers learned, for every app at once: the core keeps it once (`goto::learned`).
fn forget_go_to(inner: &Inner) -> Ran {
    match crate::goto::learned::forget_everything(inner.serving.data.as_deref()) {
        Ok(()) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: None },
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
            Ran { outcome: Outcome::Done { changed }, pending: Some((open, pending)) }
        }
        Ok(None) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: None },
        Err(error) => {
            open.note(&error);
            refused(triage::failed_words(triage::Failed::Mark, &error.to_string()))
        }
    }
}

/// Undo, ⌘Z: takes back the last change made through the wire that can still be taken back (ten minutes at most,
/// `actions::UNDO_FOR`), or says there is nothing to undo. Only an account still open can take its change back.
async fn undo(inner: &Inner) -> Ran {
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
            let mut pending = None;
            for group in &groups {
                match triage::act(group, act).await {
                    Ok(done) => {
                        changed.extend(group.ids.iter().copied());
                        pending = Some((Arc::clone(&group.account), done));
                    }
                    Err(error) => {
                        group.account.note(&error);
                        return refused(triage::undo_failed_words(&error.to_string()));
                    }
                }
            }
            Ran { outcome: Outcome::Done { changed }, pending }
        }
        // Moves, labels, blocks and sends are taken back by the windows that make them (10A to 10C).
        _ => refused(triage::NOTHING_TO_UNDO),
    }
}
