//! Snooze… on GNOME (DESIGN.md, "The conversation"; "Go To and the keyboard"; docs/design/typed-times.md): the
//! conversations selected leave the Inbox until a time, Proton's own feature. Opened by Ctrl+H, the header bar's clock,
//! the menu, a row's hover button or Go To's "Snooze…  ›", it is a picker on Go To's engine (`crate::goto`) over the
//! core's level (`cera_core::snoozing::Level`): Proton's times with when each comes back, and on a paid plan "Snooze
//! Until Custom…"; a time typed in its field is read as a time in English and Danish, every reading a row saying the
//! whole moment, and Return does the moment the row shows. The rows, the words and the dim line are the core's, the
//! same on the Mac; this file draws them and does what Return says. `snooze fri 14` typed whole at Go To's top level
//! gives the same rows there. Enter does the row, one request to Proton however many conversations, undone with Ctrl+Z
//! or the toast's Undo (one more request). Conversations only: the SDK snoozes nothing else.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use cera_core::goto::Row;
use cera_core::snoozing::{self, Pick, Plan};
use cera_core::times::Purpose;
use gtk::glib;

use crate::again::{Again, What};
use crate::goto::Level;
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

/// Each account of `selection`'s label and plan (once each), for the core to say what Snooze offers. None until the
/// plans are read.
fn plans_of(window: &MailWindow, selection: &Selection) -> Option<Vec<(String, Plan)>> {
    let mut plans: Vec<(String, Plan)> = Vec::new();
    for (group, touched) in selection.groups.iter().zip(&selection.touched) {
        let plan = PLANS.with_borrow(|known| known.iter().find(|(id, _)| *id == group.account.user_id).map(|(_, plan)| *plan))?;
        let label = window.account_label(touched.account);
        if !plans.iter().any(|(known, _)| *known == label) {
            plans.push((label, plan));
        }
    }
    (!plans.is_empty()).then_some(plans)
}

/// When a time is, in words for the toast: "Tue 7 January, 09:00".
fn when_words(seconds: u64) -> String {
    let now = jiff::Zoned::now();
    let at = jiff::Timestamp::from_second(i64::try_from(seconds).unwrap_or(0)).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(now.time_zone().clone());
    cera_core::times::date_line(&at, &now, false, &crate::clock::time_words)
}

/// The core's level for `selection` as the desktop writes times, with the week's first day of the first account.
fn core_level(window: &MailWindow, selection: &Selection) -> Option<(Rc<snoozing::Level>, jiff::civil::Weekday)> {
    if !selection.threads {
        return None;
    }
    let plans = plans_of(window, selection)?;
    let (choices, custom) = snoozing::choices_for(&plans)?;
    let week_start = plans.first().and_then(|(_, plan)| plan.week_start).unwrap_or(jiff::civil::Weekday::Monday);
    let level = snoozing::Level::new(choices, custom, crate::clock::writing(week_start), &jiff::Zoned::now(), &crate::clock::time_words);
    Some((Rc::new(level), week_start))
}

/// Snooze… over the rows selected: from Ctrl+H, the hover button or Go To's "Snooze…  ›". None while the plans are not
/// read yet.
pub fn level(window: &MailWindow) -> Option<Level> {
    let selection = triage::selection(window)?;
    let (core, week_start) = core_level(window, &selection)?;
    let (target, selection) = (window.clone(), RefCell::new(Some(selection)));
    let acting = Rc::clone(&core);
    Some(drawn(
        &core,
        &window.pickers(),
        Rc::new(move |row, _typed| {
            let selection = selection.borrow_mut().take()?;
            act(&target, &acting, selection, week_start, row);
            None
        }),
    ))
}

/// The core's level as Go To's engine draws it: its rows, the rows read from the text typed first, then Proton's rows the
/// text names from a word's start, and the dim line where none shows. What Return does is `act`'s.
fn drawn(core: &Rc<snoozing::Level>, learned: &Rc<crate::goto::Learned>, act: crate::goto::Act) -> Level {
    let mut level = Level::of(core.list.clone(), learned, act);
    let reading = Rc::clone(core);
    level.reads = Some(Rc::new(move |text: &str| reading.typed(text, &jiff::Zoned::now(), &crate::clock::time_words).rows));
    level.reads_first = true;
    let saying = Rc::clone(core);
    level.line = Some(Rc::new(move |text: &str| saying.typed(text, &jiff::Zoned::now(), &crate::clock::time_words).line));
    level
}

/// What Return on `row` does: snooze until the moment it shows (the row's own, the text is not read again), open the
/// dialog for Custom…, or say that its time passed while the list was open.
fn act(window: &MailWindow, core: &snoozing::Level, selection: Selection, week_start: jiff::civil::Weekday, row: &Row) {
    match core.picked(&row.id, &jiff::Zoned::now()) {
        Some(Pick::Until(at)) => {
            if snoozing::Level::learns(&row.id) {
                window.pickers().learn(&row.id, "");
            }
            snooze_until(window, selection, at);
        }
        Some(Pick::Custom) => custom(window, selection, week_start),
        Some(Pick::Passed) => window.toast("That time has passed: nothing was snoozed."),
        None => {}
    }
}

/// What Go To's top level reads from the text typed for Snooze: `snooze fri 14` (or `udsæt fredag 14`) gives the rows
/// Snooze's level would show for `fri 14` (docs/design/typed-times.md, "Decided", 3), each saying the whole moment; a
/// bare `fri 14` there is not read, so a search for it is never a snooze. None where Snooze does not apply to the
/// selection, or its plans are not read yet.
pub fn top_reads(window: &MailWindow, selection: Option<&Selection>) -> Option<crate::goto::Reads> {
    let (core, _) = core_level(window, selection?)?;
    Some(Rc::new(move |text: &str| match snoozing::command_rest(text) {
        Some(rest) => core.typed(rest, &jiff::Zoned::now(), &crate::clock::time_words).rows,
        None => Vec::new(),
    }))
}

/// Enter on a snooze row at Go To's top level: the same act as in Snooze's level.
pub fn top_act(window: &MailWindow, row: &Row) {
    let Some(selection) = triage::selection(window) else { return };
    let Some((core, week_start)) = core_level(window, &selection) else { return };
    act(window, &core, selection, week_start, row);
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

/// Snooze Until Custom…: the dialog with a day, a time and a field to type one in (`crate::time_dialog`), offered on a
/// paid plan. Snooze stays off while the time is not ahead.
fn custom(window: &MailWindow, selection: Selection, week_start: jiff::civil::Weekday) {
    let now = u64::try_from(glib::real_time() / 1_000_000).unwrap_or(0);
    let (target, selection) = (window.clone(), RefCell::new(Some(selection)));
    crate::time_dialog::ask(window.window(), Purpose::Snooze, Purpose::Snooze.suggested(None, now), week_start, move |at| {
        if let Some(selection) = selection.borrow_mut().take() {
            snooze_until(&target, selection, at);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use adw::prelude::*;
    use cera_core::times::Writing;

    /// What Return did, row by row: the row's ID and what the core says it does.
    type Acted = Rc<RefCell<Vec<(String, Option<Pick>)>>>;

    /// Snooze's level on a paid plan, as Ctrl+H draws it.
    fn core() -> Rc<snoozing::Level> {
        let plans = [("Work".to_owned(), Plan { paid: true, week_start: None })];
        let (choices, custom) = snoozing::choices_for(&plans).expect("choices");
        Rc::new(snoozing::Level::new(choices, custom, Writing::default(), &jiff::Zoned::now(), &crate::clock::time_words))
    }

    fn spin(for_ms: u64) {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(for_ms);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The level drawn from the core (docs/design/typed-times.md, "The rows"): nothing typed shows Proton's times and
    /// Custom…; a time typed shows its readings first, and Return does the moment the row shows, never the text read
    /// again; `tomorrow` is one row; text read as nothing shows the dim line, no row, and Return does nothing.
    #[test]
    fn the_level_is_the_cores_and_return_does_the_row_shown() {
        crate::gtk_test::run("the_level_is_the_cores_and_return_does_the_row_shown", || {
            let window = gtk::Window::new();
            window.present();
            let core = core();
            let acted: Acted = Rc::default();
            let level = {
                let (acted, acting) = (Rc::clone(&acted), Rc::clone(&core));
                drawn(&core, &crate::goto::Learned::none(), Rc::new(move |row, _| {
                    acted.borrow_mut().push((row.id.clone(), acting.picked(&row.id, &jiff::Zoned::now())));
                    None
                }))
            };
            let goto = crate::goto::GoTo::new();
            goto.open(&window, level, "");
            spin(50);
            let titles = |goto: &crate::goto::GoTo| goto.rows().into_iter().map(|shown| shown.row.title).collect::<Vec<_>>();
            let rows = titles(&goto);
            assert!(rows.first().is_some_and(|title| title == "Snooze Until Tomorrow"), "Proton's times first: {rows:?}");
            assert_eq!(rows.last().map(String::as_str), Some("Snooze Until Custom…"), "and Custom… on a paid plan");
            let entry = goto.entry().expect("Go To shows");

            // A time typed: a row of its own saying the whole moment, first, highlighted.
            entry.set_text("2 hours");
            spin(300);
            let shown = goto.rows();
            let first = &shown.first().expect("a row for 2 hours").row;
            assert!(first.id.starts_with("snooze:at:") && first.title.starts_with("Snooze Until "), "{first:?}");
            assert!(first.detail.is_some(), "the distance under it");
            entry.emit_by_name::<()>("activate", &[]);
            spin(100);
            let done = acted.borrow().clone();
            assert_eq!(done.len(), 1);
            let (id, picked) = &done[0];
            assert_eq!(id, &first.id, "Return did the row shown");
            let at = cera_core::times::typed_at(Purpose::Snooze, id).expect("the row carries its moment");
            assert_eq!(picked, &Some(Pick::Until(at)));
            let ahead = i64::try_from(at).expect("a time") - jiff::Timestamp::now().as_second();
            assert!((7100..=7300).contains(&ahead), "two hours from now: {ahead}");

            // `tomorrow` is Proton's row, once.
            goto.open(&window, drawn(&core, &crate::goto::Learned::none(), Rc::new(|_, _| None)), "");
            spin(50);
            goto.entry().expect("Go To shows").set_text("tomorrow");
            spin(300);
            let ids: Vec<String> = goto.rows().into_iter().map(|shown| shown.row.id).collect();
            assert_eq!(ids, ["snooze:tomorrow"], "once, not as Proton's row and a read one");

            // Text read as nothing: no row, the dim line, and Return does nothing.
            goto.entry().expect("Go To shows").set_text("call friday");
            spin(300);
            assert!(goto.rows().is_empty());
            assert!(goto.line().is_some_and(|line| line.starts_with("Not read as a time")), "{:?}", goto.line());
            goto.entry().expect("Go To shows").emit_by_name::<()>("activate", &[]);
            spin(100);
            assert_eq!(acted.borrow().len(), 1, "nothing acted on");
            window.destroy();
        });
    }
}
