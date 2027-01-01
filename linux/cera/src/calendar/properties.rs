//! Calendar Settings… (DESIGN.md, "Get Info / Calendar Settings"): a calendar's name, colour and description, the
//! length and the notifications its new events get. An `AdwDialog` GNOME Calendar's way, opened from the calendar row's
//! menu and from Go To's "Calendar Settings for …". Every member keeps these settings for themselves, so each kind of
//! calendar offers what Proton's web calendar offers for it (`CalendarInfo::changeable`): all of them for the person's
//! own; all but the length of new events for one shared with them (read-only access or not) or a subscription; the
//! colour and the all-day notifications for a holiday calendar, whose name and description are shown but Proton's.
//! A calendar not the person's own also says whose it is and what the person may do with it. On a plan with Proton's
//! busy slots every kind also has "Show others when I'm busy" (`MakesUserBusy`), as the web calendar offers it; the
//! plan's entitlements are read with the calendar's settings as the dialog opens, once (`OpenAccount::busy_slots_offered`).
//! Save (Ctrl+S,
//! Ctrl+Return) writes through the core, which asks Proton only for what differs (`OpenAccount::change_calendar`);
//! Cancel or Escape changes nothing.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::calendar::{
    CALENDAR_COLOURS, CalendarChange, CalendarDetails, CalendarInfo, CalendarKind, DESCRIPTION_LONGEST, EVENT_LENGTHS, NAME_LONGEST, Reminder,
};
use gtk::glib;

use super::when::ReminderRow;
use super::{CalendarWindow, edit};
use crate::tasks;

/// Opens the settings of the calendar `calendar_id` of account `user_id`: its defaults read first (one request, kept
/// a few minutes by the core) with whether the plan has busy slots (none on a free plan, else once, kept), so the
/// dialog opens whole; a calendar that is not the person's own opens without them if Proton does not give them, its
/// name and colour still the person's to change.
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
    tasks::run(
        async move {
            let details = open.calendar_details(&id).await;
            let busy = details.is_ok() && open.busy_slots_offered().await;
            (details, busy)
        },
        move |(read, busy)| match read {
            Ok(details) => build(&window, &user, &listed, Some(details), busy),
            Err(_) if listed.kind != CalendarKind::Mine => build(&window, &user, &listed, None, false),
            Err(problem) => window.toast(&cera_core::calendar_sheets::settings_unread(&listed.name, &problem.to_string())),
        },
    );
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
    let add = adw::ButtonRow::builder().title(cera_core::calendar_sheets::ADD_NOTIFICATION).start_icon_name("list-add-symbolic").build();
    group.add(&add);
    {
        let (rows, group, add_row) = (Rc::clone(&rows), group.clone(), add.clone());
        add.connect_activated(move |_| {
            let reminder = cera_core::calendar_sheets::added_reminder(all_day);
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
                dot.set_markup(&format!("<span size=\"x-large\">{}</span>", if own { "◉" } else { "●" }));
            }
        })
    };
    for hex in colours {
        // In the colour's glyph class: lifted to 3:1 on the window in the dark style (`style`, `cera_core::colours`).
        let dot = gtk::Label::new(None);
        dot.add_css_class("cera-glyph");
        dot.add_css_class(&super::style::class(&hex));
        let button = gtk::Button::builder().child(&dot).css_classes(["flat", "circular"]).tooltip_text(&hex).build();
        button.update_property(&[gtk::accessible::Property::Label(&format!("{} {hex}", cera_core::calendar_sheets::COLOUR))]);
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
    cera_core::calendar_sheets::access_words(calendar.writable)
}

fn build(window: &CalendarWindow, user_id: &str, calendar: &CalendarInfo, details: Option<CalendarDetails>, busy_slots: bool) {
    let may = calendar.changeable();
    let page = adw::PreferencesPage::new();

    let own = adw::PreferencesGroup::new();
    let name = adw::EntryRow::builder().title(cera_core::calendar_sheets::NAME).text(&calendar.name).sensitive(may.name).build();
    let description = adw::EntryRow::builder().title(cera_core::calendar_sheets::DESCRIPTION).text(&calendar.description).sensitive(may.description).build();
    own.add(&name);
    own.add(&description);
    page.add(&own);

    let chosen = Rc::new(RefCell::new(calendar.color.clone()));
    let colour = adw::PreferencesGroup::builder().title(cera_core::calendar_sheets::COLOUR).build();
    colour.add(&swatches(&calendar.color, &chosen));
    colour.set_sensitive(may.color);
    page.add(&colour);

    if let Some(note) = calendar.settings_note() {
        let about = adw::PreferencesGroup::builder().title(cera_core::calendar_sheets::THIS_CALENDAR).description(&note).build();
        let kind = cera_core::calendar_sheets::kind_words(calendar.kind);
        let row = |title: &str, value: &str| {
            let row = adw::ActionRow::builder().title(title).subtitle(value).subtitle_selectable(true).build();
            row.add_css_class("property");
            row
        };
        about.add(&row(cera_core::calendar_sheets::KIND, kind));
        if let Some(owner) = calendar.owner_shown() {
            about.add(&row(cera_core::calendar_sheets::OWNER, owner));
        }
        if matches!(calendar.kind, CalendarKind::Shared) {
            about.add(&row(cera_core::calendar_sheets::YOUR_ACCESS, access(calendar)));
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
            let words: Vec<String> = lengths.iter().map(|minutes| cera_core::calendar_sheets::length_words(*minutes)).collect();
            let model = gtk::StringList::new(&words.iter().map(String::as_str).collect::<Vec<_>>());
            let combo = adw::ComboRow::builder().title(cera_core::calendar_sheets::LENGTH).model(&model).build();
            combo.set_selected(lengths.iter().position(|minutes| *minutes == details.event_minutes).unwrap_or(0) as u32);
            let group =
                adw::PreferencesGroup::builder().title(cera_core::calendar_sheets::NEW_EVENTS).description(cera_core::calendar_sheets::NEW_EVENTS_ABOUT).build();
            group.add(&combo);
            page.add(&group);
            length = Some(combo);
        }
        if may.timed_reminders {
            let (timed_group, timed_rows) = reminders(cera_core::calendar_sheets::NOTIFICATIONS, &details.timed_reminders, false);
            page.add(&timed_group);
            timed = Some(timed_rows);
        }
        if may.all_day_reminders {
            // A holiday calendar has only all-day events, so these are its only notifications, as the web calendar names them.
            let title = if may.timed_reminders { cera_core::calendar_sheets::ALL_DAY_NOTIFICATIONS } else { cera_core::calendar_sheets::NOTIFICATIONS };
            let (all_day_group, all_day_rows) = reminders(title, &details.all_day_reminders, true);
            page.add(&all_day_group);
            all_day = Some(all_day_rows);
        }
    }
    // "Show others when I'm busy", only on a plan with busy slots: hidden, not greyed, on one without.
    let shows_busy = details.as_ref().filter(|_| busy_slots).map(|details| {
        let row = adw::SwitchRow::builder()
            .title(cera_calendar::busy::SHOW_OTHERS)
            .subtitle(cera_calendar::busy::SHOW_OTHERS_ABOUT)
            .active(details.shows_busy.unwrap_or(false))
            .build();
        let group = adw::PreferencesGroup::new();
        group.add(&row);
        page.add(&group);
        row
    });

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let save = gtk::Button::builder().label(cera_core::calendar_sheets::SAVE).css_classes(["suggested-action"]).tooltip_text("Save (Ctrl+S)").build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(cera_core::calendar_sheets::settings_title(&calendar.name))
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
    let original_busy = shows_busy.as_ref().map(adw::SwitchRow::is_active);
    let saving = {
        let (window, dialog, user, id) = (window.clone(), dialog.clone(), user_id.to_owned(), calendar.id.clone());
        let (name, description, chosen) = (name.clone(), description.clone(), Rc::clone(&chosen));
        Rc::new(move || {
            let words = name.text().trim().to_owned();
            if words.is_empty() {
                window.toast(cera_core::calendar_sheets::NEEDS_NAME);
                name.grab_focus();
                return;
            }
            if words.chars().count() > NAME_LONGEST || description.text().trim().chars().count() > DESCRIPTION_LONGEST {
                window.toast(&cera_core::calendar_sheets::too_long());
                return;
            }
            let mut change = read(&name, &description, &chosen);
            let defaults = (
                length.as_ref().and_then(|combo| lengths.get(combo.selected() as usize).copied()),
                timed.as_ref().map(shown),
                all_day.as_ref().map(shown),
            );
            let busy = shows_busy.as_ref().map(adw::SwitchRow::is_active);
            if change == original && defaults == original_defaults && busy == original_busy {
                dialog.close();
                return;
            }
            (change.event_minutes, change.timed_reminders, change.all_day_reminders) = defaults;
            change.shows_busy = busy.filter(|now| Some(*now) != original_busy);
            dialog.close();
            let Some(open) = edit::account(&window, &user) else { return };
            let (this, id, said) = (window.clone(), id.clone(), words);
            tasks::run(async move { open.change_calendar(&id, &change).await }, move |done| {
                match done {
                    Ok(_) => this.toast(&cera_core::calendar_sheets::saved_said(&said)),
                    Err(problem) => this.toast(&cera_core::calendar_sheets::not_saved_said(&said, &problem.to_string())),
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
