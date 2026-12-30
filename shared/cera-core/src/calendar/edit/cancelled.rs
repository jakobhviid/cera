//! Remove from Calendar, on an invitation's card in Mail once its organiser cancelled it (DESIGN.md, "Moving between
//! the windows", 2): the event taken out of the person's calendar, with every changed occurrence of a series, and
//! nothing mailed to anyone, as the web mail app removes a cancelled invitation. An invitation still standing is
//! removed from the Calendar window the way the web calendar's popover deletes one (`getDeleteEventActions`): one
//! answered yes or maybe is declined first, its organiser mailed the reply and the answer put at Proton; one not yet
//! answered, or declined already, has no one to tell, and is deleted alone.

use serde_json::Value;

use super::ahead::Offline;
use super::{delete_item, is_pending, store};
use crate::core::OpenAccount;
use crate::mail::MailError;
use crate::problem::Problem;

impl OpenAccount {
    /// Takes the cancelled invitation `event_id` out of the calendar `calendar_id`, with its series' changed
    /// occurrences: one request where the store keeps the event and it does not repeat, one more to find a series'
    /// changed occurrences (by its UID). Refused for an event the person organises, which Delete cancels for its
    /// attendees instead.
    pub async fn remove_cancelled(&self, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
        // The invitation's card read again says the event is gone (`invitations::Kept`).
        self.messages_read_for_calendar().forget_event(calendar_id, event_id);
        self.removed(calendar_id, event_id, false).await
    }

    /// Takes the invitation `event_id`, one the person did not organise, off their calendar `calendar_id`, as the web
    /// calendar's Delete does for an attendee: declined first where they had said yes or maybe (the reply mailed to
    /// the organiser, the answer put at Proton), then deleted with every changed occurrence of its series. Refused
    /// for an event the person organises.
    pub async fn remove_invitation(&self, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
        self.messages_read_for_calendar().forget_event(calendar_id, event_id);
        self.removed(calendar_id, event_id, true).await
    }

    async fn removed(&self, calendar_id: &str, event_id: &str, declining: bool) -> Result<(), MailError> {
        self.editing(async move {
            let event_id = &self.resolved(calendar_id, event_id).await?;
            let bootstrap = self.bootstrap(calendar_id).await?;
            let kept = store::kept_event(&mut self.context().user_stash().connection(), calendar_id, event_id).await?;
            let raw = match kept {
                Some(raw) => raw,
                None => self.stored_event(calendar_id, event_id).await?,
            };
            if raw.get("IsOrganizer").and_then(Value::as_u64).is_some_and(|organizing| organizing != 0) {
                return Err(MailError::Proton(Problem::Refused {
                    code: 0,
                    message: "You organise this event: delete it in the Calendar window, which tells its attendees".to_owned(),
                }));
            }
            // Gone from the grid at once, while the organiser is told; back as it was if that fails.
            let first = vec![delete_item(event_id)];
            let waiting = self.known_offline() || self.send_waiting(calendar_id).await?;
            let mut ahead = self.put_ahead(calendar_id, &bootstrap, &first).await?;
            let told = async {
                if declining {
                    self.decline_before_removal(&bootstrap, raw.clone()).await?;
                }
                let series_uid = (raw["RRule"].is_string() && raw["RecurrenceID"].is_null() && !is_pending(event_id))
                    .then(|| raw["UID"].as_str().map(str::to_owned))
                    .flatten();
                match series_uid {
                    Some(uid) => Ok::<_, MailError>(self.chain(calendar_id, &uid).await?.into_iter().filter(|linked| linked.id != *event_id).map(|linked| delete_item(&linked.id)).collect()),
                    None => Ok(Vec::new()),
                }
            };
            let rest: Vec<Value> = match told.await {
                Ok(rest) => rest,
                Err(error) => {
                    self.take_ahead_back(calendar_id, &first, &ahead).await?;
                    return Err(error);
                }
            };
            if !rest.is_empty() {
                ahead.join(self.put_ahead(calendar_id, &bootstrap, &rest).await?);
            }
            let mut items = first;
            items.extend(rest);
            self.send_ahead(calendar_id, &bootstrap, items, ahead, Offline::Wait, waiting).await?;
            Ok(())
        })
        .await
    }
}
