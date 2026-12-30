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
use cera_wire::messages::{Command, Outcome, Route};
use cera_wire::views::{AccountRow, PlaceRow, Rows, Standing, View};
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
    }
}

/// The core process started on the fake, its core's requests held to the guard as every test's are.
pub(crate) async fn process(fake: &FakeProton) -> Process {
    let process = Process::start(opening(fake)).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch_guard(core.guard());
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

    // Proton signs the account out: it stays listed, for Sign In Again.
    process.service().signed_out(TEST_USER_ID);
    let rows = until(&mut seen[0], |rows| matches!(accounts(rows)[0].standing, Standing::SignedOut { .. })).await;
    let Standing::SignedOut { words } = &accounts(&rows)[0].standing else { unreachable!() };
    assert!(words.ends_with("Must Sign In Again…"), "{words}");
    let (_, refused) = mail.command(mark_read(vec![1])).await.expect("answered");
    assert!(matches!(refused, Outcome::Refused { words } if words.ends_with("Must Sign In Again…")));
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
