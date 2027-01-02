//! The composer's document (ARCHITECTURE.md, "Mail"): what the person writes, as a small model the platforms edit
//! natively (`GtkTextView` with tags, `NSTextView`), converted to and from HTML here, once.
//!
//! The model holds exactly what Cera writes: paragraphs and lists of text that is bold, italic, underlined, struck
//! through or a link, line breaks, inline pictures, and the person's own quotes around any of them. Anything else in a draft is kept as a block of HTML, as it was parsed,
//! and written back as it was: the quoted original, the signature, and whatever another client wrote that the
//! model does not know. A draft is never rewritten into something poorer than it was (PRINCIPLES.md, 1).
//!
//! The HTML follows Proton's web composer: a `<div>` per paragraph, `<div><br></div>` for an empty one, the
//! account's font on each paragraph as an inline style.

pub mod lines;
pub mod remembered;
pub mod window;

use kuchikiki::NodeRef;
use kuchikiki::traits::TendrilSink;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Paragraph),
    List(List),
    /// The person's own quote (a quote level), around paragraphs, lists and deeper quotes; never a kept block.
    Quote(Quote),
    /// HTML the model does not hold, kept as it was and shown as a block that cannot be edited.
    Kept(Kept),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paragraph {
    /// The paragraph's font, as Proton's web composer writes it (`font-family: Arial, sans-serif; font-size:
    /// 14px;`), kept as read. A new paragraph gets the account's.
    pub style: Option<String>,
    pub content: Vec<Inline>,
}

/// A quote the person made, as Proton's web composer makes one (RoosterJS's `toggleBlockQuote`): a `<blockquote>`
/// with a style of its own. Another client's quote (`type="cite"`, Proton's and Gmail's quoted original) is a kept
/// block instead, never rewritten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    /// Its look, kept as read; a new one gets [`QUOTE_STYLE`].
    pub style: Option<String>,
    /// Paragraphs, lists and deeper quotes.
    pub blocks: Vec<Block>,
}

/// The look Cera gives a quote the person makes: a bar at its side, as Proton's web composer draws one.
pub const QUOTE_STYLE: &str = "border-left: 3px solid rgb(200, 200, 200); padding-left: 10px; margin: 0; color: rgb(102, 102, 102);";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub ordered: bool,
    /// Items in order; an item one deeper than the one before it is nested in it.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub depth: u8,
    pub content: Vec<Inline>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// Text without line breaks or tabs: a line break is [`Inline::Break`].
    Text(Text),
    Break,
    Picture(Picture),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    pub marks: Marks,
    /// An `http`, `https` or `mailto` address.
    pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Struck through (`<s>`, as RoosterJS writes it; `<strike>` read too).
    pub strike: bool,
}

/// A picture sent with the message, named by its content ID (`cid:`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub cid: String,
    pub alt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub kind: KeptKind,
    pub html: String,
}

/// What a kept block is, so a platform can show it as such: the quote folded, the signature replaced when the
/// sending address changes, Proton's footer apart from the signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptKind {
    Quote,
    Signature,
    /// Proton's line under the signature, "Sent with Proton Mail secure email.", which Proton's setting adds (its free
    /// plan's, on and locked): written and shown as Proton's web app writes it, in a block of its own
    /// ([`PROTON_FOOTER`]), never as the person's text or their address's signature.
    Footer,
    Other,
}

/// Proton's footer as Proton's web app writes it (WebClients: `packages/shared/lib/mail/signature.ts`,
/// `getProtonMailSignature`, in `messageSignature.ts`'s `protonmail_signature_block-proton`).
pub const PROTON_FOOTER: &str = "<div class=\"protonmail_signature_block-proton\">Sent with <a href=\"https://proton.me/mail/home\" target=\"_blank\">Proton Mail</a> secure email.</div>";

/// Proton Mail's home page, where the footer links unless the person's referral link is on.
pub const PROTON_MAIL_HOME: &str = "https://proton.me/mail/home";

/// Proton's footer as the person's Proton settings make it, as Proton's web app does (WebClients:
/// `packages/shared/lib/mail/signature.ts`, `getProtonMailSignature`): Proton's own text (`PMSignatureContent`) when
/// Proton gives one; else "Sent with Proton Mail secure email.", Proton Mail linked to the person's referral link
/// while their `PMSignatureReferralLink` is on and they have one, else to Proton Mail's home page. In the web app's
/// block, so it reads back as the footer ([`KeptKind::Footer`]). The SDK's mail settings carry no `PMSignatureContent`
/// yet, so Cera gives `None` there and asks Proton nothing more for it (ARCHITECTURE.md, "Using the SDK").
pub fn proton_footer(referral_link: Option<&str>, content: Option<&str>) -> String {
    let inner = match content.map(str::trim).filter(|content| !content.is_empty()) {
        Some(content) => content.to_owned(),
        None => {
            let link = referral_link.map(str::trim).filter(|link| link.starts_with("https://")).unwrap_or(PROTON_MAIL_HOME);
            let link = link.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
            format!("Sent with <a href=\"{link}\" target=\"_blank\">Proton Mail</a> secure email.")
        }
    };
    format!("<div class=\"protonmail_signature_block-proton\">{inner}</div>")
}
const FOOTER_CLASSES: [&str; 1] = ["protonmail_signature_block-proton"];

const LINK_SCHEMES: [&str; 3] = ["http:", "https:", "mailto:"];
const FONT_PROPERTIES: [&str; 2] = ["font-family", "font-size"];
const QUOTE_CLASSES: [&str; 2] = ["protonmail_quote", "gmail_quote"];
const SIGNATURE_CLASSES: [&str; 2] = ["protonmail_signature_block", "protonmail_signature_block-user"];

impl Document {
    /// Reads a draft's HTML, a fragment as Proton keeps it or a whole document.
    pub fn from_html(html: &str) -> Self {
        Self::from_html_footed(html, PROTON_FOOTER)
    }

    /// Reads a draft's HTML as [`Document::from_html`] does, the SDK's line under the signature becoming `footer`
    /// (Proton's footer as the person's settings make it, [`proton_footer`]). A footer already in the web app's block
    /// (a draft saved before) is kept as it was written.
    pub fn from_html_footed(html: &str, footer: &str) -> Self {
        let document = kuchikiki::parse_html().one(html);
        let mut blocks = Vec::new();
        let (Some(head), Some(body)) = (first_element(&document, "head"), first_element(&document, "body")) else {
            return Self { blocks: vec![other(html)] };
        };
        if has_attributes(&body) {
            // The body's own look (a background, a font) has no place in the model: kept whole.
            return Self { blocks: vec![other(html)] };
        }
        // What a whole document's head carries that matters (its styles) is kept first, in the body.
        for node in head.children() {
            if let Some(element) = node.as_element()
                && !matches!(&*element.name.local, "meta" | "title" | "base")
            {
                blocks.push(other(&node.to_string()));
            }
        }
        read_blocks(&body, &mut blocks);
        footer_of_the_sdk(&mut blocks, footer);
        Self { blocks }
    }

    /// The draft's HTML, as Proton's web composer writes it.
    pub fn to_html(&self) -> String {
        let mut html = String::new();
        write_blocks(&mut html, &self.blocks);
        html
    }

    /// A plain-text body as a document: a paragraph per line, an empty line an empty paragraph.
    pub fn from_text(text: &str) -> Self {
        let lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
        let blocks = lines
            .map(|line| {
                let line = line.strip_suffix('\r').unwrap_or(line);
                let content = if line.is_empty() {
                    Vec::new()
                } else {
                    vec![Inline::Text(Text { text: line.replace('\t', "    "), ..Text::default() })]
                };
                Block::Paragraph(Paragraph { style: None, content })
            })
            .collect();
        Self { blocks }
    }

    /// The document as plain text, for an account that writes plain text: a line per paragraph or list item (an
    /// item after "- " or its number, two spaces deeper per level), a link's address after its text when they
    /// differ, a picture as its description, and a kept block as its text.
    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        text_lines(&self.blocks, &mut lines);
        lines.join("\n")
    }

    /// The same document with each run of text merged with its neighbours of the same look and empty runs
    /// dropped, as reading it back from HTML gives it.
    #[must_use]
    pub fn normalized(&self) -> Self {
        Self { blocks: normalized_blocks(&self.blocks) }
    }

    /// Whether the person wrote nothing in it: no text but spaces and no picture outside kept blocks (the signature,
    /// a quoted original).
    pub fn is_blank(&self) -> bool {
        blocks_blank(&self.blocks)
    }

    /// The same document with its signature replaced by `other`'s, where its own was (or at its end when it had
    /// none): what a draft moved to another account's address says.
    #[must_use]
    pub fn with_signature_of(&self, other: &Document) -> Self {
        let is_signature = |block: &Block| matches!(block, Block::Kept(kept) if kept.kind == KeptKind::Signature);
        let signature: Vec<Block> = other.blocks.iter().filter(|block| is_signature(block)).cloned().collect();
        let mut blocks = Vec::new();
        let mut placed = false;
        for block in &self.blocks {
            if is_signature(block) {
                if !placed {
                    blocks.extend(signature.iter().cloned());
                    placed = true;
                }
            } else {
                blocks.push(block.clone());
            }
        }
        if !placed {
            blocks.extend(signature);
        }
        Self { blocks }
    }
}

/// What a document loses written as plain text ([`Document::plain_loss`]): what a composer says before it switches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlainLoss {
    /// Marks, links, lists or quotes in what the person wrote.
    pub formatting: bool,
    /// Pictures in the text: plain text has none, so they leave the draft.
    pub pictures: usize,
    /// A block the composer keeps as it was (a quoted original, another client's HTML), which becomes its text.
    pub kept: bool,
}

impl PlainLoss {
    /// Whether nothing is lost: the switch needs no question.
    pub fn is_none(&self) -> bool {
        !self.formatting && self.pictures == 0 && !self.kept
    }

    /// What is lost, in words for the question: "The formatting is lost, and the 2 pictures in the text are
    /// removed."
    pub fn words(&self) -> String {
        let mut parts = Vec::new();
        if self.formatting {
            parts.push("the formatting is lost".to_owned());
        }
        match self.pictures {
            0 => {}
            1 => parts.push("the picture in the text is removed".to_owned()),
            count => parts.push(format!("the {count} pictures in the text are removed")),
        }
        if self.kept {
            parts.push("the quoted message becomes plain text".to_owned());
        }
        let mut words = match parts.as_slice() {
            [] => return String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
        };
        if let Some(first) = words.get(..1) {
            words.replace_range(..1, &first.to_uppercase());
        }
        words.push('.');
        words
    }
}

impl Document {
    /// What it loses written as plain text: the person's formatting and pictures, and kept blocks but the
    /// signature and Proton's footer (text with at most a link, the account's own).
    pub fn plain_loss(&self) -> PlainLoss {
        let mut loss = PlainLoss::default();
        loss_in(&self.blocks, &mut loss);
        loss
    }
}

fn loss_in(blocks: &[Block], loss: &mut PlainLoss) {
    let content = |content: &[Inline], loss: &mut PlainLoss| {
        for inline in content {
            match inline {
                Inline::Text(text) => {
                    if !text.text.trim().is_empty() && (text.marks != Marks::default() || text.link.is_some()) {
                        loss.formatting = true;
                    }
                }
                Inline::Break => {}
                Inline::Picture(_) => loss.pictures += 1,
            }
        }
    };
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => content(&paragraph.content, loss),
            Block::List(list) => {
                if list.items.iter().any(|item| !item.content.is_empty()) {
                    loss.formatting = true;
                }
                list.items.iter().for_each(|item| content(&item.content, loss));
            }
            Block::Quote(quote) => {
                if !blocks_blank(&quote.blocks) {
                    loss.formatting = true;
                }
                loss_in(&quote.blocks, loss);
            }
            Block::Kept(kept) => {
                // The signature and Proton's footer are the account's and are written in plain text as their lines.
                if !matches!(kept.kind, KeptKind::Signature | KeptKind::Footer) && !kept.html.starts_with("<pre") {
                    loss.kept = true;
                }
            }
        }
    }
}

impl Kept {
    /// Its text, as a composer shows a block it cannot edit: the lines a browser would show, roughly.
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        kept_lines(self, &mut lines);
        lines.join("\n")
    }
}

fn kept_lines(kept: &Kept, lines: &mut Vec<String>) {
    // Each `<br>` and block's end a line, as a browser shows it, rather than the source's own newlines.
    let document = kuchikiki::parse_html().one(kept.html.as_str());
    let mut text = String::new();
    kept_text(&document, &mut text);
    let text = text.trim_matches('\n');
    if text.is_empty() {
        return;
    }
    lines.extend(text.split('\n').map(|line| line.trim_end().to_owned()));
}

fn kept_text(node: &NodeRef, text: &mut String) {
    if let Some(words) = node.as_text() {
        let words = words.borrow();
        let mut after_space = text.ends_with([' ', '\n']) || text.is_empty();
        for character in words.chars() {
            if is_collapsible(character) {
                if !after_space {
                    text.push(' ');
                    after_space = true;
                }
            } else {
                text.push(if character == '\u{a0}' { ' ' } else { character });
                after_space = false;
            }
        }
        return;
    }
    let name = name_of(node);
    if matches!(name.as_deref(), Some("style" | "script" | "head" | "title")) {
        return;
    }
    if name.as_deref() == Some("br") {
        text.push('\n');
        return;
    }
    let block = name.as_deref().is_some_and(|name| !is_inline_name(name));
    if block && !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for child in node.children() {
        kept_text(&child, text);
    }
    if block && !text.ends_with('\n') {
        text.push('\n');
    }
}

fn blocks_blank(blocks: &[Block]) -> bool {
    let line_blank = |content: &[Inline]| {
        content.iter().all(|inline| match inline {
            Inline::Text(text) => text.text.trim().is_empty(),
            Inline::Break => true,
            Inline::Picture(_) => false,
        })
    };
    blocks.iter().all(|block| match block {
        Block::Paragraph(paragraph) => line_blank(&paragraph.content),
        Block::List(list) => list.items.iter().all(|item| line_blank(&item.content)),
        Block::Quote(quote) => blocks_blank(&quote.blocks),
        Block::Kept(_) => true,
    })
}

fn write_blocks(html: &mut String, blocks: &[Block]) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => {
                html.push_str("<div");
                if let Some(style) = &paragraph.style {
                    html.push_str(" style=\"");
                    escape_into(html, style, true);
                    html.push('"');
                }
                html.push('>');
                write_line_content(html, &paragraph.content);
                html.push_str("</div>");
            }
            Block::List(list) => write_list(html, list),
            Block::Quote(quote) => {
                html.push_str("<blockquote");
                if let Some(style) = &quote.style {
                    html.push_str(" style=\"");
                    escape_into(html, style, true);
                    html.push('"');
                }
                html.push('>');
                write_blocks(html, &quote.blocks);
                html.push_str("</blockquote>");
            }
            Block::Kept(kept) => html.push_str(&kept.html),
        }
    }
}

fn text_lines(blocks: &[Block], lines: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => lines.push(line_text(&paragraph.content)),
            Block::List(list) => {
                let mut numbers = [0_usize; 256];
                for item in &list.items {
                    let depth = usize::from(item.depth);
                    numbers[depth] += 1;
                    numbers[depth + 1..].fill(0);
                    let marker = if list.ordered { format!("{}.", numbers[depth]) } else { "-".to_owned() };
                    lines.push(format!("{}{marker} {}", "  ".repeat(depth), line_text(&item.content)));
                }
            }
            Block::Quote(quote) => {
                let mut inner = Vec::new();
                text_lines(&quote.blocks, &mut inner);
                // A line of its own per line within, each after the quote's mark.
                for line in inner.iter().flat_map(|line| line.split('\n')) {
                    lines.push(if line.is_empty() { ">".to_owned() } else { format!("> {line}") });
                }
            }
            // A plain draft's kept quote is `<pre>`, its text exactly as it was; any other kept block (an HTML
            // quote, the signature) the lines a browser shows, so a quote's `<br>`s stay line breaks.
            Block::Kept(kept) if kept.html.starts_with("<pre") => {
                let text = kuchikiki::parse_html().one(kept.html.as_str()).text_contents();
                lines.extend(text.trim_matches('\n').lines().map(str::to_owned));
            }
            // Proton's footer in a plain message: its words and its link written out after them.
            Block::Kept(kept) if kept.kind == KeptKind::Footer => lines.extend(plain_footer(kept).split('\n').map(str::to_owned)),
            Block::Kept(kept) => {
                let text = kept.text();
                if !text.is_empty() {
                    lines.extend(text.split('\n').map(str::to_owned));
                }
            }
        }
    }
}

/// Proton's footer as a plain-text message carries it (Proton's desktop words, "Sent with Proton Mail secure email.",
/// the link its HTML has written out after them in angle brackets as every plain-text mail writes an address; the
/// maintainer, 2027-01-01, D-0092): one line, or none when the block says nothing.
fn plain_footer(kept: &Kept) -> String {
    let text = kept.text();
    let document = kuchikiki::parse_html().one(kept.html.as_str());
    let link = document
        .select("a")
        .ok()
        .and_then(|mut anchors| anchors.next())
        .and_then(|anchor| anchor.attributes.borrow().get("href").map(str::to_owned))
        .filter(|link| link.starts_with("https://") && !text.contains(link.as_str()));
    match link {
        Some(link) if !text.is_empty() => format!("{text} <{link}>"),
        _ => text,
    }
}

fn normalized_blocks(blocks: &[Block]) -> Vec<Block> {
    blocks
        .iter()
        .filter(|block| !matches!(block, Block::List(list) if list.items.is_empty()))
        .filter(|block| !matches!(block, Block::Quote(quote) if quote.blocks.is_empty()))
        .map(|block| match block {
            Block::Paragraph(paragraph) => {
                Block::Paragraph(Paragraph { style: paragraph.style.clone(), content: normalize(&paragraph.content) })
            }
            Block::List(list) => {
                let mut depth_before: Option<u8> = None;
                let items = list
                    .items
                    .iter()
                    .map(|item| {
                        let depth = depth_before.map_or(0, |before| item.depth.min(before.saturating_add(1)));
                        depth_before = Some(depth);
                        Item { depth, content: normalize(&item.content) }
                    })
                    .collect();
                Block::List(List { ordered: list.ordered, items })
            }
            Block::Quote(quote) => Block::Quote(Quote { style: quote.style.clone(), blocks: normalized_blocks(&quote.blocks) }),
            Block::Kept(kept) => Block::Kept(kept.clone()),
        })
        .collect()
}

fn other(html: &str) -> Block {
    Block::Kept(Kept { kind: KeptKind::Other, html: html.to_owned() })
}

fn first_element(node: &NodeRef, name: &str) -> Option<NodeRef> {
    node.descendants().find(|node| node.as_element().is_some_and(|element| &*element.name.local == name))
}

fn name_of(node: &NodeRef) -> Option<String> {
    node.as_element().map(|element| element.name.local.to_string())
}

fn has_attributes(node: &NodeRef) -> bool {
    node.as_element().is_some_and(|element| !element.attributes.borrow().map.is_empty())
}

fn attributes_within(node: &NodeRef, allowed: &[&str]) -> bool {
    node.as_element().is_some_and(|element| {
        element.attributes.borrow().map.keys().all(|name| allowed.contains(&&*name.local))
    })
}

fn attribute(node: &NodeRef, name: &str) -> Option<String> {
    node.as_element().and_then(|element| element.attributes.borrow().get(name).map(str::to_owned))
}

/// The plain-text footer of a draft read as Proton's footer: the last line of `blocks` that says anything is the
/// SDK's "Sent from Proton Mail." (with its Android and iOS forms), or the words a plain message carries Proton's
/// desktop footer in ([`plain_footer`]: "Sent with Proton Mail secure email.", its link after it in angle brackets),
/// and becomes the kept footer block: the SDK's line as `footer` (Proton's footer as the person's settings make it,
/// [`proton_footer`]), the person's own earlier words as they stand, with the link they carry. So a plain draft
/// begins with the desktop's words, and a plain message with nothing else written is a message with nothing written.
pub fn footer_of_plain(blocks: &mut [Block], footer: &str) {
    let words = |block: &Block| -> Option<String> {
        let Block::Paragraph(paragraph) = block else { return Some("?".to_owned()) };
        let mut words = String::new();
        for inline in &paragraph.content {
            let Inline::Text(text) = inline else { return Some("?".to_owned()) };
            words.push_str(&text.text);
        }
        let words = words.trim();
        (!words.is_empty()).then(|| words.to_owned())
    };
    let Some((at, said)) = blocks.iter().enumerate().rev().find_map(|(at, block)| words(block).map(|said| (at, said))) else { return };
    let html = if matches!(said.as_str(), "Sent from Proton Mail." | "Sent from Proton Mail for Android." | "Sent from Proton Mail for iOS.") {
        footer.to_owned()
    } else if let Some(rest) = said.strip_prefix(PLAIN_FOOTER_WORDS) {
        let rest = rest.trim();
        if rest.is_empty() {
            footer.to_owned()
        } else if let Some(link) = rest.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')).filter(|link| link.starts_with("https://") && !link.contains([' ', '<', '>'])) {
            proton_footer(Some(link), None)
        } else {
            return;
        }
    } else {
        return;
    };
    blocks[at] = Block::Kept(Kept { kind: KeptKind::Footer, html });
}

/// Proton's desktop footer's words, which a plain-text message starts its footer line with.
const PLAIN_FOOTER_WORDS: &str = "Sent with Proton Mail secure email.";

/// The line the SDK writes under the address's signature where Proton's footer goes ("Sent from Proton Mail.", with a
/// link to Proton's site, after the signature's block and its blank lines), read as Proton's footer in the web app's
/// words and block ([`PROTON_FOOTER`]): with the blank line the web app puts between it and a signature with text,
/// none under an empty one. The SDK wrote it as loose text, which showed as the person's own, below the signature.
fn footer_of_the_sdk(blocks: &mut Vec<Block>, footer: &str) {
    let is_footer = |block: &Block| {
        let Block::Paragraph(paragraph) = block else { return false };
        let mut words = String::new();
        let mut linked = false;
        for inline in &paragraph.content {
            let Inline::Text(text) = inline else { return false };
            words.push_str(&text.text);
            linked |= text.link.as_deref().is_some_and(|link| link.starts_with("https://proton.me"));
        }
        linked && matches!(words.trim(), "Sent from Proton Mail." | "Sent from Proton Mail for Android." | "Sent from Proton Mail for iOS.")
    };
    let is_empty = |block: &Block| matches!(block, Block::Paragraph(paragraph) if paragraph.content.is_empty());
    let Some(at) = blocks.iter().position(is_footer) else { return };
    let mut signature = at;
    while signature > 0 && is_empty(&blocks[signature - 1]) {
        signature -= 1;
    }
    let Some(Block::Kept(kept)) = signature.checked_sub(1).map(|index| &blocks[index]) else { return };
    if kept.kind != KeptKind::Signature {
        return;
    }
    let space = if kept.text().trim().is_empty() { Vec::new() } else { vec![Block::Paragraph(Paragraph::default())] };
    let footer = Block::Kept(Kept { kind: KeptKind::Footer, html: footer.to_owned() });
    blocks.splice(signature..=at, space.into_iter().chain(std::iter::once(footer)));
}

fn has_class(node: &NodeRef, classes: &[&str]) -> bool {
    attribute(node, "class").is_some_and(|value| value.split_whitespace().any(|class| classes.contains(&class)))
}

fn is_inline_name(name: &str) -> bool {
    matches!(
        name,
        "b" | "strong" | "i" | "em" | "u" | "a" | "br" | "img" | "span" | "font" | "s" | "strike" | "sub" | "sup"
            | "code" | "small" | "big" | "mark" | "abbr" | "cite" | "q" | "kbd" | "var" | "del" | "ins" | "label"
    )
}

/// A style the model keeps on a paragraph: only a font.
fn is_font_only(style: &str) -> bool {
    style.split(';').map(str::trim).filter(|declaration| !declaration.is_empty()).all(|declaration| {
        declaration
            .split_once(':')
            .is_some_and(|(property, _)| FONT_PROPERTIES.contains(&property.trim().to_ascii_lowercase().as_str()))
    })
}

fn read_blocks(parent: &NodeRef, blocks: &mut Vec<Block>) {
    // Text and inline elements directly in the body (the SDK starts a draft with `<br>`s) form lines, each ended
    // by a `<br>`, as a browser lays them out.
    let mut loose: Vec<NodeRef> = Vec::new();
    for node in parent.children() {
        let inline = node.as_text().is_some() || name_of(&node).is_some_and(|name| is_inline_name(&name));
        if inline {
            loose.push(node);
            continue;
        }
        flush_loose(&mut loose, blocks);
        if node.as_comment().is_some() {
            blocks.push(other(&node.to_string()));
        } else if node.as_element().is_some() {
            blocks.push(read_block(&node));
        }
    }
    flush_loose(&mut loose, blocks);
}

fn flush_loose(loose: &mut Vec<NodeRef>, blocks: &mut Vec<Block>) {
    if loose.is_empty() {
        return;
    }
    let nodes = std::mem::take(loose);
    let only_space = nodes.iter().all(|node| node.as_text().is_some_and(|text| text.borrow().trim().is_empty()));
    if only_space {
        return;
    }
    let mut content = Vec::new();
    let readable = nodes.iter().all(|node| read_inline(node, Marks::default(), None, &mut content));
    if !readable {
        blocks.extend(nodes.iter().map(|node| other(&node.to_string())));
        return;
    }
    // Each `<br>` ends a line; what follows the last one is a line of its own unless it is empty.
    let mut line = Vec::new();
    for inline in collapse_spaces(content) {
        if inline == Inline::Break {
            blocks.push(Block::Paragraph(Paragraph { style: None, content: std::mem::take(&mut line) }));
        } else {
            line.push(inline);
        }
    }
    if !line.is_empty() {
        blocks.push(Block::Paragraph(Paragraph { style: None, content: line }));
    }
}

fn read_block(node: &NodeRef) -> Block {
    if has_class(node, &QUOTE_CLASSES)
        || (name_of(node).as_deref() == Some("blockquote") && attribute(node, "type").as_deref() == Some("cite"))
    {
        return Block::Kept(Kept { kind: KeptKind::Quote, html: node.to_string() });
    }
    if has_class(node, &FOOTER_CLASSES) {
        return Block::Kept(Kept { kind: KeptKind::Footer, html: node.to_string() });
    }
    if has_class(node, &SIGNATURE_CLASSES) {
        return Block::Kept(Kept { kind: KeptKind::Signature, html: node.to_string() });
    }
    let read = match name_of(node).as_deref() {
        Some("div") => read_paragraph(node),
        Some(name @ ("ul" | "ol")) => read_list(node, name == "ol"),
        Some("blockquote") => read_quote(node),
        _ => None,
    };
    read.unwrap_or_else(|| other(&node.to_string()))
}

/// A quote the person made: a `<blockquote>` with at most a style, holding only what the model holds; else it is
/// kept whole, so no part of it is rewritten.
fn read_quote(node: &NodeRef) -> Option<Block> {
    if !attributes_within(node, &["style"]) {
        return None;
    }
    let mut blocks = Vec::new();
    read_blocks(node, &mut blocks);
    if blocks.iter().any(|block| matches!(block, Block::Kept(_))) {
        return None;
    }
    Some(Block::Quote(Quote { style: attribute(node, "style"), blocks }))
}

fn read_paragraph(node: &NodeRef) -> Option<Block> {
    if !attributes_within(node, &["style"]) {
        return None;
    }
    let style = attribute(node, "style");
    if style.as_deref().is_some_and(|style| !is_font_only(style)) {
        return None;
    }
    let content = read_line_content(node)?;
    Some(Block::Paragraph(Paragraph { style, content }))
}

/// The content of a paragraph or list item: its last `<br>` only ends the line, so it is dropped.
fn read_line_content(node: &NodeRef) -> Option<Vec<Inline>> {
    let mut content = Vec::new();
    for child in node.children() {
        if !read_inline(&child, Marks::default(), None, &mut content) {
            return None;
        }
    }
    let mut content = collapse_spaces(content);
    if content.last() == Some(&Inline::Break) {
        content.pop();
    }
    Some(content)
}

fn read_list(node: &NodeRef, ordered: bool) -> Option<Block> {
    let mut items = Vec::new();
    read_items(node, ordered, 0, &mut items)?;
    Some(Block::List(List { ordered, items }))
}

fn read_items(list: &NodeRef, ordered: bool, depth: u8, items: &mut Vec<Item>) -> Option<()> {
    if has_attributes(list) {
        return None;
    }
    for child in list.children() {
        if child.as_text().is_some_and(|text| text.borrow().trim().is_empty()) {
            continue;
        }
        if name_of(&child).as_deref() != Some("li") || has_attributes(&child) {
            return None;
        }
        // An item's text, then at most one nested list of the same kind, last.
        let nested_name = if ordered { "ol" } else { "ul" };
        let mut nested = None;
        let mut content = Vec::new();
        for part in child.children() {
            if nested.is_some() {
                if part.as_text().is_some_and(|text| text.borrow().trim().is_empty()) {
                    continue;
                }
                return None;
            }
            if name_of(&part).as_deref() == Some(nested_name) {
                nested = Some(part);
            } else if !read_inline(&part, Marks::default(), None, &mut content) {
                return None;
            }
        }
        let mut content = collapse_spaces(content);
        if content.last() == Some(&Inline::Break) {
            content.pop();
        }
        items.push(Item { depth, content });
        if let Some(nested) = nested {
            read_items(&nested, ordered, depth.checked_add(1)?, items)?;
        }
    }
    Some(())
}

/// Reads one inline node into `content`, or says the model cannot hold it.
fn read_inline(node: &NodeRef, marks: Marks, link: Option<&str>, content: &mut Vec<Inline>) -> bool {
    if let Some(text) = node.as_text() {
        content.push(Inline::Text(Text { text: text.borrow().clone(), marks, link: link.map(str::to_owned) }));
        return true;
    }
    let Some(name) = name_of(node) else { return false };
    let mut marks = marks;
    let mut link = link.map(str::to_owned);
    match name.as_str() {
        "br" if !has_attributes(node) => {
            content.push(Inline::Break);
            return true;
        }
        "img" if link.is_none() && attributes_within(node, &["src", "alt"]) => {
            let Some(cid) = attribute(node, "src").and_then(|src| src.strip_prefix("cid:").map(str::to_owned)) else {
                return false;
            };
            content.push(Inline::Picture(Picture { cid, alt: attribute(node, "alt") }));
            return true;
        }
        "b" | "strong" if !has_attributes(node) => marks.bold = true,
        "i" | "em" if !has_attributes(node) => marks.italic = true,
        "u" if !has_attributes(node) => marks.underline = true,
        "s" | "strike" if !has_attributes(node) => marks.strike = true,
        "a" if link.is_none() && attributes_within(node, &["href", "target", "rel"]) => {
            let Some(href) = attribute(node, "href") else { return false };
            if !LINK_SCHEMES.iter().any(|scheme| href.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme))) {
                return false;
            }
            link = Some(href);
        }
        _ => return false,
    }
    node.children().all(|child| read_inline(&child, marks, link.as_deref(), content))
}

fn is_collapsible(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// Spaces as a browser shows them: a run of spaces, tabs and newlines is one space, none at the start or end of a
/// line. A no-break space (how Cera writes the spaces that would collapse) is a space that stays.
fn collapse_spaces(content: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    // The run a pending space belongs to; written only if something follows on the line.
    let mut pending: Option<usize> = None;
    let mut line_start = true;
    let mut after_space = false;
    for inline in content {
        match inline {
            Inline::Text(text) => {
                out.push(Inline::Text(Text { text: String::new(), marks: text.marks, link: text.link }));
                let index = out.len() - 1;
                for character in text.text.chars() {
                    if is_collapsible(character) {
                        if !line_start && !after_space {
                            pending = Some(index);
                            after_space = true;
                        }
                        continue;
                    }
                    flush_pending(&mut out, &mut pending);
                    let Inline::Text(run) = &mut out[index] else { unreachable!("pushed above") };
                    run.text.push(if character == '\u{a0}' { ' ' } else { character });
                    line_start = false;
                    after_space = false;
                }
            }
            Inline::Break => {
                pending = None;
                out.push(Inline::Break);
                line_start = true;
                after_space = false;
            }
            Inline::Picture(picture) => {
                flush_pending(&mut out, &mut pending);
                out.push(Inline::Picture(picture));
                line_start = false;
                after_space = false;
            }
        }
    }
    normalize(&out)
}

fn flush_pending(out: &mut [Inline], pending: &mut Option<usize>) {
    if let Some(index) = pending.take()
        && let Some(Inline::Text(run)) = out.get_mut(index)
    {
        run.text.push(' ');
    }
}

fn normalize(content: &[Inline]) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for inline in content {
        match inline {
            Inline::Text(text) if text.text.is_empty() => {}
            Inline::Text(text) => {
                if let Some(Inline::Text(before)) = out.last_mut()
                    && before.marks == text.marks
                    && before.link == text.link
                {
                    before.text.push_str(&text.text);
                } else {
                    out.push(inline.clone());
                }
            }
            _ => out.push(inline.clone()),
        }
    }
    out
}

/// A paragraph's or item's content as plain text, a break as a new line.
fn line_text(content: &[Inline]) -> String {
    let mut line = String::new();
    for inline in content {
        match inline {
            Inline::Text(text) => {
                line.push_str(&text.text);
                if let Some(link) = &text.link
                    && link.strip_prefix("mailto:").unwrap_or(link) != text.text
                {
                    line.push_str(&format!(" <{link}>"));
                }
            }
            Inline::Break => line.push('\n'),
            Inline::Picture(picture) => line.push_str(picture.alt.as_deref().unwrap_or("")),
        }
    }
    line
}

fn write_list(html: &mut String, list: &List) {
    let tag = if list.ordered { "ol" } else { "ul" };
    let mut open: Vec<u8> = Vec::new();
    for item in &list.items {
        // Never deeper than one past the item before, nor shallower than the top.
        let depth = open.last().map_or(0, |last| item.depth.min(last.saturating_add(1)));
        if open.last().is_some_and(|last| depth > *last) {
            html.push_str(&format!("<{tag}>"));
            open.push(depth);
        } else {
            while open.last().is_some_and(|last| *last > depth) {
                html.push_str(&format!("</li></{tag}>"));
                open.pop();
            }
            if open.is_empty() {
                html.push_str(&format!("<{tag}>"));
                open.push(depth);
            } else {
                html.push_str("</li>");
            }
        }
        html.push_str("<li>");
        write_line_content(html, &item.content);
    }
    while open.pop().is_some() {
        html.push_str(&format!("</li></{tag}>"));
    }
}

/// A line's content, ended by a `<br>` when it would otherwise be empty or end in a break, as browsers need.
fn write_line_content(html: &mut String, content: &[Inline]) {
    let content = normalize(content);
    let mut line_start = true;
    let mut after_space = false;
    for (index, inline) in content.iter().enumerate() {
        match inline {
            Inline::Text(text) => {
                let mut opened = Vec::new();
                if let Some(link) = &text.link {
                    html.push_str("<a href=\"");
                    escape_into(html, link, true);
                    html.push_str("\">");
                    opened.push("</a>");
                }
                for (on, open, close) in [
                    (text.marks.bold, "<b>", "</b>"),
                    (text.marks.italic, "<i>", "</i>"),
                    (text.marks.underline, "<u>", "</u>"),
                    (text.marks.strike, "<s>", "</s>"),
                ] {
                    if on {
                        html.push_str(open);
                        opened.push(close);
                    }
                }
                let line_ends_after = matches!(content.get(index + 1), None | Some(Inline::Break));
                let characters: Vec<char> = text.text.chars().collect();
                for (at, character) in characters.iter().enumerate() {
                    let character = if matches!(character, '\t' | '\n' | '\r') { ' ' } else { *character };
                    if character == ' ' {
                        let at_line_end = line_ends_after && at + 1 == characters.len();
                        if line_start || after_space || at_line_end {
                            html.push_str("&nbsp;");
                        } else {
                            html.push(' ');
                        }
                        after_space = true;
                    } else {
                        escape_char_into(html, character, false);
                        after_space = false;
                    }
                    line_start = false;
                }
                for close in opened.iter().rev() {
                    html.push_str(close);
                }
            }
            Inline::Break => {
                html.push_str("<br>");
                line_start = true;
                after_space = false;
            }
            Inline::Picture(picture) => {
                html.push_str("<img src=\"cid:");
                escape_into(html, &picture.cid, true);
                html.push('"');
                if let Some(alt) = &picture.alt {
                    html.push_str(" alt=\"");
                    escape_into(html, alt, true);
                    html.push('"');
                }
                html.push('>');
                line_start = false;
                after_space = false;
            }
        }
    }
    if content.is_empty() || content.last() == Some(&Inline::Break) {
        html.push_str("<br>");
    }
}

fn escape_into(html: &mut String, text: &str, attribute: bool) {
    for character in text.chars() {
        escape_char_into(html, character, attribute);
    }
}

fn escape_char_into(html: &mut String, character: char, attribute: bool) {
    match character {
        '&' => html.push_str("&amp;"),
        '<' => html.push_str("&lt;"),
        '>' => html.push_str("&gt;"),
        '"' if attribute => html.push_str("&quot;"),
        '\u{a0}' => html.push_str("&nbsp;"),
        _ => html.push(character),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_a_paragraph_per_line() {
        let document = Document::from_text("Hello,\n\nA < B & C.\n");
        assert_eq!(document.blocks.len(), 3);
        assert_eq!(document.to_html(), "<div>Hello,</div><div><br></div><div>A &lt; B &amp; C.</div>");
        assert_eq!(document.to_text(), "Hello,\n\nA < B & C.");
    }

    #[test]
    fn a_document_as_plain_text() {
        let html = "<div>See <a href=\"https://proton.me\">Proton</a> and <b>this</b>.</div>\
                    <ol><li>One</li><li>Two<ol><li>Deeper</li></ol></li></ol>\
                    <blockquote class=\"protonmail_quote\"><div>Earlier words.</div></blockquote>";
        let text = Document::from_html(html).to_text();
        assert_eq!(text, "See Proton <https://proton.me> and this.\n1. One\n2. Two\n  1. Deeper\nEarlier words.");
    }
    use crate::testing::Random;

    /// Switching to plain text asks first only when something would be lost, and says what.
    #[test]
    fn what_plain_text_loses() {
        assert!(Document::from_text("Hello,\n\nplain words").plain_loss().is_none());
        let html = "<div>See <b>this</b>.</div><div><img src=\"cid:a\"></div><div><img src=\"cid:b\"></div>\
                    <div class=\"protonmail_signature_block\">Jane</div>";
        let loss = Document::from_html(html).plain_loss();
        assert_eq!(loss, PlainLoss { formatting: true, pictures: 2, kept: false });
        assert_eq!(loss.words(), "The formatting is lost, and the 2 pictures in the text are removed.");
        // The signature alone loses nothing worth asking about.
        assert!(Document::from_html("<div>Hi</div><div class=\"protonmail_signature_block\"><a href=\"https://proton.me\">Proton</a></div>").plain_loss().is_none());
        let reply = Document::from_html("<div>Yes.</div><div class=\"protonmail_quote\">On Monday:<blockquote>Hello</blockquote></div>");
        assert_eq!(reply.plain_loss().words(), "The quoted message becomes plain text.");
        // A plain draft's own quote stays as it was.
        assert!(crate::drafts::plain_document("Yes.\n\n-------- Original Message --------\nHello", PROTON_FOOTER).plain_loss().is_none());
    }

    /// An HTML reply's quote written as plain text keeps its lines, with the SDK's line first, so it reads back as a
    /// quote and not as the person's own paragraphs.
    #[test]
    fn an_html_quote_as_plain_text_keeps_its_lines() {
        let html = "<div>Yes.</div><div class=\"protonmail_quote\"><br><br>-------- Original Message --------<br>\
                    On Monday, Anna wrote:<br><blockquote class=\"protonmail_quote\">Hello<br>there</blockquote></div>";
        let text = Document::from_html(html).to_text();
        assert_eq!(text, "Yes.\n-------- Original Message --------\nOn Monday, Anna wrote:\nHello\nthere");
        let back = crate::drafts::plain_document(&text, PROTON_FOOTER);
        assert!(matches!(back.blocks.last(), Some(Block::Kept(kept)) if kept.kind == KeptKind::Quote));
        assert_eq!(back.to_text(), text);
    }

    /// A plain-text message carries Proton's desktop footer, its link written out after it (D-0092), in place of the
    /// SDK's "Sent from Proton Mail.", and reads back as the footer.
    #[test]
    fn a_plain_message_carries_the_desktop_footer_with_its_link_written_out() {
        let referral = proton_footer(Some("https://pr.tn/ref/ABC"), None);
        let begun = crate::drafts::plain_document("\n\n\ncheers, jerry\n\nSent from Proton Mail.", &referral);
        assert!(matches!(begun.blocks.last(), Some(Block::Kept(kept)) if kept.kind == KeptKind::Footer && kept.html == referral));
        assert_eq!(begun.to_text(), "\n\n\ncheers, jerry\n\nSent with Proton Mail secure email. <https://pr.tn/ref/ABC>");
        // Nothing else written: nothing written.
        assert!(crate::drafts::plain_document("\n\n\nSent from Proton Mail.", PROTON_FOOTER).is_blank());
        // As saved, it reads back the same; the person's words between stay.
        let saved = "Hi\n\nSent with Proton Mail secure email. <https://proton.me/mail/home>";
        let back = crate::drafts::plain_document(saved, &referral);
        assert_eq!(back.to_text(), saved, "a footer already written is kept as it was");
        assert!(matches!(back.blocks.last(), Some(Block::Kept(kept)) if kept.html == PROTON_FOOTER));
        assert!(!back.is_blank());
        // The home page's link, the web app's own words, no referral.
        assert_eq!(crate::drafts::plain_document("\nSent from Proton Mail.", PROTON_FOOTER).to_text(), "\nSent with Proton Mail secure email. <https://proton.me/mail/home>");
        // Only the last line of what is written counts, and only these words.
        let own = "Sent from Proton Mail.\nSee you";
        assert_eq!(crate::drafts::plain_document(own, PROTON_FOOTER).to_text(), own);
        assert_eq!(crate::drafts::plain_document("Sent with Proton Mail secure email. and more", PROTON_FOOTER).to_text(), "Sent with Proton Mail secure email. and more");
        // Rich to plain: the footer loses nothing and is the same line.
        let rich = Document::from_html_footed("<div>Hi</div><div><br></div><div class=\"protonmail_signature_block-proton\">Sent with <a href=\"https://proton.me/mail/home\">Proton Mail</a> secure email.</div>", PROTON_FOOTER);
        assert!(rich.plain_loss().is_none());
        assert_eq!(rich.to_text(), "Hi\n\nSent with Proton Mail secure email. <https://proton.me/mail/home>");
    }

    const FONT: &str = "font-family: Arial, sans-serif; font-size: 14px;";

    fn text(text: &str) -> Inline {
        Inline::Text(Text { text: text.into(), ..Text::default() })
    }

    fn styled(text: &str, bold: bool, italic: bool, underline: bool) -> Inline {
        Inline::Text(Text { text: text.into(), marks: Marks { bold, italic, underline, strike: false }, link: None })
    }

    fn paragraph(content: Vec<Inline>) -> Block {
        Block::Paragraph(Paragraph { style: Some(FONT.into()), content })
    }

    fn bare(content: Vec<Inline>) -> Block {
        Block::Paragraph(Paragraph { style: None, content })
    }

    #[test]
    fn writes_paragraphs_as_the_web_composer_does() {
        let document = Document {
            blocks: vec![
                paragraph(vec![text("Hi Anna,")]),
                paragraph(vec![]),
                paragraph(vec![text("See "), styled("this", true, false, false), text(".")]),
            ],
        };
        assert_eq!(
            document.to_html(),
            format!("<div style=\"{FONT}\">Hi Anna,</div><div style=\"{FONT}\"><br></div><div style=\"{FONT}\">See <b>this</b>.</div>")
        );
        assert_eq!(Document::from_html(&document.to_html()), document);
    }

    #[test]
    fn reads_a_new_draft_from_the_sdk() {
        // What the SDK starts a reply with: blank lines, the signature, the quote.
        let html = "<br><br><br><div class=\"protonmail_signature_block-user\"><b>Jakob</b></div>\
                    <div class=\"protonmail_quote\"><br><br>-------- Original Message --------<br>\
                    On Monday, Anna wrote:<br><blockquote class=\"protonmail_quote\">Hello</blockquote></div>";
        let document = Document::from_html(html);
        assert_eq!(document.blocks.len(), 5);
        assert_eq!(document.blocks[..3], [bare(vec![]), bare(vec![]), bare(vec![])]);
        let Block::Kept(signature) = &document.blocks[3] else { panic!("{:?}", document.blocks[3]) };
        assert_eq!(signature.kind, KeptKind::Signature);
        assert_eq!(signature.html, "<div class=\"protonmail_signature_block-user\"><b>Jakob</b></div>");
        let Block::Kept(quote) = &document.blocks[4] else { panic!("{:?}", document.blocks[4]) };
        assert_eq!(quote.kind, KeptKind::Quote);
        assert!(quote.html.contains("<blockquote class=\"protonmail_quote\">Hello</blockquote>"));
        // Writing it back keeps the kept blocks as they were.
        let again = Document::from_html(&document.to_html());
        assert_eq!(again, document);
    }

    #[test]
    fn reads_the_sdks_line_under_the_signature_as_protons_footer() {
        // A free plan's new message with no address signature, as the SDK starts it (`get_full_signature`).
        let html = "<br><br><br><div class=\"protonmail_signature_block-user\"></div><br><br>\
                    Sent from <a target=\"_blank\" href=\"https://proton.me/mail/home\">Proton Mail</a>.";
        let document = Document::from_html(html);
        let footer = Block::Kept(Kept { kind: KeptKind::Footer, html: PROTON_FOOTER.to_owned() });
        let signature = Block::Kept(Kept { kind: KeptKind::Signature, html: "<div class=\"protonmail_signature_block-user\"></div>".to_owned() });
        assert_eq!(document.blocks, [bare(vec![]), bare(vec![]), bare(vec![]), signature, footer.clone()], "no blank line under an empty signature");
        assert!(document.is_blank(), "a new message with nothing but Proton's footer is blank");
        assert_eq!(Kept { kind: KeptKind::Footer, html: PROTON_FOOTER.to_owned() }.text(), "Sent with Proton Mail secure email.");
        // Written back, it is the web app's block, read as the footer again.
        assert_eq!(Document::from_html(&document.to_html()), document);
        // Under a signature with text, one blank line between, as the web app leaves.
        let html = "<br><div class=\"protonmail_signature_block-user\">Jakob</div><br><br>\
                    Sent from <a href=\"https://proton.me/mail/home\">Proton Mail</a>.<div class=\"protonmail_quote\">q</div>";
        let document = Document::from_html(html);
        assert!(matches!(&document.blocks[1], Block::Kept(kept) if kept.kind == KeptKind::Signature));
        assert_eq!(document.blocks[2], bare(vec![]));
        assert_eq!(document.blocks[3], footer);
        assert!(matches!(&document.blocks[4], Block::Kept(kept) if kept.kind == KeptKind::Quote));
        // The person's own words are never taken: the same line with no signature above it stays theirs.
        let own = Document::from_html("Sent from <a href=\"https://proton.me/mail/home\">Proton Mail</a>.");
        assert!(matches!(&own.blocks[0], Block::Paragraph(_)));
    }

    #[test]
    fn the_footer_links_as_the_persons_proton_setting_says() {
        // As the web app's `getProtonMailSignature`: the home page unless the referral link is on, Proton's own text
        // when given.
        assert_eq!(proton_footer(None, None), PROTON_FOOTER);
        let referral = proton_footer(Some("https://pr.tn/ref/ABC123"), None);
        assert_eq!(referral, "<div class=\"protonmail_signature_block-proton\">Sent with <a href=\"https://pr.tn/ref/ABC123\" target=\"_blank\">Proton Mail</a> secure email.</div>");
        assert_eq!(proton_footer(Some(" "), None), PROTON_FOOTER, "an empty referral link is none");
        assert_eq!(proton_footer(Some("javascript:alert(1)"), None), PROTON_FOOTER, "only a web address is a link");
        assert_eq!(proton_footer(Some("https://pr.tn/ref/A\"B"), None).matches('"').count(), 6, "a quote in the link is escaped");
        let content = proton_footer(Some("https://pr.tn/ref/ABC123"), Some("Sent with <a href=\"https://proton.me\">Proton</a>."));
        assert_eq!(content, "<div class=\"protonmail_signature_block-proton\">Sent with <a href=\"https://proton.me\">Proton</a>.</div>");
        // The SDK's line becomes the person's footer, and is read back as it was written.
        let html = "<br><div class=\"protonmail_signature_block-user\"></div><br><br>\
                    Sent from <a target=\"_blank\" href=\"https://proton.me/mail/home\">Proton Mail</a>.";
        let document = Document::from_html_footed(html, &referral);
        assert_eq!(document.blocks.last(), Some(&Block::Kept(Kept { kind: KeptKind::Footer, html: referral.clone() })));
        assert!(document.is_blank(), "the footer is not something written");
        assert_eq!(Document::from_html(&document.to_html()), document, "a saved footer is kept as written, whatever the setting now");
        assert_eq!(Kept { kind: KeptKind::Footer, html: referral }.text(), "Sent with Proton Mail secure email.");
    }

    #[test]
    fn loose_lines_end_at_each_break() {
        let document = Document::from_html("first<br>second<br><br>Sent from <a href=\"https://proton.me\">Proton Mail</a>.");
        assert_eq!(
            document.blocks,
            [
                bare(vec![text("first")]),
                bare(vec![text("second")]),
                bare(vec![]),
                bare(vec![
                    text("Sent from "),
                    Inline::Text(Text { text: "Proton Mail".into(), marks: Marks::default(), link: Some("https://proton.me".into()) }),
                    text("."),
                ]),
            ]
        );
    }

    #[test]
    fn keeps_what_the_model_cannot_hold() {
        let cases = [
            "<table><tr><td>cell</td></tr></table>",
            "<div style=\"color: red;\">red</div>",
            "<div><span style=\"color: red\">red</span></div>",
            "<div><a href=\"javascript:alert(1)\">x</a></div>",
            "<div><img src=\"https://example.com/tracker.png\"></div>",
            "<div class=\"x\">classed</div>",
            "<p>a paragraph element</p>",
            "<h1>Heading</h1>",
            "<ul><li><div>block in item</div></li></ul>",
            "<ul><li>a<ol><li>mixed nesting</li></ol></li></ul>",
            "<div><div>nested</div></div>",
            "<blockquote type=\"cite\">another client's quote</blockquote>",
        ];
        for html in cases {
            let document = Document::from_html(html);
            assert!(
                matches!(document.blocks.as_slice(), [Block::Kept(_)]),
                "{html} became {:?}",
                document.blocks
            );
            // Written back, it reads the same.
            assert_eq!(Document::from_html(&document.to_html()), document, "{html}");
        }
        let Block::Kept(quote) = &Document::from_html(cases[11]).blocks[0] else { unreachable!() };
        assert_eq!(quote.kind, KeptKind::Quote);
    }

    #[test]
    fn a_whole_document_keeps_its_styles_and_a_styled_body_is_kept_whole() {
        let html = "<html><head><title>x</title><style>p { color: red }</style></head><body><div>hi</div></body></html>";
        let document = Document::from_html(html);
        assert_eq!(
            document.blocks,
            [
                Block::Kept(Kept { kind: KeptKind::Other, html: "<style>p { color: red }</style>".into() }),
                bare(vec![text("hi")]),
            ]
        );
        let styled_body = "<html><body style=\"background: black\"><div>hi</div></body></html>";
        assert_eq!(Document::from_html(styled_body).blocks, [other(styled_body)]);
    }

    #[test]
    fn spaces_survive_as_typed() {
        for typed in ["  two at the start", "two  in the middle", "at the end ", "   ", "a \u{a0} b", "x"] {
            let document = Document { blocks: vec![paragraph(vec![text(typed)])] };
            let expected = typed.replace('\u{a0}', " ");
            let read = Document::from_html(&document.to_html());
            assert_eq!(read, Document { blocks: vec![paragraph(vec![text(&expected)])] }, "{typed:?} as {}", document.to_html());
        }
    }

    #[test]
    fn reads_spaces_as_a_browser_shows_them() {
        let document = Document::from_html("<div>\n   Hello,\n   <b> world </b> !\n</div>");
        assert_eq!(document.blocks, [bare(vec![text("Hello, "), styled("world ", true, false, false), text("!")])]);
    }

    #[test]
    fn writes_and_reads_nested_lists() {
        let list = Block::List(List {
            ordered: false,
            items: vec![
                Item { depth: 0, content: vec![text("one")] },
                Item { depth: 1, content: vec![text("one a")] },
                Item { depth: 2, content: vec![text("one a i")] },
                Item { depth: 0, content: vec![text("two")] },
                Item { depth: 0, content: vec![] },
            ],
        });
        let document = Document { blocks: vec![list] };
        assert_eq!(
            document.to_html(),
            "<ul><li>one<ul><li>one a<ul><li>one a i</li></ul></li></ul></li><li>two</li><li><br></li></ul>"
        );
        assert_eq!(Document::from_html(&document.to_html()), document);
    }

    #[test]
    fn escapes_text_and_addresses() {
        let document = Document {
            blocks: vec![paragraph(vec![
                text("1 < 2 & \"quotes\""),
                Inline::Text(Text {
                    text: "link".into(),
                    marks: Marks::default(),
                    link: Some("https://example.com/?a=1&b=\"2\"".into()),
                }),
                Inline::Picture(Picture { cid: "pic\"1".into(), alt: Some("a <cat>".into()) }),
            ])],
        };
        let html = document.to_html();
        assert!(html.contains("1 &lt; 2 &amp; \"quotes\""), "{html}");
        assert!(html.contains("href=\"https://example.com/?a=1&amp;b=&quot;2&quot;\""), "{html}");
        assert_eq!(Document::from_html(&html), document);
    }

    fn random_content(random: &mut Random) -> Vec<Inline> {
        let words = ["a", "Hej", "æøå", "1 < 2", "&amp;", "\"q\"", "tab", "x y", "emoji 🙂", "<b>"];
        let mut content = Vec::new();
        for _ in 0..random.below(6) {
            content.push(match random.below(8) {
                0 => Inline::Break,
                1 => Inline::Picture(Picture { cid: format!("c{}", random.below(9)), alt: None }),
                _ => {
                    let mut text = String::new();
                    for _ in 0..1 + random.below(3) {
                        if random.below(3) == 0 {
                            text.push(' ');
                        }
                        text.push_str(words[random.below(words.len() as u64) as usize]);
                        if random.below(3) == 0 {
                            text.push(' ');
                        }
                    }
                    let marks = Marks {
                        bold: random.below(2) == 0,
                        italic: random.below(3) == 0,
                        underline: random.below(4) == 0,
                        strike: random.below(5) == 0,
                    };
                    let link = (random.below(4) == 0).then(|| format!("https://e.x/{}", random.below(3)));
                    Inline::Text(Text { text, marks, link })
                }
            });
        }
        content
    }

    // Any document the model holds reads back as itself.
    #[test]
    fn every_document_survives_html() {
        let mut random = Random::new(11);
        for _ in 0..2_000 {
            let mut blocks = Vec::new();
            for _ in 0..random.below(5) {
                blocks.push(match random.below(5) {
                    0 => {
                        let ordered = random.below(2) == 0;
                        let mut items = Vec::new();
                        for _ in 0..1 + random.below(4) {
                            let depth = random.below(3) as u8;
                            items.push(Item { depth, content: random_content(&mut random) });
                        }
                        Block::List(List { ordered, items })
                    }
                    1 => Block::Kept(Kept { kind: KeptKind::Quote, html: "<div class=\"protonmail_quote\">q</div>".into() }),
                    2 => Block::Quote(Quote {
                        style: Some(QUOTE_STYLE.into()),
                        blocks: vec![Block::Paragraph(Paragraph { style: None, content: random_content(&mut random) })],
                    }),
                    _ => Block::Paragraph(Paragraph { style: Some(FONT.into()), content: random_content(&mut random) }),
                });
            }
            let document = Document { blocks }.normalized();
            let html = document.to_html();
            assert_eq!(Document::from_html(&html), document, "{html}");
        }
    }

    #[test]
    fn strikethrough_reads_and_writes_as_roosterjs_does() {
        let document = Document::from_html("<div><s>gone</s> and <strike>old</strike></div>");
        let struck = |words: &str| Inline::Text(Text { text: words.into(), marks: Marks { strike: true, ..Marks::default() }, link: None });
        assert_eq!(document.blocks, [bare(vec![struck("gone"), text(" and "), struck("old")])]);
        assert_eq!(document.to_html(), "<div><s>gone</s> and <s>old</s></div>");
    }

    #[test]
    fn the_persons_quote_is_read_and_another_clients_is_kept() {
        let mine = Document::from_html("<blockquote style=\"border-left: 3px solid red\"><div>said</div><ul><li>x</li></ul></blockquote>");
        let [Block::Quote(quote)] = mine.blocks.as_slice() else { panic!("{:?}", mine.blocks) };
        assert_eq!(quote.style.as_deref(), Some("border-left: 3px solid red"));
        assert_eq!(quote.blocks.len(), 2);
        assert_eq!(Document::from_html(&mine.to_html()), mine);
        assert_eq!(mine.to_text(), "> said\n> - x");
        // Anything in it the model cannot hold keeps the whole quote as it was.
        let foreign = "<blockquote><table><tr><td>x</td></tr></table></blockquote>";
        assert!(matches!(Document::from_html(foreign).blocks.as_slice(), [Block::Kept(kept)] if kept.kind == KeptKind::Other));
        let classed = "<blockquote class=\"x\"><div>y</div></blockquote>";
        assert!(matches!(Document::from_html(classed).blocks.as_slice(), [Block::Kept(_)]));
    }

    #[test]
    fn blank_is_nothing_written_outside_kept_blocks() {
        let new = Document::from_html("<br><br><br><div class=\"protonmail_signature_block\">Jane</div>");
        assert!(new.is_blank());
        let typed = Document::from_html("<div> x </div><div class=\"protonmail_signature_block\">Jane</div>");
        assert!(!typed.is_blank());
        let pictured = Document { blocks: vec![bare(vec![Inline::Picture(Picture { cid: "c".into(), alt: None })])] };
        assert!(!pictured.is_blank());
        let quoted = Document { blocks: vec![Block::Quote(Quote { style: None, blocks: vec![bare(vec![text("q")])] })] };
        assert!(!quoted.is_blank());
    }

    #[test]
    fn a_signature_is_swapped_where_it_was() {
        let signature = |name: &str| Block::Kept(Kept { kind: KeptKind::Signature, html: format!("<div class=\"protonmail_signature_block\">{name}</div>") });
        let written = Document { blocks: vec![bare(vec![text("Hi")]), signature("Jane"), bare(vec![text("after")])] };
        let other = Document { blocks: vec![bare(vec![]), signature("John")] };
        let swapped = written.with_signature_of(&other);
        assert_eq!(swapped.blocks, [bare(vec![text("Hi")]), signature("John"), bare(vec![text("after")])]);
        let none = Document { blocks: vec![bare(vec![text("Hi")])] };
        assert_eq!(none.with_signature_of(&other).blocks, [bare(vec![text("Hi")]), signature("John")]);
        assert_eq!(swapped.with_signature_of(&Document::default()).blocks, [bare(vec![text("Hi")]), bare(vec![text("after")])]);
    }

    #[test]
    fn a_kept_block_shows_as_its_lines() {
        let quote = Kept {
            kind: KeptKind::Quote,
            html: "<div class=\"protonmail_quote\">\n  On Monday, Anna wrote:<br><blockquote>Hello\n there<div>Second</div></blockquote></div>".into(),
        };
        assert_eq!(quote.text(), "On Monday, Anna wrote:\nHello there\nSecond");
    }
}
