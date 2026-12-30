//! Answering invitations and finding their mail, from wherever an invitation shows (DESIGN.md, "Invitations"): the
//! event's popover, its "›" list in Go To, the Invitations row, a notification and the card in a message. Each answer
//! shows at once and waits the account's Undo Send delay before it goes through the core (`OpenAccount::hold`, then
//! `answer_event`, which asks nothing of Proton for an answer given already), said in a toast in the window in use
//! that names the organiser told, with Undo (DESIGN.md, "Telling people, with Undo").

use std::sync::Arc;

use cera_core::calendar::{Answered, CalendarInfo, Shown, Telling};
use cera_core::core::OpenAccount;
use cera_core::invitations::Answer;

use crate::tasks;

/// The three answers, in the order every place shows them, with the words their buttons and rows say.
pub const ANSWERS: [(Answer, &str); 3] = [(Answer::Yes, "Accept"), (Answer::Maybe, "Maybe"), (Answer::No, "Decline")];

/// The person's answer in a few words, as a popover or a token says it.
pub fn answer_words(answer: Option<Answer>) -> &'static str {
    match answer {
        Some(Answer::Yes) => "Going",
        Some(Answer::Maybe) => "Maybe going",
        Some(Answer::No) => "Not going",
        None => "Not answered yet",
    }
}

/// Says `text` in the window in use (`crate::application::toast_in_front`).
pub fn toast(text: &str) {
    crate::application::toast_in_front(text);
}

/// Answers the invitation `event_id` in `calendar` (of `open`) as `answer`, its toast naming the organiser, whom the
/// core finds in the store ([`answer_telling`]); from Go To and a notification, which know only the event.
pub fn answer(open: Arc<OpenAccount>, calendar: CalendarInfo, event_id: String, title: String, answer: Answer, then: impl FnOnce(bool) + 'static) {
    let (reading, calendar_read, event) = (Arc::clone(&open), calendar.clone(), event_id.clone());
    tasks::run(async move { reading.invitation_organiser(&calendar_read, &event).await }, move |organiser| {
        let organiser = organiser.map(|person| crate::card_names::get().name(Some(&open.user_id), person.name.as_deref().unwrap_or_default(), &person.email)).filter(|name| !name.trim().is_empty());
        answer_telling(open, calendar, event_id, (title, organiser), answer, then);
    });
}

/// The organiser of `item`'s event, as its lines name them, whom an answer is mailed to.
pub fn organiser_of(item: &super::Item) -> Option<String> {
    item.occurrence.organizer.as_ref().map(|person| super::popover::shown_name(&item.user_id, person))
}

/// Answers the invitation as `answer`, shown at once and waiting the account's Undo Send delay before it goes
/// (DESIGN.md, "Telling people, with Undo"): the toast names the organiser told (`organiser`, where known) and the
/// wait, with Undo, which takes the answer back and sends nothing ("Accepted “Design sync”. Jane Doe is told in
/// 10 s"). Proton refusing it once the wait is over says why, with Try Again. `then` hears whether Proton has it (false
/// for one taken back).
pub fn answer_telling(
    open: Arc<OpenAccount>,
    calendar: CalendarInfo,
    event_id: String,
    (title, organiser): (String, Option<String>),
    answer: Answer,
    then: impl FnOnce(bool) + 'static,
) {
    answer_held(open, calendar, event_id, (title, organiser), answer, None, Box::new(then));
}

/// [`answer_telling`] with a note to every participant (Reply with a Note, `invitee`): the note waits with the
/// answer and goes with it, in the same request (`OpenAccount::answer_event_noted`); Undo takes both back.
pub fn answer_telling_noted(open: Arc<OpenAccount>, calendar: CalendarInfo, event_id: String, (title, organiser): (String, Option<String>), answer: Answer, note: String) {
    answer_held(open, calendar, event_id, (title, organiser), answer, Some(note), Box::new(|_| {}));
}

/// [`answer_telling`], not generic, so its Try Again can answer again.
fn answer_held(
    open: Arc<OpenAccount>,
    calendar: CalendarInfo,
    event_id: String,
    (title, organiser): (String, Option<String>),
    answer: Answer,
    note: Option<String>,
    then: Box<dyn FnOnce(bool)>,
) {
    let shown = Shown::Answered { calendar_id: calendar.id.clone(), event_id: event_id.clone(), answer };
    let holding = Arc::clone(&open);
    tasks::run(async move { holding.hold(shown).await }, move |hold| {
        let hold = match hold {
            Ok(hold) => hold,
            Err(problem) => {
                toast(&cera_core::calendar::not_sent(&title, &problem));
                then(false);
                return;
            }
        };
        let told: Vec<String> = organiser.clone().into_iter().collect();
        let answered = cera_core::calendar::answered_words(answer, &title);
        let answered = if note.is_some() { cera_calendar::invitee::with_note(&answered) } else { answered };
        let said = cera_core::calendar::said_told(&answered, cera_core::calendar::told_in(&told, hold.seconds).as_deref());
        // In front at once, never queued behind another toast while its wait runs out unseen.
        let undo = adw::Toast::builder().title(&said).button_label("Undo").timeout(hold.seconds).priority(adw::ToastPriority::High).build();
        {
            let (open, title) = (Arc::clone(&open), title.clone());
            undo.connect_button_clicked(move |_| {
                if open.undo_hold(hold.id) {
                    toast(&cera_core::calendar::answer_taken_back(&title));
                }
            });
        }
        crate::application::toast_in_front_with(undo.clone());
        let sending = Arc::clone(&open);
        let (calendar_sent, event_sent, note_sent) = (calendar.clone(), event_id.clone(), note.clone());
        tasks::run(
            async move { sending.after_hold(hold, async { sending.answer_event_noted(&calendar_sent, &event_sent, answer, note_sent).await }).await },
            move |ended| {
                // Gone or taken back: its "told in 10 s" no longer holds.
                undo.dismiss();
                let ok = match ended {
                    Ok(Telling::Sent(Answered::Sent | Answered::Already)) => true,
                    Ok(Telling::Undone | Telling::Replaced) => false,
                    Err(problem) => {
                        let again = adw::Toast::builder().title(cera_core::calendar::not_sent(&title, &problem)).button_label("Try Again").build();
                        again.connect_button_clicked(move |_| answer_held(Arc::clone(&open), calendar.clone(), event_id.clone(), (title.clone(), organiser.clone()), answer, note.clone(), Box::new(|_| {})));
                        crate::application::toast_in_front_with(again);
                        if let Some(window) = super::open_window() {
                            window.read();
                        }
                        false
                    }
                };
                then(ok);
            },
        );
    });
}

/// Quitting: every change waiting to tell people goes first, each account's at once, for at most a few seconds.
pub fn send_held_before_quit() {
    let accounts = crate::card_names::accounts();
    if !accounts.iter().any(|open| open.holds_waiting()) {
        return;
    }
    tasks::runtime().block_on(async move {
        let all = accounts.iter().map(|open| open.send_held_before_quit(QUIT_WAIT));
        futures::future::join_all(all).await;
    });
}

/// How long a quit waits at most for the changes waiting to tell people to go.
const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Show Invitation in Mail: the message the invitation came in, found in the account's mail on this computer, opened
/// in the Mail window; said in a toast when none is kept.
pub fn show_in_mail(open: Arc<OpenAccount>, user_id: String, calendar_id: String, event_id: String, organizer: Option<String>) {
    // From Go To from anywhere, in a viewer of its own (`cera_core::one_list::needs`).
    let alone = crate::goto::acting_alone();
    tasks::run(
        async move { open.invitation_message(&calendar_id, &event_id, organizer.as_deref()).await },
        move |found| match found {
            Ok(Some(row)) if alone => crate::application::with_mail_for(cera_core::one_list::Needs::Viewer, move |mail| {
                if !mail.view_message(&user_id, row) {
                    toast("The Mail window could not show the invitation");
                }
            }),
            // Once the Mail window shows its places, opening it first if need be: shown before, its first list would
            // replace the message.
            Ok(Some(row)) => crate::application::in_mail(move |mail| {
                if !mail.show_message(&user_id, row) {
                    toast("The Mail window could not show the invitation");
                }
            }),
            Ok(None) => toast("The invitation’s message is not in this account’s mail"),
            Err(problem) => toast(&format!("The invitation’s message could not be found: {problem}")),
        },
    );
}
