//! The grid's views, drawn from the core's layout (`cera_calendar::view`): Day and Week (the days' heads, the all-day
//! row, the time grid with overlapping events side by side and the now-line in the accent colour, scrolled to the
//! working day), Month (each day's events and its "3 more") and Agenda (a list of days). Every event is a button in
//! its calendar's colour with its title and time, so it is read by a screen reader and reached by Tab in reading
//! order; Return or a click opens its popover.

use std::cell::Cell;
use std::collections::HashMap;

use adw::prelude::*;
use cera_calendar::recurrence::When;
use cera_calendar::view::{Period, Strip, View, agenda, lay_out_days, lay_out_weeks};
use gtk::{gdk, glib, graphene};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use super::canvas::Canvas;
use super::{CalendarWindow, Item, style};

/// An hour's height in the time grid.
const HOUR: i32 = 48;
/// The hours' column.
const GUTTER: i32 = 60;
/// A bar's height in the all-day row and the month.
const BAR: i32 = 22;
/// A month day's number above its events.
const DAY_HEAD: i32 = 26;
/// The working day the time grid opens at.
const WORKING_DAY: i32 = 8;

thread_local! {
    /// The month's rows for events, as its last size gave room for.
    static MONTH_ROWS: Cell<usize> = const { Cell::new(3) };
}

/// A view as drawn: its widget, each occurrence's widget by key, the time grid's scroll and what ticks.
pub struct Built {
    pub widget: gtk::Widget,
    pub buttons: HashMap<String, gtk::Widget>,
    pub scroll: Option<gtk::Adjustment>,
    ticking: Vec<Canvas>,
}

impl Built {
    /// The minute changed: the now-line moves.
    pub fn tick(&self) {
        for canvas in &self.ticking {
            canvas.queue_draw();
        }
    }
}

/// A time of day as the desktop's clock shows it: "14:05", or "2:05 PM".
pub fn clock(time: Time) -> String {
    let pattern = if crate::clock::twelve_hour() { "%-I:%M %p" } else { "%H:%M" };
    time.strftime(pattern).to_string()
}

/// A day, short: "Mon 28 Dec".
pub fn short_day(date: Date) -> String {
    date.strftime("%a %-d %b").to_string()
}

/// When an occurrence is, in `zone`: "10:00 to 11:00", "All Day", "Thu 24 Dec to Sat 26 Dec", "Mon 28 Dec, 22:00 to
/// Tue 29 Dec, 01:00".
pub fn when_text(when: &When, zone: &TimeZone) -> String {
    match when {
        When::AllDay { first, last } if first == last => "All Day".to_owned(),
        When::AllDay { first, last } => format!("{} to {}", short_day(*first), short_day(*last)),
        When::Timed { start, end } => {
            let (start, end) = (start.with_time_zone(zone.clone()), end.with_time_zone(zone.clone()));
            if start.date() == end.date() || (end.time() == Time::midnight() && end.date() == start.date().tomorrow().unwrap_or(end.date())) {
                format!("{} to {}", clock(start.time()), clock(end.time()))
            } else {
                format!("{}, {} to {}, {}", short_day(start.date()), clock(start.time()), short_day(end.date()), clock(end.time()))
            }
        }
    }
}

/// The day an occurrence starts on, in `zone`.
pub fn first_day(when: &When, zone: &TimeZone) -> Date {
    match when {
        When::AllDay { first, .. } => *first,
        When::Timed { start, .. } => start.with_time_zone(zone.clone()).date(),
    }
}

/// What a screen reader says for an event: "Lunch, 12:30 to 13:30, Work, invitation not answered".
fn spoken(item: &Item, zone: &TimeZone) -> String {
    let mut parts = vec![title_of(item), when_text(&item.occurrence.occurrence.when, zone), item.calendar.name.clone()];
    if unanswered(item) {
        parts.push("invitation not answered".to_owned());
    }
    if item.occurrence.waiting {
        parts.push("waiting to be sent".to_owned());
    }
    if item.occurrence.cancelled {
        parts.push("cancelled".to_owned());
    }
    parts.join(", ")
}

pub fn title_of(item: &Item) -> String {
    let title = item.occurrence.summary.trim();
    if title.is_empty() { "(No Title)".to_owned() } else { title.to_owned() }
}

fn unanswered(item: &Item) -> bool {
    item.occurrence.invited.is_some_and(|invited| invited.answer.is_none())
}

/// An event's button: its title, and its time unless `compact` puts the time before the title on one line.
fn event_button(window: &CalendarWindow, item: &Item, compact: bool, timed_prefix: bool) -> gtk::Button {
    let zone = window.zone_of();
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Start).build();
    let line = gtk::Box::builder().spacing(4).build();
    if item.occurrence.waiting {
        let clock = gtk::Image::from_icon_name("document-open-recent-symbolic");
        clock.set_pixel_size(12);
        clock.set_tooltip_text(Some("Waiting to be sent"));
        line.append(&clock);
    }
    let mut title = title_of(item);
    if compact && timed_prefix && let When::Timed { start, .. } = &item.occurrence.occurrence.when {
        title = format!("{} {title}", clock(start.with_time_zone(zone.clone()).time()));
    }
    let title_label = gtk::Label::builder()
        .label(&title)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .width_chars(1)
        .css_classes(["cera-event-title"])
        .build();
    line.append(&title_label);
    content.append(&line);
    if !compact {
        let time = gtk::Label::builder()
            .label(when_text(&item.occurrence.occurrence.when, &zone))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(1)
            .css_classes(["cera-event-time"])
            .build();
        content.append(&time);
    }
    let button = gtk::Button::builder().child(&content).overflow(gtk::Overflow::Hidden).build();
    button.add_css_class("cera-event");
    button.add_css_class(&style::class(&item.calendar.color));
    if unanswered(item) {
        button.add_css_class("invited");
    }
    if item.occurrence.cancelled {
        button.add_css_class("cancelled");
    }
    let spoken = spoken(item, &zone);
    button.set_tooltip_text(Some(&spoken));
    button.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    let (window, item) = (window.clone(), item.clone());
    button.connect_clicked(move |button| window.open_item(&item, button.upcast_ref()));
    button
}

/// Draws `period` with `items` (those touching it), `keep` the time grid's scroll to keep.
pub fn build(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, keep: Option<f64>) -> Built {
    match period.view {
        View::Day | View::Week => days(window, period, items, today, keep),
        View::Month => month(window, period, items, today),
        View::Agenda => agenda_view(window, period, items, today),
    }
}

fn line_colour(widget: &gtk::Widget, alpha: f32) -> gdk::RGBA {
    let colour = widget.color();
    gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), alpha)
}

fn day_width(width: i32, days: i64) -> f64 {
    f64::from((width - GUTTER).max(1)) / days.max(1) as f64
}

/// A day's head: "Mon 28", a button that shows the day.
fn day_head(window: &CalendarWindow, date: Date, today: Date) -> gtk::Button {
    let button = gtk::Button::builder().label(date.strftime("%a %-d").to_string()).css_classes(["flat", "cera-day-head"]).build();
    if date == today {
        button.add_css_class("today");
    }
    button.set_tooltip_text(Some(&date.strftime("Show %A %-d %B").to_string()));
    let window = window.clone();
    button.connect_clicked(move |_| window.show_day(date));
    button
}

fn days(window: &CalendarWindow, period: &Period, items: &[Item], today: Date, keep: Option<f64>) -> Built {
    let events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| item.laid).collect();
    let laid = lay_out_days(&events, period);
    let mut buttons = HashMap::new();
    let days = period.days;

    // The days' heads.
    let head = Canvas::default();
    head.set_height(36);
    let heads: Vec<gtk::Widget> = (0..days).map(|index| day_head(window, period.day(index), today).upcast()).collect();
    head.set_children(
        heads,
        Box::new(move |width, height| {
            let day = day_width(width, days);
            (0..days).map(|index| (GUTTER + (index as f64 * day) as i32, 2, day as i32, height - 4)).collect()
        }),
    );

    // The all-day row.
    let all_day = Canvas::default();
    let rows = i32::try_from(laid.all_day.rows.max(1)).unwrap_or(1);
    all_day.set_height(rows * (BAR + 2) + 6);
    let mut bars: Vec<gtk::Widget> = Vec::new();
    let mut places: Vec<(i64, i64, i32)> = Vec::new();
    let caption = gtk::Label::builder().label("All Day").css_classes(["caption", "dimmed"]).xalign(1.0).yalign(0.5).build();
    bars.push(caption.upcast());
    places.push((-1, -1, 0));
    for strip in &laid.all_day.strips {
        if let Strip::Bar { event, row, first, end } = strip {
            let button = event_button(window, &items[*event], true, false);
            buttons.insert(items[*event].key(), button.clone().upcast());
            bars.push(button.upcast());
            places.push((*first as i64, *end as i64, i32::try_from(*row).unwrap_or(0)));
        }
    }
    all_day.set_children(
        bars,
        Box::new(move |width, height| {
            let day = day_width(width, days);
            places
                .iter()
                .map(|(first, end, row)| {
                    if *first < 0 {
                        return (0, 0, GUTTER - 8, height);
                    }
                    let x = GUTTER + (*first as f64 * day) as i32 + 1;
                    let w = ((*end - *first) as f64 * day) as i32 - 3;
                    (x, 3 + row * (BAR + 2), w, BAR)
                })
                .collect()
        }),
    );

    // The time grid.
    let grid = Canvas::default();
    grid.set_height(24 * HOUR);
    let mut blocks: Vec<gtk::Widget> = Vec::new();
    let mut spots: Vec<(usize, i64, i64, usize, usize)> = Vec::new();
    for block in &laid.blocks {
        let item = &items[block.event];
        let short = block.end - block.start < 45;
        let button = event_button(window, item, short, false);
        buttons.entry(item.key()).or_insert_with(|| button.clone().upcast());
        blocks.push(button.upcast());
        spots.push((block.day, block.start, block.end, block.column, block.columns));
    }
    grid.set_children(
        blocks,
        Box::new(move |width, _| {
            let day = day_width(width, days);
            spots
                .iter()
                .map(|(at, start, end, column, columns)| {
                    let column_width = day / (*columns).max(1) as f64;
                    let x = GUTTER as f64 + *at as f64 * day + *column as f64 * column_width;
                    let y = (*start as f64 / 60.0 * f64::from(HOUR)) as i32;
                    let h = ((*end - *start) as f64 / 60.0 * f64::from(HOUR)) as i32;
                    (x as i32 + 1, y + 1, column_width as i32 - 3, (h - 2).max(14))
                })
                .collect()
        }),
    );
    let zone = window.zone_of();
    let today_index = (0..days).find(|index| period.day(*index) == today);
    grid.set_draw(Box::new(move |widget, snapshot, width, height| {
        let line = line_colour(widget, 0.12);
        let text = line_colour(widget, 0.6);
        let day = day_width(width, days);
        if let Some(index) = today_index {
            let tint = adw::StyleManager::default().accent_color_rgba();
            let tint = gdk::RGBA::new(tint.red(), tint.green(), tint.blue(), 0.05);
            snapshot.append_color(&tint, &graphene::Rect::new(GUTTER as f32 + (index as f64 * day) as f32, 0.0, day as f32, height as f32));
        }
        for hour in 0..24 {
            let y = (hour * HOUR) as f32;
            snapshot.append_color(&line, &graphene::Rect::new(GUTTER as f32, y, (width - GUTTER) as f32, 1.0));
            if hour > 0 {
                let label = clock(Time::constant(hour as i8, 0, 0, 0));
                let layout = widget.create_pango_layout(Some(&label));
                let font = gtk::pango::FontDescription::from_string("9");
                layout.set_font_description(Some(&font));
                let (w, h) = layout.pixel_size();
                snapshot.save();
                snapshot.translate(&graphene::Point::new((GUTTER - 8 - w) as f32, y - h as f32 / 2.0));
                snapshot.append_layout(&layout, &text);
                snapshot.restore();
            }
        }
        for index in 0..=days {
            let x = GUTTER as f32 + (index as f64 * day) as f32;
            snapshot.append_color(&line, &graphene::Rect::new(x, 0.0, 1.0, height as f32));
        }
        if let Some(index) = today_index {
            let now = jiff::Timestamp::now().to_zoned(zone.clone());
            let minutes = i32::from(now.hour()) * 60 + i32::from(now.minute());
            let y = minutes as f32 / 60.0 * HOUR as f32;
            let accent = adw::StyleManager::default().accent_color_rgba();
            let x = GUTTER as f32 + (index as f64 * day) as f32;
            snapshot.append_color(&accent, &graphene::Rect::new(x, y - 1.0, day as f32, 2.0));
            let dot = gtk::gsk::RoundedRect::from_rect(graphene::Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0);
            snapshot.push_rounded_clip(&dot);
            snapshot.append_color(&accent, &graphene::Rect::new(x - 4.0, y - 4.0, 8.0, 8.0));
            snapshot.pop();
        }
    }));
    grid.update_property(&[gtk::accessible::Property::Label("Events by the hour")]);
    let scrolled = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&grid).build();
    let adjustment = scrolled.vadjustment();
    // Opened at the working day, or an hour before now when later; kept where it was when the same period is drawn
    // again.
    let start = match keep {
        Some(value) if value >= 0.0 => value,
        _ => {
            let now = jiff::Timestamp::now().to_zoned(window.zone_of());
            let hour = if today_index.is_some() { (i32::from(now.hour()) - 1).max(WORKING_DAY) } else { WORKING_DAY };
            f64::from(hour.min(16) * HOUR)
        }
    };
    // Once the grid has its size: the first frame it is drawn in.
    {
        let adjustment = adjustment.clone();
        scrolled.add_tick_callback(move |_, _| {
            if adjustment.page_size() <= 0.0 || adjustment.upper() <= adjustment.page_size() {
                return glib::ControlFlow::Continue;
            }
            adjustment.set_value(start.min(adjustment.upper() - adjustment.page_size()));
            glib::ControlFlow::Break
        });
    }

    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    page.append(&head);
    page.append(&all_day);
    page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    page.append(&scrolled);
    Built { widget: page.upcast(), buttons, scroll: Some(adjustment), ticking: vec![grid] }
}

fn month(window: &CalendarWindow, period: &Period, items: &[Item], today: Date) -> Built {
    let events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| item.laid).collect();
    let rows = MONTH_ROWS.with(Cell::get);
    let weeks_laid = lay_out_weeks(&events, period, rows.max(1));
    let weeks = period.weeks();
    let mut buttons = HashMap::new();

    // The weekdays' names.
    let names = Canvas::default();
    names.set_height(24);
    let labels: Vec<gtk::Widget> = (0..7)
        .map(|index| gtk::Label::builder().label(period.day(index).strftime("%a").to_string()).css_classes(["caption", "dimmed"]).build().upcast())
        .collect();
    names.set_children(
        labels,
        Box::new(|width, height| {
            let day = f64::from(width) / 7.0;
            (0..7).map(|index| ((f64::from(index) * day) as i32, 0, day as i32, height)).collect()
        }),
    );

    let grid = Canvas::default();
    grid.set_vexpand(true);
    let mut children: Vec<gtk::Widget> = Vec::new();
    // Each child's week, first day, end day (exclusive) and row; a row of -1 is the day's number.
    let mut spots: Vec<(i64, i64, i64, i32)> = Vec::new();
    let month_number = period.anchor.month();
    for index in 0..period.days {
        let date = period.day(index);
        let number = gtk::Button::builder().label(date.day().to_string()).css_classes(["flat", "cera-day-number"]).halign(gtk::Align::Start).build();
        if date == today {
            number.add_css_class("today");
        }
        if date.month() != month_number {
            number.add_css_class("dimmed");
        }
        number.set_tooltip_text(Some(&date.strftime("Show %A %-d %B").to_string()));
        let window = window.clone();
        number.connect_clicked(move |_| window.show_day(date));
        children.push(number.upcast());
        spots.push((index / 7, index % 7, index % 7 + 1, -1));
    }
    for (week, row) in weeks_laid.iter().enumerate() {
        let week = week as i64;
        for strip in &row.strips {
            match strip {
                Strip::Bar { event, row, first, end } => {
                    let item = &items[*event];
                    let button = event_button(window, item, true, true);
                    buttons.entry(item.key()).or_insert_with(|| button.clone().upcast());
                    children.push(button.upcast());
                    spots.push((week, *first as i64, *end as i64, i32::try_from(*row).unwrap_or(0)));
                }
                Strip::More { day, count } => {
                    let date = period.day(week * 7 + *day as i64);
                    let more = gtk::Button::builder().label(format!("{count} more")).css_classes(["flat", "cera-more"]).build();
                    more.set_tooltip_text(Some(&date.strftime("Show %A %-d %B").to_string()));
                    let window = window.clone();
                    more.connect_clicked(move |_| window.show_day(date));
                    children.push(more.upcast());
                    spots.push((week, *day as i64, *day as i64 + 1, i32::try_from(rows.max(1)).unwrap_or(1)));
                }
            }
        }
    }
    grid.set_children(
        children,
        Box::new(move |width, height| {
            let day = f64::from(width) / 7.0;
            let week_height = f64::from(height) / weeks.max(1) as f64;
            spots
                .iter()
                .map(|(week, first, end, row)| {
                    let top = (*week as f64 * week_height) as i32;
                    let x = (*first as f64 * day) as i32;
                    let w = ((*end - *first) as f64 * day) as i32;
                    if *row < 0 {
                        return (x + 2, top + 2, w.min(40), DAY_HEAD - 4);
                    }
                    (x + 2, top + DAY_HEAD + row * (BAR + 2), w - 4, BAR)
                })
                .collect()
        }),
    );
    let today_index = (0..period.days).find(|index| period.day(*index) == today);
    grid.set_draw(Box::new(move |widget, snapshot, width, height| {
        let line = line_colour(widget, 0.12);
        let day = f64::from(width) / 7.0;
        let week_height = f64::from(height) / weeks.max(1) as f64;
        if let Some(index) = today_index {
            let tint = adw::StyleManager::default().accent_color_rgba();
            let tint = gdk::RGBA::new(tint.red(), tint.green(), tint.blue(), 0.06);
            let (week, weekday) = (index / 7, index % 7);
            snapshot.append_color(
                &tint,
                &graphene::Rect::new((weekday as f64 * day) as f32, (week as f64 * week_height) as f32, day as f32, week_height as f32),
            );
        }
        for week in 0..=weeks {
            snapshot.append_color(&line, &graphene::Rect::new(0.0, (week as f64 * week_height) as f32, width as f32, 1.0));
        }
        for index in 0..=7 {
            snapshot.append_color(&line, &graphene::Rect::new((f64::from(index) * day) as f32, 0.0, 1.0, height as f32));
        }
    }));
    // The rows a week has room for follow the window's height: drawn again when that changes.
    {
        let window = window.clone();
        grid.on_resized(move |_, height| {
            let week_height = height / i32::try_from(weeks.max(1)).unwrap_or(1);
            let room = usize::try_from(((week_height - DAY_HEAD) / (BAR + 2) - 1).max(1)).unwrap_or(1);
            if MONTH_ROWS.with(|rows| rows.replace(room)) != room {
                window.redraw();
            }
        });
    }
    grid.update_property(&[gtk::accessible::Property::Label("Events by the day")]);
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    page.append(&names);
    page.append(&grid);
    Built { widget: page.upcast(), buttons, scroll: None, ticking: Vec::new() }
}

fn agenda_view(window: &CalendarWindow, period: &Period, items: &[Item], today: Date) -> Built {
    let events: Vec<cera_calendar::layout::Event> = items.iter().map(|item| item.laid).collect();
    let days = agenda(&events, period, today);
    let zone = window.zone_of();
    let mut buttons = HashMap::new();
    let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(12).margin_end(12).margin_bottom(24).build();
    let mut today_heading: Option<gtk::Widget> = None;
    for (date, found) in days {
        let heading = if date == today {
            "Today".to_owned()
        } else if Some(date) == today.tomorrow().ok() {
            "Tomorrow".to_owned()
        } else {
            date.strftime("%A %-d %B").to_string()
        };
        let label = gtk::Label::builder().label(&heading).xalign(0.0).css_classes(["cera-agenda-day"]).build();
        if date == today {
            label.add_css_class("today");
            today_heading = Some(label.clone().upcast());
        }
        label.update_property(&[gtk::accessible::Property::Label(&date.strftime("%A %-d %B").to_string())]);
        list.append(&label);
        let rows = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
        if found.is_empty() {
            rows.append(&adw::ActionRow::builder().title("No Events").css_classes(["dimmed"]).build());
        }
        for at in found {
            let item = &items[at];
            let mut subtitle = when_text(&item.occurrence.occurrence.when, &zone);
            if let Some(place) = &item.occurrence.location {
                subtitle = format!("{subtitle} · {place}");
            }
            if unanswered(item) {
                subtitle = format!("{subtitle} · Invitation, not answered");
            }
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(&title_of(item))).subtitle(glib::markup_escape_text(&subtitle)).activatable(true).build();
            let dot = gtk::Box::builder().valign(gtk::Align::Center).css_classes(["cera-dot"]).build();
            dot.add_css_class(&style::class(&item.calendar.color));
            row.add_prefix(&dot);
            if item.occurrence.waiting {
                let clock = gtk::Image::from_icon_name("document-open-recent-symbolic");
                clock.set_tooltip_text(Some("Waiting to be sent"));
                row.add_suffix(&clock);
            }
            row.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(&spoken(item, &zone))]);
            let (window, item) = (window.clone(), item.clone());
            row.connect_activated(move |row| window.open_item(&item, row.upcast_ref()));
            buttons.entry(items[at].key()).or_insert_with(|| row.clone().upcast());
            rows.append(&row);
        }
        list.append(&rows);
    }
    let clamp = adw::Clamp::builder().maximum_size(720).child(&list).build();
    let scrolled = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build();
    // Today in sight when it is in the month.
    if let Some(heading) = today_heading {
        let adjustment = scrolled.vadjustment();
        scrolled.add_tick_callback(move |_, _| {
            if adjustment.page_size() <= 0.0 {
                return glib::ControlFlow::Continue;
            }
            if adjustment.upper() > adjustment.page_size()
                && let Some(point) = heading.compute_point(&clamp, &graphene::Point::new(0.0, 0.0))
            {
                adjustment.set_value(f64::from(point.y()).min(adjustment.upper() - adjustment.page_size()));
            }
            glib::ControlFlow::Break
        });
    }
    Built { widget: scrolled.upcast(), buttons, scroll: None, ticking: Vec::new() }
}
