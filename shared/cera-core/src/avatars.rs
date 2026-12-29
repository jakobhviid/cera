//! Pictures from Gravatar and Libravatar (DESIGN.md, "Sender pictures", 3; the maintainer's decision, 2026-12-29):
//! the picture a sender keeps of themselves at the services people keep one in, strictly opt-in. Preferences, Privacy
//! and Security, "Pictures from Gravatar and Libravatar", off until the person turns it on, since it sends a hash of
//! each sender's address to a service outside Proton, which could tell whom the person corresponds with.
//!
//! **One service, asked from this computer:** Libravatar's own server ([`SERVICE`]), with the SHA-256 of the address
//! (trimmed, lowercased) and `d=404`, so a sender with no picture is a 404 and never a made-up one. Libravatar answers
//! from Gravatar itself where it has none of its own (its `/gravatarproxy/` on the same host), so one request asks
//! both, and Gravatar never sees the person's computer. A redirect is followed only on that host. Libravatar's
//! federation (a domain's own `_avatars-sec._tcp` server) is not followed: it would have the person's computer ask the
//! sender's own server, which then learns who received its mail and from where, the thing Proton's image proxy keeps
//! from every sender (DESIGN.md, "Sender pictures", Fetching). Gravatar's profiles (job title, company) are left out:
//! its API wants a key for anything but its legacy endpoints, which it discourages.
//!
//! **Fetching is its own step** ([`OpenAccount::fill_sender_avatars`]), never a row's: a window reads what is kept and
//! nothing more. The fill reads the newest messages the store holds, picks the senders the rules give a picture, and
//! asks for each address not kept, one at a time, a gap apart, a few each time. Each answer, a picture or "none", is
//! kept on this computer with the other sender pictures (`sender-avatars`, by hash, for every account at once) for a
//! month. Turning the setting off stops all asking and removes what was fetched. These requests go to Libravatar, not
//! Proton, so Proton's request guard does not count them; `tests/core/avatars.rs` shows one ask per address, none with
//! the setting off, none for an unauthenticated or a Proton sender.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_common::datatypes::MessageFlags;
use mail_common::models::{MailSettings, Message};
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use sha2::Digest as _;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::senders::{authenticated, domain_of, org_domain, shared};

/// Libravatar's server for pictures over HTTPS, its federation's fallback (wiki.libravatar.org/api).
pub const SERVICE: &str = "https://seccdn.libravatar.org";

/// How long a picture, or a sender's having none, is kept before it is asked for again.
pub const LIFE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The size asked for, in pixels: the largest avatar drawn (48, the list's Relaxed rows; 96, a card) at twice the
/// scale, within Libravatar's 1 to 512.
pub const SIZE: u32 = 192;

/// The largest picture taken.
pub const LARGEST: usize = 512 * 1024;

/// The gap between two asks of one fill.
pub const GAP: Duration = Duration::from_secs(2);

/// At most this many asks a fill: the rest wait for the next.
pub const AT_MOST: usize = 30;

/// The newest messages a fill reads for its senders.
const NEWEST: i64 = 400;

/// How long one ask may take.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Proton's own mail domains, and its aliases': Proton keeps no picture for them, and none is asked for (DESIGN.md,
/// "Sender pictures", 3).
pub const PROTON_DOMAINS: &[&str] =
    &["proton.me", "protonmail.com", "protonmail.ch", "pm.me", "proton.ch", "passmail.net", "passmail.com", "passinbox.com", "simplelogin.com"];

/// What Libravatar is sent for `address`: the SHA-256 of the address trimmed and lowercased, in hex, as Libravatar and
/// Gravatar both take it.
pub fn hash(address: &str) -> String {
    hex::encode(sha2::Sha256::digest(address.trim().to_lowercase().as_bytes()))
}

/// Whether `org` is one of Proton's own domains.
pub fn proton_domain(org: &str) -> bool {
    PROTON_DOMAINS.contains(&org)
}

/// Whether `bytes` look like a picture a window draws (PNG, JPEG, GIF, WebP).
fn picture_like(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF8")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

/// What the service said of one address.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Picture(Vec<u8>),
    /// A 404: the sender keeps no picture there.
    None,
}

/// Why a fill stopped before its end: offline, the service busy or refusing. Nothing is kept for the address asked.
#[derive(Debug)]
struct Stop;

/// What one fill did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Requests to the service.
    pub asked: usize,
    /// Of those, the pictures kept.
    pub pictures: usize,
}

/// The pictures from Gravatar and Libravatar, one for every account (an address's picture is the same whichever
/// account had mail from it): whether the person turned them on, the service, and what is kept.
pub struct Avatars {
    on: AtomicBool,
    service: Mutex<String>,
    folder: PathBuf,
    /// The client, made for the service it asks (its redirects stay on that host).
    client: Mutex<Option<(String, reqwest::Client)>>,
    /// Held to keep an answer or to remove them all, so an answer arriving as the setting goes off is not kept.
    keeping: Mutex<()>,
    /// One fill at a time, whichever account's, so two accounts' fills never ask for the same address.
    filling: tokio::sync::Mutex<()>,
}

impl Avatars {
    /// Off, keeping its answers in `cache`'s `sender-avatars`.
    pub(crate) fn new(cache: &Path) -> Self {
        Self {
            on: AtomicBool::new(false),
            service: Mutex::new(SERVICE.to_owned()),
            folder: cache.join("sender-avatars"),
            client: Mutex::new(None),
            keeping: Mutex::new(()),
            filling: tokio::sync::Mutex::new(()),
        }
    }

    /// Whether the person turned them on.
    pub fn on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }

    /// Turns them on or off, as Preferences says. Off stops all asking (a fill under way asks nothing more) and
    /// removes every answer kept.
    pub fn set_on(&self, on: bool) {
        let _keeping = self.keeping.lock().expect("the avatars' lock");
        self.on.store(on, Ordering::SeqCst);
        if !on
            && self.folder.exists()
            && let Err(error) = std::fs::remove_dir_all(&self.folder)
        {
            tracing::warn!(%error, "the pictures from Gravatar and Libravatar could not be removed");
        }
    }

    /// Asks another server than Libravatar's: a fake one, for the tests and the lab.
    pub fn set_service(&self, address: &str) {
        *self.service.lock().expect("the avatars' service") = address.trim_end_matches('/').to_owned();
    }

    fn path(&self, hash: &str) -> PathBuf {
        self.folder.join(format!("{hash}.img"))
    }

    /// What is kept for `hash` and younger than [`LIFE`]: `Some(Some(picture))`, `Some(None)` for a sender with
    /// none, `None` when nothing is kept (or it is old, or the setting is off).
    fn kept(&self, hash: &str) -> Option<Option<Vec<u8>>> {
        if !self.on() {
            return None;
        }
        let path = self.path(hash);
        let age = std::fs::metadata(&path).ok()?.modified().ok()?.elapsed().unwrap_or_default();
        if age >= LIFE {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        Some((!bytes.is_empty()).then_some(bytes))
    }

    /// The picture kept for `address`, if one is: never a request.
    pub fn kept_picture(&self, address: &str) -> Option<Vec<u8>> {
        self.kept(&hash(address)).flatten()
    }

    /// The picture of the person's own `address`, for their account's picture (DESIGN.md, "Sign-in and accounts"):
    /// the one kept, else asked for once and kept, a picture or "none", as a sender's is. None with the setting off,
    /// for an address at one of Proton's domains, or when the service could not answer. One request a month at most.
    pub(crate) async fn own_picture(&self, address: &str) -> Option<Vec<u8>> {
        let org = crate::senders::domain_of(address).as_deref().and_then(org_domain)?;
        if !self.on() || proton_domain(&org) {
            return None;
        }
        let hash = hash(address);
        if let Some(kept) = self.kept(&hash) {
            return kept;
        }
        let answer = self.ask(&hash).await.ok()?;
        self.keep(&hash, &answer);
        match answer {
            Answer::Picture(bytes) => Some(bytes),
            Answer::None => None,
        }
    }

    /// Keeps `answer` for `hash`, unless the setting went off meanwhile.
    fn keep(&self, hash: &str, answer: &Answer) {
        let _keeping = self.keeping.lock().expect("the avatars' lock");
        if !self.on() {
            return;
        }
        let bytes: &[u8] = match answer {
            Answer::Picture(bytes) => bytes,
            Answer::None => &[],
        };
        let _ = std::fs::create_dir_all(&self.folder);
        if let Err(error) = std::fs::write(self.path(hash), bytes) {
            tracing::warn!(%error, "a picture from Libravatar could not be kept");
        }
    }

    /// The client for `service`: no cookies, no referrer, a plain name, redirects only on the service's own host.
    fn client(&self, service: &str) -> Option<reqwest::Client> {
        let mut client = self.client.lock().expect("the avatars' client");
        if let Some((made_for, made)) = &*client
            && made_for == service
        {
            return Some(made.clone());
        }
        let host = url::Url::parse(service).ok().and_then(|url| url.host_str().map(str::to_owned));
        let policy = reqwest::redirect::Policy::custom(move |attempt| {
            let same = attempt.url().host_str().map(str::to_owned) == host;
            if same && attempt.previous().len() < 3 { attempt.follow() } else { attempt.stop() }
        });
        let made = reqwest::Client::builder()
            .user_agent("Cera")
            .redirect(policy)
            .timeout(TIMEOUT)
            .build()
            .inspect_err(|error| tracing::warn!(%error, "no client for Libravatar"))
            .ok()?;
        client.replace((service.to_owned(), made.clone()));
        Some(made)
    }

    /// One request for `hash`'s picture.
    async fn ask(&self, hash: &str) -> Result<Answer, Stop> {
        let service = self.service.lock().expect("the avatars' service").clone();
        let client = self.client(&service).ok_or(Stop)?;
        let address = format!("{service}/avatar/{hash}?s={SIZE}&d=404");
        let response = client.get(&address).send().await.map_err(|_| Stop)?;
        match response.status().as_u16() {
            404 => Ok(Answer::None),
            200 => {
                let typed = response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|kind| kind.to_str().ok())
                    .is_none_or(|kind| kind.starts_with("image/"));
                if response.content_length().is_some_and(|length| length > LARGEST as u64) {
                    return Ok(Answer::None);
                }
                let bytes = response.bytes().await.map_err(|_| Stop)?;
                Ok(if typed && bytes.len() <= LARGEST && picture_like(&bytes) { Answer::Picture(bytes.to_vec()) } else { Answer::None })
            }
            // A redirect off the service's host is not followed: no picture from there.
            300..=399 => Ok(Answer::None),
            // Busy, refusing, or broken: ask again at the next fill.
            _ => Err(Stop),
        }
    }
}

impl OpenAccount {
    pub(crate) fn avatars(&self) -> &Arc<Avatars> {
        &self.avatars
    }

    /// The picture from Gravatar or Libravatar for the sender of `message`, at `address` of `org`, if the setting is
    /// on, one is kept, and the rules allow it: authenticated (checked by the caller), not a Proton address, and a
    /// sender one knows ([`OpenAccount::avatar_allowed`]). Never a request.
    pub(crate) async fn kept_avatar(&self, message: &Message, address: &str, org: &str, domain_known: bool) -> Option<Vec<u8>> {
        if !self.avatars().on() || proton_domain(org) {
            return None;
        }
        let picture = self.avatars().kept_picture(address)?;
        self.avatar_allowed(address, org, message.time.as_u64(), domain_known).await.then_some(picture)
    }

    /// Whether a picture of its own may show for the sender at `address` of `org` (DESIGN.md, "Sender pictures", rule
    /// 2, as for website icons): a sender one knows. At a shared mail provider, whose domain says nothing, the address
    /// itself: a contact has it, the person wrote to it, or it mailed them before `time` with its check passed, outside
    /// Spam, as the store holds it. Elsewhere the domain, as for its website icon (`domain_known`, which the caller has
    /// from the person's history). Read from the store only.
    async fn avatar_allowed(&self, address: &str, org: &str, time: u64, domain_known: bool) -> bool {
        if !shared(org) {
            return domain_known;
        }
        self.address_known(address, time).await
    }

    /// Whether the person knows `address`, from this computer alone: a contact has it, or the store holds mail they
    /// sent to it, or mail from it before `time` that passed its check, outside Spam.
    async fn address_known(&self, address: &str, time: u64) -> bool {
        if self.contacts_have(address).await {
            return true;
        }
        let tether = self.context().user_stash().connection();
        let query = "WHERE messages.deleted = 0 AND messages.time < ? AND (instr(lower(messages.sender), ?) > 0 \
                     OR instr(lower(messages.to_list), ?) > 0 OR instr(lower(messages.cc_list), ?) > 0 \
                     OR instr(lower(messages.bcc_list), ?) > 0) ORDER BY messages.time DESC LIMIT 50";
        let quoted = format!("\"{address}\"");
        let params: Vec<Box<dyn ToSql + Send>> = vec![
            Box::new(i64::try_from(time).unwrap_or(i64::MAX)),
            Box::new(quoted.clone()),
            Box::new(quoted.clone()),
            Box::new(quoted.clone()),
            Box::new(quoted),
        ];
        let Ok(found) = Message::find(query, params, &tether).await else { return false };
        found.iter().any(|message| {
            let same = |other: &str| other.trim().eq_ignore_ascii_case(address);
            let wrote = message.flags.contains(MessageFlags::SENT)
                && message.to_list.value.iter().chain(&message.cc_list.value).chain(&message.bcc_list.value).any(|to| same(to.address.as_clear_text_str()));
            let mailed = same(message.sender.address.as_clear_text_str())
                && !message.flags.contains(MessageFlags::SENT)
                && authenticated(message.flags, message.sender.is_proton, &message.label_ids);
            wrote || mailed
        })
    }

    /// Asks Libravatar, `gap` apart, for the picture of each sender of the store's newest messages the rules give one
    /// and nothing is kept for, [`AT_MOST`] at most; keeps each answer, a picture or "none". Asks nothing with the
    /// setting off, with Proton's Show Sender Images off, or for a sender whose message did not pass its check, was
    /// marked spam or phishing, is at one of Proton's domains, or that the person does not know (by what this computer
    /// keeps: never a question to Proton). Stops at the first failure (offline, the service busy), keeping what it
    /// kept, and as soon as the setting goes off.
    pub async fn fill_sender_avatars(&self, gap: Duration) -> Result<Filled, MailError> {
        let avatars = Arc::clone(self.avatars());
        let mut filled = Filled::default();
        if !avatars.on() {
            return Ok(filled);
        }
        let _one = avatars.filling.lock().await;
        let tether = self.context().user_stash().connection();
        if MailSettings::get_or_default(&tether).await.hide_sender_images {
            return Ok(filled);
        }
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(NEWEST)];
        let newest = Message::find("WHERE messages.deleted = 0 ORDER BY messages.time DESC LIMIT ?", params, &tether).await.map_err(sdk)?;
        let mut seen = HashSet::new();
        let mut wanted = Vec::new();
        for message in &newest {
            let address = message.sender.address.as_clear_text_str().trim().to_lowercase();
            if address.is_empty() || !seen.insert(address.clone()) {
                continue;
            }
            if wanted.len() >= AT_MOST {
                break;
            }
            let hash = hash(&address);
            if avatars.kept(&hash).is_some() || !self.avatar_wanted(message, &address).await {
                continue;
            }
            wanted.push(hash);
        }
        for (n, hash) in wanted.iter().enumerate() {
            if n > 0 {
                tokio::time::sleep(gap).await;
            }
            if !avatars.on() {
                break;
            }
            filled.asked += 1;
            match avatars.ask(hash).await {
                Ok(answer) => {
                    filled.pictures += usize::from(matches!(answer, Answer::Picture(_)));
                    avatars.keep(hash, &answer);
                }
                Err(Stop) => break,
            }
        }
        if filled.asked > 0 {
            tracing::info!(asked = filled.asked, pictures = filled.pictures, "pictures asked of Libravatar");
        }
        Ok(filled)
    }

    /// Whether the fill asks for `message`'s sender at `address`: what [`OpenAccount::kept_avatar`] would show, the
    /// domain known by what is kept alone.
    async fn avatar_wanted(&self, message: &Message, address: &str) -> bool {
        if message.flags.contains(MessageFlags::SENT) || !authenticated(message.flags, message.sender.is_proton, &message.label_ids) {
            return false;
        }
        let Some(org) = domain_of(address).as_deref().and_then(org_domain) else { return false };
        if proton_domain(&org) {
            return false;
        }
        let domain_known = !shared(&org) && self.domain_known_here(&org).await;
        // A domain that passes for one known is never known itself, so a lookalike is never asked for.
        self.avatar_allowed(address, &org, message.time.as_u64(), domain_known).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hash Libravatar and Gravatar take: SHA-256 of the trimmed, lowercased address (Gravatar's own example).
    #[test]
    fn the_hash_is_sha256_of_the_trimmed_lowercased_address() {
        let expected = "84059b07d4be67b806386c0aad8070a23f18836bbaae342275dc0a83414c32ee";
        assert_eq!(hash("MyEmailAddress@example.com "), expected);
        assert_eq!(hash(" myemailaddress@example.com"), expected);
        assert_eq!(hash("myemailaddress@example.com").len(), 64);
    }

    #[test]
    fn proton_domains_are_known() {
        assert!(proton_domain("proton.me"));
        assert!(proton_domain("pm.me"));
        assert!(!proton_domain("gmail.com"));
    }

    #[test]
    fn only_pictures_are_taken() {
        assert!(picture_like(b"\x89PNG\r\n\x1a\n"));
        assert!(picture_like(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(!picture_like(b"<html>"));
    }

    /// Off removes what was kept; an answer arriving after is not kept.
    #[test]
    fn turning_off_removes_what_was_kept() {
        let folder = std::env::temp_dir().join(format!("cera-avatars-{}", std::process::id()));
        let avatars = Avatars::new(&folder);
        avatars.set_on(true);
        avatars.keep("abc", &Answer::Picture(b"\x89PNG".to_vec()));
        assert_eq!(avatars.kept("abc"), Some(Some(b"\x89PNG".to_vec())));
        avatars.keep("none", &Answer::None);
        assert_eq!(avatars.kept("none"), Some(None));
        avatars.set_on(false);
        assert!(!folder.join("sender-avatars").exists());
        avatars.keep("abc", &Answer::Picture(b"\x89PNG".to_vec()));
        assert!(!folder.join("sender-avatars").exists(), "nothing kept while off");
        avatars.set_on(true);
        assert_eq!(avatars.kept("abc"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
