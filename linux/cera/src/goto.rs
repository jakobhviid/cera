//! Go To on GNOME, and the one list every picker is (DESIGN.md, "What Go To is for, and its rules"; Vox Nubis's
//! `docs/palette.md`, section 2). An `AdwDialog` with a search field over a `GtkListView`; what it shows is a stack of
//! [`Level`]s: Go To's own list (Ctrl+K, or a letter typed in the list; the same in every window, `crate::one_list`),
//! Move to… (Ctrl+Shift+M), Label As… (Ctrl+B), a person's or an event's actions. A row whose Enter opens a list ("›") puts that list in the same place; Escape, Backspace in the
//! empty field or the back button go back a level, and at the top Escape closes, the focus going back where it was.
//!
//! **The test** for every list here: from what is on the screen, can the person tell exactly what Enter will do,
//! without remembering anything done earlier in the list? So the rows are the core's ([`cera_core::goto::Row`]):
//! one act each, said in the title, with no check or state of their own; Enter or a click does it. ↑, ↓, Page Up,
//! Page Down, Home and End move the highlight, and no other key acts on a row.
//!
//! What is searched is gathered as each level opens, and ordered only by what is typed and what was learned
//! (`quickpick`, copied from Vox Nubis), on this device only; the first row is highlighted from the start.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use adw::prelude::*;
use cera_core::goto::{Creates, Note, Row, RowKind, creation, search_row};
use gtk::{gdk, gio, glib};
use quickpick::{Candidate, FileStore, Hit, Query, Ranker};

/// What is learned of one family of lists, in one file of the data folder.
pub struct Learned {
    store: RefCell<Option<FileStore>>,
}

thread_local! {
    /// The copy of each file's learning the whole app shares, by file name.
    static SHARED: RefCell<HashMap<String, Rc<Learned>>> = RefCell::new(HashMap::new());
}

impl Learned {
    /// `file` in the data folder: `goto.json`, `pickers.json`. One copy for the app: every window that opens the same
    /// file holds the same learning, so what one learns or forgets is what all of them have.
    pub fn open(file: &str) -> Rc<Self> {
        SHARED.with_borrow_mut(|shared| {
            Rc::clone(shared.entry(file.to_owned()).or_insert_with(|| {
                let path: Option<PathBuf> = cera_linux::paths::paths().map(|paths| paths.data.join(file));
                Rc::new(Self { store: RefCell::new(path.map(FileStore::open)) })
            }))
        })
    }

    /// Nothing learned and nothing kept, for a test.
    #[cfg(test)]
    pub fn none() -> Rc<Self> {
        Rc::new(Self { store: RefCell::new(None) })
    }

    /// `id` picked for `typed`.
    pub fn learn(&self, id: &str, typed: &str) {
        let mut store = self.store.borrow_mut();
        let Some(store) = store.as_mut() else { return };
        let key = Query::parse(typed).key();
        let now = SystemTime::now();
        store.change(|learned| if key.is_empty() { learned.used(id, now) } else { learned.picked(id, &key, now) });
        if let Err(error) = store.save() {
            glib::g_warning!("cera", "Go To could not keep what it learned: {error}");
        }
    }

    /// Forgets everything learned (Preferences, Privacy and Security): the lists show the first run's order again.
    pub fn forget_all(&self) {
        let mut store = self.store.borrow_mut();
        let Some(store) = store.as_mut() else { return };
        store.change(quickpick::Store::forget_all);
        if let Err(error) = store.save() {
            glib::g_warning!("cera", "Go To could not forget what it learned: {error}");
        }
    }

    fn used(&self, id: &str) -> bool {
        self.store.borrow().as_ref().is_some_and(|store| store.store().last_used(id).is_some())
    }

    fn with<T>(&self, read: impl FnOnce(&quickpick::Store) -> T) -> T {
        let store = self.store.borrow();
        let empty = quickpick::Store::new();
        read(store.as_ref().map_or(&empty, FileStore::store))
    }
}

/// What shows before anything is typed.
#[derive(Clone, Copy)]
pub enum Before {
    /// A picker's or a person's: every row, those used most lately first.
    All,
    /// The Contacts window's: the rows whose IDs start with one of these, those used most lately first, then in the
    /// order given, at most this many (a contacts list has thousands, so it is never what shows first).
    With(&'static [&'static str], usize),
}

/// What Enter on a row does, told the row and the text typed: for a row that opens a list ("›"), the list. For any
/// other row it is called once the dialog has closed, and gives none.
pub type Act = Rc<dyn Fn(&Row, &str) -> Option<Level>>;

/// A creation row made from the text typed, where it reads as the thing to create.
pub type Reads = Rc<dyn Fn(&str) -> Option<Row>>;

/// One list: its rows, gathered as it opens, and what Enter does on them.
pub struct Level {
    /// What it is, for a screen reader and the dialog's title: "Go To", "Move to…", a person's name.
    pub title: String,
    pub placeholder: String,
    /// Which one it is about, shown at the top: a person's name and address (rule 3).
    pub header: Option<(String, String)>,
    /// A person's card in place of the header's two lines, the same card as the person popover's: made as the level
    /// shows, and filled from the stores (`crate::person_card`).
    pub person_card: Option<Rc<dyn Fn() -> gtk::Widget>>,
    pub rows: Vec<Row>,
    pub before: Before,
    /// The creation row (rule 9).
    pub create: Option<Create>,
    /// A creation row made from what is typed, where the text reads as the thing (the Calendar's "New Event “…”",
    /// rule 8: it says what the text was read as; text that reads as nothing gives none), last before the search row.
    pub reads: Option<Reads>,
    /// Go To's last row (rule 11), with the search field's key.
    pub search: Option<Option<String>>,
    /// Move to…: the first row before anything is typed, once it was used, is marked "Suggested".
    pub suggest: bool,
    pub learned: Rc<Learned>,
    pub act: Act,
}

/// The creation row a level offers (rule 9): what it makes, the names it must not match, and its note where Enter
/// would do nothing (an account the selection touches at its plan's limit).
pub struct Create {
    pub creates: Creates,
    pub names: Vec<String>,
    pub note: Option<Note>,
}

impl Create {
    pub fn new(creates: Creates, names: Vec<String>) -> Self {
        Create { creates, names, note: None }
    }
}

/// A row as shown: the row, the word at its end (its kind's, or "Suggested"), and for a message the search field
/// found, where it was found ("Found on this computer", `cera_core::searching::Origin`), in its tooltip and spoken
/// with it: no mark on the row, since a row's marks say what Enter does (rule 2).
#[derive(Clone)]
pub struct Shown {
    pub row: Row,
    pub kind: &'static str,
    pub found: Option<&'static str>,
}

impl Shown {
    pub fn of(row: Row) -> Self {
        Shown { kind: row.kind.word(), row, found: None }
    }
}

/// **The one list** every list on the engine is drawn with: Go To and the pickers in their dialog, the search field's
/// suggestions in a popover under the field (`search_field.rs`). Its rows are the core's ([`Row`]), drawn the same
/// everywhere (the title with its second line, then dimly the kind and the key, and "›" where Enter opens a list); the
/// focus stays in the field above it, the keys of rule 1 move the highlight ([`RowList::step`]), and a click is
/// Enter.
#[derive(Clone)]
pub struct RowList {
    store: gio::ListStore,
    selection: gtk::SingleSelection,
    view: gtk::ListView,
    scrolled: gtk::ScrolledWindow,
}

impl RowList {
    /// An empty list, named `label` for a screen reader.
    pub fn new(label: &str) -> Self {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::builder().model(&store).autoselect(true).build();
        let view = gtk::ListView::builder()
            .model(&selection)
            .factory(&factory())
            .single_click_activate(true)
            // The focus stays in the field; a click is Enter.
            .can_focus(false)
            .build();
        view.add_css_class("navigation-sidebar");
        view.update_property(&[gtk::accessible::Property::Label(label)]);
        let scrolled =
            gtk::ScrolledWindow::builder().child(&view).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        // A row takes the highlight from the pointer only once the pointer moves. A list that opens or fills under a
        // resting pointer (Go To from anywhere opens in the middle of the screen, often where the pointer is) would
        // otherwise highlight the row under it in place of the first (rule 7).
        view.set_can_target(false);
        let at = Rc::new(std::cell::Cell::new(None::<(f64, f64)>));
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion({
            let (view, at) = (view.downgrade(), at.clone());
            move |_, x, y| {
                match at.get() {
                    Some((from_x, from_y)) if (x - from_x).abs() + (y - from_y).abs() > 2.0 => {
                        if let Some(view) = view.upgrade() {
                            view.set_can_target(true);
                        }
                    }
                    Some(_) => return,
                    None => {}
                }
                at.set(Some((x, y)));
            }
        });
        motion.connect_leave(move |_| at.set(None));
        scrolled.add_controller(motion);
        RowList { store, selection, view, scrolled }
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.scrolled
    }

    /// Shows `rows` in place of what was shown, the first highlighted: what Enter does from the start (rule 7).
    pub fn set(&self, rows: Vec<Shown>) {
        let objects: Vec<glib::BoxedAnyObject> = rows.into_iter().map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, self.store.n_items(), &objects);
        // New rows under a resting pointer leave the first highlighted, until the pointer moves.
        self.view.set_can_target(false);
        if self.store.n_items() > 0 {
            self.selection.set_selected(0);
            if self.view.is_mapped() {
                self.view.scroll_to(0, gtk::ListScrollFlags::NONE, None);
            }
        }
    }

    /// Adds `rows` at the end, never between: the highlighted row stays where it is (rule 7).
    pub fn append(&self, rows: Vec<Shown>) {
        let objects: Vec<glib::BoxedAnyObject> = rows.into_iter().map(glib::BoxedAnyObject::new).collect();
        self.store.splice(self.store.n_items(), 0, &objects);
    }

    pub fn len(&self) -> u32 {
        self.store.n_items()
    }

    /// Says where row `at` was found, in place: the row stays where it is, and the highlight with it. The row is a new
    /// item, since the view keeps the widget of an item it already shows and would draw the old words.
    pub fn found_at(&self, at: u32, found: &'static str) {
        let Some(mut shown) = self.shown(at) else { return };
        shown.found = Some(found);
        let highlighted = self.selection.selected();
        self.store.splice(at, 1, &[glib::BoxedAnyObject::new(shown)]);
        if highlighted == at {
            self.selection.set_selected(at);
        }
    }

    /// The row highlighted: what Enter does.
    pub fn highlighted(&self) -> u32 {
        self.selection.selected()
    }

    /// The row at `at`, as shown.
    pub fn shown(&self, at: u32) -> Option<Shown> {
        self.store.item(at).and_downcast::<glib::BoxedAnyObject>().map(|item| item.borrow::<Shown>().clone())
    }

    /// `activated` is told the row clicked.
    pub fn connect_activate(&self, activated: impl Fn(u32) + 'static) {
        self.view.connect_activate(move |_, at| activated(at));
    }

    /// Whether `key` is one of rule 1's keys that move the highlight, with no modifier.
    pub fn is_step(key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        modifiers.is_empty()
            && matches!(
                key,
                gdk::Key::Down
                    | gdk::Key::KP_Down
                    | gdk::Key::Up
                    | gdk::Key::KP_Up
                    | gdk::Key::Page_Down
                    | gdk::Key::KP_Page_Down
                    | gdk::Key::Page_Up
                    | gdk::Key::KP_Page_Up
                    | gdk::Key::Home
                    | gdk::Key::KP_Home
                    | gdk::Key::End
                    | gdk::Key::KP_End
            )
    }

    /// Moves the highlight for one of rule 1's keys (↑, ↓, Page Up, Page Down, Home, End, with no modifier); false
    /// for any other key, which the field keeps.
    pub fn step(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        let count = self.selection.n_items();
        if count == 0 || !Self::is_step(key, modifiers) {
            return false;
        }
        let at = self.selection.selected().min(count - 1);
        let next = match key {
            gdk::Key::Down | gdk::Key::KP_Down => (at + 1).min(count - 1),
            gdk::Key::Up | gdk::Key::KP_Up => at.saturating_sub(1),
            gdk::Key::Page_Down | gdk::Key::KP_Page_Down => (at + 8).min(count - 1),
            gdk::Key::Page_Up | gdk::Key::KP_Page_Up => at.saturating_sub(8),
            gdk::Key::Home | gdk::Key::KP_Home => 0,
            gdk::Key::End | gdk::Key::KP_End => count - 1,
            _ => return false,
        };
        self.view.scroll_to(next, gtk::ListScrollFlags::SELECT, None);
        true
    }
}

/// A level opened, with what was typed in it when the next one opened over it.
struct Open {
    level: Level,
    candidates: Vec<Candidate>,
    index: HashMap<String, usize>,
    typed: String,
}

impl Open {
    fn new(level: Level) -> Self {
        let candidates = level.rows.iter().map(|row| Candidate::new(row.entry())).collect();
        let index = level.rows.iter().enumerate().map(|(at, row)| (row.id.clone(), at)).collect();
        Open { level, candidates, index, typed: String::new() }
    }

    /// The rows for `text`: before anything is typed what `before` says, else the ranked matches; then the creation
    /// row, then Go To's search row.
    fn rows(&self, text: &str) -> Vec<Shown> {
        let level = &self.level;
        let query = Query::parse(text);
        let in_view = |id: &str| self.index.get(id).is_some_and(|&at| level.rows[at].in_view);
        let hits: Vec<Hit> = level.learned.with(|store| {
            let ranker = Ranker::new(store, SystemTime::now());
            // The thing in view's few first, before anything is typed (`cera_core::one_list`); typed, its rows come
            // first within their match's tier.
            let first: Vec<Hit> = if query.is_empty() {
                let near: Vec<Candidate> = self.candidates.iter().filter(|candidate| in_view(candidate.id())).cloned().collect();
                ranker.initial(&near, cera_core::one_list::IN_VIEW_FIRST)
            } else {
                Vec::new()
            };
            let rest = match (query.is_empty(), level.before) {
                (false, _) => cera_core::one_list::context_first(ranker.rank(&query, &self.candidates), in_view),
                (true, Before::All) => ranker.initial(&self.candidates, usize::MAX),
                (true, Before::With(prefixes, limit)) => {
                    let shown: Vec<Candidate> = self
                        .candidates
                        .iter()
                        .filter(|candidate| prefixes.iter().any(|prefix| candidate.id().starts_with(prefix)))
                        .cloned()
                        .collect();
                    ranker.initial(&shown, limit)
                }
            };
            let shown: Vec<String> = first.iter().map(|hit| hit.id().to_owned()).collect();
            first.into_iter().chain(rest.into_iter().filter(|hit| !shown.iter().any(|id| id == hit.id()))).collect()
        });
        let mut shown: Vec<Shown> = hits
            .iter()
            .filter_map(|hit| self.index.get(hit.id()))
            .map(|&at| Shown::of(level.rows[at].clone()))
            .collect();
        if level.suggest
            && text.trim().is_empty()
            && let Some(first) = shown.first_mut()
            && level.learned.used(&first.row.id)
        {
            first.kind = "Suggested";
        }
        if let Some(create) = &level.create
            && let Some(row) = creation(text, create.names.iter().map(String::as_str), create.creates)
        {
            shown.push(Shown::of(row.note(create.note.clone())));
        }
        if let Some(reads) = &level.reads
            && !query.commands_only
            && let Some(row) = reads(text)
        {
            shown.push(Shown::of(row));
        }
        if let Some(key) = &level.search
            && !query.commands_only
            && let Some(row) = search_row(text, key.clone())
        {
            shown.push(Shown::of(row));
        }
        shown
    }
}

/// What Go To shows in: a dialog over a window, or a window of its own (Go To from anywhere, `crate::go_to_window`).
#[derive(Clone, PartialEq)]
enum Shell {
    Dialog(adw::Dialog),
    Window(adw::Window),
}

impl Shell {
    fn close(&self) {
        match self {
            Shell::Dialog(dialog) => {
                dialog.close();
            }
            Shell::Window(window) => window.close(),
        }
    }

    fn set_title(&self, title: &str) {
        match self {
            Shell::Dialog(dialog) => dialog.set_title(title),
            Shell::Window(window) => window.set_title(Some(title)),
        }
    }
}

/// Where Go To opens.
pub enum Over<'a> {
    /// Over this window's widget, as a dialog.
    Widget(&'a gtk::Widget),
    /// In a window of its own, shown with the desktop's activation token where one came; its search key hands the
    /// text typed to `search`.
    Alone { token: Option<String>, search: Rc<dyn Fn(String)> },
}

thread_local! {
    /// Go To from anywhere is acting on a row now: what needs to know shows its message in a viewer of its own.
    static ACTING_ALONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the row acted on now was picked in Go To from anywhere (`Here::Outside`).
pub fn acting_alone() -> bool {
    ACTING_ALONE.with(std::cell::Cell::get)
}

/// How long Go To's own window waits, unseen, for the window a row opened to take the focus before it closes.
const ALONE_LINGERS: std::time::Duration = std::time::Duration::from_millis(1500);

/// The dialog shown, while one is.
struct Showing {
    shell: Shell,
    entry: gtk::SearchEntry,
}

/// Go To and the pickers, kept for the window's life.
pub struct GoTo {
    showing: RefCell<Option<Showing>>,
}

impl GoTo {
    pub fn new() -> Rc<Self> {
        Rc::new(Self { showing: RefCell::default() })
    }

    pub fn is_open(&self) -> bool {
        self.showing.borrow().is_some()
    }

    /// Closes what is shown, if anything.
    pub fn close(&self) {
        let shell = self.showing.borrow().as_ref().map(|showing| showing.shell.clone());
        if let Some(shell) = shell {
            shell.close();
        }
    }

    /// Closes what is shown and gives what was typed in it: Ctrl+Shift+K hands it to the search field.
    pub fn hand_off(&self) -> Option<String> {
        let text = self.showing.borrow().as_ref().map(|showing| showing.entry.text().to_string());
        self.close();
        text
    }

    /// Adds `text` to the field of what is shown: letters typed quickly in the list before the field has the focus.
    pub fn type_in(&self, text: &str) -> bool {
        let Some(entry) = self.showing.borrow().as_ref().map(|showing| showing.entry.clone()) else { return false };
        let mut at = entry.text().chars().count() as i32;
        entry.insert_text(text, &mut at);
        entry.set_position(-1);
        true
    }

    /// Opens `level` over `parent` with `text` typed; what was shown before closes.
    pub fn open(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>, level: Level, text: &str) {
        self.open_levels(parent, vec![level], text);
    }

    /// Opens `levels` over `parent`, the last shown and Escape going back through the others, with `text` typed: a
    /// popover's row that opens a list (a person's Events) opens Go To at that list, the person's actions behind it.
    pub fn open_levels(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>, levels: Vec<Level>, text: &str) {
        self.show(Over::Widget(parent.upcast_ref()), levels, text);
    }

    /// Opens `level` in a window of its own (Go To from anywhere): Escape, the key again or the window losing the
    /// focus closes it.
    pub fn open_alone(self: &Rc<Self>, level: Level, token: Option<String>, search: Rc<dyn Fn(String)>) {
        self.show(Over::Alone { token, search }, vec![level], "");
    }

    fn show(self: &Rc<Self>, over: Over<'_>, levels: Vec<Level>, text: &str) {
        if levels.is_empty() {
            return;
        }
        self.close();
        let list = RowList::new("Results");
        let entry = gtk::SearchEntry::builder().hexpand(true).build();
        let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Back (Escape)").visible(false).build();
        back.add_css_class("flat");
        back.update_property(&[gtk::accessible::Property::Label("Back")]);
        let bar = gtk::Box::builder().spacing(6).margin_start(12).margin_end(12).margin_top(12).margin_bottom(6).build();
        bar.append(&back);
        bar.append(&entry);
        // Which one a list is about: a person's name and address (rule 3).
        let name = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        name.add_css_class("heading");
        let address = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        address.add_css_class("dimmed");
        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_start(18)
            .margin_end(18)
            .margin_top(6)
            .margin_bottom(6)
            .visible(false)
            .build();
        header.append(&name);
        header.append(&address);
        // A person's card, where the level has one, in place of the two lines.
        let slot = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
        header.append(&slot);
        let top = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        top.append(&bar);
        top.append(&header);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&top);
        toolbar.set_content(Some(list.widget()));
        let (shell, search_key) = match &over {
            Over::Widget(_) => (Shell::Dialog(adw::Dialog::builder().content_width(560).content_height(440).child(&toolbar).build()), None),
            Over::Alone { search, .. } => {
                let window = adw::Window::builder().title("Go To").default_width(560).default_height(440).resizable(false).content(&toolbar).build();
                window.add_css_class("cera-go-to-alone");
                if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
                    window.set_application(Some(&app));
                }
                (Shell::Window(window), Some(Rc::clone(search)))
            }
        };

        // Go To's own window once it is closing: GTK must not be asked to close it again. A second close of a window
        // GTK is destroying, or has destroyed, takes another window off GTK's list of windows (seen on GNOME 50: the
        // window losing the focus as it closed, and the wait below, each closed it again, and Preferences went).
        let closed = Rc::new(std::cell::Cell::new(false));
        let levels: Rc<RefCell<Vec<Open>>> = Rc::new(RefCell::new(levels.into_iter().map(Open::new).collect()));
        // The text the rows were filled for. GTK says the field changed (`search-changed`) only once typing has rested
        // 150 ms, while Return acts at once: a Return in between would act on the rows of what was typed before (at
        // first the empty field's top row). So every key that acts on the highlight first brings the rows up to the
        // field's text ([`catch_up`]), and the late `search-changed` for text already shown leaves the rows, and the
        // highlight, where they are (rule 7).
        let filled_for: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let fill = {
            let (levels, list, filled_for) = (Rc::clone(&levels), list.clone(), Rc::clone(&filled_for));
            move |text: &str| {
                filled_for.replace(text.to_owned());
                list.set(levels.borrow().last().map(|open| open.rows(text)).unwrap_or_default())
            }
        };
        let fill: Rc<dyn Fn(&str)> = Rc::new(fill);
        // The rows brought up to the field's text where they are behind it: what the screen shows the next key acting on.
        let catch_up = {
            let (entry, filled_for, fill) = (entry.clone(), Rc::clone(&filled_for), Rc::clone(&fill));
            move || {
                let text = entry.text();
                if *filled_for.borrow() != text.as_str() {
                    fill(&text);
                }
            }
        };
        let catch_up: Rc<dyn Fn()> = Rc::new(catch_up);
        // Shows the top level: its words, its header, and the back button below the first.
        let dress = {
            let (levels, entry, shell, back, header, name, address, slot, scrolled) = (
                Rc::clone(&levels),
                entry.clone(),
                shell.clone(),
                back.clone(),
                header.clone(),
                name.clone(),
                address.clone(),
                slot.clone(),
                list.widget().clone(),
            );
            move || {
                let levels = levels.borrow();
                let Some(open) = levels.last() else { return };
                shell.set_title(&open.level.title);
                entry.set_placeholder_text(Some(&open.level.placeholder));
                entry.update_property(&[gtk::accessible::Property::Label(&open.level.title)]);
                back.set_visible(levels.len() > 1);
                while let Some(child) = slot.first_child() {
                    slot.remove(&child);
                }
                let card = open.level.person_card.as_ref().map(|make| make());
                slot.set_visible(card.is_some());
                name.set_visible(card.is_none());
                if let Some(card) = &card {
                    slot.append(card);
                }
                // A level with a person's card shows the card and every one of its rows: the dialog grows to hold
                // them (its 440 is the least it takes), so no action hides below the fold. Kept while typing filters
                // the rows, so the dialog holds still.
                scrolled.set_min_content_height(-1);
                if card.is_some() {
                    scrolled.set_min_content_height(list_height(&open.rows("")));
                }
                match &open.level.header {
                    Some((who, what)) => {
                        name.set_label(who);
                        address.set_label(what);
                        address.set_visible(card.is_none() && !what.is_empty() && what != who);
                        header.set_visible(true);
                    }
                    None => header.set_visible(card.is_some()),
                }
            }
        };
        let dress: Rc<dyn Fn()> = Rc::new(dress);
        // Back a level, with what was typed there; at the top, closes.
        let go_back = {
            let (levels, entry, shell, fill, dress) = (Rc::clone(&levels), entry.clone(), shell.clone(), Rc::clone(&fill), Rc::clone(&dress));
            move || {
                let typed = {
                    let mut levels = levels.borrow_mut();
                    if levels.len() < 2 {
                        None
                    } else {
                        levels.pop();
                        levels.last().map(|open| open.typed.clone())
                    }
                };
                match typed {
                    Some(typed) => {
                        dress();
                        entry.set_text(&typed);
                        entry.set_position(-1);
                        fill(&typed);
                    }
                    None => shell.close(),
                }
            }
        };
        let go_back: Rc<dyn Fn()> = Rc::new(go_back);
        let choose = {
            let (levels, list, entry, shell, fill, dress, closed) =
                (Rc::clone(&levels), list.clone(), entry.clone(), shell.clone(), Rc::clone(&fill), Rc::clone(&dress), Rc::clone(&closed));
            move |at: u32| {
                let Some(shown) = list.shown(at) else { return };
                // A held row does nothing, never half (its note says why: an account at its plan's limit).
                if shown.row.is_held() {
                    entry.error_bell();
                    return;
                }
                let typed = entry.text().to_string();
                let (learned, act) = {
                    let levels = levels.borrow();
                    let Some(open) = levels.last() else { return };
                    (Rc::clone(&open.level.learned), Rc::clone(&open.level.act))
                };
                if !shown.row.id.starts_with("new:") && !shown.row.id.starts_with("search:") {
                    learned.learn(&shown.row.id, &typed);
                }
                if shown.row.opens {
                    let Some(next) = act(&shown.row, &typed) else { return };
                    {
                        let mut levels = levels.borrow_mut();
                        if let Some(open) = levels.last_mut() {
                            open.typed = typed;
                        }
                        levels.push(Open::new(next));
                    }
                    dress();
                    entry.set_text("");
                    fill("");
                } else {
                    match &shell {
                        Shell::Dialog(dialog) => {
                            dialog.close();
                            act(&shown.row, &typed);
                        }
                        // Go To's own window acts while it still has the focus, so the window the row opens may take
                        // it (Wayland gives the focus only from a window that has it); it goes unseen at once and
                        // closes as that window takes the focus, or a moment later.
                        Shell::Window(window) => {
                            ACTING_ALONE.with(|alone| alone.set(true));
                            act(&shown.row, &typed);
                            ACTING_ALONE.with(|alone| alone.set(false));
                            window.set_opacity(0.0);
                            window.set_sensitive(false);
                            let window = window.downgrade();
                            let closed = Rc::clone(&closed);
                            glib::timeout_add_local_once(ALONE_LINGERS, move || {
                                if let Some(window) = window.upgrade()
                                    && !closed.get()
                                {
                                    window.close();
                                }
                            });
                        }
                    }
                }
            }
        };
        {
            let catch_up = Rc::clone(&catch_up);
            entry.connect_search_changed(move |_| catch_up());
        }
        {
            let (choose, list, catch_up) = (choose.clone(), list.clone(), Rc::clone(&catch_up));
            entry.connect_activate(move |_| {
                catch_up();
                choose(list.highlighted());
            });
        }
        {
            list.connect_activate(choose.clone());
        }
        {
            let go_back = Rc::clone(&go_back);
            back.connect_clicked(move |_| go_back());
        }
        // Escape is the field's own (stop-search): back a level, or closed at the top.
        {
            let go_back = Rc::clone(&go_back);
            entry.connect_stop_search(move |_| go_back());
        }
        // The keys that move the highlight while the focus stays in the field, and Backspace in the empty field.
        let keys = gtk::EventControllerKey::new();
        {
            let (list, levels, entry, go_back, shell, catch_up) =
                (list.clone(), Rc::clone(&levels), entry.clone(), Rc::clone(&go_back), shell.clone(), Rc::clone(&catch_up));
            keys.connect_key_pressed(move |_, key, _, modifiers| {
                // The keys that open, switch or close the list do not act on a row and stay (rule 1): Ctrl+K closes,
                // Ctrl+Shift+K hands the text to the window's search field. The window's own shortcuts do not reach
                // a dialog's field, so they are heard here.
                let control = modifiers & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::ALT_MASK);
                if matches!(key.to_lower(), gdk::Key::k) && control.contains(gdk::ModifierType::CONTROL_MASK) && !control.contains(gdk::ModifierType::ALT_MASK) {
                    if !control.contains(gdk::ModifierType::SHIFT_MASK) {
                        shell.close();
                    } else if let Some(search) = &search_key {
                        // From Go To's own window, the Mail window's search field takes the text typed.
                        let typed = entry.text().to_string();
                        shell.close();
                        search(typed);
                    } else {
                        let _ = entry.activate_action("win.search", None);
                    }
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::BackSpace
                    && entry.text().is_empty()
                    && levels.borrow().len() > 1
                    && !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK)
                {
                    go_back();
                    return glib::Propagation::Stop;
                }
                // The highlight moves in the rows of what the field shows, never in those of the text before.
                if RowList::is_step(key, modifiers) {
                    catch_up();
                }
                if list.step(key, modifiers) { glib::Propagation::Stop } else { glib::Propagation::Proceed }
            });
        }
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        entry.add_controller(keys);
        dress();
        fill("");
        self.showing.replace(Some(Showing { shell: shell.clone(), entry: entry.clone() }));
        let forget = {
            let (this, shown) = (Rc::downgrade(self), shell.clone());
            move || {
                let Some(this) = this.upgrade() else { return };
                let mine = this.showing.borrow().as_ref().is_some_and(|showing| showing.shell == shown);
                if mine {
                    this.showing.replace(None);
                }
            }
        };
        match (&shell, over) {
            (Shell::Dialog(dialog), Over::Widget(parent)) => {
                dialog.connect_closed(move |_| forget());
                dialog.present(Some(parent));
            }
            (Shell::Window(window), Over::Alone { token, .. }) => {
                {
                    let closed = Rc::clone(&closed);
                    window.connect_close_request(move |_| {
                        closed.set(true);
                        forget();
                        glib::Propagation::Proceed
                    });
                }
                // Losing the focus closes it, once it has had it: Go To is for the moment it was asked for.
                let had = std::cell::Cell::new(false);
                window.connect_is_active_notify(move |window| {
                    if window.is_active() {
                        had.set(true);
                    } else if had.get() && !closed.get() {
                        window.close();
                    }
                });
                gtk::prelude::GtkWindowExt::set_focus(window, Some(&entry));
                if let Some(token) = token {
                    window.set_startup_id(&token);
                }
                window.present();
            }
            _ => {}
        }
        // The dialog focuses its field once it has opened, which selects the field's text: a letter typed in the list
        // goes in after that, the caret after it, so the next letter adds to it. Should the dialog not focus the
        // field, it is focused here a moment later.
        let done = Rc::new(std::cell::Cell::new(text.is_empty()));
        let put = {
            let (done, field, typed) = (Rc::clone(&done), entry.downgrade(), text.to_owned());
            move || {
                if done.replace(true) {
                    return;
                }
                if let Some(entry) = field.upgrade() {
                    let mut at = 0;
                    entry.insert_text(&typed, &mut at);
                    entry.set_position(-1);
                }
            }
        };
        if let Some(inner) = entry.delegate() {
            let put = put.clone();
            inner.connect_has_focus_notify(move |inner| {
                if inner.has_focus() {
                    let put = put.clone();
                    glib::idle_add_local_once(put);
                }
            });
        }
        let field = entry.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            if let Some(entry) = field.upgrade()
                && !entry.has_focus()
                && entry.delegate().is_none_or(|inner| !inner.has_focus())
            {
                entry.grab_focus();
            }
            if !done.get() {
                put();
            }
        });
    }
}

/// A row's note at its end, in the dim text (an account's tint never colours text); hidden when the row has none.
fn show_note(label: &gtk::Label, note: Option<&Note>) {
    let Some(note) = note else {
        label.set_visible(false);
        return;
    };
    label.set_label(&note.words);
    label.set_tooltip_text(Some(&note.words));
    label.set_visible(true);
}

/// A row's widgets, as [`factory`] binds them: a person's picture, the title over its second line (a person's work, then
/// the detail), the note, the kind, the key and the go-next arrow.
fn row_box() -> gtk::Box {
    // A person's picture: their card's photo, else their initials (`crate::one_list::row_facts`).
    let picture = crate::pictures::avatar(ROW_PICTURE, crate::pictures::Ground::List);
    picture.set_visible(false);
    let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    // A person's work, before the address, given up first where the line is short.
    let work = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(28).visible(false).build();
    work.add_css_class("dimmed");
    work.add_css_class("caption");
    let detail = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    detail.add_css_class("dimmed");
    detail.add_css_class("caption");
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    line.append(&work);
    line.append(&detail);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    texts.append(&title);
    texts.append(&line);
    // What else Enter does ("new in Work"), or why it does nothing, the accounts named in the words; cut in
    // the middle, since a long address would otherwise hide the words that matter at its end ("folder limit").
    let note = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(36).build();
    note.add_css_class("dimmed");
    note.add_css_class("caption");
    let kind = gtk::Label::new(None);
    kind.add_css_class("dimmed");
    kind.add_css_class("caption");
    let key = gtk::Label::new(None);
    key.add_css_class("dimmed");
    key.add_css_class("caption");
    // GNOME's own mark for a page pushed in place (rule 2, as GNOME reads it).
    let opens = gtk::Image::from_icon_name("go-next-symbolic");
    opens.add_css_class("dimmed");
    let row = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    row.append(&picture);
    row.append(&texts);
    row.append(&note);
    row.append(&kind);
    row.append(&key);
    row.append(&opens);
    row
}

/// How tall the list must be to show `rows` whole, without scrolling: each row as [`row_box`] draws it, on Adwaita's
/// `.navigation-sidebar` rows (at least 36 high, 2 apart) and the list's own padding (6 above, 4 below).
fn list_height(rows: &[Shown]) -> i32 {
    let probe = row_box();
    let title = probe.first_child().and_then(|picture| picture.next_sibling()).and_then(|texts| texts.first_child()).and_downcast::<gtk::Label>();
    let line = title.as_ref().and_then(|title| title.next_sibling());
    let detail = line.as_ref().and_then(gtk::Widget::last_child).and_downcast::<gtk::Label>();
    let (Some(title), Some(line), Some(detail)) = (title, line, detail) else { return -1 };
    title.set_label("Ag");
    detail.set_label("Ag");
    let mut height = 6 + 4;
    for shown in rows {
        let two_lines = shown.row.detail.is_some() || shown.row.kind == RowKind::Person;
        line.set_visible(two_lines);
        probe.first_child().inspect(|picture| picture.set_visible(shown.row.kind == RowKind::Person));
        height += probe.measure(gtk::Orientation::Vertical, -1).1.max(36) + 2;
    }
    height
}

/// The size of a person row's picture.
const ROW_PICTURE: i32 = 32;

/// A row: a person's picture, the title (with its second line under it: for a person their work, then the address),
/// then dimly its kind and its key, and GNOME's go-next arrow where Enter opens a list in the same place (rule 2's "›",
/// as GNOME reads it).
fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let row = row_box();
        item.set_child(Some(&row));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(object), Some(child)) = (item.item().and_downcast::<glib::BoxedAnyObject>(), item.child()) else { return };
        let shown = object.borrow::<Shown>().clone();
        let picture = child.first_child().and_downcast::<gtk::Overlay>();
        let texts = picture.as_ref().and_then(|picture| picture.next_sibling());
        let title = texts.as_ref().and_then(gtk::Widget::first_child).and_downcast::<gtk::Label>();
        let line = title.as_ref().and_then(|title| title.next_sibling()).and_downcast::<gtk::Box>();
        let work = line.as_ref().and_then(|line| line.first_child()).and_downcast::<gtk::Label>();
        let detail = work.as_ref().and_then(|work| work.next_sibling()).and_downcast::<gtk::Label>();
        let note = texts.as_ref().and_then(gtk::Widget::next_sibling).and_downcast::<gtk::Label>();
        let kind = note.as_ref().and_then(|note| note.next_sibling()).and_downcast::<gtk::Label>();
        let key = kind.as_ref().and_then(|kind| kind.next_sibling()).and_downcast::<gtk::Label>();
        let opens = key.as_ref().and_then(|key| key.next_sibling()).and_downcast::<gtk::Image>();
        let (Some(picture), Some(title), Some(line), Some(work), Some(detail), Some(note), Some(kind), Some(key), Some(opens)) =
            (picture, title, line, work, detail, note, kind, key, opens)
        else {
            return;
        };
        let row = &shown.row;
        let person = row.kind == RowKind::Person;
        show_note(&note, row.note.as_ref());
        // A held row is drawn dimmed: Enter does nothing there (rule 10's dimmed row, saying why).
        if let Some(texts) = &texts {
            texts.set_opacity(if row.is_held() { 0.55 } else { 1.0 });
        }
        title.set_label(&row.title);
        detail.set_label(row.detail.as_deref().unwrap_or_default());
        detail.set_visible(row.detail.is_some());
        // A person's row keeps its second line, so their work coming in never changes its height (rule 7).
        line.set_visible(row.detail.is_some() || person);
        work.set_visible(false);
        picture.set_visible(person);
        kind.set_label(shown.kind);
        let shortcut = row.key.as_deref().and_then(gtk::accelerator_parse).map(|(key, mods)| gtk::accelerator_get_label(key, mods));
        key.set_label(shortcut.as_deref().unwrap_or_default());
        key.set_visible(shortcut.is_some());
        // Kept in place when hidden, so the kinds and keys line up whether or not a row opens a list.
        opens.set_opacity(if row.opens { 1.0 } else { 0.0 });
        let mut spoken = row.spoken(shortcut.as_deref());
        if shown.kind != row.kind.word() {
            spoken = spoken.replacen(row.kind.word(), shown.kind, 1);
        }
        child.set_tooltip_text(shown.found);
        if let Some(found) = shown.found {
            spoken = format!("{spoken}, {found}");
        }
        child.update_property(&[gtk::accessible::Property::Label(&spoken)]);
        // A person's picture and work, from the store as the row shows: the initials at once, the photo and the work
        // put in while the row still shows this person (rows are reused as the list scrolls).
        child.set_widget_name(&row.id);
        if person {
            crate::pictures::initials(&picture, &row.title);
            // A sender's logo or picture the lists kept, asked of no one; a contact's photo replaces it below.
            if let Some(address) = crate::one_list::address_of(row) {
                crate::pictures::show_held(&picture, &address);
            }
            let (child, id) = (child.downgrade(), row.id.clone());
            crate::one_list::row_facts(row, move |facts| {
                let Some(child) = child.upgrade().filter(|child| child.widget_name() == id) else { return };
                if let Some(photo) = &facts.photo
                    && let Some(avatar) = picture.child().and_downcast::<adw::Avatar>()
                {
                    avatar.set_custom_image(Some(photo));
                }
                if let Some(said) = &facts.work {
                    work.set_label(&format!("{said} · "));
                    work.set_visible(true);
                    child.update_property(&[gtk::accessible::Property::Label(&format!("{spoken}, {said}"))]);
                }
            });
        }
    });
    factory
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::goto::RowKind;

    fn level(rows: Vec<Row>, before: Before) -> Level {
        Level {
            title: "Go To".to_owned(),
            placeholder: String::new(),
            header: None,
            person_card: None,
            rows,
            before,
            create: None,
            reads: None,
            search: None,
            suggest: false,
            learned: Learned::none(),
            act: Rc::new(|_, _| None),
        }
    }

    fn ids(shown: &[Shown]) -> Vec<&str> {
        shown.iter().map(|shown| shown.row.id.as_str()).collect()
    }

    /// Every window opens the same learning: Forget What Go To Has Learned, done once, is done in Mail, Calendar and
    /// Contacts, and Move to… keeps its own file.
    #[test]
    fn one_copy_of_what_go_to_learned_serves_every_window() {
        let (mail, calendar) = (Learned::open("goto.json"), Learned::open("goto.json"));
        assert!(Rc::ptr_eq(&mail, &calendar), "the windows hold one copy");
        assert!(!Rc::ptr_eq(&mail, &Learned::open("pickers.json")), "the pickers' learning is its own file");
    }

    /// The thing in view's few show first before anything is typed, then what shows there otherwise; typed, they come
    /// first within their match's tier, never above a better match (`cera_core::one_list`).
    #[test]
    fn the_thing_in_view_comes_first() {
        let rows = vec![
            Row::new("place:inbox", RowKind::Mailbox, "Go to Inbox"),
            Row::new("place:archive", RowKind::Mailbox, "Go to Archive"),
            Row::new("cmd:reply", RowKind::Command, "Reply").in_view(),
            Row::new("cmd:archive", RowKind::Command, "Archive").in_view(),
            Row::new("person:arch@example.org", RowKind::Person, "Archie").opens(),
        ];
        let open = Open::new(level(rows, crate::one_list::BEFORE));
        assert_eq!(ids(&open.rows("")), ["cmd:reply", "cmd:archive", "place:inbox", "place:archive", "person:arch@example.org"]);
        assert_eq!(ids(&open.rows("arch"))[0], "cmd:archive", "the message's Archive before the person and the place");
        assert_eq!(ids(&open.rows("go to arch"))[0], "place:archive", "a better match stays above");
        // Without anything in view, the list is as it always was.
        let plain = Open::new(level(vec![Row::new("place:inbox", RowKind::Mailbox, "Go to Inbox"), Row::new("cmd:reply", RowKind::Command, "Reply")], crate::one_list::BEFORE));
        assert_eq!(ids(&plain.rows("")), ["place:inbox", "cmd:reply"]);
    }

    fn spin(for_ms: u64) {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(for_ms);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Return pressed at once after typing acts on the typed text's top row, never on the rows of the text before
    /// (the field says it changed only once typing rests): on the VM "next message" and a quick Return moved the open
    /// conversation to Trash, the empty field's top row. Waited for, the late word of the change moves nothing.
    #[test]
    fn return_at_once_acts_on_what_was_typed() {
        crate::gtk_test::run("return_at_once_acts_on_what_was_typed", || {
            let window = gtk::Window::new();
            window.present();
            let acted: Rc<RefCell<Vec<String>>> = Rc::default();
            let level = || {
                let acted = Rc::clone(&acted);
                let mut level = level(
                    vec![
                        Row::new("cmd:trash", RowKind::Command, "Move to Trash").in_view(),
                        Row::new("cmd:next", RowKind::Command, "Next Message"),
                        Row::new("place:inbox", RowKind::Mailbox, "Go to Inbox"),
                    ],
                    crate::one_list::BEFORE,
                );
                level.act = Rc::new(move |row, _| {
                    acted.borrow_mut().push(row.id.clone());
                    None
                });
                level
            };
            let goto = GoTo::new();
            let entry = || goto.showing.borrow().as_ref().map(|showing| showing.entry.clone()).expect("Go To shows");

            goto.open(&window, level(), "");
            spin(50);
            entry().set_text("next message");
            entry().emit_by_name::<()>("activate", &[]);
            spin(300);
            assert_eq!(*acted.borrow(), ["cmd:next"], "the typed text's top row, not the empty field's");

            // Typed and left to rest, the rows are the text's already, and Return does the same.
            goto.open(&window, level(), "");
            spin(50);
            entry().set_text("inbox");
            spin(300);
            entry().emit_by_name::<()>("activate", &[]);
            spin(100);
            assert_eq!(acted.borrow().last().map(String::as_str), Some("place:inbox"));
            window.destroy();
        });
    }

    /// A level with a person's card asks for room for all its rows: each at least Adwaita's 36 high and 2 apart, a
    /// person's row (its picture and its second line) no shorter than a command's.
    #[test]
    fn a_card_level_makes_room_for_every_row() {
        crate::gtk_test::run("a_card_level_makes_room_for_every_row", || {
            let shown = |rows: Vec<Row>| rows.into_iter().map(Shown::of).collect::<Vec<_>>();
            let actions = shown(cera_core::one_list::person_actions(cera_core::one_list::PersonFacts { has_address: true, in_contacts: true, events: 2 }));
            assert_eq!(actions.len(), 7);
            assert_eq!(list_height(&[]), 10, "the list's own padding");
            let seven = list_height(&actions);
            assert!(seven >= 10 + 7 * 38, "{seven}");
            assert!(seven < list_height(&shown(vec![Row::new("x", RowKind::Command, "X"); 8])), "one more row, more room");
            let command = list_height(&shown(vec![Row::new("cmd:x", RowKind::Command, "X")]));
            let person = list_height(&shown(vec![cera_core::one_list::person_row("Anna Berg", Some("anna@example.org"), None, None)]));
            assert!(person >= command && person >= 10 + 32 + 12 + 2, "{person} against {command}");
        });
    }
}
