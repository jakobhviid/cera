//! The composer over the wire (docs/design/mac.md, 3.2; ARCHITECTURE.md, "The wire"): a session per composer window,
//! kept by its connection, holding what GNOME's composer holds (the draft, its tokens, files, extras and save state)
//! and deciding what it decides, through the same rules (`cera_core::composer::window`, `recipients::typing`,
//! `save_pace`, `sending::flights`). The app's text view holds the live text: a keystroke is only said
//! ([`ToCore::ComposerTyped`]), and the document crosses when the save pace asks for it, on Send and on closing.
//!
//! The messages on their way and the drafts just discarded are the core's ([`Flying`]), said whole to every Mail app
//! (`FromCore::Flights`), each with its Undo; Undo opens the draft again in a composer through a route.
//!
//! What it asks of Proton is what GNOME's composer asks: opening a draft Proton has fetches it once, a save is the
//! SDK's queued save (none for what was saved last, and paced), the recipients' checks are the SDK's, a send and an
//! undo are one each (`tests/core/guard.rs`).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cera_wire::composer::{
    ComposerAnswer, ComposerFile, ComposerOffer, ComposerOpening, ComposerRequest, ComposerState, FieldTokens, Flight, FlightOffer,
    FreeCell, FreeDay, FreeWeek, MentionRow, RecipientField, RecipientRow, RecipientToken, SenderRow, TextLine, TextRun, TimePicking,
    Written,
};
use cera_wire::frame::Frame;
use cera_wire::hello::App;
use cera_wire::messages::{FromCore, Question, Route};
use tokio::sync::mpsc;

use super::Inner;
use crate::composer::lines::{Line, LineKind};
use crate::composer::window::{self, SaveState};
use crate::times::Purpose;
use crate::composer::{Document, Inline, Kept, KeptKind, Marks, Picture, Text};
use crate::core::OpenAccount;
use crate::drafts::{DraftFields, DraftFile, OpenDraft};
use crate::extras::{Expiry, ExpiryReach};
use crate::recipients::typing::{self, Completion};
use crate::recipients::{Address, Field, Token, Wanted};
use crate::save_pace::SavePace;
use crate::sending::flights::{self, Flights, Heard, Outgoing, Show, UndoNow};
use crate::sending::{Reply, ScheduleTimes, TakenBack};

/// How long a save is waited for before asking whether the account is offline (GNOME's composer's).
const PATIENCE: Duration = Duration::from_secs(3);
/// How long closing, discarding and the rest wait for the SDK's queue in the background.
const QUEUE_WAIT: Duration = Duration::from_secs(60);
/// How often the files are read again while one is on its way (GNOME's `FILES_EVERY`): the store, no request.
const FILES_EVERY: Duration = Duration::from_millis(700);
/// How long "Sent", and Undo's refusal, stay at the sidebar's foot.
const SAID_FOR: Duration = Duration::from_secs(4);

static NEXT: AtomicU64 = AtomicU64::new(1);

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn field_of(field: RecipientField) -> Field {
    match field {
        RecipientField::To => Field::To,
        RecipientField::Cc => Field::Cc,
        RecipientField::Bcc => Field::Bcc,
    }
}

fn slot(field: Field) -> usize {
    match field {
        Field::To => 0,
        Field::Cc => 1,
        Field::Bcc => 2,
    }
}

/// A connection's composers, by their number; dropped with the connection, each closing as its window would (the
/// draft kept as last saved, or thrown away when nothing is written). A Mail app's are counted in `Inner::sessions`
/// until each has closed, so a restart for an update knows when every draft is kept (`restart`).
pub(super) struct Sessions {
    open: Mutex<HashMap<u64, Arc<Session>>>,
    /// The service, for a restart's drafts; none counted where the connection is not a Mail app's.
    inner: Option<std::sync::Weak<Inner>>,
}

impl Sessions {
    /// The composers of a connection of `app` to `inner`.
    pub(super) fn new(inner: &Arc<Inner>, app: App) -> Self {
        let counted = app == App::Mail;
        if counted {
            inner.sessions.send_modify(|open| *open += 1);
        }
        Self { open: Mutex::default(), inner: counted.then(|| Arc::downgrade(inner)) }
    }

    fn get(&self, composer: u64) -> Option<Arc<Session>> {
        locked(&self.open).get(&composer).cloned()
    }

    fn take(&self, composer: u64) -> Option<Arc<Session>> {
        locked(&self.open).remove(&composer)
    }

    /// The person typed in `composer`: the save pace counts it, and asks for the document once a save is due.
    pub(super) fn typed(&self, composer: u64) {
        if let Some(session) = self.get(composer) {
            session.typed();
        }
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        let inner = self.inner.as_ref().and_then(std::sync::Weak::upgrade);
        // A restart for an update under way: each draft left is noted, to open again in the new version.
        let restarting = inner.as_ref().and_then(|inner| inner.restart_closing());
        let open: Vec<Arc<Session>> = locked(&self.open).drain().map(|(_, session)| session).collect();
        for session in open {
            session.stop();
            let counted = inner.as_ref().map(|inner| {
                inner.sessions.send_modify(|open| *open += 1);
                Arc::downgrade(inner)
            });
            let restarting = restarting.clone();
            // The app went without closing its windows: the draft as last saved, or gone if nothing is written.
            tokio::spawn(async move {
                let mut held = session.held.lock().await;
                let fields = held.fields();
                match restarting {
                    Some(closing) => {
                        if let Some(draft) = held.close_for_restart(fields).await {
                            closing.left(draft);
                        }
                    }
                    None => held.close(fields, None).await,
                }
                drop(held);
                if let Some(inner) = counted.and_then(|inner| inner.upgrade()) {
                    inner.sessions.send_modify(|open| *open = open.saturating_sub(1));
                }
            });
        }
        if let Some(inner) = inner {
            inner.sessions.send_modify(|open| *open = open.saturating_sub(1));
        }
    }
}

/// One composer.
struct Session {
    id: u64,
    out: mpsc::Sender<Frame>,
    held: tokio::sync::Mutex<Held>,
    pace: Mutex<Pacing>,
    /// The recipients' watch and the files' reading, stopped when the window goes.
    tasks: Mutex<Vec<tokio::task::AbortHandle>>,
}

struct Pacing {
    pace: SavePace,
    began: Instant,
    timer: Option<tokio::task::AbortHandle>,
}

impl Session {
    fn now(&self) -> Duration {
        locked(&self.pace).began.elapsed()
    }

    fn typed(self: &Arc<Self>) {
        let mut pacing = locked(&self.pace);
        let now = pacing.began.elapsed();
        let wait = pacing.pace.changed(now);
        if let Some(timer) = pacing.timer.take() {
            timer.abort();
        }
        let (out, composer) = (self.out.clone(), self.id);
        pacing.timer = Some(
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                if let Ok(frame) = Frame::of(&FromCore::ComposerWants { composer }) {
                    let _ = out.send(frame).await;
                }
            })
            .abort_handle(),
        );
    }

    fn stop(&self) {
        if let Some(timer) = locked(&self.pace).timer.take() {
            timer.abort();
        }
        for task in locked(&self.tasks).drain(..) {
            task.abort();
        }
    }

    async fn tell(&self, inner: &Inner) {
        let state = {
            let mut held = self.held.lock().await;
            // A reply has no ID until its first save; once it has one it is the same for the session.
            if held.draft_id.is_none() {
                held.draft_id = held.draft.id().await.ok();
            }
            held.state(inner)
        };
        if let Ok(frame) = Frame::of(&FromCore::ComposerState { composer: self.id, state }) {
            let _ = self.out.send(frame).await;
        }
    }
}

/// What a composer holds, as GNOME's `Composer` does.
struct Held {
    user_id: String,
    open: Arc<OpenAccount>,
    draft: Arc<OpenDraft>,
    began_here: bool,
    initial: Option<DraftFields>,
    initial_files: Vec<u64>,
    /// The kept blocks of the text as last given to the app, by the number its lines carry.
    kept: Vec<Kept>,
    wanted: [Vec<Wanted>; 3],
    tokens: [Vec<Token>; 3],
    subject: String,
    body: Document,
    files: Vec<DraftFile>,
    attaching: usize,
    save: SaveState,
    generation: u64,
    expiry: Expiry,
    week: Option<u64>,
    reach: ExpiryReach,
    /// The password's hint, while there is a password.
    password: Option<Option<String>>,
    plain: bool,
    public_key: bool,
    /// Request Read Receipt: the draft's flag, as Proton keeps it.
    read_receipt: bool,
    schedule: Option<ScheduleTimes>,
    sender: String,
    /// From's addresses, every open account's, under its label where there are two or more; none where From is not
    /// shown (one account with one address).
    senders: Vec<SenderRow>,
    completion: Arc<Completion>,
    /// The people the text mentioned at the last change, and those a mention put in To (`cera_core::mentions`): not
    /// kept with the draft, so a draft opened again keeps its recipients as they are.
    mentioned: Vec<Address>,
    added: crate::mentions::Added,
    /// The open accounts' cards' names, read once at the opening: a token is named by its card (the writing account's
    /// first), and Show Contact is in the menu of one that has a card.
    names: crate::card_names::CardNames,
    /// The writing account's booking pages, for Insert ▸ Booking Link: kept by the core, so none is asked for on a
    /// plan without them (`OpenAccount::composer_booking_pages`).
    bookings: Vec<crate::booking::BookingPage>,
    /// The week Insert ▸ Free Times… last showed, for the words its marks make.
    free_week: Option<crate::free_times::Week>,
    closed: bool,
    /// The draft's local ID, once it has one (`ComposerState::draft`).
    draft_id: Option<u64>,
}

impl Held {
    fn addresses(&self, field: Field) -> Vec<String> {
        self.wanted[slot(field)].iter().flat_map(|wanted| match wanted {
            Wanted::Person(address) => vec![address.email.clone()],
            Wanted::Group { members, .. } => members.iter().map(|member| member.email.clone()).collect(),
        }).collect()
    }

    fn fields(&self) -> DraftFields {
        DraftFields { to: self.addresses(Field::To), cc: self.addresses(Field::Cc), bcc: self.addresses(Field::Bcc), subject: self.subject.clone(), body: self.body.clone() }
    }

    fn nothing_written(&self, fields: &DraftFields) -> bool {
        window::nothing_written(fields, self.initial.as_ref(), &self.files, &self.initial_files, self.attaching)
    }

    /// What the app wrote taken in: the subject, and the text from its lines (a kept line its block as given).
    fn take(&mut self, written: &Written) {
        self.subject = written.subject.clone();
        self.body = Document::from_lines(&lines_from_wire(&written.lines, &self.kept));
    }

    fn can_send(&self) -> bool {
        (0..3).any(|at| self.wanted[at].iter().any(|wanted| typing::sendable(wanted, typing::token_for(wanted, &self.tokens[at]))))
    }

    fn state(&self, inner: &Inner) -> ComposerState {
        let now = flights::now();
        let zoned = jiff::Zoned::now();
        let clock = &*inner.serving.clock;
        let accounts = inner.accounts.borrow();
        let several = accounts.iter().filter(|served| served.open.is_some()).count() > 1;
        let label = accounts.iter().find(|served| served.account.user_id == self.user_id).map(|served| served.label.clone());
        let send = window::send_state(false, self.can_send(), window::files_hold_send(self.attaching, &self.files));
        let fields = Field::ALL
            .iter()
            .map(|&field| FieldTokens {
                field: match field {
                    Field::To => RecipientField::To,
                    Field::Cc => RecipientField::Cc,
                    Field::Bcc => RecipientField::Bcc,
                },
                tokens: self.wanted[slot(field)].iter().map(|wanted| token_row(wanted, &self.tokens[slot(field)], &self.names, &self.user_id, field)).collect(),
            })
            .collect();
        let schedule = self.schedule.map(|times| window::schedule_choices(&times, &zoned, clock)).unwrap_or_default();
        let chosen = window::expiry_choice(self.expiry, self.week);
        let mut expiration: Vec<ComposerOffer> = window::expiration_choices(&zoned, clock)
            .into_iter()
            .map(|choice| ComposerOffer { checked: chosen == Some(choice.key.as_str()), words: choice.words, act: "expire".into(), target: Some(choice.key), section: 0 })
            .collect();
        if self.expiry != Expiry::Never {
            expiration.push(ComposerOffer { words: window::REMOVE_EXPIRATION.into(), act: "remove-expiry".into(), target: None, section: 1, checked: false });
        }
        let pages: Vec<(String, String)> = self.bookings.iter().map(|page| (page.id.clone(), page.name().to_owned())).collect();
        let menu = window::menu_offers(false, self.expiry != Expiry::Never, &pages, &[])
            .into_iter()
            .enumerate()
            // The wire's menu is flat: Insert's items stand in its place (Booking Link where there is a page).
            .flat_map(|(section, offers)| {
                offers
                    .into_iter()
                    .flat_map(|offer| if offer.act == "insert" { offer.submenu.into_iter().flatten().collect() } else { vec![offer] })
                    .map(move |offer| (section, offer))
            })
            .filter(|(_, offer)| offer.act != "show-shortcuts")
            .map(|(section, offer)| ComposerOffer {
                checked: match offer.act {
                    "format" => offer.target.as_deref() == Some(if self.plain { "plain" } else { "rich" }),
                    "public-key" => self.public_key,
                    "read-receipt" => self.read_receipt,
                    _ => false,
                },
                words: offer.words,
                act: offer.act.to_owned(),
                target: offer.target,
                section: u32::try_from(section).unwrap_or_default(),
            })
            .collect();
        ComposerState {
            title: window::title(&self.subject, None),
            window_title: window::title(&self.subject, several.then_some(label.as_deref()).flatten()),
            subject: self.subject.clone(),
            draft: self.draft_id,
            account: self.user_id.clone(),
            sender: self.sender.clone(),
            senders: self.senders.clone(),
            fields,
            saved: self.save.words(),
            problem: self.save.problem(),
            can_send: send.allowed,
            send_tip: window::send_tip("⌘Return", &send),
            schedule: schedule.into_iter().map(|choice| ComposerOffer { words: choice.words, act: "schedule".into(), target: Some(choice.key), section: 0, checked: false }).collect(),
            expiration,
            expiry_button: window::expiry_button_words(self.expiry, now).map(|words| format!("Expires {words}")),
            expiry_line: (self.expiry != Expiry::Never).then(|| window::expiry_row_words(self.expiry, &self.reach, &zoned, clock)),
            password: self.password.is_some(),
            password_line: self.password.as_ref().map(|hint| window::password_row_words(hint.as_deref())),
            password_tip: window::password_tip(self.password.is_some()).to_owned(),
            password_about: window::PASSWORD_ABOUT.to_owned(),
            files: self.files.iter().filter(|file| !file.inline).map(|file| file_row(file, &self.sender)).collect(),
            plain: self.plain,
            menu,
        }
    }

    /// Closing's work, as GNOME's: an address typed is a token already (the app said Finish); the draft saved and
    /// kept, or thrown away when nothing is written in a draft begun here.
    async fn close(&mut self, fields: DraftFields, told: Option<Arc<Inner>>) {
        if self.closed {
            return;
        }
        self.closed = true;
        let draft = Arc::clone(&self.draft);
        let user_id = self.user_id.clone();
        // Counted as the core's work until the SDK's queue holds the discard or the save (`cera_core::settle`).
        let busy = draft.context().core_context().background_work().busy();
        if self.began_here && self.nothing_written(&fields) {
            tokio::spawn(async move {
                let discarding = draft.discard().await;
                drop(busy);
                if let Ok(pending) = discarding {
                    let _ = pending.done(QUEUE_WAIT).await;
                }
            });
            return;
        }
        tokio::spawn(async move {
            // Pictures deleted from the text leave the draft only now, so an undo could put one back until then.
            if let Err(error) = draft.detach_pictures_not_in(&fields.body).await {
                tracing::warn!(%error, "the pictures taken out of the text stayed on the draft");
            }
            let saving = draft.save(&fields).await;
            drop(busy);
            if let Ok(pending) = saving {
                let _ = pending.done(QUEUE_WAIT).await;
            }
            // Closed by the person: every Mail window says it was kept, with Open (maintainer, 2026-12-30).
            if let Some(inner) = told
                && let Ok(id) = draft.id().await
            {
                inner.flying.saved(&inner, user_id, id);
            }
        });
    }
}

impl Held {
    /// Closed for a restart for an update: as [`Held::close`] closes it, but waited for, at most
    /// [`super::restart::DRAFTS_PATIENCE`] for the SDK's queue, and with the draft it left (its account and local ID);
    /// none where nothing was written and it is thrown away.
    async fn close_for_restart(&mut self, fields: DraftFields) -> Option<crate::update_restart::DraftRef> {
        if self.closed {
            return None;
        }
        self.closed = true;
        let patience = super::restart::DRAFTS_PATIENCE;
        if self.began_here && self.nothing_written(&fields) {
            if let Ok(pending) = self.draft.discard().await {
                let _ = pending.done(patience).await;
            }
            return None;
        }
        if let Err(error) = self.draft.detach_pictures_not_in(&fields.body).await {
            tracing::warn!(%error, "the pictures taken out of the text stayed on the draft");
        }
        if let Ok(pending) = self.draft.save(&fields).await {
            let _ = pending.done(patience).await;
        }
        let id = self.draft.id().await.ok()?;
        Some(crate::update_restart::DraftRef { user_id: self.user_id.clone(), id })
    }
}

fn question(asked: window::Question) -> Question {
    Question { title: asked.title, words: asked.words, confirm: asked.confirm, cancel: asked.cancel, destructive: asked.destructive }
}

/// A question asked before going on, with its third way where it has one.
fn asked(asked: window::Question) -> ComposerAnswer {
    let (other_act, other) = asked.other.clone().map_or((None, None), |(act, words)| (Some(act), Some(words)));
    ComposerAnswer::Asked { question: question(asked), other, other_act }
}

fn token_row(wanted: &Wanted, tokens: &[Token], names: &crate::card_names::CardNames, account: &str, field: Field) -> RecipientToken {
    let token = typing::token_for(wanted, tokens);
    let protection = token.map_or(crate::recipients::Protection::Checking, Token::protection);
    let members = match token {
        Some(Token::Group { members, .. }) => members.clone(),
        _ => Vec::new(),
    };
    let named = |address: &Address| names.name(Some(account), &address.name, &address.email);
    let words = typing::token_words(wanted, &protection, &members, &named);
    let contact = matches!(wanted, Wanted::Person(address) if names.card_name(Some(account), &address.email).is_some());
    let others: Vec<Field> = Field::ALL.into_iter().filter(|other| *other != field).collect();
    let menu = typing::token_menu(matches!(wanted, Wanted::Group { .. }), contact, None, &others)
        .into_iter()
        .map(|entry| ComposerOffer { words: entry.words, act: entry.act.to_owned(), target: entry.target.map(str::to_owned), section: entry.section, checked: false })
        .collect();
    let copy = match wanted {
        Wanted::Person(address) => address.email.clone(),
        Wanted::Group { members, .. } => members.iter().map(|member| member.email.clone()).collect::<Vec<_>>().join(", "),
    };
    RecipientToken {
        menu,
        copy,
        title: words.title,
        tip: words.tip,
        spoken: words.spoken,
        look: words.look.to_owned(),
        email: match wanted {
            Wanted::Person(address) => Some(address.email.clone()),
            Wanted::Group { .. } => None,
        },
    }
}

fn file_row(file: &DraftFile, sender: &str) -> ComposerFile {
    let (_, look) = window::file_said(file);
    ComposerFile {
        id: file.id,
        name: file.name.clone(),
        size: crate::drafts::size_words(file.size),
        look: look.to_owned(),
        tip: Some(window::file_tip(file)),
        public_key: file.public_key,
        title: window::file_title(file, sender),
        spoken: window::file_spoken(file, sender),
    }
}

/// The text as the app's lines, each kept block numbered in `kept` (made afresh).
fn lines_to_wire(body: &Document, kept: &mut Vec<Kept>) -> Vec<TextLine> {
    kept.clear();
    let lines = body.lines();
    let markers = crate::composer::lines::markers(lines.iter().map(Line::shape));
    lines
        .into_iter()
        .zip(markers)
        .map(|(line, marker)| {
            let mut wire = TextLine { quote: line.quote, marker, runs: runs_to_wire(&line.content), ..TextLine::default() };
            match line.kind {
                LineKind::Paragraph { style } => {
                    wire.kind = "paragraph".into();
                    wire.style = style;
                }
                LineKind::Item { ordered, depth } => {
                    wire.kind = "item".into();
                    wire.ordered = ordered;
                    wire.depth = depth;
                }
                LineKind::Kept(block) => {
                    wire.kind = "kept".into();
                    wire.kept = u32::try_from(kept.len()).ok();
                    wire.kept_kind = Some(
                        match block.kind {
                            KeptKind::Quote => "quote",
                            KeptKind::Signature => "signature",
                            KeptKind::Footer => "footer",
                            KeptKind::Other => "other",
                        }
                        .into(),
                    );
                    wire.kept_text = block.text();
                    kept.push(block);
                }
            }
            wire
        })
        .collect()
}

fn runs_to_wire(content: &[Inline]) -> Vec<TextRun> {
    content
        .iter()
        .map(|inline| match inline {
            Inline::Text(text) => TextRun {
                text: text.text.clone(),
                bold: text.marks.bold,
                italic: text.marks.italic,
                underline: text.marks.underline,
                strike: text.marks.strike,
                link: text.link.clone(),
                ..TextRun::default()
            },
            Inline::Break => TextRun { brk: true, ..TextRun::default() },
            Inline::Picture(picture) => TextRun { picture: Some(picture.cid.clone()), ..TextRun::default() },
        })
        .collect()
}

/// The app's lines as the model's, a kept line its block as given (a number the session never gave is a paragraph).
fn lines_from_wire(lines: &[TextLine], kept: &[Kept]) -> Vec<Line> {
    lines
        .iter()
        .map(|line| {
            let kind = match line.kind.as_str() {
                "item" => LineKind::Item { ordered: line.ordered, depth: line.depth.min(8) },
                "kept" => match line.kept.and_then(|at| kept.get(at as usize)) {
                    Some(block) => LineKind::Kept(block.clone()),
                    None => LineKind::PARAGRAPH,
                },
                _ => LineKind::Paragraph { style: line.style.clone() },
            };
            Line { kind, quote: line.quote.min(8), content: runs_from_wire(&line.runs) }
        })
        .collect()
}

fn runs_from_wire(runs: &[TextRun]) -> Vec<Inline> {
    let mut content = Vec::new();
    for run in runs {
        if run.brk {
            content.push(Inline::Break);
        } else if let Some(cid) = &run.picture {
            content.push(Inline::Picture(Picture { cid: cid.clone(), alt: None }));
        } else if !run.text.is_empty() {
            // A line's text has no breaks or tabs of its own: each is a break, a tab a space.
            for (at, part) in run.text.split('\n').enumerate() {
                if at > 0 {
                    content.push(Inline::Break);
                }
                if !part.is_empty() {
                    let marks = Marks { bold: run.bold, italic: run.italic, underline: run.underline, strike: run.strike };
                    // Only the addresses the document holds (`window::link_address`).
                    let link = run.link.as_deref().and_then(window::link_address);
                    content.push(Inline::Text(Text { text: part.replace('\t', " "), marks, link }));
                }
            }
        }
    }
    content
}

/// The open account `user_id`, or the words why there is none.
fn open_account(inner: &Inner, user_id: Option<&str>) -> Result<(String, Arc<OpenAccount>), String> {
    let accounts = inner.accounts.borrow();
    let served = match user_id {
        Some(user_id) => accounts.iter().find(|served| served.account.user_id == user_id),
        None => accounts.iter().find(|served| served.open.is_some()),
    };
    match served {
        Some(served) => served.open.clone().map(|open| (served.account.user_id.clone(), open)).ok_or_else(|| crate::tray::sign_in_words(&served.label)),
        None => Err("Cera has no such account.".to_owned()),
    }
}

fn preferences(inner: &Inner) -> crate::preferences::Preferences {
    inner.serving.data.as_deref().map_or_else(crate::preferences::Preferences::default, |data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)))
}

fn refused(words: impl Into<String>) -> ComposerAnswer {
    ComposerAnswer::Refused { words: words.into() }
}

/// Answers one request of a connection's composers, and what the answer carries in the frame's tail (a picture's
/// bytes). A picture is read from the draft's own copy, which asks Proton nothing.
pub(super) async fn answer(inner: &Arc<Inner>, sessions: &Arc<Sessions>, out: &mpsc::Sender<Frame>, request: ComposerRequest, tail: Vec<u8>) -> (ComposerAnswer, Vec<u8>) {
    if let ComposerRequest::Picture { composer, cid } = &request {
        let Some(session) = sessions.get(*composer) else { return (refused("This message is no longer open."), Vec::new()) };
        let draft = session.held.lock().await.draft.clone();
        return match draft.picture(&format!("cid:{cid}")).await {
            Ok(loaded) => (ComposerAnswer::Picture { mime: loaded.mime, most: window::PICTURE_MOST }, loaded.data),
            Err(error) => (refused(error.to_string()), Vec::new()),
        };
    }
    (run(inner, sessions, out, request, tail).await, Vec::new())
}

/// Answers one request of a connection's composers; `tail` is an Attach's files.
pub(super) async fn run(inner: &Arc<Inner>, sessions: &Arc<Sessions>, out: &mpsc::Sender<Frame>, request: ComposerRequest, tail: Vec<u8>) -> ComposerAnswer {
    use ComposerRequest as R;
    let composer = match &request {
        R::Open { how } => return open(inner, sessions, out, how.clone()).await,
        R::Markers { lines } => {
            let shapes = lines.iter().map(|line| ((line.kind == "item").then_some((line.ordered, line.depth)), line.quote));
            return ComposerAnswer::Markers { markers: crate::composer::lines::markers(shapes) };
        }
        R::Link { typed } => return ComposerAnswer::Link { address: window::link_address(typed) },
        R::Backspace { text, link } => return ComposerAnswer::Kept { units: crate::mentions::kept_units(text, link.as_deref()) },
        R::Links { text } => {
            let found = crate::linkify::find(text)
                .into_iter()
                .map(|found| cera_wire::composer::LinkFound {
                    start: u32::try_from(text[..found.range.start].encode_utf16().count()).unwrap_or(u32::MAX),
                    end: u32::try_from(text[..found.range.end].encode_utf16().count()).unwrap_or(u32::MAX),
                    href: found.href,
                })
                .collect();
            return ComposerAnswer::Links { found };
        }
        R::Picture { .. } => return refused("A picture is asked for by its own call."),
        R::Flight { key, act } => return inner.flying.act(inner, *key, act).await,
        R::Save { composer, .. }
        | R::Type { composer, .. }
        | R::Take { composer, .. }
        | R::Mention { composer, .. }
        | R::Mentions { composer, .. }
        | R::Escape { composer, .. }
        | R::Finish { composer, .. }
        | R::Remove { composer, .. }
        | R::Move { composer, .. }
        | R::From { composer, .. }
        | R::Password { composer, .. }
        | R::RemovePassword { composer }
        | R::Expire { composer, .. }
        | R::RemoveExpiry { composer }
        | R::Pick { composer, .. }
        | R::Picked { composer, .. }
        | R::Send { composer, .. }
        | R::Discard { composer, .. }
        | R::Close { composer, .. }
        | R::Format { composer, .. }
        | R::PublicKey { composer, .. }
        | R::ReadReceipt { composer, .. }
        | R::Attach { composer, .. }
        | R::Detach { composer, .. }
        | R::Retry { composer, .. }
        | R::BookingLink { composer, .. }
        | R::FreeTimes { composer }
        | R::FreeTimesWords { composer, .. }
        | R::ShowContact { composer, .. } => *composer,
    };
    let Some(session) = sessions.get(composer) else { return refused("This message is no longer open.") };
    let answer = act(inner, sessions, &session, request, tail).await;
    if answer != ComposerAnswer::Gone {
        session.tell(inner).await;
    }
    answer
}

/// The way of answering a message that opens a new message with it attached, on the wire (`ComposerOpening::Reply`'s
/// `how`, a command's name).
pub(crate) const FORWARD_AS_ATTACHMENT: &str = "forward-as-attachment";

async fn open(inner: &Arc<Inner>, sessions: &Arc<Sessions>, out: &mpsc::Sender<Frame>, how: ComposerOpening) -> ComposerAnswer {
    let prefs = preferences(inner);
    let (user_id, open, began) = match &how {
        ComposerOpening::New { account, to, subject } => {
            let (user_id, open) = match open_account(inner, account.as_deref()) {
                Ok(found) => found,
                Err(words) => return refused(words),
            };
            let draft = match open.new_draft().await {
                Ok(draft) => draft,
                Err(error) => return refused(SaveState::CannotOpen(error.to_string()).words()),
            };
            let people: Vec<Wanted> = to.iter().filter_map(|to| crate::recipients::address(to)).map(Wanted::Person).collect();
            if !people.is_empty() {
                let _ = draft.set_recipients(Field::To, &people).await;
            }
            if !subject.is_empty() {
                let _ = draft.set_subject(subject).await;
            }
            (user_id, open, Some(draft))
        }
        ComposerOpening::Link { link } => {
            // A link from outside is read strictly, once, here (`outside::mailto`), and acts on nothing by itself: the
            // message opens for the person to send or throw away.
            let link = match crate::outside::mailto(link) {
                Ok(link) => link,
                Err(why) => return refused(why.words()),
            };
            let (user_id, open) = match open_account(inner, None) {
                Ok(found) => found,
                Err(words) => return refused(words),
            };
            match open.new_draft_from_link(&link).await {
                Ok(draft) => (user_id, open, Some(draft)),
                Err(error) => return refused(SaveState::CannotOpen(error.to_string()).words()),
            }
        }
        ComposerOpening::Share { title, text, link } => {
            // What another app shared is read strictly, once, here (`outside::share`), and acts on nothing by itself: the
            // message opens for the person to address, and send or throw away. Nothing is asked of Proton for it.
            let shared = match crate::outside::share(title, text, link) {
                Ok(shared) => shared,
                Err(why) => return refused(why.words()),
            };
            let (user_id, open) = match open_account(inner, None) {
                Ok(found) => found,
                Err(words) => return refused(words),
            };
            match open.new_draft_from_link(&shared).await {
                Ok(draft) => (user_id, open, Some(draft)),
                Err(error) => return refused(SaveState::CannotOpen(error.to_string()).words()),
            }
        }
        ComposerOpening::Reply { account, id, how } => {
            let (user_id, open) = match open_account(inner, Some(account)) {
                Ok(found) => found,
                Err(words) => return refused(words),
            };
            // Forward as Attachment (DESIGN.md, "Forward as Attachment, built on GNOME"): a new message with the message
            // attached as an `.eml`, nothing quoted, in a window of its own.
            let began = match how.as_str() {
                FORWARD_AS_ATTACHMENT => open.forward_as_attachment(*id).await,
                "reply-all" => open.reply_draft_with(*id, Reply::All, prefs.signature_in_replies).await,
                "forward" => open.reply_draft_with(*id, Reply::Forward, prefs.signature_in_replies).await,
                _ => open.reply_draft_with(*id, Reply::Sender, prefs.signature_in_replies).await,
            };
            match began {
                Ok(draft) => (user_id, open, Some(draft)),
                Err(error) => return refused(SaveState::CannotOpen(error.to_string()).words()),
            }
        }
        ComposerOpening::Draft { account, .. } => match open_account(inner, Some(account)) {
            Ok((user_id, open)) => (user_id, open, None),
            Err(words) => return refused(words),
        },
    };
    let began_here = began.is_some();
    let draft = match began {
        Some(draft) => draft,
        None => {
            let ComposerOpening::Draft { id, .. } = how else { unreachable!("only a draft is opened") };
            match open.open_draft(id).await {
                Ok(draft) => draft,
                Err(error) => return refused(SaveState::CannotOpen(error.to_string()).words()),
            }
        }
    };
    let draft = Arc::new(draft);
    let read = async {
        let fields = draft.fields().await?;
        let sender = draft.sender().await?;
        let plain = draft.writes_plain().await.unwrap_or(false);
        let mut tokens: [Vec<Token>; 3] = Default::default();
        for field in Field::ALL {
            tokens[slot(field)] = draft.tokens(field).await?;
        }
        let password = draft.password().await?;
        let expiry = draft.expiry().await?;
        Ok::<_, crate::mail::MailError>((fields, sender, plain, tokens, password, expiry))
    };
    let (fields, sender, plain, tokens, password, expiry) = match read.await {
        Ok(read) => read,
        Err(error) => return refused(SaveState::CannotOpen(error.to_string()).words()),
    };
    let served: Vec<(String, String, Arc<OpenAccount>)> =
        inner.accounts.borrow().iter().filter_map(|served| Some((served.account.user_id.clone(), served.label.clone(), served.open.clone()?))).collect();
    let mut senders = Vec::new();
    for (account, label, open) in &served {
        for address in open.sending_addresses().await.unwrap_or_default() {
            let shown = if address.name.trim().is_empty() { address.email.clone() } else { format!("{} <{}>", address.name, address.email) };
            senders.push(SenderRow { account: account.clone(), email: address.email, shown, group: (served.len() > 1).then(|| label.clone()) });
        }
    }
    if served.len() < 2 && senders.len() < 2 {
        senders.clear();
    }
    let accounts: Vec<Arc<OpenAccount>> = served.into_iter().map(|(_, _, open)| open).collect();
    let bookings = open.composer_booking_pages().await;
    let names = crate::card_names::CardNames::read(&accounts).await.with_save_in(prefs.save_contacts_in.clone());
    let suggestions = typing::merged_suggestions(&accounts, prefs.save_contacts_in.as_deref()).await;
    let times = open.schedule_times().await.ok();
    let files = draft.files().await.unwrap_or_default();
    let reach = draft.expiry_reach().await.unwrap_or_default();
    let public_key = files.iter().any(|file| file.is_public_key_of(&sender));
    let read_receipt = draft.requests_read_receipt().await.unwrap_or_default();
    let wanted = [0, 1, 2].map(|at| tokens[at].iter().map(typing::wanted_of).collect());
    let mut held = Held {
        user_id,
        open,
        draft: Arc::clone(&draft),
        began_here,
        initial: began_here.then(|| fields.clone()),
        initial_files: if began_here { files.iter().map(|file| file.id).collect() } else { Vec::new() },
        kept: Vec::new(),
        wanted,
        tokens,
        subject: fields.subject.clone(),
        body: fields.body.clone(),
        files,
        attaching: 0,
        save: if began_here { SaveState::Quiet } else { SaveState::Saved },
        generation: 0,
        expiry,
        week: None,
        reach,
        password: password.map(|password| password.hint),
        plain,
        public_key,
        read_receipt,
        schedule: times,
        sender,
        senders,
        completion: Arc::new(Completion::new(suggestions)),
        mentioned: crate::mentions::in_document(&fields.body),
        added: crate::mentions::Added::default(),
        names,
        bookings,
        free_week: None,
        closed: false,
        draft_id: None,
    };
    held.draft_id = draft.id().await.ok();
    let lines = lines_to_wire(&held.body, &mut held.kept);
    let state = held.state(inner);
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    let session = Arc::new(Session {
        id,
        out: out.clone(),
        held: tokio::sync::Mutex::new(held),
        pace: Mutex::new(Pacing { pace: SavePace::default(), began: Instant::now(), timer: None }),
        tasks: Mutex::new(Vec::new()),
    });
    watch(inner, &session, &draft);
    locked(&sessions.open).insert(id, session);
    ComposerAnswer::Opened { composer: id, state, lines }
}

/// Follows the SDK's checks of the draft's recipients, and its files while one is on its way, telling the app each
/// change; until the window goes.
fn watch(inner: &Arc<Inner>, session: &Arc<Session>, draft: &Arc<OpenDraft>) {
    let (weak, watched, serving) = (Arc::downgrade(session), Arc::clone(draft), Arc::downgrade(inner));
    let recipients = tokio::spawn(async move {
        let mut watch = watched.watch_recipients();
        while let Some(change) = watch.next().await {
            let (Some(session), Some(inner)) = (weak.upgrade(), serving.upgrade()) else { break };
            {
                let mut held = session.held.lock().await;
                if !Arc::ptr_eq(&held.draft, &watched) {
                    break;
                }
                for (field, tokens) in change {
                    held.tokens[slot(field)] = tokens;
                }
                if held.expiry != Expiry::Never {
                    held.reach = held.draft.expiry_reach().await.unwrap_or_default();
                }
            }
            session.tell(&inner).await;
        }
    });
    let (weak, serving) = (Arc::downgrade(session), Arc::downgrade(inner));
    let files = tokio::spawn(async move {
        loop {
            tokio::time::sleep(FILES_EVERY).await;
            let (Some(session), Some(inner)) = (weak.upgrade(), serving.upgrade()) else { break };
            let changed = {
                let mut held = session.held.lock().await;
                if !held.files.iter().any(|file| file.state.in_flight()) {
                    continue;
                }
                let files = held.draft.files().await.unwrap_or_default();
                let changed = files != held.files;
                held.files = files;
                changed
            };
            if changed {
                session.tell(&inner).await;
            }
        }
    });
    locked(&session.tasks).extend([recipients.abort_handle(), files.abort_handle()]);
}

async fn act(inner: &Arc<Inner>, sessions: &Arc<Sessions>, session: &Arc<Session>, request: ComposerRequest, tail: Vec<u8>) -> ComposerAnswer {
    use ComposerRequest as R;
    match request {
        R::Save { written, .. } => {
            let mut held = session.held.lock().await;
            held.take(&written);
            save(inner, session, &mut held);
            ComposerAnswer::Done
        }
        R::Type { field, text, .. } => {
            let mut held = session.held.lock().await;
            let field = field_of(field);
            let mut left = None;
            if let Some((found, rest)) = typing::typed(&text) {
                for address in found {
                    add(&mut held, field, Wanted::Person(address));
                }
                put_recipients(&held, field).await;
                left = Some(rest);
                drop(held);
                session.typed();
                held = session.held.lock().await;
            }
            let rows = choices(&held, field, left.as_deref().unwrap_or(&text));
            ComposerAnswer::Typed { text: left, rows }
        }
        R::Mention { query, .. } => {
            let choices = {
                let held = session.held.lock().await;
                let fields: Vec<(Field, Vec<String>)> = Field::ALL.iter().map(|&field| (field, held.addresses(field))).collect();
                crate::mentions::choices(&held.completion, &query, &fields)
            };
            let emails: Vec<String> = choices.iter().map(|choice| choice.email.clone()).collect();
            let pictures = mention_pictures(inner, &emails).await;
            let rows = choices
                .into_iter()
                .zip(pictures)
                .map(|(choice, picture)| {
                    let words = choice.words();
                    let (text, link) = crate::mentions::written(&choice);
                    let initials = Some(crate::initials::initials(&words.title)).filter(|initials| !initials.is_empty());
                    MentionRow { title: words.title, detail: words.detail, kind: words.kind.to_owned(), note: words.note, initials, picture, spoken: words.spoken, text, link }
                })
                .collect();
            ComposerAnswer::Mentioning { rows }
        }
        R::Mentions { written, .. } => {
            let mut held = session.held.lock().await;
            held.take(&written);
            follow_mentions(&mut held).await;
            drop(held);
            session.typed();
            ComposerAnswer::Done
        }
        R::Escape { in_window, written, .. } => {
            let mut held = session.held.lock().await;
            held.take(&written);
            let fields = held.fields();
            let empty = held.nothing_written(&fields);
            let how = match window::escape(in_window, held.began_here, empty) {
                window::Escape::Close => "close",
                window::Escape::CloseReply => "close-reply",
                window::Escape::Leave => "leave",
            };
            ComposerAnswer::Escaped { how: how.to_owned() }
        }
        R::Take { field, text, at, .. } => {
            let mut held = session.held.lock().await;
            let field = field_of(field);
            let rows = held.completion.choices(&text, &held.addresses(field), &groups(&held, field));
            let Some(choice) = rows.get(at as usize) else { return refused("That row is no longer listed.") };
            add(&mut held, field, choice.wanted());
            put_recipients(&held, field).await;
            drop(held);
            session.typed();
            ComposerAnswer::Typed { text: Some(String::new()), rows: Vec::new() }
        }
        R::Finish { field, text, .. } => {
            let mut held = session.held.lock().await;
            let field = field_of(field);
            let Some(address) = crate::recipients::address(&text) else { return ComposerAnswer::Typed { text: None, rows: Vec::new() } };
            add(&mut held, field, Wanted::Person(address));
            put_recipients(&held, field).await;
            drop(held);
            session.typed();
            ComposerAnswer::Typed { text: Some(String::new()), rows: Vec::new() }
        }
        R::Remove { field, at, edit, .. } => {
            let mut held = session.held.lock().await;
            let field = field_of(field);
            if (at as usize) >= held.wanted[slot(field)].len() {
                return refused("That recipient is no longer there.");
            }
            let gone = held.wanted[slot(field)].remove(at as usize);
            put_recipients(&held, field).await;
            drop(held);
            session.typed();
            let text = match (&gone, edit) {
                (Wanted::Person(address), true) => Some(typing::written(address)),
                _ => None,
            };
            ComposerAnswer::Typed { text, rows: Vec::new() }
        }
        R::Move { field, at, to, .. } => {
            let mut held = session.held.lock().await;
            let (field, to) = (field_of(field), field_of(to));
            if field == to || (at as usize) >= held.wanted[slot(field)].len() {
                return ComposerAnswer::Done;
            }
            let moving = held.wanted[slot(field)].remove(at as usize);
            if typing::adds(&moving, &held.addresses(to)) {
                held.wanted[slot(to)].push(moving);
            }
            put_recipients(&held, field).await;
            put_recipients(&held, to).await;
            drop(held);
            session.typed();
            ComposerAnswer::Done
        }
        R::From { account, email, written, .. } => {
            let mut held = session.held.lock().await;
            held.take(&written);
            let fields = held.fields();
            if account == held.user_id {
                match held.draft.change_sender(&email, &fields).await {
                    Ok(body) => {
                        let untouched = held.nothing_written(&fields);
                        held.body = body;
                        held.mentioned = crate::mentions::in_document(&held.body);
                        held.sender = email;
                        if untouched {
                            held.initial = Some(held.fields());
                        }
                        held.files = held.draft.files().await.unwrap_or_default();
                        let lines = lines_to_wire(&held.body.clone(), &mut held.kept);
                        drop(held);
                        session.typed();
                        ComposerAnswer::Body { lines }
                    }
                    Err(error) => {
                        held.save = SaveState::NotChanged(error.to_string());
                        ComposerAnswer::Done
                    }
                }
            } else {
                // Another account's address: a new draft there with what is written, the old one thrown away.
                let (user_id, open) = match open_account(inner, Some(&account)) {
                    Ok(found) => found,
                    Err(words) => return refused(words),
                };
                match open.new_draft_with(&email, &fields, held.plain).await {
                    Ok((draft, body)) => {
                        let old = std::mem::replace(&mut held.draft, Arc::new(draft));
                        tokio::spawn(async move {
                            if let Ok(pending) = old.discard().await {
                                let _ = pending.done(QUEUE_WAIT).await;
                            }
                        });
                        held.user_id = user_id;
                        held.open = open;
                        held.draft_id = None;
                        held.body = body;
                        held.mentioned = crate::mentions::in_document(&held.body);
                        held.sender = email;
                        held.began_here = true;
                        held.initial = None;
                        held.save = SaveState::Quiet;
                        for field in Field::ALL {
                            put_recipients(&held, field).await;
                        }
                        held.files = held.draft.files().await.unwrap_or_default();
                        held.schedule = held.open.schedule_times().await.ok();
                        held.bookings = held.open.composer_booking_pages().await;
                        let lines = lines_to_wire(&held.body.clone(), &mut held.kept);
                        let draft = Arc::clone(&held.draft);
                        drop(held);
                        for task in locked(&session.tasks).drain(..) {
                            task.abort();
                        }
                        watch(inner, session, &draft);
                        session.typed();
                        ComposerAnswer::Body { lines }
                    }
                    Err(error) => {
                        held.save = SaveState::NotMoved(error.to_string());
                        ComposerAnswer::Done
                    }
                }
            }
        }
        R::Password { password, again, hint, set, .. } => {
            let (said, allowed) = window::password_said(&password, &again);
            if !set || !allowed {
                return ComposerAnswer::Said { words: said.to_owned(), allowed };
            }
            let mut held = session.held.lock().await;
            let hint = Some(hint.trim().to_owned()).filter(|hint| !hint.is_empty());
            if let Err(error) = held.draft.set_password(&password, hint.as_deref()).await {
                return refused(error.to_string());
            }
            held.password = Some(hint);
            refresh_tokens(&mut held).await;
            drop(held);
            session.typed();
            ComposerAnswer::Done
        }
        R::RemovePassword { .. } => {
            let mut held = session.held.lock().await;
            if let Err(error) = held.draft.remove_password().await {
                return refused(error.to_string());
            }
            held.password = None;
            refresh_tokens(&mut held).await;
            drop(held);
            session.typed();
            ComposerAnswer::Done
        }
        R::Expire { key, .. } => {
            let now = flights::now();
            if key == "custom" {
                let held = session.held.lock().await;
                let chosen = match held.expiry {
                    Expiry::At(at) => Some(at),
                    _ => None,
                };
                return picking(Purpose::Expiration, Purpose::Expiration.suggested(chosen, now));
            }
            let Some(expiry) = window::expiry_of(&key, now) else { return refused("Cera has no such expiration.") };
            let mut held = session.held.lock().await;
            if let Expiry::At(at) = expiry {
                held.week = Some(at);
            }
            set_expiry(&mut held, expiry).await
        }
        R::RemoveExpiry { .. } => {
            let mut held = session.held.lock().await;
            set_expiry(&mut held, Expiry::Never).await
        }
        R::Pick { purpose, at, .. } => {
            let Some(picking) = purpose_of(&purpose) else { return refused("Cera has no such time to choose.") };
            let zoned = jiff::Zoned::now();
            match picking.check(at, flights::now()) {
                Ok(()) => ComposerAnswer::Said { words: picking.said(at, &zoned, &*inner.serving.clock), allowed: true },
                Err(why) => ComposerAnswer::Said { words: why.to_owned(), allowed: false },
            }
        }
        R::Picked { purpose, at, written, anyway, .. } => {
            let Some(picking) = purpose_of(&purpose) else { return refused("Cera has no such time to choose.") };
            if let Err(why) = picking.check(at, flights::now()) {
                return refused(why);
            }
            match picking {
                Purpose::Expiration => {
                    let mut held = session.held.lock().await;
                    held.take(&written);
                    set_expiry(&mut held, Expiry::At(at)).await
                }
                Purpose::ScheduleSend => send(inner, sessions, session, Some(at), written, anyway).await,
                Purpose::Snooze => refused("Cera has no such time to choose."),
            }
        }
        R::Send { schedule, written, anyway, .. } => {
            let at = match schedule.as_deref() {
                None => None,
                Some(key) => {
                    let times = session.held.lock().await.schedule;
                    let Some(times) = times else { return refused("Proton's times to schedule at are not known yet.") };
                    match key {
                        "tomorrow" => Some(times.tomorrow),
                        "monday" => match times.monday {
                            Some(monday) => Some(monday),
                            None => return refused("Cera has no such time to schedule at."),
                        },
                        "custom" if times.custom => return picking(Purpose::ScheduleSend, Purpose::ScheduleSend.suggested(None, flights::now())),
                        _ => return refused("Cera has no such time to schedule at."),
                    }
                }
            };
            send(inner, sessions, session, at, written, anyway).await
        }
        R::Discard { written, .. } => {
            let Some(session) = sessions.take(session.id) else { return ComposerAnswer::Gone };
            session.stop();
            let mut held = session.held.lock().await;
            held.take(&written);
            let fields = held.fields();
            let empty = held.nothing_written(&fields);
            held.closed = true;
            let draft = Arc::clone(&held.draft);
            if window::discard_shows_undo(draft.at_proton(), held.began_here, empty) {
                if let Err(error) = draft.write_fields_unsaved(&fields).await {
                    tracing::warn!(%error, "what was written since the last save was not kept for Undo");
                }
                let id = draft.id().await.ok();
                inner.flying.discarded(inner, held.user_id.clone(), draft, id);
            } else {
                tokio::spawn(async move {
                    if let Ok(pending) = draft.discard().await {
                        let _ = pending.done(QUEUE_WAIT).await;
                    }
                });
            }
            ComposerAnswer::Gone
        }
        R::Close { written, quiet, .. } => {
            let Some(session) = sessions.take(session.id) else { return ComposerAnswer::Gone };
            session.stop();
            let mut held = session.held.lock().await;
            held.take(&written);
            let fields = held.fields();
            held.close(fields, (!quiet).then(|| Arc::clone(inner))).await;
            ComposerAnswer::Gone
        }
        R::Format { plain, written, anyway, .. } => {
            let mut held = session.held.lock().await;
            held.take(&written);
            if plain == held.plain {
                return ComposerAnswer::Done;
            }
            let fields = held.fields();
            let untouched = held.nothing_written(&fields);
            if !anyway && let Some(asked) = window::plain_question(plain, &held.body.plain_loss(), untouched) {
                return self::asked(asked);
            }
            match held.draft.set_plain(plain, &fields).await {
                Ok(body) => {
                    held.body = body;
                    held.mentioned = crate::mentions::in_document(&held.body);
                    held.plain = plain;
                    if untouched {
                        held.initial = Some(held.fields());
                    }
                    held.files = held.draft.files().await.unwrap_or_default();
                    let lines = lines_to_wire(&held.body.clone(), &mut held.kept);
                    drop(held);
                    session.typed();
                    ComposerAnswer::Body { lines }
                }
                Err(error) => refused(error.to_string()),
            }
        }
        R::PublicKey { on, .. } => {
            let mut held = session.held.lock().await;
            if let Err(error) = held.draft.set_public_key(on).await {
                return refused(error.to_string());
            }
            held.public_key = on;
            held.files = held.draft.files().await.unwrap_or_default();
            ComposerAnswer::Done
        }
        R::ReadReceipt { on, .. } => {
            let mut held = session.held.lock().await;
            if let Err(error) = held.draft.request_read_receipt(on).await {
                return refused(error.to_string());
            }
            held.read_receipt = on;
            ComposerAnswer::Done
        }
        R::ShowContact { field, at, .. } => {
            let (wanted, accounts, user_id, save_in) = {
                let held = session.held.lock().await;
                let wanted = held.wanted[slot(field_of(field))].get(at as usize).cloned();
                let accounts: Vec<Arc<OpenAccount>> = inner.accounts.borrow().iter().filter_map(|served| served.open.clone()).collect();
                (wanted, accounts, held.user_id.clone(), preferences(inner).save_contacts_in)
            };
            let Some(Wanted::Person(address)) = wanted else { return refused("That is not a person.") };
            // The store's own read of the cards: asks Proton nothing.
            let across = crate::person_card::read_across(accounts, Some(&user_id), save_in.as_deref(), &address.email).await;
            match across.photo {
                Some((account, id)) => {
                    inner.route(App::Contacts, Route::ShowContact { card: format!("{}/{id}", account.user_id), edit: false });
                    ComposerAnswer::Done
                }
                None => refused("That person is not in your contacts."),
            }
        }
        R::Attach { names, sizes, inline, .. } => attach(session, names, sizes, inline, tail).await,
        R::Detach { file, .. } => {
            let mut held = session.held.lock().await;
            let was_key = held.files.iter().any(|known| known.id == file && known.is_public_key_of(&held.sender));
            if was_key {
                let _ = held.draft.set_public_key(false).await;
                held.public_key = false;
            } else if let Err(error) = held.draft.detach(file).await {
                return refused(error.to_string());
            }
            held.files = held.draft.files().await.unwrap_or_default();
            drop(held);
            session.typed();
            ComposerAnswer::Done
        }
        R::Retry { file, .. } => {
            let mut held = session.held.lock().await;
            if let Err(error) = held.draft.retry(file).await {
                return refused(error.to_string());
            }
            held.files = held.draft.files().await.unwrap_or_default();
            ComposerAnswer::Done
        }
        R::BookingLink { page, .. } => {
            let held = session.held.lock().await;
            let Some(found) = held.bookings.iter().find(|found| found.id == page) else { return refused("That booking page is not there.") };
            // The web composer's line (`insert_line`): in rich text the page's name linked to it, in plain text its link.
            let (lead, name, link) = found.insert_line();
            let runs = if held.plain {
                vec![TextRun { text: format!("{lead} {link}"), ..TextRun::default() }]
            } else {
                vec![TextRun { text: format!("{lead} "), ..TextRun::default() }, TextRun { text: name.to_owned(), link: Some(link.to_owned()), ..TextRun::default() }]
            };
            ComposerAnswer::Insert { runs }
        }
        R::FreeTimes { .. } => {
            let open = Arc::clone(&session.held.lock().await.open);
            let week = open.free_times_week(&jiff::Zoned::now()).await;
            let kept = week.clone();
            let clock = &free_clock(&inner.serving.clock, &week);
            let said = |day: usize, cell: usize, marked: bool| crate::free_times::cell_said(&week, day, cell, marked, clock);
            let shown = ComposerAnswer::Week {
                week: FreeWeek {
                    title: "Free Times".into(),
                    note: format!("Shaded: busy in your calendars. Times in {}.", crate::calendar_window::city_of(week.zone.iana_name().unwrap_or("UTC"))),
                    accept: "Insert".into(),
                    cancel: "Cancel".into(),
                    hours: (0..crate::free_times::CELLS).map(|cell| if cell % 2 == 0 { clock(crate::free_times::cell_start(cell)) } else { String::new() }).collect(),
                    days: week
                        .days
                        .iter()
                        .enumerate()
                        .map(|(day, date)| FreeDay {
                            heading: date.strftime("%a %-d").to_string(),
                            cells: week.cells[day]
                                .iter()
                                .enumerate()
                                .map(|(cell, state)| FreeCell {
                                    state: match state {
                                        crate::free_times::Cell::Free => "free",
                                        crate::free_times::Cell::Busy => "busy",
                                        crate::free_times::Cell::Past => "past",
                                    }
                                    .into(),
                                    said: said(day, cell, false),
                                    said_marked: said(day, cell, true),
                                })
                                .collect(),
                        })
                        .collect(),
                },
            };
            session.held.lock().await.free_week = Some(kept);
            shown
        }
        R::FreeTimesWords { marked, insert, .. } => {
            let held = session.held.lock().await;
            let Some(week) = held.free_week.as_ref() else { return refused("Free Times is not open.") };
            let clock = &free_clock(&inner.serving.clock, week);
            let words = crate::free_times::words(&crate::free_times::slots(week, &marked), &week.zone, clock);
            if !insert {
                return ComposerAnswer::Said { allowed: words.is_some(), words: words.unwrap_or_default() };
            }
            match words {
                Some(words) => ComposerAnswer::Insert { runs: vec![TextRun { text: words, ..TextRun::default() }] },
                None => refused("Mark the times to offer first."),
            }
        }
        R::Open { .. } | R::Markers { .. } | R::Link { .. } | R::Links { .. } | R::Backspace { .. } | R::Picture { .. } | R::Flight { .. } => ComposerAnswer::Done,
    }
}

/// The Mac's clock (which reads a moment) as the week's cells need it (which read a time of day): the time on the
/// week's first day, in its zone.
fn free_clock<'a>(clock: &'a crate::remote::Clock, week: &'a crate::free_times::Week) -> impl Fn(jiff::civil::Time) -> String + 'a {
    move |time| {
        let day = week.days.first().copied().unwrap_or_else(|| jiff::Zoned::now().date());
        match day.to_datetime(time).to_zoned(week.zone.clone()) {
            Ok(moment) => clock(&moment),
            Err(_) => time.strftime("%H:%M").to_string(),
        }
    }
}

/// The purpose a composer's time dialog was opened for, by the word the wire gives it.
fn purpose_of(purpose: &str) -> Option<Purpose> {
    Purpose::of_wire(purpose).filter(|purpose| *purpose != Purpose::Snooze)
}

fn picking(purpose: Purpose, suggested: u64) -> ComposerAnswer {
    ComposerAnswer::Picking {
        picking: TimePicking { purpose: purpose.wire().into(), heading: purpose.heading().into(), accept: purpose.accept().into(), suggested },
    }
}

/// To follows the mentions of the text (`cera_core::mentions::Added`), as GNOME's composer does after each edit: a person
/// newly mentioned who is no recipient goes in To; one no longer mentioned, whom a mention put there, leaves it.
async fn follow_mentions(held: &mut Held) {
    let now = crate::mentions::in_document(&held.body);
    if held.mentioned == now {
        return;
    }
    let before = std::mem::replace(&mut held.mentioned, now.clone());
    let to = held.addresses(Field::To);
    let recipients: Vec<String> = Field::ALL.iter().flat_map(|&field| held.addresses(field)).collect();
    let change = held.added.follow(&before, &now, &to, &recipients);
    if change.is_empty() {
        return;
    }
    for person in change.add {
        add(held, Field::To, Wanted::Person(person));
    }
    for email in change.remove {
        held.wanted[slot(Field::To)].retain(|wanted| !matches!(wanted, Wanted::Person(person) if person.email.eq_ignore_ascii_case(&email)));
    }
    put_recipients(held, Field::To).await;
}

fn groups(held: &Held, field: Field) -> Vec<String> {
    held.wanted[slot(field)]
        .iter()
        .filter_map(|wanted| match wanted {
            Wanted::Group { name, .. } => Some(name.clone()),
            Wanted::Person(_) => None,
        })
        .collect()
}

fn choices(held: &Held, field: Field, text: &str) -> Vec<RecipientRow> {
    held.completion
        .choices(text, &held.addresses(field), &groups(held, field))
        .iter()
        .map(|choice| {
            let words = choice.words();
            RecipientRow { title: words.title, detail: words.detail, kind: words.kind.to_owned(), spoken: words.spoken }
        })
        .collect()
}

fn add(held: &mut Held, field: Field, wanted: Wanted) {
    if typing::adds(&wanted, &held.addresses(field)) {
        held.wanted[slot(field)].push(wanted);
    }
}

/// The field's tokens on the draft, at once and with no request: the SDK checks a new address in the background.
async fn put_recipients(held: &Held, field: Field) {
    if let Err(error) = held.draft.set_recipients(field, &held.wanted[slot(field)]).await {
        tracing::warn!(%error, "the recipients could not be put on the draft");
    }
}

/// Every token as the draft has it now: a password set or taken off changes what outside recipients get.
async fn refresh_tokens(held: &mut Held) {
    for field in Field::ALL {
        if let Ok(tokens) = held.draft.tokens(field).await {
            held.tokens[slot(field)] = tokens;
        }
    }
    if held.expiry != Expiry::Never {
        held.reach = held.draft.expiry_reach().await.unwrap_or_default();
    }
}

async fn set_expiry(held: &mut Held, expiry: Expiry) -> ComposerAnswer {
    if let Err(error) = held.draft.set_expiry(expiry).await {
        return refused(error.to_string());
    }
    held.expiry = expiry;
    held.reach = if expiry == Expiry::Never { ExpiryReach::default() } else { held.draft.expiry_reach().await.unwrap_or_default() };
    ComposerAnswer::Done
}

/// A save now, through the SDK's queue, its state told as it goes: a draft begun here with nothing written is not
/// saved, and a save of what was saved last asks nothing (`OpenDraft::save`).
fn save(inner: &Arc<Inner>, session: &Arc<Session>, held: &mut Held) {
    let fields = held.fields();
    if held.began_here && !held.draft.at_proton() && held.nothing_written(&fields) {
        return;
    }
    let now = session.now();
    locked(&session.pace).pace.saved(now);
    held.generation += 1;
    let generation = held.generation;
    held.save = SaveState::Saving;
    let (draft, weak, serving) = (Arc::clone(&held.draft), Arc::downgrade(session), Arc::downgrade(inner));
    // Counted as the core's work from here until the SDK's queue holds the save, which counts it from there
    // (`cera_core::settle`): the task may start after a count has looked.
    let busy = held.draft.context().core_context().background_work().busy();
    tokio::spawn(async move {
        let saving = draft.save(&fields).await;
        drop(busy);
        let said = match saving {
            Err(error) => SaveState::Failed(error.to_string()),
            Ok(mut pending) => loop {
                match pending.settled(PATIENCE).await {
                    Some(Ok(())) => break SaveState::Saved,
                    Some(Err(error)) => {
                        // Tried again at the next change.
                        draft.forget_saved();
                        break SaveState::Failed(error.to_string());
                    }
                    None if !draft.online() => {
                        if let (Some(session), Some(inner)) = (weak.upgrade(), serving.upgrade()) {
                            let mut held = session.held.lock().await;
                            if held.generation == generation {
                                held.save = SaveState::Offline;
                                drop(held);
                                session.tell(&inner).await;
                            }
                        }
                    }
                    None => {}
                }
            },
        };
        let (Some(session), Some(inner)) = (weak.upgrade(), serving.upgrade()) else { return };
        let mut held = session.held.lock().await;
        if held.generation == generation {
            held.save = said;
            drop(held);
            session.tell(&inner).await;
        }
    });
}

async fn send(inner: &Arc<Inner>, sessions: &Arc<Sessions>, session: &Arc<Session>, at: Option<u64>, written: Written, anyway: bool) -> ComposerAnswer {
    let mut held = session.held.lock().await;
    held.take(&written);
    let state = window::send_state(false, held.can_send(), window::files_hold_send(held.attaching, &held.files));
    if !state.allowed {
        return refused(window::send_tip("⌘Return", &state));
    }
    if !anyway && let Some(asked) = window::unexpiring_question(held.expiry, &held.reach.unreached) {
        return self::asked(asked);
    }
    if anyway {
        held.draft.accept_unexpiring(&held.reach.unreached);
    }
    let fields = held.fields();
    held.closed = true;
    let outgoing = Outgoing { user_id: held.user_id.clone(), open: Arc::clone(&held.open), draft: Arc::clone(&held.draft), subject: fields.subject.clone() };
    let draft = Arc::clone(&held.draft);
    drop(held);
    sessions.take(session.id);
    session.stop();
    let queued = async move {
        match at {
            Some(at) => draft.schedule(&fields, at).await,
            None => draft.send_now(&fields).await,
        }
    };
    inner.flying.start(inner, outgoing, at, queued);
    ComposerAnswer::Gone
}

async fn attach(session: &Arc<Session>, names: Vec<String>, sizes: Vec<u64>, inline: bool, tail: Vec<u8>) -> ComposerAnswer {
    if names.len() != sizes.len() || sizes.iter().sum::<u64>() != tail.len() as u64 {
        return refused("The files did not come whole.");
    }
    let mut held = session.held.lock().await;
    let adding: Vec<(String, u64)> = names.iter().cloned().zip(sizes.iter().copied()).collect();
    if let Err(refusal) = crate::drafts::room_for(&held.files, &adding) {
        return refused(refusal.to_string());
    }
    let folder = std::env::temp_dir().join(format!("cera-attaching-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
    if let Err(error) = std::fs::create_dir_all(&folder) {
        return refused(format!("The files could not be read: {error}"));
    }
    held.attaching += names.len();
    let mut at = 0usize;
    let mut answer = ComposerAnswer::Done;
    for (name, size) in names.iter().zip(sizes) {
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        let bytes = &tail[at..at + size];
        at += size;
        // Its own name, never a path.
        let name = std::path::Path::new(name).file_name().map_or_else(|| "file".into(), |name| name.to_string_lossy().into_owned());
        let path = folder.join(&name);
        let attached = match std::fs::write(&path, bytes) {
            Err(error) => Err(error.to_string()),
            Ok(()) if inline && names.len() == 1 => held.draft.attach_picture(&path).await.map(|(cid, _)| Some(cid)).map_err(|error| error.to_string()),
            Ok(()) => held.draft.attach(&path).await.map(|_| None).map_err(|error| error.to_string()),
        };
        held.attaching -= 1;
        match attached {
            Ok(Some(cid)) => answer = ComposerAnswer::Insert { runs: vec![TextRun { picture: Some(cid), ..TextRun::default() }] },
            Ok(None) => {}
            Err(problem) => answer = refused(format!("{name} was not attached: {problem}")),
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
    held.files = held.draft.files().await.unwrap_or_default();
    drop(held);
    session.typed();
    answer
}

/// The messages on their way and the drafts just discarded, kept once for every Mail app.
#[derive(Default)]
pub(super) struct Flying {
    flights: Mutex<Flights<Outgoing>>,
    rows: Mutex<BTreeMap<u64, Flight>>,
    discards: Mutex<HashMap<u64, Discarded>>,
    /// The draft each row opens, by its key: a send Proton refused, a draft closed and kept.
    drafts: Mutex<HashMap<u64, (String, u64)>>,
}

/// The pictures Mail's lists drew for senders, by address, kept in memory as they are answered (`contacts_files::
/// sender_pictures`) so an @mention's rows can draw what the lists drew (DESIGN.md: the contact's photo, else what the
/// lists drew for the address, else initials) without asking Proton for anything. Bounded.
#[derive(Default)]
pub(super) struct Drawn(Mutex<HashMap<String, Vec<u8>>>);

impl Drawn {
    /// The most addresses kept; a full memory forgets all and fills again, since a list draws its rows anew.
    const MOST: usize = 500;

    pub(super) fn remember(&self, address: &str, picture: &[u8]) {
        let mut held = locked(&self.0);
        if held.len() >= Self::MOST {
            held.clear();
        }
        held.insert(address.trim().to_lowercase(), picture.to_vec());
    }

    fn of(&self, address: &str) -> Option<Vec<u8>> {
        locked(&self.0).get(&address.trim().to_lowercase()).cloned()
    }
}

/// The pictures of `emails` for an @mention's rows, in order: the contact's photo from the card that holds the address
/// in any open account (the account chosen in Save Contacts In first), else what the lists drew for it, else none (the
/// initials). The stores and memory only: nothing is asked of Proton.
async fn mention_pictures(inner: &Arc<Inner>, emails: &[String]) -> Vec<Option<String>> {
    use base64::Engine as _;
    let mut accounts: Vec<Arc<OpenAccount>> = inner.accounts.borrow().iter().filter_map(|served| served.open.clone()).collect();
    let save_in = inner.serving.data.as_ref().and_then(|data| crate::preferences::Preferences::load(&data.join(crate::preferences::FILE)).save_contacts_in);
    crate::save_in::lookup_order(&mut accounts, |account| account.user_id.as_str(), None, save_in.as_deref());
    let mut contacts = Vec::new();
    for account in &accounts {
        contacts.push(account.contacts().await.unwrap_or_default());
    }
    let mut found = Vec::new();
    for email in emails {
        let mut bytes = None;
        for (account, rows) in accounts.iter().zip(&contacts) {
            if let Some(row) = rows.iter().find(|row| row.emails.iter().any(|known| known.trim().eq_ignore_ascii_case(email)))
                && let Some(photo) = account.stored_contact_picture(row.id).await
            {
                bytes = Some(photo);
                break;
            }
        }
        let bytes = bytes.or_else(|| inner.drawn.of(email));
        found.push(bytes.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)));
    }
    found
}

/// A draft discarded, held for [`window::DISCARD_UNDO`] before it goes.
struct Discarded {
    user_id: String,
    draft: Arc<OpenDraft>,
    id: Option<u64>,
}

/// Discards' keys, above any flight's.
const DISCARD_KEYS: u64 = 1 << 40;

impl Flying {
    /// Whether a message is on its way and not waiting for the network: a restart for an update waits for it.
    pub(super) fn in_flight(&self) -> bool {
        locked(&self.flights).in_flight()
    }

    /// What every Mail app is told, now.
    pub(super) fn rows(&self) -> Vec<Flight> {
        locked(&self.rows).values().cloned().collect()
    }

    fn show(&self, inner: &Inner, key: u64, row: Option<Flight>) {
        {
            let mut rows = locked(&self.rows);
            match row {
                Some(row) => rows.insert(key, row),
                None => rows.remove(&key),
            };
        }
        // A flight that changed may be what a restart for an update waits for.
        inner.busy_changed.notify_one();
        let Ok(frame) = Frame::of(&FromCore::Flights { flights: self.rows() }) else { return };
        let open: Vec<mpsc::Sender<Frame>> = inner.routes().open.iter().filter(|(_, app, _)| *app == App::Mail).map(|(_, _, sender)| sender.clone()).collect();
        for sender in open {
            let frame = frame.clone();
            tokio::spawn(async move {
                let _ = sender.send(frame).await;
            });
        }
    }

    /// Whether a flight or a discard offers Undo now: ⌘Z takes it back before anything else.
    pub(super) fn newest_undo(&self) -> Option<u64> {
        locked(&self.rows).iter().rev().find(|(_, row)| row.offers.iter().any(|offer| offer.act == "undo")).map(|(key, _)| *key)
    }

    fn start(&self, inner: &Arc<Inner>, outgoing: Outgoing, at: Option<u64>, queued: impl std::future::Future<Output = Result<crate::sending::Sending, crate::mail::MailError>> + Send + 'static) {
        let (key, stopped) = locked(&self.flights).start(outgoing, at);
        self.sending(inner, key, false);
        let (tell, mut told) = mpsc::unbounded_channel::<Heard>();
        tokio::spawn(flights::follow(queued, stopped, move |heard| {
            let _ = tell.send(heard);
        }));
        let serving = Arc::downgrade(inner);
        tokio::spawn(async move {
            while let Some(heard) = told.recv().await {
                let Some(inner) = serving.upgrade() else { break };
                inner.flying.heard(&inner, key, heard);
            }
        });
    }

    fn sending(&self, inner: &Inner, key: u64, offline: bool) {
        let scheduled = locked(&self.flights).get(key).map(|flight| flight.at.is_some());
        let Some(scheduled) = scheduled else { return };
        let words = flights::sending_title(offline, scheduled).to_owned();
        self.show(inner, key, Some(Flight { key, words, problem: false, offers: vec![FlightOffer { title: "Undo".into(), act: "undo".into() }] }));
    }

    fn heard(&self, inner: &Arc<Inner>, key: u64, heard: Heard) {
        let shown = locked(&self.flights).heard(key, heard, flights::now());
        match shown {
            Show::Nothing | Show::Queued { undo: false, .. } => {}
            Show::Queued { undo: true, .. } => {
                let (inner, key) = (Arc::clone(inner), key);
                tokio::spawn(async move { inner.flying.undo(&inner, key).await });
            }
            Show::Sending { offline } => self.sending(inner, key, offline),
            Show::Scheduled { at } => {
                let when = window::schedule_words(at, &jiff::Zoned::now(), &*inner.serving.clock);
                self.show(inner, key, Some(Flight { key, words: flights::scheduled_title(&when), problem: false, offers: vec![FlightOffer { title: "Undo".into(), act: "undo".into() }] }));
                let serving = Arc::downgrade(inner);
                tokio::spawn(async move {
                    tokio::time::sleep(flights::SCHEDULED_SHOWN).await;
                    if let Some(inner) = serving.upgrade() {
                        inner.flying.land(&inner, key);
                    }
                });
            }
            Show::Sent { left } => {
                let serving = Arc::downgrade(inner);
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(left)).await;
                    let Some(inner) = serving.upgrade() else { return };
                    if locked(&inner.flying.flights).land(key).is_none() {
                        return;
                    }
                    inner.flying.say_for_a_while(&inner, key, flights::SENT.to_owned(), false);
                });
            }
            Show::Failed { why, retry, draft, .. } => {
                let mut offers = Vec::new();
                if draft.is_some() {
                    offers.push(FlightOffer { title: "Open Draft".into(), act: "open-draft".into() });
                }
                if retry && draft.is_some() {
                    offers.push(FlightOffer { title: "Retry".into(), act: "retry".into() });
                }
                offers.push(FlightOffer { title: "Dismiss".into(), act: "dismiss".into() });
                self.show(inner, key, Some(Flight { key, words: flights::not_sent_words(&why), problem: true, offers }));
                if let Some(draft) = draft {
                    locked(&self.drafts).insert(key, draft);
                }
            }
        }
    }

    fn land(&self, inner: &Inner, key: u64) {
        locked(&self.flights).land(key);
        self.show(inner, key, None);
    }

    fn say_for_a_while(&self, inner: &Arc<Inner>, key: u64, words: String, problem: bool) {
        self.show(inner, key, Some(Flight { key, words, problem, offers: Vec::new() }));
        let serving = Arc::downgrade(inner);
        tokio::spawn(async move {
            tokio::time::sleep(SAID_FOR).await;
            if let Some(inner) = serving.upgrade() {
                let still = locked(&inner.flying.rows).get(&key).is_some_and(|row| row.offers.is_empty());
                if still {
                    inner.flying.show(&inner, key, None);
                }
            }
        });
    }

    /// A draft closed with something written: "Draft saved" with Open, for a while.
    fn saved(&self, inner: &Arc<Inner>, user_id: String, id: u64) {
        let key = DISCARD_KEYS + NEXT.fetch_add(1, Ordering::SeqCst);
        locked(&self.drafts).insert(key, (user_id, id));
        self.show(inner, key, Some(Flight { key, words: window::DRAFT_SAVED.into(), problem: false, offers: vec![FlightOffer { title: "Open".into(), act: "open-draft".into() }] }));
        let serving = Arc::downgrade(inner);
        tokio::spawn(async move {
            tokio::time::sleep(SAID_FOR).await;
            let Some(inner) = serving.upgrade() else { return };
            if locked(&inner.flying.drafts).remove(&key).is_some() {
                inner.flying.show(&inner, key, None);
            }
        });
    }

    /// Undo of the flight `key`: the message taken back and opened in a composer as it was.
    async fn undo(&self, inner: &Arc<Inner>, key: u64) -> ComposerAnswer {
        let flight = match locked(&self.flights).undo(key) {
            UndoNow::Gone => return refused("Too late to undo."),
            UndoNow::Later => return ComposerAnswer::Done,
            UndoNow::TakeBack(flight) => flight,
        };
        self.show(inner, key, None);
        let (Some(id), at, undo_until) = (flight.id, flight.at, flight.undo_until) else { return ComposerAnswer::Done };
        let Outgoing { user_id, open, .. } = flight.outgoing;
        match flights::take_back(&open, id, at, undo_until).await {
            Ok(TakenBack::BeforeSending | TakenBack::FromProton) => {
                inner.route(App::Mail, Route::OpenDraft { account: user_id, id });
                ComposerAnswer::Done
            }
            Err(error) => {
                let words = flights::undo_failed_words(&error, at.is_some());
                self.say_for_a_while(inner, key, words.clone(), true);
                refused(words)
            }
        }
    }

    fn discarded(&self, inner: &Arc<Inner>, user_id: String, draft: Arc<OpenDraft>, id: Option<u64>) {
        let key = DISCARD_KEYS + NEXT.fetch_add(1, Ordering::SeqCst);
        locked(&self.discards).insert(key, Discarded { user_id, draft, id });
        self.show(inner, key, Some(Flight { key, words: window::DISCARDED.into(), problem: false, offers: vec![FlightOffer { title: "Undo".into(), act: "undo".into() }] }));
        let serving = Arc::downgrade(inner);
        tokio::spawn(async move {
            tokio::time::sleep(window::DISCARD_UNDO).await;
            let Some(inner) = serving.upgrade() else { return };
            let Some(gone) = locked(&inner.flying.discards).remove(&key) else { return };
            inner.flying.show(&inner, key, None);
            match gone.draft.discard().await {
                Ok(pending) => match pending.done(QUEUE_WAIT).await {
                    Ok(()) | Err(crate::mail::MailError::Timeout(_)) => {}
                    Err(problem) => inner.flying.say_for_a_while(&inner, key, window::not_discarded_words(&problem.to_string()), true),
                },
                Err(problem) => inner.flying.say_for_a_while(&inner, key, window::not_discarded_words(&problem.to_string()), true),
            }
        });
    }

    /// An act on a row: `undo`, `open-draft`, `retry`, `dismiss`.
    pub(super) async fn act(&self, inner: &Arc<Inner>, key: u64, act: &str) -> ComposerAnswer {
        match act {
            "undo" if key >= DISCARD_KEYS => {
                let Some(back) = locked(&self.discards).remove(&key) else { return refused("Too late to undo.") };
                self.show(inner, key, None);
                match back.id {
                    Some(id) => {
                        // What was written since the last save is saved now, so the draft opens as it was.
                        if let Ok(fields) = back.draft.fields().await
                            && let Ok(pending) = back.draft.save(&fields).await
                        {
                            let _ = pending.done(QUEUE_WAIT).await;
                        }
                        inner.route(App::Mail, Route::OpenDraft { account: back.user_id, id });
                    }
                    None => {
                        // Never saved: saved now, so a composer can open it.
                        let fields = back.draft.fields().await.unwrap_or_default();
                        match back.draft.save(&fields).await {
                            Ok(pending) => {
                                let _ = pending.done(QUEUE_WAIT).await;
                                if let Ok(id) = back.draft.id().await {
                                    inner.route(App::Mail, Route::OpenDraft { account: back.user_id, id });
                                }
                            }
                            Err(error) => return refused(error.to_string()),
                        }
                    }
                }
                ComposerAnswer::Done
            }
            "undo" => self.undo(inner, key).await,
            "open-draft" | "retry" => {
                let Some((user_id, id)) = locked(&self.drafts).remove(&key) else { return refused("That message is no longer here.") };
                self.show(inner, key, None);
                if act == "open-draft" {
                    inner.route(App::Mail, Route::OpenDraft { account: user_id, id });
                    return ComposerAnswer::Done;
                }
                let open = match open_account(inner, Some(&user_id)) {
                    Ok((_, open)) => open,
                    Err(words) => return refused(words),
                };
                match flights::reopen(&open, id).await {
                    Ok((reopened, fields)) => {
                        let sending = Arc::clone(&reopened);
                        let subject = fields.subject.clone();
                        let outgoing = Outgoing { user_id, open, draft: reopened, subject };
                        self.start(inner, outgoing, None, async move { sending.send_now(&fields).await });
                        ComposerAnswer::Done
                    }
                    Err(error) => refused(flights::retry_failed_words(&error)),
                }
            }
            "dismiss" => {
                locked(&self.drafts).remove(&key);
                self.show(inner, key, None);
                ComposerAnswer::Done
            }
            _ => refused("Cera has no such act."),
        }
    }
}

#[cfg(test)]
mod drawn_tests {
    use super::Drawn;

    #[test]
    fn what_a_list_drew_is_found_by_the_address_however_it_is_written_and_the_memory_is_bounded() {
        let drawn = Drawn::default();
        assert_eq!(drawn.of("anna@example.com"), None, "nothing drawn yet: the initials");
        drawn.remember("Anna@Example.com ", &[1, 2, 3]);
        assert_eq!(drawn.of("anna@example.com"), Some(vec![1, 2, 3]));
        assert_eq!(drawn.of(" ANNA@EXAMPLE.COM"), Some(vec![1, 2, 3]));
        drawn.remember("anna@example.com", &[4]);
        assert_eq!(drawn.of("anna@example.com"), Some(vec![4]), "the list's latest");
        for at in 0..Drawn::MOST + 10 {
            drawn.remember(&format!("p{at}@example.com"), &[0]);
        }
        assert!(drawn.0.lock().expect("the memory").len() <= Drawn::MOST, "a full memory forgets and fills again");
        assert_eq!(drawn.of(&format!("p{}@example.com", Drawn::MOST + 9)), Some(vec![0]));
    }
}
