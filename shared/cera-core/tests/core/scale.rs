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
    // The list changes at once, and Proton is told from the queue: the fake expects that request, and checks it when it
    // is dropped, which a loaded machine can reach first.
    fake.waits_for("the read put to Proton", |request| request.method.as_str() == "PUT" && request.url.path().ends_with("/mail/v4/messages/read")).await;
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

/// A large address book (review-contacts-robustness.md, P1 and R8): `count` contacts synced from the fake, the
/// SDK's unpaged mocks met, and the list read once from the store.
async fn address_book(count: usize) -> (FakeProton, cera_core::core::Core, OpenAccount) {
    let fake = crate::contacts::contacts_in_pages(count, count + count / 5).await;
    let (core, account) = fake.sign_in().await;
    // The SDK's default, unpaged mocks expect one request each.
    account.reaches("/contacts/v4/contacts", &[("Page", "0"), ("PageSize", "1")]).await.expect("the contacts probe");
    account.reaches("/contacts/v4/contacts/emails", &[("Page", "0"), ("PageSize", "1")]).await.expect("the addresses probe");
    (fake, core, account)
}

/// What is typed into the Contacts window's search, a letter at a time.
const TYPED: [&str; 8] = ["", "s", "sø", "sør", "søre", "søren", "søren b", "søren be"];

/// Twenty thousand contacts: the window's read of the list is one query of the store, and each keystroke of its
/// search filters what was folded and sorted once. No request to Proton is made by any of it.
///
/// None of it is held to a time, which a loaded machine changes by any amount: each is held to the work it promises,
/// counted by the code that does it.
/// - **The book** counts what it did ([`Book::done`]): each name and address folded once when it is made, each order
///   sorted once (the comparisons at most `n` times the bits of `n`, so a sort that went quadratic fails), a
///   keystroke folding only the words typed and testing each entry once, sorting nothing.
/// - **The read** is held to the SDK's own list, the three queries a contact it replaced, read one after the other on
///   the same clock: a read of one query is several times faster, and load slows both alike. What the test measures
///   is that ratio, never a number of milliseconds.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_thousand_contacts_read_and_search_within_their_bounds() {
    use cera_core::contacts::{Book, Done, Order, Source, merge};
    let (fake, _core, account) = address_book(20_000).await;
    let asked = fake.settled_count().await;
    let started = Instant::now();
    let rows = account.contacts().await.expect("the contacts");
    let read = started.elapsed();
    assert_eq!(rows.len(), 20_000);
    let started = Instant::now();
    let listed = account.contacts_as_the_sdk_lists_them().await.expect("the SDK's list");
    let sdk_read = started.elapsed();
    assert_eq!(listed.len(), rows.len(), "the same contacts");
    eprintln!("MEASURE 20000 contacts: read {read:?}, the SDK's list {sdk_read:?}");
    assert!(read * 3 < sdk_read, "one query took {read:?}, the SDK's list of three a contact {sdk_read:?}");

    let book = Book::new(merge(&[Source { user_id: "a".into(), label: "a".into(), rows, follows: None }]));
    let entries = book.len();
    let texts: usize = book.iter().map(|entry| 1 + entry.emails.len()).sum();
    assert_eq!(entries, 20_000);
    assert_eq!(book.done(), Done { folded: texts, sorts: 0, compared: 0, tested: 0 }, "made: each name and address folded once");
    // The first keystroke in an order sorts it; the rest only filter.
    let all = book.sections(Order::FirstName, "", |_| true);
    assert_eq!(all.iter().map(|section| section.entries.len()).sum::<usize>(), 20_000);
    let sorted = book.done();
    assert_eq!((sorted.folded, sorted.sorts, sorted.tested), (texts, 1, entries), "sorted once, every entry looked at once");
    let most = entries * (usize::BITS - entries.leading_zeros()) as usize;
    assert!(sorted.compared > 0 && sorted.compared <= most, "the sort compared {} pairs, over n log n ({most})", sorted.compared);
    let mut found = 0;
    for query in &TYPED[1..] {
        found = book.sections(Order::FirstName, query, |_| true).iter().map(|section| section.entries.len()).sum::<usize>();
    }
    let typed: usize = TYPED[1..].iter().map(|query| query.split_whitespace().count()).sum();
    let filtered = book.done();
    assert_eq!(
        filtered,
        Done { folded: texts + typed, sorts: 1, compared: sorted.compared, tested: entries * (1 + TYPED.len() - 1) },
        "a keystroke folds the words typed and looks at each entry once, and sorts nothing"
    );
    assert!(found > 0, "Søren Berg is found");
    assert_eq!(fake.settled_count().await, asked, "reading and searching asked Proton");
}

/// Measured on a large address book (`CERA_SCALE=20000 cargo test --test core scale -- --ignored --nocapture`,
/// review-contacts-robustness.md, P1 and R8): the window's read of the list from the store, the SDK's own list for
/// comparison, and the search as a word is typed, a letter at a time.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, slow at 20 000"]
async fn a_large_address_book_is_measured() {
    use cera_core::contacts::{Book, Order, Source, merge};
    let count: usize = std::env::var("CERA_SCALE").ok().and_then(|n| n.parse().ok()).unwrap_or(5_000);
    let started = Instant::now();
    let (_fake, _core, account) = address_book(count).await;
    eprintln!("MEASURE {count} contacts synced in {:?}", started.elapsed());
    for _ in 0..3 {
        let started = Instant::now();
        let rows = account.contacts().await.expect("the contacts");
        eprintln!("MEASURE read of {} contacts: {:?}", rows.len(), started.elapsed());
        let started = Instant::now();
        let rows = account.contacts_as_the_sdk_lists_them().await.expect("the contacts");
        eprintln!("MEASURE the SDK's list of {} contacts: {:?}", rows.len(), started.elapsed());
    }
    let rows = account.contacts().await.expect("the contacts");
    let started = Instant::now();
    let book = Book::new(merge(&[Source { user_id: "a".into(), label: "a".into(), rows, follows: None }]));
    eprintln!("MEASURE book made: {:?}", started.elapsed());
    let started = Instant::now();
    book.sections(Order::FirstName, "", |_| true);
    eprintln!("MEASURE sorted: {:?}", started.elapsed());
    let started = Instant::now();
    let mut shown = 0;
    for query in TYPED {
        shown = book.sections(Order::FirstName, query, |_| true).iter().map(|section| section.entries.len()).sum::<usize>();
    }
    eprintln!("MEASURE sections per keystroke: {:?} (the last found {shown})", started.elapsed() / TYPED.len() as u32);
}

/// Content search's index at 10,000 messages (docs/design/caching.md, step 5), measured rather than held: run by hand
/// (`cargo test -p cera-core --test core -- --ignored the_content_index_at_ten_thousand`), it prints the requests,
/// the time the fill took with no pace, the index's size and a search's time. At the pace (two seconds between
/// requests) the requests alone take about 670 × 2 s, some 22 minutes. The requests are held to Proton's web app's
/// count for 10,000 messages: 167 pages of sixty and an empty one, and 500 batches of twenty bodies, 668.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, minutes long"]
async fn the_content_index_at_ten_thousand_messages() {
    use crate::content_search::{Mailbox, until_done};
    let made = Instant::now();
    let mailbox = Mailbox::of(10_000);
    eprintln!("10,000 bodies encrypted in {:?}", made.elapsed());
    let fake = FakeProton::new().await;
    mailbox.serve(&fake).await;
    let (core, account) = fake.sign_in().await;
    core.content_pace().set_gap(Duration::ZERO);
    let before = fake.settled_count().await;
    let started = Instant::now();
    account.set_content_search(true).await.expect("on");
    let state = until_done(&account, Duration::from_secs(3600)).await;
    let filled = started.elapsed();
    let asked = fake.settled_count().await - before;
    let searched = Instant::now();
    let found = account.content_matches("zebra4321", 10).await.expect("matches");
    let search = searched.elapsed();
    let shared = Instant::now();
    let many = account.content_matches("quarterly", 50).await.expect("matches");
    let shared = shared.elapsed();
    eprintln!(
        "content index at 10,000: {} indexed, {asked} requests ({} pages, {} batches), filled in {filled:?} with no pace, \
         index {} ({} bytes), a rare word found in {search:?}, a word every message says in {shared:?} ({} shown)",
        state.indexed,
        mailbox.pages.load(std::sync::atomic::Ordering::SeqCst),
        mailbox.batches.load(std::sync::atomic::Ordering::SeqCst),
        cera_core::content_search::size_words(state.size),
        state.size,
        many.len(),
    );
    // What else the account asked while the fill ran (its event loop's polls, over minutes): not the fill's.
    let mut others: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for request in &fake.server().received_requests().await.expect("recorded")[before..] {
        let path = request.url.path();
        if !path.ends_with("/mail/v4/messages") && !path.ends_with("/mail/v4/messages/batch") {
            *others.entry(format!("{} {path}", request.method)).or_default() += 1;
        }
    }
    eprintln!("content index at 10,000: besides the fill, {others:?}");
    let fill = mailbox.pages.load(std::sync::atomic::Ordering::SeqCst) + mailbox.batches.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(state.indexed, 10_000);
    assert_eq!(found.first().map(|found| found.row.subject.as_str()), Some("Subject 04321"));
    assert!(fill <= 668, "{fill} requests to fill the index of 10,000 messages, over the web app's 668");
}
