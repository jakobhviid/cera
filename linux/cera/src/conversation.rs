//! The conversation pane (DESIGN.md, "The conversation"): a conversation's messages newest first (oldest first with
//! Preferences' Show Newest Message at the Top off), the newest and every unread one open, the read ones folded to
//! their sender and date until clicked; each open message with its head, its notices (at most three, Proton's verdict
//! first) and its body. Opening an unread conversation marks it read at Proton, as Proton's apps do, when Preferences'
//! Mark Messages as Read says: as it opens, once shown for two seconds, or never by opening it. A message in
//! single-message mode is shown the same way, alone.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::actions::Act;
use cera_core::bodies::{Notice, Opened, Showing};
use cera_core::core::OpenAccount;
use cera_core::mail::{MailError, MessageRow};
use cera_core::threads::{self, Stored, Update};
use gtk::glib;

use crate::body_view::BodyView;
use crate::mail_window::MailWindow;
use crate::tasks;

/// The bodies made for a conversation, by message, so a text size change reaches those already shown and a message
/// gone takes its body with it.
type Bodies = Rc<RefCell<Vec<(u64, BodyView)>>>;

/// The pane's content; dropping it lets its views go, and ends its watch of the store.
pub struct ConversationView {
    widget: gtk::Stack,
    /// The messages' column, where an inline reply goes at the top.
    column: gtk::Box,
    /// The messages' local IDs, newest first, once read: what Reply answers.
    messages: Rc<RefCell<Vec<u64>>>,
    /// Every body made for this conversation.
    bodies: Bodies,
    /// The newest message is at the top, so an inline reply goes there; oldest first, at the foot.
    newest_first: bool,
    /// The conversation is gone from Proton: the pane says so, and the window leaves it be.
    gone: Rc<Cell<bool>>,
    /// Set when the view is dropped, so a read that was under way changes nothing.
    closed: Rc<Cell<bool>>,
    /// The task that watches the store for this conversation.
    watching: tokio::task::AbortHandle,
    pane: Rc<RefCell<Pane>>,
}

impl Drop for ConversationView {
    fn drop(&mut self) {
        self.closed.set(true);
        self.watching.abort();
    }
}

/// What the pane has of the thread, kept to change it in place when the store changes.
struct Pane {
    window: MailWindow,
    account: Arc<OpenAccount>,
    account_name: Option<String>,
    stack: gtk::Stack,
    column: gtk::Box,
    viewport: gtk::Viewport,
    banner: adw::Banner,
    bodies: Bodies,
    messages: Rc<RefCell<Vec<u64>>>,
    gone: Rc<Cell<bool>>,
    showing: Showing,
    newest_first: bool,
    /// A conversation, or one message in single-message mode.
    conversation: bool,
    /// The messages' cards in the column's order, each with the row it shows.
    cards: Vec<Card>,
    /// The first reading is done: what follows the store may change the cards.
    ready: bool,
}

/// One message's card, and the parts of it that change in place.
struct Card {
    row: MessageRow,
    widget: gtk::Widget,
    marks: Marks,
}

/// The marks in a message's head: a dot while it is unread, a star while it is starred.
#[derive(Clone)]
struct Marks {
    unread: gtk::Image,
    starred: gtk::Image,
}

impl Marks {
    fn new(row: &MessageRow) -> Self {
        let unread = gtk::Image::from_icon_name("media-record-symbolic");
        unread.add_css_class("accent");
        unread.set_tooltip_text(Some("Unread"));
        unread.update_property(&[gtk::accessible::Property::Label("Unread")]);
        let starred = gtk::Image::from_icon_name("starred-symbolic");
        starred.set_tooltip_text(Some("Starred"));
        starred.update_property(&[gtk::accessible::Property::Label("Starred")]);
        let marks = Self { unread, starred };
        marks.set(row);
        marks
    }

    fn set(&self, row: &MessageRow) {
        self.unread.set_visible(row.unread);
        self.starred.set_visible(row.starred);
    }
}

/// What the pane was opened on: a row of a place's list, and where it came from.
#[derive(Clone)]
pub struct Opening {
    pub account: Arc<OpenAccount>,
    /// The place the row was listed in, for marking a conversation read as shown there.
    pub place: u64,
    pub row: MessageRow,
    /// The account's name, when more than one account is open.
    pub account_name: Option<String>,
}

impl ConversationView {
    pub fn new(window: &MailWindow, opening: Opening, skip_read: bool) -> Self {
        let widget = gtk::Stack::new();
        widget.add_named(&crate::mail_window::waiting("Loading…"), Some("loading"));
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        let clamp = adw::Clamp::builder().maximum_size(900).tightening_threshold(700).child(&column).build();
        // A click into a body gives the web view focus; the view stays where the person put it rather than jumping
        // to show the focused body.
        let viewport = gtk::Viewport::builder().child(&clamp).scroll_to_focus(false).build();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&viewport)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        // A conversation deleted elsewhere keeps what was read, with this above it and the way back to the list.
        let banner = adw::Banner::builder().button_label("Back to the List").revealed(false).build();
        {
            let window = window.clone();
            banner.connect_button_clicked(move |_| window.back_to_list());
        }
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        page.append(&banner);
        page.append(&scrolled);
        widget.add_named(&page, Some("messages"));
        // The empty column at once; the spinner only if the messages have not come after a moment, so a conversation
        // the store answers at once never flashes it (DESIGN.md, "The conversation").
        widget.set_visible_child_name("messages");
        let answered = Rc::new(Cell::new(false));
        crate::mail_window::spinner_unless_answered(&widget, &answered);

        let bodies: Bodies = Rc::default();
        let messages: Rc<RefCell<Vec<u64>>> = Rc::default();
        // A body re-wraps when the column's width changes, so it is measured again.
        {
            let bodies = Rc::clone(&bodies);
            scrolled.hadjustment().connect_page_size_notify(move |_| {
                for (_, body) in bodies.borrow().iter() {
                    body.measure();
                }
            });
        }

        let Opening { account, place, row, account_name } = opening;
        let preferences = crate::settings::get();
        let newest_first = preferences.newest_first;
        // The bodies keep their own light colours in the dark style where Preferences say so.
        let showing = Showing { light: !preferences.dark_backgrounds, ..Showing::default() };
        let conversation = row.conversation;
        let id = row.id;
        let unread = row.unread;
        let alone = row.clone();
        let gone: Rc<Cell<bool>> = Rc::default();
        let closed: Rc<Cell<bool>> = Rc::default();
        let pane = Rc::new(RefCell::new(Pane {
            window: window.clone(),
            account: Arc::clone(&account),
            account_name,
            stack: widget.clone(),
            column: column.clone(),
            viewport: viewport.clone(),
            banner,
            bodies: Rc::clone(&bodies),
            messages: Rc::clone(&messages),
            gone: Rc::clone(&gone),
            showing,
            newest_first,
            conversation,
            cards: Vec::new(),
            ready: false,
        }));

        // The store's rings, from before the first reading, so a change that comes while it is made is not missed;
        // each is a read of the store, never a request to Proton (`OpenAccount::watch_threads`).
        let (ring, rings) = async_channel::unbounded::<()>();
        let watching = {
            let (account, ring) = (Arc::clone(&account), ring.clone());
            tasks::runtime()
                .spawn(async move {
                    let Ok(mut watch) = account.watch_threads().await else { return };
                    while watch.next().await {
                        if ring.send(()).await.is_err() {
                            break;
                        }
                    }
                })
                .abort_handle()
        };
        follow(&pane, rings, id, &closed);

        let (shown, window) = (widget.clone(), window.clone());
        let loading = Arc::clone(&account);
        let first = Rc::clone(&pane);
        let closed_after = Rc::clone(&closed);
        tasks::run(
            async move { if conversation { loading.thread(id).await } else { Ok(vec![alone]) } },
            move |messages| match messages {
                Ok(mut messages) if !messages.is_empty() => {
                    answered.set(true);
                    // Proton gives them oldest first.
                    if newest_first {
                        messages.reverse();
                    }
                    // A reply is to a message, never to a draft; and a draft being written inline is shown there alone.
                    let mut ids: Vec<u64> = messages.iter().filter(|message| !message.draft).map(|message| message.id).collect();
                    let writing = window.reply_drafts();
                    messages.retain(|message| !writing.contains(&message.id));
                    let newest = if newest_first { 0 } else { messages.len().saturating_sub(1) };
                    // Oldest first, the view goes to the first unread (or the newest) at the foot; newest first, the
                    // unread ones are at the top already, and the view starts there.
                    let target = (!newest_first).then(|| messages.iter().position(|message| message.unread).unwrap_or(newest));
                    if !newest_first {
                        ids.reverse();
                    }
                    first.borrow().messages.replace(ids);
                    let mut target_card = None;
                    let made: Vec<Card> = messages
                        .into_iter()
                        .enumerate()
                        .map(|(at, message)| {
                            let open = at == newest || message.unread;
                            let card = {
                                let pane = first.borrow();
                                card(&pane.window, &pane.account, message, open, pane.account_name.clone(), &pane.bodies, pane.showing)
                            };
                            if Some(at) == target {
                                target_card = Some(card.widget.clone());
                            }
                            card
                        })
                        .collect();
                    {
                        let mut pane = first.borrow_mut();
                        for card in &made {
                            pane.column.append(&card.widget);
                        }
                        pane.cards = made;
                        pane.ready = true;
                    }
                    shown.set_visible_child_name("messages");
                    if let Some(card) = target_card {
                        scroll_to(&first.borrow().viewport, &card);
                    }
                    if unread && !skip_read && let Some(delay) = preferences.mark_read.delay() {
                        mark_read(&window, &shown, account, place, id, conversation, delay);
                    }
                    // What changed in the store since it was read.
                    let _ = ring.try_send(());
                }
                Ok(_) | Err(MailError::Gone) => {
                    answered.set(true);
                    first.borrow_mut().ready = true;
                    say_gone(&first);
                }
                Err(error) => {
                    answered.set(true);
                    let (window, account) = {
                        let pane = first.borrow();
                        (pane.window.clone(), Arc::clone(&pane.account))
                    };
                    let page = failed_page(&window, &account, &error, &closed_after);
                    shown.add_named(&page, Some("failed"));
                    shown.set_visible_child_name("failed");
                }
            },
        );
        Self { widget, column, messages, bodies, newest_first, gone, closed, watching, pane }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.widget
    }

    /// The messages' local IDs, newest first; empty until read.
    pub fn messages(&self) -> Vec<u64> {
        self.messages.borrow().clone()
    }

    /// Whether the pane says its conversation was deleted elsewhere.
    pub fn is_gone(&self) -> bool {
        self.gone.get()
    }

    /// Says that the conversation was deleted elsewhere, for a window that found it out before the pane did.
    pub fn say_gone(&self) {
        say_gone(&self.pane);
    }

    /// Applies a new text size to every body already made, without opening the conversation again.
    pub fn set_message_zoom(&self, percentage: i32) {
        for (_, body) in self.bodies.borrow().iter() {
            body.set_person_zoom(percentage);
        }
    }

    /// Puts an inline reply above the newest message (DESIGN.md, "The conversation"): at the top, or at the foot when
    /// the conversation reads oldest first.
    pub fn put_reply(&self, reply: &gtk::Widget) {
        if reply.parent().is_some_and(|parent| parent == *self.column.upcast_ref::<gtk::Widget>()) {
            return;
        }
        if let Some(parent) = reply.parent() {
            match parent.downcast::<gtk::Box>() {
                Ok(holder) => holder.remove(reply),
                Err(_) => reply.unparent(),
            }
        }
        if self.newest_first {
            self.column.prepend(reply);
        } else {
            self.column.append(reply);
        }
    }
}

/// Follows the store for the pane: each ring reads the thread from the store (no request to Proton) and changes the
/// pane in place, so nothing is read again that is shown already, and an inline reply, the focus and the scroll stay.
fn follow(pane: &Rc<RefCell<Pane>>, rings: async_channel::Receiver<()>, id: u64, closed: &Rc<Cell<bool>>) {
    let (pane, closed) = (Rc::clone(pane), Rc::clone(closed));
    glib::spawn_future_local(async move {
        while rings.recv().await.is_ok() {
            // Changes in a burst make one reading.
            while rings.try_recv().is_ok() {}
            if closed.get() {
                break;
            }
            let (account, conversation) = {
                let pane = pane.borrow();
                (Arc::clone(&pane.account), pane.conversation)
            };
            let read = tasks::runtime().spawn(async move { account.stored_thread(id, conversation).await });
            let Ok(read) = read.await else { break };
            if closed.get() {
                break;
            }
            // A read of the store that failed is tried again at the next ring.
            if let Ok(stored) = read {
                apply(&pane, stored);
            }
        }
    });
}

/// Changes the pane to what the store has: messages that arrived are added at the newest end, folded, a message
/// gone from the conversation loses its card, and a changed flag changes its mark. Nothing else is touched, so an
/// open body, an inline reply being typed, the focus and the scroll stay as they are.
fn apply(pane: &Rc<RefCell<Pane>>, stored: Stored) {
    let rows = match stored {
        Stored::Gone => return say_gone(pane),
        // A conversation the store has no message of yet: nothing to change.
        Stored::Messages(rows) if rows.is_empty() => return,
        Stored::Messages(rows) => rows,
    };
    let (window, shown) = {
        let pane = pane.borrow();
        if !pane.ready || pane.cards.is_empty() {
            return;
        }
        (pane.window.clone(), pane.cards.iter().map(|card| card.row.clone()).collect::<Vec<_>>())
    };
    let update = threads::update(&shown, &rows, &window.reply_drafts());
    let recovered = pane.borrow().gone.replace(false);
    if recovered {
        pane.borrow().banner.set_revealed(false);
    }
    if update.is_empty() {
        return;
    }
    let mut pane = pane.borrow_mut();
    let (window, account, name, bodies, showing) =
        (pane.window.clone(), Arc::clone(&pane.account), pane.account_name.clone(), Rc::clone(&pane.bodies), pane.showing);
    let removed = update.removed.clone();
    let Pane { column, viewport, cards, newest_first, messages, .. } = &mut *pane;
    change(column, viewport, cards, *newest_first, update, |row| card(&window, &account, row, false, name.clone(), &bodies, showing));
    bodies.borrow_mut().retain(|(body, _)| !removed.contains(body));
    let mut ids: Vec<u64> = cards.iter().filter(|card| !card.row.draft).map(|card| card.row.id).collect();
    if !*newest_first {
        ids.reverse();
    }
    messages.replace(ids);
}

/// Changes the cards in `column` as `update` says, and nothing else in it: a card gone is taken out, a card whose row
/// changed gets its marks, and a message that arrived gets the card `make` builds for it, at the newest end. The cards
/// that stay are the same widgets, so an open body, the focus and an inline reply in the column are not touched.
fn change(
    column: &gtk::Box,
    viewport: &gtk::Viewport,
    cards: &mut Vec<Card>,
    newest_first: bool,
    update: Update,
    mut make: impl FnMut(MessageRow) -> Card,
) {
    for id in &update.removed {
        if let Some(at) = cards.iter().position(|card| card.row.id == *id) {
            let gone = cards.remove(at);
            column.remove(&gone.widget);
        }
    }
    for row in &update.changed {
        if let Some(card) = cards.iter_mut().find(|card| card.row.id == row.id) {
            card.marks.set(row);
            card.row = row.clone();
        }
    }
    for row in update.added {
        let made = make(row);
        arrive(column, viewport, cards, newest_first, &made.widget);
        let at = if newest_first { 0 } else { cards.len() };
        cards.insert(at, made);
    }
}

/// Puts a message that arrived at the newest end, whatever else the column holds (an inline reply is at that end too),
/// and lights it for a moment. Where the view is not at the top, it keeps what the person reads where it is as the
/// card is put above it.
fn arrive(column: &gtk::Box, viewport: &gtk::Viewport, cards: &[Card], newest_first: bool, widget: &gtk::Widget) {
    let neighbour = if newest_first { cards.first() } else { cards.last() };
    let adjustment = viewport.vadjustment();
    match neighbour {
        None => column.append(widget),
        Some(first) if newest_first => {
            column.insert_child_after(widget, first.widget.prev_sibling().as_ref());
            if let Some(adjustment) = adjustment.filter(|adjustment| adjustment.value() > 1.0) {
                let before = adjustment.upper();
                let handler: Rc<Cell<Option<glib::SignalHandlerId>>> = Rc::default();
                let held = Rc::clone(&handler);
                let id = adjustment.connect_upper_notify(move |adjustment| {
                    let added = adjustment.upper() - before;
                    if added > 0.0 {
                        adjustment.set_value(adjustment.value() + added);
                        if let Some(id) = held.take() {
                            adjustment.disconnect(id);
                        }
                    }
                });
                handler.set(Some(id));
            }
        }
        Some(last) => column.insert_child_after(widget, Some(&last.widget)),
    }
    widget.add_css_class("cera-arrived");
    let lit = widget.downgrade();
    glib::timeout_add_local_once(std::time::Duration::from_millis(2500), move || {
        if let Some(widget) = lit.upgrade() {
            widget.remove_css_class("cera-arrived");
        }
    });
}

/// The conversation was deleted elsewhere (or never was there): the words, and the way back to the list. A pane that
/// was reading keeps its messages and an inline reply being typed, under a banner; one with none shows a page.
fn say_gone(pane: &Rc<RefCell<Pane>>) {
    let pane = pane.borrow();
    if !pane.ready {
        return;
    }
    pane.gone.set(true);
    if pane.cards.is_empty() {
        let (title, description) = if pane.conversation {
            ("This Conversation Was Deleted", "It was deleted at Proton, or from another device.")
        } else {
            ("This Message Was Deleted", "It was deleted at Proton, or from another device.")
        };
        let button = gtk::Button::builder().label("Back to the List").halign(gtk::Align::Center).build();
        button.add_css_class("pill");
        let window = pane.window.clone();
        button.connect_clicked(move |_| window.back_to_list());
        let page = adw::StatusPage::builder()
            .icon_name("user-trash-symbolic")
            .title(title)
            .description(description)
            .child(&button)
            .build();
        if let Some(old) = pane.stack.child_by_name("gone") {
            pane.stack.remove(&old);
        }
        pane.stack.add_named(&page, Some("gone"));
        pane.stack.set_visible_child_name("gone");
    } else {
        pane.banner.set_title(if pane.conversation {
            "This conversation was deleted at Proton, or from another device. What shows is what was here."
        } else {
            "This message was deleted at Proton, or from another device. What shows is what was here."
        });
        pane.banner.set_revealed(true);
    }
}

/// Puts the card's top at the top of the view once the column has its heights, and again when the bodies above it
/// have measured, unless the person has scrolled in between. A card taller than the view is read from its head.
fn scroll_to(viewport: &gtk::Viewport, card: &gtk::Widget) {
    let placed: Rc<Cell<Option<f64>>> = Rc::default();
    for delay in [0, 600] {
        let (viewport, card, placed) = (viewport.downgrade(), card.downgrade(), Rc::clone(&placed));
        glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
            let (Some(viewport), Some(card)) = (viewport.upgrade(), card.upgrade()) else { return };
            let (Some(adjustment), Some(child)) = (viewport.vadjustment(), viewport.child()) else { return };
            if placed.get().is_some_and(|value| (adjustment.value() - value).abs() > 1.0) {
                return;
            }
            let Some(top) = card.compute_point(&child, &gtk::graphene::Point::zero()) else { return };
            let value = (f64::from(top.y()) - 12.0).clamp(0.0, (adjustment.upper() - adjustment.page_size()).max(0.0));
            adjustment.set_value(value);
            placed.set(Some(adjustment.value()));
        });
    }
}

/// Marks the conversation (or message) read at Proton after `delay`, if it still shows then: one passed over on the
/// way to another stays unread.
fn mark_read(window: &MailWindow, shown: &gtk::Stack, account: Arc<OpenAccount>, place: u64, id: u64, conversation: bool, delay: std::time::Duration) {
    if !delay.is_zero() {
        let (window, shown) = (window.clone(), shown.downgrade());
        glib::timeout_add_local_once(delay, move || {
            if let Some(shown) = shown.upgrade().filter(|shown| shown.is_mapped()) {
                mark_read(&window, &shown, account, place, id, conversation, std::time::Duration::ZERO);
            }
        });
        return;
    }
    let window = window.clone();
    tasks::run(
        async move {
            if conversation {
                account.act_on_threads(Act::Read, place, &[id]).await.map(drop)
            } else {
                account.act(Act::Read, &[id]).await.map(drop)
            }
        },
        move |marked| {
            if let Err(error) = marked {
                window.toast(&format!("Could not mark as read: {error}"));
            }
        },
    );
}

/// One message: its head, and when open its notices and body; a click on the head opens or folds it.
fn card(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    message: MessageRow,
    open: bool,
    account_name: Option<String>,
    bodies: &Bodies,
    showing: Showing,
) -> Card {
    let row = message.clone();
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    card.add_css_class("card");
    card.add_css_class("cera-message");
    // A lookalike's warning (DESIGN.md, "Sender pictures", rule 3), under the head whether the message is open or not.
    let warning = gtk::Box::builder().spacing(6).margin_start(12).margin_end(12).margin_bottom(12).visible(false).build();
    warning.add_css_class("warning");
    warning.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    let warning_text = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build();
    warning.append(&warning_text);
    let told = warning.clone();
    let marks = Marks::new(&message);
    let head = head(window, account, &message, account_name, &marks, move |shown| {
        if let Some(found) = &shown.lookalike {
            warning_text.set_label(&crate::pictures::lookalike_words(found));
            told.set_visible(true);
        }
    });
    card.append(&head);
    card.append(&warning);
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
    card.append(&body);

    let loaded = Rc::new(Cell::new(false));
    let toggle = {
        let (window, account, body, bodies, loaded) =
            (window.clone(), Arc::clone(account), body.clone(), Rc::clone(bodies), Rc::clone(&loaded));
        let id = message.id;
        move || {
            let opening = !body.is_visible();
            body.set_visible(opening);
            if opening && !loaded.get() {
                loaded.set(true);
                let view = BodyView::new(window.window(), Arc::clone(&account), id);
                bodies.borrow_mut().push((id, view.clone()));
                load(&window, &account, id, &body, view, showing);
            }
        }
    };
    let click = gtk::GestureClick::new();
    let toggling = toggle.clone();
    click.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        toggling();
    });
    head.add_controller(click);
    head.set_focusable(true);
    let key = gtk::EventControllerKey::new();
    let keyed = toggle.clone();
    key.connect_key_pressed(move |_, key, _, _| {
        if matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter | gtk::gdk::Key::space) {
            keyed();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    head.add_controller(key);
    if open {
        toggle();
    }
    Card { row, widget: card.upcast(), marks }
}

/// The head: the sender's picture, the sender by name with the address dim, who it went to, and when. The sender and
/// each recipient open the person popover (`person_popover`); `told` hears what the picture says, for the lookalike's
/// warning.
fn head(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    message: &MessageRow,
    account_name: Option<String>,
    marks: &Marks,
    told: impl Fn(&crate::pictures::Shown) + 'static,
) -> gtk::Widget {
    let name = if message.from_name.is_empty() { &message.from } else { &message.from_name };
    let avatar = crate::pictures::avatar(40);
    avatar.set_valign(gtk::Align::Start);
    crate::pictures::show(&avatar, account, message, name, told);
    let sender = gtk::Label::builder().label(name.as_str()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    sender.add_css_class("heading");
    let address = gtk::Label::builder()
        .label(message.from.as_str())
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .visible(!message.from_name.is_empty())
        .build();
    address.add_css_class("dimmed");
    let first = gtk::Box::builder().spacing(6).build();
    first.append(&sender);
    first.append(&address);
    let sender_button = crate::person_popover::button(window, account, account_name.as_deref(), &message.from_name, &message.from, &first);
    sender_button.set_halign(gtk::Align::Start);
    let to = gtk::Label::builder()
        .label(if message.to.is_empty() { String::new() } else { format!("to {}", message.to) })
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .visible(!message.to.is_empty())
        .build();
    to.add_css_class("dimmed");
    to.add_css_class("caption");
    // The line of who it went to holds the names until the store has said whose address each is (a read of the store,
    // asking Proton nothing); then each name is a button of its own.
    let recipients = gtk::Box::builder().build();
    recipients.append(&to);
    {
        let (window, account, account_name, recipients, id) =
            (window.clone(), Arc::clone(account), account_name.clone(), recipients.clone(), message.id);
        let asked = Arc::clone(&account);
        tasks::run(async move { asked.message_recipients(id).await }, move |people| {
            if let Ok(people) = people
                && !people.is_empty()
            {
                fill_recipients(&window, &account, account_name.as_deref(), &recipients, &people);
            }
        });
    }
    let who = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    who.append(&sender_button);
    who.append(&recipients);
    let line = gtk::Box::builder().spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    line.append(&avatar);
    line.append(&who);
    if let Some(name) = account_name {
        let account = gtk::Label::new(Some(&name));
        account.add_css_class("dimmed");
        account.add_css_class("caption");
        line.append(&account);
    }
    // The marks sit before the date: a dot while unread, a star while starred, each changing in place.
    let flags = gtk::Box::builder().spacing(6).valign(gtk::Align::Start).build();
    flags.append(&marks.unread);
    flags.append(&marks.starred);
    line.append(&flags);
    let when = gtk::Label::new(Some(&when(message.time)));
    when.add_css_class("dimmed");
    when.add_css_class("numeric");
    when.set_valign(gtk::Align::Start);
    line.append(&when);
    line.update_property(&[gtk::accessible::Property::Label(&format!("From {name}, {}", when.label()))]);
    line.upcast()
}

/// How many recipients a head names before "and N more".
const RECIPIENTS_SHOWN: usize = 3;

/// One recipient's name (their address when the message gives none) as a button opening their popover, a comma after it
/// unless it is the last.
fn recipient_button(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    account_name: Option<&str>,
    person: &cera_core::mail::MessagePerson,
    last: bool,
) -> gtk::Button {
    let shown = if person.name.is_empty() { &person.address } else { &person.name };
    let label = gtk::Label::builder()
        .label(if last { shown.clone() } else { format!("{shown},") })
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(36)
        .build();
    label.add_css_class("dimmed");
    label.add_css_class("caption");
    let button = crate::person_popover::button(window, account, account_name, &person.name, &person.address, &label);
    button.add_css_class("compact");
    button
}

/// "to Anna Berg, Bob and 4 more": each name a button opening that person's popover, the rest behind "and N more".
fn fill_recipients(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    account_name: Option<&str>,
    line: &gtk::Box,
    people: &[cera_core::mail::MessagePerson],
) {
    while let Some(child) = line.first_child() {
        line.remove(&child);
    }
    let dim = |text: &str| {
        let label = gtk::Label::new(Some(text));
        label.add_css_class("dimmed");
        label.add_css_class("caption");
        label
    };
    let wrap = gtk::Box::builder().hexpand(true).build();
    wrap.append(&dim("to "));
    let last = people.len().min(RECIPIENTS_SHOWN) - 1;
    for (at, person) in people.iter().take(RECIPIENTS_SHOWN).enumerate() {
        wrap.append(&recipient_button(window, account, account_name, person, at == last && people.len() <= RECIPIENTS_SHOWN));
    }
    if people.len() > RECIPIENTS_SHOWN {
        let more = gtk::Button::builder().label(format!("and {} more", people.len() - RECIPIENTS_SHOWN)).css_classes(["flat", "caption", "dimmed"]).build();
        let (window, account, account_name, wrap_all, rest) =
            (window.clone(), Arc::clone(account), account_name.map(str::to_owned), wrap.clone(), people.to_vec());
        more.connect_clicked(move |more| {
            wrap_all.remove(more);
            let mut buttons = rest.iter().skip(RECIPIENTS_SHOWN).peekable();
            while let Some(person) = buttons.next() {
                wrap_all.append(&recipient_button(&window, &account, account_name.as_deref(), person, buttons.peek().is_none()));
            }
        });
        wrap.append(&more);
    }
    line.append(&wrap);
}

/// Whether trying again as it is may help: Proton out of reach, busy or slowing Cera down, or Cera's request guard
/// having stopped the kind for a while.
fn retry_helps(error: &MailError) -> bool {
    cera_core::calendar::out_of_reach(error)
}

/// Why a conversation or a body did not open, in words (never the SDK's own "No connection" or an ID).
fn open_words(error: &MailError) -> String {
    use cera_core::problem::Problem;
    match error {
        MailError::Proton(Problem::Offline) => "Cera is offline, and this is not on this computer yet.".to_owned(),
        MailError::Proton(Problem::Stopped(_)) => {
            "Cera stopped asking Proton for a while, so this cannot be fetched now.".to_owned()
        }
        other => crate::sending::words(other),
    }
}

/// The page for a conversation that could not open: what is wrong in words, and Try Again where trying again can
/// help. Offline, it tries once by itself when the account is back online, if the pane is still shown.
fn failed_page(window: &MailWindow, account: &Arc<OpenAccount>, error: &MailError, closed: &Rc<Cell<bool>>) -> adw::StatusPage {
    let offline = matches!(error, MailError::Proton(cera_core::problem::Problem::Offline));
    let page = adw::StatusPage::builder()
        .icon_name(if offline { "network-offline-symbolic" } else { "dialog-warning-symbolic" })
        .title(if offline { "Offline" } else { "The Message Could Not Open" })
        .description(open_words(error))
        .build();
    if retry_helps(error) {
        let again = gtk::Button::builder().label("Try Again").halign(gtk::Align::Center).build();
        again.add_css_class("pill");
        again.add_css_class("suggested-action");
        {
            let window = window.clone();
            again.connect_clicked(move |_| window.reopen_conversation());
        }
        page.set_child(Some(&again));
        if offline {
            try_again_when_back(account, &again, Some(Rc::clone(closed)));
        }
    }
    page
}

/// Presses `again` once, when the account is back online, if it is still shown (and the pane not closed): checked
/// every few seconds, asking Proton nothing.
fn try_again_when_back(account: &Arc<OpenAccount>, again: &gtk::Button, closed: Option<Rc<Cell<bool>>>) {
    let (account, again) = (Arc::clone(account), again.downgrade());
    glib::timeout_add_seconds_local(3, move || {
        let Some(again) = again.upgrade() else { return glib::ControlFlow::Break };
        if closed.as_ref().is_some_and(|closed| closed.get()) || again.root().is_none() {
            return glib::ControlFlow::Break;
        }
        if account.offline() {
            return glib::ControlFlow::Continue;
        }
        again.emit_clicked();
        glib::ControlFlow::Break
    });
}

/// Opens the body as `showing` says and puts it in the card, with its notices above and the quote's button below.
fn load(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, area: &gtk::Box, view: BodyView, showing: Showing) {
    let (window, account, area) = (window.clone(), Arc::clone(account), area.clone());
    let opening = Arc::clone(&account);
    tasks::run(async move { opening.open(id, showing).await }, move |opened| {
        while let Some(child) = area.first_child() {
            area.remove(&child);
        }
        match opened {
            Ok(opened) => {
                let reload = {
                    let (window, account, area, view) = (window.clone(), Arc::clone(&account), area.clone(), view.clone());
                    move |showing: Showing| load(&window, &account, id, &area, view.clone(), showing)
                };
                let edit = {
                    let (window, account) = (window.clone(), Arc::clone(&account));
                    move || edit_scheduled(&window, &account, id)
                };
                fill(&area, &view, opened, showing, reload, edit);
                // An invitation's card above the body (DESIGN.md, "Moving between the windows", 2).
                crate::invitation_card::add(&account, id, &area);
            }
            Err(error) => {
                let label = gtk::Label::builder()
                    .label(format!("The message could not open: {}", open_words(&error)))
                    .wrap(true)
                    .xalign(0.0)
                    .margin_start(12)
                    .margin_end(12)
                    .margin_bottom(12)
                    .build();
                area.append(&label);
                // Where trying again can help (offline, Proton busy or stopped by the guard), the way to.
                if retry_helps(&error) {
                    let again = gtk::Button::builder().label("Try Again").halign(gtk::Align::Start).margin_start(12).margin_bottom(12).build();
                    {
                        let (window, account, area, view) = (window.clone(), Arc::clone(&account), area.clone(), view.clone());
                        again.connect_clicked(move |_| load(&window, &account, id, &area, view.clone(), showing));
                    }
                    area.append(&again);
                    // Offline, once the account is back, still shown: it tries by itself, once.
                    if matches!(error, MailError::Proton(cera_core::problem::Problem::Offline)) {
                        try_again_when_back(&account, &again, None);
                    }
                }
            }
        }
    });
}

fn fill(
    area: &gtk::Box,
    view: &BodyView,
    opened: Opened,
    showing: Showing,
    reload: impl Fn(Showing) + Clone + 'static,
    edit: impl Fn() + Clone + 'static,
) {
    for notice in shown_notices(&opened.notices) {
        let (text, button) = words(notice);
        let row = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_bottom(6).build();
        let label = gtk::Label::builder().label(text).xalign(0.0).hexpand(true).wrap(true).build();
        label.add_css_class("dimmed");
        row.append(&label);
        // A scheduled message of one's own: Edit takes it out of Scheduled into the composer (DESIGN.md, "The composer").
        if matches!(notice, Notice::ScheduledSend(_)) {
            let button = gtk::Button::with_label("Edit…");
            button.add_css_class("flat");
            let edit = edit.clone();
            button.connect_clicked(move |_| edit());
            row.append(&button);
        }
        if let Some((name, next)) = button.map(|(name, change)| (name, change(showing))) {
            let button = gtk::Button::with_label(name);
            button.add_css_class("flat");
            let reload = reload.clone();
            button.connect_clicked(move |_| reload(next));
            row.append(&button);
        }
        area.append(&row);
    }
    view.set_links(opened.link_warnings, opened.suspect);
    let frame = crate::body_view::BodyHolder::new();
    frame.set_margin_start(12);
    frame.set_margin_end(12);
    view.place_in(&frame);
    area.append(&frame);
    let area_for_error = area.clone();
    view.show(opened.html, move |why| {
        area_for_error.append(&gtk::Label::new(Some(&format!("The message cannot be shown safely: {why}"))));
    });
    if opened.quote_hidden {
        let button = gtk::Button::builder()
            .label("Show Quoted Text")
            .halign(gtk::Align::Start)
            .margin_start(12)
            .margin_top(6)
            .build();
        button.add_css_class("flat");
        button.connect_clicked(move |_| reload(Showing { quote: true, ..showing }));
        area.append(&button);
    }
    // The card's foot.
    area.append(&gtk::Box::builder().height_request(12).build());
}

/// Edit… on a scheduled message: asks first, as the message leaves Scheduled for Drafts and is not sent until it is
/// sent or scheduled again; then cancels the scheduled send at Proton (never queued, so only online) and opens the
/// draft in the composer.
fn edit_scheduled(window: &MailWindow, account: &Arc<OpenAccount>, id: u64) {
    let dialog = adw::AlertDialog::builder()
        .heading("Edit Scheduled Message?")
        .body("It moves to Drafts so it can be changed, and is not sent until it is sent or scheduled again.")
        .build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("edit", "Edit");
    dialog.set_response_appearance("edit", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("edit"));
    dialog.set_close_response("cancel");
    let parent = window.window().clone();
    let (window, account) = (window.clone(), Arc::clone(account));
    dialog.connect_response(None, move |_, response| {
        if response != "edit" {
            return;
        }
        let (window, cancelling) = (window.clone(), Arc::clone(&account));
        let index = window.account_index(&account);
        tasks::run(async move { cancelling.cancel_scheduled(id).await }, move |cancelled| match cancelled {
            Ok(_) => {
                if let Some(index) = index {
                    crate::composer::Composer::open_draft(&window, index, id);
                }
            }
            Err(cera_core::mail::MailError::TooLateToUndo) => window.toast("Too late to edit: the message was sent"),
            Err(cera_core::mail::MailError::Proton(cera_core::problem::Problem::Offline)) => {
                window.toast("Offline: a scheduled message can be changed only online")
            }
            Err(error) => window.toast(&format!("Could not edit: {}", crate::sending::words(&error))),
        });
    });
    dialog.present(Some(&parent));
}

/// At most three notices, in DESIGN.md's order: Proton's verdict first, then what expires, then hidden content.
fn shown_notices(notices: &[Notice]) -> Vec<&Notice> {
    let rank = |notice: &Notice| match notice {
        Notice::Phishing { .. } | Notice::Spam { .. } | Notice::UnableToDecrypt | Notice::SenderNotAuthenticated => 0,
        Notice::BlockedSender => 1,
        Notice::Expires(_) | Notice::AutoDeleted(_) | Notice::ScheduledSend(_) | Notice::Snoozed(_) => 2,
        Notice::RemoteContentHidden | Notice::EmbeddedImagesHidden => 3,
        Notice::Unsubscribe { .. } => 4,
    };
    let mut shown: Vec<&Notice> = notices
        .iter()
        // Unsubscribe comes with the conversation's actions (ROADMAP.md, M2).
        .filter(|notice| !matches!(notice, Notice::Unsubscribe { already: false }))
        .collect();
    shown.sort_by_key(|notice| rank(notice));
    shown.truncate(3);
    shown
}

type Change = fn(Showing) -> Showing;

/// A notice's words, and its button with what it changes, if it has one.
fn words(notice: &Notice) -> (String, Option<(&'static str, Change)>) {
    let at = |seconds: &u64| when_long(*seconds);
    match notice {
        Notice::BlockedSender => ("You blocked this sender".into(), None),
        Notice::Phishing { auto: true } => ("Proton marked this message as phishing".into(), None),
        Notice::Phishing { auto: false } => ("You marked this message as phishing".into(), None),
        Notice::Spam { auto: true } => ("Proton marked this message as spam".into(), None),
        Notice::Spam { auto: false } => ("You marked this message as spam".into(), None),
        Notice::Expires(seconds) => (format!("Expires on {}", at(seconds)), None),
        Notice::AutoDeleted(seconds) => (format!("Deleted for good on {}", at(seconds)), None),
        Notice::Unsubscribe { .. } => ("Unsubscribed from this mailing list".into(), None),
        Notice::ScheduledSend(seconds) => (format!("Scheduled to send on {}", at(seconds)), None),
        Notice::Snoozed(seconds) => (format!("Snoozed until {}", at(seconds)), None),
        Notice::EmbeddedImagesHidden => (
            "Pictures in this message are hidden".into(),
            Some(("Show", |showing| Showing { embedded_images: Some(true), ..showing })),
        ),
        Notice::RemoteContentHidden => (
            "Remote content is blocked".into(),
            Some(("Load", |showing| Showing { remote_content: Some(true), ..showing })),
        ),
        Notice::UnableToDecrypt => ("This message could not be decrypted".into(), None),
        Notice::SenderNotAuthenticated => ("The sender's address could not be verified".into(), None),
    }
}

/// A message's time in its head: the hour today, else the day and hour.
fn when(seconds: u64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(seconds as i64) else { return String::new() };
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    let format = if time.ymd() == now.ymd() {
        "%H:%M"
    } else if time.year() == now.year() {
        "%e %b, %H:%M"
    } else {
        "%e %b %Y, %H:%M"
    };
    time.format(format).map(|text| text.trim().to_owned()).unwrap_or_default()
}

/// A time in a notice's words: "2 January at 14:00".
fn when_long(seconds: u64) -> String {
    glib::DateTime::from_unix_local(seconds as i64)
        .ok()
        .and_then(|time| time.format("%e %B at %H:%M").ok())
        .map(|text| text.trim().to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_most_three_notices_with_protons_verdict_first() {
        let notices = [
            Notice::RemoteContentHidden,
            Notice::Unsubscribe { already: false },
            Notice::Expires(1),
            Notice::EmbeddedImagesHidden,
            Notice::Spam { auto: true },
        ];
        let shown = shown_notices(&notices);
        assert_eq!(shown, [&Notice::Spam { auto: true }, &Notice::Expires(1), &Notice::RemoteContentHidden]);
    }

    fn row(id: u64) -> MessageRow {
        MessageRow {
            id,
            conversation: false,
            from: "anna@example.com".into(),
            from_name: String::new(),
            to: String::new(),
            subject: "Hello".into(),
            time: id * 10,
            unread: false,
            messages: 1,
            starred: false,
            attachments: false,
            size: 0,
            draft: false,
            recipients: Vec::new(),
        }
    }

    fn plain(id: u64) -> Card {
        plain_from(row(id))
    }

    fn children(column: &gtk::Box) -> Vec<gtk::Widget> {
        std::iter::successors(column.first_child(), |child| child.next_sibling()).collect()
    }

    /// A message that arrives goes to the newest end, whichever end the inline reply is at, and what stays is the same
    /// widgets in the same places: the reply being typed, the cards read, their focus and bodies.
    #[test]
    fn a_message_that_arrives_goes_to_the_newest_end_and_the_rest_stays_as_it_is() {
        crate::gtk_test::run("a_message_that_arrives_goes_to_the_newest_end_and_the_rest_stays_as_it_is", || {
            for newest_first in [true, false] {
                let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let viewport = gtk::Viewport::builder().child(&column).build();
                // Newest first the reply is at the top, oldest first at the foot.
                let reply: gtk::Widget = gtk::Entry::new().upcast();
                let mut cards: Vec<Card> = if newest_first { vec![plain(3), plain(2), plain(1)] } else { vec![plain(1), plain(2), plain(3)] };
                if newest_first {
                    column.append(&reply);
                }
                for card in &cards {
                    column.append(&card.widget);
                }
                if !newest_first {
                    column.append(&reply);
                }
                let before: Vec<gtk::Widget> = cards.iter().map(|card| card.widget.clone()).collect();
                let oldest = cards.iter().find(|card| card.row.id == 1).map(|card| card.widget.clone()).expect("the oldest card");

                let mut starred = row(2);
                starred.starred = true;
                starred.unread = true;
                let update = Update { removed: vec![1], added: vec![row(4)], changed: vec![starred] };
                change(&column, &viewport, &mut cards, newest_first, update, plain_from);

                let order: Vec<u64> = cards.iter().map(|card| card.row.id).collect();
                let shown = children(&column);
                if newest_first {
                    assert_eq!(order, [4, 3, 2]);
                    assert_eq!(shown.len(), 4);
                    assert_eq!(shown[0], reply, "the reply stays at the top, above the newest message");
                    assert_eq!(shown[1], cards[0].widget, "the message that arrived is below it");
                } else {
                    assert_eq!(order, [2, 3, 4]);
                    assert_eq!(shown.len(), 4);
                    assert_eq!(shown[3], reply, "the reply stays at the foot");
                    assert_eq!(shown[2], cards[2].widget, "the message that arrived is above it");
                }
                let kept = cards.iter().find(|card| card.row.id == 2).expect("the card of message 2");
                assert!(before.contains(&kept.widget), "a card that stays is the same widget");
                assert!(kept.marks.starred.is_visible() && kept.marks.unread.is_visible(), "its marks changed in place");
                assert!(oldest.parent().is_none(), "the card of the message that went left the column");
                assert!(cards.iter().find(|card| card.row.id == 3).is_some_and(|card| !card.marks.unread.is_visible()), "another card's marks did not");
            }
        });
    }

    fn plain_from(row: MessageRow) -> Card {
        Card { marks: Marks::new(&row), widget: gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(), row }
    }

    #[test]
    fn the_marks_follow_the_flags() {
        crate::gtk_test::run("the_marks_follow_the_flags", || {
            let mut message = row(1);
            let marks = Marks::new(&message);
            assert!(!marks.unread.is_visible() && !marks.starred.is_visible());
            message.unread = true;
            marks.set(&message);
            assert!(marks.unread.is_visible() && !marks.starred.is_visible());
            message.unread = false;
            message.starred = true;
            marks.set(&message);
            assert!(!marks.unread.is_visible() && marks.starred.is_visible());
        });
    }

    #[test]
    fn load_and_show_change_only_their_part() {
        let (_, button) = words(&Notice::RemoteContentHidden);
        let (name, change) = button.expect("a button");
        assert_eq!(name, "Load");
        let next = change(Showing { quote: true, ..Showing::default() });
        assert_eq!(next, Showing { quote: true, remote_content: Some(true), ..Showing::default() });
    }
}
