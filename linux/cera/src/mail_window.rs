//! The Mail window (DESIGN.md, "The Mail window"): the places, the list and the conversation in three columns, as
//! `AdwOverlaySplitView` (the places) around `AdwNavigationSplitView` (the list and the conversation); at most 1000sp
//! the places overlay, at most 700sp one pane shows at a time. Or the sign-in when no account is open.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::{Account, OpenAccount};
use gtk::{gio, glib};

mod finding;
mod selecting;
mod viewer;

use crate::composer::{Composer, ReplyKey};
use cera_core::sending::Reply;
use crate::conversation::{ConversationView, Opening};
use crate::finding::{Saved, Shapes, sort_name, sort_named};
use crate::goto::{GoTo, Learned, Level};
use crate::one_list;
use crate::pickers;
use crate::message_list::{MessageList, Source, key_of};
use crate::search_field::{Hooks, SearchField, Target, Targets};
use crate::search_toggle::SearchToggle;
use cera_core::finding::{Query, Scope};
use crate::model::{Model, label, shown_name};
use crate::place_menus;
use crate::sidebar::{Selected, Sidebar};
use crate::states::{NoticeBanner, Updating, waiting};
use crate::triage::{Undo, Verb};
use crate::{sender, sign_in, snooze, tasks, triage};
use cera_core::actions::Act;
use cera_core::commands::{self, COMMANDS, Context, Platform};
use cera_core::goto::{Row, below_verbs, place_row, selection_verbs};
use cera_core::one_list::Here;
use cera_core::places::{Kind, Places};
use cera_core::threads::Stored;
use cera_core::views::feed::FeedRow;
use cera_core::views::shape::{Shape, Sort};

/// The open accounts the mail shows, in the core's order: a sidebar row's account is its place here.
type Opened = Vec<(Account, Arc<OpenAccount>)>;

/// A row of Drafts: its account's place among the open accounts, the account, and the row.
type DraftRow = (usize, Arc<OpenAccount>, cera_core::mail::MessageRow);

/// The pane beside the sidebar, where a place's list goes, under the search field and with the filter's button.
#[derive(Clone)]
struct Content {
    toolbar: adw::ToolbarView,
    title: adw::WindowTitle,
    page: adw::NavigationPage,
    field: SearchField,
    /// The search button and the revealer of the field, at the window's top left (`search_toggle`); the window's tests
    /// read it.
    #[cfg_attr(not(test), allow(dead_code))]
    search: SearchToggle,
    filter: gtk::MenuButton,
    /// Over search results: where they come from, All Mailboxes or the place they replaced (DESIGN.md, "Search").
    scope_bar: gtk::Box,
    scope: adw::ToggleGroup,
    /// The banner naming the accounts that must sign in again, while there is one.
    banner: Rc<RefCell<Option<adw::Banner>>>,
    /// The one banner for what is true of the window (offline, Proton waiting, version refused, a list that cannot
    /// ask for more), under the one naming the accounts that must sign in again.
    notice: NoticeBanner,
    /// "Updating…" in the header, while the list shows what the store held and Proton is asked afresh and slow.
    updating: Updating,
    /// Touch selection's Cancel, in the header, and its bar of actions under the list, while the mode is on.
    cancel: gtk::Button,
    bar: gtk::Box,
}

/// The conversation's pane, with the menu of the triage commands that turn around (DESIGN.md, "The conversation").
#[derive(Clone)]
struct Reading {
    toolbar: adw::ToolbarView,
    header: adw::HeaderBar,
    title: adw::WindowTitle,
    page: adw::NavigationPage,
    menu: gio::Menu,
    /// Reply, with Reply All and Forward on its arrow; Reply All first where Preferences say so.
    reply: adw::SplitButton,
    /// The percentage button of the zoom row in the menu's popover now made (a new popover is made each time the menu
    /// opens, so the row is never left behind by a refilled model).
    zoom_percentage: Rc<RefCell<Option<gtk::Button>>>,
}

/// How folded the window is, as its breakpoints say: the places overlaying, and one pane at a time.
#[derive(Clone, Copy, Default)]
struct Folded {
    places: bool,
    panes: bool,
    /// Under 1400sp: no room for the person pane beside the conversation (`cera_core::person_pane`).
    narrow: bool,
}

/// The window and what it shows; cloning it shares both.
#[derive(Clone)]
pub struct MailWindow {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    /// The list shown, kept so its feed stays open while it is; replacing it closes the old feed.
    list: Rc<RefCell<Option<MessageList>>>,
    /// The split views shown, which the window's breakpoints fold: the places around the rest, and the list beside
    /// the conversation.
    overlay: Rc<RefCell<Option<adw::OverlaySplitView>>>,
    split: Rc<RefCell<Option<adw::NavigationSplitView>>>,
    folded: Rc<Cell<Folded>>,
    /// The person pane at the window's end, around the list and the conversation (DESIGN.md, "The person pane").
    person_pane: Rc<RefCell<Option<Rc<crate::person_pane::PersonPane>>>>,
    reading: Rc<RefCell<Option<Reading>>>,
    /// The conversation shown, and what it was opened on (the account, the ID, whether a conversation), so the same
    /// row selected again (its look changed) does not open it anew.
    conversation: Rc<RefCell<Option<ConversationView>>>,
    showing: Rc<RefCell<Option<(usize, u64, bool)>>>,
    /// When the person's own action last took the selected rows out of the list.
    own_departure: Rc<Cell<Option<std::time::Instant>>>,
    /// The conversation shown, as it was opened, to open it again when Preferences change how it reads.
    opening: Rc<RefCell<Option<(usize, Opening)>>>,
    /// The model last shown, for the window's actions.
    model: Rc<RefCell<Option<Rc<Model>>>>,
    /// The accounts shown, and the pane their lists go in.
    opened: Rc<RefCell<Opened>>,
    content: Rc<RefCell<Option<Content>>>,
    /// The tasks following each account's places, ended when the mail is shown anew.
    following: Rc<RefCell<Vec<tokio::task::AbortHandle>>>,
    /// Counts the times the mail was shown, so what followed an older showing stops.
    shown: Rc<Cell<u64>>,
    /// What the list shown is (Spam, Trash, a folder), for what triage offers there.
    kind: Rc<Cell<Option<Kind>>>,
    /// What Ctrl+Z takes back, the last change last.
    undos: Rc<RefCell<cera_core::triage::Undos>>,
    /// The toast offering Undo for the last move, dismissed once that is undone.
    undo_toast: Rc<RefCell<Option<adw::Toast>>>,
    /// The sidebar shown, and its row whose list shows (or showed, under search results).
    sidebar: Rc<RefCell<Option<Sidebar>>>,
    selected: Rc<RefCell<Option<Selected>>>,
    /// What the list shows search results for.
    searching: Rc<RefCell<Option<Query>>>,
    /// Touch selection mode is on (`selecting.rs`), and the header's words from before it.
    selecting: Rc<Cell<bool>>,
    selecting_was: Rc<RefCell<Option<(String, String)>>>,
    /// Searches look in the place the list showed, not every mailbox: the scope last chosen, for the window's life.
    narrow: Rc<Cell<bool>>,
    /// The window itself is showing or hiding the places (a fold, a new split), which is not the person's choice.
    placing: Rc<Cell<bool>>,
    /// The scope's switch is being set by the window, not the person.
    scope_quiet: Rc<Cell<bool>>,
    /// Go To is taking the window to a place: a place chosen then is where the window goes, not the search's scope.
    going: Rc<Cell<bool>>,
    /// Each mailbox's filter and order.
    shapes: Rc<RefCell<Shapes>>,
    /// Go To and the pickers: one list, and what each family of lists has learned.
    goto: Rc<GoTo>,
    goto_learned: Rc<Learned>,
    pickers: Rc<Learned>,
    /// Go To waits for the selection's labels: what was typed meanwhile.
    goto_pending: Rc<RefCell<Option<String>>>,
    /// Each open account's places as last read, in the accounts' order, for Move to… and Label As….
    places: Rc<RefCell<Vec<Places>>>,
    /// The contacts of every open account, as Go To finds them: name and address.
    people: Rc<RefCell<Vec<(String, String)>>>,
    /// The senders of the mail on this computer who are no contact, as Go To finds them as people too.
    senders: Rc<RefCell<Vec<(String, String)>>>,
    /// The draft selected in Drafts, which Return or a double click opens in a window: its account's place among the
    /// open accounts, the account, and its row.
    draft: Rc<RefCell<Option<DraftRow>>>,
    /// The composer showing that draft in the reading pane, with its account and the draft's ID.
    pane_draft: Rc<RefCell<Option<PaneDraft>>>,
    /// The inline replies being written, one per conversation, kept while another conversation shows so the reply
    /// is there again when its conversation is opened.
    replies: Rc<RefCell<Replies>>,
    /// An inline reply has the focus: the window's keys that are the text's are its (`set_typing`).
    typing: Rc<Cell<bool>>,
    /// A row context menu click asks the next conversation opening not to mark itself read.
    skip_read_on_open: Rc<Cell<bool>>,
    /// The message shown whose notice offers Unsubscribe: its account's place among the open accounts and its ID.
    unsubscribable: Rc<Cell<Option<(usize, u64)>>>,
    /// The message opened from the search field's suggestions, which the triage keys act on while the list has no
    /// selection (`finding.rs`), and the count of openings that tells a late answer from the latest.
    found: Rc<RefCell<Option<FeedRow>>>,
    finding_turn: Rc<Cell<u64>>,
    /// The window is a viewer: one conversation in a window of its own, with no list (`viewer.rs`).
    viewing: Rc<Cell<bool>>,
    /// The window keeps where it is for the next start (the Mail window; not a viewer, not another Mail window), and
    /// what was kept at the last quit, put back at the first reading of the places and let go then (`restore_place`).
    keeping: Rc<Cell<bool>>,
    restoring: Rc<RefCell<Option<cera_core::windows::MailPlace>>>,
    /// The row to select again at the start is not marked read by the opening that selects it: it was left unread.
    restored_row: Rc<Cell<Option<crate::message_list::RowKey>>>,
    /// The places are read and the first list is put, the place kept at the last quit with it: what was asked of the
    /// window as it opened (a notification's message, the Inbox) is done only then, or the first list would replace
    /// it (`application::when_open`).
    placed: Rc<Cell<bool>>,
    /// What a viewer knows of its message beyond the conversation shown (`viewer.rs`).
    viewed: Rc<RefCell<Option<viewer::Viewed>>>,
    /// Tab and Shift+Tab between the sidebar, the list and the message (`areas`).
    areas: crate::areas::Areas,
    /// The list has been given the focus once, as the window opens (`put_list`).
    started: Rc<Cell<bool>>,
}

/// The reading pane for a draft selected in Drafts that another composer is writing already (`writing`: a window of
/// its own, or an inline reply), or that popped out of the pane (none): where it is, and the way to its window.
fn draft_elsewhere(subject: &str, writing: Option<&Composer>) -> gtk::Widget {
    let in_reply = writing.is_some_and(|composer| !composer.in_window());
    let words = if in_reply { cera_core::reading::DRAFT_IN_REPLY } else { cera_core::reading::DRAFT_IN_WINDOW };
    let page = crate::states::page("document-edit-symbolic", subject, Some(words));
    if !in_reply {
        let button = gtk::Button::builder().label(cera_core::reading::SHOW_WINDOW).action_name("win.open-draft").halign(gtk::Align::Center).build();
        button.add_css_class("pill");
        page.set_child(Some(&button));
    }
    page.upcast()
}

/// The draft selected in Drafts as the reading pane shows it: its account, its ID and its composer.
type PaneDraft = (Arc<OpenAccount>, u64, Rc<Composer>);

/// The inline replies being written, each with its conversation.
type Replies = Vec<(ReplyKey, Rc<Composer>)>;

use cera_core::mail_window::NEEDS_ACCOUNT;

/// The Mail window's areas, in the order Tab goes through them (`areas`): the sidebar (0), the list and the message.
/// The reading header's groups of buttons: the space between the buttons of one group, and the extra space before a
/// group, on top of the header bar's own 6 pixels between its children.
const GROUP_BUTTONS: i32 = 0;
const GROUP_GAP: i32 = 16;
/// The pane width below which the gaps close, since the bar has no room for them (a folded window, 360 to 440 wide).
const GROUP_GAP_LEAST_PANE: f64 = 440.0;
const LIST_AREA: usize = 1;
const MESSAGE_AREA: usize = 2;

/// The window's commands that mean nothing without an open account: off while none is (the sign-in page shows).
/// How long the sidebar waits after a change of the places for more of the same burst before it reads them.
const PLACES_BURST: std::time::Duration = std::time::Duration::from_millis(150);

pub use cera_core::mail_window::SPINNER_AFTER;

/// Turns `stack` to its "loading" page after [`SPINNER_AFTER`], unless `answered` is set by then: the stack shows its
/// content page until then, empty, and nothing flashes when the store answers at once.
pub fn spinner_unless_answered(stack: &gtk::Stack, answered: &Rc<Cell<bool>>) {
    let (shown, answered) = (stack.downgrade(), Rc::clone(answered));
    glib::timeout_add_local_once(SPINNER_AFTER, move || {
        if let Some(shown) = shown.upgrade()
            && !answered.get()
        {
            shown.set_visible_child_name("loading");
        }
    });
}

/// The pane for several rows selected: its title, and the actions for all as buttons in a boxed list (as GNOME's own
/// panes list what can be done), each doing the window's action of that name, with the tooltip of its key.
fn several_page(several: &cera_core::mail_window::Several) -> adw::StatusPage {
    let page = crate::states::page("mail-read-symbolic", &several.title, None);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).halign(gtk::Align::Center).width_request(260).build();
    list.add_css_class("boxed-list");
    for entry in &several.actions {
        let button = gtk::Button::builder().label(entry.title).action_name(format!("win.{}", entry.action)).build();
        button.add_css_class("flat");
        button.set_tooltip_text(Some(&crate::tooltips::mail(entry.command, entry.title)));
        list.append(&gtk::ListBoxRow::builder().activatable(false).selectable(false).child(&button).build());
    }
    if !several.actions.is_empty() {
        page.set_child(Some(&list));
    }
    page
}

/// For each account that was open (by user ID), its place among the accounts open now; none when it is not.
fn moved(before: &[String], now: &[String]) -> Vec<Option<usize>> {
    before.iter().map(|user_id| now.iter().position(|known| known == user_id)).collect()
}

use cera_core::mail_window::signed_out_words;

impl MailWindow {
    /// The window's widget name, by which a test finds it (GTK's inspector, accessibility tools).
    pub const NAME: &str = "cera-mail";

    pub fn new(app: &adw::Application) -> Self {
        let this = Self::made(app, cera_core::windows::Kind::Mail);
        // Where the window was at the last quit, read from Cera's own file: no request to Proton.
        this.keeping.set(true);
        this.restoring.replace(crate::window_state::get().inside().mail.clone());
        this
    }

    /// Another Mail window on the same mailboxes (New Viewer Window, Ctrl+Alt+N): the places, a list and a conversation of
    /// its own, at the size secondary windows are kept at, and not opened again at the next start.
    pub fn another(app: &adw::Application) -> Self {
        Self::made(app, cera_core::windows::Kind::Viewer)
    }

    /// The window of `kind`: the Mail window, or a viewer a message was opened in (`viewer.rs`), which is the same
    /// window with its own conversation and no list.
    fn made(app: &adw::Application, kind: cera_core::windows::Kind) -> Self {
        let toasts = adw::ToastOverlay::new();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Cera Mail")
            .width_request(360)
            .height_request(294)
            .content(&toasts)
            .build();
        window.set_widget_name(Self::NAME);
        // The size it had and maximized if it was; kept again as it changes (`cera_core::windows`).
        crate::window_state::restore(&window, kind);
        crate::window_state::follow(&window, kind);
        let this = Self {
            window,
            toasts,
            list: Rc::default(),
            overlay: Rc::default(),
            split: Rc::default(),
            folded: Rc::default(),
            person_pane: Rc::default(),
            reading: Rc::default(),
            own_departure: Rc::default(),
            conversation: Rc::default(),
            showing: Rc::default(),
            unsubscribable: Rc::default(),
            opening: Rc::default(),
            model: Rc::default(),
            opened: Rc::default(),
            content: Rc::default(),
            following: Rc::default(),
            shown: Rc::default(),
            kind: Rc::default(),
            undos: Rc::default(),
            undo_toast: Rc::default(),
            sidebar: Rc::default(),
            selected: Rc::default(),
            searching: Rc::default(),
            narrow: Rc::default(),
            placing: Rc::default(),
            scope_quiet: Rc::default(),
            going: Rc::default(),
            selecting: Rc::default(),
            selecting_was: Rc::default(),
            shapes: Rc::new(RefCell::new(crate::finding::load())),
            goto: GoTo::new(),
            goto_learned: Learned::open("goto.json"),
            pickers: Learned::open("pickers.json"),
            goto_pending: Rc::default(),
            places: Rc::default(),
            people: Rc::default(),
            senders: Rc::default(),
            draft: Rc::default(),
            replies: Rc::default(),
            pane_draft: Rc::default(),
            typing: Rc::default(),
            skip_read_on_open: Rc::default(),
            found: Rc::default(),
            finding_turn: Rc::default(),
            viewing: Rc::default(),
            keeping: Rc::default(),
            restoring: Rc::default(),
            restored_row: Rc::default(),
            placed: Rc::default(),
            viewed: Rc::default(),
            areas: crate::areas::Areas::new(),
            started: Rc::default(),
        };
        this.areas.install(&this.window);
        let add_account = gio::ActionEntry::builder("add-account")
            .activate({
                let this = this.clone();
                move |_: &adw::ApplicationWindow, _, _| this.add_account()
            })
            .build();
        let about = gio::ActionEntry::builder("about")
            .activate(|window: &adw::ApplicationWindow, _, _| about(window))
            .build();
        let new_message = gio::ActionEntry::builder("new-message")
            .activate({
                let this = this.clone();
                move |_: &adw::ApplicationWindow, _, _| this.new_message()
            })
            .build();
        let new_viewer = gio::ActionEntry::builder("new-viewer-window")
            .activate(|_: &adw::ApplicationWindow, _, _| crate::application::open_mail_window())
            .build();
        let preferences = gio::ActionEntry::builder("preferences")
            .activate({
                let this = this.clone();
                move |_: &adw::ApplicationWindow, _, _| crate::preferences::show(&this)
            })
            .build();
        this.window.add_action_entries([add_account, about, new_message, new_viewer, preferences]);
        let open_draft = gio::SimpleAction::new("open-draft", None);
        open_draft.set_enabled(false);
        {
            let this = this.clone();
            open_draft.connect_activate(move |_, _| this.open_draft());
        }
        this.window.add_action(&open_draft);
        this.add_triage();
        this.add_favorites();
        this.add_zoom();
        crate::message_tools::add_actions(&this);
        place_menus::add_actions(&this);
        this.add_finding();
        crate::keys::bind(app);
        // Two breakpoints for the window's life, folding whichever split views are shown: ones added per showing
        // would pile up as the window shows the mail again. The window applies one at a time; leaving one unfolds,
        // and the next applied folds as it says.
        for (condition, folded) in [
            ("max-width: 1399sp", Folded { places: false, panes: false, narrow: true }),
            ("max-width: 1000sp", Folded { places: true, panes: false, narrow: true }),
            ("max-width: 700sp", Folded { places: true, panes: true, narrow: true }),
        ] {
            let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::parse(condition).expect("a condition"));
            for (signal, now) in [("apply", folded), ("unapply", Folded::default())] {
                let this = this.clone();
                breakpoint.connect_local(signal, false, move |_| {
                    this.fold(now);
                    None
                });
            }
            this.window.add_breakpoint(breakpoint);
        }
        this.start_page();
        this.account_actions();
        // The content filter compiles while the list loads, not when the first body opens.
        crate::body_view::prepare();
        this
    }

    /// Keeps where the window is, for the next start: the sidebar row whose list shows, and the conversation shown. Not
    /// before the first reading has put back the last one, so the start never overwrites what it is about to restore.
    fn keep_place(&self) {
        if !self.keeping.get() || self.restoring.borrow().is_some() || self.restored_row.get().is_some() {
            return;
        }
        let users: Vec<String> = self.opened.borrow().iter().map(|(account, _)| account.user_id.clone()).collect();
        let list = self.selected.borrow().as_ref().and_then(|selected| cera_core::windows::kept_key(&selected.key, &users));
        let shown = (*self.showing.borrow()).and_then(|(at, id, conversation)| {
            Some(cera_core::windows::Shown { account: users.get(at)?.clone(), id, conversation })
        });
        crate::window_state::keep_mail(Some(cera_core::windows::MailPlace { list, shown }));
    }

    /// The first reading of the places is about to be shown: the sidebar is told the row kept at the last quit, which it
    /// selects if it is still there (a folder deleted since, or an account no longer open, leaves the first place, the
    /// Inbox). Gives the message kept, to be selected once the list is open ([`Self::restore_shown`]).
    fn restore_list(&self, sidebar: &Sidebar) -> Option<cera_core::windows::Shown> {
        let place = self.restoring.borrow_mut().take()?;
        let users: Vec<String> = self.opened.borrow().iter().map(|(account, _)| account.user_id.clone()).collect();
        if let Some(key) = place.list.as_deref().and_then(|kept| cera_core::windows::key_from_kept(kept, &users)) {
            sidebar.prefer(key);
        }
        place.shown
    }

    /// Selects the message kept at the last quit, once the list shows it, from what the store holds: a message no longer
    /// in the place (moved, deleted, or past what the list loaded) is not shown, and the pane is empty as at any start.
    /// It is not marked read by being shown again: it was left as it was.
    fn restore_shown(&self, shown: Option<cera_core::windows::Shown>) {
        let Some(shown) = shown else { return };
        let Some(at) = self.opened.borrow().iter().position(|(account, _)| account.user_id == shown.account) else { return };
        let Some(listed) = self.with_list(|list| list.places().iter().position(|(open, _)| self.account_index(open) == Some(at))).flatten() else { return };
        let key = (listed, shown.id, shown.conversation);
        self.restored_row.set(Some(key));
        self.with_list(|list| list.select_when_listed(key));
    }

    /// The places shown or hidden by the person (F9, the toggle, Go To) are kept for the next start; the window's own
    /// placing of them, and the overlay of a narrow window, are not.
    fn keep_sidebar_of(&self, overlay: &adw::OverlaySplitView) {
        let this = self.clone();
        overlay.connect_show_sidebar_notify(move |overlay| {
            if !this.placing.get() && !overlay.is_collapsed() && !this.is_viewer() {
                crate::window_state::keep_sidebar(cera_core::windows::Kind::Mail, overlay.shows_sidebar());
            }
        });
        let this = self.clone();
        overlay.connect_collapsed_notify(move |_| this.place_sidebar_as_kept());
    }

    /// Shows or hides the places as the window decides, which is not the person's choice and is not kept.
    fn place_sidebar(&self, shown: bool) {
        if let Some(overlay) = self.overlay.borrow().clone() {
            self.placing.set(true);
            overlay.set_show_sidebar(shown);
            self.placing.set(false);
        }
    }

    /// The places as the person last left them (`windows.json`; shown until hidden); closed where they overlay.
    fn place_sidebar_as_kept(&self) {
        let collapsed = self.overlay.borrow().as_ref().is_some_and(|overlay| overlay.is_collapsed());
        self.place_sidebar(!collapsed && crate::window_state::get().layout(cera_core::windows::Kind::Mail).sidebar_or(true));
    }

    fn fold(&self, folded: Folded) {
        self.folded.set(folded);
        if let Some(overlay) = &*self.overlay.borrow() {
            overlay.set_collapsed(folded.places);
        }
        if let Some(split) = &*self.split.borrow() {
            split.set_collapsed(folded.panes);
        }
        self.place_person_pane();
    }

    /// The person pane as the window and the person decide: shown where it has a place (1400sp and wider, not in a
    /// viewer) and was left shown, else closed; closing it for a narrow window is not the person's choice and not kept.
    fn place_person_pane(&self) {
        let Some(pane) = self.person_pane.borrow().clone() else { return };
        let shown = self.person_pane_state() == Some(true);
        if pane.is_shown() != shown {
            pane.place(shown);
        }
        if shown {
            pane.refresh(self);
        }
        self.window_buttons_follow_person_pane(shown);
    }

    /// What the commands read (`cera_core::person_pane::state`): none where the pane has no place, else whether it shows.
    fn person_pane_state(&self) -> Option<bool> {
        let kept = crate::window_state::get().pane_of(cera_core::windows::Kind::Mail);
        // The window's breakpoints say whether four panes fit.
        let width = if self.folded.get().narrow { 0 } else { cera_core::person_pane::MIN_WIDTH };
        cera_core::person_pane::state(self.is_viewer() || self.person_pane.borrow().is_none(), width, kept)
    }

    /// Shows or hides the person pane for the person (Ctrl+Alt+I, Go To), kept for the next start.
    fn set_person_pane(&self, shown: bool) {
        if self.person_pane_state().is_none() {
            return;
        }
        crate::window_state::keep_person_pane(shown);
        self.place_person_pane();
    }

    /// The window's own buttons sit at the window's end: in the pane's header while it shows, else the conversation's.
    fn window_buttons_follow_person_pane(&self, shown: bool) {
        if let Some(reading) = &*self.reading.borrow() {
            reading.header.set_show_end_title_buttons(!shown);
        }
        if let Some(pane) = &*self.person_pane.borrow() {
            pane.header().set_show_end_title_buttons(shown);
        }
    }

    /// The sender of the conversation shown is the person pane's person.
    fn follow_person(&self, account: usize, row: &cera_core::mail::MessageRow) {
        let Some(pane) = self.person_pane.borrow().clone() else { return };
        let Some(open) = self.open_account(account) else { return };
        let name = (self.open_account_count() > 1).then(|| self.account_label(account));
        pane.show_person(self, &open, name, row);
    }

    /// A message's lock was read: the person pane shows the key where the sender is its person.
    pub fn person_lock(&self, read: &cera_core::lock::MessageLock) {
        let Some(pane) = self.person_pane.borrow().clone() else { return };
        pane.show_lock(self, read);
    }

    /// The triage commands, by key (`docs/shortcuts.md`, "Mail list and triage"), header bar and menu.
    fn add_triage(&self) {
        let verbs = [
            ("archive", Verb::Archive),
            ("trash", Verb::Trash),
            ("spam", Verb::Spam),
            ("read", Verb::Read),
            ("star", Verb::Star),
            ("delete-forever", Verb::DeleteForever),
        ];
        for (name, verb) in verbs {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let this = self.clone();
            action.connect_activate(move |_, _| triage::run(&this, verb));
            self.window.add_action(&action);
        }
        let steps = [
            ("next-message", true, false),
            ("previous-message", false, false),
            ("next-unread", true, true),
            ("previous-unread", false, true),
        ];
        for (name, forward, unread) in steps {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| {
                this.with_list(|list| list.step(forward, unread));
            });
            self.window.add_action(&action);
        }
        for (name, how) in [("reply", Reply::Sender), ("reply-all", Reply::All), ("forward", Reply::Forward)] {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let this = self.clone();
            action.connect_activate(move |_, _| this.reply(how));
            self.window.add_action(&action);
        }
        // Snooze, Unsnooze, and what is done about a sender (`crate::snooze`, `crate::sender`).
        for (name, run) in [
            ("snooze", snooze::open as fn(&MailWindow)),
            ("unsnooze", snooze::unsnooze),
            ("report-phishing", sender::report_phishing),
            ("block-sender", sender::block_sender),
            ("unsubscribe", sender::unsubscribe),
            ("new-event-from-message", crate::calendar::with_mail::from_mail_window),
        ] {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            self.window.add_action(&action);
        }
        let action = gio::SimpleAction::new("forward-as-attachment", None);
        action.set_enabled(false);
        let this = self.clone();
        action.connect_activate(move |_, _| this.forward_as_attachment());
        self.window.add_action(&action);
        let action = gio::SimpleAction::new("open-in-window", None);
        action.set_enabled(false);
        let this = self.clone();
        action.connect_activate(move |_, _| this.open_in_new_window());
        self.window.add_action(&action);
        let undo = gio::SimpleAction::new("undo", None);
        let this = self.clone();
        undo.connect_activate(move |_, _| triage::undo(&this));
        self.window.add_action(&undo);
        for (name, open) in [("move-to", pickers::move_to as fn(&MailWindow)), ("label-as", pickers::label_as)] {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let this = self.clone();
            action.connect_activate(move |_, _| open(&this));
            self.window.add_action(&action);
        }
    }

    /// Go to Favorite 1 to 9 (Ctrl+1 to Ctrl+9, and Go To's rows) and Move to Favorite 1 to 9 (Go To's rows: on GNOME
    /// it has no key, `docs/shortcuts.md`), by the core's command table; on where that many Favorites are listed
    /// ([`Self::favorite_actions_follow`]).
    fn add_favorites(&self) {
        for number in 1..=cera_core::favorites::KEYED {
            let go = gio::SimpleAction::new(&cera_core::favorites::command(number), None);
            go.set_enabled(false);
            let this = self.clone();
            go.connect_activate(move |_, _| this.go_to_favorite(number));
            self.window.add_action(&go);
            let to = gio::SimpleAction::new(&cera_core::favorites::move_command(number), None);
            to.set_enabled(false);
            let this = self.clone();
            to.connect_activate(move |_, _| crate::drag::move_to_favorite(&this, number));
            self.window.add_action(&to);
        }
    }

    /// The Favorites listed now, in their order, as their places' keys.
    pub fn favorites_listed(&self) -> Vec<String> {
        self.sidebar.borrow().as_ref().map(Sidebar::favorites_listed).unwrap_or_default()
    }

    /// The row of Favorite `number` (1 to 9), as its place is selected.
    pub fn favorite_row(&self, number: usize) -> Option<Selected> {
        self.sidebar.borrow().as_ref()?.favorite_row(number)
    }

    /// The commands for the Favorites are on as many as are listed (Move to Favorite also where rows are selected).
    fn favorite_actions_follow(&self) {
        let rows = self.selected_rows();
        let context = self.command_context(&rows);
        for number in 1..=cera_core::favorites::KEYED {
            for name in [cera_core::favorites::command(number), cera_core::favorites::move_command(number)] {
                let on = commands::definition(&name).is_some_and(|definition| (definition.applies)(&context));
                self.enable(&name, on);
            }
        }
    }

    /// Go to Favorite `number`: its row is selected and its list opens, the list focused, as Go To's "Go to Inbox" does.
    fn go_to_favorite(&self, number: usize) {
        let Some(sidebar) = self.sidebar.borrow().clone() else { return };
        let Some(pin) = cera_core::favorites::Favorites::keyed(&sidebar.favorites_listed(), number).map(str::to_owned) else { return };
        let row = format!("{}{pin}", cera_core::favorites::ROW);
        let current = self.selected.borrow().clone();
        self.going.set(true);
        match current {
            // The sidebar says nothing of a row chosen again: its list opens anew from here.
            Some(selected) if sidebar.current_row().as_deref() == Some(row.as_str()) => self.open_list(&selected, true),
            _ => sidebar.choose(&row),
        }
        self.going.set(false);
        self.with_list(MessageList::focus);
    }

    /// The Favorites changed (a pin, a move, a removal): the sidebar shows them again from the places as last read.
    fn favorites_changed(&self, sidebar: &Sidebar, names: &[String]) {
        let places = self.places.borrow().clone();
        if places.len() != names.len() || places.is_empty() {
            return;
        }
        let named: Vec<(String, cera_core::places::Places)> = names.iter().cloned().zip(places).collect();
        if let Some(first) = sidebar.show(&named) {
            self.open_list(&first, false);
        }
        self.favorite_actions_follow();
    }

    /// Message text zoom, whose keys and menu items come from the core's command table.
    fn add_zoom(&self) {
        for name in ["zoom-in", "zoom-out", "zoom-reset"] {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(false);
            let this = self.clone();
            action.connect_activate(move |_, _| this.change_message_zoom(name));
            self.window.add_action(&action);
        }
    }

    fn change_message_zoom(&self, name: &str) {
        let current = crate::settings::get().message_zoom;
        let next = match name {
            "zoom-in" => cera_core::preferences::zoom_in(current),
            "zoom-out" => cera_core::preferences::zoom_out(current),
            "zoom-reset" => cera_core::preferences::DEFAULT_MESSAGE_ZOOM,
            _ => return,
        };
        crate::settings::change(|kept| kept.message_zoom = next);
    }

    fn zoom_actions_follow(&self) {
        let shown = self.conversation.borrow().is_some();
        for name in ["zoom-in", "zoom-out", "zoom-reset"] {
            self.enable(name, shown);
        }
    }

    /// The custom row in the conversation menu: minus, the current size, and plus. Each button uses its command's
    /// action and key-derived tooltip, so the row and the keyboard cannot drift apart.
    fn zoom_row(&self) -> (gtk::Box, gtk::Button) {
        let row = gtk::Box::builder()
            .spacing(6)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .halign(gtk::Align::Center)
            .build();
        let minus = gtk::Button::builder()
            .label("−")
            .action_name("win.zoom-out")
            .tooltip_text(crate::tooltips::mail("zoom-out", "Zoom Out"))
            .css_classes(["flat"])
            .build();
        let percentage = gtk::Button::builder()
            .label(format!("{}%", crate::settings::get().message_zoom))
            .action_name("win.zoom-reset")
            .tooltip_text(crate::tooltips::mail("zoom-reset", "Actual Size"))
            .width_request(64)
            .css_classes(["flat"])
            .build();
        let plus = gtk::Button::builder()
            .label("+")
            .action_name("win.zoom-in")
            .tooltip_text(crate::tooltips::mail("zoom-in", "Zoom In"))
            .css_classes(["flat"])
            .build();
        row.append(&minus);
        row.append(&percentage);
        row.append(&plus);
        (row, percentage)
    }

    fn show_zoom_percentage(&self) {
        let percentage = crate::settings::get().message_zoom;
        if let Some(reading) = &*self.reading.borrow()
            && let Some(button) = &*reading.zoom_percentage.borrow()
        {
            button.set_label(&format!("{percentage}%"));
        }
    }

    /// Search, the filter and Go To (DESIGN.md, "Search", "The list", "Go To and the keyboard").
    fn add_finding(&self) {
        let plain = |name: &str, run: fn(&MailWindow)| {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            self.window.add_action(&action);
        };
        // Ctrl+K again closes Go To (or a picker) where one is open.
        plain("go-to", |this| {
            if this.goto.is_open() {
                this.goto.close();
            } else {
                this.go_to("");
            }
        });
        plain("show-shortcuts", |this| {
            crate::shortcuts::show(this.window(), cera_core::shortcuts::Window::Mail);
        });
        // F9: hides and shows the folders (Go To's Hide Sidebar and Show Sidebar); kept for the next start.
        plain("sidebar", |this| {
            if let Some(overlay) = &*this.overlay.borrow() {
                overlay.set_show_sidebar(!overlay.shows_sidebar());
            }
        });
        // Ctrl+Alt+I: shows and hides the person pane beside the conversation (Go To's Show and Hide Person Pane).
        plain("person-pane", |this| {
            if let Some(shown) = this.person_pane_state() {
                this.set_person_pane(!shown);
            }
        });
        // Ctrl+Shift+K: the search field, with what Go To had typed when it was open (rule 11).
        plain("search", |this| {
            let handed = this.goto.hand_off();
            // A viewer has no list to search: the Mail window is raised with the text Go To had typed (rule 11).
            if this.is_viewer() {
                crate::application::in_mail(move |mail| mail.search_with(handed));
                return;
            }
            if let Some(content) = &*this.content.borrow() {
                let entry = content.field.entry();
                content.field.reveal();
                if let Some(text) = handed.filter(|text| !text.trim().is_empty()) {
                    entry.set_text(text.trim());
                    entry.set_position(-1);
                }
            }
        });
        plain("filter", |this| {
            if let Some(content) = &*this.content.borrow() {
                content.filter.popup();
            }
        });
        plain("clear-filter", |this| this.reshape(|_| Saved::default()));
        for (name, set) in [
            ("show-unread", (|shape: &mut Shape| shape.unread = true) as fn(&mut Shape)),
            ("show-starred", |shape| shape.starred = true),
            ("show-attachments", |shape| shape.attachments = true),
            ("show-to-me", |shape| shape.to_me = true),
            ("sort-date", |shape| shape.sort = Sort::Date),
            ("sort-sender", |shape| shape.sort = Sort::Sender),
            ("sort-subject", |shape| shape.sort = Sort::Subject),
            ("sort-size", |shape| shape.sort = Sort::Size),
            ("sort-unread", |shape| shape.sort = Sort::UnreadFirst),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| {
                this.reshape(|mut saved| {
                    set(&mut saved.shape);
                    saved
                });
            });
            self.window.add_action(&action);
        }
        // The filter's menu: switches, and radio choices over strings.
        for (name, set) in [
            ("filter-unread", (|shape: &mut Shape, on: bool| shape.unread = on) as fn(&mut Shape, bool)),
            ("filter-starred", |shape, on| shape.starred = on),
            ("filter-attachments", |shape, on| shape.attachments = on),
            ("filter-to-me", |shape, on| shape.to_me = on),
            ("sort-reversed", |shape, on| shape.reversed = on),
        ] {
            let action = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let this = self.clone();
            action.connect_activate(move |action, _| {
                let on = !action.state().and_then(|state| state.get::<bool>()).unwrap_or(false);
                this.reshape(|mut saved| {
                    set(&mut saved.shape, on);
                    saved
                });
            });
            self.window.add_action(&action);
        }
        let sort = gio::SimpleAction::new_stateful("sort", Some(glib::VariantTy::STRING), &"date".to_variant());
        let this = self.clone();
        sort.connect_activate(move |_, chosen| {
            let Some(sort) = chosen.and_then(|chosen| chosen.get::<String>()).as_deref().and_then(sort_named) else { return };
            this.reshape(|mut saved| {
                saved.shape.sort = sort;
                saved
            });
        });
        self.window.add_action(&sort);
        let account = gio::SimpleAction::new_stateful("filter-account", Some(glib::VariantTy::STRING), &"".to_variant());
        let this = self.clone();
        account.connect_activate(move |_, chosen| {
            let Some(chosen) = chosen.and_then(|chosen| chosen.get::<String>()) else { return };
            this.reshape(|mut saved| {
                saved.account = (!chosen.is_empty()).then_some(chosen);
                saved
            });
        });
        self.window.add_action(&account);
    }


    /// Changes the shown mailbox's filter and order with `change`, keeps it, and lists the mailbox anew.
    fn reshape(&self, change: impl FnOnce(Saved) -> Saved) {
        let Some(selected) = self.selected.borrow().clone() else { return };
        let saved = change(self.shapes.borrow().get(&selected.key));
        self.shapes.borrow_mut().set(&selected.key, saved);
        self.open_list(&selected, false);
    }

    /// Shows the filter's state: its menu's checks, and its button marked while anything differs from the default.
    fn show_shape(&self, saved: &Saved) {
        let set = |name: &str, state: glib::Variant| {
            if let Some(action) = self.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_state(&state);
            }
        };
        set("filter-unread", saved.shape.unread.to_variant());
        set("filter-starred", saved.shape.starred.to_variant());
        set("filter-attachments", saved.shape.attachments.to_variant());
        set("filter-to-me", saved.shape.to_me.to_variant());
        set("sort-reversed", saved.shape.reversed.to_variant());
        set("sort", sort_name(saved.shape.sort).to_variant());
        set("filter-account", saved.account.clone().unwrap_or_default().to_variant());
        if let Some(content) = &*self.content.borrow() {
            if saved.is_default() {
                content.filter.remove_css_class("cera-shaped");
            } else {
                content.filter.add_css_class("cera-shaped");
            }
        }
        self.enable("clear-filter", !saved.is_default());
    }

    /// Go To over the window, `text` typed in it; while one is open, `text` goes into its field. With rows selected,
    /// their labels are read from the store first (a moment), and letters typed meanwhile wait for the field.
    pub fn go_to(&self, text: &str) {
        if !text.is_empty() && self.goto.type_in(text) {
            return;
        }
        if let Some(pending) = self.goto_pending.borrow_mut().as_mut() {
            pending.push_str(text);
            return;
        }
        // Everyone known and the events, read from the store for the next opening (a viewer's Go To is the same list).
        self.read_people();
        if let Some(model) = self.model.borrow().clone() {
            crate::calendar::goto::refresh(&model);
        }
        let Some(selection) = triage::selection(self) else {
            let level = self.go_to_level(None);
            self.goto.open(&self.window, level, text);
            return;
        };
        self.goto_pending.replace(Some(text.to_owned()));
        let this = self.clone();
        triage::read_labels(self, selection, move |selection| {
            let typed = this.goto_pending.take().unwrap_or_default();
            let level = this.go_to_level(Some(selection));
            this.goto.open(&this.window, level, &typed);
        });
    }

    /// What the commands' "applies when" is decided over, for `rows` selected as the window stands: Go To's rows, the
    /// menus' entries and the commands' actions all read it.
    fn command_context(&self, rows: &[FeedRow]) -> Context {
        let saved = self.selected.borrow().as_ref().map(|selected| self.shapes.borrow().get(&selected.key)).unwrap_or_default();
        Context {
            selected: rows.len(),
            unread: rows.iter().filter(|row| row.row.unread).count(),
            starred: rows.iter().filter(|row| row.row.starred).count(),
            place: self.kind(),
            searching: self.searching.borrow().is_some(),
            shape: saved.shape,
            shaped: !saved.is_default(),
            can_undo: self.has_undo(),
            unread_here: self.selected.borrow().as_ref().map_or(0, |selected| selected.unread as usize),
            conversation: self.conversation.borrow().is_some(),
            dark: adw::StyleManager::default().is_dark(),
            threads: !rows.is_empty() && rows.iter().all(|row| row.row.conversation),
            unsubscribable: self.unsubscribable.get().is_some(),
            viewer: self.is_viewer(),
            sidebar: self.overlay.borrow().as_ref().is_some_and(|overlay| overlay.shows_sidebar()),
            person_pane: self.person_pane_state(),
            favorites: self.favorites_listed().len(),
            // Reply All stays offered here: the inline reply says when no one else is on the message.
            no_one_else: false,
        }
    }

    /// The message shown: its account and the conversation's newest message (what Reply answers), for what is done
    /// about its sender (`crate::sender`).
    pub fn shown_message(&self) -> Option<(Arc<OpenAccount>, u64)> {
        let (at, _, _) = (*self.showing.borrow())?;
        let newest = self.conversation.borrow().as_ref()?.messages().first().copied()?;
        let account = Arc::clone(&self.opened.borrow().get(at)?.1);
        Some((account, newest))
    }

    /// The message whose notice offers Unsubscribe, and its account.
    pub fn unsubscribable(&self) -> Option<(Arc<OpenAccount>, u64)> {
        let (at, id) = self.unsubscribable.get()?;
        Some((Arc::clone(&self.opened.borrow().get(at)?.1), id))
    }

    /// Whether the message `id` shown has a notice that offers Unsubscribe: the command, its menu entry and Go To's row
    /// appear while it does.
    pub fn offer_unsubscribe(&self, id: u64, offered: bool) {
        let Some((at, _, _)) = *self.showing.borrow() else { return };
        let now = if offered { Some((at, id)) } else { self.unsubscribable.get().filter(|held| *held != (at, id)) };
        if now == self.unsubscribable.get() {
            return;
        }
        self.unsubscribable.set(now);
        let rows = self.selected_rows();
        self.triage_follows(&rows);
    }

    /// Go To's own list (DESIGN.md, "What Go To is for, and its rules", "One list, everywhere"): the one list every
    /// window shows (`crate::one_list`), with the message in view first (its actions in the one order, and its sender,
    /// whose actions open in place), and with rows selected the moves and labels for them; the last row searches mail.
    fn go_to_level(&self, selection: Option<triage::Selection>) -> Level {
        let viewer = self.is_viewer();
        let here = if viewer { Here::Viewer } else { Here::Mail };
        let rows = self.selected_rows();
        let context = self.command_context(&rows);
        // With rows selected, where they can go and the labels they can be given or have taken off: "Move to
        // Receipts", "Label As Travel", "Remove Label Travel". Archive, Trash and Spam are commands of their own.
        // Label rows only with the labels read: unread, a row could not say which way Enter goes.
        // A place with a verb of its name (a move, Archive, Move to Trash, a label) ranks below the verb (rule 4).
        let (verbs, twins) = match &selection {
            Some(selection) => {
                let moves = pickers::move_targets_for(self, selection);
                let labels = pickers::label_targets_for(self, selection);
                let counted = selection.labels.as_ref().map(|_| selection.keys.len());
                selection_verbs(moves, &labels, counted, Platform::Linux, &pickers::account_names(self))
            }
            None => (Vec::new(), Vec::new()),
        };
        let mut parts = one_list::gather(here);
        if !viewer {
            parts.places = below_verbs(self.place_rows(), &twins);
        }
        // The message in view: its actions, and its sender.
        let mut near = cera_core::one_list::message_actions(Platform::Linux, &context);
        // What the message being read holds besides its text: each attachment's Open and Save, each link's Open (the keyboard
        // reaches them here, never by Tab: DESIGN.md, "Moving between the areas").
        if let Some(view) = self.conversation.borrow().as_ref() {
            near.extend(view.thing_rows());
        }
        // A conversation's row names everyone in it ("John Smith, Jane Doe"): its sender is the address the row has,
        // named by its card where the address is on one (`cera_core::card_names`), else as the message or the people
        // known name it.
        if let [one] = rows.as_slice() {
            let user_id = self.with_list(|list| list.places().get(one.account).map(|(open, _)| open.user_id.clone())).flatten();
            let given = one.row.senders.first().map_or_else(|| one_list::name_of(&one.row.from_name, &one.row.from), |sender| sender.name.clone());
            let name = crate::card_names::get().name(user_id.as_deref(), &given, &one.row.from);
            if let Some(sender) = cera_core::one_list::sender_row(&name, &one.row.from) {
                near.push(sender);
            }
        }
        // Then the people the message being read went to, each once.
        if let Some(view) = self.conversation.borrow().as_ref() {
            for person in view.people_rows() {
                if !near.iter().any(|row| row.id.eq_ignore_ascii_case(&person.id)) {
                    near.push(person);
                }
            }
        }
        parts.in_view = cera_core::one_list::in_view(near, None);
        parts.verbs = verbs;
        parts.commands = commands::rows(Platform::Linux, &context);
        // `snooze fri 14` typed whole gives the rows Snooze's level shows for `fri 14` (never a bare `fri 14`), where
        // Snooze applies to the selection (docs/design/typed-times.md, "Decided", 3).
        let snoozing = if commands::snoozable(&context) { snooze::top_reads(self, selection.as_ref()) } else { None };
        let this = self.clone();
        let read = selection.filter(|selection| selection.labels.is_some());
        let mut level = one_list::top_level(here, parts, &self.goto_learned, Rc::new(move |row, typed| this.picked(row, typed, read.as_ref())));
        if snoozing.is_some() {
            level.reads = snoozing;
            level.reads_first = true;
        }
        level
    }

    /// The window's places as Go To's rows ("Go to Inbox"), `whose` under one of several accounts'.
    pub fn place_rows(&self) -> Vec<Row> {
        let places = self.sidebar.borrow().as_ref().map(Sidebar::places).unwrap_or_default();
        places.iter().map(|place| place_row(&place.key, &place.title, place.kind, place.subtitle.as_deref())).collect()
    }

    /// Goes to the place `key` (Go To's "Go to Inbox", from any window), its list focused.
    pub fn go_to_place(&self, key: &str) {
        let Some(sidebar) = self.sidebar.borrow().clone() else { return };
        let current = self.selected.borrow().clone();
        self.going.set(true);
        match current {
            // The sidebar says nothing of a row chosen again: its list opens anew from here (search results give
            // their place back).
            Some(selected) if selected.key == key => self.open_list(&selected, true),
            _ => sidebar.choose(key),
        }
        self.going.set(false);
        self.with_list(MessageList::focus);
    }

    /// What Enter on Go To's row does: for a row that opens a list, the list. `read` is the selection Go To opened
    /// over, its labels read, for Label As….
    fn picked(&self, row: &Row, typed: &str, read: Option<&triage::Selection>) -> Option<Level> {
        let here = if self.is_viewer() { Here::Viewer } else { Here::Mail };
        // A time typed after `snooze` at the top level: the same act as Snooze's level.
        if row.id.starts_with("snooze:") {
            snooze::top_act(self, row);
            return None;
        }
        // The sender of the message in view: their card and Add to Contacts… know the message (its picture, its
        // signature).
        if let Some(address) = cera_core::one_list::person_address(&row.id)
            && let [one] = self.selected_rows().as_slice()
            && one.row.from.eq_ignore_ascii_case(address)
            && let Some(open) = self.with_list(|list| list.places().get(one.account).map(|(open, _)| Arc::clone(open))).flatten()
        {
            let known = one_list::person(&row.title, address, Some(&open.user_id));
            return Some(one_list::person_level_met(known, Some((open, one.row.clone())), &self.goto_learned));
        }
        match one_list::picked(here, row, typed, &self.goto_learned) {
            one_list::Picked::Level(level) => return Some(*level),
            one_list::Picked::Done => return None,
            one_list::Picked::Not => {}
        }
        let (kind, rest) = row.id.split_once(':').unwrap_or((row.id.as_str(), ""));
        match kind {
            "place" => self.go_to_place(rest),
            cera_core::one_list::LINK_ROW | cera_core::one_list::FILE_OPEN_ROW | cera_core::one_list::FILE_SAVE_ROW | cera_core::one_list::BODY_ROW => {
                if let Some(view) = self.conversation.borrow().as_ref() {
                    view.do_thing(kind, rest);
                }
            }
            "move" => pickers::move_by_key(self, rest),
            "add" | "remove" => pickers::label_by_row(self, &row.id),
            "cmd" => match rest {
                "move-to" => return pickers::move_level(self),
                "label-as" => return read.and_then(|selection| pickers::label_level(self, selection.clone())),
                "snooze" => return snooze::level(self),
                "star" => triage::set_mark(self, Act::Star),
                "unstar" => triage::set_mark(self, Act::Unstar),
                "mark-read" => triage::set_mark(self, Act::Read),
                "mark-unread" => triage::set_mark(self, Act::Unread),
                name => {
                    let _ = WidgetExt::activate_action(&self.window, &full_action(name), None);
                }
            },
            _ => {}
        }
        None
    }

    /// Whether `address` is one of the contacts of an open account, as last read from the store (no request).
    pub fn is_contact(&self, address: &str) -> bool {
        one_list::is_contact(address)
    }

    /// What a row of a person's actions does (`cera_core::one_list::person_actions`), from Go To's list and from the
    /// person popover alike. `user_id` is the account a new contact is made in first, when the person was met in one.
    /// Events opens Go To at the events with them, the person's actions behind it.
    pub fn person_act(&self, id: &str, name: &str, address: &str, user_id: Option<&str>) {
        let known = one_list::person(name, address, user_id);
        if let Some(level) = one_list::act_on_person(&known, id, &self.goto_learned) {
            let person = one_list::person_level(known, &self.goto_learned);
            self.goto.open_levels(&self.window, vec![person, level], "");
        }
    }

    /// The search field, with `text` in it where there is some, raised: what a viewer's search keys hand over to the
    /// Mail window.
    pub fn search_with(&self, text: Option<String>) {
        self.present();
        if let Some(content) = &*self.content.borrow() {
            let entry = content.field.entry();
            content.field.reveal();
            if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
                entry.set_text(text.trim());
                entry.set_position(-1);
            }
        }
    }

    /// Searches mail for `words`, with them in the search field.
    pub fn search_for(&self, words: &str) {
        if self.is_viewer() {
            let words = words.to_owned();
            crate::application::in_mail(move |mail| mail.search_for(&words));
            return;
        }
        let query = Query::new(words.trim());
        if let Some(content) = &*self.content.borrow() {
            content.field.set_quietly(&query);
        }
        self.search(query);
    }

    /// Reads the open accounts' contacts, and the senders of the mail on this computer who are none, for Go To, in the
    /// background (`crate::one_list::refresh`); the next opening finds them. A read of the store: no request.
    fn read_people(&self) {
        let accounts = self.opened.borrow().clone();
        let (people, senders) = (Rc::clone(&self.people), Rc::clone(&self.senders));
        one_list::refresh(accounts, move |known| {
            let pair = |known: &one_list::Known| known.address.clone().map(|address| (known.name.clone(), address));
            people.replace(known.iter().filter(|known| known.card.is_some()).filter_map(pair).collect());
            senders.replace(known.iter().filter(|known| known.card.is_none()).filter_map(pair).collect());
        });
    }

    /// Where a search looks now (DESIGN.md, "Search"): every mailbox of every open account, or with the narrow scope
    /// the place the list showed, in the accounts it is of.
    fn search_targets(&self) -> Targets {
        let opened = self.opened.borrow();
        let target = |at: usize, place: Option<u64>| {
            opened.get(at).map(|(kept, open)| Target {
                opened: at,
                account: Arc::clone(open),
                place,
                user_id: kept.user_id.clone(),
                label: label(kept),
                places: self.places_at(at),
            })
        };
        match self.selected.borrow().as_ref() {
            Some(selected) if self.narrow.get() => Targets {
                accounts: selected.places.iter().filter_map(|&(at, place)| target(at, Some(place))).collect(),
                scope: Scope::Place { key: selected.key.clone(), title: selected.scope_name() },
            },
            _ => Targets { accounts: (0..opened.len()).filter_map(|at| target(at, None)).collect(), scope: Scope::All },
        }
    }

    /// Shows Proton's search for `query` in the list's pane, where the scope says, with the scope's switch over it;
    /// an empty query gives the mailbox back. An Account token keeps that account's mail alone.
    fn search(&self, query: Query) {
        if query.is_empty() {
            self.end_search();
            return;
        }
        let Some(content) = self.content.borrow().clone() else { return };
        self.searching.replace(Some(query.clone()));
        self.kind.set(None);
        let targets = self.search_targets();
        // A Folder or Label token names the place searched in each account that has one so named, the others left out.
        let named = query.names_place();
        let searched: Vec<(&Target, Option<u64>)> = targets
            .accounts
            .iter()
            .filter(|target| query.account().is_none_or(|only| only == target.user_id))
            .filter_map(|target| target.searched(&query).map(|place| (target, place)))
            .collect();
        let merged = self.opened.borrow().len() > 1;
        let places: Vec<(Arc<OpenAccount>, u64)> = searched.iter().map(|(target, _)| (Arc::clone(&target.account), 0)).collect();
        let names: Vec<Option<String>> = searched.iter().map(|(target, _)| merged.then(|| target.label.clone())).collect();
        let accounts: Vec<(Arc<OpenAccount>, u64, Option<String>)> =
            searched.iter().zip(&names).map(|((target, _), name)| (Arc::clone(&target.account), 0, name.clone())).collect();
        content.title.set_title(cera_core::finding::RESULTS_TITLE);
        // The token says where; otherwise the scope does.
        content.title.set_subtitle(&query.subtitle(&targets.scope));
        content.page.set_title(cera_core::finding::RESULTS_TITLE);
        content.filter.set_sensitive(false);
        self.show_scope(&content);
        // A place named by a token is the token's, with no switch to every mailbox over it.
        content.scope_bar.set_visible(!named);
        let narrow = matches!(targets.scope, Scope::Place { .. }) && !named;
        // The sidebar's highlight is the scope while results show: the place searched, or none for every mailbox.
        let scoped = self.selected.borrow().as_ref().filter(|_| narrow).map(|selected| selected.key.clone());
        if let Some(sidebar) = &*self.sidebar.borrow() {
            sidebar.scope(scoped.as_deref());
        }
        let source = Source::Search { query, places: searched.iter().map(|(_, place)| *place).collect(), narrow };
        let window = self.clone();
        // Searched in Sent, Drafts or Outbox, a result names the recipients as that list's rows do (the core's rule, `cera_core::mail_window::search_names_recipients`: the place's own flag, where the search is narrow).
        let recipients = self.selected.borrow().as_ref().is_some_and(|selected| narrow && selected.recipients);
        let list = MessageList::new(self, places, names, recipients, source, move |rows| window.chosen(rows, &accounts));
        if narrow {
            let wider = self.clone();
            list.offer(cera_core::finding::SEARCH_ALL_MAILBOXES, move || wider.set_narrow(false));
        }
        self.put_list(&content, list, false);
    }

    /// The scope's switch over search results: All Mailboxes, or the place they replaced, as the scope is.
    fn show_scope(&self, content: &Content) {
        let title = self.selected.borrow().as_ref().map(Selected::scope_name).unwrap_or_default();
        if let Some(place) = content.scope.toggle_by_name("place") {
            place.set_label(Some(&title));
            place.set_tooltip(&cera_core::finding::scope_place_tip(&title));
        }
        self.scope_quiet.set(true);
        content.scope.set_active_name(Some(if self.narrow.get() { "place" } else { "all" }));
        self.scope_quiet.set(false);
        content.scope_bar.set_visible(true);
    }

    /// A place was chosen in the sidebar. While results show, that is the search's scope (DESIGN.md, "Search"): the
    /// search shown is made again in that place, its query and tokens kept, and Escape later leaves the person in it;
    /// otherwise the place's list opens. Go To's "Go to Inbox" is a way there, not a scope: it ends the search.
    fn chosen_place(&self, selected: &Selected) {
        // A search whose Folder or Label token names the place has no scope to change: a place chosen leaves it.
        let scoped = self.searching.borrow().as_ref().is_some_and(|query| !query.names_place());
        if !scoped || self.going.get() {
            self.open_list(selected, true);
            return;
        }
        self.selected.replace(Some(selected.clone()));
        self.set_narrow(true);
    }

    /// Searches look in the place the list showed (`narrow`) or every mailbox; the search shown is made again there.
    fn set_narrow(&self, narrow: bool) {
        self.narrow.set(narrow);
        let listed = self.searching.borrow().clone();
        if let Some(query) = listed {
            self.search(query);
        }
    }

    /// Opens the message `row` of the account whose user ID is `user_id` in the conversation's pane, as a message
    /// found opens: Show Invitation in Mail from the Calendar window and Go To. Gives whether the account is open here.
    pub fn show_message(&self, user_id: &str, row: cera_core::mail::MessageRow) -> bool {
        let target = {
            let opened = self.opened.borrow();
            let Some(at) = opened.iter().position(|(kept, _)| kept.user_id == user_id) else { return false };
            let (kept, open) = &opened[at];
            Target { opened: at, account: Arc::clone(open), place: None, user_id: kept.user_id.clone(), label: label(kept), places: self.places_at(at) }
        };
        self.present();
        self.open_found(&target, row);
        true
    }

    /// Leaves search results for the mailbox they replaced.
    fn end_search(&self) {
        let searching = self.searching.borrow().is_some();
        if !searching {
            return;
        }
        let selected = self.selected.borrow().clone();
        if let Some(selected) = selected {
            self.open_list(&selected, false);
        }
    }

    /// Asks `list` to select the row whose conversation is shown, when it can be there; false when no conversation is
    /// shown or its account is not in the list.
    fn keep_reading(&self, list: &MessageList) -> bool {
        let Some((_, opening)) = self.opening.borrow().clone() else { return false };
        if self.showing.borrow().is_none() {
            return false;
        }
        let Some(at) = list.places().iter().position(|(listed, _)| Arc::ptr_eq(listed, &opening.account)) else { return false };
        let window = self.clone();
        // Not there: the pane empties as when nothing is selected.
        list.keep_reading((at, opening.row.id, opening.row.conversation), move || window.chosen(&[], &[]));
        true
    }

    /// Puts `list` in the pane, the conversation pane empty unless `keeps`: then the conversation shown stays.
    fn put_list(&self, content: &Content, list: MessageList, keeps: bool) {
        let typed = self.clone();
        // After the key's own handling, so the focus moves to Go To's field cleanly.
        list.on_typed(move |text| {
            let (typed, text) = (typed.clone(), text.to_owned());
            glib::idle_add_local_once(move || typed.go_to(&text));
        });
        let activated = self.clone();
        // Return (or a double click) on a row goes into it: a draft opens in the composer, any other message takes the
        // focus in the pane (DESIGN.md, "Moving between the areas").
        list.on_activated(move || {
            if activated.kind() == Some(Kind::Drafts) {
                activated.open_draft();
            } else {
                activated.areas.enter(MESSAGE_AREA);
            }
        });
        content.toolbar.set_content(Some(list.widget()));
        // The window opens with the focus in its list, where the arrows pick and Tab goes on to the message; later lists
        // (another place chosen in the sidebar) leave the focus where the person has it.
        let first = !self.started.replace(true);
        if first {
            list.focus();
        }
        self.list.replace(Some(list));
        if !keeps {
            self.clear_reading();
        }
        self.triage_follows(&[]);
    }

    /// Runs `with` on the list shown, if one is.
    /// What the list shown cannot ask Proton for (offline, or Cera's own stop), told to the window's one banner, so it
    /// is said once and not by the list as well.
    pub fn hold(&self, held: Option<cera_core::views::live::Held>) {
        if let Some(content) = &*self.content.borrow() {
            content.notice.hold(held);
        }
    }

    /// The list is asking Proton for a page while it shows what the store held: "Updating…" in the header if it takes
    /// more than a second.
    pub fn updating(&self, asking: bool) {
        if let Some(content) = &*self.content.borrow() {
            content.updating.follow(asking);
        }
    }

    /// The error a request of `account` came to, for its notices (an account's problem is said once, by the banner
    /// and the sidebar, not in a toast for each request).
    /// Whether a notice says it (the window then toasts nothing).
    pub fn note(&self, account: &OpenAccount, error: &cera_core::mail::MailError) -> bool {
        let said = account.note(error);
        if let Some(content) = &*self.content.borrow() {
            content.notice.refresh();
        }
        said
    }

    /// The rows the window's commands are as the selection stands: the list's selection, or in a viewer its one message.
    pub fn selected_rows(&self) -> Vec<FeedRow> {
        if self.is_viewer() { self.viewed_rows() } else { self.with_list(MessageList::selected).unwrap_or_default() }
    }

    pub fn with_list<T>(&self, with: impl FnOnce(&MessageList) -> T) -> Option<T> {
        self.list.borrow().as_ref().map(with)
    }

    /// Whether `act` (a mark) takes the rows it changes out of the list shown (`triage::takes_rows_out`).
    pub fn mark_takes_rows_out(&self, act: Act) -> bool {
        let shape = self.selected.borrow().as_ref().map(|selected| self.shapes.borrow().get(&selected.key).shape).unwrap_or_default();
        triage::takes_rows_out(act, self.kind(), &shape, self.searching.borrow().is_some())
    }

    /// What the list shown is.
    pub fn kind(&self) -> Option<Kind> {
        self.kind.get()
    }

    /// Each open account's places as last read, in the accounts' order.
    pub fn account_places(&self) -> Vec<Places> {
        self.places.borrow().clone()
    }

    /// The open account at `index` among the open accounts (a sidebar row's account).
    pub fn open_account(&self, index: usize) -> Option<Arc<OpenAccount>> {
        self.opened.borrow().get(index).map(|(_, open)| Arc::clone(open))
    }

    /// How many accounts are open.
    pub fn open_account_count(&self) -> usize {
        self.opened.borrow().len()
    }

    /// The open account's label, as the sidebar and the lists name it.
    pub fn account_label(&self, index: usize) -> String {
        self.opened.borrow().get(index).map(|(account, _)| label(account)).unwrap_or_default()
    }

    /// Shows the Inbox (the tray's "Inbox: 12 Unread"): the sidebar's first Inbox row, which merges every account's
    /// when there are several. Nothing while the sidebar has no places yet.
    pub fn show_inbox(&self) {
        let Some(sidebar) = self.sidebar.borrow().clone() else { return };
        let Some(inbox) = sidebar.places().into_iter().find(|place| place.kind == Some(Kind::Inbox)) else { return };
        // Not matched on the borrow: choosing a row changes `selected` while it runs.
        let current = self.selected.borrow().clone();
        match current {
            Some(selected) if selected.key == inbox.key => self.open_list(&selected, true),
            _ => sidebar.choose(&inbox.key),
        }
        self.with_list(MessageList::focus);
    }

    /// Shows the page that signs an account in again (the tray's "Jane Doe Must Sign In Again…"), as the banner's
    /// button does, for the account `user_id`; every account that must when it is not found.
    pub fn show_sign_in(&self, user_id: &str) {
        let Some(model) = self.model.borrow().clone() else { return };
        let mut closed = self.closed_accounts();
        if closed.iter().any(|(account, _)| account.user_id == user_id) {
            closed.retain(|(account, _)| account.user_id == user_id);
        }
        if closed.is_empty() {
            return;
        }
        let page = sign_in::page(self, Rc::clone(&model), &closed);
        self.set_page(&page, Some(model));
    }

    /// The sidebar row whose list is shown (under search results, the one they replaced).
    pub fn selected(&self) -> Option<Selected> {
        self.selected.borrow().clone()
    }

    /// The list shows search results.
    pub fn searching(&self) -> bool {
        self.searching.borrow().is_some()
    }

    /// Whether the conversation shown is `account`'s `thread` (in conversation mode) or its message `message`: the
    /// person reading it hears of new mail in it there, not from a notification.
    pub fn is_reading(&self, account: &Arc<OpenAccount>, message: u64, thread: u64) -> bool {
        let Some((at, id, conversation)) = *self.showing.borrow() else { return false };
        self.account_index(account) == Some(at) && if conversation { id == thread } else { id == message }
    }

    /// The place of `account` among the open accounts.
    pub fn account_index(&self, account: &Arc<OpenAccount>) -> Option<usize> {
        self.opened.borrow().iter().position(|(_, open)| Arc::ptr_eq(open, account))
    }

    /// What Move to… and Label As… have learned.
    pub fn pickers(&self) -> Rc<Learned> {
        Rc::clone(&self.pickers)
    }

    /// Go To and the pickers' list.
    pub fn goto(&self) -> Rc<GoTo> {
        Rc::clone(&self.goto)
    }

    pub fn push_undo(&self, undo: Undo) {
        if let Some(toast) = self.undo_toast.take() {
            toast.dismiss();
        }
        self.undos.borrow_mut().push(undo);
    }

    /// Whether Ctrl+Z has a change to take back that is not too old (`cera_core::triage::Undos`).
    fn has_undo(&self) -> bool {
        self.undos.borrow_mut().has()
    }

    /// Takes out of Ctrl+Z's list what `which` names: a send's Undo, once its toast is gone.
    pub fn forget_undo(&self, which: impl Fn(&Undo) -> bool) {
        self.undos.borrow_mut().forget(which);
    }

    /// Shows `toast` over the window.
    pub fn add_toast(&self, toast: &adw::Toast) {
        self.toasts.add_toast(toast.clone());
    }

    pub fn pop_undo(&self) -> Option<Undo> {
        if let Some(toast) = self.undo_toast.take() {
            toast.dismiss();
        }
        self.undos.borrow_mut().pop()
    }

    /// A toast with Undo, which takes back the last change, as Ctrl+Z does.
    pub fn toast_with_undo(&self, text: &str) {
        let toast = adw::Toast::builder().title(text).button_label("Undo").action_name("win.undo").priority(adw::ToastPriority::High).build();
        self.toasts.add_toast(toast.clone());
        self.undo_toast.replace(Some(toast));
    }

    /// The selection changed: one row opens, several say so, none leaves the pane empty; the triage commands follow.
    fn chosen(&self, rows: &[FeedRow], accounts: &[(Arc<OpenAccount>, u64, Option<String>)]) {
        self.unsubscribable.set(None);
        if !rows.is_empty() {
            self.found_let_go();
            // The row put back at the start is shown as it was; any other row chosen ends the wait for it.
            if rows.len() == 1 && self.restored_row.get() == Some(key_of(&rows[0])) {
                self.skip_read_on_open.set(true);
            }
            self.restored_row.set(None);
        }
        self.triage_follows(rows);
        if self.selecting.get() {
            return self.selecting_follows(rows);
        }
        if rows.len() != 1 || self.kind() == Some(Kind::Drafts) {
            self.skip_read_on_open.set(false);
        }
        match rows {
            [] => self.selection_emptied(),
            [one] if self.kind() == Some(Kind::Drafts) => {
                // The account's place now, not as the list was made: the accounts may have moved since.
                if let Some((open, _, _)) = accounts.get(one.account)
                    && let Some(account) = self.account_index(open)
                {
                    self.show_draft(account, Arc::clone(open), one.row.clone());
                }
            }
            [one] => {
                if let Some((open, place, name)) = accounts.get(one.account)
                    && let Some(account) = self.account_index(open)
                {
                    let opening = Opening { account: Arc::clone(open), place: *place, row: one.row.clone(), account_name: name.clone(), at: None };
                    if *place == 0 {
                        // A search's row, listed in no place: read in the place it is in.
                        self.open_in_its_place(account, Arc::clone(open), one.row.clone(), name.clone(), false);
                    } else if self.searching.borrow().is_some() && !one.row.conversation {
                        self.open_at(account, Arc::clone(open), *place, one.row.clone(), name.clone(), false);
                    } else {
                        self.open_conversation(account, opening);
                    }
                }
            }
            several => self.show_several(several),
        }
    }

    /// Nothing is selected now. Usually it is the person's own doing (Back to the List, a move taking the row away),
    /// and the pane is cleared. But a conversation deleted at Proton, or from another device, takes its row out of the
    /// list too, and then the pane says so, with the way back to the list, instead of emptying: the store says which.
    fn selection_emptied(&self) {
        let own = self.own_departure.take().is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(3));
        let shown = self.opening.borrow().as_ref().map(|(_, opening)| (Arc::clone(&opening.account), opening.row.id, opening.row.conversation));
        let Some((account, id, conversation)) = shown else { return self.leave_pane() };
        if own {
            return self.leave_pane();
        }
        if self.conversation.borrow().as_ref().is_some_and(ConversationView::is_gone) {
            // Already said, and what the pane says stays until the person goes back to the list.
            return;
        }
        let key = *self.showing.borrow();
        let window = self.clone();
        tasks::run(async move { account.stored_thread(id, conversation).await }, move |stored| {
            // Another row was opened, or this one selected again, while the store was read.
            if *window.showing.borrow() != key || window.with_list(|list| !list.selected().is_empty()).unwrap_or(false) {
                return;
            }
            match stored {
                Ok(Stored::Gone) => {
                    if let Some(view) = &*window.conversation.borrow() {
                        view.say_gone();
                    }
                }
                _ => window.leave_pane(),
            }
        });
    }

    /// Clears the pane; a narrow window shows the list.
    fn leave_pane(&self) {
        self.clear_reading();
        if let Some(split) = &*self.split.borrow()
            && split.is_collapsed()
        {
            split.set_show_content(false);
        }
    }

    /// The keyboard's focus to the list, on the row selected (Escape in the message).
    pub fn focus_list_area(&self) {
        self.areas.enter(LIST_AREA);
    }

    /// Tab's areas: the places, the list and the message, each in sight only while it shows (a places' pane the person
    /// hid, or that overlays, a pane folded away, an empty reading pane are skipped).
    fn set_areas(&self, places: &Sidebar) {
        let (sidebar, entered) = (places.clone(), places.clone());
        let list = {
            let (shown, held, enter) = (self.clone(), self.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.with_list(|list| list.widget().is_mapped()).unwrap_or(false)),
                holds: Box::new(move |focus| held.with_list(|list| list.holds(focus)).unwrap_or(false)),
                enter: Box::new(move || enter.with_list(MessageList::focus).unwrap_or(false)),
            }
        };
        let message = {
            let (shown, held, enter) = (self.clone(), self.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.conversation.borrow().as_ref().is_some_and(|view| view.widget().is_mapped())),
                holds: Box::new(move |focus| held.conversation.borrow().as_ref().is_some_and(|view| view.holds(focus))),
                enter: Box::new(move || enter.conversation.borrow().as_ref().is_some_and(ConversationView::enter)),
            }
        };
        self.areas.set(vec![crate::areas::Area::of(places.widget(), move || sidebar.focus()), list, message]);
        // Return on a place goes to its list.
        let to_list = self.clone();
        entered.on_entered(move || to_list.focus_list_area());
    }

    /// Back to the List, from a conversation that was deleted elsewhere: the pane is cleared, the list shown, and no
    /// row stays selected.
    pub fn back_to_list(&self) {
        // A viewer has no list to go back to: its way out is closing.
        if self.is_viewer() {
            self.window.close();
            return;
        }
        self.leave_pane();
        self.with_list(MessageList::unselect);
    }

    /// The person's own action (a move, a deletion) is taking the selected rows out of the list: the pane clears as
    /// the selection empties, never saying "deleted elsewhere".
    pub fn departing(&self) {
        self.own_departure.set(Some(std::time::Instant::now()));
    }

    /// The triage commands as the rows selected allow: enabled with a selection, the menu's words turned around.
    fn triage_follows(&self, rows: &[FeedRow]) {
        if !cera_core::mail_window::opens_draft(rows, self.kind()) {
            self.draft.replace(None);
            self.enable("open-draft", false);
        }
        // Which commands are on for the rows: the core's, the Mac's too (`cera_core::mail_window::commands_on`).
        let context = self.command_context(rows);
        for (name, on) in cera_core::mail_window::commands_on(rows, self.kind(), &context) {
            self.enable(name, on);
        }
        self.favorite_actions_follow();
        snooze::prepare(self);
        if let Some(reading) = &*self.reading.borrow() {
            self.fill_triage_menu(&reading.menu, rows, false);
        }
        self.zoom_actions_follow();
        self.show_zoom_percentage();
    }

    /// Fills the conversation's menu or a row's context menu from the message's one list (`cera_core::one_list::
    /// MESSAGE_ACTIONS`): its groups as sections, in its order (the frequent first, the destructive last), with Go To's
    /// titles; a verb with an opposite as one entry saying the way it goes. What reads the message shown (its tools),
    /// the steps through the list and the zoom are the conversation's menu's alone, after the tools.
    fn fill_triage_menu(&self, menu: &gio::Menu, rows: &[FeedRow], row_context: bool) {
        use cera_core::mail_window::Part;
        menu.remove_all();
        let context = self.command_context(rows);
        for part in cera_core::mail_window::triage_menu(rows, self.kind(), &context, self.is_viewer(), row_context) {
            match part {
                Part::Section(entries) | Part::Steps(entries) => {
                    let section = gio::Menu::new();
                    for entry in entries {
                        section.append(Some(entry.title), Some(&format!("win.{}", entry.action)));
                    }
                    menu.append_section(None, &section);
                }
                Part::Zoom => {
                    let zoom = gio::Menu::new();
                    let item = gio::MenuItem::new(None, None);
                    item.set_attribute_value("custom", Some(&"message-zoom".to_variant()));
                    zoom.append_item(&item);
                    menu.append_section(None, &zoom);
                }
            }
        }
    }

    /// The row context menu: the conversation's sections, without what reads the message shown.
    pub fn row_menu(&self, rows: &[FeedRow]) -> gio::Menu {
        let menu = gio::Menu::new();
        self.fill_triage_menu(&menu, rows, true);
        menu
    }

    fn enable(&self, name: &str, enabled: bool) {
        let window = cera_core::mail_window::Window {
            viewer: self.is_viewer(),
            typing: self.typing.get(),
            accounts_open: !self.opened.borrow().is_empty(),
        };
        let enabled = enabled && cera_core::mail_window::allowed(name, window);
        if let Some(action) = self.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
            action.set_enabled(enabled);
        }
    }

    /// An inline reply took the focus (`true`) or left it: the keys a text field needs are its meanwhile, the
    /// window's again after, as the selection allows.
    pub fn set_typing(&self, typing: bool) {
        if self.typing.replace(typing) == typing {
            return;
        }
        let rows = self.selected_rows();
        self.triage_follows(&rows);
        for name in ["undo", "go-to", "filter"] {
            self.enable(name, true);
        }
    }

    /// Keeps `reply`, the inline reply to the conversation `key`.
    pub fn keep_reply(&self, key: ReplyKey, reply: Rc<Composer>) {
        let mut replies = self.replies.borrow_mut();
        replies.retain(|(known, _)| *known != key);
        replies.push((key, reply));
    }

    /// The drafts of the inline replies being written, which their conversations do not show again as messages.
    pub fn reply_drafts(&self) -> Vec<u64> {
        self.replies.borrow().iter().filter_map(|(_, reply)| reply.draft_id()).collect()
    }

    /// The conversation `key`'s inline reply is gone (sent, deleted or popped out).
    pub fn forget_reply(&self, key: ReplyKey) {
        self.replies.borrow_mut().retain(|(known, _)| *known != key);
    }

    /// Reply, Reply All, Forward from a key, the menu, the header bar or Go To: the message with focus in the
    /// conversation, else its newest (DESIGN.md, "The conversation").
    fn reply(&self, how: Reply) {
        let focused = self.conversation.borrow().as_ref().and_then(|view| view.focused_message());
        self.reply_to(how, focused);
    }

    /// Reply, Reply All, Forward to message `message` of the conversation shown (the buttons of its head), or to its
    /// newest when none is given: the conversation gets its inline reply at the top; one per conversation, so one
    /// already begun takes the focus instead.
    pub fn reply_to(&self, how: Reply, message: Option<u64>) {
        let Some(key) = *self.showing.borrow() else { return };
        // A draft or a scheduled message is opened and edited, never replied to (as the header bar's Reply is off there).
        if matches!(self.kind(), Some(Kind::Drafts | Kind::Scheduled)) {
            self.toast("A draft or a scheduled message cannot be replied to");
            return;
        }
        if crate::settings::get().reply_in_window {
            let message = message.or_else(|| self.conversation.borrow().as_ref().and_then(|view| view.messages().first().copied()));
            match message {
                Some(message) => Composer::reply_in_window(self, key.0, message, how),
                None => self.toast("The conversation is still opening"),
            }
            return;
        }
        let kept = self.replies.borrow().iter().find(|(known, _)| *known == key).map(|(_, reply)| Rc::clone(reply));
        let conversation = self.conversation.borrow();
        let Some(view) = conversation.as_ref() else { return };
        if let Some(reply) = kept {
            view.put_reply(reply.widget());
            reply.present();
            return;
        }
        let Some(message) = message.or_else(|| view.messages().first().copied()) else {
            self.toast("The conversation is still opening");
            return;
        };
        if let Some(reply) = Composer::reply(self, key.0, message, how, key) {
            view.put_reply(reply.widget());
            self.keep_reply(key, reply);
        }
    }

    /// Runs `then` on the conversation shown, if one is.
    pub fn with_conversation(&self, then: impl FnOnce(&ConversationView)) {
        if let Some(view) = self.conversation.borrow().as_ref() {
            then(view);
        }
    }

    /// Forward as Attachment: a new message in a window of its own with the message with focus, else the conversation's
    /// newest (the one Forward would quote) attached as an `.eml`, nothing quoted.
    fn forward_as_attachment(&self) {
        let Some(key) = *self.showing.borrow() else { return };
        let message = self.conversation.borrow().as_ref().and_then(|view| view.focused_message().or_else(|| view.messages().first().copied()));
        match message {
            Some(message) => Composer::forward_as_attachment(self, key.0, message),
            None => self.toast("The conversation is still opening"),
        }
    }

    /// The pane for several rows selected (DESIGN.md, "The list", "Several selected"): how many, in the core's words, and
    /// the actions that act on all of them, each a button on the window's own action, so it is on and off as the keys
    /// and the header bar's commands are (`cera_core::mail_window::several_selected`).
    fn show_several(&self, rows: &[FeedRow]) {
        let Some(reading) = self.reading.borrow().clone() else { return };
        self.leave_pane_draft();
        self.showing.replace(None);
        self.opening.replace(None);
        self.conversation.replace(None);
        self.zoom_actions_follow();
        let several = cera_core::mail_window::several_selected(rows, self.kind(), &self.command_context(rows));
        reading.title.set_title("");
        reading.page.set_title(&several.title);
        reading.toolbar.set_content(Some(&several_page(&several)));
    }

    /// A draft selected in Drafts: the reading pane shows it in the inline reply's card, its fields folded to one line
    /// with Pop Out, where it is written as in a window (DESIGN.md, "The composer"). A draft being written elsewhere
    /// already (a window of its own, an inline reply) is not opened twice: the pane says where it is.
    fn show_draft(&self, account: usize, open: Arc<OpenAccount>, row: cera_core::mail::MessageRow) {
        let Some(reading) = self.reading.borrow().clone() else { return };
        self.draft.replace(Some((account, Arc::clone(&open), row.clone())));
        self.enable("open-draft", true);
        if let Some(split) = &*self.split.borrow() {
            split.set_show_content(true);
        }
        let same = self.pane_draft.borrow().as_ref().is_some_and(|(held, id, _)| Arc::ptr_eq(held, &open) && *id == row.id);
        if same {
            return;
        }
        self.leave_pane_draft();
        self.showing.replace(None);
        self.opening.replace(None);
        self.conversation.replace(None);
        self.zoom_actions_follow();
        let subject = if row.subject.trim().is_empty() { "(No Subject)".to_owned() } else { row.subject.clone() };
        reading.title.set_title(&subject);
        reading.page.set_title(&subject);
        // Drafts lists single messages (`Settings::lists_conversations`), so a row is the draft itself; a row that
        // is a conversation all the same opens in a window, where its draft is found first.
        if row.conversation {
            let page = crate::states::page("document-edit-symbolic", &subject, None);
            let button = gtk::Button::builder().label("Open in Window").action_name("win.open-draft").halign(gtk::Align::Center).build();
            button.add_css_class("pill");
            page.set_child(Some(&button));
            reading.toolbar.set_content(Some(&page));
            return;
        }
        if let Some(writing) = Composer::writing(&open.user_id, row.id) {
            reading.toolbar.set_content(Some(&draft_elsewhere(&subject, Some(&writing))));
            return;
        }
        let Some(composer) = Composer::in_pane(self, account, row.id) else { return };
        let holder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(12).margin_end(12).margin_top(12).margin_bottom(12).build();
        // Tab is the composer's own: its fields and format bar (`areas`).
        composer.widget().add_css_class(crate::areas::KEEPS_TAB);
        holder.append(composer.widget());
        reading.toolbar.set_content(Some(&holder));
        self.pane_draft.replace(Some((open, row.id, composer)));
    }

    /// The draft in the reading pane is left (another row chosen, the pane emptied): saved if it changed, quietly.
    fn leave_pane_draft(&self) {
        let left = self.pane_draft.borrow_mut().take();
        if let Some((_, _, composer)) = left {
            composer.leave_pane();
        }
    }

    /// The draft in the reading pane closed itself (sent, scheduled, discarded): the pane empties.
    pub fn pane_draft_gone(&self, composer: &Composer) {
        let ours = self.pane_draft.borrow().as_ref().is_some_and(|(_, _, held)| std::ptr::eq(held.as_ref(), composer));
        if ours {
            self.pane_draft.replace(None);
            self.clear_reading();
        }
    }

    /// The draft in the reading pane popped out to a window of its own: the pane says so, with the way to it.
    pub fn pane_draft_popped_out(&self, composer: &Composer) {
        let ours = self.pane_draft.borrow().as_ref().is_some_and(|(_, _, held)| std::ptr::eq(held.as_ref(), composer));
        if !ours {
            return;
        }
        self.pane_draft.replace(None);
        if let Some(reading) = self.reading.borrow().as_ref() {
            reading.toolbar.set_content(Some(&draft_elsewhere(&reading.page.title(), None)));
        }
    }

    /// A composer closed and Proton has its draft `id` of the account `user_id`: if that draft is the one selected in
    /// Drafts, and the pane says it is written elsewhere, the pane shows it again.
    pub fn draft_closed(&self, user_id: &str, id: u64) {
        if self.pane_draft.borrow().is_some() || self.kind() != Some(Kind::Drafts) {
            return;
        }
        let Some((account, open, row)) = self.draft.borrow().clone() else { return };
        if open.user_id == user_id && row.id == id && !row.conversation {
            self.show_draft(account, open, row);
        }
    }

    /// Opens the draft selected in Drafts in a window (Return, a double click): the one the reading pane shows moves
    /// there, everything in it kept; in Proton's conversation mode the row is the draft's conversation, which may hold
    /// the messages it answers too, so the draft itself is found in it first.
    fn open_draft(&self) {
        let Some((account, open, row)) = self.draft.borrow().clone() else { return };
        let shown = self.pane_draft.borrow().as_ref().filter(|(held, id, _)| Arc::ptr_eq(held, &open) && *id == row.id).map(|(_, _, composer)| Rc::clone(composer));
        if let Some(composer) = shown {
            composer.pop_out_of_pane();
            return;
        }
        if !row.conversation {
            Composer::open_draft(self, account, row.id);
            return;
        }
        let window = self.clone();
        tasks::run(async move { open.draft_in(row.id).await }, move |found| match found {
            Ok(Some(id)) => Composer::open_draft(&window, account, id),
            Ok(None) => window.toast("This conversation holds no draft"),
            Err(problem) => window.toast(&format!("The draft could not open: {problem}")),
        });
    }

    /// New Message: from the account whose mailbox shows, or the first account when they are merged.
    fn new_message(&self) {
        self.new_message_to_all(&[]);
    }

    /// New Message to `address` from the account `user_id` (a contact's own), else as New Message chooses.
    pub fn new_message_to_from(&self, user_id: &str, address: &str) {
        self.new_message_to_people(Some(user_id), vec![address.to_owned()]);
    }

    /// New Message to `to` from the account `user_id` where Mail has it open (the contacts' own), else as New Message
    /// chooses.
    fn new_message_to_people(&self, user_id: Option<&str>, to: Vec<String>) {
        let at = self.opened.borrow().iter().position(|(account, _)| Some(account.user_id.as_str()) == user_id);
        match at {
            Some(at) => Composer::new_message(self, at, to),
            None => self.new_message_to_all(&to),
        }
    }

    /// New Message takes people dropped on it (`docs/design/drag-and-drop.md`, "A contact or group onto New
    /// Message"): contacts dragged from the Contacts window, written to from their account where Mail has it open,
    /// and address text from elsewhere ("Anna Berg <anna@example.com>", a list of them). Text holding no address shows
    /// no drop. A new message opens to them; nothing is sent.
    fn take_people(&self, compose: &gtk::Button) {
        let target = gtk::DropTarget::new(String::static_type(), gtk::gdk::DragAction::COPY);
        // The text is read as the drag comes over, so text with no address in it is refused before the drop.
        target.set_preload(true);
        target.connect_value_notify(|target| {
            let text = target.value().and_then(|value| value.get::<String>().ok());
            if text.is_some_and(|text| people_dropped(&text, crate::contacts::dragged()).1.is_empty()) {
                target.reject();
            }
        });
        let this = self.clone();
        target.connect_drop(move |_, value, _, _| {
            let Ok(text) = value.get::<String>() else { return false };
            let (user_id, to) = people_dropped(&text, crate::contacts::dragged());
            if to.is_empty() {
                return false;
            }
            this.new_message_to_people(user_id.as_deref(), to);
            true
        });
        compose.add_controller(target);
    }

    /// A new message from a `mailto:` link opened from outside Cera, from the account New Message uses; the link's
    /// addresses left out (not addresses) are said once.
    pub fn new_message_from_link(&self, link: cera_core::outside::Mailto) {
        self.new_message_from_link_as(None, link);
    }

    /// A new message from a `mailto:` link, from the account `user_id` where Mail has it open (a link clicked in that
    /// account's message), else from the account New Message uses.
    pub fn new_message_from_link_as(&self, user_id: Option<&str>, link: cera_core::outside::Mailto) {
        if self.opened.borrow().is_empty() {
            self.toast("Sign in to write this message");
            return;
        }
        let own = self.opened.borrow().iter().position(|(account, _)| Some(account.user_id.as_str()) == user_id);
        let account = own.or_else(|| self.selected.borrow().as_ref().and_then(|selected| match selected.places.as_slice() {
            [(account, _)] => Some(*account),
            _ => None,
        }));
        if link.left_out > 0 {
            let words = if link.left_out == 1 { "An address in the link is not an address and was left out".to_owned() } else { format!("{} addresses in the link are not addresses and were left out", link.left_out) };
            self.toast(&words);
        }
        Composer::new_message_from_link(self, account.unwrap_or(0), link);
    }

    fn new_message_to_all(&self, to: &[String]) {
        if self.opened.borrow().is_empty() {
            return;
        }
        let account = self.selected.borrow().as_ref().and_then(|selected| match selected.places.as_slice() {
            [(account, _)] => Some(*account),
            _ => None,
        });
        Composer::new_message(self, account.unwrap_or(0), to.to_vec());
    }

    /// The open accounts the mail shows, in the core's order.
    pub fn opened(&self) -> Vec<(Account, Arc<OpenAccount>)> {
        self.opened.borrow().clone()
    }

    /// A toast with a button that runs `pressed`; given back, so a caller can hear it go.
    pub fn toast_with(&self, text: &str, button: &str, pressed: impl Fn() + 'static) -> adw::Toast {
        let toast = adw::Toast::builder().title(text).button_label(button).priority(adw::ToastPriority::High).build();
        toast.connect_button_clicked(move |_| pressed());
        self.toasts.add_toast(toast.clone());
        toast
    }

    pub fn present(&self) {
        self.window.present();
    }

    /// The kept accounts that would not open, with why (Preferences' Accounts).
    pub fn closed_accounts(&self) -> Vec<(Account, String)> {
        self.model.borrow().as_ref().map(|model| model.closed_accounts()).unwrap_or_default()
    }

    /// Forgets what Go To and the pickers have learned (Preferences, Privacy and Security).
    pub fn forget_learned(&self) {
        self.goto_learned.forget_all();
        self.pickers.forget_all();
    }

    /// Cera's own settings changed in Preferences: what the window shows now follows them. The conversation shown
    /// opens again in its new order or colours; the Reply button takes its new default. Message text zoom changes
    /// existing bodies in place. The rest is read as it is used.
    pub fn settings_changed(&self, before: &cera_core::preferences::Preferences, after: &cera_core::preferences::Preferences) {
        if before.default_reply != after.default_reply
            && let Some(reading) = &*self.reading.borrow()
        {
            show_default_reply(&reading.reply, after.default_reply);
        }
        if before.newest_first != after.newest_first || before.message_backgrounds != after.message_backgrounds {
            self.reopen_conversation();
        }
        if before.list_density != after.list_density {
            self.with_list(|list| list.set_density(after.list_density));
        }
        if before.message_zoom != after.message_zoom {
            if let Some(view) = &*self.conversation.borrow() {
                view.set_message_zoom(after.message_zoom);
            }
            self.show_zoom_percentage();
        }
    }

    /// Opens the conversation shown again, as it now reads (Preferences changed its order, its colours, what loads).
    /// Once its messages have shown it is the same reading, so it marks nothing read: a message marked unread stays so.
    /// One that could not open (Try Again) is read as any opening is.
    pub fn reopen_conversation(&self) {
        if self.is_viewer() {
            self.reopen_viewer();
            return;
        }
        let shown = self.opening.borrow().clone();
        if let Some((account, opening)) = shown {
            self.showing.replace(None);
            self.skip_read_on_open.set(self.conversation_was_read());
            self.open_conversation(account, opening);
        }
    }

    /// Lists the place shown again, its rows drawn anew (Show Sender Images changed).
    pub fn relist(&self) {
        let selected = self.selected.borrow().clone();
        if self.searching.borrow().is_none()
            && let Some(selected) = selected
        {
            self.open_list(&selected, false);
        }
    }

    /// Shows the mail anew, the places and their counts read again (Proton's conversation mode changed).
    pub fn reload(&self) {
        let model = self.model.borrow().clone();
        if let Some(model) = model {
            self.show_as(model, true);
        }
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    /// What the model has: the sign-in while no account is open, the mail otherwise, with a banner naming any account
    /// that must sign in again. An account closing while the mail shows updates it in place (`update_in_place`); the
    /// first showing, and the mail again after a sign-in page, build it.
    pub fn show(&self, model: Rc<Model>) {
        self.show_as(model, false);
    }

    /// An account was named or tinted (Preferences, Accounts): the sidebar's sections and the list's rows say the new
    /// label, the list opening again on the row it shows.
    pub fn accounts_renamed(&self) {
        let Some(model) = self.model.borrow().clone() else { return };
        self.show_as(model, true);
    }

    /// `show`, built anew whatever is shown (`anew`).
    fn show_as(&self, model: Rc<Model>, anew: bool) {
        self.model.replace(Some(Rc::clone(&model)));
        let open = model.open_accounts();
        let closed = model.closed_accounts();
        let before: Vec<String> = self.opened.borrow().iter().map(|(account, _)| account.user_id.clone()).collect();
        self.forget_closed(&open);
        if open.is_empty() {
            self.stop_following();
            self.list.replace(None);
            self.forget_accounts();
            crate::application::ready(crate::application::Opens::Mail, false);
            self.set_page(&sign_in::page(self, Rc::clone(&model), &closed), None);
            return;
        }
        let in_place = !anew && self.can_update(&open);
        let now: Vec<String> = open.iter().map(|(account, _)| account.user_id.clone()).collect();
        let moved = moved(&before, &now);
        self.reindex(&moved);
        self.opened.replace(open);
        self.account_actions();
        if in_place {
            self.update_in_place(&moved, &model, &closed);
            return;
        }
        self.stop_following();
        self.list.replace(None);
        self.placed.set(false);
        let window = self.clone();
        let menus = window.clone();
        let sidebar = Sidebar::new(move |selected| window.chosen_place(selected), move |action, row| place_menus::run(&menus, action, row));
        // Messages dropped on a place, folders and labels nested and reordered (`crate::drag`), as the sidebar's
        // other callbacks hold the window.
        {
            let (over, dropped) = (self.clone(), self.clone());
            sidebar.take_drops(crate::sidebar::Drops {
                over: Box::new(move |selected, at, modifier| crate::drag::over_place(&over, selected, at, modifier)),
                dropped: Box::new(move |selected, at, modifier, row, point| crate::drag::drop_on_place(&dropped, selected, at, modifier, row, point)),
            });
        }
        self.set_split(&sidebar, self.signed_out_banner(&model, &closed));
        self.sidebar.replace(Some(sidebar.clone()));
        self.follow_places(sidebar);
        self.read_people();
    }

    /// The mail shows, and every account that is open now is open as it was: the window can take the change as it is
    /// (an account closing) without being built anew.
    fn can_update(&self, open: &[(Account, Arc<OpenAccount>)]) -> bool {
        let before = self.opened.borrow();
        !before.is_empty()
            && self.content.borrow().is_some()
            && self.sidebar.borrow().is_some()
            && self.list.borrow().is_some()
            && self.places.borrow().len() == before.len()
            && open.iter().all(|(_, now)| before.iter().any(|(_, was)| Arc::ptr_eq(was, now)))
    }

    /// An account closed with the mail shown (DESIGN.md, "The Mail window"): the places, the list and the
    /// conversation of the accounts that stay stay. The sidebar is kept, its rows found under the accounts' new
    /// places; the list is kept when every place it shows is of an account still open, else made again on the same
    /// row (search results again for the accounts left), the conversation shown selected again once it is listed.
    fn update_in_place(&self, moved: &[Option<usize>], model: &Rc<Model>, closed: &[(Account, String)]) {
        let (Some(content), Some(sidebar)) = (self.content.borrow().clone(), self.sidebar.borrow().clone()) else { return };
        let to_new = |at: usize| moved.get(at).copied().flatten();
        // The conversation, its place among the accounts now; gone with its account.
        let shown_of_closed = self.showing.borrow().is_some_and(|(at, _, _)| to_new(at).is_none());
        if shown_of_closed {
            self.clear_reading();
        }
        if let Some(key) = self.showing.borrow_mut().as_mut() {
            key.0 = to_new(key.0).unwrap_or(key.0);
        }
        if let Some((at, _)) = self.opening.borrow_mut().as_mut() {
            *at = to_new(*at).unwrap_or(*at);
        }
        let shown_row = self.opening.borrow().as_ref().map(|(_, opening)| (Arc::clone(&opening.account), opening.row.id, opening.row.conversation));
        // The places as last read, in the accounts' order now.
        let mut places: Vec<Option<Places>> = vec![None; self.opened.borrow().len()];
        for (was, place) in self.places.take().into_iter().enumerate() {
            if let Some(now) = to_new(was) {
                places[now] = Some(place);
            }
        }
        let places: Vec<Places> = places.into_iter().flatten().collect();
        self.places.replace(places.clone());
        let names: Vec<String> = self.opened.borrow().iter().map(|(account, _)| label(account)).collect();
        // Over the messages: the banner for the account that must sign in again, and the filter's accounts.
        if let Some(old) = content.banner.take() {
            content.toolbar.remove(&old);
        }
        if let Some(banner) = self.signed_out_banner(model, closed) {
            content.toolbar.add_top_bar(&banner);
            content.banner.replace(Some(banner));
        }
        content.filter.set_menu_model(Some(&self.filter_menu()));
        // The sidebar, then what follows its places: the readings of the closed account end.
        self.stop_following();
        let named: Vec<(String, Places)> = names.into_iter().zip(places).collect();
        sidebar.set_users(self.opened.borrow().iter().map(|(account, _)| account.user_id.clone()).collect());
        let chosen = sidebar.show_moved(&named, Some(moved));
        let current = chosen.clone().or_else(|| sidebar.current());
        self.selected.replace(current.clone());
        self.follow_places(sidebar);
        self.read_people();
        let stays = self.list.borrow().as_ref().is_some_and(|list| {
            let opened = self.opened.borrow();
            list.places().iter().all(|(account, _)| opened.iter().any(|(_, open)| Arc::ptr_eq(open, account)))
        });
        if stays && chosen.is_none() {
            return;
        }
        let searching = self.searching.borrow().clone();
        match (searching, current) {
            // Results for the accounts left, unless the place they were narrowed to is gone too.
            (Some(query), _) if !(self.narrow.get() && chosen.is_some()) => self.search(query),
            (_, Some(current)) => self.open_list(&current, false),
            _ => {}
        }
        if chosen.is_none()
            && let Some((account, id, conversation)) = shown_row
        {
            self.with_list(|list| {
                if let Some(at) = list.places().iter().position(|(listed, _)| Arc::ptr_eq(listed, &account)) {
                    list.select_when_listed((at, id, conversation));
                }
            });
        }
    }

    /// Forgets what the window holds of accounts no longer open (Proton signed them out): their changes to undo, their
    /// inline replies and composers, closed without saving (the draft is at Proton if it was saved), and the draft
    /// selected; one toast names each account.
    fn forget_closed(&self, open: &[(Account, Arc<OpenAccount>)]) {
        let live: Vec<Arc<OpenAccount>> = open.iter().map(|(_, open)| Arc::clone(open)).collect();
        let dropped = self.undos.borrow_mut().keep_open(&live);
        if dropped
            && let Some(toast) = self.undo_toast.take()
        {
            toast.dismiss();
        }
        let gone: Vec<Account> = self
            .opened
            .borrow()
            .iter()
            .filter(|(account, _)| !open.iter().any(|(now, _)| now.user_id == account.user_id))
            .map(|(account, _)| account.clone())
            .collect();
        if gone.is_empty() {
            return;
        }
        let drafted = self.draft.borrow().as_ref().is_some_and(|(_, account, _)| !live.iter().any(|open| Arc::ptr_eq(open, account)));
        if drafted {
            self.draft.replace(None);
            self.enable("open-draft", false);
        }
        for account in gone {
            let (closed, kept) = Composer::close_for(&account.user_id);
            self.toast(&signed_out_words(&label(&account), closed, kept));
        }
    }

    /// The accounts' places among the open accounts moved (`moved`: each one's place before, its place now): what
    /// the window keeps by place follows, the inline replies and the draft selected.
    fn reindex(&self, moved: &[Option<usize>]) {
        let to_new = |at: usize| moved.get(at).copied().flatten();
        self.replies.borrow_mut().retain_mut(|(key, reply)| {
            let Some(at) = to_new(key.0) else { return false };
            key.0 = at;
            reply.set_reply_key(*key);
            true
        });
        let kept = self.draft.borrow_mut().take().and_then(|(at, account, row)| to_new(at).map(|at| (at, account, row)));
        self.draft.replace(kept);
    }

    /// No account open: nothing the window held of one is left, and its commands are off.
    fn forget_accounts(&self) {
        self.opened.replace(Vec::new());
        self.places.replace(Vec::new());
        self.people.replace(Vec::new());
        self.draft.replace(None);
        self.leave_pane_draft();
        self.undos.replace(cera_core::triage::Undos::default());
        self.replies.replace(Vec::new());
        if let Some(toast) = self.undo_toast.take() {
            toast.dismiss();
        }
        self.sidebar.replace(None);
        self.selected.replace(None);
        self.searching.replace(None);
        self.opening.replace(None);
        self.kind.set(None);
        self.triage_follows(&[]);
        self.account_actions();
    }

    /// The commands that need an account are on while one is open.
    fn account_actions(&self) {
        for name in NEEDS_ACCOUNT {
            self.enable(name, true);
        }
    }

    /// Whether the window has shown what the core has, and with an account open (`application::when_open`): with one,
    /// not before its places are read and the first list is put ([`Self::placed`]).
    pub fn shown(&self) -> Option<bool> {
        self.model.borrow().as_ref()?;
        if self.opened.borrow().is_empty() {
            return Some(false);
        }
        self.placed.get().then_some(true)
    }

    /// The first reading of the places is shown (or could not be read): what waited for the window is done now.
    fn placed_now(&self) {
        if !self.placed.replace(true) {
            crate::application::ready(crate::application::Opens::Mail, true);
        }
    }

    /// Ends what followed the mail shown before.
    fn stop_following(&self) {
        self.shown.set(self.shown.get() + 1);
        for task in self.following.borrow_mut().drain(..) {
            task.abort();
        }
    }

    /// The places were read again: the count under the list's title follows the place's own (DESIGN.md, "The list",
    /// Header), read from the same store reading as the sidebar's, so it asks Proton nothing. A search shows its own
    /// words, which this leaves be.
    fn refresh_header(&self, sidebar: &Sidebar) {
        if self.searching.borrow().is_some() {
            return;
        }
        let Some(now) = sidebar.current() else { return };
        let Some(content) = self.content.borrow().clone() else { return };
        let mut held = self.selected.borrow_mut();
        let Some(selected) = held.as_mut().filter(|selected| selected.key == now.key && selected.unread != now.unread) else { return };
        selected.unread = now.unread;
        let saved = self.shapes.borrow().get(&selected.key);
        let only = saved.account.as_ref().and_then(|only| self.opened.borrow().iter().find(|(kept, _)| &kept.user_id == only).map(|(kept, _)| label(kept)));
        let shape_words = crate::finding::words(&saved, only.as_deref());
        content.title.set_subtitle(&cera_core::mail_window::list_subtitle(selected.subtitle.as_deref(), selected.kind, selected.unread, shape_words.as_deref()));
    }

    /// Shows each account's places in the sidebar, and again each time they or their counts change, a burst of changes
    /// read once.
    fn follow_places(&self, sidebar: Sidebar) {
        let (ring, rings) = async_channel::unbounded::<()>();
        let accounts: Vec<Arc<OpenAccount>> = self.opened.borrow().iter().map(|(_, open)| Arc::clone(open)).collect();
        for account in &accounts {
            let (account, ring) = (Arc::clone(account), ring.clone());
            let task = tasks::runtime().spawn(async move {
                let Ok(mut watch) = account.watch_places().await else { return };
                loop {
                    watch.next().await;
                    if ring.send(()).await.is_err() {
                        break;
                    }
                }
            });
            self.following.borrow_mut().push(task.abort_handle());
        }
        let _ = ring.try_send(());
        let names: Vec<String> = self.opened.borrow().iter().map(|(account, _)| label(account)).collect();
        sidebar.set_users(self.opened.borrow().iter().map(|(account, _)| account.user_id.clone()).collect());
        // The Favorites are a view kept on this computer, shared by every window: a change shows again from the places
        // as last read, asking the stores and Proton nothing. The listener ends with the reading it belongs to.
        {
            let (favoured, changes) = async_channel::unbounded::<()>();
            crate::favorites::watch(favoured);
            let (window, shown, sidebar, names) = (self.clone(), self.shown.get(), sidebar.clone(), names.clone());
            glib::spawn_future_local(async move {
                while changes.recv().await.is_ok() {
                    if window.shown.get() != shown {
                        break;
                    }
                    window.favorites_changed(&sidebar, &names);
                }
            });
        }
        let (window, shown) = (self.clone(), self.shown.get());
        glib::spawn_future_local(async move {
            let mut first = true;
            while rings.recv().await.is_ok() {
                // Changes in a burst make one reading: the rings that follow within a moment (fifty messages marked
                // read) are heard together, after the first reading, which waits for nothing.
                if !std::mem::take(&mut first) {
                    glib::timeout_future(PLACES_BURST).await;
                }
                while rings.try_recv().is_ok() {}
                let accounts = accounts.clone();
                let read = tasks::runtime().spawn(async move {
                    let mut all = Vec::new();
                    for account in &accounts {
                        all.push(account.places().await.map_err(|error| error.to_string())?);
                    }
                    Ok::<_, String>(all)
                });
                let Ok(read) = read.await else { break };
                if window.shown.get() != shown {
                    break;
                }
                match read {
                    Ok(places) => {
                        window.places.replace(places.clone());
                        let named: Vec<(String, cera_core::places::Places)> = names.iter().cloned().zip(places).collect();
                        let kept = window.restore_list(&sidebar);
                        if let Some(first) = sidebar.show(&named) {
                            window.open_list(&first, false);
                            window.restore_shown(kept);
                        }
                        window.keep_place();
                        window.refresh_header(&sidebar);
                        window.favorite_actions_follow();
                        window.placed_now();
                    }
                    Err(problem) => {
                        window.toast(&format!("The mailboxes could not be read: {problem}"));
                        window.placed_now();
                    }
                }
            }
        });
    }

    /// Opens a sidebar row's list in the pane beside it; when the person chose it, shows the pane on a narrow window.
    fn open_list(&self, selected: &Selected, chosen: bool) {
        let Some(content) = self.content.borrow().clone() else { return };
        let before = self.selected.replace(Some(selected.clone()));
        if let Some(sidebar) = &*self.sidebar.borrow() {
            sidebar.end_scope();
        }
        // Taken before the field is cleared: clearing it is heard at once, and comes back here.
        let was_searching = self.searching.borrow_mut().take();
        if was_searching.is_some() {
            content.field.clear();
        }
        content.scope_bar.set_visible(false);
        content.filter.set_sensitive(true);
        let saved = self.shapes.borrow().get(&selected.key);
        let opened = self.opened.borrow();
        // One account's mail alone, where the filter asks it of a merged mailbox.
        let shown: Vec<(usize, u64)> = selected
            .places
            .iter()
            .copied()
            .filter(|(account, _)| {
                saved.account.as_ref().is_none_or(|only| opened.get(*account).is_some_and(|(kept, _)| &kept.user_id == only))
            })
            .collect();
        let shown = if shown.is_empty() { selected.places.clone() } else { shown };
        // Rows name their account only where accounts mix: a merged place.
        let merged = shown.len() > 1;
        let mut places = Vec::new();
        let mut names = Vec::new();
        for &(account, place) in &shown {
            let Some((kept, open)) = opened.get(account) else { continue };
            places.push((Arc::clone(open), place));
            names.push(merged.then(|| label(kept)));
        }
        let only = saved
            .account
            .as_ref()
            .and_then(|only| opened.iter().find(|(kept, _)| &kept.user_id == only))
            .map(|(kept, _)| label(kept));
        drop(opened);
        self.kind.set(selected.kind);
        content.title.set_title(&selected.title);
        let shape_words = crate::finding::words(&saved, only.as_deref());
        content.title.set_subtitle(&cera_core::mail_window::list_subtitle(selected.subtitle.as_deref(), selected.kind, selected.unread, shape_words.as_deref()));
        content.page.set_title(&selected.title);
        self.show_shape(&saved);
        let window = self.clone();
        let accounts: Vec<(Arc<OpenAccount>, u64, Option<String>)> =
            places.iter().zip(&names).map(|((open, place), name)| (Arc::clone(open), *place, name.clone())).collect();
        let list = MessageList::new(self, places, names, selected.recipients, Source::Places(saved.shape), move |rows| {
            window.chosen(rows, &accounts)
        });
        // The same place made anew (a filter changed, the rows drawn again) keeps the conversation shown, if the new
        // list's first answer has its row (DESIGN.md, "The list").
        let keeps = was_searching.is_none() && before.is_some_and(|before| before.key == selected.key) && self.keep_reading(&list);
        self.put_list(&content, list, keeps);
        self.keep_place();
        if chosen {
            if let Some(overlay) = &*self.overlay.borrow()
                && overlay.is_collapsed()
            {
                overlay.set_show_sidebar(false);
            }
            if let Some(split) = &*self.split.borrow() {
                split.set_show_content(false);
            }
        }
    }

    /// Whether the conversation shown has shown its messages: opened again, it is the same reading.
    fn conversation_was_read(&self) -> bool {
        self.conversation.borrow().as_ref().is_some_and(|view| !view.messages().is_empty())
    }

    /// A row context menu click asks the next conversation opening not to mark itself read.
    pub fn skip_read_on_next_open(&self) {
        self.skip_read_on_open.set(true);
    }

    /// Takes the one-shot skip, so only that opening is affected.
    fn take_skip_read_on_open(&self) -> bool {
        self.skip_read_on_open.replace(false)
    }

    /// Shows a row's conversation (or message) in the pane beside the list, unless it shows already.
    fn open_conversation(&self, account: usize, opening: Opening) {
        let skip_read = self.take_skip_read_on_open();
        let key = (account, opening.row.id, opening.row.conversation);
        if *self.showing.borrow() == Some(key) {
            return;
        }
        let Some(reading) = self.reading.borrow().clone() else { return };
        self.leave_pane_draft();
        self.showing.replace(Some(key));
        let subject = if opening.row.subject.is_empty() { "(No Subject)".to_owned() } else { opening.row.subject.clone() };
        reading.title.set_title(&subject);
        reading.page.set_title(&subject);
        self.opening.replace(Some((account, opening.clone())));
        self.follow_person(account, &opening.row);
        let view = ConversationView::new(self, opening, skip_read);
        reading.toolbar.set_content(Some(view.widget()));
        if let Some((_, reply)) = self.replies.borrow().iter().find(|(known, _)| *known == key) {
            view.put_reply(reply.widget());
        }
        self.conversation.replace(Some(view));
        self.zoom_actions_follow();
        self.show_zoom_percentage();
        if let Some(split) = &*self.split.borrow() {
            split.set_show_content(true);
        }
        self.keep_place();
    }

    /// The conversation's pane with nothing in it.
    fn clear_reading(&self) {
        self.found_let_go();
        self.leave_pane_draft();
        self.showing.replace(None);
        self.opening.replace(None);
        self.conversation.replace(None);
        if let Some(pane) = &*self.person_pane.borrow() {
            pane.clear();
        }
        if let Some(reading) = &*self.reading.borrow() {
            reading.title.set_title("");
            reading.page.set_title("Message");
            reading.toolbar.set_content(Some(&crate::states::page("mail-read-symbolic", cera_core::reading::NONE_SELECTED, None)));
        }
        self.zoom_actions_follow();
        self.keep_place();
    }

    /// The sign-in for one more account, from the mail, with the way back to it.
    fn add_account(&self) {
        let Some(model) = self.model.borrow().clone() else { return };
        if model.open_accounts().is_empty() {
            return;
        }
        let page = sign_in::page(self, Rc::clone(&model), &[]);
        self.set_page(&page, Some(model));
    }

    /// The banner over the messages naming the accounts that must sign in again; none when every account is open.
    fn signed_out_banner(&self, model: &Rc<Model>, closed: &[(Account, String)]) -> Option<adw::Banner> {
        let names: Vec<String> = closed.iter().map(|(account, _)| shown_name(account)).collect();
        if names.is_empty() {
            return None;
        }
        let banner = adw::Banner::builder()
            .title(cera_core::sign_in_page::signed_out_notice(&names))
            .button_label(cera_core::sign_in_page::SIGN_IN)
            .revealed(true)
            .build();
        let (window, model, closed) = (self.clone(), Rc::clone(model), closed.to_vec());
        banner.connect_button_clicked(move |_| {
            let page = sign_in::page(&window, Rc::clone(&model), &closed);
            window.set_page(&page, Some(Rc::clone(&model)));
        });
        Some(banner)
    }

    /// Says why Cera could not start. The keyring's trouble (locked, no answer, the key missing or unreadable) is the
    /// person's to see through: said in plain words with Unlock, Try Again (which opens the core again) and, when it
    /// keeps failing, Remove Account (`keyring_page`).
    pub fn cannot_open(&self, problem: &str, again: impl Fn() + 'static) {
        if let Some(trouble) = cera_core::keyring::Trouble::in_text(problem) {
            crate::keyring_page::show(self, trouble, problem, Rc::new(again));
            return;
        }
        let page = crate::states::page("dialog-warning-symbolic", "Cera Could Not Start", Some(problem));
        self.set_page(&page, None);
    }

    /// The start's page, while the core opens.
    pub fn start_page(&self) {
        self.set_page(&crate::keyring_page::opening(), None);
    }

    /// A page of the start's own (the keyring's trouble), filling the window.
    pub fn show_start_page(&self, page: &impl IsA<gtk::Widget>) {
        self.set_page(page, None);
    }

    /// One page filling the window, under a header bar of its own; with a back button to the mail when `back` is
    /// given (a sign-in begun from the mail).
    fn set_page(&self, page: &impl IsA<gtk::Widget>, back: Option<Rc<Model>>) {
        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        if let Some(model) = back {
            let button = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Back").build();
            let window = self.clone();
            button.connect_clicked(move |_| window.show(Rc::clone(&model)));
            header.pack_start(&button);
        }
        header.pack_end(&signed_out_menu());
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(page));
        self.leave_pane_draft();
        self.stop_following();
        self.content.replace(None);
        self.reading.replace(None);
        self.conversation.replace(None);
        self.showing.replace(None);
        self.overlay.replace(None);
        self.split.replace(None);
        self.toasts.set_child(Some(&toolbar));
        self.zoom_actions_follow();
    }

    /// The filter's menu (DESIGN.md, "The list"): the core's sections (`cera_core::list_views::menu`), each choice
    /// bound to the window's action of its command.
    fn filter_menu(&self) -> gio::Menu {
        let menu = gio::Menu::new();
        let accounts: Vec<(String, String)> = self.opened.borrow().iter().map(|(account, _)| (account.user_id.clone(), label(account))).collect();
        // The checks are the window's stateful actions' (`show_shape`), so the menu is made from the default.
        for section in cera_core::list_views::menu(&Saved::default(), &accounts) {
            let part = gio::Menu::new();
            for choice in &section.items {
                let item = gio::MenuItem::new(Some(choice.words()), None);
                match (choice.command, &choice.to) {
                    ("filter-account", Some(to)) => item.set_action_and_target_value(Some("win.filter-account"), Some(&to.to_variant())),
                    (command, _) if command.starts_with("sort-") && command != "sort-reversed" => item.set_action_and_target_value(
                        Some("win.sort"),
                        Some(&command.trim_start_matches("sort-").to_variant()),
                    ),
                    (command, _) => item.set_action_and_target_value(Some(&format!("win.{command}")), None),
                }
                part.append_item(&item);
            }
            menu.append_section(section.heading, &part);
        }
        menu
    }

    fn set_split(&self, places: &Sidebar, banner: Option<adw::Banner>) {
        let menu = gio::Menu::new();
        let windows = gio::Menu::new();
        windows.append(Some("Calendar"), Some("app.calendar"));
        windows.append(Some("Contacts"), Some("app.contacts"));
        windows.append(Some("New Viewer Window"), Some("win.new-viewer-window"));
        menu.append_section(None, &windows);
        let writing = gio::Menu::new();
        writing.append(Some("New Message"), Some("win.new-message"));
        menu.append_section(None, &writing);
        let accounts = gio::Menu::new();
        accounts.append(Some("Add Account…"), Some("win.add-account"));
        menu.append_section(None, &accounts);
        let about = gio::Menu::new();
        about.append(Some("Refresh"), Some("app.refresh"));
        about.append(Some("Preferences…"), Some("app.preferences"));
        about.append(Some("Keyboard Shortcuts"), Some("win.show-shortcuts"));
        about.append(Some("About Cera"), Some("win.about"));
        about.append(Some("Quit Cera"), Some("app.quit"));
        menu.append_section(None, &about);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .primary(true)
            .tooltip_text("Main Menu")
            .build();
        // The pair of the search button and the places' toggle has two places: the start of this header, the window's top
        // left, and the start of the list's header while the places are hidden (DESIGN.md, "Search"); the main
        // menu's, the same at the ends.
        let slots = crate::search_toggle::Slots::new();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_start(&slots.sidebar);
        sidebar_header.pack_end(&slots.sidebar_end);
        sidebar_header.set_show_title(false);
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(places.widget()));
        // What Calendar holds next, at the sidebar's foot (DESIGN.md, "The sidebar"): from the store, no request.
        sidebar_toolbar.add_bottom_bar(crate::next_event::NextEvent::new().widget());

        let title = adw::WindowTitle::new("", "");
        let content_header = adw::HeaderBar::builder().title_widget(&title).build();
        // The places' toggle, always in sight, in the pair with the search button (`search_toggle.pair_with`).
        let show_places = gtk::ToggleButton::builder().icon_name("sidebar-show-symbolic").tooltip_text(crate::tooltips::mail("show-sidebar", "Show Mailboxes")).build();
        // What the window creates is the first thing of this header's own, after the pair.
        content_header.pack_start(&slots.next);
        let compose = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(crate::tooltips::mail("new-message", "New Message"))
            .action_name("win.new-message")
            .build();
        self.take_people(&compose);
        content_header.pack_start(&compose);
        let filter = gtk::MenuButton::builder()
            .icon_name("view-sort-descending-symbolic")
            .menu_model(&self.filter_menu())
            .tooltip_text(crate::tooltips::mail("filter", "Filter and Sort"))
            .build();
        content_header.pack_end(&slots.next_end);
        content_header.pack_end(&filter);
        let updating = Updating::new();
        // The search field, shown on demand over the list, its suggestions under it (DESIGN.md, "Search").
        let field = SearchField::new(Hooks {
            targets: Box::new({
                let this = self.clone();
                move || this.search_targets()
            }),
            search: Box::new({
                let this = self.clone();
                move |query| this.search(query)
            }),
            cleared: Box::new({
                let this = self.clone();
                move || this.end_search()
            }),
            leave: Box::new({
                let this = self.clone();
                move || {
                    this.with_list(MessageList::focus);
                }
            }),
            open: Box::new({
                let this = self.clone();
                move |target, row| this.open_found(target, row)
            }),
            toast: Box::new({
                let this = self.clone();
                move |text| this.toast(text)
            }),
        });
        // Over search results, where they come from, and the switch between every mailbox and the place shown.
        let scope = adw::ToggleGroup::builder().halign(gtk::Align::Center).build();
        scope.add(adw::Toggle::builder().name("all").label("All Mailboxes").tooltip(cera_core::finding::SCOPE_ALL_TIP).build());
        scope.add(adw::Toggle::builder().name("place").label("").build());
        scope.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(cera_core::finding::SCOPE_LABEL)]);
        {
            let this = self.clone();
            scope.connect_active_name_notify(move |scope| {
                if !this.scope_quiet.get() {
                    this.set_narrow(scope.active_name().as_deref() == Some("place"));
                }
            });
        }
        let scope_bar = gtk::Box::builder().margin_start(6).margin_end(6).margin_bottom(6).visible(false).build();
        scope.set_hexpand(true);
        scope_bar.append(&scope);
        // Touch selection's Cancel and bar of actions (`selecting.rs`), shown only while the mode is on.
        let cancel = gtk::Button::builder().label("Cancel").visible(false).build();
        {
            let this = self.clone();
            cancel.connect_clicked(move |_| this.leave_selecting());
        }
        content_header.pack_start(&cancel);
        let bar = gtk::Box::builder().homogeneous(true).visible(false).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        for (icon, command, title, action) in [
            ("cera-archive-symbolic", "archive", "Archive", "win.archive"),
            ("user-trash-symbolic", "trash", "Move to Trash", "win.trash"),
            ("mail-read-symbolic", "mark-read", "Mark as Read or Unread", "win.read"),
            ("folder-symbolic", "move-to", "Move to…", "win.move-to"),
        ] {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(crate::tooltips::mail(command, title)).action_name(action).build();
            button.add_css_class("flat");
            button.update_property(&[gtk::accessible::Property::Label(title)]);
            bar.append(&button);
        }
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_bottom_bar(&bar);
        content_toolbar.add_top_bar(&content_header);
        // The search button shows the field under the list's header; the field slides in over the list (DESIGN.md,
        // "Search").
        let search_toggle = SearchToggle::new(&crate::tooltips::mail("search-messages", "Search Mail"), field.widget(), slots);
        field.attach_toggle(search_toggle.clone());
        search_toggle.pair_with(&show_places);
        search_toggle.follow_menu(&menu_button, true);
        content_header.pack_end(updating.widget());
        crate::refresh::show_in(&updating);
        content_toolbar.add_top_bar(search_toggle.revealer());
        content_toolbar.add_top_bar(&scope_bar);
        if let Some(banner) = &banner {
            content_toolbar.add_top_bar(banner);
        }
        let notice = NoticeBanner::new(cera_core::states::Window::Mail);
        content_toolbar.add_top_bar(notice.widget());
        {
            let opened = Rc::clone(&self.opened);
            notice.follow(move || opened.borrow().iter().map(|(_, account)| Arc::clone(account)).collect());
            // An account's problem is named on its heading in the sidebar, beside its name (DESIGN.md, "States").
            let sidebar = places.clone();
            notice.each_account(move |each| {
                sidebar.set_problems(each.into_iter().map(|notice| notice.and_then(cera_core::states::Notice::problem).map(str::to_owned)).collect());
            });
        }
        content_toolbar.set_content(Some(&waiting("Loading…")));
        let content = adw::NavigationPage::builder().title("Mail").tag("messages").child(&content_toolbar).build();
        self.content.replace(Some(Content {
            toolbar: content_toolbar,
            title,
            page: content.clone(),
            field,
            search: search_toggle.clone(),
            filter,
            scope_bar,
            scope,
            banner: Rc::new(RefCell::new(banner)),
            notice,
            updating,
            cancel,
            bar,
        }));

        let reading_title = adw::WindowTitle::new("", "");
        let reading_header = adw::HeaderBar::builder().title_widget(&reading_title).build();
        // Reply first, with Reply All and Forward on its arrow (DESIGN.md, "The conversation", on GNOME); Reply All
        // first where Preferences make it the default reply.
        let reply = adw::SplitButton::new();
        show_default_reply(&reply, crate::settings::get().default_reply);
        reading_header.pack_start(&reply);
        // The conversation's commands (DESIGN.md, "The conversation", on GNOME): Archive and Trash, the rest in the
        // menu, as are Move to… and Label As…; Reply before them. Move to…, Label As… and Snooze… are buttons too while
        // the pane has room for them (`header_fit`), since the menu has them as well. The three groups of the settled
        // order (Reply; Archive, Trash; Move to, Label As, Snooze) are told apart as GNOME's apps tell groups apart in a
        // header bar: flat buttons close together, a wider gap between the groups, no linked boxes.
        let group = || gtk::Box::builder().spacing(GROUP_BUTTONS).margin_start(GROUP_GAP).build();
        let triage = group();
        let optional = group();
        for (icon, command, title, action, optional) in [
            ("cera-archive-symbolic", "archive", "Archive", "win.archive", None),
            ("user-trash-symbolic", "trash", "Move to Trash", "win.trash", None),
            ("folder-symbolic", "move-to", "Move to…", "win.move-to", Some(&optional)),
            ("cera-tag-symbolic", "label-as", "Label As…", "win.label-as", Some(&optional)),
            ("alarm-symbolic", "snooze", "Snooze…", "win.snooze", Some(&optional)),
        ] {
            let tip = crate::tooltips::mail(command, title);
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).action_name(action).build();
            button.add_css_class("flat");
            optional.unwrap_or(&triage).append(&button);
        }
        reading_header.pack_start(&triage);
        reading_header.pack_start(&optional);
        let reading_menu = gio::Menu::new();
        self.fill_triage_menu(&reading_menu, &[], false);
        // A popover menu keeps a custom child only until its model is next refilled, and the conversation's menu is
        // refilled with every selection; so the popover, with its zoom row, is made again each time the menu opens.
        let zoom_percentage: Rc<RefCell<Option<gtk::Button>>> = Rc::default();
        let reading_menu_button = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Message Menu").build();
        {
            let this = self.clone();
            let menu = reading_menu.clone();
            let slot = Rc::clone(&zoom_percentage);
            reading_menu_button.set_create_popup_func(move |button| {
                let (row, percentage) = this.zoom_row();
                let popover = gtk::PopoverMenu::from_model(Some(&menu));
                popover.add_child(&row, "message-zoom");
                slot.replace(Some(percentage));
                button.set_popover(Some(&popover));
            });
        }
        reading_header.pack_end(&reading_menu_button);
        // Next and Previous Message before the menu, so they read ↑ ↓ …; in a pane too narrow for them they leave the
        // bar (`header_fit`), as the menu has them too.
        let steps = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for (icon, command, title, action) in [
            ("go-up-symbolic", "previous-message", "Previous Message", "win.previous-message"),
            ("go-down-symbolic", "next-message", "Next Message", "win.next-message"),
        ] {
            let tip = crate::tooltips::mail(command, title);
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tip)
                .action_name(action)
                .css_classes(["flat"])
                .build();
            steps.append(&button);
        }
        reading_header.pack_end(&steps);
        let reading_toolbar = adw::ToolbarView::new();
        reading_toolbar.add_top_bar(&reading_header);
        // In a pane too narrow for the groups' gaps they close, the buttons keeping their order; narrower still, the
        // steps and the title go.
        let fitted = crate::header_fit::fit(&reading_header, &optional, &reading_toolbar, &[triage.clone(), optional.clone()], GROUP_GAP_LEAST_PANE, Some(&steps));
        let reading = adw::NavigationPage::builder().title("Message").tag("message").child(&fitted).build();
        self.reading.replace(Some(Reading {
            toolbar: reading_toolbar,
            header: reading_header.clone(),
            title: reading_title,
            page: reading.clone(),
            menu: reading_menu,
            reply,
            zoom_percentage,
        }));
        self.clear_reading();

        // The list's width is the person's, kept per window (`crate::divider`), not a fraction; the places are 200 to 260 wide.
        let split = adw::NavigationSplitView::builder().sidebar(&content).content(&reading).build();
        let framed = crate::divider::install(&split, cera_core::windows::Kind::Mail);
        // The person pane at the window's end, around the list and the conversation (closed until shown).
        let person = crate::person_pane::PersonPane::new();
        person.split().set_content(Some(&framed));
        {
            let this = self.clone();
            person.split().connect_show_sidebar_notify(move |split| {
                // Closed by a click outside it, or the like: the person's choice, kept.
                let pane = this.person_pane.borrow().clone();
                if pane.is_some_and(|pane| !pane.is_placing()) && this.person_pane_state().is_some() {
                    crate::window_state::keep_person_pane(split.shows_sidebar());
                    this.place_person_pane();
                }
            });
        }
        self.person_pane.replace(Some(Rc::clone(&person)));
        self.place_person_pane();
        let overlay = adw::OverlaySplitView::builder()
            .sidebar(&sidebar_toolbar)
            .content(person.split())
            .min_sidebar_width(200.0)
            .max_sidebar_width(260.0)
            .sidebar_width_fraction(0.22)
            .build();
        overlay.bind_property("show-sidebar", &show_places, "active").bidirectional().sync_create().build();
        // The pair of the search button and the toggle stays at the window's top left: in the places' header while they
        // are in sight (a folded window's overlay too), at the start of the list's header while they are hidden.
        {
            let sync = |overlay: &adw::OverlaySplitView, search: &SearchToggle| search.set_in_sidebar(overlay.shows_sidebar());
            sync(&overlay, &search_toggle);
            let search = search_toggle.clone();
            overlay.connect_collapsed_notify(move |overlay| sync(overlay, &search));
            let search = search_toggle.clone();
            overlay.connect_show_sidebar_notify(move |overlay| sync(overlay, &search));
        }
        self.overlay.replace(Some(overlay.clone()));
        self.keep_sidebar_of(&overlay);
        // Back to the list on a narrow window lets the row go: tapping the same row again opens it again, as a selected
        // row tapped once more would not.
        {
            let this = self.clone();
            split.connect_show_content_notify(move |split| {
                if split.is_collapsed() && !split.shows_content() {
                    this.showing.replace(None);
                    if let Some(list) = &*this.list.borrow() {
                        list.unselect();
                    }
                }
            });
        }
        self.split.replace(Some(split));
        self.fold(self.folded.get());
        self.place_sidebar_as_kept();
        self.toasts.set_child(Some(&overlay));
        self.set_areas(places);
    }
}

/// The window's action for the core's command `name` (`cera_core::commands`), which the command's key and menu items
/// use: a pair that turns around (Star and Unstar, Mark as Read and Unread) shares the keys' toggle. Go To runs each of
/// those in its own direction ([`triage::set_mark`]) before it comes here.
use cera_core::mail_window::action_of;

/// Whom people dropped on New Message are: the contacts of Cera's own drag (`dragged`) and their account when they are
/// all of one, else the addresses in `text`; each address once. Contacts with no address give no one.
fn people_dropped(text: &str, dragged: Option<crate::contacts::Dragged>) -> (Option<String>, Vec<String>) {
    let (user_id, found) = match dragged {
        Some(dragged) => (dragged.user_id, dragged.people.into_iter().map(|(_, address)| address).collect()),
        None => (None, cera_core::recipients::addresses(text).0.into_iter().map(|address| address.email).collect::<Vec<_>>()),
    };
    let mut to: Vec<String> = Vec::new();
    for address in found {
        let address = address.trim().to_owned();
        if !address.is_empty() && !to.iter().any(|known| known.eq_ignore_ascii_case(&address)) {
            to.push(address);
        }
    }
    (user_id, to)
}

/// GNOME's keys of the Mail window, from the core's table of commands (`cera_core::commands`) for the keyboard's layout,
/// so a key and its command never drift apart (`crate::keys` binds them again when the layout changes).
pub fn bind_keys(app: &adw::Application) {
    let mut keys: Vec<(String, Vec<&'static str>)> = Vec::new();
    for definition in COMMANDS {
        let action = full_action(definition.name);
        match keys.iter_mut().find(|(known, _)| *known == action) {
            Some((_, known)) => {
                for key in definition.linux_keys() {
                    if !known.contains(key) {
                        known.push(key);
                    }
                }
            }
            None => keys.push((action, definition.linux_keys().to_vec())),
        }
    }
    for (action, accels) in keys.into_iter().filter(|(_, accels)| !accels.is_empty()) {
        app.set_accels_for_action(&action, &accels);
    }
}

/// The action, with its group, for a command of the core's table: the window's, or the app's for the windows.
fn full_action(name: &str) -> String {
    let action = action_of(name);
    if action.contains('.') { action.to_owned() } else { format!("win.{action}") }
}

/// The conversation's Reply button as Preferences' Default Reply says: that reply on the button, the other and
/// Forward on its arrow. The keys stay as they are (`docs/shortcuts.md`).
fn show_default_reply(button: &adw::SplitButton, default: cera_core::preferences::DefaultReply) {
    use cera_core::preferences::DefaultReply;
    let answers = gio::Menu::new();
    match default {
        DefaultReply::Reply => {
            button.set_icon_name("mail-reply-sender-symbolic");
            let tip = crate::tooltips::mail("reply", "Reply");
            button.set_tooltip_text(Some(&tip));
            button.set_dropdown_tooltip("Reply All, Forward, Forward as Attachment");
            button.set_action_name(Some("win.reply"));
            answers.append(Some("Reply All"), Some("win.reply-all"));
        }
        DefaultReply::ReplyAll => {
            button.set_icon_name("mail-reply-all-symbolic");
            let tip = crate::tooltips::mail("reply-all", "Reply All");
            button.set_tooltip_text(Some(&tip));
            button.set_dropdown_tooltip("Reply, Forward, Forward as Attachment");
            button.set_action_name(Some("win.reply-all"));
            answers.append(Some("Reply"), Some("win.reply"));
        }
    }
    answers.append(Some("Forward"), Some("win.forward"));
    answers.append(Some("Forward as Attachment"), Some("win.forward-as-attachment"));
    button.set_menu_model(Some(&answers));
}

/// The main menu of a page shown with no mail (the sign-in page, and the pages of adding an account), at the end of its
/// header as GNOME's HIG has the primary menu: only what works without an account, Keyboard Shortcuts, About Cera (with
/// the non-affiliation notice) and Quit Cera. The rest of the mail window's menu needs accounts.
fn signed_out_menu() -> gtk::MenuButton {
    let menu = gio::Menu::new();
    let help = gio::Menu::new();
    help.append(Some("Keyboard Shortcuts"), Some("win.show-shortcuts"));
    help.append(Some("About Cera"), Some("win.about"));
    menu.append_section(None, &help);
    let quit = gio::Menu::new();
    quit.append(Some("Quit Cera"), Some("app.quit"));
    menu.append_section(None, &quit);
    gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).primary(true).tooltip_text("Main Menu").build()
}

/// About Cera, with the non-affiliation notice (DESIGN.md, principle 10).
pub fn about(window: &adw::ApplicationWindow) {
    let dialog = adw::AboutDialog::builder()
        .application_name("Cera")
        .developer_name("Jakob Hviid")
        .version(cera_core::product::version_line())
        .comments(cera_core::NOTICE)
        .license_type(gtk::License::Agpl30Only)
        .build();
    crate::icons::show_in_about(&dialog);
    dialog.present(Some(window));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// New Message takes Cera's contacts by their addresses and account, and other text by the addresses in it; text
    /// with none, or contacts with no address, give no one, so the drop is refused.
    #[test]
    fn people_dropped_on_new_message_are_their_addresses() {
        let dragged = crate::contacts::Dragged {
            user_id: Some("u".to_owned()),
            keys: vec!["u/1".to_owned(), "u/2".to_owned()],
            people: vec![("Anna Berg".to_owned(), "anna@example.com".to_owned()), ("Anna".to_owned(), "ANNA@example.com".to_owned()), ("Bob".to_owned(), "bob@example.com".to_owned())],
        };
        assert_eq!(people_dropped("ignored", Some(dragged)), (Some("u".to_owned()), ids(&["anna@example.com", "bob@example.com"])));
        let nobody = crate::contacts::Dragged { user_id: None, keys: vec!["u/1".to_owned()], people: Vec::new() };
        assert_eq!(people_dropped("Anna <anna@example.com>", Some(nobody)), (None, Vec::new()));
        assert_eq!(people_dropped("Anna Berg <anna@example.com>\nbob@example.com", None), (None, ids(&["anna@example.com", "bob@example.com"])));
        assert_eq!(people_dropped("Budget for 2027", None), (None, Vec::new()));
    }

    /// An account closing moves the ones after it up, and says which went: what the window keeps by place follows.
    #[test]
    fn accounts_move_by_user_id() {
        let before = ids(&["a", "b", "c"]);
        assert_eq!(moved(&before, &ids(&["a", "b", "c"])), [Some(0), Some(1), Some(2)]);
        assert_eq!(moved(&before, &ids(&["a", "c"])), [Some(0), None, Some(1)]);
        assert_eq!(moved(&before, &ids(&["c"])), [None, None, Some(0)]);
        assert_eq!(moved(&before, &[]), [None, None, None]);
        assert_eq!(moved(&[], &ids(&["a"])), [] as [Option<usize>; 0]);
    }

    #[test]
    fn the_toast_for_an_account_signed_out_says_what_closed() {
        assert_eq!(signed_out_words("Jane", 0, 0), "Jane was signed out");
        assert_eq!(signed_out_words("Jane", 1, 1), "Jane was signed out; its message was closed, and the draft is in Drafts");
        assert_eq!(signed_out_words("Jane", 1, 0), "Jane was signed out; its message was closed");
        assert_eq!(signed_out_words("Jane", 2, 2), "Jane was signed out; its 2 messages were closed, and their drafts are in Drafts");
        assert_eq!(signed_out_words("Jane", 3, 2), "Jane was signed out; its 3 messages were closed, and 2 drafts are in Drafts");
        assert_eq!(signed_out_words("Jane", 2, 0), "Jane was signed out; its 2 messages were closed");
    }

    /// The folders hidden by the person stay hidden when the window is made again (a split built anew, the window wide
    /// again after a fold), and what the window does with them itself is never kept.
    #[test]
    fn the_folders_hidden_by_the_person_stay_hidden() {
        crate::gtk_test::run("the_folders_hidden_by_the_person_stay_hidden", || {
            use cera_core::windows::Kind;
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.mail.sidebar").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = MailWindow::new(&app);
            let overlay = adw::OverlaySplitView::builder().build();
            window.overlay.replace(Some(overlay.clone()));
            window.keep_sidebar_of(&overlay);
            crate::window_state::keep_sidebar(Kind::Mail, true);
            window.place_sidebar_as_kept();
            assert!(overlay.shows_sidebar(), "shown until hidden");
            assert!(commands::definition("hide-sidebar").is_some_and(|definition| (definition.applies)(&window.command_context(&[]))));

            // The person hides them: F9 is this action.
            gio::prelude::ActionGroupExt::activate_action(&window.window, "sidebar", None);
            assert!(!overlay.shows_sidebar());
            assert!(!crate::window_state::get().layout(Kind::Mail).sidebar_or(true), "kept");
            assert!(commands::definition("show-sidebar").is_some_and(|definition| (definition.applies)(&window.command_context(&[]))), "Go To offers Show Sidebar");
            // A split made anew, or the window made wide again: still hidden.
            let anew = adw::OverlaySplitView::builder().build();
            window.overlay.replace(Some(anew.clone()));
            window.keep_sidebar_of(&anew);
            window.place_sidebar_as_kept();
            assert!(!anew.shows_sidebar(), "hidden stays hidden");
            // Folded, the places go and nothing is kept; unfolded they are as the person left them.
            anew.set_collapsed(true);
            assert!(!anew.shows_sidebar());
            assert!(!crate::window_state::get().layout(Kind::Mail).sidebar_or(true));
            anew.set_collapsed(false);
            assert!(!anew.shows_sidebar());
            gio::prelude::ActionGroupExt::activate_action(&window.window, "sidebar", None);
            assert!(anew.shows_sidebar() && crate::window_state::get().layout(Kind::Mail).sidebar_or(true), "shown again by the person");
            anew.set_collapsed(true);
            anew.set_collapsed(false);
            assert!(anew.shows_sidebar(), "a fold does not lose what the person chose");
            assert!(crate::window_state::get().layout(Kind::Contacts).sidebar_or(true), "Contacts' layout is its own");
        });
    }

    /// The person pane is closed until the person shows it (Ctrl+Alt+I is this action, Go To offers the one that applies),
    /// kept as they leave it; a window under 1400sp has none and keeps nothing it does itself.
    #[test]
    fn the_person_pane_opens_by_the_key_and_has_no_place_in_a_narrow_window() {
        crate::gtk_test::run("the_person_pane_opens_by_the_key_and_has_no_place_in_a_narrow_window", || {
            use cera_core::windows::Kind;
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.mail.person").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = MailWindow::new(&app);
            let applies = |name: &str| commands::definition(name).is_some_and(|definition| (definition.applies)(&window.command_context(&[])));
            assert!(!applies("show-person-pane"), "no pane built: no place");
            let pane = crate::person_pane::PersonPane::new();
            window.person_pane.replace(Some(Rc::clone(&pane)));
            crate::window_state::keep_person_pane(false);
            window.place_person_pane();
            assert!(!pane.is_shown(), "closed until shown");
            assert!(applies("show-person-pane") && !applies("hide-person-pane"));

            gio::prelude::ActionGroupExt::activate_action(&window.window, "person-pane", None);
            assert!(pane.is_shown());
            assert!(crate::window_state::get().pane_of(Kind::Mail), "kept");
            assert!(applies("hide-person-pane") && !applies("show-person-pane"));

            // Under 1400sp it has no place: closed, nothing kept, no command, the key does nothing.
            window.fold(Folded { narrow: true, ..Folded::default() });
            assert!(!pane.is_shown());
            assert!(crate::window_state::get().pane_of(Kind::Mail), "the window's doing is not kept");
            assert!(!applies("show-person-pane") && !applies("hide-person-pane"));
            gio::prelude::ActionGroupExt::activate_action(&window.window, "person-pane", None);
            assert!(!pane.is_shown());
            // Wide again: as the person left it.
            window.fold(Folded::default());
            assert!(pane.is_shown());
            gio::prelude::ActionGroupExt::activate_action(&window.window, "person-pane", None);
            assert!(!pane.is_shown() && !crate::window_state::get().pane_of(Kind::Mail), "hidden by the person, kept");
        });
    }

    /// While results show, the sidebar's highlight is the scope and a click on a place narrows the search to it
    /// (DESIGN.md, "Search"): none highlighted for All Mailboxes; the switch's second button names the place last
    /// chosen; Escape or the field's clear button leaves the person in that place.
    #[test]
    fn the_sidebar_shows_and_sets_the_searchs_scope() {
        crate::gtk_test::run("the_sidebar_shows_and_sets_the_searchs_scope", || {
            use cera_core::places::{Place, Places};
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.mail.scope").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = MailWindow::new(&app);
            let place = |id: u64, kind: Kind, name: &str| Place { id, name: name.into(), kind, color: None, count: 0, children: Vec::new() };
            let places = Places {
                system: vec![place(1, Kind::Inbox, "Inbox"), place(2, Kind::Sent, "Sent")],
                folders: vec![place(3, Kind::Folder, "Receipts")],
                ..Places::default()
            };
            let routed = window.clone();
            let sidebar = Sidebar::new(move |selected| routed.chosen_place(selected), |_, _| {});
            window.set_split(&sidebar, None);
            window.sidebar.replace(Some(sidebar.clone()));
            let first = sidebar.show(&[("Jane".to_owned(), places)]).expect("the Inbox");
            window.selected.replace(Some(first));
            let content = window.content.borrow().clone().expect("the list");
            let highlighted = || sidebar.highlighted();
            let second = || content.scope.toggle_by_name("place").and_then(|toggle| toggle.label()).map(|label| label.to_string());

            // Results for every mailbox: nothing is highlighted, and the switch's second button names the place.
            window.search(Query::new("budget"));
            assert!(window.searching.borrow().is_some());
            assert_eq!(highlighted(), None, "All Mailboxes: no place is highlighted");
            assert_eq!(second().as_deref(), Some("Inbox"), "the merged Inbox is named plainly");
            assert_eq!(content.scope.active_name().as_deref(), Some("all"));

            // A click on a place narrows the search to it, the query kept.
            sidebar.choose("place/0/3");
            assert_eq!(highlighted().as_deref(), Some("place/0/3"), "the place searched is highlighted");
            assert_eq!(second().as_deref(), Some("Receipts"));
            assert_eq!(content.scope.active_name().as_deref(), Some("place"));
            assert!(content.title.subtitle().contains("in Receipts"), "the subtitle follows the scope: {}", content.title.subtitle());
            assert_eq!(window.searching.borrow().as_ref().map(|query| query.describe()), Some(Query::new("budget").describe()), "the query is kept");

            // All Mailboxes again: nothing highlighted, the second button still names the last place.
            content.scope.set_active_name(Some("all"));
            assert_eq!(highlighted(), None);
            assert_eq!(second().as_deref(), Some("Receipts"));
            assert!(content.title.subtitle().contains("in All Mailboxes"));

            // The Inbox clicked while every mailbox is searched narrows to it at once, though it was shown before.
            sidebar.choose("all/Inbox");
            assert_eq!(highlighted().as_deref(), Some("all/Inbox"));
            assert_eq!(second().as_deref(), Some("Inbox"));

            // The field's clear button (Escape): the person is in the place chosen last, highlighted.
            sidebar.choose("place/0/3");
            window.search(Query::new(""));
            assert!(window.searching.borrow().is_none(), "the search ended");
            assert_eq!(window.selected.borrow().as_ref().map(|selected| selected.key.clone()).as_deref(), Some("place/0/3"));
            assert_eq!(highlighted().as_deref(), Some("place/0/3"), "the last place chosen is highlighted again");
        });
    }

    /// The search button and the places' toggle, a pair, are at the window's top left: in the places' header while they
    /// show, at the start of the list's header while they are hidden; and the field it shows is hidden at the start.
    #[test]
    fn the_search_button_stays_at_the_top_left_with_or_without_the_places() {
        crate::gtk_test::run("the_search_button_stays_at_the_top_left_with_or_without_the_places", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.mail.search").build();
            let _ = app.register(gio::Cancellable::NONE);
            let window = MailWindow::new(&app);
            window.set_split(&Sidebar::new(|_| {}, |_, _| {}), None);
            let overlay = window.overlay.borrow().clone().expect("the overlay");
            let content = window.content.borrow().clone().expect("the list");
            overlay.set_collapsed(false);
            overlay.set_show_sidebar(true);
            assert!(content.search.in_sidebar() && content.search.menu_in_sidebar(), "with the places in sight: the start of their header, the menu at its end");
            assert!(content.search.pair_leads(true), "search, then the places' toggle, first in the places' header");
            overlay.set_show_sidebar(false);
            assert!(!content.search.in_sidebar(), "the places hidden (F9): the pair at the start of the list's header");
            assert!(!content.search.menu_in_sidebar(), "and the menu at the end of the list's header");
            assert!(content.search.pair_leads(true), "the same pair, the toggle in sight, first in the list's header");
            assert!(content.search.after_pair_tooltip().is_some_and(|tip| tip.starts_with("New Message")), "New Message is the next thing, the list header's own first");
            overlay.set_collapsed(true);
            overlay.set_show_sidebar(true);
            assert!(content.search.in_sidebar() && content.search.menu_in_sidebar() && content.search.pair_leads(true), "folded with the places over the list: the pair and the menu in their header, the same corner");
            overlay.set_show_sidebar(false);
            assert!(!content.search.in_sidebar() && !content.search.menu_in_sidebar(), "folded, the places away: both in the list's header");
            assert!(content.search.pair_leads(true), "folded: the toggle is in sight, to bring the places over the list");
            overlay.set_collapsed(false);
            overlay.set_show_sidebar(true);
            assert!(content.search.in_sidebar() && content.search.menu_in_sidebar());
            assert!(content.search.button().tooltip_text().is_some_and(|tip| tip.starts_with("Search Mail (")));
            let shown = content.search.revealer().reveals_child();
            assert!(!shown, "the field is hidden at the start");
        });
    }

    /// Runs the main loop for `time`.
    fn spin(time: std::time::Duration) {
        let until = std::time::Instant::now() + time;
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// A page that the store answers at once never shows its spinner (F4); one that is not answered after a moment does.
    #[test]
    fn the_spinner_comes_only_when_nothing_has_answered_after_a_moment() {
        crate::gtk_test::run("the_spinner_comes_only_when_nothing_has_answered_after_a_moment", || {
            let page = |answered: bool| {
                let stack = gtk::Stack::new();
                stack.add_named(&waiting("Loading…"), Some("loading"));
                stack.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("list"));
                stack.set_visible_child_name("list");
                let answered = Rc::new(Cell::new(answered));
                spinner_unless_answered(&stack, &answered);
                (stack, answered)
            };
            let (quick, quick_answered) = page(false);
            let (slow, _) = page(false);
            spin(SPINNER_AFTER / 2);
            assert_eq!(quick.visible_child_name().as_deref(), Some("list"), "no spinner within the moment");
            quick_answered.set(true);
            spin(SPINNER_AFTER);
            assert_eq!(quick.visible_child_name().as_deref(), Some("list"), "answered: never the spinner");
            assert_eq!(slow.visible_child_name().as_deref(), Some("loading"), "not answered: the spinner");
        });
    }
}
