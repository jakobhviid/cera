//! What the tray and the menu bar item say (DESIGN.md, "The tray and the menu bar item"), for every platform: the menu's
//! lines in order, the icon's state and the status line, made from a [`Summary`] the app reads from the store. No
//! D-Bus and no toolkit here: GNOME serves the lines as a StatusNotifierItem's menu, the Mac as a `MenuBarExtra`.
//!
//! **Nothing here asks Proton.** The summary is made from what the core already holds (the Inbox's unread count in the
//! SDK's store, the calendar events the store holds for the ranges a window read), and a change to the store never
//! causes a fetch (ARCHITECTURE.md, "Using the SDK").

use jiff::Zoned;

use crate::calendar::{self, CalendarKind, EventOccurrence};
use crate::core::OpenAccount;
use crate::places::Kind;
use crate::mail::MailError;
use crate::preferences::UnreadCount;

/// How long before an event starts its Join is offered, and until it ends (DESIGN.md, "Join Meeting").
pub const JOIN_BEFORE_MINUTES: i64 = 10;

/// How many events of the rest of today the menu lists after the next.
pub const REST_OF_TODAY: usize = 3;

/// The longest status line the Background portal keeps (DESIGN.md).
pub const STATUS_LINE_LONGEST: usize = 96;

/// How long since a change log last answered before the menu, its poll held back, says its events are not updated:
/// the background's own interval, so a poll held back a moment after it answered says nothing.
pub const NOT_UPDATED_AFTER: std::time::Duration = crate::calendar::KEPT_INTERVAL;

/// One event the menu says: the person's own, from the store, not cancelled and not over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub title: String,
    pub start: Zoned,
    pub end: Zoned,
    /// An all-day event has no time of day to say and is never the next event.
    pub all_day: bool,
    /// Its meeting link, for Join (`cera_calendar::links`).
    pub link: Option<String>,
    /// Where it is kept: the account's key, the calendar and the event, which open it in the Calendar window (Mail's
    /// Next event row). Empty in a test's event that opens nothing.
    pub account: String,
    pub calendar_id: String,
    pub event_id: String,
}

/// An account that must sign in again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// The account's key (`Account::user_id`), what the sign-in is asked for.
    pub key: String,
    /// What the person calls it: its display name, or its address.
    pub name: String,
}

/// What the item says, as the app last read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Unread messages in the Inbox, over every account that is open.
    pub unread: u64,
    /// Unread messages in all mail (Proton's All Mail, which leaves out Spam and Trash), over every open account.
    pub unread_all: u64,
    /// Which of the two the icon counts (Preferences, General: Unread Count).
    pub count: UnreadCount,
    /// Of the Inbox's unread, the ones in accounts whose new mail notifies of nothing (Preferences, Notifications:
    /// None): counted in the menu, not in the icon's dot or count, which stand for unread mail that notifies (DESIGN.md).
    pub quiet_unread: u64,
    /// Of all mail's unread, the same: the ones in accounts whose new mail notifies of nothing.
    pub quiet_unread_all: u64,
    /// Invitations waiting for an answer.
    pub invitations: usize,
    /// The events from now to the end of tomorrow, soonest first (the app has dropped what is over).
    pub events: Vec<Event>,
    /// The calendar's background poll is held back for an account (offline, a metered connection, the request
    /// guard having stopped anything): the events are kept, and the menu says since when they are not updated.
    pub held: bool,
    /// When the change logs of the accounts held back last answered, the oldest of them; none when one has not since
    /// Cera started.
    pub updated: Option<jiff::Timestamp>,
    /// The accounts that must sign in again, in the order they were added.
    pub sign_in: Vec<SignIn>,
    /// Proton cannot be reached.
    pub offline: bool,
    /// Whether any account is signed in or waiting to sign in again; false on a first run, where the menu offers only
    /// the windows.
    pub has_accounts: bool,
}

/// What the menu asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Mail,
    Calendar,
    Contacts,
    /// The Inbox in the Mail window.
    Inbox,
    /// The Calendar window's Invitations row.
    Invitations,
    NewMessage,
    NewEvent,
    NewContact,
    /// The meeting link of an event, opened in the browser.
    Join(String),
    /// An event of the menu: its day in the Calendar window.
    Event(usize),
    /// "Tomorrow: 2 events": tomorrow in the Calendar window.
    Tomorrow,
    /// Sign the account with this key in again.
    SignIn(String),
    Preferences,
    Quit,
}

/// One line of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A grey line, saying what is.
    Text(String),
    Separator,
    Action(String, Command),
}

/// The state the icon shows, the most pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// The plain symbolic icon.
    None,
    /// Unread mail that notifies: a dot.
    Unread,
    /// An account must sign in again: the family's exclamation mark.
    SignIn,
    /// Proton cannot be reached: the icon faded.
    Offline,
}

impl Badge {
    /// The suffix of the icon's name, none for the plain icon.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Badge::None => None,
            Badge::Unread => Some("unread"),
            Badge::SignIn => Some("sign-in"),
            Badge::Offline => Some("offline"),
        }
    }
}

/// How a time of day is written, as the platform's clock writes it ("14:05" or "2:05 PM").
pub type Clock<'a> = &'a dyn Fn(&Zoned) -> String;

/// Whether Join is on offer for an event at `now`: from ten minutes before it starts until it ends.
pub fn join_open(event: &Event, now: &Zoned) -> bool {
    event.link.is_some() && !event.all_day && now.timestamp().as_second() + JOIN_BEFORE_MINUTES * 60 >= event.start.timestamp().as_second() && now.timestamp() < event.end.timestamp()
}

/// "in 12 min", "in 2 h", "in 1 h 30 min", or "now" once it has begun.
pub fn in_words(start: &Zoned, now: &Zoned) -> String {
    let minutes = (start.timestamp().as_second() - now.timestamp().as_second()).div_euclid(60);
    match minutes {
        ..=0 => "now".into(),
        1..=59 => format!("in {minutes} min"),
        _ if minutes % 60 == 0 => format!("in {} h", minutes / 60),
        _ => format!("in {} h {} min", minutes / 60, minutes % 60),
    }
}

/// "Design review, 14:00 to 15:00, in 12 min": the next event, as the menu says it. Later events of the day say no
/// countdown.
fn event_words(event: &Event, now: &Zoned, clock: Clock<'_>, countdown: bool) -> String {
    if event.all_day {
        return format!("{}, all day", event.title);
    }
    let times = format!("{} to {}", clock(&event.start), clock(&event.end));
    if countdown { format!("{}, {times}, {}", event.title, in_words(&event.start, now)) } else { format!("{}, {times}", event.title) }
}

/// The events of today still to come (those of the summary that start today, or began and are not over), and how many
/// start tomorrow.
fn split_days<'a>(events: &'a [Event], now: &Zoned) -> (Vec<&'a Event>, usize) {
    let today = now.date();
    let mut later = Vec::new();
    let mut tomorrow = 0;
    for event in events {
        let first_day = event.start.with_time_zone(now.time_zone().clone()).date();
        if first_day <= today {
            later.push(event);
        } else if first_day == today.tomorrow().unwrap_or(today) {
            tomorrow += 1;
        }
    }
    // Timed events first, as a day's list reads, all-day ones after.
    later.sort_by_key(|event| (event.all_day, event.start.timestamp()));
    (later, tomorrow)
}

/// "Tomorrow: 1 event", "Tomorrow: 2 events".
fn tomorrow_words(count: usize) -> String {
    if count == 1 { "Tomorrow: 1 event".into() } else { format!("Tomorrow: {count} events") }
}

/// "Not updated since 14:05", "Not updated since yesterday, 14:05", "Not updated since 26 December", or "Not
/// updated" when no change log has answered since Cera started: what the menu says, dimmed, under events it keeps
/// while the poll is held back.
pub fn not_updated_words(updated: Option<jiff::Timestamp>, now: &Zoned, clock: Clock<'_>) -> String {
    let Some(updated) = updated else { return "Not updated".into() };
    let updated = updated.to_zoned(now.time_zone().clone());
    let today = now.date();
    if updated.date() == today {
        format!("Not updated since {}", clock(&updated))
    } else if today.yesterday().is_ok_and(|yesterday| updated.date() == yesterday) {
        format!("Not updated since yesterday, {}", clock(&updated))
    } else {
        format!("Not updated since {}", updated.strftime("%-d %B"))
    }
}

/// "Inbox: 12 Unread", or "Inbox" with none.
pub fn inbox_words(unread: u64) -> String {
    if unread == 0 { "Inbox".into() } else { format!("Inbox: {unread} Unread") }
}

/// "Invitations (2)…".
pub fn invitations_words(count: usize) -> String {
    format!("Invitations ({count})…")
}

/// "Jane Doe Must Sign In Again…".
pub fn sign_in_words(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() { "Must Sign In Again…".to_owned() } else { format!("{name} Must Sign In Again…") }
}

impl Summary {
    /// Takes the calendar's part of `readings`: their events, soonest first, their invitations, and whether a poll is
    /// held back, with the oldest last answer of those held.
    pub fn take_calendar(&mut self, readings: &[Reading]) {
        self.events = readings.iter().flat_map(|reading| reading.events.iter().cloned()).collect();
        self.events.sort_by_key(|event| (event.start.timestamp(), event.title.clone()));
        self.invitations = readings.iter().map(|reading| reading.invitations).sum();
        let held: Vec<_> = readings.iter().filter(|reading| reading.calendar_held).collect();
        self.held = !held.is_empty();
        self.updated = if held.iter().any(|reading| reading.calendar_updated.is_none()) {
            None
        } else {
            held.iter().filter_map(|reading| reading.calendar_updated).min()
        };
    }

    /// What the menu says under its events while they are not being updated: a poll held back, and no answer for
    /// [`NOT_UPDATED_AFTER`].
    pub fn not_updated(&self, now: &Zoned, clock: Clock<'_>) -> Option<String> {
        let recent = self.updated.is_some_and(|updated| {
            now.timestamp().duration_since(updated) < jiff::SignedDuration::try_from(NOT_UPDATED_AFTER).unwrap_or(jiff::SignedDuration::MAX)
        });
        (self.held && !recent).then(|| not_updated_words(self.updated, now, clock))
    }

    /// The unread mail the icon counts, by the setting: the Inbox's, all mail's (never fewer than the Inbox's), or none,
    /// less what is in accounts whose new mail notifies of nothing.
    pub fn counted(&self) -> u64 {
        match self.count {
            UnreadCount::InboxOnly => self.unread.saturating_sub(self.quiet_unread),
            UnreadCount::AllUnread => self.unread_all.max(self.unread).saturating_sub(self.quiet_unread_all.max(self.quiet_unread)),
            UnreadCount::NoCount => 0,
        }
    }

    /// The state the icon shows: an account to sign in again, then unread mail, then Proton out of reach.
    pub fn badge(&self) -> Badge {
        if !self.sign_in.is_empty() {
            Badge::SignIn
        } else if self.counted() > 0 {
            Badge::Unread
        } else if self.offline {
            Badge::Offline
        } else {
            Badge::None
        }
    }

    /// The next event: the first timed event of today not over, which the menu says with a countdown.
    fn next<'a>(&'a self, now: &Zoned) -> Option<&'a Event> {
        split_days(&self.events, now).0.into_iter().find(|event| !event.all_day)
    }

    /// The Next event row of Mail's sidebar (DESIGN.md, "The sidebar"): the first timed event not over, today's or,
    /// with none left today, the first of tomorrow, in a line ("Next: Design review, 14:00"; begun, "Now: Design
    /// review, until 15:00"; tomorrow's, "Next: Standup, tomorrow 09:00"), and the event it opens. None while there is
    /// no such event: the row is not shown. It reads what the tray read, so it asks Proton nothing.
    pub fn next_row(&self, now: &Zoned, clock: Clock<'_>) -> Option<NextRow> {
        let timed = |event: &&Event| !event.all_day && event.end.timestamp() > now.timestamp();
        let today = now.date();
        let tomorrow = today.tomorrow().unwrap_or(today);
        let day_of = |event: &Event| event.start.with_time_zone(now.time_zone().clone()).date();
        let mut events: Vec<&Event> = self.events.iter().filter(timed).collect();
        events.sort_by_key(|event| event.start.timestamp());
        let event = events.iter().copied().find(|event| day_of(event) <= today).or_else(|| events.iter().copied().find(|event| day_of(event) == tomorrow))?;
        // The times are the person's own, as the Calendar window draws them, whatever zone the event was made in.
        let mine = |time: &Zoned| clock(&time.with_time_zone(now.time_zone().clone()));
        let (lead, when) = if event.start.timestamp() <= now.timestamp() {
            ("Now", format!("until {}", mine(&event.end)))
        } else if day_of(event) > today {
            ("Next", format!("tomorrow {}", mine(&event.start)))
        } else {
            ("Next", mine(&event.start))
        };
        Some(NextRow { words: format!("{lead}: {}, {when}", event.title), lead, when, event: event.clone() })
    }

    /// Every line of the menu, in order (DESIGN.md): the next event with its Join, the rest of today and tomorrow,
    /// and, dimmed, since when they are not updated while the poll is held back; invitations and the Inbox; New Message, New Event, New Contact; each account that must sign in again; the three
    /// windows; Preferences…, Quit Cera.
    pub fn lines(&self, now: &Zoned, clock: Clock<'_>) -> Vec<Line> {
        let mut lines = Vec::new();
        let (today, tomorrow) = split_days(&self.events, now);
        let next = today.iter().position(|event| !event.all_day);
        let mut shown = 0;
        if let Some(next) = next {
            let event = today[next];
            lines.push(Line::Action(event_words(event, now, clock, true), Command::Event(index_of(&self.events, event))));
            if join_open(event, now)
                && let Some(link) = &event.link
            {
                lines.push(Line::Action("Join Meeting".into(), Command::Join(link.clone())));
            }
            shown += 1;
        }
        for event in today.iter().enumerate().filter(|(index, _)| Some(*index) != next).map(|(_, event)| event).take(REST_OF_TODAY) {
            lines.push(Line::Action(event_words(event, now, clock, false), Command::Event(index_of(&self.events, event))));
            shown += 1;
        }
        if tomorrow > 0 {
            lines.push(Line::Action(tomorrow_words(tomorrow), Command::Tomorrow));
            shown += 1;
        }
        if shown > 0 {
            if let Some(words) = self.not_updated(now, clock) {
                lines.push(Line::Text(words));
            }
            lines.push(Line::Separator);
        }
        if self.has_accounts {
            if self.invitations > 0 {
                lines.push(Line::Action(invitations_words(self.invitations), Command::Invitations));
            }
            lines.push(Line::Action(inbox_words(self.unread), Command::Inbox));
            lines.push(Line::Separator);
            lines.push(Line::Action("New Message".into(), Command::NewMessage));
            lines.push(Line::Action("New Event".into(), Command::NewEvent));
            lines.push(Line::Action("New Contact".into(), Command::NewContact));
            lines.push(Line::Separator);
        }
        if !self.sign_in.is_empty() {
            for account in &self.sign_in {
                lines.push(Line::Action(sign_in_words(&account.name), Command::SignIn(account.key.clone())));
            }
            lines.push(Line::Separator);
        }
        lines.push(Line::Action("Mail".into(), Command::Mail));
        lines.push(Line::Action("Calendar".into(), Command::Calendar));
        lines.push(Line::Action("Contacts".into(), Command::Contacts));
        lines.push(Line::Separator);
        lines.push(Line::Action("Preferences…".into(), Command::Preferences));
        lines.push(Line::Action("Quit Cera".into(), Command::Quit));
        lines
    }

    /// The status line, under the app's name in a tooltip and in quick settings (the Background portal): "3 unread ·
    /// Next: Design review at 14:00". At most [`STATUS_LINE_LONGEST`] characters; empty when there is nothing to say.
    pub fn status_line(&self, now: &Zoned, clock: Clock<'_>) -> String {
        let mut parts = Vec::new();
        if let Some(account) = self.sign_in.first() {
            parts.push(format!("{} must sign in again", account.name));
        }
        if self.counted() > 0 {
            parts.push(format!("{} unread", self.counted()));
        }
        if let Some(event) = self.next(now) {
            parts.push(format!("Next: {} at {}", event.title, clock(&event.start)));
        }
        if parts.is_empty() && self.offline {
            parts.push("Offline".into());
        }
        let line = parts.join(" · ");
        if line.chars().count() <= STATUS_LINE_LONGEST {
            return line;
        }
        let cut: String = line.chars().take(STATUS_LINE_LONGEST - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Where `event` is in `events`, by its place: the menu's `Event(n)` names it for the app.
fn index_of(events: &[Event], event: &Event) -> usize {
    events.iter().position(|known| std::ptr::eq(known, event)).unwrap_or(0)
}

/// What one account contributes to a [`Summary`], read from the store alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub unread: u64,
    /// All mail's unread count, the Inbox's when the account has no All Mail place.
    pub unread_all: u64,
    /// The account's new mail notifies (its notification settings, `cera_core::notify::Choices`).
    pub notifies: bool,
    pub invitations: usize,
    pub events: Vec<Event>,
    /// The SDK's network monitor says Proton cannot be reached (the monitor's own state, no request).
    pub offline: bool,
    /// The calendar's background poll is held back now ([`OpenAccount::calendar_held`]).
    pub calendar_held: bool,
    /// When a change log of the account last answered ([`OpenAccount::calendar_updated`]).
    pub calendar_updated: Option<jiff::Timestamp>,
}

/// What Mail's sidebar says of the next event, and which event it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextRow {
    /// The whole line: "Next: Design review, 14:00".
    pub words: String,
    /// Its parts, for a row too narrow for the line: the title is what a window cuts, never the time. `lead` is "Next"
    /// or "Now"; `when` is "14:00", "tomorrow 09:00" or "until 15:00".
    pub lead: &'static str,
    pub when: String,
    pub event: Event,
}

/// How far ahead the menu looks for events: to the end of tomorrow.
const DAYS_AHEAD: i64 = 2;

impl OpenAccount {
    /// What the tray says of this account, from what the core already holds: the Inbox's unread count in the SDK's
    /// store, and the events and invitations of the person's own calendars that the store holds for the ranges a
    /// window has read (`loaded_occurrences`). **It sends no request to Proton** (`tests/core/guard.rs`): a change to
    /// the store rings a watch and the tray reads again, it never fetches. A calendar no window has read says no
    /// events, so before the Calendar window has been opened the menu has none.
    pub async fn tray_reading(&self, now: &Zoned) -> Result<Reading, MailError> {
        let places = self.places().await?;
        let unread = places.system.iter().find(|place| place.kind == Kind::Inbox).map_or(0, |place| place.count);
        let unread_all = places.system.iter().find(|place| place.kind == Kind::AllMail).map_or(unread, |place| place.count).max(unread);
        let own: Vec<_> = self.kept_calendars().await.into_iter().filter(|calendar| calendar.kind == CalendarKind::Mine && calendar.shown_at_proton).collect();
        let loaded = self.loaded_occurrences(&own, now.time_zone()).await?;
        let end = now.start_of_day().and_then(|day| day.checked_add(jiff::Span::new().days(DAYS_AHEAD))).unwrap_or_else(|_| now.clone());
        let mut invitations = std::collections::HashSet::new();
        let mut events = Vec::new();
        for found in loaded.occurrences {
            if calendar::waiting(&found, now) {
                invitations.insert((found.calendar_id.clone(), found.event_id.clone()));
            }
            if let Some(event) = event_of(&found, now, &end, &self.user_id) {
                events.push(event);
            }
        }
        events.sort_by_key(|event| (event.start.timestamp(), event.title.clone()));
        let offline = {
            use mail_core_api::connection_status::ConnectionStatus;
            self.context().network_monitor_service().combined_status() != ConnectionStatus::Online
        };
        let notifies = self.notification_choices().await?.new_mail != crate::notify::NewMail::None;
        Ok(Reading {
            unread,
            unread_all,
            notifies,
            invitations: invitations.len(),
            events,
            offline,
            calendar_held: self.calendar_held(),
            calendar_updated: self.calendar_updated(),
        })
    }
}

/// An occurrence as the menu says it, none when it is cancelled, over, declined or starts after `end`.
fn event_of(found: &EventOccurrence, now: &Zoned, end: &Zoned, account: &str) -> Option<Event> {
    use cera_calendar::recurrence::When;
    use crate::invitations::Answer;
    if found.cancelled || found.invited.is_some_and(|invited| invited.answer == Some(Answer::No)) {
        return None;
    }
    let (start, stop, all_day) = match &found.occurrence.when {
        When::Timed { start, end } => (start.clone(), end.clone(), false),
        When::AllDay { first, last } => {
            let zone = now.time_zone().clone();
            let start = first.to_zoned(zone.clone()).ok()?;
            let stop = last.tomorrow().ok()?.to_zoned(zone).ok()?;
            (start, stop, true)
        }
    };
    if stop.timestamp() <= now.timestamp() || start.timestamp() >= end.timestamp() {
        return None;
    }
    Some(Event {
        title: found.summary.clone(),
        start,
        end: stop,
        all_day,
        link: found.link.clone(),
        account: account.to_owned(),
        calendar_id: found.calendar_id.clone(),
        event_id: found.event_id.clone(),
    })
}

/// The icon's name for a badge: `dev.hviid.Cera-symbolic`, or with the badge `dev.hviid.Cera-unread-symbolic`; in
/// colour (Preferences, General: Colour Icon) `dev.hviid.Cera-tray` and `dev.hviid.Cera-tray-unread`.
pub fn icon_name(app_id: &str, badge: Badge, colour: bool) -> String {
    match (badge.name(), colour) {
        (Some(state), false) => format!("{app_id}-{state}-symbolic"),
        (None, false) => format!("{app_id}-symbolic"),
        (Some(state), true) => format!("{app_id}-tray-{state}"),
        (None, true) => format!("{app_id}-tray"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Zoned {
        format!("2027-01-12T{time}[Europe/Copenhagen]").parse().expect("a time")
    }

    fn zoned(time: &str) -> Zoned {
        time.parse().expect("a time")
    }

    fn clock(time: &Zoned) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn event(title: &str, start: &str, end: &str) -> Event {
        Event { title: title.into(), start: at(start), end: at(end), all_day: false, link: None, account: String::new(), calendar_id: String::new(), event_id: String::new() }
    }

    fn summary() -> Summary {
        Summary { has_accounts: true, ..Summary::default() }
    }

    fn texts(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                Line::Text(text) | Line::Action(text, _) => text.clone(),
                Line::Separator => "-".into(),
            })
            .collect()
    }

    #[test]
    fn the_menu_is_designs_from_top_to_bottom() {
        let now = at("13:50");
        let mut meeting = event("Design review", "14:00:00", "15:00:00");
        meeting.link = Some("https://meet.proton.me/join/id-a#pwd-b".into());
        let tomorrow = Event { start: "2027-01-13T09:00:00[Europe/Copenhagen]".parse().unwrap(), end: "2027-01-13T10:00:00[Europe/Copenhagen]".parse().unwrap(), ..event("Standup", "09:00:00", "10:00:00") };
        let all = Summary {
            unread: 12,
            invitations: 2,
            events: vec![meeting, event("Dentist", "16:00:00", "16:30:00"), event("Gym", "18:00:00", "19:00:00"), tomorrow.clone(), tomorrow],
            sign_in: vec![SignIn { key: "u1".into(), name: "Jane Doe".into() }],
            ..summary()
        };
        assert_eq!(
            texts(&all.lines(&now, &clock)),
            [
                "Design review, 14:00 to 15:00, in 10 min",
                "Join Meeting",
                "Dentist, 16:00 to 16:30",
                "Gym, 18:00 to 19:00",
                "Tomorrow: 2 events",
                "-",
                "Invitations (2)…",
                "Inbox: 12 Unread",
                "-",
                "New Message",
                "New Event",
                "New Contact",
                "-",
                "Jane Doe Must Sign In Again…",
                "-",
                "Mail",
                "Calendar",
                "Contacts",
                "-",
                "Preferences…",
                "Quit Cera",
            ]
        );
        let lines = all.lines(&now, &clock);
        assert_eq!(lines.last(), Some(&Line::Action("Quit Cera".into(), Command::Quit)), "Quit at the foot");
        assert!(lines.contains(&Line::Action("Join Meeting".into(), Command::Join("https://meet.proton.me/join/id-a#pwd-b".into()))));
        assert!(lines.contains(&Line::Action("Jane Doe Must Sign In Again…".into(), Command::SignIn("u1".into()))));
    }

    #[test]
    fn a_quiet_day_has_only_what_is_there() {
        let lines = texts(&summary().lines(&at("09:00"), &clock));
        assert_eq!(lines[..2], ["Inbox", "-"], "no events, no invitations, none unread");
        assert!(!lines.iter().any(|line| line.contains("Sign In")), "no account to sign in again");
        let first_run = texts(&Summary::default().lines(&at("09:00"), &clock));
        assert_eq!(first_run, ["Mail", "Calendar", "Contacts", "-", "Preferences…", "Quit Cera"], "no account, no mail or event to make");
    }

    #[test]
    fn join_is_offered_from_ten_minutes_before_until_the_end() {
        let mut meeting = event("Call", "14:00:00", "15:00:00");
        meeting.link = Some("https://meet.proton.me/x".into());
        assert!(!join_open(&meeting, &at("13:49")));
        assert!(join_open(&meeting, &at("13:50")));
        assert!(join_open(&meeting, &at("14:30")));
        assert!(!join_open(&meeting, &at("15:00")), "over");
        meeting.link = None;
        assert!(!join_open(&meeting, &at("14:30")), "no link, no Join");
        let with_link = Summary { events: vec![Event { link: Some("https://meet.proton.me/x".into()), ..event("Call", "14:00:00", "15:00:00") }], ..summary() };
        assert!(!texts(&with_link.lines(&at("13:30"), &clock)).contains(&"Join Meeting".to_string()), "too early");
        assert!(texts(&with_link.lines(&at("13:55"), &clock)).contains(&"Join Meeting".to_string()));
    }

    #[test]
    fn the_countdown_is_in_minutes_then_hours_and_now_once_begun() {
        let start = at("14:00");
        assert_eq!(in_words(&start, &at("13:48")), "in 12 min");
        assert_eq!(in_words(&start, &at("13:59:30")), "now", "under a minute");
        assert_eq!(in_words(&start, &at("14:10")), "now");
        assert_eq!(in_words(&start, &at("12:00")), "in 2 h");
        assert_eq!(in_words(&start, &at("12:30")), "in 1 h 30 min");
    }

    #[test]
    fn the_rest_of_today_is_three_and_an_all_day_event_is_never_the_next() {
        let all_day = Event { all_day: true, ..event("Holiday", "00:00:00", "23:59:59") };
        let events = vec![all_day, event("A", "10:00:00", "11:00:00"), event("B", "11:00:00", "12:00:00"), event("C", "12:00:00", "13:00:00"), event("D", "13:00:00", "14:00:00"), event("E", "14:00:00", "15:00:00")];
        let lines = texts(&Summary { events, ..summary() }.lines(&at("09:00"), &clock));
        assert_eq!(lines[..5], ["A, 10:00 to 11:00, in 1 h", "B, 11:00 to 12:00", "C, 12:00 to 13:00", "D, 13:00 to 14:00", "-"], "the next, then three, E left out");
        assert!(!lines.contains(&"Holiday, all day".to_string()), "past the three listed");
        let only_all_day = texts(&Summary { events: vec![Event { all_day: true, ..event("Holiday", "00:00:00", "23:59:59") }], ..summary() }.lines(&at("09:00"), &clock));
        assert_eq!(only_all_day[0], "Holiday, all day");
    }

    #[test]
    fn the_icon_shows_the_most_pressing_state() {
        let id = "dev.hviid.Cera";
        assert_eq!(icon_name(id, summary().badge(), false), "dev.hviid.Cera-symbolic");
        let offline = Summary { offline: true, ..summary() };
        assert_eq!(icon_name(id, offline.badge(), false), "dev.hviid.Cera-offline-symbolic");
        let unread = Summary { unread: 3, ..offline.clone() };
        assert_eq!(icon_name(id, unread.badge(), false), "dev.hviid.Cera-unread-symbolic", "unread mail first, offline or not");
        let sign_in = Summary { sign_in: vec![SignIn { key: "k".into(), name: "Jane".into() }], ..unread };
        assert_eq!(icon_name(id, sign_in.badge(), false), "dev.hviid.Cera-sign-in-symbolic", "an account to sign in again before all");
    }

    #[test]
    fn the_status_line_is_short_and_says_unread_and_next() {
        let now = at("13:00");
        let both = Summary { unread: 3, events: vec![event("Design review", "14:00:00", "15:00:00")], ..summary() };
        assert_eq!(both.status_line(&now, &clock), "3 unread · Next: Design review at 14:00");
        assert_eq!(Summary { unread: 1, ..summary() }.status_line(&now, &clock), "1 unread");
        assert_eq!(summary().status_line(&now, &clock), "");
        assert_eq!(Summary { offline: true, ..summary() }.status_line(&now, &clock), "Offline");
        let long = Summary { unread: 3, events: vec![event(&"A long title ".repeat(12), "14:00:00", "15:00:00")], ..summary() };
        let line = long.status_line(&now, &clock);
        assert!(line.chars().count() <= STATUS_LINE_LONGEST && line.ends_with('…'), "{line}");
    }

    #[test]
    fn a_menu_event_names_its_place_in_the_summary() {
        let events = vec![event("Later", "16:00:00", "17:00:00"), event("Sooner", "14:00:00", "15:00:00")];
        let lines = Summary { events, ..summary() }.lines(&at("13:00"), &clock);
        assert_eq!(lines[0], Line::Action("Sooner, 14:00 to 15:00, in 1 h".into(), Command::Event(1)));
        assert_eq!(lines[1], Line::Action("Later, 16:00 to 17:00".into(), Command::Event(0)));
    }

    #[test]
    fn join_boundaries_and_exclusions_match_the_promise() {
        let mut meeting = event("Call", "14:00:00", "15:00:00");
        meeting.link = Some("https://meet.proton.me/x".into());
        assert!(join_open(&meeting, &at("13:50:00")), "exactly ten minutes before");
        assert!(!join_open(&meeting, &at("13:49:59")), "one second too early");
        assert!(join_open(&meeting, &at("14:59:59")), "until the end");
        assert!(!join_open(&meeting, &at("15:00:00")), "closed at the end");
        let all_day = Event { all_day: true, link: Some("https://meet.proton.me/x".into()), ..event("Call", "14:00:00", "15:00:00") };
        assert!(!join_open(&all_day, &at("14:30:00")), "all day has no Join");
        let no_link = Event { link: None, ..event("Call", "14:00:00", "15:00:00") };
        assert!(!join_open(&no_link, &at("14:30:00")), "no meeting link");
    }

    #[test]
    fn the_countdown_reads_minutes_hours_tomorrow_and_the_day_after() {
        let start = at("14:05");
        assert_eq!(in_words(&start, &at("14:00")), "in 5 min");
        assert_eq!(in_words(&start, &at("13:05")), "in 1 h");
        let tomorrow = zoned("2027-01-13T14:05:00[Europe/Copenhagen]");
        assert_eq!(in_words(&tomorrow, &at("14:05")), "in 24 h");
        let day_after = zoned("2027-01-14T14:05:00[Europe/Copenhagen]");
        assert_eq!(in_words(&day_after, &at("14:05")), "in 48 h");
    }

    #[test]
    fn the_countdown_crosses_midnight_dst_and_started_events() {
        let midnight = zoned("2027-01-13T00:05:00[Europe/Copenhagen]");
        assert_eq!(in_words(&midnight, &at("23:50")), "in 15 min");
        let dst_start = zoned("2027-03-28T03:00:00+02:00[Europe/Copenhagen]");
        let dst_now = zoned("2027-03-28T01:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(in_words(&dst_start, &dst_now), "in 1 h", "elapsed time across the spring change");
        let started = at("14:00");
        assert_eq!(in_words(&started, &started), "now");
        assert_eq!(in_words(&started, &at("14:00:01")), "now");
    }

    #[test]
    fn inbox_and_invitation_words_cover_counts() {
        assert_eq!(inbox_words(0), "Inbox");
        assert_eq!(inbox_words(1), "Inbox: 1 Unread");
        assert_eq!(inbox_words(2), "Inbox: 2 Unread");
        assert_eq!(inbox_words(999), "Inbox: 999 Unread");
        assert_eq!(inbox_words(1000), "Inbox: 1000 Unread");
        assert_eq!(inbox_words(u64::MAX), "Inbox: 18446744073709551615 Unread");
        assert_eq!(invitations_words(0), "Invitations (0)…");
        assert_eq!(invitations_words(1), "Invitations (1)…");
        assert_eq!(invitations_words(2), "Invitations (2)…");
    }

    #[test]
    fn sign_in_words_keep_a_long_name() {
        let name = "Alexandra Longname ".repeat(8);
        assert_eq!(sign_in_words(&name), format!("{} Must Sign In Again…", name.trim()), "spaces around a name are not doubled");
    }

    #[test]
    fn sign_in_words_with_an_empty_name() {
        assert_eq!(sign_in_words(""), "Must Sign In Again…");
    }

    #[test]
    fn badge_priority_covers_every_combination() {
        let cases = [
            (false, false, false, Badge::None),
            (false, false, true, Badge::Offline),
            (false, true, false, Badge::Unread),
            (false, true, true, Badge::Unread),
            (true, false, false, Badge::SignIn),
            (true, false, true, Badge::SignIn),
            (true, true, false, Badge::SignIn),
            (true, true, true, Badge::SignIn),
        ];
        for (needs_sign_in, unread, offline, expected) in cases {
            let state = Summary {
                unread: if unread { 1 } else { 0 },
                sign_in: if needs_sign_in { vec![SignIn { key: "k".into(), name: "Jane".into() }] } else { Vec::new() },
                offline,
                ..summary()
            };
            assert_eq!(state.badge(), expected, "sign_in={needs_sign_in}, unread={unread}, offline={offline}");
        }
    }

    #[test]
    fn unread_mail_that_does_not_notify_leaves_the_icon_plain() {
        let quiet = Summary { unread: 3, quiet_unread: 3, ..summary() };
        assert_eq!(quiet.badge(), Badge::None);
        assert_eq!(texts(&quiet.lines(&at("09:00"), &clock))[0], "Inbox: 3 Unread", "the menu still counts it");
        assert_eq!(Summary { unread: 4, quiet_unread: 3, ..summary() }.badge(), Badge::Unread);
        // The same under All Unread: the icon's count and the dot leave out the quiet account's mail in every scope.
        let all = Summary { unread: 3, unread_all: 9, quiet_unread: 3, quiet_unread_all: 9, count: UnreadCount::AllUnread, ..summary() };
        assert_eq!((all.counted(), all.badge()), (0, Badge::None));
        let mixed = Summary { unread: 5, unread_all: 12, quiet_unread: 3, quiet_unread_all: 9, count: UnreadCount::AllUnread, ..summary() };
        assert_eq!((mixed.counted(), mixed.badge()), (3, Badge::Unread));
    }

    #[test]
    fn icon_names_cover_every_badge() {
        let cases = [
            (Badge::None, "dev.hviid.Cera-symbolic"),
            (Badge::Unread, "dev.hviid.Cera-unread-symbolic"),
            (Badge::SignIn, "dev.hviid.Cera-sign-in-symbolic"),
            (Badge::Offline, "dev.hviid.Cera-offline-symbolic"),
        ];
        for (badge, expected) in cases {
            assert_eq!(icon_name("dev.hviid.Cera", badge, false), expected);
        }
    }

    #[test]
    fn the_colour_icons_are_named_by_their_badge_too() {
        let cases = [
            (Badge::None, "dev.hviid.Cera-tray"),
            (Badge::Unread, "dev.hviid.Cera-tray-unread"),
            (Badge::SignIn, "dev.hviid.Cera-tray-sign-in"),
            (Badge::Offline, "dev.hviid.Cera-tray-offline"),
        ];
        for (badge, expected) in cases {
            assert_eq!(icon_name("dev.hviid.Cera", badge, true), expected);
        }
    }

    #[test]
    fn the_unread_count_the_icon_shows_follows_the_setting() {
        let many = Summary { unread: 3, unread_all: 20, ..summary() };
        assert_eq!(many.count, UnreadCount::InboxOnly, "the Inbox's, by default");
        assert_eq!((many.counted(), many.badge()), (3, Badge::Unread));
        assert_eq!(many.status_line(&at("13:00"), &clock), "3 unread");
        let all = Summary { count: UnreadCount::AllUnread, ..many.clone() };
        assert_eq!(all.counted(), 20);
        assert_eq!(all.status_line(&at("13:00"), &clock), "20 unread");
        // Unread mail outside the Inbox alone makes the dot only when all mail is counted.
        let elsewhere = Summary { unread: 0, unread_all: 4, ..summary() };
        assert_eq!(elsewhere.badge(), Badge::None, "the Inbox is read");
        assert_eq!(Summary { count: UnreadCount::AllUnread, ..elsewhere.clone() }.badge(), Badge::Unread);
        // All mail never counts fewer than the Inbox (a store that has not caught up with an All Mail place).
        assert_eq!(Summary { unread: 5, unread_all: 2, count: UnreadCount::AllUnread, ..summary() }.counted(), 5);
        // None: no dot and no count, yet an account to sign in again still shows, and the Inbox line still says its own.
        let none = Summary { count: UnreadCount::NoCount, ..many.clone() };
        assert_eq!((none.counted(), none.badge()), (0, Badge::None));
        assert_eq!(none.status_line(&at("13:00"), &clock), "");
        assert!(texts(&none.lines(&at("13:00"), &clock)).contains(&"Inbox: 3 Unread".to_string()), "the menu's line names the Inbox");
        let offline = Summary { offline: true, ..none };
        assert_eq!(offline.badge(), Badge::Offline, "with nothing counted, offline shows");
    }

    #[test]
    fn the_status_line_cuts_a_long_title_to_96_characters() {
        let title = "Design review ".to_string() + &"x".repeat(200);
        let line = Summary { events: vec![event(&title, "14:00:00", "15:00:00")], ..summary() }.status_line(&at("13:00"), &clock);
        assert_eq!(line, format!("Next: Design review {}…", "x".repeat(75)));
        assert_eq!(line.chars().count(), STATUS_LINE_LONGEST);
    }

    #[test]
    fn the_status_line_cuts_multibyte_titles_on_character_boundaries() {
        let title = "æøå🙂".repeat(100);
        let line = Summary { events: vec![event(&title, "14:00:00", "15:00:00")], ..summary() }.status_line(&at("13:00"), &clock);
        let expected = format!("Next: {}æ…", "æøå🙂".repeat(22));
        assert_eq!(line, expected, "the cut follows characters, not bytes");
        assert_eq!(line.chars().count(), STATUS_LINE_LONGEST);
        assert!(line.is_char_boundary(line.len() - '…'.len_utf8()));
    }

    #[test]
    fn menu_lines_keep_account_sections_in_order() {
        let now = at("09:00");
        assert_eq!(texts(&Summary::default().lines(&now, &clock)), ["Mail", "Calendar", "Contacts", "-", "Preferences…", "Quit Cera"]);
        assert_eq!(
            texts(&summary().lines(&now, &clock)),
            ["Inbox", "-", "New Message", "New Event", "New Contact", "-", "Mail", "Calendar", "Contacts", "-", "Preferences…", "Quit Cera"]
        );
        let needs_sign_in = Summary { sign_in: vec![SignIn { key: "u1".into(), name: "Jane Doe".into() }], ..summary() };
        assert_eq!(
            texts(&needs_sign_in.lines(&now, &clock)),
            ["Inbox", "-", "New Message", "New Event", "New Contact", "-", "Jane Doe Must Sign In Again…", "-", "Mail", "Calendar", "Contacts", "-", "Preferences…", "Quit Cera"]
        );
    }

    fn reading(events: Vec<Event>, held: bool, updated: Option<&str>) -> Reading {
        Reading { events, calendar_held: held, calendar_updated: updated.map(|time| at(time).timestamp()), ..Reading::default() }
    }

    #[test]
    fn the_events_are_kept_with_no_window_and_say_since_when_while_the_poll_is_held_back() {
        let now = at("15:00");
        // Kept current: the events, with no note, however long since a window was open.
        let mut kept = summary();
        kept.take_calendar(&[reading(vec![event("Gym", "18:00:00", "19:00:00")], false, Some("14:58"))]);
        assert_eq!(texts(&kept.lines(&now, &clock))[..2], ["Gym, 18:00 to 19:00, in 3 h", "-"]);
        assert_eq!(kept.not_updated(&now, &clock), None);

        // Held back since 14:05: the events stay, and a grey line says since when.
        let mut held = summary();
        held.take_calendar(&[reading(vec![event("Gym", "18:00:00", "19:00:00")], true, Some("14:05"))]);
        let lines = held.lines(&now, &clock);
        assert_eq!(lines[0], Line::Action("Gym, 18:00 to 19:00, in 3 h".into(), Command::Event(0)));
        assert_eq!(lines[1], Line::Text("Not updated since 14:05".into()), "dimmed: a grey line, no action");
        assert_eq!(lines[2], Line::Separator);

        // Held back a moment after the last answer: nothing is missed yet, nothing said.
        let mut just = summary();
        just.take_calendar(&[reading(vec![event("Gym", "18:00:00", "19:00:00")], true, Some("14:56"))]);
        assert_eq!(just.not_updated(&now, &clock), None);

        // Held back with no events: no note, as there is nothing it would stand under.
        let mut empty = summary();
        empty.take_calendar(&[reading(Vec::new(), true, Some("09:00"))]);
        assert!(!empty.lines(&now, &clock).iter().any(|line| matches!(line, Line::Text(_))));
    }

    #[test]
    fn the_oldest_answer_of_the_accounts_held_back_is_the_one_said() {
        let now = at("15:00");
        let mut summary = summary();
        summary.take_calendar(&[
            reading(vec![event("Gym", "18:00:00", "19:00:00")], true, Some("13:30")),
            reading(vec![event("Dentist", "16:00:00", "16:30:00")], true, Some("12:10")),
            reading(Vec::new(), false, Some("08:00")),
        ]);
        assert_eq!(summary.events.iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["Dentist", "Gym"], "soonest first, over the accounts");
        assert_eq!(summary.not_updated(&now, &clock).as_deref(), Some("Not updated since 12:10"));
        // One held back that has not answered since Cera started: no time to say.
        summary.take_calendar(&[reading(vec![event("Gym", "18:00:00", "19:00:00")], true, Some("13:30")), reading(Vec::new(), true, None)]);
        assert_eq!(summary.not_updated(&now, &clock).as_deref(), Some("Not updated"));
    }

    #[test]
    fn not_updated_words_say_yesterday_and_an_older_day() {
        let now = at("09:00");
        assert_eq!(not_updated_words(Some(zoned("2027-01-11T22:15:00[Europe/Copenhagen]").timestamp()), &now, &clock), "Not updated since yesterday, 22:15");
        assert_eq!(not_updated_words(Some(zoned("2027-01-08T10:00:00[Europe/Copenhagen]").timestamp()), &now, &clock), "Not updated since 8 January");
        assert_eq!(not_updated_words(None, &now, &clock), "Not updated");
    }

    #[test]
    fn the_next_row_names_the_next_timed_event() {
        let now = at("09:00");
        let mut summary = summary();
        assert_eq!(summary.next_row(&now, &clock), None, "no event, no row");
        let holiday = Event { all_day: true, ..event("Holiday", "00:00:00", "23:59:59") };
        summary.events = vec![holiday, event("Design review", "14:00:00", "15:00:00"), event("Gym", "18:00:00", "19:00:00")];
        let row = summary.next_row(&now, &clock).expect("a row");
        assert_eq!(row.words, "Next: Design review, 14:00");
        assert_eq!(row.event.title, "Design review");
    }

    #[test]
    fn the_next_row_says_now_for_an_event_begun() {
        let mut summary = summary();
        summary.events = vec![event("Design review", "14:00:00", "15:00:00"), event("Gym", "18:00:00", "19:00:00")];
        assert_eq!(summary.next_row(&at("14:30"), &clock).expect("a row").words, "Now: Design review, until 15:00");
        assert_eq!(summary.next_row(&at("15:00"), &clock).expect("a row").words, "Next: Gym, 18:00", "an event over is not named");
    }

    #[test]
    fn the_next_row_reaches_tomorrow_when_today_is_done() {
        let tomorrow = Event {
            start: "2027-01-13T09:00:00[Europe/Copenhagen]".parse().unwrap(),
            end: "2027-01-13T09:30:00[Europe/Copenhagen]".parse().unwrap(),
            ..event("Standup", "09:00:00", "09:30:00")
        };
        let mut summary = summary();
        summary.events = vec![tomorrow.clone(), event("Gym", "18:00:00", "19:00:00")];
        assert_eq!(summary.next_row(&at("10:00"), &clock).expect("a row").words, "Next: Gym, 18:00", "today's first");
        assert_eq!(summary.next_row(&at("20:00"), &clock).expect("a row").words, "Next: Standup, tomorrow 09:00");
        summary.events = vec![Event { all_day: true, ..tomorrow }];
        assert_eq!(summary.next_row(&at("20:00"), &clock), None, "an all-day event is no next event");
    }

    #[test]
    fn the_next_row_says_the_time_in_the_persons_zone() {
        let mut summary = summary();
        // 10:00 in New York is 16:00 in Copenhagen, where the person is.
        let abroad = Event {
            start: "2027-01-12T10:00:00[America/New_York]".parse().unwrap(),
            end: "2027-01-12T11:00:00[America/New_York]".parse().unwrap(),
            ..event("Call", "10:00:00", "11:00:00")
        };
        summary.events = vec![abroad];
        assert_eq!(summary.next_row(&at("09:00"), &clock).expect("a row").words, "Next: Call, 16:00");
        assert_eq!(summary.next_row(&at("16:30"), &clock).expect("a row").words, "Now: Call, until 17:00");
    }

    #[test]
    fn the_next_row_carries_where_the_event_is_kept() {
        let mut summary = summary();
        let kept = Event { account: "u1".into(), calendar_id: "c1".into(), event_id: "e1".into(), ..event("Lunch", "12:00:00", "13:00:00") };
        summary.events = vec![kept];
        let row = summary.next_row(&at("09:00"), &clock).expect("a row");
        assert_eq!((row.event.account.as_str(), row.event.calendar_id.as_str(), row.event.event_id.as_str()), ("u1", "c1", "e1"));
    }
}
