//! Links in a message (DESIGN.md, "The conversation", Links): a link opens in the person's browser at once, unless
//! there is a reason not to trust it, and then the window asks, saying the reason. Asking every time trains people
//! to click through the question, so it is asked only when it means something.

use std::sync::LazyLock;

use kuchikiki::traits::TendrilSink;
use regex::Regex;

use crate::senders::{lookalike, org_domain};

/// Why a link is not opened without asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// The link's text names a site, and the link goes to another: "paypal.com" leading to `paypa1-login.net`.
    TextNamesOther { shown: String, actual: String },
    /// The link goes to a site that passes itself off as one the person knows.
    Lookalike { like: String, actual: String },
    /// The address hides where it goes: a name before an `@` (`https://paypal.com@example.net`), a bare network
    /// address, or a site name mixing alphabets.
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
            Self::Lookalike { like, actual } => format!("The link goes to {actual}, which looks like {like} but is not."),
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
    if !url.username().is_empty() || url.password().is_some() || mixes_alphabets(&host) {
        return Some(Warning::Deceptive { actual: shown_host });
    }
    let actual = org_domain(&host).unwrap_or_else(|| host.clone());
    if let Some(text) = text
        && let Some(captures) = SITE.captures(text.trim())
        && let Ok(named) = idna::domain_to_ascii(&captures[1])
    {
        let named_org = org_domain(&named).unwrap_or_else(|| named.clone());
        if named_org != actual {
            return Some(Warning::TextNamesOther { shown: unicode(&named_org), actual: unicode(&actual) });
        }
    }
    lookalike(&host, known).map(|like| Warning::Lookalike { like, actual: unicode(&actual) })
}

/// What a link clicked asks before it opens, if anything: the reason found for it (`found`, from [`judge`] and the
/// message), else, where the person chose to be asked always (`asking`), [`Warning::Asked`] for a web link. A
/// `mailto:` link never asks: it opens Cera's own composer.
pub fn asks(href: &str, found: Option<Warning>, asking: crate::preferences::AskLinks) -> Option<Warning> {
    if found.is_some() {
        return found;
    }
    let web = url::Url::parse(href.trim()).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
    (asking == crate::preferences::AskLinks::Always && web).then_some(Warning::Asked)
}

/// A domain as people read it: `xn--` labels in their own letters.
fn unicode(domain: &str) -> String {
    idna::domain_to_unicode(domain).0
}

/// Whether a label of `domain` mixes Latin letters with Cyrillic or Greek ones, as `pаypal` with a Cyrillic а.
fn mixes_alphabets(domain: &str) -> bool {
    unicode(domain).split('.').any(|label| {
        let latin = label.chars().any(|c| c.is_ascii_alphabetic());
        // Greek (U+0370 on) and Cyrillic (to U+052F).
        let other = label.chars().any(|c| matches!(c as u32, 0x0370..=0x052F));
        latin && other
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
            Some(Warning::Lookalike { like: "paypal.com".into(), actual: "paypal-support.com".into() })
        );
    }

    /// Always asks before every web link, saying it was the person's choice; a reason found comes first, and a
    /// `mailto:` link never asks.
    #[test]
    fn asking_always_asks_before_every_web_link() {
        use crate::preferences::AskLinks;
        let reason = Warning::OtherApp { scheme: "tel".into() };
        assert_eq!(asks("https://shop.dk/", None, AskLinks::OnlyWhenSuspicious), None);
        assert_eq!(asks("https://shop.dk/", None, AskLinks::Always), Some(Warning::Asked));
        assert_eq!(asks("tel:+45", Some(reason.clone()), AskLinks::Always), Some(reason.clone()));
        assert_eq!(asks("tel:+45", Some(reason.clone()), AskLinks::OnlyWhenSuspicious), Some(reason));
        assert_eq!(asks("mailto:ann@shop.dk", None, AskLinks::Always), None);
        assert!(Warning::Asked.words().contains("chose"));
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
        assert_eq!(asks("HTTPS://SHOP.DK/", None, AskLinks::Always), Some(Warning::Asked));
        assert_eq!(asks("MAILTO:ann@shop.dk", None, AskLinks::Always), None);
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

    #[test]
    fn the_same_idn_shown_in_unicode_does_not_ask() {
        let idn = idna::domain_to_ascii("bücher.de").expect("a domain");
        assert_eq!(judged(&format!("https://{idn}/"), Some("bücher.de")), None);
    }
}
