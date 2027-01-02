//! Requests to Proton, counted as properties (ARCHITECTURE.md, "The request guard", "Counting requests"; PRINCIPLES.md,
//! 13). Every count here is taken when the core says its work is done (`FakeProton::settled_exactly`), never after a quiet
//! moment, and the event loops poll at the test's clock alone (`Core::tick`), so each count is exact at any load.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use mail_api::services::proton::response_data::{Conversation, Message as ApiMessage};
use mail_api::services::proton::responses::{
    GetConversationResponse, GetConversationsResponse, GetMessageResponse, GetMessagesResponse, RunningTasks,
};
use mail_core_common::test_utils::users::DEFAULT_USER_SETTINGS;


use crate::common::FakeProton;
use crate::guard::{api_conversation, message_in};

/// The requests a first start makes, from the sign-in to the account's first polls: the session and its fork, the
/// user, their settings and keys, the mail settings, the labels, both counters, each product's latest event, the
/// contacts and the incoming defaults, and one poll of each of the three event loops.
const FIRST_START: usize = 26;

/// How many times `requests` holds a request whose path ends in `tail`.
fn asked(requests: &[String], tail: &str) -> usize {
    requests.iter().filter(|request| request.split('?').next().is_some_and(|at| at.ends_with(tail))).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_start_asks_each_thing_once() {
    let fake = FakeProton::new().await;
    let (_core, _account) = fake.sign_in_counted().await;
    let requests = fake.requests_after(0).await;
    assert_eq!(requests.len(), FIRST_START, "{requests:#?}");
    // The sign-in reads the user and their settings before the account opens, and the account reads them once more.
    for (tail, times) in [("/core/v4/users", 2), ("/core/v4/settings", 2), ("/mail/v4/messages/count", 1), ("/mail/v4/conversations/count", 1)] {
        assert_eq!(asked(&requests, tail), times, "{tail}: {requests:#?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_idle_core_asks_only_the_polls() {
    let fake = FakeProton::new().await;
    let (core, _account) = fake.sign_in_counted().await;
    for _ in 0..5 {
        let before = fake.settled_exactly().await;
        assert_eq!(core.tick(), 1, "one account's event loop ticked");
        fake.settled_exactly().await;
        let polls = fake.requests_after(before).await;
        assert_eq!(polls.len(), 3, "{polls:#?}");
        assert!(polls.iter().all(|poll| poll.starts_with("GET /api/") && poll.contains("/v6/events/")), "{polls:#?}");
    }
}

/// Mail pages a day away leaves: each a new message in a new conversation, as a day's mail comes in.
const DAY_MAIL_PAGES: usize = 15;
/// Core pages a day away leaves: each a change to the user's settings.
const DAY_SETTINGS_PAGES: usize = 5;

/// The requests a start after [`a_day_away`] makes: the app's own four (the feature flags twice, the session before
/// sign-in and its ping), the polls (sixteen mail pages, six core, one contacts), each new message and its conversation
/// by ID, the store's fetch ahead of each as the newest unread mail (its conversation and its body), and at the polls'
/// end both label counters and the user's settings once. Before they were asked at the end, each page asked them
/// again: 122 requests, each counter fifteen times and the settings five.
const DAY_START: usize = 4 + (DAY_MAIL_PAGES + 1) + (DAY_SETTINGS_PAGES + 1) + 1 + 2 * DAY_MAIL_PAGES + 2 * DAY_MAIL_PAGES + 3;

/// Proton holding a day's events after the first start's last event (`0`): mail and core events in pages, each answered
/// with what it names, until the last page's ID answers quietly.
async fn a_day_away(fake: &FakeProton) {
    let server = fake.server();
    for page in 0..DAY_MAIL_PAGES {
        let id = format!("day-{page:02}");
        let event = json!({
            "Code": 1000, "EventID": (page + 1).to_string(), "More": false, "Refresh": false,
            "Messages": [{ "ID": id, "Action": 1 }],
            "Conversations": [{ "ID": format!("conversation-{id}"), "Action": 1 }],
        });
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v6/events/{page}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(event))
            .with_priority(1)
            .mount(server)
            .await;
    }
    for page in 0..DAY_SETTINGS_PAGES {
        let event = json!({
            "Code": 1000, "EventID": (page + 1).to_string(), "More": false, "Refresh": false,
            "UserSettings": [{ "ID": "settings", "Action": 2 }],
        });
        Mock::given(method("GET"))
            .and(path(format!("/api/core/v6/events/{page}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(event))
            .with_priority(1)
            .mount(server)
            .await;
    }
    for (product, last) in [("mail", DAY_MAIL_PAGES), ("core", DAY_SETTINGS_PAGES)] {
        Mock::given(method("GET"))
            .and(path(format!("/api/{product}/v6/events/{last}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(crate::common::quiet_event(&last.to_string())))
            .with_priority(1)
            .mount(server)
            .await;
    }
    // The day's mail: each message by ID (what an event names), its conversation by ID, and each in full (what the
    // store fetches ahead for the newest unread mail).
    let body = crate::bodies::message_with("<p>A day's mail.</p>");
    let day: Vec<(Conversation, ApiMessage)> = (0..DAY_MAIL_PAGES)
        .map(|page| {
            let time = 1_800_000_000 + page as u64 * 60;
            let conversation = api_conversation(&format!("conversation-day-{page:02}"), 1, time);
            let message = message_in(&body, &format!("day-{page:02}"), &conversation, time, true);
            (conversation, message)
        })
        .collect();
    let ids = |request: &wiremock::Request| -> Vec<String> {
        request.url.query_pairs().filter(|(name, _)| name.starts_with("ID[")).map(|(_, id)| id.into_owned()).collect()
    };
    let by_id = std::sync::Arc::new(day.clone());
    let named = std::sync::Arc::clone(&by_id);
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(move |request: &wiremock::Request| request.url.query_pairs().any(|(name, _)| name.starts_with("ID[")))
        .respond_with(move |request: &wiremock::Request| {
            let wanted = ids(request);
            let messages: Vec<_> = named
                .iter()
                .filter(|(_, message)| wanted.contains(&message.metadata.id.to_string()))
                .map(|(_, message)| message.metadata.clone())
                .collect();
            ResponseTemplate::new(200).set_body_json(GetMessagesResponse {
                total: messages.len() as u64,
                messages,
                tasks_running: RunningTasks::none(),
                stale: false,
            })
        })
        .with_priority(1)
        .mount(server)
        .await;
    let named = std::sync::Arc::clone(&by_id);
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/conversations"))
        .and(move |request: &wiremock::Request| request.url.query_pairs().any(|(name, _)| name.starts_with("ID[")))
        .respond_with(move |request: &wiremock::Request| {
            let wanted = ids(request);
            let conversations: Vec<_> = named
                .iter()
                .filter(|(conversation, _)| wanted.contains(&conversation.id.to_string()))
                .map(|(conversation, _)| conversation.clone())
                .collect();
            ResponseTemplate::new(200).set_body_json(GetConversationsResponse {
                total: conversations.len() as u64,
                conversations,
                tasks_running: RunningTasks::none(),
                stale: false,
            })
        })
        .with_priority(1)
        .mount(server)
        .await;
    for (conversation, message) in day {
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v4/messages/{}", message.metadata.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(GetMessageResponse { message: message.clone() }))
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v4/conversations/{}", conversation.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(GetConversationResponse {
                conversation,
                messages: vec![message.metadata],
            }))
            .mount(server)
            .await;
    }
    for (at, body) in [
        ("/api/mail/v4/messages/count", json!({ "Code": 1000, "Counts": [] })),
        ("/api/mail/v4/conversations/count", json!({ "Code": 1000, "Counts": [] })),
        ("/api/core/v4/settings", json!({ "Code": 1000, "UserSettings": DEFAULT_USER_SETTINGS() })),
    ] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .with_priority(2)
            .mount(server)
            .await;
    }
}

/// A start after a day away catches up in one poll per product, however many pages the day left, and asks what the
/// pages superseded once at the poll's end: both label counters and the user's settings (ARCHITECTURE.md, "Using the
/// SDK"; found on the Mac test VM, 2026-12-31, where a day's catch-up asked each counter fifteen times in nine seconds).
#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_day_away_asks_what_the_pages_supersede_once() {
    let fake = FakeProton::new().await;
    let (core, _account) = fake.sign_in_counted().await;
    let before = fake.count().await;
    a_day_away(&fake).await;
    let (core, account) = fake.restart_counted(core).await;
    let start = fake.requests_after(before).await;
    assert_eq!(start.len(), DAY_START, "{start:#?}");
    for (tail, times) in [
        ("/mail/v4/messages/count", 1),
        ("/mail/v4/conversations/count", 1),
        ("/core/v4/settings", 1),
        ("/mail/v4/messages", DAY_MAIL_PAGES),
        ("/mail/v4/conversations", DAY_MAIL_PAGES),
        ("/mail/v6/events/0", 1),
        ("/core/v6/events/0", 1),
    ] {
        assert_eq!(asked(&start, tail), times, "{tail}: {start:#?}");
    }

    // A body fetched once: the content index's fill, started after it, walks All Mail's page of the day's mail and asks
    // no body of it, the SDK's prefetch having stored each: the fill queues a stored body for the index to read from
    // the store (Cera's patch 0037; ARCHITECTURE.md, "Search Message Content").
    let all_mail = day_in_all_mail(&fake).await;
    core.content_pace().set_gap(std::time::Duration::ZERO);
    let before = fake.settled_exactly().await;
    account.start_content_search().await.expect("started");
    crate::content_search::until_done(&account, WAIT).await;
    let filled = fake.settled_exactly().await;
    let fill = fake.requests_after(before).await;
    assert_eq!(filled - before, DAY_FILL, "{fill:#?}");
    assert_eq!(asked(&fill, "/mail/v4/messages"), DAY_FILL, "All Mail's pages alone: {fill:#?}");
    assert_eq!(all_mail.batches.load(std::sync::atomic::Ordering::SeqCst), 0, "no body asked again: {fill:#?}");
}

/// What the content index's fill asks after a start after a day away: All Mail's page of the day's fifteen messages,
/// shorter than the sixty it asks for, which ends the walk. No body: each is in the store (Cera's patch 0037).
const DAY_FILL: usize = 1;

/// All Mail on the fake after [`a_day_away`]: the day's mail, newest first, paged by anchor as Proton's is, and the
/// batch of bodies the fill would ask for, counted and answered with none.
async fn day_in_all_mail(fake: &FakeProton) -> std::sync::Arc<DayAllMail> {
    use mail_common::datatypes::SystemLabelId as _;
    use mail_core_api::services::proton::LabelId;
    let body = crate::bodies::message_with("<p>A day's mail.</p>");
    let mut messages: Vec<_> = (0..DAY_MAIL_PAGES)
        .map(|page| {
            let time = 1_800_000_000 + page as u64 * 60;
            let conversation = api_conversation(&format!("conversation-day-{page:02}"), 1, time);
            let mut metadata = message_in(&body, &format!("day-{page:02}"), &conversation, time, true).metadata;
            metadata.label_ids = vec![LabelId::inbox(), LabelId::all_mail(), LabelId::almost_all_mail()];
            metadata
        })
        .collect();
    messages.reverse();
    let all_mail = std::sync::Arc::new(DayAllMail { messages, batches: std::sync::atomic::AtomicUsize::new(0) });
    let paging = std::sync::Arc::clone(&all_mail);
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(|request: &wiremock::Request| {
            request.url.query_pairs().any(|(name, value)| name == "LabelID[0]" && value == LabelId::all_mail().to_string())
        })
        .respond_with(move |request: &wiremock::Request| {
            let query = |name: &str| request.url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
            let size = query("PageSize").and_then(|size| size.parse::<usize>().ok()).unwrap_or(50);
            let from = query("AnchorID")
                .and_then(|anchor| paging.messages.iter().position(|message| message.id.as_str() == anchor))
                .unwrap_or(0);
            let page: Vec<_> = paging.messages.iter().skip(from).take(size).cloned().collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Messages": page, "Total": paging.messages.len(), "Stale": 0 }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let batching = std::sync::Arc::clone(&all_mail);
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/messages/batch"))
        .respond_with(move |_: &wiremock::Request| {
            batching.batches.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Messages": [] }))
        })
        .mount(fake.server())
        .await;
    all_mail
}

/// The day's mail in All Mail, and how many batches of bodies were asked of it.
struct DayAllMail {
    messages: Vec<mail_api::services::proton::response_data::MessageMetadata>,
    batches: std::sync::atomic::AtomicUsize,
}

/// Each flow a window or the core offers, made once and then again with nothing changed: the first time asks Proton
/// exactly what it names (what the store lacks, each once), and the second time nothing, or exactly the requests its
/// exception names, each the person's own use as Proton's apps make it. A flow a window gains joins the test of its
/// window here, with both counts.
struct Again<'a> {
    fake: &'a FakeProton,
    wrong: Vec<String>,
}

impl<'a> Again<'a> {
    fn new(fake: &'a FakeProton) -> Self {
        Self { fake, wrong: Vec::new() }
    }

    /// Makes `flow` twice, and notes it if the first asked other than `first` or the second other than `again`: what
    /// the flow opened (a window, a list) is kept open each time until the count settles, and closed after.
    async fn flow<T, F: std::future::Future<Output = T>>(
        &mut self,
        name: &str,
        first: usize,
        again: usize,
        flow: impl Fn() -> F,
    ) {
        let before = self.fake.settled_exactly().await;
        // Closed only once settled: a request cancelled on its way can still reach Proton after the core has heard it
        // end, so a count is exact only where nothing is cancelled.
        let open = flow().await;
        self.fake.settled_exactly().await;
        drop(open);
        let after = self.fake.settled_exactly().await;
        if after - before != first {
            self.wrong.push(format!("{name}: {} the first time, not {first}: {:#?}", after - before, self.fake.requests_after(before).await));
        }
        let open = flow().await;
        let asked = self.fake.settled_exactly().await - after;
        drop(open);
        if asked != again {
            self.wrong.push(format!("{name}: {asked} again, not {again}: {:#?}", self.fake.requests_after(after).await));
        }
    }

    fn checked(self) {
        assert!(self.wrong.is_empty(), "{}", self.wrong.join("\n"));
    }
}

/// A list reopened asks again what is around where it stands, as Proton's apps do with the same SDK (its mail
/// scroller): the page after its top and the page before it (mail newer than its top), and then the place's count.
const LIST_REOPENED: usize = 3;

/// A list of conversations reopened asks the page after its top and the page before it, and no count (the SDK's
/// scroller shows none for conversations). The page after starts at its top, which Proton gives again, and asks the
/// messages of the rest alone (patch 0036): here none, so nothing more.
const THREADS_REOPENED: usize = 2;

/// Both counters answered however often they are asked: the SDK's own mocks of them expect one request, and a list
/// reopened asks its place's count again.
async fn counted_again(fake: &FakeProton) {
    for at in ["/api/mail/v4/messages/count", "/api/mail/v4/conversations/count"] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Counts": [] })))
            .with_priority(1)
            .mount(fake.server())
            .await;
    }
}

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The Mail window over one message with files: the account opened, the inbox listed, the message opened in each
/// background, its files, headers and original, and each file opened, previewed, saved and dragged out.
#[tokio::test(flavor = "multi_thread")]
async fn mail_again_asks_nothing() {
    use cera_core::bodies::{Background, Showing};
    use cera_core::preferences::MessageBackgrounds;
    let fake = crate::files::inbox_with_files(Some(1_900_000_000)).await;
    let (core, account) = fake.sign_in_counted().await;
    counted_again(&fake).await;
    let folder = tempfile::tempdir().expect("a folder");
    let mut again = Again::new(&fake);
    again
        // Open already: its first opening is the first start's.
        .flow("the account opened", 0, 0, || async {
            core.open_account(&fake.user_id, false).await.expect("opened");
        })
        .await;
    again
        // Its first page and the page after it, and its message's body, prefetched (the SDK's prefetch).
        .flow("the inbox listed", 2 + 1, LIST_REOPENED, || async {
            let mut view = crate::views::inbox_view(&account).await;
            crate::views::settled(&mut view, 1).await;
            view
        })
        .await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    again
        // The body is in the store already: the list's prefetch fetched it.
        .flow("the message opened in each background", 0, 0, || async {
            for standard in MessageBackgrounds::ALL {
                for background in Background::ALL {
                    account.open(id, Showing { background, standard, ..Showing::default() }).await.expect("opened");
                }
            }
        })
        .await;
    again
        .flow("the message's files, headers and original", 0, 0, || async {
            account.message_files(id).await.expect("the files");
            account.message_headers(id).await.expect("headers");
            account.message_original(id).await.expect("the original");
            account.message_expires(id).await.expect("the expiry");
        })
        .await;
    let files = account.message_files(id).await.expect("the files");
    again
        // The file fetched once, and kept encrypted for the rest.
        .flow("a file opened, previewed, saved and dragged out", 1, 0, || async {
            account.message_file(files[0].id).await.expect("opened");
            account.message_file_data(files[0].id).await.expect("previewed");
            account.save_message_file(files[0].id, &folder.path().join("saved.pdf")).await.expect("saved");
            account.stage_message_file(files[0].id, "report.pdf", &folder.path().join("drag")).await.expect("staged");
        })
        .await;
    again.checked();
}

/// An attachment previewed in the app (`cera_core::files::PreviewKind`, GNOME's dialog): the preview reads the file
/// through `message_file_data`, the bytes Open, Save and a drag out read. The first look asks Proton for the file's
/// bytes, once, and nothing else (not the message, not its other files); the second look, and Open after a preview, read
/// the store and ask nothing. A file of a kind that has no preview is never fetched for one, and one over the preview's
/// size is not fetched either (the window decides by `PreviewKind` and `PREVIEW_BYTES`; here the counts of what it asks).
#[tokio::test(flavor = "multi_thread")]
async fn an_attachment_previewed_asks_once_and_again_nothing() {
    use cera_core::bodies::Showing;
    use cera_core::files::PreviewKind;
    let fake = crate::files::inbox_with_files(None).await;
    let (_core, account) = fake.sign_in_counted().await;
    counted_again(&fake).await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    // The list's prefetch of the body comes first, as when a person opens a message they have seen listed.
    fake.settled_exactly().await;
    account.open(id, Showing::default()).await.expect("opened");
    let files = account.message_files(id).await.expect("the files");
    let kinds: Vec<PreviewKind> = files.iter().map(|file| PreviewKind::of(&file.mime, &file.name)).collect();
    assert_eq!(kinds.iter().filter(|kind| **kind == PreviewKind::Pdf).count(), 2, "the two reports preview as PDFs: {kinds:?}");
    assert!(kinds.contains(&PreviewKind::Picture), "the photo previews as a picture: {kinds:?}");
    assert!(files.len() >= 3, "{files:?}");
    let mut again = Again::new(&fake);
    again
        // A preview opened: the file's bytes, once; opened again: the store's.
        .flow("an attachment previewed", 1, 0, || async {
            let data = account.message_file_data(files[1].id).await.expect("previewed");
            assert!(!data.is_empty());
        })
        .await;
    again
        // Open after its preview, and a drag out: the same bytes, kept.
        .flow("the same attachment opened after its preview", 0, 0, || async {
            account.message_file(files[1].id).await.expect("opened");
        })
        .await;
    again.checked();
    // What the one request is: the attachment's bytes, by its id, and nothing else.
    let before = fake.settled_exactly().await;
    account.message_file_data(files[2].id).await.expect("another file previewed");
    fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), 1, "{asked:#?}");
    assert!(asked[0].starts_with("GET /api/mail/v4/attachments/file-"), "the attachment's bytes: {asked:#?}");
}

/// A body's inline pictures shown, and a conversation listed, opened and each of its messages read.
#[tokio::test(flavor = "multi_thread")]
async fn pictures_and_conversations_again_ask_nothing() {
    use cera_core::bodies::Showing;
    let fake = crate::guard::inbox_with_inline_pictures().await;
    let (_core, account) = fake.sign_in_counted().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let mut again = Again::new(&fake);
    again
        // Each of the body's three pictures fetched once.
        .flow("a body's inline pictures shown", 3, 0, || async {
            account.open(id, Showing::default()).await.expect("opened");
            crate::guard::pictures_shown(&account, id).await;
        })
        .await;
    again.checked();

    let conversation = api_conversation("c-1", 3, 1_700_000_300);
    let messages: Vec<ApiMessage> = (0..3)
        .map(|n| {
            let body = crate::bodies::message_with(&format!("<p>Message {n}.</p>"));
            message_in(&body, &format!("m-{n}"), &conversation, 1_700_000_300 - n * 60, false)
        })
        .collect();
    let mut settings = mail_common::test_utils::message_body::message_body_test_mail_settings();
    settings.view_mode = mail_api::services::proton::response_data::ViewMode::Conversations;
    let params = mail_common::test_utils::init::Params {
        mail_settings: Some(settings),
        conversation_count: vec![mail_api::services::proton::response_data::ConversationCount {
            label_id: {
                use mail_common::datatypes::SystemLabelId as _;
                mail_core_api::services::proton::LabelId::inbox()
            },
            total: 1,
            unread: 0,
        }],
        ..mail_common::test_utils::message_body::message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    crate::guard::mount_conversation(&fake, &conversation, &messages).await;
    // Nothing newer than the list's top, as Proton answers a list asked from its top upwards.
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/conversations"))
        .and(|request: &wiremock::Request| request.url.query_pairs().any(|(name, value)| name == "Desc" && value == "0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetConversationsResponse {
            conversations: Vec::new(),
            tasks_running: RunningTasks::none(),
            stale: false,
            total: 1,
        }))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in_counted().await;
    counted_again(&fake).await;
    let mut again = Again::new(&fake);
    again
        // The first page and its conversations' messages in one request; then the page after it, which starts at (and
        // holds again) its last conversation, whose messages the list has: nothing more asked (patch 0036, where the
        // SDK asked them again).
        .flow("the threads listed", 3, THREADS_REOPENED, || async {
            let mut view = crate::views::inbox_view(&account).await;
            crate::views::settled(&mut view, 1).await;
            view
        })
        .await;
    let thread = account.threads(10, WAIT).await.expect("the threads")[0].id;
    again
        // The conversation, and each of its three messages' bodies once.
        .flow("a conversation opened and read", 1 + 3, 0, || async {
            for message in account.thread(thread).await.expect("the conversation") {
                account.open(message.id, Showing::default()).await.expect("opened");
            }
        })
        .await;
    again.checked();
}

/// A search's list reopened asks its page again, and the page after a full one, as Proton's web app asks (WebClients
/// `elementQuery.ts`: `PAGE_FETCH_COUNT = 2`, `More: elements.length >= pageSize`): a search is never kept.
const SEARCH_RELISTED: usize = 2;

/// A search's list of ten results, opened again.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_again_asks_its_page_again() {
    let messages: Vec<ApiMessage> = (0..10)
        .map(|n| {
            let conversation = api_conversation(&format!("c-{n}"), 1, 1_700_000_000 - n * 60);
            let body = crate::bodies::message_with(&format!("<p>Result {n}.</p>"));
            message_in(&body, &format!("m-{n}"), &conversation, 1_700_000_000 - n * 60, false)
        })
        .collect();
    let fake = FakeProton::new().await;
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/messages"))
        .and(|request: &wiremock::Request| request.url.query_pairs().any(|(name, _)| name == "Keyword"))
        .respond_with(ResponseTemplate::new(200).set_body_json(GetMessagesResponse {
            total: messages.len() as u64,
            messages: messages.iter().map(|message| message.metadata.clone()).collect(),
            tasks_running: RunningTasks::none(),
            stale: false,
        }))
        .mount(fake.server())
        .await;
    for message in &messages {
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/v4/messages/{}", message.metadata.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(GetMessageResponse { message: message.clone() }))
            .mount(fake.server())
            .await;
    }
    let (_core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        .flow("a search listed", SEARCH_RELISTED, SEARCH_RELISTED, || async {
            let query = cera_core::finding::Query::new("budget");
            let mut view = account.open_search(&query, None, 10, &jiff::Zoned::now()).await.expect("the search");
            tokio::time::timeout(WAIT, async {
                while view.rows().len() < 10 {
                    view.next_change().await.expect("a change");
                }
            })
            .await
            .expect("the rows in time");
            view
        })
        .await;
    again.checked();
}

/// The Mac's Settings window and the Mail Rules forms it opens, over the apps' library on a real socket: Settings is
/// read from the store but for Proton's calendar user settings, once, and Default Calendar chooses among the
/// calendars the store has (nothing asked); Blocked Senders and Signatures read what the account holds, and the
/// filter builder asks Proton for the filters once, which Filters then keeps.
#[tokio::test(flavor = "multi_thread")]
async fn the_mac_settings_and_the_mail_rules_forms_again_ask_nothing() {
    use cera_wire::hello::App;
    use cera_wire::views::View;
    let fake = FakeProton::new().await;
    crate::guard::two_calendars_listed(&fake).await;
    crate::filters::mount_filters(&fake, vec![crate::filters::kept("a", "Newsletters", 1, 0, None)]).await;
    let (core, account) = fake.sign_in_counted().await;
    drop((account, core));
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    fake.settled_exactly().await;
    let form = |what: &str| View::Rules {
        session: 7,
        what: what.to_owned(),
        account: mail_common::test_utils::message_body::TEST_USER_ID.to_owned(),
        id: None,
    };
    let mut again = Again::new(&fake);
    again
        .flow("the Mac's Settings window", 1, 0, || async {
            let mut window = mail.open(View::Settings).await.expect("open");
            crate::remote::until(&mut window, |_| true).await;
            window
        })
        .await;
    again
        .flow("Blocked Senders", 0, 0, || async {
            let mut window = mail.open(form("blocked")).await.expect("open");
            crate::remote::until(&mut window, |_| true).await;
            window
        })
        .await;
    again
        .flow("Signatures", 0, 0, || async {
            let mut window = mail.open(form("signatures")).await.expect("open");
            crate::remote::until(&mut window, |_| true).await;
            window
        })
        .await;
    again
        .flow("the filter builder, which reads the filters it is put among", 1, 0, || async {
            let mut window = mail.open(form("filter")).await.expect("open");
            crate::remote::until(&mut window, |_| true).await;
            window
        })
        .await;
    again
        .flow("Filters, kept from the builder", 0, 0, || async {
            let mut window = mail.open(form("filters")).await.expect("open");
            crate::remote::until(&mut window, |_| true).await;
            window
        })
        .await;
    again
        .flow("Folders and Labels: the list, and a place's editor, from the store", 0, 0, || async {
            let mut window = mail.open(form("folders")).await.expect("open");
            crate::remote::until(&mut window, |_| true).await;
            let mut editor = mail.open(form("new-folder")).await.expect("open");
            crate::remote::until(&mut editor, |_| true).await;
            (window, editor)
        })
        .await;
    again.checked();
}

/// A signature edited and saved in the Mac's Settings (Accounts, Signatures, Edit): opening the form and typing in it ask
/// nothing (the text goes to the core as it is typed, and Save shows once it differs); Save is one write,
/// `PUT core/v4/addresses/{id}` with the name and the signature, as the web app sends it; Save again, with nothing
/// changed, asks nothing, and the list reads the kept answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_signature_typed_and_saved_in_the_macs_settings_is_one_write() {
    use cera_wire::hello::App;
    use cera_wire::messages::{Outcome, Value};
    use cera_wire::views::View;
    use mail_common::test_utils::message_body::{TEST_USER_ADDRESS_ID, TEST_USER_ID};
    let fake = FakeProton::new().await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/core/v4/addresses/{TEST_USER_ADDRESS_ID}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    let (core, account) = fake.sign_in_counted().await;
    drop((account, core));
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    fake.settled_exactly().await;

    let before = fake.settled_exactly().await;
    let mut form = mail
        .open(View::Rules { session: 9, what: "signature".to_owned(), account: TEST_USER_ID.to_owned(), id: Some(TEST_USER_ADDRESS_ID.to_owned()) })
        .await
        .expect("open");
    let rows = crate::remote::until(&mut form, |_| true).await;
    assert!(crate::mac_settings::settings(&rows).iter().all(|row| row.key != "rules:save"), "no Save before anything is typed");
    let done = |outcome: Outcome| assert_eq!(outcome, Outcome::Done { changed: vec![] });
    done(mail.change(crate::mac_settings::change("rules/9/text", None, Value::Text("Test\nsignature".to_owned()))).await.expect("answered").1);
    let rows = crate::remote::until(&mut form, |rows| crate::mac_settings::settings(rows).iter().any(|row| row.key == "rules:save")).await;
    assert!(crate::mac_settings::settings(&rows).iter().any(|row| row.key == "rules:save"), "Save shows once the text differs");
    assert_eq!(fake.settled_exactly().await - before, 0, "opening the form and typing in it ask nothing");

    // The signatures' list, open beside it, says the new first line once saved (read from the store, asking nothing).
    let mut list = mail
        .open(View::Rules { session: 8, what: "signatures".to_owned(), account: TEST_USER_ID.to_owned(), id: None })
        .await
        .expect("open");
    crate::remote::until(&mut list, |_| true).await;
    let before = fake.settled_exactly().await;
    done(mail.change(crate::mac_settings::change("rules/9/save", None, Value::Press)).await.expect("answered").1);
    let asked = fake.requests_after(before).await;
    assert_eq!(fake.settled_exactly().await - before, 1, "{asked:#?}");
    crate::remote::until(&mut list, |rows| crate::mac_settings::settings(rows).iter().any(|row| row.meaning == "Test")).await;
    assert!(asked[0].starts_with(&format!("PUT /api/core/v4/addresses/{TEST_USER_ADDRESS_ID}")), "{asked:#?}");
    let body: serde_json::Value = serde_json::from_slice(&fake.requests("PUT", &format!("/core/v4/addresses/{TEST_USER_ADDRESS_ID}")).await[0].body).expect("JSON");
    assert_eq!(body["Signature"], "Test<br>signature");

    let before = fake.settled_exactly().await;
    done(mail.change(crate::mac_settings::change("rules/9/save", None, Value::Press)).await.expect("answered").1);
    assert_eq!(fake.settled_exactly().await - before, 0, "saved again with nothing changed asks nothing");
}

/// Open Meet Links In on the Mac's Settings window (`cera_core::meet`): its choices, the browser and Proton's Meet app
/// where the system has one (Cera's window is not offered on the Mac before MN5); the choice changed; and Meet links
/// asked of the core's one route from the Calendar app (an event's Join): the browser at Meet's own address, or the
/// Meet app by name with the link as `proton-meet:`. The setting is Cera's own, kept on this computer, and the route
/// decides from it and from what the platform has, so none of it asks Proton anything, the first time or again, and
/// no session is forked.
#[tokio::test(flavor = "multi_thread")]
async fn open_meet_links_in_and_its_route_ask_nothing() {
    use cera_core::meet::MeetApp;
    use cera_wire::hello::App;
    use cera_wire::messages::{Change, LinkOpening, Outcome, Value};
    use cera_wire::views::{Control, Rows, View};
    use mail_common::test_utils::message_body::TEST_USER_ID;
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in_counted().await;
    drop((account, core));
    let found: cera_core::meet::MeetAppFinder =
        std::sync::Arc::new(|| Some(MeetApp { id: "/Applications/Proton Meet.app".to_owned(), name: "Proton Meet".to_owned() }));
    let opening = cera_core::remote::Opening { meet_app: Some(found), ..crate::remote::opening(&fake) };
    let process = cera_core::remote::Process::start(opening).await.expect("the core process starts");
    fake.watch(process.core().expect("open"));
    let (mail, _) = crate::remote::app(&process, App::Mail).await;
    let (calendar, _) = crate::remote::app(&process, App::Calendar).await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let chosen_now = |rows: &Rows| match rows {
        Rows::Settings(rows) => rows.iter().find(|row| row.key == "set:meet-links").map(|row| match &row.slots[0].control {
            Control::Choice { options, selected } => {
                assert_eq!(row.title, "Open Meet Links In");
                let titles: Vec<&str> = options.iter().map(|option| option.title.as_str()).collect();
                assert_eq!(titles, ["Default Browser", "Proton Meet"], "Cera's window is not offered on the Mac before MN5");
                selected.clone()
            }
            other => panic!("a choice, not {other:?}"),
        }),
        _ => None,
    };
    let rows = crate::remote::until(&mut window, |rows| chosen_now(rows).is_some()).await;
    assert_eq!(chosen_now(&rows).as_deref(), Some("browser"), "the browser by default");
    fake.settled_exactly().await;

    let calendar = &calendar;
    let join = |href: &'static str| async move { calendar.link(Some(TEST_USER_ID.to_owned()), href.to_owned()).await.expect("answered") };
    let meeting = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1";
    let app_link = "proton-meet://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1";
    let failed = "The link could not be opened".to_owned();
    let browser = |href: &str| LinkOpening::Open { href: href.to_owned(), failed: failed.clone() };
    let meet_app = LinkOpening::OpenWith { href: app_link.to_owned(), app: "/Applications/Proton Meet.app".to_owned(), failed: failed.clone() };
    let mut again = Again::new(&fake);
    again
        .flow("a Meet link routed to the browser", 0, 0, || async {
            assert_eq!(join(meeting).await, browser(meeting));
            assert_eq!(join(app_link).await, browser(meeting), "Meet's app link as Meet's own address");
            assert_eq!(join("https://zoom.us/j/1").await, browser("https://zoom.us/j/1"));
        })
        .await;
    for (choice, key) in [("meet-app", "meet-app"), ("cera", "browser"), ("browser", "browser")] {
        again
            .flow(&format!("Open Meet Links In chosen: {choice}"), 0, 0, || async {
                let (_, outcome) = mail
                    .change(Change { setting: "meet-links".into(), account: None, value: Value::Choice(choice.to_owned()) })
                    .await
                    .expect("answered");
                assert_eq!(outcome, Outcome::Done { changed: vec![] });
            })
            .await;
        crate::remote::until(&mut window, |rows| chosen_now(rows).as_deref() == Some(key)).await;
        again
            .flow(&format!("a Meet link routed with {choice} chosen"), 0, 0, || async {
                let expected = if key == "meet-app" { meet_app.clone() } else { browser(meeting) };
                assert_eq!(join(meeting).await, expected, "{choice}: Cera not offered is the browser");
                assert_eq!(join("https://zoom.us/j/1").await, browser("https://zoom.us/j/1"), "another link as it is");
            })
            .await;
    }
    again.checked();
    assert!(fake.requests("POST", "/auth/v4/sessions/forks").await.is_empty(), "no session forked");
    process.quit();
}

/// A Proton Meet meeting joined in Cera (MN2; GNOME's Meet window, MN4): what Cera's core asks Proton is the fork of
/// the account's session for Meet's core, one request each time, `POST auth/v4/sessions/forks` for Cera's own client
/// with no payload (the key passphrase stays in memory), counted by the request guard though it is under `auth/`. The
/// rest of a meeting, the lobby, joining, admitting and leaving, is Meet's core's, on that fork, and counted there
/// (`shared/cera-meet/tests/budget.rs`: 13 to join and leave, 8 to leave from the lobby, the fork always ended with
/// `Child=1`). GNOME's window draws the meeting's state and asks nothing; a meeting's view, and an app's ask where the
/// build has no Meet core, ask nothing either.
#[tokio::test(flavor = "multi_thread")]
async fn a_meeting_forks_the_session_once_and_its_view_asks_nothing() {
    use cera_wire::hello::App;
    use cera_wire::meeting::{MeetingAnswer, MeetingRequest, MeetingRow};
    use cera_wire::views::{Rows, View};
    use mail_common::test_utils::message_body::TEST_USER_ID;
    use secrecy::ExposeSecret as _;
    let fake = FakeProton::new().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/v4/sessions/forks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Selector": "meetSelectorMeetSelect", "UserCode": "X" })))
        .mount(fake.server())
        .await;
    let (core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        .flow("a meeting's fork: POST auth/v4/sessions/forks", 1, 1, || async {
            let fork = account.meet_fork().await.expect("forked");
            assert_eq!(fork.selector.expose_secret(), "meetSelectorMeetSelect");
            assert!(!fork.passphrase.expose_secret().is_empty(), "the key passphrase goes beside it, in memory");
        })
        .await;
    again.checked();
    let asked = fake.requests("POST", "/auth/v4/sessions/forks").await;
    assert_eq!(asked.len(), 2, "one fork each time, and nothing else");
    let body: serde_json::Value = serde_json::from_slice(&asked[0].body).expect("json");
    assert_eq!(body["ChildClientID"], cera_core::identity::client_id());
    assert_eq!(body["Independent"], 0);
    assert!(body.get("Payload").is_none(), "the passphrase never goes to Proton in the fork");
    assert!(core.guard().sent(TEST_USER_ID).iter().any(|(kind, count)| kind.contains("forks") && *count == 2), "counted by the guard");
    drop((account, core));

    // Over the wire, with no Meet core in this build: refused in words, and the view says the meeting is not open.
    let process = crate::remote::process(&fake).await;
    let (mail, _) = crate::remote::app(&process, App::Mail).await;
    let href = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1";
    let mut again = Again::new(&fake);
    again
        .flow("a meeting asked of a build with no Meet core, and its view", 0, 0, || async {
            let answer = mail.meeting(MeetingRequest::Open { account: None, href: href.to_owned() }).await.expect("answered");
            assert_eq!(answer, MeetingAnswer::Refused { words: "Proton Meet is not in this build of Cera".to_owned() });
            let mut view = mail.open(View::Meeting { meeting: "meeting-1".to_owned() }).await.expect("open");
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(_))).await;
            let Rows::Meeting(rows) = rows else { unreachable!() };
            assert!(matches!(&rows[1], MeetingRow::Note(note) if note.title == "This meeting is no longer open"));
            view
        })
        .await;
    again.checked();
    process.quit();
}

/// The Mac's Meet window over the wire (ARCHITECTURE.md, "Proton Meet natively", the Mac's media path), on a build
/// that opens meetings (a host that opens one at once, as the Mac's core's does after the fork counted above): Cera's
/// window offered under Open Meet Links In and a Meet link sent to it, the meeting opened, its pictures followed as the
/// media put them (the latest of each tile, NV12 in the frame's tail), the window's acts, and the meeting left when the
/// app that opened it goes. None of it asks Proton: the fork, Meet's core and the call are counted above and in
/// `cera-meet`'s budget.
#[tokio::test(flavor = "multi_thread")]
async fn the_macs_meeting_window_over_the_wire_asks_nothing() {
    use std::sync::{Arc, Mutex};

    use cera_client::Event;
    use cera_core::meet::Link;
    use cera_core::preferences::MeetLinks;
    use cera_core::meeting::{Act, Control, Host, Meetings, Picture, State};
    use cera_wire::hello::App;
    use cera_wire::meeting::{MeetingAnswer, MeetingRequest, MeetingRow};
    use cera_wire::messages::{LinkOpening, Route};
    use cera_wire::views::{Rows, View};

    /// What the window asked of the meeting.
    #[derive(Clone, Default)]
    struct Acts(Arc<Mutex<Vec<Act>>>);
    impl Control for Acts {
        fn act(&self, act: Act) {
            self.0.lock().expect("the acts").push(act);
        }
    }
    struct Opens(Acts);
    impl Host for Opens {
        fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
            meetings.add(link, State::opening(account, "Jane"), Arc::new(self.0.clone())).0
        }
    }

    let (fake, _) = crate::remote::kept_inbox(&["m-0"]).await;
    let preferences = cera_core::preferences::Preferences { meet_links: MeetLinks::Cera, ..Default::default() };
    preferences.save(&fake.paths().data.join(cera_core::preferences::FILE)).expect("kept");
    let acts = Acts::default();
    let meetings = Meetings::new(Some(Arc::new(Opens(acts.clone()))));
    let mut opening = crate::remote::opening(&fake);
    opening.meetings = meetings.clone();
    let process = cera_core::remote::Process::start(opening).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    let href = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1";
    let mut again = Again::new(&fake);
    again
        .flow("a Meet link in Cera's window, the meeting's rows and pictures, its acts, and its app gone", 0, 0, || async {
            let (mail, mut events) = crate::remote::app(&process, App::Mail).await;
            // Cera is chosen and offered: an app's link goes to Mail's window.
            let opening = mail.link(None, href.to_owned()).await.expect("answered");
            assert_eq!(opening, LinkOpening::Meeting { account: None, href: href.to_owned() });
            // From Calendar, the route to Mail carries it.
            let (calendar, _) = crate::remote::app(&process, App::Calendar).await;
            calendar.route(App::Mail, Route::Meeting { account: None, href: href.to_owned() }).await.expect("sent");
            let routed = tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    if let Some(Event::Routed(route)) = events.recv().await {
                        return route;
                    }
                }
            })
            .await
            .expect("in time");
            assert_eq!(routed, Route::Meeting { account: None, href: href.to_owned() });
            let MeetingAnswer::Opened { meeting } =
                mail.meeting(MeetingRequest::Open { account: None, href: href.to_owned() }).await.expect("answered")
            else {
                panic!("opened")
            };
            let mut view = mail.open(View::Meeting { meeting: meeting.clone() }).await.expect("open");
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(_))).await;
            let Rows::Meeting(rows) = rows else { unreachable!() };
            assert!(matches!(&rows[0], MeetingRow::Head(head) if head.status == "Opening the meeting…"));
            // Its pictures: the latest of each tile, a tile's end an empty tail.
            let (pictured, mut seen) = tokio::sync::mpsc::unbounded_channel();
            let sink: cera_client::PictureSink = Arc::new(move |tile: &str, width, height, nv12: Vec<u8>| {
                let _ = pictured.send((tile.to_owned(), width, height, nv12.len()));
            });
            mail.pictures(meeting.clone(), Some(sink)).await.expect("followed");
            let picture = |byte: u8| Picture { width: 4, height: 2, nv12: Arc::new(vec![byte; 12]) };
            meetings.pictures().put("me", Some(picture(1)));
            let first = tokio::time::timeout(std::time::Duration::from_secs(10), seen.recv()).await.expect("in time").expect("a picture");
            assert_eq!(first, ("me".to_owned(), 4, 2, 12));
            meetings.pictures().put("me", None);
            let gone = tokio::time::timeout(std::time::Duration::from_secs(10), seen.recv()).await.expect("in time").expect("its end");
            assert_eq!(gone, ("me".to_owned(), 0, 0, 0));
            mail.meeting(MeetingRequest::Say { meeting: meeting.clone(), text: "Hi".to_owned() }).await.expect("answered");
            // The app goes: the meeting it opened is left.
            drop((view, mail, events, calendar));
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while !acts.0.lock().expect("the acts").contains(&Act::Leave) {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("left when its app went");
            assert_eq!(acts.0.lock().expect("the acts").first(), Some(&Act::Say("Hi".to_owned())));
            acts.0.lock().expect("the acts").clear();
            meeting
        })
        .await;
    again.checked();
    process.quit();
}

/// The Mac's device pickers and Share Screen over the wire (MN8): the core process's own media tell what they find of
/// the microphones, cameras and speakers (standing in here as the meeting's own acts), and Cera Mail only reads the
/// rows and asks to choose a device and to share or stop. The view of the rows read again after each ask, the choice
/// kept for the account, the share's states and what a refusal says ask Proton nothing, the first time or again.
#[tokio::test(flavor = "multi_thread")]
async fn the_macs_device_pickers_and_share_over_the_wire_ask_nothing() {
    use std::sync::{Arc, Mutex};

    use cera_core::meet::Link;
    use cera_core::meeting::{Act, Choices, Control, Host, Meetings, Phase, Remember, State};
    use cera_core::preferences::MeetLinks;
    use cera_wire::hello::App;
    use cera_wire::meeting::{DeviceKind, Found, MeetingAnswer, MeetingRequest, MeetingRow, ShareReport, Trouble};
    use cera_wire::views::{Rows, View};

    struct Quiet;
    impl Control for Quiet {
        fn act(&self, _act: Act) {}
    }
    struct Opens;
    impl Host for Opens {
        fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
            let (key, publisher) = meetings.add(link, State::opening(account, "Jane"), Arc::new(Quiet));
            publisher.update(|state| {
                state.phase = Phase::In;
                state.people = vec![cera_core::meeting::Person { id: "p1".to_owned(), me: true, ..Default::default() }];
            });
            key
        }
    }
    #[derive(Default)]
    struct Kept(Mutex<Option<Choices>>);
    impl Remember for Kept {
        fn chosen(&self, _account: &str) -> Choices {
            self.0.lock().expect("lock").clone().unwrap_or_default()
        }
        fn keep(&self, _account: &str, choices: &Choices) {
            *self.0.lock().expect("lock") = Some(choices.clone());
        }
    }

    let (fake, _) = crate::remote::kept_inbox(&["m-0"]).await;
    let preferences = cera_core::preferences::Preferences { meet_links: MeetLinks::Cera, ..Default::default() };
    preferences.save(&fake.paths().data.join(cera_core::preferences::FILE)).expect("kept");
    let kept = Arc::new(Kept::default());
    let meetings = Meetings::new(Some(Arc::new(Opens))).remembering(Arc::clone(&kept) as Arc<dyn Remember>);
    let mut opening = crate::remote::opening(&fake);
    opening.meetings = meetings.clone();
    let process = cera_core::remote::Process::start(opening).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    let href = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1";
    let mut again = Again::new(&fake);
    again
        .flow("a meeting's device pickers read, a device chosen and the screen shared and stopped from the Mac's app", 0, 0, || async {
            let (mail, _events) = crate::remote::app(&process, App::Mail).await;
            let MeetingAnswer::Opened { meeting } =
                mail.meeting(MeetingRequest::Open { account: None, href: href.to_owned() }).await.expect("answered")
            else {
                panic!("opened")
            };
            let found = |id: &str, name: &str| Found { id: id.to_owned(), name: name.to_owned() };
            // What the core process's own devices find.
            assert!(meetings.act(&meeting, Act::Devices { kind: DeviceKind::Microphone, found: vec![found("m1", "MacBook Pro Microphone"), found("m2", "USB Headset")] }));
            assert!(meetings.act(&meeting, Act::Devices { kind: DeviceKind::Speakers, found: vec![found("s1", "MacBook Pro Speakers")] }));
            assert!(meetings.act(&meeting, Act::Devices { kind: DeviceKind::Camera, found: Vec::new() }));
            let mut view = mail.open(View::Meeting { meeting: meeting.clone() }).await.expect("open");
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Device(picker) if picker.kind == DeviceKind::Microphone)))).await;
            let Rows::Meeting(rows) = rows else { unreachable!() };
            let picker = rows.iter().find_map(|row| match row {
                MeetingRow::Device(picker) if picker.kind == DeviceKind::Microphone => Some(picker),
                _ => None,
            });
            let names: Vec<&str> = picker.expect("the microphone's picker").choices.iter().map(|choice| choice.name.as_str()).collect();
            assert_eq!(names, ["System Default", "MacBook Pro Microphone", "USB Headset"], "the system's default first, then by name");
            // The app asks to use the headset: kept for the account, and the rows say so.
            let answer = mail.meeting(MeetingRequest::Choose { meeting: meeting.clone(), kind: DeviceKind::Microphone, id: Some("m2".to_owned()) }).await.expect("answered");
            assert_eq!(answer, MeetingAnswer::Done);
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Device(picker) if picker.current == "USB Headset")))).await;
            assert!(matches!(rows, Rows::Meeting(_)));
            assert_eq!(kept.chosen("user").microphone.as_deref(), Some("m2"));
            // Share Screen: the button waits for the picker, the core process's media report what came of it.
            assert_eq!(mail.meeting(MeetingRequest::Share { meeting: meeting.clone(), sharing: true }).await.expect("answered"), MeetingAnswer::Done);
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if matches!(&rows[0], MeetingRow::Head(head) if head.share_busy))).await;
            assert!(matches!(rows, Rows::Meeting(_)));
            assert!(meetings.act(&meeting, Act::Shared(ShareReport::Refused)));
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Problem(problem) if problem.key == "problem/screen")))).await;
            let Rows::Meeting(rows) = rows else { unreachable!() };
            assert!(rows.iter().any(|row| matches!(row, MeetingRow::Problem(problem) if problem.words == "Cera is not allowed to share the screen. Allow it in the system's privacy settings.")));
            assert!(meetings.act(&meeting, Act::Trouble { kind: DeviceKind::Camera, trouble: Some(Trouble::Refused) }));
            // Sharing again, started, shown as a tile of its own with its Stop Sharing, and stopped.
            assert_eq!(mail.meeting(MeetingRequest::Share { meeting: meeting.clone(), sharing: true }).await.expect("answered"), MeetingAnswer::Done);
            assert!(meetings.act(&meeting, Act::Shared(ShareReport::Started)));
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Screen(screen) if screen.me && screen.stop.is_some())))).await;
            let Rows::Meeting(rows) = rows else { unreachable!() };
            assert!(matches!(&rows[0], MeetingRow::Head(head) if head.share_on && head.share == "Stop Sharing"));
            assert_eq!(mail.meeting(MeetingRequest::Share { meeting: meeting.clone(), sharing: false }).await.expect("answered"), MeetingAnswer::Done);
            let rows = crate::remote::until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if !rows.iter().any(|row| matches!(row, MeetingRow::Screen(_))))).await;
            assert!(matches!(rows, Rows::Meeting(_)));
            drop((view, mail));
            meeting
        })
        .await;
    again.checked();
    process.quit();
}

/// A meeting's devices and its screen share (MN6): the devices the app found, its choice of each, what went wrong with
/// one, the screen share started, shown and stopped, and the meeting's rows read each time are the core's own state
/// and the app's own media: they ask Proton nothing, the first time or again, and a choice is kept on this computer
/// (ARCHITECTURE.md, "Proton Meet natively").
#[tokio::test(flavor = "multi_thread")]
async fn a_meetings_devices_and_screen_share_ask_nothing() {
    use std::sync::{Arc, Mutex};

    use cera_core::meet::Link;
    use cera_core::meeting::{Act, Choices, Control, Host, Meetings, Phase, Remember, State};
    use cera_wire::meeting::{DeviceKind, Found, MeetingRow, ShareReport, Trouble};
    struct Quiet;
    impl Control for Quiet {
        fn act(&self, _act: Act) {}
    }
    struct Opens;
    impl Host for Opens {
        fn open(&self, meetings: &Meetings, account: &str, link: Link) -> String {
            let (key, publisher) = meetings.add(link, State::opening(account, "Jane Doe"), Arc::new(Quiet));
            publisher.update(|state| {
                state.phase = Phase::In;
                state.people = vec![cera_core::meeting::Person { id: "p1".to_owned(), me: true, ..Default::default() }];
            });
            key
        }
    }
    #[derive(Default)]
    struct Kept(Mutex<Option<Choices>>);
    impl Remember for Kept {
        fn chosen(&self, _account: &str) -> Choices {
            self.0.lock().expect("lock").clone().unwrap_or_default()
        }
        fn keep(&self, _account: &str, choices: &Choices) {
            *self.0.lock().expect("lock") = Some(choices.clone());
        }
    }
    let fake = FakeProton::new().await;
    let (_core, _account) = fake.sign_in_counted().await;
    let kept = Arc::new(Kept::default());
    let meetings = Meetings::new(Some(Arc::new(Opens))).remembering(Arc::clone(&kept) as Arc<dyn Remember>);
    let link = Link::read("https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1").expect("a link");
    let mut again = Again::new(&fake);
    again
        .flow("a meeting's devices found, chosen, in trouble, and its screen shared and stopped, read as rows", 0, 0, || async {
            let key = meetings.open("user", link.clone()).expect("opened");
            let found = |id: &str, name: &str| Found { id: id.to_owned(), name: name.to_owned() };
            assert!(meetings.act(&key, Act::Devices { kind: DeviceKind::Microphone, found: vec![found("m1", "Built-in Audio"), found("m2", "USB Headset")] }));
            assert!(meetings.act(&key, Act::Devices { kind: DeviceKind::Camera, found: Vec::new() }));
            assert!(meetings.act(&key, Act::Choose { kind: DeviceKind::Microphone, id: Some("m2".to_owned()) }));
            assert!(meetings.act(&key, Act::Trouble { kind: DeviceKind::Speakers, trouble: Some(Trouble::Failed) }));
            assert!(meetings.act(&key, Act::Share(true)));
            assert!(meetings.act(&key, Act::Shared(ShareReport::Started)));
            assert!(meetings.act(&key, Act::Share(false)));
            let state = meetings.watch(&key).expect("followed");
            let rows = cera_core::meeting::rows(&state.borrow(), &|_| String::new());
            assert!(rows.iter().any(|row| matches!(row, MeetingRow::Device(picker) if picker.current == "USB Headset")));
            assert!(rows.iter().any(|row| matches!(row, MeetingRow::Problem(problem) if problem.words == "No camera was found.")));
            assert_eq!(kept.chosen("user").microphone.as_deref(), Some("m2"), "the choice is kept");
            assert!(meetings.act(&key, Act::Leave));
        })
        .await;
    again.checked();
}

/// GNOME's Mail sidebar with Pinned and More (`cera_core::favorites`, `pickers::favorites_first`): the places read from
/// the store, a place pinned by a drop, Move Up and Move Down, a merged place hidden under More, what is pinned and
/// hidden kept in the data folder and read again, and Move to… listing the pinned places first. They are a view kept on
/// this computer: nothing of it asks Proton, the first time or again (ARCHITECTURE.md, "What Cera may keep itself").
#[tokio::test(flavor = "multi_thread")]
async fn gnomes_sidebar_favorites_again_ask_nothing() {
    use cera_core::favorites::{self, Favorites};
    use cera_core::pickers::{Touched, favorites_first, move_targets};
    use cera_core::places::Kind;
    let fake = FakeProton::with(crate::places::with_places()).await;
    let (core, account) = fake.sign_in_counted().await;
    let kept = tempfile::tempdir().expect("a folder");
    let user = fake.user_id.clone();
    let mut again = Again::new(&fake);
    again
        .flow("the places read, pinned, moved up and down, hidden, kept and read again, and Move to… with the pinned first", 0, 0, || async {
            let places = account.places().await.expect("places");
            let work = places.folders.iter().find(|place| place.name == "Work").expect("Work").id;
            let trash = places.system.iter().find(|place| place.kind == Kind::Trash).expect("Trash").id;
            let (inbox_key, work_key, trash_key) = (favorites::account_key(Kind::Inbox, &user), favorites::place_key(&user, work), favorites::account_key(Kind::Trash, &user));
            // Work dropped into the empty section, the account's Inbox above it, its Trash on the heading (first).
            let mut pinned = Favorites::default();
            assert!(pinned.place_at(&work_key, 0, &[]) && pinned.place_at(&inbox_key, 0, &favorites_listed(&pinned)));
            assert!(pinned.place_at(&trash_key, 0, &favorites_listed(&pinned)));
            let listed = pinned.listed(&[inbox_key.clone(), work_key.clone(), trash_key.clone()]);
            assert_eq!(listed, [trash_key.clone(), inbox_key.clone(), work_key.clone()]);
            // Move Down on the Inbox, Move Up on Work.
            assert!(pinned.step(&inbox_key, true, &listed));
            let listed = pinned.listed(&listed);
            assert!(pinned.step(&work_key, false, &listed));
            let listed = pinned.listed(&listed);
            assert_eq!(listed, [work_key.clone(), trash_key.clone(), inbox_key.clone()]);
            // Sent hidden under More; the Inbox never, and a merged place is never pinned.
            assert!(pinned.hide(&favorites::merged_key(Kind::Sent)) && !pinned.hide(&favorites::merged_key(Kind::Inbox)));
            assert!(!pinned.place_at(&favorites::merged_key(Kind::Sent), 0, &listed));
            pinned.save(kept.path()).expect("kept");
            assert_eq!(Favorites::load(kept.path()), pinned, "read again from the data folder");
            // Move to…: Work, Trash and the Inbox are pinned, so they come first, in their order.
            let inbox = places.system.iter().find(|place| place.kind == Kind::Inbox).expect("Inbox").id;
            let targets = move_targets(&[&places], &[Touched { account: 0, shown_in: 0, threads: true }]);
            let first = favorites_first(targets, &[vec![(0, work)], vec![(0, trash)], vec![(0, inbox)]]);
            let keys: Vec<&str> = first.iter().map(|target| target.key.as_str()).collect();
            assert_eq!(keys[..3], ["folder:work", "trash", "inbox"], "{keys:?}");
        })
        .await;
    again.checked();
    drop((core, account));
}

/// The ids of `favorites` that are listed, taking every one as present.
fn favorites_listed(favorites: &cera_core::favorites::Favorites) -> Vec<String> {
    favorites.listed(&favorites_keys(favorites))
}

/// Every key pinned (a test's own reading of the file, since the sidebar alone knows which places are listed).
fn favorites_keys(favorites: &cera_core::favorites::Favorites) -> Vec<String> {
    serde_json::to_value(favorites).ok().and_then(|json| serde_json::from_value::<Vec<String>>(json["places"].clone()).ok()).unwrap_or_default()
}

/// The Calendar window's first look over two calendars, on a store with none of them: the list and the settings, and
/// each calendar's change log, bootstrap, and four kinds of event for each of four parts (the mini month's weeks and
/// the invitations' half year).
const FIRST_LOOK: usize = 2 + 2 * (1 + 1 + 4 * 4);

/// The Calendar window over two calendars: its first look (the list, the settings, the mini month, the invitations'
/// half year), a year, Preferences' Proton settings, and the booking pages; and an event's popover read.
#[tokio::test(flavor = "multi_thread")]
async fn calendar_again_asks_nothing() {
    use jiff::ToSpan as _;
    let fake = FakeProton::new().await;
    crate::guard::two_calendars_listed(&fake).await;
    Mock::given(method("GET"))
        .and(wiremock::matchers::path_regex(r"^/api/calendar/v1/[^/]+/events$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [], "More": 0 })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/booking"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BookingPages": [] })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in_counted().await;
    let zone = jiff::tz::TimeZone::system();
    let mut again = Again::new(&fake);
    again
        // Preferences' Default Calendar on a store that has not listed the calendars yet: none, and no request.
        .flow("Preferences' Default Calendar, nothing listed yet", 0, 0, || async {
            assert!(account.listed_calendars().await.expect("read").is_none());
        })
        .await;
    again
        .flow("the Calendar window's first look", FIRST_LOOK, 0, || async {
            crate::guard::the_windows_first_look(&account, &zone).await;
        })
        .await;
    again
        // Insert ▸ Free Times… in a composer: the week from what the store holds of both calendars.
        .flow("Insert ▸ Free Times…", 0, 0, || async {
            let week = account.free_times_week(&jiff::Zoned::now()).await;
            assert_eq!(week.days.len(), cera_core::free_times::DAYS);
        })
        .await;
    again
        // Find a Time counts the person's own busy events (D-0132): the same store read as Free Times, nothing asked.
        .flow("Find a Time's own busy events", 0, 0, || async {
            let now = jiff::Zoned::now();
            let (from, to) = cera_core::free_times::span(&now);
            let range = cera_core::calendar::BusyRange { from: from.timestamp().as_second(), to: to.timestamp().as_second(), zone: "UTC".into() };
            let own = account.own_busy_slots(&range).await;
            let week = account.free_times_week(&now).await;
            let shaded = week.cells.iter().flatten().any(|cell| *cell == cera_core::free_times::Cell::Busy);
            assert_eq!(!own.is_empty(), shaded, "slots where the Free Times week is shaded, none where it is not");
        })
        .await;
    let calendars = [crate::guard::info("cal1"), crate::guard::info("cal2")];
    let first = jiff::Zoned::now().start_of_day().expect("a day").with().month(1).day(1).build().expect("1 January");
    let year = (first.clone(), first.checked_add(1.year()).expect("the next year"));
    again
        // The year's three parts the first look left, four kinds each, in each calendar; its month and week are in it.
        .flow("a year looked at, and a month and a week of it", 2 * 3 * 4, 0, || async {
            account.period(&calendars, &year.0, &year.1).await.expect("the year");
            let march = first.checked_add(2.months()).expect("March");
            account.period(&calendars, &march, &first.checked_add(3.months()).expect("April")).await.expect("the month");
            account.period(&calendars, &march, &march.checked_add(7.days()).expect("a week")).await.expect("the week");
        })
        .await;
    again
        .flow("Preferences' Proton settings", 0, 0, || async {
            account.proton_settings().await.expect("read");
        })
        .await;
    again
        // One list of the pages, kept a while for the composer's menu.
        .flow("the booking pages listed, and the composer's menu", 1, 0, || async {
            account.booking_pages().await.expect("listed");
            account.composer_booking_pages().await;
        })
        .await;
    again.checked();

    use cera_core::calendar::{EventFields, Target};
    let fake = crate::calendar::calendar().await;
    let (_core, account) = fake.sign_in_counted().await;
    crate::calendar::next_made(&fake, "ev7", serde_json::Value::Null).await;
    let weekly =
        EventFields { repeat: Some("FREQ=WEEKLY".to_owned()), ..crate::calendar::fields("Lab weekly", 10, 11) };
    let made = account.make(crate::calendar::CALENDAR, &weekly).await.expect("made");
    let target = Target { calendar_id: crate::calendar::CALENDAR.into(), event_id: made.event_id.clone(), moment: None };
    let mut again = Again::new(&fake);
    again
        // The event made is in the store, and its calendar's details with it.
        .flow("an event's popover read", 0, 0, || async {
            account.read_target(&target).await.expect("the event's fields");
            account.kept_calendar_details(crate::calendar::CALENDAR).await;
        })
        .await;
    again
        // Up Next (GNOME's sidebar reads the tray's summary; the Mac's rows read today from the store): the store alone.
        .flow("Up Next read for today", 0, 0, || async {
            account.tray_reading(&jiff::Zoned::now(), &cera_core::calendar::shown::Shown::default(), false).await.expect("the tray's reading");
            let today = jiff::Zoned::now().start_of_day().expect("a day");
            let tomorrow = today.checked_add(jiff::ToSpan::days(1)).expect("tomorrow");
            account.held_period(&[crate::guard::info(crate::calendar::CALENDAR)], &today, &tomorrow).await.expect("today held");
        })
        .await;
    again.checked();
}

/// The Contacts window over two contacts: its look (the list, the groups and their members, each picture), the address
/// book read as Mail's pickers read it, and an address's encryption; a card's lists and the person's history; then a
/// hundred and twenty contacts' cards filled and each card opened.
#[tokio::test(flavor = "multi_thread")]
async fn contacts_again_ask_nothing() {
    let fake = crate::contacts::two_contacts().await;
    let (_core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        .flow("the Contacts window's look", 0, 0, || async {
            let watch = account.watch_contacts().await.expect("a watch");
            let rows = account.contacts().await.expect("the contacts");
            for group in account.contact_groups().await.expect("the groups") {
                account.contact_group_members(&group.id).await.expect("the members");
            }
            for row in &rows {
                account.stored_contact_picture(row.id).await;
            }
            watch
        })
        .await;
    again
        .flow("the address book read", 0, 0, || async {
            account.contacts().await.expect("the contacts");
            account.contact_groups().await.expect("the groups");
            account.can_edit_contact_groups().await.expect("the plan");
        })
        .await;
    again.checked();

    // The card's lists and a person's history (Recent Mail, Upcoming Events, Recent Events, Files From Them, Often
    // Interacting With, Also at Their Organisation, and whether it is My Card): every account's store read, never Proton.
    let fake = crate::person_lists::history_fake().await;
    let (_core, account) = fake.sign_in_counted().await;
    account.inbox(5, std::time::Duration::from_secs(10)).await.expect("the inbox, kept");
    let account = std::sync::Arc::new(account);
    let accounts = [crate::person_lists::labelled("u1", None, &account)];
    let mut again = Again::new(&fake);
    again
        .flow("the contact card's lists and history", 0, 0, || async {
            let names = cera_calendar::view::DateNames::default();
            for seed in ["ann@acme.example", "rust_test@proton.ch"] {
                cera_core::person_lists::read_card(&accounts, &[seed.to_owned()], &crate::person_lists::now(), &crate::person_lists::clock, &names).await;
            }
        })
        .await;
    again.checked();

    let fake = crate::contacts::many_contacts(120).await;
    let (_core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        // The hundred and twenty cards in three pages of fifty.
        .flow("the contacts' cards filled", 3, 0, || async {
            account.fill_contact_cards(cera_core::contacts::FILL_GAP / 20).await.expect("filled");
        })
        .await;
    again
        // Every card is in the store from the fill.
        .flow("each card opened with its picture", 0, 0, || async {
            for row in account.contacts().await.expect("the contacts") {
                account.contact(row.id).await.expect("a card");
                account.stored_contact_picture(row.id).await;
            }
        })
        .await;
    again.checked();
}

/// The Contacts window as one account while Work holds copies of Private's contacts (DESIGN.md, "Accounts"): its read
/// of both accounts' contacts, groups and standing is the stores' alone, and Bring In and Delete… of what is only in Work
/// are the bond's own writes, each counted and named. Bring In writes the contacts into Private (matched by address) and
/// then deletes them from Work after a backup; Delete… deletes them, after the same backup, in one request.
#[tokio::test(flavor = "multi_thread")]
async fn the_contacts_window_as_one_account_reads_the_stores_and_bring_in_and_delete_are_counted_writes() {
    use cera_core::contacts::{area, bond::{self, OwnContacts}};
    use crate::bond::{PRIVATE, WORK, backed_up, make, options, run_through, two};
    let two = two(false).await;
    make(&two.main, "Friend", 2).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;
    // Work's own, added in its web interface after the copy.
    make(&two.follower, "Newcomer", 3).await;

    // The window's read: the area, each account's contacts and groups and where the follower stands, from the stores.
    let (private_before, work_before) = (two.private.settled_exactly().await, two.work.settled_exactly().await);
    let area = area::settle(&[&two.main, &two.follower]).await;
    assert_eq!(area.main_of(WORK), Some(PRIVATE));
    for account in [&two.main, &two.follower] {
        account.contacts().await.expect("the contacts");
        account.contact_groups().await.expect("the groups");
        account.can_edit_contact_groups().await.expect("the plan");
        bond::standing(account).await.expect("where it stands");
    }
    assert_eq!(two.follower.contacts().await.expect("Work's own").len(), 3, "the copies are left out: only what is in Work alone");
    assert_eq!(two.private.settled_exactly().await - private_before, 0, "{:#?}", two.private.requests_after(private_before).await);
    assert_eq!(two.work.settled_exactly().await - work_before, 0, "{:#?}", two.work.requests_after(work_before).await);

    // Bring In of two of them: Private has none of them by address, so both are made there (the cards' properties are
    // in Work's store already), then both are deleted from Work after a backup (a file, no request).
    let own: Vec<u64> = two.follower.contacts().await.expect("Work's own").into_iter().map(|row| row.id).collect();
    let (private_before, work_before) = (two.private.settled_exactly().await, two.work.settled_exactly().await);
    let moved = bond::move_to_main(&two.main, &two.follower, &own[..2], &options()).await.expect("brought in");
    assert_eq!((moved.brought, moved.deleted), (2, 2), "{moved:?}");
    let (private_asked, work_asked) = (two.private.requests_after(private_before).await, two.work.requests_after(work_before).await);
    assert_eq!(two.private.settled_exactly().await - private_before, private_asked.len(), "{private_asked:#?}");
    assert_eq!(two.work.settled_exactly().await - work_before, work_asked.len(), "{work_asked:#?}");
    assert_eq!((private_asked.len(), work_asked.len()), BRING_IN_REQUESTS, "Private: {private_asked:#?}\nWork: {work_asked:#?}");
    assert_eq!(private_asked[0], "POST /api/contacts/v4/contacts", "both made in Private in one request: {private_asked:#?}");
    assert_eq!(work_asked[0], "PUT /api/contacts/v4/contacts/delete", "both deleted from Work in one request: {work_asked:#?}");

    // Delete… of the last: a backup (a file), then one request to Work.
    let (private_before, work_before) = (two.private.settled_exactly().await, two.work.settled_exactly().await);
    let deleted = bond::delete_outside(&two.follower, bond::say::DELETE_WHY, &own[2..]).await.expect("deleted");
    assert_eq!(deleted.deleted, 1);
    let (private_asked, work_asked) = (two.private.requests_after(private_before).await, two.work.requests_after(work_before).await);
    assert_eq!(two.work.settled_exactly().await - work_before, work_asked.len(), "{work_asked:#?}");
    assert!(private_asked.is_empty(), "Private is not asked: {private_asked:#?}");
    assert_eq!(work_asked.len(), DELETE_OWN_REQUESTS, "{work_asked:#?}");
    assert_eq!(work_asked[0], "PUT /api/contacts/v4/contacts/delete", "Work's one deletion: {work_asked:#?}");
}

/// Requests of Bring In for two contacts, as `(Private, Work)`.
const BRING_IN_REQUESTS: (usize, usize) = (1, 1);

/// Requests of Delete… for one contact made in Work.
const DELETE_OWN_REQUESTS: usize = 1;

/// Private and Work served by a core process's service, Save Contacts In at Private, and the Contacts app connected:
/// the fakes kept for counting, the accounts for what the test makes.
struct ContactsServed {
    private: FakeProton,
    work: FakeProton,
    contacts: cera_client::Client,
    _service: cera_core::remote::Service,
    _events: tokio::sync::mpsc::UnboundedReceiver<cera_client::Event>,
    _kept: (crate::bond::Book, crate::bond::Book, cera_core::core::Core, cera_core::core::Core, [std::sync::Arc<cera_core::core::OpenAccount>; 2]),
}

async fn contacts_served(two: crate::bond::Two) -> ContactsServed {
    use cera_core::remote::{SOCKET, Served, Service, Serving};
    use std::sync::Arc;
    let crate::bond::Two { private, work, private_book, work_book, _private_core, work_core, main, follower } = two;
    let data = private.paths().data;
    std::fs::create_dir_all(&data).expect("the data folder");
    cera_core::preferences::Preferences { save_contacts_in: Some(crate::bond::PRIVATE.to_owned()), ..Default::default() }
        .save(&data.join(cera_core::preferences::FILE))
        .expect("kept");
    let mut serving = Serving::new(cera_core::remote::Identity::this(None), crate::remote::clock());
    serving.data = Some(data);
    let service = Service::start(&private.folder().join("contacts").join(SOCKET), true, serving, &tokio::runtime::Handle::current()).expect("serves");
    let (main, follower) = (Arc::new(main), Arc::new(follower));
    let served = |label: &str, open: &Arc<cera_core::core::OpenAccount>| Served {
        account: cera_core::core::Account { user_id: open.user_id.clone(), name: label.to_lowercase(), display_name: None, address: Some(format!("{}@example.com", label.to_lowercase())) },
        label: label.to_owned(),
        tint: None,
        open: Some(Arc::clone(open)),
    };
    service.serve(vec![served("Private", &main), served("Work", &follower)]);
    let (contacts, _events) = cera_client::Client::connect(service.path(), cera_wire::hello::App::Contacts, None).await.expect("connects");
    ContactsServed { private, work, contacts, _service: service, _events, _kept: (private_book, work_book, _private_core, work_core, [main, follower]) }
}

/// The list at `place` once `test` holds of it.
async fn listed(contacts: &cera_client::Client, place: &str, test: impl Fn(&[cera_wire::views::ContactRow]) -> bool) -> (cera_client::Subscription, Vec<cera_wire::views::ContactRow>) {
    use cera_wire::views::{ListOrder, NameStyle, Rows, View};
    let mut list = contacts.open(View::Contacts { place: place.into(), find: String::new(), order: ListOrder::FirstName, style: NameStyle::FirstLast }).await.expect("open");
    let rows = crate::remote::until(&mut list, |rows| matches!(rows, Rows::Contacts(rows) if test(rows))).await;
    let Rows::Contacts(rows) = rows else { panic!("not the list") };
    (list, rows)
}

/// The Mac's Contacts as one account through the core process (DESIGN.md, "Accounts"): its sidebar and lists are the
/// stores' alone, and "Only in Work"'s Bring In and Delete… ([`ContactsRequest::OnlyIn`]) are the bond's own writes, the
/// same requests as GNOME's window makes ([`BRING_IN_REQUESTS`], [`DELETE_OWN_REQUESTS`]); Delete…'s question asks none.
#[tokio::test(flavor = "multi_thread")]
async fn the_mac_contacts_as_one_account_reads_the_stores_and_only_in_work_is_counted() {
    use cera_core::contacts::{area, bond::{self, OwnContacts}};
    use cera_wire::messages::{ContactsAnswer, ContactsRequest};
    use cera_wire::views::{Rows, View};
    use crate::bond::{backed_up, make, options, run_through, two};
    let two = two(false).await;
    make(&two.main, "Friend", 2).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;
    make(&two.follower, "Newcomer", 3).await;
    area::settle(&[&two.main, &two.follower]).await;
    let served = contacts_served(two).await;
    let (private, work) = (&served.private, &served.work);

    let (private_before, work_before) = (private.settled_exactly().await, work.settled_exactly().await);
    let mut sidebar = served.contacts.open(View::ContactsSidebar).await.expect("open");
    let rows = crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::ContactsSidebar(rows) if rows.iter().any(|row| row.kind == "only-in"))).await;
    let Rows::ContactsSidebar(rows) = rows else { panic!("not the sidebar") };
    let only = rows.iter().find(|row| row.kind == "only-in").expect("Only in Work");
    assert_eq!((only.name.as_str(), only.key.as_str()), ("Only in Work (3)", format!("only:{}", crate::bond::WORK).as_str()));
    assert!(rows.iter().any(|row| row.kind == "copies" && row.name == "Copied to Work"), "{rows:?}");
    let (_all, all) = listed(&served.contacts, "all", |rows| rows.iter().any(|row| row.kind == "contact")).await;
    assert!(all.iter().filter(|row| row.kind == "contact").all(|row| row.account == crate::bond::PRIVATE), "Work's own are listed apart: {all:?}");
    let (_only, own) = listed(&served.contacts, &only.key, |rows| rows.iter().filter(|row| row.kind == "contact").count() == 3).await;
    assert_eq!(own[0].kind, "only-in", "the notice over the list");
    assert_eq!(private.settled_exactly().await - private_before, 0, "{:#?}", private.requests_after(private_before).await);
    assert_eq!(work.settled_exactly().await - work_before, 0, "{:#?}", work.requests_after(work_before).await);

    let keys: Vec<String> = own.iter().filter(|row| row.kind == "contact").map(|row| row.key.clone()).collect();
    let (private_before, work_before) = (private.settled_exactly().await, work.settled_exactly().await);
    let brought = served.contacts.contacts(ContactsRequest::OnlyIn { keys: keys[..2].to_vec(), delete: false, asked: false }).await.expect("answer");
    assert!(matches!(&brought, ContactsAnswer::Done { .. }), "{brought:?}");
    let (private_asked, work_asked) = (private.requests_after(private_before).await, work.requests_after(work_before).await);
    assert_eq!(private.settled_exactly().await - private_before, private_asked.len(), "{private_asked:#?}");
    assert_eq!(work.settled_exactly().await - work_before, work_asked.len(), "{work_asked:#?}");
    assert_eq!((private_asked.len(), work_asked.len()), BRING_IN_REQUESTS, "Private: {private_asked:#?}\nWork: {work_asked:#?}");
    assert_eq!(private_asked[0], "POST /api/contacts/v4/contacts", "{private_asked:#?}");
    assert_eq!(work_asked[0], "PUT /api/contacts/v4/contacts/delete", "{work_asked:#?}");

    let (private_before, work_before) = (private.settled_exactly().await, work.settled_exactly().await);
    let asked = served.contacts.contacts(ContactsRequest::OnlyIn { keys: keys[2..].to_vec(), delete: true, asked: false }).await.expect("answer");
    assert!(matches!(&asked, ContactsAnswer::Ask { question } if question.confirm == "Delete"), "{asked:?}");
    assert_eq!(work.settled_exactly().await - work_before, 0, "the question asks nothing");
    let deleted = served.contacts.contacts(ContactsRequest::OnlyIn { keys: keys[2..].to_vec(), delete: true, asked: true }).await.expect("answer");
    assert!(matches!(&deleted, ContactsAnswer::Done { .. }), "{deleted:?}");
    let (private_asked, work_asked) = (private.requests_after(private_before).await, work.requests_after(work_before).await);
    assert_eq!(work.settled_exactly().await - work_before, work_asked.len(), "{work_asked:#?}");
    assert!(private_asked.is_empty(), "Private is not asked: {private_asked:#?}");
    assert_eq!(work_asked.len(), DELETE_OWN_REQUESTS, "{work_asked:#?}");
    assert_eq!(work_asked[0], "PUT /api/contacts/v4/contacts/delete", "{work_asked:#?}");
}

/// Requests of a contact dropped on another account's heading, as `(from, to)`: the card read from the store it came
/// from, made in the other in one request.
const COPIED_ACROSS_REQUESTS: (usize, usize) = (0, 1);

/// Contacts dropped on Contacts' sidebar through the core process ([`ContactsRequest::Onto`],
/// `docs/design/drag-and-drop.md`, 6): onto another account's heading a contact is copied there
/// ([`COPIED_ACROSS_REQUESTS`]), asked again the same; the words while it hovers, and a move refused, ask nothing. Onto a
/// group of its own account it joins it through Add to Group's own request (`contacts_files::add_to_group`).
#[tokio::test(flavor = "multi_thread")]
async fn contacts_dropped_on_the_sidebar_are_counted() {
    use cera_wire::drag::{Carried, DragAnswer, DragKind, DragModifier, DragRequest, DropOnto};
    use cera_wire::messages::{ContactsAnswer, ContactsRequest};
    use cera_wire::views::{Rows, View};
    let two = crate::bond::two(true).await;
    crate::bond::make(&two.main, "Friend", 2).await;
    let served = contacts_served(two).await;
    let (private, work) = (&served.private, &served.work);
    let mut sidebar = served.contacts.open(View::ContactsSidebar).await.expect("open");
    crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::ContactsSidebar(rows) if rows.iter().any(|row| row.kind == "account"))).await;
    let (_all, all) = listed(&served.contacts, "all", |rows| rows.iter().filter(|row| row.kind == "contact").count() == 2).await;
    let friend = all.iter().find(|row| row.kind == "contact").expect("a friend").clone();
    let heading = format!("account:{}", crate::bond::WORK);

    let (private_before, work_before) = (private.settled_exactly().await, work.settled_exactly().await);
    let carried = vec![Carried { kind: DragKind::Contacts, account: friend.account.clone(), key: friend.key.clone() }.write()];
    let (over, _) = served.contacts.drag(DragRequest::Over { carried: carried.clone(), onto: DropOnto::Contacts { key: heading.clone() }, modifier: DragModifier::Plain }).await.expect("answer");
    assert_eq!(over, DragAnswer::Over { words: "Copy 1 contact to Work".into(), refused: false });
    let onto = |modifier| ContactsRequest::Onto { carried: carried.clone(), onto: heading.clone(), modifier };
    let refused = served.contacts.contacts(onto(DragModifier::Move)).await.expect("answer");
    assert!(matches!(&refused, ContactsAnswer::Refused { .. }), "never a move: {refused:?}");
    assert_eq!((private.settled_exactly().await - private_before, work.settled_exactly().await - work_before), (0, 0), "hovering and a refusal ask nothing");

    let mut counts = Vec::new();
    for _ in 0..2 {
        let (private_before, work_before) = (private.settled_exactly().await, work.settled_exactly().await);
        let copied = served.contacts.contacts(onto(DragModifier::Plain)).await.expect("answer");
        assert!(matches!(&copied, ContactsAnswer::Done { said, undo: true, .. } if said.starts_with("Copied Friend")), "{copied:?}");
        let work_asked = work.requests_after(work_before).await;
        assert_eq!(work.settled_exactly().await - work_before, work_asked.len(), "{work_asked:#?}");
        assert_eq!(work_asked[0], "POST /api/contacts/v4/contacts", "{work_asked:#?}");
        counts.push((private.settled_exactly().await - private_before, work_asked.len()));
    }
    assert_eq!(counts, [COPIED_ACROSS_REQUESTS; 2], "the first time and again");
}

/// The calendar's fill over two calendars, as a start makes it (docs/design/caching.md): the warm-up (the list, the
/// settings, each calendar's bootstrap and change log's start, the mini month's weeks and the invitations' half year),
/// then the wider range, three months back and twelve ahead, four kinds of event for each 62-day part the store lacks;
/// filled again, read whole after, and on a later start, it asks nothing but the list, the settings and each log.
#[tokio::test(flavor = "multi_thread")]
async fn the_calendars_fill_asks_each_part_once() {
    use cera_core::calendar::shown::Shown;
    use jiff::ToSpan as _;
    let zone = jiff::tz::TimeZone::system();
    let fake = FakeProton::new().await;
    crate::guard::two_calendars_listed(&fake).await;
    let (core, account) = fake.sign_in_counted().await;
    let shown = Shown::default();
    let start = fake.count().await;
    account.warm_calendar(&shown, false, jiff::civil::Weekday::Monday, &zone).await.expect("warmed");
    let warmed = fake.settled_exactly().await;
    let parts = account
        .fill_calendar_range(&shown, false, &zone, std::time::Duration::ZERO, &|| false)
        .await
        .expect("filled");
    let filled = fake.settled_exactly().await;
    assert_eq!(filled - warmed, parts * 4, "four kinds a part: {:#?}", fake.requests_after(warmed).await);
    assert_eq!(filled - start, CALENDAR_FILL, "{:#?}", fake.requests_after(start).await);

    let again = account
        .fill_calendar_range(&shown, false, &zone, std::time::Duration::ZERO, &|| false)
        .await
        .expect("filled again");
    let calendars = account.calendars().await.expect("the list");
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).start_of_day().expect("today");
    let (back, ahead) = (today.checked_sub(3.months()).expect("back"), today.checked_add(12.months()).expect("ahead"));
    account.period(&calendars, &back, &ahead).await.expect("the whole range");
    assert_eq!((again, fake.settled_exactly().await - filled), (0, 0), "{:#?}", fake.requests_after(filled).await);

    let (_core, account) = fake.restart_counted(core).await;
    let before = fake.count().await;
    account.warm_calendar(&shown, false, jiff::civil::Weekday::Monday, &zone).await.expect("warmed on a later start");
    let parts = account
        .fill_calendar_range(&shown, false, &zone, std::time::Duration::ZERO, &|| false)
        .await
        .expect("filled on a later start");
    let later = fake.settled_exactly().await - before;
    assert_eq!((parts, later), (0, 2 + 2), "the list, the settings and each calendar's log: {:#?}", fake.requests_after(before).await);
}

/// The calendar's fill on a first start, two calendars: the warm-up (the list and the settings, and each calendar's
/// change log, bootstrap and four kinds of event for the mini month's weeks), then the wider range's eight parts a
/// calendar, four kinds each.
const CALENDAR_FILL: usize = 2 + 2 * (1 + 1 + 4) + 2 * 8 * 4;

/// Messages in a large move: more than one page of the list, more than one of Proton's batches.
const MOVED: usize = 240;

/// A large move: every message of a long inbox, listed to its end, moved to the Archive at once. The store has the move
/// before Proton is asked; Proton is asked in batches, and nothing is read again for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_move_asks_in_batches() {
    use cera_core::actions::Act;
    use cera_core::places::Kind;
    let messages = (0..MOVED as u64)
        .map(|n| crate::views::inbox_message(&format!("m{n:03}"), &format!("Message {n}"), 1_700_000_000 - n * 60, false))
        .collect();
    let fake = crate::views::inbox_with(messages).await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/messages/label"))
        .respond_with(|request: &wiremock::Request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).expect("a body");
            let responses: Vec<serde_json::Value> = body["IDs"]
                .as_array()
                .expect("IDs")
                .iter()
                .map(|id| json!({ "ID": id, "Response": { "Code": 1000 } }))
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in_counted().await;
    let mut view = crate::views::inbox_view(&account).await;
    crate::views::settled(&mut view, MOVED).await;
    let ids: Vec<u64> = view.rows().iter().map(|row| row.id).collect();
    assert_eq!(ids.len(), MOVED);
    let archive = account.places().await.expect("places").system.iter().find(|place| place.kind == Kind::Archive).expect("an archive").id;
    let before = fake.settled_exactly().await;
    account.act(Act::MoveTo(archive), &ids).await.expect("moved").done(WAIT).await.expect("Proton has it");
    let moved = fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), MOVE_REQUESTS, "{asked:#?}");
    assert!(asked.iter().all(|request| request.starts_with("PUT /api/mail/v4/messages/label")), "{asked:#?}");
    drop(view);
    assert_eq!(fake.settled_exactly().await, moved, "the list closed asked nothing");
}

/// Requests for [`a_large_move_asks_in_batches`]: the move of 240 messages in two requests, the SDK's batches.
const MOVE_REQUESTS: usize = 2;

/// A second whole Mail window (the Mac's New Viewer Window) and a viewer over the wire: the places, the inbox's list and
/// its message's conversation opened again in each, and the selection said for the list and for the viewer
/// (`cera_core::remote::conversation::viewer_selection`), ask Proton nothing beyond what the first window asked. A window
/// reads the store and never asks more than the person's own use (AGENTS.md, "Never more requests than the person's own
/// use").
#[tokio::test(flavor = "multi_thread")]
async fn a_second_mail_window_and_a_viewer_ask_nothing_more() {
    use cera_wire::hello::App;
    use cera_wire::views::View;
    let (fake, _) = crate::remote::kept_inbox(&["m-0", "m-1"]).await;
    crate::remote::recounts_the_inbox(&fake).await;
    let process = crate::remote::process(&fake).await;
    let (mail, mut events) = crate::remote::app(&process, App::Mail).await;
    fake.settled_exactly().await;

    // The first window: the sidebar's places, the inbox listed, its row selected, the conversation read and its bodies.
    let before = fake.settled_exactly().await;
    let places = mail.open(View::Places).await.expect("open");
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = crate::remote::until(&mut inbox, |rows| !crate::remote::messages(rows).is_empty()).await;
    let row = crate::remote::messages(&rows)[0].key.clone();
    let key = row.clone();
    mail.select(inbox.view(), vec![row.clone()]).await.expect("said");
    let mut reading = mail.open(View::Conversation { key: key.clone(), whole: false }).await.expect("open");
    crate::remote::until(&mut reading, |rows| crate::remote::cards(rows).len() == 1).await;
    let first = fake.settled_exactly().await - before;
    eprintln!("the first Mail window: {first} requests");
    assert_eq!(first, FIRST_MAIL_WINDOW, "{:#?}", fake.requests_after(before).await);

    // A second whole Mail window on the same mailboxes, and a viewer of the conversation: the same views opened again,
    // the same row selected, its bodies read again, and the viewer's own selection said.
    let after = fake.settled_exactly().await;
    let places_again = mail.open(View::Places).await.expect("open");
    let mut inbox_again = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    crate::remote::until(&mut inbox_again, |rows| !crate::remote::messages(rows).is_empty()).await;
    mail.select(inbox_again.view(), vec![row]).await.expect("said");
    let mut reading_again = mail.open(View::Conversation { key: key.clone(), whole: false }).await.expect("open");
    crate::remote::until(&mut reading_again, |rows| crate::remote::cards(rows).len() == 1).await;
    mail.select(reading_again.view(), vec![key]).await.expect("said");
    let viewer = reading_again.view();
    let selection = crate::remote::next_event(&mut events, |event| match event {
        cera_client::Event::Selected { view, selection } if view == viewer => Some(selection),
        _ => None,
    })
    .await;
    assert!(selection.on.iter().any(|name| name == "mark-read"), "the viewer's unread message can be marked read: {selection:?}");
    let asked = fake.settled_exactly().await - after;
    assert_eq!(asked, 0, "a second window asks nothing more: {:#?}", fake.requests_after(after).await);
    drop((places, places_again, inbox, inbox_again, reading, reading_again));
    process.quit();
}

/// A Relaxed list on the Mac shows a line of each message's text under its subject, from the bodies the store holds,
/// and opening it asks exactly what the list asks at any density: the preview adds no request, ever (D-0021). A
/// Comfortable list carries no line and draws the same rows.
#[tokio::test(flavor = "multi_thread")]
async fn a_relaxed_list_shows_its_preview_lines_from_the_store_and_asks_no_more_than_any_list() {
    use cera_core::preferences::{Density, Preferences};
    use cera_wire::hello::App;
    use cera_wire::views::View;
    // The account signed in once and kept, its message's body stored by the SDK's prefetch (the one request for it:
    // the fake expects exactly one, so a fetch for the preview would fail the test).
    let fake = crate::bodies::inbox_holding(&crate::bodies::message_with("<p>Hello <b>there</b>,</p><p>the plan for Monday.</p>"), |_| {}).await;
    let (core, account) = fake.sign_in().await;
    account.inbox(10, std::time::Duration::from_secs(10)).await.expect("the inbox");
    fake.settled_count().await;
    drop(account);
    drop(core);
    crate::remote::recounts_the_inbox(&fake).await;
    let data = fake.paths().data;
    std::fs::create_dir_all(&data).expect("the data folder");
    Preferences { list_density: Density::Relaxed, ..Preferences::default() }.save(&data.join(cera_core::preferences::FILE)).expect("kept");
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    fake.settled_exactly().await;

    let before = fake.settled_exactly().await;
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = crate::remote::until(&mut inbox, |rows| {
        let lines = crate::remote::messages(rows);
        lines.len() == 1 && lines.iter().all(|line| line.preview.is_some())
    })
    .await;
    let lines = crate::remote::messages(&rows);
    assert!(lines.iter().all(|line| line.preview.as_deref() == Some("Hello there, the plan for Monday.")), "{lines:?}");
    let head = match &rows {
        cera_wire::views::Rows::Mailbox(rows) => rows.iter().find_map(|row| match row {
            cera_wire::views::MailRow::Note(note) if note.kind == "head" => note.metrics,
            _ => None,
        }),
        other => panic!("not a mailbox: {other:?}"),
    }
    .expect("the measures");
    assert_eq!((head.row, head.row_with_chips, head.preview), (112, 138, 20), "Relaxed holds the line's place");
    let asked = fake.settled_exactly().await - before;
    eprintln!("a Relaxed list opened with its preview lines: {asked} requests");
    assert_eq!(asked, FIRST_MAIL_WINDOW, "the preview asks nothing of its own: {:#?}", fake.requests_after(before).await);
    drop(inbox);
    process.quit();
}

/// What the first Mail window asks the first time, started on an account kept: its list opened again after the start
/// asks what a list reopened does ([`LIST_REOPENED`]); the places and the message's conversation are in the store.
const FIRST_MAIL_WINDOW: usize = LIST_REOPENED;

/// Mail's rows dropped on the sidebar's places, and files hovering over Calendar and Contacts
/// (`cera_core::remote::drag`, `docs/design/drag-and-drop.md`, sections 2 and 7): hovering says what the drop would do or
/// why not from the store and the names alone and asks Proton nothing; the drop is a move's one request, the one Move
/// to… asks ([`a_large_move_asks_in_batches`] counts the same request in its batches).
#[tokio::test(flavor = "multi_thread")]
async fn a_row_dropped_on_a_folder_asks_a_moves_one_request_and_hovering_asks_nothing() {
    use cera_wire::drag::{DragAnswer, DragKind, DragModifier, DragRequest, DropOnto, DropThen, FilesOnto};
    use cera_wire::hello::App;
    use cera_wire::views::{Rows, View};
    use mail_core_api::services::proton::LabelType;
    let fake = crate::pickers::threads_with(vec![crate::pickers::label("f-receipts", "Receipts", LabelType::Folder)]).await;
    crate::pickers::proton_labels(&fake).await;
    {
        let (core, account) = fake.sign_in().await;
        account.threads(10, WAIT).await.expect("the threads");
        fake.settled_exactly().await;
        drop(account);
        drop(core);
    }
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    let mut places = mail.open(View::Places).await.expect("open");
    let rows = crate::remote::until(&mut places, |rows| matches!(rows, Rows::Places(rows) if rows.iter().any(|row| row.name == "Receipts"))).await;
    let Rows::Places(rows) = rows else { panic!("the places") };
    let receipts = rows.iter().find(|row| row.name == "Receipts").expect("Receipts").key.clone();
    let mut list = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let listed = crate::remote::until(&mut list, |rows| crate::remote::messages(rows).len() == 2).await;
    let second = crate::remote::messages(&listed)[0].key.clone();
    let (out, _) = mail.drag(DragRequest::Out { kind: DragKind::Messages, keys: vec![second] }).await.expect("answered");
    let DragAnswer::Out { carried, .. } = out else { panic!("a drag: {out:?}") };

    let before = fake.settled_exactly().await;
    let over = async |onto: DropOnto, modifier: DragModifier| {
        let (answer, _) = mail.drag(DragRequest::Over { carried: carried.clone(), onto, modifier }).await.expect("answered");
        let DragAnswer::Over { words, refused } = answer else { panic!("words: {answer:?}") };
        (words, refused)
    };
    let (words, refused) = over(DropOnto::Place { key: receipts.clone() }, DragModifier::Plain).await;
    assert_eq!((words.as_str(), refused), ("Move to Receipts", false));
    let (words, refused) = over(DropOnto::Place { key: "all:inbox".into() }, DragModifier::Plain).await;
    assert_eq!((words.as_str(), refused), ("Already in Inbox", true));
    let (words, refused) = over(DropOnto::Place { key: receipts.clone() }, DragModifier::Copy).await;
    assert_eq!((words.as_str(), refused), (cera_core::drag::ONE_FOLDER, true), "Proton keeps a message in one folder");
    let (_, refused) = over(DropOnto::Calendar { calendar: "u/none".into() }, DragModifier::Plain).await;
    assert!(refused, "messages are not dropped on a calendar");
    let names = |files: &[&str]| files.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    for (files, onto, refused) in [
        (names(&["a.ics"]), FilesOnto::Calendar, false),
        (names(&["a.png"]), FilesOnto::Calendar, true),
        (names(&["a.vcf", "b.vcf"]), FilesOnto::ContactsList, false),
        (names(&["a.png"]), FilesOnto::ContactsList, true),
    ] {
        let (answer, _) = mail.drag(DragRequest::Files { names: files, onto }).await.expect("answered");
        assert!(matches!(&answer, DragAnswer::Over { refused: r, .. } if *r == refused), "{answer:?}");
    }
    assert_eq!(fake.settled_exactly().await - before, 0, "hovering asks Proton nothing: {:#?}", fake.requests_after(before).await);

    let (dropped, _) = mail
        .drag(DragRequest::Drop { carried, onto: DropOnto::Place { key: receipts }, modifier: DragModifier::Plain })
        .await
        .expect("answered");
    assert!(matches!(&dropped, DragAnswer::Dropped { then: DropThen::Done { said } } if said.contains("Receipts")), "{dropped:?}");
    crate::remote::until(&mut list, |rows| crate::remote::messages(rows).len() == 1).await;
    let moved = fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), moved - before, "{asked:#?}");
    assert_eq!(asked.len(), DROP_ON_A_FOLDER_REQUESTS, "{asked:#?}");
    assert!(asked[0].starts_with("PUT /api/mail/v4/messages/label"), "the move, as Move to… asks it: {asked:#?}");
    process.quit();
}

/// Requests for [`a_row_dropped_on_a_folder_asks_a_moves_one_request_and_hovering_asks_nothing`]: the move of one
/// message, `PUT mail/v4/messages/label`.
const DROP_ON_A_FOLDER_REQUESTS: usize = 1;

/// The Mac's calendars synced into Proton through EventKit's records (`calendar::event_store::RecordCalendars`, ROADMAP.md,
/// MP2): a weekly series with a moved occurrence and a single event, then an occurrence deleted in Calendar, each synced
/// and then synced again with nothing changed, which asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_macs_calendar_synced_into_proton_asks_its_writes_and_again_nothing() {
    use cera_core::calendar::event_store::{RecordCalendar, RecordCalendars};
    use cera_core::system_calendars::Calendars as _;
    use crate::calendars_from_system::{SOURCE, sync, synced_account};
    use crate::mac_calendars::{FakeStore, macs_calendar};
    let (fake, _core, account, _events) = synced_account().await;
    account.calendars().await.expect("listed");
    let store = std::sync::Arc::new(FakeStore::default());
    let (listed, masters) = macs_calendar(false);
    store.with_calendar(SOURCE, "Home", listed, masters);
    let calendars = RecordCalendars::new(RecordCalendar::new(&fake.paths().data, store.clone()));
    let synced = async || sync(&account, &calendars.events(SOURCE).await.expect("read")).await;

    let before = fake.settled_exactly().await;
    assert_eq!(synced().await.made, 2);
    let made = fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), made - before, "{asked:#?}");
    assert_eq!(asked.len(), MAC_CALENDAR_FIRST_SYNC_REQUESTS, "{asked:#?}");
    assert_eq!(asked[0], "GET /api/calendar/v1/cal1/bootstrap", "the calendar's keys: {asked:#?}");
    assert_eq!(asked_of(&asked, "PUT /api/calendar/v1/cal1/events/sync"), 2, "the series with the event, then the moved occurrence: {asked:#?}");
    assert_eq!(synced().await.unchanged, 2);
    let again = fake.settled_exactly().await;
    assert_eq!(again - made, 0, "in step, nothing: {:#?}", fake.requests_after(made).await);

    store.lists(SOURCE, macs_calendar(true).0);
    assert_eq!(synced().await.deleted, 1);
    let deleted = fake.settled_exactly().await;
    let asked = fake.requests_after(again).await;
    assert_eq!(asked.len(), deleted - again, "{asked:#?}");
    assert_eq!(asked.len(), MAC_OCCURRENCE_DELETED_REQUESTS, "{asked:#?}");
    assert_eq!(asked_of(&asked, "PUT /api/calendar/v1/cal1/events/sync"), 2, "the series with its exception, then its moved occurrence: {asked:#?}");
    assert_eq!(synced().await.unchanged, 2);
    assert_eq!(fake.settled_exactly().await - deleted, 0, "in step, nothing: {:#?}", fake.requests_after(deleted).await);
}

/// Requests for [`the_macs_calendar_synced_into_proton_asks_its_writes_and_again_nothing`]'s first sync: the calendar's
/// keys (`GET calendar/v1/{calendar}/bootstrap`), then two `PUT calendar/v1/{calendar}/events/sync`, the series with the
/// single event, then the moved occurrence linked to its series.
const MAC_CALENDAR_FIRST_SYNC_REQUESTS: usize = 1 + 2;

/// Requests for the same test's occurrence deleted in Calendar: two `PUT calendar/v1/{calendar}/events/sync`, the series
/// with its new `EXDATE`, then its moved occurrence linked to it again.
const MAC_OCCURRENCE_DELETED_REQUESTS: usize = 2;

/// The calendar the system's changes follow (GNOME's Evolution Data Server through its view signals, the Mac's EventKit
/// by its store-changed notice), one flow at a time: a change rings, the core reads the calendar from the system, which
/// asks Proton nothing, and asks Proton only what differs, in one batch (`PUT events/sync`) however large the calendar.
/// A ring with nothing changed asks nothing. The fake's timing has no gap and a short quiet; each flow waits for the read
/// and the end of the run, never for a time.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_the_system_reports_asks_what_the_change_asks_and_a_ring_with_nothing_changed_nothing() {
    use crate::calendars_from_system::{SOURCE, single};
    use crate::system_follow::{following, until};
    let (fake, _core, account, system, runner) = following().await;
    let mut again = Again::new(&fake);
    // The calendar as the system holds it now: the flows below each change it.
    let held = tokio::sync::Mutex::new(vec![single(1, 5)]);
    let step = std::sync::atomic::AtomicUsize::new(10);
    let ring = async |events: Vec<String>| {
        let before = system.reads(SOURCE);
        system.holds(SOURCE, events);
        system.rings(SOURCE);
        until("the change read", || system.reads(SOURCE) > before).await;
        until("the run ended", || !runner.running()).await;
    };
    // Nothing differs: the calendar is read, Proton is asked nothing, each time.
    again.flow("a ring with nothing changed", 0, 0, async || ring(held.lock().await.clone()).await).await;
    // An event added in the system: one request, whatever the calendar's size.
    again
        .flow("an event added in the system", 1, 1, async || {
            let day = step.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut events = held.lock().await;
            events.push(single(day, day));
            ring(events.clone()).await;
        })
        .await;
    // An event changed in the system (its title): one request, the event's update, the others not sent again.
    let edits = std::sync::atomic::AtomicUsize::new(0);
    again
        .flow("an event changed in the system", 1, 1, async || {
            let edit = edits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut events = held.lock().await;
            events[0] = single(1, 5).replace("Test single 1", &format!("Test single 1 edit {edit}"));
            ring(events.clone()).await;
        })
        .await;
    // An event removed in the system: one request, its deletion (what it replaced is backed up in a file first).
    again
        .flow("an event removed in the system", 1, 1, async || {
            let mut events = held.lock().await;
            events.pop();
            ring(events.clone()).await;
        })
        .await;
    again.checked();
    // What each request is, from one more of each: a change and a removal are both the calendar's one batch endpoint.
    let sync = format!("PUT /api/calendar/v1/{}/events/sync", crate::calendar::CALENDAR);
    let named = async |change: Vec<String>| {
        let before = fake.settled_exactly().await;
        ring(change).await;
        fake.settled_exactly().await;
        fake.requests_after(before).await
    };
    let mut events = held.lock().await.clone();
    events.push(single(40, 20));
    assert_eq!(named(events.clone()).await, std::slice::from_ref(&sync), "an event added");
    events[0] = single(1, 5).replace("Test single 1", "Test single 1 named");
    assert_eq!(named(events.clone()).await, std::slice::from_ref(&sync), "an event changed");
    events.pop();
    assert_eq!(named(events).await, std::slice::from_ref(&sync), "an event removed: its deletion, in the same endpoint");
    assert_eq!(runner.state(&account.user_id, SOURCE).line(true), "1 deletion");
}

/// The address book the system's changes follow: a change rings, the core reads the book from the system (no request),
/// and Proton is asked what the change asks: a contact changed is its card read fresh and the new card put in place (two
/// requests: a read of the card as Proton has it now, so that a change made at Proton meanwhile is kept and is a
/// conflict, never written over, and the changed card, posted), a contact removed one deletion request, a ring with nothing changed none.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_the_system_reports_in_a_book_asks_what_the_change_asks_and_a_ring_with_nothing_changed_nothing() {
    use crate::system_contacts::{book, person};
    use crate::system_follow::{PERSONAL, following_book, until};
    let (fake, _core, account, system, runner) = following_book(8).await;
    let mut again = Again::new(&fake);
    let held = tokio::sync::Mutex::new(book(8));
    let ring = async |cards: Vec<cera_core::contacts::SystemCard>| {
        let before = system.reads();
        system.holds(cards);
        system.rings();
        until("the change read", || system.reads() > before).await;
        until("the run ended", || !runner.running()).await;
    };
    again.flow("a ring with nothing changed", 0, 0, async || ring(held.lock().await.clone()).await).await;
    let edits = std::sync::atomic::AtomicUsize::new(0);
    again
        .flow("a contact changed in the system", 2, 2, async || {
            let edit = edits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut cards = held.lock().await;
            cards[1] = person(1, &format!("+45 2000 9{edit:03}"));
            ring(cards.clone()).await;
        })
        .await;
    again
        .flow("a contact removed in the system", 1, 1, async || {
            let mut cards = held.lock().await;
            cards.pop();
            ring(cards.clone()).await;
        })
        .await;
    again.checked();
    // What each request is, from one more of each.
    let named = async |change: Vec<cera_core::contacts::SystemCard>| {
        let before = fake.settled_exactly().await;
        ring(change).await;
        fake.settled_exactly().await;
        fake.requests_after(before).await
    };
    let mut cards = held.lock().await.clone();
    cards[2] = person(2, "+45 2000 8888");
    let changed = named(cards.clone()).await;
    assert!(changed.len() == 2 && changed[0].starts_with("GET /api/contacts/v4/contacts/c-") && changed[1] == "POST /api/contacts/v4/contacts", "{changed:#?}");
    cards.pop();
    assert_eq!(named(cards).await, ["PUT /api/contacts/v4/contacts/delete"], "a contact removed: one deletion");
    assert_eq!(runner.state(&account.user_id, PERSONAL).line(true), "1 contact deleted");
}

/// A token dragged between a composer's fields (`cera_core::remote::drag`): moved within its composer, copied with ⌥ or
/// into another composer, nothing onto its own field; said from the key alone, and asking Proton nothing at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_dragged_between_fields_moves_or_copies_and_asks_nothing() {
    use cera_wire::composer::RecipientField;
    use cera_wire::drag::{Carried, DragAnswer, DragKind, DragModifier, DragRequest, DropOnto, DropThen, recipient_key};
    use cera_wire::hello::App;
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    let key = recipient_key(3, RecipientField::To, 0, "Anna Berg <anna@example.com>");
    let before = fake.settled_exactly().await;
    let (out, _) = mail.drag(DragRequest::Out { kind: DragKind::Recipients, keys: vec![key.clone()] }).await.expect("answered");
    let DragAnswer::Out { carried, files, text, .. } = out else { panic!("a drag: {out:?}") };
    assert_eq!((files.len(), text.as_str()), (0, "Anna Berg <anna@example.com>"));
    assert_eq!(Carried::read(&carried[0]).map(|item| item.kind), Some(DragKind::Recipients));
    let ask = async |composer: u64, field: RecipientField, modifier: DragModifier| {
        let onto = DropOnto::TokenField { composer, field };
        let (over, _) = mail.drag(DragRequest::Over { carried: carried.clone(), onto: onto.clone(), modifier }).await.expect("answered");
        let (dropped, _) = mail.drag(DragRequest::Drop { carried: carried.clone(), onto, modifier }).await.expect("answered");
        (over, dropped)
    };
    let (over, dropped) = ask(3, RecipientField::To, DragModifier::Plain).await;
    assert!(matches!(&over, DragAnswer::Over { refused: true, words } if words == "It is in To already"), "{over:?}");
    assert!(matches!(dropped, DragAnswer::Refused { .. }), "{dropped:?}");
    let (over, dropped) = ask(3, RecipientField::Cc, DragModifier::Plain).await;
    assert!(matches!(&over, DragAnswer::Over { refused: false, words } if words == "Move to Cc"), "{over:?}");
    assert!(matches!(dropped, DragAnswer::Dropped { then: DropThen::Move { composer: 3, field: RecipientField::To, at: 0, to: RecipientField::Cc } }), "{dropped:?}");
    let (over, dropped) = ask(3, RecipientField::Bcc, DragModifier::Copy).await;
    assert!(matches!(&over, DragAnswer::Over { refused: false, words } if words == "Copy to Bcc"), "{over:?}");
    assert!(matches!(&dropped, DragAnswer::Dropped { then: DropThen::Tokens { field: RecipientField::Bcc, text } } if text == "Anna Berg <anna@example.com>"), "{dropped:?}");
    let (over, _) = ask(4, RecipientField::To, DragModifier::Plain).await;
    assert!(matches!(&over, DragAnswer::Over { refused: false, words } if words == "Copy to To"), "another composer's field takes a copy: {over:?}");
    assert_eq!(fake.settled_exactly().await - before, 0, "dragging tokens asks Proton nothing: {:#?}", fake.requests_after(before).await);
    process.quit();
}

/// An event dropped on a calendar's row of the sidebar (`remote::calendar_edit::onto_calendar`, `drag::event_onto`) and
/// contacts dropped on the inspector's Add People: each is the write the same act asks from the card's menus, and
/// hovering over the row asks nothing. The counts are what the fake Proton has had of each, and what each was.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_dropped_on_a_calendar_and_people_added_by_a_drop_ask_what_the_card_asks() {
    use cera_wire::drag::{DragAnswer, DragKind, DragModifier, DragRequest, DropOnto};
    use cera_wire::hello::App;
    use cera_wire::messages::{CalendarAnswer, CalendarRequest, EventEdit};
    use cera_wire::views::{Rows, View};
    let fake = crate::remote::kept_calendars().await;
    // The other calendar of the account, answering as the first does: its key, and the sync a copy makes there, each
    // answered as Proton answers it.
    let mut bootstrap = serde_json::to_value(crate::calendar::bootstrap()).expect("JSON");
    bootstrap["Code"] = json!(1000);
    Mock::given(method("GET")).and(path("/api/calendar/v1/cal2/bootstrap")).respond_with(ResponseTemplate::new(200).set_body_json(bootstrap)).mount(fake.server()).await;
    crate::remote::answers_sync_as_proton(&fake, "cal2", serde_json::Value::Null).await;
    crate::calendar::latest(&fake, "cal2").await;
    // An invited address is asked of Proton as canonical, as the calendar tests' fake answers it.
    Mock::given(method("GET"))
        .and(path("/api/core/v4/addresses/canonical"))
        .respond_with(|request: &wiremock::Request| {
            let responses: Vec<serde_json::Value> = request
                .url
                .query_pairs()
                .filter(|(key, _)| key == "Emails[]")
                .map(|(_, email)| json!({ "Email": email, "Response": { "Code": 1000, "CanonicalEmail": email.to_lowercase() } }))
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .mount(fake.server())
        .await;
    let mut outside = mail_core_common::test_utils::addresses_public::testdata_address_keys_other_user();
    outside.address_keys.keys.clear();
    outside.address_keys.signed_key_list = None;
    outside.proton_mx = false;
    fake.proton.mock_get_keys_all("anna@example.com", outside).await;
    let mut sent_message = mail_common::test_utils::message_body::message_body_test_message_simple();
    sent_message.metadata.label_ids = vec![
        mail_core_api::services::proton::LabelId::from("2".to_owned()),
        mail_core_api::services::proton::LabelId::from("7".to_owned()),
    ];
    let mut answer = json!({ "Code": 1000, "Sent": serde_json::to_value(&sent_message).expect("JSON") });
    answer["Sent"]["Attachments"] = json!([]);
    Mock::given(method("POST")).and(path("/api/mail/v4/messages/send/direct")).respond_with(ResponseTemplate::new(200).set_body_json(answer)).mount(fake.server()).await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/vtimezones"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Timezones": {} })))
        .mount(fake.server())
        .await;
    let process = crate::remote::process(&fake).await;
    let (app, _events) = crate::remote::app(&process, App::Calendar).await;
    let (_period, key) = crate::guard::the_event_row(&app, "Lab review").await;
    let mut sidebar = app.open(View::CalendarSidebar).await.expect("open");
    let listed = crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().filter(|row| row.kind == "calendar").count() == 2)).await;
    let Rows::CalendarSidebar(rows) = listed else { panic!("the sidebar") };
    let other = rows.iter().find(|row| row.name == "cal2").and_then(|row| row.calendar.clone()).expect("cal2's key");
    let (out, _) = app.drag(DragRequest::Out { kind: DragKind::Events, keys: vec![key.clone()] }).await.expect("answered");
    let DragAnswer::Out { carried, .. } = out else { panic!("a drag: {out:?}") };

    // Hovering over the other calendar's row says what the drop would do, from the store.
    let before = fake.settled_exactly().await;
    let (over, _) = app.drag(DragRequest::Over { carried: carried.clone(), onto: DropOnto::Calendar { calendar: other.clone() }, modifier: DragModifier::Copy }).await.expect("answered");
    assert!(matches!(&over, DragAnswer::Over { refused: false, words } if words.starts_with("Copy ")), "{over:?}");
    assert_eq!(fake.settled_exactly().await - before, 0, "hovering asks nothing: {:#?}", fake.requests_after(before).await);

    // The copy with ⌥: the event made in the other calendar, kept as Proton's answer gives it.
    let copied = app.calendar(CalendarRequest::Onto { carried: carried.clone(), calendar: other.clone(), modifier: DragModifier::Copy }).await.expect("answer");
    assert!(matches!(&copied, CalendarAnswer::Done { undo: true, .. }), "{copied:?}");
    let after = fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), after - before, "{asked:#?}");
    assert_eq!(asked.len(), EVENT_COPIED_TO_A_CALENDAR_REQUESTS, "{asked:#?}");
    assert_eq!(asked_of(&asked, "PUT /api/calendar/v1/cal2/events/sync"), 1, "{asked:#?}");

    // Contacts dropped on Add People: the people of the event changed at once on the card, the change held for the
    // account's Undo Send delay (nothing asked while it waits, and Undo asks nothing), then the address looked up, the
    // invitation mailed and the event written, kept as Proton's answer gives it.
    let writes = fake.requests("PUT", "/calendar/v1/cal1/events/sync").await.len();
    let before = fake.settled_exactly().await;
    let added = app.calendar(CalendarRequest::Edit { key: key.clone(), edit: EventEdit::AddPeople { text: "anna@example.com".into() }, scope: None }).await.expect("answer");
    let CalendarAnswer::Done { said, undo: true, seconds, .. } = added else { panic!("not held: {added:?}") };
    assert!(said.contains("anna@example.com") && seconds >= 5, "{said}, {seconds} s");
    assert_eq!(fake.settled_exactly().await - before, 0, "held, nothing asked: {:#?}", fake.requests_after(before).await);
    fake.waits_for_count("the held change's write", writes + 1, |request| request.url.path().ends_with("/calendar/v1/cal1/events/sync")).await;
    let after = fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), after - before, "{asked:#?}");
    assert_eq!(asked.len(), PEOPLE_ADDED_REQUESTS, "{asked:#?}");
    for (tail, times) in [
        ("GET /api/core/v4/addresses/canonical", 1),
        ("GET /api/calendar/v1/vtimezones", 1),
        ("GET /api/core/v4/keys/all", 1),
        ("POST /api/mail/v4/messages/send/direct", 1),
        ("PUT /api/calendar/v1/cal1/events/sync", 1),
    ] {
        assert_eq!(asked_of(&asked, tail), times, "{tail}: {asked:#?}");
    }
    process.quit();
}

/// An invitation's own copy dragged onto the person's other calendar of the same account (`drag::event_onto`'s
/// `own_copy`, the Mac's drag out of an invitation's bar or tile, DESIGN.md, "An invitation is yours"): hovering asks
/// nothing, and the drop is the move the card's calendar line makes, two writes and each named: the copy made in the
/// other calendar (`PUT calendar/v1/{other}/events/sync`) and deleted from the first as moved (`PUT
/// calendar/v1/{first}/events/sync`). Nothing is read again: the copy is in the store.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitations_own_copy_dragged_onto_another_calendar_asks_its_two_writes() {
    use cera_core::calendar::{EventFields, Invitee};
    use cera_wire::drag::{DragAnswer, DragKind, DragModifier, DragRequest, DropOnto};
    use cera_wire::hello::App;
    use cera_wire::messages::{CalendarAnswer, CalendarRequest};
    use cera_wire::views::{Rows, View};
    const OTHER: &str = "cal2";
    let fake = crate::calendar::calendar().await;
    crate::guard::two_calendars_listed(&fake).await;
    let mut bootstrap = serde_json::to_value(crate::calendar::bootstrap()).expect("JSON");
    bootstrap["Code"] = json!(1000);
    Mock::given(method("GET")).and(path(format!("/api/calendar/v1/{OTHER}/bootstrap"))).respond_with(ResponseTemplate::new(200).set_body_json(bootstrap)).mount(fake.server()).await;
    crate::calendar::next_made_in(&fake, OTHER, "ev2", serde_json::Value::Null).await;
    crate::calendar::latest(&fake, OTHER).await;
    // The person's copy of an invitation from someone else, as Proton keeps it, listed for every range asked.
    let me = mail_common::test_utils::message_body::message_body_test_addresses()[0].email.clone();
    let packet = crate::calendar::invitations(&fake).await;
    fake.proton.core_test_context().mock_get_keys_all(&me, mail_core_common::test_utils::addresses_public::testdata_address_keys_other_user()).await;
    let (core, account) = fake.sign_in().await;
    let invited = EventFields { attendees: vec![Invitee::new(&me), Invitee::new("someone@example.com")], ..crate::calendar::fields("Lab invitation", 10, 11) };
    account.create_event(crate::calendar::CALENDAR, &invited).await.expect("made");
    let syncs = fake.requests("PUT", &format!("/calendar/v1/{}/events/sync", crate::calendar::CALENDAR)).await.len();
    let mut copy = crate::calendar::kept_event(&crate::calendar::sent(&fake, syncs - 1).await["Events"][0]["Event"], &packet.lock().expect("the packet").clone());
    copy["IsOrganizer"] = json!(0);
    crate::calendar::listing(&fake, &copy, u64::MAX).await;
    crate::calendar::stored(&fake, &copy).await;
    fake.settled_count().await;
    drop(account);
    drop(core);

    let process = crate::remote::process(&fake).await;
    let (app, _events) = crate::remote::app(&process, App::Calendar).await;
    let (_period, key) = crate::guard::the_event_row(&app, "Lab invitation").await;
    let mut sidebar = app.open(View::CalendarSidebar).await.expect("open");
    let listed = crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().filter(|row| row.kind == "calendar").count() == 2)).await;
    let Rows::CalendarSidebar(rows) = listed else { panic!("the sidebar") };
    let other = rows.iter().find(|row| row.name == OTHER).and_then(|row| row.calendar.clone()).expect("cal2's key");
    let (out, _) = app.drag(DragRequest::Out { kind: DragKind::Events, keys: vec![key.clone()] }).await.expect("answered");
    let DragAnswer::Out { carried, .. } = out else { panic!("a drag: {out:?}") };

    // Hovering says what the drop does, from the store: the copy moves, though the time is the organiser's.
    let before = fake.settled_exactly().await;
    let (over, _) = app.drag(DragRequest::Over { carried: carried.clone(), onto: DropOnto::Calendar { calendar: other.clone() }, modifier: DragModifier::Plain }).await.expect("answered");
    assert!(matches!(&over, DragAnswer::Over { refused: false, words } if words.starts_with("Move ")), "{over:?}");
    assert_eq!(fake.settled_exactly().await - before, 0, "hovering asks nothing: {:#?}", fake.requests_after(before).await);

    let moved = app.calendar(CalendarRequest::Onto { carried, calendar: other, modifier: DragModifier::Plain }).await.expect("answer");
    assert!(matches!(&moved, CalendarAnswer::Done { said, undo: true, .. } if said.starts_with("Moved ")), "{moved:?}");
    let after = fake.settled_exactly().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), after - before, "{asked:#?}");
    assert_eq!(asked.len(), INVITATION_COPY_MOVED_REQUESTS, "{asked:#?}");
    assert_eq!(asked_of(&asked, &format!("PUT /api/calendar/v1/{OTHER}/events/sync")), 1, "{asked:#?}");
    assert_eq!(asked_of(&asked, &format!("PUT /api/calendar/v1/{}/events/sync", crate::calendar::CALENDAR)), 1, "{asked:#?}");
    process.quit();
}

/// Requests for [`an_invitations_own_copy_dragged_onto_another_calendar_asks_its_two_writes`]: the copy made in the
/// other calendar and deleted from the first, each one `PUT calendar/v1/{calendar}/events/sync`.
const INVITATION_COPY_MOVED_REQUESTS: usize = 2;

/// How many times `requests` holds a request whose method and path (no query) are `tail`.
fn asked_of(requests: &[String], tail: &str) -> usize {
    requests.iter().filter(|request| request.split('?').next().is_some_and(|at| at == tail)).count()
}

/// Requests for [`an_event_dropped_on_a_calendar_and_people_added_by_a_drop_ask_what_the_card_asks`]: an event copied to
/// another calendar of its account, one `PUT calendar/v1/{calendar}/events/sync`, whose answer the store keeps: nothing
/// read again.
const EVENT_COPIED_TO_A_CALENDAR_REQUESTS: usize = 1;

/// Requests for the same test's Add People once its hold is over: the address made canonical, the time zone's rules, the
/// address's keys, the invitation mailed (`POST mail/v4/messages/send/direct`) and the event written
/// (`PUT calendar/v1/{calendar}/events/sync`), whose answer the store keeps.
const PEOPLE_ADDED_REQUESTS: usize = 4 + 1;

/// The Mac's frame, the rest (MR2): a window put back where it was kept, Go To from
/// anywhere (the key's row, its press and its list with nothing in view), and what another app shares opened as a message
/// to write, ask Proton nothing beyond what the windows' own opening asks (the apps opened again at a plain start ask what
/// each app's opening asks, counted with its window): each reads the stores and `windows.json` alone, and a share is a
/// draft begun on this computer, asking what any composer's opening asks (the booking pages, once: 1, then 0) and nothing
/// more until it is sent (AGENTS.md, "Never more requests than the person's own use").
#[tokio::test(flavor = "multi_thread")]
async fn the_frames_rest_asks_nothing() {
    use cera_wire::composer::{ComposerOpening, ComposerRequest};
    use cera_wire::hello::App;
    use cera_wire::kept::KeptRequest;
    use cera_wire::messages::{GoTo, Value};
    use cera_wire::views::View;
    let (fake, _) = crate::remote::kept_inbox(&["m-0", "m-1"]).await;
    crate::remote::recounts_the_inbox(&fake).await;
    let mut process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = crate::remote::until(&mut inbox, |rows| crate::remote::messages(rows).len() == 2).await;
    let key = crate::remote::messages(&rows)[0].key.clone();
    fake.settled_exactly().await;

    for time in ["first", "again"] {
        let before = fake.settled_exactly().await;
        // Said where Mail is, and given back at its next opening; the list and its row selected from the store.
        mail.keep(KeptRequest::Mail { list: Some("all:inbox".into()), shown: Some(key.clone()) }).await.expect("said");
        let routes = mail.restore().await.expect("answered");
        assert_eq!(routes.len(), 2, "{time}: the place and its row: {routes:?}");
        // Go To's key recorded and taken away, pressed with none in front, and its list with nothing in view.
        mail.change(crate::mac_settings::change("go-to-key", None, Value::Text("⌃⌥J".into()))).await.expect("answered");
        let _ = process.asked().await;
        let _ = process.go_to_pressed(None);
        let listed = mail.go_to(GoTo::Open { here: "outside".into(), text: "inbox".into() }).await.expect("answered");
        assert!(crate::remote::listed(&listed).0.contains(&"Go to Inbox"), "{time}");
        mail.go_to(GoTo::Back).await.expect("answered");
        mail.change(crate::mac_settings::change("go-to-key", None, Value::Text(String::new()))).await.expect("answered");
        let _ = process.asked().await;
        // A share opened as a message to write, and thrown away.
        let request = ComposerRequest::Open { how: ComposerOpening::Share { title: "A page".into(), text: "Read this".into(), link: "https://example.org/".into() } };
        let (opened, _heard) = mail.composer(request, Vec::new()).await.expect("answered");
        let cera_wire::composer::ComposerAnswer::Opened { composer, .. } = opened else { panic!("{time}: not opened: {opened:?}") };
        // An @mention's rows and a recipient field's (each with the contact's photo or what the sender pictures keep for
        // the address, read from the stores and what is kept) and what Backspace leaves of a mention (the core's rule)
        // ask Proton nothing (D-0115, D-0147).
        let (rows, _) = mail.composer(ComposerRequest::Mention { composer, query: "a".into() }, Vec::new()).await.expect("answered");
        assert!(matches!(rows, cera_wire::composer::ComposerAnswer::Mentioning { .. }), "{time}: {rows:?}");
        let typed = ComposerRequest::Type { composer, field: cera_wire::composer::RecipientField::To, text: "a@example.com".into() };
        let (rows, _) = mail.composer(typed, Vec::new()).await.expect("answered");
        assert!(matches!(rows, cera_wire::composer::ComposerAnswer::Typed { .. }), "{time}: {rows:?}");
        let backspace = ComposerRequest::Backspace { text: "@Anna Berg".into(), link: Some("mailto:anna@example.com".into()) };
        let (kept, _) = mail.composer(backspace, Vec::new()).await.expect("answered");
        assert_eq!(kept, cera_wire::composer::ComposerAnswer::Kept { units: Some(5) }, "{time}");
        // Everything but the composer's own opening asks nothing; a composer reads the booking pages once, whatever opens
        // it (a share is a new message as New Message's is), and not again.
        let asked = fake.settled_exactly().await - before;
        let wanted = usize::from(time == "first");
        assert_eq!(asked, wanted, "{time}: the frame's rest asks what a composer's opening asks: {:#?}", fake.requests_after(before).await);
        if wanted == 1 {
            assert_eq!(fake.requests_after(before).await, ["GET /api/calendar/v1/booking"], "the composer's booking pages, read once");
        }
    }
    drop(inbox);
    process.quit();
}

/// An account Proton signed out, forgotten (`Core::forget_account`): its record, its files and its caches go, and
/// Proton is asked nothing, the first time or again: the session is Proton's to have ended, and the SDK's map of open
/// accounts, which lost the account with its session, tells no change (patch 0034), where it woke the feature flags to
/// ask the flags of no account a second time. The sign-out itself is counted as it happens, each request named
/// ([`SIGNED_OUT_REQUESTS`]): the SDK's logout after it is the SDK's background work (patch 0040), so no request of it
/// is waited for by name. The sign-out asks the same four requests on every run: a session Proton refused is no sign
/// that the network is gone (patch 0098), so the network monitor makes no check of its own (its session and ping),
/// which it made, or did not, as the refused call's error reached it before its task was ended or after (a run of
/// four or of six requests, six in about 14 runs of 15 under light load).
#[tokio::test(flavor = "multi_thread")]
async fn an_account_proton_signed_out_is_forgotten_asking_nothing() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in_counted().await;
    let user_id = account.user_id.clone();
    let mut signed_out = core.signed_out();
    let refused = |status: u16, code: u32| ResponseTemplate::new(status).set_body_json(json!({ "Code": code }));
    Mock::given(method("GET")).and(path("/api/core/v6/events/0")).respond_with(refused(401, 401)).with_priority(1).mount(fake.server()).await;
    Mock::given(method("POST")).and(path("/api/auth/v4/refresh")).respond_with(refused(422, 10013)).with_priority(1).mount(fake.server()).await;
    let before = fake.settled_exactly().await;
    let _ = account.catch_up(WAIT).await;
    tokio::time::timeout(WAIT, signed_out.next()).await.expect("told in time");
    drop(account);
    let out = fake.settled_count().await;
    let asked = fake.requests_after(before).await;
    assert_eq!(asked.len(), out - before, "{asked:#?}");
    assert_eq!(asked, SIGNED_OUT_REQUESTS, "the sign-out, each request: {asked:#?}");
    core.forget_account(&user_id).await.expect("forgotten");
    let forgotten = fake.settled_exactly().await;
    assert_eq!(forgotten - out, 0, "{:#?}", fake.requests_after(out).await);
    let _ = core.forget_account(&user_id).await;
    let again = fake.settled_exactly().await;
    assert_eq!(again - forgotten, 0, "{:#?}", fake.requests_after(forgotten).await);
    assert!(fake.requests("DELETE", "/auth/v4").await.is_empty(), "no session was ended: Proton had ended it");
}

/// The requests of [`an_account_proton_signed_out_is_forgotten_asking_nothing`]'s sign-out, in order: the core event
/// loop's poll, which Proton answers 401; the refresh of the session, which Proton refuses (422, 10013), so the account
/// is signed out; and the feature flags of no account, with their task's own session, which the SDK's logout of the
/// account wakes as it leaves no account open (patch 0040). The refused refresh is not taken for the network gone (patch
/// 0098), where it made the network monitor check, with a session of its own and a ping, when the call's error got
/// to the monitor before its task was ended.
const SIGNED_OUT_REQUESTS: [&str; 4] = [
    "GET /api/core/v6/events/0",
    "POST /api/auth/v4/refresh",
    "POST /api/auth/v4/sessions",
    "GET /api/feature/v2/frontend",
];

/// A body with two pictures on the web opened twice at once (its light and dark bodies, a conversation shown in two
/// windows), Block Email Trackers on: the tracker pass asks Proton's image proxy about each picture once (`DryRun=1`),
/// two requests, and again nothing, the message checked. The SDK started a pass for each opening, and the second asked
/// about every picture again before the first had written the message checked (ARCHITECTURE.md, "Using the SDK").
#[tokio::test(flavor = "multi_thread")]
async fn a_body_opened_twice_at_once_asks_about_its_pictures_once() {
    use cera_core::bodies::Showing;
    let pictures = ["https://pictures.example.com/a.png", "https://pictures.example.com/b.png"];
    let message = crate::bodies::message_with(&format!("<p>Look:</p><img src=\"{}\"><img src=\"{}\">", pictures[0], pictures[1]));
    // Proton's flag for the proxy being on is 2.
    let fake = crate::bodies::inbox_holding(&message, |settings| settings.image_proxy = 2).await;
    for picture in pictures {
        fake.proton.mock_proxy_img_dry_run(picture).await;
    }
    let (_core, account) = fake.sign_in_counted().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let mut again = Again::new(&fake);
    again
        // One pass: each picture asked about once.
        .flow("a body opened twice at once", pictures.len(), 0, || async {
            let (light, dark) = tokio::join!(account.open(id, Showing::default()), account.open(id, Showing::default()));
            light.expect("opened");
            dark.expect("opened");
        })
        .await;
    again.checked();
}

/// What `fake` has had since `before`, once the core's work is done ([`FakeProton::settled_count`]), each request's
/// method and path with no query: as many as the count says, so a count and its list are the same requests.
async fn asked_since(fake: &FakeProton, before: usize) -> (usize, Vec<String>) {
    let now = fake.settled_count().await;
    let asked: Vec<String> =
        fake.requests_after(before).await.into_iter().map(|request| request.split('?').next().unwrap_or_default().to_owned()).collect();
    assert_eq!(asked.len(), now - before, "{asked:#?}");
    (now, asked)
}

/// A composer opened from a `mailto:` link (package 3D) asks Proton for nothing of its own: the draft is made in the
/// store, filled from the link and read back as the composer reads it, and Proton hears of the message only when the
/// person saves or sends it. The one thing asked is what typing the same addresses into the composer asks: each
/// recipient's keys, once ([`A_RECIPIENT_LOOKED_UP`]), so three addresses are three requests, and a link with no
/// address, or only text, none.
#[tokio::test(flavor = "multi_thread")]
async fn a_composer_opened_from_a_mailto_link_asks_for_nothing_but_its_addresses_keys() {
    use mail_core_api::services::proton::GetKeysAllResponse;
    use mail_core_common::test_utils::addresses_public::testdata_address_keys_other_user;
    let fake = FakeProton::new().await;
    for email in ["a@example.com", "b@example.com", "c@example.com"] {
        let mut outside: GetKeysAllResponse = testdata_address_keys_other_user();
        outside.address_keys.keys.clear();
        outside.address_keys.signed_key_list = None;
        outside.proton_mx = false;
        fake.proton.mock_get_keys_all(email, outside).await;
    }
    let (_core, account) = fake.sign_in().await;
    let before = fake.settled_count().await;
    let draft_for = |uri: &'static str| {
        let account = &account;
        async move {
            let link = cera_core::outside::mailto(uri).expect("a link");
            let draft = account.new_draft_from_link(&link).await.expect("a draft");
            let _ = (draft.fields().await.expect("fields"), draft.sender().await.expect("sender"));
            for field in cera_core::recipients::Field::ALL {
                let _ = draft.tokens(field).await.expect("tokens");
            }
            draft
        }
    };
    // No address: nothing, however much text.
    let text = draft_for("mailto:?subject=Hi&body=Line%20one%0ALine%20two").await;
    let (now, asked) = asked_since(&fake, before).await;
    assert!(asked.is_empty(), "a link with no address: {asked:#?}");
    text.discard().await.expect("discarded").done(WAIT).await.expect("done");
    assert_eq!(fake.settled_count().await - now, 0, "a draft never saved, discarded: nothing");
    // Three addresses in To and Cc: each one's keys, once.
    let before = fake.settled_count().await;
    let people = draft_for("mailto:a@example.com,b@example.com?cc=c@example.com&subject=Hi&body=Text").await;
    let (_, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, [A_RECIPIENT_LOOKED_UP; 3], "three addresses, each looked up once");
    people.discard().await.expect("discarded").done(WAIT).await.expect("done");
}

/// What any composer's opening asks once in a process: the booking pages, for Insert's Booking Link.
const A_COMPOSERS_BOOKING_PAGES: &str = "GET /api/calendar/v1/booking";

/// The one request a new recipient asks, `GET core/v4/keys/all` for its address: whether it can be written to and how
/// mail to it goes (its lock) both read from the one answer (patch 0039; the SDK asked it twice, once for each).
const A_RECIPIENT_LOOKED_UP: &str = "GET /api/core/v4/keys/all";

/// Email Attendees…: whom it writes to read from the store, asking nothing, and the new message to them with the
/// event's title as its subject asks exactly what a new message to the same people asks: each address's keys once
/// ([`A_RECIPIENT_LOOKED_UP`]), the person's own address none; the subject asks nothing until the draft is saved.
#[tokio::test(flavor = "multi_thread")]
async fn email_attendees_asks_what_a_new_message_to_them_asks() {
    use cera_core::calendar::attendee_addresses;
    use cera_core::calendar::Attendee;
    use cera_core::invitations::Person;
    use cera_core::recipients::{Address, Field, Wanted};
    use mail_core_common::test_utils::addresses_public::TEST_OTHER_USER_EMAIL;
    for with_subject in [false, true] {
        let fake = FakeProton::new().await;
        let (_core, account) = fake.sign_in().await;
        let me = mail_common::test_utils::message_body::message_body_test_addresses()[0].email.clone();
        let person = |email: &str| Person { name: None, email: email.to_owned() };
        let attendees = [Attendee { person: person(&me), answer: None }, Attendee { person: person("someone@example.com"), answer: None }];

        let before = fake.settled_count().await;
        let own = account.own_addresses().await.expect("own addresses");
        let to = attendee_addresses(Some(&person(TEST_OTHER_USER_EMAIL)), &attendees, &own);
        let (before, asked) = asked_since(&fake, before).await;
        assert!(asked.is_empty(), "whom Email Attendees writes to, from the store: {asked:#?}");
        assert_eq!(to, [TEST_OTHER_USER_EMAIL, "someone@example.com"], "the organiser and the attendees, never the person");

        let draft = account.new_draft().await.expect("a draft");
        let wanted: Vec<Wanted> = to.iter().map(|email| Wanted::Person(Address { name: String::new(), email: email.clone() })).collect();
        draft.set_recipients(Field::To, &wanted).await.expect("set");
        if with_subject {
            draft.set_subject("Lunch on Friday").await.expect("the subject");
            assert_eq!(draft.fields().await.expect("its fields").subject, "Lunch on Friday");
        }
        let (_, asked) = asked_since(&fake, before).await;
        assert_eq!(asked, [A_RECIPIENT_LOOKED_UP; 2], "with the subject {with_subject}: the two addresses, each once: {:#?}", fake.requests_after(before).await);
    }
}

/// Forward as Attachment on the Mac (`ComposerOpening::Reply` with `forward-as-attachment`): the composer opens on a new
/// message with the message attached as an `.eml`, asking what any composer's opening asks (the booking pages, once per
/// process) and nothing more: the message's body is the store's (filled for content search as the account opened, its
/// one `GET mail/v4/messages/{id}` in all, which the fake holds it to), and the new message waits for its first save.
/// Forwarded again, nothing at all; closed with nothing written, it is thrown away with nothing sent.
#[tokio::test(flavor = "multi_thread")]
async fn forward_as_attachment_on_the_mac_asks_what_a_composer_asks_and_nothing_more() {
    use cera_wire::composer::{ComposerAnswer, ComposerOpening, ComposerRequest, Written};
    use cera_wire::hello::App;
    use mail_common::test_utils::message_body::TEST_USER_ID;
    let mut message = mail_common::test_utils::message_body::message_body_test_message_simple();
    message.metadata.id = "forwarded-1".into();
    message.metadata.subject = "Budget for 2027".to_owned();
    let fake = crate::mail::one_in_the_inbox(&message).await;
    let (core, account) = fake.sign_in().await;
    let id = account.inbox(10, crate::mail::WAIT).await.expect("the inbox")[0].id;
    fake.settled_count().await;
    drop((account, core));
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    let body = format!("/mail/v4/messages/{}", message.metadata.id);
    assert_eq!(fake.requests("GET", &body).await.len(), 1, "the body, filled as the account opened");
    for (time, wanted) in [("the first time", vec![A_COMPOSERS_BOOKING_PAGES]), ("again", vec![])] {
        let before = fake.settled_count().await;
        let how = ComposerOpening::Reply { account: TEST_USER_ID.to_owned(), id, how: "forward-as-attachment".into() };
        let (opened, _) = mail.composer(ComposerRequest::Open { how }, Vec::new()).await.expect("answered");
        let ComposerAnswer::Opened { composer, state, lines } = opened else { panic!("not opened: {opened:?}") };
        assert_eq!(state.subject, "Fw: Budget for 2027");
        assert_eq!(state.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["Budget for 2027.eml"], "{:?}", state.files);
        let (_, asked) = asked_since(&fake, before).await;
        assert_eq!(asked, wanted, "{time}");
        let before = fake.settled_count().await;
        let written = Written { subject: state.subject.clone(), lines };
        let (closed, _) = mail.composer(ComposerRequest::Close { composer, written, quiet: false }, Vec::new()).await.expect("answered");
        assert_eq!(closed, ComposerAnswer::Gone, "{time}");
        let (_, asked) = asked_since(&fake, before).await;
        assert!(asked.is_empty(), "closed with nothing written, {time}: {asked:#?}");
    }
    process.quit();
}

/// Delete Forever… on the Mac (FM1): the app asks the core's question first (`MenuItem::confirm`, asking nothing), then
/// sends the command on the row, here one message of a conversation in Trash from its own "…" menu, whose row no list
/// shows: the core reads the place from the store and deletes it, one request (`PUT mail/v4/messages/delete`, as
/// Proton's web app's `usePermanentDelete`), that message alone; the same command again, with the message gone, asks
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn delete_forever_on_the_mac_asks_one_delete_and_again_nothing() {
    use cera_core::actions::Act;
    use cera_core::places::Kind;
    use cera_wire::hello::App;
    use cera_wire::messages::{Command, Outcome};
    use mail_common::test_utils::message_body::TEST_USER_ID;
    let (fake, _conversation, messages) = crate::threads::conversation_of_three_labelled(Vec::new()).await;
    for at in ["label", "delete"] {
        Mock::given(method("PUT"))
            .and(path(format!("/api/mail/v4/messages/{at}")))
            .respond_with(|request: &wiremock::Request| {
                let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
                let responses: Vec<serde_json::Value> =
                    body["IDs"].as_array().cloned().unwrap_or_default().into_iter().map(|id| json!({ "ID": id, "Response": { "Code": 1000 } })).collect();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses, "UndoToken": null }))
            })
            .mount(fake.server())
            .await;
    }
    let (trash, one) = {
        let (core, account) = fake.sign_in().await;
        let id = account.threads(10, WAIT).await.expect("the threads")[0].id;
        let one = account.thread(id).await.expect("the conversation")[1].id;
        let trash = crate::sender::place_id(&account, Kind::Trash).await;
        account.act(Act::MoveTo(trash), &[one]).await.expect("trashed").done(WAIT).await.expect("Proton has it");
        fake.settled_count().await;
        drop((account, core));
        (trash, one)
    };
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    let command = Command { name: "delete-forever".into(), rows: vec![format!("{TEST_USER_ID}/{trash}/m{one}")], ..Command::default() };
    for (time, wanted) in [("the first time", vec!["PUT /api/mail/v4/messages/delete"]), ("again", vec![])] {
        let before = fake.settled_count().await;
        let (_, outcome) = mail.command(command.clone()).await.expect("answered");
        assert!(matches!(outcome, Outcome::Done { .. }), "{time}: {outcome:?}");
        let (_, asked) = asked_since(&fake, before).await;
        assert_eq!(asked, wanted, "{time}");
    }
    let deleted = fake.requests("PUT", "/mail/v4/messages/delete").await;
    let body: serde_json::Value = serde_json::from_slice(&deleted[0].body).expect("a body");
    assert_eq!(body["IDs"], json!([messages[1].metadata.id.to_string()]), "that message alone");
    process.quit();
}

/// The person inspector's Recent Mail and Upcoming Events in Mail's window (FM1, `ReadingRequest::PersonLists`): read
/// from every open account's store, as the Contacts card reads them, asking Proton nothing, the first time or again.
#[tokio::test(flavor = "multi_thread")]
async fn the_person_inspectors_lists_ask_nothing() {
    use cera_wire::hello::App;
    use cera_wire::messages::{ReadingAnswer, ReadingRequest};
    use cera_wire::views::View;
    let (fake, key, _) = crate::guard::conversation_kept(1, false, false).await;
    let process = crate::remote::process(&fake).await;
    let (app, _events) = crate::remote::app(&process, App::Mail).await;
    let mut opened = app.open(View::Conversation { key, whole: false }).await.expect("open");
    let rows = crate::remote::until(&mut opened, |rows| crate::remote::cards(rows).len() == 1).await;
    let card = crate::remote::cards(&rows)[0].clone();
    let view = opened.view();
    crate::guard::bodies_read(&app, view, &[card.id]).await;
    let address = card.people[0].address.clone();
    for time in ["the first time", "again"] {
        let before = fake.settled_count().await;
        let (answer, _) = app.reading(ReadingRequest::PersonLists { view, message: card.id, address: address.clone() }).await.expect("the lists");
        let ReadingAnswer::PersonLists { rows } = answer else { panic!("{time}: {answer:?}") };
        let sections: Vec<&str> = rows.iter().map(|row| row.section.as_str()).collect();
        assert!(sections.contains(&cera_core::person_lists::RECENT_MAIL) && sections.contains(&cera_core::person_lists::UPCOMING_EVENTS), "{time}: {rows:?}");
        let (_, asked) = asked_since(&fake, before).await;
        assert!(asked.is_empty(), "{time}: {asked:#?}");
    }
    drop(opened);
    process.quit();
}

/// Request Read Receipt on the Mac's composer (FM1, `ComposerRequest::ReadReceipt`): the menu's check item follows the
/// draft's flag, and choosing it asks Proton nothing (the draft's next save carries it, as
/// [`a_read_receipt_asked_for_goes_with_the_drafts_next_save_and_is_read_back`] counts).
#[tokio::test(flavor = "multi_thread")]
async fn request_read_receipt_on_the_mac_asks_nothing_of_its_own() {
    use cera_client::ComposerHeard;
    use cera_wire::composer::{ComposerAnswer, ComposerOpening, ComposerRequest};
    use cera_wire::hello::App;
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = crate::remote::process(&fake).await;
    let (mail, _events) = crate::remote::app(&process, App::Mail).await;
    let (opened, heard) = mail.composer(ComposerRequest::Open { how: ComposerOpening::New { account: None, to: Vec::new(), subject: String::new() } }, Vec::new()).await.expect("answered");
    let ComposerAnswer::Opened { composer, state, .. } = opened else { panic!("not opened: {opened:?}") };
    let mut heard = heard.expect("its events");
    let receipt = |menu: &[cera_wire::composer::ComposerOffer]| menu.iter().find(|offer| offer.act == "read-receipt").map(|offer| offer.checked);
    assert_eq!(receipt(&state.menu), Some(false), "offered, off as a draft begins: {:?}", state.menu);
    let before = fake.settled_count().await;
    let (chosen, _) = mail.composer(ComposerRequest::ReadReceipt { composer, on: true }, Vec::new()).await.expect("answered");
    assert_eq!(chosen, ComposerAnswer::Done);
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(ComposerHeard::State(state)) = heard.next().await
                && receipt(&state.menu) == Some(true)
            {
                return;
            }
        }
    })
    .await
    .expect("the check shown");
    let (_, asked) = asked_since(&fake, before).await;
    assert!(asked.is_empty(), "choosing it asks nothing: {asked:#?}");
    process.quit();
}

/// Send Read Receipt (D-0058, `cera_core::read_receipt`): a message whose sender asks for a read receipt
/// (`Disposition-Notification-To`) shows the notice with Send Read Receipt, read from the store (the body fetched ahead
/// as the newest unread mail), asking nothing, the first time or again; pressing it is one request, `POST mail/v4/messages/{ID}/receipt`, as
/// Proton's web app sends it, after which the notice says it is sent, and a second press asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn send_read_receipt_asks_one_request_and_its_notice_nothing() {
    use cera_core::bodies::{Notice, Showing};
    let mut message = crate::bodies::message_with("<p>Did you get this?</p>");
    message.body.parsed_headers.insert("Disposition-Notification-To".into(), json!("Ann <ann@example.com>"));
    let remote = message.metadata.id.to_string();
    let fake = crate::bodies::inbox_holding(&message, |_| {}).await;
    Mock::given(method("POST"))
        .and(path(format!("/api/mail/v4/messages/{remote}/receipt")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in_counted().await;
    let id = account.inbox(10, WAIT).await.expect("the inbox")[0].id;
    let receipt = |notices: &[Notice]| notices.iter().find_map(|notice| match notice {
        Notice::ReadReceipt { sent } => Some(*sent),
        _ => None,
    });
    let mut again = Again::new(&fake);
    again
        .flow("the body with its read receipt notice", 0, 0, || async {
            let opened = account.open(id, Showing::default()).await.expect("opened");
            assert_eq!(receipt(&opened.notices), Some(false), "{:?}", opened.notices);
        })
        .await;
    again
        .flow("Send Read Receipt", 1, 0, || async {
            account.send_read_receipt(id).await.expect("sent");
            let opened = account.open(id, Showing::default()).await.expect("opened");
            assert_eq!(receipt(&opened.notices), Some(true), "{:?}", opened.notices);
        })
        .await;
    again.checked();
    assert_eq!(fake.requests("POST", &format!("/mail/v4/messages/{remote}/receipt")).await.len(), 1, "one receipt");
}

/// A message sent, shown in its conversation at once (DESIGN.md, "The composer", Sending): the store has it as a
/// message, no longer a draft, as soon as the send is queued, and its body opens from what the composer wrote. As
/// Proton's web app keeps the send's own answer, nothing is asked beyond the send itself, the first time or again.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_shows_in_its_conversation_with_nothing_more_asked() {
    use crate::mail::{OUTSIDE, mock_draft, mock_sent, no_keys};
    use cera_core::bodies::Showing;
    use cera_core::composer::Document;
    use cera_core::drafts::DraftFields;
    use cera_core::threads::Stored;
    let fake = FakeProton::new().await;
    let draft = mock_draft(&fake, OUTSIDE, no_keys()).await;
    mock_sent(&fake, &draft, 0).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");
    let fields = DraftFields {
        to: vec![OUTSIDE.to_owned()],
        subject: "Hello".to_owned(),
        body: Document::from_text("Sent from the test."),
        ..Default::default()
    };
    let mut sending = open.send_now(&fields).await.expect("queued");
    let id = sending.id();
    // While it goes: a message of its conversation, not a draft.
    let Stored::Messages(going) = account.stored_thread(id, false).await.expect("its thread") else { panic!("gone") };
    assert!(going.iter().any(|row| row.id == id && !row.draft), "on its way, a message: {going:?}");
    let started = tokio::time::Instant::now();
    let sent = loop {
        if let Some(outcome) = sending.outcome(std::time::Duration::from_secs(1)).await {
            break outcome.expect("sent");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "no outcome in a minute");
    };

    let before = fake.settled_count().await;
    let Stored::Messages(shown) = account.stored_thread(sent.id, false).await.expect("its thread") else { panic!("gone") };
    assert!(shown.iter().any(|row| row.id == sent.id && !row.draft), "sent, a message: {shown:?}");
    let opened = account.open(sent.id, Showing::default()).await.expect("its body");
    assert!(opened.html.contains("Sent from the test."), "{}", opened.html);
    let (before, asked) = asked_since(&fake, before).await;
    assert!(asked.is_empty(), "a message sent, shown in its conversation: {asked:#?}");
    account.open(sent.id, Showing::default()).await.expect("its body again");
    let (_, asked) = asked_since(&fake, before).await;
    assert!(asked.is_empty(), "and again: {asked:#?}");
}

/// A draft thrown away (the composer's Discard, once its toast's Undo has gone): one request, Proton's delete
/// (`PUT mail/v4/messages/delete`). What the composer had written since its last save, kept for Undo, asks nothing. A
/// draft never saved, nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_discarded_asks_proton_once() {
    let fake = FakeProton::new().await;
    let draft = crate::drafts::proton_saves(&fake, "Notes").await;
    let id = draft.metadata.id.to_string();
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/messages/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Code": 1000, "Responses": [{"ID": id, "Response": {"Code": 1000}}]})))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");
    open.save(&crate::drafts::written("Notes")).await.expect("queued").done(WAIT).await.expect("saved");

    let before = fake.settled_count().await;
    open.write_fields_unsaved(&crate::drafts::written("Notes, and more")).await.expect("written here");
    open.discard().await.expect("queued").done(WAIT).await.expect("Proton dropped it");
    let (_, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, ["PUT /api/mail/v4/messages/delete"], "a draft discarded: Proton's delete");

    let never_saved = account.new_draft().await.expect("a draft");
    let before = fake.settled_count().await;
    never_saved.discard().await.expect("queued").done(WAIT).await.expect("gone");
    let (_, asked) = asked_since(&fake, before).await;
    assert!(asked.is_empty(), "a draft never saved, discarded: {asked:#?}");
}

/// The composer's Escape with nothing added (D-0066), the footer a new message begins with (D-0056) and an @mention
/// (D-0065), each the first time and again:
/// - a new message and a reply with nothing added, closed by Escape (`window::escape`): the footer read from the store
///   as the draft opens, nothing asked; the reply's recipient looked up as any recipient is ([`A_RECIPIENT_LOOKED_UP`])
///   the first time, and the draft thrown away with nothing sent, since Proton never had it;
/// - a new message written, saved (`POST mail/v4/messages`), emptied again and closed by Escape: Proton's delete, one
///   request (`PUT mail/v4/messages/delete`), as a draft discarded (once: a draft is deleted once);
/// - an @mention's list: the people read from the store, nothing asked; the person it puts in To looked up once, and
///   taken out and put back on the same draft (Backspace, then Undo), nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn escape_on_an_empty_composer_the_footer_and_a_mention_ask_what_closing_and_a_token_ask() {
    use cera_core::composer::window::{self, Escape};
    use cera_core::recipients::typing::Completion;
    use cera_core::recipients::{Address, Field, Wanted};
    use cera_core::sending::Reply;
    use mail_api::services::proton::response_data::MessageFlags;
    let mut message = mail_common::test_utils::message_body::message_body_test_message_simple();
    // Another ID than the draft Proton saves below, which is the same test message.
    message.metadata.id = "received-1".into();
    message.metadata.flags = MessageFlags::RECEIVED;
    message.metadata.sender.address = crate::mail::OUTSIDE.into();
    message.body.reply_to.address = crate::mail::OUTSIDE.into();
    let fake = crate::mail::one_in_the_inbox(&message).await;
    fake.proton.core_test_context().mock_get_keys_all(crate::mail::OUTSIDE, crate::mail::no_keys()).await;
    const MENTIONED: &str = "mentioned@example.com";
    fake.proton.core_test_context().mock_get_keys_all(MENTIONED, crate::mail::no_keys()).await;
    let draft = crate::drafts::proton_saves(&fake, "Notes").await;
    let id = draft.metadata.id.to_string();
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/messages/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"Code": 1000, "Responses": [{"ID": id, "Response": {"Code": 1000}}]})))
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let received = account.inbox(10, WAIT).await.expect("the inbox")[0].id;

    for time in ["the first time", "again"] {
        // A new message, nothing added: Escape closes it and throws it away.
        let before = fake.settled_count().await;
        let new = account.new_draft().await.expect("a new message");
        let fields = new.fields().await.expect("its fields, the footer among them");
        let empty = window::nothing_written(&fields, Some(&fields), &[], &[], 0);
        assert_eq!(window::escape(true, true, empty), Escape::Close, "{time}");
        new.discard().await.expect("queued").done(WAIT).await.expect("gone");
        let (_, asked) = asked_since(&fake, before).await;
        assert!(asked.is_empty(), "a new message closed empty, {time}: {asked:#?}");

        // A reply in the conversation, nothing added: Escape closes it, no draft left.
        let before = fake.settled_count().await;
        let reply = account.reply_draft(received, Reply::Sender).await.unwrap_or_else(|error| panic!("a reply, {time}: {error:?}"));
        let fields = reply.fields().await.expect("its fields");
        for field in Field::ALL {
            let _ = reply.tokens(field).await.expect("tokens");
        }
        assert_eq!(window::escape(false, true, window::nothing_written(&fields, Some(&fields), &[], &[], 0)), Escape::CloseReply);
        // The recipient's check, which the reply began as it opened, ends before the reply closes.
        fake.settled_exactly().await;
        reply.discard().await.expect("queued").done(WAIT).await.expect("gone");
        let (_, asked) = asked_since(&fake, before).await;
        let wanted: &[&str] = if time == "again" { &[] } else { &[A_RECIPIENT_LOOKED_UP] };
        assert_eq!(asked, wanted, "a reply closed empty, {time}");
    }

    // Written, saved, emptied: Escape deletes it at Proton, once. (After the replies: the draft Proton saves here is the
    // test's message, in the received one's conversation. Once: Proton's fake saves one draft.)
    let written = account.new_draft().await.expect("a new message");
    let initial = written.fields().await.expect("its fields");
    written.save(&crate::drafts::written("Notes")).await.expect("queued").done(WAIT).await.expect("saved");
    written.write_fields_unsaved(&initial).await.expect("emptied");
    let before = fake.settled_count().await;
    assert!(window::nothing_written(&initial, Some(&initial), &[], &[], 0));
    written.discard().await.expect("queued").done(WAIT).await.expect("Proton dropped it");
    let (_, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, ["PUT /api/mail/v4/messages/delete"], "a saved draft emptied and closed");

    // An @mention: its list from the store; the person it puts in To, looked up once.
    let mention = account.new_draft().await.expect("a new message");
    for time in ["the first time", "again"] {
        let before = fake.settled_count().await;
        let completion = Completion::new(account.recipient_suggestions().await.expect("the people"));
        let _ = cera_core::mentions::choices(&completion, "men", &[(Field::To, Vec::new())]);
        let person = Wanted::Person(Address { name: "Someone".into(), email: MENTIONED.into() });
        mention.set_recipients(Field::To, &[person]).await.expect("in To");
        let _ = mention.tokens(Field::To).await.expect("tokens");
        let (_, asked) = asked_since(&fake, before).await;
        let wanted: &[&str] = if time == "again" { &[] } else { &[A_RECIPIENT_LOOKED_UP] };
        assert_eq!(asked, wanted, "a mention's list and its token, {time}");
        mention.set_recipients(Field::To, &[]).await.expect("out of To");
    }
    mention.discard().await.expect("queued").done(WAIT).await.expect("gone");
}

/// A draft moved to Trash from Drafts (the Delete key, Move to Trash): one request, Proton's move to Trash
/// (`PUT mail/v4/messages/label`). Undo is the SDK's take back of any move: Trash's label taken off
/// (`PUT mail/v4/messages/unlabel`) and Drafts' put back (`PUT mail/v4/messages/label`), two.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_moved_to_trash_and_back_asks_each_move() {
    use cera_core::actions::Act;
    use cera_core::places::Kind;
    use mail_common::datatypes::SystemLabelId as _;
    use mail_core_api::services::proton::LabelId;
    let fake = FakeProton::new().await;
    let draft = crate::drafts::proton_saves(&fake, "Notes").await;
    let id = draft.metadata.id.clone();
    fake.proton.mock_label_messages(&LabelId::trash(), vec![id.clone()]).await;
    fake.proton.mock_unlabel_messages(&LabelId::trash(), vec![id.clone()], vec![]).await;
    fake.proton.mock_label_messages(&LabelId::drafts(), vec![id.clone()]).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");
    open.save(&crate::drafts::written("Notes")).await.expect("queued").done(WAIT).await.expect("saved");
    let local = open.id().await.expect("its ID");
    let trash = crate::sender::place_id(&account, Kind::Trash).await;

    let before = fake.settled_count().await;
    let mut moved = account.act(Act::MoveTo(trash), &[local]).await.expect("moved");
    let back = moved.take_back().expect("a move can be taken back");
    moved.done(WAIT).await.expect("Proton has it");
    let (_, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, ["PUT /api/mail/v4/messages/label"], "a draft moved to Trash");

    let before = fake.settled_count().await;
    account.undoable(&back).await.expect("still in Trash");
    account.take_back(back).await.expect("taken back");
    let (_, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, ["PUT /api/mail/v4/messages/unlabel", "PUT /api/mail/v4/messages/label"], "the move undone");
}

/// Request Read Receipt (patch 0041): choosing it asks nothing; the draft's next save carries it, one request, the
/// save itself (`PUT mail/v4/messages/{id}`, its `Flags` 65536, `RECEIPT_REQUEST`), and taking it off the same
/// with none. Opened again, the draft reads the flag back from the message as Proton keeps it, asking nothing more
/// than opening a draft asks: its message (`GET mail/v4/messages/{id}`) and its recipient's keys
/// ([`A_RECIPIENT_LOOKED_UP`]).
#[tokio::test(flavor = "multi_thread")]
async fn a_read_receipt_asked_for_goes_with_the_drafts_next_save_and_is_read_back() {
    let fake = FakeProton::new().await;
    let draft = crate::drafts::proton_saves(&fake, "Receipt").await;
    let id = draft.metadata.id.to_string();
    // Proton keeps the flags it was sent: its answer to a change carries them.
    let answer = serde_json::to_value(&draft).expect("JSON");
    Mock::given(method("PUT"))
        .and(path(format!("/api/mail/v4/messages/{id}")))
        .respond_with(move |request: &wiremock::Request| {
            let sent: serde_json::Value = request.body_json().expect("JSON");
            let mut answer = answer.clone();
            answer["Flags"] = json!(answer["Flags"].as_u64().unwrap_or_default() & !65536 | sent["Message"]["Flags"].as_u64().unwrap_or_default());
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Message": answer }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let mut kept = draft.clone();
    kept.metadata.flags |= mail_api::services::proton::response_data::MessageFlags::RECEIPT_REQUEST;
    fake.proton.mock_get_message(&draft.metadata.id, kept).await;
    let (_core, account) = fake.sign_in().await;
    let open = account.new_draft().await.expect("a draft");
    let fields = crate::drafts::written("Receipt");
    open.save(&fields).await.expect("queued").done(WAIT).await.expect("saved");
    assert!(!open.requests_read_receipt().await.expect("its flag"), "none asked for as a draft begins");

    let before = fake.settled_count().await;
    open.request_read_receipt(true).await.expect("chosen");
    let (before, asked) = asked_since(&fake, before).await;
    assert!(asked.is_empty(), "choosing it asks nothing: {asked:#?}");
    open.save(&fields).await.expect("queued").done(WAIT).await.expect("saved");
    let (_, asked) = asked_since(&fake, before).await;
    let saved = format!("PUT /api/mail/v4/messages/{id}");
    assert_eq!(asked, [saved.as_str()], "the save carries it");
    let sent = fake.requests("PUT", &format!("/mail/v4/messages/{id}")).await;
    let last = sent.last().expect("a save").body_json::<serde_json::Value>().expect("JSON");
    assert_eq!((&last["Message"]["Flags"], &last["Message"]["DraftFlags"]), (&json!(65536), &json!(65536)), "RECEIPT_REQUEST");

    let local = open.id().await.expect("its ID");
    drop(open);
    let before = fake.settled_count().await;
    let again = account.open_draft(local).await.expect("opened again");
    assert!(again.requests_read_receipt().await.expect("its flag"), "read back from the message");
    let (before, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, [format!("GET /api/mail/v4/messages/{id}"), A_RECIPIENT_LOOKED_UP.to_owned()], "a draft opened asks for its message and its recipient's keys, as any does");

    again.request_read_receipt(false).await.expect("taken off");
    let fields = again.fields().await.expect("its fields");
    again.save(&fields).await.expect("queued").done(WAIT).await.expect("saved");
    let (_, asked) = asked_since(&fake, before).await;
    assert_eq!(asked, [saved.as_str()], "taken off, the save again");
    let sent = fake.requests("PUT", &format!("/mail/v4/messages/{id}")).await;
    let last = sent.last().expect("a save").body_json::<serde_json::Value>().expect("JSON");
    assert_eq!((&last["Message"]["Flags"], &last["Message"]["DraftFlags"]), (&json!(0), &json!(0)));
}

/// The Calendar app's first look over the wire, two calendars (the sidebar's list and settings, the week shown and the
/// mini month's six weeks), opened in two apps: what the fake Proton has had of it, each request, and no more than
/// GNOME's window asks for the same through the core's own calls.
const CALENDAR_APP_FIRST_LOOK: usize = 14;
/// Stepping quickly through twelve weeks, then through six months (each step a view of its own, the one before
/// closed, as the Mac's toolbar makes them, sent back to back): the days stopped on (each step reads its period and
/// mini month), each calendar's four kinds of event once for each run, as GNOME's window is held to, never the days
/// passed.
const CALENDAR_APP_STEPPED: usize = 16;
/// Stepped back over them: the days it stops on that the first run passed (a step's read is cut short once the next
/// comes, `calendar::while_wanted`): the first month and the first week, 8 requests each (each calendar's four kinds
/// of event for two calendars), since a period stepped back to shows its events, never an empty period.
const CALENDAR_APP_STEPPED_BACK: usize = 16;

#[tokio::test(flavor = "multi_thread")]
async fn the_calendar_apps_window_asks_what_gnomes_asks_and_its_steps_checks_and_search_ask_only_for_days_unread() {
    use cera_wire::calendar::{CalendarView, MonthRoom};
    use cera_wire::hello::App;
    use cera_wire::messages::Command;
    use cera_wire::views::{Rows, View};
    use jiff::ToSpan as _;
    let zone = jiff::tz::TimeZone::system();
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
    // GNOME's look through the core's own calls: the list, the settings, the mini month around today.
    let own = {
        let fake = crate::calendar::calendar().await;
        crate::guard::two_calendars_listed(&fake).await;
        let (_core, account) = fake.sign_in().await;
        let before = fake.settled_exactly().await;
        let calendars = account.calendars().await.expect("the list");
        account.calendar_settings().await.expect("the settings");
        let week_start = account.week_start().await.unwrap_or(jiff::civil::Weekday::Monday);
        let mini = cera_calendar::view::mini_month(today, week_start);
        let from = mini.first.to_zoned(zone.clone()).expect("the first day");
        let to = mini.last().tomorrow().expect("a day").to_zoned(zone.clone()).expect("the day after");
        account.period(&calendars, &from, &to).await.expect("the first read");
        fake.settled_exactly().await - before
    };

    // The one event is today's, so Search Events finds it among the days the store holds on any day the test runs.
    let fake = crate::remote::kept_calendars_holding(crate::calendar::fields_on("Lab review", today, 10, 11)).await;
    let process = crate::remote::process(&fake).await;
    let started = fake.settled_exactly().await;
    let period = |view: CalendarView, date: jiff::civil::Date| View::CalendarPeriod { view, date: date.to_string(), mini: date.to_string(), hour: 48, month: MonthRoom { room: 100, bar: 22, dot: 16 }, font: Default::default(), first: None, lead: 0 };
    let read = |rows: &Rows| matches!(rows, Rows::CalendarPeriod(rows) if rows.iter().any(|row| row.kind == "head" && !row.states.iter().any(|state| state == "loading")));
    let look = || async {
        let mut apps = Vec::new();
        for _ in 0..2 {
            let (app, _) = crate::remote::app(&process, App::Calendar).await;
            let mut sidebar = app.open(View::CalendarSidebar).await.expect("open");
            crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().filter(|row| row.kind == "calendar").count() == 2)).await;
            let mut week = app.open(period(CalendarView::Week, today)).await.expect("open");
            crate::remote::until(&mut week, read).await;
            apps.push((app, sidebar, week));
        }
        apps
    };
    let apps = look().await;
    let looked = fake.settled_exactly().await;
    drop(apps);
    let apps = look().await;
    let again = fake.settled_exactly().await - looked;
    eprintln!("GNOME's first look through the core's calls: {own} requests");
    assert_eq!(looked - started, CALENDAR_APP_FIRST_LOOK, "the first look: {:#?}", fake.requests_after(started).await);
    assert_eq!(again, 0, "the look again: {:#?}", fake.requests_after(looked).await);
    assert!(looked - started <= own, "the Calendar app asked {} times, GNOME's look {own}", looked - started);

    // Steps: each a view of its own, the one before closed once the next is open, as a held key makes them. They are
    // sent back to back, so the core's settle is the only clock: a pause of the test's own on a loaded machine would
    // be a slow step, which rightly asks for its days. Each run starts from a period already read, shown read first,
    // as the person looks at one and then holds the key: the first step after a pause asks at once (`Steps::settle`),
    // so a run started cold would ask for the period it first passes, or not, as its read and the next step race.
    let (app, _, _) = &apps[0];
    let walk = |view: CalendarView, from: jiff::civil::Date, dates: Vec<jiff::civil::Date>| async move {
        let mut open = app.open(period(view, from)).await.expect("open");
        crate::remote::until(&mut open, read).await;
        for date in dates {
            let next = app.open(period(view, date)).await.expect("open");
            drop(std::mem::replace(&mut open, next));
        }
        crate::remote::until(&mut open, read).await;
    };
    // Away from today, so the count is the same on any day: from the first of the month after next (whose six weeks
    // share no day with the first look's mini month), twelve weeks; then six months from two months past the last
    // week's (whose six weeks share none with it). Each period stopped on is then six weeks the store lacks whole: one
    // part a calendar, its four kinds, 8 requests for the two calendars.
    let anchor = today.first_of_month().checked_add(2.months()).expect("two months on");
    let weeks: Vec<_> = (0..12).map(|at| anchor.checked_add((7 * at).days()).expect("a week on")).collect();
    let months: Vec<_> = (4..=9).map(|at| anchor.checked_add(at.months()).expect("a month on")).collect();
    let (last_week, last_month) = (*weeks.last().expect("a week"), *months.last().expect("a month"));
    let before = fake.settled_exactly().await;
    // From today's week (the first look's), and then from the last week's month (its mini month's six weeks).
    walk(CalendarView::Week, today, weeks.clone()).await;
    walk(CalendarView::Month, last_week, months.clone()).await;
    let stepped = fake.settled_exactly().await;
    assert_eq!(stepped - before, CALENDAR_APP_STEPPED, "stepping: {:#?}", fake.requests_after(before).await);
    // Back over the same, from the period each run stopped on: the days stopped on are kept, the days passed are not
    // asked for.
    walk(CalendarView::Month, last_month, months.into_iter().rev().skip(1).collect()).await;
    walk(CalendarView::Week, last_week, weeks.into_iter().rev().skip(1).collect()).await;
    let back = fake.settled_exactly().await - stepped;
    // Exactly the two periods stopped on that the first run passed, read for real: fewer is a period stepped back to
    // shown empty as if read (a read cut short taken for complete), more is a period passed asked for.
    assert_eq!(back, CALENDAR_APP_STEPPED_BACK, "stepped back over: {:#?}", fake.requests_after(stepped).await);

    // The sidebar's checks, kept on this computer: hiding a calendar asks nothing, showing it again reads the days the
    // store has. Search Events reads the store alone.
    let before = fake.settled_exactly().await;
    let mut apps = apps;
    let (app, sidebar, mut week) = apps.remove(0);
    drop(apps);
    for name in ["calendar-hide", "calendar-show"] {
        let command = Command { name: name.into(), rows: vec![format!("{}/cal2", mail_common::test_utils::message_body::TEST_USER_ID)], ..Command::default() };
        app.command(command).await.expect("answered");
        crate::remote::until(&mut week, read).await;
    }
    let mut found = app.open(View::CalendarSearch { find: "lab".into() }).await.expect("open");
    crate::remote::until(&mut found, |rows| matches!(rows, Rows::CalendarSearch(rows) if rows.iter().any(|row| row.kind == "event"))).await;
    // The windows closed, so the core's work is done once it has done what they asked (a view open waits to be read).
    drop((found, week, sidebar, app));
    let checked = fake.settled_exactly().await - before;
    assert_eq!(checked, 0, "the sidebar's checks and the search: {:#?}", fake.requests_after(before).await);
    process.quit();
}

/// The Mac's Week scrolled sideways (D-0081): the seven days shown start on any day, with seven days laid out on each
/// side to scroll into, read in whole weeks around them (`calendar_window::read_days`), with the mini month's six weeks,
/// which follow the day shown as the Mac's model sends them. In a month the store lacks whole that starts on a Monday,
/// opened on its third Thursday: the mini month's six weeks, one part a calendar, each calendar's four kinds of event,
/// 8 requests for the two calendars. Opened again, scrolled a day or two either way or a week either way, nothing,
/// those weeks being read. Two weeks on, into the next month (whose six weeks start on the Monday four weeks on, how
/// long the month is), the weeks after, 8; two weeks back from the start, the week before the month, 8: never a
/// request for each day scrolled. Counted after the window's first look (today's week, which CALENDAR_APP_FIRST_LOOK
/// counts).
const CALENDAR_APP_SIDEWAYS: usize = 8;
const CALENDAR_APP_SIDEWAYS_PAST_THE_MONTH: usize = 16;

#[tokio::test(flavor = "multi_thread")]
async fn the_macs_week_scrolled_sideways_reads_whole_weeks_once() {
    use cera_wire::calendar::{CalendarView, MonthRoom};
    use cera_wire::hello::App;
    use cera_wire::views::{Rows, View};
    use jiff::ToSpan as _;
    let zone = jiff::tz::TimeZone::system();
    let today = jiff::Timestamp::now().to_zoned(zone).date();
    let fake = crate::remote::kept_calendars_holding(crate::calendar::fields_on("Lab review", today, 10, 11)).await;
    let process = crate::remote::process(&fake).await;
    let (app, _) = crate::remote::app(&process, App::Calendar).await;
    let mut sidebar = app.open(View::CalendarSidebar).await.expect("open");
    crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().filter(|row| row.kind == "calendar").count() == 2)).await;
    let read = |rows: &Rows| matches!(rows, Rows::CalendarPeriod(rows) if rows.iter().any(|row| row.kind == "head" && !row.states.iter().any(|state| state == "loading")));
    let period = |date: jiff::civil::Date, sideways: bool| View::CalendarPeriod { view: CalendarView::Week, date: date.to_string(), mini: date.to_string(), hour: 48,
        month: MonthRoom { room: 100, bar: 22, dot: 16 }, font: Default::default(), first: sideways.then(|| date.to_string()), lead: if sideways { 7 } else { 0 } };
    // Away from today, so the count is the same on any day: the first month from two months on that starts on a Monday,
    // its third Thursday (the 18th).
    let mut month = today.first_of_month().checked_add(2.months()).expect("two months on");
    while month.weekday() != jiff::civil::Weekday::Monday {
        month = month.checked_add(1.month()).expect("a month on");
    }
    let first = month.checked_add(17.days()).expect("the 18th");
    let mut today_open = app.open(period(today, false)).await.expect("open");
    crate::remote::until(&mut today_open, read).await;
    // Each scroll a view of its own, the one before closed once it is open, as the Mac's grid makes them; a flow is its
    // scrolls in order, counted the first time it is made and again (D-0103).
    let scrolled = |scrolls: &'static [i64]| {
        let (app, period) = (&app, &period);
        async move {
            let mut open = None;
            for days in scrolls {
                let mut next = app.open(period(first.checked_add(days.days()).expect("a day"), true)).await.expect("open");
                crate::remote::until(&mut next, read).await;
                open = Some(next);
            }
            open
        }
    };
    let mut again = Again::new(&fake);
    again
        .flow("a week opened sideways", CALENDAR_APP_SIDEWAYS, 0, || scrolled(&[0]))
        .await;
    again
        // Scrolled a day, two days or a week either way: those weeks are read, so the same again and nothing.
        .flow("the week scrolled a day, two days or a week either way", 0, 0, || scrolled(&[0, 1, -1, 2, -2, 7, -7]))
        .await;
    again
        .flow("the week scrolled two weeks on and two weeks back", CALENDAR_APP_SIDEWAYS_PAST_THE_MONTH, 0, || scrolled(&[14, -14]))
        .await;
    again.checked();
    drop(today_open);
    drop((sidebar, app));
    process.quit();
}

/// What an invitation overlaps, as the Invitations list's rows and Mail's card say it (`OpenAccount::clashes_of`): read
/// from the store's day alone, asking Proton nothing the first time or again, once the period is read.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_invitation_overlaps_is_read_from_the_store_and_asks_nothing() {
    let zone = jiff::tz::TimeZone::system();
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
    use crate::calendar::{CALENDAR, kept, sent};
    let fake = crate::calendar::calendar().await;
    crate::guard::two_calendars_listed(&fake).await;
    let (_core, account) = fake.sign_in_counted().await;
    account.create_event(CALENDAR, &crate::calendar::fields_on("Lab review", today, 10, 11)).await.expect("made");
    let created = sent(&fake, 0).await;
    let event = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Events": [event], "More": 0 })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let calendars = account.calendars().await.expect("the list");
    let from = today.to_zoned(zone.clone()).expect("the day");
    let to = today.tomorrow().expect("a day").to_zoned(zone).expect("the day after");
    let found = account.period(&calendars, &from, &to).await.expect("the day read");
    let occurrence = found.iter().find(|found| found.summary == "Lab review").expect("the event").clone();
    let account = std::sync::Arc::new(account);
    let mut again = Again::new(&fake);
    again
        .flow("an invitation's overlaps read", 0, 0, || async {
            // The event's own time holds only itself: nothing else overlaps it, in its own account or across the
            // open ones (D-0063).
            assert!(account.clashes_of(&occurrence).await.expect("the overlaps").is_empty());
            assert!(cera_core::core::OpenAccount::clashes_across(&[std::sync::Arc::clone(&account)], &occurrence).await.expect("the overlaps").is_empty());
        })
        .await;
    again.checked();
}

/// Proton's entitlements of a plan for several people with Mail (Family, Duo, Visionary, a business plan with Mail),
/// which has busy slots, or of one for one person (Mail Plus), which has none.
async fn entitlements(fake: &FakeProton, busy_slots: bool) {
    let names: &[&str] = if busy_slots { &["multi-user", "flags-inbox"] } else { &["flags-inbox"] };
    let granted: Vec<serde_json::Value> =
        names.iter().map(|name| json!({ "Name": name, "Type": "switch", "Quantity": 1, "Scope": "organization" })).collect();
    Mock::given(method("GET"))
        .and(path("/api/core/v5/entitlements"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "UserEntitlements": [], "MemberEntitlements": [],
            "OrganizationEntitlements": granted })))
        .mount(fake.server())
        .await;
}

/// Proton's busy slots: one timed slot an hour after the range's start for each person asked (in the first kind's answer,
/// the others empty), whose times are given, but
/// `closed@example.com`'s, whose Proton cannot give (someone outside Proton, or who does not share them).
async fn busy_schedules(fake: &FakeProton) {
    Mock::given(method("GET"))
        .and(wiremock::matchers::path_regex(r"^/api/calendar/v1/[^/]+/busy-schedule$"))
        .respond_with(|request: &wiremock::Request| {
            let closed = request.url.path().contains("closed");
            let start: i64 = request.url.query_pairs().find(|(name, _)| name == "Start").and_then(|(_, value)| value.parse().ok()).unwrap_or(0);
            let timed = request.url.query_pairs().any(|(name, value)| name == "Type" && value == "0");
            let slots = if closed { json!(null) } else if timed { json!([{ "Start": start + 3600, "End": start + 7200 }]) } else { json!([]) };
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "BusySchedule": { "IsDataAccessible": !closed, "BusyTimeSlots": slots, "More": false } }))
        })
        .mount(fake.server())
        .await;
}

/// Busy Times (DESIGN.md, "Busy Times"): the plan's entitlements read once, where a person's act needs them, and kept
/// with the plan so a later start asks nothing; then each person's busy times for the days shown, four requests a
/// person (one for each kind of slot, as the web calendar asks), kept for their days, so moving back to a week already
/// asked, or opening the event again, asks nothing, and a person added asks only for them. A free plan asks nothing,
/// ever, and a plan for one person (Mail Plus) asks only the entitlements, once.
#[tokio::test(flavor = "multi_thread")]
async fn busy_times_ask_each_person_and_week_once_where_the_plan_has_them() {
    use cera_core::calendar::BusyRange;
    let week = |from: i64| BusyRange { from, to: from + 7 * 86_400, zone: "Europe/Copenhagen".into() };
    let (first, next) = (week(1_799_000_000), week(1_799_000_000 + 7 * 86_400));
    let people = |names: &[&str]| names.iter().map(|name| format!("{name}@example.com")).collect::<Vec<_>>();

    let fake = FakeProton::new().await;
    entitlements(&fake, true).await;
    busy_schedules(&fake).await;
    let (core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        // Read when Calendar Settings open or an event with people shows in the pane: core/v5/entitlements, once.
        .flow("the plan's entitlements, where a person's act needs them", 1, 0, || async {
            assert!(account.busy_slots_offered().await, "a plan for several people with Mail");
        })
        .await;
    again
        // Two people, one week: four requests each, one for each kind of slot.
        .flow("two people's busy times for a week", 2 * 4, 0, || async {
            let read = account.read_busy_times(&people(&["anna", "closed"]), &first).await;
            assert_eq!(read.iter().map(|times| times.accessible).collect::<Vec<_>>(), [true, false], "{read:?}");
            assert_eq!(read[0].slots, [cera_calendar::busy::Slot { start: first.from + 3600, end: first.from + 7200, all_day: false }], "{read:?}");
        })
        .await;
    again
        .flow("the next week", 2 * 4, 0, || async {
            account.read_busy_times(&people(&["anna", "closed"]), &next).await;
        })
        .await;
    again
        .flow("back to the first week, and the pane drawn again from the store", 0, 0, || async {
            assert_eq!(account.read_busy_times(&people(&["anna", "closed"]), &first).await.len(), 2);
            assert_eq!(account.kept_busy_times(&people(&["anna", "closed"]), &first).len(), 2);
        })
        .await;
    again
        // A third person added asks for them alone.
        .flow("a person added", 4, 0, || async {
            assert_eq!(account.read_busy_times(&people(&["anna", "closed", "john"]), &first).await.len(), 3);
        })
        .await;
    again
        // An address Proton could not be asked about is unknown, asked nothing.
        .flow("an address that cannot be asked about", 0, 0, || async {
            let read = account.read_busy_times(&["not an address".to_owned()], &first).await;
            assert_eq!(read.iter().map(|times| times.accessible).collect::<Vec<_>>(), [false]);
        })
        .await;
    again.checked();
    let (_core, account) = fake.restart_counted(core).await;
    let before = fake.settled_exactly().await;
    assert!(account.busy_slots_offered().await);
    assert_eq!(fake.settled_exactly().await - before, 0, "kept with the plan: {:#?}", fake.requests_after(before).await);

    // Mail Plus: the entitlements once, and no busy times.
    let fake = FakeProton::new().await;
    entitlements(&fake, false).await;
    busy_schedules(&fake).await;
    let (_core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        .flow("a plan for one person: its entitlements, and no busy times", 1, 0, || async {
            assert!(!account.busy_slots_offered().await);
            assert!(account.read_busy_times(&people(&["anna"]), &first).await.is_empty());
        })
        .await;
    again.checked();

    // A free plan: nothing, ever.
    let mut free = mail_common::test_utils::message_body::message_body_test_params();
    if let Some(user) = free.user_info.as_mut() {
        user.subscribed = 0;
    }
    let fake = FakeProton::with(free).await;
    entitlements(&fake, true).await;
    busy_schedules(&fake).await;
    let (_core, account) = fake.sign_in_counted().await;
    let mut again = Again::new(&fake);
    again
        .flow("a free plan: no entitlements asked, no busy times", 0, 0, || async {
            assert_eq!(account.kept_busy_slots_offered().await, Some(false));
            assert!(!account.busy_slots_offered().await);
            assert!(account.read_busy_times(&people(&["anna"]), &first).await.is_empty());
        })
        .await;
    again.checked();
}

/// Busy Times from the Calendar app (`CalendarRequest::Busy` for an event's people, `BusyNew` for the new event card's),
/// the wire path of the same reads: its own flow, since the handler picks the days (the week shown) and the calendar's
/// account. The plan's entitlements are read once (one request); each person and week four requests (one for each kind
/// of slot), kept, so the same list asked again, by the popover opened twice or by the new event's card for the same
/// person and week, asks nothing; a person added asks for them alone; a free plan asks nothing at all.
#[tokio::test(flavor = "multi_thread")]
async fn busy_times_from_the_calendar_app_ask_what_the_core_asks_and_once() {
    use cera_wire::calendar::CalendarView;
    use cera_wire::hello::App;
    use cera_wire::messages::{CalendarAnswer, CalendarRequest, EventEdit};
    let fake = crate::remote::kept_calendars().await;
    entitlements(&fake, true).await;
    busy_schedules(&fake).await;
    Mock::given(method("GET"))
        .and(path("/api/core/v4/addresses/canonical"))
        .respond_with(|request: &wiremock::Request| {
            let responses: Vec<serde_json::Value> = request
                .url
                .query_pairs()
                .filter(|(key, _)| key == "Emails[]")
                .map(|(_, email)| json!({ "Email": email, "Response": { "Code": 1000, "CanonicalEmail": email.to_lowercase() } }))
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
        })
        .mount(fake.server())
        .await;
    let mut outside = mail_core_common::test_utils::addresses_public::testdata_address_keys_other_user();
    outside.address_keys.keys.clear();
    outside.address_keys.signed_key_list = None;
    outside.proton_mx = false;
    fake.proton.mock_get_keys_all("anna@example.com", outside).await;
    let mut sent_message = mail_common::test_utils::message_body::message_body_test_message_simple();
    sent_message.metadata.label_ids = vec![
        mail_core_api::services::proton::LabelId::from("2".to_owned()),
        mail_core_api::services::proton::LabelId::from("7".to_owned()),
    ];
    let mut answer = json!({ "Code": 1000, "Sent": serde_json::to_value(&sent_message).expect("JSON") });
    answer["Sent"]["Attachments"] = json!([]);
    Mock::given(method("POST")).and(path("/api/mail/v4/messages/send/direct")).respond_with(ResponseTemplate::new(200).set_body_json(answer)).mount(fake.server()).await;
    Mock::given(method("GET"))
        .and(path("/api/calendar/v1/vtimezones"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Timezones": {} })))
        .mount(fake.server())
        .await;
    let process = crate::remote::process(&fake).await;
    let (app, _events) = crate::remote::app(&process, App::Calendar).await;
    let (_period, key) = crate::guard::the_event_row(&app, "Lab review").await;

    // Anna added to the event (held, then written: not what is counted here).
    let writes = fake.requests("PUT", "/calendar/v1/cal1/events/sync").await.len();
    let added = app.calendar(CalendarRequest::Edit { key: key.clone(), edit: EventEdit::AddPeople { text: "anna@example.com".into() }, scope: None }).await.expect("answer");
    assert!(matches!(&added, CalendarAnswer::Done { undo: true, .. }), "{added:?}");
    fake.waits_for_count("the held change's write", writes + 1, |request| request.url.path().ends_with("/calendar/v1/cal1/events/sync")).await;
    fake.settled_exactly().await;

    let busy = |key: String| {
        let app = &app;
        async move {
            let answer = app.calendar(CalendarRequest::Busy { key, view: CalendarView::Week, date: "2026-12-28".into(), first: None }).await.expect("answer");
            let CalendarAnswer::Busy { people, find } = answer else { panic!("not busy times: {answer:?}") };
            // Find a Time's line is made of what was read: it comes with the list, asking nothing of its own.
            let find = find.expect("Find a Time's line for a timed event with people");
            assert_eq!(find.title, "Find a Time");
            assert!(!find.said.is_empty(), "it says a time or why there is none: {find:?}");
            people
        }
    };
    let mut again = Again::new(&fake);
    again
        // The entitlements once (core/v5/entitlements) and anna's four kinds of slot for the week shown; the list opened
        // again asks nothing, Find a Time's line with it (made of what was read).
        .flow("an event's Busy Times and Find a Time, the list opened", 1 + 4, 0, || async {
            let people = busy(key.clone()).await;
            assert_eq!(people.len(), 1, "{people:?}");
            assert_eq!(people[0].email, "anna@example.com");
            assert!(people[0].lines.iter().any(|line| line.contains(" to ")), "her slot in the week: {people:?}");
        })
        .await;
    again
        // The new event's card, the same person and week: read from what is kept.
        .flow("the new event card's dots for the same person and week", 0, 0, || async {
            let answer = app
                .calendar(CalendarRequest::BusyNew { account: None, people: vec!["anna@example.com".into()], view: CalendarView::Week, date: "2026-12-28".into(), first: None })
                .await
                .expect("answer");
            let CalendarAnswer::Busy { people, .. } = answer else { panic!("not busy times: {answer:?}") };
            assert_eq!(people.len(), 1, "{people:?}");
        })
        .await;
    again
        // Another week of the new card: the four kinds again, and nothing after.
        .flow("the new event card's dots for the next week", 4, 0, || async {
            let answer = app
                .calendar(CalendarRequest::BusyNew { account: None, people: vec!["anna@example.com".into()], view: CalendarView::Week, date: "2027-01-04".into(), first: None })
                .await
                .expect("answer");
            let CalendarAnswer::Busy { people, .. } = answer else { panic!("not busy times: {answer:?}") };
            assert_eq!(people.len(), 1, "{people:?}");
        })
        .await;
    again
        // A person added to the card: asked for alone.
        .flow("a person added on the new event card", 4, 0, || async {
            let answer = app
                .calendar(CalendarRequest::BusyNew {
                    account: None,
                    people: vec!["anna@example.com".into(), "john@example.com".into()],
                    view: CalendarView::Week,
                    date: "2026-12-28".into(),
                    first: None,
                })
                .await
                .expect("answer");
            let CalendarAnswer::Busy { people, .. } = answer else { panic!("not busy times: {answer:?}") };
            assert_eq!(people.len(), 2, "{people:?}");
        })
        .await;
    again.checked();
    process.quit();

    // A free plan: nothing is asked, no list drawn.
    let fake = crate::remote::kept_calendars().await;
    busy_schedules(&fake).await;
    Mock::given(method("GET"))
        .and(path("/api/core/v5/entitlements"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "UserEntitlements": [], "MemberEntitlements": [], "OrganizationEntitlements": [] })))
        .mount(fake.server())
        .await;
    let process = crate::remote::process(&fake).await;
    let (app, _events) = crate::remote::app(&process, App::Calendar).await;
    let (_period, _key) = crate::guard::the_event_row(&app, "Lab review").await;
    let mut again = Again::new(&fake);
    again
        // The plan is asked once and kept (one request), no person after it.
        .flow("Busy Times on a plan without busy slots", 1, 0, || async {
            let answer = app
                .calendar(CalendarRequest::BusyNew { account: None, people: vec!["anna@example.com".into()], view: CalendarView::Week, date: "2026-12-28".into(), first: None })
                .await
                .expect("answer");
            assert!(matches!(&answer, CalendarAnswer::Busy { people, .. } if people.is_empty()), "{answer:?}");
        })
        .await;
    again.checked();
    process.quit();
}

/// "Show others when I'm busy" in Calendar Settings (DESIGN.md, "Get Info / Calendar Settings"), a write: with the
/// settings' opening (the calendar's bootstrap and the plan's entitlements, each once), turning it on is one request,
/// `PUT calendar/v1/{id}/settings` with `MakesUserBusy`, the same one the length and notifications go in; turning it to
/// what it is asks nothing; on a plan without busy slots it is refused unsent.
#[tokio::test(flavor = "multi_thread")]
async fn show_others_when_im_busy_is_one_settings_write_where_the_plan_has_busy_slots() {
    use cera_core::calendar::CalendarChange;
    for busy_slots in [true, false] {
        let fake = FakeProton::new().await;
        entitlements(&fake, busy_slots).await;
        let me = mail_common::test_utils::message_body::message_body_test_addresses()[0].email.clone();
        let member = json!({ "ID": "m-first", "CalendarID": "first", "AddressID": "a1", "Email": me, "Name": "Work", "Color": "#273EB2",
            "Description": "", "Display": 1, "Flags": 1, "Permissions": 127, "Priority": 1 });
        Mock::given(method("GET"))
            .and(path("/api/calendar/v1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Calendars": [
                { "ID": "first", "Type": 0, "CreateTime": 1, "Owner": { "Email": me }, "Members": [member] }] })))
            .mount(fake.server())
            .await;
        let settings = |busy: u8| json!({ "ID": "s", "CalendarID": "first", "DefaultEventDuration": 30, "MakesUserBusy": busy,
            "DefaultPartDayNotifications": [], "DefaultFullDayNotifications": [] });
        let mut bootstrap_answer = serde_json::to_value(crate::calendar::bootstrap()).expect("JSON");
        bootstrap_answer["Code"] = json!(1000);
        bootstrap_answer["CalendarSettings"] = settings(0);
        Mock::given(method("GET"))
            .and(path("/api/calendar/v1/first/bootstrap"))
            .respond_with(ResponseTemplate::new(200).set_body_json(bootstrap_answer))
            .mount(fake.server())
            .await;
        Mock::given(method("PUT"))
            .and(path("/api/calendar/v1/first/settings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "CalendarSettings": settings(1) })))
            .mount(fake.server())
            .await;
        let (_core, account) = fake.sign_in_counted().await;
        account.calendars().await.expect("listed");
        let before = fake.settled_exactly().await;
        // Calendar Settings open: the calendar's settings and the plan's entitlements.
        let details = account.calendar_details("first").await.expect("read");
        assert_eq!(account.busy_slots_offered().await, busy_slots);
        assert_eq!(details.shows_busy, Some(false));
        assert_eq!(fake.settled_exactly().await - before, 2, "{:#?}", fake.requests_after(before).await);
        let on = CalendarChange { shows_busy: Some(true), ..Default::default() };
        let before = fake.settled_exactly().await;
        let changed = account.change_calendar("first", &on).await;
        let asked = fake.requests_after(before).await;
        assert_eq!(fake.settled_exactly().await - before, usize::from(busy_slots), "{asked:#?}");
        if busy_slots {
            changed.expect("turned on");
            assert!(asked[0].starts_with("PUT /api/calendar/v1/first/settings"), "{asked:#?}");
            let body: serde_json::Value = serde_json::from_slice(&fake.requests("PUT", "/calendar/v1/first/settings").await[0].body).expect("JSON");
            assert_eq!(body, json!({ "MakesUserBusy": 1 }));
            assert_eq!(account.kept_calendar_details("first").await.and_then(|details| details.shows_busy), Some(true));
            let before = fake.settled_exactly().await;
            account.change_calendar("first", &on).await.expect("so already");
            assert_eq!(fake.settled_exactly().await - before, 0, "turned to what it is asks nothing");
        } else {
            assert!(changed.is_err(), "refused unsent on a plan without busy slots");
        }
    }
}

/// The Mac's Calendar Settings (the maintainer, 2027-01-01, D-0083, which took its guard from 2 to 3 and moved here):
/// as the sheet first opens it reads the calendar's own settings and the plan's entitlements, each once, as GNOME's
/// dialog does, so "Show others when I'm busy" shows at once on a plan with busy slots; opened again it asks nothing,
/// both kept. Saved with nothing changed it asks nothing; a new name is one write, the calendar's member record (its
/// name, as Proton's web calendar writes it), and the list after it is read from what is kept.
#[tokio::test(flavor = "multi_thread")]
async fn the_macs_calendar_settings_read_the_plan_once_as_they_open() {
    use cera_wire::hello::App;
    use cera_wire::messages::{CalendarAnswer, CalendarRequest, SheetEdit};
    use cera_wire::views::{Rows, View};
    use mail_common::test_utils::message_body::TEST_USER_ID;
    let fake = crate::remote::kept_calendars().await;
    entitlements(&fake, true).await;
    Mock::given(method("PUT"))
        .and(wiremock::matchers::path_regex(format!(r"^/api/calendar/v1/{}/members/[^/]+$", crate::calendar::CALENDAR)))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .mount(fake.server())
        .await;
    let process = crate::remote::process(&fake).await;
    let (app, _events) = crate::remote::app(&process, App::Calendar).await;
    let mut sidebar = app.open(View::CalendarSidebar).await.expect("open");
    crate::remote::until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().any(|row| row.kind == "calendar"))).await;
    let key = format!("{TEST_USER_ID}/{}", crate::calendar::CALENDAR);
    let open = || async {
        let request = CalendarRequest::Sheet { sheet: "calendar-settings".into(), calendar: Some(key.clone()), text: None, languages: Vec::new() };
        match app.calendar(request).await.expect("answer") {
            CalendarAnswer::Sheet { sheet } => sheet,
            other => panic!("not a sheet: {other:?}"),
        }
    };
    let before = fake.settled_exactly().await;
    let sheet = open().await;
    assert!(sheet.title.ends_with(" Settings"), "{sheet:?}");
    let asked = fake.requests_after(before).await;
    assert_eq!(fake.settled_exactly().await - before, 2, "{asked:#?}");
    // The calendar's own settings (its bootstrap) and the plan's entitlements.
    assert_eq!(asked.iter().filter(|request| request.contains(&format!("/calendar/v1/{}/bootstrap", crate::calendar::CALENDAR))).count(), 1, "{asked:#?}");
    assert_eq!(asked.iter().filter(|request| request.contains("/core/v5/entitlements")).count(), 1, "{asked:#?}");
    let before = fake.settled_exactly().await;
    let sheet = open().await;
    assert_eq!(fake.settled_exactly().await - before, 0, "again: {:#?}", fake.requests_after(before).await);
    // Saved as it is: nothing asked, nothing said.
    let unchanged = app.calendar(CalendarRequest::SheetDo { session: sheet.session, asked: 0 }).await.expect("answer");
    assert!(matches!(&unchanged, CalendarAnswer::Done { said, .. } if said.is_empty()), "{unchanged:?}");
    assert_eq!(fake.settled_exactly().await - before, 0, "saved unchanged: {:#?}", fake.requests_after(before).await);
    // A new name: the one write, and the list after it from what is kept.
    let sheet = open().await;
    let set = SheetEdit::Set { field: "name".into(), value: "Cera test: renamed".into() };
    app.calendar(CalendarRequest::SheetEdit { session: sheet.session, edit: set }).await.expect("answer");
    let done = app.calendar(CalendarRequest::SheetDo { session: sheet.session, asked: 0 }).await.expect("answer");
    assert!(matches!(&done, CalendarAnswer::Done { said, .. } if said == "Saved \u{201c}Cera test: renamed\u{201d}"), "{done:?}");
    let asked = fake.requests_after(before).await;
    assert_eq!(fake.settled_exactly().await - before, 1, "renamed: {asked:#?}");
    assert!(asked.iter().all(|request| request.starts_with("PUT ") && request.contains(&format!("/calendar/v1/{}/members/", crate::calendar::CALENDAR))), "{asked:#?}");
    drop(sidebar);
    process.quit();
}
