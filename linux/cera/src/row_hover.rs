//! The list's hover actions (DESIGN.md, "The list", Hover actions; maintainer, 2026-12-28): up to three flat round
//! buttons over a row's top right, in the order `cera_core::hover` fixes, shown once the pointer has stayed on the row
//! 120 ms and hidden at once when it leaves. Never on keyboard focus, never under a finger. Each acts on that one row
//! as its key would act (`crate::triage`), with the toast and Ctrl+Z the key gives, and never selects the row, opens
//! it or marks it read. An action that does not apply to the row here is not shown (`cera_core::hover::buttons`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::hover::{Button, HoverAction};
use cera_core::views::feed::FeedRow;
use gtk::glib;

use crate::mail_window::MailWindow;
use crate::triage::{self, Verb};

/// The buttons' size; the bar is centred on the row's first line.
pub const BUTTON: i32 = 32;
/// How long the pointer stays on a row before the buttons show: long enough to pass over rows without a flicker.
pub const DELAY: Duration = Duration::from_millis(120);

/// A button's icon, for the row it acts on.
fn icon_of(button: &Button) -> &'static str {
    match button.action {
        HoverAction::Read if button.title == "Mark as Read" => "mail-read-symbolic",
        HoverAction::Read => "mail-unread-symbolic",
        HoverAction::Star if button.title == "Unstar" => "starred-symbolic",
        HoverAction::Star => "non-starred-symbolic",
        HoverAction::Snooze => "alarm-symbolic",
        HoverAction::MoveTo => "folder-symbolic",
        HoverAction::Archive => "cera-archive-symbolic",
        HoverAction::Trash => "user-trash-symbolic",
        HoverAction::Spam => "mail-mark-junk-symbolic",
    }
}

/// Fills `bar` with the buttons for `feed` in `place`, each calling `act` with its action and the row; shows it.
/// `buttons` are the core's: at most three, in the one order, only those that apply to the row here.
pub fn show(bar: &gtk::Box, buttons: &[Button], feed: &FeedRow, act: &Rc<dyn Fn(HoverAction, FeedRow)>) {
    while let Some(old) = bar.first_child() {
        bar.remove(&old);
    }
    for button in buttons {
        let widget = gtk::Button::builder().icon_name(icon_of(button)).tooltip_text(crate::tooltips::mail(button.command, button.title)).build();
        // Never a place for the keyboard's focus: they are for the pointer, and the focus stays where the person left it.
        widget.set_focusable(false);
        widget.set_focus_on_click(false);
        widget.add_css_class("flat");
        widget.add_css_class("circular");
        widget.set_size_request(BUTTON, BUTTON);
        widget.set_valign(gtk::Align::Center);
        widget.update_property(&[gtk::accessible::Property::Label(button.title)]);
        let (act, feed, action) = (Rc::clone(act), feed.clone(), button.action);
        widget.connect_clicked(move |_| act(action, feed.clone()));
        bar.append(&widget);
    }
    bar.set_visible(!buttons.is_empty());
    mark_row(bar, !buttons.is_empty());
}

/// Hides the bar at once, and the row's time and account show again.
pub fn hide(bar: &gtk::Box) {
    bar.set_visible(false);
    mark_row(bar, false);
}

/// The class on the row while its bar shows: the buttons take the time's place, so the first line's trailing items
/// (the account's label and the time, `TRAILING`) are hidden by opacity. Nothing moves, and a screen reader still
/// reads them.
pub const SHOWING: &str = "cera-hovering";
/// The class of the first line's trailing items, hidden while the bar shows.
pub const TRAILING: &str = "cera-trailing";

fn mark_row(bar: &gtk::Box, showing: bool) {
    let Some(row) = bar.parent() else { return };
    if showing {
        row.add_css_class(SHOWING);
    } else {
        row.remove_css_class(SHOWING);
    }
}

/// What the pointer does on a row: after [`DELAY`] on it, `reveal`; on leaving, `hide` at once. Touch never shows
/// them (a long press is selection), and keyboard focus never does.
pub fn watch(row: &gtk::Widget, bar: &gtk::Box, reveal: impl Fn() + 'static) {
    let motion = gtk::EventControllerMotion::new();
    let waiting: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let reveal = Rc::new(reveal);
    {
        let waiting = Rc::clone(&waiting);
        motion.connect_enter(move |motion, _, _| {
            let touched = motion.current_event_device().is_some_and(|device| device.source() == gtk::gdk::InputSource::Touchscreen);
            if touched {
                return;
            }
            if let Some(old) = waiting.take() {
                old.remove();
            }
            let (slot, reveal) = (Rc::clone(&waiting), Rc::clone(&reveal));
            let id = glib::timeout_add_local_once(DELAY, move || {
                // Fired: the source is gone, so it must not be removed again.
                slot.take();
                reveal();
            });
            waiting.replace(Some(id));
        });
    }
    {
        let (waiting, bar) = (Rc::clone(&waiting), bar.clone());
        motion.connect_leave(move |_| {
            if let Some(old) = waiting.take() {
                old.remove();
            }
            hide(&bar);
        });
    }
    row.add_controller(motion);
}

/// Does `action` to `feed`, the one row: what its key does, over that row alone.
pub fn act(window: &MailWindow, action: HoverAction, feed: FeedRow) {
    let window = window.clone();
    let row = feed.clone();
    triage::on_row(feed, || match action {
        HoverAction::Read => triage::run(&window, Verb::Read),
        HoverAction::Star => triage::run(&window, Verb::Star),
        HoverAction::Archive => triage::run(&window, Verb::Archive),
        HoverAction::Trash => triage::run(&window, Verb::Trash),
        HoverAction::Spam => triage::run(&window, Verb::Spam),
        HoverAction::MoveTo => move_to(&window, &row),
        HoverAction::Snooze => snooze(&window, row),
    });
}

/// What a row is called in a bar that acts on it: its subject, shortened.
fn called(row: &FeedRow) -> String {
    let subject = if row.row.subject.trim().is_empty() { "(No Subject)" } else { row.row.subject.trim() };
    let mut name: String = subject.chars().take(40).collect();
    if subject.chars().count() > 40 {
        name.push('…');
    }
    format!("“{name}”")
}

/// Move to… over `row` alone: the same picker as Ctrl+Shift+M, whose title and placeholder name what Enter will move,
/// since the row is not selected (Go To's test: what is on the screen says what Enter does). Escape leaves with
/// nothing moved, the keyboard's focus on the list.
fn move_to(window: &MailWindow, row: &FeedRow) {
    let Some(mut level) = crate::pickers::move_level(window) else { return };
    let name = called(row);
    level.title = format!("Move {name} to…");
    level.placeholder = format!("Move {name} to a folder");
    window.with_list(crate::message_list::MessageList::focus);
    window.goto().open(window.window(), level, "");
}

/// Opens Go To's `level` for `row` alone, its title naming the row.
fn open_level(window: &MailWindow, mut level: crate::goto::Level, row: &FeedRow) {
    let name = called(row);
    level.title = format!("Snooze {name}…");
    level.placeholder = format!("Snooze {name} until a time");
    window.with_list(crate::message_list::MessageList::focus);
    window.goto().open(window.window(), level, "");
}

/// Snooze… over `row`: its times open as Ctrl+H's do, and the one chosen is for this row alone. The plans the times come
/// from are read when the window first sees a selection; for a row hovered before that, they are read now and the
/// times open a moment later, still for this row.
fn snooze(window: &MailWindow, row: FeedRow) {
    match crate::snooze::level(window) {
        Some(level) => open_level(window, level, &row),
        None => {
            crate::snooze::prepare(window);
            let window = window.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                triage::on_row(row.clone(), || match crate::snooze::level(&window) {
                    Some(level) => open_level(&window, level, &row),
                    None => window.toast("Snooze is not ready yet; try again in a moment"),
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use cera_core::hover::{HoverActions, buttons};
    use cera_core::mail::MessageRow;
    use cera_core::places::Kind;

    use super::*;

    fn feed(unread: bool) -> FeedRow {
        FeedRow {
            account: 0,
            found: None,
            row: MessageRow {
                trashed: false,
                id: 7,
                conversation: true,
                from: "a@example.org".into(),
                from_name: "A".into(),
                to: String::new(),
                subject: "s".into(),
                time: 1,
                unread,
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

    /// Up to three buttons, left to right in the core's order whatever the row; a click gives that button's action and
    /// that one row, and selects nothing in a list the row is in.
    #[test]
    fn three_buttons_in_the_fixed_order_act_on_their_one_row_and_select_nothing() {
        crate::gtk_test::run("three_buttons_in_the_fixed_order_act_on_their_one_row_and_select_nothing", || {
            use cera_core::hover::HoverAction as A;
            let chosen = [A::Trash, A::Snooze, A::Read, A::Spam].into_iter().fold(HoverActions::default(), |kept, a| {
                kept.with(A::Archive, false).with(a, true)
            });
            let row = feed(true);
            let shown = buttons(chosen, Some(Kind::Inbox), &row.row);
            assert_eq!(shown.len(), 3, "at most three");
            let store = gtk::gio::ListStore::new::<gtk::glib::Object>();
            let selection = gtk::MultiSelection::new(Some(store));
            let done: Rc<RefCell<Vec<(HoverAction, u64)>>> = Rc::default();
            let act: Rc<dyn Fn(HoverAction, FeedRow)> = {
                let done = Rc::clone(&done);
                Rc::new(move |action, feed| done.borrow_mut().push((action, feed.row.id)))
            };
            let widget = crate::list_row::new(cera_core::preferences::Density::Comfortable);
            let parts = crate::list_row::RowParts::of(widget.upcast_ref()).expect("a row");
            let bar = parts.hover.clone();
            assert!(parts.time.has_css_class(TRAILING) && parts.account.has_css_class(TRAILING), "the first line's trailing items");
            show(&bar, &shown, &row, &act);
            assert!(bar.is_visible());
            assert!(widget.has_css_class(SHOWING), "the buttons take the time's place while they show");
            let mut order = Vec::new();
            let mut child = bar.first_child();
            while let Some(button) = child {
                order.push(button.clone().downcast::<gtk::Button>().expect("a button"));
                child = button.next_sibling();
            }
            assert_eq!(order.len(), 3);
            let tips: Vec<_> = order.iter().map(|button| button.tooltip_text().map(|text| text.to_string()).unwrap_or_default()).collect();
            assert!(tips[0].starts_with("Mark as Read"), "{tips:?}");
            assert!(tips[1].starts_with("Snooze"), "{tips:?}");
            assert!(tips[2].starts_with("Move to Trash"), "{tips:?}");
            for button in &order {
                button.emit_clicked();
            }
            assert_eq!(*done.borrow(), [(A::Read, 7), (A::Snooze, 7), (A::Trash, 7)], "each acts on that row, in order");
            assert!(selection.selection().is_empty(), "a hover action never selects");

            // In Archive the Snooze button is not shown; Read and Trash are as they were.
            let archive = buttons(chosen, Some(Kind::Archive), &row.row);
            show(&bar, &archive, &row, &act);
            let mut count = 0;
            let mut child = bar.first_child();
            while let Some(button) = child {
                count += 1;
                child = button.next_sibling();
            }
            assert_eq!(count, 2, "Snooze is not shown in Archive");
            hide(&bar);
            assert!(!widget.has_css_class(SHOWING), "the time shows again when they hide");
        });
    }
}
