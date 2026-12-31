//! A Proton Meet meeting over the wire (`crate::meeting`): its view, rows worded by the core from the state the
//! meeting's runner keeps, and the person's acts handed to it. Opening the view asks Proton nothing; opening a meeting
//! and joining it are the person's acts, done by the runner (`cera_meet`) on the meeting's own session.

use std::sync::Arc;

use cera_wire::frame::Frame;
use cera_wire::meeting::{MeetingAnswer, MeetingHead, MeetingNote, MeetingRequest, MeetingRow};
use cera_wire::messages::ViewId;
use cera_wire::views::{Rows, ViewChanges};
use tokio::sync::{mpsc, watch};

use super::Inner;
use crate::meet::Link;
use crate::meeting::{self, Act, words};

/// The rows of a meeting that is not open (never was, or was left and forgotten).
fn gone() -> Vec<MeetingRow> {
    vec![
        MeetingRow::Head(MeetingHead {
            title: words::TITLE.to_owned(),
            beta: crate::meet::words::BETA.to_owned(),
            status: words::ENDED.to_owned(),
            ..MeetingHead::default()
        }),
        MeetingRow::Note(MeetingNote { title: words::GONE.to_owned(), words: String::new(), close: words::CLOSE.to_owned() }),
    ]
}

/// Feeds the meeting `key` to one subscription, its chat's times in the person's clock.
pub(super) async fn subscribe(inner: Arc<Inner>, view: ViewId, key: String, out: mpsc::Sender<Frame>) {
    let clock = Arc::clone(&inner.serving.clock);
    let Some(current) = inner.serving.meetings.watch(&key) else {
        let (_kept, current) = watch::channel(());
        super::views::feed(view, current, |()| Some(gone()), Rows::Meeting, ViewChanges::Meeting, out).await;
        return;
    };
    let time = move |ms: u64| {
        let at = i64::try_from(ms).ok().and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok());
        at.map_or_else(String::new, |at| clock(&at.to_zoned(jiff::tz::TimeZone::system())))
    };
    super::views::feed(view, current, move |state| Some(meeting::rows(state, &time)), Rows::Meeting, ViewChanges::Meeting, out).await;
}

/// The account a meeting is opened with: the one asked for if it is open, else the first open account.
fn account(inner: &Inner, asked: Option<&str>) -> Option<String> {
    let served = inner.accounts.borrow();
    let open = served.iter().filter(|served| served.open.is_some());
    match asked {
        Some(asked) => open.into_iter().find(|served| served.account.user_id == asked).map(|served| served.account.user_id.clone()),
        None => open.into_iter().next().map(|served| served.account.user_id.clone()),
    }
}

/// Answers an app's request of a meeting.
pub(super) fn answer(inner: &Inner, request: MeetingRequest) -> MeetingAnswer {
    let meetings = &inner.serving.meetings;
    let refused = |words: &str| MeetingAnswer::Refused { words: words.to_owned() };
    let act = |key: &str, act: Act| if meetings.act(key, act) { MeetingAnswer::Done } else { refused(words::GONE) };
    match request {
        MeetingRequest::Open { account: asked, href } => {
            let Some(link) = Link::read(&href).filter(|link| link.name().is_some()) else { return refused(words::NOT_A_MEETING) };
            let Some(account) = account(inner, asked.as_deref()) else { return refused(words::NO_ACCOUNT) };
            match meetings.open(&account, link) {
                Ok(meeting) => MeetingAnswer::Opened { meeting },
                Err(why) => refused(why.words()),
            }
        }
        MeetingRequest::Join { meeting, name, microphone, camera } => act(&meeting, Act::Join { name, microphone, camera }),
        MeetingRequest::Admit { meeting, request } => act(&meeting, Act::Admit(request)),
        MeetingRequest::Deny { meeting, request } => act(&meeting, Act::Deny(request)),
        MeetingRequest::Say { meeting, text } => act(&meeting, Act::Say(text)),
        MeetingRequest::Mute { meeting, device, muted } => act(&meeting, Act::Mute { device, muted }),
        MeetingRequest::Leave { meeting } => act(&meeting, Act::Leave),
    }
}
