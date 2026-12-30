//! Snooze… on GNOME (DESIGN.md, "The conversation"; "Go To and the keyboard"): the conversations selected leave the Inbox
//! until a time, Proton's own feature. Opened by Ctrl+H, the header bar's clock, the menu, or Go To's "Snooze…  ›", it is
//! a picker on Go To's engine (`crate::goto`) over the core's times (`cera_core::snoozing`): "Snooze Until Tomorrow",
//! "Later This Week", "This Weekend", "Next Week" as the day allows, each with when it comes back; on a paid plan
//! "Snooze Until Custom…", which opens a window with a day and a time, and a time typed ("friday 9") as a row saying
//! what it was read as. Enter does the row, one request to Proton however many conversations, undone with Ctrl+Z or
//! the toast's Undo (one more request). Conversations only: the SDK snoozes nothing else.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::goto::{Row, RowKind};
use cera_core::snoozing::{Choices, Plan, Until, read_time};
use gtk::glib;

use crate::again::{Again, What};
use crate::goto::{Before, Level};
use crate::mail_window::MailWindow;
use crate::tasks;
use crate::triage::{self, Selection, Undo, counted};

thread_local! {
    /// What decides Proton's times for each account, by user ID, read when a selection is made so the picker opens
    /// at once (the times themselves are worked out from the clock each time it opens).
    static PLANS: RefCell<Vec<(String, Plan)>> = const { RefCell::new(Vec::new()) };
}

/// Reads the plan of every account of `selection` that is not known yet, so Snooze… can open without waiting.
pub fn prepare(window: &MailWindow) {
    let Some(selection) = triage::selection(window) else { return };
    for group in &selection.groups {
        let known = PLANS.with_borrow(|plans| plans.iter().any(|(id, _)| *id == group.account.user_id));
        if known {
            continue;
        }
        let account = Arc::clone(&group.account);
        tasks::run(
            async move {
                let plan = account.snooze_plan().await;
                (account.user_id.clone(), plan)
            },
            |(user, plan)| {
                if let Ok(plan) = plan {
                    PLANS.with_borrow_mut(|plans| plans.push((user, plan)));
                }
            },
        );
    }
}

/// Proton's times today for the accounts of `selection`: the first account's, Custom… only where every account's
/// plan has it. None until the plans are read.
fn choices_for(selection: &Selection) -> Option<Choices> {
    let mut found: Option<Choices> = None;
    for group in &selection.groups {
        let plan = PLANS.with_borrow(|plans| plans.iter().find(|(id, _)| *id == group.account.user_id).map(|(_, plan)| *plan))?;
        let mine = plan.choices_now()?;
        found = Some(match found {
            None => mine,
            Some(mut first) => {
                first.custom &= mine.custom;
                first
            }
        });
    }
    found
}

/// When a time is, in words for a row: "Tue 7 January, 09:00".
fn when_words(seconds: u64) -> String {
    glib::DateTime::from_unix_local(seconds as i64)
        .ok()
        .and_then(|time| time.format("%a %-e %B, %H:%M").ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}

/// Snooze… over the rows selected: from Ctrl+H, or Go To's "Snooze…  ›". None while the plans are not read yet.
pub fn level(window: &MailWindow) -> Option<Level> {
    let selection = triage::selection(window)?;
    if !selection.threads {
        return None;
    }
    let choices = choices_for(&selection)?;
    let mut rows: Vec<Row> = choices
        .times
        .iter()
        .map(|(until, at)| {
            Row::new(format!("snooze:{}", until.key()), RowKind::Command, format!("Snooze Until {}", until.title())).detail(Some(when_words(*at)))
        })
        .collect();
    if choices.custom {
        rows.push(Row::new("snooze:custom", RowKind::Command, "Snooze Until Custom…"));
    }
    let week_start = week_start_of(&selection);
    let reads: Option<crate::goto::Reads> = choices.custom.then(|| -> crate::goto::Reads {
        Rc::new(move |text: &str| {
            read(text, week_start)
                .map(|at| Row::new("snooze:typed", RowKind::Command, format!("Snooze Until {}", when_words(at.timestamp().as_second() as u64))))
                .into_iter()
                .collect()
        })
    });
    let times = choices.times.clone();
    let (target, selection) = (window.clone(), RefCell::new(Some(selection)));
    Some(Level {
        title: "Snooze…".to_owned(),
        placeholder: if choices.custom { "Snooze until a time, or type one (friday 9)" } else { "Snooze until" }.to_owned(),
        header: None,
        person_card: None,
        rows,
        before: Before::All,
        create: None,
        reads,
        search: None,
        suggest: false,
        learned: window.pickers(),
        act: Rc::new(move |row, typed| {
            let selection = selection.borrow_mut().take()?;
            match row.id.strip_prefix("snooze:")? {
                "custom" => custom(&target, selection),
                "typed" => {
                    if let Some(at) = read(typed, week_start) {
                        snooze_until(&target, selection, at.timestamp().as_second() as u64);
                    }
                }
                key => {
                    if let Some((_, at)) = Until::from_key(key).and_then(|until| times.iter().find(|(known, _)| *known == until)) {
                        target.pickers().learn(&row.id, "");
                        snooze_until(&target, selection, *at);
                    }
                }
            }
            None
        }),
    })
}

/// A time typed, read as the Calendar's line is, in the person's zone.
fn read(text: &str, week_start: jiff::civil::Weekday) -> Option<jiff::Zoned> {
    let now = jiff::Zoned::now();
    read_time(text, &now, week_start, crate::clock::twelve_hour(), day_first())
}

/// Whether numeric dates are written day first in the person's locale, as the Calendar's line reads them.
fn day_first() -> bool {
    let sample = glib::DateTime::from_utc(2026, 4, 23, 12, 0, 0.0).ok().and_then(|time| time.format("%x").ok());
    sample.is_none_or(|text| match (text.find("23"), text.find('4')) {
        (Some(day), Some(month)) => day < month,
        _ => true,
    })
}

/// The week's first day for reading a typed time: the first account's setting at Proton, else Monday.
fn week_start_of(selection: &Selection) -> jiff::civil::Weekday {
    selection
        .groups
        .first()
        .and_then(|group| PLANS.with_borrow(|plans| plans.iter().find(|(id, _)| *id == group.account.user_id).and_then(|(_, plan)| plan.week_start)))
        .unwrap_or(jiff::civil::Weekday::Monday)
}

/// Snooze… over the rows selected (Ctrl+H): the picker, once the plans are read.
pub fn open(window: &MailWindow) {
    match level(window) {
        Some(level) => window.goto().open(window.window(), level, ""),
        None => {
            // The plans are not read yet (the first moments of a selection): read them, then open.
            prepare(window);
            let window = window.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                if let Some(level) = level(&window) {
                    window.goto().open(window.window(), level, "");
                }
            });
        }
    }
}

/// Snoozes the rows selected until `until` (Unix seconds): they leave the list, the next row is selected, a toast says
/// when they come back and Undo takes it back.
pub fn snooze_until(window: &MailWindow, selection: Selection, until: u64) {
    triage::leaving(window, &selection.keys);
    let (window, count) = (window.clone(), selection.keys.len());
    let words = format!("{} snoozed until {}", counted(count, true, false), when_words(until));
    let groups = selection.groups;
    tasks::run(
        async move {
            let mut pending = Vec::new();
            let mut undo = Vec::new();
            let mut failed = None;
            for group in &groups {
                match group.account.snooze(group.place, &group.ids, until).await {
                    Ok(done) => {
                        pending.push(done);
                        undo.push((Arc::clone(&group.account), What::Unsnooze { ids: group.ids.clone() }));
                    }
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            (pending, undo, failed)
        },
        move |(pending, undo, failed)| {
            if let Some(problem) = failed {
                window.toast(&format!("Could not snooze the mail: {problem}"));
            }
            if !undo.is_empty() {
                window.push_undo(Undo::Again(Again::of(undo)));
                window.toast_with_undo(&words);
            }
            triage::hear(&window, pending);
        },
    );
}

/// Unsnooze: the conversations selected in Snoozed go back to the Inbox now. One request.
pub fn unsnooze(window: &MailWindow) {
    let Some(selection) = triage::selection(window) else { return };
    triage::leaving(window, &selection.keys);
    let (window, count) = (window.clone(), selection.keys.len());
    let words = format!("{} back in the Inbox", counted(count, true, false));
    let groups = selection.groups;
    tasks::run(
        async move {
            let mut pending = Vec::new();
            let mut failed = None;
            for group in &groups {
                match group.account.unsnooze(group.place, &group.ids).await {
                    Ok(done) => pending.push(done),
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            (pending, failed)
        },
        move |(pending, failed)| {
            if let Some(problem) = failed {
                window.toast(&format!("Could not unsnooze the mail: {problem}"));
            } else {
                window.toast(&words);
            }
            triage::hear(&window, pending);
        },
    );
}

/// Snooze Until Custom…: a window with a day and a time, offered on a paid plan. Snooze stays off while the time is not
/// ahead.
fn custom(window: &MailWindow, selection: Selection) {
    let dialog = adw::Dialog::builder().title("Snooze Until").content_width(340).build();
    let calendar = gtk::Calendar::new();
    let soon = glib::DateTime::now_local().ok().and_then(|now| now.add_hours(1).ok());
    if let Some(soon) = &soon {
        calendar.select_day(soon);
    }
    let hour = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
    let minute = gtk::SpinButton::with_range(0.0, 59.0, 5.0);
    hour.set_value(soon.as_ref().map_or(9.0, |soon| f64::from(soon.hour())));
    minute.set_value(0.0);
    hour.set_numeric(true);
    minute.set_numeric(true);
    hour.set_width_chars(2);
    minute.set_width_chars(2);
    let time = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).build();
    time.append(&hour);
    time.append(&gtk::Label::new(Some(":")));
    time.append(&minute);
    let snooze = gtk::Button::with_label("Snooze");
    snooze.add_css_class("suggested-action");
    snooze.add_css_class("pill");
    let cancel = gtk::Button::with_label("Cancel");
    let buttons = gtk::Box::builder().spacing(12).halign(gtk::Align::End).build();
    buttons.append(&cancel);
    buttons.append(&snooze);
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    content.append(&calendar);
    content.append(&time);
    content.append(&buttons);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&snooze));
    let chosen = {
        let (calendar, hour, minute) = (calendar.clone(), hour.clone(), minute.clone());
        move || -> Option<u64> {
            let day = calendar.date();
            let at = glib::DateTime::from_local(day.year(), day.month(), day.day_of_month(), hour.value() as i32, minute.value() as i32, 0.0).ok()?;
            u64::try_from(at.to_unix()).ok()
        }
    };
    let ahead = {
        let (snooze, chosen) = (snooze.clone(), chosen.clone());
        move || snooze.set_sensitive(chosen().is_some_and(|at| i64::try_from(at).unwrap_or(0) > glib::real_time() / 1_000_000))
    };
    ahead();
    for changed in [calendar.clone().upcast::<gtk::Widget>(), hour.clone().upcast(), minute.clone().upcast()] {
        let ahead = ahead.clone();
        if let Some(calendar) = changed.downcast_ref::<gtk::Calendar>() {
            calendar.connect_day_selected(move |_| ahead());
        } else if let Some(spin) = changed.downcast_ref::<gtk::SpinButton>() {
            spin.connect_value_changed(move |_| ahead());
        }
    }
    let closing = dialog.clone();
    cancel.connect_clicked(move |_| {
        closing.close();
    });
    let (target, selection, closing) = (window.clone(), RefCell::new(Some(selection)), dialog.clone());
    snooze.connect_clicked(move |_| {
        if let (Some(at), Some(selection)) = (chosen(), selection.borrow_mut().take()) {
            closing.close();
            snooze_until(&target, selection, at);
        }
    });
    dialog.present(Some(window.window()));
}
