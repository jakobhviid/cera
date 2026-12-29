//! Whether a mail paints a background of its own (DESIGN.md, "Message backgrounds"). Proton's transformer paints every
//! body with its theme's background (`colors.css`: the body's `background` is `--background-norm`, else the
//! browser's canvas), so a plain reply sits on white, or on Proton's own dark blue, inside a window of another colour.
//! A body whose mail sets no background is drawn on the window's own background instead, in the window's light or
//! dark style; a mail that sets one (a newsletter's coloured page or table) keeps it. Either way the message's own
//! switch (Standard, Light, Dark; `bodies::Background`) can show it on a white page as it was made, or dark.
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
    in_head(html, "<style>html, body { background: transparent !important; }</style>")
}

/// `style` put at the end of `html`'s head, after Proton's own styles, so it wins a tie with them.
fn in_head(html: &str, style: &str) -> String {
    match head_end(html) {
        Some(at) => format!("{}{style}{}", &html[..at], &html[at..]),
        None => format!("{style}{html}"),
    }
}

/// Where the head's `</head>` is: the first one outside a comment and outside a style's or title's text, where one
/// is only words, as a browser reads it.
fn head_end(html: &str) -> Option<usize> {
    // ASCII lowercasing keeps every byte where it was, so a place in `lower` is the same place in `html`.
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(found) = lower[at..].find('<') {
        let tag = at + found;
        let rest = &lower[tag..];
        if rest.starts_with("</head") {
            return Some(tag);
        }
        at = if let Some(comment) = rest.strip_prefix("<!--") {
            tag + 4 + comment.find("-->")? + 3
        } else if let Some(raw) = ["style", "title"].into_iter().find(|name| {
            rest[1..].starts_with(name) && rest[1 + name.len()..].starts_with(|c: char| c == '>' || c == '/' || c.is_ascii_whitespace())
        }) {
            let close = format!("</{raw}");
            tag + 1 + rest[1..].find(&close)? + close.len()
        } else {
            tag + 1
        };
    }
    None
}

/// A colour as red, green and blue.
pub type Rgb = [u8; 3];

/// The body `html` of a mail drawn on the window's background ([`crate::bodies::Opened::on_window`]) with
/// its links in the window's link colour: `light` in the light style, `dark` in the dark, as the web view follows the
/// window's style. Proton's link colour (its violet, `--primary`) and a colour the sender wrote on a link (`color:
/// blue`, which Proton lightens in the dark) are the window's instead, as a link in any other text of the window. The
/// window gives the colours, as only it knows its accent; a mail with a background of its own keeps its links' own.
pub fn window_links(html: &str, light: Rgb, dark: Rgb) -> String {
    let hex = |[red, green, blue]: Rgb| format!("#{red:02x}{green:02x}{blue:02x}");
    let (light, dark) = (hex(light), hex(dark));
    // `:root a` outweighs Proton's `[data-protonmail-message] a[style*=...]` in the dark or ties it, and comes after it.
    in_head(
        html,
        &format!(
            "<style>:root {{ --primary: {light} !important; }} :root a, :root a:link, :root a:visited {{ color: {light} !important; }} \
             @media (prefers-color-scheme: dark) {{ :root {{ --primary: {dark} !important; }} \
             :root a, :root a:link, :root a:visited {{ color: {dark} !important; }} }}</style>"
        ),
    )
}

/// The mail `html`, which paints no background of its own, with the white and near-white backgrounds on its elements
/// left out (written on an element, in `bgcolor`, or in a style sheet's rule), to be drawn on the window's background.
/// Proton's transformer paints such a background in its own dark page colour in the dark style (`#191927`, or
/// `#16171d` for a near-white grey), so a signature whose lines carry `background-color: rgb(255, 255, 255)` showed as
/// a violet-navy band on the window's grey (seen 2026-12-29); in the light style it was a white band on the window's
/// own colour. Such a white is the sender's page showing through, never a colour chosen to stand out: without it the
/// window's colour shows instead. A coloured background (a highlighted word, a button) is kept. `html` comes back as it
/// is when it has nothing to leave out.
pub fn without_page_backgrounds(html: &str) -> String {
    let document = kuchikiki::parse_html().one(html);
    let mut changed = false;
    for node in document.descendants() {
        let Some(element) = node.as_element() else { continue };
        let mut attributes = element.attributes.borrow_mut();
        if attributes.get("bgcolor").is_some_and(page_white) {
            attributes.remove("bgcolor");
            changed = true;
        }
        if let Some(style) = attributes.get("style").map(str::to_owned) {
            let kept = without_white_backgrounds(&style);
            if kept != style {
                attributes.insert("style", kept);
                changed = true;
            }
        }
    }
    if let Ok(sheets) = document.select("style") {
        for sheet in sheets {
            let Some(text) = sheet.as_node().first_child().and_then(|child| child.into_text_ref()) else { continue };
            let before = text.borrow().clone();
            let kept = sheet_without_white_backgrounds(&before);
            if kept != before {
                text.replace(kept);
                changed = true;
            }
        }
    }
    if changed { document.to_string() } else { html.to_owned() }
}

/// CSS declarations `declarations` without those that paint a white or near-white background (and nothing else: a
/// picture or a gradient keeps its declaration).
fn without_white_backgrounds(declarations: &str) -> String {
    let kept: Vec<&str> = declarations
        .split(';')
        .filter(|declaration| {
            let Some((property, value)) = declaration.split_once(':') else { return true };
            let property = property.trim().to_ascii_lowercase();
            let value = value.trim().trim_end_matches("!important").trim();
            let lower = value.to_ascii_lowercase();
            let white = match property.as_str() {
                "background-color" => page_white(value),
                "background" => !lower.contains("url(") && !lower.contains("gradient(") && colour_words(value).any(page_white),
                _ => false,
            };
            !white
        })
        .collect();
    if kept.len() == declarations.split(';').count() { declarations.to_owned() } else { kept.join(";") }
}

/// The style sheet `sheet` with its rules' white and near-white backgrounds left out, the rules themselves kept.
fn sheet_without_white_backgrounds(sheet: &str) -> String {
    let mut kept = String::with_capacity(sheet.len());
    let mut rest = sheet;
    // Each declaration block is the text between a `{` and the next `}` with no `{` between them.
    while let Some(close) = rest.find('}') {
        let (before, after) = rest.split_at(close);
        match before.rfind('{') {
            Some(open) => {
                kept.push_str(&before[..=open]);
                kept.push_str(&without_white_backgrounds(&before[open + 1..]));
            }
            None => kept.push_str(before),
        }
        kept.push('}');
        rest = &after[1..];
    }
    kept.push_str(rest);
    kept
}

/// The words of a `background` shorthand that may be colours, a function such as `rgb(255, 255, 255)` kept whole.
fn colour_words(value: &str) -> impl Iterator<Item = &str> {
    let mut words = Vec::new();
    let (mut depth, mut start) = (0usize, None);
    for (at, character) in value.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if character.is_whitespace() && depth == 0 => {
                if let Some(from) = start.take() {
                    words.push(&value[from..at]);
                }
                continue;
            }
            _ => {}
        }
        start.get_or_insert(at);
    }
    if let Some(from) = start {
        words.push(&value[from..]);
    }
    words.into_iter()
}

/// Whether a colour is white or so near it, with no hue to speak of, that it reads as a page: what Proton's dark
/// colours turn into its page colour (a white, or a light grey: lightness at least 90% with saturation at most 5%, or
/// lightness at least 95%, `colors.rs`'s own bounds). A clear colour is not.
fn page_white(value: &str) -> bool {
    let Some([red, green, blue, alpha]) = rgba(value) else { return false };
    if alpha == 0.0 {
        return false;
    }
    let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
    let lightness = (high + low) / 2.0;
    let saturation = if high == low { 0.0 } else { (high - low) / (1.0 - (2.0 * lightness - 1.0).abs()) };
    lightness >= 0.95 || (lightness >= 0.9 && saturation <= 0.05)
}

/// A colour written as hex, `rgb()`, `rgba()` or a light name, as red, green, blue and alpha, each 0 to 1.
fn rgba(value: &str) -> Option<[f64; 4]> {
    let lower = value.trim().to_ascii_lowercase();
    let named = match lower.as_str() {
        "white" => Some("#ffffff"),
        "snow" => Some("#fffafa"),
        "ghostwhite" => Some("#f8f8ff"),
        "whitesmoke" => Some("#f5f5f5"),
        "ivory" => Some("#fffff0"),
        "floralwhite" => Some("#fffaf0"),
        "azure" => Some("#f0ffff"),
        "mintcream" => Some("#f5fffa"),
        "seashell" => Some("#fff5ee"),
        _ => None,
    };
    let lower = named.map_or(lower, str::to_owned);
    if let Some(hex) = lower.strip_prefix('#') {
        let digits: Vec<f64> = hex.chars().map(|digit| digit.to_digit(16).map(f64::from)).collect::<Option<_>>()?;
        let channel = |high: f64, low: f64| (high * 16.0 + low) / 255.0;
        return match digits.as_slice() {
            [r, g, b] => Some([channel(*r, *r), channel(*g, *g), channel(*b, *b), 1.0]),
            [r, g, b, a] => Some([channel(*r, *r), channel(*g, *g), channel(*b, *b), channel(*a, *a)]),
            [r1, r2, g1, g2, b1, b2] => Some([channel(*r1, *r2), channel(*g1, *g2), channel(*b1, *b2), 1.0]),
            [r1, r2, g1, g2, b1, b2, a1, a2] => Some([channel(*r1, *r2), channel(*g1, *g2), channel(*b1, *b2), channel(*a1, *a2)]),
            _ => None,
        };
    }
    let inner = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("rgb(")).and_then(|rest| rest.strip_suffix(')'))?;
    let parts: Vec<&str> = inner.split([',', '/', ' ']).map(str::trim).filter(|part| !part.is_empty()).collect();
    let number = |part: &str, whole: f64| -> Option<f64> {
        match part.strip_suffix('%') {
            Some(percent) => percent.parse::<f64>().ok().map(|percent| percent / 100.0),
            None => part.parse::<f64>().ok().map(|value| value / whole),
        }
    };
    match parts.as_slice() {
        [r, g, b] => Some([number(r, 255.0)?, number(g, 255.0)?, number(b, 255.0)?, 1.0]),
        [r, g, b, a] => Some([number(r, 255.0)?, number(g, 255.0)?, number(b, 255.0)?, number(a, 1.0)?]),
        _ => None,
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
    fn white_backgrounds_leave_and_colours_stay() {
        let signature = "<div class=\"sig\"><span style=\"background-color: rgb(255, 255, 255);\">Sincerely,</span>\
                         <div style=\"background-color: rgb(255, 255, 255); color: black\">Phone</div></div>";
        let made = without_page_backgrounds(signature);
        assert!(!made.contains("255, 255, 255"), "{made}");
        assert!(made.contains("color: black"), "the rest of the style is kept: {made}");
        assert!(made.contains("Sincerely,") && made.contains("Phone"));

        for white in ["#fff", "#FFFFFF", "#ffffffff", "white", "rgb(255,255,255)", "rgba(255, 255, 255, 1)", "#fafafa", "rgb(100%, 100%, 100%)"] {
            let made = without_page_backgrounds(&format!("<p style=\"background: {white} none\">x</p>"));
            assert!(!made.to_ascii_lowercase().contains(&white.to_ascii_lowercase()), "{white}: {made}");
        }
        for kept in ["yellow", "#6d4aff", "rgb(255, 230, 0)", "#000", "rgba(255, 255, 255, 0.5) url(a.png)", "linear-gradient(#fff, #eee)"] {
            let html = format!("<p style=\"background: {kept}\">x</p>");
            assert_eq!(without_page_backgrounds(&html), html, "{kept} is not the page");
        }
        let table = without_page_backgrounds("<table bgcolor=\"#ffffff\"><tr><td bgcolor=\"#ffcc00\">x</td></tr></table>");
        assert!(!table.contains("#ffffff") && table.contains("#ffcc00"), "{table}");
        let sheet = without_page_backgrounds("<style>.sig { background-color: #fff; color: #222 } a { background: #ff0 }</style><p class=\"sig\">x</p>");
        assert!(!sheet.contains("#fff;") && sheet.contains("color: #222") && sheet.contains("#ff0"), "{sheet}");
    }

    #[test]
    fn a_body_with_nothing_to_leave_out_is_untouched() {
        let html = "<div>Hi Jane,</div><div style=\"color: #333\">John</div>";
        assert_eq!(without_page_backgrounds(html), html);
    }

    #[test]
    fn links_take_the_windows_colours_in_each_style() {
        let made = window_links("<html><head></head><body><a href=\"x\">x</a></body></html>", [0x1c, 0x71, 0xd8], [0x78, 0xae, 0xed]);
        assert!(made.contains("--primary: #1c71d8 !important"), "{made}");
        assert!(made.contains("@media (prefers-color-scheme: dark) { :root { --primary: #78aeed !important; }"), "{made}");
        assert!(made.find("</style></head>").is_some(), "{made}");
    }

    #[test]
    fn the_window_background_goes_into_the_head() {
        let made = on_window_background("<html><head><style>x</style></head><body>Hi</body></html>");
        assert!(made.contains("background: transparent !important; }</style></head>"), "{made}");
        let bare = on_window_background("<p>Hi</p>");
        assert!(bare.starts_with("<style>"), "{bare}");
    }

    #[test]
    fn a_head_end_in_a_comment_or_a_style_is_only_words() {
        let ours = "<style>html, body { background: transparent !important; }</style>";
        for html in [
            "<html><head><!-- moved </head> here --><style>p {}</style></head><body>Hi</body></html>",
            "<html><head><style>/* </head> */ p {}</style></head><body>Hi</body></html>",
            "<html><HEAD><title>On </head> tags</title></HEAD><body>Hi</body></html>",
        ] {
            let made = on_window_background(html);
            let at = made.find(ours).expect("the style is in");
            assert!(made[at + ours.len()..].to_ascii_lowercase().starts_with("</head><body>"), "{made}");
        }
        let open = on_window_background("<html><head><!-- never closed </head><body>Hi</body>");
        assert!(open.starts_with(ours), "{open}");
    }
}
