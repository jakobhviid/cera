//! A pane's header bar that lets its optional buttons go when the pane is narrower than the whole bar, so the bar never
//! asks for more than the pane has: the window's own buttons stay in the window (DESIGN.md, "The conversation", on
//! GNOME). The bar's whole width is measured in the window itself, since it depends on the desktop: GNOME shows one
//! window button, KDE Plasma three (minimize, maximize, close), and Plasma's bar at the default 1100 pixels was 57
//! pixels wider than the reading pane, its close button cut off (seen 2026-12-29).

use std::rc::Rc;

use adw::prelude::*;

/// The least width of a pane: below it the window folds its panes anyway (`Column::pane_min` is wider).
const LEAST: i32 = 360;

/// `child`, whose top bar is `header`, in a bin that hides `optional` (buttons packed in `header`, each also reachable
/// another way, as from the pane's menu) while the bin is narrower than the whole bar.
///
/// The bar's buttons are in `groups`, each with a gap before it: in a pane narrower than `close_below` pixels (the
/// optional buttons gone by then) the gaps close, as the bar has no room for them. One breakpoint at a time applies in
/// a bin, the last added of those that match, so each hides what the wider ones hide too. No `groups`: no gaps to
/// close.
///
/// `last` (more buttons, also reachable another way) and the bar's title go too in a pane narrower than the bar is with
/// the optional buttons gone and the gaps closed, measured as the whole bar is: so the bar fits the least pane (360) on
/// any desktop. The title goes since a header bar keeps it centred, and so asks twice its heavier side besides it.
pub fn fit(header: &adw::HeaderBar, optional: &gtk::Box, child: &impl IsA<gtk::Widget>, groups: &[gtk::Box], close_below: f64, last: Option<&gtk::Box>) -> adw::BreakpointBin {
    let bin = fit_by(header, optional, child, LEAST, 0, false, groups, close_below as i32);
    if let Some(last) = last {
        let least = adw::Breakpoint::new(condition(0));
        least.add_setter(optional, "visible", Some(&false.to_value()));
        for group in groups {
            least.add_setter(group, "margin-start", Some(&0i32.to_value()));
        }
        least.add_setter(last, "visible", Some(&false.to_value()));
        // A centred title makes the bar ask twice its heavier side and the title (407 pixels for the reading pane's,
        // Reply, Archive and Trash being the heavier): the title, a few letters by then, goes too.
        least.add_setter(header, "show-title", Some(&false.to_value()));
        bin.add_breakpoint(least.clone());
        // Measured as the whole bar is, when it shows with every button: the optional buttons and the gaps taken away
        // for the moment of the measure and put back, so nothing is drawn without them.
        let (weak, optional, groups, fitted) = (header.downgrade(), optional.clone(), groups.to_vec(), bin.downgrade());
        let measure = move || {
            let Some(header) = weak.upgrade() else { return };
            if !optional.is_visible() || groups.iter().any(|group| group.margin_start() == 0) {
                return;
            }
            let margins: Vec<i32> = groups.iter().map(|group| group.margin_start()).collect();
            optional.set_visible(false);
            groups.iter().for_each(|group| group.set_margin_start(0));
            let (without, _, _, _) = header.measure(gtk::Orientation::Horizontal, -1);
            optional.set_visible(true);
            groups.iter().zip(margins).for_each(|(group, margin)| group.set_margin_start(margin));
            least.set_condition(Some(&condition(without)));
            if let Some(bin) = fitted.upgrade() {
                bin.queue_resize();
            }
        };
        header.connect_map(move |_| measure());
    }
    bin
}

/// The least width of a message's card in the reading pane.
const LEAST_CARD: i32 = 300;

/// What the sender's name keeps of a message's head while its buttons show: below it the buttons go.
const NAME_ROOM: i32 = 150;

/// A message's `head` in a bin that hides `optional` (its answer buttons, also in the head's menu) while the head
/// is narrower than it is with them, and a name's room beside them: measured as the pane's header is.
pub fn fit_head(head: &impl IsA<gtk::Widget>, optional: &gtk::Box) -> adw::BreakpointBin {
    fit_by(head, optional, head, LEAST_CARD, NAME_ROOM, true, &[], 0)
}

/// `child` in a bin that hides `optional` while the bin is narrower than `measured`'s least width with `optional`
/// shown, and `room` pixels more; `tall` makes the bin as high as `measured` is (a head, among other things in a
/// column), not the one pixel its request starts with (a pane that fills its window needs no more).
#[allow(clippy::too_many_arguments)]
fn fit_by(measured: &impl IsA<gtk::Widget>, optional: &gtk::Box, child: &impl IsA<gtk::Widget>, least_pane: i32, room: i32, tall: bool, groups: &[gtk::Box], close_below: i32) -> adw::BreakpointBin {
    let bin = adw::BreakpointBin::builder().width_request(least_pane).height_request(1).child(child).build();
    // Never applied until measured, in its window.
    let narrow = adw::Breakpoint::new(condition(0));
    narrow.add_setter(optional, "visible", Some(&false.to_value()));
    bin.add_breakpoint(narrow.clone());
    if !groups.is_empty() {
        let tight = adw::Breakpoint::new(condition(close_below));
        tight.add_setter(optional, "visible", Some(&false.to_value()));
        for group in groups {
            tight.add_setter(group, "margin-start", Some(&0i32.to_value()));
        }
        bin.add_breakpoint(tight);
    }
    // Measured whenever it is shown with every button, as a window's buttons can change between showings (the
    // bar reaching the window's corner or not, the desktop's layout), and when what holds the buttons is shown (a
    // message's head is measured folded, its buttons not there yet).
    let measure: Rc<dyn Fn()> = {
        let (measured, optional, fitted) = (measured.upcast_ref::<gtk::Widget>().downgrade(), optional.clone(), bin.downgrade());
        Rc::new(move || {
            let Some(measured) = measured.upgrade() else { return };
            // The bin is as tall as what it holds at the least width, never the one pixel its request had to be made
            // with: a column in a scrolled window gives each child its least height once the column is taller than the
            // view, and a head of one pixel is no head (a long message, a newsletter).
            if tall && let Some(bin) = fitted.upgrade() {
                let least_height = measured.measure(gtk::Orientation::Vertical, least_pane).0;
                if bin.height_request() != least_height.max(1) {
                    bin.set_height_request(least_height.max(1));
                }
            }
            if optional.is_visible() && optional.parent().is_none_or(|holder| holder.is_visible()) {
                let (least, _, _, _) = measured.measure(gtk::Orientation::Horizontal, -1);
                narrow.set_condition(Some(&condition(least + room)));
                // Judged again at the next allocation, with the width now known.
                if let Some(bin) = fitted.upgrade() {
                    bin.queue_resize();
                }
            }
        })
    };
    if let Some(holder) = optional.parent() {
        let measure = Rc::clone(&measure);
        holder.connect_visible_notify(move |_| measure());
    }
    measured.connect_map(move |_| measure());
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
        for icon in ["folder-symbolic", "cera-tag-symbolic", "alarm-symbolic"] {
            optional.append(&gtk::Button::from_icon_name(icon));
        }
        header.pack_start(&optional);
        for icon in ["go-down-symbolic", "go-up-symbolic", "zoom-in-symbolic", "zoom-out-symbolic", "starred-symbolic"] {
            header.pack_end(&gtk::Button::from_icon_name(icon));
        }
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&gtk::Label::new(Some("body"))));
        let window = adw::Window::builder().default_width(width).default_height(400).content(&fit(&header, &optional, &toolbar, &[], 0.0, None)).build();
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

    /// The gaps between a bar's groups are there while the pane has room for them, and close in a pane too narrow.
    #[test]
    fn the_gaps_between_groups_close_in_a_pane_too_narrow_for_them() {
        crate::gtk_test::run("the_gaps_between_groups_close_in_a_pane_too_narrow_for_them", || {
            let gaps = |width: i32| {
                let header = adw::HeaderBar::new();
                let group = || gtk::Box::builder().margin_start(16).build();
                let (first, optional) = (group(), group());
                first.append(&gtk::Button::from_icon_name("user-trash-symbolic"));
                optional.append(&gtk::Button::from_icon_name("folder-symbolic"));
                header.pack_start(&first);
                header.pack_start(&optional);
                let toolbar = adw::ToolbarView::new();
                toolbar.add_top_bar(&header);
                toolbar.set_content(Some(&gtk::Label::new(Some("body"))));
                let window = adw::Window::builder().default_width(width).default_height(300).content(&fit(&header, &optional, &toolbar, &[first.clone(), optional.clone()], 440.0, None)).build();
                window.present();
                spin(Duration::from_millis(300));
                let seen = (first.margin_start(), optional.is_visible());
                window.close();
                seen
            };
            assert_eq!(gaps(900), (16, true), "room: the gaps stay and every button shows");
            let (gap, optional_shown) = gaps(400);
            assert_eq!((gap, optional_shown), (0, false), "too narrow: the gaps close, the optional buttons are gone");
        });
    }

    /// The reading pane's bar at the least pane: with Move to, Label As and Snooze gone and the gaps closed it was
    /// still wider than 360 (seen 2026-12-29), so the last buttons (Next and Previous Message, in the menu too) go
    /// as well, and the bar fits; with room they all show.
    #[test]
    fn the_reading_bar_fits_the_least_pane() {
        crate::gtk_test::run("the_reading_bar_fits_the_least_pane", || {
            let bar = |width: i32| {
                let header = adw::HeaderBar::builder().title_widget(&adw::WindowTitle::new("Improve your account security", "Proton")).build();
                let back = gtk::Button::from_icon_name("go-previous-symbolic");
                header.pack_start(&back);
                let reply = adw::SplitButton::builder().icon_name("mail-reply-sender-symbolic").build();
                header.pack_start(&reply);
                let group = || gtk::Box::builder().margin_start(16).build();
                let (triage, optional) = (group(), group());
                for icon in ["cera-archive-symbolic", "user-trash-symbolic"] {
                    triage.append(&gtk::Button::from_icon_name(icon));
                }
                for icon in ["folder-symbolic", "cera-tag-symbolic", "alarm-symbolic"] {
                    optional.append(&gtk::Button::from_icon_name(icon));
                }
                header.pack_start(&triage);
                header.pack_start(&optional);
                header.pack_end(&gtk::MenuButton::builder().icon_name("view-more-symbolic").build());
                let steps = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                for icon in ["go-up-symbolic", "go-down-symbolic"] {
                    steps.append(&gtk::Button::from_icon_name(icon));
                }
                header.pack_end(&steps);
                let toolbar = adw::ToolbarView::new();
                toolbar.add_top_bar(&header);
                toolbar.set_content(Some(&gtk::Label::new(Some("body"))));
                let fitted = fit(&header, &optional, &toolbar, &[triage.clone(), optional.clone()], 440.0, Some(&steps));
                let window = adw::Window::builder().default_width(width).default_height(300).content(&fitted).build();
                window.present();
                spin(Duration::from_millis(300));
                let (least, _, _, _) = header.measure(gtk::Orientation::Horizontal, -1);
                let seen = (optional.is_visible(), steps.is_visible() || header.shows_title(), least, window.width());
                window.close();
                seen
            };
            let (optional, steps, _, _) = bar(1000);
            assert!(optional && steps, "room: every button and the title show");
            let (optional, steps, least, width) = bar(LEAST);
            assert!(!optional && !steps, "the least pane: the optional buttons, the steps and the title are gone");
            assert!(least <= width, "the bar fits the least pane: {least} in {width}");
        });
    }

    /// A head in a column taller than its view keeps its height: the scrolled window gives each child its least height
    /// then, and a head that asked for one pixel (a bin must have a request) was one pixel high, above a long message.
    #[test]
    fn a_head_in_a_column_taller_than_its_view_keeps_its_height() {
        crate::gtk_test::run("a_head_in_a_column_taller_than_its_view_keeps_its_height", || {
            let head = gtk::Box::builder().height_request(94).build();
            head.append(&gtk::Label::new(Some("Proton")));
            let optional = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            optional.append(&gtk::Button::with_label("Reply"));
            head.append(&optional);
            let bin = fit_head(&head, &optional);
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.append(&bin);
            column.append(&gtk::Box::builder().height_request(900).build());
            let viewport = gtk::Viewport::builder().child(&column).scroll_to_focus(false).build();
            let scrolled = gtk::ScrolledWindow::builder().child(&viewport).build();
            let window = gtk::Window::builder().default_width(600).default_height(300).child(&scrolled).build();
            window.present();
            spin(Duration::from_millis(400));
            assert!(bin.height() >= 94, "the head keeps its height above a body taller than the view: {}", bin.height());
            window.close();
        });
    }
}
