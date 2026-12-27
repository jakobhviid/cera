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
use cera_core::mail::MessageRow;
use gtk::glib;

use crate::body_view::BodyView;
use crate::mail_window::MailWindow;
use crate::tasks;

/// The pane's content; dropping it lets its views go.
pub struct ConversationView {
    widget: gtk::Stack,
    /// The messages' column, where an inline reply goes at the top.
    column: gtk::Box,
    /// The messages' local IDs, newest first, once read: what Reply answers.
    messages: Rc<RefCell<Vec<u64>>>,
    /// Every body made for this conversation, so a text size change reaches bodies already shown.
    bodies: Rc<RefCell<Vec<BodyView>>>,
    /// The newest message is at the top, so an inline reply goes there; oldest first, at the foot.
    newest_first: bool,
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
        widget.add_named(&scrolled, Some("messages"));
        // The empty column at once; the spinner only if the messages have not come after a moment, so a conversation
        // the store answers at once never flashes it (DESIGN.md, "The conversation").
        widget.set_visible_child_name("messages");
        let answered = Rc::new(Cell::new(false));
        crate::mail_window::spinner_unless_answered(&widget, &answered);

        let bodies: Rc<RefCell<Vec<BodyView>>> = Rc::default();
        let messages: Rc<RefCell<Vec<u64>>> = Rc::default();
        let (read_ids, kept_column) = (Rc::clone(&messages), column.clone());
        // A body re-wraps when the column's width changes, so it is measured again.
        {
            let bodies = Rc::clone(&bodies);
            scrolled.hadjustment().connect_page_size_notify(move |_| {
                for body in bodies.borrow().iter() {
                    body.measure();
                }
            });
        }

        let Opening { account, place, row, account_name } = opening;
        let preferences = crate::settings::get();
        let newest_first = preferences.newest_first;
        // The bodies keep their own light colours in the dark style where Preferences say so.
        let showing = Showing { light: !preferences.dark_backgrounds, ..Showing::default() };
        let (shown, window) = (widget.clone(), window.clone());
        let loading = Arc::clone(&account);
        let conversation = row.conversation;
        let id = row.id;
        let unread = row.unread;
        let alone = row.clone();
        let kept_bodies = Rc::clone(&bodies);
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
                    read_ids.replace(ids);
                    let mut target_card = None;
                    for (at, message) in messages.into_iter().enumerate() {
                        let open = at == newest || message.unread;
                        let card = card(&window, &account, message, open, account_name.clone(), &bodies, showing);
                        column.append(&card);
                        if Some(at) == target {
                            target_card = Some(card);
                        }
                    }
                    shown.set_visible_child_name("messages");
                    if let Some(card) = target_card {
                        scroll_to(&viewport, &card);
                    }
                    if unread && !skip_read && let Some(delay) = preferences.mark_read.delay() {
                        mark_read(&window, &shown, account, place, id, conversation, delay);
                    }
                }
                Ok(_) => {
                    answered.set(true);
                    shown.set_visible_child_name("loading");
                }
                Err(error) => {
                    let page = adw::StatusPage::builder()
                        .icon_name("dialog-warning-symbolic")
                        .title("The Message Could Not Open")
                        .description(error.to_string())
                        .build();
                    answered.set(true);
                    shown.add_named(&page, Some("failed"));
                    shown.set_visible_child_name("failed");
                }
            },
        );
        Self { widget, column: kept_column, messages, bodies: kept_bodies, newest_first }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.widget
    }

    /// The messages' local IDs, newest first; empty until read.
    pub fn messages(&self) -> Vec<u64> {
        self.messages.borrow().clone()
    }

    /// Applies a new text size to every body already made, without opening the conversation again.
    pub fn set_message_zoom(&self, percentage: i32) {
        for body in self.bodies.borrow().iter() {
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
    bodies: &Rc<RefCell<Vec<BodyView>>>,
    showing: Showing,
) -> gtk::Widget {
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    card.add_css_class("card");
    // A lookalike's warning (DESIGN.md, "Sender pictures", rule 3), under the head whether the message is open or not.
    let warning = gtk::Box::builder().spacing(6).margin_start(12).margin_end(12).margin_bottom(12).visible(false).build();
    warning.add_css_class("warning");
    warning.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    let warning_text = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build();
    warning.append(&warning_text);
    let told = warning.clone();
    let head = head(window, account, &message, account_name, move |shown| {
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
                bodies.borrow_mut().push(view.clone());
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
    card.upcast()
}

/// The head: the sender's picture, the sender by name with the address dim, who it went to, and when. The sender and
/// each recipient open the person popover (`person_popover`); `told` hears what the picture says, for the lookalike's
/// warning.
fn head(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    message: &MessageRow,
    account_name: Option<String>,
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
                    .label(format!("The message could not open: {error}"))
                    .wrap(true)
                    .xalign(0.0)
                    .margin_start(12)
                    .margin_end(12)
                    .margin_bottom(12)
                    .build();
                area.append(&label);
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

    #[test]
    fn load_and_show_change_only_their_part() {
        let (_, button) = words(&Notice::RemoteContentHidden);
        let (name, change) = button.expect("a button");
        assert_eq!(name, "Load");
        let next = change(Showing { quote: true, ..Showing::default() });
        assert_eq!(next, Showing { quote: true, remote_content: Some(true), ..Showing::default() });
    }
}
