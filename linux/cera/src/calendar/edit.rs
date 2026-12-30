//! The Calendar window's changes to events (DESIGN.md, "Making and changing events"): each through the core at once
//! (`cera_core::calendar::changes`), asking first what the core's question says (which of a repeating event's
//! occurrences, and that invitees are mailed, both in one alert), said in a toast with Undo and undone with Ctrl+Z,
//! the last change first. A new event goes to the account's default calendar (Proton's, else the first of the
//! person's own that shows), its popover opening on the title. Copy and Paste, Duplicate, Delete, the empty time the
//! keys choose and the keys that move an event are here too; what each means in time is the core's
//! (`cera_calendar::editing`).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adw::prelude::*;
use cera_calendar::editing;
use cera_calendar::layout::{MINUTES_PER_DAY, Minutes};
use cera_calendar::recurrence::When as Times;
use cera_calendar::view::{View, event_of, start_of};
use cera_core::calendar::{Asking, CalendarKind, Doing, Done, Draft, EventFields, Occurrences, Question, Target, Told, Undo, copied, default_calendar, mailing, newly_invited, question, question_told};
use cera_core::core::OpenAccount;
use cera_core::drag::{CalendarOnto, Carry, EventDragged, Modifier, Outcome, event_done_words, event_onto};
use cera_core::mail::MailError;
use gtk::{gdk, glib};

use super::views::{AreaKind, title_of, when_text};
use super::{CalendarWindow, Item, today};
use crate::tasks;

/// A change Ctrl+Z puts back: its account, what it was ("Move"), and how.
pub struct Undoable {
    pub account: Arc<OpenAccount>,
    pub what: &'static str,
    pub undo: Undo,
}

/// The event Ctrl+C copied: its account and calendar, what it says, and its title.
pub struct Copied {
    pub user_id: String,
    pub calendar_id: String,
    pub fields: EventFields,
    pub title: String,
}

/// The open account of `user_id`.
pub fn account(window: &CalendarWindow, user_id: &str) -> Option<Arc<OpenAccount>> {
    window.accounts().into_iter().find(|calendars| calendars.account.user_id == user_id).map(|calendars| calendars.open)
}

/// The event `item` shows, as the core names it: one that repeats (or one of a series' changed occurrences) by the
/// occurrence too.
pub fn target(item: &Item) -> Target {
    let occurrence = &item.occurrence;
    Target {
        calendar_id: occurrence.calendar_id.clone(),
        event_id: occurrence.event_id.clone(),
        moment: (occurrence.recurring || occurrence.changed_occurrence).then_some(occurrence.occurrence.moment),
    }
}

/// Whether the person may change `item`'s event, else why not, in the words a tooltip or toast says.
pub fn editable(item: &Item) -> Result<(), &'static str> {
    if item.occurrence.invited.is_some() {
        return Err("Only the organiser can change this event");
    }
    if !item.calendar.writable {
        return Err(match item.calendar.kind {
            CalendarKind::Subscribed => "A subscribed calendar is read-only",
            CalendarKind::Holidays => "A holiday calendar is read-only",
            _ => "This calendar is shared with you to see only",
        });
    }
    Ok(())
}

/// Whether the person may take `item`'s event off their calendar: an invitation they did not organise, in a calendar
/// they can write to (the web calendar lets an invitee delete their own copy), else why not.
pub fn removable(item: &Item) -> Result<(), &'static str> {
    if item.occurrence.invited.is_none() {
        return Err("You organise this event");
    }
    if !item.calendar.writable {
        return Err("This calendar is shared with you to see only");
    }
    Ok(())
}

thread_local! {
    /// A change is on its way; the changes asked for meanwhile wait their turn.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static WAITING: RefCell<VecDeque<Box<dyn FnOnce()>>> = RefCell::new(VecDeque::new());
}

/// Runs `job` once the changes before it are done: one change at a time, each read after the last is written, so two
/// quick changes (a title, then a place) never cross on their way to Proton. A job calls [`next`] when it is done,
/// whatever came of it.
pub(super) fn queued(job: impl FnOnce() + 'static) {
    if BUSY.with(|busy| busy.replace(true)) {
        WAITING.with(|waiting| waiting.borrow_mut().push_back(Box::new(job)));
    } else {
        job();
    }
}

/// The change on its way is done: the next one waiting starts.
pub(super) fn next() {
    match WAITING.with(|waiting| waiting.borrow_mut().pop_front()) {
        Some(job) => job(),
        None => BUSY.with(|busy| busy.set(false)),
    }
}

/// Asks `question`, if there is one, then calls `then` with the occurrences the answer changes; with none, at once
/// for all (a one-off event, which Undo puts back). Cancel, Escape or closing the alert gives none.
pub fn ask(window: &CalendarWindow, question: Option<Question>, then: impl FnOnce(Option<Occurrences>) + 'static) {
    let Some(question) = question else {
        then(Some(Occurrences::All));
        return;
    };
    let dialog = adw::AlertDialog::new(Some(&question.heading), Some(&question.body));
    dialog.add_response("cancel", "_Cancel");
    // The choices from the narrowest: Only This Event first, All Events last. A stack of buttons shows the responses
    // last added first, so several are added the other way round.
    let order: Vec<usize> = if question.answers.len() > 1 { (0..question.answers.len()).rev().collect() } else { vec![0] };
    for at in order {
        if let Some((_, words)) = question.answers.get(at) {
            dialog.add_response(&at.to_string(), words);
        }
    }
    let deleting = question.heading.starts_with("Delete") || question.heading.starts_with("Remove");
    if !question.answers.is_empty() {
        let last = question.answers.len() - 1;
        if deleting {
            // All Events is the one that cannot be put back by choosing again.
            dialog.set_response_appearance(&last.to_string(), adw::ResponseAppearance::Destructive);
        } else {
            dialog.set_response_appearance("0", adw::ResponseAppearance::Suggested);
        }
    }
    // What Return does is what the alert reads first: the narrowest change, or Send. A delete that notifies people
    // leaves it on Cancel.
    let notifying = deleting && question.answers.len() == 1;
    dialog.set_default_response(Some(if question.answers.is_empty() || notifying { "cancel" } else { "0" }));
    dialog.set_close_response("cancel");
    let then = Rc::new(RefCell::new(Some(then)));
    let answers: Vec<Occurrences> = question.answers.iter().map(|(which, _)| *which).collect();
    dialog.connect_response(None, move |_, response| {
        let which = response.parse::<usize>().ok().and_then(|at| answers.get(at).copied());
        if let Some(then) = then.borrow_mut().take() {
            then(which);
        }
    });
    dialog.present(Some(window.window()));
}

thread_local! {
    /// The toast offering Undo for the change last made: Ctrl+Z (or its button) takes it away, as what it offered is done.
    static UNDO_TOAST: RefCell<Option<adw::Toast>> = const { RefCell::new(None) };
}

/// Runs `change` for `open`'s account; once made, keeps its Undo (named `what`) and says `said` in a toast with Undo.
/// The window's watch reads the change (it is written to the store before Proton answers, and again with Proton's
/// answer), so it reads nothing more itself; Proton refusing it says why and reads again. The next change waiting
/// starts after it.
fn run<F>(window: &CalendarWindow, open: &Arc<OpenAccount>, (what, named): (&'static str, &str), said: String, change: F, after: impl FnOnce(&Done) + 'static)
where
    F: Future<Output = Result<Done, MailError>> + Send + 'static,
{
    run_showing(window, open, (what, named), said, change, after, None);
}

/// What a toast says when Proton refuses a change (`what`, "Move") to the event `named` (its title in quotes): the
/// change is undone in the store, so the event is back as Proton keeps it, or a new one is not made.
fn refusal_words(what: &str, named: &str, problem: &MailError) -> String {
    match what {
        "New Event" | "Copy" | "Paste" => format!("{named} was not made: Proton refused it ({problem})"),
        "Delete" | "Remove from Calendar" => format!("{named} is back: Proton did not take its removal ({problem})"),
        _ => format!("{named} is back as it was: Proton did not take the change ({problem})"),
    }
}

/// [`run`] for an event made on `away`, a day the period shown does not hold: its toast offers Show, which takes the
/// grid there, and Ctrl+Z (or Go To's Undo) undoes it.
fn run_showing<F>(
    window: &CalendarWindow,
    open: &Arc<OpenAccount>,
    (what, named): (&'static str, &str),
    said: String,
    change: F,
    after: impl FnOnce(&Done) + 'static,
    away: Option<jiff::civil::Date>,
) where
    F: Future<Output = Result<Done, MailError>> + Send + 'static,
{
    let (window, open, named) = (window.clone(), Arc::clone(open), named.to_owned());
    tasks::run(change, move |done| match done {
        Ok(done) => {
            match done.undo.clone() {
                Some(undo) => {
                    window.undo_stack().borrow_mut().push(Undoable { account: open, what, undo });
                    let toast = match away {
                        Some(day) => {
                            let toast = adw::Toast::builder().title(&said).button_label("Show").build();
                            let window = window.clone();
                            toast.connect_button_clicked(move |_| window.go_to_date(day));
                            toast
                        }
                        None => {
                            let toast = adw::Toast::builder().title(&said).button_label("Undo").action_name("win.undo").build();
                            UNDO_TOAST.with(|last| last.replace(Some(toast.clone())));
                            toast
                        }
                    };
                    window.add_toast(toast);
                }
                None => window.toast(&format!("{said}. This change cannot be undone")),
            }
            after(&done);
            next();
        }
        Err(problem) => {
            let said = refusal_words(what, &named, &problem);
            window.toast(&said);
            window.announce(&said);
            super::drag::release_ghost(&window);
            window.read();
            next();
        }
    });
}

/// Changes `item`'s event as `change` says, asking first what the core's question says; `what` names it for Undo
/// ("Move"), `said` in the toast once made. `new_rule`: the change gives it another rule.
pub fn change(window: &CalendarWindow, item: &Item, what: &'static str, said: String, new_rule: bool, change: impl FnOnce(&mut EventFields) + 'static) {
    change_then(window, item, what, said, new_rule, change, |_| {});
}

/// [`change`], then `after` once Proton has it.
pub fn change_then(
    window: &CalendarWindow,
    item: &Item,
    what: &'static str,
    said: String,
    new_rule: bool,
    change: impl FnOnce(&mut EventFields) + 'static,
    after: impl FnOnce(&Done) + 'static,
) {
    change_with(window, item, (what, said), new_rule, change, after, None);
}

/// [`change_then`] from the form, which said a Proton Meet link will be added (`add_meet`): made once the person
/// has answered the change's question, then saved with it.
pub fn change_then_with_meet(
    window: &CalendarWindow,
    item: &Item,
    said: String,
    new_rule: bool,
    change: impl FnOnce(&mut EventFields) + 'static,
    after: impl FnOnce(&Done) + 'static,
    add_meet: bool,
) {
    change_with(window, item, ("Change", said), new_rule, change, after, add_meet.then(MeetLink::default));
}

/// What the popover's Add Proton Meet Link hears of its change (`add_meet_link`).
pub struct MeetHeard {
    /// The change puts a question first ("Send Update?"): the popover gives way to it.
    pub asking: Box<dyn FnOnce()>,
    /// The event's link once Proton has the change; none where the question was cancelled, the event could not be
    /// read or Proton refused the change. Called once, whichever way the change ends.
    pub ended: Box<dyn FnOnce(Option<cera_core::calendar::Conference>)>,
}

/// A Proton Meet link made with a change (`change_with`): `made` holds the event's conference once saved, and
/// `asking` runs as the change's question is put.
#[derive(Default)]
struct MeetLink {
    made: Arc<Mutex<Option<cera_core::calendar::Conference>>>,
    asking: Option<Box<dyn FnOnce()>>,
}

/// Calls its `ended` with none when dropped unused: a change that ends any other way than made (cancelled,
/// refused, unreadable) drops what was to run after it.
struct Ending(Option<Box<dyn FnOnce(Option<cera_core::calendar::Conference>)>>);

impl Ending {
    fn made(mut self, conference: Option<cera_core::calendar::Conference>) {
        if let Some(ended) = self.0.take() {
            ended(conference);
        }
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        if let Some(ended) = self.0.take() {
            ended(None);
        }
    }
}

/// Adds a new Proton Meet link to `item`'s event (the popover's Add Proton Meet Link): the meeting made once the
/// person has answered the change's question, named for the event's title as it is then, and saved with it, so a
/// question cancelled leaves no meeting at Proton. `heard` hears of the question and of the link made.
pub fn add_meet_link(window: &CalendarWindow, item: &Item, heard: MeetHeard) {
    let link = MeetLink { made: Arc::default(), asking: Some(heard.asking) };
    let (made, ending) = (Arc::clone(&link.made), Ending(Some(heard.ended)));
    let after = move |_: &Done| {
        let conference = made.lock().ok().and_then(|mut made| made.take());
        ending.made(conference);
    };
    change_with(window, item, ("Add Meet Link", "Added a Proton Meet link".to_owned()), false, |_| {}, after, Some(link));
}

fn change_with(
    window: &CalendarWindow,
    item: &Item,
    (what, said): (&'static str, String),
    new_rule: bool,
    change: impl FnOnce(&mut EventFields) + 'static,
    after: impl FnOnce(&Done) + 'static,
    meet: Option<MeetLink>,
) {
    let add_meet = meet.is_some();
    let (made, meet_asking) = match meet {
        Some(MeetLink { made, asking }) => (Some(made), asking),
        None => (None, None),
    };
    if let Err(why) = editable(item) {
        window.toast(why);
        super::drag::release_ghost(window);
        return;
    }
    let Some(open) = account(window, &item.user_id) else {
        super::drag::release_ghost(window);
        return;
    };
    let (target, title, user_id) = (target(item), title_of(item), item.user_id.clone());
    let window = window.clone();
    queued(move || {
        let reading = (Arc::clone(&open), target.clone());
        tasks::run(async move { reading.0.asking(&reading.1, Doing::Change, new_rule).await }, move |read| match read {
            Err(problem) => {
                window.toast(&format!("The event could not be read: {problem}"));
                super::drag::release_ghost(&window);
                next();
            }
            Ok((asking, mut fields)) => {
                let before = fields.clone();
                change(&mut fields);
                // What the change mails decides what is asked: nothing for a change nobody needs to hear.
                // A link made after the question is a change the invitees hear of, as any other link added.
                let mut told = fields.clone();
                if add_meet && told.conference.is_none() {
                    told.conference = Some(cera_core::calendar::Conference::proton_meet("", "", ""));
                }
                let asking = Asking { mailing: Some(mailing(&before, &told)), ..asking };
                // The title as the change leaves it, which the alert names.
                let named = if fields.title.trim().is_empty() { title.clone() } else { fields.title.trim().to_owned() };
                let zone = window.zone_of();
                let told = Told {
                    who: newly_invited(&before, &fields, |email| crate::card_names::get().name(Some(&user_id), "", email)),
                    when: when_words(&fields.when.clone().into(), &zone),
                };
                let asked = question_told(asking, &named, &told);
                // The toast says who was told once Proton has the change (R11 of the flow's review B).
                let mailed = {
                    let mut after = fields.clone();
                    if add_meet && after.conference.is_none() {
                        after.conference = Some(cera_core::calendar::Conference::proton_meet("", "", ""));
                    }
                    cera_core::calendar::told(&before, &after, |email| crate::card_names::get().name(Some(&user_id), "", email))
                };
                let with_people = !before.attendees.is_empty() || !fields.attendees.is_empty();
                let said = cera_core::calendar::said_told(&said, cera_core::calendar::told_words(&mailed, with_people).as_deref());
                if asked.is_some()
                    && let Some(giving_way) = meet_asking
                {
                    giving_way();
                }
                if asked.is_some() {
                    super::drag::asking();
                }
                let this = window.clone();
                ask(&window, asked, move |which| {
                    let Some(which) = which else {
                        super::drag::release_ghost(&this);
                        this.read();
                        next();
                        return;
                    };
                    super::drag::answered(&this);
                    let writing = Arc::clone(&open);
                    let changing = async move {
                        let mut fields = fields;
                        if add_meet && fields.conference.is_none() {
                            fields.conference = Some(writing.create_meet_link(&target.calendar_id, &fields.title).await?);
                        }
                        let done = writing.change(&target, which, &fields).await?;
                        // The link the event has now, for the popover that asked for it.
                        if let Some(made) = made
                            && let Ok(mut made) = made.lock()
                        {
                            made.clone_from(&fields.conference);
                        }
                        Ok(done)
                    };
                    run(&this, &open, (what, &quoted(&named)), said, changing, after);
                });
            }
        });
    });
}

/// Moves `item`'s event to `when` (its occurrence's new times), or with `copy` makes a copy there.
pub fn retime(window: &CalendarWindow, item: &Item, when: Times, copy: bool) {
    let zone = window.zone_of();
    let said = format!("{} {}, {}", if copy { "Copied" } else { "Moved" }, quoted(&title_of(item)), day_and_time(&when, &zone));
    if copy {
        copy_to(window, item, when, said);
        return;
    }
    change(window, item, "Move", said, false, move |fields| fields.when = when.into());
}

/// A copy of `item`'s event made at `when`, in its calendar: a single event, no one invited.
fn copy_to(window: &CalendarWindow, item: &Item, when: Times, said: String) {
    copy_into(window, item, when, &item.user_id.clone(), &item.calendar.id.clone(), said);
}

/// A copy of `item`'s event made at `when` in the calendar `calendar_id` of `user_id`'s account (its own or another):
/// a single event, no one invited, undone in the account it was made in.
fn copy_into(window: &CalendarWindow, item: &Item, when: Times, user_id: &str, calendar_id: &str, said: String) {
    let (Some(open), Some(into)) = (account(window, &item.user_id), account(window, user_id)) else {
        super::drag::release_ghost(window);
        return;
    };
    let (target, calendar_id) = (target(item), calendar_id.to_owned());
    let window = window.clone();
    queued(move || {
        let reading = (Arc::clone(&open), target);
        tasks::run(async move { reading.0.read_target(&reading.1).await }, move |read| match read {
            Err(problem) => {
                window.toast(&format!("The event could not be read: {problem}"));
                super::drag::release_ghost(&window);
                next();
            }
            Ok(fields) => {
                let copy = EventFields { when: when.into(), ..copied(&fields) };
                let named = quoted(&copy.title);
                let writing = Arc::clone(&into);
                run(&window, &into, ("Copy", &named), said, async move { writing.make(&calendar_id, &copy).await }, |_| {});
            }
        });
    });
}

/// "Friday 5 February, 14:15" or "Friday 5 February" for all day.
fn day_and_time(when: &Times, zone: &jiff::tz::TimeZone) -> String {
    match when {
        Times::AllDay { first, .. } => first.strftime("%A %-d %B").to_string(),
        Times::Timed { start, .. } => {
            let here = start.with_time_zone(zone.clone());
            format!("{}, {}", here.strftime("%A %-d %B"), super::views::clock(here.time()))
        }
    }
}

/// When an event is, as an alert says it: "Wednesday 30 December at 10:00", a whole day "Wednesday 30 December".
fn when_words(when: &Times, zone: &jiff::tz::TimeZone) -> String {
    match when {
        Times::AllDay { first, .. } => first.strftime("%A %-d %B").to_string(),
        Times::Timed { start, .. } => {
            let here = start.with_time_zone(zone.clone());
            format!("{} at {}", here.strftime("%A %-d %B"), super::views::clock(here.time()))
        }
    }
}

fn quoted(title: &str) -> String {
    format!("“{title}”")
}

/// The calendar a new event goes to: of the first account with one that shows and can be written, its default (Proton's,
/// else the first of the person's own).
pub(super) fn new_event_calendar(window: &CalendarWindow) -> Option<(String, String)> {
    let mut accounts = window.accounts();
    // With several accounts, the one whose calendar was chosen last in the sidebar comes first, as the account of the
    // selected place does for a new message (DESIGN.md, "Accounts"); the popover names the calendar before it saves.
    if let Some(chosen) = window.chosen_calendar()
        && let Some(at) = accounts.iter().position(|calendars| chosen.starts_with(&format!("{}/", calendars.account.user_id)))
    {
        accounts[..=at].rotate_right(1);
    }
    accounts.into_iter().find_map(|calendars| {
        let user = calendars.account.user_id.clone();
        let shown: Vec<_> = calendars.calendars.iter().filter(|calendar| window.is_shown(&user, calendar)).cloned().collect();
        let settings = window.calendar_settings_of(&user);
        default_calendar(&shown, settings.as_ref()).map(|calendar| (user.clone(), calendar.id.clone()))
    })
}

/// Makes an event over `when` in the default calendar: a placeholder in the grid with the new event's card waiting
/// for its sentence, on this computer only. Nothing is sent to Proton until Return ([`make_draft`], [`make_event`]);
/// closed otherwise it is gone, with nothing to undo (DESIGN.md, "The new event's card"; maintainer, 2026-12-27).
pub fn new_event(window: &CalendarWindow, when: Times) {
    new_event_with(window, when, "");
}

/// [`new_event`] with the sentence already typed: text dropped on the grid, a line to be answered again.
pub fn new_event_titled(window: &CalendarWindow, when: Times, title: &str) {
    new_event_with(window, when, title);
}

/// [`new_event`] over `when` with `text` typed in its title.
pub fn new_event_with(window: &CalendarWindow, when: Times, text: &str) {
    let Some((user_id, calendar_id)) = new_event_calendar(window) else {
        window.toast("No calendar shown can take new events");
        super::drag::release_ghost(window);
        return;
    };
    super::placeholder::open(window, user_id, Draft::new(calendar_id, when.into()), text);
}

/// Makes the event a placeholder named: through the core, which sends nothing for one with no title, with its Undo and
/// toast as any event made. Its ghost stays in the grid until the store shows the event.
pub fn make_draft(window: &CalendarWindow, user_id: String, draft: Draft) {
    let Some(open) = account(window, &user_id) else {
        super::drag::release_ghost(window);
        return;
    };
    let Some(fields) = draft.fields() else {
        super::drag::release_ghost(window);
        return;
    };
    let said = made_said(window, &fields);
    let calendar_id = draft.calendar_id().to_owned();
    let window = window.clone();
    queued(move || {
        let writing = Arc::clone(&open);
        let change = async move { writing.make_draft(&draft).await?.ok_or(MailError::Unsupported("making an event nobody named")) };
        let this = window.clone();
        let away = away_day(&window, &fields);
        let named = quoted(&fields.title);
        run_showing(&window, &open, ("New Event", &named), said, change, move |done| shown(&this, &user_id, &calendar_id, &fields, done), away);
    });
}

/// "Added “Lunch”, Friday 5 February, 14:15".
fn made_said(window: &CalendarWindow, fields: &EventFields) -> String {
    let when: Times = fields.when.clone().into();
    format!("Added {}, {}", quoted(&fields.title), day_and_time(&when, &window.zone_of()))
}

/// The day a new event over `fields`' times starts on, where the period shown does not hold it: its toast offers Show
/// rather than the grid moving under the person (DESIGN.md, "The new event's card").
fn away_day(window: &CalendarWindow, fields: &EventFields) -> Option<jiff::civil::Date> {
    let when: Times = fields.when.clone().into();
    let date = super::views::first_day(&when, &window.zone_of());
    (!window.period().contains(date)).then_some(date)
}

/// An event just made is chosen, shown where the period holds it, and there once Show takes the grid to its day.
fn shown(window: &CalendarWindow, user_id: &str, calendar_id: &str, fields: &EventFields, done: &Done) {
    let zone = window.zone_of();
    let when: Times = fields.when.clone().into();
    let key = format!("{user_id}/{calendar_id}/{}/{}", done.event_id, event_of(&when, &zone).start);
    window.select(Some(key.clone()));
    focus_made(window, &key);
}

/// The focus on an event just made, once the grid is drawn with it, unless the person has put it somewhere of their own:
/// it is left on a day's header (where closing the card and drawing the grid again drop it) or nowhere, never there.
fn focus_made(window: &CalendarWindow, key: &str) {
    let (window, key, tries) = (window.clone(), key.to_owned(), Rc::new(Cell::new(0)));
    glib::timeout_add_local(Duration::from_millis(60), move || {
        tries.set(tries.get() + 1);
        let lost = gtk::prelude::GtkWindowExt::focus(window.window()).is_none_or(|focus| focus.has_css_class("cera-day-head") || focus == *window.host().upcast_ref::<gtk::Widget>());
        if !lost {
            return glib::ControlFlow::Break;
        }
        if let Some(button) = window.inner_button(&key) {
            button.grab_focus();
            return glib::ControlFlow::Break;
        }
        if tries.get() >= 8 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

/// Whether saving gives the event a Proton Meet link Proton's setting asks for (DESIGN.md, "Making and changing
/// events"). Such a link is made only once the event is saved and the person has said to send its invitations: a
/// form cancelled leaves nothing at Proton, a meeting included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meet {
    No,
    /// Where it invites people and the setting asks (`OpenAccount::adds_meet_link`): an event made straight from the
    /// new event's card, whose foot says so first and a toast after, with Turn Off.
    IfAsked,
    /// The form said it would be added (a new event's form, the card's Details… included), or the sentence asked for
    /// one ("on Meet").
    Add,
}

/// Makes the event `fields` say in `calendar_id` of `user_id`'s account, through the core with its Undo, a Proton
/// Meet link made for it first as `meet` says. Where `asks`, one that invites people asks first, as saving any change
/// that mails them does (DESIGN.md, "Invitees told first"): `again` is called where the person cancels the question,
/// so what was typed can be shown again. The new event's card asks nothing, its default button having named who is
/// told ("Add and Invite John"); the toast names them after.
pub fn make_event(window: &CalendarWindow, user_id: String, calendar_id: String, fields: EventFields, again: impl FnOnce() + 'static, meet: Meet, asks: bool) {
    let Some(open) = account(window, &user_id) else {
        super::drag::release_ghost(window);
        return;
    };
    // What making it mails: the invitation to each person invited, named in the toast.
    let nobody = EventFields { attendees: Vec::new(), ..fields.clone() };
    let said = cera_core::calendar::said_told(
        &made_said(window, &fields),
        cera_core::calendar::told_words(&newly_invited(&nobody, &fields, |email| crate::card_names::get().name(Some(&user_id), "", email)), false).as_deref(),
    );
    let told = Told {
        who: newly_invited(&nobody, &fields, |email| crate::card_names::get().name(Some(&user_id), "", email)),
        when: when_words(&fields.when.clone().into(), &window.zone_of()),
    };
    let asked = question_told(
        Asking { doing: Doing::Change, repeats: false, first: true, new_rule: false, invitees: 0, mailing: Some(mailing(&nobody, &fields)) },
        &fields.title,
        &told,
    )
    .filter(|_| asks);
    let window = window.clone();
    ask(&window.clone(), asked, move |which| {
        if which.is_none() {
            super::drag::release_ghost(&window);
            again();
            return;
        }
        let this = window.clone();
        let writing = Arc::clone(&open);
        let calendar = calendar_id.clone();
        let linked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let told = Arc::clone(&linked);
        queued(move || {
            let made = fields.clone();
            let making = async move {
                let mut fields = fields;
                let asked = match meet {
                    Meet::No => false,
                    Meet::Add => fields.conference.is_none(),
                    Meet::IfAsked => writing.adds_meet_link(&calendar, &[], &fields).await.unwrap_or(false),
                };
                if asked {
                    fields.conference = Some(writing.create_meet_link(&calendar, &fields.title).await?);
                    linked.store(meet == Meet::IfAsked, std::sync::atomic::Ordering::Relaxed);
                }
                writing.make(&calendar, &fields).await
            };
            let open_now = Arc::clone(&open);
            let away = away_day(&window, &made);
            let named = quoted(&made.title);
            run_showing(&window, &open, ("New Event", &named), said, making, move |done| {
                if told.load(std::sync::atomic::Ordering::Relaxed) {
                    let toast = adw::Toast::builder().title("Added a Proton Meet link automatically").button_label("Turn Off").build();
                    let (window, open) = (this.clone(), open_now);
                    toast.connect_button_clicked(move |_| super::meet::turn_off_automatic(&window, Arc::clone(&open)));
                    this.add_toast(toast);
                }
                shown(&this, &user_id, &calendar_id, &made, done);
            }, away);
        });
    });
}

/// What Ctrl+N and an empty grid time have chosen to make an event over: an empty time, in Month a day, else a day
/// shown that does not hold today (its 9:00), else nothing (an hour from the next whole hour).
pub fn chosen_time(window: &CalendarWindow) -> Option<cera_calendar::quick::Chosen> {
    use cera_calendar::quick::Chosen;
    let zone = window.zone_of();
    // A time chosen in another period (another week, once the view moved on) is no longer the one in sight.
    let in_sight = window.slot().get().filter(|(start, _)| window.period().contains(editing::civil(*start).date()));
    if let Some((start, end)) = in_sight {
        if window.period().view == View::Month {
            return Some(Chosen::Day(editing::civil(start).date()));
        }
        if let (Ok(start), Ok(end)) = (editing::zoned(start, &zone), editing::zoned(end, &zone)) {
            return Some(Chosen::Slot { start, end });
        }
    }
    let period = window.period();
    let now = jiff::Timestamp::now().to_zoned(zone.clone());
    if period.contains(now.date()) {
        return None;
    }
    let start = start_of(period.anchor) + 9 * 60;
    match (editing::zoned(start, &zone), editing::zoned(start + editing::DEFAULT_LENGTH, &zone)) {
        (Ok(start), Ok(end)) => Some(Chosen::Slot { start, end }),
        _ => None,
    }
}

/// Deletes `item`'s event, asking first for one that repeats or has invitees; a one-off is undone instead.
pub fn delete(window: &CalendarWindow, item: &Item) {
    if let Err(why) = editable(item) {
        window.toast(why);
        return;
    }
    let Some(open) = account(window, &item.user_id) else { return };
    let (target, title) = (target(item), title_of(item));
    // Those invited are each sent a cancellation.
    let people: Vec<String> = item.occurrence.attendees.iter().map(|attendee| super::popover::shown_name(&item.user_id, &attendee.person)).collect();
    let window = window.clone();
    queued(move || {
        let reading = (Arc::clone(&open), target.clone());
        tasks::run(async move { reading.0.asking(&reading.1, Doing::Delete, false).await }, move |read| match read {
            Err(problem) => {
                window.toast(&format!("The event could not be read: {problem}"));
                next();
            }
            Ok((asking, _)) => {
                let asked = question(asking, &title);
                let this = window.clone();
                ask(&window, asked, move |which| {
                    let Some(which) = which else {
                        next();
                        return;
                    };
                    let writing = Arc::clone(&open);
                    let said = format!("Deleted {}", quoted(&title));
                    let said = cera_core::calendar::said_told(&said, cera_core::calendar::told_words(&people, !people.is_empty()).as_deref());
                    this.select(None);
                    run(&this, &open, ("Delete", &quoted(&title)), said, async move { writing.remove(&target, which).await }, |_| {});
                });
            }
        });
    });
}

/// Takes the invitation `item` shows off the person's calendar, after asking (Remove from Calendar…): the whole
/// series where it repeats, the organiser told that the person declines where they had said yes or maybe
/// (`cera_core::calendar::removal_question`). There is nothing to undo, so the toast says so.
pub fn remove_invitation(window: &CalendarWindow, item: &Item) {
    if let Err(why) = removable(item) {
        window.toast(why);
        return;
    }
    let Some(open) = account(window, &item.user_id) else { return };
    let (target, title) = (target(item), title_of(item));
    let answer = item.occurrence.invited.and_then(|invited| invited.answer);
    let asked = cera_core::calendar::removal_question(answer, item.occurrence.cancelled, &title);
    // The organiser is told where the person had said yes or maybe to it, as the question says.
    let tells = !item.occurrence.cancelled && matches!(answer, Some(cera_core::invitations::Answer::Yes | cera_core::invitations::Answer::Maybe));
    let organiser: Vec<String> = item.occurrence.organizer.iter().filter(|_| tells).map(|person| super::popover::shown_name(&item.user_id, person)).collect();
    let this = window.clone();
    queued(move || {
        ask(&this.clone(), Some(asked), move |which| {
            if which.is_none() {
                next();
                return;
            }
            let writing = Arc::clone(&open);
            let said = format!("Removed {} from your calendar", quoted(&title));
            let said = cera_core::calendar::said_told(&said, cera_core::calendar::told_words(&organiser, true).as_deref());
            this.select(None);
            run(&this, &open, ("Remove from Calendar", &quoted(&title)), said, async move { writing.remove_from_calendar(&target).await }, |_| {});
        });
    });
}

/// Moves `item`'s event (every occurrence of one that repeats) to another calendar of its account.
pub fn move_to_calendar(window: &CalendarWindow, item: &Item, to: &str, name: &str) {
    if let Err(why) = editable(item) {
        window.toast(why);
        return;
    }
    let Some(open) = account(window, &item.user_id) else { return };
    let (target, to) = (target(item), to.to_owned());
    let named = quoted(&title_of(item));
    let said = format!("Moved {named} to {name}");
    let writing = Arc::clone(&open);
    let window = window.clone();
    queued(move || run(&window, &open, ("Calendar Change", &named), said, async move { writing.move_to(&target, &to).await }, |_| {}));
}

/// What `item`'s event dropped on the calendar `calendar_id` of `user_id`'s account does with `modifier` held, or why
/// it is refused (`docs/design/drag-and-drop.md`, 5, decided by `cera_core::drag::event_onto`): within its account it
/// moves there (Ctrl copies), into another account it is copied, never moved (Shift is refused); a read-only calendar
/// takes none, and an event with attendees or an invitation goes to no other account, where it would have a second
/// organiser.
pub fn onto_outcome(window: &CalendarWindow, item: &Item, user_id: &str, calendar_id: &str, modifier: Modifier) -> Outcome {
    let accounts = window.accounts();
    let Some((calendars, calendar)) = accounts
        .iter()
        .filter(|calendars| calendars.account.user_id == user_id)
        .find_map(|calendars| calendars.calendars.iter().find(|calendar| calendar.id == calendar_id).map(|calendar| (calendars, calendar)))
    else {
        return Outcome::Refused("That calendar is gone".to_owned());
    };
    let other_account = item.user_id != user_id;
    let event = EventDragged {
        title: title_of(item),
        with_people: item.occurrence.invited.is_some() || !item.occurrence.attendees.is_empty(),
        unchangeable: editable(item).err().map(str::to_owned),
    };
    let onto = CalendarOnto {
        name: calendar.name.clone(),
        other_account: other_account.then(|| crate::model::label(&calendars.account)),
        writable: calendar.writable,
        holds_it: !other_account && item.calendar.id == calendar_id,
    };
    event_onto(&event, &onto, modifier)
}

/// `item`'s event dropped on the calendar `calendar_id` of `user_id`'s account: moved there within its account (every
/// occurrence of one that repeats), copied with Ctrl held or into another account (a single event, no one invited);
/// said in a toast and to a screen reader.
pub fn onto_calendar(window: &CalendarWindow, item: &Item, user_id: &str, calendar_id: &str, modifier: Modifier) {
    let carry = match onto_outcome(window, item, user_id, calendar_id, modifier) {
        Outcome::Refused(why) => {
            window.toast(&why);
            window.announce(&why);
            return;
        }
        Outcome::Do(carry, _) => carry,
    };
    let accounts = window.accounts();
    let name = accounts
        .iter()
        .filter(|calendars| calendars.account.user_id == user_id)
        .flat_map(|calendars| calendars.calendars.iter())
        .find(|calendar| calendar.id == calendar_id)
        .map(|calendar| calendar.name.clone())
        .unwrap_or_default();
    let account = accounts.iter().find(|calendars| calendars.account.user_id == user_id).filter(|_| item.user_id != user_id).map(|calendars| crate::model::label(&calendars.account));
    let said = event_done_words(carry, &title_of(item), &name, account.as_deref());
    window.announce(&said);
    match carry {
        Carry::Move => move_to_calendar(window, item, calendar_id, &name),
        _ => copy_into(window, item, item.occurrence.occurrence.when.clone(), user_id, calendar_id, said),
    }
}

/// Duplicate (Ctrl+D): a copy at the same time, in the same calendar.
pub fn duplicate(window: &CalendarWindow, item: &Item) {
    let said = format!("Duplicated {}", quoted(&title_of(item)));
    copy_to(window, item, item.occurrence.occurrence.when.clone(), said);
}

/// Copy (Ctrl+C): what the event says, for Paste.
pub fn copy(window: &CalendarWindow, item: &Item) {
    let Some(open) = account(window, &item.user_id) else { return };
    let target = target(item);
    let (title, user_id, calendar_id) = (title_of(item), item.user_id.clone(), item.calendar.id.clone());
    let window = window.clone();
    tasks::run(async move { open.read_target(&target).await }, move |read| match read {
        Err(problem) => window.toast(&format!("The event could not be read: {problem}")),
        Ok(fields) => {
            window.toast(&format!("Copied {}", quoted(&title)));
            window.copied().replace(Some(Copied { user_id, calendar_id, fields: copied(&fields), title }));
        }
    });
}

/// Paste (Ctrl+V): the event copied, made at the empty time chosen (its length kept), else at its own time on the day
/// shown; in its own calendar while that shows, else the default.
pub fn paste(window: &CalendarWindow) {
    let Some((user_id, calendar_id, fields, title)) =
        window.copied().borrow().as_ref().map(|copied| (copied.user_id.clone(), copied.calendar_id.clone(), copied.fields.clone(), copied.title.clone()))
    else {
        window.toast("Copy an event first");
        return;
    };
    let zone = window.zone_of();
    let times: Times = fields.when.clone().into();
    let period = window.period();
    let first = super::views::first_day(&times, &zone);
    let when = match window.slot().get().filter(|(start, _)| period.contains(editing::civil(*start).date())) {
        // In Month the time chosen is a day: the event keeps its time of day there.
        Some((start, _)) if period.view == View::Month => {
            editing::by_days(&times, (editing::civil(start).date() - first).get_days().into(), &zone)
        }
        Some((start, _)) => editing::starting_at(&times, start, &zone),
        None => {
            let day = if period.view == View::Day || !period.contains(first) { period.anchor } else { first };
            editing::by_days(&times, (day - first).get_days().into(), &zone)
        }
    };
    let Ok(when) = when else { return };
    let shown = window
        .accounts()
        .into_iter()
        .find(|calendars| calendars.account.user_id == user_id)
        .and_then(|calendars| calendars.calendars.into_iter().find(|calendar| calendar.id == calendar_id))
        .is_some_and(|calendar| calendar.writable && window.is_shown(&user_id, &calendar));
    let (user_id, calendar_id) = if shown { (user_id, calendar_id) } else {
        let Some(chosen) = new_event_calendar(window) else {
            window.toast("No calendar shown can take new events");
            return;
        };
        chosen
    };
    let Some(open) = account(window, &user_id) else { return };
    let said = format!("Pasted {}, {}", quoted(&title), day_and_time(&when, &zone));
    let pasted = EventFields { when: when.into(), ..fields };
    let writing = Arc::clone(&open);
    let window = window.clone();
    let named = quoted(&title);
    queued(move || run(&window, &open, ("Paste", &named), said, async move { writing.make(&calendar_id, &pasted).await }, |_| {}));
}

/// Ctrl+Z: puts the last change back, once the changes on their way are done; one that would mail invitees again
/// asks first.
pub fn undo(window: &CalendarWindow) {
    let window = window.clone();
    queued(move || undo_last(&window));
}

fn undo_last(window: &CalendarWindow) {
    let Some(last) = window.undo_stack().borrow_mut().pop() else {
        window.toast("Nothing to undo");
        next();
        return;
    };
    let invitees = last.undo.invitees();
    let asked = (invitees > 0).then(|| Question {
        heading: format!("Send Update to {}?", if invitees == 1 { "1 Invitee".to_owned() } else { format!("{invitees} Invitees") }),
        body: "Undoing the change sends those invited the event as it was, by mail.".to_owned(),
        answers: vec![(Occurrences::All, "Undo and Send".to_owned())],
    });
    let this = window.clone();
    ask(window, asked, move |which| {
        if which.is_none() {
            this.undo_stack().borrow_mut().push(last);
            next();
            return;
        }
        let Undoable { account, what, undo } = last;
        if let Some(toast) = UNDO_TOAST.with(|last| last.borrow_mut().take()) {
            toast.dismiss();
        }
        let window = this.clone();
        tasks::run(async move { account.undo(&undo).await }, move |done| {
            // Undone, the store rings and the window reads it; refused, it reads again.
            match done {
                Ok(()) => window.toast(&format!("Undid {what}")),
                Err(problem) => {
                    window.toast(&format!("Proton did not take the undo: {problem}"));
                    window.read();
                }
            }
            next();
        });
    });
}

/// How the keys move an event.
#[derive(Clone, Copy)]
pub enum Nudge {
    Minutes(i64),
    Days(i64),
}

/// A move by the keys waiting to go, so a burst of presses is one change to Proton.
struct Nudging {
    key: String,
    item: Item,
    when: Times,
    timer: Option<glib::SourceId>,
}

thread_local! {
    static NUDGING: RefCell<Option<Nudging>> = const { RefCell::new(None) };
}

/// How long the keys may rest before their moves go to Proton as one change.
const NUDGE_REST: Duration = Duration::from_millis(700);

/// Alt+Shift+arrows: moves `item`'s event 15 minutes or a day, shown at once where it goes and said by the screen
/// reader; the presses of a burst go to Proton as one change once the keys rest.
pub fn nudge(window: &CalendarWindow, item: &Item, by: Nudge) {
    if let Err(why) = editable(item) {
        window.toast(why);
        return;
    }
    let zone = window.zone_of();
    let key = item.key();
    let previous = NUDGING.with(|nudging| nudging.borrow_mut().take());
    let from = match previous {
        Some(mut waiting) if waiting.key == key => {
            if let Some(timer) = waiting.timer.take() {
                timer.remove();
            }
            waiting.when
        }
        Some(other) => {
            commit(window, other);
            item.occurrence.occurrence.when.clone()
        }
        None => item.occurrence.occurrence.when.clone(),
    };
    let moved = match by {
        Nudge::Minutes(minutes) => editing::by_minutes(&from, minutes, &zone),
        Nudge::Days(days) => editing::by_days(&from, days, &zone),
    };
    let Ok(when) = moved else { return };
    super::drag::show_ghost(window, item, &when);
    let words = format!("{}, {}", day_and_time(&when, &zone), when_text(&when, &zone));
    window.window().upcast_ref::<gtk::Widget>().announce(&words, gtk::AccessibleAnnouncementPriority::Medium);
    let this = window.clone();
    let timer = glib::timeout_add_local_once(NUDGE_REST, move || {
        if let Some(mut waiting) = NUDGING.with(|nudging| nudging.borrow_mut().take()) {
            waiting.timer = None;
            commit(&this, waiting);
        }
    });
    NUDGING.with(|nudging| nudging.replace(Some(Nudging { key, item: item.clone(), when, timer: Some(timer) })));
}

fn commit(window: &CalendarWindow, waiting: Nudging) {
    if let Some(timer) = waiting.timer {
        timer.remove();
    }
    // The ghost stays where the keys put the event until the change shows it there.
    if waiting.when == waiting.item.occurrence.occurrence.when {
        super::drag::clear_ghost(window);
    } else {
        super::drag::hold_ghost(window, Some(waiting.item.occurrence.event_id.clone()), &waiting.when);
        retime(window, &waiting.item, waiting.when, false);
    }
}

/// The keys on a grid with the focus: the arrows choose an empty time (Up and Down half an hour, Left and Right a
/// day; in Month a day or a week), Shift+Up and Shift+Down make it shorter or longer by 15 minutes, Return makes an
/// event over it. The time chosen that comes over an event stops on the event, which Return then opens ([`land`]); in
/// Month, Down from a day with events goes into them first ([`event_key`] goes on through them).
pub fn slot_key(window: &CalendarWindow, kind: AreaKind, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
    if state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK) {
        return glib::Propagation::Proceed;
    }
    let zone = window.zone_of();
    let period = window.period();
    let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
    let month = kind == AreaKind::Month;
    let (start, end) = window.slot().get().filter(|(start, _)| period.contains(editing::civil(*start).date())).unwrap_or_else(|| {
        let day = if period.contains(today(&zone)) { today(&zone) } else { period.first };
        if month { (start_of(day), start_of(day)) } else { editing::hour_at(start_of(day) + 9 * 60) }
    });
    if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
        let when = if month {
            let day = editing::civil(start).date();
            Ok(Times::AllDay { first: day, last: day })
        } else {
            editing::timed(start, end, &zone)
        };
        if let Ok(when) = when {
            new_event(window, when);
        }
        return glib::Propagation::Stop;
    }
    // Month: Down from a day with events goes into them, the first one; Up and Down on from there are the events'.
    if month && key == gdk::Key::Down && !shift && let Some(first) = day_events(window, editing::civil(start).date()).into_iter().next() {
        focus_event(window, &first);
        return glib::Propagation::Stop;
    }
    // Time grids: Up from the day's first time goes to the day's all-day events.
    if !month && key == gdk::Key::Up && !shift && start == start_of(editing::civil(start).date()) && let Some(first) = day_events(window, editing::civil(start).date()).into_iter().next() {
        focus_event(window, &first);
        return glib::Propagation::Stop;
    }
    let Some(moved) = stepped(key, shift, month, start, end) else { return glib::Propagation::Proceed };
    land(window, moved, month, shift);
    glib::Propagation::Stop
}

/// Where the arrows take a time chosen: Up and Down half an hour, Left and Right a day (in Month a week and a day),
/// Shift+Up and Shift+Down shorter and longer by 15 minutes; None for any other key.
fn stepped(key: gdk::Key, shift: bool, month: bool, start: Minutes, end: Minutes) -> Option<(Minutes, Minutes)> {
    let length = end - start;
    Some(match key {
        gdk::Key::Up if shift && !month => (start, (end - editing::SNAP).max(start + editing::SNAP)),
        gdk::Key::Down if shift && !month => (start, (end + editing::SNAP).min(start_of(editing::civil(start).date()) + MINUTES_PER_DAY)),
        gdk::Key::Up if month => (start - 7 * MINUTES_PER_DAY, end - 7 * MINUTES_PER_DAY),
        gdk::Key::Down if month => (start + 7 * MINUTES_PER_DAY, end + 7 * MINUTES_PER_DAY),
        gdk::Key::Up => {
            let day = start_of(editing::civil(start).date());
            let new_start = (start - 30).max(day);
            (new_start, new_start + length)
        }
        gdk::Key::Down => {
            let day = start_of(editing::civil(start).date());
            let new_start = (start + 30).min(day + MINUTES_PER_DAY - length.max(editing::SNAP));
            (new_start, new_start + length)
        }
        gdk::Key::Left => (start - MINUTES_PER_DAY, end - MINUTES_PER_DAY),
        gdk::Key::Right => (start + MINUTES_PER_DAY, end + MINUTES_PER_DAY),
        _ => return None,
    })
}

/// The time chosen is now `moved`: shown (and its period shown, if it left it), the grid has the focus; or, in a time
/// grid, if it begins over a timed event, the event has the focus instead (Return opens it, the arrows go on from it).
fn land(window: &CalendarWindow, moved: (Minutes, Minutes), month: bool, shift: bool) {
    let period = window.period();
    let date = editing::civil(moved.0).date();
    // Over an event of the period shown (one of another period has no button before it is drawn).
    let over = (!month && !shift && period.contains(date)).then(|| timed_at(window, moved.0)).flatten();
    window.set_slot(if over.is_some() { None } else { Some(moved) });
    if over.is_none() {
        window.select(None);
    }
    if !period.contains(date) {
        window.go_to_date(date);
    } else if let Some(view) = window.shown_view().as_ref() {
        view.reveal(moved.0, moved.1);
    }
    if let Some(item) = over {
        focus_event(window, &item);
        return;
    }
    // Coming from an event, the focus goes back to the grid.
    window.focus_grid_for_keys();
    let words = super::views::slot_words(moved, month);
    // GTK's announce crashes where no accessibility bus is, as under the tests' broadway display.
    #[cfg(not(test))]
    window.window().upcast_ref::<gtk::Widget>().announce(&words, gtk::AccessibleAnnouncementPriority::Medium);
    #[cfg(test)]
    let _ = words;
}

/// The occurrences that cover `day` in the all-day row (or, in Month, every one that touches it), in the order the
/// view lays them, each as its button.
fn day_events(window: &CalendarWindow, day: jiff::civil::Date) -> Vec<Item> {
    let (first, last) = (start_of(day), start_of(day) + MINUTES_PER_DAY);
    let month = window.period().view == View::Month;
    let mut found: Vec<Item> = window
        .items_snapshot()
        .into_iter()
        .filter(|item| {
            let laid = item.laid;
            let spans = if laid.all_day { laid.start < last && laid.end >= first } else { laid.start < last && laid.end.max(laid.start + 1) > first };
            spans && (month || laid.all_day || laid.all_part_day)
        })
        .collect();
    found.sort_by_key(|item| (!item.laid.all_day, item.laid.start));
    found
}

/// The timed occurrence that covers the minute `at`, if one does and it shows (the first by start).
fn timed_at(window: &CalendarWindow, at: Minutes) -> Option<Item> {
    window
        .items_snapshot()
        .into_iter()
        .filter(|item| !item.laid.all_day && !item.laid.all_part_day && item.laid.start <= at && at < item.laid.end.max(item.laid.start + 1))
        .min_by_key(|item| item.laid.start)
}

/// The focus back on the event `key` in the grid once a form or an alert over it has closed: the window draws the grid
/// again when editing stops, so the button is looked for after that, a few times, and left alone if the event is gone
/// (deleted) or the person has moved the focus themselves.
pub fn focus_back(window: &CalendarWindow, key: &str) {
    let (window, key, tries) = (window.clone(), key.to_owned(), Rc::new(Cell::new(0)));
    glib::timeout_add_local(Duration::from_millis(60), move || {
        tries.set(tries.get() + 1);
        if let Some(button) = window.inner_button(&key) {
            button.grab_focus();
            return glib::ControlFlow::Break;
        }
        if tries.get() >= 8 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

/// Gives `item`'s button the focus (it selects the event and shows it), and says what it is.
fn focus_event(window: &CalendarWindow, item: &Item) {
    let button = window.inner_button(&item.key());
    if let Some(button) = button {
        button.grab_focus();
    }
}

/// The arrows on an event with the focus (DESIGN.md, "Moving between the areas"): they go on over the grid as from an
/// empty time. Left and Right to the same time a day before or after, Up to half an hour before the event and Down to
/// its end (the grid, or the event that is over that time); in Month Up and Down go through the day's events, then
/// by the week. The arrows are no hidden key: they are the picking of this area, as in a list.
pub fn event_key(window: &CalendarWindow, item: &Item, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
    if state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK | gdk::ModifierType::SHIFT_MASK)
        || !matches!(key, gdk::Key::Up | gdk::Key::Down | gdk::Key::Left | gdk::Key::Right)
    {
        return glib::Propagation::Proceed;
    }
    let month = window.period().view == View::Month;
    let day = editing::civil(item.laid.start).date();
    let first = start_of(day);
    let all_day = item.laid.all_day || item.laid.all_part_day;
    if month || all_day {
        let events = day_events(window, day);
        let at = events.iter().position(|other| other.key() == item.key());
        match (key, at) {
            (gdk::Key::Down, Some(at)) if at + 1 < events.len() => focus_event(window, &events[at + 1]),
            (gdk::Key::Up, Some(at)) if at > 0 => focus_event(window, &events[at - 1]),
            // Past the day's last event: the same day the week after in Month; in a time grid, the day's time grid.
            (gdk::Key::Down, _) => {
                let (start, end) = if month { (first + 7 * MINUTES_PER_DAY, first + 7 * MINUTES_PER_DAY) } else { editing::hour_at(first + 9 * 60) };
                land(window, (start, end), month, false);
            }
            // Before the day's first event: the day itself, the first time of the day in a time grid.
            (gdk::Key::Up, _) => {
                if month {
                    land(window, (first, first), true, false);
                }
            }
            (gdk::Key::Left | gdk::Key::Right, _) => {
                let by = if key == gdk::Key::Left { -MINUTES_PER_DAY } else { MINUTES_PER_DAY };
                let (start, end) = if month { (first + by, first + by) } else { editing::hour_at(first + by + 9 * 60) };
                land(window, (start, end), month, false);
            }
            _ => {}
        }
        return glib::Propagation::Stop;
    }
    let length = (item.laid.end - item.laid.start).clamp(editing::SNAP, 60);
    let (start, end) = (item.laid.start, item.laid.start + length);
    let moved = match key {
        gdk::Key::Up => {
            let new_start = (start - 30).max(first);
            if new_start == start {
                return glib::Propagation::Stop;
            }
            (new_start, new_start + length)
        }
        gdk::Key::Down => {
            let new_start = item.laid.end.min(first + MINUTES_PER_DAY - length);
            (new_start, new_start + length)
        }
        _ => stepped(key, false, false, start, end).unwrap_or((start, end)),
    };
    land(window, moved, false, false);
    glib::Propagation::Stop
}

#[cfg(test)]
mod arrow_tests {
    use super::*;
    use gtk::gio;

    fn spin() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn event(id: &str, day: jiff::civil::Date, from: i8, to: i8) -> Item {
        let zone = jiff::tz::TimeZone::UTC;
        let when = Times::Timed { start: day.at(from, 0, 0, 0).to_zoned(zone.clone()).expect("start"), end: day.at(to, 0, 0, 0).to_zoned(zone.clone()).expect("end") };
        Item {
            user_id: "u".into(),
            calendar: cera_core::calendar::CalendarInfo {
                id: "c".into(),
                name: "Work".into(),
                color: "#273EB2".into(),
                kind: CalendarKind::Mine,
                email: "me@proton.me".into(),
                owner: "me@proton.me".into(),
                shown_at_proton: true,
                member_id: "m".into(),
                description: String::new(),
                writable: true,
                disabled: false,
            },
            whose: None,
            occurrence: cera_core::calendar::EventOccurrence {
                calendar_id: "c".into(),
                event_id: id.into(),
                summary: format!("Test {id}"),
                location: None,
                description: None,
                recurring: false,
                changed_occurrence: false,
                cancelled: false,
                occurrence: cera_calendar::recurrence::Occurrence { moment: cera_calendar::recurrence::Moment::Day(day), when: when.clone() },
                organizer: None,
                attendees: Vec::new(),
                invited: None,
                link: None,
                conference: false,
                waiting: false,
                sending: false,
                created: 0,
                refused: None,
                booked: None,
            },
            laid: event_of(&when, &zone),
        }
    }

    /// The alert's default is what it reads first (the narrowest change, or Send), All Events is the destructive one of
    /// a delete, and a delete that tells people leaves the default on Cancel (V7).
    #[test]
    fn an_alert_defaults_to_its_first_choice() {
        crate::gtk_test::run("an_alert_defaults_to_its_first_choice", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.alerts").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            window.present();
            spin();
            let asked = |question: Question| {
                ask(&window, Some(question), |_| {});
                spin();
                let dialog = window.window().visible_dialog().and_downcast::<adw::AlertDialog>().expect("the alert");
                window.window().visible_dialog().expect("shown").force_close();
                spin();
                dialog
            };
            let series = |heading: &str| Question {
                heading: heading.to_owned(),
                body: String::new(),
                answers: vec![(Occurrences::This, "Only This Event".to_owned()), (Occurrences::ThisAndFollowing, "All Future Events".to_owned()), (Occurrences::All, "All Events".to_owned())],
            };
            let delete = asked(series("Delete a Repeating Event?"));
            assert_eq!(delete.default_response().as_deref(), Some("0"), "Only This Event");
            assert_eq!(delete.response_appearance("2"), adw::ResponseAppearance::Destructive, "All Events is the red one");
            assert_eq!(delete.response_appearance("0"), adw::ResponseAppearance::Default);
            assert_eq!(delete.response_label("0").as_str(), "Only This Event");
            let change = asked(series("Change a Repeating Event?"));
            assert_eq!(change.default_response().as_deref(), Some("0"));
            assert_eq!(change.response_appearance("0"), adw::ResponseAppearance::Suggested);
            let send = asked(Question { heading: "Send Invitation to Jane Doe?".into(), body: String::new(), answers: vec![(Occurrences::All, "Send".to_owned())] });
            assert_eq!(send.default_response().as_deref(), Some("0"), "Send is what Return does");
            let notify = asked(Question { heading: "Delete and Notify 2 Invitees?".into(), body: String::new(), answers: vec![(Occurrences::All, "Delete and Notify".to_owned())] });
            assert_eq!(notify.default_response().as_deref(), Some("cancel"));
            window.window().destroy();
        });
    }

    /// The arrows go from an empty time onto an event and off it again, and Return (the button's own) opens it; an
    /// event is no Tab stop but a stop of the arrows.
    #[test]
    fn the_arrows_move_between_empty_times_and_events() {
        crate::gtk_test::run("the_arrows_move_between_empty_times_and_events", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.arrows").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            window.present();
            spin();
            window.show_day(window.period().first);
            let day = window.period().first;
            let next = day.tomorrow().expect("tomorrow");
            window.inner().items.replace(vec![event("a", day, 10, 11), event("b", next, 10, 11)]);
            // No spin from here: the window's own load (of no account) would replace the items with none.
            window.redraw();
            let focused = |window: &CalendarWindow| gtk::prelude::GtkWindowExt::focus(window.window());
            let button = |window: &CalendarWindow, id: &str| window.inner_button(&format!("u/c/{id}/{}", start_of(day) + 10 * 60 + if id == "b" { MINUTES_PER_DAY } else { 0 })).expect("the event's button");
            let none = gdk::ModifierType::empty();
            let (a, tenth) = (button(&window, "a"), start_of(day) + 10 * 60);
            // From 9:30 down: onto the event.
            window.set_slot(Some((tenth - 30, tenth)));
            assert_eq!(slot_key(&window, AreaKind::Time, gdk::Key::Down, none), glib::Propagation::Stop);
            assert_eq!(focused(&window), Some(a.clone()), "the time chosen came over the event, which has the focus");
            assert_eq!(window.slot().get(), None, "no empty time is chosen then");
            // Down from the event: the time at its end, on the grid.
            assert_eq!(event_key(&window, &window.item(&format!("u/c/a/{tenth}")).expect("item"), gdk::Key::Down, none), glib::Propagation::Stop);
            assert_eq!(window.slot().get().map(|(start, _)| start), Some(tenth + 60), "the time at its end");
            assert!(focused(&window).is_some_and(|focus| focus != a), "the grid has the focus again");
            // Up from there: onto the event again (half an hour before 11:00 is inside it).
            slot_key(&window, AreaKind::Time, gdk::Key::Up, none);
            assert_eq!(focused(&window), Some(a), "back on the event");
            // Right: the same time on the day after; in Day that is another period, so the time is chosen there, and the
            // grid has the focus.
            let item = window.item(&format!("u/c/a/{tenth}")).expect("item");
            event_key(&window, &item, gdk::Key::Right, none);
            assert!(window.period().contains(next), "the next day is shown");
            assert_eq!(window.slot().get().map(|(start, _)| start), Some(tenth + MINUTES_PER_DAY), "the same time the day after");
            // Other keys, and Shift or Ctrl with the arrows, are not the event's.
            assert_eq!(event_key(&window, &item, gdk::Key::Return, none), glib::Propagation::Proceed);
            assert_eq!(event_key(&window, &item, gdk::Key::Down, gdk::ModifierType::SHIFT_MASK), glib::Propagation::Proceed);
            window.window().destroy();
        });
    }

    /// An empty time chosen is let go once an event is selected, and one chosen in another period is not the time a new
    /// event begins at (A's defect 3, B's D7 and D16).
    #[test]
    fn a_time_chosen_does_not_outlive_the_selection_or_the_period() {
        crate::gtk_test::run("a_time_chosen_does_not_outlive_the_selection_or_the_period", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.stale.slot").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            window.present();
            spin();
            window.show_day(window.period().first);
            let day = window.period().first;
            let tenth = start_of(day) + 10 * 60;
            window.set_slot(Some((tenth - 30, tenth)));
            window.select(None);
            assert!(window.slot().get().is_some(), "no event selected: the time stays");
            window.select(Some("u/c/e/start".to_owned()));
            assert_eq!(window.slot().get(), None, "an event selected, the time chosen is let go (and its outline with it)");
            // A time of another week, left in the window, begins nothing: the card starts as with none chosen.
            window.set_slot(Some((tenth + 21 * 24 * 60, tenth + 21 * 24 * 60 + 30)));
            let chosen = chosen_time(&window);
            assert!(!matches!(&chosen, Some(cera_calendar::quick::Chosen::Slot { start, .. }) if start.date() != day), "not the other week's time: {chosen:?}");
            window.window().destroy();
        });
    }
}

#[cfg(test)]
mod meet_tests {
    use super::*;

    /// The popover hears once how its Add Proton Meet Link ended: the link where it was made, none where the change
    /// was dropped (cancelled, refused, unreadable), so it offers Add Proton Meet Link again and never waits forever.
    #[test]
    fn a_meet_link_change_ends_once_whichever_way() {
        let heard: Rc<RefCell<Vec<Option<String>>>> = Rc::default();
        let ending = |heard: &Rc<RefCell<Vec<Option<String>>>>| {
            let heard = Rc::clone(heard);
            Ending(Some(Box::new(move |conference: Option<cera_core::calendar::Conference>| heard.borrow_mut().push(conference.map(|made| made.id)))))
        };
        ending(&heard).made(Some(cera_core::calendar::Conference::proton_meet("ABC123", "secret", "")));
        assert_eq!(*heard.borrow(), [Some("ABC123".to_owned())], "made: the link, once");
        drop(ending(&heard));
        assert_eq!(heard.borrow().last(), Some(&None), "dropped unused: none");
        assert_eq!(heard.borrow().len(), 2, "each change heard of once");
    }
}
