//! Telling people, with Undo (DESIGN.md, "Telling people, with Undo"; ARCHITECTURE.md, "Calendar"), against a fake
//! Proton: a change that tells people waits, shown at once as it will be and marked as on its way; Undo inside the wait
//! leaves the event as it was with nothing sent; at the end of the wait (or Send Now) it goes as it always went; a
//! second answer takes the first's place; a change to the same event sends the waiting one first.

use std::time::{Duration, Instant};

use cera_core::calendar::{Doing, EventFields, HeldTimes, LEAST_WAIT_SECONDS, Shown, Target, Telling};
use cera_core::invitations::Answer;

use crate::at_once::{Switches, a_meeting_shown, an_invitation_shown, mails, shown, syncs, taking};
use crate::calendar::{CALENDAR, calendar, fields};

fn moved(now: &EventFields, start: i8) -> (EventFields, Shown) {
    let fields = EventFields { when: fields("", start, start + 1).when, ..now.clone() };
    let shown = Shown::Changed { calendar_id: CALENDAR.into(), event_id: "ev1".into(), fields: fields.clone(), times: HeldTimes::Own };
    (fields, shown)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_tells_people_waits_and_undo_sends_nothing() {
    let fake = calendar().await;
    taking(&fake, &Switches::default()).await;
    crate::calendar::invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    a_meeting_shown(&fake, &account).await;
    let now = account.event(CALENDAR, "ev1").await.expect("read");
    let (syncs_before, mails_before) = (syncs(&fake).await, mails(&fake).await);
    assert!(account.hold_seconds().await >= LEAST_WAIT_SECONDS, "the account's Undo Send, at least a moment to take it back");

    let (moved, shown_as) = moved(&now, 14);
    let hold = account.hold(shown_as).await.expect("held");
    assert_eq!(shown(&account).await, vec![(14, true)], "shown where it will be, on its way");
    assert!(account.holds_waiting());
    assert!(account.undo_hold(hold.id), "taken back inside the wait");
    let ended = account.after_hold(hold, account.update_event(CALENDAR, "ev1", &moved)).await.expect("ended");
    assert_eq!(ended, Telling::Undone);
    assert_eq!(shown(&account).await, vec![(10, false)], "as it was");
    assert!(!account.holds_waiting());
    assert!(!account.undo_hold(hold.id), "gone");
    assert_eq!((syncs(&fake).await, mails(&fake).await), (syncs_before, mails_before), "nothing written, no one told");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_change_goes_at_the_end_of_the_wait_or_at_once_with_send_now() {
    let fake = calendar().await;
    taking(&fake, &Switches::default()).await;
    crate::calendar::invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    a_meeting_shown(&fake, &account).await;
    let now = account.event(CALENDAR, "ev1").await.expect("read");
    let (syncs_before, mails_before) = (syncs(&fake).await, mails(&fake).await);

    let (moved_to, shown_as) = moved(&now, 14);
    let hold = account.hold(shown_as).await.expect("held");
    let started = Instant::now();
    let ended = account.after_hold(hold, account.update_event(CALENDAR, "ev1", &moved_to)).await.expect("sent");
    assert!(started.elapsed() >= Duration::from_secs(LEAST_WAIT_SECONDS.into()), "it waited");
    assert!(matches!(ended, Telling::Sent(())));
    assert_eq!(shown(&account).await, vec![(14, false)], "where it was moved, no longer on its way");
    assert_eq!((syncs(&fake).await, mails(&fake).await), (syncs_before + 1, mails_before + 1), "the change and its update, once");

    let now = account.event(CALENDAR, "ev1").await.expect("read");
    let (moved_to, shown_as) = moved(&now, 16);
    let hold = account.hold(shown_as).await.expect("held");
    account.send_held_now();
    let started = Instant::now();
    let ended = account.after_hold(hold, account.update_event(CALENDAR, "ev1", &moved_to)).await.expect("sent");
    assert!(started.elapsed() < Duration::from_secs(LEAST_WAIT_SECONDS.into()), "Send Now does not wait");
    assert!(matches!(ended, Telling::Sent(())));
    assert_eq!(shown(&account).await, vec![(16, false)]);
    assert_eq!((syncs(&fake).await, mails(&fake).await), (syncs_before + 2, mails_before + 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_to_an_event_whose_change_waits_sends_that_one_first() {
    let fake = calendar().await;
    taking(&fake, &Switches::default()).await;
    crate::calendar::invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    a_meeting_shown(&fake, &account).await;
    let now = account.event(CALENDAR, "ev1").await.expect("read");
    let syncs_before = syncs(&fake).await;
    let (moved_to, shown_as) = moved(&now, 14);
    let hold = account.hold(shown_as).await.expect("held");
    let target = Target { calendar_id: CALENDAR.into(), event_id: "ev1".into(), moment: None };
    let started = Instant::now();
    let (ended, read) = tokio::join!(account.after_hold(hold, account.update_event(CALENDAR, "ev1", &moved_to)), account.asking(&target, Doing::Change, false));
    assert!(matches!(ended, Ok(Telling::Sent(()))));
    assert!(started.elapsed() < Duration::from_secs(LEAST_WAIT_SECONDS.into()), "the next change does not wait for the first's wait");
    assert_eq!(read.expect("read").1.when, moved_to.when, "the next change is read from what Proton has");
    assert_eq!(syncs(&fake).await, syncs_before + 1);
}

/// A card or pane open on the event reads it again as its change waits (the windows' watch rings): it reads the change
/// as it will be, and its Undo stays (found on the VM, 2026-12-30: the read sent the change at once).
#[tokio::test(flavor = "multi_thread")]
async fn reading_an_event_whose_change_waits_shows_it_and_sends_nothing() {
    let fake = calendar().await;
    taking(&fake, &Switches::default()).await;
    crate::calendar::invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    a_meeting_shown(&fake, &account).await;
    let now = account.event(CALENDAR, "ev1").await.expect("read");
    let (syncs_before, mails_before) = (syncs(&fake).await, mails(&fake).await);
    let (moved_to, shown_as) = moved(&EventFields { title: "Cera test: design review, later".into(), ..now }, 14);
    let hold = account.hold(shown_as).await.expect("held");
    let target = Target { calendar_id: CALENDAR.into(), event_id: "ev1".into(), moment: None };
    let read = account.read_target(&target).await.expect("read");
    assert_eq!((read.title.as_str(), &read.when), (moved_to.title.as_str(), &moved_to.when), "as it will be");
    assert!(account.undo_hold(hold.id), "Undo still takes it back");
    let ended = account.after_hold(hold, account.update_event(CALENDAR, "ev1", &moved_to)).await.expect("ended");
    assert_eq!(ended, Telling::Undone);
    assert_eq!((syncs(&fake).await, mails(&fake).await), (syncs_before, mails_before), "nothing sent");
    assert_eq!(account.read_target(&target).await.expect("read").title, "Cera test: design review", "as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_answer_takes_the_first_ones_place() {
    let fake = calendar().await;
    taking(&fake, &Switches::default()).await;
    crate::calendar::invitations(&fake).await;
    let (_core, account) = fake.sign_in().await;
    let (info, _) = an_invitation_shown(&fake, &account).await;
    let organiser = account.invitation_organiser(&info, "ev1").await.expect("the organiser, from the store");
    assert!(!organiser.email.is_empty());
    let mails_before = mails(&fake).await;
    let answering = |answer| Shown::Answered { calendar_id: CALENDAR.into(), event_id: "ev1".into(), answer };

    let first = account.hold(answering(Answer::Maybe)).await.expect("held");
    let second = account.hold(answering(Answer::Yes)).await.expect("held");
    let (from, to) = crate::at_once::week();
    let found = account.occurrences(CALENDAR, &from, &to).await.expect("read");
    assert_eq!(found[0].invited.as_ref().and_then(|invited| invited.answer), Some(Answer::Yes), "the last answer shows");
    assert!(found[0].sending);
    account.send_held_now();
    let (first, second) = tokio::join!(
        account.after_hold(first, account.answer_event(&info, "ev1", Answer::Maybe)),
        account.after_hold(second, account.answer_event(&info, "ev1", Answer::Yes))
    );
    assert!(matches!(first, Ok(Telling::Replaced)), "the first never goes");
    assert!(matches!(second, Ok(Telling::Sent(_))));
    assert_eq!(mails(&fake).await, mails_before + 1, "one reply, the last answer");
}
