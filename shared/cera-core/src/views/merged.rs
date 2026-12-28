//! One list over several accounts' lists: the merged inbox (ARCHITECTURE.md, "Mail"). Each account's scroller pages
//! from Proton on its own, newest first, so a row may be shown only once no account could still bring one that comes
//! before it: the merged list stops at the newest of the accounts' oldest loaded rows, and the account that limits it
//! is the one to page next. A row never appears above one that should follow it.

/// One account's rows as loaded so far, newest first.
#[derive(Clone, Debug)]
pub struct Loaded<R> {
    pub rows: Vec<R>,
    /// Nothing more will come: the account's list is loaded to its end, or the account cannot load (offline, signed
    /// out), which the window says, so that account does not hold the others back.
    pub complete: bool,
}

/// What the merged list may show, and which account to page next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    /// The rows to show, as (account, place in that account's rows), newest first.
    pub rows: Vec<(usize, usize)>,
    /// The account whose next page would let the list go further; none when every account is complete.
    pub next_to_load: Option<usize>,
}

/// Merges the accounts' rows by `time`, newer first; rows at one time keep the account's order of them, and between
/// accounts the lower account comes first, so the order is total and the same however the rows were paged.
///
/// A row is shown only when it comes before every row another incomplete account has not loaded yet. Such a row is
/// at or before that account's oldest loaded row, so the test is against that oldest row, a tie going by account. The
/// rows shown are then always the beginning of the merge of everything, and grow as accounts page. An incomplete
/// account with nothing loaded holds every other account's rows back. The account to page next is the incomplete
/// one whose oldest loaded row is newest, the one holding the list back most.
pub fn merge<R>(accounts: &[Loaded<R>], time: impl Fn(&R) -> i64) -> Merged {
    merge_late(accounts, time, &Late::default())
}

/// What the first paint's deadline changed of a merge (review-mail-robustness.md, P2): the accounts that had loaded
/// nothing by then hold no one back until their first rows come, and the rows shown by then stay shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Late {
    /// Accounts that hold the others back no more, while they have loaded nothing.
    pub waived: Vec<bool>,
    /// The oldest row shown while an account was waived, as (time, account): every row at or before it is shown
    /// from then on, whatever account still lacks rows above it, so no row shown ever leaves.
    pub floor: Option<(i64, usize)>,
}

impl Late {
    fn waived(&self, account: usize) -> bool {
        self.waived.get(account).copied().unwrap_or(false)
    }

    /// Whether a row of `account` at `time` comes before the floor: an account whose oldest row does has not
    /// reached it.
    fn short_of_floor(&self, account: usize, time: i64) -> bool {
        self.floor.is_some_and(|(floor, at)| time > floor || (time == floor && account < at))
    }

    /// Whether a row of `account` at `time` comes at or before the floor.
    fn above_floor(&self, account: usize, time: i64) -> bool {
        self.floor.is_some_and(|(floor, at)| time > floor || (time == floor && account <= at))
    }
}

/// As [`merge`], with what the first paint's deadline changed: a waived account with nothing loaded holds no one
/// back, and every row at or before the floor shows. The rows shown are then the rows above the floor, as they come,
/// and below it the beginning of the merge of everything; an incomplete account whose oldest row is above the floor
/// is the next to page, until it reaches the floor ([`below_floor`]).
pub fn merge_late<R>(accounts: &[Loaded<R>], time: impl Fn(&R) -> i64, late: &Late) -> Merged {
    let time = &time;
    // Each incomplete account's oldest loaded time; `None` where it has loaded nothing. A waived account with nothing
    // loaded holds no one back.
    let incomplete: Vec<(usize, Option<i64>)> = accounts
        .iter()
        .enumerate()
        .filter(|(_, loaded)| !loaded.complete)
        .map(|(account, loaded)| (account, loaded.rows.last().map(time)))
        .collect();
    let comes_before_unloaded = |account: usize, row_time: i64| {
        late.above_floor(account, row_time)
            || incomplete.iter().all(|(other, oldest)| match oldest {
                _ if *other == account => true,
                None => late.waived(*other),
                Some(oldest) => row_time > *oldest || (row_time == *oldest && account < *other),
            })
    };
    let mut rows: Vec<(usize, usize)> = accounts
        .iter()
        .enumerate()
        .flat_map(|(account, loaded)| {
            loaded
                .rows
                .iter()
                .enumerate()
                .filter(move |(_, row)| comes_before_unloaded(account, time(row)))
                .map(move |(place, _)| (account, place))
        })
        .collect();
    rows.sort_by(|(account_a, place_a), (account_b, place_b)| {
        let time_a = time(&accounts[*account_a].rows[*place_a]);
        let time_b = time(&accounts[*account_b].rows[*place_b]);
        time_b.cmp(&time_a).then(account_a.cmp(account_b)).then(place_a.cmp(place_b))
    });
    let next_to_load = incomplete
        .iter()
        .max_by(|(account_a, oldest_a), (account_b, oldest_b)| {
            let newest_first = |oldest: &Option<i64>| oldest.unwrap_or(i64::MAX);
            newest_first(oldest_a).cmp(&newest_first(oldest_b)).then(account_b.cmp(account_a))
        })
        .map(|(account, _)| *account);
    Merged { rows, next_to_load }
}

/// The incomplete accounts with rows whose oldest is still above the floor: rows of theirs may be missing between
/// rows shown, so each is to page until it reaches it. What the merged list would ask of them to show those rows
/// anyway, so no more than without the deadline.
pub fn below_floor<R>(accounts: &[Loaded<R>], time: impl Fn(&R) -> i64, late: &Late) -> Vec<usize> {
    accounts
        .iter()
        .enumerate()
        .filter(|(account, loaded)| {
            !loaded.complete && loaded.rows.last().is_some_and(|oldest| late.short_of_floor(*account, time(oldest)))
        })
        .map(|(account, _)| account)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Random;

    /// The true merge of everything every account has: what the merged list must be a beginning of.
    fn full_merge(all: &[Vec<i64>]) -> Vec<(usize, usize)> {
        let mut rows: Vec<(usize, usize)> =
            all.iter().enumerate().flat_map(|(account, times)| (0..times.len()).map(move |place| (account, place))).collect();
        rows.sort_by(|(account_a, place_a), (account_b, place_b)| {
            all[*account_b][*place_b].cmp(&all[*account_a][*place_a]).then(account_a.cmp(account_b)).then(place_a.cmp(place_b))
        });
        rows
    }

    #[test]
    fn the_merged_list_is_always_the_start_of_the_full_one() {
        let mut random = Random::new(11);
        for _ in 0..3_000 {
            let account_count = 1 + random.below(4) as usize;
            // Each account's times, newest first, with ties (several messages in one second, across accounts too).
            let all: Vec<Vec<i64>> = (0..account_count)
                .map(|_| {
                    let mut times: Vec<i64> = (0..random.below(12)).map(|_| random.below(20) as i64).collect();
                    times.sort_unstable_by(|a, b| b.cmp(a));
                    times
                })
                .collect();
            let full = full_merge(&all);
            let mut loaded: Vec<Loaded<i64>> = all.iter().map(|times| Loaded { rows: Vec::new(), complete: times.is_empty() }).collect();
            let mut steps = 0;
            loop {
                let merged = merge(&loaded, |time| *time);
                assert_eq!(merged.rows[..], full[..merged.rows.len()], "{all:?} at {loaded:?}");
                let Some(account) = merged.next_to_load else {
                    assert_eq!(merged.rows, full, "everything shows once every account is complete");
                    break;
                };
                // The account pages: one to three more rows.
                let have = loaded[account].rows.len();
                let more = 1 + random.below(3) as usize;
                let until = (have + more).min(all[account].len());
                loaded[account].rows = all[account][..until].to_vec();
                loaded[account].complete = until == all[account].len();
                steps += 1;
                assert!(steps < 200, "paging always ends");
            }
        }
    }

    /// After the first paint's deadline: an account that loaded nothing holds no one back; once its rows come,
    /// every row shown stays shown, its rows arrive between them, it pages until it reaches the oldest row shown, and
    /// once every account is complete the list is the merge of everything.
    #[test]
    fn a_late_account_never_takes_a_row_shown_away() {
        const DEADLINE: usize = 2;
        let mut random = Random::new(17);
        for _ in 0..3_000 {
            let account_count = 2 + random.below(3) as usize;
            let all: Vec<Vec<i64>> = (0..account_count)
                .map(|_| {
                    let mut times: Vec<i64> = (0..1 + random.below(12)).map(|_| random.below(20) as i64).collect();
                    times.sort_unstable_by(|a, b| b.cmp(a));
                    times
                })
                .collect();
            let full = full_merge(&all);
            // One account answers late: only from this step on.
            let slow = random.below(account_count as u64) as usize;
            let answers = DEADLINE + 1 + random.below(6) as usize;
            let mut loaded: Vec<Loaded<i64>> = all.iter().map(|_| Loaded { rows: Vec::new(), complete: false }).collect();
            let mut late = Late { waived: vec![false; account_count], floor: None };
            let mut shown: Vec<(usize, usize)> = Vec::new();
            let mut steps = 0;
            loop {
                if steps == DEADLINE && loaded[slow].rows.is_empty() {
                    late.waived[slow] = true;
                }
                let merged = merge_late(&loaded, |time| *time, &late);
                assert!(shown.iter().all(|row| merged.rows.contains(row)), "a row left: {all:?} at {loaded:?}, {late:?}");
                // While an account is waived, the floor follows the oldest row shown.
                if late.waived.contains(&true)
                    && let Some((account, at)) = merged.rows.last()
                {
                    let oldest = (loaded[*account].rows[*at], *account);
                    late.floor = Some(late.floor.map_or(oldest, |(time, at)| {
                        if oldest.0 < time || (oldest.0 == time && oldest.1 > at) { oldest } else { (time, at) }
                    }));
                }
                shown.clone_from(&merged.rows);
                let filling = below_floor(&loaded, |time| *time, &late);
                let can_answer = |account: &usize| *account != slow || steps >= answers;
                let Some(account) = filling.iter().copied().chain(merged.next_to_load).find(can_answer) else {
                    if merged.next_to_load.is_none() {
                        assert_eq!(merged.rows, full, "everything shows once every account is complete");
                        break;
                    }
                    // Only the slow account is left to page, and it has not answered yet: time passes.
                    steps += 1;
                    continue;
                };
                let until = (loaded[account].rows.len() + 1 + random.below(3) as usize).min(all[account].len());
                loaded[account].rows = all[account][..until].to_vec();
                loaded[account].complete = until == all[account].len();
                if !loaded[account].rows.is_empty() {
                    late.waived[account] = false;
                }
                steps += 1;
                assert!(steps < 400, "paging always ends");
            }
        }
    }

    #[test]
    fn after_the_deadline_an_account_with_nothing_loaded_holds_no_one_back() {
        let accounts = [Loaded { rows: vec![30, 20], complete: false }, Loaded { rows: vec![], complete: false }];
        let late = Late { waived: vec![false, true], floor: None };
        assert_eq!(merge_late(&accounts, |time| *time, &late), Merged { rows: vec![(0, 0), (0, 1)], next_to_load: Some(1) });
        // Its first page comes, newer than the floor: the rows shown stay, its rows above them come in, and it pages
        // until it reaches the floor.
        let accounts = [Loaded { rows: vec![30, 20], complete: false }, Loaded { rows: vec![35, 25], complete: false }];
        let late = Late { waived: vec![false, false], floor: Some((20, 0)) };
        let merged = merge_late(&accounts, |time| *time, &late);
        assert_eq!(merged.rows, [(1, 0), (0, 0), (1, 1), (0, 1)]);
        assert_eq!(below_floor(&accounts, |time| *time, &late), [1]);
    }

    #[test]
    fn an_account_with_nothing_loaded_holds_the_others_back() {
        let accounts = [Loaded { rows: vec![30, 20], complete: false }, Loaded { rows: vec![], complete: false }];
        assert_eq!(merge(&accounts, |time| *time), Merged { rows: vec![], next_to_load: Some(1) });
    }

    #[test]
    fn an_account_that_cannot_load_does_not() {
        let accounts = [Loaded { rows: vec![30, 20], complete: true }, Loaded { rows: vec![], complete: true }];
        assert_eq!(merge(&accounts, |time| *time), Merged { rows: vec![(0, 0), (0, 1)], next_to_load: None });
    }

    #[test]
    fn rows_stop_at_the_newest_oldest_row() {
        // Work has loaded down to 25, Private down to 10: Private's 20 and 15 wait for Work's next page.
        let accounts = [Loaded { rows: vec![40, 25], complete: false }, Loaded { rows: vec![30, 20, 15, 10], complete: false }];
        let merged = merge(&accounts, |time| *time);
        assert_eq!(merged.rows, [(0, 0), (1, 0), (0, 1)]);
        assert_eq!(merged.next_to_load, Some(0));
    }
}
