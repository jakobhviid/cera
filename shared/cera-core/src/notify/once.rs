//! One notification for one invitation (the events flow review, "Answering invitations": the invitation's notice
//! "replaces Mail's notification for an invitation mail"). An invitation reaches the person twice: as a mail, and as an
//! event Proton put in their calendar, and each has its notification (`notice::message`, `notice::invitation`). The
//! invitation's has the answers, so where both would show, only it does: a mail's notice that names an event the
//! invitation notice covers is not posted, or is withdrawn once the invitation's is.
//!
//! The mail comes first as a rule, before the calendar's own steps have brought the event in, so its notice cannot yet
//! name it. It is posted as Proton's subject says it, and remembered ([`Once::pending`]): once the store holds the event
//! the notice is posted again in place with the event's words, or withdrawn where the invitation's notice is showing.
//! Nothing here asks Proton: it only follows what the two notifiers told.

use std::collections::{BTreeMap, BTreeSet};

use jiff::{SignedDuration, Timestamp};

use super::Change;
use super::calendar::{CalendarChanges, InvitationChange};
use crate::invite_names::{InviteName, read_subject};

/// How long a mail's notice waits to be named: the calendar's own steps bring an event in within minutes (every 30 s
/// while a window is open, every five minutes with none).
pub const NAMED_WITHIN: SignedDuration = SignedDuration::from_mins(30);

type Event = (String, String);

/// What is remembered of a posted invitation mail's notice that is not named yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: u64,
    pub remote: String,
    pub thread: u64,
    pub from: String,
    pub from_name: String,
    pub subject: String,
    since: Timestamp,
}

/// One account's mail and invitation notices, so no event is told twice.
#[derive(Debug, Default)]
pub struct Once {
    /// Mail notices showing, naming an event, by the event: the message's local ID and Proton's.
    named: BTreeMap<Event, (u64, String)>,
    /// Invitation notices showing, by the event.
    invited: BTreeSet<Event>,
    /// Mail notices of invitations posted without a name, by the message's local ID.
    pending: BTreeMap<u64, Pending>,
}

fn key(name: &InviteName) -> Event {
    (name.calendar_id.clone(), name.event_id.clone())
}

impl Once {
    /// `changes` as the mail notifier made them (their events named where they could be), less the notices the
    /// invitation's covers.
    pub fn mail(&mut self, changes: Vec<Change>, now: Timestamp) -> Vec<Change> {
        let mut out = Vec::with_capacity(changes.len());
        for change in changes {
            match &change {
                Change::Post { invite: Some(invite), id, remote, .. } => {
                    let event = key(invite);
                    if self.invited.contains(&event) {
                        continue;
                    }
                    self.named.insert(event, (*id, remote.clone()));
                }
                Change::Post { invite: None, id, remote, thread, from, from_name, subject } if read_subject(subject).is_some() => {
                    let pending = Pending {
                        id: *id,
                        remote: remote.clone(),
                        thread: *thread,
                        from: from.clone(),
                        from_name: from_name.clone(),
                        subject: subject.clone(),
                        since: now,
                    };
                    self.pending.insert(*id, pending);
                }
                Change::Withdraw { id, .. } => {
                    self.named.retain(|_, (named, _)| named != id);
                    self.pending.remove(id);
                }
                _ => {}
            }
            out.push(change);
        }
        out
    }

    /// What the calendar's notifier tells: an invitation notice posted withdraws the mail's of the same event.
    pub fn calendar(&mut self, changes: &CalendarChanges) -> Vec<Change> {
        let mut withdraw = Vec::new();
        for change in &changes.invitations {
            match change {
                InvitationChange::Post(waiting) => {
                    let event = (waiting.calendar_id.clone(), waiting.event_id.clone());
                    if let Some((id, remote)) = self.named.remove(&event) {
                        withdraw.push(Change::Withdraw { id, remote });
                    }
                    self.invited.insert(event);
                }
                InvitationChange::Withdraw { calendar_id, event_id } => {
                    self.invited.remove(&(calendar_id.clone(), event_id.clone()));
                }
            }
        }
        withdraw
    }

    /// The mail notices still waiting to be named at `now`; those waiting longer than [`NAMED_WITHIN`] are given up.
    pub fn pending(&mut self, now: Timestamp) -> Vec<Pending> {
        self.pending.retain(|_, pending| now.duration_since(pending.since) <= NAMED_WITHIN);
        self.pending.values().cloned().collect()
    }

    /// The store now names these (`names`, by message): each posted again in place with its event's words, or
    /// withdrawn where the invitation's notice for it is showing.
    pub fn named_now(&mut self, names: BTreeMap<u64, InviteName>) -> Vec<Change> {
        let mut changes = Vec::new();
        for (id, invite) in names {
            let Some(pending) = self.pending.remove(&id) else { continue };
            let event = key(&invite);
            if self.invited.contains(&event) {
                changes.push(Change::Withdraw { id, remote: pending.remote });
                continue;
            }
            self.named.insert(event, (id, pending.remote.clone()));
            changes.push(Change::Post {
                id,
                remote: pending.remote,
                thread: pending.thread,
                from: pending.from,
                from_name: pending.from_name,
                subject: pending.subject,
                invite: Some(Box::new(invite)),
            });
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invite_names::Kind;
    use crate::notify::calendar::Waiting;

    const SUBJECT: &str = "Invitation for an event starting on Thursday, December 31st, 2026 at 2:00 PM (GMT+00:00)";

    fn at(minutes: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + minutes * 60).expect("a time")
    }

    fn name(event: &str) -> InviteName {
        InviteName {
            kind: Kind::Invitation,
            title: "Design sync".into(),
            who: None,
            start: at(0).to_zoned(jiff::tz::TimeZone::UTC),
            all_day: false,
            calendar_id: "cal".into(),
            event_id: event.into(),
            answer: None,
        }
    }

    fn post(id: u64, subject: &str, invite: Option<InviteName>) -> Change {
        Change::Post {
            id,
            remote: format!("r{id}"),
            thread: 1,
            from: "jane@proton.test".into(),
            from_name: "Jane".into(),
            subject: subject.into(),
            invite: invite.map(Box::new),
        }
    }

    fn waiting(event: &str) -> CalendarChanges {
        let waiting = Waiting {
            calendar_id: "cal".into(),
            event_id: event.into(),
            title: "Design sync".into(),
            organizer: None,
            start: at(0).to_zoned(jiff::tz::TimeZone::UTC),
            all_day: false,
            created: 0,
        };
        CalendarChanges { reminders: Vec::new(), invitations: vec![InvitationChange::Post(waiting)] }
    }

    #[test]
    fn the_invitation_notice_replaces_a_named_mail_notice() {
        let mut once = Once::default();
        let posted = once.mail(vec![post(1, SUBJECT, Some(name("ev")))], at(0));
        assert_eq!(posted.len(), 1, "the mail's notice names the event, so it shows");
        let withdrawn = once.calendar(&waiting("ev"));
        assert_eq!(withdrawn, [Change::Withdraw { id: 1, remote: "r1".into() }], "the invitation's replaces it");
        assert!(once.calendar(&waiting("ev")).is_empty(), "once");
    }

    #[test]
    fn a_mail_notice_after_the_invitation_notice_is_not_posted() {
        let mut once = Once::default();
        assert!(once.calendar(&waiting("ev")).is_empty());
        assert!(once.mail(vec![post(1, SUBJECT, Some(name("ev")))], at(0)).is_empty());
        let other = once.mail(vec![post(2, SUBJECT, Some(name("other")))], at(0));
        assert_eq!(other.len(), 1, "another event's mail still shows");
    }

    #[test]
    fn a_notice_posted_unnamed_is_named_or_withdrawn_when_the_store_has_the_event() {
        let mut once = Once::default();
        let posted = once.mail(vec![post(1, SUBJECT, None), post(2, "Lunch?", None)], at(0));
        assert_eq!(posted.len(), 2, "both show as they are");
        let waiting_for = once.pending(at(1));
        assert_eq!(waiting_for.iter().map(|pending| pending.id).collect::<Vec<_>>(), [1], "only the invitation's mail waits for a name");
        let again = once.named_now(BTreeMap::from([(1, name("ev"))]));
        assert!(matches!(again.as_slice(), [Change::Post { id: 1, invite: Some(_), .. }]), "posted again in place, named: {again:?}");
        assert!(once.pending(at(2)).is_empty());
        // The invitation's notice then replaces it.
        assert_eq!(once.calendar(&waiting("ev")), [Change::Withdraw { id: 1, remote: "r1".into() }]);

        let mut once = Once::default();
        once.mail(vec![post(5, SUBJECT, None)], at(0));
        once.calendar(&waiting("ev2"));
        let gone = once.named_now(BTreeMap::from([(5, name("ev2"))]));
        assert_eq!(gone, [Change::Withdraw { id: 5, remote: "r5".into() }], "the invitation's notice shows already: the mail's goes");
    }

    #[test]
    fn a_notice_not_named_in_time_is_left_as_it_was_and_a_withdrawn_one_is_forgotten() {
        let mut once = Once::default();
        once.mail(vec![post(1, SUBJECT, None), post(2, SUBJECT, None)], at(0));
        once.mail(vec![Change::Withdraw { id: 2, remote: "r2".into() }], at(1));
        assert_eq!(once.pending(at(5)).len(), 1, "read elsewhere: nothing to name");
        assert!(once.pending(at(31)).is_empty(), "given up after half an hour");
    }
}
