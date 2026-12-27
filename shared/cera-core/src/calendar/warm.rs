//! The Calendar window's first look, made before the window opens (ARCHITECTURE.md, "Calendar", "Warmed at
//! start-up"): the same requests the window's first read makes, earlier and one calendar at a time, so the window
//! opens on its events with no wait. Nothing beyond that look is asked: not the invitations' half year, not Go To's
//! weeks.

use jiff::ToSpan as _;
use jiff::civil::Weekday;
use jiff::tz::TimeZone;

use super::{INVITATIONS_AHEAD_DAYS, KEPT_INTERVAL};
use super::shown::Shown;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

impl OpenAccount {
    /// Makes the Calendar window's first look for this account: the list of calendars and the calendar settings (kept
    /// a few minutes, as the window's own look keeps them), for each calendar `shown` shows (`everywhere` as
    /// [`Shown::shows`] takes it) the mini month's six weeks around today in `zone`, the range the window reads first,
    /// and the invitations waiting in the next half year. A calendar the store holds from an earlier start has its
    /// change log asked first, unless something asked it a moment ago, and only the days it lacks fetched. `week_start` is the locale's, for an account whose Proton
    /// settings leave it to the locale. Stops at the first failure (offline, Proton refusing), and says how many
    /// calendars it read.
    pub async fn warm_calendar(&self, shown: &Shown, everywhere: bool, week_start: Weekday, zone: &TimeZone) -> Result<usize, MailError> {
        let calendars = self.calendars().await?;
        // The window reads the settings with the list; a refusal (no calendar yet) is kept as an answer is.
        if let Err(error) = self.calendar_settings().await {
            tracing::info!(%error, "the calendar settings could not be read ahead of the window");
        }
        let week_start = self.week_start().await.unwrap_or(week_start);
        let now = jiff::Timestamp::now().to_zoned(zone.clone());
        let mini = cera_calendar::view::mini_month(now.date(), week_start);
        let from = mini.first.to_zoned(zone.clone()).map_err(sdk)?;
        let to = mini.last().tomorrow().map_err(sdk)?.to_zoned(zone.clone()).map_err(sdk)?;
        let polled = self.polled();
        let mut read = 0;
        for calendar in calendars.iter().filter(|calendar| shown.shows(&self.user_id, calendar, everywhere)) {
            // Kept from an earlier start: brought up to date before it is read (a calendar never read asks nothing).
            if polled.get(&calendar.id).is_none_or(|at| at.elapsed() >= KEPT_INTERVAL) {
                self.poll_calendar(&calendar.id).await?;
            }
            // One calendar at a time: a window opening meanwhile waits at most for one calendar's read, then finds it
            // kept (`kept_events` holds each calendar's lock while it fetches).
            self.period(std::slice::from_ref(calendar), &from, &to).await?;
            read += 1;
        }
        // The Invitations row's half year, as the window reads it after its first read.
        let ahead = now.checked_add(INVITATIONS_AHEAD_DAYS.days()).map_err(sdk)?;
        self.waiting_invitations(&calendars, &now, &ahead).await?;
        Ok(read)
    }
}
