//! **The Custom… dialogs** (Snooze Until, Schedule Send and Expires At; DESIGN.md, "Words"; docs/design/typed-times.md,
//! "What else uses it"): a day and a time of day, in the desktop's clock format, and above them a field to type the
//! time in, read by the one reader of typed times (`cera_core::times::Purpose::read`, English and Danish). What is
//! read sets the calendar and the clock below it, and what the time chosen means is said under them before it is
//! accepted (Go To's rule 8); the button is off for a time that Proton refuses, and says why. Where a text reads two
//! ways (`9`, `3/4`) every reading is a row under the field, the calendar and the clock showing the first and a mark on
//! the one they show; a click on another sets the calendar and the clock to it. Enter in the field accepts what is
//! said below, never a reading unseen: no key makes a choice the screen does not show.
//!
//! The words, the limits and the plan's rules are the core's ([`Purpose`]); this file draws them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_core::times::{self, Purpose};
use gtk::glib;

/// What the field says it takes.
const PLACEHOLDER: &str = "Type a time: fri 14, 2 hours, i morgen";

/// The dialog as built: the widgets a test reads and sets.
pub struct Built {
    pub dialog: adw::AlertDialog,
    pub typed: gtk::Entry,
    #[cfg(test)]
    pub said: gtk::Label,
    #[cfg(test)]
    pub line: gtk::Label,
    #[cfg(test)]
    pub readings: gtk::ListBox,
    /// The time the calendar and the clock show, where Proton would take it.
    #[cfg(test)]
    pub chosen: Rc<Cell<Option<u64>>>,
}

/// Asks for a time for `purpose` over `parent`, beginning at `suggested` (Unix seconds); `picked` is given the time
/// accepted. `week_start` is the first day of the person's week, for "next friday" and "week 2".
pub fn ask(parent: &impl IsA<gtk::Widget>, purpose: Purpose, suggested: u64, week_start: jiff::civil::Weekday, picked: impl Fn(u64) + 'static) {
    let Some(built) = build(purpose, suggested, week_start, picked) else { return };
    built.dialog.present(Some(parent));
    let typed = built.typed.clone();
    glib::idle_add_local_once(move || {
        typed.grab_focus();
    });
}

/// The dialog, not yet shown.
pub fn build(purpose: Purpose, suggested: u64, week_start: jiff::civil::Weekday, picked: impl Fn(u64) + 'static) -> Option<Built> {
    let start = glib::DateTime::from_unix_local(i64::try_from(suggested).ok()?).ok()?;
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

    let typed = gtk::Entry::builder().placeholder_text(PLACEHOLDER).activates_default(false).build();
    typed.update_property(&[gtk::accessible::Property::Label("Type a time")]);
    // What the text was read as, each reading a row under the field; none while nothing is typed.
    let line = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
    line.add_css_class("dimmed");
    let readings = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).visible(false).build();
    readings.add_css_class("boxed-list");
    readings.update_property(&[gtk::accessible::Property::Label("Readings of what was typed")]);
    let said = gtk::Label::builder().wrap(true).build();
    said.add_css_class("dimmed");
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
    content.append(&typed);
    content.append(&line);
    content.append(&readings);
    content.append(&calendar);
    content.append(&clock);
    content.append(&said);

    let dialog = adw::AlertDialog::builder().heading(purpose.heading()).build();
    dialog.set_extra_child(Some(&content));
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("accept", purpose.accept());
    dialog.set_response_appearance("accept", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("accept"));
    dialog.set_close_response("cancel");

    let chosen: Rc<Cell<Option<u64>>> = Rc::default();
    // The marks on the readings: each reading's moment and the check that says the calendar and the clock show it.
    let marks: Rc<RefCell<Vec<(u64, gtk::Image)>>> = Rc::default();
    let read = {
        let (calendar, hour, minute, half, said, dialog, chosen, marks) =
            (calendar.clone(), hour.clone(), minute.clone(), half.clone(), said.clone(), dialog.clone(), Rc::clone(&chosen), Rc::clone(&marks));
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
            let fine = at.filter(|&at| purpose.check(at, now).is_ok());
            said.set_label(&match (at, fine) {
                (_, Some(at)) => purpose.said(at, &crate::clock::now_zoned(), &crate::clock::clock_of_zoned),
                (Some(at), None) => purpose.check(at, now).err().unwrap_or_default().to_owned(),
                (None, None) => "That time does not exist here".to_owned(),
            });
            for (moment, mark) in marks.borrow().iter() {
                mark.set_visible(Some(*moment) == at);
            }
            chosen.set(fine);
            dialog.set_response_enabled("accept", fine.is_some());
        }
    };
    // Sets the calendar and the clock to `at`, then says what that means.
    let show = {
        let (calendar, hour, minute, half, read) = (calendar.clone(), hour.clone(), minute.clone(), half.clone(), read.clone());
        move |at: u64| {
            let Ok(time) = glib::DateTime::from_unix_local(i64::try_from(at).unwrap_or(0)) else { return };
            calendar.select_day(&time);
            hour.set_value(f64::from(if twelve { (time.hour() + 11) % 12 + 1 } else { time.hour() }));
            minute.set_value(f64::from(time.minute()));
            half.set_selected(u32::from(time.hour() >= 12));
            read();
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
    {
        let read = read.clone();
        half.connect_selected_notify(move |_| read());
    }

    // The text typed: read as a time for this purpose, every reading a row, the first shown in the calendar and the clock.
    {
        let (readings, line, marks, show, read) = (readings.clone(), line.clone(), Rc::clone(&marks), show.clone(), read.clone());
        typed.connect_changed(move |entry| {
            while let Some(row) = readings.first_child() {
                readings.remove(&row);
            }
            marks.borrow_mut().clear();
            let text = entry.text();
            let now = crate::clock::now_zoned();
            let found = purpose.read(&text, &now, crate::clock::writing(week_start));
            line.set_visible(false);
            if text.trim().is_empty() {
                readings.set_visible(false);
                read();
                return;
            }
            let Some(first) = found.readings.first() else {
                readings.set_visible(false);
                line.set_label(&found.unread.map(times::unread_line).unwrap_or_else(|| times::unread_line(cera_calendar::typed::Unread::Nothing)));
                line.set_visible(true);
                return;
            };
            let first_at = u64::try_from(first.at.timestamp().as_second()).unwrap_or(0);
            for reading in &found.readings {
                let at = u64::try_from(reading.at.timestamp().as_second()).unwrap_or(0);
                let row = adw::ActionRow::builder()
                    .title(times::date_line(&reading.at, &now, reading.year, &crate::clock::time_words))
                    .subtitle(times::distance_line(&reading.at, &now))
                    .activatable(true)
                    .build();
                let mark = gtk::Image::from_icon_name("object-select-symbolic");
                mark.set_visible(false);
                row.add_suffix(&mark);
                let show = show.clone();
                row.connect_activated(move |_| show(at));
                marks.borrow_mut().push((at, mark));
                readings.append(&row);
            }
            readings.set_visible(true);
            show(first_at);
        });
    }
    // Enter in the field accepts what is said below: the first reading, which the calendar and the clock show already.
    let picked: Rc<dyn Fn(u64)> = Rc::new(picked);
    {
        let (chosen, dialog, picked) = (Rc::clone(&chosen), dialog.clone(), Rc::clone(&picked));
        typed.connect_activate(move |entry| {
            match chosen.get() {
                Some(at) => {
                    dialog.force_close();
                    picked(at);
                }
                None => entry.error_bell(),
            }
        });
    }
    {
        let (chosen, picked) = (Rc::clone(&chosen), Rc::clone(&picked));
        dialog.connect_response(None, move |_, response| {
            if response == "accept"
                && let Some(at) = chosen.get()
            {
                picked(at);
            }
        });
    }
    Some(Built {
        dialog,
        typed,
        #[cfg(test)]
        said,
        #[cfg(test)]
        line,
        #[cfg(test)]
        readings,
        #[cfg(test)]
        chosen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the field reads sets the calendar and the clock and says what it means; text read as nothing says so; Enter
    /// accepts what is said, once.
    #[test]
    fn typing_a_time_sets_the_dialog_and_enter_accepts_what_it_says() {
        crate::gtk_test::run("typing_a_time_sets_the_dialog_and_enter_accepts_what_it_says", || {
            let taken: Rc<RefCell<Vec<u64>>> = Rc::default();
            let suggested = u64::try_from(glib::real_time() / 1_000_000).unwrap_or(0) + 3 * 86_400;
            let built = {
                let taken = Rc::clone(&taken);
                build(Purpose::ScheduleSend, suggested, jiff::civil::Weekday::Monday, move |at| taken.borrow_mut().push(at)).expect("a dialog")
            };
            assert!(built.chosen.get().is_some(), "the suggestion is a time Proton takes");
            built.typed.set_text("in 2 days at 14:30");
            let at = built.chosen.get().expect("read");
            let time = glib::DateTime::from_unix_local(at as i64).expect("a time");
            assert_eq!((time.hour(), time.minute()), (14, 30), "the clock shows what was typed (a 24-hour desktop)");
            assert!(built.said.label().starts_with("Sends "), "{}", built.said.label());
            assert!(built.readings.is_visible() && !built.line.is_visible());
            built.typed.set_text("call friday");
            assert!(built.line.is_visible() && built.line.label().starts_with("Not read as a time"), "{}", built.line.label());
            assert!(!built.readings.is_visible());
            // Past Schedule Send's 90 days, the button is off and the dialog says why.
            let far = jiff::Zoned::now().checked_add(jiff::Span::new().days(200)).expect("a day").strftime("%Y-%m-%d 10:00").to_string();
            built.typed.set_text(&far);
            assert!(built.chosen.get().is_none(), "Proton schedules at most 90 days ahead");
            assert_eq!(built.said.label(), "Proton schedules a message at most 90 days ahead");
            built.typed.set_text("in 2 days at 14:30");
            built.typed.emit_activate();
            assert_eq!(taken.borrow().as_slice(), [at], "Enter accepted the moment said below, once");
        });
    }
}
