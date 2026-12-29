//! A pane's header bar that lets its optional buttons go when the pane is narrower than the whole bar, so the bar never
//! asks for more than the pane has: the window's own buttons stay in the window (DESIGN.md, "The conversation", on
//! GNOME). The bar's whole width is measured in the window itself, since it depends on the desktop: GNOME shows one
//! window button, KDE Plasma three (minimize, maximize, close), and Plasma's bar at the default 1100 pixels was 57
//! pixels wider than the reading pane, its close button cut off (seen 2026-12-29).

use adw::prelude::*;

/// The least width of a pane: below it the window folds its panes anyway (`Column::pane_min` is wider).
const LEAST: i32 = 360;

/// `child`, whose top bar is `header`, in a bin that hides `optional` (buttons packed in `header`, each also reachable
/// another way, as from the pane's menu) while the bin is narrower than the whole bar.
pub fn fit(header: &adw::HeaderBar, optional: &gtk::Box, child: &impl IsA<gtk::Widget>) -> adw::BreakpointBin {
    let bin = adw::BreakpointBin::builder().width_request(LEAST).height_request(1).child(child).build();
    // Never applied until the bar is measured, in its window.
    let narrow = adw::Breakpoint::new(condition(0));
    narrow.add_setter(optional, "visible", Some(&false.to_value()));
    bin.add_breakpoint(narrow.clone());
    // Measured whenever the bar is shown with every button, as a window's buttons can change between showings (the
    // bar reaching the window's corner or not, the desktop's layout).
    let (optional, fitted) = (optional.clone(), bin.downgrade());
    header.connect_map(move |header| {
        if optional.is_visible() {
            let (least, _, _, _) = header.measure(gtk::Orientation::Horizontal, -1);
            narrow.set_condition(Some(&condition(least)));
            // Judged again at the next allocation, with the bar's width now known.
            if let Some(bin) = fitted.upgrade() {
                bin.queue_resize();
            }
        }
    });
    bin
}

/// Narrower than `width` pixels.
fn condition(width: i32) -> adw::BreakpointCondition {
    adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MaxWidth, f64::from(width - 1), adw::LengthUnit::Px)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn spin(wait: Duration) {
        let context = gtk::glib::MainContext::default();
        let until = std::time::Instant::now() + wait;
        while std::time::Instant::now() < until {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A pane `width` wide with a bar of three buttons and three optional ones, and its optional box.
    fn pane(width: i32) -> (adw::Window, adw::HeaderBar, gtk::Box) {
        let header = adw::HeaderBar::builder().title_widget(&adw::WindowTitle::new("Improve your account security", "")).build();
        for icon in ["mail-reply-sender-symbolic", "user-trash-symbolic", "view-more-symbolic"] {
            header.pack_start(&gtk::Button::from_icon_name(icon));
        }
        let optional = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for icon in ["folder-symbolic", "user-bookmarks-symbolic", "alarm-symbolic"] {
            optional.append(&gtk::Button::from_icon_name(icon));
        }
        header.pack_start(&optional);
        for icon in ["go-down-symbolic", "go-up-symbolic", "zoom-in-symbolic", "zoom-out-symbolic", "starred-symbolic"] {
            header.pack_end(&gtk::Button::from_icon_name(icon));
        }
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&gtk::Label::new(Some("body"))));
        let window = adw::Window::builder().default_width(width).default_height(400).content(&fit(&header, &optional, &toolbar)).build();
        window.present();
        spin(Duration::from_millis(300));
        (window, header, optional)
    }

    /// The optional buttons stay while the bar fits, and go in a pane narrower than the whole bar, which then fits.
    #[test]
    fn a_bar_lets_its_optional_buttons_go_rather_than_overflow() {
        crate::gtk_test::run("a_bar_lets_its_optional_buttons_go_rather_than_overflow", || {
            let (wide, header, optional) = pane(900);
            assert!(optional.is_visible(), "room for every button");
            let (whole, _, _, _) = header.measure(gtk::Orientation::Horizontal, -1);
            wide.close();

            assert!(whole - 40 > LEAST, "a bar wider than the least pane: {whole}");
            let (narrow, header, optional) = pane(whole - 40);
            assert!(!optional.is_visible(), "a pane narrower than the bar ({whole}) lets the optional buttons go");
            let (least, _, _, _) = header.measure(gtk::Orientation::Horizontal, -1);
            assert!(least <= narrow.width(), "the bar fits its pane: {least} in {}", narrow.width());
            narrow.close();
        });
    }
}
