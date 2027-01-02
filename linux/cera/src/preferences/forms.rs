//! Preferences drawing the core's forms (`cera_core::rules`, DESIGN.md, "Settings and Preferences", Mail Rules): a form
//! is a list of [`SettingsRow`]s with every word, choice and order the core's, and what the window does is draw a
//! control for each kind of control the row says and send a change back by the row's key, as the Mac's Settings does
//! over the wire. GNOME has the account in its own process, so the session that holds the form is here ([`Page`]) and
//! its acts are the core's ([`cera_core::rules::acts`]), the same calls, one request each, as the Mac's core makes.
//!
//! Two kinds of drawing: **a page** of groups pushed over Preferences ([`Page`], Folders and Labels and a folder's or
//! label's editor), and **a question** put in an `AdwAlertDialog` (Copy Contacts To's preview and Turn Off, in
//! `sync.rs`, which read the rows with the helpers here). A page drawn again after a change keeps the widgets a change
//! of text, or of a choice the widget already shows, leaves as they are, so typing is never interrupted.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use adw::prelude::*;
use cera_core::actions::Pending;
use cera_core::rules::acts::{self, Acted};
use cera_core::rules::{Form, PAGE};
use cera_wire::messages::{Question, Value};
use cera_wire::views::{Choice, Control, SettingsRow};
use gtk::glib;

use super::rules::{Rules, push, save_button};
use crate::tasks;

/// The key the core names a row by in its form (`rules:<key>`), which a change is sent by.
pub(super) fn key_of(row: &SettingsRow) -> &str {
    row.key.strip_prefix(PAGE).and_then(|rest| rest.strip_prefix(':')).unwrap_or(&row.key)
}

/// The rows of a form after its head, which says the sheet's title and what leaving it is called.
pub(super) fn body(rows: &[SettingsRow]) -> &[SettingsRow] {
    match rows.first() {
        Some(first) if first.head => &rows[1..],
        _ => rows,
    }
}

/// Words alone: a row with neither a title nor a control.
pub(super) fn is_said(row: &SettingsRow) -> bool {
    row.title.is_empty() && row.slots.is_empty()
}

/// A row's one control.
pub(super) fn control(row: &SettingsRow) -> Option<&Control> {
    row.slots.first().map(|slot| &slot.control)
}

/// What a row asks before its act: an `AdwAlertDialog` in the core's words, its confirm answer drawn as destructive.
pub(super) fn ask(over: &impl IsA<gtk::Widget>, question: &Question, destructive: bool, then: impl Fn() + 'static) {
    let dialog = adw::AlertDialog::new(Some(&question.title), Some(&question.words));
    dialog.add_responses(&[("cancel", &question.cancel), ("confirm", &question.confirm)]);
    if destructive || question.destructive {
        dialog.set_response_appearance("confirm", adw::ResponseAppearance::Destructive);
    }
    dialog.set_close_response("cancel");
    dialog.connect_response(Some("confirm"), move |_, _| then());
    dialog.present(Some(over));
}

/// The rows as the page shows them: what a change of text or of a choice leaves to its widget is not part of the shape.
fn shape(rows: &[SettingsRow]) -> Vec<SettingsRow> {
    // Not the head: it says the page's title, which follows the name typed, and the page's title is not drawn again here.
    let mut rows = body(rows).to_vec();
    for row in &mut rows {
        for slot in &mut row.slots {
            match &mut slot.control {
                Control::Text { value, .. } | Control::Area { value, .. } => value.clear(),
                Control::Choice { selected, .. } => {
                    selected.clear();
                    row.meaning.clear();
                }
                // The question a button asks names what it is for (a place's own name): asked of the form as it is when pressed.
                Control::Button { asks: Some(question), .. } => {
                    question.title.clear();
                    question.words.clear();
                }
                _ => {}
            }
        }
    }
    rows
}

/// A change of the control `key`, and a row that opens another form, as the page is told of them.
type Change = Rc<dyn Fn(&str, Value)>;
/// What a page adds to a row that opens another form: the row, its widget, and how many folders it is inside.
pub(super) type Decorate = Rc<dyn Fn(&SettingsRow, &adw::ActionRow, usize)>;
type Opens = Box<dyn Fn(&Rc<Page>, &str)>;
/// What a button asks at the moment it is pressed, by its key.
type Asks = Rc<dyn Fn(&str) -> Option<Question>>;

/// What a page does for the controls it draws.
#[derive(Clone)]
struct Hooks {
    /// A change of the control `key`.
    change: Change,
    /// A row that opens another form: its act, `open:<what>[:<id>]`.
    open: Rc<dyn Fn(&str)>,
    /// What the button `key` asks now, in the form's words as they are when it is pressed.
    asks: Asks,
    /// A row that opens another form is drawn: the page may add to it (`level` the em spaces its title began with).
    decorate: Option<Decorate>,
}

/// A form's rows as groups: each run of rows with the same group's title one `AdwPreferencesGroup`, whose first row, if
/// it is words alone, is the group's description; a destructive answer stands in a group of its own, and Save is not
/// drawn here (the header bar's button is it).
fn groups(rows: &[SettingsRow], hooks: &Hooks) -> Vec<adw::PreferencesGroup> {
    let mut made: Vec<adw::PreferencesGroup> = Vec::new();
    let mut heading: Option<&str> = None;
    for row in body(rows) {
        if key_of(row) == "save" {
            continue;
        }
        let alone = matches!(control(row), Some(Control::Button { destructive: true, .. }));
        let fresh = heading != Some(row.group.as_str()) || alone;
        if fresh {
            let group = adw::PreferencesGroup::new();
            if !row.group.is_empty() {
                group.set_title(&glib::markup_escape_text(&row.group));
            }
            made.push(group);
        }
        // The row after a destructive answer starts a group of its own again.
        heading = if alone { None } else { Some(row.group.as_str()) };
        let Some(group) = made.last() else { continue };
        if is_said(row) {
            if fresh {
                group.set_description(Some(&glib::markup_escape_text(&row.meaning)));
            } else {
                group.add(&adw::ActionRow::builder().title(glib::markup_escape_text(&row.meaning)).css_classes(["dim-label"]).build());
            }
        } else if let Some(widget) = draw(row, hooks) {
            group.add(&widget);
        }
    }
    made
}

fn draw(row: &SettingsRow, hooks: &Hooks) -> Option<gtk::Widget> {
    let key = key_of(row).to_owned();
    let title = glib::markup_escape_text(&row.title);
    let meaning = glib::markup_escape_text(&row.meaning);
    Some(match control(row)? {
        Control::Switch { on, .. } => {
            let widget = adw::SwitchRow::builder().title(title).subtitle(meaning).active(*on).build();
            let change = Rc::clone(&hooks.change);
            widget.connect_active_notify(move |widget| change(&key, Value::Switch(widget.is_active())));
            widget.upcast()
        }
        // Words where the setting cannot be changed now: dimmed, with the reason.
        Control::Note { words } => adw::ActionRow::builder().title(title).subtitle(glib::markup_escape_text(words)).css_classes(["dim-label"]).build().upcast(),
        Control::Text { value, .. } => {
            let widget = adw::EntryRow::builder().title(title).text(value).build();
            let change = Rc::clone(&hooks.change);
            widget.connect_changed(move |widget| change(&key, Value::Text(widget.text().to_string())));
            widget.upcast()
        }
        Control::Choice { options, selected } if is_colours(options) => {
            let widget = adw::ActionRow::builder().title(title).build();
            let change = Rc::clone(&hooks.change);
            let explained = (!row.meaning.is_empty()).then(|| row.meaning.clone());
            widget.add_suffix(&colour_grid(options, selected, explained.as_deref(), Rc::new(move |chosen: &str| change(&key, Value::Choice(chosen.to_owned())))));
            widget.upcast()
        }
        Control::Choice { options, selected } => {
            let titles: Vec<&str> = options.iter().map(|option| option.title.as_str()).collect();
            let at = options.iter().position(|option| &option.key == selected).unwrap_or(0);
            let widget = adw::ComboRow::builder().title(title).subtitle(meaning).model(&gtk::StringList::new(&titles)).selected(u32::try_from(at).unwrap_or(0)).build();
            let (change, keys) = (Rc::clone(&hooks.change), options.iter().map(|option| option.key.clone()).collect::<Vec<_>>());
            widget.connect_selected_notify(move |widget| {
                if let Some(chosen) = keys.get(widget.selected() as usize) {
                    change(&key, Value::Choice(chosen.clone()));
                }
            });
            widget.upcast()
        }
        Control::Button { title: label, act, destructive, asks, .. } => match act.as_deref() {
            // Another form: a row with a chevron, or, with no title of its own, the list's New Folder… and New Label….
            Some(act) if act.starts_with("open:") => {
                let act = act.to_owned();
                let open = Rc::clone(&hooks.open);
                if row.title.is_empty() {
                    let widget = adw::ButtonRow::builder().title(glib::markup_escape_text(label)).start_icon_name("list-add-symbolic").build();
                    widget.connect_activated(move |_| open(&act));
                    widget.upcast()
                } else {
                    let level = row.title.chars().take_while(|each| *each == '\u{2003}').count();
                    let widget = adw::ActionRow::builder().title(glib::markup_escape_text(row.title.trim_start_matches('\u{2003}'))).subtitle(meaning).activatable(true).build();
                    widget.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                    widget.connect_activated(move |_| open(&act));
                    if let Some(decorate) = &hooks.decorate {
                        decorate(row, &widget, level);
                    }
                    widget.upcast()
                }
            }
            _ => {
                // The class is set as the page was made before (GNOME's own Delete… rows): the builder's, not added.
                let widget = if *destructive {
                    adw::ButtonRow::builder().title(glib::markup_escape_text(label)).css_classes(["destructive-action"]).build()
                } else {
                    adw::ButtonRow::builder().title(glib::markup_escape_text(label)).build()
                };
                let (change, now, asked, destructive) = (Rc::clone(&hooks.change), Rc::clone(&hooks.asks), asks.is_some(), *destructive);
                widget.connect_activated(move |widget| match asked.then(|| now(&key)).flatten() {
                    Some(question) => {
                        let change = Rc::clone(&change);
                        let key = key.clone();
                        ask(widget, &question, destructive, move || change(&key, Value::Press));
                    }
                    None => change(&key, Value::Press),
                });
                widget.upcast()
            }
        },
        // A control this window has no drawing for: the row's title, so the page is never missing a line.
        _ => adw::ActionRow::builder().title(title).subtitle(meaning).css_classes(["dim-label"]).build().upcast(),
    })
}

/// Whether a choice is of colours: Proton's, by the hex each option's key is (and an empty key for Automatic).
fn is_colours(options: &[Choice]) -> bool {
    !options.is_empty() && options.iter().all(|option| option.key.is_empty() || (option.key.starts_with('#') && option.key.len() == 7))
}

/// The colours to choose from as dots, in the order the core gives them: `selected` the one a place has now, and, where
/// the core offers Automatic (an empty key, a new place's) before them, it on its own line above, chosen to begin with:
/// the colour Cera picks from the name (the sidebar's choice), saved to Proton as the place's colour (D-0060).
/// `explained` is said beside Automatic.
fn colour_grid(options: &[Choice], selected: &str, explained: Option<&str>, chosen: Rc<dyn Fn(&str)>) -> gtk::Box {
    let holder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).build();
    let grid = gtk::FlowBox::builder().max_children_per_line(10).min_children_per_line(5).selection_mode(gtk::SelectionMode::None).valign(gtk::Align::Center).build();
    let mut group_of: Option<gtk::ToggleButton> = None;
    if let Some(automatic) = options.iter().find(|option| option.key.is_empty()) {
        // Its own line above the dots, so the dots keep their columns.
        let button = gtk::ToggleButton::builder().label(&automatic.title).active(selected.is_empty()).halign(gtk::Align::Start).css_classes(["flat"]).build();
        button.set_tooltip_text(Some(explained.unwrap_or("One of Proton\u{2019}s colours, chosen from the name")));
        button.update_property(&[gtk::accessible::Property::Label(&automatic.title)]);
        group_of = Some(button.clone());
        let chosen = Rc::clone(&chosen);
        button.connect_toggled(move |button| {
            if button.is_active() {
                chosen("");
            }
        });
        holder.append(&button);
    }
    for option in options.iter().filter(|option| !option.key.is_empty()) {
        let dot = gtk::Label::new(None);
        dot.set_markup("<span size=\"large\">●</span>");
        crate::sidebar::colour_glyph(&dot, Some(&option.key));
        let own = selected.eq_ignore_ascii_case(&option.key);
        let button = gtk::ToggleButton::builder().child(&dot).tooltip_text(&option.title).active(own).css_classes(["flat", "circular"]).build();
        button.update_property(&[gtk::accessible::Property::Label(&option.title)]);
        match &group_of {
            Some(first) => button.set_group(Some(first)),
            None => group_of = Some(button.clone()),
        }
        let (chosen, hex) = (Rc::clone(&chosen), option.key.clone());
        button.connect_toggled(move |button| {
            if button.is_active() {
                chosen(&hex);
            }
        });
        grid.insert(&button, -1);
    }
    holder.append(&grid);
    holder
}

/// A form open as a page over Preferences: the core's form, the account it asks at, and the groups drawn from its rows.
pub(super) struct Page {
    rules: Rules,
    form: RefCell<Option<Form>>,
    content: adw::PreferencesPage,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    drawn: RefCell<Vec<SettingsRow>>,
    busy: Cell<bool>,
    save: RefCell<Option<gtk::Button>>,
    hooks: RefCell<Option<Hooks>>,
    /// What to do once an act that ends the form (Save, Delete) is done, with what waits for Proton's answer.
    finished: Box<dyn Fn(Vec<Pending>)>,
    /// A row that opens another form.
    opens: Opens,
    decorate: Option<Decorate>,
}

impl Page {
    /// Draws `form` and pushes it over Preferences, with Save at the end of the header where the form has one.
    pub(super) fn push(
        rules: &Rules,
        form: Form,
        finished: impl Fn(Vec<Pending>) + 'static,
        opens: impl Fn(&Rc<Page>, &str) + 'static,
        decorate: Option<Decorate>,
    ) -> Rc<Self> {
        let title = form.title();
        let page = Rc::new(Self {
            rules: rules.clone(),
            form: RefCell::new(Some(form)),
            content: adw::PreferencesPage::new(),
            groups: RefCell::new(Vec::new()),
            drawn: RefCell::new(Vec::new()),
            busy: Cell::new(false),
            save: RefCell::new(None),
            hooks: RefCell::new(None),
            finished: Box::new(finished),
            opens: Box::new(opens),
            decorate,
        });
        let weak = Rc::downgrade(&page);
        let change: Change = {
            let weak = Weak::clone(&weak);
            Rc::new(move |key, value| {
                if let Some(page) = weak.upgrade() {
                    page.change(key, value);
                }
            })
        };
        let open: Rc<dyn Fn(&str)> = {
            let weak = Weak::clone(&weak);
            Rc::new(move |act| {
                if let Some(page) = weak.upgrade() {
                    (page.opens)(&page, act);
                }
            })
        };
        let asks: Asks = {
            let weak = Weak::clone(&weak);
            Rc::new(move |key| {
                let page = weak.upgrade()?;
                let rows = page.rows();
                rows.iter().find(|row| key_of(row) == key).and_then(control).and_then(|control| match control {
                    Control::Button { asks, .. } => asks.clone(),
                    _ => None,
                })
            })
        };
        *page.hooks.borrow_mut() = Some(Hooks { change, open, asks, decorate: page.decorate.clone() });
        let rows = page.rows();
        let wants_save = rows.iter().any(|row| key_of(row) == "save");
        let button = wants_save.then(|| {
            let label = rows.iter().find(|row| key_of(row) == "save").and_then(control).and_then(|control| match control {
                Control::Button { title, .. } => Some(title.clone()),
                _ => None,
            });
            let button = save_button();
            if let Some(label) = label {
                button.set_label(&label);
            }
            let weak = Weak::clone(&weak);
            button.connect_clicked(move |_| {
                if let Some(page) = weak.upgrade() {
                    page.change("save", Value::Press);
                }
            });
            button
        });
        *page.save.borrow_mut() = button.clone();
        page.redraw(true);
        let shown = push(&rules.dialog, &title, &page.content, button.as_ref());
        // The widgets hold the page only weakly, so the navigation page keeps it while it is there.
        let kept = Rc::clone(&page);
        shown.connect_destroy(move |_| drop(Rc::clone(&kept)));
        page
    }

    /// The rows the form says now.
    fn rows(&self) -> Vec<SettingsRow> {
        self.form.borrow().as_ref().map(|form| form.rows(0)).unwrap_or_default()
    }

    /// Draws the form again: at once where `force`, else only where what it shows is other than what is drawn.
    pub(super) fn redraw(&self, force: bool) {
        let rows = self.rows();
        if !force && shape(&rows) == shape(&self.drawn.borrow()) {
            *self.drawn.borrow_mut() = rows;
            return;
        }
        let Some(hooks) = self.hooks.borrow().clone() else { return };
        for group in self.groups.borrow_mut().drain(..) {
            self.content.remove(&group);
        }
        let made = groups(&rows, &hooks);
        for group in &made {
            self.content.add(group);
        }
        *self.groups.borrow_mut() = made;
        *self.drawn.borrow_mut() = rows;
    }

    /// Replaces the form with a fresh read of it, and draws it.
    pub(super) fn replace(&self, form: Form) {
        *self.form.borrow_mut() = Some(form);
        self.redraw(false);
    }

    pub(super) fn toast(&self, words: &str) {
        self.rules.dialog.add_toast(adw::Toast::new(words));
    }

    /// One change of a control, or a press: a control the form keeps itself is set here; an act of the core's is run on
    /// the runtime, the page dimmed while it goes, and the form shows what the core kept when it is done.
    fn change(self: &Rc<Self>, key: &str, value: Value) {
        if self.busy.get() {
            return;
        }
        let Some(mut form) = self.form.borrow_mut().take() else { return };
        let ends = matches!(form, Form::Place(_)) && matches!(key, "save" | "delete");
        let act = matches!(form, Form::Folders(_)) || ends;
        if !act {
            let result = form.set(key, &value);
            *self.form.borrow_mut() = Some(form);
            if let Err(words) = result {
                self.toast(&words);
            }
            // A refused change leaves the control showing what it was not given: draw it again.
            self.redraw(false);
            return;
        }
        self.busy.set(true);
        self.content.set_sensitive(false);
        if let Some(save) = self.save.borrow().as_ref() {
            save.set_sensitive(false);
        }
        let (open, key) = (Arc::clone(&self.rules.open), key.to_owned());
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let acted = match &mut form {
                    Form::Folders(list) => acts::folders_change(list, &open, &key, &value).await,
                    Form::Place(editor) => acts::place_change(editor, &open, &key, &value).await,
                    _ => Acted::refused("That is not a control of this form."),
                };
                (form, acted)
            },
            move |(form, acted)| {
                let Some(page) = weak.upgrade() else { return };
                *page.form.borrow_mut() = Some(form);
                page.busy.set(false);
                page.content.set_sensitive(true);
                if let Some(save) = page.save.borrow().as_ref() {
                    save.set_sensitive(true);
                }
                match acted.result {
                    Ok(()) if ends => {
                        (page.finished)(acted.pending);
                    }
                    Ok(()) => page.redraw(false),
                    Err(words) => {
                        page.toast(&words);
                        page.redraw(true);
                    }
                }
            },
        );
    }

    /// Takes this page off Preferences.
    pub(super) fn close(&self) {
        self.rules.dialog.pop_subpage();
    }

    pub(super) fn rules(&self) -> &Rules {
        &self.rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(widget: &gtk::Widget, found: &mut Vec<String>) {
        if let Some(row) = widget.downcast_ref::<adw::PreferencesRow>() {
            found.push(row.title().to_string());
        }
        let mut child = widget.first_child();
        while let Some(each) = child {
            titles(&each, found);
            child = each.next_sibling();
        }
    }

    fn hooks() -> Hooks {
        Hooks { change: Rc::new(|_, _| {}), open: Rc::new(|_| {}), asks: Rc::new(|_| None), decorate: None }
    }

    /// Every Choice of colours is drawn as dots: Automatic first where the core offers it, then Proton's twenty in the
    /// order the core gives them, the one a place has chosen.
    #[test]
    fn a_choice_of_colours_is_dots_with_automatic_on_its_own_line_first() {
        crate::gtk_test::run("a_choice_of_colours_is_dots_with_automatic_on_its_own_line_first", || {
            let automatic = Choice { key: String::new(), title: "Automatic".to_owned() };
            let mut options = vec![automatic];
            options.extend(cera_core::places::palette().into_iter().map(|(name, hex)| Choice { key: hex.to_owned(), title: name.to_owned() }));
            assert!(is_colours(&options));
            let picked = Rc::new(RefCell::new(None::<String>));
            let there = Rc::clone(&picked);
            let holder = colour_grid(&options, "", None, Rc::new(move |hex| *there.borrow_mut() = Some(hex.to_owned())));
            let mut buttons = Vec::new();
            fn collect(widget: &gtk::Widget, found: &mut Vec<gtk::ToggleButton>) {
                if let Some(button) = widget.downcast_ref::<gtk::ToggleButton>() {
                    found.push(button.clone());
                }
                let mut child = widget.first_child();
                while let Some(each) = child {
                    collect(&each, found);
                    child = each.next_sibling();
                }
            }
            collect(holder.upcast_ref(), &mut buttons);
            assert_eq!(buttons.len(), 21, "Automatic and Proton's twenty");
            assert_eq!((buttons[0].label().as_deref(), buttons[0].is_active()), (Some("Automatic"), true));
            assert!(buttons[1..].iter().all(|button| !button.is_active()));
            buttons[3].set_active(true);
            assert_eq!(picked.borrow().as_deref(), Some(cera_core::places::palette()[2].1), "a colour of Proton's");
            buttons[0].set_active(true);
            assert_eq!(picked.borrow().as_deref(), Some(""), "Automatic: the name's own colour, at Save");
            let existing: Vec<Choice> = options.iter().filter(|option| !option.key.is_empty()).cloned().collect();
            let holder = colour_grid(&existing, "#273EB2", None, Rc::new(|_| {}));
            let mut buttons = Vec::new();
            collect(holder.upcast_ref(), &mut buttons);
            assert_eq!(buttons.len(), 20, "a place that has a colour is changed among Proton's twenty only");
            assert_eq!(buttons.iter().filter(|button| button.is_active()).count(), 1);
        });
    }

    /// The list of folders and labels is drawn as the core says it: the groups with their titles and words, the switches
    /// and each place's row, and New Folder… and New Label… in a group of their own.
    #[test]
    fn the_folders_list_is_drawn_from_the_cores_rows() {
        crate::gtk_test::run("the_folders_list_is_drawn_from_the_cores_rows", || {
            use cera_core::commands::Platform;
            use cera_core::places::{FolderColours, Kind, Place, Places};
            use cera_core::rules::places::List;
            let place = |id, name: &str, kind, children| Place { id, name: name.to_owned(), kind, color: Some("#273EB2".to_owned()), count: 0, children };
            let places = Places {
                folders: vec![place(1, "Receipts", Kind::Folder, vec![place(2, "2026", Kind::Folder, Vec::new())])],
                labels: vec![place(9, "Taxes", Kind::Label, Vec::new())],
                folder_colours: FolderColours { shown: true, inherited: false },
                ..Places::default()
            };
            let list = List { places, use_colours: true, inherit: false, platform: Platform::Linux };
            let rows = Form::Folders(Box::new(list)).rows(0);
            let made = groups(&rows, &hooks());
            assert_eq!(made.len(), 3, "Folders, Labels and the two New rows");
            assert_eq!((made[0].title().as_str(), made[1].title().as_str(), made[2].title().as_str()), ("Folders", "Labels", ""));
            assert_eq!(made[0].description().unwrap_or_default().as_str(), cera_core::rules::places::FOLDERS_ABOUT);
            let mut found = Vec::new();
            for group in &made {
                titles(group.upcast_ref(), &mut found);
            }
            found.retain(|title| !title.is_empty());
            assert_eq!(found, ["Use Folder Colours", "Inherit Colour from Parent Folder", "Receipts", "2026", "Taxes", "New Folder…", "New Label…"], "a subfolder's indent is the dot's");
        });
    }

    /// A place's editor: Name, Colour and Folder Location in a group, Delete… in a group of its own, and Save not in the
    /// body (it is the header's button).
    #[test]
    fn an_editor_has_save_in_the_header_and_delete_in_a_group_of_its_own() {
        crate::gtk_test::run("an_editor_has_save_in_the_header_and_delete_in_a_group_of_its_own", || {
            use cera_core::commands::Platform;
            use cera_core::places::{Kind, Place, Places};
            use cera_core::rules::places::Editor;
            let work = Place { id: 3, name: "Work".to_owned(), kind: Kind::Folder, color: Some("#273EB2".to_owned()), count: 0, children: Vec::new() };
            let all = Places { folders: vec![work.clone()], ..Places::default() };
            let rows = Form::Place(Box::new(Editor::of(&work, all, 4, Platform::Linux))).rows(0);
            let made = groups(&rows, &hooks());
            assert_eq!(made.len(), 2, "the editor's controls, and Delete… alone");
            let mut found = Vec::new();
            titles(made[0].upcast_ref(), &mut found);
            found.retain(|title| !title.is_empty());
            assert_eq!(found, ["Folder Name", "Colour", "Folder Location"]);
            let mut found = Vec::new();
            titles(made[1].upcast_ref(), &mut found);
            assert!(found.contains(&"Delete Folder…".to_owned()), "{found:?}");
        });
    }

    /// A change of text or of a choice the widget shows is no reason to draw the page again (the sheet's title, which
    /// follows the name of a place typed, is not a row drawn); a new row is.
    #[test]
    fn a_page_is_drawn_again_only_when_what_it_shows_differs_from_what_is_drawn() {
        use cera_core::commands::Platform;
        use cera_core::places::{Kind, Place, Places};
        use cera_core::rules::places::Editor;
        let work = Place { id: 3, name: "Work".to_owned(), kind: Kind::Folder, color: Some("#273EB2".to_owned()), count: 0, children: Vec::new() };
        let all = Places { folders: vec![work.clone()], ..Places::default() };
        let mut editor = Editor::of(&work, all, 0, Platform::Linux);
        let before = shape(&Form::Place(Box::new(editor.clone())).rows(0));
        editor.set("name", &Value::Text("Receipts".to_owned())).expect("named");
        editor.set("colour", &Value::Choice("#C44800".to_owned())).expect("coloured");
        let typed = Form::Place(Box::new(editor));
        assert_eq!(typed.title(), "Receipts", "the head follows the name");
        assert_eq!(shape(&typed.rows(0)), before, "but nothing drawn differs");
    }
}
