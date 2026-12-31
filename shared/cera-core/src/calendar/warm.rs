//! The Calendar window's first look, made before the window opens (ARCHITECTURE.md, "Calendar", "Filled at
//! start-up"): the same requests the window's first read makes, earlier and one calendar at a time, so the window
//! opens on its events with no wait. Then the wider fill (docs/design/caching.md, step 3): three months back and
//! twelve ahead for the shown calendars, paced, only the days the store lacks.

use std::time::Duration;

use jiff::ToSpan as _;
use jiff::civil::Weekday;
use jiff::tz::TimeZone;

use super::shown::Shown;
use super::{INVITATIONS_AHEAD_DAYS, KEPT_INTERVAL, LONGEST_FETCH, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How many months before today and after it the wider fill reaches (docs/design/caching.md, step 3).
pub const FILL_MONTHS_BACK: i32 = 3;
/// See [`FILL_MONTHS_BACK`].
pub const FILL_MONTHS_AHEAD: i32 = 12;
/// The pause after each part the wider fill asks: a part is four requests at once (one a kind), and the fill keeps to
/// one request every two seconds, 30 a minute (`contacts::FILL_GAP`; docs/design/caching.md, "Pacing every
/// background fill").
pub const FILL_PART_GAP: Duration = Duration::from_secs(8);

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
            // A bootstrap kept before the calendar's own settings were kept with it gets them once, so the card and the
            // pane can say the calendar's reminders (one request, once; none for a store that has them).
            self.read_missing_settings(&calendar.id).await;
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

    /// Widens what the store holds of each calendar `shown` shows to three months before today and twelve after it
    /// (docs/design/caching.md, step 3), after [`Self::warm_calendar`]'s first look. One calendar and one range part
    /// (62 days, [`LONGEST_FETCH`]) at a time, the days ahead of today first, and only the parts the store lacks:
    /// read again, or after a window has read the weeks, it asks nothing. `gap` is left after each part asked.
    ///
    /// Stops, keeping what was written, as soon as the account is known offline or `held_back` says so (the request
    /// guard has stopped anything, the connection is metered: the app's to know), and at the first failure; the next
    /// start goes on from there. Says how many parts it asked.
    pub async fn fill_calendar_range(
        &self,
        shown: &Shown,
        everywhere: bool,
        zone: &TimeZone,
        gap: Duration,
        held_back: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<usize, MailError> {
        let calendars = self.calendars().await?;
        let today = jiff::Timestamp::now().to_zoned(zone.clone()).start_of_day().map_err(sdk)?;
        let back = today.checked_sub(FILL_MONTHS_BACK.months()).map_err(sdk)?;
        let ahead = today.checked_add(FILL_MONTHS_AHEAD.months()).map_err(sdk)?;
        let mut asked = 0;
        for calendar in calendars.iter().filter(|calendar| shown.shows(&self.user_id, calendar, everywhere)) {
            for (from, to) in [(&today, &ahead), (&back, &today)] {
                loop {
                    if self.known_offline() || held_back() {
                        tracing::info!(offline = self.known_offline(), asked, "the calendar's wider fill is held back");
                        return Ok(asked);
                    }
                    if !self.fill_part(&calendar.id, from, to).await? {
                        break;
                    }
                    asked += 1;
                    tokio::time::sleep(gap).await;
                }
            }
        }
        Ok(asked)
    }

    /// Asks Proton for the first part of `from` to `to` the store lacks of the calendar, if any, and keeps it; says
    /// whether it asked. The calendar's lock is held for the part alone, so a window reading meanwhile waits at most
    /// for it, and finds it kept.
    pub(super) async fn fill_part(&self, calendar_id: &str, from: &jiff::Zoned, to: &jiff::Zoned) -> Result<bool, MailError> {
        let lock = self.range_locks().of(calendar_id);
        let _reading = lock.lock().await;
        let mut tether = self.context().user_stash().connection();
        let missing = store::missing(&mut tether, calendar_id, from.timestamp().as_second(), to.timestamp().as_second()).await?;
        let Some(&(start, end)) = missing.first() else {
            return Ok(false);
        };
        if store::since(&mut tether, calendar_id).await?.is_none() {
            // The change log is followed from before the fetch, so nothing between the two is missed.
            let latest = self.calendar_latest(calendar_id).await?;
            store::keep_since(&mut tether, calendar_id, &latest).await?;
        }
        let zone = from.time_zone().clone();
        let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|moment| moment.to_zoned(zone.clone())).map_err(sdk);
        let (part_from, gap_to) = (at(start)?, at(end)?);
        let part_to = part_from.checked_add(LONGEST_FETCH).map_err(sdk)?;
        let part_to = if part_to.timestamp() < gap_to.timestamp() { part_to } else { gap_to };
        let fetched = self.events_between(calendar_id, &part_from, &part_to).await?;
        store::keep_range(&mut tether, calendar_id, part_from.timestamp().as_second(), part_to.timestamp().as_second(), &fetched).await?;
        Ok(true)
    }
}
