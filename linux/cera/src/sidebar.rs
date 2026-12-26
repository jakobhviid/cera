//! The Mail window's sidebar (DESIGN.md, "The sidebar"): the system places merged across accounts, each opening to
//! one row per account when there are two or more, then a section per account with its folders (nested) and labels,
//! each with its unread count. A `GtkListView` over a tree, styled as GNOME's navigation sidebars; built again from
//! the core's places whenever they change, keeping what was open and what was selected.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::places::{Kind, Place, Places, merged};
use gtk::{gio, glib};

/// What a selected row lists: one place in each of one or more accounts, merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    /// The row's key, by which it is found again after the sidebar is built anew.
    pub key: String,
    pub title: String,
    /// Each account's place: the account's place in the accounts given to [`Sidebar::show`], and the place's ID.
    pub places: Vec<(usize, u64)>,
    /// The place's rows name who the mail went to, not who sent it (Sent, Drafts, Scheduled; DESIGN.md, "The list").
    pub recipients: bool,
}

/// A row's mark before its name.
#[derive(Clone, Debug)]
enum Mark {
    Icon(&'static str),
    /// A dot in a label's colour (`#rrggbb`).
    Dot(String),
    None,
}

/// One row of the tree.
#[derive(Clone, Debug)]
struct Entry {
    key: String,
    name: String,
    mark: Mark,
    /// The unread count shown; none for a heading or a place with nothing to count.
    count: u64,
    /// What it lists when selected; none for a heading.
    places: Vec<(usize, u64)>,
    /// Its rows name recipients ([`Selected::recipients`]).
    recipients: bool,
    children: Vec<Entry>,
    /// Open when first shown.
    open_at_first: bool,
}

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
}

impl Sidebar {
    /// An empty sidebar; `chosen` is called with each row the person selects.
    pub fn new(chosen: impl Fn(&Selected) + 'static) -> Self {
        let root = gio::ListStore::new::<glib::BoxedAnyObject>();
        let tree = gtk::TreeListModel::new(root.clone(), false, false, |item| {
            let entry = item.downcast_ref::<glib::BoxedAnyObject>()?.borrow::<Entry>().clone();
            if entry.children.is_empty() {
                return None;
            }
            let children = gio::ListStore::new::<glib::BoxedAnyObject>();
            for child in entry.children {
                children.append(&glib::BoxedAnyObject::new(child));
            }
            Some(children.upcast())
        });
        let selection = gtk::SingleSelection::builder().model(&tree).autoselect(false).build();
        let list = gtk::ListView::builder().model(&selection).factory(&factory()).build();
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label("Mailboxes")]);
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
        };
        let shared = this.clone();
        this.selection.connect_selected_item_notify(move |selection| {
            if shared.building.get() {
                return;
            }
            let Some(entry) = entry_at(selection, selection.selected()) else { return };
            if entry.places.is_empty() || shared.current.borrow().as_deref() == Some(entry.key.as_str()) {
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

    /// Shows the accounts' places (named as given), keeping what was open and selected; selects the first place when
    /// nothing was, or the row selected is gone, and says which.
    pub fn show(&self, accounts: &[(String, Places)]) -> Option<Selected> {
        let entries = entries(accounts);
        let open = self.open_keys();
        self.building.set(true);
        let items: Vec<glib::BoxedAnyObject> = entries.into_iter().map(glib::BoxedAnyObject::new).collect();
        self.root.splice(0, self.root.n_items(), &items);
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
        let current = self.current.borrow().clone();
        let found = current.as_deref().and_then(|key| self.find(key));
        let chosen = match found {
            Some(at) => {
                self.selection.set_selected(at);
                None
            }
            None => self.first_place(),
        };
        self.building.set(false);
        if let Some(chosen) = &chosen {
            self.current.replace(Some(chosen.key.clone()));
        }
        chosen
    }

    /// Selects the first row that lists something, and gives it.
    fn first_place(&self) -> Option<Selected> {
        (0..self.tree.n_items()).find_map(|at| {
            let entry = entry_at(&self.selection, at)?;
            if entry.places.is_empty() {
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
    fn selected(self) -> Selected {
        Selected { key: self.key, title: self.name, places: self.places, recipients: self.recipients }
    }
}

fn entry_of(row: &gtk::TreeListRow) -> Option<Entry> {
    Some(row.item()?.downcast::<glib::BoxedAnyObject>().ok()?.borrow::<Entry>().clone())
}

fn entry_at(selection: &gtk::SingleSelection, at: u32) -> Option<Entry> {
    entry_of(&selection.item(at)?.downcast::<gtk::TreeListRow>().ok()?)
}

/// The tree for the accounts' places.
fn entries(accounts: &[(String, Places)]) -> Vec<Entry> {
    let several = accounts.len() > 1;
    let all: Vec<&Places> = accounts.iter().map(|(_, places)| places).collect();
    let mut entries: Vec<Entry> = merged(&all)
        .into_iter()
        .map(|place| {
            let key = format!("all/{:?}", place.kind);
            let recipients = matches!(place.kind, Kind::Sent | Kind::Drafts | Kind::Scheduled | Kind::Outbox);
            let children = if several {
                place
                    .each
                    .iter()
                    .map(|each| Entry {
                        key: format!("{key}/{}", each.account),
                        name: accounts[each.account].0.clone(),
                        mark: Mark::Icon(icon(place.kind)),
                        count: each.count,
                        places: vec![(each.account, each.id)],
                        recipients,
                        children: Vec::new(),
                        open_at_first: false,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            Entry {
                name: place.name,
                mark: Mark::Icon(icon(place.kind)),
                count: place.count,
                places: place.each.iter().map(|each| (each.account, each.id)).collect(),
                recipients,
                children,
                open_at_first: false,
                key,
            }
        })
        .collect();
    for (account, (name, places)) in accounts.iter().enumerate() {
        let mut children: Vec<Entry> = places.folders.iter().map(|folder| place_entry(account, folder)).collect();
        children.extend(places.labels.iter().map(|label| place_entry(account, label)));
        entries.push(Entry {
            key: format!("account/{account}"),
            name: name.clone(),
            mark: Mark::None,
            count: 0,
            places: Vec::new(),
            recipients: false,
            children,
            open_at_first: true,
        });
    }
    entries
}

/// One of an account's folders (with the folders in it) or labels.
fn place_entry(account: usize, place: &Place) -> Entry {
    let mark = match (place.kind, &place.color) {
        (Kind::Label, Some(color)) => Mark::Dot(color.clone()),
        _ => Mark::Icon("folder-symbolic"),
    };
    Entry {
        key: format!("place/{account}/{}", place.id),
        name: place.name.clone(),
        mark,
        count: place.count,
        places: vec![(account, place.id)],
        recipients: false,
        children: place.children.iter().map(|child| place_entry(account, child)).collect(),
        open_at_first: true,
    }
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
        Kind::Archive => "package-x-generic-symbolic",
        Kind::Spam => "mail-mark-junk-symbolic",
        Kind::Trash => "user-trash-symbolic",
        Kind::AllMail => "mail-read-symbolic",
        Kind::OtherSystem | Kind::Folder | Kind::Label => "folder-symbolic",
    }
}

/// A row: the expander, the mark, the name and the count; a heading's name in the heading style.
fn factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let icon = gtk::Image::new();
        let dot = gtk::Label::builder().width_request(16).build();
        let name = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let count = gtk::Label::new(None);
        count.add_css_class("dim-label");
        count.add_css_class("numeric");
        let line = gtk::Box::builder().spacing(12).margin_top(3).margin_bottom(3).build();
        line.append(&icon);
        line.append(&dot);
        line.append(&name);
        line.append(&count);
        let expander = gtk::TreeExpander::builder().child(&line).indent_for_icon(true).build();
        item.set_child(Some(&expander));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(row) = item.item().and_downcast::<gtk::TreeListRow>() else { return };
        let Some(expander) = item.child().and_downcast::<gtk::TreeExpander>() else { return };
        let Some(entry) = entry_of(&row) else { return };
        expander.set_list_row(Some(&row));
        let Some(line) = expander.child() else { return };
        let (Some(icon), Some(dot), Some(name), Some(count)) = parts(&line) else { return };
        match &entry.mark {
            Mark::Icon(named) => {
                icon.set_icon_name(Some(named));
                icon.set_visible(true);
                dot.set_visible(false);
            }
            Mark::Dot(color) => {
                dot.set_markup(&format!("<span foreground=\"{}\">●</span>", glib::markup_escape_text(color)));
                dot.set_visible(true);
                icon.set_visible(false);
            }
            Mark::None => {
                icon.set_visible(false);
                dot.set_visible(false);
            }
        }
        name.set_label(&entry.name);
        let heading = entry.places.is_empty();
        if heading {
            name.add_css_class("heading");
        } else {
            name.remove_css_class("heading");
        }
        count.set_label(&entry.count.to_string());
        count.set_visible(entry.count > 0);
        item.set_selectable(!heading);
        item.set_activatable(!heading);
        let label = if entry.count > 0 { format!("{}, {} unread", entry.name, entry.count) } else { entry.name.clone() };
        expander.update_property(&[gtk::accessible::Property::Label(&label)]);
    });
    factory
}

type Parts = (Option<gtk::Image>, Option<gtk::Label>, Option<gtk::Label>, Option<gtk::Label>);

/// A row's widgets, found again by their place in its line.
fn parts(line: &gtk::Widget) -> Parts {
    let icon = line.first_child();
    let dot = icon.as_ref().and_then(gtk::Widget::next_sibling);
    let name = dot.as_ref().and_then(gtk::Widget::next_sibling);
    let count = name.as_ref().and_then(gtk::Widget::next_sibling);
    (icon.and_downcast(), dot.and_downcast(), name.and_downcast(), count.and_downcast())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(id: u64, kind: Kind, name: &str, count: u64) -> Place {
        Place { id, name: name.into(), kind, color: None, count, children: Vec::new() }
    }

    fn places(inbox: u64) -> Places {
        Places {
            system: vec![place(inbox, Kind::Inbox, "Inbox", 2), place(inbox + 1, Kind::Sent, "Sent", 0)],
            folders: vec![Place { children: vec![place(inbox + 3, Kind::Folder, "2026", 0)], ..place(inbox + 2, Kind::Folder, "Receipts", 1) }],
            labels: vec![Place { color: Some("#179fd9".into()), ..place(inbox + 4, Kind::Label, "Travel", 0) }],
        }
    }

    #[test]
    fn one_account_has_its_places_and_a_section_without_per_account_rows() {
        let entries = entries(&[("Jane".into(), places(1))]);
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

    #[test]
    fn two_accounts_merge_and_open_to_each() {
        let entries = entries(&[("Jane".into(), places(1)), ("John".into(), places(100))]);
        let inbox = &entries[0];
        assert_eq!(inbox.count, 4);
        assert_eq!(inbox.places, [(0, 1), (1, 100)]);
        let each: Vec<(&str, &[(usize, u64)])> =
            inbox.children.iter().map(|entry| (entry.name.as_str(), entry.places.as_slice())).collect();
        assert_eq!(each, [("Jane", &[(0, 1)][..]), ("John", &[(1, 100)][..])]);
        let keys: HashSet<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(keys.len(), entries.len(), "keys are unique");
    }
}
