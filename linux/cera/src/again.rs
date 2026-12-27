//! The opposite request of a change of the sender's or the clock's, for Ctrl+Z and the toast's Undo (`crate::sender`,
//! `crate::snooze`): Block Sender is taken back by Unblock, Snooze by Unsnooze, each one request to Proton, as the
//! change was. A change Proton cannot take back (Report Phishing, Unsubscribe) has none, and says so before it is made.
//!
//! It is one more kind of the window's one Undo (`crate::triage::Undo::Again`): the window times it with the rest
//! (`cera_core::actions::UNDO_FOR`, ten minutes), drops it with a closed account (`Undo::keep_open`), and before it
//! acts it asks the store, as a move's undo does (R12), whether the rows are still as the change left them, and refuses
//! with the reason if not: a conversation moved out of Snoozed elsewhere, an address unblocked elsewhere.

use std::sync::Arc;

use cera_core::core::OpenAccount;
use cera_core::mail::MailError;

use crate::mail_window::MailWindow;
use crate::tasks;
use crate::triage;

/// What puts a change back.
pub enum What {
    /// The address, allowed again.
    Unblock { address: String },
    /// The conversations, out of Snoozed and back in the Inbox.
    Unsnooze { ids: Vec<u64> },
}

/// A change to take back, for each account it touched.
pub struct Again {
    pub items: Vec<(Arc<OpenAccount>, What)>,
}

impl Again {
    pub fn new(account: Arc<OpenAccount>, what: What) -> Self {
        Self { items: vec![(account, what)] }
    }

    /// One change that touched several accounts: one Undo takes all of it back.
    pub fn of(items: Vec<(Arc<OpenAccount>, What)>) -> Self {
        Self { items }
    }

    /// Drops what belongs to an account that is not among `open`; false when nothing is left to take back.
    pub fn keep_open(&mut self, open: &[Arc<OpenAccount>]) -> bool {
        crate::triage::retain_open(&mut self.items, open, |(account, _)| account);
        !self.items.is_empty()
    }

    /// Words for the toast that says it is undone: "Block undone: ana@example.com can write to you again".
    fn done_words(&self) -> String {
        let blocked: Vec<&str> = self
            .items
            .iter()
            .filter_map(|(_, what)| if let What::Unblock { address } = what { Some(address.as_str()) } else { None })
            .collect();
        let snoozed: usize = self.items.iter().map(|(_, what)| if let What::Unsnooze { ids } = what { ids.len() } else { 0 }).sum();
        match (blocked.as_slice(), snoozed) {
            ([address], 0) => format!("Block undone: {address} can write to you again"),
            (_, 1) => "Snooze undone: the conversation is back in the Inbox".to_owned(),
            (_, many) if many > 1 => format!("Snooze undone: {many} conversations are back in the Inbox"),
            _ => "Undone".to_owned(),
        }
    }
}

/// Why a change cannot be taken back: the store says the rows are not as it left them, or the SDK failed.
enum Refused {
    /// "Not undone: ..." in words.
    Not(String),
    Failed(String),
}

/// Whether every item still stands as the change left it, before any is undone: nothing is half done. One read of the
/// store each, no request to Proton.
async fn standing(items: &[(Arc<OpenAccount>, What)]) -> Result<(), Refused> {
    for (account, what) in items {
        match what {
            What::Unblock { address } => {
                let listed = account.blocked_senders().await.map_err(|error| Refused::Failed(error.to_string()))?;
                if !listed.iter().any(|blocked| blocked.address.as_deref() == Some(address.as_str())) {
                    return Err(Refused::Not(format!("Not undone: {address} was unblocked elsewhere since")));
                }
            }
            What::Unsnooze { ids } => {
                let snoozed = snoozed_of(account).await.map_err(|error| Refused::Failed(error.to_string()))?;
                account
                    .still_in(true, ids, snoozed)
                    .await
                    .map_err(|why| Refused::Not(triage::not_undone_words(ids.len(), true, why)))?;
            }
        }
    }
    Ok(())
}

/// The account's Snoozed place.
async fn snoozed_of(account: &OpenAccount) -> Result<u64, MailError> {
    account.snoozed_place().await?.ok_or_else(|| MailError::Sdk("the account has no Snoozed place yet".into()))
}

/// Takes the change back, and says what was done or why it was not.
pub fn undo(window: &MailWindow, again: Again) {
    let (words, window) = (again.done_words(), window.clone());
    tasks::run(
        async move {
            standing(&again.items).await?;
            let mut pending = Vec::new();
            for (account, what) in &again.items {
                let made = match what {
                    What::Unblock { address } => account.unblock(address).await,
                    What::Unsnooze { ids } => match snoozed_of(account).await {
                        Ok(snoozed) => account.unsnooze(snoozed, ids).await,
                        Err(error) => Err(error),
                    },
                };
                pending.push(made.map_err(|error| Refused::Failed(error.to_string()))?);
            }
            Ok::<_, Refused>(pending)
        },
        move |taken| match taken {
            Ok(pending) => {
                window.toast(&words);
                triage::hear(&window, pending);
            }
            Err(Refused::Not(words)) => window.toast(&words),
            Err(Refused::Failed(problem)) => window.toast(&format!("Could not undo: {problem}")),
        },
    );
}
