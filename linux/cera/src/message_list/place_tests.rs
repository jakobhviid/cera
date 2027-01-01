//! The list keeps the person's place when rows leave it or come back (DESIGN.md, "Go To and the keyboard", the triage
//! flow; the maintainer's beta, 2026-12-28: "my keyboard control of the entire page becomes useless in a long list").
//! A real list of 300 rows in a window, its rows taken away and brought back as the feed does, with the keyboard's
//! focus where each way of acting leaves it: in the list (the keys), in a dialog over the window (Go To, Move to… and
//! Label As…, Delete Forever's question), on a row's hover button, in another window (a viewer or composer window), in
//! the list through a drag, on a toast's Undo, or in the reading pane. Every way ends with the row After Archiving or
//! Deleting names selected and holding the keyboard's focus, so the arrow keys go on from it, and never from the top.

use std::time::{Duration, Instant};

use cera_core::mail::MessageRow;
use cera_core::preferences::AfterMove;
use cera_core::views::diff::Changes;

use super::*;

const ROWS: u64 = 300;

fn row(id: u64) -> FeedRow {
    FeedRow {
        account: 0,
        found: None,
        preview: None,
        row: MessageRow {
            trashed: false,
            id,
            conversation: true,
            from: "a@example.org".into(),
            from_name: "A".into(),
            to: String::new(),
            subject: format!("Message {id}"),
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

fn key(id: u64) -> RowKey {
    key_of(&row(id))
}

/// Runs the main loop a while, for what GTK does after a change (allocation, focus, a dialog's animation).
fn settle() {
    let context = glib::MainContext::default();
    for _ in 0..20 {
        while context.iteration(false) {}
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs the main loop until `done`, at most three seconds.
fn settle_until(what: &str, done: impl Fn() -> bool) {
    wait_until(what, Duration::from_secs(3), done);
}

/// Runs the main loop until `done`, at most `most`.
fn wait_until(what: &str, most: Duration, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < most, "never: {what}");
        settle();
    }
    settle();
}

/// A window with the list of 300 rows (newest, 300, at the top), a reading pane beside it and toasts over it, put
/// together as the Mail window puts them.
struct Bench {
    window: adw::Window,
    store: gio::ListStore,
    selection: gtk::MultiSelection,
    view: gtk::ListView,
    follow: RefCell<Option<Follow>>,
    keyboard: Rc<Keyboard>,
    pane: gtk::Button,
    toasts: adw::ToastOverlay,
}

impl Bench {
    fn new() -> Self {
        let bench = Self::unshown();
        bench.window.present();
        settle_until("the list's rows are made", || bench.row_widget(ROWS).is_some());
        bench
    }

    /// The bench with its window not yet shown: the list has no size, as the Mail window's while it opens.
    fn unshown() -> Self {
        let store = gio::ListStore::new::<RowObject>();
        for id in (1..=ROWS).rev() {
            store.append(&RowObject::new(row(id)));
        }
        let selection = gtk::MultiSelection::new(Some(store.clone()));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            line.append(&gtk::Label::new(None));
            // What a hover button is: a button on the row.
            line.append(&gtk::Button::with_label("Archive"));
            item.set_child(Some(&line));
        });
        factory.connect_bind(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let (Some(object), Some(line)) = (item.item().and_downcast::<RowObject>(), item.child()) else { return };
            let feed = object.row();
            line.set_widget_name(&format!("row-{}", feed.row.id));
            if let Some(label) = line.first_child().and_downcast::<gtk::Label>() {
                label.set_label(&feed.row.subject);
            }
        });
        let view = gtk::ListView::new(Some(selection.clone()), Some(factory));
        let keyboard: Rc<Keyboard> = Rc::default();
        watch_focus(&view, &keyboard);
        let scrolled = gtk::ScrolledWindow::builder().child(&view).vexpand(true).hexpand(true).build();
        let pane = gtk::Button::with_label("The conversation");
        let split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        split.append(&scrolled);
        split.append(&pane);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        let window = adw::Window::builder().content(&toasts).default_width(700).default_height(700).build();
        Self { window, store, selection, view, follow: RefCell::default(), keyboard, pane, toasts }
    }

    fn position(&self, id: u64) -> u32 {
        (0..self.store.n_items())
            .find(|&at| self.store.item(at).and_downcast::<RowObject>().is_some_and(|object| object.row().row.id == id))
            .unwrap_or_else(|| panic!("row {id} is listed"))
    }

    fn keys(&self) -> Vec<RowKey> {
        (0..self.store.n_items()).filter_map(|at| self.store.item(at).and_downcast::<RowObject>()).map(|object| key_of(&object.row())).collect()
    }

    /// The person on rows `ids`, the first clicked (or reached with the arrows) and the others added: the keyboard in
    /// the list, on the first.
    fn on(&self, ids: &[u64]) {
        self.view.scroll_to(self.position(ids[0]), gtk::ListScrollFlags::SELECT | gtk::ListScrollFlags::FOCUS, None);
        for id in &ids[1..] {
            self.selection.select_item(self.position(*id), false);
        }
        settle();
        assert_eq!(self.focused(), Some(ids[0]), "the keyboard is on the row clicked");
    }

    /// An act on rows `ids` makes them leave, as `triage::leaving` and the feed do: the window follows them only
    /// when one of them is selected; then the feed takes them out.
    fn leave(&self, ids: &[u64], after: AfterMove) {
        let leaving: Vec<RowKey> = ids.iter().map(|id| key(*id)).collect();
        let selected: Vec<RowKey> = selected_rows(&self.selection).iter().map(key_of).collect();
        if leaving.iter().any(|key| selected.contains(key))
            && let Some(follow) = follow_for(&self.keys(), &leaving, after)
        {
            if !follow.select {
                self.selection.unselect_all();
            }
            self.follow.replace(Some(follow));
        }
        settle();
        let mut removed: Vec<usize> = ids.iter().map(|id| self.position(*id) as usize).collect();
        removed.sort_unstable();
        let count = self.store.n_items() as usize - removed.len();
        self.feed(Changes { removed, ..Changes::default() }, Vec::new(), count);
    }

    /// Undo brings rows `ids` back where they were, and the first is selected once listed (`select_when_listed`).
    fn come_back(&self, ids: &[u64]) {
        let mut ids = ids.to_vec();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        let mut keys: Vec<u64> = self.keys().iter().map(|key| key.1).chain(ids.iter().copied()).collect();
        keys.sort_unstable_by(|a, b| b.cmp(a));
        let rows: Vec<(usize, FeedRow)> =
            ids.iter().map(|id| (keys.iter().position(|known| known == id).expect("placed"), row(*id))).collect();
        let inserted: Vec<usize> = rows.iter().map(|(at, _)| *at).collect();
        self.follow.replace(Some(Follow { next: key(ids[0]), leaving: Vec::new(), waited: 0, select: true }));
        self.feed(Changes { inserted, ..Changes::default() }, rows, keys.len());
    }

    fn feed(&self, changes: Changes, rows: Vec<(usize, FeedRow)>, count: usize) {
        let taken = Taken {
            changes,
            rows,
            count,
            complete: true,
            failed: Vec::new(),
            partial: None,
            held: None,
            asking: false,
            late: Vec::new(),
        };
        // As the feed's handler does: a list at its top stays there, and a row selected as rows come in at the top is
        // shown once they are laid out.
        let at_top = self.top() <= 0.0;
        let fresh = at_top && !taken.changes.inserted.is_empty();
        apply_keeping_selection(&self.store, &self.selection, taken);
        if at_top {
            self.view.scroll_to(0, gtk::ListScrollFlags::NONE, None);
        }
        follow_now(&self.store, &self.view, &self.keyboard, &self.follow, fresh);
        // A row placed after the layout: broadway with no browser lays out a frame about every second.
        wait_until("the row placed", Duration::from_secs(6), || !self.keyboard.pending.get());
    }

    /// How far the list is scrolled down.
    fn top(&self) -> f64 {
        self.view.vadjustment().expect("scrolled").value()
    }

    fn selected(&self) -> Vec<u64> {
        selected_rows(&self.selection).iter().map(|row| row.row.id).collect()
    }

    /// The row whose widget (or something in it) has the window's keyboard focus.
    fn focused(&self) -> Option<u64> {
        let focus = GtkWindowExt::focus(&self.window)?;
        let mut at = Some(focus);
        while let Some(widget) = at {
            if let Some(id) = widget.widget_name().strip_prefix("row-").and_then(|id| id.parse().ok()) {
                return Some(id);
            }
            if let Some(id) = widget.first_child().and_then(|child| child.widget_name().strip_prefix("row-").and_then(|id| id.parse().ok())) {
                return Some(id);
            }
            at = widget.parent();
        }
        None
    }

    fn row_widget(&self, id: u64) -> Option<gtk::Widget> {
        let mut stack = vec![self.view.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = stack.pop() {
            if widget.widget_name() == format!("row-{id}") {
                return Some(widget);
            }
            let mut child = widget.first_child();
            while let Some(next) = child {
                stack.push(next.clone());
                child = next.next_sibling();
            }
        }
        None
    }

    /// The person ends on row `id`, selected alone, with the keyboard's focus there.
    fn is_on(&self, id: u64, way: &str) {
        assert_eq!(self.selected(), [id], "{way}: the row selected");
        assert_eq!(self.focused(), Some(id), "{way}: the keyboard's focus is on the row selected, so the arrows go on from it");
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.window.destroy();
        settle();
    }
}

/// The window opens on the last list and message (`MailWindow::restore_shown`), the row selected while the list has no
/// size yet: the list still begins at its top, the newer rows above the row in sight, and new mail coming in shows at the
/// top. GTK put the row at the top of the list it had not laid out, the newer rows out of sight above it, and the list,
/// not at its top, kept new mail out of sight too (seen on the beta: the Inbox's count went up, the list's top stayed
/// yesterday's).
#[test]
fn a_row_selected_before_the_list_is_shown_leaves_it_at_its_top() {
    crate::gtk_test::run("a_row_selected_before_the_list_is_shown_leaves_it_at_its_top", || {
        // The Mail window puts the list in place of its "Opening…" page, shown already, and selects the row before the
        // list has had a frame (on screen, with no size); a notification's message may open a window not yet shown.
        for shown in [true, false] {
            let bench = Bench::unshown();
            let content = bench.toasts.child();
            if shown {
                bench.toasts.set_child(Some(&gtk::Label::new(Some("Opening…"))));
                bench.window.present();
                settle();
                bench.toasts.set_child(content.as_ref());
            }
            let restored = ROWS - 3;
            bench.follow.replace(Some(Follow { next: key(restored), leaving: Vec::new(), waited: 0, select: true }));
            follow_now(&bench.store, &bench.view, &bench.keyboard, &bench.follow, false);
            assert_eq!(bench.selected(), [restored], "selected at once, so the pane shows it");
            bench.window.present();
            settle_until("the row's widget is made", || bench.row_widget(restored).is_some());
            assert_eq!(bench.top(), 0.0, "the list begins at its top (shown: {shown})");
            assert!(bench.row_widget(ROWS).is_some(), "the newer rows are in sight (shown: {shown})");
            assert_eq!(bench.selected(), [restored]);

            // New mail: a list at its top stays there.
            bench.feed(Changes { inserted: vec![0], ..Changes::default() }, vec![(0, row(ROWS + 1))], ROWS as usize + 1);
            settle_until("the new mail's row is made", || bench.row_widget(ROWS + 1).is_some());
            assert_eq!(bench.top(), 0.0, "the new mail is in sight at the top");
            assert_eq!(bench.selected(), [restored], "and the row being read stays selected");
        }
    });
}

/// The window opening on the last message waits for the list's first rows, and selects the message as they come in: the
/// list on screen and at its top, the rows put in and the message selected in one go. The list stays at its top, the
/// newer rows above the message in sight: GTK put a row it had not laid out yet at the top of the list.
#[test]
fn a_row_selected_as_rows_come_in_at_the_top_leaves_the_list_at_its_top() {
    crate::gtk_test::run("a_row_selected_as_rows_come_in_at_the_top_leaves_the_list_at_its_top", || {
        let bench = Bench::new();
        assert_eq!(bench.top(), 0.0);
        // Waiting for row 300, listed already, as `select_when_listed` waits for a row not listed yet.
        bench.follow.replace(Some(Follow { next: key(ROWS), leaving: Vec::new(), waited: 0, select: true }));
        let newer: Vec<(usize, FeedRow)> = (0..3).map(|at| (at, row(ROWS + 3 - at as u64))).collect();
        bench.feed(Changes { inserted: vec![0, 1, 2], ..Changes::default() }, newer, ROWS as usize + 3);
        settle_until("the row's widget is made", || bench.row_widget(ROWS).is_some());
        assert_eq!(bench.selected(), [ROWS]);
        assert_eq!(bench.top(), 0.0, "the list stays at its top");
        assert!(bench.row_widget(ROWS + 3).is_some(), "the newer rows are in sight");
    });
}

/// Archive, Trash, Spam, Delete and the moves by their keys (Ctrl+E, Delete, Ctrl+J), the list holding the keyboard:
/// the next row is selected and focused, at the top, in the middle and at the end (where it is the one before).
#[test]
fn the_keys_keep_the_place_at_the_top_middle_and_end() {
    crate::gtk_test::run("the_keys_keep_the_place_at_the_top_middle_and_end", || {
        for (on, next) in [(ROWS, ROWS - 1), (150, 149), (1, 2)] {
            let bench = Bench::new();
            bench.on(&[on]);
            bench.leave(&[on], AfterMove::Next);
            bench.is_on(next, &format!("row {on} by its key"));
        }
    });
}

/// Several rows selected leave together (a selection archived, a drag's rows moved): the row after the last of them
/// takes the place, at the top, in the middle and at the end.
#[test]
fn several_rows_leave_and_the_next_takes_the_place() {
    crate::gtk_test::run("several_rows_leave_and_the_next_takes_the_place", || {
        for (rows, next) in [(vec![ROWS, ROWS - 1], ROWS - 2), (vec![150, 149, 148], 147), (vec![3, 2, 1], 4)] {
            let bench = Bench::new();
            bench.on(&rows);
            bench.leave(&rows, AfterMove::Next);
            bench.is_on(next, &format!("rows {rows:?}"));
        }
    });
}

/// Go To's commands, Move to… and Label As… (pickers), and Delete Forever's question are dialogs over the window: they
/// hold the keyboard while the rows leave, then give it back. It goes to the next row, not to the widget the dialog
/// saved (another row by then, or none), whether the rows leave before the dialog closes or after.
#[test]
fn a_dialog_over_the_window_gives_the_keyboard_back_to_the_next_row() {
    crate::gtk_test::run("a_dialog_over_the_window_gives_the_keyboard_back_to_the_next_row", || {
        for (way, question) in [("Go To or a picker", false), ("Delete Forever's question", true)] {
            for closes_first in [false, true] {
                let bench = Bench::new();
                bench.on(&[150]);
                let dialog: adw::Dialog = if question {
                    let alert = adw::AlertDialog::new(Some("Delete Forever?"), None);
                    alert.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete Forever")]);
                    alert.upcast()
                } else {
                    let field = gtk::SearchEntry::new();
                    let dialog = adw::Dialog::builder().child(&field).content_width(300).content_height(200).build();
                    let focused = field.clone();
                    dialog.connect_map(move |_| {
                        focused.grab_focus();
                    });
                    dialog
                };
                let closed = Rc::new(Cell::new(false));
                {
                    let closed = Rc::clone(&closed);
                    dialog.connect_closed(move |_| closed.set(true));
                }
                dialog.present(Some(&bench.window));
                settle_until("the dialog has the keyboard", || bench.focused().is_none());
                if closes_first {
                    dialog.close();
                    settle_until("the dialog closed", || closed.get());
                    bench.leave(&[150], AfterMove::Next);
                } else {
                    bench.leave(&[150], AfterMove::Next);
                    assert_eq!(bench.selected(), [149], "{way}: selected while the dialog is still open");
                    dialog.close();
                    settle_until("the dialog closed", || closed.get());
                }
                bench.is_on(149, &format!("{way}, the dialog closing {}", if closes_first { "first" } else { "after" }));
            }
        }
    });
}

/// A hover button on the row selected (Archive, Trash, Spam, Read on its row) holds the keyboard as it is pressed:
/// the row goes and the next takes its place and the focus.
#[test]
fn a_hover_button_on_the_selected_row_keeps_the_place() {
    crate::gtk_test::run("a_hover_button_on_the_selected_row_keeps_the_place", || {
        let bench = Bench::new();
        bench.on(&[150]);
        let button = bench.row_widget(150).and_then(|row| row.last_child()).expect("the row's button");
        button.grab_focus();
        settle();
        bench.leave(&[150], AfterMove::Next);
        bench.is_on(149, "a hover button on the row selected");
    });
}

/// A hover button on another row acts on that row alone: the row read stays selected, with the keyboard.
#[test]
fn a_hover_button_on_another_row_leaves_the_place_as_it_is() {
    crate::gtk_test::run("a_hover_button_on_another_row_leaves_the_place_as_it_is", || {
        let bench = Bench::new();
        bench.on(&[150]);
        bench.leave(&[160], AfterMove::Next);
        bench.is_on(150, "a hover button on another row");
        bench.leave(&[140], AfterMove::Next);
        bench.is_on(150, "a hover button on a row below");
    });
}

/// A viewer or composer window acting on the message shown in the main window's list (or a notification's button):
/// the other window has the keyboard; the main window's own focus goes to the next row, ready when it is back.
#[test]
fn another_window_acting_keeps_the_lists_place() {
    crate::gtk_test::run("another_window_acting_keeps_the_lists_place", || {
        let bench = Bench::new();
        bench.on(&[150]);
        let other_field = gtk::Entry::new();
        let other = adw::Window::builder().content(&other_field).default_width(300).default_height(200).build();
        other.present();
        other_field.grab_focus();
        settle();
        bench.leave(&[150], AfterMove::Next);
        assert_eq!(bench.selected(), [149], "another window: the row after is selected at once");
        other.destroy();
        bench.window.present();
        settle();
        bench.is_on(149, "back in the list's window");
    });
}

/// Rows dragged out of the list onto a place (a folder, Trash): the drag leaves the keyboard in the list, and the row
/// after them takes the place.
#[test]
fn a_drop_keeps_the_place() {
    crate::gtk_test::run("a_drop_keeps_the_place", || {
        let bench = Bench::new();
        bench.on(&[150, 149]);
        bench.leave(&[150, 149], AfterMove::Next);
        bench.is_on(148, "rows dropped on a place");
    });
}

/// Undo brings the rows back and the keyboard with them: by Ctrl+Z in the list, and by the toast's Undo, whose button
/// had the focus a moment and is gone.
#[test]
fn undo_brings_the_rows_back_and_the_keyboard_to_them() {
    crate::gtk_test::run("undo_brings_the_rows_back_and_the_keyboard_to_them", || {
        for by_toast in [false, true] {
            let bench = Bench::new();
            bench.on(&[150, 149]);
            bench.leave(&[150, 149], AfterMove::Next);
            bench.is_on(148, "moved");
            if by_toast {
                let toast = adw::Toast::builder().title("2 conversations archived").button_label("Undo").timeout(0).build();
                bench.toasts.add_toast(toast.clone());
                settle();
                let undo = descendants(bench.toasts.upcast_ref())
                    .into_iter()
                    .find(|widget| widget.downcast_ref::<gtk::Button>().is_some_and(|button| button.label().as_deref() == Some("Undo")))
                    .expect("the toast's Undo");
                undo.grab_focus();
                settle();
                assert_eq!(bench.focused(), None, "the toast's button has the keyboard");
                bench.come_back(&[150, 149]);
                toast.dismiss();
                settle_until("the toast is gone", || {
                    descendants(bench.toasts.upcast_ref()).iter().all(|widget| widget.downcast_ref::<gtk::Button>().is_none_or(|button| button.label().as_deref() != Some("Undo")))
                });
                settle();
            } else {
                bench.come_back(&[150, 149]);
            }
            assert_eq!(bench.position(150), 150, "back where it was");
            bench.is_on(150, if by_toast { "the toast's Undo" } else { "Ctrl+Z" });
        }
    });
}

fn descendants(widget: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut found = Vec::new();
    let mut stack = vec![widget.clone()];
    while let Some(widget) = stack.pop() {
        let mut child = widget.first_child();
        while let Some(next) = child {
            stack.push(next.clone());
            child = next.next_sibling();
        }
        found.push(widget);
    }
    found
}

/// After Archiving or Deleting says Previous: the row before takes the place; Back to the List: nothing is selected,
/// and the keyboard stays where the rows were, on the row that took their place.
#[test]
fn previous_and_back_to_the_list_keep_the_keyboard_there() {
    crate::gtk_test::run("previous_and_back_to_the_list_keep_the_keyboard_there", || {
        let bench = Bench::new();
        bench.on(&[150]);
        bench.leave(&[150], AfterMove::Previous);
        bench.is_on(151, "Previous");

        let bench = Bench::new();
        bench.on(&[150]);
        bench.leave(&[150], AfterMove::List);
        assert!(bench.selected().is_empty(), "Back to the List selects nothing");
        assert_eq!(bench.focused(), Some(149), "the keyboard where the row was");
    });
}

/// The person reading in the conversation (its focus there) moves a message by a key: the next row is selected, and
/// the keyboard stays where the person is reading.
#[test]
fn reading_elsewhere_keeps_the_keyboard_there() {
    crate::gtk_test::run("reading_elsewhere_keeps_the_keyboard_there", || {
        let bench = Bench::new();
        bench.on(&[150]);
        bench.pane.grab_focus();
        settle();
        bench.leave(&[150], AfterMove::Next);
        assert_eq!(bench.selected(), [149]);
        assert_eq!(GtkWindowExt::focus(&bench.window).as_ref(), Some(bench.pane.upcast_ref::<gtk::Widget>()), "reading goes on");
    });
}
