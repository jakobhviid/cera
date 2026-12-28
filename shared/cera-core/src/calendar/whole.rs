//! Each shown calendar filled whole (docs/design/caching.md, step 3; ARCHITECTURE.md, "Calendar", "Filled whole"):
//! after the year's fill, every event of the calendar brought into the store, paced, so Calendar's search covers
//! every event. Then the change log keeps it whole and nothing more is asked.
//!
//! Proton's web calendar learns no span: its encrypted search counts the events, lists their IDs (`events/ids`) and
//! fetches each one (`events/{id}`), so it asks once per event. Cera does the same listing, then reads the calendar's
//! own ranges outwards from the year, nearest first, as long as a range's four requests bring in at least four events
//! the store lacked (a range then costs less than the events it holds would one by one), and fetches what is left by
//! ID. Never more than the web calendar asks for the same calendar, bar the one range a direction ends on.

use std::collections::HashSet;
use std::time::Duration;

use jiff::ToSpan as _;
use jiff::tz::TimeZone;
use serde_json::Value;

use super::shown::Shown;
use super::{LONGEST_FETCH, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

use super::warm::{FILL_MONTHS_AHEAD, FILL_MONTHS_BACK};

/// How many event IDs are listed at once (`events/ids?Limit=`): what the web calendar's encrypted search asks for the
/// whole list (`getAllEventsIDs(..., 1000)`), one request for a thousand events.
const IDS_AT_ONCE: usize = 1000;
/// How many events are fetched by ID together, then a pause of the fill's gap: four requests every 8 seconds, as a
/// range's four kinds are.
const BY_ID_AT_ONCE: usize = 4;
/// A range read outwards must bring in at least this many events the store lacked (its four requests' worth), or the
/// walk in that direction ends and the rest is fetched by ID.
const WORTH_A_RANGE: usize = 4;
/// Ranges are read outwards only for a calendar with at least this many events left to find, and a year already
/// holding at least [`DENSE_YEAR`]: a sparse calendar's events are cheaper by ID, whose count is their count.
const WALK_FROM: usize = 64;
/// See [`WALK_FROM`].
const DENSE_YEAR: usize = 32;

/// What the store holds of the calendars among `calendars`, for Calendar's search to say what it covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Every calendar asked about holds all its events.
    pub whole: bool,
    /// The events in the calendars not yet whole, and how many of them Proton listed at the last listing (`total`
    /// is 0 until a calendar's events have been listed).
    pub kept: usize,
    pub total: usize,
}

impl Filled {
    /// Adds the state of another account's calendars to this one's.
    pub fn and(self, other: Filled) -> Filled {
        Filled { whole: self.whole && other.whole, kept: self.kept + other.kept, total: self.total + other.total }
    }

    /// What Calendar's search says of how much it covers (DESIGN.md, Calendar's search): every event once all the
    /// calendars are whole, how far the fill has come while it runs, and `None` while no calendar has listed its
    /// events yet, when the search says what weeks it holds instead.
    pub fn says(&self) -> Option<String> {
        if self.whole {
            Some("Searching every event on this computer.".to_owned())
        } else if self.total > 0 {
            Some(format!("Searching {} of {} events on this computer so far, the rest still coming.", self.kept.min(self.total), self.total))
        } else {
            None
        }
    }
}

impl OpenAccount {
    /// How far each of `calendars` is filled, from the store alone: nothing is asked of Proton.
    pub async fn calendars_filled(&self, calendars: &[super::CalendarInfo]) -> Result<Filled, MailError> {
        let mut filled = Filled { whole: true, ..Filled::default() };
        for calendar in calendars {
            let mut tether = self.context().user_stash().connection();
            let state = store::whole_state(&mut tether, &calendar.id).await?;
            if state.is_some_and(|state| state.whole) {
                continue;
            }
            filled.whole = false;
            filled.total += state.map_or(0, |state| state.total);
            filled.kept += store::event_ids(&mut tether, &calendar.id).await?.len();
        }
        Ok(filled)
    }

    /// Brings every event of each calendar `shown` shows into the store, after [`Self::fill_calendar_range`]'s year
    /// (a calendar whose year is not all kept yet is left for the next run): one calendar at a time, its event IDs
    /// listed, then its ranges read outwards from the year, nearest first, and what is left fetched by ID. A calendar
    /// already whole asks nothing, and the change log keeps it so.
    ///
    /// Goes on from where the store is, so a start after a stop asks only for what is still missing (the listing
    /// again, one request a thousand events). Stops, keeping what was written, as the year's fill stops: offline,
    /// `held_back`, the first failure. `gap` is left after each range and each four events fetched. Says how many
    /// ranges and groups of events it asked.
    pub async fn fill_calendar_whole(
        &self,
        shown: &Shown,
        everywhere: bool,
        zone: &TimeZone,
        gap: Duration,
        held_back: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<usize, MailError> {
        let calendars = self.calendars().await?;
        let mut asked = 0;
        for calendar in calendars.iter().filter(|calendar| shown.shows(&self.user_id, calendar, everywhere)) {
            match self.fill_whole(&calendar.id, zone, gap, held_back).await? {
                Some(parts) => asked += parts,
                None => {
                    tracing::info!(asked, "the calendar's whole fill is held back");
                    return Ok(asked);
                }
            }
        }
        Ok(asked)
    }

    /// One calendar's whole fill ([`Self::fill_calendar_whole`]); `None` when held back before it was done.
    async fn fill_whole(&self, calendar_id: &str, zone: &TimeZone, gap: Duration, held_back: &(dyn Fn() -> bool + Send + Sync)) -> Result<Option<usize>, MailError> {
        let halted = || self.known_offline() || held_back();
        let mut tether = self.context().user_stash().connection();
        if store::whole_state(&mut tether, calendar_id).await?.is_some_and(|state| state.whole) {
            return Ok(Some(0));
        }
        let today = jiff::Timestamp::now().to_zoned(zone.clone()).start_of_day().map_err(sdk)?;
        let (back, ahead) = (today.checked_sub(FILL_MONTHS_BACK.months()).map_err(sdk)?, today.checked_add(FILL_MONTHS_AHEAD.months()).map_err(sdk)?);
        if !store::missing(&mut tether, calendar_id, back.timestamp().as_second(), ahead.timestamp().as_second()).await?.is_empty() {
            // The year is filled first (and the change log followed from before it).
            return Ok(Some(0));
        }
        if halted() {
            return Ok(None);
        }
        let listed = self.list_event_ids(calendar_id).await?;
        store::keep_whole_state(&mut tether, calendar_id, store::WholeState { total: listed.len(), whole: false }).await?;
        let mut kept = store::event_ids(&mut tether, calendar_id).await?;
        let lacking = |kept: &HashSet<String>| listed.iter().filter(|id| !kept.contains(*id)).cloned().collect::<Vec<_>>();
        let mut missing = lacking(&kept);
        let mut asked = 0;

        // Ranges outwards, while they pay.
        let year_held = kept.len();
        let (mut back_open, mut ahead_open) = (missing.len() >= WALK_FROM && year_held >= DENSE_YEAR, missing.len() >= WALK_FROM && year_held >= DENSE_YEAR);
        let now = today.timestamp().as_second();
        while !missing.is_empty() && (back_open || ahead_open) {
            if halted() {
                return Ok(None);
            }
            let Some(&(first, last)) = store::covered(&mut tether, calendar_id).await?.iter().find(|(from, to)| *from <= now && now < *to) else { break };
            let go_back = back_open && (!ahead_open || now - first <= last - now);
            let (from, to) = if go_back {
                let from = (first - LONGEST_FETCH.as_secs()).max(0);
                if from >= first {
                    back_open = false;
                    continue;
                }
                (from, first)
            } else {
                (last, last + LONGEST_FETCH.as_secs())
            };
            let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|moment| moment.to_zoned(zone.clone())).map_err(sdk);
            if !self.fill_part(calendar_id, &at(from)?, &at(to)?).await? {
                break;
            }
            asked += 1;
            let before = kept.len();
            kept = store::event_ids(&mut tether, calendar_id).await?;
            if kept.len() < before + WORTH_A_RANGE {
                if go_back {
                    back_open = false;
                } else {
                    ahead_open = false;
                }
            }
            missing = lacking(&kept);
            tokio::time::sleep(gap).await;
        }

        // What is left, each event by its ID, as the web calendar's search fetches them.
        for group in missing.chunks(BY_ID_AT_ONCE) {
            if halted() {
                return Ok(None);
            }
            // Fetched and kept under the calendar's lock, so a change the person makes meanwhile is kept after them.
            let lock = self.range_locks().of(calendar_id);
            let reading = lock.lock().await;
            let paths: Vec<String> = group.iter().map(|id| format!("/calendar/v1/{calendar_id}/events/{id}")).collect();
            let fetching = paths.iter().map(|path| self.calendar_get(path));
            for (id, answer) in group.iter().zip(futures::future::join_all(fetching).await) {
                match answer {
                    Ok(answer) => store::keep_event(&mut tether, calendar_id, &answer["Event"]).await?,
                    // Gone since it was listed (the change log will say so): not waited for.
                    Err(error) if super::gone(&error) => tracing::info!(event = %id, "a listed calendar event is gone"),
                    Err(error) => return Err(error),
                }
            }
            drop(reading);
            asked += 1;
            tokio::time::sleep(gap).await;
        }

        // Whole: every event Proton listed is in the store, so what a search covers is the span of them all.
        if let Some((first, last)) = store::events_span(&mut tether, calendar_id).await? {
            store::keep_range(&mut tether, calendar_id, first, last.max(first + 1), &[] as &[Value]).await?;
        }
        store::keep_whole_state(&mut tether, calendar_id, store::WholeState { total: listed.len(), whole: true }).await?;
        Ok(Some(asked))
    }

    /// Brings in the events of `calendar_id` a change log named, when the calendar is whole (the web calendar's search
    /// fetches each changed event too): for a window's follower, which leaves the others to the window's own reads.
    /// Asks nothing when none is waiting ([`Self::bring_in_changed`]).
    pub async fn bring_in_changed_whole(&self, calendar_id: &str, gap: Duration, held_back: &(dyn Fn() -> bool + Send + Sync)) -> Result<usize, MailError> {
        let mut tether = self.context().user_stash().connection();
        if store::whole_state(&mut tether, calendar_id).await?.is_some_and(|state| state.whole) {
            return self.bring_in_changed(calendar_id, gap, held_back).await;
        }
        Ok(0)
    }

    /// The IDs of every event Proton lists for the calendar, a thousand a request, as the web calendar's search lists
    /// them.
    async fn list_event_ids(&self, calendar_id: &str) -> Result<Vec<String>, MailError> {
        let mut ids: Vec<String> = Vec::new();
        loop {
            let limit = IDS_AT_ONCE.to_string();
            let mut query = vec![("Limit", limit.as_str())];
            if let Some(last) = ids.last() {
                query.push(("AfterID", last.as_str()));
            }
            let page = self.calendar_query(&format!("/calendar/v1/{calendar_id}/events/ids"), &query).await?;
            let listed: Vec<String> = page["IDs"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect();
            let full = listed.len() >= IDS_AT_ONCE;
            ids.extend(listed);
            if !full {
                return Ok(ids);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_searchs_note_says_every_event_once_whole_and_how_far_it_has_come_before() {
        let whole = Filled { whole: true, kept: 0, total: 0 };
        assert_eq!(whole.says().as_deref(), Some("Searching every event on this computer."));
        let filling = Filled { whole: false, kept: 640, total: 900 };
        assert_eq!(filling.says().as_deref(), Some("Searching 640 of 900 events on this computer so far, the rest still coming."));
        // Events kept past what was listed (new ones) never read as more than the total.
        assert_eq!(Filled { whole: false, kept: 905, total: 900 }.says().as_deref(), Some("Searching 900 of 900 events on this computer so far, the rest still coming."));
        // Nothing listed yet: the window says what weeks it holds.
        assert_eq!(Filled::default().says(), None);
        assert!(whole.and(filling).says().is_some_and(|says| says.contains("of 900")), "one calendar still filling");
    }
}
