//! A filter's simple form and its Sieve tree, ported from Proton's web app (WebClients `packages/sieve`:
//! `toSieve/toSieveTree.ts`, `fromSieve/fromSieveTree.ts`, their helpers, `helpers.ts`, `constants.ts`,
//! `interface.ts`, `filterModel.ts`; third_party/upstream.toml). Proton keeps a filter as Sieve; the web app sends a
//! filter made with its builder as the builder's model (`Simple`) and the JSON tree Proton makes the Sieve from
//! (`Tree`), and reads a filter back as simple only when the tree it would write for it is the tree Proton holds
//! (`computeFromTree` in `packages/mail-settings/filters/utils.ts`). Cera does the same, so a filter made here and one
//! made in the web app read alike in both. The trees are compared as the web app compares them, so its quirks are
//! kept on purpose: the last condition alone says whether the `dollar` variable is needed, and the last comment is
//! taken for the comparators' comment.

use serde_json::{Value, json};

/// Proton's two kinds of filter script: version 2 skips spam, and is what the web app writes.
pub const V1: u8 = 1;
pub const V2: u8 = 2;

/// Whether every condition must hold, or one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    All,
    Any,
}

/// What a condition looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Subject,
    Sender,
    Recipient,
    Attachments,
}

/// How a condition's values are matched, as the web app's builder offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparator {
    Contains,
    Is,
    Starts,
    Ends,
    Matches,
    DoesNotContain,
    IsNot,
    DoesNotStart,
    DoesNotEnd,
    DoesNotMatch,
}

/// One condition: a field, how it is matched, and the values (any of which matches); none for attachments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    pub field: Field,
    pub comparator: Comparator,
    pub values: Vec<String>,
}

/// What a filter does to a message it matches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    /// Where it files the message, in order: a folder (`inbox`, `archive`, `spam`, `trash`, or a folder's path) and
    /// labels (their paths), as Proton's Sieve names them.
    pub file_into: Vec<String>,
    pub mark_read: bool,
    pub star: bool,
    /// An automatic answer, in HTML (Proton's paid plans only).
    pub auto_reply: Option<String>,
}

/// A filter made with the builder: its operator, conditions and actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Simple {
    pub operator: Operator,
    pub conditions: Vec<Condition>,
    pub actions: Actions,
}

impl Field {
    pub const ALL: [Field; 4] = [Field::Subject, Field::Sender, Field::Recipient, Field::Attachments];

    /// Proton's value for it (`ConditionType`).
    pub fn value(self) -> &'static str {
        match self {
            Self::Subject => "subject",
            Self::Sender => "sender",
            Self::Recipient => "recipient",
            Self::Attachments => "attachments",
        }
    }

    /// The field or comparator Proton's value names.
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.value() == value)
    }

    /// The builder's words for it (`getConditionTypeLabels`).
    pub fn words(self) -> &'static str {
        match self {
            Self::Subject => "The subject",
            Self::Sender => "The sender",
            Self::Recipient => "The recipient",
            Self::Attachments => "The attachment",
        }
    }

    /// The words of `fromSieveTree` (`LABEL_KEYS`).
    #[cfg(test)]
    fn key_label(self) -> &'static str {
        match self {
            Self::Subject => "Subject",
            Self::Sender => "Sender",
            Self::Recipient => "Recipient",
            Self::Attachments => "Attachments",
        }
    }
}

impl Comparator {
    /// In the builder's order (`COMPARATORS`).
    pub const ALL: [Comparator; 10] = [
        Comparator::Contains,
        Comparator::Is,
        Comparator::Starts,
        Comparator::Ends,
        Comparator::Matches,
        Comparator::DoesNotContain,
        Comparator::IsNot,
        Comparator::DoesNotStart,
        Comparator::DoesNotEnd,
        Comparator::DoesNotMatch,
    ];

    /// Proton's value for it (`ConditionComparator`).
    pub fn value(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Is => "is",
            Self::Starts => "starts",
            Self::Ends => "ends",
            Self::Matches => "matches",
            Self::DoesNotContain => "!contains",
            Self::IsNot => "!is",
            Self::DoesNotStart => "!starts",
            Self::DoesNotEnd => "!ends",
            Self::DoesNotMatch => "!matches",
        }
    }

    /// The field or comparator Proton's value names.
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|comparator| comparator.value() == value)
    }

    /// The builder's words for it (`getComparatorLabels`, the same as `LABEL_KEYS`).
    pub fn words(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Is => "is exactly",
            Self::Starts => "begins with",
            Self::Ends => "ends with",
            Self::Matches => "matches",
            Self::DoesNotContain => "does not contain",
            Self::IsNot => "is not",
            Self::DoesNotStart => "does not begin with",
            Self::DoesNotEnd => "does not end with",
            Self::DoesNotMatch => "does not match",
        }
    }

    /// The comparator it negates, if it is a negation (`ConditionComparatorInvertedMap`).
    fn positive(self) -> (Self, bool) {
        match self {
            Self::DoesNotContain => (Self::Contains, true),
            Self::IsNot => (Self::Is, true),
            Self::DoesNotStart => (Self::Starts, true),
            Self::DoesNotEnd => (Self::Ends, true),
            Self::DoesNotMatch => (Self::Matches, true),
            positive => (positive, false),
        }
    }

    fn negated(self) -> Self {
        match self {
            Self::Contains => Self::DoesNotContain,
            Self::Is => Self::IsNot,
            Self::Starts => Self::DoesNotStart,
            Self::Ends => Self::DoesNotEnd,
            Self::Matches => Self::DoesNotMatch,
            negative => negative,
        }
    }

    /// Sieve's match for a positive comparator (`MATCH_KEYS`); starts and ends are matches with a star.
    fn sieve_match(self) -> &'static str {
        match self {
            Self::Is => "Is",
            Self::Contains => "Contains",
            Self::Matches | Self::Starts | Self::Ends => "Matches",
            _ => "Defaults",
        }
    }
}

impl Operator {
    pub fn value(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Any => "any",
        }
    }

    /// The builder's words for it (`getOperatorLabels`).
    pub fn words(self) -> &'static str {
        match self {
            Self::All => "All conditions must be fulfilled (AND)",
            Self::Any => "One condition must be fulfilled (OR)",
        }
    }

    fn sieve(self) -> &'static str {
        match self {
            Self::All => "AllOf",
            Self::Any => "AnyOf",
        }
    }
}

/// The builder's model as the web app sends it (`convertModel`): each choice with its words.
pub fn simple_json(simple: &Simple) -> Value {
    let pair = |value: &str, label: &str| json!({ "value": value, "label": label });
    json!({
        "Operator": pair(simple.operator.value(), simple.operator.words()),
        "Conditions": simple.conditions.iter().map(|condition| json!({
            "Comparator": pair(condition.comparator.value(), condition.comparator.words()),
            "Type": pair(condition.field.value(), condition.field.words()),
            "Values": condition.values,
        })).collect::<Vec<_>>(),
        "Actions": {
            "FileInto": simple.actions.file_into,
            "Mark": { "Read": simple.actions.mark_read, "Starred": simple.actions.star },
            "Vacation": simple.actions.auto_reply.as_deref().filter(|reply| !reply.is_empty()),
        },
    })
}

/// Escapes Sieve's wildcards (`escapeCharacters`): each `*` and `?` gets a backslash, then every backslash is
/// doubled, the new ones too, as the web app's does.
fn escape_characters(text: &str) -> String {
    let starred: String = text.chars().flat_map(|c| if c == '*' || c == '?' { vec!['\\', c] } else { vec![c] }).collect();
    starred.replace('\\', "\\\\")
}

/// Takes the escapes back (`unescapeCharacters`).
fn unescape_characters(text: &str) -> String {
    let single = text.replace("\\\\", "\\");
    let mut out = String::with_capacity(single.len());
    let mut chars = single.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&next) = chars.peek()
            && (next == '?' || next == '*')
        {
            continue;
        }
        out.push(c);
    }
    out
}

/// A variable's name after `$`: `{` then word characters, dots and underscores, then `}`; its length in bytes.
fn variable_at(text: &str) -> Option<usize> {
    let rest = text.strip_prefix('{')?;
    let end = rest.find('}')?;
    let name = &rest[..end];
    // JavaScript's `\w`: ASCII letters, digits and `_`.
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')).then_some(end + 2)
}

/// A text with Sieve variables in it (`${name}`) kept as text, as `escapeVariables` keeps it: each `$` before one
/// becomes `${dollar}`, and the text a `VariableString`.
fn escape_variables(text: &str) -> Value {
    let mut out = String::with_capacity(text.len());
    let mut found = false;
    let mut at = 0;
    while let Some(offset) = text[at..].find('$') {
        let dollar = at + offset;
        out.push_str(&text[at..dollar]);
        match variable_at(&text[dollar + 1..]) {
            Some(length) => {
                found = true;
                out.push_str("${dollar}");
                out.push_str(&text[dollar + 1..dollar + 1 + length]);
                at = dollar + 1 + length;
            }
            None => {
                out.push('$');
                at = dollar + 1;
            }
        }
    }
    out.push_str(&text[at..]);
    if found { json!({ "Value": out, "Type": "VariableString" }) } else { Value::from(text) }
}

/// The text a value stands for (`unescapeVariables`): a string as it is; a `VariableString` with each `${dollar}`
/// before a variable back to `$`, or none when it uses any other variable (a `${name}` not beginning `dollar`).
fn unescape_variables(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    if value.get("Type").and_then(Value::as_str) != Some("VariableString") {
        return None;
    }
    let text = value.get("Value")?.as_str()?;
    // The web app's first pattern, `\${(?!dollar)[\w._]+}`: any other variable, and the value is not read.
    let mut at = 0;
    while let Some(offset) = text[at..].find("${") {
        let start = at + offset;
        if variable_at(&text[start + 1..]).is_some() && !text[start + 2..].starts_with("dollar") {
            return None;
        }
        at = start + 2;
    }
    // Its second, `\${dollar}({[\w._]+})` replaced by `$$1`, left to right.
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(offset) = text[at..].find("${dollar}") {
        let start = at + offset;
        let after = start + "${dollar}".len();
        match variable_at(&text[after..]) {
            Some(length) => {
                out.push_str(&text[at..start]);
                out.push('$');
                out.push_str(&text[after..after + length]);
                at = after + length;
            }
            None => {
                out.push_str(&text[at..after]);
                at = after;
            }
        }
    }
    out.push_str(&text[at..]);
    Some(out)
}

fn require(requires: &[&str], mandatory: &[&str]) -> Value {
    let mut list: Vec<&str> = Vec::new();
    for name in mandatory.iter().chain(requires) {
        if !list.contains(name) {
            list.push(name);
        }
    }
    json!({ "List": list, "Type": "Require" })
}

fn spamtest() -> [Value; 2] {
    [
        json!({ "Text": "# Generated: Do not run this script on spam messages", "Type": "Comment" }),
        json!({
            "If": {
                "Tests": [
                    { "Name": "vnd.proton.spam-threshold", "Keys": ["*"], "Format": null, "Match": { "Type": "Matches" }, "Type": "Environment" },
                    {
                        "Value": { "Value": "${1}", "Type": "VariableString" },
                        "Flags": [],
                        "Format": { "Type": "ASCIINumeric" },
                        "Match": { "Comparator": "ge", "Type": "GreaterEqualsValue" },
                        "Type": "SpamTest",
                    },
                ],
                "Type": "AllOf",
            },
            "Then": [{ "Type": "Return" }],
            "Type": "If",
        }),
    ]
}

fn attachment_test() -> Value {
    json!({ "Headers": ["X-Attached"], "Type": "Exists" })
}

/// The tree Proton makes a filter's Sieve from, for a simple filter (`toSieveTree`).
pub fn to_tree(simple: &Simple, version: u8) -> Vec<Value> {
    let mut tests = Vec::new();
    let mut comparators = Vec::new();
    let mut dollar_needed = false;
    for condition in &simple.conditions {
        let (comparator, negate) = condition.comparator.positive();
        let values: Vec<String> = condition
            .values
            .iter()
            .map(|value| match comparator {
                Comparator::Starts => format!("{}*", escape_characters(value)),
                Comparator::Ends => format!("*{}", escape_characters(value)),
                _ => value.clone(),
            })
            .collect();
        let keys: Vec<Value> = values.iter().map(|value| escape_variables(value)).collect();
        let matching = comparator.sieve_match();
        let test = match condition.field {
            Field::Sender => address_test(&["From"], &keys, matching),
            Field::Recipient => address_test(&["To", "Cc", "Bcc"], &keys, matching),
            Field::Subject => json!({
                "Headers": ["Subject"],
                "Keys": keys,
                "Match": { "Type": matching },
                "Format": { "Type": "UnicodeCaseMap" },
                "Type": "Header",
            }),
            Field::Attachments => attachment_test(),
        };
        tests.push(if negate { json!({ "Test": test, "Type": "Not" }) } else { test });
        // The web app's: each condition sets it, so the last one says.
        dollar_needed = keys.iter().any(|key| !key.is_string());
        let negation = if negate { "!" } else { "" };
        comparators.push(if condition.field == Field::Attachments {
            format!("{negation}default")
        } else {
            format!("{negation}{}", comparator.value())
        });
    }

    let mut thens = Vec::new();
    for name in &simple.actions.file_into {
        let name = escape_variables(name);
        dollar_needed |= !name.is_string();
        thens.push(json!({ "Name": name, "Type": "FileInto" }));
    }
    if simple.actions.mark_read || simple.actions.star {
        let mut flags = Vec::new();
        if simple.actions.mark_read {
            flags.push("\\Seen");
        }
        if simple.actions.star {
            flags.push("\\Flagged");
        }
        thens.push(json!({ "Flags": flags, "Type": "AddFlag" }));
        thens.push(json!({ "Type": "Keep" }));
    }
    let mut requires = Vec::new();
    if let Some(reply) = simple.actions.auto_reply.as_deref().filter(|reply| !reply.is_empty()) {
        let message = escape_variables(reply);
        dollar_needed |= !message.is_string();
        thens.push(json!({
            "Message": message,
            "Args": { "MIMEType": "text/html" },
            "Type": if version == V1 { "Vacation\\Vacation" } else { "Vacation" },
        }));
        requires.push("vacation");
    }

    let mut tree = Vec::new();
    if version == V2 {
        tree.push(require(&["include", "environment", "variables", "relational", "comparator-i;ascii-numeric", "spamtest"], &[]));
    }
    tree.push(require(&requires, &["fileinto", "imap4flags"]));
    if version == V2 {
        tree.extend(spamtest());
        if dollar_needed {
            tree.push(json!({ "Name": "dollar", "Value": "$", "Flags": [], "Type": "Set" }));
        }
        let mut comment = vec!["/**".to_owned()];
        comment.push(match simple.operator {
            Operator::All => " @type and".to_owned(),
            Operator::Any => " @type or".to_owned(),
        });
        comment.extend(comparators.iter().map(|comparator| format!(" @comparator {comparator}")));
        comment.push("/".to_owned());
        tree.push(json!({ "Text": comment.join("\r\n *"), "Type": "Comment" }));
    }
    tree.push(json!({ "If": { "Tests": tests, "Type": simple.operator.sieve() }, "Then": thens, "Type": "If" }));
    tree
}

fn address_test(headers: &[&str], keys: &[Value], matching: &str) -> Value {
    json!({
        "Headers": headers,
        "Keys": keys,
        "Match": { "Type": matching },
        "Format": { "Type": "UnicodeCaseMap" },
        "Type": "Address",
        "AddressPart": { "Type": "All" },
    })
}

/// The simple filter a tree is, if the web app's reader takes it for one (`fromSieveTree`); none otherwise.
pub fn from_tree(tree: &Value) -> Option<Simple> {
    let nodes = tree.as_array()?;
    fn of<'a>(nodes: &'a [Value], kind: &'a str) -> impl Iterator<Item = &'a Value> {
        nodes.iter().filter(move |node| node.get("Type").and_then(Value::as_str) == Some(kind))
    }
    let of_type = |kind: &'static str| of(nodes, kind);
    if !of_type("Set").all(|node| node.get("Value") == Some(&json!("$")) && node.get("Name") == Some(&json!("dollar"))) {
        return None;
    }
    let ifs: Vec<&Value> = of_type("If").collect();
    let comments: Vec<&Value> = of_type("Comment").collect();
    if ifs.len() > 2 || comments.len() > 2 {
        return None;
    }
    let required = |name: &str| of_type("Require").any(|node| node["List"].as_array().is_some_and(|list| list.iter().any(|item| item == name)));
    if !required("fileinto") || !required("imap4flags") {
        return None;
    }
    let main = ifs.iter().rev().find(|node| truthy(&node["Then"]) && truthy(&node["If"]) && truthy(&node["If"]["Tests"]))?;
    // The web app's test of a comment is asynchronous, so always true: the last comment is taken.
    let comment = match comments.last() {
        Some(node) => Some(parse_comment(node["Text"].as_str().unwrap_or_default())?),
        None => None,
    };

    let operator = match main["If"]["Type"].as_str() {
        Some("AllOf") => Some(Operator::All),
        Some("AnyOf") => Some(Operator::Any),
        _ => None,
    };
    if let Some((Some(kind), _)) = &comment
        && operator != Some(*kind)
    {
        return None;
    }
    let comparators = comment.map(|(_, comparators)| comparators).unwrap_or_default();
    let mut conditions = Vec::new();
    for (index, test) in main["If"]["Tests"].as_array()?.iter().enumerate() {
        conditions.push(parse_condition(test, comparators.get(index).map(String::as_str))?);
    }
    Some(Simple {
        operator: if operator == Some(Operator::All) { Operator::All } else { Operator::Any },
        conditions,
        actions: parse_thens(main["Then"].as_array()?)?,
    })
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false)) && value != &json!("") && value != &json!(0)
}

/// The comparators' comment (`parseComparatorComment`): the operator it names, and each condition's comparator.
fn parse_comment(text: &str) -> Option<(Option<Operator>, Vec<String>)> {
    let annotation = regex::Regex::new(r"\s@(\w*)\s(.*)$").expect("a pattern");
    let mut kind = None;
    let mut comparators = Vec::new();
    for chunk in text.split("\r\n *") {
        let Some(found) = annotation.captures(chunk) else { continue };
        let (name, value) = (&found[1], &found[2]);
        if name == "type" {
            kind = Some(match value {
                "and" => Operator::All,
                "or" => Operator::Any,
                _ => return None,
            });
        }
        if name == "comparator" {
            comparators.push(value.replacen("default", "contains", 1));
        }
    }
    Some((kind, comparators))
}

fn parse_condition(test: &Value, comment: Option<&str>) -> Option<Condition> {
    let comment = comment.map(|comment| match comment.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, comment),
    });
    let negate = test["Type"] == "Not";
    let element = if negate { test.get("Test")? } else { test };
    if let Some((comment_negate, _)) = comment
        && comment_negate != negate
    {
        return None;
    }
    let headers = |key: &str| element["Headers"].as_array().is_some_and(|headers| headers.iter().any(|header| header == key));
    let field = match element["Type"].as_str() {
        Some("Exists") if headers("X-Attached") => Field::Attachments,
        Some("Header") if headers("Subject") => Field::Subject,
        Some("Address") if headers("From") => Field::Sender,
        Some("Address") if ["To", "Cc", "Bcc"].iter().any(|key| headers(key)) => Field::Recipient,
        _ => return None,
    };
    let matching = if field == Field::Attachments {
        "Contains"
    } else {
        element.get("Match").filter(|matching| truthy(matching))?.get("Type")?.as_str()?
    };
    let keys = element["Keys"].as_array().cloned().unwrap_or_default();
    let values: Vec<String> = keys.iter().filter_map(unescape_variables).filter(|value| !value.is_empty()).collect();
    let simple = |name: &str| {
        let positive = match name {
            "Contains" => Comparator::Contains,
            "Is" => Comparator::Is,
            "Matches" => Comparator::Matches,
            "Starts" => Comparator::Starts,
            "Ends" => Comparator::Ends,
            _ => return None,
        };
        Some(if negate { positive.negated() } else { positive })
    };
    let (comparator, values) = match comment.map(|(_, comparator)| comparator) {
        Some(commented @ ("starts" | "ends")) => {
            if matching != "Matches" {
                return None;
            }
            let values = values
                .iter()
                .map(|value| {
                    let unescaped = unescape_characters(value);
                    let mut chars: Vec<char> = unescaped.chars().collect();
                    if commented == "ends" {
                        if !chars.is_empty() {
                            chars.remove(0);
                        }
                    } else {
                        chars.pop();
                    }
                    chars.into_iter().collect()
                })
                .collect();
            (simple(if commented == "ends" { "Ends" } else { "Starts" })?, values)
        }
        Some(commented) if matching.to_lowercase() != commented => return None,
        _ => (simple(matching)?, values),
    };
    Some(Condition { field, comparator, values })
}

fn parse_thens(thens: &[Value]) -> Option<Actions> {
    let mut actions = Actions::default();
    for node in thens {
        match node["Type"].as_str() {
            Some("Discard") => actions.file_into.push("trash".to_owned()),
            Some("AddFlag") => {
                let flags = node["Flags"].as_array();
                let has = |flag: &str| flags.is_some_and(|flags| flags.iter().any(|item| item == flag));
                actions.mark_read = has("\\Seen");
                actions.star = has("\\Flagged");
            }
            Some("FileInto") if truthy(&node["Name"]) => actions.file_into.push(unescape_variables(&node["Name"])?),
            Some("Vacation") if truthy(&node["Message"]) => actions.auto_reply = Some(unescape_variables(&node["Message"])?),
            _ => {}
        }
    }
    Some(actions)
}

/// The simple filter Proton's `tree` is, read as the web app reads it (`computeFromTree`): only when the tree it
/// writes for that filter is the same, comments aside. Any other filter is a Sieve one.
pub fn simple_of(tree: &Value, version: u8) -> Option<Simple> {
    let simple = from_tree(tree)?;
    if !valid(&simple) {
        return None;
    }
    let without_comments = |nodes: &[Value]| -> Vec<Value> { nodes.iter().filter(|node| node["Type"] != "Comment").cloned().collect() };
    (without_comments(&to_tree(&simple, version)) == without_comments(tree.as_array()?)).then_some(simple)
}

/// What `validateSimpleRepresentation` asks of a simple filter that a typed one could lack.
fn valid(simple: &Simple) -> bool {
    simple.conditions.iter().all(|condition| condition.comparator.positive().0.sieve_match() != "Defaults")
}

/// A simple filter as `fromSieveTree` gives it, for comparing with Proton's fixtures.
#[cfg(test)]
fn reader_json(simple: &Simple) -> Value {
    use serde_json::Map;
    let pair = |value: &str, label: &str| json!({ "value": value, "label": label });
    let mut actions = Map::new();
    actions.insert("FileInto".into(), json!(simple.actions.file_into));
    actions.insert("Mark".into(), json!({ "Read": simple.actions.mark_read, "Starred": simple.actions.star }));
    if let Some(reply) = &simple.actions.auto_reply {
        actions.insert("Vacation".into(), json!(reply));
    }
    json!({
        "Operator": match simple.operator {
            Operator::All => pair("all", "All"),
            Operator::Any => pair("any", "Any"),
        },
        "Conditions": simple.conditions.iter().map(|condition| json!({
            "Type": pair(condition.field.value(), condition.field.key_label()),
            "Comparator": pair(condition.comparator.value(), condition.comparator.words()),
            "Values": condition.values,
        })).collect::<Vec<_>>(),
        "Actions": Value::Object(actions),
    })
}

/// A fixture's simple filter (Proton's `SimpleObject`) as Cera's.
#[cfg(test)]
fn from_fixture(simple: &Value) -> Simple {
    let operator = if simple["Operator"]["value"] == "all" { Operator::All } else { Operator::Any };
    let conditions = simple["Conditions"]
        .as_array()
        .expect("conditions")
        .iter()
        .map(|condition| Condition {
            field: Field::from_value(condition["Type"]["value"].as_str().expect("a type")).expect("a field"),
            comparator: Comparator::from_value(condition["Comparator"]["value"].as_str().expect("a comparator")).expect("known"),
            values: condition["Values"].as_array().expect("values").iter().map(|value| value.as_str().expect("text").to_owned()).collect(),
        })
        .collect();
    let actions = &simple["Actions"];
    Simple {
        operator,
        conditions,
        actions: Actions {
            file_into: actions["FileInto"].as_array().expect("file into").iter().map(|name| name.as_str().expect("a name").to_owned()).collect(),
            mark_read: actions["Mark"]["Read"].as_bool().unwrap_or(false),
            star: actions["Mark"]["Starred"].as_bool().unwrap_or(false),
            auto_reply: actions["Vacation"].as_str().map(str::to_owned),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn special_values() -> Vec<String> {
        vec![
            r#"double "quote" and \ backslash"#.into(),
            "* and ?".into(),
            "${recipient}".into(),
            "Æ Ø Å".into(),
            "😀🚀".into(),
            "  leading and trailing  ".into(),
            "x".repeat(5000),
        ]
    }

    fn one_condition(field: Field, comparator: Comparator, values: Vec<String>) -> Simple {
        Simple {
            operator: Operator::All,
            conditions: vec![Condition { field, comparator, values }],
            actions: Actions { file_into: vec!["archive".into()], ..Actions::default() },
        }
    }

    fn assert_round_trip(simple: &Simple, version: u8) {
        let tree = Value::from(to_tree(simple, version));
        assert_eq!(from_tree(&tree).as_ref(), Some(simple), "from_tree version {version}");
        assert_eq!(simple_of(&tree, version).as_ref(), Some(simple), "simple_of version {version}");
    }

    /// Proton's own fixtures for the web app's writer and reader (WebClients `packages/sieve/fixtures`), as JSON.
    fn fixtures() -> Value {
        serde_json::from_str(include_str!("sieve_fixtures.json")).expect("the fixtures")
    }

    /// The tree written for each of Proton's simple filters is Proton's own (`toTree.test.ts`).
    #[test]
    fn the_tree_written_is_protons() {
        let fixtures = fixtures();
        for (name, version) in [
            ("archive", V1),
            ("folder", V1),
            ("v2", V2),
            ("v1StartsEndsTest", V1),
            ("v2StartsEndsTest", V2),
            ("v2Attachments", V2),
            ("v2Vacation", V2),
            ("v2From", V2),
            ("v2Complex", V2),
            ("v2EscapeVariables", V2),
        ] {
            let simple = from_fixture(&fixtures[name]["simple"]);
            assert_eq!(Value::from(to_tree(&simple, version)), fixtures[name]["tree"], "{name}");
        }
    }

    /// Each of Proton's trees reads as the web app reads it, or not at all where the web app's reader gives nothing
    /// (`fromTree.test.ts`).
    #[test]
    fn a_tree_reads_as_the_web_app_reads_it() {
        let fixtures = fixtures();
        for name in ["folder", "v2", "v1StartsEndsTest", "v2StartsEndsTest", "v2Attachments", "v2Vacation", "v2From", "v2Complex", "v2EscapeVariables"] {
            let read = from_tree(&fixtures[name]["tree"]).unwrap_or_else(|| panic!("{name} reads"));
            assert_eq!(reader_json(&read), fixtures[name]["simple"], "{name}");
        }
        for name in ["v2VacationDouble", "v2VariableManyConditionsComplex", "v2InvalidStructure", "v2SpamOnly"] {
            assert_eq!(from_tree(&fixtures[name]["tree"]), None, "{name}");
        }
    }

    /// A filter made with the builder is read back as simple; a tree the builder would not write (two auto-replies,
    /// a spam-only filter, a script of many ifs) is Sieve.
    #[test]
    fn only_a_tree_the_builder_writes_is_simple() {
        let fixtures = fixtures();
        for (name, version) in [("v2", V2), ("v2Complex", V2), ("v2Vacation", V2), ("v2EscapeVariables", V2), ("archive", V1)] {
            assert!(simple_of(&fixtures[name]["tree"], version).is_some(), "{name} is simple");
        }
        for name in ["v2VacationDouble", "v2SpamOnly", "v2InvalidStructure", "v2VariableManyConditionsComplex"] {
            assert!(simple_of(&fixtures[name]["tree"], V2).is_none(), "{name} is Sieve");
        }
        assert!(simple_of(&Value::Null, V2).is_none(), "no tree");
    }

    #[test]
    fn variables_and_wildcards_escape_and_come_back() {
        assert_eq!(escape_variables("plain $5 text"), json!("plain $5 text"));
        assert_eq!(escape_variables("a ${name} b"), json!({ "Value": "a ${dollar}{name} b", "Type": "VariableString" }));
        assert_eq!(unescape_variables(&json!({ "Value": "a ${dollar}{name} b", "Type": "VariableString" })).as_deref(), Some("a ${name} b"));
        assert_eq!(unescape_variables(&json!({ "Value": "a ${other} b", "Type": "VariableString" })), None, "another variable");
        assert_eq!(escape_characters("a*b?c\\"), "a\\\\*b\\\\?c\\\\");
        assert_eq!(unescape_characters(&escape_characters("plain")), "plain");
    }

    fn subject(comparator: Comparator, values: &[&str]) -> Simple {
        Simple {
            operator: Operator::All,
            conditions: vec![Condition { field: Field::Subject, comparator, values: values.iter().map(|value| (*value).to_owned()).collect() }],
            actions: Actions { file_into: vec!["archive".into()], ..Actions::default() },
        }
    }

    /// Where the web app's own round trip falls short, Cera's does the same, on purpose: a filter that does not come
    /// back is read as a Sieve one, never changed.
    ///
    /// Version 1 has no comparator comment, so `starts`, `ends` and their negations read back as `matches` and
    /// `does not match`, keeping the wildcard: `fromSieveTree` takes the comparator from the match alone
    /// (`fromSieveTree.helpers.ts:162-170`), and Proton's own fixture reads a V1 `starts with*` as `matches`
    /// (`fixtures/v1StartsEndsTest.ts:13-21,67-76`, tested in `fromTree.test.ts:29-33`). The tree it writes for that
    /// is the same, so the filter stays simple (`computeFromTree`, `mail-settings/filters/utils.ts:12-23`).
    #[test]
    fn version_one_reads_starts_and_ends_as_matches() {
        for (written, read, value) in [
            (Comparator::Starts, Comparator::Matches, "news*"),
            (Comparator::Ends, Comparator::Matches, "*news"),
            (Comparator::DoesNotStart, Comparator::DoesNotMatch, "news*"),
            (Comparator::DoesNotEnd, Comparator::DoesNotMatch, "*news"),
        ] {
            let tree = Value::from(to_tree(&subject(written, &["news"]), V1));
            let simple = simple_of(&tree, V1).unwrap_or_else(|| panic!("{written:?} stays simple"));
            assert_eq!(simple.conditions[0].comparator, read, "{written:?} reads as {read:?}");
            assert_eq!(simple.conditions[0].values, vec![value.to_owned()], "{written:?} keeps its wildcard");
            assert_eq!(Value::from(to_tree(&simple, V1)), tree, "{written:?} writes the same tree again");
        }
        // Version 2 has the comment, so the same filters come back as they were.
        for comparator in [Comparator::Starts, Comparator::Ends, Comparator::DoesNotStart, Comparator::DoesNotEnd] {
            let filter = subject(comparator, &["news"]);
            assert_eq!(simple_of(&Value::from(to_tree(&filter, V2)), V2), Some(filter), "{comparator:?} in V2");
        }
    }

    /// Version 1 writes an auto-reply as `Vacation\Vacation` (`toSieveTree.helpers.ts:21-27`), and the reader takes
    /// only `Vacation` (`fromSieveTree.helpers.ts:368`), so the web app drops it on reading; the tree it would write
    /// again then lacks the reply, and the filter is a Sieve one (`utils.ts:12-23`). Cera does the same.
    #[test]
    fn a_version_one_auto_reply_is_not_read_back() {
        let mut filter = subject(Comparator::Contains, &["news"]);
        filter.actions.auto_reply = Some("<p>Away</p>".into());
        let tree = Value::from(to_tree(&filter, V1));
        assert!(tree.to_string().contains("Vacation\\\\Vacation"), "the writer's name: {tree}");
        assert_eq!(from_tree(&tree).expect("reads").actions.auto_reply, None, "the reader does not know it");
        assert_eq!(simple_of(&tree, V1), None, "so the filter is Sieve");
        // Version 2 writes `Vacation`, and the reply comes back.
        assert_eq!(simple_of(&Value::from(to_tree(&filter, V2)), V2), Some(filter));
    }

    /// A `starts` value ending in a backslash loses it on reading: the writer doubles the backslash and adds `*`
    /// (`helpers.ts:17`, `toSieveTree.helpers.ts:93-96`), and `unescapeCharacters` (`helpers.ts:22`) takes `a\\*`
    /// as an escaped star, so `fromSieveTree` cuts one character too many (`fromSieveTree.helpers.ts:148-154`). The
    /// tree written for what is read differs, so the web app calls the filter Sieve; Cera does the same.
    #[test]
    fn a_starts_value_ending_in_a_backslash_is_read_as_the_web_app_reads_it() {
        let filter = subject(Comparator::Starts, &["a\\"]);
        let tree = Value::from(to_tree(&filter, V2));
        assert_eq!(tree[5]["If"]["Tests"][0]["Keys"], json!(["a\\\\*"]));
        let read = from_tree(&tree).expect("reads");
        assert_eq!(read.conditions[0].values, vec!["a".to_owned()], "the backslash is gone");
        assert_eq!(simple_of(&tree, V2), None, "so the filter is Sieve");
        // A backslash inside the value is kept.
        let inside = subject(Comparator::Starts, &["a\\b"]);
        assert_eq!(simple_of(&Value::from(to_tree(&inside, V2)), V2), Some(inside));
    }

    /// Empty condition values are dropped on reading, for every comparator but `starts` and `ends` (whose wildcard
    /// makes them `*`): `values.map(unescapeVariables).filter(isTruthy)` (`fromSieveTree.helpers.ts:141`, `isTruthy`
    /// is `!!t`, `packages/utils/src/isTruthy.ts:1-3`) runs before the comparator is looked at. A list mixing an empty
    /// and a non-empty value then writes a different tree, and the web app calls the filter Sieve; Cera does the same.
    #[test]
    fn empty_values_are_dropped_as_the_web_app_drops_them() {
        let mixed = subject(Comparator::Contains, &["", "news"]);
        let tree = Value::from(to_tree(&mixed, V2));
        assert_eq!(from_tree(&tree).expect("reads").conditions[0].values, vec!["news".to_owned()]);
        assert_eq!(simple_of(&tree, V2), None, "so the filter is Sieve");
        // `starts` and `ends` write `*` for an empty value, which is not empty, so the list comes back whole.
        for comparator in [Comparator::Starts, Comparator::Ends] {
            let filter = subject(comparator, &["", "news"]);
            assert_eq!(simple_of(&Value::from(to_tree(&filter, V2)), V2), Some(filter), "{comparator:?}");
        }
    }

    #[test]
    fn a_simple_filter_goes_as_the_web_app_sends_it() {
        let simple = Simple {
            operator: Operator::All,
            conditions: vec![Condition { field: Field::Sender, comparator: Comparator::Is, values: vec!["news@example.com".into()] }],
            actions: Actions { file_into: vec!["archive".into()], ..Actions::default() },
        };
        let sent = simple_json(&simple);
        assert_eq!(sent["Operator"], json!({ "value": "all", "label": "All conditions must be fulfilled (AND)" }));
        assert_eq!(sent["Conditions"][0]["Type"], json!({ "value": "sender", "label": "The sender" }));
        assert_eq!(sent["Conditions"][0]["Comparator"], json!({ "value": "is", "label": "is exactly" }));
        assert_eq!(sent["Actions"], json!({ "FileInto": ["archive"], "Mark": { "Read": false, "Starred": false }, "Vacation": null }));
    }

    #[test]
    fn special_values_round_trip_in_both_versions() {
        for version in [V1, V2] {
            let simple = Simple {
                operator: Operator::Any,
                conditions: vec![
                    Condition { field: Field::Subject, comparator: Comparator::Contains, values: special_values() },
                    Condition {
                        field: Field::Sender,
                        comparator: Comparator::Matches,
                        values: vec!["*".into(), "?".into(), "\\".into(), "${name}".into()],
                    },
                ],
                actions: Actions {
                    file_into: vec!["archive".into(), "Æ label".into()],
                    mark_read: true,
                    star: true,
                    auto_reply: None,
                },
            };
            assert_round_trip(&simple, version);
        }
    }

    #[test]
    fn every_comparator_round_trips_in_version_two() {
        for comparator in Comparator::ALL {
            let simple = one_condition(Field::Subject, comparator, special_values());
            assert_round_trip(&simple, V2);
        }
    }

    #[test]
    fn every_condition_field_round_trips_in_both_versions() {
        for version in [V1, V2] {
            for field in Field::ALL {
                let values = if field == Field::Attachments { Vec::new() } else { vec!["value".into()] };
                assert_round_trip(&one_condition(field, Comparator::Contains, values), version);
            }
            assert_round_trip(&one_condition(Field::Attachments, Comparator::DoesNotContain, Vec::new()), version);
        }
    }
}
