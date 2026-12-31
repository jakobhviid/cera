//! The composer's document as the lines a native text view shows (`GtkTextView` on GNOME, `NSTextView` on the Mac),
//! and back: what a platform needs to edit a [`Document`] without knowing its blocks.
//!
//! A text view holds lines of text with marks over ranges of characters; what a line is (a paragraph, an item of a
//! list at a depth, a kept block shown as its text) and how deeply the person quoted it are the line's own. The
//! platform keeps each line's [`Line::kind`] and [`Line::quote`] beside its text, puts each line's runs in with their
//! marks and link, and gives the lines back in order; [`Document::from_lines`] groups them into blocks again: items
//! that follow one another into a list, quoted lines into quotes, a kept block's line into the block as it was read.
//!
//! A quote the person made comes back with Cera's look ([`super::QUOTE_STYLE`]), whatever look it was read with; a
//! kept block is never inside one, and a line that came from a kept block gives back the kept block untouched.

use super::{Block, Document, Inline, Item, Kept, List, Paragraph, QUOTE_STYLE, Quote};

pub use cera_wire::composer::{DEEPEST, indented, quoted};

/// One line of a text view: a paragraph, an item, or a kept block's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    /// How deeply the person quoted it: 0 for not; always 0 for a kept block.
    pub quote: u8,
    /// Its runs, breaks and pictures; empty for a kept block, whose text the platform shows from [`Kept::text`].
    pub content: Vec<Inline>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// A paragraph, with its font as read (none for a new one).
    Paragraph { style: Option<String> },
    /// An item of a list, numbered or not, nested `depth` deep.
    Item { ordered: bool, depth: u8 },
    /// A block the model keeps as it was: shown as its text, never edited, given back whole.
    Kept(Kept),
}

impl LineKind {
    /// A paragraph as a new line has it.
    pub const PARAGRAPH: Self = Self::Paragraph { style: None };

    /// The kind of a line made by breaking this one (Return): the same, but a kept block's is a paragraph.
    #[must_use]
    pub fn continued(&self) -> Self {
        match self {
            Self::Kept(_) => Self::PARAGRAPH,
            other => other.clone(),
        }
    }
}

impl Line {
    /// A new, empty paragraph.
    pub fn paragraph() -> Self {
        Self { kind: LineKind::PARAGRAPH, quote: 0, content: Vec::new() }
    }
}

impl Document {
    /// The document as lines, in order.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        push_lines(&self.blocks, 0, &mut lines);
        lines
    }

    /// The document the lines say: items that follow one another (of one kind, at one quote level) as one list,
    /// quoted lines as quotes, a kept block's line as that block. A platform gives one line for a kept block, however
    /// many lines its text takes in the view.
    pub fn from_lines(lines: &[Line]) -> Self {
        // A kept block is never quoted: its lines count as unquoted.
        let lines: Vec<Line> = lines
            .iter()
            .map(|line| match line.kind {
                LineKind::Kept(_) => Line { quote: 0, ..line.clone() },
                _ => line.clone(),
            })
            .collect();
        Self { blocks: blocks_of(&lines, 0) }.normalized()
    }
}

fn push_lines(blocks: &[Block], quote: u8, lines: &mut Vec<Line>) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => lines.push(Line {
                kind: LineKind::Paragraph { style: paragraph.style.clone() },
                quote,
                content: paragraph.content.clone(),
            }),
            Block::List(list) => lines.extend(list.items.iter().map(|item| Line {
                kind: LineKind::Item { ordered: list.ordered, depth: item.depth },
                quote,
                content: item.content.clone(),
            })),
            Block::Quote(inner) => push_lines(&inner.blocks, quote.saturating_add(1), lines),
            Block::Kept(kept) => lines.push(Line { kind: LineKind::Kept(kept.clone()), quote: 0, content: Vec::new() }),
        }
    }
}

/// The blocks of `lines`, every one quoted at least `level` deep.
fn blocks_of(lines: &[Line], level: u8) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = &lines[at];
        if line.quote > level {
            let end = at + lines[at..].iter().take_while(|line| line.quote > level).count();
            blocks.push(Block::Quote(Quote { style: Some(QUOTE_STYLE.to_owned()), blocks: blocks_of(&lines[at..end], level + 1) }));
            at = end;
            continue;
        }
        match &line.kind {
            LineKind::Paragraph { style } => {
                blocks.push(Block::Paragraph(Paragraph { style: style.clone(), content: line.content.clone() }));
                at += 1;
            }
            LineKind::Item { ordered, .. } => {
                let mut items = Vec::new();
                while let Some(LineKind::Item { ordered: same, depth }) = lines.get(at).filter(|next| next.quote == level).map(|next| &next.kind)
                    && same == ordered
                {
                    items.push(Item { depth: *depth, content: lines[at].content.clone() });
                    at += 1;
                }
                blocks.push(Block::List(List { ordered: *ordered, items }));
            }
            LineKind::Kept(kept) => {
                blocks.push(Block::Kept(kept.clone()));
                at += 1;
            }
        }
    }
    blocks
}

/// The items' markers by line, as a text view draws them in the margin: "•", "◦", "▪" by depth, or the number within
/// its list ("1."), counted as [`Document::from_lines`] groups them: items following one another at one quote level,
/// of one kind. Each line is given as its list (`Some((ordered, depth))` for an item, none for anything else) and its
/// quote level.
pub fn markers(lines: impl IntoIterator<Item = (Option<(bool, u8)>, u8)>) -> Vec<Option<String>> {
    let mut numbers: Vec<usize> = Vec::new();
    let mut before: Option<(bool, u8)> = None;
    lines
        .into_iter()
        .map(|(item, quote)| match item {
            Some((ordered, depth)) => {
                if before != Some((ordered, quote)) {
                    numbers.clear();
                }
                before = Some((ordered, quote));
                let depth = usize::from(depth);
                numbers.resize(depth + 1, 0);
                numbers[depth] += 1;
                Some(if ordered { format!("{}.", numbers[depth]) } else { ["•", "◦", "▪"][depth % 3].to_owned() })
            }
            None => {
                before = None;
                numbers.clear();
                None
            }
        })
        .collect()
}

impl Line {
    /// The line's list and quote level, as [`markers`] takes them.
    pub fn shape(&self) -> (Option<(bool, u8)>, u8) {
        match self.kind {
            LineKind::Item { ordered, depth } => (Some((ordered, depth)), self.quote),
            _ => (None, self.quote),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quote_and_indent_stop_where_gnome_stopped() {
        use super::{DEEPEST, indented, quoted};
        assert_eq!(quoted(0, true), 1);
        assert_eq!(quoted(DEEPEST, true), DEEPEST);
        assert_eq!(quoted(0, false), 0);
        assert_eq!(indented(0, true, None), Some(0), "the first item has nothing to nest under");
        assert_eq!(indented(0, true, Some(0)), Some(1), "one past the item above");
        assert_eq!(indented(1, true, Some(0)), Some(1), "not two past");
        assert_eq!(indented(2, true, Some(5)), Some(3));
        assert_eq!(indented(DEEPEST, true, Some(DEEPEST)), Some(DEEPEST));
        assert_eq!(indented(2, false, None), Some(1));
        assert_eq!(indented(0, false, None), None, "out of the list");
    }

    use super::*;
    use crate::composer::{KeptKind, Marks, Text};

    fn text(words: &str) -> Inline {
        Inline::Text(Text { text: words.into(), ..Text::default() })
    }

    fn line(kind: LineKind, quote: u8, words: &str) -> Line {
        Line { kind, quote, content: if words.is_empty() { vec![] } else { vec![text(words)] } }
    }

    fn item(ordered: bool, depth: u8) -> LineKind {
        LineKind::Item { ordered, depth }
    }

    #[test]
    fn a_document_survives_its_lines() {
        let html = "<div>Hi,</div><ul><li>one<ul><li>deeper</li></ul></li><li>two</li></ul>\
                    <blockquote style=\"x\"><div>quoted</div><blockquote><div>twice</div></blockquote></blockquote>\
                    <ol><li>first</li></ol><div><br></div>\
                    <div class=\"protonmail_signature_block\">Jane</div>";
        let document = Document::from_html(html);
        let lines = document.lines();
        let quotes: Vec<u8> = lines.iter().map(|line| line.quote).collect();
        assert_eq!(quotes, [0, 0, 0, 0, 1, 2, 0, 0, 0]);
        assert_eq!((&lines[1].kind, &lines[2].kind), (&item(false, 0), &item(false, 1)));
        assert!(matches!(&lines[8].kind, LineKind::Kept(kept) if kept.kind == KeptKind::Signature));
        // Back from the lines, the same, but the person's quotes in Cera's look.
        let again = Document::from_lines(&lines);
        let expected = Document::from_html(&html.replace("style=\"x\"", &format!("style=\"{QUOTE_STYLE}\"")).replace(
            "<blockquote><div>twice",
            &format!("<blockquote style=\"{QUOTE_STYLE}\"><div>twice"),
        ));
        assert_eq!(again, expected);
    }

    #[test]
    fn items_one_after_another_make_one_list() {
        let lines = [
            line(item(false, 0), 0, "a"),
            line(item(false, 1), 0, "b"),
            line(item(true, 0), 0, "one"),
            line(LineKind::PARAGRAPH, 0, "between"),
            line(item(true, 0), 0, "two"),
        ];
        let document = Document::from_lines(&lines);
        assert_eq!(
            document.to_html(),
            "<ul><li>a<ul><li>b</li></ul></li></ul><ol><li>one</li></ol><div>between</div><ol><li>two</li></ol>"
        );
    }

    #[test]
    fn quoted_lines_make_quotes_and_a_list_stays_within_its_level() {
        let lines = [
            line(LineKind::PARAGRAPH, 1, "said"),
            line(item(false, 0), 1, "in"),
            line(item(false, 0), 0, "out"),
            line(LineKind::PARAGRAPH, 2, "deep"),
        ];
        let document = Document::from_lines(&lines);
        let style = QUOTE_STYLE;
        assert_eq!(
            document.to_html(),
            format!(
                "<blockquote style=\"{style}\"><div>said</div><ul><li>in</li></ul></blockquote><ul><li>out</li></ul>\
                 <blockquote style=\"{style}\"><blockquote style=\"{style}\"><div>deep</div></blockquote></blockquote>"
            )
        );
        assert_eq!(Document::from_html(&document.to_html()), document);
    }

    #[test]
    fn a_kept_block_comes_back_as_it_was_and_never_quoted() {
        let kept = Kept { kind: KeptKind::Quote, html: "<div class=\"protonmail_quote\">a<br>b</div>".into() };
        let lines = [line(LineKind::PARAGRAPH, 1, "mine"), Line { kind: LineKind::Kept(kept.clone()), quote: 1, content: vec![] }];
        let document = Document::from_lines(&lines);
        assert_eq!(document.blocks.len(), 2);
        assert_eq!(document.blocks[1], Block::Kept(kept.clone()));
        assert_eq!(kept.text(), "a\nb");
    }

    #[test]
    fn breaking_a_kept_line_makes_a_paragraph() {
        let kept = LineKind::Kept(Kept { kind: KeptKind::Other, html: "<table></table>".into() });
        assert_eq!(kept.continued(), LineKind::PARAGRAPH);
        assert_eq!(item(true, 2).continued(), item(true, 2));
    }

    #[test]
    fn marks_and_links_stay_on_their_runs() {
        let bold = Inline::Text(Text { text: "bold".into(), marks: Marks { bold: true, ..Marks::default() }, link: None });
        let struck = Inline::Text(Text { text: "gone".into(), marks: Marks { strike: true, ..Marks::default() }, link: None });
        let link = Inline::Text(Text { text: "here".into(), marks: Marks::default(), link: Some("https://proton.me".into()) });
        let lines = [Line { kind: LineKind::PARAGRAPH, quote: 0, content: vec![bold, text(" "), struck, Inline::Break, link] }];
        let document = Document::from_lines(&lines);
        assert_eq!(document.to_html(), "<div><b>bold</b> <s>gone</s><br><a href=\"https://proton.me\">here</a></div>");
        assert_eq!(Document::from_html(&document.to_html()).lines(), lines);
    }

    #[test]
    fn markers_count_within_each_list() {
        let item = |depth| (Some((true, depth)), 0);
        let markers = super::markers([item(0), item(1), item(1), item(0), (None, 0), item(0), (Some((false, 0)), 0), (Some((false, 1)), 1)]);
        let markers: Vec<Option<&str>> = markers.iter().map(|marker| marker.as_deref()).collect();
        assert_eq!(markers, [Some("1."), Some("1."), Some("2."), Some("2."), None, Some("1."), Some("•"), Some("◦")]);
    }
}
