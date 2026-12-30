//! Snooze (DESIGN.md, "The conversation"; docs/parity.md, "Snooze"): a conversation leaves the Inbox until a time and
//! comes back to it then, Proton's own feature, so nothing of Cera's is kept. Proton's times are the SDK's
//! (`SnoozeOptions`: Tomorrow, Later This Week, This Weekend, Next Week as the day and the week's first day allow,
//! all at 09:00 in the person's zone, and Custom… on a paid plan); the SDK snoozes conversations only (the Inbox's and
//! the Snoozed place's), so Snooze is offered in conversation mode alone, as the SDK offers it.
//!
//! Each change is **one request**: snoozing any number of conversations is one `PUT mail/v4/conversations/snooze`,
//! taking it back (Undo, Unsnooze) one `PUT mail/v4/conversations/unsnooze`.

use chrono::{DateTime, TimeZone};
use jiff::Zoned;
use jiff::civil::Weekday;
use mail_common::actions::conversations::{Snooze, Unsnooze};
use mail_common::datatypes::LocalConversationId;
use mail_common::models::Conversation;
use mail_common::{SnoozeOptions, SnoozeTime};
use mail_core_common::datatypes::{UnixTimestamp, WeekStart};
use mail_core_common::models::{PaidSubscription, User};

use crate::actions::{Finished, Pending, failed};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// One of Proton's times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    Tomorrow,
    LaterThisWeek,
    ThisWeekend,
    NextWeek,
}

impl Until {
    /// Proton's words for it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Tomorrow => "Tomorrow",
            Self::LaterThisWeek => "Later This Week",
            Self::ThisWeekend => "This Weekend",
            Self::NextWeek => "Next Week",
        }
    }

    /// Its key for what Go To learns: `tomorrow`, `later-this-week`, `this-weekend`, `next-week`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Tomorrow => "tomorrow",
            Self::LaterThisWeek => "later-this-week",
            Self::ThisWeekend => "this-weekend",
            Self::NextWeek => "next-week",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Tomorrow, Self::LaterThisWeek, Self::ThisWeekend, Self::NextWeek].into_iter().find(|until| until.key() == key)
    }
}

/// What Snooze offers on a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    /// Proton's times in the order Proton lists them, each with the moment it comes back (Unix seconds).
    pub times: Vec<(Until, u64)>,
    /// Custom… (and a time typed): the person's plan has it.
    pub custom: bool,
}

/// The week's first day as the SDK reads it: Proton's setting, else Monday (the locale's first day is a window's to
/// say; a person whose week starts on a Sunday sets it in Proton's settings, which Cera follows).
fn week_start_of(day: Option<Weekday>) -> WeekStart {
    match day {
        Some(Weekday::Sunday) => WeekStart::Sunday,
        Some(Weekday::Saturday) => WeekStart::Saturday,
        _ => WeekStart::Monday,
    }
}

/// Proton's snooze times for `now` (the SDK's own rules, so the times are the ones Proton's apps offer), with
/// Custom… where `paid`.
pub fn choices<T: TimeZone>(now: DateTime<T>, week_start: Option<Weekday>, paid: bool) -> Option<Choices> {
    let mut user = User::default();
    if paid {
        user.subscribed.insert(PaidSubscription::MAIL);
    }
    let options = SnoozeOptions::new(now, week_start_of(week_start), &user, false)?;
    let custom = options.has_custom_option();
    let times = options
        .options
        .into_iter()
        .filter_map(|time| match time {
            SnoozeTime::Tomorrow(at) => Some((Until::Tomorrow, at.as_u64())),
            SnoozeTime::LaterThisWeek(at) => Some((Until::LaterThisWeek, at.as_u64())),
            SnoozeTime::ThisWeekend(at) => Some((Until::ThisWeekend, at.as_u64())),
            SnoozeTime::NextWeek(at) => Some((Until::NextWeek, at.as_u64())),
            SnoozeTime::Custom => None,
        })
        .collect();
    Some(Choices { times, custom })
}

/// What decides Proton's times besides the day, which an account's window keeps and reads again only when asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The plan has Custom… (Proton's paid mail plans).
    pub paid: bool,
    /// The week's first day as Proton's settings say; none for the default.
    pub week_start: Option<Weekday>,
}

impl Plan {
    /// Proton's times for `now`.
    pub fn choices<T: TimeZone>(&self, now: DateTime<T>) -> Option<Choices> {
        choices(now, self.week_start, self.paid)
    }

    /// Proton's times for the moment it is, in the computer's zone.
    pub fn choices_now(&self) -> Option<Choices> {
        self.choices(chrono::Local::now())
    }
}

/// A time typed ("friday 9", "tomorrow 8:30"), read as when to snooze until: a day and a time in the future, the
/// same reading as the Calendar's one line (`cera_calendar::quick`) with no title; a bare day is 09:00, as Proton's
/// times are. None for text that is not a time, so a window shows no row for it (DESIGN.md, Go To's rule 8).
pub fn read_time(text: &str, now: &Zoned, week_start: Weekday, twelve_hour: bool, day_first: bool) -> Option<Zoned> {
    use cera_calendar::quick::{self, Directory, PartKind, Settings};
    use cera_calendar::recurrence::When;
    let directory = Directory::default();
    let reading = quick::read(
        text,
        &Settings { now, week_start, twelve_hour, day_first, chosen: None, directory: &directory, dismissed: &[] },
    );
    if !reading.reads_when
        || !reading.title.is_empty()
        || !reading.notes.is_empty()
        || reading.parts.iter().any(|part| !matches!(part.kind, PartKind::Day | PartKind::Time))
    {
        return None;
    }
    let at = match reading.when {
        When::Timed { start, .. } => start,
        When::AllDay { first, .. } => first.at(9, 0, 0, 0).to_zoned(now.time_zone().clone()).ok()?,
    };
    (at > *now).then_some(at)
}

impl OpenAccount {
    /// What decides Proton's snooze times besides the day, from the SDK's store and the person's Proton settings, no
    /// request: the week's first day and whether the plan is a paid one.
    pub async fn snooze_plan(&self) -> Result<Plan, MailError> {
        let paid = self.context().user().await.map_err(sdk)?.has_paid_mail_plan();
        Ok(Plan { paid, week_start: self.week_start().await })
    }

    /// The account's Snoozed place (where Undo of a snooze unsnoozes from), none before the SDK has the account's
    /// places. [`OpenAccount::system_place`] knows only the four places mail moves to.
    pub async fn snoozed_place(&self) -> Result<Option<u64>, MailError> {
        use mail_common::datatypes::SystemLabelId as _;
        use mail_core_api::services::proton::LabelId;
        use mail_core_common::models::{Label, ModelIdExtension as _};
        use mail_stash::orm::Model as _;
        let tether = self.context().user_stash().connection();
        Ok(Label::find_by_remote_id(LabelId::snoozed(), &tether).await.map_err(sdk)?.map(|label| label.id().as_u64()))
    }

    /// Snoozes the conversations `ids` ([`crate::threads::ThreadRow::id`]), listed in the Inbox or Snoozed place
    /// `shown_in`, until `until` (Unix seconds, in the future): out of the Inbox at once, one request to Proton however
    /// many. The SDK refuses a time that has passed and any place but those two.
    pub async fn snooze(&self, shown_in: u64, ids: &[u64], until: u64) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        let finished = Finished::new(self.context());
        let ids: Vec<LocalConversationId> = ids.iter().map(|&id| LocalConversationId::from(id)).collect();
        let queued = Conversation::action_snooze(queue, shown_in.into(), ids, UnixTimestamp::new(until))
            .await
            .map_err(|error| failed::<Snooze>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<Snooze>))
    }

    /// Takes the conversations `ids` out of Snooze, back to the Inbox: one request however many. Also what Undo of a
    /// snooze does.
    pub async fn unsnooze(&self, shown_in: u64, ids: &[u64]) -> Result<Pending, MailError> {
        let queue = self.context().action_queue();
        let finished = Finished::new(self.context());
        let ids: Vec<LocalConversationId> = ids.iter().map(|&id| LocalConversationId::from(id)).collect();
        let queued = Conversation::action_unsnooze(queue, shown_in.into(), ids)
            .await
            .map_err(|error| failed::<Unsnooze>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<Unsnooze>))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<chrono::FixedOffset> {
        DateTime::parse_from_rfc3339(text).expect("a time")
    }

    fn names(choices: &Choices) -> Vec<&'static str> {
        choices.times.iter().map(|(until, _)| until.title()).collect()
    }

    fn timestamp(text: &str) -> u64 {
        u64::try_from(at(text).timestamp()).expect("a positive Unix time")
    }

    fn assert_choices(now: &str, week_start: Option<Weekday>, expected: &[(Until, &str)]) {
        let actual = choices(at(now), week_start, false).expect("choices");
        let expected = expected.iter().map(|(until, at)| (*until, timestamp(at))).collect::<Vec<_>>();
        assert_eq!(actual.times, expected, "at {now}");
        assert!(!actual.custom);
    }

    fn assert_week(week_start: Option<Weekday>, cases: &[(&str, &[(Until, &str)])]) {
        for &(day, expected) in cases {
            for clock in ["08:00", "14:00", "22:30"] {
                assert_choices(&format!("{day}T{clock}:00+01:00"), week_start, expected);
            }
        }
    }

    #[test]
    fn proton_offers_its_times_as_the_day_allows_and_custom_on_a_paid_plan() {
        // A Monday: all four; Custom… only when paid.
        let monday = choices(at("2025-01-06T12:00:00Z"), None, false).expect("choices");
        assert_eq!(names(&monday), ["Tomorrow", "Later This Week", "This Weekend", "Next Week"]);
        assert!(!monday.custom);
        assert_eq!(monday.times[0].1, 1736240400, "Tuesday 09:00");
        assert!(choices(at("2025-01-06T12:00:00Z"), None, true).expect("choices").custom);
        // A Saturday: Tomorrow and Next Week; a Sunday: Tomorrow only.
        assert_eq!(names(&choices(at("2025-01-11T12:34:56Z"), None, false).expect("choices")), ["Tomorrow", "Next Week"]);
        assert_eq!(names(&choices(at("2025-01-12T12:34:56Z"), None, false).expect("choices")), ["Tomorrow"]);
        // A week that starts on Sunday has its own Next Week.
        let sunday_weeks = choices(at("2025-01-13T12:00:00Z"), Some(Weekday::Sunday), false).expect("choices");
        assert_eq!(sunday_weeks.times[3], (Until::NextWeek, 1737277200), "Sunday 19 January 09:00");
    }

    #[test]
    fn named_times_cover_every_day_and_clock_with_a_monday_week() {
        let cases: &[(&str, &[(Until, &str)])] = &[
            ("2025-01-06", &[
                (Until::Tomorrow, "2025-01-07T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-08T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-11T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-13T09:00:00+01:00"),
            ]),
            ("2025-01-07", &[
                (Until::Tomorrow, "2025-01-08T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-09T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-11T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-13T09:00:00+01:00"),
            ]),
            ("2025-01-08", &[
                (Until::Tomorrow, "2025-01-09T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-10T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-11T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-13T09:00:00+01:00"),
            ]),
            ("2025-01-09", &[
                (Until::Tomorrow, "2025-01-10T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-11T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-13T09:00:00+01:00"),
            ]),
            ("2025-01-10", &[
                (Until::Tomorrow, "2025-01-11T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-12T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-13T09:00:00+01:00"),
            ]),
            ("2025-01-11", &[
                (Until::Tomorrow, "2025-01-12T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-13T09:00:00+01:00"),
            ]),
            ("2025-01-12", &[(Until::Tomorrow, "2025-01-13T09:00:00+01:00")]),
        ];
        assert_week(None, cases);
        assert_week(Some(Weekday::Monday), cases);
    }

    #[test]
    fn named_times_follow_a_sunday_week_start() {
        let cases: &[(&str, &[(Until, &str)])] = &[
            ("2025-01-13", &[
                (Until::Tomorrow, "2025-01-14T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-15T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-18T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-19T09:00:00+01:00"),
            ]),
            ("2025-01-14", &[
                (Until::Tomorrow, "2025-01-15T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-16T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-18T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-19T09:00:00+01:00"),
            ]),
            ("2025-01-15", &[
                (Until::Tomorrow, "2025-01-16T09:00:00+01:00"),
                (Until::LaterThisWeek, "2025-01-17T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-18T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-19T09:00:00+01:00"),
            ]),
            ("2025-01-16", &[
                (Until::Tomorrow, "2025-01-17T09:00:00+01:00"),
                (Until::ThisWeekend, "2025-01-18T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-19T09:00:00+01:00"),
            ]),
            ("2025-01-17", &[
                (Until::Tomorrow, "2025-01-18T09:00:00+01:00"),
                (Until::NextWeek, "2025-01-19T09:00:00+01:00"),
            ]),
            ("2025-01-18", &[(Until::Tomorrow, "2025-01-19T09:00:00+01:00")]),
            ("2025-01-19", &[(Until::Tomorrow, "2025-01-20T09:00:00+01:00")]),
        ];
        assert_week(Some(Weekday::Sunday), cases);
    }

    #[test]
    fn named_times_roll_over_a_new_year() {
        assert_choices(
            "2025-12-31T22:30:00+01:00",
            None,
            &[
                (Until::Tomorrow, "2026-01-01T09:00:00+01:00"),
                (Until::LaterThisWeek, "2026-01-02T09:00:00+01:00"),
                (Until::ThisWeekend, "2026-01-03T09:00:00+01:00"),
                (Until::NextWeek, "2026-01-05T09:00:00+01:00"),
            ],
        );
        assert_choices(
            "2025-12-31T22:30:00+01:00",
            Some(Weekday::Sunday),
            &[
                (Until::Tomorrow, "2026-01-01T09:00:00+01:00"),
                (Until::LaterThisWeek, "2026-01-02T09:00:00+01:00"),
                (Until::ThisWeekend, "2026-01-03T09:00:00+01:00"),
                (Until::NextWeek, "2026-01-04T09:00:00+01:00"),
            ],
        );
    }

    #[test]
    fn typed_times_keep_the_clock_across_copenhagen_clock_changes() {
        let spring: Zoned = "2025-03-29T22:30:00+01:00[Europe/Copenhagen]".parse().expect("spring now");
        let spring_at = read_time("tomorrow 9", &spring, Weekday::Monday, false, true).expect("spring time");
        assert_eq!(spring_at.to_string(), "2025-03-30T09:00:00+02:00[Europe/Copenhagen]");
        assert_eq!(
            spring_at.timestamp().duration_since(spring.timestamp()),
            jiff::SignedDuration::from_mins(570),
            "one hour is lost"
        );

        let autumn: Zoned = "2025-10-25T22:30:00+02:00[Europe/Copenhagen]".parse().expect("autumn now");
        let autumn_at = read_time("tomorrow 9", &autumn, Weekday::Monday, false, true).expect("autumn time");
        assert_eq!(autumn_at.to_string(), "2025-10-26T09:00:00+01:00[Europe/Copenhagen]");
        assert_eq!(
            autumn_at.timestamp().duration_since(autumn.timestamp()),
            jiff::SignedDuration::from_mins(690),
            "one hour is gained"
        );
    }

    #[test]
    fn typed_times_roll_over_a_new_year() {
        let now: Zoned = "2025-12-31T22:30:00+01:00[Europe/Copenhagen]".parse().expect("now");
        let read = |text: &str| read_time(text, &now, Weekday::Monday, false, true);
        assert_eq!(
            read("tomorrow 14:00").expect("tomorrow").to_string(),
            "2026-01-01T14:00:00+01:00[Europe/Copenhagen]"
        );
        assert_eq!(
            read("friday 9").expect("Friday").to_string(),
            "2026-01-02T09:00:00+01:00[Europe/Copenhagen]"
        );
    }

    #[test]
    fn typed_times_reject_past_invalid_and_other_input() {
        let now: Zoned = "2025-01-06T12:00:00+00:00[UTC]".parse().expect("now");
        let read = |text: &str| read_time(text, &now, Weekday::Monday, false, true);
        assert_eq!(
            read("tomorrow 14:00").expect("a time").to_string(),
            "2025-01-07T14:00:00+00:00[UTC]"
        );
        assert!(read("today 8").is_none(), "8 o'clock today has passed");
        assert!(read("today 12").is_none(), "now is not in the future");
        assert!(read("yesterday 14:00").is_none(), "yesterday has passed");
        assert!(read("2025-01-06 8").is_none(), "an explicit past date stays past");
        for text in ["friday 25:00", "friday 10:75", "friday 13pm"] {
            assert!(read(text).is_none(), "{text} is not a time");
        }
        assert!(read("").is_none());
        assert!(read("   ").is_none());
        assert!(read("friday 9 for 2 hours").is_none(), "a duration is not a snooze time");
    }

    #[test]
    fn a_time_typed_reads_as_a_day_and_an_hour_in_the_future_and_nothing_else() {
        let now: Zoned = "2025-01-06T12:00:00+00:00[UTC]".parse().expect("now");
        let read = |text: &str| read_time(text, &now, Weekday::Monday, false, true);
        assert_eq!(read("friday 9").expect("a time").to_string(), "2025-01-10T09:00:00+00:00[UTC]");
        assert_eq!(read("friday").expect("a bare day is 09:00").to_string(), "2025-01-10T09:00:00+00:00[UTC]");
        assert!(read("lunch with Anna friday 9").is_none(), "a title is not a time");
        assert!(read("receipts").is_none());
        assert!(read("").is_none());
        assert!(read("today 8").is_none(), "8 o'clock today has passed");
    }
}
