//! Contacts across accounts (`cera_core::contacts::bond`) against two fake Protons, each its own account: the preview,
//! the backup and Restore, the paced first copy and its resume, one write per change, a follower's own contacts
//! brought in or deleted, what is added or changed outside Cera, and a follower turned off. The budgets are in
//! `guard.rs`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::contacts::bond::{self, Leave, Options, OwnContacts, Phase, Ran};
use cera_core::contacts::{ContactFields, read_vcards};
use cera_core::core::{Core, OpenAccount};
use mail_common::test_utils::message_body::message_body_test_params;
use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, ResponseTemplate};

use crate::common::FakeProton;

pub(crate) const PRIVATE: &str = "user-private-0000000000000000000000000000000000000000000000000000000000000000000000000==";
pub(crate) const WORK: &str = "user-work-000000000000000000000000000000000000000000000000000000000000000000000000000000==";
const GAP: Duration = Duration::from_millis(5);

/// The options of the tests: the pace's gaps short, so a test runs the pace's steps at once.
pub(crate) fn options() -> Options {
    Options { first_gap: GAP, change_gap: GAP, ..Options::default() }
}

/// A fake Proton's contacts as Proton keeps them: made ten to a request (`Overwrite` put in place of the one with the
/// same UID, as Proton does), changed, fetched and deleted, so each fetch gives what was last written.
#[derive(Clone, Default)]
pub(crate) struct Book {
    pub(crate) made: Arc<Mutex<HashMap<String, Value>>>,
    modified: Arc<Mutex<i64>>,
}

impl Book {
    fn next_time(&self) -> i64 {
        let mut time = self.modified.lock().expect("the time");
        *time += 1;
        *time
    }

    /// The cards Proton holds for the contact `id`, each card's text joined.
    pub(crate) fn text_of(&self, id: &str) -> String {
        let made = self.made.lock().expect("the contacts");
        let cards = made.get(id).map(|contact| contact["Cards"].clone()).unwrap_or_default();
        cards.as_array().into_iter().flatten().filter(|card| card["Type"] != 3).map(|card| card["Data"].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.made.lock().expect("the contacts").keys().cloned().collect();
        ids.sort();
        ids
    }
}

impl wiremock::Respond for Book {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let at = request.url.path().to_owned();
        let id = at.rsplit('/').next().unwrap_or_default().to_owned();
        match (request.method.as_str(), at.as_str()) {
            ("POST", "/api/contacts/v4/contacts") => {
                let sent: Value = request.body_json().expect("JSON");
                let mut body = crate::contacts::batch_answer(&sent);
                let mut made = self.made.lock().expect("the contacts");
                for item in body["Responses"].as_array_mut().into_iter().flatten() {
                    let Some(id) = item["Response"]["Contact"]["ID"].as_str().map(str::to_owned) else { continue };
                    let time = self.next_time();
                    item["Response"]["Contact"]["ModifyTime"] = json!(time);
                    let mut contact = item["Response"]["Contact"].clone();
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
            ("PUT", "/api/contacts/v4/contacts/delete") => {
                let body: Value = request.body_json().expect("JSON");
                let mut made = self.made.lock().expect("the contacts");
                let responses: Vec<Value> = body["IDs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| {
                        made.remove(id.as_str().unwrap_or_default());
                        json!({ "ID": id, "Response": { "Code": 1000 } })
                    })
                    .collect();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
            }
            ("PUT", _) => {
                let body: Value = request.body_json().expect("JSON");
                let time = self.next_time();
                let mut made = self.made.lock().expect("the contacts");
                let Some(contact) = made.get_mut(&id) else {
                    return ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Contact does not exist" }));
                };
                contact["Cards"] = body["Cards"].clone();
                contact["ModifyTime"] = json!(time);
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact.clone() }))
            }
            _ => match self.made.lock().expect("the contacts").get(&id) {
                Some(contact) => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Contact": contact })),
                None => ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Contact does not exist" })),
            },
        }
    }
}

/// A fake Proton for the account `user_id` whose contacts are a [`Book`]; with a paid Mail plan when `paid` (groups).
pub(crate) async fn account_of(user_id: &str, paid: bool) -> (FakeProton, Book) {
    let mut params = message_body_test_params();
    if paid {
        let mut user = params.user_info.clone().expect("a user");
        user.subscribed = 1;
        params.user_info = Some(user);
    }
    let fake = FakeProton::with_user(params, user_id).await;
    let book = Book::default();
    for (verb, at) in [("POST", r"^/api/contacts/v4/contacts$"), ("PUT", r"^/api/contacts/v4/contacts/(delete|c-[^/]+)$"), ("GET", r"^/api/contacts/v4/contacts/c-[^/]+$")] {
        Mock::given(method(verb)).and(path_regex(at)).respond_with(book.clone()).mount(fake.server()).await;
    }
    (fake, book)
}

/// Two accounts signed in, Private (to be the main one) and Work, each with its contacts as [`Book`]s.
pub(crate) struct Two {
    pub(crate) private: FakeProton,
    pub(crate) work: FakeProton,
    pub(crate) private_book: Book,
    pub(crate) work_book: Book,
    pub(crate) _private_core: Core,
    pub(crate) work_core: Core,
    pub(crate) main: OpenAccount,
    pub(crate) follower: OpenAccount,
}

pub(crate) async fn two(paid: bool) -> Two {
    let ((private, private_book), (work, work_book)) = tokio::join!(account_of(PRIVATE, paid), account_of(WORK, paid));
    let ((private_core, main), (work_core, follower)) = tokio::join!(private.sign_in(), work.sign_in());
    assert_ne!(main.user_id, follower.user_id, "two accounts, told apart");
    Two { private, work, private_book, work_book, _private_core: private_core, work_core, main, follower }
}

/// `count` contacts named "`prefix` N", at `prefixN@example.com` (lower case, no spaces), made in `account` as an
/// import makes them.
pub(crate) async fn make(account: &OpenAccount, prefix: &str, count: usize) {
    let slug: String = prefix.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    let vcf: String = (0..count)
        .map(|n| format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:{prefix} {n}\r\nEMAIL:{slug}{n}@example.com\r\nTEL:+45 1000 {n:04}\r\nEND:VCARD\r\n"))
        .collect();
    let file = read_vcards(vcf.as_bytes()).expect("a file");
    let imported = account.import_contacts(&file.cards, GAP, |_, _| true).await;
    assert!(imported.stopped.is_none() && imported.failed.is_empty(), "{imported:?}");
}

/// The backups both accounts need before they are joined.
pub(crate) async fn backed_up(two: &Two) -> Vec<bond::BackupFile> {
    let main = bond::back_up(&two.main, "Private", GAP).await.expect("Private backed up");
    let follower = bond::back_up(&two.follower, "Work", GAP).await.expect("Work backed up");
    vec![main.file, follower.file]
}

/// Runs the follower until it is in step, as the app's runner would, each step at once; gives each run.
pub(crate) async fn run_through(two: &Two, options: &Options) -> Vec<Ran> {
    let mut runs = Vec::new();
    loop {
        let ran = bond::run(&two.main, &two.follower, options).await.expect("ran");
        assert!(ran.stopped.is_none(), "{ran:?}");
        let next = ran.next;
        runs.push(ran);
        if next.is_none() {
            return runs;
        }
        assert!(runs.len() < 50, "the bond never came to rest: {runs:?}");
    }
}

/// The names of `account`'s contacts, sorted.
pub(crate) async fn names(account: &OpenAccount) -> Vec<String> {
    let mut names: Vec<String> = account.contacts().await.expect("the contacts").into_iter().map(|row| row.name).collect();
    names.sort();
    names
}

/// The preview is the stores' alone, and says what the person will see: the counts, the direction, the follower's own.
#[tokio::test(flavor = "multi_thread")]
async fn the_preview_says_what_the_bond_would_do() {
    let two = two(false).await;
    make(&two.main, "Friend", 3).await;
    make(&two.follower, "Colleague", 2).await;
    make(&two.follower, "Friend", 1).await; // Friend 0, as Work has the person too.
    let preview = bond::preview(&two.main, "Private", &two.follower, "Work").await.expect("a preview");
    assert_eq!((preview.main.contacts, preview.follower.contacts), (3, 3));
    assert_eq!((preview.already_there, preview.own, preview.own_matched, preview.copies_found), (1, 3, 1, 0));
    assert_eq!(preview.direction(), "Private → Work. Cera's copies follow Private");
    assert_eq!(preview.copied(), "Private's 3 contacts are copied to Work, 1 of them there already by address");
    assert_eq!(preview.own_line().as_deref(), Some("Work has 3 contacts of its own"));
    assert_eq!(preview.call_out(), None);
    let reversed = bond::preview(&two.follower, "Work", &two.main, "Private").await.expect("a preview");
    assert_eq!(reversed.main.label, "Work");
}

/// A backup holds every property Proton keeps (the sending preferences, the UID) and each picture in the file: one on
/// the web fetched once through Proton's proxy. It is listed with its account, and Remove takes it away.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_holds_every_property_and_each_picture_in_the_file() {
    let two = two(false).await;
    let fields = ContactFields { name: "Ada Lovelace".to_owned(), emails: vec!["ada@example.com".to_owned()], ..ContactFields::default() };
    two.main
        .create_contact_with(&fields, "PHOTO;VALUE=uri:https://example.com/ada.jpg\r\nITEM1.X-PM-ENCRYPT:true\r\n")
        .await
        .expect("made");
    Mock::given(method("GET"))
        .and(path("/api/core/v4/images"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"\xff\xd8\xffjpeg".to_vec()))
        .expect(1)
        .mount(two.private.server())
        .await;
    let preview = bond::preview(&two.main, "Private", &two.follower, "Work").await.expect("a preview");
    assert_eq!(preview.pictures_to_fetch, 1);
    let backed = bond::back_up(&two.main, "Private", GAP).await.expect("backed up");
    assert_eq!((backed.file.contacts, backed.file.whole, backed.pictures_fetched, backed.pictures_linked), (1, true, 1, 0), "{backed:?}");
    assert_eq!(backed.line(), "Backed up 1 contact of Private, with their pictures");
    let text = std::fs::read_to_string(&backed.file.path).expect("the file");
    assert!(text.contains("PHOTO;VALUE=uri:data:image/jpeg;base64,/9j/anBlZw=="), "the picture in the file: {text}");
    assert!(!text.contains("https://example.com"), "never a link: {text}");
    assert!(text.contains("X-PM-ENCRYPT:true") && text.contains("UID:cera-"), "every property Proton keeps: {text}");
    let listed = bond::backups(&two.private.paths().data);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].user_id.as_deref(), Some(PRIVATE));
    bond::remove_backup(&two.private.paths().data, &listed[0]).expect("removed");
    assert!(bond::backups(&two.private.paths().data).is_empty());
}

/// Nothing is written before both accounts are backed up; an account cannot follow itself; and Save Contacts In
/// pointing elsewhere stops the bond in words.
#[tokio::test(flavor = "multi_thread")]
async fn the_bond_asks_first() {
    let two = two(false).await;
    let refused = bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &[], &options()).await;
    assert_eq!(refused.expect_err("no backup").to_string(), "Back up Private first: nothing is written before both accounts are backed up");
    let backups = backed_up(&two).await;
    let itself = bond::join(&two.main, "Private", &two.main, "Private", OwnContacts::default(), &backups, &options()).await;
    assert_eq!(itself.expect_err("itself").to_string(), "An account cannot copy its contacts to itself");
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    let again = bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await;
    assert_eq!(again.expect_err("twice").to_string(), "Work already follows Private");
    assert!(matches!(bond::standing(&two.follower).await.expect("standing"), bond::Standing::Follows { phase: Phase::Copying, .. }));
    let backwards = bond::run(&two.follower, &two.main, &options()).await;
    assert!(backwards.is_err(), "Private follows nothing");
}

/// The first copy goes a batch a run, the progress readable between, and goes on after a restart where it stopped;
/// then each change in the main account (made, edited, deleted) is one write.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_copy_is_paced_resumes_after_a_restart_and_then_each_change_is_one_write() {
    let mut two = two(false).await;
    make(&two.main, "Friend", 25).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");

    let first = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!((first.written, first.next), (10, Some(GAP)), "{first:?}");
    let progress = bond::progress(&two.main, &two.follower, &options()).await.expect("progress");
    assert_eq!(progress.line("Private", "Work"), "Copied 10 of 25");

    // Cera quits and starts again: the copy goes on where it stopped.
    let (work_core, follower) = two.work.restart(two.work_core).await;
    two.work_core = work_core;
    two.follower = follower;
    let rest = run_through(&two, &options()).await;
    assert_eq!(rest.iter().map(|ran| ran.written).sum::<usize>(), 15, "{rest:?}");
    assert!(rest.iter().all(|ran| ran.asked() <= 1), "one request a run: {rest:?}");
    let progress = bond::progress(&two.main, &two.follower, &options()).await.expect("progress");
    assert_eq!(progress.line("Private", "Work"), "In step: 25 contacts");
    assert_eq!(names(&two.follower).await, names(&two.main).await, "Work holds a copy of every one");
    let copy = two.work_book.ids().into_iter().find(|id| two.work_book.text_of(id).contains("FN:Friend 7")).expect("a copy of Friend 7");
    assert!(copy.starts_with(&format!("c-{}", bond::main_mark(PRIVATE))), "linked by its UID: {copy}");

    // In step, a run asks nothing.
    let idle = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!((idle.asked(), idle.next), (0, None), "{idle:?}");

    // A change in Private: one write in Work.
    let rows = two.main.contacts().await.expect("contacts");
    let friend = rows.iter().find(|row| row.name == "Friend 3").expect("Friend 3");
    let shown: ContactFields = two.main.contact(friend.id).await.expect("the card").into();
    let edited = ContactFields { notes: vec!["Met at the lab".to_owned()], ..shown.clone() };
    two.main.update_contact(friend.id, &shown, &edited).await.expect("edited");
    let changed = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!((changed.written, changed.asked(), changed.next), (1, 1, None), "{changed:?}");
    let copy = two.work_book.ids().into_iter().find(|id| two.work_book.text_of(id).contains("FN:Friend 3")).expect("the copy");
    let card = two.follower.contact(two.follower.contact_local_id(&copy).await.expect("in the store")).await.expect("its card");
    assert_eq!(card.notes, ["Met at the lab"], "the change reached Work");

    // Deleted in Private: its copy goes, in one request.
    two.main.delete_contacts(&[friend.id]).await.expect("deleted").done(Duration::from_secs(10)).await.expect("Proton has it");
    let deleted = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!((deleted.deleted, deleted.asked()), (1, 1), "{deleted:?}");
    assert!(!names(&two.follower).await.contains(&"Friend 3".to_owned()));
}

/// The follower's own contacts are brought into the main account, matched by address so no one is there twice (a
/// match's details the main card lacks added to it), and deleted from the follower only once the copy is through.
#[tokio::test(flavor = "multi_thread")]
async fn a_followers_own_contacts_are_brought_in_matched_by_address() {
    let two = two(false).await;
    make(&two.main, "Friend", 2).await;
    make(&two.follower, "Colleague", 2).await;
    let theirs = read_vcards(b"BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Friend 0\r\nEMAIL:friend0@example.com\r\nNOTE:Works with us too\r\nEND:VCARD\r\n").expect("a card");
    two.follower.import_contacts(&theirs.cards, GAP, |_, _| true).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::BringIntoMain, &backups, &options()).await.expect("joined");
    let first = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!((first.brought, first.asked_main, first.asked_follower), (3, 1, 0), "one request into Private: {first:?}");
    assert_eq!(names(&two.follower).await.len(), 3, "Work keeps its own until the copy is through");
    run_through(&two, &options()).await;
    assert_eq!(names(&two.main).await, ["Colleague 0", "Colleague 1", "Friend 0", "Friend 1"], "no one twice");
    assert_eq!(names(&two.follower).await, names(&two.main).await, "Work holds copies only");
    let rows = two.main.contacts().await.expect("contacts");
    let friend = rows.iter().find(|row| row.name == "Friend 0").expect("Friend 0");
    assert_eq!(two.main.contact(friend.id).await.expect("the card").notes, ["Works with us too"], "the match took what it lacked");
    let brought: Vec<String> = two.private_book.ids().into_iter().filter(|id| id.starts_with(&format!("c-{}", bond::BROUGHT))).collect();
    assert_eq!(brought.len(), 2, "Work's two own made in Private, the third matched: {brought:?}");
    let copies = bond::main_mark(PRIVATE);
    let follower_uids: Vec<String> = two.work_book.ids();
    assert!(follower_uids.iter().all(|id| id.starts_with(&format!("c-{copies}"))), "only copies are left in Work: {follower_uids:?}");
}

/// Delete Them: the follower's own contacts go once the copy is through, in one request.
#[tokio::test(flavor = "multi_thread")]
async fn a_followers_own_contacts_are_deleted_when_the_person_says_so() {
    let two = two(false).await;
    make(&two.main, "Friend", 2).await;
    make(&two.follower, "Colleague", 3).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::Delete, &backups, &options()).await.expect("joined");
    let runs = run_through(&two, &options()).await;
    assert_eq!(runs.iter().map(|ran| ran.deleted).sum::<usize>(), 3);
    assert_eq!(names(&two.follower).await, ["Friend 0", "Friend 1"]);
    assert_eq!(names(&two.main).await, ["Friend 0", "Friend 1"], "nothing reached Private");
}

/// After the copy: a contact added in the follower outside Cera is said, and moved into the main account (then copied
/// back) or deleted; a copy changed outside Cera is said, and replaced by the main account's version at that person's
/// next change, not before.
#[tokio::test(flavor = "multi_thread")]
async fn what_happens_outside_cera_is_said_and_dealt_with() {
    let two = two(false).await;
    make(&two.main, "Friend", 2).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;

    make(&two.follower, "Newcomer", 2).await;
    let added = bond::added_outside(&two.main, &two.follower, &options()).await.expect("listed");
    assert_eq!(bond::OutsideContact::line(&added, "Work").as_deref(), Some("2 contacts added in Work outside Cera"));
    let moved = bond::move_to_main(&two.main, &two.follower, &[added[0].id], &options()).await.expect("moved");
    assert_eq!((moved.brought, moved.deleted), (1, 1), "{moved:?}");
    let deleted = bond::delete_outside(&two.follower, "added outside Cera", &[added[1].id]).await.expect("deleted");
    assert_eq!(deleted.deleted, 1);
    assert!(bond::added_outside(&two.main, &two.follower, &options()).await.expect("listed").is_empty());
    run_through(&two, &options()).await;
    assert_eq!(names(&two.main).await, ["Friend 0", "Friend 1", "Newcomer 0"]);
    assert_eq!(names(&two.follower).await, names(&two.main).await, "moved, then copied back");

    // A copy edited in Work's web interface: said, and left until the person's next change in Private.
    let rows = two.follower.contacts().await.expect("contacts");
    let copy = rows.iter().find(|row| row.name == "Friend 1").expect("the copy");
    let shown: ContactFields = two.follower.contact(copy.id).await.expect("its card").into();
    let outside = ContactFields { notes: vec!["Edited in the web app".to_owned()], ..shown.clone() };
    two.follower.update_contact(copy.id, &shown, &outside).await.expect("edited outside Cera");
    let seen = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!(seen.written, 0, "not written over at once: {seen:?}");
    let progress = bond::progress(&two.main, &two.follower, &options()).await.expect("progress");
    assert_eq!(progress.changed_outside, ["Friend 1"]);
    assert_eq!(
        progress.changed_outside_line("Private", "Work").as_deref(),
        Some("1 copy was changed in Work outside Cera. Private's version replaces it at its next change")
    );
    let rows = two.main.contacts().await.expect("contacts");
    let original = rows.iter().find(|row| row.name == "Friend 1").expect("Friend 1");
    let shown: ContactFields = two.main.contact(original.id).await.expect("the card").into();
    let edited = ContactFields { phones: vec!["+45 2222 2222".to_owned()], ..shown.clone() };
    two.main.update_contact(original.id, &shown, &edited).await.expect("edited");
    let replaced = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!(replaced.written, 1);
    let copy = two.follower.contacts().await.expect("contacts").into_iter().find(|row| row.name == "Friend 1").expect("the copy");
    let card = two.follower.contact(copy.id).await.expect("its card");
    assert_eq!((card.phones, card.notes.is_empty()), (vec!["+45 2222 2222".to_owned()], true), "Private's version");
    assert!(bond::progress(&two.main, &two.follower, &options()).await.expect("progress").changed_outside.is_empty());
}

/// Turning a follower off removes Cera's copies (one request) or keeps them as ordinary cards (none); turned on again,
/// kept copies are found by their UID and linked with no request.
#[tokio::test(flavor = "multi_thread")]
async fn a_follower_turned_off_keeps_or_removes_its_copies_and_kept_ones_are_found_again() {
    let two = two(false).await;
    make(&two.main, "Friend", 3).await;
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;
    let kept = bond::leave(&two.follower, Leave::KeepCopies, &options()).await.expect("left");
    assert_eq!((kept.deleted, kept.asked()), (0, 0));
    assert_eq!(bond::standing(&two.follower).await.expect("standing"), bond::Standing::NotFollowing);
    assert_eq!(names(&two.follower).await.len(), 3, "kept as ordinary cards");

    let preview = bond::preview(&two.main, "Private", &two.follower, "Work").await.expect("a preview");
    assert_eq!((preview.copies_found, preview.own), (3, 0));
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined again");
    let found = run_through(&two, &options()).await;
    assert_eq!(found.iter().map(Ran::asked).sum::<usize>(), 0, "found again, nothing written: {found:?}");
    assert_eq!(bond::progress(&two.main, &two.follower, &options()).await.expect("progress").copied, 3);

    let removed = bond::leave(&two.follower, Leave::RemoveCopies, &options()).await.expect("left");
    assert_eq!((removed.deleted, removed.asked()), (3, 1));
    assert!(names(&two.follower).await.is_empty());
}

/// Restore puts an account back as a backup has it: refused while it follows; then each contact not as it was is
/// written again, and what the bond made since is removed.
#[tokio::test(flavor = "multi_thread")]
async fn restore_puts_an_account_back_as_its_backup_has_it() {
    let two = two(false).await;
    make(&two.main, "Friend", 2).await;
    make(&two.follower, "Colleague", 3).await;
    let backups = backed_up(&two).await;
    let work = backups.iter().find(|backup| backup.user_id.as_deref() == Some(WORK)).expect("Work's backup").clone();
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::Delete, &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;
    assert_eq!(names(&two.follower).await, ["Friend 0", "Friend 1"]);
    let refused = bond::restore(&two.follower, "Work", &work, GAP).await;
    assert_eq!(
        refused.expect_err("while following").to_string(),
        "Turn off Copy Contacts To for Work first: Cera would copy the main account's contacts back"
    );
    bond::leave(&two.follower, Leave::KeepCopies, &options()).await.expect("left");
    let restored = bond::restore(&two.follower, "Work", &work, GAP).await.expect("restored");
    assert_eq!((restored.written, restored.deleted, restored.unchanged, restored.asked), (3, 2, 0, 2), "{restored:?}");
    assert_eq!(restored.line(), "3 contacts put back, 2 contacts Cera made since removed");
    assert_eq!(names(&two.follower).await, ["Colleague 0", "Colleague 1", "Colleague 2"]);
    let again = bond::restore(&two.follower, "Work", &work, GAP).await.expect("restored again");
    assert_eq!((again.written, again.unchanged, again.asked), (0, 3, 0), "as it was: nothing asked");
}

/// Copy Encryption Keys Too: off, a copy carries no key; turned on, every copy is written again with them, at the
/// first copy's pace.
#[tokio::test(flavor = "multi_thread")]
async fn keys_are_copied_only_when_asked() {
    let two = two(false).await;
    let fields = ContactFields { name: "Ada Lovelace".to_owned(), emails: vec!["ada@example.com".to_owned()], ..ContactFields::default() };
    two.main.create_contact_with(&fields, "ITEM1.X-PM-ENCRYPT:true\r\nITEM1.X-PM-SIGN:true\r\n").await.expect("made");
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;
    let copy = two.work_book.ids().pop().expect("the copy");
    assert!(!two.work_book.text_of(&copy).contains("X-PM-"), "{}", two.work_book.text_of(&copy));
    let with_keys = Options { copy_keys: true, ..options() };
    let runs = run_through(&two, &with_keys).await;
    assert_eq!(runs.iter().map(|ran| ran.written).sum::<usize>(), 1);
    assert!(two.work_book.text_of(&copy).contains("X-PM-ENCRYPT:true"), "{}", two.work_book.text_of(&copy));
}

/// Groups by name: a copy's address is put in the follower's group of its original's group's name, made there first
/// when the follower has none (paid plans only, as Proton allows).
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_in_the_groups_of_its_original_by_name() {
    let two = two(true).await;
    make(&two.main, "Friend", 2).await;
    let group = json!({ "ID": "g-friends", "Name": "Friends", "Path": "Friends", "Color": "#DB60D6", "Type": 2, "Display": 1, "Order": 1, "Sticky": 0, "Notify": 0 });
    for (fake, id) in [(&two.private, "g-friends"), (&two.work, "g-friends-work")] {
        let mut label = group.clone();
        label["ID"] = json!(id);
        Mock::given(method("POST")).and(path("/api/core/v4/labels")).respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Label": label }))).mount(fake.server()).await;
        Mock::given(method("PUT"))
            .and(path("/api/contacts/v4/contacts/emails/label"))
            .respond_with(|request: &wiremock::Request| {
                let asked: Value = request.body_json().expect("JSON");
                let responses: Vec<Value> = asked["ContactEmailIDs"].as_array().expect("addresses").iter().map(|id| json!({ "ID": id, "Response": { "Code": 1000 } })).collect();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
            })
            .mount(fake.server())
            .await;
    }
    two.main.create_contact_group("Friends", "#DB60D6").await.expect("a group");
    let friend = two.main.contacts().await.expect("contacts").into_iter().find(|row| row.name == "Friend 1").expect("Friend 1");
    two.main.add_contacts_to_group(&[friend.id], "g-friends").await.expect("in the group");
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    let runs = run_through(&two, &options()).await;
    assert_eq!(runs.iter().map(|ran| ran.regrouped).sum::<usize>(), 1, "{runs:?}");
    let groups = two.follower.contact_groups().await.expect("Work's groups");
    assert_eq!(groups.iter().map(|group| (group.name.as_str(), group.members)).collect::<Vec<_>>(), [("Friends", 1)]);
    let again = bond::run(&two.main, &two.follower, &options()).await.expect("ran");
    assert_eq!(again.asked(), 0, "{again:?}");
}

/// Waits, up to ten seconds, for `done` to hold.
async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let started = tokio::time::Instant::now();
    while !done().await {
        assert!(started.elapsed() < Duration::from_secs(10), "never came: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The one area (`cera_core::contacts::area`): once Work follows Private and both are open, every read the windows make
/// of Work's contacts leaves its copies out, so each person is Private's card alone (the names, the suggestions, the
/// groups and their members), and a watch of Work's contacts rings for its windows to read again. Work's own contacts
/// still show; with Private closed, the copies show as Work's cards, so no one vanishes; and turned off keeping them,
/// they are ordinary cards again.
#[tokio::test(flavor = "multi_thread")]
async fn the_one_area_shows_each_person_once_and_a_copy_only_where_its_original_cannot_be() {
    use cera_core::card_names::CardNames;
    use cera_core::contacts::area;
    use cera_core::recipients::{SuggestionKind, merge_suggestions};
    let two = two(true).await;
    make(&two.main, "Friend", 3).await;
    let group = json!({ "ID": "g-friends", "Name": "Friends", "Path": "Friends", "Color": "#DB60D6", "Type": 2, "Display": 1, "Order": 1, "Sticky": 0, "Notify": 0 });
    for (fake, id) in [(&two.private, "g-friends"), (&two.work, "g-friends-work")] {
        let mut label = group.clone();
        label["ID"] = json!(id);
        Mock::given(method("POST")).and(path("/api/core/v4/labels")).respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Label": label }))).mount(fake.server()).await;
        Mock::given(method("PUT"))
            .and(path("/api/contacts/v4/contacts/emails/label"))
            .respond_with(|request: &wiremock::Request| {
                let asked: Value = request.body_json().expect("JSON");
                let responses: Vec<Value> = asked["ContactEmailIDs"].as_array().expect("addresses").iter().map(|id| json!({ "ID": id, "Response": { "Code": 1000 } })).collect();
                ResponseTemplate::new(200).set_body_json(json!({ "Code": 1001, "Responses": responses }))
            })
            .mount(fake.server())
            .await;
    }
    two.main.create_contact_group("Friends", "#DB60D6").await.expect("a group");
    let friend = two.main.contacts().await.expect("contacts").into_iter().find(|row| row.name == "Friend 1").expect("Friend 1");
    two.main.add_contacts_to_group(&[friend.id], "g-friends").await.expect("in the group");
    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    run_through(&two, &options()).await;
    // Work's own, added outside Cera after the bond: shown as Work's.
    make(&two.follower, "Colleague", 1).await;
    assert_eq!(names(&two.follower).await, ["Colleague 0", "Friend 0", "Friend 1", "Friend 2"], "before the area is settled, every card");
    let work_group = two.follower.contact_groups().await.expect("groups").into_iter().find(|group| group.name == "Friends").expect("Work's Friends");

    let mut watch = two.follower.watch_contacts().await.expect("a watch");
    let area = area::settle(&[&two.main, &two.follower]).await;
    assert_eq!(area.main_of(WORK), Some(PRIVATE));
    assert!(area.is_main(PRIVATE) && area.main_of(PRIVATE).is_none());
    assert_eq!(two.follower.in_area_of().as_deref(), Some(PRIVATE));
    assert!(tokio::time::timeout(Duration::from_secs(5), watch.next()).await.expect("rang"), "Work's windows read again");

    assert_eq!(names(&two.follower).await, ["Colleague 0"], "Work shows its own alone");
    assert_eq!(names(&two.main).await, ["Friend 0", "Friend 1", "Friend 2"]);
    let card_names = CardNames::read(&[&two.follower, &two.main]).await;
    assert_eq!(card_names.card_name(Some(WORK), "friend1@example.com"), Some("Friend 1"), "Private's card names a person met in Work");
    let suggestions: Vec<_> =
        merge_suggestions(vec![(WORK.to_owned(), two.follower.recipient_suggestions().await.expect("Work's")), (PRIVATE.to_owned(), two.main.recipient_suggestions().await.expect("Private's"))], None);
    let people: Vec<&str> = suggestions.iter().filter(|suggestion| matches!(suggestion.kind, SuggestionKind::Person { .. })).map(|suggestion| suggestion.name.as_str()).collect();
    assert_eq!(people.iter().filter(|name| name.starts_with("Friend 1")).count(), 1, "{people:?}");
    let work_suggests = two.follower.recipient_suggestions().await.expect("Work's");
    assert!(work_suggests.iter().all(|suggestion| !suggestion.name.starts_with("Friend")), "no copy, nor the bond's group: {:?}", work_suggests.iter().map(|s| &s.name).collect::<Vec<_>>());
    assert!(two.follower.contact_groups().await.expect("groups").iter().all(|group| group.name != "Friends"), "the bond's copy of Private's group is Private's");
    assert!(two.follower.contact_group_members(&work_group.id).await.expect("members").is_empty());
    assert_eq!(two.main.contact_groups().await.expect("Private's groups").len(), 1);
    let person = two.follower.person_card("friend1@example.com").await.expect("the card");
    assert!(person.contact.is_none(), "Work holds no card of Friend 1 to open: Private's is the one edited");

    // Private closed: Work's copies are its cards again.
    area::settle(&[&two.follower]).await;
    assert_eq!(names(&two.follower).await.len(), 4);
    // Open again beside it, then turned off keeping the copies: ordinary cards.
    area::settle(&[&two.main, &two.follower]).await;
    assert_eq!(names(&two.follower).await.len(), 1);
    bond::leave(&two.follower, Leave::KeepCopies, &options()).await.expect("left");
    let area = area::settle(&[&two.main, &two.follower]).await;
    assert!(area.is_empty() && two.follower.in_area_of().is_none());
    assert_eq!(names(&two.follower).await.len(), 4);
}

/// The bond's runner (`area::Runner`): started for a follower of the account Save Contacts In chose, it makes the first
/// copy where the record left it, then copies a change in the main account when its contacts ring; for a follower of
/// another account it runs nothing. A bond joined with `cera-dev`'s `only` keeps that limit in its record, so a runner
/// started with none touches only those contacts.
#[tokio::test(flavor = "multi_thread")]
async fn the_runner_copies_at_the_start_and_at_each_change_and_only_for_save_contacts_ins_account() {
    use cera_core::contacts::area::{self, Runner};
    let Two { private: _private, work: _work, private_book: _, work_book, _private_core, work_core: _work_core, main, follower } = two(false).await;
    let (main, follower) = (Arc::new(main), Arc::new(follower));
    make(&main, "Friend", 3).await;
    make(&main, "Other", 2).await;
    let main_backup = bond::back_up(&main, "Private", GAP).await.expect("backed up").file;
    let follower_backup = bond::back_up(&follower, "Work", GAP).await.expect("backed up").file;
    let only = Options { only: Some("Friend".to_owned()), ..options() };
    bond::join(&main, "Private", &follower, "Work", OwnContacts::default(), &[main_backup, follower_backup], &only).await.expect("joined");
    let accounts = [Arc::clone(&main), Arc::clone(&follower)];
    let area = area::settle(&accounts).await;

    let elsewhere = Runner::start(&area, &accounts, Some(WORK), Arc::new(options));
    assert_eq!(elsewhere.running(), 0, "a follower of another account than Save Contacts In's waits for the person");
    let none = Runner::start(&area, &accounts, None, Arc::new(options));
    assert_eq!(none.running(), 0);

    let runner = Runner::start_settling(&area, &accounts, Some(PRIVATE), Arc::new(options), GAP);
    assert_eq!(runner.running(), 1);
    until("the first copy", async || work_book.ids().len() == 3).await;
    let copied: Vec<String> = work_book.ids().iter().map(|id| work_book.text_of(id)).collect();
    assert!(copied.iter().all(|card| card.contains("FN:Friend")), "the record's limit holds with a runner given none: {copied:?}");

    let rows = main.contacts().await.expect("contacts");
    let friend = rows.iter().find(|row| row.name == "Friend 2").expect("Friend 2");
    let shown: ContactFields = main.contact(friend.id).await.expect("the card").into();
    main.update_contact(friend.id, &shown, &ContactFields { name: "Friend 2 Renamed".to_owned(), ..shown.clone() }).await.expect("edited");
    until("the change copied", async || work_book.ids().iter().any(|id| work_book.text_of(id).contains("FN:Friend 2 Renamed"))).await;
    assert_eq!(work_book.ids().len(), 3, "put in place of the copy, never a second");
    drop(runner);
}

/// What Preferences' Sync page reads (`bond::page`), from the stores alone: nothing before two accounts are open; no
/// main account, no drawing; then the follower off with its own contacts counted, copying with its progress line and
/// its arrow, in step, a follower whose copies follow another account than Save Contacts In's now, and copies found
/// again after a turn-off that kept them. The backups are listed with why Restore waits while the account follows.
#[tokio::test(flavor = "multi_thread")]
async fn the_sync_page_reads_where_each_account_stands() {
    use cera_core::contacts::bond::page::{self, Held, State};
    let two = two(false).await;
    let data = two.private.paths().data;
    let held = [Held { account: &two.main, label: "Private" }, Held { account: &two.follower, label: "Work" }];
    let read = async |save_in: Option<&str>| page::read(&held, save_in, &data, &options()).await.expect("the page").between.expect("two accounts");
    let alone = page::read(&held[..1], Some(PRIVATE), &data, &options()).await.expect("the page");
    assert!(alone.between.is_none(), "one account: nothing between accounts");

    make(&two.main, "Friend", 4).await;
    make(&two.follower, "Colleague", 2).await;
    let chosen = read(None).await;
    assert!(chosen.main.is_none() && chosen.drawing().is_none(), "no main account chosen");
    assert_eq!(chosen.followers.len(), 2, "each account may follow until one is chosen");

    let off = read(Some(PRIVATE)).await;
    assert_eq!(off.main.as_ref().map(|main| (main.label.as_str(), main.contacts)), Some(("Private", 4)));
    assert_eq!(off.followers.len(), 1);
    assert!(matches!(off.followers[0].state, State::Off { copies_found: 0 }));
    assert_eq!((off.followers[0].contacts, off.followers[0].own), (2, 2));
    let drawn = off.drawing().expect("a drawing");
    assert_eq!((drawn.followers[0].detail.as_str(), drawn.arrow), ("its own 2 contacts", "nothing moves between them"));
    assert!(off.backups.is_empty());

    let backups = backed_up(&two).await;
    bond::join(&two.main, "Private", &two.follower, "Work", OwnContacts::default(), &backups, &options()).await.expect("joined");
    let listed = read(Some(PRIVATE)).await;
    // Each fake account keeps its own data folder; the app has one for both.
    assert_eq!(listed.backups.len(), 1);
    assert!(listed.backups[0].restore_waits.is_none(), "the main account restores freely: {:?}", listed.backups[0]);
    let work_data = two.work.paths().data;
    let work_page = page::read(&held, Some(PRIVATE), &work_data, &options()).await.expect("the page").between.expect("two accounts");
    assert_eq!(work_page.backups.len(), 1);
    assert_eq!(work_page.backups[0].file.label, "Work");
    assert!(
        work_page.backups[0].restore_waits.as_deref().is_some_and(|words| words.starts_with("Turn off Copy Contacts To for Work first")),
        "Restore waits while Work follows: {:?}",
        work_page.backups[0]
    );
    let copying = listed.followers[0].clone();
    let State::On(on) = &copying.state else { panic!("copying: {copying:?}") };
    assert_eq!(on.phase, Phase::Bringing, "its own two are brought into Private first");
    assert!(on.line.starts_with("Bringing Work's own contacts into Private"), "{}", on.line);
    run_through(&two, &options()).await;
    let step = read(Some(PRIVATE)).await;
    let State::On(on) = &step.followers[0].state else { panic!("in step") };
    assert_eq!((on.phase, on.fraction), (Phase::Following, None));
    assert_eq!(on.line, "In step: 6 contacts");
    let drawn = step.drawing().expect("a drawing");
    assert_eq!((drawn.followers[0].tag, drawn.arrow, drawn.arrow_shown), (Some("copies"), "each change, one way", true));
    assert_eq!(step.main.as_ref().map(|main| main.contacts), Some(6), "Work's two now in Private as well");

    // Save Contacts In moved to Work: Work is the main account, and Private is the one whose copies follow another.
    let another = read(Some(WORK)).await;
    assert_eq!(another.main.as_ref().map(|main| main.label.as_str()), Some("Work"));
    assert_eq!(another.followers.iter().map(|follower| follower.label.as_str()).collect::<Vec<_>>(), ["Private", "Work"], "Work is main and still follows");
    assert!(matches!(another.followers[0].state, State::Off { .. }));
    let State::FollowsAnother { recorded } = &another.followers[1].state else { panic!("follows another: {another:?}") };
    assert_eq!(recorded, "Private");
    assert!(another.followers[1].is_on(), "still bound until turned off");
    assert_eq!(
        another.followers[1].line(another.main.as_ref()),
        "It copies Private's contacts, but it is the main account now. Turn this off to remove or keep the copies"
    );

    bond::leave(&two.follower, Leave::KeepCopies, &options()).await.expect("left");
    let found = read(Some(PRIVATE)).await;
    assert!(matches!(found.followers[0].state, State::Off { copies_found: 6 }), "the copies are known by their IDs: {found:?}");
    assert_eq!(found.followers[0].own, 0);
    assert!(found.followers[0].line(found.main.as_ref()).contains("holds 6 of Cera's copies of Private's contacts already"));
    let work_page = page::read(&held, Some(PRIVATE), &work_data, &options()).await.expect("the page").between.expect("two accounts");
    assert!(work_page.backups.iter().all(|backup| backup.restore_waits.is_none()), "nothing follows: Restore is open again");
}
