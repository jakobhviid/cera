//! The core process's service to the Mac's apps (`cera_core::remote`) end to end: the apps' library (`cera-client`)
//! over a real socket, the real core and a fake Proton, as an app has it. The requests each part makes are held to
//! their budgets in `guard.rs`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use cera_client::{Client, Event, Subscription};
use cera_core::core::Server;
use cera_core::mail::MailError;
use cera_core::problem::Problem;
use cera_core::remote::{Clock, Identity, Opening, Process, SOCKET, Service, Serving};
use cera_wire::frame::{self, Frame, FrameError};
use cera_wire::hello::{self, App, Build, Hello, Refusal};
use cera_wire::messages::{Command, Needs, Outcome, Route};
use cera_wire::views::{AccountRow, ListOrder, NameStyle, PlaceRow, Rows, SearchQuery, Standing, View};
use mail_api::services::proton::common::MessageId;
use mail_common::test_utils::message_body::TEST_USER_ID;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::common::FakeProton;
use crate::views::{inbox_message, inbox_with};

const WAIT: Duration = Duration::from_secs(10);

/// The clock's words a test reads: 24 hours.
pub(crate) fn clock() -> Clock {
    Arc::new(|time: &jiff::Zoned| format!("{:02}:{:02}", time.hour(), time.minute()))
}

/// What the core process starts with on the fake's folders, as the Mac's starts it.
pub(crate) fn opening(fake: &FakeProton) -> Opening {
    Opening {
        paths: fake.paths(),
        keyring: fake.keyring().clone(),
        server: Server::Custom(format!("{}/api", fake.server().uri())),
        socket: fake.folder().join("group").join(SOCKET),
        own_folder: true,
        identity: Identity::this(None),
        clock: clock(),
        peer: None,
        keeper: cera_core::keyring_page::Keeper::Keychain,
        background: None,
        agents: None,
        notices: None,
        spotlight: None,
        login: None,
        meet_app: None,
        agent_command: None,
        names: cera_calendar::view::DateNames::default(),
        meetings: cera_core::meeting::Meetings::default(),
        system: None,
    }
}

/// The core process started on the fake, its core's requests held to the guard as every test's are.
pub(crate) async fn process(fake: &FakeProton) -> Process {
    let process = Process::start(opening(fake)).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    process
}

/// An app of `kind` connected to `process`.
pub(crate) async fn app(process: &Process, kind: App) -> (Client, UnboundedReceiver<Event>) {
    Client::connect(process.service().path(), kind, None).await.expect("the app connects")
}

/// An account whose inbox holds an unread message for each of `subjects`, signed in once and its inbox listed, and
/// Cera quit: the store holds them as the core process finds it at its start. With each message's row ID, by subject.
pub(crate) async fn kept_inbox(subjects: &[&str]) -> (FakeProton, HashMap<String, u64>) {
    let messages: Vec<_> =
        subjects.iter().enumerate().map(|(at, subject)| inbox_message(subject, subject, 1_700_000_400 - at as u64 * 100, true)).collect();
    kept(messages).await
}

/// A fake Proton whose account holds `messages`, signed in once and kept, as [`kept_inbox`].
pub(crate) async fn kept(messages: Vec<mail_api::services::proton::response_data::MessageMetadata>) -> (FakeProton, HashMap<String, u64>) {
    let fake = inbox_with(messages).await;
    let (core, account) = fake.sign_in().await;
    let rows = account.inbox(10, WAIT).await.expect("the inbox");
    let ids = rows.into_iter().map(|row| (row.subject, row.id)).collect();
    // Its background work (the SDK's prefetch) done before Cera quits.
    fake.settled_count().await;
    drop(account);
    drop(core);
    (fake, ids)
}

/// Mark as Read of the messages `ids` of the fake's account.
pub(crate) fn mark_read(ids: Vec<u64>) -> Command {
    Command { name: "mark-read".into(), account: Some(TEST_USER_ID.to_owned()), ids, ..Command::default() }
}

/// Proton's IDs of the messages named `subjects` (each message's ID is its subject in `kept_inbox`).
pub(crate) fn proton_ids(subjects: &[&str]) -> Vec<MessageId> {
    subjects.iter().map(|subject| MessageId::from((*subject).to_owned())).collect()
}

pub(crate) fn accounts(rows: &Rows) -> &[AccountRow] {
    match rows {
        Rows::Accounts(rows) => rows,
        other => panic!("not the accounts: {other:?}"),
    }
}

pub(crate) fn places(rows: &Rows) -> &[PlaceRow] {
    match rows {
        Rows::Places(rows) => rows,
        other => panic!("not the places: {other:?}"),
    }
}

/// The count of the place `key`, if the view has it.
pub(crate) fn count(rows: &Rows, key: &str) -> Option<u64> {
    places(rows).iter().find(|row| row.key == key).map(|row| row.count)
}

/// The rows once they hold for `test`.
pub(crate) async fn until(view: &mut Subscription, test: impl Fn(&Rows) -> bool) -> Rows {
    tokio::time::timeout(WAIT, view.until(test)).await.expect("in time").expect("the view open")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_sees_the_accounts_and_places_and_mark_as_read_changes_the_counts() {
    let (fake, ids) = kept_inbox(&["m-0", "m-1"]).await;
    fake.proton.mock_put_messages_read(proton_ids(&["m-0"]), vec![]).await;
    let process = process(&fake).await;
    assert!(!process.held());
    let (mail, _events) = app(&process, App::Mail).await;
    assert_eq!(process.service().connected(), 1);

    let mut account_view = mail.open(View::Accounts).await.expect("open");
    let rows = until(&mut account_view, |_| true).await;
    let [account] = accounts(&rows) else { panic!("one account: {rows:?}") };
    assert_eq!(account.key, TEST_USER_ID);
    assert_eq!(Some(&account.label), account.address.as_ref(), "named by its address until the person names it");
    assert_eq!(account.standing, Standing::Open { notice: None });

    let mut place_view = mail.open(View::Places).await.expect("open");
    let rows = until(&mut place_view, |rows| count(rows, "all:inbox") == Some(2)).await;
    let inbox = places(&rows).iter().find(|row| row.key == "all:inbox").expect("the inbox");
    assert_eq!((inbox.name.as_str(), inbox.kind.as_str(), inbox.account.as_deref()), ("Inbox", "inbox", Some(TEST_USER_ID)));
    assert!(inbox.id.is_some(), "one account: the merged row is its own inbox");
    assert!(places(&rows).iter().any(|row| row.key == format!("account:{TEST_USER_ID}")), "the account's section");

    let (_, outcome) = mail.command(mark_read(vec![ids["m-0"]])).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![ids["m-0"]] });
    until(&mut place_view, |rows| count(rows, "all:inbox") == Some(1)).await;
    let (_, again) = mail.command(mark_read(vec![ids["m-0"]])).await.expect("answered");
    assert_eq!(again, Outcome::Done { changed: vec![] }, "read already: nothing changed, Proton not asked");
    fake.waits_for("the read", |request| request.method.as_str() == "PUT").await;

    // A command the core has, not yet served to the apps, and one it does not have: refused in words.
    let (_, archive) = mail.command(Command { name: "archive".into(), ..mark_read(vec![ids["m-1"]]) }).await.expect("answered");
    assert!(matches!(&archive, Outcome::Refused { words } if words.ends_with("is not served to the apps yet.")), "{archive:?}");
    let (_, unknown) = mail.command(Command { name: "frobnicate".into(), ..Command::default() }).await.expect("answered");
    assert_eq!(unknown, Outcome::Refused { words: "Cera has no command frobnicate.".into() });
    let (_, nobody) = mail.command(Command { account: Some("someone-else".into()), ..mark_read(vec![1]) }).await.expect("answered");
    assert_eq!(nobody, Outcome::Refused { words: "Cera has no such account.".into() });

    // Quit, the socket goes, and an app finds nothing to talk to.
    let path = process.service().path().to_owned();
    drop((account_view, place_view));
    process.quit();
    assert!(!path.exists());
    assert!(Client::connect(&path, App::Mail, None).await.is_err());
}

/// The messages of a mailbox's rows, in order.
pub(crate) fn messages(rows: &Rows) -> Vec<cera_wire::views::MessageLine> {
    match rows {
        Rows::Mailbox(rows) => rows
            .iter()
            .filter_map(|row| match row {
                cera_wire::views::MailRow::Message(line) => Some(line.clone()),
                cera_wire::views::MailRow::Note(_) => None,
            })
            .collect(),
        other => panic!("not a mailbox: {other:?}"),
    }
}

/// The message cards of a conversation's rows, in order.
pub(crate) fn cards(rows: &Rows) -> Vec<cera_wire::views::MessageCard> {
    match rows {
        Rows::Conversation(rows) => rows.iter().filter_map(|row| row.message.clone()).collect(),
        other => panic!("not a conversation: {other:?}"),
    }
}

/// The SDK counts a kept list's place once when it opens the list again after a restart, as GNOME's opening does: the
/// inbox's count answered, apart from the sign-in's (which the fake expects once).
pub(crate) async fn recounts_the_inbox(fake: &FakeProton) {
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/api/mail/v4/messages/count"))
        .and(wiremock::matchers::query_param("LabelIDs[0]", "0"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000, "Counts": [] })))
        .with_priority(1)
        .expect(..=1)
        .mount(fake.server())
        .await;
}

/// The next event of `kind` the core sent the app, others let by.
pub(crate) async fn next_event<T>(events: &mut UnboundedReceiver<Event>, pick: impl Fn(Event) -> Option<T>) -> T {
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(found) = pick(events.recv().await.expect("an event")) {
                return found;
            }
        }
    })
    .await
    .expect("in time")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mailbox_lists_its_rows_and_archive_takes_the_selected_out_with_the_next_selected_and_undo() {
    use mail_common::datatypes::SystemLabelId as _;
    use mail_core_api::services::proton::LabelId;
    let (fake, ids) = kept_inbox(&["m-0", "m-1", "m-2"]).await;
    fake.proton.mock_label_messages(&LabelId::archive(), proton_ids(&["m-1"])).await;
    fake.proton.mock_unlabel_messages(&LabelId::archive(), proton_ids(&["m-1"]), vec![]).await;
    fake.proton.mock_label_messages(&LabelId::inbox(), proton_ids(&["m-1"])).await;
    fake.proton.mock_put_messages_read(proton_ids(&["m-0", "m-2"]), vec![]).await;
    fake.proton.mock_put_messages_unread(proton_ids(&["m-0", "m-2"]), vec![]).await;
    recounts_the_inbox(&fake).await;
    let process = process(&fake).await;
    let (mail, mut events) = app(&process, App::Mail).await;

    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = until(&mut inbox, |rows| messages(rows).len() == 3).await;
    let Rows::Mailbox(all) = &rows else { unreachable!() };
    assert!(
        matches!(&all[0], cera_wire::views::MailRow::Note(head) if head.kind == "head" && head.title.as_deref() == Some("Inbox")),
        "the head first: {:?}",
        all[0]
    );
    let lines = messages(&rows);
    assert_eq!(lines.iter().map(|line| line.subject.as_str()).collect::<Vec<_>>(), ["m-0", "m-1", "m-2"], "newest first");
    let first = &lines[0];
    assert!(first.unread && first.key.starts_with(&format!("{TEST_USER_ID}/")) && first.id == ids["m-0"]);
    assert_eq!(first.leading.as_ref().map(|act| act.command.as_str()), Some("mark-read"));
    assert_eq!(first.trailing.as_ref().map(|act| act.command.as_str()), Some("archive"));
    assert!(!first.hover.is_empty(), "hover actions are on by default");
    assert_eq!(first.account_label, None, "one account: rows name none");
    assert!(first.spoken.starts_with("Unread. From "), "{}", first.spoken);
    let keys: Vec<String> = lines.iter().map(|line| line.key.clone()).collect();

    // What the selection can have done to it: the way that applies, the other way of each left out.
    mail.select(inbox.view(), vec![keys[1].clone()]).await.expect("said");
    let selection = next_event(&mut events, |event| match event {
        Event::Selected { selection, .. } => Some(selection),
        _ => None,
    })
    .await;
    assert!(selection.on.iter().any(|name| name == "archive") && selection.on.iter().any(|name| name == "mark-read"), "{selection:?}");
    assert!(selection.hidden.iter().any(|name| name == "mark-unread") && !selection.on.iter().any(|name| name == "mark-unread"));
    assert!(selection.off.iter().any(|name| name == "delete-forever") && selection.off.iter().all(|name| !selection.on.contains(name)), "{selection:?}");
    let titles: Vec<&str> = selection.menu.iter().filter(|item| !item.separator).map(|item| item.title.as_str()).collect();
    assert!(titles.contains(&"Mark as Read") && titles.contains(&"Archive") && titles.contains(&"Move to Spam"), "{titles:?}");
    assert!(selection.menu.iter().find(|item| item.title == "Archive").is_some_and(|item| item.served));

    // Archive the row selected: the row after it is selected first, then it leaves the list.
    let archive = Command { name: "archive".into(), rows: vec![keys[1].clone()], view: Some(inbox.view()), ..Command::default() };
    let (_, outcome) = mail.command(archive).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![ids["m-1"]] });
    let (key, select) = next_event(&mut events, |event| match event {
        Event::Follow { key, select, .. } => Some((key, select)),
        _ => None,
    })
    .await;
    assert_eq!((key.as_str(), select), (keys[2].as_str(), true), "the next row, selected");
    until(&mut inbox, |rows| messages(rows).len() == 2).await;
    fake.waits_for("the archive", |request| request.url.path().ends_with("/mail/v4/messages/label")).await;

    // A mark by a row's key (a swipe), only where it changes the row.
    let read = Command { name: "mark-read".into(), rows: vec![keys[0].clone(), keys[2].clone()], ..Command::default() };
    let (_, outcome) = mail.command(read).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![ids["m-0"], ids["m-2"]] });
    until(&mut inbox, |rows| messages(rows).iter().filter(|line| line.unread).count() == 0).await;
    fake.waits_for("the read", |request| request.url.path().ends_with("/mail/v4/messages/read")).await;

    // ⌘Z takes the mark back, then the archive: the row is in the inbox again.
    let (_, undone) = mail.command(Command { name: "undo".into(), ..Command::default() }).await.expect("answered");
    assert!(matches!(undone, Outcome::Done { .. }), "{undone:?}");
    let (_, undone) = mail.command(Command { name: "undo".into(), ..Command::default() }).await.expect("answered");
    assert!(matches!(undone, Outcome::Done { .. }), "{undone:?}");
    until(&mut inbox, |rows| messages(rows).len() == 3).await;
    // The SDK's queue sends the undos in its own time: each is made before the fake, which
    // expects every one once, is dropped.
    fake.waits_for("the unread", |request| request.url.path().ends_with("/mail/v4/messages/unread")).await;
    fake.waits_for("the unarchive", |request| request.url.path().ends_with("/mail/v4/messages/unlabel")).await;
    tokio::time::timeout(Duration::from_secs(20), async {
        let labels = |requests: &[wiremock::Request]| {
            requests.iter().filter(|request| request.url.path().ends_with("/mail/v4/messages/label")).count()
        };
        while labels(&fake.server().received_requests().await.expect("recorded")) < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the SDK never moved the row back to the inbox");

    // A row that opens no list, and one not there: said in a note, no request.
    let mut section = mail.open(View::Mailbox { place: format!("account:{TEST_USER_ID}") }).await.expect("open");
    let rows = until(&mut section, |_| true).await;
    assert!(matches!(&rows, Rows::Mailbox(rows) if matches!(&rows[0], cera_wire::views::MailRow::Note(note) if note.kind == "empty")));
    drop((inbox, section));
    process.quit();
}

/// A fake Proton whose account has a card for Bob and an inbox of three unread messages, the newest from Bob's address
/// as "Bobby from work", signed in once and kept, its place's count answered as often as it is asked.
pub(crate) async fn kept_bob_inbox() -> FakeProton {
    use mail_common::datatypes::SystemLabelId as _;
    use mail_core_api::services::proton::LabelId;
    let fake = crate::contacts::grouped_contacts().await;
    let sent: Vec<_> = ["m-0", "m-1", "m-2"]
        .iter()
        .enumerate()
        .map(|(at, subject)| {
            let mut message = inbox_message(subject, subject, 1_700_000_400 - at as u64 * 100, true);
            if at == 0 {
                message.sender.address = "bob@example.com".into();
                message.sender.name = "Bobby from work".into();
            }
            message
        })
        .collect();
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(sent).await;
    let (core, account) = fake.sign_in().await;
    account.inbox(10, WAIT).await.expect("the inbox");
    fake.settled_count().await;
    drop(account);
    drop(core);
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/api/mail/v4/messages/count"))
        .and(wiremock::matchers::query_param("LabelIDs[0]", "0"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000, "Counts": [] })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    fake
}

/// The Mac's list as GNOME's: a sender named by the contact card that holds their address, the row measures of the
/// person's density in the head, the filter and order changed by commands (kept per mailbox, the head saying so), a step
/// from the row selected, and the senders' pictures asked of the store alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_mailbox_names_senders_by_card_changes_its_order_steps_and_gives_pictures_asking_proton_nothing() {
    let fake = kept_bob_inbox().await;
    let process = process(&fake).await;
    let (mail, mut events) = app(&process, App::Mail).await;

    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = until(&mut inbox, |rows| messages(rows).len() == 3).await;
    let lines = messages(&rows);
    assert_eq!(lines[0].person, "Bob", "the card's name, not the one the mail gave");
    assert_eq!(lines[0].initials, "B");
    assert_eq!(lines[1].person, "A", "no card: the name given");
    let head = |rows: &Rows| match rows {
        Rows::Mailbox(rows) => rows
            .iter()
            .find_map(|row| match row {
                cera_wire::views::MailRow::Note(note) if note.kind == "head" => Some(note.clone()),
                _ => None,
            })
            .expect("the head"),
        other => panic!("not a mailbox: {other:?}"),
    };
    let first = head(&rows);
    let metrics = first.metrics.expect("the density's measures");
    assert_eq!((metrics.row, metrics.row_with_chips, metrics.picture, metrics.line), (72, 96, 40, 20), "Comfortable, the default");
    assert!(!first.shaped && first.words.is_none());
    let sections: Vec<&str> = first.menu.iter().filter(|line| line.heading).map(|line| line.title.as_str()).collect();
    assert_eq!(sections, ["Show", "Sort By"], "one account: no choice of account");
    assert!(first.menu.iter().any(|line| line.command == "sort-date" && line.checked));

    // The order changed: kept for the mailbox, the list made anew, the head saying so.
    let keys: Vec<String> = lines.iter().map(|line| line.key.clone()).collect();
    for name in ["sort-subject", "sort-reversed"] {
        let (_, outcome) = mail.command(Command { name: name.into(), view: Some(inbox.view()), ..Command::default() }).await.expect("answered");
        assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    }
    let rows = until(&mut inbox, |rows| messages(rows).first().is_some_and(|line| line.subject == "m-2") && head(rows).shaped).await;
    assert_eq!(messages(&rows).iter().map(|line| line.subject.as_str()).collect::<Vec<_>>(), ["m-2", "m-1", "m-0"]);
    assert_eq!(head(&rows).words.as_deref(), Some("Sorted by Subject, Z to A"));
    assert!(head(&rows).menu.iter().any(|line| line.command == "sort-reversed" && line.checked));
    let (_, outcome) = mail.command(Command { name: "clear-filter".into(), view: Some(inbox.view()), ..Command::default() }).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    let rows = until(&mut inbox, |rows| messages(rows).first().is_some_and(|line| line.subject == "m-0") && !head(rows).shaped).await;
    assert_eq!(messages(&rows).len(), 3);

    // A step from the row selected: the next row, selected as the core says.
    mail.select(inbox.view(), vec![keys[0].clone()]).await.expect("said");
    let selection = next_event(&mut events, |event| match event {
        Event::Selected { selection, .. } => Some(selection),
        _ => None,
    })
    .await;
    assert!(selection.on.iter().any(|name| name == "next-message") && selection.on.iter().any(|name| name == "sort-sender"), "{selection:?}");
    assert!(selection.off.iter().any(|name| name == "clear-filter"), "nothing to clear: {selection:?}");
    let step = Command { name: "next-message".into(), view: Some(inbox.view()), ..Command::default() };
    mail.command(step).await.expect("answered");
    let (key, select) = next_event(&mut events, |event| match event {
        Event::Follow { key, select, .. } => Some((key, select)),
        _ => None,
    })
    .await;
    assert_eq!((key.as_str(), select), (keys[1].as_str(), true));

    // The senders' pictures: the store alone, a row with none named for the initials, no request to Proton.
    let before = fake.server().received_requests().await.expect("recorded").len();
    let answer = mail.contacts(cera_wire::messages::ContactsRequest::SenderPictures { keys: keys.clone(), dark: false }).await.expect("answered");
    let cera_wire::messages::ContactsAnswer::SenderPictures { found } = answer else { panic!("not the senders' pictures: {answer:?}") };
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().all(|row| !row.verified));
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "a sender's picture asks Proton nothing");
    drop(inbox);
    process.quit();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accounts_notice_reaches_every_app() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = process(&fake).await;
    let (mail, _) = app(&process, App::Mail).await;
    let (calendar, _) = app(&process, App::Calendar).await;
    let mut seen = Vec::new();
    for client in [&mail, &calendar] {
        seen.push(client.open(View::Accounts).await.expect("open"));
    }
    for view in &mut seen {
        until(view, |rows| accounts(rows).len() == 1).await;
    }

    let served = process.service().served();
    let open = served[0].open.as_ref().expect("open");
    assert!(open.note(&MailError::Proton(Problem::SlowDown)), "a notice says it");
    for view in &mut seen {
        let rows = until(view, |rows| matches!(&accounts(rows)[0].standing, Standing::Open { notice: Some(_) })).await;
        let Standing::Open { notice: Some(notice) } = &accounts(&rows)[0].standing else { unreachable!() };
        assert_eq!(notice.kind, "proton-waiting");
        assert!(notice.words.starts_with("Proton asked Cera to wait. Trying again at "), "{}", notice.words);
        assert_eq!(notice.problem.as_deref(), Some("Proton asked Cera to wait"));
        assert!(!notice.holds);
    }
    // The window's one notice, the most pressing, is the core's to choose.
    let mut pages = calendar.open(View::Pages).await.expect("open");
    let rows = until(&mut pages, |rows| matches!(rows, Rows::Pages(rows) if rows.iter().any(|row| row.key == "notice"))).await;
    let Rows::Pages(rows) = &rows else { unreachable!() };
    let notice = &rows.iter().find(|row| row.key == "notice").expect("the notice").page;
    assert_eq!(notice.kind.as_deref(), Some("proton-waiting"));
    assert!(notice.words.starts_with("Proton asked Cera to wait."), "{}", notice.words);

    // Proton signs the account out: it stays listed, for Sign In Again.
    process.service().signed_out(TEST_USER_ID);
    let rows = until(&mut seen[0], |rows| matches!(accounts(rows)[0].standing, Standing::SignedOut { .. })).await;
    let Standing::SignedOut { words } = &accounts(&rows)[0].standing else { unreachable!() };
    assert!(words.ends_with("Must Sign In Again…"), "{words}");
    let (_, refused) = mail.command(mark_read(vec![1])).await.expect("answered");
    assert!(matches!(refused, Outcome::Refused { words } if words.ends_with("Must Sign In Again…")));
}

/// The sign-in's pages and the menus follow the accounts: an account Proton signs out is named at once by the
/// notice, the sign-in's first page and the Dock menu's Sign In Again, in each app's words.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_signed_out_is_named_by_the_pages_and_the_dock_at_once() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = process(&fake).await;
    let (calendar, _) = app(&process, App::Calendar).await;
    let mut pages = calendar.open(View::Pages).await.expect("open");
    let mut menus = calendar.open(View::Menus).await.expect("open");
    let rows = until(&mut pages, |_| true).await;
    let Rows::Pages(rows) = &rows else { panic!("the pages") };
    assert_eq!(rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["sign-in"], "no notice while every account is open");
    assert_eq!(rows[0].page.title.as_deref(), Some("Sign In to Proton"));
    let rows = until(&mut menus, |_| true).await;
    let Rows::Menus(rows) = &rows else { panic!("the menus") };
    let keys: Vec<&str> = rows.iter().map(|menu| menu.key.as_str()).collect();
    assert_eq!(keys, ["app", "file", "view", "event", "window", "help", "dock"], "Cera Calendar's menus, then its Dock menu");

    process.service().signed_out(TEST_USER_ID);
    let rows = until(&mut pages, |rows| matches!(rows, Rows::Pages(rows) if rows.len() == 2)).await;
    let Rows::Pages(rows) = &rows else { unreachable!() };
    assert_eq!(rows[0].page.title.as_deref(), Some("Sign In Again"));
    assert_eq!(rows[1].key, "signed-out");
    assert!(rows[1].page.words.ends_with(" must sign in again"), "{}", rows[1].page.words);
    let rows = until(&mut menus, |rows| {
        matches!(rows, Rows::Menus(rows) if rows.last().is_some_and(|dock| dock.items.iter().any(|item| item.act.as_deref() == Some("sign-in-again"))))
    })
    .await;
    let Rows::Menus(rows) = &rows else { unreachable!() };
    let again = rows.last().expect("the Dock menu").items.iter().find(|item| item.account.is_some()).expect("Sign In Again");
    assert_eq!(again.account.as_deref(), Some(TEST_USER_ID));
    assert!(again.title.ends_with("Must Sign In Again…"), "{}", again.title);
}

/// Cera Mail's pages hold what the pane says of a draft another composer is writing (a window of its own, with the way
/// to it, or an inline reply), in the core's words, which GNOME's pane uses too.
#[tokio::test(flavor = "multi_thread")]
async fn mail_has_the_pages_of_a_draft_written_elsewhere() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = process(&fake).await;
    let (mail, _) = app(&process, App::Mail).await;
    let mut pages = mail.open(View::Pages).await.expect("open");
    let rows = until(&mut pages, |_| true).await;
    let Rows::Pages(rows) = &rows else { panic!("the pages") };
    let page = |key: &str| rows.iter().find(|row| row.key == key).unwrap_or_else(|| panic!("no page {key}")).page.clone();
    let window = page("draft-in-window");
    assert_eq!(window.words, cera_core::reading::DRAFT_IN_WINDOW);
    assert_eq!(window.offers.len(), 1, "the way to its window");
    assert_eq!(window.offers[0].title, cera_core::reading::SHOW_WINDOW);
    let reply = page("draft-in-reply");
    assert_eq!(reply.words, cera_core::reading::DRAFT_IN_REPLY);
    assert!(reply.offers.is_empty(), "it is in the conversation: nothing to show");
}

/// What the apps' model was told, in turn.
#[derive(Default)]
struct Told {
    connections: std::sync::Mutex<Vec<cera_client::app::Connection>>,
    rows: std::sync::Mutex<Vec<cera_client::app::ViewRows>>,
    opened: tokio::sync::Notify,
}

struct Host(Arc<Told>);

impl cera_client::app::AppHost for Host {
    fn check_core(&self, _fd: i32) -> cera_client::app::CoreCheck {
        cera_client::app::CoreCheck::Passed { identifier: "a test's core".into() }
    }
    fn open_core(&self) {
        self.0.opened.notify_one();
    }
    fn restart(&self) {
        panic!("the same build: nothing restarts");
    }
    fn connection(&self, now: cera_client::app::Connection) {
        self.0.connections.lock().expect("told").push(now);
    }
    fn routed(&self, _route: cera_wire::messages::Route, _needs: cera_wire::messages::Needs) {}
    fn failed(&self, _ask: u64, _words: String) {}
    fn note(&self, _line: String) {}
    fn look(&self, _ask: u64, _look: cera_wire::messages::Look) {}
    fn said(&self, _words: String) {}
}

impl cera_client::app::ViewListener for Host {
    fn rows(&self, rows: cera_client::app::ViewRows) {
        self.0.rows.lock().expect("told").push(rows);
    }
    fn selected(&self, _selection: cera_wire::messages::Selection) {}
    fn follow(&self, _key: String, _select: bool) {}
}

impl Told {
    async fn until(&self, what: &str, test: impl Fn(&Self) -> bool) {
        tokio::time::timeout(WAIT, async {
            while !test(self) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("in time: {what}"));
    }

    fn last(&self) -> Option<cera_client::app::Connection> {
        self.connections.lock().expect("told").last().cloned()
    }

    fn rows_seen(&self) -> usize {
        self.rows.lock().expect("told").len()
    }
}

/// The apps' model (`cera_client::app`), as Swift drives it: with no core it opens one once, says "Starting Cera…",
/// connects, and gives each view's rows to its listener; the core gone, it says "Reconnecting…", opens it again and
/// opens its views again; a command while the core is away is lost, never sent later.
#[tokio::test(flavor = "multi_thread")]
async fn the_apps_model_starts_the_core_and_reconnects_with_its_views() {
    use cera_client::app::{Answer, AppClient, AppKind, Connection, ViewKind, ViewRows};
    let folder = tempfile::tempdir().expect("a folder");
    let socket = folder.path().join("group").join(SOCKET);
    let told = Arc::new(Told::default());
    let model = AppClient::new(
        AppKind::Mail,
        "Cera Mail".into(),
        "/Applications/Cera Mail.app".into(),
        false,
        Some(socket.to_string_lossy().into_owned()),
        false,
        Arc::new(Host(Arc::clone(&told))),
    );
    let pages = model.open(ViewKind::Pages, Arc::new(Host(Arc::clone(&told))));
    model.start();
    assert!(matches!(told.connections.lock().expect("told").first(), Some(Connection::Starting { words }) if words == "Starting Cera…"));
    // Nothing answers: the core is opened, once, and the model waits for it.
    tokio::time::timeout(WAIT, told.opened.notified()).await.expect("the core opened");
    let service = Service::start(&socket, true, Serving::new(Identity::this(None), clock()), &tokio::runtime::Handle::current()).expect("serving");
    told.until("connected", |told| told.last() == Some(Connection::Connected)).await;
    told.until("the pages", |told| told.rows_seen() == 1).await;
    let ViewRows::Pages { rows } = told.rows.lock().expect("told")[0].clone() else { panic!("the pages") };
    assert_eq!(rows[0].page.title.as_deref(), Some("Sign In to Proton"));

    // The core goes: "Reconnecting…", the core opened again, and the view opened again on the new connection.
    drop(service);
    told.until("reconnecting", |told| matches!(told.last(), Some(Connection::Reconnecting { .. }))).await;
    let answer = model.command(Command { name: "quit-cera".into(), ..Command::default() }).await;
    assert!(matches!(answer, Answer::Lost { .. }), "no connection: lost, never sent later");
    tokio::time::timeout(WAIT, told.opened.notified()).await.expect("the core opened again");
    let again = Service::start(&socket, true, Serving::new(Identity::this(None), clock()), &tokio::runtime::Handle::current()).expect("serving");
    told.until("connected again", |told| told.last() == Some(Connection::Connected)).await;
    told.until("the pages again", |told| told.rows_seen() == 2).await;
    assert_eq!(again.connected(), 1, "one connection, the model's");

    // A view closed is not opened on the next connection.
    pages.close();
    drop(again);
    told.until("reconnecting", |told| matches!(told.last(), Some(Connection::Reconnecting { .. }))).await;
    tokio::time::timeout(WAIT, told.opened.notified()).await.expect("the core opened again");
    let third = Service::start(&socket, true, Serving::new(Identity::this(None), clock()), &tokio::runtime::Handle::current()).expect("serving");
    told.until("connected a third time", |told| told.last() == Some(Connection::Connected)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(told.rows_seen(), 2, "the closed view sends nothing");
    drop(third);
    // The model's runtime ends off the test's.
    tokio::task::spawn_blocking(move || drop(model)).await.expect("dropped");
}

/// The service alone, serving no account, in `folder`.
fn service(folder: &tempfile::TempDir) -> Service {
    let serving = Serving::new(Identity::this(None), clock());
    Service::start(&folder.path().join("group").join(SOCKET), true, serving, &tokio::runtime::Handle::current()).expect("serving")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hello_of_another_build_is_refused_in_words_and_closed() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = service(&folder);
    let path = service.path().to_owned();

    let older = Hello { build: Build { version: "0.0.1".into(), build: Some("202612011200".into()) }, ..Hello::this(App::Mail, None) };
    let mut stream = tokio::net::UnixStream::connect(&path).await.expect("connected");
    frame::write(&mut stream, &Frame::of(&older).expect("a frame")).await.expect("written");
    let answer: hello::Answer = frame::read(&mut stream).await.expect("an answer").message().expect("a hello's answer");
    let hello::Answer::Refused { why, words, build, .. } = answer else { panic!("refused") };
    assert_eq!((why, words.as_str()), (Refusal::OtherBuild, "Cera was updated; this app restarts."));
    assert_eq!(build, Build::this(), "the core says which build it is");
    assert!(matches!(frame::read(&mut stream).await, Err(FrameError::Ended)), "and closes");

    // A first frame that is not a hello is closed unanswered.
    let mut stream = tokio::net::UnixStream::connect(&path).await.expect("connected");
    frame::write(&mut stream, &Frame::of(&serde_json::json!({ "type": "open" })).expect("a frame")).await.expect("written");
    assert!(matches!(frame::read(&mut stream).await, Err(FrameError::Ended)));

    // The same build is welcome, and one core serves a socket: a second is refused, the first left serving.
    assert!(Client::connect(&path, App::Contacts, None).await.is_ok());
    let second = Service::start(
        &path,
        true,
        Serving::new(Identity::this(None), clock()),
        &tokio::runtime::Handle::current(),
    );
    assert_eq!(second.err().map(|error| error.kind()), Some(std::io::ErrorKind::AddrInUse));
    assert!(Client::connect(&path, App::Contacts, None).await.is_ok());
    // The socket is the user's alone.
    use std::os::unix::fs::PermissionsExt as _;
    assert_eq!(std::fs::metadata(&path).expect("there").permissions().mode() & 0o777, 0o600);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_route_reaches_its_app_and_waits_for_one_not_running() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = service(&folder);
    let connect = |kind| Client::connect(service.path(), kind, None);
    let (mail, mut mail_heard) = connect(App::Mail).await.expect("connected");
    let (_tool, mut tool_heard) = connect(App::Tool).await.expect("connected");

    // Cera Calendar is not running: the route waits for its hello.
    mail.route(App::Calendar, Route::Present).await.expect("sent");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (calendar, mut calendar_heard) = connect(App::Calendar).await.expect("connected");
    let heard = tokio::time::timeout(WAIT, calendar_heard.recv()).await.expect("in time");
    assert_eq!(heard, Some(Event::Routed(Route::Present)));
    // Running, it has the next at once.
    mail.route(App::Calendar, Route::Present).await.expect("sent");
    assert_eq!(tokio::time::timeout(WAIT, calendar_heard.recv()).await.expect("in time"), Some(Event::Routed(Route::Present)));
    // Routed to no other app.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(mail_heard.try_recv().is_err() && tool_heard.try_recv().is_err());

    // A connection that ends says so; its app connects again.
    drop(calendar);
    drop(service);
    assert_eq!(tokio::time::timeout(WAIT, mail_heard.recv()).await.expect("in time"), Some(Event::Ended));
    assert!(mail.open(View::Places).await.is_err(), "ended: nothing is sent again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_route_carries_what_it_needs_on_the_screen() {
    let folder = tempfile::tempdir().expect("a folder");
    let service = service(&folder);
    let (calendar, _) = Client::connect(service.path(), App::Calendar, None).await.expect("connected");
    let (_mail, mut mail_heard) = Client::connect(service.path(), App::Mail, None).await.expect("connected");
    // What a route needs on the screen (`one_list::needs`) goes with it: a composer alone for the routes that open one,
    // the core saying so where the sender did not, and a row's own word (Go To's) kept as it was.
    let new_message = Route::NewMessageTo { account: "u1".into(), to: vec!["a@example.com".into()], subject: String::new() };
    calendar.route(App::Mail, new_message.clone()).await.expect("sent");
    assert_eq!(
        tokio::time::timeout(WAIT, mail_heard.recv()).await.expect("in time"),
        Some(Event::Needing(new_message.clone(), Needs::Composer)),
        "a composer route needs a composer alone, though its sender said nothing"
    );
    calendar.route_needing(App::Mail, new_message.clone(), Needs::Composer).await.expect("sent");
    assert_eq!(tokio::time::timeout(WAIT, mail_heard.recv()).await.expect("in time"), Some(Event::Needing(new_message, Needs::Composer)), "a row's word is kept");
    calendar.route_needing(App::Mail, Route::ShowPlace { key: "all:inbox".into() }, Needs::Window).await.expect("sent");
    assert_eq!(
        tokio::time::timeout(WAIT, mail_heard.recv()).await.expect("in time"),
        Some(Event::Routed(Route::ShowPlace { key: "all:inbox".into() })),
        "a place is shown in the window"
    );
}

/// Go To's rows of a Listed answer, by title, and the answer's text.
pub(crate) fn listed(answer: &cera_wire::messages::GoToAnswer) -> (Vec<&str>, &str, u32) {
    match answer {
        cera_wire::messages::GoToAnswer::Listed { rows, text, level, .. } => (rows.iter().map(|row| row.title.as_str()).collect(), text.as_str(), level.depth),
        other => panic!("not a list: {other:?}"),
    }
}

/// Go To over the Mac's Mail window (cera_core::remote, Go To over the Mail window): the core reads the list's
/// selection, so its commands, Move to… and Label As… are rows on it, each saying what Enter does to how many (rule 5);
/// Enter on "Label As Travel" labels the rows selected, and a hover button's Move to… names its row in the title when
/// it is not the selection, the next row selected before the moved one leaves.
#[tokio::test(flavor = "multi_thread")]
async fn go_to_over_the_mail_window_acts_on_the_selection_and_a_hover_rows_picker_names_its_row() {
    use cera_core::places::Kind;
    use cera_wire::messages::{GoTo, GoToAnswer, GoToThen, Picker};
    use mail_core_api::services::proton::LabelType;
    let fake = crate::pickers::threads_with(vec![crate::pickers::label("f-receipts", "Receipts", LabelType::Folder)]).await;
    crate::pickers::proton_labels(&fake).await;
    {
        let (core, account) = fake.sign_in().await;
        account.threads(10, WAIT).await.expect("the threads");
        assert!(account.system_place(Kind::Inbox).await.expect("the store").is_some());
        fake.settled_count().await;
        drop(account);
        drop(core);
    }
    let process = process(&fake).await;
    let (mail, mut events) = app(&process, App::Mail).await;
    let go = async |go: GoTo| tokio::time::timeout(WAIT, mail.go_to(go)).await.expect("in time").expect("answered");
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = until(&mut inbox, |rows| messages(rows).len() == 2).await;
    let lines = messages(&rows);
    // The Mac's list shows messages here: First's message has Later and Bills, Second's Bills alone.
    let later = |line: &&cera_wire::views::MessageLine| line.chips.iter().any(|chip| chip.name == "Later");
    let first = lines.iter().find(later).expect("First").key.clone();
    let second = lines.iter().find(|line| !later(line)).expect("Second").key.clone();

    // Nothing selected: the selection's verbs are left out, never dimmed (rule 10); New Message joins Go To.
    let view = inbox.view();
    let open = |text: &str| GoTo::OpenMail { text: text.into(), view, day_first: true, rows: Vec::new() };
    let answer = go(open("label")).await;
    let (titles, _, _) = listed(&answer);
    assert!(!titles.iter().any(|title| title.starts_with("Label As")), "{titles:?}");
    let answer = go(open("new message")).await;
    let (titles, _, _) = listed(&answer);
    assert_eq!(titles.first().copied(), Some("New Message"), "{titles:?}");
    go(GoTo::Close).await;

    // First selected: its labels counted, the rows say what Enter does.
    mail.select(view, vec![first.clone()]).await.expect("said");
    next_event(&mut events, |event| matches!(event, Event::Selected { .. }).then_some(())).await;
    let answer = go(open("label")).await;
    let (titles, _, _) = listed(&answer);
    for present in ["Label As…", "Label As Travel", "Remove Label Later", "Remove Label Bills"] {
        assert!(titles.contains(&present), "{present}: {titles:?}");
    }
    assert!(!titles.contains(&"Label As Later"), "Later is on the one row selected already: {titles:?}");
    // A message to the account alone: Reply All is left out, read from the store, never offered to be refused.
    let answer = go(GoTo::Type { text: "reply".into() }).await;
    let (titles, _, _) = listed(&answer);
    assert!(titles.contains(&"Reply") && !titles.contains(&"Reply All"), "{titles:?}");
    let answer = go(GoTo::Type { text: "move".into() }).await;
    let (titles, _, _) = listed(&answer);
    assert!(titles.contains(&"Move to…"), "{titles:?}");
    let answer = go(GoTo::Type { text: "label as travel".into() }).await;
    let (titles, _, _) = listed(&answer);
    assert_eq!(titles.first().copied(), Some("Label As Travel"), "{titles:?}");
    let done = go(GoTo::Enter { text: "label as travel".into(), shown_for: "label as travel".into(), at: 0 }).await;
    let GoToAnswer::Done { then: Some(GoToThen::Act { act, said, .. }) } = &done else { panic!("not done: {done:?}") };
    assert_eq!((act.as_str(), said.as_deref()), ("said", Some("Message labelled Travel")), "{done:?}");
    fake.waits_for("the label", |request| request.url.path().ends_with("/mail/v4/messages/label")).await;

    // Move to… from Second's hover button, First still selected: the title names the row it acts on.
    let opened = go(GoTo::OpenPicker { picker: Picker::Move, rows: vec![second.clone()], text: String::new(), view: Some(view) }).await;
    let GoToAnswer::Listed { level, rows, .. } = &opened else { panic!("not a list: {opened:?}") };
    assert_eq!(level.title, "Move “Mail with test body” to…", "the row named, not the selection");
    let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
    assert!(titles.contains(&"Move to Receipts") && !titles.contains(&"Move to Inbox"), "not where the row is: {titles:?}");
    let answer = go(GoTo::Type { text: "receipts".into() }).await;
    let (titles, _, _) = listed(&answer);
    assert_eq!(titles.first().copied(), Some("Move to Receipts"), "{titles:?}");
    let done = go(GoTo::Enter { text: "receipts".into(), shown_for: "receipts".into(), at: 0 }).await;
    assert!(matches!(&done, GoToAnswer::Done { then: Some(GoToThen::Act { act, .. }) } if act == "said"), "{done:?}");
    until(&mut inbox, |rows| messages(rows).len() == 1).await;
    fake.waits_for("the move", |request| {
        request.url.path().ends_with("/mail/v4/messages/label")
            && serde_json::from_slice::<serde_json::Value>(&request.body).is_ok_and(|body| body["LabelID"] == "f-receipts")
    })
    .await;

    // The same picker on the selection itself names nothing: the selection is what the list shows selected.
    let opened = go(GoTo::OpenPicker { picker: Picker::Label, rows: vec![first.clone()], text: String::new(), view: Some(view) }).await;
    let GoToAnswer::Listed { level, .. } = &opened else { panic!("not a list: {opened:?}") };
    assert_eq!(level.title, "Label As…");
    go(GoTo::Close).await;

    // A message's own "…" menu offers both pickers, which the app opens on that message (MC).
    let mut reading = mail.open(View::Conversation { key: first.clone(), whole: false }).await.expect("open");
    let rows = until(&mut reading, |rows| !cards(rows).is_empty()).await;
    let menu = &cards(&rows)[0].menu;
    for title in ["Move to…", "Label As…"] {
        assert!(menu.iter().any(|item| item.title == title && item.served), "{title}: {menu:?}");
    }
    process.quit();
}

/// A viewer (a conversation in a window of its own, with no list) says what its one message can have done to it, as the
/// Mail window's selection does for its rows (`cera_core::remote::conversation::viewer_selection`): the way of each verb
/// that applies on, the other left out, what a viewer has no use for (a list's steps and filter, another window) off or
/// absent, everything off for a message that is not there; said again as the message's marks change.
#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_says_what_its_one_message_can_have_done_to_it_and_again_as_its_marks_change() {
    let (fake, _) = kept_inbox(&["m-0", "m-1"]).await;
    fake.proton.mock_put_messages_read(proton_ids(&["m-0"]), vec![]).await;
    recounts_the_inbox(&fake).await;
    let process = process(&fake).await;
    let (mail, mut events) = app(&process, App::Mail).await;
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = until(&mut inbox, |rows| messages(rows).len() == 2).await;
    let key = messages(&rows)[0].key.clone();

    let mut viewer = mail.open(View::Conversation { key: key.clone(), whole: false }).await.expect("open");
    until(&mut viewer, |rows| !cards(rows).is_empty()).await;
    let view = viewer.view();
    let said = async |events: &mut UnboundedReceiver<Event>| {
        mail.select(view, vec![key.clone()]).await.expect("said");
        next_event(events, |event| match event {
            Event::Selected { view: from, selection } if from == view => Some(selection),
            _ => None,
        })
        .await
    };
    let selection = said(&mut events).await;
    for name in ["archive", "trash", "spam", "mark-read", "star", "move-to", "label-as", "reply", "reply-all", "forward"] {
        assert!(selection.on.iter().any(|on| on == name), "{name} is on: {selection:?}");
    }
    assert!(selection.hidden.iter().any(|name| name == "mark-unread") && !selection.on.iter().any(|name| name == "mark-unread"), "{selection:?}");
    for name in ["open-in-window", "delete-forever"] {
        assert!(selection.off.iter().any(|off| off == name), "{name} is off in a viewer: {selection:?}");
    }
    for name in ["next-message", "previous-message", "sort-date", "filter"] {
        assert!(!selection.on.iter().chain(&selection.off).any(|listed| listed == name), "{name} is a list's, not a viewer's: {selection:?}");
    }
    assert!(selection.menu.is_empty() && selection.several.is_none(), "a viewer has no context menu: {selection:?}");

    // Marked read, it says so: Mark as Unread now, and Mark as Read left out.
    let (_, outcome) = mail.command(Command { name: "mark-read".into(), rows: vec![key.clone()], ..Command::default() }).await.expect("answered");
    assert!(matches!(outcome, Outcome::Done { .. }), "{outcome:?}");
    let selection = tokio::time::timeout(WAIT, async {
        loop {
            let selection = said(&mut events).await;
            if selection.on.iter().any(|name| name == "mark-unread") {
                return selection;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the viewer's message reads as read");
    assert!(selection.hidden.iter().any(|name| name == "mark-read"), "{selection:?}");

    // A message that is not there: every command off, none on.
    let gone = format!("{TEST_USER_ID}/0/m999999");
    let mut nothing = mail.open(View::Conversation { key: gone.clone(), whole: false }).await.expect("open");
    let _ = tokio::time::timeout(Duration::from_millis(300), nothing.until(|_| false)).await;
    mail.select(nothing.view(), vec![gone]).await.expect("said");
    let empty = next_event(&mut events, |event| match event {
        Event::Selected { view, selection } if view == nothing.view() => Some(selection),
        _ => None,
    })
    .await;
    assert!(empty.on.is_empty(), "a message that is not there has nothing to do: {empty:?}");
    assert!(empty.off.iter().any(|name| name == "archive") && empty.off.iter().any(|name| name == "reply"), "{empty:?}");
    process.quit();
}

/// Mail's search over the wire (DESIGN.md, "Search"; `cera_core::remote::search`): the field's rows are the core's,
/// a message's row opens that message in its conversation, Return lists every result or the place alone, a token
/// naming a place takes the scope's switch away, a chip's × takes its token out, and from another app's window, and
/// from Go To's search row, the search goes to Cera Mail.
#[tokio::test(flavor = "multi_thread")]
async fn mail_search_over_the_wire_opens_what_it_found_and_lists_in_the_scope_shown() {
    use cera_wire::messages::{Find, FindAnswer, GoTo, GoToAnswer, GoToThen};
    use cera_wire::views::{SearchQuery, SearchToken};
    let (fake, _) = kept_inbox(&["Budget review", "Lunch on Friday"]).await;
    let process = process(&fake).await;
    let (mail, _events) = app(&process, App::Mail).await;
    let find = async |find: Find| tokio::time::timeout(WAIT, mail.find(find)).await.expect("in time").expect("answered");
    let words = |words: &str| SearchQuery { words: words.into(), tokens: Vec::new() };
    let suggested = |answer: FindAnswer| match answer {
        FindAnswer::Suggested(suggestions) => suggestions,
        other => panic!("not suggestions: {other:?}"),
    };

    // The first row lists every result; a message's row opens that message, in its conversation. (The fake's messages
    // are labelled Inbox alone, so the Inbox is searched.)
    find(Find::Open { query: SearchQuery::default(), place: Some("all:inbox".into()), narrow: true, here: "mail".into() }).await;
    let shown = suggested(find(Find::Type { words: "budget".into() }).await);
    assert_eq!(shown.rows.first().map(|row| row.title.as_str()), Some("Search Mail for “budget”"), "{shown:?}");
    assert_eq!(shown.placeholder, "Search Mail");
    let at = shown.rows.iter().position(|row| row.id.starts_with("message:")).unwrap_or_else(|| panic!("a message's row: {shown:?}"));
    let entered = find(Find::Enter { words: "budget".into(), shown_for: shown.shown_for.clone(), at: u32::try_from(at).expect("a row") }).await;
    let FindAnswer::Open { key } = entered else { panic!("not opened: {entered:?}") };
    assert!(key.contains("/0/m"), "{key}");
    let id: u64 = key.rsplit("/0/m").next().and_then(|id| id.parse().ok()).expect("its ID");
    let mut reading = mail.open(View::Conversation { key, whole: false }).await.expect("open");
    let rows = until(&mut reading, |rows| !cards(rows).is_empty()).await;
    assert!(cards(&rows).iter().any(|card| card.id == id), "the message found is in the conversation shown");

    // Return: every mailbox, the place a click away; the place alone where narrowed.
    let listed = |answer: FindAnswer| match answer {
        FindAnswer::Listing(listing) => listing,
        other => panic!("not a listing: {other:?}"),
    };
    let all = listed(find(Find::List { query: words("budget"), place: Some("all:inbox".into()), narrow: false }).await);
    let bar = all.bar.clone().expect("the scope's switch");
    assert_eq!((all.scope.as_deref(), all.highlight.as_deref(), bar.narrow), (None, None, false), "{all:?}");
    assert_eq!((bar.all.as_str(), bar.place.as_str(), bar.place_key.as_str()), ("All Mailboxes", "Inbox", "all:inbox"), "{bar:?}");
    let narrowed = listed(find(Find::List { query: words("budget"), place: Some("all:inbox".into()), narrow: true }).await);
    assert_eq!((narrowed.scope.as_deref(), narrowed.highlight.as_deref()), (Some("all:inbox"), Some("all:inbox")), "{narrowed:?}");
    assert!(narrowed.narrows && narrowed.bar.is_some_and(|bar| bar.narrow));
    let archive = SearchQuery { words: "test".into(), tokens: vec![SearchToken::Folder { name: "Archive".into() }] };
    let named = listed(find(Find::List { query: archive, place: Some("all:inbox".into()), narrow: true }).await);
    assert!(named.bar.is_none() && !named.narrows && named.scope.is_none(), "a folder's token names the place: {named:?}");

    // A chip's × takes its token out; typing opens the suggestions again.
    let attachments = SearchQuery { words: "test".into(), tokens: vec![SearchToken::Attachments] };
    let shown = suggested(find(Find::Open { query: attachments, place: None, narrow: false, here: "mail".into() }).await);
    assert_eq!((shown.chips.len(), shown.placeholder.as_str()), (1, "Add words"), "{shown:?}");
    assert!(shown.chips[0].remove.starts_with("Remove "), "{shown:?}");
    let shown = suggested(find(Find::Untoken { at: 0 }).await);
    assert!(shown.chips.is_empty() && shown.query.tokens.is_empty(), "{shown:?}");
    find(Find::Close).await;

    // From the Calendar's message mode, Return and a message go to Cera Mail.
    find(Find::Open { query: SearchQuery::default(), place: None, narrow: false, here: "calendar".into() }).await;
    let shown = suggested(find(Find::Type { words: "budget".into() }).await);
    let routed = find(Find::Enter { words: "budget".into(), shown_for: shown.shown_for, at: 0 }).await;
    assert!(matches!(&routed, FindAnswer::Show { route: Route::Search { query } } if query.words == "budget"), "{routed:?}");

    // Go To's search row: Cera Mail's search for the text, from every window.
    let answer = tokio::time::timeout(WAIT, mail.go_to(GoTo::Open { here: "calendar".into(), text: "budget".into() })).await.expect("in time").expect("answered");
    let GoToAnswer::Listed { rows, .. } = &answer else { panic!("not a list: {answer:?}") };
    let at = rows.iter().position(|row| row.id == "search:").unwrap_or_else(|| panic!("the search row: {rows:?}"));
    let done = tokio::time::timeout(WAIT, mail.go_to(GoTo::Enter { text: "budget".into(), shown_for: "budget".into(), at: u32::try_from(at).expect("a row") }))
        .await
        .expect("in time")
        .expect("answered");
    assert!(
        matches!(&done, GoToAnswer::Done { then: Some(GoToThen::Show { app: App::Mail, route: Route::Search { query }, .. }) } if query.words == "budget"),
        "{done:?}"
    );
    process.quit();
}

/// `snooze fri 14` typed whole at Go To's top level over the Mail window gives the row Snooze's level shows for `fri 14`,
/// first, and Enter snoozes the selection, as GNOME's top level does (docs/design/typed-times.md, "Decided", 3); a bare
/// `fri 14` gives no snooze row. Over a conversation's own window its message is the selection.
#[tokio::test(flavor = "multi_thread")]
async fn snooze_typed_whole_in_go_to_over_the_mail_window_or_a_viewer_snoozes_the_selection() {
    use cera_wire::messages::{GoTo, GoToAnswer, GoToThen};
    use mail_api::services::proton::common::ConversationId;
    let fake = crate::pickers::threads_listed(Vec::new(), true).await;
    {
        let (core, account) = fake.sign_in().await;
        account.threads(10, WAIT).await.expect("the threads");
        fake.settled_count().await;
        drop(account);
        drop(core);
    }
    let process = process(&fake).await;
    let (mail, mut events) = app(&process, App::Mail).await;
    let go = async |go: GoTo| tokio::time::timeout(WAIT, mail.go_to(go)).await.expect("in time").expect("answered");
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = until(&mut inbox, |rows| messages(rows).len() == 2).await;
    let first = messages(&rows).iter().find(|line| line.subject == "First").expect("First").key.clone();
    assert!(first.contains("/c"), "conversations listed: {first}");
    let view = inbox.view();
    mail.select(view, vec![first.clone()]).await.expect("said");
    next_event(&mut events, |event| matches!(event, Event::Selected { .. }).then_some(())).await;

    let answer = go(GoTo::OpenMail { text: "fri 14".into(), view, day_first: true, rows: Vec::new() }).await;
    let GoToAnswer::Listed { rows, .. } = &answer else { panic!("not a list: {answer:?}") };
    assert!(!rows.iter().any(|row| row.id.starts_with("snooze:")), "a bare time is no snooze: {rows:?}");
    go(GoTo::Close).await;
    // From the conversation's own window (Open in New Window), its message stands for the selection.
    let reading = mail.open(View::Conversation { key: first.clone(), whole: false }).await.expect("open");
    let answer = go(GoTo::OpenMail { text: "snooze fri 14".into(), view: reading.view(), day_first: true, rows: vec![first.clone()] }).await;
    let GoToAnswer::Listed { rows, .. } = &answer else { panic!("not a list: {answer:?}") };
    let row = rows.first().expect("a row");
    assert!(row.id.starts_with("snooze:at:") && row.title.contains("Fri"), "the typed moment first: {rows:?}");
    let until: u64 = row.id.trim_start_matches("snooze:at:").parse().expect("its moment");
    fake.proton.mock_put_conversations_snooze(vec![ConversationId::from("c-1")], until, vec![]).await;
    let done = go(GoTo::Enter { text: "snooze fri 14".into(), shown_for: "snooze fri 14".into(), at: 0 }).await;
    let GoToAnswer::Done { then: Some(GoToThen::Act { act, said, .. }) } = &done else { panic!("not done: {done:?}") };
    assert_eq!(act, "said");
    assert!(said.as_deref().is_some_and(|said| said.contains("snoozed until")), "{done:?}");
    fake.waits_for("the snooze", |request| request.url.path().ends_with("/mail/v4/conversations/snooze")).await;
    process.quit();
}

/// Go To in one app's window over the wire (docs/design/mac-process-model.md, 4): the core's rows, ranked and learned
/// as GNOME's, a person's actions in place, Escape back, Enter acting on the rows of the text in the field (rule 7),
/// the other apps reached by a route, a pick known in every app, and Forget What Go To Has Learned.
#[tokio::test(flavor = "multi_thread")]
async fn go_to_over_the_wire_is_the_one_list_of_every_app() {
    use cera_wire::messages::{GoTo, GoToAnswer, GoToThen};
    // In All Mail too, where Go To finds the people who wrote (`OpenAccount::gather`).
    let mut message = inbox_message("m-0", "m-0", 1_700_000_400, true);
    {
        use mail_common::datatypes::SystemLabelId as _;
        message.label_ids.extend([mail_core_api::services::proton::LabelId::all_mail(), mail_core_api::services::proton::LabelId::almost_all_mail()]);
    }
    let (fake, _) = kept(vec![message]).await;
    let process = process(&fake).await;
    let (mail, _events) = app(&process, App::Mail).await;
    let go = async |client: &Client, go: GoTo| tokio::time::timeout(WAIT, client.go_to(go)).await.expect("in time").expect("answered");

    let top = go(&mail, GoTo::Open { here: "mail".into(), text: String::new() }).await;
    let (titles, text, depth) = listed(&top);
    assert_eq!((text, depth), ("", 0));
    assert!(titles.contains(&"Go to Inbox"), "the places: {titles:?}");
    assert!(!titles.contains(&"Go to Mail"), "not the window it is in");
    // What waits for a window not built on the Mac is left out, never dimmed (rule 10).
    assert!(!titles.iter().any(|title| title.starts_with("Search Mail")), "{titles:?}");
    let GoToAnswer::Listed { rows, .. } = &top else { unreachable!() };
    assert!(rows.iter().all(|row| !row.held), "nothing dimmed");

    // Typed, ranked as GNOME ranks; the key that does the same, as the Mac's menus draw it.
    let typed = go(&mail, GoTo::Type { text: "calendar".into() }).await;
    let GoToAnswer::Listed { rows, .. } = &typed else { panic!("{typed:?}") };
    assert_eq!((rows[0].title.as_str(), rows[0].key.as_deref(), rows[0].kind.as_str()), ("Go to Calendar", Some("⌥⌘2"), "Command"));
    let done = go(&mail, GoTo::Enter { text: "calendar".into(), shown_for: "calendar".into(), at: 0 }).await;
    assert_eq!(
        done,
        GoToAnswer::Done { then: Some(GoToThen::Show { app: App::Calendar, route: Route::Present, needs: Needs::Window }) },
        "Cera Calendar comes forward, the app in front yielding to it"
    );

    // A person (the sender of the mail on this computer) opens their actions in place; Escape goes back.
    go(&mail, GoTo::Open { here: "mail".into(), text: String::new() }).await;
    let person = go(&mail, GoTo::Type { text: "a@example.com".into() }).await;
    let GoToAnswer::Listed { rows, .. } = &person else { panic!("{person:?}") };
    assert_eq!((rows[0].title.as_str(), rows[0].opens, rows[0].initials.as_deref()), ("A", true, Some("A")), "{rows:?}");
    let level = go(&mail, GoTo::Enter { text: "a@example.com".into(), shown_for: "a@example.com".into(), at: 0 }).await;
    let GoToAnswer::Listed { level: head, rows, text, .. } = &level else { panic!("{level:?}") };
    assert_eq!((head.depth, head.header.clone(), text.as_str()), (1, Some(("A".to_owned(), "a@example.com".to_owned())), ""));
    let actions: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(
        actions,
        ["Show Mail", "New Message", "Add to Contacts…", "Add to Existing Contact…", "New Event With…", "Copy Address"],
        "what the Mac does for a person"
    );
    let shown = go(&mail, GoTo::Enter { text: String::new(), shown_for: String::new(), at: 0 }).await;
    assert_eq!(
        shown,
        GoToAnswer::Done {
            then: Some(GoToThen::Show {
                app: App::Mail,
                route: Route::Search { query: SearchQuery { words: "a@example.com".into(), tokens: vec![] } },
                needs: Needs::Window,
            })
        },
        "Show Mail searches Mail for the person's address"
    );
    go(&mail, GoTo::Open { here: "mail".into(), text: String::new() }).await;
    go(&mail, GoTo::Type { text: "a@example.com".into() }).await;
    go(&mail, GoTo::Enter { text: "a@example.com".into(), shown_for: "a@example.com".into(), at: 0 }).await;
    let back = go(&mail, GoTo::Back).await;
    assert_eq!(listed(&back).1, "a@example.com", "the level below, with its text");
    assert_eq!(go(&mail, GoTo::Back).await, GoToAnswer::Closed, "at the top, Escape closes");
    go(&mail, GoTo::Open { here: "mail".into(), text: "a@example.com".into() }).await;
    go(&mail, GoTo::Enter { text: "a@example.com".into(), shown_for: "a@example.com".into(), at: 0 }).await;
    let adding = go(&mail, GoTo::Enter { text: String::new(), shown_for: String::new(), at: 2 }).await;
    // The account they were met in: the fake's one account, whose mail they sent.
    let GoToAnswer::Done { then: Some(GoToThen::Show { route: Route::AddToContacts { account: Some(user), .. }, .. }) } = &adding else { panic!("{adding:?}") };
    let user = user.clone();
    assert_eq!(
        adding,
        GoToAnswer::Done {
            then: Some(GoToThen::Show { app: App::Contacts, route: Route::AddToContacts { name: "A".into(), address: "a@example.com".into(), account: Some(user.clone()) }, needs: Needs::Window })
        },
        "a new card in Contacts, filled with their name and address, in the account they were met in"
    );
    // Add to Existing Contact…: the contacts the address may join, a level of its own (the fake's account has none).
    go(&mail, GoTo::Open { here: "mail".into(), text: "a@example.com".into() }).await;
    go(&mail, GoTo::Enter { text: "a@example.com".into(), shown_for: "a@example.com".into(), at: 0 }).await;
    let existing = go(&mail, GoTo::Enter { text: String::new(), shown_for: String::new(), at: 3 }).await;
    let GoToAnswer::Listed { level: head, rows, .. } = &existing else { panic!("{existing:?}") };
    assert_eq!((head.depth, rows.len()), (2, 0), "{existing:?}");
    go(&mail, GoTo::Close).await;
    go(&mail, GoTo::Open { here: "mail".into(), text: "a@example.com".into() }).await;
    go(&mail, GoTo::Enter { text: "a@example.com".into(), shown_for: "a@example.com".into(), at: 0 }).await;
    let with = go(&mail, GoTo::Enter { text: String::new(), shown_for: String::new(), at: 4 }).await;
    assert_eq!(
        with,
        GoToAnswer::Done { then: Some(GoToThen::Show { app: App::Calendar, route: Route::NewEventWith { name: "A".into(), address: "a@example.com".into(), account: Some(user.clone()) }, needs: Needs::Window }) },
        "the new event's card in Cera Calendar, the person invited"
    );
    go(&mail, GoTo::Open { here: "mail".into(), text: "a@example.com".into() }).await;
    go(&mail, GoTo::Enter { text: "a@example.com".into(), shown_for: "a@example.com".into(), at: 0 }).await;
    let copied = go(&mail, GoTo::Enter { text: String::new(), shown_for: String::new(), at: 5 }).await;
    assert_eq!(
        copied,
        GoToAnswer::Done { then: Some(GoToThen::Act { act: "copy".into(), value: "a@example.com".into(), said: Some("Address copied".into()) }) }
    );

    // The person popover on a name: the person's level at once, their card on top, in the core's one order whatever
    // Go To learned, Escape closing it.
    let opening = GoTo::OpenPerson { here: "mail".into(), name: "A".into(), address: "a@example.com".into(), account: Some(user.clone()), event: None };
    let popover = go(&mail, opening.clone()).await;
    let GoToAnswer::Listed { level: head, rows, .. } = &popover else { panic!("{popover:?}") };
    let card = head.card.clone().expect("the person's card");
    assert_eq!((card.name.as_str(), card.initials.as_str(), card.address.as_deref()), ("A", "A", Some("a@example.com")));
    let actions: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!((head.depth, actions), (0, vec!["Show Mail", "New Message", "Add to Contacts…", "Add to Existing Contact…", "New Event With…", "Copy Address"]));
    assert_eq!(go(&mail, GoTo::Back).await, GoToAnswer::Closed, "Escape at the popover's level closes it");
    go(&mail, opening).await;
    let writing = go(&mail, GoTo::Enter { text: String::new(), shown_for: String::new(), at: 1 }).await;
    assert_eq!(
        writing,
        GoToAnswer::Done {
            then: Some(GoToThen::Show { app: App::Mail, route: Route::NewMessageTo { account: user.clone(), to: vec!["a@example.com".into()], subject: String::new() }, needs: Needs::Composer })
        },
        "a composer alone to them, from the account they were met in, from the account they were met in"
    );

    // Return pressed before the rows of the text came: the text's first row, never the empty field's.
    go(&mail, GoTo::Open { here: "mail".into(), text: String::new() }).await;
    let quick = go(&mail, GoTo::Enter { text: "go to contacts".into(), shown_for: String::new(), at: 2 }).await;
    assert_eq!(quick, GoToAnswer::Done { then: Some(GoToThen::Show { app: App::Contacts, route: Route::Present, needs: Needs::Window }) });

    // What one app learns the others have: the core keeps it once.
    let (calendar, _) = app(&process, App::Calendar).await;
    let opened = go(&calendar, GoTo::Open { here: "calendar".into(), text: String::new() }).await;
    // Go to Contacts was used after A's actions, so it heads the list: the one most lately used first, however close in time.
    assert_eq!(listed(&opened).0[..2], ["Go to Contacts", "A"], "used most lately, in another app");
    let place = go(&calendar, GoTo::Enter { text: "inbox".into(), shown_for: String::new(), at: 0 }).await;
    assert_eq!(place, GoToAnswer::Done { then: Some(GoToThen::Show { app: App::Mail, route: Route::ShowPlace { key: "all:inbox".into() }, needs: Needs::Window }) });

    // Forget What Go To Has Learned: every app's lists in the first run's order again.
    let (_, forgot) = calendar.command(Command { name: "forget-go-to".into(), ..Command::default() }).await.expect("answered");
    assert_eq!(forgot, Outcome::Done { changed: vec![] });
    let fresh = go(&mail, GoTo::Open { here: "mail".into(), text: String::new() }).await;
    assert_eq!(listed(&fresh).0[0], "Go to Inbox", "the places first, as on a first run");
    assert_eq!(go(&mail, GoTo::Close).await, GoToAnswer::Closed);
    assert!(matches!(go(&mail, GoTo::Type { text: "x".into() }).await, GoToAnswer::Refused { .. }), "closed: nothing to list");
}

/// A fake Proton whose account holds two contacts and a group (Bob in it), signed in once and kept, as [`kept`].
pub(crate) async fn kept_contacts() -> FakeProton {
    let fake = crate::contacts::grouped_contacts().await;
    let (core, account) = fake.sign_in().await;
    fake.settled_count().await;
    drop(account);
    drop(core);
    fake
}

/// The Contacts app's views over the wire: the sidebar with its group and its New Group row, the list under its letters
/// for All Contacts, a group and a word typed, and the card of a contact (its name and the address the list knows
/// until the card is read), everything from the store.
#[tokio::test(flavor = "multi_thread")]
async fn the_contacts_app_sees_the_sidebar_the_list_and_a_card() {
    let fake = kept_contacts().await;
    let process = process(&fake).await;
    let (contacts, _events) = app(&process, App::Contacts).await;

    let mut sidebar = contacts.open(View::ContactsSidebar).await.expect("open");
    let rows = until(&mut sidebar, |rows| matches!(rows, Rows::ContactsSidebar(rows) if rows.iter().any(|row| row.kind == "group"))).await;
    let Rows::ContactsSidebar(rows) = rows else { panic!("not the sidebar") };
    let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
    let group_key = format!("group:{TEST_USER_ID}/g-friends");
    assert_eq!(keys.first().copied(), Some("all"));
    assert!(keys.contains(&group_key.as_str()) && keys.contains(&format!("new-group:{TEST_USER_ID}").as_str()), "{keys:?}");
    let group = rows.iter().find(|row| row.key == group_key).expect("the group");
    assert_eq!((group.name.as_str(), group.count, group.colour.as_deref()), ("Friends", Some(1), Some("#8080FF")));

    let list = |place: &str, find: &str| View::Contacts { place: place.into(), find: find.into(), order: ListOrder::FirstName, style: NameStyle::FirstLast };
    let mut all = contacts.open(list("all", "")).await.expect("open");
    let rows = until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.len() == 2)).await;
    let Rows::Contacts(rows) = rows else { panic!("not the list") };
    assert_eq!(rows.iter().map(|row| (row.heading.as_str(), row.title.as_str())).collect::<Vec<_>>(), [("A", "Alice"), ("B", "Bob")]);
    assert_eq!(rows[1].detail.as_deref(), Some("bob@example.com"));
    let bob = rows[1].clone();
    assert_eq!(bob.key, format!("{TEST_USER_ID}/{}", bob.id));

    let mut friends = contacts.open(list(&group_key, "")).await.expect("open");
    let rows = until(&mut friends, |_| true).await;
    let Rows::Contacts(rows) = rows else { panic!("not the list") };
    assert_eq!(rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Bob"], "the group's members alone");

    let mut found = contacts.open(list("all", "zzz")).await.expect("open");
    let rows = until(&mut found, |_| true).await;
    let Rows::Contacts(rows) = rows else { panic!("not the list") };
    assert_eq!((rows[0].kind.as_str(), rows[0].title.as_str()), ("note", "No Results"));

    let mut card = contacts.open(View::Card { key: bob.key.clone() }).await.expect("open");
    let rows = until(&mut card, |rows| matches!(rows, Rows::Card(rows) if rows.iter().any(|row| row.kind == "head"))).await;
    let Rows::Card(rows) = rows else { panic!("not the card") };
    let head = rows.iter().find(|row| row.kind == "head").expect("the head");
    assert_eq!(head.value, "Bob");
    assert!(rows.iter().any(|row| row.kind == "line" && row.value == "bob@example.com" && row.acts.contains(&"new-message".to_owned())), "{rows:?}");
}

/// The fake Proton keeps the one contact made, "c-new", as it is sent, and deletes it when asked.
pub(crate) async fn keeping_one_contact(fake: &FakeProton) {
    use crate::contacts::{Kept, Serve};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let kept = Kept::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(kept.clone()).mount(fake.server()).await;
    Mock::given(method("GET")).and(path("/api/contacts/v4/contacts/c-new")).respond_with(Serve(kept.clone())).mount(fake.server()).await;
    Mock::given(method("PUT"))
        .and(path("/api/contacts/v4/contacts/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1001, "Responses": [{ "ID": "c-new", "Response": { "Code": 1000 } }] })))
        .mount(fake.server())
        .await;
}

/// The Contacts app's changes over the wire: a contact made from a form and listed, edited from its own form, taken
/// back with Undo, and deleted after asking; every word the core's.
#[tokio::test(flavor = "multi_thread")]
async fn the_contacts_app_makes_edits_undoes_and_deletes_a_contact() {
    use cera_wire::messages::{ContactsAnswer, ContactsRequest};
    let fake = kept_contacts().await;
    keeping_one_contact(&fake).await;
    let process = process(&fake).await;
    let (contacts, _events) = app(&process, App::Contacts).await;
    let list = View::Contacts { place: "all".into(), find: String::new(), order: ListOrder::FirstName, style: NameStyle::FirstLast };
    let mut all = contacts.open(list).await.expect("open");
    until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.len() == 2)).await;

    let ContactsAnswer::Form { account, id, title, form, accounts, .. } = contacts.contacts(ContactsRequest::Form { key: None, account: None }).await.expect("answer") else {
        panic!("a new contact's form");
    };
    assert_eq!((id, title.as_str(), accounts.len()), (None, "New Contact", 1));
    assert_eq!(account, TEST_USER_ID);

    let mut typed = form.clone();
    typed.name = "Cera test: Carol".into();
    typed.emails = vec!["carol@example.com".into()];
    let saved = contacts.contacts(ContactsRequest::Save { account: account.clone(), id: None, shown: form, typed }).await.expect("answer");
    let ContactsAnswer::Done { said, key: Some(key), undo } = saved else { panic!("not saved: {saved:?}") };
    assert_eq!((said.as_str(), undo), ("Contact added", true));
    let rows = until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.iter().any(|row| row.title == "Cera test: Carol"))).await;
    assert!(matches!(rows, Rows::Contacts(_)));

    // Its form is what was typed; changing the name and saving says "Contact saved".
    let ContactsAnswer::Form { id, form, .. } = contacts.contacts(ContactsRequest::Form { key: Some(key.clone()), account: None }).await.expect("answer") else {
        panic!("the contact's form");
    };
    assert_eq!(form.emails, ["carol@example.com"]);
    let mut typed = form.clone();
    typed.name = "Cera test: Carol Two".into();
    let unchanged = contacts.contacts(ContactsRequest::Save { account: account.clone(), id, shown: form.clone(), typed: form.clone() }).await.expect("answer");
    assert_eq!(unchanged, ContactsAnswer::Unchanged);
    let saved = contacts.contacts(ContactsRequest::Save { account: account.clone(), id, shown: form, typed }).await.expect("answer");
    assert!(matches!(&saved, ContactsAnswer::Done { said, .. } if said == "Contact saved"), "{saved:?}");
    until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.iter().any(|row| row.title == "Cera test: Carol Two"))).await;

    // Undo takes the edit back, then the making: the contact goes.
    let undone = contacts.contacts(ContactsRequest::Undo { anyway: false }).await.expect("answer");
    assert!(matches!(&undone, ContactsAnswer::Done { said, undo: true, .. } if said == "Change undone"), "{undone:?}");
    until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.iter().any(|row| row.title == "Cera test: Carol"))).await;
    let undone = contacts.contacts(ContactsRequest::Undo { anyway: false }).await.expect("answer");
    assert!(matches!(&undone, ContactsAnswer::Done { undo: false, .. }), "{undone:?}");
    until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.len() == 2)).await;
    let nothing = contacts.contacts(ContactsRequest::Undo { anyway: false }).await.expect("answer");
    assert!(matches!(&nothing, ContactsAnswer::Refused { words, .. } if words.starts_with("Nothing to undo")), "{nothing:?}");

    // Deleting asks first, naming the contact, and is not undone.
    let Rows::Contacts(rows) = until(&mut all, |_| true).await else { panic!("not the list") };
    let bob = rows.iter().find(|row| row.title == "Bob").expect("Bob").key.clone();
    let asked = contacts.contacts(ContactsRequest::Delete { keys: vec![bob.clone()], asked: false, style: NameStyle::FirstLast }).await.expect("answer");
    assert!(matches!(&asked, ContactsAnswer::Ask { question } if question.title == "Delete “Bob”?"), "{asked:?}");
}

/// Go To over the Contacts window (rule 10, DESIGN.md "What Go To is for, and its rules": from what is on the screen,
/// can the person tell exactly what Enter will do, without remembering anything done earlier in the list?): the rows
/// are the commands that apply to what is selected, each titled with whose card it acts on, only those the Mac does;
/// Enter says which command the app does, and nothing is dimmed.
#[tokio::test(flavor = "multi_thread")]
async fn go_to_over_the_contacts_window_offers_the_commands_that_apply_to_what_is_selected() {
    use cera_wire::messages::{ContactsFacts, GoTo, GoToAnswer, GoToThen};
    let fake = kept_contacts().await;
    let process = process(&fake).await;
    let (contacts, _events) = app(&process, App::Contacts).await;
    let list = View::Contacts { place: "all".into(), find: String::new(), order: ListOrder::FirstName, style: NameStyle::FirstLast };
    let mut all = contacts.open(list).await.expect("open");
    let Rows::Contacts(rows) = until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.len() == 2)).await else { panic!("the list") };
    let (alice, bob) = (rows[0].key.clone(), rows[1].key.clone());
    let go = async |facts: ContactsFacts, text: &str| {
        let answer = tokio::time::timeout(WAIT, contacts.go_to(GoTo::OpenContacts { text: text.into(), facts })).await.expect("in time").expect("answered");
        let GoToAnswer::Listed { rows, .. } = answer else { panic!("not a list: {answer:?}") };
        rows
    };
    let facts = |selection: Vec<String>| ContactsFacts { selection, place: "all".into(), sidebar: true, editing: false, order: ListOrder::FirstName, style: NameStyle::FirstLast };

    // What a typed word lists, as titles (an empty query lists only what was used lately, never every command).
    let titles_of = async |facts: ContactsFacts, text: &str| -> Vec<String> { go(facts, text).await.into_iter().map(|row| row.title).collect() };

    // Nothing selected: the commands that need no selection are there, the ones that need one are not.
    for (text, present) in [("import", "Import Contacts…"), ("export", "Export All Contacts…"), ("duplicates", "Look for Duplicates…"), ("clipboard", "New Contact from Clipboard"), ("new contact", "New Contact")] {
        let titles = titles_of(facts(vec![]), text).await;
        assert!(titles.iter().any(|title| title == present), "{present}: {titles:?}");
    }
    for (text, absent) in [("delete", "Delete"), ("merge", "Merge"), ("share", "Share"), ("edit", "Edit")] {
        let titles = titles_of(facts(vec![]), text).await;
        assert!(!titles.iter().any(|title| title.starts_with(absent)), "{absent}: nothing selected: {titles:?}");
    }
    // New Event With… opens Cera Calendar's new event's card (10G); Show Mail waits for Mail's search, left out, never
    // dimmed.
    let titles = titles_of(facts(vec![bob.clone()]), "new event").await;
    assert!(titles.iter().any(|title| title.starts_with("New Event With")), "{titles:?}");
    let titles = titles_of(facts(vec![bob.clone()]), "show mail").await;
    assert!(!titles.iter().any(|title| title.starts_with("Show Mail with")), "{titles:?}");
    assert!(go(facts(vec![]), "import").await.iter().all(|row| !row.held), "nothing dimmed");

    // Two contacts selected: they can be merged, deleted and put in a group together; each row says how many.
    let both = vec![alice.clone(), bob.clone()];
    for (text, present) in [("merge", "Merge 2 Contacts…"), ("delete", "Delete 2 Contacts…"), ("group", "Add 2 Contacts to Group…"), ("export", "Export 2 Contacts…")] {
        let titles = titles_of(facts(both.clone()), text).await;
        assert!(titles.iter().any(|title| title == present), "{present}: {titles:?}");
    }
    assert!(!titles_of(facts(both), "share").await.iter().any(|title| title.contains("QR")), "one card at a time");

    // One selected: its name is in each title, so the person can tell whose card Enter acts on.
    for (text, present) in [("delete", "Delete “Bob”…"), ("share", "Share “Bob” as QR Code…"), ("export", "Export “Bob”…"), ("copy address", "Copy Address of “Bob”"), ("new message", "New Message to “Bob”")] {
        let titles = titles_of(facts(vec![bob.clone()]), text).await;
        assert!(titles.iter().any(|title| title == present), "{present}: {titles:?}");
    }

    // Enter on a command: the app does it, as its menu does.
    let typed = go(facts(vec![]), "import").await;
    assert_eq!(typed[0].title, "Import Contacts…");
    let done = tokio::time::timeout(WAIT, contacts.go_to(GoTo::Enter { text: "import".into(), shown_for: "import".into(), at: 0 })).await.expect("in time").expect("answered");
    assert_eq!(done, GoToAnswer::Done { then: Some(GoToThen::Act { act: "command".into(), value: "import-contacts".into(), said: None }) });

    // Mail's Go To has none of the Contacts window's commands.
    let (mail, _events) = app(&process, App::Mail).await;
    let top = tokio::time::timeout(WAIT, mail.go_to(GoTo::Open { here: "mail".into(), text: "import".into() })).await.expect("in time").expect("answered");
    let (titles, _, _) = listed(&top);
    assert!(!titles.contains(&"Import Contacts…"), "{titles:?}");
}

/// Several contacts put in a group at once over the wire (one request for every address not in it yet, one Undo for the
/// lot), the groups to choose from with the sheet's words, and what cannot be offered said.
#[tokio::test(flavor = "multi_thread")]
async fn the_contacts_app_adds_several_contacts_to_a_group_and_takes_it_back() {
    use cera_wire::messages::{ContactsAnswer, ContactsRequest};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let fake = kept_contacts().await;
    let batch = |id: &str| serde_json::json!({ "Code": 1001, "Responses": [{ "ID": id, "Response": { "Code": 1000 } }] });
    for (verb, at, id) in [("PUT", "/api/contacts/v4/contacts/emails/label", "e-alice"), ("PUT", "/api/contacts/v4/contacts/emails/unlabel", "e-alice")] {
        Mock::given(method(verb)).and(path(at)).respond_with(ResponseTemplate::new(200).set_body_json(batch(id))).mount(fake.server()).await;
    }
    let process = process(&fake).await;
    let (contacts, _events) = app(&process, App::Contacts).await;
    let list = View::Contacts { place: "all".into(), find: String::new(), order: ListOrder::FirstName, style: NameStyle::FirstLast };
    let mut all = contacts.open(list).await.expect("open");
    let Rows::Contacts(rows) = until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.len() == 2)).await else { panic!("the list") };
    let alice = rows[0].key.clone();
    let friends = format!("group:{TEST_USER_ID}/g-friends");

    let answer = contacts.contacts(ContactsRequest::Groups { keys: vec![alice.clone()], style: NameStyle::FirstLast }).await.expect("answer");
    let ContactsAnswer::Groups { title, groups, .. } = answer else { panic!("groups: {answer:?}") };
    assert_eq!(title, "Add “Alice” to a Group");
    assert_eq!((groups[0].key.as_str(), groups[0].name.as_str(), groups[0].members), (friends.as_str(), "Friends", 1));

    let done = contacts.contacts(ContactsRequest::AddToGroup { keys: vec![alice.clone()], group: friends.clone() }).await.expect("answer");
    assert!(matches!(&done, ContactsAnswer::Done { said, undo: true, .. } if said == "Added to “Friends”"), "{done:?}");
    let again = contacts.contacts(ContactsRequest::AddToGroup { keys: vec![alice.clone()], group: friends.clone() }).await.expect("answer");
    assert!(matches!(&again, ContactsAnswer::Done { said, .. } if said == "Already in “Friends”"), "{again:?}");
    let undone = contacts.contacts(ContactsRequest::Undo { anyway: false }).await.expect("answer");
    assert!(matches!(&undone, ContactsAnswer::Done { said, .. } if said == "Change undone"), "{undone:?}");
    let across = contacts.contacts(ContactsRequest::AddToGroup { keys: vec![alice, "other/1".into()], group: friends }).await.expect("answer");
    assert!(matches!(&across, ContactsAnswer::Refused { words, .. } if words.starts_with("Contacts join only")), "{across:?}");
}

/// A card shared as a code over the wire is the modules with their quiet edge, drawn by the app as they are, and says what
/// is not in it; a contact whose card is not stored is not shared; the pictures asked for are those the store holds.
#[tokio::test(flavor = "multi_thread")]
async fn the_contacts_app_shares_a_card_as_a_code() {
    use cera_wire::messages::{ContactsAnswer, ContactsRequest};
    let fake = kept_contacts().await;
    keeping_one_contact(&fake).await;
    let process = process(&fake).await;
    let (contacts, _events) = app(&process, App::Contacts).await;
    let list = View::Contacts { place: "all".into(), find: String::new(), order: ListOrder::FirstName, style: NameStyle::FirstLast };
    let mut all = contacts.open(list).await.expect("open");
    until(&mut all, |rows| matches!(rows, Rows::Contacts(rows) if rows.len() == 2)).await;
    let ContactsAnswer::Form { account, form, .. } = contacts.contacts(ContactsRequest::Form { key: None, account: None }).await.expect("answer") else { panic!("a form") };
    let mut typed = form.clone();
    typed.name = "Cera test: Eve".into();
    typed.emails = vec!["eve@example.com".into()];
    let ContactsAnswer::Done { key: Some(key), .. } = contacts.contacts(ContactsRequest::Save { account, id: None, shown: form, typed }).await.expect("answer") else { panic!("made") };

    let shared = contacts.contacts(ContactsRequest::Share { key: key.clone() }).await.expect("answer");
    let ContactsAnswer::Shared { name, label, caption, side, dark, note } = shared else { panic!("shared: {shared:?}") };
    assert_eq!((name.as_str(), label.as_str(), note), ("Cera test: Eve", "QR code of the card of Cera test: Eve", None));
    assert!(caption.starts_with("Scan it with a phone's camera"), "{caption}");
    assert_eq!(dark.len(), (side * side) as usize);
    assert!(side >= 21 + 8, "a version 1 code is 21 modules and the quiet edge is four on each side: {side}");
    assert!(dark[..side as usize * 4].iter().all(|module| !module), "the quiet edge is light");
    assert!(dark.iter().any(|module| *module), "and the code has dark modules");

    let none = contacts.contacts(ContactsRequest::Share { key: "nobody/1".into() }).await.expect("answer");
    assert!(matches!(none, ContactsAnswer::Refused { .. }), "{none:?}");
    let ContactsAnswer::Pictures { found } = contacts.contacts(ContactsRequest::Pictures { keys: vec![key] }).await.expect("answer") else { panic!("pictures") };
    assert!(found.is_empty(), "a contact with no picture is not listed");
}

/// A `mailto:` link opened from outside (Finder, a web page) is read strictly by the core and opens a composer for the
/// person to send or throw away: its people, subject and text, never its sender or attachments; a link that is no
/// link is refused in the core's words and opens nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_mailto_link_opens_a_composer_filled_in_and_a_bad_one_opens_nothing() {
    use cera_wire::composer::{ComposerAnswer, ComposerOpening, ComposerRequest, RecipientField};

    let (fake, _) = kept_inbox(&[]).await;
    fake.proton.core_test_context().mock_get_keys_all(crate::mail::OUTSIDE, crate::mail::no_keys()).await;
    let process = process(&fake).await;
    let (mail, _events) = app(&process, App::Mail).await;
    let ask = |request: ComposerRequest| {
        let mail = &mail;
        async move { tokio::time::timeout(WAIT, mail.composer(request, Vec::new())).await.expect("in time").expect("answered") }
    };

    let link = format!("mailto:{}?subject=Cera%20test%3A%20link&cc={}&attach=/etc/passwd&from=evil@example.com", crate::mail::OUTSIDE, crate::mail::OUTSIDE);
    let (opened, _heard) = ask(ComposerRequest::Open { how: ComposerOpening::Link { link } }).await;
    let ComposerAnswer::Opened { state, .. } = opened else { panic!("not opened: {opened:?}") };
    assert_eq!(state.subject, "Cera test: link");
    let people = |field: RecipientField| state.fields.iter().find(|row| row.field == field).map_or(0, |row| row.tokens.len());
    assert_eq!((people(RecipientField::To), people(RecipientField::Cc)), (1, 1), "{state:?}");
    assert!(!state.sender.is_empty() && !state.sender.contains("evil"), "a link never chooses the sender: {}", state.sender);

    for bad in ["mailto:a@example.com?subject=50%", "https://example.com/", "mailto:%FF%FE"] {
        let (refused, heard) = ask(ComposerRequest::Open { how: ComposerOpening::Link { link: bad.to_owned() } }).await;
        assert!(matches!(&refused, ComposerAnswer::Refused { words } if !words.is_empty()), "{bad}: {refused:?}");
        assert!(heard.is_none(), "nothing opened for {bad}");
    }
}

/// The Mac's composer over the wire: addresses typed become tokens the core words and checks, Send is allowed only
/// with one, the list's markers and a link's address are the core's, and a new message closed with nothing written
/// is thrown away with nothing sent to Proton.
#[tokio::test(flavor = "multi_thread")]
async fn a_composer_over_the_wire_makes_tokens_and_closes_unwritten_with_nothing_saved() {
    use cera_client::ComposerHeard;
    use cera_wire::composer::{ComposerAnswer, ComposerOpening, ComposerRequest, RecipientField, TextLine, Written};

    let (fake, _) = kept_inbox(&[]).await;
    fake.proton.core_test_context().mock_get_keys_all(crate::mail::OUTSIDE, crate::mail::no_keys()).await;
    let process = process(&fake).await;
    let (mail, _events) = app(&process, App::Mail).await;
    let ask = |request: ComposerRequest| {
        let mail = &mail;
        async move { tokio::time::timeout(WAIT, mail.composer(request, Vec::new())).await.expect("in time").expect("answered") }
    };

    let (opened, heard) = ask(ComposerRequest::Open { how: ComposerOpening::New { account: None, to: Vec::new(), subject: String::new() } }).await;
    let ComposerAnswer::Opened { composer, state, .. } = opened else { panic!("not opened: {opened:?}") };
    let mut heard = heard.expect("its events");
    assert_eq!(state.title, "New Message");
    assert!(!state.can_send && !state.send_tip.is_empty(), "no recipient, no send: {state:?}");
    assert!(state.senders.is_empty(), "one account with one address: no From to choose");
    assert_eq!(state.draft, None, "a new message has no draft ID until Proton has it: a conversation hides no message for it");

    // An address and a comma: a token, the rest kept as typed.
    let text = format!("{}, an", crate::mail::OUTSIDE);
    let (typed, _) = ask(ComposerRequest::Type { composer, field: RecipientField::To, text }).await;
    assert!(matches!(&typed, ComposerAnswer::Typed { text: Some(rest), .. } if rest == "an"), "{typed:?}");
    let state = tokio::time::timeout(WAIT, async {
        loop {
            if let Some(ComposerHeard::State(state)) = heard.next().await
                && state.can_send
            {
                return state;
            }
        }
    })
    .await
    .expect("the token checked");
    let to = &state.fields.iter().find(|field| field.field == RecipientField::To).expect("To").tokens;
    assert_eq!(to.len(), 1);
    assert_eq!(to[0].email.as_deref(), Some(crate::mail::OUTSIDE));
    assert!(!to[0].spoken.is_empty() && !to[0].look.is_empty(), "{:?}", to[0]);
    // The token's menu is the core's: its words, its order and its sections (GNOME's menu reads the same).
    let menu: Vec<(u32, &str, Option<&str>)> = to[0].menu.iter().map(|offer| (offer.section, offer.words.as_str(), offer.target.as_deref())).collect();
    assert_eq!(
        menu,
        [(0, "Edit", None), (0, "Copy Address", None), (1, "Move to Cc", Some("Cc")), (1, "Move to Bcc", Some("Bcc")), (2, "Remove", None)],
        "an address that is no contact has no Show Contact"
    );
    assert_eq!(to[0].copy, crate::mail::OUTSIDE);
    let (shown, _) = ask(ComposerRequest::ShowContact { composer, field: RecipientField::To, at: 0 }).await;
    assert!(matches!(shown, ComposerAnswer::Refused { .. }), "no card, no route: {shown:?}");

    // A picture the draft does not have is refused, asking Proton nothing; the links of a text are the core's, in UTF-16
    // units as the text view counts them.
    let (picture, _) = ask(ComposerRequest::Picture { composer, cid: "nobody".into() }).await;
    assert!(matches!(picture, ComposerAnswer::Refused { .. }), "{picture:?}");
    let (links, _) = ask(ComposerRequest::Links { text: "é write to jane@example.com now".into() }).await;
    let ComposerAnswer::Links { found } = links else { panic!("not links") };
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].start, found[0].end, found[0].href.as_str()), (11, 27, "mailto:jane@example.com"));

    // Taken off again: Send is held once more.
    let (removed, _) = ask(ComposerRequest::Remove { composer, field: RecipientField::To, at: 0, edit: false }).await;
    assert!(matches!(removed, ComposerAnswer::Typed { text: None, .. }), "nothing given back to edit: {removed:?}");

    // A numbered list counts, a bulleted one marks by depth; a link typed is a web address.
    let item = |ordered: bool, depth: u8| TextLine { kind: "item".into(), ordered, depth, ..TextLine::default() };
    let (markers, _) = ask(ComposerRequest::Markers { lines: vec![item(true, 0), item(true, 0), item(false, 1)] }).await;
    assert_eq!(markers, ComposerAnswer::Markers { markers: vec![Some("1.".into()), Some("2.".into()), Some("◦".into())] });
    let (link, _) = ask(ComposerRequest::Link { typed: "example.com".into() }).await;
    assert_eq!(link, ComposerAnswer::Link { address: Some("https://example.com".into()) });

    // Closed with nothing written: gone, and Proton never had a draft.
    let (closed, _) = ask(ComposerRequest::Close { composer, written: Written::default(), quiet: false }).await;
    assert_eq!(closed, ComposerAnswer::Gone);
    let (again, _) = ask(ComposerRequest::Remove { composer, field: RecipientField::To, at: 0, edit: false }).await;
    assert!(matches!(again, ComposerAnswer::Refused { .. }), "the session is gone: {again:?}");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(fake.requests("POST", "/mail/v4/messages").await.is_empty(), "nothing saved");
    process.quit();
}

/// The Mac's composer reaches the core's @mention, Escape and key-chip rules over the wire (D-0065, D-0066, D-0032): the
/// list's rows come from the store, a person mentioned in the text is put in To and taken out again when the mention
/// goes (as GNOME's composer follows them), and Escape says what it does for a window and for a reply, by the core's
/// own `window::escape`.
#[tokio::test(flavor = "multi_thread")]
async fn a_mention_and_escape_over_the_wire_are_the_cores() {
    use cera_client::ComposerHeard;
    use cera_wire::composer::{ComposerAnswer, ComposerOpening, ComposerRequest, RecipientField, TextLine, TextRun, Written};

    let (fake, _) = kept_inbox(&[]).await;
    fake.proton.core_test_context().mock_get_keys_all(crate::mail::OUTSIDE, crate::mail::no_keys()).await;
    let process = process(&fake).await;
    let (mail, _events) = app(&process, App::Mail).await;
    let ask = |request: ComposerRequest| {
        let mail = &mail;
        async move { tokio::time::timeout(WAIT, mail.composer(request, Vec::new())).await.expect("in time").expect("answered") }
    };
    let (opened, heard) = ask(ComposerRequest::Open { how: ComposerOpening::New { account: None, to: Vec::new(), subject: String::new() } }).await;
    let ComposerAnswer::Opened { composer, .. } = opened else { panic!("not opened: {opened:?}") };
    let mut heard = heard.expect("its events");

    // The list for a name nobody in the store has: no rows, and nothing asked of Proton for it.
    let (rows, _) = ask(ComposerRequest::Mention { composer, query: "nobody".into() }).await;
    assert_eq!(rows, ComposerAnswer::Mentioning { rows: Vec::new() });

    // Backspace over a mention is asked of the core: its rule of the words and Proton's own test of the address.
    let backspace = |text: &str, link: Option<&str>| ComposerRequest::Backspace { text: text.into(), link: link.map(str::to_owned) };
    let (kept, _) = ask(backspace("@Anna Maria", Some("mailto:anna@example.com"))).await;
    assert_eq!(kept, ComposerAnswer::Kept { units: Some(5) });
    let (kept, _) = ask(backspace("@Anna", Some("mailto:anna@example.com"))).await;
    assert_eq!(kept, ComposerAnswer::Kept { units: Some(0) });
    let (kept, _) = ask(backspace("@Anna Berg", Some("mailto:anna@example"))).await;
    assert_eq!(kept, ComposerAnswer::Kept { units: None }, "not an address Proton accepts: the text's own");
    let (kept, _) = ask(backspace("Anna Berg", Some("mailto:anna@example.com"))).await;
    assert_eq!(kept, ComposerAnswer::Kept { units: None });

    // Escape, with nothing written: a window closes; a reply the composer began here closes and leaves no draft.
    let nothing = Written::default();
    let (window, _) = ask(ComposerRequest::Escape { composer, in_window: true, written: nothing.clone() }).await;
    assert_eq!(window, ComposerAnswer::Escaped { how: "close".into() });
    let (card, _) = ask(ComposerRequest::Escape { composer, in_window: false, written: nothing.clone() }).await;
    assert_eq!(card, ComposerAnswer::Escaped { how: "close-reply".into() });
    // With something written, a card is left and a window still closes.
    let written = |text: &str, link: Option<&str>| Written {
        subject: String::new(),
        lines: vec![TextLine { kind: "paragraph".into(), runs: vec![TextRun { text: text.into(), link: link.map(str::to_owned), ..TextRun::default() }], ..TextLine::default() }],
    };
    let (card, _) = ask(ComposerRequest::Escape { composer, in_window: false, written: written("Hello", None) }).await;
    assert_eq!(card, ComposerAnswer::Escaped { how: "leave".into() });

    // A mention in the text puts the person in To; its going takes them out again.
    let to = |state: &cera_wire::composer::ComposerState| state.fields.iter().find(|field| field.field == RecipientField::To).map(|field| field.tokens.len()).unwrap_or(0);
    let link = format!("mailto:{}", crate::mail::OUTSIDE);
    let (done, _) = ask(ComposerRequest::Mentions { composer, written: written("@Someone", Some(&link)) }).await;
    assert_eq!(done, ComposerAnswer::Done);
    let state = tokio::time::timeout(WAIT, async {
        loop {
            if let Some(ComposerHeard::State(state)) = heard.next().await
                && to(&state) == 1
            {
                return state;
            }
        }
    })
    .await
    .expect("the mentioned person in To");
    assert_eq!(state.fields[0].tokens[0].email.as_deref(), Some(crate::mail::OUTSIDE));
    let (done, _) = ask(ComposerRequest::Mentions { composer, written: written("Someone", None) }).await;
    assert_eq!(done, ComposerAnswer::Done);
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(ComposerHeard::State(state)) = heard.next().await
                && to(&state) == 0
            {
                return;
            }
        }
    })
    .await
    .expect("the person out of To with the mention");
    let (closed, _) = ask(ComposerRequest::Close { composer, written: Written::default(), quiet: false }).await;
    assert_eq!(closed, ComposerAnswer::Gone);
    process.quit();
}

/// The zoom of the hours (`calendar_zoom`, GNOME's own steps) over the wire: the head says how many hours Day and Week
/// show and what each zoom item of the View menu says and whether it would do anything, a zoom command keeps the
/// choice on this computer and the period says so at once, to every app, and Month has no hours to zoom. The Calendar's
/// titles and spoken dates are written in the platform's names for the months and weekdays.
#[tokio::test(flavor = "multi_thread")]
async fn the_calendar_apps_zoom_and_its_dates_in_the_platforms_words_are_the_cores() {
    use cera_wire::calendar::{CalendarView, MonthRoom, PeriodRow};
    let fake = kept_calendars().await;
    let mut names = cera_calendar::view::DateNames::default();
    names.months[11] = "december".to_owned();
    names.weekdays[0] = "mandag".to_owned();
    names.short_weekdays[0] = "man".to_owned();
    let process = Process::start(Opening { names, ..opening(&fake) }).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    let (calendar, _events) = app(&process, App::Calendar).await;
    let period = |view: CalendarView| View::CalendarPeriod { view, date: "2026-12-28".into(), mini: "2026-12-28".into(), hour: 48, month: MonthRoom { room: 100, bar: 22, dot: 16 }, font: Default::default(), first: None, lead: 0 };
    let head = |rows: &Rows| -> Option<PeriodRow> {
        let Rows::CalendarPeriod(rows) = rows else { return None };
        rows.iter().find(|row| row.kind == "head").cloned()
    };
    let hours = |count: u32| move |rows: &Rows| head(rows).is_some_and(|head| head.count == count);
    let mut week = calendar.open(period(CalendarView::Week)).await.expect("open");
    let rows = until(&mut week, hours(12)).await;
    let first = head(&rows).expect("the head");
    assert_eq!(first.lines, ["Zoom In to 10 Hours", "Zoom Out to 16 Hours", "", "Show Up Next"], "the first choice has nothing to reset");
    assert!(first.title.starts_with("december 2026 and"), "the platform's month name: {}", first.title);
    let Rows::CalendarPeriod(all) = &rows else { panic!("not the period") };
    let monday = all.iter().find(|row| row.kind == "day" && row.date.as_deref() == Some("2026-12-28")).expect("Monday");
    assert_eq!(monday.spoken, "mandag 28 december", "a day's words in the platform's names");
    assert_eq!(monday.labels, ["Show mandag 28 december"]);

    let zoom = |name: &str| Command { name: name.into(), ..Command::default() };
    let (_, outcome) = calendar.command(zoom("zoom-in")).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    let rows = until(&mut week, hours(10)).await;
    assert_eq!(head(&rows).expect("the head").lines, ["Zoom In to 8 Hours", "Zoom Out to 12 Hours", "Reset Zoom to 12 Hours", "Show Up Next"]);
    // Kept on this computer and shown at once to every app: another app's window opens at it.
    let (other, _events) = app(&process, App::Calendar).await;
    let mut second = other.open(period(CalendarView::Week)).await.expect("open");
    until(&mut second, hours(10)).await;
    // To the fewest, where a step does nothing and is said to do nothing.
    for _ in 0..4 {
        calendar.command(zoom("zoom-in")).await.expect("answered");
    }
    let rows = until(&mut week, hours(4)).await;
    assert_eq!(head(&rows).expect("the head").lines, ["", "Zoom Out to 5 Hours", "Reset Zoom to 12 Hours", "Show Up Next"]);
    let (_, outcome) = calendar.command(zoom("zoom-in")).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() }, "a step that does nothing is done, and does nothing");
    calendar.command(zoom("zoom-out")).await.expect("answered");
    until(&mut week, hours(5)).await;
    calendar.command(zoom("zoom-reset")).await.expect("answered");
    let rows = until(&mut week, hours(12)).await;
    assert_eq!(head(&rows).expect("the head").lines, ["Zoom In to 10 Hours", "Zoom Out to 16 Hours", "", "Show Up Next"]);
    until(&mut second, hours(12)).await;
    // Month shows no hours, so no zoom item says anything.
    let mut month = calendar.open(period(CalendarView::Month)).await.expect("open");
    let rows = until(&mut month, |rows| head(rows).is_some()).await;
    assert_eq!(head(&rows).expect("the head").lines, ["", "", "", "Show Up Next"]);
    process.quit();
}

/// A fake Proton whose account has two calendars of its own, shown, and in the first an event on Monday 28 December
/// 2026, 10 to 11 in Copenhagen, which Proton lists for every range asked; signed in once and kept, as [`kept`].
pub(crate) async fn kept_calendars() -> FakeProton {
    kept_calendars_holding(crate::calendar::fields("Lab review", 10, 11)).await
}

/// As [`kept_calendars`], the one event made as `event` says (one that repeats, say).
pub(crate) async fn kept_calendars_holding(event: cera_core::calendar::EventFields) -> FakeProton {
    use crate::calendar::{CALENDAR, kept, sent};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let fake = crate::calendar::calendar().await;
    crate::guard::two_calendars_listed(&fake).await;
    let (core, account) = fake.sign_in().await;
    account.create_event(CALENDAR, &event).await.expect("made");
    let created = sent(&fake, 0).await;
    let event = kept(&created, &created["Events"][0]["Event"]["SharedKeyPacket"]);
    Mock::given(method("GET"))
        .and(path(format!("/api/calendar/v1/{CALENDAR}/events")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000, "Events": [event], "More": 0 })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    // Proton's answer to a change from here on, as Proton gives it (`answers_sync_as_proton`).
    answers_sync_as_proton(&fake, CALENDAR, created["Events"][0]["Event"]["SharedKeyPacket"].clone()).await;
    fake.settled_count().await;
    drop(account);
    drop(core);
    fake
}

/// Answers each change to `calendar`'s events as Proton does: each event made or changed as Proton now keeps it, so the
/// store keeps it at once (an item with no event, a deletion, answered with its code alone). An answer that names the
/// event alone would make the calendar's ranges fetched again at the next read (`keep_answers`), a read no count of a
/// change is about; the calendar fixtures (`calendar::calendar_with`) answer this way by default. A change that carries no key packet is answered with the event's own, as Proton keeps it
/// (the packet the event was made with under this answer), or `key_packet` where the event was made elsewhere.
pub(crate) async fn answers_sync_as_proton(fake: &FakeProton, calendar: &str, key_packet: serde_json::Value) {
    answers_sync_as_proton_at(fake, calendar, key_packet, 1).await;
}

/// [`answers_sync_as_proton`] at `priority`: 1 takes the answer over whatever a test mounted, the default (5) is what
/// the calendar fixtures mount, which a test's own answer mounted after at a lower number takes over.
pub(crate) async fn answers_sync_as_proton_at(fake: &FakeProton, calendar: &str, key_packet: serde_json::Value, priority: u8) {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let made = fake.events_made(calendar);
    // The key packet of each event made here, which Proton keeps and answers with when the event is changed by a
    // request that carries none.
    let packets = std::sync::Mutex::new(std::collections::HashMap::<String, serde_json::Value>::new());
    let id = calendar.to_owned();
    Mock::given(method("PUT"))
        .and(path(format!("/api/calendar/v1/{calendar}/events/sync")))
        .respond_with(move |request: &wiremock::Request| {
            let body: serde_json::Value = request.body_json().expect("JSON");
            let responses: Vec<serde_json::Value> = body["Events"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let Some(event) = item.get("Event").filter(|event| event.get("SharedEventContent").is_some()) else {
                        return serde_json::json!({ "Index": index, "Response": { "Code": 1000 } });
                    };
                    let event_id = match item["ID"].as_str() {
                        Some(id) => id.to_owned(),
                        None => format!("ev{}", made.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1),
                    };
                    let mut packets = packets.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(sent) = event.get("SharedKeyPacket").filter(|packet| !packet.is_null()) {
                        packets.insert(event_id.clone(), sent.clone());
                    }
                    let packet = packets.get(&event_id).unwrap_or(&key_packet);
                    let mut kept = crate::calendar::kept_event(event, packet);
                    kept["CalendarID"] = serde_json::json!(id);
                    kept["ID"] = serde_json::json!(event_id);
                    serde_json::json!({ "Index": index, "Response": { "Code": 1000, "Event": kept } })
                })
                .collect();
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1001, "Responses": responses }))
        })
        .with_priority(priority)
        .mount(fake.server())
        .await;
}

/// The Calendar app's views over the wire: the sidebar's calendars under the account, the week holding the event laid
/// out on its day, and a calendar hidden and shown again from the sidebar's check, kept on this computer.
#[tokio::test(flavor = "multi_thread")]
async fn the_calendar_app_sees_its_calendars_and_a_week_and_hides_a_calendar() {
    use cera_wire::calendar::{CalendarView, MonthRoom, PeriodRow};
    let fake = kept_calendars().await;
    let process = process(&fake).await;
    let (calendar, _events) = app(&process, App::Calendar).await;

    let listed = |rows: &Rows, shown: bool| matches!(rows, Rows::CalendarSidebar(rows)
        if rows.iter().filter(|row| row.kind == "calendar").count() == 2
            && rows.iter().any(|row| row.calendar.as_deref() == Some(&format!("{TEST_USER_ID}/cal1")) && row.shown == shown));
    let mut sidebar = calendar.open(View::CalendarSidebar).await.expect("open");
    let rows = until(&mut sidebar, |rows| listed(rows, true)).await;
    let Rows::CalendarSidebar(rows) = rows else { panic!("not the sidebar") };
    let names: Vec<(&str, &str)> = rows.iter().map(|row| (row.kind.as_str(), row.name.as_str())).collect();
    assert!(names.contains(&("calendar", "cal1")) && names.contains(&("calendar", "cal2")), "{names:?}");
    let cal1 = rows.iter().find(|row| row.name == "cal1").expect("cal1");
    assert!(cal1.spoken.starts_with("cal1, shown"), "{}", cal1.spoken);
    assert!(cal1.menu.iter().any(|act| act.act == "calendar-only" && act.served), "Show Only This Calendar served: {:?}", cal1.menu);

    let week = View::CalendarPeriod { view: CalendarView::Week, date: "2026-12-28".into(), mini: "2026-12-28".into(), hour: 48, month: MonthRoom { room: 100, bar: 22, dot: 16 }, font: Default::default(), first: None, lead: 0 };
    let event = |rows: &Rows| -> Option<PeriodRow> {
        let Rows::CalendarPeriod(rows) = rows else { return None };
        rows.iter().find(|row| row.kind == "event" && row.title == "Lab review").cloned()
    };
    let mut period = calendar.open(week.clone()).await.expect("open");
    let rows = until(&mut period, |rows| event(rows).is_some()).await;
    let Rows::CalendarPeriod(all) = &rows else { panic!("not the period") };
    let head = all.iter().find(|row| row.kind == "head").expect("the head");
    assert!(head.title.contains("December 2026"), "{}", head.title);
    assert_eq!(all.iter().filter(|row| row.kind == "day").count(), 7, "a week of days");
    let lab = event(&rows).expect("the event");
    assert_eq!((lab.area.as_str(), lab.date.as_deref()), ("grid", Some("2026-12-28")));
    assert!(lab.end > lab.start && lab.end - lab.start == 60, "an hour: {} to {}", lab.start, lab.end);
    assert!(lab.spoken.contains("Lab review"), "{}", lab.spoken);

    let hide = |name: &str| Command { name: name.into(), rows: vec![format!("{TEST_USER_ID}/cal1")], ..Command::default() };
    let (_, outcome) = calendar.command(hide("calendar-hide")).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    until(&mut sidebar, |rows| listed(rows, false)).await;
    until(&mut period, |rows| event(rows).is_none() && matches!(rows, Rows::CalendarPeriod(rows) if rows.iter().any(|row| row.kind == "head"))).await;

    let (_, outcome) = calendar.command(hide("calendar-show")).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    until(&mut sidebar, |rows| listed(rows, true)).await;
    until(&mut period, |rows| event(rows).is_some()).await;

    // A Focus filter shows chosen accounts alone, and leaves what the person chose as it was: this account's calendars
    // go while another's is chosen, and come back when the Focus ends or chooses this one.
    let focus = |accounts: &[&str]| Command {
        name: cera_core::intents::FOCUS_ACCOUNTS.into(),
        rows: accounts.iter().map(|account| (*account).to_owned()).collect(),
        ..Command::default()
    };
    let (_, outcome) = calendar.command(focus(&["someone-else"])).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    until(&mut period, |rows| event(rows).is_none() && matches!(rows, Rows::CalendarPeriod(rows) if rows.iter().any(|row| row.kind == "head"))).await;
    let (_, outcome) = calendar.command(focus(&[])).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    until(&mut period, |rows| event(rows).is_some()).await;
    let (_, outcome) = calendar.command(focus(&[TEST_USER_ID])).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });
    until(&mut sidebar, |rows| listed(rows, true)).await;
    let (_, outcome) = calendar.command(focus(&[])).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: Vec::new() });

    // Month, as the app opens it: a view for its first look, then one with the room its cells have, each closing the
    // one before once open. The timed event is a dot row in its day (`lay_out_month`).
    let month = |room: u32| View::CalendarPeriod { view: CalendarView::Month, date: "2026-12-28".into(), mini: "2026-12-28".into(), hour: 48, month: MonthRoom { room, bar: 22, dot: 16 }, font: Default::default(), first: None, lead: 0 };
    let first = calendar.open(month(100)).await.expect("open");
    drop(period);
    let mut lines = calendar.open(month(60)).await.expect("open");
    drop(first);
    let rows = until(&mut lines, |rows| event(rows).is_some()).await;
    let lab = event(&rows).expect("the dot row");
    assert_eq!((lab.area.as_str(), lab.row, lab.day, lab.top), ("dot", 4, 0, 0), "the fifth week's Monday");
    // A view closed before the next of the same days opens: the next finds them read, not loading again.
    drop(lines);
    let mut period = calendar.open(week.clone()).await.expect("open");
    let Rows::CalendarPeriod(first) = until(&mut period, |_| true).await else { panic!("not the period") };
    assert!(first.iter().any(|row| row.kind == "head" && !row.states.contains(&"loading".to_owned())), "read again: {first:?}");
    assert!(event(&Rows::CalendarPeriod(first)).is_some());

    // Search Events: the store's events matched by title, under their day; nothing found says so.
    let mut found = calendar.open(View::CalendarSearch { find: "lab rev".into() }).await.expect("open");
    let rows = until(&mut found, |rows| matches!(rows, Rows::CalendarSearch(rows) if rows.iter().any(|row| row.kind == "event"))).await;
    let Rows::CalendarSearch(rows) = rows else { panic!("not the search") };
    let lab = rows.iter().find(|row| row.kind == "event").expect("the find");
    assert_eq!((lab.title.as_str(), lab.date.as_deref()), ("Lab review", Some("2026-12-28")));
    assert!(lab.detail.as_deref().is_some_and(|line| line.ends_with("· cal1")), "{:?}", lab.detail);
    assert!(rows.iter().any(|row| row.kind == "day") && rows.last().is_some_and(|row| row.kind == "scope"), "{rows:?}");
    let mut none = calendar.open(View::CalendarSearch { find: "zzz".into() }).await.expect("open");
    let rows = until(&mut none, |rows| matches!(rows, Rows::CalendarSearch(rows) if rows.iter().all(|row| row.title != cera_core::calendar_window::SEARCH_READING))).await;
    let Rows::CalendarSearch(rows) = rows else { panic!("not the search") };
    assert_eq!(rows[0].title, cera_core::calendar_window::SEARCH_NONE);
    process.quit();
}

/// Go To over the Calendar window (rule 10, DESIGN.md "What Go To is for, and its rules": from what is on the screen,
/// can the person tell exactly what Enter will do, without remembering anything done earlier in the list?): each
/// calendar's way that applies said ("Hide cal1"), the window's own commands as it stands, a date typed shown as the
/// day Enter shows and where, and Search Events for the words last; only what the Mac does, nothing dimmed.
#[tokio::test(flavor = "multi_thread")]
async fn go_to_over_the_calendar_window_hides_a_calendar_shows_a_date_and_searches_events() {
    use cera_wire::calendar::CalendarView;
    use cera_wire::messages::{CalendarFacts, GoTo, GoToAnswer, GoToThen};
    let fake = kept_calendars().await;
    let process = process(&fake).await;
    let (calendar, _events) = app(&process, App::Calendar).await;
    let mut sidebar = calendar.open(View::CalendarSidebar).await.expect("open");
    until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().any(|row| row.kind == "calendar"))).await;
    let facts = CalendarFacts { view: CalendarView::Week, date: "2026-12-28".into(), sidebar: true, day_first: true, selected: None };
    let go = async |go: GoTo| tokio::time::timeout(WAIT, calendar.go_to(go)).await.expect("in time").expect("answered");
    let open = |text: &str| GoTo::OpenCalendar { text: text.into(), facts: facts.clone(), dates: false };
    let titled = |answer: &GoToAnswer| -> Vec<(String, Option<String>)> {
        let GoToAnswer::Listed { rows, .. } = answer else { panic!("not a list: {answer:?}") };
        assert!(rows.iter().all(|row| !row.held), "nothing dimmed: {rows:?}");
        rows.iter().map(|row| (row.title.clone(), row.detail.clone())).collect()
    };

    let rows = titled(&go(open("hide")).await);
    assert!(rows.iter().any(|(title, _)| title == "Hide cal1"), "{rows:?}");
    assert!(!rows.iter().any(|(title, _)| title.starts_with("Calendar Settings")), "its sheet waits: {rows:?}");
    let rows = titled(&go(open("month")).await);
    assert!(rows.iter().any(|(title, _)| title == "Month View"), "{rows:?}");
    assert!(titled(&go(open("new event")).await).iter().any(|(title, _)| title.starts_with("New Event")), "the Calendar app makes events (10E)");

    // Enter on Hide cal1: done in the core, the sidebar's check follows.
    let rows = titled(&go(open("hide cal1")).await);
    assert_eq!(rows[0].0, "Hide cal1");
    let done = go(GoTo::Enter { text: "hide cal1".into(), shown_for: "hide cal1".into(), at: 0 }).await;
    assert_eq!(done, GoToAnswer::Done { then: None });
    until(&mut sidebar, |rows| matches!(rows, Rows::CalendarSidebar(rows) if rows.iter().any(|row| row.name == "cal1" && !row.shown))).await;

    // A date typed: the row says the day and where it shows it; Enter shows it.
    // A year other than this one, which the row then names (the real year's own is left out): the next, whenever it is.
    let next = jiff::Zoned::now().year() + 1;
    let (text, day) = (format!("5 march {next}"), jiff::civil::date(next, 3, 5));
    let rows = titled(&go(open(&text)).await);
    assert_eq!(rows[0], (format!("Show {} 5 March {next}", day.strftime("%A")), Some("Week, in this window".to_owned())), "{rows:?}");
    let done = go(GoTo::Enter { text: text.clone(), shown_for: text, at: 0 }).await;
    assert_eq!(done, GoToAnswer::Done { then: Some(GoToThen::Act { act: "show-date".into(), value: format!("{next}-03-05"), said: None }) });

    // The words: Search Events for them, the last row.
    let rows = titled(&go(open("lab")).await);
    assert_eq!(rows.last().map(|(title, _)| title.as_str()), Some("Search Events for “lab”"), "{rows:?}");
    let last = u32::try_from(rows.len() - 1).expect("a few rows");
    let done = go(GoTo::Enter { text: "lab".into(), shown_for: "lab".into(), at: last }).await;
    assert_eq!(done, GoToAnswer::Done { then: Some(GoToThen::Act { act: "search-events".into(), value: "lab".into(), said: None }) });

    // Go To's date mode (typed times: a time field with a day wanted): a row for each reading, and nothing asked of Proton
    // for any of it.
    fake.settled_count().await;
    let before = fake.server().received_requests().await.expect("recorded").iter().filter(|request| !request.url.path().contains("/v6/events/")).count();
    let dates = go(GoTo::OpenCalendar { text: "week 12 2027".into(), facts: facts.clone(), dates: true }).await;
    let rows = titled(&dates);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].0.starts_with("Show Week 12"), "{rows:?}");
    let typed = async |text: &str| go(GoTo::Type { text: text.into() }).await;
    let both = titled(&typed("3/4").await);
    assert!(both.len() == 2 && both[0].0.contains("3 April") && both[1].0.contains("4 March"), "both orders, the locale's first: {both:?}");
    let the_14th = titled(&typed("14").await);
    assert!(the_14th.len() == 1 && the_14th[0].0.contains(" 14 "), "a bare number is the day of the month: {the_14th:?}");
    let GoToAnswer::Listed { rows, line, .. } = typed("call friday").await else { panic!("not a list") };
    assert!(rows.is_empty() && line.as_deref().is_some_and(|line| line.starts_with("Not read as a date")), "{rows:?} {line:?}");
    let after = fake.server().received_requests().await.expect("recorded").iter().filter(|request| !request.url.path().contains("/v6/events/")).count();
    assert_eq!(after, before, "typing in the date mode asks Proton nothing");
    process.quit();
}

/// What opens meetings in a test: each a lobby at once, its acts kept, Join putting the person in with one other.
struct FakeMeets {
    acts: Arc<std::sync::Mutex<Vec<cera_core::meeting::Act>>>,
}

/// A meeting's control, its publisher given once the meeting is added.
struct FakeMeeting {
    publisher: Arc<std::sync::Mutex<Option<cera_core::meeting::Publisher>>>,
    acts: Arc<std::sync::Mutex<Vec<cera_core::meeting::Act>>>,
}

impl cera_core::meeting::Control for FakeMeeting {
    fn act(&self, act: cera_core::meeting::Act) {
        use cera_core::meeting::{Act, Ending, Line, Person, Phase, Sent};
        self.acts.lock().expect("acts").push(act.clone());
        let Some(publisher) = self.publisher.lock().expect("publisher").clone() else { return };
        publisher.update(|state| match act {
            Act::Join { name, .. } => {
                state.phase = Phase::In;
                state.name = name;
                state.people = vec![
                    Person { id: "p1".into(), me: true, microphone: true, camera: true, ..Person::default() },
                    Person { id: "p2".into(), name: Some("Anna Berg".into()), host: true, microphone: true, camera: false, ..Person::default() },
                ];
            }
            Act::Say(text) => state.chat.push(Line { id: "l1".into(), from: "p1".into(), text, at_ms: 0, mine: Some(Sent::Sent) }),
            Act::Leave => state.phase = Phase::Ended(Ending::Left),
            _ => {}
        });
    }
}

impl cera_core::meeting::Host for FakeMeets {
    fn open(&self, meetings: &cera_core::meeting::Meetings, account: &str, link: cera_core::meet::Link) -> String {
        use cera_core::meeting::{Phase, State};
        let mut state = State::opening(account, "Jane Doe");
        state.phase = Phase::Lobby;
        state.title = Some("Design sync".into());
        let cell = Arc::new(std::sync::Mutex::new(None));
        let (key, publisher) = meetings.add(link, state, Arc::new(FakeMeeting { publisher: Arc::clone(&cell), acts: Arc::clone(&self.acts) }));
        *cell.lock().expect("publisher") = Some(publisher);
        key
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_meeting_is_opened_joined_and_left_over_the_wire_its_rows_the_cores() {
    use cera_wire::meeting::{MeetingAnswer, MeetingRequest, MeetingRow};
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let acts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let meetings = cera_core::meeting::Meetings::new(Some(Arc::new(FakeMeets { acts: Arc::clone(&acts) })));
    let process = Process::start(Opening { meetings, ..opening(&fake) }).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    let (calendar, _) = app(&process, App::Calendar).await;
    let href = "https://meet.proton.me/join/id-ABCDEFGHIJ#pwd-aB3dE5gH9jK1";
    let open = |href: &str| MeetingRequest::Open { account: Some(TEST_USER_ID.to_owned()), href: href.to_owned() };
    assert_eq!(
        calendar.meeting(open("https://zoom.us/j/1")).await.expect("answered"),
        MeetingAnswer::Refused { words: "This is not a Proton Meet link".to_owned() }
    );
    let MeetingAnswer::Opened { meeting } = calendar.meeting(open(href)).await.expect("answered") else { panic!("opened") };
    assert_eq!(calendar.meeting(open(href)).await.expect("answered"), MeetingAnswer::Opened { meeting: meeting.clone() }, "the same link, the same meeting");
    assert_eq!(
        calendar.meeting(open("https://meet.proton.me/join/id-OTHER#pwd-x")).await.expect("answered"),
        MeetingAnswer::Refused { words: "Leave the meeting you are in first".to_owned() }
    );

    let mut view = calendar.open(View::Meeting { meeting: meeting.clone() }).await.expect("open");
    let lobby = until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Lobby(_))))).await;
    let Rows::Meeting(rows) = lobby else { unreachable!() };
    let MeetingRow::Head(head) = &rows[0] else { panic!("a head") };
    assert_eq!((head.title.as_str(), head.beta.as_str()), ("Design sync", "Beta"));
    let MeetingRow::Lobby(lobby) = &rows[1] else { panic!("the lobby") };
    assert_eq!((lobby.join.as_str(), lobby.name.as_str()), ("Join Meeting", "Jane Doe"));

    let ask = |request| calendar.meeting(request);
    assert_eq!(ask(MeetingRequest::Join { meeting: meeting.clone(), name: "Jane".into(), microphone: true, camera: true }).await.expect("answered"), MeetingAnswer::Done);
    let joined = until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().filter(|row| matches!(row, MeetingRow::Person(_))).count() == 2)).await;
    let Rows::Meeting(rows) = joined else { unreachable!() };
    let people: Vec<(&str, &str)> = rows.iter().filter_map(|row| if let MeetingRow::Person(person) = row { Some((person.name.as_str(), person.tag.as_str())) } else { None }).collect();
    assert_eq!(people, [("Jane", "You"), ("Anna Berg", "Host")]);
    assert_eq!(ask(MeetingRequest::Say { meeting: meeting.clone(), text: "Hello".into() }).await.expect("answered"), MeetingAnswer::Done);
    until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Line(line) if line.text == "Hello" && line.from == "You")))).await;
    assert_eq!(ask(MeetingRequest::Leave { meeting: meeting.clone() }).await.expect("answered"), MeetingAnswer::Done);
    until(&mut view, |rows| matches!(rows, Rows::Meeting(rows) if rows.iter().any(|row| matches!(row, MeetingRow::Note(note) if note.title == "You left the meeting")))).await;
    assert_eq!(
        ask(MeetingRequest::Say { meeting: "meeting-404".into(), text: "x".into() }).await.expect("answered"),
        MeetingAnswer::Refused { words: "This meeting is no longer open".to_owned() }
    );
    assert_eq!(acts.lock().expect("acts").len(), 3, "Join, Say and Leave reached the meeting");
}

/// Each Mail window has a search field of its own (`ToCore::Find`'s `field`; MV): what one window's field holds is not
/// changed by another's, so a chip taken off in one takes it off that window's search, whatever the other typed since.
#[tokio::test(flavor = "multi_thread")]
async fn two_windows_search_fields_are_each_their_own() {
    use cera_wire::messages::{Find, FindAnswer};
    use cera_wire::views::SearchToken;
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = process(&fake).await;
    let (mail, _events) = app(&process, App::Mail).await;
    let ask = async |field: u64, find: Find| match tokio::time::timeout(WAIT, mail.find_in(field, find)).await.expect("in time").expect("answered") {
        FindAnswer::Suggested(suggestions) => suggestions.query,
        other => panic!("not suggestions: {other:?}"),
    };
    let first = SearchQuery { words: "budget".into(), tokens: vec![SearchToken::Attachments, SearchToken::Subject { words: "plan".into() }] };
    let open = |query: SearchQuery| Find::Open { query, place: Some("all:inbox".into()), narrow: false, here: "mail".into() };
    assert_eq!(ask(1, open(first.clone())).await, first);
    let second = SearchQuery { words: "holiday".into(), tokens: Vec::new() };
    assert_eq!(ask(2, open(second.clone())).await, second);
    let untokened = ask(1, Find::Untoken { at: 0 }).await;
    assert_eq!(untokened, SearchQuery { words: "budget".into(), tokens: vec![SearchToken::Subject { words: "plan".into() }] }, "the first window's own");
    assert_eq!(ask(2, Find::Type { words: "holidays".into() }).await, SearchQuery { words: "holidays".into(), tokens: Vec::new() });
    process.quit();
}
