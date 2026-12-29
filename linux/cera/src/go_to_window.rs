//! **Go To from anywhere** (DESIGN.md, "Go To from anywhere"; the maintainer, 2026-12-29): Go To's one list in a small
//! window of its own, opened by the desktop's key (`crate::global_keys`) or `cera --go-to`, with no Cera window in
//! front. It is the same Go To (`crate::goto`, `cera_core::one_list`, the same rows and what is learned in
//! `goto.json`) at `Here::Outside`: nothing is in view, so the thing in view's rows are left out, and the people, the
//! events, the mailboxes, the app's commands and the settings remain. A row opens only what it needs
//! (`cera_core::one_list::needs`): a composer alone for New Message, a message in a viewer, the Calendar at an event, a
//! contact's card, a window; never the other windows. Escape, the key again or the window losing the focus closes it.
//!
//! What is searched is read from the store alone (`OpenAccount::held_events`, the contacts and the senders on this
//! computer): a key pressed anywhere never asks Proton anything (the request-budget test, `GO_TO_FROM_ANYWHERE`).

use std::cell::RefCell;
use std::rc::Rc;

use cera_core::one_list::Here;
use gtk::glib;

use crate::goto::{GoTo, Learned, Level};
use crate::model::Model;

thread_local! {
    static GO_TO: RefCell<Option<Rc<GoTo>>> = const { RefCell::new(None) };
    static LEARNED: RefCell<Option<Rc<Learned>>> = const { RefCell::new(None) };
}

fn learned() -> Rc<Learned> {
    LEARNED.with(|learned| Rc::clone(learned.borrow_mut().get_or_insert_with(|| Learned::open("goto.json"))))
}

fn go_to() -> Rc<GoTo> {
    GO_TO.with(|go_to| Rc::clone(go_to.borrow_mut().get_or_insert_with(GoTo::new)))
}

/// Whether Go To's own window is open.
pub fn is_open() -> bool {
    GO_TO.with(|go_to| go_to.borrow().as_ref().is_some_and(|go_to| go_to.is_open()))
}

/// Reads what Go To searches from the store, for its next opening: everyone known and the events around today.
pub fn warm(model: &Rc<Model>) {
    crate::one_list::refresh(model.open_accounts(), |_| {});
    crate::calendar::goto::refresh_held(model);
}

/// Go To's top level from anywhere: the one list at `Here::Outside`.
pub fn level(learned: &Rc<Learned>) -> Level {
    let parts = crate::one_list::gather(Here::Outside);
    let learned_too = Rc::clone(learned);
    crate::one_list::top_level(
        Here::Outside,
        parts,
        learned,
        Rc::new(move |row, typed| match crate::one_list::picked(Here::Outside, row, typed, &learned_too) {
            crate::one_list::Picked::Level(level) => Some(*level),
            _ => None,
        }),
    )
}

/// Opens Go To in its own window, with the desktop's activation `token` where one came; open already, the key closes
/// it (rule 1: the key that opens Go To closes it).
pub fn open(token: Option<String>, model: Option<Rc<Model>>) {
    let go_to = go_to();
    if go_to.is_open() {
        go_to.close();
        return;
    }
    let learned = learned();
    let level = level(&learned);
    go_to.open_alone(
        level,
        token,
        Rc::new(|typed: String| crate::application::in_mail(move |mail| mail.search_with(Some(typed)))),
    );
    // Read again for the next opening (rule 7: nothing that arrives moves a row shown now).
    if let Some(model) = model {
        glib::idle_add_local_once(move || warm(&model));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::prelude::*;

    fn alone() -> Option<adw::Window> {
        gtk::Window::list_toplevels().into_iter().filter_map(|window| window.downcast::<adw::Window>().ok()).find(|window| window.has_css_class("cera-go-to-alone"))
    }

    /// The search field in `window`.
    fn field(window: &adw::Window) -> gtk::SearchEntry {
        let mut stack = vec![window.clone().upcast::<gtk::Widget>()];
        while let Some(widget) = stack.pop() {
            if let Ok(entry) = widget.clone().downcast::<gtk::SearchEntry>() {
                return entry;
            }
            let mut child = widget.first_child();
            while let Some(next) = child {
                child = next.next_sibling();
                stack.push(next);
            }
        }
        panic!("no field")
    }

    fn settle() {
        let context = glib::MainContext::default();
        for _ in 0..50 {
            while context.iteration(false) {}
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }

    /// Go To from anywhere: its own window, no thing in view, every app command with no window's key; Enter acts on
    /// the highlighted row and the window goes; Escape closes it, and so does opening it again.
    #[test]
    fn go_to_from_anywhere_is_its_own_window_and_closes_after_a_pick() {
        crate::gtk_test::run("go_to_from_anywhere_is_its_own_window_and_closes_after_a_pick", || {
            let picked: Rc<RefCell<Vec<String>>> = Rc::default();
            let learned = Learned::none();
            let mut level = level(&learned);
            let ids: Vec<&str> = level.rows.iter().map(|row| row.id.as_str()).collect();
            for id in ["cmd:new-message", "cmd:new-event", "cmd:new-contact", "cmd:mail-window", "cmd:calendar-window", "cmd:contacts-window", "cmd:preferences"] {
                assert!(ids.contains(&id), "{id} in {ids:?}");
            }
            assert!(level.rows.iter().all(|row| !row.in_view && row.key.is_none()), "nothing in view, no window's key");
            let kept = Rc::clone(&picked);
            level.act = Rc::new(move |row, _| {
                kept.borrow_mut().push(row.id.clone());
                assert!(crate::goto::acting_alone(), "a row picked from anywhere knows it");
                None
            });
            let go_to = GoTo::new();
            go_to.open_alone(level, None, Rc::new(|_| {}));
            settle();
            let window = alone().expect("Go To's own window");
            assert!(go_to.is_open());
            let entry = field(&window);
            entry.set_text("new contact");
            settle();
            entry.emit_by_name::<()>("activate", &[]);
            assert_eq!(picked.borrow().as_slice(), ["cmd:new-contact"], "Enter acts on the row highlighted");
            assert!(!crate::goto::acting_alone());
            assert_eq!(window.opacity(), 0.0, "gone from sight at once");
            window.close();
            settle();
            assert!(!go_to.is_open());
            // Escape at the top closes it.
            let mut level = super::level(&learned);
            level.act = Rc::new(|_, _| None);
            go_to.open_alone(level, None, Rc::new(|_| {}));
            settle();
            assert!(go_to.is_open());
            let window = alone().expect("open again");
            field(&window).emit_by_name::<()>("stop-search", &[]);
            settle();
            assert!(!go_to.is_open() && alone().is_none(), "Escape closes it");
        });
    }
}
