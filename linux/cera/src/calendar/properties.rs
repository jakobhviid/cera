//! Calendar Settings… (DESIGN.md, "Get Info / Calendar Settings"): a calendar's name, colour and description, the
//! length and the notifications its new events get. An `AdwDialog` GNOME Calendar's way, opened from the calendar row's
//! menu and from Go To's "Calendar Settings for …". Every member keeps these settings for themselves, so each kind of
//! calendar offers what Proton's web calendar offers for it (`CalendarInfo::changeable`): all of them for the person's
//! own; all but the length of new events for one shared with them (read-only access or not) or a subscription; the
//! colour and the all-day notifications for a holiday calendar, whose name and description are shown but Proton's.
//! A calendar not the person's own also says whose it is and what the person may do with it. Save (Ctrl+S,
//! Ctrl+Return) writes through the core, which asks Proton only for what differs (`OpenAccount::change_calendar`);
//! Cancel or Escape changes nothing.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::calendar::{
    CALENDAR_COLOURS, CalendarChange, CalendarDetails, CalendarInfo, CalendarKind, DESCRIPTION_LONGEST, EVENT_LENGTHS, NAME_LONGEST, Reminder,
};
use gtk::glib;

use super::form::ReminderRow;
use super::{CalendarWindow, edit};
use crate::tasks;

/// Opens the settings of the calendar `calendar_id` of account `user_id`: its defaults read first (one request, kept
/// a few minutes by the core), so the dialog opens whole; a calendar that is not the person's own opens without them
/// if Proton does not give them, its name and colour still the person's to change.
pub fn show(window: &CalendarWindow, user_id: &str, calendar_id: &str) {
    let Some(open) = edit::account(window, user_id) else { return };
    let Some(calendar) = window
        .accounts()
        .into_iter()
        .find(|calendars| calendars.account.user_id == user_id)
        .and_then(|calendars| calendars.calendars.into_iter().find(|calendar| calendar.id == calendar_id))
    else {
        return;
    };
    let (window, user) = (window.clone(), user_id.to_owned());
    let (id, listed) = (calendar.id.clone(), calendar);
    tasks::run(async move { open.calendar_details(&id).await }, move |read| match read {
        Ok(details) => build(&window, &user, &listed, Some(details)),
        Err(_) if listed.kind != CalendarKind::Mine => build(&window, &user, &listed, None),
        Err(problem) => window.toast(&format!("The settings of “{}” could not be read: {problem}", listed.name)),
    });
}

/// A row of reminders: a group of rows, each its choice and kind, and Add Notification.
pub(super) fn reminders(title: &str, current: &[Reminder], all_day: bool) -> (adw::PreferencesGroup, Rc<RefCell<Vec<ReminderRow>>>) {
    let group = adw::PreferencesGroup::builder().title(title).build();
    let rows: Rc<RefCell<Vec<ReminderRow>>> = Rc::default();
    for reminder in current {
        let row = ReminderRow::new(*reminder, all_day);
        group.add(&row.row);
        rows.borrow_mut().push(row);
    }
    let add = adw::ButtonRow::builder().title("Add Notification").start_icon_name("list-add-symbolic").build();
    group.add(&add);
    {
        let (rows, group, add_row) = (Rc::clone(&rows), group.clone(), add.clone());
        add.connect_activated(move |_| {
            let reminder = Reminder { minutes_before: if all_day { cera_calendar::editing::ALL_DAY_REMINDERS[1] } else { 10 }, by_email: false };
            let row = ReminderRow::new(reminder, all_day);
            group.remove(&add_row);
            group.add(&row.row);
            group.add(&add_row);
            rows.borrow_mut().push(row);
        });
    }
    (group, rows)
}

pub(super) fn shown(rows: &Rc<RefCell<Vec<ReminderRow>>>) -> Vec<Reminder> {
    rows.borrow().iter().filter(|row| row.row.is_visible()).map(ReminderRow::reminder).collect()
}

/// Proton's colours as a row of dots, the calendar's own marked; one chosen is kept in `chosen`.
pub(super) fn swatches(current: &str, chosen: &Rc<RefCell<String>>) -> gtk::FlowBox {
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(10)
        .min_children_per_line(5)
        .homogeneous(true)
        .row_spacing(2)
        .column_spacing(2)
        .halign(gtk::Align::Start)
        .build();
    let mut colours: Vec<String> = CALENDAR_COLOURS.iter().map(|colour| (*colour).to_owned()).collect();
    if !colours.iter().any(|colour| colour.eq_ignore_ascii_case(current)) {
        colours.insert(0, current.to_owned());
    }
    let dots: Rc<RefCell<Vec<(gtk::Label, String)>>> = Rc::default();
    let draw = {
        let (dots, chosen) = (Rc::clone(&dots), Rc::clone(chosen));
        Rc::new(move || {
            for (dot, hex) in dots.borrow().iter() {
                let own = chosen.borrow().eq_ignore_ascii_case(hex);
                dot.set_markup(&format!("<span foreground=\"{hex}\" size=\"x-large\">{}</span>", if own { "◉" } else { "●" }));
            }
        })
    };
    for hex in colours {
        let dot = gtk::Label::new(None);
        let button = gtk::Button::builder().child(&dot).css_classes(["flat", "circular"]).tooltip_text(&hex).build();
        button.update_property(&[gtk::accessible::Property::Label(&format!("Colour {hex}"))]);
        {
            let (chosen, draw, hex) = (Rc::clone(chosen), Rc::clone(&draw), hex.clone());
            button.connect_clicked(move |_| {
                chosen.replace(hex.clone());
                draw();
            });
        }
        dots.borrow_mut().push((dot, hex));
        flow.append(&button);
    }
    draw();
    flow
}

/// What a person may do with the calendar, in words (the member's write permission).
fn access(calendar: &CalendarInfo) -> &'static str {
    if calendar.writable { "Can see and change its events" } else { "Can see its events" }
}

fn build(window: &CalendarWindow, user_id: &str, calendar: &CalendarInfo, details: Option<CalendarDetails>) {
    let may = calendar.changeable();
    let page = adw::PreferencesPage::new();

    let own = adw::PreferencesGroup::new();
    let name = adw::EntryRow::builder().title("Name").text(&calendar.name).sensitive(may.name).build();
    let description = adw::EntryRow::builder().title("Description").text(&calendar.description).sensitive(may.description).build();
    own.add(&name);
    own.add(&description);
    page.add(&own);

    let chosen = Rc::new(RefCell::new(calendar.color.clone()));
    let colour = adw::PreferencesGroup::builder().title("Colour").build();
    colour.add(&swatches(&calendar.color, &chosen));
    colour.set_sensitive(may.color);
    page.add(&colour);

    if let Some(note) = calendar.settings_note() {
        let about = adw::PreferencesGroup::builder().title("This Calendar").description(&note).build();
        let kind = match calendar.kind {
            CalendarKind::Mine => "Yours",
            CalendarKind::Shared => "Shared with you",
            CalendarKind::Subscribed => "A subscription",
            CalendarKind::Holidays => "Holidays",
        };
        let row = |title: &str, value: &str| {
            let row = adw::ActionRow::builder().title(title).subtitle(value).subtitle_selectable(true).build();
            row.add_css_class("property");
            row
        };
        about.add(&row("Kind", kind));
        if let Some(owner) = calendar.owner_shown() {
            about.add(&row("Owner", owner));
        }
        if matches!(calendar.kind, CalendarKind::Shared) {
            about.add(&row("Your Access", access(calendar)));
        }
        page.add(&about);
    }

    let mut lengths = EVENT_LENGTHS.to_vec();
    let mut length = None;
    let mut timed = None;
    let mut all_day = None;
    if let Some(details) = &details {
        if may.event_length {
            if !lengths.contains(&details.event_minutes) {
                lengths.push(details.event_minutes);
                lengths.sort_unstable();
            }
            let words: Vec<String> = lengths.iter().map(|minutes| format!("{minutes} minutes")).collect();
            let model = gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>());
            let combo = adw::ComboRow::builder().title("Length of New Events").model(&model).build();
            combo.set_selected(lengths.iter().position(|minutes| *minutes == details.event_minutes).unwrap_or(0) as u32);
            let group =
                adw::PreferencesGroup::builder().title("New Events").description("What an event made in this calendar starts with").build();
            group.add(&combo);
            page.add(&group);
            length = Some(combo);
        }
        if may.timed_reminders {
            let (timed_group, timed_rows) = reminders("Notifications", &details.timed_reminders, false);
            page.add(&timed_group);
            timed = Some(timed_rows);
        }
        if may.all_day_reminders {
            // A holiday calendar has only all-day events, so these are its only notifications, as the web calendar names them.
            let title = if may.timed_reminders { "Notifications for All-Day Events" } else { "Notifications" };
            let (all_day_group, all_day_rows) = reminders(title, &details.all_day_reminders, true);
            page.add(&all_day_group);
            all_day = Some(all_day_rows);
        }
    }

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let save = gtk::Button::builder().label("Save").css_classes(["suggested-action"]).tooltip_text("Save (Ctrl+S)").build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(format!("{} Settings", calendar.name))
        .content_width(480)
        .content_height(if details.is_some() && may.any_defaults() { 700 } else { 520 })
        .child(&toolbar)
        .build();
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }

    // What each setting says now, so a Save that changes nothing closes without a word and without asking Proton.
    let read = |name: &adw::EntryRow, description: &adw::EntryRow, chosen: &Rc<RefCell<String>>| CalendarChange {
        name: Some(name.text().trim().to_owned()),
        color: Some(chosen.borrow().clone()),
        description: Some(description.text().trim().to_owned()),
        ..CalendarChange::default()
    };
    let original = read(&name, &description, &chosen);
    let original_defaults = (details.as_ref().map(|details| details.event_minutes), timed.as_ref().map(shown), all_day.as_ref().map(shown));
    let saving = {
        let (window, dialog, user, id) = (window.clone(), dialog.clone(), user_id.to_owned(), calendar.id.clone());
        let (name, description, chosen) = (name.clone(), description.clone(), Rc::clone(&chosen));
        Rc::new(move || {
            let words = name.text().trim().to_owned();
            if words.is_empty() {
                window.toast("A calendar needs a name");
                name.grab_focus();
                return;
            }
            if words.chars().count() > NAME_LONGEST || description.text().trim().chars().count() > DESCRIPTION_LONGEST {
                window.toast(&format!("A name is at most {NAME_LONGEST} characters and a description {DESCRIPTION_LONGEST}"));
                return;
            }
            let mut change = read(&name, &description, &chosen);
            let defaults = (
                length.as_ref().and_then(|combo| lengths.get(combo.selected() as usize).copied()),
                timed.as_ref().map(shown),
                all_day.as_ref().map(shown),
            );
            if change == original && defaults == original_defaults {
                dialog.close();
                return;
            }
            (change.event_minutes, change.timed_reminders, change.all_day_reminders) = defaults;
            dialog.close();
            let Some(open) = edit::account(&window, &user) else { return };
            let (this, id, said) = (window.clone(), id.clone(), words);
            tasks::run(async move { open.change_calendar(&id, &change).await }, move |done| {
                match done {
                    Ok(_) => this.toast(&format!("Saved “{said}”")),
                    Err(problem) => this.toast(&format!("“{said}” could not be saved: {problem}")),
                }
                // The core keeps the list as Proton now has it: read again, nothing is asked.
                this.relist();
            });
        })
    };
    {
        let saving = Rc::clone(&saving);
        save.connect_clicked(move |_| saving());
    }
    {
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
    }
    dialog.present(Some(window.window()));
    if may.name {
        name.grab_focus();
    }
}
