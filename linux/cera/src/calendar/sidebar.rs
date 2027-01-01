//! The Calendar window's sidebar (DESIGN.md, "The Calendar window"; `docs/design/gnome.md`, 3.3): the mini month,
//! its days with events dotted and a click going to the day, the Invitations row with its count while any wait,
//! then each account's calendars (a heading per account
//! with two or more) grouped as Proton's web calendar groups them, My Calendars, Shared with Me, Subscribed and
//! Holidays; each row a check in the calendar's colour that shows or hides it (a click, or Space on the row), Ctrl+click
//! showing only that one. GNOME Calendar's calendar list is a `GtkListBox` with a check per row, as this is.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::view::Period;
use cera_core::calendar::{CalendarInfo, CalendarKind};
use cera_core::calendar_sidebar::Mark;
use gtk::{gdk, gio, glib};
use jiff::ToSpan as _;
use jiff::civil::Date;

use super::style;

/// A calendar row's tooltip, which an event held over it borrows for what a drop would do (`drag::over_calendar`).
pub const ROW_TOOLTIP: &str = "Show or hide (Space); show only this calendar (Ctrl+click)";

/// One account's calendars as the sidebar lists them, each with whether it shows.
pub struct AccountGroup {
    pub user_id: String,
    /// The account's label, with two accounts or more.
    pub heading: Option<String>,
    pub calendars: Vec<(CalendarInfo, bool)>,
}

/// What a calendar's row asks: show or hide it, or (`only`) show it alone.
pub type Toggle = Rc<dyn Fn(&str, &str, bool)>;

/// What choosing the Invitations row does, given the row.
type Opened = RefCell<Option<Rc<dyn Fn(&gtk::Widget)>>>;

/// What a day or a month chosen in the mini month does.
type Chosen = RefCell<Option<Rc<dyn Fn(Date)>>>;

struct Day {
    button: gtk::Button,
    number: gtk::Label,
    dot: gtk::Box,
}

struct Inner {
    scrolled: gtk::ScrolledWindow,
    month: gtk::Label,
    weekdays: Vec<gtk::Label>,
    /// Each of the six weeks' numbers, in a column before the days, shown with Proton's Show Week Numbers.
    week_numbers: Vec<gtk::Label>,
    days: Vec<Day>,
    dates: RefCell<Vec<Date>>,
    shown: RefCell<Option<Date>>,
    calendars: gtk::Box,
    /// Up Next above the mini month (`up_next`), shown while Show Up Next is on.
    up_next: gtk::Box,
    /// The Booking Pages under the calendars (`booking`).
    bookings: gtk::Box,
    /// This computer's reminders under the calendars (`reminders`, D-0082).
    reminders: gtk::Box,
    /// The Invitations row under the mini month, with its count, shown while any wait.
    invitations: gtk::ListBox,
    invitations_row: gtk::ListBoxRow,
    invitations_count: gtk::Label,
    on_invitations: Opened,
    /// The calendar whose row last asked for a change, which keeps the focus as the list is drawn again (so Space
    /// toggles it again), with its row.
    focused: Rc<RefCell<Option<String>>>,
    on_day: Chosen,
    on_month: Chosen,
}

#[derive(Clone)]
pub struct Sidebar(Rc<Inner>);

impl Sidebar {
    pub fn new() -> Self {
        let month = gtk::Label::builder().hexpand(true).css_classes(["heading"]).build();
        let previous = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Previous Month").css_classes(["flat", "circular"]).build();
        let next = gtk::Button::builder().icon_name("go-next-symbolic").tooltip_text("Next Month").css_classes(["flat", "circular"]).build();
        let bar = gtk::Box::builder().margin_start(6).margin_end(6).build();
        bar.append(&previous);
        bar.append(&month);
        bar.append(&next);
        let grid = gtk::Grid::builder().column_homogeneous(true).row_spacing(2).margin_start(6).margin_end(6).css_classes(["cera-mini-month"]).build();
        install_style();
        let weekdays: Vec<gtk::Label> = (0..7)
            .map(|column| {
                let label = gtk::Label::builder().css_classes(["caption", "dimmed"]).build();
                grid.attach(&label, column, 0, 1, 1);
                label
            })
            .collect();
        let week_numbers: Vec<gtk::Label> = (0..6)
            .map(|week| {
                let label = gtk::Label::builder().css_classes(["caption", "dimmed", "cera-week-number"]).visible(false).build();
                grid.attach(&label, -1, 1 + week, 1, 1);
                label
            })
            .collect();
        let days: Vec<Day> = (0..42)
            .map(|at| {
                let number = gtk::Label::builder().css_classes(["cera-mini-number"]).build();
                let dot = gtk::Box::builder().halign(gtk::Align::Center).css_classes(["cera-mini-dot", "idle"]).build();
                let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).valign(gtk::Align::Center).build();
                content.append(&number);
                content.append(&dot);
                let button = gtk::Button::builder().child(&content).css_classes(["flat", "cera-mini-day"]).build();
                grid.attach(&button, at % 7, 1 + at / 7, 1, 1);
                Day { button, number, dot }
            })
            .collect();
        let calendars = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_top(12).margin_bottom(12).build();
        // Invitations, as GNOME's sidebars put a row with its count (DESIGN.md, "The Calendar window").
        let invitations_count = gtk::Label::builder().css_classes(["dimmed", "numeric"]).build();
        let invitations_line = gtk::Box::builder().spacing(8).build();
        invitations_line.append(&gtk::Image::from_icon_name("mail-unread-symbolic"));
        invitations_line.append(&gtk::Label::builder().label("Invitations").xalign(0.0).hexpand(true).build());
        invitations_line.append(&invitations_count);
        let invitations_row = gtk::ListBoxRow::builder().child(&invitations_line).activatable(true).build();
        let invitations = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).selection_mode(gtk::SelectionMode::None).margin_top(6).visible(false).build();
        invitations.append(&invitations_row);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).build();
        // Up Next above the mini month (D-0072); hidden until the person turns it on.
        let up_next = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
        column.append(&up_next);
        column.append(&bar);
        column.append(&grid);
        column.append(&invitations);
        column.append(&calendars);
        let reminders = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_bottom(12).build();
        column.append(&reminders);
        let bookings = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_bottom(12).build();
        column.append(&bookings);
        let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&column).build();
        let this = Self(Rc::new(Inner {
            scrolled,
            month,
            weekdays,
            week_numbers,
            days,
            dates: RefCell::default(),
            shown: RefCell::default(),
            calendars,
            up_next,
            bookings,
            reminders,
            invitations,
            invitations_row,
            invitations_count,
            on_invitations: RefCell::default(),
            focused: Rc::default(),
            on_day: RefCell::default(),
            on_month: RefCell::default(),
        }));
        for (at, day) in this.0.days.iter().enumerate() {
            let weak = Rc::downgrade(&this.0);
            day.button.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else { return };
                let date = inner.dates.borrow().get(at).copied();
                let on_day = inner.on_day.borrow().clone();
                if let (Some(date), Some(on_day)) = (date, on_day) {
                    on_day(date);
                }
            });
        }
        for (button, months) in [(previous, -1), (next, 1)] {
            let weak = Rc::downgrade(&this.0);
            button.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else { return };
                let shown = *inner.shown.borrow();
                let on_month = inner.on_month.borrow().clone();
                if let (Some(shown), Some(on_month)) = (shown, on_month) {
                    on_month(shown.checked_add(months.months()).unwrap_or(shown));
                }
            });
        }
        {
            let weak = Rc::downgrade(&this.0);
            this.0.invitations.connect_row_activated(move |_, row| {
                let Some(inner) = weak.upgrade() else { return };
                let opened = inner.on_invitations.borrow().clone();
                if let Some(opened) = opened {
                    opened(row.upcast_ref());
                }
            });
        }
        this
    }

    /// What the Invitations row does when chosen, given the row to point at.
    pub fn on_invitations(&self, opened: impl Fn(&gtk::Widget) + 'static) {
        self.0.on_invitations.replace(Some(Rc::new(opened)));
    }

    /// Does what choosing the Invitations row does (the tray's "Invitations (2)…"), where the row shows.
    pub fn open_invitations(&self) {
        let inner = &self.0;
        let opened = inner.on_invitations.borrow().clone();
        if let Some(opened) = opened.filter(|_| inner.invitations.is_visible()) {
            opened(inner.invitations_row.upcast_ref());
        }
    }

    /// Shows the Invitations row with `count`, or hides it when none wait.
    pub fn set_invitations(&self, count: usize) {
        let inner = &self.0;
        inner.invitations.set_visible(count > 0);
        inner.invitations_count.set_label(&count.to_string());
        let spoken = if count == 1 { "Invitations, 1 waiting".to_owned() } else { format!("Invitations, {count} waiting") };
        inner.invitations_row.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    }

    /// The box Up Next is drawn in, above the mini month (`up_next`).
    pub fn up_next(&self) -> &gtk::Box {
        &self.0.up_next
    }

    /// The column this computer's reminders are listed in, under the calendars (`reminders`).
    pub fn reminders(&self) -> &gtk::Box {
        &self.0.reminders
    }

    /// The column the Booking Pages are listed in, under the calendars.
    pub fn bookings(&self) -> &gtk::Box {
        &self.0.bookings
    }

    /// The keyboard's focus into the sidebar, on its first stop: Tab's area (`areas`).
    pub fn enter(&self) -> bool {
        self.0.scrolled.child_focus(gtk::DirectionType::TabForward)
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.0.scrolled
    }

    /// What a click on a day of the mini month does.
    pub fn on_day(&self, chosen: impl Fn(Date) + 'static) {
        self.0.on_day.replace(Some(Rc::new(chosen)));
    }

    /// What the mini month's arrows do, given the day a month on or back.
    pub fn on_month(&self, chosen: impl Fn(Date) + 'static) {
        self.0.on_month.replace(Some(Rc::new(chosen)));
    }

    /// The mini month's day buttons, in order, for a drag arriving from another window to spring over.
    pub fn day_buttons(&self) -> Vec<gtk::Widget> {
        self.0.days.iter().map(|day| day.button.clone().upcast()).collect()
    }

    /// The day of the mini month whose button `widget` is or is inside, for a drag springing there.
    pub fn date_at(&self, widget: &gtk::Widget) -> Option<Date> {
        let at = self.0.days.iter().position(|day| widget == day.button.upcast_ref::<gtk::Widget>() || widget.is_ancestor(&day.button))?;
        self.0.dates.borrow().get(at).copied()
    }

    /// Shows the six weeks of `mini`, the period the grid shows marked on them (`shown`: Week's days banded, Day's day
    /// ringed, `cera_core::calendar_sidebar::marks`) and `today` in the accent's circle, with `week_numbers` each week's
    /// number first.
    pub fn set_month(&self, mini: &Period, shown: &Period, today: Date, week_numbers: bool) {
        let marks = cera_core::calendar_sidebar::marks(mini, shown);
        let inner = &self.0;
        let before = inner.shown.replace(Some(mini.anchor));
        // Another month's dots are not this one's: none until it is read.
        if before.is_none_or(|before| (before.year(), before.month()) != (mini.anchor.year(), mini.anchor.month())) {
            self.set_busy(&[false; 42]);
        }
        inner.month.set_label(&mini.anchor.strftime("%B %Y").to_string());
        for (week, label) in inner.week_numbers.iter().enumerate() {
            let number = cera_calendar::editing::week_number(mini.day(week as i64 * 7), 7);
            label.set_label(&number.to_string());
            label.update_property(&[gtk::accessible::Property::Label(&format!("Week {number}"))]);
            label.set_visible(week_numbers);
        }
        for (column, label) in inner.weekdays.iter().enumerate() {
            let date = mini.day(column as i64);
            label.set_label(&date.strftime("%a").to_string().chars().take(2).collect::<String>());
        }
        let mut dates = Vec::with_capacity(42);
        for (at, day) in inner.days.iter().enumerate() {
            let date = mini.day(at as i64);
            dates.push(date);
            day.number.set_label(&date.day().to_string());
            let mark = marks.get(at).copied().unwrap_or_default();
            let (band, ring) = match mark {
                Mark::Band { first, last } => ((true, first, last), false),
                Mark::Ring => ((false, false, false), true),
                Mark::None => ((false, false, false), false),
            };
            for (class, on) in [
                ("other", date.month() != mini.anchor.month()),
                ("today", date == today),
                ("band", band.0),
                ("band-first", band.1),
                ("band-last", band.2),
                ("ring", ring),
            ] {
                if on {
                    day.button.add_css_class(class);
                } else {
                    day.button.remove_css_class(class);
                }
            }
            day.button.update_property(&[gtk::accessible::Property::Label(&cera_core::calendar_sidebar::day_name(date, today, mark, super::date_names()))]);
        }
        inner.dates.replace(dates);
    }

    /// Dots the days of the mini month with events (one flag per day, in its order).
    pub fn set_busy(&self, busy: &[bool]) {
        for (day, busy) in self.0.days.iter().zip(busy) {
            if *busy {
                day.dot.remove_css_class("idle");
            } else {
                day.dot.add_css_class("idle");
            }
        }
    }

    /// The calendar row last chosen, as `user ID/calendar ID`: the place a new event belongs to (DESIGN.md,
    /// "Accounts": making something new uses the account of the selected place).
    pub fn chosen(&self) -> Option<String> {
        self.0.focused.borrow().clone()
    }

    /// Lists each account's calendars, grouped by kind.
    pub fn show_calendars(&self, groups: Vec<AccountGroup>, toggle: Toggle) {
        let column = &self.0.calendars;
        while let Some(child) = column.first_child() {
            column.remove(&child);
        }
        let focus = self.0.focused.borrow().clone();
        let mut refocus = None;
        for group in groups {
            if let Some(heading) = &group.heading {
                let label = gtk::Label::builder()
                    .label(heading)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .css_classes(["heading"])
                    .margin_start(12)
                    .margin_top(12)
                    .build();
                heading_menu(&label, &group.user_id);
                column.append(&label);
            }
            // A kind's heading only where it tells two groups apart, or heads a lone account's list
            // (`cera_core::calendar_sidebar::kind_headings`).
            let kinds: Vec<CalendarKind> = group.calendars.iter().map(|(calendar, _)| calendar.kind).collect();
            let headed = cera_core::calendar_sidebar::kind_headings(&kinds, group.heading.is_some());
            for kind in [CalendarKind::Mine, CalendarKind::Shared, CalendarKind::Subscribed, CalendarKind::Holidays] {
                let of_kind: Vec<&(CalendarInfo, bool)> = group.calendars.iter().filter(|(calendar, _)| calendar.kind == kind).collect();
                if of_kind.is_empty() {
                    continue;
                }
                let title = cera_core::calendar_sidebar::kind_title(kind);
                if headed {
                    let label = gtk::Label::builder().label(title).xalign(0.0).css_classes(["caption-heading", "dimmed"]).margin_start(12).margin_top(8).build();
                    column.append(&label);
                }
                let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).selection_mode(gtk::SelectionMode::None).build();
                list.update_property(&[gtk::accessible::Property::Label(title)]);
                for (calendar, shown) in of_kind {
                    let row = row(&group.user_id, calendar, *shown, &toggle, &self.0.focused);
                    if focus.as_deref() == Some(format!("{}/{}", group.user_id, calendar.id).as_str()) {
                        refocus = Some(row.clone());
                    }
                    list.append(&row);
                }
                column.append(&list);
            }
        }
        if let Some(row) = refocus {
            row.grab_focus();
        }
    }
}

/// The mini month's marks (`cera_core::calendar_sidebar::Mark`): the week shown a band of the accent's tint across its
/// days, rounded at its ends; the day shown in Day a ring; today a circle of the accent, so today and the day shown
/// never look alike. Over the window's own styles (`calendar::style`), each rule under `.cera-mini-month`.
const STYLE: &str = "
.cera-mini-month .cera-mini-day.band { background-color: alpha(@accent_bg_color, 0.16); border-radius: 0; }
.cera-mini-month .cera-mini-day.band.band-first { border-top-left-radius: 999px; border-bottom-left-radius: 999px; }
.cera-mini-month .cera-mini-day.band.band-last { border-top-right-radius: 999px; border-bottom-right-radius: 999px; }
.cera-mini-month .cera-mini-day.band:hover { background-color: alpha(@accent_bg_color, 0.26); }
.cera-mini-month .cera-mini-number { min-width: 24px; min-height: 24px; border-radius: 999px; }
.cera-mini-month .cera-mini-day.ring .cera-mini-number { box-shadow: inset 0 0 0 2px @accent_color; }
.cera-mini-month .cera-mini-day.today .cera-mini-number { background-color: @accent_bg_color; color: @accent_fg_color; font-weight: bold; }
";

fn install_style() {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.with(|done| done.replace(true)) {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE);
    if let Some(display) = gtk::gdk::Display::default() {
        // One step above the application's own, so these rules win over the older mini month's.
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
}

/// A calendar's row: its check in its colour, its name, a mark for one shared or subscribed.
fn row(user_id: &str, calendar: &CalendarInfo, shown: bool, toggle: &Toggle, focused: &Rc<RefCell<Option<String>>>) -> gtk::ListBoxRow {
    let key = format!("{user_id}/{}", calendar.id);
    let check = gtk::CheckButton::builder().active(shown).can_focus(false).can_target(false).build();
    check.add_css_class(&style::class(&calendar.color));
    let name = gtk::Label::builder().label(&calendar.name).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let line = gtk::Box::builder().spacing(8).build();
    line.append(&check);
    line.append(&name);
    // The mark and its words are the core's (`calendar_window::calendar_mark`), the Mac's too.
    let mark = cera_core::calendar_window::calendar_mark(calendar).map(|(mark, words)| (if mark == "shared" { "avatar-default-symbolic" } else { "application-rss+xml-symbolic" }, words));
    if let Some((icon, words)) = &mark {
        let image = gtk::Image::builder().icon_name(*icon).css_classes(["dimmed"]).tooltip_text(words).build();
        line.append(&image);
    }
    let row = gtk::ListBoxRow::builder().child(&line).activatable(true).build();
    // An event dragged onto the row finds its calendar by the name (`drag::calendar_at`); an `.ics` dropped on it is
    // imported into it, when the person may write to it.
    row.set_widget_name(&format!("{}{key}", super::drag::CALENDAR_ROW));
    if calendar.writable {
        super::import::take_drops(&row, key.clone());
    }
    row.set_tooltip_text(Some(ROW_TOOLTIP));
    let spoken = cera_core::calendar_window::calendar_spoken(calendar);
    row.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    row.update_state(&[gtk::accessible::State::Checked(if shown { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False })]);
    {
        let (toggle, user, id, focused, key) = (Rc::clone(toggle), user_id.to_owned(), calendar.id.clone(), Rc::clone(focused), key.clone());
        row.connect_activate(move |_| {
            focused.replace(Some(key.clone()));
            toggle(&user, &id, false);
        });
    }
    // Ctrl+click shows this calendar alone (Calendar.app's ⌥⌘-click; GNOME has none).
    let click = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let (toggle, user, id, focused) = (Rc::clone(toggle), user_id.to_owned(), calendar.id.clone(), Rc::clone(focused));
        click.connect_pressed(move |gesture, _, _, _| {
            let only = gesture.current_event_state().contains(gdk::ModifierType::CONTROL_MASK);
            gesture.set_state(gtk::EventSequenceState::Claimed);
            focused.replace(Some(key.clone()));
            let (toggle, user, id) = (Rc::clone(&toggle), user.clone(), id.clone());
            // After the click is done with the row, which the toggle draws again.
            glib::idle_add_local_once(move || toggle(&user, &id, only));
        });
    }
    row.add_controller(click);
    menu(&row, user_id, calendar, toggle);
    row
}

/// A menu item that opens Proton's page: its label, and the external-link icon at its end; activated as any item is,
/// closing the menu.
fn external_item(popover: &gtk::PopoverMenu, label: &str, action: &str) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.append(&gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build());
    content.append(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
    let button = gtk::Button::builder().child(&content).action_name(action).css_classes(["flat", "external-item"]).build();
    button.update_property(&[gtk::accessible::Property::Label(label), gtk::accessible::Property::Description("Opens in your browser")]);
    let weak = popover.downgrade();
    button.connect_clicked(move |_| {
        if let Some(popover) = weak.upgrade() {
            popover.popdown();
        }
    });
    button
}

/// An account heading's menu, on a right click: Show Only This Account and Show All Calendars (the main menu's Show One
/// Account does the same from the keyboard).
fn heading_menu(label: &gtk::Label, user_id: &str) {
    let model = gio::Menu::new();
    let only = gio::MenuItem::new(Some("Show Only This Account"), None);
    only.set_action_and_target_value(Some("win.show-account-only"), Some(&user_id.to_variant()));
    model.append_item(&only);
    model.append(Some("Show All Calendars"), Some("win.show-all-calendars"));
    let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    let weak = label.downgrade();
    secondary.connect_pressed(move |gesture, _, x, y| {
        let Some(label) = weak.upgrade() else { return };
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let popover = gtk::PopoverMenu::from_model(Some(&model));
        popover.set_parent(&label);
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        crate::popovers::unparent_when_closed(&popover);
        popover.popup();
    });
    label.add_controller(secondary);
}

/// A row's menu (DESIGN.md, "The Calendar window"): Show Only This Calendar; Calendar Settings…, which opens the
/// calendar's own settings (read-only, and saying why, for a calendar that is not the person's own); Share…, for a
/// calendar of the person's own (`share`); Import…, for one the person may write to (`import`); Export…, for one of
/// the person's own or shared with them (`export`); and
/// Delete Calendar…, which opens the calendar's settings at Proton (deleting asks for the password, which stays with
/// Proton). A right click, the Menu key and Shift+F10 open it.
fn menu(row: &gtk::ListBoxRow, user_id: &str, calendar: &CalendarInfo, toggle: &Toggle) {
    let group = gio::SimpleActionGroup::new();
    let only = gio::SimpleAction::new("show-only", None);
    {
        let (toggle, user, id) = (Rc::clone(toggle), user_id.to_owned(), calendar.id.clone());
        only.connect_activate(move |_, _| toggle(&user, &id, true));
    }
    group.add_action(&only);
    let settings = gio::SimpleAction::new("settings", None);
    {
        let (weak, key) = (row.downgrade(), format!("{user_id}/{}", calendar.id));
        settings.connect_activate(move |_, _| {
            if let Some(row) = weak.upgrade() {
                let _ = WidgetExt::activate_action(&row, "win.calendar-settings", Some(&key.to_variant()));
            }
        });
    }
    group.add_action(&settings);
    let share = gio::SimpleAction::new("share", None);
    {
        let (weak, key) = (row.downgrade(), format!("{user_id}/{}", calendar.id));
        share.connect_activate(move |_, _| {
            if let Some(row) = weak.upgrade() {
                let _ = WidgetExt::activate_action(&row, "win.share-calendar", Some(&key.to_variant()));
            }
        });
    }
    group.add_action(&share);
    let export = gio::SimpleAction::new("export", None);
    {
        let (weak, key) = (row.downgrade(), format!("{user_id}/{}", calendar.id));
        export.connect_activate(move |_, _| {
            if let Some(row) = weak.upgrade() {
                let _ = WidgetExt::activate_action(&row, "win.export-calendar", Some(&key.to_variant()));
            }
        });
    }
    group.add_action(&export);
    let import = gio::SimpleAction::new("import", None);
    {
        let (weak, key) = (row.downgrade(), format!("{user_id}/{}", calendar.id));
        import.connect_activate(move |_, _| {
            if let Some(row) = weak.upgrade() {
                let _ = WidgetExt::activate_action(&row, "win.import-calendar", Some(&key.to_variant()));
            }
        });
    }
    group.add_action(&import);
    let delete = gio::SimpleAction::new("delete", None);
    {
        let (weak, key) = (row.downgrade(), format!("{user_id}/{}", calendar.id));
        delete.connect_activate(move |_, _| {
            if let Some(row) = weak.upgrade() {
                let _ = WidgetExt::activate_action(&row, "win.delete-calendar", Some(&key.to_variant()));
            }
        });
    }
    group.add_action(&delete);
    row.insert_action_group("calendar", Some(&group));
    // The entries, their words and order are the core's (`calendar_window::calendar_menu`), the Mac's too; the last
    // section's Delete Calendar… opens Proton's page, with the external-link icon (the menu's own child,
    // `external_item`, since a menu item draws no icon beside its label).
    let model = gio::Menu::new();
    let mut outside: Option<(&'static str, String)> = None;
    for section in cera_core::calendar_window::calendar_menu(calendar) {
        let part = gio::Menu::new();
        for entry in section {
            let action = format!("calendar.{}", entry.act.strip_prefix("calendar-").map(|name| if name == "only" { "show-only" } else { name }).unwrap_or(entry.act));
            if entry.outside {
                let item = gio::MenuItem::new(None, None);
                item.set_attribute_value("custom", Some(&"delete".to_variant()));
                part.append_item(&item);
                outside = Some((entry.title, action));
            } else {
                part.append(Some(entry.title), Some(&action));
            }
        }
        model.append_section(None, &part);
    }
    let open = {
        let (weak, model) = (row.downgrade(), model);
        Rc::new(move |at: Option<(f64, f64)>| {
            let Some(row) = weak.upgrade() else { return };
            let popover = gtk::PopoverMenu::from_model(Some(&model));
            if let Some((title, action)) = &outside {
                popover.add_child(&external_item(&popover, title, action), "delete");
            }
            popover.set_parent(&row);
            popover.set_has_arrow(false);
            popover.set_halign(gtk::Align::Start);
            if let Some((x, y)) = at {
                popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            }
            crate::popovers::unparent_when_closed(&popover);
            popover.popup();
        })
    };
    let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let open = Rc::clone(&open);
        secondary.connect_pressed(move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            open(Some((x, y)));
        });
    }
    row.add_controller(secondary);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if key == gdk::Key::Menu || (key == gdk::Key::F10 && modifiers.contains(gdk::ModifierType::SHIFT_MASK)) {
            open(None);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    row.add_controller(keys);
}

