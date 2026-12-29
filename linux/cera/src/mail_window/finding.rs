//! A message found opens in the Mail window (DESIGN.md, "Search"): in its conversation, at the message, and the
//! triage keys act on it while the list has no selection of its own to act on.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::mail::MessageRow;
use cera_core::views::feed::FeedRow;

use super::{MailWindow, Opening};
use crate::model::label;
use crate::search_field::{Target, Targets};
use cera_core::finding::{Query, Scope};
use crate::tasks;

/// The rows the triage commands act on, with the places (each open account and the place its rows are listed in)
/// their groups are looked up in.
pub type Acting = (Vec<FeedRow>, Rc<Vec<(Arc<OpenAccount>, u64)>>);

impl MailWindow {
    /// A message the search field found opens in the conversation's pane, the list's selection let go first, so a
    /// triage key never acts on a row other than the one shown (it acts on this message, [`MailWindow::acting`]); the
    /// focus goes to the message.
    pub(super) fn open_found(&self, target: &Target, row: MessageRow) {
        self.with_list(crate::message_list::MessageList::unselect);
        let several = self.opened.borrow().len() > 1;
        let name = several.then(|| target.label.clone());
        self.found.replace(Some(FeedRow { account: target.opened, row: row.clone(), found: None }));
        self.triage_follows(&[FeedRow { account: target.opened, row: row.clone(), found: None }]);
        self.open_at(target.opened, Arc::clone(&target.account), 0, row, name, true);
    }

    /// Opens message `row` of the open account at `account` in its conversation, at that message, as Proton's web app
    /// does for a search result; alone when the account lists messages or the store has no conversation for it yet.
    /// `focus` puts the focus in the message once it shows.
    pub(super) fn open_at(
        &self,
        account: usize,
        open: Arc<OpenAccount>,
        place: u64,
        row: MessageRow,
        account_name: Option<String>,
        focus: bool,
    ) {
        if row.conversation {
            let opening = Opening { account: open, place, row, account_name, at: None };
            self.open_conversation(account, opening);
            return;
        }
        // Turn counted: a message chosen again, or another row, while the store is read, wins.
        let turn = self.finding_turn.get() + 1;
        self.finding_turn.set(turn);
        let (window, reading, id) = (self.clone(), Arc::clone(&open), row.id);
        tasks::run(async move { reading.conversation_of(id).await }, move |conversation| {
            if window.finding_turn.get() != turn {
                return;
            }
            let opening = match conversation {
                Ok(Some(thread)) => Opening {
                    account: open,
                    place,
                    row: MessageRow { id: thread, conversation: true, messages: 0, ..row.clone() },
                    account_name,
                    at: Some(row.id),
                },
                _ => Opening { account: open, place, row, account_name, at: None },
            };
            window.showing.replace(None);
            window.open_conversation(account, opening);
            if focus && let Some(view) = &*window.conversation.borrow() {
                view.widget().child_focus(gtk::DirectionType::TabForward);
            }
        });
    }

    /// Opens the message `row` of the account `user_id` in a viewer window of its own, in its conversation at that
    /// message, the Mail window left as it was (Go To from anywhere's Show Message). False where the account is not
    /// open.
    pub fn view_message(&self, user_id: &str, row: MessageRow) -> bool {
        let Some(model) = self.model.borrow().clone() else { return false };
        let opened = self.opened.borrow().clone();
        let Some(at) = opened.iter().position(|(kept, _)| kept.user_id == user_id) else { return false };
        let (kept, open) = opened[at].clone();
        let account_name = (opened.len() > 1).then(|| label(&kept));
        if row.conversation {
            crate::application::open_viewer(model, Opening { account: open, place: 0, row, account_name, at: None });
            return true;
        }
        let (reading, id) = (Arc::clone(&open), row.id);
        tasks::run(async move { reading.conversation_of(id).await }, move |conversation| {
            let opening = match conversation {
                Ok(Some(thread)) => Opening { account: open, place: 0, row: MessageRow { id: thread, conversation: true, messages: 0, ..row.clone() }, account_name, at: Some(row.id) },
                _ => Opening { account: open, place: 0, row, account_name, at: None },
            };
            crate::application::open_viewer(model, opening);
        });
        true
    }

    /// The places of the open account at `at` as last read, none before the sidebar has read them.
    pub(super) fn places_at(&self, at: usize) -> cera_core::places::Places {
        self.places.borrow().get(at).cloned().unwrap_or_default()
    }

    /// The rows the triage commands act on: the list's selection, or with none, the message opened from the search
    /// field's suggestions, with the open accounts as the places its group is looked up in.
    pub fn acting(&self) -> Option<Acting> {
        if self.is_viewer() {
            return self.viewer_acting();
        }
        let (rows, places) = self.with_list(|list| (list.selected(), list.places()))?;
        if !rows.is_empty() {
            return Some((rows, places));
        }
        let found = self.found.borrow().clone()?;
        let places = self.opened.borrow().iter().map(|(_, open)| (Arc::clone(open), 0)).collect();
        Some((vec![found], Rc::new(places)))
    }

    /// A row of the list was chosen, or the pane was cleared: the message from the suggestions is let go.
    pub(super) fn found_let_go(&self) {
        self.found.replace(None);
        self.finding_turn.set(self.finding_turn.get() + 1);
    }

    /// Where Go To's message mode, opened from another window, looks: every mailbox of every open account.
    pub fn find_targets(&self) -> Targets {
        let opened = self.opened.borrow();
        let accounts = opened
            .iter()
            .enumerate()
            .map(|(at, (kept, open))| Target {
                opened: at,
                account: Arc::clone(open),
                place: None,
                user_id: kept.user_id.clone(),
                label: label(kept),
                places: self.places_at(at),
            })
            .collect();
        Targets { accounts, scope: Scope::All }
    }

    /// Lists every result of `query` in this window, as the search field's Return does, with the query in the field:
    /// Go To's message mode, from Calendar and Contacts, ends here.
    pub fn find(&self, query: Query) {
        if let Some(content) = &*self.content.borrow() {
            content.field.set_quietly(&query);
        }
        self.search(query);
        self.present();
    }
}
