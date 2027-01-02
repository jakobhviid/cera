//! The Mac's frame (`cera_core::remote::frame` and `remote::kept`): what each app's Frame view says, and where a window
//! is put back after a run. The requests these make are none (`guard.rs`): they read what the stores hold.

use std::time::Duration;

use cera_wire::calendar::CalendarView;
use cera_wire::hello::App;
use cera_wire::kept::KeptRequest;
use cera_wire::messages::Route;
use cera_wire::views::{FrameRow, Rows, View};
use mail_common::test_utils::message_body::TEST_USER_ID;

use crate::remote;

const WAIT: Duration = Duration::from_secs(10);

fn frame(rows: &Rows) -> &[FrameRow] {
    match rows {
        Rows::Frame(rows) => rows,
        other => panic!("not the frame: {other:?}"),
    }
}

fn row<'a>(rows: &'a [FrameRow], key: &str) -> &'a FrameRow {
    rows.iter().find(|row| row.key == key).unwrap_or_else(|| panic!("no {key} row in {rows:?}"))
}

/// Each app's frame is its own: the date only in Calendar's, the count only where the app counts (Mail's unread
/// messages; Calendar's invitations and Contacts' none, here), and "Updating…" off while nothing is asked.
///
/// The count is the menu bar's reading, which the core makes after the frame can first be read: the frame is read
/// until Mail's shows the one unread message (the core's own signal that the reading is in), never once after a wait,
/// where the first read came before the reading or after it as the machine's load had it (the badge said "no count"
/// in one and "1" in the other). The other apps have no count to wait for, and a frame is read once the core says
/// its work is done.
#[tokio::test(flavor = "multi_thread")]
async fn each_apps_frame_says_what_is_its_own() {
    let (fake, _) = remote::kept_inbox(&["First"]).await;
    let process = remote::process(&fake).await;
    fake.settled_count().await;
    let today = jiff::Zoned::now().date();
    for app in [App::Mail, App::Calendar, App::Contacts] {
        let (client, _events) = remote::app(&process, app).await;
        let mut view = client.open(View::Frame).await.expect("open");
        let counted = app == App::Mail;
        let rows = remote::until(&mut view, |rows| row_on(frame(rows), "badge") == counted).await;
        let rows = frame(&rows);
        assert_eq!(rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["updating", "badge", "date"], "{app:?}");
        assert!(!row(rows, "updating").on, "{app:?} asks nothing yet");
        if counted {
            assert_eq!((row(rows, "badge").text.as_str(), row(rows, "badge").words.as_str()), ("1", "1 unread message"));
        } else {
            assert!(!row(rows, "badge").on, "{app:?}: nothing to count");
        }
        assert_eq!(row(rows, "date").on, app == App::Calendar, "{app:?}");
        if app == App::Calendar {
            assert_eq!(row(rows, "date").text, today.day().to_string());
            assert!(!row(rows, "date").words.is_empty(), "the weekday");
        }
    }
    process.quit();
}

/// Whether the frame's row `key` is on.
fn row_on(rows: &[FrameRow], key: &str) -> bool {
    rows.iter().any(|row| row.key == key && row.on)
}

/// The file the core keeps where the windows were, in its data folder.
fn kept_file(fake: &crate::common::FakeProton) -> std::path::PathBuf {
    fake.paths().data.join(cera_core::windows::FILE)
}

/// Where a window was is put back at the next run: Mail's list and conversation, the Calendar's view and day, and what
/// cannot be found again is left out rather than pointing elsewhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_window_is_put_back_where_it_was_and_what_is_gone_is_left_out() {
    let (fake, _) = remote::kept_inbox(&["First", "Second"]).await;
    remote::recounts_the_inbox(&fake).await;
    let today = jiff::Zoned::now().date();
    let earlier = today.saturating_sub(jiff::Span::new().days(3));
    let process = remote::process(&fake).await;
    let (mail, _events) = remote::app(&process, App::Mail).await;
    assert!(mail.restore().await.expect("answered").is_empty(), "nothing is kept at a first run");
    let mut inbox = mail.open(View::Mailbox { place: "all:inbox".into() }).await.expect("open");
    let rows = remote::until(&mut inbox, |rows| remote::messages(rows).len() == 2).await;
    let key = remote::messages(&rows)[0].key.clone();
    mail.keep(KeptRequest::Mail { list: Some("all:inbox".into()), shown: Some(key.clone()) }).await.expect("said");
    let (calendar, _events) = remote::app(&process, App::Calendar).await;
    calendar.keep(KeptRequest::Calendar { view: CalendarView::Month, date: earlier.to_string() }).await.expect("said");
    // Said in the core's own time: the file GNOME keeps is there once both are kept.
    let started = std::time::Instant::now();
    while std::fs::read_to_string(kept_file(&fake)).map_or(true, |text| !text.contains("month") || !text.contains("all/inbox")) {
        assert!(started.elapsed() < WAIT, "the places were not kept");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let routes = mail.restore().await.expect("answered");
    assert_eq!(routes, vec![Route::ShowPlace { key: "all:inbox".into() }, Route::ShowRow { key: key.clone() }]);
    let (calendar, _events) = remote::app(&process, App::Calendar).await;
    let routes = calendar.restore().await.expect("answered");
    assert_eq!(routes, vec![Route::ShowDay { view: CalendarView::Month, date: earlier.to_string() }], "left a moment ago, so the day it was on");
    let (contacts, _events) = remote::app(&process, App::Contacts).await;
    assert!(contacts.restore().await.expect("answered").is_empty(), "Contacts was never kept");

    // A message that is gone, then a folder that is gone (and an account no longer open): the window opens on its first
    // place, never another account's. Said in order, and answered after both.
    let row = key.rsplit_once('/').map(|(rest, _)| rest).expect("a row's key");
    mail.keep(KeptRequest::Mail { list: Some("all:inbox".into()), shown: Some(format!("{row}/m99999")) }).await.expect("said");
    assert_eq!(mail.restore().await.expect("answered"), vec![Route::ShowPlace { key: "all:inbox".into() }], "the list, not the message that is gone");
    mail.keep(KeptRequest::Mail { list: Some(format!("place:{TEST_USER_ID}:99999")), shown: Some(key) }).await.expect("said");
    assert!(mail.restore().await.expect("answered").is_empty(), "a folder that is gone restores nothing, not the message either");
    process.quit();
}
