//! Merging contacts in the Contacts window (DESIGN.md, "The Contacts window", Duplicates): Merge… for the contacts
//! selected (Ctrl+Shift+L, the row's menu, the page of several, Go To), Look for Duplicates… (the main menu, Go To, and
//! the "Possible duplicates" banner atop All Contacts, GNOME Contacts' link suggestions), each set of duplicates a row
//! with Merge, and Merge All. What is a duplicate and how a merge is made are the core's (`cera_core::contacts::
//! duplicates`, `OpenAccount::merge_contacts`, Proton's web app's rules): the first contact of a set, in the list's
//! order, is kept with what the others add, and the others are deleted. Within one account only, never across.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::contacts::{ContactRow, Merged, duplicates};
use cera_core::core::OpenAccount;
use gtk::glib;

use super::edit::{retry_helps, why};
use super::{ContactsWindow, Held};
use crate::model::label;
use crate::tasks;

/// One account's duplicates: the account, and each set's contacts (ID and name), the first the one kept.
#[derive(Clone)]
struct Found {
    user_id: String,
    whose: String,
    open: Arc<OpenAccount>,
    sets: Vec<Vec<(u64, String)>>,
}

/// How many sets of duplicates `held` has, read from the list the window holds: no request.
pub(super) fn count_duplicates(held: &[Held]) -> usize {
    held.iter().map(|held| duplicates(&held.rows).len()).sum()
}

/// What the banner atop All Contacts says for `count` sets.
pub(super) fn banner_words(count: usize) -> String {
    match count {
        1 => "Possible duplicates: two or more contacts may be one person".to_owned(),
        count => format!("Possible duplicates: {count} sets of contacts may each be one person"),
    }
}

/// A set's line under its name: the others, and what they share.
fn others_line(set: &[(u64, String)]) -> String {
    let others: Vec<&str> = set.iter().skip(1).map(|(_, name)| if name.trim().is_empty() { "a contact with no name" } else { name.as_str() }).collect();
    format!("With {}", others.join(", "))
}

fn name_of(rows: &[ContactRow], id: u64) -> String {
    rows.iter().find(|row| row.id == id).map(|row| if row.name.trim().is_empty() { row.emails.first().cloned().unwrap_or_default() } else { row.name.clone() }).unwrap_or_default()
}

/// What follows a merge: the IDs of the contacts kept.
type AfterMerge = Rc<dyn Fn(&[u64])>;

impl ContactsWindow {
    /// The banner atop the list, shown on All Contacts with nothing searched when the accounts have duplicates.
    pub(super) fn update_duplicates_banner(&self) {
        let inner = self.inner();
        let count = count_duplicates(&inner.held.borrow());
        let all = matches!(*inner.filter.borrow(), super::Filter::All) && inner.search.text().is_empty();
        if count > 0 {
            inner.duplicates_banner.set_title(&banner_words(count));
        }
        inner.duplicates_banner.set_revealed(count > 0 && all && !self.is_editing());
    }

    /// Merge…: asks, then merges the contacts selected (two or more of one account) into the first in the list.
    pub(super) fn merge_chosen(&self) {
        let inner = self.inner();
        if self.is_editing() || !self.grouping().mergeable {
            return;
        }
        let entries = self.entries_chosen();
        let Some(first) = entries.first() else { return };
        let Some(open) = self.open_of(&first.user_id) else { return };
        let style = inner.style.get();
        let kept = first.title(style);
        let dialog = adw::AlertDialog::new(
            Some(&format!("Merge {} Contacts?", entries.len())),
            Some(&format!(
                "“{kept}” keeps its name and gets every address, number, note and group of the others, which are then deleted. This cannot be undone."
            )),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("merge", "_Merge")]);
        dialog.set_response_appearance("merge", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("merge"));
        dialog.set_close_response("cancel");
        let (this, user_id) = (self.clone(), first.user_id.clone());
        let set: Vec<u64> = entries.iter().map(|entry| entry.id).collect();
        dialog.connect_response(Some("merge"), move |_, _| this.merge(Arc::clone(&open), user_id.clone(), vec![set.clone()], Rc::new(|_| {})));
        dialog.present(Some(&inner.window));
    }

    /// Merges `sets` of the account `user_id`, then says what was done, shows the contact kept when one set was merged,
    /// and tells `after` which sets were merged (by their first contact).
    fn merge(&self, open: Arc<OpenAccount>, user_id: String, sets: Vec<Vec<u64>>, after: AfterMerge) {
        let names: Vec<String> = {
            let held = self.inner().held.borrow();
            let rows = held.iter().find(|held| held.account.user_id == user_id).map(|held| held.rows.clone()).unwrap_or_default();
            sets.iter().map(|set| name_of(&rows, set[0])).collect()
        };
        let (this, asked) = (self.clone(), sets.clone());
        let work = Arc::clone(&open);
        tasks::run(async move { work.merge_contacts(&asked).await }, move |done: Result<Merged, _>| match done {
            Ok(merged) => {
                let kept = merged.kept.clone();
                match (merged.kept.len(), merged.failed.first()) {
                    (0, Some((name, why))) => this.toast(&format!("“{name}” could not be merged: {why}")),
                    (1, None) => this.toast(&format!("Merged into “{}”", names.first().cloned().unwrap_or_default())),
                    (count, None) => this.toast(&format!("{count} sets of contacts merged")),
                    (count, Some((name, why))) => this.toast(&format!("{count} sets merged; “{name}” could not be: {why}")),
                }
                after(&kept);
                this.read();
                if let [one] = kept.as_slice() {
                    this.show_key(&format!("{user_id}/{one}"));
                }
            }
            Err(error) => {
                let said = format!("The contacts could not be merged: {}", why(&error));
                if retry_helps(&error) {
                    let again = this.clone();
                    this.toast_retry(&said, move || again.merge(Arc::clone(&open), user_id.clone(), sets.clone(), Rc::clone(&after)));
                } else {
                    this.toast(&said);
                }
            }
        });
    }

    /// Look for Duplicates…: every account's sets of duplicates, found in the list the window holds (no request), each
    /// a row with Merge; Merge All merges them all.
    pub(super) fn look_for_duplicates(&self) {
        let inner = self.inner();
        if self.is_editing() {
            return;
        }
        let several = inner.held.borrow().len() > 1;
        let found: Vec<Found> = inner
            .held
            .borrow()
            .iter()
            .map(|held| Found {
                user_id: held.account.user_id.clone(),
                whose: label(&held.account),
                open: Arc::clone(&held.open),
                sets: duplicates(&held.rows).into_iter().map(|set| set.into_iter().map(|id| (id, name_of(&held.rows, id))).collect()).collect(),
            })
            .filter(|found| !found.sets.is_empty())
            .collect();
        let dialog = adw::Dialog::builder().title("Duplicates").content_width(480).content_height(520).build();
        let header = adw::HeaderBar::new();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        if found.is_empty() {
            let page = crate::states::page("system-users-symbolic", "No Duplicates", Some("No two contacts of an account share a name or an address."));
            toolbar.set_content(Some(&page));
            dialog.set_child(Some(&toolbar));
            dialog.present(Some(&inner.window));
            return;
        }
        let page = adw::PreferencesPage::new();
        page.set_description("Each set becomes its first contact, with the others' addresses, numbers, notes and groups added; the others are then deleted. Contacts of different accounts are never merged.");
        let all = gtk::Button::builder().label("Merge All").css_classes(["suggested-action"]).build();
        header.pack_end(&all);
        let groups: Rc<std::cell::RefCell<Vec<(adw::PreferencesGroup, usize)>>> = Rc::default();
        for found in &found {
            let group = adw::PreferencesGroup::new();
            if several {
                group.set_title(&glib::markup_escape_text(&found.whose));
            }
            for set in &found.sets {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&set[0].1).as_str())
                    .subtitle(glib::markup_escape_text(&others_line(set)).as_str())
                    .activatable(true)
                    .build();
                let merge = gtk::Button::builder().label("Merge").valign(gtk::Align::Center).build();
                row.add_suffix(&merge);
                row.set_activatable_widget(Some(&merge));
                let (this, open, user_id, ids) = (self.clone(), Arc::clone(&found.open), found.user_id.clone(), set.iter().map(|(id, _)| *id).collect::<Vec<u64>>());
                let (weak_row, weak_group, groups_kept, weak_dialog) = (row.downgrade(), group.downgrade(), Rc::clone(&groups), dialog.downgrade());
                merge.connect_clicked(move |button| {
                    button.set_sensitive(false);
                    let (weak_row, weak_group, groups_kept, weak_dialog) = (weak_row.clone(), weak_group.clone(), Rc::clone(&groups_kept), weak_dialog.clone());
                    this.merge(
                        Arc::clone(&open),
                        user_id.clone(),
                        vec![ids.clone()],
                        Rc::new(move |kept| {
                            if kept.is_empty() {
                                return;
                            }
                            // The set merged leaves the list; with none left, the dialog closes.
                            if let (Some(row), Some(group)) = (weak_row.upgrade(), weak_group.upgrade()) {
                                group.remove(&row);
                                let mut left = groups_kept.borrow_mut();
                                if let Some(entry) = left.iter_mut().find(|(kept, _)| *kept == group) {
                                    entry.1 = entry.1.saturating_sub(1);
                                }
                                if left.iter().all(|(_, count)| *count == 0)
                                    && let Some(dialog) = weak_dialog.upgrade()
                                {
                                    dialog.close();
                                }
                            }
                        }),
                    );
                });
                group.add(&row);
            }
            groups.borrow_mut().push((group.clone(), found.sets.len()));
            page.add(&group);
        }
        {
            let (this, weak) = (self.clone(), dialog.downgrade());
            all.connect_clicked(move |_| {
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
                for found in &found {
                    let sets = found.sets.iter().map(|set| set.iter().map(|(id, _)| *id).collect()).collect();
                    this.merge(Arc::clone(&found.open), found.user_id.clone(), sets, Rc::new(|_| {}));
                }
            });
        }
        toolbar.set_content(Some(&page));
        dialog.set_child(Some(&toolbar));
        dialog.present(Some(&inner.window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_and_a_sets_line_say_it_in_words() {
        assert_eq!(banner_words(1), "Possible duplicates: two or more contacts may be one person");
        assert_eq!(banner_words(3), "Possible duplicates: 3 sets of contacts may each be one person");
        let set = [(1, "Anna Berg".to_owned()), (2, "Anna B.".to_owned()), (3, String::new())];
        assert_eq!(others_line(&set), "With Anna B., a contact with no name");
    }
}
