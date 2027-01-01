//! Drag and drop in Mail on GNOME (`docs/design/drag-and-drop.md`, sections 1 to 3 and 8): the helpers every drag
//! uses and Mail's drops. What a drop means, its words and its refusals are the core's (`cera_core::drag`); this
//! draws them.
//!
//! - **What a drag carries** within Cera is a reference, never content: Cera's own type (`application/x-cera-items`)
//!   naming the drag held here, the rows' accounts and IDs ([`Dragging`]). Moving 200 messages decrypts nothing. Out to
//!   other apps a message is an `.eml`, written only when the receiving app asks (`crate::attachments::Staged`).
//! - **Modifiers** are read at the drop ([`modifier`]): Ctrl copies, Shift moves, Alt or the middle button asks
//!   (Mutter's Ask), as Files and the compositors have them.
//! - **The drag's icon** ([`Icon`]) is a small card: the first row's subject, a badge with the count where there are
//!   more, and a second line saying what the drop under the pointer does, or why it is refused, since GTK draws no
//!   refusal cursor.
//! - **Spring-loading** ([`spring`]): a closed folder or section opens after a second's hover.
//! - **Announced** ([`announce`]): a drop says in words what it did, as its toast does, for a screen reader.
//! - **Files from other apps** ([`take_files`], [`Hint`]) on Calendar and Contacts: judged by their names as they hover
//!   (the core's words), a refusal said in a toast kept up while they hover, never a dialog.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::drag::{Answer, Does, Dragged, DraggedPlace, Drop, Modifier, Onto, Position, Reorder, answer, done_words, icon_words, reorder};
use cera_core::places::Kind;
use cera_core::views::feed::FeedRow;
use gtk::{gdk, gio, glib};

use crate::mail_window::MailWindow;
use crate::message_list::RowKey;
use crate::sidebar::Selected;
use crate::tasks;
use crate::triage::{self, Dest, Group, Selection, To};

/// Cera's own type for a drag within the app: its bytes name nothing; what is dragged is held in [`DRAGGING`].
pub const MIME: &str = "application/x-cera-items";

/// How long a drag hovers over a closed folder or section before it opens (DESIGN.md, "The sidebar").
pub const SPRING: Duration = Duration::from_secs(1);

/// Rows of the list being dragged.
#[derive(Clone)]
pub struct Rows {
    pub selection: Selection,
    pub dragged: Dragged,
    /// Each row as listed, for the composer's `.eml`s: its account, its ID, whether it is a conversation.
    pub rows: Vec<(Arc<OpenAccount>, u64, bool)>,
    /// The rows themselves, for the commands that act on rows (Star).
    pub feed: Vec<FeedRow>,
}

/// What is being dragged, while a drag from Cera is on.
#[derive(Clone)]
pub enum What {
    Rows(Rows),
    /// A folder or label, with the key Favorites know its place by (`cera_core::favorites`): dropped on the sidebar's
    /// folders and labels it nests or reorders at Proton; dropped in Favorites it is pinned.
    Place(DraggedPlace, Option<String>),
    /// Any other place, or a Favorite: its only drop is in Favorites.
    Pin(Pin),
    /// Contacts dragged out of Contacts' list (`crate::contacts::dragged` names them): held for the drag's icon.
    Cards,
    /// An event dragged out of Calendar's window: what a composer takes from it.
    Event(Event),
}

/// A place dragged to be pinned to Favorites, or a Favorite dragged to be put elsewhere among them.
#[derive(Clone)]
pub struct Pin {
    /// The place's key as every window names it (`cera_core::favorites`).
    pub key: String,
    /// What the drag's card and its words call it.
    pub name: String,
    /// It is a Favorite's own row already.
    pub favorite: bool,
}

/// An event dragged out of the Calendar window, for a composer to take: its details as text, and its `.ics` once read.
#[derive(Clone)]
pub struct Event {
    pub title: String,
    /// "Design review, Friday 2 January 14:00 to 15:00, Room 4".
    pub words: String,
    /// The event's iCalendar text, read from the store as the drag began.
    pub ics: Rc<RefCell<Option<String>>>,
}

/// The drag on, from Cera: what it carries, its icon, and whether it began with the middle button (which asks).
pub struct Dragging {
    pub what: What,
    pub icon: Option<Icon>,
    pub asks: bool,
}

thread_local! {
    static DRAGGING: RefCell<Option<Dragging>> = const { RefCell::new(None) };
}

/// Starts holding what a drag from Cera carries.
pub fn hold(what: What) {
    DRAGGING.with(|dragging| dragging.replace(Some(Dragging { what, icon: None, asks: false })));
}

/// Marks the drag on as begun with `button`: the middle one asks what the drop should do, as Alt does. Read here, since
/// the drop is Cera's own and the compositor's choice of action for it differs between desktops.
pub fn begun_with(button: u32) {
    DRAGGING.with(|dragging| {
        if let Some(dragging) = dragging.borrow_mut().as_mut() {
            dragging.asks = button == gdk::BUTTON_MIDDLE;
        }
    });
}

fn asks() -> bool {
    DRAGGING.with(|dragging| dragging.borrow().as_ref().is_some_and(|dragging| dragging.asks))
}

/// Ends it, at the drag's end.
pub fn release() {
    DRAGGING.with(|dragging| dragging.take());
}

/// What the drag on carries, if it is Cera's.
pub fn current() -> Option<What> {
    DRAGGING.with(|dragging| dragging.borrow().as_ref().map(|dragging| dragging.what.clone()))
}

fn set_icon(icon: Icon) {
    DRAGGING.with(|dragging| {
        if let Some(dragging) = dragging.borrow_mut().as_mut() {
            dragging.icon = Some(icon);
        }
    });
}

/// Says on the drag icon's second line what the drop under the pointer does, or why it is refused; nothing clears it.
pub fn say(words: Option<&str>, refused: bool) {
    DRAGGING.with(|dragging| {
        if let Some(icon) = dragging.borrow().as_ref().and_then(|dragging| dragging.icon.as_ref()) {
            icon.say(words, refused);
        }
    });
}

/// The content a drag from Cera gives: Cera's own type first, then what other apps take (`also`).
pub fn provider(also: Option<gdk::ContentProvider>) -> gdk::ContentProvider {
    let own = gdk::ContentProvider::for_bytes(MIME, &glib::Bytes::from_static(b"cera"));
    match also {
        Some(also) => gdk::ContentProvider::new_union(&[own, also]),
        None => own,
    }
}

/// A drop target for Cera's own drags only.
pub fn target() -> gtk::DropTargetAsync {
    gtk::DropTargetAsync::new(Some(gdk::ContentFormats::new(&[MIME])), gdk::DragAction::MOVE | gdk::DragAction::COPY | gdk::DragAction::ASK)
}

/// `action` as the drag can take it: a drag begun with the middle button offers only Ask, so a target that would move
/// or copy answers Ask, and the drop asks.
pub fn offered(drop: &gdk::Drop, action: gdk::DragAction) -> gdk::DragAction {
    let offers = drop.actions();
    if action.is_empty() || offers.contains(action) {
        action
    } else if offers.contains(gdk::DragAction::ASK) {
        gdk::DragAction::ASK
    } else {
        gdk::DragAction::empty()
    }
}

/// Whether `drop` is a drag from Cera with something held.
pub fn is_ours(drop: &gdk::Drop) -> bool {
    drop.formats().contain_mime_type(MIME) && current().is_some()
}

/// The modifier held, read from the event and the keyboard (a drop may come without its modifiers) and from the
/// compositor's choice: Mutter's Ask (Alt, or the middle button) leaves Ask alone in the drop's actions.
pub fn modifier(controller: &impl IsA<gtk::EventController>, drop: Option<&gdk::Drop>) -> Modifier {
    let controller = controller.upcast_ref::<gtk::EventController>();
    let from_event = controller.current_event_state();
    let from_keyboard = controller
        .widget()
        .and_then(|widget| widget.display().default_seat())
        .and_then(|seat| seat.keyboard())
        .map(|keyboard| keyboard.modifier_state())
        .unwrap_or_else(gdk::ModifierType::empty);
    let held = from_event | from_keyboard;
    let asked = asks() || drop.is_some_and(|drop| drop.actions() == gdk::DragAction::ASK);
    if asked || held.contains(gdk::ModifierType::ALT_MASK) || held.contains(gdk::ModifierType::BUTTON2_MASK) {
        Modifier::Ask
    } else if held.contains(gdk::ModifierType::CONTROL_MASK) {
        Modifier::Copy
    } else if held.contains(gdk::ModifierType::SHIFT_MASK) {
        Modifier::Move
    } else {
        Modifier::Plain
    }
}

/// The action a target answers with: none for a refusal (no highlight, the drop slides back), a copy for a label or a
/// star (the rows stay where they are), else a move.
pub fn action_of(answer: &Answer) -> gdk::DragAction {
    match answer {
        Answer::Refused(_) => gdk::DragAction::empty(),
        Answer::Ask(_) => gdk::DragAction::MOVE,
        Answer::Drop(drop) => match drop.does {
            Does::Move { .. } => gdk::DragAction::MOVE,
            Does::Label { .. } | Does::Star => gdk::DragAction::COPY,
        },
    }
}

/// The drag's icon: a small card with the first item's name, the count on a badge, and the line under it.
#[derive(Clone)]
pub struct Icon {
    line: gtk::Label,
}

impl Icon {
    /// Puts the card on `drag`: `title` on its first line and `badge` (the count) at its end when more than one.
    pub fn show(drag: &gdk::Drag, title: &str, badge: Option<&str>) -> Self {
        let name = gtk::Label::builder().label(title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(32).build();
        name.add_css_class("heading");
        let top = gtk::Box::builder().spacing(8).build();
        top.append(&name);
        if let Some(badge) = badge {
            let count = gtk::Label::new(Some(badge));
            count.add_css_class("cera-drag-count");
            count.add_css_class("numeric");
            top.append(&count);
        }
        let line = gtk::Label::builder().xalign(0.0).visible(false).wrap(true).max_width_chars(36).build();
        line.add_css_class("caption");
        let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
        card.add_css_class("cera-drag-card");
        card.append(&top);
        card.append(&line);
        gtk::DragIcon::for_drag(drag).set_child(Some(&card));
        let icon = Icon { line };
        set_icon(icon.clone());
        icon
    }

    fn say(&self, words: Option<&str>, refused: bool) {
        match words {
            Some(words) => {
                self.line.set_label(words);
                self.line.set_visible(true);
            }
            None => self.line.set_visible(false),
        }
        if refused {
            self.line.add_css_class("error");
            self.line.remove_css_class("dimmed");
        } else {
            self.line.remove_css_class("error");
            self.line.add_css_class("dimmed");
        }
    }
}

/// Opens what `open` opens once a drag has hovered over `widget` for [`SPRING`]; leaving first, or dropping, opens
/// nothing. `can` says whether there is anything to open (a closed folder or section).
pub fn spring(widget: &impl IsA<gtk::Widget>, can: impl Fn() -> bool + 'static, open: impl Fn() + 'static) {
    spring_at(widget, move |_, _| can().then_some(()), move |()| open());
}

/// [`spring`] for a widget with several places to spring to (Calendar's view control): `at` names the place under the
/// pointer, if any, and `open` goes there once the drag has stayed over the same place for [`SPRING`]; moving to another
/// place starts the wait again.
pub fn spring_at<K: Copy + PartialEq + 'static>(widget: &impl IsA<gtk::Widget>, at: impl Fn(f64, f64) -> Option<K> + 'static, open: impl Fn(K) + 'static) {
    let motion = gtk::DropControllerMotion::new();
    let timer: Rc<RefCell<Option<(K, glib::SourceId)>>> = Rc::default();
    let (at, open) = (Rc::new(at), Rc::new(open));
    let wait = {
        let (timer, at, open) = (Rc::clone(&timer), Rc::clone(&at), Rc::clone(&open));
        Rc::new(move |x: f64, y: f64| {
            let place = at(x, y);
            if timer.borrow().as_ref().map(|(held, _)| *held) == place {
                return;
            }
            if let Some((_, old)) = timer.borrow_mut().take() {
                old.remove();
            }
            let Some(place) = place else { return };
            let (open, held) = (Rc::clone(&open), Rc::clone(&timer));
            let id = glib::timeout_add_local_once(SPRING, move || {
                held.borrow_mut().take();
                open(place);
            });
            timer.replace(Some((place, id)));
        })
    };
    {
        let wait = Rc::clone(&wait);
        motion.connect_enter(move |_, x, y| wait(x, y));
    }
    motion.connect_motion(move |_, x, y| wait(x, y));
    let stop = {
        let timer = Rc::clone(&timer);
        move || {
            if let Some((_, old)) = timer.borrow_mut().take() {
                old.remove();
            }
        }
    };
    let on_leave = stop.clone();
    motion.connect_leave(move |_| on_leave());
    motion.connect_drop_notify(move |motion| {
        if motion.drop().is_none() {
            stop();
        }
    });
    widget.add_controller(motion);
}

/// Says `words` to a screen reader, as a drop's toast says it on the screen.
pub fn announce(widget: &impl IsA<gtk::Widget>, words: &str) {
    widget.upcast_ref::<gtk::Widget>().announce(words, gtk::AccessibleAnnouncementPriority::Medium);
}

/// A reason shown for as long as files from another app hover over a window, in a toast that stays until they leave or
/// drop (`docs/design/drag-and-drop.md`, rule 5: the reason in words while hovering, never a dialog). It is announced.
pub struct Hint {
    /// A widget of the window, whose toast overlay says it.
    anchor: glib::WeakRef<gtk::Widget>,
    shown: RefCell<Option<(String, adw::Toast)>>,
}

impl Hint {
    /// A hint for the window `anchor` is in, which must have a toast overlay above it.
    pub fn new(anchor: &impl IsA<gtk::Widget>) -> Rc<Self> {
        Rc::new(Self { anchor: anchor.upcast_ref::<gtk::Widget>().downgrade(), shown: RefCell::new(None) })
    }

    /// Shows `words`, once for as long as they stay the same.
    pub fn show(&self, words: &str) {
        if self.shown.borrow().as_ref().is_some_and(|(shown, _)| shown == words) {
            return;
        }
        self.clear();
        let Some(anchor) = self.anchor.upgrade() else { return };
        let Some(toasts) = anchor.ancestor(adw::ToastOverlay::static_type()).and_downcast::<adw::ToastOverlay>() else { return };
        let toast = adw::Toast::builder().title(words).timeout(0).build();
        toasts.add_toast(toast.clone());
        announce(&toasts, words);
        self.shown.replace(Some((words.to_owned(), toast)));
    }

    /// Takes the reason away.
    pub fn clear(&self) {
        if let Some((_, toast)) = self.shown.borrow_mut().take() {
            toast.dismiss();
        }
    }
}

/// The names of `files`, which is all a drag over a window can tell before it is dropped.
pub fn names_of(files: &[gio::File]) -> Vec<String> {
    files.iter().filter_map(|file| file.basename().map(|name| name.to_string_lossy().into_owned())).collect()
}

/// A drop target for files from other apps on `widget`: as they hover, `judge` (the core's words) says whether they can
/// be taken, and a refusal shows its reason in `hint` with no drop highlight; dropped, `take` receives them. Cera's own
/// drags (an event's `.ics` dragged out) are not taken back.
pub fn take_files(
    widget: &impl IsA<gtk::Widget>,
    hint: &Rc<Hint>,
    judge: impl Fn(&[String]) -> Result<(), String> + 'static,
    take: impl Fn(Vec<gio::File>) -> bool + 'static,
) -> gtk::DropTarget {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    target.set_preload(true);
    target.connect_accept(|_, drop| drop.drag().is_none() && drop.formats().contains_type(gdk::FileList::static_type()));
    let judge = Rc::new(judge);
    let refusal = {
        let judge = Rc::clone(&judge);
        move |target: &gtk::DropTarget| -> Option<String> {
            let files = target.value()?.get::<gdk::FileList>().ok()?;
            judge(&names_of(&files.files())).err()
        }
    };
    let refusal = Rc::new(refusal);
    {
        let (hint, refusal) = (Rc::clone(hint), Rc::clone(&refusal));
        target.connect_value_notify(move |target| match refusal(target) {
            Some(why) => hint.show(&why),
            None => hint.clear(),
        });
    }
    {
        let refusal = Rc::clone(&refusal);
        target.connect_motion(move |target, _, _| if refusal(target).is_some() { gdk::DragAction::empty() } else { gdk::DragAction::COPY });
    }
    {
        let hint = Rc::clone(hint);
        target.connect_leave(move |_| hint.clear());
    }
    {
        let hint = Rc::clone(hint);
        target.connect_drop(move |_, value, _, _| {
            hint.clear();
            let Ok(files) = value.get::<gdk::FileList>() else { return false };
            let files = files.files();
            judge(&names_of(&files)).is_ok() && take(files)
        });
    }
    widget.add_controller(target.clone());
    target
}

/// The styles of the drag's card and the sidebar's insertion line.
pub const STYLE: &str = "
.cera-drag-card { background-color: @popover_bg_color; color: @popover_fg_color; border-radius: 9px; padding: 8px 12px;
  box-shadow: 0 1px 4px alpha(black, 0.3); }
.cera-drag-count { background-color: @accent_bg_color; color: @accent_fg_color; border-radius: 999px; padding: 0 7px;
  font-weight: bold; }
.cera-drop-before { box-shadow: inset 0 2px 0 0 @accent_color; }
.cera-drop-after { box-shadow: inset 0 -2px 0 0 @accent_color; }
";

// Mail's drags: the list's rows onto the sidebar and into a composer, and folders and labels within the sidebar.

/// What the list's rows `rows` (the selection, or the row under the pointer alone) carry in a drag, and the drag
/// held: their groups, as the core's drops take them.
pub fn hold_rows(window: &MailWindow, rows: Vec<FeedRow>, places: &[(Arc<OpenAccount>, u64)]) -> Option<Rows> {
    let held = rows_of(window, rows, places)?;
    hold(What::Rows(held.clone()));
    Some(held)
}

/// What `rows` carry when they are moved as a drop moves them: their groups, as the core's drops take them.
fn rows_of(window: &MailWindow, rows: Vec<FeedRow>, places: &[(Arc<OpenAccount>, u64)]) -> Option<Rows> {
    let selection = triage::on_rows(rows.clone(), || triage::selection(window))?;
    let labelled: Vec<String> = match rows.first() {
        Some(first) => first
            .row
            .labels
            .iter()
            .map(|label| cera_core::pickers::fold_name(&label.name))
            .filter(|name| rows.iter().all(|row| row.row.labels.iter().any(|label| cera_core::pickers::fold_name(&label.name) == *name)))
            .collect(),
        None => Vec::new(),
    };
    let dragged = Dragged {
        touched: selection.touched.clone(),
        counts: selection.groups.iter().map(|group| group.ids.len()).collect(),
        threads: selection.threads,
        drafts: rows.iter().any(|row| row.row.draft),
        starred: rows.iter().all(|row| row.row.starred),
        labelled,
    };
    let listed = rows
        .iter()
        .filter_map(|row| places.get(row.account).map(|(account, _)| (Arc::clone(account), row.row.id, row.row.conversation)))
        .collect();
    Some(Rows { selection, dragged, rows: listed, feed: rows })
}

/// Move to Favorite 1 to 9 (`move-to-favorite-1` to `-9`, Go To's rows): the rows selected go where a drop of them on that
/// Favorite's row would, by the drop's own rules (`cera_core::drag::answer`), so that a command and a drag never
/// differ: moved to a folder or a system place, labelled, starred, or refused with the drop's reason in a toast.
pub fn move_to_favorite(window: &MailWindow, number: usize) {
    let Some(favorite) = window.favorite_row(number) else {
        window.toast("There is no such Favourite.");
        return;
    };
    let rows = window.selected_rows();
    let places = window.with_list(|list| list.places()).unwrap_or_default();
    let Some(held) = rows_of(window, rows, &places) else {
        window.toast("Nothing is selected.");
        return;
    };
    let Some(onto) = onto(&favorite) else {
        window.toast("Mail can't be moved there");
        return;
    };
    match rows_answer(window, &held.dragged, &onto, Modifier::Plain) {
        Answer::Drop(drop) => apply(window, held, onto.kind, &drop),
        // Without Alt the drop is the first meaning, so a command never asks; were it asked, the first is taken.
        Answer::Ask(drops) => {
            if let Some(drop) = drops.first() {
                apply(window, held, onto.kind, drop);
            }
        }
        Answer::Refused(why) => window.toast(&why),
    }
}

/// What a sidebar row is as a target.
fn onto(selected: &Selected) -> Option<Onto> {
    let kind = selected.kind?;
    // "all/Inbox" merges every account's Inbox; "all/Inbox/1" is one account's.
    let merged = selected.key.starts_with("all/") && selected.key.matches('/').count() == 1;
    Some(Onto { kind, name: selected.title.clone(), each: selected.places.clone(), merged })
}

/// Where on a row a place is dropped, by the pointer's height `y` in a row `height` tall: a folder's middle half
/// nests, its quarters put it above or below; a label's halves.
pub fn position(y: f64, height: f64, folder: bool) -> Position {
    let part = if height > 0.0 { y / height } else { 0.5 };
    match (folder, part) {
        (true, part) if part < 0.25 => Position::Before,
        (true, part) if part > 0.75 => Position::After,
        (true, _) => Position::Into,
        (false, part) if part < 0.5 => Position::Before,
        (false, _) => Position::After,
    }
}

/// What the drag on would do dropped on the sidebar row `selected` (at `at` for a place dragged), with `modifier`:
/// the words for the drag's icon, and the action, none when refused.
pub fn over_place(window: &MailWindow, selected: &Selected, at: Position, modifier: Modifier) -> (String, gdk::DragAction) {
    if let Some(pinned) = pinned_over(window, selected, at) {
        return match pinned {
            Ok((_, words)) => (words, gdk::DragAction::MOVE),
            Err(why) => (why, gdk::DragAction::empty()),
        };
    }
    match current() {
        Some(What::Rows(rows)) => {
            let Some(onto) = onto(selected) else {
                return ("Drop on a folder or label".to_owned(), gdk::DragAction::empty());
            };
            let found = rows_answer(window, &rows.dragged, &onto, modifier);
            let words = match &found {
                Answer::Drop(drop) => drop.words.clone(),
                Answer::Ask(drops) => drops.iter().map(|drop| drop.words.as_str()).collect::<Vec<_>>().join(" or "),
                Answer::Refused(why) => why.clone(),
            };
            (words, action_of(&found))
        }
        Some(What::Place(place, _)) => match place_answer(window, &place, selected, at) {
            Ok((_, words)) => (words, gdk::DragAction::MOVE),
            Err(why) => (why, gdk::DragAction::empty()),
        },
        // Contacts and an event take no place in Mail's sidebar; a place that only Favorites take, or a Favorite, is
        // refused outside them (it slides back).
        Some(What::Pin(pin)) => (
            if pin.favorite { "Drag within Favourites to move it".to_owned() } else { "Drop it in Favourites to pin it".to_owned() },
            gdk::DragAction::empty(),
        ),
        Some(What::Cards | What::Event(_)) | None => (String::new(), gdk::DragAction::empty()),
    }
}

fn rows_answer(window: &MailWindow, dragged: &Dragged, onto: &Onto, modifier: Modifier) -> Answer {
    let places = window.account_places();
    let accounts: Vec<&cera_core::places::Places> = places.iter().collect();
    answer(dragged, onto, modifier, &accounts, &crate::pickers::account_names(window))
}

fn place_answer(window: &MailWindow, place: &DraggedPlace, selected: &Selected, at: Position) -> Result<(Reorder, String), String> {
    let places = window.account_places();
    let own = places.get(place.account).ok_or_else(|| "The account is closed".to_owned())?;
    let (account, onto) = match selected.heading() {
        Some(account) => (account, None),
        None => {
            let (account, id) = *selected.places.first().ok_or_else(|| "Drop on a folder or label".to_owned())?;
            let merged = selected.key.starts_with("all/");
            if merged && selected.kind.is_some_and(|kind| kind != Kind::Trash) {
                return Err("Folders stay in their account's section".to_owned());
            }
            (account, selected.kind.map(|kind| (kind, id)))
        }
    };
    reorder(place, account, onto, at, own)
}

/// Does the drop on the sidebar row `selected`: rows moved, labelled or starred, or a place nested or reordered.
/// With Ask, a menu at the row offers what the row can do. True when it was taken.
pub fn drop_on_place(window: &MailWindow, selected: &Selected, at: Position, modifier: Modifier, row: &gtk::Widget, point: (f64, f64)) -> bool {
    if let Some(pinned) = pinned_over(window, selected, at) {
        return match pinned {
            Ok((place, _)) => {
                pin_at(window, place);
                true
            }
            Err(why) => {
                announce(window.window(), &why);
                false
            }
        };
    }
    match current() {
        Some(What::Rows(rows)) => {
            let Some(onto) = onto(selected) else { return false };
            match rows_answer(window, &rows.dragged, &onto, modifier) {
                Answer::Drop(drop) => {
                    apply(window, rows, onto.kind, &drop);
                    true
                }
                Answer::Ask(drops) => {
                    ask(window, rows, onto.kind, drops, row, point);
                    true
                }
                Answer::Refused(why) => {
                    announce(window.window(), &why);
                    false
                }
            }
        }
        Some(What::Place(place, _)) => match place_answer(window, &place, selected, at) {
            Ok((plan, words)) => {
                change_place(window, &place, plan, words);
                true
            }
            Err(why) => {
                announce(window.window(), &why);
                false
            }
        },
        Some(What::Pin(_) | What::Cards | What::Event(_)) | None => false,
    }
}

/// A place put in Favorites: `key` at position `at` among the Favorites listed (`Favorites::place_at`).
pub struct Pinning {
    key: String,
    at: usize,
    listed: Vec<String>,
}

/// What a place or a Favorite dragged does dropped on the row `selected` where that row is in Favorites (a Favorite's
/// or their heading): none where the drag carries no place or the row is not in Favorites. Else where it goes and the
/// words for the drag's card, or why it cannot, and the position: the line above a Favorite's upper half and below its
/// lower, the top for the heading. The rule is the core's, a drag and a menu's Move Up the same act (`cera_core::
/// favorites::Favorites::place_at`), local, asking Proton nothing.
fn pinned_over(window: &MailWindow, selected: &Selected, at: Position) -> Option<Result<(Pinning, String), String>> {
    let (key, name, was) = match current()? {
        What::Place(place, Some(pin)) => (pin, place.name, false),
        What::Pin(pin) => (pin.key, pin.name, pin.favorite),
        _ => return None,
    };
    if selected.part == crate::sidebar::Part::Places {
        return None;
    }
    let listed = window.favorites_listed();
    let index = match (selected.part, selected.pin.as_ref()) {
        (crate::sidebar::Part::Favorite, Some(pin)) => listed.iter().position(|place| place == pin)? + usize::from(at == Position::After),
        _ => 0,
    };
    let mut after = crate::favorites::get();
    let pinned = after.is_pinned(&key);
    if !after.place_at(&key, index, &listed) {
        return Some(Err(format!("{name} is here already")));
    }
    let words = if pinned || was { format!("Move {name} here") } else { format!("Add {name} to Favourites") };
    Some(Ok((Pinning { key, at: index, listed }, words)))
}

/// Does the pin or the move `pinning` says, and says so to a screen reader.
fn pin_at(window: &MailWindow, pinning: Pinning) {
    let Pinning { key, at, listed } = pinning;
    crate::favorites::change(|favorites| favorites.place_at(&key, at, &listed));
    announce(window.window(), "Favourites changed");
}

/// Mutter's Ask: a menu at the row with what the drop can do and Cancel.
fn ask(window: &MailWindow, rows: Rows, kind: Kind, drops: Vec<Drop>, row: &gtk::Widget, (x, y): (f64, f64)) {
    let popover = gtk::Popover::builder().has_arrow(false).build();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.add_css_class("menu");
    let shown = Rc::new(RefCell::new(Some((rows, drops.clone()))));
    for (at, drop) in drops.iter().enumerate() {
        let button = gtk::Button::builder().label(&drop.words).build();
        button.add_css_class("flat");
        let (window, shown, popover_weak) = (window.clone(), Rc::clone(&shown), popover.downgrade());
        button.connect_clicked(move |_| {
            if let Some((rows, drops)) = shown.borrow_mut().take() {
                apply(&window, rows, kind, &drops[at]);
            }
            if let Some(popover) = popover_weak.upgrade() {
                popover.popdown();
            }
        });
        column.append(&button);
    }
    let cancel = gtk::Button::builder().label("Cancel").build();
    cancel.add_css_class("flat");
    let popover_weak = popover.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
    });
    column.append(&cancel);
    popover.set_child(Some(&column));
    popover.set_parent(row);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    crate::popovers::unparent_when_closed(&popover);
    popover.popup();
}

/// Does `drop` to the dragged rows: one change, one Undo, its toast's words also said to a screen reader.
fn apply(window: &MailWindow, rows: Rows, kind: Kind, drop: &Drop) {
    let Rows { selection, dragged, feed, .. } = rows;
    let (count, threads) = (dragged.count(), dragged.threads);
    let words = done_words(drop, count, threads);
    let keys: Vec<RowKey> = selection.keys.clone();
    match &drop.does {
        Does::Move { each } => {
            let to = match kind {
                Kind::Inbox | Kind::Archive | Kind::Spam | Kind::Trash => To::System(kind),
                _ => {
                    let dests = selection
                        .touched
                        .iter()
                        .map(|touched| {
                            each.iter().find(|(account, _)| *account == touched.account).map(|(_, id)| Dest::Has(*id))
                        })
                        .collect::<Option<Vec<Dest>>>();
                    let Some(dests) = dests else { return };
                    To::Each { dests, name: drop.name.clone() }
                }
            };
            triage::move_to(window, selection.groups, keys, to, selection.threads);
        }
        Does::Label { add, remove } => {
            let groups: Vec<(Group, cera_core::pickers::LabelChange)> = selection
                .groups
                .iter()
                .zip(&selection.touched)
                .map(|(group, touched)| {
                    let pick = |list: &[(usize, u64)]| list.iter().filter(|(account, _)| *account == touched.account).map(|(_, id)| *id).collect();
                    (group.clone(), cera_core::pickers::LabelChange { add: pick(add), remove: pick(remove) })
                })
                .collect();
            triage::label(window, groups, None, keys, words.clone());
        }
        Does::Star => triage::on_rows(feed, || triage::set_mark(window, cera_core::actions::Act::Star)),
    }
    announce(window.window(), &words);
}

/// Nests or reorders a folder or label at Proton, as the drop planned it, saying what it did.
fn change_place(window: &MailWindow, place: &DraggedPlace, plan: Reorder, words: String) {
    let Some(account) = window.open_account(place.account) else { return };
    let (id, kind) = (place.id, place.kind);
    let target = window.clone();
    tasks::run(
        async move {
            let changed: Result<(), cera_core::mail::MailError> = async {
                match plan {
                    Reorder::Nest { parent } => account.nest_folder(id, parent).await?.done(Duration::from_secs(30)).await,
                    Reorder::Order { parent, ids, moved } => {
                        if moved && kind == Kind::Folder {
                            account.nest_folder(id, parent).await?.done(Duration::from_secs(30)).await?;
                        }
                        account.order_places(kind, parent, &ids).await
                    }
                }
            }
            .await;
            changed.map_err(|error| error.to_string())
        },
        move |done| match done {
            Ok(()) => {
                target.toast(&format!("{words}: saved in your Proton account"));
                announce(target.window(), &words);
            }
            Err(problem) => target.toast(&format!("Could not change the folders: {problem}")),
        },
    );
}

/// The `.eml`s of `rows` (each a message's, or a conversation's messages but its drafts), written to the drag's
/// staging folder, for a composer to attach.
pub async fn staged_emls(rows: Vec<(Arc<OpenAccount>, u64, bool)>, out: bool) -> Result<Vec<std::path::PathBuf>, String> {
    let folder = crate::attachments::staging();
    let mut paths = Vec::new();
    for (account, id, conversation) in rows {
        let messages: Vec<u64> = if conversation {
            account.thread(id).await.map_err(|error| error.to_string())?.into_iter().filter(|message| !message.draft).map(|message| message.id).collect()
        } else {
            vec![id]
        };
        for message in messages {
            // Out of Cera a copy would outlive a message that expires (section 8); a composer keeps it in Proton.
            if out && account.message_expires(message).await.ok().flatten().is_some() {
                return Err("an expiring message is not copied out: use Save as File…".to_owned());
            }
            paths.push(account.stage_message_eml(message, &folder).await.map_err(|error| crate::attachments::words(&error))?);
        }
    }
    Ok(paths)
}

/// What dragging `rows` out to another app gives: one `.eml` per message, written when the app asks for them, through
/// the FileTransfer portal in a Flatpak. None for drafts (not messages yet); an expiring message refuses to be written
/// (`docs/design/drag-and-drop.md`, section 8: a copy would outlive it).
pub fn out_to_apps(rows: &Rows) -> Option<gdk::ContentProvider> {
    if rows.dragged.drafts {
        return None;
    }
    let listed = rows.rows.clone();
    let make: crate::attachments::MakeAll = Box::new(move || {
        let listed = listed.clone();
        Box::pin(async move { staged_emls(listed, true).await })
    });
    Some(crate::attachments::Staged::all(make).upcast())
}

/// The icon's first line and badge for `rows`, as the core words them.
pub fn rows_icon(first: &FeedRow, count: usize) -> (String, Option<String>) {
    icon_words(&first.row.subject, count)
}
