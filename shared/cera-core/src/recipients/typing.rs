//! What a recipient field does with what is typed in it (DESIGN.md, "The composer", Recipients), the same on GNOME and
//! the Mac: a comma, a semicolon or a line end after addresses makes tokens of them, what is left staying as text; and
//! the list under the field, a list on Go To's engine (`quickpick`) that keeps Go To's rules: every open account's
//! contacts and groups ranked by what is typed, those in the field left out, and the address typed, where no row is it,
//! as the last row, so what Enter makes is on the screen.

use std::sync::Arc;
use std::time::SystemTime;

use quickpick::{Candidate, Entry, Kind, Query, Ranker};

use super::{Address, Suggestion, SuggestionKind, Wanted};
use crate::core::OpenAccount;

/// At most this many rows show under the field.
pub const ROWS: usize = 8;

/// `text` split at its last comma, semicolon or line end outside quotes and angle brackets, if it has one.
pub fn split_last(text: &str) -> Option<(&str, &str)> {
    let (mut quoted, mut angled) = (false, false);
    let mut last = None;
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angled = true,
            '>' if !quoted => angled = false,
            ',' | ';' | '\n' | '\r' if !quoted && !angled => last = Some(at),
            _ => {}
        }
    }
    last.map(|at| (&text[..at], &text[at + 1..]))
}

/// What typing `text` into a field makes: the addresses before its last separator, each a token now, and the text the
/// field keeps (what in them is no address, then what follows the separator). None where nothing is made a token.
pub fn typed(text: &str) -> Option<(Vec<Address>, String)> {
    let (head, tail) = split_last(text)?;
    let (found, rest) = super::addresses(head);
    if found.is_empty() {
        return None;
    }
    let mut left = rest.join(", ");
    if !left.is_empty() {
        left.push_str(", ");
    }
    left.push_str(tail.trim_start());
    Some((found, left))
}

/// "1 member", "3 members".
pub fn members_count(count: usize) -> String {
    if count == 1 { "1 member".to_owned() } else { format!("{count} members") }
}

/// A row of the list under a field: a suggestion, or the address typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Suggestion(Suggestion),
    Typed(Address),
}

/// What a row says: its title, the line under it, its kind dim at its end ("Person", "Group", "Address"), and what a
/// screen reader says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceWords {
    pub title: String,
    pub detail: Option<String>,
    pub kind: &'static str,
    pub spoken: String,
}

impl Choice {
    pub fn words(&self) -> ChoiceWords {
        let (title, detail, kind) = match self {
            Choice::Suggestion(suggestion) => match &suggestion.kind {
                SuggestionKind::Person { email, .. } => {
                    let title = if suggestion.name.is_empty() { email.clone() } else { suggestion.name.clone() };
                    let detail = (!title.eq_ignore_ascii_case(email)).then(|| email.clone());
                    (title, detail, "Person")
                }
                SuggestionKind::Group { members } => (suggestion.name.clone(), Some(members_count(members.len())), "Group"),
            },
            Choice::Typed(address) if address.name.is_empty() => (address.email.clone(), None, "Address"),
            Choice::Typed(address) => (address.name.clone(), Some(address.email.clone()), "Address"),
        };
        let spoken = [Some(title.as_str()), detail.as_deref(), Some(kind)].into_iter().flatten().collect::<Vec<_>>().join(", ");
        ChoiceWords { title, detail, kind, spoken }
    }

    /// The token taking it makes.
    pub fn wanted(&self) -> Wanted {
        match self {
            Choice::Typed(address) => Wanted::Person(address.clone()),
            Choice::Suggestion(suggestion) => match &suggestion.kind {
                SuggestionKind::Person { email, .. } => {
                    let name = if suggestion.name.eq_ignore_ascii_case(email) { String::new() } else { suggestion.name.clone() };
                    Wanted::Person(Address { name, email: email.clone() })
                }
                SuggestionKind::Group { members } => {
                    Wanted::Group { name: suggestion.name.clone(), members: members.clone(), total: members.len() as u64 }
                }
            },
        }
    }
}

/// What the fields complete from, gathered once as a composer opens, and folded for the engine.
#[derive(Default)]
pub struct Completion {
    suggestions: Vec<Suggestion>,
    candidates: Vec<Candidate>,
}

impl Completion {
    pub fn new(suggestions: Vec<Suggestion>) -> Self {
        let candidates = suggestions
            .iter()
            .enumerate()
            .map(|(at, suggestion)| {
                let entry = Entry::new(at.to_string(), Kind::Place, suggestion.name.clone());
                let entry = match &suggestion.kind {
                    SuggestionKind::Person { email, .. } => entry.detail(email.clone()).aliases([email.clone()]),
                    SuggestionKind::Group { members } => {
                        entry.detail(members_count(members.len())).terms(members.iter().map(|member| member.email.clone()))
                    }
                };
                Candidate::new(entry)
            })
            .collect();
        Self { suggestions, candidates }
    }

    /// The rows for `text`: the contacts and groups it matches, ranked by the engine, those the field holds already
    /// (`held` addresses, `held_groups` by name) left out; then, last, the address typed if no row is it.
    pub fn choices(&self, text: &str, held: &[String], held_groups: &[String]) -> Vec<Choice> {
        let mut rows: Vec<Choice> = self
            .ranked(text)
            .into_iter()
            .filter(|suggestion| match &suggestion.kind {
                SuggestionKind::Person { email, .. } => !held.iter().any(|known| known.eq_ignore_ascii_case(email)),
                SuggestionKind::Group { .. } => !held_groups.contains(&suggestion.name),
            })
            .take(ROWS)
            .cloned()
            .map(Choice::Suggestion)
            .collect();
        if let Some(address) = super::address(text) {
            let listed = rows.iter().any(|row| {
                matches!(row, Choice::Suggestion(Suggestion { kind: SuggestionKind::Person { email, .. }, .. })
                    if email.eq_ignore_ascii_case(&address.email))
            });
            if !listed && !held.iter().any(|known| known.eq_ignore_ascii_case(&address.email)) {
                rows.push(Choice::Typed(address));
            }
        }
        rows
    }
}

impl Completion {
    /// The people (one row per address, no groups) `text` matches, ranked by the engine as [`Completion::choices`]
    /// ranks them, at most `most`, recipients or not: the suggestions of an @mention in the text
    /// (`crate::mentions`).
    pub fn people(&self, text: &str, most: usize) -> Vec<&Suggestion> {
        self.ranked(text).into_iter().filter(|suggestion| matches!(suggestion.kind, SuggestionKind::Person { .. })).take(most).collect()
    }

    /// The suggestions `text` matches, best first: the engine's order (the name, then an address's words), except that
    /// what is typed as an address ("@" in it) puts the contacts' addresses it is, then those it begins, ahead of the
    /// rest. The engine folds "@" and "." to spaces, so "jakob@hviid" is "jakob hviid", the whole name of a contact
    /// "Jakob Hviid" with all of their addresses, and the first of them would be highlighted, not the one typed
    /// (the maintainer, 2027-01-02, D-0147). What Enter takes is then the address on the screen, where one was typed.
    fn ranked(&self, text: &str) -> Vec<&Suggestion> {
        let query = Query::parse(text);
        if text.trim().is_empty() || query.commands_only {
            return Vec::new();
        }
        let store = quickpick::Store::new();
        let hits = Ranker::new(&store, SystemTime::now()).rank(&query, &self.candidates);
        let mut found: Vec<&Suggestion> =
            hits.iter().filter_map(|hit| hit.entry.id.parse::<usize>().ok().and_then(|at| self.suggestions.get(at))).collect();
        let typed = text.trim().trim_matches(['<', '>']).to_lowercase();
        if typed.contains('@') {
            let step = |suggestion: &Suggestion| match &suggestion.kind {
                SuggestionKind::Person { email, .. } => {
                    let email = email.to_lowercase();
                    if email == typed {
                        0
                    } else if email.starts_with(&typed) {
                        1
                    } else {
                        2
                    }
                }
                SuggestionKind::Group { .. } => 2,
            };
            // A stable sort: within a step the engine's order stays.
            found.sort_by_key(|suggestion| step(suggestion));
        }
        found
    }
}

/// Whether a token for `wanted` adds anything to a field holding `held`: an address once, a group while one of its
/// members is not there yet.
pub fn adds(wanted: &Wanted, held: &[String]) -> bool {
    let new = |email: &str| !held.iter().any(|known| known.eq_ignore_ascii_case(email));
    match wanted {
        Wanted::Person(address) => new(&address.email),
        Wanted::Group { members, .. } => members.iter().any(|member| new(&member.email)),
    }
}

/// What a token shows of a recipient, every word the core's: its title (a person by `named`, the card's name where
/// the address is on one, else the name given or the address; a group by its name and how many it goes to), its
/// tooltip (the address and how mail to it goes; a group's members each with theirs), what a screen reader says, and
/// its look: `lock` (end to end, or password protected), `warning`, `error`, `checking`, `unchecked` or `plain`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenWords {
    pub title: String,
    pub tip: String,
    pub spoken: String,
    pub look: &'static str,
}

/// "Anna Berg <anna@example.com>", or the address alone.
pub fn written(address: &Address) -> String {
    if address.name.is_empty() { address.email.clone() } else { format!("{} <{}>", address.name, address.email) }
}

pub fn token_words(wanted: &Wanted, protection: &super::Protection, members: &[super::Person], named: &dyn Fn(&Address) -> String) -> TokenWords {
    use super::Protection;
    let look = match protection {
        Protection::EndToEnd { .. } | Protection::PasswordProtected => "lock",
        Protection::Problem(_) => "warning",
        Protection::Invalid(_) => "error",
        Protection::Checking => "checking",
        Protection::NotChecked => "unchecked",
        Protection::Plain { .. } => "plain",
    };
    let (title, detail) = match wanted {
        Wanted::Person(address) if named(address).is_empty() => (address.email.clone(), address.email.clone()),
        Wanted::Person(address) => (named(address), written(address)),
        Wanted::Group { name, members: wanted, .. } => {
            let detail = if members.is_empty() {
                wanted.iter().map(written).collect::<Vec<_>>().join("\n")
            } else {
                members.iter().map(|member| format!("{}: {}", member.email, member.protection.words())).collect::<Vec<_>>().join("\n")
            };
            (format!("{name} ({})", wanted.len()), detail)
        }
    };
    let tip = match wanted {
        Wanted::Group { .. } => detail,
        Wanted::Person(_) => format!("{detail}\n{}", protection.words()),
    };
    let spoken = format!("{title}, {}", protection.words());
    TokenWords { title, tip, spoken, look }
}

/// A choice of a token's menu: its words, its act (`edit`, `copy`, `show-contact`, `optional`, `move-to`, `remove`),
/// the field a Move to goes to, and its section (a line between sections).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub words: String,
    pub act: &'static str,
    pub target: Option<&'static str>,
    pub section: u32,
}

/// A token's menu, the one order and the one set of words on every platform (a secondary click, the menu key): Edit,
/// Copy Address (Copy Addresses for a group), Show Contact for a person who is a contact; for an event's attendee
/// (`attendee`: whether they are optional now) Make Optional or Make Required; then Move to each of the composer's
/// `others` fields, and Remove.
pub fn token_menu(group: bool, contact: bool, attendee: Option<bool>, others: &[super::Field]) -> Vec<MenuEntry> {
    let entry = |words: &str, act: &'static str, target: Option<&'static str>, section: u32| MenuEntry { words: words.to_owned(), act, target, section };
    let mut menu = vec![entry("Edit", "edit", None, 0), entry(if group { "Copy Addresses" } else { "Copy Address" }, "copy", None, 0)];
    if contact && !group {
        menu.push(entry("Show Contact", "show-contact", None, 0));
    }
    if let Some(optional) = attendee.filter(|_| !group) {
        menu.push(entry(if optional { "Make Required" } else { "Make Optional" }, "optional", None, 0));
    }
    for other in others {
        let name = other.name();
        menu.push(entry(&format!("Move to {name}"), "move-to", Some(name), 1));
    }
    menu.push(entry("Remove", "remove", None, 2));
    menu
}

/// What a field holds a token as: the person or group it names, from the token the draft has.
pub fn wanted_of(token: &super::Token) -> Wanted {
    match token {
        super::Token::Person(person) => Wanted::Person(Address { name: person.name.clone(), email: person.email.clone() }),
        super::Token::Group { name, members, total } => Wanted::Group {
            name: name.clone(),
            members: members.iter().map(|member| Address { name: member.name.clone(), email: member.email.clone() }).collect(),
            total: *total,
        },
    }
}

/// The draft's token for what a field holds: a person by address, a group by name.
pub fn token_for<'a>(wanted: &Wanted, tokens: &'a [super::Token]) -> Option<&'a super::Token> {
    tokens.iter().find(|token| match (token, wanted) {
        (super::Token::Person(person), Wanted::Person(address)) => person.email.eq_ignore_ascii_case(&address.email),
        (super::Token::Group { name, .. }, Wanted::Group { name: wanted, .. }) => name == wanted,
        _ => false,
    })
}

/// Whether mail can go to what a field holds, as its token stands: a person not yet checked can (its check is under
/// way), one mail cannot go to cannot; a group while one member can.
pub fn sendable(wanted: &Wanted, token: Option<&super::Token>) -> bool {
    match (wanted, token) {
        (Wanted::Person(_), None) => true,
        (Wanted::Person(_), Some(token)) => token.protection().can_send(),
        (Wanted::Group { .. }, Some(super::Token::Group { members, .. })) => members.iter().any(|member| member.protection.can_send()),
        (Wanted::Group { .. }, _) => false,
    }
}

/// What the recipient fields complete from: every open account's contacts and groups (the SDK's suggestions, from
/// the store, no request), merged by [`super::merge_suggestions`], the account chosen in Save Contacts In first.
pub async fn merged_suggestions(accounts: &[Arc<OpenAccount>], save_in: Option<&str>) -> Vec<Suggestion> {
    let mut per_account = Vec::with_capacity(accounts.len());
    for account in accounts {
        per_account.push((account.user_id.clone(), account.recipient_suggestions().await.unwrap_or_default()));
    }
    super::merge_suggestions(per_account, save_in)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tokens_menu_is_one_order_in_three_sections() {
        use super::token_menu;
        use crate::recipients::Field;
        let words = |menu: Vec<super::MenuEntry>| menu.into_iter().map(|entry| (entry.section, entry.words)).collect::<Vec<_>>();
        let person = token_menu(false, false, None, &[Field::Cc, Field::Bcc]);
        assert_eq!(words(person), [(0, "Edit".into()), (0, "Copy Address".into()), (1, "Move to Cc".into()), (1, "Move to Bcc".into()), (2, "Remove".into())]);
        let contact = token_menu(false, true, Some(false), &[Field::To]);
        assert_eq!(words(contact), [(0, "Edit".into()), (0, "Copy Address".into()), (0, "Show Contact".into()), (0, "Make Optional".into()), (1, "Move to To".into()), (2, "Remove".into())]);
        let group = token_menu(true, true, Some(true), &[]);
        assert_eq!(words(group), [(0, "Edit".into()), (0, "Copy Addresses".into()), (2, "Remove".into())], "a group has no contact and no role");
    }

    use super::*;

    #[test]
    fn a_separator_inside_a_name_is_no_separator() {
        assert_eq!(split_last("anna@example.com, bo"), Some(("anna@example.com", " bo")));
        assert_eq!(split_last("\"Berg, Anna\" <anna@example.com>"), None);
        assert_eq!(split_last("a@x.ch; b@x.ch\n"), Some(("a@x.ch; b@x.ch", "")));
        assert_eq!(split_last("anna"), None);
    }

    #[test]
    fn typing_a_comma_makes_tokens_and_keeps_the_rest() {
        let (found, left) = typed("anna@example.com, not one, bo").unwrap();
        assert_eq!(found.iter().map(|address| address.email.as_str()).collect::<Vec<_>>(), ["anna@example.com"]);
        assert_eq!(left, "not one, bo");
        assert_eq!(typed("anna"), None);
        assert_eq!(typed("just words, more"), None);
    }

    fn person(name: &str, email: &str) -> Suggestion {
        Suggestion { key: email.into(), name: name.into(), kind: SuggestionKind::Person { email: email.into(), proton: false } }
    }

    #[test]
    fn the_list_ranks_what_is_typed_and_ends_with_the_address() {
        let completion = Completion::new(vec![
            person("Anna Berg", "anna@example.com"),
            person("Bo Lund", "bo@example.com"),
            Suggestion { key: "g".into(), name: "Team".into(), kind: SuggestionKind::Group { members: vec![Address { name: String::new(), email: "anna@example.com".into() }] } },
        ]);
        let rows = completion.choices("anna", &[], &[]);
        assert!(matches!(&rows[0], Choice::Suggestion(found) if found.name == "Anna Berg"));
        assert!(completion.choices("anna", &["ANNA@example.com".into()], &[]).iter().all(|row| !matches!(row, Choice::Suggestion(found) if found.name == "Anna Berg")));
        let typed = completion.choices("cy@example.com", &[], &[]);
        assert_eq!(typed.last().map(Choice::words).map(|words| words.kind), Some("Address"));
        assert_eq!(rows[0].words().spoken, "Anna Berg, anna@example.com, Person");
        assert!(completion.choices("  ", &[], &[]).is_empty());
    }

    #[test]
    fn a_typed_address_finds_its_own_row_first() {
        // The contact's name, folded ("jakob hviid phd"), is the very text an address typed folds to.
        let completion = Completion::new(vec![
            person("Jakob Hviid, PhD", "jakob.hviid@work.example"),
            person("Jakob Hviid, PhD", "jakob@hviid.dk"),
            person("Jakob Hviid, PhD", "jakob@hviid.phd"),
            person("Jakob Hansen", "jakob@hansen.example"),
        ]);
        let emails = |text: &str| -> Vec<String> {
            completion
                .choices(text, &[], &[])
                .iter()
                .filter_map(|row| match row {
                    Choice::Suggestion(Suggestion { kind: SuggestionKind::Person { email, .. }, .. }) => Some(email.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(emails("jakob@hviid.phd").first().map(String::as_str), Some("jakob@hviid.phd"));
        let begun = emails("jakob@hviid");
        assert!(begun[..2].iter().all(|email| email.starts_with("jakob@hviid.")), "the addresses it begins first: {begun:?}");
        assert_eq!(emails("jakob@hviid.d").first().map(String::as_str), Some("jakob@hviid.dk"), "a start of the address");
        assert_eq!(emails("JAKOB@hviid.phd").first().map(String::as_str), Some("jakob@hviid.phd"), "case is no matter");
    }

    #[test]
    fn a_token_is_added_once() {
        let anna = Wanted::Person(Address { name: String::new(), email: "anna@example.com".into() });
        assert!(adds(&anna, &[]));
        assert!(!adds(&anna, &["Anna@Example.com".into()]));
    }
}
