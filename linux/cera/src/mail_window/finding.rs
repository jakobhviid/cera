//! A message found opens in the Mail window (DESIGN.md, "Search"): in its conversation, at the message, and the
//! triage keys act on it while the list has no selection of its own to act on.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::locating::Located;
use cera_core::mail::MessageRow;
use cera_core::views::feed::FeedRow;

use super::{MailWindow, Opening};
use crate::model::label;
use crate::search_field::{Target, Targets};
use crate::sidebar::Selected;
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
        self.open_alone(target.opened, Arc::clone(&target.account), &target.label, row, None);
    }

    /// A notification's message (DESIGN.md, "Notifications"): the place it is in, of its own account, shows in the
    /// list with the message's row selected, which opens it as a click on the row does (read as Preferences say). A
    /// list that shows that place of that account already (the merged Inbox) stays. A message the list has not got
    /// (older than its first page) opens beside it, read in its place. Gives whether the account is open here.
    pub fn show_notified(&self, user_id: &str, located: Located, row: MessageRow) -> bool {
        let found = {
            let opened = self.opened.borrow();
            opened.iter().position(|(kept, _)| kept.user_id == user_id).map(|at| (at, Arc::clone(&opened[at].1), label(&opened[at].0)))
        };
        let Some((at, account, name)) = found else { return false };
        self.present();
        let Some(sidebar) = self.sidebar.borrow().clone() else { return false };
        // Not matched on the borrow: choosing a row changes `selected` while it runs.
        let current = self.selected.borrow().clone();
        let searching = self.searching.borrow().is_some();
        match notified_in(current.as_ref(), searching, &sidebar.places(), (at, located.place)) {
            NotifiedIn::Shown => {}
            NotifiedIn::Row(own) => match current {
                Some(selected) if selected.key == own.key => self.open_list(&selected, true),
                _ => sidebar.choose(&own.key),
            },
            NotifiedIn::Alone => {
                self.open_alone(at, account, &name, row, Some(located.place));
                return true;
            }
        }
        let this = self.clone();
        let listed = self.with_list(|list| list.places().iter().position(|(open, place)| this.account_index(open) == Some(at) && *place == located.place)).flatten();
        let Some(listed) = listed else {
            self.open_alone(at, account, &name, row, Some(located.place));
            return true;
        };
        let key = (listed, located.row, located.conversation);
        // The row kept at the last quit, still to be selected as the list comes, gives way to this one.
        if self.restored_row.take().is_some() {
            self.with_list(|list| list.select_when_listed(key));
        }
        let missing = {
            let (window, account) = (self.clone(), Arc::clone(&account));
            move || window.open_alone(at, Arc::clone(&account), &name, row.clone(), Some(located.place))
        };
        self.with_list(|list| list.select_or(key, missing));
        true
    }

    /// Opens `row` in the conversation's pane alone, the list's selection let go first, so a triage key never acts on a
    /// row other than the one shown (it acts on this message, [`MailWindow::acting`]); the focus goes to the message.
    /// It is read in `place`, or with none known (a message found), in the place it is in, read from the store first.
    fn open_alone(&self, at: usize, account: Arc<OpenAccount>, label: &str, row: MessageRow, place: Option<u64>) {
        self.with_list(crate::message_list::MessageList::unselect);
        let several = self.opened.borrow().len() > 1;
        let name = several.then(|| label.to_owned());
        self.found.replace(Some(FeedRow { account: at, row: row.clone(), found: None, preview: None }));
        self.triage_follows(&[FeedRow { account: at, row: row.clone(), found: None, preview: None }]);
        match place {
            Some(place) => self.open_at(at, account, place, row, name, true),
            None => self.open_in_its_place(at, account, row, name, true),
        }
    }

    /// Opens `row`, which no list placed (a message found, a search's row), in the place it is in, read from the store
    /// first (`OpenAccount::place_of`): marking it read then names a real place, which the SDK needs of a conversation.
    pub(super) fn open_in_its_place(&self, at: usize, account: Arc<OpenAccount>, row: MessageRow, account_name: Option<String>, focus: bool) {
        // Turn counted: a message chosen again, or another row, while the store is read, wins.
        let turn = self.finding_turn.get() + 1;
        self.finding_turn.set(turn);
        let (window, reading, id, conversation) = (self.clone(), Arc::clone(&account), row.id, row.conversation);
        tasks::run(async move { reading.place_of(id, conversation).await }, move |place| {
            if window.finding_turn.get() != turn {
                return;
            }
            match place {
                Ok(place) => window.open_at(at, account, place, row, account_name, focus),
                Err(error) => window.toast(&format!("The message could not be opened: {error}")),
            }
        });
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
    /// message, the Mail window left as it was (Go To from anywhere's Show Message), read in the place it is in
    /// (`OpenAccount::place_of`: All Mail for a conversation), never in no place. False where the account is not open.
    pub fn view_message(&self, user_id: &str, row: MessageRow) -> bool {
        let Some(model) = self.model.borrow().clone() else { return false };
        let opened = self.opened.borrow().clone();
        let Some(at) = opened.iter().position(|(kept, _)| kept.user_id == user_id) else { return false };
        let (kept, open) = opened[at].clone();
        let account_name = (opened.len() > 1).then(|| label(&kept));
        let (reading, id, alone) = (Arc::clone(&open), row.id, row.conversation);
        let window = self.clone();
        tasks::run(
            async move {
                let thread = if alone { None } else { reading.conversation_of(id).await.ok().flatten() };
                let place = reading.place_of(id, alone || thread.is_some()).await;
                (thread, place)
            },
            move |(thread, place)| {
                let place = match place {
                    Ok(place) => place,
                    Err(error) => return window.toast(&format!("The message could not be opened: {error}")),
                };
                let opening = match thread {
                    Some(thread) => Opening { account: open, place, row: MessageRow { id: thread, conversation: true, messages: 0, ..row.clone() }, account_name, at: Some(row.id) },
                    None => Opening { account: open, place, row, account_name, at: None },
                };
                crate::application::open_viewer(model, opening);
            },
        );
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

/// Where a notification's message opens in the Mail window ([`MailWindow::show_notified`]).
#[derive(Debug, PartialEq)]
enum NotifiedIn {
    /// The list shown lists its place of its account (its own, or a merged place with it): the list stays.
    Shown,
    /// The sidebar's row of its place in its own account, to choose.
    Row(Selected),
    /// No row lists its place (a folder the sidebar does not show): alone beside the list.
    Alone,
}

/// Where the message in `wanted` (its account's place in the window, and its place) opens: the list `shown` when it
/// lists that place (not search results), else the row of that place of that account alone, not a merged one.
fn notified_in(shown: Option<&Selected>, searching: bool, rows: &[Selected], wanted: (usize, u64)) -> NotifiedIn {
    if !searching && shown.is_some_and(|shown| shown.places.contains(&wanted)) {
        return NotifiedIn::Shown;
    }
    match rows.iter().find(|row| row.heading().is_none() && row.places == [wanted]) {
        Some(own) => NotifiedIn::Row(own.clone()),
        None => NotifiedIn::Alone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, places: &[(usize, u64)]) -> Selected {
        Selected {
            key: key.to_owned(),
            title: key.to_owned(),
            subtitle: None,
            places: places.to_vec(),
            recipients: false,
            kind: None,
            unread: 0,
            colour: None,
            colour_offer: crate::sidebar::ColourOffer::None,
            part: crate::sidebar::Part::Places,
            pin: None,
        }
    }

    /// Two accounts: the merged Inbox (each account's Inbox, 1 and 11), each account's own Inbox under it, Archive,
    /// a folder of the second account's (15), and the second account's section heading.
    fn sidebar() -> Vec<Selected> {
        vec![
            row("all/Inbox", &[(0, 1), (1, 11)]),
            row("all/Inbox/0", &[(0, 1)]),
            row("all/Inbox/1", &[(1, 11)]),
            row("all/Archive", &[(0, 5), (1, 25)]),
            row("account/1", &[(1, 15)]),
            row("place/1/15", &[(1, 15)]),
        ]
    }

    /// A new message in the second account's Inbox, while the merged Inbox shows: the list stays, and the row is
    /// selected in it.
    #[test]
    fn a_list_that_shows_the_place_stays() {
        let rows = sidebar();
        assert_eq!(notified_in(Some(&rows[0]), false, &rows, (1, 11)), NotifiedIn::Shown);
        assert_eq!(notified_in(Some(&rows[2]), false, &rows, (1, 11)), NotifiedIn::Shown);
    }

    /// Elsewhere (Archive, or search results over the Inbox), the place opens in the message's own account, not the
    /// merged one; a folder opens as itself, never as its account's heading.
    #[test]
    fn elsewhere_the_place_of_its_own_account_opens() {
        let rows = sidebar();
        assert_eq!(notified_in(Some(&rows[3]), false, &rows, (1, 11)), NotifiedIn::Row(rows[2].clone()));
        assert_eq!(notified_in(Some(&rows[0]), true, &rows, (1, 11)), NotifiedIn::Row(rows[2].clone()), "search results are not the Inbox");
        assert_eq!(notified_in(None, false, &rows, (0, 1)), NotifiedIn::Row(rows[1].clone()));
        assert_eq!(notified_in(Some(&rows[0]), false, &rows, (1, 15)), NotifiedIn::Row(rows[5].clone()));
    }

    /// A place no row lists opens the message alone beside the list.
    #[test]
    fn a_place_no_row_lists_opens_alone() {
        assert_eq!(notified_in(Some(&sidebar()[0]), false, &sidebar(), (1, 99)), NotifiedIn::Alone);
    }
}
