//! The calendar's layout, computed in the core so both platforms draw the same (ARCHITECTURE.md, "Calendar"): where an
//! event goes in a day of the time grid, which days and row a bar takes in the all-day row or a week of the month, and
//! where "+N more" goes.
//!
//! Ported from Proton's web calendar (WebClients, GPL-3.0, `applications/calendar/src/app/components/calendar/`:
//! `layout.ts`, `sortLayout.ts`, `splitDayEventsInInterval.ts`, `splitTimeGridEventsPerDay.ts`,
//! `useDayGridEventLayout.ts`), so Cera orders events and lays out its rows of days as Proton does; its tests are
//! ported with it. The time grid's overlaps are Cera's own ([`stack`]: a later event drawn over an earlier one,
//! indented, instead of the web calendar's columns for the whole group; the calendar review's finding 1).
//!
//! Times are local wall-clock minutes since 1970-01-01 00:00 ([`Minutes`]): the core turns an event's instants into
//! the zone shown before laying out, as the web calendar does with its "local times".

use std::collections::BTreeMap;

/// A local wall-clock time, in minutes since 1970-01-01 00:00 in the zone shown.
pub type Minutes = i64;

pub const MINUTES_PER_DAY: Minutes = 24 * 60;

/// The shortest an event is drawn in the week's time grid, in minutes, so a short one can still be read and clicked.
pub const MIN_DURATION: Minutes = 15;

/// The day a time falls on, as days since 1970-01-01.
pub fn day_of(time: Minutes) -> i64 {
    time.div_euclid(MINUTES_PER_DAY)
}

fn start_of_day(time: Minutes) -> Minutes {
    day_of(time) * MINUTES_PER_DAY
}

/// The last minute of the day, standing for the web calendar's 23:59:59.999.
fn end_of_day(time: Minutes) -> Minutes {
    start_of_day(time) + MINUTES_PER_DAY - 1
}

fn is_same_day(first: Minutes, second: Minutes) -> bool {
    day_of(first) == day_of(second)
}

/// An event as the layout sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub start: Minutes,
    /// For an all-day event, the start of its last day (the end is inclusive, as in the web calendar).
    pub end: Minutes,
    pub all_day: bool,
    /// A part-day event shown in the all-day row: one lasting 24 hours or more.
    pub all_part_day: bool,
}

/// An event's span in one layout: minutes in a day of the time grid, or day indices in a row of days. `index` is the
/// event's place in the list given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub index: usize,
    pub start: i64,
    pub end: i64,
}

/// Where an event goes in its group of overlapping events: its column (a row, in the all-day row), out of how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub column: usize,
    pub columns: usize,
}

/// Whether all-day `first` goes before part-day `second`: when it starts on the day `second` ends, and `second` lies
/// within one day. (A part-day event over two days is not shown as all-day.)
fn is_all_day_first(first: &Event, second: &Event) -> bool {
    first.all_day && !second.all_day && is_same_day(first.start, second.end) && is_same_day(second.start, second.end)
}

/// The web calendar's order of events: by start, longer first on the same start, and an all-day event before a part-day
/// one on its day ([`is_all_day_first`]). That order is not transitive, so this is a stable insertion sort, which never
/// fails on it (Rust's own sorts may panic on an order that is not total). A week has hundreds of events at most.
pub fn sort_events(events: &mut [Event]) {
    sort_by(events, |event| *event);
}

/// [`sort_events`] over anything an event can be read from.
pub fn sort_by<T>(items: &mut [T], event: impl Fn(&T) -> Event) {
    let goes_before = |first: &Event, second: &Event| {
        if is_all_day_first(first, second) {
            return true;
        }
        if is_all_day_first(second, first) {
            return false;
        }
        (first.start, std::cmp::Reverse(first.end)) < (second.start, std::cmp::Reverse(second.end))
    };
    for at in 1..items.len() {
        let mut place = at;
        while place > 0 && goes_before(&event(&items[place]), &event(&items[place - 1])) {
            items.swap(place, place - 1);
            place -= 1;
        }
    }
}

/// The groups of events that overlap, one after another (`spans` sorted as [`sort_events`] sorts).
fn collision_groups(spans: &[(i64, i64)]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut group_end = i64::MIN;
    for (at, (start, end)) in spans.iter().enumerate() {
        match groups.last_mut() {
            Some(group) if *start < group_end => {
                group_end = group_end.max(*end);
                group.push(at);
            }
            _ => {
                group_end = *end;
                groups.push(vec![at]);
            }
        }
    }
    groups
}

/// Lays out spans (each `(start, end)`, sorted as [`sort_events`] sorts): each event takes the first column where it
/// overlaps nothing, and every event of a group of overlapping events has that group's number of columns.
pub fn layout(spans: &[(i64, i64)]) -> Vec<Placement> {
    let mut placements = vec![Placement { column: 0, columns: 1 }; spans.len()];
    for group in collision_groups(spans) {
        // Each column's end, and the column each event took.
        let mut column_ends: Vec<i64> = Vec::new();
        let mut taken = Vec::with_capacity(group.len());
        for at in &group {
            let (start, end) = spans[*at];
            match column_ends.iter().position(|column_end| start >= *column_end) {
                Some(column) => {
                    column_ends[column] = column_ends[column].max(end);
                    taken.push(column);
                }
                None => {
                    column_ends.push(end);
                    taken.push(column_ends.len() - 1);
                }
            }
        }
        for (at, column) in group.iter().zip(taken) {
            placements[*at] = Placement { column, columns: column_ends.len() };
        }
    }
    placements
}

/// Events that start within this many minutes of each other go side by side in the time grid; one that starts this
/// long or more after an event it overlaps is drawn over it, indented ([`stack`]). A title's line taking longer at the
/// zoom shown raises it to that.
pub const SIDE_BY_SIDE: Minutes = 30;

/// How many events deep the time grid stacks one over another (the ground's and two over it): one that would go
/// deeper goes beside the event it would cover.
pub const STACK_DEPTH: usize = 3;

/// How far an event drawn over another is indented into it: a third of the one under it.
pub const INDENT: f64 = 1.0 / 3.0;

/// An event of the time grid laid out ([`stack`]): its part of the day's width (fractions of it from the day's left
/// edge), and how deep it sits: 0 on the ground, more when drawn over an earlier event, which it is set off from by an
/// edge of the ground's colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub left: f64,
    pub width: f64,
    pub depth: usize,
    /// Where the first event drawn over it starts, in its minutes: its words wrap only above that.
    pub covered_from: Option<i64>,
}

/// Events side by side that do not fit the columns given ([`stack`]): how many, the minutes they take from the first's
/// start to the last's end, and the place of the last column, where their count is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hidden {
    pub start: i64,
    pub end: i64,
    pub count: usize,
    pub left: f64,
    pub width: f64,
    pub depth: usize,
}

/// A day of the time grid laid out: each event's tile (none for one counted in a [`Hidden`]), and the counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stacked {
    pub tiles: Vec<Option<Tile>>,
    pub hidden: Vec<Hidden>,
}

/// Events drawn side by side: those over the same event (or on the ground), each beside one it starts near.
struct Beside {
    /// The event they are drawn over.
    over: Option<usize>,
    depth: usize,
    members: Vec<usize>,
}

/// Lays out a day of the time grid (`spans` each `(start, end)` in minutes, sorted as [`sort_events`] sorts), Cera's
/// own layout (DESIGN.md, "Overlapping events"; the web calendar splits a group's columns for as long as the group
/// lasts, which leaves the longest events a sliver):
///
/// - Each event counts as tall as it is drawn: at least `least` minutes, the minutes the shortest tile takes at the
///   zoom shown, so a short event never covers the next one's title.
/// - An event that starts within [`SIDE_BY_SIDE`] minutes (or `least`, when more) of one it overlaps goes beside it,
///   each taking the first free column and as many columns to its right as are free for its own span, not the group's.
/// - One that starts that long or more after every event it overlaps is drawn over the deepest of them, from a third
///   of the way into it ([`INDENT`]) to the right edge of the events it sits among, so the earlier event keeps its
///   width and its title. At most [`STACK_DEPTH`] deep; deeper, it goes beside the one it would cover.
/// - Events side by side needing more than `max_columns` (two or more) columns show `max_columns - 1` of them and
///   count the rest in the last ([`Hidden`]); `usize::MAX` shows them all (Day).
///
/// The order of the tiles is the order given, the reading order: drawn in it, a later event is over an earlier one.
pub fn stack(spans: &[(i64, i64)], least: Minutes, max_columns: usize) -> Stacked {
    let least = least.max(MIN_DURATION);
    let near = SIDE_BY_SIDE.max(least);
    let max_columns = max_columns.max(2);
    let drawn: Vec<(i64, i64)> = spans.iter().map(|(start, end)| (*start, (*end).max(start + least))).collect();
    let overlap = |first: (i64, i64), second: (i64, i64)| first.0 < second.1 && second.0 < first.1;
    let mut sets: Vec<Beside> = Vec::new();
    let mut set_of = vec![0; spans.len()];
    for at in 0..spans.len() {
        let under: Vec<usize> = (0..at).filter(|other| overlap(drawn[at], drawn[*other])).collect();
        let depth = |other: &usize| sets[set_of[*other]].depth;
        // Beside the deepest it starts near, the last of those as deep; else over the deepest it overlaps, the first.
        let beside = under.iter().copied().filter(|other| (drawn[at].0 - drawn[*other].0).abs() < near).max_by_key(|other| (depth(other), *other));
        let over = under.iter().copied().max_by_key(|other| (depth(other), std::cmp::Reverse(*other)));
        let set = match (beside, over) {
            (Some(other), _) => set_of[other],
            (None, Some(other)) if depth(&other) + 1 >= STACK_DEPTH => set_of[other],
            (None, over) => {
                let depth = over.map_or(0, |other| depth(&other) + 1);
                sets.push(Beside { over, depth, members: Vec::new() });
                sets.len() - 1
            }
        };
        set_of[at] = set;
        sets[set].members.push(at);
    }
    // Each set after the one it is drawn over: an event's set always comes before the sets drawn over it.
    let mut tiles: Vec<Option<Tile>> = vec![None; spans.len()];
    let mut regions: Vec<(f64, f64)> = Vec::with_capacity(sets.len());
    let mut hidden = Vec::new();
    for set in &sets {
        let (left, right) = match set.over {
            None => (0.0, 1.0),
            Some(under) => {
                let (outer_left, outer_right) = regions[set_of[under]];
                let (base, width) = tiles[under].map_or((outer_left, outer_right - outer_left), |tile| (tile.left, tile.width));
                (base + width * INDENT, outer_right)
            }
        };
        regions.push((left, right));
        // Each member's column: the first free one.
        let mut column_ends: Vec<i64> = Vec::new();
        let mut columns_taken = Vec::with_capacity(set.members.len());
        for member in &set.members {
            let (start, end) = drawn[*member];
            match column_ends.iter().position(|column_end| start >= *column_end) {
                Some(column) => {
                    column_ends[column] = column_ends[column].max(end);
                    columns_taken.push(column);
                }
                None => {
                    column_ends.push(end);
                    columns_taken.push(column_ends.len() - 1);
                }
            }
        }
        let columns = column_ends.len().min(max_columns);
        let shown = if column_ends.len() > max_columns { max_columns - 1 } else { columns };
        let unit = (right - left) / columns as f64;
        // What takes each column, for the events beside it to widen into the free ones: the events shown, and the
        // count of those that are not, over their minutes in the last column.
        let mut counted: Option<Hidden> = None;
        let mut occupied: Vec<(usize, (i64, i64))> = Vec::new();
        for (member, column) in set.members.iter().zip(&columns_taken) {
            if *column < shown {
                occupied.push((*column, drawn[*member]));
                continue;
            }
            let (start, end) = spans[*member];
            let seen = counted.get_or_insert(Hidden { start, end, count: 0, left: left + (columns - 1) as f64 * unit, width: unit, depth: set.depth });
            seen.start = seen.start.min(start);
            seen.end = seen.end.max(end);
            seen.count += 1;
        }
        if let Some(seen) = &counted {
            occupied.push((columns - 1, (seen.start, seen.end.max(seen.start + least))));
        }
        for (member, column) in set.members.iter().zip(&columns_taken) {
            if *column >= shown {
                continue;
            }
            let reach = occupied
                .iter()
                .filter(|(other, span)| *other > *column && overlap(*span, drawn[*member]))
                .map(|(other, _)| *other)
                .min()
                .unwrap_or(columns);
            tiles[*member] = Some(Tile { left: left + *column as f64 * unit, width: (reach - column) as f64 * unit, depth: set.depth, covered_from: None });
        }
        hidden.extend(counted);
    }
    // Where each tile is first covered by one drawn over it.
    for under in 0..tiles.len() {
        let Some(below) = tiles[under] else { continue };
        let covered = (under + 1..tiles.len())
            .filter(|over| {
                tiles[*over].is_some_and(|above| {
                    above.depth > below.depth
                        && overlap(drawn[under], drawn[*over])
                        && above.left < below.left + below.width - 1e-9
                        && below.left < above.left + above.width - 1e-9
                })
            })
            .map(|over| drawn[over].0)
            .min();
        if let Some(tile) = tiles[under].as_mut() {
            tile.covered_from = covered;
        }
    }
    Stacked { tiles, hidden }
}

/// The events of the days from `first_day` to `last_day` (each the start of the day) in the week's time grid, per day,
/// as minutes into the day, each at least [`MIN_DURATION`] long and kept inside the day.
pub fn split_time_grid_per_day(events: &[Event], first_day: Minutes, last_day: Minutes) -> BTreeMap<i64, Vec<Span>> {
    let mut days: BTreeMap<i64, Vec<Span>> = BTreeMap::new();
    for (index, event) in events.iter().enumerate() {
        let start_date = start_of_day(event.start.max(first_day));
        let end_date = end_of_day(event.end.min(last_day));
        if start_date >= end_date {
            continue;
        }
        for day in day_of(start_date)..=day_of(end_date) {
            let date = day * MINUTES_PER_DAY;
            let start_time = if is_same_day(date, event.start) { event.start - start_of_day(event.start) } else { 0 };
            let end_time = if is_same_day(date, event.end) { event.end - start_of_day(event.end) } else { MINUTES_PER_DAY };
            // An event from 14:00 to the next midnight shows nothing on the next day.
            if end_time == 0 && !is_same_day(event.start, event.end) {
                continue;
            }
            let start = if MINUTES_PER_DAY - start_time < MIN_DURATION { MINUTES_PER_DAY - MIN_DURATION } else { start_time };
            let end = if end_time - start < MIN_DURATION { start + MIN_DURATION } else { end_time };
            days.entry(day).or_default().push(Span { index, start, end });
        }
    }
    days
}

/// The end of an event in a row of days: its day, or the row's last day; a part-day event shown as all-day that ends
/// at midnight inside the row ends the day before, so it does not take an extra day.
fn row_end(end: Minutes, last_day: Minutes, all_part_day: bool) -> Minutes {
    let ends_at_midnight = end == start_of_day(end);
    let end_in_row = end.min(last_day);
    if all_part_day && ends_at_midnight && end_in_row == end {
        return end_of_day(end_in_row - MINUTES_PER_DAY);
    }
    end_of_day(end_in_row)
}

/// The events in a row of days from `first_day` to `last_day` (each the start of the day): the all-day row of the week
/// view, or a week of the month view. Each as the days it covers, by index in the row (end exclusive). A part-day event
/// not shown as all-day takes the day it starts on, and only in the row where it starts.
pub fn split_day_events_in_row(events: &[Event], first_day: Minutes, last_day: Minutes) -> Vec<Span> {
    let mut spans = Vec::new();
    for (index, event) in events.iter().enumerate() {
        let start_date = start_of_day(event.start.max(first_day));
        let end_date = row_end(event.end, last_day, event.all_part_day);
        if start_date >= end_date {
            continue;
        }
        let over_days = event.all_day || event.all_part_day;
        if !over_days && start_date > event.start {
            continue;
        }
        let days = if over_days { day_of(end_date) - day_of(start_date) } else { 0 };
        let start = day_of(start_date) - day_of(first_day);
        spans.push(Span { index, start, end: start + days + 1 });
    }
    spans
}

/// One bar in a row of days, or a day's "+N more".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowItem {
    /// The event at `span` (its place in the row's spans) in row `row`, over the days `start..end`.
    Event { span: usize, row: usize, start: i64, end: i64 },
    /// `count` events of day `day` that do not fit.
    More { day: i64, count: usize },
}

/// A row of days laid out: what to draw, in reading order (by day, a day's events before its "+N more", as the web
/// calendar orders them for the keyboard), and the rows the events would need without a limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayRow {
    pub items: Vec<RowItem>,
    pub rows_needed: usize,
}

/// Lays out a row of days' spans (sorted as [`sort_events`] sorts) in at most `visible_rows` rows: the events past the
/// last row are counted in their days' "+N more", unless every day such an event covers would have only it hidden, in
/// which case it is shown in place of the "+1 more".
pub fn lay_out_day_row(spans: &[Span], visible_rows: usize) -> DayRow {
    let placements = layout(&spans.iter().map(|span| (span.start, span.end)).collect::<Vec<_>>());
    let rows_needed = placements.iter().map(|placement| placement.column + 1).max().unwrap_or(0);
    // For each day: how many of its events do not fit.
    let mut more: BTreeMap<i64, usize> = BTreeMap::new();
    for (span, placement) in spans.iter().zip(&placements) {
        for day in span.start..span.end {
            let hidden = more.entry(day).or_insert(0);
            if placement.column >= visible_rows {
                *hidden += 1;
            }
        }
    }
    let mut events = Vec::new();
    for (at, (span, placement)) in spans.iter().zip(&placements).enumerate() {
        let hidden = placement.column >= visible_rows;
        if hidden && (span.start..span.end).all(|day| more[&day] == 1) {
            for day in span.start..span.end {
                more.insert(day, 0);
            }
        }
        if hidden && more[&span.start] > 0 {
            continue;
        }
        events.push(RowItem::Event { span: at, row: placement.column, start: span.start, end: span.end });
    }
    let mut items: Vec<(i64, u8, RowItem)> = events
        .into_iter()
        .map(|item| match item {
            RowItem::Event { start, .. } => (start, 0, item),
            RowItem::More { day, .. } => (day, 1, item),
        })
        .collect();
    items.extend(more.iter().filter(|(_, count)| **count > 0).map(|(day, count)| (*day, 1, RowItem::More { day: *day, count: *count })));
    // A stable sort by day, a day's events before its "+N more".
    items.sort_by_key(|(day, kind, _)| (*day, *kind));
    DayRow { items: items.into_iter().map(|(_, _, item)| item).collect(), rows_needed }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 60;

    /// Minutes on 2000-01-01 (a day number of 10957), as the web calendar's tests fake times.
    fn at(minutes: Minutes) -> Minutes {
        10_957 * MINUTES_PER_DAY + minutes
    }

    fn part_day(start: Minutes, end: Minutes) -> Event {
        Event { start, end, all_day: false, all_part_day: false }
    }

    /// A date and time as local minutes (a proleptic Gregorian civil date).
    fn date(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> Minutes {
        // Days from civil, Howard Hinnant's algorithm.
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        let days = era * 146_097 + day_of_era - 719_468;
        days * MINUTES_PER_DAY + hour * 60 + minute
    }

    fn time_grid(events: &[Event]) -> Vec<(i64, i64)> {
        events.iter().map(|event| (event.start - start_of_day(event.start), event.end - start_of_day(event.end))).collect()
    }

    fn placements(list: &[(usize, usize)]) -> Vec<Placement> {
        list.iter().map(|(column, columns)| Placement { column: *column, columns: *columns }).collect()
    }

    // layout.spec.ts, "sort"

    #[test]
    fn sorts_by_start_and_longer_first() {
        let mut events = [part_day(at(5), at(21)), part_day(at(10), at(20)), part_day(at(30), at(50)), part_day(at(5), at(20))];
        sort_events(&mut events);
        assert_eq!(events, [part_day(at(5), at(21)), part_day(at(5), at(20)), part_day(at(10), at(20)), part_day(at(30), at(50))]);
    }

    #[test]
    fn puts_all_day_events_first_unless_seen_as_part_day() {
        let a = Event { start: date(2000, 2, 4, 0, 0), end: date(2000, 2, 4, 0, 0), all_day: true, all_part_day: false };
        let b = Event { start: date(2000, 2, 5, 0, 0), end: date(2000, 2, 5, 0, 0), all_day: true, all_part_day: false };
        let c = part_day(date(2000, 2, 4, 16, 0), date(2000, 2, 5, 15, 0));
        let mut events = [b, a, c];
        sort_events(&mut events);
        assert_eq!(events, [a, c, b]);
    }

    // layout.spec.ts, "in the time grid"

    #[test]
    fn lays_out_a_single_event() {
        assert_eq!(layout(&time_grid(&[part_day(at(10 * H), at(12 * H))])), placements(&[(0, 1)]));
    }

    #[test]
    fn lays_out_events_that_do_not_overlap() {
        let events = [part_day(at(10 * H), at(12 * H)), part_day(at(13 * H), at(15 * H))];
        assert_eq!(layout(&time_grid(&events)), placements(&[(0, 1), (0, 1)]));
    }

    #[test]
    fn lays_out_overlapping_events() {
        let mut events = [part_day(at(15 * H), at(17 * H)), part_day(at(13 * H), at(16 * H))];
        sort_events(&mut events);
        assert_eq!(layout(&time_grid(&events)), placements(&[(0, 2), (1, 2)]));
    }

    #[test]
    fn keeps_the_width_of_a_group_in_the_time_grid() {
        let mut events = [
            part_day(at(10 * H), at(10 * H + 15)),
            part_day(at(12 * H), at(14 * H)),
            part_day(at(13 * H), at(16 * H)),
            part_day(at(15 * H), at(17 * H)),
        ];
        sort_events(&mut events);
        assert_eq!(layout(&time_grid(&events)), placements(&[(0, 1), (0, 2), (1, 2), (0, 2)]));
    }

    // layout.spec.ts, "in the all-day event row" (days faked as minutes, unsorted as there)

    #[test]
    fn lays_out_the_all_day_row() {
        let spans = [(1, 7), (1, 2), (1, 2), (1, 1), (5, 6), (7, 8)];
        assert_eq!(layout(&spans), placements(&[(0, 4), (1, 4), (2, 4), (3, 4), (1, 4), (0, 1)]));
        let spans = [(1, 7), (1, 3), (1, 2), (1, 2), (1, 2), (4, 5)];
        assert_eq!(layout(&spans), placements(&[(0, 5), (1, 5), (2, 5), (3, 5), (4, 5), (1, 5)]));
    }

    // splitDayEventsInInterval.spec.ts: the week from Monday 2023-11-27 to Sunday 2023-12-03

    fn week() -> (Minutes, Minutes) {
        (date(2023, 11, 27, 0, 0), date(2023, 12, 3, 0, 0))
    }

    fn split(event: Event) -> Vec<(i64, i64)> {
        let (first, last) = week();
        split_day_events_in_row(&[event], first, last).iter().map(|span| (span.start, span.end)).collect()
    }

    fn all_day(start: Minutes, end: Minutes) -> Event {
        Event { start, end, all_day: true, all_part_day: false }
    }

    fn all_part_day(start: Minutes, end: Minutes) -> Event {
        Event { start, end, all_day: false, all_part_day: true }
    }

    #[test]
    fn splits_events_within_the_week() {
        assert_eq!(split(all_day(date(2023, 11, 29, 0, 0), date(2023, 11, 29, 0, 0))), [(2, 3)]);
        assert_eq!(split(all_day(date(2023, 12, 3, 0, 0), date(2023, 12, 3, 0, 0))), [(6, 7)]);
        assert_eq!(split(all_day(date(2023, 11, 29, 0, 0), date(2023, 11, 30, 0, 0))), [(2, 4)]);
        assert_eq!(split(all_part_day(date(2023, 11, 29, 12, 0), date(2023, 11, 30, 12, 0))), [(2, 4)]);
        assert_eq!(split(all_part_day(date(2023, 12, 3, 0, 0), date(2023, 12, 4, 0, 0))), [(6, 7)]);
        assert_eq!(split(all_part_day(date(2023, 11, 28, 12, 0), date(2023, 11, 30, 0, 0))), [(1, 3)]);
        assert_eq!(split(all_part_day(date(2023, 11, 29, 0, 0), date(2023, 11, 30, 0, 0))), [(2, 3)]);
        assert_eq!(split(all_part_day(date(2023, 11, 29, 0, 0), date(2023, 12, 1, 0, 0))), [(2, 4)]);
    }

    #[test]
    fn splits_events_reaching_outside_the_week() {
        assert_eq!(split(all_day(date(2023, 12, 3, 0, 0), date(2023, 12, 4, 0, 0))), [(6, 7)]);
        assert_eq!(split(all_part_day(date(2023, 12, 3, 12, 0), date(2023, 12, 4, 12, 0))), [(6, 7)]);
        assert_eq!(split(all_part_day(date(2023, 12, 3, 12, 0), date(2023, 12, 5, 0, 0))), [(6, 7)]);
        assert_eq!(split(all_part_day(date(2023, 12, 4, 0, 1), date(2023, 12, 5, 9, 0))), []);
        assert_eq!(split(all_part_day(date(2023, 12, 4, 0, 1), date(2023, 12, 6, 0, 0))), []);
    }

    #[test]
    fn splits_part_day_events_in_a_week_of_the_month() {
        assert_eq!(split(part_day(date(2023, 11, 29, 12, 0), date(2023, 11, 29, 12, 45))), [(2, 3)]);
        assert_eq!(split(part_day(date(2023, 11, 29, 12, 0), date(2023, 11, 30, 9, 0))), [(2, 3)]);
        assert_eq!(split(part_day(date(2023, 11, 26, 23, 0), date(2023, 11, 27, 9, 0))), []);
        assert_eq!(split(part_day(date(2023, 12, 4, 0, 1), date(2023, 12, 4, 9, 0))), []);
        assert_eq!(split(part_day(date(2023, 12, 4, 0, 1), date(2023, 12, 5, 0, 0))), []);
    }

    // splitTimeGridEventsPerDay.ts

    #[test]
    fn splits_the_time_grid_per_day() {
        let (first, last) = week();
        let overnight = part_day(date(2023, 11, 28, 22, 0), date(2023, 11, 29, 1, 30));
        let to_midnight = part_day(date(2023, 11, 30, 14, 0), date(2023, 12, 1, 0, 0));
        let short_late = part_day(date(2023, 12, 1, 23, 55), date(2023, 12, 1, 23, 58));
        let days = split_time_grid_per_day(&[overnight, to_midnight, short_late], first, last);
        let tuesday = day_of(date(2023, 11, 28, 0, 0));
        assert_eq!(days[&tuesday], [Span { index: 0, start: 22 * H, end: 24 * H }]);
        assert_eq!(days[&(tuesday + 1)], [Span { index: 0, start: 0, end: 90 }]);
        assert_eq!(days[&(tuesday + 2)], [Span { index: 1, start: 14 * H, end: 24 * H }]);
        // Nothing on Friday for the event that ends at its midnight; the short late one kept 15 minutes, in the day.
        assert_eq!(days[&(tuesday + 3)], [Span { index: 2, start: 24 * H - 15, end: 24 * H }]);
    }

    // useDayGridEventLayout.ts

    #[test]
    fn counts_what_does_not_fit_in_more() {
        // Three events on day 0 with room for two rows: the third is "+1 more" on day 0, and shown in its place
        // since only it is hidden there.
        let spans = [Span { index: 0, start: 0, end: 1 }, Span { index: 1, start: 0, end: 1 }, Span { index: 2, start: 0, end: 1 }];
        let row = lay_out_day_row(&spans, 2);
        assert_eq!(row.rows_needed, 3);
        assert_eq!(
            row.items,
            [
                RowItem::Event { span: 0, row: 0, start: 0, end: 1 },
                RowItem::Event { span: 1, row: 1, start: 0, end: 1 },
                RowItem::Event { span: 2, row: 2, start: 0, end: 1 },
            ]
        );
        // Four: two hidden on day 0, so "+2 more".
        let spans = [spans[0], spans[1], spans[2], Span { index: 3, start: 0, end: 1 }];
        let row = lay_out_day_row(&spans, 2);
        assert_eq!(
            row.items,
            [
                RowItem::Event { span: 0, row: 0, start: 0, end: 1 },
                RowItem::Event { span: 1, row: 1, start: 0, end: 1 },
                RowItem::More { day: 0, count: 2 },
            ]
        );
    }

    // Beyond the web calendar's tests: the layout's promises, over random days.

    #[test]
    fn no_two_events_in_a_column_overlap_and_no_column_is_wasted() {
        let mut seed: u64 = 3;
        let mut next = |bound: i64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as i64).rem_euclid(bound)
        };
        for _ in 0..3_000 {
            let count = next(15) as usize;
            let mut events: Vec<Event> = (0..count)
                .map(|_| {
                    // Within one day, as the time grid gets them from split_time_grid_per_day.
                    let start = next(24 * 4 - 1) * 15;
                    part_day(at(start), at((start + 15 + next(16) * 15).min(MINUTES_PER_DAY - 1)))
                })
                .collect();
            sort_events(&mut events);
            let spans = time_grid(&events);
            let placed = layout(&spans);
            for first in 0..count {
                for second in first + 1..count {
                    let overlap = spans[first].0 < spans[second].1 && spans[second].0 < spans[first].1;
                    if overlap {
                        assert_ne!(placed[first].column, placed[second].column, "{spans:?}");
                        assert_eq!(placed[first].columns, placed[second].columns, "one group, one width");
                    }
                }
            }
            // A group's columns are as many as the most events at one moment in it: never wider than needed.
            for (at, placement) in placed.iter().enumerate() {
                let moment = spans[at].0;
                let at_once = spans.iter().filter(|(start, end)| *start <= moment && moment < *end).count();
                assert!(placement.column < placement.columns);
                assert!(at_once <= placement.columns);
            }
            let widest = placed.iter().map(|placement| placement.columns).max().unwrap_or(0);
            let most_at_once = spans
                .iter()
                .map(|(moment, _)| spans.iter().filter(|(start, end)| start <= moment && moment < end).count())
                .max()
                .unwrap_or(0);
            assert_eq!(widest, most_at_once, "{spans:?}");
        }
    }

    // The time grid's stacking (Cera's own).

    #[test]
    fn a_tile_knows_where_the_first_event_over_it_starts() {
        let spans = [(14 * H, 17 * H), (15 * H + 30, 16 * H), (15 * H + 30, 16 * H), (16 * H + 30, 17 * H)];
        let stacked = stack(&spans, 15, usize::MAX);
        let covered: Vec<Option<i64>> = stacked.tiles.iter().map(|tile| tile.and_then(|tile| tile.covered_from)).collect();
        assert_eq!(covered, [Some(15 * H + 30), None, None, None]);
    }

    fn shape(stacked: &Stacked) -> Vec<Option<(i64, i64, usize)>> {
        let thousandths = |fraction: f64| (fraction * 1000.0).round() as i64;
        stacked.tiles.iter().map(|tile| tile.map(|tile| (thousandths(tile.left), thousandths(tile.width), tile.depth))).collect()
    }

    #[test]
    fn a_later_start_stacks_and_deeper_goes_beside() {
        // Each starts an hour after the last and overlaps it: a staircase, each a third into the one under it, to the
        // day's right edge; the fourth would be three deep, so it goes beside the third.
        let spans = [(9 * H, 15 * H), (10 * H, 15 * H), (11 * H, 15 * H), (12 * H, 13 * H)];
        let stacked = stack(&spans, 15, usize::MAX);
        // 5/9 of the way in for the third, the fourth beside it in the rest.
        assert_eq!(shape(&stacked), [Some((0, 1000, 0)), Some((333, 667, 1)), Some((556, 222, 2)), Some((778, 222, 2))]);
        assert!(stacked.hidden.is_empty());
    }

    #[test]
    fn events_beside_take_the_columns_free_for_their_own_span() {
        // Three that start within 30 minutes of each other: side by side, in three columns.
        let spans = [(10 * H, 12 * H), (10 * H, 10 * H + 30), (10 * H + 10, 10 * H + 40)];
        assert_eq!(shape(&stack(&spans, 15, usize::MAX)), [Some((0, 333, 0)), Some((333, 333, 0)), Some((667, 333, 0))]);
        // The third ends early: the second takes its column too once nothing else is in it for the second's span.
        let spans = [(10 * H, 12 * H), (10 * H, 10 * H + 30), (10 * H + 10, 10 * H + 25), (10 * H + 40, 11 * H)];
        let stacked = shape(&stack(&spans, 15, usize::MAX));
        assert_eq!(stacked[1], Some((333, 333, 0)));
        // 40 minutes after the first and overlapping only it: over it, from a third into it to the day's edge.
        assert_eq!(stacked[3], Some((111, 889, 1)));
        // A column free for an event's whole span is its: the last, in the second's column once that has ended,
        // widens over the third's, which ends as it starts.
        let spans = [(10 * H, 11 * H), (10 * H, 10 * H + 20), (10 * H + 10, 10 * H + 25), (10 * H + 25, 10 * H + 50)];
        let stacked = shape(&stack(&spans, 15, usize::MAX));
        assert_eq!(stacked, [Some((0, 333, 0)), Some((333, 333, 0)), Some((667, 333, 0)), Some((333, 667, 0))]);
    }

    #[test]
    fn a_crowded_set_shows_its_columns_less_one_and_counts_the_rest() {
        let spans: Vec<(i64, i64)> = (0..6).map(|at| (10 * H, 11 * H + at * 5)).collect();
        let stacked = stack(&spans, 15, 4);
        assert_eq!(stacked.tiles.iter().filter(|tile| tile.is_some()).count(), 3);
        assert_eq!(stacked.hidden.len(), 1);
        assert_eq!((stacked.hidden[0].count, stacked.hidden[0].left, stacked.hidden[0].width), (3, 0.75, 0.25));
    }

    #[test]
    fn stacked_tiles_never_hide_a_title_and_fill_the_day() {
        let mut seed: u64 = 11;
        let mut next = |bound: i64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as i64).rem_euclid(bound)
        };
        for round in 0..4_000 {
            let count = next(14) as usize;
            let least = [15, 20, 30, 45][round % 4];
            let mut events: Vec<Event> = (0..count)
                .map(|_| {
                    let start = next(24 * 4 - 1) * 15;
                    part_day(at(start), at((start + 15 + next(16) * 15).min(MINUTES_PER_DAY - 1)))
                })
                .collect();
            sort_events(&mut events);
            let spans = time_grid(&events);
            let max = if round % 2 == 0 { 4 } else { usize::MAX };
            let stacked = stack(&spans, least, max);
            let near = SIDE_BY_SIDE.max(least);
            let drawn: Vec<(i64, i64)> = spans.iter().map(|(start, end)| (*start, (*end).max(start + least))).collect();
            for (first, tile) in stacked.tiles.iter().enumerate() {
                let Some(tile) = tile else { continue };
                assert!(tile.left >= -1e-9 && tile.width > 1e-9 && tile.left + tile.width <= 1.0 + 1e-9, "{spans:?}");
                assert!(tile.depth < STACK_DEPTH);
                for (second, other) in stacked.tiles.iter().enumerate().skip(first + 1) {
                    let Some(other) = other else { continue };
                    let in_time = drawn[first].0 < drawn[second].1 && drawn[second].0 < drawn[first].1;
                    let in_width = tile.left < other.left + other.width - 1e-9 && other.left < tile.left + tile.width - 1e-9;
                    if in_time && in_width {
                        // The later one is drawn over the earlier, deeper, and starts late enough to leave its title.
                        assert!(other.depth > tile.depth, "{spans:?} least {least}: {first} and {second}");
                        assert!(drawn[second].0 - drawn[first].0 >= near, "{spans:?} least {least}: {first} and {second}");
                    }
                }
            }
            let counted: usize = stacked.hidden.iter().map(|hidden| hidden.count).sum();
            assert_eq!(counted, stacked.tiles.iter().filter(|tile| tile.is_none()).count());
            if max == usize::MAX {
                assert_eq!(counted, 0, "Day shows every event");
            }
            // An event overlapping nothing takes the day's width.
            for (at, tile) in stacked.tiles.iter().enumerate() {
                let alone = (0..spans.len()).all(|other| other == at || !(drawn[at].0 < drawn[other].1 && drawn[other].0 < drawn[at].1));
                if alone {
                    assert_eq!(tile.map(|tile| (tile.left, tile.width)), Some((0.0, 1.0)));
                }
            }
        }
    }
}
