//! Refresh (DESIGN.md, "Refresh"; ARCHITECTURE.md, "Refresh"): the person's own ask for what is new, the same in the
//! Mail, Calendar and Contacts windows. For an open account it asks Proton once, now, what the account's loops would
//! ask next, and nothing else: the event loop's next poll (mail, contacts and the account's settings come through it)
//! and the change log of each calendar the person shows, through the account's [`PollPlan`] record, so a log asked a
//! moment ago is not asked again. The loops then go on from it: the event loops' next poll comes one interval after
//! (`third_party/patches/0004`), and each calendar's next ask one interval after its log was asked here.
//!
//! It is the person's act, so it counts as their use (PRINCIPLES.md, 13), and a second press while one is on its way
//! asks nothing more. A store change it brings is read by the windows as any other; it never fetches by itself.

use std::time::{Duration, Instant};

use mail_core_common::services::EventPollConfigService;

use crate::calendar::shown::Shown;
use crate::calendar::{BRING_IN_GAP, PollPlan};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// How long ago a calendar's change log counts as just asked: Refresh does not ask it again, since its answer would
/// be the one the store already has.
pub const JUST_ASKED: Duration = Duration::from_secs(5);

/// What a window says of an account whose Refresh failed (a toast on GNOME, the press's refusal on the Mac).
#[must_use]
pub fn failed_words(label: &str, error: &dyn std::fmt::Display) -> String {
    format!("{label} could not be refreshed: {error}")
}

/// What a Refresh of an account did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refreshed {
    /// It asked Proton what the loops would ask next.
    Asked,
    /// A Refresh of the account was on its way already: nothing more was asked.
    Running,
}

impl OpenAccount {
    /// Asks Proton once, now, what the account's loops would ask next: the event loop's next poll, then the change log
    /// of each calendar `shown` shows (`everywhere`: the checks kept in step with Proton's) that was not asked in the
    /// last [`JUST_ASKED`]; a calendar no view has read has no log and is not asked. The events a log names are brought
    /// in as the background poll brings them in. Waits at most `wait` for the poll. Known offline, it asks nothing.
    pub async fn refresh(&self, shown: &Shown, everywhere: bool, wait: Duration) -> Result<Refreshed, MailError> {
        let Ok(_running) = self.refreshing.try_lock() else { return Ok(Refreshed::Running) };
        if self.known_offline() {
            return Err(MailError::Proton(Problem::Offline));
        }
        let polled = self.poll_now(wait).await;
        // The calendars, whatever the poll came to: they are asked of another endpoint.
        let calendars: Vec<String> = self
            .kept_calendars()
            .await
            .into_iter()
            .filter(|calendar| shown.shows(&self.user_id, calendar, everywhere))
            .map(|calendar| calendar.id)
            .collect();
        let mut plan = PollPlan::default();
        plan.learn(&self.polled());
        let now = Instant::now();
        let mut failed = None;
        let asked = plan.not_asked_since(&calendars, now.checked_sub(JUST_ASKED).unwrap_or(now));
        tracing::info!(polled = polled.is_ok(), shown = calendars.len(), asked = asked.len(), "a Refresh asked an account");
        for calendar in asked {
            match self.poll_calendar(&calendar).await {
                Ok(true) => {
                    if let Err(error) = self.bring_in_changed(&calendar, BRING_IN_GAP, &|| false).await {
                        tracing::info!(%error, "a refreshed calendar's changed events could not be brought in");
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    failed.get_or_insert(error);
                }
            }
        }
        polled?;
        failed.map_or(Ok(Refreshed::Asked), Err)
    }

    /// The event loop's next poll, asked now, and the loops' next one an interval after it: the SDK's own queued poll
    /// (a waiting one replaced, a running one waited for, so it is never asked twice), not its forced one, which also
    /// sets every open list asking Proton for its newest page.
    async fn poll_now(&self, wait: Duration) -> Result<(), MailError> {
        let user = self.context().user_context();
        // Listening before the poll is queued, so its end cannot be missed.
        let finished = crate::actions::Finished::new(self.context());
        let signed_out = crate::core::SignedOut::of(self.context().core_context());
        // First, so no loop's own poll comes while this one is on its way and takes its place.
        self.context().core_context().get_service::<EventPollConfigService>().restart_automatic_interval();
        user.poll_event_loop().await.map_err(sdk)?;
        let poll = user.event_loop_service().last_event_loop_action_ids().lock().await.last_event_loop_action_id_normal;
        let poll = poll.ok_or_else(|| MailError::Sdk("no poll for events was queued".into()))?;
        self.poll_ended(finished, signed_out, poll, wait).await
    }
}
