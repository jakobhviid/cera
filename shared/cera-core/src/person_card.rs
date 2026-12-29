//! The person card at the top of the person popover and Go To's person level (DESIGN.md, "One person popover
//! everywhere"): what an account's store says about an address beyond its name, read from this computer alone. A
//! window asks for it as the card opens; nothing in it is fetched, so a card costs Proton nothing.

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
