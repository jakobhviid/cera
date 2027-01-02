//! An open account's contacts (ROADMAP.md, M1): listed from the SDK's store, which the account's opening syncs and
//! Proton's events keep current; one contact's card decrypted with the user's keys (its cards fetched once, then
//! kept); deleting through the SDK's queue.

use mail_core_common::actions::contacts::Delete;
use mail_core_common::datatypes::{ContactItemType, LocalContactId};
use mail_core_common::datatypes::contact_details::{ContactField, InspectableContactDetails};
use mail_core_common::models::{Contact, action_delete_contacts};
use mail_stash::orm::Model as _;
use mail_vcard::values::date_and_or_time::MaybeDateAndOrTime;

use crate::actions::{Pending, failed};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

pub mod area;
mod book;
pub mod bond;
pub(crate) mod dav;
mod edit;
mod fields;
mod fill;
mod follow;
pub mod form;
mod groups;
pub(crate) mod keys;
mod merge;
mod name;
pub mod page;
mod pasted;
mod photo;
mod picture;
mod read;
mod share;
mod signature;
pub mod sidebar;
mod sync;
mod transfer;
pub mod undo;
mod vcard;
pub mod window;
pub mod words;
pub use book::{Book, ContactsChanged, Done, Entry, MY_CARD, Order, Section, Source, Style, apart, found, is_mine, merge, sections, split_name, with_address};
pub use edit::{ContactFields, UndoStanding};
pub use fields::Organization;
pub use fill::{CARDS_PAGE, FILL_GAP, Filled, read_cards_page};
pub use follow::{NOT_THERE, Standing, is_gone};
pub use groups::{AddressGroups, ContactGroupRow};
pub use keys::{AddressEncryption, ContactEncryption, EncryptionChange, MAX_KEY_FILE, PinnedKey, Scheme};
pub use merge::{MERGE_GAP, Merged, duplicates};
pub use name::NameParts;
pub use pasted::parse_pasted;
pub use photo::{Crop, MAX_ZOOM, PHOTO_MAX_BYTES, PHOTO_MAX_SOURCE, PHOTO_QUALITY, PHOTO_SIDE, photo_from_jpeg};
pub use picture::{PICTURE_RETRY, WEB_PICTURE_MAX};
pub use share::share_vcards;
pub use signature::{signature_details, signature_of};
pub use sync::{BACKUPS, ChosenBook, Conflict, ConflictKind, LARGE_DELETION, MARK, Stop, SYNC_GAP, Synced, SystemCard, Take, proton_uid};
pub use read::{CardProblem, CardRead, Reads};
pub use transfer::{Copied, Exported, IMPORT_BATCH, IMPORT_GAP, ImportCard, Imported, MAX_IMPORT_FILE, Skipped, VcardFile, export_file_name, read_vcards, why_stopped};

/// One contact in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactRow {
    /// The SDK's local ID.
    pub id: u64,
    pub name: String,
    pub emails: Vec<String>,
}

/// One contact's card: every field Proton keeps that a window shows (DESIGN.md, "The Contacts window").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactCard {
    pub id: u64,
    /// The name shown (vCard FN), which Proton's server keeps as the contact's name.
    pub name: String,
    /// The name in its parts (vCard N), all empty for a card without them.
    pub name_parts: NameParts,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    /// In the order Proton's SDK sorts them, by street first.
    pub addresses: Vec<PostalAddress>,
    pub birthday: Option<Birthday>,
    pub picture: Option<ContactPicture>,
    /// Job titles (TITLE), preferred first.
    pub titles: Vec<String>,
    /// Roles (ROLE): what the person does in the organisation.
    pub roles: Vec<String>,
    /// Organisations (ORG), each with its department.
    pub organizations: Vec<Organization>,
    pub notes: Vec<String>,
    pub nicknames: Vec<String>,
    /// Web addresses (URL), as written.
    pub websites: Vec<String>,
    pub anniversary: Option<Birthday>,
    /// The gender in words (GENDER).
    pub gender: Option<String>,
    /// Languages (LANG), as tags ("da", "en-GB").
    pub languages: Vec<String>,
    /// Time zones (TZ), as written ("Europe/Copenhagen", "-0500").
    pub time_zones: Vec<String>,
    /// Logos (LOGO): shown, never edited; a logo on the web is never loaded, as it would tell the site who looks.
    pub logos: Vec<ContactPicture>,
    /// The members of a group card (MEMBER), as written: shown, never edited.
    pub members: Vec<String>,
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

    /// The picture a card's PHOTO property holds, in any form it is met in: a `data:` URI or a web address (vCard 4,
    /// `VALUE=uri` or not, as Proton's web app and Google write them), or the picture itself in base64 with its type
    /// beside it (vCard 3's `ENCODING=b;TYPE=JPEG`, vCard 2.1's `ENCODING=BASE64`, as iCloud and older phones export),
    /// which the SDK's reader drops without a word. A web address is taken only over `http` or `https`. The value is
    /// read as vCard text, its escapes undone: Proton's web app writes a photo it was given as
    /// `PHOTO;PREF=1:data:image/jpeg;base64\,/9j/...` (ical.js escapes the comma), and a reader that took the value as
    /// it stands found no `;base64,` in it and showed initials (the maintainer's, 2026-12-29).
    pub(crate) fn of_property(property: &vcard::Property) -> Option<Self> {
        use base64::Engine as _;
        let value = property.unescaped();
        let value = value.trim();
        let param = |name: &str| {
            property.params.iter().find_map(|param| {
                let (key, value) = param.split_once('=')?;
                key.trim().eq_ignore_ascii_case(name).then(|| value.trim().trim_matches('"').to_owned())
            })
        };
        let inline = param("ENCODING").is_some_and(|encoding| encoding.eq_ignore_ascii_case("b") || encoding.eq_ignore_ascii_case("base64"));
        if !inline {
            let url = url::Url::parse(value).ok()?;
            return match url.scheme().to_ascii_lowercase().as_str() {
                "data" | "http" | "https" => Self::read(&url),
                _ => None,
            };
        }
        let payload: String = value.chars().filter(|c| !c.is_whitespace()).collect();
        // Padded or not, as writers differ.
        let lenient = base64::engine::GeneralPurpose::new(
            &base64::alphabet::STANDARD,
            base64::engine::GeneralPurposeConfig::new().with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
        );
        let data = lenient.decode(payload).ok().filter(|data| !data.is_empty())?;
        // The type as vCard 3 names it (`JPEG`), as a media type (`image/png`), or vCard 2.1's bare `;JPEG`.
        let named = param("TYPE").or_else(|| property.params.iter().find(|param| !param.contains('=')).cloned()).unwrap_or_default();
        let named = named.to_ascii_lowercase();
        let mime = if named.contains('/') {
            named
        } else if !named.is_empty() {
            format!("image/{}", if named == "jpg" { "jpeg" } else { named.as_str() })
        } else if data.starts_with(&[0x89, b'P', b'N', b'G']) {
            "image/png".to_owned()
        } else if data.starts_with(b"GIF8") {
            "image/gif".to_owned()
        } else {
            "image/jpeg".to_owned()
        };
        Some(Self::Data { mime, data })
    }

    /// The picture a card shows: its PHOTO preferred first (the lowest `PREF`, then the first written) that reads,
    /// from the card's text as decrypted.
    pub(crate) fn of_card(text: &str) -> Option<Self> {
        Self::shown_of(&vcard::parse(text))
    }

    /// The picture shown of a card's `properties`: its PHOTO preferred first that reads.
    pub(crate) fn shown_of(properties: &[vcard::Property]) -> Option<Self> {
        let mut photos: Vec<&vcard::Property> = properties.iter().filter(|property| property.name == "PHOTO").collect();
        let pref = |property: &vcard::Property| {
            property
                .params
                .iter()
                .find_map(|param| param.split_once('=').filter(|(key, _)| key.trim().eq_ignore_ascii_case("PREF")).and_then(|(_, value)| value.trim().parse::<u32>().ok()))
                .unwrap_or(u32::MAX)
        };
        photos.sort_by_key(|property| pref(property));
        photos.into_iter().find_map(Self::of_property)
    }

    /// The picture as a card's PHOTO value.
    pub fn uri(&self) -> String {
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

/// The months' names, for a birthday typed in words.
const MONTH_NAMES: [&str; 12] =
    ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

impl Birthday {
    /// Whether the year (none: any leap year, so 29 February is a day), month and day make a real date.
    pub(crate) fn is_a_day(year: Option<u16>, month: u8, day: u8) -> bool {
        let year = year.map_or(Some(2000), |year| i16::try_from(year).ok());
        year.is_some_and(|year| jiff::civil::Date::new(year, i8::try_from(month).unwrap_or(0), i8::try_from(day).unwrap_or(0)).is_ok())
    }

    /// The birthday as a form shows it for editing: "1815-12-10", "12-10" with no year, or the words as written.
    /// [`Birthday::parse`] reads it back.
    pub fn text(&self) -> String {
        match self {
            Self::Date { year: Some(year), month, day } => format!("{year:04}-{month:02}-{day:02}"),
            Self::Date { year: None, month, day } => format!("{month:02}-{day:02}"),
            Self::Text(text) => text.clone(),
        }
    }

    /// A birthday as a person types it: "1815-12-10" (also "18151210"), "12-10" or "--12-10" with no year, "10
    /// December 1815" or "10 December" (a month's first three letters do), else the words as they are, which Proton
    /// keeps too. Nothing typed is no birthday. What looks like a date and is not a day ("1815-13-10") is an error
    /// in words, never kept as text by mistake.
    pub fn parse(typed: &str) -> Result<Option<Self>, String> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Ok(None);
        }
        let number = |part: &str, digits: std::ops::RangeInclusive<usize>| {
            (digits.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())).then(|| part.parse::<u16>().ok()).flatten()
        };
        let numeric = |parts: &[&str]| match *parts {
            [year, month, day] => Some((number(year, 4..=4), number(month, 1..=2)?, number(day, 1..=2)?)).filter(|(year, ..)| year.is_some()),
            [month, day] => Some((None, number(month, 1..=2)?, number(day, 1..=2)?)),
            _ => None,
        };
        let plain: Vec<&str> = typed.trim_start_matches("--").split('-').collect();
        let compact = (typed.len() == 8).then(|| [&typed[..4], &typed[4..6], &typed[6..]]);
        let words: Vec<&str> = typed.split_whitespace().collect();
        let in_words = |day: &str, month: &str, year: Option<&str>| {
            let month = month.trim_end_matches(',').to_lowercase();
            let at = MONTH_NAMES.iter().position(|name| *name == month || (month.len() == 3 && name.starts_with(&month)))?;
            let year = match year {
                Some(year) => Some(number(year, 4..=4)?),
                None => None,
            };
            Some((year, u16::try_from(at + 1).ok()?, number(day, 1..=2)?))
        };
        let found = match words.as_slice() {
            [day, month] => in_words(day, month, None),
            [day, month, year] => in_words(day, month, Some(year)),
            _ => None,
        }
        .or_else(|| numeric(&plain))
        .or_else(|| compact.as_ref().and_then(|parts| numeric(parts)));
        match found {
            None => Ok(Some(Self::Text(typed.to_owned()))),
            Some((year, month, day)) => match (u8::try_from(month), u8::try_from(day)) {
                (Ok(month), Ok(day)) if Self::is_a_day(year, month, day) => Ok(Some(Self::Date { year, month, day })),
                _ => Err("the birthday is not a day".to_owned()),
            },
        }
    }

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
    /// The account's contacts, by name, as the store has them: no request to Proton. One query of the store, joining
    /// the contacts not deleted with their addresses in the SDK's order of them (`display_order`), as the SDK's list
    /// gives them; the SDK's own list (`Contact::contact_list`) makes three queries a contact, about a second for
    /// 20,000 in a debug build, on every ring (review-contacts-robustness.md, P1; ARCHITECTURE.md, "Using the SDK").
    ///
    /// While the account follows a main account open beside it, Cera's copies of that account's contacts are left out
    /// (`contacts::area`): the main account's cards are the person's.
    pub async fn contacts(&self) -> Result<Vec<ContactRow>, MailError> {
        let tether = self.context().user_stash().connection();
        let mark = self.hidden_mark();
        let mut rows: Vec<ContactRow> = tether
            .do_query(
                "SELECT contacts.local_id, contacts.name, contact_emails.email, contacts.uid FROM contacts \
                 LEFT JOIN contact_emails ON contact_emails.local_contact_id = contacts.local_id \
                 WHERE contacts.deleted = 0 \
                 ORDER BY contacts.local_id, contact_emails.display_order, contact_emails.local_id",
                Vec::new(),
                move |mut found| {
                    let mut rows: Vec<ContactRow> = Vec::new();
                    while let Ok(Some(row)) = found.next() {
                        let (Ok(id), Ok(name), Ok(email)) =
                            (row.get::<_, i64>(0), row.get::<_, String>(1), row.get::<_, Option<String>>(2))
                        else {
                            continue;
                        };
                        let uid: Option<String> = row.get(3).ok().flatten();
                        if area::hides(mark.as_deref(), uid.as_deref().unwrap_or_default()) {
                            continue;
                        }
                        let id = id.unsigned_abs();
                        if rows.last().is_none_or(|last| last.id != id) {
                            rows.push(ContactRow { id, name, emails: Vec::new() });
                        }
                        if let (Some(email), Some(last)) = (email, rows.last_mut()) {
                            last.emails.push(email);
                        }
                    }
                    rows
                },
            )
            .await
            .map_err(sdk)?;
        rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.id));
        Ok(rows)
    }

    /// The account's contacts as the SDK's own list gives them ([`OpenAccount::contacts`] before it was one query):
    /// kept so a test can hold the one query to it.
    #[doc(hidden)]
    pub async fn contacts_as_the_sdk_lists_them(&self) -> Result<Vec<ContactRow>, MailError> {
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

    /// The contact `id`'s card, whole and verified. Its cards are fetched from Proton the first time only. A card
    /// that is not complete (not fetched, not decrypted, not verified) is an error here; [`OpenAccount::read_contact`]
    /// says what is lacking, for a window to show.
    pub async fn contact(&self, id: u64) -> Result<ContactCard, MailError> {
        self.read_contact(id).await?.complete()
    }

    /// Whether the store holds a card of the contact `id`.
    async fn has_cards(&self, id: u64) -> bool {
        let tether = self.context().user_stash().connection();
        let kept: Result<u32, _> = tether
            .query_value("SELECT COUNT(*) FROM contact_cards WHERE local_contact_id = ?", mail_stash::params![LocalContactId::from(id)])
            .await;
        kept.is_ok_and(|kept| kept > 0)
    }

    /// `card` with the name the contact has in the store: the card's FN, which Proton's server keeps as the contact's
    /// name (a card need not have the parts of a name, N, at all).
    async fn named(&self, id: u64, mut card: ContactCard, tether: &mail_stash::stash::Tether) -> Result<ContactCard, MailError> {
        let name = Contact::load(LocalContactId::from(id), tether).await.map_err(sdk)?.map(|contact| contact.name);
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            card.name = name;
        }
        Ok(card)
    }

    /// The contact `id`'s own picture as the store keeps it, never fetched: the one in its card, or the one its card
    /// names on the web, which the contacts' fill fetched through Proton's image proxy ([`OpenAccount::
    /// fill_contact_cards`]); none while the store has no card for it, or the picture is not kept (yet). What the
    /// Contacts list and card, and Mail's list and message head, draw (a card is fetched from Proton only by the fill
    /// or the person opening it, never to draw a picture).
    pub async fn stored_contact_picture(&self, id: u64) -> Option<Vec<u8>> {
        self.stored_contact(id).await.ok().flatten()?.picture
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

/// The card the SDK reads of `details`: the fields Cera takes from it (the others are read from the card's text,
/// `fields::read_into`).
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
            ContactField::Notes(notes) => card.notes.extend(notes),
            _ => {}
        }
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(line: &str) -> Option<ContactPicture> {
        ContactPicture::of_card(&format!("BEGIN:VCARD\r\nVERSION:3.0\r\n{line}\r\nEND:VCARD\r\n"))
    }

    fn photo_v4(line: &str) -> Option<ContactPicture> {
        ContactPicture::of_card(&format!("BEGIN:VCARD\r\nVERSION:4.0\r\n{line}\r\nEND:VCARD\r\n"))
    }

    /// A PHOTO is taken in each form it is met in, its type read from what names it or else from its bytes; one at
    /// an address that is not on the web, or that is not a picture at all, is not.
    #[test]
    fn a_photo_is_read_in_every_form_and_nothing_else_passes_for_one() {
        let data = |mime: &str, data: &[u8]| Some(ContactPicture::Data { mime: mime.to_owned(), data: data.to_vec() });
        let gif = *b"GIF89a";
        assert_eq!(photo("PHOTO;ENCODING=b:R0lGODlh"), data("image/gif", &gif), "the type from the bytes");
        assert_eq!(photo("PHOTO;JPEG;ENCODING=BASE64:R0lGODlh"), data("image/jpeg", &gif), "vCard 2.1's bare type");
        assert_eq!(photo("PHOTO;ENCODING=b;TYPE=JPG:R0lG ODlh"), data("image/jpeg", &gif), "spaces left by a fold");
        assert_eq!(photo("PHOTO;ENCODING=b;TYPE=\"image/png\":R0lGODlh"), data("image/png", &gif));
        assert_eq!(photo("PHOTO;ENCODING=b;TYPE=GIF:R0lGODlh"), data("image/gif", &gif));
        assert_eq!(photo("PHOTO;VALUE=URI:HTTPS://example.com/a.jpg"), Some(ContactPicture::Remote("https://example.com/a.jpg".to_owned())));
        assert_eq!(photo("PHOTO:file:///etc/passwd"), None);
        assert_eq!(photo("PHOTO:cid:part1"), None);
        assert_eq!(photo("PHOTO:not a picture"), None);
        assert_eq!(photo("PHOTO;ENCODING=b;TYPE=JPEG:"), None, "nothing in it");
        assert_eq!(photo("PHOTO;ENCODING=b;TYPE=JPEG:***"), None, "not base64");
        assert_eq!(photo_v4("PHOTO;PREF=1:data:image/gif;base64\\,R0lGODlh"), data("image/gif", &gif), "the web app's escaped comma");
        assert_eq!(
            photo_v4("PHOTO;VALUE=uri:https://example.com/a\\,b.jpg"),
            Some(ContactPicture::Remote("https://example.com/a,b.jpg".to_owned())),
            "an escaped comma in an address"
        );
        assert_eq!(photo("LOGO:https://example.com/logo.png"), None, "a logo is not the contact's picture");
    }

    /// PHOTO edges cover folding, case, vCard 4 data URIs, preference, groups and malformed values.
    #[test]
    fn photo_edges_cover_folding_case_versions_preferences_and_bad_values() {
        let gif = *b"GIF89a";
        let data = |mime: &str| Some(ContactPicture::Data { mime: mime.to_owned(), data: gif.to_vec() });
        let remote = |url: &str| Some(ContactPicture::Remote(url.to_owned()));

        assert_eq!(photo("PHOTO;ENCODING=b;TYPE=JPEG:R0lG\r\n ODlh"), data("image/jpeg"), "a folded line");
        assert_eq!(photo("photo:https://example.com/lower.jpg"), remote("https://example.com/lower.jpg"));
        assert_eq!(photo_v4("PHOTO:data:image/gif;base64,R0lGODlh"), data("image/gif"));
        assert_eq!(photo("PHOTO;encoding=BASE64;type=JpG;X-EXTRA=yes:R0lGODlh"), data("image/jpeg"));
        assert_eq!(photo("PHOTO:"), None);
        assert_eq!(photo("PHOTO:data:image/gif;base64,***"), None);
        assert_eq!(photo("item1.PHOTO:https://example.com/grouped.jpg"), remote("https://example.com/grouped.jpg"));
        assert_eq!(
            photo("PHOTO:https://example.com/first.jpg\r\nPHOTO;PREF=1:https://example.com/preferred.jpg"),
            remote("https://example.com/preferred.jpg")
        );
        assert_eq!(
            photo("PHOTO:https://example.com/first.jpg\r\nPHOTO:https://example.com/second.jpg"),
            remote("https://example.com/first.jpg")
        );
        assert_eq!(
            photo("PHOTO;PREF=1:not a picture\r\nPHOTO:https://example.com/readable.jpg"),
            remote("https://example.com/readable.jpg")
        );
    }

    #[test]
    fn a_birthday_typed_is_read_as_a_date_or_kept_as_words_and_a_wrong_day_is_refused() {
        let date = |year, month, day| Ok(Some(Birthday::Date { year, month, day }));
        assert_eq!(Birthday::parse(""), Ok(None));
        assert_eq!(Birthday::parse("  "), Ok(None));
        assert_eq!(Birthday::parse("1815-12-10"), date(Some(1815), 12, 10));
        assert_eq!(Birthday::parse("18151210"), date(Some(1815), 12, 10));
        assert_eq!(Birthday::parse("12-10"), date(None, 12, 10));
        assert_eq!(Birthday::parse("--12-10"), date(None, 12, 10));
        assert_eq!(Birthday::parse("10 December 1815"), date(Some(1815), 12, 10));
        assert_eq!(Birthday::parse("10 dec"), date(None, 12, 10));
        assert_eq!(Birthday::parse("29 February"), date(None, 2, 29));
        assert_eq!(Birthday::parse("circa 1900"), Ok(Some(Birthday::Text("circa 1900".to_owned()))));
        assert_eq!(Birthday::parse("1900"), Ok(Some(Birthday::Text("1900".to_owned()))));
        for wrong in ["1815-13-10", "2023-02-29", "13-01", "31 June", "0-0"] {
            assert!(Birthday::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_birthday_shown_for_editing_reads_back_as_it_was() {
        for birthday in [
            Birthday::Date { year: Some(1815), month: 12, day: 10 },
            Birthday::Date { year: Some(815), month: 2, day: 3 },
            Birthday::Date { year: None, month: 2, day: 29 },
            Birthday::Text("circa 1900".to_owned()),
        ] {
            assert_eq!(Birthday::parse(&birthday.text()), Ok(Some(birthday.clone())), "{}", birthday.text());
        }
    }
}
