//! The composer's body (DESIGN.md, "The composer"): the core's document (`cera_core::composer`) in a `GtkTextView`,
//! libspelling's GtkSourceView where the system has it, both ways.
//!
//! The text holds the marks as tags over ranges (bold, italic, underline, strikethrough, a tag per link); each line's
//! kind and quote level are in the line table beside it (`table.rs`), and its margin follows as a tag. The markers of
//! lists and the bars of quotes are drawn over the text's left margin, so the text holds only what the person wrote.
//! A kept block (the signature, a quoted original, anything the model does not hold) is its text under a tag that
//! cannot be edited, with a bar when it is a quote; reading the text back gives the kept block as it came, so it is
//! never rewritten. A line break within a paragraph is U+2028 (Shift+Return), which Pango breaks at.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use cera_core::composer::lines::{Line, LineKind};
use cera_core::composer::{Document, Inline, Kept, KeptKind, Marks, Picture, Text};
use cera_core::mentions::Choice;
use cera_core::recipients::Address;
use gtk::{gdk, glib, graphene};

use super::mention::MentionList;
use super::spelling;
use super::table::{Kind, Shape, Table};

/// The text's margin from the view's edges, and the steps a quote and a list item take in.
const MARGIN: i32 = 12;
const QUOTE_STEP: i32 = 16;
const ITEM_STEP: i32 = 26;
/// A line break within a paragraph, and the character an embedded picture is.
const LINE_BREAK: char = '\u{2028}';
const OBJECT: char = '\u{fffc}';

/// A mark the format keys turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
}

impl Mark {
    pub const ALL: [Mark; 4] = [Mark::Bold, Mark::Italic, Mark::Underline, Mark::Strike];

    fn tag(self) -> &'static str {
        match self {
            Mark::Bold => "bold",
            Mark::Italic => "italic",
            Mark::Underline => "underline",
            Mark::Strike => "strike",
        }
    }

    fn of(self, marks: &Marks) -> bool {
        match self {
            Mark::Bold => marks.bold,
            Mark::Italic => marks.italic,
            Mark::Underline => marks.underline,
            Mark::Strike => marks.strike,
        }
    }

    fn set(self, marks: &mut Marks, on: bool) {
        match self {
            Mark::Bold => marks.bold = on,
            Mark::Italic => marks.italic = on,
            Mark::Underline => marks.underline = on,
            Mark::Strike => marks.strike = on,
        }
    }
}

/// Text deleted, with its marks and links: where it was, what it said, and each tag's ranges within it.
struct Deleted {
    offset: i32,
    text: String,
    tags: Vec<(i32, i32, gtk::TextTag)>,
}

/// How many deletions are kept for undo.
const DELETIONS_KEPT: usize = 50;

/// What the format bar shows for the caret or the selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Formats {
    pub marks: Marks,
    /// The line's list, numbered or not; none for a paragraph.
    pub list: Option<bool>,
    pub quote: u8,
    pub link: Option<String>,
}

/// What is told of the format bar's states.
type Told = Rc<dyn Fn(&Formats)>;

struct Inner {
    view: gtk::TextView,
    buffer: gtk::TextBuffer,
    widget: gtk::Overlay,
    margins: Margins,
    table: RefCell<Table>,
    kept: RefCell<Vec<Kept>>,
    pictures: RefCell<Vec<Picture>>,
    /// Each link tag's address, by its number ("link-3").
    links: RefCell<Vec<String>>,
    /// Each plain-text mention's address, by the number of the tag that marks its run ("name-3"): a plain draft has no
    /// links, the run is plain words the composer knows while it is open (D-0093).
    names: RefCell<Vec<String>>,
    /// Lines whose margin is to be set again.
    dirty: RefCell<Vec<usize>>,
    /// The marks of the text deleted lately, newest last: GTK's undo puts text back without its tags, so text put
    /// back where it was deleted takes them again.
    deleted: RefCell<Vec<Deleted>>,
    indents: RefCell<HashMap<i32, gtk::TextTag>>,
    /// Text going in from here, not from the person.
    loading: Cell<bool>,
    /// The marks for what is typed next at `typing_at`, set by a format key with nothing selected.
    typing: Cell<Option<Marks>>,
    typing_at: Cell<i32>,
    refresh_queued: Cell<bool>,
    /// The draft is written as plain text: the format keys do nothing, and no address becomes a link.
    plain: Cell<bool>,
    /// The link last made of an address as it was finished ([`Body::link_written`]): where it is, and where the caret
    /// was after it, so Ctrl+Z straight after takes the link off and leaves the text.
    made_link: Cell<Option<(i32, i32, i32)>>,
    changed: RefCell<Option<Rc<dyn Fn()>>>,
    formats: RefCell<Option<Told>>,
    /// The @mentions offered, once the composer gives their rows ([`Body::connect_mentions`]).
    mention: RefCell<Option<Mentioning>>,
    mention_queued: Cell<bool>,
    /// What shows a hovered mention's card, once the composer gives it ([`Body::connect_person_hover`]).
    hovering: RefCell<Option<Hovering>>,
    _spelling: Option<spelling::Spelling>,
}

/// What gives an @mention's rows for the text after the "@".
type MentionChoices = Rc<dyn Fn(&str) -> Vec<Choice>>;

/// An @mention's list and where it stands (`cera_core::mentions`).
struct Mentioning {
    list: MentionList,
    /// The rows for what follows the "@".
    choices: MentionChoices,
    /// The "@" the list shows for, and the text after it it shows.
    shown: RefCell<Option<(i32, String)>>,
    /// The "@" whose list Escape closed: it stays text until the person begins another.
    dismissed: Cell<Option<i32>>,
}

/// Shows the card of the person a mention names, pointing at `at` (in the body's coordinates), and hands over the popover
/// it opened, which takes no focus.
type ShowPerson = Rc<dyn Fn(&Address, gdk::Rectangle, Box<dyn FnOnce(gtk::Popover)>)>;

/// How long the pointer rests on a mention before its card shows, and how long a card stays once the pointer has left.
const HOVER_AFTER: std::time::Duration = std::time::Duration::from_millis(500);
const HOVER_LINGER: std::time::Duration = std::time::Duration::from_millis(350);

/// A mention's card on hover (DESIGN.md, "The composer", An @mention; D-0093): the person popover with the card, in a rich
/// draft and a plain one alike, after a short pause, taking no focus, gone when the pointer leaves it, a key is pressed
/// or the text changes.
struct Hovering {
    show: ShowPerson,
    /// The address the pointer rests on, and the timer that shows its card.
    over: RefCell<Option<String>>,
    timer: RefCell<Option<glib::SourceId>>,
    /// The card shown, and the timer that closes it once the pointer has left both the mention and the card.
    popover: RefCell<Option<gtk::Popover>>,
    closing: RefCell<Option<glib::SourceId>>,
    /// Whether the pointer is over the card.
    inside: Cell<bool>,
}

/// The body; cloning it shares it.
#[derive(Clone)]
pub struct Body(Rc<Inner>);

impl Body {
    pub fn new() -> Self {
        let view = spelling::message_view(MARGIN);
        view.add_css_class("cera-composer-body");
        view.update_property(&[gtk::accessible::Property::Label("Message")]);
        let buffer = view.buffer();
        let table = buffer.tag_table();
        for (name, setup) in [
            ("bold", (|tag: &gtk::TextTag| tag.set_weight(700)) as fn(&gtk::TextTag)),
            ("italic", |tag| tag.set_style(gtk::pango::Style::Italic)),
            ("underline", |tag| tag.set_underline(gtk::pango::Underline::Single)),
            ("strike", |tag| tag.set_strikethrough(true)),
            ("kept", |tag| tag.set_editable(false)),
            ("kept-dim", |_| {}),
        ] {
            let tag = gtk::TextTag::new(Some(name));
            setup(&tag);
            table.add(&tag);
        }
        if table.lookup(spelling::UNCHECKED_TAG).is_none() {
            table.add(&gtk::TextTag::new(Some(spelling::UNCHECKED_TAG)));
        }
        let spelling = spelling::Spelling::attach(&view);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let margins: Margins = glib::Object::new();
        margins.set_can_target(false);
        let widget = gtk::Overlay::builder().child(&scrolled).build();
        widget.add_overlay(&margins);
        let inner = Rc::new(Inner {
            view,
            buffer,
            widget,
            margins,
            table: RefCell::default(),
            kept: RefCell::default(),
            pictures: RefCell::default(),
            links: RefCell::default(),
            names: RefCell::default(),
            dirty: RefCell::default(),
            deleted: RefCell::default(),
            indents: RefCell::default(),
            loading: Cell::new(false),
            typing: Cell::new(None),
            typing_at: Cell::new(-1),
            refresh_queued: Cell::new(false),
            plain: Cell::new(false),
            made_link: Cell::new(None),
            changed: RefCell::default(),
            formats: RefCell::default(),
            mention: RefCell::default(),
            mention_queued: Cell::new(false),
            hovering: RefCell::default(),
            _spelling: spelling,
        });
        let body = Body(inner);
        body.follow();
        body.follow_style();
        body.add_keys();
        body
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.widget.upcast_ref()
    }

    pub fn view(&self) -> &gtk::TextView {
        &self.0.view
    }

    /// Calls `changed` after each change the person makes.
    pub fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.0.changed.replace(Some(Rc::new(changed)));
    }

    /// Calls `formats` when what the format bar shows may have changed: the caret moved, a mark turned.
    pub fn connect_formats(&self, formats: impl Fn(&Formats) + 'static) {
        self.0.formats.replace(Some(Rc::new(formats)));
    }

    /// Whether the draft is written as plain text, so the body's own format keys (the lists) do nothing; the
    /// composer turns its format actions off.
    pub fn set_plain(&self, plain: bool) {
        self.0.plain.set(plain);
    }

    fn weak(&self) -> Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    fn from(weak: &Weak<Inner>) -> Option<Self> {
        weak.upgrade().map(Body)
    }

    // --- The document in and out.

    /// Shows `document`, `pictures` the inline pictures by content ID; the caret at the start. Not undoable, and not a
    /// change the person made.
    pub fn load(&self, document: &Document, pictures: &HashMap<String, gdk::Texture>) {
        let inner = &self.0;
        let buffer = &inner.buffer;
        inner.loading.set(true);
        buffer.begin_irreversible_action();
        buffer.set_text("");
        inner.kept.borrow_mut().clear();
        inner.pictures.borrow_mut().clear();
        inner.links.borrow_mut().clear();
        inner.names.borrow_mut().clear();
        let mut shapes: Vec<Shape> = Vec::new();
        let lines = document.lines();
        let mut before_kept = false;
        for (at, line) in lines.iter().enumerate() {
            let is_kept = matches!(line.kind, LineKind::Kept(_));
            if at > 0 {
                let mut end = buffer.end_iter();
                if is_kept || before_kept {
                    // The break before a kept block and after it belong to it: nothing goes in at either edge.
                    self.insert_tagged(&mut end, "\n", &["kept"]);
                } else {
                    buffer.insert(&mut end, "\n");
                }
            }
            before_kept = is_kept;
            match &line.kind {
                LineKind::Kept(kept) => {
                    let index = inner.kept.borrow().len();
                    inner.kept.borrow_mut().push(kept.clone());
                    let text = kept.text();
                    let mut end = buffer.end_iter();
                    let mut tags = vec!["kept", spelling::UNCHECKED_TAG];
                    if kept.kind != KeptKind::Signature {
                        tags.push("kept-dim");
                    }
                    self.insert_tagged(&mut end, &text, &tags);
                    let rows = text.matches('\n').count() + 1;
                    shapes.extend(std::iter::repeat_n(Shape { kind: Kind::Kept(index), quote: 0 }, rows));
                }
                LineKind::Paragraph { style } => {
                    self.insert_content(&line.content, pictures);
                    shapes.push(Shape { kind: Kind::Paragraph(style.clone()), quote: line.quote });
                }
                LineKind::Item { ordered, depth } => {
                    self.insert_content(&line.content, pictures);
                    shapes.push(Shape { kind: Kind::Item { ordered: *ordered, depth: *depth }, quote: line.quote });
                }
            }
        }
        buffer.end_irreversible_action();
        let count = shapes.len().max(1);
        *inner.table.borrow_mut() = Table::new(shapes);
        inner.table.borrow_mut().fit(buffer.line_count().max(1) as usize);
        inner.dirty.replace((0..count).collect());
        inner.loading.set(false);
        buffer.place_cursor(&buffer.start_iter());
        self.refresh();
    }

    fn insert_tagged(&self, iter: &mut gtk::TextIter, text: &str, tags: &[&str]) {
        let table = self.0.buffer.tag_table();
        let tags: Vec<gtk::TextTag> = tags.iter().filter_map(|name| table.lookup(name)).collect();
        let refs: Vec<&gtk::TextTag> = tags.iter().collect();
        self.0.buffer.insert_with_tags(iter, text, &refs);
    }

    fn insert_content(&self, content: &[Inline], pictures: &HashMap<String, gdk::Texture>) {
        let buffer = &self.0.buffer;
        for inline in content {
            let mut end = buffer.end_iter();
            match inline {
                Inline::Text(text) => {
                    let mut tags: Vec<String> =
                        Mark::ALL.iter().filter(|mark| mark.of(&text.marks)).map(|mark| mark.tag().to_owned()).collect();
                    if let Some(link) = &text.link {
                        tags.push(self.link_tag(link).name().map(|name| name.to_string()).unwrap_or_default());
                    }
                    let names: Vec<&str> = tags.iter().map(String::as_str).collect();
                    self.insert_tagged(&mut end, &text.text, &names);
                }
                Inline::Break => buffer.insert(&mut end, &LINE_BREAK.to_string()),
                Inline::Picture(picture) => {
                    let index = self.0.pictures.borrow().len();
                    self.0.pictures.borrow_mut().push(picture.clone());
                    let start = end.offset();
                    match pictures.get(&picture.cid) {
                        Some(texture) => buffer.insert_paintable(&mut end, texture),
                        None => buffer.insert_paintable(&mut end, &placeholder(&self.0.view)),
                    }
                    let tag = self.tag(&format!("picture-{index}"), |_| {});
                    buffer.apply_tag(&tag, &buffer.iter_at_offset(start), &buffer.iter_at_offset(start + 1));
                }
            }
        }
    }

    /// Puts the picture `cid` (the draft's, `texture` what it shows) in at `at`, or at the caret, as the person's
    /// change: never inside a kept block, where it goes after the person's own text instead.
    pub fn insert_picture(&self, cid: &str, texture: &gdk::Texture, at: Option<gtk::TextIter>) {
        let inner = &self.0;
        let buffer = &inner.buffer;
        let mut iter = at.unwrap_or_else(|| buffer.iter_at_mark(&buffer.get_insert()));
        if iter.has_tag(&self.tag("kept", |_| {})) {
            iter = self.end_of_own_text();
        }
        let index = inner.pictures.borrow().len();
        inner.pictures.borrow_mut().push(Picture { cid: cid.to_owned(), alt: None });
        let start = iter.offset();
        buffer.begin_user_action();
        buffer.insert_paintable(&mut iter, texture);
        let tag = self.tag(&format!("picture-{index}"), |_| {});
        buffer.apply_tag(&tag, &buffer.iter_at_offset(start), &buffer.iter_at_offset(start + 1));
        buffer.end_user_action();
        buffer.place_cursor(&buffer.iter_at_offset(start + 1));
        inner.dirty.borrow_mut().push(buffer.iter_at_offset(start).line() as usize);
        self.queue_refresh(true);
    }

    /// Where the person's own text ends: before the first kept block (the signature, a quote), or at the end.
    fn end_of_own_text(&self) -> gtk::TextIter {
        let buffer = &self.0.buffer;
        let kept = self.tag("kept", |_| {});
        let mut iter = buffer.start_iter();
        if iter.has_tag(&kept) || iter.forward_to_tag_toggle(Some(&kept)) {
            // Back over the break that belongs to the block.
            if iter.offset() > 0 {
                iter.backward_char();
                while iter.offset() > 0 && iter.has_tag(&kept) {
                    iter.backward_char();
                }
                if !iter.has_tag(&kept) {
                    iter.forward_char();
                }
            }
            iter
        } else {
            buffer.end_iter()
        }
    }

    /// The place in the text at `x`, `y` in the view's own coordinates (a drop's).
    pub fn iter_at_point(&self, x: f64, y: f64) -> Option<gtk::TextIter> {
        let view = &self.0.view;
        let (bx, by) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        // Past a line's end, or below the text, the place is that line's end.
        view.iter_at_location(bx, by).or_else(|| {
            let (mut iter, _) = view.line_at_y(by);
            if !iter.ends_line() {
                iter.forward_to_line_end();
            }
            Some(iter)
        })
    }

    /// The document shown, as the person has made it.
    pub fn document(&self) -> Document {
        let inner = &self.0;
        let buffer = &inner.buffer;
        let table = inner.table.borrow();
        let kept = inner.kept.borrow();
        let kept_tag = buffer.tag_table().lookup("kept");
        let mut lines: Vec<Line> = Vec::new();
        let mut last_kept: Option<usize> = None;
        for number in 0..buffer.line_count() {
            let shape = table.get(number as usize);
            let Some(start) = buffer.iter_at_line(number) else { continue };
            let mut end = start;
            if !end.ends_line() {
                end.forward_to_line_end();
            }
            match shape.kind {
                Kind::Kept(index) => {
                    if last_kept != Some(index)
                        && let Some(block) = kept.get(index)
                    {
                        lines.push(Line { kind: LineKind::Kept(block.clone()), quote: 0, content: Vec::new() });
                    }
                    last_kept = Some(index);
                    // Text that got onto a kept block's line (at the very start or end of the body) is a paragraph.
                    let typed = self.runs(&start, &end, kept_tag.as_ref());
                    if !typed.is_empty() {
                        lines.push(Line { kind: LineKind::PARAGRAPH, quote: 0, content: typed });
                    }
                }
                Kind::Paragraph(style) => {
                    last_kept = None;
                    let content = self.runs(&start, &end, None);
                    lines.push(Line { kind: LineKind::Paragraph { style }, quote: shape.quote, content });
                }
                Kind::Item { ordered, depth } => {
                    last_kept = None;
                    let content = self.runs(&start, &end, None);
                    lines.push(Line { kind: LineKind::Item { ordered, depth }, quote: shape.quote, content });
                }
            }
        }
        Document::from_lines(&lines)
    }

    /// The runs from `start` to `end`, leaving out what is under `skip`.
    fn runs(&self, start: &gtk::TextIter, end: &gtk::TextIter, skip: Option<&gtk::TextTag>) -> Vec<Inline> {
        let mut content: Vec<Inline> = Vec::new();
        let mut iter = *start;
        while iter < *end {
            let character = iter.char();
            if skip.is_some_and(|tag| iter.has_tag(tag)) {
                iter.forward_char();
                continue;
            }
            match character {
                LINE_BREAK => content.push(Inline::Break),
                OBJECT => {
                    if let Some(picture) = self.picture_at(&iter) {
                        content.push(Inline::Picture(picture));
                    }
                }
                character => {
                    let (marks, link) = self.marks_at(&iter);
                    match content.last_mut() {
                        Some(Inline::Text(run)) if run.marks == marks && run.link == link => run.text.push(character),
                        _ => content.push(Inline::Text(Text { text: character.to_string(), marks, link })),
                    }
                }
            }
            iter.forward_char();
        }
        content
    }

    fn picture_at(&self, iter: &gtk::TextIter) -> Option<Picture> {
        let pictures = self.0.pictures.borrow();
        iter.tags().iter().find_map(|tag| {
            let name = tag.name()?;
            let index: usize = name.strip_prefix("picture-")?.parse().ok()?;
            pictures.get(index).cloned()
        })
    }

    /// The marks and link of the character at `iter`.
    fn marks_at(&self, iter: &gtk::TextIter) -> (Marks, Option<String>) {
        let mut marks = Marks::default();
        let mut link = None;
        let links = self.0.links.borrow();
        for tag in iter.tags() {
            let Some(name) = tag.name() else { continue };
            for mark in Mark::ALL {
                if name == mark.tag() {
                    mark.set(&mut marks, true);
                }
            }
            if let Some(index) = name.strip_prefix("link-").and_then(|index| index.parse::<usize>().ok()) {
                link = links.get(index).cloned();
            }
        }
        (marks, link)
    }

    fn tag(&self, name: &str, setup: impl FnOnce(&gtk::TextTag)) -> gtk::TextTag {
        let table = self.0.buffer.tag_table();
        table.lookup(name).unwrap_or_else(|| {
            let tag = gtk::TextTag::new(Some(name));
            setup(&tag);
            table.add(&tag);
            tag
        })
    }

    /// The tag for a link to `address`, one per address.
    fn link_tag(&self, address: &str) -> gtk::TextTag {
        let known = self.0.links.borrow().iter().position(|known| known == address);
        let index = known.unwrap_or_else(|| {
            self.0.links.borrow_mut().push(address.to_owned());
            self.0.links.borrow().len() - 1
        });
        let accent = adw::StyleManager::default().accent_color_rgba();
        self.tag(&format!("link-{index}"), |tag| {
            tag.set_foreground_rgba(Some(&accent));
            tag.set_underline(gtk::pango::Underline::Single);
        })
    }

    fn link_tags(&self) -> Vec<gtk::TextTag> {
        let table = self.0.buffer.tag_table();
        (0..self.0.links.borrow().len()).filter_map(|index| table.lookup(&format!("link-{index}"))).collect()
    }

    /// The tag that marks a plain-text mention of `address` ("name-3"): no look of its own, the words stay plain.
    fn name_tag(&self, address: &str) -> gtk::TextTag {
        let known = self.0.names.borrow().iter().position(|known| known == address);
        let index = known.unwrap_or_else(|| {
            self.0.names.borrow_mut().push(address.to_owned());
            self.0.names.borrow().len() - 1
        });
        self.tag(&format!("name-{index}"), |_| {})
    }

    fn name_tags(&self) -> Vec<gtk::TextTag> {
        let table = self.0.buffer.tag_table();
        (0..self.0.names.borrow().len()).filter_map(|index| table.lookup(&format!("name-{index}"))).collect()
    }

    // --- Following the person's edits.

    fn follow(&self) {
        let buffer = &self.0.buffer;
        let weak = self.weak();
        buffer.connect_local("insert-text", true, move |values| {
            let body = Body::from(&weak)?;
            let location = values.get(1)?.get::<gtk::TextIter>().ok()?;
            let text = values.get(2)?.get::<String>().ok()?;
            body.inserted(&location, &text);
            None
        });
        let weak = self.weak();
        buffer.connect_delete_range(move |_, start, end| {
            if let Some(body) = Body::from(&weak)
                && !body.0.loading.get()
            {
                let (first, last) = (start.line() as usize, end.line() as usize);
                body.0.made_link.set(None);
                body.keep_deleted(start, end);
                body.0.table.borrow_mut().deleted(first, last);
                body.0.dirty.borrow_mut().push(first);
                body.queue_refresh(true);
            }
        });
        let weak = self.weak();
        buffer.connect_mark_set(move |buffer, _, mark| {
            let Some(body) = Body::from(&weak) else { return };
            if *mark == buffer.get_insert() || *mark == buffer.selection_bound() {
                if buffer.iter_at_mark(&buffer.get_insert()).offset() != body.0.typing_at.get() {
                    body.0.typing.set(None);
                }
                body.tell_formats();
                body.queue_mention();
            }
        });
        // The markers and bars follow the text as it scrolls and lays out again.
        let weak = self.weak();
        if let Some(adjustment) = self.0.view.vadjustment() {
            adjustment.connect_value_changed(move |_| {
                if let Some(body) = Body::from(&weak) {
                    body.0.margins.queue_draw();
                }
            });
        }
        let weak = self.weak();
        self.0.margins.imp().draw.replace(Some(Box::new(move |widget, snapshot| {
            if let Some(body) = Body::from(&weak) {
                body.draw_margins(widget, snapshot);
            }
        })));
    }

    /// Kept blocks dim in the window's own foreground, light or dark.
    fn follow_style(&self) {
        let weak = self.weak();
        let paint = move || {
            let Some(body) = Body::from(&weak) else { return };
            let colour = body.0.view.color();
            let dim = gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), 0.6);
            if let Some(tag) = body.0.buffer.tag_table().lookup("kept-dim") {
                tag.set_foreground_rgba(Some(&dim));
            }
            body.0.margins.queue_draw();
        };
        paint();
        let manager = adw::StyleManager::default();
        let again = paint.clone();
        manager.connect_dark_notify(move |_| again());
        self.0.view.connect_realize(move |_| paint());
    }

    /// Keeps the marks and links of the text from `start` to `end`, about to be deleted.
    fn keep_deleted(&self, start: &gtk::TextIter, end: &gtk::TextIter) {
        let buffer = &self.0.buffer;
        let mut tags: Vec<gtk::TextTag> = Mark::ALL.iter().filter_map(|mark| buffer.tag_table().lookup(mark.tag())).collect();
        tags.extend(self.link_tags());
        let offset = start.offset();
        let mut ranges = Vec::new();
        for tag in tags {
            let mut iter = *start;
            while iter < *end {
                if iter.has_tag(&tag) {
                    let from = iter.offset();
                    if !iter.forward_to_tag_toggle(Some(&tag)) || iter > *end {
                        iter = *end;
                    }
                    ranges.push((from - offset, iter.offset() - offset, tag.clone()));
                } else if !iter.forward_to_tag_toggle(Some(&tag)) {
                    break;
                }
            }
        }
        let mut deleted = self.0.deleted.borrow_mut();
        deleted.push(Deleted { offset, text: buffer.text(start, end, true).to_string(), tags: ranges });
        let over = deleted.len().saturating_sub(DELETIONS_KEPT);
        deleted.drain(..over);
    }

    fn inserted(&self, location: &gtk::TextIter, text: &str) {
        let inner = &self.0;
        if inner.loading.get() {
            return;
        }
        let buffer = &inner.buffer;
        inner.made_link.set(None);
        let end_offset = location.offset();
        let start_offset = end_offset - text.chars().count() as i32;
        let start = buffer.iter_at_offset(start_offset);
        let line = start.line() as usize;
        let breaks = text.matches('\n').count();
        inner.table.borrow_mut().inserted(line, breaks);
        inner.dirty.borrow_mut().extend(line..=line + breaks);
        // What is typed takes the marks of what it follows on its line, or those a format key chose for it; never a
        // kept block's tags, a picture's or a link's unless it is typed within the link.
        let marks = inner.typing.get().unwrap_or_else(|| self.marks_before(start_offset));
        let link_tags = self.link_tags();
        let within_link = {
            let before = (start_offset > 0).then(|| buffer.iter_at_offset(start_offset - 1));
            let after = buffer.iter_at_offset(end_offset);
            link_tags.iter().find(|tag| before.as_ref().is_some_and(|before| before.has_tag(*tag)) && after.has_tag(*tag)).cloned()
        };
        let range = || (buffer.iter_at_offset(start_offset), buffer.iter_at_offset(end_offset));
        let table = buffer.tag_table();
        let mut remove: Vec<gtk::TextTag> = ["kept", "kept-dim", spelling::UNCHECKED_TAG]
            .iter()
            .chain(Mark::ALL.iter().map(|mark| mark.tag()).collect::<Vec<_>>().iter())
            .filter_map(|name| table.lookup(name))
            .collect();
        remove.extend(link_tags.iter().cloned());
        for tag in &remove {
            let (start, end) = range();
            buffer.remove_tag(tag, &start, &end);
        }
        for mark in Mark::ALL.iter().filter(|mark| mark.of(&marks)) {
            let (start, end) = range();
            buffer.apply_tag_by_name(mark.tag(), &start, &end);
        }
        if let Some(tag) = &within_link {
            let (start, end) = range();
            buffer.apply_tag(tag, &start, &end);
        }
        // Text put back where it was deleted (Undo) takes its marks and links again.
        let restored = {
            let mut deleted = inner.deleted.borrow_mut();
            let found = deleted.iter().rposition(|gone| gone.offset == start_offset && gone.text == text);
            found.map(|at| deleted.remove(at))
        };
        let was_restored = restored.is_some();
        if let Some(restored) = restored {
            for tag in Mark::ALL.iter().filter_map(|mark| table.lookup(mark.tag())).chain(link_tags.iter().cloned()) {
                let (start, end) = range();
                buffer.remove_tag(&tag, &start, &end);
            }
            for (from, to, tag) in restored.tags {
                buffer.apply_tag(&tag, &buffer.iter_at_offset(start_offset + from), &buffer.iter_at_offset(start_offset + to));
            }
        }
        if !was_restored && !inner.plain.get() && within_link.is_none() {
            self.link_written(start_offset, end_offset, text);
        }
        inner.typing_at.set(end_offset);
        self.queue_refresh(true);
    }

    /// Makes links of the addresses written, as Proton's composer makes them, by the reading's rules
    /// (`cera_core::linkify`: `https:` and email addresses): an address typed, once a space or a line's end after it
    /// finishes it (roosterjs's `autoLink`), and each address in text pasted (`linkifyPlainTextContent`). `text` went
    /// in from `start` to `end`. Never over a link or a kept block; Ctrl+Z straight after a typed one takes it off
    /// ([`Body::undo_link`]), and Link… edits or removes it as any link.
    fn link_written(&self, start: i32, end: i32, text: &str) {
        let buffer = &self.0.buffer;
        let mut letters = text.chars();
        let finished = matches!((letters.next(), letters.next()), (Some(c), None) if c.is_whitespace() || c == LINE_BREAK);
        let (from, written) = if finished {
            // The word before the space: back to the space, line or picture before it.
            let word_end = buffer.iter_at_offset(start);
            let mut word_start = word_end;
            while word_start.backward_char() {
                let c = word_start.char();
                if c.is_whitespace() || c == LINE_BREAK || c == OBJECT {
                    word_start.forward_char();
                    break;
                }
            }
            (word_start.offset(), buffer.slice(&word_start, &word_end, true).to_string())
        } else if text.chars().nth(1).is_some() {
            (start, text.to_owned())
        } else {
            return;
        };
        let mut guarded = self.link_tags();
        guarded.extend(buffer.tag_table().lookup("kept"));
        for found in cera_core::linkify::find(&written) {
            let at = from + written[..found.range.start].chars().count() as i32;
            let to = at + written[found.range.clone()].chars().count() as i32;
            let (link_start, link_end) = (buffer.iter_at_offset(at), buffer.iter_at_offset(to));
            if guarded.iter().any(|tag| touches(tag, &link_start, &link_end)) {
                continue;
            }
            let tag = self.link_tag(&found.href);
            buffer.apply_tag(&tag, &link_start, &link_end);
            if finished {
                self.0.made_link.set(Some((at, to, end)));
            }
        }
    }

    /// Ctrl+Z straight after an address typed became a link: the link comes off, the text stays, as in Proton's
    /// composer. False when there is no such link, so the text's own undo goes on.
    fn undo_link(&self) -> bool {
        let Some((from, to, caret)) = self.0.made_link.take() else { return false };
        let buffer = &self.0.buffer;
        if buffer.has_selection() || buffer.iter_at_mark(&buffer.get_insert()).offset() != caret {
            return false;
        }
        for tag in self.link_tags() {
            buffer.remove_tag(&tag, &buffer.iter_at_offset(from), &buffer.iter_at_offset(to));
        }
        self.queue_refresh(true);
        self.tell_formats();
        true
    }

    /// The marks of the character before `offset` on its line; none at a line's start.
    fn marks_before(&self, offset: i32) -> Marks {
        if offset == 0 {
            return Marks::default();
        }
        let before = self.0.buffer.iter_at_offset(offset - 1);
        if before.ends_line() || before.char() == LINE_BREAK {
            return Marks::default();
        }
        self.marks_at(&before).0
    }

    /// Sets the margins of the lines changed, redraws the markers, and tells of the change, once per burst.
    fn queue_refresh(&self, changed: bool) {
        if changed {
            // A mention's card goes with an edit: the typing goes on.
            self.close_card();
        }
        if changed && let Some(tell) = self.0.changed.borrow().clone() {
            tell();
        }
        self.queue_mention();
        if self.0.refresh_queued.replace(true) {
            return;
        }
        let weak = self.weak();
        glib::idle_add_local_once(move || {
            if let Some(body) = Body::from(&weak) {
                body.0.refresh_queued.set(false);
                body.refresh();
            }
        });
    }

    fn refresh(&self) {
        let inner = &self.0;
        let buffer = &inner.buffer;
        let count = buffer.line_count().max(1) as usize;
        inner.table.borrow_mut().fit(count);
        let mut dirty = inner.dirty.take();
        dirty.sort_unstable();
        dirty.dedup();
        for line in dirty.into_iter().filter(|line| *line < count) {
            let shape = inner.table.borrow().get(line);
            let indent = indent_of(&shape, &inner.kept.borrow());
            let Some(start) = buffer.iter_at_line(line as i32) else { continue };
            let mut end = start;
            end.forward_line();
            for tag in inner.indents.borrow().values() {
                buffer.remove_tag(tag, &start, &end);
            }
            let tag = self.indent_tag(indent);
            let (start, end) = (buffer.iter_at_line(line as i32).unwrap_or(start), {
                let mut end = buffer.iter_at_line(line as i32).unwrap_or(start);
                end.forward_line();
                end
            });
            buffer.apply_tag(&tag, &start, &end);
        }
        inner.margins.queue_draw();
        self.tell_formats();
    }

    fn indent_tag(&self, indent: i32) -> gtk::TextTag {
        if let Some(tag) = self.0.indents.borrow().get(&indent) {
            return tag.clone();
        }
        let tag = self.tag(&format!("indent-{indent}"), |tag| tag.set_left_margin(indent));
        self.0.indents.borrow_mut().insert(indent, tag.clone());
        tag
    }

    // --- Drawing the markers and bars.

    fn draw_margins(&self, widget: &gtk::Widget, snapshot: &gtk::Snapshot) {
        let inner = &self.0;
        let view = &inner.view;
        let buffer = &inner.buffer;
        let table = inner.table.borrow();
        let kept = inner.kept.borrow();
        let markers = table.markers();
        let colour = view.color();
        let bar = gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), 0.3);
        let visible = view.visible_rect();
        let top = view.iter_at_location(visible.x(), visible.y()).map_or(0, |iter| iter.line());
        let bottom = view.iter_at_location(visible.x(), visible.y() + visible.height()).map_or(buffer.line_count(), |iter| iter.line() + 1);
        for number in top.max(0)..bottom.min(buffer.line_count()) {
            let Some(iter) = buffer.iter_at_line(number) else { continue };
            let (y, height) = view.line_yrange(&iter);
            let (_, window_y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y);
            let Some(point) = view.compute_point(widget, &graphene::Point::new(0.0, window_y as f32)) else { continue };
            let (x0, y0) = (point.x(), point.y());
            let shape = table.get(number as usize);
            let bars = match shape.kind {
                Kind::Kept(index) => u8::from(kept.get(index).is_some_and(|block| block.kind == KeptKind::Quote)),
                _ => shape.quote,
            };
            for level in 0..bars {
                let x = x0 + (MARGIN + i32::from(level) * QUOTE_STEP + 2) as f32;
                snapshot.append_color(&bar, &graphene::Rect::new(x, y0, 3.0, height as f32));
            }
            if let Some(Some(marker)) = markers.get(number as usize) {
                let layout = view.create_pango_layout(Some(marker));
                let (width, _) = layout.pixel_size();
                let indent = indent_of(&shape, &kept);
                let x = x0 + (indent - 6 - width) as f32;
                snapshot.save();
                snapshot.translate(&graphene::Point::new(x, y0));
                snapshot.append_layout(&layout, &colour);
                snapshot.restore();
            }
        }
    }

    // --- Formatting.

    /// The lines from the selection's first to its last, or the caret's.
    fn selected_lines(&self) -> std::ops::RangeInclusive<usize> {
        let buffer = &self.0.buffer;
        let (start, end) = buffer.selection_bounds().unwrap_or_else(|| {
            let caret = buffer.iter_at_mark(&buffer.get_insert());
            (caret, caret)
        });
        let mut last = end.line();
        // A selection ending at a line's start does not take that line.
        if end.starts_line() && end.line() > start.line() {
            last -= 1;
        }
        start.line() as usize..=last as usize
    }

    /// What the format bar shows now.
    pub fn formats(&self) -> Formats {
        let buffer = &self.0.buffer;
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        let marks = match buffer.selection_bounds() {
            Some((start, end)) => {
                let mut marks = Marks::default();
                for mark in Mark::ALL {
                    mark.set(&mut marks, self.all_have(mark, &start, &end));
                }
                marks
            }
            None => self.0.typing.get().unwrap_or_else(|| self.marks_before(caret.offset())),
        };
        let shape = self.0.table.borrow().get(caret.line() as usize);
        let list = match shape.kind {
            Kind::Item { ordered, .. } => Some(ordered),
            _ => None,
        };
        Formats { marks, list, quote: shape.quote, link: self.link_around(&caret).map(|(_, _, address)| address) }
    }

    fn tell_formats(&self) {
        if let Some(tell) = self.0.formats.borrow().clone() {
            tell(&self.formats());
        }
    }

    fn all_have(&self, mark: Mark, start: &gtk::TextIter, end: &gtk::TextIter) -> bool {
        let Some(tag) = self.0.buffer.tag_table().lookup(mark.tag()) else { return false };
        let mut iter = *start;
        let mut any = false;
        while iter < *end {
            let character = iter.char();
            if character != '\n' && character != LINE_BREAK {
                if !iter.has_tag(&tag) {
                    return false;
                }
                any = true;
            }
            iter.forward_char();
        }
        any
    }

    /// Bold, Italic, Underline or Strikethrough: over the selection, off where all of it has it, else on; with
    /// nothing selected, for what is typed next.
    pub fn toggle(&self, mark: Mark) {
        let buffer = &self.0.buffer;
        match buffer.selection_bounds() {
            Some((start, end)) => {
                let on = !self.all_have(mark, &start, &end);
                buffer.begin_user_action();
                self.each_editable(&start, &end, |start, end| {
                    if on {
                        buffer.apply_tag_by_name(mark.tag(), start, end);
                    } else {
                        buffer.remove_tag_by_name(mark.tag(), start, end);
                    }
                });
                buffer.end_user_action();
                self.queue_refresh(true);
            }
            None => {
                let caret = buffer.iter_at_mark(&buffer.get_insert()).offset();
                let mut marks = self.0.typing.get().unwrap_or_else(|| self.marks_before(caret));
                let was = mark.of(&marks);
                mark.set(&mut marks, !was);
                self.0.typing.set(Some(marks));
                self.0.typing_at.set(caret);
                self.tell_formats();
            }
        }
    }

    /// Runs `apply` over each part of `start` to `end` that can be edited (not a kept block).
    fn each_editable(&self, start: &gtk::TextIter, end: &gtk::TextIter, mut apply: impl FnMut(&gtk::TextIter, &gtk::TextIter)) {
        let Some(kept) = self.0.buffer.tag_table().lookup("kept") else {
            apply(start, end);
            return;
        };
        let mut from = *start;
        while from < *end {
            if from.has_tag(&kept) {
                if !from.forward_to_tag_toggle(Some(&kept)) {
                    break;
                }
                continue;
            }
            let mut to = from;
            if !to.forward_to_tag_toggle(Some(&kept)) || to > *end {
                to = *end;
            }
            apply(&from, &to);
            from = to;
        }
    }

    /// Takes every mark and link off the selection; with nothing selected, off what is typed next.
    pub fn remove_formatting(&self) {
        let buffer = &self.0.buffer;
        let Some((start, end)) = buffer.selection_bounds() else {
            self.0.typing.set(Some(Marks::default()));
            self.0.typing_at.set(buffer.iter_at_mark(&buffer.get_insert()).offset());
            self.tell_formats();
            return;
        };
        let mut tags: Vec<gtk::TextTag> =
            Mark::ALL.iter().filter_map(|mark| buffer.tag_table().lookup(mark.tag())).collect();
        tags.extend(self.link_tags());
        buffer.begin_user_action();
        self.each_editable(&start, &end, |start, end| {
            for tag in &tags {
                buffer.remove_tag(tag, start, end);
            }
        });
        buffer.end_user_action();
        self.queue_refresh(true);
    }

    /// Changes the shape of each selected line that can be edited.
    fn reshape(&self, change: impl Fn(&Shape) -> Shape) {
        let lines = self.selected_lines();
        {
            let mut table = self.0.table.borrow_mut();
            for line in lines.clone() {
                let shape = table.get(line);
                if !shape.is_kept() {
                    table.set(line, change(&shape));
                }
            }
        }
        self.0.dirty.borrow_mut().extend(lines);
        self.queue_refresh(true);
    }

    /// The selected lines as a list, numbered or not; as paragraphs when all of them are that list already.
    pub fn toggle_list(&self, ordered: bool) {
        let lines = self.selected_lines();
        let table = self.0.table.borrow().clone();
        let all = lines
            .clone()
            .filter(|line| !table.get(*line).is_kept())
            .all(|line| matches!(table.get(line).kind, Kind::Item { ordered: same, .. } if same == ordered));
        self.reshape(|shape| {
            let kind = match shape.kind {
                _ if all => Kind::Paragraph(None),
                Kind::Item { depth, .. } => Kind::Item { ordered, depth },
                _ => Kind::Item { ordered, depth: 0 },
            };
            Shape { kind, quote: shape.quote }
        });
    }

    /// The selected lines quoted one level more, or less.
    pub fn quote(&self, more: bool) {
        self.reshape(|shape| Shape {
            kind: shape.kind.clone(),
            quote: cera_core::composer::lines::quoted(shape.quote, more),
        });
    }

    /// The selected items one level deeper, or out (Indent and Outdent, Tab and Shift+Tab); false when no selected
    /// line is an item.
    pub fn indent_items(&self, deeper: bool) -> bool {
        let lines = self.selected_lines();
        let table = self.0.table.borrow().clone();
        if !lines.clone().any(|line| matches!(table.get(line).kind, Kind::Item { .. })) {
            return false;
        }
        let first = *lines.start();
        // Never deeper than one past the item before (the core's rule).
        let above = first.checked_sub(1).and_then(|before| match table.get(before).kind {
            Kind::Item { depth, .. } => Some(depth),
            _ => None,
        });
        self.reshape(|shape| match shape.kind {
            Kind::Item { ordered, depth } => match cera_core::composer::lines::indented(depth, deeper, above) {
                Some(depth) => Shape { kind: Kind::Item { ordered, depth }, quote: shape.quote },
                None => Shape { kind: Kind::Paragraph(None), quote: shape.quote },
            },
            _ => shape.clone(),
        });
        true
    }

    /// The link around `iter`: where it starts and ends, and its address.
    fn link_around(&self, iter: &gtk::TextIter) -> Option<(i32, i32, String)> {
        let links = self.0.links.borrow().clone();
        let before = (iter.offset() > 0).then(|| self.0.buffer.iter_at_offset(iter.offset() - 1));
        for (index, address) in links.iter().enumerate() {
            let Some(tag) = self.0.buffer.tag_table().lookup(&format!("link-{index}")) else { continue };
            let at = if iter.has_tag(&tag) { Some(*iter) } else { before.filter(|before| before.has_tag(&tag)) };
            let Some(mut start) = at else { continue };
            let mut end = start;
            if !start.starts_tag(Some(&tag)) {
                start.backward_to_tag_toggle(Some(&tag));
            }
            end.forward_to_tag_toggle(Some(&tag));
            return Some((start.offset(), end.offset(), address.clone()));
        }
        None
    }

    /// What Link… starts from: the selected text, or the link at the caret with its text; and whether there is text
    /// to link (a selection or a link) or the dialog asks for it.
    pub fn link_start(&self) -> (Option<String>, Option<String>) {
        let buffer = &self.0.buffer;
        if let Some((start, end)) = buffer.selection_bounds() {
            let address = self.link_around(&start).filter(|(from, to, _)| *from <= start.offset() && *to >= end.offset());
            return (Some(buffer.text(&start, &end, false).to_string()), address.map(|(_, _, address)| address));
        }
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        match self.link_around(&caret) {
            Some((from, to, address)) => {
                let text = buffer.text(&buffer.iter_at_offset(from), &buffer.iter_at_offset(to), false).to_string();
                (Some(text), Some(address))
            }
            None => (None, None),
        }
    }

    /// Links the selection (or the link at the caret) to `address`, or, with neither, puts `text` in linked; none
    /// takes the link off.
    pub fn set_link(&self, address: Option<&str>, text: &str) {
        let buffer = &self.0.buffer;
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        let range = buffer
            .selection_bounds()
            .map(|(start, end)| (start.offset(), end.offset()))
            .or_else(|| self.link_around(&caret).map(|(from, to, _)| (from, to)));
        buffer.begin_user_action();
        let (from, to) = match range {
            Some(range) => range,
            None => {
                let Some(address) = address else {
                    buffer.end_user_action();
                    return;
                };
                let words = if text.trim().is_empty() { address } else { text };
                let start = caret.offset();
                let mut at = caret;
                buffer.insert_interactive(&mut at, words, true);
                (start, start + words.chars().count() as i32)
            }
        };
        let links = self.link_tags();
        let (start, end) = (buffer.iter_at_offset(from), buffer.iter_at_offset(to));
        self.each_editable(&start, &end, |start, end| {
            for tag in &links {
                buffer.remove_tag(tag, start, end);
            }
        });
        if let Some(address) = address {
            let tag = self.link_tag(address);
            let (start, end) = (buffer.iter_at_offset(from), buffer.iter_at_offset(to));
            self.each_editable(&start, &end, |start, end| buffer.apply_tag(&tag, start, end));
        }
        buffer.end_user_action();
        self.queue_refresh(true);
    }

    // --- Keys within the text.

    fn add_keys(&self) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = self.weak();
        keys.connect_key_pressed(move |_, key, code, modifiers| {
            let Some(body) = Body::from(&weak) else { return glib::Propagation::Proceed };
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            let list = modifiers == gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK && !body.0.plain.get();
            if body.mention_key(key, modifiers) {
                return glib::Propagation::Stop;
            }
            let stop = match key {
                // Numbered List and Bulleted List on Ctrl+Shift+7 and Ctrl+Shift+8 (`docs/shortcuts.md`): known by the
                // key that types the digit, since with Shift held it types another character on every layout.
                _ if list && digit_key(&body.0.view, code, '7') => {
                    body.toggle_list(true);
                    true
                }
                _ if list && digit_key(&body.0.view, code, '8') => {
                    body.toggle_list(false);
                    true
                }
                gdk::Key::Return | gdk::Key::KP_Enter if modifiers == gdk::ModifierType::SHIFT_MASK => {
                    body.0.buffer.insert_interactive_at_cursor(&LINE_BREAK.to_string(), true);
                    true
                }
                gdk::Key::Return | gdk::Key::KP_Enter if modifiers.is_empty() => body.leave_empty_item(),
                gdk::Key::BackSpace if modifiers.is_empty() => body.outdent_at_start(),
                gdk::Key::Tab if modifiers.is_empty() => body.indent_items(true),
                _ if modifiers == gdk::ModifierType::CONTROL_MASK && key.to_lower() == gdk::Key::z => body.undo_link(),
                gdk::Key::ISO_Left_Tab | gdk::Key::Tab if modifiers == gdk::ModifierType::SHIFT_MASK => body.indent_items(false),
                _ => false,
            };
            if stop { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        self.0.view.add_controller(keys);
    }

    // --- @mentions (`cera_core::mentions`, DESIGN.md, "The composer", An @mention).

    /// Offers @mentions in a rich draft: `choices` gives the rows for what follows the "@".
    pub fn connect_mentions(&self, choices: impl Fn(&str) -> Vec<Choice> + 'static) {
        let list = MentionList::new(&self.0.widget);
        let weak = self.weak();
        list.connect_take(move |choice| {
            if let Some(body) = Body::from(&weak) {
                body.take_mention(&choice);
            }
        });
        // The list goes with the focus: a click elsewhere, another field.
        let focus = gtk::EventControllerFocus::new();
        let weak = self.weak();
        focus.connect_leave(move |_| {
            if let Some(body) = Body::from(&weak) {
                body.hide_mention();
            }
        });
        self.0.view.add_controller(focus);
        self.0.mention.replace(Some(Mentioning { list, choices: Rc::new(choices), shown: RefCell::default(), dismissed: Cell::new(None) }));
    }

    /// Shows the card of a mention hovered, through `show` (DESIGN.md, "The composer", An @mention, D-0093).
    pub fn connect_person_hover(&self, show: impl Fn(&Address, gdk::Rectangle, Box<dyn FnOnce(gtk::Popover)>) + 'static) {
        self.0.hovering.replace(Some(Hovering {
            show: Rc::new(show),
            over: RefCell::default(),
            timer: RefCell::default(),
            popover: RefCell::default(),
            closing: RefCell::default(),
            inside: Cell::new(false),
        }));
        let motion = gtk::EventControllerMotion::new();
        let weak = self.weak();
        motion.connect_motion(move |_, x, y| {
            if let Some(body) = Body::from(&weak) {
                body.hover_at(x, y);
            }
        });
        let weak = self.weak();
        motion.connect_leave(move |_| {
            if let Some(body) = Body::from(&weak) {
                body.hover_left();
            }
        });
        self.0.view.add_controller(motion);
    }

    /// The person a mention under (`x`, `y`) in the view names, with a rectangle at its start in the body's coordinates.
    fn mention_at(&self, x: f64, y: f64) -> Option<(Address, gdk::Rectangle)> {
        let inner = &self.0;
        let buffer = &inner.buffer;
        let (bx, by) = inner.view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let iter = inner.view.iter_at_location(bx, by)?;
        let place = inner.view.iter_location(&iter);
        if bx < place.x() || bx > place.x() + place.width().max(1) || by < place.y() || by > place.y() + place.height() {
            return None;
        }
        let run = |tag: &gtk::TextTag| -> Option<(gtk::TextIter, String)> {
            if !iter.has_tag(tag) {
                return None;
            }
            let mut start = iter;
            if !start.starts_tag(Some(tag)) {
                start.backward_to_tag_toggle(Some(tag));
            }
            let mut end = iter;
            end.forward_to_tag_toggle(Some(tag));
            Some((start, buffer.slice(&start, &end, true).to_string()))
        };
        let mut found: Option<(gtk::TextIter, Address)> = None;
        for (index, link) in self.0.links.borrow().iter().enumerate() {
            let Some(tag) = buffer.tag_table().lookup(&format!("link-{index}")) else { continue };
            if let Some((start, text)) = run(&tag)
                && let Some(email) = cera_core::mentions::mentioned(&text, Some(link))
            {
                found = Some((start, Address { name: text.trim().trim_start_matches(cera_core::mentions::SIGN).to_owned(), email: email.to_owned() }));
            }
        }
        for (index, email) in self.0.names.borrow().iter().enumerate() {
            let Some(tag) = buffer.tag_table().lookup(&format!("name-{index}")) else { continue };
            if let Some((start, text)) = run(&tag) {
                found = Some((start, Address { name: text.trim().to_owned(), email: email.clone() }));
            }
        }
        let (start, person) = found?;
        let rect = inner.view.iter_location(&start);
        let (wx, wy) = inner.view.buffer_to_window_coords(gtk::TextWindowType::Widget, rect.x(), rect.y());
        let point = graphene::Point::new(wx as f32, wy as f32);
        let point = inner.view.compute_point(&inner.widget, &point).unwrap_or(point);
        Some((person, gdk::Rectangle::new(point.x() as i32, point.y() as i32, 1, rect.height().max(1))))
    }

    /// The pointer moved over the text: a mention under it gets its card after a pause; leaving a mention ends it.
    fn hover_at(&self, x: f64, y: f64) {
        if self.0.hovering.borrow().is_none() {
            return;
        }
        let at = self.mention_at(x, y);
        let weak = self.weak();
        let hovering = self.0.hovering.borrow();
        let Some(hovering) = hovering.as_ref() else { return };
        let email = at.as_ref().map(|(person, _)| person.email.to_lowercase());
        if *hovering.over.borrow() == email {
            return;
        }
        hovering.over.replace(email.clone());
        if let Some(timer) = hovering.timer.take() {
            timer.remove();
        }
        let Some((person, rect)) = at else {
            self.close_card_soon();
            return;
        };
        // Another person's card shows no more than this one's.
        if hovering.popover.borrow().is_some() {
            self.close_card();
            hovering.over.replace(Some(person.email.to_lowercase()));
        }
        if let Some(closing) = hovering.closing.take() {
            closing.remove();
        }
        let timer = glib::timeout_add_local_once(HOVER_AFTER, move || {
            let Some(body) = Body::from(&weak) else { return };
            let hovering = body.0.hovering.borrow();
            let Some(hovering) = hovering.as_ref() else { return };
            hovering.timer.take();
            let (show, weak) = (Rc::clone(&hovering.show), body.weak());
            show(
                &person,
                rect,
                Box::new(move |popover| {
                    let Some(body) = Body::from(&weak) else {
                        popover.popdown();
                        return;
                    };
                    body.hold_card(popover);
                }),
            );
        });
        hovering.timer.replace(Some(timer));
    }

    /// A card is up: kept to close it, and kept open while the pointer is over it.
    fn hold_card(&self, popover: gtk::Popover) {
        let hovering = self.0.hovering.borrow();
        let Some(hovering) = hovering.as_ref() else {
            popover.popdown();
            return;
        };
        // A card shown for a mention the pointer has left meanwhile goes at once.
        if hovering.over.borrow().is_none() {
            popover.popdown();
            return;
        }
        let motion = gtk::EventControllerMotion::new();
        let weak = self.weak();
        motion.connect_enter(move |_, _, _| {
            if let Some(body) = Body::from(&weak) {
                body.card_entered(true);
            }
        });
        let weak = self.weak();
        motion.connect_leave(move |_| {
            if let Some(body) = Body::from(&weak) {
                body.card_entered(false);
            }
        });
        popover.add_controller(motion);
        hovering.popover.replace(Some(popover));
    }

    fn card_entered(&self, inside: bool) {
        if let Some(hovering) = self.0.hovering.borrow().as_ref() {
            hovering.inside.set(inside);
            if inside && let Some(closing) = hovering.closing.take() {
                closing.remove();
            }
        }
        if !inside {
            self.close_card_soon();
        }
    }

    /// The pointer left the text view: the card closes a moment later, unless the pointer is on it.
    fn hover_left(&self) {
        if let Some(hovering) = self.0.hovering.borrow().as_ref() {
            hovering.over.replace(None);
            if let Some(timer) = hovering.timer.take() {
                timer.remove();
            }
        }
        self.close_card_soon();
    }

    fn close_card_soon(&self) {
        let weak = self.weak();
        let hovering = self.0.hovering.borrow();
        let Some(hovering) = hovering.as_ref() else { return };
        if hovering.popover.borrow().is_none() || hovering.closing.borrow().is_some() {
            return;
        }
        let closing = glib::timeout_add_local_once(HOVER_LINGER, move || {
            let Some(body) = Body::from(&weak) else { return };
            let kept = body.0.hovering.borrow().as_ref().is_some_and(|hovering| {
                hovering.closing.take();
                hovering.inside.get() || hovering.over.borrow().is_some()
            });
            if !kept {
                body.close_card();
            }
        });
        hovering.closing.replace(Some(closing));
    }

    /// Closes the card and forgets the hover: a key pressed, the text changed, the focus left.
    fn close_card(&self) {
        let popover = {
            let hovering = self.0.hovering.borrow();
            let Some(hovering) = hovering.as_ref() else { return };
            if let Some(timer) = hovering.timer.take() {
                timer.remove();
            }
            if let Some(closing) = hovering.closing.take() {
                closing.remove();
            }
            hovering.inside.set(false);
            hovering.popover.take()
        };
        if let Some(popover) = popover {
            popover.popdown();
        }
    }

    /// The people the text mentions, in its order, each address once, named as the mention says.
    pub fn mentions(&self) -> Vec<Address> {
        let buffer = &self.0.buffer;
        let links = self.0.links.borrow().clone();
        let mut found: Vec<(i32, Address)> = Vec::new();
        for (index, address) in links.iter().enumerate() {
            if !address.starts_with("mailto:") {
                continue;
            }
            let Some(tag) = buffer.tag_table().lookup(&format!("link-{index}")) else { continue };
            let mut iter = buffer.start_iter();
            loop {
                if !iter.has_tag(&tag) && !iter.forward_to_tag_toggle(Some(&tag)) {
                    break;
                }
                if !iter.has_tag(&tag) {
                    break;
                }
                let start = iter;
                iter.forward_to_tag_toggle(Some(&tag));
                let text = buffer.slice(&start, &iter, true).to_string();
                if let Some(email) = cera_core::mentions::mentioned(&text, Some(address)) {
                    let name = text.trim().trim_start_matches(cera_core::mentions::SIGN).to_owned();
                    found.push((start.offset(), Address { name, email: email.to_owned() }));
                }
                if iter.is_end() {
                    break;
                }
            }
        }
        // A plain draft's names: the runs its tags mark, the words as they stand (no "@" and no link).
        let names = self.0.names.borrow().clone();
        for (index, email) in names.iter().enumerate() {
            let Some(tag) = buffer.tag_table().lookup(&format!("name-{index}")) else { continue };
            let mut iter = buffer.start_iter();
            loop {
                if !iter.has_tag(&tag) && !iter.forward_to_tag_toggle(Some(&tag)) {
                    break;
                }
                if !iter.has_tag(&tag) {
                    break;
                }
                let start = iter;
                iter.forward_to_tag_toggle(Some(&tag));
                let name = buffer.slice(&start, &iter, true).to_string().trim().to_owned();
                if !name.is_empty() {
                    found.push((start.offset(), Address { name, email: email.clone() }));
                }
                if iter.is_end() {
                    break;
                }
            }
        }
        found.sort_by_key(|(at, _)| *at);
        let mut people: Vec<Address> = Vec::new();
        for (_, person) in found {
            if !people.iter().any(|known| known.email.eq_ignore_ascii_case(&person.email)) {
                people.push(person);
            }
        }
        people
    }

    fn queue_mention(&self) {
        if self.0.mention.borrow().is_none() || self.0.mention_queued.replace(true) {
            return;
        }
        let weak = self.weak();
        glib::idle_add_local_once(move || {
            if let Some(body) = Body::from(&weak) {
                body.0.mention_queued.set(false);
                body.follow_mention();
            }
        });
    }

    /// The mention being typed at the caret, if one is: where its "@" is and what follows it. In a rich draft and a
    /// plain one, with nothing selected, and never in a link or a plain draft's name run (a mention made) or a kept
    /// block.
    fn mention_typed(&self) -> Option<(i32, String)> {
        let inner = &self.0;
        let buffer = &inner.buffer;
        if inner.loading.get() || buffer.has_selection() {
            return None;
        }
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = caret;
        start.set_line_offset(0);
        let text = buffer.slice(&start, &caret, true).to_string();
        let typing = cera_core::mentions::typing(&text)?;
        let at = start.offset() + text[..typing.at].chars().count() as i32;
        let sign = buffer.iter_at_offset(at);
        let kept = buffer.tag_table().lookup("kept");
        let mut tags = self.link_tags();
        tags.extend(self.name_tags());
        tags.extend(kept);
        let mut iter = sign;
        while iter < caret {
            if tags.iter().any(|tag| iter.has_tag(tag)) {
                return None;
            }
            iter.forward_char();
        }
        Some((at, typing.query))
    }

    /// Shows the list for the mention being typed, or hides it: rows only while some match, and never again for an
    /// "@" whose list Escape closed.
    fn follow_mention(&self) {
        let typed = self.mention_typed();
        let rows = {
            let mention = self.0.mention.borrow();
            let Some(mention) = mention.as_ref() else { return };
            match &typed {
                None => {
                    mention.dismissed.set(None);
                    None
                }
                Some((at, _)) if mention.dismissed.get() == Some(*at) => None,
                Some((at, query)) => {
                    if mention.list.is_open() && mention.shown.borrow().as_ref() == Some(&(*at, query.clone())) {
                        return;
                    }
                    Some((*at, query.clone(), (mention.choices)(query)))
                }
            }
        };
        let mention = self.0.mention.borrow();
        let Some(mention) = mention.as_ref() else { return };
        match rows {
            Some((at, query, choices)) if !choices.is_empty() => {
                let iter = self.0.buffer.iter_at_offset(at);
                let rect = self.0.view.iter_location(&iter);
                let (x, y) = self.0.view.buffer_to_window_coords(gtk::TextWindowType::Widget, rect.x(), rect.y());
                let point = graphene::Point::new(x as f32, y as f32);
                let point = self.0.view.compute_point(&self.0.widget, &point).unwrap_or(point);
                mention.shown.replace(Some((at, query)));
                mention.list.show(choices, gdk::Rectangle::new(point.x() as i32, point.y() as i32, 1, rect.height().max(1)));
            }
            _ => {
                mention.shown.replace(None);
                mention.list.hide();
            }
        }
    }

    fn hide_mention(&self) {
        if let Some(mention) = self.0.mention.borrow().as_ref() {
            mention.shown.replace(None);
            mention.list.hide();
        }
    }

    /// The mention's keys while its list shows (Up, Down, Page Up, Page Down, Return, Escape), and Backspace at a
    /// mention's end; whether the key was taken.
    fn mention_key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        if !modifiers.is_empty() {
            return false;
        }
        let open = self.0.mention.borrow().as_ref().is_some_and(|mention| mention.list.is_open());
        match key {
            gdk::Key::BackSpace => self.backspace_mention(),
            _ if !open => false,
            gdk::Key::Down | gdk::Key::Up | gdk::Key::Page_Down | gdk::Key::Page_Up => {
                let step = match key {
                    gdk::Key::Down => 1,
                    gdk::Key::Up => -1,
                    gdk::Key::Page_Down => 5,
                    _ => -5,
                };
                if let Some(mention) = self.0.mention.borrow().as_ref() {
                    mention.list.step(step);
                }
                true
            }
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                // The rows are brought up to the text first (Go To's rule 7).
                self.follow_mention();
                let chosen = self.0.mention.borrow().as_ref().filter(|mention| mention.list.is_open()).and_then(|mention| mention.list.highlighted());
                match chosen {
                    Some(choice) => {
                        self.take_mention(&choice);
                        true
                    }
                    None => false,
                }
            }
            gdk::Key::Escape => {
                if let Some(mention) = self.0.mention.borrow().as_ref() {
                    mention.dismissed.set(mention.shown.borrow().as_ref().map(|(at, _)| *at));
                }
                self.hide_mention();
                true
            }
            _ => false,
        }
    }

    /// Writes the mention of `choice` over the "@" and what follows it, linked to the person, and a space after it
    /// unless one follows; the caret after it. One step of Undo.
    fn take_mention(&self, choice: &Choice) {
        let Some((at, _)) = self.0.mention.borrow().as_ref().and_then(|mention| mention.shown.borrow().clone()) else { return };
        let buffer = &self.0.buffer;
        let caret = buffer.iter_at_mark(&buffer.get_insert()).offset();
        if caret < at {
            return;
        }
        // A rich draft's mention is "@" and the name linked to the person; a plain one's is the clean name, its run known
        // to the composer by a tag of no look (D-0093).
        let plain = self.0.plain.get();
        let (text, link) = if plain {
            (cera_core::mentions::written_plain(choice), format!("mailto:{}", choice.email))
        } else {
            cera_core::mentions::written(choice)
        };
        let length = text.chars().count() as i32;
        buffer.begin_user_action();
        let (mut start, mut end) = (buffer.iter_at_offset(at), buffer.iter_at_offset(caret));
        buffer.delete(&mut start, &mut end);
        let mut iter = buffer.iter_at_offset(at);
        buffer.insert(&mut iter, &text);
        let (start, end) = (buffer.iter_at_offset(at), buffer.iter_at_offset(at + length));
        for tag in self.link_tags().into_iter().chain(self.name_tags()) {
            buffer.remove_tag(&tag, &start, &end);
        }
        if plain {
            buffer.apply_tag(&self.name_tag(&choice.email), &start, &end);
        } else {
            buffer.apply_tag(&self.link_tag(&link), &start, &end);
        }
        // A space after it (none before a space or a mark that ends a phrase), the caret after that space.
        let next = Some(buffer.iter_at_offset(at + length).char()).filter(|next| *next != '\0');
        let spaced = cera_core::mentions::space_follows(next);
        if spaced {
            let mut iter = buffer.iter_at_offset(at + length);
            buffer.insert(&mut iter, " ");
        }
        // After the space, or before a space or a mark that ends a phrase, right after the name.
        let after = if spaced || next == Some(' ') { at + length + 1 } else { at + length };
        buffer.place_cursor(&buffer.iter_at_offset(after));
        buffer.end_user_action();
        self.0.made_link.set(None);
        self.hide_mention();
        // The link went on after the text: the composer hears of the mention now.
        self.queue_refresh(true);
    }

    /// Backspace at the end of a mention takes its last word, the rest still linked to the person, or the whole mention
    /// when one word is left (`cera_core::mentions::shortened`); whether it did.
    fn backspace_mention(&self) -> bool {
        let buffer = &self.0.buffer;
        if buffer.has_selection() {
            return false;
        }
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        if caret.offset() == 0 {
            return false;
        }
        let before = buffer.iter_at_offset(caret.offset() - 1);
        if self.0.plain.get() {
            return self.backspace_name(&before, &caret);
        }
        let links = self.0.links.borrow().clone();
        let found = links.iter().enumerate().find_map(|(index, address)| {
            let tag = buffer.tag_table().lookup(&format!("link-{index}"))?;
            (before.has_tag(&tag) && !caret.has_tag(&tag)).then(|| (tag, address.clone()))
        });
        let Some((tag, address)) = found else { return false };
        let mut start = before;
        if !start.starts_tag(Some(&tag)) {
            start.backward_to_tag_toggle(Some(&tag));
        }
        let text = buffer.slice(&start, &caret, true).to_string();
        if cera_core::mentions::mentioned(&text, Some(&address)).is_none() {
            return false;
        }
        let keep = cera_core::mentions::shortened(&text).map_or(0, |kept| kept.chars().count() as i32);
        buffer.begin_user_action();
        let (mut from, mut to) = (buffer.iter_at_offset(start.offset() + keep), caret);
        buffer.delete(&mut from, &mut to);
        buffer.end_user_action();
        true
    }

    /// [`Body::backspace_mention`] in a plain draft: the run of a name, which the composer knows by its tag, loses its last
    /// word, or all of it when one is left (`cera_core::mentions::shortened_name`); whether it did.
    fn backspace_name(&self, before: &gtk::TextIter, caret: &gtk::TextIter) -> bool {
        let buffer = &self.0.buffer;
        let Some(tag) = self.name_tags().into_iter().find(|tag| before.has_tag(tag) && !caret.has_tag(tag)) else { return false };
        let mut start = *before;
        if !start.starts_tag(Some(&tag)) {
            start.backward_to_tag_toggle(Some(&tag));
        }
        let text = buffer.slice(&start, caret, true).to_string();
        let keep = cera_core::mentions::shortened_name(&text).map_or(0, |kept| kept.chars().count() as i32);
        buffer.begin_user_action();
        let (mut from, mut to) = (buffer.iter_at_offset(start.offset() + keep), *caret);
        buffer.delete(&mut from, &mut to);
        buffer.end_user_action();
        true
    }

    /// Return on an empty item ends the list there, as every editor does.
    fn leave_empty_item(&self) -> bool {
        let buffer = &self.0.buffer;
        if buffer.has_selection() {
            return false;
        }
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        let line = caret.line() as usize;
        let shape = self.0.table.borrow().get(line);
        let empty = caret.starts_line() && caret.ends_line();
        match shape.kind {
            Kind::Item { .. } if empty => {
                self.0.table.borrow_mut().set(line, Shape { kind: Kind::Paragraph(None), quote: shape.quote });
                self.0.dirty.borrow_mut().push(line);
                self.queue_refresh(true);
                true
            }
            _ => false,
        }
    }

    /// BackSpace at the start of an item or a quoted line takes it out a step before it joins the line above.
    fn outdent_at_start(&self) -> bool {
        let buffer = &self.0.buffer;
        if buffer.has_selection() {
            return false;
        }
        let caret = buffer.iter_at_mark(&buffer.get_insert());
        if !caret.starts_line() {
            return false;
        }
        let line = caret.line() as usize;
        let shape = self.0.table.borrow().get(line);
        let new = match shape.kind {
            Kind::Item { ordered, depth } if depth > 0 => Shape { kind: Kind::Item { ordered, depth: depth - 1 }, quote: shape.quote },
            Kind::Item { .. } => Shape { kind: Kind::Paragraph(None), quote: shape.quote },
            Kind::Paragraph(_) if shape.quote > 0 => Shape { kind: shape.kind.clone(), quote: shape.quote - 1 },
            _ => return false,
        };
        self.0.table.borrow_mut().set(line, new);
        self.0.dirty.borrow_mut().push(line);
        self.queue_refresh(true);
        true
    }
}

/// Whether `tag` is on any of the text from `start` to `end`.
fn touches(tag: &gtk::TextTag, start: &gtk::TextIter, end: &gtk::TextIter) -> bool {
    let mut at = *start;
    at.has_tag(tag) || (at.forward_to_tag_toggle(Some(tag)) && at < *end)
}

/// Whether the key `code` types `digit` at any of its levels: the digit row's key on any layout, the keypad's too.
fn digit_key(view: &gtk::TextView, code: u32, digit: char) -> bool {
    view.display().map_keycode(code).is_some_and(|keys| keys.iter().any(|(_, key)| key.to_unicode() == Some(digit)))
}

/// A line's left margin: the quote's and the list's steps.
fn indent_of(shape: &Shape, kept: &[Kept]) -> i32 {
    match shape.kind {
        Kind::Kept(index) if kept.get(index).is_some_and(|block| block.kind == KeptKind::Quote) => MARGIN + QUOTE_STEP,
        Kind::Kept(_) => MARGIN,
        Kind::Item { depth, .. } => MARGIN + i32::from(shape.quote) * QUOTE_STEP + (i32::from(depth) + 1) * ITEM_STEP,
        Kind::Paragraph(_) => MARGIN + i32::from(shape.quote) * QUOTE_STEP,
    }
}

/// What a picture shows until it is loaded, or when it cannot be.
fn placeholder(view: &gtk::TextView) -> gtk::IconPaintable {
    let theme = gtk::IconTheme::for_display(&view.display());
    theme.lookup_icon("cera-image-symbolic", &[], 48, 1, gtk::TextDirection::None, gtk::IconLookupFlags::empty())
}

/// The markers' and bars' layer over the text's margin.
mod margins {
    use std::cell::RefCell;

    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    /// Draws what the body asks.
    pub type Draw = Box<dyn Fn(&gtk::Widget, &gtk::Snapshot)>;

    #[derive(Default)]
    pub struct Imp {
        pub draw: RefCell<Option<Draw>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Imp {
        const NAME: &'static str = "CeraComposerMargins";
        type Type = super::Margins;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Imp {}

    impl WidgetImpl for Imp {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if let Some(draw) = &*self.draw.borrow() {
                let widget: gtk::Widget = self.obj().clone().upcast();
                draw(&widget, snapshot);
            }
        }
    }
}

glib::wrapper! {
    pub struct Margins(ObjectSubclass<margins::Imp>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

use gtk::subclass::prelude::ObjectSubclassIsExt as _;

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of each link in the body, with its address.
    fn links(body: &Body) -> Vec<(String, String)> {
        let buffer = &body.0.buffer;
        let mut found: Vec<(String, String)> = Vec::new();
        let mut last: Option<String> = None;
        let mut iter = buffer.start_iter();
        while !iter.is_end() {
            let link = body.marks_at(&iter).1;
            if let Some(address) = &link {
                match found.last_mut() {
                    Some((text, known)) if last.as_ref() == Some(known) => text.push(iter.char()),
                    _ => found.push((iter.char().to_string(), address.clone())),
                }
            }
            last = link;
            iter.forward_char();
        }
        found
    }

    fn typed(body: &Body, text: &str) {
        for letter in text.chars() {
            body.0.buffer.insert_interactive_at_cursor(&letter.to_string(), true);
        }
    }

    /// An address typed becomes a link once a space or a line's end finishes it, its full stop left out; `http:`, a
    /// bare site name and a plain-text draft stay text; Ctrl+Z straight after takes the link off and keeps the text.
    #[test]
    fn a_typed_address_becomes_a_link_as_it_is_finished() {
        crate::gtk_test::run("a_typed_address_becomes_a_link_as_it_is_finished", || {
            let body = Body::new();
            typed(&body, "See https://proton.me/mail");
            assert!(links(&body).is_empty(), "not before it is finished");
            typed(&body, ". Or http://old.example/ and example.com, or write to ann@proton.me\n");
            assert_eq!(
                links(&body),
                [
                    ("https://proton.me/mail".to_owned(), "https://proton.me/mail".to_owned()),
                    ("ann@proton.me".to_owned(), "mailto:ann@proton.me".to_owned()),
                ]
            );
            typed(&body, "and https://proton.me/x ");
            assert_eq!(links(&body).len(), 3);
            assert!(body.undo_link(), "Ctrl+Z straight after");
            assert_eq!(links(&body).len(), 2, "the link came off");
            assert!(body.0.buffer.text(&body.0.buffer.start_iter(), &body.0.buffer.end_iter(), true).ends_with("https://proton.me/x "));
            assert!(!body.undo_link(), "only once: the text's own undo goes on");

            let plain = Body::new();
            plain.set_plain(true);
            typed(&plain, "See https://proton.me/mail ");
            assert!(links(&plain).is_empty(), "a plain-text draft stays plain text");
        });
    }

    /// An @mention (D-0065): "@" and a letter open the list under the "@", Return takes its first row, writing
    /// "@Anna Maria Berg" linked to her and a space after it; Backspace then takes the name back a word at a time, still
    /// linked, and the last word with the whole mention. Escape closes the list and the "@" stays text; an address being
    /// typed opens nothing.
    #[test]
    fn an_at_mention_is_chosen_and_taken_back_word_by_word() {
        crate::gtk_test::run("an_at_mention_is_chosen_and_taken_back_word_by_word", || {
            let body = Body::new();
            let window = gtk::Window::builder().child(body.widget()).default_width(500).default_height(300).build();
            window.present();
            let completion = Rc::new(cera_core::recipients::typing::Completion::new(vec![cera_core::recipients::Suggestion {
                key: "a".into(),
                name: "Anna Maria Berg".into(),
                kind: cera_core::recipients::SuggestionKind::Person { email: "anna@example.com".into(), proton: true },
            }]));
            body.connect_mentions(move |query| cera_core::mentions::choices(&completion, query, &[]));
            let open = |body: &Body| body.0.mention.borrow().as_ref().is_some_and(|mention| mention.list.is_open());
            let all = |body: &Body| body.0.buffer.text(&body.0.buffer.start_iter(), &body.0.buffer.end_iter(), true).to_string();
            let none = gdk::ModifierType::empty();
            typed(&body, "write to anna@exa");
            body.follow_mention();
            assert!(!open(&body), "an address being typed");
            body.0.buffer.set_text("");
            typed(&body, "Thanks @an");
            body.follow_mention();
            assert!(open(&body), "the list under the @");
            assert!(body.mention_key(gdk::Key::Return, none), "Return takes the first row");
            assert!(!open(&body));
            assert_eq!(all(&body), "Thanks @Anna Maria Berg ");
            assert_eq!(links(&body), [("@Anna Maria Berg".to_owned(), "mailto:anna@example.com".to_owned())]);
            assert_eq!(body.mentions(), [Address { name: "Anna Maria Berg".into(), email: "anna@example.com".into() }]);
            // The space after it deleted, the caret at the mention's end.
            let mut end = body.0.buffer.end_iter();
            end.backward_char();
            body.0.buffer.delete(&mut end, &mut body.0.buffer.end_iter());
            assert!(body.mention_key(gdk::Key::BackSpace, none));
            assert_eq!(links(&body), [("@Anna Maria".to_owned(), "mailto:anna@example.com".to_owned())], "the last name taken, still linked");
            assert!(body.mention_key(gdk::Key::BackSpace, none));
            assert_eq!(body.mentions()[0].name, "Anna");
            assert!(body.mention_key(gdk::Key::BackSpace, none));
            assert_eq!(all(&body), "Thanks ", "one word left: the whole mention goes");
            assert!(body.mentions().is_empty());
            assert!(!body.mention_key(gdk::Key::BackSpace, none), "plain text: Backspace is the text's own");
            // Escape closes the list; the same @ opens nothing more until another is begun.
            typed(&body, "@An");
            body.follow_mention();
            assert!(open(&body));
            assert!(body.mention_key(gdk::Key::Escape, none));
            typed(&body, "n");
            body.follow_mention();
            assert!(!open(&body), "the @ stays text");
            assert_eq!(all(&body), "Thanks @Ann");
        });
    }

    /// A plain-text draft has mentions too (D-0093): Return writes the clean name, no "@" and no link, the composer
    /// knows its run while it is open (for To and for Backspace, which shortens it by words), and the text stays plain.
    #[test]
    fn a_plain_draft_mention_is_the_clean_name_known_while_open() {
        crate::gtk_test::run("a_plain_draft_mention_is_the_clean_name_known_while_open", || {
            let body = Body::new();
            let window = gtk::Window::builder().child(body.widget()).default_width(500).default_height(300).build();
            window.present();
            body.set_plain(true);
            let completion = Rc::new(cera_core::recipients::typing::Completion::new(vec![cera_core::recipients::Suggestion {
                key: "a".into(),
                name: "Anna Maria Berg".into(),
                kind: cera_core::recipients::SuggestionKind::Person { email: "anna@example.com".into(), proton: true },
            }]));
            body.connect_mentions(move |query| cera_core::mentions::choices(&completion, query, &[]));
            let open = |body: &Body| body.0.mention.borrow().as_ref().is_some_and(|mention| mention.list.is_open());
            let all = |body: &Body| body.0.buffer.text(&body.0.buffer.start_iter(), &body.0.buffer.end_iter(), true).to_string();
            let none = gdk::ModifierType::empty();
            typed(&body, "write to anna@exa");
            body.follow_mention();
            assert!(!open(&body), "an address being typed");
            body.0.buffer.set_text("");
            typed(&body, "Thanks @an");
            body.follow_mention();
            assert!(open(&body), "the list opens in plain text too");
            assert!(body.mention_key(gdk::Key::Return, none));
            assert_eq!(all(&body), "Thanks Anna Maria Berg ", "the clean name: no @, no link");
            assert!(links(&body).is_empty());
            assert_eq!(body.mentions(), [Address { name: "Anna Maria Berg".into(), email: "anna@example.com".into() }]);
            let mut end = body.0.buffer.end_iter();
            end.backward_char();
            body.0.buffer.delete(&mut end, &mut body.0.buffer.end_iter());
            assert!(body.mention_key(gdk::Key::BackSpace, none));
            assert_eq!(all(&body), "Thanks Anna Maria");
            assert_eq!(body.mentions()[0].name, "Anna Maria", "still the person's run");
            assert!(body.mention_key(gdk::Key::BackSpace, none));
            assert!(body.mention_key(gdk::Key::BackSpace, none));
            assert_eq!(all(&body), "Thanks ");
            assert!(body.mentions().is_empty());
            assert!(!body.mention_key(gdk::Key::BackSpace, none), "then Backspace is the text's own");
        });
    }

    /// Text pasted has each of its addresses made a link; text typed within a link stays that link's.
    #[test]
    fn a_pasted_text_has_its_addresses_linked() {
        crate::gtk_test::run("a_pasted_text_has_its_addresses_linked", || {
            let body = Body::new();
            body.0.buffer.insert_interactive_at_cursor("Links: https://a.example/1, (https://b.example/2) and ann@proton.me.", true);
            assert_eq!(
                links(&body).into_iter().map(|(_, address)| address).collect::<Vec<_>>(),
                ["https://a.example/1", "https://b.example/2", "mailto:ann@proton.me"]
            );
            assert!(!body.undo_link(), "a paste is undone as text");
        });
    }
}
