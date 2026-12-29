//! Where a message is (`cera_core::locating`) against a fake Proton: the place a message opened from outside a list is
//! read in, from the store alone, and a thread read in no place, which the SDK would refuse.

use std::collections::HashMap;
use std::time::Duration;

use cera_core::actions::Act;
use cera_core::core::OpenAccount;
use cera_core::locating::Located;
use cera_core::places::Kind;
use crate::actions::one_unread_thread;
use crate::common::FakeProton;
use mail_api::services::proton::response_data::{MessageCount, ViewMode};
use mail_common::datatypes::SystemLabelId as _;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::{Label as ApiLabel, LabelId, LabelType as ApiLabelType};

const WAIT: Duration = Duration::from_secs(10);

async fn system_place(account: &OpenAccount, kind: Kind) -> u64 {
    let places = account.places().await.expect("the places");
    places.system.iter().find(|place| place.kind == kind).expect("the place").id
}

async fn requests(fake: &FakeProton) -> usize {
    fake.server().received_requests().await.expect("requests are recorded").len()
}

/// An account with a folder, Work, holding one message, and one message in the Inbox; conversations when `threads`.
async fn with_a_folder(threads: bool) -> FakeProton {
    let mut labels = HashMap::new();
    labels.insert(
        ApiLabelType::Folder,
        vec![ApiLabel {
            id: LabelId::from("f-work"),
            name: "Work".to_owned(),
            color: "#179FD9".to_owned(),
            label_type: ApiLabelType::Folder,
            ..ApiLabel::test_default()
        }],
    );
    let mut settings = message_body_test_params().mail_settings.expect("mail settings");
    if threads {
        settings.view_mode = ViewMode::Conversations;
    }
    let params = Params {
        labels,
        mail_settings: Some(settings),
        message_count: vec![
            MessageCount { label_id: LabelId::inbox(), total: 1, unread: 1 },
            MessageCount { label_id: LabelId::from("f-work"), total: 1, unread: 1 },
        ],
        ..message_body_test_params()
    };
    let fake = FakeProton::with(params).await;
    let mut in_work = message_body_test_message_simple().metadata;
    in_work.label_ids = vec![LabelId::from("f-work"), LabelId::all_mail()];
    in_work.subject = "In Work".to_owned();
    in_work.unread = true;
    fake.proton.mock_get_messages().given_label_id(&LabelId::from("f-work")).respond_with(vec![in_work]).await;
    let mut in_inbox = message_body_test_message_simple().metadata;
    in_inbox.id = "m-inbox".into();
    in_inbox.conversation_id = "c-inbox".into();
    in_inbox.label_ids = vec![LabelId::inbox(), LabelId::all_mail()];
    in_inbox.subject = "In the Inbox".to_owned();
    in_inbox.unread = true;
    fake.proton.mock_get_messages().given_label_id(&LabelId::inbox()).respond_with(vec![in_inbox]).await;
    fake
}

/// A message is read in the folder it is in, the Inbox or one of the person's, and a list of it shows it as itself
/// where the account reads messages; the store answers, and Proton is asked nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_located_in_its_folder_from_the_store() {
    let fake = with_a_folder(false).await;
    let (_core, account) = fake.sign_in().await;
    let work = account.places().await.expect("the places").folders.remove(0).id;
    let in_work = account.messages(work, 10, WAIT).await.expect("Work's messages").remove(0).id;
    let in_inbox = account.inbox(10, WAIT).await.expect("the inbox").remove(0).id;
    let inbox = system_place(&account, Kind::Inbox).await;
    let before = requests(&fake).await;

    assert_eq!(account.locate(in_work).await.expect("the store"), Some(Located { place: work, row: in_work, conversation: false }));
    assert_eq!(account.locate(in_inbox).await.expect("the store"), Some(Located { place: inbox, row: in_inbox, conversation: false }));
    assert_eq!(account.place_of(in_work, false).await.expect("the store"), work);
    assert_eq!(requests(&fake).await, before, "located from the store alone");
}

/// Where the account reads conversations, the row a list shows is the message's conversation, in the folder the
/// message is in.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_of_a_conversation_is_located_as_its_conversation() {
    let fake = with_a_folder(true).await;
    let (_core, account) = fake.sign_in().await;
    let in_inbox = account.inbox(10, WAIT).await.expect("the inbox").remove(0).id;
    let thread = account.conversation_of(in_inbox).await.expect("the store").expect("a conversation");
    let inbox = system_place(&account, Kind::Inbox).await;

    assert_eq!(account.locate(in_inbox).await.expect("the store"), Some(Located { place: inbox, row: thread, conversation: true }));
}

/// A conversation opened from no place, or a message the store no longer has, is read in All Mail, where all of it
/// is; a message gone has no place to open.
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_or_a_message_gone_is_read_in_all_mail() {
    let fake = with_a_folder(false).await;
    let (_core, account) = fake.sign_in().await;
    let inbox = system_place(&account, Kind::Inbox).await;

    // Proton's whole All Mail, as the conversation pane reads a conversation; the sidebar's may be Almost All Mail.
    let all_mail = account.place_of(4242, true).await.expect("the store");
    assert!(all_mail != 0 && all_mail != inbox, "a real place, not the Inbox: {all_mail}");
    assert_eq!(account.place_of(987_654, false).await.expect("the store"), all_mail);
    assert_eq!(account.locate(987_654).await.expect("the store"), None);
}

/// A thread read in no place (a search's row, before every caller named one) reaches Proton, read in All Mail: the
/// SDK would queue it, refuse it ("Label with local id 0 does not have remote id") and put it back unread.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_read_in_no_place_is_read_in_all_mail() {
    let (fake, thread) = one_unread_thread().await;
    fake.proton.mock_mark_conversation_read(vec![thread.id.clone()], vec![]).await;
    let (_core, account) = fake.sign_in().await;
    let threads = account.threads(10, WAIT).await.expect("the threads");

    account.act_on_threads(Act::Read, 0, &[threads[0].id]).await.expect("read").done(WAIT).await.expect("Proton has it");
    let inbox = system_place(&account, Kind::Inbox).await;
    let unread = account.places().await.expect("the places").system.into_iter().find(|place| place.id == inbox).expect("the inbox").count;
    assert_eq!(unread, 0, "read, not put back");
}
