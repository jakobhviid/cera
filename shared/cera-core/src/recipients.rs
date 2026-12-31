//! A draft's recipients as the composer shows them: To, Cc and Bcc as tokens, a person or a contact group, each
//! with Proton's encryption state (DESIGN.md, "The composer"). The SDK checks an address once it is on the draft
//! (its keys from Proton, then how mail to it goes: its privacy lock) and tells of each result; this module turns
//! the SDK's states into Cera's, so GNOME and the Mac read the same, and guards what the SDK leaves unsettled
//! (ARCHITECTURE.md, "Using the SDK").
//!
//! - **What the composer offers** while one types: [`OpenAccount::recipient_suggestions`], the SDK's suggestions
//!   for a composer (each contact's addresses, the most recently written to first, and the contact groups), read
//!   from the store with no request.
//! - **What the composer reads** from typed or pasted text: [`address`] and [`addresses`], with Proton's own test
//!   of what an address is.
//! - **What a token says**: [`Protection`], from the SDK's [`ValidationState`] and [`PrivacyLockState`] by
//!   [`protection`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_common::MailUserContext;
use mail_common::draft::recipients::{
    GroupRecipient, PrivacyLockState, Recipient, RecipientList, SingleRecipient, ValidationState,
};
use mail_common::draft::{Draft, DraftEvent, RecipientGroupId};
use mail_common::models::MailSettings;
use mail_core_common::datatypes::ContactSuggestionKind;
use mail_core_common::models::Contact;
use mail_core_common::services::crypto_key_service::mail_core_key_manager::{
    PublicAddressKeyApiFetchPolicy, PublicAddressKeyContactFetchPolicy,
};
use mail_crypto_inbox::keys::ComposerPreference;
use mail_crypto_inbox::lock_icon::{LockIcon, LockTooltip, UiLock};
use mail_crypto_inbox::proton_crypto_account::errors::EncryptionPreferencesError;
use non_empty_string::NonEmptyString;
use tokio::sync::broadcast;

pub mod typing;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// One of a message's recipient fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    To,
    Cc,
    Bcc,
}

impl Field {
    pub const ALL: [Field; 3] = [Field::To, Field::Cc, Field::Bcc];

    /// The field's name as a window says it ("To", "Cc", "Bcc").
    pub fn name(self) -> &'static str {
        match self {
            Field::To => "To",
            Field::Cc => "Cc",
            Field::Bcc => "Bcc",
        }
    }

    fn of(group: RecipientGroupId) -> Self {
        match group {
            RecipientGroupId::To => Field::To,
            RecipientGroupId::Cc => Field::Cc,
            RecipientGroupId::Bcc => Field::Bcc,
        }
    }
}

/// How mail to a recipient goes, as its token shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Protection {
    /// Being checked: Proton is asked for the address's keys. A spinner, or the token dimmed.
    Checking,
    /// Not checked: Proton could not be reached. Checked once it can; dimmed meanwhile.
    NotChecked,
    /// End to end: a Proton address, or a key published or pinned in the contact. `verified` when the key is
    /// pinned (Proton's lock with a tick). A lock.
    EndToEnd { verified: bool, words: String },
    /// Not end to end: as plain mail, signed only, or zero-access where a Proton recipient has turned end to end
    /// off. No lock; Proton's words, where it has some, in the tooltip.
    Plain { words: Option<String> },
    /// While the draft has a password, a recipient that is not a Proton address with its keys (outside Proton with no
    /// key, signed only, or with a PGP key of their own; or a Proton address with end-to-end encryption off): they get
    /// a link to Proton's page and open the message there with the password. A lock.
    PasswordProtected,
    /// A problem with the recipient's keys, saying what: a warning.
    Problem(String),
    /// Mail cannot go to it: not an address, no such Proton address, or Proton would not check it. An error.
    Invalid(String),
}

impl Protection {
    /// Whether the message may be sent to it: everything but an address mail cannot go to.
    pub fn can_send(&self) -> bool {
        !matches!(self, Protection::Invalid(_))
    }

    /// What the token's tooltip says.
    pub fn words(&self) -> String {
        match self {
            Protection::Checking => "Checking how mail to this address goes…".to_owned(),
            Protection::NotChecked => "Not checked yet: Proton cannot be reached. It is checked once it can be.".to_owned(),
            Protection::EndToEnd { words, .. } => words.clone(),
            Protection::Plain { words } => words.clone().unwrap_or_else(|| "Not end-to-end encrypted".to_owned()),
            Protection::PasswordProtected => "Password protected: opened with the password on Proton's page".to_owned(),
            Protection::Problem(words) | Protection::Invalid(words) => words.clone(),
        }
    }

    /// How bad it is, for a group's token, which shows its worst member's: an error, then a warning, then still
    /// being checked, then plain, then end to end.
    fn weight(&self) -> u8 {
        match self {
            Protection::Invalid(_) => 5,
            Protection::Problem(_) => 4,
            Protection::Checking => 3,
            Protection::NotChecked => 2,
            Protection::Plain { .. } => 1,
            Protection::PasswordProtected => 1,
            Protection::EndToEnd { .. } => 0,
        }
    }
}

/// A person a token names, or a member of a group's token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// The name it shows, empty for an address alone.
    pub name: String,
    pub email: String,
    pub protection: Protection,
}

/// One token of a recipient field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Person(Person),
    /// A contact group, its members each a recipient. `total` is how many the group has in Contacts.
    Group { name: String, members: Vec<Person>, total: u64 },
}

impl Token {
    /// The addresses it goes to.
    pub fn addresses(&self) -> Vec<String> {
        match self {
            Token::Person(person) => vec![person.email.clone()],
            Token::Group { members, .. } => members.iter().map(|member| member.email.clone()).collect(),
        }
    }

    /// What the token shows: a person's own, or a group's worst member's, with how many it holds.
    pub fn protection(&self) -> Protection {
        match self {
            Token::Person(person) => person.protection.clone(),
            Token::Group { members, .. } => {
                let Some(worst) = members.iter().map(|member| &member.protection).max_by_key(|protection| protection.weight())
                else {
                    return Protection::Invalid("The group has no members".to_owned());
                };
                match worst {
                    Protection::EndToEnd { .. } => Protection::EndToEnd {
                        verified: members.iter().all(|member| matches!(member.protection, Protection::EndToEnd { verified: true, .. })),
                        words: "End-to-end encrypted to every member".to_owned(),
                    },
                    Protection::Plain { .. } => Protection::Plain { words: Some("Not end-to-end encrypted to every member".to_owned()) },
                    Protection::PasswordProtected => Protection::PasswordProtected,
                    Protection::Problem(_) | Protection::Invalid(_) => {
                        let named: Vec<String> = members
                            .iter()
                            .filter(|member| member.protection.weight() == worst.weight())
                            .map(|member| format!("{}: {}", member.email, member.protection.words()))
                            .collect();
                        if matches!(worst, Protection::Invalid(_)) && named.len() < members.len() {
                            // The group still goes to the rest.
                            Protection::Problem(named.join("\n"))
                        } else if matches!(worst, Protection::Invalid(_)) {
                            Protection::Invalid(named.join("\n"))
                        } else {
                            Protection::Problem(named.join("\n"))
                        }
                    }
                    other => other.clone(),
                }
            }
        }
    }

    /// Whether the message may go to it: a person mail can go to, or a group with one such member at least.
    pub fn can_send(&self) -> bool {
        match self {
            Token::Person(person) => person.protection.can_send(),
            Token::Group { members, .. } => members.iter().any(|member| member.protection.can_send()),
        }
    }
}

/// An address as typed, pasted or picked: a name, perhaps empty, and the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub name: String,
    pub email: String,
}

/// What a composer asks a field to hold, token by token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    Person(Address),
    /// A contact group by its name, with the members it goes to and how many the group has in Contacts.
    Group { name: String, members: Vec<Address>, total: u64 },
}

impl Wanted {
    fn addresses(&self) -> Vec<&str> {
        match self {
            Wanted::Person(address) => vec![address.email.as_str()],
            Wanted::Group { members, .. } => members.iter().map(|member| member.email.as_str()).collect(),
        }
    }
}

/// What the composer offers as one types in a recipient field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The SDK's key for it, unique within an account.
    pub key: String,
    /// The contact's or the group's name (the address where a contact has none).
    pub name: String,
    pub kind: SuggestionKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    /// One of a contact's addresses: `proton` when Proton says it is a Proton address.
    Person { email: String, proton: bool },
    Group { members: Vec<Address> },
}

impl OpenAccount {
    /// The SDK's suggestions for a composer: every address of every contact, Proton addresses first, then the most
    /// recently written to (Proton keeps when each was last written to, and saves those one writes to as contacts
    /// where the person has that on), then the contact groups with their members. From the store: no request.
    ///
    /// While the account follows a main account open beside it, Cera's copies are left out (`contacts::area`), and a
    /// group holding copies alone with them.
    pub async fn recipient_suggestions(&self) -> Result<Vec<Suggestion>, MailError> {
        let hidden = self.hidden_contacts().await?;
        let hidden_groups: std::collections::HashSet<String> = if hidden.is_empty() {
            std::collections::HashSet::new()
        } else {
            let shown: std::collections::HashSet<String> = self.contact_groups().await?.into_iter().map(|group| group.name).collect();
            self.contact_groups_all().await?.into_iter().map(|group| group.name).filter(|name| !shown.contains(name)).collect()
        };
        let tether = self.context().user_stash().connection();
        let suggestions = Contact::contact_suggestions(Vec::new(), &tether).await.map_err(sdk)?;
        Ok(suggestions
            .all()
            .iter()
            .filter_map(|suggestion| {
                let kind = match &suggestion.kind {
                    ContactSuggestionKind::ContactItem(item) => {
                        if hidden.contains(&item.local_contact_id.as_u64()) {
                            return None;
                        }
                        SuggestionKind::Person { email: item.email.as_clear_text_str().to_owned(), proton: item.is_proton }
                    }
                    ContactSuggestionKind::ContactGroup(_) if hidden_groups.contains(&suggestion.name) => return None,
                    ContactSuggestionKind::ContactGroup(items) => SuggestionKind::Group {
                        members: items
                            .iter()
                            .map(|item| Address { name: item.name.clone(), email: item.email.as_clear_text_str().to_owned() })
                            .collect(),
                    },
                    // Cera reads no address book of the system's (ARCHITECTURE.md, "The system's calendars and contacts").
                    ContactSuggestionKind::DeviceContact(_) => return None,
                };
                Some(Suggestion { key: suggestion.key.clone(), name: suggestion.name.clone(), kind })
            })
            .collect())
    }
}

/// What the composer's recipient fields complete from: every open account's suggestions, an address once, a group's name
/// once. The accounts come in the order cards are looked for (`crate::save_in::lookup_order`), the first account's
/// suggestion for an address winning: the chosen account's (Save Contacts In), else the first open.
pub fn merge_suggestions(per_account: Vec<(String, Vec<Suggestion>)>, save_in: Option<&str>) -> Vec<Suggestion> {
    let mut per_account = per_account;
    crate::save_in::lookup_order(&mut per_account, |(user_id, _)| user_id, None, save_in);
    let mut merged: Vec<Suggestion> = Vec::new();
    for (_, suggestions) in per_account {
        for suggestion in suggestions {
            let known = merged.iter().any(|known| match (&known.kind, &suggestion.kind) {
                (SuggestionKind::Person { email: a, .. }, SuggestionKind::Person { email: b, .. }) => a.eq_ignore_ascii_case(b),
                (SuggestionKind::Group { .. }, SuggestionKind::Group { .. }) => known.name == suggestion.name,
                _ => false,
            });
            if !known {
                merged.push(suggestion);
            }
        }
    }
    merged
}

/// `text` read as one address, as a token is made from it: "anna@example.com", or "Anna Berg <anna@example.com>"
/// (its name in quotes or not). Proton's own test of an address decides; anything else is not one.
pub fn address(text: &str) -> Option<Address> {
    let text = text.trim().trim_matches(|c: char| c == ',' || c == ';').trim();
    let (name, email) = match (text.rfind('<'), text.ends_with('>')) {
        (Some(open), true) => (text[..open].trim(), text[open + 1..text.len() - 1].trim()),
        _ => ("", text.strip_prefix("mailto:").unwrap_or(text)),
    };
    if !mail_core_common::validation::is_valid_email_address(email) {
        return None;
    }
    let name = name.trim_matches('"').trim();
    Some(Address { name: if name.eq_ignore_ascii_case(email) { String::new() } else { name.to_owned() }, email: email.to_owned() })
}

/// The addresses in pasted text, each once, in order, and what in it is no address (kept for the field to show).
/// Parts are split at commas, semicolons and line ends outside quotes and angle brackets, so
/// `"Berg, Anna" <anna@example.com>` is one; a part may also be several addresses split by spaces.
pub fn addresses(text: &str) -> (Vec<Address>, Vec<String>) {
    let mut parts = Vec::new();
    let mut part = String::new();
    let (mut quoted, mut angled) = (false, false);
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angled = true,
            '>' if !quoted => angled = false,
            ',' | ';' | '\n' | '\r' if !quoted && !angled => {
                parts.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    parts.push(part);
    let (mut found, mut rest): (Vec<Address>, Vec<String>) = (Vec::new(), Vec::new());
    let take = |address: Address, found: &mut Vec<Address>| {
        if !found.iter().any(|known| known.email.eq_ignore_ascii_case(&address.email)) {
            found.push(address);
        }
    };
    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(address) = address(part) {
            take(address, &mut found);
            continue;
        }
        // "anna@example.com bo@example.org": addresses split by spaces alone.
        let words: Vec<&str> = part.split_whitespace().collect();
        if words.len() > 1 && words.iter().all(|word| address(word).is_some()) {
            for word in words {
                if let Some(address) = address(word) {
                    take(address, &mut found);
                }
            }
        } else {
            rest.push(part.to_owned());
        }
    }
    (found, rest)
}

/// Cera's state from the SDK's: whether the address was found to be one mail can go to (`state`) and how mail to it
/// goes (`lock`), with `known`, what Cera found itself where the SDK's calculation failed. The tests below hold
/// every case.
pub fn protection(state: ValidationState, lock: PrivacyLockState, known: Option<&Known>) -> Protection {
    match state {
        ValidationState::InvalidEmail => Protection::Invalid("Not an email address".to_owned()),
        ValidationState::DoesNotExist => Protection::Invalid("There is no such Proton address".to_owned()),
        ValidationState::Unknown => Protection::Invalid("Proton could not check this address".to_owned()),
        ValidationState::Validating => Protection::Checking,
        // The check could not reach Proton (or has not begun): the lock, where one came from what was kept.
        ValidationState::Unchecked => match lock {
            PrivacyLockState::Calculated(found) => from_lock(found),
            PrivacyLockState::Calculating => Protection::Checking,
            PrivacyLockState::Default => Protection::NotChecked,
        },
        ValidationState::Valid { .. } => match lock {
            PrivacyLockState::Calculated(found) => from_lock(found),
            PrivacyLockState::Calculating => Protection::Checking,
            // The SDK puts a lock back to `Default` when working it out failed, and says nothing more.
            PrivacyLockState::Default => match known {
                Some(Known::Lock(found)) => from_lock(*found),
                Some(Known::Problem(words)) => Protection::Problem(words.clone()),
                Some(Known::Offline) => Protection::NotChecked,
                None => Protection::Checking,
            },
        },
    }
}

/// A token's protection as the draft's password makes it. The SDK works a lock out once, when the address is put on
/// the draft, and never again as the password is set or taken off, so the tokens are made over here, from the lock
/// the SDK kept (which is why a token's own words come back when the password goes: they were never lost).
///
/// With a password, every recipient but a Proton address with its keys gets the password-protected copy, whatever
/// their lock says: the SDK's `SendPreferences::from_preferences` (`crypto-inbox/src/keys/encryption.rs`, 212 to 253)
/// takes `EncryptedOutside` first for any recipient that is not an internal contact with encryption on, so an
/// outside address that is signed only, one with a PGP key of its own, and a Proton address whose end-to-end
/// encryption is off (a forward) all get it, and `build_packages` (`mail-package-builder/src/packages.rs`, 82 to 84
/// and 358) builds it for each. Proton's web composer does the same for every outside address
/// (`sendSubPackages.ts`, 136 to 152, after `getPGPScheme` in `sendPreferences.ts`, 13 to 27, whose `isEO` branch
/// runs only for a non-internal address, so a Proton address with end-to-end encryption off is the one place the
/// web composer sends `SEND_PM` and the SDK the password copy). `outside` is whether the address is known not to be
/// Proton's: a key of its own is then no reason to keep the token as it is, while an unchecked address keeps it.
pub fn with_password(protection: Protection, password: bool, outside: bool) -> Protection {
    match (protection, password) {
        (Protection::Plain { .. }, true) => Protection::PasswordProtected,
        (Protection::EndToEnd { .. }, true) if outside => Protection::PasswordProtected,
        (Protection::PasswordProtected, false) => Protection::Plain { words: None },
        (protection, _) => protection,
    }
}

fn from_lock(lock: Option<UiLock>) -> Protection {
    let Some(lock) = lock else { return Protection::Plain { words: None } };
    let words = lock.tooltip.to_string();
    match (lock.icon, lock.tooltip) {
        (_, LockTooltip::SendE2EEo) => Protection::PasswordProtected,
        (_, LockTooltip::SendZeroAccessEncryptionDisabled) => Protection::Plain { words: Some(words) },
        (LockIcon::ClosedLockWithTick, _) => Protection::EndToEnd { verified: true, words },
        (LockIcon::ClosedLock | LockIcon::ClosedLockWithPen, _) => Protection::EndToEnd { verified: false, words },
        (LockIcon::OpenLockWithPen | LockIcon::OpenLockWithTick, _) => Protection::Plain { words: Some(words) },
        (LockIcon::ClosedLockWarning | LockIcon::OpenLockWarning, _) => Protection::Problem(words),
    }
}

/// What Cera found out itself about an address whose lock the SDK could not work out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    /// Asked again, the lock was found.
    Lock(Option<UiLock>),
    /// A problem with its keys, in words.
    Problem(String),
    /// Proton could not be reached.
    Offline,
}

/// A key problem in words, from the SDK's error; its text where it is not one of the known kinds.
fn key_problem(error: &(dyn std::error::Error + 'static)) -> String {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if let Some(problem) = error.downcast_ref::<EncryptionPreferencesError>() {
            return match problem {
                EncryptionPreferencesError::InternalUserNoApiKeys => "Proton has no key for this address".to_owned(),
                EncryptionPreferencesError::NoPrimaryKey => "Your own address has no primary key".to_owned(),
                EncryptionPreferencesError::SelectedKeyCannotSend(_, _, obsolete, compromised, _) => {
                    let why = if *compromised {
                        "it is marked compromised"
                    } else if *obsolete {
                        "it is out of date"
                    } else {
                        "it cannot encrypt"
                    };
                    format!("The recipient's key cannot be used: {why}")
                }
                EncryptionPreferencesError::PinnedKeyNotProvidedByAPI(_) => {
                    "The key trusted in this contact is not the one Proton has for the address now: check the contact's keys".to_owned()
                }
                EncryptionPreferencesError::ExternalUserNoValidPinnedKey(..) => {
                    "The key trusted in this contact cannot be used: check the contact's keys".to_owned()
                }
                EncryptionPreferencesError::ExternalUserNoValidApiKey => "No key of this address can encrypt".to_owned(),
            };
        }
        cause = error.source();
    }
    format!("Proton could not tell how mail to this address goes: {error}")
}

/// What a draft has found about its recipients, shared by the draft and its watch: each settled address's states,
/// so an address taken off and put back (a token edited) is not looked up again, and what Cera found itself.
#[derive(Default)]
pub(crate) struct Memory {
    settled: HashMap<String, (ValidationState, PrivacyLockState)>,
    known: HashMap<String, Known>,
    /// Addresses Proton would not check (`Unknown`) and that were asked once more.
    retried: Vec<String>,
    /// Whether the draft has a password for outside recipients (`OpenDraft::set_password`): their tokens say so.
    pub(crate) password: bool,
    /// Its hint, the only part of it a composer shows.
    pub(crate) password_hint: Option<String>,
    /// The recipients the person has seen cannot receive an expiring message, and sends to anyway.
    pub(crate) unexpiring: Vec<String>,
}

impl Memory {
    fn remember(&mut self, list: &RecipientList) {
        for single in singles(list) {
            let settled_state = !matches!(single.state, ValidationState::Unchecked | ValidationState::Validating);
            if settled_state && matches!(single.privacy_lock, PrivacyLockState::Calculated(_)) {
                self.settled.insert(key(single.email.as_clear_text_str()), (single.state, single.privacy_lock));
            }
        }
    }
}

fn key(email: &str) -> String {
    email.to_lowercase()
}

fn singles(list: &RecipientList) -> impl Iterator<Item = &SingleRecipient> {
    list.recipients().iter().flat_map(|recipient| match recipient {
        Recipient::Single(single) => std::slice::from_ref(single).iter(),
        Recipient::Group(group) => group.recipients.iter(),
    })
}

pub(crate) async fn list(draft: &Draft, field: Field) -> Result<RecipientList, MailError> {
    match field {
        Field::To => draft.to_list().await,
        Field::Cc => draft.cc_list().await,
        Field::Bcc => draft.bcc_list().await,
    }
    .map_err(sdk)
}

async fn put(draft: &Draft, field: Field, list: RecipientList) -> Result<(), MailError> {
    match field {
        Field::To => draft.set_to_list(list).await,
        Field::Cc => draft.set_cc_list(list).await,
        Field::Bcc => draft.set_bcc_list(list).await,
    }
    .map_err(sdk)
}

/// A recipient for the SDK's list: as the list has it already, else with what was found of the address before
/// (so it is not looked up again), else unchecked, which the SDK checks once the list is set.
fn single(now: &RecipientList, memory: &Memory, address: &Address) -> SingleRecipient {
    if let Some(found) = singles(now).find(|single| single.email.as_clear_text_str().eq_ignore_ascii_case(&address.email)) {
        let mut found = found.clone();
        if !address.name.is_empty() {
            found.display_name = Some(address.name.as_str().into());
        }
        return found;
    }
    let (state, privacy_lock) = memory
        .settled
        .get(&key(&address.email))
        .copied()
        .unwrap_or((ValidationState::Unchecked, PrivacyLockState::Default));
    SingleRecipient {
        display_name: (!address.name.is_empty()).then(|| address.name.as_str().into()),
        email: address.email.as_str().into(),
        state,
        privacy_lock,
    }
}

/// Makes the draft's `field` hold `wanted`, token by token, each address once; sets nothing when it holds that
/// already. The SDK checks what is new (once per address: what was found before is kept).
pub(crate) async fn set(draft: &Draft, memory: &Mutex<Memory>, field: Field, wanted: &[Wanted]) -> Result<(), MailError> {
    let now = list(draft, field).await?;
    let made = {
        let mut memory = memory.lock().expect("not poisoned");
        memory.remember(&now);
        let mut seen: Vec<String> = Vec::new();
        let mut made = Vec::new();
        for want in wanted {
            let fresh: Vec<&str> = want.addresses().into_iter().filter(|email| !seen.contains(&key(email))).collect();
            seen.extend(fresh.iter().map(|email| key(email)));
            match want {
                Wanted::Person(address) if !fresh.is_empty() => made.push(Recipient::Single(single(&now, &memory, address))),
                Wanted::Group { name, members, total } => {
                    let Ok(group_name) = NonEmptyString::new(name.clone()) else { continue };
                    let recipients: Vec<SingleRecipient> = members
                        .iter()
                        .filter(|member| fresh.iter().any(|email| email.eq_ignore_ascii_case(&member.email)))
                        .map(|member| single(&now, &memory, member))
                        .collect();
                    if !recipients.is_empty() {
                        made.push(Recipient::Group(GroupRecipient { recipients, group_name, total_in_group: *total }));
                    }
                }
                Wanted::Person(_) => {}
            }
        }
        RecipientList::with(made)
    };
    if made == now {
        return Ok(());
    }
    put(draft, field, made).await
}

/// The draft's `field` as tokens.
pub(crate) fn tokens(list: &RecipientList, memory: &Memory) -> Vec<Token> {
    let person = |single: &SingleRecipient| {
        let email = single.email.as_clear_text_str().to_owned();
        Person {
            name: single.display_name.as_ref().map(|name| name.as_clear_text_str().to_owned()).unwrap_or_default(),
            protection: with_password(
                protection(single.state, single.privacy_lock, memory.known.get(&key(&email))),
                memory.password,
                matches!(single.state, ValidationState::Valid { proton: false, .. }),
            ),
            email,
        }
    };
    list.recipients()
        .iter()
        .map(|recipient| match recipient {
            Recipient::Single(single) => Token::Person(person(single)),
            Recipient::Group(group) => Token::Group {
                name: group.group_name.as_str().to_owned(),
                members: group.recipients.iter().map(person).collect(),
                total: group.total_in_group,
            },
        })
        .collect()
}

/// Asks the SDK to check again what it could not: addresses left unchecked (offline, or saved in the store while a
/// check was under way, which the SDK never takes up again), and once more an address Proton would not check.
/// Gives whether it asked.
pub(crate) async fn recheck(draft: &Draft, memory: &Mutex<Memory>) -> Result<bool, MailError> {
    let mut asked = false;
    for field in Field::ALL {
        let mut list = list(draft, field).await?;
        let mut changed = false;
        {
            let mut memory = memory.lock().expect("not poisoned");
            let mut fix = |single: &mut SingleRecipient| {
                let email = key(single.email.as_clear_text_str());
                let again = match single.state {
                    ValidationState::Validating => true,
                    ValidationState::Unknown if !memory.retried.contains(&email) => {
                        memory.retried.push(email.clone());
                        true
                    }
                    ValidationState::Unchecked => matches!(single.privacy_lock, PrivacyLockState::Default),
                    _ => false,
                };
                // A lock the SDK could not work out offline is worked out again with the check.
                let lock_again = matches!(single.privacy_lock, PrivacyLockState::Default)
                    && matches!(memory.known.get(&email), None | Some(Known::Offline));
                if again {
                    single.state = ValidationState::Unchecked;
                }
                if again || lock_again {
                    single.privacy_lock = PrivacyLockState::Default;
                    memory.known.remove(&email);
                    changed = true;
                }
            };
            let mut recipients = list.clone().into_recipients();
            for recipient in &mut recipients {
                match recipient {
                    Recipient::Single(single) => fix(single),
                    Recipient::Group(group) => group.recipients.iter_mut().for_each(&mut fix),
                }
            }
            list = RecipientList::with(recipients);
        }
        if changed {
            put(draft, field, list).await?;
            asked = true;
        }
    }
    Ok(asked)
}

/// Works out once, for each address whose lock the SDK could not, what went wrong (a request for its keys, only
/// then and only while online): the SDK logs the error and leaves the lock as if never worked out.
async fn explain(context: &MailUserContext, draft: &Draft, memory: &Mutex<Memory>, list: &RecipientList) {
    let waiting: Vec<String> = {
        let memory = memory.lock().expect("not poisoned");
        singles(list)
            .filter(|single| {
                matches!(single.state, ValidationState::Valid { .. }) && matches!(single.privacy_lock, PrivacyLockState::Default)
            })
            .map(|single| single.email.as_clear_text_str().to_owned())
            .filter(|email| !memory.known.contains_key(&key(email)))
            .collect()
    };
    if waiting.is_empty() {
        return;
    }
    let online = context.connection_status().is_online();
    let tether = context.user_stash().connection();
    let settings = MailSettings::get_or_default(&tether).await;
    let mime = draft.mime_type().await.unwrap_or_default().into();
    let preference = ComposerPreference {
        encrypt_to_outside: draft.is_password_protected().await.unwrap_or(false),
        composer_body_mime_type: mime,
    };
    for email in waiting {
        let found = if online {
            let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
            match context
                .recipient_send_preferences(
                    &pgp,
                    &tether,
                    email.as_str().into(),
                    settings.crypto_mail_settings(),
                    preference,
                    PublicAddressKeyApiFetchPolicy::AllowCachedFallback,
                    PublicAddressKeyContactFetchPolicy::AllowCachedFallback,
                )
                .await
            {
                Ok(preferences) => Known::Lock(UiLock::for_composer(&preferences)),
                Err(error) if Problem::of(&error) == Some(Problem::Offline) => Known::Offline,
                Err(error) => Known::Problem(key_problem(&error)),
            }
        } else {
            Known::Offline
        };
        memory.lock().expect("not poisoned").known.insert(key(&email), found);
    }
}

/// How often a watch looks whether what could not be checked offline can be checked now.
const RECHECK_EVERY: Duration = Duration::from_secs(5);
/// How seldom, at most, a watch asks again for what could not be checked while the account was online.
const RECHECK_AT_MOST: Duration = Duration::from_secs(30);

/// The draft's recipients as they change: each field's tokens again whenever the SDK has checked something, from
/// the SDK's own updates. It ends when the draft is sent or thrown away.
pub struct RecipientWatch {
    pub(crate) context: Arc<MailUserContext>,
    pub(crate) draft: Draft,
    pub(crate) memory: Arc<Mutex<Memory>>,
    pub(crate) events: broadcast::Receiver<DraftEvent>,
    /// Every field is given first.
    pub(crate) started: bool,
    /// Whether the account reached Proton at the last look.
    pub(crate) online: bool,
    /// When to look again, kept across calls so a watch busy with updates still looks.
    pub(crate) tick: Option<tokio::time::Interval>,
    /// When it last asked for a check again.
    pub(crate) rechecked: Option<tokio::time::Instant>,
}

impl RecipientWatch {
    /// The next change: the fields it touched, each with all its tokens. The first gives every field.
    pub async fn next(&mut self) -> Option<Vec<(Field, Vec<Token>)>> {
        if !self.started {
            self.started = true;
            return self.all().await;
        }
        // Kept in the watch, not taken out: a call cancelled while it waits must not lose the time of the next look.
        let tick = self.tick.get_or_insert_with(|| {
            let mut tick = tokio::time::interval(RECHECK_EVERY);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.reset();
            tick
        });
        let change = loop {
            tokio::select! {
                event = self.events.recv() => break event,
                _ = tick.tick() => {
                    let online = self.context.connection_status().is_online();
                    let back = online && !self.online;
                    self.online = online;
                    // Online: what could not be checked is checked now (its updates follow), at once when the
                    // account is back, else at most every half minute, so a check that keeps failing does not
                    // become a request every few seconds.
                    let due = self.rechecked.is_none_or(|at| at.elapsed() >= RECHECK_AT_MOST);
                    if online && (back || due) && recheck(&self.draft, &self.memory).await.unwrap_or(false) {
                        self.rechecked = Some(tokio::time::Instant::now());
                    }
                }
            }
        };
        match change {
            Ok(DraftEvent::RecipientListUpdated { group, list }) => Some(vec![(Field::of(group), self.read(&list).await)]),
            Ok(DraftEvent::RecipientListsUpdated { to, cc, bcc }) => {
                let mut all = Vec::new();
                for (field, list) in [(Field::To, to), (Field::Cc, cc), (Field::Bcc, bcc)] {
                    all.push((field, self.read(&list).await));
                }
                Some(all)
            }
            // The SDK keeps eight updates for a watcher: one that fell behind lost some, and with them states that
            // would never come again. Every field is read afresh instead.
            Err(broadcast::error::RecvError::Lagged(_)) => self.all().await,
            Ok(DraftEvent::Sent | DraftEvent::Discarded) | Err(broadcast::error::RecvError::Closed) => None,
        }
    }

    async fn all(&mut self) -> Option<Vec<(Field, Vec<Token>)>> {
        let mut all = Vec::new();
        for field in Field::ALL {
            let list = list(&self.draft, field).await.ok()?;
            all.push((field, self.read(&list).await));
        }
        Some(all)
    }

    async fn read(&mut self, list: &RecipientList) -> Vec<Token> {
        explain(&self.context, &self.draft, &self.memory, list).await;
        let mut memory = self.memory.lock().expect("not poisoned");
        memory.remember(list);
        tokens(list, &memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_crypto_inbox::lock_icon::LockColor;

    fn lock(icon: LockIcon, tooltip: LockTooltip) -> PrivacyLockState {
        PrivacyLockState::Calculated(Some(UiLock { icon, color: LockColor::Blue, tooltip }))
    }

    const VALID: ValidationState = ValidationState::Valid { official: true, proton: true };

    fn person(key: &str, name: &str, email: &str) -> Suggestion {
        Suggestion { key: key.to_owned(), name: name.to_owned(), kind: SuggestionKind::Person { email: email.to_owned(), proton: false } }
    }

    /// Each address is offered once, by the first account's contact: the first open account's, or the one chosen in
    /// Save Contacts In, whose name for the person wins and whose suggestions lead.
    #[test]
    fn suggestions_merge_with_the_chosen_account_first() {
        let work = vec![person("w1", "Anna (Work)", "anna@x.example"), person("w2", "Bob", "bob@x.example")];
        let private = vec![person("p1", "Anna Berg", "ANNA@x.example"), person("p2", "Carol", "carol@x.example")];
        let both = || vec![("work".to_owned(), work.clone()), ("private".to_owned(), private.clone())];
        let names = |merged: Vec<Suggestion>| merged.into_iter().map(|suggestion| suggestion.name).collect::<Vec<_>>();
        assert_eq!(names(merge_suggestions(both(), None)), ["Anna (Work)", "Bob", "Carol"]);
        assert_eq!(names(merge_suggestions(both(), Some("private"))), ["Anna Berg", "Carol", "Bob"]);
        assert_eq!(names(merge_suggestions(both(), Some("signed-out"))), ["Anna (Work)", "Bob", "Carol"], "a chosen account not open changes nothing");
    }

    /// With a password every recipient but a Proton address with its keys is password protected: an outside
    /// address with no key, one that is signed only, one with a PGP key of its own, and a Proton address whose
    /// end-to-end encryption is off (SDK `SendPreferences::from_preferences`, which takes the password copy first).
    /// Taken off again, the token goes back to what it was.
    #[test]
    fn a_password_protects_every_recipient_but_a_proton_address_with_keys() {
        let outside = ValidationState::Valid { official: false, proton: false };
        let plain = protection(outside, PrivacyLockState::Calculated(None), None);
        assert_eq!(with_password(plain.clone(), true, true), Protection::PasswordProtected);
        assert_eq!(with_password(plain.clone(), false, true), plain);
        let under_password = protection(outside, lock(LockIcon::ClosedLock, LockTooltip::SendE2EEo), None);
        assert_eq!(under_password, Protection::PasswordProtected);
        assert_eq!(with_password(under_password, false, true), Protection::Plain { words: None });
        // Signed only: the password copy goes, and the words come back with the password gone.
        let signed = protection(outside, lock(LockIcon::OpenLockWithPen, LockTooltip::SendSignOnly), None);
        assert!(matches!(signed, Protection::Plain { words: Some(_) }));
        assert_eq!(with_password(signed.clone(), true, true), Protection::PasswordProtected);
        assert_eq!(with_password(signed.clone(), false, true), signed);
        // A Proton address that turned end-to-end encryption off (a forward): the SDK's lock never says
        // password, but the package is the password copy.
        let forward = protection(VALID, lock(LockIcon::ClosedLock, LockTooltip::SendZeroAccessEncryptionDisabled), None);
        assert!(matches!(forward, Protection::Plain { words: Some(_) }));
        assert_eq!(with_password(forward.clone(), true, false), Protection::PasswordProtected);
        assert_eq!(with_password(forward.clone(), false, false), forward);
        // A Proton address with its keys keeps its lock; an outside address with a PGP key of its own does not.
        let e2e = protection(VALID, lock(LockIcon::ClosedLock, LockTooltip::SendE2E), None);
        assert_eq!(with_password(e2e.clone(), true, false), e2e);
        let pgp = protection(outside, lock(LockIcon::ClosedLock, LockTooltip::SendE2EExternal), None);
        assert!(matches!(pgp, Protection::EndToEnd { .. }));
        assert_eq!(with_password(pgp.clone(), true, true), Protection::PasswordProtected);
        assert_eq!(with_password(pgp.clone(), true, false), pgp, "not known to be outside: kept");
        assert_eq!(with_password(pgp.clone(), false, true), pgp);
    }

    /// The tokens, made from the SDK's kept locks: a signed-only outside recipient says "Password protected" while
    /// the draft has a password and has its own words back when it goes. Found through the same path the composer
    /// reads (`tokens`), with the state the SDK had for the address.
    #[test]
    fn a_signed_recipient_is_password_protected_and_gets_its_words_back() {
        let outside = ValidationState::Valid { official: false, proton: false };
        let recipient = |email: &str, state, privacy_lock| SingleRecipient {
            display_name: None,
            email: email.into(),
            state,
            privacy_lock,
        };
        let list = RecipientList::with(vec![
            Recipient::Single(recipient("signed@example.org", outside, lock(LockIcon::OpenLockWithPen, LockTooltip::SendSignOnly))),
            Recipient::Single(recipient("forward@proton.me", VALID, lock(LockIcon::ClosedLock, LockTooltip::SendZeroAccessEncryptionDisabled))),
            Recipient::Single(recipient("anna@proton.me", VALID, lock(LockIcon::ClosedLock, LockTooltip::SendE2E))),
        ]);
        let protections = |password: bool| {
            let memory = Memory { password, ..Memory::default() };
            tokens(&list, &memory)
                .into_iter()
                .map(|token| match token {
                    Token::Person(person) => person.protection,
                    Token::Group { .. } => unreachable!("no group"),
                })
                .collect::<Vec<_>>()
        };
        let before = protections(false);
        assert!(matches!(&before[0], Protection::Plain { words: Some(_) }));
        assert!(matches!(&before[1], Protection::Plain { words: Some(_) }));
        assert!(matches!(&before[2], Protection::EndToEnd { .. }));
        let with = protections(true);
        assert_eq!(with[0], Protection::PasswordProtected);
        assert_eq!(with[1], Protection::PasswordProtected);
        assert_eq!(with[2], before[2], "a Proton address with its keys is not password protected");
        assert!(with[0].words().starts_with("Password protected"));
        assert_eq!(protections(false), before, "the words are back once the password is gone");
    }

    #[test]
    fn a_proton_or_pinned_key_is_end_to_end() {
        assert_eq!(
            protection(VALID, lock(LockIcon::ClosedLock, LockTooltip::SendE2E), None),
            Protection::EndToEnd { verified: false, words: "End-to-end encrypted".into() }
        );
        assert_eq!(
            protection(VALID, lock(LockIcon::ClosedLockWithTick, LockTooltip::SendE2EVerifiedRecipient), None),
            Protection::EndToEnd { verified: true, words: "End-to-end encrypted to verified recipient".into() }
        );
    }

    #[test]
    fn plain_mail_has_no_lock() {
        let outside = ValidationState::Valid { official: false, proton: false };
        assert_eq!(protection(outside, PrivacyLockState::Calculated(None), None), Protection::Plain { words: None });
        // Signed only, and zero-access where the recipient turned end to end off: no lock, Proton's words.
        assert_eq!(
            protection(outside, lock(LockIcon::OpenLockWithPen, LockTooltip::SendSignOnly), None),
            Protection::Plain { words: Some("PGP-signed".into()) }
        );
        assert!(matches!(
            protection(VALID, lock(LockIcon::ClosedLock, LockTooltip::SendZeroAccessEncryptionDisabled), None),
            Protection::Plain { words: Some(_) }
        ));
    }

    #[test]
    fn being_checked_shows_until_settled() {
        for (state, lock) in [
            (ValidationState::Validating, PrivacyLockState::Calculating),
            (ValidationState::Validating, PrivacyLockState::Calculated(None)),
            (VALID, PrivacyLockState::Calculating),
            (ValidationState::Unchecked, PrivacyLockState::Calculating),
            // A failed lock not yet looked into.
            (VALID, PrivacyLockState::Default),
        ] {
            assert_eq!(protection(state, lock, None), Protection::Checking, "{state:?} {lock:?}");
        }
    }

    #[test]
    fn offline_is_not_checked() {
        assert_eq!(protection(ValidationState::Unchecked, PrivacyLockState::Default, None), Protection::NotChecked);
        assert_eq!(protection(VALID, PrivacyLockState::Default, Some(&Known::Offline)), Protection::NotChecked);
        // A lock worked out from what was kept shows, though Proton was not reached.
        assert!(matches!(
            protection(ValidationState::Unchecked, lock(LockIcon::ClosedLock, LockTooltip::SendE2E), None),
            Protection::EndToEnd { .. }
        ));
    }

    #[test]
    fn a_key_problem_is_a_warning_with_its_reason() {
        let known = Known::Problem("The recipient's key cannot be used: it is out of date".into());
        assert_eq!(protection(VALID, PrivacyLockState::Default, Some(&known)), Protection::Problem("The recipient's key cannot be used: it is out of date".into()));
        assert!(matches!(protection(VALID, lock(LockIcon::ClosedLockWarning, LockTooltip::SendE2E), None), Protection::Problem(_)));
        // Asked again, it was found after all.
        assert!(matches!(
            protection(VALID, PrivacyLockState::Default, Some(&Known::Lock(None))),
            Protection::Plain { words: None }
        ));
    }

    #[test]
    fn mail_cannot_go_to_an_invalid_address() {
        for state in [ValidationState::InvalidEmail, ValidationState::DoesNotExist, ValidationState::Unknown] {
            let protection = protection(state, PrivacyLockState::Calculated(None), None);
            assert!(matches!(protection, Protection::Invalid(_)), "{state:?}");
            assert!(!protection.can_send());
        }
        assert!(Protection::Checking.can_send() && Protection::NotChecked.can_send());
    }

    #[test]
    fn a_group_shows_its_worst_member() {
        let member = |email: &str, protection: Protection| Person { name: String::new(), email: email.into(), protection };
        let e2e = Protection::EndToEnd { verified: false, words: String::new() };
        let group = |members| Token::Group { name: "Team".into(), members, total: 2 };
        assert!(matches!(group(vec![member("a@x.ch", e2e.clone()), member("b@x.ch", e2e.clone())]).protection(), Protection::EndToEnd { .. }));
        assert!(matches!(group(vec![member("a@x.ch", e2e.clone()), member("b@x.ch", Protection::Plain { words: None })]).protection(), Protection::Plain { .. }));
        let one_bad = group(vec![member("a@x.ch", e2e.clone()), member("b@x.ch", Protection::Invalid("no".into()))]);
        assert_eq!(one_bad.protection(), Protection::Problem("b@x.ch: no".into()), "the rest still get it");
        assert!(one_bad.can_send());
        let all_bad = group(vec![member("b@x.ch", Protection::Invalid("no".into()))]);
        assert!(matches!(all_bad.protection(), Protection::Invalid(_)) && !all_bad.can_send());
    }

    #[test]
    fn addresses_are_read_as_written() {
        assert_eq!(address("anna@example.com"), Some(Address { name: String::new(), email: "anna@example.com".into() }));
        assert_eq!(address("Anna Berg <anna@example.com>"), Some(Address { name: "Anna Berg".into(), email: "anna@example.com".into() }));
        assert_eq!(address("\"Berg, Anna\" <anna@example.com>,"), Some(Address { name: "Berg, Anna".into(), email: "anna@example.com".into() }));
        assert_eq!(address("mailto:anna@example.com").map(|address| address.email), Some("anna@example.com".into()));
        for not in ["", "anna", "anna@", "@example.com", "anna@example", "two words@example.com", "Anna <anna>"] {
            assert_eq!(address(not), None, "{not}");
        }
    }

    #[test]
    fn a_pasted_list_is_each_address_once() {
        let (found, rest) = addresses("\"Berg, Anna\" <anna@example.com>; bo@example.org\nANNA@example.com, not one, c@example.net d@example.net");
        let emails: Vec<&str> = found.iter().map(|address| address.email.as_str()).collect();
        assert_eq!(emails, ["anna@example.com", "bo@example.org", "c@example.net", "d@example.net"]);
        assert_eq!(found[0].name, "Berg, Anna");
        assert_eq!(rest, ["not one"]);
        assert_eq!(addresses(" , ;"), (Vec::new(), Vec::new()));
    }

    fn named(name: &str, email: &str) -> Option<Address> {
        Some(Address { name: name.into(), email: email.into() })
    }

    #[test]
    fn address_reads_names_mailto_and_punctuation() {
        assert_eq!(address("Name <a@b.dk>"), named("Name", "a@b.dk"));
        assert_eq!(address("\"Doe, Jane\" <jane@example.com>"), named("Doe, Jane", "jane@example.com"));
        assert_eq!(address("<a@b.dk>"), named("", "a@b.dk"));
        assert_eq!(address("mailto:a@b.dk"), named("", "a@b.dk"));
        for text in ["  Name <a@b.dk>  ", "Name <a@b.dk>,", "Name <a@b.dk>;"] {
            assert_eq!(address(text), named("Name", "a@b.dk"), "{text}");
        }
        assert_eq!(address("Jane <JANE@EXAMPLE.COM>"), named("Jane", "JANE@EXAMPLE.COM"));
        assert_eq!(address("ANN@EXAMPLE.COM"), named("", "ANN@EXAMPLE.COM"));
        assert_eq!(address("a+tag@b.dk"), named("", "a+tag@b.dk"));
        // Proton's parser accepts UTF-8 domains.
        assert_eq!(address("a@bøf.dk"), named("", "a@bøf.dk"));
    }

    #[test]
    fn address_rejects_clearly_invalid_input() {
        for invalid in ["a@", "@b.dk", "a b@c.dk", ""] {
            assert_eq!(address(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn pasted_lists_split_on_all_separators() {
        let (found, rest) = addresses("a@b.dk, c@d.dk; e@f.dk\n g@h.dk, i@j.dk");
        let emails: Vec<&str> = found.iter().map(|address| address.email.as_str()).collect();
        assert_eq!(emails, ["a@b.dk", "c@d.dk", "e@f.dk", "g@h.dk", "i@j.dk"]);
        assert!(rest.is_empty());
    }

    #[test]
    fn quoted_commas_and_duplicates_are_handled() {
        let (found, rest) = addresses("\"Doe, Jane\" <jane@example.com>, John <john@example.com>");
        assert_eq!(found.len(), 2, "a quoted comma is not a separator");
        assert_eq!(found[0].name, "Doe, Jane");
        assert_eq!(found[1].name, "John");
        assert!(rest.is_empty());

        let (found, rest) = addresses("a@b.dk, A@B.DK, a@b.dk");
        assert_eq!(found.len(), 1, "duplicates ignore email case");
        assert_eq!(found[0].email, "a@b.dk", "the first spelling is kept");
        assert!(rest.is_empty());
    }

    #[test]
    fn unreadable_pieces_are_kept() {
        let (found, rest) = addresses("a@b.dk, not an address, c@d.dk");
        assert_eq!(found.len(), 2);
        assert_eq!(rest, ["not an address"]);
    }

    #[test]
    fn with_password_handles_every_protection() {
        let cases = [
            (Protection::Checking, Protection::Checking, Protection::Checking),
            (Protection::NotChecked, Protection::NotChecked, Protection::NotChecked),
            (
                Protection::EndToEnd { verified: true, words: "End-to-end encrypted".into() },
                Protection::EndToEnd { verified: true, words: "End-to-end encrypted".into() },
                Protection::EndToEnd { verified: true, words: "End-to-end encrypted".into() },
            ),
            (Protection::Plain { words: None }, Protection::PasswordProtected, Protection::Plain { words: None }),
            // A plain token with words (PGP-signed, or zero-access encryption off) gets the password copy too.
            (
                Protection::Plain { words: Some("PGP-signed".into()) },
                Protection::PasswordProtected,
                Protection::Plain { words: Some("PGP-signed".into()) },
            ),
            (Protection::PasswordProtected, Protection::PasswordProtected, Protection::Plain { words: None }),
            (
                Protection::Problem("bad key".into()),
                Protection::Problem("bad key".into()),
                Protection::Problem("bad key".into()),
            ),
            (
                Protection::Invalid("not an address".into()),
                Protection::Invalid("not an address".into()),
                Protection::Invalid("not an address".into()),
            ),
        ];
        for (protection, on, off) in cases {
            assert_eq!(with_password(protection.clone(), true, false), on, "password on: {protection:?}");
            assert_eq!(with_password(protection.clone(), false, false), off, "password off: {protection:?}");
        }
    }
}
