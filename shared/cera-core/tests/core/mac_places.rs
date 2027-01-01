//! An account's Folders and Labels on the Mac (`cera_core::rules::places`, `View::Rules`; docs/design/mac.md, 3.6): the
//! account page's fifth Mail Rules row, the list with its colour switches, the editor (Name, Colour, Folder Location)
//! saved in one request, a folder made and deleted, each over the apps' library on a real socket and a fake Proton,
//! asking Proton what GNOME's Preferences asks. The budgets are in `guard.rs`.

use cera_wire::hello::App;
use cera_wire::messages::{Outcome, Value};
use cera_wire::views::{Control, Rows, SettingsRow, View};
use mail_common::test_utils::message_body::TEST_USER_ID;
use mail_core_api::services::proton::LabelType as ApiLabelType;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;
use crate::mac_settings::{change, row, settings};
use crate::places::{answer, label, with_places};
use crate::remote;

const SESSION: u64 = 11;

fn key(rest: &str) -> String {
    format!("rules/{SESSION}/{rest}")
}

pub(crate) fn form(what: &str, id: Option<&str>) -> View {
    View::Rules { session: SESSION, what: what.to_owned(), account: TEST_USER_ID.to_owned(), id: id.map(str::to_owned) }
}

fn titled<'a>(rows: &'a Rows, title: &str) -> &'a SettingsRow {
    settings(rows).iter().find(|row| row.title == title).unwrap_or_else(|| panic!("no row {title}"))
}

/// The ID a place's row opens the editor for (`open:place:<id>`).
fn id_of(row: &SettingsRow) -> String {
    match &row.slots[0].control {
        Control::Button { act: Some(act), .. } => act.strip_prefix("open:place:").expect("opens a place").to_owned(),
        other => panic!("not a button: {other:?}"),
    }
}

async fn done(client: &cera_client::Client, setting: &str, value: Value) {
    let (_, outcome) = client.change(change(setting, None, value)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
}

#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_page_opens_folders_and_labels_a_list_of_each_with_colour_switches() {
    let fake = FakeProton::with(with_places()).await;
    let (core, account) = fake.sign_in().await;
    fake.settled_count().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;

    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    let opener = row(&rows, &format!("account:{TEST_USER_ID}:folders-and-labels"));
    assert_eq!(opener.title, "Folders and Labels");
    assert!(matches!(&opener.slots[0].control, Control::Button { act: Some(act), .. } if act == "open:rules:folders"), "{opener:?}");

    let mut list = mail.open(form("folders", None)).await.expect("open");
    let rows = remote::until(&mut list, |_| true).await;
    let titles: Vec<&str> = settings(&rows).iter().filter(|row| !row.head && !row.title.is_empty()).map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Use Folder Colors", "Inherit Color from Parent Folder", "Work", "\u{2003}Clients", "Later"], "the Mac's spelling, each folder under its parent");
    assert!(!titled(&rows, "Work").meaning.is_empty(), "its colour's name");
    assert!(matches!(titled(&rows, "Use Folder Colors").slots[0].control, Control::Switch { on: true, .. }));
    assert_eq!(titled(&rows, "Later").group, "Labels");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_is_edited_made_and_deleted_in_one_request_each_and_the_list_follows() {
    let fake = FakeProton::with(with_places()).await;
    let made = label("f-new", "Cera test: Receipts", ApiLabelType::Folder, "#179FD9", None);
    let renamed = label("f-work", "Cera test: Work", ApiLabelType::Folder, "#179FD9", None);
    for (verb, at, template) in [
        ("POST", "/api/core/v4/labels", answer(&made)),
        ("PUT", "/api/core/v4/labels/f-work", answer(&renamed)),
        ("DELETE", "/api/core/v4/labels/f-new", ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 }))),
    ] {
        Mock::given(method(verb)).and(path(at)).respond_with(template).mount(fake.server()).await;
    }
    let (core, account) = fake.sign_in().await;
    fake.settled_count().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;

    let mut list = mail.open(form("folders", None)).await.expect("open");
    let rows = remote::until(&mut list, |_| true).await;
    let work = id_of(titled(&rows, "Work"));

    // The editor of Work: named, coloured and put where it is now.
    let session = SESSION + 1;
    let editor = |what: &str, id: Option<&str>| View::Rules { session, what: what.to_owned(), account: TEST_USER_ID.to_owned(), id: id.map(str::to_owned) };
    let mut edit = mail.open(editor("place", Some(&work))).await.expect("open");
    let rows = remote::until(&mut edit, |_| true).await;
    assert_eq!(settings(&rows)[0].title, "Work", "the sheet's title is the place's name");
    let Control::Text { value, .. } = &row(&rows, "rules:name").slots[0].control else { panic!("a name") };
    assert_eq!(value, "Work");
    assert!(settings(&rows).iter().any(|row| row.key == "rules:parent"), "a folder has a location");
    // Save with a name another folder has: refused in words, nothing sent.
    done(&mail, &format!("rules/{session}/name"), Value::Text("Clients".into())).await;
    let (_, outcome) = mail.change(change(&format!("rules/{session}/save"), None, Value::Press)).await.expect("answered");
    assert_eq!(outcome, Outcome::Refused { words: "A folder of this name exists".to_owned() });
    assert!(fake.requests("PUT", "/core/v4/labels/f-work").await.is_empty());
    done(&mail, &format!("rules/{session}/name"), Value::Text("Cera test: Work".into())).await;
    done(&mail, &format!("rules/{session}/colour"), Value::Choice("#179FD9".into())).await;
    done(&mail, &format!("rules/{session}/save"), Value::Press).await;
    assert_eq!(fake.requests("PUT", "/core/v4/labels/f-work").await.len(), 1);
    drop(edit);

    // A folder made: the list, open beneath, shows it.
    let mut new = mail.open(View::Rules { session: session + 1, what: "new-folder".to_owned(), account: TEST_USER_ID.to_owned(), id: None }).await.expect("open");
    let rows = remote::until(&mut new, |_| true).await;
    assert_eq!(settings(&rows)[0].title, "Create Folder");
    assert!(settings(&rows).iter().all(|row| row.key != "rules:delete"), "nothing to delete in a new one");
    let at = format!("rules/{}/", session + 1);
    let (_, refused) = mail.change(change(&format!("{at}save"), None, Value::Press)).await.expect("answered");
    assert_eq!(refused, Outcome::Refused { words: "A name is needed".to_owned() });
    done(&mail, &format!("{at}name"), Value::Text("Cera test: Receipts".into())).await;
    done(&mail, &format!("{at}save"), Value::Press).await;
    assert_eq!(fake.requests("POST", "/core/v4/labels").await.len(), 1);
    drop(new);
    let rows = remote::until(&mut list, |rows| settings(rows).iter().any(|row| row.title == "Cera test: Receipts")).await;
    let receipts = id_of(titled(&rows, "Cera test: Receipts"));

    // And deleted, asking first in the core's words.
    let mut gone = mail.open(View::Rules { session: session + 2, what: "place".to_owned(), account: TEST_USER_ID.to_owned(), id: Some(receipts) }).await.expect("open");
    let rows = remote::until(&mut gone, |_| true).await;
    let Control::Button { title, asks: Some(asks), destructive, act, .. } = &row(&rows, "rules:delete").slots[0].control else { panic!("Delete asks") };
    assert_eq!((title.as_str(), *destructive, act.as_deref()), ("Delete Folder…", true, Some("save")));
    assert_eq!(asks.title, "Delete the folder “Cera test: Receipts”?");
    done(&mail, &format!("rules/{}/delete", session + 2), Value::Press).await;
    assert_eq!(fake.requests("DELETE", "/core/v4/labels/f-new").await.len(), 1);
    drop(gone);
    remote::until(&mut list, |rows| !settings(rows).iter().any(|row| row.title == "Cera test: Receipts")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_colour_switches_are_written_to_proton_once_each_and_inherit_waits_for_the_first() {
    let params = with_places();
    let mut off = params.mail_settings.clone().expect("mail settings");
    off.enable_folder_color = false;
    let fake = FakeProton::with(params).await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/enablefoldercolor"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "MailSettings": off })))
        .mount(fake.server())
        .await;
    let (core, account) = fake.sign_in().await;
    fake.settled_count().await;
    drop((account, core));
    let process = remote::process(&fake).await;
    let (mail, _) = remote::app(&process, App::Mail).await;
    let mut list = mail.open(form("folders", None)).await.expect("open");
    remote::until(&mut list, |_| true).await;
    done(&mail, &key("use-colours"), Value::Switch(false)).await;
    let rows = remote::until(&mut list, |rows| matches!(titled(rows, "Use Folder Colors").slots[0].control, Control::Switch { on: false, .. })).await;
    assert!(matches!(&row(&rows, "rules:inherit-colour").slots[0].control, Control::Note { words } if words == "Turn on Use Folder Colors first"));
    assert_eq!(fake.requests("PUT", "/mail/v4/settings/enablefoldercolor").await.len(), 1);
    // A value it has already: nothing asked.
    done(&mail, &key("use-colours"), Value::Switch(false)).await;
    assert_eq!(fake.requests("PUT", "/mail/v4/settings/enablefoldercolor").await.len(), 1);
}
