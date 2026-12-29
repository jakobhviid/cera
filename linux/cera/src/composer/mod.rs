//! The composer (DESIGN.md, "The composer"): a new message or a draft in a window of its own (`AdwWindow`), several
//! at once, a reply inline at the top of its conversation (`Composer::reply`), or a draft selected in Drafts, in the
//! reading pane in the same card (`Composer::in_pane`); inline, it pops out to a window.
//! From (every address of every open account), To, Cc and Bcc, Subject, the body in a text view with its format bar
//! behind "Aa"; the draft saved as one types, a second and a half after typing stops and on closing, its state in the
//! footer beside Send. Closing never asks: the draft is in Drafts ("Draft saved" in the Mail window, with
//! Open to open it again), and one with nothing written is thrown away. Discard (the footer's trash button, at the end
//! away from Send, and the menu's Discard Draft…) asks only for a draft Proton has, and is held while the Mail window's
//! "Draft discarded" toast offers Undo.
//!
//! The header bar holds only the title and the close button: everything about sending is in the view's bottom bar,
//! so the view goes into another container (the inline reply) as it is. Recipients are tokens with Proton's
//! encryption state (`recipients.rs`), each put on the draft as it is made, so the SDK checks it at once. Send (or a
//! time of Schedule Send's) closes the window at once and hands the message to `crate::sending`, which tells how it
//! goes. Files come by Attach (the file chooser, through the portal in a Flatpak), a drop anywhere on the composer or a
//! paste, a picture dropped or pasted into the text going inline; they show as chips (`attachments.rs`), refused at
//! once over Proton's limits (a drag of them while it hovers), and Send waits until every one is up. Password (a
//! popover) and Expiration (a menu, its choice marked, and the time dialog Schedule Send's Custom… shares) show their
//! state on their buttons and in a line each above the body; Send asks first when an expiry would miss someone. The
//! "…" menu's Attach Public Key is a check item: the sender's key, a file of the draft, put on or taken off.

mod attachments;
mod body;
pub(crate) mod recipients;
mod spelling;
mod table;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::composer::Inline;
use cera_core::core::{Account, OpenAccount};
use cera_core::drafts::{DraftFields, DraftFile, FileState, OpenDraft, SenderAddress};
use cera_core::extras::{EXPIRY_LEAST, EXPIRY_MOST, Expiry, ExpiryReach};
use cera_core::mail::MailError;
use cera_core::recipients::{Field, Suggestion, SuggestionKind, Token, Wanted};
use cera_core::save_pace::SavePace;
use cera_core::update_restart::DraftRef;
use cera_core::sending::{Reply, SCHEDULE_AHEAD, ScheduleTimes};
use gtk::{gdk, gio, glib};

use self::attachments::{Files, picture_texture};
use self::body::{Body, Formats, Mark};
use self::recipients::Recipients;
use crate::mail_window::MailWindow;
use crate::model::label;
use crate::tasks;

/// How long a save is waited for before asking whether the account is offline.
const PATIENCE: Duration = Duration::from_secs(3);
/// Work on the draft that must happen in the order asked: recipients put on it, then a save of them.
type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

/// A field row's height within its margins: every row the same, its label on the first line when the row grows.
const ROW: i32 = 36;
/// An inline reply's height, its fields folded, and open.
const INLINE: i32 = 380;
const INLINE_OPEN: i32 = 560;
/// How long a draft selected in Drafts waits before it opens in the reading pane: opening one asks Proton for it, so
/// rows passed through with the arrow keys open nothing.
const PANE_SETTLE: Duration = Duration::from_millis(350);
/// Below this width the footer folds Password and Expiration into its menu.
const NARROW: &str = "max-width: 540sp";
/// How often the files' uploads are looked at while one is on its way.
const FILES_EVERY: Duration = Duration::from_millis(700);
/// The widest or tallest a picture shows in the text, and a chip's thumbnail.
const PICTURE_MOST: i32 = 480;
const THUMBNAIL_MOST: i32 = 40;

/// The account a draft is in, and the draft.
struct Held {
    /// Its place among the accounts the composer offers.
    account: usize,
    open: Arc<OpenAccount>,
    draft: Arc<OpenDraft>,
    /// Begun in this window (a new message): thrown away on closing when nothing is written in it.
    began_here: bool,
}

/// Where a save stands, as the footer says it.
enum Saving {
    Saved(Option<u64>),
    Offline,
    Failed(String),
}

/// Proton's extras on the draft (DESIGN.md, "The composer"): a password, and when the message expires.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Extras {
    /// The password's hint, when the draft has a password.
    password: Option<Option<String>>,
    /// When it expires: the button's words ("in 1 day") and the row's.
    expiry: Option<(String, String)>,
}

/// The footer's buttons for the extras, the menu they fold into, and the row above the body saying what they mean: a
/// line for each extra that is on, with Change and Remove.
struct ExtrasView {
    password: gtk::Button,
    password_label: gtk::Label,
    expiration: gtk::MenuButton,
    expiration_label: gtk::Label,
    menu: gtk::MenuButton,
    row: gtk::Box,
    password_line: gtk::Box,
    password_text: gtk::Label,
    expiry_line: gtk::Box,
    expiry_text: gtk::Label,
}

/// What a time dialog asks for and allows (`Composer::pick_time`).
struct Picking {
    heading: &'static str,
    accept: &'static str,
    /// The least and most seconds from now a time may be.
    earliest: u64,
    latest: Option<u64>,
    /// What a time allowed means, said under the clock.
    said: fn(u64) -> String,
    too_soon: &'static str,
    too_late: &'static str,
}

/// The conversation an inline reply belongs to: the account's place among the Mail window's open accounts, the row's
/// ID, and whether the row is a conversation.
pub type ReplyKey = (usize, u64, bool);

/// A composer: in a window of its own, or inline at the top of a conversation (a reply), until it pops out.
pub struct Composer {
    /// Its window; none while it is inline.
    window: RefCell<Option<adw::Window>>,
    /// The composer's view, which goes into a window or a conversation as it is.
    root: adw::BreakpointBin,
    /// The conversation it answers, while it is inline.
    reply_key: Cell<Option<ReplyKey>>,
    /// It shows the draft selected in Drafts, in the reading pane: it takes no focus as it opens, and leaving the row
    /// saves the draft only if it changed, with no toast.
    in_pane: Cell<bool>,
    /// Inline, the fields folded to one line ("To Anna Berg") over the body, with Pop Out.
    summary_row: gtk::Box,
    summary: gtk::Button,
    summary_label: gtk::Label,
    /// What the recipient fields complete from, for the summary's names too.
    suggestions: RefCell<Rc<Vec<Suggestion>>>,
    mail: MailWindow,
    /// The open accounts, as when the window opened.
    accounts: Vec<(Account, Arc<OpenAccount>)>,
    /// Each account's sending addresses, as `accounts`.
    senders: RefCell<Vec<Vec<SenderAddress>>>,
    held: RefCell<Option<Held>>,
    /// What a new message said when it began (its signature, Proton's footer): closing on that, or on nothing, is
    /// closing on nothing written.
    initial: RefCell<Option<DraftFields>>,
    /// The files it began with (a forward's), by ID: closing with only those is closing on nothing written.
    initial_files: RefCell<Vec<u64>>,
    /// The draft's local ID, once it has one: a draft opened from Drafts again shows this window.
    draft_id: Cell<Option<u64>>,
    title: adw::WindowTitle,
    from_row: gtk::Box,
    from_button: gtk::MenuButton,
    from_label: gtk::Label,
    to: Recipients,
    cc: Recipients,
    bcc: Recipients,
    cc_row: gtk::Box,
    bcc_row: gtk::Box,
    subject: gtk::Entry,
    body: Body,
    /// The files attached (pictures in the body among them), as last read, and their chips.
    attached: RefCell<Vec<DraftFile>>,
    files: Files,
    /// Thumbnails of pictures attached as files, by name, until the file's ID is known.
    thumbnails: RefCell<HashMap<String, gdk::Texture>>,
    files_timer: RefCell<Option<glib::SourceId>>,
    /// Attaching is under way: Send waits for it.
    attaching: Cell<usize>,
    toasts: adw::ToastOverlay,
    drop_hint: gtk::Box,
    drop_label: gtk::Label,
    /// Why the files being dragged over the composer would be refused, once read; none while they would be taken.
    drop_refused: RefCell<Option<String>>,
    /// The address the draft goes from, as shown in From.
    sender: RefCell<String>,
    status: gtk::Label,
    status_icon: gtk::Image,
    /// The box around Send, which carries its tooltip.
    send_box: gtk::Box,
    send_button: adw::SplitButton,
    /// The times Schedule Send offers for the draft's account, once read.
    schedule_times: Cell<Option<ScheduleTimes>>,
    /// The draft's work in order (`Job`), one at a time.
    jobs: async_channel::Sender<Job>,
    format_toggle: gtk::ToggleButton,
    /// The draft is written as plain text: no format bar, no formatting.
    plain: Cell<bool>,
    extras: ExtrasView,
    shown_extras: RefCell<Extras>,
    /// When the draft expires, and who that reaches, as last read.
    expiry: Cell<Expiry>,
    /// The time 1 Week gave, so its choice stays marked in Expiration's menu (it is a time, as Custom…'s is).
    week: Cell<Option<u64>>,
    reach: RefCell<ExpiryReach>,
    /// The account's booking pages, for Insert ▸ Booking Link (DESIGN.md, "The composer"): none asked for on a plan
    /// without them (`OpenAccount::composer_booking_pages`).
    bookings: RefCell<Vec<cera_core::booking::BookingPage>>,
    /// The window is narrow: Password and Expiration are in the footer's menu.
    narrow: Cell<bool>,
    fields_box: gtk::Box,
    actions: gio::SimpleActionGroup,
    pictures: RefCell<HashMap<String, gdk::Texture>>,
    timer: RefCell<Option<glib::SourceId>>,
    /// When the draft is next saved while the person types: after a pause, at the latest every so often, never
    /// sooner than a gap after the last save (`cera_core::save_pace`).
    pace: RefCell<SavePace>,
    /// Counts the saves, so only the last one's state shows.
    generation: Cell<u64>,
    /// The fields are being filled from the draft, not by the person.
    loading: Cell<bool>,
    /// Closing has begun (or the draft was deleted): nothing more is saved from here.
    closing: Cell<bool>,
    /// A restart for an update waits to hear which draft this composer left, once it is queued to be saved
    /// ([`Composer::close_all_for_restart`]).
    report: RefCell<Option<Report>>,
}

/// Where a composer closed for a restart says which draft it left (`cera_core::update_restart::Reopen`): said once, or
/// as none when the composer is dropped without saying (a new message with nothing written is thrown away, not left).
struct Report(Option<async_channel::Sender<Option<DraftRef>>>);

impl Report {
    fn done(mut self, draft: Option<DraftRef>) {
        if let Some(tell) = self.0.take() {
            let _ = tell.try_send(draft);
        }
    }
}

impl Drop for Report {
    fn drop(&mut self) {
        if let Some(tell) = self.0.take() {
            let _ = tell.try_send(None);
        }
    }
}

thread_local! {
    /// The composers open, so a draft opened again shows its window.
    static OPEN: RefCell<Vec<Weak<Composer>>> = const { RefCell::new(Vec::new()) };
}

/// The Cc and Bcc buttons at the end of the To row, in a box of their own. They are out of the Tab order (Tab goes To,
/// Subject, the body: maintainer, 2026-12-29) and stay clickable, with their keys (the composer's show-cc and show-bcc
/// actions) and in the accessibility tree, where a screen reader reaches them as any other button. The field a click or
/// a key shows is in the Tab order, and takes the focus as it is shown.
fn quiet_buttons() -> (gtk::Box, gtk::Button, gtk::Button) {
    let cc = gtk::Button::builder()
        .label("Cc")
        .action_name("composer.show-cc")
        .tooltip_text(crate::tooltips::composer("show-cc", "Show Cc"))
        .build();
    let bcc = gtk::Button::builder()
        .label("Bcc")
        .action_name("composer.show-bcc")
        .tooltip_text(crate::tooltips::composer("show-bcc", "Show Bcc"))
        .build();
    let quiet = gtk::Box::builder().valign(gtk::Align::Start).height_request(ROW).build();
    for button in [&cc, &bcc] {
        button.add_css_class("flat");
        button.add_css_class("cera-quiet");
        button.set_valign(gtk::Align::Center);
        button.set_focusable(false);
        quiet.append(button);
    }
    (quiet, cc, bcc)
}

impl Composer {
    /// A new message from `account` (its place among the Mail window's open accounts), from its default address, to
    /// `to` (a person's New Message in Go To): a new message with only them in To is still one with nothing written,
    /// thrown away when closed.
    pub fn new_message(mail: &MailWindow, account: usize, to: Vec<String>) {
        Self::new_message_about(mail, account, to, String::new());
    }

    /// A new message from `account` to `to` with `subject` (Email Attendees…: every invitee, the event's title), as
    /// [`Composer::new_message`] makes one; nothing goes to Proton until it is saved.
    pub fn new_message_about(mail: &MailWindow, account: usize, to: Vec<String>, subject: String) {
        let Some(this) = Self::build(mail, false) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.new_draft().await.map_err(|error| error.to_string())?;
                // The person's address goes on the draft before it is read, so it comes as a token the SDK checks.
                let wanted: Vec<Wanted> = to.iter().filter_map(|text| cera_core::recipients::address(text)).map(Wanted::Person).collect();
                if !wanted.is_empty() {
                    draft.set_recipients(Field::To, &wanted).await.map_err(|error| error.to_string())?;
                }
                if !subject.is_empty() {
                    draft.set_subject(&subject).await.map_err(|error| error.to_string())?;
                }
                Ok::<_, String>((open, draft))
            },
            move |made| {
                let Some(this) = weak.upgrade() else { return };
                match made {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: true }, true),
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// A new message written from a `mailto:` link opened from outside Cera (`cera_core::outside::mailto`), from `account`'s
    /// default address: the people, the subject and the text the link names, in the window for the person to read, change
    /// and send or throw away. Nothing is sent, and nothing goes to Proton before the person saves or sends it (but the
    /// keys of its addresses are looked up, as typing them would).
    pub fn new_message_from_link(mail: &MailWindow, account: usize, link: cera_core::outside::Mailto) {
        let Some(this) = Self::build(mail, false) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.new_draft_from_link(&link).await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |made| {
                let Some(this) = weak.upgrade() else { return };
                match made {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: true }, true),
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// A reply to the message `message` of `account` (its place among the Mail window's open accounts), to its
    /// sender, to everyone or forwarded, inline at the top of the conversation `key`, which the Mail window keeps and
    /// shows (`MailWindow::keep_reply`). Its fields start folded to one line, a forward's open at To.
    pub fn reply(mail: &MailWindow, account: usize, message: u64, how: Reply, key: ReplyKey) -> Option<Rc<Self>> {
        let this = Self::build(mail, true)?;
        let (_, open) = this.accounts.get(account).cloned()?;
        this.reply_key.set(Some(key));
        this.summary_label.set_label(match how {
            Reply::Forward => "Forward",
            Reply::All => "Reply All",
            Reply::Sender => "Reply",
        });
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.reply_draft(message, how).await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |made| {
                let Some(this) = weak.upgrade() else { return };
                match made {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: true }, true),
                    Err(problem) => {
                        this.mail.toast(&format!("Could not reply: {problem}"));
                        this.close();
                    }
                }
            },
        );
        Some(this)
    }

    /// A reply to the message `message` of `account`, to its sender, to everyone or forwarded, in a window of its own
    /// (Preferences' Reply in a New Window, Mail's habit), as Pop Out leaves an inline one.
    pub fn reply_in_window(mail: &MailWindow, account: usize, message: u64, how: Reply) {
        let Some(this) = Self::build(mail, false) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.reply_draft(message, how).await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |made| {
                let Some(this) = weak.upgrade() else { return };
                match made {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: true }, true),
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// Forward as Attachment of the message `message` of `account`: a new message in a window of its own, its subject
    /// "Fw: …", the message attached as an `.eml` and nothing quoted (`OpenAccount::forward_as_attachment`). Closed
    /// with nothing written, it goes as any new message does.
    pub fn forward_as_attachment(mail: &MailWindow, account: usize, message: u64) {
        let Some(this) = Self::build(mail, false) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.forward_as_attachment(message).await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |made| {
                let Some(this) = weak.upgrade() else { return };
                match made {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: true }, true),
                    Err(problem) => {
                        this.mail.toast(&format!("Could not forward: {problem}"));
                        this.close();
                    }
                }
            },
        );
    }

    /// The draft `id` of `account`, in its window if it has one open already.
    pub fn open_draft(mail: &MailWindow, account: usize, id: u64) {
        let Some((kept, _)) = mail.opened().get(account).cloned() else { return };
        if let Some(open) = Self::find(&kept.user_id, id) {
            open.bring_up();
            return;
        }
        let Some(this) = Self::build(mail, false) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.draft_id.set(Some(id));
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.open_draft(id).await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |opened| {
                let Some(this) = weak.upgrade() else { return };
                match opened {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: false }, false),
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// The draft `id` of `account`, selected in Drafts, in the reading pane in the inline reply's card (its fields
    /// folded to one line, Pop Out beside them), where it is written as in a window (DESIGN.md, "The composer"). It
    /// opens once the selection has rested on it for a moment ([`PANE_SETTLE`]), and takes no focus from the list.
    pub fn in_pane(mail: &MailWindow, account: usize, id: u64) -> Option<Rc<Self>> {
        let this = Self::build(mail, true)?;
        let (_, open) = this.accounts.get(account).cloned()?;
        this.in_pane.set(true);
        this.draft_id.set(Some(id));
        this.root.set_vexpand(true);
        this.set_state("Opening…", false);
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local_once(PANE_SETTLE, move || {
            let Some(this) = weak.upgrade() else { return };
            if this.closing.get() {
                return;
            }
            let weak = Rc::downgrade(&this);
            tasks::run(
                async move {
                    let draft = open.open_draft(id).await.map_err(|error| error.to_string())?;
                    Ok::<_, String>((open, draft))
                },
                move |opened| {
                    let Some(this) = weak.upgrade() else { return };
                    if this.closing.get() {
                        return;
                    }
                    match opened {
                        Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: false }, false),
                        Err(problem) => this.cannot_open(&problem),
                    }
                },
            );
        });
        Some(this)
    }

    /// Brings it up for writing: the reading pane's moves to a window of its own, any other is shown.
    fn bring_up(self: &Rc<Self>) {
        if self.in_pane.get() {
            self.pop_out();
        } else {
            self.present();
        }
    }

    /// Whether it is in a window of its own.
    pub fn in_window(&self) -> bool {
        self.window.borrow().is_some()
    }

    /// Another row was chosen, or the pane emptied: the draft in the reading pane is saved if it changed (the core
    /// asks Proton nothing for one that says what it said), with no toast, since it is still in Drafts.
    pub fn leave_pane(&self) {
        if !self.in_pane.replace(false) {
            return;
        }
        self.closed_quietly();
        detach(self.root.upcast_ref());
        self.mail.set_typing(false);
    }

    /// Return or a double click on the row whose draft the reading pane shows: it moves to a window of its own,
    /// everything in it kept.
    pub fn pop_out_of_pane(self: &Rc<Self>) {
        self.pop_out();
    }

    /// A draft closed moments ago, open again as it was (the "Draft saved" toast's Open).
    pub fn reopen(mail: &MailWindow, account: usize, open: Arc<OpenAccount>, draft: Arc<OpenDraft>, began_here: bool, id: Option<u64>) {
        // The reading pane may show it again meanwhile: that composer comes to the front, never a second one.
        if let Some(id) = id
            && let Some((kept, _)) = mail.opened().get(account)
            && let Some(writing) = Self::find(&kept.user_id, id)
        {
            writing.bring_up();
            return;
        }
        let Some(this) = Self::build(mail, false) else { return };
        this.draft_id.set(id);
        this.take(Held { account, open, draft, began_here }, false);
    }

    /// Closes every composer writing from the account `user_id`, which Proton signed out: nothing more is saved (its
    /// session is gone), no "Draft saved" is offered, and a draft Proton already has stays there. Gives how many
    /// closed, and how many of those had their draft at Proton.
    pub fn close_for(user_id: &str) -> (usize, usize) {
        let writing: Vec<Rc<Composer>> = OPEN.with(|open| {
            open.borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .filter(|composer| composer.held.borrow().as_ref().is_some_and(|held| composer.accounts[held.account].0.user_id == user_id))
                .collect()
        });
        let mut kept = 0;
        for composer in &writing {
            composer.closing.set(true);
            if let Some(timer) = composer.timer.borrow_mut().take() {
                timer.remove();
            }
            if let Some(held) = composer.held.borrow_mut().take()
                && held.draft.at_proton()
            {
                kept += 1;
            }
            composer.close();
        }
        (writing.len(), kept)
    }

    /// Closes every composer, window or inline, for a restart for an update (ARCHITECTURE.md, "Restarting for an
    /// update"): each draft is saved as closing saves it, and the restart opens it again at the start. Gives how many
    /// were closed and where each says which draft it left (a draft of a new message with nothing written is none:
    /// it is thrown away).
    pub fn close_all_for_restart() -> (usize, async_channel::Receiver<Option<DraftRef>>) {
        let (tell, told) = async_channel::unbounded();
        let writing: Vec<Rc<Composer>> = OPEN.with(|open| open.borrow().iter().filter_map(Weak::upgrade).collect());
        for composer in &writing {
            composer.report.replace(Some(Report(Some(tell.clone()))));
            composer.close();
        }
        (writing.len(), told)
    }

    /// The conversation an inline reply answers moved in the Mail window's accounts (another account closed).
    pub fn set_reply_key(&self, key: ReplyKey) {
        if self.reply_key.get().is_some() {
            self.reply_key.set(Some(key));
        }
    }

    /// The composer writing the draft `id` of the account `user_id`, if one is open (a window, an inline reply, the
    /// reading pane's).
    pub fn writing(user_id: &str, id: u64) -> Option<Rc<Composer>> {
        Self::find(user_id, id)
    }

    fn find(user_id: &str, id: u64) -> Option<Rc<Composer>> {
        OPEN.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|composer| composer.strong_count() > 0);
            open.iter().filter_map(Weak::upgrade).find(|composer| {
                composer.draft_id.get() == Some(id)
                    && composer.held.borrow().as_ref().is_some_and(|held| composer.accounts[held.account].0.user_id == user_id)
            })
        })
    }

    /// The composer, empty until a draft is taken up: its view, which holds everything (the fields, the body, the
    /// format bar and the footer), in a window with a header bar of the title and the close button, or, `inline`, for
    /// a conversation to hold.
    fn build(mail: &MailWindow, inline: bool) -> Option<Rc<Self>> {
        let accounts = mail.opened();
        if accounts.is_empty() {
            return None;
        }
        let title = adw::WindowTitle::new("New Message", "");

        // The fields: the labels left-aligned in one column whose edge is the body's, every value starting at the
        // same place, every row the same height.
        let labels = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let row = |name: &str, field: &gtk::Widget| {
            let label = gtk::Label::builder().label(name).xalign(0.0).valign(gtk::Align::Start).height_request(ROW).build();
            label.add_css_class("dimmed");
            labels.add_widget(&label);
            field.set_valign(gtk::Align::Start);
            field.set_height_request(ROW);
            let row = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_top(4).margin_bottom(4).build();
            row.append(&label);
            row.append(field);
            row
        };
        let from_label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let from_button = gtk::MenuButton::builder().child(&from_label).always_show_arrow(true).halign(gtk::Align::Start).build();
        from_button.add_css_class("flat");
        from_button.add_css_class("cera-from");
        from_button.update_property(&[gtk::accessible::Property::Label("From")]);
        let from_row = row("From", from_button.upcast_ref());
        let to = Recipients::new(Field::To, "To");
        let to_row = row("To", to.widget());
        let (quiet, cc_button, bcc_button) = quiet_buttons();
        to_row.append(&quiet);
        let cc = Recipients::new(Field::Cc, "Cc");
        let cc_row = row("Cc", cc.widget());
        cc_row.set_visible(false);
        let bcc = Recipients::new(Field::Bcc, "Bcc");
        Recipients::join(&[&to, &cc, &bcc]);
        for field in [&to, &cc, &bcc] {
            let mail_too = mail.clone();
            field.know_contacts(move |address| mail_too.is_contact(address));
            field.open_people_in(crate::person_popover::Host::Mail(Box::new(mail.clone())));
        }
        let bcc_row = row("Bcc", bcc.widget());
        bcc_row.set_visible(false);
        // A field shown needs no button.
        for (field, button) in [(&cc_row, &cc_button), (&bcc_row, &bcc_button)] {
            field.bind_property("visible", button, "visible").invert_boolean().sync_create().build();
        }
        let subject = gtk::Entry::builder().hexpand(true).has_frame(false).build();
        subject.update_property(&[gtk::accessible::Property::Label("Subject")]);
        let subject_row = row("Subject", subject.upcast_ref());
        let fields_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        for (at, part) in [&from_row, &to_row, &cc_row, &bcc_row, &subject_row].into_iter().enumerate() {
            if at > 0 {
                let line = gtk::Separator::new(gtk::Orientation::Horizontal);
                // A row's line hides with it.
                part.bind_property("visible", &line, "visible").sync_create().build();
                fields_box.append(&line);
            }
            fields_box.append(part);
        }
        fields_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        fields_box.set_sensitive(false);

        let (footer, format_toggle, status, status_icon, extras, send_box, send_button) = footer();
        let (jobs, work) = async_channel::unbounded::<Job>();
        // Ends once the window and its last save are gone.
        tasks::runtime().spawn(async move {
            while let Ok(job) = work.recv().await {
                job.await;
            }
        });
        let extras_line = gtk::Separator::new(gtk::Orientation::Horizontal);
        extras.row.bind_property("visible", &extras_line, "visible").sync_create().build();
        let body = Body::new();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        content.append(&fields_box);
        content.append(&extras.row);
        content.append(&extras_line);
        content.append(body.widget());

        // The bottom bar: the format bar, when shown, over the footer, on one surface.
        let format_bar = format_bar();
        let revealer = gtk::Revealer::builder().child(&format_bar).reveal_child(false).build();
        format_toggle.bind_property("active", &revealer, "reveal-child").sync_create().build();
        let files = Files::new();
        let bottom = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        bottom.append(files.widget());
        bottom.append(&revealer);
        bottom.append(&footer);

        // Inline, the fields fold to one line that opens them on a click or a key, beside Pop Out.
        let summary_label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let summary = gtk::Button::builder().child(&summary_label).hexpand(true).tooltip_text("Show the Fields").build();
        summary.add_css_class("flat");
        summary.add_css_class("cera-summary");
        let pop_out = gtk::Button::builder()
            .icon_name("window-new-symbolic")
            .tooltip_text(crate::tooltips::composer("pop-out", "Pop Out"))
            .action_name("composer.pop-out")
            .halign(gtk::Align::End)
            .hexpand(true)
            .build();
        pop_out.add_css_class("flat");
        let summary_row = gtk::Box::builder().spacing(6).margin_start(6).margin_end(6).margin_top(4).margin_bottom(4).visible(inline).build();
        summary_row.append(&summary);
        summary_row.append(&pop_out);

        // The composer's view, which needs nothing of the window around it but its title and its closing.
        let view = adw::ToolbarView::new();
        view.add_top_bar(&summary_row);
        view.set_content(Some(&content));
        view.add_bottom_bar(&bottom);
        // A drop of files shows where it goes over the whole composer.
        let drop_hint = gtk::Box::builder().can_target(false).visible(false).build();
        drop_hint.add_css_class("cera-drop");
        let drop_label = gtk::Label::builder()
            .label("Drop to Attach")
            .hexpand(true)
            .vexpand(true)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .margin_start(24)
            .margin_end(24)
            .build();
        drop_label.add_css_class("title-2");
        drop_hint.append(&drop_label);
        let dropping = gtk::Overlay::builder().child(&view).build();
        dropping.add_overlay(&drop_hint);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&dropping));
        let root = adw::BreakpointBin::builder().child(&toasts).width_request(360).height_request(if inline { INLINE } else { 200 }).build();
        if inline {
            root.add_css_class("card");
            fields_box.set_visible(false);
        }

        let this = Rc::new(Self {
            window: RefCell::new(None),
            root,
            reply_key: Cell::new(None),
            in_pane: Cell::new(false),
            summary_row,
            summary,
            summary_label,
            suggestions: RefCell::default(),
            mail: mail.clone(),
            accounts,
            senders: RefCell::default(),
            held: RefCell::default(),
            initial: RefCell::default(),
            initial_files: RefCell::default(),
            draft_id: Cell::new(None),
            title,
            from_row,
            from_button,
            from_label,
            to,
            cc,
            bcc,
            cc_row,
            bcc_row,
            subject,
            body,
            attached: RefCell::default(),
            files,
            thumbnails: RefCell::default(),
            files_timer: RefCell::default(),
            attaching: Cell::new(0),
            toasts,
            drop_hint,
            drop_label,
            drop_refused: RefCell::default(),
            sender: RefCell::default(),
            status,
            status_icon,
            send_box,
            send_button,
            schedule_times: Cell::new(None),
            jobs,
            format_toggle,
            plain: Cell::new(false),
            extras,
            shown_extras: RefCell::default(),
            expiry: Cell::new(Expiry::Never),
            week: Cell::new(None),
            reach: RefCell::default(),
            bookings: RefCell::default(),
            narrow: Cell::new(false),
            fields_box,
            actions: gio::SimpleActionGroup::new(),
            pictures: RefCell::default(),
            timer: RefCell::default(),
            pace: RefCell::default(),
            generation: Cell::new(0),
            loading: Cell::new(true),
            closing: Cell::new(false),
            report: RefCell::default(),
        });
        this.add_actions();
        this.add_keys();
        this.follow_changes();
        this.follow_files();
        this.follow_expiry_menus();
        this.fold_when_narrow();
        // The format bar as the person last left it, in any composer.
        this.format_toggle.set_active(format_bar_shown());
        this.format_toggle.connect_clicked(|toggle| remember_format_bar(toggle.is_active()));
        OPEN.with(|open| open.borrow_mut().push(Rc::downgrade(&this)));
        let weak = Rc::downgrade(&this);
        this.summary.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.unfold(true);
            }
        });
        if inline {
            this.follow_focus();
        } else {
            this.make_window();
        }
        Some(this)
    }

    /// Puts the view in a window of its own, a header bar of the title and the close button over it, and shows it:
    /// a new composer, or an inline reply popped out, everything in it kept.
    fn make_window(self: &Rc<Self>) {
        let window = adw::Window::builder()
            .title("New Message")
            .default_width(760)
            .default_height(640)
            .width_request(360)
            .height_request(320)
            .build();
        if let Some(app) = self.mail.window().application() {
            window.set_application(Some(&app));
        }
        let header = adw::HeaderBar::builder().title_widget(&self.title).build();
        detach(self.root.upcast_ref());
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&self.root));
        window.set_content(Some(&toolbar));
        // The window holds the composer while it is open.
        let held = RefCell::new(Some(Rc::clone(self)));
        window.connect_close_request(move |_| {
            if let Some(this) = held.borrow_mut().take() {
                this.closed();
            }
            glib::Propagation::Proceed
        });
        self.window.replace(Some(window.clone()));
        self.show_title();
        window.present();
    }

    /// The draft's local ID, once it has one.
    pub fn draft_id(&self) -> Option<u64> {
        self.draft_id.get()
    }

    /// The composer's view, for a conversation to hold an inline reply.
    pub fn widget(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }

    /// Shows it: its window raised, or an inline reply's body focused.
    pub fn present(&self) {
        match &*self.window.borrow() {
            Some(window) => window.present(),
            None => {
                self.body.view().grab_focus();
            }
        }
    }

    /// Closes it: its window, or an inline reply taken out of its conversation.
    fn close(&self) {
        let window = self.window.borrow().clone();
        if let Some(window) = window {
            window.close();
            return;
        }
        self.closed();
        if let Some(key) = self.reply_key.take() {
            self.mail.forget_reply(key);
        }
        detach(self.root.upcast_ref());
        self.mail.set_typing(false);
        if self.in_pane.replace(false) {
            self.mail.pane_draft_gone(self);
        }
    }

    /// While an inline reply has the focus, the Mail window's keys that are the text's (Delete, BackSpace, Ctrl+B,
    /// Ctrl+U, Ctrl+D, Ctrl+K, Ctrl+Z) are its (`docs/shortcuts.md`, "Against text editing"); leaving it gives them back.
    fn follow_focus(self: &Rc<Self>) {
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_contains_focus_notify(move |focus| {
            if let Some(this) = weak.upgrade()
                && this.window.borrow().is_none()
            {
                this.mail.set_typing(focus.contains_focus());
            }
        });
        self.root.add_controller(focus);
    }

    /// Inline, the fields open (`true`) or fold to their one line.
    fn unfold(&self, open: bool) {
        if self.window.borrow().is_some() {
            return;
        }
        self.fields_box.set_visible(open);
        self.summary.set_visible(!open);
        // Room for the body below the fields once they show.
        self.root.set_height_request(if open { INLINE_OPEN } else { INLINE });
        if open {
            if self.to.addresses().is_empty() {
                self.to.grab_focus();
            } else {
                self.subject.grab_focus();
            }
        }
    }

    /// The folded fields' line: "To Anna Berg, Bo Lind", by name where a contact gives one.
    fn show_summary(&self) {
        let suggestions = self.suggestions.borrow();
        let name = |address: &str| {
            suggestions
                .iter()
                .find_map(|suggestion| match &suggestion.kind {
                    SuggestionKind::Person { email, .. } if email.eq_ignore_ascii_case(address) && !suggestion.name.trim().is_empty() => {
                        Some(suggestion.name.clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| address.to_owned())
        };
        let to: Vec<String> = self.to.addresses().iter().map(|address| name(address)).collect();
        let copies: Vec<String> = self.cc.addresses().iter().chain(&self.bcc.addresses()).map(|address| name(address)).collect();
        let mut text = if to.is_empty() { "To: add a recipient".to_owned() } else { format!("To {}", to.join(", ")) };
        if !copies.is_empty() {
            text.push_str(&format!(", Cc {}", copies.join(", ")));
        }
        self.summary_label.set_label(&text);
    }

    /// Pop Out: the inline reply moves to a window of its own, everything in it kept.
    fn pop_out(self: &Rc<Self>) {
        if self.window.borrow().is_some() {
            return;
        }
        if let Some(key) = self.reply_key.take() {
            self.mail.forget_reply(key);
        }
        self.mail.set_typing(false);
        if self.in_pane.replace(false) {
            self.root.set_vexpand(false);
            self.mail.pane_draft_popped_out(self);
        }
        self.summary_row.set_visible(false);
        self.fields_box.set_visible(true);
        self.root.remove_css_class("card");
        self.root.set_height_request(200);
        self.make_window();
        self.body.view().grab_focus();
    }

    /// Below [`NARROW`], Password and Expiration leave the footer for its menu, which shows when either is on.
    fn fold_when_narrow(self: &Rc<Self>) {
        let Ok(condition) = adw::BreakpointCondition::parse(NARROW) else { return };
        let breakpoint = adw::Breakpoint::new(condition);
        breakpoint.add_setter(&self.extras.password, "visible", Some(&false.to_value()));
        breakpoint.add_setter(&self.extras.expiration, "visible", Some(&false.to_value()));

        for narrow in [true, false] {
            let weak = Rc::downgrade(self);
            let follow = move |_: &adw::Breakpoint| {
                if let Some(this) = weak.upgrade() {
                    this.narrow.set(narrow);
                    let extras = this.shown_extras.borrow().clone();
                    this.show_extras(&extras);
                }
            };
            if narrow {
                breakpoint.connect_apply(follow);
            } else {
                breakpoint.connect_unapply(follow);
            }
        }
        self.root.add_breakpoint(breakpoint);
    }

    /// The draft's state beside Send: dim while all is well ("Saved", "Saving…"), with a warning icon in the error
    /// colour when something failed, and never wider than the room left, the whole text in its tooltip.
    fn set_state(&self, text: &str, problem: bool) {
        self.status.set_label(text);
        self.status.set_tooltip_text(problem.then_some(text));
        self.status_icon.set_visible(problem);
        if problem {
            self.status.remove_css_class("dimmed");
            self.status.add_css_class("error");
        } else {
            self.status.remove_css_class("error");
            self.status.add_css_class("dimmed");
        }
    }

    /// Proton's extras as the footer and the row above the body show them: each button in the accent colour with
    /// its words when on ("Password", "Expires in 3 days"), the row saying what the recipient gets, and the folded
    /// menu marked when the window is narrow.
    fn show_extras(&self, extras: &Extras) {
        let view = &self.extras;
        let password = extras.password.is_some();
        view.password_label.set_visible(password);
        let expires = extras.expiry.as_ref().map(|(when, _)| format!("Expires {when}"));
        view.expiration_label.set_label(expires.as_deref().unwrap_or_default());
        view.expiration_label.set_visible(expires.is_some());
        for (button, on) in [(view.password.upcast_ref::<gtk::Widget>(), password), (view.expiration.upcast_ref(), expires.is_some())] {
            if on {
                button.add_css_class("cera-on");
            } else {
                button.remove_css_class("cera-on");
            }
        }
        view.password.set_tooltip_text(Some(if password { "Password Protected: Change or Remove…" } else { "Password…" }));
        let any = password || expires.is_some();
        if any && self.narrow.get() {
            view.menu.add_css_class("cera-on");
        } else {
            view.menu.remove_css_class("cera-on");
        }
        // Proton's page keeps a password-protected message for 28 days (Proton's apps say so as it is set).
        let said = extras.password.as_ref().map(|hint| match hint {
            Some(hint) => format!(
                "Password protected: recipients outside Proton open it on Proton's page with the password (hint: “{hint}”), for 28 days."
            ),
            None => "Password protected: recipients outside Proton open it on Proton's page with the password, for 28 days.".to_owned(),
        });
        view.password_text.set_label(said.as_deref().unwrap_or_default());
        view.password_line.set_visible(password);
        view.expiry_text.set_label(extras.expiry.as_ref().map(|(_, said)| said.as_str()).unwrap_or_default());
        view.expiry_line.set_visible(extras.expiry.is_some());
        view.row.set_visible(any);
        self.shown_extras.replace(extras.clone());
    }

    fn cannot_open(&self, problem: &str) {
        self.set_state(&format!("Could not open: {problem}"), true);
        self.closing.set(true);
    }

    /// Takes up `held`'s draft: reads what it says and the addresses it can go from, and shows them.
    fn take(self: &Rc<Self>, held: Held, new: bool) {
        let draft = Arc::clone(&held.draft);
        let accounts: Vec<Arc<OpenAccount>> = self.accounts.iter().map(|(_, open)| Arc::clone(open)).collect();
        let account = Arc::clone(&held.open);
        self.writes_from(&account);
        self.read_bookings(Arc::clone(&account));
        self.held.replace(Some(held));
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let fields = draft.fields().await.map_err(|error| error.to_string())?;
                let sender = draft.sender().await.map_err(|error| error.to_string())?;
                let plain = draft.writes_plain().await.unwrap_or(false);
                let mut senders = Vec::new();
                for account in &accounts {
                    senders.push(account.sending_addresses().await.unwrap_or_default());
                }
                let mut tokens = Vec::new();
                for field in Field::ALL {
                    tokens.push(draft.tokens(field).await.map_err(|error| error.to_string())?);
                }
                let suggestions = merged_suggestions(&accounts).await;
                let mut pictures = Vec::new();
                for line in fields.body.lines() {
                    for inline in &line.content {
                        if let Inline::Picture(picture) = inline
                            && let Ok(loaded) = draft.picture(&format!("cid:{}", picture.cid)).await
                        {
                            pictures.push((picture.cid.clone(), loaded.data));
                        }
                    }
                }
                let times = account.schedule_times().await.ok();
                let files = draft.files().await.unwrap_or_default();
                let password = draft.password().await.map_err(|error| error.to_string())?;
                let extras = Extras { password: password.map(|password| password.hint), expiry: None };
                let expiry = draft.expiry().await.map_err(|error| error.to_string())?;
                let reach = draft.expiry_reach().await.unwrap_or_default();
                Ok::<_, String>((fields, sender, plain, senders, pictures, tokens, suggestions, times, files, (extras, expiry, reach)))
            },
            move |read| {
                let Some(this) = weak.upgrade() else { return };
                match read {
                    Ok((fields, sender, plain, senders, pictures, tokens, suggestions, times, files, (extras, expiry, reach))) => {
                        this.show_schedule(times);
                        let mut textures = this.pictures.borrow_mut();
                        for (cid, data) in pictures {
                            if let Some(texture) = picture_texture(&data, PICTURE_MOST) {
                                textures.insert(cid, texture);
                            }
                        }
                        drop(textures);
                        this.senders.replace(senders);
                        let suggestions = Rc::new(suggestions);
                        this.suggestions.replace(Rc::clone(&suggestions));
                        for (field, tokens) in this.recipient_fields().into_iter().zip(&tokens) {
                            field.set_tokens(tokens);
                            field.set_suggestions(Rc::clone(&suggestions));
                        }
                        if new {
                            this.initial_files.replace(files.iter().map(|file| file.id).collect());
                        }
                        this.show(&fields, &sender, plain, new);
                        this.show_extras(&extras);
                        this.show_expiry(expiry, reach);
                        this.show_files(files);
                        this.watch_recipients();
                    }
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// Shows what the draft says, from `sender`.
    fn show(&self, fields: &DraftFields, sender: &str, plain: bool, new: bool) {
        self.loading.set(true);
        self.cc_row.set_visible(!fields.cc.is_empty() || self.cc_row.is_visible());
        self.bcc_row.set_visible(!fields.bcc.is_empty() || self.bcc_row.is_visible());
        self.subject.set_text(&fields.subject);
        self.body.load(&fields.body, &self.pictures.borrow());
        self.show_format(plain);
        self.show_from(sender);
        if new {
            // As read back from the view, so the two compare alike.
            self.initial.replace(Some(self.fields()));
        }
        self.show_extras(&Extras::default());
        self.fields_box.set_sensitive(true);
        self.set_state(if new { "" } else { "Saved" }, false);
        self.loading.set(false);
        self.show_send();
        self.show_title();
        self.show_summary();
        // In the reading pane the focus stays on the list, the fields folded, until the person goes to the draft.
        if self.in_pane.get() {
            return;
        }
        // A new message to someone (a person's New Message in Go To) starts at its subject.
        if new && !fields.to.is_empty() && fields.subject.is_empty() {
            self.subject.grab_focus();
        } else if fields.to.is_empty() {
            self.to.grab_focus();
        } else {
            self.body.view().grab_focus();
        }
        // A forward inline starts with its fields open, at To.
        if fields.to.is_empty() {
            self.unfold(true);
        }
    }

    /// The From row: shown with two accounts or more, or one account with more than one address.
    fn show_from(&self, sender: &str) {
        let Some(account) = self.held.borrow().as_ref().map(|held| held.account) else { return };
        self.sender.replace(sender.to_owned());
        let senders = self.senders.borrow();
        let menu = gio::Menu::new();
        for (index, (kept, _)) in self.accounts.iter().enumerate() {
            let section = gio::Menu::new();
            for address in senders.get(index).into_iter().flatten() {
                let item = gio::MenuItem::new(Some(&shown(address)), None);
                item.set_action_and_target_value(Some("composer.from"), Some(&format!("{index}:{}", address.email).to_variant()));
                section.append_item(&item);
            }
            let heading = (self.accounts.len() > 1).then(|| label(kept));
            menu.append_section(heading.as_deref(), &section);
        }
        self.from_button.set_menu_model(Some(&menu));
        let current = senders.get(account).and_then(|addresses| addresses.iter().find(|address| address.email == sender));
        self.from_label.set_label(&current.map_or_else(|| sender.to_owned(), shown));
        if let Some(action) = self.actions.lookup_action("from").and_downcast::<gio::SimpleAction>() {
            action.set_state(&format!("{account}:{sender}").to_variant());
        }
        let several = senders.get(account).is_some_and(|addresses| addresses.len() > 1);
        self.from_row.set_visible(self.accounts.len() > 1 || several);
    }

    /// The title: the subject, or "New Message". The window's title, which the overview and Alt+Tab show, also names
    /// the account when several are open; the header bar does not, as From says it just below.
    fn show_title(&self) {
        let subject = self.subject.text();
        let subject = subject.trim();
        let title = if subject.is_empty() { "New Message".to_owned() } else { subject.to_owned() };
        self.title.set_title(&title);
        let mut window_title = title;
        if self.accounts.len() > 1
            && let Some(held) = &*self.held.borrow()
        {
            window_title = format!("{window_title}, {}", label(&self.accounts[held.account].0));
        }
        if let Some(window) = &*self.window.borrow() {
            window.set_title(Some(&window_title));
        }
    }

    /// Whether nothing is written in a new message: it says nothing, or only what it began with, and has no files
    /// but those it began with (a forward's) and the sender's public key.
    fn nothing_written(&self, fields: &DraftFields) -> bool {
        let initial = self.initial_files.borrow();
        // The sender's key (the account's setting, or the menu's Attach Public Key) is nothing written.
        self.attached.borrow().iter().all(|file| file.public_key || initial.contains(&file.id))
            && self.attaching.get() == 0
            && (fields.is_blank() || self.initial.borrow().as_ref().is_some_and(|initial| initial.says_the_same(fields)))
    }

    fn fields(&self) -> DraftFields {
        DraftFields {
            to: self.to.addresses(),
            cc: self.cc.addresses(),
            bcc: self.bcc.addresses(),
            subject: self.subject.text().to_string(),
            body: self.body.document(),
        }
    }

    // --- Saving.

    fn follow_changes(self: &Rc<Self>) {
        let changed = {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade() {
                    this.changed();
                }
            }
        };
        for field in [&self.to, &self.cc, &self.bcc] {
            let weak = Rc::downgrade(self);
            let which = field.field();
            field.connect_changed(move || {
                if let Some(this) = weak.upgrade() {
                    this.recipients_changed(which);
                }
            });
        }
        let subject = changed.clone();
        self.subject.connect_changed(move |_| subject());
        self.body.connect_changed(changed);
        let weak = Rc::downgrade(self);
        self.body.connect_formats(move |formats| {
            if let Some(this) = weak.upgrade() {
                this.show_formats(formats);
            }
        });
    }

    /// Something changed: the title follows, and the draft is saved once typing stops.
    fn changed(self: &Rc<Self>) {
        if self.loading.get() || self.closing.get() {
            return;
        }
        self.show_title();
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        let weak = Rc::downgrade(self);
        let wait = self.pace.borrow_mut().changed(now());
        let timer = glib::timeout_add_local_once(wait, move || {
            if let Some(this) = weak.upgrade() {
                this.timer.replace(None);
                this.save();
            }
        });
        self.timer.replace(Some(timer));
    }

    /// Saves the draft now through the SDK's queue, the footer saying how it stands. A new message with nothing
    /// written is not saved: nothing goes to Proton until something is.
    fn save(self: &Rc<Self>) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        if self.loading.get() || self.closing.get() {
            return;
        }
        let Some((draft, began_here)) = self.held.borrow().as_ref().map(|held| (Arc::clone(&held.draft), held.began_here)) else {
            return;
        };
        let fields = self.fields();
        if began_here && !draft.at_proton() && self.nothing_written(&fields) {
            return;
        }
        self.pace.borrow_mut().saved(now());
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.set_state("Saving…", false);
        let (tell, told) = async_channel::unbounded::<Saving>();
        let (queued, take_queued) = tokio::sync::oneshot::channel();
        let saving = Arc::clone(&draft);
        self.job(self.recipients_job(&draft, async move {
            let saved = saving.save(&fields).await;
            let _ = queued.send(saved.map(|pending| (saving, pending)));
        }));
        tasks::runtime().spawn(async move {
            let Ok(queued) = take_queued.await else { return };
            let (draft, mut pending) = match queued {
                Ok(queued) => queued,
                Err(error) => {
                    let _ = tell.send(Saving::Failed(error.to_string())).await;
                    return;
                }
            };
            loop {
                match pending.settled(PATIENCE).await {
                    Some(Ok(())) => {
                        let _ = tell.send(Saving::Saved(draft.id().await.ok())).await;
                        break;
                    }
                    Some(Err(error)) => {
                        // Tried again at the next change.
                        draft.forget_saved();
                        let _ = tell.send(Saving::Failed(error.to_string())).await;
                        break;
                    }
                    None if !draft.online() && tell.send(Saving::Offline).await.is_err() => break,
                    None => {}
                }
            }
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(saving) = told.recv().await {
                let Some(this) = weak.upgrade() else { break };
                if let Saving::Saved(Some(id)) = saving {
                    this.draft_id.set(Some(id));
                }
                if this.generation.get() != generation {
                    continue;
                }
                match saving {
                    Saving::Saved(_) => this.set_state("Saved", false),
                    Saving::Offline => this.set_state("Not saved: offline", true),
                    Saving::Failed(problem) => this.set_state(&format!("Not saved: {problem}"), true),
                }
            }
        });
    }

    /// The window closed: the draft saved and kept, with "Draft saved" and Open in the Mail window (closing was not
    /// destructive, so there is nothing to undo); or, with nothing written in a new message, thrown away.
    fn closed(&self) {
        self.close_draft(false);
    }

    /// The draft in the reading pane is left: saved as closing saves it, only if it changed, and with no toast.
    fn closed_quietly(&self) {
        self.close_draft(true);
    }

    /// Closing's work: the draft saved and kept, "Draft saved" offered unless `quiet`; or, with nothing written in a
    /// new message, thrown away.
    fn close_draft(&self, quiet: bool) {
        // An address typed and not yet a token is one now, so it is saved.
        if !self.closing.get() && !self.loading.get() {
            for field in self.recipient_fields() {
                field.finish();
            }
        }
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        OPEN.with(|open| open.borrow_mut().retain(|composer| !std::ptr::eq(composer.as_ptr(), self)));
        if self.closing.replace(true) {
            return;
        }
        let report = self.report.take();
        let Some(held) = self.held.borrow_mut().take() else { return };
        let user_id = self.accounts[held.account].0.user_id.clone();
        let draft = Arc::clone(&held.draft);
        // Closed before the draft showed: its fields say nothing yet, and must never be saved over it.
        if self.loading.get() {
            if held.began_here {
                tasks::runtime().spawn(async move {
                    if let Ok(pending) = draft.discard().await {
                        let _ = pending.done(Duration::from_secs(60)).await;
                    }
                });
            }
            return;
        }
        let fields = self.fields();
        if held.began_here && self.nothing_written(&fields) {
            tasks::runtime().spawn(async move {
                if let Ok(pending) = draft.discard().await {
                    let _ = pending.done(Duration::from_secs(60)).await;
                }
            });
            return;
        }
        let saving = Arc::clone(&draft);
        let who = user_id.clone();
        // Told once Proton has the save, so the reading pane may show the draft again (`MailWindow::draft_closed`).
        let (settled, on_settled) = async_channel::bounded::<()>(1);
        self.job(self.recipients_job(&draft, async move {
            // Pictures deleted from the text leave the draft only now, so an undo could put one back until then.
            if let Err(error) = saving.detach_pictures_not_in(&fields.body).await {
                glib::g_warning!("cera", "The pictures taken out of the text stayed on the draft: {error}");
            }
            if let Ok(pending) = saving.save(&fields).await {
                // Queued in the SDK's queue, on disk: a restart may go on, and open the draft again.
                if let Some(report) = report {
                    report.done(saving.id().await.ok().map(|id| DraftRef { user_id, id }));
                }
                tasks::runtime().spawn(async move {
                    if pending.done(Duration::from_secs(60)).await.is_ok() {
                        let _ = settled.send(()).await;
                    }
                });
            }
        }));
        if quiet {
            return;
        }
        let mail = self.mail.clone();
        let id = self.draft_id.get();
        if let Some(id) = id {
            let mail = mail.clone();
            glib::spawn_future_local(async move {
                if on_settled.recv().await.is_ok() {
                    mail.draft_closed(&who, id);
                }
            });
        }
        let again = RefCell::new(Some(held));
        self.mail.toast_with("Draft saved", "Open", move || {
            if let Some(held) = again.borrow_mut().take() {
                Composer::reopen(&mail, held.account, held.open, held.draft, held.began_here, id);
            }
        });
    }

    // --- Files.

    /// The chips' Remove and Retry; a drop of files anywhere on the composer, its hint shown while it hovers; and a
    /// paste of files or a picture into the text.
    fn follow_files(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.files.connect_remove(move |id| {
            if let Some(this) = weak.upgrade() {
                this.detach(id);
            }
        });
        let weak = Rc::downgrade(self);
        self.files.connect_retry(move |id| {
            if let Some(this) = weak.upgrade() {
                this.retry(id);
            }
        });
        let weak = Rc::downgrade(self);
        self.files.connect_provide(move |id| weak.upgrade()?.file_dragged(id));
        self.take_messages();
        // Before the text view's own drop of text, which would put a file's address in the text.
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        // Messages dragged from Cera's list are the drop of `take_messages`: their `.eml`s are written at the drop,
        // never as the drag passes over (this target reads its files as they come).
        target.connect_accept(|target, drop| {
            if drop.formats().contain_mime_type(crate::drag::MIME) {
                target.stop_signal_emission_by_name("accept");
            }
            false
        });
        // The files are read as they come over the composer, so one over Proton's limits is refused while it hovers,
        // saying why, rather than at the drop (`docs/design/drag-and-drop.md`).
        target.set_preload(true);
        let weak = Rc::downgrade(self);
        target.connect_enter(move |_, _, _| {
            let Some(this) = weak.upgrade() else { return gdk::DragAction::empty() };
            if this.held.borrow().is_none() || this.closing.get() {
                return gdk::DragAction::empty();
            }
            this.show_drop(None);
            this.drop_hint.set_visible(true);
            gdk::DragAction::COPY
        });
        let weak = Rc::downgrade(self);
        target.connect_value_notify(move |target| {
            let Some(this) = weak.upgrade() else { return };
            let Some(list) = target.value().and_then(|value| value.get::<gdk::FileList>().ok()) else { return };
            let paths: Vec<PathBuf> = list.files().iter().filter_map(|file| file.path()).collect();
            let all: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
            let refused = cera_core::drafts::room_for_paths(&this.attached.borrow(), &all).err().map(|refusal| refusal.to_string());
            this.show_drop(refused);
        });
        let weak = Rc::downgrade(self);
        target.connect_motion(move |_, _, _| {
            let Some(this) = weak.upgrade() else { return gdk::DragAction::empty() };
            if this.drop_refused.borrow().is_some() { gdk::DragAction::empty() } else { gdk::DragAction::COPY }
        });
        let weak = Rc::downgrade(self);
        target.connect_leave(move |_| {
            if let Some(this) = weak.upgrade() {
                this.drop_hint.set_visible(false);
                this.drop_refused.replace(None);
            }
        });
        let weak = Rc::downgrade(self);
        target.connect_drop(move |_, value, x, y| {
            let Some(this) = weak.upgrade() else { return false };
            this.drop_hint.set_visible(false);
            if this.drop_refused.take().is_some() {
                return false;
            }
            let Ok(list) = value.get::<gdk::FileList>() else { return false };
            let paths: Vec<PathBuf> = list.files().iter().filter_map(|file| file.path()).collect();
            if paths.is_empty() {
                return false;
            }
            // Over the text, a picture goes in where it is dropped.
            let at = this.text_mark_at(x, y);
            // With Alt held (Mutter's Ask), a picture over the text asks where it goes, Inline or as a file.
            if at.is_some() && alt_held(&this.root) && paths.iter().any(|path| is_picture(path)) {
                this.ask_inline_or_attach(paths, at, x, y);
                return true;
            }
            this.attach(paths, at);
            true
        });
        self.root.add_controller(target);
        let weak = Rc::downgrade(self);
        self.body.view().connect_paste_clipboard(move |view| {
            let Some(this) = weak.upgrade() else { return };
            let clipboard = view.clipboard();
            let formats = clipboard.formats().union_deserialize_types();
            if formats.contains_type(gdk::FileList::static_type()) {
                view.stop_signal_emission_by_name("paste-clipboard");
                let weak = Rc::downgrade(&this);
                glib::spawn_future_local(async move {
                    let Ok(value) = clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await else { return };
                    let (Some(this), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else { return };
                    let paths: Vec<PathBuf> = list.files().iter().filter_map(|file| file.path()).collect();
                    this.attach(paths, None);
                });
            } else if formats.contains_type(gdk::Texture::static_type()) && !formats.contain_mime_type("text/plain") {
                // A picture copied (a screenshot): into the text at the caret.
                view.stop_signal_emission_by_name("paste-clipboard");
                let weak = Rc::downgrade(&this);
                glib::spawn_future_local(async move {
                    let Ok(Some(texture)) = clipboard.read_texture_future().await else { return };
                    let Some(this) = weak.upgrade() else { return };
                    this.paste_picture(&texture);
                });
            }
        });
    }

    /// A picture dropped with Alt on the text asks what to do with it (`docs/design/drag-and-drop.md`, section 3: "GNOME
    /// Alt: asks Inline or Attach"): a small menu at the drop with the two, Inline taking the drop's place in the text
    /// and Attach making it a file. Escape, or a click away, does neither: the drop is let go.
    fn ask_inline_or_attach(self: &Rc<Self>, paths: Vec<PathBuf>, at: Option<gtk::TextMark>, x: f64, y: f64) {
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let popover = gtk::Popover::builder().child(&column).has_arrow(false).build();
        popover.add_css_class("menu");
        popover.set_parent(&self.root);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        let many = paths.len() > 1;
        for (label, inline) in [("Inline", true), ("Attach", false)] {
            let button = gtk::Button::builder().label(label).halign(gtk::Align::Fill).build();
            button.add_css_class("flat");
            if let Some(child) = button.child().and_downcast::<gtk::Label>() {
                child.set_xalign(0.0);
            }
            button.set_tooltip_text(Some(match (inline, many) {
                (true, false) => "Put the picture in the text where it was dropped",
                (true, true) => "Put the pictures in the text where they were dropped; other files are attached",
                (false, false) => "Attach the file",
                (false, true) => "Attach the files",
            }));
            let (weak, popover, paths, at) = (Rc::downgrade(self), popover.clone(), paths.clone(), at.clone());
            button.connect_clicked(move |_| {
                popover.popdown();
                if let Some(this) = weak.upgrade() {
                    this.attach(paths.clone(), if inline { at.clone() } else { None });
                }
            });
            column.append(&button);
        }
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    /// The hint over the composer while files hover: "Drop to Attach", or why they would be refused, in the error
    /// colour, the drop then refused.
    fn show_drop(&self, refused: Option<String>) {
        match &refused {
            Some(why) => {
                // As the refusal says it: it may begin with a file's name, kept as written.
                self.drop_label.set_label(why);
                self.drop_hint.add_css_class("refused");
            }
            None => {
                self.drop_label.set_label("Drop to Attach");
                self.drop_hint.remove_css_class("refused");
            }
        }
        self.drop_refused.replace(refused);
    }

    /// Messages dragged from the list onto the composer are attached as `.eml`s (`message/rfc822`), one for each message,
    /// a conversation's each (`docs/design/drag-and-drop.md`, section 3), read and written only at the drop. A draft
    /// is not a message yet: refused, saying why while it hovers.
    fn take_messages(self: &Rc<Self>) {
        let target = crate::drag::target();
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        let decide = {
            let weak = Rc::downgrade(self);
            move |drop: &gdk::Drop| -> gdk::DragAction {
                let Some(this) = weak.upgrade() else { return gdk::DragAction::empty() };
                let held = crate::drag::current().filter(|_| crate::drag::is_ours(drop));
                // An event dragged from the Calendar window: its details join the text and its `.ics` is attached.
                if let Some(crate::drag::What::Event(_)) = held {
                    if this.held.borrow().is_none() || this.closing.get() {
                        return gdk::DragAction::empty();
                    }
                    crate::drag::say(Some(cera_core::drag::EVENT_ATTACH_WORDS), false);
                    this.show_drop(None);
                    this.drop_hint.set_visible(true);
                    return crate::drag::offered(drop, gdk::DragAction::COPY);
                }
                let Some(crate::drag::What::Rows(rows)) = held else {
                    return gdk::DragAction::empty();
                };
                if this.held.borrow().is_none() || this.closing.get() {
                    return gdk::DragAction::empty();
                }
                if rows.dragged.drafts {
                    crate::drag::say(Some("A draft is not a message yet"), true);
                    this.show_drop(Some("A draft is not a message yet".to_owned()));
                    this.drop_hint.set_visible(true);
                    return gdk::DragAction::empty();
                }
                let words = cera_core::drag::attach_words(rows.rows.len(), rows.dragged.threads);
                crate::drag::say(Some(&words), false);
                this.show_drop(None);
                this.drop_hint.set_visible(true);
                crate::drag::offered(drop, gdk::DragAction::COPY)
            }
        };
        let on_enter = decide.clone();
        target.connect_drag_enter(move |_, drop, _, _| on_enter(drop));
        target.connect_drag_motion(move |_, drop, _, _| decide(drop));
        let weak = Rc::downgrade(self);
        target.connect_drag_leave(move |_, _| {
            crate::drag::say(None, false);
            if let Some(this) = weak.upgrade() {
                this.drop_hint.set_visible(false);
                this.drop_refused.replace(None);
            }
        });
        let weak = Rc::downgrade(self);
        target.connect_drop(move |_, drop, x, y| {
            let Some(this) = weak.upgrade() else { return false };
            this.drop_hint.set_visible(false);
            if let Some(crate::drag::What::Event(event)) = crate::drag::current().filter(|_| crate::drag::is_ours(drop)) {
                drop.finish(crate::drag::offered(drop, gdk::DragAction::COPY));
                this.take_event(&event, x, y);
                return true;
            }
            let rows = match crate::drag::current() {
                Some(crate::drag::What::Rows(rows)) if !rows.dragged.drafts && this.drop_refused.take().is_none() => rows,
                _ => {
                    drop.finish(gdk::DragAction::empty());
                    return false;
                }
            };
            drop.finish(crate::drag::offered(drop, gdk::DragAction::COPY));
            let weak = Rc::downgrade(&this);
            tasks::run(crate::drag::staged_emls(rows.rows, false), move |staged| {
                let Some(this) = weak.upgrade() else { return };
                match staged {
                    Ok(paths) => {
                        let words = cera_core::drag::attached_words(paths.len());
                        this.attach(paths, None);
                        crate::drag::announce(&this.root, &words);
                    }
                    Err(problem) => this.mail.toast(&format!("Could not attach the message: {problem}")),
                }
            });
            true
        });
        self.root.add_controller(target);
    }

    /// An event dropped on the composer (`docs/design/drag-and-drop.md`, section 3): its details as a line of text where it
    /// was dropped on the text, else at the caret, and its `.ics` attached. The event's text was read from the store as the
    /// drag began; where it is not read yet only the details go in.
    fn take_event(self: &Rc<Self>, event: &crate::drag::Event, x: f64, y: f64) {
        if self.held.borrow().is_none() || self.closing.get() {
            return;
        }
        let buffer = self.body.view().buffer();
        let at = match self.text_mark_at(x, y) {
            Some(mark) => {
                let iter = buffer.iter_at_mark(&mark);
                buffer.delete_mark(&mark);
                iter
            }
            None => buffer.iter_at_mark(&buffer.get_insert()),
        };
        let mut at = at;
        buffer.insert(&mut at, &event.words);
        let ics = event.ics.borrow().clone();
        match ics {
            Some(ics) => match crate::calendar::drag_out::staged(&crate::calendar::drag_out::file_name(&event.title), &ics) {
                Ok(path) => {
                    self.attach(vec![path], None);
                    crate::drag::announce(&self.root, cera_core::drag::EVENT_ATTACHED_WORDS);
                }
                Err(problem) => self.toast(&format!("The event's .ics could not be attached: {problem}")),
            },
            None => {
                self.toast("The event's details were added; its .ics was not ready to attach");
                crate::drag::announce(&self.root, "Event details added");
            }
        }
        self.changed();
    }

    /// A mark in the text at `x`, `y` of the composer, when that is over the text and the draft takes pictures in it.
    fn text_mark_at(&self, x: f64, y: f64) -> Option<gtk::TextMark> {
        if self.plain.get() {
            // Plain text has no pictures in it: dropped there, they are files.
            return None;
        }
        let over = self.root.compute_point(self.body.widget(), &gtk::graphene::Point::new(x as f32, y as f32))?;
        if !self.body.widget().contains(f64::from(over.x()), f64::from(over.y())) {
            return None;
        }
        let in_view = self.root.compute_point(self.body.view(), &gtk::graphene::Point::new(x as f32, y as f32))?;
        let iter = self.body.iter_at_point(f64::from(in_view.x()), f64::from(in_view.y()))?;
        Some(self.body.view().buffer().create_mark(None, &iter, true))
    }

    /// Attach (Ctrl+O): the file chooser, several files at once; through the portal in a Flatpak.
    fn choose_files(self: &Rc<Self>) {
        if self.held.borrow().is_none() || self.closing.get() {
            return;
        }
        let dialog = gtk::FileDialog::builder().title("Attach Files").accept_label("Attach").modal(true).build();
        let parent = self.root.root().and_downcast::<gtk::Window>();
        let weak = Rc::downgrade(self);
        dialog.open_multiple(parent.as_ref(), gio::Cancellable::NONE, move |chosen| {
            let Some(this) = weak.upgrade() else { return };
            let chosen = match chosen {
                Ok(chosen) => chosen,
                Err(error) => {
                    // Closed by the person says nothing; a chooser that could not open says so.
                    if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                        this.toast(&format!("The file chooser did not open: {}", error.message()));
                    }
                    return;
                }
            };
            let paths: Vec<PathBuf> =
                (0..chosen.n_items()).filter_map(|at| chosen.item(at).and_downcast::<gio::File>()).filter_map(|file| file.path()).collect();
            this.attach(paths, None);
            this.body.view().grab_focus();
        });
    }

    /// Attaches the files at `paths`: refused at once, every one, when they would take the message over Proton's
    /// limits, saying why; else each goes on the draft, a picture into the text at `at` when given (a drop on the
    /// text), the rest as files.
    fn attach(self: &Rc<Self>, paths: Vec<PathBuf>, at: Option<gtk::TextMark>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        if self.closing.get() || self.loading.get() || paths.is_empty() {
            return;
        }
        let inline: Vec<bool> = paths.iter().map(|path| at.is_some() && is_picture(path)).collect();
        self.attaching.set(self.attaching.get() + 1);
        self.show_send();
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let all: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
                draft.room_for(&all).await.map_err(|error| error.to_string())?;
                let mut done = Vec::new();
                for (path, inline) in paths.iter().zip(inline) {
                    let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
                    let data = if is_picture(path) { tokio::fs::read(path).await.ok() } else { None };
                    let result = if inline {
                        draft.attach_picture(path).await.map(|(cid, _)| Some(cid))
                    } else {
                        draft.attach(path).await.map(|_| None)
                    };
                    done.push((name, result.map_err(|error| error.to_string()), data));
                }
                Ok::<_, String>(done)
            },
            move |done| {
                let Some(this) = weak.upgrade() else { return };
                this.attaching.set(this.attaching.get().saturating_sub(1));
                match done {
                    Err(problem) => this.toast(&problem),
                    Ok(done) => {
                        for (name, result, data) in done {
                            match result {
                                Ok(Some(cid)) => {
                                    let texture = data.as_deref().and_then(|data| picture_texture(data, PICTURE_MOST));
                                    if let Some(texture) = texture {
                                        let iter = at.as_ref().map(|mark| this.body.view().buffer().iter_at_mark(mark));
                                        this.body.insert_picture(&cid, &texture, iter);
                                        this.pictures.borrow_mut().insert(cid, texture);
                                    }
                                }
                                Ok(None) => {
                                    if let Some(thumbnail) = data.as_deref().and_then(|data| picture_texture(data, THUMBNAIL_MOST)) {
                                        this.thumbnails.borrow_mut().insert(name, thumbnail);
                                    }
                                }
                                Err(problem) => this.toast(&format!("{name} was not attached: {problem}")),
                            }
                        }
                    }
                }
                if let Some(mark) = at {
                    this.body.view().buffer().delete_mark(&mark);
                }
                this.refresh_files();
                this.changed();
            },
        );
    }

    /// A picture pasted into the text: written to Cera's cache for the SDK to copy, then put in at the caret.
    fn paste_picture(self: &Rc<Self>, texture: &gdk::Texture) {
        let Some(paths) = cera_linux::paths::paths() else { return };
        let folder = paths.cache.join("pasted");
        let stamp = glib::DateTime::now_local().ok().and_then(|now| now.format("%Y-%m-%d %H.%M.%S").ok()).unwrap_or_default();
        let path = folder.join(format!("Pasted picture {stamp}.png"));
        let bytes = texture.save_to_png_bytes();
        if std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, &bytes)).is_err() {
            self.toast("The picture could not be pasted: Cera's cache cannot be written");
            return;
        }
        let buffer = self.body.view().buffer();
        // Plain text has no pictures in it: pasted there, a picture is a file.
        let caret = (!self.plain.get()).then(|| buffer.create_mark(None, &buffer.iter_at_mark(&buffer.get_insert()), true));
        self.attach(vec![path.clone()], caret);
        // The SDK has its own copy once attached.
        glib::timeout_add_local_once(Duration::from_secs(30), move || {
            let _ = std::fs::remove_file(path);
        });
    }

    fn detach(self: &Rc<Self>, id: u64) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.detach(id).await.map(|_| ()).map_err(|error| error.to_string()) }, move |done| {
            let Some(this) = weak.upgrade() else { return };
            if let Err(problem) = done {
                this.toast(&format!("Not removed: {problem}"));
            }
            this.refresh_files();
            this.changed();
        });
    }

    /// What a chip dragged out gives: its file, decrypted and written to the person's own staging folder when the
    /// receiving app asks, as an attachment card of a message gives its file (`crate::attachments::Staged`). A file
    /// that has not reached Proton yet, or failed, is not dragged out: it is still on the person's disk.
    fn file_dragged(&self, id: u64) -> Option<gdk::ContentProvider> {
        let file = self.attached.borrow().iter().find(|file| file.id == id)?.clone();
        if file.state != FileState::Uploaded || file.until_saved {
            return None;
        }
        let account = Arc::clone(&self.held.borrow().as_ref()?.open);
        let name = file.name;
        Some(
            crate::attachments::Staged::new(Box::new(move || {
                let (account, name) = (Arc::clone(&account), name.clone());
                Box::pin(async move {
                    account.stage_message_file(id, &name, &crate::attachments::staging()).await.map_err(|error| crate::attachments::words(&error))
                })
            }))
            .upcast::<gdk::ContentProvider>(),
        )
    }

    fn retry(self: &Rc<Self>, id: u64) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.retry(id).await.map(|_| ()).map_err(|error| error.to_string()) }, move |done| {
            let Some(this) = weak.upgrade() else { return };
            if let Err(problem) = done {
                this.toast(&format!("Not tried again: {problem}"));
            }
            this.refresh_files();
        });
    }

    /// Reads the draft's files again and shows them, and keeps reading while one is on its way.
    fn refresh_files(self: &Rc<Self>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.files().await }, move |files| {
            if let (Some(this), Ok(files)) = (weak.upgrade(), files) {
                this.show_files(files);
            }
        });
    }

    fn show_files(self: &Rc<Self>, files: Vec<DraftFile>) {
        {
            let mut thumbnails = self.thumbnails.borrow_mut();
            for file in files.iter().filter(|file| !file.inline) {
                if let Some(thumbnail) = thumbnails.remove(&file.name) {
                    self.files.set_thumbnail(file.id, thumbnail);
                }
            }
        }
        self.files.show(&files);
        let busy = files.iter().any(DraftFile::on_its_way);
        let sender = self.sender.borrow().clone();
        self.show_public_key(files.iter().any(|file| file.is_public_key_of(&sender)));
        self.attached.replace(files);
        self.show_send();
        if busy && self.files_timer.borrow().is_none() {
            let weak = Rc::downgrade(self);
            let timer = glib::timeout_add_local_once(FILES_EVERY, move || {
                if let Some(this) = weak.upgrade() {
                    this.files_timer.replace(None);
                    this.refresh_files();
                }
            });
            self.files_timer.replace(Some(timer));
        }
    }

    /// A short note over the composer: a file refused, and why.
    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(text).timeout(6).build());
    }

    /// What keeps Send from going for the files: one being attached, on its way, or failed.
    fn files_hold_send(&self) -> Option<String> {
        if self.attaching.get() > 0 {
            return Some("wait for the files to be attached".to_owned());
        }
        let files = self.attached.borrow();
        if let Some(file) = files.iter().find(|file| matches!(file.state, FileState::Failed(_))) {
            return Some(format!("{} did not upload; retry or remove it", file.name));
        }
        files.iter().find(|file| file.on_its_way()).map(|file| format!("wait for {} to upload", file.name))
    }

    // --- Proton's extras.

    /// Attach Public Key's check mark: whether the draft carries the sender's key.
    /// The draft's format as the window shows it: the radio pair's mark, and in plain text no "Aa", no format bar and
    /// no format keys (DESIGN.md, "The composer"). Back in rich text, the bar is as "Aa" was last left.
    fn show_format(&self, plain: bool) {
        self.plain.set(plain);
        self.body.set_plain(plain);
        if let Some(action) = self.actions.lookup_action("format").and_downcast::<gio::SimpleAction>() {
            action.set_state(&(if plain { "plain" } else { "rich" }).to_variant());
        }
        self.format_toggle.set_visible(!plain);
        self.format_toggle.set_active(!plain && format_bar_shown());
        for name in [
            "bold",
            "italic",
            "underline",
            "strikethrough",
            "bulleted-list",
            "numbered-list",
            "link",
            "remove-formatting",
            "quote-more",
            "quote-less",
            "indent",
            "outdent",
        ] {
            if let Some(action) = self.actions.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(!plain);
            }
        }
        if !plain {
            self.show_formats(&self.body.formats());
        }
    }

    /// Rich Text or Plain Text, chosen: to plain text it asks first when something would be lost, saying what
    /// (formatting, pictures in the text, a quoted message written as HTML); to rich text the text is kept as it is.
    fn choose_format(self: &Rc<Self>, plain: bool) {
        if plain == self.plain.get() || self.closing.get() || self.loading.get() || self.held.borrow().is_none() {
            // The radio pair keeps the mark of the format in force.
            self.show_format(self.plain.get());
            return;
        }
        let loss = self.body.document().plain_loss();
        // A new message with nothing written loses nothing of the person's (Proton's footer's link is the account's).
        if !plain || loss.is_none() || self.nothing_written(&self.fields()) {
            self.switch_format(plain);
            return;
        }
        // Keep the mark where it is until the person agrees.
        self.show_format(false);
        let dialog = adw::AlertDialog::builder().heading("Switch to Plain Text?").body(loss.words()).build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("plain", "Switch to Plain Text");
        dialog.set_response_appearance("plain", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response == "plain"
                && let Some(this) = weak.upgrade()
            {
                this.switch_format(true);
            }
        });
        dialog.present(Some(&self.root));
    }

    /// Writes the draft in the other format (`OpenDraft::set_plain`) and shows the body as it now stands; saved as
    /// any change is. A new message with nothing written before the switch has nothing written after it.
    fn switch_format(self: &Rc<Self>, plain: bool) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let fields = self.fields();
        let untouched = self.nothing_written(&fields);
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.set_plain(plain, &fields).await.map_err(|error| error.to_string()) }, move |body| {
            let Some(this) = weak.upgrade() else { return };
            match body {
                Ok(body) => {
                    this.loading.set(true);
                    this.body.load(&body, &this.pictures.borrow());
                    this.loading.set(false);
                    this.show_format(plain);
                    if untouched {
                        this.initial.replace(Some(this.fields()));
                    }
                    // Pictures in the text leave a plain draft.
                    this.refresh_files();
                    this.changed();
                    this.body.view().grab_focus();
                }
                Err(problem) => {
                    this.show_format(!plain);
                    this.toast(&format!("Not switched: {problem}"));
                }
            }
        });
    }

    fn show_public_key(&self, on: bool) {
        if let Some(action) = self.actions.lookup_action("public-key").and_downcast::<gio::SimpleAction>() {
            action.set_state(&on.to_variant());
        }
    }

    /// Attach Public Key, chosen: the sender's key put on the draft or taken off, its chip following. The account's
    /// setting is only where a draft begins.
    fn set_public_key(self: &Rc<Self>, on: bool) {
        if self.closing.get() || self.loading.get() {
            return;
        }
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        self.show_public_key(on);
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.set_public_key(on).await }, move |done| {
            let Some(this) = weak.upgrade() else { return };
            if let Err(problem) = done {
                this.toast(&if on { format!("Public key not attached: {problem}") } else { format!("Public key not removed: {problem}") });
            }
            this.refresh_files();
        });
    }

    /// Password: a popover over its button (or the folded menu's) with Password, Repeat and Hint, saying what outside
    /// recipients get; Set once the two agree and are long enough, and Remove when there is one.
    fn password_popover(self: &Rc<Self>) {
        if self.held.borrow().is_none() || self.closing.get() {
            return;
        }
        let has = self.shown_extras.borrow().password.clone();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_start(6).margin_end(6).margin_top(6).margin_bottom(6).width_request(340).build();
        let title = gtk::Label::builder().label("Password Protection").xalign(0.0).build();
        title.add_css_class("heading");
        content.append(&title);
        let about = gtk::Label::builder()
            .label("Recipients outside Proton get a link and open the message on Proton's page with this password, for 28 days. Tell them the password another way. Proton users get it as usual.")
            .wrap(true)
            .xalign(0.0)
            .max_width_chars(44)
            .build();
        about.add_css_class("dimmed");
        content.append(&about);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("boxed-list");
        let password = adw::PasswordEntryRow::builder().title("Password").build();
        let repeat = adw::PasswordEntryRow::builder().title("Repeat").build();
        let hint = adw::EntryRow::builder().title("Hint (optional)").text(has.clone().flatten().unwrap_or_default()).build();
        list.append(&password);
        list.append(&repeat);
        list.append(&hint);
        content.append(&list);
        let said = gtk::Label::builder().xalign(0.0).wrap(true).build();
        said.add_css_class("dimmed");
        content.append(&said);
        let buttons = gtk::Box::builder().spacing(6).build();
        let remove = gtk::Button::builder().label("Remove").visible(has.is_some()).build();
        remove.add_css_class("destructive-action");
        let set = gtk::Button::builder().label("Set").hexpand(true).halign(gtk::Align::End).sensitive(false).build();
        set.add_css_class("suggested-action");
        buttons.append(&remove);
        buttons.append(&set);
        content.append(&buttons);
        let anchor: gtk::Widget = if self.extras.password.is_visible() { self.extras.password.clone().upcast() } else { self.extras.menu.clone().upcast() };
        let popover = gtk::Popover::builder().child(&content).build();
        popover.set_parent(&anchor);
        popover.connect_closed(|popover| {
            // Gone once closed: the next one is made afresh.
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        // What Set would do, said before it is pressed.
        let check = {
            let (password, repeat, said, set) = (password.clone(), repeat.clone(), said.clone(), set.clone());
            move || {
                let (typed, again) = (password.text(), repeat.text());
                let problem = if typed.chars().count() < 8 {
                    Some(if typed.is_empty() { "At least 8 characters" } else { "At least 8 characters: Proton wants no fewer" })
                } else if again != typed {
                    Some(if again.is_empty() { "Type it again in Repeat" } else { "The two passwords differ" })
                } else {
                    None
                };
                said.set_label(problem.unwrap_or("Set gives the message this password"));
                set.set_sensitive(problem.is_none());
            }
        };
        check();
        for row in [&password, &repeat] {
            let check = check.clone();
            row.connect_changed(move |_| check());
        }
        let weak = Rc::downgrade(self);
        let apply = {
            let (password, hint, popover) = (password.clone(), hint.clone(), popover.clone());
            move || {
                let Some(this) = weak.upgrade() else { return };
                let (typed, hint) = (password.text().to_string(), hint.text().to_string());
                popover.popdown();
                this.set_password(typed, hint);
            }
        };
        let on_set = apply.clone();
        set.connect_clicked(move |_| on_set());
        let (enter, ready) = (apply, set.clone());
        repeat.connect_entry_activated(move |_| {
            if ready.is_sensitive() {
                enter();
            }
        });
        let weak = Rc::downgrade(self);
        let closing = popover.clone();
        remove.connect_clicked(move |_| {
            closing.popdown();
            if let Some(this) = weak.upgrade() {
                this.remove_password();
            }
        });
        popover.popup();
        password.grab_focus();
    }

    fn set_password(self: &Rc<Self>, password: String, hint: String) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                draft.set_password(&password, Some(&hint)).await?;
                draft.password().await
            },
            move |done| {
                let Some(this) = weak.upgrade() else { return };
                match done {
                    Ok(password) => {
                        let mut extras = this.shown_extras.borrow().clone();
                        extras.password = password.map(|password| password.hint);
                        this.show_extras(&extras);
                        this.refresh_tokens();
                    }
                    Err(problem) => this.toast(&format!("Password not set: {problem}")),
                }
            },
        );
    }

    fn remove_password(self: &Rc<Self>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.remove_password().await }, move |done| {
            let Some(this) = weak.upgrade() else { return };
            match done {
                Ok(()) => {
                    let mut extras = this.shown_extras.borrow().clone();
                    extras.password = None;
                    this.show_extras(&extras);
                    this.refresh_tokens();
                }
                Err(problem) => this.toast(&format!("Password not removed: {problem}")),
            }
        });
    }

    /// Shows `expiry` and who it reaches: the button's words in the accent colour ("Expires in 1 day"), the line
    /// above the body, and Expiration's menus rebuilt so their times are the moment's.
    fn show_expiry(self: &Rc<Self>, expiry: Expiry, reach: ExpiryReach) {
        self.expiry.set(expiry);
        // The choice in force, marked in Expiration's menu.
        let chosen = match expiry {
            Expiry::Never => "",
            Expiry::OneHour => "1h",
            Expiry::OneDay => "1d",
            Expiry::ThreeDays => "3d",
            Expiry::At(at) if self.week.get() == Some(at) => "1w",
            Expiry::At(_) => "custom",
        };
        if let Some(action) = self.actions.lookup_action("expire").and_downcast::<gio::SimpleAction>() {
            action.set_state(&chosen.to_variant());
        }
        let mut extras = self.shown_extras.borrow().clone();
        extras.expiry = expiry_button_words(expiry).map(|button| (button, expiry_row_words(expiry, &reach)));
        self.reach.replace(reach);
        self.show_extras(&extras);
        self.extras.expiration.set_tooltip_text(Some(if expiry == Expiry::Never { "Expiration" } else { "Expiration: Change or Remove" }));
    }

    /// The expiry's menus, made afresh each time one opens, so each choice says the time it means then.
    fn follow_expiry_menus(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.extras.expiration.set_create_popup_func(move |button| {
            if let Some(this) = weak.upgrade() {
                button.set_menu_model(Some(&expiration_menu(this.expiry.get())));
            }
        });
        let weak = Rc::downgrade(self);
        self.extras.menu.set_create_popup_func(move |button| {
            if let Some(this) = weak.upgrade() {
                button.set_menu_model(Some(&message_menu(this.narrow.get(), this.expiry.get(), &this.bookings.borrow())));
            }
        });
    }

    /// Expiration's choice `when`: 1 hour, 1 day, 3 days (Proton's, counted from the send), 1 week (a week from now),
    /// or a time of one's own.
    fn expire(self: &Rc<Self>, when: &str) {
        let now = glib::DateTime::now_local().map(|now| now.to_unix().max(0) as u64).unwrap_or_default();
        match when {
            "1h" => self.set_expiry(Expiry::OneHour),
            "1d" => self.set_expiry(Expiry::OneDay),
            "3d" => self.set_expiry(Expiry::ThreeDays),
            "1w" => {
                self.week.set(Some(now + 7 * 86400));
                self.set_expiry(Expiry::At(now + 7 * 86400));
            }
            "custom" => {
                let suggested = match self.expiry.get() {
                    Expiry::At(at) if at > now + EXPIRY_LEAST => at,
                    _ => now + 86400,
                };
                let picking = Picking {
                    heading: "Expires At",
                    accept: "Set",
                    earliest: EXPIRY_LEAST,
                    latest: Some(EXPIRY_MOST),
                    said: |at| format!("Expires {}", schedule_words(at)),
                    too_soon: "Choose a time at least 15 minutes from now",
                    too_late: "Proton keeps an expiring message at most 28 days",
                };
                self.pick_time(suggested, picking, |this, at| this.set_expiry(Expiry::At(at)));
            }
            _ => {}
        }
    }

    /// Change, on the expiry's line: Expiration's menu, from its button or, in a narrow window, the folded menu.
    fn change_expiry(self: &Rc<Self>) {
        if self.extras.expiration.is_visible() {
            self.extras.expiration.popup();
        } else {
            self.extras.menu.popup();
        }
    }

    fn set_expiry(self: &Rc<Self>, expiry: Expiry) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                draft.set_expiry(expiry).await?;
                let reach = draft.expiry_reach().await.unwrap_or_default();
                Ok::<_, MailError>((draft.expiry().await?, reach))
            },
            move |done| {
                let Some(this) = weak.upgrade() else { return };
                match done {
                    Ok((expiry, reach)) => this.show_expiry(expiry, reach),
                    Err(problem) => this.toast(&format!("Expiration not set: {problem}")),
                }
            },
        );
    }

    /// Who the expiry reaches, read again: the recipients or the password changed.
    fn refresh_reach(self: &Rc<Self>) {
        if self.expiry.get() == Expiry::Never {
            return;
        }
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(async move { draft.expiry_reach().await }, move |reach| {
            if let (Some(this), Ok(reach)) = (weak.upgrade(), reach) {
                let expiry = this.expiry.get();
                this.show_expiry(expiry, reach);
            }
        });
    }

    /// Before a send with an expiry that misses someone: says who, and sends only if the person says so (Proton's
    /// web app's "Send without expiration?"); Set Password… instead opens the password.
    fn confirm_unexpiring(self: &Rc<Self>, at: Option<u64>) -> bool {
        let unreached = self.reach.borrow().unreached.clone();
        if self.expiry.get() == Expiry::Never || unreached.is_empty() {
            return true;
        }
        let (who, them) = (names(&unreached), if unreached.len() == 1 { "1 Recipient" } else { "Some Recipients" });
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Send Without Expiration to {them}?"))
            .body(format!(
                "{who} cannot receive an expiring message: outside Proton and without a password, it stays in their mailbox. It still expires for the rest."
            ))
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("password", "Set Password…");
        dialog.add_response("send", "Send Anyway");
        dialog.set_response_appearance("send", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            let Some(this) = weak.upgrade() else { return };
            match response {
                "send" => {
                    if let Some(draft) = this.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) {
                        draft.accept_unexpiring(&unreached);
                    }
                    this.send_accepted(at);
                }
                "password" => this.password_popover(),
                _ => {}
            }
        });
        dialog.present(Some(&self.root));
        false
    }

    /// Every token as the draft now has it: a password set or taken off changes what outside recipients get.
    fn refresh_tokens(self: &Rc<Self>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let mut all = Vec::new();
                for field in Field::ALL {
                    all.push((field, draft.tokens(field).await.unwrap_or_default()));
                }
                all
            },
            move |all| {
                let Some(this) = weak.upgrade() else { return };
                for (field, tokens) in all {
                    this.recipient_field(field).update(&tokens);
                }
                this.show_send();
                this.refresh_reach();
            },
        );
    }

    // --- Recipients.

    fn recipient_fields(&self) -> [&Recipients; 3] {
        [&self.to, &self.cc, &self.bcc]
    }

    fn recipient_field(&self, field: Field) -> &Recipients {
        match field {
            Field::To => &self.to,
            Field::Cc => &self.cc,
            Field::Bcc => &self.bcc,
        }
    }

    /// Queues `job` behind the draft's work before it.
    fn job(&self, job: impl Future<Output = ()> + Send + 'static) {
        let _ = self.jobs.try_send(Box::pin(job));
    }

    /// `then`, after every field's tokens are put on `draft` as they stand now.
    fn recipients_job(&self, draft: &Arc<OpenDraft>, then: impl Future<Output = ()> + Send + 'static) -> impl Future<Output = ()> + Send + 'static {
        let wanted: Vec<(Field, Vec<Wanted>)> = self.recipient_fields().iter().map(|field| (field.field(), field.wanted())).collect();
        let draft = Arc::clone(draft);
        async move {
            for (field, wanted) in wanted {
                if let Err(error) = draft.set_recipients(field, &wanted).await {
                    glib::g_warning!("cera", "The recipients could not be put on the draft: {error}");
                }
            }
            then.await;
        }
    }

    /// A field's tokens changed: they go on the draft at once, so the SDK checks what is new, and the draft is saved
    /// once the person stops.
    fn recipients_changed(self: &Rc<Self>, field: Field) {
        self.show_send();
        self.show_summary();
        if self.loading.get() || self.closing.get() {
            return;
        }
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let wanted = self.recipient_field(field).wanted();
        self.job(async move {
            if let Err(error) = draft.set_recipients(field, &wanted).await {
                glib::g_warning!("cera", "The recipients could not be put on the draft: {error}");
            }
        });
        self.changed();
    }

    /// Follows the SDK's checks of the held draft's recipients, each token taking up its state, until the window
    /// closes or the draft is another (From moved it to another account).
    fn watch_recipients(self: &Rc<Self>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        let (tell, told) = async_channel::unbounded::<Vec<(Field, Vec<Token>)>>();
        let watched = Arc::clone(&draft);
        tasks::runtime().spawn(async move {
            let mut watch = watched.watch_recipients();
            loop {
                tokio::select! {
                    change = watch.next() => {
                        let Some(change) = change else { break };
                        if tell.send(change).await.is_err() {
                            break;
                        }
                    }
                    // A window gone stops the watch, though the draft says nothing more.
                    () = tokio::time::sleep(Duration::from_secs(5)) => if tell.is_closed() { break },
                }
            }
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(change) = told.recv().await {
                let Some(this) = weak.upgrade() else { break };
                let current = this.held.borrow().as_ref().is_some_and(|held| Arc::ptr_eq(&held.draft, &draft));
                if !current || this.closing.get() {
                    break;
                }
                for (field, tokens) in change {
                    this.recipient_field(field).update(&tokens);
                }
                this.show_send();
                this.refresh_reach();
            }
        });
    }

    /// Send, and Schedule Send's choices, once there is a recipient mail can go to; until then its tooltip says so.
    fn show_send(&self) {
        let any = !self.loading.get() && self.recipient_fields().iter().any(|field| field.can_send());
        let held = self.files_hold_send();
        for name in ["send", "schedule"] {
            if let Some(action) = self.actions.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(any && held.is_none());
            }
        }
        let tip = match (any, held) {
            (false, _) => "Send (Ctrl+Return): add a recipient mail can go to first".to_owned(),
            (true, Some(why)) => format!("Send (Ctrl+Return): {why}"),
            (true, None) => "Send (Ctrl+Return)".to_owned(),
        };
        self.send_box.set_tooltip_text(Some(&tip));
        self.send_button.set_tooltip_text(Some(&tip));
    }

    /// Schedule Send's choices on Send's arrow, each saying the day and time it means (DESIGN.md, "The composer"):
    /// tomorrow and Monday at 08:00, as Proton gives them; Custom… on a plan that allows a time of one's own.
    fn show_schedule(&self, times: Option<ScheduleTimes>) {
        self.schedule_times.set(times);
        let menu = gio::Menu::new();
        if let Some(times) = times {
            let mut each = vec![("tomorrow", format!("Tomorrow, {}", date_and_clock(times.tomorrow)))];
            if let Some(monday) = times.monday {
                each.push(("monday", format!("Monday, {}", date_and_clock(monday))));
            }
            if times.custom {
                each.push(("custom", "Custom…".to_owned()));
            }
            for (when, words) in each {
                let item = gio::MenuItem::new(Some(&words), None);
                item.set_action_and_target_value(Some("composer.schedule"), Some(&when.to_variant()));
                menu.append_item(&item);
            }
        }
        self.send_button.set_menu_model(Some(&menu));
    }

    /// Send: the window closes at once, and the message goes through the queue, `crate::sending` telling how it goes;
    /// at `at` (seconds since the Unix epoch) for Schedule Send.
    fn send(self: &Rc<Self>, at: Option<u64>) {
        if self.loading.get() || self.closing.get() {
            return;
        }
        // An address typed and not yet a token is one now, so it goes too.
        for field in self.recipient_fields() {
            field.finish();
        }
        if !self.recipient_fields().iter().any(|field| field.can_send()) || self.files_hold_send().is_some() {
            return;
        }
        if self.confirm_unexpiring(at) {
            self.send_accepted(at);
        }
    }

    /// Send, everything checked and every question answered.
    fn send_accepted(self: &Rc<Self>, at: Option<u64>) {
        if self.loading.get() || self.closing.get() {
            return;
        }
        let Some((account, open, draft)) =
            self.held.borrow().as_ref().map(|held| (held.account, Arc::clone(&held.open), Arc::clone(&held.draft)))
        else {
            return;
        };
        let fields = self.fields();
        self.closing.set(true);
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        let (queued, take_queued) = tokio::sync::oneshot::channel();
        let (sending, written) = (Arc::clone(&draft), fields.clone());
        // After the draft's work before it, its recipients as they stand now.
        self.job(self.recipients_job(&draft, async move {
            let started = match at {
                None => sending.send_now(&written).await,
                Some(at) => sending.schedule(&written, at).await,
            };
            let _ = queued.send(started);
        }));
        let outgoing = crate::sending::Outgoing {
            user_id: self.accounts[account].0.user_id.clone(),
            open,
            draft,
            subject: fields.subject.clone(),
        };
        crate::sending::start(outgoing, at, async move {
            take_queued.await.unwrap_or_else(|_| Err(MailError::Sdk("the composer closed before the message was queued".into())))
        });
        self.held.replace(None);
        self.close();
    }

    /// Schedule Send's choice `when`: tomorrow, Monday, or a time of one's own from a dialog.
    fn schedule(self: &Rc<Self>, when: &str) {
        let Some(times) = self.schedule_times.get() else { return };
        match when {
            "tomorrow" => self.send(Some(times.tomorrow)),
            "monday" => {
                if let Some(monday) = times.monday {
                    self.send(Some(monday));
                }
            }
            "custom" if times.custom => self.custom_schedule(times.tomorrow),
            _ => {}
        }
    }

    /// Custom…: a day and a time of day, in the desktop's clock format, the time it means said below before it is
    /// chosen (Go To's rule 8); Schedule only for a time far enough ahead.
    fn custom_schedule(self: &Rc<Self>, suggested: u64) {
        let picking = Picking {
            heading: "Schedule Send",
            accept: "Schedule",
            earliest: SCHEDULE_AHEAD,
            latest: None,
            said: |at| format!("Sends {}", schedule_words(at)),
            too_soon: "Choose a time at least two minutes from now",
            too_late: "",
        };
        self.pick_time(suggested, picking, |this, at| this.send(Some(at)));
    }

    /// A dialog for a day and a time of day, in the desktop's clock format, what the time chosen means said below
    /// before it is accepted (Go To's rule 8), accepted only between `picking.earliest` and `picking.latest` from now.
    fn pick_time(self: &Rc<Self>, suggested: u64, picking: Picking, picked: impl Fn(&Rc<Self>, u64) + 'static) {
        let Ok(start) = glib::DateTime::from_unix_local(suggested as i64) else { return };
        let calendar = gtk::Calendar::new();
        calendar.select_day(&start);
        let twelve = crate::clock::twelve_hour();
        let hour = gtk::SpinButton::with_range(if twelve { 1.0 } else { 0.0 }, if twelve { 12.0 } else { 23.0 }, 1.0);
        hour.set_value(f64::from(if twelve { (start.hour() + 11) % 12 + 1 } else { start.hour() }));
        hour.update_property(&[gtk::accessible::Property::Label("Hour")]);
        let minute = gtk::SpinButton::with_range(0.0, 59.0, 5.0);
        minute.set_value(f64::from(start.minute()));
        minute.update_property(&[gtk::accessible::Property::Label("Minute")]);
        // Two digits, as a clock shows minutes.
        minute.connect_output(|spin| {
            spin.set_text(&format!("{:02}", spin.value() as i32));
            glib::Propagation::Stop
        });
        let half = gtk::DropDown::from_strings(&["AM", "PM"]);
        half.set_selected(u32::from(start.hour() >= 12));
        half.set_visible(twelve);
        let clock = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).build();
        clock.append(&hour);
        clock.append(&gtk::Label::new(Some(":")));
        clock.append(&minute);
        clock.append(&half);
        let said = gtk::Label::builder().wrap(true).build();
        said.add_css_class("dimmed");
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        content.append(&calendar);
        content.append(&clock);
        content.append(&said);
        let dialog = adw::AlertDialog::builder().heading(picking.heading).build();
        dialog.set_extra_child(Some(&content));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("accept", picking.accept);
        dialog.set_response_appearance("accept", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("accept"));
        dialog.set_close_response("cancel");
        let chosen: Rc<Cell<Option<u64>>> = Rc::default();
        let read = {
            let (calendar, hour, minute, half, said, dialog, chosen) =
                (calendar.clone(), hour.clone(), minute.clone(), half.clone(), said.clone(), dialog.clone(), Rc::clone(&chosen));
            move || {
                let day = calendar.date();
                let mut hours = hour.value() as i32;
                if twelve {
                    hours = hours % 12 + if half.selected() == 1 { 12 } else { 0 };
                }
                let at = glib::DateTime::from_local(day.year(), day.month(), day.day_of_month(), hours, minute.value() as i32, 0.0)
                    .ok()
                    .map(|time| time.to_unix().max(0) as u64);
                let now = glib::DateTime::now_local().map(|now| now.to_unix().max(0) as u64).unwrap_or_default();
                let late = |at: u64| picking.latest.is_some_and(|latest| at > now + latest);
                let fine = at.filter(|&at| at >= now + picking.earliest && !late(at));
                said.set_label(&match (at, fine) {
                    (_, Some(at)) => (picking.said)(at),
                    (Some(at), None) if late(at) => picking.too_late.to_owned(),
                    (Some(_), None) => picking.too_soon.to_owned(),
                    (None, None) => "That time does not exist here".to_owned(),
                });
                chosen.set(fine);
                dialog.set_response_enabled("accept", fine.is_some());
            }
        };
        read();
        for spin in [&hour, &minute] {
            let read = read.clone();
            spin.connect_value_changed(move |_| read());
        }
        let again = read.clone();
        calendar.connect_day_selected(move |_| again());
        // A month or year turned moves the day chosen with it, saying nothing of it: read again.
        let again = read.clone();
        calendar.connect_next_month(move |_| again());
        let again = read.clone();
        calendar.connect_prev_month(move |_| again());
        let again = read.clone();
        calendar.connect_next_year(move |_| again());
        let again = read.clone();
        calendar.connect_prev_year(move |_| again());
        half.connect_selected_notify(move |_| read());
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response == "accept"
                && let (Some(this), Some(at)) = (weak.upgrade(), chosen.get())
            {
                picked(&this, at);
            }
        });
        dialog.present(Some(&self.root));
    }

    // --- Commands.

    fn add_actions(self: &Rc<Self>) {
        let plain = |name: &str, run: fn(&Rc<Composer>)| {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    run(&this);
                }
            });
            self.actions.add_action(&action);
        };
        plain("show-cc", |this| {
            this.cc_row.set_visible(true);
            this.cc.grab_focus();
        });
        plain("show-bcc", |this| {
            this.bcc_row.set_visible(true);
            this.bcc.grab_focus();
        });
        plain("save", |this| this.save());
        plain("escape", |this| this.escape());
        plain("delete-draft", |this| this.delete_draft());
        plain("show-shortcuts", |this| {
            crate::shortcuts::show(this.root.upcast_ref::<gtk::Widget>(), cera_core::shortcuts::Window::Composer);
        });
        plain("link", |this| this.link());
        let booking = gio::SimpleAction::new("booking-link", Some(glib::VariantTy::STRING));
        {
            let weak = Rc::downgrade(self);
            booking.connect_activate(move |_, id| {
                if let (Some(this), Some(id)) = (weak.upgrade(), id.and_then(|id| id.get::<String>())) {
                    this.insert_booking_link(&id);
                }
            });
        }
        self.actions.add_action(&booking);
        plain("remove-formatting", |this| this.body.remove_formatting());
        plain("quote-more", |this| this.body.quote(true));
        plain("quote-less", |this| this.body.quote(false));
        plain("indent", |this| {
            this.body.indent_items(true);
        });
        plain("outdent", |this| {
            this.body.indent_items(false);
        });
        // Shown where they go, and built with sending and Proton's extras (ROADMAP.md).
        plain("send", |this| this.send(None));
        plain("pop-out", |this| this.pop_out());
        let schedule = gio::SimpleAction::new("schedule", Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(self);
        schedule.connect_activate(move |_, when| {
            if let (Some(this), Some(when)) = (weak.upgrade(), when.and_then(|when| when.get::<String>())) {
                this.schedule(&when);
            }
        });
        self.actions.add_action(&schedule);
        plain("attach", |this| this.choose_files());
        plain("password", |this| this.password_popover());
        plain("remove-password", |this| this.remove_password());
        plain("remove-expiry", |this| this.set_expiry(Expiry::Never));
        plain("change-expiry", |this| this.change_expiry());
        // Stateful, so the menu marks the choice in force (`show_expiry`).
        let expire = gio::SimpleAction::new_stateful("expire", Some(glib::VariantTy::STRING), &"".to_variant());
        let weak = Rc::downgrade(self);
        expire.connect_activate(move |_, when| {
            if let (Some(this), Some(when)) = (weak.upgrade(), when.and_then(|when| when.get::<String>())) {
                this.expire(&when);
            }
        });
        self.actions.add_action(&expire);
        // Rich Text and Plain Text, a radio pair: the state is the draft's format (`show_format`).
        let format = gio::SimpleAction::new_stateful("format", Some(glib::VariantTy::STRING), &"rich".to_variant());
        let weak = Rc::downgrade(self);
        format.connect_activate(move |_, chosen| {
            if let (Some(this), Some(chosen)) = (weak.upgrade(), chosen.and_then(|chosen| chosen.get::<String>())) {
                this.choose_format(chosen == "plain");
            }
        });
        self.actions.add_action(&format);
        plain("toggle-format", |this| this.choose_format(!this.plain.get()));
        // Attach Public Key, its check mark the draft's state (`show_public_key`).
        let public_key = gio::SimpleAction::new_stateful("public-key", None, &false.to_variant());
        let weak = Rc::downgrade(self);
        public_key.connect_activate(move |action, _| {
            let Some(this) = weak.upgrade() else { return };
            let on = !action.state().and_then(|state| state.get::<bool>()).unwrap_or(false);
            this.set_public_key(on);
        });
        self.actions.add_action(&public_key);
        for (name, mark) in [("bold", Mark::Bold), ("italic", Mark::Italic), ("underline", Mark::Underline), ("strikethrough", Mark::Strike)] {
            let action = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let body = self.body.clone();
            action.connect_activate(move |_, _| body.toggle(mark));
            self.actions.add_action(&action);
        }
        for (name, ordered) in [("bulleted-list", false), ("numbered-list", true)] {
            let action = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let body = self.body.clone();
            action.connect_activate(move |_, _| body.toggle_list(ordered));
            self.actions.add_action(&action);
        }
        let from = gio::SimpleAction::new_stateful("from", Some(glib::VariantTy::STRING), &"".to_variant());
        let weak = Rc::downgrade(self);
        from.connect_activate(move |_, chosen| {
            let (Some(this), Some(chosen)) = (weak.upgrade(), chosen.and_then(|chosen| chosen.get::<String>())) else { return };
            if let Some((account, email)) = chosen.split_once(':')
                && let Ok(account) = account.parse::<usize>()
            {
                this.change_from(account, email.to_owned());
            }
        });
        self.actions.add_action(&from);
        self.root.insert_action_group("composer", Some(&self.actions));
    }

    /// The composer's keys (`docs/shortcuts.md`, "Composer"): the window's, and the body's while it has the focus.
    fn add_keys(&self) {
        let shortcut = |keys: &str, action: &str| {
            gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(keys), Some(gtk::NamedAction::new(action)))
        };
        let bindings = cera_core::composer_commands::linux_bindings();
        let add = |controller: &gtk::ShortcutController, names: &[&str]| {
            for (name, keys) in bindings.iter().filter(|(name, _)| names.contains(name)).copied() {
                let action = format!("composer.{name}");
                controller.add_shortcut(shortcut(keys, action.as_str()));
            }
        };
        let window = gtk::ShortcutController::new();
        window.set_scope(gtk::ShortcutScope::Local);
        add(&window, &["save", "show-cc", "show-bcc", "attach", "toggle-format", "escape"]);
        self.root.add_controller(window);
        let dialog_keys = gtk::ShortcutController::new();
        dialog_keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        dialog_keys.add_shortcut(shortcut(cera_core::shortcuts::SHORTCUTS_KEY, "composer.show-shortcuts"));
        self.root.add_controller(dialog_keys);
        // Before the text: GTK's text views and fields take Ctrl+Shift+Delete for deleting to the line's end, and the
        // text view Ctrl+Return for a new line.
        let first = gtk::ShortcutController::new();
        first.set_propagation_phase(gtk::PropagationPhase::Capture);
        // Before the Mail window's Star, which an inline reply's Ctrl+D would otherwise be.
        add(&first, &["delete-draft", "send", "pop-out"]);
        self.root.add_controller(first);
        let body = gtk::ShortcutController::new();
        body.set_propagation_phase(gtk::PropagationPhase::Capture);
        add(
            &body,
            &[
                "bold",
                "italic",
                "underline",
                "strikethrough",
                "link",
                "quote-more",
                "quote-less",
                "remove-formatting",
            ],
        );
        self.body.view().add_controller(body);
    }

    /// The format bar's buttons as the caret's or the selection's look is.
    fn show_formats(&self, formats: &Formats) {
        let set = |name: &str, on: bool| {
            if let Some(action) = self.actions.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_state(&on.to_variant());
            }
        };
        set("bold", formats.marks.bold);
        set("italic", formats.marks.italic);
        set("underline", formats.marks.underline);
        set("strikethrough", formats.marks.strike);
        set("bulleted-list", formats.list == Some(false));
        set("numbered-list", formats.list == Some(true));
        let enable = |name: &str, on: bool| {
            if let Some(action) = self.actions.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        let rich = !self.plain.get();
        enable("quote-less", rich && formats.quote > 0);
        enable("indent", rich && formats.list.is_some());
        enable("outdent", rich && formats.list.is_some());
    }

    /// Escape: the format bar closes first, and only then the window (a popover, the spelling menu or a dialog takes
    /// its own Escape before this). Hiding the bar this way is not remembered: the next composer shows it as "Aa" left it.
    fn escape(self: &Rc<Self>) {
        if self.format_toggle.is_visible() && self.format_toggle.is_active() {
            self.format_toggle.set_active(false);
            self.body.view().grab_focus();
        } else if self.window.borrow().is_some() {
            self.close();
        } else {
            self.leave();
        }
    }

    /// Escape from an inline reply: the draft is saved and stays, and the focus goes to the conversation below it,
    /// which gives the Mail window its keys back (Go To's Ctrl+K among them).
    fn leave(self: &Rc<Self>) {
        self.save();
        let next = self.root.next_sibling();
        if !next.is_some_and(|next| next.child_focus(gtk::DirectionType::TabForward)) {
            self.mail.with_list(crate::message_list::MessageList::focus);
        }
    }

    /// Link… (Ctrl+K): an address for the selection or the link at the caret, or text and an address at the caret.
    fn link(self: &Rc<Self>) {
        let (text, address) = self.body.link_start();
        let dialog = adw::AlertDialog::builder().heading(if address.is_some() { "Edit Link" } else { "Add Link" }).build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("boxed-list");
        let words = adw::EntryRow::builder().title("Text").build();
        if text.is_none() {
            list.append(&words);
        }
        let place = adw::EntryRow::builder().title("Address").text(address.clone().unwrap_or_default()).build();
        place.set_input_purpose(gtk::InputPurpose::Url);
        list.append(&place);
        dialog.set_extra_child(Some(&list));
        dialog.add_response("cancel", "Cancel");
        if address.is_some() {
            dialog.add_response("remove", "Remove Link");
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        }
        dialog.add_response("apply", if address.is_some() { "Change" } else { "Add" });
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        place.set_activates_default(true);
        words.set_activates_default(true);
        let check = {
            let (dialog, place) = (dialog.clone(), place.clone());
            move || dialog.set_response_enabled("apply", link_address(&place.text()).is_some())
        };
        check();
        place.connect_changed(move |_| check());
        let weak = Rc::downgrade(self);
        let (typed_words, typed_place) = (words.clone(), place.clone());
        dialog.connect_response(None, move |_, response| {
            let (words, place) = (&typed_words, &typed_place);
            let Some(this) = weak.upgrade() else { return };
            match response {
                "apply" => {
                    if let Some(address) = link_address(&place.text()) {
                        this.body.set_link(Some(&address), &words.text());
                    }
                }
                "remove" => this.body.set_link(None, ""),
                _ => {}
            }
            this.body.view().grab_focus();
        });
        dialog.present(Some(&self.root));
        if text.is_none() {
            words.grab_focus();
        } else {
            place.grab_focus();
        }
    }

    /// The recipients' tokens are named by the cards of `open`'s contacts first (`cera_core::card_names`).
    fn writes_from(&self, open: &OpenAccount) {
        for field in [&self.to, &self.cc, &self.bcc] {
            field.set_account(&open.user_id);
        }
    }

    /// The account's booking pages, for the menu: kept by the core, so none is asked for on a free plan.
    fn read_bookings(self: &Rc<Self>, open: Arc<OpenAccount>) {
        let weak = Rc::downgrade(self);
        tasks::run(async move { open.composer_booking_pages().await }, move |pages| {
            if let Some(this) = weak.upgrade() {
                this.bookings.replace(pages);
            }
        });
    }

    /// Insert ▸ Booking Link: the web composer's line, "Here is my availability:" and the page's name linked to it (in
    /// plain text, its link).
    fn insert_booking_link(&self, id: &str) {
        let Some((lead, name, link)) = self.bookings.borrow().iter().find(|page| page.id == id).map(|page| {
            let (lead, name, link) = page.insert_line();
            (lead.to_owned(), name.to_owned(), link.to_owned())
        }) else {
            return;
        };
        let buffer = self.body.view().buffer();
        if self.plain.get() {
            buffer.insert_interactive_at_cursor(&format!("{lead} {link}"), true);
        } else {
            buffer.insert_interactive_at_cursor(&format!("{lead} "), true);
            self.body.set_link(Some(&link), &name);
        }
        self.body.view().grab_focus();
    }

    /// Discard Draft…: asks first only when Proton has the draft; then the window closes and the draft goes.
    fn delete_draft(self: &Rc<Self>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        if !draft.at_proton() {
            self.discard_and_close();
            return;
        }
        let dialog = adw::AlertDialog::builder()
            .heading("Discard Draft?")
            .body("The draft will be removed from Drafts on all your devices.")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Discard");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response == "delete"
                && let Some(this) = weak.upgrade()
            {
                this.discard_and_close();
            }
        });
        dialog.present(Some(&self.root));
    }

    /// The window closes at once. A new message with nothing written goes at once and says nothing; any other draft
    /// is thrown away only once the Mail window's "Draft discarded" toast has gone, so its Undo opens the draft again
    /// as it was, with what was written since the last save, and nothing was asked of Proton.
    fn discard_and_close(&self) {
        let fields = (!self.loading.get()).then(|| self.fields());
        let empty = fields.as_ref().is_none_or(|fields| self.nothing_written(fields));
        self.closing.set(true);
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        if let Some(held) = self.held.borrow_mut().take() {
            match fields {
                Some(fields) if !(held.began_here && empty) => discard_later(&self.mail, held, self.draft_id.get(), fields),
                _ => {
                    let draft = held.draft;
                    tasks::runtime().spawn(async move {
                        if let Ok(pending) = draft.discard().await {
                            let _ = pending.done(Duration::from_secs(60)).await;
                        }
                    });
                }
            }
        }
        self.close();
    }

    /// From: another address of the same account (its signature swapped in), or one of another account (the draft
    /// moves there: a new draft with what is written, the old one thrown away).
    fn change_from(self: &Rc<Self>, account: usize, email: String) {
        let Some((current, draft, began_here)) =
            self.held.borrow().as_ref().map(|held| (held.account, Arc::clone(&held.draft), held.began_here))
        else {
            return;
        };
        let Some((_, open)) = self.accounts.get(account).cloned() else { return };
        let fields = self.fields();
        // A From changed before anything is written leaves nothing written.
        let untouched = self.nothing_written(&fields);
        let weak = Rc::downgrade(self);
        if account == current {
            let chosen = email.clone();
            tasks::run(async move { draft.change_sender(&chosen, &fields).await.map_err(|error| error.to_string()) }, move |body| {
                let Some(this) = weak.upgrade() else { return };
                match body {
                    Ok(body) => {
                        this.loading.set(true);
                        this.body.load(&body, &this.pictures.borrow());
                        this.loading.set(false);
                        this.show_from(&email);
                        if untouched {
                            this.initial.replace(Some(this.fields()));
                        }
                        // The key is the new address's now.
                        this.refresh_files();
                        this.changed();
                    }
                    Err(problem) => this.set_state(&format!("Not changed: {problem}"), true),
                }
            });
            return;
        }
        let saved = draft.at_proton();
        let chosen = email.clone();
        // The key goes as it was chosen here, not as the other account's setting would begin a draft.
        let keyed = self.actions.lookup_action("public-key").and_then(|action| action.state()).and_then(|state| state.get::<bool>()).unwrap_or(false);
        // And in the format chosen here.
        let plain = self.plain.get();
        tasks::run(
            async move {
                let (moved, body) = open.new_draft_with(&chosen, &fields, plain).await.map_err(|error| error.to_string())?;
                if moved.attaches_public_key().await.unwrap_or(keyed) != keyed {
                    moved.set_public_key(keyed).await.map_err(|error| error.to_string())?;
                }
                // The draft now lives in the other account: the old one goes, from Proton too when it has it.
                if let Ok(pending) = draft.discard().await {
                    let _ = pending.done(Duration::from_secs(30)).await;
                }
                Ok::<_, String>((open, moved, body))
            },
            move |moved| {
                let Some(this) = weak.upgrade() else { return };
                match moved {
                    Ok((open, moved, body)) => {
                        this.writes_from(&open);
                        this.read_bookings(Arc::clone(&open));
                        this.held.replace(Some(Held { account, open, draft: Arc::new(moved), began_here: began_here || saved }));
                        this.draft_id.set(None);
                        // The recipients go with the draft, checked again for the new sender.
                        if let Some(draft) = this.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) {
                            this.job(this.recipients_job(&draft, async {}));
                        }
                        this.watch_recipients();
                        this.loading.set(true);
                        this.body.load(&body, &this.pictures.borrow());
                        this.loading.set(false);
                        this.show_from(&email);
                        this.show_title();
                        if untouched {
                            this.initial.replace(Some(this.fields()));
                        }
                        this.refresh_files();
                        if saved {
                            this.save();
                        } else {
                            this.changed();
                        }
                    }
                    Err(problem) => this.set_state(&format!("Not moved: {problem}"), true),
                }
            },
        );
    }
}

/// An address as From shows it: "Jane Doe <jane@example.com>", or the address alone.
fn shown(address: &SenderAddress) -> String {
    if address.name.trim().is_empty() { address.email.clone() } else { format!("{} <{}>", address.name, address.email) }
}

/// The address a link may take, as typed: `http`, `https` and `mailto` as they are, an address with "@" as `mailto:`,
/// anything else as a web address; the composer's document holds only these.
fn link_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    let lower = typed.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme)) {
        return (typed.len() > lower.find(':').unwrap_or(0) + 1).then(|| typed.to_owned());
    }
    if lower.contains("://") || lower.starts_with("javascript:") {
        return None;
    }
    if !typed.contains('/') && typed.contains('@') {
        return Some(format!("mailto:{typed}"));
    }
    typed.contains('.').then(|| format!("https://{typed}"))
}

/// What a format bar button shows: an icon, or a letter in the look it gives (B, I, U, S).
enum Face {
    Icon(&'static str),
    Letter(&'static str),
}

/// The format bar (DESIGN.md, "The composer"): Bold, Italic, Underline, Strikethrough; the lists, Indent and Outdent;
/// the quote level; Link…; Remove Formatting. Flat buttons in groups, on the footer's surface; the groups wrap to a
/// second line when the window is narrow, so the bar never holds the window wider than its least.
fn format_bar() -> adw::WrapBox {
    let bar = adw::WrapBox::builder().child_spacing(12).line_spacing(2).margin_start(6).margin_end(6).margin_top(6).build();
    let group = |buttons: &[(Face, &str, &str, bool)]| {
        let group = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        for (face, tip, action, toggle) in buttons {
            // The caret stays in the text: a click formats where it is.
            let button: gtk::Button = if *toggle {
                gtk::ToggleButton::builder().action_name(*action).focus_on_click(false).build().upcast()
            } else {
                gtk::Button::builder().action_name(*action).focus_on_click(false).build()
            };
            match face {
                Face::Icon(name) => button.set_icon_name(name),
                Face::Letter(markup) => {
                    button.set_child(Some(&gtk::Label::builder().label(*markup).use_markup(true).build()));
                    button.add_css_class("image-button");
                    button.add_css_class("cera-letter");
                }
            }
            button.set_tooltip_text(Some(tip));
            let name = tip.split(" (").next().unwrap_or(tip);
            button.update_property(&[gtk::accessible::Property::Label(name)]);
            button.add_css_class("flat");
            group.append(&button);
        }
        group
    };
    bar.append(&group(&[
        (Face::Letter("<b>B</b>"), "Bold (Ctrl+B)", "composer.bold", true),
        (Face::Letter("<i>I</i>"), "Italic (Ctrl+I)", "composer.italic", true),
        (Face::Letter("<u>U</u>"), "Underline (Ctrl+U)", "composer.underline", true),
        (Face::Letter("<s>S</s>"), "Strikethrough (Ctrl+Shift+X)", "composer.strikethrough", true),
    ]));
    bar.append(&group(&[
        (Face::Icon("cera-list-bullet-symbolic"), "Bulleted List (Ctrl+Shift+8)", "composer.bulleted-list", true),
        (Face::Icon("cera-list-ordered-symbolic"), "Numbered List (Ctrl+Shift+7)", "composer.numbered-list", true),
        (Face::Icon("format-indent-more-symbolic"), "Indent (Tab)", "composer.indent", false),
        (Face::Icon("format-indent-less-symbolic"), "Outdent (Shift+Tab)", "composer.outdent", false),
    ]));
    bar.append(&group(&[
        (Face::Icon("cera-quote-more-symbolic"), "Quote More (Ctrl+')", "composer.quote-more", false),
        (Face::Icon("cera-quote-less-symbolic"), "Quote Less (Ctrl+Alt+')", "composer.quote-less", false),
    ]));
    bar.append(&group(&[
        (Face::Icon("cera-insert-link-symbolic"), "Link… (Ctrl+K)", "composer.link", false),
        (Face::Icon("cera-format-clear-symbolic"), "Remove Formatting (Ctrl+Shift+Y)", "composer.remove-formatting", false),
    ]));
    bar
}

/// How long the Mail window's "Draft discarded" toast offers Undo; the draft goes at the latest this long after, even
/// if the toast has not been seen to go (its window closed first).
const DISCARD_UNDO: Duration = Duration::from_secs(8);

/// A draft discarded: "Draft discarded" with Undo in the Mail window, and the draft thrown away, at Proton too when it
/// has it, only once the toast has gone. Undo opens it again in a window as it was: `fields`, what the composer held, are
/// written into the SDK's copy first, asking Proton nothing. A discard Proton refuses says so; it is never reported done.
fn discard_later(mail: &MailWindow, held: Held, id: Option<u64>, fields: DraftFields) {
    let draft = Arc::clone(&held.draft);
    let waiting = Rc::new(RefCell::new(Some(held)));
    let mail = mail.clone();
    tasks::run(
        async move { draft.write_fields_unsaved(&fields).await.map_err(|error| error.to_string()) },
        move |written| {
            if let Err(problem) = written {
                glib::g_warning!("cera", "What was written since the last save was not kept for Undo: {problem}");
            }
            let undo = {
                let (waiting, mail) = (Rc::clone(&waiting), mail.clone());
                move || {
                    if let Some(held) = waiting.borrow_mut().take() {
                        Composer::reopen(&mail, held.account, held.open, held.draft, held.began_here, id);
                    }
                }
            };
            let gone = {
                let (waiting, mail) = (Rc::clone(&waiting), mail.clone());
                move || {
                    let Some(held) = waiting.borrow_mut().take() else { return };
                    let mail = mail.clone();
                    tasks::run(
                        async move {
                            let pending = held.draft.discard().await?;
                            pending.done(Duration::from_secs(60)).await
                        },
                        move |done| match done {
                            Ok(()) | Err(MailError::Timeout(_)) => {}
                            Err(problem) => mail.toast(&format!("The draft was not discarded: {problem}")),
                        },
                    );
                }
            };
            let toast = mail.toast_with("Draft discarded", "Undo", undo);
            toast.set_timeout(DISCARD_UNDO.as_secs() as u32);
            let on_dismissed = gone.clone();
            toast.connect_dismissed(move |_| on_dismissed());
            glib::timeout_add_local_once(DISCARD_UNDO + Duration::from_secs(2), gone);
        },
    );
}

/// The footer's menu: Attach Public Key, a check item showing the draft's state; Discard Draft, away from Send; folded
/// in a narrow window, Password and Expiration first.
fn message_menu(narrow: bool, expiry: Expiry, bookings: &[cera_core::booking::BookingPage]) -> gio::Menu {
    let menu = gio::Menu::new();
    if narrow {
        let extras = gio::Menu::new();
        extras.append(Some("Password…"), Some("composer.password"));
        extras.append_submenu(Some("Expiration"), &expiration_menu(expiry));
        menu.append_section(None, &extras);
    }
    // Rich Text and Plain Text, a radio pair (GNOME's radio items in a menu: the mark is the draft's format); the key
    // switches to the other.
    let format = gio::Menu::new();
    for (words, target) in [("Rich Text", "rich"), ("Plain Text", "plain")] {
        let item = gio::MenuItem::new(Some(words), None);
        item.set_action_and_target_value(Some("composer.format"), Some(&target.to_variant()));
        item.set_attribute_value("accel", Some(&"<Control><Shift>t".to_variant()));
        format.append_item(&item);
    }
    menu.append_section(None, &format);
    let message = gio::Menu::new();
    message.append(Some("Attach Public Key"), Some("composer.public-key"));
    // Insert ▸ Booking Link, where the account has a page: each page by its name where there are several.
    if !bookings.is_empty() {
        let insert = gio::Menu::new();
        for page in bookings {
            let words = if bookings.len() == 1 { "Booking Link".to_owned() } else { format!("Booking Link: {}", page.name()) };
            let item = gio::MenuItem::new(Some(&words), None);
            item.set_action_and_target_value(Some("composer.booking-link"), Some(&page.id.to_variant()));
            insert.append_item(&item);
        }
        message.append_submenu(Some("Insert"), &insert);
    }
    menu.append_section(None, &message);
    let draft = gio::Menu::new();
    let delete = gio::MenuItem::new(Some("Discard Draft…"), Some("composer.delete-draft"));
    delete.set_attribute_value("accel", Some(&"<Control><Shift>Delete".to_variant()));
    draft.append_item(&delete);
    menu.append_section(None, &draft);
    let general = gio::Menu::new();
    general.append(Some("Keyboard Shortcuts"), Some("composer.show-shortcuts"));
    menu.append_section(None, &general);
    menu
}

/// Expiration's choices (DESIGN.md, "The composer"), each saying the time it means as the menu opens ("1 Day, until
/// tomorrow at 14:05": Proton counts the first three from the send, so the time is the one a send now gives); Custom…;
/// and Remove Expiration while there is one.
fn expiration_menu(expiry: Expiry) -> gio::Menu {
    let menu = gio::Menu::new();
    let now = glib::DateTime::now_local().map(|now| now.to_unix().max(0) as u64).unwrap_or_default();
    let choices = gio::Menu::new();
    for (words, after, target) in [("1 Hour", 3600, "1h"), ("1 Day", 86400, "1d"), ("3 Days", 3 * 86400, "3d"), ("1 Week", 7 * 86400, "1w")] {
        let item = gio::MenuItem::new(Some(&format!("{words}, {}", until_words(now + after))), None);
        item.set_action_and_target_value(Some("composer.expire"), Some(&target.to_variant()));
        choices.append_item(&item);
    }
    let custom = gio::MenuItem::new(Some("Custom…"), None);
    custom.set_action_and_target_value(Some("composer.expire"), Some(&"custom".to_variant()));
    choices.append_item(&custom);
    menu.append_section(None, &choices);
    if expiry != Expiry::Never {
        let remove = gio::Menu::new();
        remove.append(Some("Remove Expiration"), Some("composer.remove-expiry"));
        menu.append_section(None, &remove);
    }
    menu
}

/// "until 15:04", "until tomorrow at 15:04", "until Sunday 3 January at 15:04", in the desktop's clock format.
fn until_words(at: u64) -> String {
    let (Ok(time), Ok(today)) = (glib::DateTime::from_unix_local(at as i64), glib::DateTime::now_local()) else { return String::new() };
    let days = |time: &glib::DateTime| time.year() * 400 + time.day_of_year();
    match days(&time) - days(&today) {
        0 => format!("until {}", crate::clock::clock_of(&time)),
        1 => format!("until tomorrow at {}", crate::clock::clock_of(&time)),
        _ => format!("until {}", schedule_words(at)),
    }
}

/// What an expiry's button says after "Expires": "in 1 day", or for a time, how long until it ("in 6 days").
fn expiry_button_words(expiry: Expiry) -> Option<String> {
    let now = glib::DateTime::now_local().map(|now| now.to_unix().max(0) as u64).unwrap_or_default();
    Some(match expiry {
        Expiry::Never => return None,
        Expiry::OneHour => "in 1 hour".to_owned(),
        Expiry::OneDay => "in 1 day".to_owned(),
        Expiry::ThreeDays => "in 3 days".to_owned(),
        Expiry::At(at) => {
            let left = at.saturating_sub(now);
            match left {
                _ if left >= 2 * 86400 - 1800 => format!("in {} days", (left + 43200) / 86400),
                _ if left >= 2 * 3600 - 300 => format!("in {} hours", (left + 1800) / 3600),
                _ if left >= 3600 - 60 => "in 1 hour".to_owned(),
                _ => format!("in {} minutes", (left / 60).max(1)),
            }
        }
    })
}

/// "anna@example.com", "anna@example.com and bo@example.com", "a, b and c".
fn names(addresses: &[String]) -> String {
    match addresses {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What the line above the body says of an expiry: when, and whom it does not reach and what to do about it.
fn expiry_row_words(expiry: Expiry, reach: &ExpiryReach) -> String {
    let when = match expiry {
        Expiry::Never => return String::new(),
        Expiry::OneHour => "Expires 1 hour after it is sent".to_owned(),
        Expiry::OneDay => "Expires 1 day after it is sent".to_owned(),
        Expiry::ThreeDays => "Expires 3 days after it is sent".to_owned(),
        Expiry::At(at) => format!("Expires {}", schedule_words(at)),
    };
    let mut said = if reach.unreached.is_empty() && reach.unchecked.is_empty() {
        format!("{when}, for every recipient and in your Sent.")
    } else {
        format!("{when}.")
    };
    if !reach.unreached.is_empty() {
        let (who, verb) = (names(&reach.unreached), if reach.unreached.len() == 1 { "is" } else { "are" });
        said.push_str(&format!(
            " {who} {verb} outside Proton and cannot receive an expiring message: it stays in their mailbox. Set a password to include them."
        ));
    }
    if !reach.unchecked.is_empty() {
        said.push_str(&format!(" Not known yet for {}: still being checked.", names(&reach.unchecked)));
    }
    said
}

/// The footer: at the start Discard (the trash, as far from Send as it can be, so it is never pressed for Send), "Aa",
/// Attach, Password, Expiration and the menu; at the end the draft's state and Send, with Schedule Send's choices on its
/// arrow.
fn footer() -> (gtk::CenterBox, gtk::ToggleButton, gtk::Label, gtk::Image, ExtrasView, gtk::Box, adw::SplitButton) {
    let format_toggle = gtk::ToggleButton::builder().label("Aa").tooltip_text("Show Formatting").focus_on_click(false).build();
    format_toggle.add_css_class("flat");
    let attach = gtk::Button::builder()
        .icon_name("mail-attachment-symbolic")
        .action_name("composer.attach")
        .build();
    attach.add_css_class("flat");
    let with_words = |icon: &str| {
        let words = gtk::Label::builder().visible(false).build();
        let face = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        face.append(&gtk::Image::from_icon_name(icon));
        face.append(&words);
        (face, words)
    };
    let (face, password_label) = with_words("channel-secure-symbolic");
    password_label.set_label("Password");
    let password = gtk::Button::builder().child(&face).action_name("composer.password").build();
    password.add_css_class("flat");
    let (face, expiration_label) = with_words("cera-expiration-symbolic");
    let expiration = gtk::MenuButton::builder().child(&face).menu_model(&expiration_menu(Expiry::Never)).tooltip_text("Expiration").build();
    expiration.add_css_class("flat");
    let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&message_menu(false, Expiry::Never, &[])).tooltip_text("Message Menu").build();
    menu.add_css_class("flat");
    let discard = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .action_name("composer.delete-draft")
        .tooltip_text(crate::tooltips::composer("delete-draft", "Discard Draft"))
        .build();
    discard.add_css_class("flat");
    discard.update_property(&[gtk::accessible::Property::Label("Discard Draft")]);
    let start = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    start.append(&discard);
    start.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    start.append(&format_toggle);
    attach.set_tooltip_text(Some(&crate::tooltips::composer("attach", "Attach Files…")));
    start.append(&attach);
    password.set_tooltip_text(Some("Password…"));
    start.append(&password);
    start.append(&expiration);
    start.append(&menu);

    let status_icon = gtk::Image::builder().icon_name("dialog-warning-symbolic").visible(false).build();
    status_icon.add_css_class("error");
    let status = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).single_line_mode(true).xalign(1.0).build();
    status.add_css_class("dimmed");
    let state = gtk::Box::builder().spacing(6).hexpand(true).halign(gtk::Align::End).build();
    state.append(&status_icon);
    state.append(&status);
    // Schedule Send's choices come once the account's times are read (`Composer::show_schedule`).
    let send = adw::SplitButton::builder()
        .label("Send")
        .action_name("composer.send")
        .menu_model(&gio::Menu::new())
        .dropdown_tooltip("Schedule Send")
        .build();
    send.add_css_class("suggested-action");
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    end.append(&state);
    let send_box = explained(&send, "Send (Ctrl+Return): add a recipient mail can go to first");
    end.append(&send_box);

    let footer = gtk::CenterBox::builder().start_widget(&start).end_widget(&end).build();
    footer.add_css_class("toolbar");
    let row = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
    row.add_css_class("cera-extras");
    let line = |icon: &str, change: &str, remove: &str, what: &str| {
        let line = gtk::Box::builder().spacing(12).margin_start(12).margin_end(6).margin_top(4).margin_bottom(4).visible(false).build();
        let text = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build();
        line.append(&gtk::Image::from_icon_name(icon));
        line.append(&text);
        for (words, action, tip) in [("Change", change, format!("Change the {what}")), ("Remove", remove, format!("Remove the {what}"))] {
            let button = gtk::Button::builder().label(words).action_name(action).tooltip_text(tip).valign(gtk::Align::Center).build();
            button.add_css_class("flat");
            line.append(&button);
        }
        row.append(&line);
        (line, text)
    };
    let (password_line, password_text) = line("channel-secure-symbolic", "composer.password", "composer.remove-password", "password");
    let (expiry_line, expiry_text) = line("cera-expiration-symbolic", "composer.change-expiry", "composer.remove-expiry", "expiration");
    let extras =
        ExtrasView { password, password_label, expiration, expiration_label, menu, row, password_line, password_text, expiry_line, expiry_text };
    (footer, format_toggle, status, status_icon, extras, send_box, send)
}

/// A day and time as Schedule Send's choices say it: "28 December at 08:00", in the desktop's clock format.
fn date_and_clock(at: u64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(at as i64) else { return String::new() };
    let date = time.format("%-e %B").map(|date| date.to_string()).unwrap_or_default();
    format!("{date} at {}", crate::clock::clock_of(&time))
}

/// When a scheduled message goes, as its toast says it: "Monday 28 December at 08:00".
pub fn schedule_words(at: u64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(at as i64) else { return String::new() };
    let day = time.format("%A").map(|day| day.to_string()).unwrap_or_default();
    format!("{day} {}", date_and_clock(at))
}

/// What the recipient fields complete from: every open account's contacts and groups (the SDK's suggestions, from
/// the store), an address once, a group's name once, the first account's first.
async fn merged_suggestions(accounts: &[Arc<OpenAccount>]) -> Vec<Suggestion> {
    let mut merged: Vec<Suggestion> = Vec::new();
    for account in accounts {
        for suggestion in account.recipient_suggestions().await.unwrap_or_default() {
            let known = merged.iter().any(|known| match (&known.kind, &suggestion.kind) {
                (SuggestionKind::Person { email: a, .. }, SuggestionKind::Person { email: b, .. }) => a.eq_ignore_ascii_case(b),
                (SuggestionKind::Group { .. }, SuggestionKind::Group { .. }) => known.name == suggestion.name,
                _ => false,
            });
            if !known {
                merged.push(suggestion);
            }
        }
    }
    merged
}

/// Whether the file at `path` is a picture that goes in the text when dropped there: one Proton's apps and the
/// reader's mail apps show inline.
fn is_picture(path: &Path) -> bool {
    let (kind, _) = gio::content_type_guess(Some(path), None);
    let mime = gio::content_type_get_mime_type(&kind).map(|mime| mime.to_string()).unwrap_or_default();
    matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp")
}

/// `widget` in a box carrying `tip`: GTK shows no tooltip for an insensitive widget, and a button disabled until
/// something is built or chosen says why on its box. The box hides with the widget.
fn explained(widget: &impl IsA<gtk::Widget>, tip: &str) -> gtk::Box {
    let held = gtk::Box::builder().tooltip_text(tip).build();
    held.append(widget);
    widget.bind_property("visible", &held, "visible").sync_create().build();
    held
}

/// Where the composer keeps what it remembers across composers and runs: whether the format bar shows and the
/// spelling language chosen, views of Cera's own ("What Cera may keep itself"), in the data folder.
fn remembered_path() -> Option<std::path::PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join("composer.json"))
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Remembered {
    #[serde(default)]
    pub format_bar: bool,
    /// The spelling language the person chose in the composer's menu (`spelling.rs`), none while the system's is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spelling_language: Option<String>,
}

/// What the composer remembered, or nothing yet.
pub(crate) fn remembered() -> Remembered {
    remembered_path().and_then(|path| std::fs::read(path).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Remembers what `change` changes of it.
pub(crate) fn remember(change: impl FnOnce(&mut Remembered)) {
    let Some(path) = remembered_path() else { return };
    let mut kept = remembered();
    change(&mut kept);
    if let Ok(bytes) = serde_json::to_vec_pretty(&kept) {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, bytes);
    }
}

/// Whether the format bar shows in a new composer: as "Aa" was last left, hidden at first.
fn format_bar_shown() -> bool {
    remembered().format_bar
}

fn remember_format_bar(shown: bool) {
    remember(|kept| kept.format_bar = shown);
}

/// Whether Alt is held on the keyboard now: at a drop, GNOME's Ask (Mutter gives the drop no modifier of its own).
fn alt_held(widget: &impl IsA<gtk::Widget>) -> bool {
    widget
        .display()
        .default_seat()
        .and_then(|seat| seat.keyboard())
        .is_some_and(|keyboard| keyboard.modifier_state().contains(gdk::ModifierType::ALT_MASK))
}

/// The monotonic clock the save pace counts on.
fn now() -> Duration {
    Duration::from_micros(glib::monotonic_time().max(0) as u64)
}

/// Takes `widget` out of whatever holds it: an inline reply leaving its conversation, or popping out.
fn detach(widget: &gtk::Widget) {
    let Some(parent) = widget.parent() else { return };
    match parent.downcast::<gtk::Box>() {
        Ok(holder) => holder.remove(widget),
        Err(_) => widget.unparent(),
    }
}

#[cfg(test)]
mod tests {
    use super::{link_address, quiet_buttons};
    use gtk::prelude::*;

    #[test]
    fn links_take_only_what_the_document_holds() {
        assert_eq!(link_address("https://proton.me").as_deref(), Some("https://proton.me"));
        assert_eq!(link_address("proton.me/mail").as_deref(), Some("https://proton.me/mail"));
        assert_eq!(link_address("anna@example.com").as_deref(), Some("mailto:anna@example.com"));
        assert_eq!(link_address("MAILTO:anna@example.com").as_deref(), Some("MAILTO:anna@example.com"));
        for refused in ["", "javascript:alert(1)", "ftp://example.com", "two words", "plain", "https:"] {
            assert_eq!(link_address(refused), None, "{refused}");
        }
    }

    /// Tab goes To, Subject, the body, past the Cc and Bcc buttons, which stay buttons a click or their keys use; a
    /// field they show is in the order (maintainer, 2026-12-29).
    #[test]
    fn tab_skips_the_cc_and_bcc_buttons() {
        crate::gtk_test::run("tab_skips_the_cc_and_bcc_buttons", || {
            let to = super::Recipients::new(super::Field::To, "To");
            let (quiet, cc, bcc) = quiet_buttons();
            let subject = gtk::Entry::new();
            let body = super::Body::new();
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row.append(to.widget());
            row.append(&quiet);
            column.append(&row);
            column.append(&subject);
            column.append(body.widget());
            let window = gtk::Window::builder().default_width(500).default_height(400).child(&column).build();
            window.present();
            to.grab_focus();
            let spin = || {
                for _ in 0..20 {
                    gtk::glib::MainContext::default().iteration(false);
                }
            };
            spin();
            let focus = || gtk::prelude::GtkWindowExt::focus(&window);
            let within = |inside: &gtk::Widget| focus().is_some_and(|now| now == *inside || now.is_ancestor(inside));
            assert!(within(to.widget()), "the focus starts in To");
            let tab = || {
                window.child_focus(gtk::DirectionType::TabForward);
                spin();
            };
            tab();
            assert!(focus().is_some_and(|now| now != *cc.upcast_ref::<gtk::Widget>() && now != *bcc.upcast_ref::<gtk::Widget>()), "Tab does not stop on Cc or Bcc");
            assert!(within(subject.upcast_ref()), "Tab goes from To to Subject");
            tab();
            assert!(within(body.widget()), "then to the body");
            // Still buttons: clickable, labelled, in the tree.
            assert!(cc.can_target() && bcc.can_target() && cc.is_visible() && bcc.is_visible(), "they stay clickable");
            assert!(!cc.is_focusable() && !bcc.is_focusable());
            assert_eq!(cc.action_name().as_deref(), Some("composer.show-cc"));
            assert_eq!(bcc.action_name().as_deref(), Some("composer.show-bcc"));
            window.destroy();
        });
    }
}
