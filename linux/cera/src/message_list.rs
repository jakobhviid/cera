//! The messages of the inbox, every open account's merged, newest first: a list fed by the core's feed
//! (`cera_core::views::feed`), which wakes the window once when something changed and gives the changes by place, so
//! the list changes only what changed and keeps its scroll, focus and a screen reader's place.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::{Account, OpenAccount};
use cera_core::places::Kind;
use cera_core::views::feed::{Feed, FeedRow, Taken};
use cera_core::views::live::MergedView;
use gtk::{gio, glib};

use crate::mail_window::MailWindow;
use crate::tasks;

/// Rows asked for at a time: about two screens of a tall window.
const PAGE: usize = 50;

/// The list, and the feed that keeps it current; dropping it closes the feed.
pub struct MessageList {
    widget: gtk::Stack,
    _feed: Rc<std::cell::RefCell<Option<Feed>>>,
}

impl MessageList {
    pub fn new(window: &MailWindow, accounts: &[(Account, Arc<OpenAccount>)]) -> Self {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        // The account's name beside each row only when there is more than one (ARCHITECTURE.md, "Accounts").
        let names: Rc<Vec<Option<String>>> = Rc::new(if accounts.len() > 1 {
            accounts.iter().map(|(account, _)| Some(crate::model::shown_name(account))).collect()
        } else {
            vec![None; accounts.len()]
        });
        let list = gtk::ListView::builder()
            .model(&gtk::SingleSelection::builder().model(&store).autoselect(false).can_unselect(true).build())
            .factory(&factory(names))
            .build();
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label("Messages")]);
        let scrolled = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();

        let empty = adw::StatusPage::builder().icon_name("mail-unread-symbolic").title("No Messages").build();
        let widget = gtk::Stack::new();
        widget.add_named(&crate::mail_window::waiting("Loading…"), Some("loading"));
        widget.add_named(&scrolled, Some("list"));
        widget.add_named(&empty, Some("empty"));
        widget.set_visible_child_name("loading");

        let feed: Rc<std::cell::RefCell<Option<Feed>>> = Rc::default();
        let (woken, wakes) = async_channel::unbounded::<()>();
        let opened: Vec<Arc<OpenAccount>> = accounts.iter().map(|(_, open)| Arc::clone(open)).collect();
        let slot = Rc::clone(&feed);
        let window = window.clone();
        let shown = widget.clone();
        tasks::run(
            async move {
                let mut places = Vec::new();
                for account in &opened {
                    let inbox = account.places().await.map_err(|error| error.to_string())?;
                    let inbox = inbox.system.iter().find(|place| place.kind == Kind::Inbox).map(|place| place.id);
                    let inbox = inbox.ok_or("an account has no inbox")?;
                    places.push(account.open_place(inbox, PAGE).await.map_err(|error| error.to_string())?);
                }
                let wake = move || {
                    let _ = woken.try_send(());
                };
                Ok::<_, String>(Feed::new(MergedView::new(places), wake))
            },
            move |made| match made {
                Ok(made) => {
                    slot.replace(Some(made));
                    let feed = Rc::downgrade(&slot);
                    glib::spawn_future_local(async move {
                        while wakes.recv().await.is_ok() {
                            let Some(feed) = feed.upgrade() else { break };
                            let Some(taken) = feed.borrow().as_ref().map(Feed::take) else { break };
                            let complete = taken.complete;
                            for failed in &taken.failed {
                                window.toast(&format!("Some mail could not load: {}", failed.error));
                            }
                            apply(&store, taken);
                            shown.set_visible_child_name(match (store.n_items(), complete) {
                                (0, true) => "empty",
                                (0, false) => "loading",
                                _ => "list",
                            });
                            // A list shorter than a page asks for more until the inbox has no more to give.
                            if !complete
                                && (store.n_items() as usize) < PAGE
                                && let Some(feed) = feed.borrow().as_ref()
                            {
                                feed.more();
                            }
                        }
                    });
                }
                Err(problem) => {
                    shown.set_visible_child_name("empty");
                    window.toast(&format!("The inbox could not open: {problem}"));
                }
            },
        );
        let asks = Rc::downgrade(&feed);
        scrolled.connect_edge_reached(move |_, edge| {
            if edge == gtk::PositionType::Bottom
                && let Some(feed) = asks.upgrade()
                && let Some(feed) = feed.borrow().as_ref()
            {
                feed.more();
            }
        });
        Self { widget, _feed: feed }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.widget
    }
}

/// Changes the list as the feed says: removals by their old place, then insertions and changes by their new one.
fn apply(store: &gio::ListStore, taken: Taken) {
    let rows: HashMap<usize, FeedRow> = taken.rows.into_iter().collect();
    let mut removed = taken.changes.removed;
    removed.sort_unstable();
    for &at in removed.iter().rev() {
        store.remove(at as u32);
    }
    for at in &taken.changes.inserted {
        if let Some(row) = rows.get(at) {
            store.insert(*at as u32, &glib::BoxedAnyObject::new(row.clone()));
        }
    }
    for at in &taken.changes.changed {
        if let Some(row) = rows.get(at) {
            store.splice(*at as u32, 1, &[glib::BoxedAnyObject::new(row.clone())]);
        }
    }
    debug_assert_eq!(store.n_items() as usize, taken.count, "the list follows the feed");
}

/// The row: the sender and the time on one line, the subject under them; unread rows in bold.
fn factory(names: Rc<Vec<Option<String>>>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let from = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let account = gtk::Label::builder().visible(false).build();
        account.add_css_class("dim-label");
        account.add_css_class("caption");
        let time = gtk::Label::new(None);
        time.add_css_class("dim-label");
        time.add_css_class("numeric");
        let top = gtk::Box::builder().spacing(6).build();
        top.append(&from);
        top.append(&account);
        top.append(&time);
        let subject = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        row.append(&top);
        row.append(&subject);
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(object), Some(child)) = (item.item(), item.child()) else { return };
        let Ok(object) = object.downcast::<glib::BoxedAnyObject>() else { return };
        let Some(parts) = RowParts::of(&child) else { return };
        let feed = object.borrow::<FeedRow>();
        let row = &feed.row;
        // The name, as Proton's apps show it, with the address beside it for the pointer; the address alone when the
        // message names no one.
        let from = [row.from_name.as_str(), row.from.as_str()].into_iter().find(|text| !text.is_empty());
        parts.from.set_label(from.unwrap_or("(No Sender)"));
        parts.from.set_tooltip_text((!row.from_name.is_empty()).then_some(row.from.as_str()));
        parts.subject.set_label(if row.subject.is_empty() { "(No Subject)" } else { &row.subject });
        parts.time.set_label(&when(row.time));
        for label in [&parts.from, &parts.subject] {
            if row.unread {
                label.add_css_class("heading");
            } else {
                label.remove_css_class("heading");
            }
        }
        match names.get(feed.account).cloned().flatten() {
            Some(name) => {
                parts.account.set_label(&name);
                parts.account.set_visible(true);
            }
            None => parts.account.set_visible(false),
        }
        let unread = if row.unread { "Unread. " } else { "" };
        child.update_property(&[gtk::accessible::Property::Label(&format!(
            "{unread}From {}, {}, {}",
            parts.from.label(),
            parts.subject.label(),
            parts.time.label()
        ))]);
    });
    factory
}

/// The labels of a row, found again from its widget.
struct RowParts {
    from: gtk::Label,
    account: gtk::Label,
    time: gtk::Label,
    subject: gtk::Label,
}

impl RowParts {
    /// The row's labels, by their place: the top line's sender, account and time, then the subject.
    fn of(child: &gtk::Widget) -> Option<Self> {
        let top = child.first_child()?;
        let from = top.first_child()?;
        let account = from.next_sibling()?;
        let time = account.next_sibling()?;
        let subject = top.next_sibling()?;
        Some(Self {
            from: from.downcast().ok()?,
            account: account.downcast().ok()?,
            time: time.downcast().ok()?,
            subject: subject.downcast().ok()?,
        })
    }
}

/// A row's time: the hour today, the day this year, the date before.
fn when(seconds: u64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(seconds as i64) else { return String::new() };
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    let format = if time.ymd() == now.ymd() {
        "%H:%M"
    } else if time.year() == now.year() {
        "%e %b"
    } else {
        "%x"
    };
    time.format(format).map(|text| text.trim().to_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use cera_core::mail::MessageRow;
    use cera_core::views::diff::Changes;

    use super::*;

    fn row(id: u64, subject: &str) -> FeedRow {
        FeedRow { account: 0, row: MessageRow { id, from: "a@example.org".into(), from_name: "A".into(), subject: subject.into(), time: id, unread: false } }
    }

    fn subjects(store: &gio::ListStore) -> Vec<String> {
        (0..store.n_items())
            .map(|at| store.item(at).and_downcast::<glib::BoxedAnyObject>().expect("a row").borrow::<FeedRow>().row.subject.clone())
            .collect()
    }

    /// The feed's changes, applied as it gives them, turn the list into the feed's rows: removals by their old place,
    /// insertions and changes in place by their new one.
    #[test]
    fn the_list_follows_the_feed() {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let first = Taken {
            changes: Changes { inserted: vec![0, 1, 2], ..Changes::default() },
            rows: vec![(0, row(3, "c")), (1, row(2, "b")), (2, row(1, "a"))],
            count: 3,
            complete: true,
            failed: Vec::new(),
        };
        apply(&store, first);
        assert_eq!(subjects(&store), ["c", "b", "a"]);

        // "b" goes, "d" comes first, "a" is read: [d, c, a*].
        let next = Taken {
            changes: Changes { removed: vec![1], inserted: vec![0], changed: vec![2], ..Changes::default() },
            rows: vec![(0, row(4, "d")), (2, row(1, "a, read"))],
            count: 3,
            complete: true,
            failed: Vec::new(),
        };
        apply(&store, next);
        assert_eq!(subjects(&store), ["d", "c", "a, read"]);
    }
}
