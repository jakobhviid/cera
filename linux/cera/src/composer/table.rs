//! What each line of the composer's text view is, kept beside its text (plain Rust, no GTK): a paragraph, an item
//! of a list, or a line of a kept block's text, and how deeply the person quoted it.
//!
//! GTK keeps a paragraph's look in the tags of its characters, and an empty last line has none, so the kinds live
//! here and follow the text: a line broken in two leaves both halves of its kind (a kept block's line gives a
//! paragraph), and lines joined take the first one's. The body applies the look (margins, the bar, the markers)
//! from this table, and reads the document back from it (`cera_core::composer::lines`).

/// A line's kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A paragraph, with its font as read (none for a new one).
    Paragraph(Option<String>),
    /// An item of a list, numbered or not, nested `depth` deep.
    Item { ordered: bool, depth: u8 },
    /// A line of the kept block numbered so in the body's list of them.
    Kept(usize),
}

/// One line: its kind and quote level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub kind: Kind,
    pub quote: u8,
}

impl Shape {
    pub const PARAGRAPH: Self = Self { kind: Kind::Paragraph(None), quote: 0 };

    /// What a line broken from this one is: the same, but a paragraph after a kept block's line.
    fn continued(&self) -> Self {
        match self.kind {
            Kind::Kept(_) => Self::PARAGRAPH,
            _ => self.clone(),
        }
    }

    pub fn is_kept(&self) -> bool {
        matches!(self.kind, Kind::Kept(_))
    }
}

/// The lines, one per line of the buffer.
#[derive(Clone, Debug, Default)]
pub struct Table {
    lines: Vec<Shape>,
}

impl Table {
    pub fn new(lines: Vec<Shape>) -> Self {
        Self { lines }
    }

    /// Line `line`'s shape; a paragraph past the end.
    pub fn get(&self, line: usize) -> Shape {
        self.lines.get(line).cloned().unwrap_or(Shape::PARAGRAPH)
    }

    pub fn set(&mut self, line: usize, shape: Shape) {
        self.grow(line + 1);
        self.lines[line] = shape;
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Text with `breaks` line breaks went in on line `line`: the lines it made follow it, each a continuation of it.
    pub fn inserted(&mut self, line: usize, breaks: usize) {
        if breaks == 0 {
            return;
        }
        self.grow(line + 1);
        let next = self.lines[line].continued();
        self.lines.splice(line + 1..line + 1, std::iter::repeat_n(next, breaks));
    }

    /// The text from line `first` to line `last` went: the lines after the first are joined into it.
    pub fn deleted(&mut self, first: usize, last: usize) {
        if last <= first {
            return;
        }
        let end = (last + 1).min(self.lines.len());
        if first + 1 < end {
            self.lines.drain(first + 1..end);
        }
    }

    /// At least `count` lines, paragraphs added.
    fn grow(&mut self, count: usize) {
        if self.lines.len() < count {
            self.lines.resize(count, Shape::PARAGRAPH);
        }
    }

    /// As many lines as the buffer has: added as paragraphs, or cut, should the two ever disagree.
    pub fn fit(&mut self, count: usize) {
        self.lines.resize(count, Shape::PARAGRAPH);
    }

    /// The items' markers by line: "•", "◦", "▪" by depth, or the number within its list ("1."), counted as
    /// `cera_core::composer::lines` groups them: items following one another at one quote level, one kind.
    pub fn markers(&self) -> Vec<Option<String>> {
        let mut numbers: Vec<usize> = Vec::new();
        let mut before: Option<(bool, u8)> = None;
        self.lines
            .iter()
            .map(|shape| match shape.kind {
                Kind::Item { ordered, depth } => {
                    if before != Some((ordered, shape.quote)) {
                        numbers.clear();
                    }
                    before = Some((ordered, shape.quote));
                    let depth = usize::from(depth);
                    numbers.resize(depth + 1, 0);
                    numbers[depth] += 1;
                    Some(if ordered {
                        format!("{}.", numbers[depth])
                    } else {
                        ["•", "◦", "▪"][depth % 3].to_owned()
                    })
                }
                _ => {
                    before = None;
                    numbers.clear();
                    None
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(depth: u8) -> Shape {
        Shape { kind: Kind::Item { ordered: true, depth }, quote: 0 }
    }

    #[test]
    fn a_broken_line_leaves_its_kind_on_both_halves() {
        let mut table = Table::new(vec![Shape::PARAGRAPH, item(0), Shape { kind: Kind::Kept(0), quote: 0 }]);
        table.inserted(1, 2);
        assert_eq!(table.len(), 5);
        assert_eq!((table.get(2), table.get(3)), (item(0), item(0)));
        table.inserted(4, 1);
        assert_eq!(table.get(5), Shape::PARAGRAPH, "after a kept line, a paragraph");
    }

    #[test]
    fn joined_lines_take_the_first_ones_kind() {
        let mut table = Table::new(vec![Shape::PARAGRAPH, item(0), item(1), Shape::PARAGRAPH]);
        table.deleted(0, 2);
        assert_eq!(table.len(), 2);
        assert_eq!(table.get(0), Shape::PARAGRAPH);
        table.deleted(1, 9);
        assert_eq!(table.len(), 2, "past the end, nothing more goes");
    }

    #[test]
    fn markers_count_within_each_list() {
        let bullet = Shape { kind: Kind::Item { ordered: false, depth: 0 }, quote: 0 };
        let table = Table::new(vec![item(0), item(1), item(1), item(0), Shape::PARAGRAPH, item(0), bullet]);
        let markers = table.markers();
        let markers: Vec<Option<&str>> = markers.iter().map(|marker| marker.as_deref()).collect();
        assert_eq!(markers, [Some("1."), Some("1."), Some("2."), Some("2."), None, Some("1."), Some("•")]);
    }
}
