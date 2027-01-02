//! What the tray and the menu bar item say (DESIGN.md, "The tray and the menu bar item"), for every platform: the menu's
//! lines in order, the icon's state and the status line, made from a [`Summary`] the app reads from the store. No
//! D-Bus and no toolkit here: GNOME serves the lines as a StatusNotifierItem's menu, the Mac as a `MenuBarExtra`.
//!
//! **Nothing here asks Proton.** The summary is made from what the core already holds (the Inbox's unread count in the
//! SDK's store, the calendar events the store holds for the ranges a window read), and a change to the store never
//! causes a fetch (ARCHITECTURE.md, "Using the SDK").

use jiff::Zoned;

use crate::calendar::{self, CalendarKind, EventOccurrence};
use crate::commands::Platform;
use crate::core::OpenAccount;
use crate::places::Kind;
use crate::mail::MailError;
use crate::preferences::UnreadCount;

/// How long before an event starts its Join is offered, and until it ends (DESIGN.md, "Join Meeting").
pub const JOIN_BEFORE_MINUTES: i64 = cera_calendar::links::JOIN_STRONG_BEFORE_MINUTES;

/// How many events of the rest of today the menu lists after the next.
pub const REST_OF_TODAY: usize = 3;

/// How many of the Inbox's newest unread messages the menu lists under its count, over every open account.
pub const NEWEST_UNREAD: usize = 3;

/// The longest a message's row says of its sender and subject before an ellipsis, the account's label left whole.
pub const MESSAGE_WORDS_LONGEST: usize = 48;

/// The grey line under the alerts while Proton cannot be reached, saying why the icon is faded.
pub const OFFLINE_WORDS: &str = "Offline: Cera cannot reach Proton";

/// The longest status line the Background portal keeps (DESIGN.md).
pub const STATUS_LINE_LONGEST: usize = 96;

/// How long since a change log last answered before the menu, its poll held back, says its events are not updated:
/// the background's own interval, so a poll held back a moment after it answered says nothing.
pub const NOT_UPDATED_AFTER: std::time::Duration = crate::calendar::KEPT_INTERVAL;

/// The longest an event's title is in the bar itself before an ellipsis (the bar is narrow; the menu has room).
pub const BAR_TITLE_LONGEST: usize = 24;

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
    /// Its calendar's colour, `#rrggbb`, for the Mac's menu bar panel (GNOME's menu has no colour); none in a test's.
    pub colour: Option<String>,
    /// Where it is, as the event says it, for the panel's next event.
    pub place: Option<String>,
}

/// One of the Inbox's newest unread messages, as the store holds it: a row of the menu that opens it in Mail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unread {
    /// The account's key (`Account::user_id`) and the SDK's local ID of the message, which open it.
    pub account: String,
    pub id: u64,
    /// The sender's name, else the address: as the message gives it, until [`Summary::named_by`] names the sender by a
    /// contact card's name.
    pub from: String,
    /// The sender as the message gives them, by name and address, for [`Summary::named_by`].
    pub sender: crate::mail::MessagePerson,
    pub subject: String,
    /// Seconds since the Unix epoch, by which the accounts' messages are merged, newest first.
    pub time: u64,
    /// The account's label, said after the row while two or more accounts are open (the app sets it).
    pub whose: Option<String>,
}

/// An account that must sign in again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// The account's key (`Account::user_id`), what the sign-in is asked for.
    pub key: String,
    /// What the person calls it: its display name, or its address.
    pub name: String,
}

/// The accounts' standing a summary is composed with ([`Summary::compose`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accounts {
    /// Which unread mail the icon counts (Preferences, General: Unread Count).
    pub count: UnreadCount,
    /// The accounts that must sign in again, in the order they were added.
    pub sign_in: Vec<SignIn>,
    /// The open accounts in the order they were added, each with the label it is told apart by.
    pub open: Vec<(String, String)>,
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
    /// The Inbox's newest unread messages over every open account, newest first, [`NEWEST_UNREAD`] at most.
    pub messages: Vec<Unread>,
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
    /// Each open account's tint, `#rrggbb`, by its key, where it has one: the mark that names a message's account in
    /// the Mac's panel (D-0038).
    pub tints: Vec<(String, String)>,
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
    /// A message of the menu (its place in [`Summary::messages`]): opened in the Mail window, as its notification's
    /// click opens it.
    Message(usize),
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

/// The mark a row carries beside its words, drawn from the platform's own set (the desktop's icon theme, the Mac's
/// symbols): the alert's warning sign and Join's camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Warning,
    Camera,
}

impl Command {
    /// The mark a row carries, so the two rows a glance looks for are found first; none on the rest, as the menus of
    /// GNOME and the Mac have none.
    pub fn mark(&self) -> Option<Mark> {
        match self {
            Command::SignIn(_) => Some(Mark::Warning),
            Command::Join(_) => Some(Mark::Camera),
            _ => None,
        }
    }

    /// The mark's icon by the desktop's icon theme.
    pub fn icon(&self) -> Option<&'static str> {
        self.mark().map(|mark| match mark {
            Mark::Warning => "dialog-warning-symbolic",
            Mark::Camera => "camera-web-symbolic",
        })
    }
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
    // Up Next's one rule of a meeting's Join time (`cera_calendar::up_next`).
    let when = cera_calendar::up_next::When { start: event.start.clone(), end: event.end.clone(), all_day: event.all_day, link: event.link.clone() };
    event.link.is_some() && cera_calendar::up_next::join_time(&when, now)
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

impl Summary {
    /// The summary with each message's sender named by a contact card's name where their address is on one (the
    /// message's account's cards first, `crate::card_names`), else as the message gives them.
    pub fn named_by(&self, names: &crate::card_names::CardNames) -> Self {
        let mut named = self.clone();
        for message in &mut named.messages {
            if message.sender.address.is_empty() {
                continue;
            }
            let name = names.name(Some(&message.account), &message.sender.name, &message.sender.address);
            message.from = if name.is_empty() { message.sender.address.clone() } else { name };
        }
        named
    }
}

/// A message's row: "Anna Berg: Re: Budget for Q1", cut with an ellipsis at [`MESSAGE_WORDS_LONGEST`] characters,
/// then " · Work" with the account's label while two or more are open.
pub fn message_words(message: &Unread) -> String {
    let subject = message.subject.trim();
    let subject = if subject.is_empty() { "No Subject" } else { subject };
    let from = message.from.trim();
    let words = if from.is_empty() { subject.to_owned() } else { format!("{from}: {subject}") };
    let mut words = if words.chars().count() <= MESSAGE_WORDS_LONGEST {
        words
    } else {
        let cut: String = words.chars().take(MESSAGE_WORDS_LONGEST - 1).collect();
        format!("{}…", cut.trim_end())
    };
    if let Some(whose) = message.whose.as_deref().filter(|whose| !whose.trim().is_empty()) {
        words.push_str(" · ");
        words.push_str(whose.trim());
    }
    words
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

    /// Takes the mail's part of `readings`: the Inbox's newest unread messages over every account, newest first,
    /// [`NEWEST_UNREAD`] at most.
    pub fn take_mail(&mut self, readings: &[Reading]) {
        self.messages = readings.iter().flat_map(|reading| reading.messages.iter().cloned()).collect();
        self.messages.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.account.cmp(&b.account)).then_with(|| b.id.cmp(&a.id)));
        self.messages.truncate(NEWEST_UNREAD);
    }

    /// The summary of what `accounts` read, with the accounts the person has: the one every platform makes the same
    /// way (the sums over the accounts, the sign-in rows, an account's label on a message while two or more are open,
    /// the calendar's and the mail's parts).
    pub fn compose(readings: &[Reading], accounts: &Accounts) -> Self {
        let quiet = |count: fn(&Reading) -> u64| readings.iter().filter(|reading| !reading.notifies).map(count).sum();
        let mut summary = Self {
            unread: readings.iter().map(|reading| reading.unread).sum(),
            unread_all: readings.iter().map(|reading| reading.unread_all).sum(),
            count: accounts.count,
            quiet_unread: quiet(|reading| reading.unread),
            quiet_unread_all: quiet(|reading| reading.unread_all),
            sign_in: accounts.sign_in.clone(),
            offline: !readings.is_empty() && readings.iter().all(|reading| reading.offline),
            has_accounts: !readings.is_empty() || !accounts.sign_in.is_empty() || !accounts.open.is_empty(),
            ..Self::default()
        };
        summary.take_calendar(readings);
        summary.take_mail(readings);
        if accounts.open.len() > 1 {
            for message in &mut summary.messages {
                message.whose = accounts.open.iter().find(|(user_id, _)| *user_id == message.account).map(|(_, label)| label.clone());
            }
        }
        summary
    }

    /// The next event's words for the bar itself (Show Next Event in Menu Bar, off by default): the Next event row's
    /// line without its lead, "Design review, 14:00", "Design review, until 15:00" once begun, "Standup, tomorrow
    /// 09:00" when today holds no more; the title is what is cut, at [`BAR_TITLE_LONGEST`] characters, never the time.
    pub fn bar_words(&self, now: &Zoned, clock: Clock<'_>) -> Option<String> {
        let row = self.next_row(now, clock)?;
        let title = row.event.title.trim();
        let title = if title.chars().count() <= BAR_TITLE_LONGEST {
            title.to_owned()
        } else {
            let cut: String = title.chars().take(BAR_TITLE_LONGEST - 1).collect();
            format!("{}…", cut.trim_end())
        };
        Some(format!("{title}, {}", row.when))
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

    /// Every line of the menu, in order (DESIGN.md), a separator between groups and a group only when it has
    /// something: the alerts (each account that must sign in again; a grey line while Proton cannot be reached); the
    /// Inbox's count and its newest unread messages; the next event with its Join, the rest of today, tomorrow, the
    /// invitations and, dimmed, since when they are not updated while the poll is held back; New Message, New Event,
    /// New Contact; the three windows; Preferences…; Quit Cera alone.
    pub fn lines(&self, now: &Zoned, clock: Clock<'_>) -> Vec<Line> {
        self.lines_on(Platform::Linux, now, clock)
    }

    /// [`lines`](Self::lines) as `platform` words them: the one place they differ is the Preferences row, which the
    /// Mac calls Settings….
    pub fn lines_on(&self, platform: Platform, now: &Zoned, clock: Clock<'_>) -> Vec<Line> {
        let mut lines = Vec::new();
        for account in &self.sign_in {
            lines.push(Line::Action(sign_in_words(&account.name), Command::SignIn(account.key.clone())));
        }
        if self.offline {
            lines.push(Line::Text(OFFLINE_WORDS.into()));
        }
        if !lines.is_empty() {
            lines.push(Line::Separator);
        }
        if self.has_accounts {
            lines.push(Line::Action(inbox_words(self.unread), Command::Inbox));
            for (index, message) in self.messages.iter().enumerate().take(NEWEST_UNREAD) {
                lines.push(Line::Action(message_words(message), Command::Message(index)));
            }
            lines.push(Line::Separator);
        }
        let (today, tomorrow) = split_days(&self.events, now);
        let next = today.iter().position(|event| !event.all_day);
        let mut shown = 0;
        if let Some(next) = next {
            let event = today[next];
            lines.push(Line::Action(event_words(event, now, clock, true), Command::Event(index_of(&self.events, event))));
            if join_open(event, now)
                && let Some(link) = &event.link
            {
                // Named by its service where Cera knows it ("Join Zoom Meeting"); the shell draws this menu and cannot draw
                // Cera's own mark of the service, so the name carries it.
                lines.push(Line::Action(cera_calendar::links::service(link).join, Command::Join(link.clone())));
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
        if self.has_accounts && self.invitations > 0 {
            lines.push(Line::Action(invitations_words(self.invitations), Command::Invitations));
            shown += 1;
        }
        if shown > 0 {
            if let Some(words) = self.not_updated(now, clock) {
                lines.push(Line::Text(words));
            }
            lines.push(Line::Separator);
        }
        if self.has_accounts {
            lines.push(Line::Action("New Message".into(), Command::NewMessage));
            lines.push(Line::Action("New Event".into(), Command::NewEvent));
            lines.push(Line::Action("New Contact".into(), Command::NewContact));
            lines.push(Line::Separator);
        }
        lines.push(Line::Action("Mail".into(), Command::Mail));
        lines.push(Line::Action("Calendar".into(), Command::Calendar));
        lines.push(Line::Action("Contacts".into(), Command::Contacts));
        lines.push(Line::Separator);
        lines.push(Line::Action(if platform == Platform::Mac { "Settings…" } else { "Preferences…" }.into(), Command::Preferences));
        // Quit ends every window and the notifications with them: last, in a group of its own (the menus' rule,
        // maintainer, 2026-12-29), so it is never reached for Preferences….
        lines.push(Line::Separator);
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
    /// The Inbox's newest unread messages the store holds, newest first, [`NEWEST_UNREAD`] at most.
    pub messages: Vec<Unread>,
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

impl NextRow {
    /// The row's tooltip: its words, and what it does.
    pub fn tooltip(&self) -> String {
        format!("{} (Show in Calendar)", self.words)
    }

    /// What a screen reader says of the row.
    pub fn spoken(&self) -> String {
        format!("{}, show in Calendar", self.words)
    }
}

/// How far ahead the menu looks for events: to the end of tomorrow.
const DAYS_AHEAD: i64 = 2;

impl OpenAccount {
    /// What the tray says of this account, from what the core already holds: the Inbox's unread count in the SDK's
    /// store, and the events and invitations of the person's own calendars that the store holds for the ranges a
    /// window has read (`loaded_occurrences`). **It sends no request to Proton** (`tests/core/guard.rs`): a change to
    /// the store rings a watch and the tray reads again, it never fetches. A calendar no window has read says no
    /// events, so before the Calendar window has been opened the menu has none.
    ///
    /// The events are those of the calendars shown on this computer (`shown`, `everywhere` as
    /// [`crate::calendar::shown::Shown::shows`] takes them; D-0099): a calendar the person hid here stays out of Up
    /// Next, the tray, the menu bar panel and Go To's next event. The invitations waiting are counted over every one of
    /// the person's own calendars Proton shows, as before.
    pub async fn tray_reading(&self, now: &Zoned, shown: &calendar::shown::Shown, everywhere: bool) -> Result<Reading, MailError> {
        let places = self.places().await?;
        let inbox = places.system.iter().find(|place| place.kind == Kind::Inbox);
        let unread = inbox.map_or(0, |place| place.count);
        let messages = match inbox {
            Some(inbox) if unread > 0 => self.newest_unread(inbox.id).await?,
            _ => Vec::new(),
        };
        let unread_all = places.system.iter().find(|place| place.kind == Kind::AllMail).map_or(unread, |place| place.count).max(unread);
        let own: Vec<_> = self.kept_calendars().await.into_iter().filter(|calendar| calendar.kind == CalendarKind::Mine).collect();
        let loaded = self.loaded_occurrences(&own, now.time_zone()).await?;
        let end = now.start_of_day().and_then(|day| day.checked_add(jiff::Span::new().days(DAYS_AHEAD))).unwrap_or_else(|_| now.clone());
        let mut invitations = std::collections::HashSet::new();
        let mut events = Vec::new();
        for found in loaded.occurrences {
            let Some(home) = own.iter().find(|calendar| calendar.id == found.calendar_id) else { continue };
            if home.shown_at_proton && calendar::waiting(&found, now) {
                invitations.insert((found.calendar_id.clone(), found.event_id.clone()));
            }
            let kept = shown.shows(&self.user_id, home, everywhere);
            if !kept {
                continue;
            }
            if let Some(mut event) = event_of(&found, now, &end, &self.user_id) {
                event.colour = own.iter().find(|calendar| calendar.id == event.calendar_id).map(|calendar| calendar.color.clone()).filter(|colour| !colour.is_empty());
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
            messages,
            events,
            offline,
            calendar_held: self.calendar_held(),
            calendar_updated: self.calendar_updated(),
        })
    }
}

impl OpenAccount {
    /// The Inbox's newest unread messages the store holds, [`NEWEST_UNREAD`] at most, newest first: one read of the
    /// SDK's store, no request to Proton (`tests/core/guard.rs`). The count beside them is Proton's place count, so a
    /// store holding fewer pages than the Inbox has still says the right number.
    async fn newest_unread(&self, inbox: u64) -> Result<Vec<Unread>, MailError> {
        use mail_common::models::Message;
        use mail_core_common::datatypes::LocalLabelId;
        use mail_stash::orm::Model as _;
        use mail_stash::rusqlite::ToSql;
        let tether = self.context().user_stash().connection();
        let query = "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                     WHERE message_labels.local_label_id = ? AND messages.deleted = 0 AND messages.unread = 1 \
                     ORDER BY messages.time DESC LIMIT ?";
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalLabelId::from(inbox)), Box::new(NEWEST_UNREAD as i64)];
        let found = Message::find(query, params, &tether).await.map_err(crate::mail::sdk)?;
        Ok(found
            .into_iter()
            .filter_map(|message| {
                let id = message.local_id?.as_u64();
                let name = message.sender.name.as_clear_text_str().trim().to_owned();
                let address = message.sender.address.as_clear_text_str().trim().to_owned();
                let from = if name.is_empty() { address.clone() } else { name.clone() };
                let sender = crate::mail::MessagePerson { name, address };
                Some(Unread { account: self.user_id.clone(), id, from, sender, subject: message.subject.clone(), time: message.time.as_u64(), whose: None })
            })
            .collect())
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
        colour: None,
        place: found.location.clone().map(|place| place.trim().to_owned()).filter(|place| !place.is_empty()),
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
        Event {
            title: title.into(),
            start: at(start),
            end: at(end),
            all_day: false,
            link: None,
            account: String::new(),
            calendar_id: String::new(),
            event_id: String::new(),
            colour: None,
            place: None,
        }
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
            offline: true,
            messages: vec![
                Unread { account: "u1".into(), id: 7, from: "Anna Berg".into(), sender: Default::default(), subject: "Re: Budget for Q1".into(), time: 30, whose: None },
                Unread { account: "u1".into(), id: 5, from: "Per Holm".into(), sender: Default::default(), subject: "Lunch on Friday?".into(), time: 20, whose: None },
            ],
            ..summary()
        };
        assert_eq!(
            texts(&all.lines(&now, &clock)),
            [
                "Jane Doe Must Sign In Again…",
                "Offline: Cera cannot reach Proton",
                "-",
                "Inbox: 12 Unread",
                "Anna Berg: Re: Budget for Q1",
                "Per Holm: Lunch on Friday?",
                "-",
                "Design review, 14:00 to 15:00, in 10 min",
                "Join Proton Meet",
                "Dentist, 16:00 to 16:30",
                "Gym, 18:00 to 19:00",
                "Tomorrow: 2 events",
                "Invitations (2)…",
                "-",
                "New Message",
                "New Event",
                "New Contact",
                "-",
                "Mail",
                "Calendar",
                "Contacts",
                "-",
                "Preferences…",
                "-",
                "Quit Cera",
            ]
        );
        let lines = all.lines(&now, &clock);
        assert_eq!(lines.last(), Some(&Line::Action("Quit Cera".into(), Command::Quit)), "Quit at the foot");
        assert!(lines.contains(&Line::Action("Join Proton Meet".into(), Command::Join("https://meet.proton.me/join/id-a#pwd-b".into()))));
        assert!(lines.contains(&Line::Action("Jane Doe Must Sign In Again…".into(), Command::SignIn("u1".into()))));
        assert!(lines.contains(&Line::Action("Per Holm: Lunch on Friday?".into(), Command::Message(1))), "a message's row names its place");
        assert_eq!(lines[1], Line::Text("Offline: Cera cannot reach Proton".into()), "the offline line is grey, no action");
        let icons: Vec<_> = lines.iter().filter_map(|line| match line {
            Line::Action(words, command) => command.icon().map(|icon| (words.as_str(), icon)),
            _ => None,
        }).collect();
        assert_eq!(icons, [("Jane Doe Must Sign In Again…", "dialog-warning-symbolic"), ("Join Proton Meet", "camera-web-symbolic")]);
    }

    fn unread(account: &str, id: u64, from: &str, subject: &str, time: u64) -> Unread {
        Unread { account: account.into(), id, from: from.into(), sender: Default::default(), subject: subject.into(), time, whose: None }
    }

    #[test]
    fn the_newest_unread_of_every_account_are_merged_and_three_at_most() {
        let jane = Reading { messages: vec![unread("jane", 3, "A", "a", 50), unread("jane", 2, "B", "b", 30), unread("jane", 1, "C", "c", 10)], ..Reading::default() };
        let john = Reading { messages: vec![unread("john", 9, "D", "d", 40), unread("john", 8, "E", "e", 20)], ..Reading::default() };
        let mut merged = summary();
        merged.take_mail(&[jane, john]);
        let order: Vec<_> = merged.messages.iter().map(|message| (message.account.as_str(), message.id)).collect();
        assert_eq!(order, [("jane", 3), ("john", 9), ("jane", 2)], "newest first over both, three at most");
        let mut none = summary();
        none.take_mail(&[Reading::default()]);
        assert!(none.messages.is_empty());
    }

    #[test]
    fn a_messages_sender_is_named_by_the_card_of_its_account_first() {
        let from = |account: &str, name: &str, address: &str| Unread {
            sender: crate::mail::MessagePerson { name: name.into(), address: address.into() },
            ..unread(account, 1, if name.is_empty() { address } else { name }, "Hi", 0)
        };
        let card = |name: &str| crate::contacts::ContactRow { id: 1, name: name.into(), emails: vec!["anna@example.org".into()] };
        let names = crate::card_names::CardNames::of([("work".to_owned(), vec![card("Dr. Anna Berg")]), ("home".to_owned(), vec![card("Anna")])]);
        let summary = Summary {
            messages: vec![from("work", "A. B.", "ANNA@example.org"), from("home", "", "anna@example.org"), from("home", "Per", "per@example.org")],
            ..Summary::default()
        };
        let named: Vec<String> = summary.named_by(&names).messages.into_iter().map(|message| message.from).collect();
        assert_eq!(named, ["Dr. Anna Berg", "Anna", "Per"]);
        // No card: as it was read.
        assert_eq!(summary.named_by(&crate::card_names::CardNames::default()), summary);
    }

    #[test]
    fn a_messages_row_is_cut_and_names_its_account_when_asked() {
        assert_eq!(message_words(&unread("a", 1, "Anna Berg", "Re: Budget", 0)), "Anna Berg: Re: Budget");
        assert_eq!(message_words(&unread("a", 1, "Anna Berg", "  ", 0)), "Anna Berg: No Subject");
        assert_eq!(message_words(&unread("a", 1, "", "Hello", 0)), "Hello");
        let long = message_words(&unread("a", 1, "Anna Berg", &"word ".repeat(20), 0));
        assert_eq!(long.chars().count(), MESSAGE_WORDS_LONGEST);
        assert!(long.ends_with('…'));
        let named = Unread { whose: Some("Work".into()), ..unread("a", 1, "Proton", &"æøå ".repeat(30), 0) };
        let words = message_words(&named);
        assert!(words.ends_with("… · Work"), "the label is never cut: {words}");
    }

    #[test]
    fn a_quiet_day_has_only_what_is_there() {
        let lines = texts(&summary().lines(&at("09:00"), &clock));
        assert_eq!(lines[..5], ["Inbox", "-", "New Message", "New Event", "New Contact"], "no alerts, no events, no invitations, none unread");
        assert!(!lines.iter().any(|line| line.contains("Sign In")), "no account to sign in again");
        let first_run = texts(&Summary::default().lines(&at("09:00"), &clock));
        assert_eq!(first_run, ["Mail", "Calendar", "Contacts", "-", "Preferences…", "-", "Quit Cera"], "no account, no mail or event to make");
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
        assert!(!texts(&with_link.lines(&at("13:30"), &clock)).contains(&"Join Proton Meet".to_string()), "too early");
        assert!(texts(&with_link.lines(&at("13:55"), &clock)).contains(&"Join Proton Meet".to_string()));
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
        // With no account's mail to say (`has_accounts` false) the menu begins with the events.
        let all_day = Event { all_day: true, ..event("Holiday", "00:00:00", "23:59:59") };
        let events = vec![all_day, event("A", "10:00:00", "11:00:00"), event("B", "11:00:00", "12:00:00"), event("C", "12:00:00", "13:00:00"), event("D", "13:00:00", "14:00:00"), event("E", "14:00:00", "15:00:00")];
        let lines = texts(&Summary { events, ..Summary::default() }.lines(&at("09:00"), &clock));
        assert_eq!(lines[..5], ["A, 10:00 to 11:00, in 1 h", "B, 11:00 to 12:00", "C, 12:00 to 13:00", "D, 13:00 to 14:00", "-"], "the next, then three, E left out");
        assert!(!lines.contains(&"Holiday, all day".to_string()), "past the three listed");
        let only_all_day = texts(&Summary { events: vec![Event { all_day: true, ..event("Holiday", "00:00:00", "23:59:59") }], ..Summary::default() }.lines(&at("09:00"), &clock));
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
        let lines = Summary { events, ..Summary::default() }.lines(&at("13:00"), &clock);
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
        assert_eq!(texts(&Summary::default().lines(&now, &clock)), ["Mail", "Calendar", "Contacts", "-", "Preferences…", "-", "Quit Cera"]);
        assert_eq!(
            texts(&summary().lines(&now, &clock)),
            ["Inbox", "-", "New Message", "New Event", "New Contact", "-", "Mail", "Calendar", "Contacts", "-", "Preferences…", "-", "Quit Cera"]
        );
        let needs_sign_in = Summary { sign_in: vec![SignIn { key: "u1".into(), name: "Jane Doe".into() }], ..summary() };
        assert_eq!(
            texts(&needs_sign_in.lines(&now, &clock)),
            ["Jane Doe Must Sign In Again…", "-", "Inbox", "-", "New Message", "New Event", "New Contact", "-", "Mail", "Calendar", "Contacts", "-", "Preferences…", "-", "Quit Cera"]
        );
    }

    fn reading(events: Vec<Event>, held: bool, updated: Option<&str>) -> Reading {
        Reading { events, calendar_held: held, calendar_updated: updated.map(|time| at(time).timestamp()), ..Reading::default() }
    }

    #[test]
    fn the_events_are_kept_with_no_window_and_say_since_when_while_the_poll_is_held_back() {
        let now = at("15:00");
        // Kept current: the events, with no note, however long since a window was open.
        let mut kept = Summary::default();
        kept.take_calendar(&[reading(vec![event("Gym", "18:00:00", "19:00:00")], false, Some("14:58"))]);
        assert_eq!(texts(&kept.lines(&now, &clock))[..2], ["Gym, 18:00 to 19:00, in 3 h", "-"]);
        assert_eq!(kept.not_updated(&now, &clock), None);

        // Held back since 14:05: the events stay, and a grey line says since when.
        let mut held = Summary::default();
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
