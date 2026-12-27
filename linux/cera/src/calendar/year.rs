//! The Year view (DESIGN.md, "The Calendar window"): the year's twelve months as mini months, each day shaded by how many
//! events it holds (`cera_calendar::view::heat`, the same levels on both platforms) and today marked. A click on a day
//! opens Day, a click on a month's name opens Month. The days are the core's (`cera_calendar::view::year_months`,
//! `day_counts`); this only draws them. Every day is a button with its count in its name, so the shading is never the
//! only way to read it.

use adw::prelude::*;
use cera_calendar::layout;
use cera_calendar::view::{Period, day_counts, heat, year_months};
use gtk::{glib, graphene};
use jiff::civil::Date;

use super::{CalendarWindow, Item};

/// The year's months with `items` (those touching it) counted by day.
pub fn build(window: &CalendarWindow, period: &Period, items: &[Item], today: Date) -> gtk::Widget {
    let events: Vec<layout::Event> = items.iter().map(|item| item.laid).collect();
    let counts = day_counts(&events, period);
    let numbers = window.week_numbers();
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["cera-year"])
        .homogeneous(true)
        .min_children_per_line(2)
        .max_children_per_line(4)
        .column_spacing(18)
        .row_spacing(18)
        .valign(gtk::Align::Start)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(18)
        .margin_end(18)
        .build();
    let mut this_month = None;
    for month in year_months(period, window.week_start()) {
        let cell = month_cell(window, period, &month, &counts, today, numbers);
        if (month.anchor.year(), month.anchor.month()) == (today.year(), today.month()) {
            this_month = Some(cell.clone());
        }
        flow.append(&cell);
    }
    flow.update_property(&[gtk::accessible::Property::Label(&period.title(false))]);
    let clamp = adw::Clamp::builder().maximum_size(1100).child(&flow).build();
    let scrolled = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build();
    // This year, its month in sight, as the agenda keeps today in sight.
    if let Some(cell) = this_month {
        let adjustment = scrolled.vadjustment();
        let clamp = clamp.clone();
        scrolled.add_tick_callback(move |_, _| {
            if adjustment.page_size() <= 0.0 {
                return glib::ControlFlow::Continue;
            }
            if adjustment.upper() > adjustment.page_size()
                && let Some(point) = cell.compute_point(&clamp, &graphene::Point::new(0.0, 0.0))
            {
                adjustment.set_value((f64::from(point.y()) - 12.0).clamp(0.0, adjustment.upper() - adjustment.page_size()));
            }
            glib::ControlFlow::Break
        });
    }
    scrolled.upcast()
}

/// One month: its name above its weeks, the days of other months left blank.
fn month_cell(window: &CalendarWindow, year: &Period, month: &Period, counts: &[usize], today: Date, numbers: bool) -> gtk::Widget {
    let first = month.anchor.first_of_month();
    let name = gtk::Button::builder().label(first.strftime("%B").to_string()).css_classes(["flat", "heading", "cera-year-month"]).halign(gtk::Align::Start).build();
    if (today.year(), today.month()) == (first.year(), first.month()) {
        name.add_css_class("today");
    }
    name.set_tooltip_text(Some(&first.strftime("Show %B %Y").to_string()));
    {
        let window = window.clone();
        name.connect_clicked(move |_| window.show_month(first));
    }
    let grid = gtk::Grid::builder().column_homogeneous(true).row_spacing(1).column_spacing(1).build();
    let offset = i32::from(numbers);
    for column in 0..7 {
        let label = gtk::Label::builder().css_classes(["caption", "dimmed"]).build();
        label.set_label(&month.day(column).strftime("%a").to_string().chars().take(2).collect::<String>());
        label.set_accessible_role(gtk::AccessibleRole::Presentation);
        grid.attach(&label, offset + column as i32, 0, 1, 1);
    }
    for week in 0..month.weeks() {
        if numbers {
            let number = cera_calendar::editing::week_number(month.day(week * 7), 7);
            let label = gtk::Label::builder().label(number.to_string()).css_classes(["caption", "dimmed", "cera-week-number"]).build();
            label.update_property(&[gtk::accessible::Property::Label(&format!("Week {number}"))]);
            grid.attach(&label, 0, 1 + week as i32, 1, 1);
        }
        for column in 0..7 {
            let date = month.day(week * 7 + column);
            if date.month() != first.month() {
                continue;
            }
            let count = usize::try_from(cera_calendar::view::day_number(date) - cera_calendar::view::day_number(year.first)).ok().and_then(|at| counts.get(at)).copied().unwrap_or(0);
            grid.attach(&day_button(window, date, count, today), offset + column as i32, 1 + week as i32, 1, 1);
        }
    }
    let cell = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
    cell.append(&name);
    cell.append(&grid);
    cell.upcast()
}

/// A day: its number, shaded by its events, a click showing it in Day.
fn day_button(window: &CalendarWindow, date: Date, count: usize, today: Date) -> gtk::Button {
    let button = gtk::Button::builder().label(date.day().to_string()).css_classes(["flat", "cera-year-day"]).build();
    let level = heat(count);
    if level > 0 {
        button.add_css_class(&format!("heat-{level}"));
    }
    if date == today {
        button.add_css_class("today");
    }
    let events = match count {
        0 => "no events".to_owned(),
        1 => "1 event".to_owned(),
        count => format!("{count} events"),
    };
    let spoken = format!("{}, {events}", date.strftime("%A %-d %B %Y"));
    button.set_tooltip_text(Some(&spoken));
    button.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    let window = window.clone();
    button.connect_clicked(move |_| window.show_day(date));
    button
}
