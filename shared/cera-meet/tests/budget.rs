//! A meeting's requests, from its lobby to its end, on a fake Meet core whose every method asks the request count
//! for exactly the requests Proton's core sends for it, as MN1's and MN3's live tries listed them
//! (docs/design/meet-native-spike.md): what these hold is how often the meeting's runner calls each, so a loop, a poll
//! or a step asked twice fails here. The fake LiveKit room is one WebSocket, counted apart (not Proton's).
//!
//! What only the live check covers: that Proton's core sends exactly those requests for each method (the tries'
//! lists, and MN2's own run), the waiting room's requests (`ask_to_join`, `admit`, `deny`: the lab's Personal room has
//! no waiting room), and what the MLS socket carries.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cera_core::meet::Link;
use cera_core::meeting::{Act, Control, Ending, Meetings, Phase, Publisher, Sent, State};
use cera_meet::meeting::{self, Call, CallEvent, CallOptions, Calls, CoreEvent, Incoming, MeetCore, Named, Opened, Peer, Start};
use cera_meet::{Limits, Requests};
use cera_wire::meeting::Device;
use secrecy::SecretString;
use tokio::sync::{mpsc, watch};

const LINK: &str = "ABCDEFGHIJ";

/// How the fake meeting is set up.
#[derive(Clone)]
struct Setup {
    waiting_room: bool,
    host: bool,
    /// The host's answer to this person's request to come in (`ask_to_join`).
    admitted: bool,
    names: Vec<(String, &'static str)>,
    limits: Limits,
}

impl Default for Setup {
    fn default() -> Self {
        Self { waiting_room: false, host: true, admitted: true, names: Vec::new(), limits: Limits::MEETING }
    }
}

struct FakeCore {
    setup: Setup,
    requests: Requests,
    events: Mutex<Option<mpsc::UnboundedSender<CoreEvent>>>,
    epoch: AtomicUsize,
    calls: Mutex<Vec<&'static str>>,
}

impl FakeCore {
    fn new(setup: Setup) -> Arc<Self> {
        let requests = Requests::new(setup.limits);
        Arc::new(Self { setup, requests, events: Mutex::new(None), epoch: AtomicUsize::new(1), calls: Mutex::new(Vec::new()) })
    }

    fn ask(&self, asked: &[(&str, &str)]) -> Result<(), String> {
        for (method, path) in asked {
            self.requests.ask(method, path)?;
        }
        Ok(())
    }

    fn called(&self, name: &'static str) {
        self.calls.lock().expect("calls").push(name);
    }

    fn tell(&self, event: CoreEvent) {
        if let Some(events) = self.events.lock().expect("events").as_ref() {
            let _ = events.send(event);
        }
    }

    /// The requests asked (and refused), as written down.
    fn seen(&self) -> Vec<String> {
        self.requests.seen().iter().map(|seen| format!("{} {}{}", seen.method, seen.path, if seen.refused { " (refused)" } else { "" })).collect()
    }
}

/// What MN1's try listed for each step (its observer's and muon's wire lists).
const START: [(&str, &str); 3] = [("GET", "auth/v4/sessions/forks/sel3ctorSel3ctorSel3"), ("GET", "core/v4/users"), ("GET", "core/v4/addresses")];
const AUTHENTICATE: [(&str, &str); 4] = [
    ("GET", "meet/v1/meetings/links/ABCDEFGHIJ/info"),
    ("POST", "meet/v1/meetings/links/ABCDEFGHIJ/auth"),
    ("GET", "meet/v1/meetings/links/ABCDEFGHIJ"),
    ("POST", "meet/v1/meetings/links/ABCDEFGHIJ/access-tokens"),
];
const JOIN: [(&str, &str); 5] = [("POST", "v1/session"), ("GET", ".well-known/cks"), ("GET", "v1/groupInfo"), ("POST", "v1/groupInfo"), ("GET", "v1/ws")];
const PARTICIPANTS: [(&str, &str); 1] = [("GET", "meet/v1/meetings/links/ABCDEFGHIJ/participants")];

#[async_trait::async_trait]
impl MeetCore for FakeCore {
    async fn start(&self) -> Result<(), String> {
        self.called("start");
        self.ask(&START)
    }

    async fn authenticate(&self, link: &str, password: &str, _name: &str) -> Result<Opened, String> {
        self.called("authenticate");
        assert_eq!((link, password), (LINK, "s3cret"));
        self.ask(&AUTHENTICATE)?;
        Ok(Opened {
            title: "Design sync".to_owned(),
            locked: false,
            waiting_room: self.setup.waiting_room,
            host: self.setup.host,
            url: "wss://livekit.example".to_owned(),
            token: SecretString::from("token"),
        })
    }

    async fn join(&self, _link: &str, _password: &str, waiting: bool) -> Result<(), String> {
        self.called(if waiting { "join after waiting" } else { "join" });
        self.ask(&JOIN)
    }

    async fn ask_to_join(&self, _link: &str, _password: &str) -> Result<(), String> {
        self.called("ask to join");
        if self.setup.admitted {
            Ok(())
        } else {
            self.tell(CoreEvent::Decision { admitted: false });
            std::future::pending().await
        }
    }

    async fn cancel_asking(&self, _link: &str) {
        self.called("cancel asking");
    }

    async fn group_key(&self) -> Result<(String, u64), String> {
        let epoch = self.epoch.load(Ordering::SeqCst) as u64;
        Ok((format!("key-{epoch}"), epoch))
    }

    async fn participants(&self, _link: &str) -> Result<Vec<Named>, String> {
        self.called("participants");
        self.ask(&PARTICIPANTS)?;
        // Slow enough for others to come while it is on its way.
        tokio::time::sleep(Duration::from_millis(30)).await;
        Ok(self.setup.names.iter().map(|(id, name)| Named { id: id.clone(), name: Some((*name).to_owned()), host: id == "p2" }).collect())
    }

    async fn seal_chat(&self, text: &str) -> Result<Vec<u8>, String> {
        Ok(text.as_bytes().to_vec())
    }

    async fn open_chat(&self, payload: Vec<u8>) -> Result<Option<Incoming>, String> {
        let read: serde_json::Value = serde_json::from_slice(&payload).map_err(|why| why.to_string())?;
        let id = read["id"].as_str().unwrap_or_default().to_owned();
        let sender = id.split('-').next().unwrap_or_default().to_owned();
        let text = read["message"].as_str().unwrap_or_default().to_owned();
        Ok(Some(Incoming { id, sender, text, at_ms: 1 }))
    }

    async fn admit(&self, _link: &str, _request: &str) -> Result<(), String> {
        self.called("admit");
        Ok(())
    }

    async fn deny(&self, _link: &str, _request: &str, _participant: &str) -> Result<(), String> {
        self.called("deny");
        Ok(())
    }

    async fn leave(&self) -> Result<(), String> {
        self.called("leave");
        Ok(())
    }

    async fn end(&self) -> Result<(), String> {
        self.called("end");
        self.requests.always("DELETE", "core/v4/auth?Child=1");
        Ok(())
    }

    async fn follow(&self) -> mpsc::UnboundedReceiver<CoreEvent> {
        let (events, followed) = mpsc::unbounded_channel();
        *self.events.lock().expect("events") = Some(events);
        followed
    }

    fn stopped(&self) -> Option<String> {
        self.requests.stopped()
    }
}

#[derive(Default)]
struct FakeCall {
    keys: Mutex<Vec<u64>>,
    data: Mutex<Vec<Vec<u8>>>,
    muted: Mutex<Vec<(Device, bool)>>,
    left: AtomicUsize,
}

#[async_trait::async_trait]
impl Call for FakeCall {
    async fn set_group_key(&self, _key: String, epoch: u64) -> Result<(), String> {
        self.keys.lock().expect("keys").push(epoch);
        Ok(())
    }

    fn send_data(&self, payload: Vec<u8>) {
        self.data.lock().expect("data").push(payload);
    }

    fn set_muted(&self, device: Device, muted: bool) {
        self.muted.lock().expect("muted").push((device, muted));
    }

    fn leave(&self) {
        self.left.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeCalls {
    call: Arc<FakeCall>,
    /// LiveKit's signalling WebSockets opened: one a meeting.
    sockets: AtomicUsize,
    heard: Mutex<Option<mpsc::UnboundedSender<CallEvent>>>,
}

impl FakeCalls {
    fn hear(&self, event: CallEvent) {
        let _ = self.heard.lock().expect("heard").as_ref().expect("connected").send(event);
    }
}

#[async_trait::async_trait]
impl Calls for FakeCalls {
    async fn connect(
        &self,
        url: &str,
        _token: &SecretString,
        _options: CallOptions,
        key: Option<(String, u64)>,
    ) -> Result<(Arc<dyn Call>, mpsc::UnboundedReceiver<CallEvent>), String> {
        assert_eq!(url, "wss://livekit.example");
        // The first key comes with the call, before any media.
        self.call.keys.lock().expect("keys").extend(key.map(|(_, epoch)| epoch));
        self.sockets.fetch_add(1, Ordering::SeqCst);
        let (heard, events) = mpsc::unbounded_channel();
        *self.heard.lock().expect("heard") = Some(heard);
        Ok((Arc::clone(&self.call) as Arc<dyn Call>, events))
    }
}

struct Acts(mpsc::UnboundedSender<Act>);

impl Control for Acts {
    fn act(&self, act: Act) {
        let _ = self.0.send(act);
    }
}

/// A meeting run on the fakes, followed.
struct Running {
    core: Arc<FakeCore>,
    calls: Arc<FakeCalls>,
    meetings: Meetings,
    key: String,
    state: watch::Receiver<Arc<State>>,
    task: tokio::task::JoinHandle<()>,
}

impl Running {
    fn start(setup: Setup) -> Self {
        let core = FakeCore::new(setup);
        let calls = Arc::new(FakeCalls::default());
        let meetings = Meetings::default();
        let link = Link::read(&format!("https://meet.proton.me/join/id-{LINK}#pwd-s3cret")).expect("a link");
        let (acts, taken) = mpsc::unbounded_channel();
        let (key, publisher): (String, Publisher) = meetings.add(link, State::opening("user", "Jane Doe"), Arc::new(Acts(acts)));
        let state = meetings.watch(&key).expect("followed");
        let start = Start { link: LINK.to_owned(), password: SecretString::from("s3cret"), name: "Jane Doe".to_owned() };
        let task = tokio::spawn(meeting::run(Arc::clone(&core) as Arc<dyn MeetCore>, Arc::clone(&calls) as Arc<dyn Calls>, publisher, taken, start));
        Self { core, calls, meetings, key, state, task }
    }

    fn act(&self, act: Act) {
        assert!(self.meetings.act(&self.key, act), "the meeting is there");
    }

    async fn until(&mut self, what: &str, wanted: impl Fn(&State) -> bool) -> Arc<State> {
        let waited = tokio::time::timeout(Duration::from_secs(5), self.state.wait_for(|state| wanted(state))).await.ok().and_then(Result::ok).map(|state| Arc::clone(&state));
        waited.unwrap_or_else(|| panic!("never {what}: {:?}", self.state.borrow()))
    }

    async fn ended(mut self) -> (Ending, Vec<String>, Vec<&'static str>) {
        let state = self.until("ended", State::ended).await;
        self.task.await.expect("the runner ends");
        let Phase::Ended(ending) = state.phase.clone() else { unreachable!() };
        let calls = self.core.calls.lock().expect("calls").clone();
        (ending, self.core.seen(), calls)
    }

    async fn join(&mut self) {
        self.until("in the lobby", |state| state.phase == Phase::Lobby).await;
        self.act(Act::Join { name: "Jane Doe".to_owned(), microphone: true, camera: true });
        self.until("in the meeting", |state| state.phase == Phase::In).await;
    }
}

fn peer(identity: &str) -> Peer {
    Peer { sid: format!("PA_{identity}"), identity: identity.to_owned(), microphone: true, camera: true, screen: false }
}

/// The shapes `asked` writes down as.
fn shapes(asked: &[&[(&str, &str)]]) -> Vec<String> {
    asked.iter().flat_map(|step| step.iter()).map(|(method, path)| format!("{method} {}", cera_meet::shape(path))).collect()
}

#[tokio::test]
async fn joining_alone_and_leaving_asks_what_the_live_try_measured() {
    let mut running = Running::start(Setup::default());
    running.join().await;
    running.calls.hear(CallEvent::Joined { me: peer("p1"), others: Vec::new() });
    let state = running.until("in the call", |state| !state.people.is_empty()).await;
    assert_eq!(state.title.as_deref(), Some("Design sync"));
    assert!(state.people[0].me);
    assert_eq!(state.people[0].name.as_deref(), Some("Jane Doe"), "this person's own name, with no list asked");
    running.act(Act::Leave);
    let calls = Arc::clone(&running.calls);
    let (ending, seen, called) = running.ended().await;
    assert_eq!(ending, Ending::Left);
    // MN1's try: 14 requests of Meet's core for a join and a leave, one of them the upcoming meetings it read to
    // find the Personal room, which a link names here; and the fork made from the account's session (Cera's core,
    // `tests/core/guard.rs`).
    let mut expected = shapes(&[&START, &AUTHENTICATE, &JOIN]);
    expected.push("DELETE core/v4/auth?Child=1".to_owned());
    assert_eq!(seen, expected);
    assert_eq!(seen.len(), 13);
    assert_eq!(called, ["start", "authenticate", "join", "leave", "end"]);
    assert_eq!(calls.sockets.load(Ordering::SeqCst), 1, "one WebSocket to LiveKit");
    assert_eq!(*calls.call.keys.lock().expect("keys"), [1], "the first epoch's key, once");
    assert_eq!(calls.call.left.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_minute_in_a_meeting_asks_only_for_the_names_of_who_comes_in() {
    let names = vec![("p2".to_owned(), "Anna Berg"), ("p3".to_owned(), "Bo Ek"), ("p4".to_owned(), "Cy Dahl")];
    let mut running = Running::start(Setup { names, ..Setup::default() });
    running.join().await;
    let before = running.core.seen().len();
    running.calls.hear(CallEvent::Joined { me: peer("p1"), others: vec![peer("p2")] });
    running.until("Anna named", |state| state.name_of("p2") == Some("Anna Berg")).await;
    // Two come in while the names are on their way: one request more for both, never one each.
    running.calls.hear(CallEvent::Peer(peer("p3")));
    tokio::time::sleep(Duration::from_millis(5)).await;
    running.calls.hear(CallEvent::Peer(peer("p4")));
    running.calls.hear(CallEvent::Peer(peer("p3")));
    let state = running.until("all named", |state| state.name_of("p4") == Some("Cy Dahl")).await;
    assert!(state.people.iter().find(|person| person.id == "p2").expect("Anna").host, "the host told by the list");
    // The rest of the minute: an epoch, a mute, someone speaking, someone leaving, and nothing polled.
    running.core.epoch.store(2, Ordering::SeqCst);
    running.core.tell(CoreEvent::Epoch);
    running.act(Act::Mute { device: Device::Microphone, muted: true });
    running.calls.hear(CallEvent::Speakers(vec![("PA_p2".to_owned(), true)]));
    running.calls.hear(CallEvent::PeerLeft { identity: "p3".to_owned() });
    tokio::time::sleep(Duration::from_secs(60)).await;
    let state = running.until("p3 gone", |state| state.people.len() == 3).await;
    assert!(state.people.iter().find(|person| person.id == "p2").expect("Anna").speaking);
    assert!(!state.microphone);
    let in_the_minute = &running.core.seen()[before..];
    assert!(in_the_minute.len() <= 3, "names asked at most once for each arrival while none was on its way: {in_the_minute:?}");
    assert!(in_the_minute.iter().all(|seen| seen.ends_with("/participants")), "{in_the_minute:?}");
    assert_eq!(*running.calls.call.keys.lock().expect("keys"), [1, 2], "each epoch's key goes to the call");
    assert_eq!(*running.calls.call.muted.lock().expect("muted"), [(Device::Microphone, true)]);
    running.act(Act::Leave);
    let (_, seen, _) = running.ended().await;
    assert_eq!(seen.last().map(String::as_str), Some("DELETE core/v4/auth?Child=1"));
}

#[tokio::test(start_paused = true)]
async fn a_newcomer_heard_twice_is_named_by_one_request() {
    // As in MN2's live check: LiveKit tells of the web's guest as it connects and again as its tracks come.
    let mut running = Running::start(Setup { names: vec![("p2".to_owned(), "Anna Berg")], ..Setup::default() });
    running.join().await;
    running.calls.hear(CallEvent::Joined { me: peer("p1"), others: Vec::new() });
    running.until("in the call", |state| !state.people.is_empty()).await;
    let before = running.core.seen().len();
    running.calls.hear(CallEvent::Peer(peer("p2")));
    running.calls.hear(CallEvent::Peer(Peer { microphone: false, ..peer("p2") }));
    running.until("Anna named", |state| state.name_of("p2") == Some("Anna Berg")).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(running.core.seen()[before..], ["GET meet/v1/meetings/links/{link}/participants"], "one request, not one for each telling");
    running.act(Act::Leave);
    running.ended().await;
}

#[tokio::test]
async fn chat_goes_out_in_meets_envelope_and_comes_in_only_from_its_sender() {
    let mut running = Running::start(Setup { names: vec![("p2".to_owned(), "Anna Berg")], ..Setup::default() });
    running.join().await;
    running.calls.hear(CallEvent::Joined { me: peer("p1"), others: vec![peer("p2")] });
    running.until("Anna named", |state| state.name_of("p2").is_some()).await;
    let before = running.core.seen().len();
    running.act(Act::Say("  Hello there ".to_owned()));
    let state = running.until("said", |state| !state.chat.is_empty()).await;
    assert_eq!((state.chat[0].text.as_str(), state.chat[0].mine), ("Hello there", Some(Sent::Sent)));
    let sent = running.calls.call.data.lock().expect("data").clone();
    let envelope: serde_json::Value = serde_json::from_slice(&sent[0]).expect("the web's envelope");
    assert_eq!((envelope["type"].as_str(), envelope["message"].as_str()), (Some("message"), Some("Hello there")));
    assert!(envelope["id"].as_str().expect("an ID").starts_with("p1-"), "the ID is the sender's own");
    let theirs = meeting::chat_envelope("p2", b"Hi Jane", 5);
    // Another's packet carrying p2's message, and a reaction's topic: neither is a line. The call's events come in
    // order, so once p2's own message is a line, both were read before it.
    running.calls.hear(CallEvent::Data { from: "p3".to_owned(), topic: None, payload: meeting::chat_envelope("p2", b"forged", 6) });
    running.calls.hear(CallEvent::Data { from: "p2".to_owned(), topic: Some("emoji-reaction".to_owned()), payload: theirs.clone() });
    running.calls.hear(CallEvent::Data { from: "p2".to_owned(), topic: None, payload: theirs });
    running.until("heard", |state| state.chat.len() == 2).await;
    running.act(Act::Say("Last".to_owned()));
    let state = running.until("three lines", |state| state.chat.len() >= 3).await;
    let texts: Vec<&str> = state.chat.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["Hello there", "Hi Jane", "Last"]);
    assert_eq!(running.core.seen().len(), before, "chat asks Proton nothing");
    running.act(Act::Leave);
    running.ended().await;
}

#[tokio::test]
async fn leaving_from_the_lobby_ends_the_fork_and_joins_nothing() {
    let mut running = Running::start(Setup::default());
    running.until("in the lobby", |state| state.phase == Phase::Lobby).await;
    running.act(Act::Leave);
    let calls = Arc::clone(&running.calls);
    let (ending, seen, called) = running.ended().await;
    assert_eq!(ending, Ending::Left);
    let mut expected = shapes(&[&START, &AUTHENTICATE]);
    expected.push("DELETE core/v4/auth?Child=1".to_owned());
    assert_eq!(seen, expected);
    assert_eq!(called, ["start", "authenticate", "end"]);
    assert_eq!(calls.sockets.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn another_name_at_join_asks_for_the_token_again_once() {
    let mut running = Running::start(Setup::default());
    running.until("in the lobby", |state| state.phase == Phase::Lobby).await;
    running.act(Act::Join { name: "Jane (Cera)".to_owned(), microphone: false, camera: true });
    let state = running.until("in the meeting", |state| state.phase == Phase::In).await;
    assert_eq!((state.name.as_str(), state.microphone), ("Jane (Cera)", false));
    running.act(Act::Leave);
    let (_, seen, called) = running.ended().await;
    assert_eq!(called, ["start", "authenticate", "authenticate", "join", "leave", "end"]);
    assert_eq!(seen.len(), 17);
}

#[tokio::test]
async fn past_its_limits_a_meeting_stops_and_still_ends_its_fork() {
    let running = Running::start(Setup { limits: Limits { per_minute: 40, total: 5 }, ..Setup::default() });
    let (ending, seen, called) = running.ended().await;
    assert_eq!(ending, Ending::Stopped);
    assert_eq!(called, ["start", "authenticate", "end"]);
    assert_eq!(seen.iter().filter(|seen| seen.ends_with("(refused)")).count(), 1, "the first past the limit refused, nothing after: {seen:?}");
    assert_eq!(seen.last().map(String::as_str), Some("DELETE core/v4/auth?Child=1"), "the fork's end is never refused");
}

#[tokio::test]
async fn the_host_is_told_who_asks_by_its_kind_and_admits_or_denies() {
    let mut running = Running::start(Setup { waiting_room: true, host: true, names: vec![("p9".to_owned(), "Dee Fox")], ..Setup::default() });
    running.join().await;
    running.calls.hear(CallEvent::Joined { me: peer("p1"), others: Vec::new() });
    running.core.tell(CoreEvent::Asking { added: true, request: "r1".to_owned(), participant: "p9".to_owned() });
    running.core.tell(CoreEvent::Asking { added: true, request: "r2".to_owned(), participant: "p8".to_owned() });
    let state = running.until("named", |state| state.asking.iter().any(|asking| asking.name.as_deref() == Some("Dee Fox"))).await;
    assert_eq!(state.asking.len(), 2);
    running.act(Act::Admit("r1".to_owned()));
    running.act(Act::Deny("r2".to_owned()));
    running.until("answered", |state| state.asking.is_empty()).await;
    running.core.tell(CoreEvent::Asking { added: true, request: "r3".to_owned(), participant: "p7".to_owned() });
    running.until("asked", |state| state.asking.len() == 1).await;
    running.core.tell(CoreEvent::Asking { added: false, request: "r3".to_owned(), participant: "p7".to_owned() });
    running.until("gone", |state| state.asking.is_empty()).await;
    running.act(Act::Leave);
    let (_, _, called) = running.ended().await;
    assert_eq!(called.iter().filter(|call| **call == "admit").count(), 1);
    assert_eq!(called.iter().filter(|call| **call == "deny").count(), 1);
    assert!(called.iter().filter(|call| **call == "participants").count() <= 2, "{called:?}");
}

#[tokio::test]
async fn a_guest_waits_for_the_host_and_joins_once_let_in() {
    let mut running = Running::start(Setup { waiting_room: true, host: false, ..Setup::default() });
    running.until("in the lobby", |state| state.phase == Phase::Lobby).await;
    running.act(Act::Join { name: "Jane Doe".to_owned(), microphone: true, camera: true });
    running.until("in the meeting", |state| state.phase == Phase::In).await;
    running.act(Act::Leave);
    let (_, _, called) = running.ended().await;
    assert_eq!(called, ["start", "authenticate", "ask to join", "join after waiting", "leave", "end"]);
}

#[tokio::test]
async fn a_guest_turned_away_is_told_and_its_fork_ends() {
    let mut running = Running::start(Setup { waiting_room: true, host: false, admitted: false, ..Setup::default() });
    running.until("in the lobby", |state| state.phase == Phase::Lobby).await;
    running.act(Act::Join { name: "Jane Doe".to_owned(), microphone: true, camera: true });
    let (ending, _, called) = running.ended().await;
    assert_eq!(ending, Ending::NotAdmitted);
    assert_eq!(called, ["start", "authenticate", "ask to join", "cancel asking", "end"]);
}

#[tokio::test]
async fn a_call_the_host_ends_ends_the_meeting_and_its_fork() {
    let mut running = Running::start(Setup::default());
    running.join().await;
    running.calls.hear(CallEvent::Left { reason: "ROOM_DELETED".to_owned() });
    let (ending, seen, called) = running.ended().await;
    assert_eq!(ending, Ending::HostEnded);
    assert_eq!(called.last(), Some(&"end"));
    assert_eq!(seen.last().map(String::as_str), Some("DELETE core/v4/auth?Child=1"));
}
