//! This computer's reminders in the Calendar window (D-0082, `cera_core::reminders`), through the core process as the
//! Mac's Calendar app reaches them: turned on from the sidebar, shown in the week, completed with the ring and taken
//! back with Undo, their popover read and a field changed, dragged to another day, a new one made and one deleted. Each
//! is the platform's store alone (EventKit on the Mac, Evolution Data Server on GNOME); none asks Proton anything.

use std::sync::Arc;

use cera_calendar::reminders::{Due, Reminder};
use cera_core::reminders::MemoryStore;
use cera_core::remote::{Opening, Process};
use cera_core::remote::system::System;
use cera_wire::calendar::{CalendarView, MonthRoom, PeriodRow};
use cera_wire::hello::App;
use cera_wire::messages::{CalendarAnswer, CalendarRequest, Command, Outcome, ReminderAct, ReminderEdit};
use cera_wire::views::{Rows, View};

use crate::remote;

fn reminder_rows(rows: &Rows) -> Vec<PeriodRow> {
    match rows {
        Rows::CalendarPeriod(rows) => rows.iter().filter(|row| row.kind == "reminder").cloned().collect(),
        _ => Vec::new(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reminders_ask_proton_nothing() {
    let fake = remote::kept_calendars().await;
    let day = jiff::civil::date(2026, 12, 30);
    let store = MemoryStore::with(vec![Reminder {
        id: "water".into(),
        list: "list".into(),
        title: "Water the plants".into(),
        due: Some(Due::Day(day)),
        ..Reminder::default()
    }]);
    let system = System::with_reminders(&fake.paths().data, fake.keyring().clone(), None, None, Some(store.clone() as Arc<dyn cera_core::reminders::Store>));
    let process = Process::start(Opening { system: Some(system), ..remote::opening(&fake) }).await.expect("the core process starts");
    if let Some(core) = process.core() {
        fake.watch(core);
    }
    let (app, _events) = remote::app(&process, App::Calendar).await;
    let (_event_period, _) = crate::guard::the_event_row(&app, "Lab review").await;
    let before = fake.settled_exactly().await;

    // The sidebar's Scheduled Reminders turned on: the store asked for access once it is allowed, the week shows it.
    let on = Command { name: "calendar-show".into(), rows: vec![cera_core::calendar_window::REMINDERS_ROW.into()], ..Command::default() };
    let (_, outcome) = app.command(on).await.expect("answer");
    assert!(matches!(outcome, Outcome::Done { .. }), "{outcome:?}");
    let week = View::CalendarPeriod { view: CalendarView::Week, date: "2026-12-28".into(), mini: "2026-12-28".into(), hour: 48, month: MonthRoom { room: 100, bar: 22, dot: 16 }, font: Default::default(), first: None, lead: 0 };
    let mut period = app.open(week).await.expect("open");
    let rows = remote::until(&mut period, |rows| !reminder_rows(rows).is_empty()).await;
    let key = reminder_rows(&rows)[0].key.clone();

    // The ring: completed, then taken back with the window's one Undo.
    let rung = app.calendar(CalendarRequest::Reminder { key: key.clone(), act: ReminderAct::Ring }).await.expect("answer");
    assert!(matches!(&rung, CalendarAnswer::Done { undo: true, .. }), "{rung:?}");
    assert!(store.reminders.lock().unwrap()[0].done);
    let undone = app.calendar(CalendarRequest::Undo).await.expect("answer");
    assert!(matches!(&undone, CalendarAnswer::Done { .. }), "{undone:?}");
    assert!(!store.reminders.lock().unwrap()[0].done);

    // Its popover, and its title changed there.
    let pane = app.calendar(CalendarRequest::Reminder { key: key.clone(), act: ReminderAct::Pane }).await.expect("answer");
    assert!(matches!(&pane, CalendarAnswer::Reminder { .. }), "{pane:?}");
    let edit = ReminderEdit::Title { text: "Water the ferns".into() };
    let edited = app.calendar(CalendarRequest::Reminder { key: key.clone(), act: ReminderAct::Edit { edit } }).await.expect("answer");
    assert!(matches!(&edited, CalendarAnswer::Reminder { .. }), "{edited:?}");
    assert_eq!(store.reminders.lock().unwrap()[0].title, "Water the ferns");

    // Dragged a day on, to the last day of the year.
    let drag = CalendarRequest::Drag { key: key.clone(), days: 1, minutes: 0, end_only: false, copy: false, scope: None, start_only: false, to: None };
    let dragged = app.calendar(drag).await.expect("answer");
    assert!(matches!(&dragged, CalendarAnswer::Done { .. }), "{dragged:?}");
    assert_eq!(store.reminders.lock().unwrap()[0].due, Some(Due::Day(jiff::civil::date(2026, 12, 31))));

    // A new one from New Reminder, and the first deleted.
    let made = app.calendar(CalendarRequest::NewReminder { title: "Call the plumber".into(), at: Some("2026-12-29T15:00".into()), list: None }).await.expect("answer");
    assert!(matches!(&made, CalendarAnswer::Done { key: Some(_), .. }), "{made:?}");
    let deleted = app.calendar(CalendarRequest::Reminder { key, act: ReminderAct::Delete }).await.expect("answer");
    assert!(matches!(&deleted, CalendarAnswer::Done { undo: true, .. }), "{deleted:?}");
    let left: Vec<String> = store.reminders.lock().unwrap().iter().map(|reminder| reminder.title.clone()).collect();
    assert_eq!(left, ["Call the plumber"]);

    let after = fake.settled_exactly().await;
    assert_eq!(after - before, 0, "the reminders asked Proton: {:#?}", fake.requests_after(before).await);
    drop(period);
    process.quit();
}
