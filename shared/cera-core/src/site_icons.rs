//! Website icons (DESIGN.md, "Sender pictures", 5; the maintainer's decision, 2026-12-29): the icon a known sender's
//! domain declares on its own website, so small companies one knows have theirs too. Preferences, Privacy and
//! Security, "Website Icons", on by default.
//!
//! **Read from the person's computer, from the site's home page.** Proton's image proxy answers no web page, only
//! pictures (seen on the lab account: an empty answer for every page), and almost every site declares its icon only
//! in its page's head, at a place no fixed guess finds (a Shopify shop's `/cdn/shop/files/…`, `imagedelivery.net`).
//! So this computer reads the page's head (at most [`PAGE_MOST`], a short timeout, no scripts, no cookies, no referrer)
//! and the icons it declares (`<link rel="icon">`, `shortcut icon`, `apple-touch-icon`; the largest square first,
//! wherever they live), the same way.
//!
//! **Never a read receipt.** Only the organisation's domain is asked, and the few common site names under it in
//! [`SITE_HOSTS`] (`www.`, `shop.`, `store.`): never the sender's own host when it is anything else, since a sender can
//! give each recipient a host of its own (`x7f3.mailer.example`), and a request to it would tell the sender who read
//! its mail and when. The fixed list cannot. And never tied to reading: asked by its own paced fill
//! ([`OpenAccount::fill_website_icons`]) in the background, a few domains at a time, never when a message shows,
//! arrives or is opened; a window reads what is kept and nothing more.
//!
//! **The fallback, through Proton.** When the site refuses (a 403, bot protection) or declares nothing, DuckDuckGo's
//! icon service ([`ICON_SERVICE`]), which reads the page itself, is asked through Proton's image proxy alone: the
//! person's computer never contacts it, and it sees only Proton's proxy asking for a domain's icon.
//!
//! **Kept once per domain**, for every account and every sender of it: an icon for a month ([`LIFE`]), a search that
//! found none for a week ([`NONE_LIFE`]). Only for an authenticated sender of a domain the person knows (by what this
//! computer keeps: never a question to Proton), and for the person's own accounts' domains. Off: nothing is asked of
//! a website or of DuckDuckGo, and what was kept is removed. These requests go to websites, not Proton, so Proton's
//! request guard does not count them; the fallback's are Proton's and are counted (`tests/core/guard.rs`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_common::models::{MailSettings, Message};
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};
use crate::senders::{authenticated, domain_of, org_domain, shared};

/// How long an icon is kept.
pub const LIFE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How long a search that found none is kept before the domain is searched again: shorter, since a site gains an
/// icon, or refused once.
pub const NONE_LIFE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The site names asked under the organisation's domain, in order: its own, then these. A fixed list, so no sender
/// can make a host of its own to be asked (a read receipt).
pub const SITE_HOSTS: &[&str] = &["", "www.", "shop.", "store."];

/// The most of a home page read: its head is near the start.
pub const PAGE_MOST: usize = 256 * 1024;

/// The largest icon taken.
pub const ICON_MOST: usize = 512 * 1024;

/// The most icons one page's declarations are tried for.
const ICONS_TRIED: usize = 3;

/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The gap between two domains of one fill, and between two requests of one domain's search.
pub const GAP: Duration = Duration::from_secs(2);

/// At most this many domains searched a fill: the rest wait for the next.
pub const AT_MOST: usize = 8;

/// The newest messages a fill reads for their senders' domains.
const NEWEST: i64 = 400;

/// DuckDuckGo's icon service, the fallback, asked through Proton's image proxy alone.
pub const ICON_SERVICE: &str = "https://icons.duckduckgo.com/ip3/";

/// Which rules a kept "none" was found by, written in its file (`none 1`). A "none" kept by earlier rules (an empty
/// file, as 2.3.0 kept them) is not trusted and the domain is searched once more, by these. 1: a domain none of whose
/// hosts answered asks the fallback too, and keeps nothing when Proton cannot be reached, where 0 kept "none" for a
/// week whenever no host answered (offline, a slow site).
pub const SITE_RULES: u32 = 1;

/// What is kept for a domain's website icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Website Icons is off.
    Off,
    /// An icon, fresh.
    Icon,
    /// A search that found none, by these rules, kept until `until` (seconds since the epoch).
    None { until: u64 },
    /// A "none" kept by earlier [`SITE_RULES`]: searched again by the next fill.
    Earlier,
    /// Nothing, or nothing fresh: the next fill searches it, in its turn.
    Nothing,
}

/// The file's content for a "none" kept by these rules.
fn none_mark() -> Vec<u8> {
    format!("none {SITE_RULES}").into_bytes()
}

/// What one fill did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Domains searched.
    pub searched: usize,
    /// Of those, the ones an icon was found for.
    pub icons: usize,
}

/// A declared icon: where it is, and its side as declared (0 when not said).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub url: String,
    pub side: u32,
}

/// The icons a page's head declares, the largest square first (an `apple-touch-icon` with no size is taken as Apple's
/// 180; a size that is not square, and SVG, are left out), each address made whole against `page`, the page's own
/// address after its redirects. Only `http(s)` addresses, made `https`.
pub fn declared_icons(head: &str, page: &url::Url) -> Vec<Declared> {
    let mut found: Vec<(Declared, bool)> = Vec::new();
    let lower = head.to_ascii_lowercase();
    let end = lower.find("</head").or_else(|| lower.find("<body")).unwrap_or(lower.len());
    let mut at = 0;
    while let Some(start) = lower[at..end].find("<link").map(|offset| at + offset) {
        let close = lower[start..end].find('>').map_or(end, |offset| start + offset);
        let attributes = attributes(&head[start + 5..close]);
        at = close.max(start + 5);
        let get = |name: &str| attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
        let rel = get("rel").unwrap_or_default().to_ascii_lowercase();
        let rels: Vec<&str> = rel.split_ascii_whitespace().collect();
        let touch = rels.iter().any(|rel| rel.starts_with("apple-touch-icon"));
        if !touch && !rels.contains(&"icon") {
            continue;
        }
        let Some(href) = get("href").map(str::trim).filter(|href| !href.is_empty()) else { continue };
        let kind = get("type").unwrap_or_default().to_ascii_lowercase();
        let Ok(mut url) = page.join(href) else { continue };
        if kind.contains("svg") || url.path().to_ascii_lowercase().ends_with(".svg") {
            continue;
        }
        match url.scheme() {
            "https" => {}
            "http" => {
                if url.set_scheme("https").is_err() {
                    continue;
                }
            }
            _ => continue,
        }
        let sizes = get("sizes").unwrap_or_default().to_ascii_lowercase();
        let side = sizes
            .split_ascii_whitespace()
            .filter_map(|size| {
                let (width, height) = size.split_once('x')?;
                let (width, height) = (width.parse::<u32>().ok()?, height.parse::<u32>().ok()?);
                Some(if width == height { Some(width) } else { None })
            })
            .collect::<Vec<_>>();
        if !side.is_empty() && side.iter().all(Option::is_none) {
            continue;
        }
        let side = side.into_iter().flatten().max().unwrap_or(if touch { 180 } else { 0 });
        let url = url.to_string();
        if found.iter().any(|(known, _)| known.url == url) {
            continue;
        }
        found.push((Declared { url, side }, touch));
    }
    // The largest first; of the same size, a touch icon (made to be shown as a square tile).
    found.sort_by_key(|(declared, touch)| (std::cmp::Reverse(declared.side), !touch));
    found.into_iter().map(|(declared, _)| declared).collect()
}

/// A tag's attributes, as `(name, value)`, names lowercased: `a="b"`, `a='b'`, `a=b` and a bare `a`.
fn attributes(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = text.trim_start_matches('/').trim();
    while !rest.is_empty() {
        let name_end = rest.find(|c: char| c == '=' || c.is_whitespace() || c == '/').unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            if let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let inner = &after[1..];
                let close = inner.find(quote).unwrap_or(inner.len());
                value = inner[..close].to_owned();
                rest = inner.get(close + 1..).unwrap_or_default();
            } else {
                let close = after.find(char::is_whitespace).unwrap_or(after.len());
                value = after[..close].trim_end_matches('/').to_owned();
                rest = &after[close..];
            }
        } else if name.is_empty() {
            rest = rest.get(1..).unwrap_or_default();
        }
        if !name.is_empty() {
            found.push((name, decoded(&value)));
        }
        rest = rest.trim_start_matches('/').trim_start();
    }
    found
}

/// An attribute's value with the few entities an address holds decoded.
fn decoded(value: &str) -> String {
    value.replace("&amp;", "&").replace("&#38;", "&").replace("&quot;", "\"").replace("&#39;", "'")
}

/// Whether `bytes` look like a picture a window draws (PNG, JPEG, GIF, ICO, WebP, BMP).
fn picture_like(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF8")
        || bytes.starts_with(&[0, 0, 1, 0])
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        || bytes.starts_with(b"BM")
}

/// What one domain's search found.
enum Searched {
    /// An icon, and where from.
    Icon(Vec<u8>, String),
    /// None, kept.
    None,
    /// The fallback could not reach Proton: nothing kept.
    Unreached,
}

/// How one site host answered.
enum Site {
    /// An icon.
    Icon(Vec<u8>),
    /// Its page, with no icon that could be read.
    Nothing,
    /// It refused (401, 403, 429, 503: bot protection, a login wall, too busy).
    Refused,
    /// No answer at all: no such site, or not reachable.
    Silent,
}

/// The website icons, one for every account (a domain's icon is the same whichever account had mail from it): whether
/// the person has them on, and what is kept.
pub struct SiteIcons {
    on: AtomicBool,
    folder: PathBuf,
    client: Mutex<Option<reqwest::Client>>,
    /// A web of the tests' own, in place of the real one: `https://host/path` is asked at `{web}/{host}/path`.
    web: Mutex<Option<String>>,
    /// Held to keep an answer or to remove them all, so an answer arriving as the setting goes off is not kept.
    keeping: Mutex<()>,
    /// One fill at a time, whichever account's.
    filling: tokio::sync::Mutex<()>,
}

impl SiteIcons {
    /// On, keeping its answers in `cache`'s `website-icons`. The folder of the earlier search through Proton's proxy
    /// (`sender-icons`, whose "none" was kept a month) is let go.
    pub(crate) fn new(cache: &std::path::Path) -> Self {
        let _ = std::fs::remove_dir_all(cache.join("sender-icons"));
        Self {
            on: AtomicBool::new(true),
            folder: cache.join("website-icons"),
            client: Mutex::new(None),
            web: Mutex::new(None),
            keeping: Mutex::new(()),
            filling: tokio::sync::Mutex::new(()),
        }
    }

    /// Whether the person has them on.
    pub fn on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }

    /// Turns them on or off, as Preferences says. Off stops all asking (a fill under way asks nothing more) and removes
    /// every icon kept.
    pub fn set_on(&self, on: bool) {
        let _keeping = self.keeping.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.on.store(on, Ordering::SeqCst);
        if !on
            && self.folder.exists()
            && let Err(error) = std::fs::remove_dir_all(&self.folder)
        {
            tracing::warn!(%error, "the website icons could not be removed");
        }
    }

    /// Asks a web of the tests' own in place of the real one.
    #[doc(hidden)]
    pub fn set_web(&self, address: &str) {
        *self.web.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(address.trim_end_matches('/').to_owned());
    }

    fn path(&self, org: &str) -> PathBuf {
        self.folder.join(format!("{org}.img"))
    }

    /// What is kept for `org`, and the icon when it is one: never a request.
    pub fn kept_with_state(&self, org: &str) -> (Option<Vec<u8>>, Kept) {
        if !self.on() {
            return (None, Kept::Off);
        }
        let path = self.path(org);
        let Some(modified) = std::fs::metadata(&path).ok().and_then(|meta| meta.modified().ok()) else { return (None, Kept::Nothing) };
        let Ok(bytes) = std::fs::read(&path) else { return (None, Kept::Nothing) };
        let age = modified.elapsed().unwrap_or_default();
        if bytes == none_mark() {
            let until = modified.duration_since(std::time::UNIX_EPOCH).unwrap_or_default() + NONE_LIFE;
            return if age < NONE_LIFE { (None, Kept::None { until: until.as_secs() }) } else { (None, Kept::Nothing) };
        }
        if bytes.is_empty() || bytes.starts_with(b"none ") {
            return (None, Kept::Earlier);
        }
        if age < LIFE { (Some(bytes), Kept::Icon) } else { (None, Kept::Nothing) }
    }

    /// Whether something fresh is kept for `org` by these rules (an icon, or a search that found none), so the fill
    /// does not search it.
    fn kept(&self, org: &str) -> bool {
        matches!(self.kept_with_state(org).1, Kept::Icon | Kept::None { .. })
    }

    /// The icon kept for `org`, if one is: never a request.
    pub fn kept_icon(&self, org: &str) -> Option<Vec<u8>> {
        self.kept_with_state(org).0
    }

    /// Keeps `icon` (or a search that found none, marked with its rules) for `org`, unless the setting went off
    /// meanwhile.
    fn keep(&self, org: &str, icon: Option<&[u8]>) {
        let _keeping = self.keeping.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.on() {
            return;
        }
        let _ = std::fs::create_dir_all(&self.folder);
        let bytes = icon.map_or_else(none_mark, <[u8]>::to_vec);
        if let Err(error) = std::fs::write(self.path(org), bytes) {
            tracing::warn!(%error, "a website icon could not be kept");
        }
    }

    /// Keeps a "none" for `org` as 2.3.0 did (an empty file, by no rules). For the tests, to show it is searched once
    /// more.
    #[doc(hidden)]
    pub fn none_kept_under_earlier_rules(&self, org: &str) {
        let _ = std::fs::create_dir_all(&self.folder);
        let _ = std::fs::write(self.path(org), b"");
    }

    /// The client: no cookies, no referrer, Cera's own name, a short timeout, a few redirects.
    fn client(&self) -> Option<reqwest::Client> {
        let mut client = self.client.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(made) = &*client {
            return Some(made.clone());
        }
        let made = reqwest::Client::builder()
            .user_agent("Cera")
            .referer(false)
            .redirect(reqwest::redirect::Policy::limited(5))
            .timeout(TIMEOUT)
            .build()
            .inspect_err(|error| tracing::warn!(%error, "no client for website icons"))
            .ok()?;
        client.replace(made.clone());
        Some(made)
    }

    /// Where `url` is asked: itself, or in the tests' web.
    fn asked_at(&self, url: &url::Url) -> String {
        match &*self.web.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
            Some(web) => format!("{web}/{}{}", url.host_str().unwrap_or_default(), &url[url::Position::BeforePath..]),
            None => url.to_string(),
        }
    }

    /// The address a response came from, as the page names it: itself, or out of the tests' web.
    fn answered_from(&self, asked: &url::Url, answered: &url::Url) -> url::Url {
        let web = self.web.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let Some(web) = web else { return answered.clone() };
        let text = answered.as_str();
        let Some(rest) = text.strip_prefix(&format!("{web}/")) else { return asked.clone() };
        url::Url::parse(&format!("https://{rest}")).unwrap_or_else(|_| asked.clone())
    }

    /// Reads the home page of `host` and the icons it declares, then its `favicon.ico`, as a browser does with none
    /// declared; `gap` between two requests.
    async fn ask_site(&self, host: &str, gap: Duration) -> Site {
        let Some(client) = self.client() else { return Site::Silent };
        let Ok(page) = url::Url::parse(&format!("https://{host}/")) else { return Site::Silent };
        let response = match client.get(self.asked_at(&page)).header(reqwest::header::ACCEPT, "text/html").send().await {
            Ok(response) => response,
            Err(_) => return Site::Silent,
        };
        let status = response.status().as_u16();
        if matches!(status, 401 | 403 | 429 | 503) {
            return Site::Refused;
        }
        if !response.status().is_success() {
            return Site::Nothing;
        }
        let page = self.answered_from(&page, response.url());
        let head = read_head(response).await;
        let mut declared: Vec<String> = declared_icons(&head, &page).into_iter().map(|icon| icon.url).take(ICONS_TRIED).collect();
        if let Ok(favicon) = page.join("/favicon.ico") {
            let favicon = favicon.to_string();
            if !declared.contains(&favicon) {
                declared.push(favicon);
            }
        }
        for icon in declared {
            if !self.on() {
                return Site::Nothing;
            }
            tokio::time::sleep(gap).await;
            if let Some(bytes) = self.icon(&client, &icon).await {
                return Site::Icon(bytes);
            }
        }
        Site::Nothing
    }

    /// One icon, if it is a picture a window draws and not too large.
    async fn icon(&self, client: &reqwest::Client, address: &str) -> Option<Vec<u8>> {
        let url = url::Url::parse(address).ok()?;
        let response = client.get(self.asked_at(&url)).send().await.ok()?;
        if !response.status().is_success() || response.content_length().is_some_and(|length| length > ICON_MOST as u64) {
            return None;
        }
        let typed = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_none_or(|kind| kind.starts_with("image/") || kind.starts_with("application/octet-stream"));
        let bytes = response.bytes().await.ok()?;
        (typed && !bytes.is_empty() && bytes.len() <= ICON_MOST && picture_like(&bytes)).then(|| bytes.to_vec())
    }
}

/// The start of a page, up to its head's end or [`PAGE_MOST`], as text.
async fn read_head(mut response: reqwest::Response) -> String {
    let mut bytes = Vec::new();
    while bytes.len() < PAGE_MOST {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                bytes.extend_from_slice(&chunk);
                let seen = &bytes[bytes.len().saturating_sub(chunk.len() + 8)..];
                if seen.windows(6).any(|window| window.eq_ignore_ascii_case(b"</head")) {
                    break;
                }
            }
            _ => break,
        }
    }
    bytes.truncate(PAGE_MOST);
    String::from_utf8_lossy(&bytes).into_owned()
}

impl OpenAccount {
    pub(crate) fn site_icons(&self) -> &Arc<SiteIcons> {
        &self.site_icons
    }

    /// Searches `org`'s website icon: its home page and those of [`SITE_HOSTS`] until one answers, each page's declared
    /// icons and its `favicon.ico`; then, when a site refused, declared nothing or none answered at all, DuckDuckGo's
    /// service through Proton's image proxy. Keeps what it found, or that it found none; nothing when Proton could not
    /// be reached for the fallback (offline, or busy after the SDK's own retries), so the next fill tries again.
    async fn search_icon(&self, org: &str, gap: Duration) -> Searched {
        let icons = Arc::clone(self.site_icons());
        let mut answered = false;
        for prefix in SITE_HOSTS {
            if !icons.on() {
                return Searched::None;
            }
            if answered {
                break;
            }
            let host = format!("{prefix}{org}");
            match icons.ask_site(&host, gap).await {
                Site::Icon(bytes) => {
                    icons.keep(org, Some(&bytes));
                    tracing::debug!(org, "a website icon found on its site");
                    return Searched::Icon(bytes, host);
                }
                Site::Refused | Site::Silent => {}
                Site::Nothing => answered = true,
            }
            tokio::time::sleep(gap).await;
        }
        if !icons.on() {
            return Searched::None;
        }
        // Whether a host refused, answered with no icon or none answered at all (no such site, or not reachable from
        // here): DuckDuckGo, through Proton. Offline, Proton is not reached either, and nothing is kept.
        let service = format!("{ICON_SERVICE}{org}.ico");
        match self.through_proxy(&service).await {
            Ok(Some(bytes)) => {
                icons.keep(org, Some(&bytes));
                tracing::debug!(org, "a website icon found by the fallback");
                return Searched::Icon(bytes, "DuckDuckGo, through Proton".to_owned());
            }
            Ok(None) => {}
            Err(()) => {
                tracing::debug!(org, "a website icon's fallback not reached: nothing kept");
                return Searched::Unreached;
            }
        }
        icons.keep(org, None);
        tracing::debug!(org, "no website icon found: none kept");
        Searched::None
    }

    /// [`OpenAccount::search_icon`], saying where the icon came from: the site's host, or the fallback. For
    /// `cera-dev`, to see the search on real sites; a window never calls it.
    #[doc(hidden)]
    pub async fn search_website_icon(&self, org: &str, gap: Duration) -> Option<(Vec<u8>, String)> {
        match self.search_icon(org, gap).await {
            Searched::Icon(bytes, from) => Some((bytes, from)),
            Searched::None | Searched::Unreached => None,
        }
    }

    /// Searches, `gap` apart, the website icon of each domain not kept yet among the account's own (not a shared mail
    /// provider's), those of the senders of the store's newest messages that the rules give one (authenticated, not
    /// at a shared provider, a domain the person knows by what this computer keeps), then every other domain a row
    /// found known before, however old its mail. [`AT_MOST`] domains a fill. Asks nothing with the setting off or
    /// Proton's Show Sender Images off; stops as soon as the setting goes off, and at the first domain whose fallback
    /// could not reach Proton.
    pub async fn fill_website_icons(&self, gap: Duration) -> Result<Filled, MailError> {
        let icons = Arc::clone(self.site_icons());
        let mut filled = Filled::default();
        if !icons.on() {
            return Ok(filled);
        }
        let _one = icons.filling.lock().await;
        let tether = self.context().user_stash().connection();
        if MailSettings::get_or_default(&tether).await.hide_sender_images {
            return Ok(filled);
        }
        let mut wanted: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        let own = self.sending_addresses().await.unwrap_or_default();
        for address in own {
            if let Some(org) = domain_of(&address.email).as_deref().and_then(org_domain)
                && !shared(&org)
                && seen.insert(org.clone())
            {
                wanted.push(org);
            }
        }
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(NEWEST)];
        let newest = Message::find("WHERE messages.deleted = 0 ORDER BY messages.time DESC LIMIT ?", params, &tether).await.map_err(sdk)?;
        for message in &newest {
            let sender = &message.sender;
            if message.flags.contains(mail_common::datatypes::MessageFlags::SENT)
                || !authenticated(message.flags, sender.is_proton, &message.label_ids)
            {
                continue;
            }
            let Some(org) = domain_of(sender.address.as_clear_text_str()).as_deref().and_then(org_domain) else { continue };
            if shared(&org) || !seen.insert(org.clone()) {
                continue;
            }
            if self.domain_known_here(&org).await {
                wanted.push(org);
            }
        }
        // A domain found known as its row was drawn, whose mail is older than the newest (a monthly bill's sender).
        for org in self.domains_found_known() {
            if !shared(&org) && seen.insert(org.clone()) {
                wanted.push(org);
            }
        }
        let due: Vec<String> = wanted.into_iter().filter(|org| !icons.kept(org)).collect();
        tracing::debug!(due = due.len(), "website icons due");
        for org in due.into_iter().take(AT_MOST) {
            if !icons.on() {
                break;
            }
            if filled.searched > 0 {
                tokio::time::sleep(gap).await;
            }
            filled.searched += 1;
            match self.search_icon(&org, gap).await {
                Searched::Icon(..) => filled.icons += 1,
                Searched::None => {}
                // Proton not reached (offline, or failing after the SDK's own retries): the rest wait for the next
                // fill, rather than each asking a Proton that does not answer.
                Searched::Unreached => break,
            }
        }
        Ok(filled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str) -> url::Url {
        url::Url::parse(address).expect("an address")
    }

    /// The icons the named shops declare, as their pages had them (2026-12-29): wherever they live, the largest square
    /// first, never SVG.
    #[test]
    fn a_pages_declared_icons_are_read_the_largest_square_first() {
        let shopify = r#"<html><head><meta charset="utf-8">
            <link rel="shortcut icon" href="//deltahub.io/cdn/shop/files/logo_z_kvadratom_1.jpg?v=1699479111&amp;width=96">
            <link rel="apple-touch-icon" href="//deltahub.io/cdn/shop/files/logo_z_kvadratom_1.jpg?v=1699479111&amp;width=180">
            </head><body><link rel="icon" href="/not-in-the-head.png"></body>"#;
        let found = declared_icons(shopify, &page("https://deltahub.io/"));
        assert_eq!(
            found,
            [
                Declared { url: "https://deltahub.io/cdn/shop/files/logo_z_kvadratom_1.jpg?v=1699479111&width=180".into(), side: 180 },
                Declared { url: "https://deltahub.io/cdn/shop/files/logo_z_kvadratom_1.jpg?v=1699479111&width=96".into(), side: 0 },
            ]
        );
        let ewii = r#"<link rel="shortcut icon" type="image/png" href="/Static/Favicon/favicon.ico?v-5" />
            <link rel="apple-touch-icon" sizes="57x57" href="/Static/Favicon/Favicon_EWII_57x57_px.png">
            <link rel="apple-touch-icon" sizes="114x114" href="/Static/Favicon/Favicon_EWII_114x114_px.png">"#;
        let found = declared_icons(ewii, &page("https://www.ewii.dk/"));
        assert_eq!(found[0].url, "https://www.ewii.dk/Static/Favicon/Favicon_EWII_114x114_px.png");
        assert_eq!(found.len(), 3);
        let elsewhere = r#"<link rel=icon href=https://imagedelivery.net/9ZTm/7475/thumb80>"#;
        assert_eq!(declared_icons(elsewhere, &page("https://proteingiganten.dk/"))[0].url, "https://imagedelivery.net/9ZTm/7475/thumb80");
        let ikea = r#"<link rel="shortcut icon" sizes="any" href="https://www.ikea.com/global/assets/dwf/nav/favicon.ico">
            <link rel="icon" type="image/svg+xml" href="https://www.ikea.com/global/assets/logos/brand/ikea.svg">
            <link rel='mask-icon' href='/mask.svg'><link rel="icon" sizes="16x32" href="/wide.png">
            <link rel="icon" href="http://plain.example/icon.png"><link rel="icon" href="javascript:alert(1)">"#;
        let found: Vec<String> = declared_icons(ikea, &page("https://www.ikea.com/dk/da/")).into_iter().map(|icon| icon.url).collect();
        assert_eq!(found, ["https://www.ikea.com/global/assets/dwf/nav/favicon.ico", "https://plain.example/icon.png"]);
        assert!(declared_icons("<title>No icons</title>", &page("https://example.com/")).is_empty());
    }

    #[test]
    fn the_hosts_asked_are_a_fixed_list_under_the_organisation() {
        assert_eq!(SITE_HOSTS[0], "", "the organisation's own domain first");
        assert!(SITE_HOSTS.iter().all(|prefix| prefix.is_empty() || prefix.ends_with('.')));
        assert!(SITE_HOSTS.len() <= 4, "a short list");
    }
}
