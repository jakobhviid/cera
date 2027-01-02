//! A Proton Meet meeting over the wire (`crate::meeting`): its view, rows worded by the core from the state the
//! meeting's runner keeps, and the person's acts handed to it. Opening the view asks Proton nothing; opening a meeting
//! and joining it are the person's acts, done by the runner (`cera_meet`) on the meeting's own session.

use std::sync::Arc;

use cera_wire::frame::Frame;
use cera_wire::meeting::{MeetingAnswer, MeetingHead, MeetingNote, MeetingRequest, MeetingRow};
use cera_wire::messages::{FromCore, ViewId};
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

/// Hands the pictures of the meeting `key` to one app while it wants them (`ToCore::Pictures`), each tile's latest:
/// at most two waiting in the app's queue, a picture not yet sent replaced by the next (the wire's rule 3). Asks Proton
/// nothing.
pub(super) async fn pictures(inner: Arc<Inner>, key: String, out: mpsc::Sender<Frame>) {
    let mut following = inner.serving.meetings.pictures().follow();
    loop {
        // The app is behind: the next look takes the latest of each tile, never a backlog.
        while out.capacity() + 2 < out.max_capacity() {
            if out.is_closed() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        for (tile, picture) in following.next().await {
            let (width, height, tail) = picture.map_or((0, 0, Vec::new()), |picture| (picture.width, picture.height, picture.nv12.to_vec()));
            let Ok(mut frame) = Frame::of(&FromCore::Picture { meeting: key.clone(), tile, width, height }) else { continue };
            frame.tail = tail;
            if out.send(frame).await.is_err() {
                return;
            }
        }
    }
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
        MeetingRequest::Devices { meeting, kind, found } => act(&meeting, Act::Devices { kind, found }),
        MeetingRequest::Choose { meeting, kind, id } => act(&meeting, Act::Choose { kind, id }),
        MeetingRequest::Trouble { meeting, kind, trouble } => act(&meeting, Act::Trouble { kind, trouble }),
        MeetingRequest::Share { meeting, sharing } => act(&meeting, Act::Share(sharing)),
        MeetingRequest::Shared { meeting, report } => act(&meeting, Act::Shared(report)),
        MeetingRequest::Leave { meeting } => act(&meeting, Act::Leave),
    }
}
