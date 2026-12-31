//! The core process as the Mac runs it (`cera_core::remote::Process`; docs/design/mac-process-model.md, 3 and 5): an
//! app signing an account in through Proton's page, Try Again from a held start and from the Keychain's trouble, Quit
//! Cera, the peer check, and the end once the last app quits with Keep Running in the Background off. The requests
//! of each are in `tests/core/guard.rs`.

use std::sync::Arc;
use std::time::Duration;

use cera_client::{Client, Event, SignInHeard};
use cera_core::keyring::{ExposeSecret as _, Keyring as _, Secret};
use cera_core::remote::{Asked, Opening, PeerCheck, Process, Standing, asked};
use cera_wire::hello::App;
use cera_wire::messages::{Command, Outcome, Route, SignInEnd};
use cera_wire::views::View;
use mail_common::test_utils::message_body::TEST_USER_ID;

use crate::common::{self, FakeProton, USER_CODE, fork_completed, fork_waiting, page_encrypts, page_reads};
use crate::remote::{self, accounts, until};

const WAIT: Duration = Duration::from_secs(20);

async fn in_time<T>(what: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, what).await.expect("in time")
}

/// The core process's own command `name`, as an app's page sends it.
fn its_own(name: &str) -> Command {
    Command { name: name.to_owned(), ..Command::default() }
}

/// The key passphrase of the fake's account, as Proton's page encrypts it.
pub(crate) fn page_payload(key: &[u8]) -> String {
    page_encrypts(key, &common::key_password(&mail_common::test_utils::message_body::message_body_test_user_secret()))
}

/// The fake with its account signed in once and Cera quit: the store as the core process finds it at its start.
async fn signed_in() -> FakeProton {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    fake
}

/// The page an app is shown first, once it connects.
async fn the_page(heard: &mut tokio::sync::mpsc::UnboundedReceiver<Event>) -> cera_wire::messages::Page {
    match in_time(heard.recv()).await {
        Some(Event::Holding(page)) => page,
        other => panic!("a page, not {other:?}"),
    }
}

/// An app connected again, as one does after its connection ends ("Reconnecting…").
async fn reconnected(process: &Process, kind: App) -> (Client, tokio::sync::mpsc::UnboundedReceiver<Event>) {
    in_time(async {
        loop {
            if let Ok(connected) = Client::connect(process.service().path(), kind, None).await {
                return connected;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
}

/// An app signs an account in: the core gives Proton's page and its code, the app opens it and the person signs in,
/// and every app is served the account. A sign-in cancelled says so; a new one cancels the one waiting.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_signs_an_account_in_through_the_core() {
    let fake = FakeProton::new().await;
    fork_waiting(fake.server()).await;
    let process = remote::process(&fake).await;
    let (mail, _heard) = remote::app(&process, App::Mail).await;
    let (calendar, _calendar_heard) = remote::app(&process, App::Calendar).await;
    let mut seen = calendar.open(View::Accounts).await.expect("open");
    assert!(accounts(&until(&mut seen, |_| true).await).is_empty(), "no account yet");

    let mut sign_in = mail.sign_in().await.expect("asked");
    let SignInHeard::Page { page, code, spoken, shown } = in_time(sign_in.next()).await.expect("the page") else {
        panic!("the page first")
    };
    assert_eq!(code, USER_CODE);
    assert_eq!(spoken, cera_core::sign_in_page::spoken_code(USER_CODE));
    assert_eq!(shown, cera_core::sign_in_page::waiting_page(), "the waiting page's words are the core's");
    let (user_code, key, _) = page_reads(&url::Url::parse(&page).expect("an address"));
    assert_eq!(user_code, USER_CODE, "the page reads the code the app shows");
    fork_completed(fake.server(), TEST_USER_ID, page_payload(&key)).await;
    let end = in_time(sign_in.next()).await.expect("its end");
    assert_eq!(end, SignInHeard::Ended(SignInEnd::SignedIn { account: TEST_USER_ID.to_owned() }));
    let rows = until(&mut seen, |rows| accounts(rows).len() == 1).await;
    assert_eq!(accounts(&rows)[0].key, TEST_USER_ID, "another app is served the account at once");

    // A sign-in cancelled ends so, and a second ask cancels the first.
    let mut first = mail.sign_in().await.expect("asked");
    assert!(matches!(in_time(first.next()).await, Ok(SignInHeard::Page { .. })));
    let mut second = calendar.sign_in().await.expect("asked");
    assert_eq!(in_time(first.next()).await, Ok(SignInHeard::Ended(SignInEnd::Cancelled)));
    assert!(matches!(in_time(second.next()).await, Ok(SignInHeard::Page { .. })));
    second.cancel().await.expect("sent");
    assert_eq!(in_time(second.next()).await, Ok(SignInHeard::Ended(SignInEnd::Cancelled)));
    process.quit();
}

/// Three unclean ends hold the start; Try Again on its page forgives them and the core opens, the apps connected
/// again to the accounts.
#[tokio::test(flavor = "multi_thread")]
async fn try_again_opens_a_held_start() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let now = jiff::Timestamp::now().as_second();
    for at in [now - 50, now - 30, now - 10] {
        drop(cera_core::remote::starts::begin(&fake.paths().data, at));
    }
    let mut process = remote::process(&fake).await;
    assert_eq!(process.standing(), &Standing::Held);
    let (mail, mut heard) = remote::app(&process, App::Mail).await;
    let page = the_page(&mut heard).await;
    let try_again = page.offers.iter().find_map(|offer| offer.command.clone()).expect("Try Again");
    assert_eq!(try_again, asked::TRY_AGAIN);

    let (_, outcome) = mail.command(its_own(&try_again)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
    assert_eq!(in_time(process.asked()).await, Asked::TryAgain);
    process.try_again().await.expect("opened");
    assert_eq!(process.standing(), &Standing::Open);
    fake.watch_guard(process.core().expect("open").guard());
    assert_eq!(in_time(heard.recv()).await, Some(Event::Ended), "the held page's connection ends");

    let (mail, mut heard) = reconnected(&process, App::Mail).await;
    let mut seen = mail.open(View::Accounts).await.expect("open");
    until(&mut seen, |rows| accounts(rows).len() == 1).await;
    assert!(heard.try_recv().is_err(), "no page now");
    // Not held, Try Again is not the page's to send, and is refused as any command with no account.
    let (_, outcome) = mail.command(its_own(asked::TRY_AGAIN)).await.expect("answered");
    assert!(matches!(outcome, Outcome::Refused { .. }), "{outcome:?}");
    process.quit();
}

/// The Keychain locked at the start (the data-protection Keychain before the Mac is unlocked once): the apps are shown
/// its page in the Keychain's words, with no Unlock; Try Again once it opens opens the accounts as kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_keychain_is_its_page_and_try_again_opens_once_it_opens() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let keyring = fake.keyring();
    let key = keyring.load("session-key").expect("read").expect("kept").expose_secret().to_owned();
    keyring.store("session-key", Secret::from(String::new())).expect("as a locked keychain answers");

    let mut process = remote::process(&fake).await;
    assert!(matches!(process.standing(), Standing::Trouble { trouble: cera_core::keyring::Trouble::Locked, .. }));
    let (mail, mut heard) = remote::app(&process, App::Mail).await;
    let page = the_page(&mut heard).await;
    assert_eq!(page.title.as_deref(), Some("The Keychain Is Locked"));
    assert!(page.words.contains("this Mac is unlocked"), "{}", page.words);
    let offers: Vec<&str> = page.offers.iter().map(|offer| offer.title.as_str()).collect();
    assert_eq!(offers, ["Try Again"], "no Unlock, and no way out at the first try");
    let (_, refused) = mail.command(remote::mark_read(vec![1])).await.expect("answered");
    assert!(matches!(refused, Outcome::Refused { words } if words.contains("cannot open your accounts")));

    // Still locked: its page again, and Remove Account… offered as the way out.
    let (_, outcome) = mail.command(its_own(asked::TRY_AGAIN)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
    assert_eq!(in_time(process.asked()).await, Asked::TryAgain);
    process.try_again().await.expect("asked again");
    let (_mail, mut heard) = reconnected(&process, App::Mail).await;
    let page = the_page(&mut heard).await;
    let way_out = page.offers.iter().find(|offer| offer.destructive).expect("the way out");
    assert_eq!(way_out.command.as_deref(), Some(asked::REMOVE_KEPT_ACCOUNTS));

    keyring.store("session-key", Secret::from(key)).expect("the Mac unlocked");
    process.try_again().await.expect("opened");
    assert_eq!(process.standing(), &Standing::Open);
    fake.watch_guard(process.core().expect("open").guard());
    let (mail, _heard) = reconnected(&process, App::Mail).await;
    let mut seen = mail.open(View::Accounts).await.expect("open");
    let rows = until(&mut seen, |rows| accounts(rows).len() == 1).await;
    assert_eq!(accounts(&rows)[0].key, TEST_USER_ID, "the account and its stores kept");
    process.quit();
}

/// Quit Cera from any app reaches the core process, which tells every app to quit and waits for them to go.
#[tokio::test(flavor = "multi_thread")]
async fn quit_cera_reaches_the_core_process_and_every_app_quits() {
    let fake = signed_in().await;
    let mut process = remote::process(&fake).await;
    let (mail, mut mail_heard) = remote::app(&process, App::Mail).await;
    let (contacts, mut contacts_heard) = remote::app(&process, App::Contacts).await;
    let (_, outcome) = contacts.command(its_own(asked::QUIT_CERA)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
    assert_eq!(in_time(process.asked()).await, Asked::QuitCera);

    let quitting = {
        let service = process.service();
        let apps = async {
            assert_eq!(in_time(mail_heard.recv()).await, Some(Event::Routed(Route::Quit)));
            assert_eq!(in_time(contacts_heard.recv()).await, Some(Event::Routed(Route::Quit)));
            drop((mail, contacts));
        };
        let started = std::time::Instant::now();
        tokio::join!(service.quit_apps(WAIT), apps);
        started.elapsed()
    };
    assert!(quitting < WAIT, "the apps went, and the wait ended with them");
    assert_eq!(process.service().connected(), 0);
    process.quit();
}

/// Refuses every app, as the Mac's check refuses code not signed as Cera's.
struct Refusing;

impl PeerCheck for Refusing {
    fn check(&self, _socket: std::os::fd::RawFd) -> Result<String, String> {
        Err("not signed as Cera's".to_owned())
    }
}

/// An app the platform's peer check refuses is closed unanswered: it is not told a thing.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_the_peer_check_refuses_is_closed_unanswered() {
    let fake = signed_in().await;
    let opening = Opening { peer: Some(Arc::new(Refusing)), ..remote::opening(&fake) };
    let process = Process::start(opening).await.expect("started");
    fake.watch_guard(process.core().expect("open").guard());
    let refused = Client::connect(process.service().path(), App::Mail, None).await;
    assert!(refused.is_err(), "refused");
    assert_eq!(process.service().connected(), 0);
    process.quit();
}

/// Keep Running in the Background on, as by default, the core process runs on once the last app quits; off, it ends
/// then. Started with no app (at login), it waits for one to come and go.
#[tokio::test(flavor = "multi_thread")]
async fn the_core_process_ends_with_the_last_app_unless_kept_running() {
    use cera_core::preferences::{FILE, Preferences};
    let fake = signed_in().await;
    let process = remote::process(&fake).await;
    // An app comes and goes while the core process waits to be alone.
    let comes_and_goes = || async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (mail, _heard) = remote::app(&process, App::Mail).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        drop(mail);
    };
    let alone = || tokio::time::timeout(Duration::from_secs(1), process.alone_and_not_kept());
    assert!(alone().await.is_err(), "no app yet: it runs on");
    let (kept, ()) = tokio::join!(alone(), comes_and_goes());
    assert!(kept.is_err(), "kept running in the background");

    let settings = fake.paths().data.join(FILE);
    Preferences { run_in_background: false, ..Preferences::load(&settings) }.save(&settings).expect("saved");
    let (ended, ()) = tokio::join!(alone(), comes_and_goes());
    assert!(ended.is_ok(), "the last app quit: it ends");
    process.quit();
}

/// A notification clicked, or a button that shows a window (`Process::answer`), is carried to the app whose window it
/// is, waiting for its hello when it is not running yet (Launch Services is starting it for the click): a message to
/// Cera Mail, an event to Cera Calendar. A button done with no window, with no background running it, routes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_notifications_click_is_carried_to_its_app() {
    use cera_core::notify::notice::Target;
    let fake = signed_in().await;
    let process = remote::process(&fake).await;
    assert!(process.answer(Target::Message { account: TEST_USER_ID.to_owned(), id: 7 }).is_none(), "routed, not worked");
    let event = Target::Event { account: TEST_USER_ID.to_owned(), calendar: "c".into(), event: "e".into(), start: 5, all_day: false };
    process.answer(event);
    assert!(process.answer(Target::Read { account: TEST_USER_ID.to_owned(), id: 7 }).is_none(), "no background here");
    let (_mail, mut mail_heard) = remote::app(&process, App::Mail).await;
    assert_eq!(in_time(mail_heard.recv()).await, Some(Event::Routed(Route::Message { account: TEST_USER_ID.to_owned(), id: 7 })));
    let (_calendar, mut calendar_heard) = remote::app(&process, App::Calendar).await;
    let heard = in_time(calendar_heard.recv()).await;
    assert_eq!(
        heard,
        Some(Event::Routed(Route::Event { account: TEST_USER_ID.to_owned(), calendar: "c".into(), event: "e".into(), start: 5, all_day: false }))
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(mail_heard.try_recv().is_err(), "nothing more for Mail");
    process.quit();
}

/// An update Sparkle found is said in every app's window, with Update Cera…, until it goes; Check for Updates… reaches
/// the core process, which shows Sparkle's window.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_found_is_said_in_every_apps_window_and_check_for_updates_reaches_the_core() {
    use cera_wire::views::Rows;
    let fake = signed_in().await;
    let mut process = remote::process(&fake).await;
    let (calendar, _heard) = remote::app(&process, App::Calendar).await;
    let mut pages = calendar.open(View::Pages).await.expect("the pages");
    let notice = |rows: &Rows| match rows {
        Rows::Pages(rows) => rows.iter().find(|row| row.key == "notice").map(|row| row.page.clone()),
        _ => None,
    };
    let before = until(&mut pages, |rows| matches!(rows, Rows::Pages(_))).await;
    assert_eq!(notice(&before), None, "nothing to say yet");

    let found = cera_core::updates::Found { version: "0.2.0".into(), build: "202701051230".into() };
    process.update_found(Some(found));
    let said = until(&mut pages, |rows| notice(rows).is_some()).await;
    let page = notice(&said).expect("the notice");
    assert_eq!(page.kind.as_deref(), Some("update"));
    assert_eq!(page.words, "Cera 0.2.0 (build 202701051230) is available.");
    assert_eq!(page.offers[0].title, "Update Cera…");
    assert_eq!(page.offers[0].act.as_deref(), Some(cera_core::updates::CHECK_FOR_UPDATES), "the app's act: it yields to the core");
    process.update_found(None);
    until(&mut pages, |rows| matches!(rows, Rows::Pages(_)) && notice(rows).is_none()).await;

    let (_, outcome) = calendar.command(its_own(cera_core::updates::CHECK_FOR_UPDATES)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
    assert_eq!(in_time(process.asked()).await, Asked::CheckForUpdates);
    drop((pages, calendar));
    process.quit();
}

/// An update ready restarts every app as the new version by the core's rules (`update_restart`): an editor open in
/// an app holds it until it is closed; then each app is asked to quit, and `restart.json` keeps the apps that had a
/// window shown (Mail; not Contacts, whose windows were closed), which the new core opens again. A core that ran alone
/// comes back alone.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_ready_restarts_the_apps_that_were_shown_after_an_editor_closes() {
    use cera_core::update_restart::{Answer, Wait};
    use cera_wire::messages::Windows;
    let fake = signed_in().await;
    let mut process = remote::process(&fake).await;
    let (mail, mut mail_heard) = remote::app(&process, App::Mail).await;
    let (contacts, mut contacts_heard) = remote::app(&process, App::Contacts).await;
    mail.windows(Windows::InUse).await.expect("said");
    contacts.windows(Windows::Closed).await.expect("said");
    contacts.editing(true).await.expect("said");
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(process.restart_asked(), Answer::Waiting(Wait::Editing), "a contact being edited holds it");
    contacts.editing(false).await.expect("said");
    // As the bridge's loop does: each change looked at, until nothing holds it (an earlier change may wake it first).
    let mut goes = None;
    for _ in 0..20 {
        if tokio::time::timeout(Duration::from_millis(250), process.busy_changed()).await.is_ok() {
            goes = process.restart_changed();
        }
        if goes.is_some() {
            break;
        }
    }
    assert!(goes.is_some(), "the editor closed: it goes");

    let preparing = process.prepare_restart();
    let apps = async {
        assert_eq!(in_time(mail_heard.recv()).await, Some(Event::Routed(Route::Quit)));
        assert_eq!(in_time(contacts_heard.recv()).await, Some(Event::Routed(Route::Quit)));
        drop((mail, contacts));
    };
    let (reopen, ()) = tokio::join!(preparing, apps);
    assert_eq!(reopen.apps, [App::Mail], "the app with a window shown, not the one with none");
    process.quit();

    // The new core: Mail opened again, once.
    let process = remote::process(&fake).await;
    assert_eq!(process.reopened(), [App::Mail]);
    assert!(process.reopened().is_empty(), "taken once");
    // Asked with no app, it restarts at once and comes back alone.
    let mut process = process;
    assert_eq!(process.restart_asked(), Answer::Now(cera_core::update_restart::Mode::Background));
    assert!(process.prepare_restart().await.apps.is_empty());
    process.quit();
    let process = remote::process(&fake).await;
    assert!(process.reopened().is_empty(), "alone, as it ran");
    process.quit();
}
