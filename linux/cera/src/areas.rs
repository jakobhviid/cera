//! Tab and Shift+Tab between a window's areas (DESIGN.md, "Go To and the keyboard", "Moving between the areas"): Mail's
//! sidebar, list and message, Calendar's sidebar and grid, Contacts' sidebar, list and card. The arrows pick inside an
//! area, Return acts, and Tab goes on to the next area, Shift+Tab to the one before, round. **Tab stops only at the
//! areas, never at the header's buttons**: those are reached by their keys and Go To.
//!
//! Each window lists its areas in order, each saying whether it is in sight (one hidden or folded away is skipped),
//! whether the focus is in it, and how to give it the focus where it last was (the list on its selected row, never
//! the top). One key controller on the window, before anything else sees the key, does the rest; Tab keeps its own
//! meaning in a text field or view, a composer (the inline reply), a popover and a dialog (Go To is one).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

/// The CSS class of a widget in which Tab keeps its own meaning (the inline reply's composer).
pub const KEEPS_TAB: &str = "cera-keeps-tab";

/// One area of a window.
pub struct Area {
    /// In sight: not hidden (the sidebar the person hid, an empty reading pane) and not folded away.
    pub usable: Box<dyn Fn() -> bool>,
    /// The widget `focus` is in, or is, belongs to the area.
    pub holds: Box<dyn Fn(&gtk::Widget) -> bool>,
    /// Gives the area the focus where it last was; false when it could not (nothing there to focus).
    pub enter: Box<dyn Fn() -> bool>,
}

impl Area {
    /// An area that is `widget`'s whole subtree and is entered by `enter`; in sight while `widget` is mapped.
    pub fn of(widget: &impl IsA<gtk::Widget>, enter: impl Fn() -> bool + 'static) -> Self {
        let (shown, held) = (widget.downgrade(), widget.downgrade());
        Self {
            usable: Box::new(move || shown.upgrade().is_some_and(|widget| widget.is_mapped() && widget.is_sensitive())),
            holds: Box::new(move |focus| held.upgrade().is_some_and(|widget| focus == &widget || focus.is_ancestor(&widget))),
            enter: Box::new(enter),
        }
    }
}

/// A window's areas, in the order Tab goes through them.
#[derive(Clone, Default)]
pub struct Areas {
    list: Rc<RefCell<Vec<Rc<Area>>>>,
    /// The area the focus was last in, where Tab goes on from when the focus is on something that is none (a header's
    /// button the pointer clicked, nothing).
    last: Rc<Cell<usize>>,
    /// The window the key controller is on.
    window: Rc<RefCell<Option<glib::WeakRef<gtk::Widget>>>>,
}

impl Areas {
    pub fn new() -> Self {
        Self::default()
    }

    /// The areas, in order; the window sets them as it builds its parts, and again if it builds them anew.
    pub fn set(&self, areas: Vec<Area>) {
        self.list.replace(areas.into_iter().map(Rc::new).collect());
        self.last.set(0);
    }

    /// Takes Tab and Shift+Tab on `window`, before the widget with the focus sees them.
    pub fn install(&self, window: &impl IsA<gtk::Widget>) {
        let (areas, root) = (self.clone(), window.upcast_ref::<gtk::Widget>().downgrade());
        self.window.replace(Some(root.clone()));
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(move |_, key, _, state| {
            let backwards = match key {
                gtk::gdk::Key::ISO_Left_Tab => true,
                gtk::gdk::Key::Tab => state.contains(gtk::gdk::ModifierType::SHIFT_MASK),
                _ => return glib::Propagation::Proceed,
            };
            let held = gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK | gtk::gdk::ModifierType::SUPER_MASK;
            if state.intersects(held) {
                return glib::Propagation::Proceed;
            }
            let Some(root) = root.upgrade() else { return glib::Propagation::Proceed };
            let focus = root.root().and_then(|root| root.focus());
            if focus.as_ref().is_some_and(keeps_tab) {
                return glib::Propagation::Proceed;
            }
            if areas.step(focus.as_ref(), backwards) { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        window.add_controller(keys);
    }

    /// The area the focus is in, if it is in one.
    pub fn index_of(&self, focus: &gtk::Widget) -> Option<usize> {
        self.list.borrow().iter().position(|area| (area.holds)(focus))
    }

    /// Goes from the area `focus` is in (else the one last in) to the next one in sight, or the one before. True when
    /// Tab is taken: also when the focus is in an area and there is no other to go to, where it stays; false only for
    /// focus on what is no area with no area to give it to.
    pub fn step(&self, focus: Option<&gtk::Widget>, backwards: bool) -> bool {
        let from = focus.and_then(|focus| self.index_of(focus));
        let count = self.list.borrow().len();
        if count == 0 {
            return false;
        }
        // On what is no area (a header's button), the way on is from the area last in: Tab goes to the next one, and
        // Shift+Tab to the one before.
        let start = from.unwrap_or_else(|| self.last.get().min(count - 1));
        // From an area, the others (never itself); from what is none, any, the one last in last of all.
        let others = if from.is_some() { count - 1 } else { count };
        for offset in 1..=others {
            let at = if backwards { (start + count - offset % count) % count } else { (start + offset) % count };
            if self.enter(at) {
                return true;
            }
        }
        // No other area is in sight: Tab keeps the focus where it is, and never wanders off to the header's buttons.
        from.is_some()
    }

    /// Gives the area `at` the focus, if it is in sight and has somewhere to put it.
    pub fn enter(&self, at: usize) -> bool {
        let area = self.list.borrow().get(at).cloned();
        let Some(area) = area else { return false };
        let usable = (area.usable)();
        let entered = usable && (area.enter)();
        if !usable || !entered {
            return false;
        }
        self.last.set(at);
        // The ring shows as the keyboard moved the focus, whatever moved it before.
        let window = self.window.borrow().as_ref().and_then(glib::WeakRef::upgrade);
        if let Some(window) = window.and_then(|window| window.downcast::<gtk::Window>().ok()) {
            window.set_focus_visible(true);
        }
        true
    }
}

/// Whether Tab keeps its own meaning where `focus` is: a text field or view, the inline reply's composer, a popover,
/// a dialog (Go To is one).
pub fn keeps_tab(focus: &gtk::Widget) -> bool {
    let mut at = Some(focus.clone());
    while let Some(widget) = at {
        if widget.is::<gtk::Editable>()
            || widget.is::<gtk::TextView>()
            || widget.is::<gtk::Popover>()
            || widget.is::<adw::Dialog>()
            || widget.has_css_class(KEEPS_TAB)
        {
            return true;
        }
        at = widget.parent();
    }
    false
}

/// Gives `view` the focus on the row `selected` (the first selected one) and not the top: GTK's list gives the focus to
/// the row it last marked, which is the top until a row was.
pub fn focus_list(view: &gtk::ListView, selected: Option<u32>) -> bool {
    if let Some(row) = selected {
        view.scroll_to(row, gtk::ListScrollFlags::FOCUS, None);
    }
    view.grab_focus()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gtk_test::{press, spin};

    const NONE: gtk::gdk::ModifierType = gtk::gdk::ModifierType::empty();
    const SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

    /// A window as Mail's: buttons in the header, then the sidebar, the list (its row 30 selected) and the message (three
    /// heads), each an area.
    struct Parts {
        window: gtk::Window,
        areas: Areas,
        header: Vec<gtk::Button>,
        sidebar: gtk::ScrolledWindow,
        list: gtk::ListView,
        heads: Vec<gtk::Box>,
    }

    fn rows(count: u32) -> gtk::ListView {
        let model = gtk::StringList::new(&[]);
        for at in 0..count {
            model.append(&format!("Row {at}"));
        }
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(Some(&gtk::Label::new(None)));
            }
        });
        factory.connect_bind(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>()
                && let Some(label) = item.child()
            {
                label.set_widget_name(&item.position().to_string());
            }
        });
        gtk::ListView::builder().model(&gtk::SingleSelection::new(Some(model))).factory(&factory).build()
    }

    fn window() -> Parts {
        let header: Vec<gtk::Button> = ["New Message", "Search"].iter().map(|label| gtk::Button::with_label(label)).collect();
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.iter().for_each(|button| bar.append(button));
        let places = rows(5);
        let sidebar = gtk::ScrolledWindow::builder().child(&places).min_content_width(120).build();
        let list = rows(60);
        let list_pane = gtk::ScrolledWindow::builder().child(&list).min_content_width(200).min_content_height(300).build();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let heads: Vec<gtk::Box> = (0..3)
            .map(|at| {
                let head = gtk::Box::builder().focusable(true).build();
                head.append(&gtk::Label::new(Some(&format!("Message {at}"))));
                column.append(&head);
                head
            })
            .collect();
        let message = gtk::ScrolledWindow::builder().child(&column).min_content_width(200).build();
        let panes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        panes.append(&sidebar);
        panes.append(&list_pane);
        panes.append(&message);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&bar);
        root.append(&panes);
        let window = gtk::Window::builder().default_width(700).default_height(400).child(&root).build();
        let areas = Areas::new();
        areas.install(&window);
        let (places_view, list_view, first) = (places.clone(), list.clone(), heads[0].clone());
        let on = |view: gtk::ListView| {
            move || {
                let selection = view.model().and_downcast::<gtk::SingleSelection>().expect("a selection").selected();
                focus_list(&view, (selection != gtk::INVALID_LIST_POSITION).then_some(selection))
            }
        };
        areas.set(vec![Area::of(&sidebar, on(places_view)), Area::of(&list_pane, on(list_view)), Area::of(&message, move || first.grab_focus())]);
        // The list's row 30 and the place 2 are the ones selected.
        list.model().and_downcast::<gtk::SingleSelection>().expect("a selection").set_selected(30);
        places.model().and_downcast::<gtk::SingleSelection>().expect("a selection").set_selected(2);
        window.present();
        spin(SETTLE);
        Parts { window, areas, header, sidebar, list, heads }
    }

    /// The row's position the focus is on, in a list.
    fn row_in_focus(window: &gtk::Window) -> Option<String> {
        let focus = gtk::prelude::GtkWindowExt::focus(window)?;
        Some(focus.first_child()?.widget_name().to_string())
    }

    #[test]
    fn tab_from_the_list_lands_in_the_message_and_never_on_a_header_button() {
        crate::gtk_test::run("tab_from_the_list_lands_in_the_message_and_never_on_a_header_button", || {
            let parts = window();
            assert!(parts.areas.enter(1), "the list takes the focus");
            assert!(press(&parts.window, gtk::gdk::Key::Tab, NONE), "Tab is taken");
            let focus = gtk::prelude::GtkWindowExt::focus(&parts.window).expect("a focus");
            assert_eq!(focus, parts.heads[0].clone().upcast::<gtk::Widget>(), "the message's head");
            assert!(parts.header.iter().all(|button| button.upcast_ref::<gtk::Widget>() != &focus));
            // Round: from the message Tab goes on to the sidebar, and again to the list.
            assert!(press(&parts.window, gtk::gdk::Key::Tab, NONE));
            assert!(parts.areas.index_of(&gtk::prelude::GtkWindowExt::focus(&parts.window).expect("a focus")) == Some(0), "the sidebar");
            assert!(press(&parts.window, gtk::gdk::Key::Tab, NONE));
            assert_eq!(parts.areas.index_of(&gtk::prelude::GtkWindowExt::focus(&parts.window).expect("a focus")), Some(1), "the list");
            parts.window.close();
        });
    }

    #[test]
    fn shift_tab_from_the_list_lands_in_the_sidebar() {
        crate::gtk_test::run("shift_tab_from_the_list_lands_in_the_sidebar", || {
            let parts = window();
            parts.areas.enter(1);
            assert!(press(&parts.window, gtk::gdk::Key::ISO_Left_Tab, gtk::gdk::ModifierType::SHIFT_MASK), "taken");
            let focus = gtk::prelude::GtkWindowExt::focus(&parts.window).expect("a focus");
            assert_eq!(parts.areas.index_of(&focus), Some(0), "the sidebar");
            assert_eq!(row_in_focus(&parts.window).as_deref(), Some("2"), "on the place selected, never the top");
            // Held keys are not Tab's: Ctrl+Tab and Alt+Tab are the window manager's.
            assert!(!press(&parts.window, gtk::gdk::Key::Tab, gtk::gdk::ModifierType::CONTROL_MASK));
            parts.window.close();
        });
    }

    #[test]
    fn a_hidden_sidebar_is_skipped() {
        crate::gtk_test::run("a_hidden_sidebar_is_skipped", || {
            let parts = window();
            parts.sidebar.set_visible(false);
            spin(SETTLE);
            parts.areas.enter(1);
            assert!(press(&parts.window, gtk::gdk::Key::ISO_Left_Tab, gtk::gdk::ModifierType::SHIFT_MASK));
            let focus = gtk::prelude::GtkWindowExt::focus(&parts.window).expect("a focus");
            assert_eq!(parts.areas.index_of(&focus), Some(2), "round to the message, past the hidden sidebar");
            parts.window.close();
        });
    }

    /// With no other area in sight Tab is taken and the focus stays, never going on to a header's button.
    #[test]
    fn tab_with_no_other_area_stays_put() {
        crate::gtk_test::run("tab_with_no_other_area_stays_put", || {
            let parts = window();
            parts.sidebar.set_visible(false);
            parts.heads[0].set_visible(false);
            parts.window.child().expect("root").last_child().expect("panes").last_child().expect("message").set_visible(false);
            spin(SETTLE);
            parts.areas.enter(1);
            let before = gtk::prelude::GtkWindowExt::focus(&parts.window).expect("a focus");
            assert!(press(&parts.window, gtk::gdk::Key::Tab, NONE), "Tab is taken");
            assert!(press(&parts.window, gtk::gdk::Key::ISO_Left_Tab, gtk::gdk::ModifierType::SHIFT_MASK), "and Shift+Tab");
            assert_eq!(gtk::prelude::GtkWindowExt::focus(&parts.window), Some(before), "the focus did not move");
            assert!(parts.header.iter().all(|button| !button.has_focus()), "no header button has it");
            parts.window.close();
        });
    }

    #[test]
    fn the_list_keeps_its_row() {
        crate::gtk_test::run("the_list_keeps_its_row", || {
            let parts = window();
            parts.areas.enter(1);
            assert_eq!(row_in_focus(&parts.window).as_deref(), Some("30"), "the selected row, not the top");
            press(&parts.window, gtk::gdk::Key::Tab, NONE);
            press(&parts.window, gtk::gdk::Key::ISO_Left_Tab, gtk::gdk::ModifierType::SHIFT_MASK);
            assert_eq!(row_in_focus(&parts.window).as_deref(), Some("30"), "back on the same row");
            assert!(parts.list.is_focus() || parts.list.has_focus() || row_in_focus(&parts.window).is_some());
            parts.window.close();
        });
    }

    #[test]
    fn tab_keeps_its_own_meaning_in_text_a_composer_a_popover_and_a_dialog() {
        crate::gtk_test::run("tab_keeps_its_own_meaning_in_text_a_composer_a_popover_and_a_dialog", || {
            let entry = gtk::Entry::new();
            let inside = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let button = gtk::Button::new();
            inside.append(&button);
            assert!(keeps_tab(entry.first_child().expect("its text").upcast_ref()), "a field");
            assert!(!keeps_tab(button.upcast_ref()), "a button is no text");
            inside.add_css_class(KEEPS_TAB);
            assert!(keeps_tab(button.upcast_ref()), "in the inline reply's composer");
            let popover = gtk::Popover::new();
            let in_popover = gtk::Button::new();
            popover.set_child(Some(&in_popover));
            assert!(keeps_tab(in_popover.upcast_ref()), "in a popover");
            let dialog = adw::Dialog::new();
            let in_dialog = gtk::Button::new();
            dialog.set_child(Some(&in_dialog));
            let window = gtk::Window::builder().default_width(300).default_height(200).child(&gtk::Label::new(None)).build();
            window.present();
            dialog.present(Some(&window));
            spin(SETTLE);
            assert!(keeps_tab(in_dialog.upcast_ref()), "in a dialog, as Go To is");
            window.close();
        });
    }
}
