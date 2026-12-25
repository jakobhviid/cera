//! The changes between two snapshots of a list, by stable key, for a list that applies diffs. The SDK's live queries
//! only say that something changed, and its scrollers append or replace from an index, so the core keeps each view's
//! last rows and works out the changes itself (ARCHITECTURE.md, "Mail").
//!
//! From Vox Nubis (`vox-core`'s `rows::changes` and `timeline::splices`, MIT, by the same author), made generic over
//! the key.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::ops::Range;

/// A change to a list: at `position`, `removed` items go and the items at `added` in the new list come in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub position: usize,
    pub removed: usize,
    pub added: Range<usize>,
}

/// The splices that turn `old` into `new`, items compared by identity (each one at most once in a list), so a view
/// changes only what changed and keeps the rest (its focus, a screen reader's place, an open menu). The longest run of
/// items both lists have in the same order stays; everything else is removed or inserted. The splices come last first:
/// applied in that order, each position is still right in the list the ones before left.
pub fn splices<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Splice> {
    let in_new: HashMap<&T, usize> = new.iter().enumerate().map(|(index, item)| (item, index)).collect();
    // Items in both, by their place in the old list: (old, new).
    let both: Vec<(usize, usize)> = old
        .iter()
        .enumerate()
        .filter_map(|(index, item)| in_new.get(item).map(|found| (index, *found)))
        .collect();
    // The longest run whose places in the new list rise (patience: the smallest tail of each length).
    let mut tails: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; both.len()];
    for (at, (_, place)) in both.iter().enumerate() {
        let length = tails.partition_point(|tail| both[*tail].1 < *place);
        before[at] = length.checked_sub(1).map(|shorter| tails[shorter]);
        if length == tails.len() {
            tails.push(at);
        } else {
            tails[length] = at;
        }
    }
    let mut kept = Vec::new();
    let mut at = tails.last().copied();
    while let Some(current) = at {
        kept.push(both[current]);
        at = before[current];
    }
    kept.reverse();
    // Between two kept items, what was there goes and what is there comes.
    let mut result = Vec::new();
    let (mut old_from, mut new_from) = (0, 0);
    for (old_at, new_at) in kept.into_iter().chain(std::iter::once((old.len(), new.len()))) {
        if old_at > old_from || new_at > new_from {
            result.push(Splice { position: old_from, removed: old_at - old_from, added: new_from..new_at });
        }
        old_from = old_at + 1;
        new_from = new_at + 1;
    }
    result.reverse();
    result
}

/// Where [`splices`] would drop items of `old` and put new ones in their place: each dropped item (one `new` does not
/// have) with the item (one `old` does not have) that comes where it was, one for one in order, as (old place, new
/// place). A view can let the dropped item stand for the new one, keeping its place on screen, where removing one item
/// and inserting another loses it.
pub fn replacements<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<(usize, usize)> {
    let in_new: HashSet<&T> = new.iter().collect();
    let in_old: HashSet<&T> = old.iter().collect();
    let mut pairs = Vec::new();
    for splice in splices(old, new) {
        let dropped = (splice.position..splice.position + splice.removed).filter(|at| !in_new.contains(&old[*at]));
        let added = splice.added.filter(|at| !in_old.contains(&new[*at]));
        pairs.extend(dropped.zip(added));
    }
    pairs.sort_unstable();
    pairs
}

/// What a list that applies diffs does to go from one snapshot to the next ([`changes`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Rows removed, by their place in the old list.
    pub removed: Vec<usize>,
    /// Rows inserted, by their place in the new list (applied after the removals, in rising order).
    pub inserted: Vec<usize>,
    /// Rows changed in place, by their place in the new list: the same row of the list shows what the new row shows.
    pub changed: Vec<usize>,
    /// For each row of the new list, the row of the old list it is (by its old place), if any: the rows kept and
    /// those changed in place. A view keeps its identities through this.
    pub from_old: Vec<Option<usize>>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.inserted.is_empty() && self.changed.is_empty()
    }
}

/// The changes from `old` to `new`, rows as (key, fingerprint): the rows both have in the same order stay, those
/// whose fingerprint changed are changed in place; where rows are dropped and new ones come in their place (a message
/// being sent that was sent, a draft that became a message), each dropped row is changed in place into the new one,
/// one for one in order ([`replacements`]), so the list keeps its place where removing one row and inserting another
/// would move it by the row's height. Everything else is removed or inserted.
pub fn changes<K: Eq + Hash>(old: &[(K, u64)], new: &[(K, u64)]) -> Changes {
    let old_keys: Vec<&K> = old.iter().map(|(key, _)| key).collect();
    let new_keys: Vec<&K> = new.iter().map(|(key, _)| key).collect();
    let mut from_old: Vec<Option<usize>> = vec![None; new.len()];
    let in_old: HashMap<&K, usize> = old_keys.iter().enumerate().map(|(index, key)| (*key, index)).collect();
    let mut changed = Vec::new();
    let mut kept_old = vec![false; old.len()];
    // The rows kept, as `splices` keeps them: those outside every splice.
    let mut in_splice_new = vec![false; new.len()];
    for splice in splices(&old_keys, &new_keys) {
        for inside in &mut in_splice_new[splice.added] {
            *inside = true;
        }
    }
    for (new_at, key) in new_keys.iter().enumerate() {
        if in_splice_new[new_at] {
            continue;
        }
        let old_at = in_old[key];
        from_old[new_at] = Some(old_at);
        kept_old[old_at] = true;
        if old[old_at].1 != new[new_at].1 {
            changed.push(new_at);
        }
    }
    for (old_at, new_at) in replacements(&old_keys, &new_keys) {
        from_old[new_at] = Some(old_at);
        kept_old[old_at] = true;
        changed.push(new_at);
    }
    changed.sort_unstable();
    let removed = (0..old.len()).filter(|at| !kept_old[*at]).collect();
    let inserted = (0..new.len()).filter(|at| from_old[*at].is_none()).collect();
    Changes { removed, inserted, changed, from_old }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Random;

    /// A list that applies diffs: removals by old place (from the end), then insertions by new place, then changes in
    /// place, each row standing for the old row `from_old` names.
    fn apply(old: &[(u32, u64)], new: &[(u32, u64)], changes: &Changes) -> Vec<(u32, u64)> {
        let mut list: Vec<(u32, u64)> = old.to_vec();
        for at in changes.removed.iter().rev() {
            list.remove(*at);
        }
        for at in &changes.inserted {
            list.insert(*at, new[*at]);
        }
        for at in &changes.changed {
            list[*at] = new[*at];
        }
        list
    }

    fn random_list(random: &mut Random, keys: u32, length: usize) -> Vec<(u32, u64)> {
        let mut pool: Vec<u32> = (0..keys).collect();
        random.shuffle(&mut pool);
        pool.truncate(length);
        pool.into_iter().map(|key| (key, random.below(3))).collect()
    }

    #[test]
    fn applying_the_changes_gives_the_new_list() {
        let mut random = Random::new(7);
        for _ in 0..5_000 {
            let (old_length, new_length) = (random.below(10) as usize, random.below(10) as usize);
            let old = random_list(&mut random, 12, old_length);
            let new = random_list(&mut random, 12, new_length);
            let changes = changes(&old, &new);
            assert_eq!(apply(&old, &new, &changes), new, "{old:?} -> {new:?}: {changes:?}");
            for (new_at, old_at) in changes.from_old.iter().enumerate() {
                if let Some(old_at) = old_at {
                    let kept = old[*old_at].0 == new[new_at].0;
                    let replaced = !new.iter().any(|row| row.0 == old[*old_at].0);
                    assert!(kept || replaced, "a row stands only for itself or for one that went");
                }
            }
        }
    }

    #[test]
    fn rows_kept_in_order_are_not_touched() {
        let old = [(1, 0), (2, 0), (3, 0)];
        let new = [(1, 0), (2, 1), (3, 0), (4, 0)];
        let changes = changes(&old, &new);
        assert_eq!(changes.removed, Vec::<usize>::new());
        assert_eq!(changes.inserted, [3]);
        assert_eq!(changes.changed, [1]);
        assert_eq!(changes.from_old, [Some(0), Some(1), Some(2), None]);
    }

    #[test]
    fn a_row_replaced_in_its_place_changes_rather_than_moves() {
        // A message being sent (key 9) that was sent and got its id (key 4), at the top.
        let old = [(9, 0), (1, 0), (2, 0)];
        let new = [(4, 0), (1, 0), (2, 0)];
        let changes = changes(&old, &new);
        assert!(changes.removed.is_empty() && changes.inserted.is_empty());
        assert_eq!(changes.changed, [0]);
        assert_eq!(changes.from_old[0], Some(0));
    }

    #[test]
    fn nothing_changed_is_empty() {
        let rows = [(1, 5), (2, 6)];
        assert!(changes(&rows, &rows).is_empty());
    }
}
