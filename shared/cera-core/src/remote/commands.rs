//! A command from an app, by its name in the core's tables (rule 6): the core finds the account and does what the
//! same command does in a GNOME window, through the same calls and so the same requests. A command the core has but
//! the wire does not serve yet is refused in words; it is served with the window that offers it.

use std::sync::Arc;

use cera_wire::messages::{Command, Outcome};

use super::Inner;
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

pub(super) async fn run(inner: &Inner, command: Command) -> Ran {
    if inner.serving.held {
        return refused("Cera is holding back: nothing is changed until it starts again.");
    }
    let _one_at_a_time = inner.commands.lock().await;
    match command.name.as_str() {
        "mark-read" => mark_read(inner, command).await,
        name => match crate::commands::definition(name) {
            Some(definition) => refused(format!("{} is not served to the apps yet.", definition.title)),
            None => refused(format!("Cera has no command {name}.")),
        },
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
        Ok(Some((changed, pending))) => Ran { outcome: Outcome::Done { changed }, pending: Some((open, pending)) },
        Ok(None) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: None },
        Err(error) => {
            open.note(&error);
            refused(triage::failed_words(triage::Failed::Mark, &error.to_string()))
        }
    }
}
