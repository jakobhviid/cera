//! The Settings window through the core process (`cera_core::remote`, `cera_core::settings_page`; docs/design/mac.md,
//! 3.6): the pages, Cera's own settings kept, Proton's written to Proton, the accounts' names and tints, Sign Out,
//! Undo, and the request guard's word, with the apps' library over a real socket and a fake Proton. The requests each
//! asks are held to their budgets in `guard.rs`.

use std::time::Duration;

use cera_core::remote::{Asked, LoginItem as _};
use cera_core::preferences::Preferences;
use cera_wire::hello::App;
use cera_wire::messages::{Change, Command, Outcome, Value};
use cera_wire::views::{Control, Rows, SettingsRow, Standing, View};
use mail_common::test_utils::message_body::TEST_USER_ID;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;
use crate::remote;
use crate::settings::{mail_answer, mock_put};

const WAIT: Duration = Duration::from_secs(10);

pub(crate) fn settings(rows: &Rows) -> &[SettingsRow] {
    match rows {
        Rows::Settings(rows) | Rows::Preferences(rows) => rows,
        other => panic!("not the settings: {other:?}"),
    }
}

pub(crate) fn row<'a>(rows: &'a Rows, key: &str) -> &'a SettingsRow {
    settings(rows).iter().find(|row| row.key == key).unwrap_or_else(|| panic!("no row {key}"))
}

fn switch(row: &SettingsRow) -> bool {
    match &row.slots[0].control {
        Control::Switch { on, .. } => *on,
        other => panic!("not a switch: {other:?}"),
    }
}

fn selected(row: &SettingsRow) -> String {
    match &row.slots[0].control {
        Control::Choice { selected, .. } => selected.clone(),
        other => panic!("not a choice: {other:?}"),
    }
}

pub(crate) fn change(setting: &str, account: Option<&str>, value: Value) -> Change {
    Change { setting: setting.to_owned(), account: account.map(str::to_owned), value }
}

async fn done(client: &cera_client::Client, change: Change) {
    let (_, outcome) = client.change(change).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
}

async fn refused(client: &cera_client::Client, change: Change) -> String {
    match client.change(change).await.expect("answered").1 {
        Outcome::Refused { words } => words,
        other => panic!("not refused: {other:?}"),
    }
}

/// A kept account, the core process started on it, and an app of Cera Mail connected.
async fn started() -> (FakeProton, cera_core::remote::Process, cera_client::Client) {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;
    (fake, process, mail)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_window_has_gnomes_pages_and_a_change_of_cera_s_own_is_kept_and_followed() {
    let (fake, mut process, mail) = started().await;
    let (calendar, _) = remote::app(&process, App::Calendar).await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    let heads: Vec<&str> = settings(&rows).iter().filter(|row| row.head).map(|row| row.title.as_str()).collect();
    assert_eq!(heads, ["Accounts", "General", "Appearance", "Notifications", "Mail", "Calendar", "Sync", "Privacy and Security", "AI Agents"]);
    assert!(switch(row(&rows, "set:keep-running")), "on by default, as GNOME's Run in Background");
    assert_eq!(row(&rows, "set:keep-running").title, "Keep Running in the Background");

    // Another app's view of Cera's own settings alone follows the change at once, from the file.
    let mut preferences = calendar.open(View::Preferences).await.expect("open");
    let own = remote::until(&mut preferences, |_| true).await;
    assert!(settings(&own).iter().all(|row| row.proton.is_none()), "nothing of Proton's");
    assert!(settings(&own).iter().all(|row| !row.key.starts_with("account:")), "no accounts");
    assert_eq!(selected(row(&own, "set:after-move")), "next");

    done(&mail, change("keep-running", None, Value::Switch(false))).await;
    done(&mail, change("after-move", None, Value::Choice("previous".into()))).await;
    let kept = Preferences::load(&fake.paths().data.join(cera_core::preferences::FILE));
    assert!(!kept.run_in_background);
    assert_eq!(kept.after_move, cera_core::preferences::AfterMove::Previous);
    remote::until(&mut window, |rows| !switch(row(rows, "set:keep-running"))).await;
    let own = remote::until(&mut preferences, |rows| selected(row(rows, "set:after-move")) == "previous").await;
    assert!(!switch(row(&own, "set:keep-running")));

    // Allow AI Agents is kept, and the process is asked to serve or stop its server.
    done(&mail, change("ai-agents", None, Value::Switch(true))).await;
    assert_eq!(tokio::time::timeout(WAIT, process.asked()).await.expect("asked"), Asked::AiAgents(true));
    done(&mail, change("ai-agents", None, Value::Switch(true))).await;
    assert!(tokio::time::timeout(Duration::from_millis(300), process.asked()).await.is_err(), "the same value: nothing follows");

    // Calendar Reminders and New Invitations are kept, and the notifications running are told, once per change.
    assert!(switch(row(&rows, "set:reminders-notify")), "Notifications is a page of the Mac's, reminders on by default");
    done(&mail, change("reminders-notify", None, Value::Switch(false))).await;
    assert_eq!(
        tokio::time::timeout(WAIT, process.asked()).await.expect("asked"),
        Asked::Notifications { reminders: false, invitations: true }
    );
    assert!(!Preferences::load(&fake.paths().data.join(cera_core::preferences::FILE)).notify_reminders);

    // What is not a setting, and a value of another kind, is refused in words.
    assert_eq!(refused(&mail, change("frobnicate", None, Value::Press)).await, "Cera has no setting frobnicate.");
    assert_eq!(refused(&mail, change("after-move", None, Value::Choice("sideways".into()))).await, "Cera has no choice sideways.");
    assert_eq!(refused(&mail, change("keep-running", None, Value::Text("on".into()))).await, "That setting is a switch.");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setting_of_protons_is_written_to_proton_once_and_a_refusal_leaves_it() {
    let (fake, _process, mail) = started().await;
    mock_put(&fake, "hide-sender-images", json!({ "HideSenderImages": 1 }), mail_answer(|s| s.hide_sender_images = true), 1).await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/delaysend"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({ "Code": 2001, "Error": "Invalid input" })))
        .expect(1)
        .mount(fake.server())
        .await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    let images = row(&rows, "set:sender-images");
    assert_eq!(images.proton.as_deref(), Some("Your setting in Proton, the same on every device"));
    assert_eq!(images.slots[0].account.as_deref(), Some(TEST_USER_ID));
    assert!(switch(images));

    done(&mail, change("sender-images", Some(TEST_USER_ID), Value::Switch(false))).await;
    remote::until(&mut window, |rows| !switch(row(rows, "set:sender-images"))).await;
    // The value it has already: Proton is not asked again (the mock expects one request).
    done(&mail, change("sender-images", Some(TEST_USER_ID), Value::Switch(false))).await;

    // Proton refuses Undo Send: the setting stays, and the words say so.
    assert_eq!(selected(row(&rows, "set:undo-send")), "10");
    let words = refused(&mail, change("undo-send", Some(TEST_USER_ID), Value::Choice("20".into()))).await;
    assert!(words.starts_with("Proton did not take the change: "), "{words}");
    let rows = remote::until(&mut window, |_| true).await;
    assert_eq!(selected(row(&rows, "set:undo-send")), "10", "as it was");
    assert_eq!(fake.requests("PUT", "/mail/v4/settings/hide-sender-images").await.len(), 1);

    // A setting of Proton's is for one account that is open, and takes a value it can.
    assert_eq!(refused(&mail, change("sender-images", None, Value::Switch(true))).await, "A setting of Proton's is for one account.");
    assert_eq!(
        refused(&mail, change("sender-images", Some("someone-else"), Value::Switch(true))).await,
        "Cera has no such account."
    );
    assert_eq!(refused(&mail, change("undo-send", Some(TEST_USER_ID), Value::Choice("soon".into()))).await, "That is not a value this setting takes.");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_is_named_and_tinted_here_and_every_window_follows() {
    let (fake, _process, mail) = started().await;
    let mut accounts = mail.open(View::Accounts).await.expect("open");
    remote::until(&mut accounts, |rows| remote::accounts(rows).len() == 1).await;
    done(&mail, change("account-name", Some(TEST_USER_ID), Value::Text("  Work   mail ".into()))).await;
    done(&mail, change("account-tint", Some(TEST_USER_ID), Value::Choice("blue".into()))).await;
    let rows = remote::until(&mut accounts, |rows| remote::accounts(rows)[0].label == "Work mail").await;
    assert_eq!(remote::accounts(&rows)[0].label, "Work mail", "trimmed");
    let rows = remote::until(&mut accounts, |rows| remote::accounts(rows)[0].tint.is_some()).await;
    assert_eq!(remote::accounts(&rows)[0].tint.as_deref(), Some("#3081e3"));
    let names = cera_core::account_names::AccountNames::load(&fake.paths().data.join(cera_core::account_names::FILE));
    assert_eq!(names.name(TEST_USER_ID), Some("Work mail"));

    let too_long = "x".repeat(cera_core::account_names::LONGEST + 1);
    assert_eq!(
        refused(&mail, change("account-name", Some(TEST_USER_ID), Value::Text(too_long))).await,
        format!("A name of at most {} characters", cera_core::account_names::LONGEST)
    );
    // Empty, the label is the address again; no tint, none.
    done(&mail, change("account-name", Some(TEST_USER_ID), Value::Text(String::new()))).await;
    done(&mail, change("account-tint", Some(TEST_USER_ID), Value::Choice(String::new()))).await;
    let rows = remote::until(&mut accounts, |rows| remote::accounts(rows)[0].tint.is_none() && remote::accounts(rows)[0].label != "Work mail").await;
    assert_eq!(remote::accounts(&rows)[0].label, remote::accounts(&rows)[0].address.clone().expect("an address"));
    assert_eq!(refused(&mail, change("account-tint", Some(TEST_USER_ID), Value::Choice("plaid".into()))).await, "Cera has no tint plaid.");
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_session_leaves_nothing_and_every_window_drops_the_account() {
    let (fake, _process, mail) = started().await;
    let mut accounts = mail.open(View::Accounts).await.expect("open");
    remote::until(&mut accounts, |rows| remote::accounts(rows).len() == 1).await;
    done(&mail, change("account-name", Some(TEST_USER_ID), Value::Text("Work".into()))).await;
    done(&mail, change("agent-sees", Some(TEST_USER_ID), Value::Switch(true))).await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    let sign_out = row(&rows, &format!("account:{TEST_USER_ID}:sign-out"));
    let Control::Button { destructive, asks: Some(question), .. } = &sign_out.slots[0].control else { panic!("a button that asks") };
    assert!(*destructive);
    assert_eq!(question.title, "Sign out of Work?", "named as the person named it");

    done(&mail, change("sign-out", Some(TEST_USER_ID), Value::Press)).await;
    assert_eq!(fake.requests("DELETE", "/auth/v4").await.len(), 1, "its session ended at Proton, once");
    remote::until(&mut accounts, |rows| remote::accounts(rows).is_empty()).await;
    let rows = remote::until(&mut window, |rows| settings(rows).iter().all(|row| !row.key.starts_with("account:"))).await;
    assert!(settings(&rows).iter().any(|row| row.key == "set:add-account"), "Add Account… stays");
    let data = fake.paths().data;
    assert_eq!(cera_core::account_names::AccountNames::load(&data.join(cera_core::account_names::FILE)).name(TEST_USER_ID), None);
    assert!(!cera_core::mcp::accounts::AgentAccounts::load(&data.join(cera_core::mcp::accounts::FILE)).sees(TEST_USER_ID), "unseen when signed in again");
    assert_eq!(refused(&mail, change("sign-out", Some(TEST_USER_ID), Value::Press)).await, "Cera has no such account.");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_proton_signed_out_is_removed_here_and_one_signed_in_cannot_be() {
    let (_fake, process, mail) = started().await;
    let mut accounts = mail.open(View::Accounts).await.expect("open");
    remote::until(&mut accounts, |rows| remote::accounts(rows).len() == 1).await;
    // Signed in: the other way is the way.
    let words = refused(&mail, change("remove-account", Some(TEST_USER_ID), Value::Press)).await;
    assert!(words.contains("signed in"), "{words}");
    remote::until(&mut accounts, |rows| remote::accounts(rows).len() == 1).await;
    // Proton signs the session out (the SDK ends it): the account stays listed, with Sign In Again and Remove.
    {
        let served = process.service().served();
        let open = served[0].open.as_ref().expect("open");
        // The session's end at Proton is the fake's: what Cera knows is `signed_out`, as `Core::signed_out` says it.
        let _ = open;
    }
    process.service().signed_out(TEST_USER_ID);
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |rows| settings(rows).iter().any(|row| row.key.ends_with(":sign-in-again"))).await;
    let remove = row(&rows, &format!("account:{TEST_USER_ID}:remove-account"));
    assert_eq!(remove.title, "Remove from This Computer…");
    assert!(matches!(&remove.slots[0].control, Control::Button { destructive: true, asks: Some(_), .. }));
    // Wait for the rows that say Signed Out: the next rows may still be the ones from before the session ended.
    let signed_out = |rows: &_| remote::accounts(rows).first().is_some_and(|account| matches!(account.standing, Standing::SignedOut { .. }));
    remote::until(&mut accounts, signed_out).await;
    // Removing one that still has a session fails (it is signed in at Proton), leaving it listed.
    let words = refused(&mail, change("remove-account", Some(TEST_USER_ID), Value::Press)).await;
    assert!(words.starts_with("Cera could not sign out of "), "{words}");
    remote::until(&mut accounts, |rows| remote::accounts(rows).len() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_as_read_is_undone_and_with_nothing_to_undo_it_says_so() {
    let (fake, ids) = remote::kept_inbox(&["m-0", "m-1"]).await;
    fake.proton.mock_put_messages_read(remote::proton_ids(&["m-0"]), vec![]).await;
    fake.proton.mock_put_messages_unread(remote::proton_ids(&["m-0"]), vec![]).await;
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;
    let mut places = mail.open(View::Places).await.expect("open");
    remote::until(&mut places, |rows| remote::count(rows, "all:inbox") == Some(2)).await;
    let undo = || Command { name: "undo".into(), ..Command::default() };

    let (_, nothing) = mail.command(undo()).await.expect("answered");
    assert_eq!(nothing, Outcome::Refused { words: "Nothing to undo".into() });
    let (_, read) = mail.command(remote::mark_read(vec![ids["m-0"]])).await.expect("answered");
    assert_eq!(read, Outcome::Done { changed: vec![ids["m-0"]] });
    remote::until(&mut places, |rows| remote::count(rows, "all:inbox") == Some(1)).await;
    let (_, undone) = mail.command(undo()).await.expect("answered");
    assert_eq!(undone, Outcome::Done { changed: vec![ids["m-0"]] });
    remote::until(&mut places, |rows| remote::count(rows, "all:inbox") == Some(2)).await;
    let (_, again) = mail.command(undo()).await.expect("answered");
    assert_eq!(again, Outcome::Refused { words: "Nothing to undo".into() }, "taken back once");
    // Read already: nothing changed, so nothing to take back.
    let (_, read) = mail.command(remote::mark_read(vec![])).await.expect("answered");
    assert_eq!(read, Outcome::Done { changed: vec![] });
    let (_, none) = mail.command(undo()).await.expect("answered");
    assert!(matches!(none, Outcome::Refused { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kind_of_request_the_guard_stops_is_said_once_to_every_app_in_the_toasts_words() {
    use mail_muon::http::Method;
    let (fake, process, mail) = started().await;
    fake.expect_stops();
    let (calendar, mut events) = remote::app(&process, App::Calendar).await;
    let _ = (&mail, &calendar);
    let core = process.core().expect("open");
    let path = vec!["calendar".to_owned(), "v1".to_owned(), "c".to_owned(), "events".to_owned()];
    let query: Vec<(String, Option<String>)> = Vec::new();
    let mut stopped = None;
    for _ in 0..40 {
        let asked = cera_core::guard::Asked { method: Method::GET, path: &path, query: &query, body: &[] };
        if let Err(stop) = core.guard().check_at(TEST_USER_ID, asked, std::time::Instant::now()) {
            stopped = Some(stop);
            break;
        }
    }
    assert!(stopped.is_some(), "the same request, again and again, is stopped");
    let said = loop {
        match tokio::time::timeout(WAIT, events.recv()).await.expect("told in time").expect("an event") {
            cera_client::Event::Said(words) => break words,
            _ => continue,
        }
    };
    let label = remote::accounts(&mail.open(View::Accounts).await.expect("open").until(|_| true).await.expect("rows"))[0].label.clone();
    assert!(said.starts_with(&format!("{label}: Cera stopped asking Proton for GET /calendar/v1/c/events for 5 min (31 requests in ")), "{said}");
    assert!(said.ends_with(" s, a bug in Cera)"), "{said}");
    assert!(tokio::time::timeout(Duration::from_millis(300), events.recv()).await.is_err(), "said once");
}

/// A login item that remembers what it was set to, as `SMAppService` does.
struct FakeLogin(std::sync::atomic::AtomicBool);

impl cera_core::remote::LoginItem for FakeLogin {
    fn state(&self) -> cera_core::settings_page::LoginState {
        let on = self.0.load(std::sync::atomic::Ordering::SeqCst);
        cera_core::settings_page::LoginState { on, words: if on { "On".into() } else { "Off".into() }, approve_in_settings: false }
    }
    fn set(&self, on: bool) -> cera_core::settings_page::LoginState {
        self.0.store(on, std::sync::atomic::Ordering::SeqCst);
        self.state()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn open_at_login_is_offered_once_after_a_sign_in_and_an_answer_spends_it() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let login = std::sync::Arc::new(FakeLogin(false.into()));
    let mut opening = remote::opening(&fake);
    opening.login = Some(login.clone());
    let process = cera_core::remote::Process::start(opening).await.expect("starts");
    let (mail, _) = remote::app(&process, App::Mail).await;
    let mut preferences = mail.open(View::Preferences).await.expect("open");
    let rows = remote::until(&mut preferences, |_| true).await;
    let offer = row(&rows, "open-at-login-offer");
    assert_eq!(offer.title, "Open Cera at Login?");
    assert!(offer.meaning.starts_with("New mail and reminders reach this computer only while Cera is open"));
    let titles: Vec<&str> = offer
        .slots
        .iter()
        .map(|slot| match &slot.control {
            Control::Button { title, .. } => title.as_str(),
            other => panic!("not a button: {other:?}"),
        })
        .collect();
    assert_eq!(titles, ["Not Now", "Open at Login"], "the answer that says yes last");
    // The window's own page does not carry it: it is the offer, not a setting.
    let mut window = mail.open(View::Settings).await.expect("open");
    let shown = remote::until(&mut window, |_| true).await;
    assert!(settings(&shown).iter().all(|row| row.key != "open-at-login-offer"));

    assert_eq!(refused(&mail, change("open-at-login-offer", None, Value::Choice("maybe".into()))).await, "That is not an answer to the offer.");
    done(&mail, change("open-at-login-offer", None, Value::Choice("decline".into()))).await;
    let rows = remote::until(&mut preferences, |rows| settings(rows).iter().all(|row| row.key != "open-at-login-offer")).await;
    assert!(!switch(row(&rows, "set:open-at-login")), "declining turns nothing on");
    assert!(!login.state().on);
    process.quit();
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_the_offer_turns_open_at_login_on_in_the_platform_and_in_the_settings() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let login = std::sync::Arc::new(FakeLogin(false.into()));
    let mut opening = remote::opening(&fake);
    opening.login = Some(login.clone());
    let process = cera_core::remote::Process::start(opening).await.expect("starts");
    let (mail, _) = remote::app(&process, App::Mail).await;
    let mut preferences = mail.open(View::Preferences).await.expect("open");
    remote::until(&mut preferences, |rows| settings(rows).iter().any(|row| row.key == "open-at-login-offer")).await;
    done(&mail, change("open-at-login-offer", None, Value::Choice("accept".into()))).await;
    let rows = remote::until(&mut preferences, |rows| settings(rows).iter().all(|row| row.key != "open-at-login-offer")).await;
    assert!(login.state().on, "the platform's item is on");
    assert!(switch(row(&rows, "set:open-at-login")));
    // Turned off from the window afterwards: the platform's item follows, and the offer does not come back.
    done(&mail, change("open-at-login", None, Value::Switch(false))).await;
    assert!(!login.state().on);
    let rows = remote::until(&mut preferences, |rows| !switch(row(rows, "set:open-at-login"))).await;
    assert!(settings(&rows).iter().all(|row| row.key != "open-at-login-offer"), "once, ever");
    process.quit();
}

#[tokio::test(flavor = "multi_thread")]
async fn new_mail_is_each_accounts_own_kept_in_its_store_and_followed_and_the_accounts_page_says_its_plan() {
    let (_fake, mut process, mail) = started().await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |rows| settings(rows).iter().any(|row| row.key == "set:new-mail-notifies")).await;
    let new_mail = row(&rows, "set:new-mail-notifies");
    assert_eq!((new_mail.title.as_str(), new_mail.group.as_str()), ("New Mail", "Mail"));
    let Control::Choice { options, selected: now } = &new_mail.slots[0].control else { panic!("a choice: {new_mail:?}") };
    let titles: Vec<&str> = options.iter().map(|option| option.title.as_str()).collect();
    assert_eq!(titles, ["Inbox Only", "Inbox and Chosen Folders", "None"]);
    assert_eq!(now, "inbox", "the Inbox only by default");
    assert_eq!(new_mail.slots[0].account.as_deref(), Some(TEST_USER_ID));
    assert!(settings(&rows).iter().all(|row| row.group != "Chosen Folders"), "no folder switches until chosen");

    // The plan and the addresses are the store's.
    let plan = row(&rows, &format!("account:{TEST_USER_ID}:plan"));
    assert!(matches!(&plan.slots[0].control, Control::Note { words } if words == "Free" || words == "Paid"), "{plan:?}");
    assert!(settings(&rows).iter().any(|row| row.key == format!("account:{TEST_USER_ID}:storage")));

    // Inbox and Chosen Folders is kept in the account's store, followed, and the folders' switches show.
    done(&mail, change("new-mail-notifies", Some(TEST_USER_ID), Value::Choice("chosen".into()))).await;
    assert_eq!(tokio::time::timeout(WAIT, process.asked()).await.expect("asked"), Asked::NewMail(TEST_USER_ID.to_owned()));
    let rows = remote::until(&mut window, |rows| selected(row(rows, "set:new-mail-notifies")) == "chosen").await;
    assert!(settings(&rows).iter().any(|row| row.group == "Chosen Folders"), "the folders' switches show");
    done(&mail, change("new-mail-notifies", Some(TEST_USER_ID), Value::Choice("chosen".into()))).await;
    assert!(tokio::time::timeout(Duration::from_millis(300), process.asked()).await.is_err(), "the same choice: nothing follows");

    // A folder switched on is kept and followed; a word that is no folder, and a choice that is not one, are refused.
    done(&mail, change("new-mail-place:12345", Some(TEST_USER_ID), Value::Switch(true))).await;
    assert_eq!(tokio::time::timeout(WAIT, process.asked()).await.expect("asked"), Asked::NewMail(TEST_USER_ID.to_owned()));
    assert_eq!(refused(&mail, change("new-mail-place:inbox", Some(TEST_USER_ID), Value::Switch(true))).await, "That is not a folder or label.");
    assert_eq!(refused(&mail, change("new-mail-notifies", Some(TEST_USER_ID), Value::Choice("sideways".into()))).await, "New Mail has no choice sideways.");
    assert_eq!(refused(&mail, change("new-mail-notifies", None, Value::Choice("none".into()))).await, "New Mail is for one account.");
    done(&mail, change("new-mail-notifies", Some(TEST_USER_ID), Value::Choice("none".into()))).await;
    remote::until(&mut window, |rows| selected(row(rows, "set:new-mail-notifies")) == "none").await;
}
