//! The conversation pane (DESIGN.md, "The conversation"): a conversation's messages newest first (oldest first with
//! Preferences' Show Newest Message at the Top off), the newest and the newest unread ones open (five at most; the
//! rest of the unread ones behind a row "N more unread messages"), the others folded to their sender and date until
//! clicked; each open message with its head, its notices (at most three, Proton's verdict
//! first) and its body. Each message whose body is shown is marked read at Proton, as Proton's web app marks each one
//! as its body loads, when Preferences' Mark Messages as Read says: as it shows, once it has shown for three seconds,
//! or never by opening it (`Reads`). A message in single-message mode is shown the same way, alone.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use cera_core::bodies::{Notice, NoticeLine, Opened, Showing};
use cera_core::one_list::BodyAct;
use cera_core::core::OpenAccount;
use cera_core::mail::{MailError, MessageRow};
use cera_core::places::Kind;
use cera_core::threads::{self, Stored, Update};
use gtk::glib;

use crate::body_view::{BodyView, Crash};
use crate::mail_window::MailWindow;
use crate::message_answers::Answers;
use crate::message_tools::Tools;
use crate::tasks;

/// The bodies made for a conversation, by message, so a text size change reaches those already shown and a message
/// gone takes its body with it.
type Bodies = Rc<RefCell<Vec<(u64, BodyView)>>>;

/// A card's web view, made when its body is near the visible part of the pane; kept for the card's reloads.
type Slot = Rc<RefCell<Option<BodyView>>>;

/// How many bodies of one conversation are fetched and opened at once; the rest wait their turn.
const BODIES_AT_ONCE: usize = 4;

/// The bodies a conversation reads, four at a time, and not at all once its pane is closed: a thread unfolded all at
/// once asks Proton for a few bodies at a time, never for all of them together (ARCHITECTURE.md, "Mail").
#[derive(Clone)]
struct Fetching {
    slots: Arc<tokio::sync::Semaphore>,
    closed: Arc<AtomicBool>,
}

impl Fetching {
    fn new() -> Self {
        Self { slots: Arc::new(tokio::sync::Semaphore::new(BODIES_AT_ONCE)), closed: Arc::default() }
    }

    /// The message opened when its turn comes; None when the pane was closed before it did.
    async fn open(&self, account: &OpenAccount, id: u64, showing: Showing) -> Option<Result<Opened, MailError>> {
        let _turn = self.slots.acquire().await.ok()?;
        if self.closed.load(Ordering::Relaxed) {
            return None;
        }
        Some(account.open(id, showing).await)
    }
}

/// The message whose card holds `focus` (the card itself, its head or anything in its body).
fn message_with_focus(cards: &[(u64, gtk::Widget)], focus: &gtk::Widget) -> Option<u64> {
    cards.iter().find(|(_, card)| focus == card || focus.is_ancestor(card)).map(|(id, _)| *id)
}

/// What a message holds besides its text, which Go To lists and does (DESIGN.md, "Moving between the areas"): its
/// attachments, and the addresses of its links with the warnings the core gave them.
#[derive(Default)]
struct Thing {
    files: Vec<cera_core::bodies::MessageFile>,
    links: Vec<String>,
    warnings: Vec<(String, cera_core::links::Warning)>,
    suspect: bool,
    /// The message was read for the calendar in this pane: a body shown again shows what was read then.
    calendar_read: bool,
}

/// An invitation's answers as Go To's rows, by the names of their toggles in the invitation's card
/// (`invitation_card`).
const ANSWER_ACTS: [(BodyAct, &str); 3] = [(BodyAct::Accept, "yes"), (BodyAct::Maybe, "maybe"), (BodyAct::Decline, "no")];

/// The answers of an invitation in a message's `body` (its card's "Your answer"), while they can be given.
fn answers_in(body: &gtk::Box) -> Option<adw::ToggleGroup> {
    fn find(widget: &gtk::Widget) -> Option<adw::ToggleGroup> {
        if let Some(group) = widget.downcast_ref::<adw::ToggleGroup>() {
            return group.is_sensitive().then(|| group.clone());
        }
        let mut child = widget.first_child();
        while let Some(at) = child {
            if let Some(found) = find(&at) {
                return Some(found);
            }
            child = at.next_sibling();
        }
        None
    }
    find(body.upcast_ref())
}

/// Each message's [`Thing`], by the message's ID.
type Things = Rc<RefCell<std::collections::HashMap<u64, Thing>>>;

/// What a card needs to read and show its body. It is held by closures on the card's own widgets, so the pane's
/// viewport is held weakly: the viewport holds the cards.
#[derive(Clone)]
struct Reading {
    window: MailWindow,
    account: Arc<OpenAccount>,
    bodies: Bodies,
    viewport: glib::WeakRef<gtk::Viewport>,
    fetching: Fetching,
    /// What each message offers beside its text (`message_tools`).
    tools: Tools,
    things: Things,
    reads: Rc<Reads>,
}

/// Marks messages read as the person reads them (Preferences' Mark Messages as Read; DESIGN.md, "The conversation"):
/// a message whose body is shown is marked read once it has shown for the delay, if it still shows then (the pane not
/// left for another message, its card still open, the window showing it), so one passed over on the way to another
/// stays unread. Which are unread is the store's at that moment (`OpenAccount::read_as_opened`): a message read
/// already, here or elsewhere, asks Proton nothing, and those due together go in one request.
struct Reads {
    /// How long a body shows before it is read; none when opening reads nothing.
    delay: Option<std::time::Duration>,
    /// The messages this opening itself showed are left as they are: the row put back at a start, a row opened from
    /// its menu, the conversation opened again (Preferences changed, a viewer shown anew). One the person unfolds
    /// after is read as any other.
    leave_opening: bool,
    closed: Rc<Cell<bool>>,
    /// Each message once in this pane; one that stopped showing before its time is asked again when shown again.
    asked: RefCell<std::collections::HashSet<u64>>,
    due: RefCell<Vec<u64>>,
    /// Marks read those due, of them the ones the store has unread (`Reads::marking`).
    send: Box<dyn Fn(Vec<u64>)>,
}

/// How long the messages that came due together wait for each other, to go in one request.
const READS_TOGETHER: std::time::Duration = std::time::Duration::from_millis(100);

impl Reads {
    /// Message `id`'s body shows in `area`; `by_opening` when the opening opened it rather than the person.
    fn shown(self: &Rc<Self>, id: u64, area: &gtk::Box, by_opening: bool) {
        let Some(delay) = self.delay else { return };
        if (by_opening && self.leave_opening) || !self.asked.borrow_mut().insert(id) {
            return;
        }
        let (reads, area) = (Rc::downgrade(self), area.downgrade());
        glib::timeout_add_local_once(delay, move || {
            let Some(reads) = reads.upgrade() else { return };
            if reads.closed.get() || !area.upgrade().is_some_and(|area| area.is_mapped()) {
                reads.asked.borrow_mut().remove(&id);
                return;
            }
            reads.due.borrow_mut().push(id);
            if reads.due.borrow().len() == 1 {
                let reads = Rc::downgrade(&reads);
                glib::timeout_add_local_once(READS_TOGETHER, move || {
                    if let Some(reads) = reads.upgrade() {
                        reads.send();
                    }
                });
            }
        });
    }

    /// Sends those due together.
    fn send(&self) {
        let ids = std::mem::take(&mut *self.due.borrow_mut());
        if !ids.is_empty() && !self.closed.get() {
            (self.send)(ids);
        }
    }

    /// What marks messages read for a pane of `account` in `window`: those the store has unread, in one request.
    fn marking(window: &MailWindow, account: &Arc<OpenAccount>) -> Box<dyn Fn(Vec<u64>)> {
        let (window, account) = (window.clone(), Arc::clone(account));
        Box::new(move |ids| {
            let (account, window) = (Arc::clone(&account), window.clone());
            tasks::run(async move { account.read_as_opened(&ids).await.map(drop) }, move |marked| {
                if let Err(error) = marked {
                    window.toast(&format!("Could not mark as read: {error}"));
                }
            });
        })
    }
}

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
    fetching: Fetching,
    /// The task that watches the store for this conversation.
    watching: tokio::task::AbortHandle,
    pane: Rc<RefCell<Pane>>,
    tools: Tools,
    /// Holds the column to its width, which grows with the person's text size.
    clamp: adw::Clamp,
    things: Things,
}

impl Drop for ConversationView {
    /// The conversation is left: what was under way changes nothing, and everything that held the pane's widgets and
    /// web views lets them go, so a conversation left takes its memory and web processes with it.
    fn drop(&mut self) {
        self.closed.set(true);
        self.fetching.closed.store(true, Ordering::Relaxed);
        self.watching.abort();
        self.tools.forget();
        self.things.borrow_mut().clear();
        if let Ok(mut pane) = self.pane.try_borrow_mut() {
            pane.cards.clear();
        }
        let_go(&self.bodies, &self.column);
    }
}

/// Lets a left conversation's bodies go: each web view out of its holder, and the cards out of the column, so what
/// their closures held goes with them.
fn let_go(bodies: &Bodies, column: &gtk::Box) {
    for (_, body) in bodies.take() {
        body.let_go();
    }
    while let Some(child) = column.first_child() {
        column.remove(&child);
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
    fetching: Fetching,
    messages: Rc<RefCell<Vec<u64>>>,
    gone: Rc<Cell<bool>>,
    tools: Tools,
    things: Things,
    showing: Showing,
    newest_first: bool,
    /// A conversation, or one message in single-message mode.
    conversation: bool,
    /// Which of its messages the pane shows, by the place it is read in.
    seen: threads::Seen,
    /// The person asked for every message (Show Messages).
    all_shown: Rc<Cell<bool>>,
    /// The line saying messages are left out, with Show Messages or Hide Messages.
    trash_line: adw::Banner,
    /// The messages' cards in the column's order, each with the row it shows.
    cards: Vec<Card>,
    /// The first reading is done: what follows the store may change the cards.
    ready: bool,
    reads: Rc<Reads>,
}

/// One message's card, and the parts of it that change in place.
struct Card {
    row: MessageRow,
    widget: gtk::Widget,
    /// The card's head, which carries the keyboard's focus while the message is the current one.
    head: gtk::Widget,
    marks: Marks,
    /// Opens the card if it is folded (what "N more unread messages" does for each).
    unfold: Rc<dyn Fn()>,
}

impl Pane {
    fn reading(&self) -> Reading {
        Reading {
            window: self.window.clone(),
            account: Arc::clone(&self.account),
            bodies: Rc::clone(&self.bodies),
            viewport: self.viewport.downgrade(),
            fetching: self.fetching.clone(),
            tools: self.tools.clone(),
            things: Rc::clone(&self.things),
            reads: Rc::clone(&self.reads),
        }
    }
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
    /// A conversation opened at one of its messages (a search result): it opens, whatever its age, and the pane goes
    /// to it (DESIGN.md, "Search").
    pub at: Option<u64>,
}

impl ConversationView {
    /// The pane for `opening`; `leave_read` leaves the messages it opens as they are (`Reads::leave_opening`).
    pub fn new(window: &MailWindow, opening: Opening, leave_read: bool) -> Self {
        let widget = gtk::Stack::new();
        widget.add_named(&crate::states::waiting("Loading…"), Some("loading"));
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        let (widest, tightening) = column_width(crate::settings::get().message_zoom);
        let clamp = adw::Clamp::builder().maximum_size(widest).tightening_threshold(tightening).child(&column).build();
        // A click into a body gives the web view focus; the view stays where the person put it rather than jumping
        // to show the focused body.
        let viewport = gtk::Viewport::builder().child(&clamp).scroll_to_focus(false).build();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&viewport)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        // A conversation deleted elsewhere keeps what was read, with this above it and the way back to the list.
        // A viewer has no list to go back to: its button closes the window.
        let way_out = if window.is_viewer() { "Close" } else { "Back to the List" };
        let banner = adw::Banner::builder().button_label(way_out).revealed(false).build();
        {
            let window = window.clone();
            banner.connect_button_clicked(move |_| window.back_to_list());
        }
        // A conversation with messages in Trash and outside it shows those of its place, and says so with the way to
        // show the rest (Proton's web app's line, `TrashWarning`); hidden until it has something to say.
        let trash_line = adw::Banner::builder().revealed(false).build();
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        page.append(&banner);
        page.append(&trash_line);
        page.append(&scrolled);
        widget.add_named(&page, Some("messages"));
        // The empty column at once; the spinner only if the messages have not come after a moment, so a conversation
        // the store answers at once never flashes it (DESIGN.md, "The conversation").
        widget.set_visible_child_name("messages");
        let answered = Rc::new(Cell::new(false));
        crate::mail_window::spinner_unless_answered(&widget, &answered);

        let bodies: Bodies = Rc::default();
        let things: Things = Rc::default();
        let fetching = Fetching::new();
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

        let Opening { account, row, account_name, at, .. } = opening;
        // Which of its messages the pane shows: those of the place it is read in (`threads::in_place`).
        let seen = match window.kind() {
            _ if !row.conversation || at.is_some() || window.searching() => threads::Seen::Whole,
            Some(Kind::Trash) => threads::Seen::InTrash,
            Some(Kind::AllMail) | None => threads::Seen::Whole,
            Some(_) => threads::Seen::Elsewhere,
        };
        let tools = Tools::new(window, &account);
        let preferences = crate::settings::get();
        let newest_first = preferences.newest_first;
        // What Standard is for the bodies in the dark style (Preferences, Mail: Message Backgrounds); each card starts at
        // what was chosen for its sender.
        let showing = Showing { standard: preferences.message_backgrounds, ..Showing::default() };
        let conversation = row.conversation;
        let id = row.id;
        let alone = row.clone();
        let gone: Rc<Cell<bool>> = Rc::default();
        let closed: Rc<Cell<bool>> = Rc::default();
        let reads = Rc::new(Reads {
            delay: preferences.mark_read.delay(),
            leave_opening: leave_read,
            closed: Rc::clone(&closed),
            asked: RefCell::default(),
            due: RefCell::default(),
            send: Reads::marking(window, &account),
        });
        let pane = Rc::new(RefCell::new(Pane {
            window: window.clone(),
            account: Arc::clone(&account),
            account_name,
            stack: widget.clone(),
            column: column.clone(),
            viewport: viewport.clone(),
            banner,
            bodies: Rc::clone(&bodies),
            fetching: fetching.clone(),
            messages: Rc::clone(&messages),
            gone: Rc::clone(&gone),
            tools: tools.clone(),
            things: Rc::clone(&things),
            showing,
            newest_first,
            conversation,
            seen,
            all_shown: Rc::default(),
            trash_line: trash_line.clone(),
            cards: Vec::new(),
            ready: false,
            reads,
        }));

        take_keys(window, &scrolled, &viewport, &pane);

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
        {
            // Show Messages and Hide Messages: the store read again, the rest put in or taken out where they are.
            let (shown_all, ring) = (Rc::clone(&pane.borrow().all_shown), ring.clone());
            trash_line.connect_button_clicked(move |_| {
                shown_all.set(!shown_all.get());
                let _ = ring.try_send(());
            });
        }

        let (shown, window) = (widget.clone(), window.clone());
        let loading = Arc::clone(&account);
        let first = Rc::clone(&pane);
        let closed_after = Rc::clone(&closed);
        tasks::run(
            async move { if conversation { loading.thread(id).await } else { Ok(vec![alone]) } },
            move |messages| match messages {
                // The conversation was left before it was read: nothing is shown, and nothing marked read.
                _ if closed_after.get() => {}
                Ok(messages) if !messages.is_empty() => {
                    answered.set(true);
                    let mut messages = in_place(&first.borrow(), messages);
                    // Proton gives them oldest first. The newest and the newest unread ones open; the rest stay folded.
                    let first_open = at.map_or_else(|| threads::first_open(&messages), |at| threads::first_open_at(&messages, at));
                    if newest_first {
                        messages.reverse();
                    }
                    // A reply is to a message, never to a draft; and a draft being written inline is shown there alone.
                    let mut ids: Vec<u64> = messages.iter().filter(|message| !message.draft).map(|message| message.id).collect();
                    let writing = window.reply_drafts();
                    messages.retain(|message| !writing.contains(&message.id));
                    // Oldest first, the view goes to the first open message (the first unread one, or the newest) at the
                    // foot; newest first, the open ones are at the top already, and the view starts there.
                    let target = match at {
                        Some(at) => messages.iter().position(|message| message.id == at),
                        None => (!newest_first).then(|| messages.iter().position(|message| first_open.open.contains(&message.id))).flatten(),
                    };
                    if !newest_first {
                        ids.reverse();
                    }
                    first.borrow().messages.replace(ids);
                    let mut target_card = None;
                    let made: Vec<Card> = messages
                        .into_iter()
                        .enumerate()
                        .map(|(at, message)| {
                            let open = first_open.open.contains(&message.id);
                            let card = {
                                let pane = first.borrow();
                                card(&pane.reading(), message, open, pane.account_name.clone(), pane.showing)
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
                        if !first_open.folded_unread.is_empty() {
                            more_row(&pane.column, &made, &first_open.folded_unread, newest_first);
                        }
                        pane.cards = made;
                        pane.ready = true;
                    }
                    shown.set_visible_child_name("messages");
                    if let Some(card) = target_card {
                        scroll_to(&first.borrow().viewport, &card);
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
        Self { widget, column, messages, bodies, newest_first, gone, closed, fetching, watching, pane, tools, clamp, things }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.widget
    }

    /// The messages' local IDs, newest first; empty until read.
    pub fn messages(&self) -> Vec<u64> {
        self.messages.borrow().clone()
    }

    /// The message with focus in the conversation (its head, or its body), if any: what Reply, Reply All and Forward
    /// answer from a key, else the newest.
    pub fn focused_message(&self) -> Option<u64> {
        let focus = gtk::prelude::GtkWindowExt::focus(self.widget.root()?.downcast_ref::<gtk::Window>()?)?;
        let pane = self.pane.borrow();
        let cards: Vec<(u64, gtk::Widget)> = pane.cards.iter().map(|card| (card.row.id, card.widget.clone())).collect();
        message_with_focus(&cards, &focus)
    }

    /// Whether `focus` is in the pane (a head, a body, the reply).
    pub fn holds(&self, focus: &gtk::Widget) -> bool {
        focus == &self.widget || focus.is_ancestor(&self.widget)
    }

    /// Gives the keyboard's focus to the current message's head, where the focus ring shows. False when no message
    /// is shown yet.
    pub fn enter(&self) -> bool {
        let pane = self.pane.borrow();
        let at = current_card(&pane);
        let Some(at) = at else { return false };
        pane.cards[at].head.grab_focus()
    }

    /// The message being read: the one whose head has the focus (or whose body has), else the one at the top of the
    /// view (`reading_line`).
    pub fn current_message(&self) -> Option<u64> {
        let pane = self.pane.borrow();
        current_card(&pane).map(|at| pane.cards[at].row.id)
    }

    /// What the current message holds besides its text, as Go To's rows (`cera_core::one_list::thing_rows` and
    /// `body_rows`).
    pub fn thing_rows(&self) -> Vec<cera_core::goto::Row> {
        let Some(id) = self.current_message() else { return Vec::new() };
        let things = self.things.borrow();
        let mut rows = match things.get(&id) {
            Some(thing) => {
                let files: Vec<(u64, String)> = thing.files.iter().map(|file| (file.id, file.name.clone())).collect();
                // A row says "…" where its Enter will ask first, as the link opens (`body_view::open_link`).
                let asking = crate::settings::get().ask_links;
                cera_core::one_list::thing_rows(id, &files, &thing.links, |href| {
                    cera_core::links::asks(href, &thing.warnings, thing.suspect, asking)
                })
            }
            None => Vec::new(),
        };
        // What its body offers (a notice's Load or Show, the quote, Open the Message Again) and an invitation's answers
        // but the one given, while it shows.
        let mut acts = self.tools.offers(id);
        if let Some(group) = self.tools.open_body(id).as_ref().and_then(answers_in) {
            let given = group.active_name();
            acts.extend(ANSWER_ACTS.into_iter().filter(|(_, name)| given.as_deref() != Some(*name)).map(|(act, _)| act));
        }
        rows.extend(cera_core::one_list::body_rows(id, &acts));
        rows
    }

    /// The people the current message went to, as person rows (`cera_core::one_list::recipient_rows`), the account's
    /// own addresses and its sender left out: Enter opens their actions, as their popovers in the head do.
    pub fn people_rows(&self) -> Vec<cera_core::goto::Row> {
        let pane = self.pane.borrow();
        let Some(at) = current_card(&pane) else { return Vec::new() };
        let row = &pane.cards[at].row;
        let names = crate::card_names::get();
        let user_id = pane.account.user_id.clone();
        let people: Vec<(String, String)> = row
            .addressees
            .iter()
            .map(|person| (names.name(Some(&user_id), &person.name, &person.address), person.address.clone()))
            .collect();
        let people: Vec<(&str, &str)> = people.iter().map(|(name, address)| (name.as_str(), address.as_str())).collect();
        cera_core::one_list::recipient_rows(&people, &row.from, &self.tools.own_now())
    }

    /// Does what Go To's row `kind` (`file-open`, `file-save`, `link`, `body`) with `rest` (the message's ID, a colon,
    /// the file's ID, the address or what the body offers) says.
    pub fn do_thing(&self, kind: &str, rest: &str) {
        let Some((message, what)) = rest.split_once(':').and_then(|(message, what)| Some((message.parse::<u64>().ok()?, what))) else { return };
        let (window, account) = {
            let pane = self.pane.borrow();
            (pane.window.clone(), Arc::clone(&pane.account))
        };
        if kind == cera_core::one_list::BODY_ROW {
            let Some((_, act)) = cera_core::one_list::body_pick(rest) else { return };
            match ANSWER_ACTS.into_iter().find(|(answer, _)| *answer == act) {
                // The answer's toggle, as the person would press it: the invitation's card sends it.
                Some((_, name)) => {
                    if let Some(group) = self.tools.open_body(message).as_ref().and_then(answers_in) {
                        group.set_active_name(Some(name));
                    }
                }
                None => self.tools.do_offer(message, act),
            }
            return;
        }
        let things = self.things.borrow();
        let Some(thing) = things.get(&message) else { return };
        if kind == cera_core::one_list::LINK_ROW {
            crate::body_view::open_link_from(window.window().upcast_ref(), &account, what, &thing.warnings, thing.suspect);
            return;
        }
        let Some(file) = what.parse::<u64>().ok().and_then(|file| thing.files.iter().find(|candidate| candidate.id == file)) else { return };
        if kind == cera_core::one_list::FILE_SAVE_ROW {
            crate::attachments::save_file(&window, &account, message, file);
        } else {
            crate::attachments::open_file(&window, &account, message, file);
        }
    }

    /// What each message offers beside its text: Show Headers, Show Original, Save as File, Print, light or dark.
    pub fn tools(&self) -> Tools {
        self.tools.clone()
    }

    /// Whether the pane says its conversation was deleted elsewhere.
    pub fn is_gone(&self) -> bool {
        self.gone.get()
    }

    /// Says that the conversation was deleted elsewhere, for a window that found it out before the pane did.
    pub fn say_gone(&self) {
        say_gone(&self.pane);
    }

    /// Message `id` of account `user_id` was just sent from this run: its card, folded when it arrived before the send
    /// was heard of, opens with its body (read from the store; nothing is asked of Proton).
    pub fn open_sent(&self, user_id: &str, id: u64) {
        let pane = self.pane.borrow();
        if pane.account.user_id != user_id {
            return;
        }
        let unfold = pane.cards.iter().find(|card| card.row.id == id && !card.row.draft).map(|card| Rc::clone(&card.unfold));
        drop(pane);
        if let Some(unfold) = unfold {
            unfold();
        }
    }

    /// Applies a new text size to every body already made, without opening the conversation again.
    pub fn set_message_zoom(&self, percentage: i32) {
        let (widest, tightening) = column_width(percentage);
        self.clamp.set_maximum_size(widest);
        self.clamp.set_tightening_threshold(tightening);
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
        // Tab is the reply's own: the composer's fields and format bar (`areas`).
        reply.add_css_class(crate::areas::KEEPS_TAB);
        if self.newest_first {
            self.column.prepend(reply);
        } else {
            self.column.append(reply);
        }
    }
}

/// Follows the store for the pane: each ring reads the thread from the store (no request to Proton) and changes the
/// pane in place, so nothing is read again that is shown already, and an inline reply, the focus and the scroll stay.
/// How far Up and Down scroll the message: a few lines.
const LINE_STEP: f64 = 60.0;
/// How much of a screen Space, Page Down and their opposites scroll, so the last lines stay in sight.
const SCREEN: f64 = 0.9;
/// Where the message being read is looked for, below the top of the view: a head that has passed the top is passed.
const READING_LINE: f64 = 24.0;

/// The card being read, given where each card is (top and height in the column's coordinates, in order) and the view
/// (its scroll, its height and the column's): the first at the very top, the last at the very end, else the one the
/// reading line (a little below the top) falls in, or the next when it falls between two. A head scrolled past makes
/// the next message the current one.
fn card_at_line(cards: &[(f64, f64)], value: f64, page: f64, upper: f64) -> Option<usize> {
    if cards.is_empty() {
        return None;
    }
    if value <= 1.0 {
        return Some(0);
    }
    if value + page >= upper - 1.0 {
        return Some(cards.len() - 1);
    }
    let line = value + READING_LINE;
    Some(cards.iter().position(|(top, height)| line < top + height).unwrap_or(cards.len() - 1))
}

/// The cards of a pane, each with its head, in the column's order.
type Heads = Rc<dyn Fn() -> Vec<(gtk::Widget, gtk::Widget)>>;

/// The index of the current card among `cards` (each its widget and its head): the one whose head or body has the
/// focus, else the one being read.
fn current_in(viewport: &gtk::Viewport, cards: &[(gtk::Widget, gtk::Widget)]) -> Option<usize> {
    let focus = viewport.root().and_then(|root| gtk::prelude::GtkWindowExt::focus(root.downcast_ref::<gtk::Window>()?));
    if let Some(at) = focus.as_ref().and_then(|focus| cards.iter().position(|(card, _)| focus == card || focus.is_ancestor(card))) {
        return Some(at);
    }
    reading(viewport, cards)
}

/// The index of the card being read ([`card_at_line`]), by where the cards are in the view.
fn reading(viewport: &gtk::Viewport, cards: &[(gtk::Widget, gtk::Widget)]) -> Option<usize> {
    let child = viewport.child()?;
    let places: Vec<(f64, f64)> = cards
        .iter()
        .map(|(card, _)| {
            let top = card.compute_point(&child, &gtk::graphene::Point::zero()).map_or(0.0, |point| f64::from(point.y()));
            (top, f64::from(card.height()))
        })
        .collect();
    let adjustment = viewport.vadjustment()?;
    card_at_line(&places, adjustment.value(), adjustment.page_size(), adjustment.upper())
}

/// The index of the pane's current card.
fn current_card(pane: &Pane) -> Option<usize> {
    let cards: Vec<_> = pane.cards.iter().map(|card| (card.widget.clone(), card.head.clone())).collect();
    current_in(&pane.viewport, &cards)
}

/// The message pane's keys on the window (`pane_keys`): Escape goes back to the list.
fn take_keys(window: &MailWindow, scrolled: &gtk::ScrolledWindow, viewport: &gtk::Viewport, pane: &Rc<RefCell<Pane>>) {
    // Held by the pane's own widgets, so weakly: the pane holds them.
    let shown = Rc::downgrade(pane);
    let heads: Heads = Rc::new(move || {
        let Some(pane) = shown.upgrade() else { return Vec::new() };
        pane.try_borrow().map(|pane| pane.cards.iter().map(|card| (card.widget.clone(), card.head.clone())).collect()).unwrap_or_default()
    });
    let window = window.clone();
    pane_keys(scrolled, viewport, heads, Rc::new(move || window.focus_list_area()));
}

/// The message pane's keys (DESIGN.md, "Moving between the areas"): Up and Down scroll a few lines, Space and Shift+Space
/// a screen, Home and End go to the top and the end, Escape back to the list (`leave`); and the head with the focus is
/// the message being read, so the focus ring follows the scrolling. The reply being written has its own keys.
fn pane_keys(scrolled: &gtk::ScrolledWindow, viewport: &gtk::Viewport, heads: Heads, leave: Rc<dyn Fn()>) {
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    let (weak, view, cards) = (scrolled.downgrade(), viewport.downgrade(), Rc::clone(&heads));
    keys.connect_key_pressed(move |_, key, _, state| {
        use gtk::gdk::Key;
        let held = gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK | gtk::gdk::ModifierType::SUPER_MASK;
        let shift = state.contains(gtk::gdk::ModifierType::SHIFT_MASK);
        let (Some(scrolled), Some(viewport)) = (weak.upgrade(), view.upgrade()) else { return glib::Propagation::Proceed };
        if state.intersects(held) || (shift && !matches!(key, Key::space)) {
            return glib::Propagation::Proceed;
        }
        let focus = scrolled.root().and_then(|root| gtk::prelude::GtkWindowExt::focus(root.downcast_ref::<gtk::Window>()?));
        if focus.as_ref().is_some_and(crate::areas::keeps_tab) {
            return glib::Propagation::Proceed;
        }
        // Space is a focused control's own (a notice's button, an attachment's card, an invitation's answer), as Return
        // is: it presses what has the focus, never scrolls from under it.
        if key == Key::space && focus.as_ref().is_some_and(takes_space) {
            return glib::Propagation::Proceed;
        }
        let adjustment = scrolled.vadjustment();
        let page = adjustment.page_size();
        let to = |value: f64| adjustment.set_value(value.clamp(adjustment.lower(), (adjustment.upper() - page).max(adjustment.lower())));
        let value = adjustment.value();
        match key {
            Key::Up => to(value - LINE_STEP),
            Key::Down => to(value + LINE_STEP),
            Key::space if shift => to(value - page * SCREEN),
            Key::space | Key::Page_Down => to(value + page * SCREEN),
            Key::Page_Up => to(value - page * SCREEN),
            Key::Home => to(adjustment.lower()),
            Key::End => to(adjustment.upper()),
            Key::Escape => {
                leave();
                return glib::Propagation::Stop;
            }
            _ => return glib::Propagation::Proceed,
        }
        // Nothing left to scroll that way (a short conversation, or its end): the arrows go on to the next message, or
        // the one before, so a folded message that is in sight is reached too.
        let cards = cards();
        if matches!(key, Key::Up | Key::Down) && (adjustment.value() - value).abs() < 0.5 {
            let at = current_in(&viewport, &cards);
            let next = at.and_then(|at| if key == Key::Down { at.checked_add(1) } else { at.checked_sub(1) }).filter(|next| *next < cards.len());
            if let Some(next) = next {
                cards[next].1.grab_focus();
            }
            return glib::Propagation::Stop;
        }
        // A body with the focus (the pointer put it there) gives it to the head of the message now being read.
        if let Some(at) = current_in(&viewport, &cards)
            && focus.as_ref().is_some_and(|focus| cards.iter().any(|(card, head)| focus.is_ancestor(card) && focus != head))
        {
            cards[at].1.grab_focus();
        }
        glib::Propagation::Stop
    });
    scrolled.add_controller(keys);
    // The focus ring follows the reading, however the view moved (keys, wheel, scroll bar): while a head has it, the
    // head of the message now being read has it.
    let view = viewport.downgrade();
    let seen = Cell::new(scrolled.vadjustment().value());
    scrolled.vadjustment().connect_value_changed(move |adjustment| {
        // A value that is only held to the range again (a message unfolded, the column changed) is no reading.
        if (adjustment.value() - seen.replace(adjustment.value())).abs() < 0.5 {
            return;
        }
        let Some(viewport) = view.upgrade() else { return };
        let focus = viewport.root().and_then(|root| gtk::prelude::GtkWindowExt::focus(root.downcast_ref::<gtk::Window>()?));
        let cards = heads();
        let Some(focus) = focus.filter(|focus| cards.iter().any(|(_, head)| head == focus)) else { return };
        if let Some(at) = reading(&viewport, &cards)
            && cards[at].1 != focus
        {
            cards[at].1.grab_focus();
        }
    });
}

/// Whether Space presses `focus`: a button of any kind (an attachment's card, a toggle, a menu's button), a check or a
/// switch. A message's head is none of these: Space there is the pane's, a screen down.
fn takes_space(focus: &gtk::Widget) -> bool {
    focus.is::<gtk::Button>() || focus.is::<gtk::CheckButton>() || focus.is::<gtk::Switch>()
}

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

/// Changes the pane to what the store has: messages that arrived are added at the newest end, folded (open, when the
/// person just sent it from here), a message gone from the conversation loses its card, and a changed flag changes
/// its mark. Nothing else is touched, so an open body, an inline reply being typed, the focus and the scroll stay as
/// they are.
fn apply(pane: &Rc<RefCell<Pane>>, stored: Stored) {
    let rows = match stored {
        Stored::Gone => return say_gone(pane),
        // A conversation the store has no message of yet: nothing to change.
        Stored::Messages(rows) if rows.is_empty() => return,
        Stored::Messages(rows) => rows,
    };
    let rows = in_place(&pane.borrow(), rows);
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
    let (reading, name, bodies, showing) = (pane.reading(), pane.account_name.clone(), Rc::clone(&pane.bodies), pane.showing);
    let removed = update.removed.clone();
    for row in &update.changed {
        reading.tools.changed(row);
    }
    let Pane { column, viewport, cards, newest_first, messages, .. } = &mut *pane;
    // A message that arrived is folded, unless it is one the person just sent from here: that opens with its body,
    // read from the store, as the send's own answer left it (DESIGN.md, "The composer", Sending).
    let user_id = reading.account.user_id.clone();
    change(column, viewport, cards, *newest_first, update, |row| {
        let open = crate::sending::sent_here(&user_id, row.id);
        card(&reading, row, open, name.clone(), showing)
    });
    // A card gone takes its body, its tools and what Go To listed of it.
    bodies.borrow_mut().retain(|(body, _)| !removed.contains(body));
    for id in &removed {
        reading.tools.forget_message(*id);
        reading.things.borrow_mut().remove(id);
    }
    let mut ids: Vec<u64> = cards.iter().filter(|card| !card.row.draft).map(|card| card.row.id).collect();
    if !*newest_first {
        ids.reverse();
    }
    messages.replace(ids);
}

/// The messages of `rows` the pane shows where it is read (`threads::in_place`), its line saying what is left out.
fn in_place(pane: &Pane, rows: Vec<MessageRow>) -> Vec<MessageRow> {
    let all = pane.all_shown.get();
    let (rows, left_out) = threads::in_place(rows, pane.seen, all);
    if left_out > 0 {
        let title = match pane.seen {
            threads::Seen::InTrash => "This conversation has messages outside Trash",
            _ => "This conversation has messages in Trash",
        };
        pane.trash_line.set_title(title);
        pane.trash_line.set_button_label(Some(if all { "Hide Messages" } else { "Show Messages" }));
    }
    pane.trash_line.set_revealed(left_out > 0);
    rows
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
        let newest = cards.iter().map(|card| card.row.time).max();
        let time = row.time;
        let made = make(row);
        // An older message come back (a move undone, the messages in Trash shown) goes in its place by time, unlit.
        if newest.is_some_and(|newest| time < newest) {
            let at = cards
                .iter()
                .position(|card| if newest_first { card.row.time < time } else { card.row.time > time })
                .unwrap_or(cards.len());
            let after = match cards.get(at) {
                Some(next) => next.widget.prev_sibling(),
                None => cards.last().map(|last| last.widget.clone()),
            };
            column.insert_child_after(&made.widget, after.as_ref());
            cards.insert(at, made);
            continue;
        }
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
        let way_out = if pane.window.is_viewer() { "Close" } else { "Back to the List" };
        let button = gtk::Button::builder().label(way_out).halign(gtk::Align::Center).build();
        button.add_css_class("pill");
        let window = pane.window.clone();
        button.connect_clicked(move |_| window.back_to_list());
        let page = crate::states::page("user-trash-symbolic", title, Some(description));
        page.set_child(Some(&button));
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

/// One message: its head, and when open its notices and body; a click on the head opens or folds it.
fn card(reading: &Reading, message: MessageRow, open: bool, account_name: Option<String>, showing: Showing) -> Card {
    let (window, account) = (&reading.window, &reading.account);
    let showing = Showing { background: crate::message_tools::remembered(&message.from), ..showing };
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
    let (head, answers) = head(window, account, &message, account_name, &marks, &reading.tools, move |shown| {
        if let Some(found) = &shown.lookalike {
            warning_text.set_label(&crate::pictures::lookalike_words(found));
            told.set_visible(true);
        }
    });
    card.append(&head);
    card.append(&warning);
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
    card.append(&body);
    // The answers' buttons show while the message is open, and never on a draft (a reply is never to a draft).
    if !message.draft {
        let answers = answers.clone();
        body.connect_visible_notify(move |body| answers.set_open(body.is_visible()));
    }

    let loaded = Rc::new(Cell::new(false));
    let shown = Shown::new(&body, open);
    let toggle = {
        let (reading, body, loaded, said) = (reading.clone(), body.clone(), Rc::clone(&loaded), head.downgrade());
        let id = message.id;
        move || {
            let opening = !body.is_visible();
            body.set_visible(opening);
            if let Some(head) = said.upgrade() {
                head.update_state(&[gtk::accessible::State::Expanded(Some(opening))]);
            }
            if !opening {
                return;
            }
            if !loaded.replace(true) {
                load(&reading, id, &shown, showing);
            } else if shown.filled.get() {
                // Shown again by the person: read as it shows, if it was not yet.
                reading.reads.shown(id, &body, false);
            }
        }
    };
    // What "N more unread messages" does for this card: open it if it is folded.
    let unfold: Rc<dyn Fn()> = {
        let (toggle, body) = (toggle.clone(), body.clone());
        Rc::new(move || {
            if !body.is_visible() {
                toggle();
            }
        })
    };
    let click = gtk::GestureClick::new();
    let toggling = toggle.clone();
    click.connect_released(move |gesture, _, _, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        toggling();
    });
    head.add_controller(click);
    head.add_controller(reading.tools.drag_source(message.id));
    head.add_css_class("cera-focus-ring");
    head_keys(&head, toggle.clone());
    if open {
        toggle();
    }
    Card { row, widget: card.upcast(), head, marks, unfold }
}

/// Makes `head` a stop of the keyboard: Return unfolds a folded message and folds an open one (`toggle`); Space is the
/// pane's (a screen down), as in a page, and the arrows are the pane's too.
fn head_keys(head: &gtk::Widget, toggle: impl Fn() + 'static) {
    head.set_focusable(true);
    let key = gtk::EventControllerKey::new();
    key.connect_key_pressed(move |_, key, _, _| {
        if matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter) {
            toggle();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    head.add_controller(key);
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
    tools: &Tools,
    told: impl Fn(&crate::pictures::Shown) + 'static,
) -> (gtk::Widget, Answers) {
    // The sender by a card's name where their address is on one (`cera_core::card_names`), else by the name the
    // message gives; the address beside it whenever a name shows. Both follow a card renamed, added or deleted.
    let user_id = account.user_id.clone();
    let names = crate::card_names::get();
    let shown_name = names.name(Some(&user_id), &message.from_name, &message.from);
    let name = if shown_name.is_empty() { message.from.clone() } else { shown_name };
    let avatar = crate::pictures::avatar(40, crate::pictures::Ground::Card);
    avatar.set_valign(gtk::Align::Start);
    crate::pictures::show(&avatar, account, message, &name, told);
    let sender = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    sender.add_css_class("heading");
    let address = gtk::Label::builder().label(message.from.as_str()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    address.add_css_class("dimmed");
    {
        let (address, avatar, given, from, user_id) = (address.clone(), avatar.clone(), message.from_name.clone(), message.from.clone(), user_id.clone());
        crate::card_names::follow(&sender, move |sender, names| {
            let shown = names.name(Some(&user_id), &given, &from);
            let name = if shown.is_empty() { &from } else { &shown };
            sender.set_label(name);
            crate::pictures::rename(&avatar, name);
            address.set_visible(!shown.is_empty());
        });
    }
    let first = gtk::Box::builder().spacing(6).build();
    first.append(&sender);
    first.append(&address);
    let sender_button = crate::person_popover::sender_button(window, account, account_name.as_deref(), message, &first);
    sender_button.set_halign(gtk::Align::Start);
    let to = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    {
        let (row, user_id) = (message.clone(), user_id.clone());
        crate::card_names::follow(&to, move |to, names| {
            let people = names.recipients(Some(&user_id), &row);
            to.set_label(&if people.is_empty() { String::new() } else { format!("to {people}") });
            to.set_visible(!people.is_empty());
        });
    }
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
    // The recipients' line has the message's buttons (the light or dark switch and the "…" menu) at its far end,
    // under the date (`message_tools`), so the sender's line keeps its room.
    let buttons = gtk::Box::builder().build();
    let tools_here = tools.head_buttons(message);
    buttons.append(&tools_here.answers.shown);
    for button in tools_here.widgets {
        buttons.append(&button);
    }
    let answers = tools_here.answers;
    // The date's corner: the account's name where several show, the marks (a dot while unread, a star while starred,
    // each changing in place), then the date.
    let corner = gtk::Box::builder().spacing(12).build();
    let account_label = account_name.clone();
    if let Some(name) = account_name {
        // An account is often named by its address, as long as the sender's: shortened like the sender's when the
        // pane is narrow, so the line never asks for more than the pane has (the date and the window's own buttons
        // pushed out of sight on KDE Plasma at the default width, 2026-12-29).
        let account = gtk::Label::builder().label(name.as_str()).ellipsize(gtk::pango::EllipsizeMode::Middle).tooltip_text(name.as_str()).build();
        account.add_css_class("dimmed");
        account.add_css_class("caption");
        corner.append(&account);
    }
    let flags = gtk::Box::builder().spacing(6).valign(gtk::Align::Start).build();
    flags.append(&marks.unread);
    flags.append(&marks.starred);
    corner.append(&flags);
    let when = gtk::Label::new(Some(&when(message.time)));
    when.add_css_class("dimmed");
    when.add_css_class("numeric");
    corner.append(&when);
    let line = lay_out_head(&avatar, &sender_button, &recipients, &corner, &buttons);
    // A card too narrow for the answers lets them go: the "…" menu holds the same three.
    let fitted = crate::header_fit::fit_head(&line, &answers.fold);
    // Where several accounts show, the account's tint is a bar at the head's leading edge, the list rows' bar, and
    // never the colour of any text of the head (DESIGN.md, "Accounts"). The head is what has the focus, so a screen
    // reader hears it as a button that opens and folds the message, by its sender, subject and time (`head_keys`
    // keeps its expanded state).
    let marked = gtk::Overlay::builder().child(&fitted).accessible_role(gtk::AccessibleRole::Button).build();
    marked.update_property(&[gtk::accessible::Property::Label(&head_words(&name, &message.subject, &when.label()))]);
    marked.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
    let mark = crate::list_row::head_mark(&marked);
    crate::list_row::show_mark(&mark, account_label.as_deref().and_then(crate::account_names::tint_of_label));
    (marked.upcast(), answers)
}

/// What a screen reader hears on a head: who it is from, its subject where it has one, and when.
fn head_words(name: &str, subject: &str, when: &str) -> String {
    if subject.trim().is_empty() { format!("From {name}, {when}") } else { format!("From {name}, {subject}, {when}") }
}

/// The head's grid: the avatar beside two lines, the sender with the date's `corner` at its far end, and the
/// `recipients` with the message's `buttons` at its far end, so the buttons sit under the date, their right edge at the
/// date's, at every width (DESIGN.md, "The conversation": the "…" floated left of the date's edge while it ended the
/// recipients' column, seen 2026-12-29).
pub(crate) fn lay_out_head(avatar: &impl IsA<gtk::Widget>, sender: &impl IsA<gtk::Widget>, recipients: &impl IsA<gtk::Widget>, corner: &impl IsA<gtk::Widget>, buttons: &impl IsA<gtk::Widget>) -> gtk::Grid {
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(2).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    avatar.set_valign(gtk::Align::Start);
    grid.attach(avatar, 0, 0, 1, 2);
    sender.set_hexpand(true);
    grid.attach(sender, 1, 0, 1, 1);
    recipients.set_hexpand(true);
    recipients.set_valign(gtk::Align::Center);
    grid.attach(recipients, 1, 1, 1, 1);
    corner.set_halign(gtk::Align::End);
    corner.set_valign(gtk::Align::Start);
    grid.attach(corner, 2, 0, 1, 1);
    buttons.set_halign(gtk::Align::End);
    buttons.set_valign(gtk::Align::Center);
    grid.attach(buttons, 2, 1, 1, 1);
    grid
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
    let label = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(36).build();
    // By a card's name where their address is on one, else the name the message gives, else the address; following a
    // card renamed.
    {
        let (person, user_id) = (person.clone(), account.user_id.clone());
        crate::card_names::follow(&label, move |label, names| {
            let shown = names.name(Some(&user_id), &person.name, &person.address);
            let shown = if shown.is_empty() { person.address.clone() } else { shown };
            label.set_label(&if last { shown } else { format!("{shown},") });
        });
    }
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
    window.note(account, error);
    let page = crate::states::page(
        if offline { "network-offline-symbolic" } else { "dialog-warning-symbolic" },
        if offline { "Offline" } else { "The Message Could Not Open" },
        Some(&open_words(error)),
    );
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

/// A card's body area and what it keeps across the body's loads: the web view, made once, and which load is the
/// latest, so a load overtaken by another (a reload while one was under way, Load pressed twice) adds nothing. The area
/// is held weakly: the buttons that load the body again are in it.
#[derive(Clone)]
struct Shown {
    area: glib::WeakRef<gtk::Box>,
    slot: Slot,
    loads: Rc<Cell<u64>>,
    /// A body has been shown in it.
    filled: Rc<Cell<bool>>,
    /// The opening opened it, not the person (`Reads::leave_opening`).
    by_opening: bool,
}

impl Shown {
    fn new(area: &gtk::Box, by_opening: bool) -> Self {
        Self { area: area.downgrade(), slot: Slot::default(), loads: Rc::default(), filled: Rc::default(), by_opening }
    }

    /// A new load: its number, the latest from now on.
    fn next(&self) -> u64 {
        self.loads.set(self.loads.get() + 1);
        self.loads.get()
    }

    /// Whether load `load` is still the latest: what it adds is wanted.
    fn latest(&self, load: u64) -> bool {
        self.loads.get() == load
    }

    /// What a late part of load `load` asks before it adds anything (the files, the invitation): held weakly, as it may
    /// outlive the card.
    fn still(&self, load: u64) -> impl Fn() -> bool + 'static {
        let (loads, area) = (Rc::downgrade(&self.loads), self.area.clone());
        move || loads.upgrade().is_some_and(|loads| loads.get() == load) && area.upgrade().is_some()
    }
}

/// Opens the body as `showing` says (when its turn comes among the conversation's four at once) and puts it in the
/// card, with its notices above and the quote's button below. Only the latest load of a card shows: an earlier one
/// that answers after it adds nothing.
fn load(reading: &Reading, id: u64, shown: &Shown, showing: Showing) {
    let (reading, shown) = (reading.clone(), shown.clone());
    let this = shown.next();
    let (account, fetching) = (Arc::clone(&reading.account), reading.fetching.clone());
    tasks::run(async move { fetching.open(&account, id, showing).await }, move |opened| {
        // The pane was closed before this body's turn: nothing was asked.
        let Some(opened) = opened else { return };
        if !shown.latest(this) {
            return;
        }
        let Some(area) = shown.area.upgrade() else { return };
        while let Some(child) = area.first_child() {
            area.remove(&child);
        }
        match opened {
            Ok(opened) => {
                let reload = {
                    let (reading, shown) = (reading.clone(), shown.clone());
                    move |showing: Showing| load(&reading, id, &shown, showing)
                };
                let edit = {
                    let (window, account) = (reading.window.clone(), Arc::clone(&reading.account));
                    move || edit_scheduled(&window, &account, id)
                };
                fill(&reading, &area, &shown.slot, id, opened, showing, reload, edit);
                shown.filled.set(true);
                reading.reads.shown(id, &area, shown.by_opening);
                // An invitation's card above the body (DESIGN.md, "Moving between the windows", 2): read afresh the
                // first time this pane shows the message, kept when its body is shown again.
                let afresh = !std::mem::replace(&mut reading.things.borrow_mut().entry(id).or_default().calendar_read, true);
                crate::invitation_card::add(&reading.account, id, &area, afresh, shown.still(this));
                // Its files, as cards under the body (`attachments`).
                let things = Rc::clone(&reading.things);
                crate::attachments::add(&reading.window, &reading.account, id, &area, shown.still(this), move |files| {
                    things.borrow_mut().entry(id).or_default().files = files;
                });
            }
            Err(error) => {
                reading.window.note(&reading.account, &error);
                let label = gtk::Label::builder()
                    .label(format!("The message could not open: {}", open_words(&error)))
                    .wrap(true)
                    .xalign(0.0)
                    .margin_start(12)
                    .margin_end(12)
                    .margin_bottom(12)
                    .build();
                area.append(&label);
                // Where trying again can help (offline, Proton busy or stopped by the guard), the way to, in Go To and
                // the "…" menu too ("Open the Message Again").
                reading.tools.offer(id, &area, Vec::new());
                if retry_helps(&error) {
                    let again = gtk::Button::builder().label("Try Again").halign(gtk::Align::Start).margin_start(12).margin_bottom(12).build();
                    {
                        let (reading, shown) = (reading.clone(), shown.clone());
                        again.connect_clicked(move |_| load(&reading, id, &shown, showing));
                    }
                    {
                        let (try_again, weak) = (again.downgrade(), reading.tools.clone());
                        let retry: Rc<dyn Fn()> = Rc::new(move || {
                            if let Some(again) = try_again.upgrade() {
                                again.emit_clicked();
                            }
                        });
                        weak.offer(id, &area, vec![(BodyAct::TryAgain, retry)]);
                    }
                    area.append(&again);
                    // Offline, once the account is back, still shown: it tries by itself, once.
                    if matches!(error, MailError::Proton(cera_core::problem::Problem::Offline)) {
                        try_again_when_back(&reading.account, &again, None);
                    }
                }
            }
        }
    });
}

/// How a card says its body crashed WebKit on the CPU, and whether it offers Try Again: once, and not again for a body
/// that crashed twice.
fn crash_words(crash: Crash) -> (&'static str, bool) {
    match crash {
        Crash::First => ("This message could not be shown.", true),
        Crash::Again => ("This message could not be shown, and trying again did not help.", false),
    }
}

/// The line in a card whose body crashed its web view: the words, and Try Again when it may help.
fn crash_row(crash: Crash, try_again: impl Fn() + 'static) -> gtk::Box {
    let (words, offer) = crash_words(crash);
    let row = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_bottom(12).build();
    row.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    let label = gtk::Label::builder().label(words).xalign(0.0).hexpand(true).wrap(true).build();
    row.append(&label);
    if offer {
        let button = gtk::Button::with_label("Try Again");
        button.add_css_class("flat");
        button.connect_clicked(move |_| try_again());
        row.append(&button);
    }
    row
}

#[allow(clippy::too_many_arguments)]
fn fill(
    reading: &Reading,
    area: &gtk::Box,
    slot: &Slot,
    id: u64,
    opened: Opened,
    showing: Showing,
    reload: impl Fn(Showing) + Clone + 'static,
    edit: impl Fn() + Clone + 'static,
) {
    reading.tools.shown(id, showing, opened.light, Rc::new(reload.clone()));
    let on_window = opened.on_window();
    // A message that offers Unsubscribe makes the command, its menu entry and Go To's row appear, whatever notices
    // are shown; once unsubscribed they go.
    reading.window.offer_unsubscribe(id, opened.notices.iter().any(|notice| matches!(notice, Notice::Unsubscribe { already: false })));
    for line in cera_core::bodies::notice_lines(&opened.notices) {
        let (text, buttons) = line_words(&line);
        let row = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_bottom(6).build();
        let label = gtk::Label::builder().label(text).xalign(0.0).hexpand(true).wrap(true).build();
        label.add_css_class("dimmed");
        row.append(&label);
        if let NoticeLine::One(notice) = &line {
            // A scheduled message of one's own: Edit takes it out of Scheduled into the composer (DESIGN.md, "The
            // composer").
            if matches!(notice, Notice::ScheduledSend(_)) {
                let button = gtk::Button::with_label("Edit…");
                button.add_css_class("flat");
                let edit = edit.clone();
                button.connect_clicked(move |_| edit());
                row.append(&button);
            }
            // What the notice does at Proton (Not Spam, Unsubscribe): `crate::sender`.
            if let Some((name, act)) = crate::sender::notice_button(notice) {
                let button = gtk::Button::with_label(name);
                button.add_css_class("flat");
                let (window, account, reload) = (reading.window.clone(), Arc::clone(&reading.account), reload.clone());
                button.connect_clicked(move |_| {
                    let reload = reload.clone();
                    act(&window, &account, id, Rc::new(move || reload(showing)));
                });
                row.append(&button);
            }
        }
        for (name, change) in buttons {
            let button = gtk::Button::with_label(name);
            button.add_css_class("flat");
            let (reload, next) = (reload.clone(), change(showing));
            button.connect_clicked(move |_| reload(next));
            row.append(&button);
        }
        area.append(&row);
    }
    // What the body offers besides its files and links, for its "…" menu and Go To's rows (`message_tools`): the
    // notices' Load and Show, and Show or Hide Quoted Text.
    {
        let offer = |act: BodyAct, next: Showing| -> (BodyAct, Rc<dyn Fn()>) {
            let reload = reload.clone();
            (act, Rc::new(move || reload(next)))
        };
        let mut offers = Vec::new();
        if opened.notices.contains(&Notice::RemoteContentHidden) {
            offers.push(offer(BodyAct::LoadRemote, LOAD_REMOTE(showing)));
        }
        if opened.notices.contains(&Notice::EmbeddedImagesHidden) {
            offers.push(offer(BodyAct::ShowPictures, SHOW_PICTURES(showing)));
        }
        if opened.quote {
            offers.push(if opened.quote_hidden {
                offer(BodyAct::ShowQuote, Showing { quote: true, ..showing })
            } else {
                offer(BodyAct::HideQuote, Showing { quote: false, ..showing })
            });
        }
        // The shield's popover, which the tools follow from the store once the body shows.
        offers.push((BodyAct::Trackers, reading.tools.shield_opener(id)));
        reading.tools.offer(id, area, offers);
    }
    let frame = crate::body_view::BodyHolder::new();
    frame.set_margin_start(12);
    frame.set_margin_end(12);
    area.append(&frame);
    // Said when the body crashes WebKit on the CPU; hidden until then.
    let crashed = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
    area.append(&crashed);
    let (link_warnings, suspect) = (opened.link_warnings, opened.suspect);
    // What Go To lists of this message: the addresses its body links to (the files come when they are read).
    {
        let mut things = reading.things.borrow_mut();
        let thing = things.entry(id).or_default();
        thing.links = cera_core::links::links_in(&opened.html).into_iter().map(|(href, _)| href).collect();
        thing.warnings = link_warnings.clone();
        thing.suspect = suspect;
    }
    // A body on the window's background has its links in the window's own link colour, in each style
    // (`cera_core::backgrounds::window_links`).
    let html = if on_window { window_links(&opened.html) } else { opened.html };
    // The web view is made when the body is near the visible part of the pane, and at once when it was made before
    // (a reload): a long thread costs what is seen. Until then the card holds the body's height.
    // Held by the timer that waits for the body to come near, so the widgets weakly: a card left lets the timer stop.
    let place = {
        let (reading, slot, frame, crashed, area) = (reading.clone(), Rc::clone(slot), frame.downgrade(), crashed.downgrade(), area.downgrade());
        let html = html.clone();
        move || {
            let (Some(frame), Some(crashed), Some(area)) = (frame.upgrade(), crashed.upgrade(), area.upgrade()) else { return };
            let made = slot.borrow().clone();
            let view = made.unwrap_or_else(|| {
                let view = BodyView::new(reading.window.window(), Arc::clone(&reading.account), id);
                reading.bodies.borrow_mut().push((id, view.clone()));
                slot.replace(Some(view.clone()));
                view
            });
            view.set_links(link_warnings, suspect);
            frame.set_height_request(-1);
            put_body(&view, &frame, &crashed, reading.tools.offering(id, BodyAct::TryAgain));
            let area = area.downgrade();
            view.show(html, move |why| {
                if let Some(area) = area.upgrade() {
                    area.append(&gtk::Label::new(Some(&format!("The message cannot be shown safely: {why}"))));
                }
            });
        }
    };
    if slot.borrow().is_some() {
        place();
    } else {
        let window_height = reading.window.window().height();
        if let Some(height) = crate::body_view::reserved_height(&reading.account.user_id, id, html.len(), window_height) {
            frame.set_height_request(height);
        }
        when_near(&reading.viewport, frame.upcast_ref(), &reading.fetching.closed, place);
    }
    // The quoted text of earlier messages, left out until asked for, and left out again on Hide Quoted Text.
    if opened.quote {
        let shown = !opened.quote_hidden;
        let label = if shown { "Hide Quoted Text" } else { "Show Quoted Text" };
        let button = gtk::Button::builder().label(label).halign(gtk::Align::Start).margin_start(12).margin_top(6).build();
        button.add_css_class("flat");
        button.connect_clicked(move |_| reload(Showing { quote: !shown, ..showing }));
        area.append(&button);
    }
    // The card's foot.
    area.append(&gtk::Box::builder().height_request(12).build());
}

/// Puts the body `view` in `frame`, and says in `crashed` when its web process crashes, with Try Again where it may
/// help, given to `offering` too while it shows, for Go To's row and the "…" menu ("Open the Message Again", as after
/// a body that failed to load). The view's own crash handler holds these weakly: the frame holds the view.
fn put_body(view: &BodyView, frame: &crate::body_view::BodyHolder, crashed: &gtk::Box, offering: impl Fn(Option<Rc<dyn Fn()>>) + 'static) {
    view.place_in(frame);
    let (retry, frame, crashed, offering) = (Rc::new(view.retrier()), frame.downgrade(), crashed.downgrade(), Rc::new(offering));
    view.when_crashed(move |crash| {
        let (Some(frame), Some(crashed)) = (frame.upgrade(), crashed.upgrade()) else { return };
        while let Some(child) = crashed.first_child() {
            crashed.remove(&child);
        }
        frame.set_visible(false);
        let again: Rc<dyn Fn()> = {
            let (retry, frame, crashed, offering) = (Rc::clone(&retry), frame.downgrade(), crashed.downgrade(), Rc::clone(&offering));
            Rc::new(move || {
                let (Some(frame), Some(crashed)) = (frame.upgrade(), crashed.upgrade()) else { return };
                offering(None);
                crashed.set_visible(false);
                frame.set_visible(true);
                retry();
            })
        };
        if crash_words(crash).1 {
            offering(Some(Rc::clone(&again)));
        }
        crashed.append(&crash_row(crash, move || again()));
        crashed.set_visible(true);
    });
}

/// `html`, a body drawn on the window's background, with its links in libadwaita's accent as text, light and dark.
fn window_links(html: &str) -> String {
    let accent = adw::StyleManager::default().accent_color();
    let rgb = |colour: gtk::gdk::RGBA| [colour.red(), colour.green(), colour.blue()].map(|channel| (channel * 255.0).round() as u8);
    cera_core::backgrounds::window_links(html, rgb(accent.to_standalone_rgba(false)), rgb(accent.to_standalone_rgba(true)))
}

/// Whether a body at `top` (its `height` tall) in the pane's content is within one screen of what `value` and `page`
/// show: above it, below it, or in it.
fn within_reach(top: f64, height: f64, value: f64, page: f64) -> bool {
    page > 0.0 && top + height >= value - page && top <= value + 2.0 * page
}

/// Calls `make` once, when `widget` comes within one screen of the visible part of the pane (at once if it is), watching
/// every fifth of a second until then, and giving up for good when the widget is gone (its card left, or its body shown
/// again) or the pane is `closed`. A thread of sixty unread messages makes the web views of the few seen, not sixty.
fn when_near(viewport: &glib::WeakRef<gtk::Viewport>, widget: &gtk::Widget, closed: &Arc<AtomicBool>, make: impl FnOnce() + 'static) {
    let near = |viewport: &gtk::Viewport, widget: &gtk::Widget| {
        let (Some(adjustment), Some(child)) = (viewport.vadjustment(), viewport.child()) else { return true };
        let Some(top) = widget.compute_point(&child, &gtk::graphene::Point::zero()) else { return false };
        within_reach(f64::from(top.y()), f64::from(widget.height()), adjustment.value(), adjustment.page_size())
    };
    let Some(shown) = viewport.upgrade() else { return };
    if near(&shown, widget) {
        return make();
    }
    let make = Cell::new(Some(make));
    let (viewport, widget, closed) = (viewport.clone(), widget.downgrade(), Arc::clone(closed));
    glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
        let (Some(viewport), Some(widget)) = (viewport.upgrade(), widget.upgrade()) else { return glib::ControlFlow::Break };
        // The pane folded away to the list keeps waiting: shown again as it was, its bodies still come as they near.
        if closed.load(Ordering::Relaxed) {
            return glib::ControlFlow::Break;
        }
        if !near(&viewport, &widget) {
            return glib::ControlFlow::Continue;
        }
        if let Some(make) = make.take() {
            make();
        }
        glib::ControlFlow::Break
    });
}

/// "N more unread messages" in the column where the folded unread ones are, the first of them in the column's order:
/// one click opens them all, and the row goes. Each opens through the same turns as any other body, four at a time.
fn more_row(column: &gtk::Box, cards: &[Card], folded: &[u64], newest_first: bool) {
    let mut unfolding: Vec<&Card> = cards.iter().filter(|card| folded.contains(&card.row.id)).collect();
    // In the column's order.
    if !newest_first {
        unfolding.sort_by_key(|card| card.row.time);
    } else {
        unfolding.sort_by_key(|card| std::cmp::Reverse(card.row.time));
    }
    let Some(first) = unfolding.first().map(|card| card.widget.clone()) else { return };
    let opens: Vec<Rc<dyn Fn()>> = unfolding.iter().map(|card| Rc::clone(&card.unfold)).collect();
    let words = if opens.len() == 1 { "1 more unread message".to_owned() } else { format!("{} more unread messages", opens.len()) };
    let button = gtk::Button::builder().label(words).build();
    button.add_css_class("flat");
    button.add_css_class("cera-more-unread");
    button.update_property(&[gtk::accessible::Property::Description("Opens the unread messages that are folded")]);
    let column_weak = column.downgrade();
    button.connect_clicked(move |button| {
        for open in &opens {
            open();
        }
        if let Some(column) = column_weak.upgrade() {
            column.remove(button);
        }
    });
    column.insert_child_after(&button, first.prev_sibling().as_ref());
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

/// A line of notices' words, and its buttons with what each changes: remote content and pictures hidden together are
/// one line with Load and Show (`cera_core::bodies::notice_lines`).
fn line_words(line: &NoticeLine) -> (String, Vec<(&'static str, Change)>) {
    match line {
        NoticeLine::One(notice) => {
            let (text, button) = words(notice);
            (text, button.into_iter().collect())
        }
        NoticeLine::Hidden => (
            "Remote content and pictures in this message are hidden".into(),
            vec![("Load", LOAD_REMOTE), ("Show", SHOW_PICTURES)],
        ),
    }
}

/// What Load does: the remote content shown.
const LOAD_REMOTE: Change = |showing| Showing { remote_content: Some(true), ..showing };
/// What Show does: the pictures inside the message shown.
const SHOW_PICTURES: Change = |showing| Showing { embedded_images: Some(true), ..showing };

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
        Notice::Unsubscribe { already: true } => ("Unsubscribed from this mailing list".into(), None),
        Notice::Unsubscribe { already: false } => ("This message is from a mailing list".into(), None),
        Notice::ScheduledSend(seconds) => (format!("Scheduled to send on {}", at(seconds)), None),
        Notice::Snoozed(seconds) => (format!("Snoozed until {}", at(seconds)), None),
        Notice::EmbeddedImagesHidden => ("Pictures in this message are hidden".into(), Some(("Show", SHOW_PICTURES))),
        Notice::RemoteContentHidden => ("Remote content is blocked".into(), Some(("Load", LOAD_REMOTE))),
        Notice::UnableToDecrypt => (
            "This message could not be decrypted: Cera does not have the key it was sealed with. What shows is the text as Proton has it.".into(),
            None,
        ),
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

/// The column's widest and where it starts to tighten, in pixels, at the person's text size: 900 and 700 at 100% and
/// below, growing above it, so a larger text keeps about as many words to a line and a wide screen is used. The pane
/// is the limit: a clamp is never wider than what it is given.
fn column_width(percentage: i32) -> (i32, i32) {
    let percentage = percentage.clamp(100, cera_core::preferences::MAX_MESSAGE_ZOOM);
    (900 * percentage / 100, 700 * percentage / 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_widens_with_the_text_size() {
        assert_eq!(column_width(100), (900, 700));
        assert_eq!(column_width(150), (1350, 1050));
        assert_eq!(column_width(300), (2700, 2100));
        assert_eq!(column_width(cera_core::preferences::MIN_MESSAGE_ZOOM), (900, 700), "a smaller text keeps the width");
    }

    /// Remote content and pictures hidden together are one line with both buttons, after Proton's verdict.
    #[test]
    fn hidden_content_is_one_line_with_both_buttons() {
        let notices = [Notice::RemoteContentHidden, Notice::EmbeddedImagesHidden, Notice::Spam { auto: true }];
        let lines = cera_core::bodies::notice_lines(&notices);
        assert_eq!(lines, [NoticeLine::One(Notice::Spam { auto: true }), NoticeLine::Hidden]);
        let (_, buttons) = line_words(&lines[1]);
        let names: Vec<&str> = buttons.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["Load", "Show"]);
        let shown = buttons.iter().fold(Showing::default(), |showing, (_, change)| change(showing));
        assert_eq!((shown.remote_content, shown.embedded_images), (Some(true), Some(true)));
    }

    fn row(id: u64) -> MessageRow {
        MessageRow {
            trashed: false,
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
            labels: Vec::new(),
            senders: Vec::new(),
            addressees: Vec::new(),
        }
    }

    fn plain(id: u64) -> Card {
        plain_from(row(id))
    }

    /// The message head's "…" sits under the date, its right edge at the date's, whether the pane is narrow or wide,
    /// the sender's line long or short (seen 2026-12-29: it ended the recipients' column, left of the date).
    #[test]
    fn the_heads_menu_sits_under_the_date_at_its_right_edge() {
        crate::gtk_test::run("the_heads_menu_sits_under_the_date_at_its_right_edge", || {
            for width in [360, 480, 700, 1000, 1400] {
                for sender in ["Jakob Hviid, PhD jakob@example.org", "A"] {
                    let avatar = adw::Avatar::new(40, Some("Jakob Hviid"), true);
                    let sender = gtk::Label::builder().label(sender).ellipsize(gtk::pango::EllipsizeMode::End).xalign(0.0).build();
                    let recipients = gtk::Label::builder().label("to Jakob Hviid, PhD").ellipsize(gtk::pango::EllipsizeMode::End).xalign(0.0).build();
                    let corner = gtk::Box::builder().spacing(12).build();
                    let when = gtk::Label::new(Some("27 Nov, 17:51"));
                    corner.append(&when);
                    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                    let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").build();
                    menu.add_css_class("flat");
                    menu.add_css_class("circular");
                    buttons.append(&menu);
                    let head = lay_out_head(&avatar, &sender, &recipients, &corner, &buttons);
                    let window = gtk::Window::builder().default_width(width).default_height(200).child(&head).build();
                    window.present();
                    let context = gtk::glib::MainContext::default();
                    let until = std::time::Instant::now() + std::time::Duration::from_millis(150);
                    while std::time::Instant::now() < until {
                        context.iteration(false);
                    }
                    let date = when.compute_bounds(&head).expect("the date is laid out");
                    let more = menu.compute_bounds(&head).expect("the menu is laid out");
                    let right = |bounds: &gtk::graphene::Rect| bounds.x() + bounds.width();
                    assert!((right(&date) - right(&more)).abs() < 1.0, "{width}: the menu ends at {} and the date at {}", right(&more), right(&date));
                    assert!(more.y() >= date.y() + date.height() - 1.0, "{width}: the menu is under the date");
                    let edge = head.width() as f32;
                    assert!((right(&date) - edge).abs() < 1.0, "{width}: the date ends at the head's edge ({} of {edge})", right(&date));
                    window.close();
                }
            }
        });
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

    /// A message that comes back (a move to Trash undone, the messages in Trash shown) goes in its place by time, not
    /// at the newest end, and is not lit as one that arrived.
    #[test]
    fn a_message_that_comes_back_goes_in_its_place() {
        crate::gtk_test::run("a_message_that_comes_back_goes_in_its_place", || {
            for newest_first in [true, false] {
                let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let viewport = gtk::Viewport::builder().child(&column).build();
                let mut cards: Vec<Card> = if newest_first { vec![plain(3), plain(1)] } else { vec![plain(1), plain(3)] };
                for card in &cards {
                    column.append(&card.widget);
                }
                let update = Update { removed: vec![], added: vec![row(2)], changed: vec![] };
                change(&column, &viewport, &mut cards, newest_first, update, plain_from);
                let order: Vec<u64> = cards.iter().map(|card| card.row.id).collect();
                assert_eq!(order, if newest_first { [3, 2, 1] } else { [1, 2, 3] });
                let shown = children(&column);
                assert_eq!(shown[1], cards[1].widget, "in the column's order too");
                assert!(!cards[1].widget.has_css_class("cera-arrived"), "not lit as new");
            }
        });
    }

    /// A long thread's unread messages that stay folded are behind one row, where the first of them is in the column;
    /// pressing it opens each of them and takes the row away.
    #[test]
    fn the_folded_unread_ones_are_behind_one_row_that_opens_them_all() {
        crate::gtk_test::run("the_folded_unread_ones_are_behind_one_row_that_opens_them_all", || {
            for newest_first in [true, false] {
                let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let opened: Rc<RefCell<Vec<u64>>> = Rc::default();
                let mut cards: Vec<Card> = (1..=6)
                    .map(|id| {
                        let mut card = plain(id);
                        let seen = Rc::clone(&opened);
                        card.unfold = Rc::new(move || seen.borrow_mut().push(id));
                        card
                    })
                    .collect();
                if newest_first {
                    cards.reverse();
                }
                for card in &cards {
                    column.append(&card.widget);
                }
                more_row(&column, &cards, &[2, 3], newest_first);
                let shown = children(&column);
                assert_eq!(shown.len(), 7);
                let row = shown.iter().find(|child| child.is::<gtk::Button>()).expect("the row").clone();
                let at = shown.iter().position(|child| *child == row).expect("in the column");
                // Before the first folded card in the column's order: the oldest one, 2, or the newest one, 3.
                let next = if newest_first { cards.iter().find(|card| card.row.id == 3) } else { cards.iter().find(|card| card.row.id == 2) };
                assert_eq!(shown[at + 1], next.expect("a card").widget);
                assert_eq!(row.downcast_ref::<gtk::Button>().and_then(|button| button.label()).as_deref(), Some("2 more unread messages"));
                row.downcast_ref::<gtk::Button>().expect("a button").emit_clicked();
                let mut done = opened.borrow().clone();
                done.sort_unstable();
                assert_eq!(done, [2, 3], "each folded unread message opened");
                assert_eq!(children(&column).len(), 6, "the row went");
            }
        });
    }

    /// The first crash offers Try Again; a second says it did not help and offers nothing.
    #[test]
    fn a_body_that_crashed_says_so_with_try_again_once() {
        assert_eq!(crash_words(Crash::First), ("This message could not be shown.", true));
        assert!(!crash_words(Crash::Again).1);
        crate::gtk_test::run("a_body_that_crashed_says_so_with_try_again_once", || {
            let tried = Rc::new(Cell::new(0));
            let counted = Rc::clone(&tried);
            let first = crash_row(Crash::First, move || counted.set(counted.get() + 1));
            let button = children(&first).into_iter().find_map(|child| child.downcast::<gtk::Button>().ok()).expect("Try Again");
            assert_eq!(button.label().as_deref(), Some("Try Again"));
            button.emit_clicked();
            assert_eq!(tried.get(), 1);
            let again = crash_row(Crash::Again, || {});
            assert!(children(&again).iter().all(|child| !child.is::<gtk::Button>()), "a body that crashed twice offers no more");
        });
    }

    /// A crash's Try Again is offered to Go To and the "…" menu as a failed load's is ("Open the Message Again"), and
    /// taken back once used; a second crash offers nothing.
    #[test]
    fn a_crashs_try_again_is_offered_beyond_the_pointer() {
        crate::gtk_test::run("a_crashs_try_again_is_offered_beyond_the_pointer", || {
            let window = gtk::Window::new();
            let (frame, crashed) = (crate::body_view::BodyHolder::new(), gtk::Box::new(gtk::Orientation::Vertical, 0));
            let view = BodyView::alone(&window);
            type Offered = Option<Rc<dyn Fn()>>;
            let offered: Rc<RefCell<Offered>> = Rc::default();
            let keeping = Rc::clone(&offered);
            put_body(&view, &frame, &crashed, move |what| {
                keeping.replace(what);
            });
            assert!(offered.borrow().is_none());
            view.crashed(Crash::First);
            let again = offered.borrow().clone().expect("Try Again offered");
            assert!(crashed.is_visible() && !frame.is_visible());
            again();
            assert!(offered.borrow().is_none(), "taken back once used");
            assert!(!crashed.is_visible() && frame.is_visible());
            view.crashed(Crash::Again);
            assert!(offered.borrow().is_none(), "a body that crashed twice offers no more");
        });
    }

    /// Whether a body gets its web view: within one screen above or below what is seen.
    #[test]
    fn a_body_gets_its_web_view_within_one_screen_of_what_is_seen() {
        // The pane shows 0 to 600 of a long column.
        assert!(within_reach(100.0, 300.0, 0.0, 600.0), "in the view");
        assert!(within_reach(1100.0, 300.0, 0.0, 600.0), "one screen below");
        assert!(!within_reach(1300.0, 300.0, 0.0, 600.0), "further below");
        assert!(!within_reach(300.0, 200.0, 2000.0, 600.0), "far above");
        assert!(within_reach(1500.0, 200.0, 2000.0, 600.0), "just above, one screen");
        assert!(!within_reach(0.0, 100.0, 0.0, 0.0), "no page yet: not laid out");
    }

    /// An undecryptable body's notice comes first, and says what happened.
    #[test]
    fn the_undecryptable_notice_comes_first_in_words() {
        let notices = [Notice::Spam { auto: true }, Notice::UnableToDecrypt, Notice::RemoteContentHidden];
        assert_eq!(cera_core::bodies::notice_lines(&notices)[0], NoticeLine::One(Notice::UnableToDecrypt));
        assert!(words(&Notice::UnableToDecrypt).0.contains("could not be decrypted"));
    }

    /// Reply and its kin answer the message with focus (its head, or anything in its body), else the newest.
    #[test]
    fn the_card_being_read_is_the_one_the_reading_line_falls_in() {
        // Three cards of 100 each with 12 between: tops 0, 112, 224, the column 324 high, the view 150.
        let cards = [(0.0, 100.0), (112.0, 100.0), (224.0, 100.0)];
        assert_eq!(card_at_line(&cards, 0.0, 150.0, 324.0), Some(0), "at the top, the first");
        assert_eq!(card_at_line(&cards, 60.0, 150.0, 324.0), Some(0), "its head still in sight near the top");
        assert_eq!(card_at_line(&cards, 90.0, 150.0, 324.0), Some(1), "its end passed the line: the next message is current");
        assert_eq!(card_at_line(&cards, 105.0, 150.0, 324.0), Some(1), "in the gap between two: the next");
        assert_eq!(card_at_line(&cards, 174.0, 150.0, 324.0), Some(2), "the very end: the last, though it never reaches the top");
        assert_eq!(card_at_line(&[], 0.0, 150.0, 0.0), None);
    }

    /// The window, its scrolled view, each card's (head, body, card) and the count of leaves.
    type TestPane = (gtk::Window, gtk::ScrolledWindow, Vec<(gtk::Widget, gtk::Widget, gtk::Widget)>, Rc<Cell<u32>>);

    /// A pane as the window makes it: three messages, the first two open (a body 500 high) and the third folded, each a
    /// head that takes the focus; the keys are the pane's. Returns what a test needs, and a count of Escapes heard.
    fn pane() -> TestPane {
        let (window, scrolled, cards, left) = pane_of(500);
        (window, scrolled, cards, left)
    }

    /// [`pane`] with bodies `body` high (none: a conversation that fits its view).
    fn pane_of(body: i32) -> TestPane {
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        let viewport = gtk::Viewport::builder().child(&column).scroll_to_focus(false).build();
        let scrolled = gtk::ScrolledWindow::builder().child(&viewport).hscrollbar_policy(gtk::PolicyType::Never).build();
        let cards: Vec<(gtk::Widget, gtk::Widget, gtk::Widget)> = (0..3)
            .map(|at| {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let head = gtk::Box::builder().height_request(60).build();
                head.append(&gtk::Label::new(Some(&format!("Message {at}"))));
                let body = gtk::Box::builder().height_request(body).visible(at < 2 && body > 0).build();
                card.append(&head);
                card.append(&body);
                column.append(&card);
                let shown = body.clone();
                head_keys(head.upcast_ref(), move || shown.set_visible(!shown.is_visible()));
                (card.upcast::<gtk::Widget>(), head.upcast::<gtk::Widget>(), body.upcast::<gtk::Widget>())
            })
            .collect();
        let window = gtk::Window::builder().default_width(500).default_height(400).child(&scrolled).build();
        let heads: Heads = {
            let cards = cards.clone();
            Rc::new(move || cards.iter().map(|(card, head, _)| (card.clone(), head.clone())).collect())
        };
        let left = Rc::new(Cell::new(0));
        let leaving = Rc::clone(&left);
        pane_keys(&scrolled, &viewport, heads, Rc::new(move || leaving.set(leaving.get() + 1)));
        window.present();
        crate::gtk_test::spin(std::time::Duration::from_millis(300));
        (window, scrolled, cards, left)
    }

    #[test]
    fn the_keys_scroll_the_message_and_the_ring_follows_what_is_read() {
        crate::gtk_test::run("the_keys_scroll_the_message_and_the_ring_follows_what_is_read", || {
            use crate::gtk_test::press;
            let none = gtk::gdk::ModifierType::empty();
            let (window, scrolled, cards, left) = pane();
            let focus = |window: &gtk::Window| gtk::prelude::GtkWindowExt::focus(window);
            let adjustment = scrolled.vadjustment();
            cards[0].1.grab_focus();
            assert_eq!(focus(&window).as_ref(), Some(&cards[0].1), "the first head has the ring");
            // Up and Down scroll a few lines; never past the top.
            assert!(press(&scrolled, gtk::gdk::Key::Down, none));
            assert!((adjustment.value() - LINE_STEP).abs() < 1.0, "a few lines: {}", adjustment.value());
            assert!(press(&scrolled, gtk::gdk::Key::Up, none));
            assert!(press(&scrolled, gtk::gdk::Key::Up, none));
            assert!(adjustment.value().abs() < 1.0, "the top is the least");
            // Space is a screen; Shift+Space a screen back.
            assert!(press(&scrolled, gtk::gdk::Key::space, none));
            assert!((adjustment.value() - adjustment.page_size() * SCREEN).abs() < 1.0, "a screen: {}", adjustment.value());
            assert!(press(&scrolled, gtk::gdk::Key::space, gtk::gdk::ModifierType::SHIFT_MASK));
            assert!(adjustment.value().abs() < 1.0);
            // Scrolled past the first message's head, then past its body: the next message is current, with the ring.
            while adjustment.value() < 560.0 {
                assert!(press(&scrolled, gtk::gdk::Key::Down, none));
            }
            assert_eq!(focus(&window).as_ref(), Some(&cards[1].1), "the second message is being read, its head has the ring");
            // End is the end of the conversation, the folded last message, current though it never reaches the top.
            assert!(press(&scrolled, gtk::gdk::Key::End, none));
            assert_eq!(focus(&window).as_ref(), Some(&cards[2].1), "the last message");
            // Return unfolds the folded message, and folds the open one.
            assert!(!cards[2].2.is_visible());
            assert!(press(&cards[2].1, gtk::gdk::Key::Return, none), "Return on a head");
            assert!(cards[2].2.is_visible(), "unfolded");
            crate::gtk_test::spin(std::time::Duration::from_millis(200));
            assert_eq!(focus(&window).as_ref(), Some(&cards[2].1), "unfolding changes the column's height, not what is being read: the ring stays");
            assert!(press(&cards[2].1, gtk::gdk::Key::Return, none));
            assert!(!cards[2].2.is_visible(), "folded again");
            // Space is no key of a head (it scrolls), so a head's Space never folds it.
            assert!(!press(&cards[2].1, gtk::gdk::Key::space, none));
            assert!(!cards[2].2.is_visible());
            // Home is the top, and Escape leaves for the list.
            assert!(press(&scrolled, gtk::gdk::Key::Home, none));
            assert_eq!(focus(&window).as_ref(), Some(&cards[0].1));
            assert_eq!(left.get(), 0);
            assert!(press(&scrolled, gtk::gdk::Key::Escape, none));
            assert_eq!(left.get(), 1, "Escape goes back to the list");
            // A short conversation has nothing to scroll: the arrows go from head to head instead.
            let (short, _, few, _) = pane_of(0);
            few[0].1.grab_focus();
            assert!(press(&short.child().and_downcast::<gtk::ScrolledWindow>().expect("the pane"), gtk::gdk::Key::Down, none));
            assert_eq!(focus(&short).as_ref(), Some(&few[1].1), "Down goes on to the next message");
            assert!(press(&short.child().and_downcast::<gtk::ScrolledWindow>().expect("the pane"), gtk::gdk::Key::Down, none));
            assert_eq!(focus(&short).as_ref(), Some(&few[2].1), "and to the folded one after it");
            assert!(press(&short.child().and_downcast::<gtk::ScrolledWindow>().expect("the pane"), gtk::gdk::Key::Down, none));
            assert_eq!(focus(&short).as_ref(), Some(&few[2].1), "the last stays");
            assert!(press(&short.child().and_downcast::<gtk::ScrolledWindow>().expect("the pane"), gtk::gdk::Key::Up, none));
            assert_eq!(focus(&short).as_ref(), Some(&few[1].1), "Up goes back");
            short.close();
            // Held keys are the window's (Alt+Down is the next message).
            assert!(!press(&scrolled, gtk::gdk::Key::Down, gtk::gdk::ModifierType::ALT_MASK));
            window.close();
        });
    }

    /// Space on a control in a message (a notice's button, an attachment's card) is the control's: the pane neither
    /// scrolls nor takes the focus from it. On a head it is still the pane's.
    #[test]
    fn space_on_a_focused_button_is_the_buttons() {
        crate::gtk_test::run("space_on_a_focused_button_is_the_buttons", || {
            use crate::gtk_test::press;
            let none = gtk::gdk::ModifierType::empty();
            let (window, scrolled, cards, _) = pane();
            let button = gtk::Button::with_label("Load");
            cards[0].2.downcast_ref::<gtk::Box>().expect("a body").append(&button);
            crate::gtk_test::spin(std::time::Duration::from_millis(100));
            assert!(button.grab_focus());
            let adjustment = scrolled.vadjustment();
            assert!(!press(&scrolled, gtk::gdk::Key::space, none), "Space goes on to the button");
            assert!(adjustment.value().abs() < 1.0, "nothing scrolled");
            assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(button.upcast_ref()), "the focus stays");
            assert!(press(&scrolled, gtk::gdk::Key::Down, none), "the arrows still scroll");
            cards[0].1.grab_focus();
            assert!(press(&scrolled, gtk::gdk::Key::space, none), "on a head, Space scrolls");
            window.close();
        });
    }

    /// A screen reader hears a head as who it is from, its subject and when.
    #[test]
    fn a_head_is_heard_by_sender_subject_and_time() {
        assert_eq!(head_words("Anna", "Lunch", "12:00"), "From Anna, Lunch, 12:00");
        assert_eq!(head_words("Anna", " ", "12:00"), "From Anna, 12:00", "no subject, none said");
    }

    /// An invitation's answers are found in its body while they can be given, and not while one is being sent.
    #[test]
    fn an_invitations_answers_are_found_while_they_can_be_given() {
        crate::gtk_test::run("an_invitations_answers_are_found_while_they_can_be_given", || {
            let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
            assert!(answers_in(&body).is_none());
            let card = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            let group = adw::ToggleGroup::new();
            card.append(&gtk::Label::new(Some("Attending?")));
            card.append(&group);
            body.append(&card);
            assert_eq!(answers_in(&body).as_ref(), Some(&group));
            group.set_sensitive(false);
            assert!(answers_in(&body).is_none(), "an answer being sent: none to give");
        });
    }

    #[test]
    fn the_message_with_focus_is_the_one_answered() {
        crate::gtk_test::run("the_message_with_focus_is_the_one_answered", || {
            let make = |inside: &gtk::Widget| {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
                card.append(inside);
                card.upcast::<gtk::Widget>()
            };
            let (head_a, body_a, head_b) = (gtk::Button::new(), gtk::Label::new(None), gtk::Button::new());
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let (first, second) = (make(head_a.upcast_ref()), make(head_b.upcast_ref()));
            let inner = gtk::Box::new(gtk::Orientation::Vertical, 0);
            inner.append(&body_a);
            first.downcast_ref::<gtk::Box>().expect("a box").append(&inner);
            column.append(&first);
            column.append(&second);
            let outside = gtk::Entry::new();
            column.append(&outside);
            let cards = [(10, first.clone()), (20, second.clone())];
            assert_eq!(message_with_focus(&cards, head_a.upcast_ref()), Some(10));
            assert_eq!(message_with_focus(&cards, body_a.upcast_ref()), Some(10), "a body's focus counts");
            assert_eq!(message_with_focus(&cards, head_b.upcast_ref()), Some(20));
            assert_eq!(message_with_focus(&cards, &second), Some(20));
            assert_eq!(message_with_focus(&cards, outside.upcast_ref()), None, "an inline reply's field is no message: the newest answers");
        });
    }

    /// A head's account tint is the list rows' bar at its leading edge, only where there is a tint, and colours no text.
    #[test]
    fn a_heads_tint_is_a_bar_at_its_leading_edge_and_never_text() {
        crate::gtk_test::run("a_heads_tint_is_a_bar_at_its_leading_edge_and_never_text", || {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(&crate::list_row::mark_style());
            gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().expect("a display"), &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            let tint = cera_core::account_names::Tint::ALL[0];
            for (tinted, name) in [(Some(tint), true), (None, false)] {
                let label = gtk::Label::new(Some("Work"));
                label.add_css_class("dimmed");
                let overlay = gtk::Overlay::builder().child(&label).build();
                let mark = crate::list_row::head_mark(&overlay);
                crate::list_row::show_mark(&mark, tinted);
                let window = gtk::Window::builder().default_width(400).default_height(120).child(&overlay).build();
                window.present();
                let context = gtk::glib::MainContext::default();
                let until = std::time::Instant::now() + std::time::Duration::from_millis(150);
                while std::time::Instant::now() < until {
                    context.iteration(false);
                }
                assert_eq!(mark.is_visible(), name, "the bar shows with a tint only");
                if name {
                    let bounds = mark.compute_bounds(&overlay).expect("the bar is laid out");
                    assert!(bounds.x().abs() < 1.0 && (bounds.width() - 3.0).abs() < 0.5, "a 3 pixel bar at the leading edge: {bounds:?}");
                }
                assert!(label.css_classes().iter().all(|class| !class.starts_with("cera-tint-")), "no text takes the tint");
                window.close();
            }
        });
    }

    fn plain_from(row: MessageRow) -> Card {
        Card { marks: Marks::new(&row), widget: gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(), head: gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(), row, unfold: Rc::new(|| {}) }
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

    /// A conversation left lets its web views go (finding 1 of the viewer's review): each body in its holder with the
    /// crash line wired as `fill` wires it, a button in the body holding the card's way to load it again, as Load and
    /// Show Quoted Text do, and a body far below waiting to come near. Left as `ConversationView`'s drop leaves it, every
    /// web view is finalized and the waiting stops.
    #[test]
    fn a_conversation_left_lets_its_web_views_go() {
        crate::gtk_test::run("a_conversation_left_lets_its_web_views_go", || {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let viewport = gtk::Viewport::builder().child(&column).build();
            let scrolled = gtk::ScrolledWindow::builder().child(&viewport).build();
            let window = gtk::Window::builder().default_width(500).default_height(400).child(&scrolled).build();
            let bodies: Bodies = Rc::default();
            let mut views = Vec::new();
            for at in 0..3 {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let area = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let frame = crate::body_view::BodyHolder::new();
                let crashed = gtk::Box::new(gtk::Orientation::Vertical, 0);
                area.append(&frame);
                area.append(&crashed);
                card.append(&area);
                column.append(&card);
                let view = BodyView::alone(&window);
                put_body(&view, &frame, &crashed, |_| {});
                bodies.borrow_mut().push((at, view.clone()));
                let shown = Shown::new(&area, true);
                shown.slot.replace(Some(view.clone()));
                let again = gtk::Button::with_label("Load");
                again.connect_clicked(move |_| {
                    let _ = shown.next();
                });
                area.append(&again);
                views.push(view.web_view().downgrade());
            }
            column.append(&gtk::Box::builder().height_request(5000).build());
            let far = crate::body_view::BodyHolder::new();
            column.append(&far);
            let closed = Arc::new(AtomicBool::new(false));
            let waiting = Rc::new(());
            let held = Rc::clone(&waiting);
            when_near(&viewport.downgrade(), far.upcast_ref(), &closed, move || drop(held));
            window.present();
            crate::gtk_test::spin(std::time::Duration::from_millis(400));
            assert!(views.iter().all(|view| view.upgrade().is_some()), "shown, the views are alive");
            assert_eq!(Rc::strong_count(&waiting), 2, "the body far below waits to come near");

            closed.store(true, Ordering::Relaxed);
            let_go(&bodies, &column);
            window.close();
            drop((window, scrolled, viewport, column, far));
            crate::gtk_test::spin(std::time::Duration::from_millis(600));
            for (at, view) in views.iter().enumerate() {
                assert!(view.upgrade().is_none(), "body {at}'s web view was let go");
            }
            assert!(bodies.borrow().is_empty());
            assert_eq!(Rc::strong_count(&waiting), 1, "the waiting for a body to come near stopped");
        });
    }

    /// The waiting for a body to come near ends when its card goes, though the pane stays (finding 16).
    #[test]
    fn a_body_that_will_never_come_near_stops_being_watched() {
        crate::gtk_test::run("a_body_that_will_never_come_near_stops_being_watched", || {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let viewport = gtk::Viewport::builder().child(&column).build();
            let scrolled = gtk::ScrolledWindow::builder().child(&viewport).build();
            let window = gtk::Window::builder().default_width(500).default_height(400).child(&scrolled).build();
            column.append(&gtk::Box::builder().height_request(5000).build());
            let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let frame = crate::body_view::BodyHolder::new();
            card.append(&frame);
            column.append(&card);
            let closed = Arc::new(AtomicBool::new(false));
            let waiting = Rc::new(());
            let held = Rc::clone(&waiting);
            let frame_weak = frame.downgrade();
            when_near(&viewport.downgrade(), frame.upcast_ref(), &closed, move || {
                // What `fill`'s `place` holds: the frame, weakly.
                let _ = frame_weak.upgrade();
                drop(held);
            });
            drop(frame);
            window.present();
            crate::gtk_test::spin(std::time::Duration::from_millis(400));
            assert_eq!(Rc::strong_count(&waiting), 2, "far below: waiting");
            column.remove(&card);
            drop(card);
            crate::gtk_test::spin(std::time::Duration::from_millis(500));
            assert_eq!(Rc::strong_count(&waiting), 1, "its card gone, the watch stopped");
            window.close();
        });
    }

    /// Only a card's latest load adds to it: an earlier one answering late, and the files and invitation read for it,
    /// add nothing (finding 8); nor does anything once the card is gone.
    #[test]
    fn only_the_latest_load_of_a_body_adds_to_it() {
        crate::gtk_test::run("only_the_latest_load_of_a_body_adds_to_it", || {
            let area = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let shown = Shown::new(&area, true);
            let first = shown.next();
            let first_still = shown.still(first);
            assert!(shown.latest(first) && first_still());
            let second = shown.next();
            assert!(!shown.latest(first), "overtaken by the reload");
            assert!(!first_still(), "the first load's files and invitation add nothing");
            assert!(shown.latest(second) && shown.still(second)());
            let second_still = shown.still(second);
            drop(area);
            assert!(!second_still(), "the card gone: nothing is added");
        });
    }

    /// What a test's reads sent, each send a list of messages.
    type Sent = Rc<RefCell<Vec<Vec<u64>>>>;

    /// Reads with `delay` that record what they send, and the pane's closed flag.
    fn reads(delay: Option<std::time::Duration>, leave_opening: bool) -> (Rc<Reads>, Sent, Rc<Cell<bool>>) {
        let sent: Sent = Rc::default();
        let closed: Rc<Cell<bool>> = Rc::default();
        let record = Rc::clone(&sent);
        let reads = Rc::new(Reads {
            delay,
            leave_opening,
            closed: Rc::clone(&closed),
            asked: RefCell::default(),
            due: RefCell::default(),
            send: Box::new(move |ids| record.borrow_mut().push(ids)),
        });
        (reads, sent, closed)
    }

    /// A message is read once it has shown for the delay, and only if it still shows then (V3, and ROADMAP's "A message
    /// is marked read as it is passed over"): one passed over, folded or left within the delay stays unread, and is
    /// read when shown again for long enough; those due together go as one; once read, it is not asked again in the
    /// pane (Mark as Unread while reading stays so); a reopen leaves what the opening showed, not what the person
    /// unfolds; Manually reads nothing.
    #[test]
    fn a_message_is_read_once_it_has_shown_for_the_delay() {
        crate::gtk_test::run("a_message_is_read_once_it_has_shown_for_the_delay", || {
            let delay = std::time::Duration::from_millis(300);
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let window = gtk::Window::builder().default_width(400).default_height(300).child(&column).build();
            let areas: Vec<gtk::Box> = (0..4).map(|_| gtk::Box::builder().height_request(20).build()).collect();
            for area in &areas {
                column.append(area);
            }
            window.present();
            crate::gtk_test::spin(std::time::Duration::from_millis(200));
            let wait = || crate::gtk_test::spin(delay + std::time::Duration::from_millis(250));

            let (reading, sent, closed) = reads(Some(delay), false);
            // Shown for the delay: read, two shown together in one request.
            reading.shown(1, &areas[0], true);
            reading.shown(2, &areas[1], false);
            wait();
            assert_eq!(*sent.borrow(), [vec![1, 2]], "both read, together");
            // Shown again after being read (a reload, Mark as Unread then unfolded): not asked again.
            reading.shown(1, &areas[0], false);
            wait();
            assert_eq!(sent.borrow().len(), 1);
            // Folded within the delay: stays unread; unfolded again for long enough: read.
            reading.shown(3, &areas[2], false);
            areas[2].set_visible(false);
            wait();
            assert_eq!(sent.borrow().len(), 1, "folded before its time: not read");
            areas[2].set_visible(true);
            reading.shown(3, &areas[2], false);
            wait();
            assert_eq!(sent.borrow().last(), Some(&vec![3]), "shown again for long enough: read");
            // Passed over: the pane left (the arrow keys, Go To's Next) within the delay.
            reading.shown(4, &areas[3], true);
            closed.set(true);
            wait();
            assert_eq!(sent.borrow().len(), 2, "passed over: not read");

            // A reopen leaves what the opening showed; what the person unfolds is read.
            let (reopened, sent, _) = reads(Some(delay), true);
            reopened.shown(1, &areas[0], true);
            reopened.shown(2, &areas[1], false);
            wait();
            assert_eq!(*sent.borrow(), [vec![2]]);

            // The window not showing the pane (folded away to the list): not read.
            let (hidden, sent, _) = reads(Some(delay), false);
            hidden.shown(1, &areas[0], true);
            column.set_visible(false);
            wait();
            assert!(sent.borrow().is_empty(), "the pane out of sight: not read");
            column.set_visible(true);

            // Manually: nothing, ever.
            let (manual, sent, _) = reads(None, false);
            manual.shown(1, &areas[0], true);
            wait();
            assert!(sent.borrow().is_empty());
            window.close();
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
