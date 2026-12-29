//! The Calendar header's date title: said in full when there is room, in shorter words in steps as the header narrows
//! ("Week 53 · 28 Dec to 3 Jan", then "28 Dec to 3 Jan", then "Week 53"), never cut with an ellipsis and never over the
//! view switcher (maintainer, 2026-12-29). The window's core gives the steps (`Period::title_steps`); this takes the
//! longest that fits the room it is given.

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use std::cell::RefCell;

    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct StepTitle {
        pub label: gtk::Label,
        /// The longest first.
        pub steps: RefCell<Vec<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for StepTitle {
        const NAME: &'static str = "CeraStepTitle";
        type Type = super::StepTitle;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for StepTitle {
        fn constructed(&self) {
            self.parent_constructed();
            self.label.add_css_class("heading");
            self.label.set_xalign(0.5);
            self.label.set_parent(&*self.obj());
        }

        fn dispose(&self) {
            self.label.unparent();
        }
    }

    impl WidgetImpl for StepTitle {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Vertical {
                return self.label.measure(orientation, for_size);
            }
            let steps = self.steps.borrow();
            let widest = steps.iter().map(|step| self.width(step)).max().unwrap_or(0);
            let narrowest = steps.iter().map(|step| self.width(step)).min().unwrap_or(0);
            (narrowest, widest, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let steps = self.steps.borrow();
            let fitting = steps.iter().find(|step| self.width(step) <= width).or(steps.last());
            if let Some(step) = fitting
                && self.label.label() != *step
            {
                self.label.set_label(step);
            }
            self.label.allocate(width, height, baseline, None);
        }
    }

    impl StepTitle {
        /// The width `text` takes in the title's font.
        fn width(&self, text: &str) -> i32 {
            self.label.create_pango_layout(Some(text)).pixel_size().0
        }
    }
}

glib::wrapper! {
    pub struct StepTitle(ObjectSubclass<imp::StepTitle>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl StepTitle {
    pub fn new() -> Self {
        let title: Self = glib::Object::new();
        title.set_valign(gtk::Align::Center);
        title
    }

    /// The title's steps, the longest first, and `long`, what a tooltip and a screen reader say.
    pub fn set(&self, steps: Vec<String>, long: &str) {
        let imp = self.imp();
        if let Some(first) = steps.first() {
            imp.label.set_label(first);
        }
        imp.steps.replace(steps);
        self.set_tooltip_text(Some(long));
        self.update_property(&[gtk::accessible::Property::Label(long)]);
        self.queue_resize();
    }

    /// The step on show.
    #[cfg(test)]
    pub fn shown(&self) -> String {
        self.imp().label.label().to_string()
    }
}

impl Default for StepTitle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spin() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The title says as much as the room allows and never an ellipsis: the longest step that fits, the shortest at least.
    #[test]
    fn the_title_takes_the_longest_step_that_fits() {
        crate::gtk_test::run("the_title_takes_the_longest_step_that_fits", || {
            let steps = vec!["Week 53 · 28 Dec to 3 Jan".to_owned(), "28 Dec to 3 Jan".to_owned(), "Week 53".to_owned()];
            let probe = StepTitle::new();
            probe.set(steps.clone(), "Week 53, December 2026");
            let (least, most, _, _) = probe.measure(gtk::Orientation::Horizontal, -1);
            assert!(least < most, "the shortest step is the least room, the longest the most");
            assert_eq!(probe.tooltip_text().as_deref(), Some("Week 53, December 2026"), "the long title is the tooltip");
            let days = probe.imp().label.create_pango_layout(Some(&steps[1])).pixel_size().0;

            // A window of each width, made new: one that is shown does not shrink.
            let shown = |width: i32| {
                let title = StepTitle::new();
                title.set(steps.clone(), "Week 53, December 2026");
                let window = gtk::Window::builder().decorated(false).default_width(width).default_height(60).build();
                window.set_child(Some(&title));
                window.present();
                spin();
                let shown = title.shown();
                window.destroy();
                shown
            };
            assert_eq!(shown(most + 40), steps[0], "room for all of it");
            assert_eq!(shown(days + 4), steps[1], "room for the days alone");
            assert_eq!(shown(10), steps[2], "least room: the shortest, whole");
        });
    }
}
