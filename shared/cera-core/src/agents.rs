//! The agents' budget (ARCHITECTURE.md, "Cera for AI agents"): an agent may do what a person working fast in the window
//! could, per account. Each tool call that needs Proton costs the clicks it stands for (opening a thread, a page of
//! search, one move of many messages); answering from what Cera holds costs nothing. Spent, a call is refused with
//! when to try again, never queued. The person's own use never draws on it, and Proton's own limits (`429`,
//! `Retry-After`) come first.

use std::collections::HashMap;
use std::time::{Duration, Instant};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How much an agent may do with one account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Clicks in a burst, from rest.
    pub burst: u32,
    /// Clicks a minute once the burst is spent.
    pub per_minute: u32,
    /// Clicks in a day (from the first click of it), so the pace cannot be kept up every hour.
    pub per_day: u32,
}

impl Default for Budget {
    /// A very active person (the maintainer, 2026-12-25): bursts of 30, 20 a minute after that (about 1,200 an
    /// hour), and about three hours of that pace a day.
    fn default() -> Self {
        Self { burst: 30, per_minute: 20, per_day: 3 * 60 * 20 }
    }
}

/// Why a call is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// Spent: the call may go after this long.
    #[error("the agents' budget for this account is spent; try again in {} s", .0.as_secs().max(1))]
    TryAgainIn(Duration),
    /// The call costs more than a burst: it can never go as it is.
    #[error("this asks for more at once than the agents' budget allows")]
    TooMuchAtOnce,
}

/// One account's spending. A click is `UNITS` units, and a millisecond refills `per_minute` units, so the sums stay
/// whole.
#[derive(Clone, Copy, Debug)]
struct Spending {
    units: u64,
    at: Instant,
    day_from: Instant,
    day_spent: u32,
}

const UNITS: u64 = 60_000;

/// The agents' budget for every account.
#[derive(Debug, Default)]
pub struct Gate {
    budget: Budget,
    accounts: HashMap<String, Spending>,
}

impl Gate {
    pub fn new(budget: Budget) -> Self {
        Self { budget, accounts: HashMap::new() }
    }

    /// Spends `clicks` from `account`'s budget at `now`, or says why not (and spends nothing).
    pub fn spend(&mut self, account: &str, clicks: u32, now: Instant) -> Result<(), Refused> {
        let budget = self.budget;
        if clicks > budget.burst || clicks > budget.per_day {
            return Err(Refused::TooMuchAtOnce);
        }
        let full = u64::from(budget.burst) * UNITS;
        let spending = self.accounts.entry(account.to_owned()).or_insert(Spending {
            units: full,
            at: now,
            day_from: now,
            day_spent: 0,
        });
        let elapsed = now.saturating_duration_since(spending.at);
        let refilled = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX).saturating_mul(u64::from(budget.per_minute));
        spending.units = spending.units.saturating_add(refilled).min(full);
        spending.at = spending.at.max(now);
        if now.saturating_duration_since(spending.day_from) >= DAY {
            spending.day_from = now;
            spending.day_spent = 0;
        }

        if spending.day_spent + clicks > budget.per_day {
            return Err(Refused::TryAgainIn((spending.day_from + DAY).saturating_duration_since(now)));
        }
        let needed = u64::from(clicks) * UNITS;
        if spending.units < needed {
            let missing = needed - spending.units;
            let millis = missing.div_ceil(u64::from(budget.per_minute).max(1));
            return Err(Refused::TryAgainIn(Duration::from_millis(millis)));
        }
        spending.units -= needed;
        spending.day_spent += clicks;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_burst_goes_then_the_pace_holds() {
        let mut gate = Gate::default();
        let start = Instant::now();
        for _ in 0..30 {
            gate.spend("jane", 1, start).expect("within the burst");
        }
        assert_eq!(gate.spend("jane", 1, start), Err(Refused::TryAgainIn(3 * SECOND)));
        // 20 a minute: one click every three seconds.
        gate.spend("jane", 1, start + 3 * SECOND).expect("refilled");
        assert!(gate.spend("jane", 1, start + 4 * SECOND).is_err());
    }

    #[test]
    fn a_refusal_spends_nothing() {
        let mut gate = Gate::default();
        let start = Instant::now();
        gate.spend("jane", 30, start).expect("the burst");
        for _ in 0..10 {
            assert!(gate.spend("jane", 1, start + SECOND).is_err());
        }
        gate.spend("jane", 1, start + 3 * SECOND).expect("refused calls did not count");
    }

    #[test]
    fn accounts_have_their_own_budgets() {
        let mut gate = Gate::default();
        let start = Instant::now();
        gate.spend("jane", 30, start).expect("Jane's burst");
        gate.spend("john", 30, start).expect("John's burst");
    }

    #[test]
    fn rest_refills_up_to_a_burst() {
        let mut gate = Gate::default();
        let start = Instant::now();
        gate.spend("jane", 30, start).expect("the burst");
        let later = start + Duration::from_secs(3600);
        gate.spend("jane", 30, later).expect("refilled to a burst");
        assert!(gate.spend("jane", 1, later).is_err(), "never beyond a burst");
    }

    #[test]
    fn more_than_a_burst_at_once_never_goes() {
        let mut gate = Gate::default();
        assert_eq!(gate.spend("jane", 31, Instant::now()), Err(Refused::TooMuchAtOnce));
    }

    #[test]
    fn the_day_has_a_ceiling() {
        let budget = Budget { burst: 10, per_minute: 600, per_day: 25 };
        let mut gate = Gate::new(budget);
        let start = Instant::now();
        let mut now = start;
        for _ in 0..25 {
            gate.spend("jane", 1, now).expect("within the day");
            now += SECOND;
        }
        let refused = gate.spend("jane", 1, now);
        assert_eq!(refused, Err(Refused::TryAgainIn(DAY - Duration::from_secs(25))));
        gate.spend("jane", 1, start + DAY).expect("a new day");
    }

    #[test]
    fn the_default_is_a_very_active_person() {
        let mut gate = Gate::default();
        let start = Instant::now();
        let mut spent = 0;
        // An hour of trying every second.
        for second in 0..3600 {
            if gate.spend("jane", 1, start + second * SECOND).is_ok() {
                spent += 1;
            }
        }
        assert!((1_200..=1_230).contains(&spent), "{spent} clicks in an hour");
    }
}
