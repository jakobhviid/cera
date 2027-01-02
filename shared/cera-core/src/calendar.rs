//! An open account's calendars, read from Proton (ARCHITECTURE.md, "Calendar"): the list of calendars, and one range
//! of events fetched as Proton's web calendar fetches it and kept in the calendar's store (`store`), decrypted with
//! the calendar's key, and expanded into occurrences by `cera_calendar::recurrence`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use cera_calendar::recurrence::{Occurrence, Recurrence};
use jiff::Zoned;
use mail_calendar_api_v1::{CalendarBootstrap, CalendarEvent};
use mail_core_api::services::proton::AddressId;
use mail_crypto_calendar::{CalendarEventDecryptor, EncryptedIcsRef, KeyPackets, LockedCalendarKey};
use mail_crypto_inbox::proton_crypto::crypto::PGPProviderSync;
use mail_crypto_inbox::proton_crypto_account::keys::{AddressKeySelector, UnlockedAddressKeys};
use mail_ical::{VCalendar, VEvent};
use mail_muon::http::HttpReqExt as _;
use serde::Deserialize;
use serde_json::Value;

use crate::core::OpenAccount;
use crate::invitations::{Answer, Person};
use crate::mail::{MailError, sdk};

mod background;
mod adding;
mod busy;
mod changes;
pub(crate) mod dav;
mod day;
mod draft;
mod edit;
mod exporting;
pub mod found;
pub mod from_system;
mod importing;
mod meet;
mod messages;
mod sentence;
pub mod event_store;
pub mod mirror;
pub mod records;
mod own_settings;
mod poll;
mod reminders;
mod setup;
mod sharing;
pub mod shown;
mod store;
mod telling;
mod user_settings;
mod warm;
mod whole;
pub use adding::{HolidaysCalendar, holidays_in_language, holidays_of_country, subscription_refusal, suggested_holidays};
pub use changes::{Asking, Doing, Done, Mailing, SeriesQuestion, Target, Undo, copied, mailing, newly_invited, occurrences_for, said_told, series_question, told, told_words};
pub use draft::{Draft, UNNAMED};
pub(crate) use edit::forget_earlier_copy;
pub use edit::{Answered, EventFields, OwnCopy, Invitee, OfflineChange, Occurrences, RefusedChange, Reminder, Reply, ReplyState, Split, When};
pub use background::{BRING_IN_AT_MOST, BRING_IN_GAP, Background, HeldBack, LOOK_AGAIN, Rounds, Wants};
pub use cera_calendar::conference::Conference;
pub(crate) use busy::BusyKept;
pub use busy::{BUSY_KEPT, BusyRange, BusyTimes, askable};
pub use exporting::{EXPORT_CANCELLED, ExportProgress, Exported};
pub use importing::{IMPORT_ABOUT, ImportFile, ImportFileError, ImportProgress, Imported};
pub use sharing::{Access, LABEL_LONGEST, LinkAccess, MOST_LINKS, MOST_PEOPLE, SharedLink, SharedWith, Sharing, Standing, UPGRADE_TO_SHARE};
pub use own_settings::{CalendarChange, CalendarDetails, Changeable, DESCRIPTION_LONGEST, EVENT_LENGTHS, NAME_LONGEST};
pub use poll::{KEPT_INTERVAL, PollPlan, Windows};
pub use warm::{FILL_MONTHS_AHEAD, FILL_MONTHS_BACK, FILL_PART_GAP};
pub use whole::Filled;
pub use reminders::{DueReminder, LOOK_AHEAD};
pub use setup::{CALENDAR_COLOURS, FIRST_CALENDAR_NAME};
pub(crate) use telling::Holds;
pub use telling::{HeldTimes, Hold, LEAST_WAIT_SECONDS, Shown, Telling, answer_taken_back, answered_words, not_sent, put_back, told_in};
pub use user_settings::{CalendarSetting, CalendarSettings, default_calendar};
pub(crate) use user_settings::Answer as CalendarUserSettingsAnswer;
pub(crate) use meet::Meetings;
pub use meet::MeetCheck;
pub use sentence::{add_reading, fields_of_reading, reminder_of, set_people};
pub use messages::{MessageEvent, attendee_addresses, invitees, seeded, has_attendees_to_email, message_line, named_message, time_in_subject, title_of_subject};

/// What a calendar is to the person, as Proton's web calendar groups them in its sidebar (`calendarTaxonomy.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CalendarKind {
    /// One of the person's own (`CALENDAR_TYPE.PERSONAL`, its owner the member).
    Mine,
    /// Someone else's, shared with the person.
    Shared,
    /// An iCal address Proton fetches (`CALENDAR_TYPE.SUBSCRIPTION`), read-only.
    Subscribed,
    /// One of Proton's holiday calendars (`CALENDAR_TYPE.HOLIDAYS`).
    Holidays,
}

/// What [`OpenAccount::period_read`] found.
#[derive(Debug)]
pub struct PeriodRead {
    pub occurrences: Vec<EventOccurrence>,
    /// Why some calendar was read only from what the store holds: Proton out of reach ([`out_of_reach`]).
    pub held_only: Option<MailError>,
}

/// One of the account's calendars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarInfo {
    pub id: String,
    pub name: String,
    /// `#rrggbb`, as the person chose it.
    pub color: String,
    pub kind: CalendarKind,
    /// The person's address the calendar is theirs through (its member's).
    pub email: String,
    /// Whose calendar it is: for a shared one, the one who shared it.
    pub owner: String,
    /// Whether the person's web calendar shows it (the member's `Display`), which a window starts from.
    pub shown_at_proton: bool,
    /// The person's membership of it, whose `Display` Proton keeps (`calendar/v1/{id}/members/{member id}`).
    pub member_id: String,
    /// What the person wrote about it (the member's `Description`).
    pub description: String,
    /// Whether the person may make and change its events, as the web calendar's `getIsCalendarWritable` says: one
    /// of their own or shared with them, with the member's write permission. Subscribed and holiday calendars are
    /// read-only.
    pub writable: bool,
    /// Whether the member's `Flags` say the calendar is disabled (`getIsCalendarDisabled`: the person's own or the
    /// owner's `SELF_DISABLED` or `SUPER_OWNER_DISABLED`), as when a plan has fewer calendars than the person made.
    pub disabled: bool,
}

/// The account's calendars as last fetched, and when; the lock held while they are fetched.
#[derive(Default)]
pub(crate) struct KeptList {
    list: tokio::sync::Mutex<Option<(Instant, Vec<CalendarInfo>)>>,
    /// The person's calendar settings at Proton, or Proton's refusal of them, kept as the list is (`user_settings`).
    settings: tokio::sync::Mutex<Option<(Instant, Result<CalendarSettings, crate::problem::Problem>)>>,
    /// Proton's directory of holiday calendars, kept as the list is (`adding`).
    holidays: tokio::sync::Mutex<Option<(Instant, Vec<HolidaysCalendar>)>>,
    /// Each calendar's own settings (its default event length and reminders), kept as the list is (`own_settings`).
    details: tokio::sync::Mutex<HashMap<String, (Instant, CalendarDetails)>>,
    /// Each calendar's passphrase ID, read with its own settings: the SDK's bootstrap drops it, and a full link to the
    /// calendar names it (`sharing`).
    passphrase_ids: std::sync::Mutex<HashMap<String, String>>,
    /// The calendars whose own settings were asked for this run because the kept bootstrap lacked them (a store saved
    /// before they were kept): once each, so a bootstrap Proton gives without them is never asked again and again
    /// (`own_settings`).
    settings_asked: std::sync::Mutex<std::collections::HashSet<String>>,
    /// When each calendar's change log was last asked (a poll, or its starting point as a range was first fetched),
    /// for the account's timer, Refresh and warm-up to go by (`poll`, `background`, `warm`).
    polled: std::sync::Mutex<HashMap<String, Instant>>,
    /// When a change log last answered, by the wall clock: what the tray says its events are as of, while the
    /// background is held back (`poll`, `cera_core::tray`).
    updated: std::sync::Mutex<Option<jiff::Timestamp>>,
    /// What holds the account's background poll back on this platform, given as the poll starts (`Rounds::new`), so
    /// the tray can say its events are not being updated.
    held_back: std::sync::Mutex<Option<HeldBack>>,
    /// Rung when the list of calendars is to be read again: Proton said a calendar is gone.
    changed: std::sync::OnceLock<tokio::sync::watch::Sender<u64>>,
    /// The listeners that count the list read again from a ring of `changed` (the core process's, `remote::calendar`).
    dues: crate::settle::Dues,
}

tokio::task_local! {
    /// The account whose edit lock this task holds, so an edit made inside another (a DAV client's write through the
    /// window's own edits, a change through `update_event`) does not wait on itself.
    static EDITING: String;
}

impl OpenAccount {
    /// `work` under the account's edit lock: each change to its events, the window's or a DAV client's, one at a time,
    /// what it reads of the store and what it writes together. An edit already holding it goes on.
    pub(crate) async fn editing<T>(&self, work: impl Future<Output = T>) -> T {
        if EDITING.try_with(|holding| *holding == self.user_id).unwrap_or(false) {
            return work.await;
        }
        let _held = self.edit_lock().lock().await;
        EDITING.scope(self.user_id.clone(), work).await
    }
}

/// One lock per calendar, held while its ranges are read and fetched (`kept_events`).
#[derive(Default)]
pub(crate) struct RangeLocks {
    locks: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl RangeLocks {
    fn of(&self, calendar_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(locks.entry(calendar_id.to_owned()).or_default())
    }
}

/// What the account keeps in memory for reading its calendars (ARCHITECTURE.md, "Using the SDK"): each calendar's keys
/// once unlocked, by the bootstrap they were unlocked from, and each event's decrypted parts, by the event as Proton
/// gave it. Unlocking a calendar's keys takes the SDK tens of milliseconds every time, and every read decrypted every
/// event of its range again; Proton's web calendar keeps both in its memory the same way. Gone with the account.
#[derive(Default)]
pub(crate) struct Unlocked {
    /// By calendar.
    keys: std::sync::Mutex<HashMap<String, KeptKeys>>,
    /// By calendar and event.
    events: std::sync::Mutex<HashMap<(String, String), KeptEvent>>,
}

/// A calendar's keys as kept: its bootstrap's print, and the keys (a `Keys<P>`, for the one provider the core uses).
type KeptKeys = (u64, Arc<dyn std::any::Any + Send + Sync>);

/// An event as kept: its print as Proton gave it, and its parts decrypted.
type KeptEvent = (u64, Arc<Decrypted>);

/// An event's parts decrypted and joined, with each part's iCalendar text (`Keys::decrypt_parts`).
type Decrypted = (VEvent, Vec<String>);

/// How many decrypted events an account keeps at most: when more come, it starts afresh. A few years of a busy
/// calendar; each is a few kilobytes.
const DECRYPTED_KEPT: usize = 5000;

/// A print of what was read, to know it again: a bootstrap, an event as Proton gave it.
fn print(text: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Unlocked {
    fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The calendar's keys, if they were unlocked from the bootstrap printed `bootstrap`.
    fn keys<P: PGPProviderSync>(&self, calendar_id: &str, bootstrap: u64) -> Option<Arc<Keys<P>>> {
        let kept = Self::lock(&self.keys);
        let (printed, keys) = kept.get(calendar_id)?;
        (*printed == bootstrap).then(|| Arc::clone(keys).downcast::<Keys<P>>().ok()).flatten()
    }

    fn keep_keys<P: PGPProviderSync>(&self, calendar_id: &str, bootstrap: u64, keys: Arc<Keys<P>>) {
        Self::lock(&self.keys).insert(calendar_id.to_owned(), (bootstrap, keys));
    }

    /// Forgets the calendar's keys: an event would not open with them (an address's keys changed).
    fn forget_keys(&self, calendar_id: &str) {
        Self::lock(&self.keys).remove(calendar_id);
    }

    fn event(&self, calendar_id: &str, event_id: &str, printed: u64) -> Option<Arc<Decrypted>> {
        let kept = Self::lock(&self.events);
        let (print, decrypted) = kept.get(&(calendar_id.to_owned(), event_id.to_owned()))?;
        (*print == printed).then(|| Arc::clone(decrypted))
    }

    fn keep_event(&self, calendar_id: &str, event_id: &str, printed: u64, decrypted: Arc<Decrypted>) {
        let mut kept = Self::lock(&self.events);
        if kept.len() >= DECRYPTED_KEPT {
            kept.clear();
        }
        kept.insert((calendar_id.to_owned(), event_id.to_owned()), (printed, decrypted));
    }
}

/// How many calendars of an account a period reads at once, each asking its four kinds of event at once: the web
/// calendar asks every calendar's at once (`useCalendarsEvents`), Cera at most this many calendars at a time.
const CALENDARS_AT_ONCE: usize = 4;

/// One occurrence of an event in a range.
#[derive(Clone, Debug)]
pub struct EventOccurrence {
    pub calendar_id: String,
    /// The event's iCalendar UID: the same meeting kept in two accounts' calendars has one (an invitation's copy in the
    /// invited person's calendar carries the organiser's UID), which overlaps across accounts count once. None for an
    /// event only just made, before the store has read it back.
    pub uid: Option<String>,
    pub event_id: String,
    pub summary: String,
    pub location: Option<String>,
    /// The notes.
    pub description: Option<String>,
    /// Whether the event repeats.
    pub recurring: bool,
    /// One occurrence of a repeating event changed on its own (a "single edit", with a RECURRENCE-ID): a change to
    /// it asks about the series as a repeating event's does.
    pub changed_occurrence: bool,
    /// Whether it was cancelled (`STATUS:CANCELLED`): an invitation its organizer called off stays in the invited
    /// person's calendar, which the web calendar shows struck through until they remove it.
    pub cancelled: bool,
    pub occurrence: Occurrence,
    pub organizer: Option<Person>,
    /// Those invited, with their answers as Proton keeps them.
    pub attendees: Vec<Attendee>,
    /// The person was invited to it (not its organizer), with their answer so far.
    pub invited: Option<Invited>,
    /// Its meeting link, for Join (`cera_calendar::links`).
    pub link: Option<String>,
    /// It has a conference the event keeps as Proton's apps do (`cera_calendar::conference`), which Remove Meet Link
    /// takes away; a link only written in the place or the notes is not one.
    pub conference: bool,
    /// A change to it made offline waits to go to Proton.
    pub waiting: bool,
    /// A change to it is on its way to Proton: shown at once, as Proton will keep it, and marked until Proton answers
    /// (taken back, with the toast saying why, should Proton refuse it). DESIGN.md, "Changes show at once".
    pub sending: bool,
    /// When Proton put the event in this calendar (its `CreateTime`, seconds since the Unix epoch): for an
    /// invitation, about when it came (`cera_core::notify`).
    pub created: i64,
    /// A change to it made offline that Proton refused once it went, in Proton's words: the event is as Proton keeps
    /// it, marked until the person dismisses it ([`OpenAccount::dismiss_refusal`]) or changes it again.
    pub refused: Option<String>,
    /// The booking page it was booked through (its `X-PM-BOOKINGUID`, `crate::booking::booked_uid`).
    pub booked: Option<String>,
}

/// What the store holds for a search: the occurrences, and the span of time the ranges already fetched cover (none
/// while nothing has been fetched).
#[derive(Clone, Debug)]
pub struct Loaded {
    pub occurrences: Vec<EventOccurrence>,
    pub span: Option<(Zoned, Zoned)>,
    /// How much of the calendars searched is in the store: every event once they are whole, else how far the fill
    /// has come (`calendar::whole`).
    pub filled: Filled,
}

/// When an occurrence starts, in seconds: an all-day one at the start of its first day in `zone`.
fn starts_at(when: &cera_calendar::recurrence::When, zone: &jiff::tz::TimeZone) -> i64 {
    use cera_calendar::recurrence::When;
    match when {
        When::Timed { start, .. } => start.timestamp().as_second(),
        When::AllDay { first, .. } => first.to_zoned(zone.clone()).map_or(0, |start| start.timestamp().as_second()),
    }
}

/// Someone invited to an event, as the event shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attendee {
    pub person: Person,
    pub answer: Option<Answer>,
}

/// The person's place in an event they were invited to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invited {
    /// None while they have not answered.
    pub answer: Option<Answer>,
}

/// The event kinds Proton answers apart for a range, all four asked for, as the web calendar does
/// (`getPaginatedEvents.ts`): timed events inside the range and begun before it, all-day ones the same.
const EVENT_KINDS: [u8; 4] = [0, 1, 2, 3];

/// Events per page, as the web calendar asks.
const PAGE_SIZE: &str = "100";

/// The longest range asked of Proton at once: Proton refuses a longer one ("Time window is too big", code 2000; 62
/// days answered and 120 refused for lab account A, 2026-12-27), so a longer range is asked in parts.
pub const LONGEST_FETCH: jiff::SignedDuration = jiff::SignedDuration::from_hours(62 * 24);

/// How long the list of calendars is kept before a window's next look asks Proton again.
const LIST_KEPT: std::time::Duration = KEPT_INTERVAL;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Calendars {
    calendars: Vec<RawCalendar>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawCalendar {
    #[serde(rename = "ID")]
    id: String,
    #[serde(default, rename = "Type")]
    kind: u8,
    #[serde(default)]
    owner: Option<RawOwner>,
    members: Vec<RawMember>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawOwner {
    #[serde(default)]
    email: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawMember {
    #[serde(default, rename = "ID")]
    id: String,
    name: String,
    color: String,
    #[serde(default)]
    email: String,
    #[serde(default = "shown")]
    display: u8,
    #[serde(default)]
    priority: i64,
    #[serde(default)]
    permissions: u32,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    flags: u32,
}

/// The web calendar's `CALENDAR_PERMISSIONS.WRITE`.
const WRITE: u32 = 16;

/// The web calendar's `CALENDAR_FLAGS.SELF_DISABLED` and `SUPER_OWNER_DISABLED`.
const DISABLED: u32 = 32 | 64;

fn shown() -> u8 {
    1
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct EventsPage {
    events: Vec<serde_json::Value>,
    more: u8,
}

/// A calendar as Proton lists it, and its member's priority (the order the web calendar lists them in).
fn calendar_of(raw: RawCalendar) -> (CalendarInfo, i64) {
    let member = raw.members.into_iter().next();
    let email = member.as_ref().map(|member| member.email.clone()).unwrap_or_default();
    let owner = raw.owner.map(|owner| owner.email).unwrap_or_default();
    let kind = match raw.kind {
        1 => CalendarKind::Subscribed,
        2 => CalendarKind::Holidays,
        // `getIsOwnedCalendar`: the owner is the member.
        _ if !owner.is_empty() && !owner.eq_ignore_ascii_case(&email) => CalendarKind::Shared,
        _ => CalendarKind::Mine,
    };
    let priority = member.as_ref().map_or(0, |member| member.priority);
    let info = CalendarInfo {
        id: raw.id,
        name: member.as_ref().map(|member| member.name.clone()).unwrap_or_default(),
        color: member.as_ref().map(|member| member.color.clone()).unwrap_or_default(),
        kind,
        email,
        owner,
        shown_at_proton: member.as_ref().is_none_or(|member| member.display != 0),
        member_id: member.as_ref().map(|member| member.id.clone()).unwrap_or_default(),
        description: member.as_ref().and_then(|member| member.description.clone()).unwrap_or_default(),
        writable: matches!(kind, CalendarKind::Mine | CalendarKind::Shared) && member.as_ref().is_some_and(|member| member.permissions & WRITE != 0),
        disabled: member.as_ref().is_some_and(|member| member.flags & DISABLED != 0),
    };
    (info, priority)
}

/// The calendars in Proton's answer to `GET calendar/v1`, by kind and then in the person's order.
fn list_of(answer: serde_json::Value) -> Result<Vec<CalendarInfo>, MailError> {
    let calendars: Calendars = serde_json::from_value(answer).map_err(sdk)?;
    let mut listed: Vec<(CalendarInfo, i64)> = calendars.calendars.into_iter().map(calendar_of).collect();
    listed.sort_by_key(|(info, priority)| (info.kind, *priority));
    Ok(listed.into_iter().map(|(info, _)| info).collect())
}

tokio::task_local! {
    /// Whether the read under way is still wanted ([`while_wanted`]).
    static WANTED: Arc<dyn Fn() -> bool + Send + Sync>;
}

/// Runs `read` (a period's read, as a window makes it) asking `wanted` before each range it would fetch from Proton:
/// once the window has moved past it, nothing more is fetched and the read gives what the store holds, which the
/// window drops. Ten quick steps through cold months then ask only for the weeks the person stops on.
pub async fn while_wanted<T>(wanted: Arc<dyn Fn() -> bool + Send + Sync>, read: impl std::future::Future<Output = T>) -> T {
    WANTED.scope(wanted, read).await
}

/// How long a step that comes quickly after another waits before its read asks Proton: a run of steps (Alt+Right
/// held, ‹ › pressed several times) asks only for the period it stops on, never for each it passes (found with EV1:
/// one account's events asked 64 times in a minute). A step after a pause asks at once.
pub const STEP_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// A window's steps from period to period, for [`Steps::settle`]: one per window, both platforms.
#[derive(Debug, Default)]
pub struct Steps {
    last: std::sync::Mutex<Option<std::time::Instant>>,
}

impl Steps {
    /// A step is made now: how long its read waits before asking Proton, [`STEP_SETTLE`] where the step before it
    /// came less than that ago, else nothing. The read then goes through [`while_wanted`], so a read the window no
    /// longer wants when the wait is over asks Proton nothing and gives what the store holds.
    pub fn settle(&self) -> std::time::Duration {
        let now = std::time::Instant::now();
        let before = self.last.lock().map(|mut last| last.replace(now)).unwrap_or(None);
        if before.is_some_and(|before| now.duration_since(before) < STEP_SETTLE) { STEP_SETTLE } else { std::time::Duration::ZERO }
    }
}

/// Whether the read under way is wanted: always, outside [`while_wanted`].
fn wanted() -> bool {
    WANTED.try_with(|wanted| wanted()).unwrap_or(true)
}

/// Whether Proton says the calendar asked about is not there (`NOT_FOUND_ERROR` 2501, `INVALID_ID_ERROR` 2061, or a
/// 404): deleted, or the person left it.
fn gone(error: &MailError) -> bool {
    matches!(error, MailError::Proton(crate::problem::Problem::Refused { code: 2501 | 2061 | 404, .. }))
}

/// Whether Proton could not be asked, or asked to be asked later: offline, busy, slowing Cera down, the request guard
/// stopping the kind. What the store holds is read instead, and the window says so.
pub fn out_of_reach(error: &MailError) -> bool {
    error.worth_retrying() || matches!(error, MailError::Proton(crate::problem::Problem::Stopped(_)))
}

impl OpenAccount {
    /// The account's calendars, with the name and colour the person gave each, by kind and then in the order the
    /// person's web calendar lists them. Kept for a few minutes: windows opening, Go To and a poll's look at the list
    /// within them ask Proton once. (Proton tells of a changed list only in the account's own event loop, which the
    /// SDK does not pass on.)
    /// Out of Proton's reach (offline, Proton busy, the request guard stopping the list), the list last given is
    /// read instead, from memory or the store, so a window opened offline shows the calendars it has.
    pub async fn calendars(&self) -> Result<Vec<CalendarInfo>, MailError> {
        let mut kept = self.calendar_list().list.lock().await;
        if let Some((at, list)) = &*kept
            && at.elapsed() < LIST_KEPT
        {
            return Ok(list.clone());
        }
        let asked = async {
            // Known offline, nothing is tried: a request out of reach takes seconds to fail (ARCHITECTURE.md, "Using the SDK").
            if self.known_offline() {
                return Err(MailError::Proton(crate::problem::Problem::Offline));
            }
            let request = crate::api::get("/calendar/v1", &[]).map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            response.ok().map_err(sdk)?.into_body_json::<serde_json::Value>().map_err(sdk)
        };
        let mut tether = self.context().user_stash().connection();
        let answer = match asked.await {
            Ok(answer) => {
                store::keep_list(&mut tether, &answer).await?;
                // A calendar deleted at Proton, or left: what the store holds of it goes.
                let listed = list_of(answer.clone())?;
                for gone in store::calendars_kept(&mut tether).await?.into_iter().filter(|id| !listed.iter().any(|calendar| &calendar.id == id)) {
                    store::forget_calendar(&mut tether, &gone).await?;
                }
                answer
            }
            Err(error) if out_of_reach(&error) => {
                if let Some((_, list)) = &*kept {
                    return Ok(list.clone());
                }
                match store::list(&mut tether).await? {
                    Some(answer) => return list_of(answer),
                    None => return Err(error),
                }
            }
            Err(error) => return Err(error),
        };
        let list = list_of(answer)?;
        *kept = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    /// The person's busy times for Insert ▸ Free Times… (`crate::free_times`): the week from `now` as the store holds
    /// it, over the calendars that make the person busy ([`crate::free_times::counted`]), with **no request to
    /// Proton**: the list as last given (from memory or the store) and each calendar's events as kept (the fill keeps
    /// the weeks around today). A calendar that cannot be read leaves the others; none held, the week is free.
    pub async fn free_times_week(&self, now: &Zoned) -> crate::free_times::Week {
        let (from, to) = crate::free_times::span(now);
        let (found, own_free) = self.counted_occurrences(&from, &to).await;
        crate::free_times::week(now, &found, &|occurrence| own_free.get(&occurrence.event_id).copied())
    }

    /// The person's own busy times in `range` for Find a Time (D-0132), as the slots Proton gives other people's: the
    /// events of the calendars that make the person busy ([`crate::free_times::counted`]) that do so
    /// ([`crate::free_times::makes_busy`]), from the store, with **no request to Proton**.
    pub async fn own_busy_slots(&self, range: &BusyRange) -> Vec<cera_calendar::busy::Slot> {
        let zone = jiff::tz::TimeZone::get(&range.zone).unwrap_or_else(|_| jiff::tz::TimeZone::system());
        let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|time| time.to_zoned(zone.clone()));
        let (Ok(from), Ok(to)) = (at(range.from), at(range.to)) else { return Vec::new() };
        let (found, own_free) = self.counted_occurrences(&from, &to).await;
        crate::free_times::busy_slots(&found, &|occurrence| own_free.get(&occurrence.event_id).copied())
    }

    /// The occurrences from `from` to `to` of the calendars that make the person busy, as the store holds them, and
    /// each event's own busy or free: no request (see [`Self::free_times_week`]).
    async fn counted_occurrences(&self, from: &Zoned, to: &Zoned) -> (Vec<EventOccurrence>, HashMap<String, bool>) {
        let mut calendars = self.kept_calendars().await;
        if calendars.is_empty() {
            let mut tether = self.context().user_stash().connection();
            if let Ok(Some(answer)) = store::list(&mut tether).await {
                calendars = list_of(answer).unwrap_or_default();
            }
        }
        let mut found = Vec::new();
        let mut own_free = HashMap::new();
        // Each calendar's "Show others when I'm busy" as the store keeps it (D-0086): no request.
        let mut shows_busy = HashMap::new();
        for calendar in &calendars {
            shows_busy.insert(calendar.id.clone(), self.kept_calendar_details(&calendar.id).await.and_then(|details| details.shows_busy));
        }
        let counted = crate::free_times::counted(&calendars, &|calendar| shows_busy.get(&calendar.id).copied().flatten());
        for calendar in counted {
            // A calendar the store has never read (no bootstrap kept) holds no times, and reading it would ask Proton.
            if !matches!(store::bootstrap(&mut self.context().user_stash().connection(), &calendar.id).await, Ok(Some(_))) {
                continue;
            }
            match self.occurrences_read(&calendar.id, Some(&calendar.email), from, to, false, &mut own_free).await {
                Ok(occurrences) => found.extend(occurrences),
                Err(error) => tracing::warn!(calendar = %calendar.id, %error, "a calendar's busy times could not be read"),
            }
        }
        (found, own_free)
    }

    /// The calendars as last fetched, however long ago, and **no request**: empty until a window has listed them. For
    /// what only reads (the tray's next event); [`Self::calendars`] asks Proton when its list is older than a few
    /// minutes.
    pub async fn kept_calendars(&self) -> Vec<CalendarInfo> {
        self.calendar_list().list.lock().await.as_ref().map(|(_, list)| list.clone()).unwrap_or_default()
    }

    /// The calendars as last listed, from memory or else the store, and **no request**: `None` until they have been
    /// listed once on this computer. For what only reads: the settings windows' Default Calendar on both platforms,
    /// and the system's calendar (`mirror`), which must tell a calendar gone from the list from a list not read yet.
    pub async fn listed_calendars(&self) -> Result<Option<Vec<CalendarInfo>>, MailError> {
        if let Some((_, list)) = &*self.calendar_list().list.lock().await {
            return Ok(Some(list.clone()));
        }
        match store::list(&mut self.context().user_stash().connection()).await? {
            Some(answer) => list_of(answer).map(Some),
            None => Ok(None),
        }
    }

    /// The day the person's weeks start on, as their Proton settings say (`UserSettings.WeekStart`, which the SDK
    /// keeps: no request); none for their locale's, which the platform knows.
    pub async fn week_start(&self) -> Option<jiff::civil::Weekday> {
        use mail_core_common::datatypes::WeekStart;
        match self.context().user_context().user_settings().await.ok()?.week_start {
            WeekStart::Monday => Some(jiff::civil::Weekday::Monday),
            WeekStart::Saturday => Some(jiff::civil::Weekday::Saturday),
            WeekStart::Sunday => Some(jiff::civil::Weekday::Sunday),
            WeekStart::Default => None,
        }
    }

    /// A watch that rings when the list of calendars is to be read again (Proton said one of them is gone), for a
    /// window to list them anew. Asks nothing.
    pub fn watch_calendar_list(&self) -> tokio::sync::watch::Receiver<u64> {
        self.calendar_list().changed.get_or_init(|| tokio::sync::watch::channel(0).0).subscribe()
    }

    /// As [`Self::watch_calendar_list`], for a listener that lists the calendars again at each ring: what a ring makes
    /// due is counted until it takes it (`cera_core::settle`, [`crate::settle::Due`]).
    pub(crate) fn watch_calendar_list_counted(&self) -> (tokio::sync::watch::Receiver<u64>, Arc<crate::settle::Due>) {
        (self.watch_calendar_list(), self.calendar_list().dues.listen())
    }

    /// Rings the list's watch, so the windows list the calendars again (from what is kept, or from Proton where the
    /// kept list was forgotten): after the person made, changed or joined one through the core process.
    pub fn calendars_changed(&self) {
        if let Some(changed) = self.calendar_list().changed.get() {
            self.calendar_list().dues.ring(self.background_work());
            changed.send_modify(|count| *count += 1);
        }
    }

    /// Forgets the kept list of calendars, so the next look asks Proton: after the person made one.
    pub(crate) async fn forget_calendars(&self) {
        *self.calendar_list().list.lock().await = None;
        // A first calendar made: settings refused for want of one are asked again.
        *self.calendar_list().settings.lock().await = None;
    }

    /// The occurrences in one calendar from `from` to `to`, decrypted, sorted by start. `zone` is the person's: the
    /// range Proton answers for is read in it, and floating times are placed in it.
    pub async fn occurrences(
        &self,
        calendar_id: &str,
        from: &Zoned,
        to: &Zoned,
    ) -> Result<Vec<EventOccurrence>, MailError> {
        self.occurrences_as(calendar_id, None, from, to, true).await
    }

    /// The occurrences from `from` to `to` in each of `calendars`, as a window shows a period: each calendar read as
    /// [`Self::occurrences`] reads it, the person's answer to an invitation found by the calendar's address. A
    /// calendar that cannot be read leaves the others, the log saying why; the first such failure is given only when
    /// none could be read.
    pub async fn period(&self, calendars: &[CalendarInfo], from: &Zoned, to: &Zoned) -> Result<Vec<EventOccurrence>, MailError> {
        Ok(self.period_read(calendars, from, to).await?.occurrences)
    }

    /// [`Self::period`], saying whether Proton was out of reach for any calendar ([`out_of_reach`]): that calendar is
    /// read from what the store holds of the range (as a search reads it, an event kept only by its times left out),
    /// and `held_only` says why, for the window to say it shows what this computer has.
    pub async fn period_read(&self, calendars: &[CalendarInfo], from: &Zoned, to: &Zoned) -> Result<PeriodRead, MailError> {
        let mut held_only = None;
        // Known offline, nothing is tried: each calendar is read from the store at once.
        let fetch = !self.known_offline();
        if !fetch {
            held_only = Some(MailError::Proton(crate::problem::Problem::Offline));
        }
        let mut found = Vec::new();
        let mut failed = None;
        let mut read = 0;
        // Each calendar has a lock of its own (`RangeLocks`), so several are read at once; in their order. A plain
        // loop, not a stream's closure: the future must stay `Send` for a window's task.
        let mut reads = Vec::with_capacity(calendars.len());
        for group in calendars.chunks(CALENDARS_AT_ONCE) {
            let mut asked = Vec::with_capacity(group.len());
            for calendar in group {
                asked.push(self.occurrences_as(&calendar.id, Some(&calendar.email), from, to, fetch));
            }
            reads.extend(group.iter().zip(futures::future::join_all(asked).await));
        }
        for (calendar, result) in reads {
            let result = match result {
                Err(error) if out_of_reach(&error) => {
                    let held = self.occurrences_as(&calendar.id, Some(&calendar.email), from, to, false).await;
                    if held.is_ok() {
                        held_only.get_or_insert(error);
                    }
                    held
                }
                result => result,
            };
            match result {
                Ok(occurrences) => {
                    read += 1;
                    found.extend(occurrences);
                }
                Err(error) => {
                    tracing::warn!(calendar = %calendar.id, %error, "a calendar could not be read");
                    failed.get_or_insert(error);
                }
            }
        }
        if read == 0
            && let Some(error) = failed
        {
            return Err(error);
        }
        found.sort_by_key(|found| found.occurrence.moment);
        Ok(PeriodRead { occurrences: found, held_only })
    }

    /// Whether the SDK's network monitor knows the account to be offline: no request, for a window to read again once
    /// it is back.
    pub fn offline(&self) -> bool {
        self.known_offline()
    }

    /// The occurrences the store holds for `calendars`, for a search (DESIGN.md, "The Calendar window", Search): those
    /// starting inside the ranges already fetched, read as [`Self::period`] reads them but with **no request to Proton**
    /// (an event the store keeps only by its times is left out), and the span those ranges cover, for the window to say
    /// what was searched. Sorted by start. Nothing here asks Proton: a search is the person's typing, not a reason to
    /// fetch every week there is (Proton cannot search events on its server, ARCHITECTURE.md, "Calendar").
    pub async fn loaded_occurrences(&self, calendars: &[CalendarInfo], zone: &jiff::tz::TimeZone) -> Result<Loaded, MailError> {
        let mut found = Vec::new();
        let mut span: Option<(i64, i64)> = None;
        for calendar in calendars {
            let mut tether = self.context().user_stash().connection();
            let mut covered = store::covered(&mut tether, &calendar.id).await?;
            // A whole calendar holds every event, so what it covers is the span of them all (an event the change log
            // brought later may lie past the range filled), whatever the ranges fetched say.
            if store::whole_state(&mut tether, &calendar.id).await?.is_some_and(|state| state.whole)
                && let Some((from, to)) = store::events_span(&mut tether, &calendar.id).await?
            {
                let (first, last) = (covered.first().map_or(from, |range| range.0.min(from)), covered.last().map_or(to + 1, |range| range.1.max(to + 1)));
                covered = vec![(first, last)];
            }
            let (Some(first), Some(last)) = (covered.first().map(|range| range.0), covered.last().map(|range| range.1)) else { continue };
            span = Some(span.map_or((first, last), |(from, to)| (from.min(first), to.max(last))));
            let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|moment| moment.to_zoned(zone.clone())).map_err(sdk);
            let occurrences = self.occurrences_as(&calendar.id, Some(&calendar.email), &at(first)?, &at(last)?, false).await?;
            found.extend(occurrences.into_iter().filter(|occurrence| {
                let start = starts_at(&occurrence.occurrence.when, zone);
                covered.iter().any(|(from, to)| *from <= start && start < *to)
            }));
        }
        found.sort_by_key(|found| found.occurrence.moment);
        let moment = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|moment| moment.to_zoned(zone.clone())).map_err(sdk);
        let span = match span {
            Some((from, to)) => Some((moment(from)?, moment(to)?)),
            None => None,
        };
        let filled = self.calendars_filled(calendars).await?;
        Ok(Loaded { occurrences: found, span, filled })
    }

    /// The occurrences from `from` to `to` in each of `calendars` as the store holds them, read as [`Self::period`]
    /// reads them but with **no request to Proton** (an event the store keeps only by its times is left out), sorted
    /// by start: what an AI agent's `list_events` answers (`crate::mcp::read`), which never fetches.
    pub async fn held_period(&self, calendars: &[CalendarInfo], from: &Zoned, to: &Zoned) -> Result<Vec<EventOccurrence>, MailError> {
        let mut found = Vec::new();
        for calendar in calendars {
            // A calendar nothing was fetched of yet holds no event, and reading it would unlock its keys, which may ask.
            if store::covered(&mut self.context().user_stash().connection(), &calendar.id).await?.is_empty() {
                continue;
            }
            found.extend(self.occurrences_as(&calendar.id, Some(&calendar.email), from, to, false).await?);
        }
        found.sort_by_key(|found| found.occurrence.moment);
        Ok(found)
    }

    /// The calendars as last listed and their occurrences from `from` to `to`, as the store holds them, with **no
    /// request to Proton**: what Go To opened from outside a window reads (DESIGN.md, "Go To from anywhere"), since a
    /// key pressed anywhere must never cost a request. Nothing before the calendars were listed once.
    pub async fn held_events(&self, from: &Zoned, to: &Zoned) -> Result<(Vec<CalendarInfo>, Vec<EventOccurrence>), MailError> {
        let calendars = self.listed_calendars().await?.unwrap_or_default();
        let events = self.held_period(&calendars, from, to).await?;
        Ok((calendars, events))
    }

    /// The invitations waiting for the person's answer in their own calendars among `calendars`, from `from` to
    /// `to` (as [`Self::period`] reads them, from the store): each event once, at its first occurrence not over by
    /// `from`, soonest first, none cancelled. What the Invitations row lists, from every calendar shown or not.
    pub async fn waiting_invitations(&self, calendars: &[CalendarInfo], from: &Zoned, to: &Zoned) -> Result<Vec<EventOccurrence>, MailError> {
        let own: Vec<CalendarInfo> = calendars.iter().filter(|calendar| calendar.kind == CalendarKind::Mine).cloned().collect();
        if own.is_empty() {
            return Ok(Vec::new());
        }
        // Whole days, so a second look a minute later reads what the first kept and asks Proton nothing.
        let day = |at: &Zoned| at.start_of_day().map_err(sdk);
        let (first, last) = (day(from)?, day(to)?.tomorrow().map_err(sdk)?);
        let mut seen = std::collections::HashSet::new();
        Ok(self
            .period(&own, &first, &last)
            .await?
            .into_iter()
            .filter(|occurrence| waiting(occurrence, from))
            .filter(|occurrence| seen.insert((occurrence.calendar_id.clone(), occurrence.event_id.clone())))
            .collect())
    }

    /// [`Self::waiting_invitations`] from what the store holds alone, with **no request to Proton**: what the Mac's
    /// toolbar Invitations reads, again whenever the store changes, since a store change must never cause a fetch (the
    /// calendars are filled whole by their own paced step, docs/design/caching.md).
    pub async fn held_invitations(&self, calendars: &[CalendarInfo], from: &Zoned, to: &Zoned) -> Result<Vec<EventOccurrence>, MailError> {
        let own: Vec<CalendarInfo> = calendars.iter().filter(|calendar| calendar.kind == CalendarKind::Mine).cloned().collect();
        let mut seen = std::collections::HashSet::new();
        Ok(self
            .held_period(&own, from, to)
            .await?
            .into_iter()
            .filter(|occurrence| waiting(occurrence, from))
            .filter(|occurrence| seen.insert((occurrence.calendar_id.clone(), occurrence.event_id.clone())))
            .collect())
    }

    /// [`Self::occurrences`], `email` the calendar's address, by which the person is found among an event's
    /// attendees.
    ///
    /// With `fetch` off nothing is asked of Proton: only what the store holds is read ([`Self::loaded_occurrences`]).
    async fn occurrences_as(
        &self,
        calendar_id: &str,
        email: Option<&str>,
        from: &Zoned,
        to: &Zoned,
        fetch: bool,
    ) -> Result<Vec<EventOccurrence>, MailError> {
        self.occurrences_read(calendar_id, email, from, to, fetch, &mut HashMap::new()).await
    }

    /// [`Self::occurrences_as`], and into `own_free` each event's own busy or free where it says one (its `TRANSP`:
    /// `true` for free, `false` for busy), by event ID; an event that says neither is not in it. Insert ▸ Free Times…
    /// honours it (`crate::free_times::week`).
    async fn occurrences_read(
        &self,
        calendar_id: &str,
        email: Option<&str>,
        from: &Zoned,
        to: &Zoned,
        fetch: bool,
        own_free: &mut HashMap<String, bool>,
    ) -> Result<Vec<EventOccurrence>, MailError> {
        let events = self.kept_events(calendar_id, from, to, fetch).await?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let (bootstrap, keys) = self.unlocked(&pgp, calendar_id).await?;
        let zone = from.time_zone().clone();
        let waiting = self.waiting_events(calendar_id).await?;
        let refused = self.refused_events(calendar_id).await?;
        let sending = self.sending_events(calendar_id).await?;

        // Each event decrypted once: read again unchanged, it is taken from memory (`Unlocked`).
        let kept = self.calendar_unlocked();
        let mut decrypted = Vec::new();
        for (event, raw) in &events {
            let (id, printed) = (event.id.to_string(), print(&raw.to_string()));
            if let Some(parts) = kept.event(calendar_id, &id, printed) {
                let (vevent, texts) = (*parts).clone();
                decrypted.push((event, raw, vevent, texts));
                continue;
            }
            match keys.decrypt_parts(self, &pgp, &bootstrap, event).await {
                Ok(parts) => {
                    kept.keep_event(calendar_id, &id, printed, Arc::new(parts.clone()));
                    let (vevent, texts) = parts;
                    decrypted.push((event, raw, vevent, texts));
                }
                // One event that cannot be read does not hide the others; the log says which. The keys are
                // unlocked afresh for the next read, in case an address's keys changed since they were kept.
                Err(error) => {
                    tracing::warn!(event = %event.id, %error, "a calendar event could not be read");
                    kept.forget_keys(calendar_id);
                }
            }
        }

        // An override (an event with a RECURRENCE-ID) replaces one occurrence of its series.
        let mut overridden: HashMap<String, Vec<cera_calendar::recurrence::Moment>> = HashMap::new();
        for (_, _, vevent, _) in &decrypted {
            if let (Some(uid), Ok(Some(moment))) = (uid_of(vevent), Recurrence::overridden_moment(vevent, &zone)) {
                overridden.entry(uid).or_default().push(moment);
            }
        }

        let mut found = Vec::new();
        for (event, raw, vevent, texts) in decrypted {
            let mut recurrence = match Recurrence::new(&vevent, &zone) {
                Ok(recurrence) => recurrence,
                Err(error) => {
                    tracing::warn!(event = %event.id, %error, "a calendar event's times could not be read");
                    continue;
                }
            };
            if vevent.recurrence_id.is_none() {
                for moment in uid_of(&vevent).and_then(|uid| overridden.get(&uid)).into_iter().flatten() {
                    recurrence.exclude(*moment);
                }
            }
            let text = |text: Option<&mail_ical::Text>| text.map(|text| text.as_str().to_owned()).filter(|text| !text.trim().is_empty());
            let summary = text(vevent.summary.as_ref().map(|summary| &summary.value)).unwrap_or_default();
            let location = text(vevent.location.as_ref().map(|location| &location.value));
            let description = text(vevent.description.as_ref().map(|description| &description.value));
            let conference = texts.iter().find_map(|ics| cera_calendar::links::conference_url(ics));
            let link = cera_calendar::links::meeting_link(conference.as_deref(), location.as_deref(), description.as_deref());
            // The notes without the conference's block, as the web calendar's popover shows them. A Proton Meet link
            // the person wrote in the notes is theirs to take out: the event has a conference to remove only where
            // Proton's properties or the block hold one.
            let blocked = description.as_deref().is_some_and(|notes| notes.contains(cera_calendar::conference::SEPARATOR));
            let read = cera_calendar::conference::read(&texts, description.as_deref());
            let has_conference = read.is_some() && (blocked || cera_calendar::conference::read(&texts, None).is_some());
            let description = if read.is_some() {
                description.map(|notes| cera_calendar::conference::without_details(&notes).trim().to_owned()).filter(|notes| !notes.is_empty())
            } else {
                description
            };
            let (organizer, attendees, invited) = edit::people(&vevent, raw, email);
            let id = event.id.to_string();
            let is_waiting = waiting.contains(&id);
            let is_sending = sending.contains(&id);
            let created = raw["CreateTime"].as_i64().unwrap_or_default();
            let refusal = refused.get(&id).cloned();
            let booked = crate::booking::booked_uid(&texts);
            let uid = uid_of(&vevent);
            if let Some(free) = crate::free_times::own_free(&texts) {
                own_free.insert(id.clone(), free);
            }
            for occurrence in recurrence.between(from, to).map_err(sdk)? {
                found.push(EventOccurrence {
                    calendar_id: calendar_id.to_owned(),
                    uid: uid.clone(),
                    event_id: id.clone(),
                    summary: summary.clone(),
                    location: location.clone(),
                    description: description.clone(),
                    recurring: vevent.rrule.is_some(),
                    changed_occurrence: vevent.recurrence_id.is_some(),
                    cancelled: vevent.status == Some(mail_ical::Status::Cancelled),
                    occurrence,
                    organizer: organizer.clone(),
                    attendees: attendees.clone(),
                    invited,
                    link: link.clone(),
                    conference: has_conference,
                    waiting: is_waiting,
                    sending: is_sending,
                    created,
                    refused: refusal.clone(),
                    booked: booked.clone(),
                });
            }
        }
        // The changes waiting to tell people, shown as they will be (`telling`).
        self.holds().show(calendar_id, &mut found, from, to);
        Ok(found)
    }

    /// The events touching the range from the calendar's store, the range fetched first if the store has not got
    /// all of it (in parts no longer than Proton answers, [`LONGEST_FETCH`]), and each event known only by its times
    /// fetched again by itself. One read of a calendar at a time: a second window asking for the same weeks waits for
    /// the first's fetch and finds them kept.
    async fn kept_events(&self, calendar_id: &str, from: &Zoned, to: &Zoned, fetch: bool) -> Result<Vec<(CalendarEvent, Value)>, MailError> {
        let lock = self.range_locks().of(calendar_id);
        let _reading = lock.lock().await;
        let (start, end) = (from.timestamp().as_second(), to.timestamp().as_second());
        let mut tether = self.context().user_stash().connection();
        // Only the parts not kept are asked for: a range reaching a little past a kept one (a window's "now") asks
        // for that little, never the whole again (ARCHITECTURE.md, "Using the SDK").
        // A read no window wants any more (a step past it) fetches nothing more, and gives what is kept.
        let missing = if fetch && wanted() { store::missing(&mut tether, calendar_id, start, end).await? } else { Vec::new() };
        if !missing.is_empty() && store::since(&mut tether, calendar_id).await?.is_none() {
            // The change log is followed from before the fetch, so nothing between the two is missed.
            let latest = self.calendar_latest(calendar_id).await?;
            store::keep_since(&mut tether, calendar_id, &latest).await?;
        }
        let zone = from.time_zone().clone();
        for (gap_start, gap_end) in missing {
            let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|moment| moment.to_zoned(zone.clone())).map_err(sdk);
            let (mut part_from, gap_to) = (at(gap_start)?, at(gap_end)?);
            while part_from.timestamp() < gap_to.timestamp() {
                if !wanted() {
                    break;
                }
                let part_to = part_from.checked_add(LONGEST_FETCH).map_err(sdk)?;
                let part_to = if part_to.timestamp() < gap_to.timestamp() { part_to } else { gap_to.clone() };
                let fetched = self.events_between(calendar_id, &part_from, &part_to).await?;
                store::keep_range(&mut tether, calendar_id, part_from.timestamp().as_second(), part_to.timestamp().as_second(), &fetched).await?;
                part_from = part_to;
            }
        }
        let mut events = Vec::new();
        for (id, raw) in store::events(&mut tether, calendar_id, start, end).await? {
            let raw = match raw {
                Some(raw) => raw,
                // A search asks Proton nothing: an event kept only by its times is left out of it until a view reads it.
                None if !fetch => continue,
                None => match self.stored_event(calendar_id, &id).await {
                    Ok(raw) => {
                        store::keep_event(&mut tether, calendar_id, &raw).await?;
                        raw
                    }
                    Err(error) => {
                        // Gone since the change that named it; the log will say so too.
                        tracing::warn!(event = %id, %error, "a changed calendar event could not be fetched");
                        store::forget_event(&mut tether, calendar_id, &id).await?;
                        continue;
                    }
                },
            };
            match serde_json::from_value::<CalendarEvent>(raw.clone()) {
                Ok(event) => events.push((event, raw)),
                Err(error) => tracing::warn!(event = %id, %error, "a kept calendar event could not be read"),
            }
        }
        Ok(events)
    }

    /// Every event Proton has touching the range, in pages, as Proton gives them.
    async fn events_between(&self, calendar_id: &str, from: &Zoned, to: &Zoned) -> Result<Vec<serde_json::Value>, MailError> {
        let path = format!("/calendar/v1/{calendar_id}/events");
        let start = from.timestamp().as_second().max(0).to_string();
        let end = to.timestamp().as_second().max(0).to_string();
        // As a zone Proton keeps: it refuses `Etc/UTC` and a few others (`cera_calendar::zones`).
        let zone = cera_calendar::zones::proton_zone(from.time_zone().iana_name().unwrap_or("UTC")).to_owned();
        // Proton lists one kind at a time; the four are asked at once, as the web calendar asks them
        // (`getPaginatedEvents.ts`), each kind's pages one after another. The same requests, in the time of one.
        let kinds = EVENT_KINDS.map(|kind| self.events_of_kind(&path, [start.as_str(), end.as_str(), zone.as_str()], kind));
        let mut events: Vec<serde_json::Value> = futures::future::try_join_all(kinds).await?.into_iter().flatten().collect();
        // An event can come under two kinds; keep each once.
        let mut seen = std::collections::HashSet::new();
        events.retain(|event| seen.insert(event["ID"].as_str().unwrap_or_default().to_owned()));
        Ok(events)
    }

    /// Every event of one kind Proton has touching a range (`[start, end, zone]` as the query writes them), page
    /// by page.
    async fn events_of_kind(&self, path: &str, [start, end, zone]: [&str; 3], kind: u8) -> Result<Vec<serde_json::Value>, MailError> {
        let kind = kind.to_string();
        let mut events = Vec::new();
        let mut page = 0u32;
        loop {
            let page_number = page.to_string();
            let query = [
                ("Start", start),
                ("End", end),
                ("Timezone", zone),
                ("Type", kind.as_str()),
                ("PageSize", PAGE_SIZE),
                ("Page", page_number.as_str()),
            ];
            let request = crate::api::get(path, &query).map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            let answer: EventsPage = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            events.extend(answer.events);
            if answer.more != 1 {
                return Ok(events);
            }
            page += 1;
        }
    }
}

/// What changed in one calendar since a point in its change log (`calendar/v1/{id}/modelevents`, as the web calendar
/// polls it), and the point to ask from next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarChanges {
    pub next: String,
    /// The events changed, by ID, with Proton's action (0 deleted, 1 created, 2 updated, 3 updated flags).
    pub events: Vec<(String, u64)>,
    /// More changes wait: ask again from `next` at once.
    pub more: bool,
    /// Proton cannot say what changed: fetch the calendar's ranges again.
    pub refresh: bool,
}

impl OpenAccount {
    /// The newest point in one calendar's change log, to poll from.
    pub async fn calendar_latest(&self, calendar_id: &str) -> Result<String, MailError> {
        // The log followed from now: as fresh as a poll.
        self.note_polled(calendar_id);
        let body = self.calendar_get(&format!("/calendar/v1/{calendar_id}/modelevents/latest")).await?;
        self.note_updated();
        body.get("CalendarModelEventID")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| MailError::Sdk("no CalendarModelEventID".into()))
    }

    /// Sends the calendar's changes made offline, then brings what the store keeps of `calendar_id` up to date
    /// from its change log, as the web calendar polls it, and says whether anything changed. Until a view has read the calendar there is nothing to keep current, and
    /// Proton is not asked.
    pub async fn poll_calendar(&self, calendar_id: &str) -> Result<bool, MailError> {
        // Changes made offline go first, so the log brings Proton's view of them.
        self.send_waiting(calendar_id).await?;
        let mut tether = self.context().user_stash().connection();
        let Some(mut since) = store::since(&mut tether, calendar_id).await? else { return Ok(false) };
        self.note_polled(calendar_id);
        let mut changed = false;
        loop {
            let body = match self.calendar_get(&format!("/calendar/v1/{calendar_id}/modelevents/{since}")).await {
                Ok(body) => body,
                Err(error) if gone(&error) => {
                    // Deleted at Proton, or the person left it: its store goes, and the windows list the calendars
                    // again. With no log kept, it is never asked again.
                    tracing::info!(calendar = calendar_id, "a calendar Proton no longer has is forgotten");
                    store::forget_calendar(&mut tether, calendar_id).await?;
                    self.forget_calendars().await;
                    self.calendars_changed();
                    return Err(error);
                }
                Err(error) => return Err(error),
            };
            // Kept under the calendar's lock, after a fetch on its way: a range asked for before a deletion or a
            // change and kept after it would bring the event back as it was, and the log, past it, never says so again.
            let lock = self.range_locks().of(calendar_id);
            let _keeping = lock.lock().await;
            let flag = |name: &str| body.get(name).and_then(serde_json::Value::as_u64).is_some_and(|value| value != 0);
            if flag("Refresh") {
                store::forget_calendar(&mut tether, calendar_id).await?;
                self.note_updated();
                return Ok(true);
            }
            // A key changed: the bootstrap is fetched again on the next look, as the web calendar refetches it.
            if body["CalendarKeys"].as_array().is_some_and(|keys| !keys.is_empty()) {
                store::forget_bootstrap(&mut tether, calendar_id).await?;
                changed = true;
            }
            // The calendar's own settings changed (its reminders, its default length), here or at Proton: kept as the
            // log gives them, as the web calendar takes them from its event loop.
            for settings in body["CalendarSettings"].as_array().into_iter().flatten() {
                let settings = &settings["CalendarSettings"];
                if settings.is_object() {
                    store::keep_calendar_settings(&mut tether, calendar_id, settings).await?;
                    self.calendar_list().details.lock().await.remove(calendar_id);
                }
            }
            for change in body["CalendarEvents"].as_array().into_iter().flatten() {
                let Some(id) = change["ID"].as_str() else { continue };
                match (change["Action"].as_u64(), change.get("Event")) {
                    // `EVENT_ACTIONS.DELETE`.
                    (Some(0), _) => {
                        store::forget_event(&mut tether, calendar_id, id).await?;
                        store::forget_pending(&mut tether, calendar_id, id).await?;
                    }
                    (Some(_), Some(event)) => store::keep_times(&mut tether, calendar_id, event).await?,
                    _ => continue,
                }
                changed = true;
            }
            for change in body["CalendarAlarms"].as_array().into_iter().flatten() {
                let Some(id) = change["ID"].as_str() else { continue };
                match (change["Action"].as_u64(), change.get("Alarm")) {
                    (Some(0), _) => store::forget_alarm(&mut tether, calendar_id, id).await?,
                    (Some(_), Some(alarm)) => store::keep_alarm(&mut tether, calendar_id, alarm).await?,
                    _ => continue,
                }
                changed = true;
            }
            if let Some(next) = body["CalendarModelEventID"].as_str() {
                next.clone_into(&mut since);
                store::keep_since(&mut tether, calendar_id, &since).await?;
            }
            if !flag("More") {
                self.note_updated();
                return Ok(changed);
            }
        }
    }

    /// One poll of a calendar's change log from `since`.
    pub async fn calendar_changes(&self, calendar_id: &str, since: &str) -> Result<CalendarChanges, MailError> {
        let body = self.calendar_get(&format!("/calendar/v1/{calendar_id}/modelevents/{since}")).await?;
        let flag = |name: &str| body.get(name).and_then(serde_json::Value::as_u64).is_some_and(|value| value != 0);
        let events = body
            .get("CalendarEvents")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|change| {
                let id = change.get("ID")?.as_str()?.to_owned();
                let action = change.get("Action")?.as_u64()?;
                Some((id, action))
            })
            .collect();
        Ok(CalendarChanges {
            next: body
                .get("CalendarModelEventID")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(since)
                .to_owned(),
            events,
            more: flag("More"),
            refresh: flag("Refresh"),
        })
    }

    /// The calendar's bootstrap, from the store, or from Proton (then kept) the first time and after its keys
    /// changed, as the web calendar keeps it (`calendarBootstrapThunk`, refetched on `CalendarKeys`). Read as Proton
    /// answers it, so what the SDK's bootstrap drops is kept with it in the same request: the calendar's own settings,
    /// whose reminders an event's card and pane say ("From the calendar") with no request of their own, and the
    /// passphrase's ID.
    pub(crate) async fn calendar_bootstrap(&self, calendar_id: &str) -> Result<CalendarBootstrap, MailError> {
        let mut tether = self.context().user_stash().connection();
        if let Some(kept) = store::bootstrap(&mut tether, calendar_id).await?
            && let Ok(bootstrap) = serde_json::from_value::<CalendarBootstrap>(kept)
        {
            return Ok(bootstrap);
        }
        let mut answer = self.calendar_get(&format!("/calendar/v1/{calendar_id}/bootstrap")).await?;
        if let Some(fields) = answer.as_object_mut() {
            fields.remove("Code");
        }
        let bootstrap = serde_json::from_value::<CalendarBootstrap>(answer.clone()).map_err(sdk)?;
        if let Some(id) = answer["Passphrase"]["ID"].as_str() {
            self.calendar_list().passphrase_ids.lock().expect("not poisoned").insert(calendar_id.to_owned(), id.to_owned());
        }
        store::keep_bootstrap(&mut tether, calendar_id, &answer).await?;
        Ok(bootstrap)
    }

    /// The calendar's bootstrap and its keys unlocked; a kept bootstrap whose keys no longer open is fetched again.
    async fn unlocked<P: PGPProviderSync>(&self, pgp: &P, calendar_id: &str) -> Result<(CalendarBootstrap, Arc<Keys<P>>), MailError> {
        let bootstrap = self.calendar_bootstrap(calendar_id).await?;
        let printed = bootstrap_print(&bootstrap)?;
        // Unlocked once per bootstrap: a new bootstrap (its keys changed) unlocks again.
        if let Some(keys) = self.calendar_unlocked().keys::<P>(calendar_id, printed) {
            return Ok((bootstrap, keys));
        }
        let (bootstrap, keys) = match Keys::unlock(self, pgp, &bootstrap).await {
            Ok(keys) => (bootstrap, keys),
            Err(_) => {
                store::forget_bootstrap(&mut self.context().user_stash().connection(), calendar_id).await?;
                let bootstrap = self.calendar_bootstrap(calendar_id).await?;
                let keys = Keys::unlock(self, pgp, &bootstrap).await?;
                (bootstrap, keys)
            }
        };
        let keys = Arc::new(keys);
        self.calendar_unlocked().keep_keys(calendar_id, bootstrap_print(&bootstrap)?, Arc::clone(&keys));
        Ok((bootstrap, keys))
    }

    /// The calendar's keys unlocked from the bootstrap the store keeps, and **no request**: `None` while the store has
    /// none (no window has read the calendar on this computer yet). Keys that no longer open are an error here; a
    /// window's read fetches the bootstrap again ([`Self::unlocked`]).
    async fn unlocked_kept<P: PGPProviderSync>(&self, pgp: &P, calendar_id: &str) -> Result<Option<(CalendarBootstrap, Arc<Keys<P>>)>, MailError> {
        let Some(kept) = store::bootstrap(&mut self.context().user_stash().connection(), calendar_id).await? else { return Ok(None) };
        let Ok(bootstrap) = serde_json::from_value::<CalendarBootstrap>(kept) else { return Ok(None) };
        let printed = bootstrap_print(&bootstrap)?;
        if let Some(keys) = self.calendar_unlocked().keys::<P>(calendar_id, printed) {
            return Ok(Some((bootstrap, keys)));
        }
        let keys = Arc::new(Keys::unlock(self, pgp, &bootstrap).await?);
        self.calendar_unlocked().keep_keys(calendar_id, printed, Arc::clone(&keys));
        Ok(Some((bootstrap, keys)))
    }

    pub(crate) async fn calendar_get(&self, path: &str) -> Result<serde_json::Value, MailError> {
        let request = crate::api::get(path, &[]).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?.into_body_json().map_err(sdk)
    }
}

/// A print of a calendar's bootstrap, by which its unlocked keys are known again.
fn bootstrap_print(bootstrap: &CalendarBootstrap) -> Result<u64, MailError> {
    Ok(print(&serde_json::to_string(bootstrap).map_err(sdk)?))
}

/// How far ahead the Invitations row looks for invitations waiting: half a year, read once into the store (three
/// of Proton's ranges per calendar) and followed from its change log after.
pub const INVITATIONS_AHEAD_DAYS: i64 = 183;

/// A calendar's settings at Proton (`account.proton.me/calendar/calendars/{id}`, the web's `getCalendarSubpagePath`),
/// where a calendar is deleted: Proton asks for the password to do it, and the password and every kind of second
/// factor stay with Proton, so Cera's "Delete Calendar…" opens this page (ROADMAP.md, "Calendar", 2026-12-26).
pub fn settings_page(calendar_id: &str) -> String {
    let mut page = url::Url::parse("https://account.proton.me/calendar/calendars").expect("a fixed address");
    if let Ok(mut path) = page.path_segments_mut() {
        path.push(calendar_id);
    }
    page.into()
}

/// Whether `occurrence` waits for the person's answer as of `now`: invited, not answered, not cancelled, not over.
pub fn waiting(occurrence: &EventOccurrence, now: &Zoned) -> bool {
    let unanswered = occurrence.invited.is_some_and(|invited| invited.answer.is_none());
    let over = match &occurrence.occurrence.when {
        cera_calendar::recurrence::When::AllDay { last, .. } => *last < now.date(),
        cera_calendar::recurrence::When::Timed { end, .. } => end.timestamp() <= now.timestamp(),
    };
    unanswered && !occurrence.cancelled && !over
}

/// Those invited in a few words, as an event's popover says them: "Anna Berg, Bo and 3 others".
pub fn invitees_summary(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, rest @ ..] if rest.len() == 1 => format!("{first}, {second} and 1 other"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} others", rest.len()),
    }
}

fn uid_of(event: &VEvent) -> Option<String> {
    event.uid.as_ref().map(|uid| uid.value.as_str().to_owned())
}

/// The keys one calendar's events are read with: the calendar's, unlocked by its member's address keys, and any
/// other address's keys an event was encrypted to.
struct Keys<P: PGPProviderSync> {
    member: UnlockedAddressKeys<P>,
    calendar: mail_crypto_calendar::UnlockedCalendarKey<P>,
    others: tokio::sync::Mutex<HashMap<String, std::sync::Arc<UnlockedAddressKeys<P>>>>,
}

impl<P: PGPProviderSync> Keys<P> {
    async fn unlock(account: &OpenAccount, pgp: &P, bootstrap: &CalendarBootstrap) -> Result<Self, MailError> {
        let member = address_keys(account, pgp, &bootstrap.member().address_id).await?;
        let calendar = LockedCalendarKey::from_bootstrap(bootstrap).map_err(sdk)?.import(pgp, &member).map_err(sdk)?;
        Ok(Self { member, calendar, others: tokio::sync::Mutex::new(HashMap::new()) })
    }

    async fn decrypt(
        &self,
        account: &OpenAccount,
        pgp: &P,
        bootstrap: &CalendarBootstrap,
        event: &CalendarEvent,
    ) -> Result<VEvent, MailError> {
        self.decrypt_parts(account, pgp, bootstrap, event).await.map(|(event, _)| event)
    }

    /// [`Self::decrypt`], with each part's iCalendar text: what the SDK's parser drops is read from it (the meeting
    /// link, `X-PM-CONFERENCE-URL`).
    async fn decrypt_parts(
        &self,
        account: &OpenAccount,
        pgp: &P,
        bootstrap: &CalendarBootstrap,
        event: &CalendarEvent,
    ) -> Result<(VEvent, Vec<String>), MailError> {
        let other = match &event.address_id {
            Some(id) if *id != bootstrap.member().address_id => {
                let mut others = self.others.lock().await;
                let keys = match others.get(&id.to_string()) {
                    Some(keys) => keys.clone(),
                    None => {
                        let keys = std::sync::Arc::new(address_keys(account, pgp, id).await?);
                        others.insert(id.to_string(), keys.clone());
                        keys
                    }
                };
                Some(keys)
            }
            _ => None,
        };
        let address_keys = other.as_deref().unwrap_or(&self.member);
        let decryptor = CalendarEventDecryptor::new(pgp, address_keys, &self.calendar, KeyPackets::from_event(event))
            .map_err(sdk)?;
        let mut merged: Option<VEvent> = None;
        let mut texts = Vec::new();
        for part in event.shared_events.iter().chain(&event.calendar_events).chain(&event.attendees_events) {
            let ics = if part.ty.is_encrypted() {
                // Signatures are not checked, as in the SDK: only the person's keys can encrypt to the calendar.
                decryptor.decrypt(pgp, EncryptedIcsRef::from_base64(&part.data), None).map_err(sdk)?.into_bytes()
            } else {
                part.data.as_bytes().to_vec()
            };
            let parsed = VCalendar::from_bytes(&ics).map_err(sdk)?;
            texts.push(String::from_utf8_lossy(&ics).into_owned());
            for vevent in parsed.cal.events {
                merged = Some(match merged {
                    None => vevent,
                    Some(into) => merge(into, vevent),
                });
            }
        }
        let merged = merged.ok_or_else(|| MailError::Sdk(format!("event {} has no VEVENT", event.id)))?;
        Ok((merged, texts))
    }
}

async fn address_keys<P: PGPProviderSync>(
    account: &OpenAccount,
    pgp: &P,
    id: &AddressId,
) -> Result<UnlockedAddressKeys<P>, MailError> {
    let context = account.context();
    let tether = context.user_stash().connection();
    context
        .crypto_key_service()
        .load_with_tether(context.user_context(), &tether)
        .address_keys(pgp, id)
        .await
        .map(AddressKeySelector::into_raw_keys)
        .map_err(sdk)
}

/// One event from its parts: Proton splits an event into a signed part (times, the rule), an encrypted one (the
/// title, the place) and the calendar's own; each part has some of the properties, so the first part that has one
/// gives it, and EXDATEs add up.
fn merge(mut into: VEvent, from: VEvent) -> VEvent {
    macro_rules! first {
        ($($field:ident),*) => { $( if into.$field.is_none() { into.$field = from.$field; } )* };
    }
    first!(uid, dtstamp, dtstart, dtend, created, status, priority, summary, location, description, organizer, rrule,
        duration, sequence, recurrence_id);
    into.exdates.extend(from.exdates);
    if into.attendees.is_empty() {
        into.attendees = from.attendees;
    }
    if into.alarms.is_empty() {
        into.alarms = from.alarms;
    }
    into
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    /// A calendar the member has disabled, or the owner has, is known as disabled (the web calendar's
    /// `getIsCalendarDisabled`); one with any other flags is not.
    #[test]
    fn a_disabled_calendar_is_known_by_its_members_flags() {
        let read = |flags: u32| {
            let raw: super::RawCalendar = serde_json::from_value(serde_json::json!({
                "ID": "c", "Type": 0, "Owner": { "Email": "a@example.org" },
                "Members": [{ "ID": "m", "Email": "a@example.org", "Name": "c", "Color": "#273EB2", "Flags": flags, "Permissions": 127 }]
            }))
            .expect("a calendar");
            super::calendar_of(raw).0.disabled
        };
        assert!(!read(1), "active");
        assert!(!read(1 | 4 | 8 | 16), "needing a reset or lost access is not disabled");
        assert!(read(1 | 32), "disabled by the person");
        assert!(read(1 | 64), "disabled by the owner");
    }

    /// An event decrypted is known again only as Proton gave it: changed, it is decrypted afresh. Past the limit the
    /// memory starts afresh.
    #[test]
    fn a_decrypted_event_is_kept_as_proton_gave_it() {
        let kept = super::Unlocked::default();
        let (raw, changed) = (super::print(r#"{"ID":"ev1","ModifyTime":1}"#), super::print(r#"{"ID":"ev1","ModifyTime":2}"#));
        assert_ne!(raw, changed);
        kept.keep_event("cal1", "ev1", raw, Arc::new((mail_ical::VEvent::default(), vec!["BEGIN:VEVENT".to_owned()])));
        assert!(kept.event("cal1", "ev1", raw).is_some(), "read again unchanged");
        assert!(kept.event("cal1", "ev1", changed).is_none(), "changed at Proton");
        assert!(kept.event("cal2", "ev1", raw).is_none(), "another calendar's");
        for n in 0..super::DECRYPTED_KEPT {
            kept.keep_event("cal1", &format!("other{n}"), raw, Arc::new((mail_ical::VEvent::default(), Vec::new())));
        }
        assert!(kept.event("cal1", "ev1", raw).is_none(), "started afresh past the limit");
        assert!(super::Unlocked::lock(&kept.events).len() <= super::DECRYPTED_KEPT);
    }

    #[test]
    fn a_calendars_settings_page_is_at_proton_with_the_id_as_one_segment() {
        assert_eq!(super::settings_page("abc-_=="), "https://account.proton.me/calendar/calendars/abc-_==");
        assert_eq!(super::settings_page("a/b c"), "https://account.proton.me/calendar/calendars/a%2Fb%20c", "never another path");
    }

    use super::*;

    #[test]
    fn invitees_are_summarised() {
        let names = |count: usize| (0..count).map(|at| format!("P{at}")).collect::<Vec<_>>();
        assert_eq!(invitees_summary(&names(1)), "P0");
        assert_eq!(invitees_summary(&names(2)), "P0 and P1");
        assert_eq!(invitees_summary(&names(3)), "P0, P1 and 1 other");
        assert_eq!(invitees_summary(&names(5)), "P0, P1 and 3 others");
    }

    #[test]
    fn an_events_parts_make_one_event() {
        let signed = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//t//EN\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20261225T200000Z\r\nDTSTART:20261225T203000Z\r\nDTEND:20261225T210000Z\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let encrypted = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//t//EN\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20261225T200000Z\r\nSUMMARY:Lab weekly\r\nLOCATION:The lab\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let parse = |ics: &str| VCalendar::from_bytes(ics.as_bytes()).unwrap().cal.events.remove(0);
        let event = merge(parse(signed), parse(encrypted));
        assert_eq!(event.summary.unwrap().value.as_str(), "Lab weekly");
        assert_eq!(event.location.unwrap().value.as_str(), "The lab");
        assert!(event.rrule.is_some());
        assert!(event.dtstart.is_some());
    }
}
