//! Insert ▸ Free Times… in the composer (DESIGN.md, "Moving between the windows", 6): a small week from today, in
//! half hours from morning to evening, the person's busy times shaded from what the store holds of their calendars
//! (no request to Proton), the person marking the slots they offer; the slots are put into the message as words,
//! "Tuesday 14:00 to 15:00, Wednesday 10:00 to 11:30 (Copenhagen)", in the person's clock and zone.
//!
//! The rule is here, so both platforms offer the same week and write the same words; a window draws the grid and
//! hands back the cells marked.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{ToSpan, Zoned};

use crate::calendar::{CalendarInfo, CalendarKind, EventOccurrence};
use crate::invitations::Answer;

/// How many days the week shows, today first.
pub const DAYS: usize = 7;
/// The first hour shown, and the hour the last cell ends.
pub const FIRST_HOUR: i8 = 8;
pub const LAST_HOUR: i8 = 20;
/// Minutes in one cell.
pub const CELL_MINUTES: i32 = 30;
/// Cells in one day's column.
pub const CELLS: usize = ((LAST_HOUR - FIRST_HOUR) as usize) * 60 / (CELL_MINUTES as usize);

/// One cell's state as the grid shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing in the calendars: markable.
    Free,
    /// An event the person goes to, or may: shaded, still markable (the person knows best).
    Busy,
    /// Already past: not markable.
    Past,
}

/// The week the dialog shows: its days, today first, and each day's cells, the first at [`FIRST_HOUR`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Week {
    pub days: Vec<Date>,
    pub cells: Vec<Vec<Cell>>,
    pub zone: TimeZone,
}

/// The calendars whose events make the person busy, by each one's "Show others when I'm busy" (`MakesUserBusy`), for
/// every kind (the maintainer, 2027-01-01, D-0086): a subscription switched on counts, one left off does not, and the
/// person's own and shared calendars follow their switch too. `shows_busy` is the setting as the store keeps it;
/// where it is not known, Proton's default for a new calendar of the kind stands (on for one's own and a shared one,
/// off for a subscription and Proton's holidays, as `calendar::adding` makes them). A disabled calendar never counts.
pub fn counted(calendars: &[CalendarInfo], shows_busy: &dyn Fn(&CalendarInfo) -> Option<bool>) -> Vec<CalendarInfo> {
    calendars
        .iter()
        .filter(|calendar| !calendar.disabled)
        .filter(|calendar| shows_busy(calendar).unwrap_or(matches!(calendar.kind, CalendarKind::Mine | CalendarKind::Shared)))
        .cloned()
        .collect()
}

/// The span the week covers, from the start of today to the end of its last day, for the store's read.
pub fn span(now: &Zoned) -> (Zoned, Zoned) {
    let first = now.date();
    let at = |date: Date| date.to_zoned(now.time_zone().clone()).unwrap_or_else(|_| now.clone());
    (at(first), at(first.saturating_add((DAYS as i64).days())))
}

/// When a cell starts on its day.
pub fn cell_start(cell: usize) -> Time {
    let minutes = i32::from(FIRST_HOUR) * 60 + cell as i32 * CELL_MINUTES;
    Time::constant((minutes / 60) as i8, (minutes % 60) as i8, 0, 0)
}

/// When a cell ends (the last cell's end is [`LAST_HOUR`]).
pub fn cell_end(cell: usize) -> Time {
    let minutes = i32::from(FIRST_HOUR) * 60 + (cell as i32 + 1) * CELL_MINUTES;
    Time::constant((minutes / 60).min(23) as i8, if minutes / 60 > 23 { 59 } else { (minutes % 60) as i8 }, 0, 0)
}

/// When a cell on `day` starts and ends in `zone`.
fn cell_span(day: Date, cell: usize, zone: &TimeZone) -> Option<(Zoned, Zoned)> {
    let from = day.to_datetime(cell_start(cell)).to_zoned(zone.clone()).ok()?;
    let to = from.checked_add(i64::from(CELL_MINUTES).minutes()).ok()?;
    Some((from, to))
}

/// An event's own busy or free, where its text says one (`TRANSP`, RFC 5545, 3.8.2.7, in any of its parts): `true` for
/// free (`TRANSPARENT`), `false` for busy (`OPAQUE`); none where it says neither. Proton keeps it in the calendar's
/// signed part where an import or an invitation carries it, though its web calendar never sets it.
pub fn own_free(texts: &[String]) -> Option<bool> {
    texts.iter().find_map(|ics| {
        // Lines folded at 75 octets are joined first (RFC 5545, 3.1).
        let unfolded = ics.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "").replace("\n\t", "");
        unfolded.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if !name.split(';').next()?.trim().eq_ignore_ascii_case("TRANSP") {
                return None;
            }
            match value.trim().to_ascii_uppercase().as_str() {
                "TRANSPARENT" => Some(true),
                "OPAQUE" => Some(false),
                _ => None,
            }
        })
    })
}

/// Whether an occurrence makes the person busy, `free` being its own busy or free ([`own_free`]): a timed event unless
/// it says free, an all-day one only where it says busy; never a cancelled one, nor one the person declined (D-0056).
/// The one rule of the Free Times week and of Find a Time's count of the organiser (D-0132).
pub fn makes_busy(occurrence: &EventOccurrence, free: Option<bool>) -> bool {
    use cera_calendar::recurrence::When;
    let declined = occurrence.invited.is_some_and(|invited| invited.answer == Some(Answer::No));
    if occurrence.cancelled || declined {
        return false;
    }
    match occurrence.occurrence.when {
        When::Timed { .. } => free != Some(true),
        When::AllDay { .. } => free == Some(false),
    }
}

/// The busy slots of `occurrences` that make the person busy ([`makes_busy`]), as Proton gives other people's
/// (`cera_calendar::busy::Slot`: an all-day one's are the UTC midnights of its first day and the day after its last),
/// for Find a Time to count the organiser like an invitee (D-0132).
pub fn busy_slots(occurrences: &[EventOccurrence], own_free: &dyn Fn(&EventOccurrence) -> Option<bool>) -> Vec<cera_calendar::busy::Slot> {
    use cera_calendar::busy::Slot;
    use cera_calendar::recurrence::When;
    let midnight = |date: Date| date.to_zoned(TimeZone::UTC).map(|at| at.timestamp().as_second());
    occurrences
        .iter()
        .filter(|occurrence| makes_busy(occurrence, own_free(occurrence)))
        .filter_map(|occurrence| match &occurrence.occurrence.when {
            When::Timed { start, end } => Some(Slot { start: start.timestamp().as_second(), end: end.timestamp().as_second(), all_day: false }),
            When::AllDay { first, last } => Some(Slot { start: midnight(*first).ok()?, end: midnight(last.saturating_add(1.days())).ok()?, all_day: true }),
        })
        .collect()
}

/// The week from `now`, its busy cells from `occurrences` (as the store holds them for [`span`]), each event's own
/// busy or free from `own_free` ([`own_free`], by the event) (the maintainer, 2027-01-01, D-0056): a timed event
/// shades every cell it touches unless it says free, an all-day event (a birthday, a trip marked for the day) the
/// cells of its days only where it says busy, as Google Calendar, Apple Calendar and Outlook count them; a cancelled
/// event, or one the person declined, never. Cells before `now` today are past.
pub fn week(now: &Zoned, occurrences: &[EventOccurrence], own_free: &dyn Fn(&EventOccurrence) -> Option<bool>) -> Week {
    use cera_calendar::recurrence::When;
    let zone = now.time_zone().clone();
    let days: Vec<Date> = (0..DAYS as i64).map(|day| now.date().saturating_add(day.days())).collect();
    let mut cells = vec![vec![Cell::Free; CELLS]; DAYS];
    for occurrence in occurrences {
        if !makes_busy(occurrence, own_free(occurrence)) {
            continue;
        }
        let (start, end) = match &occurrence.occurrence.when {
            When::Timed { start, end } => (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone())),
            When::AllDay { first, last } => {
                let Ok(start) = first.to_zoned(zone.clone()) else { continue };
                let Ok(end) = last.saturating_add(1.days()).to_zoned(zone.clone()) else { continue };
                (start, end)
            }
        };
        for (index, day) in days.iter().enumerate() {
            for (cell, state) in cells[index].iter_mut().enumerate() {
                let Some((from, to)) = cell_span(*day, cell, &zone) else { continue };
                if start < to && from < end {
                    *state = Cell::Busy;
                }
            }
        }
    }
    if let Some(today) = cells.first_mut() {
        for (cell, state) in today.iter_mut().enumerate() {
            if cell_span(now.date(), cell, &zone).is_some_and(|(_, ends)| ends <= *now) {
                *state = Cell::Past;
            }
        }
    }
    Week { days, cells, zone }
}

/// One slot offered: a day and the times it runs between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub day: Date,
    pub from: Time,
    pub to: Time,
}

/// The slots the marked cells make, each run of marked cells on a day one slot, in the order of the days. `marked`
/// is one column per day of `week`, a cell past ignored.
pub fn slots(week: &Week, marked: &[Vec<bool>]) -> Vec<Slot> {
    let mut found = Vec::new();
    for (index, day) in week.days.iter().enumerate() {
        let Some(column) = marked.get(index) else { continue };
        let mut run: Option<usize> = None;
        for cell in 0..=CELLS {
            let on = column.get(cell).copied().unwrap_or(false) && week.cells[index].get(cell).is_some_and(|state| *state != Cell::Past);
            match (on, run) {
                (true, None) => run = Some(cell),
                (false, Some(first)) => {
                    found.push(Slot { day: *day, from: cell_start(first), to: cell_end(cell - 1) });
                    run = None;
                }
                _ => {}
            }
        }
    }
    found
}

/// The words put into the message: each slot by its weekday and times in the person's `clock`, one after another,
/// the zone's city after them ("Tuesday 14:00 to 15:00, Wednesday 10:00 to 11:30 (Copenhagen)"). None for no slot.
pub fn words(slots: &[Slot], zone: &TimeZone, clock: &dyn Fn(Time) -> String) -> Option<String> {
    if slots.is_empty() {
        return None;
    }
    let said = slots.iter().map(|slot| format!("{} {} to {}", slot.day.strftime("%A"), clock(slot.from), clock(slot.to))).collect::<Vec<_>>().join(", ");
    let city = crate::calendar_window::city_of(zone.iana_name().unwrap_or("UTC"));
    Some(format!("{said} ({city})"))
}

/// What a screen reader is told of one cell: "Tuesday 14:00 to 14:30, busy".
pub fn cell_said(week: &Week, day: usize, cell: usize, marked: bool, clock: &dyn Fn(Time) -> String) -> String {
    let state = match (week.cells.get(day).and_then(|cells| cells.get(cell)), marked) {
        (Some(Cell::Past), _) => ", past",
        (_, true) => ", offered",
        (Some(Cell::Busy), false) => ", busy",
        _ => "",
    };
    let name = week.days.get(day).map(|day| day.strftime("%A").to_string()).unwrap_or_default();
    format!("{name} {} to {}{state}", clock(cell_start(cell)), clock(cell_end(cell)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_calendar::recurrence::{Moment, Occurrence, When};

    fn zone() -> TimeZone {
        TimeZone::get("Europe/Copenhagen").unwrap()
    }

    fn at(day: i8, hour: i8, minute: i8) -> Zoned {
        jiff::civil::date(2027, 1, day).at(hour, minute, 0, 0).to_zoned(zone()).unwrap()
    }

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    fn event(start: Zoned, end: Zoned) -> EventOccurrence {
        EventOccurrence {
            calendar_id: "c".into(),
            uid: None,
            event_id: "e".into(),
            summary: "Test".into(),
            location: None,
            description: None,
            recurring: false,
            changed_occurrence: false,
            cancelled: false,
            occurrence: Occurrence { moment: Moment::At(start.timestamp()), when: When::Timed { start, end } },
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
        }
    }

    #[test]
    fn the_week_starts_today_and_shades_what_the_person_goes_to() {
        // Monday 4 January 2027, 09:10.
        let now = at(4, 9, 10);
        let mut declined = event(at(5, 12, 0), at(5, 13, 0));
        declined.invited = Some(crate::calendar::Invited { answer: Some(Answer::No) });
        let mut cancelled = event(at(5, 15, 0), at(5, 16, 0));
        cancelled.cancelled = true;
        let shown = week(&now, &[event(at(5, 10, 15), at(5, 11, 0)), declined, cancelled], &|_| None);
        assert_eq!(shown.days.len(), DAYS);
        assert_eq!(shown.days[0], jiff::civil::date(2027, 1, 4));
        // 08:00 to 09:00 today is past; 09:00 to 09:30 has not ended.
        assert_eq!(&shown.cells[0][..3], &[Cell::Past, Cell::Past, Cell::Free]);
        // 10:15 to 11:00 touches 10:00 and 10:30.
        assert_eq!(&shown.cells[1][3..7], &[Cell::Free, Cell::Busy, Cell::Busy, Cell::Free]);
        assert!(shown.cells[1][8..].iter().all(|cell| *cell == Cell::Free), "a declined or cancelled event leaves the time free");
    }

    #[test]
    fn an_events_own_busy_or_free_is_honoured() {
        // Monday 4 January 2027, 07:00.
        let now = at(4, 7, 0);
        let all_day = |id: &str, day: i8| {
            let mut event = event(at(day, 0, 0), at(day, 0, 0));
            event.event_id = id.into();
            let first = jiff::civil::date(2027, 1, day);
            event.occurrence = Occurrence { moment: Moment::Day(first), when: When::AllDay { first, last: first } };
            event
        };
        let timed = |id: &str, day: i8| {
            let mut event = event(at(day, 10, 0), at(day, 11, 0));
            event.event_id = id.into();
            event
        };
        let said = |occurrence: &EventOccurrence| match occurrence.event_id.as_str() {
            "busy-day" => Some(false),
            "free-meeting" => Some(true),
            _ => None,
        };
        let shown = week(&now, &[all_day("birthday", 5), all_day("busy-day", 6), timed("meeting", 7), timed("free-meeting", 8)], &said);
        assert!(shown.cells[1].iter().all(|cell| *cell == Cell::Free), "an all-day event that says nothing leaves the day free");
        assert!(shown.cells[2].iter().all(|cell| *cell == Cell::Busy), "an all-day event marked busy shades its whole day");
        assert_eq!(&shown.cells[3][4..6], &[Cell::Busy, Cell::Busy], "a timed event that says nothing is busy");
        assert!(shown.cells[4].iter().all(|cell| *cell == Cell::Free), "a timed event marked free leaves the time free");
    }

    /// Free Times counts a calendar by its "Show others when I'm busy", whatever its kind (D-0086); Proton's default
    /// for the kind where the store does not say; never a disabled one.
    #[test]
    fn a_calendar_counts_by_its_show_others_when_im_busy() {
        let calendar = |id: &str, kind: CalendarKind, disabled: bool| CalendarInfo {
            id: id.to_owned(),
            name: id.to_owned(),
            color: "#000000".to_owned(),
            kind,
            email: String::new(),
            owner: String::new(),
            shown_at_proton: true,
            member_id: String::new(),
            description: String::new(),
            writable: false,
            disabled,
        };
        let calendars = [
            calendar("own on", CalendarKind::Mine, false),
            calendar("own off", CalendarKind::Mine, false),
            calendar("own unknown", CalendarKind::Mine, false),
            calendar("shared unknown", CalendarKind::Shared, false),
            calendar("subscription on", CalendarKind::Subscribed, false),
            calendar("subscription off", CalendarKind::Subscribed, false),
            calendar("subscription unknown", CalendarKind::Subscribed, false),
            calendar("holidays unknown", CalendarKind::Holidays, false),
            calendar("holidays on", CalendarKind::Holidays, false),
            calendar("disabled on", CalendarKind::Mine, true),
        ];
        let setting = |calendar: &CalendarInfo| {
            let id = calendar.id.as_str();
            if id.ends_with(" on") {
                Some(true)
            } else if id.ends_with(" off") {
                Some(false)
            } else {
                None
            }
        };
        let ids: Vec<String> = counted(&calendars, &setting).into_iter().map(|calendar| calendar.id).collect();
        assert_eq!(ids, ["own on", "own unknown", "shared unknown", "subscription on", "holidays on"]);
    }

    #[test]
    fn an_events_transp_is_read_from_its_text() {
        let ics = |line: &str| vec![format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\n{line}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")];
        assert_eq!(own_free(&ics("TRANSP:TRANSPARENT")), Some(true));
        assert_eq!(own_free(&ics("TRANSP:OPAQUE")), Some(false));
        assert_eq!(own_free(&ics("transp:transparent")), Some(true), "names and values without case");
        assert_eq!(own_free(&ics("SUMMARY:TRANSP:OPAQUE")), None, "only the property itself");
        assert_eq!(own_free(&ics("DESCRIPTION:x")), None, "an event that says neither");
        assert_eq!(own_free(&["BEGIN:VEVENT\r\nTRANSP:TRANS\r\n PARENT\r\nEND:VEVENT".to_owned()]), Some(true), "a folded line");
    }

    #[test]
    fn marked_cells_make_slots_and_words() {
        let now = at(4, 7, 0);
        let shown = week(&now, &[], &|_| None);
        let mut marked = vec![vec![false; CELLS]; DAYS];
        // Tuesday 14:00 to 15:00, Wednesday 10:00 to 11:30.
        marked[1][12] = true;
        marked[1][13] = true;
        marked[2][4..7].iter_mut().for_each(|cell| *cell = true);
        let offered = slots(&shown, &marked);
        assert_eq!(offered.len(), 2);
        assert_eq!(words(&offered, &zone(), &clock).as_deref(), Some("Tuesday 14:00 to 15:00, Wednesday 10:00 to 11:30 (Copenhagen)"));
        assert_eq!(words(&[], &zone(), &clock), None);
        // The last cell runs to the evening's end.
        let mut late = vec![vec![false; CELLS]; DAYS];
        late[3][CELLS - 1] = true;
        assert_eq!(slots(&shown, &late)[0].to, Time::constant(LAST_HOUR, 0, 0, 0));
    }

    #[test]
    fn a_past_cell_is_never_offered() {
        let now = at(4, 12, 0);
        let shown = week(&now, &[], &|_| None);
        let mut marked = vec![vec![false; CELLS]; DAYS];
        marked[0].iter_mut().for_each(|cell| *cell = true);
        assert_eq!(slots(&shown, &marked)[0].from, Time::constant(12, 0, 0, 0));
        assert_eq!(cell_said(&shown, 0, 0, true, &clock), "Monday 08:00 to 08:30, past");
        assert_eq!(cell_said(&shown, 1, 0, false, &clock), "Tuesday 08:00 to 08:30");
    }
}
