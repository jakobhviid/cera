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

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::{ReplyState, Shown, Telling};
use cera_core::core::OpenAccount;
use cera_core::invitations::{Answer, InMessage, Invitation, InvitationState, Progress, Unanswerable, When};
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
    let who = reply.from.name.clone().unwrap_or_else(|| reply.from.email.clone());
    let what = match reply.answer {
        Some(Answer::Yes) => "accepted",
        Some(Answer::Maybe) => "answered maybe to",
        Some(Answer::No) => "declined",
        None => "took back their answer to",
    };
    let state = match reply.state {
        ReplyState::Applied | ReplyState::Known | ReplyState::ByProton => String::new(),
        ReplyState::Outdated => " (to an earlier version of the event)".to_owned(),
        ReplyState::Ahead | ReplyState::ForOneOccurrence | ReplyState::NotInvited => " (not put in the event)".to_owned(),
        ReplyState::Cancelled | ReplyState::NotFound | ReplyState::NotOrganizer => return None,
    };
    let title = if reply.title.trim().is_empty() { "the event".to_owned() } else { format!("“{}”", reply.title.trim()) };
    let label = gtk::Label::builder().label(format!("{who} {what} {title}{state}")).xalign(0.0).wrap(true).build();
    let line = gtk::Box::builder().spacing(8).margin_start(12).margin_end(12).margin_bottom(8).build();
    line.append(&gtk::Image::from_icon_name("x-office-calendar-symbolic"));
    line.append(&label);
    Some(line.upcast())
}

/// When, in the person's zone, as a card says it.
fn when_words(when: &When) -> String {
    let zone = jiff::tz::TimeZone::system();
    match when {
        When::Days { first, last } if first == last => format!("{}, all day", first.strftime("%A %-d %B %Y")),
        When::Days { first, last } => format!("{} to {}, all day", first.strftime("%A %-d %B"), last.strftime("%A %-d %B %Y")),
        When::Timed { start, end } => {
            let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone));
            let clock = |at: &jiff::Zoned| crate::calendar::clock_text(at.time());
            if start.date() == end.date() {
                format!("{}, {} to {}", start.strftime("%A %-d %B %Y"), clock(&start), clock(&end))
            } else {
                format!("{} {} to {} {}", start.strftime("%A %-d %B"), clock(&start), end.strftime("%A %-d %B %Y"), clock(&end))
            }
        }
    }
}

/// Why the card offers no answers, in its words; none when it does.
fn state_words(state: InvitationState) -> Option<&'static str> {
    match state {
        InvitationState::Answerable { progress: Progress::Over } => Some("This event is over"),
        InvitationState::Answerable { .. } => None,
        InvitationState::Unanswerable(why) => Some(match why {
            Unanswerable::Organizer => "You organise this event",
            Unanswerable::NotInvited => "You were not among those invited: the invitation was passed on to you",
            Unanswerable::Outdated => "A later message changed this event",
            Unanswerable::NotInCalendar => "The event is not in your calendar: Proton adds an invitation by itself when your settings let it",
            Unanswerable::AddressCannotSend => "The address it came to cannot send the answer",
            Unanswerable::Offline => "Proton could not be reached: the answers come once it can",
        }),
        InvitationState::Cancelled { .. } => Some("The organiser cancelled this event"),
        InvitationState::Reminder { .. } => Some("A reminder of the event"),
        InvitationState::ReminderCancelled => Some("A reminder of an event that was cancelled"),
    }
}

/// The card for `invitation`.
fn card(account: &Arc<OpenAccount>, invitation: Invitation) -> gtk::Widget {
    let frame = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_start(12).margin_end(12).margin_bottom(12).build();
    frame.add_css_class("card");
    frame.add_css_class("cera-invitation");
    let held = Rc::new(std::cell::RefCell::new(invitation));
    fill(account, &frame, &held);
    frame.upcast()
}

/// Draws the card from what `held` says now.
fn fill(account: &Arc<OpenAccount>, frame: &gtk::Box, held: &Rc<std::cell::RefCell<Invitation>>) {
    // The card is drawn again from what it says now, which takes away the button the person pressed: the focus goes
    // back to the answer chosen (the events flow review, D10), as it would on a card that changed in place.
    let focused = has_focus(frame);
    while let Some(child) = frame.first_child() {
        frame.remove(&child);
    }
    let invitation = held.borrow().clone();
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    let title = invitation.title.clone().filter(|title| !title.trim().is_empty()).unwrap_or_else(|| "(No Title)".to_owned());
    let head = gtk::Box::builder().spacing(8).build();
    head.append(&gtk::Image::from_icon_name("x-office-calendar-symbolic"));
    head.append(&gtk::Label::builder().label(&title).xalign(0.0).wrap(true).hexpand(true).css_classes(["title-4"]).build());
    inner.append(&head);
    let dim = |text: &str| gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["dimmed"]).build();
    let mut when = when_words(&invitation.when);
    if let Some(repeats) = &invitation.repeats {
        when = format!("{when}\n{repeats}");
    }
    inner.append(&dim(&when));
    if let Some(there) = organiser_time(&invitation.when) {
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
    let organizer = crate::card_names::get().name(Some(&account.user_id), invitation.organizer.name.as_deref().unwrap_or_default(), &invitation.organizer.email);
    let organizer = if organizer.is_empty() { invitation.organizer.email.clone() } else { organizer };
    let count = invitation.attendees.len();
    let invited = if count == 1 { "1 attendee".to_owned() } else { format!("{count} attendees") };
    inner.append(&dim(&format!("Organised by {organizer} · {invited}")));
    if let Some(calendar) = &invitation.calendar {
        inner.append(&dim(&format!("In {}", calendar.name)));
    }
    let answerable = matches!(invitation.state, InvitationState::Answerable { progress } if progress != Progress::Over);
    if let Some(words) = state_words(invitation.state) {
        inner.append(&gtk::Label::builder().label(words).xalign(0.0).wrap(true).css_classes(["caption"]).build());
    }
    // The answers, then the buttons beside them where there is room and under them where there is not: three answers
    // and Show in Calendar in a row cut each one to "A…" in a Mail window of 1100 pixels.
    let buttons = adw::WrapBox::builder().child_spacing(8).line_spacing(6).margin_top(6).build();
    if answerable && invitation.you.is_some() {
        let given = invitation.your_answer();
        inner.append(&dim(answer_words(given)));
        let group = adw::ToggleGroup::new();
        group.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Your answer")]);
        for (answer, words) in ANSWERS {
            group.add(adw::Toggle::builder().name(name_of(answer)).label(words).build());
        }
        group.set_active_name(given.map(name_of));
        let (account, frame, held, title) = (Arc::clone(account), frame.clone(), Rc::clone(held), title.clone());
        group.connect_active_name_notify(move |group| {
            let Some(chosen) = group.active_name().and_then(|name| ANSWERS.iter().map(|(answer, _)| *answer).find(|answer| name_of(*answer) == name)) else { return };
            if held.borrow().your_answer() == Some(chosen) {
                return;
            }
            // Shown at once, waiting the account's Undo Send delay before it goes, with Undo (DESIGN.md, "Telling
            // people, with Undo"); a second answer meanwhile takes the first one's place.
            let mut answering = held.borrow().clone();
            let given = answering.your_answer();
            frame.add_css_class(ANSWERING);
            let shown = match answering.calendar_event() {
                Some((calendar_id, event_id)) => Shown::Answered { calendar_id, event_id, answer: chosen },
                None => Shown::Nothing,
            };
            let (account, frame, held, title, organizer, group) = (Arc::clone(&account), frame.clone(), Rc::clone(&held), title.clone(), organizer.clone(), group.downgrade());
            let holding = Arc::clone(&account);
            tasks::run(async move { holding.hold(shown).await }, move |hold| {
                let hold = match hold {
                    Ok(hold) => hold,
                    Err(problem) => {
                        refused(&frame, &title, chosen, &problem);
                        fill(&account, &frame, &held);
                        answered_in_a_while(&frame);
                        return;
                    }
                };
                let said = cera_core::calendar::said_told(&cera_core::calendar::answered_words(chosen, &title), cera_core::calendar::told_in(std::slice::from_ref(&organizer), hold.seconds).as_deref());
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
                tasks::run(
                    async move {
                        let done = sending.after_hold(hold, async { writing.answer_invitation(&mut answering, chosen).await }).await;
                        (answering, done)
                    },
                    move |(answered, done)| {
                        // Gone or taken back: its "told in 10 s" no longer holds.
                        undo.dismiss();
                        match done {
                            Ok(Telling::Sent(())) => {
                                held.replace(answered);
                            }
                            Ok(Telling::Undone | Telling::Replaced) => return,
                            Err(problem) => refused(&frame, &title, chosen, &problem),
                        }
                        fill(&account, &frame, &held);
                        answered_in_a_while(&frame);
                        if let Some(window) = crate::calendar::open_window() {
                            window.read();
                        }
                    },
                );
            });
        });
        buttons.append(&group);
    }
    let show = invitation.calendar_event().map(|(calendar_id, event_id)| {
        let show = gtk::Button::builder().label("Show in Calendar").build();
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
    frame.append(&inner);
    frame.update_property(&[gtk::accessible::Property::Label(&format!("Invitation: {title}, {when}"))]);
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
    row.append(&gtk::Image::from_icon_name("camera-video-symbolic"));
    row.append(&gtk::Label::builder().label(said.service).xalign(0.0).css_classes(["dimmed"]).build());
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

/// "15:00 to 16:00 in New York" where the event's zone is not the person's; none where it is, or for all day.
fn organiser_time(when: &When) -> Option<String> {
    let When::Timed { start, end } = when else { return None };
    let here = jiff::tz::TimeZone::system();
    let (zone, ours) = (start.time_zone().iana_name()?, here.iana_name());
    if ours == Some(zone) || start.with_time_zone(here.clone()).offset() == start.offset() && end.with_time_zone(here).offset() == end.offset() {
        return None;
    }
    let place = zone.rsplit('/').next().unwrap_or(zone).replace('_', " ");
    let end = end.with_time_zone(start.time_zone().clone());
    let clock = |at: &jiff::Zoned| crate::calendar::clock_text(at.time());
    Some(if start.date() == end.date() {
        format!("{} to {} in {place}", clock(start), clock(&end))
    } else {
        format!("{} {} to {} {} in {place}", start.strftime("%A"), clock(start), end.strftime("%A"), clock(&end))
    })
}

/// How far either side of the event the day's strip reaches.
const STRIP_AROUND: i64 = 2;

/// The strip of the person's own day around `start` to `end`, filled from the store once read: the events there in
/// their calendars' colours, those overlapping outlined and named under it. Empty where the store has not that day.
/// `own` is the invitation's own event, left out.
fn day_strip(account: &Arc<OpenAccount>, start: &jiff::Zoned, end: &jiff::Zoned, own: Option<String>) -> gtk::Box {
    let holder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    let here = jiff::tz::TimeZone::system();
    let (start, end) = (start.with_time_zone(here.clone()), end.with_time_zone(here.clone()));
    let Some((from, to)) = strip_span(&start, &end) else { return holder };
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
        let others: Vec<(String, String, (i64, i64))> = day
            .into_iter()
            .filter(|(_, occurrence)| own.as_deref() != Some(occurrence.event_id.as_str()) && !occurrence.cancelled)
            .filter(|(_, occurrence)| !occurrence.invited.as_ref().is_some_and(|invited| invited.answer == Some(Answer::No)))
            .filter_map(|(colour, occurrence)| match &occurrence.occurrence.when {
                Times::Timed { start, end } => Some((colour, occurrence.summary.clone(), (start.timestamp().as_second(), end.timestamp().as_second()))),
                Times::AllDay { .. } => None,
            })
            .collect();
        fill_strip(&filling, (shown_from.timestamp().as_second(), shown_to.timestamp().as_second()), span, others, (&shown_from, &shown_to));
    });
    holder
}

/// The strip's time: whole hours from two before the start to two after the end, within the start's day.
fn strip_span(start: &jiff::Zoned, end: &jiff::Zoned) -> Option<(jiff::Zoned, jiff::Zoned)> {
    let day_start = start.start_of_day().ok()?;
    let day_end = day_start.tomorrow().ok()?.start_of_day().ok()?;
    let hour = |at: &jiff::Zoned| at.with().minute(0).second(0).subsec_nanosecond(0).build().ok();
    let from = hour(start)?.checked_sub(jiff::Span::new().hours(STRIP_AROUND)).ok()?;
    let to = hour(end)?.checked_add(jiff::Span::new().hours(STRIP_AROUND + i64::from(end.minute() > 0))).ok()?;
    let (from, to) = (from.max(day_start), to.min(day_end));
    (from < to).then_some((from, to))
}

/// The events that overlap `span`, of `others`.
fn overlapping(span: (i64, i64), others: &[(String, String, (i64, i64))]) -> Vec<String> {
    others.iter().filter(|(_, _, (from, to))| *from < span.1 && *to > span.0).map(|(_, title, _)| title.clone()).collect()
}

/// "Overlaps “Design review”", "Overlaps “A” and “B”", "Overlaps “A”, “B” and 2 more".
fn overlap_words(titles: &[String]) -> Option<String> {
    let named: Vec<String> = titles.iter().map(|title| if title.trim().is_empty() { "an event".to_owned() } else { format!("“{}”", title.trim()) }).collect();
    Some(match named.as_slice() {
        [] => return None,
        [one] => format!("Overlaps {one}"),
        [one, two] => format!("Overlaps {one} and {two}"),
        [one, two, rest @ ..] => format!("Overlaps {one}, {two} and {} more", rest.len()),
    })
}

fn fill_strip(holder: &gtk::Box, shown: (i64, i64), span: (i64, i64), others: Vec<(String, String, (i64, i64))>, ends: (&jiff::Zoned, &jiff::Zoned)) {
    let clashes = overlapping(span, &others);
    let area = gtk::DrawingArea::builder().content_height(22).hexpand(true).margin_top(4).build();
    let clash_set: Vec<bool> = others.iter().map(|(_, _, (from, to))| *from < span.1 && *to > span.0).collect();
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
        for ((colour, _, (from, to)), clash) in others.iter().zip(&clash_set) {
            let colour = gtk::gdk::RGBA::parse(colour.as_str()).unwrap_or(fg);
            set(&colour, 0.75);
            let (left, right) = (x(*from).max(0.0), x(*to).min(width));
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
    let clock = |at: &jiff::Zoned| crate::calendar::clock_text(at.time());
    let words = overlap_words(&clashes).unwrap_or_else(|| "Nothing else in your calendar then".to_owned());
    area.update_property(&[gtk::accessible::Property::Label(&format!("Your day from {} to {}: {words}", clock(ends.0), clock(ends.1)))]);
    holder.append(&area);
    let scale = gtk::Box::builder().build();
    scale.append(&gtk::Label::builder().label(clock(ends.0)).xalign(0.0).hexpand(true).css_classes(["caption", "dimmed"]).build());
    scale.append(&gtk::Label::builder().label(clock(ends.1)).xalign(1.0).css_classes(["caption", "dimmed"]).build());
    holder.append(&scale);
    let said = gtk::Label::builder().label(&words).xalign(0.0).wrap(true).css_classes(["caption"]).build();
    if !clashes.is_empty() {
        said.add_css_class("warning");
    } else {
        said.add_css_class("dimmed");
    }
    holder.append(&said);
}

/// Remove from Calendar, for a cancelled invitation still in the calendar: taken out with nothing mailed to anyone
/// (`OpenAccount::remove_cancelled`), and the button gives way to the words; `show` (Show in Calendar) goes with it,
/// as there is no event left to show.
fn remove_button(account: &Arc<OpenAccount>, calendar_id: &str, event_id: &str, title: &str, show: Option<&gtk::Button>) -> gtk::Widget {
    let holder = gtk::Box::builder().build();
    let button = gtk::Button::builder().label("Remove from Calendar").build();
    button.update_property(&[gtk::accessible::Property::Description("Takes the cancelled event out of your calendar; no one is told")]);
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
                shown.append(&gtk::Label::builder().label("Removed from your calendar").css_classes(["dimmed"]).build());
                toast(&format!("Removed “{title}” from your calendar"));
                if let Some(window) = crate::calendar::open_window() {
                    window.read();
                }
            }
            Err(problem) => {
                button.set_sensitive(true);
                toast(&format!("The event was not removed: {problem}"));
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

    #[test]
    fn the_strip_reaches_two_hours_either_side_within_the_day() {
        let zone = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let at = |hour: i8, minute: i8| jiff::civil::date(2027, 2, 1).at(hour, minute, 0, 0).to_zoned(zone.clone()).expect("a time");
        let (from, to) = strip_span(&at(14, 30), &at(15, 15)).expect("a span");
        assert_eq!((from.time(), to.time()), (jiff::civil::time(12, 0, 0, 0), jiff::civil::time(18, 0, 0, 0)));
        let (from, to) = strip_span(&at(0, 30), &at(23, 0)).expect("a span");
        assert_eq!((from, to.time()), (at(0, 0), jiff::civil::time(0, 0, 0, 0)), "within the start's day");
    }

    #[test]
    fn what_overlaps_is_said() {
        let others = vec![
            ("#ff0000".to_owned(), "Standup".to_owned(), (0, 10)),
            ("#00ff00".to_owned(), "Design review".to_owned(), (15, 30)),
            ("#00ff00".to_owned(), "".to_owned(), (25, 26)),
        ];
        assert_eq!(overlapping((10, 20), &others), ["Design review"], "touching is no overlap");
        assert_eq!(overlap_words(&overlapping((10, 28), &others)).as_deref(), Some("Overlaps “Design review” and an event"));
        assert_eq!(overlap_words(&[]), None);
        let many: Vec<String> = ["A", "B", "C", "D"].iter().map(|title| (*title).to_owned()).collect();
        assert_eq!(overlap_words(&many).as_deref(), Some("Overlaps “A”, “B” and 2 more"));
    }

    #[test]
    fn the_organisers_time_shows_only_where_it_differs() {
        let here = jiff::tz::TimeZone::system();
        let at = |zone: &jiff::tz::TimeZone, hour: i8| jiff::civil::date(2027, 2, 1).at(hour, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
        assert_eq!(organiser_time(&When::Timed { start: at(&here, 10), end: at(&here, 11) }), None);
        let far = if here.iana_name() == Some("Asia/Tokyo") { "America/New_York" } else { "Asia/Tokyo" };
        let far_zone = jiff::tz::TimeZone::get(far).expect("a zone");
        let words = organiser_time(&When::Timed { start: at(&far_zone, 10), end: at(&far_zone, 11) }).expect("its time");
        assert!(words.starts_with("10:00 to 11:00 in ") || words.contains(" in "), "{words}");
    }
}
