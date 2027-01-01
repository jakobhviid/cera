//! The Mail window's sidebar (DESIGN.md, "The sidebar"): the system places merged across accounts, each opening to
//! one row per account when there are two or more, then a section per account with its folders (nested) and labels,
//! each with its unread count. A `GtkListView` over a tree, styled as GNOME's navigation sidebars; shown again from
//! the core's places whenever they change, each row an object of its own that changes in place (a count, a name), so
//! the rows keep their hover, focus, scroll, what was open and what was selected (DESIGN.md, "The sidebar").

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::commands::Platform;
use cera_core::drag::{DraggedPlace, Modifier, Position};
use cera_core::favorites::Favorites;
use cera_core::places::{Kind, Place, Places, merged, palette};
use gtk::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};

/// Where in the sidebar a row is: among the places and the accounts' sections, or in Favorites (DESIGN.md, "The
/// sidebar", "Favorites").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Places,
    /// The Favorites heading: always drawn, since it is where a place is dragged to pin it.
    FavoritesHeading,
    /// A Favorite's row: the row of the place it stands for, shown again at the top.
    Favorite,
}

/// What a selected row lists: one place in each of one or more accounts, merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    /// The row's key, by which it is found again after the sidebar is built anew. A Favorite's row gives its place's,
    /// so that everything that knows the place (its list, its shape, a drop on it) knows the Favorite.
    pub key: String,
    /// The place's name, for the list's title.
    pub title: String,
    /// Whose it is, under the title: "All Accounts" when merged, the account's label for one account's place when
    /// several are open.
    pub subtitle: Option<String>,
    /// Each account's place: the account's place in the accounts given to [`Sidebar::show`], and the place's ID.
    pub places: Vec<(usize, u64)>,
    /// The place's rows name who the mail went to, not who sent it (Sent, Drafts, Scheduled; DESIGN.md, "The list").
    pub recipients: bool,
    /// What the place is (Spam, Trash, a folder), for what triage offers there.
    pub kind: Option<Kind>,
    /// The unread count the row shows (a section's heading: its folders' together).
    pub unread: u64,
    /// A folder's or label's colour (`#rrggbb`), for the menu's Colour.
    pub colour: Option<String>,
    /// What the menu's Colour offers: always a folder's and a label's, saying what a choice does where the colour is
    /// not shown ([`ColourOffer`]).
    pub colour_offer: ColourOffer,
    /// The row is in Favorites, or is their heading.
    pub part: Part,
    /// The place's key as every window names it (`cera_core::favorites`), what Favorites keep: none for a heading.
    pub pin: Option<String>,
}

pub use cera_core::place_menus::ColourOffer;

impl Selected {
    /// The place as a search scope names it (`cera_core::finding::scope_name`): "Inbox", or "Receipts · Work".
    pub fn scope_name(&self) -> String {
        cera_core::finding::scope_name(&self.title, self.subtitle.as_deref())
    }
}

impl Selected {
    /// The account whose section heading this is; none for a place.
    pub fn heading(&self) -> Option<usize> {
        self.key.strip_prefix("account/").and_then(|account| account.parse().ok())
    }
}

/// What a sidebar menu asks of the window, for the row it was opened on (DESIGN.md, "The sidebar", "Context menus").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceAction {
    MarkAllRead,
    NewFolder,
    NewLabel,
    NewSubfolder,
    Rename,
    /// Move to Folder…: puts a folder inside another, or at the top (`places::parent_choices`).
    MoveFolder,
    /// One of Proton's colours (`places::palette`), as `#RRGGBB`.
    Colour(String),
    Delete,
    /// Empty Spam… or Empty Trash…, by the row's kind.
    Empty,
    /// Add to Favourites, Remove from Favourites, and a Favorite's Move Up and Move Down: local, asking Proton nothing.
    Favorite,
    Unfavorite,
    MoveUp,
    MoveDown,
}

/// What the window does with a menu's choice.
type OnMenu = Rc<dyn Fn(PlaceAction, Selected)>;

/// What the window does with a drag over a row and a drop on it (`crate::drag`): what the drop would do, in words, and
/// the action (none when refused); and the drop itself, at the row's widget and the pointer there.
pub struct Drops {
    pub over: OnOver,
    pub dropped: OnDropped,
}

/// A drag over a row: what its drop would do, in words, and the action, none when refused.
pub type OnOver = Box<dyn Fn(&Selected, Position, Modifier) -> (String, gtk::gdk::DragAction)>;

/// A drop on a row, at the row's widget and the pointer there: whether it was taken.
pub type OnDropped = Box<dyn Fn(&Selected, Position, Modifier, &gtk::Widget, (f64, f64)) -> bool>;

/// A row's mark before its name.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Mark {
    Icon(&'static str),
    /// A folder's icon, in the colour Proton's folder colour settings give it (`#rrggbb`), if any.
    Folder(Option<String>),
    /// A dot in a label's colour (`#rrggbb`).
    Dot(String),
    /// No mark: an account's section heading is text alone (DESIGN.md, "The sidebar").
    None,
}

/// One row of the tree.
#[derive(Clone, Debug)]
pub struct Entry {
    key: String,
    /// The row's name: the place's, or the account's under a merged place and on a section's heading.
    name: String,
    /// What the list is titled when the row is selected.
    title: String,
    subtitle: Option<String>,
    mark: Mark,
    /// The unread count shown; for a heading, its folders' together, shown while the section is closed.
    count: u64,
    /// What it lists when selected; none for a heading.
    places: Vec<(usize, u64)>,
    /// Its rows name recipients ([`Selected::recipients`]).
    recipients: bool,
    /// What the place is; none for a heading.
    kind: Option<Kind>,
    /// A folder's or label's colour.
    colour: Option<String>,
    /// What its Colour offers ([`Selected::colour_offer`]).
    colour_offer: ColourOffer,
    children: Vec<Entry>,
    /// Open when first shown.
    open_at_first: bool,
    /// An account's problem, on its heading: what is wrong with it (offline, Proton asking to wait), in words.
    problem: Option<String>,
    /// Where it is: among the places, or in Favorites.
    part: Part,
    /// The place's key as every window names it (`cera_core::favorites`); none for a heading or where the accounts are
    /// not known.
    pin: Option<String>,
    /// What the row says when hovered: the Favorites heading's hint while none is pinned.
    tip: Option<String>,
    /// A Favorite's key (`<Control>1`), shown in its tooltip as GTK labels it.
    accel: Option<String>,
    /// The key of the row a Favorite stands for, which is what it selects ([`Selected::key`]).
    selects: Option<String>,
}

/// A row's entry as an object of its own, which changes in place and says so with `changed`, and holds the store of
/// its children, so that a change reaches them in place as well.
mod entry_object {
    use std::cell::RefCell;
    use std::sync::OnceLock;

    use gtk::glib::subclass::Signal;
    use gtk::subclass::prelude::*;
    use gtk::{gio, glib};

    #[derive(Default)]
    pub struct Imp {
        pub entry: RefCell<Option<super::Entry>>,
        pub children: RefCell<Option<gio::ListStore>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Imp {
        const NAME: &'static str = "CeraSidebarEntry";
        type Type = super::EntryObject;
    }

    impl ObjectImpl for Imp {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| vec![Signal::builder("changed").build()])
        }
    }
}

glib::wrapper! {
    pub struct EntryObject(ObjectSubclass<entry_object::Imp>);
}

impl EntryObject {
    fn new(entry: Entry) -> Self {
        let object: Self = glib::Object::new();
        object.imp().entry.replace(Some(entry));
        object
    }

    fn entry(&self) -> Entry {
        self.imp().entry.borrow().clone().expect("an entry object is made with its entry")
    }

    fn key(&self) -> String {
        self.imp().entry.borrow().as_ref().map(|entry| entry.key.clone()).unwrap_or_default()
    }

    /// The store of the row's children, made on the first ask from the entry as it is then and kept; none for a row
    /// with no children.
    fn children(&self) -> Option<gio::ListStore> {
        let entry = self.imp().entry.borrow();
        let entry = entry.as_ref()?;
        if entry.children.is_empty() {
            return None;
        }
        let mut kept = self.imp().children.borrow_mut();
        let store = kept.get_or_insert_with(|| {
            let store = gio::ListStore::new::<EntryObject>();
            for child in &entry.children {
                store.append(&EntryObject::new(child.clone()));
            }
            store
        });
        Some(store.clone())
    }

    /// The row's problem, changed in place (and said so) when it differs.
    fn set_problem(&self, problem: Option<String>) {
        let changed = {
            let mut current = self.imp().entry.borrow_mut();
            let Some(current) = current.as_mut() else { return };
            let changed = current.problem != problem;
            current.problem = problem;
            changed
        };
        if changed {
            self.emit_by_name::<()>("changed", &[]);
        }
    }

    /// Takes `entry`, the same row as it stands now: its own line changes in place (and says so), its children are
    /// synced. False, with nothing changed, when it gains or loses all its children: GTK has made its mind up whether
    /// the row can open, so the row is made anew.
    fn update(&self, entry: &Entry) -> bool {
        let changed = {
            let mut current = self.imp().entry.borrow_mut();
            let Some(current) = current.as_mut() else { return false };
            if current.children.is_empty() != entry.children.is_empty() {
                return false;
            }
            let changed = !current.same_line(entry);
            *current = entry.clone();
            changed
        };
        let children = self.imp().children.borrow().clone();
        if let Some(children) = children {
            sync(&children, entry.children.clone());
        }
        if changed {
            self.emit_by_name::<()>("changed", &[]);
        }
        true
    }
}

/// Makes `store` hold the rows of `entries`. A row whose key stays keeps its object (changed in place); one whose
/// key is gone is removed; a new one is inserted where it goes.
fn sync(store: &gio::ListStore, entries: Vec<Entry>) {
    let wanted: HashSet<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
    let mut at = store.n_items();
    while at > 0 {
        at -= 1;
        if store.item(at).and_downcast::<EntryObject>().is_none_or(|object| !wanted.contains(object.key().as_str())) {
            store.remove(at);
        }
    }
    let total = entries.len() as u32;
    for (at, entry) in entries.into_iter().enumerate() {
        let at = at as u32;
        let here = store.item(at).and_downcast::<EntryObject>().filter(|object| object.key() == entry.key);
        match here {
            Some(object) => {
                if !object.update(&entry) {
                    store.remove(at);
                    store.insert(at, &EntryObject::new(entry));
                }
            }
            None => {
                // The order changed: the row comes from further down.
                if let Some(later) =
                    ((at + 1)..store.n_items()).find(|&n| store.item(n).and_downcast::<EntryObject>().is_some_and(|object| object.key() == entry.key))
                {
                    store.remove(later);
                }
                store.insert(at, &EntryObject::new(entry));
            }
        }
    }
    while store.n_items() > total {
        store.remove(store.n_items() - 1);
    }
}

/// What is told when Return is pressed on a place.
type Entered = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// The sidebar; cloning shares it.
#[derive(Clone)]
pub struct Sidebar {
    widget: gtk::ScrolledWindow,
    root: gio::ListStore,
    tree: gtk::TreeListModel,
    selection: gtk::SingleSelection,
    /// The key of the row selected.
    current: Rc<RefCell<Option<String>>>,
    /// Keys shown before, so a row the person closed stays closed and a new one opens as it should at first.
    known: Rc<RefCell<HashSet<String>>>,
    /// Building anew: selection changes are the sidebar's own, not the person's.
    building: Rc<Cell<bool>>,
    /// Search results show: the highlight is the scope ([`Sidebar::scope`]), and a click on the place `current` names
    /// still chooses it, since it is not what is highlighted.
    scoped: Rc<Cell<bool>>,
    /// The row `current` names was kept at the last quit ([`Sidebar::prefer`]): the first reading selects it, opening
    /// the rows above it, and gives it for its list to open, as if the person had chosen it.
    restoring: Rc<Cell<bool>>,
    menus: Rc<Menus>,
    /// Each account's problem, by the account's place, as last told: kept to put back when the rows are made again.
    problems: Rc<RefCell<Vec<Option<String>>>>,
    /// Told when Return is pressed on a place: its list takes the focus (`areas`).
    entered: Entered,
    /// Each account's user ID, in the accounts' order, by which a place is named for Favorites.
    users: Rc<RefCell<Vec<String>>>,
    /// The Favorites listed now, in their order, as the places' keys (`cera_core::favorites`).
    listed: Rc<RefCell<Vec<String>>>,
}

impl Sidebar {
    /// An empty sidebar; `chosen` is called with each row the person selects, `menu` with what a row's context menu
    /// or a section's New Folder… and New Label… ask.
    pub fn new(chosen: impl Fn(&Selected) + 'static, menu: impl Fn(PlaceAction, Selected) + 'static) -> Self {
        let menus = Menus::new(Rc::new(menu));
        let root = gio::ListStore::new::<EntryObject>();
        // GTK may ask for a row's children more than once: the store is the row's own, made once.
        let tree = gtk::TreeListModel::new(root.clone(), false, false, |item| {
            item.downcast_ref::<EntryObject>()?.children().map(gio::ListStore::upcast)
        });
        let selection = gtk::SingleSelection::builder().model(&tree).autoselect(false).build();
        let list = gtk::ListView::builder().model(&selection).factory(&factory(&menus)).build();
        list.insert_action_group("places", Some(&menus.group));
        list.add_css_class("navigation-sidebar");
        list.add_css_class("cera-places");
        list.update_property(&[gtk::accessible::Property::Label("Mailboxes")]);
        // Return on a heading closes or opens its section; on a place, its list takes the focus.
        let entered: Entered = Rc::default();
        let told = Rc::clone(&entered);
        list.connect_activate(move |list, at| {
            let Some(row) = list.model().and_then(|model| model.item(at)).and_downcast::<gtk::TreeListRow>() else { return };
            if entry_of(&row).is_some_and(|entry| entry.places.is_empty()) {
                row.set_expanded(!row.is_expanded());
            } else if let Some(entered) = told.borrow().clone() {
                entered();
            }
        });
        let widget = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let this = Self {
            widget,
            root,
            tree,
            selection,
            current: Rc::default(),
            known: Rc::default(),
            building: Rc::default(),
            scoped: Rc::default(),
            restoring: Rc::default(),
            menus,
            problems: Rc::default(),
            entered,
            users: Rc::default(),
            listed: Rc::default(),
        };
        // The Menu key and Shift+F10 open the menu of the row selected.
        {
            let keys = gtk::EventControllerKey::new();
            let (menus, weak) = (Rc::clone(&this.menus), list.downgrade());
            let selection = this.selection.clone();
            keys.connect_key_pressed(move |_, key, _, modifiers| {
                let wanted = key == gtk::gdk::Key::Menu
                    || (key == gtk::gdk::Key::F10 && modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK));
                let Some(shown) = weak.upgrade() else { return glib::Propagation::Proceed };
                match wanted.then(|| open_selected(&menus, &shown, &selection)) {
                    Some(true) => glib::Propagation::Stop,
                    _ => glib::Propagation::Proceed,
                }
            });
            list.add_controller(keys);
        }
        let shared = this.clone();
        this.selection.connect_selected_item_notify(move |selection| {
            if shared.building.get() {
                return;
            }
            let Some(entry) = entry_at(selection, selection.selected()) else { return };
            if entry.places.is_empty() || (!shared.scoped.get() && shared.current.borrow().as_deref() == Some(entry.key.as_str())) {
                return;
            }
            shared.current.replace(Some(entry.key.clone()));
            chosen(&entry.selected());
        });
        this
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.widget
    }

    /// `entered` is called when Return is pressed on a place (a click is a selection, not this).
    pub fn on_entered(&self, entered: impl Fn() + 'static) {
        self.entered.replace(Some(Rc::new(entered)));
    }

    /// The keyboard's focus in the places, on the place whose list shows (`areas`, "Each area keeps its place").
    pub fn focus(&self) -> bool {
        let Some(list) = self.widget.child().and_downcast::<gtk::ListView>() else { return false };
        let selected = self.selection.selected();
        crate::areas::focus_list(&list, (selected != gtk::INVALID_LIST_POSITION).then_some(selected))
    }

    /// The rows take drops from now on, as `drops` says (`docs/design/drag-and-drop.md`, section 2).
    pub fn take_drops(&self, drops: Drops) {
        self.menus.drops.replace(Some(Rc::new(drops)));
    }

    /// The accounts' user IDs, in the accounts' order, for the next [`Sidebar::show`]: a place is pinned to Favorites by
    /// the account's ID, not by its place among the accounts open.
    pub fn set_users(&self, users: Vec<String>) {
        self.users.replace(users);
    }

    /// The Favorites listed now, in their order, as their places' keys (`cera_core::favorites`): where a drag or a Move
    /// Up puts one is a position among them.
    pub fn favorites_listed(&self) -> Vec<String> {
        self.listed.borrow().clone()
    }

    /// The row the Favorite numbered `number` (1 to 9) is, as its place's `Selected` (what Move to Favorite drops on).
    pub fn favorite_row(&self, number: usize) -> Option<Selected> {
        let pin = Favorites::keyed(&self.listed.borrow(), number)?.to_owned();
        self.find_all(|entry| entry.part == Part::Favorite && entry.pin.as_deref() == Some(pin.as_str())).map(Entry::selected)
    }

    /// Shows the accounts' places (named as given), keeping what was open and selected; selects the first place when
    /// nothing was, or the row selected is gone, and says which.
    pub fn show(&self, accounts: &[(String, Places)]) -> Option<Selected> {
        self.show_moved(accounts, None)
    }

    /// As [`Sidebar::show`], the accounts having moved: `moved` gives each account's place before, its place now (none
    /// when it closed), so the rows open and the row selected are found under their new keys.
    pub fn show_moved(&self, accounts: &[(String, Places)], moved: Option<&[Option<usize>]>) -> Option<Selected> {
        let favorites = crate::favorites::get();
        let entries = entries(accounts, &self.users.borrow(), &favorites);
        let listed = entries.iter().find(|entry| entry.part == Part::FavoritesHeading).map(|heading| {
            heading.children.iter().filter_map(|entry| entry.pin.clone()).collect::<Vec<String>>()
        });
        self.listed.replace(listed.unwrap_or_default());
        self.menus.listed.replace(self.listed.borrow().clone());
        let rename = |key: String| match moved {
            Some(moved) => renumber_key(&key, moved),
            None => Some(key),
        };
        let open: HashSet<String> = self.open_keys().into_iter().filter_map(rename).collect();
        if moved.is_some() {
            let known: HashSet<String> = self.known.borrow().iter().cloned().filter_map(rename).collect();
            self.known.replace(known);
            let current = self.current.borrow().clone().and_then(rename);
            self.current.replace(current);
        }
        self.building.set(true);
        // The rows of the keys that stay keep their objects, and so their widgets and GTK's rows: a count that changed
        // is changed in place; only a row that came or went is made or dropped.
        sync(&self.root, entries);
        self.apply_problems();
        // Open each row as before, or as it opens at first; children come in after their row, so one pass reaches
        // every level.
        let mut at = 0;
        let mut known = self.known.borrow_mut();
        while at < self.tree.n_items() {
            if let Some(row) = self.tree.item(at).and_downcast::<gtk::TreeListRow>()
                && let Some(entry) = entry_of(&row)
            {
                let opens = if known.contains(&entry.key) { open.contains(&entry.key) } else { entry.open_at_first };
                // Known only once it can open: a section that had nothing in it opens as at first when it gains a row.
                if row.is_expandable() {
                    known.insert(entry.key);
                }
                if opens {
                    row.set_expanded(true);
                }
            }
            at += 1;
        }
        drop(known);
        // A Favorite that is gone (unpinned, or its place is not listed now) leaves the person on its place, where it was.
        let gone = self
            .current
            .borrow()
            .as_deref()
            .filter(|key| key.starts_with(cera_core::favorites::ROW) && self.find(key).is_none())
            .map(|key| cera_core::favorites::place_of(key).to_owned());
        if let Some(pin) = gone
            && let Some(place) = self.find_all(|entry| entry.part == Part::Places && entry.pin.as_deref() == Some(pin.as_str()))
        {
            self.current.replace(Some(place.key));
        }
        let current = self.current.borrow().clone();
        let restoring = self.restoring.take();
        let found = current.as_deref().and_then(|key| self.find(key).or_else(|| restoring.then(|| self.reveal(key)).flatten()));
        let chosen = match found {
            Some(at) => {
                self.selection.set_selected(at);
                // The row kept at the last quit is the list to open; one chosen before and still there is open already.
                entry_at(&self.selection, at).filter(|entry| restoring && !entry.places.is_empty()).map(Entry::selected)
            }
            None => self.first_place(),
        };
        self.building.set(false);
        if let Some(chosen) = &chosen {
            self.current.replace(Some(chosen.key.clone()));
        }
        chosen
    }

    /// Says each account's problem on its heading (a warning mark with the words as its tooltip), `problems[i]` for the
    /// account at place `i`: what is wrong with the account, in words, or nothing. Changes the rows in place.
    pub fn set_problems(&self, problems: Vec<Option<String>>) {
        self.problems.replace(problems);
        self.apply_problems();
    }

    fn apply_problems(&self) {
        let problems = self.problems.borrow();
        for at in 0..self.root.n_items() {
            let Some(object) = self.root.item(at).and_downcast::<EntryObject>() else { continue };
            let Some(account) = object.key().strip_prefix("account/").and_then(|account| account.parse::<usize>().ok()) else { continue };
            object.set_problem(problems.get(account).cloned().flatten());
        }
    }

    /// Search results show, in the place with `key` or in every mailbox (none): the highlight is the scope, so no row is
    /// highlighted for All Mailboxes. The sidebar's own, not the person's choice: nothing is chosen by it.
    pub fn scope(&self, key: Option<&str>) {
        self.scoped.set(true);
        self.highlight(key);
    }

    /// The results are gone: the place chosen last is highlighted again.
    pub fn end_scope(&self) {
        if self.scoped.replace(false) {
            let key = self.current.borrow().clone();
            self.highlight(key.as_deref());
        }
    }

    /// The key of the row highlighted, none when no row is (every mailbox searched).
    #[cfg(test)]
    pub fn highlighted(&self) -> Option<String> {
        entry_at(&self.selection, self.selection.selected()).map(|entry| entry.key)
    }

    fn highlight(&self, key: Option<&str>) {
        let was = self.building.replace(true);
        match key.and_then(|key| self.find(key)) {
            Some(at) => self.selection.set_selected(at),
            None => {
                // A single selection lets none go only while it is told it may.
                self.selection.set_can_unselect(true);
                self.selection.set_selected(gtk::INVALID_LIST_POSITION);
                self.selection.set_can_unselect(false);
            }
        }
        self.building.set(was);
    }

    /// The row selected, as it lists now; none while none is.
    pub fn current(&self) -> Option<Selected> {
        let key = self.current.borrow().clone()?;
        self.find_all(|entry| entry.key == key && !entry.places.is_empty()).map(Entry::selected)
    }

    /// The key of the row selected, a Favorite's own where one is: the row, not the place it opens.
    pub fn current_row(&self) -> Option<String> {
        self.current.borrow().clone()
    }

    /// The first row, in the tree's order, that `wanted` says yes to, closed sections' too.
    fn find_all(&self, wanted: impl Fn(&Entry) -> bool) -> Option<Entry> {
        fn walk(entry: &Entry, wanted: &impl Fn(&Entry) -> bool) -> Option<Entry> {
            if wanted(entry) {
                return Some(entry.clone());
            }
            entry.children.iter().find_map(|child| walk(child, wanted))
        }
        (0..self.root.n_items()).find_map(|at| walk(&self.root.item(at).and_downcast::<EntryObject>()?.entry(), &wanted))
    }

    /// Every row that lists something, closed sections' too, for Go To.
    pub fn places(&self) -> Vec<Selected> {
        fn walk(entry: &Entry, found: &mut Vec<Selected>) {
            // A Favorite is its place's row shown again: Go To lists the place once.
            if !entry.places.is_empty() && entry.part != Part::Favorite {
                found.push(entry.clone().selected());
            }
            for child in &entry.children {
                walk(child, found);
            }
        }
        let mut found = Vec::new();
        for at in 0..self.root.n_items() {
            if let Some(item) = self.root.item(at).and_downcast::<EntryObject>() {
                walk(&item.entry(), &mut found);
            }
        }
        found
    }

    /// The row with `key` is the one the first reading selects: the place the window was showing at the last quit. A key
    /// that names no row (a folder deleted since) leaves the first place.
    pub fn prefer(&self, key: String) {
        self.current.replace(Some(key));
        self.restoring.set(true);
    }

    /// The place of the row with `key` in the tree, the rows above it opened so that it shows.
    fn reveal(&self, key: &str) -> Option<u32> {
        let mut above = Vec::new();
        for at in 0..self.root.n_items() {
            if let Some(item) = self.root.item(at).and_downcast::<EntryObject>()
                && above_of(&item.entry(), key, &mut above)
            {
                break;
            }
        }
        for parent in &above {
            if let Some(row) = self.find(parent).and_then(|at| self.tree.item(at)).and_downcast::<gtk::TreeListRow>() {
                row.set_expanded(true);
            }
        }
        self.find(key)
    }

    /// Selects the row with `key`, opening the rows above it first, as if the person chose it (Go To).
    pub fn choose(&self, key: &str) {
        fn path(entry: &Entry, key: &str, above: &mut Vec<String>) -> bool {
            if entry.key == key {
                return true;
            }
            above.push(entry.key.clone());
            if entry.children.iter().any(|child| path(child, key, above)) {
                return true;
            }
            above.pop();
            false
        }
        let mut above = Vec::new();
        for at in 0..self.root.n_items() {
            if let Some(item) = self.root.item(at).and_downcast::<EntryObject>()
                && path(&item.entry(), key, &mut above)
            {
                break;
            }
        }
        for parent in &above {
            if let Some(row) = self.find(parent).and_then(|at| self.tree.item(at)).and_downcast::<gtk::TreeListRow>() {
                row.set_expanded(true);
            }
        }
        if let Some(at) = self.find(key) {
            self.selection.set_selected(at);
        }
    }

    /// Selects the first row that lists something, and gives it.
    fn first_place(&self) -> Option<Selected> {
        (0..self.tree.n_items()).find_map(|at| {
            let entry = entry_at(&self.selection, at)?;
            // The first place, not the first Favorite: the window opens on the Inbox.
            if entry.places.is_empty() || entry.part == Part::Favorite {
                return None;
            }
            self.selection.set_selected(at);
            Some(entry.selected())
        })
    }

    fn find(&self, key: &str) -> Option<u32> {
        (0..self.tree.n_items()).find(|&at| entry_at(&self.selection, at).is_some_and(|entry| entry.key == key))
    }

    /// The keys of the rows open now.
    fn open_keys(&self) -> HashSet<String> {
        (0..self.tree.n_items())
            .filter_map(|at| self.tree.item(at).and_downcast::<gtk::TreeListRow>())
            .filter(gtk::TreeListRow::is_expanded)
            .filter_map(|row| entry_of(&row).map(|entry| entry.key))
            .collect()
    }
}

impl Entry {
    /// Whether the two are the same row to the eye: everything but the children (which are rows of their own) and
    /// whether it opens at first.
    fn same_line(&self, other: &Entry) -> bool {
        self.key == other.key
            && self.name == other.name
            && self.title == other.title
            && self.subtitle == other.subtitle
            && self.mark == other.mark
            && self.count == other.count
            && self.places == other.places
            && self.recipients == other.recipients
            && self.kind == other.kind
            && self.colour == other.colour
            && self.colour_offer == other.colour_offer
            && self.problem == other.problem
            && self.part == other.part
            && self.pin == other.pin
            && self.tip == other.tip
            && self.accel == other.accel
            && self.selects == other.selects
    }

    fn selected(self) -> Selected {
        Selected {
            key: self.selects.unwrap_or(self.key),
            title: self.title,
            subtitle: self.subtitle,
            places: self.places,
            recipients: self.recipients,
            kind: self.kind,
            unread: self.count,
            colour: self.colour,
            colour_offer: self.colour_offer,
            part: self.part,
            pin: self.pin,
        }
    }
}

fn entry_of(row: &gtk::TreeListRow) -> Option<Entry> {
    Some(row.item()?.downcast::<EntryObject>().ok()?.entry())
}

/// Whether `key` is `entry` or under it; `above` gets the keys of the rows above it, outermost first.
fn above_of(entry: &Entry, key: &str, above: &mut Vec<String>) -> bool {
    if entry.key == key {
        return true;
    }
    above.push(entry.key.clone());
    if entry.children.iter().any(|child| above_of(child, key, above)) {
        return true;
    }
    above.pop();
    false
}

fn entry_at(selection: &gtk::SingleSelection, at: u32) -> Option<Entry> {
    entry_of(&selection.item(at)?.downcast::<gtk::TreeListRow>().ok()?)
}

/// The tree for the accounts' places, under the Favorites section: `users` are the accounts' user IDs in the same order,
/// by which a place is named for Favorites (`cera_core::favorites`); with them unknown nothing can be pinned.
fn entries(accounts: &[(String, Places)], users: &[String], favorites: &Favorites) -> Vec<Entry> {
    let mut places = place_entries(accounts, users);
    if !places.is_empty() {
        places.insert(0, favorites_section(&places, favorites));
    }
    places
}

/// The Favorites section: its heading, always there so that a place can be dragged onto it, and a row for each place
/// pinned that is listed now, in the order pinned, the first nine with their keys.
fn favorites_section(places: &[Entry], favorites: &Favorites) -> Entry {
    fn walk<'a>(entries: &'a [Entry], found: &mut Vec<&'a Entry>) {
        for entry in entries {
            if entry.pin.is_some() {
                found.push(entry);
            }
            walk(&entry.children, found);
        }
    }
    let mut pinnable = Vec::new();
    walk(places, &mut pinnable);
    let present: Vec<String> = pinnable.iter().filter_map(|entry| entry.pin.clone()).collect();
    let listed = favorites.listed(&present);
    let children: Vec<Entry> = listed
        .iter()
        .enumerate()
        .filter_map(|(at, pin)| {
            let place = pinnable.iter().find(|entry| entry.pin.as_deref() == Some(pin))?;
            // Which account's, where the name alone would not say: "Receipts · Work", or "Inbox · Work" for an account's
            // own under the merged one. The merged place is its own name.
            let merged = pin.starts_with("all:") && pin.matches(':').count() == 1;
            let name = if merged { place.title.clone() } else { cera_core::finding::scope_name(&place.title, place.subtitle.as_deref()) };
            let number = at + 1;
            let accel = (number <= cera_core::favorites::KEYED)
                .then(|| cera_core::commands::definition(&cera_core::favorites::command(number)).and_then(|command| command.key(Platform::Linux)))
                .flatten();
            Some(Entry {
                key: format!("{}{pin}", cera_core::favorites::ROW),
                name,
                children: Vec::new(),
                open_at_first: false,
                problem: None,
                part: Part::Favorite,
                tip: None,
                accel,
                selects: Some(place.key.clone()),
                ..(*place).clone()
            })
        })
        .collect();
    Entry {
        key: cera_core::favorites::SECTION.to_owned(),
        name: cera_core::favorites::TITLE.to_owned(),
        title: cera_core::favorites::TITLE.to_owned(),
        subtitle: None,
        mark: Mark::None,
        count: 0,
        places: Vec::new(),
        recipients: false,
        kind: None,
        colour: None,
        colour_offer: ColourOffer::None,
        open_at_first: true,
        problem: None,
        part: Part::FavoritesHeading,
        pin: None,
        tip: children.is_empty().then(|| cera_core::favorites::EMPTY_TIP.to_owned()),
        accel: None,
        selects: None,
        children,
    }
}

/// The places merged across accounts, then each account's section.
fn place_entries(accounts: &[(String, Places)], users: &[String]) -> Vec<Entry> {
    let several = accounts.len() > 1;
    let all: Vec<&Places> = accounts.iter().map(|(_, places)| places).collect();
    let mut entries: Vec<Entry> = merged(&all)
        .into_iter()
        .map(|place| {
            let key = format!("all/{:?}", place.kind);
            let recipients = cera_core::mail_window::names_recipients(Some(place.kind));
            // A system place in Cera's words (`Kind::title`): Proton's stored names follow its "show moved" setting
            // ("All Drafts", "All Sent"), which in a merged sidebar read as every account's.
            let title = place.kind.title().map_or_else(|| place.name.clone(), str::to_owned);
            let children = if several {
                place
                    .each
                    .iter()
                    .map(|each| Entry {
                        key: format!("{key}/{}", each.account),
                        name: accounts[each.account].0.clone(),
                        title: title.clone(),
                        subtitle: Some(accounts[each.account].0.clone()),
                        mark: Mark::Icon(icon(place.kind)),
                        count: each.count,
                        places: vec![(each.account, each.id)],
                        recipients,
                        kind: Some(place.kind),
                        colour: None,
                        colour_offer: ColourOffer::None,
                        children: Vec::new(),
                        open_at_first: false,
                        problem: None,
                        part: Part::Places,
                        pin: users.get(each.account).map(|user| cera_core::favorites::account_key(place.kind, user)),
                        tip: None,
                        accel: None,
                        selects: None,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            Entry {
                name: title.clone(),
                subtitle: several.then(|| "All Accounts".to_owned()),
                title,
                mark: Mark::Icon(icon(place.kind)),
                count: place.count,
                places: place.each.iter().map(|each| (each.account, each.id)).collect(),
                recipients,
                kind: Some(place.kind),
                colour: None,
                colour_offer: ColourOffer::None,
                children,
                open_at_first: false,
                problem: None,
                part: Part::Places,
                pin: Some(cera_core::favorites::merged_key(place.kind)),
                tip: None,
                accel: None,
                selects: None,
                key,
            }
        })
        .collect();
    for (account, (name, places)) in accounts.iter().enumerate() {
        let whose = several.then(|| name.clone());
        let mut children: Vec<Entry> =
            places.folders.iter().map(|folder| place_entry(account, users, places, folder, folder, &whose)).collect();
        children.extend(places.labels.iter().map(|label| place_entry(account, users, places, label, label, &whose)));
        entries.push(Entry {
            key: format!("account/{account}"),
            name: name.clone(),
            title: name.clone(),
            subtitle: None,
            mark: Mark::None,
            count: places.folders.iter().map(unread_within).sum(),
            places: Vec::new(),
            recipients: false,
            kind: None,
            colour: None,
            colour_offer: ColourOffer::None,
            children,
            open_at_first: true,
            problem: None,
            part: Part::Places,
            pin: None,
            tip: None,
            accel: None,
            selects: None,
        });
    }
    entries
}

/// One of an account's folders (with the folders in it, `root` the one at the top they are in) or labels.
fn place_entry(account: usize, users: &[String], places: &Places, place: &Place, root: &Place, whose: &Option<String>) -> Entry {
    let mark = match (place.kind, &place.color) {
        (Kind::Label, Some(color)) => Mark::Dot(color.clone()),
        _ => Mark::Folder(places.folder_colour(place, root).map(str::to_owned)),
    };
    Entry {
        key: format!("place/{account}/{}", place.id),
        name: place.name.clone(),
        title: place.name.clone(),
        subtitle: whose.clone(),
        mark,
        count: place.count,
        places: vec![(account, place.id)],
        recipients: false,
        kind: Some(place.kind),
        colour: place.color.clone(),
        colour_offer: cera_core::place_menus::colour_offer(places, place, root),
        children: place.children.iter().map(|child| place_entry(account, users, places, child, root, whose)).collect(),
        open_at_first: true,
        problem: None,
        part: Part::Places,
        pin: users.get(account).map(|user| cera_core::favorites::place_key(user, place.id)),
        tip: None,
        accel: None,
        selects: None,
    }
}

/// A folder's unread mail with its subfolders': a message is in one folder, so they add up.
fn unread_within(folder: &Place) -> u64 {
    folder.count + folder.children.iter().map(unread_within).sum::<u64>()
}

/// A system place's icon, from Adwaita's (Cera's own icons are to come, ROADMAP.md, M2).
fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Inbox => "mail-unread-symbolic",
        Kind::Snoozed => "alarm-symbolic",
        Kind::Scheduled => "document-open-recent-symbolic",
        Kind::Drafts => "document-edit-symbolic",
        Kind::Sent | Kind::Outbox => "mail-send-symbolic",
        Kind::Starred => "starred-symbolic",
        Kind::Archive => "cera-archive-symbolic",
        Kind::Spam => "mail-mark-junk-symbolic",
        Kind::Trash => "user-trash-symbolic",
        Kind::AllMail => "mail-read-symbolic",
        Kind::OtherSystem | Kind::Folder | Kind::Label => "folder-symbolic",
    }
}


use cera_core::place_menus::Item;

/// A row's context menu as sections (DESIGN.md, "The sidebar", "Context menus"), the core's
/// (`cera_core::place_menus::sections`): a place has Add to Favourites or Remove from Favourites, and a Favorite's own
/// row Move Up and Move Down as well, by where it is among the `listed` Favorites.
fn sections(target: &Selected, listed: &[String]) -> Vec<Vec<Item>> {
    let (favourite, among) = match (&target.part, &target.pin) {
        (Part::Favorite, Some(pin)) => (Some(true), listed.iter().position(|place| place == pin).map(|at| (at, listed.len()))),
        (Part::Places, Some(pin)) => (Some(listed.contains(pin)), None),
        _ => (None, None),
    };
    cera_core::place_menus::sections(&cera_core::place_menus::Target {
        heading: target.heading().is_some(),
        has_places: !target.places.is_empty(),
        kind: target.kind,
        favourite,
        among,
    })
}

/// The context menus' shared state: the row a menu was last opened on, which its actions act on.
struct Menus {
    target: RefCell<Option<Selected>>,
    on: OnMenu,
    group: gio::SimpleActionGroup,
    /// What drops on the rows do, once the window has said ([`Sidebar::take_drops`]).
    drops: RefCell<Option<Rc<Drops>>>,
    /// The Favorites listed now, as the sidebar last showed them: what a row's menu offers follows where it is among them.
    listed: RefCell<Vec<String>>,
}

impl Menus {
    fn new(on: OnMenu) -> Rc<Self> {
        let this = Rc::new(Self {
            target: RefCell::default(),
            on,
            group: gio::SimpleActionGroup::new(),
            drops: RefCell::default(),
            listed: RefCell::default(),
        });
        let plain = [
            ("mark-all-read", PlaceAction::MarkAllRead),
            ("new-folder", PlaceAction::NewFolder),
            ("new-label", PlaceAction::NewLabel),
            ("new-subfolder", PlaceAction::NewSubfolder),
            ("rename", PlaceAction::Rename),
            ("move-folder", PlaceAction::MoveFolder),
            ("delete", PlaceAction::Delete),
            ("empty", PlaceAction::Empty),
            ("favorite", PlaceAction::Favorite),
            ("unfavorite", PlaceAction::Unfavorite),
            ("favorite-up", PlaceAction::MoveUp),
            ("favorite-down", PlaceAction::MoveDown),
        ];
        for (name, action) in plain {
            let simple = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(&this);
            simple.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.fire(action.clone());
                }
            });
            this.group.add_action(&simple);
        }
        this
    }

    fn fire(&self, action: PlaceAction) {
        let target = self.target.borrow().clone();
        if let Some(target) = target {
            (self.on)(action, target);
        }
    }

    /// Shows `entry`'s context menu on `parent` (the row, or a heading's button), at `at` in the parent when the
    /// pointer asked.
    fn open(self: &Rc<Self>, parent: &gtk::Widget, target: Selected, at: Option<(f64, f64)>) -> bool {
        let listed = self.listed.borrow().clone();
        let sections = sections(&target, &listed);
        if sections.is_empty() {
            return false;
        }
        if let Some(action) = self.group.lookup_action("mark-all-read").and_downcast::<gio::SimpleAction>() {
            action.set_enabled(target.unread > 0);
        }
        // Move Up is dimmed on the first Favorite and Move Down on the last (`place_menus::move_enabled`).
        let among = target.pin.as_ref().and_then(|pin| listed.iter().position(|place| place == pin)).map(|at| (at, listed.len()));
        for (name, later) in [("favorite-up", false), ("favorite-down", true)] {
            if let Some(action) = self.group.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(among.is_some_and(|among| cera_core::place_menus::move_enabled(among, later)));
            }
        }
        let menu = gio::Menu::new();
        for items in &sections {
            let section = gio::Menu::new();
            for item in items {
                match item {
                    Item::Act(label, action) => section.append(Some(label), Some(&format!("places.{action}"))),
                    Item::Colour => {
                        let colours = gio::Menu::new();
                        let custom = gio::MenuItem::new(None, None);
                        custom.set_attribute_value("custom", Some(&"colours".to_variant()));
                        colours.append_item(&custom);
                        section.append_submenu(Some("Colour"), &colours);
                    }
                }
            }
            menu.append_section(None, &section);
        }
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        if items_have_colour(&sections) {
            popover.add_child(&self.colours(&popover, &target), "colours");
        }
        self.target.replace(Some(target));
        popover.set_parent(parent);
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        if let Some((x, y)) = at {
            popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        }
        crate::popovers::unparent_when_closed(&popover);
        popover.popup();
        true
    }

    /// The Colour submenu's content for `target` ([`ColourOffer`]): Proton's colours, under a line saying the
    /// account's folder colours are off where they are; or for a subfolder taking its parent's colour, a line saying so.
    fn colours(self: &Rc<Self>, popover: &gtk::PopoverMenu, target: &Selected) -> gtk::Box {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let note = |words: &str| {
            gtk::Label::builder().label(words).wrap(true).max_width_chars(28).xalign(0.0).margin_top(6).margin_start(8).margin_end(8).css_classes(["dimmed", "caption"]).build()
        };
        match &target.colour_offer {
            ColourOffer::Inherited(parent) => content.append(&note(&inherited_words(parent))),
            ColourOffer::Off => {
                content.append(&note(COLOURS_OFF));
                content.append(&self.swatches(popover, target.colour.as_deref()));
            }
            ColourOffer::Shows | ColourOffer::None => content.append(&self.swatches(popover, target.colour.as_deref())),
        }
        content
    }

    /// Proton's colours as a grid of dots, the folder's or label's own marked; one chosen asks for it and closes the menu.
    fn swatches(self: &Rc<Self>, popover: &gtk::PopoverMenu, current: Option<&str>) -> gtk::Grid {
        let grid = gtk::Grid::builder().row_spacing(2).column_spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        for (at, (name, hex)) in palette().into_iter().enumerate() {
            let own = current.is_some_and(|current| current.eq_ignore_ascii_case(hex));
            // Drawn in the colour's glyph class: lifted to 3:1 on the window in the dark style (`calendar::style`).
            let dot = gtk::Label::new(None);
            dot.set_markup(&format!("<span size=\"x-large\">{}</span>", if own { "◉" } else { "●" }));
            dot.add_css_class("cera-glyph");
            dot.add_css_class(&crate::calendar::colour_class(hex));
            let button = gtk::Button::builder().child(&dot).tooltip_text(name).css_classes(["flat", "circular"]).build();
            button.update_property(&[gtk::accessible::Property::Label(&if own { format!("{name}, current") } else { name.to_owned() })]);
            let (weak, popover, hex) = (Rc::downgrade(self), popover.clone(), hex.to_owned());
            button.connect_clicked(move |_| {
                popover.popdown();
                if let Some(this) = weak.upgrade() {
                    this.fire(PlaceAction::Colour(hex.clone()));
                }
            });
            grid.attach(&button, (at % 5) as i32, (at / 5) as i32, 1, 1);
        }
        grid
    }
}

/// Gives `glyph` (a folder's icon, a label's dot) the colour's glyph class, which draws it in the colour, lifted to 3:1
/// on the window in the dark style as the calendar's marks are (`calendar::style`, `cera_core::colours`), and takes the
/// class of the colour it had off.
pub(crate) fn colour_glyph(glyph: &impl IsA<gtk::Widget>, colour: Option<&str>) {
    for class in glyph.css_classes() {
        if class.starts_with("cera-cal-") || class == "cera-glyph" {
            glyph.remove_css_class(&class);
        }
    }
    if let Some(colour) = colour {
        glyph.add_css_class("cera-glyph");
        glyph.add_css_class(&crate::calendar::colour_class(colour));
    }
}

pub use cera_core::place_menus::{COLOURS_OFF, inherited_words};

fn items_have_colour(sections: &[Vec<Item>]) -> bool {
    sections.iter().flatten().any(|item| *item == Item::Colour)
}

/// The Menu key's: the menu of the row selected, shown over it. False when no row is selected (or it has no menu).
fn open_selected(menus: &Rc<Menus>, list: &gtk::ListView, selection: &gtk::SingleSelection) -> bool {
    let Some(entry) = entry_at(selection, selection.selected()) else { return false };
    let position = selection.selected();
    let mut child = list.first_child();
    while let Some(widget) = child {
        let expander = widget.first_child().and_downcast::<gtk::TreeExpander>();
        if let Some(expander) = expander
            && expander.list_row().is_some_and(|row| row.position() == position)
        {
            return menus.open(expander.upcast_ref(), entry.selected(), None);
        }
        child = widget.next_sibling();
    }
    false
}

/// The space above and below an account's heading, in pixels: about a row's gap more above than below.
const HEADING_ABOVE: i32 = 22;
const HEADING_BELOW: i32 = 0;

/// A row: the expander, the mark, the name and the count. An account's heading is a section's title (no mark, no
/// leading arrow, not selectable), with a button at its end to close and open the section, shown on hover and focus
/// and while closed; a closed section shows its folders' unread count.
fn factory(menus: &Rc<Menus>) -> gtk::SignalListItemFactory {
    let menus = Rc::clone(menus);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let icon = gtk::Image::new();
        let dot = gtk::Label::builder().width_request(16).build();
        let name = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let count = gtk::Label::new(None);
        count.add_css_class("dimmed");
        count.add_css_class("numeric");
        let toggle = gtk::Button::builder().valign(gtk::Align::Center).visible(false).build();
        toggle.add_css_class("flat");
        toggle.add_css_class("circular");
        toggle.add_css_class("cera-section-toggle");
        // A section's New Folder… and New Label…, on the heading with its toggle.
        let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("New Folder or Label").valign(gtk::Align::Center).visible(false).build();
        add.add_css_class("flat");
        add.add_css_class("circular");
        add.add_css_class("cera-section-toggle");
        add.update_property(&[gtk::accessible::Property::Label("New Folder or Label")]);
        let line = gtk::Box::builder().spacing(12).margin_top(3).margin_bottom(3).build();
        line.append(&icon);
        line.append(&dot);
        line.append(&name);
        line.append(&count);
        line.append(&add);
        line.append(&toggle);
        // An account's problem, on its heading (`Sidebar::set_problems`).
        let problem = gtk::Image::builder().icon_name("dialog-warning-symbolic").visible(false).build();
        problem.add_css_class("warning");
        line.append(&problem);
        let expander = gtk::TreeExpander::builder().child(&line).indent_for_icon(true).build();
        {
            let (expander, menus) = (expander.downgrade(), Rc::clone(&menus));
            add.connect_clicked(move |add| {
                let Some(entry) = expander.upgrade().and_then(|expander| expander.list_row()).and_then(|row| entry_of(&row)) else { return };
                menus.open(add.upcast_ref(), entry.selected(), None);
            });
        }
        // A right click opens the row's menu where it was made.
        {
            let click = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).propagation_phase(gtk::PropagationPhase::Capture).build();
            let (weak, menus) = (expander.downgrade(), Rc::clone(&menus));
            click.connect_pressed(move |click, _, x, y| {
                let Some(expander) = weak.upgrade() else { return };
                let Some(entry) = expander.list_row().and_then(|row| entry_of(&row)) else { return };
                if menus.open(expander.upcast_ref(), entry.selected(), Some((x, y))) {
                    click.set_state(gtk::EventSequenceState::Claimed);
                }
            });
            expander.add_controller(click);
        }
        {
            let expander = expander.downgrade();
            toggle.connect_clicked(move |_| {
                if let Some(row) = expander.upgrade().and_then(|expander| expander.list_row()) {
                    row.set_expanded(!row.is_expanded());
                }
            });
        }
        // A click anywhere on a heading closes or opens its section, as on its button.
        {
            let click = gtk::GestureClick::new();
            let weak = expander.downgrade();
            click.connect_released(move |click, _, _, _| {
                let Some(row) = weak.upgrade().and_then(|expander| expander.list_row()) else { return };
                if entry_of(&row).is_some_and(|entry| entry.places.is_empty()) && row.is_expandable() {
                    row.set_expanded(!row.is_expanded());
                    click.set_state(gtk::EventSequenceState::Claimed);
                }
            });
            expander.add_controller(click);
        }
        // The row follows its section opening and closing (a heading's count and button), and its entry changing in
        // place (a count, a name), through the row and entry it holds now.
        type Following = Option<(gtk::TreeListRow, glib::SignalHandlerId, EntryObject, glib::SignalHandlerId)>;
        let following: Rc<RefCell<Following>> = Rc::default();
        let held = item.downgrade();
        expander.connect_list_row_notify(move |expander| {
            if let Some((row, opened, entry, changed)) = following.borrow_mut().take() {
                row.disconnect(opened);
                entry.disconnect(changed);
            }
            let Some(row) = expander.list_row() else { return };
            let Some(entry) = row.item().and_downcast::<EntryObject>() else { return };
            let weak = expander.downgrade();
            let opened = row.connect_expanded_notify(move |row| {
                if let Some(expander) = weak.upgrade() {
                    show_state(&expander, row);
                }
            });
            let held = held.clone();
            let changed = entry.connect_local("changed", false, move |_| {
                if let Some(item) = held.upgrade() {
                    fill(&item);
                }
                None
            });
            following.replace(Some((row, opened, entry, changed)));
        });
        take_drags(&expander, &menus);
        item.set_child(Some(&expander));
    });
    factory.connect_bind(|_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            fill(item);
        }
    });
    factory
}

/// A row takes Cera's drops (messages, and folders and labels moved within the sidebar), opens after a second's hover
/// while closed (spring-loading), and a folder or label drags (`crate::drag`).
fn take_drags(expander: &gtk::TreeExpander, menus: &Rc<Menus>) {
    let entry_now = {
        let weak = expander.downgrade();
        move || weak.upgrade().and_then(|expander| expander.list_row()).and_then(|row| entry_of(&row))
    };
    // Where a place is dropped on this row: its quarters or halves, by what it is.
    let position_at = {
        let weak = expander.downgrade();
        let entry_now = entry_now.clone();
        move |y: f64| {
            let height = weak.upgrade().map_or(0.0, |expander| f64::from(expander.height()));
            match entry_now() {
                // Favorites: above or below a Favorite by the pointer's half; anywhere on the heading is the first.
                Some(entry) if entry.part == Part::Favorite => crate::drag::position(y, height, false),
                Some(entry) if entry.part == Part::FavoritesHeading => Position::Into,
                Some(entry) if entry.kind == Some(Kind::Label) => crate::drag::position(y, height, false),
                Some(entry) if entry.kind == Some(Kind::Folder) => crate::drag::position(y, height, true),
                _ => Position::Into,
            }
        }
    };
    let mark = {
        let weak = expander.downgrade();
        move |at: Option<Position>| {
            let Some(expander) = weak.upgrade() else { return };
            expander.remove_css_class("cera-drop-before");
            expander.remove_css_class("cera-drop-after");
            match at {
                Some(Position::Before) => expander.add_css_class("cera-drop-before"),
                Some(Position::After) => expander.add_css_class("cera-drop-after"),
                _ => {}
            }
        }
    };
    let target = crate::drag::target();
    let hover = {
        let (menus, entry_now, position_at, mark) = (Rc::clone(menus), entry_now.clone(), position_at.clone(), mark.clone());
        move |target: &gtk::DropTargetAsync, drop: &gtk::gdk::Drop, y: f64| -> gtk::gdk::DragAction {
            let (Some(drops), Some(entry)) = (menus.drops.borrow().clone(), entry_now()) else { return gtk::gdk::DragAction::empty() };
            if !crate::drag::is_ours(drop) {
                return gtk::gdk::DragAction::empty();
            }
            let at = position_at(y);
            let (words, action) = (drops.over)(&entry.selected(), at, crate::drag::modifier(target, Some(drop)));
            crate::drag::say(Some(&words), action.is_empty());
            let place = matches!(crate::drag::current(), Some(crate::drag::What::Place(..) | crate::drag::What::Pin(_)));
            mark((place && !action.is_empty()).then_some(at));
            crate::drag::offered(drop, action)
        }
    };
    let on_enter = hover.clone();
    target.connect_drag_enter(move |target, drop, _, y| on_enter(target, drop, y));
    target.connect_drag_motion(move |target, drop, _, y| hover(target, drop, y));
    let on_leave = mark.clone();
    target.connect_drag_leave(move |_, _| {
        crate::drag::say(None, false);
        on_leave(None);
    });
    {
        let (menus, entry_now, weak) = (Rc::clone(menus), entry_now.clone(), expander.downgrade());
        target.connect_drop(move |target, drop, x, y| {
            mark(None);
            let (Some(drops), Some(entry), Some(expander)) = (menus.drops.borrow().clone(), entry_now(), weak.upgrade()) else {
                drop.finish(gtk::gdk::DragAction::empty());
                return false;
            };
            let modifier = crate::drag::modifier(target, Some(drop));
            let taken = (drops.dropped)(&entry.selected(), position_at(y), modifier, expander.upcast_ref(), (x, y));
            drop.finish(if taken { crate::drag::offered(drop, gtk::gdk::DragAction::MOVE) } else { gtk::gdk::DragAction::empty() });
            taken
        });
    }
    expander.add_controller(target);
    // A closed folder, merged place or section opens after a second's hover, so the drag goes on inside it.
    {
        let weak = expander.downgrade();
        let can = move || weak.upgrade().and_then(|expander| expander.list_row()).is_some_and(|row| row.is_expandable() && !row.is_expanded());
        let weak = expander.downgrade();
        crate::drag::spring(expander, can, move || {
            if let Some(row) = weak.upgrade().and_then(|expander| expander.list_row()) {
                row.set_expanded(true);
            }
        });
    }
    // A place drags up into Favorites to be pinned there, and a Favorite within them to be reordered; a folder or label
    // also drags within its account, to nest or reorder it (a Favorite's row does not: dragged out it does nothing).
    let source = gtk::DragSource::builder().actions(gtk::gdk::DragAction::MOVE).build();
    {
        let entry_now = entry_now.clone();
        source.connect_prepare(move |_, _, _| {
            let entry = entry_now()?;
            let pin = entry.pin.clone()?;
            let one = entry.kind.filter(|kind| matches!(kind, Kind::Folder | Kind::Label)).zip(match entry.places.as_slice() {
                &[one] => Some(one),
                _ => None,
            });
            match one {
                Some((kind, (account, id))) if entry.part == Part::Places => {
                    crate::drag::hold(crate::drag::What::Place(DraggedPlace { account, id, kind, name: entry.name.clone() }, Some(pin)));
                }
                _ => crate::drag::hold(crate::drag::What::Pin(crate::drag::Pin { key: pin, name: entry.name.clone(), favorite: entry.part == Part::Favorite })),
            }
            Some(crate::drag::provider(None))
        });
    }
    source.connect_drag_begin(move |_, drag| {
        if let Some(entry) = entry_now() {
            crate::drag::Icon::show(drag, &entry.name, None);
        }
    });
    source.connect_drag_end(|_, _, _| crate::drag::release());
    expander.add_controller(source);
}

/// Fills a row's widgets from its entry, as it stands now.
fn fill(item: &gtk::ListItem) {
    let Some(row) = item.item().and_downcast::<gtk::TreeListRow>() else { return };
    let Some(expander) = item.child().and_downcast::<gtk::TreeExpander>() else { return };
    let Some(entry) = entry_of(&row) else { return };
    expander.set_list_row(Some(&row));
    let Some(line) = expander.child() else { return };
    let (Some(icon), Some(dot), Some(name), _, _, _) = parts(&line) else { return };
    icon.set_visible(matches!(entry.mark, Mark::Icon(_) | Mark::Folder(_)));
    dot.set_visible(matches!(entry.mark, Mark::Dot(_)));
    colour_glyph(&icon, None);
    colour_glyph(&dot, None);
    match &entry.mark {
        Mark::Icon(named) => icon.set_icon_name(Some(named)),
        Mark::Folder(colour) => {
            icon.set_icon_name(Some("folder-symbolic"));
            colour_glyph(&icon, colour.as_deref());
        }
        Mark::Dot(color) => {
            dot.set_label("●");
            colour_glyph(&dot, Some(color));
        }
        Mark::None => {}
    }
    name.set_label(&entry.name);
    let heading = entry.places.is_empty();
    if heading {
        // Drawn as `AdwSidebarSection` draws its titles: a caption heading, dim, so a heading is never the boldest text
        // in the column (DESIGN.md, "The sidebar").
        // Text alone, never the account's tint (an account's tint never colours text), at the tree's left edge, the
        // column of the chevrons, with a row's gap more above than below, so it binds to the group it names.
        name.add_css_class("caption-heading");
        name.add_css_class("dimmed");
        // The first section has nothing above it to bind to.
        line.set_margin_top(if entry.part == Part::FavoritesHeading { HEADING_BELOW + 6 } else { HEADING_ABOVE });
        line.set_margin_bottom(HEADING_BELOW);
    } else {
        name.remove_css_class("caption-heading");
        name.remove_css_class("dimmed");
        line.set_margin_top(3);
        line.set_margin_bottom(3);
    }
    expander.set_indent_for_icon(!heading);
    expander.set_hide_expander(heading);
    let key = entry.accel.as_deref().and_then(gtk::accelerator_parse).map(|(key, modifiers)| gtk::accelerator_get_label(key, modifiers));
    expander.set_tooltip_text(entry.tip.as_deref().or(key.as_ref().map(|label| label.as_str())));
    // A section's rows line up with the places above it: the heading is no level of its own.
    let under_heading = heading_above(&row);
    expander.set_indent_for_depth(!under_heading);
    line.set_margin_start(if under_heading { 16 * (row.depth() as i32 - 1) } else { 0 });
    item.set_selectable(!heading);
    item.set_activatable(true);
    show_state(&expander, &row);
}

/// The row's count and, on a heading, its button, as the row stands: open or closed.
fn show_state(expander: &gtk::TreeExpander, row: &gtk::TreeListRow) {
    let Some(entry) = entry_of(row) else { return };
    let Some(line) = expander.child() else { return };
    let (_, _, _, Some(count), Some(add), Some(toggle)) = parts(&line) else { return };
    let heading = entry.places.is_empty();
    // New Folder or Label is an account's; Favorites make none.
    add.set_visible(heading && entry.part != Part::FavoritesHeading);
    let open = row.is_expanded();
    let shown = entry.count > 0 && (!heading || !open);
    count.set_label(&entry.count.to_string());
    count.set_visible(shown);
    toggle.set_visible(heading && row.is_expandable());
    if let Some(mark) = line.last_child().and_downcast::<gtk::Image>() {
        mark.set_visible(heading && entry.problem.is_some());
        mark.set_tooltip_text(entry.problem.as_deref());
        mark.set_icon_name(Some(if entry.problem.as_deref() == Some("Offline") { "network-offline-symbolic" } else { "dialog-warning-symbolic" }));
    }
    toggle.set_icon_name(if open { "pan-down-symbolic" } else { "pan-end-symbolic" });
    toggle.set_tooltip_text(Some(if open { "Close Section" } else { "Open Section" }));
    if open {
        toggle.remove_css_class("closed");
    } else {
        toggle.add_css_class("closed");
    }
    let label = match (heading, shown) {
        (true, _) => entry.name.clone(),
        (false, true) => format!("{}, {} unread", entry.name, entry.count),
        (false, false) => entry.name.clone(),
    };
    expander.update_property(&[gtk::accessible::Property::Label(&label)]);
    if heading {
        let unread = if shown { format!("{} unread", entry.count) } else { String::new() };
        let description = match &entry.problem {
            Some(problem) if shown => format!("{problem}, {unread}"),
            Some(problem) => problem.clone(),
            None => unread,
        };
        expander.update_property(&[gtk::accessible::Property::Description(&description)]);
    }
}

/// Whether the row sits in an account's section, under its heading.
fn heading_above(row: &gtk::TreeListRow) -> bool {
    let mut parent = row.parent();
    while let Some(row) = parent {
        if entry_of(&row).is_some_and(|entry| entry.places.is_empty()) {
            return true;
        }
        parent = row.parent();
    }
    false
}

type Parts = (
    Option<gtk::Image>,
    Option<gtk::Label>,
    Option<gtk::Label>,
    Option<gtk::Label>,
    Option<gtk::Button>,
    Option<gtk::Button>,
);

/// A row's widgets, found again by their place in its line: the mark, dot, name, count, the heading's add
/// button and its toggle.
fn parts(line: &gtk::Widget) -> Parts {
    let icon = line.first_child();
    let dot = icon.as_ref().and_then(gtk::Widget::next_sibling);
    let name = dot.as_ref().and_then(gtk::Widget::next_sibling);
    let count = name.as_ref().and_then(gtk::Widget::next_sibling);
    let add = count.as_ref().and_then(gtk::Widget::next_sibling);
    let toggle = add.as_ref().and_then(gtk::Widget::next_sibling);
    (
        icon.and_downcast(),
        dot.and_downcast(),
        name.and_downcast(),
        count.and_downcast(),
        add.and_downcast(),
        toggle.and_downcast(),
    )
}

/// A row's key once the accounts have moved (an account closed, the ones after it moving up): `moved` gives each
/// account's place before, its place now. Keys of a closed account's rows are gone; keys of rows that are every
/// account's ("all/Inbox") stay.
pub fn renumber_key(key: &str, moved: &[Option<usize>]) -> Option<String> {
    let now = |account: &str| -> Option<Option<usize>> { account.parse::<usize>().ok().map(|at| moved.get(at).copied().flatten()) };
    let parts: Vec<&str> = key.split('/').collect();
    match parts.as_slice() {
        ["account", account] => Some(format!("account/{}", now(account)??)),
        ["place", account, rest] => Some(format!("place/{}/{rest}", now(account)??)),
        ["all", kind, account] => Some(format!("all/{kind}/{}", now(account)??)),
        _ => Some(key.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder's icon or a label's dot is drawn in its colour's glyph class (lifted to 3:1 on the window in the dark
    /// style by `calendar::style`), the class of the colour it had before taken off when it is rebound (LB4, from EV3d).
    #[test]
    fn a_glyph_takes_its_colours_class_and_lets_the_last_one_go() {
        crate::gtk_test::run("a_glyph_takes_its_colours_class_and_lets_the_last_one_go", || {
            let dot = gtk::Label::new(Some("●"));
            dot.add_css_class("dim-label");
            colour_glyph(&dot, Some("#273EB2"));
            let classes = |dot: &gtk::Label| dot.css_classes().iter().map(|class| class.to_string()).collect::<Vec<_>>();
            assert!(classes(&dot).contains(&"cera-glyph".to_owned()) && classes(&dot).contains(&"cera-cal-273eb2".to_owned()), "{:?}", classes(&dot));
            colour_glyph(&dot, Some("#DB60D6"));
            assert!(classes(&dot).contains(&"cera-cal-db60d6".to_owned()) && !classes(&dot).contains(&"cera-cal-273eb2".to_owned()), "{:?}", classes(&dot));
            colour_glyph(&dot, None);
            assert_eq!(classes(&dot), ["dim-label"], "a row bound to a place with no colour keeps none");
        });
    }

    fn place(id: u64, kind: Kind, name: &str, count: u64) -> Place {
        Place { id, name: name.into(), kind, color: None, count, children: Vec::new() }
    }

    fn places(inbox: u64) -> Places {
        Places {
            system: vec![place(inbox, Kind::Inbox, "Inbox", 2), place(inbox + 1, Kind::Sent, "Sent", 0)],
            folders: vec![Place { children: vec![place(inbox + 3, Kind::Folder, "2026", 0)], ..place(inbox + 2, Kind::Folder, "Receipts", 1) }],
            labels: vec![Place { color: Some("#179fd9".into()), ..place(inbox + 4, Kind::Label, "Travel", 0) }],
            ..Places::default()
        }
    }

    #[test]
    fn one_account_has_its_places_and_a_section_without_per_account_rows() {
        let entries = place_entries(&[("Jane".into(), places(1))], &[]);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Inbox", "Sent", "Jane"]);
        assert!(entries[0].children.is_empty(), "with one account, no disclosure");
        assert_eq!(entries[0].places, [(0, 1)]);
        let section = &entries[2];
        assert!(section.places.is_empty(), "a heading lists nothing");
        let inside: Vec<&str> = section.children.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(inside, ["Receipts", "Travel"], "folders, then labels");
        assert_eq!(section.children[0].children[0].name, "2026", "folders nest");
        assert!(matches!(section.children[1].mark, Mark::Dot(ref color) if color == "#179fd9"));
    }

    /// Folders are coloured as Proton's settings say, as the web app's folder icons are: none unless "Use folder
    /// colors" is on, and with "Inherit color from parent folder" a subfolder in its top folder's colour.
    #[test]
    fn folders_follow_protons_colour_settings() {
        let mut jane = places(1);
        jane.folders[0].color = Some("#8080FF".into());
        jane.folders[0].children[0].color = Some("#DB60D6".into());
        let marks = |places: &Places| {
            let tree = place_entries(&[("Jane".into(), places.clone())], &[]);
            let receipts = &tree[2].children[0];
            let colour = |mark: &Mark| if let Mark::Folder(colour) = mark { colour.clone() } else { panic!("a folder's mark") };
            (colour(&receipts.mark), colour(&receipts.children[0].mark))
        };
        assert_eq!(marks(&jane), (None, None), "off, no colour");
        jane.folder_colours.shown = true;
        assert_eq!(marks(&jane), (Some("#8080FF".into()), Some("#DB60D6".into())), "each its own");
        jane.folder_colours.inherited = true;
        assert_eq!(marks(&jane), (Some("#8080FF".into()), Some("#8080FF".into())), "the top folder's");
    }

    #[test]
    fn two_accounts_merge_and_open_to_each() {
        let entries = place_entries(&[("Jane".into(), places(1)), ("John".into(), places(100))], &[]);
        let inbox = &entries[0];
        assert_eq!(inbox.count, 4);
        assert_eq!(inbox.places, [(0, 1), (1, 100)]);
        let each: Vec<(&str, &[(usize, u64)])> =
            inbox.children.iter().map(|entry| (entry.name.as_str(), entry.places.as_slice())).collect();
        assert_eq!(each, [("Jane", &[(0, 1)][..]), ("John", &[(1, 100)][..])]);
        let keys: HashSet<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(keys.len(), entries.len(), "keys are unique");
        // Inbox ▸ John lists John's Inbox, titled so.
        let john = inbox.children[1].clone().selected();
        assert_eq!((john.title.as_str(), john.subtitle.as_deref()), ("Inbox", Some("John")));
        let all = inbox.clone().selected();
        assert_eq!((all.title.as_str(), all.subtitle.as_deref()), ("Inbox", Some("All Accounts")));
        let receipts = entries[2].children[0].clone().selected();
        assert_eq!((receipts.title.as_str(), receipts.subtitle.as_deref()), ("Receipts", Some("Jane")));
    }

    /// A row's menu by its entries' words, without the Favorites' section (its own test has that).
    fn labelled(target: &Selected) -> Vec<Vec<&'static str>> {
        sections(target, &[])
            .into_iter()
            .filter(|items| !matches!(items.as_slice(), [Item::Act(_, "favorite" | "unfavorite")]))
            .map(|items| {
                items
                    .into_iter()
                    .map(|item| match item {
                        Item::Act(label, _) => label,
                        Item::Colour => "Colour",
                    })
                    .collect()
            })
            .collect()
    }

    /// DESIGN.md, "The sidebar", "Context menus": each kind of row has its own.
    #[test]
    fn every_row_has_the_context_menu_its_kind_has() {
        let accounts = [("Jane".into(), places(1)), ("John".into(), places(100))];
        let tree = place_entries(&accounts, &[]);
        let inbox = tree[0].clone().selected();
        assert_eq!(inbox.places.len(), 2, "a merged place holds every account's");
        assert_eq!(labelled(&inbox), [["Mark All as Read"]], "the merged Inbox reads every account's");
        assert_eq!(labelled(&tree[0].children[1].clone().selected()), [["Mark All as Read"]]);
        let heading = tree[2].clone().selected();
        assert_eq!(heading.heading(), Some(0));
        assert_eq!(labelled(&heading), [["New Folder…", "New Label…"]], "a section's header makes places");
        let receipts = tree[2].children[0].clone().selected();
        assert_eq!(
            labelled(&receipts),
            [vec!["Mark All as Read"], vec!["New Subfolder…", "Rename…", "Move to Folder…", "Colour"], vec!["Delete…"]],
            "Colour is always in a folder's menu"
        );
        assert_eq!(receipts.colour_offer, ColourOffer::Off, "folder colours are off: its Colour says so");
        assert_eq!(receipts.unread, 1);
        let travel = tree[2].children[1].clone().selected();
        assert_eq!(labelled(&travel), [vec!["Mark All as Read"], vec!["Rename…", "Colour"], vec!["Delete…"]], "no subfolder in a label");
        assert_eq!(travel.colour.as_deref(), Some("#179fd9"));
        assert_eq!(travel.heading(), None);

        let mut with = places(1);
        with.system.push(place(50, Kind::Spam, "Spam", 0));
        with.system.push(place(51, Kind::Trash, "Trash", 0));
        let tree = place_entries(&[("Jane".into(), with)], &[]);
        let named = |name: &str| tree.iter().find(|entry| entry.name == name).expect(name).clone().selected();
        assert_eq!(labelled(&named("Spam")), [vec!["Mark All as Read"], vec!["Empty Spam…"]]);
        assert_eq!(labelled(&named("Trash")), [vec!["Mark All as Read"], vec!["Empty Trash…"]]);
        assert_eq!(labelled(&named("Sent")), [["Mark All as Read"]]);
    }

    /// A recolour reaches the row in place, and Colour is always offered, saying what a choice does where the colour
    /// does not show: in an account with folder colours off, that choosing turns them on; for a subfolder taking its
    /// parent's colour, whose it takes, with nothing to choose (maintainer, 2026-12-31).
    #[test]
    fn a_recolour_reaches_the_row_and_colour_is_always_offered() {
        crate::gtk_test::run("a_recolour_reaches_the_row_and_colour_is_always_offered", || {
            let with = |colour: &str, inherited: bool| {
                let mut jane = places(1);
                jane.folder_colours = cera_core::places::FolderColours { shown: true, inherited };
                jane.folders[0].color = Some(colour.into());
                jane.folders[0].children[0].color = Some("#DB60D6".into());
                jane
            };
            let offered = |jane: Places| {
                let tree = place_entries(&[("Jane".into(), jane)], &[]);
                let folder = tree[2].children[0].clone();
                let (top, sub) = (folder.clone().selected(), folder.children[0].clone().selected());
                assert!(labelled(&top)[1].contains(&"Colour") && labelled(&sub)[1].contains(&"Colour"), "always in a folder's menu");
                (top.colour_offer, sub.colour_offer)
            };
            assert_eq!(offered(with("#8080FF", false)), (ColourOffer::Shows, ColourOffer::Shows), "colours on, each its own");
            assert_eq!(offered(with("#8080FF", true)), (ColourOffer::Shows, ColourOffer::Inherited("Receipts".into())), "a subfolder that inherits says whose");
            assert_eq!(offered(places(1)), (ColourOffer::Off, ColourOffer::Off), "colours off");

            let sidebar = Sidebar::new(|_| {}, |_, _| {});
            sidebar.show(&[("Jane".to_owned(), with("#8080FF", false))]);
            let (receipts, _) = row_of(&sidebar, "place/0/3");
            let heard = Rc::new(Cell::new(0));
            let counted = Rc::clone(&heard);
            receipts.connect_local("changed", false, move |_| {
                counted.set(counted.get() + 1);
                None
            });
            sidebar.show(&[("Jane".to_owned(), with("#EC3E7C", false))]);
            assert_eq!(heard.get(), 1, "the row hears its colour change once");
            assert!(matches!(receipts.entry().mark, Mark::Folder(Some(ref colour)) if colour == "#EC3E7C"), "and draws the new colour");
        });
    }

    /// Two accounts, one with folder colours on and one with them off (the maintainer's Private and Work, 2026-12-31):
    /// each folder's menu has Colour; the first's submenu is Proton's colours, the second's the same under a line
    /// saying choosing one turns folder colours on; an inheriting subfolder's says whose colour it takes and offers none.
    #[test]
    fn both_accounts_folders_offer_colour_saying_what_it_does() {
        crate::gtk_test::run("both_accounts_folders_offer_colour_saying_what_it_does", || {
            let mut private = places(1);
            private.folder_colours = cera_core::places::FolderColours { shown: true, inherited: true };
            private.folders[0].color = Some("#8080FF".into());
            let work = places(100);
            let tree = place_entries(&[("Private".into(), private), ("Work".into(), work)], &[]);
            let folder_of = |name: &str| tree.iter().find(|entry| entry.name == name).expect(name).children[0].clone();
            let menus = Menus::new(Rc::new(|_, _| {}));
            let popover = gtk::PopoverMenu::from_model(None::<&gio::MenuModel>);
            let shown = |target: &Selected| {
                let content = menus.colours(&popover, target);
                let mut words = Vec::new();
                let mut swatches = 0;
                let mut child = content.first_child();
                while let Some(widget) = child {
                    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                        words.push(label.label().to_string());
                    }
                    if let Some(grid) = widget.downcast_ref::<gtk::Grid>() {
                        let mut button = grid.first_child();
                        while let Some(each) = button {
                            swatches += 1;
                            button = each.next_sibling();
                        }
                    }
                    child = widget.next_sibling();
                }
                (words, swatches)
            };
            let all = palette().len();
            for (account, offer) in [("Private", ColourOffer::Shows), ("Work", ColourOffer::Off)] {
                let target = folder_of(account).selected();
                assert!(labelled(&target)[1].contains(&"Colour"), "{account}'s folder offers Colour");
                assert_eq!(target.colour_offer, offer, "{account}");
            }
            assert_eq!(shown(&folder_of("Private").selected()), (Vec::new(), all), "colours on: Proton's colours");
            assert_eq!(shown(&folder_of("Work").selected()), (vec![COLOURS_OFF.to_owned()], all), "colours off: said, and still chosen");
            let inheriting = folder_of("Private").children[0].clone().selected();
            assert_eq!(shown(&inheriting), (vec![inherited_words("Receipts")], 0), "a subfolder taking its parent's says so");
        });
    }

    /// Proton's "All Sent" (its "show moved" setting) is Sent in Cera's sidebar; a closed section counts its folders'
    /// unread mail, subfolders' too, and not its labels' (a labelled message is in a folder as well).
    #[test]
    fn system_places_are_named_by_kind_and_a_section_counts_its_folders() {
        let mut jane = places(1);
        jane.system[1].name = "All Sent".into();
        jane.folders[0].children[0].count = 2;
        jane.labels[0].count = 5;
        let entries = place_entries(&[("Jane".into(), jane)], &[]);
        assert_eq!(entries[1].name, "Sent");
        assert_eq!(entries[1].clone().selected().subtitle, None, "one account: no subtitle");
        assert_eq!(entries[2].count, 3);
    }

    /// An account closing moves the ones after it up: their rows' keys follow, the closed one's go, and the ones that
    /// are every account's stay, so the sidebar finds what was selected and open again.
    #[test]
    fn keys_follow_the_accounts_that_move() {
        let moved = [None, Some(0), Some(1)];
        assert_eq!(renumber_key("account/1", &moved).as_deref(), Some("account/0"));
        assert_eq!(renumber_key("place/2/17", &moved).as_deref(), Some("place/1/17"));
        assert_eq!(renumber_key("all/Inbox/1", &moved).as_deref(), Some("all/Inbox/0"));
        assert_eq!(renumber_key("all/Inbox", &moved).as_deref(), Some("all/Inbox"));
        assert_eq!(renumber_key("account/0", &moved), None, "the closed account's section is gone");
        assert_eq!(renumber_key("place/0/9", &moved), None);
        assert_eq!(renumber_key("all/Sent/0", &moved), None);
        assert_eq!(renumber_key("account/7", &moved), None, "an account never known");
    }

    /// The keys of two accounts' rows, moved as the first closes, are the keys the sidebar makes for the second alone.
    #[test]
    fn the_keys_moved_are_the_keys_made() {
        let both = place_entries(&[("Jane".into(), places(1)), ("John".into(), places(100))], &[]);
        let alone = place_entries(&[("John".into(), places(100))], &[]);
        fn keys(entries: &[Entry], into: &mut Vec<String>) {
            for entry in entries {
                into.push(entry.key.clone());
                keys(&entry.children, into);
            }
        }
        let (mut made, mut moved) = (Vec::new(), Vec::new());
        keys(&alone, &mut made);
        let mut before = Vec::new();
        keys(&both, &mut before);
        moved.extend(before.iter().filter_map(|key| renumber_key(key, &[None, Some(0)])));
        // "all/Inbox/1" and "all/Inbox/0" are the merged rows' children, which one account has none of.
        made.sort();
        moved.retain(|key| !key.starts_with("all/") || key.matches('/').count() == 1);
        moved.sort();
        moved.dedup();
        assert_eq!(moved, made);
    }

    /// The row object of the tree's row with `key`, and its row.
    fn row_of(sidebar: &Sidebar, key: &str) -> (EntryObject, gtk::TreeListRow) {
        (0..sidebar.tree.n_items())
            .filter_map(|at| sidebar.tree.item(at).and_downcast::<gtk::TreeListRow>())
            .find_map(|row| {
                let object = row.item().and_downcast::<EntryObject>()?;
                (object.key() == key).then_some((object, row))
            })
            .unwrap_or_else(|| panic!("no row {key}"))
    }

    /// A count that changes is changed in place (F3): the rows keep their objects, so their widgets keep hover, focus
    /// and scroll; the section closed stays closed, the row selected stays selected; only the row whose line changed
    /// says so. A row that came or went changes the tree by that row; a folder that gains or loses all its subfolders
    /// is made anew, and is still found.
    #[test]
    fn a_count_changes_in_place_and_the_rows_keep_their_state() {
        crate::gtk_test::run("a_count_changes_in_place_and_the_rows_keep_their_state", || {
            let sidebar = Sidebar::new(|_| {}, |_, _| {});
            let shown = |inbox: u64, receipts: u64, labels: bool, subfolder: bool| {
                let mut jane = places(1);
                jane.system[0].count = inbox;
                jane.folders[0].count = receipts;
                if !labels {
                    jane.labels.clear();
                }
                if !subfolder {
                    jane.folders[0].children.clear();
                }
                [("Jane".to_owned(), jane)]
            };
            assert!(sidebar.show(&shown(2, 1, true, true)).is_some(), "the first place is chosen");
            sidebar.choose("place/0/3");
            let (inbox, _) = row_of(&sidebar, "all/Inbox");
            let (receipts, receipts_row) = row_of(&sidebar, "place/0/3");
            let (section, _) = row_of(&sidebar, "account/0");
            assert!(receipts_row.is_expanded(), "a folder with subfolders opens at first");
            receipts_row.set_expanded(false);
            let (inbox_changes, receipts_changes) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
            for (object, changes) in [(&inbox, &inbox_changes), (&receipts, &receipts_changes)] {
                let changes = Rc::clone(changes);
                object.connect_local("changed", false, move |_| {
                    changes.set(changes.get() + 1);
                    None
                });
            }

            sidebar.show(&shown(5, 1, true, true));
            assert_eq!(row_of(&sidebar, "all/Inbox").0, inbox, "the row keeps its object");
            assert_eq!(inbox.entry().count, 5, "its count changed in place");
            assert_eq!((inbox_changes.get(), receipts_changes.get()), (1, 0), "and only it said so");
            assert_eq!(row_of(&sidebar, "place/0/3").0, receipts);
            assert!(!row_of(&sidebar, "place/0/3").1.is_expanded(), "a row the person closed stays closed");
            assert_eq!(sidebar.current().map(|current| current.key).as_deref(), Some("place/0/3"), "the selection stays");
            assert_eq!(sidebar.selection.selected_item().and_downcast::<gtk::TreeListRow>().map(|row| row.position()), Some(receipts_row.position()));
            assert_eq!(section.entry().count, 1, "the section counts its folders");

            sidebar.show(&shown(5, 4, true, true));
            assert_eq!(section.entry().count, 4, "a section's count changes in place");
            assert_eq!(receipts.entry().count, 4);
            assert_eq!(row_of(&sidebar, "account/0").0, section);

            // A label gone: the others stay as they are.
            sidebar.show(&shown(5, 4, false, true));
            assert_eq!(row_of(&sidebar, "all/Inbox").0, inbox);
            assert_eq!(row_of(&sidebar, "place/0/3").0, receipts);
            assert_eq!(section.entry().children.len(), 1);
            assert!((0..sidebar.tree.n_items()).all(|at| row_of_at(&sidebar, at) != "place/0/5"), "the label is gone");

            // A folder with no subfolder left is made anew, still found and still selected.
            sidebar.show(&shown(5, 4, false, false));
            assert_ne!(row_of(&sidebar, "place/0/3").0, receipts, "a row that stops being a parent is made anew");
            assert_eq!(row_of(&sidebar, "all/Inbox").0, inbox);
            assert_eq!(sidebar.current().map(|current| current.key).as_deref(), Some("place/0/3"));
            assert_eq!(sidebar.selection.selected_item().and_downcast::<gtk::TreeListRow>().and_then(|row| entry_of(&row)).map(|entry| entry.key).as_deref(), Some("place/0/3"));
        });
    }

    /// The row kept at the last quit is the list the first reading opens (a folder inside a closed folder too); a folder
    /// deleted since gives the first place, the Inbox, and nothing else is chosen by the keeping.
    #[test]
    fn the_row_kept_at_the_last_quit_is_the_first_list_and_one_gone_is_the_inbox() {
        crate::gtk_test::run("the_row_kept_at_the_last_quit_is_the_first_list_and_one_gone_is_the_inbox", || {
            let accounts = [("Jane".to_owned(), places(1))];

            let sidebar = Sidebar::new(|_| {}, |_, _| {});
            sidebar.prefer("place/0/3".to_owned());
            let first = sidebar.show(&accounts).expect("the kept row's list is the one to open");
            assert_eq!(first.key, "place/0/3");
            assert_eq!(sidebar.current().map(|current| current.key).as_deref(), Some("place/0/3"));

            let sidebar = Sidebar::new(|_| {}, |_, _| {});
            sidebar.prefer("place/0/999".to_owned());
            let first = sidebar.show(&accounts).expect("the first place opens");
            assert_eq!(first.key, "all/Inbox", "a folder deleted since: the Inbox");

            // Nothing kept: as before, the first place; a later reading changes nothing it did not before.
            let sidebar = Sidebar::new(|_| {}, |_, _| {});
            assert_eq!(sidebar.show(&accounts).map(|first| first.key).as_deref(), Some("all/Inbox"));
            assert!(sidebar.show(&accounts).is_none(), "the row chosen stays chosen, and no list is opened again");
        });
    }

    /// While results show, the highlight is the search's scope (DESIGN.md, "Search"): no row for All Mailboxes, the
    /// place for a place; a click on any place chooses it, the one last chosen too, and the place chosen last is
    /// highlighted again once the results go.
    #[test]
    fn the_highlight_is_the_scope_while_results_show() {
        crate::gtk_test::run("the_highlight_is_the_scope_while_results_show", || {
            let chosen: Rc<RefCell<Vec<String>>> = Rc::default();
            let kept = Rc::clone(&chosen);
            let sidebar = Sidebar::new(move |selected| kept.borrow_mut().push(selected.key.clone()), |_, _| {});
            sidebar.show(&[("Jane".to_owned(), places(1))]);
            sidebar.choose("place/0/3");
            let highlighted = |sidebar: &Sidebar| sidebar.highlighted();
            assert_eq!(highlighted(&sidebar).as_deref(), Some("place/0/3"));
            chosen.borrow_mut().clear();

            // Every mailbox: no place is highlighted, though the last chosen is still the sidebar's own.
            sidebar.scope(None);
            assert_eq!(highlighted(&sidebar), None, "All Mailboxes highlights nothing");
            assert_eq!(sidebar.current().map(|current| current.key).as_deref(), Some("place/0/3"));
            assert!(chosen.borrow().is_empty(), "the window setting the highlight chooses nothing");

            // A click on the place last chosen narrows the search to it, though it is `current`.
            let (_, row) = row_of(&sidebar, "place/0/3");
            sidebar.selection.set_selected(row.position());
            assert_eq!(*chosen.borrow(), ["place/0/3"], "a click on the place last chosen is chosen again");
            assert_eq!(highlighted(&sidebar).as_deref(), Some("place/0/3"));

            // A place: highlighted; another click chooses that one.
            sidebar.scope(Some("all/Inbox"));
            assert_eq!(highlighted(&sidebar).as_deref(), Some("all/Inbox"), "a place highlights itself");
            let (_, receipts) = row_of(&sidebar, "place/0/3");
            sidebar.selection.set_selected(receipts.position());
            assert_eq!(*chosen.borrow(), ["place/0/3", "place/0/3"]);
            assert_eq!(sidebar.current().map(|current| current.key).as_deref(), Some("place/0/3"));

            // The results go: the place chosen last is highlighted, and a click on it is the sidebar's own again.
            sidebar.scope(None);
            sidebar.end_scope();
            assert_eq!(highlighted(&sidebar).as_deref(), Some("place/0/3"));
            let before = chosen.borrow().len();
            sidebar.selection.set_selected(receipts.position());
            assert_eq!(chosen.borrow().len(), before, "outside results, a row chosen again says nothing");
        });
    }

    fn users() -> Vec<String> {
        vec!["uJ==".to_owned(), "uK==".to_owned()]
    }

    fn pinned(keys: &[&str]) -> Favorites {
        let mut favorites = Favorites::default();
        for key in keys {
            favorites.pin(key);
        }
        favorites
    }

    /// DESIGN.md, "The sidebar", "Favorites": the heading is always drawn, with its hint while none is pinned; a Favorite
    /// is its place's row shown again (its name saying whose where that is not clear), the first nine carry their key,
    /// and one whose place is not listed is kept and not shown.
    #[test]
    fn favorites_are_a_section_above_the_places_drawn_from_the_core() {
        let accounts = [("Jane".to_owned(), places(1)), ("John".to_owned(), places(100))];
        let none = entries(&accounts, &users(), &Favorites::default());
        let heading = &none[0];
        assert_eq!((heading.part, heading.name.as_str()), (Part::FavoritesHeading, "Favourites"));
        assert!(heading.children.is_empty() && heading.places.is_empty(), "nothing pinned: a heading only");
        assert_eq!(heading.tip.as_deref(), Some(cera_core::favorites::EMPTY_TIP), "its hint while none is pinned");
        assert_eq!(none[1].name, "Inbox", "the places follow");

        let favorites = pinned(&["place:uJ==:3", "all:inbox", "all:sent:uK==", "place:uK==:999", "all:sent"]);
        let with = entries(&accounts, &users(), &favorites);
        let section = &with[0];
        assert_eq!(section.tip, None, "no hint once one is pinned");
        let rows: Vec<(&str, &str, Option<&str>, Option<&str>)> = section
            .children
            .iter()
            .map(|row| (row.key.as_str(), row.name.as_str(), row.accel.as_deref(), row.selects.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("favorite:place:uJ==:3", "Receipts · Jane", Some("<Control>1"), Some("place/0/3")),
                ("favorite:all:inbox", "Inbox", Some("<Control>2"), Some("all/Inbox")),
                ("favorite:all:sent:uK==", "Sent · John", Some("<Control>3"), Some("all/Sent/1")),
                ("favorite:all:sent", "Sent", Some("<Control>4"), Some("all/Sent")),
            ],
            "in the order pinned; the folder that is not there is kept and not shown"
        );
        assert!(section.children.iter().all(|row| row.part == Part::Favorite && row.children.is_empty()));
        let selected = section.children[1].clone().selected();
        assert_eq!((selected.key.as_str(), selected.part), ("all/Inbox", Part::Favorite), "a Favorite selects its place");
        assert_eq!(selected.pin.as_deref(), Some("all:inbox"));
        assert_eq!(selected.places, with[1].places, "and lists what the place lists");
        // Without the accounts' IDs nothing can be pinned, so none is listed.
        let unknown = entries(&accounts, &[], &favorites);
        assert_eq!(unknown[0].children.len(), 2, "only what the merged rows can name: the Inbox and Sent");
    }

    /// A Favorite's own row has Move Up and Move Down; a place's own row has Add to or Remove from Favourites.
    #[test]
    fn the_menus_follow_where_a_row_is_among_the_favorites() {
        let accounts = [("Jane".to_owned(), places(1))];
        let listed = vec!["all:inbox".to_owned(), "place:uJ==:3".to_owned()];
        let tree = entries(&accounts, &["uJ==".to_owned()], &pinned(&["all:inbox", "place:uJ==:3"]));
        let titles = |target: Selected| -> Vec<Vec<&'static str>> {
            sections(&target, &listed)
                .into_iter()
                .map(|items| items.into_iter().map(|item| match item { Item::Act(title, _) => title, Item::Colour => "Colour" }).collect())
                .collect()
        };
        let place = |key: &str| tree.iter().flat_map(|entry| std::iter::once(entry).chain(entry.children.iter())).find(|entry| entry.key == key).cloned().expect(key).selected();
        assert_eq!(titles(place("all/Sent")).last(), Some(&vec!["Add to Favourites"]));
        assert_eq!(titles(place("all/Inbox")).last(), Some(&vec!["Remove from Favourites"]), "pinned: its own row offers Remove");
        assert!(!titles(place("all/Inbox")).iter().flatten().any(|title| title.starts_with("Move ")), "but a place's row cannot be moved");
        let own = tree[0].children[0].clone().selected();
        assert_eq!(titles(own), [vec!["Mark All as Read"], vec!["Move Up", "Move Down"], vec!["Remove from Favourites"]]);
        assert!(titles(tree[0].clone().selected()).is_empty(), "the heading has no menu: nothing is made in Favorites");
    }

    /// The Favorites section in the tree: the heading first and always; a Favorite's row chosen opens its place's list
    /// and is the row highlighted; Go To's places list the place once; the first place stays the Inbox; a Favorite taken
    /// off while it is the row selected leaves the person on its place, choosing nothing again.
    #[test]
    fn a_favorite_is_chosen_as_its_place_and_leaves_the_person_on_the_place_when_taken_off() {
        crate::gtk_test::run("a_favorite_is_chosen_as_its_place_and_leaves_the_person_on_the_place_when_taken_off", || {
            let chosen: Rc<RefCell<Vec<String>>> = Rc::default();
            let kept = Rc::clone(&chosen);
            let sidebar = Sidebar::new(move |selected| kept.borrow_mut().push(selected.key.clone()), |_, _| {});
            sidebar.set_users(vec!["uJ==".to_owned()]);
            let accounts = [("Jane".to_owned(), places(1))];
            // Nothing pinned: the heading alone, above the places, the Inbox the first list.
            assert_eq!(sidebar.show(&accounts).map(|first| first.key).as_deref(), Some("all/Inbox"));
            assert_eq!(row_of_at(&sidebar, 0), "favorites", "the heading is always there");
            assert_eq!(row_of_at(&sidebar, 1), "all/Inbox");
            assert!(sidebar.favorites_listed().is_empty());

            crate::favorites::change(|favorites| favorites.pin("place:uJ==:3") && favorites.pin("all:sent"));
            assert!(sidebar.show(&accounts).is_none(), "the list open stays open");
            assert_eq!(sidebar.favorites_listed(), ["place:uJ==:3", "all:sent"]);
            assert_eq!([row_of_at(&sidebar, 1), row_of_at(&sidebar, 2), row_of_at(&sidebar, 3)], ["favorite:place:uJ==:3", "favorite:all:sent", "all/Inbox"]);
            assert_eq!(sidebar.places().iter().filter(|place| place.key == "all/Sent").count(), 1, "Go To lists a place once");
            assert_eq!(sidebar.favorite_row(1).map(|row| row.key).as_deref(), Some("place/0/3"));
            assert_eq!(sidebar.favorite_row(3).map(|row| row.key), None);

            // Ctrl+2: its row is chosen, and the list that opens is its place's.
            sidebar.choose("favorite:all:sent");
            assert_eq!(*chosen.borrow(), ["all/Sent"]);
            assert_eq!(sidebar.current_row().as_deref(), Some("favorite:all:sent"));
            assert_eq!(sidebar.current().map(|current| current.key).as_deref(), Some("all/Sent"));
            assert!(sidebar.show(&accounts).is_none(), "shown again, it stays where it is");
            assert_eq!(sidebar.current_row().as_deref(), Some("favorite:all:sent"));

            // Taken off, it is its place's row that is selected, and no list is opened again.
            crate::favorites::change(|favorites| favorites.unpin("all:sent"));
            assert!(sidebar.show(&accounts).is_none());
            assert_eq!(sidebar.current_row().as_deref(), Some("all/Sent"));
            assert_eq!(*chosen.borrow(), ["all/Sent"], "nothing chosen again");
            crate::favorites::change(|favorites| favorites.unpin("place:uJ==:3"));
        });
    }

    fn row_of_at(sidebar: &Sidebar, at: u32) -> String {
        sidebar.tree.item(at).and_downcast::<gtk::TreeListRow>().and_then(|row| entry_of(&row)).map(|entry| entry.key).unwrap_or_default()
    }
}
