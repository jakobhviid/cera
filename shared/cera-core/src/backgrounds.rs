//! Whether a mail paints a background of its own (DESIGN.md, "Dark backgrounds"). Proton's transformer paints every
//! body with its theme's background (`colors.css`: the body's `background` is `--background-norm`, else the
//! browser's canvas), so a plain reply sits on white, or on Proton's own dark blue, inside a window of another colour.
//! A body whose mail sets no background is drawn on the window's own background instead, in the window's light or
//! dark style; a mail that sets one (a newsletter's coloured page or table) keeps it, and keeps the light or dark
//! switch.
//!
//! The mail's own HTML is read, with its quote left out (`mail_html_transformer::message_detector`, the quote Proton's
//! apps fold): a reply quoting a newsletter is still a reply. A background counts when it is the page's (`html`,
//! `body`, `:root`, `*`), or when it is on an element holding at least half of the mail's text (the wrapping table of
//! a designed mail); a coloured button or a highlighted word does not.

use kuchikiki::traits::TendrilSink;
use kuchikiki::NodeRef;

/// The share of the mail's text an element with a background must hold to be taken as the page's background.
const WRAPPING: f64 = 0.5;

/// Whether the HTML mail `html` paints a background of its own, its quote left out.
pub fn paints_background(html: &str) -> bool {
    let document = kuchikiki::parse_html().one(html);
    let split = mail_html_transformer::message_detector::strip_blockquote(document);
    let document = split.message;
    let total = text_length(&document);
    let mut painted: Vec<NodeRef> = Vec::new();
    // Backgrounds in the mail's style sheets, on the elements their selectors match.
    let sheets: Vec<String> = document.select("style").map(|styles| styles.map(|style| style.text_contents()).collect()).unwrap_or_default();
    for sheet in &sheets {
        for selector in background_selectors(sheet) {
            if page_selector(&selector) {
                return true;
            }
            if let Ok(found) = document.select(&selector) {
                painted.extend(found.map(|element| element.as_node().clone()));
            }
        }
    }
    // Backgrounds written on the elements themselves.
    for node in document.descendants() {
        let Some(element) = node.as_element() else { continue };
        let attributes = element.attributes.borrow();
        let own = attributes.get("bgcolor").is_some_and(colour_shows)
            || attributes.get("background").is_some_and(|url| !url.trim().is_empty())
            || attributes.get("style").is_some_and(declares_background);
        if !own {
            continue;
        }
        let name = element.name.local.as_ref();
        if matches!(name, "html" | "body") {
            return true;
        }
        painted.push(node.clone());
    }
    painted.iter().any(|node| {
        if matches!(node.as_element().map(|element| element.name.local.as_ref()), Some("html" | "body")) {
            return true;
        }
        let held = text_length(node);
        // A mail of pictures alone, on a coloured table, is a designed page too.
        if total == 0 { held == 0 && holds_a_picture(node) } else { held as f64 >= total as f64 * WRAPPING }
    })
}

/// The body `html` (as Proton's transformer gives it) drawn on the window's own background: its page made transparent,
/// over the transparent web view, so the window's colour shows through.
pub fn on_window_background(html: &str) -> String {
    const STYLE: &str = "<style>html, body { background: transparent !important; }</style>";
    match html.find("</head>") {
        Some(at) => format!("{}{STYLE}{}", &html[..at], &html[at..]),
        None => format!("{STYLE}{html}"),
    }
}

/// The characters of text under `node` that a reader sees, spaces left out: not a style sheet's, a script's or a
/// title's.
fn text_length(node: &NodeRef) -> usize {
    node.descendants()
        .filter_map(|text| {
            let words = text.as_text()?.borrow().clone();
            let hidden = text.ancestors().any(|above| {
                above.as_element().is_some_and(|element| matches!(element.name.local.as_ref(), "style" | "script" | "title" | "head"))
            });
            (!hidden).then(|| words.chars().filter(|character| !character.is_whitespace()).count())
        })
        .sum()
}

fn holds_a_picture(node: &NodeRef) -> bool {
    node.select_first("img").is_ok()
}

/// Whether a selector is the page's own: `html`, `body`, `:root` or `*`, alone or ending a selector.
fn page_selector(selector: &str) -> bool {
    let last = selector.split([' ', '>', '+', '~']).rfind(|part| !part.is_empty()).unwrap_or("");
    let bare = last.split(['.', '#', '[', ':']).next().unwrap_or("");
    matches!(bare.to_ascii_lowercase().as_str(), "html" | "body" | "*") || last.eq_ignore_ascii_case(":root")
}

/// The selectors of `sheet`'s rules that set a background that shows, each alone; a selector with a state of its own
/// (`:hover`, `::before`) is left out, as it paints only now and then.
fn background_selectors(sheet: &str) -> Vec<String> {
    let mut found = Vec::new();
    for chunk in strip_comments(sheet).split('}') {
        let Some((head, declarations)) = chunk.rsplit_once('{') else { continue };
        if !declares_background(declarations) {
            continue;
        }
        // What follows the last at-rule's brace is the selector: `@media x { body` gives `body`.
        let selectors = head.rsplit('{').next().unwrap_or(head);
        for selector in selectors.split(',') {
            let selector = selector.trim();
            let stateful = selector.contains("::") || selector.split(':').skip(1).any(|state| !state.trim_start().starts_with("root"));
            if !selector.is_empty() && !selector.starts_with('@') && !stateful {
                found.push(selector.to_owned());
            }
        }
    }
    found
}

fn strip_comments(sheet: &str) -> String {
    let mut kept = String::with_capacity(sheet.len());
    let mut rest = sheet;
    while let Some(at) = rest.find("/*") {
        kept.push_str(&rest[..at]);
        rest = rest[at + 2..].find("*/").map_or("", |end| &rest[at + 2 + end + 2..]);
    }
    kept.push_str(rest);
    kept
}

/// Whether CSS declarations set a background that shows: a colour that is not transparent, or a picture.
fn declares_background(declarations: &str) -> bool {
    declarations.split(';').any(|declaration| {
        let Some((property, value)) = declaration.split_once(':') else { return false };
        let property = property.trim().to_ascii_lowercase();
        let value = value.trim().trim_end_matches("!important").trim();
        match property.as_str() {
            "background-color" => colour_shows(value),
            "background-image" => value.to_ascii_lowercase().contains("url(") || value.to_ascii_lowercase().contains("gradient("),
            "background" => {
                let lower = value.to_ascii_lowercase();
                lower.contains("url(") || lower.contains("gradient(") || lower.split_whitespace().any(colour_shows)
            }
            _ => false,
        }
    })
}

/// Whether a colour value paints anything: not transparent, not a keyword that inherits, not fully clear.
fn colour_shows(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if matches!(lower.as_str(), "transparent" | "none" | "inherit" | "initial" | "unset" | "revert" | "currentcolor") {
        return false;
    }
    if let Some(inner) = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("hsla(")).and_then(|rest| rest.strip_suffix(')')) {
        let alpha = inner.rsplit([',', '/']).next().map(str::trim).and_then(|alpha| alpha.trim_end_matches('%').parse::<f64>().ok());
        return alpha.is_none_or(|alpha| alpha > 0.0);
    }
    if lower.starts_with('#') && lower.len() == 9 {
        return !lower.ends_with("00");
    }
    // A word in a shorthand that is not a colour (`no-repeat`, `center`) paints nothing by itself.
    lower.starts_with('#') || lower.starts_with("rgb") || lower.starts_with("hsl") || is_named_colour(&lower)
}

fn is_named_colour(word: &str) -> bool {
    const NAMES: [&str; 40] = [
        "white", "black", "red", "green", "blue", "yellow", "orange", "purple", "gray", "grey", "silver", "maroon", "navy",
        "teal", "olive", "lime", "aqua", "fuchsia", "pink", "brown", "beige", "ivory", "whitesmoke", "gainsboro",
        "lightgray", "lightgrey", "darkgray", "darkgrey", "lightblue", "aliceblue", "ghostwhite", "snow", "linen",
        "seashell", "lavender", "honeydew", "mintcream", "azure", "lightyellow", "cornsilk",
    ];
    NAMES.contains(&word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_paint_nothing() {
        assert!(!paints_background("<p>Hi Jane, John here. Got it.</p>"));
        assert!(!paints_background("<div>Thanks!</div><div><br></div><div>Sent from Proton Mail.</div>"));
    }

    #[test]
    fn the_pages_own_background_counts() {
        assert!(paints_background("<body bgcolor=\"#f4f4f4\"><p>News</p></body>"));
        assert!(paints_background("<body style=\"background-color: #101010\"><p>News</p></body>"));
        assert!(paints_background("<style>body { background: #eee; }</style><p>News</p>"));
        assert!(paints_background("<style>@media (prefers-color-scheme: dark) { :root { background: #000 } }</style><p>News</p>"));
    }

    #[test]
    fn a_wrapping_table_counts_and_a_button_does_not() {
        let wrapped = "<table bgcolor=\"#f0f0f0\" width=\"100%\"><tr><td><h1>Improve your account security</h1>\
                       <p>Dear member, four simple steps.</p></td></tr></table><p>Footer</p>";
        assert!(paints_background(wrapped));
        let button = "<p>Dear member, here is a long letter about the account and what to do with it.</p>\
                      <a style=\"background-color: #6d4aff; color: white\" href=\"#\">Open</a>";
        assert!(!paints_background(button));
        let highlighted = "<p>Read <span style=\"background: yellow\">this</span> before the meeting, please.</p>";
        assert!(!paints_background(highlighted));
    }

    #[test]
    fn a_class_rule_on_the_wrapper_counts() {
        let html = "<style>.wrapper { background-color: #fafafa; } a:hover { background: red }</style>\
                    <div class=\"wrapper\"><p>All the words of the newsletter are in here.</p></div>";
        assert!(paints_background(html));
        let hover = "<style>a:hover { background: red }</style><p>Words.</p><a href=\"#\">link</a>";
        assert!(!paints_background(hover));
    }

    #[test]
    fn clear_colours_paint_nothing() {
        assert!(!paints_background("<body style=\"background: transparent\"><p>x</p></body>"));
        assert!(!paints_background("<body style=\"background-color: rgba(0, 0, 0, 0)\"><p>x</p></body>"));
        assert!(!paints_background("<body style=\"background: inherit\"><p>x</p></body>"));
        assert!(!paints_background("<div style=\"background-color: #ffffff00\"><p>x</p></div>"));
        assert!(paints_background("<div style=\"background-color: rgba(0, 0, 0, 0.5)\"><p>x</p></div>"));
    }

    /// A reply quoting a newsletter is still a reply: the quote's backgrounds do not count.
    #[test]
    fn a_quoted_newsletter_does_not_count() {
        let reply = "<div>Thanks, noted.</div><blockquote class=\"protonmail_quote\">\
                     <table bgcolor=\"#f4f4f4\"><tr><td><p>The whole newsletter, long words and all.</p></td></tr></table>\
                     </blockquote>";
        assert!(!paints_background(reply));
    }

    #[test]
    fn pictures_on_a_coloured_table_count() {
        assert!(paints_background("<table style=\"background:#123456\"><tr><td><img src=\"cid:a\"></td></tr></table>"));
    }

    #[test]
    fn the_window_background_goes_into_the_head() {
        let made = on_window_background("<html><head><style>x</style></head><body>Hi</body></html>");
        assert!(made.contains("background: transparent !important; }</style></head>"), "{made}");
        let bare = on_window_background("<p>Hi</p>");
        assert!(bare.starts_with("<style>"), "{bare}");
    }
}
