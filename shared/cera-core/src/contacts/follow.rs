//! A contact followed across the store's changes (ARCHITECTURE.md, "Contacts": changes made elsewhere). A window that
//! shows a contact keeps Proton's ID for it beside the local one, since the local ID is the store's own and Proton's
//! refresh (`refresh_contacts`) deletes every contact and stores them again under new ones; what [`Standing`] says
//! comes from the store alone, so a window asks it on every ring and Proton nothing.

use mail_stash::params;

use crate::core::OpenAccount;
use crate::mail::MailError;
use crate::problem::Problem;

/// Proton's code for "does not exist" (`NOT_EXISTS_CODE` in the SDK's contacts API), which Cera also gives for a
/// contact the store no longer has, so a window tells both the same way ([`is_gone`]).
pub const NOT_THERE: u32 = 2501;

/// Where a contact a window follows stands in the store now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Under the local ID the window has.
    Same,
    /// Under another local ID (Proton's refresh stored the contacts again): the window follows it there.
    Moved(u64),
    /// Not in the store: deleted at Proton (on another device, or on the web).
    Gone,
}

/// Whether `error` says the contact is not there any more: the store has no such contact, or Proton answered that it
/// does not exist.
pub fn is_gone(error: &MailError) -> bool {
    matches!(error, MailError::Proton(Problem::Refused { code: NOT_THERE, .. }))
}

impl OpenAccount {
    /// Proton's ID for the contact `id`, as the store has it: no request. None when the store has no such contact (or
    /// it is not at Proton yet).
    pub async fn contact_remote_id(&self, id: u64) -> Option<String> {
        let tether = self.context().user_stash().connection();
        let found: Vec<String> =
            tether.query_values("SELECT remote_id AS value FROM contacts WHERE local_id = ? AND remote_id IS NOT NULL", params![id]).await.ok()?;
        found.into_iter().next()
    }

    /// The local ID of the contact Proton calls `remote`, as the store has it: no request.
    pub async fn contact_local_id(&self, remote: &str) -> Option<u64> {
        let tether = self.context().user_stash().connection();
        let found: Vec<u64> = tether.query_values("SELECT local_id AS value FROM contacts WHERE remote_id = ?", params![remote.to_owned()]).await.ok()?;
        found.into_iter().next()
    }

    /// Where the contact a window follows (local `id`, Proton's `remote`) stands in the store now: no request. A
    /// refresh renumbers every contact and a deletion elsewhere removes one, and the window must tell them apart.
    pub async fn contact_standing(&self, id: u64, remote: &str) -> Standing {
        if self.contact_remote_id(id).await.as_deref() == Some(remote) {
            return Standing::Same;
        }
        match self.contact_local_id(remote).await {
            Some(moved) => Standing::Moved(moved),
            None => Standing::Gone,
        }
    }

    /// An error for a contact the store does not have, as Proton words one it does not know, before any request is made
    /// for it.
    pub(crate) fn contact_not_there(id: u64) -> MailError {
        MailError::Proton(Problem::Refused { code: NOT_THERE, message: format!("contact {id} no longer exists") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn refused(code: u32) -> MailError {
        MailError::Proton(Problem::Refused { code, message: "refused".to_owned() })
    }

    #[test]
    fn a_not_there_refusal_is_gone_whatever_its_message() {
        assert_eq!(NOT_THERE, 2501);
        let local = OpenAccount::contact_not_there(42);
        assert!(is_gone(&local), "{local:?}");
        assert!(is_gone(&refused(NOT_THERE)));
    }

    #[test]
    fn other_problems_and_errors_do_not_mean_a_contact_is_gone() {
        let stopped = MailError::Proton(Problem::Stopped(crate::guard::Stopped {
            kind: "GET /contacts/v4/contacts/{id}".to_owned(),
            asked: 1201,
            seconds: 60,
        }));
        for error in [
            MailError::Core(crate::core::CoreError::Sdk("core".to_owned())),
            MailError::Proton(Problem::Offline),
            MailError::Proton(Problem::SignedOut),
            MailError::Proton(Problem::SlowDown),
            MailError::Proton(Problem::Unavailable),
            refused(NOT_THERE - 1),
            refused(NOT_THERE + 1),
            stopped,
            MailError::Sdk("SDK failed".to_owned()),
            MailError::Timeout(Duration::ZERO),
            MailError::Send(crate::mail::SendFailure::Other("send".to_owned())),
            MailError::TooLateToUndo,
            MailError::Unsupported("unsupported"),
            MailError::Attach(crate::drafts::Refusal::TooMany),
            MailError::Extra(crate::extras::ExtraRefusal::PasswordTooShort),
            MailError::Invitation("not answered"),
            MailError::Gone,
        ] {
            assert!(!is_gone(&error), "{error:?}");
        }
    }
}
