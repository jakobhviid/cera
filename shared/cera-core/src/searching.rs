//! One search over the sources (maintainer, 2026-12-28: "searching both is just an abstract above them and a pointer
//! to what index the result came from"; DESIGN.md, "Search"). An account has two sources: **this computer**, the
//! account's content index (docs/design/caching.md, step 5) and the messages its store holds, and **Proton**, whose
//! search covers subjects, senders and recipients. [`Part`] asks one account's sources; [`Merged`] puts what they
//! found in one list, each message once (the same message found by both is one result, found [`Origin::Both`]), each
//! with a pointer to where it was found: the account, by its place among the accounts searched, and the [`Origin`]. A
//! search over several accounts is the same layer above them: each account's part asked, all merged into one
//! [`Merged`] ([`search`]). Every account is a key (AGENTS.md): nothing here assumes one.
//!
//! **Requests:** this computer's source asks Proton nothing (the store alone); Proton's asks one page per account per
//! question ([`OpenAccount::ask_proton`]), no more than the SDK's own search asks for the same words (`guard.rs`,
//! `a_search_over_two_accounts_asks_each_proton_once`). When each source is asked is the platform's, as the search
//! field's [`crate::finding::Pacer`] says.
//!
//! **Order:** [`Merged::sorted`] by a list's [`Shape`], newest first by default; [`Merged::hits`] as they came, each
//! source's results newest first, for a list whose rows must not move once shown (the search field's suggestions,
//! DESIGN.md, "What Go To is for, and its rules").

use std::sync::Arc;
use std::time::Duration;

use jiff::Zoned;

use crate::core::OpenAccount;
use crate::finding::{self, Found, Query, Said};
use crate::mail::MailError;
use crate::places::Places;
use crate::problem::Problem;
use crate::views::shape::Shape;

/// Where a search looks for an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// This computer: the content index and the messages the store holds. No request.
    ThisComputer,
    /// Proton's search: subjects, senders and recipients. One request.
    Proton,
}

/// Where a result was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    ThisComputer,
    Proton,
    Both,
}

impl Origin {
    pub fn of(source: Source) -> Self {
        match source {
            Source::ThisComputer => Origin::ThisComputer,
            Source::Proton => Origin::Proton,
        }
    }

    /// Found by `source` too.
    pub fn and(self, source: Source) -> Self {
        if self == Origin::of(source) { self } else { Origin::Both }
    }

    /// The words the window shows for it: "Found on this computer", "Found at Proton".
    pub fn words(self) -> &'static str {
        match self {
            Origin::ThisComputer => "Found on this computer",
            Origin::Proton => "Found at Proton",
            Origin::Both => "Found on this computer and at Proton",
        }
    }
}

/// A message found: its account (its place among those searched), the message, and where it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub account: usize,
    pub found: Found,
    pub origin: Origin,
}

/// What a source's results changed of a [`Merged`]: the hits new to it, by their place in [`Merged::hits`], and the
/// hits already there that this source found too (their origin now [`Origin::Both`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Added {
    pub new: Vec<usize>,
    pub widened: Vec<usize>,
}

/// The results of one search, over one account or several: each message once, with where it was found.
#[derive(Clone, Debug, Default)]
pub struct Merged {
    hits: Vec<Hit>,
}

/// Whether `a` and `b` are the same message of one account: the same store ID, or the same Proton ID (a message
/// Proton found that the store lacks has no store ID).
fn same(a: &Found, b: &Found) -> bool {
    is(a, b.row.id, b.remote.as_deref())
}

/// Whether `found` is the message of store ID `id` (0 for none) or Proton ID `remote`.
fn is(found: &Found, id: u64, remote: Option<&str>) -> bool {
    (id != 0 && found.row.id == id) || (remote.is_some() && found.remote.as_deref() == remote)
}

impl Merged {
    /// What `source` found for account `account`, merged in: a message already there gains the source (and the store's
    /// row, where it had only Proton's), a new one is added after what is there, the new ones newest first.
    pub fn add(&mut self, account: usize, source: Source, found: &[Found]) -> Added {
        let mut added = Added::default();
        let mut fresh: Vec<Found> = Vec::new();
        for candidate in found {
            if let Some(at) = self.hits.iter().position(|hit| hit.account == account && same(&hit.found, candidate)) {
                let hit = &mut self.hits[at];
                let origin = hit.origin.and(source);
                if origin != hit.origin && !added.widened.contains(&at) {
                    added.widened.push(at);
                }
                hit.origin = origin;
                if hit.found.row.id == 0 && candidate.row.id != 0 {
                    hit.found = candidate.clone();
                }
            } else if !fresh.iter().any(|known| same(known, candidate)) {
                fresh.push(candidate.clone());
            }
        }
        fresh.sort_by_key(|found| std::cmp::Reverse(found.row.time));
        for found in fresh {
            added.new.push(self.hits.len());
            self.hits.push(Hit { account, found, origin: Origin::of(source) });
        }
        added
    }

    /// Another search's results merged in, each hit with its own origin: the layer above several accounts.
    pub fn join(&mut self, other: Merged) {
        for hit in other.hits {
            match hit.origin {
                Origin::Both => {
                    self.add(hit.account, Source::ThisComputer, std::slice::from_ref(&hit.found));
                    self.add(hit.account, Source::Proton, std::slice::from_ref(&hit.found));
                }
                Origin::ThisComputer => {
                    self.add(hit.account, Source::ThisComputer, std::slice::from_ref(&hit.found));
                }
                Origin::Proton => {
                    self.add(hit.account, Source::Proton, std::slice::from_ref(&hit.found));
                }
            }
        }
    }

    /// The hits as they came: each source's results newest first, after those before them.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    /// The hits in a list's order: `shape`'s sort (newest first by default), ties by account and as they came.
    pub fn sorted(&self, shape: &Shape) -> Vec<&Hit> {
        let mut sorted: Vec<(usize, &Hit)> = self.hits.iter().enumerate().collect();
        sorted.sort_by(|(at_a, a), (at_b, b)| {
            shape.compare(&a.found.row, &b.found.row).then(a.account.cmp(&b.account)).then(at_a.cmp(at_b))
        });
        sorted.into_iter().map(|(_, hit)| hit).collect()
    }

    /// Where account `account`'s message with store ID `id` (0 for none) or Proton ID `remote` was found, if it was.
    pub fn origin(&self, account: usize, id: u64, remote: Option<&str>) -> Option<Origin> {
        self.hits.iter().find(|hit| hit.account == account && is(&hit.found, id, remote)).map(|hit| hit.origin)
    }
}

/// One account's part in a search: its place among the accounts searched, the account, and the place searched in it
/// (none for every mailbox, as its All Mail setting says).
#[derive(Clone)]
pub struct Part {
    pub account: usize,
    pub open: Arc<OpenAccount>,
    pub place: Option<u64>,
}

impl Part {
    /// The part of the account at `account`, with Proton user ID `user_id` and places `places`, in a search for `query`
    /// scoped to `scoped`: none when an Account token names another account or a Folder or Label token a place it has
    /// not got, so it is not asked.
    pub fn of(account: usize, open: Arc<OpenAccount>, user_id: &str, places: &Places, scoped: Option<u64>, query: &Query) -> Option<Part> {
        if query.account().is_some_and(|only| only != user_id) {
            return None;
        }
        match finding::searched(query, places, scoped) {
            finding::Searched::In(place) => Some(Part { account, open, place }),
            finding::Searched::Nowhere => None,
        }
    }

    /// This computer's matches for `query` (as of `now`), `count` at most, best first: what the account's content index
    /// finds for the words in the place searched, kept to the tokens. The store alone; none for fewer than two letters
    /// or with content search off.
    pub async fn this_computer(&self, query: &Query, count: usize, now: &Zoned) -> Result<Vec<Found>, MailError> {
        let words = query.text().trim();
        if words.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let label = self.open.search_label(self.place).await?;
        self.open.content_matches_where(words, Some(label.as_u64()), count, |found| query.keeps(found, now)).await
    }

    /// Proton's matches for `query` (as of `now`), one page of `count`, newest first: one request, given up after
    /// `wait`; offline, none asked.
    pub async fn proton(&self, query: &Query, count: usize, wait: Duration, now: &Zoned) -> Result<Vec<Found>, Said> {
        self.open.ask_proton(query, self.place, count, wait, now).await.map_err(|error| said(&error))
    }

    /// Both sources for this account, merged: the per-account layer.
    pub async fn both(&self, query: &Query, wait: Duration, now: &Zoned) -> (Merged, Option<Said>) {
        let mut merged = Merged::default();
        match self.this_computer(query, finding::MESSAGES_SHOWN, now).await {
            Ok(found) => {
                merged.add(self.account, Source::ThisComputer, &found);
            }
            Err(error) => tracing::info!(%error, "the content index could not be searched"),
        }
        let mut failed = None;
        if query.searchable() {
            match self.proton(query, finding::PROTON_PAGE, wait, now).await {
                Ok(found) => {
                    merged.add(self.account, Source::Proton, &found);
                }
                Err(why) => failed = Some(why),
            }
        }
        (merged, failed)
    }
}

/// What the field says when Proton gave no answer for `error`.
pub fn said(error: &MailError) -> Said {
    match error {
        MailError::Proton(Problem::Offline) => Said::Offline,
        _ => Said::NoAnswer,
    }
}

/// Asks `source` of each part at once, for `query` (as of `now`): each account's matches by its place, or why Proton
/// gave none. This computer's are [`finding::MESSAGES_SHOWN`] at most, Proton's one page of [`finding::PROTON_PAGE`].
pub async fn ask(parts: &[Part], source: Source, query: &Query, wait: Duration, now: &Zoned) -> Vec<(usize, Result<Vec<Found>, Said>)> {
    let asked = parts.iter().map(|part| async move {
        let found = match source {
            Source::ThisComputer => part.this_computer(query, finding::MESSAGES_SHOWN, now).await.or_else(|error| {
                tracing::info!(%error, "the content index could not be searched");
                Ok(Vec::new())
            }),
            Source::Proton => part.proton(query, finding::PROTON_PAGE, wait, now).await,
        };
        (part.account, found)
    });
    futures::future::join_all(asked).await
}

/// The search over every part, both sources each, merged: the layer above the accounts. Each account's Proton is asked
/// once (none for fewer than two letters and no token); the reasons any gave no answer come with it.
pub async fn search(parts: &[Part], query: &Query, wait: Duration, now: &Zoned) -> (Merged, Vec<(usize, Said)>) {
    let each = futures::future::join_all(parts.iter().map(|part| async move { (part.account, part.both(query, wait, now).await) })).await;
    let mut merged = Merged::default();
    let mut failed = Vec::new();
    for (account, (part, why)) in each {
        merged.join(part);
        if let Some(why) = why {
            failed.push((account, why));
        }
    }
    (merged, failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::MessageRow;
    use crate::views::shape::Sort;

    fn found(id: u64, remote: &str, time: u64) -> Found {
        let row = MessageRow {
            id,
            conversation: false,
            from: String::new(),
            from_name: String::new(),
            to: String::new(),
            subject: format!("m{id}"),
            time,
            unread: false,
            messages: 1,
            starred: false,
            attachments: false,
            size: 0,
            draft: false,
            recipients: Vec::new(),
            labels: Vec::new(),
        };
        Found { row, remote: Some(remote.to_owned()) }
    }

    #[test]
    fn the_same_message_from_both_sources_is_one_hit_found_by_both() {
        let mut merged = Merged::default();
        let here = merged.add(0, Source::ThisComputer, &[found(1, "r1", 10), found(2, "r2", 30)]);
        // Newest first within what one source brought.
        assert_eq!(here.new, [0, 1]);
        assert_eq!(merged.hits()[0].found.row.id, 2);
        // Proton's copy of message 1 as the store lacks it (no store ID), and one only Proton found.
        let proton = merged.add(0, Source::Proton, &[found(0, "r1", 10), found(0, "r9", 20)]);
        assert_eq!(proton, Added { new: vec![2], widened: vec![1] });
        assert_eq!(merged.hits().len(), 3);
        assert_eq!(merged.origin(0, 1, None), Some(Origin::Both));
        assert_eq!(merged.origin(0, 0, Some("r9")), Some(Origin::Proton));
        assert_eq!(merged.origin(0, 2, Some("r2")), Some(Origin::ThisComputer));
        // The store's row is kept: Enter opens it without a request.
        assert_eq!(merged.hits()[1].found.row.id, 1);
        // Asked again, nothing changes.
        assert_eq!(merged.add(0, Source::Proton, &[found(0, "r1", 10)]), Added::default());
    }

    #[test]
    fn accounts_are_kept_apart_and_merged_newest_first() {
        let mut one = Merged::default();
        one.add(0, Source::ThisComputer, &[found(1, "r1", 10)]);
        one.add(0, Source::Proton, &[found(1, "r1", 10), found(0, "r3", 40)]);
        let mut two = Merged::default();
        // The same IDs in another account are another message.
        two.add(1, Source::Proton, &[found(1, "r1", 20)]);
        let mut all = Merged::default();
        all.join(one);
        all.join(two);
        let order: Vec<(usize, u64, Origin)> = all.sorted(&Shape::default()).iter().map(|hit| (hit.account, hit.found.row.time, hit.origin)).collect();
        assert_eq!(order, [(0, 40, Origin::Proton), (1, 20, Origin::Proton), (0, 10, Origin::Both)]);
        let oldest = Shape { sort: Sort::Date, reversed: true, ..Shape::default() };
        assert_eq!(all.sorted(&oldest).first().map(|hit| hit.found.row.time), Some(10));
        assert_eq!(Origin::Both.words(), "Found on this computer and at Proton");
    }
}
