//! The Sync page's rows of the system's calendars, where the process runs them (the Mac's core process;
//! `remote::system`): Show Events in the System Calendar (the events mirror) and Calendars from the System. GNOME's
//! Preferences draws its own from the same words (`crate::system_calendars`).

use std::collections::BTreeSet;

use cera_wire::messages::Question;
use cera_wire::views::{Choice, Control, MenuAct, SettingsRow, Slot};

use super::{SystemPage, alone, button, row_of, switch, sync_row};
use crate::calendar::mirror::Asking;
use crate::commands::Platform;
use crate::settings_rows::{CALENDARS_FROM_THE_SYSTEM, SYSTEM_CALENDAR, SettingId, SettingRow};
use crate::system_calendars::{self as words, Source, State};

/// Show Events in the System Calendar as the process reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MirrorPage {
    /// Why no copy can be written (the person refused the calendars, or the Mac has no calendars kept on it alone);
    /// none where they can, or where the person has not been asked yet (turning it on asks).
    pub unavailable: Option<String>,
    pub accounts: Vec<MirrorAccount>,
}

/// One open account's events mirror.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MirrorAccount {
    pub user_id: String,
    pub label: String,
    /// Its calendars as last listed: ID and name.
    pub calendars: Vec<(String, String)>,
    pub chosen: BTreeSet<String>,
    /// What its last pass holds back until the person answers.
    pub asking: Vec<Asking>,
    /// What its last pass could not do, in words (the system's store did not answer).
    pub trouble: Option<String>,
}

/// Calendars from the System as Settings can show them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarsShown {
    /// The person has not been asked: Show Calendars… asks.
    Ask,
    /// None can be read, and why.
    Refused(String),
    Read(Vec<CalendarRow>),
}

/// A calendar of the system's, where it syncs into, and its state there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarRow {
    pub source: Source,
    pub into: Option<Into>,
    pub state: State,
    /// It synced into the calendar it syncs into now at an earlier start.
    pub synced_before: bool,
}

/// The Proton calendar a system calendar syncs into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Into {
    pub user_id: String,
    pub label: String,
    pub calendar_id: String,
    pub calendar_name: String,
}

/// An open account's calendars a system calendar may sync into (those the person may write to): ID and name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarTarget {
    pub user_id: String,
    pub label: String,
    pub calendars: Vec<(String, String)>,
}

/// The settings these rows are changed by. An account's is the slot's; a menu's item, which has no slot of its own,
/// carries its account in its setting (`system-calendars:choose:<account>|<calendar>|<Proton calendar>`).
pub mod calendar_settings {
    pub const MIRROR_ON: &str = "system-calendar:on";
    pub const MIRROR_OFF: &str = "system-calendar:off";
    pub const MIRROR_CALENDAR: &str = "system-calendar:calendar:";
    pub const MIRROR_REMOVE: &str = "system-calendar:remove:";
    pub const ASK: &str = "system-calendars:ask";
    pub const CHOOSE: &str = "system-calendars:choose:";
    pub const STOP: &str = "system-calendars:stop:";
    pub const DELETE: &str = "system-calendars:delete:";
    pub const RESOLVE: &str = "system-calendars:resolve:";
}

fn question(title: String, words: &str, confirm: &str) -> Question {
    Question { title, words: words.to_owned(), confirm: confirm.to_owned(), cancel: "Cancel".to_owned(), destructive: false }
}

/// Show Events in the System Calendar: what it does, then each account with its button and, while on, a switch for
/// each of its calendars and the questions its mirror holds back.
pub(super) fn mirror_rows(page: &SystemPage) -> Vec<SettingsRow> {
    use calendar_settings as names;
    let Some(mirror) = &page.mirror else { return Vec::new() };
    if mirror.accounts.is_empty() {
        return Vec::new();
    }
    let mut head = row_of(SettingId::SystemCalendar, Vec::new());
    head.meaning = words::MIRROR_ABOUT.to_owned();
    head.setting = String::new();
    if let Some(why) = &mirror.unavailable {
        head.slots = alone(Control::Note { words: why.clone() });
        return vec![head];
    }
    let mut rows = vec![head];
    let several = mirror.accounts.len() > 1;
    let title = SettingRow::of(SettingId::SystemCalendar).title;
    for account in &mirror.accounts {
        let one = |control: Control| vec![Slot { account: Some(account.user_id.clone()), label: None, control }];
        let key = |what: &str| format!("system-calendar:{}{what}", account.user_id);
        let group = if several { format!("{SYSTEM_CALENDAR} · {}", account.label) } else { SYSTEM_CALENDAR.to_owned() };
        if account.calendars.is_empty() {
            let note = Control::Note { words: "Open the Calendar window once, for this account’s calendars to be listed here".to_owned() };
            rows.push(sync_row(&key(""), &group, title, "", String::new(), one(note)));
            continue;
        }
        let on = account.calendars.iter().any(|(id, _)| account.chosen.contains(id));
        let trouble = account.trouble.clone().unwrap_or_default();
        if !on {
            let show = button("Show Events…", None, None, false, Some(question(words::SHOW_EVENTS_TITLE.to_owned(), words::COPIES_OUT, words::SHOW_EVENTS)));
            rows.push(sync_row(&key(""), &group, title, names::MIRROR_ON, "Off".to_owned(), one(show)));
            continue;
        }
        let shown = account.calendars.iter().filter(|(id, _)| account.chosen.contains(id)).count();
        let meaning = if !trouble.is_empty() {
            trouble
        } else if shown == 1 {
            "1 calendar shown".to_owned()
        } else {
            format!("{shown} calendars shown")
        };
        rows.push(sync_row(&key(""), &group, title, names::MIRROR_OFF, meaning, one(button("Stop Showing", None, None, false, None))));
        for (at, (id, name)) in account.calendars.iter().enumerate() {
            let setting = format!("{}{id}", names::MIRROR_CALENDAR);
            rows.push(sync_row(&key(&format!(":{at}")), &group, name, &setting, String::new(), one(switch(account.chosen.contains(id)))));
        }
        for asking in &account.asking {
            let remove = button("Remove…", None, None, true, Some(question(words::REMOVE_TITLE.to_owned(), words::REMOVE_WORDS, "Remove").destroying()));
            let setting = format!("{}{}", names::MIRROR_REMOVE, asking.key);
            rows.push(sync_row(&key(&format!(":asking:{}", asking.key)), &group, &asking.words(), &setting, "Kept in the system calendar until you choose".to_owned(), one(remove)));
        }
    }
    rows
}

/// Calendars from the System: what it does, then each calendar of the system's with where it lives and its state,
/// offered to each account's calendars with what it does said first, and what waits for the person.
pub(super) fn calendar_rows(page: &SystemPage) -> Vec<SettingsRow> {
    use calendar_settings as names;
    let Some(calendars) = &page.calendars else { return Vec::new() };
    if page.accounts.is_empty() {
        return Vec::new();
    }
    let mut head = row_of(SettingId::SystemCalendars, Vec::new());
    head.meaning = words::about(Platform::Mac).to_owned();
    head.setting = String::new();
    let calendars = match calendars {
        CalendarsShown::Ask => {
            head.setting = names::ASK.to_owned();
            head.slots = alone(button(words::SHOW_CALENDARS, None, None, false, None));
            return vec![head];
        }
        CalendarsShown::Refused(why) => {
            head.slots = alone(Control::Note { words: why.clone() });
            return vec![head];
        }
        CalendarsShown::Read(calendars) if calendars.is_empty() => {
            head.slots = alone(Control::Note { words: "There are no calendars on this computer".to_owned() });
            return vec![head];
        }
        CalendarsShown::Read(_) if page.calendar_targets.iter().all(|target| target.calendars.is_empty()) => {
            head.slots = alone(Control::Note { words: "Open the Calendar window once, for your Proton calendars to be listed here".to_owned() });
            return vec![head];
        }
        CalendarsShown::Read(calendars) => calendars,
    };
    let mut rows = vec![head];
    let several = page.calendar_targets.len() > 1;
    for (at, row) in calendars.iter().enumerate() {
        let source = &row.source;
        let with_place = |line: &str| if source.place.is_empty() { line.to_owned() } else { format!("{} · {line}", source.place) };
        let key = format!("system-calendars:{at}");
        let Some(into) = &row.into else {
            let slots = page
                .calendar_targets
                .iter()
                .filter(|target| !target.calendars.is_empty())
                .map(|target| {
                    let items = target
                        .calendars
                        .iter()
                        .map(|(calendar_id, name)| MenuAct {
                            title: name.clone(),
                            setting: format!("{}{}|{}|{calendar_id}", names::CHOOSE, target.user_id, source.id),
                            act: None,
                            enabled: true,
                            destructive: false,
                            asks: Some(question(
                                words::ask_title(&source.name),
                                &words::ask_words(&words::named(name, several.then_some(target.label.as_str()))),
                                words::SYNC_EVENTS,
                            )),
                            separator: false,
                        })
                        .collect();
                    let title = if several { format!("Sync into {}", target.label) } else { "Sync Into".to_owned() };
                    Slot { account: Some(target.user_id.clone()), label: None, control: Control::Menu { title, items } }
                })
                .collect();
            rows.push(sync_row(&key, CALENDARS_FROM_THE_SYSTEM, &source.name, "", with_place("Off"), slots));
            continue;
        };
        let state = &row.state;
        let one = |control: Control| vec![Slot { account: Some(into.user_id.clone()), label: None, control }];
        let target = if several { format!("Into {} · {}", into.label, into.calendar_name) } else { format!("Into {}", into.calendar_name) };
        let meaning = with_place(&format!("{target} · {}", state.line(row.synced_before)));
        let setting = format!("{}{}", names::STOP, source.id);
        rows.push(sync_row(&key, CALENDARS_FROM_THE_SYSTEM, &source.name, &setting, meaning, one(button("Stop Syncing", None, None, false, None))));
        if !state.held.is_empty() {
            let count = state.held_count();
            let delete = button("Delete…", None, None, true, Some(question(words::delete_title(count), &words::delete_words(&source.name), "Delete").destroying()));
            let setting = format!("{}{}", names::DELETE, source.id);
            rows.push(sync_row(&format!("{key}:held"), CALENDARS_FROM_THE_SYSTEM, &words::held_title(count), &setting, state.held_line(), one(delete)));
        }
        for (n, conflict) in state.conflicts.iter().enumerate() {
            let choose = Control::Choice {
                options: [("", "Choose…"), ("system", crate::system_contacts::USE_THIS_COMPUTERS), ("proton", crate::system_contacts::KEEP_PROTONS)]
                    .into_iter()
                    .map(|(key, title)| Choice { key: key.to_owned(), title: title.to_owned() })
                    .collect(),
                selected: String::new(),
            };
            let setting = format!("{}{}|{}", names::RESOLVE, source.id, conflict.series);
            rows.push(sync_row(&format!("{key}:conflict:{n}"), CALENDARS_FROM_THE_SYSTEM, &conflict.name, &setting, conflict.words(), one(choose)));
        }
        if !state.skipped.is_empty() {
            let note = Control::Note { words: String::new() };
            rows.push(sync_row(&format!("{key}:skipped"), CALENDARS_FROM_THE_SYSTEM, &words::skipped_title(state.skipped.len()), "", state.skipped_line(), one(note)));
        }
        if let Some(backup) = &state.backup {
            let note = Control::Note { words: String::new() };
            rows.push(sync_row(&format!("{key}:backup"), CALENDARS_FROM_THE_SYSTEM, words::BACKED_UP, "", backup.display().to_string(), one(note)));
        }
    }
    rows
}
