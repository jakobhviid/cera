//! The opposite request of a change of the sender's or the clock's, for Ctrl+Z and the toast's Undo (Block Sender,
//! Snooze): Block Sender is taken back by Unblock, Snooze by Unsnooze, each one request to Proton, as the change was. A
//! change Proton cannot take back (Report Phishing, Unsubscribe) has none, and says so before it is made.
//!
//! It is one more kind of a window's one Undo ([`super::Undo::Again`]): timed with the rest
//! ([`crate::actions::UNDO_FOR`], ten minutes), dropped with a closed account ([`super::Undo::keep_open`]), and before
//! it acts it asks the store, as a move's undo does (R12), whether the rows are still as the change left them, and
//! refuses with the reason if not: a conversation moved out of Snoozed elsewhere, an address unblocked elsewhere.

use std::sync::Arc;

use crate::actions::Pending;
use crate::core::OpenAccount;
use crate::mail::MailError;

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
        super::retain_open(&mut self.items, open, |(account, _)| account);
        !self.items.is_empty()
    }

    /// Words for the toast that says it is undone: "Block undone: ana@example.com can write to you again".
    pub fn done_words(&self) -> String {
        done_words(&self.items.iter().map(|(_, what)| what).collect::<Vec<_>>())
    }

    /// Takes the change back: every item looked at first (nothing is half done), then each one's opposite request.
    /// Gives Proton's answers to hear ([`super::hear`]), or why it was not undone, in words.
    pub async fn undo(&self) -> Result<Vec<Pending>, String> {
        standing(&self.items).await?;
        let mut pending = Vec::new();
        for (account, what) in &self.items {
            let made = match what {
                What::Unblock { address } => account.unblock(address).await,
                What::Unsnooze { ids } => match snoozed_of(account).await {
                    Ok(snoozed) => account.unsnooze(snoozed, ids).await,
                    Err(error) => Err(error),
                },
            };
            pending.push(made.map_err(|error| super::undo_failed_words(&error.to_string()))?);
        }
        Ok(pending)
    }
}

fn done_words(items: &[&What]) -> String {
    let blocked: Vec<&str> =
        items.iter().filter_map(|what| if let What::Unblock { address } = what { Some(address.as_str()) } else { None }).collect();
    let snoozed: usize = items.iter().map(|what| if let What::Unsnooze { ids } = what { ids.len() } else { 0 }).sum();
    match (blocked.as_slice(), snoozed) {
        ([address], 0) => format!("Block undone: {address} can write to you again"),
        (_, 1) => "Snooze undone: the conversation is back in the Inbox".to_owned(),
        (_, many) if many > 1 => format!("Snooze undone: {many} conversations are back in the Inbox"),
        _ => "Undone".to_owned(),
    }
}

/// Whether every item still stands as the change left it, before any is undone: nothing is half done. One read of the
/// store each, no request to Proton. Why not, in words.
async fn standing(items: &[(Arc<OpenAccount>, What)]) -> Result<(), String> {
    for (account, what) in items {
        match what {
            What::Unblock { address } => {
                let listed = account.blocked_senders().await.map_err(|error| super::undo_failed_words(&error.to_string()))?;
                if !listed.iter().any(|blocked| blocked.address.as_deref() == Some(address.as_str())) {
                    return Err(format!("Not undone: {address} was unblocked elsewhere since"));
                }
            }
            What::Unsnooze { ids } => {
                let snoozed = snoozed_of(account).await.map_err(|error| super::undo_failed_words(&error.to_string()))?;
                account.still_in(true, ids, snoozed).await.map_err(|why| super::not_undone_words(ids.len(), true, why))?;
            }
        }
    }
    Ok(())
}

/// The account's Snoozed place.
async fn snoozed_of(account: &OpenAccount) -> Result<u64, MailError> {
    account.snoozed_place().await?.ok_or_else(|| MailError::Sdk("the account has no Snoozed place yet".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_undone_block_or_snooze_says_so() {
        let unblock = What::Unblock { address: "ana@example.com".to_owned() };
        assert_eq!(done_words(&[&unblock]), "Block undone: ana@example.com can write to you again");
        let one = What::Unsnooze { ids: vec![1] };
        assert_eq!(done_words(&[&one]), "Snooze undone: the conversation is back in the Inbox");
        let two = What::Unsnooze { ids: vec![1, 2] };
        assert_eq!(done_words(&[&two, &one]), "Snooze undone: 3 conversations are back in the Inbox");
        assert_eq!(done_words(&[]), "Undone");
    }
}
