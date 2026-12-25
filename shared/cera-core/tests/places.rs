//! An account's places (`cera_core::places`) against a fake Proton: the sidebar's folders and labels with their
//! counts, and the messages in one.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use cera_core::places::{Kind, Place};
use common::FakeProton;
use mail_api::services::proton::response_data::MessageCount;
use mail_common::test_utils::init::Params;
use mail_common::test_utils::message_body::{message_body_test_message_simple, message_body_test_params};
use mail_core_api::services::proton::{Label as ApiLabel, LabelId, LabelType as ApiLabelType};
use mail_common::datatypes::SystemLabelId as _;

const WAIT: Duration = Duration::from_secs(10);

fn label(id: &str, name: &str, kind: ApiLabelType, color: &str, parent: Option<&str>) -> ApiLabel {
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
fn with_places() -> Params {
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
