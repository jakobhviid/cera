//! Popovers that go once closed. A popover is a child of the widget it is set on (`gtk_widget_set_parent`), and is
//! taken off it after it has closed, in an idle (never inside `closed`, which GTK is still emitting). The widget it
//! hangs off may go first: an event's tile or a list's row is dropped when the grid or the list is drawn again (a
//! change at Proton, an event removed), which happens while its card or menu is open or in the moment after it closed.
//! A widget dropped by its parent is finalised with the popover still its child, the popover's parent pointer is left
//! dangling, and the idle's unparent then touches freed memory (a SEGV in `gtk_accessible_update_children`, seen
//! closing an event's card in a hurry, 2026-12-30). So the parent is held from the moment the popover is set on it
//! until the popover has been taken off it: a tile dropped by the grid lives on, out of sight, until then.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

/// Takes `popover` off its parent once it has closed, the parent held until then so it cannot be finalised under it.
/// Call it once the popover has its parent.
pub fn unparent_when_closed(popover: &impl IsA<gtk::Popover>) {
    let popover: &gtk::Popover = popover.upcast_ref();
    let parent: Rc<RefCell<Option<gtk::Widget>>> = Rc::new(RefCell::new(popover.parent()));
    popover.connect_closed(move |popover| {
        let (popover, parent) = (popover.clone(), Rc::clone(&parent));
        glib::idle_add_local_once(move || {
            let held = parent.take();
            if popover.parent().is_some() {
                popover.unparent();
            }
            drop(held);
        });
    });
}

#[cfg(test)]
mod tests {
    use gtk::prelude::*;

    /// A popover open on a widget its parent then drops (a tile when the grid is drawn again) closes and goes with
    /// nothing freed under it: the closing the SEGV came from, done in a hurry, the widget dropped just before and
    /// just after the popover closes.
    #[test]
    fn a_popover_whose_widget_is_dropped_closes_safely() {
        crate::gtk_test::run("a_popover_whose_widget_is_dropped_closes_safely", || {
            let spin = || {
                let until = std::time::Instant::now() + std::time::Duration::from_millis(100);
                while std::time::Instant::now() < until {
                    gtk::glib::MainContext::default().iteration(false);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };
            let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let window = gtk::Window::builder().child(&holder).build();
            window.present();
            for dropped_first in [true, false] {
                let tile = gtk::Button::with_label("Design review");
                holder.append(&tile);
                spin();
                let popover = gtk::Popover::builder().child(&gtk::Label::new(Some("Card"))).build();
                popover.set_parent(&tile);
                super::unparent_when_closed(&popover);
                popover.popup();
                spin();
                if dropped_first {
                    // The grid drawn again while the card is open: the tile goes, the card still on it.
                    holder.remove(&tile);
                    drop(tile);
                    popover.popdown();
                } else {
                    // Closed, and the tile dropped before the idle that takes the card off it.
                    popover.popdown();
                    holder.remove(&tile);
                    drop(tile);
                }
                spin();
                assert!(popover.parent().is_none(), "taken off its widget");
            }
            window.destroy();
        });
    }
}
