//! A contact's picture on the web (a card's PHOTO given as an `http(s)` address, as Google and other clients write
//! it), kept in the account's own store (maintainer, 2026-12-29: "if its web links then we download them to the
//! database (that is local) as a part of the download. the images should be used on both contacts, and the mail
//! overview."). The contacts' fill fetches each once, after the cards, paced as they are, through Proton's image proxy
//! whatever the person's proxy setting, so the site never learns who looks and nothing is asked of it from this
//! computer; every window then reads it from the store and never fetches it (ARCHITECTURE.md, "Contacts").
//!
//! A picture is kept by its address, so it is fetched again only when a card names another; one the proxy could not
//! get is remembered as such and asked again after [`PICTURE_RETRY`], or at once should a card name another, or once
//! should Cera's rules for taking one change ([`PICTURE_RULES`]). An address no card names any longer is let go at the
//! next fill. All of it is a cache that can be built again.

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

/// Which rules for taking a picture a row of the table was judged by. A picture not got under earlier rules is asked
/// again once, at the next fill, whatever its week: 2.0 to 2.3 asked the proxy for an `http` address over `https`
/// and refused an answer whose type did not say `image/`, so a picture the web app shows could be held as "none" for a
/// week (the maintainer's, 2026-12-29). 1: the address as the card writes it, the bytes judged as a picture.
pub const PICTURE_RULES: i64 = 1;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
}

/// Makes the pictures' table in the account's store, if it is not there yet.
pub(crate) async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            // `image` is null when the proxy could not get the picture; `tried` is when it was last asked for; `rules`
            // which [`PICTURE_RULES`] judged it (0 for a row kept before there were any).
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_contact_pictures (url TEXT PRIMARY KEY, image BLOB, tried INTEGER NOT NULL, \
                 rules INTEGER NOT NULL DEFAULT 0)",
                vec![],
            )
            .await?;
            let ruled: u32 =
                tx.query_value("SELECT COUNT(*) FROM pragma_table_info('cera_contact_pictures') WHERE name = 'rules'", params![]).await?;
            if ruled == 0 {
                tx.execute("ALTER TABLE cera_contact_pictures ADD COLUMN rules INTEGER NOT NULL DEFAULT 0", vec![]).await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// What the proxy gave for a picture.
enum Fetched {
    /// The picture.
    Got(Vec<u8>),
    /// Proton answered, but has no picture there worth drawing, for the reason given (for the log; never the
    /// address): remembered for a while.
    Absent(&'static str),
}

/// `url` as the proxy is asked for it: as the card writes it, `http` or `https`, as Proton's web app asks
/// (`getContactImageSource`). The proxy fetches it, so the site sees Proton and never the person, over either; an
/// `http` address asked over `https` instead fails at a site that has no `https`, and the picture the web app shows
/// would stay initials here.
fn for_proxy(url: &str) -> Option<url::Url> {
    let url = url::Url::parse(url).ok()?;
    matches!(url.scheme(), "https" | "http").then_some(url)
}

/// What the proxy's answer is as a contact's picture: its bytes when they are a picture a window draws (judged by
/// the bytes, since a site may name any type, or none) and no larger than [`WEB_PICTURE_MAX`]; else why not.
fn judged(image: Vec<u8>) -> Fetched {
    if image.is_empty() {
        // The proxy answers an empty body when it could not get the picture (`ImageLoader::fetch_proxied`).
        Fetched::Absent("the proxy could not get it")
    } else if image.len() > WEB_PICTURE_MAX {
        Fetched::Absent("larger than a contact's picture may be")
    } else if !crate::senders::picture_like(&image) {
        Fetched::Absent("not a picture Cera can draw")
    } else {
        Fetched::Got(image)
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
    /// The cards the account's reads leave out (a bond's copies, `contacts::area`) show none.
    async fn web_pictures_shown(&self) -> Result<HashSet<String>, MailError> {
        let hidden = self.hidden_contacts().await?;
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
            if done == Some(card.local_contact_id) || card.local_contact_id.is_some_and(|id| hidden.contains(&id.as_u64())) {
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
        let kept: Vec<(String, bool, i64, i64)> = tether
            .do_query("SELECT url, image IS NOT NULL, tried, rules FROM cera_contact_pictures", vec![], |mut rows| {
                let mut kept = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(url), Ok(got), Ok(tried), Ok(rules)) =
                        (row.get::<_, String>(0), row.get::<_, bool>(1), row.get::<_, i64>(2), row.get::<_, i64>(3))
                    {
                        kept.push((url, got, tried, rules));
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
        // Kept, or not got lately under the rules of now: not asked. One not got under earlier rules is asked again.
        let fresh = |url: &String| {
            kept.iter().any(|(kept, got, tried, rules)| {
                kept == url && (*got || (*rules >= PICTURE_RULES && now().saturating_sub(*tried) < retry))
            })
        };
        let got = |url: &String| kept.iter().any(|(kept, got, ..)| kept == url && *got);
        let mut wanted: Vec<&String> = shown.iter().filter(|url| !fresh(url)).collect();
        wanted.sort();
        filled.pictures_left = shown.iter().filter(|url| !got(url)).count();
        for (n, url) in wanted.into_iter().enumerate() {
            if n > 0 || filled.asked > 0 {
                tokio::time::sleep(gap).await;
            }
            let fetched = self.through_proxy_once(url, filled).await?;
            let image = match fetched {
                Fetched::Got(image) => {
                    filled.pictures += 1;
                    filled.pictures_left = filled.pictures_left.saturating_sub(1);
                    Some(image)
                }
                Fetched::Absent(why) => {
                    tracing::info!(why, "a contact's picture on the web was not kept");
                    None
                }
            };
            let url = url.clone();
            tether
                .write_tx(async |tx| -> Result<(), StashError> {
                    tx.execute(
                        "INSERT OR REPLACE INTO cera_contact_pictures (url, image, tried, rules) VALUES (?, ?, ?, ?)",
                        params![url, image, now(), PICTURE_RULES],
                    )
                    .await?;
                    Ok(())
                })
                .await
                .map_err(sdk)?;
        }
        Ok(())
    }

    /// How many pictures the contacts' cards name on the web that the next fill would fetch (not kept, and not found
    /// missing lately under the rules of now): what a backup fetches first. The store only.
    pub(crate) async fn web_pictures_to_fetch(&self) -> Result<usize, MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let shown = self.web_pictures_shown().await?;
        let retry = i64::try_from(PICTURE_RETRY.as_secs()).unwrap_or(i64::MAX);
        let fresh: HashSet<String> = tether
            .do_query("SELECT url, image IS NOT NULL, tried, rules FROM cera_contact_pictures", vec![], move |mut rows| {
                let mut fresh = HashSet::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(url), Ok(got), Ok(tried), Ok(rules)) =
                        (row.get::<_, String>(0), row.get::<_, bool>(1), row.get::<_, i64>(2), row.get::<_, i64>(3))
                        && (got || (rules >= PICTURE_RULES && now().saturating_sub(tried) < retry))
                    {
                        fresh.insert(url);
                    }
                }
                fresh
            })
            .await
            .map_err(sdk)?;
        Ok(shown.iter().filter(|url| !fresh.contains(*url)).count())
    }

    /// Keeps each of `urls` as an earlier version did when the proxy could not get it: not got, tried now, judged by no
    /// rules. For the tests, to show such a picture is asked once again.
    #[doc(hidden)]
    pub async fn web_pictures_not_got_under_earlier_rules(&self, urls: &[&str]) {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await.expect("the pictures' table");
        let urls: Vec<String> = urls.iter().map(|url| (*url).to_owned()).collect();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for url in urls {
                    tx.execute("INSERT OR REPLACE INTO cera_contact_pictures (url, image, tried, rules) VALUES (?, NULL, ?, 0)", params![url, now()])
                        .await?;
                }
                Ok(())
            })
            .await
            .expect("kept");
    }

    /// One request to Proton's image proxy for the picture at `url`.
    async fn through_proxy_once(&self, url: &str, filled: &mut Filled) -> Result<Fetched, MailError> {
        let Some(proxied) = for_proxy(url) else { return Ok(Fetched::Absent("not a web address")) };
        filled.asked += 1;
        filled.pictures_asked += 1;
        match self.context().session().proxy_img(&proxied, false).await {
            Ok(response) => Ok(judged(response.image)),
            Err(error) => match Problem::of(&error) {
                // Proton refused this picture (the site gone, not a picture): it says nothing of the next.
                Some(Problem::Refused { .. }) | None => Ok(Fetched::Absent("Proton refused it")),
                Some(problem) => Err(MailError::Proton(problem)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The proxy is asked for web addresses only, as the card writes them (an `http` one stays `http`, as the web app
    /// asks), with their ports, user, paths and queries.
    #[test]
    fn proxy_addresses_are_asked_as_written() {
        let text = |url: &str| for_proxy(url).map(|url| url.to_string());
        assert_eq!(text("http://example.com/picture.jpg"), Some("http://example.com/picture.jpg".to_owned()));
        assert_eq!(text("https://example.com/picture.jpg"), Some("https://example.com/picture.jpg".to_owned()));
        assert_eq!(
            text("HTTP://EXAMPLE.COM:8080/picture.jpg?size=small"),
            Some("http://example.com:8080/picture.jpg?size=small".to_owned())
        );
        assert_eq!(
            text("https://jane:pw@example.org:8080/picture.jpg?size=small"),
            Some("https://jane:pw@example.org:8080/picture.jpg?size=small".to_owned())
        );
        for url in ["ftp://example.com/picture.jpg", "data:image/gif;base64,R0lGODlh", "file:///tmp/picture.jpg", "garbage"] {
            assert_eq!(text(url), None, "{url}");
        }
    }

    /// An answer is kept when its bytes are a picture of a size a contact's may be, whatever type the site named.
    #[test]
    fn an_answer_is_judged_by_its_bytes() {
        let kept = |bytes: &[u8]| matches!(judged(bytes.to_vec()), Fetched::Got(_));
        assert!(kept(b"\xff\xd8\xff\xe0jpeg"), "a JPEG");
        assert!(kept(b"\x89PNG\r\n\x1a\n"), "a PNG");
        assert!(kept(b"RIFF\0\0\0\0WEBPVP8 "), "a WebP");
        assert!(!kept(b""), "the proxy could not get it");
        assert!(!kept(b"<html>Not found</html>"), "a page, not a picture");
        let mut huge = b"\xff\xd8\xff".to_vec();
        huge.resize(WEB_PICTURE_MAX + 1, 0);
        assert!(!kept(&huge), "too large");
        huge.truncate(WEB_PICTURE_MAX);
        assert!(kept(&huge), "at the cap");
    }
}
