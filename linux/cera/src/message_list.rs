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
/// The rows selected when the person acted on one message of the conversation shown, and when: if they leave the list
/// soon after, it was the person's own act, and the list goes on as after rows moved ([`MessageList::may_leave`]).
struct MayLeave {
    keys: Vec<RowKey>,
    at: std::time::Instant,
}

/// How long a [`MayLeave`] holds: a picker's or a question's answer comes within it.
const MAY_LEAVE: std::time::Duration = std::time::Duration::from_secs(60);

struct Follow {
    next: RowKey,
    leaving: Vec<RowKey>,
    /// Changes waited through; a follow that never comes true ends.
    waited: u8,
    /// Selected, or (After Archiving or Deleting's Back to the List) only given the keyboard's focus, so the arrow keys
    /// go on from where the rows were.
    select: bool,
}

/// Whether the keyboard is the list's: it has the focus, or had it when a dialog, a menu or a toast took it for a
/// moment (Go To, a picker, Delete Forever's question, a toast's Undo). The row the list selects after rows leave or
/// come back takes the focus at once, or as soon as the focus comes back, so the arrow keys go on from that row and
/// never from the top (DESIGN.md, the triage flow). Without this, a dialog closing gave the focus back to the row
/// widget it had saved, which GTK had meanwhile given to another row, or to none.
#[derive(Default)]
struct Keyboard {
    held: Cell<bool>,
    /// The row to give the focus to once it comes back to the list.
    waiting: RefCell<Option<RowKey>>,
    /// The placings of a row asked so far ([`place`]): one waiting for the list's layout is given up when another is
    /// asked meanwhile.
    placings: Cell<u64>,
    /// A placing waits for the list's layout.
    pending: Cell<bool>,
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
    keyboard: Rc<Keyboard>,
    menus: Rc<RowMenus>,
    /// The row whose conversation the pane keeps through this list being made anew, and what to do if the list's first
    /// answer has no such row.
    keeping: Rc<RefCell<Option<Keeping>>>,
    /// The list's first answer has come (rows, or none to come).
    answered: Rc<Cell<bool>>,
    /// The rows selected when the person acted on one message of the conversation shown ([`MessageList::may_leave`]),
    /// and when.
    may_leave: Rc<RefCell<Option<MayLeave>>>,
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
        redraw_on_card_names(&store);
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
        let menus_kept = Rc::clone(&row_menus);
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
        let answered_kept = Rc::clone(&answered);

        // A list made anew starts with no hold and no indicator of the one before.
        window.hold(None);
        window.updating(false);
        let first_asked = Rc::new(Cell::new(false));
        let places_failed = Rc::clone(&places);
        let feed: Rc<std::cell::RefCell<Option<Feed>>> = Rc::default();
        let follow: Rc<RefCell<Option<Follow>>> = Rc::default();
        let may_leave: Rc<RefCell<Option<MayLeave>>> = Rc::default();
        let leaves = Rc::clone(&may_leave);
        let keyboard: Rc<Keyboard> = Rc::default();
        watch_focus(&list, &keyboard);
        let keeping: Rc<RefCell<Option<Keeping>>> = Rc::default();
        let (woken, wakes) = async_channel::unbounded::<()>();
        let slot = Rc::clone(&feed);
        let window = window.clone();
        let shown = widget.clone();
        let view = list.clone();
        let store_kept = store.clone();
        let (following, opening, keeps, keys_kept) = (Rc::clone(&follow), places.to_vec(), Rc::clone(&keeping), Rc::clone(&keyboard));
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
                    // The core's one search over the sources: this computer's matches and Proton's, newest first,
                    // each row saying where it was found.
                    Source::Search { .. } => MergedView::found(views),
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
                            // Rows in at the top: a row selected now is shown once they are laid out ([`place`]).
                            let fresh = at_top && !taken.changes.inserted.is_empty();
                            let before = leaves.borrow().as_ref().filter(|pending| pending.at.elapsed() < MAY_LEAVE).map(|_| keys_of(&store));
                            let moved = apply_keeping_selection(&store, &selection_after, taken);
                            if let Some(before) = before {
                                went_by_own_act(&store, &before, &leaves, &following);
                            }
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
                                    Some(at) => place(&view, &keys_kept, at, true, fresh),
                                    None => (keep.missing)(),
                                }
                            }
                            follow_now(&store, &view, &keys_kept, &following, fresh);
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
        Self { widget, empty, store: store_kept, view: list, selection, places, follow, keyboard, menus: menus_kept, keeping, answered: answered_kept, may_leave, _feed: feed }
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

    /// The keyboard's focus in the list, as after Go To opened its mailbox: on the row selected, never the top
    /// (`areas`, "Each area keeps its place"). False when the list has nothing to focus.
    pub fn focus(&self) -> bool {
        let selected = self.selection.selection();
        let row = (!selected.is_empty()).then(|| selected.minimum());
        crate::areas::focus_list(&self.view, row)
    }

    /// Whether `focus` is the list or in it.
    pub fn holds(&self, focus: &gtk::Widget) -> bool {
        let widget = self.widget();
        focus == widget || focus.is_ancestor(widget)
    }

    /// No row selected.
    pub fn unselect(&self) {
        self.selection.unselect_all();
    }

    /// Adds the row at `at` to the selection (touch selection's long press), keeping those selected.
    pub fn select_more(&self, at: u32) {
        self.selection.select_item(at, false);
    }

    /// Gives the rows `density`'s measures: Preferences, Mail, List Density changed.
    pub fn set_density(&self, density: cera_core::preferences::Density) {
        self.menus.set_density(density);
        self.view.queue_resize();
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
        if !self.any_selected(leaving) {
            return;
        }
        let keys: Vec<RowKey> = (0..self.store.n_items()).filter_map(|at| self.key_at(at)).collect();
        let after = crate::settings::get().after_move;
        let Some(follow) = follow_for(&keys, leaving, after) else { return };
        if !follow.select {
            self.unselect();
        }
        self.follow.replace(Some(follow));
    }

    /// The person acts on one message of the conversation shown, in the pane (its own Move to Trash, Archive, Move to…,
    /// Delete Forever…): the conversation stays while other messages remain in this place. If its row leaves the list
    /// within [`MAY_LEAVE`] (the message was its last here), the row After Archiving or Deleting names is selected, as
    /// when the conversation itself moves, and never an empty pane.
    pub fn may_leave(&self) {
        let keys: Vec<RowKey> = selected_rows(&self.selection).iter().map(key_of).collect();
        self.may_leave.replace((!keys.is_empty()).then(|| MayLeave { keys, at: std::time::Instant::now() }));
    }

    /// Whether one of `keys` is selected.
    pub fn any_selected(&self, keys: &[RowKey]) -> bool {
        selected_rows(&self.selection).iter().any(|row| keys.contains(&key_of(row)))
    }

    /// The conversation of the row `key` stays in the pane while this list is made: the row is selected again in the
    /// list's first answer (the pane is left as it is), and `missing` is called if that answer has no such row.
    pub fn keep_reading(&self, key: RowKey, missing: impl Fn() + 'static) {
        self.keeping.replace(Some(Keeping { key, missing: Box::new(missing) }));
    }

    /// Selects `key` (a notification's message, `MailWindow::show_notified`): at once if listed, else when the list's first
    /// answer comes if it has it; `missing` runs when the list has answered without it.
    pub fn select_or(&self, key: RowKey, missing: impl Fn() + 'static) {
        if let Some(at) = (0..self.store.n_items()).find(|&at| self.key_at(at) == Some(key)) {
            select_at(&self.view, &self.keyboard, at);
        } else if self.answered.get() {
            missing();
        } else {
            self.keeping.replace(Some(Keeping { key, missing: Box::new(missing) }));
        }
    }

    /// Selects `key` once it is listed (again): a row an undo brought back.
    pub fn select_when_listed(&self, key: RowKey) {
        self.follow.replace(Some(Follow { next: key, leaving: Vec::new(), waited: 0, select: true }));
        follow_now(&self.store, &self.view, &self.keyboard, &self.follow, false);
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
        select_at(&self.view, &self.keyboard, at);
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
    /// Every row widget made, to give them a new density at once.
    rows: RefCell<Vec<glib::WeakRef<gtk::Overlay>>>,
    /// What a hover button does: its action on its one row.
    hover: Rc<dyn Fn(cera_core::hover::HoverAction, FeedRow)>,
}

impl RowMenus {
    fn new(window: MailWindow, selection: gtk::MultiSelection) -> Rc<Self> {
        let acting = window.clone();
        let this = Rc::new(Self {
            window,
            selection: selection.clone(),
            items: RefCell::new(HashMap::new()),
            focused: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            hover: Rc::new(move |action, row| crate::row_hover::act(&acting, action, row)),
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
    fn attach(self: &Rc<Self>, item: &gtk::ListItem, row: &gtk::Overlay) {
        {
            let mut rows = self.rows.borrow_mut();
            rows.retain(|known| known.upgrade().is_some());
            rows.push(row.downgrade());
        }
        if let Some(parts) = crate::list_row::RowParts::of(row.upcast_ref()) {
            // The pointer's stay on the row shows its buttons (`crate::row_hover`); nothing else does.
            let (this, item) = (Rc::downgrade(self), item.downgrade());
            crate::row_hover::watch(row.upcast_ref(), &parts.hover, move || {
                if let (Some(this), Some(item)) = (this.upgrade(), item.upgrade()) {
                    this.reveal(&item);
                }
            });
        }
        // Touch selection: a long press enters the mode with the row selected, and taps then add and remove rows.
        {
            let (weak, item_weak) = (Rc::downgrade(self), item.downgrade());
            let press = gtk::GestureLongPress::builder().touch_only(true).propagation_phase(gtk::PropagationPhase::Capture).build();
            press.connect_pressed(move |gesture, _, _| {
                if let (Some(this), Some(item)) = (weak.upgrade(), item_weak.upgrade()) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    this.window.enter_selecting(item.position());
                }
            });
            row.add_controller(press);
            let (weak, item_weak) = (Rc::downgrade(self), item.downgrade());
            let tap = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_PRIMARY).propagation_phase(gtk::PropagationPhase::Capture).build();
            tap.connect_pressed(move |gesture, _, _, _| {
                let (Some(this), Some(item)) = (weak.upgrade(), item_weak.upgrade()) else { return };
                if !this.window.is_selecting() {
                    return;
                }
                gesture.set_state(gtk::EventSequenceState::Claimed);
                let at = item.position();
                if this.selection.is_selected(at) {
                    this.selection.unselect_item(at);
                } else {
                    this.selection.select_item(at, false);
                }
            });
            row.add_controller(tap);
        }
        self.drag_rows(item, row);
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

    /// A row drags the selection when it is selected, else itself alone, leaving the selection as it was (Files, Mail;
    /// `docs/design/drag-and-drop.md`, rule 3): onto a folder or label in the sidebar, into a composer, or out to
    /// another app as `.eml`s (`crate::drag`). The list itself takes no rows: Proton sorts them.
    fn drag_rows(self: &Rc<Self>, item: &gtk::ListItem, row: &gtk::Overlay) {
        // Any button but the secondary (the row's menu): the middle one drags asking what the drop should do
        // (docs/design/drag-and-drop.md, "Modifiers").
        let source = gtk::DragSource::builder()
            .button(0)
            .actions(gtk::gdk::DragAction::MOVE | gtk::gdk::DragAction::COPY | gtk::gdk::DragAction::ASK)
            .build();
        let (weak, item_weak) = (Rc::downgrade(self), item.downgrade());
        source.connect_prepare(move |source, _, _| {
            let (this, item) = (weak.upgrade()?, item_weak.upgrade()?);
            if this.window.is_selecting() || source.current_button() == gtk::gdk::BUTTON_SECONDARY {
                return None;
            }
            let at = item.position();
            let rows = if this.selection.is_selected(at) {
                selected_rows(&this.selection)
            } else {
                vec![item.item().and_downcast::<RowObject>()?.row()]
            };
            let places = this.window.with_list(MessageList::places)?;
            let held = crate::drag::hold_rows(&this.window, rows, &places)?;
            crate::drag::begun_with(source.current_button());
            Some(crate::drag::provider(crate::drag::out_to_apps(&held)))
        });
        source.connect_drag_begin(|_, drag| {
            let Some(crate::drag::What::Rows(rows)) = crate::drag::current() else { return };
            let Some(first) = rows.feed.first() else { return };
            let (title, badge) = crate::drag::rows_icon(first, rows.feed.len());
            crate::drag::Icon::show(drag, &title, badge.as_deref());
        });
        source.connect_drag_end(|_, _, _| crate::drag::release());
        row.add_controller(source);
    }

    /// Shows the hover buttons on the row of `item`, as the row stands and the place shown allows.
    fn reveal(&self, item: &gtk::ListItem) {
        let (Some(object), Some(child)) = (item.item().and_downcast::<RowObject>(), item.child()) else { return };
        let Some(parts) = crate::list_row::RowParts::of(&child) else { return };
        let kept = crate::settings::get();
        let feed = object.row();
        if !kept.hover_actions {
            crate::row_hover::hide(&parts.hover);
            return;
        }
        let buttons = cera_core::hover::buttons(kept.hover_choice, self.window.kind(), &feed.row);
        crate::row_hover::show(&parts.hover, &buttons, &feed, &self.hover);
    }

    /// Gives every row the measures of `density`.
    fn set_density(&self, density: cera_core::preferences::Density) {
        for row in self.rows.borrow().iter().filter_map(glib::WeakRef::upgrade) {
            crate::list_row::set_density(&row, density);
        }
    }

    /// Handles Escape, the Menu key and Shift+F10 while the list has the focus.
    fn key(&self, key: gtk::gdk::Key, modifiers: gtk::gdk::ModifierType) -> glib::Propagation {
        // Escape leaves touch selection's mode, else clears the selection (`docs/shortcuts.md`, "Mail list and
        // triage"): Go To, a popover and the reply have taken it before the list could.
        if key == gtk::gdk::Key::Escape && self.window.is_selecting() {
            self.window.leave_selecting();
            return glib::Propagation::Stop;
        }
        if key == gtk::gdk::Key::Escape && !selected_rows(&self.selection).is_empty() {
            self.selection.unselect_all();
            return glib::Propagation::Stop;
        }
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

/// Selects the row at `at` alone and shows it; the keyboard's focus moves to it only if the keyboard is the list's
/// ([`Keyboard`]), so keys pressed while reading keep reading.
fn select_at(view: &gtk::ListView, keyboard: &Rc<Keyboard>, at: u32) {
    place_at(view, keyboard, at, true);
}

/// Shows the row at `at`, selected alone if `select`, and gives it the keyboard's focus if the keyboard is the list's:
/// at once, or, while a dialog, menu or toast has it for a moment, when it comes back.
fn place_at(view: &gtk::ListView, keyboard: &Rc<Keyboard>, at: u32, select: bool) {
    place(view, keyboard, at, select, false);
}

/// [`place_at`], once GTK knows where the row is: when `fresh` (rows just put in, not yet laid out) or the list is not
/// on screen with its size yet, the row is selected at once, so the pane shows it, and shown after the next layout.
/// GTK shows a row it has not sized yet by putting it at the top of the list: the window opening on the last list and
/// message, the rows in and the message selected in one go, showed it at the top, the newer rows out of sight above it
/// with no scroll bar to say so, and the list, not at its top, never showed new mail coming in above them either.
fn place(view: &gtk::ListView, keyboard: &Rc<Keyboard>, at: u32, select: bool, fresh: bool) {
    let asked = keyboard.placings.get().wrapping_add(1);
    keyboard.placings.set(asked);
    keyboard.pending.set(false);
    if fresh || !laid_out(view) {
        let Some(key) = key_in(view, at) else { return };
        if select && let Some(model) = view.model() {
            model.select_item(at, true);
        }
        // The keyboard's focus, if it comes back to the list meanwhile (a toast's Undo going), goes to this row.
        if keyboard.held.get() {
            keyboard.waiting.replace(Some(key));
        }
        keyboard.pending.set(true);
        let keyboard = Rc::clone(keyboard);
        // A frame's tick comes before its layout: the second tick on screen has had one.
        let ticked = Cell::new(false);
        view.add_tick_callback(move |view, _| {
            if keyboard.placings.get() != asked {
                return glib::ControlFlow::Break;
            }
            if !laid_out(view) || !ticked.replace(true) {
                return glib::ControlFlow::Continue;
            }
            // Where the row is now (rows may have come in meanwhile), if the person has not chosen another.
            let at = view.model().and_then(|model| (0..model.n_items()).find(|&at| key_in(view, at) == Some(key)));
            if let Some(at) = at
                && (!select || view.model().is_some_and(|model| model.is_selected(at)))
            {
                place_at(view, &keyboard, at, select);
            }
            glib::ControlFlow::Break
        });
        return;
    }
    let focus = view.root().and_then(|root| root.focus());
    let in_list = focus.as_ref().is_some_and(|focus| in_view(view, focus));
    let lent = focus.as_ref().is_some_and(lent_out);
    let select_flag = if select { gtk::ListScrollFlags::SELECT } else { gtk::ListScrollFlags::NONE };
    if in_list || (keyboard.held.get() && !lent) {
        // A window that is not the active one (the person acted from a viewer window) keeps the widget that had
        // the focus: the row takes it once the window is active again.
        let active = view.root().and_downcast::<gtk::Window>().is_some_and(|window| window.is_active());
        keyboard.waiting.replace(if active { None } else { key_in(view, at) });
        view.scroll_to(at, select_flag | gtk::ListScrollFlags::FOCUS, None);
    } else {
        view.scroll_to(at, select_flag, None);
        if keyboard.held.get() {
            keyboard.waiting.replace(key_in(view, at));
        }
    }
}

/// Whether the list is on screen with its size, so that GTK scrolls it as little as it needs.
fn laid_out(view: &gtk::ListView) -> bool {
    view.is_mapped() && view.height() > 0
}

/// Whether `focus` is the list or in it.
fn in_view(view: &gtk::ListView, focus: &gtk::Widget) -> bool {
    focus == view.upcast_ref::<gtk::Widget>() || focus.is_ancestor(view)
}

/// Whether `focus` is in something over the window for a moment, that gives the focus back when it goes: a dialog (Go
/// To, a picker, a question), a menu or popover, or a toast's button.
fn lent_out(focus: &gtk::Widget) -> bool {
    let mut at = Some(focus.clone());
    while let Some(widget) = at {
        if widget.is::<adw::Dialog>() || widget.is::<gtk::Popover>() || widget.css_name() == "toast" {
            return true;
        }
        at = widget.parent();
    }
    false
}

/// The key of the row at `at` in `view`'s model.
fn key_in(view: &gtk::ListView, at: u32) -> Option<RowKey> {
    view.model()?.item(at).and_downcast::<RowObject>().map(|object| key_of(&object.row()))
}

/// Follows where the focus goes in the list's window while the list is shown: into the list, the keyboard is the
/// list's, and a row waiting for it gets it; into a dialog, menu or toast, it is only lent; anywhere else in the window,
/// it is not the list's any more; nowhere (the widget that had it is gone), a row waiting for it gets it. The window
/// made active again gives a row waiting the focus too.
fn watch_focus(view: &gtk::ListView, keyboard: &Rc<Keyboard>) {
    type Watching = (gtk::Window, glib::SignalHandlerId, glib::SignalHandlerId);
    let watching: Rc<RefCell<Option<Watching>>> = Rc::default();
    {
        let (keyboard, watching) = (Rc::clone(keyboard), Rc::clone(&watching));
        view.connect_map(move |view| {
            let Some(window) = view.root().and_downcast::<gtk::Window>() else { return };
            keyboard.held.set(GtkWindowExt::focus(&window).is_some_and(|focus| in_view(view, &focus)));
            let (list, held) = (view.downgrade(), Rc::clone(&keyboard));
            let moved = window.connect_focus_widget_notify(move |window| {
                if let Some(view) = list.upgrade() {
                    focus_moved(&view, &held, GtkWindowExt::focus(window));
                }
            });
            let (list, held) = (view.downgrade(), Rc::clone(&keyboard));
            let active = window.connect_is_active_notify(move |window| {
                if let Some(view) = list.upgrade()
                    && window.is_active()
                    && held.held.get()
                {
                    give_back(&view, &held);
                }
            });
            if let Some((before, moved, active)) = watching.replace(Some((window, moved, active))) {
                before.disconnect(moved);
                before.disconnect(active);
            }
        });
    }
    view.connect_unmap(move |_| {
        if let Some((window, moved, active)) = watching.take() {
            window.disconnect(moved);
            window.disconnect(active);
        }
    });
}

fn focus_moved(view: &gtk::ListView, keyboard: &Rc<Keyboard>, focus: Option<gtk::Widget>) {
    match focus {
        Some(focus) if in_view(view, &focus) => {
            keyboard.held.set(true);
            give_back(view, keyboard);
        }
        Some(focus) if lent_out(&focus) => {}
        Some(_) => {
            keyboard.held.set(false);
            keyboard.waiting.replace(None);
        }
        None if keyboard.held.get() => give_back(view, keyboard),
        None => {}
    }
}

/// Gives the focus to the row waiting for it, once what moved the focus is done: a dialog that closed gives it back
/// to the row widget it saved, which may show another row by now.
fn give_back(view: &gtk::ListView, keyboard: &Rc<Keyboard>) {
    if keyboard.waiting.borrow().is_none() {
        return;
    }
    let (list, keyboard) = (view.downgrade(), Rc::clone(keyboard));
    glib::idle_add_local_once(move || {
        let Some(view) = list.upgrade() else { return };
        let Some(key) = keyboard.waiting.take() else { return };
        let Some(model) = view.model() else { return };
        let at = (0..model.n_items()).find(|&at| key_in(&view, at) == Some(key));
        let focus = view.root().and_then(|root| root.focus());
        // The focus in the list, or on nothing, or on a row widget the list has let go of.
        if let Some(at) = at
            && focus.as_ref().is_none_or(|focus| in_view(&view, focus) || focus.root().is_none())
        {
            // The list moves the focus itself only while it holds it; otherwise it only marks the row, and the
            // list given the focus gives it to the row marked.
            let within = view.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN);
            view.scroll_to(at, gtk::ListScrollFlags::FOCUS, None);
            if !within {
                view.grab_focus();
            }
        }
    });
}

/// What follows rows `leaving` a list of `keys`, as Preferences' After Archiving or Deleting says: the row that is
/// selected once they have gone (Next by default, the one before at the list's end; Previous), or with Back to the
/// List the row that only gets the keyboard's focus, nothing selected. None when none of them is listed.
fn follow_for(keys: &[RowKey], leaving: &[RowKey], after: cera_core::preferences::AfterMove) -> Option<Follow> {
    use cera_core::preferences::AfterMove;
    let positions: Vec<usize> = keys.iter().enumerate().filter(|(_, key)| leaving.contains(key)).map(|(at, _)| at).collect();
    if positions.is_empty() {
        return None;
    }
    let select = after != AfterMove::List;
    let pick = if select { after } else { AfterMove::Next };
    let next = pick.pick(keys.len(), &positions)?;
    Some(Follow { next: keys[next], leaving: leaving.to_vec(), waited: 0, select })
}

/// Every row's key, in the list's order.
fn keys_of(store: &gio::ListStore) -> Vec<RowKey> {
    (0..store.n_items()).filter_map(|at| store.item(at).and_downcast::<RowObject>()).map(|object| key_of(&object.row())).collect()
}

/// The rows of a [`MayLeave`] have left the list (they were listed `before` this change and are not now): the row to
/// select next is followed as after a move ([`follow_for`]).
fn went_by_own_act(store: &gio::ListStore, before: &[RowKey], may_leave: &RefCell<Option<MayLeave>>, follow: &RefCell<Option<Follow>>) {
    let now = keys_of(store);
    let left = may_leave.borrow().as_ref().is_some_and(|pending| {
        pending.keys.iter().any(|key| before.contains(key)) && !pending.keys.iter().any(|key| now.contains(key))
    });
    if !left {
        return;
    }
    let Some(pending) = may_leave.take() else { return };
    if let Some(next) = follow_for(before, &pending.keys, crate::settings::get().after_move) {
        follow.replace(Some(next));
    }
}

/// Selects the row a [`Follow`] waits for, once its time has come.
/// `fresh`: the rows were just put in, at the list's top ([`place`]).
fn follow_now(store: &gio::ListStore, view: &gtk::ListView, keyboard: &Rc<Keyboard>, follow: &RefCell<Option<Follow>>, fresh: bool) {
    let mut kept = follow.borrow_mut();
    let Some(waiting) = kept.as_mut() else { return };
    let keys = keys_of(store);
    let gone = !keys.iter().any(|key| waiting.leaving.contains(key));
    let found = keys.iter().position(|key| *key == waiting.next);
    match (gone, found) {
        (true, Some(at)) => {
            let select = waiting.select;
            kept.take();
            drop(kept);
            place(view, keyboard, at as u32, select, fresh);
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

/// Draws the rows again when the cards' names change (a card renamed, added or deleted: `crate::card_names`), from
/// memory, asking the store and Proton nothing. Only the rows bound to the list's widgets hear it and draw.
fn redraw_on_card_names(store: &gio::ListStore) {
    let weak = store.downgrade();
    crate::card_names::connect(move |_| {
        let Some(store) = weak.upgrade() else { return false };
        for at in 0..store.n_items() {
            if let Some(object) = store.item(at).and_downcast::<RowObject>() {
                object.emit_by_name::<()>("changed", &[]);
            }
        }
        true
    });
}

/// The row: the picture, the sender and the time on one line, the subject under them (`crate::list_row`); unread rows
/// have the sender and the time in bold.
fn factory(
    names: Rc<Vec<Option<String>>>,
    accounts: Rc<Vec<Arc<OpenAccount>>>,
    recipients: bool,
    row_menus: Rc<RowMenus>,
) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let menus = row_menus;
    {
        let menus = Rc::clone(&menus);
        factory.connect_setup(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let row = crate::list_row::new(crate::settings::get().list_density);
            item.set_child(Some(&row));
            menus.attach(item, &row);
        });
    }
    let draw = {
        let menus = Rc::clone(&menus);
        Rc::new(move |item: &gtk::ListItem| draw(item, &names, &accounts, recipients, &menus))
    };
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
            // A row bound to another one starts with no buttons: the pointer's stay is counted anew.
            if let Some(parts) = item.child().and_then(|child| crate::list_row::RowParts::of(&child)) {
                crate::row_hover::hide(&parts.hover);
            }
            draw(item);
        }
    });
    factory
}

/// Fills a row's widgets from its item. A row whose buttons are showing (the pointer is on it) has them made again, as
/// the row now stands (its mark read, its star turned).
fn draw(item: &gtk::ListItem, names: &[Option<String>], accounts: &[Arc<OpenAccount>], recipients: bool, menus: &RowMenus) {
    let (Some(object), Some(child)) = (item.item().and_downcast::<RowObject>(), item.child()) else { return };
    let feed = object.row();
    let name = names.get(feed.account).cloned().flatten();
    crate::list_row::fill(&child, &feed, name.as_deref(), accounts.get(feed.account), recipients);
    if crate::list_row::RowParts::of(&child).is_some_and(|parts| parts.hover.is_visible()) {
        menus.reveal(item);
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
mod place_tests;

#[cfg(test)]
mod tests {
    use cera_core::mail::MessageRow;
    use cera_core::views::diff::Changes;

    use super::*;

    fn row(id: u64, subject: &str) -> FeedRow {
        FeedRow {
            account: 0,
            found: None,
            row: MessageRow {
                trashed: false,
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
                labels: Vec::new(),
                senders: Vec::new(),
                addressees: Vec::new(),
            },
        }
    }

    /// A conversation whose last message here the person moved from the pane leaves its row as a conversation moved
    /// does, the next row followed; one that stays (other messages remain here) is left as it is.
    #[test]
    fn a_conversation_left_by_its_last_message_here_goes_on_to_the_next() {
        crate::gtk_test::run("a_conversation_left_by_its_last_message_here_goes_on_to_the_next", || {
            let store = gio::ListStore::new::<RowObject>();
            for at in 1..=4 {
                store.append(&RowObject::new(row(at, "s")));
            }
            let (pending, follow) = (RefCell::new(None), RefCell::new(None));
            let mine = (0, 2, false);
            pending.replace(Some(MayLeave { keys: vec![mine], at: std::time::Instant::now() }));
            // A change that leaves the row (its count here, say): nothing yet.
            let before = keys_of(&store);
            went_by_own_act(&store, &before, &pending, &follow);
            assert!(follow.borrow().is_none() && pending.borrow().is_some());
            // The row goes: the one after it is followed.
            store.remove(1);
            went_by_own_act(&store, &before, &pending, &follow);
            assert_eq!(follow.borrow().as_ref().map(|follow| follow.next), Some((0, 3, false)));
            assert!(pending.borrow().is_none(), "once only");
        });
    }

    /// A card renamed, added or deleted tells every row of the list to draw again (only those bound to widgets draw),
    /// asking nothing; a list gone hears no more. Timed over a few thousand rows.
    #[test]
    fn the_rows_draw_again_when_the_cards_names_change() {
        crate::gtk_test::run("the_rows_draw_again_when_the_cards_names_change", || {
            let store = gio::ListStore::new::<RowObject>();
            redraw_on_card_names(&store);
            let drawn = Rc::new(std::cell::Cell::new(0_usize));
            for at in 0..3000 {
                let object = RowObject::new(row(at, "s"));
                let drawn = Rc::clone(&drawn);
                object.connect_local("changed", false, move |_| {
                    drawn.set(drawn.get() + 1);
                    None
                });
                store.append(&object);
            }
            let began = std::time::Instant::now();
            crate::card_names::set_for_test(cera_core::card_names::CardNames::of([(
                "u".to_owned(),
                vec![cera_core::contacts::ContactRow { id: 1, name: "Anna".into(), emails: vec!["a@example.org".into()] }],
            )]));
            eprintln!("card names: 3,000 rows told to draw again in {:?}", began.elapsed());
            assert_eq!(drawn.get(), 3000);
            drop(store);
            crate::card_names::set_for_test(cera_core::card_names::CardNames::default());
            assert_eq!(drawn.get(), 3000, "a list gone is told nothing");
        });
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
