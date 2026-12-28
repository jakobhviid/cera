//! The messages of a place, one account's or every open account's merged, newest first (conversations where the
//! account's Proton setting lists them so): a list fed by the core's feed
//! (`cera_core::views::feed`), which wakes the window once when something changed and gives the changes by place, so
//! the list changes only what changed and keeps its scroll, focus and a screen reader's place.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::views::feed::{Feed, FeedRow, Taken};
use cera_core::states::ListState;
use cera_core::views::live::MergedView;
use cera_core::finding::{CONTENT_NOTE, CONTENT_NOTE_ON, Query};
use cera_core::views::shape::Shape;
use gtk::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gio, glib};

use crate::mail_window::MailWindow;
use crate::states;
use crate::tasks;

/// Rows asked for at a time: about two screens of a tall window.
const PAGE: usize = 50;

/// What a list shows: places, shaped (DESIGN.md, "The list": Filter and Sort By), or Proton's search for a query, in
/// each account over every mailbox or in the place given (DESIGN.md, "Search").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Places(Shape),
    Search { query: Query, places: Vec<Option<u64>>, narrow: bool },
}

/// A row as the list finds it again: its account's place in the list's places, its ID, and whether a conversation.
pub type RowKey = (usize, u64, bool);

pub fn key_of(row: &FeedRow) -> RowKey {
    (row.account, row.row.id, row.row.conversation)
}

/// The row to select once rows leave the list (DESIGN.md, "Go To and the keyboard", the triage flow): `next` once
/// none of `leaving` is listed any more and `next` is.
struct Follow {
    next: RowKey,
    leaving: Vec<RowKey>,
    /// Changes waited through; a follow that never comes true ends.
    waited: u8,
}

/// A conversation shown while its list is made anew (a filter changed, the rows drawn again): selected again in the
/// new list's first answer, or given up on, if it is not there.
struct Keeping {
    key: RowKey,
    missing: Box<dyn Fn()>,
}

/// The list, and the feed that keeps it current; dropping it closes the feed.
pub struct MessageList {
    widget: gtk::Stack,
    empty: adw::StatusPage,
    store: gio::ListStore,
    view: gtk::ListView,
    selection: gtk::MultiSelection,
    places: Rc<Vec<(Arc<OpenAccount>, u64)>>,
    follow: Rc<RefCell<Option<Follow>>>,
    /// The row whose conversation the pane keeps through this list being made anew, and what to do if the list's first
    /// answer has no such row.
    keeping: Rc<RefCell<Option<Keeping>>>,
    _feed: Rc<std::cell::RefCell<Option<Feed>>>,
}

impl MessageList {
    /// The list of `places`, each an account's place, merged; `names` names each place's account on its rows (none
    /// with one account open, ARCHITECTURE.md, "Accounts"); with `recipients`, rows name who the mail went to.
    /// `chosen` is told the rows the person selects, each with its place's position in `places`, each time they
    /// change.
    /// For search results, `places` are the accounts searched, each with no place (0).
    pub fn new(
        window: &MailWindow,
        places: Vec<(Arc<OpenAccount>, u64)>,
        names: Vec<Option<String>>,
        recipients: bool,
        source: Source,
        chosen: impl Fn(&[FeedRow]) + 'static,
    ) -> Self {
        let store = gio::ListStore::new::<RowObject>();
        let names = Rc::new(names);
        let late_names = Rc::clone(&names);
        let accounts = Rc::new(places.iter().map(|(account, _)| Arc::clone(account)).collect::<Vec<_>>());
        let places = Rc::new(places);
        let selection = gtk::MultiSelection::new(Some(store.clone()));
        // The window hears each change of the selection; GTK says nothing when selected rows leave the store, so the
        // list also checks after each of the feed's changes.
        let told: Rc<RefCell<Vec<RowKey>>> = Rc::default();
        let tell: Rc<dyn Fn(&gtk::MultiSelection)> = {
            let told = Rc::clone(&told);
            Rc::new(move |selection: &gtk::MultiSelection| {
                let rows = selected_rows(selection);
                let keys: Vec<RowKey> = rows.iter().map(key_of).collect();
                if *told.borrow() != keys || keys.is_empty() {
                    told.replace(keys);
                    chosen(&rows);
                }
            })
        };
        {
            let tell = Rc::clone(&tell);
            selection.connect_selection_changed(move |selection, _, _| tell(selection));
        }
        let row_menus = RowMenus::new(window.clone(), selection.clone());
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&factory(names, accounts, recipients, Rc::clone(&row_menus)))
            .build();
        {
            let row_menus = Rc::clone(&row_menus);
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, modifiers| row_menus.key(key, modifiers));
            list.add_controller(keys);
        }
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label("Messages")]);
        let scrolled = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();

        let empty = match &source {
            Source::Search { narrow: true, .. } => {
                states::page("system-search-symbolic", "No Results", Some("Proton searched the subjects, senders and recipients here."))
            }
            Source::Search { .. } => states::page(
                "system-search-symbolic",
                "No Results",
                Some("Proton searched the subjects, senders and recipients of every mailbox."),
            ),
            Source::Places(shape) if !shape.is_default() => {
                states::page("mail-unread-symbolic", "No Messages", Some("Nothing here matches the filter."))
            }
            Source::Places(_) => states::page("mail-unread-symbolic", "No Messages", None),
        };
        // A list read from the store before it holds the whole place says so, so a partial order is never taken for
        // the whole (DESIGN.md, "Sorting is Cera's").
        let note = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .margin_start(12)
            .margin_end(12)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        note.add_css_class("dimmed");
        note.add_css_class("caption");
        // Over search results, what Proton searched (DESIGN.md, "Search"): never what messages say.
        let searching = matches!(source, Source::Search { .. });
        // What a search's note says when nothing else is said there: what was searched.
        let search_note = Rc::new(RefCell::new(CONTENT_NOTE));
        if let Source::Search { query, .. } = &source {
            note.set_label(CONTENT_NOTE);
            note.set_visible(true);
            // With Search Message Content on for an account searched, words alone are looked for in its index too.
            let indexed = query.searches_index(&jiff::Zoned::now());
            let accounts: Vec<_> = places.iter().filter(|_| indexed).map(|(account, _)| Arc::clone(account)).collect();
            let (shown_note, said) = (note.downgrade(), Rc::clone(&search_note));
            tasks::run(
                async move {
                    for account in accounts {
                        if account.searches_content().await {
                            return true;
                        }
                    }
                    false
                },
                move |content| {
                    if !content {
                        return;
                    }
                    said.replace(CONTENT_NOTE_ON);
                    if let Some(note) = shown_note.upgrade()
                        && note.label() == CONTENT_NOTE
                    {
                        note.set_label(CONTENT_NOTE_ON);
                    }
                },
            );
        }
        // Offline, or Proton stopped by Cera's own guard: the list shows what this computer has, said once by the
        // window's banner (`MailWindow::hold`) rather than in a toast for each failed page (DESIGN.md, "Offline, and
        // when Cera stops asking").
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        column.append(&note);
        column.append(&scrolled);
        let widget = gtk::Stack::new();
        widget.add_named(&crate::states::waiting("Loading…"), Some("loading"));
        widget.add_named(&column, Some("list"));
        widget.add_named(&empty, Some("empty"));
        // The list's page at once, empty; the spinner only if the store has said nothing after a moment, so a list that
        // the store answers at once never flashes it (DESIGN.md, "The list").
        widget.set_visible_child_name("list");
        let answered = Rc::new(Cell::new(false));
        crate::mail_window::spinner_unless_answered(&widget, &answered);

        // A list made anew starts with no hold and no indicator of the one before.
        window.hold(None);
        window.updating(false);
        let first_asked = Rc::new(Cell::new(false));
        let places_failed = Rc::clone(&places);
        let feed: Rc<std::cell::RefCell<Option<Feed>>> = Rc::default();
        let follow: Rc<RefCell<Option<Follow>>> = Rc::default();
        let keeping: Rc<RefCell<Option<Keeping>>> = Rc::default();
        let (woken, wakes) = async_channel::unbounded::<()>();
        let slot = Rc::clone(&feed);
        let window = window.clone();
        let shown = widget.clone();
        let view = list.clone();
        let store_kept = store.clone();
        let (following, opening, keeps) = (Rc::clone(&follow), places.to_vec(), Rc::clone(&keeping));
        let (told_after, tell_after, selection_after) = (Rc::clone(&told), Rc::clone(&tell), selection.clone());
        tasks::run(
            async move {
                // Every account's view at once, in the list's order: the same first page each, asked together
                // (review-mail-robustness.md, P1).
                let now = jiff::Zoned::now();
                let opened = futures::future::join_all(opening.iter().enumerate().map(|(at, (account, place))| {
                    let (source, now) = (&source, &now);
                    async move {
                        match source {
                            Source::Places(shape) => account.open_shaped(*place, PAGE, *shape).await,
                            Source::Search { query, places, .. } => {
                                account.open_search(query, places.get(at).copied().flatten(), PAGE, now).await
                            }
                        }
                    }
                }))
                .await;
                let views = opened.into_iter().collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
                let wake = move || {
                    let _ = woken.try_send(());
                };
                let merged = match source {
                    Source::Places(shape) => MergedView::shaped(views, shape),
                    Source::Search { .. } => MergedView::new(views),
                };
                Ok::<_, String>(Feed::new(merged, wake))
            },
            move |made| match made {
                Ok(made) => {
                    slot.replace(Some(made));
                    let feed = Rc::downgrade(&slot);
                    let answered = Rc::clone(&answered);
                    glib::spawn_future_local(async move {
                        while wakes.recv().await.is_ok() {
                            let Some(feed) = feed.upgrade() else { break };
                            let Some(taken) = feed.borrow().as_ref().map(Feed::take) else { break };
                            let (complete, held) = (taken.complete, taken.held);
                            // Past the first paint's deadline, an account that has brought nothing yet is named
                            // under the list (DESIGN.md, "The list"); its rows come in where they belong.
                            let late: Vec<String> =
                                taken.late.iter().filter_map(|at| late_names.get(*at).cloned().flatten()).collect();
                            match taken.partial {
                                _ if !late.is_empty() => {
                                    note.set_label(&format!("Still loading the mail of {}…", late.join(" and ")));
                                    note.set_visible(true);
                                }
                                Some((have, total)) => {
                                    note.set_label(&format!(
                                        "Sorted from the {have} of {total} on this computer so far; the rest are still coming."
                                    ));
                                    note.set_visible(true);
                                }
                                None => {
                                    if searching {
                                        note.set_label(&search_note.borrow());
                                    }
                                    note.set_visible(searching);
                                }
                            }
                            window.hold(held);
                            // Asked afresh over rows the store held: "Updating…" once it is slow. Only the first ask:
                            // more rows on scrolling have their own spinner at the foot.
                            window.updating(taken.asking && store.n_items() > 0 && !first_asked.get());
                            if !taken.asking {
                                first_asked.set(true);
                            }
                            for failed in &taken.failed {
                                let said = places_failed.get(failed.account).is_some_and(|(account, _)| window.note(account, &failed.error));
                                if !said {
                                    window.toast(&format!("Some mail could not load: {}", failed.error));
                                }
                            }
                            // A list at its top stays there as rows come in above the ones shown.
                            let at_top = view.vadjustment().is_none_or(|adjustment| adjustment.value() <= 0.0);
                            let focused = list_has_focus(&view);
                            let moved = apply_keeping_selection(&store, &selection_after, taken);
                            if let (true, Some(at)) = (focused, moved) {
                                // The row being read moved: the keyboard's focus goes with it.
                                view.scroll_to(at, gtk::ListScrollFlags::FOCUS, None);
                            }
                            if at_top && store.n_items() > 0 {
                                view.scroll_to(0, gtk::ListScrollFlags::NONE, None);
                            }
                            if (store.n_items() > 0 || complete)
                                && let Some(keep) = keeps.borrow_mut().take()
                            {
                                let at = (0..store.n_items())
                                    .find(|&at| store.item(at).and_downcast::<RowObject>().is_some_and(|object| key_of(&object.row()) == keep.key));
                                match at {
                                    Some(at) => select_at(&view, at),
                                    None => (keep.missing)(),
                                }
                            }
                            follow_now(&store, &view, &following);
                            if *told_after.borrow() != selected_rows(&selection_after).iter().map(key_of).collect::<Vec<_>>() {
                                tell_after(&selection_after);
                            }
                            // Rows still to come: the page stays as it is (the spinner if it came, else the empty list).
                            match ListState::of(store.n_items() as usize, complete, held) {
                                ListState::Empty => shown.set_visible_child_name("empty"),
                                // Held (offline), a list with nothing yet is not "No Messages": it says why.
                                ListState::Held(held) => {
                                    if let Some(old) = shown.child_by_name("held") {
                                        shown.remove(&old);
                                    }
                                    shown.add_named(&crate::states::held_page(held), Some("held"));
                                    shown.set_visible_child_name("held");
                                }
                                ListState::Loading => {}
                                ListState::Rows => shown.set_visible_child_name("list"),
                            }
                            if store.n_items() > 0 || complete {
                                // The first look, timed from the process's start, for measuring it (the log only).
                                if store.n_items() > 0 && !answered.get() {
                                    let started = std::fs::metadata("/proc/self").and_then(|process| process.modified()).ok();
                                    let since = started.and_then(|at| at.elapsed().ok()).map(|since| since.as_millis());
                                    tracing::info!(rows = store.n_items(), since_start_ms = since, "a list's first rows are on screen");
                                }
                                answered.set(true);
                            }
                            // A list shorter than a page asks for more until the inbox has no more to give.
                            if !complete
                                && (store.n_items() as usize) < PAGE
                                && let Some(feed) = feed.borrow().as_ref()
                            {
                                feed.more();
                            }
                        }
                    });
                }
                Err(problem) => {
                    answered.set(true);
                    shown.set_visible_child_name("empty");
                    window.toast(&format!("The mailbox could not open: {problem}"));
                }
            },
        );
        let asks = Rc::downgrade(&feed);
        scrolled.connect_edge_reached(move |_, edge| {
            if edge == gtk::PositionType::Bottom
                && let Some(feed) = asks.upgrade()
                && let Some(feed) = feed.borrow().as_ref()
            {
                feed.more();
            }
        });
        Self { widget, empty, store: store_kept, view: list, selection, places, follow, keeping, _feed: feed }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.widget
    }

    /// A button on the empty page, for what to do instead: "Search All Mailboxes" when a narrow search found nothing.
    pub fn offer(&self, label: &str, offered: impl Fn() + 'static) {
        let button = gtk::Button::builder().label(label).halign(gtk::Align::Center).build();
        button.add_css_class("pill");
        button.add_css_class("suggested-action");
        button.connect_clicked(move |_| offered());
        self.empty.set_child(Some(&button));
    }

    /// Calls `activated` when a row is activated: Return, or a double click.
    pub fn on_activated(&self, activated: impl Fn() + 'static) {
        self.view.connect_activate(move |_, _| activated());
    }

    /// The keyboard's focus in the list, as after Go To opened its mailbox.
    pub fn focus(&self) {
        self.view.grab_focus();
    }

    /// No row selected.
    pub fn unselect(&self) {
        self.selection.unselect_all();
    }

    /// The rows selected, in the list's order.
    pub fn selected(&self) -> Vec<FeedRow> {
        selected_rows(&self.selection)
    }

    /// `typed` is told a letter or digit typed while the list has the focus, with no Ctrl or Alt: Go To opens with it,
    /// as Vox Nubis's list does.
    pub fn on_typed(&self, typed: impl Fn(&str) + 'static) {
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let held = gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK | gtk::gdk::ModifierType::SUPER_MASK;
            match key.to_unicode() {
                Some(letter) if letter.is_alphanumeric() && !modifiers.intersects(held) => {
                    typed(&letter.to_string());
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.view.add_controller(keys);
    }

    /// Each account's place the list shows, by the account's place in it.
    pub fn places(&self) -> Rc<Vec<(Arc<OpenAccount>, u64)>> {
        Rc::clone(&self.places)
    }

    /// Rows `leaving` are about to go (archived, moved): once they have, the row Preferences' After Archiving or
    /// Deleting says is selected (DESIGN.md, the triage flow: Next by default, the one before at the list's end;
    /// Previous; or Back to the List, nothing selected).
    pub fn select_after(&self, leaving: &[RowKey]) {
        let keys: Vec<RowKey> = (0..self.store.n_items()).filter_map(|at| self.key_at(at)).collect();
        let positions: Vec<usize> = keys.iter().enumerate().filter(|(_, key)| leaving.contains(key)).map(|(at, _)| at).collect();
        if positions.is_empty() {
            return;
        }
        let after = crate::settings::get().after_move;
        if after == cera_core::preferences::AfterMove::List {
            self.follow.replace(None);
            self.unselect();
            return;
        }
        let next = after.pick(keys.len(), &positions);
        self.follow.replace(next.map(|at| Follow { next: keys[at], leaving: leaving.to_vec(), waited: 0 }));
    }

    /// The conversation of the row `key` stays in the pane while this list is made: the row is selected again in the
    /// list's first answer (the pane is left as it is), and `missing` is called if that answer has no such row.
    pub fn keep_reading(&self, key: RowKey, missing: impl Fn() + 'static) {
        self.keeping.replace(Some(Keeping { key, missing: Box::new(missing) }));
    }

    /// Selects `key` once it is listed (again): a row an undo brought back.
    pub fn select_when_listed(&self, key: RowKey) {
        self.follow.replace(Some(Follow { next: key, leaving: Vec::new(), waited: 0 }));
        follow_now(&self.store, &self.view, &self.follow);
    }

    /// Selects the next (or previous) row, or the next unread one: from the last row selected going down, the first
    /// going up. False when there is none.
    pub fn step(&self, forward: bool, unread: bool) -> bool {
        let count = self.store.n_items();
        let selected = self.selection.selection();
        let from = match (selected.size(), forward) {
            (0, true) => None,
            (0, false) => Some(count),
            (_, true) => Some(selected.maximum()),
            (_, false) => Some(selected.minimum()),
        };
        let wanted = |at: u32| !unread || self.row_at(at).is_some_and(|row| row.row.unread);
        let found = if forward {
            let start = from.map_or(0, |at| at + 1);
            (start..count).find(|&at| wanted(at))
        } else {
            (0..from.unwrap_or(count)).rev().find(|&at| wanted(at))
        };
        let Some(at) = found else { return false };
        select_at(&self.view, at);
        true
    }

    fn row_at(&self, at: u32) -> Option<FeedRow> {
        self.store.item(at).and_downcast::<RowObject>().map(|object| object.row())
    }

    fn key_at(&self, at: u32) -> Option<RowKey> {
        self.row_at(at).map(|row| key_of(&row))
    }
}

/// The row context menus, their row widgets and the row last used for the keyboard's menu.
struct RowMenus {
    window: MailWindow,
    selection: gtk::MultiSelection,
    items: RefCell<HashMap<u32, glib::WeakRef<gtk::ListItem>>>,
    focused: Cell<Option<u32>>,
}

impl RowMenus {
    fn new(window: MailWindow, selection: gtk::MultiSelection) -> Rc<Self> {
        let this = Rc::new(Self {
            window,
            selection: selection.clone(),
            items: RefCell::new(HashMap::new()),
            focused: Cell::new(None),
        });
        let weak = Rc::downgrade(&this);
        selection.connect_selection_changed(move |selection, position, _| {
            if let Some(this) = weak.upgrade() {
                let selected = selection.selection();
                let at = if selection.is_selected(position) {
                    Some(position)
                } else if selected.is_empty() {
                    None
                } else {
                    Some(selected.minimum())
                };
                this.focused.set(at);
            }
        });
        this
    }

    /// Registers a row widget and its pointer controller. `ListItem` is recycled, so look it up again on each event.
    fn attach(self: &Rc<Self>, item: &gtk::ListItem, row: &gtk::Box) {
        self.items.borrow_mut().insert(item.position(), item.downgrade());
        let weak = Rc::downgrade(self);
        item.connect_position_notify(move |item| {
            if let Some(this) = weak.upgrade() {
                this.items.borrow_mut().insert(item.position(), item.downgrade());
            }
        });
        let weak = Rc::downgrade(self);
        let item_weak = item.downgrade();
        let click = gtk::GestureClick::builder()
            .button(gtk::gdk::BUTTON_SECONDARY)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        click.connect_pressed(move |gesture, _, x, y| {
            let (Some(this), Some(item)) = (weak.upgrade(), item_weak.upgrade()) else { return };
            if this.pointer(&item, (x, y)) {
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        row.add_controller(click);
    }

    /// Handles the Menu key and Shift+F10 while the list has the focus.
    fn key(&self, key: gtk::gdk::Key, modifiers: gtk::gdk::ModifierType) -> glib::Propagation {
        let wanted = key == gtk::gdk::Key::Menu
            || (key == gtk::gdk::Key::F10 && modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK));
        if wanted && self.open_focused() {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    }

    /// A right click selects an unselected row alone before showing the menu for the selection.
    fn pointer(&self, item: &gtk::ListItem, at: (f64, f64)) -> bool {
        let position = item.position();
        if !self.selection.is_selected(position) {
            self.window.skip_read_on_next_open();
            let _ = self.selection.select_item(position, true);
        }
        self.focused.set(Some(position));
        self.open(item, Some(at))
    }

    fn open_focused(&self) -> bool {
        if selected_rows(&self.selection).is_empty() {
            return false;
        }
        let Some(item) = self.focused_item() else { return false };
        self.open(&item, None)
    }

    fn focused_item(&self) -> Option<gtk::ListItem> {
        if let Some(item) = self.focused.get().and_then(|at| self.item_at(at)) {
            return Some(item);
        }
        let selected = self.selection.selection();
        if selected.is_empty() {
            return None;
        }
        self.item_at(selected.minimum())
    }

    fn item_at(&self, at: u32) -> Option<gtk::ListItem> {
        let item = {
            let items = self.items.borrow();
            items.get(&at)?.upgrade()?
        };
        (item.position() == at).then_some(item)
    }

    /// Shows the shared triage model at the pointer or on the focused row.
    fn open(&self, item: &gtk::ListItem, at: Option<(f64, f64)>) -> bool {
        let rows = selected_rows(&self.selection);
        let Some(row) = item.child() else { return false };
        if rows.is_empty() {
            return false;
        }
        let model = self.window.row_menu(&rows);
        let popover = gtk::PopoverMenu::from_model(Some(&model));
        popover.set_parent(&row);
        popover.set_has_arrow(false);
        if let Some((x, y)) = at {
            popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        }
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
        true
    }
}

/// The rows selected in `selection`, in the list's order.
fn selected_rows(selection: &gtk::MultiSelection) -> Vec<FeedRow> {
    let set = selection.selection();
    (0..set.size())
        .filter_map(|nth| u32::try_from(nth).ok())
        .filter_map(|nth| selection.item(set.nth(nth)).and_downcast::<RowObject>())
        .map(|object| object.row())
        .collect()
}

/// Whether the keyboard's focus is in the list.
fn list_has_focus(view: &gtk::ListView) -> bool {
    view.root().and_then(|root| root.focus()).is_some_and(|focused| focused.is_ancestor(view) || focused == *view)
}

/// Selects the row at `at` alone and shows it; the keyboard's focus moves to it only if it was in the list already,
/// so keys pressed while reading keep reading.
fn select_at(view: &gtk::ListView, at: u32) {
    let focus = list_has_focus(view);
    let flags = if focus { gtk::ListScrollFlags::SELECT | gtk::ListScrollFlags::FOCUS } else { gtk::ListScrollFlags::SELECT };
    view.scroll_to(at, flags, None);
}

/// Selects the row a [`Follow`] waits for, once its time has come.
fn follow_now(store: &gio::ListStore, view: &gtk::ListView, follow: &RefCell<Option<Follow>>) {
    let mut kept = follow.borrow_mut();
    let Some(waiting) = kept.as_mut() else { return };
    let keys: Vec<RowKey> =
        (0..store.n_items()).filter_map(|at| store.item(at).and_downcast::<RowObject>()).map(|object| key_of(&object.row())).collect();
    let gone = !keys.iter().any(|key| waiting.leaving.contains(key));
    let found = keys.iter().position(|key| *key == waiting.next);
    match (gone, found) {
        (true, Some(at)) => {
            kept.take();
            drop(kept);
            select_at(view, at as u32);
        }
        _ => {
            waiting.waited += 1;
            if waiting.waited > 20 {
                kept.take();
            }
        }
    }
}

/// [`apply`], keeping the selection through rows that moved. The feed reports a row that moved (a new message in the
/// conversation read, a conversation read under Unread First, a reply sent from Sent) as removed from its old place and
/// inserted at its new one, and the selection goes with the removed row; the rows that were selected and are still
/// listed are selected again, so the pane shows what it showed (and tells nothing: the window is told only when the
/// keys selected differ from the ones it was told). Rows that really left stay unselected. Returns the first of the
/// rows selected again, where the list shows it now, when the selection had to be restored.
fn apply_keeping_selection(store: &gio::ListStore, selection: &gtk::MultiSelection, taken: Taken) -> Option<u32> {
    let kept: Vec<RowKey> = selected_rows(selection).iter().map(key_of).collect();
    apply(store, taken);
    if kept.is_empty() {
        return None;
    }
    let now: Vec<RowKey> = selected_rows(selection).iter().map(key_of).collect();
    if now == kept {
        return None;
    }
    let mut first = None;
    for at in 0..store.n_items() {
        let Some(object) = store.item(at).and_downcast::<RowObject>() else { continue };
        if kept.contains(&key_of(&object.row())) {
            selection.select_item(at, false);
            first.get_or_insert(at);
        }
    }
    first
}

/// Changes the list as the feed says: removals by their old place, then insertions and changes by their new one.
fn apply(store: &gio::ListStore, taken: Taken) {
    let rows: HashMap<usize, FeedRow> = taken.rows.into_iter().collect();
    let mut removed = taken.changes.removed;
    removed.sort_unstable();
    for &at in removed.iter().rev() {
        store.remove(at as u32);
    }
    for at in &taken.changes.inserted {
        if let Some(row) = rows.get(at) {
            store.insert(*at as u32, &RowObject::new(row.clone()));
        }
    }
    // A changed row keeps its object, so the view keeps its focus, selection and scroll (replacing the focused
    // row's object loses GTK's anchor and jumps the list to its top).
    for at in &taken.changes.changed {
        if let (Some(row), Some(object)) = (rows.get(at), store.item(*at as u32).and_downcast::<RowObject>()) {
            object.set(row.clone());
        }
    }
    debug_assert_eq!(store.n_items() as usize, taken.count, "the list follows the feed");
}

/// The row: the sender and the time on one line, the subject under them; unread rows in bold.
fn factory(
    names: Rc<Vec<Option<String>>>,
    accounts: Rc<Vec<Arc<OpenAccount>>>,
    recipients: bool,
    row_menus: Rc<RowMenus>,
) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let menus = row_menus;
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let avatar = crate::pictures::avatar(32);
        let from = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        // A conversation's count of messages as a pill beside its senders, as Proton's and Apple's mail apps show
        // it; a bare number would read as an unread count.
        let count = gtk::Label::builder().visible(false).valign(gtk::Align::Center).build();
        count.add_css_class("cera-count");
        count.add_css_class("caption");
        count.add_css_class("numeric");
        let filler = gtk::Box::builder().hexpand(true).build();
        let account = gtk::Label::builder().visible(false).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(20).build();
        account.add_css_class("dimmed");
        account.add_css_class("caption");
        let time = gtk::Label::new(None);
        time.add_css_class("dimmed");
        time.add_css_class("caption");
        time.add_css_class("numeric");
        let top = gtk::Box::builder().spacing(6).build();
        top.append(&from);
        top.append(&count);
        top.append(&filler);
        top.append(&account);
        top.append(&time);
        let subject = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let attachment = gtk::Image::builder().icon_name("mail-attachment-symbolic").visible(false).build();
        attachment.add_css_class("dimmed");
        let star = gtk::Image::builder().icon_name("starred-symbolic").visible(false).build();
        let bottom = gtk::Box::builder().spacing(6).build();
        bottom.append(&subject);
        bottom.append(&attachment);
        bottom.append(&star);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).hexpand(true).build();
        column.append(&top);
        column.append(&bottom);
        let row = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        row.append(&avatar);
        row.append(&column);
        item.set_child(Some(&row));
        menus.attach(item, &row);
    });
    let draw = Rc::new(move |item: &gtk::ListItem| draw(item, &names, &accounts, recipients));
    {
        let draw = Rc::clone(&draw);
        // The row redraws when its item changes in place, through the item it holds now.
        factory.connect_setup(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let following: Rc<RefCell<Option<(RowObject, glib::SignalHandlerId)>>> = Rc::default();
            let draw = Rc::clone(&draw);
            item.connect_item_notify(move |item| {
                if let Some((object, handler)) = following.borrow_mut().take() {
                    object.disconnect(handler);
                }
                let Some(object) = item.item().and_downcast::<RowObject>() else { return };
                let (weak, draw) = (item.downgrade(), Rc::clone(&draw));
                let handler = object.connect_local("changed", false, move |_| {
                    if let Some(item) = weak.upgrade() {
                        draw(&item);
                    }
                    None
                });
                following.replace(Some((object, handler)));
            });
        });
    }
    factory.connect_bind(move |_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            draw(item);
        }
    });
    factory
}

/// Fills a row's widgets from its item.
fn draw(item: &gtk::ListItem, names: &[Option<String>], accounts: &[Arc<OpenAccount>], recipients: bool) {
    {
        let (Some(object), Some(child)) = (item.item().and_downcast::<RowObject>(), item.child()) else { return };
        let Some(parts) = RowParts::of(&child) else { return };
        let feed = object.row();
        let row = &feed.row;
        // The name, as Proton's apps show it, with the address beside it for the pointer; the address alone when the
        // message names no one.
        if recipients {
            parts.from.set_label(if row.to.is_empty() { "(No Recipients)" } else { &row.to });
            parts.from.set_tooltip_text(None);
        } else {
            let from = [row.from_name.as_str(), row.from.as_str()].into_iter().find(|text| !text.is_empty());
            parts.from.set_label(from.unwrap_or("(No Sender)"));
            parts.from.set_tooltip_text((!row.from_name.is_empty()).then_some(row.from.as_str()));
        }
        // The avatar is the first sender's (or recipient's): initials in libadwaita's colours, the sender's picture
        // where the rules allow one (none for recipients, whose mail this is not).
        let first = parts.from.label().split(", ").next().unwrap_or_default().to_owned();
        match accounts.get(feed.account).filter(|_| !recipients) {
            Some(account) => crate::pictures::show(&parts.avatar, account, row, &first, |_| {}),
            None => crate::pictures::initials(&parts.avatar, &first),
        }
        parts.subject.set_label(if row.subject.is_empty() { "(No Subject)" } else { &row.subject });
        parts.time.set_label(&when(row.time));
        parts.count.set_label(&row.messages.to_string());
        parts.count.set_visible(row.messages > 1);
        parts.attachment.set_visible(row.attachments);
        parts.star.set_visible(row.starred);
        for label in [&parts.from, &parts.subject] {
            if row.unread {
                label.add_css_class("heading");
            } else {
                label.remove_css_class("heading");
            }
        }
        match names.get(feed.account).cloned().flatten() {
            Some(name) => {
                parts.account.set_label(&name);
                crate::account_names::tinted(&parts.account, crate::account_names::tint_of_label(&name));
                parts.account.set_visible(true);
            }
            None => parts.account.set_visible(false),
        }
        let unread = if row.unread { "Unread. " } else { "" };
        let starred = if row.starred { "Starred. " } else { "" };
        let messages = if row.messages > 1 { format!(", {} messages", row.messages) } else { String::new() };
        let attachment = if row.attachments { ", with attachments" } else { "" };
        child.update_property(&[gtk::accessible::Property::Label(&format!(
            "{unread}{starred}{} {}, {}{messages}{attachment}, {}",
            if recipients { "To" } else { "From" },
            parts.from.label(),
            parts.subject.label(),
            parts.time.label()
        ))]);
    }
}

/// A row of the list: the feed's row, which changes in place and says so with `changed`.
mod row_object {
    use std::cell::RefCell;
    use std::sync::OnceLock;

    use cera_core::views::feed::FeedRow;
    use gtk::glib;
    use gtk::glib::subclass::Signal;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct Imp {
        pub row: RefCell<Option<FeedRow>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Imp {
        const NAME: &'static str = "CeraMessageRow";
        type Type = super::RowObject;
    }

    impl ObjectImpl for Imp {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| vec![Signal::builder("changed").build()])
        }
    }
}

glib::wrapper! {
    pub struct RowObject(ObjectSubclass<row_object::Imp>);
}

impl RowObject {
    fn new(row: FeedRow) -> Self {
        let object: Self = glib::Object::new();
        object.imp().row.replace(Some(row));
        object
    }

    fn row(&self) -> FeedRow {
        self.imp().row.borrow().clone().expect("a row is made with its feed row")
    }

    fn set(&self, row: FeedRow) {
        self.imp().row.replace(Some(row));
        self.emit_by_name::<()>("changed", &[]);
    }
}

/// The widgets of a row, found again from its widget.
struct RowParts {
    avatar: gtk::Overlay,
    from: gtk::Label,
    count: gtk::Label,
    account: gtk::Label,
    time: gtk::Label,
    subject: gtk::Label,
    attachment: gtk::Image,
    star: gtk::Image,
}

impl RowParts {
    /// The row's widgets, by their place: the avatar; the top line's senders, count, account and time; the subject
    /// line's subject and marks.
    fn of(child: &gtk::Widget) -> Option<Self> {
        let avatar = child.first_child()?;
        let column = avatar.next_sibling()?;
        let top = column.first_child()?;
        let from = top.first_child()?;
        let count = from.next_sibling()?;
        let account = count.next_sibling()?.next_sibling()?;
        let time = account.next_sibling()?;
        let bottom = top.next_sibling()?;
        let subject = bottom.first_child()?;
        let attachment = subject.next_sibling()?;
        let star = attachment.next_sibling()?;
        Some(Self {
            avatar: avatar.downcast().ok()?,
            from: from.downcast().ok()?,
            count: count.downcast().ok()?,
            account: account.downcast().ok()?,
            time: time.downcast().ok()?,
            subject: subject.downcast().ok()?,
            attachment: attachment.downcast().ok()?,
            star: star.downcast().ok()?,
        })
    }
}

/// A row's time: the time of day today (as the desktop's clock shows it), "Yesterday", the weekday within the week,
/// the day this year, the date before; as GNOME's and Apple's mail apps date their lists.
pub(crate) fn when(seconds: u64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(seconds as i64) else { return String::new() };
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    match day_of(&time, &now) {
        Day::Today => crate::clock::clock_of(&time),
        Day::Yesterday => "Yesterday".to_owned(),
        Day::ThisWeek => time.format("%A").map(|text| text.to_string()).unwrap_or_default(),
        Day::ThisYear => time.format("%e %b").map(|text| text.trim().to_owned()).unwrap_or_default(),
        Day::Before => time.format("%x").map(|text| text.trim().to_owned()).unwrap_or_default(),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Day {
    Today,
    Yesterday,
    ThisWeek,
    ThisYear,
    Before,
}

/// Which of a list's kinds of day `time` falls on, seen from `now`.
fn day_of(time: &glib::DateTime, now: &glib::DateTime) -> Day {
    let days_ago = |days: i32| now.add_days(-days).ok().is_some_and(|then| then.ymd() == time.ymd());
    if time.ymd() == now.ymd() {
        Day::Today
    } else if days_ago(1) {
        Day::Yesterday
    } else if (2..7).any(days_ago) {
        Day::ThisWeek
    } else if time.year() == now.year() {
        Day::ThisYear
    } else {
        Day::Before
    }
}

#[cfg(test)]
mod tests {
    use cera_core::mail::MessageRow;
    use cera_core::views::diff::Changes;

    use super::*;

    fn row(id: u64, subject: &str) -> FeedRow {
        FeedRow {
            account: 0,
            row: MessageRow {
                id,
                conversation: false,
                from: "a@example.org".into(),
                from_name: "A".into(),
                to: String::new(),
                subject: subject.into(),
                time: id,
                unread: false,
                messages: 1,
                starred: false,
                attachments: false,
                size: 0,
                draft: false,
                recipients: Vec::new(),
            },
        }
    }

    fn subjects(store: &gio::ListStore) -> Vec<String> {
        (0..store.n_items())
            .map(|at| store.item(at).and_downcast::<RowObject>().expect("a row").row().row.subject)
            .collect()
    }

    /// The feed's changes, applied as it gives them, turn the list into the feed's rows: removals by their old place,
    /// insertions and changes in place by their new one.
    #[test]
    fn the_list_follows_the_feed() {
        let store = gio::ListStore::new::<RowObject>();
        let first = Taken {
            changes: Changes { inserted: vec![0, 1, 2], ..Changes::default() },
            rows: vec![(0, row(3, "c")), (1, row(2, "b")), (2, row(1, "a"))],
            count: 3,
            complete: true,
            failed: Vec::new(),
            partial: None,
            held: None,
            asking: false,
            late: Vec::new(),
        };
        apply(&store, first);
        assert_eq!(subjects(&store), ["c", "b", "a"]);

        // "b" goes, "d" comes first, "a" is read: [d, c, a*].
        let next = Taken {
            changes: Changes { removed: vec![1], inserted: vec![0], changed: vec![2], ..Changes::default() },
            rows: vec![(0, row(4, "d")), (2, row(1, "a, read"))],
            count: 3,
            complete: true,
            failed: Vec::new(),
            partial: None,
            held: None,
            asking: false,
            late: Vec::new(),
        };
        apply(&store, next);
        assert_eq!(subjects(&store), ["d", "c", "a, read"]);
    }

    fn taken(changes: Changes, rows: Vec<(usize, FeedRow)>, count: usize) -> Taken {
        Taken { changes, rows, count, complete: true, failed: Vec::new(), partial: None, held: None, asking: false, late: Vec::new() }
    }

    /// A row being read that moves (removed from its old place, inserted at its new one) stays selected, and the
    /// window is told nothing; a row that really leaves is not selected again.
    #[test]
    fn a_selected_row_that_moves_stays_selected() {
        // The selection model is not a widget, but GTK must be initialised, which takes a display (`gtk_test`).
        crate::gtk_test::run("a_selected_row_that_moves_stays_selected", || {

            let store = gio::ListStore::new::<RowObject>();
            let selection = gtk::MultiSelection::new(Some(store.clone()));
            let told: Rc<RefCell<Vec<Vec<RowKey>>>> = Rc::default();
            let listening = Rc::clone(&told);
            selection.connect_selection_changed(move |selection, _, _| {
                listening.borrow_mut().push(selected_rows(selection).iter().map(key_of).collect());
            });
            let rows = |ids: &[u64]| ids.iter().enumerate().map(|(at, id)| (at, row(*id, &id.to_string()))).collect::<Vec<_>>();
            apply(
                &store,
                taken(Changes { inserted: vec![0, 1, 2, 3], ..Changes::default() }, rows(&[4, 3, 2, 1]), 4),
            );
            selection.select_item(3, true);
            told.borrow_mut().clear();
            let key = |id| key_of(&row(id, ""));

            // Row 1 (at 3) moves to the top: [1, 4, 3, 2].
            let at = apply_keeping_selection(
                &store,
                &selection,
                taken(Changes { removed: vec![3], inserted: vec![0], ..Changes::default() }, vec![(0, row(1, "1"))], 4),
            );
            assert_eq!(at, Some(0));
            assert_eq!(subjects(&store), ["1", "4", "3", "2"]);
            assert_eq!(selected_rows(&selection).iter().map(key_of).collect::<Vec<_>>(), [key(1)]);
            assert!(told.borrow().iter().all(|keys| *keys == [key(1)]), "the selection was never empty to the window: {:?}", told.borrow());

            // Row 1 leaves for good: nothing is selected again.
            let at = apply_keeping_selection(
                &store,
                &selection,
                taken(Changes { removed: vec![0], ..Changes::default() }, Vec::new(), 3),
            );
            assert_eq!(at, None);
            assert!(selected_rows(&selection).is_empty());
        });
    }

    /// Today by the clock, then Yesterday, the weekday within the week, the day this year, the date before.
    #[test]
    fn rows_are_dated_as_mail_apps_date_them() {
        let now = glib::DateTime::from_local(2026, 12, 26, 13, 0, 0.0).expect("a time");
        let at = |y, m, d| glib::DateTime::from_local(y, m, d, 9, 0, 0.0).expect("a time");
        assert_eq!(day_of(&at(2026, 12, 26), &now), Day::Today);
        assert_eq!(day_of(&at(2026, 12, 25), &now), Day::Yesterday);
        assert_eq!(day_of(&at(2026, 12, 20), &now), Day::ThisWeek);
        assert_eq!(day_of(&at(2026, 12, 19), &now), Day::ThisYear);
        assert_eq!(day_of(&at(2025, 12, 31), &now), Day::Before);
    }
}
