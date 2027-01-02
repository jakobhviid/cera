//! **The Calendar window's words and rows, for both platforms** (DESIGN.md, "The Calendar window"; docs/design/mac.md,
//! 3.3; 10D): what GNOME's window decided itself and the Mac's must say the same, moved here so both read one copy.
//! The words a screen reader says for an event, a day's head and a count; the marks a calendar carries in the
//! sidebar and its menu; how long the window waits for a burst of the store's rings; and, for the Mac's window, the
//! sidebar's and a period's rows (`cera_wire::calendar`), laid out by `cera_calendar::view` as GNOME's grid lays it
//! out. GNOME draws its widgets from the same words.

use std::time::Duration;

use cera_calendar::layout::Minutes;
use cera_calendar::recurrence::When;
use cera_calendar::view::{self, DateNames, Period, Strip, View};
use cera_wire::calendar::{CalendarAct, CalendarRow, DayCell, PeriodRow};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::calendar::found::{title_words, when_text};
use crate::calendar::{CalendarInfo, CalendarKind, EventOccurrence};
use crate::calendar_sidebar::{Mark, day_name as mini_day_name, kind_title, marks};
use crate::invitations::Answer;

/// How long the store's rings must be quiet before a window reads its period again, and how long after a burst's
/// first ring it reads at the latest: a change rings two or three times (written before Proton answers, then with its
/// answer), and is read once (DESIGN.md, "One read per change").
pub const RING_QUIET: Duration = Duration::from_millis(400);
pub const RING_LONGEST: Duration = Duration::from_millis(1500);

/// The wait before the next read after a burst that began `since_first` ago: [`RING_QUIET`], never past
/// [`RING_LONGEST`] from the burst's first ring.
#[must_use]
pub fn ring_wait(since_first: Duration) -> Duration {
    RING_QUIET.min(RING_LONGEST.saturating_sub(since_first))
}

// ---- an event's words ----

/// An invitation still waiting for the person's answer: a cancelled one waits for none (it says it is cancelled).
#[must_use]
pub fn unanswered(occurrence: &EventOccurrence) -> bool {
    !occurrence.cancelled && occurrence.invited.is_some_and(|invited| invited.answer.is_none())
}

/// Answered Maybe by the person, not cancelled: its tile marked "?" and filled at half strength
/// (`cera_calendar::invitee::MAYBE_MARK`), so the mark is never colour alone.
#[must_use]
pub fn maybe(occurrence: &EventOccurrence) -> bool {
    !occurrence.cancelled && occurrence.invited.is_some_and(|invited| invited.answer == Some(Answer::Maybe))
}

/// Declined by the person: hidden unless Show Declined Events is on (DESIGN.md, "Grid").
#[must_use]
pub fn declined(occurrence: &EventOccurrence) -> bool {
    occurrence.invited.is_some_and(|invited| invited.answer == Some(Answer::No))
}

/// The words a screen reader adds for an event's mark (a refusal before a wait, as the refusal is what to look at; a
/// change on its way said last).
#[must_use]
pub fn mark_words(occurrence: &EventOccurrence) -> Option<&'static str> {
    if occurrence.refused.is_some() {
        Some("a change made offline was refused by Proton")
    } else if occurrence.waiting {
        Some("waiting to be sent")
    } else if occurrence.sending {
        Some("not yet at Proton")
    } else {
        None
    }
}

/// The words for an event booked through the person's booking page.
pub const BOOKED_WORDS: &str = "booked through your booking page";

/// What a screen reader says for an event, and its tooltip: "Lunch, 12:30 to 13:30, Work, invitation not answered".
#[must_use]
pub fn event_spoken(occurrence: &EventOccurrence, calendar: &str, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> String {
    let mut parts = vec![title_words(&occurrence.summary), when_text(&occurrence.occurrence.when, zone, clock, names), calendar.to_owned()];
    if unanswered(occurrence) {
        parts.push("invitation not answered".to_owned());
    }
    if declined(occurrence) {
        parts.push("declined".to_owned());
    }
    if maybe(occurrence) {
        parts.push(cera_calendar::invitee::MAYBE_SAID.to_owned());
    }
    if let Some(mark) = mark_words(occurrence) {
        parts.push(mark.to_owned());
    }
    if occurrence.booked.is_some() {
        parts.push(BOOKED_WORDS.to_owned());
    }
    if occurrence.cancelled {
        parts.push("cancelled".to_owned());
    }
    parts.join(", ")
}

/// What a screen reader says for a day's head or Month's number: its whole name, and "today" on today.
#[must_use]
pub fn day_spoken(date: Date, today: Date, names: &DateNames) -> String {
    let name = names.day_in_full(date, false);
    if date == today { format!("{name}, today") } else { name }
}

/// A day's head's tooltip and what choosing it does: "Show Monday 28 December".
#[must_use]
pub fn show_day_words(date: Date, names: &DateNames) -> String {
    format!("Show {}", names.day_in_full(date, false))
}

/// What a screen reader says for a count of events that do not fit, drawn "+3" or "3 more".
#[must_use]
pub fn more_spoken(date: Date, count: usize, names: &DateNames) -> String {
    let events = if count == 1 { "event" } else { "events" };
    format!("{count} more {events} on {}", names.day_in_full(date, false))
}

/// A zone's city as the grid's head names it: "America/New_York" as "New York".
#[must_use]
pub fn city_of(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

// ---- the sidebar ----

/// A calendar's mark beside its name, and its words: a shared one's owner, a subscribed one read-only.
#[must_use]
pub fn calendar_mark(calendar: &CalendarInfo) -> Option<(&'static str, String)> {
    match calendar.kind {
        CalendarKind::Shared => Some(("shared", format!("Shared by {}", calendar.owner))),
        CalendarKind::Subscribed => Some(("subscribed", "Subscribed, read-only".to_owned())),
        CalendarKind::Mine | CalendarKind::Holidays => None,
    }
}

/// What a screen reader says for a calendar's row in its kind's group: "Work, My Calendars", "Team, Shared with Me,
/// Shared by anna@example.com".
#[must_use]
pub fn calendar_spoken(calendar: &CalendarInfo) -> String {
    let group = kind_title(calendar.kind);
    match calendar_mark(calendar) {
        Some((_, words)) => format!("{}, {group}, {words}", calendar.name),
        None => format!("{}, {group}", calendar.name),
    }
}

/// One entry of a calendar's menu: its words and the act's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub title: &'static str,
    pub act: &'static str,
    /// It opens Proton's page in the browser (password-scoped): the external-link mark.
    pub outside: bool,
}

const fn entry(title: &'static str, act: &'static str) -> MenuEntry {
    MenuEntry { title, act, outside: false }
}

/// A calendar's menu (DESIGN.md, "The Calendar window", Sidebar), in sections: Show Only This Calendar; Calendar
/// Settings…, Share… for one of the person's own, Import… for one they may write to, Export… for one of their own or
/// shared with them; Delete Calendar…, which opens Proton's page (deleting asks for the password, which stays with
/// Proton).
#[must_use]
pub fn calendar_menu(calendar: &CalendarInfo) -> Vec<Vec<MenuEntry>> {
    let mut settings = vec![entry("Calendar Settings…", "calendar-settings")];
    if calendar.kind == CalendarKind::Mine {
        settings.push(entry("Share…", "calendar-share"));
    }
    if calendar.writable {
        settings.push(entry("Import…", "calendar-import"));
    }
    if matches!(calendar.kind, CalendarKind::Mine | CalendarKind::Shared) {
        settings.push(entry("Export…", "calendar-export"));
    }
    vec![vec![entry("Show Only This Calendar", "calendar-only")], settings, vec![MenuEntry { title: "Delete Calendar…", act: "calendar-delete", outside: true }]]
}

/// The acts of a calendar's menu the Mac's window does now (Share… waits for its sheet).
pub const MAC_CALENDAR_ACTS: &[&str] = &["calendar-only", "calendar-settings", "calendar-share", "calendar-import", "calendar-export", "calendar-delete"];

/// An account's calendars as the window lists them.
#[derive(Clone, Debug)]
pub struct Listed {
    pub user_id: String,
    pub label: String,
    /// The calendars, or why they could not be read.
    pub calendars: Result<Vec<CalendarInfo>, String>,
}

/// The sidebar's rows: each account under its heading, one or several, one level of headers as Apple's Calendar has
/// (its iCloud), the calendars in their kinds' order with each kind told by its mark; each calendar with its check as
/// `shows` says; an account whose calendars could not be read a note in words.
pub fn sidebar_rows(accounts: &[Listed], shows: &dyn Fn(&str, &CalendarInfo) -> bool) -> Vec<CalendarRow> {
    let mut rows = Vec::new();
    for listed in accounts {
        let user = &listed.user_id;
        rows.push(CalendarRow {
            key: format!("account:{user}"),
            kind: "account".into(),
            name: listed.label.clone(),
            account: Some(user.clone()),
            spoken: listed.label.clone(),
            ..CalendarRow::default()
        });
        let calendars = match &listed.calendars {
            Ok(calendars) => calendars,
            Err(why) => {
                let words = format!("The calendars of {} could not be read: {why}", listed.label);
                rows.push(CalendarRow { key: format!("note:{user}"), kind: "note".into(), name: words.clone(), account: Some(user.clone()), spoken: words, ..CalendarRow::default() });
                continue;
            }
        };
        // One level of group headers, as Apple's Calendar's sidebar (D-0081, D-0144): the account's, even alone (as
        // Apple's iCloud), each calendar's kind told by its mark at the row's end and by the kinds' order, never by a
        // heading of its own (GNOME's sidebar heads kinds itself, `calendar_sidebar::kind_headings`).
        for kind in [CalendarKind::Mine, CalendarKind::Shared, CalendarKind::Subscribed, CalendarKind::Holidays] {
            let of_kind: Vec<&CalendarInfo> = calendars.iter().filter(|calendar| calendar.kind == kind).collect();
            if of_kind.is_empty() {
                continue;
            }
            for calendar in of_kind {
                let shown = shows(user, calendar);
                let state = if shown { "shown" } else { "hidden" };
                let spoken = calendar_spoken(calendar);
                let spoken = match spoken.split_once(", ") {
                    Some((name, rest)) => format!("{name}, {state}, {rest}"),
                    None => format!("{spoken}, {state}"),
                };
                rows.push(CalendarRow {
                    key: format!("calendar:{user}/{}", calendar.id),
                    kind: "calendar".into(),
                    name: calendar.name.clone(),
                    account: Some(user.clone()),
                    calendar: Some(format!("{user}/{}", calendar.id)),
                    colour: Some(calendar.color.clone()),
                    mark: calendar_mark(calendar).map(|(mark, _)| mark.to_owned()),
                    shown,
                    spoken,
                    count: 0,
                    menu: calendar_menu(calendar)
                        .into_iter()
                        .enumerate()
                        .flat_map(|(at, section)| {
                            let separator = (at > 0).then(|| CalendarAct { title: String::new(), act: "separator".into(), served: true });
                            separator.into_iter().chain(section.into_iter().map(|entry| CalendarAct {
                                title: entry.title.into(),
                                act: entry.act.into(),
                                served: MAC_CALENDAR_ACTS.contains(&entry.act),
                            }))
                        })
                        .collect(),
                });
            }
        }
    }
    rows
}

/// The key the sidebar's Scheduled Reminders is named by in `calendar-show` and `calendar-hide`.
pub const REMINDERS_ROW: &str = "reminders";

/// The sidebar's group for this computer (D-0082): its heading ("On My Mac"), Scheduled Reminders with its check, and,
/// where the system refuses them, a note saying why.
#[must_use]
pub fn reminder_rows(row: &crate::reminders::Row) -> Vec<CalendarRow> {
    let state = if row.on { "shown" } else { "hidden" };
    let mut rows = vec![
        CalendarRow { key: "heading:this-computer".into(), kind: "heading".into(), name: row.heading.into(), spoken: row.heading.into(), ..CalendarRow::default() },
        CalendarRow {
            key: format!("calendar:{REMINDERS_ROW}"),
            kind: "reminders".into(),
            name: row.name.into(),
            calendar: Some(REMINDERS_ROW.into()),
            colour: Some(crate::reminders::DEFAULT_COLOUR.into()),
            shown: row.on,
            spoken: format!("{}, {state}", row.name),
            ..CalendarRow::default()
        },
    ];
    if let Some(said) = &row.said {
        rows.push(CalendarRow { key: format!("note:{REMINDERS_ROW}"), kind: "note".into(), name: said.clone(), spoken: said.clone(), ..CalendarRow::default() });
    }
    rows
}

// ---- a period ----

/// One occurrence shown, with its calendar.
#[derive(Clone, Debug)]
pub struct Item {
    pub user_id: String,
    pub calendar: CalendarInfo,
    /// Its account's label, with two accounts or more.
    pub whose: Option<String>,
    pub occurrence: EventOccurrence,
}

impl Item {
    /// This occurrence's key, as GNOME's window keys it: its account, calendar, event and the minute it starts.
    #[must_use]
    pub fn key(&self, zone: &TimeZone) -> String {
        let laid = view::event_of(&self.occurrence.occurrence.when, zone);
        format!("{}/{}/{}/{}", self.user_id, self.occurrence.calendar_id, self.occurrence.event_id, laid.start)
    }
}

/// The events of `items` Up Next may list, as its list reads them: not cancelled, not declined. Their keys are the
/// items' (`Item::key`).
#[must_use]
pub fn up_next_candidates(items: &[Item], zone: &TimeZone) -> Vec<crate::calendar_up_next::Candidate> {
    items
        .iter()
        .filter(|item| !item.occurrence.cancelled && !declined(&item.occurrence))
        .filter_map(|item| {
            let occurrence = &item.occurrence;
            let (start, end, all_day) = match &occurrence.occurrence.when {
                When::Timed { start, end } => (start.clone(), end.clone(), false),
                When::AllDay { first, last } => (first.to_zoned(zone.clone()).ok()?, last.tomorrow().ok()?.to_zoned(zone.clone()).ok()?, true),
            };
            Some(crate::calendar_up_next::Candidate {
                key: item.key(zone),
                title: title_words(&occurrence.summary),
                start,
                end,
                all_day,
                link: occurrence.link.clone(),
                place: occurrence.location.as_ref().map(|place| place.trim().to_owned()).filter(|place| !place.is_empty()),
                colour: Some(item.calendar.color.clone()).filter(|colour| !colour.is_empty()),
            })
        })
        .collect()
}

/// What a period's rows are made from beside its events.
pub struct Look<'a> {
    /// The days laid out: the period shown, and on the Mac's Week the lead days on each side of it too.
    pub period: Period,
    /// The days the window shows, whose title, steps and marks the head and the mini month say: `period` where no lead
    /// days are laid out.
    pub shown: Period,
    /// The Mac's Week was scrolled sideways: it starts on the day asked, whatever the week start, and its steps go seven
    /// days from it (D-0081).
    pub sideways: bool,
    /// The sidebar's mini month (`view::mini_month`).
    pub mini: Period,
    pub today: Date,
    /// The minute it is, as the layout counts minutes (`view::minutes_of`).
    pub now: Minutes,
    pub zone: &'a TimeZone,
    pub clock: &'a dyn Fn(Time) -> String,
    pub names: &'a DateNames,
    pub week_numbers: bool,
    /// The secondary time zone's name and zone, where an open account shows one.
    pub secondary: Option<(String, TimeZone)>,
    /// The time grid's shortest tile, in minutes (`calendar_zoom::least_minutes`).
    pub least: Minutes,
    /// The height of an hour of the time grid as the app draws it, and of a line of a tile's title and of its time
    /// (`calendar_zoom::tile_lines`): each tile's height and lines are the core's.
    pub hour: f64,
    pub font: (f64, f64),
    /// The room Month's weeks have for bars and dot rows, in the app's unit (`view::lay_out_month`).
    pub month: view::MonthSizes,
    /// The banner's words, Proton out of reach.
    pub held: Option<String>,
    /// How many calendars are hidden (Show All Calendars).
    pub hidden: usize,
    /// Nothing of the period read yet.
    pub loading: bool,
    /// The hours the person keeps (Day Starts, Day Ends), the rest tinted.
    pub day_hours: (u8, u8),
    /// How many hours of the day the time grid shows in its height (`calendar_zoom`, Preferences' calendar hours).
    pub hours: i32,
    /// The person chose Vivid for calendars' colours (Preferences, Appearance: Colours).
    pub vivid: bool,
    /// Up Next's events, today's, and the moment they are said at, while Show Up Next is on (D-0072); none while off.
    pub up_next: Option<(Vec<crate::calendar_up_next::Candidate>, jiff::Zoned)>,
    /// This computer's reminders among the days laid out, while the person has them on and the system allows them
    /// (D-0082, `crate::reminders`); none otherwise.
    pub reminders: Option<Reminding>,
}

/// The reminders a period shows (`crate::reminders::Reminders::read`) and the moment they are drawn at, which says
/// which are overdue.
#[derive(Clone, Debug)]
pub struct Reminding {
    pub shown: Vec<crate::reminders::Shown>,
    pub now: jiff::Zoned,
}

/// A reminder's row in a period (D-0082): `kind` `reminder`, in the areas an event's is (`grid`, `all-day`, `month`,
/// `dot`), keyed `r:<area>:<place>:<id>` as an event's is `e:…`, so a drag and a click name it as they name an event;
/// `title` the pill's (its priority's marks before it), `detail` and `start_words` its time ("14.00", none for a day's),
/// `colour` its list's, `states` `done`, `overdue`, `repeats` and `read-only`, `labels` the ring's words
/// (what choosing it does), `lines` its card's lines (when, its list, its notes).
fn reminder_row(shown: &crate::reminders::Shown, look: &Look<'_>, key: String, area: &str, now: &jiff::Zoned) -> PeriodRow {
    use cera_calendar::reminders as rules;
    let reminder = &shown.reminder;
    let due = reminder.due.as_ref();
    let twenty_four = twenty_four_hours(look.clock);
    let time = due.and_then(|due| rules::time_words(due, look.zone, look.clock)).map(|words| padded(words, twenty_four));
    let mut lines: Vec<String> = due.map(|due| rules::due_words(due, look.zone, look.clock)).into_iter().collect();
    if !shown.list.is_empty() {
        lines.push(shown.list.clone());
    }
    if !reminder.notes.trim().is_empty() {
        lines.push(reminder.notes.trim().to_owned());
    }
    PeriodRow {
        key,
        kind: "reminder".into(),
        title: rules::pill_title(reminder),
        detail: time.clone(),
        start_words: time,
        spoken: rules::spoken(reminder, &shown.list, now, look.clock),
        date: due.map(|due| iso(due.date(look.zone))),
        colour: Some(shown.colour.clone()),
        states: rules::states(reminder, shown.writable, now),
        area: area.into(),
        labels: vec![rules::ring_words(reminder.done).to_owned()],
        lines,
        soft: soft_tints(&shown.colour),
        ..PeriodRow::default()
    }
}

/// The reminder's ID a period row's key names (`r:grid:<day>:<id>`, `r:all-day:<day>:<id>`,
/// `r:month:<week>:<day>:<id>`, `r:dot:<week>:<day>:<id>`); none for any other row.
#[must_use]
pub fn reminder_id(row: &str) -> Option<&str> {
    let rest = row.strip_prefix("r:")?;
    let skip = if rest.starts_with("month:") || rest.starts_with("dot:") { 3 } else { 2 };
    rest.splitn(skip + 1, ':').nth(skip)
}

/// What the layout's `index` is among the events laid out: one of `items`, or after them one of the reminders.
fn thing_row(look: &Look<'_>, items: &[Item], index: usize, area: &str, place: &str, past: bool) -> PeriodRow {
    match items.get(index) {
        Some(item) => event_row(item, look, format!("e:{area}:{place}:{}", item.key(look.zone)), area, past),
        None => {
            let reminding = look.reminders.as_ref().expect("a reminder's index where reminders are laid out");
            let shown = &reminding.shown[index - items.len()];
            reminder_row(shown, look, format!("r:{area}:{place}:{}", shown.reminder.id), area, &reminding.now)
        }
    }
}

fn iso(date: Date) -> String {
    date.strftime("%Y-%m-%d").to_string()
}

/// Minutes into a day, as the layout gives them.
fn minutes(minute: Minutes) -> i32 {
    i32::try_from(minute).unwrap_or(0)
}

fn fraction(part: f64) -> u32 {
    (part.clamp(0.0, 1.0) * 10_000.0).round() as u32
}

/// An event's states, as the grid marks it.
fn states_of(item: &Item, past: bool) -> Vec<String> {
    let occurrence = &item.occurrence;
    let mut states = Vec::new();
    let mut on = |on: bool, name: &str| {
        if on {
            states.push(name.to_owned());
        }
    };
    on(past, "past");
    on(unanswered(occurrence), "invitation");
    on(declined(occurrence), "declined");
    on(maybe(occurrence), "maybe");
    on(occurrence.cancelled, "cancelled");
    on(occurrence.sending, "sending");
    on(occurrence.waiting, "waiting");
    on(occurrence.refused.is_some(), "refused");
    on(occurrence.booked.is_some(), "booked");
    on(!item.calendar.writable, "read-only");
    // The tile's glyphs on the Mac (D-0081): a repeating event's, one with people's, and its calendar's kind.
    on(occurrence.recurring, "repeats");
    on(!occurrence.attendees.is_empty(), "invitees");
    on(item.calendar.kind == CalendarKind::Shared, "calendar-shared");
    on(item.calendar.kind == CalendarKind::Subscribed, "calendar-subscribed");
    on(item.calendar.kind == CalendarKind::Holidays, "calendar-holidays");
    states
}

/// An event row's lines: when, the place, the calendar with its account, the notes, and the mark's words (the card
/// and the inspector are `calendar_pane::pane`'s).
fn card_lines(item: &Item, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> Vec<String> {
    let occurrence = &item.occurrence;
    let mut lines = vec![crate::calendar::found::when_words(&occurrence.occurrence.when, zone, clock, names)];
    if let Some(place) = occurrence.location.as_deref().map(str::trim).filter(|place| !place.is_empty()) {
        lines.push(place.to_owned());
    }
    lines.push(crate::calendar::found::calendar_words(&item.calendar.name, item.whose.as_deref()));
    if unanswered(occurrence) {
        lines.push("Invitation, not answered".to_owned());
    }
    if let Some(why) = &occurrence.refused {
        lines.push(crate::calendar_pane::refused_line(why));
    } else if occurrence.waiting {
        lines.push("Waiting to be sent".to_owned());
    } else if occurrence.sending {
        lines.push("Not yet at Proton: shown as it will be once Proton has it".to_owned());
    }
    if let Some(notes) = occurrence.description.as_deref().map(str::trim).filter(|notes| !notes.is_empty()) {
        lines.push(notes.to_owned());
    }
    lines
}

/// An event's row, its place set by the caller.
fn event_row(item: &Item, look: &Look<'_>, key: String, area: &str, past: bool) -> PeriodRow {
    let occurrence = &item.occurrence;
    let start_words = match &occurrence.occurrence.when {
        When::Timed { start, .. } => Some((look.clock)(start.with_time_zone(look.zone.clone()).time())),
        When::AllDay { .. } => None,
    };
    // A Maybe is marked by more than its colour: "?" before its time (before the title, where it has no time).
    let maybe = maybe(occurrence);
    let marked = |words: String| if maybe { cera_calendar::invitee::maybe_time(&words) } else { words };
    let (start_words, detail) = (start_words.map(marked), marked(tile_time(&occurrence.occurrence.when, look)));
    let title = title_words(&occurrence.summary);
    let title = if start_words.is_none() { marked(title) } else { title };
    PeriodRow {
        key,
        kind: "event".into(),
        title,
        detail: Some(detail),
        spoken: event_spoken(occurrence, &item.calendar.name, look.zone, look.clock, look.names),
        date: Some(iso(crate::calendar::found::first_day(&occurrence.occurrence.when, look.zone))),
        colour: Some(item.calendar.color.clone()),
        states: states_of(item, past),
        area: area.into(),
        start_words,
        lines: card_lines(item, look.zone, look.clock, look.names),
        soft: {
            let mut soft = soft_tints(&item.calendar.color);
            if maybe {
                // A Maybe is filled at half the tint (`invitee::MAYBE_FILL`).
                for tint in &mut soft {
                    tint.fill = (f64::from(tint.fill) * cera_calendar::invitee::MAYBE_FILL).round() as u32;
                    tint.hover = (f64::from(tint.hover) * cera_calendar::invitee::MAYBE_FILL).round() as u32;
                }
            }
            soft
        },
        vivid: if look.vivid && !past && !maybe && !unanswered(occurrence) && !declined(occurrence) { vivid_fills(&item.calendar.color) } else { Vec::new() },
        place: occurrence.location.as_deref().map(str::trim).filter(|place| !place.is_empty()).map(str::to_owned),
        ..PeriodRow::default()
    }
}

/// A tile's time as Apple's Calendar writes it (D-0081): its start and end with an en dash and no spaces,
/// "09.30–11.25", each as the hours' labels write a time ([`padded`]); an event over several days, or all day,
/// as the words say it elsewhere ([`when_text`]).
fn tile_time(when: &When, look: &Look<'_>) -> String {
    if let When::Timed { start, end } = when {
        let (start, end) = (start.with_time_zone(look.zone.clone()), end.with_time_zone(look.zone.clone()));
        if start.date() == end.date() || (end.time() == Time::midnight() && end.date() == start.date().tomorrow().unwrap_or(end.date())) {
            let twenty_four = twenty_four_hours(look.clock);
            return format!("{}\u{2013}{}", padded((look.clock)(start.time()), twenty_four), padded((look.clock)(end.time()), twenty_four));
        }
    }
    when_text(when, look.zone, look.clock, look.names)
}

/// Whether the person's clock is a 24-hour one: 13:00 written with "13".
fn twenty_four_hours(clock: &dyn Fn(Time) -> String) -> bool {
    clock(Time::constant(13, 0, 0, 0)).starts_with("13")
}

/// A time of the person's clock with a leading zero where a 24-hour clock writes a one-digit hour ("6.00" as "06.00"),
/// as Apple's Calendar writes its hours (D-0081); a 12-hour clock's as it is ("6 AM").
#[must_use]
pub fn padded(words: String, twenty_four: bool) -> String {
    let mut chars = words.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if twenty_four && first.is_ascii_digit() && !second.is_ascii_digit() => format!("0{words}"),
        _ => words,
    }
}

/// How Vivid fills `colour` in the light style and then the dark (`colours::Fill::styled`), for the wire.
#[must_use]
pub fn vivid_fills(colour: &str) -> Vec<cera_wire::calendar::VividFill> {
    let hex = |rgb: [u8; 3]| format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    [false, true]
        .into_iter()
        .map(|dark| {
            let fill = crate::colours::Fill::styled(colour, dark);
            let text = match fill.text {
                crate::colours::Text::White => "white",
                crate::colours::Text::Black => "black",
            };
            cera_wire::calendar::VividFill { fill: hex(fill.fill), hover: hex(fill.hover), edge: hex(fill.edge), text: text.to_owned() }
        })
        .collect()
}

/// The occurrence's key (`Item::key`) a period row's key names: `e:grid:<day>:<key>`, `e:all-day:<day>:<key>`,
/// `e:month:<week>:<day>:<key>` and `e:dot:<week>:<day>:<key>`; a key that is no row's is taken as it is.
pub fn item_key(row: &str) -> &str {
    let Some(rest) = row.strip_prefix("e:") else { return row };
    let skip = if rest.starts_with("month:") || rest.starts_with("dot:") { 3 } else { 2 };
    rest.splitn(skip + 1, ':').nth(skip).unwrap_or(row)
}

/// How the Mac draws an event in `colour`, the light style's and then the dark's (`colours::AppleTile`), for the wire.
#[must_use]
pub fn soft_tints(colour: &str) -> Vec<cera_wire::calendar::Tint> {
    let thousandths = |part: f64| (part * 1000.0).round() as u32;
    let hex = crate::colours::hex;
    [false, true]
        .into_iter()
        .map(|dark| {
            // The Mac's tile as Apple's Calendar draws it (D-0144); GNOME draws `colours::Soft` itself.
            let tile = crate::colours::AppleTile::of(colour, dark);
            let soft = tile.soft;
            cera_wire::calendar::Tint {
                edge: hex(soft.edge),
                fill: thousandths(soft.fill),
                hover: thousandths(soft.hover),
                past_fill: thousandths(soft.past_fill),
                past_hover: thousandths(soft.past_hover),
                ink: hex(tile.ink),
                ground: if dark { hex(tile.ground) } else { String::new() },
                selected: hex(tile.selected.fill),
                selected_ink: hex(tile.selected.text.rgb()),
            }
        })
        .collect()
}

/// The event popover's time box, opened: the start's and the end's labels, as Calendar.app's.
pub const STARTS: &str = "Starts";
pub const ENDS: &str = "Ends";

/// The words of the window's own controls, in this order: the four views' names (the toolbar's Day | Week | Month |
/// Year), the steps' ("Previous Week", "Next Week", "Today"), Search Events' field, the mini month's arrows, the foot
/// line's Undo and Try Again, the series question's Cancel, the toolbar's New Event, the labels of the event popover's
/// time box, opened, the all-day row's label, and the toolbar's Calendars.
#[must_use]
pub fn control_words(view: View) -> Vec<String> {
    let word = crate::calendar_commands::period_word(view);
    let mut words: Vec<String> = [View::Day, View::Week, View::Month, View::Year].iter().map(|view| crate::calendar_commands::period_word(*view).to_owned()).collect();
    words.extend([format!("Previous {word}"), format!("Next {word}"), "Today".to_owned(), SEARCH_PLACEHOLDER.to_owned()]);
    words.extend(["Previous Month".to_owned(), "Next Month".to_owned()]);
    words.extend(["Undo".to_owned(), crate::calendar_edits::TRY_AGAIN.to_owned(), "Cancel".to_owned(), cera_calendar::quick::UNTITLED.to_owned()]);
    // The labels of the event popover's time box, opened (Calendar.app's "Starts", "Ends").
    words.extend([STARTS.to_owned(), ENDS.to_owned()]);
    // The label of the all-day row in the hours' gutter, as Apple's Calendar has it (D-0081).
    words.push(ALL_DAY.to_owned());
    // The toolbar's button that shows the calendars in the sidebar, beside Invitations (D-0081).
    words.push(CALENDARS.to_owned());
    // The new event's card's Event | Reminder switch and the + button's New Reminder (D-0082).
    {
        use cera_calendar::reminders::words;
        words.extend([words::EVENT.to_owned(), words::REMINDER.to_owned(), words::NEW_REMINDER.to_owned()]);
    }
    words
}

/// The all-day row's label in the hours' gutter (the Mac's, D-0081).
pub const ALL_DAY: &str = "all-day";
/// The toolbar's button that shows the calendars in the sidebar (the Mac's, D-0081).
pub const CALENDARS: &str = "Calendars";

/// The head: the period's title in steps, its long title, its title in strong and regular parts, the week's number for
/// the corner above the hours ("W53", the first day's, as Apple's Calendar shows it), and the window's states.
fn head_row(look: &Look<'_>) -> PeriodRow {
    let shown = &look.shown;
    let mut states = Vec::new();
    if shown.contains(look.today) {
        states.push("today-shown".to_owned());
    }
    if look.hidden > 0 {
        states.push("hidden".to_owned());
    }
    if look.loading {
        states.push("loading".to_owned());
    }
    if look.week_numbers {
        states.push("week-numbers".to_owned());
    }
    if look.sideways {
        states.push("sideways".to_owned());
    }
    let title = shown.title(look.week_numbers, look.names);
    // Sideways, the steps go seven days from the first day shown; Today to today's week from the week start.
    let steps = if look.sideways {
        let by = |days: i64| shown.first.checked_add(jiff::ToSpan::days(days)).unwrap_or(shown.first);
        vec![iso(by(-7)), iso(by(7)), iso(look.today)]
    } else {
        vec![iso(shown.step(false)), iso(shown.step(true)), iso(look.today)]
    };
    let corner = (look.week_numbers && matches!(shown.view, View::Day | View::Week)).then(|| format!("W{}", cera_calendar::editing::week_number(shown.first, 1)));
    PeriodRow {
        key: "head".into(),
        kind: "head".into(),
        steps: shown.title_steps(look.today, look.week_numbers, look.names),
        spoken: title.clone(),
        title,
        detail: corner,
        date: Some(iso(shown.anchor)),
        states,
        day: u32::try_from(shown.days).unwrap_or(0),
        row: u32::try_from(view::day_number(shown.first) - view::day_number(look.period.first)).unwrap_or(0),
        start: i32::from(look.day_hours.0) * 60,
        end: i32::from(look.day_hours.1) * 60,
        count: u32::try_from(crate::calendar_zoom::snap(look.hours)).unwrap_or(12),
        labels: steps,
        lines: menu_words(look),
        parts: title_parts(shown, look.names),
        ..PeriodRow::default()
    }
}

/// The Mac's period title as Apple's Calendar writes it (D-0081), in parts strong and regular in turn: the month bold
/// and the year regular, "January" " 2027", a week's the month of the day it holds (the day moved to, or the first day
/// shown once scrolled sideways) even where its days cross into another month, as Apple's titles the week of 28
/// December "January 2027" on New Year's Day; a day "1 January" " 2027"; a year "2027".
#[must_use]
pub fn title_parts(shown: &Period, names: &DateNames) -> Vec<String> {
    let month = |date: Date| names.months[usize::from(date.month().unsigned_abs()) - 1].clone();
    match shown.view {
        View::Day => vec![format!("{} {}", shown.anchor.day(), month(shown.anchor)), format!(" {}", shown.anchor.year())],
        View::Week | View::Agenda | View::Month => vec![month(shown.anchor), format!(" {}", shown.anchor.year())],
        View::Year => vec![shown.anchor.year().to_string()],
    }
}

/// The View menu's items titled by the window's state, as the table words them (`MENU_COMMANDS`): the three zoom items
/// for the hours shown ("Zoom In to 10 Hours", "Zoom Out to 16 Hours", "Reset Zoom to 12 Hours"), an item that would do
/// nothing (the fewest hours shown, the whole day, the first choice) or a view with no hours left empty and its menu
/// item dimmed; then Show or Hide Up Next, by whether the sidebar lists it (D-0072).
fn menu_words(look: &Look<'_>) -> Vec<String> {
    let hours = matches!(look.period.view, View::Day | View::Week).then(|| crate::calendar_zoom::snap(look.hours));
    let context = crate::calendar_commands::Context {
        view: look.period.view,
        hours,
        up_next: Some(look.up_next.is_some()),
        ..crate::calendar_commands::Context::default()
    };
    MENU_COMMANDS.iter().map(|name| crate::calendar_commands::definition(name).and_then(|definition| (definition.title)(&context)).unwrap_or_default()).collect()
}

/// The commands that zoom the hours.
pub const ZOOM_COMMANDS: [&str; 3] = ["zoom-in", "zoom-out", "zoom-reset"];

/// The View menu's commands whose words the head's `lines` carry, in that order: the zoom commands, then Up Next's.
pub const MENU_COMMANDS: [&str; 4] = [ZOOM_COMMANDS[0], ZOOM_COMMANDS[1], ZOOM_COMMANDS[2], "show-up-next"];

/// The mini month: its title, weekday letters and 42 days, the day shown in Day ringed.
fn mini_row(look: &Look<'_>) -> PeriodRow {
    let mini = &look.mini;
    // Apple's mini month marks no band on the week shown and no dots (D-0081): the day shown in Day is ringed.
    let mini_marks = marks(mini, &look.shown);
    let cells = (0..mini.days)
        .map(|at| {
            let date = mini.day(at);
            let mark = mini_marks.get(usize::try_from(at).unwrap_or(0)).copied().unwrap_or_default();
            let mut states = Vec::new();
            if date.month() != mini.anchor.month() {
                states.push("other-month".to_owned());
            }
            if date == look.today {
                states.push("today".to_owned());
            }
            match mark {
                Mark::Ring => states.push("ring".to_owned()),
                Mark::Band { .. } | Mark::None => {}
            }
            DayCell { date: iso(date), number: date.day().to_string(), states, heat: 0, spoken: mini_day_name(date, look.today, mark, look.names) }
        })
        .collect();
    // One letter a weekday, as Apple's mini month (D-0081).
    let labels = (0..7).map(|at| look.names.short_weekdays[usize::from(mini.day(at).weekday().to_monday_zero_offset().unsigned_abs())].chars().take(1).collect()).collect();
    let weeks: Vec<String> = (0..6).map(|week| cera_calendar::editing::week_number(mini.day(week * 7), 7).to_string()).collect();
    PeriodRow {
        key: "mini".into(),
        kind: "mini".into(),
        title: format!("{} {}", look.names.months[usize::from(mini.anchor.month().unsigned_abs()) - 1], mini.anchor.year()),
        date: Some(iso(mini.anchor)),
        labels,
        secondary: if look.week_numbers { weeks } else { Vec::new() },
        steps: vec![iso(mini.step(false)), iso(mini.step(true))],
        cells,
        ..PeriodRow::default()
    }
}

/// The hours' labels, and the secondary zone's for the same hours (each read on the period's first day, so summer
/// time is that day's).
fn hours_row(look: &Look<'_>) -> PeriodRow {
    // With a leading zero on a 24-hour clock, as Apple's Calendar writes its hours ("06.00", D-0081).
    let twenty_four = twenty_four_hours(look.clock);
    let labels = (1..24).map(|hour| padded((look.clock)(Time::constant(hour, 0, 0, 0)), twenty_four)).collect();
    let (secondary, title, detail) = match &look.secondary {
        Some((name, other)) => {
            let first = look.shown.first;
            let secondary = (1..24)
                .map(|hour| first.at(hour, 0, 0, 0).to_zoned(look.zone.clone()).map(|here| padded((look.clock)(here.with_time_zone(other.clone()).time()), twenty_four)).unwrap_or_default())
                .collect();
            (secondary, city_of(name), Some(city_of(look.zone.iana_name().unwrap_or(""))))
        }
        None => (Vec::new(), String::new(), None),
    };
    PeriodRow { key: "hours".into(), kind: "hours".into(), title, detail, labels, secondary, ..PeriodRow::default() }
}

/// The days a Mac's period shows, and those it lays out: `shown` as GNOME's for `view` holding `date`, except a Week of
/// seven days scrolled sideways, which starts on `first` (D-0081); laid out with `lead` days more on each side of a Week,
/// so the sideways scroll has them drawn as it goes. Whether it was scrolled sideways.
#[must_use]
pub fn shown_and_laid(shown: Period, first: Option<Date>, lead: u32) -> (Period, Period, bool) {
    let sideways = matches!(shown.view, View::Week) && shown.days == 7;
    let shown = match first {
        Some(first) if sideways => Period { first, anchor: first, ..shown },
        _ => shown,
    };
    let lead = if sideways { i64::from(lead.min(MOST_LEAD)) } else { 0 };
    let laid = Period { first: shown.first.checked_sub(jiff::ToSpan::days(lead)).unwrap_or(shown.first), days: shown.days + 2 * lead, ..shown };
    (shown, laid, sideways && first.is_some())
}

/// The most lead days a period lays out on each side: a week.
pub const MOST_LEAD: u32 = 7;

/// The days a period laid out reads from the store, and asks Proton for where the store lacks them: the laid-out days
/// themselves, or for a Week scrolled sideways, whole weeks from `week_start` around them. A sideways scroll moves the
/// laid-out days one day at a time, and each would otherwise ask for its one new day (a part a calendar, four requests
/// each); read in whole weeks, a week scrolled through asks once, as a step to the next week does.
#[must_use]
pub fn read_days(laid: Period, sideways: bool, week_start: jiff::civil::Weekday) -> (Date, Date) {
    if !sideways {
        return (laid.first, laid.last());
    }
    (Period::new(View::Week, laid.first, week_start, 7).first, Period::new(View::Week, laid.last(), week_start, 7).last())
}

/// A period's rows for the Mac's grid (`cera_wire::calendar::PeriodRow`): the head, the banner, the mini month, and the
/// view's days and events laid out as GNOME's are (`view::lay_out_days`, `lay_out_weeks`, `day_counts`). `items` are
/// the occurrences of the shown calendars touching the period or the mini month, declined ones already left out where
/// Show Declined Events is off.
#[must_use]
pub fn period_rows(look: &Look<'_>, items: &[Item]) -> Vec<PeriodRow> {
    let period = look.period;
    let mut events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| view::event_of(&item.occurrence.occurrence.when, look.zone)).collect();
    // The reminders laid out after the events, among them (D-0082); the Year counts events only.
    let year_events = events.len();
    if let Some(reminding) = &look.reminders {
        events.extend(reminding.shown.iter().map(|shown| match &shown.reminder.due {
            Some(due) => view::event_of(&due.when(), look.zone),
            None => view::event_of(&cera_calendar::reminders::Due::Day(look.period.first).when(), look.zone),
        }));
    }
    let mut rows = vec![head_row(look), PeriodRow { key: "words".into(), kind: "words".into(), labels: control_words(period.view), ..PeriodRow::default() }];
    if let Some(words) = &look.held {
        rows.push(PeriodRow { key: "note".into(), kind: "note".into(), title: words.clone(), spoken: words.clone(), ..PeriodRow::default() });
    }
    // Up Next above the mini month, where D-0072 puts it in the sidebar.
    if let Some((candidates, now)) = &look.up_next {
        up_next_rows(look, candidates, now, &mut rows);
    }
    rows.push(mini_row(look));
    match period.view {
        View::Day | View::Week => days_rows(look, items, &events, &mut rows),
        View::Month | View::Agenda => month_rows(look, items, &events, &mut rows),
        View::Year => year_rows(look, &events[..year_events], &mut rows),
    }
    rows
}

/// Up Next's head and its events (`cera_core::calendar_up_next`), the sidebar's rows above the mini month.
fn up_next_rows(look: &Look<'_>, candidates: &[crate::calendar_up_next::Candidate], now: &jiff::Zoned, rows: &mut Vec<PeriodRow>) {
    use crate::calendar_up_next as list;
    let clock = |time: &jiff::Zoned| (look.clock)(time.time());
    let listed = list::rows(candidates, now, &clock);
    rows.push(PeriodRow {
        key: "up-next".into(),
        kind: "up-next".into(),
        title: list::HEADING.into(),
        detail: listed.is_empty().then(|| list::NOTHING.to_owned()),
        spoken: if listed.is_empty() { format!("{}: {}", list::HEADING, list::NOTHING) } else { list::HEADING.to_owned() },
        count: u32::try_from(listed.len()).unwrap_or(0),
        ..PeriodRow::default()
    });
    for row in listed {
        let mut states = Vec::new();
        if row.begun {
            states.push("begun".to_owned());
        }
        if row.next {
            states.push("next".to_owned());
        }
        rows.push(PeriodRow {
            key: format!("e:up-next:0:{}", row.key),
            kind: "up-next-event".into(),
            title: row.title,
            detail: Some(row.when),
            spoken: row.spoken,
            colour: row.colour,
            states,
            lines: row.place.into_iter().collect(),
            join: row.join.map(|join| cera_wire::calendar::PeriodJoin { title: join.title, link: join.link, prominent: join.prominent }),
            ..PeriodRow::default()
        });
    }
}

fn days_rows(look: &Look<'_>, items: &[Item], events: &[cera_calendar::layout::Event], rows: &mut Vec<PeriodRow>) {
    let period = look.period;
    for index in 0..period.days {
        let date = period.day(index);
        let mut states = Vec::new();
        if date == look.today {
            states.push("today".to_owned());
        }
        // The weekend's heads are dimmer on the Mac, as Apple's Calendar draws them (D-0081).
        if matches!(date.weekday(), jiff::civil::Weekday::Saturday | jiff::civil::Weekday::Sunday) {
            states.push("weekend".to_owned());
        }
        rows.push(PeriodRow {
            key: format!("day:{}", iso(date)),
            kind: "day".into(),
            title: look.names.short_weekdays[usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())].clone(),
            detail: Some(date.day().to_string()),
            spoken: day_spoken(date, look.today, look.names),
            date: Some(iso(date)),
            states,
            day: u32::try_from(index).unwrap_or(0),
            labels: vec![show_day_words(date, look.names)],
            ..PeriodRow::default()
        });
    }
    rows.push(hours_row(look));
    let laid = view::lay_out_days(events, &period, look.least);
    for strip in &laid.all_day.strips {
        match *strip {
            Strip::Bar { event, row, first, end } => {
                let past = view::has_ended(&events[event], look.now);
                let mut bar = thing_row(look, items, event, "all-day", &first.to_string(), past);
                bar.row = u32::try_from(row).unwrap_or(0);
                bar.day = u32::try_from(first).unwrap_or(0);
                bar.days = u32::try_from(end.saturating_sub(first)).unwrap_or(1);
                rows.push(bar);
            }
            Strip::More { day, count } => {
                let date = period.day(i64::try_from(day).unwrap_or(0));
                rows.push(PeriodRow {
                    key: format!("more:all-day:{day}"),
                    kind: "more".into(),
                    area: "all-day".into(),
                    title: format!("{count} more"),
                    spoken: more_spoken(date, count, look.names),
                    date: Some(iso(date)),
                    day: u32::try_from(day).unwrap_or(0),
                    row: u32::try_from(view::ALL_DAY_ROWS).unwrap_or(3),
                    count: u32::try_from(count).unwrap_or(0),
                    ..PeriodRow::default()
                });
            }
        }
    }
    for block in &laid.blocks {
        let past = view::has_ended(&events[block.event], look.now);
        let mut tile = thing_row(look, items, block.event, "grid", &block.day.to_string(), past);
        tile.day = u32::try_from(block.day).unwrap_or(0);
        tile.start = minutes(block.start);
        tile.end = minutes(block.end);
        tile.left = fraction(block.left);
        tile.width = fraction(block.width);
        tile.depth = u32::try_from(block.depth).unwrap_or(0);
        tile.covered_from = block.covered_from.map(minutes);
        let height = crate::calendar_zoom::event_height(block.end - block.start, look.hour);
        tile.height = u32::try_from(height).unwrap_or(0);
        tile.line = match crate::calendar_zoom::tile_lines(f64::from(height), look.font.0, look.font.1) {
            crate::calendar_zoom::TileLines::One => 0,
            // A place takes one of the title's lines where the title keeps one or more (the Mac's place line with its
            // pin, over the time, as Apple's Calendar has it, D-0081), said by `place-line`.
            crate::calendar_zoom::TileLines::Wrapped { title } if title >= 2 && tile.place.is_some() => {
                tile.states.push("place-line".to_owned());
                u32::try_from(title - 1).unwrap_or(u32::MAX)
            }
            crate::calendar_zoom::TileLines::Wrapped { title } => u32::try_from(title).unwrap_or(u32::MAX),
        };
        rows.push(tile);
    }
    for (at, more) in laid.more.iter().enumerate() {
        let date = period.day(i64::try_from(more.day).unwrap_or(0));
        rows.push(PeriodRow {
            key: format!("more:grid:{}:{at}", more.day),
            kind: "more".into(),
            area: "grid".into(),
            title: format!("+{}", more.count),
            spoken: more_spoken(date, more.count, look.names),
            date: Some(iso(date)),
            day: u32::try_from(more.day).unwrap_or(0),
            start: minutes(more.start),
            end: minutes(more.end),
            left: fraction(more.left),
            width: fraction(more.width),
            depth: u32::try_from(more.depth).unwrap_or(0),
            count: u32::try_from(more.count).unwrap_or(0),
            ..PeriodRow::default()
        });
    }
}

fn month_rows(look: &Look<'_>, items: &[Item], events: &[cera_calendar::layout::Event], rows: &mut Vec<PeriodRow>) {
    let period = look.period;
    for index in 0..period.days {
        let date = period.day(index);
        let mut states = Vec::new();
        if date == look.today {
            states.push("today".to_owned());
        }
        if date.month() != period.anchor.month() {
            states.push("other-month".to_owned());
        }
        rows.push(PeriodRow {
            key: format!("day:{}", iso(date)),
            kind: "day".into(),
            title: date.day().to_string(),
            detail: (index < 7).then(|| look.names.short_weekdays[usize::from(date.weekday().to_monday_zero_offset().unsigned_abs())].clone()),
            spoken: day_spoken(date, look.today, look.names),
            date: Some(iso(date)),
            states,
            row: u32::try_from(index / 7).unwrap_or(0),
            day: u32::try_from(index % 7).unwrap_or(0),
            labels: vec![show_day_words(date, look.names)],
            ..PeriodRow::default()
        });
    }
    if look.week_numbers {
        for week in 0..period.weeks() {
            let number = cera_calendar::editing::week_number(period.day(week * 7), 7);
            rows.push(PeriodRow {
                key: format!("week:{week}"),
                kind: "week".into(),
                title: number.to_string(),
                spoken: format!("Week {number}"),
                row: u32::try_from(week).unwrap_or(0),
                ..PeriodRow::default()
            });
        }
    }
    // All-day and several-day events as bars, timed events as dot rows below them (`view::lay_out_month`).
    let sizes = look.month;
    let weeks = view::lay_out_month(events, &period, sizes);
    let point = |value: f64| u32::try_from(value.max(0.0).round() as i64).unwrap_or(0);
    for (week, laid) in weeks.iter().enumerate() {
        let week_row = u32::try_from(week).unwrap_or(0);
        for strip in &laid.bars.strips {
            match *strip {
                Strip::Bar { event, row, first, end } => {
                    let past = view::has_ended(&events[event], look.now);
                    let mut bar = thing_row(look, items, event, "month", &format!("{week}:{first}"), past);
                    bar.row = week_row;
                    bar.line = u32::try_from(row).unwrap_or(0);
                    bar.day = u32::try_from(first).unwrap_or(0);
                    bar.days = u32::try_from(end.saturating_sub(first)).unwrap_or(1);
                    rows.push(bar);
                }
                Strip::More { day, count } => {
                    let date = period.day(i64::try_from(week * 7 + day).unwrap_or(0));
                    // The line after the day's last bar.
                    let line = (laid.days[day].top / sizes.bar).round() - 1.0;
                    rows.push(PeriodRow {
                        key: format!("more:month:{week}:{day}"),
                        kind: "more".into(),
                        area: "month".into(),
                        title: format!("{count} more"),
                        spoken: more_spoken(date, count, look.names),
                        date: Some(iso(date)),
                        row: week_row,
                        day: u32::try_from(day).unwrap_or(0),
                        line: point(line),
                        count: u32::try_from(count).unwrap_or(0),
                        ..PeriodRow::default()
                    });
                }
            }
        }
        for (day, dots) in laid.days.iter().enumerate() {
            for (at, event) in dots.shown.iter().enumerate() {
                let past = view::has_ended(&events[*event], look.now);
                let mut dot = thing_row(look, items, *event, "dot", &format!("{week}:{day}"), past);
                dot.row = week_row;
                dot.day = u32::try_from(day).unwrap_or(0);
                dot.days = 1;
                dot.top = point(dots.top + at as f64 * sizes.dot);
                rows.push(dot);
            }
            if dots.more > 0 {
                let date = period.day(i64::try_from(week * 7 + day).unwrap_or(0));
                rows.push(PeriodRow {
                    key: format!("more:dot:{week}:{day}"),
                    kind: "more".into(),
                    area: "dot".into(),
                    title: format!("{} more", dots.more),
                    spoken: more_spoken(date, dots.more, look.names),
                    date: Some(iso(date)),
                    row: week_row,
                    day: u32::try_from(day).unwrap_or(0),
                    top: point(dots.top + dots.shown.len() as f64 * sizes.dot),
                    count: u32::try_from(dots.more).unwrap_or(0),
                    ..PeriodRow::default()
                });
            }
        }
    }
}

/// Year as Apple's Calendar draws it (D-0144): twelve months of six weeks each, so the months' rows line up; the days of
/// the months around each in their places, numbered and dimmed (`other-month`), never shaded; the weekend's days
/// dimmer (`weekend`); each week's number where the person shows them; one letter for each weekday. The activity
/// shading (`heat`) is Cera's own, kept (the maintainer: "i like we show activity").
fn year_rows(look: &Look<'_>, events: &[cera_calendar::layout::Event], rows: &mut Vec<PeriodRow>) {
    /// Every month shows six weeks, as Apple's Year does.
    const WEEKS: i64 = 6;
    let period = look.period;
    let counts = view::day_counts(events, &period);
    let week_start = look.mini.first.weekday();
    for (at, month) in view::year_months(&period, week_start).into_iter().enumerate() {
        let cells = (0..WEEKS * 7)
            .map(|index| {
                let date = month.day(index);
                let mut states = Vec::new();
                if matches!(date.weekday(), jiff::civil::Weekday::Saturday | jiff::civil::Weekday::Sunday) {
                    states.push("weekend".to_owned());
                }
                if date.month() != month.anchor.month() {
                    states.insert(0, "other-month".to_owned());
                    return DayCell { date: iso(date), number: date.day().to_string(), states, heat: 0, spoken: String::new() };
                }
                let count = usize::try_from(view::day_number(date) - view::day_number(period.first)).ok().and_then(|at| counts.get(at)).copied().unwrap_or(0);
                if date == look.today {
                    states.insert(0, "today".to_owned());
                }
                let events = match count {
                    0 => "no events".to_owned(),
                    1 => "1 event".to_owned(),
                    count => format!("{count} events"),
                };
                DayCell { date: iso(date), number: date.day().to_string(), states, heat: view::heat(count), spoken: format!("{}, {events}", look.names.day_in_full(date, true)) }
            })
            .collect();
        let mut states = Vec::new();
        if (look.today.year(), look.today.month()) == (month.anchor.year(), month.anchor.month()) {
            states.push("today".to_owned());
        }
        let weeks: Vec<String> = if look.week_numbers { (0..WEEKS).map(|week| cera_calendar::editing::week_number(month.day(week * 7), 7).to_string()).collect() } else { Vec::new() };
        rows.push(PeriodRow {
            key: format!("month:{at}"),
            kind: "month".into(),
            title: look.names.months[at].clone(),
            date: Some(iso(month.anchor)),
            states,
            row: u32::try_from(at).unwrap_or(0),
            labels: (0..7).map(|day| look.names.short_weekdays[usize::from(month.day(day).weekday().to_monday_zero_offset().unsigned_abs())].chars().take(1).collect()).collect(),
            secondary: weeks,
            cells,
            ..PeriodRow::default()
        });
    }
}

// ---- search ----

/// Search Events' field and its pages' words (DESIGN.md, "Search"), both platforms'.
pub const SEARCH_PLACEHOLDER: &str = "Search events by title, place or notes";
pub const SEARCH_TITLE: &str = "Search Events";
pub const SEARCH_READING: &str = "Reading the events on this computer…";
pub const SEARCH_NONE: &str = "No Events Found";
pub const SEARCH_EARLIER: &str = "Earlier";
/// The most finds listed; the rest are counted ([`search_more`]).
pub const SEARCH_LIMIT: usize = 200;

/// A found day's heading: "Today", "Tomorrow" or the day with its weekday, its year only when it is not this one.
#[must_use]
pub fn search_day_name(date: Date, today: Date, names: &DateNames) -> String {
    if date == today {
        "Today".to_owned()
    } else if Some(date) == today.tomorrow().ok() {
        "Tomorrow".to_owned()
    } else {
        names.day_in_full(date, date.year() != today.year())
    }
}

/// What the limit left out, and what to do about it.
#[must_use]
pub fn search_more(left_out: usize) -> String {
    let more = if left_out == 1 { "1 more event is not shown.".to_owned() } else { format!("{left_out} more events are not shown.") };
    format!("{more} Add a word to narrow the search.")
}

/// What was searched, and what was not: every event once the shown calendars are whole, else how far the fill has
/// come, else the weeks already looked at (`span`); Proton cannot search events on its server.
#[must_use]
pub fn search_scope(filled: &crate::calendar::Filled, span: Option<(&jiff::Zoned, &jiff::Zoned)>, names: &DateNames) -> String {
    const PROTON: &str = "Proton cannot search calendar events on its server, as they are encrypted.";
    if let Some(says) = filled.says() {
        return format!("{says} {PROTON}");
    }
    match span {
        Some((from, to)) => {
            let month = |at: &jiff::Zoned| format!("{} {}", names.month(at.date()), at.year());
            let (from, to) = (month(from), month(to));
            let weeks = if from == to { from } else { format!("{from} to {to}") };
            format!("Searching the weeks already loaded, {weeks}, while every event is brought onto this computer. {PROTON}")
        }
        None => format!("No weeks are loaded yet, and every event is being brought onto this computer. {PROTON}"),
    }
}

/// An event's line under its title in a list (Search's finds, Agenda): its time, its place, an invitation not
/// answered, cancelled, and its calendar where `calendar` is given.
#[must_use]
pub fn event_line(occurrence: &EventOccurrence, calendar: Option<&str>, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> String {
    let mut line = when_text(&occurrence.occurrence.when, zone, clock, names);
    if let Some(place) = &occurrence.location {
        line = format!("{line} · {place}");
    }
    if unanswered(occurrence) {
        line = format!("{line} · Invitation, not answered");
    }
    if occurrence.cancelled {
        line = format!("{line} · Cancelled");
    }
    if let Some(calendar) = calendar {
        line = format!("{line} · {calendar}");
    }
    line
}

/// What the store held of the shown calendars when Search last read it.
pub struct Searched<'a> {
    pub items: &'a [Item],
    pub filled: &'a crate::calendar::Filled,
    pub span: Option<(&'a jiff::Zoned, &'a jiff::Zoned)>,
}

/// **Search Events' rows** for the line `find` (DESIGN.md, "Search"): until the store is read, a note saying so
/// ([`SEARCH_READING`]); with nothing typed or nothing found, a note titled [`SEARCH_TITLE`] or [`SEARCH_NONE`] over
/// what was searched; else the finds by day, from today on first, then under "Earlier" the days before, nearest first,
/// each day a `day` row and its events `event` rows (keyed as the grid keys them, so choosing one shows it there),
/// what the limit left out (`more`) and what was searched (`scope`). The items are in time order. No request: the
/// store alone is read.
#[must_use]
pub fn search_rows(searched: Option<&Searched<'_>>, find: &str, today: Date, zone: &TimeZone, clock: &dyn Fn(Time) -> String, names: &DateNames) -> Vec<PeriodRow> {
    let note = |title: &str, detail: Option<String>| PeriodRow {
        key: "note".into(),
        kind: "note".into(),
        title: title.to_owned(),
        spoken: detail.as_ref().map_or_else(|| title.to_owned(), |detail| format!("{title}. {detail}")),
        detail,
        ..PeriodRow::default()
    };
    let Some(searched) = searched else { return vec![note(SEARCH_READING, None)] };
    let scope = search_scope(searched.filled, searched.span, names);
    let Some(query) = cera_calendar::search::Query::new(find) else { return vec![note(SEARCH_TITLE, Some(scope))] };
    let finds: Vec<&Item> = searched
        .items
        .iter()
        .filter(|item| {
            let occurrence = &item.occurrence;
            let (place, notes) = (occurrence.location.clone().unwrap_or_default(), occurrence.description.clone().unwrap_or_default());
            query.matches(&[&title_words(&occurrence.summary), &place, &notes])
        })
        .collect();
    if finds.is_empty() {
        return vec![note(SEARCH_NONE, Some(scope))];
    }
    let days: Vec<Date> = finds.iter().map(|item| crate::calendar::found::first_day(&item.occurrence.occurrence.when, zone)).collect();
    let laid = cera_calendar::search::by_day(&days, today, SEARCH_LIMIT);
    let mut rows = Vec::new();
    let section = |heading: Option<&str>, groups: &[(Date, Vec<usize>)], rows: &mut Vec<PeriodRow>| {
        if groups.is_empty() {
            return;
        }
        if let Some(heading) = heading {
            rows.push(PeriodRow { key: format!("section:{heading}"), kind: "section".into(), title: heading.to_owned(), spoken: heading.to_owned(), ..PeriodRow::default() });
        }
        for (date, at) in groups {
            let name = search_day_name(*date, today, names);
            let states = if *date == today { vec!["today".to_owned()] } else { Vec::new() };
            rows.push(PeriodRow { key: format!("day:{date}"), kind: "day".into(), spoken: name.clone(), title: name, date: Some(iso(*date)), states, ..PeriodRow::default() });
            for at in at {
                let item = finds[*at];
                let occurrence = &item.occurrence;
                let calendar = match &item.whose {
                    Some(whose) => format!("{} · {whose}", item.calendar.name),
                    None => item.calendar.name.clone(),
                };
                rows.push(PeriodRow {
                    key: item.key(zone),
                    kind: "event".into(),
                    title: title_words(&occurrence.summary),
                    detail: Some(event_line(occurrence, Some(&calendar), zone, clock, names)),
                    spoken: event_spoken(occurrence, &item.calendar.name, zone, clock, names),
                    date: Some(iso(*date)),
                    colour: Some(item.calendar.color.clone()),
                    states: states_of(item, false),
                    area: "list".into(),
                    ..PeriodRow::default()
                });
            }
        }
    };
    section(None, &laid.upcoming, &mut rows);
    section(Some(SEARCH_EARLIER), &laid.earlier, &mut rows);
    if laid.left_out > 0 {
        let more = search_more(laid.left_out);
        rows.push(PeriodRow { key: "more".into(), kind: "more".into(), spoken: more.clone(), title: more, ..PeriodRow::default() });
    }
    rows.push(PeriodRow { key: "scope".into(), kind: "scope".into(), spoken: scope.clone(), title: scope, ..PeriodRow::default() });
    rows
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_rows_key_names_its_occurrence() {
        let key = "u1/cal1/ev1/1798448400";
        for row in [format!("e:grid:3:{key}"), format!("e:all-day:2026-12-28:{key}"), format!("e:month:2:4:{key}"), format!("e:dot:2:4:{key}"), key.to_owned()] {
            assert_eq!(super::item_key(&row), key, "{row}");
        }
    }
    use super::*;
    use cera_calendar::recurrence::Occurrence;
    use jiff::civil::{Weekday, date};

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn calendar(id: &str, kind: CalendarKind) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            name: id.into(),
            color: "#273EB2".into(),
            kind,
            email: "me@example.com".into(),
            owner: if kind == CalendarKind::Shared { "anna@example.com".into() } else { "me@example.com".into() },
            shown_at_proton: true,
            member_id: "m".into(),
            description: String::new(),
            writable: matches!(kind, CalendarKind::Mine | CalendarKind::Shared),
            disabled: false,
        }
    }

    fn timed(id: &str, zone: &TimeZone, day: Date, from: (i8, i8), to: (i8, i8)) -> Item {
        let start = day.at(from.0, from.1, 0, 0).to_zoned(zone.clone()).expect("start");
        let end = day.at(to.0, to.1, 0, 0).to_zoned(zone.clone()).expect("end");
        let when = When::Timed { start: start.clone(), end };
        Item {
            user_id: "u".into(),
            calendar: calendar("work", CalendarKind::Mine),
            whose: None,
            occurrence: EventOccurrence {
                calendar_id: "work".into(),
                uid: None,
                event_id: id.into(),
                summary: id.into(),
                location: None,
                description: None,
                recurring: false,
                changed_occurrence: false,
                cancelled: false,
                occurrence: Occurrence { moment: cera_calendar::recurrence::Moment::At(start.timestamp()), when },
                organizer: None,
                attendees: Vec::new(),
                invited: None,
                link: None,
                conference: false,
                waiting: false,
                sending: false,
                created: 0,
                refused: None,
                booked: None,
            },
        }
    }

    fn look<'a>(view: View, anchor: Date, zone: &'a TimeZone, names: &'a DateNames) -> Look<'a> {
        let period = Period::new(view, anchor, Weekday::Monday, 7);
        Look {
            period,
            shown: period,
            sideways: false,
            mini: view::mini_month(anchor, Weekday::Monday),
            today: date(2026, 12, 30),
            now: view::minutes_of(date(2026, 12, 30).at(12, 0, 0, 0)),
            zone,
            clock: &clock,
            names,
            week_numbers: true,
            secondary: None,
            least: 15,
            hour: 48.0,
            font: (13.0, 12.0),
            month: view::MonthSizes { room: 100.0, bar: 22.0, dot: 16.0 },
            held: None,
            hidden: 0,
            loading: false,
            day_hours: (8, 18),
            hours: 12,
            vivid: false,
            up_next: None,
            reminders: None,
        }
    }

    #[test]
    fn a_burst_of_rings_is_read_once_after_it_is_quiet_and_never_later_than_its_longest() {
        assert_eq!(ring_wait(Duration::ZERO), RING_QUIET);
        assert_eq!(ring_wait(Duration::from_millis(1300)), Duration::from_millis(200));
        assert_eq!(ring_wait(Duration::from_secs(3)), Duration::ZERO);
    }

    #[test]
    fn the_sidebar_heads_each_account_in_one_level_and_never_a_kind() {
        let one = vec![Listed { user_id: "u".into(), label: "Jane".into(), calendars: Ok(vec![calendar("a", CalendarKind::Mine), calendar("b", CalendarKind::Mine)]) }];
        let rows = sidebar_rows(&one, &|_, calendar| calendar.id == "a");
        let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
        assert_eq!(kinds, ["account", "calendar", "calendar"], "one account: the account heads the list, as Apple's iCloud");
        assert_eq!(rows[0].name, "Jane");
        assert!(rows[1].shown && !rows[2].shown);
        assert_eq!(rows[2].spoken, "b, hidden, My Calendars");
        assert_eq!(rows[1].menu[0].title, "Show Only This Calendar");
        assert!(rows[1].menu[0].served);
        let kinds_of_one = vec![Listed {
            user_id: "u".into(),
            label: "Jane".into(),
            calendars: Ok(vec![calendar("s", CalendarKind::Shared), calendar("a", CalendarKind::Mine), calendar("h", CalendarKind::Holidays)]),
        }];
        let rows = sidebar_rows(&kinds_of_one, &|_, _| true);
        let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
        assert_eq!(kinds, ["account", "calendar", "calendar", "calendar"], "no kind headings on the Mac (D-0144), the kinds told by their marks");
        let names: Vec<&str> = rows.iter().skip(1).map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["a", "s", "h"], "in the kinds' order");
        let two = vec![
            one[0].clone(),
            Listed { user_id: "v".into(), label: "Work".into(), calendars: Ok(vec![calendar("c", CalendarKind::Mine), calendar("d", CalendarKind::Shared)]) },
        ];
        let rows = sidebar_rows(&two, &|_, _| true);
        let kinds: Vec<&str> = rows.iter().map(|row| row.kind.as_str()).collect();
        assert_eq!(kinds, ["account", "calendar", "calendar", "account", "calendar", "calendar"], "one level of headers: the accounts'");
        assert_eq!(rows.last().expect("the shared one").mark.as_deref(), Some("shared"));
        assert!(rows.last().expect("the shared one").spoken.ends_with("Shared by anna@example.com"));
    }

    #[test]
    fn a_calendars_menu_offers_what_its_kind_allows() {
        let titles = |kind| calendar_menu(&calendar("x", kind)).into_iter().flatten().map(|entry| entry.title).collect::<Vec<_>>();
        assert_eq!(titles(CalendarKind::Mine), ["Show Only This Calendar", "Calendar Settings…", "Share…", "Import…", "Export…", "Delete Calendar…"]);
        assert_eq!(titles(CalendarKind::Shared), ["Show Only This Calendar", "Calendar Settings…", "Import…", "Export…", "Delete Calendar…"]);
        assert_eq!(titles(CalendarKind::Subscribed), ["Show Only This Calendar", "Calendar Settings…", "Delete Calendar…"]);
    }

    #[test]
    fn a_week_lays_its_events_out_as_gnomes_grid_does_with_the_cores_words() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let monday = date(2026, 12, 28);
        let items = vec![timed("Standup", &zone, monday, (9, 30), (10, 0)), timed("Review", &zone, monday, (9, 30), (11, 0)), timed("Lunch", &zone, date(2026, 12, 31), (12, 0), (13, 0))];
        let rows = period_rows(&look(View::Week, date(2026, 12, 30), &zone, &names), &items);
        let head = &rows[0];
        assert_eq!(head.kind, "head");
        assert_eq!(head.steps[0], "Week 53 · 28 Dec to 3 Jan 2027");
        assert!(head.states.contains(&"today-shown".to_owned()));
        let days: Vec<&PeriodRow> = rows.iter().filter(|row| row.kind == "day").collect();
        assert_eq!(days.len(), 7);
        assert_eq!(days[2].spoken, "Wednesday 30 December, today");
        assert_eq!(days[2].states, ["today"]);
        let tiles: Vec<&PeriodRow> = rows.iter().filter(|row| row.kind == "event").collect();
        assert_eq!(tiles.len(), 3);
        let standup = tiles.iter().find(|row| row.title == "Standup").expect("Standup");
        let review = tiles.iter().find(|row| row.title == "Review").expect("Review");
        assert_eq!((standup.start, standup.end), (570, 600));
        assert_eq!(standup.width + review.width, 10_000, "starting together they go side by side");
        assert_eq!(standup.detail.as_deref(), Some("09:30\u{2013}10:00"), "Apple's Calendar's time: an en dash, no spaces");
        assert_eq!(standup.start_words.as_deref(), Some("09:30"));
        assert_eq!(standup.spoken, "Standup, 09:30 to 10:00, work");
        assert!(standup.states.contains(&"past".to_owned()), "Monday's is over by Wednesday noon");
        let lunch = tiles.iter().find(|row| row.title == "Lunch").expect("Lunch");
        assert!(!lunch.states.contains(&"past".to_owned()));
        assert_eq!(lunch.day, 3);
        let mini = rows.iter().find(|row| row.kind == "mini").expect("the mini month");
        assert_eq!(mini.cells.len(), 42);
        assert_eq!(mini.title, "December 2026");
        let wednesday = mini.cells.iter().find(|cell| cell.date == "2026-12-30").expect("today");
        assert_eq!(wednesday.states, ["today"], "no band on the week shown, as Apple's mini month");
        let thursday = mini.cells.iter().find(|cell| cell.date == "2026-12-31").expect("Thursday");
        assert!(thursday.states.is_empty(), "no dot under a day with events");
        assert_eq!(mini.labels, ["M", "T", "W", "T", "F", "S", "S"], "one letter a weekday");
        assert_eq!(head.parts, ["December", " 2026"], "the month of the day the week holds, strong, and its year regular, though the week reaches into January");
        assert_eq!(head.detail.as_deref(), Some("W53"), "the corner's week number");
        assert!(days[5].states.contains(&"weekend".to_owned()) && days[6].states.contains(&"weekend".to_owned()) && !days[4].states.contains(&"weekend".to_owned()));
        let hours = rows.iter().find(|row| row.kind == "hours").expect("the hours");
        assert_eq!(hours.labels.len(), 23);
        assert_eq!(hours.labels[8], "09:00");
        assert!(hours.secondary.is_empty());
    }

    /// The Mac's Week scrolled sideways starts on the day asked and lays out its lead days on each side; its steps go
    /// seven days from its first day shown, and its title, corner and "today" are the seven shown's.
    #[test]
    fn a_week_scrolled_sideways_starts_on_any_day_with_its_lead_days_laid_out() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let saturday = date(2027, 1, 2);
        let items = vec![timed("Early", &zone, date(2026, 12, 29), (9, 0), (10, 0)), timed("Shown", &zone, date(2027, 1, 4), (9, 0), (10, 0))];
        let week = Period::new(View::Week, saturday, Weekday::Monday, 7);
        let (shown, laid, sideways) = shown_and_laid(week, Some(saturday), 7);
        assert!(sideways);
        assert_eq!((shown.first, shown.days, laid.first, laid.days), (saturday, 7, date(2026, 12, 26), 21));
        let rows = period_rows(&Look { period: laid, shown, sideways, ..look(View::Week, saturday, &zone, &names) }, &items);
        let head = &rows[0];
        assert_eq!(head.labels, ["2026-12-26", "2027-01-09", "2026-12-30"], "seven days back, seven on, and today");
        assert_eq!((head.row, head.day), (7, 7), "the first shown is the eighth laid out, and seven are shown");
        assert_eq!(head.parts, ["January", " 2027"]);
        assert_eq!(head.detail.as_deref(), Some("W53"), "the first day's week, as Apple's corner says it");
        assert!(!head.states.contains(&"today-shown".to_owned()), "the seven shown do not hold today");
        assert!(head.states.contains(&"sideways".to_owned()));
        assert_eq!(rows.iter().filter(|row| row.kind == "day").count(), 21);
        let early = rows.iter().find(|row| row.title == "Early").expect("a lead day's event is laid out");
        assert_eq!(early.day, 3);
        let shown_event = rows.iter().find(|row| row.title == "Shown").expect("laid out");
        assert_eq!(shown_event.day, 9);
        // Read in whole weeks around the laid-out days, so a day's scroll asks nothing new.
        assert_eq!(read_days(laid, true, Weekday::Monday), (date(2026, 12, 21), date(2027, 1, 17)));
        assert_eq!(read_days(laid, false, Weekday::Monday), (date(2026, 12, 26), date(2027, 1, 15)));
        // Not scrolled, a Week is GNOME's from the week start, and lays out no lead days.
        let (plain, plain_laid, plain_sideways) = shown_and_laid(week, None, 7);
        assert!(!plain_sideways);
        assert_eq!((plain.first, plain_laid.first, plain_laid.days), (date(2026, 12, 28), date(2026, 12, 21), 21));
        // Five days a week are paged as GNOME's, never sideways.
        let five = Period::new(View::Week, saturday, Weekday::Monday, 5);
        let (five_shown, five_laid, five_sideways) = shown_and_laid(five, Some(saturday), 7);
        assert!(!five_sideways);
        assert_eq!((five_shown, five_laid), (five, five));
    }

    /// A tile with a place gives one of its title's lines to the place where it holds two or more, and says so.
    #[test]
    fn a_tiles_place_takes_a_title_line_where_there_are_two() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let monday = date(2026, 12, 28);
        let mut long = timed("Long", &zone, monday, (9, 0), (11, 0));
        long.occurrence.location = Some(" Room 2 ".into());
        let mut short = timed("Short", &zone, monday, (13, 0), (13, 30));
        short.occurrence.location = Some("Room 3".into());
        let plain = timed("Plain", &zone, monday, (15, 0), (17, 0));
        let rows = period_rows(&look(View::Week, monday, &zone, &names), &[long, short, plain]);
        let tile = |title: &str| rows.iter().find(|row| row.title == title && row.kind == "event").expect("a tile").clone();
        let (long, plain) = (tile("Long"), tile("Plain"));
        assert_eq!(long.place.as_deref(), Some("Room 2"));
        assert!(long.states.contains(&"place-line".to_owned()));
        assert_eq!(long.line + 1, plain.line, "the place takes one of the title's lines");
        assert!(!tile("Short").states.contains(&"place-line".to_owned()), "too short for a place line");
    }

    /// The hours' labels and a tile's times have a leading zero on a 24-hour clock, as Apple's Calendar writes them; a
    /// 12-hour clock's stay as they are.
    #[test]
    fn a_24_hour_clock_writes_its_hours_with_a_leading_zero() {
        assert_eq!(padded("6.00".into(), true), "06.00");
        assert_eq!(padded("16.00".into(), true), "16.00");
        assert_eq!(padded("6 AM".into(), false), "6 AM");
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let short = |time: Time| format!("{}.{:02}", time.hour(), time.minute());
        let items = vec![timed("Early", &zone, date(2026, 12, 29), (9, 30), (11, 25))];
        let rows = period_rows(&Look { clock: &short, ..look(View::Week, date(2026, 12, 30), &zone, &names) }, &items);
        let hours = rows.iter().find(|row| row.kind == "hours").expect("the hours");
        assert_eq!((hours.labels[5].as_str(), hours.labels[15].as_str()), ("06.00", "16.00"));
        let early = rows.iter().find(|row| row.title == "Early").expect("a tile");
        assert_eq!(early.detail.as_deref(), Some("09.30\u{2013}11.25"));
    }

    /// A tile's height and the lines of title it holds are the core's, from the hour the app draws and its fonts: never
    /// shorter than 20 points, one line with the start under 36, and wrapped over the lines it holds above that.
    #[test]
    fn a_tile_is_never_shorter_than_a_readable_line_and_holds_the_lines_the_core_counts() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let monday = date(2026, 12, 28);
        let items = vec![
            timed("Short", &zone, monday, (9, 0), (9, 15)),
            timed("Half", &zone, monday, (10, 0), (10, 30)),
            timed("Long", &zone, monday, (12, 0), (15, 0)),
        ];
        let tile = |rows: &[PeriodRow], title: &str| rows.iter().find(|row| row.title == title).map(|row| (row.height, row.line)).expect("a tile");
        // 48 points an hour (the look's): a quarter is 12 points, which the 20 point least raises.
        let rows = period_rows(&look(View::Week, monday, &zone, &names), &items);
        assert_eq!(tile(&rows, "Short"), (20, 0), "a short event keeps its title readable on one line");
        assert_eq!(tile(&rows, "Half"), (22, 0), "half an hour at 48 points an hour is 24 less the gap, under 36: one line");
        let (height, lines) = tile(&rows, "Long");
        assert_eq!(height, 142);
        assert_eq!(lines, 9, "three hours hold nine lines of 13 points under the 12 point time and its padding");
        // Zoomed in to 120 points an hour: the half hour has 58 points, so the title may wrap.
        let mut zoomed = look(View::Week, monday, &zone, &names);
        zoomed.hour = 120.0;
        let rows = period_rows(&zoomed, &items);
        assert_eq!(tile(&rows, "Half"), (58, 3));
        // An app that gave no fonts counts every tile one line.
        let mut bare = look(View::Week, monday, &zone, &names);
        bare.font = (0.0, 0.0);
        assert_eq!(tile(&period_rows(&bare, &items), "Long").1, 0);
    }

    /// The View menu's zoom words for the hours shown, and none where the view has no hours.
    #[test]
    fn the_head_words_the_zoom_menu_for_the_hours_shown() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let monday = date(2026, 12, 28);
        let mut week = look(View::Week, monday, &zone, &names);
        assert_eq!(period_rows(&week, &[])[0].lines, ["Zoom In to 10 Hours", "Zoom Out to 16 Hours", "", "Show Up Next"]);
        week.hours = 24;
        assert_eq!(period_rows(&week, &[])[0].lines, ["Zoom In to 20 Hours", "", "Reset Zoom to 12 Hours", "Show Up Next"], "the whole day: nothing further out");
        week.hours = 4;
        assert_eq!(period_rows(&week, &[])[0].lines, ["", "Zoom Out to 5 Hours", "Reset Zoom to 12 Hours", "Show Up Next"]);
        for view in [View::Month, View::Year] {
            assert_eq!(period_rows(&look(view, monday, &zone, &names), &[])[0].lines, ["", "", "", "Show Up Next"], "{view:?} has no hours");
        }
    }

    #[test]
    fn a_secondary_zone_names_both_cities_and_reads_each_hour_on_the_first_day() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("Copenhagen");
        let names = DateNames::default();
        let mut look = look(View::Day, date(2026, 12, 30), &zone, &names);
        look.secondary = Some(("America/New_York".into(), TimeZone::get("America/New_York").expect("New York")));
        let rows = period_rows(&look, &[]);
        let hours = rows.iter().find(|row| row.kind == "hours").expect("the hours");
        assert_eq!(hours.title, "New York");
        assert_eq!(hours.detail.as_deref(), Some("Copenhagen"));
        assert_eq!(hours.secondary[8], "03:00", "09:00 in Copenhagen is 03:00 in New York in winter");
    }

    #[test]
    fn a_month_counts_what_does_not_fit_and_a_year_shades_its_days() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let day = date(2026, 12, 14);
        let items: Vec<Item> = (0..5).map(|at| timed(&format!("E{at}"), &zone, day, (8 + at, 0), (8 + at, 30))).collect();
        // Room for four dot rows: three and a count.
        let mut month = look(View::Month, day, &zone, &names);
        month.month.room = 64.0;
        let rows = period_rows(&month, &items);
        let more = rows.iter().find(|row| row.kind == "more").expect("a count");
        assert_eq!(more.title, "2 more");
        assert_eq!(more.spoken, "2 more events on Monday 14 December");
        assert_eq!(rows.iter().filter(|row| row.kind == "event").count(), 3);
        assert_eq!(rows.iter().filter(|row| row.kind == "week").count(), 5, "week numbers beside Month's five weeks");
        let rows = period_rows(&look(View::Year, day, &zone, &names), &items);
        let months: Vec<&PeriodRow> = rows.iter().filter(|row| row.kind == "month").collect();
        assert_eq!(months.len(), 12);
        let december = months[11];
        assert!(december.states.contains(&"today".to_owned()));
        let fourteenth = december.cells.iter().find(|cell| cell.date == "2026-12-14").expect("the 14th");
        assert_eq!(fourteenth.heat, 3);
        assert_eq!(fourteenth.spoken, "Monday 14 December 2026, 5 events");
        // Apple's Year (D-0144): six weeks in every month, the days around numbered and dimmed, never shaded.
        assert!(months.iter().all(|month| month.cells.len() == 42), "every month six weeks, so the rows line up");
        let around = &december.cells[0];
        assert_eq!((around.date.as_str(), around.number.as_str(), around.heat), ("2026-11-30", "30", 0));
        assert!(around.states.contains(&"other-month".to_owned()));
        assert!(december.cells.iter().find(|cell| cell.date == "2026-12-19").expect("a Saturday").states.contains(&"weekend".to_owned()));
        assert_eq!(december.labels, ["M", "T", "W", "T", "F", "S", "S"], "one letter, as Apple's");
        let mut numbered = look(View::Year, day, &zone, &names);
        numbered.week_numbers = true;
        let rows = period_rows(&numbered, &items);
        let january = rows.iter().find(|row| row.kind == "month").expect("January");
        assert_eq!(january.secondary, ["1", "2", "3", "4", "5", "6"], "a week number for each of the six rows");
    }

    /// Month (C3, `view::lay_out_month`): a several-day event is a bar, a timed event a dot row under its day's bars,
    /// with its start; what does not fit is counted in the day's last row; every event carries Soft's two tints.
    #[test]
    fn a_month_draws_bars_and_dot_rows_and_counts_what_does_not_fit() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let day = date(2026, 12, 30);
        let mut conference = timed("Conference", &zone, date(2026, 12, 29), (0, 0), (0, 0));
        conference.occurrence.occurrence.when = When::AllDay { first: date(2026, 12, 29), last: date(2026, 12, 30) };
        let items = vec![conference, timed("Standup", &zone, day, (9, 30), (10, 0)), timed("Lunch", &zone, date(2026, 12, 28), (12, 0), (13, 0))];
        let rows = period_rows(&look(View::Month, day, &zone, &names), &items);
        let bar = rows.iter().find(|row| row.kind == "event" && row.area == "month").expect("the bar");
        assert_eq!((bar.title.as_str(), bar.day, bar.days, bar.line), ("Conference", 1, 2, 0));
        let standup = rows.iter().find(|row| row.area == "dot" && row.title == "Standup").expect("a dot row");
        assert_eq!((standup.day, standup.top, standup.start_words.as_deref()), (2, 22, Some("09:30")), "under the bar");
        let lunch = rows.iter().find(|row| row.area == "dot" && row.title == "Lunch").expect("a dot row");
        assert_eq!((lunch.day, lunch.top), (0, 0), "a day with no bar starts at the top");
        assert!(lunch.states.iter().any(|state| state == "past"), "ended: its dot a ring");
        assert_eq!(standup.soft.len(), 2, "light and dark");
        assert_eq!(standup.soft[1].edge, "#5265c1", "the dark style's lifted colour");
        assert_eq!((standup.soft[0].edge.as_str(), standup.soft[0].fill), ("#273eb2", 220));
        // No room for a dot row: the day's timed events are counted.
        let mut tight = look(View::Month, day, &zone, &names);
        tight.month.room = 10.0;
        let rows = period_rows(&tight, &items);
        assert!(!rows.iter().any(|row| row.area == "dot" && row.kind == "event"));
        let more = rows.iter().find(|row| row.key.starts_with("more:dot:") && row.day == 2).expect("a count");
        assert_eq!((more.title.as_str(), more.count), ("1 more", 1));
    }

    /// Vivid fills an event with its colour only where the person chose it, and never an ended event, an invitation
    /// waiting for an answer or a Maybe, which keep Soft's look in both styles (DESIGN.md, "The calendar's colours").
    #[test]
    fn vivid_fills_only_what_vivid_draws_filled() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let wednesday = date(2026, 12, 30);
        let mut waiting = timed("Offsite", &zone, wednesday, (15, 0), (16, 0));
        waiting.occurrence.invited = Some(crate::calendar::Invited { answer: None });
        let items = [timed("Standup", &zone, wednesday, (9, 0), (9, 30)), timed("Review", &zone, wednesday, (14, 0), (15, 0)), waiting];
        let soft = period_rows(&look(View::Week, wednesday, &zone, &names), &items);
        assert!(soft.iter().all(|row| row.vivid.is_empty()), "Soft, the default, sends none");
        let vivid = Look { vivid: true, ..look(View::Week, wednesday, &zone, &names) };
        let rows = period_rows(&vivid, &items);
        let tile = |title: &str| rows.iter().find(|row| row.title == title && row.kind == "event").expect("a tile").clone();
        let review = tile("Review");
        assert_eq!(review.vivid.len(), 2, "light and dark");
        assert_eq!((review.vivid[0].fill.as_str(), review.vivid[0].text.as_str()), ("#273eb2", "white"));
        assert_eq!(review.vivid[1].fill, "#5265c1", "the dark style's lifted colour");
        assert!(tile("Standup").vivid.is_empty(), "ended at noon: Soft's paler fill");
        assert!(tile("Offsite").vivid.is_empty(), "an invitation not answered keeps its hatching");
    }

    /// Up Next's rows come only while it is on (D-0072), under the mini month: today's events not over, in the list's
    /// order, each with the key an event row has, its Join where the meeting has a link, and the list says when today
    /// holds nothing more. A declined or cancelled event is not in it.
    #[test]
    fn up_next_rows_are_the_lists_and_only_while_it_is_on() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let wednesday = date(2026, 12, 30);
        let mut meeting = timed("Review", &zone, wednesday, (14, 0), (15, 0));
        meeting.occurrence.link = Some("https://meet.proton.me/join/id".into());
        meeting.occurrence.location = Some(" Room 4 ".into());
        let mut declined_one = timed("Declined", &zone, wednesday, (15, 0), (16, 0));
        declined_one.occurrence.invited = Some(crate::calendar::Invited { answer: Some(Answer::No) });
        let mut cancelled = timed("Cancelled", &zone, wednesday, (16, 0), (17, 0));
        cancelled.occurrence.cancelled = true;
        let items = [timed("Standup", &zone, wednesday, (9, 0), (9, 30)), meeting, declined_one, cancelled];
        let now: jiff::Zoned = "2026-12-30T12:00:00[UTC]".parse().expect("a time");
        let off = period_rows(&look(View::Week, wednesday, &zone, &names), &items);
        assert!(off.iter().all(|row| !row.kind.starts_with("up-next")), "off by default");
        let on = Look { up_next: Some((up_next_candidates(&items, &zone), now.clone())), ..look(View::Week, wednesday, &zone, &names) };
        let rows = period_rows(&on, &items);
        let at = rows.iter().position(|row| row.kind == "up-next").expect("the list's head");
        assert_eq!(rows.iter().position(|row| row.kind == "mini"), Some(at + 2), "above the mini month, the head and its one event first");
        assert_eq!((rows[at].title.as_str(), rows[at].count, rows[at].detail.clone()), ("Up Next", 1, None));
        let row = &rows[at + 1];
        assert_eq!((row.kind.as_str(), row.title.as_str()), ("up-next-event", "Review"), "the standup is over, the declined and the cancelled are not listed");
        assert_eq!(row.detail.as_deref(), Some("14:00 to 15:00 · in 2 h"));
        assert_eq!(row.lines, ["Room 4"]);
        assert!(row.states.iter().any(|state| state == "next"));
        assert!(row.key.starts_with("e:up-next:0:") && item_key(&row.key) == items[1].key(&zone), "a key an event's commands take");
        let join = row.join.as_ref().expect("a meeting link, a Join");
        assert_eq!((join.title.as_str(), join.link.as_str(), join.prominent), ("Join Proton Meet", "https://meet.proton.me/join/id", false));
        // The Mac's View menu words its item from the head, by whether the list shows.
        assert_eq!(rows[0].lines.last().map(String::as_str), Some("Hide Up Next"));
        assert_eq!(off[0].lines.last().map(String::as_str), Some("Show Up Next"));
        // Nothing more today: the head says so.
        let late: jiff::Zoned = "2026-12-30T20:00:00[UTC]".parse().expect("a time");
        let done = Look { up_next: Some((up_next_candidates(&items, &zone), late)), ..look(View::Week, wednesday, &zone, &names) };
        let rows = period_rows(&done, &items);
        let head = rows.iter().find(|row| row.kind == "up-next").expect("the head");
        assert_eq!((head.count, head.detail.as_deref()), (0, Some("Nothing more today")));
        assert!(rows.iter().all(|row| row.kind != "up-next-event"));
    }

    /// Reminders are laid out among the events while they are on (D-0082): a timed one a pill in the hours beside the
    /// event at its time, a day's in the all-day row, each keyed `r:` with the reminder's ID, its list's colour, the
    /// ring's words and its states; a done one says so, one past its time not done is overdue. Month shows them as dots
    /// and bars as events; the Year counts events only.
    #[test]
    fn reminders_are_laid_out_among_the_events_while_on() {
        use cera_calendar::reminders::{Due, Priority, Reminder};
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let wednesday = date(2026, 12, 30);
        let items = [timed("Review", &zone, wednesday, (14, 0), (15, 0))];
        let at = |hour: i8| wednesday.at(hour, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
        let shown = |reminder: Reminder| crate::reminders::Shown { reminder, list: "Home".into(), colour: "#ff9500".into(), writable: true };
        let call = Reminder { id: "call".into(), list: "l".into(), title: "Call Anna".into(), due: Some(Due::Timed(at(14))), priority: Priority::High, ..Reminder::default() };
        let bins = Reminder { id: "bins".into(), list: "l".into(), title: "Bins".into(), due: Some(Due::Day(wednesday)), done: true, ..Reminder::default() };
        let now: jiff::Zoned = "2026-12-30T16:00:00[UTC]".parse().expect("a time");
        let off = period_rows(&look(View::Week, wednesday, &zone, &names), &items);
        assert!(off.iter().all(|row| row.kind != "reminder"), "none while off");
        let on = Look { reminders: Some(Reminding { shown: vec![shown(call), shown(bins)], now: now.clone() }), ..look(View::Week, wednesday, &zone, &names) };
        let rows = period_rows(&on, &items);
        let pill = rows.iter().find(|row| row.kind == "reminder" && row.area == "grid").expect("the timed one in the hours");
        assert_eq!((pill.title.as_str(), pill.start_words.as_deref(), pill.colour.as_deref()), ("!!! Call Anna", Some("14:00"), Some("#ff9500")));
        assert_eq!(reminder_id(&pill.key), Some("call"));
        assert_eq!(pill.labels, ["Mark as Completed"]);
        assert!(pill.states.iter().any(|state| state == "overdue"), "past its time and not done");
        let event = rows.iter().find(|row| row.kind == "event" && row.area == "grid").expect("the event");
        assert_eq!((pill.start, event.start), (14 * 60, 14 * 60));
        assert!(pill.width < 10_000 && event.width < 10_000 && pill.left != event.left, "side by side with the event at its time");
        let bar = rows.iter().find(|row| row.kind == "reminder" && row.area == "all-day").expect("the day's one in the all-day row");
        assert_eq!((reminder_id(&bar.key), bar.states.clone(), bar.labels.clone()), (Some("bins"), vec!["done".to_owned()], vec!["Mark as Not Completed".to_owned()]));
        assert_eq!(item_key(&event.key), items[0].key(&zone), "the events' keys unchanged");
        let month = Look { reminders: on.reminders.clone(), ..look(View::Month, wednesday, &zone, &names) };
        let rows = period_rows(&month, &items);
        assert!(rows.iter().any(|row| row.kind == "reminder" && row.area == "dot" && reminder_id(&row.key) == Some("call")));
        assert!(rows.iter().any(|row| row.kind == "reminder" && row.area == "month" && reminder_id(&row.key) == Some("bins")));
    }

    /// A Maybe's tile says "?" before its time, as GNOME's tile does (`invitee::maybe_time`), and a Yes's does not.
    #[test]
    fn a_maybe_tile_has_its_mark_before_its_time() {
        let zone = TimeZone::UTC;
        let names = DateNames::default();
        let monday = date(2026, 12, 28);
        let mut maybe = timed("Lunch", &zone, monday, (12, 30), (13, 30));
        maybe.occurrence.invited = Some(crate::calendar::Invited { answer: Some(Answer::Maybe) });
        let mut yes = timed("Review", &zone, monday, (9, 0), (10, 0));
        yes.occurrence.invited = Some(crate::calendar::Invited { answer: Some(Answer::Yes) });
        let rows = period_rows(&look(View::Week, monday, &zone, &names), &[maybe, yes]);
        let tile = |title: &str| rows.iter().find(|row| row.title == title && row.kind == "event").expect("a tile").clone();
        assert_eq!(tile("Lunch").start_words.as_deref(), Some("? 12:30"));
        assert_eq!(tile("Lunch").detail.as_deref(), Some("? 12:30\u{2013}13:30"));
        assert!(tile("Lunch").states.contains(&"maybe".to_owned()));
        assert_eq!(f64::from(tile("Lunch").soft[0].fill), (f64::from(tile("Review").soft[0].fill) * 0.5).round(), "a Maybe's fill is half a Yes's");
        assert_eq!(tile("Review").start_words.as_deref(), Some("09:00"));
    }

    #[test]
    fn an_events_words_say_its_states() {
        let zone = TimeZone::UTC;
        let mut item = timed("Lunch", &zone, date(2026, 12, 31), (12, 30), (13, 30));
        item.occurrence.invited = Some(crate::calendar::Invited { answer: None });
        item.occurrence.sending = true;
        assert_eq!(event_spoken(&item.occurrence, "Work", &zone, &clock, &DateNames::default()), "Lunch, 12:30 to 13:30, Work, invitation not answered, not yet at Proton");
        assert_eq!(more_spoken(date(2026, 12, 28), 1, &DateNames::default()), "1 more event on Monday 28 December");
        assert_eq!(day_spoken(date(2026, 12, 28), date(2026, 12, 29), &DateNames::default()), "Monday 28 December");
        item.occurrence.invited = Some(crate::calendar::Invited { answer: Some(Answer::Maybe) });
        item.occurrence.sending = false;
        assert_eq!(event_spoken(&item.occurrence, "Work", &zone, &clock, &DateNames::default()), "Lunch, 12:30 to 13:30, Work, you said maybe");
        assert!(maybe(&item.occurrence));
        item.occurrence.cancelled = true;
        assert!(!maybe(&item.occurrence), "a cancelled event has no answer to mark");
        assert_eq!(city_of("America/New_York"), "New York");
    }
}
