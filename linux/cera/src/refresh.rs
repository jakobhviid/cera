//! Refresh (DESIGN.md, "Refresh"; `cera_core::refresh`): Ctrl+Alt+R in the Mail, Calendar and Contacts windows alike,
//! and Go To's Refresh row from any of them or from outside. Each open account asks Proton once, now, what its loops
//! would ask next; a press while one is on its way asks nothing more. Every window's "Updating…" indicator shows while
//! it runs; nothing is said when it is done, unless an account's ask failed, which a toast says in the window the
//! press came from.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

use crate::model::Model;
use crate::states::Updating;

/// How long an account's poll is waited for before the press is said to have failed (`running::REFRESH_WAIT`).
const WAIT: Duration = cera_core::running::REFRESH_WAIT;

/// A window's indicator, with its spinner to know it gone, and whether this Refresh began it.
type Indicator = (glib::WeakRef<adw::Spinner>, Updating, Cell<bool>);

thread_local! {
    /// A Refresh is on its way.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// The windows' indicators.
    static SHOWN: RefCell<Vec<Indicator>> = RefCell::default();
}

/// A window's "Updating…" indicator, which shows while a Refresh runs: at once if one runs now.
pub fn show_in(updating: &Updating) {
    let begun = Cell::new(false);
    if RUNNING.get() {
        updating.begin_after(Duration::ZERO);
        begun.set(true);
    }
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.retain(|(spinner, _, _)| spinner.upgrade().is_some());
        shown.push((updating.widget().downgrade(), updating.clone(), begun));
    });
}

/// Refreshes every account open in `model`: each asks Proton once, now, what its loops would ask next. `failed` says
/// an account's failure (a toast in the window the press came from). A press while one runs asks nothing more.
pub fn run(model: &Model, failed: Rc<dyn Fn(&str)>) {
    if RUNNING.get() {
        return;
    }
    let accounts = model.open_accounts();
    if accounts.is_empty() {
        return;
    }
    RUNNING.set(true);
    SHOWN.with(|shown| {
        for (spinner, updating, begun) in shown.borrow().iter() {
            if spinner.upgrade().is_some() {
                updating.begin_after(Duration::ZERO);
                begun.set(true);
            }
        }
    });
    let (shown, everywhere) = crate::calendar::shown_now();
    let left = Rc::new(Cell::new(accounts.len()));
    for (account, open) in accounts {
        let (shown, left, failed) = (shown.clone(), Rc::clone(&left), Rc::clone(&failed));
        crate::tasks::run(async move { open.refresh(&shown, everywhere, WAIT).await }, move |result| {
            if let Err(error) = result {
                tracing::info!(%error, "an account's Refresh failed");
                failed(&format!("{} could not be refreshed: {error}", crate::model::label(&account)));
            }
            left.set(left.get() - 1);
            if left.get() == 0 {
                done();
            }
        });
    }
}

/// Every account answered: the indicators this Refresh began go.
fn done() {
    RUNNING.set(false);
    SHOWN.with(|shown| {
        for (_, updating, begun) in shown.borrow().iter() {
            if begun.replace(false) {
                updating.end();
            }
        }
    });
}
