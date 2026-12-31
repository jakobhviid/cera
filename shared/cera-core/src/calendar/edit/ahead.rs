//! Changes shown before Proton answers, and kept while offline (ARCHITECTURE.md, "Calendar" and "Offline").
//!
//! A change goes into the calendar's store at once, as Proton will keep it, so a window shows it while the request
//! is on its way; Proton's answer then takes its place, and a refusal puts back what was there. A new event shows
//! under an ID of Cera's own (`cera-pending-…`) until Proton gives it one.
//!
//! Offline, an event made, changed or deleted by itself (no attendees, no other occurrences to ask about) waits in
//! the calendar's outbox, already sealed, and goes before the next change or poll once the connection is back, in
//! the order it was made: as the SDK's action queue keeps mail actions, and the last change made wins, as at
//! Proton. A change to an event still waiting is folded into the one that makes it. One Proton refuses when it goes
//! is undone in the store, and the log says so.

use mail_calendar_api_v1::CalendarBootstrap;
use mail_crypto_inbox::proton_crypto::generate_secure_random_bytes;
use mail_ical as ical;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Answer, Synced, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The start of the IDs Cera gives new events until Proton gives them theirs.
const PENDING: &str = "cera-pending-";

pub(super) fn is_pending(id: &str) -> bool {
    id.starts_with(PENDING)
}

/// What a change put into the store ahead of Proton's answer, to take back if Proton refuses it.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(in crate::calendar) struct Ahead {
    /// The events it changed or deleted, as the store kept them before (none for one it did not keep).
    before: Vec<(String, Option<Value>)>,
    /// The events it made: the change's place in the request, and the ID Cera gave it.
    made: Vec<(usize, String)>,
}

impl Ahead {
    /// Joins `more`, put ahead after this one for changes sent with it, so one taking back takes back both.
    pub(super) fn join(&mut self, more: Ahead) {
        self.before.extend(more.before);
        self.made.extend(more.made);
    }
}

/// The events a change put ahead touches: those it changes or deletes, and those it makes under Cera's own IDs.
fn touched(items: &[Value], ahead: &Ahead) -> Vec<String> {
    let mut ids: Vec<String> = items.iter().filter_map(|item| item["ID"].as_str().map(str::to_owned)).collect();
    ids.extend(ahead.made.iter().map(|(_, id)| id.clone()));
    ids
}

/// A change made offline that Proton refused once the connection was back, and which Cera undid, for a window to
/// tell the person (`OpenAccount::refused_calendar_changes`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedChange {
    pub calendar_id: String,
    /// The event's ID: Proton's, or for one made offline, the one Cera gave it.
    pub event_id: String,
    pub kind: OfflineChange,
    /// Why, in Proton's words when it gave any.
    pub why: String,
}

/// What a change made offline did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfflineChange {
    Made,
    Changed,
    Deleted,
}

/// Whether a change may wait in the outbox when Proton cannot be reached.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Offline {
    Wait,
    Fail,
}

impl OpenAccount {
    /// Sends changes to Proton in one request, as the web calendar sends the changes one action makes, shown in the
    /// store first, and gives Proton's answers, or why it refused one. Changes waiting in the outbox go first; with
    /// [`Offline::Wait`], these changes wait there too when Proton cannot be reached, and the answers are Cera's.
    pub(super) async fn sync(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        items: Vec<Value>,
        offline: Offline,
    ) -> Result<Vec<Answer>, MailError> {
        if items.iter().any(|item| item["ID"].as_str().is_some_and(is_pending)) {
            let lock = self.range_locks().of(calendar_id);
            let _keeping = lock.lock().await;
            return self.fold_into_waiting(calendar_id, bootstrap, &items).await;
        }
        // Known to be offline (the SDK's network monitor), a change that may wait does not try Proton first, which
        // would wait out the connection's retries.
        let waiting = (offline == Offline::Wait && self.known_offline()) || self.send_waiting(calendar_id).await?;
        let ahead = self.put_ahead(calendar_id, bootstrap, &items).await?;
        self.send_ahead(calendar_id, bootstrap, items, ahead, offline, waiting).await
    }

    /// Puts changes into the store as Proton will keep them, before anything is asked of Proton, each event marked as
    /// having a change on its way ([`super::super::EventOccurrence::sending`]), and gives what takes them back: a
    /// change whose mails go first (`invite`) shows at once, not after them.
    pub(super) async fn put_ahead(&self, calendar_id: &str, bootstrap: &CalendarBootstrap, items: &[Value]) -> Result<Ahead, MailError> {
        // The store is written under the calendar's lock, as a fetch keeps what it fetched under it from before its
        // request: a range asked for before this change and kept after it would put the event back as it was.
        let lock = self.range_locks().of(calendar_id);
        let _keeping = lock.lock().await;
        let ahead = self.apply_ahead(calendar_id, bootstrap, items).await?;
        store::mark_sending(&mut self.context().user_stash().connection(), calendar_id, &touched(items, &ahead)).await?;
        Ok(ahead)
    }

    /// Takes back changes put ahead (`put_ahead`) that will not go: what was sent first (the mails) failed.
    pub(super) async fn take_ahead_back(&self, calendar_id: &str, items: &[Value], ahead: &Ahead) -> Result<(), MailError> {
        let lock = self.range_locks().of(calendar_id);
        let _keeping = lock.lock().await;
        self.undo_ahead(calendar_id, ahead).await?;
        store::unmark_sending(&mut self.context().user_stash().connection(), calendar_id, &touched(items, ahead)).await
    }

    /// Sends `items`, put ahead as `ahead` (the outbox sent first unless `waiting`, Proton known out of reach), and
    /// takes Proton's answers: the events as Proton keeps them, or the store as it was if Proton refuses; with
    /// [`Offline::Wait`] they wait in the outbox when Proton cannot be reached. The marks of their changes on the way
    /// go either way.
    pub(super) async fn send_ahead(
        &self,
        calendar_id: &str,
        bootstrap: &CalendarBootstrap,
        items: Vec<Value>,
        ahead: Ahead,
        offline: Offline,
        waiting: bool,
    ) -> Result<Vec<Answer>, MailError> {
        let lock = self.range_locks().of(calendar_id);
        let sent = if waiting { Err(MailError::Proton(Problem::Offline)) } else { self.sync_answer(calendar_id, bootstrap, items.clone()).await };
        let marked = touched(&items, &ahead);
        let answers = match sent {
            Ok(answer) => self.answered(calendar_id, &items, &ahead, answer).await,
            Err(MailError::Proton(Problem::Offline)) if offline == Offline::Wait => {
                let mut tether = self.context().user_stash().connection();
                store::queue_change(&mut tether, calendar_id, &Value::from(items), &serde_json::to_value(&ahead).map_err(sdk)?).await?;
                Ok(ahead.made.iter().map(|(_, id)| Answer { code: 1000, error: None, event: Some(json!({ "ID": id })) }).collect())
            }
            Err(error) => {
                let _keeping = lock.lock().await;
                self.undo_ahead(calendar_id, &ahead).await?;
                Err(error)
            }
        };
        store::unmark_sending(&mut self.context().user_stash().connection(), calendar_id, &marked).await?;
        answers
    }

    /// The events of `calendar_id` with a change on its way to Proton, by ID, for the windows to mark them.
    pub(crate) async fn sending_events(&self, calendar_id: &str) -> Result<std::collections::HashSet<String>, MailError> {
        store::sending_marks(&mut self.context().user_stash().connection(), calendar_id).await
    }

    /// Marks the events `event_ids` of `calendar_id` as having a change on its way while `work` runs, over all the
    /// requests a change makes (an invitation's event made, its mails, its attendees added), so the mark stays from
    /// the first to the last.
    pub(super) async fn while_sending<T>(&self, calendar_id: &str, event_ids: &[String], work: impl Future<Output = T>) -> Result<T, MailError> {
        store::mark_sending(&mut self.context().user_stash().connection(), calendar_id, event_ids).await?;
        let done = work.await;
        store::unmark_sending(&mut self.context().user_stash().connection(), calendar_id, event_ids).await?;
        Ok(done)
    }

    /// Takes Proton's answer to `items`: each made event under the ID Proton gave it, or, refused, the store as it
    /// was before.
    /// Kept under the calendar's lock (see [`Self::sync`]).
    async fn answered(&self, calendar_id: &str, items: &[Value], ahead: &Ahead, answer: Value) -> Result<Vec<Answer>, MailError> {
        let lock = self.range_locks().of(calendar_id);
        let _keeping = lock.lock().await;
        let synced: Synced = serde_json::from_value(answer).map_err(sdk)?;
        // Proton answers a delete with no item at all.
        let mut tether = self.context().user_stash().connection();
        if let Some(refused) = synced.responses.iter().map(|item| &item.response).find(|answer| answer.code != 1000 || answer.error.is_some()) {
            self.undo_ahead(calendar_id, ahead).await?;
            // The change may have been sealed with a calendar key Proton has since replaced: the next one fetches the
            // bootstrap again.
            store::forget_bootstrap(&mut tether, calendar_id).await?;
            let message = refused.error.clone().unwrap_or_default();
            return Err(MailError::Proton(Problem::Refused { code: refused.code, message }));
        }
        for (index, pending) in &ahead.made {
            store::forget_event(&mut tether, calendar_id, pending).await?;
            let made = synced.responses.iter().find(|item| item.index == *index).and_then(|item| item.response.event.as_ref());
            if let Some(id) = made.and_then(|event| event["ID"].as_str()) {
                store::keep_pending(&mut tether, calendar_id, pending, Some(id)).await?;
            }
        }
        let deleted: Vec<String> = items
            .iter()
            .filter(|item| item.get("DeletionReason").is_some())
            .filter_map(|item| item["ID"].as_str().map(str::to_owned))
            .collect();
        for id in &deleted {
            store::forget_pending(&mut tether, calendar_id, id).await?;
        }
        let answers: Vec<Answer> = synced.responses.into_iter().map(|item| item.response).collect();
        self.keep_answers(calendar_id, &deleted, &answers).await?;
        // A change Proton took clears a refusal's mark on the events it touched.
        let touched: Vec<String> = items.iter().filter_map(|item| item["ID"].as_str().map(str::to_owned)).collect();
        store::unmark_refused(&mut tether, calendar_id, &touched).await?;
        Ok(answers)
    }

    /// Sends the changes waiting in the calendar's outbox, in order. Gives whether some still wait, Proton being out
    /// of reach. One Proton refuses is undone in the store and dropped.
    pub(crate) async fn send_waiting(&self, calendar_id: &str) -> Result<bool, MailError> {
        let mut tether = self.context().user_stash().connection();
        let waiting = store::queued_changes(&mut tether, calendar_id).await?;
        if waiting.is_empty() {
            return Ok(false);
        }
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        for (seq, items, ahead) in waiting {
            let ahead: Ahead = serde_json::from_value(ahead).unwrap_or_default();
            let all: Vec<Value> = items.as_array().cloned().unwrap_or_default();
            // A change dropped while it waited (an event made and deleted offline) is left out; the places in the
            // request move up.
            let kept: Vec<(usize, Value)> = all.into_iter().enumerate().filter(|(_, item)| !item.is_null()).collect();
            let places: Vec<usize> = kept.iter().map(|(place, _)| *place).collect();
            let items: Vec<Value> = kept.into_iter().map(|(_, item)| item).collect();
            let made = ahead
                .made
                .iter()
                .filter_map(|(place, id)| places.iter().position(|at| at == place).map(|index| (index, id.clone())))
                .collect();
            let ahead = Ahead { before: ahead.before, made };
            if !items.is_empty() {
                match self.sync_answer(calendar_id, &bootstrap, items.clone()).await {
                    Err(MailError::Proton(Problem::Offline)) => return Ok(true),
                    Err(error) => return Err(error),
                    Ok(answer) => {
                        if let Err(error) = self.answered(calendar_id, &items, &ahead, answer).await {
                            tracing::warn!(%error, "a calendar change made offline was refused, and undone");
                            let (kind, event_id) = match items.first() {
                                Some(item) if item.get("DeletionReason").is_some() => (OfflineChange::Deleted, item["ID"].as_str()),
                                Some(item) if item.get("ID").is_some() => (OfflineChange::Changed, item["ID"].as_str()),
                                _ => (OfflineChange::Made, ahead.made.first().map(|(_, id)| id.as_str())),
                            };
                            let refusal = RefusedChange {
                                calendar_id: calendar_id.to_owned(),
                                event_id: event_id.unwrap_or_default().to_owned(),
                                kind,
                                why: error.to_string(),
                            };
                            store::keep_refusal(&mut tether, &serde_json::to_value(&refusal).map_err(sdk)?).await?;
                            // An event changed or deleted is back as Proton keeps it, marked with why until the person
                            // dismisses it or changes it again; one made offline is gone, and only told.
                            if kind != OfflineChange::Made && !refusal.event_id.is_empty() {
                                store::mark_refused(&mut tether, calendar_id, &refusal.event_id, &refusal.why).await?;
                            }
                        }
                    }
                }
            }
            store::drop_queued(&mut tether, seq).await?;
        }
        Ok(false)
    }

    /// A change to an event that still waits to be made: folded into the change that makes it, or, deleted, that
    /// change dropped. A change to it that needs Proton waits for the connection.
    async fn fold_into_waiting(&self, calendar_id: &str, bootstrap: &CalendarBootstrap, items: &[Value]) -> Result<Vec<Answer>, MailError> {
        let mut tether = self.context().user_stash().connection();
        let waiting = store::queued_changes(&mut tether, calendar_id).await?;
        for item in items {
            let id = item["ID"].as_str().unwrap_or_default();
            let found = waiting.iter().find_map(|(seq, queued, ahead)| {
                let ahead: Ahead = serde_json::from_value(ahead.clone()).ok()?;
                let place = ahead.made.iter().find(|(_, made)| made == id).map(|(place, _)| *place)?;
                Some((*seq, queued.clone(), place))
            });
            let Some((seq, mut queued, place)) = found else {
                return Err(MailError::Proton(Problem::Offline));
            };
            if item.get("DeletionReason").is_some() {
                queued[place] = Value::Null;
                store::forget_event(&mut tether, calendar_id, id).await?;
                store::forget_pending(&mut tether, calendar_id, id).await?;
            } else {
                let packet = queued[place]["Event"]["SharedKeyPacket"].clone();
                let mut event = item["Event"].clone();
                event["SharedKeyPacket"] = packet;
                queued[place]["Event"] = event;
                let author = self.author(bootstrap).await?;
                let previous = store::kept_event(&mut tether, calendar_id, id).await?;
                if let Some(raw) = provisional(&queued[place], previous.as_ref(), id, calendar_id, &author) {
                    store::keep_event(&mut tether, calendar_id, &raw).await?;
                }
            }
            store::replace_queued(&mut tether, seq, &queued).await?;
        }
        Ok(Vec::new())
    }

    /// Puts the changes into the store as Proton will keep them, and gives what to take back.
    async fn apply_ahead(&self, calendar_id: &str, bootstrap: &CalendarBootstrap, items: &[Value]) -> Result<Ahead, MailError> {
        let mut tether = self.context().user_stash().connection();
        let mut ahead = Ahead::default();
        let mut author = None;
        for (index, item) in items.iter().enumerate() {
            match item["ID"].as_str() {
                Some(id) if item.get("DeletionReason").is_some() => {
                    ahead.before.push((id.to_owned(), store::kept_event(&mut tether, calendar_id, id).await?));
                    store::forget_event(&mut tether, calendar_id, id).await?;
                }
                Some(id) => {
                    let Some(previous) = store::kept_event(&mut tether, calendar_id, id).await? else { continue };
                    let author = match &author {
                        Some(author) => author,
                        None => author.insert(self.author(bootstrap).await?),
                    };
                    if let Some(raw) = provisional(item, Some(&previous), id, calendar_id, author) {
                        store::keep_event(&mut tether, calendar_id, &raw).await?;
                    }
                    ahead.before.push((id.to_owned(), Some(previous)));
                }
                None => {
                    let id = format!("{PENDING}{}", hex::encode(generate_secure_random_bytes::<8>()));
                    let author = match &author {
                        Some(author) => author,
                        None => author.insert(self.author(bootstrap).await?),
                    };
                    if let Some(raw) = provisional(item, None, &id, calendar_id, author) {
                        store::keep_event(&mut tether, calendar_id, &raw).await?;
                        store::keep_pending(&mut tether, calendar_id, &id, None).await?;
                    }
                    ahead.made.push((index, id));
                }
            }
        }
        Ok(ahead)
    }

    /// Puts the store back as it was before a change Proton refused.
    async fn undo_ahead(&self, calendar_id: &str, ahead: &Ahead) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        for (_, id) in &ahead.made {
            store::forget_event(&mut tether, calendar_id, id).await?;
            store::forget_pending(&mut tether, calendar_id, id).await?;
        }
        for (id, before) in &ahead.before {
            match before {
                Some(raw) => store::keep_event(&mut tether, calendar_id, raw).await?,
                None => store::forget_event(&mut tether, calendar_id, id).await?,
            }
        }
        Ok(())
    }

    /// The event's ID at Proton, for one Cera gave an ID of its own: Proton's, once the change that made it went
    /// (sending the waiting changes first, if any), or Cera's while it waits.
    pub(super) async fn resolved(&self, calendar_id: &str, event_id: &str) -> Result<String, MailError> {
        if !is_pending(event_id) {
            return Ok(event_id.to_owned());
        }
        let mut tether = self.context().user_stash().connection();
        if let Some(id) = store::pending(&mut tether, event_id).await? {
            return Ok(id);
        }
        if !self.known_offline() {
            self.send_waiting(calendar_id).await?;
        }
        Ok(store::pending(&mut tether, event_id).await?.unwrap_or_else(|| event_id.to_owned()))
    }

    /// The changes made offline that Proton refused since the last ask, oldest first; each is given once.
    /// The events of `calendar_id` with a change waiting in its outbox (made, changed or deleted offline), by ID:
    /// Proton's, or the one Cera gave an event made offline.
    pub(crate) async fn waiting_events(&self, calendar_id: &str) -> Result<std::collections::HashSet<String>, MailError> {
        let mut tether = self.context().user_stash().connection();
        let mut waiting = std::collections::HashSet::new();
        for (_, items, ahead) in store::queued_changes(&mut tether, calendar_id).await? {
            waiting.extend(items.as_array().into_iter().flatten().filter_map(|item| item["ID"].as_str().map(str::to_owned)));
            if let Ok(ahead) = serde_json::from_value::<Ahead>(ahead) {
                waiting.extend(ahead.made.into_iter().map(|(_, id)| id));
            }
        }
        Ok(waiting)
    }

    /// The ID an event goes by now: for one made under an ID of Cera's own, Proton's once Proton made it (a window
    /// holding the ID a change gave finds the event under it); any other as it is.
    pub async fn event_id_now(&self, calendar_id: &str, event_id: &str) -> Result<String, MailError> {
        self.resolved(calendar_id, event_id).await
    }

    /// Takes the mark of a refused change off the event `event_id` (the popover's Dismiss): what Proton keeps of it
    /// stays as it is. Asks Proton nothing; the store's watch rings, so the windows show it unmarked.
    pub async fn dismiss_refusal(&self, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        store::unmark_refused(&mut tether, calendar_id, &[event_id.to_owned()]).await.map(drop)
    }

    /// Why a change to each event of `calendar_id` made offline was refused, by the event's ID, for the windows to
    /// mark it.
    pub(crate) async fn refused_events(&self, calendar_id: &str) -> Result<std::collections::HashMap<String, String>, MailError> {
        store::refused_marks(&mut self.context().user_stash().connection(), calendar_id).await
    }

    pub async fn refused_calendar_changes(&self) -> Result<Vec<RefusedChange>, MailError> {
        let kept = store::take_refusals(&mut self.context().user_stash().connection()).await?;
        Ok(kept.into_iter().filter_map(|refusal| serde_json::from_value(refusal).ok()).collect())
    }

    /// Whether the SDK's network monitor knows the account to be offline.
    pub(crate) fn known_offline(&self) -> bool {
        use mail_core_api::connection_status::ConnectionStatus;
        self.context().network_monitor_service().combined_status() != ConnectionStatus::Online
    }

    /// The address the calendar's events are signed by, as Proton names their author.
    async fn author(&self, bootstrap: &CalendarBootstrap) -> Result<String, MailError> {
        Ok(self.organizer(bootstrap).await?.email)
    }
}

/// The event as Proton will keep it once it takes `item`: a new one under `id`, or `previous` with the change.
/// None for a change whose signed part cannot be read.
fn provisional(item: &Value, previous: Option<&Value>, id: &str, calendar_id: &str, author: &str) -> Option<Value> {
    let event = &item["Event"];
    let authored = |cards: &Value| -> Value {
        cards
            .as_array()
            .into_iter()
            .flatten()
            .map(|card| {
                let mut card = card.clone();
                card["Author"] = json!(author);
                card
            })
            .collect()
    };
    let shared = event["SharedEventContent"].as_array()?;
    let signed = shared.iter().find(|card| card["Type"] == 2).or_else(|| shared.first())?["Data"].as_str()?;
    let vevent = ical::VCalendar::from_bytes(signed.as_bytes()).ok()?.cal.events.into_iter().next()?;
    let seconds = |value: Option<ical::DateOrDt>| value.and_then(|value| jiff::Zoned::try_from(value).ok()).map(|at| at.timestamp().as_second());
    let start = seconds(vevent.dtstart.as_ref().map(|start| start.value.clone()))?;
    let end = seconds(vevent.dtend.as_ref().map(|end| end.value.clone())).unwrap_or(start);
    let all_day = vevent.dtstart.as_ref().is_some_and(|start| matches!(start.value, ical::DateOrDt::Date(_)));
    let rule = signed.lines().find_map(|line| line.strip_prefix("RRULE:")).map(|rule| rule.trim().to_owned());
    let mut raw = previous.cloned().unwrap_or_else(|| {
        json!({
            "ID": id, "CalendarID": calendar_id, "AddressID": null, "SharedEventID": null, "RecurrenceID": null,
            "AddressKeyPacket": null, "AttendeesEvents": [], "Attendees": [], "Color": null,
            "IsProtonProtonInvite": 0, "IsOrganizer": 1, "ModifyTime": 0,
        })
    });
    raw["UID"] = json!(vevent.uid.as_ref().map(|uid| uid.value.as_str().to_owned()));
    raw["StartTime"] = json!(start);
    raw["EndTime"] = json!(end);
    raw["FullDay"] = json!(u8::from(all_day));
    raw["RRule"] = json!(rule);
    raw["SharedEvents"] = authored(&event["SharedEventContent"]);
    raw["CalendarEvents"] = authored(&event["CalendarEventContent"]);
    raw["Notifications"] = event.get("Notifications").cloned().unwrap_or(Value::Null);
    if let Some(packet) = event.get("SharedKeyPacket") {
        raw["SharedKeyPacket"] = packet.clone();
    }
    if let Some(attendees) = event.get("AttendeesEventContent") {
        raw["AttendeesEvents"] = authored(attendees);
    }
    // The answers as the change writes them (a new time asks everyone again), each attendee keeping Proton's ID for
    // them by their token.
    if let Some(answers) = event.get("Attendees").and_then(Value::as_array).filter(|answers| !answers.is_empty()) {
        let kept = raw["Attendees"].as_array().cloned().unwrap_or_default();
        raw["Attendees"] = answers
            .iter()
            .map(|answer| {
                // Proton's own ID for them, once it has given one. Until then one of Cera's (as for the event itself): the
                // SDK's `CalendarAttendee::id` is a string, so a null here made the whole copy unreadable ("a kept
                // calendar event could not be read: invalid type null, expected a string") until Proton's answer
                // replaced it, a couple of seconds, and no window drew the new event meanwhile (ARCHITECTURE.md,
                // "Using the SDK").
                let id = kept
                    .iter()
                    .find(|attendee| attendee["Token"] == answer["Token"])
                    .map(|attendee| attendee["ID"].clone())
                    .filter(Value::is_string)
                    .unwrap_or_else(|| json!(format!("{PENDING}{}", answer["Token"].as_str().unwrap_or_default())));
                json!({ "ID": id, "Token": answer["Token"], "Status": answer["Status"] })
            })
            .collect();
    }
    Some(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change as the request carries it: one card of signed ICS, the people with their answers.
    fn item(attendees: &[&str]) -> Value {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cera//test//EN\r\nBEGIN:VEVENT\r\nUID:cera-test-1\r\nDTSTAMP:20261231T100000Z\r\n\
                   DTSTART:20270105T100000Z\r\nDTEND:20270105T110000Z\r\nSUMMARY:Cera test: kept copy\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        json!({
            "Event": {
                "SharedEventContent": [{ "Type": 2, "Data": ics, "Signature": "sig" }],
                "CalendarEventContent": [],
                "SharedKeyPacket": "packet",
                "Attendees": attendees.iter().map(|token| json!({ "Token": token, "Status": 0 })).collect::<Vec<_>>(),
                "AttendeesEventContent": [],
            }
        })
    }

    /// The copy of a new event with people, kept until Proton answers, reads as the SDK's `CalendarEvent`: every
    /// attendee has a string for their ID (a null made it unreadable for about two seconds after a new event with an
    /// optional attendee and a Meet link was made), and a change to it keeps the ID it had.
    #[test]
    fn the_copy_of_a_new_event_with_people_reads_as_the_sdks_event() {
        let made = provisional(&item(&["tok-a", "tok-b"]), None, "cera-pending-1", "cal", "me@example.com").expect("a copy");
        let read = serde_json::from_value::<mail_calendar_api_v1::CalendarEvent>(made.clone()).expect("the SDK reads the copy");
        assert_eq!(read.attendees.len(), 2);
        assert!(made["Attendees"].as_array().unwrap().iter().all(|attendee| attendee["ID"].is_string()), "{made}");

        // Once Proton gave an ID it is kept through a change, and a null one in a store saved before is mended.
        let mut kept = made;
        kept["Attendees"][0]["ID"] = json!("proton-id");
        kept["Attendees"][1]["ID"] = Value::Null;
        let changed = provisional(&item(&["tok-a", "tok-b"]), Some(&kept), "cera-pending-1", "cal", "me@example.com").expect("a copy");
        assert_eq!(changed["Attendees"][0]["ID"], "proton-id");
        assert!(changed["Attendees"][1]["ID"].is_string());
        serde_json::from_value::<mail_calendar_api_v1::CalendarEvent>(changed).expect("the SDK reads it");
    }
}
