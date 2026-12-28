//! Touch selection (DESIGN.md, "The list", On GNOME; maintainer, 2026-12-28, review-mail-list.md, F1): a long press on a
//! row enters selection mode and selects it, taps then add and remove rows, which take the selection colour (no check
//! buttons), the header says "3 Selected" with Cancel, and a bottom bar carries the actions for the rows. Escape and
//! Cancel leave it. In the mode a row selected does not open: the pane says how many rows are selected. With the
//! pointer nothing changes (click, Ctrl and Shift click, Ctrl+A).

use adw::prelude::*;
use cera_core::views::feed::FeedRow;

use super::{MailWindow, MessageList};

impl MailWindow {
    /// Whether selection mode is on.
    pub fn is_selecting(&self) -> bool {
        self.selecting.get()
    }

    /// A long press on the row at `at`: selection mode starts, with that row selected.
    pub fn enter_selecting(&self, at: u32) {
        if !self.selecting.replace(true)
            && let Some(content) = &*self.content.borrow()
        {
            self.selecting_was.replace(Some((content.title.title().to_string(), content.title.subtitle().to_string())));
            content.cancel.set_visible(true);
            content.bar.set_visible(true);
        }
        self.with_list(|list| list.select_more(at));
    }

    /// Cancel, or Escape: nothing is selected, and the header and pane are as they were.
    pub fn leave_selecting(&self) {
        if !self.selecting.replace(false) {
            return;
        }
        if let Some(content) = &*self.content.borrow() {
            content.cancel.set_visible(false);
            content.bar.set_visible(false);
            if let Some((title, subtitle)) = self.selecting_was.take() {
                content.title.set_title(&title);
                content.title.set_subtitle(&subtitle);
            }
        }
        self.with_list(MessageList::unselect);
    }

    /// The selection changed while the mode is on: the header counts the rows, the pane says so, and nothing opens.
    pub(super) fn selecting_follows(&self, rows: &[FeedRow]) {
        if let Some(content) = &*self.content.borrow() {
            let title = if rows.is_empty() { "Select Messages".to_owned() } else { format!("{} Selected", rows.len()) };
            content.title.set_title(&title);
            content.title.set_subtitle("");
        }
        if rows.is_empty() {
            self.leave_pane();
        } else {
            self.show_several(rows);
        }
    }
}
