//! Go To on GNOME (DESIGN.md, "Go To and the keyboard"; Vox Nubis's palette): Ctrl+K, or a letter typed in the list.
//! One flat list of mailboxes, people and commands, ranked by the shared engine (`quickpick`, copied from Vox Nubis),
//! learning what is picked for what was typed, on this device only. A leading `>` lists commands alone. The last row
//! searches mail for what was typed. With rows selected, a folder's name also offers "Move to <name>", ranked before
//! "Go to" it, and a label's "Label As <name>".
//!
//! - **The window** is an `AdwDialog`: a search entry, and a `GtkListView` under it. The focus stays in the entry; Up
//!   and Down move the selection, Return picks, Escape closes. Each row shows its kind and its key, dimly, at the end.
//! - **What it searches** is gathered as it opens, so the order holds still while it is open.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::SystemTime;

use adw::prelude::*;
use cera_core::commands::{Context, Platform, registry};
use cera_core::pickers::{LabelTarget, Target, fold_name};
use cera_core::places::Kind as PlaceKind;
use gtk::{gdk, gio, glib};
use quickpick::{Candidate, Entry, FileStore, Hit, Kind, Query, Ranker};

use crate::sidebar::Selected;

/// What the person picked.
pub enum Picked {
    /// A mailbox, by its sidebar key.
    Place(String),
    /// A command, by its name in the core's table.
    Command(String),
    /// A person: their mail is searched for.
    Person(String),
    /// Mail searched for the text typed.
    Search(String),
    /// The rows selected moved to a place, by its key in `cera_core::pickers`.
    Move(String),
    /// A label added to the rows selected, by its key.
    Label(String),
}

/// What Go To finds, gathered by the window as it opens.
pub struct Sources {
    pub places: Vec<Selected>,
    pub context: Context,
    /// Each contact's name and address, across the accounts.
    pub people: Vec<(String, String)>,
    /// Where the rows selected can be moved, and the labels they can be given; empty with no row selected.
    pub moves: Vec<Target>,
    pub labels: Vec<LabelTarget>,
}

/// One row of the list.
#[derive(Clone)]
struct Row {
    id: String,
    title: String,
    detail: Option<String>,
    /// "Mailbox", "Folder", "Label", "Person", "Command", "Search".
    kind: &'static str,
    shortcut: Option<String>,
}

/// Go To, kept for the window's life, with what it has learned.
pub struct GoTo {
    store: RefCell<Option<FileStore>>,
    /// The field of the Go To shown, while one is.
    showing: RefCell<glib::WeakRef<gtk::SearchEntry>>,
}

impl GoTo {
    pub fn new() -> Rc<Self> {
        let store = cera_linux::paths::paths().map(|paths| FileStore::open(paths.data.join("goto.json")));
        Rc::new(Self { store: RefCell::new(store), showing: RefCell::default() })
    }

    /// Opens over `parent` with `text` typed, finding in `sources`; `picked` is told what the person chose. While one
    /// is open, `text` is added to its field instead: letters typed quickly in the list before its field has the
    /// focus go there, not to a second Go To.
    pub fn open(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>, sources: Sources, text: &str, picked: impl Fn(Picked) + 'static) {
        if let Some(field) = self.showing.borrow().upgrade() {
            let mut at = field.text().chars().count() as i32;
            field.insert_text(text, &mut at);
            field.set_position(-1);
            return;
        }
        let candidates = Rc::new(candidates(&sources));
        let kinds: Rc<Vec<(String, &'static str)>> = Rc::new(kinds(&sources));
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::builder().model(&store).autoselect(true).build();
        let list = gtk::ListView::builder().model(&selection).factory(&factory()).single_click_activate(true).build();
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label("Results")]);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let entry = gtk::SearchEntry::builder()
            .placeholder_text("Go to a mailbox, a person or a command")
            .hexpand(true)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label("Go To")]);
        let bar = gtk::Box::builder().margin_start(12).margin_end(12).margin_top(12).margin_bottom(6).build();
        bar.append(&entry);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&bar);
        toolbar.set_content(Some(&scrolled));
        let dialog = adw::Dialog::builder()
            .title("Go To")
            .content_width(560)
            .content_height(440)
            .child(&toolbar)
            .build();

        let picked = Rc::new(picked);
        let fill = {
            let (this, store, candidates, kinds, list, selection) =
                (Rc::clone(self), store.clone(), Rc::clone(&candidates), Rc::clone(&kinds), list.clone(), selection.clone());
            move |text: &str| {
                let rows = this.rows(text, &candidates, &kinds);
                let objects: Vec<glib::BoxedAnyObject> = rows.into_iter().map(glib::BoxedAnyObject::new).collect();
                store.splice(0, store.n_items(), &objects);
                // The first row is what Return picks, shown selected from the start.
                if store.n_items() > 0 {
                    selection.set_selected(0);
                    if list.is_mapped() {
                        list.scroll_to(0, gtk::ListScrollFlags::NONE, None);
                    }
                }
            }
        };
        let choose = {
            let (this, store, entry, dialog, picked) = (Rc::clone(self), store.clone(), entry.clone(), dialog.clone(), Rc::clone(&picked));
            move |at: u32| {
                let Some(row) = store.item(at).and_downcast::<glib::BoxedAnyObject>().map(|row| row.borrow::<Row>().clone())
                else {
                    return;
                };
                let typed = entry.text().to_string();
                this.learn(&row.id, &typed);
                dialog.close();
                let choice = match row.id.split_once(':') {
                    Some(("place", key)) => Picked::Place(key.to_owned()),
                    Some(("cmd", name)) => Picked::Command(name.to_owned()),
                    Some(("person", address)) => Picked::Person(address.to_owned()),
                    Some(("move", key)) => Picked::Move(key.to_owned()),
                    Some(("label", key)) => Picked::Label(key.to_owned()),
                    _ => Picked::Search(typed.trim().to_owned()),
                };
                picked(choice);
            }
        };
        {
            let fill = fill.clone();
            entry.connect_search_changed(move |entry| fill(&entry.text()));
        }
        {
            let (choose, selection) = (choose.clone(), selection.clone());
            entry.connect_activate(move |_| choose(selection.selected()));
        }
        {
            let choose = choose.clone();
            list.connect_activate(move |_, at| choose(at));
        }
        // The arrows move the selection while the focus stays in the entry.
        let keys = gtk::EventControllerKey::new();
        {
            let (selection, list) = (selection.clone(), list.clone());
            keys.connect_key_pressed(move |_, key, _, _| {
                let count = selection.n_items();
                if count == 0 {
                    return glib::Propagation::Proceed;
                }
                let at = selection.selected().min(count - 1);
                let next = match key {
                    gdk::Key::Down => (at + 1).min(count - 1),
                    gdk::Key::Up => at.saturating_sub(1),
                    gdk::Key::Page_Down => (at + 8).min(count - 1),
                    gdk::Key::Page_Up => at.saturating_sub(8),
                    _ => return glib::Propagation::Proceed,
                };
                list.scroll_to(next, gtk::ListScrollFlags::SELECT, None);
                glib::Propagation::Stop
            });
        }
        entry.add_controller(keys);
        fill("");
        // Escape is the field's own (stop-search): it closes Go To.
        {
            let dialog = dialog.clone();
            entry.connect_stop_search(move |_| {
                dialog.close();
            });
        }
        self.showing.replace(entry.downgrade());
        {
            let this = Rc::clone(self);
            dialog.connect_closed(move |_| {
                this.showing.replace(glib::WeakRef::new());
            });
        }
        dialog.present(Some(parent));
        // The dialog focuses its field once it has opened, which selects the field's text: a letter typed in the list
        // goes in after that, before anything typed since, the caret after it, so the next letter adds to it. Should
        // the dialog not focus the field, it is focused here a moment later.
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
            if !done.get()
                && let Some(entry) = field.upgrade()
            {
                entry.grab_focus();
                put();
            }
        });
    }

    /// The rows for `text`: what was used most lately before anything is typed; else the ranked hits and, last, the
    /// search for the text.
    fn rows(&self, text: &str, candidates: &[Candidate], kinds: &[(String, &'static str)]) -> Vec<Row> {
        let query = Query::parse(text);
        let store_guard = self.store.borrow();
        let empty = quickpick::Store::new();
        let store = store_guard.as_ref().map_or(&empty, FileStore::store);
        let ranker = Ranker::new(store, SystemTime::now());
        let hits: Vec<Hit> = if query.is_empty() {
            let places: Vec<Candidate> =
                candidates.iter().filter(|candidate| candidate.entry.kind == Kind::Place).cloned().collect();
            ranker.initial(&places, 12)
        } else {
            ranker.rank(&query, candidates)
        };
        let kind_of = |id: &str| kinds.iter().find(|(known, _)| known == id).map_or("Command", |(_, kind)| kind);
        let mut rows: Vec<Row> = hits
            .into_iter()
            .map(|hit| Row {
                id: hit.entry.id.clone(),
                title: hit.entry.title.clone(),
                detail: hit.entry.detail.clone(),
                kind: kind_of(&hit.entry.id),
                shortcut: hit.entry.shortcut.clone(),
            })
            .collect();
        let words = text.trim();
        if !words.is_empty() && !query.commands_only {
            rows.push(Row {
                id: "search:".to_owned(),
                title: format!("Search Mail for “{words}”"),
                detail: None,
                kind: "Search",
                shortcut: None,
            });
        }
        rows
    }

    fn learn(&self, id: &str, typed: &str) {
        let mut store = self.store.borrow_mut();
        let Some(store) = store.as_mut() else { return };
        let key = Query::parse(typed).key();
        let now = SystemTime::now();
        store.change(|learned| {
            if key.is_empty() { learned.used(id, now) } else { learned.picked(id, &key, now) }
        });
        if let Err(error) = store.save() {
            glib::g_warning!("cera", "Go To could not keep what it learned: {error}");
        }
    }
}

/// Everything Go To finds, folded once. With rows selected, "Move to Receipts" and "Label As Travel" match the
/// place's name as its title would, and the mailbox of that name ranks a tier lower, so the move comes first (DESIGN.md,
/// "Go To and the keyboard").
fn candidates(sources: &Sources) -> Vec<Candidate> {
    // Archive, Move to Trash and Move to Spam are commands of their own, with their keys.
    let moves: Vec<&Target> = sources
        .moves
        .iter()
        .filter(|target| !matches!(target.kind, PlaceKind::Archive | PlaceKind::Trash | PlaceKind::Spam))
        .collect();
    let twins: Vec<String> = moves
        .iter()
        .map(|target| fold_name(&target.name))
        .chain(sources.labels.iter().map(|target| fold_name(&target.name)))
        .collect();
    let places = sources.places.iter().map(|place| {
        let entry = Entry::new(format!("place:{}", place.key), Kind::Place, place.title.clone());
        let entry = if twins.contains(&fold_name(&place.title)) { entry.rank_offset(1) } else { entry };
        match &place.subtitle {
            Some(whose) => entry.detail(whose.clone()).terms([whose.clone()]),
            None => entry,
        }
    });
    let people = sources.people.iter().map(|(name, address)| {
        let title = if name.trim().is_empty() { address.clone() } else { name.clone() };
        Entry::new(format!("person:{address}"), Kind::Place, title).detail(address.clone()).aliases([address.clone()])
    });
    let moves = moves.iter().map(|target| {
        let entry = Entry::new(format!("move:{}", target.key), Kind::Command, format!("Move to {}", target.name)).other_title(target.name.clone());
        match target.within.is_empty() {
            true => entry,
            false => entry.detail(format!("in {}", target.within.join(" ▸ "))),
        }
    });
    let labels = sources.labels.iter().map(|target| {
        Entry::new(format!("label:{}", target.key), Kind::Command, format!("Label As {}", target.name)).other_title(target.name.clone())
    });
    let commands = registry(Platform::Linux).applicable(&sources.context).cloned().collect::<Vec<_>>();
    places.chain(people).chain(moves).chain(labels).chain(commands).map(Candidate::new).collect()
}

/// Each place's and person's kind as a row says it.
fn kinds(sources: &Sources) -> Vec<(String, &'static str)> {
    let places = sources.places.iter().map(|place| {
        let kind = match place.kind {
            Some(PlaceKind::Folder) => "Folder",
            Some(PlaceKind::Label) => "Label",
            _ => "Mailbox",
        };
        (format!("place:{}", place.key), kind)
    });
    let people = sources.people.iter().map(|(_, address)| (format!("person:{address}"), "Person"));
    places.chain(people).collect()
}

/// A row: the title (with its detail under it), then the kind and the key, dimly.
fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let detail = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        detail.add_css_class("dimmed");
        detail.add_css_class("caption");
        let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        texts.append(&title);
        texts.append(&detail);
        let kind = gtk::Label::new(None);
        kind.add_css_class("dimmed");
        kind.add_css_class("caption");
        let key = gtk::Label::new(None);
        key.add_css_class("dimmed");
        key.add_css_class("caption");
        let row = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        row.append(&texts);
        row.append(&kind);
        row.append(&key);
        item.set_child(Some(&row));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(object), Some(child)) = (item.item().and_downcast::<glib::BoxedAnyObject>(), item.child()) else { return };
        let row = object.borrow::<Row>().clone();
        let texts = child.first_child();
        let title = texts.as_ref().and_then(gtk::Widget::first_child).and_downcast::<gtk::Label>();
        let detail = title.as_ref().and_then(|title| title.next_sibling()).and_downcast::<gtk::Label>();
        let kind = texts.as_ref().and_then(gtk::Widget::next_sibling).and_downcast::<gtk::Label>();
        let key = kind.as_ref().and_then(|kind| kind.next_sibling()).and_downcast::<gtk::Label>();
        let (Some(title), Some(detail), Some(kind), Some(key)) = (title, detail, kind, key) else { return };
        title.set_label(&row.title);
        detail.set_label(row.detail.as_deref().unwrap_or_default());
        detail.set_visible(row.detail.is_some());
        kind.set_label(row.kind);
        let shortcut = row.shortcut.as_deref().and_then(gtk::accelerator_parse).map(|(key, mods)| gtk::accelerator_get_label(key, mods));
        key.set_label(shortcut.as_deref().unwrap_or_default());
        key.set_visible(shortcut.is_some());
        let spoken = [Some(row.title.as_str()), row.detail.as_deref(), Some(row.kind), shortcut.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
        child.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    });
    factory
}
