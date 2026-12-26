//! An open account's contacts (ROADMAP.md, M1): listed from the SDK's store, which the account's opening syncs and
//! Proton's events keep current; one contact's card decrypted with the user's keys (its cards fetched once, then
//! kept); deleting through the SDK's queue.

use mail_action_queue::observers::ActionAwaiter;
use mail_core_common::actions::contacts::Delete;
use mail_core_common::datatypes::{ContactItemType, LocalContactId};
use mail_core_common::datatypes::contact_details::{ContactField, InspectableContactDetails};
use mail_core_common::models::{Contact, action_delete_contacts};
use mail_crypto_inbox::proton_crypto_account::keys::UserKeySelector;
use mail_stash::orm::Model as _;

use crate::actions::{Pending, failed};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

mod edit;
mod vcard;
pub use edit::ContactFields;

/// One contact in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactRow {
    /// The SDK's local ID.
    pub id: u64,
    pub name: String,
    pub emails: Vec<String>,
}

/// One contact's card, as far as the windows show it now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactCard {
    pub id: u64,
    pub name: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    /// Each address on one line, its parts joined with commas.
    pub addresses: Vec<String>,
    pub organizations: Vec<String>,
    pub notes: Vec<String>,
}

impl OpenAccount {
    /// The account's contacts, by name, as the store has them: no request to Proton.
    pub async fn contacts(&self) -> Result<Vec<ContactRow>, MailError> {
        let tether = self.context().user_stash().connection();
        let grouped = Contact::contact_list(&tether).await.map_err(sdk)?;
        let mut rows: Vec<ContactRow> = grouped
            .into_iter()
            .flat_map(|group| group.items)
            .filter_map(|item| match item {
                ContactItemType::Contact(contact) => Some(ContactRow {
                    id: contact.local_id.as_u64(),
                    name: contact.name,
                    emails: contact.emails.iter().map(|email| email.email.as_clear_text_str().to_owned()).collect(),
                }),
                ContactItemType::Group(_) => None,
            })
            .collect();
        rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.id));
        Ok(rows)
    }

    /// The contact `id`'s card, decrypted. Its cards are fetched from Proton the first time only.
    pub async fn contact(&self, id: u64) -> Result<ContactCard, MailError> {
        let user = self.context().user_context();
        let mut tether = user.mail_stash().connection();
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = user
            .crypto_key_service()
            .load_with_tether(user, &tether)
            .user_keys(&pgp)
            .await
            .map(UserKeySelector::into_raw_keys)
            .map_err(sdk)?;
        let details =
            InspectableContactDetails::get_from_contact(user.session(), &pgp, &keys, LocalContactId::from(id), &mut tether)
                .await
                .map_err(|error| MailError::Sdk(format!("{error:#}")))?;
        // The name shown is the card's FN, which Proton's server keeps as the contact's name; a card need not have
        // the parts of a name (N) at all.
        let name = Contact::load(LocalContactId::from(id), &tether).await.map_err(sdk)?.map(|contact| contact.name);
        let mut card = card(id, details);
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            card.name = name;
        }
        Ok(card)
    }

    /// Deletes the contacts `ids`, at once in the store and then at Proton.
    pub async fn delete_contacts(&self, ids: &[u64]) -> Result<Pending, MailError> {
        // The mail queue, as Proton's apps queue it (`delete_contact`).
        let queue = self.context().action_queue();
        let finished = ActionAwaiter::new(queue);
        let ids = ids.iter().map(|&id| LocalContactId::from(id)).collect();
        let queued = action_delete_contacts(queue, ids).await.map_err(|error| failed::<Delete>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<Delete>))
    }
}

fn card(id: u64, details: InspectableContactDetails) -> ContactCard {
    let name = &details.extended_name;
    let name = [&name.prefix, &name.first, &name.additional, &name.last, &name.suffix]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let mut card = ContactCard { id, name, ..ContactCard::default() };
    for field in details.fields {
        match field {
            ContactField::Emails(emails) => {
                card.emails.extend(emails.into_iter().map(|email| email.email.as_clear_text_str().to_owned()));
            }
            ContactField::Phones(phones) => card.phones.extend(phones.into_iter().map(|phone| phone.number)),
            ContactField::Address(addresses) => card.addresses.extend(addresses.into_iter().map(|address| {
                [address.street, address.postal_code, address.city, address.region, address.country]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })),
            ContactField::Organizations(organizations) => card.organizations.extend(organizations),
            ContactField::Notes(notes) => card.notes.extend(notes),
            _ => {}
        }
    }
    card
}
