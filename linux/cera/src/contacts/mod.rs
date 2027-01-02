//! The Contacts window (DESIGN.md, "The Contacts window"): `AdwOverlaySplitView` around `AdwNavigationSplitView`, the
//! groups beside the list and the card (no sidebar with one account and no groups, as GNOME Contacts has two panes),
//! every open account's contacts merged. What is not GTK is the core's: the merged list, its order and letter headings,
//! the search (`cera_core::contacts`), the commands (`cera_core::contacts_commands`) and Go To's rows
//! (`cera_core::goto`). The window reads the store only and reads it again when an account's contacts change
//! (`OpenAccount::watch_contacts`), so a contact made at Proton shows within a poll; looking at the list asks Proton
//! nothing (ARCHITECTURE.md, "Contacts"). Editing (`edit.rs`: Edit, New Contact, Delete, groups and Undo) is made
//! through the core, which writes Proton's cards and keeps the store current at once, so the list shows a change as
//! it is made.

mod card;
mod drops;
mod edit;
mod export;
mod form;
mod goto;
mod groups;
mod import;
mod keys;
mod line;
mod merging;
mod only_in;
pub(crate) mod photo;
mod share;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::contacts::sidebar;
use cera_core::contacts::{Book, CardRead, ContactCard, ContactFields, ContactGroupRow, ContactRow, Entry, Order, Source, Standing, Style};
use cera_core::core::{Account, OpenAccount};
use gtk::{gdk, gio, glib};

use crate::goto::{GoTo, Learned};
use crate::model::{Model, label};
use crate::search_toggle::{self, SearchToggle};
use crate::tasks;

/// A context menu of the core's (`cera_core::contacts::window`): each group a section, each entry the window's action
/// of its command's name.
fn menu_of(groups: &[Vec<cera_core::contacts::window::Item>]) -> gio::Menu {
    let menu = gio::Menu::new();
    for group in groups {
        let section = gio::Menu::new();
        for item in group {
            section.append(Some(item.title), Some(&format!("win.{}", item.command)));
        }
        menu.append_section(None, &section);
    }
    menu
}

/// The card read, if it is the one read for `key` (the account and the contact).
fn card_for<'a>(read: Option<&'a (String, CardRead)>, key: &str) -> Option<&'a CardRead> {
    read.filter(|(kept, _)| kept == key).map(|(_, read)| read)
}

/// How long a selection rests before a card the store lacks is fetched: arrowing down the list passes contacts, and
/// each one passed would otherwise ask Proton for its card (the cache rule, ARCHITECTURE.md, "Using the SDK").
const SETTLE: std::time::Duration = cera_core::contacts::Reads::SETTLE;

/// The Contacts window's areas, in the order Tab goes through them (`areas`): the groups (0), the list and the card.
const CARD_AREA: usize = 2;

/// When a card the store lacks is fetched for the contact a read is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fetch {
    /// Once the selection has rested: the person is moving through the list.
    Settled,
    /// At once: the person asked for this contact (Show Contact, Edit Contact from another window).
    Now,
    /// Never: the contact is shown as it was when Cera last quit, from what the store holds (`restore_place`), and the
    /// card is asked for only when the person selects the contact themself.
    Never,
}

/// The groups of the contact's account, which of them its addresses are in, whether the plan has groups, and the
/// contact's encryption: all from the store.
async fn extras_of(open: &OpenAccount, id: u64) -> card::Extras {
    open.card_extras(id).await
}

/// What a contact's row in the list holds: the contact, how the list calls it, and where it sits.
#[derive(Clone)]
struct Item {
    entry: Entry,
    title: String,
    subtitle: String,
    heading: String,
    /// Its place in the list, and its heading's place among the headings.
    index: u32,
    section: u32,
}

impl Item {
    /// Whether the row would be drawn the same: what the list shows of it, not where it sits.
    fn same_row(&self, other: &Item) -> bool {
        self.entry == other.entry && self.title == other.title && self.subtitle == other.subtitle && self.heading == other.heading
    }
}

/// The part of `old` that `new` replaces: where it starts, how many items go and how many come, by what the two
/// share at their ends. A list that changes by a contact or two splices that and nothing else, so the rows between
/// keep their objects, their pictures and the view's place.
fn changed_span<T: PartialEq>(old: &[T], new: &[T]) -> (usize, usize, usize) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    (start, old.len() - start - end, new.len() - start - end)
}

/// One line of the groups sidebar, without what changes while the line stays (a group's count of members).
#[derive(Clone, Debug, PartialEq, Eq)]
enum SideLine {
    All,
    Heading(String),
    /// An account's heading when there are several: contacts of another account dropped on it are copied there.
    AccountHeading { text: String, user_id: String },
    Note(&'static str),
    Group { key: String, name: String, color: String },
    /// "New Group…" under a paid account's groups, by the account.
    NewGroup(String),
    /// "Only in Work (3)": a follower's own contacts, while copies are on.
    OnlyIn { key: String, text: String },
    /// The dim line at the foot while copies are on ("Copied to Work"), which opens Preferences, Sync.
    Copies(String),
}

/// What the sidebar was built from, and the parts of it that change in place.
#[derive(Default)]
struct Sidebar {
    lines: Vec<SideLine>,
    /// Each group's count label and row, by the row's name.
    counts: HashMap<String, gtk::Label>,
    rows: HashMap<String, gtk::ListBoxRow>,
}

/// What the list shows: every contact, or one group's.
#[derive(Clone, Default)]
enum Filter {
    #[default]
    All,
    Group { user_id: String, id: String, members: HashSet<u64> },
    /// A follower's own contacts, while copies are on ("Only in Work").
    Only { user_id: String },
}

/// One account's contacts and groups as the window holds them.
#[derive(Clone)]
struct Held {
    account: Account,
    open: Arc<OpenAccount>,
    rows: Vec<ContactRow>,
    groups: Vec<ContactGroupRow>,
    /// The plan allows contact groups (Proton's web app: a paid Mail plan).
    paid: bool,
    /// The main account this one holds copies of while that one is open beside it: the window then looks like one
    /// account, and this one's `rows` are its own contacts alone, shown apart (`cera_core::contacts::sidebar`).
    follows: Option<String>,
    /// Its first copy is under way (the foot says "Copying to Work…").
    copying: bool,
    /// The account's own addresses, as Proton compares them: a contact holding one is My Card.
    own: Vec<String>,
}

/// The contact the window follows across the store's changes: the one selected, by Proton's ID as well as the local
/// one. The local ID is the store's own, and Proton's refresh stores every contact again under another (R7): only
/// Proton's ID says whether the contact moved or was deleted elsewhere (`OpenAccount::contact_standing`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Followed {
    user_id: String,
    id: u64,
    remote_id: String,
}

impl Followed {
    fn key(&self) -> String {
        format!("{}/{}", self.user_id, self.id)
    }
}

/// What the window selects once it has read the contacts (Go To's Show Contact before the first read is done).
#[derive(Clone)]
enum Pending {
    Address(String),
    Key(String),
    /// Edit Contact: the card of this address, or of this key, in edit mode.
    EditAddress(String),
    EditKey(String),
    /// Add to Existing Contact…: the card of this key, as a form with this address as one more email.
    AddAddress { key: String, address: String },
    /// Add to Contacts…: a new contact with this name and address, and what the person's signature said where it was
    /// opened from their message.
    New { name: String, address: String, user_id: Option<String>, found: Option<Box<ContactFields>> },
}

pub struct Inner {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::OverlaySplitView,
    nav: adw::NavigationSplitView,
    list_page: adw::NavigationPage,
    card_page: adw::NavigationPage,
    title: adw::WindowTitle,
    toggle: gtk::ToggleButton,
    /// The list header's own main menu, which stands in for the sidebar's while there is no sidebar
    /// (one account and no groups).
    list_header: adw::HeaderBar,
    /// The main menu's button, in the groups' header while they are in sight, else at the end of the list's header.
    menu: gtk::MenuButton,
    search: gtk::SearchEntry,
    /// The list header's search button and the revealer of the field under it, made with the list's parts (`build`).
    search_toggle: std::cell::OnceCell<SearchToggle>,
    stack: gtk::Stack,
    store: gio::ListStore,
    /// The sorters on the items' place and section, told when a kept item's place moves.
    sorters: [gtk::CustomSorter; 2],
    /// The objects in the store, by `Entry::key`, kept across reads so a row that did not change keeps its object.
    objects: RefCell<HashMap<String, glib::BoxedAnyObject>>,
    /// The avatar and row each contact's picture was last put in, by `Entry::key`: a row that did not change is not
    /// bound again, so when the store changes (the contacts' fill kept a picture) its picture is asked again here.
    bound: RefCell<HashMap<String, Bound>>,
    sidebar: RefCell<Sidebar>,
    selection: gtk::MultiSelection,
    view: gtk::ListView,
    groups: gtk::ListBox,
    card: card::Card,
    model: RefCell<Option<Rc<Model>>>,
    held: RefCell<Vec<Held>>,
    /// Every contact of every account, in the accounts' order, before the filter and the search.
    entries: RefCell<Book>,
    order: Cell<Order>,
    style: Cell<Style>,
    filter: RefCell<Filter>,
    /// The contact selected, by `Entry::key`, when exactly one is, and the card read for it.
    selected: RefCell<Option<String>>,
    /// Every contact selected (the one selected, or several), by `Entry::key`.
    chosen: RefCell<Vec<String>>,
    /// The card read, with the key of the contact it was read for: two accounts number their contacts alike, so the
    /// ID alone is not a key (`card_for`).
    read_card: RefCell<Option<(String, CardRead)>>,
    /// The groups of the card's account, and which the contact is in, as drawn.
    card_groups: RefCell<card::Extras>,
    /// Recent Mail and Upcoming Events with the contact shown (by `Entry::key`), as last read from the stores
    /// (`cera_core::person_lists`); none until read.
    card_lists: RefCell<Option<(String, cera_core::person_lists::Lists)>>,
    /// The contact selected, as the store follows it (see [`Followed`]).
    followed: RefCell<Option<Followed>>,
    /// The name of the contact that was shown and has been deleted elsewhere: the card page says so, with the way back,
    /// until the person selects something else.
    gone: RefCell<Option<String>>,
    /// The contact form and what it is for, while the card is being edited or a contact made.
    form: Rc<form::Form>,
    editing: RefCell<Option<edit::Editing>>,
    /// What Ctrl+Z takes back, the newest last, and the toast that offers it.
    undos: RefCell<Vec<edit::Kept>>,
    undo_toast: RefCell<Option<adw::Toast>>,
    /// Says the account is offline (`line.rs`), and the look, every few seconds and asking nothing, that tells.
    line_banner: crate::states::NoticeBanner,
    /// "Possible duplicates" atop All Contacts, with Review… (`merging.rs`).
    duplicates_banner: adw::Banner,
    /// Above "Only in Work": what it is and Bring In and Delete… for the contacts selected (`only_in.rs`).
    only_in: only_in::Bar,
    line_check: RefCell<Option<glib::SourceId>>,
    was_offline: Cell<bool>,
    /// The header bar's buttons of the card, which editing turns around.
    buttons: edit::Buttons,
    /// "Updating…" in the list's header, while a Refresh asks Proton (`crate::refresh`).
    updating: crate::states::Updating,
    pending: RefCell<Option<Pending>>,
    /// Where the window was at the last quit, to be put back once the contacts are first read; none after, and then the
    /// window keeps its place for the next start (`keep_place`).
    restoring: RefCell<Option<cera_core::windows::ContactsPlace>>,
    /// The next card read is opened in edit mode (Edit Contact from another window).
    edit_next: Cell<bool>,
    /// The address Add to Existing Contact… puts in the form Edit opens as the card is read (with `edit_next`).
    add_next: RefCell<Option<String>>,
    /// The store is being filled by the window, not the person.
    quiet: Cell<bool>,
    /// Tab and Shift+Tab between the groups, the list and the card (`areas`); the list has the focus once, as the window opens.
    areas: crate::areas::Areas,
    started: Cell<bool>,
    /// The window itself is showing or hiding the groups (a fold, the groups appearing), which is not the person's choice.
    placing: Cell<bool>,
    /// Counts the card reads, so an older one's answer is dropped.
    /// Which read of the card is the latest (`Reads`): an answer or a fetch of an older one is dropped.
    reads: cera_core::contacts::Reads,
    watching: RefCell<Vec<tokio::task::AbortHandle>>,
    ring_pending: Cell<bool>,
    /// The accounts whose stores rang since the list was last read: only they are read again.
    rung: RefCell<HashSet<String>>,
    has_sidebar: Cell<bool>,
    /// The groups show at first, until the person chooses (`cera_core::contacts::sidebar::starts_open`, D-0076).
    sidebar_first: Cell<bool>,
    goto: Rc<GoTo>,
    learned: Rc<Learned>,
}

/// The window; cloning it shares what it shows.
#[derive(Clone)]
pub struct ContactsWindow(Rc<Inner>);

thread_local! {
    /// The Contacts window while it is open, for Show Contact from the other windows.
    static OPEN: RefCell<Option<ContactsWindow>> = const { RefCell::new(None) };
    /// The pictures the store gave, by contact: kept across reads, so a row shows its picture at once and never goes
    /// back to initials while it is looked at again.
    static PHOTOS: RefCell<HashMap<String, Photo>> = RefCell::default();
}

/// The avatar a contact's picture was put in, and its row.
type Bound = (glib::WeakRef<adw::Avatar>, glib::WeakRef<gtk::Box>);

/// A contact's picture as the store gave it.
struct Photo {
    bytes: Option<Vec<u8>>,
    texture: Option<gdk::Texture>,
    /// Asked of the store since the contacts were last read; a stale one is shown and checked in the same moment.
    fresh: bool,
}

/// Contacts being dragged out of the list, while the drag lasts: what a drop in Cera's own windows reads, so it knows
/// whom it was given rather than parsing the drag's text (`docs/design/drag-and-drop.md`: internal drags carry IDs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dragged {
    /// The account whose contacts they are, when they are all of one.
    pub user_id: Option<String>,
    /// The contacts, by `Entry::key`.
    pub keys: Vec<String>,
    /// Each contact's name and first address (those with none are left out).
    pub people: Vec<(String, String)>,
}

thread_local! {
    static DRAGGED: RefCell<Option<Dragged>> = const { RefCell::new(None) };
}

/// The contacts being dragged out of the Contacts window's list, if a drag of them is under way.
pub fn dragged() -> Option<Dragged> {
    DRAGGED.with(|dragged| dragged.borrow().clone())
}

pub(crate) fn set_dragged(dragged: Option<Dragged>) {
    DRAGGED.with(|kept| kept.replace(dragged));
}

/// The Contacts window, while one is open.
pub fn open_window() -> Option<ContactsWindow> {
    OPEN.with(|open| open.borrow().clone())
}

/// Opens the Contacts window at the contact with `address`, as Show Contact does from every window.
pub fn show_address(address: &str) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("contacts", None);
    }
    if let Some(window) = open_window() {
        window.show_address(address);
    }
}

/// Opens the Contacts window with the contact with `address` in edit mode (Edit Contact from every window).
pub fn edit_address(address: &str) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("contacts", None);
    }
    if let Some(window) = open_window() {
        window.select_when_read(Pending::EditAddress(address.to_owned()));
    }
}

/// Opens the Contacts window with the contact `key` as a form with `address` added as one more email (Add to Existing
/// Contact…), for the person to save as any edit: one change of a contact, as the form's Save is for any.
pub fn add_address_to(key: &str, address: &str) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("contacts", None);
    }
    if let Some(window) = open_window() {
        window.add_address_to(key, address);
    }
}

/// Opens the Contacts window with a new contact filled with `name` and `address` (Add to Contacts…), made in the account
/// `user_id` unless the person chooses another.
pub fn add_person(name: &str, address: &str, user_id: Option<&str>) {
    add_person_found(name, address, user_id, None);
}

/// Add to Contacts… from a message: the new contact's form filled with what the sender's signature said (`found`,
/// from `cera_core::contacts::signature_details`) as well, a line above the fields saying so, for the person to check
/// before anything is saved.
pub fn add_person_found(name: &str, address: &str, user_id: Option<&str>, found: Option<ContactFields>) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("contacts", None);
    }
    if let Some(window) = open_window() {
        window.select_when_read(Pending::New {
            name: name.to_owned(),
            address: address.to_owned(),
            user_id: user_id.map(str::to_owned),
            found: found.map(Box::new),
        });
    }
}

impl ContactsWindow {
    /// The window's widget name, by which a test finds it.
    pub const NAME: &str = "cera-contacts";

    pub fn new(app: &adw::Application) -> Self {
        let toasts = adw::ToastOverlay::new();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Cera Contacts")
            .width_request(360)
            .height_request(294)
            .content(&toasts)
            .build();
        window.set_widget_name(Self::NAME);
        // Its own app in the dock and the window switcher (`dock`).
        crate::dock::group(&window, crate::dock::Own::Contacts);
        // The size it had and maximized if it was; kept again as it changes (`cera_core::windows`).
        crate::window_state::restore(&window, cera_core::windows::Kind::Contacts);
        crate::window_state::follow(&window, cera_core::windows::Kind::Contacts);
        let restored = crate::window_state::get().inside().contacts.clone();
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let item = |object: &glib::Object| object.downcast_ref::<glib::BoxedAnyObject>().map(|boxed| boxed.borrow::<Item>().clone());
        let by_index = gtk::CustomSorter::new(move |a, b| match (item(a), item(b)) {
            (Some(a), Some(b)) => a.index.cmp(&b.index).into(),
            _ => gtk::Ordering::Equal,
        });
        let by_section = gtk::CustomSorter::new(move |a, b| match (item(a), item(b)) {
            (Some(a), Some(b)) => a.section.cmp(&b.section).into(),
            _ => gtk::Ordering::Equal,
        });
        let sorted = gtk::SortListModel::new(Some(store.clone()), Some(by_index.clone()));
        sorted.set_section_sorter(Some(&by_section));
        let selection = gtk::MultiSelection::new(Some(sorted.clone()));
        let view = gtk::ListView::builder().model(&selection).css_classes(["navigation-sidebar"]).single_click_activate(false).build();
        view.update_property(&[gtk::accessible::Property::Label("Contacts")]);
        let this = Self(Rc::new(Inner {
            window,
            toasts,
            split: adw::OverlaySplitView::builder().min_sidebar_width(200.0).max_sidebar_width(280.0).show_sidebar(false).build(),
            nav: adw::NavigationSplitView::builder().build(),
            list_page: adw::NavigationPage::builder().title("Contacts").tag("list").build(),
            card_page: adw::NavigationPage::builder().title("Contact").tag("card").build(),
            title: adw::WindowTitle::new("Contacts", ""),
            toggle: gtk::ToggleButton::builder()
                .icon_name("sidebar-show-symbolic")
                .tooltip_text(crate::tooltips::contacts("sidebar", "Show Sidebar"))
                .visible(false)
                .build(),
            list_header: adw::HeaderBar::new(),
            menu: Self::main_menu(),
            search: gtk::SearchEntry::builder().placeholder_text("Search contacts").hexpand(true).build(),
            search_toggle: std::cell::OnceCell::new(),
            stack: gtk::Stack::new(),
            store,
            sorters: [by_index, by_section],
            objects: RefCell::default(),
            bound: RefCell::default(),
            sidebar: RefCell::default(),
            selection,
            view,
            groups: gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build(),
            card: card::Card::new(),
            model: RefCell::default(),
            held: RefCell::default(),
            entries: RefCell::default(),
            order: Cell::new(Order::FirstName),
            style: Cell::new(Style::FirstLast),
            // The group the list was filtered to at the last quit; the first read finds it (a group that is gone, or of an
            // account that is not open, is All Contacts).
            filter: RefCell::new(restored.as_ref().and_then(|place| place.group.as_ref()).map_or(Filter::All, |group| Filter::Group {
                user_id: group.account.clone(),
                id: group.id.clone(),
                members: HashSet::new(),
            })),
            selected: RefCell::default(),
            chosen: RefCell::default(),
            read_card: RefCell::default(),
            card_groups: RefCell::default(),
            card_lists: RefCell::default(),
            followed: RefCell::default(),
            gone: RefCell::default(),
            form: form::Form::new(),
            editing: RefCell::default(),
            undos: RefCell::default(),
            undo_toast: RefCell::default(),
            line_banner: line::banner(),
            duplicates_banner: adw::Banner::builder().button_label("Review…").action_name("win.look-for-duplicates").build(),
            only_in: only_in::Bar::new(),
            line_check: RefCell::default(),
            was_offline: Cell::new(false),
            buttons: edit::Buttons::new(),
            updating: crate::states::Updating::new(),
            pending: RefCell::default(),
            restoring: RefCell::new(restored),
            edit_next: Cell::new(false),
            add_next: RefCell::new(None),
            quiet: Cell::new(false),
            areas: crate::areas::Areas::new(),
            started: Cell::new(false),
            placing: Cell::new(false),
            reads: cera_core::contacts::Reads::default(),
            watching: RefCell::default(),
            ring_pending: Cell::new(false),
            rung: RefCell::default(),
            has_sidebar: Cell::new(false),
            sidebar_first: Cell::new(true),
            goto: GoTo::new(),
            learned: Learned::open("goto.json"),
        }));
        this.build();
        this.add_actions(app);
        OPEN.with(|open| open.replace(Some(this.clone())));
        {
            let this = this.clone();
            this.0.window.clone().connect_close_request(move |_| {
                this.stop_following();
                OPEN.with(|open| open.replace(None));
                glib::Propagation::Proceed
            });
        }
        this
    }

    fn inner(&self) -> &Inner {
        &self.0
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.0.window
    }

    pub fn present(&self) {
        self.0.window.present();
    }

    pub fn toast(&self, text: &str) {
        self.inner().toasts.add_toast(adw::Toast::new(text));
    }

    /// Shows `toast`, one with a button.
    pub fn add_toast(&self, toast: &adw::Toast) {
        self.inner().toasts.add_toast(toast.clone());
    }

    /// The window's parts: the groups, the list with its search field, the card, and the breakpoints.
    fn build(&self) {
        let inner = self.inner();

        // The groups, as the sidebar of an overlay split view.
        // The header above the sidebar, as Mail's and Calendar's: no title, the main menu at its end.
        // The search button's two places: the start of this header, the window's top left, and the start of the list's
        // header while the groups are hidden or there are none.
        let slots = crate::search_toggle::Slots::new();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.set_show_title(false);
        sidebar_header.pack_start(&slots.sidebar);
        sidebar_header.pack_end(&slots.sidebar_end);
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(&gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&inner.groups).build()));
        inner.split.set_sidebar(Some(&sidebar_toolbar));
        {
            let this = self.clone();
            inner.groups.connect_row_selected(move |_, row| {
                if this.inner().quiet.get() {
                    return;
                }
                if let Some(row) = row {
                    this.choose_filter(&row.widget_name());
                }
            });
            inner.split.bind_property("show-sidebar", &inner.toggle, "active").bidirectional().sync_create().build();
            // The groups shown or hidden by the person (the toggle, F9, Go To) are kept for the next start; the window's
            // own placing of them, and the overlay of a narrow window, are not.
            let this = self.clone();
            inner.split.connect_show_sidebar_notify(move |split| {
                let inner = this.inner();
                if !inner.placing.get() && inner.has_sidebar.get() && !split.is_collapsed() {
                    crate::window_state::keep_sidebar(cera_core::windows::Kind::Contacts, split.shows_sidebar());
                }
            });
        }

        // The list: a header with the sidebar toggle, Add and the title, the search field, and the contacts.
        // With no sidebar the list's header also holds the main menu (`loaded`).
        let list_header = &inner.list_header;
        list_header.pack_start(&slots.next);
        list_header.pack_start(&inner.buttons.new);
        list_header.set_title_widget(Some(&inner.title));
        list_header.pack_end(&slots.next_end);
        list_header.pack_end(inner.updating.widget());
        crate::refresh::show_in(&inner.updating);
        self.place_chrome();
        let list_toolbar = adw::ToolbarView::new();
        list_toolbar.add_top_bar(list_header);
        // The search button at the list header's end, the field sliding in under the header over the list (DESIGN.md,
        // "Search").
        let search_bar = gtk::Box::builder().margin_start(6).margin_end(6).margin_bottom(6).build();
        search_bar.append(&inner.search);
        let toggle = SearchToggle::new(&crate::tooltips::contacts("find-contacts", "Find Contacts"), &search_bar, slots);
        toggle.pair_with(&inner.toggle);
        list_toolbar.add_top_bar(toggle.revealer());
        {
            let this = self.clone();
            toggle.connect_changed(move |shown| {
                let inner = this.inner();
                if shown {
                    search_toggle::focus(&inner.search);
                } else {
                    // Hidden by the button or by Escape: the search is over, and the focus, if the field had it, goes
                    // back to the list.
                    let had = inner.search.has_focus() || inner.search.delegate().is_some_and(|text| text.has_focus());
                    if !inner.search.text().is_empty() {
                        inner.search.set_text("");
                    }
                    if had {
                        this.focus_list();
                    }
                }
            });
        }
        toggle.follow_menu(&inner.menu, false);
        let _ = inner.search_toggle.set(toggle);
        {
            let this = self.clone();
            inner.split.connect_show_sidebar_notify(move |_| this.place_search_button());
            let this = self.clone();
            inner.split.connect_collapsed_notify(move |_| this.place_search_button());
        }
        self.place_search_button();
        list_toolbar.add_top_bar(inner.line_banner.widget());
        list_toolbar.add_top_bar(&inner.duplicates_banner);
        list_toolbar.add_top_bar(inner.only_in.widget());
        {
            let this = self.clone();
            inner.only_in.connect(move |act| this.only_in_act(act));
        }
        {
            let weak = Rc::downgrade(&self.0);
            inner.line_banner.follow(move || {
                weak.upgrade()
                    .and_then(|inner| inner.model.borrow().as_ref().map(|model| model.open_accounts().into_iter().map(|(_, open)| open).collect()))
                    .unwrap_or_default()
            });
        }
        let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&inner.view).build();
        let empty = crate::states::page("system-users-symbolic", "No Contacts", None);
        crate::states::with_button(&empty, "New Contact…", "win.new-contact");
        inner.stack.add_named(&scrolled, Some("list"));
        inner.stack.add_named(&empty, Some("empty"));
        inner.stack.add_named(&crate::states::waiting("Opening…"), Some("waiting"));
        inner.stack.set_visible_child_name("waiting");
        list_toolbar.set_content(Some(&inner.stack));
        inner.list_page.set_child(Some(&list_toolbar));
        inner.nav.set_sidebar(Some(&inner.list_page));
        self.build_list();
        {
            let this = self.clone();
            inner.search.connect_search_changed(move |_| this.refresh());
            let this = self.clone();
            inner.search.connect_activate(move |_| this.focus_list());
            let this = self.clone();
            inner.search.connect_stop_search(move |_| {
                if let Some(toggle) = this.inner().search_toggle.get() {
                    toggle.hide();
                }
            });
            let keys = gtk::EventControllerKey::new();
            let this = self.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Down {
                    this.focus_list();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            inner.search.add_controller(keys);
        }

        // The card.
        let card_header = inner.buttons.header.clone();
        card_header.set_show_title(false);
        // A person's actions in the one list's order and titles (`cera_core::one_list::person_actions`), Show Contact
        // left out since the card is shown; then what is done with the card itself.
        let card_menu = gio::Menu::new();
        card_menu.append(Some("Show Mail"), Some("win.show-mail-with"));
        card_menu.append(Some("New Message"), Some("win.new-message-to"));
        card_menu.append(Some("Edit Contact"), Some("win.edit-contact"));
        card_menu.append(Some("New Event With…"), Some("win.new-event-with"));
        card_menu.append(Some("Copy Address"), Some("win.copy-address"));
        let sharing = gio::Menu::new();
        sharing.append(Some("Share as QR Code…"), Some("win.share-contact"));
        sharing.append(Some("Export…"), Some("win.export-contacts"));
        card_menu.append_section(None, &sharing);
        let change = gio::Menu::new();
        change.append(Some("Delete…"), Some("win.delete-contacts"));
        card_menu.append_section(None, &change);
        inner.buttons.menu.set_menu_model(Some(&card_menu));
        card_header.pack_end(&inner.buttons.menu);
        card_header.pack_end(&inner.buttons.edit);
        card_header.pack_end(&inner.buttons.save);
        card_header.pack_start(&inner.buttons.cancel);
        let card_toolbar = adw::ToolbarView::new();
        card_toolbar.add_top_bar(&card_header);
        card_toolbar.set_content(Some(inner.card.widget()));
        inner.card_page.set_child(Some(&card_toolbar));
        inner.nav.set_content(Some(&inner.card_page));
        inner.card.show_none("");
        self.add_form_keys();
        self.add_drops();
        // Ctrl+Z is the window's only while no text field has the focus.
        let focus = gtk::EventControllerFocus::new();
        let this = self.clone();
        focus.connect_enter(move |_| this.update_commands());
        let this = self.clone();
        focus.connect_leave(move |_| this.update_commands());
        inner.search.add_controller(focus);

        // A window made narrow shows the list, not the groups laid over it; the toggle brings them back.
        let this = self.clone();
        inner.split.connect_collapsed_notify(move |split| {
            let inner = this.inner();
            if split.is_collapsed() {
                this.place_sidebar(false);
            } else if inner.has_sidebar.get() {
                this.place_sidebar_as_kept();
            }
        });

        // The list's edge is the person's to drag, as Mail's is, and kept per window.
        inner.split.set_content(Some(&crate::divider::install(&inner.nav, cera_core::windows::Kind::Contacts)));
        inner.toasts.set_child(Some(&inner.split));
        self.set_areas();

        // Narrow: the groups over the list at most 860sp, one pane at a time at most 560sp (DESIGN.md).
        for (condition, target) in [("max-width: 860sp", "split"), ("max-width: 560sp", "nav")] {
            let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::parse(condition).expect("a condition"));
            match target {
                "split" => breakpoint.add_setter(&inner.split, "collapsed", Some(&true.to_value())),
                // Only the last breakpoint that holds applies, so the narrower one folds both.
                _ => {
                    breakpoint.add_setter(&inner.split, "collapsed", Some(&true.to_value()));
                    breakpoint.add_setter(&inner.nav, "collapsed", Some(&true.to_value()));
                }
            }
            inner.window.add_breakpoint(breakpoint);
        }
    }

    /// Tab's areas: the groups, the list and the card, each in sight only while it shows.
    fn set_areas(&self) {
        let inner = self.inner();
        let groups = {
            let (shown, held, enter) = (inner.groups.clone(), inner.groups.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.is_mapped()),
                holds: Box::new(move |focus| focus == held.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&held)),
                enter: Box::new(move || {
                    let groups = &enter.inner().groups;
                    let row = groups.selected_row().or_else(|| groups.row_at_index(0));
                    row.is_some_and(|row| row.grab_focus())
                }),
            }
        };
        let list = {
            let (shown, held, enter) = (self.clone(), self.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.inner().view.is_mapped()),
                holds: Box::new(move |focus| {
                    let view = &held.inner().view;
                    focus == view.upcast_ref::<gtk::Widget>() || focus.is_ancestor(view)
                }),
                enter: Box::new(move || {
                    let inner = enter.inner();
                    let selected = inner.selection.selection();
                    crate::areas::focus_list(&inner.view, (!selected.is_empty()).then(|| selected.minimum()))
                }),
            }
        };
        let card = {
            let (shown, held, enter) = (self.clone(), self.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.inner().card.widget().is_mapped()),
                holds: Box::new(move |focus| {
                    let card = held.inner().card.widget().clone();
                    focus == card.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&card)
                }),
                enter: Box::new(move || enter.inner().card.enter()),
            }
        };
        inner.areas.set(vec![groups, list, card]);
        inner.areas.install(&inner.window);
    }

    /// The list's rows and headings, drawn from the items.
    fn build_list(&self) {
        let inner = self.inner();
        let factory = gtk::SignalListItemFactory::new();
        {
            let this = self.clone();
            factory.connect_setup(move |_, object| {
                let Some(list_item) = object.downcast_ref::<gtk::ListItem>() else { return };
                let avatar = adw::Avatar::builder().size(36).show_initials(true).build();
                let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
                let subtitle = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "dimmed"]).build();
                let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).hexpand(true).build();
                // The account's label as a short dim one at the end of the name's line, as Mail's rows have it, with two
                // accounts or more and not bound: never a line of its own (D-0072).
                title.set_hexpand(true);
                let whose = gtk::Label::builder().xalign(1.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(14).css_classes(["caption", "dimmed"]).build();
                let top = gtk::Box::builder().spacing(6).build();
                top.append(&title);
                top.append(&whose);
                text.append(&top);
                text.append(&subtitle);
                let row = gtk::Box::builder().spacing(12).margin_top(4).margin_bottom(4).margin_start(6).margin_end(6).build();
                row.append(&avatar);
                row.append(&text);
                // A right click selects the row and opens its menu.
                let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
                let (menu_of, weak) = (this.clone(), row.downgrade());
                click.connect_pressed(move |_, _, x, y| {
                    let Some(row) = weak.upgrade() else { return };
                    menu_of.row_menu(&row, x, y);
                });
                row.add_controller(click);
                this.row_drag(&row);
                list_item.set_child(Some(&row));
            });
        }
        {
            let this = self.clone();
            factory.connect_bind(move |_, object| {
                let Some(list_item) = object.downcast_ref::<gtk::ListItem>() else { return };
                let (Some(boxed), Some(row)) = (list_item.item().and_downcast::<glib::BoxedAnyObject>(), list_item.child().and_downcast::<gtk::Box>()) else {
                    return;
                };
                let item = boxed.borrow::<Item>().clone();
                let (Some(avatar), Some(text)) =
                    (row.first_child().and_downcast::<adw::Avatar>(), row.first_child().and_then(|avatar| avatar.next_sibling()).and_downcast::<gtk::Box>())
                else {
                    return;
                };
                let (Some(top), Some(subtitle)) = (text.first_child().and_downcast::<gtk::Box>(), text.last_child().and_downcast::<gtk::Label>()) else { return };
                let (Some(title), Some(whose)) = (top.first_child().and_downcast::<gtk::Label>(), top.last_child().and_downcast::<gtk::Label>()) else { return };
                whose.set_label(item.entry.whose.as_deref().unwrap_or_default());
                whose.set_visible(item.entry.whose.is_some());
                whose.set_tooltip_text(item.entry.whose.as_deref());
                title.set_label(&item.title);
                subtitle.set_label(&item.subtitle);
                subtitle.set_visible(!item.subtitle.is_empty());
                avatar.set_text(Some(&cera_core::initials::avatar_name(&item.entry.title(Style::FirstLast))));
                // The row is reused as the list scrolls: a picture is put in only while it still shows this contact.
                row.set_widget_name(&item.entry.key());
                this.show_photo(&avatar, &row, &item.entry);
            });
        }
        inner.view.set_factory(Some(&factory));
        let headers = gtk::SignalListItemFactory::new();
        headers.connect_setup(|_, object| {
            if let Some(header) = object.downcast_ref::<gtk::ListHeader>() {
                header.set_child(Some(&gtk::Label::builder().xalign(0.0).css_classes(["heading", "dimmed"]).margin_top(10).margin_bottom(2).margin_start(12).build()));
            }
        });
        headers.connect_bind(|_, object| {
            let Some(header) = object.downcast_ref::<gtk::ListHeader>() else { return };
            let (Some(boxed), Some(label)) = (header.item().and_downcast::<glib::BoxedAnyObject>(), header.child().and_downcast::<gtk::Label>()) else {
                return;
            };
            label.set_label(&boxed.borrow::<Item>().heading);
        });
        inner.view.set_header_factory(Some(&headers));
        {
            let this = self.clone();
            inner.selection.connect_selection_changed(move |_, _, _| {
                if !this.inner().quiet.get() {
                    this.selection_changed(true);
                }
            });
            let this = self.clone();
            inner.view.connect_activate(move |_, _| {
                this.selection_changed(true);
                // Return goes into the card, once it shows.
                this.inner().areas.enter(CARD_AREA);
            });
            // Delete is the list's, so it never deletes from a field.
            let delete = gtk::ShortcutController::new();
            delete.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string("Delete"), Some(gtk::NamedAction::new("win.delete-contacts"))));
            inner.view.add_controller(delete);
            // A letter typed in the list opens Go To with it, as Mail's list does.
            let keys = gtk::EventControllerKey::new();
            let this = self.clone();
            keys.connect_key_pressed(move |_, key, _, modifiers| {
                let held = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK;
                match key.to_unicode() {
                    Some(letter) if letter.is_alphanumeric() && !modifiers.intersects(held) => {
                        this.go_to(&letter.to_string());
                        glib::Propagation::Stop
                    }
                    _ => glib::Propagation::Proceed,
                }
            });
            inner.view.add_controller(keys);
        }
    }

    /// The search button and the groups' toggle, a pair, stay at the window's top left: at the start of the groups' header
    /// while the groups are in sight (a folded window's overlay too), else at the start of the list's header.
    fn place_search_button(&self) {
        let inner = self.inner();
        if let Some(toggle) = inner.search_toggle.get() {
            toggle.set_in_sidebar(inner.has_sidebar.get() && inner.split.shows_sidebar());
        }
    }

    /// Shows or hides the groups as the window decides, which is not the person's choice and is not kept.
    fn place_sidebar(&self, shown: bool) {
        let inner = self.inner();
        inner.placing.set(true);
        inner.split.set_show_sidebar(shown);
        inner.placing.set(false);
    }

    /// Shows the groups, or hides them, as the person last left them (`windows.json`), until then as the window opens (collapsed with one account or bound ones).
    fn place_sidebar_as_kept(&self) {
        self.place_sidebar(crate::window_state::get().layout(cera_core::windows::Kind::Contacts).sidebar_or(self.inner().sidebar_first.get()));
    }

    /// The list header keeps the window title (DESIGN.md, "The Contacts window"); the main menu is where the groups
    /// are (`place_search_button`).
    fn place_chrome(&self) {
        let inner = self.inner();
        let title: &gtk::Widget = inner.title.upcast_ref();
        inner.list_header.set_title_widget(Some(title));
    }

    /// The main menu: the windows, how the list is ordered and written, About.
    fn main_menu() -> gtk::MenuButton {
        let menu = gio::Menu::new();
        let windows = gio::Menu::new();
        windows.append(Some("Mail"), Some("app.mail"));
        windows.append(Some("Calendar"), Some("app.calendar"));
        menu.append_section(None, &windows);
        let finding = gio::Menu::new();
        finding.append(Some("Search Mail"), Some("win.search-messages"));
        menu.append_section(None, &finding);
        let groups = gio::Menu::new();
        groups.append(Some("New Group…"), Some("win.new-group"));
        groups.append(Some("Look for Duplicates…"), Some("win.look-for-duplicates"));
        menu.append_section(None, &groups);
        let files = gio::Menu::new();
        files.append(Some("New Contact from Clipboard"), Some("win.new-contact-from-clipboard"));
        files.append(Some("Import Contacts…"), Some("win.import-contacts"));
        files.append(Some("Export Contacts…"), Some("win.export-contacts"));
        menu.append_section(None, &files);
        let order = gio::Menu::new();
        for (title, name) in [("Sort by First Name", "first"), ("Sort by Surname", "surname")] {
            let item = gio::MenuItem::new(Some(title), None);
            item.set_action_and_target_value(Some("win.sort"), Some(&name.to_variant()));
            order.append_item(&item);
        }
        menu.append_section(None, &order);
        let style = gio::Menu::new();
        for (title, name) in [("Write Names as First Last", "first-last"), ("Write Names as Last, First", "last-first")] {
            let item = gio::MenuItem::new(Some(title), None);
            item.set_action_and_target_value(Some("win.name-style"), Some(&name.to_variant()));
            style.append_item(&item);
        }
        menu.append_section(None, &style);
        let about = gio::Menu::new();
        about.append(Some("Refresh"), Some("app.refresh"));
        about.append(Some("Preferences…"), Some("app.preferences"));
        about.append(Some("Keyboard Shortcuts"), Some("win.show-shortcuts"));
        about.append(Some("About Cera"), Some("win.about"));
        about.append(Some("Quit Cera"), Some("app.quit"));
        menu.append_section(None, &about);
        gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).primary(true).tooltip_text("Main Menu").build()
    }

    /// The window's actions and their keys, from the core's table (`cera_core::contacts_commands`).
    fn add_actions(&self, app: &adw::Application) {
        let inner = self.inner();
        let plain = |name: &str, run: fn(&ContactsWindow)| {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            inner.window.add_action(&action);
        };
        plain("new-message-to", |this| this.write_to(None));
        plain("show-mail-with", |this| this.show_mail(None));
        plain("copy-address", |this| this.copy_address(None));
        plain("new-event-with", |this| this.new_event_with(None));
        plain("search-messages", |this| crate::message_mode::open(this.window()));
        plain("find-contacts", |this| {
            let inner = this.inner();
            if let Some(toggle) = inner.search_toggle.get() {
                toggle.show();
            }
            search_toggle::focus(&inner.search);
        });
        plain("new-contact", |this| this.begin_new(None, None, None));
        plain("edit-contact", |this| this.begin_edit());
        plain("delete-contacts", |this| this.delete_chosen());
        plain("import-contacts", |this| this.import_dialog());
        plain("export-contacts", |this| this.export_chosen());
        plain("share-contact", |this| this.share_chosen());
        plain("new-contact-from-clipboard", |this| this.new_contact_from_clipboard());
        self.add_group_actions();
        plain("undo", |this| this.undo());
        plain("save-contact", |this| this.save_contact());
        plain("cancel-edit", |this| this.cancel_edit());
        plain("sort-first-name", |this| this.set_order(Order::FirstName));
        plain("sort-surname", |this| this.set_order(Order::Surname));
        plain("names-first-last", |this| this.set_style(Style::FirstLast));
        plain("names-last-first", |this| this.set_style(Style::LastFirst));
        plain("sidebar", |this| {
            let split = &this.inner().split;
            if this.inner().has_sidebar.get() {
                split.set_show_sidebar(!split.shows_sidebar());
            }
        });
        plain("about", |this| crate::mail_window::about(this.window()));
        plain("show-shortcuts", |this| {
            crate::shortcuts::show(this.window(), cera_core::shortcuts::Window::Contacts);
        });
        plain("go-to", |this| {
            if this.inner().goto.is_open() {
                this.inner().goto.close();
            } else {
                this.go_to("");
            }
        });
        // The menu's choices, which turn with the commands.
        for (name, initial, set) in [
            ("sort", "first", (|this: &ContactsWindow, to: &str| this.set_order(if to == "surname" { Order::Surname } else { Order::FirstName })) as fn(&ContactsWindow, &str)),
            ("name-style", "first-last", |this, to| this.set_style(if to == "last-first" { Style::LastFirst } else { Style::FirstLast })),
        ] {
            let action = gio::SimpleAction::new_stateful(name, Some(glib::VariantTy::STRING), &initial.to_variant());
            let this = self.clone();
            action.connect_activate(move |_, target| {
                if let Some(to) = target.and_then(|target| target.get::<String>()) {
                    set(&this, &to);
                }
            });
            inner.window.add_action(&action);
        }
        self.enable_card_actions(false);
        crate::keys::bind(app);
    }

    fn enable_card_actions(&self, on: bool) {
        for name in ["new-message-to", "show-mail-with", "new-event-with", "copy-address"] {
            if let Some(action) = self.inner().window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        }
        self.update_commands();
    }

    fn set_state(&self, name: &str, to: &str) {
        if let Some(action) = self.inner().window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
            action.set_state(&to.to_variant());
        }
    }

    fn set_order(&self, order: Order) {
        self.inner().order.set(order);
        self.set_state("sort", if order == Order::Surname { "surname" } else { "first" });
        self.refresh();
    }

    fn set_style(&self, style: Style) {
        self.inner().style.set(style);
        self.set_state("name-style", if style == Style::LastFirst { "last-first" } else { "first-last" });
        self.refresh();
    }

    /// Shows the contacts of `model`'s open accounts, read from the store, and follows them.
    pub fn show(&self, model: Rc<Model>) {
        self.inner().model.replace(Some(Rc::clone(&model)));
        if model.open_accounts().is_empty() {
            self.clear();
            crate::application::ready(crate::application::Opens::Contacts, false);
            return;
        }
        self.stop_following();
        for (_, open) in model.open_accounts() {
            self.watch(open);
        }
        self.watch_line();
        // The lists under the card follow the mail and the events in the stores too (never a fetch).
        let weak = Rc::downgrade(&self.0);
        let lists = crate::person_lists::follow(crate::person_lists::accounts(&model), move || {
            let Some(inner) = weak.upgrade() else { return false };
            let this = ContactsWindow(inner);
            let selected = this.inner().selected.borrow().clone();
            if let Some(entry) = selected.and_then(|key| this.entry(&key)) {
                this.read_lists(&entry);
            }
            true
        });
        self.inner().watching.borrow_mut().push(lists);
        self.read();
    }

    /// No account is open: nothing of a signed-out account stays on screen (its list, its card, what was selected,
    /// what Ctrl+Z would take back), its stores are no longer watched, and a form for it says so and cannot save.
    fn clear(&self) {
        let inner = self.inner();
        self.stop_following();
        self.say_line(false);
        inner.held.replace(Vec::new());
        inner.entries.replace(Book::default());
        inner.objects.replace(HashMap::new());
        inner.chosen.replace(Vec::new());
        inner.selected.replace(None);
        inner.read_card.replace(None);
        inner.card_groups.replace(card::Extras::default());
        inner.undos.replace(Vec::new());
        inner.filter.replace(Filter::All);
        inner.quiet.set(true);
        inner.store.remove_all();
        inner.quiet.set(false);
        inner.title.set_title("Contacts");
        inner.title.set_subtitle("");
        self.enable_card_actions(false);
        self.update_groups();
        if let Some(old) = inner.stack.child_by_name("accounts") {
            inner.stack.remove(&old);
        }
        let page = crate::states::page("system-users-symbolic", "No Accounts", Some("Sign in to a Proton account from the Mail window."));
        inner.stack.add_named(&page, Some("accounts"));
        inner.stack.set_visible_child_name("accounts");
        if self.is_editing() {
            self.form_changed(true);
        } else {
            inner.card.show_none("");
        }
        self.update_commands();
    }

    /// Whether the window has shown what the core has, and with an account open: its contacts listed
    /// (`application::when_open`).
    pub fn shown(&self) -> Option<bool> {
        let inner = self.inner();
        let model = inner.model.borrow();
        let model = model.as_ref()?;
        if !inner.held.borrow().is_empty() {
            Some(true)
        } else if model.open_accounts().is_empty() {
            Some(false)
        } else {
            None
        }
    }

    /// Reads every account's contacts and groups from the store (no request to Proton), then lists them.
    fn read(&self) {
        self.read_rung(None);
    }

    /// Reads from the store (no request to Proton) the contacts and groups of the accounts in `rung`, or of every
    /// account, the others kept as last read; the accounts at once, each its own store (review-contacts-robustness.md,
    /// step 10). The list is folded and sorted here, off the window's thread, then listed.
    fn read_rung(&self, rung: Option<HashSet<String>>) {
        let Some(model) = self.inner().model.borrow().clone() else { return };
        let accounts = model.open_accounts();
        let this = self.clone();
        let group = match &*self.inner().filter.borrow() {
            Filter::Group { user_id, id, .. } => Some((user_id.clone(), id.clone())),
            Filter::All | Filter::Only { .. } => None,
        };
        let follow = self.inner().followed.borrow().clone();
        let mut kept: HashMap<String, (Vec<ContactRow>, Vec<ContactGroupRow>, bool)> = match &rung {
            Some(_) => self.inner().held.borrow().iter().map(|held| (held.account.user_id.clone(), (held.rows.clone(), held.groups.clone(), held.paid))).collect(),
            None => HashMap::new(),
        };
        tasks::run(
            async move {
                let reads = accounts.into_iter().map(|(account, open)| {
                    let again = rung.as_ref().is_none_or(|rung| rung.contains(&account.user_id));
                    let kept = kept.remove(&account.user_id).filter(|_| !again);
                    let (group, follow) = (group.clone(), follow.clone());
                    async move {
                        let (rows, groups, paid) = match kept {
                            Some(kept) => kept,
                            None => (
                                open.contacts().await.unwrap_or_default(),
                                open.contact_groups().await.unwrap_or_default(),
                                open.can_edit_contact_groups().await.unwrap_or(false),
                            ),
                        };
                        let mut members = None;
                        if let Some((user_id, id)) = &group
                            && *user_id == account.user_id
                        {
                            members = open.contact_group_members(id).await.ok().map(|ids| ids.into_iter().collect::<HashSet<u64>>());
                        }
                        // Where the contact shown stands now: from the store, so a deletion elsewhere is told from
                        // Proton's refresh, which numbers every contact anew.
                        let mut standing = None;
                        if let Some(followed) = follow.filter(|followed| followed.user_id == account.user_id) {
                            let now = open.contact_standing(followed.id, &followed.remote_id).await;
                            standing = Some((followed, now));
                        }
                        // Whether copies are on (from the store), and whether the first is under way.
                        let follows = open.in_area_of();
                        let copying = follows.is_some()
                            && matches!(
                                cera_core::contacts::bond::standing(&open).await,
                                Ok(cera_core::contacts::bond::Standing::Follows { phase, .. }) if phase != cera_core::contacts::bond::Phase::Following
                            );
                        let own = open.own_addresses().await.unwrap_or_default();
                        (Held { account, open, rows, groups, paid, follows, copying, own }, members, standing)
                    }
                });
                let mut held = Vec::new();
                let (mut members, mut standing) = (None, None);
                for (one, its_members, its_standing) in futures::future::join_all(reads).await {
                    held.push(one);
                    members = members.or(its_members);
                    standing = standing.or(its_standing);
                }
                let sources: Vec<Source> = held
                    .iter()
                    .map(|held| Source { user_id: held.account.user_id.clone(), label: label(&held.account), rows: held.rows.clone(), follows: held.follows.clone() })
                    .collect();
                // The person's own card, a contact holding an address of an open account, first under "My Card".
                let own: HashSet<String> = held.iter().flat_map(|held| held.own.iter().cloned()).collect();
                let book = Book::new(cera_core::contacts::merge(&sources)).with_own(&own);
                (held, book, members, standing)
            },
            move |(held, book, members, standing)| this.loaded(held, book, members, standing),
        );
    }

    fn loaded(&self, held: Vec<Held>, book: Book, members: Option<HashSet<u64>>, standing: Option<(Followed, Standing)>) {
        let inner = self.inner();
        // The contact shown, deleted or numbered anew elsewhere (only if it is still the one followed: the person may
        // have moved on while the store was read).
        let vanished = match standing.filter(|(followed, _)| inner.followed.borrow().as_ref() == Some(followed)) {
            Some((followed, Standing::Moved(id))) => {
                self.renumbered(&followed, id);
                None
            }
            Some((followed, Standing::Gone)) => self.deleted_elsewhere(&followed),
            _ => None,
        };
        // The name of the group the list is filtered to, as it was.
        let group_was = match &*inner.filter.borrow() {
            Filter::Group { user_id, id, .. } => inner
                .held
                .borrow()
                .iter()
                .find(|held| held.account.user_id == *user_id)
                .and_then(|held| held.groups.iter().find(|group| group.id == *id).map(|group| group.name.clone())),
            Filter::All | Filter::Only { .. } => None,
        };
        // Each picture kept is shown as it is and checked once, when its row is next bound: the store may have a new one.
        PHOTOS.with(|photos| photos.borrow_mut().values_mut().for_each(|photo| photo.fresh = false));
        inner.entries.replace(book);
        let groups = held.iter().any(|held| !held.groups.is_empty());
        let has_sidebar = held.len() > 1 || groups;
        inner.sidebar_first.set(cera_core::contacts::sidebar::starts_open(held.iter().map(|held| held.follows.is_some())));
        inner.held.replace(held);
        // What Ctrl+Z would take back of an account no longer open is gone with it.
        self.forget_stale_undos();
        // A group that is gone, or whose members changed.
        {
            let mut filter = inner.filter.borrow_mut();
            if let Filter::Group { user_id, id, members: kept } = &mut *filter {
                let exists = inner.held.borrow().iter().any(|held| held.account.user_id == *user_id && held.groups.iter().any(|group| group.id == *id));
                match (exists, members) {
                    (true, Some(members)) => *kept = members,
                    (exists, _) => {
                        *filter = Filter::All;
                        if let Some(name) = group_was.filter(|_| !exists) {
                            self.toast(&format!("The group “{name}” was deleted on another device"));
                        }
                    }
                }
            }
        }
        // "Only in Work" goes once Work has none of its own (or copies are off).
        {
            let mut filter = inner.filter.borrow_mut();
            if let Filter::Only { user_id } = &*filter {
                let left = inner.held.borrow().iter().any(|held| held.account.user_id == *user_id && held.follows.is_some() && !held.rows.is_empty());
                if !left {
                    *filter = Filter::All;
                }
            }
        }
        let had_sidebar = inner.has_sidebar.replace(has_sidebar);
        inner.toggle.set_visible(has_sidebar);
        self.place_chrome();
        self.place_search_button();
        if !has_sidebar {
            self.place_sidebar(false);
        } else if !had_sidebar && !inner.split.is_collapsed() {
            // The groups appear (the first reading, or a second account or a first group): as the person last left them.
            self.place_sidebar_as_kept();
        }
        self.update_groups();
        self.resolve_pending();
        self.refresh();
        self.recheck_photos();
        self.restore_place();
        if let Some(name) = vanished {
            self.show_gone(name);
        }
        // The card shown follows the store: it may have changed at Proton, and the store rang. Never a request.
        let selected = inner.selected.borrow().clone();
        if let Some(entry) = selected.and_then(|key| self.entry(&key)) {
            self.follow_card(&entry);
        }
        // A form open for an account that is gone says so.
        if self.is_editing() {
            self.form_changed(true);
        }
        self.update_commands();
        // The window opens with the focus in its list, where the arrows pick and Tab goes on to the card.
        if !inner.started.replace(true) && !self.is_editing() {
            inner.view.grab_focus();
        }
        crate::application::ready(crate::application::Opens::Contacts, true);
    }

    /// The sidebar: All Contacts, then each account's groups (a heading per account with two or more). It is built
    /// again only when its lines change (an account, a group's name or colour, a group made or deleted); a group's
    /// count of members changes in place, and the row chosen is chosen by name, so hover and focus stay.
    fn update_groups(&self) {
        let inner = self.inner();
        // The lines and their words are the core's (`contacts::sidebar`); a group's count of members is kept apart, since
        // it changes in place while the line stays.
        let held = inner.held.borrow();
        let labels: Vec<String> = held.iter().map(|held| label(&held.account)).collect();
        let accounts: Vec<sidebar::Account<'_>> = held
            .iter()
            .zip(&labels)
            .map(|(held, label)| sidebar::Account {
                user_id: &held.account.user_id,
                label,
                paid: held.paid,
                groups: &held.groups,
                follows: held.follows.as_deref(),
                own: held.rows.len(),
                copying: held.copying,
            })
            .collect();
        let mut counts: Vec<(String, String)> = Vec::new();
        let lines: Vec<SideLine> = sidebar::lines(&accounts)
            .into_iter()
            .map(|line| match line {
                sidebar::Line::All => SideLine::All,
                sidebar::Line::Heading(text) => SideLine::Heading(text),
                sidebar::Line::AccountHeading { text, user_id } => SideLine::AccountHeading { text, user_id },
                sidebar::Line::Note(text) => SideLine::Note(text),
                sidebar::Line::Group { key, name, color, members } => {
                    counts.push((key.clone(), members.to_string()));
                    SideLine::Group { key, name, color }
                }
                sidebar::Line::NewGroup(user_id) => SideLine::NewGroup(user_id),
                sidebar::Line::OnlyIn { key, text, .. } => SideLine::OnlyIn { key, text },
                sidebar::Line::Copies(text) => SideLine::Copies(text),
            })
            .collect();
        drop(held);
        self.apply_groups(&lines, &counts);
    }

    /// The sidebar made to show `lines` with each group's count: the lines as they are if they did not change.
    fn apply_groups(&self, lines: &[SideLine], counts: &[(String, String)]) {
        let inner = self.inner();
        inner.quiet.set(true);
        let rebuilt = inner.sidebar.borrow().lines != lines;
        if rebuilt {
            self.build_groups(lines, counts);
        } else {
            let sidebar = inner.sidebar.borrow();
            for (key, members) in counts {
                if let Some(label) = sidebar.counts.get(key)
                    && label.label() != *members
                {
                    label.set_label(members);
                }
            }
        }
        // The row chosen: the group shown if it is still listed, else All Contacts.
        let wanted = match &*inner.filter.borrow() {
            Filter::Group { user_id, id, .. } => format!("group:{user_id}/{id}"),
            Filter::Only { user_id } => cera_core::contacts::sidebar::only_key(user_id),
            Filter::All => "all".to_owned(),
        };
        let sidebar = inner.sidebar.borrow();
        let row = sidebar.rows.get(&wanted).or_else(|| sidebar.rows.get("all"));
        if inner.groups.selected_row().as_ref() != row {
            inner.groups.select_row(row);
        }
        inner.quiet.set(false);
    }

    /// The sidebar's lines made anew.
    fn build_groups(&self, lines: &[SideLine], counts: &[(String, String)]) {
        let inner = self.inner();
        while let Some(child) = inner.groups.first_child() {
            inner.groups.remove(&child);
        }
        let mut sidebar = Sidebar { lines: lines.to_vec(), ..Sidebar::default() };
        let note = |text: &str, bottom: i32| {
            let label = gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["caption", "dimmed"]).margin_start(8).margin_end(8).margin_bottom(bottom).build();
            gtk::ListBoxRow::builder().child(&label).selectable(false).activatable(false).build()
        };
        for line in lines {
            let row = match line {
                SideLine::All => {
                    let line = gtk::Box::builder().spacing(8).margin_top(6).margin_bottom(6).margin_start(4).margin_end(4).build();
                    line.append(&gtk::Image::from_icon_name("system-users-symbolic"));
                    line.append(&gtk::Label::builder().label("All Contacts").xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build());
                    let row = gtk::ListBoxRow::builder().child(&line).build();
                    row.set_widget_name("all");
                    sidebar.rows.insert("all".to_owned(), row.clone());
                    row
                }
                SideLine::Heading(text) => {
                    let title = gtk::Label::builder().label(text).xalign(0.0).css_classes(["caption-heading", "dimmed"]).margin_top(12).margin_start(8).build();
                    gtk::ListBoxRow::builder().child(&title).selectable(false).activatable(false).build()
                }
                SideLine::AccountHeading { text, user_id } => {
                    let title = gtk::Label::builder().label(text).xalign(0.0).css_classes(["caption-heading", "dimmed"]).margin_top(12).margin_start(8).build();
                    let row = gtk::ListBoxRow::builder().child(&title).selectable(false).activatable(false).build();
                    self.account_row_drops(&row, user_id, None);
                    row
                }
                SideLine::Note(text) => note(text, 6),
                SideLine::Group { key, name, color } => {
                    let line = gtk::Box::builder().spacing(8).margin_top(6).margin_bottom(6).margin_start(4).margin_end(4).build();
                    let dot = gtk::Image::from_icon_name("media-record-symbolic");
                    crate::sidebar::colour_glyph(&dot, Some(color));
                    line.append(&dot);
                    line.append(&gtk::Label::builder().label(name).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build());
                    let members = counts.iter().find(|(kept, _)| kept == key).map(|(_, members)| members.as_str()).unwrap_or_default();
                    let count = gtk::Label::builder().label(members).css_classes(["dimmed", "numeric"]).build();
                    line.append(&count);
                    let row = gtk::ListBoxRow::builder().child(&line).build();
                    row.set_widget_name(key);
                    if let Some((user_id, id)) = key.strip_prefix("group:").and_then(|rest| rest.split_once('/')) {
                        self.account_row_drops(&row, user_id, Some((id.to_owned(), name.clone())));
                    }
                    sidebar.counts.insert(key.clone(), count);
                    sidebar.rows.insert(key.clone(), row.clone());
                    row
                }
                SideLine::NewGroup(user_id) => {
                    let line = gtk::Box::builder().spacing(8).margin_top(6).margin_bottom(6).margin_start(4).margin_end(4).build();
                    line.append(&gtk::Image::from_icon_name("list-add-symbolic"));
                    line.append(&gtk::Label::builder().label("New Group…").xalign(0.0).hexpand(true).css_classes(["dimmed"]).build());
                    let row = gtk::ListBoxRow::builder().child(&line).selectable(false).activatable(true).build();
                    row.set_widget_name(&format!("new-group:{user_id}"));
                    row
                }
                SideLine::OnlyIn { key, text } => {
                    let line = gtk::Box::builder().spacing(8).margin_top(6).margin_bottom(6).margin_start(4).margin_end(4).build();
                    line.append(&gtk::Image::from_icon_name("avatar-default-symbolic"));
                    // Wrapped, not cut: a long account name must not hide the count after it.
                    line.append(&gtk::Label::builder().label(text).xalign(0.0).hexpand(true).wrap(true).build());
                    let row = gtk::ListBoxRow::builder().child(&line).build();
                    row.set_widget_name(key);
                    sidebar.rows.insert(key.clone(), row.clone());
                    row
                }
                SideLine::Copies(text) => {
                    // A dim line at the foot that opens Preferences, Sync, where the copies are made and left.
                    let label = gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["caption", "dimmed"]).margin_top(12).margin_bottom(6).margin_start(8).margin_end(8).build();
                    let row = gtk::ListBoxRow::builder().child(&label).selectable(false).activatable(true).build();
                    row.set_widget_name("copies");
                    row.set_tooltip_text(Some("Open Sync in Preferences"));
                    row
                }
            };
            inner.groups.append(&row);
        }
        inner.sidebar.replace(sidebar);
    }

    /// The sidebar's row `name` chosen: the list shows all contacts, or one group's.
    fn choose_filter(&self, name: &str) {
        let inner = self.inner();
        if let Some(user_id) = name.strip_prefix("only:") {
            inner.filter.replace(Filter::Only { user_id: user_id.to_owned() });
            self.refresh();
            self.keep_place();
            if inner.split.is_collapsed() {
                self.place_sidebar(false);
            }
            return;
        }
        let Some(rest) = name.strip_prefix("group:") else {
            inner.filter.replace(Filter::All);
            self.refresh();
            self.keep_place();
            return;
        };
        let Some((user_id, id)) = rest.split_once('/') else { return };
        let Some(open) = inner.held.borrow().iter().find(|held| held.account.user_id == user_id).map(|held| Arc::clone(&held.open)) else { return };
        let (this, user_id, id) = (self.clone(), user_id.to_owned(), id.to_owned());
        let asked = id.clone();
        tasks::run(async move { open.contact_group_members(&asked).await.unwrap_or_default() }, move |ids| {
            this.inner().filter.replace(Filter::Group { user_id, id, members: ids.into_iter().collect() });
            this.refresh();
            this.keep_place();
            // A group chosen from the sidebar when the list is a page of its own shows the list.
            if this.inner().split.is_collapsed() {
                this.place_sidebar(false);
            }
        });
    }

    /// Draws the list again from the entries, the filter and the search, keeping the selection where it still is.
    fn refresh(&self) {
        let inner = self.inner();
        let query = inner.search.text().to_string();
        // A follower's own contacts are listed apart ("Only in Work"), never under All Contacts.
        let apart: HashSet<String> = inner.held.borrow().iter().filter(|held| held.follows.is_some()).map(|held| held.account.user_id.clone()).collect();
        let sections = inner.entries.borrow().sections(inner.order.get(), &query, |entry| match &*inner.filter.borrow() {
            Filter::All => !apart.contains(&entry.user_id),
            Filter::Group { user_id, members, .. } => entry.user_id == *user_id && members.contains(&entry.id),
            Filter::Only { user_id } => entry.user_id == *user_id,
        });
        let style = inner.style.get();
        // The objects of the list, by key: one that is drawn the same keeps its object (and so its row, its picture
        // and the view's place), and only what was added, removed or changed is spliced into the store.
        let before = inner.objects.take();
        let mut objects: HashMap<String, glib::BoxedAnyObject> = HashMap::with_capacity(before.len());
        let mut targets: Vec<glib::BoxedAnyObject> = Vec::new();
        let mut moved = false;
        for (section, group) in sections.iter().enumerate() {
            for entry in &group.entries {
                // The address under a name; a contact known by its address has nothing under it.
                let subtitle = match entry.emails.first() {
                    Some(address) if !entry.name.trim().is_empty() => address.clone(),
                    _ => String::new(),
                };
                let item = Item {
                    entry: entry.clone(),
                    title: entry.title(style),
                    subtitle,
                    heading: group.heading.clone(),
                    index: u32::try_from(targets.len()).unwrap_or(u32::MAX),
                    section: u32::try_from(section).unwrap_or(u32::MAX),
                };
                let key = entry.key();
                let object = match before.get(&key) {
                    Some(kept) if kept.borrow::<Item>().same_row(&item) => {
                        let mut kept_item = kept.borrow_mut::<Item>();
                        moved |= kept_item.index != item.index || kept_item.section != item.section;
                        (kept_item.index, kept_item.section) = (item.index, item.section);
                        drop(kept_item);
                        kept.clone()
                    }
                    other => {
                        // A row that changed may have a new picture.
                        if other.is_some() {
                            PHOTOS.with(|photos| photos.borrow_mut().remove(&key));
                        }
                        glib::BoxedAnyObject::new(item)
                    }
                };
                objects.insert(key, object.clone());
                targets.push(object);
            }
        }
        let count = targets.len();
        // What was selected stays selected where it is still listed.
        let chosen = inner.chosen.borrow().clone();
        let shown = sections.iter().flat_map(|section| &section.entries);
        let positions: Vec<usize> = shown.enumerate().filter(|(_, entry)| chosen.contains(&entry.key())).map(|(at, _)| at).collect();
        inner.quiet.set(true);
        let current: Vec<glib::Object> = (0..inner.store.n_items()).filter_map(|at| inner.store.item(at)).collect();
        let wanted: Vec<glib::Object> = targets.iter().map(|object| object.clone().upcast()).collect();
        let (start, removed, added) = changed_span(&current, &wanted);
        if removed > 0 || added > 0 {
            let at = u32::try_from(start).unwrap_or(0);
            inner.store.splice(at, u32::try_from(removed).unwrap_or(0), &targets[start..start + added]);
        }
        inner.objects.replace(objects);
        // The kept items' places moved (a contact added above them, a new sort): the sorters look again, and the
        // rows that do not move are left as they are.
        if moved {
            for sorter in &inner.sorters {
                sorter.changed(gtk::SorterChange::Different);
            }
        }
        let bits = gtk::Bitset::new_empty();
        for at in &positions {
            bits.add(u32::try_from(*at).unwrap_or(0));
        }
        if !inner.selection.selection().equals(&bits) {
            inner.selection.set_selection(&bits, &gtk::Bitset::new_range(0, inner.selection.n_items()));
        }
        inner.quiet.set(false);
        // All Contacts is without a follower's own contacts, which "Only in Work" lists apart.
        let total = match &*inner.filter.borrow() {
            Filter::All => inner.held.borrow().iter().filter(|held| held.follows.is_none()).map(|held| held.rows.len()).sum(),
            Filter::Only { user_id } => inner.held.borrow().iter().filter(|held| held.account.user_id == *user_id).map(|held| held.rows.len()).sum(),
            Filter::Group { .. } => inner.entries.borrow().len(),
        };
        let title = match (count, total) {
            (0, 0) => "Contacts".to_owned(),
            (shown, total) if shown == total => format!("Contacts ({total})"),
            (shown, total) => format!("Contacts ({shown} of {total})"),
        };
        inner.title.set_title(&title);
        inner.title.set_subtitle("");
        let empty = crate::states::page("system-users-symbolic", "", None);
        if count == 0 {
            let in_group = matches!(&*inner.filter.borrow(), Filter::Group { .. });
            let (title, description) = sidebar::empty_words(!query.trim().is_empty(), in_group);
            empty.set_title(title);
            empty.set_description(Some(description));
            if query.trim().is_empty() && !in_group {
                crate::states::with_button(&empty, "New Contact…", "win.new-contact");
            }
            if let Some(old) = inner.stack.child_by_name("empty") {
                inner.stack.remove(&old);
            }
            inner.stack.add_named(&empty, Some("empty"));
            inner.stack.set_visible_child_name("empty");
        } else {
            inner.stack.set_visible_child_name("list");
        }
        // A contact selected that is no longer in the list is deleted, or filtered out: only the first is let go of.
        let before = chosen.len();
        let kept: Vec<String> = chosen.into_iter().filter(|key| self.entry(key).is_some()).collect();
        if kept.len() != before {
            self.choose(kept);
            if inner.selected.borrow().is_none() {
                inner.read_card.replace(None);
            }
            self.enable_card_actions(false);
            if !self.is_editing() {
                self.show_chosen();
            }
        }
        if inner.chosen.borrow().is_empty() && !self.is_editing() && inner.gone.borrow().is_none() {
            inner.card.show_none(&match total {
                0 => String::new(),
                1 => "1 contact".to_owned(),
                total => format!("{total} contacts"),
            });
        }
        self.update_only_in();
    }

    /// What is selected, by key: one makes the card, several the list of them, none the empty page.
    fn choose(&self, keys: Vec<String>) {
        let inner = self.inner();
        inner.selected.replace(match keys.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        });
        // Another selection lets go of the contact deleted elsewhere, and of the one followed.
        inner.gone.replace(None);
        if inner.followed.borrow().as_ref().map(Followed::key) != *inner.selected.borrow() {
            inner.followed.replace(None);
        }
        inner.chosen.replace(keys);
        self.keep_place();
    }

    /// Proton's refresh stored the contacts again: the contact `followed` is the same one under the local ID `id`. What
    /// the window holds by the old ID follows it: the selection, the card read, an open form, what Ctrl+Z would take back.
    fn renumbered(&self, followed: &Followed, id: u64) {
        let inner = self.inner();
        let (old, new) = (followed.key(), format!("{}/{id}", followed.user_id));
        if inner.selected.borrow().as_deref() == Some(old.as_str()) {
            inner.selected.replace(Some(new.clone()));
        }
        for key in inner.chosen.borrow_mut().iter_mut().filter(|key| **key == old) {
            *key = new.clone();
        }
        if let Some((key, read)) = inner.read_card.borrow_mut().as_mut().filter(|(key, _)| *key == old) {
            *key = new.clone();
            read.card.id = id;
        }
        inner.followed.replace(Some(Followed { id, ..followed.clone() }));
        self.contact_renumbered(&followed.user_id, followed.id, id);
    }

    /// The contact `followed` is not in the store any more: it was deleted on another device. Nothing more is written to
    /// it, what Ctrl+Z would take back of it is gone, and its name is given for the page that says so (`show_gone`)
    /// once the list has been drawn without it.
    fn deleted_elsewhere(&self, followed: &Followed) -> Option<String> {
        let inner = self.inner();
        let name = self
            .entry(&followed.key())
            .map(|entry| entry.title(inner.style.get()))
            .or_else(|| inner.read_card.borrow().as_ref().map(|(_, read)| read.card.name.clone()))
            .unwrap_or_default();
        inner.followed.replace(None);
        self.contact_deleted(&followed.user_id, followed.id);
        Some(name)
    }

    /// The card page for a contact deleted elsewhere: says so in words, with the way back to the list; with a form open
    /// for it the form says so instead (`edit.rs`).
    fn show_gone(&self, name: String) {
        let inner = self.inner();
        inner.gone.replace(Some(name.clone()));
        inner.read_card.replace(None);
        if self.is_editing() {
            return;
        }
        self.enable_card_actions(false);
        let this = self.clone();
        inner.card.show_gone(&name, Rc::new(move || this.back_from_gone()));
    }

    /// Back to Contacts, from the page of a contact deleted elsewhere.
    fn back_from_gone(&self) {
        let inner = self.inner();
        inner.gone.replace(None);
        inner.nav.set_show_content(false);
        self.show_chosen();
        inner.view.grab_focus();
    }

    /// The card page as the selection stands, with a card read for one contact kept.
    fn show_chosen(&self) {
        let inner = self.inner();
        let total = inner.entries.borrow().len();
        let gone = inner.gone.borrow().clone();
        match inner.chosen.borrow().len() {
            0 if gone.is_some() => {
                let this = self.clone();
                inner.card.show_gone(&gone.unwrap_or_default(), Rc::new(move || this.back_from_gone()));
            }
            0 => inner.card.show_none(&match total {
                0 => String::new(),
                1 => "1 contact".to_owned(),
                total => format!("{total} contacts"),
            }),
            1 => {
                if let Some(entry) = self.selected_entry() {
                    let read = self.shown_read();
                    self.show_card(&entry, read.as_ref());
                }
            }
            count => inner.card.show_many(count),
        }
    }

    /// Draws `entry`'s card, with the groups read for it and, when the read lacks something, the line that says what.
    fn show_card(&self, entry: &Entry, read: Option<&CardRead>) {
        let inner = self.inner();
        let notice = read.and_then(|read| read.line().map(|line| card::Notice { line, retry: read.worth_retrying() }));
        let picture = read.and_then(|read| read.picture.as_deref());
        let lists = inner.card_lists.borrow().as_ref().filter(|(key, _)| *key == entry.key()).map(|(_, lists)| lists.clone());
        inner.card.set_lists(lists);
        inner.card.show(entry, read.map(|read| &read.card), picture, notice.as_ref(), &inner.card_groups.borrow(), &self.card_actions());
    }

    fn focus_list(&self) {
        let inner = self.inner();
        if inner.chosen.borrow().is_empty() && inner.store.n_items() > 0 {
            inner.quiet.set(true);
            inner.selection.select_item(0, true);
            inner.quiet.set(false);
            self.selection_changed(false);
        }
        inner.view.grab_focus();
    }

    /// The contact `key` as the window has it.
    fn entry(&self, key: &str) -> Option<Entry> {
        self.inner().entries.borrow().get(key).cloned()
    }

    /// The card read for the contact selected, and for no other: a card of another account's contact with the same
    /// local ID is not it.
    fn shown_card(&self) -> Option<ContactCard> {
        self.shown_read().map(|read| read.card)
    }

    /// The read of the selected contact's card, with what it lacks.
    fn shown_read(&self) -> Option<CardRead> {
        let inner = self.inner();
        let key = inner.selected.borrow().clone()?;
        card_for(inner.read_card.borrow().as_ref(), &key).cloned()
    }

    /// The card of the contact selected only when it is whole and verified: the one Edit offers, since Save writes the
    /// whole card back (a partial card is never offered for it).
    fn editable_card(&self) -> Option<ContactCard> {
        self.shown_read().filter(CardRead::is_complete).map(|read| read.card)
    }

    fn selected_entry(&self) -> Option<Entry> {
        let key = self.inner().selected.borrow().clone()?;
        self.entry(&key)
    }

    /// The list's selection changed: one contact's card is read and shown, several say how many, none leaves the pane
    /// empty. `reveal` shows the card's page when the window is narrow.
    fn selection_changed(&self, reveal: bool) {
        let inner = self.inner();
        let bits = inner.selection.selection();
        let mut entries = Vec::new();
        for nth in 0..bits.size() {
            let at = bits.nth(u32::try_from(nth).unwrap_or(0));
            if let Some(boxed) = inner.selection.item(at).and_downcast::<glib::BoxedAnyObject>() {
                entries.push(boxed.borrow::<Item>().entry.clone());
            }
        }
        self.choose(entries.iter().map(Entry::key).collect());
        self.update_only_in();
        match entries.as_slice() {
            [entry] => {
                self.enable_card_actions(!entry.emails.is_empty());
                self.read_card_of(entry, Fetch::Settled);
                if reveal {
                    inner.nav.set_show_content(true);
                }
            }
            [] => {
                inner.read_card.replace(None);
                self.enable_card_actions(false);
            }
            many => {
                inner.read_card.replace(None);
                self.enable_card_actions(false);
                inner.card.show_many(many.len());
                if reveal {
                    inner.nav.set_show_content(true);
                }
            }
        }
    }

    /// The person selected `entry`: its card is read and shown. A card the store holds is drawn once, when it is read,
    /// and the name and addresses the list knows are drawn only if that takes longer than a blink or the store has
    /// no card; a card the store lacks is fetched, this being the person's own use of the contact: at once when they
    /// asked for it (`Fetch::Now`), else once the selection has rested (`Fetch::Settled`), so passing a contact on
    /// the way down the list asks nothing. A form being filled in is left as it is.
    fn read_card_of(&self, entry: &Entry, fetch: Fetch) {
        const BLINK: std::time::Duration = std::time::Duration::from_millis(100);
        let inner = self.inner();
        let generation = inner.reads.begin();
        self.follow(entry);
        if card_for(inner.read_card.borrow().as_ref(), &entry.key()).is_none() {
            inner.read_card.replace(None);
            inner.card_groups.replace(card::Extras::default());
            let (this, shown) = (self.clone(), entry.clone());
            glib::timeout_add_local_once(BLINK, move || this.draw_placeholder(&shown, generation));
        }
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let (id, this, shown) = (entry.id, self.clone(), entry.clone());
        tasks::run(
            async move {
                let stored = open.stored_contact(id).await.ok().flatten();
                let groups = extras_of(&open, id).await;
                (stored, groups)
            },
            move |(stored, groups)| {
                if !this.inner().reads.is_latest(generation) {
                    return;
                }
                if let Some(read) = stored {
                    this.card_read(&shown, read, groups);
                    this.edit_when_read(&shown);
                    return;
                }
                // The store has no card: the name and addresses now, and the card from Proton.
                this.draw_placeholder(&shown, generation);
                match fetch {
                    Fetch::Now => this.fetch_card(&shown, generation),
                    Fetch::Settled => {
                        glib::timeout_add_local_once(SETTLE, move || this.fetch_card(&shown, generation));
                    }
                    Fetch::Never => {}
                }
            },
        );
    }

    /// The contact selected is followed by Proton's ID from now on, so a ring that renumbers or removes it is told from
    /// one that changed nothing (`Followed`). A store read, never a request.
    fn follow(&self, entry: &Entry) {
        let inner = self.inner();
        if inner.followed.borrow().as_ref().is_some_and(|followed| followed.user_id == entry.user_id && followed.id == entry.id) {
            return;
        }
        inner.followed.replace(None);
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let (this, entry) = (self.clone(), entry.clone());
        let id = entry.id;
        tasks::run(async move { open.contact_remote_id(id).await }, move |remote| {
            let inner = this.inner();
            if inner.selected.borrow().as_deref() != Some(entry.key().as_str()) {
                return;
            }
            if let Some(remote_id) = remote {
                inner.followed.replace(Some(Followed { user_id: entry.user_id.clone(), id: entry.id, remote_id }));
            }
        });
    }

    /// Asks Proton for the card of `entry`, if it is still the contact selected and no other read has begun since:
    /// the person's own use of it.
    fn fetch_card(&self, entry: &Entry, generation: u64) {
        let inner = self.inner();
        if !inner.reads.is_latest(generation) || inner.selected.borrow().as_deref() != Some(entry.key().as_str()) {
            return;
        }
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let (id, this, shown) = (entry.id, self.clone(), entry.clone());
        tasks::run(
            async move {
                let read = open.read_contact(id).await;
                let groups = extras_of(&open, id).await;
                (read, groups)
            },
            move |(read, groups)| {
                if !this.inner().reads.is_latest(generation) {
                    return;
                }
                match read {
                    Ok(read) => {
                        this.card_read(&shown, read, groups);
                        this.edit_when_read(&shown);
                    }
                    Err(error) => this.toast(&format!("The contact could not be read: {error}")),
                }
            },
        );
    }

    /// Try Again on a card that could not be fetched: asked for again at once, this being the person's own request.
    fn try_again(&self) {
        let Some(entry) = self.selected_entry() else { return };
        let inner = self.inner();
        let generation = inner.reads.begin();
        self.fetch_card(&entry, generation);
    }

    /// The name and addresses of `entry` where its card will be, if it is still being waited for.
    fn draw_placeholder(&self, entry: &Entry, generation: u64) {
        let inner = self.inner();
        let waiting = inner.reads.is_latest(generation)
            && inner.selected.borrow().as_deref() == Some(entry.key().as_str())
            && card_for(inner.read_card.borrow().as_ref(), &entry.key()).is_none();
        if waiting && !self.is_editing() {
            self.show_card(entry, None);
        }
    }

    /// The card read for `entry`, kept and shown, with the line that says what it lacks.
    fn card_read(&self, entry: &Entry, read: CardRead, groups: card::Extras) {
        let inner = self.inner();
        inner.read_card.replace(Some((entry.key(), read.clone())));
        inner.card_groups.replace(groups);
        self.update_commands();
        if !self.is_editing() {
            self.show_card(entry, Some(&read));
        }
        self.read_lists(entry);
    }

    /// The store rang: the card shown follows it. Only the store is read, never Proton, whatever the store holds (a
    /// card whose fetch failed is not asked for again here, so a store change never causes a fetch), and the card is
    /// touched only if it changed, so what the person is doing in it (scrolled, focused, a popover open) stays.
    fn follow_card(&self, entry: &Entry) {
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let (id, this, generation, key) = (entry.id, self.clone(), self.inner().reads.current(), entry.key());
        tasks::run(
            async move {
                let read = open.stored_contact(id).await.ok().flatten()?;
                Some((read, extras_of(&open, id).await))
            },
            move |read| {
                let inner = this.inner();
                let Some((card, groups)) = read else { return };
                if !inner.reads.is_latest(generation) || inner.selected.borrow().as_deref() != Some(key.as_str()) {
                    return;
                }
                let Some(entry) = this.entry(&key) else { return };
                let same = card_for(inner.read_card.borrow().as_ref(), &key) == Some(&card) && *inner.card_groups.borrow() == groups;
                if same {
                    // Mail may have come since: the lists are read again from the stores, and drawn if they changed.
                    this.read_lists(&entry);
                } else {
                    this.card_read(&entry, card.clone(), groups);
                }
                // A form open for this contact: told whether it changed elsewhere since the form was filled.
                this.changed_elsewhere(&entry, &card);
            },
        );
    }

    /// Recent Mail and Upcoming Events with the contact, read from every open account's store (no request to Proton) and
    /// drawn under the card's keys when they differ from what was drawn.
    fn read_lists(&self, entry: &Entry) {
        let (this, key) = (self.clone(), entry.key());
        crate::person_lists::read_card(entry.emails.clone(), move |lists| {
            let inner = this.inner();
            if inner.selected.borrow().as_deref() != Some(key.as_str()) {
                return;
            }
            let same = inner.card_lists.borrow().as_ref().is_some_and(|(kept, read)| *kept == key && *read == lists);
            if same {
                return;
            }
            inner.card_lists.replace(Some((key.clone(), lists)));
            let read = card_for(inner.read_card.borrow().as_ref(), &key).cloned();
            if let (Some(entry), Some(read)) = (this.entry(&key), read)
                && !this.is_editing()
            {
                this.show_card(&entry, Some(&read));
            }
        });
    }

    fn card_actions(&self) -> card::Actions {
        let (copy, write) = (self.clone(), self.clone());
        card::Actions {
            copy: Rc::new(move |text| copy.copy_text(text)),
            try_again: {
                let this = self.clone();
                Rc::new(move || this.try_again())
            },
            write_to: Rc::new(move |address| write.write_to(Some(address))),
            encryption: {
                let this = self.clone();
                Rc::new(move |address, change| this.change_encryption(address, change))
            },
            import_key: {
                let this = self.clone();
                Rc::new(move |address| this.import_key(address))
            },
            set_group: {
                let this = self.clone();
                Rc::new(move |group, member| this.set_group(group, member))
            },
            show_mail: {
                let this = self.clone();
                Rc::new(move || this.show_mail(None))
            },
            show_contact: {
                let this = self.clone();
                Rc::new(move |key| this.show_key(key))
            },
            find_contacts: {
                let this = self.clone();
                Rc::new(move |words| this.find_contacts(words))
            },
        }
    }

    fn open_of(&self, user_id: &str) -> Option<Arc<OpenAccount>> {
        self.inner().held.borrow().iter().find(|held| held.account.user_id == user_id).map(|held| Arc::clone(&held.open))
    }

    fn copy_text(&self, text: &str) {
        self.inner().window.clipboard().set_text(text);
        self.toast("Copied");
    }

    fn copy_address(&self, asked: Option<&str>) {
        if let Some(entry) = self.selected_entry() {
            self.copy_address_of(&entry, asked);
        }
    }

    /// New Message to the contact's address, from the contact's own account, in the composer.
    fn write_to(&self, asked: Option<&str>) {
        if let Some(entry) = self.selected_entry() {
            self.write_to_entry(&entry, asked);
        }
    }

    /// New Event With…: the Calendar window's form with the contact invited at their address, in their own account.
    fn new_event_with(&self, asked: Option<&str>) {
        if let Some(entry) = self.selected_entry() {
            self.new_event_with_entry(&entry, asked);
        }
    }

    pub(super) fn new_event_with_entry(&self, entry: &Entry, asked: Option<&str>) {
        let Some(address) = entry.address(asked) else { return };
        let name = entry.title(self.inner().style.get());
        crate::calendar::with_mail::new_event_with(Some(entry.user_id.clone()), name, address);
    }

    /// Mail with the contact's address, searched in the Mail window.
    fn show_mail(&self, asked: Option<&str>) {
        if let Some(entry) = self.selected_entry() {
            self.show_mail_of(&entry, asked);
        }
    }

    /// The three below act on the entry the list holds, from its addresses alone: nothing is selected, read or
    /// fetched for them (Go To's actions on a contact, DESIGN.md, "What Go To is for, and its rules").
    pub(super) fn copy_address_of(&self, entry: &Entry, asked: Option<&str>) {
        if let Some(address) = entry.address(asked) {
            self.inner().window.clipboard().set_text(&address);
            self.toast("Address copied");
        }
    }

    pub(super) fn write_to_entry(&self, entry: &Entry, asked: Option<&str>) {
        let Some(address) = entry.address(asked) else { return };
        self.with_mail(|mail| mail.new_message_to_from(&entry.user_id, &address));
    }

    pub(super) fn show_mail_of(&self, entry: &Entry, asked: Option<&str>) {
        let Some(address) = entry.address(asked) else { return };
        self.with_mail(|mail| {
            mail.search_for(&address);
            mail.present();
        });
    }

    fn with_mail(&self, run: impl FnOnce(&crate::mail_window::MailWindow)) {
        if crate::application::mail().is_none()
            && let Some(app) = self.inner().window.application()
        {
            app.activate_action("mail", None);
        }
        match crate::application::mail() {
            Some(mail) => run(&mail),
            None => self.toast("The Mail window is not open yet"),
        }
    }

    /// Lists every contact `words` finds (Also at Their Organisation: "@acme.example"): the search shown with them in it,
    /// over All Contacts, the card shown left as it is.
    fn find_contacts(&self, words: &str) {
        let inner = self.inner();
        if !matches!(*inner.filter.borrow(), Filter::All) {
            inner.filter.replace(Filter::All);
            self.update_groups();
        }
        if let Some(toggle) = inner.search_toggle.get() {
            toggle.show();
        }
        inner.search.set_text(words);
        self.refresh();
        // Narrow, the list is a page of its own: it comes forward.
        inner.nav.set_show_content(false);
    }

    /// Selects the contact `key`, showing the list if a group or the search hides it.
    pub fn show_key(&self, key: &str) {
        self.select_when_read(Pending::Key(key.to_owned()));
    }

    /// Opens the card of the contact `key` in edit mode (Go To's Edit Contact).
    pub fn edit_key(&self, key: &str) {
        self.select_when_read(Pending::EditKey(key.to_owned()));
    }

    /// Opens the card of the contact `key` as a form with `address` added to its emails (Add to Existing Contact…).
    pub fn add_address_to(&self, key: &str, address: &str) {
        self.select_when_read(Pending::AddAddress { key: key.to_owned(), address: address.to_owned() });
    }

    /// Selects the contact with `address` (Show Contact from another window).
    pub fn show_address(&self, address: &str) {
        self.select_when_read(Pending::Address(address.to_owned()));
    }

    fn select_when_read(&self, pending: Pending) {
        self.present();
        if self.is_editing() {
            self.toast("Finish editing the contact first");
            return;
        }
        let ready = match &pending {
            Pending::New { .. } => !self.inner().held.borrow().is_empty(),
            _ => !self.inner().entries.borrow().is_empty(),
        };
        self.inner().pending.replace(Some(pending));
        if !ready {
            // Done once the contacts are read.
            return;
        }
        self.resolve_pending();
        self.refresh();
        self.focus_card_row();
    }

    /// Selects what Show Contact asked for, once the contacts are known.
    fn resolve_pending(&self) {
        let inner = self.inner();
        let Some(pending) = inner.pending.borrow().clone() else { return };
        if let Pending::New { name, address, user_id, found } = &pending {
            if inner.held.borrow().is_empty() {
                return;
            }
            inner.pending.replace(None);
            self.begin_new(Some((name, address)), user_id.as_deref(), found.as_deref());
            return;
        }
        if inner.entries.borrow().is_empty() {
            return;
        }
        inner.pending.replace(None);
        let entry = match &pending {
            Pending::Key(key) | Pending::EditKey(key) | Pending::AddAddress { key, .. } => self.entry(key),
            Pending::Address(address) | Pending::EditAddress(address) => cera_core::contacts::with_address(&inner.entries.borrow(), address).cloned(),
            Pending::New { .. } => None,
        };
        let Some(entry) = entry else {
            self.toast("That contact is not in your contacts");
            return;
        };
        // A search or a group that hides it is put aside.
        inner.search.set_text("");
        if let Some(toggle) = inner.search_toggle.get() {
            toggle.hide();
        }
        inner.filter.replace(Filter::All);
        self.update_groups();
        self.choose(vec![entry.key()]);
        self.enable_card_actions(!entry.emails.is_empty());
        self.refresh();
        inner.edit_next.set(matches!(pending, Pending::EditAddress(_) | Pending::EditKey(_) | Pending::AddAddress { .. }));
        inner.add_next.replace(match pending {
            Pending::AddAddress { address, .. } => Some(address),
            _ => None,
        });
        self.read_card_of(&entry, Fetch::Now);
        inner.nav.set_show_content(true);
        self.focus_card_row();
    }

    /// Puts back the contact shown at the last quit, once the contacts are first read (the group was put back by the
    /// first read itself): the contact with that name and address in that account, shown from what the store holds,
    /// never asking Proton for its card. One that is gone, or of an account no longer open, leaves the list with no
    /// contact shown (DESIGN.md, "Contacts"). Whatever was done meanwhile (a search typed, a contact chosen) is not
    /// undone.
    fn restore_place(&self) {
        let inner = self.inner();
        if inner.entries.borrow().is_empty() && inner.held.borrow().is_empty() {
            return;
        }
        let Some(place) = inner.restoring.take() else { return };
        let touched = inner.selected.borrow().is_some() || inner.pending.borrow().is_some() || !inner.search.text().is_empty();
        if let Some(at) = place.contact.filter(|_| !touched && !self.is_editing()) {
            let found = inner.entries.borrow().find_kept(&at.account, &at.name, at.address.as_deref()).cloned();
            if let Some(entry) = found {
                self.choose(vec![entry.key()]);
                self.enable_card_actions(!entry.emails.is_empty());
                self.refresh();
                self.read_card_of(&entry, Fetch::Never);
            }
        }
        self.keep_place();
    }

    /// Keeps where the window is for the next start: the group listed and the contact shown. Nothing while the first
    /// read has not put the last one back.
    fn keep_place(&self) {
        let inner = self.inner();
        if inner.restoring.borrow().is_some() {
            return;
        }
        let group = match &*inner.filter.borrow() {
            Filter::Group { user_id, id, .. } => Some(cera_core::windows::GroupAt { account: user_id.clone(), id: id.clone() }),
            Filter::All | Filter::Only { .. } => None,
        };
        let contact = self.selected_entry().map(|entry| cera_core::windows::ContactAt {
            account: entry.user_id.clone(),
            name: entry.name.clone(),
            address: entry.emails.first().cloned(),
        });
        crate::window_state::keep_contacts(cera_core::windows::ContactsPlace { group, contact });
    }

    /// Edit Contact from another window waits for the card to be read, then opens the form.
    fn edit_when_read(&self, entry: &Entry) {
        let inner = self.inner();
        if inner.edit_next.replace(false) && inner.selected.borrow().as_deref() == Some(entry.key().as_str()) {
            let adding = inner.add_next.take();
            let Some(card) = self.editable_card() else {
                self.toast("This contact cannot be edited: its card is not whole");
                return;
            };
            match adding {
                // The card has the address already: nothing to add, the card shown says so.
                Some(address) if ContactFields::from(card).has_email(&address) => {
                    self.toast(&format!("{} has that address already", entry.title(self.inner().style.get())));
                }
                address => self.begin_edit_adding(address.as_deref()),
            }
        }
    }

    /// The keyboard's focus on the contact selected, scrolled to.
    fn focus_card_row(&self) {
        let inner = self.inner();
        let bits = inner.selection.selection();
        let at = if bits.is_empty() { gtk::INVALID_LIST_POSITION } else { bits.minimum() };
        if at != gtk::INVALID_LIST_POSITION {
            inner.view.scroll_to(at, gtk::ListScrollFlags::FOCUS, None);
        }
        inner.view.grab_focus();
    }

    /// The right-click menu of a row: the card's actions, on the contact the row is, or on every contact selected
    /// when the row is one of them.
    fn row_menu(&self, row: &gtk::Box, x: f64, y: f64) {
        let key = row.widget_name().to_string();
        let Some(entry) = self.entry(&key) else { return };
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        if !inner.chosen.borrow().contains(&key) {
            self.choose(vec![key.clone()]);
            self.enable_card_actions(!entry.emails.is_empty());
            self.read_card_of(&entry, Fetch::Settled);
            let at = (0..inner.selection.n_items()).find(|&at| {
                inner.selection.item(at).and_downcast::<glib::BoxedAnyObject>().is_some_and(|boxed| boxed.borrow::<Item>().entry.key() == key)
            });
            if let Some(at) = at {
                inner.quiet.set(true);
                inner.selection.select_item(at, true);
                inner.quiet.set(false);
            }
        }
        // The menu is the core's (`contacts::window::row_menu`): what does not apply is left out, Delete… last.
        let grouped = self.grouping();
        let chosen = cera_core::contacts::window::Chosen {
            count: inner.chosen.borrow().len(),
            addressed: !entry.emails.is_empty(),
            can_group: grouped.can_group,
            mergeable: grouped.mergeable,
        };
        let menu = menu_of(&cera_core::contacts::window::row_menu(&chosen));
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_parent(row);
        popover.set_has_arrow(false);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        crate::popovers::unparent_when_closed(&popover);
        popover.popup();
    }

    /// A contact's picture in its avatar where the store has the card (no request): the one kept is put in before
    /// anything else, never cleared for the same one, and checked against the store once after each read of the
    /// contacts, which changes it only if it changed.
    fn show_photo(&self, avatar: &adw::Avatar, row: &gtk::Box, entry: &Entry) {
        let key = entry.key();
        let kept = PHOTOS.with(|photos| photos.borrow_mut().get_mut(&key).map(|photo| (photo.texture.clone(), photo.bytes.clone(), std::mem::replace(&mut photo.fresh, true))));
        let known = kept.as_ref().map(|(_, bytes, _)| bytes.clone());
        match &kept {
            Some((texture, _, fresh)) => {
                avatar.set_custom_image(texture.as_ref());
                if *fresh {
                    return;
                }
            }
            None => avatar.set_custom_image(None::<&gdk::Texture>),
        }
        self.inner().bound.borrow_mut().insert(key.clone(), (avatar.downgrade(), row.downgrade()));
        let Some(open) = self.open_of(&entry.user_id) else { return };
        let (avatar, row, id) = (avatar.clone(), row.downgrade(), entry.id);
        tasks::run(async move { open.stored_contact_picture(id).await }, move |bytes| {
            if known.as_ref() != Some(&bytes) {
                let texture = bytes.as_deref().and_then(crate::pictures::texture_of);
                PHOTOS.with(|photos| photos.borrow_mut().insert(key.clone(), Photo { bytes, texture: texture.clone(), fresh: true }));
                if row.upgrade().is_some_and(|row| row.widget_name() == key) {
                    avatar.set_custom_image(texture.as_ref());
                }
            }
        });
    }

    /// Asks the store again for the picture of every row shown that was not bound again by the last read (its
    /// contact's row did not change), so a picture kept since it was drawn (the contacts' fill, a picture on the web)
    /// shows in place, and one removed goes. Reads the store only; the rows gone are let go.
    fn recheck_photos(&self) {
        let shown: Vec<(String, adw::Avatar, gtk::Box)> = {
            let mut bound = self.inner().bound.borrow_mut();
            bound.retain(|key, (avatar, row)| {
                avatar.upgrade().is_some() && row.upgrade().is_some_and(|row| row.widget_name() == key.as_str())
            });
            bound.iter().filter_map(|(key, (avatar, row))| Some((key.clone(), avatar.upgrade()?, row.upgrade()?))).collect()
        };
        for (key, avatar, row) in shown {
            if let Some(entry) = self.entry(&key) {
                self.show_photo(&avatar, &row, &entry);
            }
        }
    }

    /// Reads the contacts again whenever an account's contacts change (a poll, a change), a moment after the last
    /// ring, so a burst reads once.
    fn watch(&self, open: Arc<OpenAccount>) {
        let user_id = open.user_id.clone();
        let (sender, receiver) = async_channel::unbounded::<()>();
        let task = tasks::runtime().spawn(async move {
            let Ok(mut watch) = open.watch_contacts().await else { return };
            loop {
                if !watch.next().await || sender.send(()).await.is_err() {
                    break;
                }
            }
        });
        self.inner().watching.borrow_mut().push(task.abort_handle());
        let weak = Rc::downgrade(&self.0);
        glib::spawn_future_local(async move {
            while receiver.recv().await.is_ok() {
                let Some(inner) = weak.upgrade() else { break };
                let this = ContactsWindow(inner);
                this.inner().rung.borrow_mut().insert(user_id.clone());
                if this.inner().ring_pending.replace(true) {
                    continue;
                }
                glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                    this.inner().ring_pending.set(false);
                    let rung = this.inner().rung.take();
                    this.read_rung(Some(rung));
                });
            }
        });
    }

    fn stop_following(&self) {
        self.stop_watching_line();
        for task in self.inner().watching.borrow_mut().drain(..) {
            task.abort();
        }
    }

    /// Go To over the window (DESIGN.md, "What Go To is for, and its rules"): the contacts, each opening its actions;
    /// the commands that apply; the settings.
    pub fn go_to(&self, text: &str) {
        goto::open(self, text);
    }
}

/// How long after the accounts open the contacts' cards are filled: the core's start-up order (`running::FILL_AFTER`).
pub const FILL_AFTER: std::time::Duration = cera_core::running::FILL_AFTER;

/// Fetches the cards the store lacks for each open account, one account after another, paced, in the background
/// (`OpenAccount::fill_contact_cards`; docs/design/caching.md, step 1), so every card opens at once and the list shows
/// each contact's picture. Not while the request guard has stopped anything, nor on a metered connection; the rest
/// is left at the first failure (offline), for the next start.
pub fn fill(model: &Model) {
    if !model.core.guard().stops_made().is_empty() || gio::NetworkMonitor::default().is_network_metered() {
        return;
    }
    let accounts = model.open_accounts().into_iter().map(|(_, open)| open).collect();
    // The metered state was looked at above, as the fill begins.
    let held_back: cera_core::running::fills::HeldBack = std::sync::Arc::new(|| false);
    tasks::runtime().spawn(cera_core::running::fills::contact_cards(accounts, std::sync::Arc::clone(model.core.guard()), held_back));
}

/// GNOME's keys of the Contacts window, from the core's table (`cera_core::contacts_commands`) for the keyboard's layout.
pub fn bind_keys(app: &adw::Application) {
    for definition in cera_core::contacts_commands::COMMANDS {
        // Delete is the list's own key (`build_list`), never the window's, so a field keeps it.
        if definition.linux_keys().is_empty() || definition.name == "delete-contacts" {
            continue;
        }
        let action = match definition.name {
            "mail-window" => "app.mail".to_owned(),
            "calendar-window" => "app.calendar".to_owned(),
            "refresh" => "app.refresh".to_owned(),
            name => format!("win.{name}"),
        };
        app.set_accels_for_action(&action, definition.linux_keys());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two accounts number their contacts from 1: a card read for one is never taken for the other's.
    #[test]
    fn a_card_is_kept_with_its_account_and_its_id() {
        let card = ContactCard { id: 1, name: "Jane".to_owned(), ..ContactCard::default() };
        let read = Some(("user-a/1".to_owned(), CardRead { card, ..CardRead::default() }));
        let entry = |user: &str| Entry { user_id: user.to_owned(), id: 1, name: String::new(), emails: Vec::new(), whose: None };
        assert_eq!(entry("user-a").key(), "user-a/1");
        assert_ne!(entry("user-a").key(), entry("user-b").key());
        assert!(card_for(read.as_ref(), &entry("user-a").key()).is_some());
        assert!(card_for(read.as_ref(), &entry("user-b").key()).is_none());
        assert!(card_for(None, &entry("user-a").key()).is_none());
    }

    fn contact(user: &str, id: u64, name: &str) -> Entry {
        Entry { user_id: user.to_owned(), id, name: name.to_owned(), emails: vec![format!("{}@example.com", name.to_lowercase())], whose: None }
    }

    fn item_at(window: &ContactsWindow, at: u32) -> (String, glib::BoxedAnyObject) {
        let object = window.inner().selection.item(at).and_downcast::<glib::BoxedAnyObject>().expect("an item");
        let key = object.borrow::<Item>().entry.key();
        (key, object)
    }

    #[test]
    fn a_list_that_changes_by_a_contact_splices_that_and_nothing_else() {
        assert_eq!(changed_span(&[1, 2, 3], &[1, 2, 3]), (3, 0, 0));
        assert_eq!(changed_span(&[1, 2, 3], &[1, 9, 2, 3]), (1, 0, 1));
        assert_eq!(changed_span(&[1, 2, 3], &[1, 3]), (1, 1, 0));
        assert_eq!(changed_span(&[1, 2, 3], &[1, 9, 3]), (1, 1, 1));
        assert_eq!(changed_span(&[1, 2, 3], &[3, 2, 1]), (0, 3, 3));
        assert_eq!(changed_span(&[] as &[u8], &[1, 2]), (0, 0, 2));
        assert_eq!(changed_span(&[1, 1], &[1, 1, 1]), (2, 0, 1));
    }

    /// The list read again with one contact added and one changed: the rows that did not change keep their objects
    /// (so their rows, their pictures and the view's place), the sorted order is right, and what was selected stays.
    #[test]
    fn a_list_read_again_keeps_the_objects_of_the_rows_that_did_not_change() {
        crate::gtk_test::run("a_list_read_again_keeps_the_objects_of_the_rows_that_did_not_change", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.contacts").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = ContactsWindow::new(&app);
            let inner = window.inner();
            inner.entries.replace(vec![contact("u", 1, "Anna"), contact("u", 2, "Carl"), contact("u", 3, "Eve")].into());
            window.refresh();
            let before: Vec<(String, glib::BoxedAnyObject)> = (0..3).map(|at| item_at(&window, at)).collect();
            assert_eq!(before.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(), ["u/1", "u/2", "u/3"]);

            // Carl selected; Bo made, which moves Carl and Eve down; Eve renamed.
            window.choose(vec!["u/2".to_owned()]);
            inner.entries.replace(vec![contact("u", 1, "Anna"), contact("u", 4, "Bo"), contact("u", 2, "Carl"), contact("u", 3, "Evelyn")].into());
            window.refresh();
            let after: Vec<(String, glib::BoxedAnyObject)> = (0..4).map(|at| item_at(&window, at)).collect();
            assert_eq!(after.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(), ["u/1", "u/4", "u/2", "u/3"], "in order");
            let same = |key: &str| {
                let (old, new) = (before.iter().find(|(kept, _)| kept == key), after.iter().find(|(kept, _)| kept == key));
                old.zip(new).is_some_and(|((_, old), (_, new))| old == new)
            };
            assert!(same("u/1") && same("u/2"), "an unchanged row keeps its object");
            assert!(!same("u/3"), "a row that changed is made anew");
            assert_eq!(inner.store.n_items(), 4);
            assert!(inner.selection.is_selected(2) && inner.selection.selection().size() == 1, "Carl is still the one selected");
        });
    }

    /// The sidebar made again with a group's count changed keeps its rows and changes the number; with a group renamed
    /// it is built again.
    #[test]
    fn the_sidebar_changes_a_count_in_place_and_is_built_again_only_for_other_lines() {
        crate::gtk_test::run("the_sidebar_changes_a_count_in_place_and_is_built_again_only_for_other_lines", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.contacts.sidebar").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = ContactsWindow::new(&app);
            let group = |name: &str| SideLine::Group { key: "group:u/g".to_owned(), name: name.to_owned(), color: "#8080FF".to_owned() };
            let lines = vec![SideLine::All, SideLine::Heading("Groups".to_owned()), group("Friends")];
            let count = |window: &ContactsWindow| window.inner().sidebar.borrow().counts["group:u/g"].clone();
            window.apply_groups(&lines, &[("group:u/g".to_owned(), "2".to_owned())]);
            let (row, label) = (window.inner().sidebar.borrow().rows["group:u/g"].clone(), count(&window));
            assert_eq!(label.label(), "2");

            window.apply_groups(&lines, &[("group:u/g".to_owned(), "3".to_owned())]);
            assert_eq!(window.inner().sidebar.borrow().rows["group:u/g"], row, "the row stays");
            assert_eq!(label.label(), "3", "the count changes in place");

            let renamed = vec![SideLine::All, SideLine::Heading("Groups".to_owned()), group("Pals")];
            window.apply_groups(&renamed, &[("group:u/g".to_owned(), "3".to_owned())]);
            assert_ne!(window.inner().sidebar.borrow().rows["group:u/g"], row, "a renamed group is built again");
            assert_eq!(window.inner().groups.selected_row().map(|row| row.widget_name().to_string()).as_deref(), Some("all"));
        });
    }
    /// The groups hidden by the person stay hidden when the groups come again (a second account, a first group, the
    /// window made wide again), and shown when they were; what the window itself does with them is never kept.
    #[test]
    fn the_groups_hidden_by_the_person_stay_hidden() {
        crate::gtk_test::run("the_groups_hidden_by_the_person_stay_hidden", || {
            use cera_core::windows::Kind;
            let window = quiet_window("hidden-groups");
            let inner = window.inner();
            inner.has_sidebar.set(true);
            // Nothing chosen yet: with one account or bound ones the groups start collapsed (D-0076), with several
            // accounts of their own open.
            inner.sidebar_first.set(false);
            window.place_sidebar_as_kept();
            assert!(!inner.split.shows_sidebar(), "collapsed at first");
            inner.sidebar_first.set(true);
            window.place_sidebar_as_kept();
            assert!(inner.split.shows_sidebar(), "open at first");
            crate::window_state::keep_sidebar(Kind::Contacts, true);
            window.place_sidebar_as_kept();
            assert!(inner.split.shows_sidebar(), "shown until hidden");
            inner.sidebar_first.set(false);
            window.place_sidebar_as_kept();
            assert!(inner.split.shows_sidebar(), "what the person chose wins over the first sight");
            inner.sidebar_first.set(true);

            // The person hides them (F9, the toggle or Go To go through this property).
            inner.split.set_show_sidebar(false);
            assert!(!crate::window_state::get().layout(Kind::Contacts).sidebar_or(true), "kept");
            // The groups gone and back, as the contacts are read again with the first group made: still hidden.
            inner.has_sidebar.set(false);
            window.place_sidebar(false);
            inner.has_sidebar.set(true);
            window.place_sidebar_as_kept();
            assert!(!inner.split.shows_sidebar(), "hidden stays hidden");
            assert!(!crate::window_state::get().layout(Kind::Contacts).sidebar_or(true), "the window's own placing keeps nothing");

            // Shown again by the person.
            inner.split.set_show_sidebar(true);
            assert!(crate::window_state::get().layout(Kind::Contacts).sidebar_or(false));
            // Folded to a narrow window the groups go, and what the person chose is not lost by that.
            window.place_sidebar(false);
            assert!(crate::window_state::get().layout(Kind::Contacts).sidebar_or(false));
            // Mail's layout is not Contacts'.
            assert!(crate::window_state::get().layout(Kind::Mail).sidebar_or(true));
        });
    }

    fn quiet_window(name: &str) -> ContactsWindow {
        let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.contacts.{name}")).build();
        let _ = app.register(gio::Cancellable::NONE);
        ContactsWindow::new(&app)
    }

    fn spin_a_while() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The list header's search button shows the field on demand; the window never opens with the focus in it; Ctrl+F
    /// (Find Contacts) shows and focuses it; Escape empties and hides it and the list takes the focus back.
    #[test]
    fn the_search_button_shows_the_field_and_escape_hides_it() {
        crate::gtk_test::run("contacts_the_search_button_shows_the_field_and_escape_hides_it", || {
            let window = quiet_window("search");
            let inner = window.inner();
            inner.entries.replace(vec![contact("u", 1, "Anna"), contact("u", 2, "Carl")].into());
            window.refresh();
            window.window().present();
            spin_a_while();
            let _animations = crate::gtk_test::Animations::set(false);
            let toggle = inner.search_toggle.get().expect("the toggle").clone();
            let in_field = || {
                gtk::prelude::GtkWindowExt::focus(window.window()).is_some_and(|focus| focus == *inner.search.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&inner.search))
            };
            assert!(toggle.button().is_ancestor(&inner.list_header) && !toggle.in_sidebar(), "with no groups it is at the start of the list's header");
            assert!(toggle.pair_leads(false), "with no groups, search alone, and no toggle");
            assert!(inner.menu.is_ancestor(&inner.list_header) && !toggle.menu_in_sidebar(), "and the main menu at its end");
            inner.has_sidebar.set(true);
            inner.split.set_collapsed(false);
            inner.split.set_show_sidebar(true);
            inner.toggle.set_visible(true);
            assert!(toggle.in_sidebar() && toggle.menu_in_sidebar(), "with the groups in sight it is at the start of their header, the window's top left, the menu at its end");
            assert!(toggle.pair_leads(true), "search, then the groups' toggle, first in the groups' header");
            inner.split.set_show_sidebar(false);
            assert!(!toggle.in_sidebar() && toggle.button().is_ancestor(&inner.list_header), "the groups hidden: the start of the list's header");
            assert!(toggle.pair_leads(true), "the same pair, first in the list's header");
            assert!(toggle.after_pair_tooltip().is_some_and(|tip| tip.starts_with("New Contact")), "New Contact is the next thing, the list header's own first");
            assert!(!toggle.menu_in_sidebar() && inner.menu.is_ancestor(&inner.list_header), "and the menu at its end");
            inner.split.set_collapsed(true);
            inner.split.set_show_sidebar(true);
            assert!(toggle.in_sidebar() && toggle.menu_in_sidebar() && toggle.pair_leads(true), "folded, the groups over the list: the pair and the menu in their header, the same corner");
            inner.split.set_show_sidebar(false);
            assert!(!toggle.in_sidebar() && !toggle.menu_in_sidebar(), "folded, the groups away: both in the list's header");
            inner.split.set_collapsed(false);
            // The person's own choice, shown, is what the file keeps for the tests after this one.
            inner.split.set_show_sidebar(false);
            inner.split.set_show_sidebar(true);
            inner.has_sidebar.set(false);
            inner.toggle.set_visible(false);
            window.place_search_button();
            assert_eq!(toggle.button().tooltip_text().as_deref(), Some("Find Contacts (Ctrl+F)"));
            assert!(!toggle.is_shown() && !in_field(), "hidden at the start, with no focus in it");

            toggle.button().set_active(true);
            spin_a_while();
            assert!(toggle.is_shown() && in_field(), "the button shows it with the focus in it");
            toggle.button().set_active(false);
            spin_a_while();
            assert!(!toggle.is_shown() && !in_field());

            gio::prelude::ActionGroupExt::activate_action(window.window(), "find-contacts", None);
            spin_a_while();
            assert!(toggle.is_shown() && toggle.button().is_active() && in_field(), "Ctrl+F shows it and focuses it");
            inner.search.set_text("anna");
            spin_a_while();
            assert!(toggle.is_shown(), "words keep it shown");
            inner.search.emit_by_name::<()>("stop-search", &[]);
            spin_a_while();
            assert!(inner.search.text().is_empty() && !toggle.is_shown() && !in_field(), "Escape empties and hides it");
            assert!(gtk::prelude::GtkWindowExt::focus(window.window()).is_some_and(|focus| focus.is_ancestor(&inner.view) || focus == *inner.view.upcast_ref::<gtk::Widget>()), "the list has the focus");
            window.window().destroy();
        });
    }

    fn followed(id: u64) -> Followed {
        Followed { user_id: "u".to_owned(), id, remote_id: format!("remote-{id}") }
    }

    /// The empty page's title, when it is the page shown.
    fn page_of(window: &ContactsWindow) -> Option<String> {
        let stack = &window.inner().stack;
        (stack.visible_child_name().as_deref() == Some("empty"))
            .then(|| stack.child_by_name("empty").and_downcast::<adw::StatusPage>().map(|page| page.title().to_string()))
            .flatten()
    }

    /// A contact deleted elsewhere while it is shown: the card page says so in words with the way back, and a ring
    /// that draws the list again leaves the page as it is until the person goes back.
    #[test]
    fn a_contact_deleted_elsewhere_is_said_on_the_card_with_the_way_back() {
        crate::gtk_test::run("a_contact_deleted_elsewhere_is_said_on_the_card_with_the_way_back", || {
            let window = quiet_window("gone");
            let inner = window.inner();
            inner.entries.replace(vec![contact("u", 1, "Anna"), contact("u", 2, "Carl")].into());
            window.refresh();
            window.choose(vec!["u/1".to_owned()]);
            inner.followed.replace(Some(followed(1)));
            let card = ContactCard { id: 1, name: "Anna".to_owned(), ..ContactCard::default() };
            inner.read_card.replace(Some(("u/1".to_owned(), CardRead { card, ..CardRead::default() })));
            assert_eq!(inner.selected.borrow().as_deref(), Some("u/1"));

            // The store rang without Anna: the window lets go of her, and says so.
            inner.entries.replace(vec![contact("u", 2, "Carl")].into());
            let name = window.deleted_elsewhere(&followed(1));
            assert_eq!(name.as_deref(), Some("Anna"), "named as the list called her");
            assert!(inner.followed.borrow().is_none());
            window.refresh();
            window.show_gone(name.unwrap_or_default());
            assert!(inner.card.shows_gone());
            assert!(inner.selected.borrow().is_none() && inner.chosen.borrow().is_empty());
            window.refresh();
            assert!(inner.card.shows_gone(), "a ring does not take the page away");

            window.back_from_gone();
            assert!(inner.gone.borrow().is_none());
            assert!(!inner.card.shows_gone(), "back to the list's own page");
        });
    }

    /// Proton's refresh numbers every contact anew: the selection, the card read, a form's contact and what Ctrl+Z
    /// would take back follow the contact by the new local ID.
    #[test]
    fn a_contact_numbered_anew_by_protons_refresh_is_followed_to_its_new_id() {
        crate::gtk_test::run("a_contact_numbered_anew_by_protons_refresh_is_followed_to_its_new_id", || {
            let window = quiet_window("renumbered");
            let inner = window.inner();
            inner.entries.replace(vec![contact("u", 1, "Anna"), contact("u", 2, "Carl")].into());
            window.refresh();
            window.choose(vec!["u/1".to_owned()]);
            inner.followed.replace(Some(followed(1)));
            let card = ContactCard { id: 1, name: "Anna".to_owned(), ..ContactCard::default() };
            inner.read_card.replace(Some(("u/1".to_owned(), CardRead { card, ..CardRead::default() })));
            inner.editing.replace(Some(edit::Editing { id: Some(1), user_id: "u".to_owned(), ..edit::Editing::default() }));
            inner.undos.borrow_mut().push(edit::Kept { undo: edit::Undo::Made { user_id: "u".to_owned(), id: 1, fields: Box::default() }, at: std::time::Instant::now() });
            inner.undos.borrow_mut().push(edit::Kept { undo: edit::Undo::Made { user_id: "u".to_owned(), id: 2, fields: Box::default() }, at: std::time::Instant::now() });

            window.renumbered(&followed(1), 7);
            inner.entries.replace(vec![contact("u", 7, "Anna"), contact("u", 8, "Carl")].into());
            window.refresh();
            assert_eq!(inner.selected.borrow().as_deref(), Some("u/7"));
            assert_eq!(*inner.chosen.borrow(), ["u/7"]);
            assert_eq!(inner.followed.borrow().as_ref().map(Followed::key).as_deref(), Some("u/7"));
            assert_eq!(inner.followed.borrow().as_ref().map(|followed| followed.remote_id.as_str()), Some("remote-1"), "Proton's ID is the same");
            let read = inner.read_card.borrow();
            assert!(matches!(&*read, Some((key, read)) if key == "u/7" && read.card.id == 7), "the card read follows");
            assert_eq!(inner.editing.borrow().as_ref().and_then(|editing| editing.id), Some(7), "the form saves into the contact's new ID");
            let moved: Vec<u64> = inner.undos.borrow().iter().map(|undo| undo.undo.contact().1).collect();
            assert_eq!(moved, [7, 2], "only the followed contact's undo moves");
            assert!(inner.selection.is_selected(0) && inner.selection.selection().size() == 1, "still selected in the list");
        });
    }

    /// A form whose contact was deleted elsewhere says so above the fields, keeps what was typed, offers Save as New
    /// Contact and Discard, and cannot save into the contact; Save as New Contact makes the form a new contact's.
    #[test]
    fn a_form_whose_contact_was_deleted_elsewhere_says_so_and_keeps_what_was_typed() {
        crate::gtk_test::run("a_form_whose_contact_was_deleted_elsewhere_says_so_and_keeps_what_was_typed", || {
            let window = quiet_window("form-gone");
            let inner = window.inner();
            inner.form.set_accounts(&[("u".to_owned(), "Jane".to_owned())], 0);
            inner.form.fill(&cera_core::contacts::ContactFields { name: "Anna".to_owned(), ..Default::default() });
            inner.editing.replace(Some(edit::Editing { id: Some(1), user_id: "u".to_owned(), ..edit::Editing::default() }));
            inner.undos.borrow_mut().push(edit::Kept { undo: edit::Undo::Made { user_id: "u".to_owned(), id: 1, fields: Box::default() }, at: std::time::Instant::now() });

            window.contact_deleted("u", 1);
            let said = inner.form.elsewhere_shown().expect("the form says so");
            assert!(said.contains("“Anna” was deleted on another device") && said.contains("Save as New Contact") && said.contains("Discard"), "{said}");
            assert!(inner.undos.borrow().is_empty(), "what Ctrl+Z would take back of it is gone");
            assert!(!inner.buttons.save.is_sensitive(), "nothing is saved into it");
            assert_eq!(inner.form.fields().map(|fields| fields.name).as_deref(), Ok("Anna"), "what was typed stays");
            window.save_contact();
            assert!(window.is_editing(), "Save does nothing for a contact that is gone");

            window.save_as_new();
            let editing = inner.editing.borrow().clone().expect("still editing");
            assert_eq!(editing.id, None, "a new contact's form now");
            assert_eq!(editing.elsewhere, edit::Elsewhere::Nothing);
            assert!(inner.form.elsewhere_shown().is_none());
            assert_eq!(inner.card_page.title(), "New Contact");
        });
    }

    /// A form whose contact changed elsewhere says so, and stops saying so when the store is as the form was filled.
    #[test]
    fn a_form_whose_contact_changed_elsewhere_says_so_and_the_card_it_was_filled_from_does_not() {
        crate::gtk_test::run("a_form_whose_contact_changed_elsewhere_says_so_and_the_card_it_was_filled_from_does_not", || {
            let window = quiet_window("form-changed");
            let inner = window.inner();
            let card = ContactCard { id: 1, name: "Anna".to_owned(), phones: vec!["+45 1234".to_owned()], ..ContactCard::default() };
            inner.form.fill(&cera_core::contacts::ContactFields::from(card.clone()));
            inner.editing.replace(Some(edit::Editing { id: Some(1), user_id: "u".to_owned(), ..edit::Editing::default() }));
            let entry = contact("u", 1, "Anna");
            let read = |card: &ContactCard| CardRead { card: card.clone(), ..CardRead::default() };

            window.changed_elsewhere(&entry, &read(&card));
            assert!(inner.form.elsewhere_shown().is_none(), "the card the form was filled from changes nothing");
            let other = ContactCard { phones: vec!["+45 9999".to_owned()], ..card.clone() };
            window.changed_elsewhere(&entry, &read(&other));
            let said = inner.form.elsewhere_shown().expect("the form says so");
            assert!(said.contains("“Anna” was changed on another device") && !said.contains("Discard"), "{said}");
            assert_eq!(inner.editing.borrow().as_ref().map(|editing| editing.elsewhere), Some(edit::Elsewhere::Changed));
            assert_eq!(inner.form.shown().phones, ["+45 1234"], "the form's base is what the person was shown: the merge needs it");

            // The save's own writes ring the store too, and are not "elsewhere".
            inner.editing.borrow_mut().as_mut().expect("editing").saving = true;
            window.changed_elsewhere(&entry, &read(&card));
            assert_eq!(inner.editing.borrow().as_ref().map(|editing| editing.elsewhere), Some(edit::Elsewhere::Changed));
            inner.editing.borrow_mut().as_mut().expect("editing").saving = false;
            window.changed_elsewhere(&entry, &read(&card));
            assert!(inner.form.elsewhere_shown().is_none(), "changed back, nothing to say");
        });
    }

    /// A group with no contacts says so in its own words, not the account's.
    #[test]
    fn a_group_with_no_contacts_says_so() {
        crate::gtk_test::run("a_group_with_no_contacts_says_so", || {
            let window = quiet_window("empty-group");
            let inner = window.inner();
            inner.entries.replace(vec![contact("u", 1, "Anna")].into());
            window.refresh();
            assert_eq!(page_of(&window), None, "a list, not the empty page");
            inner.filter.replace(Filter::Group { user_id: "u".to_owned(), id: "g".to_owned(), members: HashSet::new() });
            window.refresh();
            assert_eq!(page_of(&window).as_deref(), Some("No Contacts in This Group"));
            inner.filter.replace(Filter::All);
            inner.entries.replace(Book::default());
            window.refresh();
            assert_eq!(page_of(&window).as_deref(), Some("No Contacts"));
        });
    }

    /// Tab goes round the groups, the list and the card, and Shift+Tab the other way, never to a header's button; an area
    /// not in sight (the groups hidden, no card drawn) is skipped.
    #[test]
    fn tab_goes_between_the_groups_and_the_list() {
        crate::gtk_test::run("tab_goes_between_the_groups_and_the_list", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = quiet_window("tab-areas");
            let inner = window.inner();
            inner.entries.replace(vec![contact("u", 1, "Anna"), contact("u", 2, "Carl")].into());
            window.refresh();
            window.present();
            inner.window.set_default_size(1000, 600);
            inner.split.set_collapsed(false);
            inner.split.set_show_sidebar(true);
            window.update_groups();
            spin_a_while();
            window.choose(vec!["u/2".to_owned()]);
            spin_a_while();
            let shown = || gtk::prelude::GtkWindowExt::focus(&inner.window);
            let at = || shown().and_then(|focus| inner.areas.index_of(&focus));
            let tab = |shift: bool| {
                let (key, state) = if shift { (gtk::gdk::Key::ISO_Left_Tab, gtk::gdk::ModifierType::SHIFT_MASK) } else { (gtk::gdk::Key::Tab, gtk::gdk::ModifierType::empty()) };
                crate::gtk_test::press(&inner.window, key, state);
            };
            inner.areas.enter(1);
            assert_eq!(at(), Some(1), "the list");
            tab(true);
            assert_eq!(at(), Some(0), "Shift+Tab: the groups");
            tab(false);
            assert_eq!(at(), Some(1), "Tab: the list again, on its row");
            tab(false);
            // No contact's card is drawn here (it is read from the core): Tab goes past it, never to a header's button.
            assert_eq!(at(), Some(0), "Tab: round to the groups, past the card that is not shown");
            // The groups hidden (F9): skipped.
            inner.split.set_show_sidebar(false);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while inner.groups.is_mapped() && std::time::Instant::now() < until {
                glib::MainContext::default().iteration(false);
            }
            assert!(!inner.groups.is_mapped(), "the groups are hidden");
            inner.areas.enter(1);
            tab(true);
            assert_eq!(at(), Some(1), "with the groups hidden and no card, Shift+Tab stays in the list");
            window.window().destroy();
        });
    }
}
