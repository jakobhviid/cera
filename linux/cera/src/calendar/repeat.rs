//! Repeat's Custom… (DESIGN.md, "Making and changing events"), opened from the full form's Repeat: an `AdwDialog`
//! over the form with the web calendar's custom choices (`cera_calendar::custom`): Every so many days, weeks,
//! months or years; a week's days (the start's always one); a month's day, the start's weekday and its place, or
//! the last such weekday; Ends Never, After so many times, or On a day. The rule in words under it as it is chosen.
//! Done gives the rule to the form, which writes it when saved; Cancel and Escape leave Repeat as it was.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::custom::{Custom, Ends, Frequency, LAST_DAY, MonthlyOn, last_in_month, ordinal, place_in_month, weekday_name};
use cera_calendar::rules::COUNT_MAX;
use gtk::glib;
use jiff::civil::{Date, Weekday};

use super::form::{date_button, show_date};

/// What reads the choices again, set once it is made (a date chosen calls it).
type Refresh = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// The weekdays as the toggles show them, from Monday.
const WEEK: [Weekday; 7] =
    [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday, Weekday::Saturday, Weekday::Sunday];

/// Opens Custom… over `parent` for an event starting on `start`, from `custom`; `done` is given the rule chosen,
/// `cancelled` is called when the person leaves it as it was.
pub fn show(parent: &impl IsA<gtk::Widget>, start: Date, custom: Custom, done: impl Fn(Custom) + 'static, cancelled: impl Fn() + 'static) {
    let (dialog, interval) = build(start, custom, done, cancelled);
    dialog.present(Some(parent));
    glib::idle_add_local_once(move || {
        interval.grab_focus();
    });
}

/// The dialog [`show`] presents, and its first field.
fn build(start: Date, custom: Custom, done: impl Fn(Custom) + 'static, cancelled: impl Fn() + 'static) -> (adw::Dialog, gtk::SpinButton) {
    let chosen = Rc::new(RefCell::new(custom.clone()));
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    page.add(&group);

    // Every so many, and of what.
    let every = adw::ActionRow::builder().title("Every").build();
    let interval = gtk::SpinButton::with_range(1.0, f64::from(custom.frequency.interval_max()), 1.0);
    interval.set_valign(gtk::Align::Center);
    interval.set_value(f64::from(custom.interval.max(1)));
    interval.update_property(&[gtk::accessible::Property::Label("Every how many")]);
    let units = gtk::DropDown::from_strings(&["Days", "Weeks", "Months", "Years"]);
    units.set_valign(gtk::Align::Center);
    units.set_selected(Frequency::ALL.iter().position(|frequency| *frequency == custom.frequency).unwrap_or(1) as u32);
    units.update_property(&[gtk::accessible::Property::Label("Repeats by")]);
    every.add_suffix(&interval);
    every.add_suffix(&units);
    group.add(&every);

    // A week's days, the seven toggles across a row of their own (a title beside them was squeezed to a letter a line,
    // seen on the GNOME VM, 2026-12-28).
    let days_box = gtk::Box::builder().spacing(4).homogeneous(true).hexpand(true).css_classes(["linked"]).build();
    days_box.update_property(&[gtk::accessible::Property::Label("On these days")]);
    let days_row = gtk::ListBoxRow::builder().activatable(false).selectable(false).child(&days_box).build();
    days_box.set_margin_top(8);
    days_box.set_margin_bottom(8);
    days_box.set_margin_start(12);
    days_box.set_margin_end(12);
    let mut toggles = Vec::new();
    for day in WEEK {
        let name = weekday_name(day);
        let toggle = gtk::ToggleButton::builder().label(&name[..2]).tooltip_text(name).active(custom.days.contains(&day) || day == start.weekday()).build();
        toggle.update_property(&[gtk::accessible::Property::Label(name)]);
        // The start's day is always one of them, as Proton's rule must hold its first occurrence: shown on and locked
        // (pressing it leaves it on), not dimmed, which would read as off.
        if day == start.weekday() {
            toggle.set_tooltip_text(Some(&format!("{name}: the day the event starts, always one")));
            toggle.update_property(&[gtk::accessible::Property::Description("The day the event starts, always one")]);
            toggle.connect_toggled(|toggle| {
                if !toggle.is_active() {
                    toggle.set_active(true);
                }
            });
        }
        days_box.append(&toggle);
        toggles.push((day, toggle));
    }
    group.add(&days_row);

    // A month's day: those that apply to the start.
    let mut monthly_choices = vec![(MonthlyOn::Date, format!("On Day {}", start.day()))];
    if place_in_month(start) <= 4 {
        monthly_choices.push((MonthlyOn::Weekday, format!("On the {} {}", capitalised(ordinal(place_in_month(start))), weekday_name(start.weekday()))));
    }
    if last_in_month(start) {
        monthly_choices.push((MonthlyOn::LastWeekday, format!("On the Last {}", weekday_name(start.weekday()))));
    }
    let monthly_words: Vec<&str> = monthly_choices.iter().map(|(_, words)| words.as_str()).collect();
    let monthly = adw::ComboRow::builder().title("On").model(&gtk::StringList::new(&monthly_words)).build();
    let now_monthly = if custom.monthly == MonthlyOn::Weekday && place_in_month(start) > 4 { MonthlyOn::LastWeekday } else { custom.monthly };
    monthly.set_selected(monthly_choices.iter().position(|(on, _)| *on == now_monthly).unwrap_or(0) as u32);
    group.add(&monthly);

    // How it ends.
    let ends_group = adw::PreferencesGroup::new();
    let ends = adw::ComboRow::builder().title("Ends").model(&gtk::StringList::new(&["Never", "After", "On Date"])).build();
    let times = adw::SpinRow::builder().title("Times").adjustment(&gtk::Adjustment::new(10.0, 1.0, f64::from(COUNT_MAX), 1.0, 5.0, 0.0)).build();
    let until_row = adw::ActionRow::builder().title("On").build();
    let until_day = Rc::new(RefCell::new(match custom.ends {
        Ends::On(day) => day,
        _ => start.checked_add(jiff::Span::new().months(1)).unwrap_or(start).min(LAST_DAY),
    }));
    let refresh: Refresh = Rc::default();
    let until_button = {
        let (until_day, refresh) = (Rc::clone(&until_day), Rc::clone(&refresh));
        date_button(move |day| {
            until_day.replace(day.max(start).min(LAST_DAY));
            let again = refresh.borrow().clone();
            if let Some(again) = again {
                again();
            }
        })
    };
    // The day copied out first: showing it may select it in the button's calendar, whose callback sets it.
    let first_until = *until_day.borrow();
    show_date(&until_button, first_until);
    until_row.add_suffix(&until_button);
    match custom.ends {
        Ends::Never => ends.set_selected(0),
        Ends::After(count) => {
            ends.set_selected(1);
            times.set_value(f64::from(count));
        }
        Ends::On(_) => ends.set_selected(2),
    }
    ends_group.add(&ends);
    ends_group.add(&times);
    ends_group.add(&until_row);
    page.add(&ends_group);

    let words = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["dimmed"]).margin_start(12).margin_end(12).build();
    let words_group = adw::PreferencesGroup::new();
    words_group.add(&words);
    page.add(&words_group);

    // Reads the choices into the rule, shows the rows that apply and says the rule.
    let read = {
        let (chosen, interval, units, monthly, ends, times, until_day) =
            (Rc::clone(&chosen), interval.clone(), units.clone(), monthly.clone(), ends.clone(), times.clone(), Rc::clone(&until_day));
        let (days_row, until_row, words, until_button) = (days_row.clone(), until_row.clone(), words.clone(), until_button.clone());
        let toggles: Vec<(Weekday, gtk::ToggleButton)> = toggles.clone();
        let monthly_choices: Vec<MonthlyOn> = monthly_choices.iter().map(|(on, _)| *on).collect();
        Rc::new(move || {
            let frequency = Frequency::ALL.get(units.selected() as usize).copied().unwrap_or(Frequency::Weekly);
            interval.set_range(1.0, f64::from(frequency.interval_max()));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a spin button's whole number within its range")]
            let every = interval.value_as_int().max(1) as u32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a spin row's whole number within its range")]
            let count = times.value().round().max(1.0) as u32;
            let custom = Custom {
                frequency,
                interval: every,
                days: toggles.iter().filter(|(day, toggle)| toggle.is_active() || *day == start.weekday()).map(|(day, _)| *day).collect(),
                monthly: monthly_choices.get(monthly.selected() as usize).copied().unwrap_or(MonthlyOn::Date),
                ends: match ends.selected() {
                    1 => Ends::After(count),
                    2 => Ends::On(*until_day.borrow()),
                    _ => Ends::Never,
                },
            };
            days_row.set_visible(frequency == Frequency::Weekly);
            monthly.set_visible(frequency == Frequency::Monthly);
            times.set_visible(matches!(custom.ends, Ends::After(_)));
            until_row.set_visible(matches!(custom.ends, Ends::On(_)));
            let until = *until_day.borrow();
            show_date(&until_button, until);
            words.set_label(&custom.words(start));
            chosen.replace(custom);
        })
    };
    refresh.replace(Some(Rc::clone(&read) as Rc<dyn Fn()>));
    read();
    {
        let read = Rc::clone(&read);
        interval.connect_value_changed(move |_| read());
    }
    {
        let read = Rc::clone(&read);
        units.connect_selected_notify(move |_| read());
    }
    {
        let read = Rc::clone(&read);
        monthly.connect_selected_notify(move |_| read());
    }
    {
        let read = Rc::clone(&read);
        ends.connect_selected_notify(move |_| read());
    }
    {
        let read = Rc::clone(&read);
        times.connect_value_notify(move |_| read());
    }
    for (_, toggle) in &toggles {
        let read = Rc::clone(&read);
        toggle.connect_toggled(move |_| read());
    }

    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let save = gtk::Button::builder().label("Done").css_classes(["suggested-action"]).build();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder().title("Custom Repeat").content_width(460).content_height(520).child(&toolbar).build();
    // Done or not, the dialog says once which it was.
    let answered = Rc::new(std::cell::Cell::new(false));
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    {
        let (dialog, answered, chosen) = (dialog.clone(), Rc::clone(&answered), Rc::clone(&chosen));
        save.connect_clicked(move |_| {
            answered.set(true);
            dialog.close();
            done(chosen.borrow().clone());
        });
    }
    dialog.connect_closed(move |_| {
        if !answered.get() {
            cancelled();
        }
    });
    dialog.set_default_widget(Some(&save));
    (dialog, interval)
}

fn capitalised(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Custom's start day is on and locked, and still drawn as any day that is on: not insensitive (which GTK dims),
    /// and pressing it leaves it on.
    #[test]
    fn the_start_day_is_on_and_locked_not_dimmed() {
        crate::gtk_test::run("the_start_day_is_on_and_locked_not_dimmed", || {
            let start = jiff::civil::date(2027, 2, 3); // A Wednesday.
            let (dialog, _) = build(start, Custom::new(start), |_| {}, || {});
            fn toggles(widget: &gtk::Widget, found: &mut Vec<gtk::ToggleButton>) {
                if let Some(toggle) = widget.downcast_ref::<gtk::ToggleButton>() {
                    found.push(toggle.clone());
                }
                let mut child = widget.first_child();
                while let Some(one) = child {
                    toggles(&one, found);
                    child = one.next_sibling();
                }
            }
            let mut found = Vec::new();
            toggles(dialog.child().expect("content").upcast_ref(), &mut found);
            let week: Vec<&gtk::ToggleButton> = found.iter().filter(|toggle| toggle.label().is_some_and(|label| label.len() == 2)).collect();
            assert_eq!(week.len(), 7, "the week's seven days");
            let wednesday = week.iter().find(|toggle| toggle.label().as_deref() == Some("We")).expect("Wednesday");
            assert!(wednesday.is_active() && wednesday.is_sensitive(), "on, and not dimmed");
            wednesday.set_active(false);
            assert!(wednesday.is_active(), "pressing it leaves it on");
            let monday = week.iter().find(|toggle| toggle.label().as_deref() == Some("Mo")).expect("Monday");
            assert!(!monday.is_active() && monday.is_sensitive(), "the others are free");
            monday.set_active(true);
            monday.set_active(false);
            assert!(!monday.is_active());
        });
    }

    /// Opening Custom… shows the Ends date in its button's calendar, whose own callback sets that date: it must not
    /// find the date still borrowed (a panic seen on the GNOME VM, 2026-12-28), whichever way the rule ends.
    #[test]
    fn custom_repeat_opens_for_every_ending() {
        crate::gtk_test::run("custom_repeat_opens_for_every_ending", || {
            let start = jiff::civil::date(2027, 2, 2);
            for ends in [Ends::Never, Ends::After(5), Ends::On(jiff::civil::date(2027, 6, 1))] {
                let custom = Custom { ends, ..Custom::new(start) };
                let given = Rc::new(RefCell::new(None));
                let keep = Rc::clone(&given);
                let (dialog, _) = build(start, custom.clone(), move |chosen| *keep.borrow_mut() = Some(chosen), || {});
                assert_eq!(dialog.title(), "Custom Repeat");
                assert!(given.borrow().is_none(), "nothing given before Done");
            }
        });
    }
}
