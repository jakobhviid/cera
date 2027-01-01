//! What each notification says and does, for every platform (DESIGN.md, "Notifications"; docs/design/mac.md, 3.8):
//! its title, its account's label, its body, its buttons and what a click or a button does. GNOME's
//! `gio::Notification` and the Mac's core process's `UNUserNotificationCenter` lay out the same [`Notice`]; neither
//! has a word or a rule of its own.
//!
//! What a click or a button does is a [`Target`]: one that shows a window says which app and where ([`Target::app`],
//! [`Target::route`]), one the core does with no window is answered by it ([`Target::Archive`], [`Target::Read`],
//! [`Target::Snooze`], [`Target::Answer`]), and Join opens its link. A notice's targets go with it to the platform
//! ([`Notice::answers`]), so a notification clicked or answered after the core has quit, or in a later run, is still
//! answered as it was posted ([`answered`]).

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use super::calendar::{Waiting, invitation_title, join_offered, reminder_body};
use crate::calendar::DueReminder;
use crate::card_names::CardNames;
use crate::invitations::Answer;

/// What kind of notification it is: the platform's category, and the words the lock screen shows in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A new message.
    Message,
    /// Many new messages from one account at once (GNOME's).
    Summary,
    /// A reminder with Join on offer.
    ReminderWithJoin,
    Reminder,
    Invitation,
    /// An account that must sign in again.
    SignIn,
    /// A button's work that did not get done ("The message was not archived").
    NotDone,
}

/// Every kind, in the order the platform registers them.
pub const KINDS: [Kind; 7] =
    [Kind::Message, Kind::Summary, Kind::ReminderWithJoin, Kind::Reminder, Kind::Invitation, Kind::SignIn, Kind::NotDone];

impl Kind {
    /// The platform's name for the kind (the Mac's category identifier).
    pub const fn key(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Summary => "summary",
            Self::ReminderWithJoin => "reminder-join",
            Self::Reminder => "reminder",
            Self::Invitation => "invitation",
            Self::SignIn => "sign-in",
            Self::NotDone => "not-done",
        }
    }

    /// What the lock screen says in a notification's place while its words are hidden (the Mac's previews setting,
    /// "When Unlocked" by default): only that it is one of Cera's of this kind, never who or what.
    pub const fn hidden_words(self) -> &'static str {
        match self {
            Self::Message | Self::Summary => "New Mail",
            Self::ReminderWithJoin | Self::Reminder => "Reminder",
            Self::Invitation => "Invitation",
            Self::SignIn => "Sign In Again",
            Self::NotDone => "Not Done",
        }
    }

    /// The buttons a notice of this kind has, in order, as the platform registers them (the Mac's category's
    /// actions): each one's key and title.
    pub fn buttons(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Self::Message => vec![(READ, "Mark as Read"), (ARCHIVE, "Archive"), (TRASH, "Trash")],
            Self::ReminderWithJoin => vec![(JOIN, "Join"), (SNOOZE, "Snooze")],
            Self::Reminder => vec![(SNOOZE, "Snooze")],
            Self::Invitation => ANSWERS.iter().map(|(_, key, title)| (*key, *title)).collect(),
            Self::SignIn => vec![(SIGN_IN, "Sign In…")],
            Self::Summary | Self::NotDone => Vec::new(),
        }
    }
}

/// The buttons' keys, the platform's names for them.
pub const ARCHIVE: &str = "archive";
pub const READ: &str = "read";
pub const TRASH: &str = "trash";
pub const JOIN: &str = "join";
pub const SNOOZE: &str = "snooze";
pub const SIGN_IN: &str = "sign-in";
/// A click on the notification itself, not a button.
pub const CLICK: &str = "click";

/// The three answers to an invitation, in the order every place shows them, with their keys and the words their
/// buttons say.
pub const ANSWERS: [(Answer, &str, &str); 3] =
    [(Answer::Yes, "accept", "Accept"), (Answer::Maybe, "maybe", "Maybe"), (Answer::No, "decline", "Decline")];

/// Whether a button opens something in front of the person (a window, a link), so the platform brings it forward,
/// rather than being done with no window.
pub fn opens(key: &str) -> bool {
    matches!(key, JOIN | SIGN_IN)
}

/// An invitation's answer, as a notice carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Response {
    Yes,
    Maybe,
    No,
}

impl From<Answer> for Response {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Yes => Self::Yes,
            Answer::Maybe => Self::Maybe,
            Answer::No => Self::No,
        }
    }
}

impl From<Response> for Answer {
    fn from(response: Response) -> Self {
        match response {
            Response::Yes => Self::Yes,
            Response::Maybe => Self::Maybe,
            Response::No => Self::No,
        }
    }
}

/// What a click on a notification or one of its buttons does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Target {
    /// The message `id` (the SDK's local ID) shown in the place it is in now, in Mail.
    Message { account: String, id: u64 },
    /// The account's Inbox in Mail ("5 New Messages").
    Inbox { account: String },
    /// The event's occurrence starting at `start` (Unix seconds) shown in Calendar, its popover open.
    Event { account: String, calendar: String, event: String, start: i64, all_day: bool },
    /// The account signed in again.
    SignIn { account: String },
    /// Archive, with no window.
    Archive { account: String, id: u64 },
    /// Mark as Read, with no window.
    Read { account: String, id: u64 },
    /// Moved to Trash, with no window.
    Trash { account: String, id: u64 },
    /// The reminder again in five minutes.
    Snooze { account: String, calendar: String, alarm: String },
    /// The invitation answered, with no window.
    Answer { account: String, calendar: String, event: String, answer: Response, title: String },
    /// The meeting's link opened.
    Join { link: String },
}

impl Target {
    /// The app whose window it shows, if it shows one.
    pub fn app(&self) -> Option<cera_wire::hello::App> {
        use cera_wire::hello::App;
        match self {
            Self::Message { .. } | Self::Inbox { .. } | Self::SignIn { .. } => Some(App::Mail),
            Self::Event { .. } => Some(App::Calendar),
            Self::Archive { .. }
            | Self::Read { .. }
            | Self::Trash { .. }
            | Self::Snooze { .. }
            | Self::Answer { .. }
            | Self::Join { .. } => None,
        }
    }

    /// What is carried to [`Target::app`] for it (docs/design/mac-process-model.md, 4).
    pub fn route(&self) -> Option<cera_wire::messages::Route> {
        use cera_wire::messages::Route;
        Some(match self.clone() {
            Self::Message { account, id } => Route::Message { account, id },
            Self::Inbox { .. } => Route::Present,
            Self::Event { account, calendar, event, start, all_day } => Route::Event { account, calendar, event, start, all_day },
            Self::SignIn { account } => Route::SignIn { account },
            _ => return None,
        })
    }

    /// What it does, in a word, for the log: `archive`, `read`, `snooze` and the rest.
    pub fn what(&self) -> &'static str {
        match self {
            Self::Message { .. } => "message",
            Self::Inbox { .. } => "inbox",
            Self::Event { .. } => "event",
            Self::SignIn { .. } => "sign-in",
            Self::Archive { .. } => "archive",
            Self::Read { .. } => "read",
            Self::Trash { .. } => "trash",
            Self::Snooze { .. } => "snooze",
            Self::Answer { .. } => "answer",
            Self::Join { .. } => "join",
        }
    }

    /// The link it opens (Join).
    pub fn link(&self) -> Option<&str> {
        match self {
            Self::Join { link } => Some(link),
            _ => None,
        }
    }

    /// The account it is of, where it is of one.
    pub fn account(&self) -> Option<&str> {
        match self {
            Self::Message { account, .. }
            | Self::Inbox { account }
            | Self::Event { account, .. }
            | Self::SignIn { account }
            | Self::Archive { account, .. }
            | Self::Read { account, .. }
            | Self::Trash { account, .. }
            | Self::Snooze { account, .. }
            | Self::Answer { account, .. } => Some(account),
            Self::Join { .. } => None,
        }
    }
}

/// One of a notice's buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    /// Its key ([`ARCHIVE`] and the rest), the platform's name for it.
    pub key: &'static str,
    pub title: &'static str,
    pub target: Target,
}

/// Who sent a new message, for the Mac's communication notification (their picture, and a Focus that lets chosen
/// people through).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    /// As the notice's title names them.
    pub name: String,
    pub address: String,
    /// Their contact's photo, as the store keeps it; none for a sender whose mail is not checked, or with no photo.
    pub picture: Option<Vec<u8>>,
}

/// A notification, every word and target the core's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Its ID: its account and Proton's ID for what it is about (`notify::mail_id` and its siblings), so the one
    /// posted is the one withdrawn.
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// The account's label, with two or more accounts open: GNOME says it before the body
    /// ([`Notice::body_after_account`]), the Mac in the subtitle.
    pub account: Option<String>,
    pub body: String,
    /// What a click on it does.
    pub click: Option<Target>,
    pub buttons: Vec<Button>,
    /// It may break through a Focus (a reminder): GNOME's high priority, the Mac's time-sensitive level.
    pub urgent: bool,
    /// What it is shown with: a message's conversation (the Mac groups by it).
    pub group: Option<String>,
    /// A new message's sender.
    pub sender: Option<Sender>,
    /// When the system shows it, for one handed to it ahead (a reminder, on the Mac); none shows it now.
    pub at: Option<Timestamp>,
}

impl Notice {
    /// GNOME's body: the account's label first, with two or more accounts ("Work: Lunch on Friday").
    pub fn body_after_account(&self) -> String {
        match &self.account {
            Some(account) => format!("{account}: {}", self.body),
            None => self.body.clone(),
        }
    }

    /// The notice's targets as the platform keeps them with it (the Mac's `userInfo`), for [`answered`].
    pub fn answers(&self) -> String {
        let mut answers: BTreeMap<&str, &Target> = self.buttons.iter().map(|button| (button.key, &button.target)).collect();
        if let Some(click) = &self.click {
            answers.insert(CLICK, click);
        }
        serde_json::to_string(&answers).unwrap_or_default()
    }
}

/// What the click or the button `key` ([`CLICK`] for a click) of a notice whose [`Notice::answers`] are `answers` does;
/// none for one it does not have, or answers that cannot be read.
pub fn answered(answers: &str, key: &str) -> Option<Target> {
    let mut answers: BTreeMap<String, Target> = serde_json::from_str(answers).ok()?;
    answers.remove(key)
}

/// How long a button's work with no window waits for Proton before it is said not to be done.
pub const WORK_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

impl crate::core::OpenAccount {
    /// A button's work with no window, through the core's own paths: Mark as Read, Archive and Trash as a window's (the
    /// SDK's queue, waited for until Proton has it, at most [`WORK_WAIT`]), an invitation answered
    /// (`answer_event`). Other targets are no work of this kind. Why not, in words, for [`not_done`].
    pub async fn notification_work(&self, target: &Target) -> Result<(), String> {
        use crate::actions::Act;
        match target {
            Target::Archive { id, .. } | Target::Read { id, .. } | Target::Trash { id, .. } => {
                let into = match target {
                    Target::Archive { .. } => Some((crate::places::Kind::Archive, "the account has no Archive")),
                    Target::Trash { .. } => Some((crate::places::Kind::Trash, "the account has no Trash")),
                    _ => None,
                };
                let act = if let Some((kind, missing)) = into {
                    let places = self.places().await.map_err(|error| error.to_string())?;
                    let place = places.system.iter().find(|place| place.kind == kind);
                    Act::MoveTo(place.ok_or(missing)?.id)
                } else {
                    Act::Read
                };
                let pending = self.act(act, &[*id]).await.map_err(|error| error.to_string())?;
                pending.done(WORK_WAIT).await.map_err(|error| error.to_string())
            }
            Target::Answer { calendar, event, answer, .. } => {
                let mut calendars = self.kept_calendars().await;
                if !calendars.iter().any(|kept| kept.id == *calendar) {
                    // Not listed in this run yet (the core started for this answer): the person's own answer lists them.
                    calendars = self.calendars().await.map_err(|error| error.to_string())?;
                }
                let calendar = calendars.into_iter().find(|kept| kept.id == *calendar).ok_or("the calendar is no longer there")?;
                self.answer_event(&calendar, event, (*answer).into()).await.map(|_| ()).map_err(|error| error.to_string())
            }
            _ => Ok(()),
        }
    }
}

/// What the words of a notice are made with.
pub struct Words<'a> {
    /// The account's label, said with two or more accounts open; none with one.
    pub account: Option<&'a str>,
    /// The names on the open accounts' cards: a person is named by their card.
    pub names: &'a CardNames,
    /// A time of day in the person's clock.
    pub clock: &'a (dyn Fn(&Zoned) -> String + Sync),
    pub zone: TimeZone,
}

/// A new message's notice: the sender, by their card's name where their address is on one; the subject; Mark as Read,
/// Archive and Trash, in that order, each done with no window (the maintainer, 2027-01-01: Reply is not on it); a click
/// shows it in Mail.
///
/// An invitation's mail whose event the calendar's store names (`invite`, `crate::invite_names`) says the event in
/// calendar words in place of Proton's generic subject: "Jane Doe invited you to “Design sync”", "Thu 14:00".
pub fn message(
    user_id: &str,
    (id, remote, thread): (u64, &str, u64),
    (from, from_name): (&str, &str),
    subject: &str,
    invite: Option<&crate::invite_names::InviteName>,
    words: &Words,
) -> Notice {
    let name = words.names.name(Some(user_id), from_name, from);
    let sender = if name.is_empty() { from.to_owned() } else { name };
    let subject = if subject.trim().is_empty() { "(No Subject)" } else { subject.trim() };
    let of = |make: fn(String, u64) -> Target| make(user_id.to_owned(), id);
    Notice {
        id: super::mail_id(user_id, remote),
        kind: Kind::Message,
        title: invite.map_or_else(|| sender.clone(), |invite| invite.notice_title(words.names, user_id)),
        account: words.account.map(str::to_owned),
        body: invite.map_or_else(|| subject.to_owned(), |invite| invite.when(&Zoned::now().with_time_zone(words.zone.clone()), words.clock)),
        click: Some(of(|account, id| Target::Message { account, id })),
        buttons: vec![
            Button { key: READ, title: "Mark as Read", target: of(|account, id| Target::Read { account, id }) },
            Button { key: ARCHIVE, title: "Archive", target: of(|account, id| Target::Archive { account, id }) },
            Button { key: TRASH, title: "Trash", target: of(|account, id| Target::Trash { account, id }) },
        ],
        urgent: false,
        group: Some(format!("mail/{user_id}/thread/{thread}")),
        sender: Some(Sender { name: sender, address: from.to_owned(), picture: None }),
        at: None,
    }
}

/// The summary of many new messages ("5 New Messages", GNOME's): a click shows the Inbox.
pub fn summary(user_id: &str, count: usize, words: &Words) -> Notice {
    Notice {
        id: super::summary_id(user_id),
        kind: Kind::Summary,
        title: super::summary_title(count),
        account: words.account.map(str::to_owned),
        body: "In the Inbox".to_owned(),
        click: Some(Target::Inbox { account: user_id.to_owned() }),
        buttons: Vec::new(),
        urgent: false,
        group: None,
        sender: None,
        at: None,
    }
}

/// A reminder's notice as shown at `now` (its time, for one handed to the system ahead): the event's title, "In 10
/// minutes · Room 4", Join while it is on offer then, Snooze; a click shows the event in Calendar.
pub fn reminder(user_id: &str, reminder: &DueReminder, now: Timestamp, words: &Words) -> Notice {
    let title = if reminder.title.trim().is_empty() { "Event" } else { reminder.title.trim() };
    let join = join_offered(reminder, now);
    let mut buttons = Vec::new();
    if let Some(link) = join {
        buttons.push(Button { key: JOIN, title: "Join", target: Target::Join { link: link.to_owned() } });
    }
    buttons.push(Button {
        key: SNOOZE,
        title: "Snooze",
        target: Target::Snooze { account: user_id.to_owned(), calendar: reminder.calendar_id.clone(), alarm: reminder.alarm_id.clone() },
    });
    Notice {
        id: super::calendar::reminder_id(user_id, &reminder.calendar_id, &reminder.alarm_id),
        kind: if join.is_some() { Kind::ReminderWithJoin } else { Kind::Reminder },
        title: title.to_owned(),
        account: words.account.map(str::to_owned),
        body: reminder_body(reminder, now, &words.zone),
        click: Some(event(user_id, &reminder.calendar_id, &reminder.event_id, reminder.starts_at, reminder.all_day)),
        buttons,
        urgent: true,
        group: None,
        sender: None,
        at: None,
    }
}

/// An invitation's notice: "Anna invited you to Design review", its day and time; Accept, Maybe, Decline; a click
/// shows it in Calendar, its home.
pub fn invitation(user_id: &str, waiting: &Waiting, words: &Words) -> Notice {
    let buttons = ANSWERS
        .iter()
        .map(|(answer, key, title)| Button {
            key,
            title,
            target: Target::Answer {
                account: user_id.to_owned(),
                calendar: waiting.calendar_id.clone(),
                event: waiting.event_id.clone(),
                answer: (*answer).into(),
                title: waiting.title.clone(),
            },
        })
        .collect();
    Notice {
        id: super::calendar::invitation_id(user_id, &waiting.calendar_id, &waiting.event_id),
        kind: Kind::Invitation,
        title: invitation_title(waiting, words.names, user_id),
        account: words.account.map(str::to_owned),
        body: when_words(waiting, words.clock, &words.zone),
        click: Some(event(user_id, &waiting.calendar_id, &waiting.event_id, waiting.start.timestamp(), waiting.all_day)),
        buttons,
        urgent: false,
        group: None,
        sender: None,
        at: None,
    }
}

/// The ID of an account's "must sign in again".
pub fn sign_in_id(user_id: &str) -> String {
    format!("sign-in/{user_id}")
}

/// "Jane Doe must sign in again", with why where it is known, and Sign In…; said once while the account stays signed
/// out (`running::SaidOnce`).
pub fn sign_in(user_id: &str, name: &str, problem: &str) -> Notice {
    let target = Target::SignIn { account: user_id.to_owned() };
    Notice {
        id: sign_in_id(user_id),
        kind: Kind::SignIn,
        title: format!("{name} must sign in again"),
        account: None,
        body: problem.to_owned(),
        click: Some(target.clone()),
        buttons: vec![Button { key: SIGN_IN, title: "Sign In…", target }],
        urgent: false,
        group: None,
        sender: None,
        at: None,
    }
}

/// What a button's work that failed says, in a notification of its own as no window shows it: "The message was not
/// archived", and why. None for a target that is not a button's work with no window.
pub fn not_done(target: &Target, problem: &str) -> Option<Notice> {
    let title = match target {
        Target::Archive { .. } => "The message was not archived",
        Target::Read { .. } => "The message was not marked as read",
        Target::Answer { .. } => "The answer was not sent",
        _ => return None,
    };
    let (account, what) = match target {
        Target::Archive { account, id } | Target::Read { account, id } => (account.as_str(), id.to_string()),
        Target::Answer { account, event, .. } => (account.as_str(), event.clone()),
        _ => return None,
    };
    Some(Notice {
        id: format!("not-done/{account}/{what}"),
        kind: Kind::NotDone,
        title: title.to_owned(),
        account: None,
        body: problem.to_owned(),
        click: None,
        buttons: Vec::new(),
        urgent: false,
        group: None,
        sender: None,
        at: None,
    })
}

fn event(user_id: &str, calendar: &str, event: &str, start: Timestamp, all_day: bool) -> Target {
    Target::Event {
        account: user_id.to_owned(),
        calendar: calendar.to_owned(),
        event: event.to_owned(),
        start: start.as_second(),
        all_day,
    }
}

/// "Monday 28 December, 14:00", or the day alone for an all-day event: an invitation's time in the person's clock.
pub fn when_words(waiting: &Waiting, clock: &dyn Fn(&Zoned) -> String, zone: &TimeZone) -> String {
    let local = waiting.start.with_time_zone(zone.clone());
    let day = local.strftime("%A %-d %B").to_string();
    if waiting.all_day { day } else { format!("{day}, {}", clock(&local)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(time: &Zoned) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn words<'a>(names: &'a CardNames, account: Option<&'a str>) -> Words<'a> {
        Words { account, names, clock: &clock, zone: TimeZone::UTC }
    }

    fn due(link: Option<&str>) -> DueReminder {
        let at = |minutes: i64| Timestamp::from_second(1_800_000_000 + minutes * 60).expect("a time");
        DueReminder {
            calendar_id: "c".into(),
            event_id: "e".into(),
            alarm_id: "a".into(),
            fires_at: at(0),
            starts_at: at(10),
            ends_at: at(70),
            all_day: false,
            title: "Design review".into(),
            location: Some("Room 4".into()),
            link: link.map(str::to_owned),
        }
    }

    #[test]
    fn a_message_says_its_sender_and_subject_with_three_buttons() {
        let names = CardNames::default();
        let notice = message("u1", (7, "m-remote", 3), ("anna@example.com", "Anna"), "  ", None, &words(&names, Some("Work")));
        assert_eq!(notice.id, "mail/u1/m-remote");
        assert_eq!((notice.title.as_str(), notice.body.as_str()), ("Anna", "(No Subject)"));
        assert_eq!(notice.body_after_account(), "Work: (No Subject)");
        let keys: Vec<_> = notice.buttons.iter().map(|button| (button.key, button.title)).collect();
        assert_eq!(keys, Kind::Message.buttons(), "the kind's buttons, in its order");
        assert_eq!(notice.group.as_deref(), Some("mail/u1/thread/3"));
        let nameless = message("u1", (7, "r", 3), ("anna@example.com", ""), "Hi", None, &words(&names, None));
        assert_eq!((nameless.title.as_str(), nameless.body_after_account().as_str()), ("anna@example.com", "Hi"));
    }

    #[test]
    fn an_invitations_mail_says_its_event_not_proton_s_subject() {
        let names = CardNames::default();
        let invite = crate::invite_names::InviteName {
            kind: crate::invite_names::Kind::Invitation,
            title: "Design sync".into(),
            who: Some(crate::invitations::Person { name: Some("Jane Doe".into()), email: "jane@example.com".into() }),
            start: Timestamp::from_second(4_000_000_000).expect("a time").to_zoned(TimeZone::UTC),
            all_day: false,
            calendar_id: "c".into(),
            event_id: "e".into(),
            answer: None,
        };
        let subject = "Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM (GMT+01:00)";
        let named = message("u1", (7, "m", 3), ("jane@example.com", "Jane Doe"), subject, Some(&invite), &words(&names, Some("Work")));
        assert_eq!(named.title, "Jane Doe invited you to “Design sync”");
        assert!(named.body.contains("2096") && named.body.contains(':'), "its day and time follow: {}", named.body);
        assert!(!named.body.contains("Invitation for"), "Proton's subject is gone");
        assert_eq!(named.id, "mail/u1/m", "the same notification, so the one withdrawn is the one posted");
        assert_eq!(named.buttons.iter().map(|button| button.key).collect::<Vec<_>>(), Kind::Message.buttons().iter().map(|button| button.0).collect::<Vec<_>>());
        assert_eq!(named.sender.as_ref().map(|sender| sender.name.as_str()), Some("Jane Doe"), "its picture is still the sender's");
        let unnamed = message("u1", (7, "m", 3), ("jane@example.com", "Jane Doe"), subject, None, &words(&names, None));
        assert_eq!((unnamed.title.as_str(), unnamed.body.as_str()), ("Jane Doe", subject));
    }

    #[test]
    fn a_reminder_offers_join_only_while_on_offer() {
        let names = CardNames::default();
        let before = due(None).starts_at.checked_sub(jiff::SignedDuration::from_mins(15)).expect("a time");
        let early = reminder("u1", &due(Some("https://meet.proton.me/x")), before, &words(&names, None));
        assert_eq!(early.kind, Kind::Reminder, "fifteen minutes before the event's start Join is not on offer yet");
        assert_eq!((early.title.as_str(), early.body.as_str()), ("Design review", "In 15 minutes · Room 4"));
        assert!(early.urgent);
        let soon = due(Some("https://meet.proton.me/x")).starts_at.checked_sub(jiff::SignedDuration::from_mins(5)).expect("a time");
        let near = reminder("u1", &due(Some("https://meet.proton.me/x")), soon, &words(&names, None));
        assert_eq!(near.kind, Kind::ReminderWithJoin);
        assert_eq!(near.buttons.iter().map(|button| button.key).collect::<Vec<_>>(), [JOIN, SNOOZE]);
    }

    #[test]
    fn a_click_and_each_button_are_answered_from_what_the_notice_carries() {
        let names = CardNames::default();
        let notice = message("u1", (7, "r", 3), ("a@example.com", "A"), "Hi", None, &words(&names, None));
        let answers = notice.answers();
        assert_eq!(answered(&answers, CLICK), Some(Target::Message { account: "u1".into(), id: 7 }));
        assert_eq!(answered(&answers, ARCHIVE), Some(Target::Archive { account: "u1".into(), id: 7 }));
        assert_eq!(answered(&answers, "nothing"), None);
        assert_eq!(answered("not json", CLICK), None);
        let route = Target::Event { account: "u1".into(), calendar: "c".into(), event: "e".into(), start: 5, all_day: true };
        assert_eq!(route.app(), Some(cera_wire::hello::App::Calendar));
        assert!(Target::Read { account: "u1".into(), id: 1 }.app().is_none(), "done with no window");
        assert_eq!(answered(&answers, TRASH), Some(Target::Trash { account: "u1".into(), id: 7 }));
        assert_eq!(notice.buttons.iter().map(|button| button.title).collect::<Vec<_>>(), ["Mark as Read", "Archive", "Trash"]);
        assert_eq!(Kind::Message.buttons(), [(READ, "Mark as Read"), (ARCHIVE, "Archive"), (TRASH, "Trash")], "registered as posted");
        assert!(opens(JOIN) && !opens(ARCHIVE) && !opens(TRASH) && !opens(READ));
    }

    #[test]
    fn an_invitation_says_who_and_when_in_the_persons_clock() {
        let names = CardNames::default();
        let start = Timestamp::from_second(1_798_984_800).expect("a time").to_zoned(TimeZone::UTC);
        let waiting = Waiting {
            calendar_id: "c".into(),
            event_id: "e".into(),
            title: "Design review".into(),
            organizer: Some(crate::invitations::Person { name: Some("Anna".into()), email: "anna@example.com".into() }),
            start,
            all_day: false,
            created: 0,
        };
        let notice = invitation("u1", &waiting, &words(&names, None));
        assert_eq!(notice.title, "Anna invited you to Design review");
        assert_eq!(notice.body, "Sunday 3 January, 14:00");
        assert_eq!(notice.buttons.iter().map(|button| button.title).collect::<Vec<_>>(), ["Accept", "Maybe", "Decline"]);
        let all_day = Waiting { all_day: true, ..waiting };
        assert_eq!(when_words(&all_day, &clock, &TimeZone::UTC), "Sunday 3 January");
    }

    #[test]
    fn what_did_not_get_done_says_so() {
        let failed = not_done(&Target::Archive { account: "u1".into(), id: 7 }, "offline").expect("a notice");
        assert_eq!((failed.title.as_str(), failed.body.as_str()), ("The message was not archived", "offline"));
        assert!(not_done(&Target::Join { link: "x".into() }, "no").is_none());
        let again = sign_in("u1", "Jane Doe", "");
        assert_eq!((again.title.as_str(), again.id.as_str()), ("Jane Doe must sign in again", "sign-in/u1"));
    }
}
