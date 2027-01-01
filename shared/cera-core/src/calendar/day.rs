//! The person's own day around an invitation, for its card in Mail (DESIGN.md, "Moving between the windows", 2: a
//! strip of the day with what overlaps outlined and said). Read from the store only: a message opened is no reason to
//! fetch a week of events, so a day the store has not filled shows no strip (the store keeps the weeks around today,
//! where most invitations fall).

use jiff::Zoned;

use super::{CalendarKind, EventOccurrence, store};
use crate::core::OpenAccount;
use crate::mail::MailError;

impl OpenAccount {
    /// The occurrences from `from` to `to` in every calendar of the person's that the store has filled for all of that
    /// time, those of Proton's that are their own or shared with them and shown at Proton (never a subscribed or
    /// holiday one), each with its calendar's colour (`#rrggbb`), sorted by start; none, not an empty day, where no
    /// calendar has that time. Asks Proton nothing.
    pub async fn kept_day(&self, from: &Zoned, to: &Zoned) -> Result<Option<Vec<(String, EventOccurrence)>>, MailError> {
        let (start, end) = (from.timestamp().as_second(), to.timestamp().as_second());
        let mut found = Vec::new();
        let mut any = false;
        for calendar in self.kept_calendars().await {
            if !matches!(calendar.kind, CalendarKind::Mine | CalendarKind::Shared) || !calendar.shown_at_proton {
                continue;
            }
            let covered = store::covered(&mut self.context().user_stash().connection(), &calendar.id).await?;
            if !covered.iter().any(|(first, last)| *first <= start && end <= *last) {
                continue;
            }
            any = true;
            let occurrences = self.occurrences_as(&calendar.id, Some(&calendar.email), from, to, false).await?;
            found.extend(occurrences.into_iter().map(|occurrence| (calendar.color.clone(), occurrence)));
        }
        found.sort_by_key(|(_, found)| found.occurrence.moment);
        Ok(any.then_some(found))
    }

    /// The titles of the person's own events that overlap the timed `occurrence` (the Invitations list's rows say
    /// "Overlaps “Standup”"), from the store alone as [`Self::kept_day`] reads it: the occurrence's own event, cancelled
    /// ones and ones the person declined are not counted, all-day ones are not, and none where the store has not that time.
    pub async fn clashes_of(&self, occurrence: &EventOccurrence) -> Result<Vec<String>, MailError> {
        let cera_calendar::recurrence::When::Timed { start, end } = &occurrence.occurrence.when else { return Ok(Vec::new()) };
        let Some(day) = self.kept_day(start, end).await? else { return Ok(Vec::new()) };
        let others = crate::invitation_card::others_of(day, Some(&occurrence.event_id));
        Ok(crate::invitation_card::overlapping((start.timestamp().as_second(), end.timestamp().as_second()), &others))
    }

    /// The titles of the events in every one of `accounts` that overlap the timed `occurrence` of one of them, as
    /// [`Self::clashes_of`] reads one account: a work invitation over a personal appointment says so. The same meeting
    /// kept in two accounts (one UID) is named once, and the invitation's own copy in another account not at all.
    /// Each account's store only; asks Proton nothing.
    pub async fn clashes_across(accounts: &[std::sync::Arc<OpenAccount>], occurrence: &EventOccurrence) -> Result<Vec<String>, MailError> {
        let cera_calendar::recurrence::When::Timed { start, end } = &occurrence.occurrence.when else { return Ok(Vec::new()) };
        let mut days = Vec::with_capacity(accounts.len());
        for account in accounts {
            if let Some(day) = account.kept_day(start, end).await? {
                days.push(day);
            }
        }
        let others = crate::invitation_card::others_across(days, occurrence);
        Ok(crate::invitation_card::overlapping((start.timestamp().as_second(), end.timestamp().as_second()), &others))
    }
}
