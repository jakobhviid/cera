//! The event's pane (DESIGN.md, "The event's pane"; `cera_calendar::pane` holds its words, order and rules): the
//! event's card grown, beside the grid at the window's end, in place of the full form that was a dialog over it. While
//! it is open a click on an event shows it here instead of in a popover; Edit…, Ctrl+E, the card's "›" lines and the
//! new event's card's More… open it at their group. Its lines are the card's ([`popover::Place::Pane`]), each edited
//! in place and kept as it is left, with the groups the popover leaves out: the time zone (a sub-page), Repeat (its
//! named choices in place, Custom… a sub-page), the people as rows, the reminders one by one, the notes whole.
//!
//! It is an `AdwOverlaySplitView`'s sidebar at the end of the content, 360 wide: beside the grid while the window is
//! wide, the left sidebar folding below 1360sp so the grid keeps its room; over the grid from 1000sp down; and under
//! 600sp a bottom sheet in its place (the popover card's sheet is this one too). Ctrl+Alt+I and the header's Details
//! button show and hide it, remembered apart for Day, where it shows by itself, and the other views
//! (`cera_core::windows::Layout`). In Day with nothing chosen it shows the event going on now, else the next today.
//!
//! What it shows asks Proton nothing: the event as the store has it (`popover::fill_from_store`). A change to an event
//! that repeats or has invitees is held, said in the bar at its foot with who is told, Discard and Send Now, and sent as one
//! change when the pane leaves the event (another chosen, the pane hidden, the window closed).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::pane::{self as words, Group};
use cera_calendar::recurrence::When;
use cera_calendar::view::View;
use cera_core::calendar::Occurrences;
use gtk::glib;

use super::popover::{self, Pending, Place};
use super::{CalendarWindow, Item, following};

/// An event the pane shows: read first, its changes kept or held (`pending`); `said` tells it from a newer reading, and
/// `up_next`: shown by itself in Day.
struct Shown {
    item: Item,
    pending: Pending,
    lines: super::line::Lines,
    said: String,
    up_next: bool,
}

/// What the pane holds now.
enum Showing {
    Event(Box<Shown>),
    /// A new event's card, moved here by its More…; `leave` settles it as its card's closing does.
    New { leave: Option<Box<dyn FnOnce()>> },
    /// Nothing: what the pane says instead.
    Nothing,
}

/// The pane's widgets and state, one per Calendar window.
pub struct Pane {
    split: adw::OverlaySplitView,
    nav: adw::NavigationView,
    /// The root page's content: the card shown, or what the pane says with none.
    holder: gtk::Box,
    toggle: gtk::ToggleButton,
    showing: RefCell<Showing>,
    /// Below 1360sp: the left sidebar folds while the pane shows.
    crowded: Cell<bool>,
    /// Under 600sp: the pane is a bottom sheet, the split's own place hidden.
    sheet: Cell<bool>,
    /// The window, not the person, shows or hides it.
    placing: Cell<bool>,
}

impl Pane {
    pub fn new() -> Self {
        let split = adw::OverlaySplitView::builder()
            .sidebar_position(gtk::PackType::End)
            .min_sidebar_width(words::WIDTH - 40.0)
            .max_sidebar_width(words::WIDTH)
            .show_sidebar(false)
            .build();
        let nav = adw::NavigationView::new();
        let holder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).vexpand(true).build();
        let root = adw::NavigationPage::builder().title(words::DETAILS).tag("details").child(&holder).build();
        nav.add(&root);
        nav.add_css_class("cera-pane");
        split.set_sidebar(Some(&nav));
        let toggle = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-right-symbolic")
            .tooltip_text(crate::tooltips::calendar("pane", "Show Details"))
            .build();
        toggle.update_property(&[gtk::accessible::Property::Label(words::DETAILS)]);
        Pane { split, nav, holder, toggle, showing: RefCell::new(Showing::Nothing), crowded: Cell::new(false), sheet: Cell::new(false), placing: Cell::new(false) }
    }

    /// The split, which the window puts in its content's place with `body` in it.
    pub fn split(&self) -> &adw::OverlaySplitView {
        &self.split
    }

    /// The header's Details toggle.
    pub fn toggle(&self) -> &gtk::ToggleButton {
        &self.toggle
    }

    fn set_content(&self, content: &impl IsA<gtk::Widget>) {
        while let Some(child) = self.holder.first_child() {
            self.holder.remove(&child);
        }
        // Back to the root page: a sub-page of the event left behind goes.
        self.nav.pop_to_tag("details");
        self.holder.append(content);
    }
}

/// Puts the pane in the window: `body` in its content, its toggle in the header, its key and its kept state.
pub fn attach(window: &CalendarWindow, body: &gtk::Stack) {
    let pane = window.pane();
    pane.split.set_content(Some(body));
    {
        let this = window.clone();
        pane.toggle.connect_toggled(move |toggle| {
            let pane = this.pane();
            if pane.placing.get() {
                return;
            }
            set_shown(&this, toggle.is_active(), true);
        });
    }
    {
        // The overlay of a folded window closed by a click outside it: the pane is hidden as the toggle would.
        let this = window.clone();
        pane.split.connect_show_sidebar_notify(move |split| {
            let pane = this.pane();
            if pane.placing.get() || pane.sheet.get() {
                return;
            }
            if !split.shows_sidebar() && pane.toggle.is_active() {
                set_shown(&this, false, true);
            }
        });
    }
    show_nothing(window);
}

/// The pane shows beside or over the grid (not as the sheet).
pub fn is_shown(window: &CalendarWindow) -> bool {
    let pane = window.pane();
    !pane.sheet.get() && pane.toggle.is_active()
}

/// The pane holds a change not sent yet, or a field is open in it: a restart for an update waits for it.
pub fn holds(window: &CalendarWindow) -> bool {
    match &*window.pane().showing.borrow() {
        Showing::Event(shown) => shown.pending.holds() || shown.lines.lines().iter().any(super::line::Line::is_editing),
        Showing::New { .. } => true,
        Showing::Nothing => false,
    }
}

/// Whether the pane shows by itself in `view`, as the person last left it there.
fn kept(view: View) -> bool {
    let layout = crate::window_state::get().layout(cera_core::windows::Kind::Calendar);
    if view == View::Day { layout.day_pane.unwrap_or(words::shown_by_default(View::Day)) } else { layout.pane.unwrap_or(words::shown_by_default(view)) }
}

/// Shows or hides the pane; `keep`: the person's choice, kept for the view shown.
pub fn set_shown(window: &CalendarWindow, shown: bool, keep: bool) {
    let pane = window.pane();
    if keep {
        crate::window_state::keep_pane(window.view() == View::Day, shown);
    }
    pane.placing.set(true);
    pane.toggle.set_active(shown);
    pane.toggle.set_tooltip_text(Some(&crate::tooltips::calendar("pane", if shown { "Hide Details" } else { "Show Details" })));
    pane.split.set_show_sidebar(shown && !pane.sheet.get());
    pane.placing.set(false);
    if !shown {
        leave(window);
        show_nothing(window);
    } else if matches!(*pane.showing.borrow(), Showing::Nothing) {
        // An event selected shows at once; else, in Day, what is on now or next.
        let selected = window.selected_item();
        match selected {
            Some(item) => show_event(window, &item, None, false),
            None => follow(window),
        }
    }
    window.arrange_sidebar();
}

/// The view changed: the pane as the person last left it there. Where it would lie over the grid (at most 1000sp, or
/// the sheet's width) it opens only when asked, never by itself (decided by the agent, 2026-12-30).
pub fn view_changed(window: &CalendarWindow) {
    let pane = window.pane();
    let shown = kept(window.view());
    let over = pane.split.is_collapsed() || pane.sheet.get();
    if shown != pane.toggle.is_active() && !(shown && over) {
        set_shown(window, shown, false);
    }
}

/// The window folded at most 1000sp: the pane lies over the grid there.
pub fn set_folded(window: &CalendarWindow, folded: bool) {
    let pane = window.pane();
    if pane.split.is_collapsed() != folded {
        pane.placing.set(true);
        pane.split.set_collapsed(folded);
        pane.placing.set(false);
    }
}

/// The window's width changed: `folded` (at most 1000sp) lays the pane over the grid, `crowded` (below 1360sp) folds
/// the left sidebar while it shows, `sheet` (under 600sp) takes it off the side, the event's card being a sheet.
pub fn fold(window: &CalendarWindow, folded: bool, crowded: bool, sheet: bool) {
    let pane = window.pane();
    pane.crowded.set(crowded);
    set_folded(window, folded);
    pane.placing.set(true);
    let was = pane.sheet.replace(sheet);
    pane.split.set_show_sidebar(pane.toggle.is_active() && !sheet);
    // Under 600sp the pane has no place of its own to show or hide: an event's card is its sheet.
    pane.toggle.set_visible(!sheet);
    pane.placing.set(false);
    if sheet && !was {
        // What the pane held is settled: under 600sp an event opens in the sheet.
        leave(window);
        show_nothing(window);
    }
}

/// Under 600sp: the pane is the event's sheet, with no place of its own.
pub fn is_sheet(window: &CalendarWindow) -> bool {
    window.pane().sheet.get()
}

/// The left sidebar folds: the window is crowded and the pane shows.
pub fn crowds(window: &CalendarWindow) -> bool {
    let pane = window.pane();
    pane.crowded.get() && pane.toggle.is_active() && !pane.sheet.get()
}

/// Settles what the pane holds: a held change is sent (asking once), a new event's card is closed as its card's
/// closing does.
fn leave(window: &CalendarWindow) {
    let pane = window.pane();
    let was = pane.showing.replace(Showing::Nothing);
    match was {
        Showing::Event(shown) => {
            shown.lines.close_editors();
            following::stop(window);
            popover::leave(window, &shown.item, &shown.pending);
        }
        Showing::New { leave: Some(leave) } => leave(),
        Showing::New { leave: None } | Showing::Nothing => {}
    }
}

/// What the pane says with no event: in Day, nothing more today; elsewhere, how to show one.
fn show_nothing(window: &CalendarWindow) {
    let pane = window.pane();
    // "Nothing more today" is the pane's own Up next: with the sidebar's on, it is the sidebar's to say (D-0098).
    let day = window.view() == View::Day && !sidebar_has_up_next();
    // Said once: the grid drawn again leaves it as it is.
    let title = if day { words::NOTHING_MORE_TODAY } else { words::DETAILS };
    let same = matches!(*pane.showing.borrow(), Showing::Nothing) && pane.holder.first_child().and_downcast::<adw::StatusPage>().is_some_and(|page| page.title() == title);
    if same {
        return;
    }
    let page = adw::StatusPage::builder()
        .icon_name("x-office-calendar-symbolic")
        .title(title)
        .description(if day { "" } else { words::CHOOSE_AN_EVENT })
        .vexpand(true)
        .css_classes(["compact"])
        .build();
    pane.set_content(&page);
    pane.showing.replace(Showing::Nothing);
    super::busy::stop_unless(window, None);
}

/// Shows `item` in the pane, at `group` (its line focused) where given; `up_next`: shown by itself in Day, nothing
/// being chosen. What the pane held before is settled first.
pub fn show_event(window: &CalendarWindow, item: &Item, group: Option<Group>, up_next: bool) {
    show_event_with(window, item, group, up_next, None);
}

/// [`show_event`] for the event the pane already shows, read again (it followed the store after a change, or Discard):
/// the scope chosen at its top, This Event or All Events, stays as it was chosen.
pub(super) fn show_event_with(window: &CalendarWindow, item: &Item, group: Option<Group>, up_next: bool, scope: Option<Occurrences>) {
    leave(window);
    // Busy times shown for another event end; the same event shown again after a change keeps them.
    super::busy::stop_unless(window, Some(&item.event_key()));
    let pane = window.pane();
    let pending: Pending = Rc::default();
    pending.scope.set(scope);
    let card = popover::Card::new(window, item, &pending, Place::Pane, group);
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    if up_next {
        content.append(&gtk::Label::builder().label(words::UP_NEXT).xalign(0.0).margin_start(12).margin_top(10).css_classes(["caption-heading", "dimmed"]).build());
    }
    content.append(&card.content);
    pane.set_content(&content);
    if let Some(tile) = window.inner_button(&item.key()) {
        following::start(window, item, &tile, None, false);
    }
    if !up_next {
        window.select(Some(item.key()));
    }
    pane.showing.replace(Showing::Event(Box::new(Shown { item: item.clone(), pending, lines: card.lines.clone(), said: signature(item), up_next })));
    if group.is_some() || !up_next {
        card.focus_at(group);
    }
}

/// What tells two readings of an event apart, for [`follow`]: the occurrence as the store has it.
fn signature(item: &Item) -> String {
    format!("{:?}{:?}{}{}", item.occurrence, item.laid, item.calendar.id, item.calendar.color)
}

/// Opens the pane at `group` of `item`'s event (Edit…, Ctrl+E, a "›" line): beside the grid, or under 600sp the sheet.
pub fn open_at(window: &CalendarWindow, item: &Item, group: Option<Group>) {
    if popover::narrow(window) {
        sheet(window, item, group);
        return;
    }
    if !is_shown(window) {
        set_shown(window, true, true);
    }
    show_event(window, item, group.or(Some(Group::Title)), false);
}

/// Shows `item` in the pane where it is open (a click on an event, Go To's Open): true where it did.
pub fn shows(window: &CalendarWindow, item: &Item) -> bool {
    if !is_shown(window) {
        return false;
    }
    show_event(window, item, None, false);
    true
}

/// After the grid is drawn: the event shown follows the store (shown again where it changed and nothing in it is
/// being edited or held), a deleted one goes, and in Day with nothing chosen the pane shows what is on now or next.
pub fn follow(window: &CalendarWindow) {
    let pane = window.pane();
    if !is_shown(window) {
        return;
    }
    let items = window.items_snapshot();
    let state = match &*pane.showing.borrow() {
        Showing::Event(shown) => {
            let busy = shown.pending.holds() || shown.lines.lines().iter().any(super::line::Line::is_editing);
            let item = &shown.item;
            let now = items.iter().filter(|each| each.event_key() == item.event_key()).min_by_key(|each| (each.laid.start - item.laid.start).abs()).cloned();
            Some((busy, now, shown.said.clone(), shown.up_next, shown.pending.scope.get()))
        }
        Showing::New { .. } => return,
        Showing::Nothing => None,
    };
    match state {
        Some((true, ..)) => {}
        Some((false, Some(now), said, up_next, scope)) => {
            if signature(&now) != said {
                // The focus kept in the pane where it was there.
                let focused = gtk::prelude::GtkWindowExt::focus(window.window()).is_some_and(|focus| focus.is_ancestor(&pane.holder));
                show_event_with(window, &now, focused.then_some(Group::Title), up_next, scope);
            }
        }
        Some((false, None, _, true, _)) | None => show_up_next(window, &items),
        Some((false, None, _, false, _)) => {
            leave(window);
            // The pane has emptied: the event it showed is no longer chosen, so Delete and the other keys that act on
            // the chosen event do not reach it unseen should it come back (another week shown again, Undo).
            window.select(None);
            show_up_next(window, &items);
        }
    }
}

/// The sidebar's Up Next is on (D-0072): the pane keeps no "Up next today" then, so one Up Next shows at a time
/// (DESIGN.md, the pane; the maintainer, 2027-01-01, D-0098).
fn sidebar_has_up_next() -> bool {
    #[cfg(test)]
    if let Some(on) = SIDEBAR_UP_NEXT.with(Cell::get) {
        return on;
    }
    crate::settings::get().show_up_next
}

// What a test says the setting is, so it never writes the person's settings.
#[cfg(test)]
thread_local! {
    static SIDEBAR_UP_NEXT: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Show Up Next changed: the pane's own "Up next today" goes while the sidebar's is on and comes back when it is off,
/// as it is on the grid's next drawing (an event the person chose is left as it is).
pub fn up_next_changed(window: &CalendarWindow) {
    if !is_shown(window) {
        return;
    }
    let by_itself = matches!(&*window.pane().showing.borrow(), Showing::Event(shown) if shown.up_next);
    if by_itself && sidebar_has_up_next() {
        leave(window);
        show_nothing(window);
    } else if matches!(*window.pane().showing.borrow(), Showing::Nothing) || by_itself {
        follow(window);
    }
}

/// In Day, today, nothing chosen: the event going on now, else the next to start (`cera_calendar::pane::up_next`), while
/// the sidebar's Up Next is off.
fn show_up_next(window: &CalendarWindow, items: &[Item]) {
    let zone = window.zone_of();
    let now = jiff::Zoned::now().with_time_zone(zone.clone());
    if window.view() != View::Day || window.period().first != now.date() || sidebar_has_up_next() {
        show_nothing(window);
        return;
    }
    let today: Vec<&Item> = items
        .iter()
        .filter(|item| !item.laid.all_day && !item.occurrence.cancelled && !item.declined() && super::views::first_day(&item.occurrence.occurrence.when, &zone) == now.date())
        .collect();
    let spans: Vec<(i64, i64)> = today.iter().map(|item| (item.laid.start, item.laid.end)).collect();
    match words::up_next(&spans, cera_calendar::view::minutes_of(now.datetime())).and_then(|at| today.get(at)) {
        Some(item) => show_event(window, item, None, true),
        None => show_nothing(window),
    }
}

/// The scope the pane's changes go by, where the event shown has the scope chosen at its top.
#[cfg(test)]
pub(super) fn scope_of(window: &CalendarWindow) -> Option<Occurrences> {
    match &*window.pane().showing.borrow() {
        Showing::Event(shown) => shown.pending.scope.get(),
        _ => None,
    }
}

/// Discard in the pane's bar: the event shown again as the store has it.
pub fn again(window: &CalendarWindow) {
    let (item, scope) = match &*window.pane().showing.borrow() {
        Showing::Event(shown) => (shown.item.clone(), shown.pending.scope.get()),
        _ => return,
    };
    following::hold(window, None);
    window.pane().showing.replace(Showing::Nothing);
    following::stop(window);
    let now = window.items_snapshot().into_iter().find(|each| each.key() == item.key()).unwrap_or(item);
    show_event_with(window, &now, Some(Group::Title), false, scope);
}

/// An event just made shows in the pane where it is open (`edit::focus_made`).
pub fn made(window: &CalendarWindow, key: &str) -> bool {
    if !is_shown(window) || matches!(*window.pane().showing.borrow(), Showing::New { .. }) {
        return true;
    }
    match window.items_snapshot().into_iter().find(|item| item.key() == key) {
        Some(item) => {
            show_event(window, &item, None, false);
            true
        }
        None => false,
    }
}

/// The window closes: what the pane holds is sent.
pub fn closing(window: &CalendarWindow) {
    leave(window);
}

/// A new event's card moved into the pane (its More…): `content` in the pane's place, `leave` called once as it leaves
/// (another event shown, the pane hidden). Gives what closes it.
pub fn put_new(window: &CalendarWindow, content: &impl IsA<gtk::Widget>, leave_it: Box<dyn FnOnce()>) -> Rc<dyn Fn()> {
    leave(window);
    if !is_shown(window) {
        set_shown(window, true, true);
    }
    let pane = window.pane();
    pane.set_content(content);
    pane.showing.replace(Showing::New { leave: Some(leave_it) });
    super::busy::stop_unless(window, Some(super::placeholder::NEW_EVENT));
    let weak = window.downgrade();
    Rc::new(move || {
        let Some(window) = CalendarWindow::upgrade(&weak) else { return };
        let was = window.pane().showing.replace(Showing::Nothing);
        if let Showing::New { leave: Some(leave_it) } = was {
            leave_it();
        }
        show_nothing(&window);
        // In Day the pane goes on to what is on now or next.
        follow(&window);
    })
}

/// Under 600sp: the event's card grown, as a bottom sheet holding the pane's pages, opened at `group`. Its changes are
/// kept or held as the pane's, and sent as it closes.
pub fn sheet(window: &CalendarWindow, item: &Item, group: Option<Group>) {
    window.select(Some(item.key()));
    let pending: Pending = Rc::default();
    let card = popover::Card::new(window, item, &pending, Place::Pane, group);
    let nav = adw::NavigationView::new();
    let root = adw::NavigationPage::builder().title(super::views::title_of(item)).tag("details").child(&popover::sheet_content(&card.content)).build();
    nav.add(&root);
    let sheet = adw::Dialog::builder().child(&nav).title(super::views::title_of(item)).presentation_mode(adw::DialogPresentationMode::BottomSheet).build();
    // A navigation view asks only for its header's height: the sheet takes most of the window, its pages scrolling.
    sheet.set_content_height((window.window().height() * 4 / 5).clamp(300, 720));
    let tile = window.inner_button(&item.key());
    if let Some(tile) = &tile {
        following::start(window, item, tile, None, true);
    }
    window.card_opened();
    {
        let sheet = sheet.downgrade();
        window.editing_for(&item.user_id, move || {
            if let Some(sheet) = sheet.upgrade() {
                sheet.close();
            }
        });
    }
    {
        let (window, item, lines) = (window.clone(), item.clone(), card.lines.clone());
        sheet.connect_closed(move |_| {
            lines.close_editors();
            super::busy::stop(&window);
            let tile = following::stop(&window);
            window.card_closed();
            popover::leave(&window, &item, &pending);
            if let Some(tile) = tile.or_else(|| window.inner_button(&item.key())) {
                glib::idle_add_local_once(move || {
                    if tile.is_mapped() {
                        tile.grab_focus();
                    }
                });
            }
        });
    }
    sheet.present(Some(window.window()));
    card.focus_at(group);
    window.focus_without_ring_after_pointer();
}

/// Pushes a sub-page titled `title` holding `content` on the pane (or sheet) that holds `from`: a header with its back
/// arrow, the content scrolling under it. None where `from` is in no pane (a popover card).
pub fn push(from: &impl IsA<gtk::Widget>, title: &str, content: &impl IsA<gtk::Widget>) -> Option<adw::NavigationPage> {
    let nav = from.ancestor(adw::NavigationView::static_type()).and_downcast::<adw::NavigationView>()?;
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["flat"]).build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).propagate_natural_height(true).child(content).build();
    toolbar.set_content(Some(&scrolled));
    let page = adw::NavigationPage::builder().title(title).child(&toolbar).build();
    nav.push(&page);
    Some(page)
}

/// Pushes `page` on the pane (or sheet) that holds `from`.
pub fn push_page(from: &impl IsA<gtk::Widget>, page: &adw::NavigationPage) {
    if let Some(nav) = from.ancestor(adw::NavigationView::static_type()).and_downcast::<adw::NavigationView>() {
        nav.push(page);
    }
}

/// The zone's words for the zone line: "Copenhagen" for `zone`.
pub fn zone_name(zone: &jiff::tz::TimeZone) -> String {
    let name = zone.iana_name().unwrap_or("UTC").replace('_', " ");
    name.rsplit('/').next().unwrap_or(&name).to_owned()
}

/// The zone line's words for `when`: "Time Zone · Copenhagen", or with an end of its own "Copenhagen to Tokyo".
pub fn zone_words(when: &When) -> Option<(String, String)> {
    let When::Timed { start, end } = when else { return None };
    let (from, to) = (start.time_zone(), end.time_zone());
    if to.iana_name().is_some() && !super::views::same_zone(from, to) {
        return Some((format!("{} to {}", zone_name(from), zone_name(to)), format!("{} · {}", words::START_TIME_ZONE, words::END_TIME_ZONE)));
    }
    Some((zone_name(from), words::TIME_ZONE.to_owned()))
}

/// The Time Zone sub-page for `when`: the start's zone, and the end's where it has its own (else Set End Time Zone);
/// each chosen gives the times moved (the same on the clock there, `cera_calendar::editing::end_in_zone` for an end).
pub fn zone_page(when: &When, changed: Rc<dyn Fn(When)>) -> gtk::Widget {
    let group = adw::PreferencesGroup::builder().margin_start(12).margin_end(12).margin_top(12).margin_bottom(12).build();
    let When::Timed { start, end } = when else { return group.upcast() };
    let apart = end.time_zone().iana_name().is_some() && !super::views::same_zone(start.time_zone(), end.time_zone());
    let now = Rc::new(RefCell::new(when.clone()));
    let name = |zone: &jiff::tz::TimeZone| zone.iana_name().map(|name| cera_calendar::zones::proton_zone(name).to_owned());
    let start_row = crate::zones::ZoneRow::new(if apart { words::START_TIME_ZONE } else { words::TIME_ZONE }, name(start.time_zone()).as_deref());
    let end_row = crate::zones::ZoneRow::new(words::END_TIME_ZONE, name(end.time_zone()).as_deref());
    end_row.set_visible(apart);
    let ask_end = adw::ButtonRow::builder().title(words::SET_END_TIME_ZONE).build();
    ask_end.set_visible(!apart);
    // The times moved by the core's one rule (`cera_core::calendar_edits::zone_moved`), which the Mac's Time Zone uses too:
    // a start chosen while both ends share a zone moves the end with it, an end chosen is its own.
    {
        let (now, changed, end_row) = (Rc::clone(&now), Rc::clone(&changed), end_row.clone());
        start_row.connect_chosen(move |picked| {
            let Some(moved) = cera_core::calendar_edits::zone_moved(&now.borrow(), Some(picked), None) else { return };
            if let When::Timed { end, .. } = &moved
                && let Some(zone) = end.time_zone().iana_name()
            {
                end_row.set_zone(cera_calendar::zones::proton_zone(zone));
            }
            now.replace(moved.clone());
            changed(moved);
        });
    }
    {
        let (now, changed) = (Rc::clone(&now), Rc::clone(&changed));
        end_row.connect_chosen(move |picked| {
            let Some(moved) = cera_core::calendar_edits::zone_moved(&now.borrow(), None, Some(picked)) else { return };
            now.replace(moved.clone());
            changed(moved);
        });
    }
    {
        let (end_row, start_row) = (end_row.clone(), start_row.clone());
        ask_end.connect_activated(move |button| {
            button.set_visible(false);
            start_row.set_title(words::START_TIME_ZONE);
            end_row.set_visible(true);
            end_row.open();
        });
    }
    group.add(&*start_row);
    group.add(&*end_row);
    group.add(&ask_end);
    group.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One Up Next on the screen at a time (D-0098): in Day, today, with nothing chosen, the pane says "Nothing more today"
    /// (its own Up next) while the sidebar's Up Next is off, and what it says for a pane with nothing chosen elsewhere
    /// while the sidebar's is on; turning the sidebar's off brings its own back.
    #[test]
    fn the_panes_up_next_is_there_only_while_the_sidebars_is_off() {
        crate::gtk_test::run("the_panes_up_next_is_there_only_while_the_sidebars_is_off", || {
            let app = adw::Application::builder().application_id("dk.hviid.cera.test.calendar.pane.up-next").build();
            let _ = app.register(gtk::gio::Cancellable::NONE);
            let window = CalendarWindow::new(&app);
            window.window().set_default_size(1400, 800);
            window.present();
            window.show_day(jiff::Zoned::now().date());
            set_shown(&window, true, false);
            crate::gtk_test::spin(std::time::Duration::from_millis(400));
            let title = |window: &CalendarWindow| window.pane().holder.first_child().and_downcast::<adw::StatusPage>().map(|page| page.title().to_string());
            SIDEBAR_UP_NEXT.with(|on| on.set(Some(false)));
            up_next_changed(&window);
            assert_eq!(title(&window).as_deref(), Some(words::NOTHING_MORE_TODAY), "the pane's own Up next, with the sidebar's off");
            SIDEBAR_UP_NEXT.with(|on| on.set(Some(true)));
            up_next_changed(&window);
            assert_eq!(title(&window).as_deref(), Some(words::DETAILS), "the sidebar's is the one Up Next now");
            SIDEBAR_UP_NEXT.with(|on| on.set(Some(false)));
            up_next_changed(&window);
            assert_eq!(title(&window).as_deref(), Some(words::NOTHING_MORE_TODAY));
            SIDEBAR_UP_NEXT.with(|on| on.set(None));
            window.window().close();
        });
    }

    /// The zone line says the event's zone, and both where it ends in another.
    #[test]
    fn the_zone_line_says_each_ends_zone() {
        let copenhagen = jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone");
        let tokyo = jiff::tz::TimeZone::get("Asia/Tokyo").expect("a zone");
        let at = |hour, zone: &jiff::tz::TimeZone| jiff::civil::date(2027, 2, 1).at(hour, 0, 0, 0).to_zoned(zone.clone()).expect("a time");
        let one = When::Timed { start: at(10, &copenhagen), end: at(11, &copenhagen) };
        assert_eq!(zone_words(&one), Some(("Copenhagen".to_owned(), "Time Zone".to_owned())));
        let flight = When::Timed { start: at(10, &copenhagen), end: at(23, &tokyo) };
        assert_eq!(zone_words(&flight).map(|(words, _)| words), Some("Copenhagen to Tokyo".to_owned()));
        let day = When::AllDay { first: jiff::civil::date(2027, 2, 1), last: jiff::civil::date(2027, 2, 1) };
        assert_eq!(zone_words(&day), None, "an all-day event has no zone");
    }
}
