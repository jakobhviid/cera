//! Booking pages in the Calendar window (DESIGN.md, "Booking pages"), as the web calendar's sidebar shows them
//! (WebClients, `Bookings.tsx`, `BookingsItem.tsx`): a Booking Pages section under the calendars, each page a row in its
//! calendar's colour; choosing it copies its link ("Link copied to clipboard"), and its menu has Copy Booking Link, Edit
//! Booking Page… and Delete Booking Page…. New Booking Page… (the section's + and Go To) where the plan allows one.
//! The page's dialog edits its title, notes, place or Proton Meet link, length, minimum notice, the calendars checked for
//! conflicts and its weekly times; a page of single dates made in the web calendar keeps its dates as they are, which
//! the dialog says. An event booked through a page says so in its popover and carries a mark (`views`).
//!
//! The pages are read once per account as the window lists its calendars (one request, kept a few minutes by the core,
//! a free plan's empty list too), and kept here for the popovers and marks to name a booked event's page.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::booking::{BookingDetails, BookingFields, BookingPage, DEFAULT_LENGTH, LENGTHS, MayMake, MinimumNotice, UPGRADE_FOR_BOOKINGS};
use cera_core::calendar::{CalendarInfo, CalendarKind};
use gtk::{gdk, gio, glib};
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;

use super::{CalendarWindow, Item, edit, style};
use crate::tasks;

/// The mark of an event booked through a page: someone added it.
pub const BOOKED_ICON: &str = "contact-new-symbolic";

/// One account's pages, as last read.
#[derive(Clone)]
struct Held {
    pages: Vec<BookingPage>,
    may: MayMake,
    calendars: Vec<CalendarInfo>,
    heading: Option<String>,
}

thread_local! {
    /// Each account's pages, by user ID, for the popovers and the marks.
    static KEPT: RefCell<HashMap<String, Held>> = RefCell::default();
}

/// What a booked event's popover says: the page it was booked through, by name where it is known.
pub fn booked_words(user_id: &str, uid: &str) -> String {
    let name = KEPT.with(|kept| {
        kept.borrow().get(user_id).and_then(|held| held.pages.iter().find(|page| cera_core::booking::same_uid(&page.booking_uid, uid)).map(|page| page.name().to_owned()))
    });
    match name {
        Some(name) => format!("Booked through your booking page “{name}”"),
        None => "Booked through your booking page".to_owned(),
    }
}

/// The mark on an event booked through a page, beside the views' other marks.
pub(super) fn mark(item: &Item, size: Option<i32>) -> Option<gtk::Image> {
    let uid = item.occurrence.booked.as_ref()?;
    let image = gtk::Image::from_icon_name(BOOKED_ICON);
    if let Some(size) = size {
        image.set_pixel_size(size);
    }
    image.set_tooltip_text(Some(&booked_words(&item.user_id, uid)));
    Some(image)
}

/// What a screen reader adds for the mark.
pub(super) fn spoken(item: &Item) -> Option<&'static str> {
    item.occurrence.booked.as_ref().map(|_| "booked through your booking page")
}

/// The card's line for an event booked through a page.
pub(super) fn card_line(item: &Item) -> Option<super::line::Line> {
    let uid = item.occurrence.booked.as_ref()?;
    Some(super::line::Line::new(super::line::Icon::Named(BOOKED_ICON, "Booked"), &booked_words(&item.user_id, uid), None, super::line::Does::Reads))
}

/// Reads each account's pages (kept a few minutes by the core) and shows them under the calendars.
pub fn read(window: &CalendarWindow) {
    let accounts = window.accounts();
    let several = accounts.len() > 1;
    let asked: Vec<_> = accounts
        .into_iter()
        .map(|calendars| (calendars.account.user_id.clone(), several.then(|| crate::model::label(&calendars.account)), calendars.open, calendars.calendars))
        .collect();
    let window = window.clone();
    tasks::run(
        async move {
            let mut found = Vec::new();
            for (user_id, heading, open, calendars) in asked {
                let pages = match open.booking_pages().await {
                    Ok(pages) => pages,
                    Err(error) => {
                        tracing::info!(%error, "the booking pages could not be read");
                        open.kept_booking_pages().await
                    }
                };
                let may = open.may_make_booking_page().await.unwrap_or(MayMake::Upgrade);
                found.push((user_id, Held { pages, may, calendars, heading }));
            }
            found
        },
        move |found| {
            KEPT.with(|kept| kept.replace(found.iter().cloned().collect()));
            show(&window, &found);
        },
    );
}

/// Whether some account may make a page now, for Go To's New Booking Page….
pub fn may_make() -> bool {
    KEPT.with(|kept| kept.borrow().values().any(|held| held.may == MayMake::Yes))
}

fn show(window: &CalendarWindow, found: &[(String, Held)]) {
    let column = window.inner().sidebar.bookings();
    while let Some(child) = column.first_child() {
        column.remove(&child);
    }
    for (user_id, held) in found {
        if held.pages.is_empty() && held.may != MayMake::Yes {
            continue;
        }
        let title = match &held.heading {
            Some(heading) => format!("Booking Pages · {heading}"),
            None => "Booking Pages".to_owned(),
        };
        let head = gtk::Box::builder().spacing(4).margin_start(12).margin_end(6).margin_top(8).build();
        head.append(&gtk::Label::builder().label(&title).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption-heading", "dimmed"]).build());
        if held.may == MayMake::Yes {
            let add = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat", "circular"]).tooltip_text("New Booking Page…").build();
            let (window, user) = (window.clone(), user_id.clone());
            add.connect_clicked(move |_| open_new(&window, &user));
            head.append(&add);
        }
        column.append(&head);
        let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).selection_mode(gtk::SelectionMode::None).build();
        list.update_property(&[gtk::accessible::Property::Label(&title)]);
        for page in &held.pages {
            list.append(&row(window, user_id, page, &held.calendars));
        }
        // A click or Enter on a row copies its link, as the web calendar's does.
        let (window_, links) = (window.clone(), held.pages.iter().map(|page| page.link.clone()).collect::<Vec<_>>());
        list.connect_row_activated(move |_, row| {
            if let Some(link) = usize::try_from(row.index()).ok().and_then(|at| links.get(at)) {
                copy(&window_, link);
            }
        });
        column.append(&list);
    }
}

/// A page's row: its calendar's colour, its name, a warning where its signatures do not hold.
fn row(window: &CalendarWindow, user_id: &str, page: &BookingPage, calendars: &[CalendarInfo]) -> gtk::ListBoxRow {
    let calendar = calendars.iter().find(|calendar| calendar.id == page.calendar_id);
    let line = gtk::Box::builder().spacing(8).build();
    let dot = gtk::Box::builder().valign(gtk::Align::Center).css_classes(["cera-dot"]).build();
    if let Some(calendar) = calendar {
        dot.add_css_class(&style::class(&calendar.color));
    }
    line.append(&dot);
    line.append(&gtk::Label::builder().label(page.name()).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build());
    if !page.verified {
        line.append(&gtk::Image::builder().icon_name("dialog-warning-symbolic").css_classes(["warning"]).tooltip_text("Its signatures could not be verified").build());
    }
    let row = gtk::ListBoxRow::builder().child(&line).activatable(true).tooltip_text("Copy Booking Link").build();
    let place = calendar.map_or_else(String::new, |calendar| format!(", in {}", calendar.name));
    row.update_property(&[gtk::accessible::Property::Label(&format!("{}, booking page{place}", page.name()))]);
    menu(window, &row, user_id, page);
    row
}

fn copy(window: &CalendarWindow, link: &str) {
    window.window().clipboard().set_text(link);
    window.toast("Link copied to clipboard");
}

/// A page's menu: Copy Booking Link; Edit Booking Page…; Delete Booking Page…. A right click, the Menu key and
/// Shift+F10 open it.
fn menu(window: &CalendarWindow, row: &gtk::ListBoxRow, user_id: &str, page: &BookingPage) {
    let group = gio::SimpleActionGroup::new();
    let action = |name: &str, act: Rc<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| act());
        group.add_action(&action);
    };
    {
        let (window, link) = (window.clone(), page.link.clone());
        action("copy", Rc::new(move || copy(&window, &link)));
    }
    {
        let (window, user, page) = (window.clone(), user_id.to_owned(), page.clone());
        action("edit", Rc::new(move || open_edit(&window, &user, &page)));
    }
    {
        let (window, user, page) = (window.clone(), user_id.to_owned(), page.clone());
        action("delete", Rc::new(move || ask_delete(&window, &user, &page)));
    }
    row.insert_action_group("booking", Some(&group));
    let model = gio::Menu::new();
    let copying = gio::Menu::new();
    copying.append(Some("Copy Booking Link"), Some("booking.copy"));
    model.append_section(None, &copying);
    let editing = gio::Menu::new();
    editing.append(Some("Edit Booking Page…"), Some("booking.edit"));
    model.append_section(None, &editing);
    let deleting = gio::Menu::new();
    deleting.append(Some("Delete Booking Page…"), Some("booking.delete"));
    model.append_section(None, &deleting);
    let open = {
        let weak = row.downgrade();
        Rc::new(move |at: Option<(f64, f64)>| {
            let Some(row) = weak.upgrade() else { return };
            let popover = gtk::PopoverMenu::from_model(Some(&model));
            popover.set_parent(&row);
            popover.set_has_arrow(false);
            popover.set_halign(gtk::Align::Start);
            if let Some((x, y)) = at {
                popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            }
            popover.connect_closed(|popover| {
                let popover = popover.clone();
                glib::idle_add_local_once(move || popover.unparent());
            });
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

/// New Booking Page… from Go To: in the account of the calendar chosen last where it may make one, else the first
/// that may; where none may, the web calendar's words for why.
pub fn new_page(window: &CalendarWindow) {
    let chosen = window.inner().sidebar.chosen().and_then(|key| key.split_once('/').map(|(user, _)| user.to_owned()));
    let user = KEPT.with(|kept| {
        let kept = kept.borrow();
        let may = |user: &String| kept.get(user).is_some_and(|held| held.may == MayMake::Yes);
        chosen.filter(may).or_else(|| {
            let mut users: Vec<&String> = kept.keys().filter(|user| may(user)).collect();
            users.sort();
            users.first().map(|user| (*user).clone())
        })
    });
    match user {
        Some(user) => open_new(window, &user),
        None => window.toast(UPGRADE_FOR_BOOKINGS),
    }
}

fn held(user_id: &str) -> Option<Held> {
    KEPT.with(|kept| kept.borrow().get(user_id).cloned())
}

fn open_new(window: &CalendarWindow, user_id: &str) {
    let Some(held) = held(user_id) else { return };
    build(window, user_id, &held.calendars, None);
}

fn open_edit(window: &CalendarWindow, user_id: &str, page: &BookingPage) {
    let Some(open) = edit::account(window, user_id) else { return };
    let Some(held) = held(user_id) else { return };
    let (window, user, id, name) = (window.clone(), user_id.to_owned(), page.id.clone(), page.name().to_owned());
    tasks::run(async move { open.booking_details(&id).await }, move |read| match read {
        Ok(details) => build(&window, &user, &held.calendars, Some(details)),
        Err(problem) => window.toast(&format!("“{name}” could not be read: {problem}")),
    });
}

/// Asks before deleting a page, in the web calendar's words, then deletes it.
fn ask_delete(window: &CalendarWindow, user_id: &str, page: &BookingPage) {
    let dialog = adw::AlertDialog::builder()
        .heading("Delete Booking Page?")
        .body(format!("“{}” will be deleted. Previously booked events won’t be deleted.", page.name()))
        .build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("delete", "Delete");
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let (window_, user, id) = (window.clone(), user_id.to_owned(), page.id.clone());
    dialog.connect_response(Some("delete"), move |_, _| {
        let Some(open) = edit::account(&window_, &user) else { return };
        let (window, id) = (window_.clone(), id.clone());
        tasks::run(async move { open.delete_booking_page(&id).await }, move |done| {
            match done {
                Ok(()) => window.toast("Booking page deleted"),
                Err(problem) => window.toast(&format!("The booking page could not be deleted: {problem}")),
            }
            read(&window);
        });
    });
    dialog.present(Some(window.window()));
}

/// The days of the week from `start`, as the person's weeks run.
fn weekdays(start: Weekday) -> Vec<Weekday> {
    (0..7).map(|offset| start.wrapping_add(offset)).collect()
}

/// The quarters of an hour a time may start and end at: the day's 96, and its end (24:00) for an end.
const QUARTERS: u32 = 96;

/// A quarter of an hour's place in the day as the desktop's clock shows it: "09:15"; the day's end "End of Day".
fn quarter_words(quarter: u32) -> String {
    if quarter >= QUARTERS {
        return "End of Day".to_owned();
    }
    super::views::clock(quarter_time(quarter))
}

fn quarter_time(quarter: u32) -> Time {
    Time::new((quarter / 4) as i8, ((quarter % 4) * 15) as i8, 0, 0).unwrap_or(Time::midnight())
}

/// One weekly time a guest may book in: its day and quarters of an hour (from, to).
struct TimeRow {
    row: adw::ActionRow,
    day: gtk::DropDown,
    from: gtk::DropDown,
    to: gtk::DropDown,
}

impl TimeRow {
    fn new(days: &[Weekday], day: Weekday, from: u32, to: u32) -> Self {
        let names: Vec<String> = days.iter().map(|day| weekday_name(*day).to_owned()).collect();
        let day_list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        day_list.set_selected(days.iter().position(|each| *each == day).unwrap_or(0) as u32);
        let quarters: Vec<String> = (0..=QUARTERS).map(quarter_words).collect();
        let quarters: Vec<&str> = quarters.iter().map(String::as_str).collect();
        let from_list = gtk::DropDown::from_strings(&quarters[..QUARTERS as usize]);
        from_list.set_selected(from.min(QUARTERS - 1));
        let to_list = gtk::DropDown::from_strings(&quarters);
        to_list.set_selected(to.min(QUARTERS));
        for (list, words) in [(&day_list, "Day"), (&from_list, "From"), (&to_list, "To")] {
            list.set_valign(gtk::Align::Center);
            list.update_property(&[gtk::accessible::Property::Label(words)]);
        }
        let row = adw::ActionRow::new();
        row.add_prefix(&day_list);
        row.add_suffix(&from_list);
        row.add_suffix(&gtk::Label::new(Some("to")));
        row.add_suffix(&to_list);
        Self { row, day: day_list, from: from_list, to: to_list }
    }

    fn read(&self, days: &[Weekday]) -> (Weekday, u32, u32) {
        (days.get(self.day.selected() as usize).copied().unwrap_or(Weekday::Monday), self.from.selected(), self.to.selected())
    }
}

fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

/// The first day of this week in `zone`, as the person's weeks start.
fn week_first(zone: &TimeZone, start: Weekday) -> Date {
    let today = jiff::Zoned::now().with_time_zone(zone.clone()).date();
    let back = (today.weekday().to_monday_zero_offset() - start.to_monday_zero_offset()).rem_euclid(7);
    today.checked_sub(jiff::Span::new().days(i64::from(back))).unwrap_or(today)
}

/// A weekly time as a range in this week, seconds since the Unix epoch: the page's slots repeat each week from it.
fn weekly_range(zone: &TimeZone, first: Date, start: Weekday, (day, from, to): (Weekday, u32, u32)) -> Option<(i64, i64)> {
    let offset = (day.to_monday_zero_offset() - start.to_monday_zero_offset()).rem_euclid(7);
    let date = first.checked_add(jiff::Span::new().days(i64::from(offset))).ok()?;
    let at = |quarter: u32| -> Option<i64> {
        let (day, time) = if quarter >= QUARTERS { (date.tomorrow().ok()?, Time::midnight()) } else { (date, quarter_time(quarter)) };
        Some(day.to_datetime(time).to_zoned(zone.clone()).ok()?.timestamp().as_second())
    };
    Some((at(from)?, at(to)?))
}

/// A range read back as its day and quarters of an hour in `zone`.
fn weekly_of(zone: &TimeZone, (start, end): (i64, i64)) -> Option<(Weekday, u32, u32)> {
    let quarter = |seconds: i64| -> Option<(Date, Weekday, u32)> {
        let at = jiff::Timestamp::from_second(seconds).ok()?.to_zoned(zone.clone());
        Some((at.date(), at.weekday(), (at.hour() as u32) * 4 + (at.minute() as u32) / 15))
    };
    let (date, day, from) = quarter(start)?;
    let (end_date, _, to) = quarter(end)?;
    // A time to midnight ends the day.
    let to = if end_date > date && to == 0 { QUARTERS } else { to };
    Some((day, from, to))
}

/// A single date's range as words: "Tue 5 Jan, 09:00 to 12:00".
fn dated_words(zone: &TimeZone, (start, end): (i64, i64)) -> String {
    let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|at| at.to_zoned(zone.clone())).ok();
    match (at(start), at(end)) {
        (Some(start), Some(end)) => format!("{}, {} to {}", super::views::short_day(start.date()), super::views::clock(start.time()), super::views::clock(end.time())),
        _ => String::new(),
    }
}

/// The calendars a booking can appear in: the person's own, writable and not disabled (the web form's
/// `useWriteableCalendars({ canBeDisabled: false, canBeShared: false })`).
fn homes(calendars: &[CalendarInfo]) -> Vec<CalendarInfo> {
    calendars.iter().filter(|calendar| calendar.kind == CalendarKind::Mine && calendar.writable && !calendar.disabled).cloned().collect()
}

/// The calendars whose events can make a time busy: every one the person sees, shared with them or subscribed to
/// included, but not the disabled ones or the holiday calendars, in the sidebar's order (the web form's
/// `availabilityCalendars`). Proton computes the busy times from the page's `ConflictCalendarIDs`, so no request is
/// involved in offering more of them.
fn conflict_candidates(calendars: &[CalendarInfo]) -> Vec<CalendarInfo> {
    calendars.iter().filter(|calendar| calendar.kind != CalendarKind::Holidays && !calendar.disabled).cloned().collect()
}

/// The ids to save as the calendars checked for conflicts: those switched on among the `offered`, then the ones the page
/// already had that are not offered (a calendar since disabled, or one the list does not hold), which Cera leaves as the
/// page has them.
fn conflict_ids(offered: &[(String, bool)], page_had: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = offered.iter().filter(|(_, on)| *on).map(|(id, _)| id.clone()).collect();
    ids.extend(page_had.iter().filter(|id| !offered.iter().any(|(offered, _)| offered == *id)).cloned());
    ids
}

/// The page's dialog: New Booking Page or the page's own, GNOME Calendar's editor's way.
fn build(window: &CalendarWindow, user_id: &str, calendars: &[CalendarInfo], details: Option<BookingDetails>) {
    let own = homes(calendars);
    if own.is_empty() {
        window.toast("A booking page needs a calendar of your own");
        return;
    }
    let fields = details.as_ref().map(BookingFields::of);
    let zone_name = fields.as_ref().map_or_else(|| window.zone_of().iana_name().unwrap_or("UTC").to_owned(), |fields| fields.timezone.clone());
    let zone = TimeZone::get(&zone_name).unwrap_or(TimeZone::UTC);
    let page = adw::PreferencesPage::new();

    let words = adw::PreferencesGroup::new();
    let title = adw::EntryRow::builder().title("Title").text(fields.as_ref().map_or("", |fields| fields.title.as_str())).build();
    let description = adw::EntryRow::builder().title("Description").text(fields.as_ref().map_or("", |fields| fields.description.as_str())).build();
    words.add(&title);
    words.add(&description);
    page.add(&words);

    let place = adw::PreferencesGroup::builder().title("Location").build();
    let meet = adw::SwitchRow::builder().title("Proton Meet Link").subtitle("Each booking gets its own meeting link").active(fields.as_ref().is_none_or(|fields| fields.with_meet_link)).build();
    let location = adw::EntryRow::builder().title("Location").text(fields.as_ref().map_or("", |fields| fields.location.as_str())).build();
    location.set_visible(!meet.is_active());
    {
        let location = location.clone();
        meet.connect_active_notify(move |meet| location.set_visible(!meet.is_active()));
    }
    place.add(&meet);
    place.add(&location);
    page.add(&place);

    let booking = adw::PreferencesGroup::builder().title("Booking").build();
    let calendar_ids: Vec<String> = own.iter().map(|calendar| calendar.id.clone()).collect();
    let calendar_combo = adw::ComboRow::builder().title("Calendar").model(&gtk::StringList::new(&own.iter().map(|calendar| calendar.name.as_str()).collect::<Vec<_>>())).build();
    if let Some(fields) = &fields {
        calendar_combo.set_selected(calendar_ids.iter().position(|id| *id == fields.calendar_id).unwrap_or(0) as u32);
        // Proton keeps a page in the calendar it was made in.
        calendar_combo.set_sensitive(false);
        calendar_combo.set_subtitle("A booking page stays in the calendar it was made in");
    }
    booking.add(&calendar_combo);
    let mut lengths = LENGTHS.to_vec();
    let length_now = fields.as_ref().map_or(DEFAULT_LENGTH, |fields| fields.length);
    if !lengths.contains(&length_now) {
        lengths.push(length_now);
        lengths.sort_unstable();
    }
    let length_words: Vec<String> = lengths.iter().map(|minutes| format!("{minutes} minutes")).collect();
    let length = adw::ComboRow::builder().title("Length").model(&gtk::StringList::new(&length_words.iter().map(String::as_str).collect::<Vec<_>>())).build();
    length.set_selected(lengths.iter().position(|minutes| *minutes == length_now).unwrap_or(0) as u32);
    booking.add(&length);
    let notice = adw::ComboRow::builder()
        .title("Minimum Notice")
        .model(&gtk::StringList::new(&MinimumNotice::ALL.iter().map(|notice| notice.label()).collect::<Vec<_>>()))
        .build();
    let notice_now = fields.as_ref().map_or(MinimumNotice::Off, |fields| fields.minimum_notice);
    notice.set_selected(MinimumNotice::ALL.iter().position(|each| *each == notice_now).unwrap_or(0) as u32);
    booking.add(&notice);
    page.add(&booking);

    // The times: weekly ones edited here; a page of single dates keeps its dates.
    let weekly = fields.as_ref().is_none_or(|fields| fields.weekly);
    let start = window.week_start();
    let days = weekdays(start);
    let times = adw::PreferencesGroup::builder().title("Available Times").build();
    let rows: Rc<RefCell<Vec<TimeRow>>> = Rc::default();
    if weekly {
        times.set_description(Some(&format!("Every week, in {}", cera_calendar::zones::proton_zone(&zone_name))));
        let ranges: Vec<(Weekday, u32, u32)> = match &fields {
            Some(fields) => fields.ranges.iter().filter_map(|range| weekly_of(&zone, *range)).collect(),
            // The web calendar's first times: the working days from 9:00 to 17:00.
            None => days.iter().filter(|day| !matches!(day, Weekday::Saturday | Weekday::Sunday)).map(|day| (*day, 36, 68)).collect(),
        };
        for (day, from, to) in ranges {
            let row = TimeRow::new(&days, day, from, to);
            add_remove(&times, &row.row);
            times.add(&row.row);
            rows.borrow_mut().push(row);
        }
        let add = adw::ButtonRow::builder().title("Add Time").start_icon_name("list-add-symbolic").build();
        {
            let (times, rows, days, add_row) = (times.clone(), Rc::clone(&rows), days.clone(), add.clone());
            add.connect_activated(move |_| {
                let row = TimeRow::new(&days, days[0], 36, 68);
                add_remove(&times, &row.row);
                times.remove(&add_row);
                times.add(&row.row);
                times.add(&add_row);
                rows.borrow_mut().push(row);
            });
        }
        times.add(&add);
    } else {
        times.set_description(Some("On these dates, as the page was made: Cera keeps them as they are"));
        for range in fields.as_ref().map(|fields| fields.ranges.clone()).unwrap_or_default() {
            let row = adw::ActionRow::builder().title(dated_words(&zone, range)).build();
            row.add_css_class("property");
            times.add(&row);
        }
    }
    page.add(&times);

    let conflicts = adw::PreferencesGroup::builder().title("Check for Conflicts").description("Times busy in these calendars are not offered").build();
    let candidates = conflict_candidates(calendars);
    let checked: Vec<(String, adw::SwitchRow)> = candidates
        .iter()
        .map(|calendar| {
            let on = fields.as_ref().is_some_and(|fields| fields.conflict_calendars.contains(&calendar.id));
            let row = adw::SwitchRow::builder().title(&calendar.name).active(on).build();
            conflicts.add(&row);
            (calendar.id.clone(), row)
        })
        .collect();
    page.add(&conflicts);
    let kept_conflicts: Vec<String> = fields.as_ref().map(|fields| fields.conflict_calendars.clone()).unwrap_or_default();

    let editing = details.clone();
    if let Some(details) = &details {
        let foot = adw::PreferencesGroup::new();
        let delete = adw::ButtonRow::builder().title("Delete Booking Page…").build();
        delete.add_css_class("destructive-action");
        foot.add(&delete);
        page.add(&foot);
        let (window, user, listed) = (window.clone(), user_id.to_owned(), details.page.clone());
        delete.connect_activated(move |row| {
            if let Some(dialog) = row.ancestor(adw::Dialog::static_type()).and_downcast::<adw::Dialog>() {
                dialog.close();
            }
            ask_delete(&window, &user, &listed);
        });
    }

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let save = gtk::Button::builder().label(if details.is_some() { "Save" } else { "Create" }).css_classes(["suggested-action"]).tooltip_text("Save (Ctrl+S)").build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    toolbar.add_top_bar(&header);
    if let Some(details) = &details
        && (!details.page.verified || !details.slots_verified)
    {
        toolbar.add_top_bar(&adw::Banner::builder().title("This page’s signatures could not be verified: saving signs it again").revealed(true).build());
    }
    toolbar.set_content(Some(&page));
    let heading = details.as_ref().map_or_else(|| "New Booking Page".to_owned(), |details| details.page.name().to_owned());
    let dialog = adw::Dialog::builder().title(&heading).content_width(520).content_height(720).child(&toolbar).build();
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }

    let first_field = title.clone();
    let saving = {
        let (window, dialog, user) = (window.clone(), dialog.clone(), user_id.to_owned());
        let kept_ranges = fields.as_ref().map(|fields| fields.ranges.clone()).unwrap_or_default();
        Rc::new(move || {
            let calendar_id = match &editing {
                Some(details) => details.page.calendar_id.clone(),
                None => calendar_ids.get(calendar_combo.selected() as usize).cloned().unwrap_or_default(),
            };
            let ranges = if weekly {
                let first = week_first(&zone, start);
                rows.borrow().iter().filter(|row| row.row.is_visible()).filter_map(|row| weekly_range(&zone, first, start, row.read(&days))).collect()
            } else {
                kept_ranges.clone()
            };
            let fields = BookingFields {
                calendar_id,
                title: title.text().trim().to_owned(),
                description: description.text().trim().to_owned(),
                location: location.text().trim().to_owned(),
                with_meet_link: meet.is_active(),
                timezone: zone_name.clone(),
                weekly,
                length: lengths.get(length.selected() as usize).copied().unwrap_or(DEFAULT_LENGTH),
                ranges,
                minimum_notice: MinimumNotice::ALL.get(notice.selected() as usize).copied().unwrap_or_default(),
                conflict_calendars: conflict_ids(&checked.iter().map(|(id, row)| (id.clone(), row.is_active())).collect::<Vec<_>>(), &kept_conflicts),
            };
            if let Some(problem) = fields.problem() {
                window.toast(&problem);
                return;
            }
            let Some(open) = edit::account(&window, &user) else { return };
            // The dialog waits for Proton's answer, so a refusal (a plan's last page taken) loses nothing typed.
            dialog.set_sensitive(false);
            let (this, editing, name, dialog) = (window.clone(), editing.clone(), fields.title.clone(), dialog.clone());
            tasks::run(
                async move {
                    match &editing {
                        Some(details) => open.update_booking_page(details, &fields).await,
                        None => open.create_booking_page(&fields).await,
                    }
                },
                move |done| match done {
                    Ok(_) => {
                        dialog.close();
                        this.toast(&format!("Saved “{name}”"));
                        // The core keeps the list as Proton now has it: read again, nothing is asked.
                        read(&this);
                    }
                    Err(problem) => {
                        dialog.set_sensitive(true);
                        this.toast(&format!("“{name}” could not be saved: {problem}"));
                    }
                },
            );
        })
    };
    {
        let saving = Rc::clone(&saving);
        save.connect_clicked(move |_| saving());
    }
    let keys = gtk::ShortcutController::new();
    keys.set_scope(gtk::ShortcutScope::Managed);
    for trigger in ["<Control>s", "<Control>Return"] {
        let saving = Rc::clone(&saving);
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(trigger),
            Some(gtk::CallbackAction::new(move |_, _| {
                saving();
                glib::Propagation::Stop
            })),
        ));
    }
    dialog.add_controller(keys);
    dialog.set_default_widget(Some(&save));
    dialog.present(Some(window.window()));
    first_field.grab_focus();
}

/// A weekly time's Remove button, which hides its row (read as removed when saved).
fn add_remove(group: &adw::PreferencesGroup, row: &adw::ActionRow) {
    let remove = gtk::Button::builder().icon_name("user-trash-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Remove Time").build();
    let (group, weak) = (group.clone(), row.downgrade());
    remove.connect_clicked(move |_| {
        if let Some(row) = weak.upgrade() {
            row.set_visible(false);
            group.grab_focus();
        }
    });
    row.add_suffix(&remove);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar(id: &str, kind: CalendarKind, writable: bool, disabled: bool) -> CalendarInfo {
        CalendarInfo {
            id: id.to_owned(),
            name: id.to_owned(),
            color: "#273EB2".to_owned(),
            kind,
            email: "a@example.org".to_owned(),
            owner: "a@example.org".to_owned(),
            shown_at_proton: true,
            member_id: String::new(),
            description: String::new(),
            writable,
            disabled,
        }
    }

    /// Bookings appear in the person's own writable calendars; conflicts are checked against every calendar they see
    /// but the disabled and the holidays, in the sidebar's order, and what a page already checks is kept (as the web
    /// form's calendar field has it).
    #[test]
    fn bookings_go_to_own_calendars_and_conflicts_come_from_every_visible_one() {
        let list = [
            calendar("mine", CalendarKind::Mine, true, false),
            calendar("mine-off", CalendarKind::Mine, true, true),
            calendar("shared", CalendarKind::Shared, true, false),
            calendar("feed", CalendarKind::Subscribed, false, false),
            calendar("days", CalendarKind::Holidays, false, false),
        ];
        let ids = |calendars: Vec<CalendarInfo>| calendars.into_iter().map(|calendar| calendar.id).collect::<Vec<_>>();
        assert_eq!(ids(homes(&list)), ["mine"], "own, writable, not disabled: never shared, subscribed or holidays");
        assert_eq!(ids(conflict_candidates(&list)), ["mine", "shared", "feed"], "shared and subscribed too, in order, not disabled or holidays");

        let offered = [("mine".to_owned(), true), ("shared".to_owned(), false), ("feed".to_owned(), true)];
        let had = vec!["mine-off".to_owned(), "feed".to_owned(), "gone".to_owned()];
        assert_eq!(conflict_ids(&offered, &had), ["mine", "feed", "mine-off", "gone"], "checked ones, then those not offered kept, none twice");
        assert_eq!(conflict_ids(&[("feed".to_owned(), false)], &["feed".to_owned()]), Vec::<String>::new(), "an offered one switched off is dropped");
    }

    /// A weekly time made in this week reads back as the same day and quarters, in summer time and in winter.
    #[test]
    fn a_weekly_time_reads_back_as_it_was_set() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        for first in [jiff::civil::date(2027, 1, 4), jiff::civil::date(2027, 7, 5)] {
            for set in [(Weekday::Monday, 36, 68), (Weekday::Sunday, 0, 95), (Weekday::Wednesday, 53, 54), (Weekday::Friday, 64, QUARTERS)] {
                let range = weekly_range(&zone, first, Weekday::Monday, set).expect("a range");
                assert_eq!(weekly_of(&zone, range), Some(set), "{first} {set:?}");
            }
        }
        let sunday_first = weekly_range(&zone, jiff::civil::date(2027, 1, 3), Weekday::Sunday, (Weekday::Monday, 36, 40)).expect("a range");
        let monday = jiff::civil::date(2027, 1, 4).at(9, 0, 0, 0).to_zoned(zone.clone()).expect("a time").timestamp().as_second();
        assert_eq!(sunday_first.0, monday, "a week from Sunday has its Monday the day after");
    }

    #[test]
    fn the_week_runs_from_its_first_day() {
        assert_eq!(weekdays(Weekday::Sunday)[..2], [Weekday::Sunday, Weekday::Monday]);
        assert_eq!(weekdays(Weekday::Monday).len(), 7);
    }
}
