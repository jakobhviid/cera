//! Filters (DESIGN.md, "Settings and Preferences", Accounts, Mail Rules; the web app's `packages/mail-settings/
//! filters/`): the list in Proton's order with each filter's switch and menu, the builder (a name, when it applies,
//! its conditions and what it does), and a Sieve script written by hand. The list's words, what each menu item does
//! and when it is left out, the builder's starting filter, what its fields offer (which depend on the field chosen),
//! how a form becomes a filter and what Save refuses, are here, so GNOME's Preferences and the Mac's Settings do the
//! same. What asks Proton is `OpenAccount`'s (`filters`, `create_filter`, `update_filter`, `set_filter_enabled`,
//! `order_filters`, `apply_filter`, `delete_filter`, the Sieve pair), run by `remote::rules`.

use cera_wire::messages::Value;
use cera_wire::views::{Choice, SettingsRow};

use super::{Rows, choice_of, choices, on_of, question, text_of};
use crate::filters::sieve::{Actions, Comparator, Condition, Field, Operator, Simple};
use crate::filters::{
    APPLY_WARNING, DEFAULT_FOLDERS, Filter, FilterRefusal, PLAN_LIMIT, SIEVE_TEMPLATE, SieveIssue, Target, describe, join_places, may_turn_on, name_problem,
    simple_problem, split_places,
};
use crate::mail::MailError;
use crate::rules::reply::html_as_text;
use crate::signatures::{plain_text, to_html};

pub const FILTERS: &str = "Filters";
pub const ABOUT: &str = "Proton sorts mail as it arrives, in this order, before it reaches any mailbox.";
pub const NONE: &str = "No filters";
pub const ADD: &str = "Add Filter…";
pub const ADD_SIEVE: &str = "Add Sieve Filter…";
pub const WRITTEN_IN_SIEVE: &str = "Written in Sieve";
pub const GET_MORE: &str = "Get more filters";
pub const SAVE: &str = "Save";
pub const SAVED: &str = "Filter saved";
pub const APPLYING: &str = "Proton is applying the filter to your mail";
pub const NEW_FILTER: &str = "New Filter";
pub const EDIT_FILTER: &str = "Edit Filter";
pub const NEW_SIEVE: &str = "New Sieve Filter";
pub const EDIT_SIEVE: &str = "Edit Sieve Filter";
pub const NOT_SENT_AS_PLAN: &str = "This feature is only available for paid users";
pub const SIEVE_ABOUT: &str = "Proton checks the script when it is saved.";

pub fn not_read_words(problem: &str) -> String {
    format!("The filters could not be read: {problem}")
}

pub fn deleted_words(name: &str) -> String {
    format!("{name} deleted")
}

/// The words for a refusal: the web app's own for the builder's and the plan's, else what went wrong.
pub fn refused_words(problem: &MailError, what: &str) -> String {
    match problem {
        MailError::Filter(refusal) => refusal.to_string(),
        other => format!("{what}: {other}"),
    }
}

/// The key of a filter's act in the list's menu.
fn act_key(id: &str, act: &str) -> String {
    format!("filter/{id}/{act}")
}

/// A press of the list: what it is and for which filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Toggle(String),
    Up(String),
    Down(String),
    Apply(String),
    Delete(String),
}

impl Act {
    pub fn of(key: &str) -> Option<Self> {
        let rest = key.strip_prefix("filter/")?;
        let (id, act) = rest.rsplit_once('/')?;
        let id = id.to_owned();
        Some(match act {
            "toggle" => Self::Toggle(id),
            "up" => Self::Up(id),
            "down" => Self::Down(id),
            "apply" => Self::Apply(id),
            "delete" => Self::Delete(id),
            _ => return None,
        })
    }
}

/// The filters page: the list as Proton has it, the plan, and the account's folders and labels (for each filter's
/// words).
pub struct List {
    pub filters: Vec<Filter>,
    pub paid: bool,
    pub folders: Vec<Target>,
    pub labels: Vec<Target>,
}

impl List {
    /// Proton's answer for a filter, kept in the list (a new one at its end).
    pub fn replace(&mut self, changed: Filter) {
        match self.filters.iter_mut().find(|filter| filter.id == changed.id) {
            Some(filter) => *filter = changed,
            None => self.filters.push(changed),
        }
    }

    pub fn room(&self) -> bool {
        may_turn_on(&self.filters, self.paid)
    }

    /// The ids in the order after `id` moved one place `up` or down, none where it cannot.
    pub fn reordered(&self, id: &str, up: bool) -> Option<Vec<String>> {
        let mut ids: Vec<String> = self.filters.iter().map(|filter| filter.id.clone()).collect();
        let at = ids.iter().position(|each| each == id)?;
        let to = if up { at.checked_sub(1)? } else { (at + 1 < ids.len()).then_some(at + 1)? };
        ids.swap(at, to);
        Some(ids)
    }

    pub fn filter(&self, id: &str) -> Option<&Filter> {
        self.filters.iter().find(|filter| filter.id == id)
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group(FILTERS);
        rows.said("about", ABOUT);
        if self.filters.is_empty() {
            rows.said("none", NONE);
        }
        let count = self.filters.len();
        for (at, filter) in self.filters.iter().enumerate() {
            let subtitle = match &filter.simple {
                Some(simple) => describe(simple, &self.folders, &self.labels),
                None => WRITTEN_IN_SIEVE.to_owned(),
            };
            let (what, open) = if filter.simple.is_some() { ("Edit…", "filter") } else { ("Edit Sieve…", "sieve") };
            let menu = vec![
                rows.opens_act(what, &format!("open:{open}:{}", filter.id)),
                rows.act(&act_key(&filter.id, "up"), "Move Up", at > 0, false, None, false),
                rows.act(&act_key(&filter.id, "down"), "Move Down", at + 1 < count, false, None, false),
                rows.act(
                    &act_key(&filter.id, "apply"),
                    "Apply to Existing Mail…",
                    true,
                    false,
                    Some(question("Apply Filter to Existing Mail?", APPLY_WARNING, "Apply")),
                    true,
                ),
                rows.act(
                    &act_key(&filter.id, "delete"),
                    "Delete…",
                    true,
                    true,
                    Some(question("Delete filter?", "Are you sure you want to delete this filter?", "Delete").destroying()),
                    false,
                ),
            ];
            rows.listed(&act_key(&filter.id, "toggle"), &filter.name, &subtitle, filter.enabled, menu);
        }
        // A new filter is on, so a free plan with one on already makes none until it is turned off (`hasReachedFiltersLimit`).
        if self.room() {
            rows.group("");
            rows.opens("add", ADD, "", ADD, "open:filter", None);
            rows.opens("add-sieve", ADD_SIEVE, "", ADD_SIEVE, "open:sieve", None);
        } else {
            rows.said("limit", &format!("{GET_MORE}: {PLAN_LIMIT}"));
        }
        rows.finish()
    }
}

/// One condition as the builder edits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cond {
    pub field: Field,
    pub comparator: Comparator,
    /// The values as typed, one row each; at least one row, empty rows left out of the filter.
    pub values: Vec<String>,
}

impl Cond {
    fn blank() -> Self {
        Self { field: Field::Subject, comparator: Comparator::Contains, values: vec![String::new()] }
    }

    fn of(condition: &Condition) -> Self {
        Self {
            field: condition.field,
            comparator: condition.comparator,
            values: if condition.values.is_empty() { vec![String::new()] } else { condition.values.clone() },
        }
    }

    fn condition(&self) -> Condition {
        if self.field == Field::Attachments {
            let comparator = if self.comparator == Comparator::DoesNotContain { Comparator::DoesNotContain } else { Comparator::Contains };
            return Condition { field: self.field, comparator, values: Vec::new() };
        }
        Condition {
            field: self.field,
            comparator: self.comparator,
            values: self.values.iter().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()).collect(),
        }
    }
}

/// The builder.
pub struct Builder {
    /// The filter being edited; none for a new one.
    pub id: Option<String>,
    name: String,
    operator: Operator,
    conditions: Vec<Cond>,
    folder: Option<String>,
    labels: Vec<String>,
    mark_read: bool,
    star: bool,
    reply_on: bool,
    reply: String,
    paid: bool,
    /// The account's folders and labels to move to and add.
    folders: Vec<Target>,
    label_targets: Vec<Target>,
    /// The filters as they are, for the name's check.
    others: Vec<Filter>,
}

impl Builder {
    /// The builder for `filter` (a new one where none), on a plan `paid` or not, among the account's `list`.
    pub fn new(filter: Option<&Filter>, list: &List) -> Self {
        let start = filter.and_then(|filter| filter.simple.clone()).unwrap_or(Simple {
            operator: Operator::All,
            conditions: vec![Condition { field: Field::Subject, comparator: Comparator::Contains, values: Vec::new() }],
            actions: Actions::default(),
        });
        let (folder, labels) = split_places(&start.actions.file_into, &list.folders, &list.labels);
        let reply_on = start.actions.auto_reply.as_deref().is_some_and(|reply| !reply.is_empty());
        let reply = start.actions.auto_reply.as_deref().map(|html| plain_text(html).unwrap_or_else(|| html_as_text(html))).unwrap_or_default();
        Self {
            id: filter.map(|filter| filter.id.clone()),
            name: filter.map(|filter| filter.name.clone()).unwrap_or_default(),
            operator: start.operator,
            conditions: start.conditions.iter().map(Cond::of).collect(),
            folder,
            labels,
            mark_read: start.actions.mark_read,
            star: start.actions.star,
            reply_on,
            reply,
            paid: list.paid,
            folders: list.folders.clone(),
            label_targets: list.labels.clone(),
            others: list.filters.clone(),
        }
    }

    pub fn title(&self) -> &'static str {
        if self.id.is_some() { EDIT_FILTER } else { NEW_FILTER }
    }

    pub fn name(&self) -> String {
        self.name.trim().to_owned()
    }

    /// The filter the form says.
    pub fn simple(&self) -> Simple {
        Simple {
            operator: self.operator,
            conditions: self.conditions.iter().map(Cond::condition).collect(),
            actions: Actions {
                file_into: join_places(self.folder.as_deref(), &self.labels),
                mark_read: self.mark_read,
                star: self.star,
                auto_reply: self.reply_on.then(|| to_html(&self.reply)),
            },
        }
    }

    /// Why Save is refused before anything is sent: the name, then the builder's own checks, as the web app's.
    pub fn problem(&self) -> Option<FilterRefusal> {
        name_problem(&self.others, &self.name(), self.id.as_deref()).or_else(|| simple_problem(&self.simple()))
    }

    fn folder_choices(&self) -> Vec<Choice> {
        let mut options = vec![Choice { key: String::new(), title: "Do Not Move".to_owned() }];
        options.extend(DEFAULT_FOLDERS.iter().map(|(value, words)| Choice { key: (*value).to_owned(), title: (*words).to_owned() }));
        options.extend(self.folders.iter().map(|target| Choice { key: target.path.clone(), title: format!("{}{}", " ∙ ".repeat(target.level), target.name) }));
        options
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group("");
        rows.text("name", "Name", &self.name, "");
        let operators = [Operator::All, Operator::Any];
        rows.choice("operator", "Apply When", "", choices(operators.iter().map(|operator| (operator.value(), operator.words()))), self.operator.value());
        let joined = if self.operator == Operator::Any { "Or" } else { "And" };
        for (at, condition) in self.conditions.iter().enumerate() {
            rows.group(if at == 0 { "If" } else { joined });
            rows.choice(&format!("c/{at}/field"), "Field", "", choices(Field::ALL.iter().map(|field| (field.value(), field.words()))), condition.field.value());
            if condition.field == Field::Attachments {
                let without = condition.comparator == Comparator::DoesNotContain;
                rows.choice(
                    &format!("c/{at}/attachment"),
                    "Attachment",
                    "",
                    choices([("with", "With attachment"), ("without", "Without attachment")]),
                    if without { "without" } else { "with" },
                );
            } else {
                rows.choice(
                    &format!("c/{at}/comparator"),
                    "Match",
                    "",
                    choices(Comparator::ALL.iter().map(|comparator| (comparator.value(), comparator.words()))),
                    condition.comparator.value(),
                );
                for (value_at, value) in condition.values.iter().enumerate() {
                    let key = format!("c/{at}/v/{value_at}");
                    rows.slots(
                        &key,
                        "Value",
                        "",
                        vec![
                            cera_wire::views::Slot {
                                account: None,
                                label: None,
                                control: cera_wire::views::Control::Text { value: value.clone(), placeholder: "Value".to_owned() },
                            },
                            cera_wire::views::Slot {
                                account: Some("remove".to_owned()),
                                label: None,
                                control: cera_wire::views::Control::Button {
                                    title: "Remove Value".to_owned(),
                                    act: None,
                                    url: None,
                                    words: None,
                                    destructive: false,
                                    asks: None,
                                },
                            },
                        ],
                    );
                }
                rows.press(&format!("c/{at}/add-value"), "", "", "Add Value", false, None);
            }
            rows.press(&format!("c/{at}/remove"), "", "", "Remove Condition", true, None);
        }
        rows.group("");
        rows.press("add-condition", "", "", "Add Condition", false, None);
        rows.group("Then");
        rows.choice("folder", "Move To", "", self.folder_choices(), self.folder.as_deref().unwrap_or_default());
        if !self.label_targets.is_empty() {
            rows.group("Label As");
            for target in &self.label_targets {
                rows.switch(&format!("label/{}", target.path), &target.name, "", self.labels.contains(&target.path));
            }
            rows.group("Then");
        }
        rows.switch("mark-read", "Mark as Read", "", self.mark_read);
        rows.switch("star", "Star", "", self.star);
        rows.switch("reply-on", "Send Auto-Reply", if self.paid || self.reply_on { "" } else { NOT_SENT_AS_PLAN }, self.reply_on);
        if self.reply_on {
            rows.group("Auto-Reply");
            rows.area("reply", "Auto-reply message", "", &self.reply, false);
        }
        rows.group("");
        rows.save(SAVE);
        rows.finish()
    }

    /// A control's change.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match key {
            "name" => self.name = text_of(value)?.to_owned(),
            "operator" => self.operator = if choice_of(value)? == Operator::Any.value() { Operator::Any } else { Operator::All },
            "folder" => self.folder = Some(choice_of(value)?.to_owned()).filter(|folder| !folder.is_empty()),
            "mark-read" => self.mark_read = on_of(value)?,
            "star" => self.star = on_of(value)?,
            "reply-on" => {
                let on = on_of(value)?;
                // A free plan may turn it off, never on (the web app's switch is not offered there).
                if on && !self.paid {
                    return Err(NOT_SENT_AS_PLAN.to_owned());
                }
                self.reply_on = on;
            }
            "reply" => self.reply = text_of(value)?.to_owned(),
            "add-condition" => self.conditions.push(Cond::blank()),
            other => return self.set_nested(other, value),
        }
        Ok(())
    }

    /// A condition's, a value's or a label's change.
    fn set_nested(&mut self, key: &str, value: &Value) -> Result<(), String> {
        if let Some(path) = key.strip_prefix("label/") {
            if !self.label_targets.iter().any(|target| target.path == path) {
                return Err("Cera has no such label.".to_owned());
            }
            self.labels.retain(|label| label != path);
            if on_of(value)? {
                self.labels.push(path.to_owned());
            }
            return Ok(());
        }
        let rest = key.strip_prefix("c/").ok_or("That is not a control of this form.")?;
        let (at, rest) = rest.split_once('/').ok_or("That is not a control of this form.")?;
        let at: usize = at.parse().map_err(|_| "That is not a condition.".to_owned())?;
        let count = self.conditions.len();
        let condition = self.conditions.get_mut(at).ok_or("That condition is gone.")?;
        match rest {
            "field" => {
                let field = Field::from_value(choice_of(value)?).ok_or("Cera has no such field.")?;
                condition.field = field;
                // The attachment's two choices are its comparators; the others start as the web app starts them.
                condition.comparator = Comparator::Contains;
            }
            "comparator" => condition.comparator = Comparator::from_value(choice_of(value)?).ok_or("Cera has no such match.")?,
            "attachment" => condition.comparator = if choice_of(value)? == "without" { Comparator::DoesNotContain } else { Comparator::Contains },
            "add-value" => condition.values.push(String::new()),
            "remove" => {
                // A filter with no condition is refused at Save; the last one may go and another be added.
                let _ = count;
                self.conditions.remove(at);
            }
            other => {
                let value_at = other.strip_prefix("v/").ok_or("That is not a control of this form.")?;
                let (index, remove) = match value_at.split_once('/') {
                    Some((index, "remove")) => (index, true),
                    _ => (value_at, false),
                };
                let index: usize = index.parse().map_err(|_| "That is not a value.".to_owned())?;
                if index >= condition.values.len() {
                    return Err("That value is gone.".to_owned());
                }
                if remove {
                    condition.values.remove(index);
                    if condition.values.is_empty() {
                        condition.values.push(String::new());
                    }
                } else {
                    condition.values[index] = text_of(value)?.to_owned();
                }
            }
        }
        Ok(())
    }
}

/// A Sieve filter: Name and the script, which Proton checks before keeping it; where Proton finds a problem, the form
/// says on which line.
pub struct Script {
    pub id: Option<String>,
    name: String,
    script: String,
    issues: Vec<SieveIssue>,
    others: Vec<Filter>,
}

impl Script {
    pub fn new(filter: Option<&Filter>, list: &List) -> Self {
        Self {
            id: filter.map(|filter| filter.id.clone()),
            name: filter.map(|filter| filter.name.clone()).unwrap_or_default(),
            script: filter.map_or(SIEVE_TEMPLATE, |filter| filter.sieve.as_str()).to_owned(),
            issues: Vec::new(),
            others: list.filters.clone(),
        }
    }

    pub fn title(&self) -> &'static str {
        if self.id.is_some() { EDIT_SIEVE } else { NEW_SIEVE }
    }

    pub fn name(&self) -> String {
        self.name.trim().to_owned()
    }

    pub fn script(&self) -> &str {
        &self.script
    }

    pub fn problem(&self) -> Option<FilterRefusal> {
        name_problem(&self.others, &self.name(), self.id.as_deref())
    }

    /// What Proton found wrong with the script, shown under it.
    pub fn found(&mut self, issues: Vec<SieveIssue>) {
        self.issues = issues;
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group("");
        rows.text("name", "Name", &self.name, "");
        rows.group("Sieve");
        rows.area("script", "Sieve script", SIEVE_ABOUT, &self.script, true);
        if !self.issues.is_empty() {
            rows.group("Problems");
            for (at, issue) in self.issues.iter().enumerate() {
                rows.said(&format!("issue/{at}"), &issue.to_string());
            }
        }
        rows.group("");
        rows.save(SAVE);
        rows.finish()
    }

    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match key {
            "name" => self.name = text_of(value)?.to_owned(),
            "script" => {
                self.script = text_of(value)?.to_owned();
                self.issues.clear();
            }
            _ => return Err("That is not a control of this form.".to_owned()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_wire::views::Control;

    fn filter(id: &str, name: &str, enabled: bool, simple: Option<Simple>) -> Filter {
        Filter { id: id.to_owned(), name: name.to_owned(), enabled, priority: 1, version: 2, sieve: "require [];".to_owned(), simple }
    }

    fn news() -> Simple {
        Simple {
            operator: Operator::All,
            conditions: vec![Condition { field: Field::Subject, comparator: Comparator::Contains, values: vec!["news".to_owned()] }],
            actions: Actions { file_into: vec!["archive".to_owned()], mark_read: true, star: false, auto_reply: None },
        }
    }

    fn list(paid: bool) -> List {
        List {
            filters: vec![filter("f1", "News", true, Some(news())), filter("f2", "Hand written", false, None)],
            paid,
            folders: vec![Target { path: "Receipts".to_owned(), name: "Receipts".to_owned(), level: 0 }],
            labels: vec![Target { path: "Travel".to_owned(), name: "Travel".to_owned(), level: 0 }],
        }
    }

    fn titles(rows: &[SettingsRow]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).filter(|title| !title.is_empty()).collect()
    }

    #[test]
    fn each_filter_says_what_it_does_and_has_a_switch_and_a_menu_whose_items_depend_on_its_place() {
        let list = list(true);
        let rows = list.rows(1);
        let first = rows.iter().find(|row| row.title == "News").expect("News");
        assert_eq!(first.meaning, "If the subject contains “news”, then move emails to Archive and mark emails as read");
        assert!(matches!(&first.slots[0].control, Control::Switch { on: true, .. }));
        let Control::Menu { items, .. } = &first.slots[1].control else { panic!("a menu") };
        let shown: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(shown, ["Edit…", "Move Up", "Move Down", "Apply to Existing Mail…", "Delete…"]);
        assert_eq!(items[0].act.as_deref(), Some("open:filter:f1"));
        assert!(!items[1].enabled, "the first cannot move up");
        assert!(items[2].enabled);
        assert_eq!(items[3].asks.as_ref().map(|ask| ask.title.as_str()), Some("Apply Filter to Existing Mail?"));
        assert!(items[4].destructive);
        assert_eq!(items[4].setting, "rules/1/filter/f1/delete");
        let written = rows.iter().find(|row| row.title == "Hand written").expect("the Sieve one");
        assert_eq!(written.meaning, WRITTEN_IN_SIEVE);
        let Control::Menu { items, .. } = &written.slots[1].control else { panic!("a menu") };
        assert_eq!(items[0].title, "Edit Sieve…");
        assert_eq!(items[0].act.as_deref(), Some("open:sieve:f2"));
        assert!(!items[2].enabled, "the last cannot move down");
    }

    #[test]
    fn a_free_plan_with_a_filter_on_makes_no_more_and_says_why() {
        let free = list(false);
        assert!(!free.room());
        let rows = free.rows(1);
        assert!(rows.iter().all(|row| row.key != "rules:add"), "no Add Filter…");
        assert!(rows.iter().any(|row| row.meaning.starts_with(GET_MORE)));
        let mut turned_off = list(false);
        turned_off.filters[0].enabled = false;
        assert!(turned_off.room());
        assert!(turned_off.rows(1).iter().any(|row| row.key == "rules:add-sieve"));
        assert!(list(true).rows(1).iter().any(|row| row.key == "rules:add"), "a paid plan's are not counted");
    }

    #[test]
    fn a_press_names_the_filter_and_a_move_gives_the_new_order() {
        assert_eq!(Act::of("filter/f1/delete"), Some(Act::Delete("f1".to_owned())));
        assert_eq!(Act::of("filter/a/b/up"), Some(Act::Up("a/b".to_owned())));
        assert_eq!(Act::of("filter/f1/dance"), None);
        let list = list(true);
        assert_eq!(list.reordered("f1", false), Some(vec!["f2".to_owned(), "f1".to_owned()]));
        assert_eq!(list.reordered("f1", true), None);
        assert_eq!(list.reordered("f2", false), None);
        assert_eq!(list.reordered("gone", true), None);
    }

    #[test]
    fn the_builder_starts_a_new_filter_as_the_web_app_does_and_shows_each_field_only_where_it_applies() {
        let list = list(true);
        let mut builder = Builder::new(None, &list);
        assert_eq!(builder.title(), NEW_FILTER);
        let rows = builder.rows(2);
        assert_eq!(titles(&rows), ["Name", "Apply When", "Field", "Match", "Value", "Move To", "Travel", "Mark as Read", "Star", "Send Auto-Reply"]);
        // Attachments has no values and two choices of its own.
        builder.set("c/0/field", &Value::Choice("attachments".to_owned())).expect("a field");
        let rows = builder.rows(2);
        assert!(rows.iter().any(|row| row.title == "Attachment"));
        assert!(rows.iter().all(|row| row.title != "Match" && row.title != "Value"));
        builder.set("c/0/attachment", &Value::Choice("without".to_owned())).expect("a choice");
        assert_eq!(builder.simple().conditions[0], Condition { field: Field::Attachments, comparator: Comparator::DoesNotContain, values: Vec::new() });
        // Back to a field with values.
        builder.set("c/0/field", &Value::Choice("sender".to_owned())).expect("a field");
        assert_eq!(builder.simple().conditions[0].comparator, Comparator::Contains);
    }

    #[test]
    fn conditions_and_values_are_added_and_removed_and_each_condition_after_the_first_says_and_or_or() {
        let list = list(true);
        let mut builder = Builder::new(None, &list);
        builder.set("add-condition", &Value::Press).expect("added");
        let heading = |builder: &Builder| builder.rows(1).iter().filter(|row| row.title == "Field").map(|row| row.group.clone()).collect::<Vec<_>>();
        assert_eq!(heading(&builder), ["If", "And"]);
        builder.set("operator", &Value::Choice("any".to_owned())).expect("any");
        assert_eq!(heading(&builder), ["If", "Or"]);
        builder.set("c/1/add-value", &Value::Press).expect("a value");
        builder.set("c/1/v/0", &Value::Text("  a@example.com ".to_owned())).expect("typed");
        builder.set("c/1/v/1", &Value::Text(String::new())).expect("typed");
        assert_eq!(builder.simple().conditions[1].values, ["a@example.com"], "trimmed, empty ones left out");
        builder.set("c/1/v/0/remove", &Value::Press).expect("removed");
        builder.set("c/1/v/0/remove", &Value::Press).expect("the last one stays as an empty row");
        assert_eq!(builder.simple().conditions[1].values, Vec::<String>::new());
        builder.set("c/0/remove", &Value::Press).expect("a condition removed");
        assert_eq!(builder.rows(1).iter().filter(|row| row.title == "Field").count(), 1);
        assert!(builder.set("c/9/field", &Value::Choice("subject".to_owned())).is_err(), "a condition that is gone");
    }

    #[test]
    fn save_is_refused_as_the_web_app_refuses_it_and_the_filter_is_what_the_form_says() {
        let list = list(true);
        let mut builder = Builder::new(None, &list);
        assert_eq!(builder.problem(), Some(FilterRefusal::NoName));
        builder.set("name", &Value::Text(" news ".to_owned())).expect("a name");
        assert_eq!(builder.problem(), Some(FilterRefusal::NameTaken), "another filter's name, case and spaces aside");
        builder.set("name", &Value::Text("Travel mail".to_owned())).expect("a name");
        assert_eq!(builder.problem(), Some(FilterRefusal::ConditionIncomplete));
        builder.set("c/0/v/0", &Value::Text("flight".to_owned())).expect("a value");
        assert_eq!(builder.problem(), Some(FilterRefusal::NoAction));
        builder.set("folder", &Value::Choice("Receipts".to_owned())).expect("a folder");
        builder.set("label/Travel", &Value::Switch(true)).expect("a label");
        builder.set("star", &Value::Switch(true)).expect("star");
        assert_eq!(builder.problem(), None);
        let simple = builder.simple();
        assert_eq!(simple.actions.file_into, ["Receipts", "Travel"], "the folder first");
        assert!(simple.actions.star && !simple.actions.mark_read);
        builder.set("label/Travel", &Value::Switch(false)).expect("a label off");
        assert_eq!(builder.simple().actions.file_into, ["Receipts"]);
        assert!(builder.set("label/Nothing", &Value::Switch(true)).is_err());
        builder.set("folder", &Value::Choice(String::new())).expect("Do Not Move");
        assert!(builder.simple().actions.file_into.is_empty());
    }

    #[test]
    fn an_edited_filter_starts_as_it_is_and_keeps_its_own_name_and_a_free_plan_cannot_turn_the_reply_on() {
        let list = list(false);
        let builder = Builder::new(list.filter("f1"), &list);
        assert_eq!(builder.title(), EDIT_FILTER);
        assert_eq!(builder.problem(), None, "its own name is not another's");
        let rows = builder.rows(1);
        let folder = rows.iter().find(|row| row.title == "Move To").expect("Move To");
        assert!(matches!(&folder.slots[0].control, Control::Choice { selected, options } if selected == "archive" && options[0].title == "Do Not Move" && options.len() == 1 + 4 + 1));
        let mut builder = builder;
        assert_eq!(builder.set("reply-on", &Value::Switch(true)), Err(NOT_SENT_AS_PLAN.to_owned()));
        let reply = rows.iter().find(|row| row.title == "Send Auto-Reply").expect("Send Auto-Reply");
        assert_eq!(reply.meaning, NOT_SENT_AS_PLAN);
    }

    #[test]
    fn a_sieve_filter_starts_from_the_web_apps_template_and_shows_the_lines_proton_found_wrong() {
        let list = list(true);
        let mut script = Script::new(None, &list);
        assert_eq!(script.title(), NEW_SIEVE);
        assert_eq!(script.script(), SIEVE_TEMPLATE);
        assert_eq!(script.problem(), Some(FilterRefusal::NoName));
        script.set("name", &Value::Text("Mine".to_owned())).expect("a name");
        assert_eq!(script.problem(), None);
        script.found(vec![SieveIssue { line: Some(3), message: "unknown command".to_owned() }]);
        assert!(script.rows(1).iter().any(|row| row.meaning == "Line 3: unknown command"));
        script.set("script", &Value::Text("keep;".to_owned())).expect("edited");
        assert!(script.rows(1).iter().all(|row| !row.meaning.starts_with("Line")), "an edit clears what was found");
        let edit = Script::new(list.filter("f2"), &list);
        assert_eq!(edit.title(), EDIT_SIEVE);
        assert_eq!(edit.script(), "require [];");
    }
}
