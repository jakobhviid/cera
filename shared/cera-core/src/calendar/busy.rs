//! Other people's busy times (DESIGN.md, "Busy Times"; ARCHITECTURE.md, "Calendar", "Busy Times"), as Proton's web
//! calendar asks for them (WebClients `packages/shared/lib/api/calendars.ts` `getBusySlots`,
//! `applications/calendar/src/app/store/busySlots/busySlotsListener.helpers.ts`): for one person and one range of days,
//! `GET calendar/v1/{address}/busy-schedule` once for each of the four kinds of slot (`cera_calendar::busy::KINDS`),
//! in the zone shown; the answer says whether Proton can give that person's times at all (`IsDataAccessible`: an
//! address outside Proton, or one who does not share them, cannot) and the slots.
//!
//! Only where the account's plan has busy slots (`entitlements`), only when a window asks while the person invites
//! (the event's pane showing an event of theirs with people, the new event's card with people settled), only for the
//! days shown, and each answer kept for its person and days for a while, so moving back to days already asked for,
//! or opening the event again, asks nothing. Unlike the web calendar, which asks for every person, Cera stops asking
//! once [`cera_calendar::busy::MOST_DRAWN`] people it can draw are known, since no more are drawn.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use cera_calendar::busy::{KINDS, MOST_DRAWN, Slot, all_day_kind};
use mail_muon::http::HttpReqExt as _;
use serde_json::Value;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How long an answer is kept: long enough for the person to move back and forth between weeks and to open the event
/// again, short enough that a change in someone's calendar shows the next time they invite them.
pub const BUSY_KEPT: Duration = Duration::from_secs(15 * 60);

/// The days busy times are asked for: from `from` to `to` (Unix seconds, the midnights of the first day shown and the
/// day after the last, in the zone shown) and that zone's name, which Proton reads the all-day slots by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BusyRange {
    pub from: i64,
    pub to: i64,
    pub zone: String,
}

/// One person's busy times in a range: whether Proton can give them, and the slots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyTimes {
    /// The address as asked, in the case given.
    pub email: String,
    pub accessible: bool,
    pub slots: Vec<Slot>,
}

/// The busy times this run keeps, by person (the address in lower case) and range, each with when it was asked; and
/// one reading at a time, so two windows asking for the same person at once ask Proton once.
#[derive(Default)]
pub(crate) struct BusyKept {
    kept: std::sync::Mutex<HashMap<(String, BusyRange), (Instant, BusyTimes)>>,
    reading: tokio::sync::Mutex<()>,
}

impl BusyKept {
    fn get(&self, email: &str, range: &BusyRange) -> Option<BusyTimes> {
        let kept = self.kept.lock().expect("not poisoned");
        kept.get(&(email.to_lowercase(), range.clone())).filter(|(at, _)| at.elapsed() < BUSY_KEPT).map(|(_, times)| BusyTimes { email: email.to_owned(), ..times.clone() })
    }

    fn keep(&self, range: &BusyRange, times: &BusyTimes) {
        let mut kept = self.kept.lock().expect("not poisoned");
        kept.retain(|_, (at, _)| at.elapsed() < BUSY_KEPT);
        kept.insert((times.email.to_lowercase(), range.clone()), (Instant::now(), times.clone()));
    }
}

/// Whether Proton can be asked about `email` at all: an address whose path would be refused or misread (no `@`, or a
/// character the path or query splits at) is someone whose times are unknown, asked nothing (ARCHITECTURE.md, "Using
/// the SDK": Cera builds this request, and `muon` splits the path at `/` and the query at `?`).
pub fn askable(email: &str) -> bool {
    let email = email.trim();
    email.contains('@') && !email.is_empty() && !email.chars().any(|c| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '&' | '%' | '\\'))
}

/// The slots in one kind's answer, and whether Proton can give the person's times (`normalizeBusySlotsResponse`).
fn read_answer(answer: &Value, kind: u8) -> (bool, Vec<Slot>) {
    let schedule = &answer["BusySchedule"];
    let accessible = schedule["IsDataAccessible"].as_bool().unwrap_or_else(|| schedule["IsDataAccessible"].as_u64().is_some_and(|it| it != 0));
    let slots = schedule["BusyTimeSlots"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|slot| Some(Slot { start: slot["Start"].as_i64()?, end: slot["End"].as_i64()?, all_day: all_day_kind(kind) }))
                .filter(|slot| slot.end > slot.start)
                .collect()
        })
        .unwrap_or_default();
    (accessible, slots)
}

impl OpenAccount {
    /// The busy times the core keeps for `emails` in `range`, in their order, leaving out those not asked for yet.
    /// Never asks Proton: a window draws what this gives.
    pub fn kept_busy_times(&self, emails: &[String], range: &BusyRange) -> Vec<BusyTimes> {
        emails.iter().filter_map(|email| self.busy_times().get(email, range)).collect()
    }

    /// The busy times of `emails` (the people being invited, in the event's order) in `range`: those kept, and for the
    /// rest, where the account's plan has busy slots, four requests a person (one for each kind of slot), until
    /// [`MOST_DRAWN`] people whose times Proton can give are known. Gives what is then kept, in order; nothing, and
    /// nothing asked, on a plan without busy slots. A person whose four requests all fail is left out and asked
    /// again at the next need; an address Proton cannot be asked about ([`askable`]) is unknown, unasked.
    pub async fn read_busy_times(&self, emails: &[String], range: &BusyRange) -> Vec<BusyTimes> {
        if emails.is_empty() || !self.busy_slots_offered().await {
            return Vec::new();
        }
        let _one_at_a_time = self.busy_times().reading.lock().await;
        let mut drawn = 0;
        for email in emails {
            if drawn >= MOST_DRAWN {
                break;
            }
            if let Some(kept) = self.busy_times().get(email, range) {
                drawn += usize::from(kept.accessible);
                continue;
            }
            if !askable(email) {
                self.busy_times().keep(range, &BusyTimes { email: email.clone(), accessible: false, slots: Vec::new() });
                continue;
            }
            match self.ask_busy_times(email, range).await {
                Some(times) => {
                    drawn += usize::from(times.accessible);
                    self.busy_times().keep(range, &times);
                }
                None => tracing::info!("a person's busy times could not be read"),
            }
        }
        self.kept_busy_times(emails, range)
    }

    /// One person's busy times in `range`: the four kinds asked at once, as the web calendar asks them; whether Proton
    /// can give them is its first answer's word. None where all four fail.
    async fn ask_busy_times(&self, email: &str, range: &BusyRange) -> Option<BusyTimes> {
        let (from, to) = (range.from.to_string(), range.to.to_string());
        let asks = KINDS.map(|kind| {
            let (from, to, kind_text) = (from.clone(), to.clone(), kind.to_string());
            async move {
                let path = format!("/calendar/v1/{}/busy-schedule", email.trim());
                let request = crate::api::get(&path, &[("Start", &from), ("End", &to), ("Type", &kind_text), ("Timezone", &range.zone)]).map_err(sdk)?;
                let response = request.send_with(self.context().session()).await.map_err(sdk)?;
                let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
                Ok::<_, MailError>(read_answer(&answer, kind))
            }
        });
        let answers: Vec<(bool, Vec<Slot>)> = futures::future::join_all(asks).await.into_iter().filter_map(Result::ok).collect();
        let accessible = answers.first()?.0;
        let mut slots: Vec<Slot> = answers.into_iter().flat_map(|(_, slots)| slots).collect();
        slots.sort_by_key(|slot| (slot.start, slot.end));
        slots.dedup();
        Some(BusyTimes { email: email.to_owned(), accessible, slots: if accessible { slots } else { Vec::new() } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only an address with nothing the path or query would split at is asked about.
    #[test]
    fn only_a_plain_address_is_asked_about() {
        assert!(askable("anna@example.com"));
        for address in ["anna", "an/na@example.com", "anna?@example.com", "a b@example.com", "anna#@x.com", ""] {
            assert!(!askable(address), "{address}");
        }
    }

    /// An answer's slots are read with their kind's all-day mark; one Proton cannot give says so, with none.
    #[test]
    fn an_answer_is_read_by_its_kind() {
        let answer = serde_json::json!({ "Code": 1000, "BusySchedule": { "IsDataAccessible": true, "More": false,
            "BusyTimeSlots": [{ "Start": 100, "End": 200 }, { "Start": 300, "End": 300 }] } });
        assert_eq!(read_answer(&answer, 0), (true, vec![Slot { start: 100, end: 200, all_day: false }]));
        assert!(read_answer(&answer, 3).1[0].all_day);
        let closed = serde_json::json!({ "Code": 1000, "BusySchedule": { "IsDataAccessible": false, "BusyTimeSlots": null, "More": false } });
        assert_eq!(read_answer(&closed, 0), (false, vec![]));
    }
}
