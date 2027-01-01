//! An account's Mail Rules forms on the Mac (`cera_core::rules`, `View::Rules`; docs/design/mac.md, 3.6): the Accounts
//! page's rows that open them (Folders and Labels has its own, `mac_places.rs`), and Filters, the filter builder, Blocked Senders and Auto-Reply over the apps'
//! library on a real socket and a fake Proton, each asking Proton what GNOME's Preferences asks. The requests each
//! asks are held to their budgets in `guard.rs`.

use cera_wire::hello::App;
use cera_wire::messages::{Outcome, Value};
use cera_wire::views::{Control, Rows, SettingsRow, View};
use mail_common::test_utils::message_body::TEST_USER_ID;

use crate::common::FakeProton;
use crate::filters::{kept, mount_filters, newsletters};
use crate::mac_settings::{change, row, settings};
use crate::remote;

const SESSION: u64 = 7;

fn key(rest: &str) -> String {
    format!("rules/{SESSION}/{rest}")
}

fn form(what: &str, id: Option<&str>) -> View {
    View::Rules { session: SESSION, what: what.to_owned(), account: TEST_USER_ID.to_owned(), id: id.map(str::to_owned) }
}

fn on(row: &SettingsRow) -> bool {
    match &row.slots[0].control {
        Control::Switch { on, .. } => *on,
        other => panic!("not a switch: {other:?}"),
    }
}

/// The rows of the first slot of a listed row (its switch), by the row's title.
fn listed<'a>(rows: &'a Rows, title: &str) -> &'a SettingsRow {
    settings(rows).iter().find(|row| row.title == title).unwrap_or_else(|| panic!("no row {title}"))
}

async fn done(client: &cera_client::Client, setting: &str, account: Option<&str>, value: Value) {
    let (_, outcome) = client.change(change(setting, account, value)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
}

async fn started() -> (FakeProton, cera_core::remote::Process, cera_client::Client) {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;
    (fake, process, mail)
}

#[tokio::test(flavor = "multi_thread")]
async fn each_account_has_its_mail_rules_on_its_page_and_each_opens_a_form() {
    let (_fake, _process, mail) = started().await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    for (setting, what) in [("auto-reply", "auto-reply"), ("filters", "filters"), ("folders-and-labels", "folders"), ("blocked-senders", "blocked"), ("signatures", "signatures")] {
        let opener = row(&rows, &format!("account:{TEST_USER_ID}:{setting}"));
        assert_eq!(opener.slots[0].account.as_deref(), Some(TEST_USER_ID));
        match &opener.slots[0].control {
            Control::Button { act, .. } => assert_eq!(act.as_deref(), Some(format!("open:rules:{what}").as_str())),
            other => panic!("not a button: {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_are_listed_switched_ordered_and_deleted_as_gnome_does_and_each_change_is_one_request() {
    let fake = FakeProton::new().await;
    mount_filters(&fake, vec![kept("a", "Newsletters", 1, 0, Some(&newsletters())), kept("b", "Written", 0, 1, None)]).await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;

    let mut list = mail.open(form("filters", None)).await.expect("open");
    let rows = remote::until(&mut list, |_| true).await;
    assert!(on(listed(&rows, "Newsletters")), "on as Proton has it");
    assert!(!on(listed(&rows, "Written")));
    assert_eq!(listed(&rows, "Written").slots.len(), 2, "its switch and its menu");
    assert_eq!(fake.requests("GET", "/mail/v4/filters").await.len(), 1);

    done(&mail, &key("filter/b/toggle"), None, Value::Switch(true)).await;
    remote::until(&mut list, |rows| on(listed(rows, "Written"))).await;
    assert_eq!(fake.requests("PUT", "/mail/v4/filters/b/enable").await.len(), 1);

    // Move Down the first: the order is asked of Proton once, and the list follows.
    done(&mail, &key("filter/a/down"), None, Value::Press).await;
    let rows = remote::until(&mut list, |rows| settings(rows).iter().position(|row| row.title == "Written") < settings(rows).iter().position(|row| row.title == "Newsletters")).await;
    assert!(settings(&rows).iter().any(|row| row.title == "Newsletters"));
    assert_eq!(fake.requests("PUT", "/mail/v4/filters/order").await.len(), 1);

    done(&mail, &key("filter/b/delete"), None, Value::Press).await;
    remote::until(&mut list, |rows| !settings(rows).iter().any(|row| row.title == "Written")).await;
    assert_eq!(fake.requests("DELETE", "/mail/v4/filters/b").await.len(), 1);
    assert_eq!(fake.requests("GET", "/mail/v4/filters").await.len(), 1, "the list is kept, not read again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filter_is_built_in_a_form_and_saved_once_and_a_form_not_finished_is_refused_in_words() {
    let fake = FakeProton::new().await;
    mount_filters(&fake, vec![]).await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;

    let mut builder = mail.open(form("filter", None)).await.expect("open");
    let rows = remote::until(&mut builder, |_| true).await;
    assert!(settings(&rows).iter().any(|row| row.key == "rules:name"));
    assert!(settings(&rows).iter().any(|row| row.key == "rules:save"));

    // Saved with no name: refused in the core's words, and nothing reaches Proton.
    let (_, outcome) = mail.change(change(&key("save"), None, Value::Press)).await.expect("answered");
    assert!(matches!(outcome, Outcome::Refused { .. }), "{outcome:?}");
    assert!(fake.requests("POST", "/mail/v4/filters").await.is_empty());

    done(&mail, &key("name"), None, Value::Text("Receipts".into())).await;
    done(&mail, &key("c/0/v/0"), None, Value::Text("news@example.com".into())).await;
    done(&mail, &key("folder"), None, Value::Choice("archive".into())).await;
    done(&mail, &key("save"), None, Value::Press).await;
    let made = fake.requests("POST", "/mail/v4/filters").await;
    assert_eq!(made.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&made[0].body).expect("json");
    assert_eq!(body["Name"], "Receipts");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_blocked_is_listed_and_unblocked_from_its_row_with_no_read_of_its_own() {
    use crate::sender::blocked_at_proton;
    let fake = FakeProton::new().await;
    fake.proton.mock_post_incoming_default(blocked_at_proton("ana@example.com")).await;
    fake.proton.mock_delete_incoming_default().await;
    let (core, account) = fake.sign_in().await;
    account.block_sender("ana@example.com").await.expect("blocked").done(std::time::Duration::from_secs(10)).await.expect("Proton has it");
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;
    let reads = fake.requests("GET", "/mail/v4/incomingdefaults").await.len();

    let mut blocked = mail.open(form("blocked", None)).await.expect("open");
    let rows = remote::until(&mut blocked, |_| true).await;
    assert!(settings(&rows).iter().any(|row| row.title == "ana@example.com"));
    assert_eq!(fake.requests("GET", "/mail/v4/incomingdefaults").await.len(), reads, "read from the store");

    done(&mail, &key("unblock/ana@example.com"), None, Value::Press).await;
    remote::until(&mut blocked, |rows| !settings(rows).iter().any(|row| row.title == "ana@example.com")).await;
    fake.waits_for("the unblock", |request| request.method.as_str() == "PUT" && request.url.path().ends_with("/mail/v4/incomingdefaults/delete")).await;
    assert_eq!(fake.requests("PUT", "/mail/v4/incomingdefaults/delete").await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_the_core_does_not_have_and_a_change_of_a_form_not_open_are_said_in_words() {
    let (_fake, _process, mail) = started().await;
    let mut nothing = mail.open(form("frobnicate", None)).await.expect("open");
    let rows = remote::until(&mut nothing, |_| true).await;
    assert!(settings(&rows).iter().any(|row| row.meaning.contains("no form")), "{rows:?}");
    let (_, outcome) = mail.change(change("rules/999/name", None, Value::Text("x".into()))).await.expect("answered");
    assert!(matches!(outcome, Outcome::Refused { .. }), "{outcome:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn default_calendar_chooses_among_the_calendars_the_store_has_and_asks_proton_nothing() {
    let fake = FakeProton::new().await;
    crate::guard::two_calendars_listed(&fake).await;
    let (core, account) = fake.sign_in().await;
    account.calendars().await.expect("listed once, as the Calendar window does");
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;
    let lists = || async { fake.requests("GET", "/calendar/v1").await.iter().filter(|request| request.url.path() == "/api/calendar/v1").count() };
    let before = lists().await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    match &row(&rows, "set:default-calendar").slots[0].control {
        Control::Choice { options, .. } => assert_eq!(options.iter().map(|choice| choice.key.as_str()).collect::<Vec<_>>(), ["cal1", "cal2"]),
        other => panic!("not a choice: {other:?}"),
    }
    assert_eq!(lists().await, before, "the list is read from the store, not asked of Proton");
}

#[tokio::test(flavor = "multi_thread")]
async fn search_message_content_is_on_the_privacy_page_for_each_account_and_a_press_of_pause_is_refused_for_no_account() {
    let (_fake, _process, mail) = started().await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    let content = row(&rows, "set:search-content");
    assert_eq!(content.page, "privacy");
    assert_eq!(content.slots.len(), 1);
    assert_eq!(content.slots[0].account.as_deref(), Some(TEST_USER_ID));
    let (_, outcome) = mail.change(change("search-content-pause", None, Value::Press)).await.expect("answered");
    assert!(matches!(outcome, Outcome::Refused { .. }), "{outcome:?}");
}
