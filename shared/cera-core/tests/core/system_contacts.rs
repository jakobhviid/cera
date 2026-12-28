//! Contacts into Proton from the system's own address books (`cera_core::contacts::sync`; ARCHITECTURE.md, "The
//! system's calendars and contacts"): each of the design's guards, against the fake Proton. The budgets are in
//! `guard.rs`.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::contacts::{ConflictKind, LARGE_DELETION, Stop, SystemCard, Take, proton_uid};
use cera_core::core::OpenAccount;
use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;
use crate::contacts::{Batch, two_contacts};

const BOOK: &str = "1a2b3c-system-address-book";
const GAP: Duration = Duration::from_millis(5);
const WAIT: Duration = Duration::from_secs(10);

/// A system address book of `count` test contacts, as EDS gives them (vCard 3.0, its own UIDs).
pub(crate) fn book(count: usize) -> Vec<SystemCard> {
    (0..count).map(|n| person(n, &format!("+45 2000 {n:04}"))).collect()
}

/// The system's test contact `n`, with the telephone number `tel`.
pub(crate) fn person(n: usize, tel: &str) -> SystemCard {
    let text = format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-test-{n}\r\nFN:Test Person {n}\r\nN:{n};Test Person;;;\r\n\
         EMAIL;TYPE=INTERNET:test.person{n}@example.com\r\nTEL;TYPE=CELL:{tel}\r\nREV:2026-12-28T10:00:{n:02}Z\r\n\
         X-EVOLUTION-FILE-AS:Person {n}\\, Test\r\nEND:VCARD\r\n"
    );
    SystemCard::from_vcard(text).expect("a card with a UID")
}

/// Proton's answer to a deletion: each ID sent deleted.
pub(crate) struct Deleted;

impl wiremock::Respond for Deleted {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: Value = request.body_json().expect("JSON");
        let responses: Vec<Value> =
            body["IDs"].as_array().into_iter().flatten().map(|id| json!({ "ID": id, "Response": { "Code": 1000 } })).collect();
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
    }
}

/// Proton making contacts as [`Batch`] does, then refusing after so many requests.
#[derive(Clone, Default)]
struct Busy {
    left: Arc<Mutex<usize>>,
}

impl Busy {
    fn after(&self, requests: usize) {
        *self.left.lock().expect("the count") = requests;
    }
}

impl wiremock::Respond for Busy {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let mut left = self.left.lock().expect("the count");
        if *left == 0 {
            // Refused whole (a 503 would have the SDK take the account offline for a while, which is its own test's).
            return ResponseTemplate::new(422).set_body_json(json!({ "Code": 2000, "Error": "Proton is busy" }));
        }
        *left -= 1;
        wiremock::Respond::respond(&Batch, request)
    }
}

/// Proton making contacts as [`Batch`] does and keeping each, so a contact's fresh copy (`GET contacts/{id}`) is what
/// was last sent.
#[derive(Clone, Default)]
pub(crate) struct Keeps {
    made: Arc<Mutex<HashMap<String, Value>>>,
}

impl wiremock::Respond for Keeps {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let sent: Value = request.body_json().expect("JSON");
        let body = crate::contacts::batch_answer(&sent);
        let mut made = self.made.lock().expect("the contacts");
        for item in body["Responses"].as_array().into_iter().flatten() {
            let mut contact = item["Response"]["Contact"].clone();
            let Some(id) = contact["ID"].as_str().map(str::to_owned) else { continue };
            // Proton's own copy has the cards sent, as a fetch gives them.
            let at = item["Index"].as_u64().and_then(|at| usize::try_from(at).ok()).unwrap_or_default();
            contact["Cards"] = sent["Contacts"][at]["Cards"].clone();
            for email in contact["ContactEmails"].as_array_mut().into_iter().flatten() {
                email["CanonicalEmail"] = email["Email"].clone();
                email["IsProton"] = json!(0);
            }
            made.insert(id, contact);
        }
        ResponseTemplate::new(200).set_body_json(body)
    }
}

/// A contact Proton keeps, as [`Keeps`] has it.
struct Serves(Keeps);

impl wiremock::Respond for Serves {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let id = request.url.path().rsplit('/').next().unwrap_or_default();
        match self.0.made.lock().expect("the contacts").get(id) {
            Some(contact) => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact })),
            None => ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Contact does not exist" })),
        }
    }
}

/// The fake Proton of two contacts of Proton's own (Bob Builder, alice Liddell), making and deleting contacts, signed
/// in, with the book chosen.
pub(crate) async fn synced_account() -> (FakeProton, cera_core::core::Core, OpenAccount) {
    let fake = two_contacts().await;
    let keeps = Keeps::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(keeps.clone()).mount(fake.server()).await;
    // Behind any a test mounts itself.
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/contacts/v4/contacts/c-[^/]+$"))
        .respond_with(Serves(keeps))
        .with_priority(10)
        .mount(fake.server())
        .await;
    Mock::given(method("PUT")).and(path("/api/contacts/v4/contacts/delete")).respond_with(Deleted).mount(fake.server()).await;
    let (core, account) = fake.sign_in().await;
    account.choose_system_book(BOOK, "Personal", true).await.expect("chosen");
    (fake, core, account)
}

pub(crate) async fn sync(account: &OpenAccount, cards: &[SystemCard]) -> cera_core::contacts::Synced {
    account.sync_from_system(BOOK, Ok(cards.to_vec()), &BTreeSet::new(), GAP, |_, _| {}).await.expect("synced")
}

/// The UIDs and IDs Proton was sent to make or put in place, and to delete.
async fn sent(fake: &FakeProton) -> (Vec<String>, Vec<String>) {
    let mut uids = Vec::new();
    for request in fake.requests("POST", "/contacts/v4/contacts").await {
        let body: Value = request.body_json().expect("JSON");
        assert_eq!(body["Overwrite"], 1, "put in place by its UID");
        for contact in body["Contacts"].as_array().expect("contacts") {
            let signed = contact["Cards"].as_array().expect("cards").iter().find(|card| card["Type"] == 2).expect("signed");
            let text = signed["Data"].as_str().expect("text");
            uids.extend(text.lines().find_map(|line| line.strip_prefix("UID:")).map(|uid| uid.trim().to_owned()));
        }
    }
    let mut deleted = Vec::new();
    for request in fake.requests("PUT", "/contacts/v4/contacts/delete").await {
        let body: Value = request.body_json().expect("JSON");
        deleted.extend(body["IDs"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)));
    }
    (uids, deleted)
}

/// The names the account lists.
async fn names(account: &OpenAccount) -> Vec<String> {
    let mut names: Vec<String> = account.contacts().await.expect("the list").into_iter().map(|row| row.name).collect();
    names.sort();
    names
}

/// A first sync makes every contact, ten to a request with `Overwrite` and the book's mark; the system's own fields
/// (Evolution's) are not sent; a second run with nothing changed asks nothing and says it is in step.
#[tokio::test(flavor = "multi_thread")]
async fn a_book_is_made_in_proton_once_and_then_left_in_step() {
    let (fake, _core, account) = synced_account().await;
    let cards = book(23);
    let mut said = Vec::new();
    let synced = account.sync_from_system(BOOK, Ok(cards.clone()), &BTreeSet::new(), GAP, |done, total| said.push((done, total))).await.expect("synced");
    assert_eq!((synced.made, synced.changed, synced.deleted), (23, 0, 0), "{synced:?}");
    assert_eq!(said, [(1, 3), (2, 3), (3, 3)]);
    assert_eq!(names(&account).await.len(), 25, "Proton's two and the book's 23");
    let (uids, deleted) = sent(&fake).await;
    assert_eq!(uids.len(), 23);
    assert!(uids.iter().all(|uid| uid.starts_with(cera_core::contacts::MARK)), "{uids:?}");
    assert!(uids.contains(&proton_uid(BOOK, "pas-id-test-0")));
    assert!(deleted.is_empty());
    for request in fake.requests("POST", "/contacts/v4/contacts").await {
        let text = String::from_utf8_lossy(&request.body).into_owned();
        assert!(!text.contains("pas-id") && !text.contains("X-EVOLUTION"), "the system's own stays there");
    }
    let books = account.system_books().await.expect("the books");
    assert_eq!((books.len(), books[0].in_step, books[0].name.as_str()), (1, 23, "Personal"));
    assert!(books[0].synced_at.is_some());

    let before = fake.settled_count().await;
    let again = sync(&account, &cards).await;
    assert_eq!((again.made, again.unchanged, again.asked), (0, 23, 0), "{again:?}");
    assert_eq!(again.line(), "In step: 23 contacts");
    assert_eq!(fake.settled_count().await, before, "nothing asked");
}

/// An address book that suddenly shows nothing (signed out, switched off) stops the run: nothing in Proton is deleted,
/// and the record is kept, so the book coming back is in step again with nothing asked. One that cannot be read stops
/// the same way.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_or_unreadable_book_never_empties_proton() {
    let (fake, _core, account) = synced_account().await;
    let cards = book(12);
    sync(&account, &cards).await;
    let before = fake.settled_count().await;

    let empty = sync(&account, &[]).await;
    assert_eq!(empty.stopped, Some(Stop::Empty));
    assert!(empty.line().contains("nothing was changed in Proton"), "{}", empty.line());
    let unreadable =
        account.sync_from_system(BOOK, Err("Evolution Data Server does not answer".to_owned()), &BTreeSet::new(), GAP, |_, _| {}).await.expect("ran");
    assert!(matches!(unreadable.stopped, Some(Stop::Unreadable(_))), "{unreadable:?}");
    assert_eq!(fake.settled_count().await, before, "nothing asked");
    assert_eq!(names(&account).await.len(), 14, "nothing deleted");

    let back = sync(&account, &cards).await;
    assert_eq!((back.unchanged, back.asked), (12, 0));
    assert!(sent(&fake).await.1.is_empty());
}

/// A contact Proton has that the system never had is never touched, even one of the same name and address as a system
/// contact: only contacts with the book's mark are sent or deleted. A book not chosen for the account does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_the_system_never_had_is_never_touched() {
    let (fake, _core, account) = synced_account().await;
    let bob = SystemCard::from_vcard(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-bob\r\nFN:Bob Builder\r\nEMAIL:bob@example.com\r\nEND:VCARD\r\n".to_owned(),
    )
    .expect("a card");
    let mut cards = book(3);
    cards.push(bob);
    sync(&account, &cards).await;
    // Everything but one taken out of the system: the book's copies go (a few, so not asked), Proton's own stay.
    sync(&account, &cards[..1]).await;
    let (uids, deleted) = sent(&fake).await;
    assert!(!uids.iter().any(|uid| uid.starts_with("proton-web")), "{uids:?}");
    assert!(!deleted.iter().any(|id| id == "c-bob" || id == "c-alice"), "{deleted:?}");
    assert_eq!(deleted.len(), 3);
    assert_eq!(names(&account).await, ["Bob Builder", "Test Person 0", "alice Liddell"]);

    let other = account.sync_from_system("another-book", Ok(book(2)), &BTreeSet::new(), GAP, |_, _| {}).await.expect("ran");
    assert_eq!(other.stopped, Some(Stop::NotChosen));
}

/// A contact the sync made is known again on the next run, never made twice: after a run stopped part way (Proton
/// busy), the next run makes only the rest; after the record is lost (the book turned off and on), the copies are
/// found by their mark and noted with nothing asked, and nothing is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_contact_made_by_cera_is_known_again_and_never_made_twice() {
    let fake = two_contacts().await;
    let busy = Busy::default();
    Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(busy.clone()).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    account.choose_system_book(BOOK, "Personal", true).await.expect("chosen");
    let cards = book(35);

    busy.after(2);
    let stopped = sync(&account, &cards).await;
    assert_eq!(stopped.made, 20, "{stopped:?}");
    busy.after(usize::MAX);
    assert!(matches!(stopped.stopped, Some(Stop::Proton(_))), "{stopped:?}");
    let resumed = sync(&account, &cards).await;
    assert_eq!((resumed.made, resumed.unchanged), (15, 20), "{resumed:?}");
    assert_eq!(names(&account).await.len(), 37, "no contact made twice");

    // The record lost: the copies are Proton's, found again by their mark.
    account.choose_system_book(BOOK, "Personal", false).await.expect("off");
    account.choose_system_book(BOOK, "Personal", true).await.expect("on");
    let before = fake.settled_count().await;
    let found = sync(&account, &cards[..30]).await;
    assert_eq!((found.made, found.unchanged, found.deleted, found.asked), (0, 30, 0, 0), "{found:?}");
    assert!(found.conflicts.is_empty(), "{:?}", found.conflicts);
    assert_eq!(fake.settled_count().await, before, "nothing asked");
    assert_eq!(names(&account).await.len(), 37, "with the record lost, nothing is deleted");
}

/// More than a few deletions at once wait for the person, and nothing is deleted; once they say yes, a backup of what
/// goes is written first, then Proton deletes them in one request. A few go at once, backed up too.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_deletion_is_asked_first_and_backed_up_first() {
    let (fake, _core, account) = synced_account().await;
    let cards = book(20);
    sync(&account, &cards).await;

    let left = &cards[..20 - (LARGE_DELETION + 3)];
    let held = sync(&account, left).await;
    assert_eq!(held.held.len(), LARGE_DELETION + 3, "{held:?}");
    assert_eq!(held.deleted, 0);
    assert!(sent(&fake).await.1.is_empty(), "nothing deleted before the person says so");
    assert!(held.held.iter().any(|(_, name)| name == "Test Person 19"));

    let allowed: BTreeSet<String> = held.held.iter().map(|(uid, _)| uid.clone()).collect();
    let deleted = account.sync_from_system(BOOK, Ok(left.to_vec()), &allowed, GAP, |_, _| {}).await.expect("synced");
    assert_eq!((deleted.deleted, deleted.held.len()), (LARGE_DELETION + 3, 0), "{deleted:?}");
    let backup = deleted.backup.clone().expect("a backup");
    let text = std::fs::read_to_string(&backup).expect("the backup");
    assert_eq!(text.matches("BEGIN:VCARD").count(), LARGE_DELETION + 3);
    assert!(text.contains("FN:Test Person 19") && !text.contains("FN:Test Person 0\r\n"), "{text}");
    assert!(backup.starts_with(fake.folder().join("data").join(cera_core::contacts::BACKUPS)), "{backup:?}");
    assert_eq!(fake.requests("PUT", "/contacts/v4/contacts/delete").await.len(), 1, "one request");

    // A few, at once, backed up.
    let few = sync(&account, &left[..left.len() - 2]).await;
    assert_eq!((few.deleted, few.held.len()), (2, 0));
    assert!(few.backup.is_some());
    assert_eq!(names(&account).await.len(), 2 + left.len() - 2);
    // In step after.
    let again = sync(&account, &left[..left.len() - 2]).await;
    assert_eq!((again.asked, again.unchanged), (0, left.len() - 2), "{again:?}");
}

/// A contact changed in Proton since the sync wrote it is a conflict: kept as Proton has it, never written over in
/// silence, though the system's card changed too. Taking the system's writes it at the next run; taking Proton's
/// leaves it until the system's card changes again.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_made_in_proton_is_a_conflict_and_never_written_over_in_silence() {
    let (fake, _core, account) = synced_account().await;
    let mut cards = book(3);
    sync(&account, &cards).await;
    // Changed in Proton (another device): Proton's fresh copy says so before the sync writes.
    let remote = format!("c-{}", proton_uid(BOOK, "pas-id-test-1"));
    let edited = json!({
        "ID": remote, "Name": "Test Person 1", "UID": proton_uid(BOOK, "pas-id-test-1"), "Size": 1, "CreateTime": 1, "ModifyTime": 5,
        "LabelIDs": [], "ContactEmails": [],
        "Cards": [{ "Type": 0, "Data": "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Test Person 1\r\nTEL:+45 changed in Proton\r\nEND:VCARD", "Signature": null }],
    });
    Mock::given(method("GET"))
        .and(path(format!("/api/contacts/v4/contacts/{remote}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": edited })))
        .mount(fake.server())
        .await;
    cards[1] = person(1, "+45 changed in the system");
    let posts = fake.requests("POST", "/contacts/v4/contacts").await.len();

    let held = sync(&account, &cards).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    assert_eq!(held.conflicts[0].kind, ConflictKind::EditedInProton);
    assert_eq!(held.conflicts[0].name, "Test Person 1");
    assert_eq!(held.changed, 0);
    assert_eq!(fake.requests("POST", "/contacts/v4/contacts").await.len(), posts, "not written over");
    // Again: still held, and the store now has Proton's change, so nothing is asked.
    let before = fake.settled_count().await;
    let still = sync(&account, &cards).await;
    assert_eq!((still.conflicts.len(), still.asked), (1, 0), "{still:?}");
    assert_eq!(fake.settled_count().await, before);

    // Proton's taken: in step, until the system changes it again.
    account.resolve_system_conflict(BOOK, &still.conflicts[0], Take::Proton).await.expect("kept");
    let kept = sync(&account, &cards).await;
    assert_eq!((kept.conflicts.len(), kept.asked, kept.unchanged), (0, 0, 3), "{kept:?}");

    // Changed again in the system, then the system's taken: written in place of Proton's.
    cards[1] = person(1, "+45 changed again");
    let edited_again = sync(&account, &cards).await;
    assert_eq!(edited_again.changed, 1, "Proton's taken, the system's next change is written: {edited_again:?}");
    let text = String::from_utf8_lossy(&fake.requests("POST", "/contacts/v4/contacts").await.last().expect("a post").body).into_owned();
    assert!(text.contains(&proton_uid(BOOK, "pas-id-test-1")));
}

/// Taking the system's side of a conflict writes the system's card at the next run, in place of Proton's.
#[tokio::test(flavor = "multi_thread")]
async fn taking_the_systems_side_writes_it() {
    let (fake, _core, account) = synced_account().await;
    let mut cards = book(2);
    sync(&account, &cards).await;
    let remote = format!("c-{}", proton_uid(BOOK, "pas-id-test-0"));
    let edited = json!({
        "ID": remote, "Name": "Test Person 0", "UID": proton_uid(BOOK, "pas-id-test-0"), "Size": 1, "CreateTime": 1, "ModifyTime": 7,
        "LabelIDs": [], "ContactEmails": [],
        "Cards": [{ "Type": 0, "Data": "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Test Person 0\r\nNOTE:written in Proton\r\nEND:VCARD", "Signature": null }],
    });
    Mock::given(method("GET"))
        .and(path(format!("/api/contacts/v4/contacts/{remote}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": edited })))
        .up_to_n_times(1)
        .mount(fake.server())
        .await;
    cards[0] = person(0, "+45 new");
    let held = sync(&account, &cards).await;
    assert_eq!(held.conflicts.len(), 1, "{held:?}");
    account.resolve_system_conflict(BOOK, &held.conflicts[0], Take::System).await.expect("taken");
    // Proton's copy as the store has it now, read fresh again before it is written over.
    Mock::given(method("GET"))
        .and(path(format!("/api/contacts/v4/contacts/{remote}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": edited })))
        .mount(fake.server())
        .await;
    let written = sync(&account, &cards).await;
    assert_eq!((written.changed, written.conflicts.len()), (1, 0), "{written:?}");
}

/// A card Proton refuses is named, and asked again only once the system's card changes; a card the system gives that
/// cannot be a contact is named and asks nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_card_is_named_and_not_asked_again() {
    let (fake, _core, account) = synced_account().await;
    let refused = SystemCard::from_vcard("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-r\r\nFN:Refused\r\nEND:VCARD\r\n".to_owned()).expect("a card");
    let nothing = SystemCard::from_vcard("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:pas-id-n\r\nNOTE:only a note\r\nEND:VCARD\r\n".to_owned()).expect("a card");
    let mut cards = book(2);
    cards.extend([refused, nothing]);
    let first = sync(&account, &cards).await;
    assert_eq!(first.made, 2);
    assert_eq!(first.skipped.len(), 2, "{:?}", first.skipped);
    assert!(first.skipped.iter().any(|(name, why)| name == "Refused" && why.contains("Proton refused")), "{:?}", first.skipped);
    let before = fake.settled_count().await;
    let again = sync(&account, &cards).await;
    assert_eq!((again.asked, again.skipped.len()), (0, 2), "{again:?}");
    assert_eq!(fake.settled_count().await, before);
}

/// A contact deleted from the system but changed in Proton since is a conflict, not deleted; one deleted in Proton but
/// still in the system is a conflict, not made again; taking Proton's for each leaves it so.
#[tokio::test(flavor = "multi_thread")]
async fn deletions_on_either_side_with_a_change_on_the_other_are_conflicts() {
    use crate::common::{mock_event, quiet_event};
    let (fake, _core, account) = synced_account().await;
    let cards = book(3);
    sync(&account, &cards).await;
    // Test Person 2 changed in Proton and Test Person 1 deleted there, as Proton's events bring them.
    let remote = |n: usize| format!("c-{}", proton_uid(BOOK, &format!("pas-id-test-{n}")));
    let edited = json!({
        "ID": remote(2), "Name": "Test Person 2", "UID": proton_uid(BOOK, "pas-id-test-2"), "Size": 1, "CreateTime": 1, "ModifyTime": 9,
        "LabelIDs": [], "ContactEmails": [],
        "Cards": [{ "Type": 0, "Data": "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Test Person 2\r\nNOTE:kept in Proton\r\nEND:VCARD", "Signature": null }],
    });
    Mock::given(method("GET"))
        .and(path(format!("/api/contacts/v4/contacts/{}", remote(2))))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": edited })))
        .mount(fake.server())
        .await;
    let event = json!({ "Code": 1000, "EventID": "1", "More": false, "Refresh": false,
        "Contacts": [{ "ID": remote(2), "Action": 2 }, { "ID": remote(1), "Action": 0 }] });
    mock_event(fake.server(), "contacts", "0", event).await;
    for product in ["core", "contacts", "mail"] {
        mock_event(fake.server(), product, "1", quiet_event("1")).await;
    }
    account.catch_up(WAIT).await.expect("caught up");

    let synced = sync(&account, &cards[..2]).await;
    let mut kinds: Vec<(String, ConflictKind)> = synced.conflicts.iter().map(|c| (c.name.clone(), c.kind)).collect();
    kinds.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        kinds,
        [("Test Person 1".to_owned(), ConflictKind::DeletedInProton), ("Test Person 2".to_owned(), ConflictKind::DeletedInSystem)],
        "{synced:?}"
    );
    assert_eq!((synced.deleted, synced.made), (0, 0));
    assert!(sent(&fake).await.1.is_empty());
    for conflict in &synced.conflicts {
        account.resolve_system_conflict(BOOK, conflict, Take::Proton).await.expect("kept");
    }
    let before = fake.settled_count().await;
    let after = sync(&account, &cards[..2]).await;
    assert_eq!((after.conflicts.len(), after.asked, after.deleted, after.made), (0, 0, 0, 0), "{after:?}");
    assert_eq!(fake.settled_count().await, before);
    assert!(names(&account).await.contains(&"Test Person 2".to_owned()), "Proton's own now");
}

/// Every account is a key: a book chosen for one account syncs nothing into another, and each account's record is its
/// own.
#[tokio::test(flavor = "multi_thread")]
async fn a_book_syncs_into_the_account_it_was_chosen_for_alone() {
    let (_fake, _core, account) = synced_account().await;
    let (other_fake, _other_core, other) = {
        let fake = two_contacts().await;
        Mock::given(method("POST")).and(path("/api/contacts/v4/contacts")).respond_with(Batch).mount(fake.server()).await;
        let (core, account) = fake.sign_in().await;
        (fake, core, account)
    };
    sync(&account, &book(4)).await;
    let not = other.sync_from_system(BOOK, Ok(book(4)), &BTreeSet::new(), GAP, |_, _| {}).await.expect("ran");
    assert_eq!(not.stopped, Some(Stop::NotChosen));
    assert!(other.system_books().await.expect("books").is_empty());
    assert!(other_fake.requests("POST", "/contacts/v4/contacts").await.is_empty());
}
