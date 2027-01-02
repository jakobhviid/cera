//! Sender pictures (DESIGN.md, "Sender pictures"): the picture a row or a message shows for who sent it, the first
//! the rules allow of the contact's photo, Proton's logo (verified), the sender's own picture from Gravatar and
//! Libravatar (opt-in, `crate::avatars`), Cera's registry, the domain's website icon and the initials. A picture
//! never vouches for an identity nobody checked: any picture needs the message to have passed its domain's check, and
//! any but the contact's photo and Proton's logo a sender the person knows.
//!
//! Everything kept here is a cache that can be built again (ARCHITECTURE.md, "What Cera may keep itself"): whether the
//! person knows a domain, asked again at most daily while the answer is no. Website icons are fetched and kept by
//! their own fill (`crate::site_icons`); a row reads what is kept.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mail_api::services::proton::ProtonMail as _;
use mail_api::services::proton::requests::GetMessagesOptions;
use mail_common::datatypes::{LocalConversationId, LocalMessageId, MessageFlags, SystemLabelId as _};
use mail_common::models::{MailSettings, Message};
use mail_core_api::services::proton::{LabelId, PrivateEmail, ProtonCore as _};
use mail_core_common::datatypes::{LightOrDarkMode, SenderImageSize};
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use serde::{Deserialize, Serialize};
use sha1::Digest as _;
use tokio::sync::Semaphore;

use crate::core::OpenAccount;
use crate::mail::{MailError, MessageRow, sdk};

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
    "passinbox.com",
    "passmail.com",
    "passmail.net",
    "pm.me",
    "posteo.de",
    "posteo.net",
    "proton.ch",
    "proton.me",
    "protonmail.ch",
    "protonmail.com",
    "qq.com",
    "simplelogin.com",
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
    /// The sender's own picture from Gravatar and Libravatar, when the person turned them on (`crate::avatars`).
    Avatar,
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
    /// The known domain the sender's looks like but is not, and how, for "This looks like paypal.com, but is not."
    /// (rule 3).
    pub lookalike: Option<Lookalike>,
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

/// Why a message's sender does not count as authenticated (rule 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchecked {
    /// Proton marked it phishing.
    Phishing,
    /// It is in Spam, or Proton marked it spam.
    Spam,
    /// Proton marked it suspicious.
    Suspicious,
    /// Its domain's check failed (DMARC, SPF or DKIM).
    Failed,
    /// No check passed: Proton recorded no DMARC pass for it (the domain publishes no DMARC record, or the mail is
    /// older than its record).
    NoPass,
}

/// Why a message's sender has not passed its domain's check (rule 1), or none when it has: DMARC passed, or the mail
/// is Proton's own or between Proton addresses (Proton signs those itself), or the account sent it itself (Proton's
/// sent flag, which no one outside the account can set: a copy in Sent carries no check of its own); and nothing
/// says spam or phishing.
pub fn unchecked(flags: MessageFlags, is_proton: bool, labels: &[LabelId]) -> Option<Unchecked> {
    if flags.intersects(MessageFlags::PHISHING_AUTO | MessageFlags::PHISHING_MANUAL) {
        return Some(Unchecked::Phishing);
    }
    if flags.intersects(MessageFlags::SPAM_AUTO | MessageFlags::SPAM_MANUAL) || labels.contains(&LabelId::spam()) {
        return Some(Unchecked::Spam);
    }
    if flags.contains(MessageFlags::FLAG_SUSPICIOUS) {
        return Some(Unchecked::Suspicious);
    }
    if flags.intersects(MessageFlags::DMARC_FAIL | MessageFlags::SPF_FAIL | MessageFlags::DKIM_FAIL) {
        return Some(Unchecked::Failed);
    }
    let passed = flags.contains(MessageFlags::DMARC_PASS)
        || flags.contains(MessageFlags::INTERNAL)
        || flags.contains(MessageFlags::SENT)
        || (is_proton && flags.contains(MessageFlags::PROTON));
    (!passed).then_some(Unchecked::NoPass)
}

/// Whether a message's sender passed its domain's check and nothing says spam or phishing ([`unchecked`]).
pub fn authenticated(flags: MessageFlags, is_proton: bool, labels: &[LabelId]) -> bool {
    unchecked(flags, is_proton, labels).is_none()
}

/// Whether the person knows a domain (rule 2), and by what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knowing {
    /// A contact is at it.
    Contact,
    /// This computer holds mail the person sent to it, or earlier mail from it that passed its check, outside Spam.
    Store,
    /// Proton's history said so (now, or when last asked).
    History,
    /// Proton's history said no, at `at` (seconds since the epoch): no mail sent to it, and of the `earlier` messages
    /// from it before this one that Proton gave (its newest, at most a page), none passed its check outside Spam.
    No { at: u64, earlier: u32 },
    /// Proton could not be asked (offline, busy): asked again on the next look.
    Unanswered,
}

impl Knowing {
    pub fn known(self) -> bool {
        matches!(self, Self::Contact | Self::Store | Self::History)
    }
}

/// Why a sender's picture is what it is: the rule or step of DESIGN.md, "Sender pictures", that decided. For
/// `cera-dev why-picture` and the log at debug level; it never holds the sender's address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The contact's photo (1).
    Contact,
    /// The message did not pass its domain's check (rule 1).
    Unchecked(Unchecked),
    /// The address has no domain on the public list of suffixes (rule 7).
    NoOrganisation,
    /// Proton's Show Sender Images is off: only contacts' photos show.
    SenderImagesHidden,
    /// Proton's logo (2).
    ProtonLogo,
    /// A shared mail provider's domain (rule 5): only the sender's own picture, `avatar` whether one showed.
    Shared { avatar: bool },
    /// A domain the person does not know (rule 2), and why not.
    NotKnown(Knowing),
    /// A domain the person does not know that passes itself off as `like`, one they do (rule 3).
    Lookalike { like: String },
    /// The sender's own picture from Gravatar and Libravatar (3).
    Avatar,
    /// Cera's registry (4).
    Registry,
    /// The website icon, or why there is none (5), the domain known by `known`.
    Site { kept: crate::site_icons::Kept, known: Knowing },
}

/// A time, as a date and minute in UTC.
pub(crate) fn when(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|seconds| jiff::Timestamp::from_second(seconds).ok())
        .map_or_else(|| seconds.to_string(), |at| at.strftime("%Y-%m-%d %H:%M UTC").to_string())
}

impl std::fmt::Display for Knowing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Contact => write!(f, "a contact is at the domain"),
            Self::Store => write!(f, "this computer holds earlier checked mail from the domain, or mail sent to it"),
            Self::History => write!(f, "Proton's history has mail sent to the domain, or earlier checked mail from it"),
            Self::No { at, earlier } => write!(
                f,
                "Proton's history, asked {}, has no mail sent to the domain, and none of the {earlier} earlier messages from it \
                 passed its check outside Spam; asked again after {}",
                when(*at),
                when(at.saturating_add(UNKNOWN_LIFE.as_secs()))
            ),
            Self::Unanswered => write!(f, "Proton could not be asked whether the domain is known (offline or busy); asked again on the next look"),
        }
    }
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::site_icons::Kept;
        match self {
            Self::Contact => write!(f, "the contact's photo"),
            Self::Unchecked(why) => write!(
                f,
                "initials: the message did not pass its domain's check ({})",
                match why {
                    Unchecked::Phishing => "Proton marked it phishing",
                    Unchecked::Spam => "it is spam",
                    Unchecked::Suspicious => "Proton marked it suspicious",
                    Unchecked::Failed => "its DMARC, SPF or DKIM check failed",
                    Unchecked::NoPass => "Proton recorded no DMARC pass for it",
                }
            ),
            Self::NoOrganisation => write!(f, "initials: the address's domain is on no known suffix"),
            Self::SenderImagesHidden => write!(f, "initials: Show Sender Images is off at Proton"),
            Self::ProtonLogo => write!(f, "Proton's logo, verified"),
            Self::Shared { avatar: true } => write!(f, "the sender's own picture (a shared mail provider's domain)"),
            Self::Shared { avatar: false } => write!(f, "initials: a shared mail provider's domain gives no domain picture"),
            Self::NotKnown(knowing) => write!(f, "initials: a domain not known: {knowing}"),
            Self::Lookalike { like } => write!(f, "initials and a warning: a domain not known that looks like {like}"),
            Self::Avatar => write!(f, "the sender's own picture from Gravatar and Libravatar"),
            Self::Registry => write!(f, "Cera's registry"),
            Self::Site { kept, known } => match kept {
                Kept::Icon => write!(f, "the website icon ({known})"),
                Kept::Off => write!(f, "initials: Website Icons is off in Preferences"),
                Kept::Nothing => write!(
                    f,
                    "initials: known ({known}), but its website icon is not searched yet: the background fill takes it in its turn"
                ),
                Kept::Earlier => write!(
                    f,
                    "initials: known ({known}); the \"none\" an earlier version kept is not trusted, so the next fill searches again"
                ),
                Kept::None { until } => write!(
                    f,
                    "initials: known ({known}), but its website and DuckDuckGo gave no icon; kept until {}, then searched again",
                    when(*until)
                ),
            },
        }
    }
}

/// A letter for the letter it passes for, beyond what dropping accents does: the confusables of Unicode's UTS #39
/// (confusables.txt) that pass for a Latin letter or digit, from Cyrillic, Greek, Armenian and Latin's own odd
/// letters, and Chromium's additions to them (`skeleton_generator.cc`, `transliterator.cc`: `ӏ`, `ı`, `ł`, `н`, `в`,
/// `ь`). Digits read as the letters they stand for (`1` as `l` and `0` as `o`, as confusables.txt has them; `3` and
/// `5` as `e` and `s`, as people write them).
fn prototype(c: char) -> char {
    match c {
        '0' | 'о' | 'ο' | 'օ' | 'ө' | 'σ' | 'ø' => 'o',
        '1' | '|' | 'ӏ' | 'ł' | 'ĺ' | 'ľ' | 'ŀ' => 'l',
        'і' | 'ı' | 'ɩ' | 'ι' | 'ї' => 'i',
        '3' | 'е' | 'ё' | 'є' | 'ε' | 'ҽ' => 'e',
        '5' | 'ѕ' => 's',
        'а' | 'α' => 'a',
        'с' | 'ϲ' => 'c',
        'р' | 'ρ' => 'p',
        'у' | 'γ' | 'ү' => 'y',
        'х' | 'χ' => 'x',
        'ј' | 'ϳ' => 'j',
        'ԁ' | 'đ' => 'd',
        'ɡ' | 'ց' => 'g',
        'һ' | 'н' | 'հ' | 'ħ' => 'h',
        'ν' | 'ѵ' => 'v',
        'к' | 'κ' => 'k',
        'м' => 'm',
        'т' | 'τ' => 't',
        'в' | 'ь' | 'ъ' | 'β' => 'b',
        'ω' | 'ш' | 'ԝ' | 'ѡ' => 'w',
        'п' | 'η' | 'ո' => 'n',
        'г' => 'r',
        'ԛ' | 'զ' => 'q',
        'υ' | 'ս' => 'u',
        other => other,
    }
}

/// A name as it reads (UTS #39's skeleton, made for domains): in its own letters, lowercased, accents dropped
/// (Chromium's first step), each confusable letter made the one it passes for ([`prototype`]), and `rn` and `vv` read
/// as `m` and `w`. So `paypa1`, `pаypal` and `paypál` all read as `paypal`. Only for comparing: never shown.
fn skeleton(label: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    use unicode_normalization::char::is_combining_mark;
    let unicode = idna::domain_to_unicode(label).0.to_lowercase();
    let read: String = unicode.nfd().filter(|c| !is_combining_mark(*c)).map(prototype).collect();
    read.replace("rn", "m").replace("vv", "w")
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

/// The shortest known name held to one edit, to words added, or to being written with hyphens into another address
/// (Chromium's `kMinLengthForEditDistance`, its combosquatting brands and its embedded names; Moore and Edelman, and
/// Szurdi et al., found one edit from a shorter name too often another real name).
const LEAST_NAME: usize = 5;

/// The words a lookalike adds to a known name (`paypal-login.com`, `secure-paypal.com`): Chromium's combosquatting
/// keywords (`kSkeletonsOfPopularKeywordsForCSQ`), and the security words Kintis et al. found most often added. Only
/// words that ask for one's password or money: a word that names a product or a place (online, mail, shop, cloud,
/// community, service) makes real domains of the company's own and of others (`microsoftonline.com`,
/// `paypal-community.com`) and is left out.
const PHISHING_WORDS: &[&str] = &[
    "account", "activate", "admin", "auth", "billing", "coin", "confirm", "crypto", "login", "logon", "logout",
    "password", "recover", "recovery", "refund", "secure", "security", "signin", "signon", "signout", "support",
    "unlock", "update", "verify", "verification", "wallet",
];

/// How a domain passes itself off as one the person knows: the reason its warning gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Likeness {
    /// Its name reads the same with letters swapped for lookalikes: `paypa1.com`, `pаypal.com`.
    Letters,
    /// Its name is one character from the known one: a letter added, dropped, changed, two swapped, or a hyphen or a
    /// dot put in (`paypall.com`, `pay-pal.com`).
    OneCharacter,
    /// The known name with a word added that asks for one's password or money: `paypal-login.com`.
    Word(String),
    /// The known domain written into the address in front of the real one, `actual`: `paypal.com.example.net`.
    Embedded { actual: String },
}

/// A domain one does not know that passes itself off as `like`, one one knows (DESIGN.md, "Sender pictures", rule 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookalike {
    /// The known domain it passes for.
    pub like: String,
    pub how: Likeness,
}

impl Lookalike {
    /// The warning beside a sender: "This looks like paypal.com, but is not.", and why.
    pub fn words(&self) -> String {
        format!("This looks like {}, but is not. {}", self.like, self.reason())
    }

    /// Why it was taken for a lookalike, in a sentence.
    pub fn reason(&self) -> String {
        match &self.how {
            Likeness::Letters => "Some of its letters only look the same.".to_owned(),
            Likeness::OneCharacter => "Its name differs by a single character.".to_owned(),
            Likeness::Word(word) => format!("It adds “{word}” to the name."),
            Likeness::Embedded { actual } => format!("Its address is at {actual}, with {} written in front.", self.like),
        }
    }
}

/// A domain as the rules read it.
struct Read {
    /// The organisation's domain, by the public list of suffixes; on a suffix not on it, the last two labels (so
    /// `paypal.com.evil.example` is read at `evil.example`).
    org: String,
    /// The organisation's name, `paypal` of `paypal.co.uk`.
    name: String,
    /// The suffix's labels: `["co", "uk"]`.
    suffix: Vec<String>,
    /// The labels in front of the organisation's, as read ([`skeleton`]).
    front: Vec<String>,
    /// The name as read.
    read: String,
}

impl Read {
    fn of(domain: &str) -> Option<Self> {
        let domain = domain.trim_end_matches('.').to_ascii_lowercase();
        let found = psl::domain(domain.as_bytes())?;
        let org = std::str::from_utf8(found.as_bytes()).ok()?.to_owned();
        let suffix = std::str::from_utf8(found.suffix().as_bytes()).ok()?.to_owned();
        let name = org.strip_suffix(&suffix)?.trim_end_matches('.').to_owned();
        if name.is_empty() {
            return None;
        }
        let front = domain
            .strip_suffix(&org)
            .unwrap_or_default()
            .split('.')
            .filter(|label| !label.is_empty())
            .map(skeleton)
            .collect();
        Some(Self { read: skeleton(&name), org, name, suffix: suffix.split('.').map(skeleton).collect(), front })
    }

    /// The name's length as read, in letters.
    fn length(&self) -> usize {
        self.read.chars().count()
    }
}

/// The domain among `known` that `domain`, one the person does not know, passes itself off as, and how (rule 3).
/// `known` are the organisations' domains the person knows (a contact is at it, they wrote to it, it mailed them
/// outside Spam) or that have Proton's verified logo: never a list of popular sites, so the check is about what the
/// person trusts, and a name that is only a word to them is never a target. From what prior work does (Chromium's
/// lookalike heuristics, UTS #39, dnstwist's permutations, Kintis et al. on combosquatting), in order of certainty:
///
/// 1. **Letters:** its name reads the same as a known one ([`skeleton`]): `paypa1.com`, `pаypal.com`, `rnicrosoft.com`.
///    Any length.
/// 2. **Embedded:** the known domain written whole in front of the real one, `paypal.com.evil.net`; with hyphens,
///    `paypal-com.evil.net` or `paypal.com-login.net`, or run together, `paypalcom.net`, for names of five letters or
///    more.
/// 3. **One character:** a name of five letters or more, one edit from a known name of five letters or more, or the
///    known name with a hyphen or a dot put in at any length (`paypall.com`, `pay-pal.com`, `pay.pal.com`): dnstwist's
///    addition, bitsquatting, insertion, omission, repetition, replacement, transposition, vowel swap, plural,
///    hyphenation and subdomain. Not when only trailing digits differ (Chromium's `IsLikelyEditDistanceFalsePositive`).
/// 4. **Word added:** a known name of five letters or more with a word from [`PHISHING_WORDS`], with or without a
///    hyphen, before or after it, or the known name in front of a domain with such a word (`paypal-login.com`,
///    `securepaypal.com`, `paypal.secure-login.net`). A name with any other word is a company of its own
///    (`domain-name.com` is not `name.com`, `paypal-community.com` is PayPal's).
///
/// Never a lookalike: a known domain or one under it, a shared mail provider (`mail.com`, `ymail.com`: real
/// providers of their own), and the same name under another suffix (`paypal.de`), which gets no picture, being
/// unknown, but no warning either.
pub fn lookalike<'k>(domain: &str, known: impl IntoIterator<Item = &'k str>) -> Option<Lookalike> {
    let read = Read::of(domain)?;
    if shared(&read.org) {
        return None;
    }
    let known: Vec<Read> = known.into_iter().filter_map(Read::of).collect();
    if known.iter().any(|other| other.org == read.org) {
        return None;
    }
    // The same name under another suffix is not a target.
    let targets: Vec<&Read> = known.iter().filter(|other| other.name != read.name).collect();
    let found = |how: Likeness, other: &Read| Some(Lookalike { like: other.org.clone(), how });

    if let Some(other) = targets.iter().find(|other| read.read == other.read) {
        return found(Likeness::Letters, other);
    }
    if let Some(other) = targets.iter().find(|other| embeds(&read, other)) {
        return found(Likeness::Embedded { actual: read.org.clone() }, other);
    }
    if let Some(other) = targets.iter().find(|other| one_character(&read, other)) {
        return found(Likeness::OneCharacter, other);
    }
    targets.iter().find_map(|other| word_added(&read, other).map(|word| (word, *other))).and_then(|(word, other)| found(Likeness::Word(word), other))
}

/// Whether `read` writes `other`'s whole domain in front of its own (rule 2 of [`lookalike`]).
fn embeds(read: &Read, other: &Read) -> bool {
    let whole: Vec<&str> = std::iter::once(other.read.as_str()).chain(other.suffix.iter().map(String::as_str)).collect();
    // As labels, dot by dot: `paypal.com.evil.net`, `x.com.evil.net`.
    let labels: Vec<&str> = read.front.iter().map(String::as_str).chain(std::iter::once(read.read.as_str())).collect();
    if labels.windows(whole.len()).any(|window| window == whole.as_slice()) {
        return true;
    }
    if other.length() < LEAST_NAME {
        return false;
    }
    // With hyphens for dots, or run together: `paypal-com.evil.net`, `paypal.com-login.net`, `paypalcom.net`.
    let words: Vec<&str> = labels.iter().flat_map(|label| label.split('-')).filter(|word| !word.is_empty()).collect();
    let joined = whole.concat();
    words.windows(whole.len()).any(|window| window == whole.as_slice()) || words.contains(&joined.as_str())
}

/// Whether `read`'s name is one character from `other`'s (rule 3 of [`lookalike`]).
fn one_character(read: &Read, other: &Read) -> bool {
    // A hyphen or a dot put in: `pay-pal.com`, `pay.pal.com`.
    let mut run = read.read.replace('-', "");
    if run == other.read {
        return true;
    }
    for label in read.front.iter().rev() {
        run = format!("{}{run}", label.replace('-', ""));
        if run == other.read {
            return true;
        }
    }
    if read.length() < LEAST_NAME || other.length() < LEAST_NAME || edits(&read.read, &other.read) != 1 {
        return false;
    }
    // Only trailing digits differing is a series of names, not a slip: `site45` and `site35`.
    let stem = |name: &str| name.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
    let trailing = |name: &str| name.ends_with(|c: char| c.is_ascii_digit());
    !(trailing(&read.name) && trailing(&other.name) && stem(&read.name) == stem(&other.name))
}

/// The word `read` adds to `other`'s name, if it is one of [`PHISHING_WORDS`] (rule 4 of [`lookalike`]).
fn word_added(read: &Read, other: &Read) -> Option<String> {
    if other.length() < LEAST_NAME {
        return None;
    }
    let name = read.read.replace('-', "");
    let word_in = |text: &str, brand: Option<usize>| {
        PHISHING_WORDS.iter().find(|word| {
            // A word inside the known name, or the name inside the word, is not a word added.
            if other.read.contains(*word) || word.contains(other.read.as_str()) {
                return false;
            }
            text.match_indices(*word).any(|(at, _)| {
                brand.is_none_or(|start| at + word.len() <= start || start + other.read.len() <= at)
            })
        })
    };
    // In the name: `paypal-login.com`, `securepaypal.com`.
    if name.len() > other.read.len()
        && let Some(start) = name.find(other.read.as_str())
        && let Some(word) = word_in(&name, Some(start))
    {
        return Some((*word).to_owned());
    }
    // The known name in front of a domain with such a word: `paypal.secure-login.net`.
    if read.front.contains(&other.read)
        && let Some(word) = word_in(&name, None)
    {
        return Some((*word).to_owned());
    }
    None
}

/// Cera's registry of icons for known domains: prepared, empty until it is built (DESIGN.md, "Sender pictures", 3).
fn registry(_org: &str, _dark: bool) -> Option<Vec<u8>> {
    None
}

/// Whether `bytes` look like a picture a window can draw (PNG, JPEG, GIF, ICO, WebP, BMP).
pub(crate) fn picture_like(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF8")
        || bytes.starts_with(&[0, 0, 1, 0])
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        || bytes.starts_with(b"BM")
}

/// A row standing for message `id` alone, for looking its message up.
fn bare_row(id: u64) -> MessageRow {
    MessageRow {
        trashed: false,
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
        labels: Vec::new(),
        senders: Vec::new(),
        addressees: Vec::new(),
    }
}

/// The organisation's domain of `message`'s sender, never the address.
fn org_of(message: &Message) -> Option<String> {
    domain_of(message.sender.address.as_clear_text_str()).as_deref().and_then(org_domain)
}

/// The picture of the person at `address` read from what the sender pictures keep, asking nothing (D-0115): the
/// contact's photo from the card that names them in any of `accounts` (the account chosen in Save Contacts In first,
/// then the others in their order), else by the list's own rules the kept logo, website icon or Gravatar picture, judged
/// by the newest mail from the address the stores hold; none where there is none, for the initials. A person looks the
/// same here as in the Mail list, whether or not the list drew them this run.
pub async fn kept_picture(accounts: &[Arc<OpenAccount>], address: &str, dark: bool, save_in: Option<&str>) -> Option<Vec<u8>> {
    let address = address.trim().to_lowercase();
    let mut order: Vec<&OpenAccount> = accounts.iter().map(Arc::as_ref).collect();
    crate::save_in::lookup_order(&mut order, |account| account.user_id.as_str(), None, save_in);
    for account in &order {
        match account.contact_photo(&address).await {
            Some(Some(photo)) => return Some(photo),
            // A card with no photo gives none, whatever another account's card has; the rules below go on.
            Some(None) => break,
            None => {}
        }
    }
    let newest = {
        let mut newest: Option<(u64, &OpenAccount)> = None;
        for account in &order {
            if let Some(message) = account.message_from(&address).await
                && newest.is_none_or(|(time, _)| message.time.as_u64() > time)
            {
                newest = Some((message.time.as_u64(), account));
            }
        }
        newest
    };
    newest?.1.kept_picture_of_mail(&address, dark, &order, save_in).await
}

// What is kept.

/// Which rules a "not known" in `known.json` was found by. One found by earlier rules is dropped as the file is read,
/// so the domain is asked once more, by these. 0: before there were any (the oldest page of earlier mail read, so a
/// sender of many years whose first mail predates its DMARC record was never known: maintainer's report on EWII,
/// 2026-12-29); 1: the store's own mail first, then Proton's newest page of earlier mail.
pub const KNOWN_RULES: u32 = 1;

/// What the person's history says of the domains they had mail from, kept for the account.
#[derive(Default, Serialize, Deserialize)]
struct Known {
    /// Each domain asked about: whether the person knows it, and when Proton was last asked (seconds since the
    /// epoch).
    domains: HashMap<String, Asked>,
    /// The domains Proton had a logo for: what a lookalike is held against, beside the known ones.
    verified: HashSet<String>,
    /// The [`KNOWN_RULES`] the answers were found by (0 in a file of before).
    #[serde(default)]
    rules: u32,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Asked {
    known: bool,
    at: u64,
    /// For a "no": how many earlier messages from the domain Proton gave, none of which passed its check.
    #[serde(default)]
    earlier: u32,
}

/// A sender's address, and whether the logo is for a dark look.
type LogoKey = (String, bool);

/// Something read, and when.
type Dated<T> = (Instant, T);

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
    /// Each contact's photo as the store gave it, and when: read again after a few minutes, so a picture the
    /// contacts' fill kept since shows.
    photos: Mutex<HashMap<u64, Dated<Option<Vec<u8>>>>>,
    /// Proton's logo for each sender address, light or dark, once answered (and for an account's domain, `@domain`).
    pub(crate) logos: Mutex<HashMap<LogoKey, Option<Vec<u8>>>>,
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

    /// The picture for a list row's sender: a message's, or a conversation's first sender's (its newest message from
    /// that address). None while the message is not in the store yet: a window asks again later.
    pub async fn sender_picture(&self, row: &MessageRow, dark: bool) -> Result<Option<SenderPicture>, MailError> {
        self.sender_picture_among::<&OpenAccount>(row, dark, &[]).await
    }

    /// [`Self::sender_picture`] for a person with several accounts open: the contact's photo is the photo of the card
    /// that names the sender (`crate::card_names`), this account's first, then the others of `accounts` in their
    /// order, the first with a card for the address deciding, so one person looks the same on every row of a merged
    /// list. The mail must pass its check here as for a contact of this
    /// account; the other accounts' contacts are read from their stores, never asked of Proton.
    pub async fn sender_picture_among<A: Borrow<OpenAccount> + Sync>(
        &self,
        row: &MessageRow,
        dark: bool,
        accounts: &[A],
    ) -> Result<Option<SenderPicture>, MailError> {
        self.sender_picture_in(row, dark, accounts, None).await
    }

    /// [`Self::sender_picture_among`] with the account chosen in Save Contacts In (`crate::save_in`) read first, before
    /// this account: its card's photo is the person's wherever the mail came to, the others' only where it has no card
    /// for the address. None chosen, or one not among `accounts`, is the order as it was.
    pub async fn sender_picture_in<A: Borrow<OpenAccount> + Sync>(
        &self,
        row: &MessageRow,
        dark: bool,
        accounts: &[A],
        save_in: Option<&str>,
    ) -> Result<Option<SenderPicture>, MailError> {
        let Some(message) = self.message_of(row).await? else { return Ok(None) };
        let (picture, why) = self.picture_for(&message, dark, accounts, save_in).await?;
        tracing::debug!(org = org_of(&message).as_deref().unwrap_or("-"), id = row.id, "a sender's picture: {why}");
        Ok(Some(picture))
    }

    /// Why message `id`'s sender gets the picture it does: the rule or step that decided, and the organisation's
    /// domain it was judged by. What a row asks, the same way (Proton asked what a row would ask, and nothing more):
    /// for `cera-dev why-picture`. None while the message is not in the store.
    pub async fn why_picture(&self, id: u64, dark: bool) -> Result<Option<(Option<String>, Source, Why)>, MailError> {
        let Some(message) = self.message_of(&bare_row(id)).await? else { return Ok(None) };
        let (picture, why) = self.picture_for::<&OpenAccount>(&message, dark, &[], None).await?;
        Ok(Some((org_of(&message), picture.source, why)))
    }

    /// Whether message `id`'s sender passes itself off as another: a domain the person does not know that nearly
    /// matches one they do, or one with a verified logo (rule 3). A sender with no DMARC record at all is not
    /// suspect by that alone (many small domains have none); a failed check is Proton's notice.
    pub(crate) async fn sender_suspect(&self, id: u64) -> bool {
        let Ok(Some(message)) = self.message_of(&bare_row(id)).await else { return false };
        let address = message.sender.address.as_clear_text_str().to_lowercase();
        let Some(domain) = domain_of(&address) else { return false };
        let Some(org) = org_domain(&domain) else { return false };
        // The store first: Proton is asked whether the person knows the domain only for a lookalike.
        let targets = self.lookalike_targets().await;
        if lookalike(&domain, targets.iter().map(String::as_str)).is_none() {
            return false;
        }
        !self.knows(&org, message.time.as_u64()).await
    }

    /// The lookalike warning for a sender whose domain failed or had no check (rule 1 gives it no picture), from what
    /// is kept alone: a domain one has never had checked mail from is never asked about at Proton, so it is held
    /// unknown unless a contact is at it or it was found known before.
    async fn unchecked_lookalike(&self, address: &str) -> Option<Lookalike> {
        let domain = domain_of(address)?;
        let org = org_domain(&domain)?;
        let targets = self.lookalike_targets().await;
        let found = lookalike(&domain, targets.iter().map(String::as_str))?;
        let known = self.contacts_now().await.orgs.contains(&org)
            || self.read_known(|known| known.domains.get(&org).is_some_and(|asked| asked.known));
        (!known).then_some(found)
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

    /// The picture for `message`'s sender by the rules, and why.
    async fn picture_for<A: Borrow<OpenAccount> + Sync>(
        &self,
        message: &Message,
        dark: bool,
        accounts: &[A],
        save_in: Option<&str>,
    ) -> Result<(SenderPicture, Why), MailError> {
        self.picture_by(message, dark, accounts, save_in, true).await
    }

    /// [`Self::picture_for`], which with `asks` off asks Proton nothing: Proton's logo is the one the list's look-ups
    /// kept for the process (none before one did), and a domain is known only by what this computer keeps (a contact
    /// at it, or found known before). The rules and their order are the same, so a person's picture is the same
    /// wherever it is read (a mention's row, D-0115).
    async fn picture_by<A: Borrow<OpenAccount> + Sync>(
        &self,
        message: &Message,
        dark: bool,
        accounts: &[A],
        save_in: Option<&str>,
        asks: bool,
    ) -> Result<(SenderPicture, Why), MailError> {
        let sender = &message.sender;
        let address = sender.address.as_clear_text_str().to_lowercase();
        if let Some(why) = unchecked(message.flags, sender.is_proton, &message.label_ids) {
            let lookalike = self.unchecked_lookalike(&address).await;
            return Ok((SenderPicture { lookalike, ..SenderPicture::INITIALS }, Why::Unchecked(why)));
        }
        let Some(domain) = domain_of(&address) else { return Ok((SenderPicture::INITIALS, Why::NoOrganisation)) };
        let Some(org) = org_domain(&domain) else { return Ok((SenderPicture::INITIALS, Why::NoOrganisation)) };

        // 1. The contact's photo, for the exact address, from the same card that names the person: this account's
        // contact first, then another open account's in their order (`crate::card_names`); the account chosen in Save
        // Contacts In before them all. The first account with a contact for the address decides: a card with no photo
        // gives none, whatever another account's card has.
        let others = accounts.iter().map(Borrow::borrow).filter(|other| !std::ptr::eq(*other, self));
        let mut order: Vec<&OpenAccount> = std::iter::once(self).chain(others).collect();
        crate::save_in::lookup_order(&mut order, |account| account.user_id.as_str(), Some(self.user_id.as_str()), save_in);
        for account in order {
            match account.contact_photo(&address).await {
                Some(Some(photo)) => {
                    return Ok((SenderPicture { image: Some(photo), source: Source::Contact, lookalike: None }, Why::Contact));
                }
                Some(None) => break,
                None => {}
            }
        }

        // The person's "Show Sender Images" off leaves contacts' photos alone. Read before Proton's logo: the logo's
        // answer is kept for the process, so a logo fetched before the setting was turned off would show still.
        let tether = self.context().user_stash().connection();
        if MailSettings::get_or_default(&tether).await.hide_sender_images {
            return Ok((SenderPicture::INITIALS, Why::SenderImagesHidden));
        }

        // 2. Proton's logo.
        let logo = if asks { self.proton_logo(message, dark).await } else { self.kept_logo(&address, dark) };
        if let Some(logo) = logo {
            self.change_known(|known| known.verified.insert(org.clone())).await;
            return Ok((SenderPicture { image: Some(logo), source: Source::Certified, lookalike: None }, Why::ProtonLogo));
        }
        if shared(&org) {
            // 3. At a shared provider, only the sender's own picture, for an address one knows.
            return Ok(match self.kept_avatar(message, &address, &org, false).await {
                Some(picture) => {
                    (SenderPicture { image: Some(picture), source: Source::Avatar, lookalike: None }, Why::Shared { avatar: true })
                }
                None => (SenderPicture::INITIALS, Why::Shared { avatar: false }),
            });
        }

        // 3, 4 and 5. A known domain's sender's own picture, registry or website icon; an unknown one's warning, if it
        // passes for another.
        let lock = {
            let mut domains = self.senders().domains.lock().expect("the domain locks");
            Arc::clone(domains.entry(org.clone()).or_default())
        };
        let _one = lock.lock().await;
        let known = if asks {
            self.knowing(&org, message.time.as_u64()).await
        } else if self.domain_known_here(&org).await {
            Knowing::Store
        } else {
            Knowing::Unanswered
        };
        if !known.known() {
            let against = self.lookalike_targets().await;
            let lookalike = lookalike(&domain, against.iter().map(String::as_str));
            let why = match &lookalike {
                Some(found) => Why::Lookalike { like: found.like.clone() },
                None => Why::NotKnown(known),
            };
            return Ok((SenderPicture { lookalike, ..SenderPicture::INITIALS }, why));
        }
        if let Some(picture) = self.kept_avatar(message, &address, &org, true).await {
            return Ok((SenderPicture { image: Some(picture), source: Source::Avatar, lookalike: None }, Why::Avatar));
        }
        if let Some(icon) = registry(&org, dark) {
            return Ok((SenderPicture { image: Some(icon), source: Source::Registry, lookalike: None }, Why::Registry));
        }
        // Read from what the website icons' own fill kept (`crate::site_icons`): never a request here.
        let (icon, kept) = self.site_icons().kept_with_state(&org);
        let why = Why::Site { kept, known };
        Ok(match icon {
            Some(icon) => (SenderPicture { image: Some(icon), source: Source::Site, lookalike: None }, why),
            None => (SenderPicture::INITIALS, why),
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

    /// Forgets what the sender pictures read of the account's contacts (their addresses, their photos), so the next
    /// look reads the store again: for a window to call when the contacts changed (`OpenAccount::watch_contacts`: an
    /// event, the fill's cards or its pictures on the web), then ask again for the pictures it shows. No request.
    pub fn contacts_changed(&self) {
        self.senders().contacts.lock().expect("the contacts").take();
        self.senders().photos.lock().expect("the photos").clear();
    }

    /// Whether a contact has `address` (lowercase): no request.
    pub(crate) async fn contacts_have(&self, address: &str) -> bool {
        self.contacts_now().await.addresses.contains_key(address)
    }

    /// Whether the person knows the organisation `org` by what this computer keeps alone (a contact is at it, or Proton
    /// said so before): never a question to Proton, for a fill in the background.
    pub(crate) async fn domain_known_here(&self, org: &str) -> bool {
        self.contacts_now().await.orgs.contains(org)
            || self.read_known(|known| known.domains.get(org).is_some_and(|asked| asked.known))
    }

    /// The picture for message `id`'s notification (the Mac's communication notification): its sender's contact's
    /// photo as the store keeps it, from the card that names them (this account's first, then `accounts`' in their
    /// order, as [`Self::sender_picture_among`]); none for mail that is not checked (spam, phishing, unauthenticated)
    /// or a sender whose card has no photo. Never a request: no logo, nothing from the web.
    pub async fn notification_photo<A: Borrow<OpenAccount> + Sync>(&self, id: u64, accounts: &[A]) -> Option<Vec<u8>> {
        let tether = self.context().user_stash().connection();
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(LocalMessageId::from(id))];
        let message = Message::find("WHERE messages.local_id = ?", params, &tether).await.ok()?.into_iter().next()?;
        let sender = &message.sender;
        if unchecked(message.flags, sender.is_proton, &message.label_ids).is_some() {
            return None;
        }
        let address = sender.address.as_clear_text_str().to_lowercase();
        let others = accounts.iter().map(Borrow::borrow).filter(|other| !std::ptr::eq(*other, self));
        for account in std::iter::once(self).chain(others) {
            if let Some(photo) = account.contact_photo(&address).await {
                return photo;
            }
        }
        None
    }

    /// The photo of the contact with `address` (lowercase) as the store keeps it: none when there is no such contact,
    /// and `Some(None)` when there is one whose card has no picture kept. No request.
    pub(crate) async fn contact_photo(&self, address: &str) -> Option<Option<Vec<u8>>> {
        let id = self.contacts_now().await.addresses.get(address).copied()?;
        Some(self.photo(id).await)
    }

    /// Contact `id`'s photo as the store keeps it (its card's own, or the one on the web its card names, which the
    /// contacts' fill fetched through Proton's image proxy): never a request, so a page of rows costs none.
    async fn photo(&self, id: u64) -> Option<Vec<u8>> {
        if let Some((read, photo)) = self.senders().photos.lock().expect("the photos").get(&id)
            && read.elapsed() < CONTACTS_LIFE
        {
            return photo.clone();
        }
        let photo = self.stored_contact_picture(id).await;
        self.senders().photos.lock().expect("the photos").insert(id, (Instant::now(), photo.clone()));
        photo
    }

    /// [`kept_picture`]'s second half in this account: the picture the rules give the sender of the newest mail from
    /// `address` in its store, asking nothing; none when it holds none.
    async fn kept_picture_of_mail(&self, address: &str, dark: bool, accounts: &[&OpenAccount], save_in: Option<&str>) -> Option<Vec<u8>> {
        let message = self.message_from(address).await?;
        let (picture, _) = self.picture_by(&message, dark, accounts, save_in, false).await.ok()?;
        picture.image
    }

    /// The logo the list's look-ups kept for `address` for this run, none before one did: never a request.
    fn kept_logo(&self, address: &str, dark: bool) -> Option<Vec<u8>> {
        self.senders().logos.lock().expect("the logos").get(&(address.to_lowercase(), dark)).cloned().flatten()
    }

    /// The newest message in the store from `address`, not one the person sent: what the rules of a sender's picture
    /// judge it by. The store only.
    async fn message_from(&self, address: &str) -> Option<Message> {
        let tether = self.context().user_stash().connection();
        // The addresses are kept quoted in the store's columns: `"news@info.ewii.dk"`.
        let params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(format!("\"{}\"", address.to_lowercase()))];
        let found = Message::find("WHERE messages.deleted = 0 AND instr(lower(messages.sender), ?) > 0 ORDER BY messages.time DESC LIMIT 20", params, &tether).await.ok()?;
        found
            .into_iter()
            .find(|message| !message.flags.contains(MessageFlags::SENT) && message.sender.address.as_clear_text_str().eq_ignore_ascii_case(address))
    }

    /// Proton's logo for the message's sender, as the SDK keeps it; none when Proton has none, the person hides
    /// sender pictures, or Proton cannot be reached ([`OpenAccount::logo_for`]).
    async fn proton_logo(&self, message: &Message, dark: bool) -> Option<Vec<u8>> {
        let sender = &message.sender;
        self.logo_for(sender.address.clone(), sender.bimi_selector.clone(), sender.display_sender_image, dark).await
    }

    /// Proton's logo for `address`, as the SDK keeps it; none when Proton has none or cannot be reached. Proton's
    /// answer is remembered for the session, so an address with no logo is asked about once (the SDK keeps only logos
    /// and empty answers, not a refusal).
    pub(crate) async fn logo_for(&self, address: PrivateEmail, bimi: Option<String>, display: bool, dark: bool) -> Option<Vec<u8>> {
        let key = (address.as_clear_text_str().to_lowercase(), dark);
        if let Some(answer) = self.senders().logos.lock().expect("the logos").get(&key) {
            return answer.clone();
        }
        let _turn = self.senders().asking.acquire().await.ok()?;
        // Another look may have had the answer while this one waited its turn.
        if let Some(answer) = self.senders().logos.lock().expect("the logos").get(&key) {
            return answer.clone();
        }
        let answer = self
            .context()
            .image_for_sender(
                address,
                bimi,
                display,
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

    /// What is kept of domains, a "not known" found by earlier [`KNOWN_RULES`] dropped, so it is asked once more.
    fn load_known(&self) -> Known {
        let path = self.senders_folder().join("known.json");
        let mut known: Known = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        if known.rules < KNOWN_RULES {
            known.domains.retain(|_, asked| asked.known);
            known.rules = KNOWN_RULES;
        }
        known
    }

    /// The domains found known before (by Proton's history or this computer's mail), the most lately found first: the
    /// website icons' fill takes them beside the senders of the newest mail. No request.
    pub(crate) fn domains_found_known(&self) -> Vec<String> {
        let mut found: Vec<(String, u64)> = self.read_known(|known| {
            known.domains.iter().filter(|(_, asked)| asked.known).map(|(org, asked)| (org.clone(), asked.at)).collect()
        });
        found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        found.into_iter().map(|(org, _)| org).collect()
    }

    /// Keeps `org` as an earlier version did when Proton's history said no: not known, asked now, by no rules, in the
    /// file alone (what is in memory is read from it again). For the tests, to show it is asked once more.
    #[doc(hidden)]
    pub fn domain_not_known_under_earlier_rules(&self, org: &str) {
        let mut domains = serde_json::Map::new();
        domains.insert(org.to_owned(), serde_json::json!({ "known": false, "at": now() }));
        let file = serde_json::json!({ "domains": domains, "verified": [] });
        keep(&self.senders_folder().join("known.json"), file.to_string().as_bytes());
        self.senders().known.lock().expect("the known domains").take();
    }

    /// Keeps `org` known, as a row found it before. For the tests, to stand for a domain whose mail is no longer among
    /// the newest.
    #[doc(hidden)]
    pub async fn domain_found_known_earlier(&self, org: &str) {
        self.change_known(|kept| {
            kept.domains.insert(org.to_owned(), Asked { known: true, at: now(), earlier: 0 });
            true
        })
        .await;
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
        self.knowing(org, time).await.known()
    }

    /// [`Self::knows`], saying by what: the contacts, then what is kept, then the mail this computer holds, then
    /// Proton's history, asked at most daily while the answer is no. A domain found known here is kept known, so the
    /// website icons' fill takes it.
    async fn knowing(&self, org: &str, time: u64) -> Knowing {
        if self.contacts_now().await.orgs.contains(org) {
            return Knowing::Contact;
        }
        let asked = self.read_known(|known| known.domains.get(org).copied());
        match asked {
            Some(Asked { known: true, .. }) => return Knowing::History,
            Some(Asked { at, earlier, .. }) if now().saturating_sub(at) < UNKNOWN_LIFE.as_secs() => {
                return Knowing::No { at, earlier };
            }
            _ => {}
        }
        if self.known_by_store(org, time).await {
            self.change_known(|kept| {
                kept.domains.insert(org.to_owned(), Asked { known: true, at: now(), earlier: 0 });
                true
            })
            .await;
            return Knowing::Store;
        }
        let Some((known, earlier)) = self.ask_proton_knows(org, time).await else { return Knowing::Unanswered };
        let at = now();
        self.change_known(|kept| {
            kept.domains.insert(org.to_owned(), Asked { known, at, earlier });
            true
        })
        .await;
        tracing::debug!(org, known, earlier, "a domain's history asked of Proton");
        if known { Knowing::History } else { Knowing::No { at, earlier } }
    }

    /// Whether this computer's store holds mail the person sent to `org`, or mail from it before `time` that passed
    /// its check, outside Spam: rule 2 answered with no request.
    async fn known_by_store(&self, org: &str, time: u64) -> bool {
        let tether = self.context().user_stash().connection();
        // The addresses are kept quoted in the store's columns: `"news@info.ewii.dk"`.
        let (at, under) = (format!("@{org}\""), format!(".{org}\""));
        let query = "WHERE messages.deleted = 0 AND messages.time < ? AND (instr(lower(messages.sender), ?) > 0 \
                     OR instr(lower(messages.sender), ?) > 0 OR instr(lower(messages.to_list), ?) > 0 \
                     OR instr(lower(messages.to_list), ?) > 0 OR instr(lower(messages.cc_list), ?) > 0 \
                     OR instr(lower(messages.cc_list), ?) > 0 OR instr(lower(messages.bcc_list), ?) > 0 \
                     OR instr(lower(messages.bcc_list), ?) > 0) ORDER BY messages.time DESC LIMIT 50";
        let mut params: Vec<Box<dyn ToSql + Send>> = vec![Box::new(i64::try_from(time).unwrap_or(i64::MAX))];
        for _ in 0..4 {
            params.push(Box::new(at.clone()));
            params.push(Box::new(under.clone()));
        }
        let Ok(found) = Message::find(query, params, &tether).await else { return false };
        let of_org = |address: &str| domain_of(address).as_deref().and_then(org_domain).as_deref() == Some(org);
        found.iter().any(|message| {
            let sent = message.flags.contains(MessageFlags::SENT);
            let wrote = sent && message.to_list.value.iter().chain(&message.cc_list.value).chain(&message.bcc_list.value).any(|to| of_org(to.address.as_clear_text_str()));
            let mailed = !sent
                && of_org(message.sender.address.as_clear_text_str())
                && authenticated(message.flags, message.sender.is_proton, &message.label_ids);
            wrote || mailed
        })
    }

    /// Asks Proton for the person's history with `org`: two small searches, sent mail to it, then the newest page of
    /// mail from it before `time` (the newest, since a sender of many years may have mailed before its domain had a
    /// DMARC record, and its oldest mail then passed no check). Whether it is known, and for a no, how many earlier
    /// messages Proton gave. None when Proton could not answer.
    async fn ask_proton_knows(&self, org: &str, time: u64) -> Option<(bool, u32)> {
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
            return Some((true, 0));
        }

        let earlier = GetMessagesOptions {
            from: Some(org.to_owned()),
            auto_wildcard: Some(true),
            end: Some(time.saturating_sub(1)),
            desc: Some(true),
            page_size: 25,
            ..GetMessagesOptions::default()
        };
        let earlier = session.get_messages(earlier).await.ok()?;
        let from_org: Vec<_> = earlier.messages.iter().filter(|message| of_org(message.sender.address.as_clear_text_str())).collect();
        let known = from_org.iter().any(|message| {
            !message.label_ids.contains(&LabelId::spam())
                && authenticated(MessageFlags::from_bits_retain(message.flags.bits()), message.sender.is_proton, &message.label_ids)
        });
        Some((known, u32::try_from(from_org.len()).unwrap_or(u32::MAX)))
    }

    /// What Proton's image proxy answers for `address`, as it came: its content type and bytes, or the error's text.
    /// For `cera-dev`, to see what the proxy gives for a site's page or icon; never used by a window.
    #[doc(hidden)]
    pub async fn proxy_probe(&self, address: &str) -> Result<(Option<String>, Vec<u8>), String> {
        let url = url::Url::parse(address).map_err(|error| error.to_string())?;
        match self.context().session().proxy_img(&url, false).await {
            Ok(response) => Ok((response.content_type, response.image)),
            Err(error) => Err(format!("{error:?}")),
        }
    }

    /// A picture on the web, through Proton's image proxy: none when the site has none worth drawing, `Err` when
    /// Proton could not be reached.
    pub(crate) async fn through_proxy(&self, address: &str) -> Result<Option<Vec<u8>>, ()> {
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

    /// The known domain `domain` passes for, if any.
    fn like<'k>(domain: &str, known: impl IntoIterator<Item = &'k str>) -> Option<String> {
        lookalike(domain, known).map(|found| found.like)
    }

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
        assert!(crate::avatars::PROTON_DOMAINS.iter().all(|org| shared(org)), "every one of Proton's domains is shared");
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
        assert!(authenticated(MessageFlags::SENT, false, &[LabelId::all_sent()]), "the account's own, in Sent");
        assert!(authenticated(MessageFlags::SENT | MessageFlags::RECEIVED, false, &inbox), "the account's own, to itself");
        assert!(!authenticated(MessageFlags::DMARC_PASS | MessageFlags::PHISHING_AUTO, false, &inbox));
        assert!(!authenticated(MessageFlags::DMARC_PASS | MessageFlags::SPAM_MANUAL, false, &inbox));
        assert!(!authenticated(MessageFlags::DMARC_PASS, false, &[LabelId::spam()]));
    }

    #[test]
    fn a_lookalike_is_told_and_its_target_named() {
        let known = ["paypal.com", "github.com", "shop.dk", "gmail.com"];
        let looks = |domain: &str| like(domain, known);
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

    /// Each warning says why, in words a person reads beside the sender.
    #[test]
    fn a_lookalike_says_why() {
        let known = ["paypal.com"];
        let how = |domain: &str| lookalike(domain, known).map(|found| found.how);
        assert_eq!(how("paypa1.com"), Some(Likeness::Letters));
        assert_eq!(how("paypall.com"), Some(Likeness::OneCharacter));
        assert_eq!(how("pay-pal.com"), Some(Likeness::OneCharacter));
        assert_eq!(how("paypal-login.com"), Some(Likeness::Word("login".into())));
        assert_eq!(how("paypal.com.evil.net"), Some(Likeness::Embedded { actual: "evil.net".into() }));
        let words = |domain: &str| lookalike(domain, known).expect("a lookalike").words();
        assert_eq!(words("paypa1.com"), "This looks like paypal.com, but is not. Some of its letters only look the same.");
        assert_eq!(words("paypall.com"), "This looks like paypal.com, but is not. Its name differs by a single character.");
        assert_eq!(words("paypal-login.com"), "This looks like paypal.com, but is not. It adds “login” to the name.");
        assert_eq!(
            words("paypal.com.evil.net"),
            "This looks like paypal.com, but is not. Its address is at evil.net, with paypal.com written in front."
        );
    }

    /// The order of the known domains does not matter: a known domain is never a lookalike of another known one.
    #[test]
    fn a_known_domain_is_never_a_lookalike_whatever_the_order() {
        assert_eq!(like("paypal.com", ["paypai.com", "paypal.com"]), None);
        assert_eq!(like("paypal.com", ["paypal.com", "paypai.com"]), None);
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
        let looks = |domain: &str| like(domain, known);
        assert_eq!(looks("paypaal.com").as_deref(), Some("paypal.com"));
        assert_eq!(looks("pyapal.com").as_deref(), Some("paypal.com"));
        assert_eq!(looks("paypa1.com").as_deref(), Some("paypal.com"));
    }

    #[test]
    fn uppercase_lookalikes_are_read() {
        let known = ["paypal.com"];
        assert_eq!(like("PAYPA1.COM", known).as_deref(), Some("paypal.com"));
        assert_eq!(like("PAYPAL.COM", known), None);
    }

    #[test]
    fn unicode_confusables_are_read() {
        let greek = idna::domain_to_ascii("pαypal.com").expect("a domain");
        assert!(greek.starts_with("xn--"), "{greek}");
        assert_eq!(like(&greek, ["paypal.com"]).as_deref(), Some("paypal.com"));
    }

    #[test]
    fn subdomains_and_known_domains_are_not_lookalikes() {
        let known = ["example.com", "shop.dk", "paypal.com"];
        assert_eq!(like("mail.example.com", known), None);
        assert_eq!(like("MAIL.EXAMPLE.COM", known), None);
        assert_eq!(like("shop.dk", known), None);
        assert_eq!(like("mail.shop.dk", known), None);
    }
}
