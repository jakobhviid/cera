//! An account's places (`cera_core::places`) against a fake Proton: the sidebar's folders and labels with their
//! counts, and the messages in one.


use std::collections::HashMap;
use std::time::Duration;

use cera_core::places::{Kind, Place};
use crate::common::FakeProton;
use mail_api::services::proton::response_data::MessageCount;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::{Label as ApiLabel, LabelId, LabelType as ApiLabelType};
use mail_common::datatypes::SystemLabelId as _;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);

pub(crate) fn label(id: &str, name: &str, kind: ApiLabelType, color: &str, parent: Option<&str>) -> ApiLabel {
    ApiLabel {
        id: LabelId::from(id),
        name: name.to_owned(),
        color: color.to_owned(),
        label_type: kind,
        parent_id: parent.map(LabelId::from),
        ..ApiLabel::test_default()
    }
}

fn count(id: LabelId, total: u64, unread: u64) -> MessageCount {
    MessageCount { label_id: id, total, unread }
}

/// An account with a folder inside a folder, and a label, each with mail.
pub(crate) fn with_places() -> Params {
    let mut labels = HashMap::new();
    labels.insert(
        ApiLabelType::Folder,
        vec![
            label("f-work", "Work", ApiLabelType::Folder, "#aa0000", None),
            label("f-clients", "Clients", ApiLabelType::Folder, "#0000aa", Some("f-work")),
        ],
    );
    labels.insert(ApiLabelType::Label, vec![label("l-later", "Later", ApiLabelType::Label, "#00aa00", None)]);
    let mut settings = message_body_test_params().mail_settings.expect("mail settings");
    settings.enable_folder_color = true;
    settings.inherit_parent_folder_color = true;
    Params {
        labels,
        mail_settings: Some(settings),
        message_count: vec![
            count(LabelId::inbox(), 3, 2),
            count(LabelId::from("f-work"), 1, 1),
            count(LabelId::from("f-clients"), 1, 0),
            count(LabelId::from("l-later"), 2, 2),
        ],
        ..message_body_test_params()
    }
}

fn names(places: &[Place]) -> Vec<&str> {
    places.iter().map(|place| place.name.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn places_list_the_folders_and_labels_with_their_counts() {
    let fake = FakeProton::with(with_places()).await;
    let (_core, account) = fake.sign_in().await;

    let places = account.places().await.expect("the places");
    let inbox = places.system.iter().find(|place| place.kind == Kind::Inbox).expect("an inbox");
    assert_eq!(inbox.count, 2);
    assert!(places.system.iter().any(|place| place.kind == Kind::Trash));

    assert_eq!(names(&places.folders), ["Work"]);
    let work = &places.folders[0];
    assert_eq!((work.kind, work.count, work.color.as_deref()), (Kind::Folder, 1, Some("#aa0000")));
    assert_eq!(names(&work.children), ["Clients"]);
    // The person lets folders inherit their parent's colour.
    assert_eq!(work.children[0].color.as_deref(), Some("#aa0000"));

    assert_eq!(names(&places.labels), ["Later"]);
    assert_eq!((places.labels[0].kind, places.labels[0].count), (Kind::Label, 2));
}

/// Triage finds where it moves mail, and what the list's place is, from the store alone.
#[tokio::test(flavor = "multi_thread")]
async fn triage_finds_the_system_places_and_a_places_kind() {
    let fake = FakeProton::with(with_places()).await;
    let (_core, account) = fake.sign_in().await;
    let places = account.places().await.expect("the places");
    for kind in [Kind::Inbox, Kind::Archive, Kind::Spam, Kind::Trash] {
        let id = account.system_place(kind).await.expect("the store").expect("the place");
        assert_eq!(account.kind_of(id).await.expect("the store"), Some(kind));
    }
    assert_eq!(account.system_place(Kind::Sent).await.expect("the store"), None, "not a place triage moves to");
    let clients = places.folders[0].children[0].id;
    assert_eq!(account.kind_of(clients).await.expect("the store"), Some(Kind::Folder));
    assert_eq!(account.kind_of(places.labels[0].id).await.expect("the store"), Some(Kind::Label));
    assert_eq!(account.kind_of(999_999).await.expect("the store"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_lists_its_own_messages() {
    let fake = FakeProton::with(with_places()).await;
    let mut message = message_body_test_message_simple().metadata;
    message.label_ids = vec![LabelId::from("f-work")];
    message.subject = "In Work".to_owned();
    fake.proton.mock_get_messages().given_label_id(&LabelId::from("f-work")).respond_with(vec![message]).await;
    let (_core, account) = fake.sign_in().await;

    let work = account.places().await.expect("the places").folders.remove(0);
    let rows = account.messages(work.id, 10, WAIT).await.expect("the messages");
    assert_eq!(rows.iter().map(|row| row.subject.as_str()).collect::<Vec<_>>(), ["In Work"]);
}

/// Proton answers a new or changed place with the place as it keeps it.
pub(crate) fn answer(label: &ApiLabel) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000, "Label": label }))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_made_renamed_and_deleted() {
    let fake = FakeProton::with(with_places()).await;
    let made = label("f-new", "Receipts", ApiLabelType::Folder, "#179FD9", None);
    let renamed = label("f-new", "Bills", ApiLabelType::Folder, "#179FD9", None);
    for (verb, at, answer) in [
        ("POST", "/api/core/v4/labels".to_owned(), answer(&made)),
        ("PUT", "/api/core/v4/labels/f-new".to_owned(), answer(&renamed)),
        ("DELETE", "/api/core/v4/labels/f-new".to_owned(), ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000 }))),
    ] {
        Mock::given(method(verb)).and(path(at)).respond_with(answer).expect(1).mount(fake.server()).await;
    }
    let (_core, account) = fake.sign_in().await;

    assert!(account.create_folder("Wrong", "#123456", None, true).await.is_err(), "only Proton's colours");

    let created = account.create_folder("Receipts", "#179fd9", None, true).await.expect("made");
    created.pending.done(WAIT).await.expect("Proton has it");
    let folders = account.places().await.expect("the places").folders;
    let receipts = folders.iter().find(|place| place.name == "Receipts").expect("listed");
    assert_eq!(receipts.id, created.id);

    account.edit_folder(created.id, "Bills", "#179FD9", None, true).await.expect("renamed").done(WAIT).await.expect("Proton has it");
    assert!(names(&account.places().await.expect("the places").folders).contains(&"Bills"));

    account.delete_place(created.id).await.expect("deleted").done(WAIT).await.expect("Proton has it");
    assert_eq!(names(&account.places().await.expect("the places").folders), ["Work"]);
}

/// A sidebar's watch rings when a place is made, so it can read the places again.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_place_rings_the_sidebars_watch() {
    let fake = FakeProton::with(with_places()).await;
    let made = label("f-new", "Receipts", ApiLabelType::Folder, "#179FD9", None);
    Mock::given(method("POST")).and(path("/api/core/v4/labels")).respond_with(answer(&made)).mount(fake.server()).await;
    let (_core, account) = fake.sign_in().await;
    let mut watch = account.watch_places().await.expect("the watch");

    account.create_folder("Receipts", "#179fd9", None, true).await.expect("made");
    tokio::time::timeout(WAIT, watch.next()).await.expect("the watch rings");
    assert!(names(&account.places().await.expect("the places").folders).contains(&"Receipts"));
}

/// Rename and Colour change one thing of a folder or label and leave the rest as it was: its place among the folders
/// and its notifications for a folder, its colour for a rename, its name for a colour.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_is_renamed_and_recoloured_keeping_the_rest() {
    // One label in a colour of Proton's palette, one folder in a colour that is not (as with_places has it).
    let mut params = with_places();
    params.labels.get_mut(&ApiLabelType::Label).expect("labels").push(label("l-blue", "Blue", ApiLabelType::Label, "#179FD9", None));
    let fake = FakeProton::with(params).await;
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let both = [("f-clients", "Clients", ApiLabelType::Folder, "#0000aa", Some("f-work")), ("l-blue", "Blue", ApiLabelType::Label, "#179FD9", None)];
    for (id, name, kind, colour, parent) in both {
        let kept = std::sync::Arc::clone(&seen);
        let answered = label(id, name, kind, colour, parent);
        Mock::given(method("PUT"))
            .and(path(format!("/api/core/v4/labels/{id}")))
            .respond_with(move |request: &wiremock::Request| {
                kept.lock().expect("lock").push(serde_json::from_slice(&request.body).expect("json"));
                answer(&answered)
            })
            .mount(fake.server())
            .await;
    }
    let (_core, account) = fake.sign_in().await;
    let places = account.places().await.expect("the places");
    let clients = places.folders[0].children[0].id;
    let later = places.labels.iter().find(|place| place.name == "Blue").expect("the blue label").id;

    assert!(account.rename_place(clients, "  ").await.is_err(), "a name is needed");
    assert!(account.recolour_place(clients, "#123456").await.is_err(), "only Proton's colours");
    assert!(account.rename_place(999_999, "Nope").await.is_err(), "a place the account lacks");
    let system = places.system[0].id;
    assert!(account.rename_place(system, "Nope").await.is_err(), "a system place is not the person's");

    account.rename_place(clients, " Customers ").await.expect("renamed").done(WAIT).await.expect("Proton has it");
    account.recolour_place(clients, "#179fd9").await.expect("recoloured").done(WAIT).await.expect("Proton has it");
    account.rename_place(later, "Someday").await.expect("renamed").done(WAIT).await.expect("Proton has it");
    account.recolour_place(later, "#179fd9").await.expect("recoloured").done(WAIT).await.expect("Proton has it");

    let seen = seen.lock().expect("lock").clone();
    assert_eq!(seen.len(), 4, "one request each");
    let field = |at: usize, name: &str| seen[at].get(name).cloned().unwrap_or(serde_json::Value::Null);
    assert_eq!(field(0, "Name"), "Customers");
    let nearest = cera_core::places::nearest_colour("#0000aa");
    assert_eq!(field(0, "Color"), nearest.as_str(), "the rename keeps the colour, or the palette's nearest to it");
    assert_eq!(field(0, "ParentID"), "f-work", "and the folder inside its parent");
    assert_eq!(field(1, "Name"), "Clients", "the colour keeps the name");
    assert_eq!(field(1, "Color"), "#179FD9");
    assert_eq!(field(1, "ParentID"), "f-work");
    assert_eq!(field(2, "Name"), "Someday");
    assert_eq!(field(2, "Color"), "#179FD9", "a colour of the palette is kept as it is");
    assert_eq!(field(3, "Color"), "#179FD9");
}
