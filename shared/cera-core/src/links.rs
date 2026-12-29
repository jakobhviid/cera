//! Links in a message (DESIGN.md, "The conversation", Links): a link opens in the person's browser at once, unless
//! there is a reason not to trust it, and then the window asks, saying the reason. Asking every time trains people
//! to click through the question, so it is asked only when it means something.

use std::sync::LazyLock;

use kuchikiki::traits::TendrilSink;
use regex::Regex;

use crate::senders::{Likeness, lookalike, org_domain};

/// Why a link is not opened without asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// The link's text names a site, and the link goes to another: "paypal.com" leading to `paypa1-login.net`.
    TextNamesOther { shown: String, actual: String },
    /// The link goes to a site that passes itself off as one the person knows, `like`, and how.
    Lookalike { like: String, actual: String, how: Likeness },
    /// The address hides where it goes: a name before an `@` (`https://paypal.com@example.net`), a bare network
    /// address, a site name mixing alphabets, or one in Cyrillic letters that all pass for Latin ones.
    Deceptive { actual: String },
    /// The link opens another app, not a web page (`tel:`, `sms:`, and the like).
    OtherApp { scheme: String },
    /// The message itself is suspect: Proton took it for phishing or spam, its sender's domain failed its check, or
    /// its sender passes itself off as another.
    SuspectMessage,
    /// No reason at all: the person chose to be asked before every link ("Ask Before Opening Links", Always).
    Asked,
}

impl Warning {
    /// The question's words, for the window's dialog.
    pub fn words(&self) -> String {
        match self {
            Self::TextNamesOther { shown, actual } => format!("The link says {shown} but goes to {actual}."),
            Self::Lookalike { like, actual, how } => {
                let reason = crate::senders::Lookalike { like: like.clone(), how: how.clone() }.reason();
                format!("The link goes to {actual}, which looks like {like} but is not. {reason}")
            }
            Self::Deceptive { actual } => format!("The link's address hides where it goes. It goes to {actual}."),
            Self::OtherApp { scheme } => format!("The link opens another app ({scheme})."),
            Self::SuspectMessage => "This message may not be from who it says.".to_owned(),
            Self::Asked => "You chose to be asked before any link opens.".to_owned(),
        }
    }
}

/// A link as a window compares it with what WebKit gives on a click: parsed and written again, so `HTTPS://A.com`
/// and `https://a.com/` are one.
pub fn normal(href: &str) -> String {
    url::Url::parse(href.trim()).map_or_else(|_| href.trim().to_owned(), |url| url.to_string())
}

/// Each link in a body's HTML, normalised ([`normal`]), with its visible text.
pub fn links_in(html: &str) -> Vec<(String, String)> {
    let document = kuchikiki::parse_html().one(html);
    let Ok(anchors) = document.select("a[href]") else { return Vec::new() };
    anchors
        .filter_map(|anchor| {
            let href = anchor.attributes.borrow().get("href")?.to_owned();
            let text = anchor.text_contents().split_whitespace().collect::<Vec<_>>().join(" ");
            Some((normal(&href), text))
        })
        .collect()
}

/// A text that is nothing but a web address or a site name: "paypal.com", "https://www.paypal.com/login".
static SITE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:https?://)?((?:[a-z0-9\p{L}-]+\.)+[a-z\p{L}]{2,})(?:[:/?#]\S*)?$").expect("the pattern")
});

/// Suffixes that are also common file extensions: a link's text of `README.md` or `build.sh` names a file, not a
/// site, unless it is written as an address (with `https://` or `www.`).
const FILE_LIKE: &[&str] = &["md", "mov", "py", "rs", "sh", "zip"];

/// The site a link's text names, as its organisation's domain in ASCII, if the text is nothing but a site's name or
/// address on a suffix of the public list (Thunderbird checks only text that is a whole address; a bare name is
/// checked here too, but not a file's name).
fn named_site(text: &str) -> Option<String> {
    let captures = SITE.captures(text.trim())?;
    let named = idna::domain_to_ascii(&captures[1]).ok()?;
    let org = org_domain(&named)?;
    let written_as_address = text.trim().to_ascii_lowercase().starts_with("http") || named.starts_with("www.");
    let suffix = org.rsplit('.').next().unwrap_or_default();
    (written_as_address || !FILE_LIKE.contains(&suffix)).then_some(org)
}

/// Why `href`, shown as `text`, is not to be opened without asking, if there is a reason. `known` are the
/// organisations' domains the person knows, or that have Proton's verified logo (`cera_core::senders`).
pub fn judge<'k>(href: &str, text: Option<&str>, known: impl IntoIterator<Item = &'k str>) -> Option<Warning> {
    let url = url::Url::parse(href.trim()).ok()?;
    match url.scheme() {
        "http" | "https" => {}
        // A new message, which the window writes itself.
        "mailto" => return None,
        other => return Some(Warning::OtherApp { scheme: other.to_owned() }),
    }
    let host = match url.host()? {
        url::Host::Domain(domain) => domain.trim_end_matches('.').to_ascii_lowercase(),
        url::Host::Ipv4(address) => return Some(Warning::Deceptive { actual: address.to_string() }),
        url::Host::Ipv6(address) => return Some(Warning::Deceptive { actual: address.to_string() }),
    };
    let shown_host = unicode(&host);
    if !url.username().is_empty() || url.password().is_some() || mixes_scripts(&host) {
        return Some(Warning::Deceptive { actual: shown_host });
    }
    let actual = org_domain(&host).unwrap_or_else(|| host.clone());
    if let Some(named) = text.and_then(named_site)
        && named != actual
    {
        return Some(Warning::TextNamesOther { shown: unicode(&named), actual: unicode(&actual) });
    }
    if let Some(found) = lookalike(&host, known) {
        return Some(Warning::Lookalike { like: found.like, actual: unicode(&actual), how: found.how });
    }
    whole_script_lookalike(&host).then_some(Warning::Deceptive { actual: shown_host })
}

/// What a clicked link does ([`opening`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// It opens at once.
    Open,
    /// The window asks first, saying why.
    Ask(Warning),
    /// It is not opened: Cera cannot read its address, so it cannot say where it goes, nor check it. The window says
    /// so, with Copy Link.
    Refuse,
}

/// What a link clicked does: refused when its address cannot be read; else it asks with the reason found for it
/// (`found`, from [`judge`] and the message), else, where the person chose to be asked always (`asking`), with
/// [`Warning::Asked`] for a web link; else it opens. A `mailto:` link never asks: it opens Cera's own composer.
pub fn opening(href: &str, found: Option<Warning>, asking: crate::preferences::AskLinks) -> Opening {
    let Ok(url) = url::Url::parse(href.trim()) else { return Opening::Refuse };
    if let Some(found) = found {
        return Opening::Ask(found);
    }
    let web = matches!(url.scheme(), "http" | "https");
    if asking == crate::preferences::AskLinks::Always && web { Opening::Ask(Warning::Asked) } else { Opening::Open }
}

/// The warning for a link clicked at `clicked`, as the web view gives its address, among a body's `warnings` (keyed
/// by [`normal`] from the anchors' own `href`s). The web view writes an address in its own form, which may differ
/// from the parsed anchor's (percent-encoding, a fragment, a host in Unicode or `xn--`), so the two are matched by the
/// parsed address on both sides: exactly, then by the same address decoded, and last, for the warnings that hang on
/// the site alone or on the link's text (another site named, a lookalike), by its host. A link not found is judged on
/// its own address by the caller.
pub fn warning_for(clicked: &str, warnings: &[(String, Warning)]) -> Option<Warning> {
    let exact = normal(clicked);
    if let Some((_, warning)) = warnings.iter().find(|(href, _)| *href == exact) {
        return Some(warning.clone());
    }
    let key = decoded(clicked)?;
    if let Some((_, warning)) = warnings.iter().find(|(href, _)| decoded(href).as_deref() == Some(key.as_str())) {
        return Some(warning.clone());
    }
    let host = host_of(clicked)?;
    warnings
        .iter()
        .find(|(href, warning)| {
            matches!(warning, Warning::TextNamesOther { .. } | Warning::Lookalike { .. })
                && host_of(href).as_deref() == Some(host.as_str())
        })
        .map(|(_, warning)| warning.clone())
}

/// An address parsed, with no fragment and every percent-encoding decoded, as two forms of one address compare.
fn decoded(href: &str) -> Option<String> {
    let mut url = url::Url::parse(href.trim()).ok()?;
    url.set_fragment(None);
    Some(percent_encoding::percent_decode_str(url.as_str()).decode_utf8_lossy().into_owned())
}

/// An address's host in ASCII, lower case, with no trailing dot.
fn host_of(href: &str) -> Option<String> {
    let url = url::Url::parse(href.trim()).ok()?;
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// What a link at `href` in a message warns of, as a click on it is judged: the body's warning for it
/// ([`warning_for`]), else what its address says alone ([`judge`] with no text), else the message being suspect.
pub fn found(href: &str, warnings: &[(String, Warning)], suspect: bool) -> Option<Warning> {
    warning_for(href, warnings)
        .or_else(|| judge(href, None, std::iter::empty::<&str>()))
        .or_else(|| suspect.then_some(Warning::SuspectMessage))
}

/// Whether opening the link at `href` asks first ([`opening`] of what is [`found`]): what Go To's row says before
/// Enter is pressed, so it reads "Open Link…" exactly where Enter will ask. A `mailto:` link never asks: it writes a
/// message in Cera's own composer.
pub fn asks(href: &str, warnings: &[(String, Warning)], suspect: bool, asking: crate::preferences::AskLinks) -> bool {
    if is_mailto(href) {
        return false;
    }
    matches!(opening(href, found(href, warnings, suspect), asking), Opening::Ask(_))
}

/// Whether `href` is a `mailto:` link, which Cera's composer opens.
pub fn is_mailto(href: &str) -> bool {
    href.trim().get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
}

/// The address as the link's question shows it, split around its host so the host is bolded where it stands and
/// nowhere else (in `https://evil.net.example@evil.net/` the host is the last `evil.net`, not the first): the address
/// as Cera reads it, parsed and written again, before the host, the host, and after it. The host is in its own
/// letters where they are honest, in `xn--` where they mix scripts or pass for Latin ones. None for an address with
/// no host (`tel:`) or that cannot be read.
pub fn address_parts(href: &str) -> Option<(String, String, String)> {
    let url = url::Url::parse(href.trim()).ok()?;
    let ascii = url.host_str().filter(|host| !host.is_empty())?;
    let start = url[..url::Position::BeforeHost].len();
    let end = url[..url::Position::AfterHost].len();
    let shown = match url.host() {
        Some(url::Host::Domain(domain)) if !mixes_scripts(domain) && !whole_script_lookalike(domain) => unicode(domain),
        _ => ascii.to_owned(),
    };
    let written = url.as_str();
    Some((written[..start].to_owned(), shown, written[end..].to_owned()))
}

/// A domain as people read it: `xn--` labels in their own letters.
fn unicode(domain: &str) -> String {
    idna::domain_to_unicode(domain).0
}

/// The scripts a domain's letters are told apart by, by their Unicode blocks: enough for UTS #39's mixed-script
/// test, which needs to know only whether two letters are of one script.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
    Armenian,
    Cherokee,
    Han,
    Kana,
    Hangul,
    Bopomofo,
    /// Another script, told by its block of 128 code points.
    Other(u32),
}

/// The script of a letter, or None for one of no script (digits, the hyphen, marks that go with any letter).
fn script(c: char) -> Option<Script> {
    let code = c as u32;
    Some(match code {
        _ if c.is_ascii_alphabetic() => Script::Latin,
        _ if c.is_ascii() => return None,
        0x00C0..=0x024F | 0x1E00..=0x1EFF | 0x2C60..=0x2C7F | 0xA720..=0xA7FF | 0xAB30..=0xAB6F => Script::Latin,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F => return None,
        0x0370..=0x03FF | 0x1F00..=0x1FFF => Script::Greek,
        0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => Script::Cyrillic,
        0x0530..=0x058F | 0xFB13..=0xFB17 => Script::Armenian,
        0x13A0..=0x13FF | 0xAB70..=0xABBF => Script::Cherokee,
        0x2E80..=0x2FDF | 0x3005..=0x3007 | 0x3021..=0x3029 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
        | 0x20000..=0x3FFFF => Script::Han,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Script::Kana,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Script::Hangul,
        0x3100..=0x312F | 0x31A0..=0x31BF => Script::Bopomofo,
        _ => Script::Other(code >> 7),
    })
}

/// Whether a label of `domain` mixes scripts beyond what UTS #39's "highly restrictive" level allows, as Chromium
/// and Firefox hold a domain's labels to before they show them in their own letters: one script, or Latin with
/// Chinese, Japanese or Korean writing (Han with Kana, Han with Bopomofo, Han with Hangul). So `pаypal` with a
/// Cyrillic а, or `gօogle` with an Armenian օ, mixes; `bücher` and Latin with Chinese do not.
fn mixes_scripts(domain: &str) -> bool {
    use Script::{Bopomofo, Han, Hangul, Kana, Latin};
    unicode(domain).split('.').any(|label| {
        let mut seen: Vec<Script> = Vec::new();
        for found in label.chars().filter_map(script) {
            if !seen.contains(&found) {
                seen.push(found);
            }
        }
        let allowed = |set: &[Script]| seen.iter().all(|found| set.contains(found));
        seen.len() > 1 && !allowed(&[Latin, Han, Kana]) && !allowed(&[Latin, Han, Bopomofo]) && !allowed(&[Latin, Han, Hangul])
    })
}

/// The Cyrillic letters that pass for Latin ones (Chromium's `cyrillic_letters_latin_alike_`, in
/// `idn_spoof_checker.cc`).
const CYRILLIC_LIKE_LATIN: &str = "асԁеһіјӏорԛѕԝхуъьҽпгѵѡ";

/// The suffixes under which a Cyrillic name is at home (Chromium's and Firefox's list, besides any suffix in
/// Cyrillic letters).
const CYRILLIC_SUFFIXES: &[&str] = &["bg", "by", "kz", "ru", "su", "ua", "uz"];

/// Whether a label of `domain` is written wholly in Cyrillic letters that pass for Latin ones, under a suffix that is
/// not Cyrillic (`аррӏе.com`): UTS #39's whole-script confusable, which Chromium and Firefox show as `xn--` for that
/// reason.
fn whole_script_lookalike(domain: &str) -> bool {
    let shown = unicode(domain);
    let Some((labels, suffix)) = shown.rsplit_once('.') else { return false };
    if CYRILLIC_SUFFIXES.contains(&suffix) || suffix.chars().any(|c| script(c) == Some(Script::Cyrillic)) {
        return false;
    }
    labels.split('.').any(|label| {
        let letters: Vec<char> = label.chars().filter(|c| script(*c).is_some()).collect();
        !letters.is_empty() && letters.iter().all(|c| CYRILLIC_LIKE_LATIN.contains(*c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 2] = ["paypal.com", "shop.dk"];

    fn judged(href: &str, text: Option<&str>) -> Option<Warning> {
        judge(href, text, KNOWN)
    }

    #[test]
    fn an_ordinary_link_opens_at_once() {
        assert_eq!(judged("https://www.shop.dk/offers", Some("See the offers")), None);
        assert_eq!(judged("https://news.example.org/a", Some("Read more")), None);
        assert_eq!(judged("https://www.shop.dk/", Some("www.shop.dk")), None, "the text names the same site");
        assert_eq!(judged("https://mail.shop.dk/x", Some("https://shop.dk")), None, "the same organisation");
        assert_eq!(judged("mailto:ann@shop.dk", Some("Write to Ann")), None);
    }

    #[test]
    fn a_link_whose_text_names_another_site_asks() {
        assert_eq!(
            judged("https://paypa1-login.net/x", Some("paypal.com")),
            Some(Warning::TextNamesOther { shown: "paypal.com".into(), actual: "paypa1-login.net".into() })
        );
        assert_eq!(
            judged("https://tracker.example.net/c?u=1", Some("https://www.shop.dk/order")),
            Some(Warning::TextNamesOther { shown: "shop.dk".into(), actual: "example.net".into() })
        );
    }

    #[test]
    fn deceptive_addresses_ask() {
        assert!(matches!(judged("https://paypal.com@example.net/", None), Some(Warning::Deceptive { .. })));
        assert!(matches!(judged("http://192.0.2.7/login", None), Some(Warning::Deceptive { .. })));
        let cyrillic = idna::domain_to_ascii("p\u{430}ypal.com").expect("a domain");
        assert_eq!(judged(&format!("https://{cyrillic}/"), None), Some(Warning::Deceptive { actual: "p\u{430}ypal.com".into() }));
        assert_eq!(judged("tel:+4512345678", None), Some(Warning::OtherApp { scheme: "tel".into() }));
    }

    #[test]
    fn a_lookalike_of_a_known_site_asks() {
        assert_eq!(
            judged("https://paypal-support.com/", Some("Log in")),
            Some(Warning::Lookalike {
                like: "paypal.com".into(),
                actual: "paypal-support.com".into(),
                how: Likeness::Word("support".into())
            })
        );
    }

    /// Always asks before every web link, saying it was the person's choice; a reason found comes first, and a
    /// `mailto:` link never asks.
    #[test]
    fn asking_always_asks_before_every_web_link() {
        use crate::preferences::AskLinks;
        let reason = Warning::OtherApp { scheme: "tel".into() };
        assert_eq!(opening("https://shop.dk/", None, AskLinks::OnlyWhenSuspicious), Opening::Open);
        assert_eq!(opening("https://shop.dk/", None, AskLinks::Always), Opening::Ask(Warning::Asked));
        assert_eq!(opening("tel:+45", Some(reason.clone()), AskLinks::Always), Opening::Ask(reason.clone()));
        assert_eq!(opening("tel:+45", Some(reason.clone()), AskLinks::OnlyWhenSuspicious), Opening::Ask(reason));
        assert_eq!(opening("mailto:ann@shop.dk", None, AskLinks::Always), Opening::Open);
        assert!(Warning::Asked.words().contains("chose"));
    }

    /// A link whose address cannot be read has no reason found for it (`judge` cannot read it either), and is never
    /// opened silently: it is refused, whatever the setting.
    #[test]
    fn a_link_whose_address_cannot_be_read_is_refused() {
        use crate::preferences::AskLinks;
        for unreadable in ["", "not a link", "//shop.dk/x", "https://", "https://exa mple.com/", "https://[::1/"] {
            assert_eq!(judge(unreadable, None, KNOWN), None, "{unreadable:?}");
            assert_eq!(opening(unreadable, None, AskLinks::OnlyWhenSuspicious), Opening::Refuse, "{unreadable:?}");
            assert_eq!(opening(unreadable, None, AskLinks::Always), Opening::Refuse, "{unreadable:?}");
        }
    }

    #[test]
    fn links_are_read_with_their_text() {
        let html = r#"<p>Hi <a href="HTTPS://Shop.dk">the <b>shop</b></a> and <a name="x">no link</a></p>"#;
        assert_eq!(links_in(html), [("https://shop.dk/".to_owned(), "the shop".to_owned())]);
        assert_eq!(normal("https://shop.dk"), "https://shop.dk/");
    }

    #[test]
    fn shown_text_is_compared_with_the_target_domain() {
        assert_eq!(
            judged("https://shop.dk/order", Some("https://paypal.com/login")),
            Some(Warning::TextNamesOther {
                shown: "paypal.com".into(),
                actual: "shop.dk".into(),
            })
        );
        assert_eq!(judged("https://www.shop.dk/", Some("shop.dk")), None);
        assert_eq!(judged("https://shop.dk/", Some("www.shop.dk")), None);
        assert_eq!(judged("https://shop.dk/", Some("Click here")), None);
    }

    #[test]
    fn schemes_hosts_and_always_ask_are_normalised() {
        use crate::preferences::AskLinks;
        assert_eq!(normal("HTTPS://SHOP.DK"), "https://shop.dk/");
        assert_eq!(judged("HTTPS://SHOP.DK/", Some("SHOP.DK")), None);
        assert_eq!(judged("MAILTO:ann@shop.dk", None), None);
        assert_eq!(
            judged("TEL:+4512345678", None),
            Some(Warning::OtherApp { scheme: "tel".into() })
        );
        assert_eq!(opening("HTTPS://SHOP.DK/", None, AskLinks::Always), Opening::Ask(Warning::Asked));
        assert_eq!(opening("MAILTO:ann@shop.dk", None, AskLinks::Always), Opening::Open);
    }

    #[test]
    fn userinfo_is_deceptive_even_when_the_host_is_plain() {
        assert_eq!(
            judged("https://bank.com@evil.example", None),
            Some(Warning::Deceptive { actual: "evil.example".into() })
        );
    }

    #[test]
    fn punycode_idn_targets_are_normalised() {
        let idn = idna::domain_to_ascii("bücher.de").expect("a domain");
        assert_eq!(judged(&format!("https://{idn}/"), None), None);
        let cyrillic = idna::domain_to_ascii("p\u{430}ypal.com").expect("a domain");
        assert_eq!(
            judged(&format!("HTTPS://{cyrillic}/"), None),
            Some(Warning::Deceptive { actual: "p\u{430}ypal.com".into() })
        );
    }

    /// The web view's form of a clicked address finds the anchor's warning: percent-encoding, a fragment, the case of
    /// the host and a host in Unicode are one address; a link to the same site found by its host only for a warning
    /// that hangs on the site or the text, never one of another site.
    #[test]
    fn a_clicked_address_finds_its_warning_in_another_form() {
        let other = Warning::TextNamesOther { shown: "paypal.com".into(), actual: "paypa1-login.net".into() };
        let warnings = [(normal("https://paypa1-login.net/a~b?x=1"), other.clone())];
        assert_eq!(warning_for("https://paypa1-login.net/a~b?x=1", &warnings), Some(other.clone()));
        assert_eq!(warning_for("https://PAYPA1-LOGIN.net/a%7Eb?x=1#top", &warnings), Some(other.clone()));
        assert_eq!(warning_for("https://paypa1-login.net/elsewhere", &warnings), Some(other.clone()), "the same site");
        assert_eq!(warning_for("https://shop.dk/a~b?x=1", &warnings), None);
        let idn = idna::domain_to_ascii("bücher.de").expect("a domain");
        let named = Warning::TextNamesOther { shown: "shop.dk".into(), actual: "bücher.de".into() };
        let warnings = [(normal(&format!("https://{idn}/k")), named.clone())];
        assert_eq!(warning_for("https://bücher.de/k", &warnings), Some(named));
        let deceptive = [(normal("https://bank.com@evil.example/"), Warning::Deceptive { actual: "evil.example".into() })];
        assert_eq!(warning_for("https://evil.example/other", &deceptive), None, "judged on its own address instead");
    }

    /// What Go To's row says matches what Enter does: it asks for a warning found, a suspect message, or Always.
    #[test]
    fn a_link_asks_exactly_where_opening_it_would() {
        use crate::preferences::AskLinks::{Always, OnlyWhenSuspicious};
        let other = Warning::TextNamesOther { shown: "paypal.com".into(), actual: "paypa1-login.net".into() };
        let warnings = [(normal("https://paypa1-login.net/x"), other)];
        assert!(asks("https://paypa1-login.net/x", &warnings, false, OnlyWhenSuspicious));
        assert!(!asks("https://shop.dk/", &warnings, false, OnlyWhenSuspicious));
        assert!(asks("https://shop.dk/", &warnings, false, Always));
        assert!(asks("https://shop.dk/", &[], true, OnlyWhenSuspicious));
        assert!(asks("https://paypal.com@example.net/", &[], false, OnlyWhenSuspicious));
        assert!(!asks("mailto:ann@shop.dk", &[], true, Always), "a mail link writes, never asks");
        assert_eq!(found("https://shop.dk/", &[], true), Some(Warning::SuspectMessage));
    }

    /// The host is split out where it stands, not where its name first appears; honest letters shown as they are,
    /// deceptive ones in `xn--`.
    #[test]
    fn the_question_bolds_the_host_where_it_stands() {
        assert_eq!(
            address_parts("https://evil.net.example@evil.net/login"),
            Some(("https://evil.net.example@".into(), "evil.net".into(), "/login".into()))
        );
        assert_eq!(
            address_parts("HTTPS://Shop.DK:8443/a?b=c"),
            Some(("https://".into(), "shop.dk".into(), ":8443/a?b=c".into()))
        );
        let idn = idna::domain_to_ascii("bücher.de").expect("a domain");
        assert_eq!(address_parts(&format!("https://{idn}/")), Some(("https://".into(), "bücher.de".into(), "/".into())));
        let cyrillic = idna::domain_to_ascii("p\u{430}ypal.com").expect("a domain");
        assert_eq!(address_parts(&format!("https://{cyrillic}/")).map(|parts| parts.1), Some(cyrillic));
        assert_eq!(address_parts("tel:+4512345678"), None);
        assert_eq!(address_parts("not a link"), None);
    }

    #[test]
    fn the_same_idn_shown_in_unicode_does_not_ask() {
        let idn = idna::domain_to_ascii("bücher.de").expect("a domain");
        assert_eq!(judged(&format!("https://{idn}/"), Some("bücher.de")), None);
    }
}
