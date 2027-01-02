//! The apps' end of Cera's wire (ARCHITECTURE.md, "The wire"; docs/design/mac-process-model.md, 3): connects to the
//! core process's socket, says hello, and keeps each view it opens as the core sends it, a snapshot and then its
//! changes applied. It holds no state of its own and decides nothing: every row and every word is the core's.
//!
//! [`Client`] is plain Rust on the caller's tokio runtime (the core's tests, `cera-dev`); [`app`] is the apps' model
//! over it, for Swift through UniFFI: the connection started, kept and made again, each view with a listener, the
//! commands as async calls, the routes and the sign-in. A command is never sent twice: one whose connection ends
//! unanswered is [`Lost`], and the app reads its views again rather than replay it (rule 7).

pub mod app;
pub mod words;

uniffi::setup_scaffolding!();

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::frame::{self, Frame, FrameError};
use cera_wire::hello::{self, App, Hello, Refusal};
use cera_wire::composer::{ComposerAnswer, ComposerId, ComposerRequest, ComposerState, Flight};
use cera_wire::messages::{Ask, CalendarAnswer, CalendarRequest, Change, Command, ContactsAnswer, ContactsRequest, Drawn, Find, FindAnswer, FromCore, GoTo, GoToAnswer, Look, Outcome, Page, Route, SignInEnd, ToCore, ViewId, Window};
use cera_wire::views::{Rows, View};
use tokio::net::UnixStream;
use tokio::net::unix::OwnedWriteHalf;
use tokio::sync::{mpsc, oneshot, watch};

/// Why a connection was not made.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("Cera's core process could not be reached: {0}")]
    Unreachable(std::io::Error),
    /// The core is another build or another tree, and said so in `words`.
    #[error("{words}")]
    Refused { why: Refusal, words: String },
    /// The core closed the connection before it answered hello: its check of this app's code refused it.
    #[error("Cera's core process closed the connection without answering")]
    Closed,
    /// The platform's check of the core's code refused it (`Client::over`'s `check`).
    #[error("Cera's core process did not pass this app's check: {0}")]
    NotPassed(String),
    #[error("Cera's core process did not answer as it should: {0}")]
    Wire(#[from] FrameError),
}

/// The connection ended before the core answered: whether the command was done is for the views to show, never for
/// the command to be sent again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the connection to Cera's core process ended before it answered")]
pub struct Lost;

/// What the core says outside a view or an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A link routed to this app, its window shown as it always is.
    Routed(Route),
    /// A link routed to this app that needs only what `needs` says on the screen ([`cera_wire::messages::Needs`]).
    Needing(Route, cera_wire::messages::Needs),
    /// Proton did not take the change of the command `ask`.
    Failed { ask: Ask, words: String },
    /// The core is not open (held, or the Keychain's trouble): the one page to show.
    Holding(Page),
    /// An AI agent looks at this app's windows: answer with [`Client::shown`] or [`Client::drawn`] for `ask`.
    Look { ask: Ask, look: Look },
    /// The core says something once to the window in use: the request guard stopped a kind of request.
    Said(String),
    /// What the rows selected in the mailbox `view` can have done to them.
    Selected { view: ViewId, selection: cera_wire::messages::Selection },
    /// The row to select in the mailbox `view` now that the rows selected left it.
    Follow { view: ViewId, key: String, select: bool },
    /// The messages on their way and the drafts just discarded, whole (a Mail app's).
    Flights(Vec<Flight>),
    /// What the core says of a change to events, made or refused (a Calendar app's), with an Undo or Try Again.
    CalendarSaid { words: String, undo: bool, retry: bool },
    /// Where the move keys put an event until they rest (a Calendar app's), none once made.
    CalendarGhost { key: String, ghost: Option<cera_wire::calendar::EventGhost> },
    /// The suggestions of the search field `field` grown since its last answer (the content index's, Proton's).
    Suggested { field: u64, suggestions: cera_wire::messages::Suggestions },
    /// The connection ended: the app says "Reconnecting…" and connects again.
    Ended,
}

/// What the core says of one composer, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerHeard {
    /// How it stands now, whole.
    State(Box<ComposerState>),
    /// The save pace asks for the document: answered with [`ComposerRequest::Save`].
    Wants,
}

/// A composer's answer, what its opening brings, and what the answer carries in its tail (a picture's bytes).
type Composed = (ComposerAnswer, Option<ComposerEvents>, Vec<u8>);

/// What the core says of a composer opened, kept in order from before its answer came.
pub struct ComposerEvents {
    pub composer: ComposerId,
    heard: mpsc::UnboundedReceiver<ComposerHeard>,
}

impl ComposerEvents {
    /// What it says next; none once the composer or the connection is gone.
    pub async fn next(&mut self) -> Option<ComposerHeard> {
        self.heard.recv().await
    }
}

struct State {
    views: HashMap<ViewId, watch::Sender<Option<Rows>>>,
    asks: HashMap<Ask, oneshot::Sender<Outcome>>,
    goes: HashMap<Ask, oneshot::Sender<GoToAnswer>>,
    finds: HashMap<Ask, oneshot::Sender<FindAnswer>>,
    links: HashMap<Ask, oneshot::Sender<cera_wire::messages::LinkOpening>>,
    meetings: HashMap<Ask, oneshot::Sender<cera_wire::meeting::MeetingAnswer>>,
    contacts: HashMap<Ask, oneshot::Sender<(ContactsAnswer, Vec<u8>)>>,
    calendar: HashMap<Ask, oneshot::Sender<(CalendarAnswer, Vec<u8>)>>,
    drags: HashMap<Ask, oneshot::Sender<(cera_wire::drag::DragAnswer, Vec<u8>)>>,
    places: HashMap<Ask, oneshot::Sender<(cera_wire::places::PlaceAnswer, Ask)>>,
    restores: HashMap<Ask, oneshot::Sender<Vec<Route>>>,
    readings: HashMap<Ask, oneshot::Sender<(cera_wire::messages::ReadingAnswer, Vec<u8>)>>,
    sign_ins: HashMap<Ask, mpsc::UnboundedSender<SignInHeard>>,
    composers: HashMap<Ask, oneshot::Sender<Composed>>,
    /// Each composer's events, and the end not yet claimed by its opening's answer (a state can come before it).
    composer_events: HashMap<ComposerId, (mpsc::UnboundedSender<ComposerHeard>, Option<mpsc::UnboundedReceiver<ComposerHeard>>)>,
    /// Where each meeting's pictures go, by the meeting's key.
    pictures: HashMap<String, PictureSink>,
    ended: bool,
}

/// What takes each picture of a meeting's call ([`Client::pictures`]): the tile (the person's ID in the meeting, "me"
/// for this person's own camera), its width and height, and its NV12, empty where the tile has no picture now. Called
/// on the connection's reader: it copies what it keeps and returns.
pub type PictureSink = Arc<dyn Fn(&str, u32, u32, Vec<u8>) + Send + Sync>;

impl State {
    fn composer(&mut self, composer: ComposerId) -> &mut (mpsc::UnboundedSender<ComposerHeard>, Option<mpsc::UnboundedReceiver<ComposerHeard>>) {
        self.composer_events.entry(composer).or_insert_with(|| {
            let (heard, hearing) = mpsc::unbounded_channel();
            (heard, Some(hearing))
        })
    }
}

/// What a sign-in says, in turn: its page, then its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInHeard {
    /// The page to open in the browser from the front, the code the person matches there and how it is spoken, and
    /// the waiting page to show over it.
    Page { page: String, code: String, spoken: String, shown: Page },
    Ended(SignInEnd),
}

struct Shared {
    state: Mutex<State>,
    writer: tokio::sync::Mutex<OwnedWriteHalf>,
    next: AtomicU64,
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn send(&self, message: &ToCore) -> Result<(), Lost> {
        let frame = Frame::of(message).map_err(|_| Lost)?;
        let mut writer = self.writer.lock().await;
        frame::write(&mut *writer, &frame).await.map_err(|_| Lost)
    }
}

/// A connection to the core process. Dropped, it closes, and the core drops its views.
pub struct Client {
    shared: Arc<Shared>,
    reader: tokio::task::AbortHandle,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Client {
    /// Connects to the core at `path` as `app` running from `tree`, and says hello. With it, what the core says
    /// besides views and answers.
    pub async fn connect(path: &Path, app: App, tree: Option<String>) -> Result<(Self, mpsc::UnboundedReceiver<Event>), ConnectError> {
        Self::over(path, app, tree, |_| Ok(())).await
    }

    /// Connects to the core at `path`, a path of any length the platform takes (`cera_wire::socket`), holds the
    /// process at the other end to `check` (its descriptor given; on the Mac, Security's check of its code), and says
    /// hello as `app` running from `tree`.
    pub async fn over(
        path: &Path,
        app: App,
        tree: Option<String>,
        check: impl FnOnce(std::os::fd::RawFd) -> Result<(), String> + Send + 'static,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), ConnectError> {
        let reached = cera_wire::socket::connect(path).map_err(ConnectError::Unreachable)?;
        let checked = tokio::task::spawn_blocking(move || {
            use std::os::fd::AsRawFd as _;
            check(reached.as_raw_fd()).map(|()| reached)
        })
        .await
        .map_err(|error| ConnectError::NotPassed(error.to_string()))?;
        let reached = checked.map_err(ConnectError::NotPassed)?;
        reached.set_nonblocking(true).map_err(ConnectError::Unreachable)?;
        let stream = UnixStream::from_std(reached).map_err(ConnectError::Unreachable)?;
        let (mut reading, mut writing) = stream.into_split();
        frame::write(&mut writing, &Frame::of(&Hello::this(app, tree))?).await?;
        let answer = match frame::read(&mut reading).await {
            Ok(frame) => frame.message::<hello::Answer>()?,
            Err(FrameError::Ended) => return Err(ConnectError::Closed),
            Err(error) => return Err(error.into()),
        };
        match answer {
            hello::Answer::Welcome { .. } => {}
            hello::Answer::Refused { why, words, .. } => return Err(ConnectError::Refused { why, words }),
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(State { views: HashMap::new(), asks: HashMap::new(), goes: HashMap::new(), finds: HashMap::new(), links: HashMap::new(), contacts: HashMap::new(), calendar: HashMap::new(), drags: HashMap::new(), places: HashMap::new(), restores: HashMap::new(), meetings: HashMap::new(), readings: HashMap::new(), sign_ins: HashMap::new(), composers: HashMap::new(), composer_events: HashMap::new(), pictures: HashMap::new(), ended: false }),
            writer: tokio::sync::Mutex::new(writing),
            next: AtomicU64::new(1),
        });
        let (events, heard) = mpsc::unbounded_channel();
        let reader = tokio::spawn(read(reading, Arc::clone(&shared), events)).abort_handle();
        Ok((Self { shared, reader }, heard))
    }

    /// Opens `what`: its rows come as the core sends them.
    pub async fn open(&self, what: View) -> Result<Subscription, Lost> {
        let view = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (rows, receiver) = watch::channel(None);
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            // Kept before the core is asked, so its snapshot cannot come first.
            state.views.insert(view, rows);
        }
        self.shared.send(&ToCore::Open { view, what }).await?;
        Ok(Subscription { view, rows: receiver, shared: Arc::clone(&self.shared) })
    }

    /// The person scrolled to the end of what the mailbox `view` holds.
    pub async fn more(&self, view: ViewId) -> Result<(), Lost> {
        self.shared.send(&ToCore::More { view }).await
    }

    /// The rows selected in the mailbox `view` now, by their keys.
    pub async fn select(&self, view: ViewId, rows: Vec<String>) -> Result<(), Lost> {
        self.shared.send(&ToCore::Select { view, rows }).await
    }

    /// Does `command`, and waits for the core's answer.
    pub async fn command(&self, command: Command) -> Result<(Ask, Outcome), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.asks.insert(ask, answer);
        }
        self.shared.send(&ToCore::Command { ask, command }).await?;
        Ok((ask, answered.await.map_err(|_| Lost)?))
    }

    /// Changes one setting (the Settings window), and waits for the core's answer.
    pub async fn change(&self, change: Change) -> Result<(Ask, Outcome), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.asks.insert(ask, answer);
        }
        self.shared.send(&ToCore::Change { ask, change }).await?;
        Ok((ask, answered.await.map_err(|_| Lost)?))
    }

    /// Carries `route` to the app `to`.
    /// Asks Go To (`cera_wire::messages::GoTo`), and gives the core's answer.
    pub async fn go_to(&self, go: GoTo) -> Result<GoToAnswer, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.goes.insert(ask, answer);
        }
        self.shared.send(&ToCore::GoTo { ask, go }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Asks the search field (`cera_wire::messages::Find`), and gives the core's answer; what grows later comes as
    /// [`Event::Suggested`].
    pub async fn find(&self, find: Find) -> Result<FindAnswer, Lost> {
        self.find_in(0, find).await
    }

    /// [`Self::find`] of the search field `field`, one of the app's (each window's own, `ToCore::Find`).
    pub async fn find_in(&self, field: u64, find: Find) -> Result<FindAnswer, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.finds.insert(ask, answer);
        }
        self.shared.send(&ToCore::Find { ask, field, find }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Asks where the link `href` goes, for `account` (none: the core's choice), and gives the core's answer, by its
    /// one route for Proton Meet links (`cera_core::meet::route`).
    pub async fn link(&self, account: Option<String>, href: String) -> Result<cera_wire::messages::LinkOpening, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.links.insert(ask, answer);
        }
        self.shared.send(&ToCore::Link { ask, account, href }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Asks something of a Proton Meet meeting (`cera_wire::meeting::MeetingRequest`: open one from its link, join,
    /// admit, chat, mute, leave), and gives the core's answer; never sent again.
    pub async fn meeting(&self, request: cera_wire::meeting::MeetingRequest) -> Result<cera_wire::meeting::MeetingAnswer, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.meetings.insert(ask, answer);
        }
        self.shared.send(&ToCore::Meeting { ask, request }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// The pictures of the meeting `meeting`'s call handed to `sink` from now, each tile's latest; none: no longer.
    pub async fn pictures(&self, meeting: String, sink: Option<PictureSink>) -> Result<(), Lost> {
        let on = sink.is_some();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            match sink {
                Some(sink) => state.pictures.insert(meeting.clone(), sink),
                None => state.pictures.remove(&meeting),
            };
        }
        self.shared.send(&ToCore::Pictures { meeting, on }).await
    }

    /// Asks for a change of contacts (`cera_wire::messages::ContactsRequest`), and gives the core's answer; never sent
    /// again.
    pub async fn contacts(&self, request: ContactsRequest) -> Result<ContactsAnswer, Lost> {
        Ok(self.contacts_with(request, Vec::new()).await?.0)
    }

    /// [`Client::contacts`] with a file's bytes as the request's tail (an import's files, a key), and the file the answer
    /// brings (an export's) as its tail.
    pub async fn contacts_with(&self, request: ContactsRequest, tail: Vec<u8>) -> Result<(ContactsAnswer, Vec<u8>), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.contacts.insert(ask, answer);
        }
        let frame = Frame::with_tail(&ToCore::Contacts { ask, request }, tail).map_err(|_| Lost)?;
        {
            let mut writer = self.shared.writer.lock().await;
            frame::write(&mut *writer, &frame).await.map_err(|_| Lost)?;
        }
        answered.await.map_err(|_| Lost)
    }

    /// Asks for a change of events (`cera_wire::messages::CalendarRequest`), and gives the core's answer; never sent
    /// again.
    pub async fn calendar(&self, request: CalendarRequest) -> Result<CalendarAnswer, Lost> {
        Ok(self.calendar_with(request, Vec::new()).await?.0)
    }

    /// [`Client::calendar`] with a file's bytes as the request's tail (an import's), and the file the answer brings (an
    /// export's) as its tail.
    pub async fn calendar_with(&self, request: CalendarRequest, tail: Vec<u8>) -> Result<(CalendarAnswer, Vec<u8>), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.calendar.insert(ask, answer);
        }
        let frame = Frame::with_tail(&ToCore::Calendar { ask, request }, tail).map_err(|_| Lost)?;
        {
            let mut writer = self.shared.writer.lock().await;
            frame::write(&mut *writer, &frame).await.map_err(|_| Lost)?;
        }
        answered.await.map_err(|_| Lost)
    }

    /// Asks of a drag (`cera_wire::drag`), and gives the core's answer with the file it brings; never sent again.
    pub async fn drag(&self, request: cera_wire::drag::DragRequest) -> Result<(cera_wire::drag::DragAnswer, Vec<u8>), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.drags.insert(ask, answer);
        }
        self.shared.send(&ToCore::Drag { ask, request }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Asks of a sidebar row (`cera_wire::places`), and gives the core's answer with the ask's number, which a later
    /// [`Event::Failed`] names where Proton refuses what an act did; never sent again.
    pub async fn place(&self, request: cera_wire::places::PlaceRequest) -> Result<(cera_wire::places::PlaceAnswer, Ask), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.places.insert(ask, answer);
        }
        self.shared.send(&ToCore::Place { ask, request }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Asks to be put back where the window was kept (`cera_wire::kept`): the routes that do it, in order, none where
    /// nothing was kept or nothing kept can be found again.
    pub async fn restore(&self) -> Result<Vec<Route>, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.restores.insert(ask, answer);
        }
        self.shared.send(&ToCore::Restore { ask }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Says where the window is now, for the next opening to put it back there (`cera_wire::kept`).
    pub async fn keep(&self, request: cera_wire::kept::KeptRequest) -> Result<(), Lost> {
        self.shared.send(&ToCore::Kept { request }).await
    }

    /// Asks a composer's session (`cera_wire::composer`), `tail` a request's files, and gives the core's answer; never
    /// sent again. An opening's answer brings what the core says of the composer from then on.
    pub async fn composer(&self, request: ComposerRequest, tail: Vec<u8>) -> Result<(ComposerAnswer, Option<ComposerEvents>), Lost> {
        self.composer_with(request, tail).await.map(|(answer, events, _)| (answer, events))
    }

    /// [`Client::composer`], and what the answer carries in its tail (a picture's bytes).
    pub async fn composer_with(&self, request: ComposerRequest, tail: Vec<u8>) -> Result<Composed, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.composers.insert(ask, answer);
        }
        let frame = Frame::with_tail(&ToCore::Composer { ask, request }, tail).map_err(|_| Lost)?;
        {
            let mut writer = self.shared.writer.lock().await;
            frame::write(&mut *writer, &frame).await.map_err(|_| Lost)?;
        }
        answered.await.map_err(|_| Lost)
    }

    /// The person changed the composer's text: counted by the core's save pace, never answered.
    pub async fn composer_typed(&self, composer: ComposerId) -> Result<(), Lost> {
        self.shared.send(&ToCore::ComposerTyped { composer }).await
    }

    /// How this app's windows stand now ([`ToCore::Windows`]).
    /// Asks what a conversation view needs of one of its messages; the answer comes with what it carries (a body's HTML,
    /// a picture's or a file's bytes, a text).
    pub async fn reading(&self, request: cera_wire::messages::ReadingRequest) -> Result<(cera_wire::messages::ReadingAnswer, Vec<u8>), Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.readings.insert(ask, answer);
        }
        self.shared.send(&ToCore::Reading { ask, request }).await?;
        answered.await.map_err(|_| Lost)
    }

    /// Says a body of the conversation `view` shows on screen, or stopped showing.
    pub async fn showing(&self, view: ViewId, message: u64, shown: bool) -> Result<(), Lost> {
        self.shared.send(&ToCore::Showing { view, message, shown }).await
    }

    /// Says the conversation in front of the person, by its mailbox row key, or none.
    pub async fn front(&self, conversation: Option<String>) -> Result<(), Lost> {
        self.shared.send(&ToCore::Front { conversation }).await
    }

    pub async fn windows(&self, windows: cera_wire::messages::Windows) -> Result<(), Lost> {
        self.shared.send(&ToCore::Windows { windows }).await
    }

    /// Says whether an event or a contact is being edited in this app ([`ToCore::Editing`]).
    pub async fn editing(&self, editing: bool) -> Result<(), Lost> {
        self.shared.send(&ToCore::Editing { editing }).await
    }

    pub async fn route(&self, to: App, route: Route) -> Result<(), Lost> {
        self.route_needing(to, route, cera_wire::messages::Needs::Window).await
    }

    /// [`Client::route`] with what the route needs on the screen ([`cera_wire::messages::Needs`]).
    pub async fn route_needing(&self, to: App, route: Route, needs: cera_wire::messages::Needs) -> Result<(), Lost> {
        self.shared.send(&ToCore::Route { to, route, needs }).await
    }

    /// Says what this app's windows show, for the [`Event::Look`] `ask` of [`Look::Windows`].
    pub async fn shown(&self, ask: Ask, windows: Vec<Window>) -> Result<(), Lost> {
        self.shared.send(&ToCore::Shown { ask, windows }).await
    }

    /// Says how the [`Event::Look`] `ask` of [`Look::Picture`] came out, `png` the window's picture where `drawn` is
    /// one (the frame's tail, never encoded).
    pub async fn drawn(&self, ask: Ask, drawn: Drawn, png: Vec<u8>) -> Result<(), Lost> {
        let frame = Frame::with_tail(&ToCore::Drawn { ask, drawn }, png).map_err(|_| Lost)?;
        let mut writer = self.shared.writer.lock().await;
        frame::write(&mut *writer, &frame).await.map_err(|_| Lost)
    }

    /// Begins signing an account in through Proton's page: its page, then its end, come through what is given.
    pub async fn sign_in(&self) -> Result<SigningIn, Lost> {
        let ask = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let (heard, hearing) = mpsc::unbounded_channel();
        {
            let mut state = self.shared.state();
            if state.ended {
                return Err(Lost);
            }
            state.sign_ins.insert(ask, heard);
        }
        self.shared.send(&ToCore::SignIn { ask }).await?;
        Ok(SigningIn { ask, heard: hearing, shared: Arc::clone(&self.shared) })
    }
}

/// A sign-in under way. Dropped, nothing is cancelled: [`SigningIn::cancel`] does that, or the connection's end.
pub struct SigningIn {
    ask: Ask,
    heard: mpsc::UnboundedReceiver<SignInHeard>,
    shared: Arc<Shared>,
}

impl SigningIn {
    /// What it says next: its page, then its end.
    pub async fn next(&mut self) -> Result<SignInHeard, Lost> {
        self.heard.recv().await.ok_or(Lost)
    }

    /// Cancels it: it ends as cancelled.
    pub async fn cancel(&self) -> Result<(), Lost> {
        self.shared.send(&ToCore::CancelSignIn { ask: self.ask }).await
    }
}

/// An open view, its rows as the core last said them. Dropped, the view closes.
pub struct Subscription {
    view: ViewId,
    rows: watch::Receiver<Option<Rows>>,
    shared: Arc<Shared>,
}

impl Subscription {
    /// The view's number on the wire, by which its mailbox's selection and scrolling are said.
    pub fn view(&self) -> ViewId {
        self.view
    }

    /// The rows now; none before the first snapshot.
    pub fn rows(&self) -> Option<Rows> {
        self.rows.borrow().clone()
    }

    /// Waits for the rows to change (the first snapshot included), and gives them.
    pub async fn changed(&mut self) -> Result<Rows, Lost> {
        loop {
            self.rows.changed().await.map_err(|_| Lost)?;
            if let Some(rows) = self.rows.borrow_and_update().clone() {
                return Ok(rows);
            }
        }
    }

    /// Waits until the rows hold for `test`, and gives them.
    pub async fn until(&mut self, test: impl Fn(&Rows) -> bool) -> Result<Rows, Lost> {
        if let Some(rows) = self.rows.borrow_and_update().clone()
            && test(&rows)
        {
            return Ok(rows);
        }
        loop {
            let rows = self.changed().await?;
            if test(&rows) {
                return Ok(rows);
            }
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let removed = self.shared.state().views.remove(&self.view).is_some();
        if removed && let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (shared, view) = (Arc::clone(&self.shared), self.view);
            runtime.spawn(async move {
                let _ = shared.send(&ToCore::Close { view }).await;
            });
        }
    }
}

/// Reads what the core sends until the connection ends, keeping each view and answering each ask.
async fn read(mut reading: tokio::net::unix::OwnedReadHalf, shared: Arc<Shared>, events: mpsc::UnboundedSender<Event>) {
    loop {
        let (message, mut tail) = match frame::read(&mut reading).await.and_then(|frame| Ok((frame.message::<FromCore>()?, frame.tail))) {
            Ok(read) => read,
            Err(error) => {
                if !matches!(error, FrameError::Ended) {
                    tracing::warn!(%error, "the core process's connection failed");
                }
                break;
            }
        };
        match message {
            FromCore::Snapshot { view, rows } => {
                if let Some(sender) = shared.state().views.get(&view) {
                    sender.send_replace(Some(rows));
                }
            }
            FromCore::Changes { view, changes } => {
                if let Some(sender) = shared.state().views.get(&view) {
                    sender.send_if_modified(|rows| rows.as_mut().is_some_and(|rows| rows.apply(changes)));
                }
            }
            FromCore::Answer { ask, outcome } => {
                if let Some(answer) = shared.state().asks.remove(&ask) {
                    let _ = answer.send(outcome);
                }
            }
            FromCore::GoTo { ask, answer } => {
                if let Some(answered) = shared.state().goes.remove(&ask) {
                    let _ = answered.send(answer);
                }
            }
            FromCore::Find { ask, answer } => {
                if let Some(answered) = shared.state().finds.remove(&ask) {
                    let _ = answered.send(answer);
                }
            }
            FromCore::Suggested { field, suggestions } => {
                let _ = events.send(Event::Suggested { field, suggestions });
            }
            FromCore::Link { ask, opening } => {
                if let Some(answered) = shared.state().links.remove(&ask) {
                    let _ = answered.send(opening);
                }
            }
            FromCore::Meeting { ask, answer } => {
                if let Some(answered) = shared.state().meetings.remove(&ask) {
                    let _ = answered.send(answer);
                }
            }
            FromCore::Contacts { ask, answer } => {
                if let Some(answered) = shared.state().contacts.remove(&ask) {
                    let _ = answered.send((answer, std::mem::take(&mut tail)));
                }
            }
            FromCore::Calendar { ask, answer } => {
                if let Some(answered) = shared.state().calendar.remove(&ask) {
                    let _ = answered.send((answer, std::mem::take(&mut tail)));
                }
            }
            FromCore::Place { ask, answer } => {
                if let Some(answered) = shared.state().places.remove(&ask) {
                    let _ = answered.send((answer, ask));
                }
            }
            FromCore::Restored { ask, routes } => {
                if let Some(answered) = shared.state().restores.remove(&ask) {
                    let _ = answered.send(routes);
                }
            }
            FromCore::Drag { ask, answer } => {
                if let Some(answered) = shared.state().drags.remove(&ask) {
                    let _ = answered.send((answer, std::mem::take(&mut tail)));
                }
            }
            FromCore::CalendarSaid { words, undo, retry } => {
                let _ = events.send(Event::CalendarSaid { words, undo, retry });
            }
            FromCore::CalendarGhost { key, ghost } => {
                let _ = events.send(Event::CalendarGhost { key, ghost });
            }
            FromCore::Reading { ask, answer } => {
                if let Some(answered) = shared.state().readings.remove(&ask) {
                    let _ = answered.send((answer, std::mem::take(&mut tail)));
                }
            }
            FromCore::Failed { ask, words } => {
                let _ = events.send(Event::Failed { ask, words });
            }
            FromCore::Routed { route, needs } => {
                let _ = events.send(if needs.is_window() { Event::Routed(route) } else { Event::Needing(route, needs) });
            }
            FromCore::Picture { meeting, tile, width, height } => {
                let sink = shared.state().pictures.get(&meeting).cloned();
                if let Some(sink) = sink {
                    sink(&tile, width, height, std::mem::take(&mut tail));
                }
            }
            FromCore::Holding { page } => {
                let _ = events.send(Event::Holding(page));
            }
            FromCore::Look { ask, look } => {
                let _ = events.send(Event::Look { ask, look });
            }
            FromCore::Said { words } => {
                let _ = events.send(Event::Said(words));
            }
            FromCore::Selected { view, selection } => {
                let _ = events.send(Event::Selected { view, selection });
            }
            FromCore::Follow { view, key, select } => {
                let _ = events.send(Event::Follow { view, key, select });
            }
            FromCore::SignInPage { ask, page, code, spoken, shown } => {
                if let Some(heard) = shared.state().sign_ins.get(&ask) {
                    let _ = heard.send(SignInHeard::Page { page, code, spoken, shown });
                }
            }
            FromCore::Composer { ask, answer } => {
                let mut state = shared.state();
                let events = match &answer {
                    ComposerAnswer::Opened { composer, .. } => {
                        let composer = *composer;
                        state.composer(composer).1.take().map(|heard| ComposerEvents { composer, heard })
                    }
                    _ => None,
                };
                if let Some(answered) = state.composers.remove(&ask) {
                    let _ = answered.send((answer, events, std::mem::take(&mut tail)));
                }
            }
            FromCore::ComposerState { composer, state: now } => {
                let mut state = shared.state();
                if state.composer(composer).0.send(ComposerHeard::State(Box::new(now))).is_err() {
                    state.composer_events.remove(&composer);
                }
            }
            FromCore::ComposerWants { composer } => {
                let mut state = shared.state();
                if state.composer(composer).0.send(ComposerHeard::Wants).is_err() {
                    state.composer_events.remove(&composer);
                }
            }
            FromCore::Flights { flights } => {
                let _ = events.send(Event::Flights(flights));
            }
            FromCore::SignInEnded { ask, end } => {
                if let Some(heard) = shared.state().sign_ins.remove(&ask) {
                    let _ = heard.send(SignInHeard::Ended(end));
                }
            }
        }
    }
    // Every view ends and every ask is lost; nothing is sent again.
    {
        let mut state = shared.state();
        state.ended = true;
        state.views.clear();
        state.asks.clear();
        state.goes.clear();
        state.finds.clear();
        state.links.clear();
        state.meetings.clear();
        state.contacts.clear();
        state.calendar.clear();
        state.drags.clear();
        state.places.clear();
        state.restores.clear();
        state.readings.clear();
        state.sign_ins.clear();
        state.composers.clear();
        state.composer_events.clear();
    }
    let _ = events.send(Event::Ended);
}
