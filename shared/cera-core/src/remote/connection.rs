//! One app's connection: its hello answered, then its frames read in turn while what the core sends goes out through
//! one queue of [`super::QUEUE`] frames. Closing it closes its views; nothing it asked is done again.

use std::collections::HashMap;
use std::os::fd::AsRawFd as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use cera_wire::frame::{self, Frame, FrameError};
use cera_wire::hello::{self, Hello, Refusal};
use cera_wire::messages::{FromCore, ToCore};
use tokio::net::UnixStream;
use tokio::sync::mpsc;

use super::{Identity, Inner, PeerCheck};

/// Whether the peer at `stream` passes the platform's check of its code; one that does not is closed unanswered.
pub(crate) async fn passes(stream: &UnixStream, peer: Arc<dyn PeerCheck>) -> bool {
    let socket = stream.as_raw_fd();
    // The stream is held open by the caller through the check.
    match tokio::task::spawn_blocking(move || peer.check(socket)).await {
        Ok(Ok(who)) => {
            tracing::debug!(%who, "a peer passed the check of its code");
            true
        }
        Ok(Err(why)) => {
            tracing::warn!(%why, "a peer did not pass the check of its code, and was closed unanswered");
            false
        }
        Err(error) => {
            tracing::warn!(%error, "the check of a peer's code did not end, and the peer was closed");
            false
        }
    }
}

/// The core's answer to `hello`: the same build of the same tree is welcome; another tree is named by its place, and
/// another build told that Cera was updated.
pub(super) fn answer(hello: &Hello, identity: &Identity) -> hello::Answer {
    let refused = |why, words: String| hello::Answer::Refused {
        why,
        words,
        protocol: cera_wire::PROTOCOL,
        build: identity.build.clone(),
        tree: identity.tree.clone(),
    };
    if let (Some(theirs), Some(ours)) = (&hello.tree, &identity.tree)
        && theirs != ours
    {
        let path = std::path::Path::new(ours);
        let place = path.parent().and_then(|folder| folder.file_name()).map_or_else(|| ours.clone(), |name| name.to_string_lossy().into_owned());
        return refused(Refusal::OtherTree, format!("Another copy of Cera is running from {place}. Quit Cera there first."));
    }
    if hello.protocol != cera_wire::PROTOCOL || hello.build != identity.build {
        return refused(Refusal::OtherBuild, "Cera was updated; this app restarts.".to_owned());
    }
    hello::Answer::Welcome { protocol: cera_wire::PROTOCOL, build: identity.build.clone() }
}

pub(super) async fn serve(stream: UnixStream, inner: Arc<Inner>) {
    let (mut reading, mut writing) = stream.into_split();
    let hello: Hello = match frame::read(&mut reading).await.and_then(|frame| frame.message()) {
        Ok(hello) => hello,
        Err(error) => {
            tracing::warn!(%error, "an app's first frame was not a hello: closed");
            return;
        }
    };
    let answered = answer(&hello, &inner.serving.identity);
    let welcome = matches!(answered, hello::Answer::Welcome { .. });
    let Ok(frame) = Frame::of(&answered) else { return };
    if !welcome {
        let _ = frame::write(&mut writing, &frame).await;
        tracing::info!(app = ?hello.app, "an app of another build or tree was refused");
        return;
    }

    let connection = inner.next.fetch_add(1, Ordering::SeqCst);
    let (out, mut queued) = mpsc::channel::<Frame>(super::QUEUE);
    // The welcome is the writer's first frame, and the app is among the routes before it is sent: what is said to
    // every app (a stop of the guard) reaches one that has just been welcomed, never only those before it.
    let _ = out.try_send(frame);
    let routes = inner.arrived(connection, hello.app, &out);
    let writer = tokio::spawn(async move {
        while let Some(frame) = queued.recv().await {
            if frame::write(&mut writing, &frame).await.is_err() {
                break;
            }
        }
    });
    let mut open = Open::new(Arc::clone(&inner), connection, hello.app, writer.abort_handle());
    // Go To's asks, answered in the order they come on a task of their own, so the app's other frames go on meanwhile.
    let (go_to, going) = mpsc::unbounded_channel();
    open.go_to = Some(tokio::spawn(super::goto::session(Arc::clone(&inner), hello.app, Arc::clone(&open.lists), going, out.clone())).abort_handle());
    // Each search field's the same way, on a task of its own begun with its first ask: its suggestions grow from the
    // background while the app types on. One field per window (`ToCore::Find`'s `field`).
    let mut find: HashMap<u64, mpsc::UnboundedSender<(u64, cera_wire::messages::Find)>> = HashMap::new();
    if let Some(page) = inner.serving.page.clone()
        && let Ok(frame) = Frame::of(&FromCore::Holding { page })
    {
        let _ = out.send(frame).await;
    }
    for (route, needs) in routes {
        if let Ok(frame) = Frame::of(&FromCore::Routed { route, needs }) {
            let _ = out.send(frame).await;
        }
    }
    // A Mail app is told what is on its way as it connects, for its sidebar's foot; with nothing, nothing.
    let flights = inner.flying.rows();
    if hello.app == cera_wire::hello::App::Mail
        && !flights.is_empty()
        && let Ok(frame) = Frame::of(&FromCore::Flights { flights })
    {
        let _ = out.send(frame).await;
    }

    loop {
        let mut frame = match frame::read(&mut reading).await {
            Ok(frame) => frame,
            Err(FrameError::Ended) => break,
            Err(error) => {
                tracing::warn!(%error, "an app's frame could not be read: closed");
                break;
            }
        };
        let message = match frame.message::<ToCore>() {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!(%error, "an app's frame could not be read: closed");
                break;
            }
        };
        match message {
            ToCore::Open { view, what } => {
                // A mailbox is kept here too, for the person's scrolling, selection and the row after a move.
                let (mailbox, listed) = match &what {
                    cera_wire::views::View::Mailbox { place } => (Some(inner.mailboxes.open(&inner, place)), Some(place.clone())),
                    // A search's results, kept the same way: Go To and the commands act on its rows.
                    cera_wire::views::View::MailSearch { query, scope } => {
                        (Some(super::search::open_list(&inner, query, scope.as_deref())), Some(super::search::LISTED.to_owned()))
                    }
                    _ => (None, None),
                };
                // A conversation too, for what the app asks of its messages and which of them show.
                let conversation = match &what {
                    cera_wire::views::View::Conversation { key, whole } => Some(inner.conversations.open(&inner, key, *whole)),
                    _ => None,
                };
                let task = match (&mailbox, &conversation) {
                    (Some(mailbox), _) => tokio::spawn(super::views::subscribe_mailbox(Arc::clone(&inner), view, Arc::clone(mailbox), out.clone())),
                    (None, Some(conversation)) => {
                        tokio::spawn(super::views::subscribe_conversation(Arc::clone(&inner), view, Arc::clone(conversation), out.clone()))
                    }
                    (None, None) => tokio::spawn(super::views::subscribe(Arc::clone(&inner), view, what, hello.app, out.clone())),
                };
                if let Some(old) = open.views.insert(view, task.abort_handle()) {
                    old.abort();
                }
                open.reads.closed(view);
                {
                    let mut lists = open.lists();
                    lists.selections.remove(&view);
                    match (mailbox, listed) {
                        (Some(mailbox), Some(place)) => {
                            lists.mailboxes.insert(view, mailbox);
                            lists.places.insert(view, place);
                        }
                        _ => {
                            lists.mailboxes.remove(&view);
                            lists.places.remove(&view);
                        }
                    }
                }
                match conversation {
                    Some(conversation) => open.conversations.insert(view, conversation),
                    None => open.conversations.remove(&view),
                };
            }
            ToCore::Close { view } => {
                if let Some(task) = open.views.remove(&view) {
                    task.abort();
                }
                {
                    let mut lists = open.lists();
                    lists.mailboxes.remove(&view);
                    lists.places.remove(&view);
                    lists.selections.remove(&view);
                }
                open.conversations.remove(&view);
                open.reads.closed(view);
            }
            ToCore::More { view } => {
                let mailbox = open.lists().mailboxes.get(&view).map(Arc::clone);
                if let Some(mailbox) = mailbox {
                    mailbox.more();
                }
            }
            ToCore::Windows { windows } => {
                use cera_wire::messages::Windows as Said;
                let windows = match windows {
                    Said::InUse => crate::calendar::Windows::InUse,
                    Said::Behind => crate::calendar::Windows::Behind,
                    Said::Closed => crate::calendar::Windows::Closed,
                };
                inner.windows_of(open.connection, Some(windows), true);
            }
            ToCore::Select { view, rows } => {
                let can_undo = inner.undos.lock().unwrap_or_else(std::sync::PoisonError::into_inner).has();
                // A conversation's own window (a viewer) has no list: what its one message can have done to it, read
                // from the conversation as the store last gave it (`conversation::viewer_selection`).
                let viewed = open.conversations.get(&view).map(|conversation| Arc::clone(&conversation.current.borrow()));
                let selection = if let Some(state) = viewed {
                    super::conversation::viewer_selection(&state, can_undo)
                } else {
                    let Some(state) = open.lists().state(view) else { continue };
                    let favorites = super::goto::favorites_listed(&inner).await;
                    let selection = super::mailbox::selection(&state, &rows, can_undo, favorites);
                    open.lists().selections.insert(view, rows);
                    selection
                };
                if let Ok(frame) = Frame::of(&FromCore::Selected { view, selection }) {
                    let _ = out.send(frame).await;
                }
            }
            ToCore::Command { ask, command } => {
                // The command's name alone: what it is for is the person's.
                tracing::debug!(name = command.name, "an app's command");
                // A change of the list's filter or order, or a step to another row: the list's own, by its view.
                if let Some(view) = command.view
                    && command.rows.is_empty()
                    && (crate::list_views::SHAPE_COMMANDS.contains(&command.name.as_str()) || super::mailbox::step_of(&command.name).is_some())
                {
                    let (mailbox, step) = {
                        let lists = open.lists();
                        let step = super::mailbox::step_of(&command.name).and_then(|(forward, unread)| lists.step(view, forward, unread));
                        (lists.mailboxes.get(&view).map(Arc::clone), step)
                    };
                    if let Some(mailbox) = &mailbox
                        && super::mailbox::step_of(&command.name).is_none()
                    {
                        mailbox.reshape(&command.name, command.to.clone());
                    }
                    if let Some(frame) = step {
                        let _ = out.send(frame).await;
                    }
                    let outcome = if mailbox.is_some() {
                        cera_wire::messages::Outcome::Done { changed: Vec::new() }
                    } else {
                        cera_wire::messages::Outcome::Refused { words: "That list is not open.".to_owned() }
                    };
                    if let Ok(frame) = Frame::of(&FromCore::Answer { ask, outcome }) {
                        let _ = out.send(frame).await;
                    }
                    continue;
                }
                // Selected rows leaving the list by this act: the row after them is selected first, as GNOME's list
                // does before the move is made.
                let follows = super::mailbox::MOVES.contains(&command.name.as_str())
                    || match crate::favorites::move_number_of(&command.name) {
                        Some(number) if !command.rows.is_empty() => super::goto::favorite_takes_rows_out(&inner, number).await,
                        _ => false,
                    };
                let follow = match command.view {
                    Some(view) if follows => open.lists().follow(&inner, view, &command.rows),
                    _ => None,
                };
                if let Some(frame) = follow {
                    let _ = out.send(frame).await;
                }
                // Its own task, so a command on its way when the app goes is done, its answer going nowhere, and
                // never done again (rule 7).
                tokio::spawn(command_run(Arc::clone(&inner), ask, command, hello.app, out.clone()));
            }
            ToCore::Change { ask, change } => {
                // The setting's name alone: its value may be a person's (an account's name).
                tracing::debug!(setting = change.setting, "an app's change");
                tokio::spawn(change_run(Arc::clone(&inner), ask, change, out.clone()));
            }
            ToCore::Route { to, route, needs } => inner.route_needing(to, route, needs),
            ToCore::SignIn { ask } => {
                // Its own task: the wait is minutes long, and the app's other frames go on meanwhile.
                tokio::spawn(super::sign_in::run(Arc::clone(&inner), connection, ask, out.clone()));
            }
            ToCore::CancelSignIn { ask } => super::sign_in::cancel(&inner, connection, Some(ask)),
            ToCore::Shown { ask, windows } => inner.looks.answered(connection, ask, super::looks::Looked::Windows(windows)),
            ToCore::Drawn { ask, drawn } => {
                inner.looks.answered(connection, ask, super::looks::Looked::Drawn(drawn, std::mem::take(&mut frame.tail)));
            }
            ToCore::Contacts { ask, request } => {
                // The request's kind alone: what it changes is the person's.
                tracing::debug!("an app's change of contacts");
                // A file's bytes (an import's, a key's) are the frame's tail.
                tokio::spawn(contacts_run(Arc::clone(&inner), ask, request, std::mem::take(&mut frame.tail), out.clone()));
            }
            ToCore::Calendar { ask, request } => {
                // The request's kind alone: what it changes is the person's.
                tracing::debug!("an app's change of events");
                let (inner, out) = (Arc::clone(&inner), out.clone());
                // A file's bytes (an import's) are the frame's tail, and an export's file the answer's.
                let tail = std::mem::take(&mut frame.tail);
                tokio::spawn(async move {
                    // Each on the heap: the two together are a large future for a debug build's worker stack.
                    let (answer, tail) = if super::calendar_sheet::is_sheets(&request) {
                        Box::pin(super::calendar_sheet::answer(&inner, request, tail)).await
                    } else {
                        (Box::pin(super::calendar_edit::run(&inner, request)).await, Vec::new())
                    };
                    if let Ok(frame) = Frame::with_tail(&FromCore::Calendar { ask, answer }, tail) {
                        let _ = out.send(frame).await;
                    }
                });
            }
            ToCore::Reading { ask, request } => {
                let Some(conversation) = open.conversations.get(&request.view()).map(Arc::clone) else {
                    let answer = cera_wire::messages::ReadingAnswer::Refused { words: "This conversation is not open.".to_owned(), retry: false };
                    if let Ok(frame) = Frame::of(&FromCore::Reading { ask, answer }) {
                        let _ = out.send(frame).await;
                    }
                    continue;
                };
                // Its own task: a body waits its turn, four at once, and the app's other frames go on meanwhile.
                let (inner, out) = (Arc::clone(&inner), out.clone());
                tokio::spawn(async move {
                    let (answer, tail) = super::conversation::answer(&inner, &conversation, request).await;
                    if let Ok(frame) = Frame::with_tail(&FromCore::Reading { ask, answer }, tail) {
                        let _ = out.send(frame).await;
                    }
                });
            }
            ToCore::Showing { view, message, shown } => {
                let Some(conversation) = open.conversations.get(&view) else { continue };
                let state = Arc::clone(&conversation.current.borrow());
                let delay = super::settings::preferences(&inner).mark_read.delay();
                open.reads.showing(view, &state, message, shown, delay);
            }
            ToCore::Link { ask, account, href } => {
                let opening = super::meet::link(&inner, account.as_deref(), &href);
                if let Ok(frame) = Frame::of(&FromCore::Link { ask, opening }) {
                    let _ = out.send(frame).await;
                }
            }
            ToCore::Meeting { ask, request } => {
                let answer = super::meeting::answer(&inner, request);
                // A meeting this app opened is left when the app goes away (`Drop for Open`).
                if let cera_wire::meeting::MeetingAnswer::Opened { meeting } = &answer
                    && !open.meetings.contains(meeting)
                {
                    open.meetings.push(meeting.clone());
                }
                if let Ok(frame) = Frame::of(&FromCore::Meeting { ask, answer }) {
                    let _ = out.send(frame).await;
                }
            }
            ToCore::Pictures { meeting, on } => {
                if let Some(old) = open.pictures.remove(&meeting) {
                    old.abort();
                }
                if on {
                    let task = tokio::spawn(super::meeting::pictures(Arc::clone(&inner), meeting.clone(), out.clone()));
                    open.pictures.insert(meeting, task.abort_handle());
                }
            }
            ToCore::Front { conversation } => inner.in_front(connection, conversation.as_deref()),
            ToCore::Editing { editing } => inner.editing_of(connection, editing),
            ToCore::GoTo { ask, go } => {
                let _ = go_to.send((ask, go));
            }
            ToCore::Find { ask, field, find: asked } => {
                let session = find.entry(field).or_insert_with(|| {
                    let (session, finding) = mpsc::unbounded_channel();
                    open.find.push(tokio::spawn(super::search::session(Arc::clone(&inner), field, finding, out.clone())).abort_handle());
                    session
                });
                let _ = session.send((ask, asked));
            }
            ToCore::Composer { ask, request } => {
                // The request's kind alone: what is written is the person's.
                tracing::debug!("an app's composer asked");
                let (inner, sessions, out) = (Arc::clone(&inner), Arc::clone(&open.composers), out.clone());
                let tail = std::mem::take(&mut frame.tail);
                tokio::spawn(async move {
                    let (answer, tail) = super::composer::answer(&inner, &sessions, &out, request, tail).await;
                    if let Ok(frame) = Frame::with_tail(&FromCore::Composer { ask, answer }, tail) {
                        let _ = out.send(frame).await;
                    }
                });
            }
            ToCore::ComposerTyped { composer } => open.composers.typed(composer),
            ToCore::Place { ask, request } => {
                // The request's kind alone: a row's name and a colour are the person's.
                tracing::debug!("an app's sidebar row");
                tokio::spawn(place_run(Arc::clone(&inner), ask, request, out.clone()));
            }
            ToCore::Kept { request } => super::kept::keep(&inner, request),
            ToCore::Restore { ask } => {
                let (inner, out, app) = (Arc::clone(&inner), out.clone(), hello.app);
                tokio::spawn(async move {
                    let routes = super::kept::restore(&inner, app).await;
                    if let Ok(frame) = Frame::of(&FromCore::Restored { ask, routes }) {
                        let _ = out.send(frame).await;
                    }
                });
            }
            ToCore::Drag { ask, request } => {
                // The request's kind alone: what is dragged is the person's.
                tracing::debug!("an app's drag");
                let (inner, out) = (Arc::clone(&inner), out.clone());
                tokio::spawn(async move {
                    let (answer, tail, waiting) = Box::pin(super::drag::answer(&inner, request)).await;
                    if let Ok(frame) = Frame::with_tail(&FromCore::Drag { ask, answer }, tail) {
                        let _ = out.send(frame).await;
                    }
                    hear(ask, waiting, &out).await;
                });
            }
        }
    }
    // Its views close with it (`Open`'s drop).
    drop(out);
    drop(open);
}

/// A connection taken in: whenever it ends, by the app or by the service stopping, its views close, its writer stops
/// and it leaves the routes.
struct Open {
    inner: Arc<Inner>,
    connection: u64,
    writer: tokio::task::AbortHandle,
    views: HashMap<u64, tokio::task::AbortHandle>,
    /// Its mailboxes open, by view, and the rows selected in each: its Go To reads them too.
    lists: Arc<std::sync::Mutex<Lists>>,
    /// Its conversations open, by view, and the bodies shown in them, read as they show.
    conversations: HashMap<u64, Arc<super::conversation::Conversation>>,
    reads: super::conversation::Reads,
    /// Its Go To.
    go_to: Option<tokio::task::AbortHandle>,
    /// Its search fields, one a window.
    find: Vec<tokio::task::AbortHandle>,
    /// Its composers: closed with it, each as its window would close.
    composers: Arc<super::composer::Sessions>,
    /// The Proton Meet meetings it opened, left when it goes: a meeting no one sees stops sending the camera and
    /// microphone.
    meetings: Vec<String>,
    /// The meetings whose pictures it follows, by key.
    pictures: HashMap<String, tokio::task::AbortHandle>,
}

impl Open {
    fn new(inner: Arc<Inner>, connection: u64, app: cera_wire::hello::App, writer: tokio::task::AbortHandle) -> Self {
        inner.connected.send_modify(|connected| *connected += 1);
        inner.windows_of(connection, None, true);
        let composers = Arc::new(super::composer::Sessions::new(&inner, app));
        Self {
            inner,
            connection,
            writer,
            views: HashMap::new(),
            lists: Arc::default(),
            conversations: HashMap::new(),
            reads: super::conversation::Reads::default(),
            go_to: None,
            find: Vec::new(),
            composers,
            meetings: Vec::new(),
            pictures: HashMap::new(),
        }
    }
}

impl Open {
    fn lists(&self) -> std::sync::MutexGuard<'_, Lists> {
        self.lists.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A connection's Mail lists open, by view, and the rows selected in each as the app last said ([`ToCore::Select`]):
/// what a command on them selects next, and what its Go To offers verbs for (`remote::goto`).
#[derive(Default)]
pub(super) struct Lists {
    pub(super) mailboxes: HashMap<u64, Arc<super::mailbox::Mailbox>>,
    /// The sidebar row each lists (`View::Mailbox`'s `place`).
    pub(super) places: HashMap<u64, String>,
    pub(super) selections: HashMap<u64, Vec<String>>,
}

impl Lists {
    /// The list of `view` as it stands now.
    pub(super) fn state(&self, view: u64) -> Option<Arc<super::mailbox::State>> {
        self.mailboxes.get(&view).map(|mailbox| Arc::clone(&mailbox.current.borrow()))
    }

    /// The rows selected in `view`; none said yet, none.
    pub(super) fn selected(&self, view: u64) -> Vec<String> {
        self.selections.get(&view).cloned().unwrap_or_default()
    }

    /// The row a step from the rows selected in `view` lands on, as a frame that selects it
    /// (`list_views::step`); none where there is none that way.
    pub(super) fn step(&self, view: u64, forward: bool, unread: bool) -> Option<Frame> {
        let state = self.state(view)?;
        let keys: Vec<String> = state.rows.iter().filter_map(|feed| state.key_of(feed)).collect();
        let flags: Vec<bool> = state.rows.iter().filter(|feed| state.key_of(feed).is_some()).map(|feed| feed.row.unread).collect();
        let selected = self.selections.get(&view).map(Vec::as_slice).unwrap_or_default();
        let at: Vec<usize> = keys.iter().enumerate().filter(|(_, key)| selected.contains(key)).map(|(at, _)| at).collect();
        let to = crate::list_views::step(&flags, &at, forward, unread)?;
        Frame::of(&FromCore::Follow { view, key: keys[to].clone(), select: true }).ok()
    }

    /// The row to go to in `view` once the rows `leaving` leave it, when one of them is selected there, as GNOME's list
    /// does before the move is made: the row After Archiving or Deleting names (`mailbox::follows`), as a frame.
    pub(super) fn follow(&self, inner: &Inner, view: u64, leaving: &[String]) -> Option<Frame> {
        let selected = self.selections.get(&view)?;
        if !leaving.iter().any(|key| selected.contains(key)) {
            return None;
        }
        let state = self.state(view)?;
        let after = inner
            .serving
            .data
            .as_deref()
            .map_or_else(crate::preferences::Preferences::default, |data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)));
        let (key, select) = super::mailbox::follows(&state, leaving, after.after_move)?;
        Frame::of(&FromCore::Follow { view, key, select }).ok()
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        for task in self.views.values().chain(&self.go_to).chain(&self.find).chain(self.pictures.values()) {
            task.abort();
        }
        for meeting in &self.meetings {
            if self.inner.serving.meetings.act(meeting, crate::meeting::Act::Leave) {
                tracing::info!("the app that opened a meeting went away: the meeting is left");
            }
        }
        self.writer.abort();
        self.inner.left(self.connection);
        // A sign-in the app was waiting for goes with it: its page and code were the app's to show.
        super::sign_in::cancel(&self.inner, self.connection, None);
        self.inner.connected.send_modify(|connected| *connected = connected.saturating_sub(1));
    }
}

async fn command_run(inner: Arc<Inner>, ask: u64, command: cera_wire::messages::Command, app: cera_wire::hello::App, out: mpsc::Sender<Frame>) {
    // Zoom In, Zoom Out and Reset Zoom are the hours of the grid in Calendar, and the text size of a message in Mail.
    let ran = if app == cera_wire::hello::App::Mail && crate::calendar_window::ZOOM_COMMANDS.contains(&command.name.as_str()) {
        super::commands::Ran { outcome: super::conversation_more::zoom(&inner, &command.name), pending: Vec::new() }
    } else {
        super::commands::run(&inner, command).await
    };
    if let Ok(frame) = Frame::of(&FromCore::Answer { ask, outcome: ran.outcome }) {
        let _ = out.send(frame).await;
    }
    for (account, pending) in ran.pending {
        // As long as a GNOME window listens (`triage::WAIT`): one not answered by then is still in the SDK's queue.
        match pending.done(crate::triage::WAIT).await {
            Ok(()) | Err(crate::mail::MailError::Timeout(_)) => {}
            Err(error) => {
                account.note(&error);
                let words = crate::triage::refused_words(&error.to_string());
                if let Ok(frame) = Frame::of(&FromCore::Failed { ask, words }) {
                    let _ = out.send(frame).await;
                }
                return;
            }
        }
    }
}

/// What a drop left waiting for Proton, heard as a command's is: a refusal reaches the app as [`FromCore::Failed`].
async fn hear(ask: u64, waiting: Vec<(Arc<crate::core::OpenAccount>, crate::actions::Pending)>, out: &mpsc::Sender<Frame>) {
    for (account, pending) in waiting {
        match pending.done(crate::triage::WAIT).await {
            Ok(()) | Err(crate::mail::MailError::Timeout(_)) => {}
            Err(error) => {
                account.note(&error);
                let words = crate::triage::refused_words(&error.to_string());
                if let Ok(frame) = Frame::of(&FromCore::Failed { ask, words }) {
                    let _ = out.send(frame).await;
                }
                return;
            }
        }
    }
}

/// A sidebar row's menu, dialog or act, in a task of its own as a command is: done once, its answer going nowhere where
/// the app went; what the act left waiting for Proton is heard as a command's is.
async fn place_run(inner: Arc<Inner>, ask: u64, request: cera_wire::places::PlaceRequest, out: mpsc::Sender<Frame>) {
    let (answer, waiting) = super::places::answer(&inner, request).await;
    if let Ok(frame) = Frame::of(&FromCore::Place { ask, answer }) {
        let _ = out.send(frame).await;
    }
    for (account, pending) in waiting {
        match pending.done(crate::triage::WAIT).await {
            Ok(()) | Err(crate::mail::MailError::Timeout(_)) => {}
            Err(error) => {
                account.note(&error);
                let words = crate::triage::refused_words(&error.to_string());
                if let Ok(frame) = Frame::of(&FromCore::Failed { ask, words }) {
                    let _ = out.send(frame).await;
                }
                return;
            }
        }
    }
}

/// A change of contacts, in a task of its own as a command is: done once, its answer going nowhere where the app went.
async fn contacts_run(inner: Arc<Inner>, ask: u64, request: cera_wire::messages::ContactsRequest, tail: Vec<u8>, out: mpsc::Sender<Frame>) {
    let reply = super::contacts_write::run(&inner, request, tail).await;
    if let Ok(frame) = Frame::with_tail(&FromCore::Contacts { ask, answer: reply.answer }, reply.tail) {
        let _ = out.send(frame).await;
    }
}

/// A change of a setting, its answer said as a command's is.
async fn change_run(inner: Arc<Inner>, ask: u64, change: cera_wire::messages::Change, out: mpsc::Sender<Frame>) {
    let ran = super::commands::change(&inner, change).await;
    if let Ok(frame) = Frame::of(&FromCore::Answer { ask, outcome: ran.outcome }) {
        let _ = out.send(frame).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_wire::hello::{App, Build};

    fn identity(build: Option<&str>, tree: Option<&str>) -> Identity {
        Identity { build: Build { version: "0.1.0".into(), build: build.map(str::to_owned) }, tree: tree.map(str::to_owned) }
    }

    fn hello(build: Option<&str>, tree: Option<&str>) -> Hello {
        Hello { protocol: cera_wire::PROTOCOL, app: App::Mail, build: identity(build, None).build, tree: tree.map(str::to_owned) }
    }

    #[test]
    fn the_same_build_is_welcome_and_another_is_refused_in_words() {
        let core = identity(Some("202612301200"), Some("/Applications/Cera Mail.app"));
        assert!(matches!(answer(&hello(Some("202612301200"), Some("/Applications/Cera Mail.app")), &core), hello::Answer::Welcome { .. }));
        let hello::Answer::Refused { why, words, .. } = answer(&hello(Some("202612291200"), Some("/Applications/Cera Mail.app")), &core) else {
            panic!("another build is refused");
        };
        assert_eq!((why, words.as_str()), (Refusal::OtherBuild, "Cera was updated; this app restarts."));
        let mut other_protocol = hello(Some("202612301200"), None);
        other_protocol.protocol += 1;
        assert!(matches!(answer(&other_protocol, &core), hello::Answer::Refused { why: Refusal::OtherBuild, .. }));
    }

    #[test]
    fn a_core_of_another_tree_is_named_by_its_place() {
        let core = identity(None, Some("/Users/jane/Downloads/Cera Mail.app"));
        let hello::Answer::Refused { why, words, .. } = answer(&hello(None, Some("/Applications/Cera Mail.app")), &core) else {
            panic!("another tree is refused");
        };
        assert_eq!(why, Refusal::OtherTree);
        assert_eq!(words, "Another copy of Cera is running from Downloads. Quit Cera there first.");
    }
}
