//! Every contact's card kept on this computer (docs/design/caching.md, step 1; ARCHITECTURE.md, "Contacts"): the cards
//! the store lacks are fetched once, in the background and paced, fifty to a request as Proton's web app exports
//! them; the event loop keeps them fresh after, since a contact's event fetches the contact whole, its cards with it
//! (the SDK's `ContactEventSourceV6::fetch_event_data`, saved by `Contact::handle_event`). A card then opens with no
//! request, and the list shows each contact's own picture: one in the card, or one the card names on the web, which
//! the fill fetches after the cards through Proton's image proxy and keeps (`picture.rs`).

use std::time::Duration;

use mail_contacts_api::{ContactCard as ProtonCard, ContactId};
use mail_contacts_common::contact_card::ContactCard;
use mail_core_common::datatypes::LocalContactId;
use mail_core_common::models::Contact;
use mail_stash::orm::Model as _;
use mail_stash::params;
use serde::Deserialize;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// Contacts to a page of cards: Proton's most for `contacts/v4/contacts/export` (the web app's
/// `QUERY_EXPORT_MAX_PAGESIZE`).
pub const CARDS_PAGE: usize = 50;

/// The time between two of the fill's requests: at most 30 a minute, a tenth of the web app's own export pace
/// (`API_SAFE_INTERVAL`, 100 ms) and far under the request guard's limits (docs/design/caching.md, "Pacing").
pub const FILL_GAP: Duration = Duration::from_secs(2);

/// What a fill did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Requests made of Proton.
    pub asked: usize,
    /// Contacts whose cards are now kept that were not before.
    pub kept: usize,
    /// Contacts still without cards: Proton's pages did not hold them, and each is fetched when opened, as before.
    pub left: usize,
    /// Pictures on the web that cards name, fetched through Proton's image proxy and kept (`picture.rs`).
    pub pictures: usize,
    /// Of the requests, those for pictures on the web.
    pub pictures_asked: usize,
    /// Pictures on the web that cards name and the store does not keep: the proxy could not get them, they were not
    /// pictures, or too large. Asked again after [`super::PICTURE_RETRY`].
    pub pictures_left: usize,
}

/// How the cards the store lacks are fetched: whichever asks Proton less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Every contact's cards by Proton's pages, so many pages.
    Pages(usize),
    /// Each missing contact by itself, as opening its card does.
    OneByOne,
}

/// The way for `missing` contacts without cards among `total`, or none when nothing is missing.
fn way(total: usize, missing: usize) -> Option<Way> {
    if missing == 0 {
        return None;
    }
    let pages = total.max(missing).div_ceil(CARDS_PAGE);
    Some(if pages < missing { Way::Pages(pages) } else { Way::OneByOne })
}

/// One page of Proton's export: each contact's ID and cards (the rest of its answer is not read).
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    #[serde(default)]
    contacts: Vec<Exported>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Exported {
    #[serde(rename = "ID")]
    id: ContactId,
    #[serde(default)]
    cards: Vec<ProtonCard>,
}

/// Why `answer` is not a page of cards as the fill reads one, if it is not (`cera_core::contract`).
pub fn read_cards_page(answer: &serde_json::Value) -> Option<String> {
    if !answer["Contacts"].is_array() {
        return Some("no Contacts".to_owned());
    }
    serde_json::from_value::<Page>(answer.clone()).err().map(|error| error.to_string())
}

/// The contacts listed and not being deleted.
const LISTED: &str = "SELECT COUNT(*) FROM contacts WHERE deleted = 0 AND remote_id IS NOT NULL";
/// Of those, the ones whose cards the store lacks.
const WITHOUT_CARDS: &str = "SELECT local_id FROM contacts WHERE deleted = 0 AND remote_id IS NOT NULL \
     AND local_id NOT IN (SELECT DISTINCT local_contact_id FROM contact_cards WHERE local_contact_id IS NOT NULL)";

impl OpenAccount {
    /// How many of the account's contacts the store holds no cards for: no request.
    pub async fn contacts_without_cards(&self) -> Result<usize, MailError> {
        Ok(self.missing_cards().await?.len())
    }

    /// The contacts whose cards the store lacks, less those the account's reads leave out (Cera's copies of a main
    /// account's contacts while both are open, `contacts::area`): nothing shows them, so the fill asks nothing for
    /// them, and the bond reads what it needs itself.
    async fn missing_cards(&self) -> Result<Vec<LocalContactId>, MailError> {
        let hidden = self.hidden_contacts().await?;
        let tether = self.context().user_stash().connection();
        let mut missing: Vec<LocalContactId> = tether.query_values(WITHOUT_CARDS, params![]).await.map_err(sdk)?;
        missing.retain(|id| !hidden.contains(&id.as_u64()));
        Ok(missing)
    }

    /// Fetches the cards of every contact the store has none for, then each picture a card names on the web that the
    /// store does not keep ([`OpenAccount::stored_contact_picture`]), `gap` between two requests; the cards whichever
    /// way asks Proton less: Proton's pages of fifty when more than a page's worth are missing (the first fill, and after a
    /// refresh from Proton, which empties the cards), else each missing contact by itself. A contact whose cards the
    /// store gained meanwhile (an event, an opening) is left as it is, so nothing newer is written over. Nothing
    /// missing asks nothing. Stops at the first failure (offline, Proton refusing, the request guard), keeping what
    /// it wrote; the next fill goes on from there.
    pub async fn fill_contact_cards(&self, gap: Duration) -> Result<Filled, MailError> {
        let mut tether = self.context().user_stash().connection();
        let total: usize = tether.query_value(LISTED, params![]).await.map_err(sdk)?;
        let missing = self.missing_cards().await?;
        let mut filled = Filled::default();
        match way(total, missing.len()) {
            None => {}
            Some(Way::OneByOne) => {
                for (n, id) in missing.iter().enumerate() {
                    if n > 0 {
                        tokio::time::sleep(gap).await;
                    }
                    filled.asked += 1;
                    // The SDK's own fetch, as opening the card makes it; it skips a contact given cards meanwhile.
                    Contact::sync_with_card(*id, self.context().session(), &mut tether)
                        .await
                        .map_err(|error| MailError::Sdk(format!("{error:#}")))?;
                    filled.kept += 1;
                }
            }
            Some(Way::Pages(pages)) => {
                // A page short of fifty is the last; and never more than the store's count needs, with one page more
                // for contacts made since the last poll.
                for page in 0..=pages {
                    if page > 0 {
                        tokio::time::sleep(gap).await;
                    }
                    filled.asked += 1;
                    let contacts = self.cards_page(page).await?;
                    let last = contacts.len() < CARDS_PAGE;
                    filled.kept += keep_cards(&mut tether, contacts).await?;
                    if last {
                        break;
                    }
                }
            }
        }
        filled.left = self.contacts_without_cards().await?;
        // Then the pictures the cards name on the web, at the same pace: one request each, once.
        self.fill_web_pictures(gap, &mut filled).await?;
        Ok(filled)
    }

    /// One page of every contact's cards, as Proton's web app exports them.
    async fn cards_page(&self, page: usize) -> Result<Vec<Exported>, MailError> {
        use mail_muon::http::HttpReqExt as _;
        let (page, size) = (page.to_string(), CARDS_PAGE.to_string());
        let query = [("Page", page.as_str()), ("PageSize", size.as_str())];
        let request = crate::api::get("/contacts/v4/contacts/export", &query).map_err(sdk)?;
        let response = request.send_with(self.context().session()).await.map_err(sdk)?;
        let answer: Page = response.ok().map_err(sdk)?.into_body_json().map_err(sdk)?;
        Ok(answer.contacts)
    }
}

/// Keeps the cards of each of `contacts` the store lists and holds no cards for, in one write, as the SDK keeps a
/// contact's cards (`Contact::after_save`), and says how many contacts gained them. Proton's export has been known
/// to list a contact once per address (the web app's `uniqueBy`), so a contact given cards here is not given them
/// again.
async fn keep_cards(tether: &mut mail_stash::stash::Tether, contacts: Vec<Exported>) -> Result<usize, MailError> {
    tether
        .write_tx(async |tx| {
            let mut kept = 0;
            for exported in contacts {
                if exported.cards.is_empty() {
                    continue;
                }
                let local: Option<LocalContactId> = tx
                    .query_value_opt("SELECT local_id FROM contacts WHERE remote_id = ? AND deleted = 0 LIMIT 1", params![exported.id.clone()])
                    .await?;
                let Some(local) = local else { continue };
                let held: u32 =
                    tx.query_value("SELECT COUNT(*) FROM contact_cards WHERE local_contact_id = ?", params![local]).await?;
                if held > 0 {
                    continue;
                }
                for card in exported.cards {
                    let mut card = ContactCard {
                        local_contact_id: Some(local),
                        remote_contact_id: Some(exported.id.clone()),
                        ..ContactCard::from(card)
                    };
                    card.save(tx).await?;
                }
                kept += 1;
            }
            Ok::<_, mail_stash::stash::StashError>(kept)
        })
        .await
        .map_err(sdk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_that_asks_less_is_taken() {
        assert_eq!(way(500, 0), None);
        // The first fill: ten pages, not five hundred contacts one by one.
        assert_eq!(way(500, 500), Some(Way::Pages(10)));
        // A few missing among many: each by itself.
        assert_eq!(way(500, 3), Some(Way::OneByOne));
        assert_eq!(way(500, 10), Some(Way::OneByOne));
        assert_eq!(way(500, 11), Some(Way::Pages(10)));
        // One page holds them all: one request rather than two; one missing is one request either way, and by itself
        // it asks only for that contact.
        assert_eq!(way(2, 2), Some(Way::Pages(1)));
        assert_eq!(way(40, 1), Some(Way::OneByOne));
        assert_eq!(way(40, 40), Some(Way::Pages(1)));
    }
}
