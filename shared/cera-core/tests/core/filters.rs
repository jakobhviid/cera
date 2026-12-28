//! An account's mail rules at Proton against a fake Proton: its filters (`cera_core::filters`), its auto-reply
//! (`cera_core::settings`) and its folders put inside one another (`cera_core::places`), each asked as Proton's web app
//! asks it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::filters::sieve::{self, Actions, Comparator, Condition, Field, Operator, Simple};
use cera_core::filters::{Filter, FilterRefusal};
use cera_core::mail::MailError;
use cera_core::settings::{AutoReply, Repeat, Schedule};
use cera_core::states::Notice;
use crate::common::FakeProton;
use mail_common::test_utils::message_body::message_body_test_params;
use serde_json::{Value, json};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, Request, ResponseTemplate};

const WAIT: Duration = Duration::from_secs(10);

/// A simple filter that moves a sender's mail to the archive.
pub(crate) fn newsletters() -> Simple {
    Simple {
        operator: Operator::All,
        conditions: vec![Condition { field: Field::Sender, comparator: Comparator::Is, values: vec!["news@example.com".into()] }],
        actions: Actions { file_into: vec!["archive".into()], ..Actions::default() },
    }
}

/// A filter as Proton keeps it.
pub(crate) fn kept(id: &str, name: &str, status: u8, priority: i64, simple: Option<&Simple>) -> Value {
    let tree = simple.map_or_else(
        || json!([{ "List": ["fileinto"], "Type": "Require" }, { "Type": "Discard" }]),
        |simple| Value::from(sieve::to_tree(simple, sieve::V2)),
    );
    json!({ "ID": id, "Name": name, "Status": status, "Priority": priority, "Version": 2, "Sieve": "require \"fileinto\";\n", "Tree": tree })
}

/// A fake Proton's filters: listed, made, changed, turned on and off, ordered and deleted as Proton answers, each
/// request's body kept.
pub(crate) struct Filters {
    pub bodies: Arc<Mutex<Vec<(String, String, Value)>>>,
}

pub(crate) async fn mount_filters(fake: &FakeProton, start: Vec<Value>) -> Filters {
    let list = Arc::new(Mutex::new(start));
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let (listed, seen) = (Arc::clone(&list), Arc::clone(&bodies));
    Mock::given(path_regex(r"^/api/mail/v4/filters.*$"))
        .respond_with(move |request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let at = request.url.path().trim_start_matches("/api/mail/v4/filters").to_owned();
            seen.lock().expect("lock").push((request.method.to_string(), at.clone(), body.clone()));
            let mut list = listed.lock().expect("lock");
            let one = |filter: &Value| ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Filter": filter }));
            match (request.method.as_str(), at.as_str()) {
                ("GET", "") => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Filters": *list })),
                ("PUT", "/check") => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Issues": [] })),
                ("POST", "") => {
                    let made = json!({
                        "ID": format!("made-{}", list.len()), "Name": body["Name"], "Status": body["Status"], "Priority": list.len(),
                        "Version": body["Version"], "Sieve": body.get("Sieve").cloned().unwrap_or(json!("")),
                        "Tree": body.get("Tree").cloned().unwrap_or(Value::Null),
                    });
                    list.push(made.clone());
                    one(&made)
                }
                ("PUT", "/order") => ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })),
                (verb, rest) => {
                    let mut parts = rest.trim_start_matches('/').split('/');
                    let id = parts.next().unwrap_or_default().to_owned();
                    let action = parts.next();
                    let Some(at) = list.iter().position(|filter| filter["ID"] == id) else {
                        return ResponseTemplate::new(422).set_body_json(json!({ "Code": 2501, "Error": "Filter does not exist" }));
                    };
                    match (verb, action) {
                        ("DELETE", None) => {
                            list.remove(at);
                            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 }))
                        }
                        ("PUT", Some(toggle)) => {
                            list[at]["Status"] = json!(u8::from(toggle == "enable"));
                            one(&list[at])
                        }
                        ("PUT", None) => {
                            for key in ["Name", "Status", "Version", "Sieve", "Tree"] {
                                if let Some(value) = body.get(key) {
                                    list[at][key] = value.clone();
                                }
                            }
                            one(&list[at])
                        }
                        _ => ResponseTemplate::new(404),
                    }
                }
            }
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    Filters { bodies }
}

impl Filters {
    fn sent(&self) -> Vec<(String, String, Value)> {
        self.bodies.lock().expect("lock").clone()
    }
}

/// A free plan's account.
pub(crate) fn free() -> mail_common::test_utils::init::Params {
    let mut params = message_body_test_params();
    if let Some(user) = params.user_info.as_mut() {
        user.subscribed = 0;
    }
    params
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_read_as_simple_or_sieve_and_are_kept() {
    let fake = FakeProton::new().await;
    let simple = newsletters();
    let filters = mount_filters(&fake, vec![kept("b", "Written", 0, 1, None), kept("a", "Newsletters", 1, 0, Some(&simple))]).await;
    let (_core, account) = fake.sign_in().await;

    let read = account.filters().await.expect("the filters");
    assert_eq!(read.iter().map(|filter| filter.name.as_str()).collect::<Vec<_>>(), ["Newsletters", "Written"], "Proton's order");
    assert_eq!(read[0].simple.as_ref(), Some(&simple), "made with the builder");
    assert!(read[0].enabled && !read[1].enabled);
    assert!(read[1].simple.is_none(), "written in Sieve");
    account.filters().await.expect("again");
    assert_eq!(filters.sent().len(), 1, "kept: asked once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filter_is_made_changed_turned_off_ordered_applied_and_deleted_as_the_web_app_does() {
    let fake = FakeProton::new().await;
    let filters = mount_filters(&fake, vec![kept("a", "First", 1, 0, Some(&newsletters()))]).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/v4/messages/apply-filters"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    account.filters().await.expect("read");

    // Made: the builder's model and its tree, on, as the web app sends them.
    let receipts = Simple {
        operator: Operator::Any,
        conditions: vec![
            Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec!["receipt".into(), "invoice".into()] },
            Condition { field: Field::Attachments, comparator: Comparator::Contains, values: Vec::new() },
        ],
        actions: Actions { file_into: vec!["Bills".into(), "Paid".into()], mark_read: true, ..Actions::default() },
    };
    assert!(matches!(account.create_filter(" first ", &receipts).await, Err(MailError::Filter(FilterRefusal::NameTaken))));
    let made = account.create_filter("Receipts", &receipts).await.expect("made");
    assert_eq!(made.simple.as_ref(), Some(&receipts), "Proton's answer reads back as the builder's");
    let (verb, _, body) = filters.sent().pop().expect("sent");
    assert_eq!(verb, "POST");
    assert_eq!(body["ID"], "");
    assert_eq!((body["Status"].clone(), body["Version"].clone()), (json!(1), json!(2)));
    assert_eq!(body["Tree"], Value::from(sieve::to_tree(&receipts, sieve::V2)));
    assert_eq!(body["Simple"], sieve::simple_json(&receipts));
    assert!(body.get("Sieve").is_none());

    // Changed: kept off when it was off.
    account.set_filter_enabled(&made.id, false).await.expect("off");
    let changed = account.update_filter(&made.id, "Receipts and bills", &receipts).await.expect("changed");
    assert!(!changed.enabled, "an edit keeps it off");
    assert_eq!(filters.sent().pop().expect("sent").2["Status"], json!(0));
    account.set_filter_enabled(&made.id, false).await.expect("off already");

    // Ordered, then applied and deleted.
    let order = vec![made.id.clone(), "a".to_owned()];
    let ordered = account.order_filters(&order).await.expect("ordered");
    assert_eq!(ordered.iter().map(|filter| filter.id.as_str()).collect::<Vec<_>>(), [made.id.as_str(), "a"]);
    assert_eq!(filters.sent().pop().expect("sent").2, json!({ "FilterIDs": order }));
    account.order_filters(&order).await.expect("the order it has");
    assert!(account.order_filters(&["a".to_owned()]).await.is_err(), "each filter once");
    account.apply_filter("a").await.expect("applied");
    account.delete_filter(&made.id).await.expect("deleted");
    assert_eq!(account.filters().await.expect("read").len(), 1);

    let kinds: Vec<(String, String)> = filters.sent().into_iter().map(|(verb, at, _)| (verb, at)).collect();
    let made_at = format!("/{}", made.id);
    let expected: Vec<(String, String)> = [
        ("GET", ""),
        ("POST", ""),
        ("PUT", &*format!("{made_at}/disable")),
        ("PUT", &*made_at),
        ("PUT", "/order"),
        ("DELETE", &*made_at),
    ]
    .iter()
    .map(|(verb, at)| ((*verb).to_owned(), (*at).to_owned()))
    .collect();
    assert_eq!(kinds, expected, "one request each, none for what is so already");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sieve_filter_is_checked_then_kept() {
    let fake = FakeProton::new().await;
    let filters = mount_filters(&fake, Vec::new()).await;
    let (_core, account) = fake.sign_in().await;

    let script = "require [\"fileinto\"];\nfileinto \"archive\";\n";
    let made = account.create_sieve_filter("Everything archived", script).await.expect("made");
    assert!(made.simple.is_none());
    let sent = filters.sent();
    assert_eq!(sent[1], ("PUT".to_owned(), "/check".to_owned(), json!({ "Sieve": script, "Version": 2 })), "checked first");
    assert_eq!(sent[2].2, json!({ "ID": "", "Name": "Everything archived", "Status": 1, "Version": 2, "Sieve": script }));
    account.update_sieve_filter(&made.id, "Everything archived", script).await.expect("changed");
    assert!(account.create_sieve_filter("Empty", "  ").await.is_err(), "a script is needed, unsent");
    assert_eq!(filters.sent().len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn sieve_that_proton_refuses_is_not_saved_and_says_where() {
    let fake = FakeProton::new().await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/filters/check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Issues": [
            { "from": { "line": 0, "ch": 0 }, "to": { "line": 0, "ch": 5 }, "message": "Unknown command", "severity": "error" },
        ] })))
        .with_priority(1)
        .mount(fake.server())
        .await;
    let filters = mount_filters(&fake, Vec::new()).await;
    let (_core, account) = fake.sign_in().await;

    let refused = account.create_sieve_filter("Broken", "nonsense;").await.expect_err("refused");
    assert_eq!(refused.to_string(), "Invalid Sieve code: Line 1: Unknown command");
    assert!(filters.sent().iter().all(|(verb, _, _)| verb != "POST"), "nothing made");
}

/// A free plan has one filter on: a second is refused unsent, made or turned on, as the web app shows its upsell
/// instead; and a filter's auto-reply is a paid plan's.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_plan_has_one_filter_on() {
    let fake = FakeProton::with(free()).await;
    let filters = mount_filters(&fake, vec![kept("a", "On", 1, 0, Some(&newsletters())), kept("b", "Off", 0, 1, None)]).await;
    let (_core, account) = fake.sign_in().await;

    assert!(matches!(account.create_filter("Another", &newsletters()).await, Err(MailError::Filter(FilterRefusal::PlanLimit))));
    assert!(matches!(account.create_sieve_filter("Another", "keep;").await, Err(MailError::Filter(FilterRefusal::PlanLimit))));
    assert!(matches!(account.set_filter_enabled("b", true).await, Err(MailError::Filter(FilterRefusal::PlanLimit))));
    let mut replying = newsletters();
    replying.actions.auto_reply = Some("Away".into());
    assert!(matches!(account.update_filter("a", "On", &replying).await, Err(MailError::Filter(FilterRefusal::ReplyNotOnPlan))));
    assert_eq!(filters.sent().len(), 1, "only the list was asked for");

    // Off, the other may go on.
    account.set_filter_enabled("a", false).await.expect("off");
    let on: Filter = account.set_filter_enabled("b", true).await.expect("on");
    assert!(on.enabled);
}

/// The fake's mail settings with an auto-reply, as `GET mail/v4/settings` and Proton's answer to a change give them.
async fn mount_auto_reply(fake: &FakeProton, auto_reply: Value) -> Arc<Mutex<Vec<Value>>> {
    let state = Arc::new(Mutex::new(auto_reply));
    let written = Arc::new(Mutex::new(Vec::new()));
    let settings = || serde_json::to_value(mail_common::test_utils::message_body::message_body_test_mail_settings()).expect("settings");
    let read = Arc::clone(&state);
    Mock::given(method("GET"))
        .and(path("/api/mail/v4/settings"))
        .respond_with(move |_: &Request| {
            let mut all = settings();
            all["AutoResponder"] = read.lock().expect("lock").clone();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "MailSettings": all }))
        })
        .with_priority(1)
        .mount(fake.server())
        .await;
    let (changed, seen) = (Arc::clone(&state), Arc::clone(&written));
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/autoresponder"))
        .respond_with(move |request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).expect("json");
            seen.lock().expect("lock").push(body.clone());
            *changed.lock().expect("lock") = body["AutoResponder"].clone();
            let mut all = settings();
            all["AutoResponder"] = body["AutoResponder"].clone();
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "MailSettings": all }))
        })
        .mount(fake.server())
        .await;
    written
}

fn proton_auto_reply(enabled: bool) -> Value {
    json!({ "StartTime": 0, "EndTime": 0, "Repeat": 4, "DaysSelected": [], "Subject": "Auto", "Message": "<div>Away until January</div>", "IsEnabled": enabled, "Zone": "Europe/Copenhagen" })
}

/// The auto-reply is read once a run for the account's notice, kept, and Mail's notice says it while it answers.
#[tokio::test(flavor = "multi_thread")]
async fn the_auto_reply_read_tells_the_notice() {
    let fake = FakeProton::new().await;
    // Mounted once the account is open: the SDK's own read at sign-in is the fake's.
    let (_core, account) = fake.sign_in().await;
    let written = mount_auto_reply(&fake, proton_auto_reply(true)).await;
    let asked = || async { fake.requests("GET", "/mail/v4/settings").await.len() };
    let before = asked().await;

    assert_eq!(account.notice(), None, "nothing is known before it is read");
    account.learn_auto_reply().await.expect("read");
    account.learn_auto_reply().await.expect("read once");
    let reply = account.auto_reply().await.expect("kept");
    assert!(reply.enabled && reply.repeat == Repeat::Permanent && reply.message.contains("Away"));
    assert_eq!(asked().await - before, 1, "asked once");
    assert_eq!(account.notice(), Some(Notice::AutoReply));

    // Turned off: one request, the notice gone.
    let off = account.set_auto_reply(&AutoReply { enabled: false, ..reply }).await.expect("off");
    assert!(!off.enabled);
    assert_eq!(account.notice(), None);
    assert_eq!(written.lock().expect("lock")[0]["AutoResponder"]["IsEnabled"], json!(false));
}

/// Set as the web app's Save sends it; a fixed one is said only within its dates.
#[tokio::test(flavor = "multi_thread")]
async fn an_auto_reply_is_set_as_the_web_app_sends_it() {
    let fake = FakeProton::new().await;
    let (_core, account) = fake.sign_in().await;
    let written = mount_auto_reply(&fake, proton_auto_reply(false)).await;

    let now = jiff::Zoned::now().with_time_zone(jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone"));
    let start = now.datetime() - jiff::SignedDuration::from_hours(48);
    let start = start.with().second(0).subsec_nanosecond(0).build().expect("minutes");
    let end = start + jiff::SignedDuration::from_hours(24);
    let reply = AutoReply::new_default(None, "Europe/Copenhagen", now.timestamp()).with_schedule(&Schedule::Fixed { start, end });
    let kept = account.set_auto_reply(&reply).await.expect("set");
    assert_eq!(kept, reply, "Proton's answer kept");
    let sent = written.lock().expect("lock")[0]["AutoResponder"].clone();
    assert_eq!(sent["Repeat"], json!(0));
    assert_eq!(sent["Subject"], json!("Auto"));
    assert_eq!(sent["IsEnabled"], json!(true));
    assert_eq!(account.notice(), None, "its dates are past");
    assert_eq!(account.auto_reply().await.expect("kept").schedule(), Schedule::Fixed { start, end });
}

/// On a free plan the web app refuses an auto-reply in its words; Cera asks nothing for one, but still lets one on
/// from a paid plan be turned off.
#[tokio::test(flavor = "multi_thread")]
async fn a_free_plan_has_no_auto_reply() {
    let fake = FakeProton::with(free()).await;
    // Mounted once the account is open: the SDK's own read at sign-in is the fake's.
    let (_core, account) = fake.sign_in().await;
    let written = mount_auto_reply(&fake, proton_auto_reply(true)).await;

    let reply = account.auto_reply().await.expect("read");
    let refused = account.set_auto_reply(&reply).await.expect_err("a paid feature");
    assert!(refused.to_string().contains(cera_core::settings::AUTO_REPLY_PAID), "{refused}");
    assert!(written.lock().expect("lock").is_empty(), "unsent");
    account.set_auto_reply(&AutoReply { enabled: false, ..reply }).await.expect("off");
    assert_eq!(written.lock().expect("lock").len(), 1);
}

/// A folder goes inside another as the web app's parent picker offers: never inside itself or one inside it, nor
/// below the second level; one request, none for the parent it has.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_goes_inside_another_as_the_web_app_offers() {
    use mail_core_api::services::proton::{Label as ApiLabel, LabelId, LabelType as ApiLabelType};
    let label = |id: &str, name: &str, parent: Option<&str>| ApiLabel {
        id: LabelId::from(id),
        name: name.to_owned(),
        color: "#179FD9".to_owned(),
        label_type: ApiLabelType::Folder,
        parent_id: parent.map(LabelId::from),
        ..ApiLabel::test_default()
    };
    let mut params = message_body_test_params();
    params.labels.insert(
        ApiLabelType::Folder,
        vec![label("f-work", "Work", None), label("f-clients", "Clients", Some("f-work")), label("f-old", "Old", Some("f-clients")), label("f-home", "Home", None)],
    );
    let fake = FakeProton::with(params).await;
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let kept = Arc::clone(&seen);
    let moved = label("f-home", "Home", Some("f-work"));
    Mock::given(method("PUT"))
        .and(path("/api/core/v4/labels/f-home"))
        .respond_with(move |request: &Request| {
            kept.lock().expect("lock").push(serde_json::from_slice(&request.body).expect("json"));
            ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "Label": moved }))
        })
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;
    let places = account.places().await.expect("the places");
    let id = |name: &str| {
        fn find(list: &[cera_core::places::Place], name: &str) -> Option<u64> {
            list.iter().find_map(|place| if place.name == name { Some(place.id) } else { find(&place.children, name) })
        }
        find(&places.folders, name).expect("a folder")
    };
    let choices = |folder: Option<u64>| -> Vec<String> {
        cera_core::places::parent_choices(&places, folder).into_iter().map(|choice| choice.name).collect()
    };
    let mut all = choices(None);
    all.sort();
    assert_eq!(all, ["Clients", "Home", "Work"], "Old is too deep to hold another");
    assert_eq!(choices(Some(id("Work"))), ["Home"], "never itself or one inside it");
    assert_eq!(cera_core::places::parent_of(&places, id("Old")), Some(id("Clients")));

    assert!(account.move_folder(id("Home"), Some(id("Old"))).await.is_err(), "too deep, unsent");
    assert!(account.move_folder(id("Home"), None).await.expect("at the top already").is_none());
    account.move_folder(id("Home"), Some(id("Work"))).await.expect("moved").expect("a change").done(WAIT).await.expect("Proton has it");
    let first = seen.lock().expect("lock").clone();
    assert_eq!(first.len(), 1);
    assert_eq!((first[0]["ParentID"].clone(), first[0]["Name"].clone()), (json!("f-work"), json!("Home")), "the rest kept");

    // The editor's Save: name, colour and parent in one request, nothing for what is there already.
    assert!(account.change_place(id("Home"), "Home", "#179FD9", Some(id("Work"))).await.expect("the same").is_none());
    account.change_place(id("Home"), "House", "#179FD9", None).await.expect("changed").expect("a change").done(WAIT).await.expect("Proton has it");
    let seen = seen.lock().expect("lock").clone();
    assert_eq!(seen.len(), 2, "one request for the editor's Save");
    assert_eq!((seen[1]["Name"].clone(), seen[1]["ParentID"].clone()), (json!("House"), Value::Null));
}

/// "Use folder colors" and "Inherit color from parent folder", each the web app's one request, none for the value the
/// account has, and the store follows Proton's answer.
#[tokio::test(flavor = "multi_thread")]
async fn folder_colours_change_at_proton_once() {
    let mut params = message_body_test_params();
    let mut start = params.mail_settings.clone().expect("mail settings");
    start.enable_folder_color = false;
    start.inherit_parent_folder_color = false;
    params.mail_settings = Some(start.clone());
    use mail_core_api::services::proton::{Label as ApiLabel, LabelId, LabelType as ApiLabelType};
    let folder = |id: &str, name: &str, color: &str, parent: Option<&str>| ApiLabel {
        id: LabelId::from(id),
        name: name.to_owned(),
        color: color.to_owned(),
        label_type: ApiLabelType::Folder,
        parent_id: parent.map(LabelId::from),
        ..ApiLabel::test_default()
    };
    params.labels.insert(ApiLabelType::Folder, vec![folder("f-work", "Work", "#179FD9", None), folder("f-clients", "Clients", "#EC3E7C", Some("f-work"))]);
    let fake = FakeProton::with(params).await;
    let mut after = start.clone();
    after.enable_folder_color = true;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/enablefoldercolor"))
        .and(wiremock::matchers::body_json(json!({ "EnableFolderColor": 1 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "MailSettings": after.clone() })))
        .expect(1)
        .mount(fake.server())
        .await;
    after.inherit_parent_folder_color = true;
    Mock::given(method("PUT"))
        .and(path("/api/mail/v4/settings/inheritparentfoldercolor"))
        .and(wiremock::matchers::body_json(json!({ "InheritParentFolderColor": 1 })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000, "MailSettings": after })))
        .expect(1)
        .mount(fake.server())
        .await;
    let (_core, account) = fake.sign_in().await;

    assert_eq!(account.folder_colours().await, (false, false));
    // The SDK gives a folder the colour it is shown in; its editor reads the folder's own.
    let clients = |places: &cera_core::places::Places| places.folders[0].children[0].color.clone();
    assert_eq!(clients(&account.places().await.expect("places")), None, "shown in none while colours are off");
    assert_eq!(clients(&account.own_places().await.expect("places")).as_deref(), Some("#EC3E7C"), "its own kept for the editor");
    account.set_folder_colour(false, false).await.expect("off already");
    account.set_folder_colour(false, true).await.expect("on");
    account.set_folder_colour(false, true).await.expect("on already");
    account.set_folder_colour(true, true).await.expect("inherited");
    assert_eq!(account.folder_colours().await, (true, true));
    assert_eq!(clients(&account.places().await.expect("places")).as_deref(), Some("#179FD9"), "shown in Work's, inherited");
    assert_eq!(clients(&account.own_places().await.expect("places")).as_deref(), Some("#EC3E7C"));
}

/// The filters' and the auto-reply's mocks fit the shapes of Proton's real answers, recorded from lab account A
/// (`cera-dev contract <account> record writes`): a key a mock has that Proton never sent, or a type it never used,
/// is a drift to fix in the mock. Proton's answer to a new filter has its `Tree` and `Sieve`, no `Simple`.
#[test]
fn the_mocks_fit_protons_recorded_answers() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contract");
    let fits = |name: &str, recorded: &Value, mock: Value| {
        let drift = cera_core::contract::fits(recorded, &cera_core::contract::shape(&mock));
        assert!(drift.is_empty(), "{name}: {drift:?}");
    };
    let recorded = |name: &str| cera_core::contract::recorded(&folder, name).expect("a recorded shape");
    // The contract's own filter: the subject contains a word, mark as read.
    let marked = Simple {
        operator: Operator::All,
        conditions: vec![Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec!["cera-contract-test".into()] }],
        actions: Actions { mark_read: true, ..Actions::default() },
    };
    let filter = kept("a", "Cera contract test", 0, 0, Some(&marked));
    fits("mail-filter-create", &recorded("mail-filter-create"), json!({ "Code": 1000, "Filter": filter }));
    fits("mail-filters", &recorded("mail-filters"), json!({ "Code": 1000, "Filters": [filter] }));
    fits("mail-filters-check", &recorded("mail-filters-check"), json!({ "Code": 1000, "Issues": [] }));
    fits("mail-filter-delete", &recorded("mail-filter-delete"), json!({ "Code": 1000 }));
    let settings = recorded("mail-settings");
    fits("mail-settings AutoResponder", &settings["MailSettings"]["AutoResponder"], proton_auto_reply(true));
}
