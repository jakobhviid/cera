//! The one colour picker for folders and labels (DESIGN.md, "The colour picker", D-0104): round swatches of 24 px in
//! Proton's twenty colours, Automatic first as a multicoloured dot where a place may take the colour its name gives it,
//! the chosen one ringed, each named in its tooltip and to a screen reader. New Folder, New Label, the editor and the
//! folder menu all draw this. The swatches, their order and their words are the core's (`cera_core::colour_picker`).

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::colour_picker::{self, Swatch};

/// The ring's button, and the dot inside it: see `application.rs`'s style.
const SWATCH: &str = "cera-swatch";
const DOT: &str = "cera-swatch-dot";

/// What is told a choice: its colour, none for Automatic.
type Told = Rc<dyn Fn(Option<&str>)>;

/// A picker drawn: its widget, and the colour chosen now.
pub struct Picker {
    root: gtk::FlowBox,
    chosen: Rc<RefCell<Option<String>>>,
}

impl Picker {
    /// The swatches of `automatic` (a new place) and Proton's twenty, `current` ringed (`#RRGGBB`; none or empty is
    /// Automatic where it is offered); `picked` is told each choice by the person, none for Automatic.
    pub fn new(automatic: bool, current: Option<&str>, picked: impl Fn(Option<&str>) + 'static) -> Self {
        let root = gtk::FlowBox::builder()
            .min_children_per_line(5)
            .max_children_per_line(10)
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(0)
            .row_spacing(0)
            .homogeneous(true)
            .valign(gtk::Align::Center)
            .build();
        root.add_css_class("cera-swatches");
        let current = current.filter(|hex| !hex.is_empty()).map(str::to_owned);
        let chosen = Rc::new(RefCell::new(current.clone()));
        let picked: Told = Rc::new(picked);
        let mut first: Option<gtk::ToggleButton> = None;
        let swatches = colour_picker::swatches(automatic);
        // An existing place with a colour Proton's palette lacks has none ringed; an Automatic one is the first.
        for swatch in swatches {
            let own = colour_picker::is_chosen(&swatch, current.as_deref());
            let button = gtk::ToggleButton::builder().active(own).css_classes([SWATCH]).build();
            button.set_tooltip_text(Some(&if swatch.hex.is_none() { colour_picker::AUTOMATIC_MEANING.to_owned() } else { swatch.name.clone() }));
            button.set_child(Some(&dot(&swatch)));
            button.update_property(&[gtk::accessible::Property::Label(&swatch.spoken(own))]);
            match &first {
                Some(first) => button.set_group(Some(first)),
                None => first = Some(button.clone()),
            }
            let (picked, chosen, shown) = (Rc::clone(&picked), Rc::clone(&chosen), swatch.clone());
            button.connect_toggled(move |button| {
                button.update_property(&[gtk::accessible::Property::Label(&shown.spoken(button.is_active()))]);
                if button.is_active() {
                    chosen.replace(shown.hex.clone());
                    picked(shown.hex.as_deref());
                }
            });
            root.insert(&button, -1);
        }
        Self { root, chosen }
    }

    pub fn widget(&self) -> &gtk::FlowBox {
        &self.root
    }

    /// The colour chosen now (`#RRGGBB`), none for Automatic.
    pub fn chosen(&self) -> Option<String> {
        self.chosen.borrow().clone()
    }
}

/// A swatch's dot: the colour's, lifted to 3:1 on the window in the dark style as the calendar's are; Automatic a
/// multicoloured one.
fn dot(swatch: &Swatch) -> gtk::Widget {
    match &swatch.hex {
        Some(hex) => {
            let dot = gtk::Box::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build();
            dot.add_css_class(DOT);
            dot.add_css_class("cera-dot");
            dot.add_css_class(&crate::calendar::colour_class(hex));
            dot.upcast()
        }
        None => {
            let area = gtk::DrawingArea::builder().content_width(24).content_height(24).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
            area.set_draw_func(|_, cr, width, height| {
                let (x, y, radius) = (f64::from(width) / 2.0, f64::from(height) / 2.0, f64::from(width.min(height)) / 2.0);
                // A wheel of twelve wedges, as the macOS accent colours' multicoloured dot is.
                for step in 0..12 {
                    let from = f64::from(step) * std::f64::consts::TAU / 12.0;
                    let (red, green, blue) = hue(f64::from(step) / 12.0);
                    cr.set_source_rgb(red, green, blue);
                    cr.move_to(x, y);
                    cr.arc(x, y, radius, from, from + std::f64::consts::TAU / 12.0 + 0.02);
                    cr.close_path();
                    let _ = cr.fill();
                }
            });
            area.upcast()
        }
    }
}

/// A fully saturated colour of hue `turn` (0 to 1) as RGB.
fn hue(turn: f64) -> (f64, f64, f64) {
    let sector = turn * 6.0;
    let rise = sector.fract();
    match sector as u32 {
        0 => (1.0, rise, 0.0),
        1 => (1.0 - rise, 1.0, 0.0),
        2 => (0.0, 1.0, rise),
        3 => (0.0, 1.0 - rise, 1.0),
        4 => (rise, 0.0, 1.0),
        _ => (1.0, 0.0, 1.0 - rise),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buttons(picker: &Picker) -> Vec<gtk::ToggleButton> {
        let mut found = Vec::new();
        let mut child = picker.widget().first_child();
        while let Some(each) = child {
            if let Some(button) = each.first_child().and_then(|inner| inner.downcast::<gtk::ToggleButton>().ok()) {
                found.push(button);
            }
            child = each.next_sibling();
        }
        found
    }

    /// Automatic is first and chosen for a new place, Proton's twenty follow with their names in tooltips and for a
    /// screen reader; choosing one moves the ring and is told; an existing place has no Automatic and its colour ringed.
    #[test]
    fn the_picker_rings_the_chosen_swatch_names_each_and_tells_a_choice() {
        crate::gtk_test::run("the_picker_rings_the_chosen_swatch_names_each_and_tells_a_choice", || {
            let told: Rc<RefCell<Vec<Option<String>>>> = Rc::default();
            let there = Rc::clone(&told);
            let picker = Picker::new(true, None, move |hex| there.borrow_mut().push(hex.map(str::to_owned)));
            let all = buttons(&picker);
            assert_eq!(all.len(), 21);
            assert!(all[0].is_active() && all[1..].iter().all(|button| !button.is_active()), "Automatic first and chosen");
            assert_eq!(all[1].tooltip_text().as_deref(), Some("Purple"));
            assert_eq!(picker.chosen(), None);
            all[2].set_active(true);
            let pink = cera_core::places::palette()[1].1;
            assert_eq!(picker.chosen().as_deref(), Some(pink));
            assert_eq!(*told.borrow(), [Some(pink.to_owned())]);
            assert!(!all[0].is_active(), "one ring at a time");
            all[0].set_active(true);
            assert_eq!((picker.chosen(), told.borrow().len()), (None, 2), "Automatic is a choice too");

            let existing = Picker::new(false, Some("#273EB2"), |_| {});
            let twenty = buttons(&existing);
            assert_eq!(twenty.len(), 20);
            assert_eq!(twenty.iter().filter(|button| button.is_active()).count(), 1);
            assert_eq!(existing.chosen().as_deref(), Some("#273EB2"));
        });
    }
}
