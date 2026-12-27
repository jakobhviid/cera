//! An invitation in a message is a calendar card (DESIGN.md, "Moving between the windows", 2), above the message's
//! body: the event's title, its time in the person's zone, its place, its organiser and how many are invited, the
//! calendar it is in, and Accept, Maybe and Decline with the answer given chosen, and Show in Calendar. A cancellation
//! or an invitation that cannot be answered says why instead of offering the answers. An outside attendee's answer to
//! an event the person organizes is put into the event as the message opens, as the web mail app does, and the card
//! says it ("Anna accepted").
//!
//! What it shows is the core's (`OpenAccount::invitation`, read through the SDK's RSVP support, which asks nothing of
//! Proton for a message that is no invitation; `apply_reply`).

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_calendar::recurrence::When as Times;
use cera_core::calendar::ReplyState;
use cera_core::core::OpenAccount;
use cera_core::invitations::{Answer, Invitation, InvitationState, Progress, Unanswerable, When};
use gtk::{gio, glib};

use crate::calendar::answers::{ANSWERS, answer_words, toast};
use crate::tasks;

/// Reads message `id` as an invitation (or an answer to one) and, if it is, puts its card at the top of `area`.
pub fn add(account: &Arc<OpenAccount>, id: u64, area: &gtk::Box) {
    let reading = Arc::clone(account);
    let (account, area) = (Arc::clone(account), area.clone());
    tasks::run(
        async move {
            match reading.invitation(id).await {
                Ok(Some(invitation)) => Ok(Read::Invitation(Box::new(invitation))),
                Ok(None) => match reading.apply_reply(id).await {
                    Ok(Some(reply)) => Ok(Read::Reply(reply)),
                    Ok(None) => Ok(Read::Nothing),
                    Err(error) => Err(error.to_string()),
                },
                Err(error) => Err(error.to_string()),
            }
        },
        move |read| match read {
            Ok(Read::Invitation(invitation)) => {
                let card = card(&account, *invitation);
                area.prepend(&card);
            }
            Ok(Read::Reply(reply)) => {
                if let Some(line) = reply_line(&reply) {
                    area.prepend(&line);
                }
            }
            Ok(Read::Nothing) => {}
            Err(why) => glib::g_warning!("cera", "The message's invitation could not be read: {why}"),
        },
    );
}

enum Read {
    Invitation(Box<Invitation>),
    Reply(cera_core::calendar::Reply),
    Nothing,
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
    if let Some(place) = invitation.location.as_deref().filter(|place| !place.trim().is_empty()) {
        inner.append(&dim(place));
    }
    let organizer = invitation.organizer.name.clone().unwrap_or_else(|| invitation.organizer.email.clone());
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
    let buttons = gtk::Box::builder().spacing(8).margin_top(6).build();
    if answerable && invitation.you.is_some() {
        let given = invitation.your_answer();
        buttons.append(&gtk::Label::builder().label(answer_words(given)).css_classes(["dimmed"]).build());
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
            group.set_sensitive(false);
            let mut answering = held.borrow().clone();
            let writing = Arc::clone(&account);
            let (account, frame, held, title) = (Arc::clone(&account), frame.clone(), Rc::clone(&held), title.clone());
            tasks::run(
                async move {
                    let done = writing.answer_invitation(&mut answering, chosen).await;
                    (answering, done)
                },
                move |(answered, done)| {
                    match done {
                        Ok(()) => {
                            held.replace(answered);
                            toast(&match chosen {
                                Answer::Yes => format!("Accepted “{title}”"),
                                Answer::Maybe => format!("Answered Maybe to “{title}”"),
                                Answer::No => format!("Declined “{title}”"),
                            });
                        }
                        Err(problem) => toast(&format!("The answer was not sent: {problem}")),
                    }
                    fill(&account, &frame, &held);
                    if let Some(window) = crate::calendar::open_window() {
                        window.read();
                    }
                },
            );
        });
        buttons.append(&group);
    }
    if let Some((calendar_id, event_id)) = invitation.calendar_event() {
        let show = gtk::Button::builder().label("Show in Calendar").halign(gtk::Align::End).hexpand(true).build();
        let user_id = account.user_id.clone();
        let when = invitation.when.clone();
        show.connect_clicked(move |_| show_in_calendar(&user_id, &calendar_id, &event_id, &when));
        buttons.append(&show);
    }
    inner.append(&buttons);
    frame.append(&inner);
    frame.update_property(&[gtk::accessible::Property::Label(&format!("Invitation: {title}, {when}"))]);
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
