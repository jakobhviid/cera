//! Snooze (DESIGN.md, "The conversation"; docs/parity.md, "Snooze"): a conversation leaves the Inbox until a time and
//! comes back to it then, Proton's own feature, so nothing of Cera's is kept. Proton's times are the SDK's
//! (`SnoozeOptions`: Tomorrow, Later This Week, This Weekend, Next Week as the day and the week's first day allow,
//! all at 09:00 in the person's zone, and Custom… on a paid plan); the SDK snoozes conversations only (the Inbox's and
//! the Snoozed place's), so Snooze is offered in conversation mode alone, as the SDK offers it.
//!
//! Each change is **one request**: snoozing any number of conversations is one `PUT mail/v4/conversations/snooze`,
//! taking it back (Undo, Unsnooze) one `PUT mail/v4/conversations/unsnooze`.
//!
//! **The level** ([`Level`]) is the core's, the same on both platforms: Proton's times, and a time typed in its field
//! read by `cera_calendar::typed` into rows (`cera_core::times`). Opening it and typing in it ask Proton nothing.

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
use crate::goto::learned::Learned;
use crate::goto::order::{List, Of, Order, Shown};
use crate::goto::{Row, RowKind};
use crate::mail::{MailError, sdk};
use crate::times::{self, Custom, Own, Purpose, Writing};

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

    /// Proton's times at the moment `now`, at its offset from UTC (for a moment given by hand: `cera-dev typed --at`).
    pub fn choices_at(&self, now: &Zoned) -> Option<Choices> {
        let offset = chrono::FixedOffset::east_opt(now.offset().seconds())?;
        self.choices(chrono::DateTime::from_timestamp(now.timestamp().as_second(), 0)?.with_timezone(&offset))
    }
}

/// A time typed ("friday 9", "tomorrow 8:30"), read as when to snooze until: a day and a time in the future, the
/// same reading as the Calendar's one line (`cera_calendar::quick`) with no title; a bare day is 09:00, as Proton's
/// times are. None for text that is not a time, so a window shows no row for it (DESIGN.md, Go To's rule 8). GNOME's
/// level reads with it until it draws [`Level`] (TT2); [`Level`] reads every reading of a text (`cera_calendar::typed`).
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

/// What Snooze's level opens with for the accounts a selection touches: the first account's times (Proton works them
/// out the same for each, from the day and the week's first day), and custom times where every account's plan has them,
/// else the labels of those without (`plans`: each account's label and plan). None for no account.
pub fn choices_for(plans: &[(String, Plan)]) -> Option<(Choices, Custom)> {
    let (_, first) = plans.first()?;
    let mut choices = first.choices_now()?;
    let missing: Vec<String> = plans.iter().filter(|(_, plan)| !plan.paid).map(|(label, _)| label.clone()).collect();
    choices.custom = missing.is_empty();
    let custom = match (missing.len(), plans.len()) {
        (0, _) => Custom::All,
        (_, 1) => Custom::None,
        (missing_count, all) if missing_count == all => Custom::None,
        _ => Custom::Missing(missing),
    };
    Some((choices, custom))
}

/// What Enter on a row of Snooze's level does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Snooze until this moment (Unix seconds): the row's own, never the text read again.
    Until(u64),
    /// Custom…: the window with a day and a time.
    Custom,
    /// The row's time has passed while the level was open: nothing done, and said so.
    Passed,
}

/// **Snooze's level** (DESIGN.md, "The conversation"; docs/design/typed-times.md), the same on GNOME and the Mac: with
/// nothing typed, Proton's times ("Snooze Until Tomorrow", its moment under it) and on a paid plan Custom…; typed, the
/// text read as a time (`cera_core::times`), the readings first, Proton's row where a reading is Proton's moment (so
/// `tomorrow` is one row, and a free plan types its way to Proton's own times), then Proton's rows the text names from a
/// word's start (`tom`, `w`, `custom`). Each typed row carries its moment, so Enter snoozes until what it shows.
///
/// **The test** (DESIGN.md, "What Go To is for, and its rules"): from what is on the screen, can the person tell exactly
/// what Enter will do, without remembering anything done earlier in the list? Every row says the whole moment, a dimmed
/// row says why Enter does nothing, and text read as nothing gives no row but the dim line ([`Level::shown`]).
pub struct Level {
    pub list: List,
    choices: Choices,
    custom: Custom,
    writing: Writing,
    order: Order,
}

/// What the field says it takes.
pub const PLACEHOLDER: &str = "Snooze until: pick a time, or type one (fri 14, 2 hours, i morgen)";

impl Level {
    /// The level over `choices` at `now`, typed text read as `writing` says; `clock` writes a time as the desktop does.
    pub fn new(choices: Choices, custom: Custom, writing: Writing, now: &Zoned, clock: &dyn Fn(jiff::civil::Time) -> String) -> Self {
        let mut rows: Vec<Row> = Self::own_of(&choices).iter().map(|own| times::own_row(own, now, clock)).collect();
        if custom.all() {
            rows.push(Row::new(CUSTOM, RowKind::Command, "Snooze Until Custom…"));
        }
        let words = crate::one_list::people::LevelWords { title: "Snooze…".to_owned(), placeholder: PLACEHOLDER.to_owned(), header: None };
        let list = List::new(words, rows);
        let order = Order::new(&list.rows);
        Level { list, choices, custom, writing, order }
    }

    /// The level without Custom…, for a platform with no window for it yet (the Mac): typed times stay.
    #[must_use]
    pub fn without_custom(mut self) -> Self {
        self.list.rows.retain(|row| row.id != CUSTOM);
        self.order = Order::new(&self.list.rows);
        self
    }

    fn own_of(choices: &Choices) -> Vec<Own> {
        choices.times.iter().map(|(until, at)| Own { id: format!("snooze:{}", until.key()), title: format!("Snooze Until {}", until.title()), at: *at }).collect()
    }

    /// The rows read from `text` at `now`, and the dim line where there are none.
    pub fn typed(&self, text: &str, now: &Zoned, clock: &dyn Fn(jiff::civil::Time) -> String) -> times::Typed {
        times::rows(Purpose::Snooze, text, now, self.writing, &Self::own_of(&self.choices), &self.custom, clock)
    }

    /// What shows for `text`: the level's rows in Go To's order, the rows read first; and the dim line under the field
    /// for text read as nothing (not a row: it takes no Return, and a screen reader hears it as the list's state).
    pub fn shown(&self, learned: &Learned, text: &str, now: &Zoned, clock: &dyn Fn(jiff::civil::Time) -> String) -> (Vec<Shown>, Option<String>) {
        let typed = self.typed(text, now, clock);
        let rows = typed.rows.clone();
        let reads = move |_: &str| rows.clone();
        let of = Of { reads: Some(&reads), reads_first: true, ..self.list.of(learned) };
        let shown = self.order.rows(of, text);
        // The line only where nothing at all shows: a name match ("tom") is a row to take.
        let line = if shown.is_empty() { typed.line } else { None };
        (shown, line)
    }

    /// What Enter on the row `id` does at `now`; none for a row that is not the level's.
    pub fn picked(&self, id: &str, now: &Zoned) -> Option<Pick> {
        if id == CUSTOM {
            return self.custom.all().then_some(Pick::Custom);
        }
        if let Some(at) = times::typed_at(Purpose::Snooze, id) {
            let ahead = i64::try_from(at).is_ok_and(|at| at > now.timestamp().as_second());
            return Some(if ahead { Pick::Until(at) } else { Pick::Passed });
        }
        let until = Until::from_key(id.strip_prefix("snooze:")?)?;
        self.choices.times.iter().find(|(known, _)| *known == until).map(|(_, at)| Pick::Until(*at))
    }

    /// Whether Enter on `id` is learned: Proton's rows are; a typed row's moment is never the same twice.
    pub fn learns(id: &str) -> bool {
        times::typed_at(Purpose::Snooze, id).is_none()
    }
}

/// Custom…'s row.
pub const CUSTOM: &str = "snooze:custom";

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

    /// Snooze's level at the design's moment (Wednesday 30 December 2026, 15:00, Copenhagen), on a paid plan or not.
    fn level_at(now: &Zoned, custom: Custom) -> Level {
        let chrono_now = DateTime::parse_from_rfc3339(&now.timestamp().to_string()).expect("a time").with_timezone(&chrono::FixedOffset::east_opt(3600).expect("an offset"));
        let choices = choices(chrono_now, None, custom.all()).expect("choices");
        Level::new(choices, custom, Writing::default(), now, &clock)
    }

    fn clock(time: jiff::civil::Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn design_now() -> Zoned {
        "2026-12-30T15:00:00+01:00[Europe/Copenhagen]".parse().expect("now")
    }

    /// Each row as "title · second line", a dimmed row "title (dimmed: why)"; and the dim line.
    fn rows_of(level: &Level, text: &str) -> (Vec<String>, Option<String>) {
        let (shown, line) = level.shown(&Learned::none(), text, &design_now(), &clock);
        let rows = shown
            .iter()
            .map(|shown| {
                let row = &shown.row;
                match (&row.note, &row.detail) {
                    (Some(note), _) if note.held => format!("{} (dimmed: {})", row.title, note.words),
                    (_, Some(detail)) => format!("{} · {detail}", row.title),
                    _ => row.title.clone(),
                }
            })
            .collect();
        (rows, line)
    }

    fn rows(level: &Level, text: &str) -> Vec<String> {
        rows_of(level, text).0
    }

    /// The design's table "Examples" on a paid plan: the readings first, Proton's row where a reading is Proton's
    /// moment, then Proton's rows the text names from a word's start.
    #[test]
    fn the_level_on_a_paid_plan_shows_the_examples() {
        let now = design_now();
        let paid = level_at(&now, Custom::All);
        assert_eq!(
            rows(&paid, ""),
            [
                "Snooze Until Tomorrow · Thu 31 December, 09:00",
                "Snooze Until Later This Week · Fri 1 January, 09:00",
                "Snooze Until This Weekend · Sat 2 January, 09:00",
                "Snooze Until Next Week · Mon 4 January, 09:00",
                "Snooze Until Custom…",
            ],
            "nothing typed: as always"
        );
        let cases: &[(&[&str], &[&str])] = &[
            (&["2027-01-01 14:00", "1/1-27 14.00", "01-01-2027 kl. 14"], &["Snooze Until Fri 1 January 2027, 14:00 · In 2 days"]),
            (&["9am", "kl. 9.00"], &["Snooze Until Tomorrow · Thu 31 December, 09:00"]),
            (&["9"], &["Snooze Until Tomorrow · Thu 31 December, 09:00", "Snooze Until Wed 30 December, 21:00 · Today, in 6 hours", "Snooze Until Sat 9 January, 09:00 · In 10 days"]),
            (&["14"], &["Snooze Until Thu 31 December, 14:00 · Tomorrow", "Snooze Until Thu 14 January, 09:00 · In 15 days"]),
            (&["5 days", "in 5 days", "5d", "5 dage", "om 5 dage"], &["Snooze Until Next Week · Mon 4 January, 09:00", "Snooze Until Mon 4 January, 15:00 · In 5 days"]),
            (&["2 hours", "2h", "two hours", "2 timer", "om 2 timer", "2t", "to timer"], &["Snooze Until Wed 30 December, 17:00 · Today, in 2 hours"]),
            (&["1 week", "1w", "1 uge", "en uge", "om en uge"], &["Snooze Until Wed 6 January, 09:00 · In 7 days", "Snooze Until Wed 6 January, 15:00 · In 7 days"]),
            (&["90 min", "1.5 hours", "halvanden time", "1,5 t"], &["Snooze Until Wed 30 December, 16:30 · Today, in 1 hour 30 minutes"]),
            (&["3 months", "3 måneder", "om 3 mdr"], &["Snooze Until Tue 30 March, 09:00 · In 90 days", "Snooze Until Tue 30 March, 15:00 · In 90 days"]),
            (&["friday", "fri", "fredag", "på fredag", "fre"], &["Snooze Until Later This Week · Fri 1 January, 09:00"]),
            (&["friday 9", "fredag kl. 9"], &["Snooze Until Later This Week · Fri 1 January, 09:00", "Snooze Until Fri 1 January, 21:00 · In 2 days"]),
            (&["fri 14:30", "fredag 14.30"], &["Snooze Until Fri 1 January, 14:30 · In 2 days"]),
            (&["next friday", "næste fredag"], &["Snooze Until Fri 8 January, 09:00 · In 9 days", "Snooze Until Later This Week · Fri 1 January, 09:00"]),
            (&["tuesday next week", "tirsdag i næste uge"], &["Snooze Until Tue 5 January, 09:00 · In 6 days"]),
            (&["3/4"], &["Snooze Until Sat 3 April, 09:00 · In 94 days", "Snooze Until Thu 4 March, 09:00 · In 64 days"]),
            (&["half past 2", "halv 3", "halv tre"], &["Snooze Until Thu 31 December, 14:30 · Tomorrow", "Snooze Until Thu 31 December, 02:30 · Tomorrow"]),
            (&["quarter past 8", "kvart over 8"], &["Snooze Until Thu 31 December, 08:15 · Tomorrow", "Snooze Until Wed 30 December, 20:15 · Today, in 5 hours 15 minutes"]),
            (&["week 2", "uge 2", "i uge 2"], &["Snooze Until Mon 11 January, 09:00 · Week 2 · In 12 days"]),
            (&["friday week 2", "fredag i uge 2"], &["Snooze Until Fri 15 January, 09:00 · Week 2 · In 16 days"]),
            (&["tonight", "i aften"], &["Snooze Until Wed 30 December, 19:00 · Today, in 4 hours"]),
            (&["friday afternoon", "fredag eftermiddag"], &["Snooze Until Fri 1 January, 13:00 · In 2 days"]),
            (&["monday morning", "mandag morgen"], &["Snooze Until Next Week · Mon 4 January, 09:00"]),
            (&["next month", "næste måned"], &["Snooze Until Later This Week · Fri 1 January, 09:00"]),
            (&["weekend", "i weekenden"], &["Snooze Until This Weekend · Sat 2 January, 09:00"]),
            (&["1430", "kl 1430"], &["Snooze Until Thu 31 December, 14:30 · Tomorrow"]),
            (&["tomorow", "i mogren"], &["Snooze Until Tomorrow · Thu 31 December, 09:00"]),
            (&["firday 14", "fredga 14"], &["Snooze Until Fri 1 January, 14:00 · In 2 days"]),
            (&["frid", "fred"], &["Snooze Until Later This Week · Fri 1 January, 09:00"]),
            (&["today 8", "i dag 8"], &["Snooze Until Wed 30 December, 20:00 · Today, in 5 hours"]),
            (&["today 08:00", "i dag kl. 08.00"], &["Snooze Until Wed 30 December, 08:00 (dimmed: has passed)"]),
            (&["2026-12-01"], &["Snooze Until Tue 1 December 2026, 09:00 (dimmed: has passed)"]),
            (&["yesterday", "i går"], &["Snooze Until Tue 29 December, 09:00 (dimmed: has passed)"]),
            (&["custom"], &["Snooze Until Custom…"]),
            // `tomorrow` is Proton's row once, not Proton's and a typed one.
            (&["tomorrow", "i morgen"], &["Snooze Until Tomorrow · Thu 31 December, 09:00"]),
            (&["next week"], &["Snooze Until Next Week · Mon 4 January, 09:00"]),
            // A name counts beside a reading only from a word's start: "sun" drags nothing in through "Snooze Until".
            (&["sun"], &["Snooze Until Sun 3 January, 09:00 · In 4 days"]),
        ];
        for (texts, expected) in cases {
            for text in *texts {
                assert_eq!(rows(&paid, text), *expected, "{text:?}");
            }
        }
        assert_eq!(rows(&paid, "tom")[0], "Snooze Until Tomorrow · Thu 31 December, 09:00", "by name, as Go To ranks it");
        let w = rows(&paid, "w");
        for name in ["Snooze Until This Weekend · Sat 2 January, 09:00", "Snooze Until Next Week · Mon 4 January, 09:00", "Snooze Until Later This Week · Fri 1 January, 09:00"] {
            assert!(w.contains(&name.to_owned()), "w: {w:?}");
        }
        // Text read as nothing: no row, the dim line.
        assert_eq!(rows_of(&paid, "31/2"), (Vec::new(), Some("31 February is not a date.".to_owned())));
        assert_eq!(rows_of(&paid, "31. februar").1.as_deref(), Some("31 February is not a date."));
        assert_eq!(rows_of(&paid, "thursday 1 january 2027").1.as_deref(), Some("1 January 2027 is a Friday."));
        for text in ["friday 25:00", "call friday", "fredag med Anna"] {
            assert_eq!(rows_of(&paid, text), (Vec::new(), Some("Not read as a time. Try “fri 14”, “2 hours” or “3/1 9:00”.".to_owned())), "{text:?}");
        }
        assert_eq!(rows_of(&paid, "").1, None, "nothing typed says nothing");
    }

    /// On a free plan, Proton's own times only, reached by any words that mean them; a time that is not one of them is
    /// the one dimmed row, saying why; Custom… is left out.
    #[test]
    fn a_free_plan_types_its_way_to_protons_times() {
        let now = design_now();
        let free = level_at(&now, Custom::None);
        assert!(!rows(&free, "").iter().any(|row| row.contains("Custom")), "no Custom… on a free plan");
        let cases: &[(&str, &str)] = &[
            ("9am", "Snooze Until Tomorrow · Thu 31 December, 09:00"),
            ("friday", "Snooze Until Later This Week · Fri 1 January, 09:00"),
            ("fredag", "Snooze Until Later This Week · Fri 1 January, 09:00"),
            ("weekend", "Snooze Until This Weekend · Sat 2 January, 09:00"),
            ("monday morning", "Snooze Until Next Week · Mon 4 January, 09:00"),
            ("tomorow", "Snooze Until Tomorrow · Thu 31 December, 09:00"),
            ("9", "Snooze Until Tomorrow · Thu 31 December, 09:00"),
            ("5 dage", "Snooze Until Next Week · Mon 4 January, 09:00"),
            ("friday 9", "Snooze Until Later This Week · Fri 1 January, 09:00"),
            ("next friday", "Snooze Until Later This Week · Fri 1 January, 09:00"),
        ];
        for (text, expected) in cases {
            assert_eq!(rows(&free, text), [*expected], "{text:?}");
        }
        for (text, expected) in [
            ("2 hours", "Snooze Until Wed 30 December, 17:00 (dimmed: Custom times need a paid Proton plan)"),
            ("fri 14:30", "Snooze Until Fri 1 January, 14:30 (dimmed: Custom times need a paid Proton plan)"),
            ("2027-01-01 14:00", "Snooze Until Fri 1 January 2027, 14:00 (dimmed: Custom times need a paid Proton plan)"),
            ("uge 2", "Snooze Until Mon 11 January, 09:00 (dimmed: Custom times need a paid Proton plan)"),
        ] {
            assert_eq!(rows(&free, text), [expected], "{text:?}");
        }
        // A free plan never gets a row that sends another time than Proton's.
        let own: Vec<u64> = free.choices.times.iter().map(|(_, at)| *at).collect();
        for text in ["9", "14", "2 hours", "3/4", "fri 14:30", "next friday", "1 week", "half past 2", "tonight", "week 2", "1430"] {
            let (shown, _) = free.shown(&Learned::none(), text, &now, &clock);
            for shown in shown {
                match free.picked(&shown.row.id, &now) {
                    Some(Pick::Until(at)) => assert!(own.contains(&at) || shown.row.is_held(), "{text:?}: {}", shown.row.title),
                    Some(Pick::Custom) => panic!("{text:?}: Custom… on a free plan"),
                    _ => {}
                }
            }
        }
        // Several accounts, one free: the one without is named.
        let several = level_at(&now, Custom::Missing(vec!["Work".to_owned()]));
        let (shown, _) = several.shown(&Learned::none(), "2 hours", &now, &clock);
        let note = shown[0].row.note.clone().expect("a note");
        assert_eq!((note.words.as_str(), note.accounts.as_slice(), note.held), ("Work has no custom times", &["Work".to_owned()][..], true));
    }

    /// Return does the moment the row shows: a typed row carries its Unix second, Proton's row its time; a row whose
    /// time passed while the level was open does nothing.
    #[test]
    fn return_does_the_moment_the_row_shows() {
        let now = design_now();
        let paid = level_at(&now, Custom::All);
        let (shown, _) = paid.shown(&Learned::none(), "2 hours", &now, &clock);
        let row = &shown[0].row;
        let expected = u64::try_from("2026-12-30T17:00:00+01:00[Europe/Copenhagen]".parse::<Zoned>().expect("a time").timestamp().as_second()).expect("ahead");
        assert_eq!(row.id, format!("snooze:at:{expected}"));
        assert_eq!(paid.picked(&row.id, &now), Some(Pick::Until(expected)));
        let later: Zoned = "2026-12-30T17:01:00+01:00[Europe/Copenhagen]".parse().expect("later");
        assert_eq!(paid.picked(&row.id, &later), Some(Pick::Passed), "the row's time has passed");
        assert_eq!(paid.picked("snooze:tomorrow", &later), Some(Pick::Until(paid.choices.times[0].1)), "Proton's row keeps its time");
        assert_eq!(paid.picked(CUSTOM, &now), Some(Pick::Custom));
        assert!(Level::learns("snooze:tomorrow") && !Level::learns(&row.id), "a typed row is not learned");
        let free = level_at(&now, Custom::None);
        assert_eq!(free.picked(CUSTOM, &now), None);
    }

    /// The level's typed rows across the clock changes in Copenhagen and the new year (`read_time`'s cases).
    #[test]
    fn the_levels_rows_across_clock_changes_and_the_new_year() {
        let at = |now: &Zoned, text: &str| -> Option<u64> {
            let level = level_at(now, Custom::All);
            let (shown, _) = level.shown(&Learned::none(), text, now, &clock);
            match level.picked(&shown.first()?.row.id, now)? {
                Pick::Until(at) => Some(at),
                _ => None,
            }
        };
        let second = |text: &str| u64::try_from(text.parse::<Zoned>().expect("a time").timestamp().as_second()).expect("ahead");
        let spring: Zoned = "2025-03-29T22:30:00+01:00[Europe/Copenhagen]".parse().expect("spring");
        assert_eq!(at(&spring, "tomorrow 9:30"), Some(second("2025-03-30T09:30:00+02:00[Europe/Copenhagen]")));
        let autumn: Zoned = "2025-10-25T22:30:00+02:00[Europe/Copenhagen]".parse().expect("autumn");
        assert_eq!(at(&autumn, "tomorrow 9:30"), Some(second("2025-10-26T09:30:00+01:00[Europe/Copenhagen]")));
        let eve: Zoned = "2025-12-31T22:30:00+01:00[Europe/Copenhagen]".parse().expect("eve");
        assert_eq!(at(&eve, "tomorrow 14:00"), Some(second("2026-01-01T14:00:00+01:00[Europe/Copenhagen]")));
        assert_eq!(at(&eve, "friday 9:30"), Some(second("2026-01-02T09:30:00+01:00[Europe/Copenhagen]")));
        let noon: Zoned = "2025-01-06T12:00:00+01:00[Europe/Copenhagen]".parse().expect("noon");
        assert_eq!(at(&noon, "today 8:00"), None, "08:00 today has passed: dimmed, Enter does nothing");
        assert_eq!(at(&noon, "friday 9 for 2 hours"), None, "a length is no snooze time");
        assert_eq!(at(&noon, "lunch with Anna friday 9"), None, "a title is no time");
    }
}
