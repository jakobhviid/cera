//! Answering invitations and finding their mail, from wherever an invitation shows (DESIGN.md, "Invitations"): the
//! event's popover, its "›" list in Go To, the Invitations row and the card in a message. Each answer goes through the
//! core (`OpenAccount::answer_event`, which asks nothing of Proton for an answer given already), one at a time after
//! the window's other changes, and is said in a toast in the window in use.

use std::sync::Arc;

use cera_core::calendar::{Answered, CalendarInfo};
use cera_core::core::OpenAccount;
use cera_core::invitations::Answer;

use super::edit;
use crate::tasks;

/// The three answers, in the order every place shows them, with the words their buttons and rows say.
pub const ANSWERS: [(Answer, &str); 3] = [(Answer::Yes, "Accept"), (Answer::Maybe, "Maybe"), (Answer::No, "Decline")];

/// What a toast says once Proton has the answer.
fn answered_words(answer: Answer, title: &str) -> String {
    match answer {
        Answer::Yes => format!("Accepted “{title}”"),
        Answer::Maybe => format!("Answered Maybe to “{title}”"),
        Answer::No => format!("Declined “{title}”"),
    }
}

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

/// Runs `job` after the calendar's other changes, one at a time (`edit::queued`), as every answer from the Calendar
/// window goes: `job` is given `done`, to call once its change is written, whatever came of it. The card in a message
/// answers through it, so an answer there never crosses an edit of the same event on its way to Proton.
pub fn in_turn(job: impl FnOnce(Box<dyn FnOnce()>) + 'static) {
    edit::queued(move || job(Box::new(edit::next)));
}

/// Answers the invitation `event_id` in `calendar` (of `open`) as `answer`, after the changes before it; `then` hears
/// whether Proton has it. The answer shows at once, marked as on its way, from the core's store
/// (`OpenAccount::answer_event`).
pub fn answer(open: Arc<OpenAccount>, calendar: CalendarInfo, event_id: String, title: String, answer: Answer, then: impl FnOnce(bool) + 'static) {
    answer_telling(open, calendar, event_id, (title, None), answer, then);
}

/// The organiser of `item`'s event, as its lines name them, whom an answer is mailed to.
pub fn organiser_of(item: &super::Item) -> Option<String> {
    item.occurrence.organizer.as_ref().map(|person| super::popover::shown_name(&item.user_id, person))
}

/// [`answer`], its toast naming the organiser told (`organiser`, where the window knows them): "Accepted “Design
/// sync”. Jane Doe was told".
pub fn answer_telling(
    open: Arc<OpenAccount>,
    calendar: CalendarInfo,
    event_id: String,
    (title, organiser): (String, Option<String>),
    answer: Answer,
    then: impl FnOnce(bool) + 'static,
) {
    edit::queued(move || {
        tasks::run(async move { open.answer_event(&calendar, &event_id, answer).await }, move |done| {
            let ok = match done {
                Ok(Answered::Sent) => {
                    let told = organiser.map(|name| vec![name]).unwrap_or_default();
                    let words = cera_core::calendar::told_words(&told, false);
                    toast(&cera_core::calendar::said_told(&answered_words(answer, &title), words.as_deref()));
                    true
                }
                Ok(Answered::Already) => {
                    toast(&format!("“{title}”: {} already", answer_words(Some(answer)).to_lowercase()));
                    true
                }
                Err(problem) => {
                    toast(&format!("“{title}” is as it was: the answer was not sent ({problem})"));
                    false
                }
            };
            // An answer sent reads the event again into the store, which the window's watch reads; refused, it reads.
            if !ok && let Some(window) = super::open_window() {
                window.read();
            }
            then(ok);
            edit::next();
        });
    });
}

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
