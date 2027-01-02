//! Recent Mail and Upcoming Events (`cera_core::person_lists`) against a fake Proton: which mail a person's lists hold
//! (the newest conversations with any of their addresses, in every account, never a draft, Trash or Spam), and that
//! reading them asks Proton nothing.

use std::sync::Arc;
use std::time::Duration;

use cera_core::person_lists::{self, Lists};
use cera_wire::messages::Route;
use jiff::Zoned;
use mail_api::services::proton::common::ConversationId;
use mail_api::services::proton::response_data::{MessageCount, MessageFlags, MessageMetadata, MessageRecipient};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::message_body_test_params;
use mail_core_api::services::proton::LabelId;

use crate::common::FakeProton;
use crate::senders::{checked, inbox_message};

const WAIT: Duration = Duration::from_secs(10);

/// A message in conversation `conversation` from `from`, at `time`, with the subject `subject`.
pub(crate) fn mail(id: &str, conversation: &str, from: &str, time: u64, subject: &str) -> MessageMetadata {
    let mut message = inbox_message(id, from, time, checked());
    message.conversation_id = ConversationId::from(conversation.to_owned());
    message.subject = subject.to_owned();
    message
}

/// A message the account wrote to `to`.
pub(crate) fn wrote(id: &str, conversation: &str, to: &[&str], time: u64, subject: &str) -> MessageMetadata {
    let mut message = mail(id, conversation, "me@example.com", time, subject);
    message.flags = MessageFlags::SENT;
    message.label_ids = vec![LabelId::inbox(), LabelId::all_sent()];
    message.to_list = to.iter().map(|address| MessageRecipient { address: (*address).into(), ..MessageRecipient::default() }).collect();
    message
}

/// A fake Proton whose inbox answers `messages` (all kept in the store by the list's first read).
pub(crate) async fn with_mail(mut messages: Vec<MessageMetadata>) -> FakeProton {
    // Proton answers newest first, and the SDK pages by the oldest it has seen.
    messages.sort_by_key(|message| std::cmp::Reverse(message.time));
    let in_inbox = messages.len() as u64;
    let params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total: in_inbox, unread: 0 }],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake
}

pub(crate) fn now() -> Zoned {
    Zoned::now()
}

pub(crate) fn clock(at: &Zoned) -> String {
    at.strftime("%H:%M").to_string()
}

fn ann() -> Vec<String> {
    vec!["ann@example.org".to_owned()]
}

fn subjects(lists: &Lists) -> Vec<&str> {
    lists.mail.iter().map(|line| line.title.as_str()).collect()
}

/// Labels the account for the lists the way a window does.
pub(crate) fn labelled(user: &str, label: Option<&str>, account: &Arc<cera_core::core::OpenAccount>) -> (String, Option<String>, Arc<cera_core::core::OpenAccount>) {
    (user.to_owned(), label.map(str::to_owned), Arc::clone(account))
}

/// The three newest conversations with the person, each once at its newest message: mail from them and mail the
/// account wrote to them; not a conversation with someone else, and not mail in Trash or Spam.
#[tokio::test(flavor = "multi_thread")]
async fn recent_mail_is_the_three_newest_conversations_with_the_person() {
    let mut trashed = mail("m-trash", "c-trash", "ann@example.org", 1_700_000_900, "In the bin");
    // The fake answers every message as the inbox's list; the labels are what the store keeps of each.
    trashed.label_ids = vec![LabelId::inbox(), LabelId::trash(), LabelId::all_mail()];
    let mut junk = mail("m-spam", "c-spam", "ann@example.org", 1_700_000_800, "Win a prize");
    junk.label_ids = vec![LabelId::inbox(), LabelId::spam(), LabelId::all_mail()];
    let fake = with_mail(vec![
        mail("m-old", "c-old", "ann@example.org", 1_700_000_050, "The oldest"),
        mail("m-a1", "c-a", "ann@example.org", 1_700_000_100, "Budget"),
        mail("m-a2", "c-a", "Ann@Example.org", 1_700_000_200, "Re: Budget"),
        mail("m-b", "c-b", "bob@example.org", 1_700_000_250, "Not with Ann"),
        mail("m-c", "c-c", "ann.work@example.org", 1_700_000_300, "From her other address"),
        wrote("m-d", "c-d", &["ann@example.org", "bob@example.org"], 1_700_000_400, "Lunch?"),
        wrote("m-e", "c-e", &["bob@example.org"], 1_700_000_450, "Only Bob"),
        trashed,
        junk,
    ])
    .await;
    let (_core, account) = fake.sign_in().await;
    let rows = account.inbox(9, WAIT).await.expect("the inbox, kept");
    let account = Arc::new(account);
    let accounts = [labelled("u1", None, &account)];

    let one_address = person_lists::read(&accounts, &ann(), &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert_eq!(subjects(&one_address), ["Lunch?", "Re: Budget", "The oldest"], "her other address is not hers unless a card says so; a conversation once, at its newest");

    let both = vec!["ann@example.org".to_owned(), "ann.work@example.org".to_owned()];
    let lists = person_lists::read(&accounts, &both, &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert_eq!(subjects(&lists), ["Lunch?", "From her other address", "Re: Budget"], "newest first, three of them");
    assert_eq!(lists.mail[0].route, Route::Message { account: "u1".into(), id: rows.iter().find(|row| row.subject == "Lunch?").expect("the message").id });
    assert!(lists.mail[0].detail.starts_with("You \u{b7} "), "the account wrote it: {}", lists.mail[0].detail);
    assert!(lists.mail[1].detail.starts_with("ann.work@example.org \u{b7} "), "a sender with no name shows the address: {}", lists.mail[1].detail);
}

/// Two accounts: each is read on its own and the lists are merged by time; a line names its account.
#[tokio::test(flavor = "multi_thread")]
async fn both_accounts_are_read_and_merged_by_time() {
    let work = with_mail(vec![mail("w-1", "cw-1", "ann@example.org", 1_700_000_100, "Work, older"), mail("w-2", "cw-2", "ann@example.org", 1_700_000_300, "Work, newest")]).await;
    let home = with_mail(vec![mail("h-1", "ch-1", "ann@example.org", 1_700_000_200, "Home, middle")]).await;
    let (_core_w, w) = work.sign_in().await;
    let (_core_h, h) = home.sign_in().await;
    w.inbox(2, WAIT).await.expect("work's inbox");
    h.inbox(1, WAIT).await.expect("home's inbox");
    let (w, h) = (Arc::new(w), Arc::new(h));
    let accounts = [labelled("work", Some("Work"), &w), labelled("home", Some("Home"), &h)];

    let lists = person_lists::read(&accounts, &ann(), &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert_eq!(subjects(&lists), ["Work, newest", "Home, middle", "Work, older"]);
    let owners: Vec<&str> = lists
        .mail
        .iter()
        .map(|line| match &line.route {
            Route::Message { account, .. } => account.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(owners, ["work", "home", "work"]);
}

/// A person who is a contact has every address of the card: the seed, and the other addresses of a card that holds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_contacts_other_addresses_are_the_persons_too() {
    use serde_json::{Value, json};
    let mut params = Params {
        message_count: vec![MessageCount { label_id: LabelId::inbox(), total: 1, unread: 0 }],
        ..message_body_test_params()
    };
    let contact = json!([{ "ID": "c-0", "Name": "Ann Berg", "UID": "u-0", "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] }]);
    let email = |n: u32, address: &str| {
        json!({ "ID": format!("e-{n}"), "ContactID": "c-0", "Email": address, "CanonicalEmail": address, "Name": "Ann Berg", "Type": [],
            "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": n })
    };
    let emails = Value::Array(vec![email(1, "ann@example.org"), email(2, "ann.work@example.org")]);
    params.contacts = serde_json::from_value(contact).expect("contacts");
    params.emails = serde_json::from_value(emails).expect("emails");
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![mail("m-c", "c-c", "ann.work@example.org", 1_700_000_300, "From her work address")]).await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(50, WAIT).await.expect("the inbox, kept");
    let account = Arc::new(account);
    let accounts = [labelled("u1", None, &account)];

    let addresses = person_lists::addresses_of(&accounts, &["Ann@Example.org".to_owned()]).await;
    assert_eq!(addresses, ["ann@example.org", "ann.work@example.org"], "the seed, then the card's others, each once, in lowercase");
    let lists = person_lists::read(&accounts, &["ann@example.org".to_owned()], &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert_eq!(subjects(&lists), ["From her work address"], "mail from her other address is hers, since her card says so");
    let stranger = person_lists::addresses_of(&accounts, &["bob@example.org".to_owned()]).await;
    assert_eq!(stranger, ["bob@example.org"], "no card, no more addresses");
}

/// Nothing held, nothing shown: the lists are empty, not an error.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_nothing_is_held_of_has_empty_lists() {
    let fake = with_mail(vec![mail("m-b", "c-b", "bob@example.org", 1_700_000_250, "Not with Ann")]).await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(50, WAIT).await.expect("the inbox, kept");
    let account = Arc::new(account);
    let lists = person_lists::read(&[labelled("u1", None, &account)], &ann(), &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert_eq!(lists, Lists::default());
    let [mail, events] = lists.sections(false);
    assert_eq!((mail.lines.len(), events.lines.len()), (0, 0));
}

/// The lists are read again when the store changes: a watch rings when mail reaches the store, the read after it holds
/// the mail, and a store that does not change does not ring. The watch asks Proton nothing of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_store_rings_the_watch_and_the_next_read_has_it() {
    let fake = with_mail(vec![mail("m-1", "c-1", "ann@example.org", 1_700_000_100, "Budget")]).await;
    let (_core, account) = fake.sign_in().await;
    let account = Arc::new(account);
    let accounts = [labelled("u1", None, &account)];
    let mut watch = person_lists::watch(&accounts);
    // Let the watch take its place in the store before the store changes.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(person_lists::read(&accounts, &ann(), &now(), &clock, &cera_calendar::view::DateNames::default()).await, Lists::default(), "nothing held yet");

    account.inbox(1, WAIT).await.expect("the inbox, kept");
    assert!(tokio::time::timeout(WAIT, watch.next()).await.expect("the store rang"), "a watch that is still open");
    let lists = person_lists::read(&accounts, &ann(), &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert_eq!(subjects(&lists), ["Budget"]);

    // Nothing changes: the watch stays quiet (a read is not a change).
    while tokio::time::timeout(Duration::from_secs(2), watch.next()).await.is_ok() {}
    person_lists::read(&accounts, &ann(), &now(), &clock, &cera_calendar::view::DateNames::default()).await;
    assert!(tokio::time::timeout(Duration::from_secs(2), watch.next()).await.is_err(), "reading the lists does not ring the watch");
}

/// A file on a message: its ID at Proton, its name, and whether it is an attachment (else a picture in the text).
fn with_files(mut message: MessageMetadata, files: &[(&str, &str, bool)]) -> MessageMetadata {
    use mail_api::services::proton::prelude::{AttachmentId, AttachmentMetadata, Disposition};
    message.attachments_metadata = files
        .iter()
        .map(|(id, name, attached)| AttachmentMetadata {
            id: AttachmentId::from(*id),
            size: 61,
            name: (*name).to_owned(),
            mime_type: if name.ends_with(".pdf") { "application/pdf" } else { "image/png" }.into(),
            disposition: if *attached { Disposition::Attachment } else { Disposition::Inline },
        })
        .collect();
    message.num_attachments = u32::try_from(files.len()).unwrap_or(u32::MAX);
    message
}

/// Seconds `days` ago.
fn days_ago(days: u64) -> u64 {
    u64::try_from(jiff::Timestamp::now().as_second()).unwrap_or_default() - days * 86_400
}

/// A fake Proton whose inbox answers `messages` and whose contacts are `contacts` (a name and its addresses), all kept
/// in the store by the inbox's first read and the contacts' fill.
pub(crate) async fn with_mail_and_contacts(mut messages: Vec<MessageMetadata>, contacts: &[(&str, &[&str])]) -> FakeProton {
    use serde_json::{Value, json};
    messages.sort_by_key(|message| std::cmp::Reverse(message.time));
    let mut params = Params { message_count: vec![MessageCount { label_id: LabelId::inbox(), total: messages.len() as u64, unread: 0 }], ..message_body_test_params() };
    let mut cards = Vec::new();
    let mut emails = Vec::new();
    for (n, (name, addresses)) in contacts.iter().enumerate() {
        cards.push(json!({ "ID": format!("c-{n}"), "Name": name, "UID": format!("u-{n}"), "Size": 100, "CreateTime": 1, "ModifyTime": 1, "LabelIDs": [] }));
        for (k, address) in addresses.iter().enumerate() {
            emails.push(json!({ "ID": format!("e-{n}-{k}"), "ContactID": format!("c-{n}"), "Email": address, "CanonicalEmail": address, "Name": name, "Type": [],
                "Defaults": 1, "IsProton": 0, "LabelIDs": [], "LastUsedTime": 0, "Order": k }));
        }
    }
    params.contacts = serde_json::from_value(Value::Array(cards)).expect("contacts");
    params.emails = serde_json::from_value(Value::Array(emails)).expect("emails");
    let fake = FakeProton::with(params).await;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(messages).await;
    fake
}

/// The mail and contacts of [`the_card_shows_a_persons_history_from_the_store`]: Ann at Acme with two files and three
/// threads, Bob at Acme on two of them, Carl (no contact) on two, and the account's own card.
pub(crate) async fn history_fake() -> FakeProton {
    let mut to_both = mail("m-1", "c-1", "ann@acme.example", days_ago(30), "The plan");
    to_both.to_list = vec![MessageRecipient { address: "rust_test@proton.ch".into(), ..MessageRecipient::default() }, MessageRecipient { address: "bob@acme.example".into(), ..MessageRecipient::default() }];
    let mut with_carl = mail("m-2", "c-2", "ann@acme.example", days_ago(20), "Photos");
    with_carl.cc_list = vec![MessageRecipient { address: "bob@acme.example".into(), ..MessageRecipient::default() }, MessageRecipient { address: "carl@elsewhere.example".into(), ..MessageRecipient::default() }];
    let mut to_ann = wrote("m-3", "c-3", &["ann@acme.example"], days_ago(10), "Thanks");
    to_ann.cc_list = vec![MessageRecipient { address: "carl@elsewhere.example".into(), ..MessageRecipient::default() }];
    let mut old = mail("m-4", "c-4", "ann@acme.example", days_ago(400), "Long ago");
    old.cc_list = vec![MessageRecipient { address: "dan@elsewhere.example".into(), ..MessageRecipient::default() }];
    let mut old_too = mail("m-5", "c-5", "ann@acme.example", days_ago(500), "Longer ago");
    old_too.cc_list = old.cc_list.clone();
    with_mail_and_contacts(
        vec![
            with_files(to_both, &[("a-1", "plan.pdf", true), ("a-2", "logo.png", false)]),
            with_files(with_carl, &[("a-3", "photo.png", true)]),
            to_ann,
            old,
            old_too,
        ],
        &[("Ann Berg", &["ann@acme.example"]), ("Bob Smith", &["bob@acme.example"]), ("Rust Test", &["rust_test@proton.ch"])],
    )
    .await
}

/// A person's history on the card, from the store alone: Files From Them (attachments, newest first, not a picture in
/// the text), Often Interacting With (two or more threads in the past year, the account's own address never counted, a
/// contact by name), Also at Their Organisation; and the account's own card, My Card, shows none of it.
#[tokio::test(flavor = "multi_thread")]
async fn the_card_shows_a_persons_history_from_the_store() {
    let fake = history_fake().await;
    let (_core, account) = fake.sign_in().await;
    account.inbox(5, WAIT).await.expect("the inbox, kept");
    account.contacts().await.expect("the contacts");
    let account = Arc::new(account);
    let accounts = [labelled("u1", None, &account)];
    let names = cera_calendar::view::DateNames::default();

    let lists = person_lists::read_card(&accounts, &["ann@acme.example".to_owned()], &now(), &clock, &names).await;
    assert!(!lists.mine);
    let files: Vec<&str> = lists.files.iter().map(|line| line.title.as_str()).collect();
    assert_eq!(files, ["photo.png", "plan.pdf"], "newest first, the logo in the text left out");
    assert!(lists.files[0].detail.starts_with("Photos \u{b7} "), "{}", lists.files[0].detail);
    assert!(matches!(lists.files[1].route, Route::Message { .. }));
    let often: Vec<(&str, &str)> = lists.often.iter().map(|person| (person.name.as_str(), person.after)).collect();
    assert_eq!(often, [("carl@elsewhere.example", " and "), ("Bob Smith", "")], "two each, the most recent first; the account and Dan (over a year ago) not");
    assert!(matches!(&lists.often[1].route, Route::ShowContact { edit: false, .. }));
    assert_eq!(lists.organisation.as_ref().map(|organisation| (organisation.words.as_str(), organisation.find.as_str())), Some(("1 other contact at acme.example", "@acme.example")));
    assert!(lists.past.is_empty(), "no calendars held: no recent events");
    assert_eq!(lists.more()[0].empty, person_lists::NO_PAST);

    let pane = person_lists::read(&accounts, &["ann@acme.example".to_owned()], &now(), &clock, &names).await;
    assert!(pane.files.is_empty() && pane.often.is_empty() && pane.organisation.is_none(), "the pane reads the two lists alone");
    assert_eq!(pane.mail.len(), 3);

    let mine = person_lists::read_card(&accounts, &["rust_test@proton.ch".to_owned()], &now(), &clock, &names).await;
    assert_eq!(mine, Lists { mine: true, ..Lists::default() }, "My Card has no history");
}
