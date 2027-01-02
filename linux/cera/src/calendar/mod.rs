//! The Calendar window (DESIGN.md, "The Calendar window"; `docs/design/gnome.md`, 3.3): `AdwOverlaySplitView` with
//! the sidebar (the mini month, then each account's calendars with their checks) and the grid (Day, Week, Month, Year,
//! and Agenda in Week's, Month's and Year's place at most 700sp), every open account's calendars merged. What is not GTK is
//! the core's: the period and its title, the layout, the month's "3 more", the agenda's days (`cera_calendar::view`),
//! the events read from each account's store (`OpenAccount::period`), which calendars show (`calendar::shown`), and
//! the timer that keeps them current (each account's `calendar::Background`, `keep_current`). Events are made and
//! changed in the grid (`drag`), the card and the event's pane (`popover`, `pane`), each change through the core at once and
//! undone with Ctrl+Z (`edit`).

pub mod answers;
mod booking;
mod busy;
mod canvas;
mod drag;
pub(crate) mod drag_out;
mod edit;
mod event_menu;
mod export;
mod fields;
mod following;
mod import;
#[cfg(test)]
mod header_tests;
#[cfg(test)]
mod month_tests;
#[cfg(test)]
mod new_event_tests;
#[cfg(test)]
mod start_tests;
pub mod goto;
mod invitations;
mod invitee;
mod line;
pub mod manage;
mod marks;
mod meet;
mod pane;
mod people;
mod placeholder;
mod popover;
mod properties;
mod quick;
mod reminders;
mod repeat;
mod search;
mod series;
mod share;
mod sidebar;
mod step_title;
mod style;
mod up_next;
mod views;
mod when;
pub mod with_mail;
mod year;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_calendar::layout;
use cera_calendar::recurrence::When;
use cera_calendar::view::{Period, View, event_of, mini_month};
use cera_core::calendar::shown::{FILE as SHOWN_FILE, Shown};
use cera_core::calendar::{Background, CalendarInfo, CalendarSettings, EventOccurrence, HeldBack, Wants, Windows};
use cera_core::core::{Account, OpenAccount};
use cera_core::one_list::Here;
use cera_core::views::live::Held;
use gtk::{gdk, gio, glib};
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

use crate::goto::{GoTo, Learned, Level};
use crate::model::{Model, label};
use crate::tasks;

pub use style::{STYLE, class as colour_class, colours_changed};

/// One account's calendars, as the window shows them.
#[derive(Clone)]
pub struct Calendars {
    pub account: Account,
    pub open: Arc<OpenAccount>,
    pub calendars: Vec<CalendarInfo>,
}

/// One occurrence shown, with its calendar and where the layout puts it.
#[derive(Clone)]
pub struct Item {
    pub user_id: String,
    pub calendar: CalendarInfo,
    /// Its account's label, with two accounts or more.
    pub whose: Option<String>,
    pub occurrence: EventOccurrence,
    pub laid: layout::Event,
}

impl Inner {
    fn zone(&self) -> TimeZone {
        self.zone.borrow().clone()
    }
}

impl Item {
    /// Its event, the same for every occurrence: its account, calendar and ID.
    pub fn event_key(&self) -> String {
        format!("{}/{}/{}", self.user_id, self.occurrence.calendar_id, self.occurrence.event_id)
    }

    /// This occurrence: its event and when it starts by its rule.
    pub fn key(&self) -> String {
        format!("{}/{}", self.event_key(), self.laid.start)
    }

    /// Declined by the person: hidden unless Show Declined Events is on (DESIGN.md, "Grid"), then faded.
    pub fn declined(&self) -> bool {
        self.occurrence.invited.is_some_and(|invited| invited.answer == Some(cera_core::invitations::Answer::No))
    }
}

/// The window and what it shows; cloning it shares both.
#[derive(Clone)]
pub struct CalendarWindow(Rc<Inner>);

/// A period's read as the window takes it: the items, the problems to say, an event's ID Proton replaced, and whether
/// some calendar showed only what the store holds (`true` for being offline).
type Answer = (Vec<Item>, Vec<String>, Option<(String, String)>, Option<bool>);

/// Closes a popover or the card that edits.
type Closer = Box<dyn Fn()>;

pub struct Inner {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::OverlaySplitView,
    content: adw::ToolbarView,
    /// The content's pages: the grid ("grid") and, with no account open, a page saying so ("none").
    body: gtk::Stack,
    /// The view's lasting holder, the drag's ghost over it, and the drag going on (`drag`).
    host: gtk::Overlay,
    ghost_layer: gtk::Fixed,
    drag: RefCell<Option<drag::Drag>>,
    previous: gtk::Button,
    next: gtk::Button,
    /// Proton's Show Week Numbers, on where any open account has it on.
    week_numbers: Cell<bool>,
    /// The secondary time zone the grids add a ruler for (Proton's setting, where any open account has it on).
    secondary_zone: RefCell<Option<(String, TimeZone)>>,
    /// Each account's calendar settings at Proton (its default calendar), by user ID.
    calendar_settings: RefCell<HashMap<String, CalendarSettings>>,
    /// What Ctrl+Z puts back, the last change last.
    undo: RefCell<cera_core::calendar_edits::UndoStack<edit::Undoable>>,
    /// The event Ctrl+C copied, for Paste.
    copied: RefCell<Option<edit::Copied>>,
    /// The main menu's Show One Account, filled with the accounts when there are two or more (`show_sidebar`).
    accounts_menu: gio::Menu,
    /// The occurrence last focused or opened, which the event's commands act on (`Item::key`).
    selected: RefCell<Option<String>>,
    /// The empty time chosen by a click or the keys, in the views' minutes (in Month a day's start for both).
    slot: Rc<Cell<Option<(i64, i64)>>>,
    /// A popover is editing an event: the view is drawn again once it closes, so it stays.
    editing: Cell<bool>,
    /// The event cards open (a popover, a sheet): a restart for an update waits for them.
    cards: Cell<u32>,
    /// The event's pane at the content's end (`pane`).
    pane: pane::Pane,
    /// The busy times of the people being invited, drawn behind the events (`busy`).
    busy: busy::Busy,
    /// The account of the event a popover or the pane edits, and how to close it: closed with its account.
    editing_for: RefCell<Option<(String, Closer)>>,
    render_waiting: Cell<bool>,
    /// The view shown, replaced as the period or the events change.
    shown_view: RefCell<Option<views::Built>>,
    /// The header's title: the period in full where there is room, in shorter words in steps where there is not.
    step_title: step_title::StepTitle,
    /// The window, not the person, is showing or hiding the sidebar.
    placing: Cell<bool>,
    header: adw::HeaderBar,
    toggle: adw::ToggleGroup,
    /// The linked previous, Today and next, in the header, or in the bottom bar's start when the window is tight
    /// (`place_controls`); `nav_slot` is its place in the header.
    nav: gtk::Box,
    nav_slot: gtk::Box,
    /// At most 500sp wide: too narrow for the header to hold the previous, Today and next as well.
    tight: Cell<bool>,
    bottom: gtk::CenterBox,
    sidebar: sidebar::Sidebar,
    /// Up Next in the sidebar (`up_next`), made with the window's parts.
    up_next: RefCell<Option<up_next::UpNext>>,
    model: RefCell<Option<Rc<Model>>>,
    accounts: RefCell<Vec<Calendars>>,
    shown: RefCell<Shown>,
    /// The view the person chose; narrow, Week and Month show as Agenda.
    chosen: Cell<View>,
    anchor: Cell<Date>,
    /// The month the mini month shows: the anchor's, unless its arrows moved it.
    mini: Cell<Date>,
    narrow: Cell<bool>,
    /// The toggle group is in the bottom bar (at most 1000sp).
    folded: Cell<bool>,
    items: RefCell<Vec<Item>>,
    /// Counts the reads, so an older one's answer is dropped.
    generation: Cell<u64>,
    /// The read the window wants, as the core's reads ask it (`calendar::while_wanted`): an older one fetches no more.
    wanted: Arc<std::sync::atomic::AtomicU64>,
    /// The last read whose answer was drawn, and the days it read (the period's and the mini month's): what
    /// `items` holds, so a step inside them is drawn at once.
    answered: Cell<u64>,
    covered: Cell<Option<(Date, Date)>>,
    /// The days the newest read asks for: an older read's answer for the same days is drawn while the newest is on its
    /// way, so rings faster than a read never leave the window without an answer.
    asked: Cell<Option<(Date, Date)>>,
    /// Said in the header while a period the window holds nothing of is read, after a moment.
    loading: adw::Spinner,
    /// "Updating…" beside it: the days shown are the store's and Proton is asked for newer, slowly (caching step 4).
    updating: crate::states::Updating,
    watching: RefCell<Vec<tokio::task::AbortHandle>>,
    goto: Rc<GoTo>,
    learned: Rc<Learned>,
    /// Each occurrence's widget in the view shown, for its popover.
    buttons: RefCell<HashMap<String, gtk::Widget>>,
    /// An occurrence to open the popover of once it shows (Go To's Open), and whether its title is to be typed (an
    /// event just made).
    open_after: RefCell<Option<(String, Date)>>,
    /// The next drawing follows a read just done.
    fresh: Cell<bool>,
    /// The person's zone, the system's, followed while the window is open.
    zone: RefCell<TimeZone>,
    week_start: Cell<Weekday>,
    /// The toggle group is being set by the window, not the person.
    quiet: Cell<bool>,
    /// The time grid's scroll, kept while the same period is drawn again.
    scroll: Cell<Option<(Period, f64)>>,
    /// The store's watch rang: when the first ring of this burst came, and the read waiting for the burst to end.
    ring_first: Cell<Option<std::time::Instant>>,
    ring_timer: RefCell<Option<glib::SourceId>>,
    /// When the Invitations row last read on a ring, and whether a read waits for its turn.
    invitations_read: Cell<Option<std::time::Instant>>,
    invitations_waiting: Cell<bool>,
    /// The invitations waiting for an answer, which the Invitations row lists.
    invitations: RefCell<Vec<Item>>,
    /// The search's finds are in the grid's place (`search`): the grid is not drawn until it closes.
    searching: Cell<bool>,
    /// The grid has had the focus once: a window never opens with it in the search field (DESIGN.md, "Search").
    grid_focused: Cell<bool>,
    /// The person has pressed a key or clicked in the window since it opened: until then the focus is the grid's, and
    /// no event is selected however GTK moved the focus as the window filled (the calendar review's finding 6).
    acted: Cell<bool>,
    /// The steps from period to period: a quick run asks Proton only for the period it stops on
    /// (`cera_core::calendar::Steps`).
    steps: cera_core::calendar::Steps,
    /// What the person last did in the window was with the pointer (a click, a touch), not a key: a card opened by a
    /// click shows no focus ring (`:focus-visible` is the keyboard's).
    by_pointer: Cell<bool>,
    /// Tab and Shift+Tab between the sidebar and the grid (`areas`).
    areas: crate::areas::Areas,
    /// Says the period shows only what this computer holds, Proton out of reach (R3 of the robustness review).
    notice: crate::states::NoticeBanner,
    /// While offline: the check, every few seconds and asking nothing, for the account to be back, to read again.
    back_online: RefCell<Option<glib::SourceId>>,
    /// When the calendars were last listed: the window lists them again when it comes back into use after a while.
    listed_at: Cell<Option<std::time::Instant>>,
}

thread_local! {
    /// The Calendar window while it is open, for Go To's events from the Mail window.
    static OPEN: RefCell<Option<CalendarWindow>> = const { RefCell::new(None) };
}

/// The Calendar window, while one is open.
pub fn open_window() -> Option<CalendarWindow> {
    OPEN.with(|open| open.borrow().clone())
}

/// A time of day as the desktop's clock shows it ("14:30" or "2:30 PM").
pub fn clock_text(time: jiff::civil::Time) -> String {
    views::clock(time)
}

/// Today in the person's zone.
pub fn today(zone: &TimeZone) -> Date {
    jiff::Timestamp::now().to_zoned(zone.clone()).date()
}

/// The person's zone: the system's, as GNOME's clock shows it.
pub fn zone() -> TimeZone {
    TimeZone::system()
}

/// How long after its last listing the window lists the calendars again when it comes back into use.
const RELIST_AFTER: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// How often a ring reads the Invitations row again at most.
const INVITATIONS_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

/// The locale's month and weekday names (`LC_TIME`), which the header's title is written in; English where the C
/// library has none.
pub fn date_names() -> &'static cera_calendar::view::DateNames {
    static NAMES: std::sync::OnceLock<cera_calendar::view::DateNames> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names = cera_calendar::view::DateNames::default();
        // SAFETY: nl_langinfo reads the C library's locale data, set as GTK started; each item is a string, copied at
        // once.
        let read = |item: libc::nl_item| {
            let text = unsafe { libc::nl_langinfo(item) };
            (!text.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().trim().to_owned()).filter(|text| !text.is_empty())
        };
        let months = [libc::MON_1, libc::MON_2, libc::MON_3, libc::MON_4, libc::MON_5, libc::MON_6, libc::MON_7, libc::MON_8, libc::MON_9, libc::MON_10, libc::MON_11, libc::MON_12];
        let short = [libc::ABMON_1, libc::ABMON_2, libc::ABMON_3, libc::ABMON_4, libc::ABMON_5, libc::ABMON_6, libc::ABMON_7, libc::ABMON_8, libc::ABMON_9, libc::ABMON_10, libc::ABMON_11, libc::ABMON_12];
        for (index, (month, short)) in months.into_iter().zip(short).enumerate() {
            if let Some(name) = read(month) {
                names.months[index] = name;
            }
            if let Some(name) = read(short) {
                names.short_months[index] = name;
            }
        }
        // The C library's days start on Sunday; the core's on Monday.
        let days = [libc::ABDAY_2, libc::ABDAY_3, libc::ABDAY_4, libc::ABDAY_5, libc::ABDAY_6, libc::ABDAY_7, libc::ABDAY_1];
        for (index, day) in days.into_iter().enumerate() {
            if let Some(name) = read(day) {
                names.short_weekdays[index] = name;
            }
        }
        let full = [libc::DAY_2, libc::DAY_3, libc::DAY_4, libc::DAY_5, libc::DAY_6, libc::DAY_7, libc::DAY_1];
        for (index, day) in full.into_iter().enumerate() {
            if let Some(name) = read(day) {
                names.weekdays[index] = name;
            }
        }
        names
    })
}

/// The locale's first day of the week (`LC_TIME`), as GNOME Calendar reads it; Monday where it cannot be read.
pub fn locale_week_start() -> Weekday {
    #[cfg(target_env = "gnu")]
    {
        // glibc's `_NL_TIME_WEEK_1STDAY` and `_NL_TIME_FIRST_WEEKDAY`, which the libc crate does not name.
        const WEEK_1STDAY: libc::nl_item = 0x2_0066;
        const FIRST_WEEKDAY: libc::nl_item = 0x2_0068;
        // SAFETY: nl_langinfo reads the C library's locale data, set as GTK started; the first item is a number in the
        // pointer's place (glibc's union), the second a string whose first byte is a number.
        let (origin, first) = unsafe {
            let origin = libc::nl_langinfo(WEEK_1STDAY) as usize as u32;
            let first = libc::nl_langinfo(FIRST_WEEKDAY);
            (origin, if first.is_null() { 1 } else { i32::from(*first.cast::<u8>()) })
        };
        let week_1stday = match origin {
            19_971_130 => 0,
            19_971_201 => 1,
            _ => return Weekday::Monday,
        };
        // Days from Sunday.
        match (week_1stday + first - 1).rem_euclid(7) {
            0 => Weekday::Sunday,
            6 => Weekday::Saturday,
            _ => Weekday::Monday,
        }
    }
    #[cfg(not(target_env = "gnu"))]
    Weekday::Monday
}

/// What follows a window's read once its answer is back (`CalendarWindow::read_then`).
type AfterRead = Box<dyn FnOnce(&CalendarWindow)>;

impl CalendarWindow {
    /// The window's widget name, by which a test finds it.
    pub const NAME: &str = "cera-calendar";

    pub fn new(app: &adw::Application) -> Self {
        let toasts = adw::ToastOverlay::new();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Cera Calendar")
            .width_request(360)
            .height_request(294)
            .content(&toasts)
            .build();
        window.set_widget_name(Self::NAME);
        // Its own app in the dock and the window switcher (`dock`).
        crate::dock::group(&window, crate::dock::Own::Calendar);
        // The size it had and maximized if it was; kept again as it changes (`cera_core::windows`).
        crate::window_state::restore(&window, cera_core::windows::Kind::Calendar);
        crate::window_state::follow(&window, cera_core::windows::Kind::Calendar);
        let zone = zone();
        let today = today(&zone);
        // The view kept, on today unless the window was left less than an hour ago (`CalendarPlace::opening`).
        let (view, day) = cera_core::windows::CalendarPlace::opening(crate::window_state::get().inside().calendar.as_ref(), jiff::Timestamp::now(), today);
        let this = Self(Rc::new(Inner {
            window,
            toasts,
            split: adw::OverlaySplitView::builder().min_sidebar_width(240.0).max_sidebar_width(300.0).build(),
            content: adw::ToolbarView::new(),
            body: gtk::Stack::new(),
            host: gtk::Overlay::new(),
            ghost_layer: gtk::Fixed::builder().can_target(false).build(),
            drag: RefCell::default(),
            previous: gtk::Button::builder()
                .icon_name("go-previous-symbolic")
                .tooltip_text(crate::tooltips::calendar("previous", "Previous"))
                .action_name("win.previous")
                .build(),
            next: gtk::Button::builder()
                .icon_name("go-next-symbolic")
                .tooltip_text(crate::tooltips::calendar("next", "Next"))
                .action_name("win.next")
                .build(),
            week_numbers: Cell::new(false),
            secondary_zone: RefCell::new(None),
            calendar_settings: RefCell::default(),
            undo: RefCell::default(),
            copied: RefCell::default(),
            accounts_menu: gio::Menu::new(),
            selected: RefCell::default(),
            slot: Rc::default(),
            editing: Cell::new(false),
            cards: Cell::new(0),
            pane: pane::Pane::new(),
            busy: busy::Busy::default(),
            editing_for: RefCell::default(),
            render_waiting: Cell::new(false),
            shown_view: RefCell::default(),
            step_title: step_title::StepTitle::new(),
            placing: Cell::new(false),
            header: adw::HeaderBar::new(),
            toggle: adw::ToggleGroup::new(),
            nav: gtk::Box::builder().css_classes(["linked"]).build(),
            nav_slot: gtk::Box::new(gtk::Orientation::Horizontal, 0),
            tight: Cell::new(false),
            bottom: gtk::CenterBox::builder().margin_top(6).margin_bottom(6).margin_start(12).margin_end(12).build(),
            sidebar: sidebar::Sidebar::new(),
            up_next: RefCell::new(None),
            model: RefCell::default(),
            accounts: RefCell::default(),
            shown: RefCell::new(shown_path().map(|path| Shown::load(&path)).unwrap_or_default()),
            chosen: Cell::new(view),
            anchor: Cell::new(day),
            mini: Cell::new(day),
            narrow: Cell::new(false),
            folded: Cell::new(false),
            items: RefCell::default(),
            generation: Cell::new(0),
            answered: Cell::new(0),
            covered: Cell::new(None),
            asked: Cell::new(None),
            loading: adw::Spinner::builder().visible(false).tooltip_text("Reading the Events").build(),
            updating: crate::states::Updating::new(),
            watching: RefCell::default(),
            goto: GoTo::new(),
            learned: Learned::open("goto.json"),
            buttons: RefCell::default(),
            open_after: RefCell::default(),
            fresh: Cell::new(false),
            zone: RefCell::new(zone),
            week_start: Cell::new(locale_week_start()),
            quiet: Cell::new(false),
            scroll: Cell::new(None),
            ring_first: Cell::new(None),
            ring_timer: RefCell::default(),
            invitations_read: Cell::new(None),
            invitations_waiting: Cell::new(false),
            invitations: RefCell::default(),
            searching: Cell::new(false),
            grid_focused: Cell::new(false),
            acted: Cell::new(false),
            steps: cera_core::calendar::Steps::default(),
            by_pointer: Cell::new(false),
            areas: crate::areas::Areas::new(),
            notice: crate::states::NoticeBanner::new(cera_core::states::Window::Calendar),
            back_online: RefCell::default(),
            wanted: Arc::default(),
            listed_at: Cell::new(None),
        }));
        this.build();
        this.add_actions(app);
        // The period's frame, its title and the mini month at once, with no data: the events come once read.
        {
            let inner = this.inner();
            let mini = mini_month(inner.mini.get(), inner.week_start.get());
            inner.sidebar.set_month(&mini, &this.period(), today, inner.week_numbers.get());
        }
        this.render();
        // The pane as the person left it in the view it opens on, once the window has its width (the breakpoints say
        // whether it would lie over the grid).
        {
            let weak = this.downgrade();
            this.0.window.connect_map(move |_| {
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(this) = CalendarWindow::upgrade(&weak) {
                        pane::view_changed(&this);
                    }
                });
            });
        }
        OPEN.with(|open| open.replace(Some(this.clone())));
        {
            let this = this.clone();
            this.0.window.clone().connect_close_request(move |_| {
                // When it was left, so a window opened again within the hour lands where it was.
                this.keep_place();
                pane::closing(&this);
                this.stop_following();
                OPEN.with(|open| open.replace(None));
                glib::Propagation::Proceed
            });
        }
        this
    }

    fn inner(&self) -> &Inner {
        &self.0
    }

    /// A reference that does not keep the window alive, for what a widget of its own holds.
    pub fn downgrade(&self) -> std::rc::Weak<Inner> {
        Rc::downgrade(&self.0)
    }

    /// The window `weak` was made from, while it is open.
    pub fn upgrade(weak: &std::rc::Weak<Inner>) -> Option<Self> {
        weak.upgrade().map(Self)
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.0.window
    }

    pub fn present(&self) {
        self.0.window.present();
    }

    /// The window's parts: the sidebar's header and content, the content's header with the period and the views'
    /// toggle group, the breakpoints.
    fn build(&self) {
        let inner = self.inner();
        let menu = gio::Menu::new();
        let windows = gio::Menu::new();
        windows.append(Some("Mail"), Some("app.mail"));
        windows.append(Some("Contacts"), Some("app.contacts"));
        menu.append_section(None, &windows);
        let finding = gio::Menu::new();
        // The window's own search (question 4: Search Events where the other windows have Search Mail), and Go to Date….
        finding.append(Some("Search Events"), Some("win.find-events"));
        finding.append(Some("Go to Date…"), Some("win.go-to-date"));
        menu.append_section(None, &finding);
        // View: Up Next in the sidebar (D-0072), a check; GNOME's window has no View menu, so it is the main menu's.
        let viewing = gio::Menu::new();
        viewing.append(Some("Show Up Next"), Some("win.show-up-next"));
        menu.append_section(None, &viewing);
        let calendars = gio::Menu::new();
        // This computer's reminders (D-0082): a new one at the time chosen, made at once with its popover open.
        calendars.append(Some(cera_calendar::reminders::words::NEW_REMINDER), Some("win.new-reminder"));
        calendars.append(Some("Show All Calendars"), Some("win.show-all-calendars"));
        let adding = gio::Menu::new();
        adding.append(Some("New Calendar…"), Some("win.new-calendar"));
        adding.append(Some("Subscribe to Calendar…"), Some("win.subscribe-calendar"));
        adding.append(Some("Add Holidays…"), Some("win.add-holidays"));
        calendars.append_submenu(Some("Add Calendar"), &adding);
        calendars.append(Some("Import…"), Some("win.import-events"));
        menu.append_section(None, &calendars);
        menu.append_section(None, &inner.accounts_menu);
        // The hours' zoom row, in Day and Week only: the section is filled each time the menu opens.
        let hours_section = gio::Menu::new();
        menu.append_section(None, &hours_section);
        let about = gio::Menu::new();
        about.append(Some("Refresh"), Some("app.refresh"));
        about.append(Some("Preferences…"), Some("app.preferences"));
        about.append(Some("Keyboard Shortcuts"), Some("win.show-shortcuts"));
        about.append(Some("About Cera"), Some("win.about"));
        about.append(Some("Quit Cera"), Some("app.quit"));
        menu.append_section(None, &about);
        let menu_button = gtk::MenuButton::builder().icon_name("open-menu-symbolic").primary(true).tooltip_text("Main Menu").build();
        {
            // A popover menu keeps a custom child only until its model is next refilled, and the hours' row depends on
            // the view: so the popover is made again each time the menu opens, as Mail's text size menu is.
            let this = self.clone();
            menu_button.set_create_popup_func(move |button| {
                hours_section.remove_all();
                let has = this.has_hours();
                if has {
                    let item = gio::MenuItem::new(None, None);
                    item.set_attribute_value("custom", Some(&"hours-zoom".to_variant()));
                    hours_section.append_item(&item);
                }
                let popover = gtk::PopoverMenu::from_model(Some(&menu));
                if has {
                    popover.add_child(&this.hours_row(), "hours-zoom");
                }
                button.set_popover(Some(&popover));
            });
        }
        // The pair of the search button and the sidebar's toggle has two places: the start of this header, the window's top
        // left, and the start of the content's header while the sidebar is hidden (`search`).
        let slots = crate::search_toggle::Slots::new();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.set_show_title(false);
        sidebar_header.pack_start(&slots.sidebar);
        sidebar_header.pack_end(&slots.sidebar_end);
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(inner.sidebar.widget()));
        inner.up_next.replace(Some(up_next::UpNext::new(inner.sidebar.up_next().clone())));
        inner.split.set_sidebar(Some(&sidebar_toolbar));
        {
            let this = self.clone();
            inner.sidebar.on_day(move |date| this.go_to_date(date));
            let this = self.clone();
            inner.sidebar.on_invitations(move |at| invitations::show(&this, at));
            let this = self.clone();
            inner.sidebar.on_month(move |date| {
                this.inner().mini.set(date);
                this.read();
            });
        }

        let show_sidebar = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text(crate::tooltips::calendar("sidebar", "Show Sidebar"))
            .build();
        inner.split.bind_property("show-sidebar", &show_sidebar, "active").bidirectional().sync_create().build();
        // The sidebar shown or hidden by the person (the toggle, F9, Go To) is kept for the next start, as Mail's and
        // Contacts' are (`windows.json`); the window's own placing of it, and the overlay of a folded window, are not.
        {
            let this = self.clone();
            inner.split.connect_show_sidebar_notify(move |split| {
                if !this.inner().placing.get() && !split.is_collapsed() {
                    crate::window_state::keep_sidebar(cera_core::windows::Kind::Calendar, split.shows_sidebar());
                }
            });
            let this = self.clone();
            inner.split.connect_collapsed_notify(move |_| this.place_sidebar_as_kept());
            self.place_sidebar_as_kept();
        }
        // The header, start to end (DESIGN.md, "The Calendar window"): the search button and the sidebar's toggle, a pair
        // in the window's top left that is here while the sidebar is hidden (`slots`), New Event (what the header's
        // window creates sits at its start), the linked previous, Today and next; the period, in full where there is room and in steps where there is not; the views'
        // toggle group and the main menu while the sidebar is hidden.
        inner.header.pack_start(&slots.next);
        quick::attach(self);
        let today_button = gtk::Button::builder()
            .label("Today")
            .tooltip_text(crate::tooltips::calendar("today", "Today"))
            .action_name("win.today")
            .build();
        inner.nav.append(&inner.previous);
        inner.nav.append(&today_button);
        inner.nav.append(&inner.next);
        inner.nav_slot.append(&inner.nav);
        inner.header.pack_start(&inner.nav_slot);
        inner.header.pack_start(&inner.loading);
        inner.header.pack_start(inner.updating.widget());
        crate::refresh::show_in(&inner.updating);
        inner.header.set_title_widget(Some(&inner.step_title));
        inner.header.pack_end(&slots.next_end);
        // The pane's Details toggle, between the views and the main menu.
        inner.header.pack_end(inner.pane.toggle());
        inner.header.pack_end(&inner.toggle);
        inner.toggle.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("View")]);
        self.fill_toggle();
        {
            let this = self.clone();
            inner.toggle.connect_active_name_notify(move |toggle| {
                if this.inner().quiet.get() {
                    return;
                }
                let view = match toggle.active_name().as_deref() {
                    Some("day") => View::Day,
                    Some("month") => View::Month,
                    Some("year") => View::Year,
                    _ => View::Week,
                };
                this.set_view(view);
            });
        }
        inner.content.add_top_bar(&inner.header);
        inner.content.add_top_bar(inner.notice.widget());
        {
            let weak = Rc::downgrade(&self.0);
            inner.notice.follow(move || {
                weak.upgrade().map(|inner| inner.accounts.borrow().iter().map(|calendars| Arc::clone(&calendars.open)).collect()).unwrap_or_default()
            });
        }
        search::attach(self, slots, &menu_button, &show_sidebar);
        inner.content.add_bottom_bar(&inner.bottom);
        inner.content.set_reveal_bottom_bars(false);
        inner.host.add_overlay(&inner.ghost_layer);
        inner.host.set_measure_overlay(&inner.ghost_layer, false);
        inner.host.set_clip_overlay(&inner.ghost_layer, true);
        let none = crate::states::page("x-office-calendar-symbolic", "No Accounts", Some("Sign in to a Proton account from the Mail window."));
        inner.body.add_named(&inner.host, Some("grid"));
        inner.body.add_named(&none, Some("none"));
        pane::attach(self, &inner.body);
        inner.content.set_content(Some(inner.pane.split()));
        drag::attach(self);
        inner.split.set_content(Some(&inner.content));
        inner.toasts.set_child(Some(&inner.split));
        // What the person last did, by the keys or the pointer, seen before anything takes it.
        {
            let input = gtk::EventControllerLegacy::new();
            input.set_propagation_phase(gtk::PropagationPhase::Capture);
            let weak = Rc::downgrade(&self.0);
            input.connect_event(move |_, event| {
                if let Some(inner) = weak.upgrade() {
                    match event.event_type() {
                        gdk::EventType::ButtonPress | gdk::EventType::TouchBegin => {
                            inner.acted.set(true);
                            inner.by_pointer.set(true);
                        }
                        gdk::EventType::KeyPress => {
                            inner.acted.set(true);
                            inner.by_pointer.set(false);
                        }
                        _ => {}
                    }
                }
                glib::Propagation::Proceed
            });
            inner.window.add_controller(input);
        }
        self.set_areas();

        // Bare keys that a field or list may want are the content's, after them: Home for today, Page Up and Page
        // Down for the period.
        let keys = gtk::ShortcutController::new();
        for (key, action) in [("Home", "win.today"), ("Page_Up", "win.previous"), ("Page_Down", "win.next")] {
            keys.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(gtk::NamedAction::new(action))));
        }
        // The event's keys a field has its own meaning for are the window's, after whatever has the focus (an alert or
        // a toast's button may have left it nowhere); Delete stays the grid's, so it never deletes from the sidebar.
        let after_focus = gtk::ShortcutController::new();
        after_focus.set_propagation_phase(gtk::PropagationPhase::Bubble);
        for name in cera_core::calendar_commands::GRID_KEYS {
            let Some(definition) = cera_core::calendar_commands::definition(name) else { continue };
            for key in definition.linux_keys() {
                let action = format!("win.{name}");
                let shortcut = gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(gtk::NamedAction::new(&action)));
                if *name == "delete-event" { keys.add_shortcut(shortcut) } else { after_focus.add_shortcut(shortcut) }
            }
        }
        inner.content.add_controller(keys);
        inner.window.add_controller(after_focus);

        // Each breakpoint says the whole of its state (the last that matches is the one applied): crowded below 1360sp
        // (the sidebar folds while the pane shows), folded at 1000sp, narrow at 700sp, the pane a sheet under 600sp, tight
        // at 500sp (`cera_calendar::pane` holds the pane's widths).
        let below = |width: f64| format!("max-width: {}sp", width - 1.0);
        let at_most = |width: f64| format!("max-width: {width}sp");
        // Narrow, folded, tight, crowded, the pane a sheet.
        type Fold = (bool, bool, bool, bool, bool);
        let steps: [(String, Fold); 5] = [
            (below(cera_calendar::pane::FOLDS_SIDEBAR_BELOW), (false, false, false, true, false)),
            (at_most(cera_calendar::pane::OVERLAYS_BELOW), (false, true, false, true, false)),
            ("max-width: 700sp".to_owned(), (true, true, false, true, false)),
            (below(cera_calendar::pane::SHEET_BELOW), (true, true, false, true, true)),
            ("max-width: 500sp".to_owned(), (true, true, true, true, true)),
        ];
        for (condition, state) in steps {
            let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::parse(&condition).expect("a condition"));
            {
                let this = self.clone();
                breakpoint.connect_apply(move |_| this.fold_to(state));
            }
            // From one breakpoint to the next the first is unapplied before the next applies: the window unfolds only
            // where none applies after it, so a step between two never passes through the wide state (which made the
            // views' group again twice).
            let this = self.clone();
            breakpoint.connect_unapply(move |_| {
                let this = this.clone();
                glib::idle_add_local_once(move || {
                    if this.window().current_breakpoint().is_none() {
                        this.fold_to((false, false, false, false, false));
                    }
                });
            });
            inner.window.add_breakpoint(breakpoint);
        }
        // Back in use after a while: the calendars listed again (one made or deleted elsewhere), as reopening would.
        {
            let this = self.clone();
            inner.window.connect_is_active_notify(move |window| {
                let stale = this.inner().listed_at.get().is_some_and(|at| at.elapsed() >= RELIST_AFTER);
                if window.is_active() && stale {
                    this.relist();
                }
            });
        }
        // The now-line moves, the day turns, and the system's zone is followed (jiff sees a change within its five
        // minute cache): every time is shown again in the new zone, its days read.
        let weak = Rc::downgrade(&self.0);
        let mut day = today(&inner.zone());
        glib::timeout_add_seconds_local(60, move || {
            let Some(inner) = weak.upgrade() else { return glib::ControlFlow::Break };
            let this = CalendarWindow(inner);
            let system = zone();
            if system != this.inner().zone() {
                this.inner().zone.replace(system);
                day = today(&this.inner().zone());
                this.read();
                return glib::ControlFlow::Continue;
            }
            let now = today(&this.inner().zone());
            // An event that ended this minute is drawn quieter: the view is drawn again (its buttons used again).
            let ended = this.inner().shown_view.borrow().as_ref().is_some_and(|view| view.has_one_ended(&this.inner().zone()));
            if now != day || ended {
                day = now;
                this.render();
            } else if let Some(view) = &*this.inner().shown_view.borrow() {
                view.tick();
            }
            // Another app may have changed this computer's reminders (EDS tells of no change): read again.
            reminders::tick(&this);
            glib::ControlFlow::Continue
        });
    }

    /// The toggle group's views: Day, Week, Month and Year; narrow, Day and Agenda. The group is made again only when
    /// the views it offers change (the window narrowing or widening); a switch of view only moves its active toggle.
    ///
    /// Never made again inside its own `notify::active-name`: with the group removed and added to there, the handler
    /// ran again once it returned (with `quiet` already released), made the group again, and so on, at full speed and
    /// growing, with Agenda still on screen (Day pressed from Agenda in a narrow window). With the group left as it is,
    /// the person's choice is heard once.
    fn fill_toggle(&self) {
        let inner = self.inner();
        let toggles: &[(&str, &str, &str)] = if inner.narrow.get() {
            &[("day", "Day", "Day (Ctrl+1)"), ("week", "Agenda", "Agenda (Ctrl+2)")]
        } else {
            &[
                ("day", "Day", "Day (Ctrl+1)"),
                ("week", "Week", "Week (Ctrl+2)"),
                ("month", "Month", "Month (Ctrl+3)"),
                ("year", "Year", "Year (Ctrl+4)"),
            ]
        };
        let held: Vec<String> = (0..inner.toggle.n_toggles()).filter_map(|index| inner.toggle.toggle(index)).map(|toggle| toggle.name().to_string()).collect();
        // Wide and narrow offer different names (four toggles, two), so the names say whether the views changed.
        let rebuild = held.iter().map(String::as_str).ne(toggles.iter().map(|(name, ..)| *name));
        inner.quiet.set(true);
        if rebuild {
            inner.toggle.remove_all();
            for (name, label, tip) in toggles {
                inner.toggle.add(adw::Toggle::builder().name(*name).label(*label).tooltip(*tip).build());
            }
        }
        let active = match self.view() {
            View::Day => "day",
            View::Month => "month",
            View::Year => "year",
            View::Week | View::Agenda => "week",
        };
        if inner.toggle.active_name().as_deref() != Some(active) {
            inner.toggle.set_active_name(Some(active));
        }
        inner.quiet.set(false);
        if rebuild {
            // Never squeezed to "…": the toggle asks for its natural width, and the period's title gives way instead.
            inner.toggle.set_size_request(-1, -1);
            let (_, natural, _, _) = inner.toggle.measure(gtk::Orientation::Horizontal, -1);
            inner.toggle.set_size_request(natural, -1);
        }
    }

    /// The sidebar folded where the window is (`folded`, at most 1000sp), or where it is crowded (below 1360sp) and the
    /// pane shows, so the grid keeps its room between them.
    fn arrange_sidebar_folded(&self, folded: bool) {
        let inner = self.inner();
        let collapsed = folded || pane::crowds(self);
        if inner.split.is_collapsed() != collapsed {
            inner.split.set_collapsed(collapsed);
        }
    }

    /// The sidebar folded or not, now the pane shows or hides.
    pub fn arrange_sidebar(&self) {
        self.arrange_sidebar_folded(self.inner().folded.get());
    }

    /// The pane's state and widgets.
    pub fn pane(&self) -> &pane::Pane {
        &self.inner().pane
    }

    /// The busy times of the people being invited (`busy`).
    pub fn busy(&self) -> &busy::Busy {
        &self.inner().busy
    }

    /// The occurrence selected, where it shows.
    pub fn selected_item(&self) -> Option<Item> {
        let inner = self.inner();
        let key = inner.selected.borrow().clone()?;
        inner.items.borrow().iter().find(|item| item.key() == key).cloned()
    }

    /// An event's card opened (a popover or a sheet), and closed: a restart for an update waits while one is open.
    pub fn card_opened(&self) {
        let cards = &self.inner().cards;
        cards.set(cards.get() + 1);
    }

    pub fn card_closed(&self) {
        let cards = &self.inner().cards;
        cards.set(cards.get().saturating_sub(1));
        crate::restart::changed();
    }

    /// Shows or hides the sidebar as the window decides, which is not the person's choice and is not kept.
    fn place_sidebar(&self, shown: bool) {
        let inner = self.inner();
        inner.placing.set(true);
        inner.split.set_show_sidebar(shown);
        inner.placing.set(false);
    }

    /// The sidebar as the person last left it (`windows.json`; shown until hidden); closed where it overlays.
    fn place_sidebar_as_kept(&self) {
        let inner = self.inner();
        self.place_sidebar(!inner.split.is_collapsed() && crate::window_state::get().layout(cera_core::windows::Kind::Calendar).sidebar_or(true));
    }

    /// The window folded as a breakpoint says: narrow, folded, tight, crowded and the pane a sheet.
    fn fold_to(&self, (narrow, folded, tight, crowded, sheet): (bool, bool, bool, bool, bool)) {
        pane::fold(self, folded, crowded, sheet);
        self.fold(narrow, folded, tight);
    }

    /// Folds the window as its breakpoints say: narrow, the agenda in Week's and Month's place; folded, the sidebar
    /// over the grid and the toggle group in a bottom bar; tight, the previous, Today and next in it too (`place_controls`).
    fn fold(&self, narrow: bool, folded: bool, tight: bool) {
        let inner = self.inner();
        pane::set_folded(self, folded);
        self.arrange_sidebar_folded(folded);
        let moved = inner.folded.replace(folded) != folded;
        let tightened = inner.tight.replace(tight) != tight;
        if moved || tightened {
            self.place_controls();
        }
        if moved {
            inner.content.set_reveal_bottom_bars(folded);
        }
        if inner.narrow.replace(narrow) != narrow {
            self.fill_toggle();
            self.read();
        }
    }

    /// Puts the views' toggle group and the linked previous, Today and next where the width says: wide, both in the
    /// header (the group at its end); folded, the group in the bottom bar's middle; tight, the group at the bottom bar's end
    /// and the stepping controls at its start, so the header keeps the title with its buttons and nothing clips at 360sp.
    fn place_controls(&self) {
        let inner = self.inner();
        let (toggle, nav): (&gtk::Widget, &gtk::Widget) = (inner.toggle.upcast_ref(), inner.nav.upcast_ref());
        let held = |parent: Option<gtk::Widget>, by: &gtk::CenterBox| parent.as_ref() == Some(by.upcast_ref::<gtk::Widget>());
        // Out of wherever they are.
        if toggle.is_ancestor(&inner.header) {
            inner.header.remove(toggle);
        }
        if held(toggle.parent(), &inner.bottom) {
            inner.bottom.set_center_widget(None::<&gtk::Widget>);
            inner.bottom.set_end_widget(None::<&gtk::Widget>);
        }
        if held(nav.parent(), &inner.bottom) {
            inner.bottom.set_start_widget(None::<&gtk::Widget>);
        }
        if nav.parent().is_some_and(|parent| parent == *inner.nav_slot.upcast_ref::<gtk::Widget>()) {
            inner.nav_slot.remove(nav);
        }
        let (folded, tight) = (inner.folded.get(), inner.tight.get());
        if folded && tight {
            inner.bottom.set_start_widget(Some(nav));
            inner.bottom.set_end_widget(Some(toggle));
            inner.nav_slot.set_visible(false);
        } else {
            inner.nav_slot.append(nav);
            inner.nav_slot.set_visible(true);
            if folded {
                inner.bottom.set_center_widget(Some(toggle));
            } else {
                inner.header.pack_end(toggle);
            }
        }
    }

    /// The view shown: the one chosen, or the agenda in Week's, Month's and Year's place when narrow.
    pub fn view(&self) -> View {
        let inner = self.inner();
        match inner.chosen.get() {
            View::Week | View::Month | View::Year | View::Agenda if inner.narrow.get() => View::Agenda,
            chosen => chosen,
        }
    }

    pub fn period(&self) -> Period {
        Period::new(self.view(), self.inner().anchor.get(), self.inner().week_start.get(), i64::from(crate::settings::get().days_per_week))
    }

    /// The secondary time zone's name and zone, where Proton's setting shows one.
    pub fn secondary_zone(&self) -> Option<(String, TimeZone)> {
        self.inner().secondary_zone.borrow().clone()
    }

    fn set_view(&self, view: View) {
        let inner = self.inner();
        if inner.chosen.replace(view) != view || inner.narrow.get() {
            self.fill_toggle();
            self.read();
        }
        // The pane as the person left it in Day, or in the other views.
        pane::view_changed(self);
    }

    /// Shows the day `date`, in the view shown; the mini month follows.
    pub fn go_to_date(&self, date: Date) {
        self.inner().anchor.set(date);
        self.inner().mini.set(date);
        self.read();
    }

    /// Today: the day shown in the view (Day, Week, Month, Year its period), or in Agenda, where the month holds today,
    /// scrolled to its heading; the calendar review's finding 7: Today always does something visible.
    pub fn show_today(&self) {
        let day = today(&self.inner().zone());
        if self.period().contains(day) && self.shown_view().as_ref().is_some_and(views::Built::scroll_to_today) {
            self.follow_today();
            return;
        }
        self.go_to_date(day);
    }

    /// Whether today is in what the window shows: the period holds it and, in Agenda, its heading is in sight.
    fn today_in_view(&self, period: &Period) -> bool {
        period.contains(today(&self.inner().zone()))
            && (period.view != View::Agenda || self.shown_view().as_ref().is_none_or(views::Built::today_in_sight))
    }

    /// Today's button follows what is in sight (the agenda's scroll moved).
    pub fn follow_today(&self) {
        let on = !self.today_in_view(&self.period());
        if let Some(action) = self.inner().window.lookup_action("today").and_downcast::<gio::SimpleAction>() {
            action.set_enabled(on);
        }
    }

    /// Shows the month holding `date` in Month: a click on a month's name in Year.
    pub fn show_month(&self, date: Date) {
        self.inner().chosen.set(View::Month);
        self.fill_toggle();
        self.go_to_date(date);
    }

    /// The day the weeks start on.
    pub fn week_start(&self) -> Weekday {
        self.inner().week_start.get()
    }

    /// Shows the day `date` in Day.
    pub fn show_day(&self, date: Date) {
        self.inner().chosen.set(View::Day);
        self.fill_toggle();
        self.go_to_date(date);
    }

    /// Draws the events read again: the month's room changed.
    pub fn redraw(&self) {
        self.render();
    }

    /// Paints the time grid again with nothing laid out anew (its busy times changed, `busy`), even while a card holds
    /// the view's drawing.
    pub fn draw_grid_again(&self) {
        if let Some(view) = self.shown_view().as_ref() {
            view.paint_again();
        }
    }

    /// Whether the view shown has hours to zoom (Day and Week).
    fn has_hours(&self) -> bool {
        matches!(self.view(), View::Day | View::Week)
    }

    /// Zooms the hours to the step `next` gives, kept on this computer and applied at once (`hours_changed`); no
    /// request goes to Proton.
    pub fn zoom_hours(&self, next: fn(i32) -> i32) {
        if !self.has_hours() {
            return;
        }
        let now = crate::settings::get().calendar_hours;
        let to = next(now);
        if to != now {
            crate::settings::change(|kept| kept.calendar_hours = to);
        }
    }

    /// Show Up Next changed (here, in Preferences or in another window of Cera's): the list is shown or hidden, and the
    /// main menu's check says which.
    pub fn up_next_changed(&self) {
        if let Some(action) = self.inner().window.lookup_action("show-up-next").and_downcast::<gio::SimpleAction>() {
            action.set_state(&crate::settings::get().show_up_next.to_variant());
        }
        if let Some(up_next) = self.inner().up_next.borrow().as_ref() {
            up_next.apply();
        }
        // One Up Next on the screen at a time: the pane's own goes while the sidebar's is on (D-0098).
        pane::up_next_changed(self);
    }

    /// The hours in view changed (here, or in another window of Cera's): the grid takes its new height, keeping the hour
    /// at the pointer or at the view's centre where it is, and the events are drawn again for the room they now have.
    pub fn hours_changed(&self) {
        if let Some(view) = self.inner().shown_view.borrow().as_ref() {
            view.zoom(views::zoom_anchor());
        }
        self.render();
        self.zoom_actions_follow();
    }

    /// The zoom's actions apply where the view has hours, and a step the limit has reached does nothing.
    fn zoom_actions_follow(&self) {
        let now = crate::settings::get().calendar_hours;
        let has = self.has_hours();
        for (name, enabled) in [
            ("zoom-in", cera_core::calendar_zoom::zoom_in(now) != now),
            ("zoom-out", cera_core::calendar_zoom::zoom_out(now) != now),
            ("zoom-reset", now != cera_core::calendar_zoom::DEFAULT_HOURS),
        ] {
            if let Some(action) = self.inner().window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(has && enabled);
            }
        }
    }

    /// The menu's "− 12 hours +" row, as Mail's text size row is: each button is its command's action, with its key in
    /// the tooltip, so the row and the keyboard cannot drift apart.
    fn hours_row(&self) -> gtk::Box {
        let row = gtk::Box::builder()
            .spacing(6)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .halign(gtk::Align::Center)
            .build();
        let hours = crate::settings::get().calendar_hours;
        let words = if hours >= cera_core::calendar_zoom::MAX_HOURS { "24 hours".to_owned() } else { format!("{hours} hours") };
        for (label, action, title, width) in [
            ("−", "win.zoom-out", "Zoom Out (More Hours)", 0),
            (words.as_str(), "win.zoom-reset", "Reset Zoom", 88),
            ("+", "win.zoom-in", "Zoom In (Fewer Hours)", 0),
        ] {
            let name = action.trim_start_matches("win.");
            let button = gtk::Button::builder()
                .label(label)
                .action_name(action)
                .tooltip_text(crate::tooltips::calendar(name, title))
                .width_request(width)
                .css_classes(["flat"])
                .build();
            row.append(&button);
        }
        row
    }

    /// The window's actions and their keys, from the core's table (`cera_core::calendar_commands`).
    fn add_actions(&self, app: &adw::Application) {
        let plain = |name: &str, run: fn(&CalendarWindow)| {
            let action = gio::SimpleAction::new(name, None);
            let this = self.clone();
            action.connect_activate(move |_, _| run(&this));
            self.inner().window.add_action(&action);
        };
        plain("today", |this| this.show_today());
        plain("next", |this| this.go_to_date(this.period().step(true)));
        plain("previous", |this| this.go_to_date(this.period().step(false)));
        plain("view-day", |this| this.set_view(View::Day));
        plain("view-week", |this| this.set_view(View::Week));
        plain("view-month", |this| this.set_view(View::Month));
        plain("view-year", |this| this.set_view(View::Year));
        plain("zoom-in", |this| this.zoom_hours(cera_core::calendar_zoom::zoom_in));
        plain("zoom-out", |this| this.zoom_hours(cera_core::calendar_zoom::zoom_out));
        plain("zoom-reset", |this| this.zoom_hours(|_| cera_core::calendar_zoom::DEFAULT_HOURS));
        plain("next-view", |this| this.set_view(cera_core::calendar_commands::stepped_view(this.view(), true)));
        plain("previous-view", |this| this.set_view(cera_core::calendar_commands::stepped_view(this.view(), false)));
        plain("sidebar", |this| {
            let split = &this.inner().split;
            split.set_show_sidebar(!split.shows_sidebar());
        });
        plain("show-all-calendars", |this| this.show_all_calendars());
        // Show Up Next: a check in the main menu and Go To's command, beside Preferences' switch (D-0072).
        {
            let action = gio::SimpleAction::new_stateful("show-up-next", None, &crate::settings::get().show_up_next.to_variant());
            action.connect_activate(|_, _| crate::settings::change(|kept| kept.show_up_next = !kept.show_up_next));
            self.inner().window.add_action(&action);
        }
        plain("new-calendar", manage::new_calendar);
        plain("subscribe-calendar", |this| manage::subscribe(this, None));
        plain("add-holidays", manage::add_holidays);
        plain("import-events", |this| import::show(this, "", None, None));
        plain("about", |this| crate::mail_window::about(this.window()));
        plain("show-shortcuts", |this| {
            crate::shortcuts::show(this.window(), cera_core::shortcuts::Window::Calendar);
        });
        plain("new-event", quick::open);
        plain("new-reminder", reminders::new_reminder);
        plain("show-reminders", |this| reminders::turn(this, !crate::settings::get().show_reminders));
        plain("join-meeting", meet::join);
        plain("new-booking-page", booking::new_page);
        plain("find-events", search::open);
        plain("go-to-date", CalendarWindow::open_date_mode);
        plain("search-messages", |this| crate::message_mode::open(&this.inner().window));
        plain("undo", edit::undo);
        plain("edit-event", |this| this.with_selected(|this, item| pane::open_at(this, &item, None)));
        // Under 600sp the pane is the event's sheet: the key opens it for the event selected.
        plain("pane", |this| {
            if pane::is_sheet(this) {
                this.with_selected(|this, item| pane::open_at(this, &item, None));
            } else {
                pane::set_shown(this, !pane::is_shown(this), true);
            }
        });
        plain("duplicate-event", |this| this.with_selected(|this, item| edit::duplicate(this, &item)));
        plain("copy-event", |this| this.with_selected(|this, item| edit::copy(this, &item)));
        plain("paste-event", edit::paste);
        // An invitation the person did not organise is removed from their calendar, as the card's button says.
        plain("delete-event", |this| {
            this.with_selected(|this, item| if edit::removable(&item).is_ok() { edit::remove_invitation(this, &item) } else { edit::delete(this, &item) });
        });
        plain("event-earlier", |this| this.with_selected(|this, item| edit::nudge(this, &item, edit::Nudge::Minutes(-15))));
        plain("event-later", |this| this.with_selected(|this, item| edit::nudge(this, &item, edit::Nudge::Minutes(15))));
        plain("event-day-earlier", |this| this.with_selected(|this, item| edit::nudge(this, &item, edit::Nudge::Days(-1))));
        plain("event-day-later", |this| this.with_selected(|this, item| edit::nudge(this, &item, edit::Nudge::Days(1))));
        plain("accept-invitation", |this| this.with_selected(|this, item| this.answer_item(&item, cera_core::invitations::Answer::Yes)));
        plain("maybe-invitation", |this| this.with_selected(|this, item| this.answer_item(&item, cera_core::invitations::Answer::Maybe)));
        plain("decline-invitation", |this| this.with_selected(|this, item| this.answer_item(&item, cera_core::invitations::Answer::No)));
        plain("show-invitation", |this| {
            this.with_selected(|this, item| {
                if let Some(open) = edit::account(this, &item.user_id) {
                    let organizer = item.occurrence.organizer.as_ref().map(|organizer| organizer.email.clone());
                    answers::show_in_mail(open, item.user_id.clone(), item.calendar.id.clone(), item.occurrence.event_id.clone(), organizer);
                }
            });
        });
        // Calendar Settings…, from a calendar row's menu and from Go To: the account's and the calendar's ID as one text.
        let settings = gio::SimpleAction::new("calendar-settings", Some(glib::VariantTy::STRING));
        {
            let this = self.clone();
            settings.connect_activate(move |_, key| {
                if let Some(key) = key.and_then(|key| key.get::<String>())
                    && let Some((user, calendar)) = key.split_once('/')
                {
                    properties::show(&this, user, calendar);
                }
            });
        }
        self.inner().window.add_action(&settings);
        // Show One Account, from the main menu and an account's heading: that account's calendars shown, the others'
        // hidden, as Show Only This Calendar does for one calendar.
        let account_only = gio::SimpleAction::new("show-account-only", Some(glib::VariantTy::STRING));
        {
            let this = self.clone();
            account_only.connect_activate(move |_, user| {
                if let Some(user) = user.and_then(|user| user.get::<String>()) {
                    let all = this.all_calendar_infos();
                    this.show_as(&all, &|owner, _| owner == user);
                }
            });
        }
        self.inner().window.add_action(&account_only);
        // Delete Calendar…, from a calendar row's menu: Proton's page for it, where the password stays (`manage`).
        let delete = gio::SimpleAction::new("delete-calendar", Some(glib::VariantTy::STRING));
        {
            let this = self.clone();
            delete.connect_activate(move |_, key| {
                if let Some(key) = key.and_then(|key| key.get::<String>())
                    && let Some((user, calendar)) = key.split_once('/')
                    && let Some((_, found)) = this.all_calendar_infos().into_iter().find(|(owner, found)| owner == user && found.id == calendar)
                {
                    manage::delete_at_proton(&this, user, &found);
                }
            });
        }
        self.inner().window.add_action(&delete);
        // Export…, from a calendar row's menu: the account's and the calendar's ID as one text (`export`).
        let export = gio::SimpleAction::new("export-calendar", Some(glib::VariantTy::STRING));
        {
            let this = self.clone();
            export.connect_activate(move |_, key| {
                if let Some(key) = key.and_then(|key| key.get::<String>())
                    && let Some((user, calendar)) = key.split_once('/')
                {
                    export::show(&this, user, calendar);
                }
            });
        }
        self.inner().window.add_action(&export);
        // Import…, from a calendar row's menu (the account's and the calendar's ID as one text) or the main menu (an
        // empty text: the first calendar the person may write to) (`import`).
        let import = gio::SimpleAction::new("import-calendar", Some(glib::VariantTy::STRING));
        {
            let this = self.clone();
            import.connect_activate(move |_, key| {
                let key = key.and_then(|key| key.get::<String>()).unwrap_or_default();
                match key.split_once('/') {
                    Some((user, calendar)) => import::show(&this, user, Some(calendar), None),
                    None => import::show(&this, "", None, None),
                }
            });
        }
        self.inner().window.add_action(&import);
        // An `.ics` dropped on the grid or a calendar row (`import::take_drops`): the row's key, or none, and the file;
        // no file when what was dropped was not an `.ics`.
        let import_file = gio::SimpleAction::new("import-file", Some(&<(String, String)>::static_variant_type()));
        {
            let this = self.clone();
            import_file.connect_activate(move |_, value| {
                let Some((key, uri)) = value.and_then(|value| value.get::<(String, String)>()) else { return };
                if uri.is_empty() {
                    this.toast(cera_core::calendar_sheets::ONLY_ICS);
                    return;
                }
                let file = gio::File::for_uri(&uri);
                match key.split_once('/') {
                    Some((user, calendar)) => import::show(&this, user, Some(calendar), Some(file)),
                    None => import::show(&this, "", None, Some(file)),
                }
            });
        }
        self.inner().window.add_action(&import_file);
        import::take_drops(&self.inner().host, String::new());
        // Contacts dragged from the Contacts window onto the grid: a new event with them (`with_mail`).
        with_mail::take_contacts_on_grid(self);
        // Share…, from a calendar row's menu: the account's and the calendar's ID as one text (`share`).
        let share = gio::SimpleAction::new("share-calendar", Some(glib::VariantTy::STRING));
        {
            let this = self.clone();
            share.connect_activate(move |_, key| {
                if let Some(key) = key.and_then(|key| key.get::<String>())
                    && let Some((user, calendar)) = key.split_once('/')
                {
                    share::show(&this, user, calendar);
                }
            });
        }
        self.inner().window.add_action(&share);
        plain("go-to", |this| {
            if this.inner().goto.is_open() {
                this.inner().goto.close();
            } else {
                this.go_to("");
            }
        });
        crate::keys::bind(app);
    }

    /// Shows the calendars of `model`'s open accounts: their lists asked for (kept a while by the core), then the
    /// period read.
    pub fn show(&self, model: Rc<Model>) {
        let inner = self.inner();
        inner.model.replace(Some(Rc::clone(&model)));
        let open = model.open_accounts();
        self.forget_closed(&open);
        if open.is_empty() {
            crate::application::ready(crate::application::Opens::Calendar, false);
            // Nothing left to read: the watches stop, the sidebar empties.
            self.stop_following();
            self.show_sidebar();
            inner.body.set_visible_child_name("none");
            return;
        }
        inner.body.set_visible_child_name("grid");
        let this = self.clone();
        tasks::run(
            async move {
                let mut found = Vec::new();
                let mut week_start = None;
                let mut settings = HashMap::new();
                for (account, open) in open {
                    match open.calendars().await {
                        Ok(calendars) => {
                            week_start = week_start.or(open.week_start().await);
                            // Week numbers and the default calendar; a window without them still shows the calendars.
                            if let Ok(read) = open.calendar_settings().await {
                                settings.insert(account.user_id.clone(), read);
                            }
                            found.push(Ok(Calendars { account, open, calendars }));
                        }
                        Err(error) => found.push(Err((account, error.to_string()))),
                    }
                }
                (found, week_start, settings)
            },
            move |(found, week_start, settings)| {
                this.inner().week_numbers.set(settings.values().any(|settings: &CalendarSettings| settings.week_numbers));
                // The first account (by ID, so it does not change from one look to the next) that shows one.
                let secondary = settings
                    .iter()
                    .filter(|(_, settings)| settings.secondary_zone_shown)
                    .min_by_key(|(user, _)| user.as_str())
                    .and_then(|(_, settings)| settings.secondary_zone.clone())
                    .and_then(|name| TimeZone::get(&name).ok().map(|zone| (name, zone)));
                this.inner().secondary_zone.replace(secondary);
                this.inner().calendar_settings.replace(settings);
                this.listed(found, week_start);
            },
        );
    }

    fn listed(&self, found: Vec<Result<Calendars, (Account, String)>>, week_start: Option<Weekday>) {
        let inner = self.inner();
        inner.listed_at.set(Some(std::time::Instant::now()));
        // Proton's, else the system's: a person who goes back to the system's gets it back.
        inner.week_start.set(week_start.unwrap_or_else(locale_week_start));
        let mut accounts = Vec::new();
        for result in found {
            match result {
                Ok(calendars) => accounts.push(calendars),
                Err((account, error)) => self.toast(&format!("The calendars of {} could not be read: {error}", label(&account))),
            }
        }
        self.stop_following();
        for calendars in &accounts {
            self.watch(Arc::clone(&calendars.open));
        }
        inner.accounts.replace(accounts);
        self.show_sidebar();
        // The booking pages under the calendars: one request per account, kept a few minutes by the core.
        booking::read(self);
        // The period shown first; the Invitations row's half year and Go To's weeks after it, so the window's own
        // read never waits for their fetches of the same calendars.
        self.read_then(Some(Box::new(|this: &CalendarWindow| {
            invitations::read(this);
            // Go To's events, read in the background, so its first opening here finds them.
            if let Some(model) = this.inner().model.borrow().clone() {
                goto::refresh(&model);
            }
        })));
        // The names a line can invite, from the store.
        quick::load_contacts(self);
        crate::application::ready(crate::application::Opens::Calendar, true);
    }

    /// Whether the window has shown what the core has, and with an account open: its calendars listed
    /// (`application::when_open`).
    pub fn shown(&self) -> Option<bool> {
        let inner = self.inner();
        let model = inner.model.borrow();
        let model = model.as_ref()?;
        if !inner.accounts.borrow().is_empty() {
            Some(true)
        } else if model.open_accounts().is_empty() {
            Some(false)
        } else {
            None
        }
    }

    /// Reads the period again whenever the account's store of events changes (a poll, a change): once a burst of rings
    /// (a change written before Proton answers, then with its answer) has been quiet for a moment, and at most
    /// [`cera_core::calendar_window::RING_LONGEST`] after its first ring, so a steady stream of rings still reads.
    fn watch(&self, open: Arc<OpenAccount>) {
        // The account's list to be read again (a calendar Proton no longer has): the window lists them anew.
        let (told, hear) = async_channel::unbounded::<()>();
        let mut list = open.watch_calendar_list();
        let task = tasks::runtime().spawn(async move {
            while list.changed().await.is_ok() {
                if told.send(()).await.is_err() {
                    break;
                }
            }
        });
        self.inner().watching.borrow_mut().push(task.abort_handle());
        let weak = Rc::downgrade(&self.0);
        glib::spawn_future_local(async move {
            while hear.recv().await.is_ok() {
                let Some(inner) = weak.upgrade() else { break };
                CalendarWindow(inner).relist();
            }
        });
        let (sender, receiver) = async_channel::unbounded::<()>();
        let task = tasks::runtime().spawn(async move {
            let Ok(watch) = open.watch_calendar_store().await else { return };
            while watch.next().await.is_ok() {
                if sender.send(()).await.is_err() {
                    break;
                }
            }
        });
        self.inner().watching.borrow_mut().push(task.abort_handle());
        let weak = Rc::downgrade(&self.0);
        glib::spawn_future_local(async move {
            while receiver.recv().await.is_ok() {
                let Some(inner) = weak.upgrade() else { break };
                CalendarWindow(inner).rang();
            }
        });
    }

    /// A ring of the store's watch: the read waiting for the burst to end waits a moment more, never past
    /// [`cera_core::calendar_window::RING_LONGEST`] from the burst's first ring.
    fn rang(&self) {
        let inner = self.inner();
        let now = std::time::Instant::now();
        let first = *inner.ring_first.get().get_or_insert(now);
        inner.ring_first.set(Some(first));
        if let Some(waiting) = inner.ring_timer.borrow_mut().take() {
            waiting.remove();
        }
        let wait = cera_core::calendar_window::ring_wait(now - first);
        let this = self.clone();
        let timer = glib::timeout_add_local_once(wait, move || {
            let inner = this.inner();
            inner.ring_timer.replace(None);
            inner.ring_first.set(None);
            this.read();
            this.read_invitations_on_ring();
            marks::tell(&this);
        });
        inner.ring_timer.replace(Some(timer));
    }

    /// The Invitations row read again after a ring, at most every [`INVITATIONS_EVERY`]: it reads half a year of the
    /// person's calendars, and a change of an invitation is answered on its own path, which reads it at once.
    fn read_invitations_on_ring(&self) {
        let inner = self.inner();
        let since = inner.invitations_read.get().map(|at| at.elapsed());
        match since {
            Some(since) if since < INVITATIONS_EVERY => {
                if inner.invitations_waiting.replace(true) {
                    return;
                }
                let this = self.clone();
                glib::timeout_add_local_once(INVITATIONS_EVERY - since, move || {
                    this.inner().invitations_waiting.set(false);
                    this.inner().invitations_read.set(Some(std::time::Instant::now()));
                    invitations::read(&this);
                });
            }
            _ => {
                inner.invitations_read.set(Some(std::time::Instant::now()));
                invitations::read(self);
            }
        }
    }

    /// Forgets what the window holds of accounts no longer open (signed out by Proton): their changes to undo, their
    /// events and invitations, the event copied from them, and a popover or form open on one of their events, which
    /// closes with a toast naming the account.
    fn forget_closed(&self, open: &[(Account, Arc<OpenAccount>)]) {
        let inner = self.inner();
        let is_open = |user_id: &str| open.iter().any(|(account, _)| account.user_id == user_id);
        inner.undo.borrow_mut().retain(|undo| is_open(&undo.account.user_id));
        if inner.copied.borrow().as_ref().is_some_and(|copied| !is_open(&copied.user_id)) {
            inner.copied.replace(None);
        }
        let gone: Vec<Account> =
            inner.accounts.borrow().iter().filter(|calendars| !is_open(&calendars.account.user_id)).map(|calendars| calendars.account.clone()).collect();
        if gone.is_empty() {
            return;
        }
        // Before the popover closes, so what it waited to save finds no account to save to.
        inner.accounts.borrow_mut().retain(|calendars| is_open(&calendars.account.user_id));
        inner.items.borrow_mut().retain(|item| is_open(&item.user_id));
        let invitations: Vec<Item> = inner.invitations.borrow().iter().filter(|item| is_open(&item.user_id)).cloned().collect();
        self.set_invitations(invitations);
        let editing = inner.editing_for.borrow().as_ref().is_some_and(|(user_id, _)| !is_open(user_id));
        if editing && let Some((_, close)) = inner.editing_for.take() {
            close();
        }
        for account in gone {
            self.toast(&format!("{} was signed out", label(&account)));
        }
        if !open.is_empty() {
            self.render();
        }
    }

    fn stop_following(&self) {
        if let Some(check) = self.inner().back_online.take() {
            check.remove();
        }
        for task in self.inner().watching.borrow_mut().drain(..) {
            task.abort();
        }
    }

    fn show_sidebar(&self) {
        let inner = self.inner();
        let accounts = inner.accounts.borrow();
        let shown = inner.shown.borrow();
        let several = accounts.len() > 1;
        inner.accounts_menu.remove_all();
        if several {
            let each = gio::Menu::new();
            for calendars in accounts.iter() {
                let item = gio::MenuItem::new(Some(&label(&calendars.account)), None);
                item.set_action_and_target_value(Some("win.show-account-only"), Some(&calendars.account.user_id.to_variant()));
                each.append_item(&item);
            }
            inner.accounts_menu.append_submenu(Some("Show One Account"), &each);
        }
        let groups: Vec<sidebar::AccountGroup> = accounts
            .iter()
            .map(|calendars| sidebar::AccountGroup {
                user_id: calendars.account.user_id.clone(),
                heading: several.then(|| label(&calendars.account)),
                calendars: calendars
                    .calendars
                    .iter()
                    .map(|calendar| (calendar.clone(), shown.shows(&calendars.account.user_id, calendar, everywhere())))
                    .collect(),
            })
            .collect();
        drop((accounts, shown));
        let this = self.clone();
        inner.sidebar.show_calendars(
            groups,
            Rc::new(move |user_id: &str, calendar_id: &str, only: bool| this.toggle_calendar(user_id, calendar_id, only)),
        );
    }

    /// Every calendar of every account, with its account's user ID.
    fn all_calendar_infos(&self) -> Vec<(String, CalendarInfo)> {
        self.inner()
            .accounts
            .borrow()
            .iter()
            .flat_map(|calendars| calendars.calendars.iter().map(|calendar| (calendars.account.user_id.clone(), calendar.clone())))
            .collect()
    }

    /// Shows or hides a calendar, or with `only` shows it alone: kept on this computer, or with Show and Hide
    /// Calendars on Every Device written to Proton.
    pub fn toggle_calendar(&self, user_id: &str, calendar_id: &str, only: bool) {
        let all = self.all_calendar_infos();
        let shown = self.inner().shown.borrow().clone();
        let everywhere = everywhere();
        let is = |user: &str, calendar: &CalendarInfo| user == user_id && calendar.id == calendar_id;
        if only {
            self.show_as(&all, &|user, calendar| is(user, calendar));
        } else {
            self.show_as(&all, &|user, calendar| shown.shows(user, calendar, everywhere) != is(user, calendar));
        }
    }

    fn set_calendar(&self, user_id: &str, calendar_id: &str, show: bool) {
        let all = self.all_calendar_infos();
        let shown = self.inner().shown.borrow().clone();
        let everywhere = everywhere();
        self.show_as(&all, &|user, calendar| {
            if user == user_id && calendar.id == calendar_id { show } else { shown.shows(user, calendar, everywhere) }
        });
    }

    fn show_all_calendars(&self) {
        let all = self.all_calendar_infos();
        self.show_as(&all, &|_, _| true);
    }

    /// Shows each of `all` as `wanted` says: the choices kept on this computer for those that change, or with Show
    /// and Hide Calendars on Every Device each change written to Proton (only those Proton shows otherwise), shown at
    /// once and put back with a toast if Proton refuses it.
    fn show_as(&self, all: &[(String, CalendarInfo)], wanted: &dyn Fn(&str, &CalendarInfo) -> bool) {
        if !everywhere() {
            {
                let mut shown = self.inner().shown.borrow_mut();
                for (user, calendar) in all {
                    let now = wanted(user, calendar);
                    if now != shown.is_shown(user, calendar) {
                        shown.set(user, &calendar.id, now);
                    }
                }
            }
            self.calendars_changed();
            return;
        }
        let changes: Vec<(String, String, bool)> = cera_core::calendar::shown::proton_changes(all, wanted)
            .into_iter()
            .map(|(user, calendar, shown)| (user.to_owned(), calendar.id.clone(), shown))
            .collect();
        if changes.is_empty() {
            return;
        }
        self.mark_shown_at_proton(&changes);
        self.calendars_changed();
        let writes: Vec<(String, Arc<OpenAccount>, String, bool)> = changes
            .iter()
            .filter_map(|(user, calendar, shown)| edit::account(self, user).map(|open| (user.clone(), open, calendar.clone(), *shown)))
            .collect();
        let this = self.clone();
        tasks::run(
            async move {
                let mut refused = Vec::new();
                for (user, open, calendar, shown) in writes {
                    if let Err(error) = open.set_calendar_shown(&calendar, shown).await {
                        refused.push((user, calendar, !shown, error.to_string()));
                    }
                }
                refused
            },
            move |refused: Vec<(String, String, bool, String)>| {
                if let Some((_, _, _, why)) = refused.first() {
                    this.toast(&format!("Proton did not show or hide the calendar: {why}"));
                    let back: Vec<(String, String, bool)> = refused.iter().map(|(user, calendar, shown, _)| (user.clone(), calendar.clone(), *shown)).collect();
                    this.mark_shown_at_proton(&back);
                    this.calendars_changed();
                }
            },
        );
    }

    /// Marks calendars shown or hidden at Proton in the window's lists, as written.
    fn mark_shown_at_proton(&self, changes: &[(String, String, bool)]) {
        for calendars in self.inner().accounts.borrow_mut().iter_mut() {
            for calendar in &mut calendars.calendars {
                if let Some((_, _, shown)) = changes.iter().find(|(user, id, _)| *user == calendars.account.user_id && *id == calendar.id) {
                    calendar.shown_at_proton = *shown;
                }
            }
        }
    }

    /// A setting the window follows changed in Preferences (Show Week Numbers at Proton, Show and Hide Calendars on
    /// Every Device), a calendar is gone, or the window is back in use after a while: the calendars and their
    /// settings read again, as the core keeps them, and drawn as they say.
    pub fn relist(&self) {
        let model = self.inner().model.borrow().clone();
        if let Some(model) = model {
            self.show(model);
        }
    }

    fn calendars_changed(&self) {
        if let Some(path) = shown_path()
            && let Err(error) = self.inner().shown.borrow().save(&path)
        {
            glib::g_warning!("cera", "Cera could not keep which calendars show: {error}");
        }
        self.show_sidebar();
        self.read();
        // A calendar shown now starts its own fill (docs/design/caching.md, step 3); the others ask nothing.
        let model = self.inner().model.borrow().clone();
        if let Some(model) = model {
            fill(&model);
        }
    }

    /// How many calendars are hidden.
    fn hidden(&self) -> usize {
        let inner = self.inner();
        let shown = inner.shown.borrow();
        inner
            .accounts
            .borrow()
            .iter()
            .map(|calendars| calendars.calendars.iter().filter(|calendar| !shown.shows(&calendars.account.user_id, calendar, everywhere())).count())
            .sum()
    }

    /// The focus just moved to something the pointer chose (a card opened by a click): its ring is the keyboard's
    /// (`:focus-visible`), so it shows only once a key is pressed (the calendar review's finding 12).
    pub fn focus_without_ring_after_pointer(&self) {
        if self.inner().by_pointer.get() {
            self.inner().window.set_focus_visible(false);
        }
    }

    /// Keeps where the window is, and that it is there now, for the next opening (`CalendarPlace::opening`).
    pub fn keep_place(&self) {
        let inner = self.inner();
        crate::window_state::keep_calendar(cera_core::windows::CalendarPlace::of(inner.chosen.get(), inner.anchor.get(), jiff::Timestamp::now()));
    }

    /// Reads the period shown and the mini month's weeks from each account's store (Proton asked only for weeks not
    /// kept), then draws them. An older read's answer is dropped.
    pub fn read(&self) {
        self.read_then(None);
    }

    /// [`Self::read`], then `then` once this read has come back, drawn or dropped.
    fn read_then(&self, then: Option<AfterRead>) {
        let inner = self.inner();
        let period = self.period();
        // This computer's reminders, read from the system alone, never from Proton (D-0082).
        reminders::read(self);
        // Where the Calendar is, for the next start: the view chosen and the day, never asked of Proton.
        self.keep_place();
        let mini = mini_month(inner.mini.get(), inner.week_start.get());
        inner.sidebar.set_month(&mini, &period, today(&inner.zone()), inner.week_numbers.get());
        self.render_header(&period);
        let first = period.first.min(mini.first);
        let last = period.last().max(mini.last());
        let zone = inner.zone();
        let (Ok(from), Ok(to)) = (first.to_zoned(zone.clone()), last.tomorrow().unwrap_or(last).to_zoned(zone.clone())) else { return };
        let generation = inner.generation.get() + 1;
        inner.generation.set(generation);
        inner.asked.set(Some((first, last)));
        inner.wanted.store(generation, std::sync::atomic::Ordering::Relaxed);
        let wanted = Arc::clone(&inner.wanted);
        // A new period is drawn at once from what the window holds, never the last period's events under its title:
        // a step inside the days last read shows its events, one outside them its empty days, and the read fills
        // them in place; a read of days the window does not hold shows a spinner when it takes more than a moment.
        let drawn = inner.shown_view.borrow().as_ref().map(views::Built::period);
        if drawn != Some(period) {
            self.render();
        }
        let holds = move |covered: Option<(Date, Date)>| covered.is_some_and(|(from, to)| from <= period.first && period.last() <= to);
        // The days shown are the store's: the read still asks Proton for newer, and says "Updating…" if that is slow.
        let began = holds(inner.covered.get());
        if began {
            inner.updating.begin();
        }
        if !holds(inner.covered.get()) {
            let this = self.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                let inner = this.inner();
                if inner.generation.get() == generation && !holds(inner.covered.get()) {
                    inner.loading.set_visible(true);
                }
            });
        }
        let shown = inner.shown.borrow().clone();
        let several = inner.accounts.borrow().len() > 1;
        let reading: Vec<(Calendars, Vec<CalendarInfo>)> = inner
            .accounts
            .borrow()
            .iter()
            .map(|calendars| {
                let visible = calendars.calendars.iter().filter(|calendar| shown.shows(&calendars.account.user_id, calendar, everywhere())).cloned().collect();
                (calendars.clone(), visible)
            })
            .collect();
        // An event just made may still go by an ID of Cera's own that Proton has since replaced: the popover to open
        // finds it by Proton's.
        let waiting_key = inner.open_after.borrow().as_ref().map(|(key, _)| key.clone()).filter(|key| key.contains("/cera-pending-"));
        // A step quickly after another waits a moment before asking Proton; by then a later step has made this read
        // unwanted, and it gives what the store holds (`Steps::settle`). Only a new period is a step: a read of the
        // same days again (a ring, a change) asks at once.
        let settle = if drawn != Some(period) { inner.steps.settle() } else { std::time::Duration::ZERO };
        let this = self.clone();
        tasks::run(
            async move {
                if !settle.is_zero() {
                    tokio::time::sleep(settle).await;
                }
                let mut items = Vec::new();
                let mut problems = Vec::new();
                let mut renamed = None;
                if let Some(key) = waiting_key {
                    let parts: Vec<&str> = key.splitn(4, '/').collect();
                    if let [user, calendar, event, start] = parts[..]
                        && let Some((calendars, _)) = reading.iter().find(|(calendars, _)| calendars.account.user_id == user)
                        && let Ok(now) = calendars.open.event_id_now(calendar, event).await
                        && now != event
                    {
                        renamed = Some((key.clone(), format!("{user}/{calendar}/{now}/{start}")));
                    }
                }
                // Every account's read at once, each on its own (the core reads an account's calendars at once too).
                let reads: Vec<_> = reading
                    .into_iter()
                    .filter(|(_, visible)| !visible.is_empty())
                    .map(|(calendars, visible)| {
                        let (from, to, visible_read) = (from.clone(), to.clone(), visible.clone());
                        let open = Arc::clone(&calendars.open);
                        let wanted = Arc::clone(&wanted);
                        let still: Arc<dyn Fn() -> bool + Send + Sync> =
                            Arc::new(move || wanted.load(std::sync::atomic::Ordering::Relaxed) == generation);
                        let read = cera_core::calendar::while_wanted(still, async move { open.period_read(&visible_read, &from, &to).await });
                        (calendars, visible, tokio::spawn(read))
                    })
                    .collect();
                // Whether some calendar showed only what the store holds, and whether for being offline.
                let mut held: Option<bool> = None;
                for (calendars, visible, read) in reads {
                    let read = read.await.unwrap_or_else(|error| Err(cera_core::mail::MailError::Sdk(error.to_string())));
                    match read {
                        Ok(read) => {
                            if let Some(why) = &read.held_only {
                                calendars.open.note(why);
                                let offline = matches!(why, cera_core::mail::MailError::Proton(cera_core::problem::Problem::Offline)) || calendars.open.offline();
                                held = Some(held.unwrap_or(false) || offline);
                            }
                            for occurrence in read.occurrences {
                                let Some(calendar) = visible.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
                                let laid = event_of(&occurrence.occurrence.when, &zone);
                                items.push(Item {
                                    user_id: calendars.account.user_id.clone(),
                                    calendar,
                                    whose: several.then(|| label(&calendars.account)),
                                    occurrence,
                                    laid,
                                });
                            }
                        }
                        Err(error) => {
                            if !calendars.open.note(&error) {
                                problems.push(format!("The calendars of {} could not be read: {error}", label(&calendars.account)));
                            }
                        }
                    }
                }
                (items, problems, renamed, held)
            },
            move |read: Answer| {
                let (items, problems, renamed, held) = read;
                if began {
                    this.inner().updating.end();
                }
                if let Some(then) = then {
                    // Once this answer is drawn.
                    let this = this.clone();
                    glib::idle_add_local_once(move || then(&this));
                }
                if let Some((before, now)) = renamed {
                    let mut waiting = this.inner().open_after.borrow_mut();
                    if let Some(open) = waiting.as_mut().filter(|(key, _)| *key == before) {
                        open.0.clone_from(&now);
                    }
                    let mut selected = this.inner().selected.borrow_mut();
                    if selected.as_deref() == Some(before.as_str()) {
                        *selected = Some(now);
                    }
                }
                // An older read's answer is drawn only for the days the newest asks too, and only if nothing newer
                // has been: what it holds is the store's, as fresh as the newest will start from.
                let newest = this.inner().generation.get() == generation;
                let same_days = this.inner().asked.get() == Some((first, last)) && this.inner().answered.get() < generation;
                if !newest && !same_days {
                    return;
                }
                this.inner().answered.set(generation);
                this.inner().covered.set(Some((first, last)));
                this.say_held(held);
                this.inner().loading.set_visible(false);
                if newest {
                    for problem in problems {
                        this.toast(&problem);
                    }
                }
                // Declined invitations are hidden unless Show Declined Events is on (Preferences, Calendar).
                let show_declined = crate::settings::get().show_declined;
                let items: Vec<Item> = items.into_iter().filter(|item| show_declined || !item.declined()).collect();
                goto::seen(&items);
                this.inner().items.replace(items);
                this.inner().fresh.set(true);
                this.render();
                // What the window read is in the store now: Up Next follows it from there (the tray's reading, no request).
                up_next::store_read(&this);
                // What the store holds changed (a poll, a change): the finds are read again.
                if this.inner().searching.get() {
                    search::load(&this);
                }
            },
        );
    }

    /// Says whether the period shows only what this computer holds (`held`: Proton out of reach for some calendar,
    /// `true` for being offline), in the window's one banner rather than a toast for each read; offline, it reads again once the
    /// account is back, checking every few seconds and asking Proton nothing.
    fn say_held(&self, held: Option<bool>) {
        let inner = self.inner();
        let Some(offline) = held else {
            inner.notice.hold(None);
            if let Some(check) = inner.back_online.take() {
                check.remove();
            }
            return;
        };
        inner.notice.hold(Some(if offline { Held::Offline } else { Held::Stopped }));
        if offline && inner.back_online.borrow().is_none() {
            let this = self.clone();
            let check = glib::timeout_add_seconds_local(5, move || {
                let back = this.inner().accounts.borrow().iter().all(|calendars| !calendars.open.offline());
                if !back {
                    return glib::ControlFlow::Continue;
                }
                this.inner().back_online.replace(None);
                this.read_then(None);
                glib::ControlFlow::Break
            });
            inner.back_online.replace(Some(check));
        }
    }

    /// The period's title in the header, in steps where the header is narrow ("Week 50 · 7 to 13 Dec", "7 to 13 Dec",
    /// "Week 50"), the long one ("Week 50, December 2026") its tooltip and what a screen reader says.
    fn render_header(&self, period: &Period) {
        let inner = self.inner();
        let numbers = inner.week_numbers.get();
        let steps = period.title_steps(today(&inner.zone()), numbers, date_names());
        let long = period.title(numbers, date_names());
        inner.step_title.set(steps, &long);
        let enable = |name: &str, on: bool| {
            if let Some(action) = inner.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        enable("today", !self.today_in_view(period));
        enable("show-all-calendars", self.hidden() > 0);
    }

    /// Draws the period with the events read; while a popover or the pane edits an event, once it closes.
    fn render(&self) {
        let inner = self.inner();
        if inner.editing.get() {
            inner.render_waiting.set(true);
            return;
        }
        // The search's finds are in the grid's place: the grid is drawn once the search closes.
        if inner.searching.get() {
            return;
        }
        let period = self.period();
        self.render_header(&period);
        // The people being invited: their busy times for the days now shown, read where these are other days (a store
        // change draws the same days and asks nothing).
        busy::follow(self);
        let items = inner.items.borrow().clone();
        let today = today(&inner.zone());
        // The mini month's dots: the days with an event.
        let mini = mini_month(inner.mini.get(), inner.week_start.get());
        let events: Vec<layout::Event> = items.iter().map(|item| item.laid).collect();
        inner.sidebar.set_busy(&cera_calendar::view::busy_days(&events, &mini));
        let in_period: Vec<Item> = items.into_iter().filter(|item| touches_period(item, &period)).collect();
        // The time grid's scroll is kept while the same period is drawn again.
        // A view drawn again before its first frame has not scrolled yet: the place it was to scroll to stays.
        let kept = inner.shown_view.borrow().as_ref().and_then(|view| view.scroll.as_ref().filter(|adjustment| adjustment.page_size() > 0.0).map(gtk::Adjustment::value));
        let keep = match (inner.scroll.get(), kept) {
            (Some((before, _)), Some(value)) if before == period => Some(value),
            (Some((before, value)), None) if before == period && value >= 0.0 => Some(value),
            _ => None,
        };
        // The focus, kept where it was: the same occurrence's widget, or the grid.
        // The first time a view is drawn the grid takes the focus, so the arrow keys work at once.
        let in_field = gtk::prelude::GtkWindowExt::focus(&inner.window).is_some_and(|focus| focus.is::<gtk::Text>());
        let first = !inner.grid_focused.replace(true) && !in_field;
        // Until the person acts, nothing is chosen: an event GTK gave the focus to as the window filled (the stack's
        // page shown, the window presented) is not selected, and the grid takes the focus back. Go To's Open and a
        // notification's click choose their event themselves (`open_after`).
        let untouched = !inner.acted.get() && !in_field && inner.open_after.borrow().is_none() && !following::card_open();
        if untouched {
            inner.selected.replace(None);
        }
        // An open card's focus is its own: the grid is drawn behind it ("following").
        let focused = !following::card_open() && (first || untouched || gtk::prelude::GtkWindowExt::focus(&inner.window).is_some_and(|focus| focus.is_ancestor(&inner.host)));
        // Drawn in the view's own parts while the kind of view stays, so nothing else is painted (no frame at
        // midnight, the scroll and focus kept); a new kind of view, or the first, is made.
        let before = inner.shown_view.take();
        let built = views::build(self, &period, &in_period, today, keep, before);
        inner.scroll.set(Some((period, keep.unwrap_or(-1.0))));
        if inner.host.child().as_ref() != Some(&built.widget) {
            inner.host.set_child(Some(&built.widget));
        }
        inner.buttons.replace(built.buttons.clone());
        if focused {
            let selected = inner.selected.borrow().clone();
            match selected.and_then(|key| built.buttons.get(&key).cloned()) {
                Some(button) => {
                    button.grab_focus();
                }
                None => {
                    built.focus_grid();
                }
            }
        }
        built.describe_slot(inner.slot.get());
        inner.shown_view.replace(Some(built));
        self.zoom_actions_follow();
        // Today's button, now the view is there to say whether today is in it (Agenda: scrolled to it or not).
        self.follow_today();
        // A dropped or nudged change's ghost goes once the event shows where it went.
        drag::landed(self, &period, &inner.items.borrow());
        // An open card goes to its event where the grid now shows it, and the pane follows the store.
        following::follow(self);
        pane::follow(self);
        // Go To's Open and a notification's click, once the period asked for is read: the occurrence's popover, or in
        // Month, where it may be among a day's "3 more", its day. It stays asked until the popover shows: the view
        // drawn again before the button is on screen (a second read's answer as the window opens) makes a new button,
        // and the popover goes to that one.
        let fresh = inner.fresh.replace(false);
        let Some((key, date)) = inner.open_after.borrow().clone() else { return };
        let button = inner.buttons.borrow().get(&key).cloned();
        let item = inner.items.borrow().iter().find(|item| item.key() == key).cloned();
        match (button, item) {
            (Some(button), Some(item)) => {
                let this = self.clone();
                // Once the view has its size, so the popover points at the event: a tick comes before the first
                // layout, when the button has none yet and the popover would show at the window's corner.
                button.add_tick_callback(move |button, _| {
                    if !button.is_mapped() || button.width() <= 0 {
                        return glib::ControlFlow::Continue;
                    }
                    let mut waiting = this.inner().open_after.borrow_mut();
                    if waiting.as_ref().is_some_and(|(waited, _)| *waited == item.key()) {
                        waiting.take();
                        drop(waiting);
                        button.grab_focus();
                        popover::show_unasked(&this, &item, button);
                    }
                    glib::ControlFlow::Break
                });
            }
            (None, Some(_)) if fresh && period.view == View::Month => self.show_day(date),
            // Read, and not there (deleted since): nothing to open.
            _ if fresh => {
                inner.open_after.take();
            }
            _ => {}
        }
    }

    /// Tab's areas: the sidebar and the grid, each in sight only while it shows. The grid is entered on the event
    /// last selected, else the empty time chosen (`views::Built::focus_grid`).
    fn set_areas(&self) {
        let inner = self.inner();
        let sidebar = {
            let (shown, held, enter) = (self.clone(), self.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.inner().sidebar.widget().is_mapped()),
                holds: Box::new(move |focus| {
                    let widget = held.inner().sidebar.widget().clone();
                    focus == widget.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&widget)
                }),
                enter: Box::new(move || enter.inner().sidebar.enter()),
            }
        };
        let grid = {
            let (shown, held, enter) = (self.clone(), self.clone(), self.clone());
            crate::areas::Area {
                usable: Box::new(move || shown.inner().host.is_mapped() && shown.inner().shown_view.borrow().is_some()),
                holds: Box::new(move |focus| {
                    let host = &held.inner().host;
                    focus == host.upcast_ref::<gtk::Widget>() || focus.is_ancestor(host)
                }),
                enter: Box::new(move || enter.enter_grid()),
            }
        };
        inner.areas.set(vec![sidebar, grid]);
        inner.areas.install(&inner.window);
    }

    /// The keyboard's focus into the grid: on the event last selected, else the grid itself.
    fn enter_grid(&self) -> bool {
        let inner = self.inner();
        let selected = inner.selected.borrow().clone();
        if let Some(button) = selected.and_then(|key| inner.buttons.borrow().get(&key).cloned())
            && button.is_mapped()
            && button.grab_focus()
        {
            return true;
        }
        match &*inner.shown_view.borrow() {
            Some(view) => view.focus_grid(),
            None => false,
        }
    }

    /// Gives the grid the focus (Escape in the search, a search closed).
    fn focus_grid(&self) {
        if let Some(view) = &*self.inner().shown_view.borrow() {
            view.focus_grid();
        }
    }

    /// The search's finds are in the grid's place, or not any more.
    fn set_searching(&self, searching: bool) {
        self.inner().searching.set(searching);
    }

    /// Shows the event a search found in the grid with its popover open: its week (Year, which has no events to open,
    /// gives way to Week), the popover once it is read.
    fn show_found(&self, item: &Item) {
        let inner = self.inner();
        if inner.chosen.get() == View::Year {
            inner.chosen.set(View::Week);
            self.fill_toggle();
        }
        let date = views::first_day(&item.occurrence.occurrence.when, &inner.zone());
        // The period the event is not in is left for its own, as Go To's Open does.
        inner.anchor.set(date);
        inner.mini.set(date);
        self.open_occurrence(&item.key(), date);
    }

    /// Opens the popover of `item` (an event's occurrence), at its widget.
    pub fn open_item(&self, item: &Item, at: &gtk::Widget) {
        self.select(Some(item.key()));
        popover::show(self, item, at);
    }

    /// Answers the invitation `item` shows as `answer`.
    fn answer_item(&self, item: &Item, answer: cera_core::invitations::Answer) {
        if item.occurrence.invited.is_none() {
            self.toast("You were not invited to this event");
            return;
        }
        let Some(open) = edit::account(self, &item.user_id) else { return };
        answers::answer_telling(open, item.calendar.clone(), item.occurrence.event_id.clone(), (views::title_of(item), answers::organiser_of(item)), answer, |_| {});
    }

    /// The occurrence `key` (`Item::key`) is selected: the event's commands act on it.
    pub fn select(&self, key: Option<String>) {
        // An event selected is the one thing chosen: an empty time chosen before is let go, so its outline is not left
        // drawn over events, and the focus coming back to the grid goes to the event, not to that time.
        if key.is_some() && self.inner().slot.get().is_some() {
            self.set_slot(None);
        }
        self.inner().selected.replace(key);
    }

    /// Runs `then` on the selected occurrence, if it shows; else says there is none.
    fn with_selected(&self, then: impl FnOnce(&CalendarWindow, Item)) {
        let key = self.inner().selected.borrow().clone();
        let item = key.and_then(|key| self.inner().items.borrow().iter().find(|item| item.key() == key).cloned());
        match item {
            Some(item) => then(self, item),
            None => self.toast("Select an event first"),
        }
    }

    /// The occurrence shown as `key`.
    pub fn item(&self, key: &str) -> Option<Item> {
        self.inner().items.borrow().iter().find(|item| item.key() == key).cloned()
    }

    /// Every occurrence shown, as laid.
    pub fn items_snapshot(&self) -> Vec<Item> {
        self.inner().items.borrow().clone()
    }

    /// The button of the occurrence `key` in the grid shown.
    pub fn inner_button(&self, key: &str) -> Option<gtk::Widget> {
        self.inner().buttons.borrow().get(key).cloned()
    }

    /// Gives the grid shown the focus, for the keys (the arrows from an event go on over it).
    pub fn focus_grid_for_keys(&self) -> bool {
        self.shown_view().as_ref().is_some_and(|view| view.focus_grid())
    }

    /// A popover or the pane edits an event, or stopped: the view waits to be drawn again until it stops.
    pub fn set_editing(&self, editing: bool) {
        let inner = self.inner();
        inner.editing.set(editing);
        if !editing {
            inner.editing_for.replace(None);
        }
        if !editing && inner.render_waiting.replace(false) {
            self.render();
        }
        if !editing {
            // A restart for an update waits for the editor to close.
            crate::restart::changed();
        }
    }

    /// A popover or the pane is editing an event now, or a card following its event is open: what a restart for an
    /// update waits for.
    pub fn is_editing(&self) -> bool {
        self.inner().editing.get() || self.inner().cards.get() > 0 || pane::holds(self)
    }

    /// The popover or form just opened edits an event of `user_id`'s account; `close` closes it, should the account
    /// close first.
    pub fn editing_for(&self, user_id: &str, close: impl Fn() + 'static) {
        self.inner().editing_for.replace(Some((user_id.to_owned(), Box::new(close))));
    }

    pub fn host(&self) -> &gtk::Overlay {
        &self.inner().host
    }

    pub fn ghost_layer(&self) -> &gtk::Fixed {
        &self.inner().ghost_layer
    }

    pub fn drag_state(&self) -> &RefCell<Option<drag::Drag>> {
        &self.inner().drag
    }

    pub fn shown_view(&self) -> std::cell::Ref<'_, Option<views::Built>> {
        self.inner().shown_view.borrow()
    }

    /// The arrows ‹ › a drag springs over.
    pub fn arrows(&self) -> (&gtk::Button, &gtk::Button) {
        (&self.inner().previous, &self.inner().next)
    }

    pub fn sidebar_date_at(&self, widget: &gtk::Widget) -> Option<Date> {
        self.inner().sidebar.date_at(widget)
    }

    pub fn slot(&self) -> Rc<Cell<Option<(i64, i64)>>> {
        Rc::clone(&self.inner().slot)
    }

    /// Sets the empty time chosen (the views' minutes), drawn in the grid.
    pub fn set_slot(&self, slot: Option<(i64, i64)>) {
        self.inner().slot.set(slot);
        if let Some(view) = &*self.inner().shown_view.borrow() {
            view.tick();
            view.describe_slot(slot);
        }
    }

    /// Import… with `file`, an `.ics` opened from outside Cera (Files, the dock): the same as one dropped on the grid, so
    /// the calendar is asked, the file read and its count said before anything is added.
    pub fn import_opened(&self, file: &gio::File) {
        let _ = WidgetExt::activate_action(&self.inner().window, "win.import-file", Some(&(String::new(), file.uri().to_string()).to_variant()));
    }

    /// Subscribe to Calendar… with `address` filled in, a `webcal:` link opened from outside Cera (already the `https:`
    /// address): the dialog asks first, and Proton is asked nothing until the person presses Subscribe.
    pub fn subscribe_opened(&self, address: &str) {
        if self.accounts().is_empty() {
            self.toast("Sign in to subscribe to this calendar");
            return;
        }
        manage::subscribe(self, Some(address));
    }

    /// Opens the Invitations list, if any wait (the tray's Invitations item).
    pub fn show_invitations(&self) {
        self.inner().sidebar.open_invitations();
    }

    /// The invitations waiting, as last read.
    pub fn invitations(&self) -> Vec<Item> {
        self.inner().invitations.borrow().clone()
    }

    /// Keeps the invitations waiting and shows their count.
    pub fn set_invitations(&self, items: Vec<Item>) {
        self.inner().sidebar.set_invitations(items.len());
        self.inner().invitations.replace(items);
    }

    pub fn week_numbers(&self) -> bool {
        self.inner().week_numbers.get()
    }

    pub fn calendar_settings_of(&self, user_id: &str) -> Option<CalendarSettings> {
        self.inner().calendar_settings.borrow().get(user_id).cloned()
    }

    pub fn accounts(&self) -> Vec<Calendars> {
        self.inner().accounts.borrow().clone()
    }

    pub fn undo_stack(&self) -> &RefCell<cera_core::calendar_edits::UndoStack<edit::Undoable>> {
        &self.inner().undo
    }

    pub fn copied(&self) -> &RefCell<Option<edit::Copied>> {
        &self.inner().copied
    }

    /// The calendar row last chosen in the sidebar, as `user ID/calendar ID`.
    pub fn chosen_calendar(&self) -> Option<String> {
        self.inner().sidebar.chosen()
    }

    /// Whether the account's calendar shows in the window now.
    pub fn is_shown(&self, user_id: &str, calendar: &CalendarInfo) -> bool {
        self.inner().shown.borrow().shows(user_id, calendar, everywhere())
    }

    pub fn add_toast(&self, toast: adw::Toast) {
        self.inner().toasts.add_toast(toast);
    }

    /// Shows the occurrence `key` (an event's and its start, `Item::key`) on `date`, its popover open: Go To's Open.
    pub fn open_occurrence(&self, key: &str, date: Date) {
        self.present();
        self.inner().open_after.replace(Some((key.to_owned(), date)));
        // Asked until the popover shows, but not for long: an event that never comes on screen (the person went
        // elsewhere meanwhile) does not open later.
        let (this, asked) = (self.clone(), key.to_owned());
        glib::timeout_add_local_once(std::time::Duration::from_secs(15), move || {
            let mut waiting = this.inner().open_after.borrow_mut();
            if waiting.as_ref().is_some_and(|(waited, _)| *waited == asked) {
                waiting.take();
            }
        });
        if !self.period().contains(date) {
            self.inner().anchor.set(date);
            self.inner().mini.set(date);
        }
        if self.inner().accounts.borrow().is_empty() {
            // Read once the calendars are listed.
            return;
        }
        self.read();
    }

    pub fn toast(&self, text: &str) {
        self.inner().toasts.add_toast(adw::Toast::new(text));
    }

    pub fn zone_of(&self) -> TimeZone {
        self.inner().zone()
    }

    /// Go To over the window (DESIGN.md, "What Go To is for, and its rules", "One list, everywhere"): the one list every
    /// window shows (`crate::one_list`), the event selected first (its actions, with the window's keys, and the people
    /// on it), the calendars, shown or hidden, and the window's own commands that apply.
    pub fn go_to(&self, text: &str) {
        if !text.is_empty() && self.inner().goto.type_in(text) {
            return;
        }
        let inner = self.inner();
        if let Some(model) = inner.model.borrow().clone() {
            goto::refresh(&model);
        }
        let accounts = inner.accounts.borrow().iter().map(|calendars| (calendars.account.clone(), Arc::clone(&calendars.open))).collect();
        crate::one_list::refresh(accounts, |_| {});
        let places = self.calendar_places();
        let any_selected = inner.selected.borrow().clone().and_then(|key| self.item(&key));
        let invited = any_selected
            .as_ref()
            .filter(|item| !item.occurrence.cancelled)
            .and_then(|item| item.occurrence.invited.map(|invited| (views::title_of(item), invited.answer)));
        let selected = any_selected.filter(|item| edit::editable(item).is_ok());
        let selected_title = selected.as_ref().map(views::title_of);
        let copied = inner.copied.borrow().as_ref().map(|copied| copied.title.clone());
        let undo = inner.undo.borrow_mut().last().map(|undo| undo.what);
        let joinable = meet::to_join(self).map(|item| views::title_of(&item));
        let context = cera_core::calendar_commands::Context {
            view: self.view(),
            narrow: inner.narrow.get(),
            today_shown: self.period().contains(today(&inner.zone())),
            sidebar: inner.split.shows_sidebar(),
            pane: pane::is_shown(self),
            hidden: self.hidden(),
            selected: selected_title.as_deref(),
            selected_repeats: selected.as_ref().is_some_and(|item| item.occurrence.recurring || item.occurrence.changed_occurrence),
            copied: copied.as_deref(),
            undo,
            invited: invited.as_ref().map(|(title, answer)| (title.as_str(), *answer)),
            joinable: joinable.as_deref(),
            may_make_booking_page: booking::may_make(),
            hours: self.has_hours().then(|| crate::settings::get().calendar_hours),
            up_next: Some(crate::settings::get().show_up_next),
            reminders: Some(crate::settings::get().show_reminders),
        };
        let mut parts = crate::one_list::gather(Here::Calendar);
        parts.calendars = cera_core::goto::calendar_rows(&places);
        // The event in view: its one list, with the window's keys, and the people on it.
        parts.in_view = inner.selected.borrow().clone().and_then(|key| self.item(&key)).map(|item| goto::in_view_rows(&item)).unwrap_or_default();
        parts.commands = cera_core::calendar_commands::rows(cera_core::commands::Platform::Linux, &context);
        let this = self.clone();
        let mut level = crate::one_list::top_level(Here::Calendar, parts, &inner.learned, Rc::new(move |row, typed| this.picked(row, typed)));
        // The rows read from the text, in the core's order: the date row, New Event “…”, Search Mail and, last, Search
        // Events (`calendar_commands::typed_rows`), which take the place of the level's own search row.
        level.search = None;
        level.reads = Some({
            let window = self.clone();
            Rc::new(move |text: &str| {
                let key = |name| cera_core::one_list::key_in(Here::Calendar, name, cera_core::commands::Platform::Linux);
                cera_core::calendar_commands::typed_rows(text, window.date_row(text), quick::go_to_row(&window, text), key("search-messages"), key("find-events"))
            }) as crate::goto::Reads
        });
        inner.goto.open(&inner.window, level, text);
    }

    /// Go To's date row for `text`, where it reads as a day or a week alone (`calendar_commands::date_row`).
    fn date_row(&self, text: &str) -> Option<cera_core::goto::Row> {
        let typed = quick::date_alone(self, text)?;
        let (today, days) = (today(&self.inner().zone()), i64::from(crate::settings::get().days_per_week));
        Some(cera_core::calendar_commands::date_row(typed, self.view(), today, self.week_start(), days))
    }

    /// What Go To's date mode makes of `text` (`calendar_commands::date_mode_rows`): the text read as a time field reads
    /// it with a day wanted, every reading a row, and where there is none the dim line saying so.
    fn date_mode(&self, text: &str) -> (Vec<cera_core::goto::Row>, Option<String>) {
        let now = jiff::Timestamp::now().to_zoned(self.zone_of());
        let writing = crate::clock::writing(self.week_start());
        cera_core::calendar_commands::date_mode_rows(text, &now, writing, self.view(), i64::from(crate::settings::get().days_per_week))
    }

    /// **Go To's date mode** (Ctrl+Shift+T, and Go to Date…'s "›" in Go To): the field asks for a date, and its rows are
    /// the days or weeks the text reads as, Enter showing the one highlighted (`calendar_commands::DATE_MODE_TITLE`).
    fn date_level(&self) -> Level {
        let (reading, saying, acting) = (self.clone(), self.clone(), self.clone());
        Level {
            title: cera_core::calendar_commands::DATE_MODE_TITLE.to_owned(),
            placeholder: cera_core::calendar_commands::DATE_MODE_PLACEHOLDER.to_owned(),
            header: None,
            person_card: None,
            rows: Vec::new(),
            before: crate::goto::Before::All,
            create: None,
            reads: Some(Rc::new(move |text: &str| reading.date_mode(text).0)),
            reads_first: false,
            line: Some(Rc::new(move |text: &str| saying.date_mode(text).1)),
            search: None,
            suggest: false,
            learned: Rc::clone(&self.inner().learned),
            act: Rc::new(move |row, _| {
                acting.show_date_of_row(&row.id);
                None
            }),
        }
    }

    /// Ctrl+Shift+T: Go To in its date mode, over whatever Go To showed.
    fn open_date_mode(&self) {
        let inner = self.inner();
        if inner.goto.is_open() {
            inner.goto.close();
        }
        inner.goto.open(&inner.window, self.date_level(), "");
    }

    /// Enter on a date row: the day in the view shown, or a week in Week.
    fn show_date_of_row(&self, id: &str) -> bool {
        let Some((date, view)) = cera_core::calendar_commands::date_of_row(id) else { return false };
        if let Some(view) = view {
            self.inner().chosen.set(view);
            self.fill_toggle();
        }
        self.go_to_date(date);
        true
    }

    /// The calendars of every account, shown or hidden, as Go To offers them.
    pub fn calendar_places(&self) -> Vec<cera_core::goto::CalendarPlace> {
        let inner = self.inner();
        let shown = inner.shown.borrow();
        let several = inner.accounts.borrow().len() > 1;
        let accounts = inner.accounts.borrow();
        let all: Vec<(&Calendars, &CalendarInfo)> = accounts.iter().flat_map(|calendars| calendars.calendars.iter().map(move |calendar| (calendars, calendar))).collect();
        // Where another calendar of the account has the name, the one who shared it is said (from the store's cards,
        // else the address Proton gives), as the first of the two is the person's own.
        let alike = cera_core::goto::alike(all.iter().map(|(calendars, calendar)| (calendars.account.user_id.as_str(), calendar.name.as_str())));
        let names = crate::card_names::get();
        all.iter()
            .zip(alike)
            .map(|((calendars, calendar), alike)| cera_core::goto::CalendarPlace {
                key: format!("{}/{}", calendars.account.user_id, calendar.id),
                name: calendar.name.clone(),
                whose: several.then(|| label(&calendars.account)),
                shared_by: (alike && calendar.kind == cera_core::calendar::CalendarKind::Shared && !calendar.owner.is_empty())
                    .then(|| names.name(Some(&calendars.account.user_id), "", &calendar.owner))
                    .map(|name| if name.is_empty() { calendar.owner.clone() } else { name }),
                shown: shown.shows(&calendars.account.user_id, calendar, everywhere()),
            })
            .collect()
    }

    /// A calendar's row of Go To picked in another window ("Hide Work"): done here.
    pub fn calendar_row_picked(&self, id: &str) {
        let row = cera_core::goto::Row::new(id, cera_core::goto::RowKind::Calendar, "");
        self.picked(&row, "");
    }

    fn picked(&self, row: &cera_core::goto::Row, typed: &str) -> Option<Level> {
        match crate::one_list::picked(Here::Calendar, row, typed, &self.inner().learned) {
            crate::one_list::Picked::Level(level) => return Some(*level),
            crate::one_list::Picked::Done => return None,
            crate::one_list::Picked::Not => {}
        }
        let (kind, rest) = row.id.split_once(':').unwrap_or((row.id.as_str(), ""));
        let calendar = || rest.split_once('/').map(|(user, calendar)| (user.to_owned(), calendar.to_owned()));
        match kind {
            "calendar-show" | "calendar-hide" => {
                if let Some((user, calendar)) = calendar() {
                    self.set_calendar(&user, &calendar, kind == "calendar-show");
                }
            }
            "calendar-only" => {
                if let Some((user, calendar)) = calendar() {
                    self.toggle_calendar(&user, &calendar, true);
                }
            }
            "calendar-settings" => {
                if let Some((user, calendar)) = calendar() {
                    properties::show(self, &user, &calendar);
                }
            }
            // The event in view's actions, on the event selected.
            "act" => {
                let item = self.inner().selected.borrow().clone().and_then(|key| self.item(&key))?;
                return goto::act_on_item(&item, &row.id, &self.inner().learned);
            }
            // New Event “…”: the line typed, read again as the row said it was, made.
            "new" => quick::make_from_go_to(self, typed),
            "date" | "date-week" => {
                self.show_date_of_row(&row.id);
            }
            // The window's search, with the text typed (question 4).
            "search-events" => search::open_with(self, typed.trim()),
            "cmd" if rest == "go-to-date" => return Some(self.date_level()),
            "cmd" => {
                let _ = WidgetExt::activate_action(&self.inner().window, &format!("win.{rest}"), None);
            }
            _ => {}
        }
        None
    }
}

/// Whether `item` shows in `period`.
fn touches_period(item: &Item, period: &Period) -> bool {
    let first = cera_calendar::view::start_of(period.first);
    let end = cera_calendar::view::start_of(period.last()) + layout::MINUTES_PER_DAY;
    match item.occurrence.occurrence.when {
        When::AllDay { .. } => item.laid.start < end && item.laid.end >= first,
        When::Timed { .. } => item.laid.start < end && (item.laid.end > first || item.laid.start >= first),
    }
}

/// How long after the accounts open the store's weeks around today are filled: the core's start-up order
/// (`running::WARM_AFTER`).
pub const WARM_AFTER: std::time::Duration = cera_core::running::WARM_AFTER;

/// Fills the store's weeks around today and the invitations' half year for each open account, one after another, in
/// the background (`OpenAccount::warm_calendar`; ARCHITECTURE.md, "Filled at start-up"), so the Calendar window opens
/// on its events, then [`fill`]s. Not while the request guard has stopped anything, and the rest left at the first
/// failure (offline).
pub fn warm(model: &Model) {
    if !model.core.guard().stops_made().is_empty() {
        return;
    }
    let accounts = model.open_accounts();
    let shown = shown_path().map(|path| Shown::load(&path)).unwrap_or_default();
    let (everywhere, week_start, zone) = (everywhere(), locale_week_start(), zone());
    let guard = Arc::clone(model.core.guard());
    tasks::runtime().spawn(async move {
        let opened: Vec<Arc<OpenAccount>> = accounts.iter().map(|(_, open)| Arc::clone(open)).collect();
        // The first look of every account is made first; the fills follow.
        if cera_core::running::fills::calendar_warm(&opened, &shown, everywhere, week_start, &zone).await {
            fill_in_background(accounts, guard);
        }
    });
}

/// One fill at a time ([`fill`]), and one asked for while it ran runs once more (`running::OneAtATime`).
static FILLING: cera_core::running::OneAtATime = cera_core::running::OneAtATime::new();

/// Widens what the store holds of each open account's shown calendars, in the background, paced
/// (docs/design/caching.md, step 3): to three months back and twelve ahead (`OpenAccount::fill_calendar_range`), then
/// to every event the calendar has (`OpenAccount::fill_calendar_whole`). It asks only for what the store lacks, so a
/// call with nothing left asks nothing: the window calls it when a calendar is shown, which starts that calendar's own
/// fill. One fill runs at a time; one asked for meanwhile runs once the first is done. Not while the request guard has
/// stopped anything, on a metered connection, nor offline; the rest is left for the next call or start.
pub fn fill(model: &Model) {
    let guard = Arc::clone(model.core.guard());
    if !guard.stops_made().is_empty() {
        return;
    }
    fill_in_background(model.open_accounts(), guard);
}

fn fill_in_background(accounts: Vec<(Account, Arc<OpenAccount>)>, guard: Arc<cera_core::guard::Guard>) {
    let accounts = accounts.into_iter().map(|(_, open)| open).collect();
    // The metered state is read from GIO on the main thread's own monitor, which is thread-safe to ask.
    let held_back: cera_core::running::fills::HeldBack = Arc::new(|| gio::NetworkMonitor::default().is_network_metered());
    // The person's choices are read afresh each pass, so a calendar shown meanwhile is in it.
    let wants: cera_core::running::fills::Wants = Arc::new(|| (shown_path().map(|path| Shown::load(&path)).unwrap_or_default(), everywhere()));
    tasks::runtime().spawn(cera_core::running::fills::calendar(accounts, guard, held_back, wants, zone(), &FILLING));
}

thread_local! {
    /// Each open account's calendar timer (`keep_current`).
    static BACKGROUND: RefCell<HashMap<String, Background>> = RefCell::default();
    /// Which of Cera's windows are open now, for a timer started after (`follow_windows`).
    static WINDOWS: Cell<Windows> = const { Cell::new(Windows::Closed) };
    /// The core and its open accounts as last given (`keep_current`), whose event loop follows the windows.
    static LOOP: RefCell<Option<Paced>> = const { RefCell::new(None) };
}

/// The core and the accounts whose event loop follows the windows.
type Paced = (Arc<cera_core::core::Core>, Vec<Arc<OpenAccount>>);

/// Paces every account's event loop by Cera's windows (`Core::follow_windows`, ARCHITECTURE.md, "The event loop slows
/// when no window is open"): Proton's interval (30 s) while one is in use, 60 s behind or with none, never sooner than
/// Proton asks. It asks Proton nothing; the loop's next poll moves only where the interval changes.
fn pace_event_loop(windows: Windows) {
    // Quick switches spawn several of these; one at a time, each reading the windows last said, so the last to run
    // sets the pace of the windows as they are, whatever order they started in.
    static LATEST: std::sync::Mutex<Windows> = std::sync::Mutex::new(Windows::Closed);
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Some((core, accounts)) = LOOP.with(|kept| kept.borrow().clone()) else { return };
    *LATEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = windows;
    tasks::runtime().spawn(async move {
        let _one = ONE_AT_A_TIME.lock().await;
        let windows = *LATEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let accounts: Vec<&OpenAccount> = accounts.iter().map(Arc::as_ref).collect();
        core.follow_windows(windows, &accounts).await;
    });
}

/// Keeps every open account's calendars current while Cera runs (`Background`; ARCHITECTURE.md, "Kept current"): with
/// one of its windows open, each calendar's change log at Proton's interval (30 s), as the web calendar asks each while
/// its tab is open; with none, each shown calendar's every five minutes, held back on a metered connection and while
/// the request guard has stopped anything. One timer per account whatever the windows; offline it asks nothing. Called
/// once the core is open and again whenever its accounts change (a task per account, started once); an account gone
/// stops.
pub fn keep_current(model: &Model) {
    let guard = model.core.guard().clone();
    let held_back: HeldBack = Arc::new(move || !guard.stops_made().is_empty() || gio::NetworkMonitor::default().is_network_metered());
    // The checks are the person's, read from where they are kept, so a choice made meanwhile counts at the next look.
    let wants: Wants = Arc::new(shown_now);
    let open = model.open_accounts();
    LOOP.with(|kept| kept.replace(Some((Arc::clone(&model.core), open.iter().map(|(_, open)| Arc::clone(open)).collect()))));
    pace_event_loop(WINDOWS.get());
    BACKGROUND.with(|background| {
        let mut background = background.borrow_mut();
        background.retain(|user_id, _| open.iter().any(|(account, _)| account.user_id == *user_id));
        for (account, open) in open {
            background.entry(account.user_id).or_insert_with(|| {
                Background::start(open, Arc::clone(&wants), Arc::clone(&held_back), WINDOWS.get(), tasks::runtime().handle())
            });
        }
    });
}

/// Follows `app`'s windows (Mail, Calendar, Contacts, a message, Preferences): each made, shown, hidden, minimized,
/// covered or closed tells the calendars' timers which are open, so they keep Proton's interval while one is.
pub fn follow_windows(app: &adw::Application) {
    app.connect_window_added(|_, window| {
        for property in ["visible", "suspended"] {
            window.connect_notify_local(Some(property), |_, _| windows_changed());
        }
        windows_changed();
    });
    app.connect_window_removed(|_, _| windows_changed());
    windows_changed();
}

/// Tells each account's calendar timer which of Cera's windows are open, when that changed.
fn windows_changed() {
    let windows = gio::Application::default().and_downcast::<gtk::Application>().map_or(Windows::Closed, |app| windows_of(&app.windows()));
    if WINDOWS.replace(windows) != windows {
        tracing::debug!(?windows, "the calendars' pace follows the windows");
        BACKGROUND.with(|background| background.borrow().values().for_each(|poll| poll.windows(windows)));
        pace_event_loop(windows);
    }
}

/// Which of `windows` are open: on screen (shown and neither minimized nor covered), only behind, or none.
fn windows_of(windows: &[gtk::Window]) -> Windows {
    let mut open = windows.iter().filter(|window| window.is_visible()).peekable();
    if open.peek().is_none() {
        Windows::Closed
    } else if open.any(|window| !window.is_suspended()) {
        Windows::InUse
    } else {
        Windows::Behind
    }
}

/// The person keeps the calendars' checks in step with Proton (Preferences, Calendar).
pub fn everywhere() -> bool {
    crate::settings::get().calendars_on_every_device
}

/// The calendars the person shows, as kept on disk, and whether the checks follow Proton's: what the background poll
/// and Refresh ask the change logs of.
pub fn shown_now() -> (Shown, bool) {
    let shown = shown_path().map(|path| Shown::load(&path)).unwrap_or_default();
    (shown, crate::settings::on_disk().calendars_on_every_device)
}

fn shown_path() -> Option<std::path::PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join(SHOWN_FILE))
}

/// GNOME's keys of the Calendar window, from the core's table (`cera_core::calendar_commands`) for the keyboard's layout;
/// the grid's keys are its own controllers' (`GRID_KEYS`), after a field's.
pub fn bind_keys(app: &adw::Application) {
    for definition in cera_core::calendar_commands::COMMANDS {
        if definition.linux_keys().is_empty() || cera_core::calendar_commands::GRID_KEYS.contains(&definition.name) {
            continue;
        }
        let action = match definition.name {
            "mail-window" => "app.mail".to_owned(),
            "contacts-window" => "app.contacts".to_owned(),
            "refresh" => "app.refresh".to_owned(),
            name => format!("win.{name}"),
        };
        app.set_accels_for_action(&action, definition.linux_keys());
    }
}
