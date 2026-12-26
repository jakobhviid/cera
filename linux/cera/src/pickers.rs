//! Move to… and Label As… on GNOME (DESIGN.md, "Go To and the keyboard"): searchable pickers on Go To's engine
//! (`quickpick`), over what the core offers for the rows selected (`cera_core::pickers`). Each is an `AdwDialog` as Go
//! To is: a field, and the places under it, those picked most lately first; Up and Down move, Escape leaves.
//!
//! - **Move to…** (Ctrl+Shift+M): Return or a click moves to the row; the first row before anything is typed is the
//!   one used most lately, marked "Suggested", so Ctrl+Shift+M, Return is Move to Suggested Folder. The last row is
//!   "New Folder “…”" for the text typed.
//! - **Label As…** (Ctrl+B): a check per label showing it on every row, some or none. A click or Shift+Return turns
//!   the highlighted one; Return applies, and with nothing turned yet it checks the highlighted label first, so
//!   Ctrl+B, a name, Return labels the rows with it. The last row is "New Label “…”", which is made and added.
//!
//! What is picked is learned per typed text in `pickers.json`, on this device only, as Go To learns in `goto.json`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::SystemTime;

use adw::prelude::*;
use cera_core::pickers::{AccountLabels, Check, LabelTarget, Target, fold_name, label_changes, label_targets, move_targets};
use cera_core::places::{Kind as PlaceKind, Places};
use gtk::{gdk, glib};
use quickpick::{Candidate, Entry, FileStore, Kind, Query, Ranker};

use crate::mail_window::MailWindow;
use crate::tasks;
use crate::triage::{self, Group, Selection, To, counted};

/// A row the picker offers.
#[derive(Clone)]
struct Row {
    /// What the picker learns it by: `move:` or `label:` and the core's key.
    id: String,
    title: String,
    /// The folders it is inside.
    detail: Option<String>,
    /// "Folder", "Mailbox", "Label".
    kind: &'static str,
}

/// What a row of the list shows: one of the rows offered, or the new place for the text typed.
#[derive(Clone)]
enum Shown {
    Row(usize),
    New(String),
}

/// What the person did.
enum Done {
    /// Move to…: the row picked.
    Picked(usize),
    /// Move to…: New Folder with the text typed.
    New(String),
    /// Label As…: each row's state now, and a label to make and add.
    Applied { checks: Vec<Check>, new: Option<String> },
}

/// A picker's words and rows.
struct Spec {
    title: &'static str,
    placeholder: &'static str,
    /// "New Folder", "New Label".
    new_words: &'static str,
    rows: Vec<Row>,
    /// Label As…: each row's state over the selection.
    checks: Option<Vec<Check>>,
}

/// The pickers, kept for the window's life, with what they have learned.
pub struct Pickers {
    store: RefCell<Option<FileStore>>,
}

impl Pickers {
    pub fn new() -> Rc<Self> {
        let store = cera_linux::paths::paths().map(|paths| FileStore::open(paths.data.join("pickers.json")));
        Rc::new(Self { store: RefCell::new(store) })
    }

    fn learn(&self, id: &str, typed: &str) {
        let mut store = self.store.borrow_mut();
        let Some(store) = store.as_mut() else { return };
        let key = Query::parse(typed).key();
        let now = SystemTime::now();
        store.change(|learned| if key.is_empty() { learned.used(id, now) } else { learned.picked(id, &key, now) });
        if let Err(error) = store.save() {
            glib::g_warning!("cera", "The pickers could not keep what they learned: {error}");
        }
    }

    fn used(&self, id: &str) -> bool {
        self.store.borrow().as_ref().is_some_and(|store| store.store().last_used(id).is_some())
    }

    /// The rows shown for `text`: those used most lately first before anything is typed, else the ranked matches;
    /// last, the new place for the text, unless a row has its name.
    fn shown(&self, text: &str, rows: &[Row], candidates: &[Candidate]) -> Vec<Shown> {
        let index: HashMap<&str, usize> = rows.iter().enumerate().map(|(at, row)| (row.id.as_str(), at)).collect();
        let query = Query::parse(text.trim_start_matches('>'));
        let store_guard = self.store.borrow();
        let empty = quickpick::Store::new();
        let store = store_guard.as_ref().map_or(&empty, FileStore::store);
        let ranker = Ranker::new(store, SystemTime::now());
        let hits = if query.is_empty() { ranker.initial(candidates, usize::MAX) } else { ranker.rank(&query, candidates) };
        let mut shown: Vec<Shown> = hits.iter().filter_map(|hit| index.get(hit.id()).map(|&at| Shown::Row(at))).collect();
        let words = text.trim();
        if !words.is_empty() && !rows.iter().any(|row| fold_name(&row.title) == fold_name(words)) {
            shown.push(Shown::New(words.to_owned()));
        }
        shown
    }

    /// Opens a picker over `parent`; `done` is told what the person did, unless they left with Escape.
    fn open(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>, spec: Spec, done: impl Fn(Done) + 'static) {
        let rows = Rc::new(spec.rows);
        let labels = spec.checks.is_some();
        let first_checks = Rc::new(spec.checks.unwrap_or_default());
        let checks = Rc::new(RefCell::new(first_checks.to_vec()));
        let turned = Rc::new(Cell::new(false));
        let candidates: Rc<Vec<Candidate>> = Rc::new(
            rows.iter()
                .map(|row| {
                    let entry = Entry::new(row.id.clone(), Kind::Place, row.title.clone());
                    Candidate::new(match &row.detail {
                        Some(within) => entry.detail(within.clone()).terms([within.clone()]),
                        None => entry,
                    })
                })
                .collect(),
        );
        let store = gtk::gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::builder().model(&store).autoselect(true).build();
        let suggested = Rc::new(RefCell::new(None::<String>));
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&factory(Rc::clone(&rows), Rc::clone(&checks), spec.new_words, Rc::clone(&suggested)))
            .single_click_activate(true)
            // The focus stays in the field, so Return always applies and a click only turns a check.
            .can_focus(false)
            .build();
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label(spec.title)]);
        let scrolled =
            gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        let entry = gtk::SearchEntry::builder().placeholder_text(spec.placeholder).hexpand(true).build();
        entry.update_property(&[gtk::accessible::Property::Label(spec.title)]);
        let bar = gtk::Box::builder().margin_start(12).margin_end(12).margin_top(12).margin_bottom(6).build();
        bar.append(&entry);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&bar);
        toolbar.set_content(Some(&scrolled));
        let apply = gtk::Button::builder().label("_Apply").use_underline(true).build();
        if labels {
            apply.add_css_class("suggested-action");
            let hint = gtk::Label::builder()
                .label("Click or Shift+Return to check, Return to apply")
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .build();
            hint.add_css_class("dimmed");
            hint.add_css_class("caption");
            let foot = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_top(6).margin_bottom(12).build();
            foot.append(&hint);
            foot.append(&apply);
            toolbar.add_bottom_bar(&foot);
        }
        let dialog = adw::Dialog::builder().title(spec.title).content_width(480).content_height(420).child(&toolbar).build();

        let fill = {
            let (this, store, rows, candidates, list, selection, suggested) = (
                Rc::clone(self),
                store.clone(),
                Rc::clone(&rows),
                Rc::clone(&candidates),
                list.clone(),
                selection.clone(),
                Rc::clone(&suggested),
            );
            move |text: &str| {
                let shown = this.shown(text, &rows, &candidates);
                // Move to…'s first row before anything is typed, when it was used before: what Ctrl+Shift+M, Return
                // moves to.
                let first = match shown.first() {
                    Some(Shown::Row(at)) if !labels && text.trim().is_empty() && this.used(&rows[*at].id) => Some(rows[*at].id.clone()),
                    _ => None,
                };
                suggested.replace(first);
                let objects: Vec<glib::BoxedAnyObject> = shown.into_iter().map(glib::BoxedAnyObject::new).collect();
                store.splice(0, store.n_items(), &objects);
                if store.n_items() > 0 {
                    selection.set_selected(0);
                    if list.is_mapped() {
                        list.scroll_to(0, gtk::ListScrollFlags::NONE, None);
                    }
                }
            }
        };
        let shown_at = {
            let store = store.clone();
            move |at: u32| store.item(at).and_downcast::<glib::BoxedAnyObject>().map(|item| item.borrow::<Shown>().clone())
        };
        let done = Rc::new(done);
        // Turns the check of the row at `at`, drawing it again in place.
        let turn = {
            let (store, checks, first_checks, turned, shown_at) =
                (store.clone(), Rc::clone(&checks), Rc::clone(&first_checks), Rc::clone(&turned), shown_at.clone());
            move |at: u32| {
                let Some(Shown::Row(index)) = shown_at(at) else { return };
                {
                    let mut checks = checks.borrow_mut();
                    checks[index] = checks[index].toggled(first_checks[index]);
                }
                turned.set(true);
                store.splice(at, 1, &[glib::BoxedAnyObject::new(Shown::Row(index))]);
            }
        };
        // Label As… applies: the checks as they stand, `new` a label to make and add.
        let finish = {
            let (this, dialog, done, checks, first_checks, rows) =
                (Rc::clone(self), dialog.clone(), Rc::clone(&done), Rc::clone(&checks), Rc::clone(&first_checks), Rc::clone(&rows));
            move |new: Option<String>| {
                let checks = checks.borrow().clone();
                for (at, (now, was)) in checks.iter().zip(first_checks.iter()).enumerate() {
                    if *now == Check::All && *was != Check::All {
                        this.learn(&rows[at].id, "");
                    }
                }
                dialog.close();
                done(Done::Applied { checks, new });
            }
        };
        // Return, or a click in Move to…: the row's act.
        let choose = {
            let (this, entry, dialog, done, checks, turned, rows, finish, turn) = (
                Rc::clone(self),
                entry.clone(),
                dialog.clone(),
                Rc::clone(&done),
                Rc::clone(&checks),
                Rc::clone(&turned),
                Rc::clone(&rows),
                finish.clone(),
                turn.clone(),
            );
            move |at: u32, clicked: bool| {
                let typed = entry.text().to_string();
                match (shown_at(at), labels) {
                    (Some(Shown::Row(index)), false) => {
                        this.learn(&rows[index].id, &typed);
                        dialog.close();
                        done(Done::Picked(index));
                    }
                    (Some(Shown::New(name)), false) => {
                        dialog.close();
                        done(Done::New(name));
                    }
                    (Some(Shown::Row(_)), true) if clicked => turn(at),
                    (Some(Shown::Row(index)), true) => {
                        if !turned.get() {
                            checks.borrow_mut()[index] = Check::All;
                            this.learn(&rows[index].id, &typed);
                        }
                        finish(None);
                    }
                    (Some(Shown::New(name)), true) => finish(Some(name)),
                    (None, true) => finish(None),
                    (None, false) => {}
                }
            }
        };
        {
            let fill = fill.clone();
            entry.connect_search_changed(move |entry| fill(&entry.text()));
        }
        {
            let (choose, selection) = (choose.clone(), selection.clone());
            entry.connect_activate(move |_| choose(selection.selected(), false));
        }
        {
            let choose = choose.clone();
            list.connect_activate(move |_, at| choose(at, true));
        }
        {
            let finish = finish.clone();
            apply.connect_clicked(move |_| finish(None));
        }
        // The arrows move the selection while the focus stays in the field; Shift+Return turns a check.
        let keys = gtk::EventControllerKey::new();
        {
            let (selection, list, turn, choose) = (selection.clone(), list.clone(), turn.clone(), choose.clone());
            keys.connect_key_pressed(move |_, key, _, modifiers| {
                let count = selection.n_items();
                if count == 0 {
                    return glib::Propagation::Proceed;
                }
                let at = selection.selected().min(count - 1);
                if labels && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) && modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
                    if matches!(store_item(&selection, at), Some(Shown::New(_))) {
                        choose(at, false);
                    } else {
                        turn(at);
                        selection.set_selected(at);
                    }
                    return glib::Propagation::Stop;
                }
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
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        entry.add_controller(keys);
        fill("");
        {
            let dialog = dialog.clone();
            entry.connect_stop_search(move |_| {
                dialog.close();
            });
        }
        dialog.present(Some(parent));
        entry.grab_focus();
    }
}

fn store_item(selection: &gtk::SingleSelection, at: u32) -> Option<Shown> {
    selection.item(at).and_downcast::<glib::BoxedAnyObject>().map(|item| item.borrow::<Shown>().clone())
}

/// A row: the check (Label As…), the title with the folders above it under it, then its kind, dimly.
fn factory(rows: Rc<Vec<Row>>, checks: Rc<RefCell<Vec<Check>>>, new_words: &'static str, suggested: Rc<RefCell<Option<String>>>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let labels = !checks.borrow().is_empty();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let check = gtk::CheckButton::builder().can_target(false).can_focus(false).visible(labels).build();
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
        let row = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        row.append(&check);
        row.append(&texts);
        row.append(&kind);
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(object), Some(child)) = (item.item().and_downcast::<glib::BoxedAnyObject>(), item.child()) else { return };
        let shown = object.borrow::<Shown>().clone();
        let check = child.first_child().and_downcast::<gtk::CheckButton>();
        let texts = check.as_ref().and_then(|check| check.next_sibling());
        let title = texts.as_ref().and_then(gtk::Widget::first_child).and_downcast::<gtk::Label>();
        let detail = title.as_ref().and_then(|title| title.next_sibling()).and_downcast::<gtk::Label>();
        let kind = texts.as_ref().and_then(gtk::Widget::next_sibling).and_downcast::<gtk::Label>();
        let (Some(check), Some(title), Some(detail), Some(kind)) = (check, title, detail, kind) else { return };
        let (words, under, what, state) = match &shown {
            Shown::Row(at) => {
                let row = &rows[*at];
                let what = if suggested.borrow().as_deref() == Some(row.id.as_str()) { "Suggested" } else { row.kind };
                (row.title.clone(), row.detail.clone(), what, checks.borrow().get(*at).copied())
            }
            Shown::New(name) => (format!("{new_words} “{name}”"), None, "New", None),
        };
        title.set_label(&words);
        detail.set_label(under.as_deref().unwrap_or_default());
        detail.set_visible(under.is_some());
        kind.set_label(what);
        check.set_opacity(if state.is_some() { 1.0 } else { 0.0 });
        check.set_active(state == Some(Check::All));
        check.set_inconsistent(state == Some(Check::Some));
        let checked = match state {
            Some(Check::All) => Some("checked"),
            Some(Check::Some) => Some("on some"),
            Some(Check::None) => Some("not checked"),
            None => None,
        };
        let spoken = [Some(words.as_str()), under.as_deref(), Some(what), checked].into_iter().flatten().collect::<Vec<_>>().join(", ");
        child.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    });
    factory
}

/// The folders a target is inside, as its row's second line.
fn within(target: &Target) -> Option<String> {
    (!target.within.is_empty()).then(|| format!("in {}", target.within.join(" ▸ ")))
}

fn move_rows(targets: &[Target]) -> Vec<Row> {
    targets
        .iter()
        .map(|target| Row {
            id: format!("move:{}", target.key),
            title: target.name.clone(),
            detail: within(target),
            kind: if target.kind == PlaceKind::Folder { "Folder" } else { "Mailbox" },
        })
        .collect()
}

/// Each group's place in a target, in the order of the groups.
fn each_of(selection: &Selection, each: &[(usize, u64)]) -> Option<Vec<u64>> {
    selection
        .touched
        .iter()
        .map(|touched| each.iter().find(|(account, _)| *account == touched.account).map(|(_, id)| *id))
        .collect()
}

/// Where Move to… can move the rows selected.
pub fn move_targets_for(window: &MailWindow, selection: &Selection) -> Vec<Target> {
    let places = window.account_places();
    let accounts: Vec<&Places> = places.iter().collect();
    move_targets(&accounts, &selection.touched)
}

/// The labels Label As… offers for the rows selected, every one unchecked: Go To's "Label As" rows.
pub fn label_names_for(window: &MailWindow, selection: &Selection) -> Vec<LabelTarget> {
    let places = window.account_places();
    let mut accounts = Vec::new();
    for touched in &selection.touched {
        if accounts.iter().any(|(account, _)| *account == touched.account) {
            continue;
        }
        if let Some(places) = places.get(touched.account) {
            accounts.push((touched.account, places.labels.clone()));
        }
    }
    let labels: Vec<AccountLabels<'_>> =
        accounts.iter().map(|(account, labels)| AccountLabels { account: *account, labels, checks: &[] }).collect();
    label_targets(&labels)
}

/// Moves the rows selected to `target`.
fn move_into(window: &MailWindow, selection: Selection, target: &Target) {
    let Some(ids) = each_of(&selection, &target.each) else { return };
    let to = match target.kind {
        PlaceKind::Inbox | PlaceKind::Archive | PlaceKind::Spam | PlaceKind::Trash => To::System(target.kind),
        _ => To::Each { ids, name: target.name.clone() },
    };
    triage::move_to(window, selection.groups, selection.keys, to, selection.threads);
}

/// Move to… over the rows selected (Ctrl+Shift+M).
pub fn move_to(window: &MailWindow) {
    let Some(selection) = triage::selection(window) else { return };
    let targets = move_targets_for(window, &selection);
    let spec = Spec {
        title: "Move to…",
        placeholder: "Move to a folder",
        new_words: "New Folder",
        rows: move_rows(&targets),
        checks: None,
    };
    let (target_window, selection) = (window.clone(), RefCell::new(Some(selection)));
    window.pickers().open(window.window(), spec, move |done| {
        let Some(selection) = selection.borrow_mut().take() else { return };
        match done {
            Done::Picked(at) => move_into(&target_window, selection, &targets[at]),
            Done::New(name) => {
                triage::move_to(&target_window, selection.groups, selection.keys, To::New(name), selection.threads)
            }
            Done::Applied { .. } => {}
        }
    });
}

/// Go To's "Move to <name>": the move to the target with `key`, if the rows selected can go there.
pub fn move_by_key(window: &MailWindow, key: &str) {
    let Some(selection) = triage::selection(window) else { return };
    let targets = move_targets_for(window, &selection);
    if let Some(target) = targets.iter().find(|target| target.key == key) {
        window.pickers().learn(&format!("move:{key}"), "");
        move_into(window, selection, target);
    }
}

/// Go To's "Label As <name>": the label with `key` added to the rows selected.
pub fn label_by_key(window: &MailWindow, key: &str) {
    let Some(selection) = triage::selection(window) else { return };
    let mut targets = label_names_for(window, &selection);
    let Some(at) = targets.iter().position(|target| target.key == key) else { return };
    window.pickers().learn(&format!("label:{key}"), "");
    let target = targets.swap_remove(at);
    apply_labels(window, selection, &[target], &[Check::All], None);
}

/// Label As… over the rows selected (Ctrl+B): each label's state is read from the store first.
pub fn label_as(window: &MailWindow) {
    let Some(selection) = triage::selection(window) else { return };
    let places = window.account_places();
    let reads: Vec<(usize, Group)> = selection.touched.iter().map(|touched| touched.account).zip(selection.groups.iter().cloned()).collect();
    let window = window.clone();
    tasks::run(
        async move {
            let mut read = Vec::new();
            for (account, group) in reads {
                read.push((account, group.account.label_checks(group.threads, &group.ids).await.map_err(|error| error.to_string())?));
            }
            Ok::<_, String>(read)
        },
        move |read| match read {
            Ok(read) => {
                // One account's groups together: a label's state over all its rows.
                let mut each: Vec<(usize, Vec<(u64, Check)>)> = Vec::new();
                for (account, checks) in read {
                    match each.iter_mut().find(|(known, _)| *known == account) {
                        Some((_, known)) => {
                            let labels = places.get(account).map(|places| places.labels.clone()).unwrap_or_default();
                            *known = labels
                                .iter()
                                .filter_map(|label| {
                                    let of = |list: &[(u64, Check)]| list.iter().find(|(id, _)| *id == label.id).map_or(Check::None, |(_, check)| *check);
                                    let together = of(known).and(of(&checks));
                                    (together != Check::None).then_some((label.id, together))
                                })
                                .collect();
                        }
                        None => each.push((account, checks)),
                    }
                }
                let labels: Vec<AccountLabels<'_>> = each
                    .iter()
                    .filter_map(|(account, checks)| {
                        places.get(*account).map(|places| AccountLabels { account: *account, labels: &places.labels, checks })
                    })
                    .collect();
                let targets = label_targets(&labels);
                open_labels(&window, selection, targets);
            }
            Err(problem) => window.toast(&format!("Could not read the labels: {problem}")),
        },
    );
}

fn open_labels(window: &MailWindow, selection: Selection, targets: Vec<LabelTarget>) {
    let rows = targets
        .iter()
        .map(|target| Row { id: format!("label:{}", target.key), title: target.name.clone(), detail: None, kind: "Label" })
        .collect();
    let checks: Vec<Check> = targets.iter().map(|target| target.check).collect();
    let spec = Spec { title: "Label As…", placeholder: "Label as", new_words: "New Label", rows, checks: Some(checks) };
    let (target_window, selection) = (window.clone(), RefCell::new(Some(selection)));
    window.pickers().open(window.window(), spec, move |done| {
        let Done::Applied { checks, new } = done else { return };
        let Some(selection) = selection.borrow_mut().take() else { return };
        apply_labels(&target_window, selection, &targets, &checks, new);
    });
}

/// Applies Label As…'s checks (`chosen`, one per target) and `new`, a label to make and add, to the rows selected.
fn apply_labels(window: &MailWindow, selection: Selection, targets: &[LabelTarget], chosen: &[Check], new: Option<String>) {
    let changes = label_changes(targets, chosen);
    if changes.is_empty() && new.is_none() {
        return;
    }
    let added: Vec<&str> = targets
        .iter()
        .zip(chosen)
        .filter(|(target, now)| **now == Check::All && target.check != Check::All)
        .map(|(target, _)| target.name.as_str())
        .chain(new.as_deref().map(str::trim))
        .collect();
    let removed: Vec<&str> = targets
        .iter()
        .zip(chosen)
        .filter(|(target, now)| **now == Check::None && target.check != Check::None)
        .map(|(target, _)| target.name.as_str())
        .collect();
    let (count, threads) = (selection.keys.len(), selection.threads);
    let within = counted(count, threads, true).to_lowercase();
    let words = match (added.as_slice(), removed.as_slice()) {
        ([one], []) => format!("{} labelled {one}", counted(count, threads, false)),
        ([], [one]) => format!("{one} taken off {within}"),
        _ => format!("Labels changed on {within}"),
    };
    let groups: Vec<(Group, cera_core::pickers::LabelChange)> = selection
        .groups
        .iter()
        .zip(&selection.touched)
        .map(|(group, touched)| {
            let change = changes.iter().find(|(account, _)| *account == touched.account).map(|(_, change)| change.clone()).unwrap_or_default();
            (group.clone(), change)
        })
        .collect();
    triage::label(window, groups, new, selection.keys, words);
}
