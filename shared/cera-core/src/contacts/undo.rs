//! What Undo takes back in Contacts, and the words around changing and deleting contacts (DESIGN.md, "The Contacts
//! window"; ROADMAP.md, "What GNOME's windows still decide": Contacts' Undo, ten changes for ten minutes): a change
//! made (an edit, a new contact, a group joined or left, contacts imported) is kept with when it was made, offered for
//! [`UNDO_LIFE`], taken back where the contact is still as the change left it, and asked about first where another device
//! has changed what it set. A window keeps the list and shows the words; it decides none of this.

use std::time::{Duration, Instant};

use super::{ContactFields, UndoStanding};
use crate::actions::Waited;
use crate::core::OpenAccount;
use crate::mail::MailError;
use crate::problem::Problem;

/// A change Undo takes back.
#[derive(Clone, Debug)]
pub enum Undo {
    /// A contact changed from `before` to `after`.
    Edit { user_id: String, id: u64, before: Box<ContactFields>, after: Box<ContactFields> },
    /// A contact made, with the fields it was made with.
    Made { user_id: String, id: u64, fields: Box<ContactFields> },
    /// A contact's addresses put in the group (`joined`) or taken out of it.
    Group { user_id: String, id: u64, group: String, addresses: Vec<String>, joined: bool },
    /// Contacts made from a file, by Proton's IDs, which a refresh of Proton's numbering does not change.
    Imported { user_id: String, remote: Vec<String> },
    /// Several contacts' addresses put in a group at once (Add to Group… for several, a drop on a group): these, each with
    /// its contact, which taking it back takes out again in one request.
    Joined { user_id: String, group: String, addresses: Vec<(u64, String)> },
}

impl Undo {
    /// The account and contact it is for; contact 0 for a change that is not one contact's (no contact is numbered 0).
    pub fn contact(&self) -> (&str, u64) {
        match self {
            Self::Edit { user_id, id, .. } | Self::Made { user_id, id, .. } | Self::Group { user_id, id, .. } => (user_id, *id),
            Self::Imported { user_id, .. } | Self::Joined { user_id, .. } => (user_id, 0),
        }
    }

    /// The contact it is for, numbered anew (Proton's refresh stores every contact again).
    pub fn moved(&mut self, to: u64) {
        match self {
            Self::Edit { id, .. } | Self::Made { id, .. } | Self::Group { id, .. } => *id = to,
            Self::Imported { .. } | Self::Joined { .. } => {}
        }
    }
}

/// A change Undo can take back, and when it was made.
#[derive(Clone, Debug)]
pub struct Kept {
    pub undo: Undo,
    pub at: Instant,
}

/// How many changes Undo goes back through.
pub const KEPT: usize = 10;
/// How long a change can be taken back: a day later, Undo would write over what has changed since without the person
/// remembering what it was (as Mail's, in its review, R12).
pub const UNDO_LIFE: Duration = Duration::from_secs(600);
/// How long a change waits for Proton before it is said to be slow (the store has it already).
pub const PROTON_WAITS: Duration = Duration::from_secs(60);
/// What a change made offline says: the SDK's queue holds it and sends it once the account is back online.
pub const WAITING_OFFLINE: &str = "Proton will have it when Cera is back online";
/// What a change Proton has not answered in time says: it is queued, and sent as soon as Proton can be reached.
pub const WAITING_SLOW: &str = "Proton will have it as soon as it can be reached";
/// What Undo says when it has nothing to take back.
pub const NOTHING_TO_UNDO: &str = "Nothing to undo: a change can be taken back for ten minutes";
pub const ACCOUNT_GONE: &str = "That change was made in an account that is no longer open, so it cannot be undone";
pub const CONTACT_GONE: &str = "That contact was deleted on another device, so there is nothing to undo";
pub const UNDONE: &str = "Change undone";

/// Pushes `undo` on `undos`, dropping the oldest beyond [`KEPT`].
pub fn push(undos: &mut Vec<Kept>, undo: Undo, now: Instant) {
    undos.push(Kept { undo, at: now });
    let over = undos.len().saturating_sub(KEPT);
    undos.drain(..over);
}

/// What is left to take back at `now`: the changes within [`UNDO_LIFE`], of accounts `open` still has.
pub fn fresh(undos: &mut Vec<Kept>, now: Instant, open: impl Fn(&str) -> bool) {
    undos.retain(|kept| now.saturating_duration_since(kept.at) < UNDO_LIFE && open(kept.undo.contact().0));
}

/// Why a change could not be sent, in words: never the SDK's own "No connection".
pub fn why(error: &MailError) -> String {
    match error {
        MailError::Proton(Problem::Offline) => "Cera is offline".to_owned(),
        MailError::Proton(Problem::Stopped(_)) => "Cera stopped asking Proton for a while".to_owned(),
        other => crate::sending::flights::words(other),
    }
}

/// Whether trying again as it is may help: Proton out of reach, busy or slowing Cera down, or Cera's request guard having
/// stopped the kind for a while.
pub fn retry_helps(error: &MailError) -> bool {
    crate::calendar::out_of_reach(error)
}

/// What the store holds of the contact an undo is about, read from the store (no request): whether taking the change back
/// loses nothing, would write over what another device set since, or has no contact left to change.
pub async fn standing(open: &OpenAccount, undo: &Undo) -> UndoStanding {
    match undo {
        Undo::Edit { id, before, after, .. } => open.standing(*id, after, before).await.unwrap_or(UndoStanding::AsLeft),
        Undo::Made { id, fields, .. } => open.standing(*id, fields, &ContactFields::default()).await.unwrap_or(UndoStanding::AsLeft),
        Undo::Group { .. } | Undo::Imported { .. } | Undo::Joined { .. } => UndoStanding::AsLeft,
    }
}

/// "Changed on another device since. Undo anyway?": what asking says, its heading and its body.
pub fn ask_words(made: bool) -> (&'static str, &'static str) {
    (
        "Changed on another device since. Undo anyway?",
        if made {
            "The contact was edited on another device after it was made. Undoing deletes it, with those edits."
        } else {
            "A detail this change set was changed on another device since. Undoing writes the old one back over it."
        },
    )
}

/// Does the undo: writes the card as it was, deletes the contact made, or puts the group back.
pub async fn take_back(open: &OpenAccount, undo: Undo) -> Result<Waited, MailError> {
    match undo {
        Undo::Edit { id, before, after, .. } => open.update_contact(id, &after, &before).await.map(|()| Waited::Done),
        Undo::Made { id, .. } => {
            let queued = open.delete_contacts(&[id]).await?;
            // Offline the SDK's queue holds it, and sends it when the account is back.
            if open.offline() { Ok(Waited::Waiting) } else { queued.done_or_waiting(PROTON_WAITS).await }
        }
        Undo::Group { id, group, addresses, joined, .. } => open.set_contact_group(id, &group, &addresses, !joined).await.map(|()| Waited::Done),
        Undo::Joined { group, addresses, .. } => open.remove_addresses_from_group(&addresses, &group).await.map(|_| Waited::Done),
        Undo::Imported { remote, .. } => {
            // By Proton's IDs, so a refresh that numbered the contacts anew deletes the ones made, no others.
            let mut ids = Vec::new();
            for remote in &remote {
                ids.extend(open.contact_local_id(remote).await);
            }
            if ids.is_empty() {
                return Ok(Waited::Done);
            }
            let queued = open.delete_contacts(&ids).await?;
            if open.offline() { Ok(Waited::Waiting) } else { queued.done_or_waiting(PROTON_WAITS).await }
        }
    }
}

/// What asking to delete says: the heading, the body and what is said once it is done, for the contacts named (their titles
/// in the list). One contact is named; several are counted.
pub fn delete_words(names: &[String]) -> (String, &'static str, String) {
    match names {
        [one] => (format!("Delete “{one}”?"), "The contact is removed from your Proton account. This cannot be undone.", format!("“{one}” deleted")),
        many => (
            format!("Delete {} Contacts?", many.len()),
            "The contacts are removed from your Proton account. This cannot be undone.",
            format!("{} contacts deleted", many.len()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(user: &str, id: u64) -> Undo {
        Undo::Made { user_id: user.to_owned(), id, fields: Box::default() }
    }

    #[test]
    fn ten_changes_are_kept_and_only_for_ten_minutes_and_for_accounts_still_open() {
        let now = Instant::now();
        let mut undos = Vec::new();
        for id in 1..=12 {
            push(&mut undos, made("u", id), now);
        }
        assert_eq!(undos.len(), KEPT);
        assert_eq!(undos[0].undo.contact(), ("u", 3), "the oldest are let go");
        push(&mut undos, made("other", 1), now);
        fresh(&mut undos, now + Duration::from_secs(60), |user| user == "u");
        assert!(undos.iter().all(|kept| kept.undo.contact().0 == "u"), "an account no longer open takes its changes with it");
        fresh(&mut undos, now + UNDO_LIFE + Duration::from_secs(1), |_| true);
        assert!(undos.is_empty(), "ten minutes later nothing is offered");
    }

    #[test]
    fn deleting_names_one_contact_and_counts_several() {
        assert_eq!(delete_words(&["Anna Berg".to_owned()]).0, "Delete “Anna Berg”?");
        assert_eq!(delete_words(&["Anna Berg".to_owned()]).2, "“Anna Berg” deleted");
        let (heading, _, done) = delete_words(&["a".to_owned(), "b".to_owned()]);
        assert_eq!((heading.as_str(), done.as_str()), ("Delete 2 Contacts?", "2 contacts deleted"));
    }

    #[test]
    fn a_change_made_to_one_contact_follows_it_to_its_new_number() {
        let mut undo = made("u", 1);
        undo.moved(7);
        assert_eq!(undo.contact(), ("u", 7));
        let mut imported = Undo::Imported { user_id: "u".into(), remote: vec![] };
        imported.moved(7);
        assert_eq!(imported.contact(), ("u", 0));
    }
}
