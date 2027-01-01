//! The Mac's menu bar panel (docs/design/mac-revamp.md, "The menu bar item redesigned", D-0064; DESIGN.md, "The tray
//! and the menu bar item"): what the item shows on a click, made from the same [`Summary`] GNOME's flat menu is made
//! from. The next meeting first with its Join, the rest of today (Up Next's one list, `cera_calendar::up_next`, D-0072)
//! and tomorrow, the Inbox's newest unread messages each
//! naming its account by its tint and label (D-0038), New Message, New Event and New Contact, the apps, Settings… and
//! Quit Cera. Every word, order, colour and destination is decided here; Swift draws the parts and hands a chosen key
//! back ([`super::menu_bar::View::act`]).
//!
//! **Nothing here asks Proton:** the summary is the store's reading (`tests/core/guard.rs`).

use jiff::Zoned;

use super::menu_bar::{Act, event_route};
use cera_calendar::up_next;

use crate::tray::{Clock, Event, OFFLINE_WORDS, Summary, Unread, in_words};
use cera_wire::hello::App;
use cera_wire::messages::Route;

/// How many events of the rest of today the panel lists after the next.
pub const TODAY_MOST: usize = 5;

/// How many of tomorrow's events it lists.
pub const TOMORROW_MOST: usize = 3;

/// What the panel says, top to bottom.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    /// Accounts to sign in again, Proton out of reach, an update found: only while there are any.
    pub alerts: Vec<Alert>,
    /// The next timed event not over, today's, else tomorrow's first.
    pub next: Option<Upcoming>,
    /// The rest of today after the next, then tomorrow's, each under its heading; a day with none left out.
    pub days: Vec<Day>,
    /// "Invitations (2)…", while any wait.
    pub invitations: Option<Line>,
    /// "Not updated since 14:05", dimmed, while the calendar's poll is held back.
    pub not_updated: Option<String>,
    /// The Inbox's head and newest unread messages; none on a first run.
    pub mail: Option<Inbox>,
    /// New Message, New Event, New Contact; none on a first run.
    pub new: Vec<Button>,
    /// Mail, Calendar, Contacts.
    pub apps: Vec<Button>,
    /// The foot's menu: Settings…, then Quit Cera apart.
    pub more: Vec<Button>,
}

/// What an alert is about, for its symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    SignIn,
    Offline,
    Update,
}

/// A row above everything, saying what needs the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub kind: AlertKind,
    pub words: String,
    /// The button at its trailing end and the key it hands back; none where nothing can be done (offline).
    pub button: Option<(String, String)>,
}

/// A meeting's Join: its words by its service, the key it hands back, and whether it is the prominent button (from ten
/// minutes before a meeting Cera can name until it ends).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub key: String,
    pub title: String,
    pub prominent: bool,
}

/// The next event's box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upcoming {
    /// What a click on the box hands back: the event opened in Cera Calendar.
    pub key: String,
    /// "Up Next", "Now" once begun, "Tomorrow".
    pub heading: String,
    pub title: String,
    /// "14:00 to 15:00 · in 8 min", "14:00 to 15:00 · now", tomorrow's "09:00 to 09:30".
    pub when: String,
    pub place: Option<String>,
    /// Its calendar's colour, the bar along the box's edge.
    pub colour: Option<String>,
    pub join: Option<Join>,
    /// What VoiceOver reads for the box.
    pub spoken: String,
}

/// A day's events under its heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    /// "Today", "Tomorrow".
    pub heading: String,
    pub events: Vec<EventLine>,
}

/// One event's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventLine {
    pub key: String,
    /// "14:00", or "All Day".
    pub time: String,
    pub title: String,
    pub colour: Option<String>,
    pub join: Option<Join>,
    pub spoken: String,
}

/// A row that does one thing, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub key: String,
    pub words: String,
}

/// The Inbox's part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inbox {
    /// The head's key: the Inbox in Cera Mail.
    pub key: String,
    /// "Inbox".
    pub heading: String,
    /// "12 Unread"; empty with none.
    pub count: String,
    pub messages: Vec<MessageLine>,
}

/// One unread message, in two lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageLine {
    pub key: String,
    /// The sender, by their card's name, else the address.
    pub from: String,
    pub subject: String,
    /// "14:05", "Yesterday", "28 Dec".
    pub time: String,
    /// With two accounts or more: the account's label (its name, else its address) and its tint.
    pub account: Option<AccountMark>,
    pub spoken: String,
}

/// How a message's row names its account (D-0038): the tint's dot leading the row, the label ending its second line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountMark {
    pub label: String,
    /// `#rrggbb`; none where the account has no tint.
    pub tint: Option<String>,
}

/// A button of the foot or of New, with the symbol the Mac draws it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub key: String,
    pub title: String,
    pub symbol: Symbol,
}

/// Which symbol a button is drawn with (the Mac picks the system symbol, or the app's own icon, for each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    NewMessage,
    NewEvent,
    NewContact,
    Mail,
    Calendar,
    Contacts,
    Settings,
    Quit,
}

/// The update's words and its button's.
pub const UPDATE_BUTTON: &str = "Update…";
pub const SIGN_IN_BUTTON: &str = "Sign In…";
pub const UP_NEXT: &str = "Up Next";
pub const NOW: &str = "Now";
pub const TODAY: &str = "Today";
pub const TOMORROW: &str = "Tomorrow";
pub const ALL_DAY: &str = "All Day";
pub const INBOX: &str = "Inbox";
pub const YESTERDAY: &str = "Yesterday";

/// "Jane Doe must sign in again".
pub fn sign_in_alert(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() { "An account must sign in again".to_owned() } else { format!("{name} must sign in again") }
}

/// "Cera 0.2.0 is available".
pub fn update_alert(version: &str) -> String {
    format!("Cera {version} is available")
}

/// The alert of an update Sparkle found and has not installed, whose Update… opens Sparkle's window.
pub fn update_row(found: &crate::updates::Found) -> Alert {
    Alert { kind: AlertKind::Update, words: update_alert(&found.version), button: Some((UPDATE_BUTTON.to_owned(), "update".to_owned())) }
}

/// What the panel is, and what each key it holds does.
pub struct Made {
    pub panel: Panel,
    pub acts: Vec<(String, Act)>,
}

/// The key of an event's row or box: the same as the flat menu's, so a click on a row that has since changed finds
/// nothing.
pub fn event_key(event: &Event) -> String {
    format!("event:{}:{}:{}:{}", event.account, event.calendar_id, event.event_id, event.start.timestamp().as_second())
}

/// The panel for `summary` at `now`, with the update Sparkle found where there is one.
pub fn panel(summary: &Summary, now: &Zoned, clock: Clock<'_>, update: Option<&crate::updates::Found>) -> Made {
    let mut acts: Vec<(String, Act)> = Vec::new();
    let mut act = |key: &str, what: Act| {
        if !acts.iter().any(|(known, _)| known == key) {
            acts.push((key.to_owned(), what));
        }
    };
    let mut panel = Panel::default();

    // Alerts.
    if let Some(found) = update {
        act("update", Act::Update);
        panel.alerts.push(update_row(found));
    }
    for account in &summary.sign_in {
        let key = format!("sign-in:{}", account.key);
        act(&key, Act::InFront(Route::SignIn { account: account.key.clone() }));
        panel.alerts.push(Alert { kind: AlertKind::SignIn, words: sign_in_alert(&account.name), button: Some((SIGN_IN_BUTTON.to_owned(), key)) });
    }
    if summary.offline {
        panel.alerts.push(Alert { kind: AlertKind::Offline, words: OFFLINE_WORDS.to_owned(), button: None });
    }

    // The person's own times, as the Calendar window draws them, whatever zone an event was made in.
    let mine = |time: &Zoned| clock(&time.with_time_zone(now.time_zone().clone()));
    let today = now.date();
    let tomorrow = today.tomorrow().unwrap_or(today);
    // Up Next's one list and its next (`cera_calendar::up_next`, D-0072), which the Calendar's sidebar is to draw too.
    let whens: Vec<up_next::When> =
        summary.events.iter().map(|event| up_next::When { start: event.start.clone(), end: event.end.clone(), all_day: event.all_day, link: event.link.clone() }).collect();
    let join_of = |event: &Event, offered: Option<up_next::Join>, act: &mut dyn FnMut(&str, Act)| {
        let (link, offered) = (event.link.as_ref()?, offered?);
        let key = format!("join:{link}");
        act(&key, Act::Link(link.clone()));
        Some(Join { key, title: offered.title, prominent: offered.prominent })
    };

    // The next event: today's first timed event not over, else tomorrow's first.
    let next = up_next::next(&whens, now);
    if let Some(event) = next.and_then(|at| summary.events.get(at)) {
        let key = event_key(event);
        act(&key, Act::Open { app: App::Calendar, route: event_route(event) });
        let begun = event.start.timestamp() <= now.timestamp();
        let times = format!("{} to {}", mine(&event.start), mine(&event.end));
        let (heading, when) = if event.start.with_time_zone(now.time_zone().clone()).date() > today {
            (TOMORROW, times)
        } else {
            (if begun { NOW } else { UP_NEXT }, format!("{times} · {}", in_words(&event.start, now)))
        };
        let join = join_of(event, next.and_then(|at| up_next::join(&whens[at], now)), &mut act);
        let spoken = [Some(event.title.clone()), Some(when.replace(" · ", ", ")), event.place.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
        panel.next = Some(Upcoming {
            key,
            heading: heading.to_owned(),
            title: event.title.clone(),
            when,
            place: event.place.clone(),
            colour: event.colour.clone(),
            join,
            spoken: format!("{heading}: {spoken}"),
        });
    }

    // The rest of Up Next's list after the next, then tomorrow's: timed first, all-day after, as a day's list reads.
    let listed = |entries: Vec<up_next::Entry>, heading: &str, most: usize, act: &mut dyn FnMut(&str, Act)| {
        let events: Vec<EventLine> = entries
            .into_iter()
            .filter(|entry| Some(entry.index) != next)
            .take(most)
            .filter_map(|entry| {
                let event = summary.events.get(entry.index)?;
                let key = event_key(event);
                act(&key, Act::Open { app: App::Calendar, route: event_route(event) });
                let time = if event.all_day { ALL_DAY.to_owned() } else { mine(&event.start) };
                let join = join_of(event, entry.join, act);
                let spoken = if event.all_day { format!("{}, all day", event.title) } else { format!("{}, {} to {}", event.title, mine(&event.start), mine(&event.end)) };
                Some(EventLine { key, time, title: event.title.clone(), colour: event.colour.clone(), join, spoken })
            })
            .collect();
        (!events.is_empty()).then(|| Day { heading: heading.to_owned(), events })
    };
    panel.days = [
        listed(up_next::today(&whens, now), TODAY, TODAY_MOST, &mut act),
        listed(up_next::on_day(&whens, now, tomorrow), TOMORROW, TOMORROW_MOST, &mut act),
    ]
    .into_iter()
    .flatten()
    .collect();
    if summary.has_accounts && summary.invitations > 0 {
        act("invitations", Act::Open { app: App::Calendar, route: Route::Invitations });
        panel.invitations = Some(Line { key: "invitations".to_owned(), words: crate::tray::invitations_words(summary.invitations) });
    }
    if panel.next.is_some() || !panel.days.is_empty() || panel.invitations.is_some() {
        panel.not_updated = summary.not_updated(now, clock);
    }

    // Mail.
    if summary.has_accounts {
        act("inbox", Act::Open { app: App::Mail, route: Route::Inbox });
        let messages = summary
            .messages
            .iter()
            .map(|message| {
                let key = format!("message:{}:{}", message.account, message.id);
                act(&key, Act::Open { app: App::Mail, route: Route::Message { account: message.account.clone(), id: message.id } });
                message_line(message, key, summary, now, clock)
            })
            .collect();
        panel.mail = Some(Inbox {
            key: "inbox".to_owned(),
            heading: INBOX.to_owned(),
            count: if summary.unread == 0 { String::new() } else { format!("{} Unread", summary.unread) },
            messages,
        });
        for (key, title, symbol, app, route) in [
            ("new-message", "New Message", Symbol::NewMessage, App::Mail, Route::NewMessage),
            ("new-event", "New Event", Symbol::NewEvent, App::Calendar, Route::NewEvent),
            ("new-contact", "New Contact", Symbol::NewContact, App::Contacts, Route::NewContact),
        ] {
            act(key, Act::Open { app, route });
            panel.new.push(Button { key: key.to_owned(), title: title.to_owned(), symbol });
        }
    }

    // The foot.
    for (key, title, symbol, app) in [("mail", "Mail", Symbol::Mail, App::Mail), ("calendar", "Calendar", Symbol::Calendar, App::Calendar), ("contacts", "Contacts", Symbol::Contacts, App::Contacts)] {
        act(key, Act::Open { app, route: Route::Present });
        panel.apps.push(Button { key: key.to_owned(), title: title.to_owned(), symbol });
    }
    act("settings", Act::InFront(Route::Settings));
    act("quit", Act::Quit);
    panel.more = vec![
        Button { key: "settings".to_owned(), title: "Settings…".to_owned(), symbol: Symbol::Settings },
        Button { key: "quit".to_owned(), title: "Quit Cera".to_owned(), symbol: Symbol::Quit },
    ];
    Made { panel, acts }
}

/// A message's two lines, and its account where two or more are open.
fn message_line(message: &Unread, key: String, summary: &Summary, now: &Zoned, clock: Clock<'_>) -> MessageLine {
    let from = message.from.trim();
    let from = if from.is_empty() { message.sender.address.trim() } else { from };
    let subject = message.subject.trim();
    let subject = if subject.is_empty() { "No Subject" } else { subject };
    let time = message_time(message.time, now, clock);
    let account = message.whose.as_deref().map(str::trim).filter(|label| !label.is_empty()).map(|label| AccountMark {
        label: label.to_owned(),
        tint: summary.tints.iter().find(|(account, _)| *account == message.account).map(|(_, tint)| tint.clone()),
    });
    let spoken = [Some(from.to_owned()), Some(subject.to_owned()), Some(time.clone()), account.as_ref().map(|mark| mark.label.clone())]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    MessageLine { key, from: from.to_owned(), subject: subject.to_owned(), time, account, spoken }
}

/// "14:05" today, "Yesterday", else "28 Dec".
pub fn message_time(unix: u64, now: &Zoned, clock: Clock<'_>) -> String {
    let Ok(at) = jiff::Timestamp::from_second(i64::try_from(unix).unwrap_or(0)) else { return String::new() };
    let at = at.to_zoned(now.time_zone().clone());
    if at.date() == now.date() {
        clock(&at)
    } else if now.date().yesterday().is_ok_and(|yesterday| at.date() == yesterday) {
        YESTERDAY.to_owned()
    } else {
        at.strftime("%-d %b").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::SignIn;

    fn at(time: &str) -> Zoned {
        format!("2027-01-12T{time}[Europe/Copenhagen]").parse().expect("a time")
    }

    fn clock(time: &Zoned) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn event(title: &str, day: &str, start: &str, end: &str) -> Event {
        let on = |time: &str| format!("2027-01-{day}T{time}[Europe/Copenhagen]").parse().expect("a time");
        Event {
            title: title.into(),
            start: on(start),
            end: on(end),
            all_day: false,
            link: None,
            account: "u1".into(),
            calendar_id: "cal".into(),
            event_id: format!("e-{title}"),
            colour: Some("#3e7bd6".into()),
            place: None,
        }
    }

    fn unread(id: u64, from: &str, subject: &str, time: &Zoned, account: &str) -> Unread {
        Unread {
            account: account.into(),
            id,
            from: from.into(),
            sender: crate::mail::MessagePerson { name: from.into(), address: format!("{}@example.org", from.to_lowercase().replace(' ', ".")) },
            subject: subject.into(),
            time: u64::try_from(time.timestamp().as_second()).expect("after 1970"),
            whose: None,
        }
    }

    fn summary() -> Summary {
        let mut meeting = event("Design review", "12", "14:00:00", "15:00:00");
        meeting.link = Some("https://meet.proton.me/join/id".into());
        meeting.place = Some("Room 4".into());
        let mut lunch = event("Lunch", "12", "12:00:00", "13:00:00");
        lunch.end = at("12:30:00");
        let mut holiday = event("Holiday", "12", "00:00:00", "23:59:00");
        holiday.all_day = true;
        Summary {
            has_accounts: true,
            unread: 3,
            invitations: 2,
            events: vec![lunch, meeting, event("Standup", "12", "16:00:00", "16:15:00"), holiday, event("Planning", "13", "09:00:00", "10:00:00")],
            messages: vec![unread(42, "Anna Berg", "Budget", &at("13:05:00"), "u1"), unread(41, "Per Holm", "", &at("09:00:00").yesterday().expect("a day"), "u1")],
            ..Summary::default()
        }
    }

    #[test]
    fn the_next_meeting_leads_with_its_join_prominent_only_from_ten_minutes_before() {
        let early = panel(&summary(), &at("13:20:00"), &clock, None);
        let next = early.panel.next.expect("the next");
        assert_eq!((next.heading.as_str(), next.title.as_str(), next.when.as_str()), ("Up Next", "Design review", "14:00 to 15:00 · in 40 min"));
        assert_eq!(next.place.as_deref(), Some("Room 4"));
        assert_eq!(next.colour.as_deref(), Some("#3e7bd6"));
        let join = next.join.expect("a link, so Join");
        assert_eq!((join.title.as_str(), join.prominent), ("Join Proton Meet", false), "an early join is one click too, plain");
        assert_eq!(early.acts.iter().find(|(key, _)| *key == join.key).map(|(_, act)| act.clone()), Some(Act::Link("https://meet.proton.me/join/id".into())));
        let soon = panel(&summary(), &at("13:52:00"), &clock, None).panel.next.expect("the next");
        assert!(soon.join.expect("Join").prominent, "ten minutes before");
        let begun = panel(&summary(), &at("14:20:00"), &clock, None).panel.next.expect("the next");
        assert_eq!((begun.heading.as_str(), begun.when.as_str()), ("Now", "14:00 to 15:00 · now"));
        assert!(begun.spoken.starts_with("Now: Design review, 14:00 to 15:00, now, Room 4"));
    }

    #[test]
    fn today_and_tomorrow_follow_the_next_timed_first_and_tomorrow_leads_when_today_is_done() {
        let made = panel(&summary(), &at("13:20:00"), &clock, None).panel;
        let days: Vec<(&str, Vec<(&str, &str)>)> =
            made.days.iter().map(|day| (day.heading.as_str(), day.events.iter().map(|event| (event.time.as_str(), event.title.as_str())).collect())).collect();
        assert_eq!(days, [("Today", vec![("16:00", "Standup"), ("All Day", "Holiday")]), ("Tomorrow", vec![("09:00", "Planning")])], "Lunch is over, the next is not listed twice");
        assert_eq!(made.invitations.map(|line| line.words), Some("Invitations (2)…".to_owned()));
        let evening = panel(&summary(), &at("20:00:00"), &clock, None).panel;
        let next = evening.next.expect("tomorrow's first");
        assert_eq!((next.heading.as_str(), next.when.as_str()), ("Tomorrow", "09:00 to 10:00"));
        assert!(evening.days.iter().all(|day| day.heading != "Tomorrow"), "tomorrow's one event is the next");
    }

    #[test]
    fn a_message_is_two_lines_and_names_its_account_by_tint_and_label_with_two_accounts() {
        let now = at("13:20:00");
        let one = panel(&summary(), &now, &clock, None).panel.mail.expect("mail");
        assert_eq!((one.heading.as_str(), one.count.as_str()), ("Inbox", "3 Unread"));
        let lines: Vec<(&str, &str, &str)> = one.messages.iter().map(|line| (line.from.as_str(), line.subject.as_str(), line.time.as_str())).collect();
        assert_eq!(lines, [("Anna Berg", "Budget", "13:05"), ("Per Holm", "No Subject", "Yesterday")]);
        assert!(one.messages.iter().all(|line| line.account.is_none()), "one account: no mark");
        let mut two = summary();
        two.messages[1].account = "u2".into();
        two.messages[0].whose = Some("Work".into());
        two.messages[1].whose = Some("jane.doe@example.org".into());
        two.tints = vec![("u1".into(), "#3081e3".into())];
        let mail = panel(&two, &now, &clock, None).panel.mail.expect("mail");
        assert_eq!(mail.messages[0].account, Some(AccountMark { label: "Work".into(), tint: Some("#3081e3".into()) }));
        assert_eq!(mail.messages[1].account, Some(AccountMark { label: "jane.doe@example.org".into(), tint: None }), "an account with no name is its address, whole");
        assert_eq!(mail.messages[0].spoken, "Anna Berg, Budget, 13:05, Work");
        assert_eq!(message_time(u64::try_from(at("09:00:00").timestamp().as_second()).expect("a time") - 86_400 * 10, &now, &clock), "2 Jan");
    }

    #[test]
    fn alerts_lead_and_the_foot_holds_the_apps_settings_and_quit() {
        let mut signed_out = summary();
        signed_out.sign_in = vec![SignIn { key: "u2".into(), name: "John Smith".into() }];
        signed_out.offline = true;
        let found = crate::updates::Found { version: "0.2.0".into(), build: "202701051230".into() };
        let made = panel(&signed_out, &at("13:20:00"), &clock, Some(&found));
        let alerts: Vec<(AlertKind, &str, Option<&str>)> = made.panel.alerts.iter().map(|alert| (alert.kind, alert.words.as_str(), alert.button.as_ref().map(|(words, _)| words.as_str()))).collect();
        assert_eq!(
            alerts,
            [
                (AlertKind::Update, "Cera 0.2.0 is available", Some("Update…")),
                (AlertKind::SignIn, "John Smith must sign in again", Some("Sign In…")),
                (AlertKind::Offline, "Offline: Cera cannot reach Proton", None)
            ]
        );
        let act = |key: &str| made.acts.iter().find(|(known, _)| known == key).map(|(_, act)| act.clone());
        assert_eq!(act("sign-in:u2"), Some(Act::InFront(Route::SignIn { account: "u2".into() })));
        assert_eq!(act("update"), Some(Act::Update));
        assert_eq!(made.panel.new.iter().map(|button| button.title.as_str()).collect::<Vec<_>>(), ["New Message", "New Event", "New Contact"]);
        assert_eq!(made.panel.apps.iter().map(|button| button.title.as_str()).collect::<Vec<_>>(), ["Mail", "Calendar", "Contacts"]);
        assert_eq!(made.panel.more.iter().map(|button| button.title.as_str()).collect::<Vec<_>>(), ["Settings…", "Quit Cera"]);
        assert_eq!(act("new-event"), Some(Act::Open { app: App::Calendar, route: Route::NewEvent }));
        assert_eq!(act("quit"), Some(Act::Quit));
        // A first run: the apps, Settings and Quit alone.
        let bare = panel(&Summary::default(), &at("13:20:00"), &clock, None).panel;
        assert!(bare.alerts.is_empty() && bare.next.is_none() && bare.days.is_empty() && bare.mail.is_none() && bare.new.is_empty());
        assert_eq!(bare.apps.len(), 3);
    }
}
