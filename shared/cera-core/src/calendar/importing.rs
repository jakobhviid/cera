//! Import…: the events of an `.ics` file added to a calendar the person may write to, as the web calendar's import adds
//! them (WebClients `packages/calendar/import/encryptAndSubmit.ts`, `import.ts`,
//! `packages/calendar-settings/importModal/ImportModal.tsx`, `ImportingModalContent.tsx`): `cera_calendar::import` reads
//! the file and cuts each event down to what Proton keeps; here each is sealed with a new session key and sent ten at a
//! time (`PUT calendar/v1/{id}/events/sync`, `IsImport`), the changed occurrences after the events they change, found
//! among those just sent or asked of Proton by their UID.
//!
//! The web calendar sends a batch every 300 ms without waiting for the last answer, and after a 429 waits as Proton
//! says and goes on half again slower. Cera waits for each answer and then the same pause, slows the same way, and
//! asks for a changed occurrence's series one at a time with that pause: an import of thousands of events is steady
//! minutes, never a burst (ARCHITECTURE.md, "Using the SDK").

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use cera_calendar::import::{self as reading, Method, PartError, PartKind, Prepared, Problem, Ready};
use mail_calendar_api_v1::CalendarBootstrap;
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_ical as ical;
use mail_muon::http::{HttpReq, HttpReqExt as _, Method as HttpMethod};
use serde_json::{Value, json};

use super::edit::{Reminder, import_item};
use super::{Keys, store};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem as Refusal;

pub use cera_calendar::import::{ABOUT as IMPORT_ABOUT, FileError as ImportFileError, Prepared as ImportFile};

/// How many events go in one request, as the web calendar sends them (`BATCH_SIZE`).
pub(super) const AT_ONCE: usize = 10;
/// The pause after each request, as the web calendar's (`relaxTime`), and how much longer it grows after a 429.
pub(super) const PAUSE: Duration = Duration::from_millis(300);
const SLOWER: f64 = 1.5;
/// How many 429s in a row one request takes before it fails.
const SLOWED_MOST: u32 = 5;
/// How many events of one UID Proton is asked for when a changed occurrence's series is looked for (`MAX_CALENDARS_PAID`).
const SERIES_PAGE: &str = "25";

/// How far an import has come, for the window to show while it runs.
#[derive(Debug, Default)]
pub struct ImportProgress {
    /// The events to import (`totalToImport`).
    pub total: AtomicUsize,
    /// The events Proton has taken (`totalImported`), those with no occurrence among them.
    pub imported: AtomicUsize,
    /// Set by the window when the person cancels: nothing more is sent. Events Proton has taken stay.
    pub cancelled: AtomicBool,
}

impl ImportProgress {
    /// The web calendar's words for where it is.
    pub fn words(&self) -> String {
        format!(
            "Encrypting and adding events to your calendar: {}/{}",
            self.imported.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed)
        )
    }
}

/// An import done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub imported: usize,
    pub total: usize,
    /// Each event Proton did not take, or whose series could not be found, as the web calendar's rows say it.
    pub failed: Vec<String>,
}

impl Imported {
    /// The web calendar's summary: its message, whether it is a success, and the count when anything was added.
    pub fn summary(&self) -> (String, bool, Option<String>) {
        reading::summary(self.imported, self.total)
    }
}

impl OpenAccount {
    /// Reads the file `name` for importing, as the web calendar reads it: refused at once if it cannot be imported at
    /// all, else its events cut down to what Proton keeps and the parts that are not imported. Times written without a
    /// zone are read in the person's zone at Proton (their calendar settings, kept as the list is).
    pub async fn read_import(&self, name: &str, bytes: &[u8]) -> Result<Result<Prepared, ImportFileError>, MailError> {
        let zone = self.calendar_settings().await.ok().and_then(|settings| settings.primary_zone);
        let zone = zone.or_else(|| jiff::tz::TimeZone::system().iana_name().map(str::to_owned)).unwrap_or_else(|| "UTC".to_owned());
        Ok(reading::prepare(name, bytes, &zone, jiff::Timestamp::now()))
    }

    /// Adds `file`'s events to the calendar `calendar_id`, one the person may write to. `progress` says how far it has
    /// come. A file of invitations gets the calendar's default reminders, as the web calendar gives them; a hidden
    /// calendar is shown at Proton once anything was added, as the web calendar shows it.
    pub async fn import_events(&self, calendar_id: &str, file: Prepared, progress: Arc<ImportProgress>) -> Result<Imported, MailError> {
        let calendars = self.calendars().await?;
        let calendar = calendars
            .iter()
            .find(|calendar| calendar.id == calendar_id)
            .ok_or_else(|| MailError::Unsupported("importing into a calendar that is not listed"))?
            .clone();
        if !calendar.writable {
            return Err(MailError::Unsupported("importing into a calendar the person may not write to"));
        }
        let total = file.to_import();
        progress.total.store(total, Ordering::Relaxed);
        progress.imported.store(file.hidden, Ordering::Relaxed);
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let defaults = match file.method {
            Method::Publish => None,
            _ => self.calendar_details(calendar_id).await.ok(),
        };
        let notifications = |ready: &Ready| -> Value {
            match &ready.reminders {
                Some(reminders) => reminders.iter().map(|(by_email, trigger)| json!({ "Type": u8::from(!by_email), "Trigger": trigger })).collect(),
                None => {
                    let own = defaults.as_ref().map(|details| if ready.all_day { &details.all_day_reminders } else { &details.timed_reminders });
                    own.map(|reminders| reminders.iter().map(|reminder: &Reminder| reminder.json()).collect()).unwrap_or_else(|| json!([]))
                }
            }
        };
        let mut sender = Sender { account: self, calendar_id, bootstrap: &bootstrap, pause: PAUSE, progress: &progress };
        let mut failed: Vec<String> = Vec::new();
        let mut series: HashMap<String, ical::VEvent> = HashMap::new();

        let events: Vec<(Ready, Value)> = file.events.into_iter().map(|ready| { let notes = notifications(&ready); (ready, notes) }).collect();
        for (ready, answer) in sender.send(&pgp, &keys, events, &mut failed).await? {
            if answer.is_ok()
                && let Some(uid) = ready.event.uid.as_ref().map(|uid| uid.value.as_str().to_owned())
            {
                series.insert(uid, ready.event);
            }
        }

        // The changed occurrences, each linked to the start of the event it changes.
        let mut edits = Vec::new();
        for mut ready in file.edits {
            let uid = ready.event.uid.as_ref().map(|uid| uid.value.as_str().to_owned()).unwrap_or_default();
            if !series.contains_key(&uid) {
                if progress.cancelled.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(found) = self.series_of(calendar_id, &uid).await {
                    series.insert(uid.clone(), found);
                }
                tokio::time::sleep(sender.pause).await;
            }
            let linked = match series.get(&uid) {
                Some(parent) => reading::link_edit(&mut ready.event, parent),
                None => Err(PartError::ParentMissing),
            };
            match linked {
                Ok(()) => {
                    let notes = notifications(&ready);
                    edits.push((ready, notes));
                }
                Err(error) => failed.push(Problem { kind: PartKind::Event, id: ready.id, error }.text()),
            }
        }
        sender.pause = PAUSE;
        sender.send(&pgp, &keys, edits, &mut failed).await?;

        let imported = progress.imported.load(Ordering::Relaxed);
        if imported > 0
            && !calendar.shown_at_proton
            && let Err(error) = self.set_calendar_shown(calendar_id, true).await
        {
            tracing::warn!("a calendar imported into could not be shown at Proton: {error}");
        }
        Ok(Imported { imported, total, failed })
    }

    /// The series of a changed occurrence of `uid` in `calendar_id`, as the web calendar finds it (`getEventByUID`):
    /// the first of that UID that is not itself a changed occurrence, read from its signed part, which needs no key.
    async fn series_of(&self, calendar_id: &str, uid: &str) -> Option<ical::VEvent> {
        let query = [("UID", uid), ("Page", "0"), ("PageSize", SERIES_PAGE)];
        let request = crate::api::get("/calendar/v1/events", &query).ok()?;
        let answer: Value = request.send_with(self.context().session()).await.ok()?.ok().ok()?.into_body_json().ok()?;
        let event = answer["Events"].as_array()?.iter().find(|event| event["CalendarID"] == calendar_id)?;
        let signed = event["SharedEvents"].as_array()?.iter().find(|part| part["Type"] == 2)?;
        let parsed = ical::VCalendar::from_str(signed["Data"].as_str()?).ok()?;
        let event = parsed.cal.events.into_iter().next()?;
        event.recurrence_id.is_none().then_some(event)
    }
}

/// Sends events ten at a time with a pause after each answer, slower after a 429.
pub(super) struct Sender<'a> {
    pub(super) account: &'a OpenAccount,
    pub(super) calendar_id: &'a str,
    pub(super) bootstrap: &'a CalendarBootstrap,
    pub(super) pause: Duration,
    pub(super) progress: &'a ImportProgress,
}

impl Sender<'_> {
    /// Sends `events`, each with its notifications, and gives each with Proton's event when it took it, else why not.
    /// One it refused, or that did not seal, is named in `failed` too. Stops when the import is cancelled.
    pub(super) async fn send<P: PGPProviderSync>(
        &mut self,
        pgp: &P,
        keys: &Keys<P>,
        events: Vec<(Ready, Value)>,
        failed: &mut Vec<String>,
    ) -> Result<Vec<(Ready, Result<Value, String>)>, MailError> {
        let mut out = Vec::new();
        let mut events = events.into_iter().peekable();
        while events.peek().is_some() {
            if self.progress.cancelled.load(Ordering::Relaxed) {
                break;
            }
            let mut batch: Vec<(Ready, Value)> = Vec::new();
            for (ready, notifications) in events.by_ref().take(AT_ONCE) {
                match import_item(pgp, keys, &ready.event, notifications) {
                    Ok(item) => batch.push((ready, item)),
                    Err(error) => {
                        tracing::warn!("an event to import did not seal: {error}");
                        failed.push(Problem { kind: PartKind::Event, id: ready.id.clone(), error: PartError::Encryption }.text());
                        out.push((ready, Err(PartError::Encryption.message().to_owned())));
                    }
                }
            }
            if batch.is_empty() {
                continue;
            }
            let mut slowed = 0;
            let answers = loop {
                match self.request(batch.iter().map(|(_, item)| item.clone()).collect()).await {
                    Ok(Answered::Taken(answers)) => break Ok(answers),
                    // Five times in a row is Proton's limit, not a pace to wait out: the request fails, as the SDK's
                    // own requests fail after their five tries (`RETRY_ATTEMPTS_MAX`).
                    Ok(Answered::SlowDown(_)) if slowed == SLOWED_MOST => break Err(MailError::Proton(Refusal::SlowDown)),
                    Ok(Answered::SlowDown(wait)) => {
                        // `processWithJails`: wait as Proton says, then go on half again slower.
                        tracing::warn!("Proton asked the import to slow down for {wait:?}");
                        slowed += 1;
                        self.pause = self.pause.mul_f64(SLOWER);
                        tokio::time::sleep(wait.max(self.pause)).await;
                    }
                    Err(error) => break Err(error),
                }
            };
            let answers = match answers {
                Ok(answers) => answers,
                // Every event of the request fails with it, as the web calendar fails them; the import goes on.
                Err(MailError::Proton(Refusal::Stopped(stopped))) => return Err(MailError::Proton(Refusal::Stopped(stopped))),
                Err(error) => {
                    let message = error.to_string();
                    for (ready, _) in batch {
                        failed.push(Problem { kind: PartKind::Event, id: ready.id.clone(), error: PartError::External(message.clone()) }.text());
                        out.push((ready, Err(message.clone())));
                    }
                    tokio::time::sleep(self.pause).await;
                    continue;
                }
            };
            let mut tether = self.account.context().user_stash().connection();
            for (index, (ready, _)) in batch.into_iter().enumerate() {
                let answer = answers.iter().find(|answer| answer["Index"].as_u64() == Some(index as u64)).unwrap_or(&Value::Null);
                let response = &answer["Response"];
                if response["Code"].as_u64() == Some(1000) && response["Event"].is_object() {
                    let event = response["Event"].clone();
                    if event.get("SharedEvents").is_some() {
                        store::keep_event(&mut tether, self.calendar_id, &event).await?;
                    }
                    self.progress.imported.fetch_add(1, Ordering::Relaxed);
                    out.push((ready, Ok(event)));
                } else {
                    let message = response["Error"].as_str().unwrap_or("The event could not be added").to_owned();
                    failed.push(Problem { kind: PartKind::Event, id: ready.id.clone(), error: PartError::External(message.clone()) }.text());
                    out.push((ready, Err(message)));
                }
            }
            tokio::time::sleep(self.pause).await;
        }
        Ok(out)
    }

    /// One request of the import, and Proton's answer to each event, or how long Proton asks it to wait.
    async fn request(&self, items: Vec<Value>) -> Result<Answered, MailError> {
        let body = json!({ "MemberID": self.bootstrap.member().id.to_string(), "IsImport": 1, "Events": items });
        let request = HttpReq::new(HttpMethod::PUT, format!("/calendar/v1/{}/events/sync", self.calendar_id))
            .body_json(body)
            .map_err(sdk)?;
        let response = request.send_with(self.account.context().session()).await.map_err(sdk)?;
        if response.is(429) {
            let seconds = response.headers().get("retry-after").and_then(|value| value.to_str().ok()).and_then(|value| value.trim().parse().ok());
            return Ok(Answered::SlowDown(Duration::from_secs(seconds.unwrap_or(0))));
        }
        let answer: Value = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        Ok(Answered::Taken(answer["Responses"].as_array().cloned().unwrap_or_default()))
    }
}

enum Answered {
    Taken(Vec<Value>),
    SlowDown(Duration),
}
