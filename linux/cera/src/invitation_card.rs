//! An invitation in a message is a calendar card (DESIGN.md, "Moving between the windows", 2), above the message's
//! body: the event's title, its time in the person's zone, its place, its organiser and how many are invited, the
//! calendar it is in, and Accept, Maybe and Decline with the answer given chosen, and Show in Calendar. A cancellation
//! or an invitation that cannot be answered says why instead of offering the answers. An outside attendee's answer to
//! an event the person organizes is put into the event as the message opens, as the web mail app does, and the card
//! says it ("Anna accepted"). Under the time, where the event is timed, a strip of the person's own day around it,
//! read from the store only, with what overlaps outlined and said ("Overlaps “Design review”"); where its zone is not
//! the person's, the time there too. A cancellation still in the calendar offers Remove from Calendar, which mails no
//! one.
//!
//! What it shows is the core's (`OpenAccount::in_message`: the invitation read through the SDK's RSVP support, which
//! asks nothing of Proton for a message that is no invitation, else `apply_reply`), read once per opening of the
//! conversation and kept for the body shown again.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_calendar::invitee;
use cera_calendar::pane::Answer as Said;
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::{OwnCopy, Shown, Telling};
use cera_core::core::OpenAccount;
use cera_core::invitation_card as words;
use cera_core::invitations::{Answer, InMessage, Invitation, InvitationState, When};
use gtk::{gio, glib};

use crate::calendar::answers::{ANSWERS, answer_words, toast};
use crate::tasks;

/// The style class of a card while its answer is being given, sent and a little after: a message that arrives in the
/// thread meanwhile (the reply the answer makes) is put where it does not move the card (`conversation::arrive`).
const ANSWERING: &str = "cera-answering";

/// How long a card says it is answering after its answer went: the reply may reach the store a moment later.
const ANSWERING_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

/// Whether an invitation's card in `widget` (a message's card) is answering.
pub fn is_answering(widget: &gtk::Widget) -> bool {
    if widget.has_css_class(ANSWERING) {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(each) = child {
        if is_answering(&each) {
            return true;
        }
        child = each.next_sibling();
    }
    false
}

/// Says the card is no longer answering, a while from now.
fn answered_in_a_while(frame: &gtk::Box) {
    let frame = frame.downgrade();
    glib::timeout_add_local_once(ANSWERING_AFTER, move || {
        if let Some(frame) = frame.upgrade() {
            frame.remove_css_class(ANSWERING);
        }
    });
}

/// Reads message `id` as an invitation (or an answer to one) and, if it is, puts its card at the top of `area`: read
/// `afresh` the first time the conversation shows the message, and from what was read then when its body is shown
/// again (Load, Show Quoted Text, the light or dark switch, Not Spam), asking Proton nothing (`OpenAccount::in_message`).
/// Nothing is added once `still` says the body it was read for was shown again or left.
pub fn add(account: &Arc<OpenAccount>, id: u64, area: &gtk::Box, afresh: bool, still: impl Fn() -> bool + 'static) {
    let reading = Arc::clone(account);
    let (account, area) = (Arc::clone(account), area.downgrade());
    tasks::run(async move { reading.in_message(id, afresh).await.map_err(|error| error.to_string()) }, move |read| {
        let Some(area) = area.upgrade().filter(|_| still()) else { return };
        shown(&account, &area, read);
    });
}

/// Puts what message's calendar part was `read` as at the top of `area`.
fn shown(account: &Arc<OpenAccount>, area: &gtk::Box, read: Result<InMessage, String>) {
    match read {
        Ok(InMessage::Invitation(invitation)) => {
            let card = card(account, *invitation);
            area.prepend(&card);
        }
        Ok(InMessage::Reply(reply)) => {
            if let Some(line) = reply_line(&reply) {
                area.prepend(&line);
            }
        }
        Ok(InMessage::Nothing) => {}
        Err(why) => glib::g_warning!("cera", "The message's invitation could not be read: {why}"),
    }
}

/// "Anna accepted" for an answer the event holds now.
fn reply_line(reply: &cera_core::calendar::Reply) -> Option<gtk::Widget> {
    let label = gtk::Label::builder().label(words::reply_line(reply)?).xalign(0.0).wrap(true).build();
    let line = gtk::Box::builder().spacing(8).margin_start(12).margin_end(12).margin_bottom(8).build();
    line.append(&gtk::Image::from_icon_name("x-office-calendar-symbolic"));
    line.append(&label);
    Some(line.upcast())
}

/// The clock as the window writes it, for the core's words.
fn clock(time: jiff::civil::Time) -> String {
    crate::calendar::clock_text(time)
}

/// What a card holds besides what it draws: the invitation as it stands, what the store says of the person's own copy
/// (`OpenAccount::invitation_own_copy`: what an update changed, the note Proton holds), and the note's field.
struct Card {
    invitation: RefCell<Invitation>,
    own: RefCell<OwnCopy>,
    /// What was typed in Reply with a Note's field and not sent, kept for the next time it opens.
    typed: RefCell<Option<String>>,
    noting: Noting,
}

/// Reply with a Note's field while it is open: the card's answers choose the answer for Send rather than send it.
#[derive(Default)]
struct Noting {
    open: Cell<bool>,
    chosen: Cell<Option<Answer>>,
    /// Says again whether Send may go, once the answer chosen changes.
    heard: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Noting {
    /// The card's answers chose `answer`: kept for Send while the field is open (true), else sent as ever.
    fn chose(&self, answer: Answer) -> bool {
        if !self.open.get() {
            return false;
        }
        self.chosen.set(Some(answer));
        let heard = self.heard.borrow().clone();
        if let Some(heard) = heard {
            heard();
        }
        true
    }
}

fn said(answer: Answer) -> Said {
    match answer {
        Answer::Yes => Said::Going,
        Answer::Maybe => Said::Maybe,
        Answer::No => Said::NotGoing,
    }
}

/// The card for `invitation`.
fn card(account: &Arc<OpenAccount>, invitation: Invitation) -> gtk::Widget {
    let frame = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_start(12).margin_end(12).margin_bottom(12).build();
    frame.add_css_class("card");
    frame.add_css_class("cera-invitation");
    let asking = invitation.clone();
    let card = Rc::new(Card { invitation: RefCell::new(invitation), own: RefCell::default(), typed: RefCell::default(), noting: Noting::default() });
    fill(account, &frame, &card);
    // What an update changed and the note Proton holds, from the store (no request): drawn once read.
    let reading = Arc::clone(account);
    let (account, weak) = (Arc::clone(account), frame.downgrade());
    tasks::run(async move { reading.invitation_own_copy(&asking).await }, move |own| {
        let (Some(frame), Ok(own)) = (weak.upgrade(), own) else { return };
        if own == OwnCopy::default() || *card.own.borrow() == own {
            return;
        }
        card.own.replace(own);
        if !card.noting.open.get() {
            fill(&account, &frame, &card);
        }
    });
    frame.upcast()
}

/// Draws the card from what `card` says now.
fn fill(account: &Arc<OpenAccount>, frame: &gtk::Box, card: &Rc<Card>) {
    // The card is drawn again from what it says now, which takes away the button the person pressed: the focus goes
    // back to the answer chosen (the events flow review, D10), as it would on a card that changed in place.
    let focused = has_focus(frame);
    while let Some(child) = frame.first_child() {
        frame.remove(&child);
    }
    let invitation = card.invitation.borrow().clone();
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    let title = words::title_of(&invitation);
    let head = gtk::Box::builder().spacing(8).build();
    head.append(&gtk::Image::from_icon_name("x-office-calendar-symbolic"));
    head.append(&gtk::Label::builder().label(&title).xalign(0.0).wrap(true).hexpand(true).css_classes(["title-4"]).build());
    inner.append(&head);
    let dim = |text: &str| gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["dimmed"]).build();
    let zone = jiff::tz::TimeZone::system();
    let when = words::when_with_repeats(&invitation, &zone, &clock);
    inner.append(&dim(&when));
    if let Some(there) = words::organiser_time(&invitation.when, &zone, &clock) {
        inner.append(&dim(&there));
    }
    if let When::Timed { start, end } = &invitation.when {
        let own = invitation.calendar_event().map(|(_, event_id)| event_id);
        inner.append(&day_strip(account, start, end, own));
    }
    // The meeting by its service, with Join, never its link (`cera_calendar::links::meeting_line`); a place that is
    // only the link is not shown either.
    let link = cera_calendar::links::meeting_link(None, invitation.location.as_deref(), invitation.description.as_deref());
    if let Some(link) = &link {
        inner.append(&meet_line(link, &invitation.when));
    }
    if let Some(place) = invitation.location.as_deref().and_then(|place| cera_calendar::links::place_shown(place, link.as_deref())) {
        inner.append(&dim(place));
    }
    // By the card's name where the organiser's address is on one (`cera_core::card_names`).
    let organizer = words::organiser_named(&crate::card_names::get(), &account.user_id, &invitation.organizer);
    inner.append(&dim(&words::organised_line(&organizer, invitation.attendees.len())));
    if let Some(calendar) = &invitation.calendar {
        inner.append(&dim(&words::in_calendar(&calendar.name)));
    }
    let answerable = words::answerable(&invitation);
    if let Some(why) = words::state_words(invitation.state) {
        inner.append(&gtk::Label::builder().label(why).xalign(0.0).wrap(true).css_classes(["caption"]).build());
    }
    // What an update changed since the person last had the event, until they answer it (from the store).
    let now = jiff::Zoned::now();
    let own = card.own.borrow();
    let here = words::In { zone: &zone, clock: &clock, names: crate::calendar::date_names(), now: &now, own: Some(&own) };
    if let Some(changed) = words::changed_line(&own, &here).filter(|_| answerable || matches!(invitation.state, InvitationState::Unanswerable(_))) {
        inner.append(&gtk::Label::builder().label(changed).xalign(0.0).wrap(true).css_classes(["caption", "accent"]).build());
    }
    // The answers, then the buttons beside them where there is room and under them where there is not: three answers
    // and Show in Calendar in a row cut each one to "A…" in a Mail window of 1100 pixels.
    let buttons = adw::WrapBox::builder().child_spacing(8).line_spacing(6).margin_top(6).build();
    let mut note_field = None;
    if answerable {
        let given = invitation.your_answer();
        inner.append(&dim(answer_words(given)));
        let group = adw::ToggleGroup::new();
        group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(words::YOUR_ANSWER)]);
        for (answer, words) in ANSWERS {
            group.add(adw::Toggle::builder().name(name_of(answer)).label(words).build());
        }
        group.set_active_name(given.map(name_of));
        {
            let (account, frame, card, title, organizer) = (Arc::clone(account), frame.clone(), Rc::clone(card), title.clone(), organizer.clone());
            group.connect_active_name_notify(move |group| {
                let Some(chosen) = group.active_name().and_then(|name| ANSWERS.iter().map(|(answer, _)| *answer).find(|answer| name_of(*answer) == name)) else { return };
                // While Reply with a Note's field is open the answer is chosen for its Send, not sent.
                if card.noting.chose(chosen) || card.invitation.borrow().your_answer() == Some(chosen) {
                    return;
                }
                send(&account, &frame, &card, (&title, &organizer), chosen, None, group.downgrade());
            });
        }
        buttons.append(&group);
        // Reply with a Note, where the answer can go with one (the event is in the calendar).
        if words::note_field(&invitation, Some(&card.own.borrow())).is_some() {
            let (line, field) = note_line(account, frame, card, (&title, &organizer), &group);
            buttons.append(&line);
            note_field = Some(field);
        }
    }
    let show = invitation.calendar_event().map(|(calendar_id, event_id)| {
        let show = gtk::Button::builder().label(words::SHOW_IN_CALENDAR).build();
        let user_id = account.user_id.clone();
        let when = invitation.when.clone();
        show.connect_clicked(move |_| show_in_calendar(&user_id, &calendar_id, &event_id, &when));
        show
    });
    if let (InvitationState::Cancelled { outdated: false }, Some((calendar_id, event_id))) = (invitation.state, invitation.calendar_event()) {
        buttons.append(&remove_button(account, &calendar_id, &event_id, &title, show.as_ref()));
    }
    if let Some(show) = &show {
        buttons.append(show);
    }
    inner.append(&buttons);
    if let Some(field) = note_field {
        inner.append(&field);
    }
    // The note Proton holds for the answer given, as the event's pane says it.
    if answerable
        && let Some(mine) = words::note_field(&invitation, Some(&card.own.borrow())).map(|field| field.given).filter(|given| !given.is_empty())
        && !card.noting.open.get()
    {
        inner.append(&dim(&invitee::note_said(&mine)));
    }
    frame.append(&inner);
    frame.update_property(&[gtk::accessible::Property::Label(&words::card_spoken(&title, &when))]);
    if focused {
        let frame = frame.downgrade();
        // Once the new buttons are in the window.
        glib::idle_add_local_once(move || {
            if let Some(frame) = frame.upgrade() {
                focus_answer(&frame);
            }
        });
    }
}

/// Reply with a Note: its button, which opens or closes the field, and the field (its entry, its count "12/128" and
/// Send), hidden until the button is pressed. While it is open the card's answers choose the answer for Send rather
/// than send it; Send goes when an answer is chosen and the note has words and differs from what Proton holds; leaving
/// the field sends nothing and keeps what was typed for the next time it opens (DESIGN.md, "An invitation is yours").
fn note_line(account: &Arc<OpenAccount>, frame: &gtk::Box, card: &Rc<Card>, (title, organizer): (&str, &str), group: &adw::ToggleGroup) -> (gtk::Widget, gtk::Widget) {
    let invitation = card.invitation.borrow().clone();
    let given = invitation.your_answer();
    let given_note = words::note_field(&invitation, Some(&card.own.borrow())).map(|field| field.given).filter(|given| !given.is_empty());
    let button = gtk::Button::builder().label(invitee::REPLY_WITH_NOTE).icon_name("mail-reply-sender-symbolic").css_classes(["flat"]).build();
    button.set_child(Some(&{
        let content = gtk::Box::builder().spacing(6).build();
        content.append(&gtk::Image::from_icon_name("mail-reply-sender-symbolic"));
        content.append(&gtk::Label::new(Some(invitee::REPLY_WITH_NOTE)));
        content
    }));
    let start = card.typed.borrow().clone().or_else(|| given_note.clone()).unwrap_or_default();
    let entry = gtk::Entry::builder().text(start.as_str()).placeholder_text(invitee::NOTE_PLACEHOLDER).max_length(invitee::NOTE_LONGEST as i32).hexpand(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(invitee::REPLY_WITH_NOTE)]);
    let count = gtk::Label::builder().label(invitee::note_count(&start)).css_classes(["dimmed", "caption", "numeric"]).build();
    let send_button = gtk::Button::builder().label(invitee::SEND_NOTE).css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
    let field = gtk::Box::builder().spacing(6).visible(card.noting.open.get()).build();
    field.append(&entry);
    field.append(&count);
    field.append(&send_button);
    let may_send: Rc<dyn Fn() -> bool> = {
        let (entry, card, given_note) = (entry.downgrade(), Rc::clone(card), given_note.clone());
        Rc::new(move || {
            let Some(entry) = entry.upgrade() else { return false };
            invitee::can_send_note(&entry.text(), card.noting.chosen.get().map(said), given.map(said), given_note.as_deref())
        })
    };
    let heard: Rc<dyn Fn()> = {
        let (send_button, count, entry, may_send) = (send_button.downgrade(), count.downgrade(), entry.downgrade(), Rc::clone(&may_send));
        Rc::new(move || {
            if let (Some(send), Some(count), Some(entry)) = (send_button.upgrade(), count.upgrade(), entry.upgrade()) {
                count.set_label(&invitee::note_count(&entry.text()));
                send.set_sensitive(may_send());
            }
        })
    };
    if card.noting.open.get() {
        card.noting.heard.replace(Some(Rc::clone(&heard)));
    }
    heard();
    {
        let heard = Rc::clone(&heard);
        entry.connect_changed(move |_| heard());
    }
    // Closing keeps what was typed and puts the answers back at the answer given.
    let close: Rc<dyn Fn()> = {
        let (card, field, entry, group) = (Rc::clone(card), field.downgrade(), entry.downgrade(), group.downgrade());
        Rc::new(move || {
            let (Some(field), Some(entry)) = (field.upgrade(), entry.upgrade()) else { return };
            card.noting.open.set(false);
            card.noting.heard.replace(None);
            let typed = entry.text().to_string();
            card.typed.replace(Some(typed).filter(|typed| !typed.trim().is_empty()));
            field.set_visible(false);
            if let Some(group) = group.upgrade() {
                group.set_active_name(given.map(name_of));
            }
        })
    };
    {
        let (card, field, entry, heard, close) = (Rc::clone(card), field.downgrade(), entry.downgrade(), Rc::clone(&heard), Rc::clone(&close));
        button.connect_clicked(move |_| {
            let (Some(field), Some(entry)) = (field.upgrade(), entry.upgrade()) else { return };
            if card.noting.open.get() {
                close();
                return;
            }
            card.noting.open.set(true);
            card.noting.chosen.set(given);
            card.noting.heard.replace(Some(Rc::clone(&heard)));
            field.set_visible(true);
            heard();
            entry.grab_focus();
            // A note already written opens selected, so typing replaces it as it does in the web calendar.
            if !entry.text().is_empty() {
                entry.select_region(0, -1);
            }
        });
    }
    {
        let key = gtk::EventControllerKey::new();
        let close = Rc::clone(&close);
        key.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        entry.add_controller(key);
    }
    let go: Rc<dyn Fn()> = {
        let (account, frame, card, entry, may_send) = (Arc::clone(account), frame.clone(), Rc::clone(card), entry.downgrade(), Rc::clone(&may_send));
        let (title, organizer, group) = (title.to_owned(), organizer.to_owned(), group.downgrade());
        Rc::new(move || {
            let (Some(entry), Some(answer)) = (entry.upgrade(), card.noting.chosen.get()) else { return };
            if !may_send() {
                return;
            }
            let note = entry.text().trim().to_owned();
            card.noting.open.set(false);
            card.noting.heard.replace(None);
            card.typed.replace(None);
            send(&account, &frame, &card, (&title, &organizer), answer, Some(note), group.clone());
        })
    };
    {
        let go = Rc::clone(&go);
        send_button.connect_clicked(move |_| go());
    }
    entry.connect_activate(move |_| go());
    (button.upcast(), field.upcast())
}

/// Sends the answer `chosen` (with `note`, Reply with a Note's words, where there is one): shown at once, waiting the
/// account's Undo Send delay before it goes, with Undo (DESIGN.md, "Telling people, with Undo"); a second answer
/// meanwhile takes the first one's place.
fn send(account: &Arc<OpenAccount>, frame: &gtk::Box, card: &Rc<Card>, (title, organizer): (&str, &str), chosen: Answer, note: Option<String>, group: glib::WeakRef<adw::ToggleGroup>) {
    let mut answering = card.invitation.borrow().clone();
    let given = answering.your_answer();
    frame.add_css_class(ANSWERING);
    let shown = match answering.calendar_event() {
        Some((calendar_id, event_id)) => Shown::Answered { calendar_id, event_id, answer: chosen },
        None => Shown::Nothing,
    };
    let (account, frame, card, title, organizer) = (Arc::clone(account), frame.clone(), Rc::clone(card), title.to_owned(), organizer.to_owned());
    let holding = Arc::clone(&account);
    tasks::run(async move { holding.hold(shown).await }, move |hold| {
        let hold = match hold {
            Ok(hold) => hold,
            Err(problem) => {
                refused(&frame, &title, chosen, &problem);
                fill(&account, &frame, &card);
                answered_in_a_while(&frame);
                return;
            }
        };
        let answered = cera_core::calendar::answered_words(chosen, &title);
        let answered = if note.is_some() { invitee::with_note(&answered) } else { answered };
        let said = cera_core::calendar::said_told(&answered, cera_core::calendar::told_in(std::slice::from_ref(&organizer), hold.seconds).as_deref());
        // In front at once, never queued behind another toast while its wait runs out unseen.
        let undo = adw::Toast::builder().title(&said).button_label("Undo").timeout(hold.seconds).priority(adw::ToastPriority::High).build();
        {
            let (account, title, group, frame) = (Arc::clone(&account), title.clone(), group.clone(), frame.clone());
            undo.connect_button_clicked(move |_| {
                if account.undo_hold(hold.id) {
                    toast(&cera_core::calendar::answer_taken_back(&title));
                    answered_in_a_while(&frame);
                    // The buttons back at the answer given before: the same as the card's, so nothing is sent.
                    if let Some(group) = group.upgrade() {
                        group.set_active_name(given.map(name_of));
                    }
                }
            });
        }
        crate::application::toast_in_front_with(undo.clone());
        let (sending, writing) = (Arc::clone(&account), Arc::clone(&account));
        let sent_note = note.clone();
        tasks::run(
            async move {
                let done = sending.after_hold(hold, async { writing.answer_invitation_noted(&mut answering, chosen, note).await }).await;
                (answering, done)
            },
            move |(answered, done)| {
                // Gone or taken back: its "told in 10 s" no longer holds.
                undo.dismiss();
                match done {
                    Ok(Telling::Sent(())) => {
                        // Answered as it is now: what the organiser's last update changed has been seen, and the
                        // note sent is the one Proton holds.
                        let email = answered.you.and_then(|you| answered.attendees.get(you)).map(|you| you.person.email.to_lowercase());
                        {
                            let mut own = card.own.borrow_mut();
                            own.changed = None;
                            if let (Some(email), Some(note)) = (email, sent_note.as_deref().map(str::trim).filter(|note| !note.is_empty())) {
                                own.notes.insert(email, note.to_owned());
                            }
                        }
                        card.invitation.replace(answered);
                    }
                    Ok(Telling::Undone | Telling::Replaced) => return,
                    Err(problem) => refused(&frame, &title, chosen, &problem),
                }
                fill(&account, &frame, &card);
                answered_in_a_while(&frame);
                if let Some(window) = crate::calendar::open_window() {
                    window.read();
                }
            },
        );
    });
}

/// Says Proton did not take the answer `chosen`, in a toast with Try Again (as the Calendar window's answers have it),
/// which chooses the answer once more on the card: the same wait, Undo and send as the first time.
fn refused(frame: &gtk::Box, title: &str, chosen: Answer, problem: &cera_core::mail::MailError) {
    let toast = adw::Toast::builder().title(cera_core::calendar::not_sent(title, problem)).button_label(cera_core::calendar_edits::TRY_AGAIN).priority(adw::ToastPriority::High).build();
    let frame = frame.downgrade();
    toast.connect_button_clicked(move |_| {
        let group = frame.upgrade().and_then(|frame| answers_in(frame.upcast_ref()));
        if let Some(group) = group {
            group.set_active_name(Some(name_of(chosen)));
        }
    });
    crate::application::toast_in_front_with(toast);
}

/// The card's three answers as they are drawn now.
fn answers_in(widget: &gtk::Widget) -> Option<adw::ToggleGroup> {
    if let Some(group) = widget.downcast_ref::<adw::ToggleGroup>() {
        return Some(group.clone());
    }
    let mut child = widget.first_child();
    while let Some(each) = child {
        if let Some(found) = answers_in(&each) {
            return Some(found);
        }
        child = each.next_sibling();
    }
    None
}

/// Whether the focus is in `frame` (a button of the card).
fn has_focus(frame: &gtk::Box) -> bool {
    let focus = frame.root().and_then(|root| root.downcast::<gtk::Window>().ok()).and_then(|window| gtk::prelude::GtkWindowExt::focus(&window));
    focus.is_some_and(|focus| focus.is_ancestor(frame))
}

/// Gives the focus to the answer chosen in `frame`'s card, or to its first button where none is.
fn focus_answer(frame: &gtk::Box) {
    fn toggles(widget: &gtk::Widget, found: &mut Vec<gtk::ToggleButton>) {
        let mut child = widget.first_child();
        while let Some(each) = child {
            if let Some(toggle) = each.downcast_ref::<gtk::ToggleButton>() {
                found.push(toggle.clone());
            }
            toggles(&each, found);
            child = each.next_sibling();
        }
    }
    let mut found = Vec::new();
    toggles(frame.upcast_ref(), &mut found);
    if let Some(toggle) = found.iter().find(|toggle| toggle.is_active()).or(found.first()) {
        toggle.grab_focus();
    } else if let Some(group) = frame.first_child().and_then(|inner| inner.last_child()) {
        group.child_focus(gtk::DirectionType::TabForward);
    }
}

/// The meeting's line: its service by name ("Proton Meet", "Zoom Meeting") and Join, a plain button, the prominent
/// one from ten minutes before until the end, as the event's card in the Calendar window has it.
fn meet_line(link: &str, when: &When) -> gtk::Widget {
    let times = match when {
        When::Timed { start, end } => Some((start, end)),
        _ => None,
    };
    let said = cera_calendar::links::meeting_line(link, times, &jiff::Zoned::now());
    let row = gtk::Box::builder().spacing(8).build();
    // The service's small mark beside its name, never instead of it (`cera_calendar::links::MARKS`).
    row.append(&gtk::Image::from_icon_name(said.mark));
    row.append(&gtk::Label::builder().label(&said.service).xalign(0.0).css_classes(["dimmed"]).build());
    let join = gtk::Button::builder().label(&said.join).valign(gtk::Align::Center).build();
    if said.prominent {
        join.add_css_class("suggested-action");
    }
    let link = link.to_owned();
    join.connect_clicked(move |button| {
        let window = button.root().and_downcast::<gtk::Window>();
        crate::meeting::join(window.as_ref(), &link);
    });
    row.append(&join);
    if let Some(soon) = &said.when {
        row.append(&gtk::Label::builder().label(soon).xalign(0.0).css_classes(["dimmed"]).build());
    }
    row.upcast()
}

/// The strip of the person's own day around `start` to `end`, filled from the store once read: the events there in
/// their calendars' colours, those overlapping outlined and named under it. Empty where the store has not that day.
/// `own` is the invitation's own event, left out.
fn day_strip(account: &Arc<OpenAccount>, start: &jiff::Zoned, end: &jiff::Zoned, own: Option<String>) -> gtk::Box {
    let holder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    let here = jiff::tz::TimeZone::system();
    let (start, end) = (start.with_time_zone(here.clone()), end.with_time_zone(here.clone()));
    let Some((from, to)) = words::strip_span(&start, &end) else { return holder };
    let reading = Arc::clone(account);
    let (shown_from, shown_to) = (from.clone(), to.clone());
    let filling = holder.clone();
    tasks::run(async move { reading.kept_day(&from, &to).await }, move |read| {
        let day = match read {
            Ok(Some(day)) => day,
            Ok(None) => return,
            Err(problem) => {
                glib::g_warning!("cera", "The day around the invitation could not be read: {problem}");
                return;
            }
        };
        let span = (start.timestamp().as_second(), end.timestamp().as_second());
        let others = words::others_of(day, own.as_deref());
        fill_strip(&filling, (shown_from.timestamp().as_second(), shown_to.timestamp().as_second()), span, others, (&shown_from, &shown_to));
    });
    holder
}

fn fill_strip(holder: &gtk::Box, shown: (i64, i64), span: (i64, i64), others: Vec<words::Other>, ends: (&jiff::Zoned, &jiff::Zoned)) {
    let clashes = words::overlapping(span, &others);
    let area = gtk::DrawingArea::builder().content_height(22).hexpand(true).margin_top(4).build();
    let clash_set: Vec<bool> = others.iter().map(|other| other.overlaps(span)).collect();
    area.set_draw_func(move |area, cr, width, height| {
        let (width, height) = (f64::from(width), f64::from(height));
        let x = |at: i64| (at - shown.0) as f64 / (shown.1 - shown.0).max(1) as f64 * width;
        let fg = area.color();
        let set = |colour: &gtk::gdk::RGBA, alpha: f32| cr.set_source_rgba(f64::from(colour.red()), f64::from(colour.green()), f64::from(colour.blue()), f64::from(alpha));
        // The hours, faint.
        set(&fg, 0.08);
        cr.rectangle(0.0, 0.0, width, height);
        let _ = cr.fill();
        set(&fg, 0.2);
        let mut hour = shown.0;
        while hour < shown.1 {
            cr.rectangle(x(hour).round(), 0.0, 1.0, height);
            hour += 3600;
        }
        let _ = cr.fill();
        for (other, clash) in others.iter().zip(&clash_set) {
            let colour = gtk::gdk::RGBA::parse(other.colour.as_str()).unwrap_or(fg);
            set(&colour, 0.75);
            let (left, right) = (x(other.from).max(0.0), x(other.to).min(width));
            cr.rectangle(left, 3.0, (right - left).max(2.0), height - 6.0);
            let _ = cr.fill();
            if *clash {
                cr.set_source_rgba(0.88, 0.11, 0.14, 1.0);
                cr.set_line_width(2.0);
                cr.rectangle(left + 1.0, 4.0, (right - left - 2.0).max(1.0), height - 8.0);
                let _ = cr.stroke();
            }
        }
        // The invitation itself, outlined over the rest.
        let (left, right) = (x(span.0).max(0.0), x(span.1).min(width));
        set(&fg, 0.25);
        cr.rectangle(left, 0.0, (right - left).max(2.0), height);
        let _ = cr.fill();
        set(&fg, 0.9);
        cr.set_line_width(2.0);
        cr.rectangle(left + 1.0, 1.0, (right - left - 2.0).max(1.0), height - 2.0);
        let _ = cr.stroke();
    });
    let (said, clash) = words::strip_words(&clashes);
    area.update_property(&[gtk::accessible::Property::Label(&words::strip_spoken(&clock(ends.0.time()), &clock(ends.1.time()), &said))]);
    holder.append(&area);
    let scale = gtk::Box::builder().build();
    scale.append(&gtk::Label::builder().label(clock(ends.0.time())).xalign(0.0).hexpand(true).css_classes(["caption", "dimmed"]).build());
    scale.append(&gtk::Label::builder().label(clock(ends.1.time())).xalign(1.0).css_classes(["caption", "dimmed"]).build());
    holder.append(&scale);
    let label = gtk::Label::builder().label(&said).xalign(0.0).wrap(true).css_classes(["caption"]).build();
    label.add_css_class(if clash { "warning" } else { "dimmed" });
    holder.append(&label);
}

/// Remove from Calendar, for a cancelled invitation still in the calendar: taken out with nothing mailed to anyone
/// (`OpenAccount::remove_cancelled`), and the button gives way to the words; `show` (Show in Calendar) goes with it,
/// as there is no event left to show.
fn remove_button(account: &Arc<OpenAccount>, calendar_id: &str, event_id: &str, title: &str, show: Option<&gtk::Button>) -> gtk::Widget {
    let holder = gtk::Box::builder().build();
    let button = gtk::Button::builder().label(words::REMOVE_FROM_CALENDAR).build();
    button.update_property(&[gtk::accessible::Property::Description(words::REMOVE_TIP)]);
    holder.append(&button);
    let (account, calendar_id, event_id, title) = (Arc::clone(account), calendar_id.to_owned(), event_id.to_owned(), title.to_owned());
    let shown = holder.clone();
    let show = show.map(|show| show.downgrade());
    button.connect_clicked(move |button| {
        button.set_sensitive(false);
        let writing = Arc::clone(&account);
        let (calendar_id, event_id, title, shown, button, show) = (calendar_id.clone(), event_id.clone(), title.clone(), shown.clone(), button.clone(), show.clone());
        tasks::run(async move { writing.remove_cancelled(&calendar_id, &event_id).await }, move |done| match done {
            Ok(()) => {
                shown.remove(&button);
                if let Some(show) = show.and_then(|show| show.upgrade()) {
                    show.set_visible(false);
                }
                shown.append(&gtk::Label::builder().label(words::REMOVED_LINE).css_classes(["dimmed"]).build());
                toast(&cera_calendar::invitee::removed_words(&title));
                if let Some(window) = crate::calendar::open_window() {
                    window.read();
                }
            }
            Err(problem) => {
                button.set_sensitive(true);
                toast(&words::not_removed(&problem));
            }
        });
    });
    holder.upcast()
}

fn name_of(answer: Answer) -> &'static str {
    match answer {
        Answer::Yes => "yes",
        Answer::Maybe => "maybe",
        Answer::No => "no",
    }
}

/// Show in Calendar: the Calendar window at the event, its popover open.
fn show_in_calendar(user_id: &str, calendar_id: &str, event_id: &str, when: &When) {
    let zone = jiff::tz::TimeZone::system();
    let times = match when {
        When::Days { first, last } => Times::AllDay { first: *first, last: *last },
        When::Timed { start, end } => Times::Timed { start: start.clone(), end: end.clone() },
    };
    let start = cera_calendar::view::event_of(&times, &zone).start;
    let date = match &times {
        Times::AllDay { first, .. } => *first,
        Times::Timed { start, .. } => start.with_time_zone(zone.clone()).date(),
    };
    if let Some(app) = gio::Application::default() {
        app.activate_action("calendar", None);
    }
    if let Some(window) = crate::calendar::open_window() {
        window.open_occurrence(&format!("{user_id}/{calendar_id}/{event_id}/{start}"), date);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Try Again on a refused answer chooses the answer once more on the card as it is drawn now: the card was drawn
    /// again when the answer was refused, so the answers are found by looking, and choosing one is what sends it, with
    /// the same wait and Undo as the first time (LB4, from EV3b).
    #[test]
    fn try_again_chooses_the_answer_on_the_card_as_drawn_now() {
        crate::gtk_test::run("try_again_chooses_the_answer_on_the_card_as_drawn_now", || {
            let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let inner = gtk::Box::new(gtk::Orientation::Vertical, 0);
            frame.append(&inner);
            assert!(answers_in(frame.upcast_ref()).is_none(), "no answers on a card that offers none");
            let group = adw::ToggleGroup::new();
            for (answer, words) in ANSWERS {
                group.add(adw::Toggle::builder().name(name_of(answer)).label(words).build());
            }
            inner.append(&group);
            group.set_active_name(Some("yes"));
            let chosen = Rc::new(std::cell::RefCell::new(Vec::new()));
            {
                let chosen = Rc::clone(&chosen);
                group.connect_active_name_notify(move |group| chosen.borrow_mut().push(group.active_name().map(|name| name.to_string())));
            }
            let found = answers_in(frame.upcast_ref()).expect("the card's answers");
            found.set_active_name(Some(name_of(Answer::No)));
            assert_eq!(*chosen.borrow(), [Some("no".to_owned())], "choosing it again is what sends it");
        });
    }
}
