//! The person card at the top of the person popover and Go To's person level (DESIGN.md, "One person popover
//! everywhere"): what an account's store says about an address beyond its name, read from this computer alone. A
//! window asks for it as the card opens; nothing in it is fetched, so a card costs Proton nothing. What it says, line by
//! line, is [`said`], which GNOME's card and the Mac's draw alike.

use std::sync::Arc;

use mail_common::datatypes::{LocalConversationId, LocalMessageId, MessageFlags};
use mail_common::models::{Message, MessageBodyMetadata, RawMessageBody};
use mail_core_common::models::ContactEmail;
use mail_stash::orm::Model as _;
use mail_stash::params;
use mail_stash::rusqlite::ToSql;

use crate::contacts::{ContactFields, signature_details};
use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, sdk};
use crate::senders::authenticated;

/// A contact card's job title: its first that says something.
pub fn title_of(card: &crate::contacts::ContactCard) -> Option<String> {
    card.titles.iter().map(|title| title.trim()).find(|title| !title.is_empty()).map(str::to_owned)
}

/// A contact card's organisation, with its department after a comma: its first that has a name.
pub fn organization_of(card: &crate::contacts::ContactCard) -> Option<String> {
    card.organizations.iter().find(|org| !org.name.trim().is_empty()).map(|org| {
        if org.department.trim().is_empty() { org.name.trim().to_owned() } else { format!("{}, {}", org.name.trim(), org.department.trim()) }
    })
}

pub use cera_wire::people::actions_for;

/// The lock's words, where mail to the address is end to end encrypted.
pub const ENCRYPTED: &str = "End-to-end encrypted";
/// Proton's badge beside a Proton address, and its tooltip.
pub const PROTON: &str = "Proton";
pub const PROTON_SAID: &str = "A Proton address";

/// What the card says of the name a message or an event gave, under the card's name.
pub fn given_words(given: &str) -> String {
    format!("Named \u{201c}{given}\u{201d} here")
}

/// Whom a card is for: the name the message or the event gave, the address, the account the person was met in, and
/// that account's name where several are open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whom {
    pub name: String,
    pub address: String,
    pub user_id: Option<String>,
    pub account_name: Option<String>,
}

/// What the open accounts' stores say of an address, merged: the card, and the contact whose photo shows with its
/// account.
#[derive(Clone, Default)]
pub struct Across {
    pub card: PersonCard,
    pub photo: Option<(Arc<OpenAccount>, u64)>,
}

/// Reads what the stores of `accounts` say of `address`, the account chosen in Save Contacts In first (`save_in`), then
/// the account `user_id` (where the person was met, as a name is chosen: `card_names`), then the rest in order: a card
/// in a later account fills in what the first had not (a contact, a title, Proton's word). Asks Proton nothing.
pub async fn read_across(mut accounts: Vec<Arc<OpenAccount>>, user_id: Option<&str>, save_in: Option<&str>, address: &str) -> Across {
    crate::save_in::lookup_order(&mut accounts, |account| account.user_id.as_str(), user_id, save_in);
    let mut across = Across::default();
    let mut card: Option<PersonCard> = None;
    for account in accounts {
        let Ok(read) = account.person_card(address).await else { continue };
        match &mut card {
            None => {
                if let Some(id) = read.contact {
                    across.photo = Some((Arc::clone(&account), id));
                }
                card = Some(read);
            }
            Some(kept) => {
                if kept.contact.is_none() && read.contact.is_some() {
                    across.photo = read.contact.map(|id| (Arc::clone(&account), id));
                    kept.contact = read.contact;
                    kept.title = read.title.clone();
                    kept.organization = read.organization.clone();
                }
                kept.proton |= read.proton;
                kept.encrypted |= read.encrypted;
            }
        }
    }
    across.card = card.unwrap_or_default();
    across.card.latest = None;
    across
}

/// What a card says, line by line, in the order drawn: the name in full (the card's where the address is on one), the
/// job title and organisation, the address where the name is not it, with the lock and Proton's badge where mail to it
/// is end to end encrypted, the account it is filed under where several are open, and the name the message or event
/// gave where it differs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub name: String,
    pub initials: String,
    pub title: Option<String>,
    pub organization: Option<String>,
    pub address: Option<String>,
    pub encrypted: Option<&'static str>,
    pub proton: Option<(&'static str, &'static str)>,
    pub account: Option<String>,
    pub given: Option<String>,
}

impl Said {
    /// What a screen reader says for the card: its lines in order.
    pub fn spoken(&self) -> String {
        let mut parts: Vec<String> = vec![self.name.clone()];
        parts.extend(self.title.clone());
        parts.extend(self.organization.clone());
        parts.extend(self.address.clone());
        parts.extend(self.encrypted.map(str::to_owned));
        parts.extend(self.proton.map(|(_, said)| said.to_owned()));
        parts.extend(self.account.clone());
        parts.extend(self.given.clone());
        parts.join(", ")
    }
}

/// The card for `whom` from the cards' names (`names`) and what the stores said (`card`; the default before they are
/// read).
pub fn said(names: &crate::card_names::CardNames, whom: &Whom, card: &PersonCard) -> Said {
    let user_id = whom.user_id.as_deref();
    let (name, address) = (whom.name.as_str(), whom.address.as_str());
    let named = names.name(user_id, name, address);
    let shown = if named.is_empty() { address.to_owned() } else { named };
    let present = |text: &Option<String>| text.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
    Said {
        initials: crate::initials::initials(&shown),
        address: (shown != address).then(|| address.to_owned()),
        name: shown,
        title: present(&card.title),
        organization: present(&card.organization),
        encrypted: card.encrypted.then_some(ENCRYPTED),
        proton: card.proton.then_some((PROTON, PROTON_SAID)),
        account: whom.account_name.clone(),
        given: names.given_aside(user_id, name, address).map(|given| given_words(&given)),
    }
}

/// What a card shows about an address beyond its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonCard {
    /// The contact whose card holds the address, in this account.
    pub contact: Option<u64>,
    /// The contact's job title, the preferred one, when the card has one.
    pub title: Option<String>,
    /// The contact's organisation, with its department after a comma, when the card has one.
    pub organization: Option<String>,
    /// Mail to the address is end to end encrypted: a Proton address (the contact's address record, or a message from
    /// it that passed its check and that Proton marks as between its users), or a key the person pinned on the card
    /// and encrypts to.
    pub encrypted: bool,
    /// The address is a Proton address.
    pub proton: bool,
    /// The newest message from the address the store holds, for the picture: the list's rules on it give the card's.
    pub latest: Option<MessageRow>,
}

impl OpenAccount {
    /// The card of `address` in this account, from the store alone.
    pub async fn person_card(&self, address: &str) -> Result<PersonCard, MailError> {
        let address = address.trim().to_lowercase();
        let mut card = PersonCard::default();
        if address.is_empty() {
            return Ok(card);
        }
        let latest = self.latest_from(&address).await?;
        // Mail between Proton's own users is marked so by Proton (the sender's `is_proton` is another thing: Proton's
        // official mail, which the pictures mark).
        if let Some(message) = &latest
            && authenticated(message.flags, message.sender.is_proton, &message.label_ids)
            && message.flags.contains(MessageFlags::INTERNAL)
        {
            card.proton = true;
        }
        card.latest = latest.map(crate::mail::row);
        let contact = self.contacts().await?.into_iter().find(|row| row.emails.iter().any(|email| email.trim().eq_ignore_ascii_case(&address)));
        if let Some(contact) = contact {
            card.contact = Some(contact.id);
            if let Some(read) = self.stored_contact(contact.id).await? {
                card.title = title_of(&read.card);
                card.organization = organization_of(&read.card);
            }
            // The contact's address record says whether it is a Proton address, even where its card has no keys.
            let tether = self.context().user_stash().connection();
            let emails = ContactEmail::find("WHERE local_contact_id = ?", params![contact.id], &tether).await.map_err(sdk)?;
            card.proton |= emails.iter().any(|email| email.is_proton && email.email.as_clear_text_str().trim().eq_ignore_ascii_case(&address));
            if let Some(encryption) = self.contact_encryption(contact.id).await?
                && let Some(this) = encryption.addresses.iter().find(|one| one.email.eq_ignore_ascii_case(&address))
            {
                card.proton |= this.proton;
                card.encrypted = this.proton || (!this.keys.is_empty() && this.encrypt != Some(false));
            }
        }
        card.encrypted |= card.proton;
        Ok(card)
    }

    /// Whether the mail the store holds shows `address` to be a Proton address, asking Proton nothing: Proton marked it
    /// so on a recipient of a message (`IsProton`), or a message from it passed its check and came between Proton's own
    /// users (`INTERNAL`). A contact's own `IsProton` is often 0 where the address is Proton's (a contact Proton saved
    /// by itself when a message was sent), so the card's Encryption section asks this too, and never says "No key" of
    /// an address Proton holds the keys of.
    pub(crate) async fn proton_by_mail(&self, address: &str) -> bool {
        let address = address.trim().to_lowercase();
        let tether = self.context().user_stash().connection();
        let query = "WHERE messages.deleted = 0 AND (instr(lower(messages.sender), ?) > 0 \
                     OR instr(lower(messages.to_list), ?) > 0 OR instr(lower(messages.cc_list), ?) > 0 \
                     OR instr(lower(messages.bcc_list), ?) > 0) ORDER BY messages.time DESC LIMIT 50";
        let quoted = format!("\"{address}\"");
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(quoted.clone()), Box::new(quoted.clone()), Box::new(quoted.clone()), Box::new(quoted)];
        let Ok(found) = Message::find(query, params, &tether).await else { return false };
        let same = |other: &str| other.trim().eq_ignore_ascii_case(&address);
        found.iter().any(|message| {
            let to = message.to_list.value.iter().chain(&message.cc_list.value).chain(&message.bcc_list.value);
            let told = to.into_iter().any(|to| to.is_proton && same(to.address.as_clear_text_str()));
            let mailed = same(message.sender.address.as_clear_text_str())
                && !message.flags.contains(MessageFlags::SENT)
                && message.flags.contains(MessageFlags::INTERNAL)
                && authenticated(message.flags, message.sender.is_proton, &message.label_ids);
            told || mailed
        })
    }

    /// The newest message the store holds from `address` (lowercased), not one the person sent.
    async fn latest_from(&self, address: &str) -> Result<Option<Message>, MailError> {
        let tether = self.context().user_stash().connection();
        let query = "WHERE messages.deleted = 0 AND instr(lower(messages.sender), ?) > 0 ORDER BY messages.time DESC LIMIT 20";
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(format!("\"{address}\""))];
        let found = Message::find(query, params, &tether).await.map_err(sdk)?;
        Ok(found
            .into_iter()
            .find(|message| message.sender.address.as_clear_text_str().trim().eq_ignore_ascii_case(address) && !message.flags.contains(MessageFlags::SENT)))
    }

    /// What the signature of `address` in the message `row` (a list's row: a conversation's is its newest message from
    /// `address`) says about them, for New Contact's form: none unless the message is from that address, passed its
    /// domain's check and is outside Spam ([`authenticated`]), and its body is in the store already. Asks Proton
    /// nothing; the person checks what it found before anything is saved.
    pub async fn signature_details(&self, row: &MessageRow, address: &str) -> Result<Option<ContactFields>, MailError> {
        let tether = self.context().user_stash().connection();
        let address = address.trim();
        let message = if row.conversation {
            let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalConversationId::from(row.id))];
            let found = Message::find("WHERE messages.local_conversation_id = ? AND messages.deleted = 0", params, &tether).await.map_err(sdk)?;
            found
                .into_iter()
                .filter(|message| message.sender.address.as_clear_text_str().trim().eq_ignore_ascii_case(address))
                .max_by_key(|message| message.time.as_u64())
        } else {
            Message::load(LocalMessageId::from(row.id), &tether).await.map_err(sdk)?
        };
        let Some(message) = message else { return Ok(None) };
        let Some(local) = message.local_id else { return Ok(None) };
        let sender = &message.sender;
        if !sender.address.as_clear_text_str().trim().eq_ignore_ascii_case(address)
            || message.flags.contains(MessageFlags::SENT)
            || !authenticated(message.flags, sender.is_proton, &message.label_ids)
        {
            return Ok(None);
        }
        let held = RawMessageBody::load(local, &tether).await.map_err(sdk)?.is_some()
            && MessageBodyMetadata::for_message(local, &tether).await.map_err(sdk)?.is_some();
        if !held {
            return Ok(None);
        }
        let name = sender.name.as_clear_text_str().trim().to_owned();
        let read = self.read(local.as_u64()).await?;
        Ok(signature_details(&read.body, read.mime_type.contains("Html"), &name, address))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_names::CardNames;
    use crate::contacts::ContactRow;

    fn whom(name: &str, address: &str) -> Whom {
        Whom { name: name.to_owned(), address: address.to_owned(), user_id: Some("u".to_owned()), account_name: None }
    }

    /// The card says, in order: the name, the title and organisation when a card has them, the address with the lock
    /// and badge where mail to it is end to end encrypted, the account when several are open, and the name given aside.
    #[test]
    fn the_card_says_who_in_order() {
        let mut anna = whom("Anna Berg", "anna@example.com");
        anna.account_name = Some("Work".to_owned());
        let card = PersonCard {
            contact: Some(1),
            title: Some("Senior Engineer".to_owned()),
            organization: Some("Acme A/S, Research".to_owned()),
            encrypted: true,
            proton: true,
            latest: None,
        };
        let said = said(&CardNames::default(), &anna, &card);
        assert_eq!(said.name, "Anna Berg");
        assert_eq!(said.initials, "AB");
        assert_eq!(said.address.as_deref(), Some("anna@example.com"));
        assert_eq!(said.encrypted, Some(ENCRYPTED));
        assert_eq!(said.proton, Some((PROTON, PROTON_SAID)));
        assert_eq!(said.spoken(), "Anna Berg, Senior Engineer, Acme A/S, Research, anna@example.com, End-to-end encrypted, A Proton address, Work");
        // A person who is no contact, named by their address alone: the address once, nothing else.
        let stranger = super::said(&CardNames::default(), &whom("", "bob@example.org"), &PersonCard::default());
        assert_eq!((stranger.name.as_str(), stranger.address, stranger.encrypted, stranger.given), ("bob@example.org", None, None, None));
        // A card's name with the given name aside.
        let names = CardNames::of([("u".to_owned(), vec![ContactRow { id: 1, name: "Dr. Anna Berg".to_owned(), emails: vec!["anna@example.com".to_owned()] }])]);
        let renamed = super::said(&names, &whom("Anna B.", "anna@example.com"), &PersonCard::default());
        assert_eq!(renamed.name, "Dr. Anna Berg");
        assert_eq!(renamed.given.as_deref(), Some("Named \u{201c}Anna B.\u{201d} here"));
    }
}
