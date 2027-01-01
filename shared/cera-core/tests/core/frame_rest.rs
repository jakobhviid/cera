//! The rest of the Mac's frame (`cera_core::hotkey`, `remote::go_to_anywhere`, `remote::open_again`,
//! `outside::share`; DESIGN.md, "Go To from anywhere", "Where the windows were is kept"): Go To's key, set in Settings
//! and off until then, pressed from anywhere; the apps that were open opened again at a plain start; what another app
//! shares becoming a message to write. Each asks Proton nothing (`requests.rs`).

use std::time::Duration;

use cera_client::Event;
use cera_core::preferences::Preferences;
use cera_core::remote::Asked;
use cera_core::remote::go_to_anywhere::Pressed;
use cera_wire::composer::{ComposerAnswer, ComposerOpening, ComposerRequest};
use cera_wire::hello::App;
use cera_wire::messages::{GoTo, GoToAnswer, Outcome, Route, Value};
use cera_wire::views::{Control, View};

use crate::mac_settings::{change, row};
use crate::remote;

const WAIT: Duration = Duration::from_secs(10);

async fn refused(client: &cera_client::Client, setting: &str, value: Value) -> String {
    match client.change(change(setting, None, value)).await.expect("answered").1 {
        Outcome::Refused { words } => words,
        other => panic!("not refused: {other:?}"),
    }
}

async fn next_asked(process: &mut cera_core::remote::Process) -> Asked {
    tokio::time::timeout(WAIT, process.asked()).await.expect("asked")
}

fn key_row(rows: &cera_wire::views::Rows) -> (String, String) {
    match &row(rows, "set:go-to-key").slots[0].control {
        Control::Hotkey { key, words } => (key.clone(), words.clone()),
        other => panic!("not a key: {other:?}"),
    }
}

/// Go To from Anywhere is a row of the Mac's Settings, off until the person records a key, and a key Cera's apps use or
/// the system keeps is refused in words: Cera has no key of its own for it.
#[tokio::test(flavor = "multi_thread")]
async fn go_to_from_anywhere_has_no_key_until_one_is_recorded_and_never_a_key_of_ceras_own() {
    let (fake, _) = remote::kept_inbox(&["m-0"]).await;
    let mut process = remote::process(&fake).await;
    let (mail, _events) = remote::app(&process, App::Mail).await;
    let mut window = mail.open(View::Settings).await.expect("open");
    let rows = remote::until(&mut window, |_| true).await;
    assert_eq!(row(&rows, "set:go-to-key").title, "Go To from Anywhere");
    assert_eq!(row(&rows, "set:go-to-key").page, "general");
    assert_eq!(key_row(&rows), (String::new(), "Not Set".to_owned()), "off by default");

    assert!(refused(&mail, "go-to-key", Value::Text("⌘K".into())).await.contains("Cera's apps use that key"));
    assert!(refused(&mail, "go-to-key", Value::Text("⌘R".into())).await.contains("for Reply"));
    assert!(refused(&mail, "go-to-key", Value::Text("J".into())).await.contains("needs ⌘, ⌃ or ⌥"));
    assert!(refused(&mail, "go-to-key", Value::Text("⌘Space".into())).await.contains("macOS keeps that key"));
    assert_eq!(refused(&mail, "go-to-key", Value::Switch(true)).await, "That setting is a key.");
    let file = fake.paths().data.join(cera_core::preferences::FILE);
    assert_eq!(Preferences::load(&file).go_to_key, "", "nothing refused is kept");
    assert!(tokio::time::timeout(Duration::from_millis(300), process.asked()).await.is_err(), "and nothing follows");

    // Recorded in any order, kept as the Mac writes it, and the process asked to register it.
    let (_, outcome) = mail.change(change("go-to-key", None, Value::Text("⌥⌃j".into()))).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] });
    assert_eq!(Preferences::load(&file).go_to_key, "⌃⌥J");
    assert_eq!(next_asked(&mut process).await, Asked::GoToKey);
    let rows = remote::until(&mut window, |rows| key_row(rows).0 == "⌃⌥J").await;
    assert_eq!(key_row(&rows).1, "⌃⌥J");

    // An empty key takes it away: off again.
    mail.change(change("go-to-key", None, Value::Text(String::new()))).await.expect("answered");
    assert_eq!(Preferences::load(&file).go_to_key, "");
    assert_eq!(next_asked(&mut process).await, Asked::GoToKey);
    process.quit();
}

/// The key pressed: the app in front shows its own Go To (the same ⌘K opens); with none of Cera's in front Go To is a
/// window of its own in an app running, else in the first app open at quit (Mail if none), started for it. Go To's list there is the
/// one list with nothing in view, read from the store alone.
#[tokio::test(flavor = "multi_thread")]
async fn the_key_pressed_opens_the_one_go_to_over_the_app_in_front_or_alone() {
    let (fake, _) = remote::kept_inbox(&["m-0"]).await;
    remote::recounts_the_inbox(&fake).await;
    let process = remote::process(&fake).await;

    // Nothing of Cera's running: Mail is started for Go To alone, and the route waits for its hello.
    assert_eq!(process.go_to_pressed(None), Pressed::Start(App::Mail));
    let (mail, mut mail_heard) = remote::app(&process, App::Mail).await;
    let route = remote::next_event(&mut mail_heard, |event| match event {
        Event::Routed(route @ Route::GoTo { .. }) => Some(route),
        _ => None,
    })
    .await;
    assert_eq!(route, Route::GoTo { outside: true });

    let (_calendar, mut calendar_heard) = remote::app(&process, App::Calendar).await;
    assert_eq!(process.go_to_pressed(Some(App::Calendar)), Pressed::Shown(App::Calendar));
    let route = remote::next_event(&mut calendar_heard, |event| match event {
        Event::Routed(route) => Some(route),
        _ => None,
    })
    .await;
    assert_eq!(route, Route::GoTo { outside: false }, "the app in front: its window's own Go To");
    assert_eq!(process.go_to_pressed(None), Pressed::Shown(App::Mail), "none in front: a window of its own, in the app running first");
    assert_eq!(process.go_to_pressed(Some(App::Contacts)), Pressed::Shown(App::Mail), "Contacts is not running: it is not in front");

    // The list in that window: the one list, with nothing in view, no window's own commands and no keys.
    let answer = tokio::time::timeout(WAIT, mail.go_to(GoTo::Open { here: "outside".into(), text: String::new() })).await.expect("in time").expect("answered");
    let (titles, text, depth) = remote::listed(&answer);
    assert_eq!((text, depth), ("", 0));
    for wanted in ["Go to Inbox", "New Message", "Go to Calendar", "Go to Contacts"] {
        assert!(titles.contains(&wanted), "{wanted}: {titles:?}");
    }
    for never in ["Reply", "Archive", "Mark as Read", "Search Messages"] {
        assert!(!titles.contains(&never), "{never} is a window's own: {titles:?}");
    }
    let GoToAnswer::Listed { rows, .. } = &answer else { unreachable!() };
    assert!(rows.iter().all(|row| row.key.is_none() && !row.held), "no window's key works here, and nothing is dimmed");
    process.quit();
}

/// A plain start of one app opens the others that were open when Cera quit, not the one started and never twice; a login
/// start opens none and keeps the list for the next plain start (D-0061).
#[tokio::test(flavor = "multi_thread")]
async fn a_plain_start_opens_the_apps_that_were_open_at_quit_again() {
    let (fake, _) = remote::kept_inbox(&["m-0"]).await;
    let first = remote::process(&fake).await;
    let (mail, _) = remote::app(&first, App::Mail).await;
    let (calendar, _) = remote::app(&first, App::Calendar).await;
    // Quit Cera: the apps going are not the person closing them.
    first.service().quit_apps(Duration::from_millis(500)).await;
    drop((mail, calendar));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let file = fake.paths().data.join(cera_core::windows::FILE);
    let kept = cera_core::windows::Windows::load(&file);
    assert_eq!(kept.open(), [cera_core::windows::Kind::Mail, cera_core::windows::Kind::Calendar], "what was open is what is kept");
    first.quit();

    let mut second = remote::process(&fake).await;
    let (_contacts, _) = remote::app(&second, App::Contacts).await;
    assert_eq!(next_asked(&mut second).await, Asked::OpenApps(vec![App::Mail, App::Calendar]), "the others, in Cera's order; Contacts is not opened twice");
    assert!(tokio::time::timeout(Duration::from_millis(300), second.asked()).await.is_err(), "once");
    second.quit();

    // A login start opens none and leaves what was kept as it was (D-0061), so the person's first plain start after it, an
    // app opened with the core already running, opens what was open at the last quit.
    let mut third = remote::process(&fake).await;
    let before = cera_core::windows::Windows::load(&file).open().to_vec();
    third.started_at_login();
    assert_eq!(cera_core::windows::Windows::load(&file).open(), before.as_slice(), "a login start keeps the list");
    let (_mail, _) = remote::app(&third, App::Mail).await;
    let others: Vec<App> = before
        .iter()
        .filter_map(|kind| match kind {
            cera_core::windows::Kind::Mail | cera_core::windows::Kind::Viewer => None,
            cera_core::windows::Kind::Calendar => Some(App::Calendar),
            cera_core::windows::Kind::Contacts => Some(App::Contacts),
        })
        .collect();
    assert!(!others.is_empty(), "something besides Mail was kept: {before:?}");
    assert_eq!(next_asked(&mut third).await, Asked::OpenApps(others), "what was open at the last quit, after a login start too");
    third.quit();
}

/// What another app shares becomes a message to write: read in the core, nothing sent, no recipient, the subject and the
/// text made there, and nothing asked of Proton for it (`requests.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn a_share_opens_a_composer_with_the_words_the_core_makes_of_it() {
    let (fake, _) = remote::kept_inbox(&["m-0"]).await;
    fake.proton.core_test_context().mock_get_keys_all(crate::mail::OUTSIDE, crate::mail::no_keys()).await;
    let process = remote::process(&fake).await;
    let (mail, _events) = remote::app(&process, App::Mail).await;
    let ask = async |title: &str, text: &str, link: &str| {
        let request = ComposerRequest::Open { how: ComposerOpening::Share { title: title.into(), text: text.into(), link: link.into() } };
        tokio::time::timeout(WAIT, mail.composer(request, Vec::new())).await.expect("in time").expect("answered")
    };
    let (answer, _heard) = ask("A page", "Read this", "https://example.org/a").await;
    let ComposerAnswer::Opened { state, lines, .. } = answer else { panic!("not opened: {answer:?}") };
    assert_eq!(state.subject, "A page");
    assert!(state.fields.iter().all(|row| row.tokens.is_empty()), "a share chooses no recipient: {state:?}");
    let body: String = lines.iter().flat_map(|line| line.runs.iter().map(|run| run.text.as_str())).collect::<Vec<_>>().join("\n");
    assert!(body.contains("Read this") && body.contains("https://example.org/a"), "{body}");
    for empty in [("", "", ""), ("  ", "\n", "javascript:alert(1)")] {
        let (refused, heard) = ask(empty.0, empty.1, empty.2).await;
        assert!(matches!(&refused, ComposerAnswer::Refused { words } if !words.is_empty()), "{empty:?}: {refused:?}");
        assert!(heard.is_none(), "nothing opened for {empty:?}");
    }
    process.quit();
}
