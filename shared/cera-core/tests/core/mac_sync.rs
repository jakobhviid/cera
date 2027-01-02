//! The Sync page's Copy Contacts To on the Mac (`cera_core::remote`'s sync, `cera_core::rules::copy`, `View::Rules`;
//! docs/design/mac.md, 3.6): the preview as a form and its one answer, turning it off with the copies removed or kept,
//! what was added outside Cera moved or deleted, and a backup restored or removed, over the apps' library on a real
//! socket with two fake Protons (Private, the main account, and Work). The acts are the bond's own calls
//! (`tests/core/bond.rs`); what they ask Proton is held in `guard.rs`.

use std::sync::Arc;
use std::time::Duration;

use cera_client::Client;
use cera_core::contacts::bond::{self, Options, OwnContacts};
use cera_core::core::Account;
use cera_core::preferences::Preferences;
use cera_core::remote::{SOCKET, Served, Service, Serving};
use cera_wire::hello::App;
use cera_wire::messages::{Outcome, Value};
use cera_wire::views::{Control, Rows, SettingsRow, View};

use crate::bond::{PRIVATE, Two, WORK};
use crate::mac_settings::{change, settings};
use crate::remote;

const SESSION: u64 = 5;

/// Both accounts served by a core process's service with Save Contacts In at Private, the backups in Private's data
/// folder, and an app connected.
struct Served2 {
    private: Arc<cera_core::core::OpenAccount>,
    work: Arc<cera_core::core::OpenAccount>,
    mail: Client,
    _service: Service,
    _events: tokio::sync::mpsc::UnboundedReceiver<cera_client::Event>,
    _kept: (crate::common::FakeProton, crate::common::FakeProton, crate::bond::Book, crate::bond::Book, cera_core::core::Core, cera_core::core::Core),
}

async fn started(private_contacts: usize, work_contacts: usize) -> Served2 {
    let two = crate::bond::two(false).await;
    crate::bond::make(&two.main, "Friend", private_contacts).await;
    if work_contacts > 0 {
        crate::bond::make(&two.follower, "Colleague", work_contacts).await;
    }
    let Two { private: private_fake, work: work_fake, private_book, work_book, _private_core, work_core, main, follower } = two;
    let data = private_fake.paths().data;
    std::fs::create_dir_all(&data).expect("the data folder");
    Preferences { save_contacts_in: Some(PRIVATE.to_owned()), ..Preferences::default() }.save(&data.join(cera_core::preferences::FILE)).expect("kept");
    let mut serving = Serving::new(cera_core::remote::Identity::this(None), remote::clock());
    serving.data = Some(data);
    let service = Service::start(&private_fake.folder().join("sync").join(SOCKET), true, serving, &tokio::runtime::Handle::current()).expect("serves");
    let (private, work) = (Arc::new(main), Arc::new(follower));
    let served = |user: &str, label: &str, open: &Arc<cera_core::core::OpenAccount>| Served {
        account: Account { user_id: user.to_owned(), name: label.to_lowercase(), display_name: None, address: Some(format!("{}@example.com", label.to_lowercase())) },
        label: label.to_owned(),
        tint: None,
        open: Some(Arc::clone(open)),
    };
    service.serve(vec![served(PRIVATE, "Private", &private), served(WORK, "Work", &work)]);
    let (mail, _events) = Client::connect(service.path(), App::Mail, None).await.expect("connects");
    Served2 { private, work, mail, _service: service, _events, _kept: (private_fake, work_fake, private_book, work_book, _private_core, work_core) }
}

async fn until(view: &mut cera_client::Subscription, test: impl Fn(&Rows) -> bool) -> Rows {
    remote::until(view, test).await
}

fn copy_row(rows: &Rows) -> &SettingsRow {
    settings(rows).iter().find(|row| row.key == "set:copy-contacts-to").expect("Copy Contacts To's row for Work")
}

fn button_of(row: &SettingsRow) -> &str {
    match &row.slots[0].control {
        Control::Button { title, .. } => title,
        _ => "",
    }
}

fn form(what: &str, account: &str) -> View {
    View::Rules { session: SESSION, what: what.to_owned(), account: account.to_owned(), id: None }
}

async fn answered(client: &Client, setting: &str, value: Value) -> Outcome {
    client.change(change(setting, None, value)).await.expect("answered").1
}

fn said(rows: &Rows) -> Option<String> {
    settings(rows).iter().find(|row| row.key == "set:bond-said").map(|row| row.meaning.clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_copy_contacts_to_on_is_a_preview_and_one_answer_and_off_asks_for_the_copies() {
    let held = started(3, 2).await;
    let mail = &held.mail;
    let mut page = mail.open(View::Settings).await.expect("open");
    let rows = until(&mut page, |rows| settings(rows).iter().any(|row| row.key == "set:copy-contacts-to")).await;
    let copy = copy_row(&rows);
    assert_eq!((copy.title.as_str(), copy.meaning.as_str(), button_of(copy)), ("Work", "Off", "Turn On…"));
    assert_eq!(copy.slots[0].account.as_deref(), Some(WORK));
    assert!(settings(&rows).iter().all(|row| row.key != "set:contacts-added-outside"), "the options wait for a copy");
    // The accounts drawn as boxes, as GNOME's Preferences draw them: no arrow while no copy is on.
    let drawing = settings(&rows).iter().find(|row| row.key == "set:bond-drawing").expect("the drawing of the accounts");
    let Control::Drawing { main, followers, arrow, arrow_shown } = &drawing.slots[0].control else { panic!("a drawing") };
    assert_eq!((main.name.as_str(), main.detail.as_str()), ("Private", "main · 3 contacts"));
    assert_eq!((followers.len(), followers[0].name.as_str(), followers[0].tag.as_deref()), (1, "Work", None));
    assert_eq!((arrow.as_str(), *arrow_shown), ("nothing moves between them", false));

    // The page and the preview are the stores' alone: neither Proton is asked anything to draw them.
    let asked = (held._kept.0.settled_exactly().await, held._kept.1.settled_exactly().await);
    // The preview, drawn from the stores: what is copied, the backup, the pace and what becomes of Work's own contacts.
    let mut preview = mail.open(form("copy", WORK)).await.expect("open");
    let rows = until(&mut preview, |_| true).await;
    assert_eq!(settings(&rows)[0].title, "Copy Private’s Contacts to Work?");
    assert_eq!(settings(&rows)[0].meaning, "Cancel", "leaving it is Cancel");
    let lines: Vec<&str> = settings(&rows).iter().filter(|row| row.slots.is_empty() && !row.head).map(|row| row.meaning.as_str()).collect();
    assert_eq!(lines[0], "Private → Work. Cera's copies follow Private");
    assert_eq!(lines[1], "Private's 3 contacts are copied to Work");
    assert!(lines[2].starts_with("Private and Work are backed up first"), "{lines:?}");
    let own = settings(&rows).iter().find(|row| row.key == "rules:own").expect("Work has contacts of its own");
    assert_eq!(own.title, "Work has 2 contacts of its own");
    assert_eq!(settings(&rows).last().map(|row| row.key.as_str()), Some("rules:save"));

    assert_eq!((held._kept.0.settled_exactly().await, held._kept.1.settled_exactly().await), asked, "the preview asked Proton nothing");

    // Nothing is written before the answer; the answer returns at once and the page says what goes on.
    assert!(matches!(bond::standing(&held.work).await.expect("standing"), bond::Standing::NotFollowing));
    assert_eq!(answered(mail, &format!("rules/{SESSION}/save"), Value::Press).await, Outcome::Done { changed: vec![] });
    drop(preview);
    let rows = until(&mut page, |rows| settings(rows).iter().any(|row| row.key == "set:copy-contacts-to" && button_of(row) == "Turn Off…")).await;
    assert_eq!(copy_row(&rows).slots[0].account.as_deref(), Some(WORK));
    assert!(said(&rows).is_some_and(|words| words == "Copying Private’s contacts to Work, a few at a time"), "{:?}", said(&rows));
    let drawing = settings(&rows).iter().find(|row| row.key == "set:bond-drawing").expect("the drawing of the accounts");
    let Control::Drawing { followers, arrow, arrow_shown, .. } = &drawing.slots[0].control else { panic!("a drawing") };
    assert_eq!((followers[0].tag.as_deref(), arrow.as_str(), *arrow_shown), (Some("copies"), "each change, one way", true));
    assert!(matches!(bond::standing(&held.work).await.expect("standing"), bond::Standing::Follows { own: OwnContacts::BringIntoMain, .. }));
    assert!(settings(&rows).iter().any(|row| row.key == "set:contacts-added-outside" && matches!(row.slots[0].control, Control::Choice { .. })), "the options show while a copy is on");
    let backups: Vec<&SettingsRow> = settings(&rows).iter().filter(|row| row.key.starts_with("set:bond-backup:")).collect();
    assert_eq!(backups.len(), 1, "Private's backup is in the data folder the page reads");
    assert!(backups[0].title.starts_with("Private: 3 contacts"), "{}", backups[0].title);
    assert_eq!(button_of(backups[0]), "Restore…", "Private is the main account: its backup can be put back while a copy is on");

    // Turning it off asks which: its question is a form with the two answers.
    let mut off = mail.open(form("copy-off", WORK)).await.expect("open");
    let rows = until(&mut off, |_| true).await;
    assert_eq!(settings(&rows)[0].title, "Turn Off Copy Contacts To for Work?");
    let answers: Vec<&str> = settings(&rows).iter().filter_map(|row| row.slots.first().and_then(|slot| match &slot.control { Control::Button { title, .. } => Some(title.as_str()), _ => None })).collect();
    assert_eq!(answers, ["Keep Them as Ordinary Cards", "Remove the Copies"]);
    assert_eq!(answered(mail, &format!("rules/{SESSION}/nonsense"), Value::Press).await, Outcome::Refused { words: "That is not a control of this form.".to_owned() });
    assert_eq!(answered(mail, &format!("rules/{SESSION}/remove"), Value::Press).await, Outcome::Done { changed: vec![] });
    drop(off);
    let rows = until(&mut page, |rows| settings(rows).iter().any(|row| row.key == "set:copy-contacts-to" && button_of(row) == "Turn On…")).await;
    assert_eq!(said(&rows).as_deref(), Some("Removed 0 of Cera’s copies from Work"), "no copy had been made: the runner is the process's");
    assert!(matches!(bond::standing(&held.work).await.expect("standing"), bond::Standing::NotFollowing));

    // Asked for a form the account cannot have: said in words, never a broken sheet.
    let mut none = mail.open(form("copy-off", WORK)).await.expect("open");
    let rows = until(&mut none, |_| true).await;
    assert_eq!(settings(&rows)[0].meaning, "Copy Contacts To is not on for Work.");
    drop(held);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_added_outside_is_moved_or_deleted_and_a_backup_is_restored_or_removed() {
    let held = started(3, 0).await;
    let mail = &held.mail;
    let options = Options { only: None, ..crate::bond::options() };
    let backups = vec![
        bond::back_up(&held.private, "Private", Duration::ZERO).await.expect("Private backed up").file,
        bond::back_up(&held.work, "Work", Duration::ZERO).await.expect("Work backed up").file,
    ];
    bond::join(&held.private, "Private", &held.work, "Work", OwnContacts::default(), &backups, &options).await.expect("joined");
    loop {
        let ran = bond::run(&held.private, &held.work, &options).await.expect("ran");
        if ran.next.is_none() {
            break;
        }
    }
    crate::bond::make(&held.work, "Outsider", 2).await;

    let mut page = mail.open(View::Settings).await.expect("open");
    let rows = until(&mut page, |rows| settings(rows).iter().any(|row| row.key == format!("set:bond-added:{WORK}"))).await;
    let added = settings(&rows).iter().find(|row| row.key == format!("set:bond-added:{WORK}")).expect("what was added");
    assert_eq!(added.title, "2 contacts added in Work outside Cera");
    assert_eq!(added.meaning, "“Outsider 0”, “Outsider 1”");
    assert_eq!(button_of(added), "Move to Private");
    let delete = settings(&rows).iter().find(|row| row.key == format!("set:bond-delete:{WORK}")).expect("Delete");
    let Control::Button { asks: Some(asks), destructive, .. } = &delete.slots[0].control else { panic!("Delete asks first") };
    assert_eq!((asks.title.as_str(), asks.words.as_str(), *destructive), ("Delete 2 Contacts from Work?", "A backup of them is kept first, with Backups below.", true));

    // Moved: the same setting the page gave, nothing else asked of the window.
    assert_eq!(answered(mail, &added.setting, Value::Press).await, Outcome::Done { changed: vec![] });
    let rows = until(&mut page, |rows| said(rows).is_some()).await;
    assert_eq!(said(&rows).as_deref(), Some("Moved into Private: 2 written"));
    assert!(held.private.contacts().await.expect("contacts").iter().any(|contact| contact.name == "Outsider 1"), "in the main account now");

    // A refused act: an account not open, a name not a backup.
    assert!(matches!(answered(mail, "bond-restore:not-a-file.vcf", Value::Press).await, Outcome::Refused { words } if words == "That backup is gone."));
    assert!(matches!(answered(mail, &format!("bond-move:{WORK}:"), Value::Press).await, Outcome::Refused { .. }));

    // The bond is turned off so Restore is offered, and a backup removed.
    bond::leave(&held.work, bond::Leave::KeepCopies, &options).await.expect("left");
    let rows = until(&mut page, |rows| settings(rows).iter().any(|row| row.key.starts_with("set:bond-backup:") && matches!(row.slots[0].control, Control::Button { .. }))).await;
    let backup = settings(&rows).iter().find(|row| row.key.starts_with("set:bond-backup:")).expect("a backup");
    let Control::Button { title, asks: Some(asks), .. } = &backup.slots[0].control else { panic!("Restore asks") };
    assert_eq!(title, "Restore…");
    assert_eq!(asks.title, "Restore Private from This Backup?");
    let remove = settings(&rows).iter().find(|row| row.key.starts_with("set:bond-remove:")).expect("Remove");
    assert_eq!(answered(mail, &backup.setting, Value::Press).await, Outcome::Done { changed: vec![] });
    let rows = until(&mut page, |rows| said(rows).is_some_and(|words| words.contains("put back") || words.contains("as they were"))).await;
    assert!(said(&rows).is_some());
    assert_eq!(answered(mail, &remove.setting, Value::Press).await, Outcome::Done { changed: vec![] });
    until(&mut page, |rows| settings(rows).iter().all(|row| !row.key.starts_with("set:bond-backup:"))).await;
    drop(held);
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_contacts_to_follows_the_main_contacts_account_at_once() {
    let held = started(3, 2).await;
    // No main account chosen yet, as after a second account is added: Copy Contacts To has nothing to copy from.
    let data = held._kept.0.paths().data;
    Preferences::default().save(&data.join(cera_core::preferences::FILE)).expect("kept");
    let mail = &held.mail;
    let mut page = mail.open(View::Settings).await.expect("open");
    let rows = until(&mut page, |rows| settings(rows).iter().any(|row| row.key == "set:save-contacts-in")).await;
    let asked = (held._kept.0.settled_exactly().await, held._kept.1.settled_exactly().await);

    // Work is made the main account: the page offers to copy to Private well before its next look (30 seconds), read
    // from the stores alone.
    let set = settings(&rows).iter().find(|row| row.key == "set:save-contacts-in").expect("Main Contacts Account").setting.clone();
    assert!(matches!(answered(mail, &set, Value::Choice(WORK.to_owned())).await, Outcome::Done { .. }));
    let copies = |rows: &Rows| -> Vec<Option<String>> {
        settings(rows).iter().filter(|row| row.key == "set:copy-contacts-to").map(|row| row.slots[0].account.clone()).collect()
    };
    assert_ne!(copies(&rows), [Some(PRIVATE.to_owned())], "with no main account chosen, the page is not yet Work's");
    let to_private = |rows: &Rows| copies(rows) == [Some(PRIVATE.to_owned())];
    let rows = tokio::time::timeout(Duration::from_secs(10), page.until(to_private)).await.expect("before the next look").expect("the view open");
    assert_eq!(copy_row(&rows).title, "Private");
    assert_eq!((held._kept.0.settled_exactly().await, held._kept.1.settled_exactly().await), asked, "Proton was asked nothing");
    drop(held);
}
