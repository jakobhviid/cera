//! Lists kept open (`cera_core::views::live`) against a fake Proton: a place's rows, then their changes as the store
//! moves, and the merged list over two accounts.


use std::time::Duration;

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::places::Kind;
use cera_core::views::live::{MergedView, PlaceView};
use crate::common::FakeProton;
use mail_api::services::proton::common::{ConversationId, MessageId};
use mail_api::services::proton::response_data::{
    Conversation, ConversationCount, ConversationLabel, MessageCount, MessageMetadata, MessageRecipient, MessageSender,
    ViewMode,
};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{
    message_body_test_mail_settings, message_body_test_message_simple, message_body_test_params,
};
use mail_core_api::services::proton::LabelId;

const WAIT: Duration = Duration::from_secs(10);

pub(crate) fn inbox_message(id: &str, subject: &str, time: u64, unread: bool) -> MessageMetadata {
    let mut message = message_body_test_message_simple().metadata;
    message.id = MessageId::from(id.to_owned());
    message.conversation_id = ConversationId::from(format!("conversation-{id}"));
    message.subject = subject.to_owned();
    message.sender = MessageSender { address: "a@example.com".into(), name: "A".into(), ..MessageSender::default() };
    message.time = time;
    message.unread = unread;
    message.label_ids = vec![LabelId::inbox()];
    message
}

/// An account whose inbox holds `messages`, which Proton lists in that order: newest first, as it does (the SDK takes
/// a page's last message as where the next page starts).
pub(crate) async fn inbox_with(messages: Vec<MessageMetadata>) -> FakeProton {
    let total = messages.len() as u64;
    let unread = messages.iter().filter(|message| message.unread).count() as u64;
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total, unread }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake
}

pub(crate) async fn inbox_view(account: &OpenAccount) -> PlaceView {
    let places = account.places().await.expect("places");
    let inbox = places.system.iter().find(|place| place.kind == Kind::Inbox).expect("an inbox").id;
    account.open_place(inbox, 10).await.expect("the inbox open")
}

fn subjects(rows: &[MessageRow]) -> Vec<String> {
    rows.iter().map(|row| row.subject.clone()).collect()
}

/// Takes changes until the view shows `count` rows, asking for more while it has fewer, as a list not yet full does.
pub(crate) async fn settled(view: &mut PlaceView, count: usize) {
    tokio::time::timeout(WAIT, async {
        while view.rows().len() < count {
            view.next_change().await.expect("a change");
            if view.rows().len() < count {
                view.load_more().await.expect("more");
            }
        }
    })
    .await
    .expect("the rows in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_shows_its_rows_then_their_changes() {
    let fake = inbox_with(vec![
        inbox_message("m-new", "New", 1_700_000_300, true),
        inbox_message("m-old", "Old", 1_700_000_100, true),
    ])
    .await;
    let new_id = MessageId::from("m-new".to_owned());
    fake.proton.mock_put_messages_read(vec![new_id], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let mut view = inbox_view(&account).await;
    settled(&mut view, 2).await;
    assert_eq!(subjects(&view.rows()), ["New", "Old"]);

    let pending = account.act(Act::Read, &[view.rows()[0].id]).await.expect("read");
    let change = tokio::time::timeout(WAIT, view.next_change()).await.expect("in time").expect("a change");
    assert_eq!(change.changed, [0], "{change:?}");
    assert!(change.removed.is_empty() && change.inserted.is_empty(), "{change:?}");
    assert!(!view.rows()[0].unread);
    pending.done(WAIT).await.expect("Proton has it");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_merge_newest_first() {
    let jane = inbox_with(vec![
        inbox_message("j-3", "Jane new", 1_700_000_300, false),
        inbox_message("j-1", "Jane old", 1_700_000_100, false),
    ])
    .await;
    let john = inbox_with(vec![inbox_message("o-2", "John between", 1_700_000_200, false)]).await;
    let (_jane_core, jane_account) = jane.sign_in().await;
    let (_john_core, john_account) = john.sign_in().await;
    let mut merged = MergedView::new(vec![inbox_view(&jane_account).await, inbox_view(&john_account).await]);

    tokio::time::timeout(WAIT, async {
        while merged.rows().len() < 3 {
            merged.next_change().await.expect("a change");
            if merged.rows().len() < 3 {
                merged.load_more().await.expect("more");
            }
        }
    })
    .await
    .expect("the rows in time");
    let rows = merged.rows();
    let order: Vec<(usize, &str)> = rows.iter().map(|(account, row)| (*account, row.subject.as_str())).collect();
    assert_eq!(order, [(0, "Jane new"), (1, "John between"), (0, "Jane old")]);
}

/// When a page brings nothing though the SDK says there is more (here Proton's pages disagree with its count), the
/// view stops asking rather than asking Proton again and again for a list that is not full, and the SDK's own asking
/// stops at its cap (`guard::EMPTY_PAGES_ASKED`).
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_brings_nothing_stops_the_asking() {
    // Oldest last but one: the SDK's cursor lands on the newest, and the older message never comes.
    let fake = inbox_with(vec![
        inbox_message("m-old", "Old", 1_700_000_100, false),
        inbox_message("m-new", "New", 1_700_000_300, false),
    ])
    .await;
    let (_core, account) = fake.sign_in().await;
    let mut view = inbox_view(&account).await;
    let mut asks = 0;
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            view.next_change().await.expect("a change");
            if view.load_more().await.expect("more") {
                asks += 1;
            }
        }
    })
    .await;
    assert!(asks <= 1, "asked {asks} times");
    // Once the SDK's own asking is over: the first page, and the pages that brought nothing up to its cap.
    let _ = fake.settled_count().await;
    let pages = fake.requests("GET", "/mail/v4/messages").await.len();
    let cap = crate::guard::EMPTY_PAGES_ASKED;
    assert!(pages <= cap, "Proton was asked for {pages} pages, over {cap}");
}

/// A window's list, kept only from what a feed hands it: the changes applied, the rows given.
#[derive(Default)]
pub(crate) struct Window {
    /// Each row's account, ID, subject and whether unread.
    pub(crate) rows: Vec<(usize, u64, String, bool)>,
}

impl Window {
    fn apply(&mut self, taken: cera_core::views::feed::Taken) {
        let changes = &taken.changes;
        let mut removed = changes.removed.clone();
        removed.sort_unstable();
        for at in removed.into_iter().rev() {
            self.rows.remove(at);
        }
        let given: std::collections::HashMap<usize, (usize, u64, String, bool)> = taken
            .rows
            .into_iter()
            .map(|(at, feed)| (at, (feed.account, feed.row.id, feed.row.subject, feed.row.unread)))
            .collect();
        for &at in &changes.inserted {
            self.rows.insert(at, given[&at].clone());
        }
        for &at in &changes.changed {
            self.rows[at] = given[&at].clone();
        }
        assert_eq!(self.rows.len(), taken.count, "the window's list has the feed's length");
    }
}

/// A feed wakes the window once per burst of changes and hands it only what changed: a window that applies each
/// take ends with the merged list, and a read changes its row in place.
#[tokio::test(flavor = "multi_thread")]
async fn a_feed_hands_a_window_its_changes() {
    use cera_core::views::feed::Feed;
    let jane = inbox_with(vec![
        inbox_message("j-3", "Jane new", 1_700_000_300, true),
        inbox_message("j-1", "Jane old", 1_700_000_100, false),
    ])
    .await;
    let john = inbox_with(vec![inbox_message("o-2", "John between", 1_700_000_200, false)]).await;
    jane.proton.mock_put_messages_read(vec![MessageId::from("j-3".to_owned())], vec![]).await;
    let (_jane_core, jane_account) = jane.sign_in().await;
    let (_john_core, john_account) = john.sign_in().await;
    let merged = MergedView::new(vec![inbox_view(&jane_account).await, inbox_view(&john_account).await]);
    let (woken, mut wakes) = tokio::sync::mpsc::unbounded_channel();
    let feed = Feed::new(merged, move || {
        let _ = woken.send(());
    });

    let mut window = Window::default();
    tokio::time::timeout(WAIT, async {
        while window.rows.len() < 3 {
            wakes.recv().await.expect("woken");
            let taken = feed.take();
            assert!(taken.failed.is_empty(), "{:?}", taken.failed);
            window.apply(taken);
            feed.more();
        }
    })
    .await
    .expect("the rows in time");
    let shown: Vec<(usize, &str)> = window.rows.iter().map(|(account, _, subject, _)| (*account, subject.as_str())).collect();
    assert_eq!(shown, [(0, "Jane new"), (1, "John between"), (0, "Jane old")]);
    assert!(window.rows[0].3, "unread at first");

    let pending = jane_account.act(Act::Read, &[window.rows[0].1]).await.expect("read");
    let taken = tokio::time::timeout(WAIT, async {
        loop {
            wakes.recv().await.expect("woken");
            let taken = feed.take();
            if !taken.changes.is_empty() {
                return taken;
            }
        }
    })
    .await
    .expect("in time");
    assert_eq!(taken.changes.changed, [0], "{:?}", taken.changes);
    assert!(taken.changes.removed.is_empty() && taken.changes.inserted.is_empty());
    assert_eq!(taken.rows.len(), 1, "only the changed row is handed over");
    window.apply(taken);
    assert!(!window.rows[0].3, "read in place");
    pending.done(WAIT).await.expect("Proton has it");
}

/// A feed hands each row the line of its message's text, read from the store where the body is held (the SDK's prefetch
/// of a list's first page puts it there, and Proton is asked for the body once, for that): a Relaxed row's preview.
#[tokio::test(flavor = "multi_thread")]
async fn a_feed_gives_each_row_the_line_of_its_stored_body() {
    use cera_core::views::feed::Feed;
    let fake = crate::bodies::inbox_holding(&crate::bodies::message_with("<p>Hello <b>there</b>,</p><p>the plan for Monday.</p>"), |_| {}).await;
    let (_core, account) = fake.sign_in().await;
    let merged = MergedView::new(vec![inbox_view(&account).await]);
    let (woken, mut wakes) = tokio::sync::mpsc::unbounded_channel();
    let feed = Feed::new(merged, move || {
        let _ = woken.send(());
    });
    // The line comes as the body arrives: a row drawn at first without one is handed over again with it.
    tokio::time::timeout(WAIT, async {
        loop {
            let rows = feed.rows();
            if rows.len() == 1 && rows.iter().all(|row| row.preview.is_some()) {
                return;
            }
            wakes.recv().await.expect("woken");
            feed.take();
            feed.more();
        }
    })
    .await
    .expect("the line in time");
    let lines: Vec<Option<String>> = feed.rows().into_iter().map(|row| row.preview).collect();
    assert_eq!(lines, [Some("Hello there, the plan for Monday.".to_owned())]);
    let taken = feed.take();
    assert!(taken.rows.iter().all(|(_, row)| row.preview.is_some()), "the row was handed over with its line");
}

/// A feed says that a page is being asked of Proton until it comes, for a window's "Updating…" (caching step 4): on
/// at the first take, off once the rows are in, and never from anything but the view's own ask.
#[tokio::test(flavor = "multi_thread")]
async fn a_feed_says_a_page_is_asked_until_it_comes() {
    use cera_core::views::feed::Feed;
    let fake = inbox_with(vec![inbox_message("m-1", "One", 1_700_000_100, true)]).await;
    let (_core, account) = fake.sign_in().await;
    let merged = MergedView::new(vec![inbox_view(&account).await]);
    let (woken, mut wakes) = tokio::sync::mpsc::unbounded_channel();
    let feed = Feed::new(merged, move || {
        let _ = woken.send(());
    });
    let (mut asked, mut rows, mut last) = (false, 0, true);
    tokio::time::timeout(WAIT, async {
        while rows < 1 || last {
            wakes.recv().await.expect("woken");
            let taken = feed.take();
            asked |= taken.asking;
            rows = taken.count;
            last = taken.asking;
            feed.more();
        }
    })
    .await
    .expect("the rows in time");
    assert!(asked, "the first page was asked of Proton, and said so");
    assert!(!last, "and it is not asking once the rows are in");
}

/// An account in Proton's conversation mode lists conversations: a row each, with its senders by name, each once, and
/// its count and unread in the place.
#[tokio::test(flavor = "multi_thread")]
async fn conversation_mode_lists_conversations() {
    let mut settings = message_body_test_mail_settings();
    settings.view_mode = ViewMode::Conversations;
    let params = Params {
        mail_settings: Some(settings),
        conversation_count: vec![ConversationCount { label_id: LabelId::inbox(), total: 1, unread: 1 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let sender = |address: &str, name: &str| MessageSender {
        address: address.into(),
        name: name.into(),
        ..MessageSender::default()
    };
    let thread = Conversation {
        id: ConversationId::from("c-1"),
        subject: "Plans".to_owned(),
        num_messages: 3,
        num_unread: 1,
        senders: vec![sender("anna@example.com", "Anna"), sender("me@example.com", ""), sender("anna@example.com", "Anna")],
        recipients: vec![
            MessageRecipient { address: "bo@example.com".into(), name: "Bo".into(), ..MessageRecipient::default() },
            MessageRecipient { address: "cy@example.com".into(), ..MessageRecipient::default() },
        ],
        labels: vec![ConversationLabel {
            id: LabelId::inbox(),
            context_num_messages: 3,
            context_num_unread: 1,
            context_time: 1_700_000_000,
            ..ConversationLabel::test_default()
        }],
        ..Conversation::test_default()
    };
    let mut message = inbox_message("m-1", "Plans", 1_700_000_000, true);
    message.conversation_id = thread.id.clone();
    fake.proton.mock_get_conversations(vec![thread], 1..).await;
    fake.proton.mock_get_messages().respond_with(vec![message]).await;
    let (_core, account) = fake.sign_in().await;
    assert!(account.reading().await.expect("the reading settings").conversations);

    let mut view = inbox_view(&account).await;
    settled(&mut view, 1).await;
    let rows = view.rows();
    let row = &rows[0];
    assert!(row.conversation, "{row:?}");
    assert_eq!(row.subject, "Plans");
    assert_eq!(row.from, "anna@example.com");
    assert_eq!(row.from_name, "Anna, me@example.com");
    assert_eq!(row.to, "Bo, cy@example.com", "recipients by name, else by address");
    assert_eq!(row.messages, 3);
    assert!(row.unread);
    assert_eq!(row.time, 1_700_000_000);
}

/// A place sorted other than newest first is read whole from the store (once the inbox has loaded it), and sorted
/// there; a filter Proton's pages do not have hides the rest; marking a row changes the list as the store changes.
#[tokio::test(flavor = "multi_thread")]
async fn a_shaped_place_is_read_from_the_store() {
    use cera_core::views::shape::{Shape, Sort};
    let fake = inbox_with(vec![
        inbox_message("m-3", "Cherries", 300, false),
        inbox_message("m-2", "Re: apples", 200, true),
        inbox_message("m-1", "Bananas", 100, false),
    ])
    .await;
    fake.proton.mock_put_messages_read(vec![MessageId::from("m-2".to_owned())], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    // The inbox loads into the store as it does for a window.
    let mut paged = inbox_view(&account).await;
    settled(&mut paged, 3).await;
    let inbox = account.places().await.expect("places").system.iter().find(|place| place.kind == Kind::Inbox).expect("an inbox").id;

    let mut by_subject = account.open_shaped(inbox, 10, Shape { sort: Sort::Subject, ..Shape::default() }).await.expect("open");
    tokio::time::timeout(WAIT, by_subject.next_change()).await.expect("in time").expect("rows");
    assert_eq!(subjects(&by_subject.rows()), ["Re: apples", "Bananas", "Cherries"]);
    assert!(by_subject.complete());
    assert_eq!(by_subject.partial(), None, "the store holds the whole inbox");

    let mut unread_oldest = account
        .open_shaped(inbox, 10, Shape { unread: true, reversed: true, ..Shape::default() })
        .await
        .expect("open");
    tokio::time::timeout(WAIT, unread_oldest.next_change()).await.expect("in time").expect("rows");
    assert_eq!(subjects(&unread_oldest.rows()), ["Re: apples"]);

    // Read in the store: the unread list empties without Proton being asked for the list again.
    let apples = by_subject.rows()[0].clone();
    if apples.conversation {
        account.act_on_threads(Act::Read, inbox, &[apples.id]).await.expect("read");
    } else {
        account.act(Act::Read, &[apples.id]).await.expect("read");
    }
    tokio::time::timeout(WAIT, async {
        while !unread_oldest.rows().is_empty() {
            unread_oldest.next_change().await.expect("a change");
        }
    })
    .await
    .expect("the change in time");
}

/// To Me keeps the mail where one of the account's own addresses is in To or Cc, whatever its case, read from the
/// store as every filter Proton's pages lack.
#[tokio::test(flavor = "multi_thread")]
async fn to_me_keeps_mail_to_one_of_the_persons_addresses() {
    use cera_core::views::shape::Shape;
    let to = |address: &str| vec![MessageRecipient { address: address.into(), ..MessageRecipient::default() }];
    let mut mine = inbox_message("m-3", "To me", 300, false);
    mine.to_list = to("rust_test@proton.ch");
    let mut copied = inbox_message("m-2", "Copied to me", 200, false);
    copied.to_list = to("someone@example.org");
    copied.cc_list = to("Rust_Test@Proton.ch");
    let mut list = inbox_message("m-1", "A mailing list", 100, false);
    list.to_list = to("list@example.org");
    let fake = inbox_with(vec![mine, copied, list]).await;
    let (_core, account) = fake.sign_in().await;
    let mut paged = inbox_view(&account).await;
    settled(&mut paged, 3).await;
    let inbox = account.places().await.expect("places").system.iter().find(|place| place.kind == Kind::Inbox).expect("an inbox").id;

    let mut to_me = account.open_shaped(inbox, 10, Shape { to_me: true, ..Shape::default() }).await.expect("open");
    tokio::time::timeout(WAIT, to_me.next_change()).await.expect("in time").expect("rows");
    assert_eq!(subjects(&to_me.rows()), ["To me", "Copied to me"]);
}

/// As [`inbox_with`], Proton answering each page of the inbox only after `delay`.
pub(crate) async fn slow_inbox_with(messages: Vec<MessageMetadata>, delay: Duration) -> FakeProton {
    use mail_api::services::proton::responses::{GetMessagesResponse, RunningTasks};
    use wiremock::matchers::{method, path, query_param};
    let total = messages.len() as u64;
    let unread = messages.iter().filter(|message| message.unread).count() as u64;
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total, unread }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let answer = GetMessagesResponse { messages, tasks_running: RunningTasks::none(), stale: false, total };
    wiremock::Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(query_param("LabelID[0]", LabelId::inbox().to_string()))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(answer).set_delay(delay))
        .mount(fake.server())
        .await;
    fake
}

/// Two accounts' merged inbox as a window feeds it, until it shows every row they hold, `listed` (Jane's and John's):
/// each take applied, more asked while
/// it is not full. Gives the window, when it first showed a row, which accounts the list named late then, and
/// whether a row once shown ever left.
///
/// Jane is quick by this function's own terms: her first rows are waited for before the feed starts, so the first
/// paint's deadline (`FIRST_PAINT`, a real clock that starts with the feed) is not spent on her start-up, which a
/// loaded machine can stretch past it. John is waited for too unless `slow_john`, whose answer comes after the
/// deadline on purpose. The time given is from the feed's start.
pub(crate) async fn fed_until(jane: &FakeProton, john: &FakeProton, listed: (usize, usize), slow_john: bool) -> (Window, Duration, Vec<usize>, bool) {
    use cera_core::views::feed::Feed;
    let (_jane_core, jane_account) = jane.sign_in().await;
    let (_john_core, john_account) = john.sign_in().await;
    let mut jane_view = inbox_view(&jane_account).await;
    let mut john_view = inbox_view(&john_account).await;
    settled(&mut jane_view, 1).await;
    if !slow_john {
        settled(&mut john_view, 1).await;
    }
    let started = std::time::Instant::now();
    let merged = MergedView::new(vec![jane_view, john_view]);
    let (woken, mut wakes) = tokio::sync::mpsc::unbounded_channel();
    let feed = Feed::new(merged, move || {
        let _ = woken.send(());
    });
    let mut window = Window::default();
    let mut painted = None;
    let mut shown: Vec<(usize, u64)> = Vec::new();
    let mut kept = true;
    let count = listed.0 + listed.1;
    tokio::time::timeout(WAIT, async {
        while window.rows.len() < count {
            wakes.recv().await.expect("woken");
            let taken = feed.take();
            assert!(taken.failed.is_empty(), "{:?}", taken.failed);
            let late = taken.late.clone();
            window.apply(taken);
            if painted.is_none() && !window.rows.is_empty() {
                painted = Some((started.elapsed(), late));
            }
            kept &= shown.iter().all(|key| window.rows.iter().any(|row| (row.0, row.1) == *key));
            shown = window.rows.iter().map(|row| (row.0, row.1)).collect();
            feed.more();
        }
    })
    .await
    .expect("the rows in time");
    let (painted, late) = painted.expect("painted");
    // What the SDK goes on to ask after the rows are shown (the next page, in the background, and the body of each
    // message listed, one after another) is waited for while the accounts are open: they close when this returns, and
    // the requests not made by then are never made, so a count of what was asked taken after it would depend on how
    // far the SDK had come.
    for (fake, rows) in [(jane, listed.0), (john, listed.1)] {
        pages_asked(fake, 2).await;
        bodies_asked(fake, rows).await;
        // And the event loops' first polls, which the account's opening starts and which a loaded machine can make
        // after the rows are shown: each is part of what the account was asked (`asked`).
        for loop_ in ["core", "mail", "contacts"] {
            fake.waits_for(&format!("the {loop_} event loop's first poll"), |request| request.url.path().ends_with(&format!("/{loop_}/v6/events/0"))).await;
        }
    }
    (window, painted, late, kept)
}

/// What Proton was asked in all, and of it the inbox's pages, after [`fed_until`]: it waits for every request the
/// SDK goes on to make once the rows are shown (the pages, the bodies, the event loops' first polls) while the
/// accounts are open, and they close when it returns, so nothing more is made and this counts what is there, not
/// what a stretch of quiet shows (a slow Proton's answers come seconds apart, and a loaded machine's quiet is not an
/// end).
pub(crate) async fn asked(fake: &FakeProton) -> (usize, usize) {
    (fake.server().received_requests().await.expect("requests are recorded").len(), fake.requests("GET", "/mail/v4/messages").await.len())
}

/// Waits until Proton has been asked for `pages` pages of the inbox. The SDK asks for the next page in the background
/// once the last of the rows it holds is read, and under load that request can come seconds after the rows are shown.
pub(crate) async fn pages_asked(fake: &FakeProton, pages: usize) {
    let started = std::time::Instant::now();
    while fake.requests("GET", "/mail/v4/messages").await.len() < pages {
        assert!(started.elapsed() < WAIT, "the SDK never asked for {pages} pages");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits until the SDK's prefetch has asked for `count` bodies: it takes each message listed in turn through its action
/// queue, and under load two of its requests can be seconds apart, which [`asked`]'s two quiet seconds took for the end.
pub(crate) async fn bodies_asked(fake: &FakeProton, count: usize) {
    let started = std::time::Instant::now();
    while fake.server().received_requests().await.expect("requests are recorded").iter().filter(|request| crate::files::body_fetched(request)).count() < count {
        assert!(started.elapsed() < WAIT, "the SDK never prefetched {count} bodies");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The first paint's deadline (review-mail-robustness.md, P2): with one account slow, the merged inbox shows the
/// other's rows once `FIRST_PAINT` has passed and names the slow one late; its rows come in where they belong when
/// they come, its second page asked because its first stops above the rows shown; no row shown leaves; and Proton is
/// asked exactly what it is asked with both accounts quick.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_account_holds_the_first_paint_back_no_longer_than_its_deadline() {
    use cera_core::views::live::FIRST_PAINT;
    let jane_messages = || vec![inbox_message("j-3", "Jane new", 1_700_000_300, false), inbox_message("j-1", "Jane old", 1_700_000_100, false)];
    let john_messages =
        || (0..15).map(|n| inbox_message(&format!("o-{n}"), &format!("John {n}"), 1_700_000_290 - 10 * n, false)).collect::<Vec<_>>();
    let quick = (inbox_with(jane_messages()).await, inbox_with(john_messages()).await);
    let (window, quick_paint, quick_late, _) = fed_until(&quick.0, &quick.1, (2, 15), false).await;
    let quick_asked = (asked(&quick.0).await, asked(&quick.1).await);
    let full: Vec<(usize, String)> = window.rows.iter().map(|row| (row.0, row.2.clone())).collect();
    assert!(quick_late.is_empty() && quick_paint < FIRST_PAINT, "both quick: painted at {quick_paint:?}, late {quick_late:?}");

    let slow = (inbox_with(jane_messages()).await, slow_inbox_with(john_messages(), Duration::from_secs(4)).await);
    let (window, painted, late, kept) = fed_until(&slow.0, &slow.1, (2, 15), true).await;
    let slow_asked = (asked(&slow.0).await, asked(&slow.1).await);
    assert!(painted >= FIRST_PAINT && painted < FIRST_PAINT + Duration::from_secs(1), "painted at {painted:?}");
    assert_eq!(late, [1], "John's mail is still loading at the first paint");
    assert!(kept, "a row shown left the list");
    let merged: Vec<(usize, String)> = window.rows.iter().map(|row| (row.0, row.2.clone())).collect();
    assert_eq!(merged, full, "the late rows came in where they belong");
    assert_eq!(slow_asked, quick_asked, "the deadline changed what Proton was asked");
    assert!(slow.1.requests("GET", "/mail/v4/messages").await.len() >= 2, "John's second page was asked");
}
