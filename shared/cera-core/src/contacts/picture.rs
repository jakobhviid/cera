//! A contact's picture on the web (a card's PHOTO given as an `http(s)` address, as Google and other clients write
//! it), kept in the account's own store (maintainer, 2026-12-29: "if its web links then we download them to the
//! database (that is local) as a part of the download. the images should be used on both contacts, and the mail
//! overview."). The contacts' fill fetches each once, after the cards, paced as they are, through Proton's image proxy
//! whatever the person's proxy setting, so the site never learns who looks and nothing is asked of it from this
//! computer; every window then reads it from the store and never fetches it (ARCHITECTURE.md, "Contacts").
//!
//! A picture is kept by its address, so it is fetched again only when a card names another; one the proxy could not
//! get is remembered as such and asked again after [`PICTURE_RETRY`], or at once should a card name another. An
//! address no card names any longer is let go at the next fill. All of it is a cache that can be built again.

use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_contacts_common::contact_card::ContactCard as StoredCard;
use mail_core_api::services::proton::ProtonCore as _;
use mail_stash::orm::Model as _;
use mail_stash::params;
use mail_stash::stash::{StashError, Tether};

use super::ContactPicture;
use super::fill::Filled;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::problem::Problem;

/// The table of the pictures kept, which the contacts' watch follows, so a picture fetched rings the list.
pub(crate) const PICTURES: &str = "cera_contact_pictures";

/// The largest picture kept: a contact's picture is drawn at most 96 pixels wide, and Proton's web app keeps its own
/// at 180 pixels, a few kilobytes.
pub const WEB_PICTURE_MAX: usize = 2 * 1024 * 1024;

/// How long a picture the proxy could not get is left before it is asked for again (maintainer, 2026-12-29: "say a
/// week").
pub const PICTURE_RETRY: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
}

/// Makes the pictures' table in the account's store, if it is not there yet.
pub(crate) async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            // `image` is null when the proxy could not get the picture; `tried` is when it was last asked for.
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_contact_pictures (url TEXT PRIMARY KEY, image BLOB, tried INTEGER NOT NULL)",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// What the proxy gave for a picture.
enum Fetched {
    /// The picture.
    Got(Vec<u8>),
    /// Proton answered, but has no picture there worth drawing: remembered for a while.
    Absent,
}

/// `url` as the proxy is asked for it: over `https`, as the SDK's own loader asks (`ImageLoader`'s safe policy).
fn for_proxy(url: &str) -> Option<url::Url> {
    let mut url = url::Url::parse(url).ok()?;
    match url.scheme() {
        "https" => Some(url),
        "http" => url.set_scheme("https").ok().map(|()| url),
        _ => None,
    }
}

impl OpenAccount {
    /// The picture at `url` as the store keeps it, never fetched: none when it is not kept, or the proxy could not get
    /// it.
    pub(crate) async fn kept_web_picture(&self, url: &str) -> Option<Vec<u8>> {
        let tether = self.context().user_stash().connection();
        tether
            .query_value_opt::<Vec<u8>>("SELECT image FROM cera_contact_pictures WHERE url = ? AND image IS NOT NULL", params![url.to_owned()])
            .await
            .ok()
            .flatten()
    }

    /// The person's own picture, for wherever Cera draws the account itself (Proton accounts have none): the picture of
    /// their own contact, the one with one of the account's addresses (the default first, then Proton's order), as
    /// the store keeps it ([`OpenAccount::stored_contact_picture`]). Never a request; none for initials.
    pub async fn own_picture(&self) -> Option<Vec<u8>> {
        let own = self.sending_addresses().await.ok()?;
        let contacts = self.contacts().await.ok()?;
        for address in own {
            let address = address.email.trim().to_lowercase();
            for contact in contacts.iter().filter(|contact| contact.emails.iter().any(|email| email.trim().to_lowercase() == address)) {
                if let Some(picture) = self.stored_contact_picture(contact.id).await {
                    return Some(picture);
                }
            }
        }
        None
    }

    /// The web addresses of the pictures the contacts' cards show, read from the cards the store keeps: no request.
    async fn web_pictures_shown(&self) -> Result<HashSet<String>, MailError> {
        let tether = self.context().user_stash().connection();
        let cards = StoredCard::find(
            "WHERE local_contact_id IN (SELECT local_id FROM contacts WHERE deleted = 0) ORDER BY local_contact_id, local_id",
            params![],
            &tether,
        )
        .await
        .map_err(sdk)?;
        let pgp = mail_crypto_inbox::proton_crypto::new_pgp_provider();
        let keys = self.user_keys(&pgp).await?;
        let mut shown = HashSet::new();
        let mut done: Option<Option<mail_core_common::datatypes::LocalContactId>> = None;
        for card in &cards {
            // A contact shows the picture of its first card that has one, as its card does (`read_stored_cards`).
            if done == Some(card.local_contact_id) {
                continue;
            }
            // Read for the picture's address alone, fetched through Proton's proxy; the card shows its signature's
            // standing when opened.
            let text = super::read::unverified(&pgp, &keys, card).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            match text.as_deref().and_then(ContactPicture::of_card) {
                Some(ContactPicture::Remote(url)) => {
                    shown.insert(url);
                    done = Some(card.local_contact_id);
                }
                Some(ContactPicture::Data { .. }) => done = Some(card.local_contact_id),
                None => {}
            }
        }
        Ok(shown)
    }

    /// Fetches, `gap` apart, each picture a contact's card names on the web that the store does not keep yet, or that
    /// the proxy could not get more than [`PICTURE_RETRY`] ago, one request each, through Proton's image proxy; and
    /// lets go of the pictures no card names any more. Counted in `filled`. Stops at the first failure that says
    /// nothing of the picture (offline, Proton busy, the request guard), keeping what it kept.
    pub(crate) async fn fill_web_pictures(&self, gap: Duration, filled: &mut Filled) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let shown = self.web_pictures_shown().await?;
        let kept: Vec<(String, bool, i64)> = tether
            .do_query("SELECT url, image IS NOT NULL, tried FROM cera_contact_pictures", vec![], |mut rows| {
                let mut kept = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(url), Ok(got), Ok(tried)) = (row.get::<_, String>(0), row.get::<_, bool>(1), row.get::<_, i64>(2)) {
                        kept.push((url, got, tried));
                    }
                }
                kept
            })
            .await
            .map_err(sdk)?;
        let gone: Vec<String> = kept.iter().filter(|(url, ..)| !shown.contains(url)).map(|(url, ..)| url.clone()).collect();
        if !gone.is_empty() {
            tether
                .write_tx(async |tx| -> Result<(), StashError> {
                    for url in gone {
                        tx.execute("DELETE FROM cera_contact_pictures WHERE url = ?", params![url]).await?;
                    }
                    Ok(())
                })
                .await
                .map_err(sdk)?;
        }
        let retry = i64::try_from(PICTURE_RETRY.as_secs()).unwrap_or(i64::MAX);
        let fresh = |url: &String| kept.iter().any(|(kept, got, tried)| kept == url && (*got || now().saturating_sub(*tried) < retry));
        let mut wanted: Vec<&String> = shown.iter().filter(|url| !fresh(url)).collect();
        wanted.sort();
        for (n, url) in wanted.into_iter().enumerate() {
            if n > 0 || filled.asked > 0 {
                tokio::time::sleep(gap).await;
            }
            let fetched = self.through_proxy_once(url, filled).await?;
            let image = match fetched {
                Fetched::Got(image) => {
                    filled.pictures += 1;
                    Some(image)
                }
                Fetched::Absent => None,
            };
            let url = url.clone();
            tether
                .write_tx(async |tx| -> Result<(), StashError> {
                    tx.execute("INSERT OR REPLACE INTO cera_contact_pictures (url, image, tried) VALUES (?, ?, ?)", params![url, image, now()])
                        .await?;
                    Ok(())
                })
                .await
                .map_err(sdk)?;
        }
        Ok(())
    }

    /// One request to Proton's image proxy for the picture at `url`.
    async fn through_proxy_once(&self, url: &str, filled: &mut Filled) -> Result<Fetched, MailError> {
        let Some(proxied) = for_proxy(url) else { return Ok(Fetched::Absent) };
        filled.asked += 1;
        match self.context().session().proxy_img(&proxied, false).await {
            Ok(response) => {
                let typed = response.content_type.as_deref().is_none_or(|kind| kind.starts_with("image/"));
                let fits = !response.image.is_empty() && response.image.len() <= WEB_PICTURE_MAX;
                // The proxy answers an empty body when it could not get the picture (`ImageLoader::fetch_proxied`).
                Ok(if typed && fits { Fetched::Got(response.image) } else { Fetched::Absent })
            }
            Err(error) => match Problem::of(&error) {
                // Proton refused this picture (the site gone, not a picture): it says nothing of the next.
                Some(Problem::Refused { .. }) | None => Ok(Fetched::Absent),
                Some(problem) => Err(MailError::Proton(problem)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The proxy accepts only web URLs, upgrades HTTP, and preserves ports, userinfo, paths and queries.
    #[test]
    fn proxy_addresses_are_https_and_keep_url_parts() {
        let text = |url: &str| for_proxy(url).map(|url| url.to_string());
        assert_eq!(text("http://example.com/picture.jpg"), Some("https://example.com/picture.jpg".to_owned()));
        assert_eq!(text("https://example.com/picture.jpg"), Some("https://example.com/picture.jpg".to_owned()));
        assert_eq!(
            text("HTTP://EXAMPLE.COM:8080/picture.jpg?size=small"),
            Some("https://example.com:8080/picture.jpg?size=small".to_owned())
        );
        assert_eq!(
            text("http://jane:pw@example.org:8080/picture.jpg?size=small"),
            Some("https://jane:pw@example.org:8080/picture.jpg?size=small".to_owned())
        );
        for url in ["ftp://example.com/picture.jpg", "data:image/gif;base64,R0lGODlh", "file:///tmp/picture.jpg", "garbage"] {
            assert_eq!(text(url), None, "{url}");
        }
    }
}
