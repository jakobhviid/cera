//! An open account's contacts (ROADMAP.md, M1): listed from the SDK's store, which the account's opening syncs and
//! Proton's events keep current; one contact's card decrypted with the user's keys (its cards fetched once, then
//! kept); deleting through the SDK's queue.

use mail_core_common::actions::contacts::Delete;
use mail_core_common::datatypes::{ContactItemType, LocalContactId};
use mail_core_common::datatypes::contact_details::{ContactField, InspectableContactDetails};
use mail_core_common::models::{Contact, action_delete_contacts};
use mail_crypto_inbox::proton_crypto_account::keys::UserKeySelector;
use mail_stash::orm::Model as _;
use mail_vcard::values::date_and_or_time::MaybeDateAndOrTime;

use crate::actions::{Pending, failed};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

mod book;
mod edit;
mod groups;
mod picture;
mod vcard;
pub use book::{ContactsChanged, Entry, Order, Section, Source, Style, found, merge, sections, split_name, with_address};
pub use edit::ContactFields;
pub use groups::{AddressGroups, ContactGroupRow};
pub use picture::PictureLoad;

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
    /// In the order Proton's SDK sorts them, by street first.
    pub addresses: Vec<PostalAddress>,
    pub birthday: Option<Birthday>,
    pub picture: Option<ContactPicture>,
    pub organizations: Vec<String>,
    pub notes: Vec<String>,
}

/// A contact's picture, as the card holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContactPicture {
    /// In the card: what the web app writes, a JPEG of at most 180 pixels a side (`CONTACT_IMG_SIZE`). A window
    /// shrinks a picture the person chooses to that with the platform's own image code before giving it here.
    Data { mime: String, data: Vec<u8> },
    /// On the web, as another client may write it. A window never loads it itself: it would tell the site who looks.
    Remote(String),
}

impl ContactPicture {
    /// A picture's URI as the SDK reads it (`data:` or `http(s):`, the only kinds it keeps).
    pub(crate) fn read(url: &url::Url) -> Option<Self> {
        use base64::Engine as _;
        if !url.scheme().eq_ignore_ascii_case("data") {
            return Some(Self::Remote(url.to_string()));
        }
        let (head, payload) = url.path().split_once(',')?;
        let mime = head.strip_suffix(";base64")?;
        let payload = percent_decoded(payload);
        let data = base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()?;
        Some(Self::Data { mime: if mime.is_empty() { "image/jpeg".to_owned() } else { mime.to_owned() }, data })
    }

    /// The picture as a card's PHOTO value.
    pub(crate) fn uri(&self) -> String {
        use base64::Engine as _;
        match self {
            Self::Data { mime, data } => format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(data)),
            Self::Remote(url) => url.clone(),
        }
    }
}

/// `text` with `%XX` escapes decoded, as a URL's path may carry a data URI's payload.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |byte: u8| (byte as char).to_digit(16);
        match (bytes[at], bytes.get(at + 1).copied().and_then(hex), bytes.get(at + 2).copied().and_then(hex)) {
            (b'%', Some(high), Some(low)) => {
                out.push(u8::try_from(high * 16 + low).unwrap_or_default());
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A postal address, in the parts Proton's contact window shows (vCard ADR, less the post box and the extended
/// address, which a change keeps as they were).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostalAddress {
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub region: String,
    pub country: String,
}

impl PostalAddress {
    /// The address on one line, its parts joined with commas.
    pub fn line(&self) -> String {
        self.parts().into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
    }

    pub fn is_empty(&self) -> bool {
        self.parts().iter().all(|part| part.trim().is_empty())
    }

    fn parts(&self) -> [&str; 5] {
        [&self.street, &self.postal_code, &self.city, &self.region, &self.country]
    }

    /// The address with each part trimmed.
    pub(crate) fn trimmed(&self) -> Self {
        let trim = |part: &String| part.trim().to_owned();
        Self {
            street: trim(&self.street),
            postal_code: trim(&self.postal_code),
            city: trim(&self.city),
            region: trim(&self.region),
            country: trim(&self.country),
        }
    }
}

/// A birthday as a card gives it: a date, perhaps without its year, or words ("circa 1900").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Birthday {
    Date { year: Option<u16>, month: u8, day: u8 },
    Text(String),
}

impl Birthday {
    /// A birthday as Proton's SDK reads one: a date needs its month and day; anything else is shown as written.
    pub(crate) fn read(value: MaybeDateAndOrTime) -> Option<Self> {
        let birthday = match value {
            MaybeDateAndOrTime::DateAndOrTime(date) => match (date.0.month, date.0.day) {
                (Some(month), Some(day)) => Self::Date { year: date.0.year, month, day },
                _ => Self::Text(date.0.year?.to_string()),
            },
            MaybeDateAndOrTime::Text(text) if text.trim().is_empty() => return None,
            MaybeDateAndOrTime::Text(text) => Self::Text(text),
        };
        Some(birthday)
    }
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

    /// The contact `id`'s own picture, only when its card is in the store already (a card is fetched from Proton the
    /// first time it is opened, never to draw a list): a list row shows it, else initials. A picture on the web is not
    /// loaded here (it needs a request, and tells its site who looks).
    pub async fn stored_contact_picture(&self, id: u64) -> Option<Vec<u8>> {
        let tether = self.context().user_stash().connection();
        let kept: u32 = tether
            .query_value("SELECT COUNT(*) FROM contact_cards WHERE local_contact_id = ?", mail_stash::params![LocalContactId::from(id)])
            .await
            .ok()?;
        if kept == 0 {
            return None;
        }
        match self.contact(id).await.ok()?.picture {
            Some(ContactPicture::Data { data, .. }) => Some(data),
            _ => None,
        }
    }

    /// Deletes the contacts `ids`, at once in the store and then at Proton.
    pub async fn delete_contacts(&self, ids: &[u64]) -> Result<Pending, MailError> {
        // The mail queue, as Proton's apps queue it (`delete_contact`).
        let queue = self.context().action_queue();
        let finished = crate::actions::Finished::new(self.context());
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
            ContactField::Address(addresses) => card.addresses.extend(addresses.into_iter().map(|address| PostalAddress {
                street: address.street.unwrap_or_default(),
                postal_code: address.postal_code.unwrap_or_default(),
                city: address.city.unwrap_or_default(),
                region: address.region.unwrap_or_default(),
                country: address.country.unwrap_or_default(),
            })),
            ContactField::Birthday(birthday) => card.birthday = Birthday::read(birthday),
            ContactField::Photos(photos) => card.picture = photos.first().and_then(ContactPicture::read),
            ContactField::Organizations(organizations) => card.organizations.extend(organizations),
            ContactField::Notes(notes) => card.notes.extend(notes),
            _ => {}
        }
    }
    card
}
