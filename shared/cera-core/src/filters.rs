//! An account's filters at Proton (DESIGN.md, "Settings and Preferences", Filters): listed, made and edited with the
//! web app's builder ([`sieve::Simple`]) or as Sieve text, turned on and off, ordered and deleted, each with the
//! request Proton's web app makes for it (WebClients `packages/shared/lib/api/filters.ts`,
//! `packages/mail/store/filters/actions.ts`, `packages/mail-settings/filters/`; third_party/upstream.toml).
//!
//! The SDK keeps no filters, so Cera asks for them as the web app's settings page does (`GET mail/v4/filters`) and
//! keeps the list a few minutes, as the calendar settings are kept: Preferences opened and opened again within them
//! ask Proton once. Each change keeps Proton's answer in the list at once. A filter changed on another device shows
//! once the list is asked for again (the next look after the few minutes).
//!
//! Where Cera differs from the web app, on purpose: an edited filter keeps whether it is on (the web app's builder
//! turns an edited filter on, which on a free plan with another filter on Proton refuses), and a new order is kept
//! from the order sent rather than asked for again (the web app asks for the list after each move; Proton's answer
//! to the move is the order sent).

pub mod sieve;

use std::time::Instant;

use mail_muon::http::{HttpReq, HttpReqExt as _, Method};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::places::{Place, Places};
use crate::problem::Problem;
use sieve::Simple;

/// How long the list is kept before a look asks Proton again.
const KEPT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// The version of Sieve the web app writes (`FILTER_VERSION`).
pub const VERSION: u8 = sieve::V2;

/// How many filters a free plan has on at once (`FREE_USER_ACTIVE_FILTERS_LIMIT`).
pub const FREE_ON_AT_ONCE: usize = 1;

/// The longest auto-reply a filter may send (`AUTO_REPLY_CHARACTER_COUNT_LIMIT`).
pub const AUTO_REPLY_LONGEST: usize = 4000;

/// A new Sieve filter's text, the web app's template for version 2 (`sieveTemplates`).
pub const SIEVE_TEMPLATE: &str = "require [\"include\", \"environment\", \"variables\", \"relational\", \"comparator-i;ascii-numeric\", \"spamtest\"];

# Generated: Do not run this script on spam messages
if allof (environment :matches \"vnd.proton.spam-threshold\" \"*\",
spamtest :value \"ge\" :comparator \"i;ascii-numeric\" \"${1}\")
{
    return;
}


";

/// The plan's refusal, in the web app's words where it has them (its upsell's "Get more filters").
pub const PLAN_LIMIT: &str = "A free plan has one filter on at a time. Get more filters with Mail Plus, Proton Unlimited or Proton for Business.";

/// What the web app says before a filter is applied to the mail already there (`FilterWarningModal`).
pub const APPLY_WARNING: &str =
    "All filter actions will be applied to all messages in your Proton Mail account. No auto-reply emails will be sent.";

/// One of the account's filters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Its place in Proton's order: the lowest runs first.
    pub priority: i64,
    pub version: u8,
    /// Its script, as Proton keeps it.
    pub sieve: String,
    /// What the builder makes of it, when the builder made it (or could have): none for a filter written in Sieve.
    pub simple: Option<Simple>,
}

impl Filter {
    fn from_raw(raw: Raw) -> Self {
        let simple = raw.tree.as_ref().and_then(|tree| sieve::simple_of(tree, raw.version));
        Self {
            id: raw.id,
            name: raw.name,
            enabled: raw.status == 1,
            priority: raw.priority,
            version: raw.version,
            sieve: raw.sieve.unwrap_or_default(),
            simple,
        }
    }
}

/// A filter as Proton sends it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Raw {
    #[serde(rename = "ID")]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: u8,
    #[serde(default)]
    priority: i64,
    #[serde(default = "version_two")]
    version: u8,
    #[serde(default)]
    sieve: Option<String>,
    #[serde(default)]
    tree: Option<Value>,
}

fn version_two() -> u8 {
    VERSION
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Listed {
    #[serde(default)]
    filters: Vec<Raw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct One {
    filter: Raw,
}

/// Proton's check of a Sieve script (`PUT mail/v4/filters/check`): what is wrong with it, line by line.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Checked {
    #[serde(default)]
    issues: Vec<Value>,
}

/// What a filter's Sieve was refused for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SieveIssue {
    /// Its line, from 1, where Proton says.
    pub line: Option<u64>,
    pub message: String,
}

impl std::fmt::Display for SieveIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "Line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// Why a filter was not saved, said before anything was sent where Cera can tell.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FilterRefusal {
    #[error("A filter name is required")]
    NoName,
    #[error("A filter with this name already exists")]
    NameTaken,
    #[error("Add at least one condition")]
    NoCondition,
    #[error("Condition incomplete")]
    ConditionIncomplete,
    #[error("Add at least one action")]
    NoAction,
    #[error("You've reached the maximum character number. Please shorten your message.")]
    ReplyTooLong,
    #[error("This feature is only available for paid users")]
    ReplyNotOnPlan,
    #[error("{}", PLAN_LIMIT)]
    PlanLimit,
    #[error("Invalid Sieve code: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Sieve(Vec<SieveIssue>),
    #[error("The filter is not at Proton any more")]
    Gone,
}

/// The account's filters as kept: when asked, and Proton's answer.
#[derive(Default)]
pub struct Kept(tokio::sync::Mutex<Option<Read>>);

/// When the list was asked for, and Proton's answer.
type Read = (Instant, Result<Vec<Filter>, Problem>);

/// Why a filter's name is refused, if it is: empty, or another filter's (case and spaces aside;
/// `checkNameErrors`). `except` is the filter being edited.
pub fn name_problem(filters: &[Filter], name: &str, except: Option<&str>) -> Option<FilterRefusal> {
    let normal = |name: &str| name.trim().to_lowercase();
    if name.trim().is_empty() {
        return Some(FilterRefusal::NoName);
    }
    let wanted = normal(name);
    filters
        .iter()
        .any(|filter| Some(filter.id.as_str()) != except && normal(&filter.name) == wanted)
        .then_some(FilterRefusal::NameTaken)
}

/// What the builder refuses to save (`checkConditionsErrors`, `checkActionsErrors`, the conditions' own checks).
pub fn simple_problem(simple: &Simple) -> Option<FilterRefusal> {
    if simple.conditions.is_empty() {
        return Some(FilterRefusal::NoCondition);
    }
    if simple
        .conditions
        .iter()
        .any(|condition| condition.field != sieve::Field::Attachments && condition.values.iter().all(|value| value.trim().is_empty()))
    {
        return Some(FilterRefusal::ConditionIncomplete);
    }
    let actions = &simple.actions;
    let reply = actions.auto_reply.as_deref().filter(|reply| !reply.is_empty());
    if reply.is_some_and(|reply| reply.chars().count() > AUTO_REPLY_LONGEST) {
        return Some(FilterRefusal::ReplyTooLong);
    }
    if actions.file_into.is_empty() && !actions.mark_read && !actions.star && reply.is_none() {
        return Some(FilterRefusal::NoAction);
    }
    None
}

/// Whether one more filter may be on, for a plan (`hasReachedFiltersLimit`): a paid plan's are not counted.
pub fn may_turn_on(filters: &[Filter], paid: bool) -> bool {
    paid || filters.iter().filter(|filter| filter.enabled).count() < FREE_ON_AT_ONCE
}

/// The default folders a filter moves to, as the web app's builder names them (`getDefaultFolders`).
pub const DEFAULT_FOLDERS: [(&str, &str); 4] = [("archive", "Archive"), ("inbox", "Inbox"), ("spam", "Spam"), ("trash", "Trash")];

/// A folder or label a filter files mail into, as the builder lists it: Proton's path for it (what Sieve names, a
/// folder inside another `Parent/Child`), its name, and how deep it sits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: String,
    pub name: String,
    pub level: usize,
}

/// The account's folders, each after the one it is in, and its labels, as the builder offers them to move to and to
/// add (`FilterActionsFormFolderRow`, `FilterActionsFormLabelsRow`: each by its `Path`).
pub fn targets(places: &Places) -> (Vec<Target>, Vec<Target>) {
    fn walk(list: &[Place], within: &str, level: usize, into: &mut Vec<Target>) {
        for place in list {
            let path = if within.is_empty() { place.name.clone() } else { format!("{within}/{}", place.name) };
            into.push(Target { path: path.clone(), name: place.name.clone(), level });
            walk(&place.children, &path, level + 1, into);
        }
    }
    let mut folders = Vec::new();
    walk(&places.folders, "", 0, &mut folders);
    let labels = places.labels.iter().map(|label| Target { path: label.name.clone(), name: label.name.clone(), level: 0 }).collect();
    (folders, labels)
}

/// A filter's places as the builder shows them (`FilterModal`'s `foldersLabelsMap`): the folder it moves to (the
/// last named that is a default folder or one of `folders`) and the labels among `labels`. A place the account no
/// longer has is left out, as the web app leaves it.
pub fn split_places(file_into: &[String], folders: &[Target], labels: &[Target]) -> (Option<String>, Vec<String>) {
    let mut folder = None;
    let mut chosen = Vec::new();
    for place in file_into {
        if DEFAULT_FOLDERS.iter().any(|(value, _)| value == place) || folders.iter().any(|target| &target.path == place) {
            folder = Some(place.clone());
        }
        if labels.iter().any(|target| &target.path == place) {
            chosen.push(place.clone());
        }
    }
    (folder, chosen)
}

/// A simple filter in a line, in the words of the web app's preview (`FilterPreviewConditions`,
/// `FilterPreviewActions`): its first condition (and how many more), then what it does, its places split by
/// [`split_places`]. "If the subject contains “news”, then move emails to Archive and mark emails as read".
pub fn describe(simple: &Simple, folders: &[Target], labels: &[Target]) -> String {
    use sieve::{Comparator, Field, Operator};
    let quoted = |values: &[String]| values.iter().map(|value| format!("“{value}”")).collect::<Vec<_>>().join(" or ");
    let mut said = match simple.conditions.first() {
        Some(condition) if condition.field == Field::Attachments => {
            if condition.comparator == Comparator::DoesNotContain { "If without attachment".to_owned() } else { "If with attachment".to_owned() }
        }
        Some(condition) => format!("If {} {} {}", condition.field.words().to_lowercase(), condition.comparator.words(), quoted(&condition.values)),
        None => "Always".to_owned(),
    };
    let more = simple.conditions.len().saturating_sub(1);
    if more > 0 {
        let joined = if simple.operator == Operator::All { "and" } else { "or" };
        said.push_str(&format!(" {joined} {more} more {}", if more == 1 { "condition" } else { "conditions" }));
    }
    let actions = &simple.actions;
    let (folder, chosen) = split_places(&actions.file_into, folders, labels);
    let mut done = Vec::new();
    if let Some(folder) = folder {
        let shown = DEFAULT_FOLDERS.iter().find(|(value, _)| *value == folder).map_or(folder.clone(), |(_, words)| (*words).to_owned());
        done.push(format!("move emails to {shown}"));
    }
    if !chosen.is_empty() {
        done.push(format!("label emails as {}", chosen.join(" and ")));
    }
    match (actions.mark_read, actions.star) {
        (true, true) => done.push("mark emails as read and starred".to_owned()),
        (true, false) => done.push("mark emails as read".to_owned()),
        (false, true) => done.push("mark emails as starred".to_owned()),
        (false, false) => {}
    }
    if actions.auto_reply.as_deref().is_some_and(|reply| !reply.is_empty()) {
        done.push("send auto-reply email".to_owned());
    }
    if done.is_empty() { said } else { format!("{said}, then {}", done.join(" and ")) }
}

/// The places sent for a folder and labels (`convertActions`): the folder first.
pub fn join_places(folder: Option<&str>, labels: &[String]) -> Vec<String> {
    folder.map(str::to_owned).into_iter().chain(labels.iter().cloned()).collect()
}

impl OpenAccount {
    /// The account's filters in Proton's order, kept a few minutes ([`Kept`]): within them a look asks nothing.
    /// Proton refusing them is kept as long.
    pub async fn filters(&self) -> Result<Vec<Filter>, MailError> {
        let mut kept = self.kept_filters().0.lock().await;
        if let Some((at, answer)) = &*kept
            && at.elapsed() < KEPT
        {
            return answer.clone().map_err(MailError::Proton);
        }
        let asked = async {
            let request = crate::api::get("/mail/v4/filters", &[]).map_err(sdk)?;
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            let listed: Listed = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
            let mut filters: Vec<Filter> = listed.filters.into_iter().map(Filter::from_raw).collect();
            filters.sort_by_key(|filter| filter.priority);
            Ok::<_, MailError>(filters)
        };
        match asked.await {
            Ok(filters) => {
                *kept = Some((Instant::now(), Ok(filters.clone())));
                Ok(filters)
            }
            Err(MailError::Proton(problem)) if !problem.worth_retrying() => {
                *kept = Some((Instant::now(), Err(problem.clone())));
                Err(MailError::Proton(problem))
            }
            Err(error) => Err(error),
        }
    }

    /// Whether the account's plan is a paid one for Mail, from the SDK's store: what the web app's `hasPaidMail`
    /// gates (more than one filter on, an auto-reply, a filter's auto-reply).
    pub async fn paid_mail(&self) -> Result<bool, MailError> {
        Ok(self.context().user().await.map_err(sdk)?.has_paid_mail_plan())
    }

    /// Makes a filter with the builder, on, as the web app's Add filter does: one request.
    pub async fn create_filter(&self, name: &str, simple: &Simple) -> Result<Filter, MailError> {
        let filters = self.filters().await?;
        self.check_simple(&filters, name, None, simple).await?;
        if !may_turn_on(&filters, self.paid_mail().await?) {
            return Err(refused(FilterRefusal::PlanLimit));
        }
        let body = json!({
            "ID": "",
            "Name": name.trim(),
            "Status": 1,
            "Version": VERSION,
            "Simple": sieve::simple_json(simple),
            "Tree": sieve::to_tree(simple, VERSION),
        });
        let made = self.send_filter(Method::POST, "/mail/v4/filters".to_owned(), body).await?;
        self.keep(|filters| filters.push(made.clone())).await;
        Ok(made)
    }

    /// Changes a filter made with the builder, or makes a Sieve one simple again: one request. It stays on or off.
    pub async fn update_filter(&self, id: &str, name: &str, simple: &Simple) -> Result<Filter, MailError> {
        let filters = self.filters().await?;
        let current = filters.iter().find(|filter| filter.id == id).ok_or_else(|| refused(FilterRefusal::Gone))?;
        self.check_simple(&filters, name, Some(id), simple).await?;
        let body = json!({
            "Name": name.trim(),
            "Status": u8::from(current.enabled),
            "Version": VERSION,
            "Simple": sieve::simple_json(simple),
            "Tree": sieve::to_tree(simple, VERSION),
        });
        let changed = self.send_filter(Method::PUT, format!("/mail/v4/filters/{id}"), body).await?;
        self.keep(|filters| replace(filters, &changed)).await;
        Ok(changed)
    }

    /// Makes a filter from Sieve text, on, as the web app's Add sieve filter does: Proton checks the script first
    /// (`PUT mail/v4/filters/check`), then keeps it; two requests, or one when the check finds a problem.
    pub async fn create_sieve_filter(&self, name: &str, script: &str) -> Result<Filter, MailError> {
        let filters = self.filters().await?;
        if let Some(problem) = name_problem(&filters, name, None) {
            return Err(refused(problem));
        }
        if !may_turn_on(&filters, self.paid_mail().await?) {
            return Err(refused(FilterRefusal::PlanLimit));
        }
        self.check_sieve(script).await?;
        let body = json!({ "ID": "", "Name": name.trim(), "Status": 1, "Version": VERSION, "Sieve": script });
        let made = self.send_filter(Method::POST, "/mail/v4/filters".to_owned(), body).await?;
        self.keep(|filters| filters.push(made.clone())).await;
        Ok(made)
    }

    /// Changes a filter's Sieve text (and name), as the web app's Edit Sieve does: checked, then kept.
    pub async fn update_sieve_filter(&self, id: &str, name: &str, script: &str) -> Result<Filter, MailError> {
        let filters = self.filters().await?;
        let current = filters.iter().find(|filter| filter.id == id).ok_or_else(|| refused(FilterRefusal::Gone))?;
        if let Some(problem) = name_problem(&filters, name, Some(id)) {
            return Err(refused(problem));
        }
        self.check_sieve(script).await?;
        let body = json!({ "Name": name.trim(), "Status": u8::from(current.enabled), "Version": VERSION, "Sieve": script });
        let changed = self.send_filter(Method::PUT, format!("/mail/v4/filters/{id}"), body).await?;
        self.keep(|filters| replace(filters, &changed)).await;
        Ok(changed)
    }

    /// Turns a filter on or off: one request, none when it is so already. On a free plan, a second filter on is
    /// refused unsent, as the web app shows its upsell instead.
    pub async fn set_filter_enabled(&self, id: &str, on: bool) -> Result<Filter, MailError> {
        let filters = self.filters().await?;
        let current = filters.iter().find(|filter| filter.id == id).ok_or_else(|| refused(FilterRefusal::Gone))?;
        if current.enabled == on {
            return Ok(current.clone());
        }
        if on && !may_turn_on(&filters, self.paid_mail().await?) {
            return Err(refused(FilterRefusal::PlanLimit));
        }
        let path = format!("/mail/v4/filters/{id}/{}", if on { "enable" } else { "disable" });
        let changed = self.send_filter(Method::PUT, path, Value::Null).await?;
        self.keep(|filters| replace(filters, &changed)).await;
        Ok(changed)
    }

    /// Puts the filters in a new order, first to run first: one request (`PUT mail/v4/filters/order`), none for the
    /// order they have. `ids` must name each filter once.
    pub async fn order_filters(&self, ids: &[String]) -> Result<Vec<Filter>, MailError> {
        let filters = self.filters().await?;
        let mut sorted: Vec<&str> = ids.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        let mut known: Vec<&str> = filters.iter().map(|filter| filter.id.as_str()).collect();
        known.sort_unstable();
        if sorted != known {
            return Err(MailError::Unsupported("an order that does not name each filter once"));
        }
        if filters.iter().map(|filter| filter.id.as_str()).eq(ids.iter().map(String::as_str)) {
            return Ok(filters);
        }
        let request = HttpReq::new(Method::PUT, "/mail/v4/filters/order").body_json(json!({ "FilterIDs": ids })).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        let mut ordered = Vec::with_capacity(filters.len());
        for (at, id) in ids.iter().enumerate() {
            if let Some(filter) = filters.iter().find(|filter| &filter.id == id) {
                ordered.push(Filter { priority: i64::try_from(at).unwrap_or(i64::MAX), ..filter.clone() });
            }
        }
        self.keep(|filters| *filters = ordered.clone()).await;
        Ok(ordered)
    }

    /// Deletes a filter: one request.
    pub async fn delete_filter(&self, id: &str) -> Result<(), MailError> {
        let request = HttpReq::new(Method::DELETE, format!("/mail/v4/filters/{id}"));
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        self.keep(|filters| filters.retain(|filter| filter.id != id)).await;
        Ok(())
    }

    /// Runs a filter over the mail already in the account, as the web app's "Apply to existing messages" does
    /// (`POST mail/v4/messages/apply-filters`): one request; Proton does the work over the next minutes.
    pub async fn apply_filter(&self, id: &str) -> Result<(), MailError> {
        let body = json!({
            "SearchContext": null,
            "Version": null,
            "Sieve": null,
            "AllFilters": 0,
            "FilterIDs": [id],
            "AllowList": 0,
            "BlockList": 0,
            "SpamList": 0,
        });
        let request = HttpReq::new(Method::POST, "/mail/v4/messages/apply-filters").body_json(body).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        response.ok().map_err(sdk)?;
        Ok(())
    }

    async fn check_simple(&self, filters: &[Filter], name: &str, except: Option<&str>, simple: &Simple) -> Result<(), MailError> {
        if let Some(problem) = name_problem(filters, name, except).or_else(|| simple_problem(simple)) {
            return Err(refused(problem));
        }
        if simple.actions.auto_reply.as_deref().is_some_and(|reply| !reply.is_empty()) && !self.paid_mail().await? {
            return Err(refused(FilterRefusal::ReplyNotOnPlan));
        }
        Ok(())
    }

    /// Proton's check of a Sieve script, as the web app asks it before saving: an error with each issue it finds.
    async fn check_sieve(&self, script: &str) -> Result<(), MailError> {
        if script.trim().is_empty() {
            return Err(refused(FilterRefusal::Sieve(vec![SieveIssue { line: None, message: "This field is required".to_owned() }])));
        }
        let request = HttpReq::new(Method::PUT, "/mail/v4/filters/check")
            .body_json(json!({ "Sieve": script, "Version": VERSION }))
            .map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let checked: Checked = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        if checked.issues.is_empty() {
            return Ok(());
        }
        let issues = checked.issues.iter().map(issue).collect();
        Err(refused(FilterRefusal::Sieve(issues)))
    }

    async fn send_filter(&self, method: Method, path: String, body: Value) -> Result<Filter, MailError> {
        let mut request = HttpReq::new(method, path);
        if !body.is_null() {
            request = request.body_json(body).map_err(sdk)?;
        }
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let one: One = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        Ok(Filter::from_raw(one.filter))
    }

    /// The contract's writes (`contract`, lab accounts only): the web app's Sieve template checked, a builder filter
    /// made off ("Cera contract test", so it is plainly a test's) and deleted again, each answer as Proton gave it
    /// and whether Cera read it. The list kept is left alone.
    pub(crate) async fn filters_contract(&self) -> Result<Vec<(&'static str, &'static str, Value, Option<String>)>, MailError> {
        let answer = |request: HttpReq| async move {
            let response = request.send_with(self.context().session()).await.map_err(sdk)?;
            response.ok().map_err(sdk)?.into_body_json::<Value>().map_err(sdk)
        };
        let unread = |value: &Value, what: &str| -> Option<String> { value.is_null().then(|| format!("no {what}")) };
        let mut answers = Vec::new();
        let check = HttpReq::new(Method::PUT, "/mail/v4/filters/check").body_json(json!({ "Sieve": SIEVE_TEMPLATE, "Version": VERSION })).map_err(sdk)?;
        let checked = answer(check).await?;
        let read = serde_json::from_value::<Checked>(checked.clone()).err().map(|error| error.to_string());
        answers.push(("mail-filters-check", "PUT mail/v4/filters/check", checked, read));
        let simple = Simple {
            operator: sieve::Operator::All,
            conditions: vec![sieve::Condition { field: sieve::Field::Subject, comparator: sieve::Comparator::Contains, values: vec!["cera-contract-test".into()] }],
            actions: sieve::Actions { mark_read: true, ..sieve::Actions::default() },
        };
        let body = json!({ "ID": "", "Name": "Cera contract test", "Status": 0, "Version": VERSION, "Simple": sieve::simple_json(&simple), "Tree": sieve::to_tree(&simple, VERSION) });
        let made = answer(HttpReq::new(Method::POST, "/mail/v4/filters").body_json(body).map_err(sdk)?).await?;
        let read = serde_json::from_value::<One>(made.clone()).err().map(|error| error.to_string());
        let id = made["Filter"]["ID"].as_str().map(str::to_owned);
        answers.push(("mail-filter-create", "POST mail/v4/filters", made, read));
        if let Some(id) = id {
            let deleted = answer(HttpReq::new(Method::DELETE, format!("/mail/v4/filters/{id}"))).await?;
            let read = unread(&deleted["Code"], "Code");
            answers.push(("mail-filter-delete", "DELETE mail/v4/filters/{id}", deleted, read));
        }
        Ok(answers)
    }

    /// Changes the kept list as Proton's answer says, when one is kept.
    async fn keep(&self, change: impl FnOnce(&mut Vec<Filter>)) {
        let mut kept = self.kept_filters().0.lock().await;
        if let Some((_, Ok(filters))) = &mut *kept {
            change(filters);
            filters.sort_by_key(|filter| filter.priority);
        }
    }
}

fn replace(filters: &mut [Filter], changed: &Filter) {
    if let Some(found) = filters.iter_mut().find(|filter| filter.id == changed.id) {
        *found = changed.clone();
    }
}

/// An issue Proton's check gives, as CodeMirror's lint shows it (`from.line` counts from 0, `message`).
fn issue(value: &Value) -> SieveIssue {
    let field = |names: &[&str]| names.iter().find_map(|name| value.get(*name)).cloned();
    let message = field(&["message", "Message"]).and_then(|message| message.as_str().map(str::to_owned)).unwrap_or_else(|| value.to_string());
    let line = field(&["from", "From"]).and_then(|from| from.get("line").or_else(|| from.get("Line")).and_then(Value::as_u64)).map(|line| line + 1);
    SieveIssue { line, message }
}

/// A refusal said before any request, as an error a window shows in its words.
fn refused(refusal: FilterRefusal) -> MailError {
    MailError::Filter(refusal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sieve::{Actions, Comparator, Condition, Field, Operator};

    fn filter(id: &str, name: &str, enabled: bool) -> Filter {
        Filter { id: id.into(), name: name.into(), enabled, priority: 0, version: VERSION, sieve: String::new(), simple: None }
    }

    fn target(path: &str) -> Target {
        Target { path: path.into(), name: path.into(), level: 0 }
    }

    #[test]
    fn places_are_offered_by_path_and_split_as_the_web_app_splits_them() {
        use crate::places::Kind;
        let place = |id: u64, name: &str, kind: Kind, children: Vec<Place>| Place { id, name: name.into(), kind, color: None, count: 0, children };
        let places = Places {
            system: Vec::new(),
            folders: vec![place(1, "Work", Kind::Folder, vec![place(2, "Clients", Kind::Folder, Vec::new())])],
            labels: vec![place(3, "Bills", Kind::Label, Vec::new())],
            folder_colours: Default::default(),
            limits: Default::default(),
        };
        let (folders, labels) = targets(&places);
        let paths: Vec<_> = folders.iter().map(|target| (target.path.as_str(), target.level)).collect();
        assert_eq!(paths, [("Work", 0), ("Work/Clients", 1)]);
        assert_eq!(labels[0].path, "Bills");
        let file_into = ["Bills".to_owned(), "Work/Clients".to_owned(), "Gone".to_owned()];
        assert_eq!(split_places(&file_into, &folders, &labels), (Some("Work/Clients".to_owned()), vec!["Bills".to_owned()]));
        assert_eq!(split_places(&["archive".to_owned()], &folders, &labels).0.as_deref(), Some("archive"));
        assert_eq!(join_places(Some("archive"), &["Bills".to_owned()]), ["archive", "Bills"]);
        let simple = Simple {
            operator: Operator::Any,
            conditions: vec![
                Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec!["news".into(), "digest".into()] },
                Condition { field: Field::Attachments, comparator: Comparator::Contains, values: Vec::new() },
            ],
            actions: Actions { file_into: vec!["archive".into(), "Bills".into()], mark_read: true, ..Actions::default() },
        };
        assert_eq!(
            describe(&simple, &folders, &labels),
            "If the subject contains “news” or “digest” or 1 more condition, then move emails to Archive and label emails as Bills and mark emails as read"
        );
    }

    #[test]
    fn a_name_is_needed_and_is_each_filters_own() {
        let filters = [filter("a", "News", true)];
        assert_eq!(name_problem(&filters, "  ", None), Some(FilterRefusal::NoName));
        assert_eq!(name_problem(&filters, " news ", None), Some(FilterRefusal::NameTaken));
        assert_eq!(name_problem(&filters, "News", Some("a")), None, "a filter keeps its own name");
        assert_eq!(name_problem(&filters, "Receipts", None), None);
    }

    #[test]
    fn a_free_plan_has_one_filter_on() {
        assert!(may_turn_on(&[filter("a", "A", false)], false));
        assert!(!may_turn_on(&[filter("a", "A", true)], false));
        assert!(may_turn_on(&[filter("a", "A", true), filter("b", "B", true)], true));
    }

    #[test]
    fn the_builder_needs_a_condition_and_an_action() {
        let condition = Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec!["invoice".into()] };
        let mut simple = Simple { operator: Operator::All, conditions: Vec::new(), actions: Actions::default() };
        assert_eq!(simple_problem(&simple), Some(FilterRefusal::NoCondition));
        simple.conditions.push(Condition { values: vec![" ".into()], ..condition.clone() });
        assert_eq!(simple_problem(&simple), Some(FilterRefusal::ConditionIncomplete));
        simple.conditions[0] = condition;
        assert_eq!(simple_problem(&simple), Some(FilterRefusal::NoAction));
        simple.conditions.push(Condition { field: Field::Attachments, comparator: Comparator::Contains, values: Vec::new() });
        simple.actions.star = true;
        assert_eq!(simple_problem(&simple), None, "an attachment's condition has no values");
        simple.actions.auto_reply = Some("x".repeat(AUTO_REPLY_LONGEST + 1));
        assert_eq!(simple_problem(&simple), Some(FilterRefusal::ReplyTooLong));
    }

    #[test]
    fn a_sieve_issue_says_its_line() {
        let read = issue(&json!({ "from": { "line": 2, "ch": 0 }, "to": { "line": 2, "ch": 4 }, "message": "unexpected token", "severity": "error" }));
        assert_eq!(read.to_string(), "Line 3: unexpected token");
    }

    #[test]
    fn description_puts_folder_before_labels_and_ignores_unknown_places() {
        let folders = [target("Work")];
        let labels = [target("Bills"), target("Receipts")];
        let simple = Simple {
            operator: Operator::All,
            conditions: vec![Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec!["news".into()] }],
            actions: Actions {
                file_into: vec!["Bills".into(), "Missing".into(), "Work".into(), "Receipts".into()],
                ..Actions::default()
            },
        };
        assert_eq!(
            describe(&simple, &folders, &labels),
            "If the subject contains “news”, then move emails to Work and label emails as Bills and Receipts"
        );
    }

    #[test]
    fn joined_places_split_back_to_the_same_folder_and_labels() {
        let folders = [target("Work")];
        let labels = [target("Bills"), target("Receipts")];
        let cases = [
            (Some("Work"), vec!["Bills".to_owned(), "Receipts".to_owned()]),
            (None, vec!["Bills".to_owned()]),
            (Some("Work"), Vec::new()),
        ];
        for (folder, chosen) in cases {
            let joined = join_places(folder, &chosen);
            let (split_folder, split_labels) = split_places(&joined, &folders, &labels);
            assert_eq!(split_folder.as_deref(), folder);
            assert_eq!(split_labels, chosen);
            assert_eq!(join_places(split_folder.as_deref(), &split_labels), joined);
        }
    }

    #[test]
    fn name_validation_handles_empty_case_and_editing_exceptions() {
        let filters = [filter("a", "News", true), filter("b", "Receipts", true)];
        assert_eq!(name_problem(&filters, "", None), Some(FilterRefusal::NoName));
        assert_eq!(name_problem(&filters, "   ", None), Some(FilterRefusal::NoName));
        assert_eq!(name_problem(&filters, "nEwS", None), Some(FilterRefusal::NameTaken));
        assert_eq!(name_problem(&filters, "NEWS", Some("a")), None);
        assert_eq!(name_problem(&filters, "NEWS", Some("b")), Some(FilterRefusal::NameTaken));
    }

    #[test]
    fn builder_validation_rejects_blank_condition_values() {
        let condition = Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec![" ".into(), "\t".into()] };
        let simple = Simple {
            operator: Operator::All,
            conditions: vec![condition],
            actions: Actions { file_into: vec!["archive".into()], ..Actions::default() },
        };
        assert_eq!(simple_problem(&simple), Some(FilterRefusal::ConditionIncomplete));
        let mut valid = simple;
        valid.conditions[0].values.push("news".into());
        assert_eq!(simple_problem(&valid), None);
    }
}
