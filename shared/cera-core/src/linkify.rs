//! Addresses written out in a body's text made links, as Proton's web app makes them (DESIGN.md, "Links"): a
//! `https:` address and an email address, never a bare site name (`example.com` stays text), nor `http:` or `ftp:`,
//! which Proton leaves as text on purpose. Cera does this to the body before Proton's transformer reads it, as the web
//! app does before its own link pass (`transformRawLinks` runs before `transformLinks`), so a new link is cleaned of
//! trackers and given `noreferrer` with the rest, and its warnings, lookalike checks and Go To rows come as any link's
//! (`bodies`, `links`).
//!
//! Ported from Proton's web apps (WebClients, GPL-3.0, Copyright (c) Proton AG):
//! `packages/mail-renderer/src/helpers/transforms/transformRawLinks.ts` (the text of an HTML body, never inside `a`,
//! `script`, `style`, `code`, `pre`, `textarea` or `noscript`, worked on as the document's text, never by replacing
//! the HTML), `packages/shared/lib/mail/linkifyInstance.ts` (linkify-it with `cloud` and `team` added to its suffixes,
//! no bare site names, `http:` and `ftp:` left out), `packages/shared/lib/mail/transformLinkify.ts` (a plain-text body,
//! linked before it is made a page; everything escaped, as an address may hold a quote) and their tests,
//! `packages/shared/tests/mail/transformLinkify.spec.ts`.
//!
//! The matching is the `linkify` crate's (MIT or Apache-2.0) in place of linkify-it (MIT, Copyright (c) 2015 Vitaly
//! Puzrin), held to linkify-it's rules where the two differ in what they find (its suffix list for emails, what may
//! stand before an address, a non-breaking space ending one). Where they still differ, the crate ends an address
//! sooner: at a quote (`https://host/"x"` links `https://host/`, where linkify-it takes in a pair of quotes), and
//! before a closing `:`, `*`, `|` or backtick; it does not link a one-letter or numeric suffix (`https://a.b`), an
//! address with no scheme but `//`, or an email address whose name has two dots in a row or starts with one. The tests
//! below hold each.

use std::ops::Range;
use std::sync::LazyLock;

use html5ever::{QualName, local_name, namespace_url, ns};
use kuchikiki::NodeRef;
use kuchikiki::traits::TendrilSink;
use linkify::{LinkFinder, LinkKind};
use regex::Regex;

/// An address found in a text: where it is, in bytes, and where its link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub range: Range<usize>,
    pub href: String,
}

/// The elements whose text is never made links (`transformRawLinks.ts`, `SKIP_ANCESTORS`): a link inside a link, and
/// text meant to be shown as it is written.
const SKIPPED: &[&str] = &["a", "script", "style", "code", "pre", "textarea", "noscript"];

/// linkify-it's suffixes, which an email address must end in (`tlds_default`), with Proton's `cloud` and `team`
/// (`CUSTOM_TLDS`); two-letter ones and `xn--` ones are told apart below, as linkify-it tells them.
const SUFFIXES: &[&str] = &[
    "biz", "com", "edu", "gov", "net", "org", "pro", "web", "xxx", "aero", "asia", "coop", "info", "museum", "name",
    "shop", "рф", "cloud", "team",
];

/// linkify-it's two-letter suffixes (`tlds_2ch_src_re`).
static TWO_LETTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "^(?:a[cdefgilmnoqrstuwxz]|b[abdefghijmnorstvwyz]|c[acdfghiklmnoruvwxyz]|d[ejkmoz]|e[cegrstu]|f[ijkmor]|\
         g[abdefghilmnpqrstuwy]|h[kmnrtu]|i[delmnoqrst]|j[emop]|k[eghimnprwyz]|l[abcikrstuvy]|\
         m[acdeghklmnopqrstuvwxyz]|n[acefgilopruz]|om|p[aefghklmnrstwy]|qa|r[eosuw]|s[abcdeghijklmnortuvxyz]|\
         t[cdfghjklmnortvwz]|u[agksyz]|v[aceginu]|w[fs]|y[et]|z[amw])$",
    )
    .expect("the pattern")
});

/// A space, a punctuation mark or a control character (linkify-it's `src_ZPCc`).
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{Z}\p{P}\p{Cc}]$").expect("the pattern"));

/// A space or a control character (linkify-it's `src_ZCc`).
static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{Z}\p{Cc}]$").expect("the pattern"));

fn is(pattern: &Regex, c: char) -> bool {
    pattern.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Whether `before`, the letter before an address with a scheme, lets it start there (linkify-it's `schema_search`):
/// the start of the text, `<`, `>` or `｜`, or a space, punctuation or control character other than `_`. So
/// `xhttps://` and `_https://` are no address.
fn scheme_may_follow(before: Option<char>) -> bool {
    before.is_none_or(|c| matches!(c, '<' | '>' | '\u{ff5c}') || (c != '_' && is(&SEPARATOR, c)))
}

/// Whether `before` lets an email address with no `mailto:` start there (linkify-it's `tpl_email_fuzzy`).
fn email_may_follow(before: Option<char>) -> bool {
    before.is_none_or(|c| matches!(c, '<' | '>' | '\u{ff5c}' | '"' | '(') || is(&SPACE, c))
}

/// Whether an email address's domain ends in a suffix linkify-it knows.
fn known_suffix(domain: &str) -> bool {
    let suffix = domain.rsplit('.').next().unwrap_or_default().to_lowercase();
    SUFFIXES.contains(&suffix.as_str()) || TWO_LETTER.is_match(&suffix) || suffix.starts_with("xn--")
}

/// Whether an email address's name is one linkify-it reads (`src_email_name`): ASCII letters, digits and
/// `-;:&=+$,._`, and `"` after the first, 64 at most.
fn known_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-;:&=+$,._".contains(c);
    name.len() <= 64
        && name.chars().next().is_some_and(allowed)
        && name.chars().all(|c| allowed(c) || c == '"')
}

/// The `https:` and email addresses written in `text`, as Proton's web app finds them.
pub fn find(text: &str) -> Vec<Found> {
    // The crate ends an address only at ASCII white space; linkify-it at any space (a non-breaking one is common in
    // HTML). Each other space is read as as many plain ones as its bytes, so every place stays where it is.
    let masked: String =
        text.chars().map(|c| if c.is_whitespace() && !c.is_ascii() { " ".repeat(c.len_utf8()) } else { c.to_string() }).collect();
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url, LinkKind::Email]);
    let before = |at: usize| text[..at].chars().next_back();
    finder
        .links(&masked)
        .filter_map(|link| {
            let (start, end) = (link.start(), link.end());
            let written = &text[start..end];
            match link.kind() {
                LinkKind::Url => {
                    let scheme = written.split("://").next().unwrap_or_default();
                    (scheme.eq_ignore_ascii_case("https") && scheme_may_follow(before(start)))
                        .then(|| Found { range: start..end, href: written.to_owned() })
                }
                LinkKind::Email => {
                    let (name, domain) = written.rsplit_once('@')?;
                    let scheme = start.checked_sub("mailto:".len()).filter(|&at| {
                        text.get(at..start).is_some_and(|it| it.eq_ignore_ascii_case("mailto:"))
                    });
                    if let Some(at) = scheme {
                        // Written as a `mailto:` address: no suffix asked of it, and the scheme is in the link.
                        return scheme_may_follow(before(at))
                            .then(|| Found { range: at..end, href: text[at..end].to_owned() });
                    }
                    (known_name(name) && known_suffix(domain) && email_may_follow(before(start)))
                        .then(|| Found { range: start..end, href: format!("mailto:{written}") })
                }
                _ => None,
            }
        })
        .collect()
}

/// An HTML `a` element linking to `href`, showing `text`.
fn anchor(href: &str, text: &str) -> NodeRef {
    let link = NodeRef::new_element(QualName::new(None, ns!(html), local_name!("a")), Vec::new());
    if let Some(element) = link.as_element() {
        element.attributes.borrow_mut().insert("href", href.to_owned());
    }
    link.append(NodeRef::new_text(text));
    link
}

/// Makes the addresses in the text under `root` links, but in the elements skipped (`SKIPPED`); whether any was.
fn link_text(root: &NodeRef) -> bool {
    let texts: Vec<NodeRef> = root
        .descendants()
        .filter(|node| node.as_text().is_some())
        .filter(|node| {
            !node.ancestors().take_while(|ancestor| ancestor != root).any(|ancestor| {
                ancestor.as_element().is_some_and(|element| SKIPPED.contains(&&*element.name.local))
            })
        })
        .collect();
    let mut changed = false;
    for node in texts {
        let Some(content) = node.as_text().map(|text| text.borrow().clone()) else { continue };
        let found = find(&content);
        if found.is_empty() {
            continue;
        }
        let mut cursor = 0;
        for address in found {
            if cursor < address.range.start {
                node.insert_before(NodeRef::new_text(&content[cursor..address.range.start]));
            }
            node.insert_before(anchor(&address.href, &content[address.range.clone()]));
            cursor = address.range.end;
        }
        if cursor < content.len() {
            node.insert_before(NodeRef::new_text(&content[cursor..]));
        }
        node.detach();
        changed = true;
    }
    changed
}

/// An HTML body with the addresses written in its text made links; `html` as it is when it has none.
pub fn in_html(html: &str) -> String {
    let document = kuchikiki::parse_html().one(html);
    let Ok(body) = document.select_first("body") else { return html.to_owned() };
    if link_text(body.as_node()) { document.to_string() } else { html.to_owned() }
}

/// A plain-text body as the page Proton's transformer makes of one (`keep_spaces_and_escape_gt_and_lt`: in a `pre`,
/// a line break a `<br>`, a run of spaces kept with non-breaking ones), with its written addresses made links, as the
/// web app links a plain-text body before showing it (`transformLinkify`). It is given to the transformer as HTML: its
/// own plain-text pass (`insert_links`) writes each word of a line with an address back into HTML unread, so
/// `<img src=…>` written in a plain-text mail beside an address became a picture, and it links `http:` and keeps a
/// sentence's full stop in the link. Here every letter of the text stays text, `&` too, which the SDK's page leaves
/// as it is (`&copy` showed as ©).
pub fn plain_text_page(text: &str) -> String {
    let mut page = String::with_capacity(text.len() + text.len() / 8 + 16);
    page.push_str("<pre>");
    let mut space_before = false;
    for c in text.chars() {
        match c {
            ' ' if space_before => page.push_str("&nbsp;"),
            ' ' => page.push(' '),
            '\n' => page.push_str("<br>"),
            '<' => page.push_str("&lt;"),
            '>' => page.push_str("&gt;"),
            '&' => page.push_str("&amp;"),
            other => page.push(other),
        }
        space_before = c == ' ';
    }
    page.push_str("</pre>");
    let document = kuchikiki::parse_html().one(page.as_str());
    let Ok(pre) = document.select_first("pre") else { return page };
    link_text(pre.as_node());
    document.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `find` links in `text`: the text of each link.
    fn linked(text: &str) -> Vec<&str> {
        find(text).into_iter().map(|found| &text[found.range]).collect()
    }

    fn hrefs(text: &str) -> Vec<String> {
        find(text).into_iter().map(|found| found.href).collect()
    }

    /// Proton's own cases (`transformLinkify.spec.ts`): a `https:` address and an email address, on the usual
    /// suffixes and Proton's `cloud` and `team`.
    #[test]
    fn protons_cases_are_linked_as_protons_app_links_them() {
        for suffix in ["com", "me", "cloud", "team"] {
            let site = format!("Hello, please visit https://www.proton.{suffix}");
            assert_eq!(hrefs(&site), [format!("https://www.proton.{suffix}")]);
            let mail = format!("Send me an email at: fake.name@proton.{suffix}");
            assert_eq!(hrefs(&mail), [format!("mailto:fake.name@proton.{suffix}")]);
            assert_eq!(linked(&mail), [format!("fake.name@proton.{suffix}")]);
        }
        assert_eq!(hrefs("https://example.com/?a=1&b=2"), ["https://example.com/?a=1&b=2"]);
        assert!(find("visit http://insecure.test today").is_empty(), "http: stays text");
        assert!(find("fetch ftp://files.test now").is_empty(), "ftp: stays text");
    }

    /// Cases where the crate and linkify-it (as Proton sets it up) find the same, checked against linkify-it 5.0.5.
    #[test]
    fn written_addresses_are_found_as_linkify_it_finds_them() {
        let same: &[(&str, &[&str])] = &[
            ("See https://youtube.com/post/Ugkx123?si=xyz for it.", &["https://youtube.com/post/Ugkx123?si=xyz"]),
            ("A bare example.com stays text, and www.example.com too.", &[]),
            ("Ending a sentence: https://proton.me.", &["https://proton.me"]),
            ("In brackets (https://proton.me/mail) here.", &["https://proton.me/mail"]),
            ("Wiki https://en.wikipedia.org/wiki/Rust_(language) link", &["https://en.wikipedia.org/wiki/Rust_(language)"]),
            ("(https://en.wikipedia.org/wiki/Rust_(language))", &["https://en.wikipedia.org/wiki/Rust_(language)"]),
            ("Comma https://proton.me/a, then", &["https://proton.me/a"]),
            ("Question https://proton.me/a?", &["https://proton.me/a"]),
            ("Exclaim https://proton.me/a!", &["https://proton.me/a"]),
            ("Quote \"https://proton.me/q\" end", &["https://proton.me/q"]),
            ("Angle <https://proton.me/angle> end", &["https://proton.me/angle"]),
            ("Square [https://proton.me/sq] end", &["https://proton.me/sq"]),
            ("Port https://proton.me:8443/x ok", &["https://proton.me:8443/x"]),
            ("IP https://192.168.1.1/admin ok", &["https://192.168.1.1/admin"]),
            ("User https://user:pw@proton.me/ ok", &["https://user:pw@proton.me/"]),
            ("Upper HTTPS://PROTON.ME/UP ok", &["HTTPS://PROTON.ME/UP"]),
            ("Unicode https://bücher.de/straße ok", &["https://bücher.de/straße"]),
            ("Glued xhttps://proton.me no", &[]),
            ("Underscore _https://proton.me no", &[]),
            ("Digit 1https://proton.me no", &[]),
            ("Scheme only https:// nothing", &[]),
            ("Trailing dots https://proton.me/... ok", &["https://proton.me/"]),
            ("Close https://proton.me) ok", &["https://proton.me"]),
            ("Markdown [text](https://proton.me/md) ok", &["https://proton.me/md"]),
            ("Nbsp https://proton.me/a\u{a0}b ok", &["https://proton.me/a"]),
            ("Newline https://proton.me/a\nb ok", &["https://proton.me/a"]),
            ("Apostrophe https://proton.me/it's ok", &["https://proton.me/it's"]),
            ("Two https://a.example.com/1 and https://b.example.com/2", &["https://a.example.com/1", "https://b.example.com/2"]),
            ("Mailto mailto:ann@proton.me here", &["mailto:ann@proton.me"]),
            ("Mailto MAILTO:ann@proton.me here", &["MAILTO:ann@proton.me"]),
            ("Email ann.lee+tag@sub.proton.me here", &["ann.lee+tag@sub.proton.me"]),
            ("Email ann@proton.io and ann@proton.info", &["ann@proton.io", "ann@proton.info"]),
            ("Not on linkify-it's list: ann@proton.dev, ann@proton.app", &[]),
            ("Ending a sentence ann@proton.me.", &["ann@proton.me"]),
            ("In brackets (ann@proton.me) here", &["ann@proton.me"]),
            ("No dot ann@localhost here", &[]),
            ("A name not in ASCII jørgen@proton.me", &[]),
            ("A domain not in ASCII ann@bücher.de", &["ann@bücher.de"]),
            ("Email then url ann@proton.me https://proton.me", &["ann@proton.me", "https://proton.me"]),
            ("In a query https://proton.me/?to=ann@proton.me ok", &["https://proton.me/?to=ann@proton.me"]),
            ("At @proton.me, @ann, v1.2.3@beta", &[]),
        ];
        for (text, expected) in same {
            assert_eq!(linked(text), *expected, "{text:?}");
        }
        assert_eq!(hrefs("ann@proton.me"), ["mailto:ann@proton.me"]);
    }

    /// Where the crate ends an address sooner than linkify-it, or finds none: each is said in the module's notes.
    #[test]
    fn where_the_crate_differs_from_linkify_it() {
        // linkify-it: `https://example.com/"onmouseover="alert(1)`.
        assert_eq!(linked(r#"Hi https://example.com/"onmouseover="alert(1)" bye"#), ["https://example.com/"]);
        // linkify-it keeps a closing `:`, `*`, `|` and backtick.
        assert_eq!(linked("Colon https://proton.me/a: see"), ["https://proton.me/a"]);
        assert_eq!(linked("Star https://proton.me/a* ok"), ["https://proton.me/a"]);
        // linkify-it links these.
        assert!(linked("https://a.b x").is_empty());
        assert!(linked("https://proton.123 x").is_empty());
        assert!(linked("//proton.me/x").is_empty());
        // linkify-it: `a..b@proton.me`, `.ann@proton.me`.
        assert!(linked("a..b@proton.me").is_empty());
        assert!(linked(".ann@proton.me").is_empty());
    }

    fn body_of(html: &str) -> String {
        let document = kuchikiki::parse_html().one(html);
        let body = document.select_first("body").expect("a body");
        body.as_node().children().map(|child| child.to_string()).collect()
    }

    #[test]
    fn an_html_body_has_its_written_addresses_linked_in_its_text_only() {
        let html = "<p>See https://proton.me/a. Or <b>write to ann@proton.me</b>.</p>\
                    <a href=\"https://x.example/\">https://y.example/</a>\
                    <pre>https://pre.example/</pre><code>https://code.example/</code>\
                    <style>a { background: url(https://style.example/) }</style>\
                    <textarea>https://textarea.example/</textarea>";
        assert_eq!(
            body_of(&in_html(html)),
            "<p>See <a href=\"https://proton.me/a\">https://proton.me/a</a>. Or <b>write to \
             <a href=\"mailto:ann@proton.me\">ann@proton.me</a></b>.</p>\
             <a href=\"https://x.example/\">https://y.example/</a>\
             <pre>https://pre.example/</pre><code>https://code.example/</code>\
             <style>a { background: url(https://style.example/) }</style>\
             <textarea>https://textarea.example/</textarea>"
        );
        let plain = "<p>Nothing to link: example.com, http://old.example/</p>";
        assert_eq!(in_html(plain), plain, "a body with nothing to link comes back as it was");
    }

    /// linkify-it takes a pair of quotes into an address, which Proton's comment names as an injection when the
    /// link is written as HTML (`https://host/"onmouseover="…"`). Here a link is made as the document's own element,
    /// its address an attribute's value: no quote, `<` or `&` in the text can make an attribute or an element.
    #[test]
    fn no_written_address_can_make_an_attribute_or_an_element() {
        let html = "<p>Hi https://example.com/\"onmouseover=\"alert(1)\" &lt;img src=https://t.example/x&gt; \
                    https://example.com/?a=1&amp;b=2</p>";
        let linked = in_html(html);
        let document = kuchikiki::parse_html().one(linked.as_str());
        let anchors: Vec<_> = document.select("a").expect("anchors").collect();
        // An address after `=` is no address to linkify-it either (`src=https://…`).
        assert_eq!(anchors.len(), 2, "{linked}");
        for anchor in &anchors {
            let attributes = anchor.attributes.borrow();
            assert_eq!(attributes.map.len(), 1, "only an href: {linked}");
        }
        assert_eq!(anchors[0].attributes.borrow().get("href"), Some("https://example.com/"));
        assert_eq!(anchors[1].attributes.borrow().get("href"), Some("https://example.com/?a=1&b=2"));
        assert!(document.select("img").expect("a selector").next().is_none(), "{linked}");
        assert!(linked.contains("&lt;img"), "{linked}");
    }

    #[test]
    fn a_plain_text_body_is_a_page_with_its_addresses_linked_and_its_text_kept_as_text() {
        let text = "Hi,\n\nSee https://youtube.com/post/Ugkx123.  Or (ann@proton.me).\n\
                    Not: http://old.example/, example.com, <img src=https://t.example/x> &copy;\n> quoted";
        let page = plain_text_page(text);
        let document = kuchikiki::parse_html().one(page.as_str());
        let anchors: Vec<_> = document
            .select("a")
            .expect("anchors")
            .map(|anchor| (anchor.attributes.borrow().get("href").unwrap_or_default().to_owned(), anchor.text_contents()))
            .collect();
        assert_eq!(
            anchors,
            [
                ("https://youtube.com/post/Ugkx123".to_owned(), "https://youtube.com/post/Ugkx123".to_owned()),
                ("mailto:ann@proton.me".to_owned(), "ann@proton.me".to_owned()),
            ]
        );
        assert!(document.select("img").expect("a selector").next().is_none(), "{page}");
        let shown = document.select_first("pre").expect("a pre").text_contents();
        assert!(shown.contains("<img src=") && shown.contains("&copy;") && shown.contains("> quoted"), "{shown:?}");
        assert!(shown.contains("Ugkx123. \u{a0}Or"), "a run of spaces is kept: {shown:?}");
        assert_eq!(document.select("br").expect("a selector").count(), 4);
    }

    /// Why the plain text is not left to the SDK: its own pass reads a line with an address back as HTML.
    #[test]
    fn the_sdks_own_plain_text_links_read_the_text_as_html() {
        let document = kuchikiki::parse_html()
            .one(mail_html_transformer::transforms::keep_spaces_and_escape_gt_and_lt("https://a.example <b>bold</b>"));
        mail_html_transformer::transforms::insert_links(document.clone());
        assert!(document.select_first("b").is_ok(), "if this fails, the SDK no longer does: {}", document.to_string());
    }
}
