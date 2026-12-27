//! Sender pictures (DESIGN.md, "Sender pictures"): the picture a row or a message shows for who sent it, the first
//! the rules allow of the contact's photo, Proton's logo (verified), Cera's registry, the domain's website icon and
//! the initials. A picture never vouches for an identity nobody checked: any picture needs the message to have passed
//! its domain's check, and a website or registry icon needs a domain the person knows.
//!
//! Everything kept here is a cache that can be built again (ARCHITECTURE.md, "What Cera may keep itself"): website
//! icons, and the absence of one, for a month; whether the person knows a domain, asked again at most daily while the
//! answer is no.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mail_api::services::proton::ProtonMail as _;
use mail_api::services::proton::requests::GetMessagesOptions;
use mail_common::datatypes::{LocalConversationId, LocalMessageId, MessageFlags, SystemLabelId as _};
use mail_common::models::{MailSettings, Message};
use mail_core_api::services::proton::{LabelId, ProtonCore as _};
use mail_core_common::datatypes::{LightOrDarkMode, SenderImageSize};
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use serde::{Deserialize, Serialize};
use sha1::Digest as _;
use tokio::sync::Semaphore;

use crate::contacts::ContactPicture;
use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, sdk};

/// How long a website icon, or its absence, is kept.
const ICON_LIFE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How long "the person does not know this domain" holds before Proton is asked again.
const UNKNOWN_LIFE: Duration = Duration::from_secs(24 * 60 * 60);
/// How long the contacts' addresses are taken as they were.
const CONTACTS_LIFE: Duration = Duration::from_secs(5 * 60);
/// The largest website icon taken.
const LARGEST_ICON: usize = 512 * 1024;
/// At most this many questions to Proton at once for pictures, however many rows show at once.
const AT_ONCE: usize = 2;

/// Mail providers whose senders are millions of people: their domain says nothing of who wrote (rule 5).
pub const SHARED_PROVIDERS: &[&str] = &[
    "aol.com",
    "fastmail.com",
    "fastmail.fm",
    "gmail.com",
    "gmx.com",
    "gmx.de",
    "gmx.net",
    "googlemail.com",
    "hey.com",
    "hotmail.com",
    "icloud.com",
    "live.com",
    "mac.com",
    "mail.com",
    "mail.ru",
    "mailbox.org",
    "me.com",
    "msn.com",
    "outlook.com",
    "pm.me",
    "posteo.de",
    "posteo.net",
    "proton.me",
    "protonmail.ch",
    "protonmail.com",
    "qq.com",
    "tuta.com",
    "tuta.io",
    "tutanota.com",
    "tutanota.de",
    "web.de",
    "yahoo.com",
    "yandex.com",
    "yandex.ru",
    "ymail.com",
    "zoho.com",
    "zohomail.com",
];

/// Where a sender's picture came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The photo of a contact with the sender's exact address.
    Contact,
    /// Proton's logo for the sender: the one picture Proton vouches for, shown with a verified mark.
    Certified,
    /// Cera's own registry of icons, keyed by domain.
    Registry,
    /// The sender's domain's website icon.
    Site,
    /// No picture: the window draws the initials.
    Initials,
}

/// The picture for a sender, and what the window says beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenderPicture {
    /// The picture's bytes (PNG, JPEG, ICO and the like); none for [`Source::Initials`].
    pub image: Option<Vec<u8>>,
    pub source: Source,
    /// The domain the sender's looks like but is not, for "This looks like paypal.com, but is not." (rule 3).
    pub lookalike: Option<String>,
}

impl SenderPicture {
    /// The initials, with no notice.
    pub const INITIALS: Self = Self { image: None, source: Source::Initials, lookalike: None };

    /// Whether the window marks the picture verified: only Proton's logo (rule 4).
    pub fn verified(&self) -> bool {
        self.source == Source::Certified
    }
}

// The rules, pure.

/// The domain of `address`, in ASCII (an internationalised one in its `xn--` form), lowercase.
pub fn domain_of(address: &str) -> Option<String> {
    let (_, domain) = address.trim().trim_end_matches('>').rsplit_once('@')?;
    let domain = domain.trim().trim_end_matches('.');
    if domain.is_empty() {
        return None;
    }
    let ascii = idna::domain_to_ascii(domain).ok()?;
    (!ascii.is_empty()).then_some(ascii)
}

/// The organisation's domain of `domain`, by the public list of domain suffixes (rule 7): `mail.shop.dk` is
/// `shop.dk`, `amazon.co.uk` is itself. None for a bare suffix or a domain on no known suffix.
pub fn org_domain(domain: &str) -> Option<String> {
    let domain = psl::domain(domain.as_bytes())?;
    if !domain.suffix().is_known() {
        return None;
    }
    std::str::from_utf8(domain.as_bytes()).ok().map(str::to_ascii_lowercase)
}

/// Whether `org` is a shared mail provider's (rule 5).
pub fn shared(org: &str) -> bool {
    SHARED_PROVIDERS.contains(&org)
}

/// Whether a message's sender passed its domain's check: DMARC passed, or the mail is Proton's own or between
/// Proton addresses (Proton signs those itself); and nothing says spam or phishing (rule 1).
pub fn authenticated(flags: MessageFlags, is_proton: bool, labels: &[LabelId]) -> bool {
    let flagged = MessageFlags::PHISHING_AUTO
        | MessageFlags::PHISHING_MANUAL
        | MessageFlags::SPAM_AUTO
        | MessageFlags::SPAM_MANUAL
        | MessageFlags::FLAG_SUSPICIOUS
        | MessageFlags::DMARC_FAIL
        | MessageFlags::SPF_FAIL
        | MessageFlags::DKIM_FAIL;
    if flags.intersects(flagged) || labels.contains(&LabelId::spam()) {
        return false;
    }
    flags.contains(MessageFlags::DMARC_PASS)
        || flags.contains(MessageFlags::INTERNAL)
        || (is_proton && flags.contains(MessageFlags::PROTON))
}

/// The label an organisation's domain is named by: `paypal` of `paypal.co.uk`.
fn name_of(org: &str) -> &str {
    let suffix = psl::suffix_str(org).unwrap_or_default();
    org.strip_suffix(suffix).map_or(org, |rest| rest.trim_end_matches('.'))
}

/// A label as it reads: confusable letters (Cyrillic and Greek ones, digits standing for letters, `rn` for `m`) made
/// the letters they pass for, so `paypa1` and `pаypal` read as `paypal`.
fn skeleton(label: &str) -> String {
    let unicode = idna::domain_to_unicode(label).0.to_lowercase();
    let mut out = String::with_capacity(unicode.len());
    for c in unicode.chars() {
        out.push(match c {
            '0' | 'о' | 'ο' | 'ө' => 'o',
            '1' | 'і' | 'ӏ' | 'ι' | 'ı' | 'ĺ' | 'ł' | 'i' | '|' => 'l',
            '3' | 'е' | 'ё' | 'є' | 'ε' => 'e',
            '5' | 'ѕ' => 's',
            'а' | 'α' | 'à' | 'á' | 'â' | 'ä' | 'å' => 'a',
            'с' | 'ϲ' | 'ç' => 'c',
            'р' | 'ρ' => 'p',
            'у' | 'γ' => 'y',
            'х' | 'χ' => 'x',
            'ј' => 'j',
            'ԁ' => 'd',
            'ɡ' => 'g',
            'һ' => 'h',
            'ν' => 'v',
            'к' | 'κ' => 'k',
            'м' => 'm',
            'т' | 'τ' => 't',
            'в' => 'b',
            'н' => 'h',
            'ω' | 'ш' => 'w',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            other => other,
        });
    }
    out.replace("rn", "m").replace("vv", "w")
}

/// How many single edits (a letter added, dropped, changed, or two side by side swapped) turn `a` into `b`.
fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1).min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

/// The domain among `known` (organisations' domains the person knows, or with a verified logo) that `domain`, one
/// they do not know, passes itself off as (rule 3): its name reads the same with letters swapped for lookalikes
/// (`paypa1.com`), is one edit from a name of five letters or more (`paypall.com`), carries the name with words added
/// (`paypal-support.com`), or puts the name in front of another domain (`paypal.com.example.net`). The same name under
/// another suffix (`paypal.de`) is not a lookalike: it gets no picture, being unknown, but no warning either.
pub fn lookalike<'k>(domain: &str, known: impl IntoIterator<Item = &'k str>) -> Option<String> {
    // A domain's case means nothing; the org is read lowercased, so the labels in front of it are too.
    let domain = &domain.to_ascii_lowercase();
    let org = org_domain(domain)?;
    let name = name_of(&org);
    let read = skeleton(name);
    let parts: Vec<String> = name.split('-').filter(|part| !part.is_empty()).map(skeleton).collect();
    let in_front: Vec<String> =
        domain.strip_suffix(&org).unwrap_or_default().split('.').filter(|label| !label.is_empty()).map(skeleton).collect();
    for other in known {
        if other == org {
            return None;
        }
        let other_name = name_of(other);
        if other_name == name || other_name.chars().count() < 4 {
            continue;
        }
        let other_read = skeleton(other_name);
        let looks = read == other_read
            || (other_name.chars().count() >= 5 && edits(&read, &other_read) == 1)
            || (parts.len() > 1 && parts.contains(&other_read))
            || in_front.contains(&other_read);
        if looks {
            return Some(other.to_owned());
        }
    }
    None
}

/// Cera's registry of icons for known domains: prepared, empty until it is built (DESIGN.md, "Sender pictures", 3).
fn registry(_org: &str, _dark: bool) -> Option<Vec<u8>> {
    None
}

/// Whether `bytes` look like a picture a window can draw (PNG, JPEG, GIF, ICO, WebP, BMP).
fn picture_like(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF8")
        || bytes.starts_with(&[0, 0, 1, 0])
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        || bytes.starts_with(b"BM")
}

// What is kept.

/// What the person's history says of the domains they had mail from, kept for the account.
#[derive(Default, Serialize, Deserialize)]
struct Known {
    /// Each domain asked about: whether the person knows it, and when Proton was last asked (seconds since the
    /// epoch).
    domains: HashMap<String, Asked>,
    /// The domains Proton had a logo for: what a lookalike is held against, beside the known ones.
    verified: HashSet<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Asked {
    known: bool,
    at: u64,
}

/// A sender's address, and whether the logo is for a dark look.
type LogoKey = (String, bool);

/// The contacts' addresses, as last read.
struct Contacts {
    read: Instant,
    /// Each address (lowercase) and its contact's ID.
    addresses: HashMap<String, u64>,
    /// The organisations' domains of the addresses, shared providers left out.
    orgs: HashSet<String>,
}

/// An account's sender pictures in memory, beside the caches on disk.
pub(crate) struct Senders {
    known: Mutex<Option<Known>>,
    contacts: Mutex<Option<Contacts>>,
    /// Each contact's photo, once read: a contact's card is fetched from Proton only the first time.
    photos: Mutex<HashMap<u64, Option<Vec<u8>>>>,
    /// Proton's logo for each sender address, light or dark, once answered.
    logos: Mutex<HashMap<LogoKey, Option<Vec<u8>>>>,
    /// One look-up per domain at a time, so many rows from one sender ask once.
    domains: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    asking: Semaphore,
}

impl Default for Senders {
    fn default() -> Self {
        Self {
            known: Mutex::default(),
            contacts: Mutex::default(),
            photos: Mutex::default(),
            logos: Mutex::default(),
            domains: Mutex::default(),
            asking: Semaphore::new(AT_ONCE),
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// A kept file's bytes if it is younger than `life`; `Some(empty)` for a kept absence.
fn kept(path: &Path, life: Duration) -> Option<Vec<u8>> {
    let age = std::fs::metadata(path).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    (age < life).then(|| std::fs::read(path).ok()).flatten()
}

fn keep(path: &Path, bytes: &[u8]) {
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, bytes);
}

impl OpenAccount {
    /// The folder of the account's sender caches: named by a hash of the account's ID, which is Proton's and may
    /// hold characters a file name may not.
    fn senders_folder(&self) -> PathBuf {
        let hash = hex::encode(sha1::Sha1::digest(self.user_id.as_bytes()));
        self.paths().cache.join("senders").join(hash)
    }

    /// Website icons are the domain's, whichever account asks: kept once for all.
    fn icon_path(&self, org: &str) -> PathBuf {
        self.paths().cache.join("sender-icons").join(format!("{org}.img"))
    }

    /// The picture for a list row's sender: a message's, or a conversation's first sender's (its newest message from
    /// that address). None while the message is not in the store yet: a window asks again later.
    pub async fn sender_picture(&self, row: &MessageRow, dark: bool) -> Result<Option<SenderPicture>, MailError> {
        let Some(message) = self.message_of(row).await? else { return Ok(None) };
        self.picture_for(&message, dark).await.map(Some)
    }

    /// Whether message `id`'s sender passes itself off as another: a domain the person does not know that nearly
    /// matches one they do, or one with a verified logo (rule 3). A sender with no DMARC record at all is not
    /// suspect by that alone (many small domains have none); a failed check is Proton's notice.
    pub(crate) async fn sender_suspect(&self, id: u64) -> bool {
        let row = MessageRow {
            id,
            conversation: false,
            from: String::new(),
            from_name: String::new(),
            to: String::new(),
            subject: String::new(),
            time: 0,
            unread: false,
            messages: 1,
            starred: false,
            attachments: false,
            size: 0,
            draft: false,
            recipients: Vec::new(),
        };
        let Ok(Some(message)) = self.message_of(&row).await else { return false };
        let address = message.sender.address.as_clear_text_str().to_lowercase();
        let Some(domain) = domain_of(&address) else { return false };
        let Some(org) = org_domain(&domain) else { return false };
        if shared(&org) || self.knows(&org, message.time.as_u64()).await {
            return false;
        }
        let targets = self.lookalike_targets().await;
        lookalike(&domain, targets.iter().map(String::as_str)).is_some()
    }

    async fn message_of(&self, row: &MessageRow) -> Result<Option<Message>, MailError> {
        let tether = self.context().user_stash().connection();
        if !row.conversation {
            let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalMessageId::from(row.id))];
            let found = Message::find("WHERE messages.local_id = ?", params, &tether).await.map_err(sdk)?;
            return Ok(found.into_iter().next());
        }
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalConversationId::from(row.id))];
        let found = Message::find(
            "WHERE messages.local_conversation_id = ? AND messages.deleted = 0",
            params,
            &tether,
        )
        .await
        .map_err(sdk)?;
        let from = row.from.to_lowercase();
        Ok(found
            .into_iter()
            .filter(|message| message.sender.address.as_clear_text_str().to_lowercase() == from)
            .max_by_key(|message| message.time.as_u64()))
    }

    async fn picture_for(&self, message: &Message, dark: bool) -> Result<SenderPicture, MailError> {
        let sender = &message.sender;
        let address = sender.address.as_clear_text_str().to_lowercase();
        if !authenticated(message.flags, sender.is_proton, &message.label_ids) {
            return Ok(SenderPicture::INITIALS);
        }
        let Some(domain) = domain_of(&address) else { return Ok(SenderPicture::INITIALS) };
        let Some(org) = org_domain(&domain) else { return Ok(SenderPicture::INITIALS) };

        // 1. The contact's photo, for the exact address.
        let contact = self.contacts_now().await.addresses.get(&address).copied();
        if let Some(id) = contact
            && let Some(photo) = self.photo(id).await
        {
            return Ok(SenderPicture { image: Some(photo), source: Source::Contact, lookalike: None });
        }

        // The person's "Show Sender Images" off leaves contacts' photos alone. Read before Proton's logo: the logo's
        // answer is kept for the process, so a logo fetched before the setting was turned off would show still.
        let tether = self.context().user_stash().connection();
        if MailSettings::get_or_default(&tether).await.hide_sender_images {
            return Ok(SenderPicture::INITIALS);
        }

        // 2. Proton's logo.
        if let Some(logo) = self.proton_logo(message, dark).await {
            self.change_known(|known| known.verified.insert(org.clone())).await;
            return Ok(SenderPicture { image: Some(logo), source: Source::Certified, lookalike: None });
        }
        if shared(&org) {
            return Ok(SenderPicture::INITIALS);
        }

        // 3 and 4. A known domain's registry or website icon; an unknown one's warning, if it passes for another.
        let lock = {
            let mut domains = self.senders().domains.lock().expect("the domain locks");
            Arc::clone(domains.entry(org.clone()).or_default())
        };
        let _one = lock.lock().await;
        if !self.knows(&org, message.time.as_u64()).await {
            let against = self.lookalike_targets().await;
            let lookalike = lookalike(&domain, against.iter().map(String::as_str));
            return Ok(SenderPicture { lookalike, ..SenderPicture::INITIALS });
        }
        if let Some(icon) = registry(&org, dark) {
            return Ok(SenderPicture { image: Some(icon), source: Source::Registry, lookalike: None });
        }
        Ok(match self.site_icon(&org).await {
            Some(icon) => SenderPicture { image: Some(icon), source: Source::Site, lookalike: None },
            None => SenderPicture::INITIALS,
        })
    }

    /// The contacts' addresses, read again when older than a few minutes.
    async fn contacts_now(&self) -> ContactsView {
        if let Some(contacts) = &*self.senders().contacts.lock().expect("the contacts")
            && contacts.read.elapsed() < CONTACTS_LIFE
        {
            return ContactsView { addresses: contacts.addresses.clone(), orgs: contacts.orgs.clone() };
        }
        let rows = self.contacts().await.unwrap_or_default();
        let mut addresses = HashMap::new();
        let mut orgs = HashSet::new();
        for row in rows {
            for email in row.emails {
                let email = email.trim().to_lowercase();
                if let Some(org) = domain_of(&email).as_deref().and_then(org_domain) {
                    orgs.insert(org);
                }
                addresses.insert(email, row.id);
            }
        }
        let view = ContactsView { addresses: addresses.clone(), orgs: orgs.clone() };
        self.senders().contacts.lock().expect("the contacts").replace(Contacts { read: Instant::now(), addresses, orgs });
        view
    }

    /// Contact `id`'s photo; one on the web loads through Proton's image proxy or not at all.
    async fn photo(&self, id: u64) -> Option<Vec<u8>> {
        if let Some(photo) = self.senders().photos.lock().expect("the photos").get(&id) {
            return photo.clone();
        }
        let card = self.contact(id).await.ok()?;
        let photo = match card.picture {
            Some(ContactPicture::Data { data, .. }) => Some(data),
            Some(ContactPicture::Remote(address)) => self.through_proxy(&address).await.ok().flatten(),
            None => None,
        };
        self.senders().photos.lock().expect("the photos").insert(id, photo.clone());
        photo
    }

    /// Proton's logo for the message's sender, as the SDK keeps it; none when Proton has none, the person hides
    /// sender pictures, or Proton cannot be reached. Proton's answer is remembered for the session, so a sender with
    /// no logo is asked about once (the SDK keeps only logos and empty answers, not a refusal).
    async fn proton_logo(&self, message: &Message, dark: bool) -> Option<Vec<u8>> {
        let sender = &message.sender;
        let key = (sender.address.as_clear_text_str().to_lowercase(), dark);
        if let Some(answer) = self.senders().logos.lock().expect("the logos").get(&key) {
            return answer.clone();
        }
        let _turn = self.senders().asking.acquire().await.ok()?;
        let answer = self
            .context()
            .image_for_sender(
                sender.address.clone(),
                sender.bimi_selector.clone(),
                sender.display_sender_image,
                Some(SenderImageSize::S64),
                Some(if dark { LightOrDarkMode::Dark } else { LightOrDarkMode::Light }),
                None,
            )
            .await;
        let logo = match answer {
            Ok(Some(path)) => tokio::fs::read(path).await.ok().filter(|bytes| !bytes.is_empty()),
            Ok(None) => None,
            Err(mail_common::MailContextError::Api(mail_api_shared::ApiServiceError::NotFound(..))) => None,
            // Offline or Proton busy: not remembered, so a later look asks again.
            Err(_) => return None,
        };
        self.senders().logos.lock().expect("the logos").insert(key, logo.clone());
        logo
    }

    /// Reads what is known of domains, loading it from the disk the first time.
    fn read_known<T>(&self, read: impl FnOnce(&Known) -> T) -> T {
        let mut known = self.senders().known.lock().expect("the known domains");
        read(known.get_or_insert_with(|| self.load_known()))
    }

    /// Changes what is known of domains with `change`, keeping it on the disk when `change` says it changed.
    async fn change_known(&self, change: impl FnOnce(&mut Known) -> bool) {
        let bytes = {
            let mut known = self.senders().known.lock().expect("the known domains");
            let known = known.get_or_insert_with(|| self.load_known());
            if !change(known) {
                return;
            }
            serde_json::to_vec(known).unwrap_or_default()
        };
        let path = self.senders_folder().join("known.json");
        let _ = tokio::task::spawn_blocking(move || keep(&path, &bytes)).await;
    }

    fn load_known(&self) -> Known {
        let path = self.senders_folder().join("known.json");
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    /// The domains a lookalike is held against: the contacts', the known ones and those with a verified logo.
    pub(crate) async fn lookalike_targets(&self) -> Vec<String> {
        let contacts = self.contacts_now().await;
        let known: Vec<String> = self.read_known(|known| {
            known
                .domains
                .iter()
                .filter(|(_, asked)| asked.known)
                .map(|(domain, _)| domain.clone())
                .chain(known.verified.iter().cloned())
                .collect()
        });
        let mut targets: Vec<String> = contacts.orgs.into_iter().chain(known).collect();
        targets.sort();
        targets.dedup();
        targets
    }

    /// Whether the person knows the organisation `org` (rule 2): a contact is at it, they wrote to it, or it mailed
    /// them before `time` outside Spam. Proton is asked at most daily while the answer is no.
    async fn knows(&self, org: &str, time: u64) -> bool {
        if self.contacts_now().await.orgs.contains(org) {
            return true;
        }
        let asked = self.read_known(|known| known.domains.get(org).copied());
        match asked {
            Some(Asked { known: true, .. }) => return true,
            Some(Asked { at, .. }) if now().saturating_sub(at) < UNKNOWN_LIFE.as_secs() => return false,
            _ => {}
        }
        let Some(known) = self.ask_proton_knows(org, time).await else { return false };
        self.change_known(|kept| {
            kept.domains.insert(org.to_owned(), Asked { known, at: now() });
            true
        })
        .await;
        known
    }

    /// Asks Proton for the person's history with `org`: two small searches, sent mail to it, then mail from it
    /// before `time`. None when Proton could not answer.
    async fn ask_proton_knows(&self, org: &str, time: u64) -> Option<bool> {
        let _turn = self.senders().asking.acquire().await.ok()?;
        let session = self.context().session();
        let of_org = |address: &str| domain_of(address).as_deref().and_then(org_domain).as_deref() == Some(org);

        let sent = GetMessagesOptions {
            to: Some(org.to_owned()),
            auto_wildcard: Some(true),
            label_id: Some(vec![LabelId::all_sent()]),
            page_size: 25,
            ..GetMessagesOptions::default()
        };
        let sent = session.get_messages(sent).await.ok()?;
        let wrote = sent.messages.iter().any(|message| {
            message
                .to_list
                .iter()
                .chain(&message.cc_list)
                .chain(&message.bcc_list)
                .any(|recipient| of_org(recipient.address.as_clear_text_str()))
        });
        if wrote {
            return Some(true);
        }

        let earlier = GetMessagesOptions {
            from: Some(org.to_owned()),
            auto_wildcard: Some(true),
            end: Some(time.saturating_sub(1)),
            desc: Some(false),
            page_size: 25,
            ..GetMessagesOptions::default()
        };
        let earlier = session.get_messages(earlier).await.ok()?;
        Some(earlier.messages.iter().any(|message| {
            of_org(message.sender.address.as_clear_text_str())
                && !message.label_ids.contains(&LabelId::spam())
                && authenticated(MessageFlags::from_bits_retain(message.flags.bits()), message.sender.is_proton, &message.label_ids)
        }))
    }

    /// The website icon of `org`, through Proton's image proxy, kept for a month, as is its absence. Not kept when
    /// Proton could not be reached.
    async fn site_icon(&self, org: &str) -> Option<Vec<u8>> {
        let path = self.icon_path(org);
        if let Some(bytes) = kept(&path, ICON_LIFE) {
            return (!bytes.is_empty()).then_some(bytes);
        }
        let _turn = self.senders().asking.acquire().await.ok()?;
        let candidates = [
            format!("https://{org}/apple-touch-icon.png"),
            format!("https://www.{org}/apple-touch-icon.png"),
            format!("https://{org}/favicon.ico"),
            format!("https://www.{org}/favicon.ico"),
        ];
        for candidate in candidates {
            match self.through_proxy(&candidate).await {
                Ok(Some(bytes)) => {
                    keep(&path, &bytes);
                    return Some(bytes);
                }
                Ok(None) => {}
                // Offline or Proton busy: ask again next time rather than keep a month of nothing.
                Err(()) => return None,
            }
        }
        keep(&path, &[]);
        None
    }

    /// A picture on the web, through Proton's image proxy: none when the site has none worth drawing, `Err` when
    /// Proton could not be reached.
    async fn through_proxy(&self, address: &str) -> Result<Option<Vec<u8>>, ()> {
        let Ok(url) = url::Url::parse(address) else { return Ok(None) };
        if url.scheme() != "https" {
            return Ok(None);
        }
        match self.context().session().proxy_img(&url, false).await {
            Ok(response) => {
                let typed = response.content_type.as_deref().is_none_or(|kind| kind.starts_with("image/"));
                let fits = !response.image.is_empty() && response.image.len() <= LARGEST_ICON;
                Ok((typed && fits && picture_like(&response.image)).then_some(response.image))
            }
            Err(error) if error.is_network_failure() => Err(()),
            Err(error) => match error {
                mail_api_shared::ApiServiceError::TooManyRequests(..)
                | mail_api_shared::ApiServiceError::InternalServerError(..) => Err(()),
                _ => Ok(None),
            },
        }
    }
}

/// The contacts' addresses and domains, as a look-up uses them.
struct ContactsView {
    addresses: HashMap<String, u64>,
    orgs: HashSet<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_organisation_is_its_registered_domain() {
        assert_eq!(org_domain("mail.shop.dk").as_deref(), Some("shop.dk"));
        assert_eq!(org_domain("amazon.co.uk").as_deref(), Some("amazon.co.uk"));
        assert_eq!(org_domain("news.amazon.co.uk").as_deref(), Some("amazon.co.uk"));
        assert_eq!(org_domain("co.uk"), None);
        assert_eq!(org_domain("example.invalidtld"), None);
        assert_eq!(domain_of("Ann <ann@Mail.Shop.DK>").as_deref(), Some("mail.shop.dk"));
        assert_eq!(domain_of("no-at-sign"), None);
    }

    #[test]
    fn shared_providers_give_no_domain_icon() {
        assert!(shared("gmail.com"));
        assert!(shared("proton.me"));
        assert!(!shared("shop.dk"));
    }

    #[test]
    fn only_a_checked_unflagged_sender_counts_as_authenticated() {
        let inbox = [LabelId::inbox()];
        assert!(authenticated(MessageFlags::DMARC_PASS | MessageFlags::RECEIVED, false, &inbox));
        assert!(authenticated(MessageFlags::INTERNAL, false, &inbox));
        assert!(authenticated(MessageFlags::PROTON, true, &inbox));
        assert!(!authenticated(MessageFlags::PROTON, false, &inbox), "the flag alone, from outside Proton");
        assert!(!authenticated(MessageFlags::RECEIVED, false, &inbox), "no check passed");
        assert!(!authenticated(MessageFlags::DMARC_PASS | MessageFlags::PHISHING_AUTO, false, &inbox));
        assert!(!authenticated(MessageFlags::DMARC_PASS | MessageFlags::SPAM_MANUAL, false, &inbox));
        assert!(!authenticated(MessageFlags::DMARC_PASS, false, &[LabelId::spam()]));
    }

    #[test]
    fn a_lookalike_is_told_and_its_target_named() {
        let known = ["paypal.com", "github.com", "shop.dk", "gmail.com"];
        let looks = |domain: &str| lookalike(domain, known);
        assert_eq!(looks("paypa1.com").as_deref(), Some("paypal.com"), "a digit for a letter");
        let cyrillic = idna::domain_to_ascii("p\u{430}ypal.com").expect("a domain");
        assert!(cyrillic.starts_with("xn--"), "{cyrillic}");
        assert_eq!(looks(&cyrillic).as_deref(), Some("paypal.com"), "a Cyrillic a");
        assert_eq!(looks("paypall.com").as_deref(), Some("paypal.com"), "one letter added");
        assert_eq!(looks("pyapal.com").as_deref(), Some("paypal.com"), "two letters swapped");
        assert_eq!(looks("paypal-support.com").as_deref(), Some("paypal.com"), "words added");
        assert_eq!(looks("paypal.com.example.net").as_deref(), Some("paypal.com"), "the name in front");
        assert_eq!(looks("gihtub.io").as_deref(), Some("github.com"));
        assert_eq!(looks("gmai1.com").as_deref(), Some("gmail.com"), "a shared provider is a target too");
        assert_eq!(looks("mail.paypal.com"), None, "the same organisation");
        assert_eq!(looks("paypal.de"), None, "the same name elsewhere: unknown, not a lookalike");
        assert_eq!(looks("shoq.dk"), None, "names under five letters are not held to one edit");
        assert_eq!(looks("example.org"), None);
    }

    #[test]
    fn edits_count_swaps_as_one() {
        assert_eq!(edits("paypal", "paypal"), 0);
        assert_eq!(edits("paypal", "pyapal"), 1);
        assert_eq!(edits("paypal", "paypall"), 1);
        assert_eq!(edits("paypal", "pavpai"), 2);
        assert_eq!(skeleton("rnicrosoft"), skeleton("microsoft"));
    }

    #[test]
    fn only_pictures_pass_as_icons() {
        assert!(picture_like(b"\x89PNG\r\n\x1a\n...."));
        assert!(picture_like(&[0, 0, 1, 0, 1, 0]));
        assert!(!picture_like(b"<!doctype html>"));
        assert!(!SenderPicture::INITIALS.verified());
    }

    #[test]
    fn lookalikes_cover_swaps_doubling_digits_and_case() {
        let known = ["paypal.com", "github.com"];
        let looks = |domain: &str| lookalike(domain, known);
        assert_eq!(looks("paypaal.com").as_deref(), Some("paypal.com"));
        assert_eq!(looks("pyapal.com").as_deref(), Some("paypal.com"));
        assert_eq!(looks("paypa1.com").as_deref(), Some("paypal.com"));
    }

    #[test]
    fn uppercase_lookalikes_are_read() {
        let known = ["paypal.com"];
        assert_eq!(lookalike("PAYPA1.COM", known).as_deref(), Some("paypal.com"));
        assert_eq!(lookalike("PAYPAL.COM", known), None);
    }

    #[test]
    fn unicode_confusables_are_read() {
        let greek = idna::domain_to_ascii("pαypal.com").expect("a domain");
        assert!(greek.starts_with("xn--"), "{greek}");
        assert_eq!(lookalike(&greek, ["paypal.com"]).as_deref(), Some("paypal.com"));
    }

    #[test]
    fn subdomains_and_known_domains_are_not_lookalikes() {
        let known = ["example.com", "shop.dk", "paypal.com"];
        assert_eq!(lookalike("mail.example.com", known), None);
        assert_eq!(lookalike("MAIL.EXAMPLE.COM", known), None);
        assert_eq!(lookalike("shop.dk", known), None);
        assert_eq!(lookalike("mail.shop.dk", known), None);
    }
}
