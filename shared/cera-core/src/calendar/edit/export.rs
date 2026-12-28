//! An event as an iCalendar file, for dragging it out of the Calendar window (`docs/design/drag-and-drop.md`, 7:
//! "An event: its `.ics`"): what it says as Proton keeps it, decrypted, a repeating one with its rule and the dates it
//! leaves out. Read from the store where the event is kept, so a drag asks Proton nothing for an event on screen, and
//! never sends what waits: one made offline is read as the store shows it.

use mail_calendar_api_v1::CalendarEvent;

use super::{Keys, ics, is_pending, store};
use crate::calendar::changes::Target;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

impl OpenAccount {
    /// The event `target` names as the text of an `.ics` file.
    pub async fn event_ics(&self, target: &Target) -> Result<String, MailError> {
        let mut event_id = target.event_id.clone();
        if is_pending(&event_id)
            && let Some(id) = store::pending(&mut self.context().user_stash().connection(), &event_id).await?
        {
            event_id = id;
        }
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let bootstrap = self.bootstrap(&target.calendar_id).await?;
        let keys = Keys::unlock(self, &pgp, &bootstrap).await?;
        let raw = self.stored_event(&target.calendar_id, &event_id).await?;
        let event: CalendarEvent = serde_json::from_value(raw).map_err(sdk)?;
        let vevent = keys.decrypt(self, &pgp, &bootstrap, &event).await?;
        Ok(ics(vevent))
    }
}
