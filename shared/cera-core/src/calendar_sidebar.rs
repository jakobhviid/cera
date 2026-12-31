//! **The Calendar window's sidebar, its rules and words** (DESIGN.md, "The Calendar window", Sidebar; the calendar
//! review's finding 9): how the mini month marks the period shown, and which headings the calendars' list has. Both
//! apps read this; the windows only draw it.

use cera_calendar::view::{Period, View};
use jiff::civil::Date;

use crate::calendar::CalendarKind;

/// How a day of the mini month shows what the grid shows. Today is marked apart, always (the accent's circle), so
/// today and the day shown never look alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    /// A day of the week shown: a band across the week, rounded at its first and last day.
    Band { first: bool, last: bool },
    /// The day shown in Day: a ring.
    Ring,
}

/// The marks of the mini month's days (`mini`, its six weeks), for the period the grid shows (`shown`): Week's days
/// banded, Day's day ringed, nothing in Month, Year and Agenda, whose period is the month or year itself and needs no
/// map (Google's and Calendar.app's mini months do the same). A day outside the mini month's weeks is not there to mark.
pub fn marks(mini: &Period, shown: &Period) -> Vec<Mark> {
    (0..mini.days)
        .map(|at| {
            let date = mini.day(at);
            match shown.view {
                View::Week if shown.contains(date) => Mark::Band { first: date == shown.first || at % 7 == 0, last: date == shown.last() || at % 7 == 6 },
                View::Day if date == shown.anchor => Mark::Ring,
                _ => Mark::None,
            }
        })
        .collect()
}

/// The words a mini month's day is named by for a screen reader, with its mark: "Wednesday 30 December 2026, today,
/// in the week shown".
pub fn day_name(date: Date, today: Date, mark: Mark, names: &cera_calendar::view::DateNames) -> String {
    let mut name = names.day_in_full(date, true);
    if date == today {
        name.push_str(", today");
    }
    match mark {
        Mark::Band { .. } => name.push_str(", in the week shown"),
        Mark::Ring => name.push_str(", the day shown"),
        Mark::None => {}
    }
    name
}

/// A kind of calendar's heading in the sidebar, as Proton's web calendar groups them.
pub fn kind_title(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Mine => "My Calendars",
        CalendarKind::Shared => "Shared with Me",
        CalendarKind::Subscribed => "Subscribed",
        CalendarKind::Holidays => "Holidays",
    }
}

/// Whether an account's calendars show their kinds' headings (My Calendars, Shared with Me, Subscribed, Holidays):
/// only where the account has calendars of two kinds or more, since a heading over the only group says nothing
/// (calendar review, finding 9); and where the account has no heading of its own (one account open), so the list is
/// never without one (decided by the agent, 2026-12-30: Calendar.app heads a lone account's list too).
pub fn kind_headings(kinds: &[CalendarKind], account_headed: bool) -> bool {
    let mut distinct: Vec<CalendarKind> = kinds.to_vec();
    distinct.sort();
    distinct.dedup();
    distinct.len() >= 2 || (!account_headed && !distinct.is_empty())
}

#[cfg(test)]
mod tests {
    use cera_calendar::view::DateNames;
    use super::*;
    use jiff::civil::{Weekday, date};

    fn period(view: View, anchor: Date) -> Period {
        Period::new(view, anchor, Weekday::Monday, 7)
    }

    /// Week bands its seven days, the first and last rounded; Day rings its day; Month and Year mark nothing.
    #[test]
    fn the_mini_month_marks_the_week_or_the_day_shown() {
        let mini = period(View::Month, date(2026, 12, 1));
        let week = marks(&mini, &period(View::Week, date(2026, 12, 30)));
        let banded: Vec<usize> = week.iter().enumerate().filter(|(_, mark)| matches!(mark, Mark::Band { .. })).map(|(at, _)| at).collect();
        assert_eq!(banded, (28..35).collect::<Vec<_>>(), "28 December to 3 January, the mini month's fifth row");
        assert_eq!(week[28], Mark::Band { first: true, last: false });
        assert_eq!(week[34], Mark::Band { first: false, last: true });
        let day = marks(&mini, &period(View::Day, date(2026, 12, 13)));
        assert_eq!(day.iter().filter(|mark| **mark == Mark::Ring).count(), 1);
        let at = (0..mini.days).position(|at| mini.day(at) == date(2026, 12, 13)).expect("in the mini month");
        assert_eq!(day[at], Mark::Ring);
        for view in [View::Month, View::Year, View::Agenda] {
            assert!(marks(&mini, &period(view, date(2026, 12, 13))).iter().all(|mark| *mark == Mark::None), "{view:?}");
        }
        let away = marks(&mini, &period(View::Week, date(2027, 3, 3)));
        assert!(away.iter().all(|mark| *mark == Mark::None), "a week the mini month does not hold marks nothing");
        // The working week (Monday to Friday) in a mini month whose weeks start on Sunday: its five days, rounded.
        let sunday = Period::new(View::Month, date(2026, 12, 1), Weekday::Sunday, 7);
        let working = marks(&sunday, &Period::new(View::Week, date(2026, 12, 30), Weekday::Sunday, 5));
        let banded: Vec<Mark> = working.into_iter().filter(|mark| *mark != Mark::None).collect();
        assert_eq!(banded.len(), 5);
        assert_eq!(banded[0], Mark::Band { first: true, last: false });
        assert_eq!(banded[4], Mark::Band { first: false, last: true });
    }

    #[test]
    fn a_day_is_named_with_its_mark() {
        let today = date(2026, 12, 30);
        assert_eq!(day_name(today, today, Mark::Band { first: false, last: false }, &DateNames::default()), "Wednesday 30 December 2026, today, in the week shown");
        assert_eq!(day_name(date(2026, 12, 13), today, Mark::Ring, &DateNames::default()), "Sunday 13 December 2026, the day shown");
        assert_eq!(day_name(date(2026, 12, 13), today, Mark::None, &DateNames::default()), "Sunday 13 December 2026");
    }

    /// A kind's heading only where the account has two kinds, or is the only account (no heading of its own).
    #[test]
    fn kind_headings_show_only_where_they_tell_groups_apart() {
        use CalendarKind::*;
        assert!(!kind_headings(&[Mine, Mine], true), "one kind under the account's heading: none");
        assert!(kind_headings(&[Mine, Shared], true));
        assert!(kind_headings(&[Holidays, Mine, Mine], true));
        assert!(kind_headings(&[Mine], false), "one account, no heading of its own: the kind heads the list");
        assert!(!kind_headings(&[], false));
        assert_eq!(kind_title(Subscribed), "Subscribed");
    }
}
