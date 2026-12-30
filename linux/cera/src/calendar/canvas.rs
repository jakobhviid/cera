//! The grids' one custom container (ARCHITECTURE.md, "Calendar": the platform draws the rectangles the core gives):
//! its children placed where a closure says for the size it gets, a drawing under them (the hours' lines), one
//! over them (the now-line, as Google's and Apple's calendars draw it), and a call when its size changes, for a layout that depends on it (the month's rows). The children are
//! real widgets, each event a button, so the grid is read by a screen reader and worked from the keyboard in reading
//! order.

use std::cell::{Cell, RefCell};

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

/// Where each child goes for a width and height: one rectangle per child, in the order they were added.
pub type Place = Box<dyn Fn(i32, i32) -> Vec<(i32, i32, i32, i32)>>;
/// What is drawn under or over the children, for a width and height.
pub type Draw = Box<dyn Fn(&gtk::Widget, &gtk::Snapshot, i32, i32)>;
/// What is called when the size changes: shared, so what it calls may set another (a view drawn again in place).
pub type Resized = std::rc::Rc<dyn Fn(i32, i32)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Canvas {
        pub children: RefCell<Vec<gtk::Widget>>,
        pub place: RefCell<Option<Place>>,
        pub draw: RefCell<Option<Draw>>,
        pub over: RefCell<Option<Draw>>,
        pub resized: RefCell<Option<Resized>>,
        pub height: Cell<i32>,
        pub size: Cell<(i32, i32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "CeraCalendarCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;

        // A group, which a screen reader names as the focus enters it (a generic widget's name is passed over): the
        // hours, the all-day row, the days' heads, the weeks of Month, each named where it is made (`views`).
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Group);
        }
    }

    impl ObjectImpl for Canvas {
        fn dispose(&self) {
            for child in self.children.take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Canvas {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Vertical => (self.height.get(), self.height.get(), -1, -1),
                _ => (0, 0, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let rects = self.place.borrow().as_ref().map(|place| place(width, height)).unwrap_or_default();
            for (child, (x, y, w, h)) in self.children.borrow().iter().zip(rects) {
                // Measured first, as GTK asks of every allocation.
                let _ = child.measure(gtk::Orientation::Horizontal, -1);
                let _ = child.measure(gtk::Orientation::Vertical, w.max(1));
                child.size_allocate(&gtk::Allocation::new(x, y, w.max(1), h.max(1)), -1);
            }
            if self.size.replace((width, height)) != (width, height) && self.resized.borrow().is_some() {
                let canvas = self.obj().downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(canvas) = canvas.upgrade() {
                        let (width, height) = canvas.imp().size.get();
                        let resized = canvas.imp().resized.borrow().clone();
                        if let Some(resized) = resized {
                            resized(width, height);
                        }
                    }
                });
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            if let Some(draw) = &*self.draw.borrow() {
                draw(widget.upcast_ref(), snapshot, widget.width(), widget.height());
            }
            for child in self.children.borrow().iter() {
                widget.snapshot_child(child, snapshot);
            }
            if let Some(over) = &*self.over.borrow() {
                over(widget.upcast_ref(), snapshot, widget.width(), widget.height());
            }
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Canvas {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Canvas {
    /// Its children go, in order, where `place` says. A child it has already stays (put in its new order), so the
    /// focus and the pointer's hover on it stay too; only those no longer among them go.
    pub fn set_children(&self, children: Vec<gtk::Widget>, place: Place) {
        let staying: std::collections::HashSet<&gtk::Widget> = children.iter().collect();
        for child in self.imp().children.take() {
            if !staying.contains(&child) {
                child.unparent();
            }
        }
        let canvas: &gtk::Widget = self.upcast_ref();
        for child in &children {
            if child.parent().is_some_and(|parent| parent != *canvas) {
                child.unparent();
            }
            // At the end: a child of its own is moved there, a new one added there.
            child.insert_before(canvas, None::<&gtk::Widget>);
        }
        self.imp().children.replace(children);
        self.imp().place.replace(Some(place));
        self.queue_allocate();
        self.queue_draw();
    }

    pub fn set_draw(&self, draw: Draw) {
        self.imp().draw.replace(Some(draw));
        self.queue_draw();
    }

    /// What is drawn over the children, after them: it takes no part in the pointer or the focus.
    pub fn set_draw_over(&self, draw: Draw) {
        self.imp().over.replace(Some(draw));
        self.queue_draw();
    }

    /// The height it asks for; its width is what it is given.
    pub fn set_height(&self, height: i32) {
        self.imp().height.set(height);
        self.queue_resize();
    }

    /// The height it asks for now.
    pub fn requested_height(&self) -> i32 {
        self.imp().height.get()
    }

    /// Called, after the allocation, when its size has changed.
    pub fn on_resized(&self, resized: impl Fn(i32, i32) + 'static) {
        self.imp().resized.replace(Some(std::rc::Rc::new(resized)));
    }

    pub fn size(&self) -> (i32, i32) {
        self.imp().size.get()
    }
}
