//! A large mailbox's stored lists (review-mail-robustness.md, P5): a list Cera sorts or filters reads the store, and
//! after its first read only what a write moved. No request to Proton is made by any of it.

use std::time::{Duration, Instant};

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::places::Kind;
use cera_core::views::live::PlaceView;
use cera_core::views::shape::{Shape, Sort};
use crate::common::FakeProton;
use crate::views::{inbox_message, settled};
use mail_api::services::proton::common::MessageId;
use mail_api::services::proton::response_data::MessageCount;
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::message_body_test_params;
use mail_core_api::services::proton::LabelId;

const WAIT: Duration = Duration::from_secs(900);

/// An account whose inbox holds `count` messages, every third unread, and whose archive holds one unread message.
async fn large(count: usize) -> FakeProton {
    let messages: Vec<_> = (0..count)
        .map(|n| inbox_message(&format!("m-{n}"), &format!("Subject {n:06}"), 1_700_100_000 - n as u64, n % 3 == 0))
        .collect();
    let mut archived = inbox_message("a-1", "Archived", 1_600_000_000, true);
    archived.label_ids = vec![LabelId::archive(), LabelId::all_mail()];
    let params = Params {
        message_count: vec![
            MessageCount { label_id: LabelId::inbox(), total: count as u64, unread: messages.iter().filter(|m| m.unread).count() as u64 },
            MessageCount { label_id: LabelId::archive(), total: 1, unread: 1 },
        ],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::archive()).respond_with(vec![archived]).await;
    fake
}

/// The inbox and the archive, stored in the account as a window loads them, and the archive's one row.
async fn loaded(account: &OpenAccount, count: usize) -> (u64, u64, PlaceView, PlaceView) {
    let places = account.places().await.expect("places");
    let id = |kind| places.system.iter().find(|place| place.kind == kind).expect("place").id;
    let (inbox, archive) = (id(Kind::Inbox), id(Kind::Archive));
    let mut paged = account.open_place(inbox, 150).await.expect("open");
    tokio::time::timeout(WAIT, async {
        while paged.rows().len() < count {
            paged.next_change().await.expect("change");
            if paged.rows().len() < count {
                paged.load_more().await.expect("more");
            }
        }
    })
    .await
    .expect("the inbox in the store");
    let mut archived = account.open_place(archive, 10).await.expect("open archive");
    settled(&mut archived, 1).await;
    (inbox, archive, paged, archived)
}

/// Marks `row` read in the store.
async fn read(account: &OpenAccount, place: u64, row: &MessageRow) {
    if row.conversation {
        account.act_on_threads(Act::Read, place, &[row.id]).await.expect("read");
    } else {
        account.act(Act::Read, &[row.id]).await.expect("read");
    }
}

/// The ids of a list's rows, in order.
fn ids(rows: &[MessageRow]) -> Vec<u64> {
    rows.iter().map(|row| row.id).collect()
}

/// Waits until `view` shows `count` rows, taking its changes.
async fn until(view: &mut PlaceView, count: usize) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while view.rows().len() != count {
            view.next_change().await.expect("a change");
        }
    })
    .await
    .expect("the change in time");
}

/// A write to a row of another place wakes every stored list of the account, and none of them reads the place again:
/// no row is built as a model and no change reaches the window (it would diff the whole list for nothing).
#[tokio::test(flavor = "multi_thread")]
async fn a_write_in_another_place_leaves_a_stored_list_alone() {
    let fake = large(300).await;
    fake.proton.mock_put_messages_read(vec![MessageId::from("a-1".to_owned())], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let (inbox, archive, _paged, archived) = loaded(&account, 300).await;

    let mut by_subject = account.open_shaped(inbox, 10, Shape { sort: Sort::Subject, ..Shape::default() }).await.expect("open");
    tokio::time::timeout(WAIT, by_subject.next_change()).await.expect("in time").expect("rows");
    assert_eq!(by_subject.rows().len(), 300);
    let (models, signatures) = by_subject.stored_cost().expect("a stored list");
    assert_eq!(models, 300, "the first read builds every row once");

    let asked = fake.requests("GET", "/mail/v4/messages").await.len();
    read(&account, archive, &archived.rows()[0]).await;
    let change = tokio::time::timeout(Duration::from_secs(2), by_subject.next_change()).await;
    assert!(change.is_err(), "the list was given a change for a write elsewhere");
    assert_eq!(fake.requests("GET", "/mail/v4/messages").await.len(), asked, "a store read asked Proton for mail");
    let (models_after, signatures_after) = by_subject.stored_cost().expect("a stored list");
    assert_eq!(models_after, models, "no row was built again");
    assert!(signatures_after > signatures, "the write was looked at: by signatures, not by models");
}

/// A write to one row of the place builds that row alone and puts it where the order says; the list is what a full
/// read of the place gives.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_that_changed_is_read_alone_and_put_in_its_place() {
    let fake = large(300).await;
    let (_core, account) = fake.sign_in().await;
    let (inbox, _archive, _paged, _archived) = loaded(&account, 300).await;

    // Unread mail, oldest first: a row read leaves the list; and by subject, a row read stays where it is.
    let shape = Shape { unread: true, reversed: true, ..Shape::default() };
    let mut unread = account.open_shaped(inbox, 10, shape).await.expect("open");
    tokio::time::timeout(WAIT, unread.next_change()).await.expect("in time").expect("rows");
    assert_eq!(unread.rows().len(), 100);
    let (models, _) = unread.stored_cost().expect("a stored list");

    let middle = unread.rows()[40].clone();
    fake.proton.mock_put_messages_read(vec![MessageId::from(format!("m-{}", 297 - 3 * 40))], vec![]).await;
    read(&account, inbox, &middle).await;
    until(&mut unread, 99).await;
    let (models_after, _) = unread.stored_cost().expect("a stored list");
    assert_eq!(models_after - models, 1, "one row changed: one row built");
    assert!(!unread.rows().iter().any(|row| row.id == middle.id), "the row read left the list");

    // What the patched list holds is what a fresh, whole read of the place gives.
    let mut fresh = account.open_shaped(inbox, 10, shape).await.expect("open");
    tokio::time::timeout(WAIT, fresh.next_change()).await.expect("in time").expect("rows");
    assert_eq!(ids(&unread.rows()), ids(&fresh.rows()));
}

/// Measured on a large mailbox (`CERA_SCALE=20000 cargo test --test core scale -- --ignored --nocapture`): the first
/// read of a place, and a write elsewhere, with the rows built as models and the signatures read.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, slow at 20 000"]
async fn a_large_mailbox_is_measured() {
    let count: usize = std::env::var("CERA_SCALE").ok().and_then(|n| n.parse().ok()).unwrap_or(2_000);
    let fake = large(count).await;
    fake.expect_stops();
    fake.proton.mock_put_messages_read(vec![MessageId::from("a-1".to_owned())], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let started = Instant::now();
    let (inbox, archive, _paged, archived) = loaded(&account, count).await;
    eprintln!("MEASURE {count} messages stored in {:?}", started.elapsed());

    let started = Instant::now();
    let mut by_subject = account.open_shaped(inbox, 10, Shape { sort: Sort::Subject, ..Shape::default() }).await.expect("open");
    tokio::time::timeout(WAIT, by_subject.next_change()).await.expect("in time").expect("rows");
    eprintln!("MEASURE first read of {} rows: {:?}, cost (models, signatures) {:?}", by_subject.rows().len(), started.elapsed(), by_subject.stored_cost());

    let started = Instant::now();
    read(&account, archive, &archived.rows()[0]).await;
    let change = tokio::time::timeout(Duration::from_secs(5), by_subject.next_change()).await;
    eprintln!("MEASURE write elsewhere: a change after {:?}: {}, cost {:?}", started.elapsed(), change.is_ok(), by_subject.stored_cost());

    let one = by_subject.rows()[count / 2..].iter().find(|row| row.unread).expect("an unread row").clone();
    let n: usize = one.subject.trim_start_matches("Subject ").parse().expect("its number");
    fake.proton.mock_put_messages_read(vec![MessageId::from(format!("m-{n}"))], vec![]).await;
    let started = Instant::now();
    read(&account, inbox, &one).await;
    let acted = started.elapsed();
    let _ = tokio::time::timeout(Duration::from_secs(30), by_subject.next_change()).await;
    eprintln!(
        "MEASURE write to one row of the place: the SDK's own write {acted:?}, the list's change after {:?}, cost {:?}",
        started.elapsed(),
        by_subject.stored_cost()
    );
}
