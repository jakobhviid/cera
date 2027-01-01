//! The computer's own stores through the core process (`cera_core::remote::system`; ROADMAP.md, MP): Settings' Sync
//! page on the Mac serving an account to other apps, and offering the Mac's address books only once the person asks to
//! see them, with the apps' library over a real socket and a fake Proton.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::contacts::SystemCard;
use cera_core::remote::Opening;
use cera_core::remote::system::System;
use cera_core::system_contacts::{Access, Books, SystemBook};
use cera_wire::hello::App;
use cera_wire::messages::{Outcome, Value};
use cera_wire::views::{Control, Rows, SettingsRow, View};
use mail_common::test_utils::message_body::TEST_USER_ID;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::common::FakeProton;
use crate::mac_settings::{change, settings};
use crate::remote;

/// An address book of the Mac's that holds nothing, asked for once.
struct FakeBooks {
    access: Mutex<Access>,
    asked: Mutex<usize>,
}

#[async_trait::async_trait]
impl Books for FakeBooks {
    async fn access(&self) -> Access {
        *self.access.lock().unwrap()
    }
    async fn ask(&self) -> Access {
        *self.asked.lock().unwrap() += 1;
        *self.access.lock().unwrap() = Access::Allowed;
        Access::Allowed
    }
    async fn books(&self) -> Result<Vec<SystemBook>, String> {
        Ok(vec![SystemBook { id: "_local".into(), name: "On My Mac".into(), place: String::new() }])
    }
    async fn cards(&self, _book: &str) -> Result<Vec<SystemCard>, String> {
        Ok(Vec::new())
    }
}

fn find<'a>(rows: &'a Rows, key: &str) -> Option<&'a SettingsRow> {
    settings(rows).iter().find(|row| row.key == key)
}

async fn done(client: &cera_client::Client, setting: &str, account: Option<&str>, value: Value) {
    let (_, outcome) = client.change(change(setting, account, value)).await.expect("answered");
    assert_eq!(outcome, Outcome::Done { changed: vec![] }, "{setting}");
}

/// What the server answers a request with no credentials: its status line.
async fn status_of(url: &str) -> String {
    let address = url.trim_start_matches("http://").trim_end_matches("/dav/").replace("localhost", "127.0.0.1");
    let mut stream = tokio::net::TcpStream::connect(&address).await.expect("the server listens");
    let port = address.rsplit(':').next().unwrap_or_default();
    stream.write_all(format!("PROPFIND /dav/ HTTP/1.1\r\nHost: localhost:{port}\r\nDepth: 0\r\nContent-Length: 0\r\n\r\n").as_bytes()).await.expect("sent");
    let mut answer = vec![0; 256];
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut answer)).await.expect("answered").expect("read");
    String::from_utf8_lossy(&answer[..read]).lines().next().unwrap_or_default().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sync_page_serves_an_account_to_other_apps_and_offers_the_macs_address_books_once_asked() {
    let fake = FakeProton::new().await;
    let (core, account) = fake.sign_in().await;
    drop((account, core));
    // A port of the test's own, kept as a first start keeps it, so tests at once never meet on Cera's.
    let free = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("its port").port();
    std::fs::write(fake.paths().data.join(cera_core::dav::local::PORT_FILE), free.to_string()).expect("kept");
    let books = Arc::new(FakeBooks { access: Mutex::new(Access::NotAsked), asked: Mutex::new(0) });
    let system = System::new(&fake.paths().data, fake.keyring().clone(), Some(books.clone() as Arc<dyn Books>), None);
    let process = cera_core::remote::Process::start(Opening { system: Some(system), ..remote::opening(&fake) }).await.expect("starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    let (mail, _) = remote::app(&process, App::Mail).await;
    let mut window = mail.open(View::Settings).await.expect("open");

    // With one account the Sync page shows: Serve to Other Apps off, and the Mac's books not asked for.
    let rows = remote::until(&mut window, |rows| find(rows, "set:serve-to-other-apps").is_some() && find(rows, "set:system-contacts").is_some()).await;
    let serve = find(&rows, "set:serve-to-other-apps").expect("the switch");
    assert!(matches!(serve.slots[0].control, Control::Switch { on: false, .. }));
    assert_eq!(find(&rows, "set:system-contacts").expect("the group").setting, "system-book:ask");
    assert_eq!(*books.asked.lock().unwrap(), 0, "reading the page never asks the person");

    // Turned on: the server listens on loopback, its URL and the username to copy, the password copied and never drawn.
    done(&mail, "serve-to-other-apps", Some(TEST_USER_ID), Value::Switch(true)).await;
    let key = format!("set:serve-server:{TEST_USER_ID}");
    let rows = remote::until(&mut window, |rows| {
        find(rows, &key).is_some_and(|row| matches!(&row.slots[0].control, Control::Button { act: Some(act), .. } if act == "copy-command"))
    })
    .await;
    let Control::Button { words: Some(url), .. } = &find(&rows, &key).expect("the server").slots[0].control else { panic!("a copy") };
    assert_eq!(url, &format!("http://localhost:{free}/dav/"));
    assert!(status_of(url).await.contains("401"), "no credentials, no answer");
    let password = find(&rows, &format!("set:serve-password:{TEST_USER_ID}")).expect("the password");
    assert!(matches!(&password.slots[0].control, Control::Button { act: Some(act), .. } if act == "copy-secret"));

    // Show Address Books… asks the person, once; then each book is offered with what it does said first.
    done(&mail, "system-book:ask", None, Value::Press).await;
    let rows = remote::until(&mut window, |rows| find(rows, "set:system-book:0").is_some()).await;
    assert_eq!(*books.asked.lock().unwrap(), 1);
    let book = find(&rows, "set:system-book:0").expect("the book");
    assert_eq!((book.title.as_str(), book.setting.as_str(), book.meaning.as_str()), ("On My Mac", "system-book:choose:_local", "Off"));

    // Chosen: it syncs at once; a book that shows nothing changes nothing in Proton, and says so.
    done(&mail, "system-book:choose:_local", Some(TEST_USER_ID), Value::Press).await;
    let rows = remote::until(&mut window, |rows| {
        find(rows, "set:system-book:0").is_some_and(|row| row.meaning == "The address book shows no contacts, so nothing was changed in Proton")
    })
    .await;
    assert_eq!(find(&rows, "set:system-book:0").expect("the book").setting, "system-book:stop:_local");

    // Turned off: nothing listens any more.
    done(&mail, "serve-to-other-apps", Some(TEST_USER_ID), Value::Switch(false)).await;
    remote::until(&mut window, |rows| find(rows, &key).is_none()).await;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", free)).await.is_err(), "the port is let go");
    process.quit();
}

/// The Mac's calendars on the Sync page (ROADMAP.md, MP2): Show Events in the System Calendar asks the Mac for its
/// calendars only when the person turns it on, then copies every calendar into one of Cera's own under On My Mac and
/// takes it away when turned off; Calendars from the System asks only by Show Calendars…, then offers each calendar of
/// the Mac's (never Cera's own copies) with what choosing it does said first.
#[tokio::test(flavor = "multi_thread")]
async fn the_sync_page_shows_events_in_the_macs_calendar_and_offers_its_calendars_once_asked() {
    use cera_core::calendar::event_store::{EventStore, Listed};
    use cera_core::calendar::records::Fields;
    use cera_wire::views::Control as C;

    let fake = crate::calendar::calendar().await;
    let (core, account, _) = crate::system_calendar::with_an_event(&fake).await;
    let user = account.user_id.clone();
    drop((account, core));
    let store = Arc::new(crate::mac_calendars::FakeStore::default());
    *store.access.lock().unwrap() = Access::NotAsked;
    let single = Fields { title: "Dentist".into(), start: 1_800_000_000, end: 1_800_003_600, zone: Some("Europe/Berlin".into()), ..Fields::default() };
    let listed = Listed { item: "ek-1".into(), uid: "dentist".into(), occurrence: single.start, detached: false, repeats: false, fields: single };
    store.with_calendar("home", "Home", vec![listed], Vec::new());
    let system = System::new(&fake.paths().data, fake.keyring().clone(), None, Some(store.clone() as Arc<dyn EventStore>));
    let process = cera_core::remote::Process::start(Opening { system: Some(system), ..remote::opening(&fake) }).await.expect("starts");
    let (mail, _) = remote::app(&process, App::Mail).await;
    let mut window = mail.open(View::Settings).await.expect("open");

    let row_key = format!("set:system-calendar:{user}");
    let rows = remote::until(&mut window, |rows| find(rows, &row_key).is_some() && find(rows, "set:system-calendars").is_some()).await;
    let shown = find(&rows, &row_key).expect("the account's row");
    assert_eq!((shown.setting.as_str(), shown.meaning.as_str()), ("system-calendar:on", "Off"));
    assert!(matches!(&shown.slots[0].control, C::Button { asks: Some(question), .. } if question.words == cera_core::system_calendars::COPIES_OUT));
    assert_eq!(find(&rows, "set:system-calendars").expect("the group").setting, "system-calendars:ask");
    assert_eq!(store.access().await, Access::NotAsked, "reading the page never asks the person");

    // Turned on: asked, then every calendar of the account copied into one calendar of Cera's own.
    done(&mail, "system-calendar:on", Some(&user), Value::Press).await;
    let rows = remote::until(&mut window, |rows| find(rows, &row_key).is_some_and(|row| row.setting == "system-calendar:off")).await;
    assert!(find(&rows, &format!("set:system-calendar:{user}:0")).is_some_and(|row| row.slots[0].control == C::Switch { on: true, words: None }));
    let own = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some((id, _)) = store.calendars_now().into_iter().find(|(id, _)| id != "home")
                && !store.records_in(&id).is_empty()
            {
                return id;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("copied in time");
    assert_eq!(store.records_in(&own)[0].fields.title, "Lab review");

    // Show Calendars…: the Mac's calendar is offered, Cera's own copy not, each Proton calendar with its question.
    done(&mail, "system-calendars:ask", None, Value::Press).await;
    let rows = remote::until(&mut window, |rows| find(rows, "set:system-calendars:0").is_some()).await;
    assert!(find(&rows, "set:system-calendars:1").is_none(), "Cera's own copy is never offered");
    let home = find(&rows, "set:system-calendars:0").expect("the Mac's calendar");
    assert_eq!((home.title.as_str(), home.meaning.as_str()), ("Home", "On My Mac · Off"));
    let C::Menu { items, .. } = &home.slots[0].control else { panic!("a menu: {:?}", home.slots) };
    assert_eq!(items[0].setting, format!("system-calendars:choose:{user}|home|{}", crate::calendar::CALENDAR));
    assert_eq!(items[0].asks.as_ref().map(|question| question.title.as_str()), Some("Sync “Home” into Proton?"));

    // Turned off: Cera's calendar leaves the Mac, the person's stays.
    done(&mail, "system-calendar:off", Some(&user), Value::Press).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while store.calendars_now().contains_key(&own) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("taken away in time");
    assert!(store.calendars_now().contains_key("home"));
    process.quit();
}
